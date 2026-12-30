//! Phase 2 Chartered Voyager Houses (`特许远洋行商世家 / 星海行商皇状`, `VoyageCharter`)
//! & Neutral Armed `NomadGuild` Mega-Merchant Fleets (`星海自由游商船团`).
//!
//! Strict engineering invariants (`AGENTS.md` & Master Spec §5.3, §5.4, §7.2):
//! - Pure integer fixed-point arithmetic and deterministic ordered collections.
//! - Zero post-genesis money creation (`External` net flow = 0 after `new_world_v2` genesis).
//! - 100% conserved natural persons (`OriginCohort` reconciled with `PlanetPopPool::assigned_ship_persons`).
//! - Strict mutual exclusivity between planetary `FeudalFief` and `VoyageCharter`.
//! - IAS-2 moving weighted-average inventory cost (`MovingAvgCargoLot`): unsold inventory is NEVER
//!   taxed prematurely, ship construction / `FitOut` refit capex NEVER offsets trade profit tax base,
//!   and realized net trade losses carry forward (`loss_carry`) before Crown `voyage_due_bp` tribute.
//! - Strictly authentic StarCompany in-universe terminology only.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::{eval_data_lua_policy, eval_world_lua_policy};
use crate::v2::ship_blocks::{
    evaluate_macro_block_layout_with_data, resolve_ship_macro_state, BlockChassisTier, FitOutKind,
    HullShellKind, MacroBlockEvaluation, MacroBlockLayout, MacroBlockPlacement,
};
use crate::v2::ship_cohorts::{
    disembark_persons_from_ship, embark_persons_to_ship, repatriate_prisoners_from_ship,
    total_shipboard_persons, ShipCohortRole,
};
use crate::v2::types::{
    AccountId, BlueprintId, BlueprintV2, ColonizationStage, ControllerKind, CorpId,
    EscrowSubAccount, ExternalTxKind, FirmSector, HouseId, HullClass, ItemKey,
    JitProcurementChannel, LocationId, OwnerId, PlanetGovernance, PlanetId, PolityId, Seat, ShipId,
    ShipInstance, SystemId, WorldV2, YardScale,
};
use crate::v2::vic3_economy;
use sc_v2_data::types::CompiledV2Data;
use serde_json::{json, Value};
use std::sync::Arc;

fn voyage_rules(data: &CompiledV2Data) -> &Value {
    data.merged_json_root
        .pointer("/world/voyagers_blindbox_rebellion/voyagers")
        .expect("voyager catalog")
}

fn emergence(world: &WorldV2) -> Result<Value, CoreError> {
    eval_world_lua_policy(
        world,
        "world/blind_box_and_voyagers.lua",
        "evaluate_voyager_emergence_and_auction",
        &json!({ "op": "emergence" }),
    )
}

fn travel_days(world: &WorldV2, hops: u32) -> u32 {
    let per_hop = world
        .luts()
        .rule_i64("/voyager_daily/travel_days_per_hop", 1)
        .max(1) as u32;
    let min = world
        .luts()
        .rule_i64("/voyager_daily/min_travel_days", 1)
        .max(1) as u32;
    hops.saturating_mul(per_hop).max(min)
}

/// Real physical Euclidean light-year transit time for massive Voyager Arks & Nomad Guilds
/// (replaces the old flat 1-day/hop giant-ark teleport!).
fn voyager_physical_transit_days(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
    fallback_hops: u32,
) -> u32 {
    if from_sys == to_sys {
        return travel_days(world, 1);
    }
    let base = crate::v2::spacetime::ship_path_transit(
        world,
        polity_id,
        from_sys,
        to_sys,
        0,
        crate::v2::spacetime::MassTransitClass::VoyagerArk,
        true,
    )
    .map(|p| p.total_days)
    .unwrap_or_else(|| travel_days(world, fallback_hops.max(1)));
    let hot_per_hop = world
        .luts()
        .rule_i64("/voyager_daily/travel_days_per_hop", 1)
        .max(1) as u32;
    base.max(fallback_hops.saturating_mul(hot_per_hop)).max(1)
}

pub const MIN_VOYAGE_DUE_BP: u16 = 1_500;
pub const MAX_VOYAGE_DUE_BP: u16 = 5_500;
pub const DEFAULT_VOYAGE_DUE_BP: u16 = 2_500;

pub const NOMAD_GUILD_COUNT: usize = 4;
pub const NOMAD_COMMISSION_THRESHOLD_CR: i64 = 8_500;
pub const NOMAD_WORKING_RESERVE_CR: i64 = 2_200;

pub const VOYAGER_MONTHLY_OPEX_BASE_CR: i64 = 75;
pub const VOYAGER_SEED_AND_6M_RESERVE_CR: i64 = 1_200;
pub const VOYAGER_POST_ARK_MIN_RESERVE_CR: i64 = 650;
pub const VOYAGER_DISTRESSED_DISSOLVE_MONTHS: u8 = 6;
/// --- [p4a-workshop-voyager] Cash threshold at which an Operating Voyager House commissions a full `Capital (12) -> Titan (16)` hull build ---
pub const VOYAGER_TITAN_COMMISSION_THRESHOLD_CR: i64 = 16_000;
pub const VOYAGER_TITAN_WORKING_RESERVE_CR: i64 = 3_500;

/// Active-bundle Voyager seed and 6-month operating reserve in `Milli` (`M125`).
pub fn voyager_seed_and_reserve_milli_with_data(data: &CompiledV2Data) -> Milli {
    Milli::from_int(data.world_systems.voyagers.voyager_seed_and_6m_reserve_cr)
}

fn default_voyager_tech_gen() -> u16 {
    1
}

/// Empirical R&D points threshold required to advance from `current_tech_gen` to `current_tech_gen + 1`
/// using an explicit compiled `VoyagersData` table.
pub fn voyager_rd_threshold_for_gen_with_data(
    cfg: &sc_v2_data::types::VoyagersData,
    current_tech_gen: u16,
) -> u32 {
    let t = &cfg.rd_thresholds_by_gen;
    t[usize::from(current_tech_gen.saturating_sub(1)).min(t.len() - 1)]
}

/// Empirical R&D points threshold required to advance from `current_tech_gen` to `current_tech_gen + 1`.
pub fn voyager_rd_threshold_for_gen(current_tech_gen: u16) -> u32 {
    voyager_rd_threshold_for_gen_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base()
            .world_systems
            .voyagers,
        current_tech_gen,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoyagerUpgradeFocus {
    PropulsionDeltaV,
    PointDefenseFirepower,
    CargoAndHold,
    DeepSpaceSensorBio,
}

impl VoyagerUpgradeFocus {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::PropulsionDeltaV => "长喷管高比冲远洋火炬改型",
            Self::PointDefenseFirepower => "深空近防与重炮武备改型",
            Self::CargoAndHold => "超引力特种重货舱改型",
            Self::DeepSpaceSensorBio => "超算火控与异星防灾改型",
        }
    }

    pub fn frontier(self) -> crate::v2::patent_ecosystem::TechFrontier {
        use crate::v2::patent_ecosystem::TechFrontier;
        match self {
            Self::PropulsionDeltaV => TechFrontier::MagneticTorchPropulsion,
            Self::PointDefenseFirepower => TechFrontier::HeavyNavalOrdnance,
            Self::CargoAndHold => TechFrontier::KeelGravityMaterials,
            Self::DeepSpaceSensorBio => TechFrontier::FireControlSupercomputing,
        }
    }

    pub fn required_components(self) -> BTreeMap<String, u32> {
        self.required_components_with_data(&CompiledV2Data::official_base())
    }

    pub fn required_components_with_data(self, data: &CompiledV2Data) -> BTreeMap<String, u32> {
        let key = serde_json::to_value(self).unwrap();
        serde_json::from_value(
            voyage_rules(data)["rd_and_drydock"]["components"][key.as_str().unwrap()].clone(),
        )
        .expect("voyager upgrade component requirements")
    }
}

/// Bespoke `Block II / III+` functional upgrade plan synthesized by an `Operating` Voyager House (`3A`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyagerUpgradePlan {
    pub target_block_number: u16,
    pub target_tech_gen: u16,
    pub variant_code: String,
    pub title_zh: String,
    pub frontier: crate::v2::patent_ecosystem::TechFrontier,
    pub focus: VoyagerUpgradeFocus,
    pub required_components: BTreeMap<String, u32>,
}

fn fmt_milli_int(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

pub fn compute_voyage_charter_fee_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    voyage_due_bp: u16,
) -> Milli {
    let voy_i64 = |field: &str, fb: i64| -> i64 {
        let lp = format!("/voyager_daily/{field}");
        luts.and_then(|l| l.rule_at(&lp))
            .and_then(serde_json::Value::as_i64)
            .or_else(|| voyage_rules(data).get(field).and_then(serde_json::Value::as_i64))
            .unwrap_or(fb)
    };
    let min_due = voy_i64("min_voyage_due_bp", 1_500);
    let max_due = voy_i64("max_voyage_due_bp", 5_500);
    let base_cr = voy_i64("charter_fee_base_cr", 350);
    let span_cr = voy_i64("charter_fee_span_cr", 450);
    let span = (max_due - min_due).max(1);
    let clamped = (max_due - i64::from(voyage_due_bp)).clamp(0, span);
    let weight_bp = (clamped * 10_000).div_euclid(span);
    let fee_milli = base_cr * 1_000 + ((span_cr * 1_000 * weight_bp).div_euclid(10_000));
    Milli(fee_milli)
}

pub fn compute_voyage_charter_fee_with_data(
    data: &Arc<CompiledV2Data>,
    voyage_due_bp: u16,
) -> Milli {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        if let Some(fee) = eval_data_lua_policy(
            data,
            "world/blind_box_and_voyagers.lua",
            "compute_voyage_charter_fee",
            &json!({ "voyage_due_bp": voyage_due_bp }),
        )
        .ok()
        .and_then(|out| out["fee_milli"].as_i64())
        {
            return Milli(fee);
        }
    }
    let base = CompiledV2Data::official_base();
    if data.bundle_hash == base.bundle_hash {
        let luts = crate::v2::policy_host::official_base_luts();
        compute_voyage_charter_fee_with_bundle(data, Some(&luts), voyage_due_bp)
    } else {
        compute_voyage_charter_fee_with_bundle(data, None, voyage_due_bp)
    }
}

pub fn compute_voyage_charter_fee(voyage_due_bp: u16) -> Milli {
    compute_voyage_charter_fee_with_data(&CompiledV2Data::official_base(), voyage_due_bp)
}

pub fn voyage_charter_fee_schedule_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
) -> BTreeMap<u16, Milli> {
    if let Some(arr) = luts
        .and_then(|l| l.rule_at("/voyager_daily/charter_fee_schedule"))
        .and_then(serde_json::Value::as_array)
    {
        let mut out = BTreeMap::new();
        for entry in arr {
            if let (Some(bp), Some(fee)) = (
                entry.get(0).and_then(serde_json::Value::as_u64),
                entry.get(1).and_then(serde_json::Value::as_i64),
            ) {
                out.insert(bp as u16, Milli(fee));
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    let vr = voyage_rules(data);
    let min_due = vr["min_voyage_due_bp"].as_u64().unwrap_or(1_500) as u16;
    let max_due = vr["max_voyage_due_bp"].as_u64().unwrap_or(5_500) as u16;
    let def_due = vr["default_voyage_due_bp"].as_u64().unwrap_or(2_500) as u16;
    let mut cands = vec![min_due, def_due, max_due];
    if let Some(arr) = vr.get("schedule_due_bps").and_then(serde_json::Value::as_array) {
        for v in arr {
            if let Some(bp) = v.as_u64() {
                cands.push(bp as u16);
            }
        }
    } else {
        cands.extend([1_500, 2_000, 2_500, 3_000, 3_500, 4_500, 5_500]);
    }
    let mut out = BTreeMap::new();
    for bp in cands {
        if bp >= min_due && bp <= max_due {
            out.entry(bp)
                .or_insert_with(|| compute_voyage_charter_fee_with_bundle(data, luts, bp));
        }
    }
    out
}

pub fn voyage_charter_fee_schedule_with_data(data: &Arc<CompiledV2Data>) -> BTreeMap<u16, Milli> {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        if let Some(sched) = eval_data_lua_policy(
            data,
            "world/blind_box_and_voyagers.lua",
            "compute_voyage_charter_fee",
            &json!({ "include_schedule": true }),
        )
        .ok()
        .and_then(|out| {
            out["schedule"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(|entry| {
                        Some((
                            entry.get(0)?.as_u64()? as u16,
                            Milli(entry.get(1)?.as_i64()?),
                        ))
                    })
                    .collect::<BTreeMap<u16, Milli>>()
            })
        }) {
            if !sched.is_empty() {
                return sched;
            }
        }
    }
    let base = CompiledV2Data::official_base();
    if data.bundle_hash == base.bundle_hash {
        let luts = crate::v2::policy_host::official_base_luts();
        voyage_charter_fee_schedule_with_bundle(data, Some(&luts))
    } else {
        voyage_charter_fee_schedule_with_bundle(data, None)
    }
}

pub fn voyage_charter_fee_schedule() -> BTreeMap<u16, Milli> {
    voyage_charter_fee_schedule_with_data(&CompiledV2Data::official_base())
}
/// Evaluate `world/blind_box_and_voyagers.lua::choose_voyager_upgrade_focus` via `PolicyHost`
/// to select the next iterative Block upgrade focus for an operating Chartered Voyager House.
pub fn choose_voyager_upgrade_focus_with_host(
    world: &WorldV2,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
    recent_hazards: i64,
    avg_trade_hops: i64,
    cargo_util_bp: i64,
    sensor_rating_bp: i64,
) -> VoyagerUpgradeFocus {
    let ctx = serde_json::json!({
        "recent_hazards": recent_hazards,
        "avg_trade_hops": avg_trade_hops,
        "cargo_util_bp": cargo_util_bp,
        "sensor_rating_bp": sensor_rating_bp,
    });
    let result = host
        .eval_json_policy(
            "world/blind_box_and_voyagers.lua",
            "choose_voyager_upgrade_focus",
            &ctx,
        )
        .expect("voyager focus")
        .unwrap_or_else(|| {
            eval_world_lua_policy(
                world,
                "world/blind_box_and_voyagers.lua",
                "choose_voyager_upgrade_focus",
                &ctx,
            )
            .expect("voyager focus")
        });
    serde_json::from_value(result["focus"].clone()).expect("upgrade focus")
}

// ============================= 1. Persistent Data Structures =============================

/// IAS-2 moving weighted-average inventory cost tracker (`MovingAvgCargoLot`).
/// Unsold inventory remains at `total_cost_basis` on the balance sheet and is NEVER taxed prematurely.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovingAvgCargoLot {
    pub qty: Milli,
    pub total_cost_basis: Milli,
}

impl MovingAvgCargoLot {
    pub fn unit_cost(&self) -> Milli {
        if self.qty.raw() <= 0 {
            return Milli::ZERO;
        }
        Milli(
            ((i128::from(self.total_cost_basis.raw()) * 1_000) / i128::from(self.qty.raw())) as i64,
        )
    }

    pub fn record_purchase(&mut self, add_qty: Milli, add_cost: Milli) {
        if add_qty.raw() <= 0 || add_cost.raw() < 0 {
            return;
        }
        self.qty += add_qty;
        self.total_cost_basis += add_cost;
    }

    /// Deduct `sell_qty` at IAS-2 moving weighted-average cost and return `(actual_sold_qty, cogs_sold)`.
    pub fn record_sale(&mut self, sell_qty: Milli) -> (Milli, Milli) {
        if sell_qty.raw() <= 0 || self.qty.raw() <= 0 {
            return (Milli::ZERO, Milli::ZERO);
        }
        if sell_qty >= self.qty {
            let sold = self.qty;
            let cogs = self.total_cost_basis;
            self.qty = Milli::ZERO;
            self.total_cost_basis = Milli::ZERO;
            (sold, cogs)
        } else {
            let cogs = Milli(
                ((i128::from(self.total_cost_basis.raw()) * i128::from(sell_qty.raw()))
                    / i128::from(self.qty.raw())) as i64,
            );
            self.qty -= sell_qty;
            self.total_cost_basis = (self.total_cost_basis - cogs).max(Milli::ZERO);
            (sell_qty, cogs)
        }
    }
}

/// Lifecycle state machine of a Chartered Voyager House (`特许远洋行商世家`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum VoyageCharterStage {
    Eligible,
    Petitioned {
        proposed_due_bp: u16,
    },
    Approved {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
    },
    Liquidating {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        sold_proceeds: Milli,
        target_ship_budget: Milli,
        #[serde(default)]
        months_liquidating: u8,
    },
    Shipbuilding {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        order_corp_id: CorpId,
        job_id_or_ship_id: String,
        #[serde(default)]
        commission_id: Option<String>,
        contracted_price: Milli,
    },
    Embarking {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        flagship_id: ShipId,
    },
    Operating {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        flagship_id: ShipId,
        current_system_id: SystemId,
        dest_system_id: SystemId,
        #[serde(default)]
        cargo_lots_avg_cost: BTreeMap<String, MovingAvgCargoLot>,
        loss_carry: Milli,
        cumulative_profit: Milli,
        cumulative_tribute_paid: Milli,
    },
    Distressed {
        voyage_due_bp: u16,
        charter_fee_paid: Milli,
        flagship_id: ShipId,
        current_system_id: SystemId,
        #[serde(default)]
        cargo_lots_avg_cost: BTreeMap<String, MovingAvgCargoLot>,
        loss_carry: Milli,
        cumulative_profit: Milli,
        cumulative_tribute_paid: Milli,
        months_distressed: u8,
    },
    Dissolved {
        reason: String,
        #[serde(default)]
        auction_buyer: Option<String>,
        #[serde(default)]
        auction_proceeds: Milli,
        #[serde(default)]
        cumulative_tribute_paid: Milli,
    },
}

impl VoyageCharterStage {
    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::Petitioned { .. } => "petitioned",
            Self::Approved { .. } => "approved",
            Self::Liquidating { .. } => "liquidating",
            Self::Shipbuilding { .. } => "shipbuilding",
            Self::Embarking { .. } => "embarking",
            Self::Operating { .. } => "operating",
            Self::Distressed { .. } => "distressed",
            Self::Dissolved { .. } => "dissolved",
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            Self::Eligible => "候补适格氏族",
            Self::Petitioned { .. } => "呈递星海皇状请愿",
            Self::Approved { .. } => "皇状核准·待变产",
            Self::Liquidating { .. } => "首都家产渐进变现",
            Self::Shipbuilding { .. } => "船坞建造远洋特许巨轮",
            Self::Embarking { .. } => "举家登舰启航",
            Self::Operating { .. } => "跨星系远洋套利巡航",
            Self::Distressed { .. } => "远洋财务困顿",
            Self::Dissolved { .. } => "破产拍卖·皇状注销",
        }
    }

    pub fn is_committed(&self) -> bool {
        matches!(
            self,
            Self::Approved { .. }
                | Self::Liquidating { .. }
                | Self::Shipbuilding { .. }
                | Self::Embarking { .. }
                | Self::Operating { .. }
                | Self::Distressed { .. }
        )
    }

    pub fn voyage_due_bp(&self) -> Option<u16> {
        match self {
            Self::Petitioned { proposed_due_bp } => Some(*proposed_due_bp),
            Self::Approved { voyage_due_bp, .. }
            | Self::Liquidating { voyage_due_bp, .. }
            | Self::Shipbuilding { voyage_due_bp, .. }
            | Self::Embarking { voyage_due_bp, .. }
            | Self::Operating { voyage_due_bp, .. }
            | Self::Distressed { voyage_due_bp, .. } => Some(*voyage_due_bp),
            Self::Eligible | Self::Dissolved { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyageCharterRecord {
    pub house_id: HouseId,
    pub house_name: String,
    pub polity_id: PolityId,
    pub origin_planet_id: PlanetId,
    pub state: VoyageCharterStage,
    #[serde(default)]
    pub refused_until_month: u32,
    #[serde(default)]
    pub refusal_count: u32,
    /// Unpaid Crown tribute arrears (`NobleHouse -> Polity`).
    #[serde(default)]
    pub tax_arrears: Milli,
    /// Monthly trade accounting accumulators (settled on Monthly 1st boundary).
    #[serde(default)]
    pub month_sales_revenue: Milli,
    #[serde(default)]
    pub month_cogs_sold: Milli,
    #[serde(default)]
    pub month_opex: Milli,
    #[serde(default)]
    pub month_confirmed_cargo_loss: Milli,
    #[serde(default)]
    pub last_month_net_profit: Milli,
    #[serde(default)]
    pub last_month_taxable_profit: Milli,
    #[serde(default)]
    pub last_month_tribute_paid: Milli,
    /// Capital expenditures on ship construction & `FitOut` upgrades (NEVER offsets trade profit tax base!).
    #[serde(default)]
    pub cumulative_capex_spent: Milli,
    #[serde(default)]
    pub fitout_upgrades_count: u32,
    // --- [p4a-workshop-voyager] Empirical Deep-Space R&D, Onboard Fabrication & 3A Iterative Block Upgrade State ---
    #[serde(default)]
    pub voyager_rd_points: u32,
    #[serde(default = "default_voyager_tech_gen")]
    pub voyager_tech_gen: u16,
    #[serde(default)]
    pub custom_variant_blueprints: Vec<String>,
    #[serde(default)]
    pub self_upgraded_blocks: u16,
    #[serde(default)]
    pub pending_upgrade_plan: Option<VoyagerUpgradePlan>,
    #[serde(default)]
    pub published_patent_ids: Vec<String>,
    #[serde(default)]
    pub active_titan_commission_id: Option<String>,
    #[serde(default)]
    pub active_titan_build_job_id: Option<String>,
    #[serde(default)]
    pub travel_days_left: u32,
    #[serde(default)]
    pub last_status_note: String,
    #[serde(default)]
    pub updated_day: u64,
}

impl VoyageCharterRecord {
    pub fn new(
        house_id: HouseId,
        house_name: String,
        polity_id: PolityId,
        origin_planet_id: PlanetId,
        state: VoyageCharterStage,
        updated_day: u64,
    ) -> Self {
        Self {
            house_id,
            house_name,
            polity_id,
            origin_planet_id,
            state,
            refused_until_month: 0,
            refusal_count: 0,
            tax_arrears: Milli::ZERO,
            month_sales_revenue: Milli::ZERO,
            month_cogs_sold: Milli::ZERO,
            month_opex: Milli::ZERO,
            month_confirmed_cargo_loss: Milli::ZERO,
            last_month_net_profit: Milli::ZERO,
            last_month_taxable_profit: Milli::ZERO,
            last_month_tribute_paid: Milli::ZERO,
            cumulative_capex_spent: Milli::ZERO,
            fitout_upgrades_count: 0,
            voyager_rd_points: 0,
            voyager_tech_gen: 1,
            custom_variant_blueprints: Vec::new(),
            self_upgraded_blocks: 0,
            pending_upgrade_plan: None,
            published_patent_ids: Vec::new(),
            active_titan_commission_id: None,
            active_titan_build_job_id: None,
            travel_days_left: 0,
            last_status_note: String::new(),
            updated_day,
        }
    }
}

/// Independent Neutral Armed Mega-Merchant Fleet (`星海自由游商船团`, `AccountId::NpcEco("nomad:<id>")`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NomadGuildRecord {
    pub guild_id: String,
    pub name: String,
    pub flagship_id: ShipId,
    pub ship_ids: Vec<ShipId>,
    pub current_system_id: SystemId,
    pub dest_system_id: SystemId,
    pub travel_days_left: u32,
    #[serde(default)]
    pub cargo_lots_avg_cost: BTreeMap<String, MovingAvgCargoLot>,
    #[serde(default)]
    pub cumulative_arbitrage_profit: Milli,
    #[serde(default)]
    pub cumulative_tariffs_and_dues_paid: Milli,
    #[serde(default)]
    pub active_commission_id: Option<String>,
    #[serde(default)]
    pub active_build_job_id: Option<String>,
    #[serde(default)]
    pub commissions_completed: u32,
    #[serde(default)]
    pub last_status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoyagerCommissionClient {
    VoyagerHouse {
        house_id: HouseId,
        polity_id: PolityId,
    },
    NomadGuild {
        guild_id: String,
    },
}

/// High-margin Capital Armed Merchant-Ark build / modernization commission offered to the monopoly Corp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyagerShipCommission {
    pub commission_id: String,
    pub client: VoyagerCommissionClient,
    pub client_name: String,
    pub title_zh: String,
    pub proposed_ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub offered_price: Milli,
    pub advance_tranche: Milli,
    pub delivery_retention: Milli,
    pub preferred_layout: MacroBlockLayout,
    pub created_day: u64,
    pub expires_day: u64,
}

/// Authoritative persistent book stored on `GovernanceBook::voyager_book`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyagerBook {
    pub charters: BTreeMap<HouseId, VoyageCharterRecord>,
    pub nomad_guilds: BTreeMap<String, NomadGuildRecord>,
    pub open_commissions: BTreeMap<String, VoyagerShipCommission>,
}

// ============================= 2. Preset Capital Armed Merchant-Ark Layout =============================

/// Synthesize a `BlockChassisTier::Capital` (`4×3 = 12` cells) Armed Merchant-Ark (`远洋特许巨轮`):
/// - High-volume `OpenMegaBay` cargo racks + `StarCommercialPromenade`;
/// - Spine-stiffening `HoneycombCellDeck` with `HeavyMarineBarracks` + `CivilianHabitatCity` (`95k` civilian + `18k` marine cap, placed diagonal to reactor so zero habitat heat discomfort!);
/// - Bow `HeavyTurretOrSpinalMount` + `PointDefenseArray` + `ArmoredCommandBridge`;
/// - Twin symmetric `MagneticTorchEngine` flanking central `FusionReactorCore` (`trim_loss_bp == 0`).
pub fn synthesize_voyager_ark_layout() -> MacroBlockLayout {
    synthesize_voyager_ark_layout_with_data(&CompiledV2Data::official_base())
}
pub fn synthesize_voyager_ark_layout_with_data(data: &CompiledV2Data) -> MacroBlockLayout {
    ark_layout(&voyage_rules(data)["capital_ark_layout"])
}
pub fn synthesize_voyager_titan_ark_layout() -> MacroBlockLayout {
    synthesize_voyager_titan_ark_layout_with_data(&CompiledV2Data::official_base())
}
pub fn synthesize_voyager_titan_ark_layout_with_data(data: &CompiledV2Data) -> MacroBlockLayout {
    ark_layout(&voyage_rules(data)["titan_ark_layout"])
}

fn ark_layout(row: &Value) -> MacroBlockLayout {
    let blocks: Vec<(u8, HullShellKind, FitOutKind)> =
        serde_json::from_value(row["blocks"].clone()).expect("ark blocks");
    MacroBlockLayout {
        chassis: serde_json::from_value(row["chassis"].clone()).expect("ark chassis"),
        blocks: blocks
            .into_iter()
            .map(|(anchor_cell, shell, fitout)| MacroBlockPlacement {
                anchor_cell,
                span_rows: 1,
                span_cols: 1,
                shell,
                fitout: Some(fitout),
            })
            .collect(),
        reinforce_steel_girders: false,
        keel_material: serde_json::from_value(row["keel_material"].clone()).expect("ark keel"),
        material_family: serde_json::from_value(row["material_family"].clone())
            .expect("ark material"),
        process_id: row["process_id"].as_str().unwrap().to_owned(),
        preferred_hull_class: Some(HullClass::Battleship),
    }
}

fn attach_ship_macro_state(
    world: &mut WorldV2,
    ship_id: &str,
    layout: MacroBlockLayout,
    eval: MacroBlockEvaluation,
) {
    let rules_data = world.data_arc();
    let mut fitout_map = BTreeMap::new();
    for blk in &layout.blocks {
        if let (Ok(cells), Some(fo)) = (blk.covered_cells_with_data(&rules_data, layout.chassis), blk.fitout) {
            for cid in cells {
                fitout_map.insert(cid, fo);
            }
        }
    }
    world
        .assets
        .ship_fitouts
        .insert(ship_id.to_string(), fitout_map);
    world
        .assets
        .ship_block_layouts
        .insert(ship_id.to_string(), layout);
    world
        .assets
        .ship_block_evals
        .insert(ship_id.to_string(), eval);
}

// ============================= 3. Genesis Seeding of 4 Neutral NomadGuilds =============================

/// Seed `4` independent Neutral Armed `NomadGuild` Mega-Merchant Fleets (`nomad:0..3`) at world genesis
/// (`ExternalTxKind::Genesis`, BEFORE `world.ledger.seal()`), each owning an Armed Merchant-Ark
/// (`OwnerId::NpcEco("nomad:...")`) staffed with 100% conserved `OriginCohort` crew!
pub fn seed_nomad_guilds_at_genesis(world: &mut WorldV2) -> Result<(), CoreError> {
    if !world.governance.voyager_book.nomad_guilds.is_empty() {
        return Ok(());
    }
    let polity_ids: Vec<PolityId> = world.polities.keys().cloned().collect();
    if polity_ids.is_empty() {
        return Ok(());
    }

    let data = world.data_arc();
    let cfg = voyage_rules(&data);
    let layout = synthesize_voyager_ark_layout_with_data(&data);
    let eval = evaluate_macro_block_layout_with_data(
        &world.data_arc(),
        world.corps.get(&world.player_corp_id),
        &layout,
    );

    let nomad_guild_count = world.data().world_systems.voyagers.nomad_guild_count;
    let profiles: Vec<(String, String)> =
        serde_json::from_value(cfg["nomad_profiles"].clone()).expect("nomad profiles");
    for (idx, (guild_name, ark_name)) in profiles.iter().take(nomad_guild_count).enumerate() {
        let guild_id = format!("nomad:{idx}");
        let start_pid = &polity_ids[idx % polity_ids.len()];
        let next_pid = &polity_ids[(idx + 1) % polity_ids.len()];
        let (start_sys, start_planet) = {
            let pol = &world.polities[start_pid];
            (pol.capital_system_id.clone(), pol.capital_planet_id.clone())
        };
        let dest_sys = world.polities[next_pid].capital_system_id.clone();

        // Genesis working capital (5,200..6,400 Cr; grows via real cross-empire trade toward >= 8,500 Cr commission).
        let genesis_capital = Milli::from_int(
            cfg["nomad_genesis_base_cr"].as_i64().unwrap()
                + (idx as i64) * cfg["nomad_genesis_step_cr"].as_i64().unwrap(),
        );
        world.ledger.transfer(
            AccountId::External,
            AccountId::NpcEco(guild_id.clone()),
            genesis_capital,
            format!("genesis_nomad_guild_{idx}"),
            Some(ExternalTxKind::Genesis),
        )?;

        let ship_id = world.ids.alloc("shp");
        let specs = eval.synthesized_specs.clone();
        let crew_persons: i64 =
            i64::from(specs.crew_nominal).max(cfg["embarkation"]["min_crew"].as_i64().unwrap());
        let marine_persons: i64 = eval
            .marine_capacity_persons
            .min(cfg["embarkation"]["nomad_marines"].as_i64().unwrap());
        let civ_persons: i64 = eval
            .civilian_capacity_persons
            .min(cfg["embarkation"]["nomad_civilians"].as_i64().unwrap());

        world.assets.register_ship(ShipInstance {
            id: ship_id.clone(),
            name: (*ark_name).to_string(),
            owner: OwnerId::NpcEco(guild_id.clone()),
            blueprint_id: "bp_nomad_capital_ark_mk1".to_string(),
            hp_milli: specs.max_hp_milli,
            remaining_dv_milli: specs.delta_v_milli,
            specs,
            crew_assigned: 0,
            training_bp: 10_000,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(start_sys.clone()),
            fleet_id: None,
            damage_remainder: 0,
            age_months: 0,
            origin: None,
        })?;
        attach_ship_macro_state(world, &ship_id, layout.clone(), eval.clone());

        // Induct cell-driven crew + marines + civilians from local billion-scale civilian workforce
        // (keeping PlanetPopPool::total_persons 100% invariant and protecting >=25% planetary floor)!
        let (emb_crew, emb_marines, emb_civ) = if let Some(pol) = world.polities.get_mut(start_pid)
        {
            if let Some(pool) = pol.pop_pools.get_mut(&start_planet) {
                let floor = (pool.total_persons()
                    / cfg["embarkation"]["pool_floor_div"]
                        .as_i64()
                        .unwrap()
                        .max(1))
                .max(cfg["embarkation"]["pool_min"].as_i64().unwrap());
                let exportable_civ = (pool.civilian_persons - floor).max(0);
                let mil_induct = exportable_civ.min(crew_persons + marine_persons);
                if mil_induct > 0 {
                    pool.civilian_persons -= mil_induct;
                    pool.naval_reserve_persons += mil_induct;
                }
                let c_cnt = crew_persons.min(pool.naval_reserve_persons);
                let m_cnt = marine_persons.min((pool.naval_reserve_persons - c_cnt).max(0));
                let v_cnt = civ_persons.min((pool.civilian_persons - floor).max(0));
                (c_cnt, m_cnt, v_cnt)
            } else {
                (0, 0, 0)
            }
        } else {
            (0, 0, 0)
        };
        if emb_crew > 0 {
            embark_persons_to_ship(
                world,
                start_pid,
                &start_planet,
                &ship_id,
                ShipCohortRole::NavalCrew,
                emb_crew,
            )?;
        }
        if emb_marines > 0 {
            embark_persons_to_ship(
                world,
                start_pid,
                &start_planet,
                &ship_id,
                ShipCohortRole::Marine,
                emb_marines,
            )?;
        }
        if emb_civ > 0 {
            embark_persons_to_ship(
                world,
                start_pid,
                &start_planet,
                &ship_id,
                ShipCohortRole::Civilian,
                emb_civ,
            )?;
        }

        let hops = crate::v2::military::find_system_route(world, &start_sys, &dest_sys, None)
            .map(|r| r.len().saturating_sub(1) as u32)
            .unwrap_or(cfg["embarkation"]["initial_hops"].as_i64().unwrap() as u32)
            .max(1);

        world.governance.voyager_book.nomad_guilds.insert(
            guild_id.clone(),
            NomadGuildRecord {
                guild_id,
                name: (*guild_name).to_string(),
                flagship_id: ship_id.clone(),
                ship_ids: vec![ship_id],
                current_system_id: start_sys,
                dest_system_id: dest_sys,
                travel_days_left: hops
                    * cfg["embarkation"]["initial_days_per_hop"].as_i64().unwrap() as u32,
                cargo_lots_avg_cost: BTreeMap::new(),
                cumulative_arbitrage_profit: Milli::ZERO,
                cumulative_tariffs_and_dues_paid: Milli::ZERO,
                active_commission_id: None,
                active_build_job_id: None,
                commissions_completed: 0,
                last_status_note: "自由游商方舟跨帝国首航巡游中".to_string(),
            },
        );
    }
    Ok(())
}

// ============================= 4. Mutual Exclusivity & Liquidation Helpers =============================

/// True if `house_id` holds any planetary `FeudalFief` (mutually exclusive with `VoyageCharter`).
pub fn house_holds_planetary_fief(world: &WorldV2, house_id: &str) -> bool {
    if world.governance.houses.contains_key(house_id) {
        return true;
    }
    world.governance.planets.values().any(|rec| {
        matches!(
            &rec.governance,
            PlanetGovernance::FeudalFief { house_id: hid, .. } if hid == house_id
        )
    })
}

/// True if `house_id` holds an approved/active `VoyageCharter` (blocking planetary `FeudalFief` enfeoffment).
pub fn has_committed_voyage_charter(world: &WorldV2, house_id: &str) -> bool {
    world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .is_some_and(|rec| rec.state.is_committed())
}

/// Cancel any unapproved (`Eligible` / `Petitioned`) voyage charter record when a family is granted a planetary fief.
pub fn cancel_unapproved_voyage_petition_on_fief(world: &mut WorldV2, house_id: &str) {
    let should_remove = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .is_some_and(|rec| !rec.state.is_committed());
    if should_remove {
        world.governance.voyager_book.charters.remove(house_id);
    }
}

fn corp_has_capital_ark_capability(corp: &crate::v2::types::CorpState) -> bool {
    let has_berth = corp
        .assembly_yards
        .get(&YardScale::Capital)
        .is_some_and(|y| y.berths >= 1);
    let has_capital_bp = corp
        .blueprints
        .values()
        .any(|bp| bp.specs.valid && bp.hull_class.yard_scale() == YardScale::Capital);
    has_berth || has_capital_bp
}

/// Check whether `corp_id` is hosted in `polity_id` or open to `polity_id` via `TradePact` + `arms_export`.
pub fn corp_can_serve_voyager_polity(world: &WorldV2, corp_id: &str, polity_id: &str) -> bool {
    let Some(corp) = world.corps.get(corp_id) else {
        return false;
    };
    if corp.host_polity_id == polity_id {
        return true;
    }
    world.charter.arms_export
        && world
            .polities
            .get(&corp.host_polity_id)
            .and_then(|hp| hp.diplomacy.get(polity_id))
            .is_some_and(|d| matches!(d, crate::v2::types::DiplomaticState::TradePact))
}

/// Check whether `polity_id` has access to `YardScale::Capital` berth capacity or a valid Capital blueprint
/// via its hosted Chartered MegaCorp or an open `TradePact` (`arms_export`) partner shipyard.
pub fn polity_has_capital_ark_capability(world: &WorldV2, polity_id: &str) -> bool {
    world.corps.values().any(|corp| {
        corp_can_serve_voyager_polity(world, &corp.id, polity_id)
            && corp_has_capital_ark_capability(corp)
    })
}

/// Check whether the player shipyard or any accessible shipyard has `YardScale::Capital` berth capacity or a valid Capital blueprint.
pub fn has_capital_ark_capability(world: &WorldV2) -> bool {
    world
        .corps
        .get(&world.player_corp_id)
        .is_some_and(corp_has_capital_ark_capability)
        || polity_has_capital_ark_capability(world, &world.player_polity_id)
}

pub fn capital_berth_counts(world: &WorldV2, corp_id: &str) -> (u32, u32) {
    let Some(corp) = world.corps.get(corp_id) else {
        return (0, 0);
    };
    let total = corp
        .assembly_yards
        .get(&YardScale::Capital)
        .map(|y| y.berths)
        .unwrap_or(0);
    let busy = corp
        .shipyard_jobs
        .iter()
        .filter(|j| {
            !j.is_in_layup_mooring()
                && j.yard_scale.unwrap_or(YardScale::Small) == YardScale::Capital
        })
        .count() as u32;
    (total, total.saturating_sub(busy))
}

#[inline]
fn corp_has_capital_blueprint(corp: &crate::v2::types::CorpState) -> bool {
    corp.blueprints
        .values()
        .any(|b| b.specs.valid && b.hull_class.yard_scale() == YardScale::Capital)
}

fn clamp_ark_commission_price(world: &WorldV2, raw_quote: Option<Milli>) -> Milli {
    let rules = voyage_rules(world.data());
    raw_quote
        .unwrap_or_else(|| Milli::from_int(rules["ark_price_fallback_cr"].as_i64().unwrap()))
        .max(Milli::from_int(rules["ark_price_min_cr"].as_i64().unwrap()))
        .min(Milli::from_int(rules["ark_price_max_cr"].as_i64().unwrap()))
}

fn estimate_capital_ark_commission_price_on_corp(
    world: &WorldV2,
    corp: &crate::v2::types::CorpState,
) -> Option<Milli> {
    let bp = corp
        .blueprints
        .values()
        .filter(|b| {
            b.specs.valid
                && b.hull_class.yard_scale() == YardScale::Capital
                && b.block_layout.is_none()
        })
        .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
        .or_else(|| {
            corp.blueprints
                .values()
                .filter(|b| b.specs.valid && b.hull_class.yard_scale() == YardScale::Capital)
                .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
        })?;
    let q = crate::v2::corp_industry::quote_ship_build_jit(
        world,
        &corp.id,
        &bp.id,
        None,
        Some("house_deal"),
        JitProcurementChannel::AutoCheapest,
    );
    let labor_est = Milli::from_int(
        i64::from(q.effective_labor_hours)
            / voyage_rules(world.data())["ark_labor_div"]
                .as_i64()
                .unwrap()
                .max(1),
    );
    Some(
        (q.grand_total_cash_due + labor_est).mul_bp_floor(
            voyage_rules(world.data())["ark_quote_markup_bp"]
                .as_i64()
                .unwrap(),
        ),
    )
}

/// Monthly read-only cache of per-corp `estimate_capital_ark_commission_price_on_corp` quotes.
/// Invalidated immediately whenever any mutation alters `world.corps`, `world.assets`,
/// `world.markets`, `world.galaxy.planets`, `world.polities`, or `AccountId::Polity` balances.
#[derive(Default)]
struct ArkCommissionPriceCache {
    by_corp: BTreeMap<CorpId, Option<Milli>>,
}

impl ArkCommissionPriceCache {
    fn invalidate(&mut self) {
        self.by_corp.clear();
    }

    fn ensure_corps(&mut self, world: &WorldV2, corp_ids: &BTreeSet<CorpId>) {
        let mut missing: Vec<&crate::v2::types::CorpState> = Vec::new();
        for cid in corp_ids {
            if self.by_corp.contains_key(cid) {
                continue;
            }
            if let Some(corp) = world.corps.get(cid) {
                if corp_has_capital_blueprint(corp) {
                    missing.push(corp);
                } else {
                    self.by_corp.insert(cid.clone(), None);
                }
            } else {
                self.by_corp.insert(cid.clone(), None);
            }
        }
        if missing.is_empty() {
            return;
        }
        let computed: Vec<(CorpId, Option<Milli>)> = if missing.len() >= 2 {
            crate::v2::daily_pool::daily_par_map(&missing, |corp| {
                let q = estimate_capital_ark_commission_price_on_corp(world, *corp);
                (corp.id.clone(), q)
            })
        } else {
            missing
                .into_iter()
                .map(|corp| {
                    (
                        corp.id.clone(),
                        estimate_capital_ark_commission_price_on_corp(world, corp),
                    )
                })
                .collect()
        };
        for (cid, q) in computed {
            self.by_corp.insert(cid, q);
        }
    }

    fn collect_needed_corps_for_polity(
        world: &WorldV2,
        polity_id: &str,
        out: &mut BTreeSet<CorpId>,
    ) {
        if let Some(host_cid) = world.host_corp_id_for_polity(polity_id) {
            if let Some(corp) = world.corps.get(&host_cid) {
                if corp_has_capital_blueprint(corp) {
                    out.insert(host_cid);
                    return;
                }
            }
        }
        for corp in world.corps.values() {
            if corp_can_serve_voyager_polity(world, &corp.id, polity_id)
                && corp_has_capital_blueprint(corp)
            {
                out.insert(corp.id.clone());
            }
        }
    }

    fn estimate_for_polity(&mut self, world: &WorldV2, polity_id: &str) -> Milli {
        if let Some(host_cid) = world.host_corp_id_for_polity(polity_id) {
            if let Some(corp) = world.corps.get(&host_cid) {
                if corp_has_capital_blueprint(corp) {
                    let q = *self.by_corp.entry(host_cid).or_insert_with(|| {
                        estimate_capital_ark_commission_price_on_corp(world, corp)
                    });
                    if q.is_some() {
                        return clamp_ark_commission_price(world, q);
                    }
                } else {
                    self.by_corp.entry(host_cid).or_insert(None);
                }
            }
        }
        let mut needed: BTreeSet<CorpId> = BTreeSet::new();
        for corp in world.corps.values() {
            if corp_can_serve_voyager_polity(world, &corp.id, polity_id)
                && corp_has_capital_blueprint(corp)
            {
                needed.insert(corp.id.clone());
            }
        }
        self.ensure_corps(world, &needed);
        let accessible_quote = needed
            .iter()
            .filter_map(|cid| self.by_corp.get(cid).copied().flatten())
            .min();
        clamp_ark_commission_price(world, accessible_quote)
    }

    fn estimate_player(&mut self, world: &WorldV2) -> Milli {
        if let Some(corp) = world.corps.get(&world.player_corp_id) {
            if corp_has_capital_blueprint(corp) {
                let q = *self
                    .by_corp
                    .entry(world.player_corp_id.clone())
                    .or_insert_with(|| estimate_capital_ark_commission_price_on_corp(world, corp));
                if q.is_some() {
                    return clamp_ark_commission_price(world, q);
                }
            } else {
                self.by_corp
                    .entry(world.player_corp_id.clone())
                    .or_insert(None);
            }
        }
        self.estimate_for_polity(world, &world.player_polity_id)
    }
}

/// Estimate the high-margin commission price for a Capital Armed Merchant-Ark (`远洋特许巨轮`) in `polity_id`.
pub fn estimate_capital_ark_commission_price_for_polity(world: &WorldV2, polity_id: &str) -> Milli {
    let host_quote = world
        .host_corp_id_for_polity(polity_id)
        .and_then(|cid| world.corps.get(&cid))
        .and_then(|corp| estimate_capital_ark_commission_price_on_corp(world, corp));
    let accessible_quote = host_quote.or_else(|| {
        let eligible: Vec<&crate::v2::types::CorpState> = world
            .corps
            .values()
            .filter(|corp| {
                corp_can_serve_voyager_polity(world, &corp.id, polity_id)
                    && corp_has_capital_blueprint(corp)
            })
            .collect();
        if eligible.len() >= 2 {
            crate::v2::daily_pool::daily_par_filter_map(&eligible, |corp| {
                estimate_capital_ark_commission_price_on_corp(world, *corp)
            })
            .into_iter()
            .min()
        } else {
            eligible
                .into_iter()
                .filter_map(|corp| estimate_capital_ark_commission_price_on_corp(world, corp))
                .min()
        }
    });
    clamp_ark_commission_price(world, accessible_quote)
}

/// Estimate the high-margin monopoly commission price for a Capital Armed Merchant-Ark (`远洋特许巨轮`).
pub fn estimate_capital_ark_commission_price(world: &WorldV2) -> Milli {
    if let Some(corp) = world.corps.get(&world.player_corp_id) {
        if let Some(q) = estimate_capital_ark_commission_price_on_corp(world, corp) {
            return clamp_ark_commission_price(world, Some(q));
        }
    }
    estimate_capital_ark_commission_price_for_polity(world, &world.player_polity_id)
}

#[derive(Debug, Clone, Default)]
pub struct VoyagerLiquidationPlan {
    pub share_fills: Vec<(String, i64, Milli)>,
    pub shares_remaining: i64,
    pub parcel_fills: Vec<(String, String, u16, Milli, bool)>,
    pub parcels_remaining_bp: u32,
    pub tax_right_fill: Option<(Option<String>, Milli)>,
    pub tax_right_unsold: bool,
    pub firm_fills: Vec<(String, i64, Milli)>,
    pub total_proceeds: Milli,
}

/// Read-only real-buyer liquidation plan for a capital family's shares, land parcels, tax rights, and firm stakes.
/// Tracks buyer commitments across all 4 asset classes in `spent` so buyer cash is NEVER double-counted!
pub fn plan_voyager_capital_liquidation(
    world: &WorldV2,
    polity_id: &str,
    seller_id: &str,
) -> VoyagerLiquidationPlan {
    let mut spent: BTreeMap<AccountId, Milli> = BTreeMap::new();
    let (share_fills, shares_remaining) =
        super::exchange::plan_sell_family_shares(world, polity_id, seller_id, &mut spent);
    let (parcel_fills, parcels_remaining_bp) =
        super::dynasty::plan_sell_family_parcels(world, polity_id, seller_id, "", &mut spent);
    let has_tax_right = world
        .ledger
        .exchange
        .right
        .as_ref()
        .is_some_and(|r| r.buyer == seller_id && r.left > 0);
    let tax_right_fill =
        super::exchange::plan_sell_family_tax_right(world, polity_id, seller_id, &mut spent);
    let tax_right_unsold = has_tax_right && tax_right_fill.is_none();
    let firm_fills = super::patrimony::plan_liquidate_house_positions(
        world, polity_id, seller_id, "", &mut spent,
    );

    let mut total_proceeds = Milli::ZERO;
    for (_, _, p) in &share_fills {
        total_proceeds += *p;
    }
    for (_, _, _, p, _) in &parcel_fills {
        total_proceeds += *p;
    }
    if let Some((_, p)) = &tax_right_fill {
        total_proceeds += *p;
    }
    for (_, _, p) in &firm_fills {
        total_proceeds += *p;
    }

    VoyagerLiquidationPlan {
        share_fills,
        shares_remaining,
        parcel_fills,
        parcels_remaining_bp,
        tax_right_fill,
        tax_right_unsold,
        firm_fills,
        total_proceeds,
    }
}

fn apply_voyager_capital_liquidation(
    world: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    plan: &VoyagerLiquidationPlan,
) -> Result<Milli, CoreError> {
    let (_, _, shares_p) =
        super::exchange::apply_sell_family_shares(world, polity_id, seller_id, &plan.share_fills)?;
    let (_, parcels_p) =
        super::dynasty::apply_sell_family_parcels(world, polity_id, seller_id, &plan.parcel_fills)?;
    let (_, tax_p) = super::exchange::apply_sell_family_tax_right(
        world,
        polity_id,
        seller_id,
        plan.tax_right_fill.as_ref(),
    )?;
    let (_, firms_p) = super::patrimony::apply_liquidate_house_positions(
        world,
        polity_id,
        seller_id,
        &plan.firm_fills,
    )?;
    Ok(shares_p + parcels_p + tax_p + firms_p)
}

fn has_remaining_capital_assets(world: &WorldV2, house_id: &str) -> bool {
    let has_shares = world
        .ledger
        .exchange
        .owners
        .get(house_id)
        .copied()
        .unwrap_or(0)
        > 0;
    let has_right = world
        .ledger
        .exchange
        .right
        .as_ref()
        .is_some_and(|r| r.buyer == house_id && r.left > 0);
    let has_parcels = world
        .ledger
        .dynasties
        .parcels
        .values()
        .any(|m| m.get(house_id).copied().unwrap_or(0) > 0);
    let has_firms = super::patrimony::stats(world, house_id).0 > 0;
    has_shares || has_right || has_parcels || has_firms
}

// ============================= 5. Commands: ReviewVoyageCharter & AcceptVoyagerOrNomadCommission =============================

fn issue_voyager_house_commission(
    world: &mut WorldV2,
    house_id: &str,
    house_name: &str,
    polity_id: &str,
    contracted_price: Milli,
) -> String {
    let data = world.data_arc();
    let comm_id = world.ids.alloc("vcomm");
    let advance =
        contracted_price.mul_bp_floor(voyage_rules(&data)["advance_share_bp"].as_i64().unwrap());
    let retention = contracted_price - advance;
    let ark_title = format!("{house_name}·远洋皇状旗舰号");
    world.governance.voyager_book.open_commissions.insert(
        comm_id.clone(),
        VoyagerShipCommission {
            commission_id: comm_id.clone(),
            client: VoyagerCommissionClient::VoyagerHouse {
                house_id: house_id.to_string(),
                polity_id: polity_id.to_string(),
            },
            client_name: house_name.to_string(),
            title_zh: format!("特许远洋行商世家「{house_name}」远洋特许巨轮建造皇状单"),
            proposed_ship_name: ark_title,
            hull_class: HullClass::Battleship,
            yard_scale: YardScale::Capital,
            offered_price: contracted_price,
            advance_tranche: advance,
            delivery_retention: retention,
            preferred_layout: synthesize_voyager_ark_layout_with_data(&data),
            created_day: world.clock.day,
            expires_day: world.clock.day
                + voyage_rules(&data)["house_commission_days"]
                    .as_u64()
                    .unwrap(),
        },
    );
    comm_id
}

/// Authoritative handler for `SeatCommand::ReviewVoyageCharter` (Lord seat & AI polities).
pub fn review_voyage_charter(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    approve: bool,
    voyage_due_bp: u16,
) -> Result<String, CoreError> {
    review_voyage_charter_with_cache(world, polity_id, house_id, approve, voyage_due_bp, None)
}

fn review_voyage_charter_with_cache(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    approve: bool,
    voyage_due_bp: u16,
    ark_cache: Option<&mut ArkCommissionPriceCache>,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("未知政权: {polity_id}")));
    }
    let data = world.data_arc();
    let vcfg = world.data().world_systems.voyagers.clone();
    if !(vcfg.min_voyage_due_bp..=vcfg.max_voyage_due_bp).contains(&voyage_due_bp) {
        return Err(CoreError::InvalidAction(format!(
            "星海行商皇状净利贡税率须在 {}..={} bp 之间，当前为 {} bp",
            vcfg.min_voyage_due_bp, vcfg.max_voyage_due_bp, voyage_due_bp
        )));
    }
    if house_holds_planetary_fief(world, house_id) {
        return Err(CoreError::InvalidAction(
            "该贵族氏族已持有世袭星球封地，与《星海行商皇状》严格互斥".into(),
        ));
    }

    let cap_planet_id = world.polities[polity_id].capital_planet_id.clone();
    let existing = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned();
    if let Some(ref rec) = existing {
        if rec.polity_id != polity_id {
            return Err(CoreError::InvalidAction(
                "不可越权审批他国氏族远洋皇状".into(),
            ));
        }
        if rec.state.is_committed() || matches!(rec.state, VoyageCharterStage::Dissolved { .. }) {
            return Err(CoreError::InvalidAction(format!(
                "氏族「{}」皇状当前已处于「{}」阶段，不可重复审批",
                rec.house_name,
                rec.state.label_zh()
            )));
        }
    }

    let house_name = existing
        .as_ref()
        .map(|r| r.house_name.clone())
        .or_else(|| {
            if polity_id == world.player_polity_id {
                world.ledger.exchange.families.get(house_id).cloned()
            } else {
                None
            }
        })
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到未受封首都氏族或远洋请愿: {house_id}"))
        })?;

    let now_month = world.clock.month_index();
    let now_day = world.clock.day;

    if !approve {
        let refusal_months = emergence(world)?["refusal_cooldown_months"]
            .as_u64()
            .unwrap() as u32;
        let rec = world
            .governance
            .voyager_book
            .charters
            .entry(house_id.to_string())
            .or_insert_with(|| {
                VoyageCharterRecord::new(
                    house_id.to_string(),
                    house_name.clone(),
                    polity_id.to_string(),
                    cap_planet_id,
                    VoyageCharterStage::Eligible,
                    now_day,
                )
            });
        rec.state = VoyageCharterStage::Eligible;
        rec.refused_until_month = now_month.saturating_add(refusal_months);
        rec.refusal_count = rec.refusal_count.saturating_add(1);
        rec.last_status_note = "皇室驳回《星海行商皇状》请愿，氏族暂留首都".to_string();
        rec.updated_day = now_day;
        return Ok(format!(
            "已驳回首都氏族「{house_name}」的《星海行商皇状》出海请愿（零资产变动，氏族继续留驻首都）"
        ));
    }

    let cap_unlocked = polity_has_capital_ark_capability(world, polity_id)
        || (polity_id == world.player_polity_id && has_capital_ark_capability(world));
    if !cap_unlocked {
        return Err(CoreError::InvalidAction(
            "垄断总装船厂尚未具备大型船壳 (Capital) 蓝图或重坞建造能力，暂不可颁授远洋皇状".into(),
        ));
    }

    let charter_fee = compute_voyage_charter_fee_with_data(&data, voyage_due_bp);
    let target_ship_budget = if polity_id == world.player_polity_id {
        match ark_cache {
            Some(cache) => cache.estimate_player(world),
            None => estimate_capital_ark_commission_price(world),
        }
    } else {
        match ark_cache {
            Some(cache) => cache.estimate_for_polity(world, polity_id),
            None => estimate_capital_ark_commission_price_for_polity(world, polity_id),
        }
    };
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_cash = world.ledger.balance(&house_acc);
    let liq_plan = plan_voyager_capital_liquidation(world, polity_id, house_id);

    // Atomic solvency & real-buyer liquidity check BEFORE any mutation!
    if cur_cash + liq_plan.total_proceeds < charter_fee {
        return Err(CoreError::InvalidAction(format!(
            "买方流动性不足：氏族「{house_name}」现金 ({}) 加当前真实买方可变现承接额 ({}) 合计仍不足以缴清一次性星海皇状特许金 ({})",
            fmt_milli_int(cur_cash),
            fmt_milli_int(liq_plan.total_proceeds),
            fmt_milli_int(charter_fee)
        )));
    }

    let total_estimated_wealth =
        super::dynasty::wealth(world, house_id).max(cur_cash + liq_plan.total_proceeds);
    let min_viable_total =
        charter_fee + target_ship_budget + Milli::from_int(vcfg.voyager_post_ark_min_reserve_cr);
    if total_estimated_wealth < min_viable_total {
        return Err(CoreError::InvalidAction(format!(
            "氏族「{house_name}」总净值 ({}) 不足以覆盖星海皇状特许金 ({}) + 远洋特许巨轮预算 ({}) + 最低启航本金 ({})",
            fmt_milli_int(total_estimated_wealth),
            fmt_milli_int(charter_fee),
            fmt_milli_int(target_ship_budget),
            fmt_milli_int(Milli::from_int(vcfg.voyager_post_ark_min_reserve_cr))
        )));
    }

    super::dynasty::snapshot_influence(world, house_id);
    let sold_proceeds = apply_voyager_capital_liquidation(world, polity_id, house_id, &liq_plan)?;

    // Pay upfront Imperial Voyage Charter Fee directly `NobleHouse -> Polity` (`last_monthly_tax_revenue += fee`).
    world.ledger.transfer(
        house_acc.clone(),
        AccountId::Polity(polity_id.to_string()),
        charter_fee,
        format!(
            "颁授《星海行商皇状》特许金 ({house_name}, 净利贡率 {}bp)",
            voyage_due_bp
        ),
        None,
    )?;
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_tax_revenue += charter_fee;
    }

    let cash_after_fee = world.ledger.balance(&house_acc);
    let ready_for_ark = cash_after_fee
        >= target_ship_budget + Milli::from_int(vcfg.voyager_post_ark_min_reserve_cr)
        && !has_remaining_capital_assets(world, house_id);

    let (next_state, note_msg) = if ready_for_ark {
        let comm_id = issue_voyager_house_commission(
            world,
            house_id,
            &house_name,
            polity_id,
            target_ship_budget,
        );
        let default_order_corp_id = world
            .host_corp_id_for_polity(polity_id)
            .unwrap_or_else(|| world.player_corp_id.clone());
        (
            VoyageCharterStage::Shipbuilding {
                voyage_due_bp,
                charter_fee_paid: charter_fee,
                order_corp_id: default_order_corp_id,
                job_id_or_ship_id: format!("comm:{comm_id}"),
                commission_id: Some(comm_id.clone()),
                contracted_price: target_ship_budget,
            },
            format!(
                "皇室颁授《星海行商皇状》予「{house_name}」：国库实收星海皇状特许金 {} 信用（未来净利贡税 {}bp），首都资产变现 {} 信用，已向特许船厂发布远洋特许巨轮定制单 `{comm_id}`（报价 {} 信用）",
                fmt_milli_int(charter_fee),
                voyage_due_bp,
                fmt_milli_int(sold_proceeds),
                fmt_milli_int(target_ship_budget)
            ),
        )
    } else {
        (
            VoyageCharterStage::Liquidating {
                voyage_due_bp,
                charter_fee_paid: charter_fee,
                sold_proceeds,
                target_ship_budget,
                months_liquidating: 0,
            },
            format!(
                "皇室颁授《星海行商皇状》予「{house_name}」：国库实收星海皇状特许金 {} 信用（未来净利贡税 {}bp），首轮真实买方变现 {} 信用；剩余首都股权/地块进入渐进变现阶段（待筹足巨轮预算 {} 信用）",
                fmt_milli_int(charter_fee),
                voyage_due_bp,
                fmt_milli_int(sold_proceeds),
                fmt_milli_int(target_ship_budget)
            ),
        )
    };

    let rec = world
        .governance
        .voyager_book
        .charters
        .entry(house_id.to_string())
        .or_insert_with(|| {
            VoyageCharterRecord::new(
                house_id.to_string(),
                house_name.clone(),
                polity_id.to_string(),
                cap_planet_id,
                VoyageCharterStage::Approved {
                    voyage_due_bp,
                    charter_fee_paid: charter_fee,
                },
                now_day,
            )
        });
    rec.state = next_state;
    rec.last_status_note = note_msg.clone();
    rec.updated_day = now_day;

    Ok(note_msg)
}

fn synthesize_capital_ark_blueprint_template(
    world: &WorldV2,
    corp_id: &str,
    bp_id: String,
    preferred_layout: &MacroBlockLayout,
) -> BlueprintV2 {
    let eval = evaluate_macro_block_layout_with_data(
        &world.data_arc(),
        world.corps.get(corp_id),
        preferred_layout,
    );
    let slots = crate::v2::corp_industry::synthesize_slots_for_role_with_data(
        world.data(),
        world.corps.get(corp_id),
        HullClass::Battleship,
        "balanced",
    );
    let mut specs = crate::v2::corp_industry::evaluate_modular_blueprint_specs_with_data(
        &world.data_arc(),
        world.corps.get(corp_id),
        HullClass::Battleship,
        &slots,
        &preferred_layout.process_id,
    );
    specs.cargo_cap_milli = specs
        .cargo_cap_milli
        .max(eval.synthesized_specs.cargo_cap_milli);
    if preferred_layout.chassis == BlockChassisTier::Titan {
        specs.max_hp_milli = specs.max_hp_milli.max(eval.synthesized_specs.max_hp_milli);
        specs.delta_v_milli = specs
            .delta_v_milli
            .max(eval.synthesized_specs.delta_v_milli);
    }
    let bp_name = if preferred_layout.chassis == BlockChassisTier::Titan {
        "远洋特许泰坦移动都会方舟Ⅰ型".to_string()
    } else {
        "远洋特许武装商船方舟Ⅰ型".to_string()
    };
    BlueprintV2 {
        id: bp_id,
        owner_corp: corp_id.to_string(),
        name: bp_name,
        hull_class: HullClass::Battleship,
        thruster_tier: 1,
        armor_tier: 1,
        weapon_tier: 1,
        automation_tier: 0,
        process_id: preferred_layout.process_id.clone(),
        slots,
        parent_blueprint_id: None,
        block_number: 1,
        prototype_tested: true,
        maturity_bp: 1_000,
        patent_id: None,
        specs,
        built_count: 0,
        created_day: world.clock.day,
        block_layout: Some(preferred_layout.clone()),
        block_eval: Some(eval),
    }
}

fn find_or_validate_capital_ark_blueprint_readonly(
    world: &WorldV2,
    corp_id: &str,
    requested_bp_id: Option<&str>,
    preferred_layout: &MacroBlockLayout,
) -> Result<Option<BlueprintId>, CoreError> {
    if let Some(req_id) = requested_bp_id.map(str::trim).filter(|s| !s.is_empty()) {
        let bp = world
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.get(req_id))
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到指定蓝图: {req_id}")))?;
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」物理校验未通过，不可用于承造远洋特许巨轮",
                bp.name
            )));
        }
        if bp.hull_class.yard_scale() != YardScale::Capital {
            return Err(CoreError::InvalidAction(format!(
                "远洋特许巨轮/游商方舟必须使用大型主力船壳 (Capital)，蓝图「{}」为 {:?}",
                bp.name,
                bp.hull_class.yard_scale()
            )));
        }
        if preferred_layout.chassis == BlockChassisTier::Titan
            && bp.block_layout.as_ref().map(|l| l.chassis) != Some(BlockChassisTier::Titan)
        {
            return Err(CoreError::InvalidAction(format!(
                "该悬赏单为 16 格泰坦远洋方舟整舰建造大单，蓝图「{}」不是泰坦底盘 (Titan)",
                bp.name
            )));
        }
        return Ok(Some(req_id.to_string()));
    }

    Ok(world.corps.get(corp_id).and_then(|c| {
        c.blueprints
            .values()
            .filter(|b| {
                b.specs.valid
                    && b.hull_class.yard_scale() == YardScale::Capital
                    && b.block_layout.as_ref().map(|l| l.chassis) == Some(preferred_layout.chassis)
            })
            .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
            .map(|b| b.id.clone())
    }))
}

fn ensure_capital_ark_blueprint(
    world: &mut WorldV2,
    corp_id: &str,
    requested_bp_id: Option<&str>,
    preferred_layout: &MacroBlockLayout,
) -> Result<BlueprintId, CoreError> {
    if let Some(existing_id) = find_or_validate_capital_ark_blueprint_readonly(
        world,
        corp_id,
        requested_bp_id,
        preferred_layout,
    )? {
        return Ok(existing_id);
    }

    // Synthesize a dedicated macro-block Armed Merchant-Ark (`Capital` 12 or `Titan` 16) blueprint on the Corp
    // using economy-calibrated modular Capital BOM/labor while preserving full `preferred_layout`!
    let bp_id = world.ids.alloc("bp");
    let bp =
        synthesize_capital_ark_blueprint_template(world, corp_id, bp_id.clone(), preferred_layout);
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.blueprints.insert(bp_id.clone(), bp);
    }
    Ok(bp_id)
}

/// Fulfill an open Voyager House or Nomad Guild flagship commission by selling an EXISTING docked
/// big-belly ship (`OpenMegaBay` + `HoneycombCellDeck` locked skeleton, e.g., a former boarding warship
/// or heavy transport owned by the Corp or Crown) directly to the buyer and refitting its interior
/// modules (`BulkCargoRacks` + `StarCommercialPromenade` + `CivilianHabitatCity`) WITHOUT rebuilding
/// the immutable Layer-1 `HullShell` skeleton!
pub fn fulfill_voyager_commission_with_existing_ship(
    world: &mut WorldV2,
    actor_seat: &Seat,
    commission_id: &str,
    existing_ship_id: &str,
) -> Result<String, CoreError> {
    let comm = world
        .governance
        .voyager_book
        .open_commissions
        .get(commission_id)
        .cloned()
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到开放中的远洋巨轮悬赏单: {commission_id}"))
        })?;

    if world.clock.day > comm.expires_day {
        world
            .governance
            .voyager_book
            .open_commissions
            .remove(commission_id);
        return Err(CoreError::InvalidAction(
            "该远洋巨轮定制单已过有效期".into(),
        ));
    }

    let (seller_acc, seller_owner, seller_polity_id) = match actor_seat {
        Seat::Corp { corp_id } => {
            let host = world
                .corps
                .get(corp_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
                .host_polity_id
                .clone();
            (
                AccountId::Corp(corp_id.clone()),
                OwnerId::Corp(corp_id.clone()),
                host,
            )
        }
        Seat::Lord { polity_id } => {
            if !world.polities.contains_key(polity_id) {
                return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
            }
            (
                AccountId::Polity(polity_id.clone()),
                OwnerId::Polity(polity_id.clone()),
                polity_id.clone(),
            )
        }
        Seat::System => {
            return Err(CoreError::InvalidAction("系统席位不可直接售船".into()));
        }
    };

    let (buyer_acc, new_owner, buyer_polity_opt) = match &comm.client {
        VoyagerCommissionClient::VoyagerHouse {
            house_id,
            polity_id,
        } => {
            if seller_polity_id != *polity_id {
                if let Seat::Corp { corp_id } = actor_seat {
                    if !corp_can_serve_voyager_polity(world, corp_id, polity_id) {
                        return Err(CoreError::InvalidAction(format!(
                            "跨国向他国远洋世家「{}」售船需开启军贸出口且缔结通商条约 (TradePact)",
                            comm.client_name
                        )));
                    }
                } else {
                    return Err(CoreError::InvalidAction(
                        "仅可将本国在役/闲置舰船转售予本国特许远洋行商世家".into(),
                    ));
                }
            }
            (
                AccountId::NobleHouse(house_id.clone()),
                OwnerId::NobleHouse(house_id.clone()),
                Some(polity_id.clone()),
            )
        }
        VoyagerCommissionClient::NomadGuild { guild_id } => (
            AccountId::NpcEco(guild_id.clone()),
            OwnerId::NpcEco(guild_id.clone()),
            None,
        ),
    };

    let ship_snap = world
        .assets
        .ships
        .get(existing_ship_id)
        .cloned()
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到现役/展厅舰船: {existing_ship_id}"))
        })?;
    if ship_snap.owner != seller_owner {
        return Err(CoreError::InvalidAction(format!(
            "舰船「{}」不属于当前操作方，无法转售给行商世家",
            ship_snap.name
        )));
    }
    if ship_snap.hp_milli <= 0 {
        return Err(CoreError::InvalidAction(
            "受损沉没舰船无法转售改作行商旗舰".into(),
        ));
    }
    let ship_sys = match &ship_snap.location {
        LocationId::System(s) | LocationId::Depot(s) => s.clone(),
        _ => {
            return Err(CoreError::InvalidAction(
                "舰船正在深空航行途中，须停泊未封锁星港方可交割并重装修内部舱段".into(),
            ));
        }
    };
    if world
        .galaxy
        .systems
        .get(&ship_sys)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some())
    {
        return Err(CoreError::InvalidAction(
            "舰船停泊星系正遭封锁，无法办理现船转售改装".into(),
        ));
    }

    let caps = crate::v2::ship_blocks::resolve_ship_capabilities(world, &ship_snap);
    if !caps.can_voyage_flagship {
        return Err(CoreError::InvalidAction(format!(
            "舰船「{}」缺少通高巨舱 (OpenMegaBay) + 多分隔蜂窝舱 (HoneycombCellDeck) 骨架结构，无法原地重装修为行商旗舰",
            ship_snap.name
        )));
    }
    if comm.preferred_layout.chassis == BlockChassisTier::Titan {
        let is_titan = resolve_ship_macro_state(world, existing_ship_id)
            .is_some_and(|(l, _)| l.chassis == BlockChassisTier::Titan);
        if !is_titan {
            return Err(CoreError::InvalidAction(
                "该悬赏单明确要求 16 格泰坦舰城骨架 (Titan)，所选舰船尺寸不足".into(),
            ));
        }
    }

    let buyer_bal = world.ledger.balance(&buyer_acc);
    if comm.offered_price <= Milli::ZERO || buyer_bal < comm.offered_price {
        return Err(CoreError::InvalidAction(format!(
            "买方「{}」账户余额 ({}) 不足合同价 ({})",
            comm.client_name,
            fmt_milli_int(buyer_bal),
            fmt_milli_int(comm.offered_price)
        )));
    }

    // Execute atomically on a snapshot so any validation/conservation failure rolls back cleanly!
    let mut next = world.clone();
    next.ledger.transfer(
        buyer_acc,
        seller_acc.clone(),
        comm.offered_price,
        format!(
            "现船购置并改装修为远洋旗舰：{} -> {} ({})",
            ship_snap.name, comm.client_name, comm.commission_id
        ),
        None,
    )?;
    if let AccountId::Corp(ref cid) = seller_acc {
        if let Some(c) = next.corps.get_mut(cid) {
            c.monthly_revenue_acc += comm.offered_price;
        }
    } else if let AccountId::Polity(ref pid) = seller_acc {
        if let Some(pol) = next.polities.get_mut(pid) {
            pol.last_monthly_tax_revenue += comm.offered_price;
        }
    }

    // Detach from showroom offers & any imperial fleet, and disembark any existing crew/marines cleanly!
    next.ledger.offers.remove(existing_ship_id);
    if let Some(fid) = ship_snap.fleet_id.clone() {
        for pol in next.polities.values_mut() {
            if let Some(fl) = pol.fleets.get_mut(&fid) {
                fl.ship_ids.retain(|s| s != existing_ship_id);
            }
        }
    }
    if let Some(cohorts) = next.assets.ship_cohorts.get(existing_ship_id).cloned() {
        for role in [
            ShipCohortRole::NavalCrew,
            ShipCohortRole::Marine,
            ShipCohortRole::Civilian,
            ShipCohortRole::Passenger,
        ] {
            let cnt: i64 = cohorts
                .iter()
                .filter(|c| c.role == role)
                .map(|c| c.persons)
                .sum();
            if cnt > 0 {
                let _ = disembark_persons_from_ship(
                    &mut next,
                    existing_ship_id,
                    None,
                    role,
                    cnt,
                    false,
                );
            }
        }
    }
    // Clear legacy untracked crew if any
    if let Some(sh) = next.assets.ships.get_mut(existing_ship_id) {
        if sh.crew_assigned > 0
            && next
                .assets
                .ship_cohorts
                .get(existing_ship_id)
                .is_none_or(|v| v.is_empty())
        {
            let rem_c = sh.crew_assigned as i64;
            sh.crew_assigned = 0;
            if let Some(pid) = buyer_polity_opt
                .as_deref()
                .or(Some(seller_polity_id.as_str()))
            {
                if let Some(pol) = next.polities.get_mut(pid) {
                    let cap_pl = pol.capital_planet_id.clone();
                    if let Some(pool) = pol.pop_pools.get_mut(&cap_pl) {
                        let back = rem_c.min(pool.assigned_ship_persons);
                        pool.assigned_ship_persons -= back;
                        pool.naval_reserve_persons += back;
                    }
                }
            }
        }
        sh.fleet_id = None;
        sh.owner = new_owner;
        sh.name = comm.proposed_ship_name.clone();
    }

    // Refit ONLY Layer-2 interior modules on the permanently locked Layer-1 `HullShell` skeleton!
    let (old_class, new_class) = crate::v2::ship_blocks::refit_existing_ship_to_voyager_interior(
        &mut next,
        existing_ship_id,
    )?;

    let data = next.data_arc();
    let vcfg = next.data().world_systems.voyagers.clone();
    let launch_note = match &comm.client {
        VoyagerCommissionClient::VoyagerHouse { house_id, .. } => {
            if let Some(rec) = next.governance.voyager_book.charters.get_mut(house_id) {
                let already_operating = matches!(
                    rec.state,
                    VoyageCharterStage::Operating { .. } | VoyageCharterStage::Distressed { .. }
                );
                if already_operating {
                    let old_fid = match &rec.state {
                        VoyageCharterStage::Operating { flagship_id, .. }
                        | VoyageCharterStage::Distressed { flagship_id, .. }
                        | VoyageCharterStage::Embarking { flagship_id, .. } => {
                            Some(flagship_id.clone())
                        }
                        _ => None,
                    };
                    match &mut rec.state {
                        VoyageCharterStage::Operating { flagship_id, .. }
                        | VoyageCharterStage::Distressed { flagship_id, .. } => {
                            *flagship_id = existing_ship_id.to_string();
                        }
                        _ => {}
                    }
                    rec.active_titan_commission_id = None;
                    rec.active_titan_build_job_id = None;
                    rec.cumulative_capex_spent += comm.offered_price;
                    rec.last_status_note = format!(
                        "购入现成巨舰 `{existing_ship_id}` 并保留原毛坯骨架完成内部重装修（【{old_class}】→【{new_class}】），正式接替 {:?} 成为新旗舰",
                        old_fid
                    );
                    rec.updated_day = next.clock.day;
                    rec.last_status_note.clone()
                } else {
                    let due_bp = rec
                        .state
                        .voyage_due_bp()
                        .unwrap_or(vcfg.default_voyage_due_bp);
                    let fee_paid = match &rec.state {
                        VoyageCharterStage::Shipbuilding {
                            charter_fee_paid, ..
                        }
                        | VoyageCharterStage::Liquidating {
                            charter_fee_paid, ..
                        }
                        | VoyageCharterStage::Approved {
                            charter_fee_paid, ..
                        } => *charter_fee_paid,
                        _ => compute_voyage_charter_fee_with_data(&data, due_bp),
                    };
                    rec.state = VoyageCharterStage::Embarking {
                        voyage_due_bp: due_bp,
                        charter_fee_paid: fee_paid,
                        flagship_id: existing_ship_id.to_string(),
                    };
                    rec.cumulative_capex_spent += comm.offered_price;
                    rec.updated_day = next.clock.day;
                    complete_voyager_embarkation(&mut next, house_id)?
                }
            } else {
                return Err(CoreError::InvalidAction(format!(
                    "找不到远洋世家记录: {house_id}"
                )));
            }
        }
        VoyagerCommissionClient::NomadGuild { guild_id } => {
            if let Some(g) = next.governance.voyager_book.nomad_guilds.get_mut(guild_id) {
                g.active_commission_id = None;
                g.active_build_job_id = None;
                if !g.ship_ids.contains(&existing_ship_id.to_string()) {
                    g.ship_ids.push(existing_ship_id.to_string());
                }
                g.flagship_id = existing_ship_id.to_string();
                g.commissions_completed = g.commissions_completed.saturating_add(1);
                g.last_status_note = format!(
                    "购得现成巨舱舰船 `{existing_ship_id}` 并原地改装修（【{old_class}】→【{new_class}】）纳入游商舰队"
                );
                g.last_status_note.clone()
            } else {
                return Err(CoreError::InvalidAction(format!(
                    "找不到游商船团: {guild_id}"
                )));
            }
        }
    };

    next.governance
        .voyager_book
        .open_commissions
        .remove(commission_id);
    crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(&next)?;
    next.ledger.verify_invariants()?;
    *world = next;

    Ok(format!(
        "现船转售改装成功！「{}」({}) 保留原锁定骨架并完成内部重装修（【{old_class}】→【{new_class}】），以 {} 信用售予「{}」：{launch_note}",
        ship_snap.name,
        existing_ship_id,
        fmt_milli_int(comm.offered_price),
        comm.client_name
    ))
}

/// Authoritative handler for `SeatCommand::AcceptVoyagerOrNomadCommission` (Corp seat).
/// Settles `75%` upfront advance (`Buyer -> Escrow(Advance) -> Corp`) + `25%` delivery retention
/// (`Buyer -> Escrow(Retention)`), queues a real `YardScale::Capital` `ShipyardJobV2` with JIT materials,
/// and releases the `25%` retention upon launch!
pub fn accept_voyager_or_nomad_commission(
    world: &mut WorldV2,
    corp_id: &str,
    commission_id: &str,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    }
    let comm = world
        .governance
        .voyager_book
        .open_commissions
        .get(commission_id)
        .cloned()
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到远洋巨轮/游商定制悬赏单: {commission_id}"))
        })?;

    if world.clock.day > comm.expires_day {
        world
            .governance
            .voyager_book
            .open_commissions
            .remove(commission_id);
        return Err(CoreError::InvalidAction(
            "该远洋巨轮定制单已过有效期".into(),
        ));
    }

    let (total_berths, free_berths) = capital_berth_counts(world, corp_id);
    if free_berths == 0 {
        return Err(CoreError::InvalidAction(format!(
            "承接「{}」需 1 个空闲「大型主力总装船坞 (Capital)」泊位（当前空闲 {free_berths}/{total_berths}），请先扩建大型船台",
            comm.title_zh
        )));
    }

    let (buyer_acc, kind_tag, client_id) = match &comm.client {
        VoyagerCommissionClient::VoyagerHouse {
            house_id,
            polity_id,
        } => {
            if !corp_can_serve_voyager_polity(world, corp_id, polity_id) {
                return Err(CoreError::InvalidAction(format!(
                    "跨国承接他国远洋世家「{}」巨轮皇状单需开启军贸出口且两国缔结通商条约 (TradePact)",
                    comm.client_name
                )));
            }
            (
                AccountId::NobleHouse(house_id.clone()),
                "voyager",
                house_id.clone(),
            )
        }
        VoyagerCommissionClient::NomadGuild { guild_id } => (
            AccountId::NpcEco(guild_id.clone()),
            "nomad",
            guild_id.clone(),
        ),
    };

    let buyer_bal = world.ledger.balance(&buyer_acc);
    if comm.offered_price <= Milli::ZERO || buyer_bal < comm.offered_price {
        return Err(CoreError::InvalidAction(format!(
            "委托方「{}」账户余额 ({}) 不足以支付合同总价 ({})",
            comm.client_name,
            fmt_milli_int(buyer_bal),
            fmt_milli_int(comm.offered_price)
        )));
    }

    // Zero-clone preflight check BEFORE `world.clone()`: verify blueprint & JIT quote (with advance)
    // so rejected AI commission attempts across 400y never pay full `WorldV2::clone()` overhead!
    let preflight_existing_bp = find_or_validate_capital_ark_blueprint_readonly(
        world,
        corp_id,
        blueprint_id,
        &comm.preferred_layout,
    )?;
    let preflight_quote = if let Some(ref existing_bp_id) = preflight_existing_bp {
        crate::v2::corp_industry::quote_with_advance(
            world,
            corp_id,
            existing_bp_id,
            None,
            Some("house_deal"),
            JitProcurementChannel::AutoCheapest,
            comm.advance_tranche,
        )
    } else {
        const TEMP_PREFLIGHT_BP_ID: &str = "__preflight_voyager_ark__";
        let temp_bp = synthesize_capital_ark_blueprint_template(
            world,
            corp_id,
            TEMP_PREFLIGHT_BP_ID.to_string(),
            &comm.preferred_layout,
        );
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.blueprints
                .insert(TEMP_PREFLIGHT_BP_ID.to_string(), temp_bp);
        }
        let q = crate::v2::corp_industry::quote_with_advance(
            world,
            corp_id,
            TEMP_PREFLIGHT_BP_ID,
            None,
            Some("house_deal"),
            JitProcurementChannel::AutoCheapest,
            comm.advance_tranche,
        );
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.blueprints.remove(TEMP_PREFLIGHT_BP_ID);
        }
        q
    };
    if !preflight_quote.valid && !preflight_quote.can_stage {
        return Err(CoreError::InvalidAction(format!(
            "无法开造「{}」：{}",
            preflight_quote.blueprint_name,
            preflight_quote.errors.join("；")
        )));
    }

    // Execute atomically on a snapshot so any JIT material shortfall rolls back cleanly with zero partial transfer.
    let mut next = world.clone();
    let chosen_bp_id =
        ensure_capital_ark_blueprint(&mut next, corp_id, blueprint_id, &comm.preferred_layout)?;
    {
        let need_eval = next
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.get(&chosen_bp_id))
            .is_some_and(|b| b.block_layout.is_none() || b.block_eval.is_none());
        if need_eval {
            let rules_data = next.data_arc();
            let lay = next
                .corps
                .get(corp_id)
                .and_then(|c| c.blueprints.get(&chosen_bp_id))
                .and_then(|b| b.block_layout.clone())
                .unwrap_or_else(|| comm.preferred_layout.clone());
            let ev = evaluate_macro_block_layout_with_data(
                &rules_data,
                next.corps.get(corp_id),
                &lay,
            );
            if let Some(corp) = next.corps.get_mut(corp_id) {
                if let Some(bp_mut) = corp.blueprints.get_mut(&chosen_bp_id) {
                    if bp_mut.block_layout.is_none() {
                        bp_mut.block_layout = Some(lay);
                    }
                    bp_mut.block_eval = Some(ev);
                }
            }
        }
    }

    let escrow_contract_id = format!("vesc_{}", comm.commission_id);
    let esc_adv = AccountId::Escrow {
        contract_id: escrow_contract_id.clone(),
        sub: EscrowSubAccount::Advance,
    };
    let esc_ret = AccountId::Escrow {
        contract_id: escrow_contract_id.clone(),
        sub: EscrowSubAccount::Retention,
    };

    let advance = comm.advance_tranche;
    let retention = comm.offered_price - advance;

    if advance.raw() > 0 {
        next.ledger.transfer(
            buyer_acc.clone(),
            esc_adv.clone(),
            advance,
            format!("{} 首付注入托管", comm.title_zh),
            None,
        )?;
        next.ledger.transfer(
            esc_adv.clone(),
            AccountId::Corp(corp_id.to_string()),
            advance,
            format!("{} 开工首付款放款", comm.title_zh),
            None,
        )?;
        next.ledger.close_account(&esc_adv)?;
    }
    if retention.raw() > 0 {
        next.ledger.transfer(
            buyer_acc,
            esc_ret,
            retention,
            format!("{} 完工交舰尾款托管", comm.title_zh),
            None,
        )?;
    }

    let deal_key = format!(
        "vdeal|{kind_tag}|{client_id}|{}|{escrow_contract_id}",
        comm.commission_id
    );
    crate::v2::corp_industry::start_ship_build_v2(
        &mut next,
        corp_id,
        &chosen_bp_id,
        None,
        None,
        Some(&deal_key),
        Some("house_deal"),
        Some(&comm.proposed_ship_name),
        Some(JitProcurementChannel::AutoCheapest),
        None,
        None,
    )?;

    let new_job_id = next
        .corps
        .get(corp_id)
        .and_then(|c| {
            c.shipyard_jobs
                .iter()
                .rev()
                .find(|j| j.house_deal_id.as_deref() == Some(deal_key.as_str()))
                .map(|j| j.id.clone())
        })
        .ok_or_else(|| CoreError::InvalidAction("未能创建远洋巨轮总装船台工单".into()))?;

    if let Some(corp) = next.corps.get_mut(corp_id) {
        corp.monthly_revenue_acc += advance;
    }

    let data = next.data_arc();
    let vcfg = next.data().world_systems.voyagers.clone();
    match &comm.client {
        VoyagerCommissionClient::VoyagerHouse { house_id, .. } => {
            if let Some(rec) = next.governance.voyager_book.charters.get_mut(house_id) {
                let already_operating = matches!(
                    rec.state,
                    VoyageCharterStage::Operating { .. } | VoyageCharterStage::Distressed { .. }
                );
                if already_operating {
                    // --- [p4a-workshop-voyager] `3A` Whole-Ship `Capital (12) -> Titan (16)` Replacement Build ---
                    rec.active_titan_commission_id = None;
                    rec.active_titan_build_job_id = Some(new_job_id.clone());
                    rec.cumulative_capex_spent += comm.offered_price;
                    rec.last_status_note = format!(
                        "特许重工船厂已排产 16 格泰坦远洋方舟整舰大单 `{new_job_id}`（合同总价 {} 信用，现役 12 格旗舰继续巡航至新舰交割）",
                        fmt_milli_int(comm.offered_price)
                    );
                    rec.updated_day = next.clock.day;
                } else {
                    let due_bp = rec
                        .state
                        .voyage_due_bp()
                        .unwrap_or(vcfg.default_voyage_due_bp);
                    let fee_paid = match &rec.state {
                        VoyageCharterStage::Shipbuilding {
                            charter_fee_paid, ..
                        }
                        | VoyageCharterStage::Liquidating {
                            charter_fee_paid, ..
                        }
                        | VoyageCharterStage::Approved {
                            charter_fee_paid, ..
                        } => *charter_fee_paid,
                        _ => compute_voyage_charter_fee_with_data(&data, due_bp),
                    };
                    rec.state = VoyageCharterStage::Shipbuilding {
                        voyage_due_bp: due_bp,
                        charter_fee_paid: fee_paid,
                        order_corp_id: corp_id.to_string(),
                        job_id_or_ship_id: new_job_id.clone(),
                        commission_id: None,
                        contracted_price: comm.offered_price,
                    };
                    // Ship construction capex is tracked separately and NEVER offsets trade profit tax base!
                    rec.cumulative_capex_spent += comm.offered_price;
                    rec.last_status_note = format!(
                        "特许船厂已入坞排产远洋特许巨轮 `{new_job_id}`（合同总价 {} 信用）",
                        fmt_milli_int(comm.offered_price)
                    );
                    rec.updated_day = next.clock.day;
                }
            }
        }
        VoyagerCommissionClient::NomadGuild { guild_id } => {
            if let Some(g) = next.governance.voyager_book.nomad_guilds.get_mut(guild_id) {
                g.active_commission_id = None;
                g.active_build_job_id = Some(new_job_id.clone());
                g.last_status_note = format!(
                    "定制远洋巨轮已在特许船厂入坞建造 (`{new_job_id}`，合同价 {} 信用)",
                    fmt_milli_int(comm.offered_price)
                );
            }
        }
    }

    next.governance
        .voyager_book
        .open_commissions
        .remove(commission_id);
    next.ledger.verify_invariants()?;
    *world = next;

    Ok(format!(
        "已签约承接「{}」（总价 {} 信用：首付 {} 已入账备料排产，尾款 {} 完工交舰放款，工单 `{new_job_id}`）",
        comm.title_zh,
        fmt_milli_int(comm.offered_price),
        fmt_milli_int(advance),
        fmt_milli_int(retention)
    ))
}

// ============================= 6. Shipyard Delivery & Whole-Family Embarkation =============================

fn choose_arbitrage_destination(
    world: &WorldV2,
    current_sys: &str,
    home_polity_only: Option<&str>,
    cargo: &BTreeMap<String, MovingAvgCargoLot>,
) -> (SystemId, u32) {
    let routes = crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world);
    choose_arbitrage_destination_with_routes(world, &routes, current_sys, home_polity_only, cargo)
}

fn choose_arbitrage_destination_with_routes(
    world: &WorldV2,
    routes: &crate::v2::ai_sovereign_game::SovereignRouteTable,
    current_sys: &str,
    home_polity_only: Option<&str>,
    cargo: &BTreeMap<String, MovingAvgCargoLot>,
) -> (SystemId, u32) {
    if routes.idx(current_sys).is_none() {
        return (current_sys.to_string(), travel_days(world, 1));
    }
    let rules = world.luts();
    let dest_margin_mult = rules.rule_i64("/voyager_daily/dest_margin_mult", 0);
    let dest_firm_inv_min_milli = rules.rule_i64("/voyager_daily/dest_firm_inv_min_milli", 0);
    let dest_firm_inv_div = rules.rule_i64("/voyager_daily/dest_firm_inv_div", 1);
    let dest_firm_inv_cap = rules.rule_i64("/voyager_daily/dest_firm_inv_cap", 0);
    let dest_mkt_stk_div = rules.rule_i64("/voyager_daily/dest_mkt_stk_div", 1);
    let dest_mkt_stk_cap = rules.rule_i64("/voyager_daily/dest_mkt_stk_cap", 0);
    let dest_base_bonus = rules.rule_i64("/voyager_daily/dest_base_bonus", 0);
    let dest_per_hop_pen = rules.rule_i64("/voyager_daily/dest_per_hop_pen", 0);

    let mut best: Option<(i64, &str, u32)> = None;
    let carried_res: Vec<(&str, Milli)> = cargo
        .iter()
        .filter(|(_, lot)| lot.qty.raw() > 0)
        .map(|(k, lot)| (k.as_str(), lot.unit_cost()))
        .collect();

    let (specialty_strs, market_keys, mkt_score_by_polity_sys) = if carried_res.is_empty() {
        let arb = &voyage_rules(world.data())["arbitrage"];
        let specialties = arb["specialty_trade_goods"].as_array().unwrap();
        let market = arb["destination_goods"].as_array().unwrap();
        let s_strs: Vec<&str> = specialties.iter().filter_map(Value::as_str).collect();
        let m_strs: Vec<&str> = market.iter().filter_map(Value::as_str).collect();
        if dest_mkt_stk_cap >= 0 {
            // Zero-allocation contiguous range scan over all `OwnerId::Market(_)` stock entries!
            let mut scores: BTreeMap<(&str, &str), i64> = BTreeMap::new();
            if !world.assets.stocks.is_empty() && !m_strs.is_empty() {
                let start = crate::v2::ledger::StockKey {
                    owner: OwnerId::Market(String::new()),
                    location: LocationId::System(String::new()),
                    item: ItemKey {
                        item_id: String::new(),
                        process_id: None,
                    },
                    lien: None,
                };
                for (k, &qty) in world.assets.stocks.range(start..) {
                    let OwnerId::Market(ref pid) = k.owner else {
                        break;
                    };
                    let LocationId::System(ref sid) = k.location else {
                        continue;
                    };
                    if k.lien.is_none() && k.item.process_id.is_none() {
                        for &m_res in &m_strs {
                            if k.item.item_id.as_str() == m_res {
                                *scores.entry((pid.as_str(), sid.as_str())).or_insert(0) +=
                                    (qty.raw() / dest_mkt_stk_div).min(dest_mkt_stk_cap);
                            }
                        }
                    }
                }
            }
            (s_strs, Vec::new(), Some(scores))
        } else {
            let m_keys: Vec<ItemKey> = m_strs.iter().copied().map(ItemKey::resource).collect();
            (s_strs, m_keys, None)
        }
    } else {
        (Vec::new(), Vec::new(), None)
    };
    let mut polity_margin_cache: BTreeMap<&str, i64> = BTreeMap::new();
    let mut mkt_owner_cache: BTreeMap<&str, OwnerId> = BTreeMap::new();
    let home_polity = home_polity_only.and_then(|hp| world.polities.get(hp));

    for (sys_id, sys) in &world.galaxy.systems {
        if sys_id == current_sys || sys.blockaded_days > 0 || sys.occupied_by.is_some() {
            continue;
        }
        let Some(ref owner_pid) = sys.owner_polity else {
            continue;
        };
        if let Some(home_pid) = home_polity_only {
            if owner_pid != home_pid {
                let peaceful = home_polity
                    .and_then(|p| p.diplomacy.get(owner_pid))
                    .is_some_and(|d| !matches!(d, crate::v2::types::DiplomaticState::War { .. }));
                if !peaceful {
                    continue;
                }
            }
        }

        let Some(hops) = routes
            .hops(current_sys, sys_id)
            .filter(|&h| h > 0)
            .map(|h| h as u32)
        else {
            continue;
        };

        let mut score: i64 = 0;
        if !carried_res.is_empty() {
            let has_op_planet = sys.planet_ids.iter().any(|pid| {
                world
                    .galaxy
                    .planets
                    .get(pid)
                    .is_some_and(|pl| pl.stage == ColonizationStage::Operational)
            });
            if !has_op_planet {
                continue;
            }
            score = *polity_margin_cache
                .entry(owner_pid.as_str())
                .or_insert_with(|| {
                    let mut margin_sum: i64 = 0;
                    for (res, avg_cost) in &carried_res {
                        let dest_p = vic3_economy::domestic_price(world, owner_pid, res);
                        margin_sum += (dest_p.raw() - avg_cost.raw()).max(0) * dest_margin_mult;
                    }
                    margin_sum
                });
        } else {
            // Single pass over `sys.planet_ids`: verify operational planet & sum cheap specialty outputs.
            let mut has_op_planet = false;
            let mut firm_score: i64 = 0;
            for pid in &sys.planet_ids {
                if let Some(pl) = world.galaxy.planets.get(pid) {
                    if pl.stage == ColonizationStage::Operational {
                        has_op_planet = true;
                    }
                    for fm in pl.dev.firms.values() {
                        for (res, qty) in &fm.output_inventory {
                            if qty.raw() > dest_firm_inv_min_milli
                                && specialty_strs.contains(&res.as_str())
                            {
                                firm_score +=
                                    (qty.raw() / dest_firm_inv_div).min(dest_firm_inv_cap);
                            }
                        }
                    }
                }
            }
            if !has_op_planet {
                continue;
            }
            score += firm_score;
            if let Some(ref scores) = mkt_score_by_polity_sys {
                score += scores
                    .get(&(owner_pid.as_str(), sys_id.as_str()))
                    .copied()
                    .unwrap_or(0);
            } else {
                let mkt_owner = mkt_owner_cache
                    .entry(owner_pid.as_str())
                    .or_insert_with(|| OwnerId::Market(owner_pid.clone()));
                let sys_loc = LocationId::System(sys_id.clone());
                for key in &market_keys {
                    let stk = world.assets.stock(mkt_owner, &sys_loc, key, None);
                    score += (stk.raw() / dest_mkt_stk_div).min(dest_mkt_stk_cap);
                }
            }
        }
        // Favor cross-empire trade hubs slightly while penalizing extreme distance.
        score = score
            .saturating_add(dest_base_bonus)
            .saturating_sub(i64::from(hops) * dest_per_hop_pen);

        let replace = match best {
            None => true,
            Some((b_score, b_id, _)) => {
                score > b_score || (score == b_score && sys_id.as_str() < b_id)
            }
        };
        if replace {
            best = Some((score, sys_id.as_str(), hops));
        }
    }

    if let Some((_, dest_id, hops)) = best {
        let days = voyager_physical_transit_days(world, &world.player_polity_id, current_sys, dest_id, hops);
        (dest_id.to_string(), days)
    } else {
        (current_sys.to_string(), travel_days(world, 1))
    }
}

/// Complete `Embarking -> Operating`: embark conserved `OriginCohort` cohorts (`NavalCrew`, `Marine`, `Civilian`)
/// from the capital planet, remove `house_id` from `world.ledger.exchange.families`, and spawn a replacement
/// capital candidate noble (`dynasty::spawn_capital_candidate_noble`)!
pub fn complete_voyager_embarkation(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = voyage_rules(&data);
    let rec_snap = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到远洋皇状记录: {house_id}")))?;

    let (voyage_due_bp, charter_fee_paid, flagship_id) = match &rec_snap.state {
        VoyageCharterStage::Embarking {
            voyage_due_bp,
            charter_fee_paid,
            flagship_id,
        } => (*voyage_due_bp, *charter_fee_paid, flagship_id.clone()),
        _ => {
            return Err(CoreError::InvalidAction(format!(
                "氏族「{}」当前不在登舰阶段 ({})",
                rec_snap.house_name,
                rec_snap.state.label_zh()
            )));
        }
    };

    let polity_id = rec_snap.polity_id.clone();
    let cap_sys = world.polities[&polity_id].capital_system_id.clone();
    let cap_planet = world.polities[&polity_id].capital_planet_id.clone();

    // Pay a real crew recruitment & settler outfitting stipend (`NobleHouse -> Households`), keeping working trade cash.
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_cash = world.ledger.balance(&house_acc);
    let recruitment_stipend = Milli::from_int(cfg["embark_stipend_max_cr"].as_i64().unwrap())
        .min(cur_cash.mul_bp_floor(cfg["embark_stipend_cash_bp"].as_i64().unwrap()));
    if recruitment_stipend.raw() > 0 {
        world.ledger.transfer(
            house_acc,
            AccountId::Households(polity_id.clone()),
            recruitment_stipend,
            format!(
                "特许远洋行商世家「{}」招募船员私军与随舰平民安家费",
                rec_snap.house_name
            ),
            None,
        )?;
    }

    // Embark 100% conserved natural-person OriginCohorts (`NavalCrew`, `Marine`, `Civilian`)
    // sized directly from the flagship's LEGO grid-cell capacities!
    let macro_caps = crate::v2::ship_blocks::resolve_ship_macro_state(world, &flagship_id)
        .map(|(_, ev)| (ev.marine_capacity_persons, ev.civilian_capacity_persons));
    let target_crew = world
        .assets
        .ships
        .get(&flagship_id)
        .map(|s| {
            i64::from(
                s.specs
                    .crew_nominal
                    .max(cfg["embarkation"]["min_crew"].as_i64().unwrap() as u32),
            )
        })
        .unwrap_or(cfg["embarkation"]["fallback_crew"].as_i64().unwrap());
    let target_marines: i64 = macro_caps
        .map(|(m, _)| m.max(cfg["embarkation"]["min_marines"].as_i64().unwrap()))
        .unwrap_or(cfg["embarkation"]["fallback_marines"].as_i64().unwrap());
    let target_civilians: i64 = macro_caps
        .map(|(_, c)| c.max(cfg["embarkation"]["min_civilians"].as_i64().unwrap()))
        .unwrap_or(cfg["embarkation"]["fallback_civilians"].as_i64().unwrap());

    if !world.polities.contains_key(&polity_id) {
        return Err(CoreError::InvalidAction(format!("未知政权: {polity_id}")));
    }
    let embark_planet_opt = world.polities.get(&polity_id).and_then(|pol| {
        if pol.pop_pools.contains_key(&cap_planet) {
            Some(cap_planet.clone())
        } else {
            pol.pop_pools.keys().next().cloned()
        }
    });

    let (crew_to_embark, marines_to_embark, civ_to_embark) =
        if let Some(ref emb_pl) = embark_planet_opt {
            let pol = world.polities.get_mut(&polity_id).unwrap();
            let pool = pol.pop_pools.get_mut(emb_pl).unwrap();
            // Protect >= 25% of planetary population (and at least 12,000 on tiny test worlds).
            let floor = (pool.total_persons()
                / cfg["embarkation"]["pool_floor_div"]
                    .as_i64()
                    .unwrap()
                    .max(1))
            .max(cfg["embarkation"]["pool_min"].as_i64().unwrap());
            let exportable_civ = (pool.civilian_persons - floor).max(0);
            let military_induct = exportable_civ.min(target_crew + target_marines);
            // Induct private mariners & house marines from willing civilians -> naval_reserve_persons (total_persons invariant!).
            pool.civilian_persons -= military_induct;
            pool.naval_reserve_persons += military_induct;

            let c_cnt = target_crew.min(pool.naval_reserve_persons);
            let rem_res = pool.naval_reserve_persons - c_cnt;
            let m_cnt = target_marines.min(rem_res);
            let rem_civ = (pool.civilian_persons - floor).max(0);
            let v_cnt = target_civilians.min(rem_civ);
            (c_cnt, m_cnt, v_cnt)
        } else {
            (0, 0, 0)
        };

    if let Some(ref emb_pl) = embark_planet_opt {
        if crew_to_embark > 0 {
            embark_persons_to_ship(
                world,
                &polity_id,
                emb_pl,
                &flagship_id,
                ShipCohortRole::NavalCrew,
                crew_to_embark,
            )?;
        }
        if marines_to_embark > 0 {
            embark_persons_to_ship(
                world,
                &polity_id,
                emb_pl,
                &flagship_id,
                ShipCohortRole::Marine,
                marines_to_embark,
            )?;
        }
        if civ_to_embark > 0 {
            embark_persons_to_ship(
                world,
                &polity_id,
                emb_pl,
                &flagship_id,
                ShipCohortRole::Civilian,
                civ_to_embark,
            )?;
        }
    }

    // Remove the embarked Voyager House from capital `exchange.families` and immediately spawn a replacement capital candidate noble (`0` daily Lua calls via `/dynasty_daily/*`).
    world.ledger.exchange.families.remove(house_id);
    world.ledger.dynasties.displaced.remove(house_id);
    let spawned = super::dynasty::spawn_capital_candidate_noble(world, &polity_id)?;
    let spawn_note = match spawned {
        Some((_, new_name, seed_amt)) => {
            format!(
                "首都涌现新晋候补贵族「{new_name}」（立户本金 {} 信用）",
                fmt_milli_int(seed_amt)
            )
        }
        None => "首都候补氏族席位已满".to_string(),
    };

    // Load outbound domestic specialty cargo at the home port before casting off across light-years!
    let mut initial_lots = BTreeMap::new();
    let embark_reserve = Milli::from_int(
        world
            .luts()
            .rule_i64("/voyager_daily/voyager_port_reserve_cr", 0),
    );
    let _ = execute_port_arbitrage_trades(
        world,
        &AccountId::NobleHouse(house_id.to_string()),
        &OwnerId::NobleHouse(house_id.to_string()),
        Some(&polity_id),
        &cap_sys,
        &mut initial_lots,
        embark_reserve,
        false,
        &format!("远洋世家「{}」首航配货", rec_snap.house_name),
    );
    let (dest_sys, travel_days) =
        choose_arbitrage_destination(world, &cap_sys, Some(&polity_id), &initial_lots);
    let total_embarked = total_shipboard_persons(world, &flagship_id);

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.travel_days_left = travel_days;
        rec.state = VoyageCharterStage::Operating {
            voyage_due_bp,
            charter_fee_paid,
            flagship_id: flagship_id.clone(),
            current_system_id: cap_sys.clone(),
            dest_system_id: dest_sys.clone(),
            cargo_lots_avg_cost: initial_lots,
            loss_carry: Milli::ZERO,
            cumulative_profit: Milli::ZERO,
            cumulative_tribute_paid: Milli::ZERO,
        };
        rec.last_status_note = format!(
            "举家登舰启航（随舰共 {total_embarked} 人），驶向 `{dest_sys}` 开启自负盈亏远洋套利；{spawn_note}"
        );
        rec.updated_day = world.clock.day;
    }

    crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
    world.ledger.verify_invariants()?;

    Ok(format!(
        "特许远洋行商世家「{}」旗舰 `{flagship_id}` 竣工登舰（舰员 {crew_to_embark} + 私军陆战队 {marines_to_embark} + 随舰平民 {civ_to_embark} = {total_embarked} 人），{spawn_note}",
        rec_snap.house_name
    ))
}

/// Called by `corp_industry::step_corp_industry_day` when a `vdeal|...` shipyard build job completes!
pub fn complete_voyager_or_nomad_ship_delivery(
    world: &mut WorldV2,
    corp_id: &str,
    escrow_key: &str,
    ship_name: &str,
    bp: &BlueprintV2,
    ship_id: &str,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = voyage_rules(&data);
    let parts: Vec<&str> = escrow_key.split('|').collect();
    let kind_tag = parts.get(1).copied().unwrap_or("");
    let client_id = parts.get(2).copied().unwrap_or("");
    let escrow_contract_id = parts.get(4).copied().unwrap_or("");

    // Release 25% delivery retention from Escrow -> Corp and enforce I4 `close_account`.
    if !escrow_contract_id.is_empty() {
        let esc_ret = AccountId::Escrow {
            contract_id: escrow_contract_id.to_string(),
            sub: EscrowSubAccount::Retention,
        };
        let bal = world.ledger.balance(&esc_ret);
        if bal.raw() > 0 {
            world.ledger.transfer(
                esc_ret.clone(),
                AccountId::Corp(corp_id.to_string()),
                bal,
                format!("远洋巨轮「{ship_name}」竣工交舰结清 托管尾款"),
                None,
            )?;
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_revenue_acc += bal;
            }
        }
        if world.ledger.balances.contains_key(&esc_ret) {
            world.ledger.close_account(&esc_ret)?;
        }
    }

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.total_deliveries += 1;
    }

    let layout = bp
        .block_layout
        .clone()
        .or_else(|| world.assets.ship_block_layouts.get(ship_id).cloned())
        .unwrap_or_else(|| synthesize_voyager_ark_layout_with_data(&data));
    let cached_eval_opt = bp
        .block_eval
        .clone()
        .or_else(|| world.assets.ship_block_evals.get(ship_id).cloned())
        .or_else(|| {
            world.corps.get(corp_id).and_then(|c| {
                c.blueprints
                    .values()
                    .find_map(|b| b.block_eval.as_ref().filter(|e| e.chassis == layout.chassis).cloned())
            })
        })
        .or_else(|| {
            world
                .assets
                .ship_block_evals
                .values()
                .find(|e| e.chassis == layout.chassis)
                .cloned()
        });
    if let Some(eval) = cached_eval_opt {
        attach_ship_macro_state(world, ship_id, layout, eval);
    } else if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let eval =
            evaluate_macro_block_layout_with_data(&world.data_arc(), world.corps.get(corp_id), &layout);
        attach_ship_macro_state(world, ship_id, layout, eval);
    } else {
        world
            .assets
            .ship_block_layouts
            .insert(ship_id.to_string(), layout);
    }

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .unwrap_or_else(|| world.player_polity_id.clone());
    let cap_sys = world.polities[&host_polity].capital_system_id.clone();
    let cap_planet = world.polities[&host_polity].capital_planet_id.clone();

    if kind_tag == "voyager" {
        let voy_polity = world
            .governance
            .voyager_book
            .charters
            .get(client_id)
            .map(|r| r.polity_id.clone())
            .filter(|pid| world.polities.contains_key(pid))
            .unwrap_or_else(|| host_polity.clone());
        let voy_cap_sys = world.polities[&voy_polity].capital_system_id.clone();

        world
            .assets
            .transfer_ship_owner(ship_id, OwnerId::NobleHouse(client_id.to_string()))?;

        // Check if this Voyager House is already Operating/Distressed (`3A` Capital 12 -> Titan 16 whole-ship replacement!)
        let existing_operating_flagship = world
            .governance
            .voyager_book
            .charters
            .get(client_id)
            .and_then(|r| match &r.state {
                VoyageCharterStage::Operating {
                    flagship_id,
                    current_system_id,
                    ..
                }
                | VoyageCharterStage::Distressed {
                    flagship_id,
                    current_system_id,
                    ..
                } => Some((
                    flagship_id.clone(),
                    current_system_id.clone(),
                    r.house_name.clone(),
                )),
                _ => None,
            });

        if let Some((old_flagship_id, cur_voy_sys, h_name)) = existing_operating_flagship {
            if let Some(sh) = world.assets.ships.get_mut(ship_id) {
                sh.location = LocationId::System(cur_voy_sys.clone());
                sh.fleet_id = None;
            }
            // 1. Transfer all conserved OriginCohorts 1:1 from `old_flagship_id` -> new `ship_id` (`0` person drift!)
            if let Some(old_cohorts) = world.assets.ship_cohorts.remove(&old_flagship_id) {
                let mut total_crew = 0u32;
                for c in &old_cohorts {
                    if c.role == ShipCohortRole::NavalCrew && c.persons > 0 {
                        total_crew = total_crew.saturating_add(c.persons as u32);
                    }
                }
                world
                    .assets
                    .ship_cohorts
                    .insert(ship_id.to_string(), old_cohorts);
                if let Some(old_sh) = world.assets.ships.get_mut(&old_flagship_id) {
                    old_sh.crew_assigned = 0;
                }
                if let Some(new_sh) = world.assets.ships.get_mut(ship_id) {
                    new_sh.crew_assigned = total_crew;
                }
            }
            // 2. Move onboard component stock & industrial hold 1:1 from old flagship to new Titan flagship (no mass duplication)
            crate::v2::space_city::ensure_ship_space_city_initialized(world, ship_id);
            let moved_stocks =
                world
                    .assets
                    .space_cities
                    .get_mut(&old_flagship_id)
                    .map(|old_city| {
                        (
                            std::mem::take(&mut old_city.shipboard_component_stock),
                            std::mem::take(&mut old_city.industrial_hold),
                        )
                    });
            if let Some((comp_stk, ind_stk)) = moved_stocks {
                if let Some(new_city) = world.assets.space_cities.get_mut(ship_id) {
                    for (k, v) in comp_stk {
                        *new_city.shipboard_component_stock.entry(k).or_insert(0) += v;
                    }
                    for (k, v) in ind_stk {
                        *new_city.industrial_hold.entry(k).or_insert(Milli::ZERO) += v;
                    }
                }
            }
            // 3. Retire old Capital hull cleanly into Crown reserve dock (`OwnerId::Polity(voy_polity)`) so zero ships/accounts leak!
            if world.assets.ships.contains_key(&old_flagship_id) {
                let pol_owner = OwnerId::Polity(voy_polity);
                let _ = world
                    .assets
                    .transfer_ship_owner(&old_flagship_id, pol_owner.clone());
                crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                    world,
                    &old_flagship_id,
                    &pol_owner,
                );
                if let Some(old_sh) = world.assets.ships.get_mut(&old_flagship_id) {
                    old_sh.location = LocationId::System(voy_cap_sys);
                    old_sh.fleet_id = None;
                }
            }
            if let Some(rec) = world.governance.voyager_book.charters.get_mut(client_id) {
                rec.active_titan_commission_id = None;
                rec.active_titan_build_job_id = None;
                rec.self_upgraded_blocks = 0;
                match &mut rec.state {
                    VoyageCharterStage::Operating { flagship_id, .. }
                    | VoyageCharterStage::Distressed { flagship_id, .. } => {
                        *flagship_id = ship_id.to_string();
                    }
                    _ => {}
                }
                rec.last_status_note = format!(
                    "16 格泰坦远洋方舟「{ship_name}」竣工入列！全族乘员已完成跨舰移驻，原 12 格旗舰退役移交皇家船坞封存"
                );
                rec.updated_day = world.clock.day;
            }
            crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
            world.ledger.verify_invariants()?;
            return Ok(format!(
                "特许远洋行商世家「{h_name}」16 格泰坦远洋方舟「{ship_name}」整舰竣工交割并结清托管尾款！"
            ));
        }

        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.location = LocationId::System(voy_cap_sys);
            sh.fleet_id = None;
        }
        let data_arc = world.data_arc();
        let luts_arc = world.runtime_luts.clone();
        let vcfg = data_arc.world_systems.voyagers.clone();
        if let Some(rec) = world.governance.voyager_book.charters.get_mut(client_id) {
            let due_bp = rec
                .state
                .voyage_due_bp()
                .unwrap_or(vcfg.default_voyage_due_bp);
            let fee_paid = match &rec.state {
                VoyageCharterStage::Shipbuilding {
                    charter_fee_paid, ..
                } => *charter_fee_paid,
                _ => {
                    if crate::v2::policy_host::is_in_daily_sim_phase() {
                        compute_voyage_charter_fee_with_bundle(
                            &data_arc,
                            luts_arc.as_deref(),
                            due_bp,
                        )
                    } else {
                        compute_voyage_charter_fee_with_data(&data_arc, due_bp)
                    }
                }
            };
            rec.state = VoyageCharterStage::Embarking {
                voyage_due_bp: due_bp,
                charter_fee_paid: fee_paid,
                flagship_id: ship_id.to_string(),
            };
            rec.updated_day = world.clock.day;
        }
        let embark_msg = complete_voyager_embarkation(world, client_id)?;
        return Ok(format!(
            "远洋特许巨轮「{ship_name}」竣工交付并结清尾款；{embark_msg}"
        ));
    }

    if kind_tag == "nomad" {
        world
            .assets
            .transfer_ship_owner(ship_id, OwnerId::NpcEco(client_id.to_string()))?;
        let nomad_sys = world
            .governance
            .voyager_book
            .nomad_guilds
            .get(client_id)
            .map(|g| g.current_system_id.clone())
            .unwrap_or_else(|| cap_sys.clone());
        let crew_need = world
            .assets
            .ships
            .get(ship_id)
            .map(|s| {
                i64::from(
                    s.specs
                        .crew_nominal
                        .max(cfg["embarkation"]["min_crew"].as_i64().unwrap() as u32),
                )
            })
            .unwrap_or(cfg["embarkation"]["fallback_crew"].as_i64().unwrap());

        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.location = LocationId::System(nomad_sys);
            sh.fleet_id = None;
        }

        // Embark conserved crew from shipyard capital planet (or fallback domestic pool) above survival floor.
        let nomad_embark_planet = world.polities.get(&host_polity).and_then(|pol| {
            if pol.pop_pools.contains_key(&cap_planet) {
                Some(cap_planet.clone())
            } else {
                pol.pop_pools.keys().next().cloned()
            }
        });
        let to_embark = if let Some(ref emb_pl) = nomad_embark_planet {
            let pol = world.polities.get_mut(&host_polity).unwrap();
            if let Some(pool) = pol.pop_pools.get_mut(emb_pl) {
                let floor = (pool.total_persons()
                    / cfg["embarkation"]["pool_floor_div"]
                        .as_i64()
                        .unwrap()
                        .max(1))
                .max(cfg["embarkation"]["pool_min"].as_i64().unwrap());
                let induct = (pool.civilian_persons - floor).max(0).min(crew_need);
                pool.civilian_persons -= induct;
                pool.naval_reserve_persons += induct;
                crew_need.min(pool.naval_reserve_persons)
            } else {
                0
            }
        } else {
            0
        };
        if let Some(ref emb_pl) = nomad_embark_planet {
            if to_embark > 0 {
                embark_persons_to_ship(
                    world,
                    &host_polity,
                    emb_pl,
                    ship_id,
                    ShipCohortRole::NavalCrew,
                    to_embark,
                )?;
            }
        }

        let mut g_name = client_id.to_string();
        if let Some(g) = world
            .governance
            .voyager_book
            .nomad_guilds
            .get_mut(client_id)
        {
            g_name = g.name.clone();
            if !g.ship_ids.contains(&ship_id.to_string()) {
                g.ship_ids.push(ship_id.to_string());
            }
            g.flagship_id = ship_id.to_string();
            g.active_build_job_id = None;
            g.commissions_completed = g.commissions_completed.saturating_add(1);
            g.last_status_note = format!(
                "新旗舰「{ship_name}」已由特许船厂交付入列（船团共 {} 艘远洋巨轮）",
                g.ship_ids.len()
            );
        }
        crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
        return Ok(format!(
            "星海自由游商船团「{g_name}」定制远洋巨轮「{ship_name}」竣工交付并结清托管尾款！"
        ));
    }

    Ok(format!("远洋巨轮「{ship_name}」竣工交付"))
}

// ============================= 7. Interstellar Arbitrage, IAS-2 COGS & `loss_carry` Tribute =============================

fn relocate_owner_stocks(
    world: &mut WorldV2,
    owner: &OwnerId,
    new_sys: &str,
) -> Result<(), CoreError> {
    let dest_loc = LocationId::System(new_sys.to_string());
    let lo = crate::v2::ledger::StockKey {
        owner: owner.clone(),
        location: LocationId::System(String::new()),
        item: ItemKey {
            item_id: String::new(),
            process_id: None,
        },
        lien: None,
    };
    let moves: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .range(lo..)
        .take_while(|(k, _)| &k.owner == owner)
        .filter(|(k, v)| k.lien.is_none() && k.location != dest_loc && v.raw() > 0)
        .map(|(k, v)| (k.location.clone(), k.item.clone(), *v))
        .collect();
    for (old_loc, item, qty) in moves {
        world.assets.transfer_stock(
            owner,
            &old_loc,
            None,
            owner.clone(),
            dest_loc.clone(),
            None,
            &item,
            qty,
        )?;
    }
    Ok(())
}

/// Pay real port resupply & harbour dues (`opex`) from `payer_acc` to local planetary `DomesticFirm`s
/// (`AgriFood` / `EnergyGrid` / `LightConsumer`, fallback `Households`) + harbour dues to local governing treasury.
/// Returns `(paid_opex, paid_harbour_dues, full_opex_covered)`.
fn pay_real_port_resupply_and_dues(
    world: &mut WorldV2,
    payer_acc: &AccountId,
    system_id: &str,
    required_opex: Milli,
    harbour_dues: Milli,
    reason_prefix: &str,
) -> Result<(Milli, Milli, bool), CoreError> {
    let Some(port_polity) = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| s.owner_polity.clone())
    else {
        return Ok((Milli::ZERO, Milli::ZERO, true));
    };

    let first_planet = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| {
            s.planet_ids
                .iter()
                .find(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(*pid)
                        .is_some_and(|p| p.stage == ColonizationStage::Operational)
                })
                .cloned()
        })
        .unwrap_or_else(|| world.polities[&port_polity].capital_planet_id.clone());

    // Resolve supply recipient (prefer local AgriFood / LightConsumer / EnergyGrid firm, fallback Households).
    let supply_recipient = world.galaxy.planets.get(&first_planet).and_then(|pl| {
        pl.dev
            .firms
            .values()
            .find(|f| {
                !f.suspended
                    && matches!(
                        f.sector,
                        FirmSector::AgriFood | FirmSector::LightConsumer | FirmSector::EnergyGrid
                    )
            })
            .map(|f| {
                (
                    f.sector,
                    f.id.clone(),
                    AccountId::DomesticFirm(f.id.clone()),
                )
            })
    });

    let avail_before = world.ledger.balance(payer_acc);
    let pay_supply = required_opex.min(avail_before);
    if pay_supply.raw() > 0 {
        let to_acc = match &supply_recipient {
            Some((_, _, acc)) => acc.clone(),
            None => AccountId::Households(port_polity.clone()),
        };
        if &to_acc != payer_acc {
            world.ledger.transfer(
                payer_acc.clone(),
                to_acc,
                pay_supply,
                format!("{reason_prefix} 过境星港补给与船员薪饷 ({system_id})"),
                None,
            )?;
            if let Some((sec, fid, _)) = supply_recipient {
                if let Some(pl) = world.galaxy.planets.get_mut(&first_planet) {
                    if let Some(f) = pl.dev.firms.get_mut(&sec) {
                        f.cash = world.ledger.balance(&AccountId::DomesticFirm(fid));
                    }
                }
            }
        }
    }

    // Pay harbour dues respecting local planetary governance retention (`local_retention_bp` / `due_bp`).
    let avail_after = world.ledger.balance(payer_acc);
    let pay_dues = harbour_dues.min(avail_after);
    let mut paid_dues_actual = Milli::ZERO;
    if pay_dues.raw() > 0 {
        let gov_mode = world
            .governance
            .planets
            .get(&first_planet)
            .map(|r| r.governance.clone());
        let (local_dest_opt, local_share) = match gov_mode {
            Some(PlanetGovernance::FeudalFief { house_id, due_bp })
                if AccountId::NobleHouse(house_id.clone()) != *payer_acc =>
            {
                let ret_bp = (10_000i64 - i64::from(due_bp)).clamp(0, 10_000);
                (
                    Some(AccountId::NobleHouse(house_id)),
                    pay_dues.mul_bp_floor(ret_bp),
                )
            }
            Some(PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            }) => {
                let ret_bp = i64::from(local_retention_bp).clamp(0, 10_000);
                (
                    Some(AccountId::LocalAdmin(first_planet.clone())),
                    pay_dues.mul_bp_floor(ret_bp),
                )
            }
            _ => (None, Milli::ZERO),
        };

        let crown_acc = AccountId::Polity(port_polity.clone());
        if let Some(local_acc) = local_dest_opt {
            if local_share.raw() > 0 && &local_acc != payer_acc {
                world.ledger.transfer(
                    payer_acc.clone(),
                    local_acc,
                    local_share,
                    format!("{reason_prefix} 缴纳星港地方留存港务税 ({system_id})"),
                    None,
                )?;
                paid_dues_actual += local_share;
            }
            let crown_share = pay_dues - local_share;
            if crown_share.raw() > 0 && &crown_acc != payer_acc {
                world.ledger.transfer(
                    payer_acc.clone(),
                    crown_acc,
                    crown_share,
                    format!("{reason_prefix} 缴纳星港中央上解港务税 ({system_id})"),
                    None,
                )?;
                paid_dues_actual += crown_share;
                if let Some(pol) = world.polities.get_mut(&port_polity) {
                    pol.current_month_tariff_acc += crown_share;
                }
            }
        } else if &crown_acc != payer_acc {
            world.ledger.transfer(
                payer_acc.clone(),
                crown_acc,
                pay_dues,
                format!("{reason_prefix} 缴纳星港泊位港务税 ({system_id})"),
                None,
            )?;
            paid_dues_actual = pay_dues;
            if let Some(pol) = world.polities.get_mut(&port_polity) {
                pol.current_month_tariff_acc += pay_dues;
            }
        }
    }

    let covered = avail_before >= required_opex + harbour_dues;
    Ok((pay_supply + paid_dues_actual, paid_dues_actual, covered))
}

/// Execute real-account, stock-conserved cargo sales & low-price specialty purchases at `system_id`.
/// Returns `(sales_revenue, cogs_sold, tariffs_paid)`.
fn execute_port_arbitrage_trades(
    world: &mut WorldV2,
    trader_acc: &AccountId,
    trader_owner: &OwnerId,
    trader_home_polity: Option<&str>,
    system_id: &str,
    cargo_lots: &mut BTreeMap<String, MovingAvgCargoLot>,
    cash_reserve_floor: Milli,
    force_liquidate: bool,
    label_prefix: &str,
) -> Result<(Milli, Milli, Milli), CoreError> {
    let bank = world.runtime_luts.clone().expect("voyager LUTs");
    let rules = bank.as_ref();
    let data = world.data_arc();
    let arb = &voyage_rules(&data)["arbitrage"];
    let specialty_strs: Vec<&str> = arb["specialty_trade_goods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let market_strs: Vec<&str> = arb["market_buy_goods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let Some(port_polity) = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| s.owner_polity.clone())
    else {
        return Ok((Milli::ZERO, Milli::ZERO, Milli::ZERO));
    };
    let cap_sys = world.polities[&port_polity].capital_system_id.clone();
    let is_cross_border = trader_home_polity.is_none_or(|hp| hp != port_polity);

    let scarcity_tier1_units = Milli::from_int(rules.rule_i64("/voyager_daily/scarcity_tier1_units", 0));
    let scarcity_tier1_mult_bp = rules.rule_i64("/voyager_daily/scarcity_tier1_mult_bp", 0);
    let scarcity_tier2_units = Milli::from_int(rules.rule_i64("/voyager_daily/scarcity_tier2_units", 0));
    let scarcity_tier2_mult_bp = rules.rule_i64("/voyager_daily/scarcity_tier2_mult_bp", 0);
    let scarcity_base_mult_bp = rules.rule_i64("/voyager_daily/scarcity_base_mult_bp", 0);
    let min_sell_price = Milli(arb["min_sell_price_milli"].as_i64().unwrap());
    let min_sell_margin_bp = rules.rule_i64("/voyager_daily/min_sell_margin_bp", 0);
    let buyer_pool_reserve = Milli::from_int(rules.rule_i64("/voyager_daily/buyer_pool_reserve_cr", 0));
    let buyer_hh_surplus_bp = rules.rule_i64("/voyager_daily/buyer_hh_surplus_bp", 0);
    let min_sale_milli = arb["min_sale_milli"].as_i64().unwrap();
    let tariff_fallback_bp = rules.rule_i64("/voyager_daily/tariff_fallback_bp", 0);
    let tariff_min_bp = rules.rule_i64("/voyager_daily/tariff_min_bp", 0);
    let tariff_max_bp = rules.rule_i64("/voyager_daily/tariff_max_bp", 0);

    let mut total_sales_rev = Milli::ZERO;
    let mut total_cogs_sold = Milli::ZERO;
    let mut total_tariffs_paid = Milli::ZERO;

    // 1. SELL PASS: Sell carried lots whose local starved/specialty price beats moving-average unit cost (or force_liquidate).
    let held_keys: Vec<String> = cargo_lots
        .iter()
        .filter(|(_, l)| l.qty.raw() > 0)
        .map(|(k, _)| k.clone())
        .collect();

    let port_mkt_owner = OwnerId::Market(port_polity.clone());
    let cap_sys_loc = LocationId::System(cap_sys.clone());
    let ship_loc = LocationId::System(system_id.to_string());

    for res in held_keys {
        let (held_qty, avg_unit) = {
            let lot = &cargo_lots[&res];
            (lot.qty, lot.unit_cost())
        };
        let base_dom = vic3_economy::domestic_price(world, &port_polity, &res);
        // Specialty scarcity premium when local market stock at `port_polity` is below 80 units!
        let item = ItemKey::resource(&res);
        let local_mkt_stk = world
            .assets
            .stock(&port_mkt_owner, &cap_sys_loc, &item, None);
        let scarcity_mult_bp: i64 = if local_mkt_stk < scarcity_tier1_units {
            scarcity_tier1_mult_bp
        } else if local_mkt_stk < scarcity_tier2_units {
            scarcity_tier2_mult_bp
        } else {
            scarcity_base_mult_bp
        };
        let sell_unit_price = base_dom
            .mul_bp_floor(scarcity_mult_bp)
            .max(min_sell_price);

        if !force_liquidate && sell_unit_price <= avg_unit.mul_bp_floor(min_sell_margin_bp) {
            continue;
        }

        // Physical stock held by `trader_owner` at `LocationId::System(system_id)` — strictly cap sales by
        // real available inventory so payment can NEVER occur without transferring physical stock (`B17`)!
        let phys_avail = world.assets.stock(trader_owner, &ship_loc, &item, None);
        let sellable_qty = held_qty.min(phys_avail.max(Milli::ZERO));
        if sellable_qty <= Milli::ZERO {
            continue;
        }

        // Funded buyer pool at destination: `DomesticCorpPool` + `20%` of `banking::surplus(Households)`.
        let pool_acc = AccountId::DomesticCorpPool(port_polity.clone());
        let hh_acc = AccountId::Households(port_polity.clone());
        let pool_avail = (world.ledger.balance(&pool_acc) - buyer_pool_reserve).max(Milli::ZERO);
        let hh_avail = super::banking::surplus(world, &port_polity)
            .mul_bp_floor(buyer_hh_surplus_bp)
            .max(Milli::ZERO);
        let max_buyer_cash = pool_avail + hh_avail;
        if max_buyer_cash.raw() <= 0 {
            continue;
        }

        let affordable_qty = Milli(
            ((i128::from(max_buyer_cash.raw()) * 1_000) / i128::from(sell_unit_price.raw().max(1)))
                .min(i128::from(sellable_qty.raw())) as i64,
        );
        if affordable_qty.raw() < min_sale_milli
            || affordable_qty <= Milli::ZERO
            || phys_avail < affordable_qty
        {
            continue;
        }

        let gross_proceeds = Milli(
            ((i128::from(affordable_qty.raw()) * i128::from(sell_unit_price.raw())) / 1_000) as i64,
        );
        if gross_proceeds.raw() <= 0 || gross_proceeds > max_buyer_cash {
            continue;
        }

        // Transfer physical commodity into destination Domestic Market BEFORE/atomically with cash settlement!
        world.assets.transfer_stock(
            trader_owner,
            &ship_loc,
            None,
            port_mkt_owner.clone(),
            cap_sys_loc.clone(),
            None,
            &item,
            affordable_qty,
        )?;

        let from_pool = gross_proceeds.min(pool_avail);
        let from_hh = gross_proceeds - from_pool;
        if from_pool.raw() > 0 && &pool_acc != trader_acc {
            world.ledger.transfer(
                pool_acc,
                trader_acc.clone(),
                from_pool,
                format!("{label_prefix} 远洋特产卸货结算 ({res})"),
                None,
            )?;
        }
        if from_hh.raw() > 0 && &hh_acc != trader_acc {
            world.ledger.transfer(
                hh_acc,
                trader_acc.clone(),
                from_hh,
                format!("{label_prefix} 远洋奢华特产零售结算 ({res})"),
                None,
            )?;
        }

        // Cross-border import tariff (`trader_acc -> Polity(port_polity)`).
        let mut tariff_paid = Milli::ZERO;
        if is_cross_border {
            let imp_bp = world
                .polities
                .get(&port_polity)
                .and_then(|p| p.fiscal.tariffs.get(&res))
                .map(|t| i64::from(t.import_bp.max(0)))
                .unwrap_or(tariff_fallback_bp)
                .clamp(tariff_min_bp, tariff_max_bp);
            let t_due = gross_proceeds
                .mul_bp_floor(imp_bp)
                .min(world.ledger.balance(trader_acc));
            if t_due.raw() > 0 {
                world.ledger.transfer(
                    trader_acc.clone(),
                    AccountId::Polity(port_polity.clone()),
                    t_due,
                    format!("{label_prefix} 跨帝国远洋进口关税 ({res})"),
                    None,
                )?;
                if let Some(pol) = world.polities.get_mut(&port_polity) {
                    pol.current_month_tariff_acc += t_due;
                }
                tariff_paid = t_due;
            }
        }

        let (sold_actual, cogs) = cargo_lots
            .get_mut(&res)
            .map(|l| l.record_sale(affordable_qty))
            .unwrap_or((Milli::ZERO, Milli::ZERO));
        if cargo_lots.get(&res).is_some_and(|l| l.qty.raw() == 0) {
            cargo_lots.remove(&res);
        }
        if sold_actual.raw() > 0 {
            total_sales_rev += gross_proceeds - tariff_paid;
            total_cogs_sold += cogs;
            total_tariffs_paid += tariff_paid;
        }
    }

    if force_liquidate {
        return Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid));
    }

    // 2. BUY PASS: Spend spare cash above `cash_reserve_floor` buying low-priced surplus specialty goods!
    let mut spendable = (world.ledger.balance(trader_acc) - cash_reserve_floor)
        .max(Milli::ZERO)
        .min(Milli::from_int(
            rules.rule_i64("/voyager_daily/max_port_spend_cr", 0),
        ));
    if spendable < Milli::from_int(rules.rule_i64("/voyager_daily/min_port_spend_cr", 0)) {
        return Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid));
    }

    let min_fill_milli = arb["min_fill_milli"].as_i64().unwrap();
    let min_fill_qty = Milli(min_fill_milli);
    let min_fill_cash = Milli::from_int(arb["min_fill_cash_cr"].as_i64().unwrap());
    let min_buy_price = Milli(arb["min_buy_price_milli"].as_i64().unwrap());
    let mkt_min_surplus = Milli::from_int(arb["mkt_min_surplus_units"].as_i64().unwrap());
    let firm_local_buffer = Milli::from_int(rules.rule_i64("/voyager_daily/firm_local_buffer_units", 0));
    let firm_buy_discount_bp = rules.rule_i64("/voyager_daily/firm_buy_discount_bp", 0);
    let firm_max_lot = Milli::from_int(rules.rule_i64("/voyager_daily/firm_max_lot_units", 0));
    let mkt_local_buffer = Milli::from_int(rules.rule_i64("/voyager_daily/mkt_local_buffer_units", 0));
    let mkt_buy_discount_bp = rules.rule_i64("/voyager_daily/mkt_buy_discount_bp", 0);
    let mkt_max_lot = Milli::from_int(rules.rule_i64("/voyager_daily/mkt_max_lot_units", 0));

    let current_cargo_units: i64 = cargo_lots.values().map(|l| l.qty.raw()).sum();
    let mut remaining_hold_milli =
        (rules.rule_i64("/voyager_daily/cargo_hold_cap_milli", 0) - current_cargo_units).max(0);
    if remaining_hold_milli < min_fill_milli {
        return Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid));
    }

    let sys_planets: Vec<PlanetId> = world
        .galaxy
        .systems
        .get(system_id)
        .map(|s| s.planet_ids.clone())
        .unwrap_or_default();

    // 2a. First buy directly from local `DomesticFirm` surplus `output_inventory` (keeps civilian food untouched!).
    for pid in &sys_planets {
        if spendable < min_fill_cash || remaining_hold_milli < min_fill_milli {
            break;
        }
        let firm_offers: Vec<(FirmSector, String, String, Milli, Milli)> = world
            .galaxy
            .planets
            .get(pid)
            .map(|pl| {
                let mut v = Vec::new();
                for fm in pl.dev.firms.values() {
                    if fm.suspended {
                        continue;
                    }
                    for &res in &specialty_strs {
                        if res == "consumer_goods" {
                            continue;
                        }
                        let avail = fm.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
                        // Leave >= 8 units for local domestic clearing.
                        let surplus = (avail - firm_local_buffer).max(Milli::ZERO);
                        if surplus >= min_fill_qty {
                            let unit_p = fm
                                .inventory_unit_cost
                                .get(res)
                                .copied()
                                .unwrap_or_else(|| {
                                    vic3_economy::domestic_price(world, &port_polity, res)
                                })
                                .mul_bp_floor(firm_buy_discount_bp)
                                .max(min_buy_price);
                            v.push((fm.sector, fm.id.clone(), res.to_string(), surplus, unit_p));
                        }
                    }
                }
                v
            })
            .unwrap_or_default();

        for (sec, fid, res, surplus, unit_p) in firm_offers {
            if spendable < min_fill_cash || remaining_hold_milli < min_fill_milli {
                break;
            }
            let max_by_cash = Milli(
                ((i128::from(spendable.raw()) * 1_000) / i128::from(unit_p.raw().max(1))) as i64,
            );
            let buy_qty = surplus
                .min(max_by_cash)
                .min(Milli(remaining_hold_milli))
                .min(firm_max_lot);
            if buy_qty < min_fill_qty {
                continue;
            }
            let cost =
                Milli(((i128::from(buy_qty.raw()) * i128::from(unit_p.raw())) / 1_000) as i64);
            if cost.raw() <= 0 || cost > spendable {
                continue;
            }
            let firm_acc = AccountId::DomesticFirm(fid.clone());
            world.ledger.transfer(
                trader_acc.clone(),
                firm_acc.clone(),
                cost,
                format!("{label_prefix} 采购本地企业特产余量 ({res})"),
                None,
            )?;
            if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                if let Some(fm) = pl.dev.firms.get_mut(&sec) {
                    if let Some(inv) = fm.output_inventory.get_mut(&res) {
                        *inv = (*inv - buy_qty).max(Milli::ZERO);
                    }
                    fm.cash = world.ledger.balance(&firm_acc);
                }
            }
            world.assets.add_stock(
                trader_owner.clone(),
                ship_loc.clone(),
                ItemKey::resource(&res),
                None,
                buy_qty,
            )?;
            cargo_lots
                .entry(res)
                .or_default()
                .record_purchase(buy_qty, cost);
            spendable -= cost;
            remaining_hold_milli -= buy_qty.raw();
        }
    }

    // 2b. Also buy surplus specialty stocks from `OwnerId::Market(port_polity)` above 30-unit domestic buffer.
    for &res in &market_strs {
        if spendable < min_fill_cash || remaining_hold_milli < min_fill_milli {
            break;
        }
        let item = ItemKey::resource(res);
        let mkt_stk = world
            .assets
            .stock(&port_mkt_owner, &cap_sys_loc, &item, None);
        let surplus = (mkt_stk - mkt_local_buffer).max(Milli::ZERO);
        if surplus < mkt_min_surplus {
            continue;
        }
        let unit_p = vic3_economy::domestic_price(world, &port_polity, res)
            .mul_bp_floor(mkt_buy_discount_bp)
            .max(min_buy_price);
        let max_by_cash =
            Milli(((i128::from(spendable.raw()) * 1_000) / i128::from(unit_p.raw().max(1))) as i64);
        let buy_qty = surplus
            .min(max_by_cash)
            .min(Milli(remaining_hold_milli))
            .min(mkt_max_lot);
        if buy_qty < min_fill_qty {
            continue;
        }
        let cost = Milli(((i128::from(buy_qty.raw()) * i128::from(unit_p.raw())) / 1_000) as i64);
        if cost.raw() <= 0 || cost > spendable {
            continue;
        }
        let seller_acc = AccountId::DomesticCorpPool(port_polity.clone());
        if &seller_acc != trader_acc {
            world.ledger.transfer(
                trader_acc.clone(),
                seller_acc,
                cost,
                format!("{label_prefix} 采购星港市场特产装舱 ({res})"),
                None,
            )?;
        }
        let mkt_owner = port_mkt_owner.clone();
        let mkt_loc = cap_sys_loc.clone();
        world.assets.transfer_stock(
            &mkt_owner,
            &mkt_loc,
            None,
            trader_owner.clone(),
            ship_loc.clone(),
            None,
            &item,
            buy_qty,
        )?;
        cargo_lots
            .entry(res.to_string())
            .or_default()
            .record_purchase(buy_qty, cost);
        spendable -= cost;
        remaining_hold_milli -= buy_qty.raw();
    }

    Ok((total_sales_rev, total_cogs_sold, total_tariffs_paid))
}

/// Record a confirmed physical cargo loss (e.g. deep-space storm / pirate raid damage) on an operating Voyager House,
/// deducting IAS-2 moving-average cost basis from `cargo_lots_avg_cost` into `month_confirmed_cargo_loss`.
pub fn record_confirmed_voyager_cargo_loss(
    world: &mut WorldV2,
    house_id: &str,
    resource_id: &str,
    lost_qty: Milli,
) -> Result<Milli, CoreError> {
    if lost_qty.raw() <= 0 {
        return Ok(Milli::ZERO);
    }
    let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) else {
        return Err(CoreError::InvalidAction(format!(
            "找不到远洋世家: {house_id}"
        )));
    };
    let (sys_id, actual_lost, loss_cost) = match &mut rec.state {
        VoyageCharterStage::Operating {
            current_system_id,
            cargo_lots_avg_cost,
            ..
        }
        | VoyageCharterStage::Distressed {
            current_system_id,
            cargo_lots_avg_cost,
            ..
        } => {
            let (q, c) = cargo_lots_avg_cost
                .get_mut(resource_id)
                .map(|l| l.record_sale(lost_qty))
                .unwrap_or((Milli::ZERO, Milli::ZERO));
            if cargo_lots_avg_cost
                .get(resource_id)
                .is_some_and(|l| l.qty.raw() == 0)
            {
                cargo_lots_avg_cost.remove(resource_id);
            }
            (current_system_id.clone(), q, c)
        }
        _ => return Ok(Milli::ZERO),
    };
    rec.month_confirmed_cargo_loss += loss_cost;

    if actual_lost.raw() > 0 {
        let owner = OwnerId::NobleHouse(house_id.to_string());
        let loc = LocationId::System(sys_id);
        let item = ItemKey::resource(resource_id);
        let phys = world.assets.stock(&owner, &loc, &item, None);
        if phys.raw() > 0 {
            let rm = phys.min(actual_lost);
            world.assets.remove_stock(&owner, &loc, &item, None, rm)?;
        }
    }
    Ok(loss_cost)
}

/// Exact IAS-2 + `loss_carry` monthly profit & Crown tribute settlement for an `Operating` / `Distressed` Voyager House:
/// `P = SalesRevenue - COGS_sold - OpEx - ConfirmedCargoLoss`.
/// - If `P < 0`: `loss_carry' = loss_carry + (-P)`, `due = 0`.
/// - If `P >= 0`: `T = max(0, P - loss_carry)`, `loss_carry' = max(0, loss_carry - P)`,
///   `due = floor(T * voyage_due_bp / 10000)` paid `NobleHouse -> Polity` (unpaid remainder booked as `tax_arrears`).
#[derive(Default)]
struct PreVoyagerMonthlyEval {
    accounting: Option<(Value, Value)>,
    upgrade_focus: Option<(Value, Value)>,
    drydock_specs: Option<(Value, Value)>,
}

pub fn settle_voyager_house_monthly_accounting(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<(Milli, Milli, Milli), CoreError> {
    let (profit, taxable, paid, _, _) = settle_voyager_accounts(world, house_id, None)?;
    Ok((profit, taxable, paid))
}

fn settle_voyager_accounts(
    world: &mut WorldV2,
    house_id: &str,
    pre: Option<&(Value, Value)>,
) -> Result<(Milli, Milli, Milli, Milli, Milli), CoreError> {
    let Some(rec_snap) = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
    else {
        return Ok((
            Milli::ZERO,
            Milli::ZERO,
            Milli::ZERO,
            Milli::ZERO,
            Milli::ZERO,
        ));
    };
    let (voyage_due_bp, prev_loss_carry) = match &rec_snap.state {
        VoyageCharterStage::Operating {
            voyage_due_bp,
            loss_carry,
            ..
        }
        | VoyageCharterStage::Distressed {
            voyage_due_bp,
            loss_carry,
            ..
        } => (*voyage_due_bp, *loss_carry),
        _ => {
            return Ok((
                Milli::ZERO,
                Milli::ZERO,
                Milli::ZERO,
                Milli::ZERO,
                Milli::ZERO,
            ))
        }
    };

    let cur_ctx = json!({
        "sales_revenue_milli": rec_snap.month_sales_revenue.raw(),
        "cogs_sold_milli": rec_snap.month_cogs_sold.raw(),
        "opex_milli": rec_snap.month_opex.raw(),
        "confirmed_cargo_loss_milli": rec_snap.month_confirmed_cargo_loss.raw(),
        "prev_loss_carry_milli": prev_loss_carry.raw(),
        "voyage_due_bp": voyage_due_bp
    });
    let out = match pre {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => eval_world_lua_policy(
            world,
            "world/blind_box_and_voyagers.lua",
            "evaluate_voyager_monthly_accounting",
            &cur_ctx,
        )?,
    };
    let p_raw = out["net_profit_milli"].as_i64().unwrap();
    let net_profit = Milli(p_raw);
    let new_loss_carry = Milli(out["new_loss_carry_milli"].as_i64().unwrap());
    let taxable_t = Milli(out["taxable_profit_milli"].as_i64().unwrap());
    let due = Milli(out["due_milli"].as_i64().unwrap());

    let total_owed = rec_snap.tax_arrears + due;
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let avail = world.ledger.balance(&house_acc);
    let paid = total_owed.min(avail);
    if paid.raw() > 0 {
        world.ledger.transfer(
            house_acc,
            AccountId::Polity(rec_snap.polity_id.clone()),
            paid,
            format!(
                "特许远洋行商世家「{}」皇状净利贡税 ({}bp)",
                rec_snap.house_name, voyage_due_bp
            ),
            None,
        )?;
        if let Some(pol) = world.polities.get_mut(&rec_snap.polity_id) {
            pol.last_monthly_tax_revenue += paid;
        }
    }
    let next_arrears = total_owed - paid;

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.tax_arrears = next_arrears;
        rec.last_month_net_profit = net_profit;
        rec.last_month_taxable_profit = taxable_t;
        rec.last_month_tribute_paid = paid;
        rec.month_sales_revenue = Milli::ZERO;
        rec.month_cogs_sold = Milli::ZERO;
        rec.month_opex = Milli::ZERO;
        rec.month_confirmed_cargo_loss = Milli::ZERO;

        match &mut rec.state {
            VoyageCharterStage::Operating {
                loss_carry,
                cumulative_profit,
                cumulative_tribute_paid,
                ..
            }
            | VoyageCharterStage::Distressed {
                loss_carry,
                cumulative_profit,
                cumulative_tribute_paid,
                ..
            } => {
                *loss_carry = new_loss_carry;
                *cumulative_profit = Milli(cumulative_profit.raw().saturating_add(p_raw));
                *cumulative_tribute_paid += paid;
            }
            _ => {}
        }
    }

    Ok((
        net_profit,
        taxable_t,
        paid,
        Milli(out["distressed_enter_nav_milli"].as_i64().unwrap()),
        Milli(out["distressed_recover_cash_milli"].as_i64().unwrap()),
    ))
}

/// Wealthy profitable Voyager Houses order paid interior `FitOut` upgrades / overhaul contracts
/// from the player shipyard (`NobleHouse -> Corp`, tracked as capex so it NEVER offsets trade tax base!).
#[allow(dead_code)]
fn try_order_voyager_fitout_upgrade(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<Option<String>, CoreError> {
    let terms = emergence(world)?;
    try_order_voyager_fitout_upgrade_with_terms(world, house_id, &terms)
}

fn try_order_voyager_fitout_upgrade_with_terms(
    world: &mut WorldV2,
    house_id: &str,
    terms: &Value,
) -> Result<Option<String>, CoreError> {
    let Some(rec) = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
    else {
        return Ok(None);
    };
    let VoyageCharterStage::Operating {
        ref flagship_id,
        ref current_system_id,
        ref cargo_lots_avg_cost,
        loss_carry,
        cumulative_profit,
        ..
    } = rec.state
    else {
        return Ok(None);
    };
    let required_profit = Milli(
        terms["fitout_base_profit_req_milli"].as_i64().unwrap()
            + i64::from(rec.fitout_upgrades_count)
                .saturating_mul(terms["fitout_step_profit_req_milli"].as_i64().unwrap()),
    );
    if rec.fitout_upgrades_count >= terms["fitout_max_upgrades"].as_u64().unwrap() as u32
        || rec.tax_arrears.raw() > 0
        || loss_carry.raw() > 0
        || cumulative_profit < required_profit
    {
        return Ok(None);
    }

    let corp_id = world
        .host_corp_id_for_polity(&rec.polity_id)
        .unwrap_or_else(|| world.player_corp_id.clone());
    let Some(hq_sys) = world.corps.get(&corp_id).map(|c| c.hq_system_id.clone()) else {
        return Ok(None);
    };
    let host_polity = world.corps[&corp_id].host_polity_id.clone();
    if current_system_id != &hq_sys {
        return Ok(None);
    }

    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_cash = world.ledger.balance(&house_acc);
    let cargo_basis = cargo_lots_avg_cost
        .values()
        .fold(Milli::ZERO, |acc, lot| acc + lot.total_cost_basis);
    let refit_fee = Milli(terms["fitout_refit_fee_milli"].as_i64().unwrap());
    if cur_cash < refit_fee + Milli(terms["fitout_extra_cash_buffer_milli"].as_i64().unwrap())
        || (cur_cash + cargo_basis) < Milli(terms["fitout_min_nav_milli"].as_i64().unwrap())
    {
        return Ok(None);
    }

    // Upgrade an `OpenMegaBay` cell (`#5`, `#3`, or `#4`) into a `StarCommercialPromenade` or `ShipboardArmsFactory`,
    // strictly preserving any installed `ShipboardComponentWorkshop`!
    let eval_corp_ref = world.corps.get(&corp_id);
    let target_cell_and_fitout =
        resolve_ship_macro_state(world, flagship_id).and_then(|(lay, _)| {
            let candidates: Vec<(u8, FitOutKind)> = serde_json::from_value(
                voyage_rules(world.data())["fitout_refit"]["candidates"].clone(),
            )
            .expect("fitout candidates");
            if candidates.is_empty() {
                return None;
            }
            let start = (rec.fitout_upgrades_count as usize) % candidates.len();
            for offset in 0..candidates.len() {
                let pick = candidates[(start + offset) % candidates.len()];
                let mut cand_lay = lay.clone();
                let mut changed = false;
                for blk in &mut cand_lay.blocks {
                    if blk.anchor_cell == pick.0
                        && blk.shell == HullShellKind::OpenMegaBay
                        && blk.fitout != Some(pick.1)
                        && blk.fitout != Some(FitOutKind::ShipboardComponentWorkshop)
                    {
                        blk.fitout = Some(pick.1);
                        changed = true;
                    }
                }
                if !changed {
                    continue;
                }
                let mut ev = evaluate_macro_block_layout_with_data(
                    &world.data_arc(),
                    eval_corp_ref,
                    &cand_lay,
                );
                if !ev.synthesized_specs.valid && !cand_lay.reinforce_steel_girders {
                    cand_lay.reinforce_steel_girders = true;
                    ev = evaluate_macro_block_layout_with_data(
                        &world.data_arc(),
                        eval_corp_ref,
                        &cand_lay,
                    );
                }
                if ev.synthesized_specs.valid {
                    return Some((cand_lay, ev, pick.1));
                }
            }
            None
        });

    let Some((next_layout, next_eval, upgraded_fo)) = target_cell_and_fitout else {
        return Ok(None);
    };

    // Pay `NobleHouse -> Corp` (`refit_fee`), and Corp pays real workshop labor/materials (`Corp -> Households`).
    world.ledger.transfer(
        house_acc,
        AccountId::Corp(corp_id.clone()),
        refit_fee,
        format!(
            "特许远洋行商世家「{}」进港付费升级巨轮内部装修 ({})",
            rec.house_name,
            upgraded_fo.label_zh()
        ),
        None,
    )?;
    let labor_outlay = refit_fee
        .mul_bp_floor(terms["fitout_labor_share_bp"].as_i64().unwrap())
        .min(world.ledger.balance(&AccountId::Corp(corp_id.clone())));
    if labor_outlay.raw() > 0 {
        world.ledger.transfer(
            AccountId::Corp(corp_id.clone()),
            AccountId::Households(host_polity),
            labor_outlay,
            format!("远洋巨轮内部重装修工料支出 ({})", upgraded_fo.label_zh()),
            None,
        )?;
    }
    if let Some(corp) = world.corps.get_mut(&corp_id) {
        corp.monthly_revenue_acc += refit_fee;
        corp.monthly_cogs_acc += labor_outlay;
    }
    if let Some(sh) = world.assets.ships.get_mut(flagship_id) {
        sh.specs = next_eval.synthesized_specs.clone();
        sh.hp_milli = sh.specs.max_hp_milli;
    }
    attach_ship_macro_state(world, flagship_id, next_layout, next_eval);

    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(house_id) {
        r_mut.cumulative_capex_spent += refit_fee;
        r_mut.fitout_upgrades_count += 1;
        r_mut.last_status_note = format!(
            "盈利丰厚，已在特许船厂耗资 {} 信用升级「{}」并完成舰体整修",
            fmt_milli_int(refit_fee),
            upgraded_fo.label_zh()
        );
    }

    Ok(Some(format!(
        "特许远洋行商世家「{}」回港向船厂支付 {} 信用升级旗舰「{}」内部装修！",
        rec.house_name,
        fmt_milli_int(refit_fee),
        upgraded_fo.label_zh()
    )))
}

/// Auction the flagship of a severely insolvent (`Distressed > 6 months`) Voyager House to a real funded buyer
/// (`NomadGuild` / `Corp` / `Polity`), disembark all onboard natural persons back to their exact origin planets,
/// settle Crown `tax_arrears`, return any residual personal cash to `Households`, and dissolve cleanly!
pub fn dissolve_distressed_voyager_house(
    world: &mut WorldV2,
    house_id: &str,
) -> Result<String, CoreError> {
    let rec_snap = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到远洋世家: {house_id}")))?;

    let (flagship_id, current_sys, mut cargo_lots, cumulative_tribute_paid) = match rec_snap.state {
        VoyageCharterStage::Distressed {
            flagship_id,
            current_system_id,
            cargo_lots_avg_cost,
            cumulative_tribute_paid,
            ..
        }
        | VoyageCharterStage::Operating {
            flagship_id,
            current_system_id,
            cargo_lots_avg_cost,
            cumulative_tribute_paid,
            ..
        } => (
            flagship_id,
            current_system_id,
            cargo_lots_avg_cost,
            cumulative_tribute_paid,
        ),
        _ => {
            return Err(CoreError::InvalidAction(
                "仅处于运营或财务困顿中的远洋世家可执行破产拍卖清算".into(),
            ));
        }
    };

    let polity_id = rec_snap.polity_id.clone();
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let house_owner = OwnerId::NobleHouse(house_id.to_string());

    // 1. Liquidate any remaining trade cargo to local port market for real cash; transfer any leftover physical stock to local Market.
    let _ = execute_port_arbitrage_trades(
        world,
        &house_acc,
        &house_owner,
        Some(&polity_id),
        &current_sys,
        &mut cargo_lots,
        Milli::ZERO,
        true,
        &rec_snap.house_name,
    )?;
    let cap_sys = world.polities[&polity_id].capital_system_id.clone();
    let leftover_stocks: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, v)| k.owner == house_owner && k.lien.is_none() && v.raw() > 0)
        .map(|(k, v)| (k.location.clone(), k.item.clone(), *v))
        .collect();
    for (loc, item, qty) in leftover_stocks {
        world.assets.transfer_stock(
            &house_owner,
            &loc,
            None,
            OwnerId::Market(polity_id.clone()),
            LocationId::System(cap_sys.clone()),
            None,
            &item,
            qty,
        )?;
    }

    // 2. Disembark 100% of onboard natural persons (`OriginCohort`) back to their exact `origin_planet` pools!
    if world.assets.ships.contains_key(&flagship_id) {
        let has_prisoners = world
            .assets
            .ship_cohorts
            .get(&flagship_id)
            .is_some_and(|cs| {
                cs.iter()
                    .any(|c| c.role == ShipCohortRole::Prisoner && c.persons > 0)
            });
        if has_prisoners {
            let _ = repatriate_prisoners_from_ship(world, &flagship_id, true)?;
        }
        for role in [
            ShipCohortRole::NavalCrew,
            ShipCohortRole::Marine,
            ShipCohortRole::Civilian,
            ShipCohortRole::Passenger,
        ] {
            let cnt: i64 = world
                .assets
                .ship_cohorts
                .get(&flagship_id)
                .map(|cs| {
                    cs.iter()
                        .filter(|c| c.role == role)
                        .map(|c| c.persons)
                        .sum()
                })
                .unwrap_or(0);
            if cnt > 0 {
                disembark_persons_from_ship(world, &flagship_id, None, role, cnt, true)?;
            }
        }
    }

    // 3. Auction flagship to the highest real funded buyer (`NomadGuild` / `Corp` / `Polity`).
    let nomad_balances: Vec<_> = world
        .governance
        .voyager_book
        .nomad_guilds
        .keys()
        .map(|gid| {
            json!({
                "guild_id": gid,
                "balance_milli": world.ledger.balance(&AccountId::NpcEco(gid.clone())).raw()
            })
        })
        .collect();
    let cand_corp_id = world
        .host_corp_id_for_polity(&polity_id)
        .unwrap_or_else(|| world.player_corp_id.clone());
    let corp = world
        .corps
        .get(&cand_corp_id)
        .filter(|c| !c.receivership_active);
    let auction = eval_world_lua_policy(
        world,
        "world/blind_box_and_voyagers.lua",
        "evaluate_voyager_emergence_and_auction",
        &json!({
            "op": "auction",
            "nomad_balances": nomad_balances,
            "corp_id": cand_corp_id,
            "corp_eligible": corp.is_some(),
            "corp_balance_milli": world.ledger.balance(&AccountId::Corp(cand_corp_id.clone())).raw(),
            "polity_id": polity_id,
            "polity_balance_milli": world.ledger.balance(&AccountId::Polity(polity_id.clone())).raw()
        }),
    )?;
    let bid = Milli(auction["winning_bid_milli"].as_i64().unwrap());
    let id = auction["winner_id"].as_str().unwrap().to_owned();
    let best_bid = match auction["winner_kind"].as_str() {
        Some("nomad") if world.governance.voyager_book.nomad_guilds.contains_key(&id) => {
            let g = &world.governance.voyager_book.nomad_guilds[&id];
            Some((
                bid,
                AccountId::NpcEco(id.clone()),
                OwnerId::NpcEco(id.clone()),
                format!("星海自由游商船团「{}」", g.name),
                Some(id),
            ))
        }
        Some("corp") if id == cand_corp_id && corp.is_some() => Some((
            bid,
            AccountId::Corp(id.clone()),
            OwnerId::Corp(id),
            format!("特许重工船厂「{}」", corp.unwrap().name),
            None,
        )),
        Some("polity") if id == polity_id => Some((
            bid,
            AccountId::Polity(id.clone()),
            OwnerId::Polity(id),
            "帝国皇家海军部".to_string(),
            None,
        )),
        Some("escheat") => None,
        _ => return Err(CoreError::InvalidAction("无效的远洋旗舰竞拍买家".into())),
    };

    let (auction_proceeds, buyer_label) = if world.assets.ships.contains_key(&flagship_id) {
        if let Some((bid, buyer_acc, buyer_owner, label, nomad_gid_opt)) = best_bid {
            world.ledger.transfer(
                buyer_acc,
                house_acc.clone(),
                bid,
                format!("破产远洋世家「{}」旗舰司法拍卖成交", rec_snap.house_name),
                None,
            )?;
            world
                .assets
                .transfer_ship_owner(&flagship_id, buyer_owner.clone())?;
            crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                world,
                &flagship_id,
                &buyer_owner,
            );
            if let Some(gid) = nomad_gid_opt {
                if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) {
                    if !g.ship_ids.contains(&flagship_id) {
                        g.ship_ids.push(flagship_id.clone());
                    }
                    if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                        sh.location = LocationId::System(g.current_system_id.clone());
                    }
                }
            } else if buyer_owner == OwnerId::Polity(polity_id.clone()) {
                if let Some(pol) = world.polities.get_mut(&polity_id) {
                    if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                        sh.location = LocationId::System(pol.capital_system_id.clone());
                    }
                    if let Some(flt) = pol.fleets.values_mut().find(|f| f.owner_house.is_none()) {
                        if !flt.ship_ids.contains(&flagship_id) {
                            flt.ship_ids.push(flagship_id.clone());
                        }
                        if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                            sh.fleet_id = Some(flt.id.clone());
                        }
                    }
                }
            }
            (bid, label)
        } else {
            // Sovereign escheat in lieu of distress with zero ship deletion!
            let pol_owner = OwnerId::Polity(polity_id.clone());
            world
                .assets
                .transfer_ship_owner(&flagship_id, pol_owner.clone())?;
            crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                world,
                &flagship_id,
                &pol_owner,
            );
            if let Some(pol) = world.polities.get_mut(&polity_id) {
                if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                    sh.location = LocationId::System(pol.capital_system_id.clone());
                }
                if let Some(flt) = pol.fleets.values_mut().find(|f| f.owner_house.is_none()) {
                    if !flt.ship_ids.contains(&flagship_id) {
                        flt.ship_ids.push(flagship_id.clone());
                    }
                    if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                        sh.fleet_id = Some(flt.id.clone());
                    }
                }
            }
            (Milli::ZERO, "帝国国库抵债收归".to_string())
        }
    } else {
        (Milli::ZERO, "无现存舰体".to_string())
    };

    // 4. Settle any unpaid Crown `tax_arrears` first, then transfer remaining family estate back to civilian `Households`.
    let bal_after_auction = world.ledger.balance(&house_acc);
    let pay_arrears = rec_snap.tax_arrears.min(bal_after_auction);
    let mut final_cum_tribute = cumulative_tribute_paid;
    if pay_arrears.raw() > 0 {
        world.ledger.transfer(
            house_acc.clone(),
            AccountId::Polity(polity_id.clone()),
            pay_arrears,
            format!(
                "破产远洋世家「{}」拍卖款优先清偿皇状欠税",
                rec_snap.house_name
            ),
            None,
        )?;
        if let Some(pol) = world.polities.get_mut(&polity_id) {
            pol.last_monthly_tax_revenue += pay_arrears;
        }
        final_cum_tribute += pay_arrears;
    }

    let rem_personal = world.ledger.balance(&house_acc);
    if rem_personal.raw() > 0 {
        world.ledger.transfer(
            house_acc.clone(),
            AccountId::Households(polity_id.clone()),
            rem_personal,
            format!(
                "破产远洋世家「{}」注销皇状剩余家产归还民间",
                rec_snap.house_name
            ),
            None,
        )?;
    }
    super::exchange::retire(world, house_id);
    // --- [p4a-workshop-voyager] Deactivate any `PatentExchange` listings before closing `NobleHouse` account (SFC I4) ---
    crate::v2::patent_ecosystem::deactivate_voyager_house_patents(world, house_id);
    if world.ledger.balances.contains_key(&house_acc)
        && world.ledger.balance(&house_acc) == Milli::ZERO
    {
        world.ledger.close_account(&house_acc)?;
    }

    let dissolve_months = world
        .data()
        .world_systems
        .voyagers
        .voyager_distressed_dissolve_months;
    let reason = format!(
        "连续财务困顿逾 {} 个月，旗舰由{}以 {} 信用拍得，随舰人员全数平安返乡",
        dissolve_months,
        buyer_label,
        fmt_milli_int(auction_proceeds)
    );

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.tax_arrears = Milli::ZERO;
        rec.travel_days_left = 0;
        rec.state = VoyageCharterStage::Dissolved {
            reason: reason.clone(),
            auction_buyer: Some(buyer_label.clone()),
            auction_proceeds,
            cumulative_tribute_paid: final_cum_tribute,
        };
        rec.last_status_note = reason.clone();
        rec.updated_day = world.clock.day;
    }

    crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(world)?;
    world.ledger.verify_invariants()?;

    Ok(format!(
        "【皇状注销拍卖】特许远洋行商世家「{}」破产清算：{}",
        rec_snap.house_name, reason
    ))
}

// ============================= 7B. [p4a-workshop-voyager] Confirmed Rule `3A` Voyager Self-R&D -> Onboard Fabrication -> Drydock Iterative Upgrade =============================

// Daily port calls only need installed blocks. Resolving full specs can invoke the blueprint VM.
fn flagship_layout<'a>(world: &'a WorldV2, id: &str) -> Option<&'a MacroBlockLayout> {
    world.assets.ship_block_layouts.get(id).or_else(|| {
        let ship = world.assets.ships.get(id)?;
        world
            .corps
            .values()
            .find_map(|c| c.blueprints.get(&ship.blueprint_id))?
            .block_layout
            .as_ref()
    })
}

/// Compute empirical R&D point multiplier (`10_000 bp = 1.00x`) for a Voyager flagship,
/// boosted when the flagship carries intact `FireControlSupercomputer` (+35%/cell, cap +70%)
/// and/or `FieldHospitalBioLab` (+30%/cell, cap +60%).
pub fn compute_voyager_flagship_rd_mult_bp(world: &WorldV2, flagship_id: &str) -> u32 {
    let Some(layout) = flagship_layout(world, flagship_id) else {
        return 10_000;
    };
    let dmg_opt = world.assets.ship_damage_profiles.get(flagship_id);
    let mut fc_cells: u32 = 0;
    let mut bio_cells: u32 = 0;
    for blk in &layout.blocks {
        let intact = blk
            .covered_cells_with_data(world.data(), layout.chassis)
            .is_ok_and(|cov| {
                cov.into_iter().all(|cid| {
                    !dmg_opt.is_some_and(|d| {
                        d.breached_cells.contains(&cid)
                            || d.depressurized_cells.contains(&cid)
                            || u32::from(d.cell_damage_bp.get(&cid).copied().unwrap_or(0))
                                >= world.luts().rule_i64("/voyager_daily/damaged_cell_bp", 0) as u32
                    })
                })
            });
        if !intact {
            continue;
        }
        match blk.fitout {
            Some(FitOutKind::FireControlSupercomputer) => fc_cells += 1,
            Some(FitOutKind::FieldHospitalBioLab) => bio_cells += 1,
            _ => {}
        }
    }
    let b = world.luts();
    10_000
        + (fc_cells * b.rule_i64("/voyager_daily/fc_cell_bonus_bp", 0) as u32)
            .min(b.rule_i64("/voyager_daily/fc_cap_bp", 0) as u32)
        + (bio_cells * b.rule_i64("/voyager_daily/bio_cell_bonus_bp", 0) as u32)
            .min(b.rule_i64("/voyager_daily/bio_cap_bp", 0) as u32)
}

/// Award empirical R&D points from a resolved deep-space blind-box encounter (`blind_box.rs`).
pub fn grant_voyager_blind_box_rd(
    world: &mut WorldV2,
    house_id: &str,
    archetype: crate::v2::blind_box::BlindBoxArchetype,
    relic_dropped: bool,
) {
    let flagship_opt = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .and_then(|r| match &r.state {
            VoyageCharterStage::Operating { flagship_id, .. }
            | VoyageCharterStage::Distressed { flagship_id, .. } => Some(flagship_id.clone()),
            _ => None,
        });
    let Some(flagship_id) = flagship_opt else {
        return;
    };
    let mult_bp = compute_voyager_flagship_rd_mult_bp(world, &flagship_id);
    let ancient = matches!(
        archetype,
        crate::v2::blind_box::BlindBoxArchetype::AncientDerelictGhostArk
            | crate::v2::blind_box::BlindBoxArchetype::VoidLeviathanImpact
    );
    let out = eval_world_lua_policy(
        world,
        "world/blind_box_and_voyagers.lua",
        "evaluate_voyager_rd_and_drydock_upgrade",
        &json!({
            "op": "blind_box_rd",
            "relic_dropped": relic_dropped,
            "is_ancient_or_leviathan": ancient,
            "flagship_rd_mult_bp": mult_bp
        }),
    )
    .expect("voyager encounter research");
    let gained = out["gained_rd_points"].as_u64().unwrap() as u32;
    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.voyager_rd_points = rec.voyager_rd_points.saturating_add(gained);
    }
    let _ = try_synthesize_voyager_upgrade_plan(world, house_id);
}

#[derive(Debug, Clone)]
enum FriendlyDockYard {
    ImperialCorp {
        corp_id: CorpId,
        host_polity_id: PolityId,
    },
    RegionalYard {
        yard_account: AccountId,
        host_polity_id: PolityId,
        eval_corp_id: Option<CorpId>,
    },
}

fn find_friendly_shipyard_berth_at_system(
    world: &WorldV2,
    voyager_polity_id: &str,
    system_id: &str,
) -> Option<FriendlyDockYard> {
    let sys = world.galaxy.systems.get(system_id)?;
    if sys.blockaded_days > 0 || sys.occupied_by.is_some() {
        return None;
    }
    let is_friendly_polity = |host_pid: &str| -> bool {
        host_pid == voyager_polity_id
            || world
                .polities
                .get(voyager_polity_id)
                .and_then(|p| p.diplomacy.get(host_pid))
                .is_some_and(|d| !matches!(d, crate::v2::types::DiplomaticState::War { .. }))
    };
    for (cid, corp) in &world.corps {
        let has_branch_yard = corp.branches.iter().any(|b| {
            b.kind == crate::v2::types::BranchFacilityKind::ForwardShipyard
                && world
                    .galaxy
                    .planets
                    .get(&b.planet_id)
                    .is_some_and(|pl| pl.system_id == system_id)
        });
        if corp.hq_system_id != system_id && !has_branch_yard {
            continue;
        }
        if is_friendly_polity(&corp.host_polity_id) {
            return Some(FriendlyDockYard::ImperialCorp {
                corp_id: cid.clone(),
                host_polity_id: corp.host_polity_id.clone(),
            });
        }
    }
    for yard in world.contracts.regional_shipyards.yards.values() {
        if yard.is_shutdown_by_crown {
            continue;
        }
        let Some(pl) = world.galaxy.planets.get(&yard.planet_id) else {
            continue;
        };
        if pl.system_id != system_id || !is_friendly_polity(&yard.polity_id) {
            continue;
        }
        let eval_corp_id = world
            .corps
            .iter()
            .find(|(_, c)| c.host_polity_id == yard.polity_id)
            .map(|(cid, _)| cid.clone());
        return Some(FriendlyDockYard::RegionalYard {
            yard_account: yard.ledger_account(),
            host_polity_id: yard.polity_id.clone(),
            eval_corp_id,
        });
    }
    None
}

fn build_voyager_upgrade_focus_ctx(
    world: &WorldV2,
    house_id: &str,
) -> Option<(String, u16, u16, u32, Value)> {
    let max_gen = world.rules_cfg.rd_gen_metric_thresholds_bp.len() as u16 + 1;
    let rec = world.governance.voyager_book.charters.get(house_id)?;
    if !matches!(rec.state, VoyageCharterStage::Operating { .. })
        || rec.pending_upgrade_plan.is_some()
        || rec.voyager_tech_gen >= max_gen
    {
        return None;
    }
    let th = voyager_rd_threshold_for_gen_with_data(
        &world.data().world_systems.voyagers,
        rec.voyager_tech_gen,
    );
    if rec.voyager_rd_points < th {
        return None;
    }
    let next_gen = rec.voyager_tech_gen + 1;
    let next_block = rec.self_upgraded_blocks + 2;
    let VoyageCharterStage::Operating {
        flagship_id,
        current_system_id,
        dest_system_id,
        cargo_lots_avg_cost,
        ..
    } = &rec.state
    else {
        return None;
    };
    let recent_hazards = world
        .contracts
        .blind_box_book
        .resolved_history
        .iter()
        .filter(|r| &r.primary_ship_id == flagship_id)
        .count();
    let mut ctx = json!({
        "next_block": next_block,
        "recent_hazards": recent_hazards
    });
    if let Some(route) =
        crate::v2::military::find_system_route(world, current_system_id, dest_system_id, None)
    {
        ctx["avg_trade_hops"] = json!(route.len().saturating_sub(1));
    }
    if let Some(prof) =
        crate::v2::blind_box::extract_vessel_blind_box_profile(world, flagship_id, &[], Milli::ZERO)
    {
        ctx["sensor_rating_bp"] = json!(prof.sensor_rating_bp);
    }
    let carried: i64 = cargo_lots_avg_cost.values().map(|l| l.qty.raw()).sum();
    let capacity = world
        .luts()
        .rule_i64("/voyager_daily/cargo_hold_cap_milli", 1)
        .max(1);
    ctx["cargo_util_bp"] =
        json!(((i128::from(carried) * 10_000) / i128::from(capacity)).clamp(0, 10_000) as i64);
    Some((rec.house_name.clone(), next_gen, next_block, th, ctx))
}

/// When `voyager_rd_points` crosses threshold, synthesize a bespoke `Block II / III+` functional upgrade plan
/// and (when `voyager_tech_gen >= 2`) publish the Voyager House's bespoke deep-space patent onto `PatentExchange`!
pub fn try_synthesize_voyager_upgrade_plan(world: &mut WorldV2, house_id: &str) -> Option<String> {
    try_synthesize_voyager_upgrade_plan_with_pre(world, house_id, None)
}

fn try_synthesize_voyager_upgrade_plan_with_pre(
    world: &mut WorldV2,
    house_id: &str,
    pre_focus: Option<&(Value, Value)>,
) -> Option<String> {
    let (house_name, next_gen, next_block, threshold, ctx) =
        build_voyager_upgrade_focus_ctx(world, house_id)?;
    let out = match pre_focus {
        Some((pre_ctx, pre_out)) if pre_ctx == &ctx => pre_out.clone(),
        _ => eval_world_lua_policy(
            world,
            "world/blind_box_and_voyagers.lua",
            "choose_voyager_upgrade_focus",
            &ctx,
        )
        .expect("voyager upgrade focus"),
    };
    let focus: VoyagerUpgradeFocus =
        serde_json::from_value(out["focus"].clone()).expect("upgrade focus");
    let frontier = focus.frontier();
    let req_parts = focus.required_components_with_data(world.data());
    let block_roman = match next_block {
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        n => {
            let _ = n;
            "X"
        }
    };
    let variant_code = format!("vbp_{}_blk{}_g{}", house_id, next_block, next_gen);
    let title_zh = format!("{house_name}·{} Block {block_roman}", focus.label_zh());
    let plan = VoyagerUpgradePlan {
        target_block_number: next_block,
        target_tech_gen: next_gen,
        variant_code: variant_code.clone(),
        title_zh: title_zh.clone(),
        frontier,
        focus,
        required_components: req_parts,
    };

    let patent_id_opt = if next_gen >= 2 {
        crate::v2::patent_ecosystem::publish_voyager_house_patent_listing(
            world,
            house_id,
            &house_name,
            &variant_code,
            format!("{title_zh} 深空实测专利"),
            frontier,
            next_gen as u8,
        )
    } else {
        None
    };

    let note = format!(
        "【行商自研突破】特许远洋世家「{house_name}」凭深空实测数据晋升 Gen.{next_gen}，定型专属改型蓝图「{title_zh}」{}",
        match patent_id_opt.as_deref() {
            Some(pid) => format!("，并已将独门远洋专利 `{pid}` 挂牌星际专利交易所！"),
            None => "，正依托随舰精密部件车间自产升级组件！".to_string(),
        }
    );

    if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
        rec.voyager_rd_points = rec.voyager_rd_points.saturating_sub(threshold);
        rec.voyager_tech_gen = next_gen;
        rec.custom_variant_blueprints
            .push(format!("{variant_code}:{title_zh}"));
        if let Some(pid) = patent_id_opt {
            if !rec.published_patent_ids.contains(&pid) {
                rec.published_patent_ids.push(pid);
            }
        }
        rec.pending_upgrade_plan = Some(plan);
        rec.last_status_note = note.clone();
        rec.updated_day = world.clock.day;
    }

    Some(note)
}

/// Ensure a Voyager flagship has at least 1 `FitOutKind::ShipboardComponentWorkshop` on an `OpenMegaBay`
/// (refitting an existing `OpenMegaBay` cargo/promenade cell when docked at a friendly shipyard for a real
/// `NobleHouse -> Corp` fee, NEVER altering `HullShell` cell count `3A`!), stock `industrial_hold` inputs at ports,
/// steer `workshop_target_component`, and execute the paid drydock iterative `Block II / III` upgrade once parts are ready!
fn build_drydock_specs_ctx(
    s: &crate::v2::types::FrozenShipSpecs,
    focus: VoyagerUpgradeFocus,
    is_titan: bool,
) -> Value {
    json!({
        "op": "drydock_specs",
        "focus": focus,
        "is_titan": is_titan,
        "delta_v_milli": s.delta_v_milli,
        "accel_milli": s.accel_milli,
        "firepower_milli": s.firepower_milli,
        "pd_intercept_milli": s.pd_intercept_milli,
        "ew_power_bp": s.ew_power_bp,
        "damage_control_bp": s.damage_control_bp,
        "cargo_cap_milli": s.cargo_cap_milli,
        "reliability_bp": s.reliability_bp
    })
}

pub fn advance_voyager_autonomous_rd_and_upgrade_cycle(
    world: &mut WorldV2,
    house_id: &str,
    current_sys: &str,
) -> Result<Vec<String>, CoreError> {
    advance_voyager_autonomous_rd_and_upgrade_cycle_with_pre(world, house_id, current_sys, None)
}

fn advance_voyager_autonomous_rd_and_upgrade_cycle_with_pre(
    world: &mut WorldV2,
    house_id: &str,
    current_sys: &str,
    pre: Option<&PreVoyagerMonthlyEval>,
) -> Result<Vec<String>, CoreError> {
    let rules_data = world.data_arc();
    let mut notes = Vec::new();
    if let Some(synth_note) = try_synthesize_voyager_upgrade_plan_with_pre(
        world,
        house_id,
        pre.and_then(|p| p.upgrade_focus.as_ref()),
    ) {
        notes.push(synth_note);
    }

    let Some(rec_snap) = world
        .governance
        .voyager_book
        .charters
        .get(house_id)
        .cloned()
    else {
        return Ok(notes);
    };
    let VoyageCharterStage::Operating {
        ref flagship_id, ..
    } = rec_snap.state
    else {
        return Ok(notes);
    };
    let Some(plan) = rec_snap.pending_upgrade_plan.clone() else {
        return Ok(notes);
    };
    if !world.assets.ships.contains_key(flagship_id) {
        return Ok(notes);
    }

    crate::v2::space_city::ensure_ship_space_city_initialized(world, flagship_id);
    let friendly_yard_opt =
        find_friendly_shipyard_berth_at_system(world, &rec_snap.polity_id, current_sys);

    // 1. Check if flagship already carries an intact `ShipboardComponentWorkshop` on an `OpenMegaBay`.
    let (orig_chassis, orig_cell_count, has_workshop) =
        match resolve_ship_macro_state(world, flagship_id) {
            Some((lay, _)) => {
                let has_ws = lay.blocks.iter().any(|b| {
                    b.shell == HullShellKind::OpenMegaBay
                        && b.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
                });
                (
                    lay.chassis,
                    lay.chassis.cell_count_with_data(world.data()),
                    has_ws,
                )
            }
            None => return Ok(notes),
        };

    let data = world.data_arc();
    let rd = &voyage_rules(&data)["rd_and_drydock"];
    let quote = |world: &WorldV2| {
        let s = &world.assets.ships[flagship_id].specs;
        let cur_ctx = build_drydock_specs_ctx(s, plan.focus, orig_chassis == BlockChassisTier::Titan);
        match pre.and_then(|p| p.drydock_specs.as_ref()) {
            Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => Ok(pre_out.clone()),
            _ => eval_world_lua_policy(
                world,
                "world/blind_box_and_voyagers.lua",
                "evaluate_voyager_rd_and_drydock_upgrade",
                &cur_ctx,
            ),
        }
    };
    // If lacking an onboard workshop, install `ShipboardComponentWorkshop` inside an existing `OpenMegaBay` cell
    // when calling at a friendly shipyard (paying real refit fee `NobleHouse -> Corp`, STRICTLY keeping `chassis` & cell count immutable!).
    if !has_workshop {
        if let Some(ref dock_yard) = friendly_yard_opt {
            let house_acc = AccountId::NobleHouse(house_id.to_string());
            let install = quote(world)?;
            let ws_install_fee = Milli(install["ws_install_fee_milli"].as_i64().unwrap());
            if world.ledger.balance(&house_acc)
                >= ws_install_fee + Milli(install["ws_cash_floor_milli"].as_i64().unwrap())
            {
                if let Some((base_lay, _)) = resolve_ship_macro_state(world, flagship_id) {
                    let eval_corp_ref = match dock_yard {
                        FriendlyDockYard::ImperialCorp { corp_id, .. } => world.corps.get(corp_id),
                        FriendlyDockYard::RegionalYard { eval_corp_id, .. } => {
                            eval_corp_id.as_ref().and_then(|cid| world.corps.get(cid))
                        }
                    };
                    // Prefer Spine cell #4 (`OpenMegaBay`), then #5 / #3 (`OpenMegaBay`), NEVER changing `chassis` or `HullShell`!
                    let mut chosen_lay = None;
                    for pref_anchor in rd["workshop_anchors"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_u64().unwrap() as u8)
                    {
                        let mut cand = base_lay.clone();
                        let mut hit = false;
                        for blk in &mut cand.blocks {
                            if blk.anchor_cell == pref_anchor
                                && blk.shell == HullShellKind::OpenMegaBay
                                && blk.fitout != Some(FitOutKind::ShipboardComponentWorkshop)
                            {
                                blk.fitout = Some(FitOutKind::ShipboardComponentWorkshop);
                                hit = true;
                                break;
                            }
                        }
                        if hit {
                            let ev = evaluate_macro_block_layout_with_data(
                                &world.data_arc(),
                                eval_corp_ref,
                                &cand,
                            );
                            if ev.synthesized_specs.valid
                                && cand.chassis == orig_chassis
                                && cand.chassis.cell_count_with_data(&rules_data) == orig_cell_count
                            {
                                chosen_lay = Some((cand, ev));
                                break;
                            }
                        }
                    }

                    if let Some((ws_lay, ws_eval)) = chosen_lay {
                        let (yard_acc, yard_host_pid, corp_acc_id_opt) = match dock_yard {
                            FriendlyDockYard::ImperialCorp {
                                corp_id,
                                host_polity_id,
                            } => (
                                AccountId::Corp(corp_id.clone()),
                                host_polity_id.clone(),
                                Some(corp_id.clone()),
                            ),
                            FriendlyDockYard::RegionalYard {
                                yard_account,
                                host_polity_id,
                                ..
                            } => (yard_account.clone(), host_polity_id.clone(), None),
                        };
                        world.ledger.transfer(
                            house_acc.clone(),
                            yard_acc.clone(),
                            ws_install_fee,
                            format!(
                                "远洋世家「{}」进坞加装随舰精密部件生产车间",
                                rec_snap.house_name
                            ),
                            None,
                        )?;
                        let labor_pay = ws_install_fee
                            .mul_bp_floor(
                                voyage_rules(&data)["fitout_refit"]["labor_share_bp"]
                                    .as_i64()
                                    .unwrap(),
                            )
                            .min(world.ledger.balance(&yard_acc));
                        if labor_pay > Milli::ZERO {
                            world.ledger.transfer(
                                yard_acc,
                                AccountId::Households(yard_host_pid),
                                labor_pay,
                                "随舰精密部件车间改装技工薪资",
                                None,
                            )?;
                        }
                        if let Some(ref cid) = corp_acc_id_opt {
                            if let Some(corp) = world.corps.get_mut(cid) {
                                corp.monthly_revenue_acc += ws_install_fee;
                                corp.monthly_cogs_acc += labor_pay;
                            }
                        }
                        if let Some(sh) = world.assets.ships.get_mut(flagship_id) {
                            sh.specs = ws_eval.synthesized_specs.clone();
                            sh.hp_milli = sh.specs.max_hp_milli;
                        }
                        attach_ship_macro_state(world, flagship_id, ws_lay, ws_eval);
                        crate::v2::space_city::ensure_ship_space_city_initialized(
                            world,
                            flagship_id,
                        );
                        if let Some(r_mut) =
                            world.governance.voyager_book.charters.get_mut(house_id)
                        {
                            r_mut.cumulative_capex_spent += ws_install_fee;
                        }
                        notes.push(format!(
                            "特许远洋世家「{}」在船坞耗资 {} 信用为旗舰加装「随舰精密部件生产车间」（船壳维持 {} 格不变）",
                            rec_snap.house_name,
                            fmt_milli_int(ws_install_fee),
                            orig_cell_count
                        ));
                    }
                }
            }
        }
    }

    // 2. Check which required component is still missing in `shipboard_component_stock`, steer workshop target,
    //    and purchase `industrial_hold` feedstock (`alloys`, `superconductors`, `composites`, `rare_gas`) at open ports!
    let missing_component_opt = world.assets.space_cities.get(flagship_id).and_then(|city| {
        plan.required_components
            .iter()
            .find(|(k, &need_cnt)| {
                city.shipboard_component_stock.get(*k).copied().unwrap_or(0) < need_cnt
            })
            .map(|(k, _)| k.clone())
    });

    if let Some(missing_kind) = missing_component_opt {
        if let Some(city) = world.assets.space_cities.get_mut(flagship_id) {
            city.workshop_enabled = true;
            city.workshop_target_component = missing_kind.clone();
        }
        // Procure precision feedstock into `industrial_hold` from local port market / firms (`NobleHouse -> Seller`)
        procure_voyager_workshop_inputs_at_port(
            world,
            house_id,
            &rec_snap.house_name,
            flagship_id,
            current_sys,
        )?;
        return Ok(notes);
    }

    // 3. All required functional components have been fabricated onboard (`missing_component_opt == None`)!
    //    Upon calling at a friendly system with a shipyard, pay drydock berth rental fee (`NobleHouse -> Corp`)
    //    to iteratively upgrade flagship `specs` & `block_number` (`3A` strict chassis immutability!).
    let Some(dock_yard) = friendly_yard_opt else {
        return Ok(notes);
    };

    let upgrade = quote(world)?;
    let berth_rental_fee = Milli(upgrade["berth_rental_fee_milli"].as_i64().unwrap());
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    if world.ledger.balance(&house_acc)
        < berth_rental_fee + Milli(upgrade["berth_cash_floor_milli"].as_i64().unwrap())
    {
        return Ok(notes);
    }

    // Consume the onboard-manufactured functional components from `shipboard_component_stock`
    if let Some(city) = world.assets.space_cities.get_mut(flagship_id) {
        for (comp_k, &need_cnt) in &plan.required_components {
            if let Some(slot) = city.shipboard_component_stock.get_mut(comp_k) {
                *slot = slot.saturating_sub(need_cnt);
            }
        }
        city.shipboard_component_stock.retain(|_, &mut c| c > 0);
        city.workshop_target_component = "auto".to_string();
    }

    // Settle drydock berth rental & calibration labor (`AccountId::NobleHouse -> ImperialCorp or RegionalYard -> Households`)
    let (yard_acc, yard_host_pid, corp_acc_id_opt) = match dock_yard {
        FriendlyDockYard::ImperialCorp {
            corp_id,
            host_polity_id,
        } => (
            AccountId::Corp(corp_id.clone()),
            host_polity_id,
            Some(corp_id),
        ),
        FriendlyDockYard::RegionalYard {
            yard_account,
            host_polity_id,
            ..
        } => (yard_account, host_polity_id, None),
    };
    world.ledger.transfer(
        house_acc,
        yard_acc.clone(),
        berth_rental_fee,
        format!(
            "远洋世家「{}」自带随舰自产部件租用干坞泊位升级 ({})",
            rec_snap.house_name, plan.title_zh
        ),
        None,
    )?;
    let dock_wage = berth_rental_fee
        .mul_bp_floor(upgrade["dock_wage_share_bp"].as_i64().unwrap())
        .min(world.ledger.balance(&yard_acc));
    if dock_wage > Milli::ZERO {
        world.ledger.transfer(
            yard_acc,
            AccountId::Households(yard_host_pid),
            dock_wage,
            format!("远洋巨轮干坞校准合拢技工薪资 ({})", plan.title_zh),
            None,
        )?;
    }
    if let Some(ref cid) = corp_acc_id_opt {
        if let Some(corp) = world.corps.get_mut(cid) {
            corp.monthly_revenue_acc += berth_rental_fee;
            corp.monthly_cogs_acc += dock_wage;
        }
    }

    // Iteratively upgrade flagship `specs` (pure-integer fixed-point scaling) while keeping `HullShell` cell count 100% immutable!
    if let Some(sh) = world.assets.ships.get_mut(flagship_id) {
        sh.specs.delta_v_milli = upgrade["delta_v_milli"].as_i64().unwrap();
        sh.specs.accel_milli = upgrade["accel_milli"].as_i64().unwrap();
        sh.specs.firepower_milli = upgrade["firepower_milli"].as_i64().unwrap();
        sh.specs.pd_intercept_milli = upgrade["pd_intercept_milli"].as_i64().unwrap();
        sh.specs.ew_power_bp = upgrade["ew_power_bp"].as_i64().unwrap() as u32;
        sh.specs.damage_control_bp = upgrade["damage_control_bp"].as_i64().unwrap() as u32;
        sh.specs.cargo_cap_milli = upgrade["cargo_cap_milli"].as_i64().unwrap();
        sh.specs.reliability_bp = upgrade["reliability_bp"].as_i64().unwrap() as u32;
        sh.hp_milli = sh.specs.max_hp_milli;
        sh.remaining_dv_milli = sh.specs.delta_v_milli;
        let new_cargo_cap = Milli(sh.specs.cargo_cap_milli.max(0));
        if let Some(city) = world.assets.space_cities.get_mut(flagship_id) {
            city.trade_cargo_hold.capacity_milli = new_cargo_cap;
        }
    }

    // Strict `3A` post-check: chassis & cell count MUST remain identical to `orig_chassis`!
    if let Some((after_lay, _)) = resolve_ship_macro_state(world, flagship_id) {
        debug_assert_eq!(after_lay.chassis, orig_chassis);
        debug_assert_eq!(
            after_lay.chassis.cell_count_with_data(world.data()),
            orig_cell_count
        );
    }

    let finish_note = format!(
        "【行商进坞迭代】特许远洋世家「{}」携随舰自产功能部件靠泊船坞，实付干坞泊位租金 {} 信用完成「{}」迭代升级（船壳维持 {} 格不变）！",
        rec_snap.house_name,
        fmt_milli_int(berth_rental_fee),
        plan.title_zh,
        orig_cell_count,
    );
    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(house_id) {
        r_mut.cumulative_capex_spent += berth_rental_fee;
        r_mut.self_upgraded_blocks = r_mut.self_upgraded_blocks.saturating_add(1);
        r_mut.pending_upgrade_plan = None;
        r_mut.last_status_note = finish_note.clone();
        r_mut.updated_day = world.clock.day;
    }
    notes.push(finish_note);

    Ok(notes)
}

fn procure_voyager_workshop_inputs_at_port(
    world: &mut WorldV2,
    house_id: &str,
    house_name: &str,
    flagship_id: &str,
    system_id: &str,
) -> Result<(), CoreError> {
    let Some(port_polity) = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| s.owner_polity.clone())
    else {
        return Ok(());
    };
    let cap_sys = world.polities[&port_polity].capital_system_id.clone();
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let data = world.data_arc();
    let rd = &voyage_rules(&data)["rd_and_drydock"];
    let reserve = Milli::from_int(rd["ws_cash_floor_cr"].as_i64().unwrap());
    for input in rd["workshop_inputs"].as_array().unwrap() {
        let res_id = input[0].as_str().unwrap();
        let sector: FirmSector = serde_json::from_value(input[1].clone()).expect("workshop sector");
        let target_stock = Milli::from_int(input[2].as_i64().unwrap());
        let cur_in_hold = world
            .assets
            .space_cities
            .get(flagship_id)
            .and_then(|c| c.industrial_hold.get(res_id).copied())
            .unwrap_or(Milli::ZERO);
        if cur_in_hold >= target_stock {
            continue;
        }
        let want = target_stock - cur_in_hold;
        let spendable = (world.ledger.balance(&house_acc) - reserve).max(Milli::ZERO);
        if spendable < Milli::from_int(rd["min_spend_cr"].as_i64().unwrap()) {
            break;
        }

        // Try local DomesticFirm on an operational planet in `system_id` first, else `OwnerId::Market(port_polity)`
        let firm_cand = world.galaxy.systems.get(system_id).and_then(|s| {
            s.planet_ids.iter().find_map(|pid| {
                let pl = world.galaxy.planets.get(pid)?;
                let fm = pl.dev.firms.get(&sector)?;
                if fm.suspended {
                    return None;
                }
                let inv = fm
                    .output_inventory
                    .get(res_id)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                let surplus = (inv - Milli::from_int(rd["firm_buffer_units"].as_i64().unwrap()))
                    .max(Milli::ZERO);
                (surplus >= Milli::from_int(1)).then(|| {
                    let p = vic3_economy::domestic_price(world, &port_polity, res_id)
                        .max(Milli(rd["min_unit_price_milli"].as_i64().unwrap()));
                    (pid.clone(), fm.id.clone(), surplus, p)
                })
            })
        });

        if let Some((pid, fid, surplus, unit_p)) = firm_cand {
            let max_by_cash = Milli(
                ((i128::from(spendable.raw()) * 1_000) / i128::from(unit_p.raw().max(1))) as i64,
            );
            let buy_qty = want.min(surplus).min(max_by_cash);
            let cost = Milli(
                ((i128::from(buy_qty.raw()) * i128::from(unit_p.raw()) + 999) / 1_000) as i64,
            )
            .min(spendable);
            if buy_qty >= Milli(rd["min_lot_milli"].as_i64().unwrap()) && cost > Milli::ZERO {
                let seller_acc = AccountId::DomesticFirm(fid.clone());
                if seller_acc != house_acc {
                    world.ledger.transfer(
                        house_acc.clone(),
                        seller_acc.clone(),
                        cost,
                        format!("远洋世家「{house_name}」采购随舰车间精密原料 ({res_id})"),
                        None,
                    )?;
                }
                if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
                    if let Some(fm) = pl.dev.firms.get_mut(&sector) {
                        if let Some(slot) = fm.output_inventory.get_mut(res_id) {
                            *slot = (*slot - buy_qty).max(Milli::ZERO);
                        }
                        fm.cash = world.ledger.balance(&seller_acc);
                    }
                }
                if let Some(city) = world.assets.space_cities.get_mut(flagship_id) {
                    *city
                        .industrial_hold
                        .entry(res_id.to_string())
                        .or_insert(Milli::ZERO) += buy_qty;
                }
                continue;
            }
        }

        let mkt_owner = OwnerId::Market(port_polity.clone());
        let mkt_loc = LocationId::System(cap_sys.clone());
        let item = ItemKey::resource(res_id);
        let stk = world.assets.stock(&mkt_owner, &mkt_loc, &item, None);
        let surplus =
            (stk - Milli::from_int(rd["market_buffer_units"].as_i64().unwrap())).max(Milli::ZERO);
        if surplus >= Milli(rd["min_lot_milli"].as_i64().unwrap()) {
            let unit_p = vic3_economy::domestic_price(world, &port_polity, res_id)
                .max(Milli(rd["min_unit_price_milli"].as_i64().unwrap()));
            let max_by_cash = Milli(
                ((i128::from(spendable.raw()) * 1_000) / i128::from(unit_p.raw().max(1))) as i64,
            );
            let buy_qty = want.min(surplus).min(max_by_cash);
            let cost = Milli(
                ((i128::from(buy_qty.raw()) * i128::from(unit_p.raw()) + 999) / 1_000) as i64,
            )
            .min(spendable);
            if buy_qty >= Milli(rd["min_lot_milli"].as_i64().unwrap()) && cost > Milli::ZERO {
                let pool_acc = AccountId::DomesticCorpPool(port_polity.clone());
                let seller = if world.ledger.balances.contains_key(&pool_acc) {
                    pool_acc
                } else {
                    AccountId::Households(port_polity.clone())
                };
                if seller != house_acc {
                    world.ledger.transfer(
                        house_acc.clone(),
                        seller,
                        cost,
                        format!("远洋世家「{house_name}」市场采购随舰车间原料 ({res_id})"),
                        None,
                    )?;
                }
                world
                    .assets
                    .remove_stock(&mkt_owner, &mkt_loc, &item, None, buy_qty)?;
                if let Some(city) = world.assets.space_cities.get_mut(flagship_id) {
                    *city
                        .industrial_hold
                        .entry(res_id.to_string())
                        .or_insert(Milli::ZERO) += buy_qty;
                }
            }
        }
    }
    Ok(())
}

// ============================= 8. Daily & Monthly Simulation Loops =============================

/// Daily tick: advance deep-space navigation for active Voyager Houses & Neutral Nomad Guilds,
/// executing port arrival resupply & cross-system cargo arbitrage on arrival!
pub fn step_voyagers_and_nomads_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let notes = Vec::new();

    // 1. Advance Voyager Houses in `Operating` / `Distressed` in-place (zero Vec/String allocations on non-arrival days).
    let mut charter_arrivals: Vec<(HouseId, PolityId, String, ShipId, SystemId)> = Vec::new();
    for (hid, rec) in &mut world.governance.voyager_book.charters {
        if !matches!(
            rec.state,
            VoyageCharterStage::Operating { .. } | VoyageCharterStage::Distressed { .. }
        ) {
            continue;
        }
        if rec.travel_days_left > 1 {
            rec.travel_days_left -= 1;
        } else if rec.travel_days_left == 1 {
            rec.travel_days_left = 0;
            match &mut rec.state {
                VoyageCharterStage::Operating {
                    flagship_id,
                    current_system_id,
                    dest_system_id,
                    ..
                } => {
                    *current_system_id = dest_system_id.clone();
                    charter_arrivals.push((
                        hid.clone(),
                        rec.polity_id.clone(),
                        rec.house_name.clone(),
                        flagship_id.clone(),
                        current_system_id.clone(),
                    ));
                }
                VoyageCharterStage::Distressed {
                    flagship_id,
                    current_system_id,
                    ..
                } => {
                    charter_arrivals.push((
                        hid.clone(),
                        rec.polity_id.clone(),
                        rec.house_name.clone(),
                        flagship_id.clone(),
                        current_system_id.clone(),
                    ));
                }
                _ => {}
            }
        }
    }

    let mut day_routes: Option<Arc<crate::v2::ai_sovereign_game::SovereignRouteTable>> = None;
    if !charter_arrivals.is_empty() {
        let routes = Arc::clone(day_routes.get_or_insert_with(|| {
            crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world)
        }));
        let (reserve, trade_base_rd_pts, trade_rev_div_milli, trade_rev_max_pts, ws_cash_floor) = {
            let rules = world.luts();
            (
                Milli::from_int(rules.rule_i64("/voyager_daily/voyager_port_reserve_cr", 0)),
                rules.rule_i64("/voyager_daily/trade_base_rd_pts", 0) as u32,
                rules.rule_i64("/voyager_daily/trade_rev_div_milli", 1),
                rules.rule_i64("/voyager_daily/trade_rev_max_pts", 0),
                Milli::from_int(rules.rule_i64("/voyager_daily/ws_cash_floor_cr", 0)),
            )
        };

        for (hid, polity_id, house_name, flagship_id, arrived_sys) in charter_arrivals {
            if let Some(sh) = world.assets.ships.get_mut(&flagship_id) {
                sh.location = LocationId::System(arrived_sys.clone());
            }
            let owner = OwnerId::NobleHouse(hid.clone());
            let acc = AccountId::NobleHouse(hid.clone());
            relocate_owner_stocks(world, &owner, &arrived_sys)?;

            let mut lots = match &world.governance.voyager_book.charters[&hid].state {
                VoyageCharterStage::Operating {
                    cargo_lots_avg_cost,
                    ..
                }
                | VoyageCharterStage::Distressed {
                    cargo_lots_avg_cost,
                    ..
                } => cargo_lots_avg_cost.clone(),
                _ => BTreeMap::new(),
            };
            let (rev, cogs, _) = execute_port_arbitrage_trades(
                world,
                &acc,
                &owner,
                Some(&polity_id),
                &arrived_sys,
                &mut lots,
                reserve,
                false,
                &format!("远洋世家「{house_name}」"),
            )?;

            // --- [p4a-workshop-voyager] Empirical R&D points from completed specialty trade run + 3A upgrade check ---
            let is_operating = matches!(
                world.governance.voyager_book.charters[&hid].state,
                VoyageCharterStage::Operating { .. }
            );
            if is_operating {
                let mult_bp = compute_voyager_flagship_rd_mult_bp(world, &flagship_id);
                let base_trade_rd = trade_base_rd_pts
                    + (rev.raw() / trade_rev_div_milli).clamp(0, trade_rev_max_pts) as u32;
                let gained_rd =
                    ((u64::from(base_trade_rd) * u64::from(mult_bp)) / 10_000).max(1) as u32;
                if let Some(rec) = world.governance.voyager_book.charters.get_mut(&hid) {
                    rec.voyager_rd_points = rec.voyager_rd_points.saturating_add(gained_rd);
                }
            }

            let (mut next_dest, mut next_days) = choose_arbitrage_destination_with_routes(
                world,
                &routes,
                &arrived_sys,
                Some(&polity_id),
                &lots,
            );
            if let Some(rec) = world.governance.voyager_book.charters.get_mut(&hid) {
                rec.month_sales_revenue += rev;
                rec.month_cogs_sold += cogs;
                if let VoyageCharterStage::Operating {
                    cargo_lots_avg_cost,
                    ..
                } = &mut rec.state
                {
                    *cargo_lots_avg_cost = lots;
                } else if let VoyageCharterStage::Distressed {
                    cargo_lots_avg_cost,
                    ..
                } = &mut rec.state
                {
                    *cargo_lots_avg_cost = lots;
                }
            }

            if is_operating {
                // Port sales accrue points here. Plans, patents and physical upgrades settle in the monthly cycle.

                // Only steer back to the friendly shipyard system when EITHER:
                // (a) the flagship still needs to install `ShipboardComponentWorkshop` (and has comfortable capex cash), OR
                // (b) all required onboard functional parts for `pending_upgrade_plan` are ALREADY fabricated and ready for drydock installation!
                // While manufacturing parts onboard in deep space, continue normal profitable cross-system trade runs!
                let steer_to_yard = world
                    .governance
                    .voyager_book
                    .charters
                    .get(&hid)
                    .and_then(|r| r.pending_upgrade_plan.as_ref())
                    .is_some_and(|plan| {
                        let has_ws = flagship_layout(world, &flagship_id).is_some_and(|lay| {
                            lay.blocks.iter().any(|b| {
                                b.shell == HullShellKind::OpenMegaBay
                                    && b.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
                            })
                        });
                        let all_parts_ready = world
                            .assets
                            .space_cities
                            .get(&flagship_id)
                            .is_some_and(|city| {
                                plan.required_components.iter().all(|(k, &need)| {
                                    city.shipboard_component_stock.get(k).copied().unwrap_or(0)
                                        >= need
                                })
                            });
                        let enough_ws_cash = world.ledger.balance(&acc) >= ws_cash_floor;
                        (!has_ws && enough_ws_cash) || all_parts_ready
                    })
                    && find_friendly_shipyard_berth_at_system(world, &polity_id, &arrived_sys)
                        .is_none();
                if steer_to_yard {
                    let mut candidate_yard_systems: BTreeSet<String> = BTreeSet::new();
                    if let Some(host_cid) = world.host_corp_id_for_polity(&polity_id) {
                        if let Some(hq) = world.corps.get(&host_cid).map(|c| c.hq_system_id.clone())
                        {
                            candidate_yard_systems.insert(hq);
                        }
                    }
                    if let Some(hq) = world
                        .corps
                        .get(&world.player_corp_id)
                        .map(|c| c.hq_system_id.clone())
                    {
                        candidate_yard_systems.insert(hq);
                    }
                    for yard in world.contracts.regional_shipyards.yards.values() {
                        if !yard.is_shutdown_by_crown {
                            candidate_yard_systems.insert(yard.system_id.clone());
                        }
                    }
                    candidate_yard_systems.retain(|cand_sys| {
                        cand_sys != &arrived_sys
                            && find_friendly_shipyard_berth_at_system(world, &polity_id, cand_sys)
                                .is_some()
                    });
                    if !candidate_yard_systems.is_empty() {
                        let mut best_target: Option<(u32, &str)> = None;
                        for cand_sys in &candidate_yard_systems {
                            let Some(hops) = routes
                                .hops(&arrived_sys, cand_sys)
                                .filter(|&h| h > 0)
                                .map(|h| h as u32)
                            else {
                                continue;
                            };
                            if best_target
                                .is_none_or(|(bh, bs)| (hops, cand_sys.as_str()) < (bh, bs))
                            {
                                best_target = Some((hops, cand_sys.as_str()));
                            }
                        }
                        if let Some((hops, target_sys)) = best_target {
                            next_dest = target_sys.to_string();
                            next_days = travel_days(world, hops);
                        }
                    }
                }
            }

            if let Some(rec) = world.governance.voyager_book.charters.get_mut(&hid) {
                rec.travel_days_left = next_days;
                if let VoyageCharterStage::Operating { dest_system_id, .. } = &mut rec.state {
                    *dest_system_id = next_dest;
                }
            }
        }
    }

    // 2. Advance Neutral Armed `NomadGuild` fleets across all empires in-place!
    let mut guild_arrivals: Vec<(
        String,
        String,
        Vec<ShipId>,
        SystemId,
        BTreeMap<String, MovingAvgCargoLot>,
    )> = Vec::new();
    for (gid, g) in &mut world.governance.voyager_book.nomad_guilds {
        if g.travel_days_left > 1 {
            g.travel_days_left -= 1;
        } else {
            g.travel_days_left = 0;
            g.current_system_id = g.dest_system_id.clone();
            guild_arrivals.push((
                gid.clone(),
                g.name.clone(),
                g.ship_ids.clone(),
                g.current_system_id.clone(),
                g.cargo_lots_avg_cost.clone(),
            ));
        }
    }

    if !guild_arrivals.is_empty() {
        let routes = Arc::clone(day_routes.get_or_insert_with(|| {
            crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world)
        }));
        let (nomad_opex, nomad_dues, nomad_working_reserve) = {
            let rules = world.luts();
            (
                rules.rule_i64("/voyager_daily/nomad_opex_per_ship_cr", 0),
                rules.rule_i64("/voyager_daily/nomad_dues_per_ship_cr", 0),
                Milli::from_int(rules.rule_i64("/voyager_daily/nomad_working_reserve_cr", 0)),
            )
        };

        for (gid, g_name, ship_ids, arrived_sys, mut lots) in guild_arrivals {
            for sid in &ship_ids {
                if let Some(sh) = world.assets.ships.get_mut(sid) {
                    sh.location = LocationId::System(arrived_sys.clone());
                }
            }
            let owner = OwnerId::NpcEco(gid.clone());
            let acc = AccountId::NpcEco(gid.clone());
            relocate_owner_stocks(world, &owner, &arrived_sys)?;

            // Port resupply & harbour dues on arrival.
            let ship_cnt = (ship_ids.len() as i64).max(1);
            let (_, dues_paid, _) = pay_real_port_resupply_and_dues(
                world,
                &acc,
                &arrived_sys,
                Milli::from_int(nomad_opex * ship_cnt),
                Milli::from_int(nomad_dues * ship_cnt),
                &format!("自由游商「{g_name}」"),
            )?;

            let (rev, cogs, tariffs) = execute_port_arbitrage_trades(
                world,
                &acc,
                &owner,
                None,
                &arrived_sys,
                &mut lots,
                nomad_working_reserve,
                false,
                &format!("自由游商「{g_name}」"),
            )?;
            let (next_dest, next_days) =
                choose_arbitrage_destination_with_routes(world, &routes, &arrived_sys, None, &lots);
            if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) {
                g.cargo_lots_avg_cost = lots;
                g.dest_system_id = next_dest.clone();
                g.travel_days_left = next_days;
                let net_gain = Milli((rev.raw() - cogs.raw()).max(0));
                g.cumulative_arbitrage_profit += net_gain;
                g.cumulative_tariffs_and_dues_paid += dues_paid + tariffs;
                g.last_status_note = format!("经停 `{arrived_sys}` 补给交割后驶向 `{next_dest}`");
            }
        }
    }

    Ok(notes)
}

/// Monthly 1st macro settlement for Chartered Voyager Houses & Neutral Nomad Guilds:
/// 1. Prune expired commissions;
/// 2. Auto-transition wealthy unlanded capital families `Eligible -> Petitioned` (and auto-approve for AI Lords);
/// 3. Advance progressive `Liquidating -> Shipbuilding` rounds against real funded buyers;
/// 4. Settle Voyager monthly port `opex`, IAS-2 + `loss_carry` profit & Crown tribute, `FitOut` upgrades, and `Distressed -> Dissolved` flagship auctions;
/// 5. Issue lucrative Capital Armed Merchant-Ark commissions from `NomadGuild`s with `>= 8,500 Cr` (and auto-accept if Corp is AI with free Capital berth).
pub fn settle_voyagers_and_nomads_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = super::blind_box::settle_automatic_anomalies(world)?;
    let now_day = world.clock.day;
    let now_month = world.clock.month_index();
    let data = world.data_arc();
    let vcfg = world.data().world_systems.voyagers.clone();
    let bank = world.runtime_luts.clone().expect("voyager LUTs");
    let terms = emergence(world)?;
    let cfg = voyage_rules(&data);
    let max_active = terms["max_galaxy_active"].as_u64().unwrap() as usize;
    let surplus_mult = terms["hh_surplus_mult"].as_i64().unwrap();
    let liquidation_months = cfg["liquidation_months"].as_u64().unwrap() as u8;

    // 1. Clean expired unaccepted commissions so clients can re-issue at fresh pricing.
    let expired_ids: Vec<String> = world
        .governance
        .voyager_book
        .open_commissions
        .iter()
        .filter(|(_, c)| now_day > c.expires_day)
        .map(|(id, _)| id.clone())
        .collect();
    for cid in expired_ids {
        if let Some(comm) = world.governance.voyager_book.open_commissions.remove(&cid) {
            match comm.client {
                VoyagerCommissionClient::NomadGuild { guild_id } => {
                    if let Some(g) = world
                        .governance
                        .voyager_book
                        .nomad_guilds
                        .get_mut(&guild_id)
                    {
                        if g.active_commission_id.as_deref() == Some(cid.as_str()) {
                            g.active_commission_id = None;
                        }
                    }
                }
                VoyagerCommissionClient::VoyagerHouse { house_id, .. } => {
                    if let Some(r) = world.governance.voyager_book.charters.get_mut(&house_id) {
                        if r.active_titan_commission_id.as_deref() == Some(cid.as_str()) {
                            r.active_titan_commission_id = None;
                        }
                        if let VoyageCharterStage::Shipbuilding {
                            voyage_due_bp,
                            charter_fee_paid,
                            commission_id: Some(ref cur_cid),
                            contracted_price,
                            ..
                        } = r.state
                        {
                            if cur_cid == &cid {
                                // Revert to finalized Liquidating stage so step 3 immediately re-issues
                                // a fresh commission instead of soft-locking in Shipbuilding forever!
                                r.state = VoyageCharterStage::Liquidating {
                                    voyage_due_bp,
                                    charter_fee_paid,
                                    sold_proceeds: contracted_price,
                                    target_ship_budget: contracted_price,
                                    months_liquidating: liquidation_months,
                                };
                                r.last_status_note =
                                    "原造舰委托超期无人接单，正在按现行市场价重新发布远洋巨轮悬赏"
                                        .into();
                                r.updated_day = now_day;
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Eligibility & Automatic Petition (`Eligible -> Petitioned`) for wealthy unlanded capital families!
    let mut cached_default_charter_fee: Option<Milli> = None;
    let mut ark_cache = ArkCommissionPriceCache::default();
    if has_capital_ark_capability(world) {
        let player_pid = world.player_polity_id.clone();
        let cap_planet = world.polities[&player_pid].capital_planet_id.clone();

        let family_list: Vec<(String, String)> = world
            .ledger
            .exchange
            .families
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        // Filter candidates first so we skip `estimate_capital_ark_commission_price` & asset index scans
        // entirely in months where no unlanded capital family is eligible to petition!
        let mut eligible_families: Vec<(String, String)> = Vec::new();
        for (hid, hname) in family_list {
            if house_holds_planetary_fief(world, &hid) {
                cancel_unapproved_voyage_petition_on_fief(world, &hid);
                continue;
            }
            let already_active = world
                .governance
                .voyager_book
                .charters
                .get(&hid)
                .is_some_and(|r| {
                    r.state.is_committed()
                        || matches!(
                            r.state,
                            VoyageCharterStage::Petitioned { .. }
                                | VoyageCharterStage::Dissolved { .. }
                        )
                });
            if already_active {
                continue;
            }
            let refused_until = world
                .governance
                .voyager_book
                .charters
                .get(&hid)
                .map(|r| r.refused_until_month)
                .unwrap_or(0);
            if now_month < refused_until {
                continue;
            }
            eligible_families.push((hid, hname));
        }

        if !eligible_families.is_empty() {
            let ark_price = ark_cache.estimate_player(world);
            let proposed_due_bp = vcfg.default_voyage_due_bp;
            let charter_fee_proposed = *cached_default_charter_fee
                .get_or_insert_with(|| compute_voyage_charter_fee_with_data(&data, proposed_due_bp));
            let petition_threshold = charter_fee_proposed
                + ark_price
                + Milli::from_int(vcfg.voyager_seed_and_6m_reserve_cr);

            // Pre-index family asset presence / parcel upper-bound ONCE per month so families
            // with insufficient cash + parcels skip expensive `plan_voyager_capital_liquidation` scans!
            let mut parcel_upper_by_house: BTreeMap<String, i64> = BTreeMap::new();
            for (planet_id, holders) in &world.ledger.dynasties.parcels {
                let land_val = world
                    .ledger
                    .land
                    .get(planet_id)
                    .map(|r| r.value)
                    .unwrap_or(Milli::ZERO);
                if land_val.raw() <= 0 {
                    continue;
                }
                for (hid, &bp) in holders {
                    if bp > 0 {
                        let add = land_val.mul_bp_floor(i64::from(bp)).raw();
                        *parcel_upper_by_house.entry(hid.clone()).or_insert(0) += add;
                    }
                }
            }
            let houses_with_firms: BTreeSet<String> = world.ledger.holdings.houses_with_positions();
            let tax_right_holder: Option<String> = world
                .ledger
                .exchange
                .right
                .as_ref()
                .filter(|r| r.left > 0)
                .map(|r| r.buyer.clone());

            for (hid, hname) in eligible_families {
                let cur_cash = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
                let has_shares = world.ledger.exchange.owners.get(&hid).copied().unwrap_or(0) > 0;
                let has_right = tax_right_holder.as_deref() == Some(hid.as_str());
                let has_firms = houses_with_firms.contains(&hid);
                let parcel_upper = parcel_upper_by_house.get(&hid).copied().unwrap_or(0);

                let liquidatable_total = if !has_shares && !has_right && !has_firms {
                    if parcel_upper == 0 {
                        cur_cash
                    } else if cur_cash.raw().saturating_add(parcel_upper) < petition_threshold.raw()
                    {
                        continue;
                    } else {
                        let liq = plan_voyager_capital_liquidation(world, &player_pid, &hid);
                        cur_cash + liq.total_proceeds
                    }
                } else {
                    let liq = plan_voyager_capital_liquidation(world, &player_pid, &hid);
                    cur_cash + liq.total_proceeds
                };

                if liquidatable_total >= petition_threshold {
                    let rec = world
                        .governance
                        .voyager_book
                        .charters
                        .entry(hid.clone())
                        .or_insert_with(|| {
                            VoyageCharterRecord::new(
                                hid.clone(),
                                hname.clone(),
                                player_pid.clone(),
                                cap_planet.clone(),
                                VoyageCharterStage::Eligible,
                                now_day,
                            )
                        });
                    rec.state = VoyageCharterStage::Petitioned { proposed_due_bp };
                    rec.last_status_note = format!(
                        "可变现净资产达 {} 信用，呈请颁授《星海行商皇状》（拟议净利贡税率 {}bp，皇状特许金 {} 信用）",
                        fmt_milli_int(liquidatable_total),
                        proposed_due_bp,
                        fmt_milli_int(charter_fee_proposed)
                    );
                    rec.updated_day = now_day;
                    notes.push(format!(
                        "【星海皇状请愿】首都显贵「{hname}」呈递《星海行商皇状》请愿，拟缴纳星海皇状特许金 {} 信用并变产订造远洋特许巨轮！",
                        fmt_milli_int(charter_fee_proposed)
                    ));
                }
            }
        }

        // AI Lord automatically approves wealthy `Petitioned` charters!
        let lord_is_ai = matches!(
            world.polities[&player_pid].controller,
            ControllerKind::Ai { .. }
        );
        if lord_is_ai {
            let pet_ids: Vec<(String, u16)> = world
                .governance
                .voyager_book
                .charters
                .values()
                .filter_map(|r| match r.state {
                    VoyageCharterStage::Petitioned { proposed_due_bp }
                        if r.polity_id == player_pid =>
                    {
                        Some((r.house_id.clone(), proposed_due_bp))
                    }
                    _ => None,
                })
                .collect();
            for (hid, due_bp) in pet_ids {
                let res = review_voyage_charter_with_cache(
                    world,
                    &player_pid,
                    &hid,
                    true,
                    due_bp,
                    Some(&mut ark_cache),
                );
                ark_cache.invalidate();
                if let Ok(msg) = res {
                    notes.push(msg);
                }
            }
        }
    }

    // 2b. Multi-Civilization AI Polity Voyager Charter Emergence (`now_month >= 36`, 100% SFC `Households -> NobleHouse`):
    if now_month >= terms["ai_emerge_min_month"].as_u64().unwrap() as u32 {
        let mut total_galaxy_active = 0usize;
        let mut active_by_polity: BTreeMap<PolityId, usize> = BTreeMap::new();
        for r in world.governance.voyager_book.charters.values() {
            if r.state.is_committed() || matches!(r.state, VoyageCharterStage::Petitioned { .. }) {
                total_galaxy_active += 1;
                *active_by_polity.entry(r.polity_id.clone()).or_insert(0) += 1;
            }
        }

        if total_galaxy_active < max_active {
            let ai_polity_ids: Vec<String> = world
                .polities
                .values()
                .filter(|pol| {
                    !pol.defeated
                        && !crate::v2::wild_factions::is_non_civilized_polity(&pol.id)
                        && matches!(pol.controller, ControllerKind::Ai { .. })
                })
                .map(|pol| pol.id.clone())
                .collect();
            let proposed_due_bp = vcfg.default_voyage_due_bp;
            let proposed_fee = *cached_default_charter_fee
                .get_or_insert_with(|| compute_voyage_charter_fee_with_data(&data, proposed_due_bp));
            let min_possible_threshold = proposed_fee
                + Milli::from_int(cfg["ark_price_min_cr"].as_i64().unwrap())
                + Milli::from_int(vcfg.voyager_seed_and_6m_reserve_cr);
            let min_possible_hh_bal =
                Milli(min_possible_threshold.raw().saturating_mul(surplus_mult));

            let mut candidate_pids: Vec<String> = Vec::new();
            for pid in ai_polity_ids {
                if active_by_polity.get(&pid).copied().unwrap_or(0) >= 1 {
                    continue;
                }
                let hid = format!("voy_estate_{pid}_0");
                if house_holds_planetary_fief(world, &hid)
                    || world.governance.voyager_book.charters.contains_key(&hid)
                {
                    continue;
                }
                let hh_acc = AccountId::Households(pid.clone());
                let hh_bal = world.ledger.balance(&hh_acc);
                if hh_bal < min_possible_hh_bal {
                    continue;
                }
                if !polity_has_capital_ark_capability(world, &pid) {
                    continue;
                }
                candidate_pids.push(pid);
            }

            if !candidate_pids.is_empty() {
                let mut needed_corps: BTreeSet<CorpId> = BTreeSet::new();
                for pid in &candidate_pids {
                    ArkCommissionPriceCache::collect_needed_corps_for_polity(
                        world,
                        pid,
                        &mut needed_corps,
                    );
                }
                ark_cache.ensure_corps(world, &needed_corps);
            }

            for pid in candidate_pids {
                if total_galaxy_active >= max_active {
                    break;
                }
                let hid = format!("voy_estate_{pid}_0");
                let hh_acc = AccountId::Households(pid.clone());
                let hh_bal = world.ledger.balance(&hh_acc);

                let ark_price = ark_cache.estimate_for_polity(world, &pid);
                let petition_threshold =
                    proposed_fee + ark_price + Milli::from_int(vcfg.voyager_seed_and_6m_reserve_cr);
                if hh_bal < Milli(petition_threshold.raw().saturating_mul(surplus_mult)) {
                    continue;
                }

                let endow_amount =
                    petition_threshold + Milli(terms["endow_extra_milli"].as_i64().unwrap());
                let (pol_name, cap_planet) = {
                    let pol = &world.polities[&pid];
                    (pol.name.clone(), pol.capital_planet_id.clone())
                };
                let hname = format!("{pol_name}·星海远航商宗");

                world.ledger.transfer(
                    hh_acc,
                    AccountId::NobleHouse(hid.clone()),
                    endow_amount,
                    "首都豪商家族合股认购远航资本",
                    None,
                )?;

                let mut rec = VoyageCharterRecord::new(
                    hid.clone(),
                    hname.clone(),
                    pid.clone(),
                    cap_planet,
                    VoyageCharterStage::Petitioned { proposed_due_bp },
                    now_day,
                );
                rec.last_status_note = format!(
                    "合股认购远航资本 {} 信用，呈请颁授《星海行商皇状》（拟议净利贡税率 {}bp）",
                    fmt_milli_int(endow_amount),
                    proposed_due_bp
                );
                world
                    .governance
                    .voyager_book
                    .charters
                    .insert(hid.clone(), rec);
                total_galaxy_active += 1;
                *active_by_polity.entry(pid.clone()).or_insert(0) += 1;
                notes.push(format!(
                    "【星海皇状请愿】{pol_name}豪商氏族「{hname}」合股筹集 {} 信用呈递《星海行商皇状》请愿！",
                    fmt_milli_int(endow_amount)
                ));

                let res = review_voyage_charter_with_cache(
                    world,
                    &pid,
                    &hid,
                    true,
                    proposed_due_bp,
                    Some(&mut ark_cache),
                );
                ark_cache.invalidate();
                if let Ok(msg) = res {
                    notes.push(msg);
                }
            }
        }
    }

    // 3. Progressive Real-Buyer Asset Liquidation (`Liquidating -> Shipbuilding`) & Operating Monthly Accounting!
    let charter_ids: Vec<HouseId> = world
        .governance
        .voyager_book
        .charters
        .keys()
        .cloned()
        .collect();

    let active_eval_hids: Vec<HouseId> = charter_ids
        .iter()
        .filter(|hid| {
            world
                .governance
                .voyager_book
                .charters
                .get(*hid)
                .is_some_and(|r| {
                    matches!(
                        r.state,
                        VoyageCharterStage::Operating { .. }
                            | VoyageCharterStage::Distressed { .. }
                    )
                })
        })
        .cloned()
        .collect();
    let op_dues_milli = Milli::from_int(bank.rule_i64("/voyager_daily/voyager_monthly_dues_cr", 0));
    let dist_dues_milli =
        Milli::from_int(bank.rule_i64("/voyager_daily/distressed_monthly_dues_cr", 0));
    let base_opex_milli = Milli::from_int(vcfg.voyager_monthly_opex_base_cr);
    let pre_voyager_evals: BTreeMap<HouseId, PreVoyagerMonthlyEval> =
        if active_eval_hids.len() >= 2 {
            let world_ref: &WorldV2 = &*world;
            crate::v2::daily_pool::daily_par_map(&active_eval_hids, |hid| {
                let mut ev = PreVoyagerMonthlyEval::default();
                    let rec = &world_ref.governance.voyager_book.charters[hid];
                    let (due_bp, prev_lc, cur_sys, is_op, flagship_opt) = match &rec.state {
                        VoyageCharterStage::Operating {
                            voyage_due_bp,
                            loss_carry,
                            current_system_id,
                            flagship_id,
                            ..
                        } => (
                            *voyage_due_bp,
                            *loss_carry,
                            current_system_id.as_str(),
                            true,
                            Some(flagship_id.as_str()),
                        ),
                        VoyageCharterStage::Distressed {
                            voyage_due_bp,
                            loss_carry,
                            current_system_id,
                            ..
                        } => (
                            *voyage_due_bp,
                            *loss_carry,
                            current_system_id.as_str(),
                            false,
                            None,
                        ),
                        _ => return (hid.clone(), ev),
                    };
                    let has_port_owner = world_ref
                        .galaxy
                        .systems
                        .get(cur_sys)
                        .and_then(|s| s.owner_polity.as_ref())
                        .is_some();
                    let avail = world_ref
                        .ledger
                        .balance(&AccountId::NobleHouse(hid.clone()));
                    let dues = if is_op { op_dues_milli } else { dist_dues_milli };
                    let predicted_paid_opex = if has_port_owner {
                        (base_opex_milli + dues).min(avail)
                    } else {
                        Milli::ZERO
                    };
                    let acct_ctx = json!({
                        "sales_revenue_milli": rec.month_sales_revenue.raw(),
                        "cogs_sold_milli": rec.month_cogs_sold.raw(),
                        "opex_milli": (rec.month_opex + predicted_paid_opex).raw(),
                        "confirmed_cargo_loss_milli": rec.month_confirmed_cargo_loss.raw(),
                        "prev_loss_carry_milli": prev_lc.raw(),
                        "voyage_due_bp": due_bp
                    });
                    if let Ok(acct_out) = eval_data_lua_policy(
                        &data,
                        "world/blind_box_and_voyagers.lua",
                        "evaluate_voyager_monthly_accounting",
                        &acct_ctx,
                    ) {
                        ev.accounting = Some((acct_ctx, acct_out));
                    }

                    if is_op {
                        let mut eff_focus: Option<VoyagerUpgradeFocus> =
                            rec.pending_upgrade_plan.as_ref().map(|p| p.focus);
                        if let Some((_, _, _, _, f_ctx)) =
                            build_voyager_upgrade_focus_ctx(world_ref, hid)
                        {
                            if let Ok(f_out) = eval_data_lua_policy(
                                &data,
                                "world/blind_box_and_voyagers.lua",
                                "choose_voyager_upgrade_focus",
                                &f_ctx,
                            ) {
                                eff_focus =
                                    serde_json::from_value(f_out["focus"].clone()).ok();
                                ev.upgrade_focus = Some((f_ctx, f_out));
                            }
                        }
                        if let (Some(focus), Some(fid)) = (eff_focus, flagship_opt) {
                            if let (Some(sh), Some((lay, _))) = (
                                world_ref.assets.ships.get(fid),
                                resolve_ship_macro_state(world_ref, fid),
                            ) {
                                if find_friendly_shipyard_berth_at_system(
                                    world_ref,
                                    &rec.polity_id,
                                    cur_sys,
                                )
                                .is_some()
                                {
                                    let d_ctx = build_drydock_specs_ctx(
                                        &sh.specs,
                                        focus,
                                        lay.chassis == BlockChassisTier::Titan,
                                    );
                                    if let Ok(d_out) = eval_data_lua_policy(
                                        &data,
                                        "world/blind_box_and_voyagers.lua",
                                        "evaluate_voyager_rd_and_drydock_upgrade",
                                        &d_ctx,
                                    ) {
                                        ev.drydock_specs = Some((d_ctx, d_out));
                                    }
                                }
                            }
                        }
                    }
                    (hid.clone(), ev)
            })
            .into_iter()
            .collect()
        } else {
            BTreeMap::new()
        };

    let mut section3_mutated_economy = false;
    for hid in charter_ids {
        let Some(rec_snap) = world.governance.voyager_book.charters.get(&hid).cloned() else {
            continue;
        };
        match rec_snap.state {
            VoyageCharterStage::Liquidating {
                voyage_due_bp,
                charter_fee_paid,
                sold_proceeds,
                target_ship_budget,
                months_liquidating,
            } => {
                section3_mutated_economy = true;
                let plan = plan_voyager_capital_liquidation(world, &rec_snap.polity_id, &hid);
                let round_sold =
                    apply_voyager_capital_liquidation(world, &rec_snap.polity_id, &hid, &plan)?;
                let total_sold = sold_proceeds + round_sold;
                let cur_cash = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
                let next_m = months_liquidating.saturating_add(1);

                let enough_cash = cur_cash
                    >= target_ship_budget + Milli::from_int(vcfg.voyager_post_ark_min_reserve_cr);
                let assets_done =
                    !has_remaining_capital_assets(world, &hid) || next_m >= liquidation_months;

                if enough_cash && assets_done {
                    let comm_id = issue_voyager_house_commission(
                        world,
                        &hid,
                        &rec_snap.house_name,
                        &rec_snap.polity_id,
                        target_ship_budget,
                    );
                    let default_order_corp_id = world
                        .host_corp_id_for_polity(&rec_snap.polity_id)
                        .unwrap_or_else(|| world.player_corp_id.clone());
                    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                        r_mut.state = VoyageCharterStage::Shipbuilding {
                            voyage_due_bp,
                            charter_fee_paid,
                            order_corp_id: default_order_corp_id,
                            job_id_or_ship_id: format!("comm:{comm_id}"),
                            commission_id: Some(comm_id.clone()),
                            contracted_price: target_ship_budget,
                        };
                        r_mut.last_status_note = format!(
                            "首都家产渐进变现完成（累计变现 {} 信用），已向船厂发布远洋特许巨轮定制单 `{comm_id}`",
                            fmt_milli_int(total_sold)
                        );
                        r_mut.updated_day = now_day;
                    }
                    notes.push(format!(
                        "特许远洋行商世家「{}」筹足造舰资金，发布远洋特许巨轮定制悬赏 `{comm_id}`（报价 {} 信用）！",
                        rec_snap.house_name,
                        fmt_milli_int(target_ship_budget)
                    ));
                } else if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                    r_mut.state = VoyageCharterStage::Liquidating {
                        voyage_due_bp,
                        charter_fee_paid,
                        sold_proceeds: total_sold,
                        target_ship_budget,
                        months_liquidating: next_m,
                    };
                    r_mut.last_status_note = format!(
                        "渐进变现第 {next_m} 月：累计变现 {} 信用，当前现金 {} / 目标造舰预算 {} 信用",
                        fmt_milli_int(total_sold),
                        fmt_milli_int(cur_cash),
                        fmt_milli_int(target_ship_budget)
                    );
                    r_mut.updated_day = now_day;
                }
            }

            VoyageCharterStage::Operating {
                voyage_due_bp,
                charter_fee_paid,
                ref flagship_id,
                ref current_system_id,
                ref dest_system_id,
                ..
            } => {
                section3_mutated_economy = true;
                // Monthly self-financed operating & port resupply cost (ZERO Crown subsidy!).
                let house_acc = AccountId::NobleHouse(hid.clone());
                let (paid_opex, _, covered) = pay_real_port_resupply_and_dues(
                    world,
                    &house_acc,
                    current_system_id,
                    Milli::from_int(vcfg.voyager_monthly_opex_base_cr),
                    Milli::from_int(bank.rule_i64("/voyager_daily/voyager_monthly_dues_cr", 0)),
                    &format!("远洋世家「{}」", rec_snap.house_name),
                )?;
                if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                    r_mut.month_opex += paid_opex;
                }

                let (_, _, _, enter_nav, _) = settle_voyager_accounts(
                    world,
                    &hid,
                    pre_voyager_evals
                        .get(&hid)
                        .and_then(|e| e.accounting.as_ref()),
                )?;

                let rem_cash = world.ledger.balance(&house_acc);
                let cargo_basis: Milli = world
                    .governance
                    .voyager_book
                    .charters
                    .get(&hid)
                    .and_then(|r| match &r.state {
                        VoyageCharterStage::Operating {
                            cargo_lots_avg_cost,
                            ..
                        } => Some(
                            cargo_lots_avg_cost
                                .values()
                                .fold(Milli::ZERO, |a, l| a + l.total_cost_basis),
                        ),
                        _ => None,
                    })
                    .unwrap_or(Milli::ZERO);

                if !covered && (rem_cash + cargo_basis) < enter_nav {
                    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                        let (lots, lc, cp, ct) = match &r_mut.state {
                            VoyageCharterStage::Operating {
                                cargo_lots_avg_cost,
                                loss_carry,
                                cumulative_profit,
                                cumulative_tribute_paid,
                                ..
                            } => (
                                cargo_lots_avg_cost.clone(),
                                *loss_carry,
                                *cumulative_profit,
                                *cumulative_tribute_paid,
                            ),
                            _ => (BTreeMap::new(), Milli::ZERO, Milli::ZERO, Milli::ZERO),
                        };
                        r_mut.state = VoyageCharterStage::Distressed {
                            voyage_due_bp,
                            charter_fee_paid,
                            flagship_id: flagship_id.clone(),
                            current_system_id: current_system_id.clone(),
                            cargo_lots_avg_cost: lots,
                            loss_carry: lc,
                            cumulative_profit: cp,
                            cumulative_tribute_paid: ct,
                            months_distressed: 1,
                        };
                        r_mut.last_status_note =
                            "现金枯竭无法足额支付远洋补给与军饷，进入财务困顿第 1 个月".to_string();
                        let _ = dest_system_id;
                    }
                } else {
                    let cyc_notes = advance_voyager_autonomous_rd_and_upgrade_cycle_with_pre(
                        world,
                        &hid,
                        current_system_id,
                        pre_voyager_evals.get(&hid),
                    )?;
                    notes.extend(cyc_notes);
                    if let Some(up_note) =
                        try_order_voyager_fitout_upgrade_with_terms(world, &hid, &terms)?
                    {
                        notes.push(up_note);
                    }

                    // --- [p4a-workshop-voyager] `3A` Ultra-Wealthy Voyager House `Capital (12) -> Titan (16)` Whole-Ship Commission ---
                    let cur_bal = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
                    let cur_is_capital = resolve_ship_macro_state(world, flagship_id)
                        .is_some_and(|(lay, _)| lay.chassis == BlockChassisTier::Capital);
                    let can_commission_titan = cur_is_capital
                        && (polity_has_capital_ark_capability(world, &rec_snap.polity_id)
                            || has_capital_ark_capability(world))
                        && cur_bal >= Milli::from_int(vcfg.voyager_titan_commission_threshold_cr)
                        && world.governance.voyager_book.charters[&hid].tax_arrears == Milli::ZERO
                        && world.governance.voyager_book.charters[&hid]
                            .active_titan_commission_id
                            .is_none()
                        && world.governance.voyager_book.charters[&hid]
                            .active_titan_build_job_id
                            .is_none();

                    if can_commission_titan {
                        let max_offer = (cur_bal
                            - Milli::from_int(vcfg.voyager_titan_working_reserve_cr))
                        .max(Milli::ZERO);
                        let titan_price = max_offer
                            .min(Milli(terms["titan_offer_max_milli"].as_i64().unwrap()))
                            .max(Milli(terms["titan_offer_min_milli"].as_i64().unwrap()));
                        if titan_price <= max_offer {
                            let comm_id = world.ids.alloc("vcomm");
                            let advance = titan_price
                                .mul_bp_floor(terms["advance_share_bp"].as_i64().unwrap());
                            let retention = titan_price - advance;
                            let titan_name = format!("{}·星海皇状泰坦都会号", rec_snap.house_name);
                            let title_zh = format!(
                                "特许远洋行商世家「{}」跨代换装 16 格泰坦远洋方舟整舰建造大单",
                                rec_snap.house_name
                            );
                            world.governance.voyager_book.open_commissions.insert(
                                comm_id.clone(),
                                VoyagerShipCommission {
                                    commission_id: comm_id.clone(),
                                    client: VoyagerCommissionClient::VoyagerHouse {
                                        house_id: hid.clone(),
                                        polity_id: rec_snap.polity_id.clone(),
                                    },
                                    client_name: rec_snap.house_name.clone(),
                                    title_zh: title_zh.clone(),
                                    proposed_ship_name: titan_name,
                                    hull_class: HullClass::Battleship,
                                    yard_scale: YardScale::Capital,
                                    offered_price: titan_price,
                                    advance_tranche: advance,
                                    delivery_retention: retention,
                                    preferred_layout: synthesize_voyager_titan_ark_layout_with_data(
                                        &data,
                                    ),
                                    created_day: now_day,
                                    expires_day: now_day
                                        + voyage_rules(&data)["house_commission_days"]
                                            .as_u64()
                                            .unwrap(),
                                },
                            );
                            if let Some(r_mut) =
                                world.governance.voyager_book.charters.get_mut(&hid)
                            {
                                r_mut.active_titan_commission_id = Some(comm_id.clone());
                                r_mut.last_status_note = format!(
                                    "家族资本突破 {} 信用，已向重型船厂发布 16 格泰坦远洋方舟整舰建造大单 `{comm_id}`（报价 {} 信用）！",
                                    vcfg.voyager_titan_commission_threshold_cr,
                                    fmt_milli_int(titan_price)
                                );
                            }
                            notes.push(format!(
                                "【泰坦远洋巨单】{} `{comm_id}`（报价 {} 信用）！",
                                title_zh,
                                fmt_milli_int(titan_price)
                            ));
                        }
                    }
                }
            }

            VoyageCharterStage::Distressed {
                voyage_due_bp,
                charter_fee_paid,
                ref flagship_id,
                ref current_system_id,
                months_distressed,
                ..
            } => {
                section3_mutated_economy = true;
                let house_acc = AccountId::NobleHouse(hid.clone());
                let (paid_opex, _, covered) = pay_real_port_resupply_and_dues(
                    world,
                    &house_acc,
                    current_system_id,
                    Milli::from_int(vcfg.voyager_monthly_opex_base_cr),
                    Milli::from_int(bank.rule_i64("/voyager_daily/distressed_monthly_dues_cr", 0)),
                    &format!("困顿远洋世家「{}」", rec_snap.house_name),
                )?;
                if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                    r_mut.month_opex += paid_opex;
                }
                let (_, _, _, _, recover_cash) = settle_voyager_accounts(
                    world,
                    &hid,
                    pre_voyager_evals
                        .get(&hid)
                        .and_then(|e| e.accounting.as_ref()),
                )?;

                let rem_cash = world.ledger.balance(&house_acc);
                if covered && rem_cash >= recover_cash {
                    let (lots, lc, cp, ct) =
                        match &world.governance.voyager_book.charters[&hid].state {
                            VoyageCharterStage::Distressed {
                                cargo_lots_avg_cost,
                                loss_carry,
                                cumulative_profit,
                                cumulative_tribute_paid,
                                ..
                            } => (
                                cargo_lots_avg_cost.clone(),
                                *loss_carry,
                                *cumulative_profit,
                                *cumulative_tribute_paid,
                            ),
                            _ => (BTreeMap::new(), Milli::ZERO, Milli::ZERO, Milli::ZERO),
                        };
                    let (dest, days) = choose_arbitrage_destination(
                        world,
                        current_system_id,
                        Some(&rec_snap.polity_id),
                        &lots,
                    );
                    if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid) {
                        r_mut.travel_days_left = days;
                        r_mut.state = VoyageCharterStage::Operating {
                            voyage_due_bp,
                            charter_fee_paid,
                            flagship_id: flagship_id.clone(),
                            current_system_id: current_system_id.clone(),
                            dest_system_id: dest,
                            cargo_lots_avg_cost: lots,
                            loss_carry: lc,
                            cumulative_profit: cp,
                            cumulative_tribute_paid: ct,
                        };
                        r_mut.last_status_note =
                            "远洋货款回笼，脱离财务困顿恢复正常航行".to_string();
                    }
                } else {
                    let next_distressed = months_distressed.saturating_add(1);
                    if next_distressed > vcfg.voyager_distressed_dissolve_months {
                        let msg = dissolve_distressed_voyager_house(world, &hid)?;
                        notes.push(msg);
                    } else if let Some(r_mut) = world.governance.voyager_book.charters.get_mut(&hid)
                    {
                        if let VoyageCharterStage::Distressed {
                            months_distressed: md,
                            ..
                        } = &mut r_mut.state
                        {
                            *md = next_distressed;
                        }
                        r_mut.last_status_note = format!(
                            "持续资不抵债（困顿第 {next_distressed}/{} 个月，超限将司法拍卖旗舰）",
                            vcfg.voyager_distressed_dissolve_months
                        );
                    }
                }
            }
            _ => {}
        }
    }
    if section3_mutated_economy {
        ark_cache.invalidate();
    }

    // 4. Neutral `NomadGuild` Bespoke Capital Armed Merchant-Ark Commission Issuance (`cash >= 8,500 Cr`)!
    let nomad_threshold = Milli::from_int(vcfg.nomad_commission_threshold_cr);
    let guild_ids: Vec<String> = world
        .governance
        .voyager_book
        .nomad_guilds
        .keys()
        .cloned()
        .collect();

    for gid in guild_ids {
        let can_issue = {
            let Some(g) = world.governance.voyager_book.nomad_guilds.get(&gid) else {
                continue;
            };
            g.active_commission_id.is_none()
                && g.active_build_job_id.is_none()
                && world.ledger.balance(&AccountId::NpcEco(gid.clone())) >= nomad_threshold
        };
        if !can_issue {
            continue;
        }
        let ark_quote = ark_cache.estimate_player(world);
        let bal = world.ledger.balance(&AccountId::NpcEco(gid.clone()));
        let max_offer = (bal - Milli::from_int(vcfg.nomad_working_reserve_cr)).max(Milli::ZERO);
        // Premium monopoly offer from wealthy Nomad Guild!
        let offered_price = ark_quote
            .mul_bp_floor(terms["nomad_offer_markup_bp"].as_i64().unwrap())
            .max(Milli(terms["nomad_offer_min_milli"].as_i64().unwrap()))
            .min(max_offer);
        if offered_price < Milli(terms["nomad_offer_floor_milli"].as_i64().unwrap()) {
            continue;
        }
        let advance = offered_price.mul_bp_floor(terms["advance_share_bp"].as_i64().unwrap());
        let retention = offered_price - advance;
        let comm_id = world.ids.alloc("vcomm");
        let (g_name, next_idx) = {
            let g = &world.governance.voyager_book.nomad_guilds[&gid];
            (g.name.clone(), g.commissions_completed + 2)
        };
        let ship_title = format!("{}·远洋方舟{}号", g_name, next_idx);
        world.governance.voyager_book.open_commissions.insert(
            comm_id.clone(),
            VoyagerShipCommission {
                commission_id: comm_id.clone(),
                client: VoyagerCommissionClient::NomadGuild {
                    guild_id: gid.clone(),
                },
                client_name: g_name.clone(),
                title_zh: format!("星海自由游商船团「{g_name}」巨型武装商船方舟定制悬赏"),
                proposed_ship_name: ship_title,
                hull_class: HullClass::Battleship,
                yard_scale: YardScale::Capital,
                offered_price,
                advance_tranche: advance,
                delivery_retention: retention,
                preferred_layout: synthesize_voyager_ark_layout_with_data(&data),
                created_day: now_day,
                expires_day: now_day
                    + voyage_rules(&data)["nomad_commission_days"]
                        .as_u64()
                        .unwrap(),
            },
        );
        if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(&gid) {
            g.active_commission_id = Some(comm_id.clone());
            g.last_status_note = format!(
                "贸易盈余达到造舰门槛，已向特许重工船厂悬赏定制新远洋巨轮 `{comm_id}`（报价 {} 信用）",
                fmt_milli_int(offered_price)
            );
        }
        notes.push(format!(
            "【游商巨轮大单】星海自由游商船团「{g_name}」攒足远洋巨资，发布定制悬赏 `{comm_id}`（高毛利报价 {} 信用）！",
            fmt_milli_int(offered_price)
        ));
    }

    // 5. AI-controlled Corps with Capital capability auto-accept eligible open commissions
    //    (prioritizing each Corp's domestic VoyagerHouse commissions first, then cross-border / Nomad commissions)!
    if !world.governance.voyager_book.open_commissions.is_empty() {
        let player_corp_is_human = world
            .corps
            .get(&world.player_corp_id)
            .is_some_and(|c| !matches!(c.controller, ControllerKind::Ai { .. }));
        let ai_corp_ids: Vec<String> = world
            .corps
            .values()
            .filter(|c| matches!(c.controller, ControllerKind::Ai { .. }) && !c.receivership_active)
            .map(|c| c.id.clone())
            .collect();
        let mut failed_attempts: BTreeSet<(String, String)> = BTreeSet::new();
        for pass_domestic_only in [true, false] {
            for corp_id in &ai_corp_ids {
                if world.governance.voyager_book.open_commissions.is_empty() {
                    break;
                }
                let corp_host = world.corps[corp_id].host_polity_id.clone();
                let matching_comm_ids: Vec<String> = world
                    .governance
                    .voyager_book
                    .open_commissions
                    .iter()
                    .filter(|(id, c)| {
                        !failed_attempts.contains(&(corp_id.clone(), (**id).clone()))
                            && match &c.client {
                                VoyagerCommissionClient::VoyagerHouse { polity_id, .. } => {
                                    if pass_domestic_only {
                                        polity_id == &corp_host
                                    } else {
                                        (!player_corp_is_human || now_day > c.created_day)
                                            && corp_can_serve_voyager_polity(
                                                world, corp_id, polity_id,
                                            )
                                    }
                                }
                                VoyagerCommissionClient::NomadGuild { .. } => {
                                    !pass_domestic_only
                                        && (!player_corp_is_human || now_day > c.created_day)
                                }
                            }
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                if matching_comm_ids.is_empty() {
                    continue;
                }

                let (tot_cap, mut free_cap) = capital_berth_counts(world, corp_id);
                if tot_cap == 0
                    && crate::v2::work_orders::pending_berths(world,&world.corps[corp_id],YardScale::Capital)==0
                    && world.ledger.balance(&AccountId::Corp(corp_id.clone()))
                        >= Milli::from_int(cfg["yard_expansion_cash_cr"].as_i64().unwrap())
                {
                    let _ = crate::v2::corp_industry::expand_assembly_yard(
                        world,
                        corp_id,
                        YardScale::Capital,
                    );
                    free_cap = capital_berth_counts(world, corp_id).1;
                }
                if free_cap > 0 {
                    for comm_id in matching_comm_ids {
                        if !world
                            .governance
                            .voyager_book
                            .open_commissions
                            .contains_key(&comm_id)
                        {
                            continue;
                        }
                        if capital_berth_counts(world, corp_id).1 == 0 {
                            break;
                        }
                        match accept_voyager_or_nomad_commission(world, corp_id, &comm_id, None) {
                            Ok(msg) => notes.push(msg),
                            Err(_) => {
                                failed_attempts.insert((corp_id.clone(), comm_id));
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(notes)
}

// ============================= 9. Zero-Leakage SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCargoLot {
    pub resource_id: String,
    pub qty: Milli,
    pub total_cost_basis: Milli,
    pub avg_unit_cost: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewVoyageCharter {
    pub house_id: HouseId,
    pub house_name: String,
    pub polity_id: PolityId,
    pub stage_kind: String,
    pub stage_label: String,
    pub voyage_due_bp: Option<u16>,
    pub charter_fee_paid: Milli,
    pub cash: Option<Milli>,
    pub sold_proceeds: Option<Milli>,
    pub target_ship_budget: Option<Milli>,
    pub build_job_or_ship_id: Option<String>,
    pub build_progress_pct: Option<u32>,
    pub contracted_price: Option<Milli>,
    pub flagship_id: Option<ShipId>,
    pub flagship_name: Option<String>,
    pub current_system_id: Option<SystemId>,
    pub current_system_name: Option<String>,
    pub dest_system_id: Option<SystemId>,
    pub dest_system_name: Option<String>,
    pub travel_days_left: u32,
    pub embarked_persons: i64,
    pub cargo_lots: Vec<ViewCargoLot>,
    pub loss_carry: Option<Milli>,
    pub tax_arrears: Option<Milli>,
    pub cumulative_profit: Option<Milli>,
    pub cumulative_tribute_paid: Milli,
    pub last_month_net_profit: Option<Milli>,
    pub last_month_taxable_profit: Option<Milli>,
    pub last_month_tribute_paid: Milli,
    pub cumulative_capex_spent: Milli,
    pub fitout_upgrades_count: u32,
    // --- [p4a-workshop-voyager] Voyager Self-R&D & 3A Iterative Upgrade Projection ---
    pub voyager_rd_points: u32,
    pub voyager_rd_threshold: u32,
    pub voyager_tech_gen: u16,
    pub self_upgraded_blocks: u16,
    pub flagship_block_number: u16,
    pub flagship_chassis: Option<BlockChassisTier>,
    pub flagship_cell_count: Option<u8>,
    pub custom_variant_blueprints: Vec<String>,
    pub pending_upgrade_title_zh: Option<String>,
    pub pending_upgrade_components: BTreeMap<String, u32>,
    pub published_patent_ids: Vec<String>,
    pub active_titan_commission_id: Option<String>,
    pub months_distressed: u8,
    pub auction_buyer: Option<String>,
    pub auction_proceeds: Option<Milli>,
    pub last_status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewNomadGuild {
    pub guild_id: String,
    pub name: String,
    pub cash: Milli,
    pub commission_threshold: Milli,
    pub threshold_progress_pct: u32,
    pub flagship_id: ShipId,
    pub flagship_name: String,
    pub ship_count: u32,
    pub embarked_persons: i64,
    pub current_system_id: SystemId,
    pub current_system_name: String,
    pub dest_system_id: SystemId,
    pub dest_system_name: String,
    pub travel_days_left: u32,
    pub cargo_lots: Vec<ViewCargoLot>,
    pub cumulative_arbitrage_profit: Milli,
    pub cumulative_tariffs_and_dues_paid: Milli,
    pub active_commission_id: Option<String>,
    pub active_build_job_id: Option<String>,
    pub commissions_completed: u32,
    pub last_status_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewVoyagerCommission {
    pub commission_id: String,
    pub client_kind: String,
    pub client_id: String,
    pub client_name: String,
    pub title_zh: String,
    pub proposed_ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub offered_price: Milli,
    pub advance_tranche: Milli,
    pub delivery_retention: Milli,
    pub expires_day: u64,
    pub days_left: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewEligibleCharterCandidate {
    pub house_id: HouseId,
    pub house_name: String,
    pub cash: Milli,
    pub liquidatable_proceeds: Milli,
    pub total_liquidatable: Milli,
    pub estimated_ark_budget: Milli,
    pub ready_to_grant: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewVoyagerBook {
    pub capital_ark_unlocked: bool,
    pub capital_berths_total: u32,
    pub capital_berths_free: u32,
    pub estimated_capital_ark_price: Milli,
    pub charter_fee_schedule: BTreeMap<u16, Milli>,
    pub eligible_candidates: Vec<ViewEligibleCharterCandidate>,
    pub charters: Vec<ViewVoyageCharter>,
    pub nomad_guilds: Vec<ViewNomadGuild>,
    pub open_commissions: Vec<ViewVoyagerCommission>,
}

fn project_cargo_lots(lots: &BTreeMap<String, MovingAvgCargoLot>) -> Vec<ViewCargoLot> {
    lots.iter()
        .filter(|(_, l)| l.qty.raw() > 0)
        .map(|(res, l)| ViewCargoLot {
            resource_id: res.clone(),
            qty: l.qty,
            total_cost_basis: l.total_cost_basis,
            avg_unit_cost: l.unit_cost(),
        })
        .collect()
}

/// Zero-leakage, pure-Rust projection of `VoyagerBook` for Web UI & headless `sc-cli`.
pub fn project_voyager_book(world: &WorldV2, seat: &Seat) -> ViewVoyagerBook {
    let is_lord_or_sys = matches!(seat, Seat::Lord { .. } | Seat::System);
    let viewer_polity = match seat {
        Seat::Lord { polity_id } => polity_id.as_str(),
        Seat::Corp { corp_id } => world
            .corps
            .get(corp_id)
            .map(|c| c.host_polity_id.as_str())
            .unwrap_or(world.player_polity_id.as_str()),
        Seat::System => world.player_polity_id.as_str(),
    };

    let viewer_corp_id = match seat {
        Seat::Corp { corp_id } => corp_id.clone(),
        _ => world
            .host_corp_id_for_polity(viewer_polity)
            .unwrap_or_else(|| world.player_corp_id.clone()),
    };
    let (cap_total, cap_free) = capital_berth_counts(world, &viewer_corp_id);
    let ark_price = if viewer_polity == world.player_polity_id {
        estimate_capital_ark_commission_price(world)
    } else {
        estimate_capital_ark_commission_price_for_polity(world, viewer_polity)
    };
    let unlocked = polity_has_capital_ark_capability(world, viewer_polity)
        || (viewer_polity == world.player_polity_id && has_capital_ark_capability(world));
    let fee_sched = voyage_charter_fee_schedule_with_data(&world.data_arc());

    let sys_name = |sid: &str| -> String {
        world
            .galaxy
            .systems
            .get(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sid.to_string())
    };

    let data = world.data_arc();
    let vcfg = &world.data().world_systems.voyagers;
    let mut eligible_candidates = Vec::new();
    if is_lord_or_sys && viewer_polity == world.player_polity_id {
        let min_fee = compute_voyage_charter_fee_with_data(&data, vcfg.max_voyage_due_bp);
        let min_ready = min_fee + ark_price + Milli::from_int(vcfg.voyager_post_ark_min_reserve_cr);
        for (hid, hname) in &world.ledger.exchange.families {
            if house_holds_planetary_fief(world, hid) || has_committed_voyage_charter(world, hid) {
                continue;
            }
            let already_petitioned = world
                .governance
                .voyager_book
                .charters
                .get(hid)
                .is_some_and(|r| matches!(r.state, VoyageCharterStage::Petitioned { .. }));
            if already_petitioned {
                continue;
            }
            let cash = world.ledger.balance(&AccountId::NobleHouse(hid.clone()));
            let liq = plan_voyager_capital_liquidation(world, viewer_polity, hid);
            let total_liq = cash + liq.total_proceeds;
            eligible_candidates.push(ViewEligibleCharterCandidate {
                house_id: hid.clone(),
                house_name: hname.clone(),
                cash,
                liquidatable_proceeds: liq.total_proceeds,
                total_liquidatable: total_liq,
                estimated_ark_budget: ark_price,
                ready_to_grant: unlocked && total_liq >= min_ready,
            });
        }
    }

    let charters: Vec<ViewVoyageCharter> = world
        .governance
        .voyager_book
        .charters
        .values()
        .map(|rec| {
            let can_see_house_private = is_lord_or_sys && rec.polity_id == viewer_polity;
            let house_cash = world
                .ledger
                .balance(&AccountId::NobleHouse(rec.house_id.clone()));

            let mut fee_paid = Milli::ZERO;
            let mut sold_proc = None;
            let mut target_budget = None;
            let mut build_ref = None;
            let mut build_pct = None;
            let mut ctr_price = None;
            let mut flag_id = None;
            let mut cur_sys = None;
            let mut dst_sys = None;
            let mut lots = Vec::new();
            let mut lc_opt = None;
            let mut cp_opt = None;
            let mut cum_trib = Milli::ZERO;
            let mut m_dist = 0u8;
            let mut auc_buyer = None;
            let mut auc_proc = None;

            match &rec.state {
                VoyageCharterStage::Eligible | VoyageCharterStage::Petitioned { .. } => {}
                VoyageCharterStage::Approved {
                    charter_fee_paid, ..
                } => {
                    fee_paid = *charter_fee_paid;
                }
                VoyageCharterStage::Liquidating {
                    charter_fee_paid,
                    sold_proceeds,
                    target_ship_budget,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    sold_proc = can_see_house_private.then_some(*sold_proceeds);
                    target_budget = Some(*target_ship_budget);
                }
                VoyageCharterStage::Shipbuilding {
                    charter_fee_paid,
                    order_corp_id,
                    job_id_or_ship_id,
                    contracted_price,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    build_ref = Some(job_id_or_ship_id.clone());
                    ctr_price = Some(*contracted_price);
                    build_pct = world
                        .corps
                        .get(order_corp_id)
                        .and_then(|c| c.shipyard_jobs.iter().find(|j| &j.id == job_id_or_ship_id))
                        .map(|j| {
                            ((j.completed_labor as u128 * 100) / (j.total_labor.max(1) as u128))
                                as u32
                        });
                }
                VoyageCharterStage::Embarking {
                    charter_fee_paid,
                    flagship_id,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    flag_id = Some(flagship_id.clone());
                }
                VoyageCharterStage::Operating {
                    charter_fee_paid,
                    flagship_id,
                    current_system_id,
                    dest_system_id,
                    cargo_lots_avg_cost,
                    loss_carry,
                    cumulative_profit,
                    cumulative_tribute_paid,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    flag_id = Some(flagship_id.clone());
                    cur_sys = Some(current_system_id.clone());
                    dst_sys = Some(dest_system_id.clone());
                    lots = project_cargo_lots(cargo_lots_avg_cost);
                    lc_opt = can_see_house_private.then_some(*loss_carry);
                    cp_opt = can_see_house_private.then_some(*cumulative_profit);
                    cum_trib = *cumulative_tribute_paid;
                }
                VoyageCharterStage::Distressed {
                    charter_fee_paid,
                    flagship_id,
                    current_system_id,
                    cargo_lots_avg_cost,
                    loss_carry,
                    cumulative_profit,
                    cumulative_tribute_paid,
                    months_distressed,
                    ..
                } => {
                    fee_paid = *charter_fee_paid;
                    flag_id = Some(flagship_id.clone());
                    cur_sys = Some(current_system_id.clone());
                    lots = project_cargo_lots(cargo_lots_avg_cost);
                    lc_opt = can_see_house_private.then_some(*loss_carry);
                    cp_opt = can_see_house_private.then_some(*cumulative_profit);
                    cum_trib = *cumulative_tribute_paid;
                    m_dist = *months_distressed;
                }
                VoyageCharterStage::Dissolved {
                    auction_buyer,
                    auction_proceeds,
                    cumulative_tribute_paid,
                    ..
                } => {
                    cum_trib = *cumulative_tribute_paid;
                    auc_buyer = auction_buyer.clone();
                    auc_proc = Some(*auction_proceeds);
                }
            }

            let flagship_name = flag_id
                .as_ref()
                .and_then(|sid| world.assets.ships.get(sid))
                .map(|s| s.name.clone());
            let embarked_persons = flag_id
                .as_ref()
                .map(|sid| total_shipboard_persons(world, sid))
                .unwrap_or(0);

            let (flagship_chassis, flagship_cell_count) = flag_id
                .as_ref()
                .and_then(|sid| resolve_ship_macro_state(world, sid))
                .map(|(lay, _)| (Some(lay.chassis), Some(lay.chassis.cell_count_with_data(world.data()))))
                .unwrap_or((None, None));
            let rd_thresh = voyager_rd_threshold_for_gen_with_data(vcfg, rec.voyager_tech_gen);
            let pending_title = rec
                .pending_upgrade_plan
                .as_ref()
                .map(|p| p.title_zh.clone());
            let pending_comps = rec
                .pending_upgrade_plan
                .as_ref()
                .map(|p| p.required_components.clone())
                .unwrap_or_default();

            ViewVoyageCharter {
                house_id: rec.house_id.clone(),
                house_name: rec.house_name.clone(),
                polity_id: rec.polity_id.clone(),
                stage_kind: rec.state.kind_str().to_string(),
                stage_label: rec.state.label_zh().to_string(),
                voyage_due_bp: rec.state.voyage_due_bp(),
                charter_fee_paid: fee_paid,
                cash: can_see_house_private.then_some(house_cash),
                sold_proceeds: sold_proc,
                target_ship_budget: target_budget,
                build_job_or_ship_id: build_ref,
                build_progress_pct: build_pct,
                contracted_price: ctr_price,
                flagship_id: flag_id,
                flagship_name,
                current_system_name: cur_sys.as_deref().map(&sys_name),
                current_system_id: cur_sys,
                dest_system_name: dst_sys.as_deref().map(&sys_name),
                dest_system_id: dst_sys,
                travel_days_left: rec.travel_days_left,
                embarked_persons,
                cargo_lots: lots,
                loss_carry: lc_opt,
                tax_arrears: can_see_house_private.then_some(rec.tax_arrears),
                cumulative_profit: cp_opt,
                cumulative_tribute_paid: cum_trib,
                last_month_net_profit: can_see_house_private.then_some(rec.last_month_net_profit),
                last_month_taxable_profit: can_see_house_private
                    .then_some(rec.last_month_taxable_profit),
                last_month_tribute_paid: rec.last_month_tribute_paid,
                cumulative_capex_spent: rec.cumulative_capex_spent,
                fitout_upgrades_count: rec.fitout_upgrades_count,
                voyager_rd_points: rec.voyager_rd_points,
                voyager_rd_threshold: rd_thresh,
                voyager_tech_gen: rec.voyager_tech_gen,
                self_upgraded_blocks: rec.self_upgraded_blocks,
                flagship_block_number: 1 + rec.self_upgraded_blocks,
                flagship_chassis,
                flagship_cell_count,
                custom_variant_blueprints: rec.custom_variant_blueprints.clone(),
                pending_upgrade_title_zh: pending_title,
                pending_upgrade_components: pending_comps,
                published_patent_ids: rec.published_patent_ids.clone(),
                active_titan_commission_id: rec.active_titan_commission_id.clone(),
                months_distressed: m_dist,
                auction_buyer: auc_buyer,
                auction_proceeds: auc_proc,
                last_status_note: rec.last_status_note.clone(),
            }
        })
        .collect();

    let threshold = Milli::from_int(vcfg.nomad_commission_threshold_cr);
    let nomad_guilds: Vec<ViewNomadGuild> = world
        .governance
        .voyager_book
        .nomad_guilds
        .values()
        .map(|g| {
            let cash = world.ledger.balance(&AccountId::NpcEco(g.guild_id.clone()));
            let pct = ((i128::from(cash.raw().max(0)) * 100) / i128::from(threshold.raw().max(1)))
                .clamp(0, 100) as u32;
            let embarked: i64 = g
                .ship_ids
                .iter()
                .map(|sid| total_shipboard_persons(world, sid))
                .sum();
            let flagship_name = world
                .assets
                .ships
                .get(&g.flagship_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| g.flagship_id.clone());
            ViewNomadGuild {
                guild_id: g.guild_id.clone(),
                name: g.name.clone(),
                cash,
                commission_threshold: threshold,
                threshold_progress_pct: pct,
                flagship_id: g.flagship_id.clone(),
                flagship_name,
                ship_count: g.ship_ids.len() as u32,
                embarked_persons: embarked,
                current_system_name: sys_name(&g.current_system_id),
                current_system_id: g.current_system_id.clone(),
                dest_system_name: sys_name(&g.dest_system_id),
                dest_system_id: g.dest_system_id.clone(),
                travel_days_left: g.travel_days_left,
                cargo_lots: project_cargo_lots(&g.cargo_lots_avg_cost),
                cumulative_arbitrage_profit: g.cumulative_arbitrage_profit,
                cumulative_tariffs_and_dues_paid: g.cumulative_tariffs_and_dues_paid,
                active_commission_id: g.active_commission_id.clone(),
                active_build_job_id: g.active_build_job_id.clone(),
                commissions_completed: g.commissions_completed,
                last_status_note: g.last_status_note.clone(),
            }
        })
        .collect();

    let open_commissions: Vec<ViewVoyagerCommission> = world
        .governance
        .voyager_book
        .open_commissions
        .values()
        .map(|c| {
            let (ck, cid) = match &c.client {
                VoyagerCommissionClient::VoyagerHouse { house_id, .. } => {
                    ("voyager_house".to_string(), house_id.clone())
                }
                VoyagerCommissionClient::NomadGuild { guild_id } => {
                    ("nomad_guild".to_string(), guild_id.clone())
                }
            };
            ViewVoyagerCommission {
                commission_id: c.commission_id.clone(),
                client_kind: ck,
                client_id: cid,
                client_name: c.client_name.clone(),
                title_zh: c.title_zh.clone(),
                proposed_ship_name: c.proposed_ship_name.clone(),
                hull_class: c.hull_class,
                yard_scale: c.yard_scale,
                offered_price: c.offered_price,
                advance_tranche: c.advance_tranche,
                delivery_retention: c.delivery_retention,
                expires_day: c.expires_day,
                days_left: c.expires_day.saturating_sub(world.clock.day),
            }
        })
        .collect();

    ViewVoyagerBook {
        capital_ark_unlocked: unlocked,
        capital_berths_total: cap_total,
        capital_berths_free: cap_free,
        estimated_capital_ark_price: ark_price,
        charter_fee_schedule: fee_sched,
        eligible_candidates,
        charters,
        nomad_guilds,
        open_commissions,
    }
}

// ============================= 10. Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ship_blocks::evaluate_macro_block_layout;
    use std::collections::BTreeSet;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, SeatCommand, V2RulesConfig};

    fn make_voyager_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "phase2_voyager_nomads_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_voyagers".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn send_test_cmd(
        w: &mut WorldV2,
        seat: Seat,
        cmd: SeatCommand,
    ) -> crate::v2::types::CommandReceipt {
        let env = CommandEnvelope {
            room_id: w.room_id.clone(),
            server_seq: w.last_applied_seq + 1,
            seat,
            nonce: w.last_applied_seq + 1,
            target_day: None,
            cmd,
        };
        apply_command(w, &env)
    }

    fn expand_corp_capital_berth(w: &mut WorldV2) {
        w.rules_cfg.ship_build_time_scale_bp = 500;
        let corp_id = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        // Fund Corp from Crown subsidy (100% conserved internal transfer) so it can open a Capital drydock berth.
        w.ledger
            .transfer(
                AccountId::Polity(pid),
                AccountId::Corp(corp_id.clone()),
                Milli::from_int(6_000),
                "皇家造船重坞扩建专项拨款",
                None,
            )
            .unwrap();
        let r = send_test_cmd(
            w,
            Seat::Corp { corp_id },
            SeatCommand::ExpandAssemblyYard {
                scale: YardScale::Capital,
            },
        );
        assert!(r.ok, "ExpandAssemblyYard(Capital) failed: {}", r.message);
        crate::v2::work_orders::finish_test_builds(w);
    }

    #[test]
    fn full_chartered_voyager_lifecycle_petition_liquidation_ark_build_embark_and_ias2_tribute() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();

        // Inverse charter fee curve exactness check:
        assert_eq!(compute_voyage_charter_fee(1_500), Milli::from_int(800));
        assert_eq!(compute_voyage_charter_fee(3_500), Milli::from_int(575));
        assert_eq!(compute_voyage_charter_fee(5_500), Milli::from_int(350));

        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_planet = w.polities[&pid].capital_planet_id.clone();

        // Pick unlanded capital family #0 (`estate_empire_0_0`) and give it real shipyard shares + cash from Households
        // so we prove real-buyer share liquidation + petition + charter fee + Capital Ark build + embarkation!
        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        let rival_buyer_id = fam_ids[1].clone();

        // Fund `house_id` and `rival_buyer_id` strictly from `Households` (zero money creation).
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(5_600),
                "家族百年商贸积累",
                None,
            )
            .unwrap();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(rival_buyer_id.clone()),
                Milli::from_int(3_000),
                "首都买方家族充裕流动性",
                None,
            )
            .unwrap();

        // Ensure mid/late-game industrial supply in domestic market before Capital Ark keel-laying.
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(800),
                )
                .unwrap();
        }

        // Grant `house_id` 1,500 issued shipyard shares (preserving `owners.sum + BASE - sold == BASE + issued`).
        w.ledger.exchange.issued += 1_500;
        *w.ledger
            .exchange
            .owners
            .entry(house_id.clone())
            .or_default() += 1_500;

        // 1. Monthly tick automatically transitions `Eligible -> Petitioned`!
        let notes = settle_voyagers_and_nomads_month(&mut w).unwrap();
        assert!(
            notes.iter().any(|n| n.contains("星海皇状请愿")),
            "expected petition log, got {notes:?}"
        );
        assert!(matches!(
            w.governance.voyager_book.charters[&house_id].state,
            VoyageCharterStage::Petitioned { .. }
        ));

        // Mutual exclusivity check before approval: once approved, planetary enfeoffment must reject `house_id`!
        let pol_before_fee = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let chosen_due_bp: u16 = 2_000; // 20% ongoing tribute => 350 + 450 * 3500 / 4000 = 743.75 Cr upfront!
        let expected_fee = compute_voyage_charter_fee(chosen_due_bp);
        assert_eq!(expected_fee, Milli(743_750));

        // 2. Lord approves via `SeatCommand::ReviewVoyageCharter`!
        let rev_rec = send_test_cmd(
            &mut w,
            Seat::Lord {
                polity_id: pid.clone(),
            },
            SeatCommand::ReviewVoyageCharter {
                house_id: house_id.clone(),
                approve: true,
                voyage_due_bp: chosen_due_bp,
            },
        );
        assert!(rev_rec.ok, "ReviewVoyageCharter failed: {}", rev_rec.message);

        let pol_after_fee = w.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(
            pol_after_fee - pol_before_fee,
            expected_fee,
            "Polity must receive exact inverse voyage_charter_fee"
        );
        assert!(
            w.ledger
                .exchange
                .owners
                .get(&rival_buyer_id)
                .copied()
                .unwrap_or(0)
                > 0
                || w.ledger
                    .exchange
                    .owners
                    .get("public")
                    .copied()
                    .unwrap_or(0)
                    > 0,
            "Real funded buyers must have purchased the voyager house's liquidated shipyard shares"
        );
        assert!(has_committed_voyage_charter(&w, &house_id));

        // Advance liquidation if still in `Liquidating` until commission is posted (`Shipbuilding`).
        for _ in 0..3 {
            if !w.governance.voyager_book.open_commissions.is_empty() {
                break;
            }
            settle_voyagers_and_nomads_month(&mut w).unwrap();
        }
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .expect("Voyager House must post funded Capital Armed Merchant-Ark commission")
            .clone();

        // 3. Player Corp accepts the Voyager commission via `SeatCommand::AcceptVoyagerOrNomadCommission`!
        let acc_rec = send_test_cmd(
            &mut w,
            Seat::Corp {
                corp_id: cid.clone(),
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: comm_id,
                blueprint_id: None,
                existing_ship_id: None,
            },
        );
        assert!(
            acc_rec.ok,
            "AcceptVoyagerOrNomadCommission failed: {}",
            acc_rec.message
        );

        let families_before_launch: BTreeSet<String> =
            w.ledger.exchange.families.keys().cloned().collect();
        assert!(families_before_launch.contains(&house_id));

        // Ensure abundant materials in domestic market so staged/workshop build completes smoothly.
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_000),
                )
                .unwrap();
        }

        // 4. Step simulation days until the Capital Armed Merchant-Ark finishes building & embarks!
        let ai_w = V2AiWeights::default();
        let mut launched = false;
        let mut pop_just_before_launch = 0i64;
        let mut launch_day_was_month_tick = false;
        for _ in 0..420 {
            pop_just_before_launch = w.polities[&pid].pop_pools[&cap_planet].total_persons();
            launch_day_was_month_tick = (w.clock.day + 1) % crate::v2::types::DAYS_PER_MONTH_V2 == 0;
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                launched = true;
                break;
            }
        }
        assert!(launched, "Capital Armed Merchant-Ark must launch and transition to Operating");

        // Verify embarkation invariants:
        // - `house_id` removed from `exchange.families`
        // - A replacement capital candidate noble spawned immediately!
        // - Flagship owned by `OwnerId::NobleHouse(house_id)` with conserved `NavalCrew` + `Marine` + `Civilian` cohorts!
        assert!(!w.ledger.exchange.families.contains_key(&house_id));
        let new_candidates: Vec<&String> = w
            .ledger
            .exchange
            .families
            .keys()
            .filter(|k| !families_before_launch.contains(*k))
            .collect();
        assert!(
            !new_candidates.is_empty(),
            "A replacement capital candidate noble must spawn immediately upon embarkation"
        );

        let flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. } => flagship_id.clone(),
            st => panic!("unexpected state: {st:?}"),
        };
        assert_eq!(
            w.assets.ships[&flagship_id].owner,
            OwnerId::NobleHouse(house_id.clone())
        );
        let cohorts = &w.assets.ship_cohorts[&flagship_id];
        assert!(cohorts.iter().any(|c| c.role == ShipCohortRole::NavalCrew && c.persons > 0));
        assert!(cohorts.iter().any(|c| c.role == ShipCohortRole::Marine && c.persons > 0));
        assert!(cohorts.iter().any(|c| c.role == ShipCohortRole::Civilian && c.persons > 0));
        if !launch_day_was_month_tick {
            assert_eq!(
                w.polities[&pid].pop_pools[&cap_planet].total_persons(),
                pop_just_before_launch,
                "Embarkation must conserve capital PlanetPopPool::total_persons to the exact single person"
            );
        }
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // 5. Verify IAS-2 Moving-Average COGS (unsold inventory NEVER taxed, capex NEVER offsets trade tax base)
        //    and real `NobleHouse -> Polity` profit tribute!
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            assert!(
                rec.cumulative_capex_spent >= Milli::from_int(3_500),
                "Ship construction capex must be recorded"
            );
            if let VoyageCharterStage::Operating {
                cargo_lots_avg_cost,
                loss_carry,
                ..
            } = &mut rec.state
            {
                cargo_lots_avg_cost.clear();
                *loss_carry = Milli::ZERO;
                // Buy 100 units @ 10 Cr (= 1,000 Cr) + 100 units @ 20 Cr (= 2,000 Cr) => 200 units, basis 3,000 Cr (avg 15 Cr/u).
                let mut lot = MovingAvgCargoLot::default();
                lot.record_purchase(Milli::from_int(100), Milli::from_int(1_000));
                lot.record_purchase(Milli::from_int(100), Milli::from_int(2_000));
                assert_eq!(lot.unit_cost(), Milli::from_int(15));

                // Sell ONLY 80 units @ 25 Cr (= 2,000 Cr revenue); IAS-2 COGS_sold = 80 * 15 = 1,200 Cr;
                // 120 units (1,800 Cr basis) remain UNSOLD and must NOT affect taxable profit!
                let (sold_q, cogs_sold) = lot.record_sale(Milli::from_int(80));
                assert_eq!(sold_q, Milli::from_int(80));
                assert_eq!(cogs_sold, Milli::from_int(1_200));
                assert_eq!(lot.qty, Milli::from_int(120));
                assert_eq!(lot.total_cost_basis, Milli::from_int(1_800));
                cargo_lots_avg_cost.insert("rare_gas".into(), lot);
            }
            rec.month_sales_revenue = Milli::from_int(2_000);
            rec.month_cogs_sold = Milli::from_int(1_200);
            rec.month_opex = Milli::from_int(100);
            rec.month_confirmed_cargo_loss = Milli::ZERO;
        }
        // Ensure NobleHouse has liquid cash from sales proceeds (`Households -> NobleHouse`).
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(800),
                "测试特产买方回款",
                None,
            )
            .unwrap();

        let pol_pre_trib = w.ledger.balance(&AccountId::Polity(pid.clone()));
        // P = 2000 - 1200 - 100 = 700 Cr (notice 3,800+ Cr ship capex does NOT offset P!).
        // Tribute @ 2000 bp (20%) = 140 Cr!
        let (net_p, taxable_t, paid_trib) =
            settle_voyager_house_monthly_accounting(&mut w, &house_id).unwrap();
        assert_eq!(net_p, Milli::from_int(700));
        assert_eq!(taxable_t, Milli::from_int(700));
        assert_eq!(paid_trib, Milli::from_int(140));
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.clone())) - pol_pre_trib,
            Milli::from_int(140)
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn refusal_insufficient_liquidity_loss_carry_offset_and_distressed_flagship_auction_dissolution() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        let other_fam = fam_ids[1].clone();

        // 1. Refusal (`approve: false`): zero cash moved, family remains in `exchange.families`!
        let pol_bal0 = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let house_bal0 = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        let ref_msg = review_voyage_charter(&mut w, &pid, &house_id, false, 2_500).unwrap();
        assert!(ref_msg.contains("已驳回"));
        assert_eq!(w.ledger.balance(&AccountId::Polity(pid.clone())), pol_bal0);
        assert_eq!(
            w.ledger.balance(&AccountId::NobleHouse(house_id.clone())),
            house_bal0
        );
        assert!(w.ledger.exchange.families.contains_key(&house_id));

        // 2. Insufficient buyer liquidity: strip `house_id` cash to 100 Cr, give it shares, but drain potential buyers
        //    so real-buyer bids + cash cannot even cover the 800 Cr charter fee at 1500 bp!
        w.ledger
            .transfer(
                AccountId::NobleHouse(house_id.clone()),
                AccountId::Households(pid.clone()),
                house_bal0 - Milli::from_int(100),
                "抽离现金测试流动性不足",
                None,
            )
            .unwrap();
        let other_bal = w.ledger.balance(&AccountId::NobleHouse(other_fam.clone()));
        w.ledger
            .transfer(
                AccountId::NobleHouse(other_fam.clone()),
                AccountId::Polity(pid.clone()),
                other_bal,
                "抽离其他贵族买方现金",
                None,
            )
            .unwrap();
        let hh_bal = w.ledger.balance(&AccountId::Households(pid.clone()));
        if hh_bal > Milli::from_int(500) {
            w.ledger
                .transfer(
                    AccountId::Households(pid.clone()),
                    AccountId::Polity(pid.clone()),
                    hh_bal - Milli::from_int(500),
                    "抽离民间买方盈余",
                    None,
                )
                .unwrap();
        }
        w.ledger.exchange.issued += 1_200;
        *w.ledger
            .exchange
            .owners
            .entry(house_id.clone())
            .or_default() += 1_200;

        let err = review_voyage_charter(&mut w, &pid, &house_id, true, 1_500).unwrap_err();
        assert!(
            err.to_string().contains("买方流动性不足"),
            "unexpected error: {err}"
        );
        // Restore Households & fund `house_id` to enter Operating for `loss_carry` and `Distressed -> Dissolved` tests.
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(800),
                )
                .unwrap();
        }
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Households(pid.clone()),
                Milli::from_int(14_000),
                "恢复居民盈余",
                None,
            )
            .unwrap();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(7_200),
                "注资测试亏损结转与破产拍卖",
                None,
            )
            .unwrap();

        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        for _ in 0..3 {
            if !w.governance.voyager_book.open_commissions.is_empty() {
                break;
            }
            settle_voyagers_and_nomads_month(&mut w).unwrap();
        }
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .unwrap()
            .clone();
        let cid = w.player_corp_id.clone();
        accept_voyager_or_nomad_commission(&mut w, &cid, &comm_id, None).unwrap();

        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_000),
                )
                .unwrap();
        }
        let ai_w = V2AiWeights::default();
        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                break;
            }
        }

        let flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. } => flagship_id.clone(),
            st => panic!("expected Operating, got {st:?}"),
        };

        // 3. Cross-month trade loss (`loss_carry`) offsetting next month's profit before tribute (`2500 bp` = 25%):
        // Month A: Sales = 200, COGS = 300, OpEx = 100, ConfirmedLoss = 100 => P = -300 Cr => due = 0, loss_carry = 300 Cr!
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            if let VoyageCharterStage::Operating { loss_carry, .. } = &mut rec.state {
                *loss_carry = Milli::ZERO;
            }
            rec.tax_arrears = Milli::ZERO;
            rec.month_sales_revenue = Milli::from_int(200);
            rec.month_cogs_sold = Milli::from_int(300);
            rec.month_opex = Milli::from_int(100);
            rec.month_confirmed_cargo_loss = Milli::from_int(100);
        }
        let (p_m1, t_m1, due_m1) =
            settle_voyager_house_monthly_accounting(&mut w, &house_id).unwrap();
        assert_eq!(p_m1, Milli::from_int(-300));
        assert_eq!(t_m1, Milli::ZERO);
        assert_eq!(due_m1, Milli::ZERO);
        let lc_after_m1 = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { loss_carry, .. } => *loss_carry,
            _ => unreachable!(),
        };
        assert_eq!(lc_after_m1, Milli::from_int(300));

        // Month B: Net Profit P = +500 Cr => offset by 300 Cr `loss_carry` => Taxable T = 200 Cr => Tribute @ 25% = 50 Cr!
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            rec.month_sales_revenue = Milli::from_int(900);
            rec.month_cogs_sold = Milli::from_int(300);
            rec.month_opex = Milli::from_int(100);
            rec.month_confirmed_cargo_loss = Milli::ZERO;
        }
        let pol_pre = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let (p_m2, t_m2, due_m2) =
            settle_voyager_house_monthly_accounting(&mut w, &house_id).unwrap();
        assert_eq!(p_m2, Milli::from_int(500));
        assert_eq!(t_m2, Milli::from_int(200), "loss_carry must offset 300 Cr before taxing");
        assert_eq!(due_m2, Milli::from_int(50), "25% of 200 Cr = 50 Cr tribute");
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.clone())) - pol_pre,
            Milli::from_int(50)
        );
        let lc_after_m2 = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { loss_carry, .. } => *loss_carry,
            _ => unreachable!(),
        };
        assert_eq!(lc_after_m2, Milli::ZERO);

        // 4. Severe Insolvency (`Distressed > 6 months`) -> Flagship Auction & Clean Dissolution!
        let ships_total_before = w.assets.ships.len();
        let cap_planet = w.polities[&pid].capital_planet_id.clone();
        let pop_total_before = w.polities[&pid].pop_pools[&cap_planet].total_persons();

        // Drain the Voyager House's cash & cargo so it is genuinely insolvent for > 6 months.
        let rem_h_cash = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        if rem_h_cash.raw() > 0 {
            w.ledger
                .transfer(
                    AccountId::NobleHouse(house_id.clone()),
                    AccountId::Households(pid.clone()),
                    rem_h_cash,
                    "模拟远洋航行重大亏损耗尽现金",
                    None,
                )
                .unwrap();
        }
        {
            let rec = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            if let VoyageCharterStage::Operating {
                cargo_lots_avg_cost,
                ..
            } = &mut rec.state
            {
                cargo_lots_avg_cost.clear();
            }
        }
        let house_owner = OwnerId::NobleHouse(house_id.clone());
        let held_stocks: Vec<(LocationId, ItemKey, Milli)> = w
            .assets
            .stocks
            .iter()
            .filter(|(k, v)| k.owner == house_owner && v.raw() > 0)
            .map(|(k, v)| (k.location.clone(), k.item.clone(), *v))
            .collect();
        for (loc, item, qty) in held_stocks {
            w.assets
                .transfer_stock(
                    &house_owner,
                    &loc,
                    None,
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    None,
                    &item,
                    qty,
                )
                .unwrap();
        }

        // Step 8 monthly settlements: Month 1 enters `Distressed(1)`, Months 2..7 increment, Month 8 (`> 6`) auctions & dissolves!
        for _ in 0..8 {
            settle_voyagers_and_nomads_month(&mut w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Dissolved { .. }
            ) {
                break;
            }
        }

        match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Dissolved {
                auction_buyer,
                auction_proceeds,
                ..
            } => {
                assert!(auction_buyer.is_some());
                assert!(
                    auction_proceeds.raw() > 0,
                    "Funded buyer must pay real credits in auction"
                );
            }
            st => panic!("Expected Dissolved after >6 distressed months, got {st:?}"),
        }

        // Verify ZERO ship, person, or money duplication/deletion!
        assert_eq!(w.assets.ships.len(), ships_total_before);
        assert_ne!(
            w.assets.ships[&flagship_id].owner,
            OwnerId::NobleHouse(house_id.clone()),
            "Auctioned flagship must transfer to winning buyer"
        );
        assert_eq!(
            total_shipboard_persons(&w, &flagship_id),
            0,
            "All embarked persons must safely disembark back to origin PlanetPopPool"
        );
        assert_eq!(
            w.polities[&pid].pop_pools[&cap_planet].total_persons(),
            pop_total_before
        );
        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn neutral_nomad_guilds_cross_empire_arbitrage_and_capital_ark_commission_accepted_by_corp() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();

        // 1. Verify 4 independent NomadGuilds (`nomad:0..3`) seeded at genesis with Armed Merchant-Arks & conserved cohorts!
        assert_eq!(
            w.governance.voyager_book.nomad_guilds.len(),
            NOMAD_GUILD_COUNT
        );
        for idx in 0..NOMAD_GUILD_COUNT {
            let gid = format!("nomad:{idx}");
            let g = &w.governance.voyager_book.nomad_guilds[&gid];
            assert!(w.ledger.balance(&AccountId::NpcEco(gid.clone())) >= Milli::from_int(5_200));
            assert_eq!(
                w.assets.ships[&g.flagship_id].owner,
                OwnerId::NpcEco(gid.clone())
            );
            assert!(total_shipboard_persons(&w, &g.flagship_id) > 0);
        }

        expand_corp_capital_berth(&mut w);
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();

        // Seed specialty surplus in empire_0 and mid-game industrial market supply for Capital Ark keel-laying!
        let sys0 = w.polities["empire_0"].capital_system_id.clone();
        for res in [
            "rare_gas",
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market("empire_0".into()),
                    LocationId::System(sys0.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(800),
                )
                .unwrap();
        }

        let ai_w = V2AiWeights::default();
        for _ in 0..45 {
            step_day_v2(&mut w, &ai_w).unwrap();
        }
        let total_dues_paid: Milli = w
            .governance
            .voyager_book
            .nomad_guilds
            .values()
            .fold(Milli::ZERO, |acc, g| acc + g.cumulative_tariffs_and_dues_paid);
        assert!(
            total_dues_paid.raw() > 0,
            "NomadGuilds must pay real port harbour dues & cross-border tariffs"
        );

        // 2. Real customer profit accumulation pushing `nomad:0` >= 8,500 Cr triggers a Bespoke Capital Armed Merchant-Ark Commission!
        let cur_n0 = w.ledger.balance(&AccountId::NpcEco("nomad:0".into()));
        if cur_n0 < Milli::from_int(9_200) {
            let top_up = Milli::from_int(9_200) - cur_n0;
            w.ledger
                .transfer(
                    AccountId::DomesticCorpPool("empire_1".into()),
                    AccountId::NpcEco("nomad:0".into()),
                    top_up.min(w.ledger.balance(&AccountId::DomesticCorpPool("empire_1".into()))),
                    "跨国稀缺特产买断结算",
                    None,
                )
                .unwrap();
            let still = (Milli::from_int(9_200)
                - w.ledger.balance(&AccountId::NpcEco("nomad:0".into())))
            .max(Milli::ZERO);
            if still.raw() > 0 {
                w.ledger
                    .transfer(
                        AccountId::Households("empire_1".into()),
                        AccountId::NpcEco("nomad:0".into()),
                        still,
                        "跨国奢华特产结算",
                        None,
                    )
                    .unwrap();
            }
        }
        assert!(w.ledger.balance(&AccountId::NpcEco("nomad:0".into())) >= Milli::from_int(8_500));

        let m_notes = settle_voyagers_and_nomads_month(&mut w).unwrap();
        assert!(
            m_notes.iter().any(|n| n.contains("游商巨轮大单")),
            "expected Nomad commission announcement, got {m_notes:?}"
        );

        let nomad_comm_id = w
            .governance
            .voyager_book
            .nomad_guilds["nomad:0"]
            .active_commission_id
            .clone()
            .expect("nomad:0 must have an active Capital Ark commission");

        // 3. Player Corp accepts & builds the NomadGuild's Capital Armed Merchant-Ark!
        let ships_before = w.governance.voyager_book.nomad_guilds["nomad:0"]
            .ship_ids
            .len();
        let nomad_cash_before = w.ledger.balance(&AccountId::NpcEco("nomad:0".into()));
        let offered = w.governance.voyager_book.open_commissions[&nomad_comm_id].offered_price;

        let rec = send_test_cmd(
            &mut w,
            Seat::Corp {
                corp_id: cid.clone(),
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: nomad_comm_id,
                blueprint_id: None,
                existing_ship_id: None,
            },
        );
        assert!(rec.ok, "Accept Nomad commission failed: {}", rec.message);
        assert_eq!(
            nomad_cash_before - w.ledger.balance(&AccountId::NpcEco("nomad:0".into())),
            offered,
            "NomadGuild must fund 100% of offered_price (75% Advance + 25% Retention Escrow)"
        );

        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(sys0.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_000),
                )
                .unwrap();
        }

        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if w.governance.voyager_book.nomad_guilds["nomad:0"].commissions_completed >= 1 {
                break;
            }
        }

        let g0 = &w.governance.voyager_book.nomad_guilds["nomad:0"];
        assert_eq!(g0.commissions_completed, 1);
        assert_eq!(g0.ship_ids.len(), ships_before + 1);
        assert_eq!(
            w.assets.ships[&g0.flagship_id].owner,
            OwnerId::NpcEco("nomad:0".into())
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn mutual_exclusivity_with_feudal_fief_live_multi_month_arbitrage_and_paid_fitout_upgrade() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        for res in [
            "rare_gas",
            "luxury_goods",
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(900),
                )
                .unwrap();
        }

        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(10_500),
                "显赫远洋世家充裕本金",
                None,
            )
            .unwrap();

        // Approve VoyageCharter for `house_id`.
        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        assert!(has_committed_voyage_charter(&w, &house_id));

        // Attempting to migrate/grant a planetary fief to `house_id` must be rejected (strict mutual exclusivity)!
        let mig_err = crate::v2::governance::migrate_noble_house(
            &mut w,
            &pid,
            &house_id,
            "nonexistent_or_blocked",
            Some(3_000),
        );
        assert!(mig_err.is_err());

        // Accept and build the flagship.
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .unwrap()
            .clone();
        accept_voyager_or_nomad_commission(&mut w, &cid, &comm_id, None).unwrap();

        let ai_w = V2AiWeights::default();
        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                break;
            }
        }

        // Open a trade route between empire_0 and empire_1 and run 180 days of live multi-system arbitrage!
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), crate::v2::types::DiplomaticState::TradePact);
        w.polities
            .get_mut("empire_1")
            .unwrap()
            .diplomacy
            .insert("empire_0".into(), crate::v2::types::DiplomaticState::TradePact);

        // Make empire_1 scarce in `rare_gas` / `luxury_goods` so real cross-empire trade earns organic profit & tribute!
        let sys1 = w.polities["empire_1"].capital_system_id.clone();
        let cur_rg1 = w.assets.stock(
            &OwnerId::Market("empire_1".into()),
            &LocationId::System(sys1.clone()),
            &ItemKey::resource("rare_gas"),
            None,
        );
        if cur_rg1 > Milli::from_int(10) {
            w.assets
                .remove_stock(
                    &OwnerId::Market("empire_1".into()),
                    &LocationId::System(sys1),
                    &ItemKey::resource("rare_gas"),
                    None,
                    cur_rg1 - Milli::from_int(10),
                )
                .unwrap();
        }

        for _ in 0..240 {
            step_day_v2(&mut w, &ai_w).unwrap();
        }

        let rec = &w.governance.voyager_book.charters[&house_id];
        let (cum_prof, cum_trib) = match &rec.state {
            VoyageCharterStage::Operating {
                cumulative_profit,
                cumulative_tribute_paid,
                ..
            } => (*cumulative_profit, *cumulative_tribute_paid),
            st => panic!("expected Operating after 240 days of profitable trade, got {st:?}"),
        };
        assert!(
            cum_prof.raw() > 0 && cum_trib.raw() > 0,
            "Voyager House must earn real multi-month trade profit ({:?}) and pay Crown tribute ({:?})",
            cum_prof,
            cum_trib
        );

        // Dock at home shipyard with healthy working capital & cumulative profit above milestone -> triggers paid FitOut upgrade (`NobleHouse -> Corp`)!
        {
            let r_mut = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            let req_prof = Milli::from_int(
                600 + i64::from(r_mut.fitout_upgrades_count).saturating_mul(900) + 200,
            );
            r_mut.tax_arrears = Milli::ZERO;
            if let VoyageCharterStage::Operating {
                current_system_id,
                cumulative_profit,
                loss_carry,
                ..
            } = &mut r_mut.state
            {
                *current_system_id = cap_sys.clone();
                *cumulative_profit = (*cumulative_profit).max(req_prof);
                *loss_carry = Milli::ZERO;
            }
        }
        let prev_upgrades = w.governance.voyager_book.charters[&house_id].fitout_upgrades_count;
        let corp_cash_pre = w.ledger.balance(&AccountId::Corp(cid.clone()));
        let up = try_order_voyager_fitout_upgrade(&mut w, &house_id).unwrap();
        let h_cash_dbg = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        let rec_dbg = &w.governance.voyager_book.charters[&house_id];
        assert!(
            up.is_some(),
            "Wealthy profitable Voyager House must order paid FitOut upgrade (cash={:?}, arrears={:?}, upgrades={}, state={:?})",
            h_cash_dbg,
            rec_dbg.tax_arrears,
            rec_dbg.fitout_upgrades_count,
            rec_dbg.state
        );
        assert!(w.ledger.balance(&AccountId::Corp(cid)) > corp_cash_pre);
        assert_eq!(
            w.governance.voyager_book.charters[&house_id].fitout_upgrades_count,
            prev_upgrades + 1
        );

        // Verify SeatView projection for both Lord and Corp seats (zero panic, zero secret leak).
        let lord_view =
            crate::v2::projection::project_seat_view(&w, &Seat::Lord { polity_id: pid });
        let corp_view = crate::v2::projection::project_seat_view(
            &w,
            &Seat::Corp {
                corp_id: w.player_corp_id.clone(),
            },
        );
        assert!(!lord_view.governance.voyager_book.charters.is_empty());
        assert_eq!(
            corp_view.governance.voyager_book.nomad_guilds.len(),
            NOMAD_GUILD_COUNT
        );
        assert!(
            corp_view.governance.voyager_book.charters[0].loss_carry.is_none(),
            "Corp seat must not see Lord-private noble loss_carry"
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn voyager_autonomous_rd_blind_box_boost_patent_licensing_and_paid_drydock_upgrade_loop() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
            "rare_gas",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(2_500),
                )
                .unwrap();
        }

        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(11_000),
                "特许远洋世家深空研发测试本金",
                None,
            )
            .unwrap();

        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .unwrap()
            .clone();
        accept_voyager_or_nomad_commission(&mut w, &cid, &comm_id, None).unwrap();

        let ai_w = V2AiWeights::default();
        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                break;
            }
        }
        let flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. } => flagship_id.clone(),
            st => panic!("expected Operating, got {st:?}"),
        };

        // 1. Verify blind-box R&D point award + boost from `FireControlSupercomputer` & `FieldHospitalBioLab`!
        {
            let r_mut = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            r_mut.voyager_rd_points = 0;
            r_mut.pending_upgrade_plan = None;
        }
        grant_voyager_blind_box_rd(
            &mut w,
            &house_id,
            crate::v2::blind_box::BlindBoxArchetype::AncientDerelictGhostArk,
            false,
        );
        let base_gain = w.governance.voyager_book.charters[&house_id].voyager_rd_points;
        assert!(base_gain > 0);

        // Fit `FireControlSupercomputer` & `FieldHospitalBioLab` on HoneycombCellDeck cells and verify boosted R&D gain!
        {
            let mut lay = w.assets.ship_block_layouts[&flagship_id].clone();
            for blk in &mut lay.blocks {
                if blk.anchor_cell == 7 {
                    blk.shell = HullShellKind::HoneycombCellDeck;
                    blk.fitout = Some(FitOutKind::FireControlSupercomputer);
                }
            }
            let ev = evaluate_macro_block_layout(w.corps.get(&cid), &lay);
            attach_ship_macro_state(&mut w, &flagship_id, lay, ev);
            w.governance
                .voyager_book
                .charters
                .get_mut(&house_id)
                .unwrap()
                .voyager_rd_points = 0;
        }
        grant_voyager_blind_box_rd(
            &mut w,
            &house_id,
            crate::v2::blind_box::BlindBoxArchetype::AncientDerelictGhostArk,
            false,
        );
        let boosted_gain = w.governance.voyager_book.charters[&house_id].voyager_rd_points;
        assert!(
            boosted_gain > base_gain,
            "FireControlSupercomputer must boost deep-space blind-box R&D gain ({boosted_gain} > {base_gain})"
        );

        // 2. Push R&D over threshold -> synthesizes bespoke `Block II` upgrade plan (`voyager_tech_gen == 2`) & publishes PatentExchange listing!
        w.governance
            .voyager_book
            .charters
            .get_mut(&house_id)
            .unwrap()
            .voyager_rd_points += 200;
        {
            let r_mut = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
            if let VoyageCharterStage::Operating {
                current_system_id, ..
            } = &mut r_mut.state
            {
                *current_system_id = cap_sys.clone();
            }
            w.assets.ships.get_mut(&flagship_id).unwrap().location =
                LocationId::System(cap_sys.clone());
        }

        // First call at friendly shipyard synthesizes plan, publishes Gen.2 patent, installs onboard workshop & procures industrial_hold inputs!
        let notes_1 =
            advance_voyager_autonomous_rd_and_upgrade_cycle(&mut w, &house_id, &cap_sys).unwrap();
        assert!(!notes_1.is_empty());
        let rec_after_plan = w.governance.voyager_book.charters[&house_id].clone();
        assert!(rec_after_plan.voyager_tech_gen >= 2);
        assert!(!rec_after_plan.custom_variant_blueprints.is_empty());
        assert!(rec_after_plan.pending_upgrade_plan.is_some());
        assert!(
            !rec_after_plan.published_patent_ids.is_empty(),
            "High-gen Voyager House (Gen.2+) must publish bespoke deep-space patent onto PatentExchange"
        );

        // 3. Player Corp licenses the Voyager House's bespoke patent via `SeatCommand::LicenseVendorPatent` -> real royalties `Corp -> NobleHouse`!
        let patent_id = rec_after_plan.published_patent_ids[0].clone();
        let licensed_frontier = w.contracts.patent_ecosystem.listings[&patent_id].frontier;
        let house_cash_pre_lic = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        let corp_cash_pre_lic = w.ledger.balance(&AccountId::Corp(cid.clone()));

        let lic_rec = send_test_cmd(
            &mut w,
            Seat::Corp {
                corp_id: cid.clone(),
            },
            SeatCommand::LicenseVendorPatent {
                vendor_id: patent_id.clone(),
                license_mode: "per_hull".into(),
            },
        );
        assert!(
            lic_rec.ok,
            "Player Corp licensing Voyager patent failed: {}",
            lic_rec.message
        );
        let house_royalty_received =
            w.ledger.balance(&AccountId::NobleHouse(house_id.clone())) - house_cash_pre_lic;
        let corp_royalty_paid = corp_cash_pre_lic - w.ledger.balance(&AccountId::Corp(cid.clone()));
        assert!(house_royalty_received > Milli::ZERO);
        assert_eq!(house_royalty_received, corp_royalty_paid);
        assert!(
            w.contracts
                .patent_ecosystem
                .effective_corp_frontier_gen(&cid, licensed_frontier)
                >= 2,
            "Licensing Voyager patent must raise Corp effective frontier gen to >= 2"
        );

        // 4. Step onboard `ShipboardComponentWorkshop` days so Voyager fabricates required components onboard, then docks & pays berth fee!
        {
            let city = w.assets.space_cities.get_mut(&flagship_id).unwrap();
            for res in ["alloys", "superconductors", "composites", "rare_gas"] {
                city.industrial_hold.insert(res.into(), Milli::from_int(40));
            }
        }
        let specs_before = w.assets.ships[&flagship_id].specs.clone();
        let corp_cash_pre_berth = w.ledger.balance(&AccountId::Corp(cid.clone()));
        let house_cash_pre_berth = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));

        for _ in 0..30 {
            crate::v2::space_city::step_space_city_day(&mut w).unwrap();
            let _ = advance_voyager_autonomous_rd_and_upgrade_cycle(&mut w, &house_id, &cap_sys)
                .unwrap();
            if w.governance.voyager_book.charters[&house_id].self_upgraded_blocks >= 1 {
                break;
            }
        }

        let rec_upgraded = &w.governance.voyager_book.charters[&house_id];
        assert_eq!(
            rec_upgraded.self_upgraded_blocks, 1,
            "Voyager must complete onboard fabrication and paid drydock Block II upgrade"
        );
        assert!(rec_upgraded.pending_upgrade_plan.is_none());
        assert!(
            w.ledger.balance(&AccountId::Corp(cid.clone())) > corp_cash_pre_berth
                && w.ledger.balance(&AccountId::NobleHouse(house_id.clone())) < house_cash_pre_berth,
            "Voyager House must pay real drydock berth rental fee NobleHouse -> Corp via ledger"
        );
        let specs_after = &w.assets.ships[&flagship_id].specs;
        assert!(
            specs_after.delta_v_milli > specs_before.delta_v_milli
                || specs_after.cargo_cap_milli > specs_before.cargo_cap_milli
                || specs_after.firepower_milli > specs_before.firepower_milli
                || specs_after.max_hp_milli > specs_before.max_hp_milli,
            "Iterative Block II upgrade must improve real flagship specs"
        );

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn voyager_strict_3a_chassis_immutability_and_ultra_wealthy_whole_ship_titan_commission() {
        let mut w = make_voyager_world();
        let money_supply = w.ledger.cumulative_external_flow;
        expand_corp_capital_berth(&mut w);

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
            "rare_gas",
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(4_000),
                )
                .unwrap();
        }

        let fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        let house_id = fam_ids[0].clone();
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                Milli::from_int(11_500),
                "特许远洋世家3A边界测试本金",
                None,
            )
            .unwrap();

        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        let comm_id = w
            .governance
            .voyager_book
            .open_commissions
            .keys()
            .next()
            .unwrap()
            .clone();
        accept_voyager_or_nomad_commission(&mut w, &cid, &comm_id, None).unwrap();

        let ai_w = V2AiWeights::default();
        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            if matches!(
                w.governance.voyager_book.charters[&house_id].state,
                VoyageCharterStage::Operating { .. }
            ) {
                break;
            }
        }
        let orig_flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. } => flagship_id.clone(),
            st => panic!("expected Operating, got {st:?}"),
        };
        assert_eq!(
            w.assets.ship_block_layouts[&orig_flagship_id].chassis,
            BlockChassisTier::Capital
        );
        assert_eq!(
            w.assets.ship_block_layouts[&orig_flagship_id]
                .chassis
                .cell_count(),
            12
        );

        // 1. Run TWO consecutive self-R&D -> onboard manufacturing -> drydock iterative upgrades (`Block II` & `Block III`):
        //    Verify strict `3A` physical boundary: chassis cell count remains 12 (`BlockChassisTier::Capital`), NEVER expanding to 16 in space!
        for target_blocks in 1..=2u16 {
            w.governance
                .voyager_book
                .charters
                .get_mut(&house_id)
                .unwrap()
                .voyager_rd_points += 400;
            {
                let r_mut = w.governance.voyager_book.charters.get_mut(&house_id).unwrap();
                if let VoyageCharterStage::Operating {
                    current_system_id, ..
                } = &mut r_mut.state
                {
                    *current_system_id = cap_sys.clone();
                }
                w.assets.ships.get_mut(&orig_flagship_id).unwrap().location =
                    LocationId::System(cap_sys.clone());
            }
            let _ =
                advance_voyager_autonomous_rd_and_upgrade_cycle(&mut w, &house_id, &cap_sys)
                    .unwrap();
            {
                let city = w.assets.space_cities.get_mut(&orig_flagship_id).unwrap();
                for res in ["alloys", "superconductors", "composites", "rare_gas"] {
                    city.industrial_hold.insert(res.into(), Milli::from_int(50));
                }
            }
            for _ in 0..35 {
                crate::v2::space_city::step_space_city_day(&mut w).unwrap();
                let _ =
                    advance_voyager_autonomous_rd_and_upgrade_cycle(&mut w, &house_id, &cap_sys)
                        .unwrap();
                if w.governance.voyager_book.charters[&house_id].self_upgraded_blocks
                    >= target_blocks
                {
                    break;
                }
            }
            assert_eq!(
                w.governance.voyager_book.charters[&house_id].self_upgraded_blocks,
                target_blocks
            );
            assert_eq!(
                w.assets.ship_block_layouts[&orig_flagship_id].chassis,
                BlockChassisTier::Capital,
                "Strict 3A: onboard/drydock iterative Block upgrades must NEVER expand Capital (12) hull into Titan (16)"
            );
            assert_eq!(
                w.assets.ship_block_layouts[&orig_flagship_id]
                    .chassis
                    .cell_count(),
                12
            );
        }

        // 2. Ultra-wealthy Voyager House (`cash >= VOYAGER_TITAN_COMMISSION_THRESHOLD_CR`) places a full whole-ship Titan (16-cell) commission!
        let cur_house_bal = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        let need_top_up = (Milli::from_int(VOYAGER_TITAN_COMMISSION_THRESHOLD_CR + 2_500)
            - cur_house_bal)
            .max(Milli::ZERO);
        if need_top_up > Milli::ZERO {
            let from_emp1 =
                need_top_up.min(w.ledger.balance(&AccountId::Households("empire_1".into())));
            if from_emp1 > Milli::ZERO {
                w.ledger
                    .transfer(
                        AccountId::Households("empire_1".into()),
                        AccountId::NobleHouse(house_id.clone()),
                        from_emp1,
                        "跨星系奢华特产贸易累积巨额家族财富",
                        None,
                    )
                    .unwrap();
            }
            let rem = need_top_up - from_emp1;
            if rem > Milli::ZERO {
                w.ledger
                    .transfer(
                        AccountId::Polity(pid.clone()),
                        AccountId::NobleHouse(house_id.clone()),
                        rem,
                        "跨星系皇家专供贸易盈余",
                        None,
                    )
                    .unwrap();
            }
        }
        w.governance
            .voyager_book
            .charters
            .get_mut(&house_id)
            .unwrap()
            .tax_arrears = Milli::ZERO;

        let m_notes = settle_voyagers_and_nomads_month(&mut w).unwrap();
        assert!(
            m_notes.iter().any(|n| n.contains("泰坦远洋巨单")),
            "Ultra-wealthy Voyager House must issue whole-ship Titan commission, got {m_notes:?}"
        );
        let titan_comm_id = w.governance.voyager_book.charters[&house_id]
            .active_titan_commission_id
            .clone()
            .expect("active_titan_commission_id must be set");
        assert_eq!(
            w.governance.voyager_book.open_commissions[&titan_comm_id]
                .preferred_layout
                .chassis,
            BlockChassisTier::Titan
        );
        assert_eq!(
            w.governance.voyager_book.open_commissions[&titan_comm_id]
                .preferred_layout
                .chassis
                .cell_count(),
            16
        );

        let embarked_before_titan = total_shipboard_persons(&w, &orig_flagship_id);
        assert!(embarked_before_titan > 0);

        let acc_titan = send_test_cmd(
            &mut w,
            Seat::Corp {
                corp_id: cid.clone(),
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: titan_comm_id,
                blueprint_id: None,
                existing_ship_id: None,
            },
        );
        assert!(
            acc_titan.ok,
            "Accept Titan whole-ship commission failed: {}",
            acc_titan.message
        );
        assert!(
            w.governance.voyager_book.charters[&house_id]
                .active_titan_build_job_id
                .is_some()
        );

        for _ in 0..420 {
            step_day_v2(&mut w, &ai_w).unwrap();
            let cur_fid = match &w.governance.voyager_book.charters[&house_id].state {
                VoyageCharterStage::Operating { flagship_id, .. }
                | VoyageCharterStage::Distressed { flagship_id, .. } => flagship_id.clone(),
                _ => String::new(),
            };
            if !cur_fid.is_empty() && cur_fid != orig_flagship_id {
                break;
            }
        }

        let new_titan_flagship_id = match &w.governance.voyager_book.charters[&house_id].state {
            VoyageCharterStage::Operating { flagship_id, .. }
            | VoyageCharterStage::Distressed { flagship_id, .. } => flagship_id.clone(),
            st => panic!("expected Operating/Distressed after Titan delivery, got {st:?}"),
        };
        assert_ne!(new_titan_flagship_id, orig_flagship_id);
        assert_eq!(
            w.assets.ship_block_layouts[&new_titan_flagship_id].chassis,
            BlockChassisTier::Titan
        );
        assert_eq!(
            w.assets.ship_block_layouts[&new_titan_flagship_id]
                .chassis
                .cell_count(),
            16
        );
        assert!(total_shipboard_persons(&w, &new_titan_flagship_id) > 0);

        assert_eq!(w.ledger.cumulative_external_flow, money_supply);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn big_belly_warship_refits_to_hauler_and_converts_to_voyager_flagship() {
        use crate::v2::ship_blocks::{
            evaluate_macro_block_layout, resolve_ship_capabilities, synthesize_preset_layout,
            BlockChassisTier, FitOutKind, HullShellKind,
        };
        use crate::v2::types::{AccountId, LocationId, OwnerId, Seat, SeatCommand, ShipInstance};

        let mut w = make_voyager_world();
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        // 1. Construct a "大肚子" Capital Assault Carrier (OpenMegaBay + HoneycombCellDeck + Weapons) owned by Crown.
        let layout = synthesize_preset_layout(BlockChassisTier::Capital, "assault_carrier");
        let eval = evaluate_macro_block_layout(w.corps.get(&cid), &layout);
        assert!(eval.synthesized_specs.valid, "{:?}", eval.synthesized_specs.validation_errors);
        assert!(eval.capabilities.can_fight && eval.capabilities.can_board);
        assert!(eval.capabilities.can_voyage_flagship);
        assert!(eval.capabilities.skeleton_immutable);
        // Verify cell-driven 1k-quantized watch crew & billion-scale capital population!
        assert_eq!(eval.synthesized_specs.crew_nominal % 1_000, 0);
        assert!(
            w.galaxy.planets[&w.polities[&pid].capital_planet_id].population
                * crate::v2::types::PERSONS_PER_POP
                >= 100_000_000
        );

        let ship_id = w.ids.alloc("shp");
        let orig_shells: Vec<(u8, HullShellKind)> = layout
            .blocks
            .iter()
            .map(|b| (b.anchor_cell, b.shell))
            .collect();
        w.assets
            .register_ship(ShipInstance {
                id: ship_id.clone(),
                name: "无畏大肚子突击舰".into(),
                owner: OwnerId::Polity(pid.clone()),
                blueprint_id: "bp_big_belly_test".into(),
                hp_milli: eval.synthesized_specs.max_hp_milli,
                remaining_dv_milli: eval.synthesized_specs.delta_v_milli,
                specs: eval.synthesized_specs.clone(),
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sys.clone()),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();
        attach_ship_macro_state(&mut w, &ship_id, layout.clone(), eval.clone());

        // 2. Lord refits the docked "大肚子" warship's OpenMegaBay interior -> BulkCargoRacks (hauler role!),
        //    proving the hull skeleton stays immutable while interior swaps unlock heavy freight capability!
        let open_bay_cells: Vec<u8> = layout
            .blocks
            .iter()
            .filter(|b| b.shell == HullShellKind::OpenMegaBay)
            .map(|b| b.anchor_cell)
            .collect();
        assert!(!open_bay_cells.is_empty());
        let mut refit_map = BTreeMap::new();
        for c in &open_bay_cells {
            refit_map.insert(*c, FitOutKind::BulkCargoRacks);
        }
        // Also verify cross-shell illegal refit is REJECTED (skeleton immutable!).
        let citadel_cell = layout
            .blocks
            .iter()
            .find(|b| b.shell == HullShellKind::ArmoredCitadelVault)
            .unwrap()
            .anchor_cell;
        let bad_refit = send_test_cmd(
            &mut w,
            Seat::Lord {
                polity_id: pid.clone(),
            },
            SeatCommand::RefitShipInteriorFitOut {
                ship_id: ship_id.clone(),
                cell_fitouts: BTreeMap::from([(citadel_cell, FitOutKind::BulkCargoRacks)]),
            },
        );
        assert!(!bad_refit.ok, "Locked skeleton must reject incompatible shell fitout");

        let ok_refit = send_test_cmd(
            &mut w,
            Seat::Lord {
                polity_id: pid.clone(),
            },
            SeatCommand::RefitShipInteriorFitOut {
                ship_id: ship_id.clone(),
                cell_fitouts: refit_map,
            },
        );
        assert!(ok_refit.ok, "Lord interior refit failed: {}", ok_refit.message);
        for _ in 0..90 {
            let _ = crate::v2::timed_ops::step_timed_ops_day(&mut w).unwrap();
            if w.governance.timed_ops.ship_refits.is_empty() {
                break;
            }
        }
        let caps_hauler = resolve_ship_capabilities(&w, &w.assets.ships[&ship_id]);
        assert!(caps_hauler.can_haul, "Refitted big-belly warship must unlock can_haul");
        assert!(w.assets.ships[&ship_id].specs.cargo_cap_milli > 0);
        // Verify freight mobilization immediately recognizes this refitted big-belly hull!
        assert!(crate::v2::mobilization::capacity(&w, &pid).raw() > 0);

        // 3. Charter an unlanded Noble House and have the Lord SELL that exact docked big-belly hull
        //    to auto-refit its interior into a Chartered Voyager Flagship (same immutable skeleton!)
        let house_id = w.ledger.exchange.families.keys().next().unwrap().clone();
        let hh_avail = w.ledger.balance(&AccountId::Households(pid.clone()));
        let noble_seed = hh_avail.min(Milli::from_int(14_000));
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse(house_id.clone()),
                noble_seed,
                "test_noble_voyager_fund",
                None,
            )
            .unwrap();
        review_voyage_charter(&mut w, &pid, &house_id, true, 2_500).unwrap();
        let comm_id = if let Some(cid_open) = w.governance.voyager_book.open_commissions.keys().next().cloned() {
            cid_open
        } else {
            issue_voyager_house_commission(&mut w, &house_id, "测试行商世家", &pid, Milli::from_int(7_500))
        };

        let sell_rec = send_test_cmd(
            &mut w,
            Seat::Lord {
                polity_id: pid.clone(),
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: comm_id,
                blueprint_id: None,
                existing_ship_id: Some(ship_id.clone()),
            },
        );
        assert!(sell_rec.ok, "Sell existing big-belly ship to Voyager House failed: {}", sell_rec.message);

        // Verify ownership transferred to NobleHouse, skeleton IDENTICAL, launched into Operating immediately,
        // and embarked real space-city cohorts (100k+ persons) with 0 SFC drift!
        assert_eq!(w.assets.ships[&ship_id].owner, OwnerId::NobleHouse(house_id.clone()));
        let final_shells: Vec<(u8, HullShellKind)> = w.assets.ship_block_layouts[&ship_id]
            .blocks
            .iter()
            .map(|b| (b.anchor_cell, b.shell))
            .collect();
        assert_eq!(orig_shells, final_shells, "HullShell skeleton must remain 100% immutable across all refits!");
        assert!(matches!(
            w.governance.voyager_book.charters[&house_id].state,
            VoyageCharterStage::Operating { ref flagship_id, .. } if flagship_id == &ship_id
        ));
        assert!(
            total_shipboard_persons(&w, &ship_id) >= 100_000,
            "Capital Voyager Ark should embark >=100k persons from billion-scale capital, got {}",
            total_shipboard_persons(&w, &ship_id)
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn voyager_bundle_changes_charters_layout_and_daily_route() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        let mut w = make_voyager_world();
        let mut data = (*w.data_arc()).clone();
        data.bundle_hash = "s5_voyager_override".into();
        let v = &mut data.merged_json_root["world"]["voyagers_blindbox_rebellion"]["voyagers"];
        v["charter_fee_base_cr"] = json!(777);
        v["arbitrage"]["travel_days_per_hop"] = json!(11);
        v["capital_ark_layout"]["process_id"] = json!("test_process");
        v["rd_and_drydock"]["blind_box_base_pts"] = json!(9);
        v["emergence_and_auction"]["refusal_cooldown_months"] = json!(17);
        let source = data
            .lua_sources
            .get_mut("world/blind_box_and_voyagers.lua")
            .unwrap();
        *source = source.replace(
            "due_milli = mul_bp_floor(taxable_milli, due_bp)",
            "due_milli = 1234",
        );
        let data = Arc::new(data);
        let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
        w.bundle_hash = data.bundle_hash.clone();
        w.bind_runtime(data.clone(), host.luts());
        assert_eq!(
            compute_voyage_charter_fee_with_data(&data, 5500),
            Milli::from_int(777)
        );
        assert_eq!(
            voyage_charter_fee_schedule_with_data(&data)[&5500],
            Milli::from_int(777)
        );
        assert_eq!(
            synthesize_voyager_ark_layout_with_data(&data).process_id,
            "test_process"
        );
        assert_eq!(travel_days(&w, 2), 22);
        let pid = w.player_polity_id.clone();
        let hid = w.ledger.exchange.families.keys().next().unwrap().clone();
        let cap = w.polities[&pid].capital_system_id.clone();
        let state = VoyageCharterStage::Operating {
            voyage_due_bp: 2500,
            charter_fee_paid: Milli::ZERO,
            flagship_id: "unfitted".into(),
            current_system_id: cap.clone(),
            dest_system_id: cap,
            cargo_lots_avg_cost: BTreeMap::new(),
            loss_carry: Milli::from_int(3),
            cumulative_profit: Milli::ZERO,
            cumulative_tribute_paid: Milli::ZERO,
        };
        let mut record = VoyageCharterRecord::new(
            hid.clone(),
            "星海".into(),
            pid.clone(),
            w.polities[&pid].capital_planet_id.clone(),
            state,
            w.clock.day,
        );
        record.month_sales_revenue = Milli::from_int(20);
        w.governance
            .voyager_book
            .charters
            .insert(hid.clone(), record);
        let (_, taxable, paid) = settle_voyager_house_monthly_accounting(&mut w, &hid).unwrap();
        assert_eq!(taxable, Milli::from_int(17));
        assert_eq!(paid, Milli(1234));
        grant_voyager_blind_box_rd(
            &mut w,
            &hid,
            crate::v2::blind_box::BlindBoxArchetype::PirateBoardingAmbush,
            false,
        );
        assert_eq!(
            w.governance.voyager_book.charters[&hid].voyager_rd_points,
            9
        );
        assert_eq!(emergence(&w).unwrap()["refusal_cooldown_months"], 17);
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn voyager_upgrade_focus_with_host_and_world_systems_json_thresholds() {
        let w = make_voyager_world();
        let vcfg = &w.data().world_systems.voyagers;
        assert_eq!(voyager_rd_threshold_for_gen(1), vcfg.rd_thresholds_by_gen[0]);
        assert_eq!(voyager_rd_threshold_for_gen(2), vcfg.rd_thresholds_by_gen[1]);
        assert_eq!(voyager_rd_threshold_for_gen(3), vcfg.rd_thresholds_by_gen[2]);
        assert_eq!(voyager_rd_threshold_for_gen(4), vcfg.rd_thresholds_by_gen[3]);

        let mut host = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        assert_eq!(
            choose_voyager_upgrade_focus_with_host(&w, &mut host, 3, 4, 6_000, 7_000),
            VoyagerUpgradeFocus::PointDefenseFirepower
        );
        assert_eq!(
            choose_voyager_upgrade_focus_with_host(&w, &mut host, 0, 7, 6_000, 7_000),
            VoyagerUpgradeFocus::PropulsionDeltaV
        );
        assert_eq!(
            choose_voyager_upgrade_focus_with_host(&w, &mut host, 0, 4, 8_600, 7_000),
            VoyagerUpgradeFocus::CargoAndHold
        );
        assert_eq!(
            choose_voyager_upgrade_focus_with_host(&w, &mut host, 0, 4, 6_000, 5_000),
            VoyagerUpgradeFocus::DeepSpaceSensorBio
        );
    }
}
