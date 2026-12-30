//! Phase 3 Deep-Space Mystery `BlindBoxEncounter` Engine (§5.3 — Zero Map Monster Icons,
//! Deterministic Hidden Encounter Weights, Fuzzy Sensor Pre-Warning, and Real
//! `MacroBlockLayout` × `StructuralGraph` Topology Resolution).
//!
//! Strict Engineering Invariants (`AGENTS.md` & Master Spec §5.3, §7.2):
//! - Pure integer fixed-point arithmetic with ordered maps and sets.
//! - Zero static map monster/creep icons: deep-space transit legs deterministically roll
//!   hidden weights from `(route_remoteness_bp, ship_and_cargo_value, thermal_signature_from_blocks,
//!   self_gravity_mass_from_blocks, sensor_rating_bp)` with a high safe-passage weight and
//!   per-vessel cooldown so encounters remain genuinely mysterious rather than repetitive spam.
//! - Zero post-genesis money creation (`External` net flow = 0 after `new_world_v2` genesis):
//!   all pirate contraband cash bounties transfer strictly from genesis-seeded
//!   `AccountId::NpcEco("void_salvage_pool")` (bounded by pool balance), and physical loot
//!   enters `world.assets` stock or `BlindBoxRelicSample` R&D vaults.
//! - 100% conserved natural persons: all crew/marine/civilian casualties settle strictly via
//!   `ship_cohorts::apply_cohort_casualties_by_origin`, keeping `PlanetPopPool` balanced to 0 drift.
//! - Zero Fog-of-War leakage: `PendingBlindBoxAnomaly` stores the true `hidden_archetype`
//!   internally while `SeatView` projects only the sensor-filtered fuzzy pre-warning.

use std::collections::{BTreeMap, BTreeSet};

use crate::v2::policy_host::{eval_world_lua_policy, official_base_luts};
use sc_v2_data::{ops::lut::BakedLutBank, types::CompiledV2Data};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::patent_ecosystem::{self, TechFrontier};
use crate::v2::ship_blocks::{
    self, AdjacencyLinkKind, BlockChassisTier, FitOutKind, HullShellKind, KeelMaterialTier,
    MacroBlockEvaluation, MacroBlockLayout,
};
use crate::v2::ship_cohorts::{self, ShipCohortRole};
use crate::v2::types::{
    fnv1a64, AccountId, ColonizationStage, ControllerKind, DetRng, ExternalTxKind, HullClass,
    ItemKey, LocationId, OwnerId, PolityId, Seat, ShipId, SystemId, WorldV2,
};

/// Genesis liquidity seeded into `AccountId::NpcEco("void_salvage_pool")` at `new_world_v2` boot.
/// Post-genesis `External` flow is strictly ZERO.
pub const VOID_SALVAGE_POOL_GENESIS_CR: i64 = 42_000;

/// Minimum route remoteness (`0..=10_000 bp`) required before deep-space blind-box rolls activate.
/// Core inner-empire shipping lanes (`< 2_500 bp`) enjoy 100% routine patrolled transit.
pub const MIN_BLIND_BOX_REMOTENESS_BP: u32 = 2_500;

/// Cooldown days after an anomaly on the same transit group so deep-space voyages never spam.
pub const VESSEL_BLIND_BOX_COOLDOWN_DAYS: u64 = 120;

/// Decision window (days) for a human seat to respond to a `PendingBlindBoxAnomaly`
/// before automatic doctrine resolution engages.
pub const ANOMALY_DECISION_WINDOW_DAYS: u64 = 3;

fn blind_box_rules(data: &CompiledV2Data) -> &Value {
    data.merged_json_root
        .pointer("/world/voyagers_blindbox_rebellion/blind_box")
        .expect("blind box rules")
}

pub fn void_salvage_pool_account() -> AccountId {
    AccountId::NpcEco("void_salvage_pool".to_string())
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Seed `AccountId::NpcEco("void_salvage_pool")` strictly at `new_world_v2` genesis
/// via `ExternalTxKind::Genesis` (SFC I1–I4 compliant, zero post-genesis minting).
pub fn init_blind_box_genesis(world: &mut WorldV2) -> Result<(), CoreError> {
    let pool_acc = void_salvage_pool_account();
    let genesis_cr = world
        .data()
        .world_systems
        .blind_box
        .void_salvage_pool_genesis_cr;
    if world.ledger.balance(&pool_acc) == Milli::ZERO {
        world.ledger.transfer(
            AccountId::External,
            pool_acc,
            Milli::from_int(genesis_cr),
            "genesis_void_salvage_pool",
            Some(ExternalTxKind::Genesis),
        )?;
    }
    Ok(())
}

// ============================= 1. Core Enums & Persistent Types =============================

/// Four authentic StarCompany deep-space mystery encounter archetypes (`Master Spec §5.3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindBoxArchetype {
    /// 1. 伪装商船海盗接舷伏击
    PirateBoardingAmbush,
    /// 2. 趋热/趋引力星空巨兽撞击
    VoidLeviathanImpact,
    /// 3. 远古幽灵巨舰残骸
    AncientDerelictGhostArk,
    /// 4. 异星辐射与引力湍流风暴
    ExoticRadiationGravityStorm,
}

impl BlindBoxArchetype {
    pub const ALL: [Self; 4] = [
        Self::PirateBoardingAmbush,
        Self::VoidLeviathanImpact,
        Self::AncientDerelictGhostArk,
        Self::ExoticRadiationGravityStorm,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PirateBoardingAmbush => "pirate_boarding_ambush",
            Self::VoidLeviathanImpact => "void_leviathan_impact",
            Self::AncientDerelictGhostArk => "ancient_derelict_ghost_ark",
            Self::ExoticRadiationGravityStorm => "exotic_radiation_gravity_storm",
        }
    }

    pub fn title_zh(self) -> &'static str {
        match self {
            Self::PirateBoardingAmbush => "伪装商船海盗接舷伏击",
            Self::VoidLeviathanImpact => "趋热/趋引力星空巨兽撞击",
            Self::AncientDerelictGhostArk => "远古幽灵巨舰残骸",
            Self::ExoticRadiationGravityStorm => "异星辐射与引力湍流风暴",
        }
    }
}

/// Player / AI tactical response to a detected `PendingBlindBoxAnomaly`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindBoxTactic {
    /// 抵近勘测与迎击：正面介入事件，可缴获海盗违禁货与赏金、采集巨兽晶格样本或登舰打捞远古残骸。
    InvestigateAndEngage,
    /// 全推力变轨绕行：额外消耗推进工质与航行天数，100% 平安规避深空险情。
    EvasiveDetour,
    /// 全舰封舱抗冲击通过：闭锁蜂窝气密隔门并满功率开启近防与装甲井，大幅降低损伤与伤亡，但放弃主动登舰搜刮。
    SealBulkheadsAndBrace,
}

impl BlindBoxTactic {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "investigate_and_engage" | "investigate" | "engage" => Ok(Self::InvestigateAndEngage),
            "evasive_detour" | "detour" | "evade" => Ok(Self::EvasiveDetour),
            "seal_bulkheads_and_brace" | "brace" | "seal_bulkheads" => {
                Ok(Self::SealBulkheadsAndBrace)
            }
            other => Err(CoreError::InvalidAction(format!(
                "无效的深空盲盒战术指令 `{other}`（可选: investigate_and_engage | evasive_detour | seal_bulkheads_and_brace）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvestigateAndEngage => "investigate_and_engage",
            Self::EvasiveDetour => "evasive_detour",
            Self::SealBulkheadsAndBrace => "seal_bulkheads_and_brace",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::InvestigateAndEngage => "抵近勘测与迎击",
            Self::EvasiveDetour => "全推力变轨绕行",
            Self::SealBulkheadsAndBrace => "全舰封舱抗冲击通过",
        }
    }
}

/// Transit group carrier kind so detours and rewards apply back to the exact fleet/convoy/ark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransitCarrierRef {
    PolityFleet {
        polity_id: PolityId,
        fleet_id: String,
    },
    CorpConvoy {
        corp_id: String,
        convoy_id: String,
    },
    VoyagerArk {
        polity_id: PolityId,
        house_id: String,
    },
    NomadArk {
        guild_id: String,
    },
}

/// Blind-box exclusive rare scientific relic / bio-lattice sample redeemable for major R&D breakthroughs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelicSampleKind {
    /// 星空巨兽生物晶格活性样本（巨兽撞击 + 战地医院异星生物实验室解析）
    LeviathanBioLattice,
    /// 异星引力奇点髓核（巨型船体自引力诱发巨兽被重炮击退后提取）
    ExoticGravityMarrow,
    /// 远古幽灵方舟火控数据核（远古幽灵巨舰残骸登舰回收）
    AncientFireControlCore,
    /// 异星超导辐射通量样本（辐射与引力湍流风暴实测采集）
    ExoticRadiationFluxSample,
}

impl RelicSampleKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::LeviathanBioLattice => "星空巨兽生物晶格活性样本",
            Self::ExoticGravityMarrow => "异星引力奇点髓核样本",
            Self::AncientFireControlCore => "远古幽灵方舟火控数据核",
            Self::ExoticRadiationFluxSample => "异星超导辐射通量样本",
        }
    }

    pub fn recommended_frontier(self) -> TechFrontier {
        match self {
            Self::LeviathanBioLattice => TechFrontier::ClosedLoopBiosphere,
            Self::ExoticGravityMarrow => TechFrontier::KeelGravityMaterials,
            Self::AncientFireControlCore => TechFrontier::FireControlSupercomputing,
            Self::ExoticRadiationFluxSample => TechFrontier::ThermalSuperconductors,
        }
    }

    /// Base frontier R&D work points granted when redeemed (1.35x synergy bonus on recommended frontier!).
    pub fn base_rd_work_bonus(self) -> Milli {
        self.base_rd_work_bonus_with_data(&CompiledV2Data::official_base())
    }
    pub fn base_rd_work_bonus_with_data(self, data: &CompiledV2Data) -> Milli {
        let key = serde_json::to_value(self).unwrap();
        let key = format!("{}_work_cr", key.as_str().unwrap());
        Milli::from_int(
            blind_box_rules(data)["relic_samples"][&key]
                .as_i64()
                .unwrap(),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindBoxRelicSample {
    pub id: String,
    pub kind: RelicSampleKind,
    pub owner: OwnerId,
    pub source_ship_id: ShipId,
    pub source_ship_name: String,
    pub system_id: SystemId,
    pub acquired_day: u64,
    pub rd_work_bonus: Milli,
    pub bio_lab_catalyzed: bool,
    pub redeemed: bool,
    pub redeemed_day: Option<u64>,
    pub redeemed_frontier: Option<String>,
}

/// Active pre-warning anomaly awaiting `SeatCommand::ResolveBlindBoxAnomaly` (or timeout AI fallback).
/// `hidden_archetype` is strictly server-side and NEVER projected into `SeatView`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingBlindBoxAnomaly {
    pub id: String,
    pub carrier: TransitCarrierRef,
    pub owner: OwnerId,
    pub primary_ship_id: ShipId,
    pub primary_ship_name: String,
    pub group_ship_ids: Vec<ShipId>,
    pub from_system_id: SystemId,
    pub to_system_id: SystemId,
    pub route_remoteness_bp: u32,
    pub ship_and_cargo_value: Milli,
    pub thermal_signature_from_blocks: i64,
    pub self_gravity_mass_from_blocks: i64,
    pub sensor_rating_bp: u32,
    pub fuzzy_signature_title_zh: String,
    pub fuzzy_sensor_hint_zh: String,
    pub confidence_band_zh: String,
    pub detour_extra_fuel_bp: u16,
    pub detour_extra_days: u32,
    pub detected_day: u64,
    pub expires_day: u64,
    /// Server-authoritative hidden encounter type — NEVER leaked to `SeatView` prior to resolution!
    pub hidden_archetype: BlindBoxArchetype,
}

/// Historical record of a resolved deep-space blind-box encounter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedBlindBoxReport {
    pub anomaly_id: String,
    pub day: u64,
    pub owner: OwnerId,
    pub primary_ship_id: ShipId,
    pub primary_ship_name: String,
    pub from_system_id: SystemId,
    pub to_system_id: SystemId,
    pub archetype: BlindBoxArchetype,
    pub tactic: BlindBoxTactic,
    pub max_edge_util_bp: u32,
    pub post_impact_edge_util_bp: u32,
    pub hull_damage_milli: i64,
    pub casualties_persons: i64,
    pub bounty_cash_awarded: Milli,
    pub physical_loot_awarded: BTreeMap<String, Milli>,
    pub relic_sample_dropped: Option<String>,
    pub topology_highlights_zh: Vec<String>,
    pub summary_zh: String,
}

/// Persistent state stored on `ContractBook::blind_box_book` (`types.rs`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindBoxBook {
    pub pending_anomalies: BTreeMap<String, PendingBlindBoxAnomaly>,
    pub relic_samples: BTreeMap<String, BlindBoxRelicSample>,
    pub resolved_history: Vec<ResolvedBlindBoxReport>,
    pub vessel_cooldown_until_day: BTreeMap<String, u64>,
    pub total_encounters_triggered: u32,
    pub total_detours_taken: u32,
    pub total_relics_harvested: u32,
    pub total_relics_redeemed: u32,
}

// ============================= 2. Real Block-Topology & Weight Math =============================

/// Pure-integer telemetry extracted directly from a ship's `MacroBlockLayout` & `StructuralGraph`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VesselBlindBoxProfile {
    pub layout: MacroBlockLayout,
    pub eval: MacroBlockEvaluation,
    pub ship_and_cargo_value: Milli,
    pub thermal_signature_from_blocks: i64,
    pub self_gravity_mass_from_blocks: i64,
    pub sensor_rating_bp: u32,
    pub point_defense_cells: u32,
    pub honeycomb_cells: u32,
    pub open_megabay_cells: u32,
    pub outer_open_megabay_cells: u32,
    pub citadel_vault_cells: u32,
    pub radiator_wing_cells: u32,
    pub bio_lab_cells: u32,
    pub marine_barracks_cells: u32,
    pub shuttle_hangar_cells: u32,
    pub heavy_turret_cells: u32,
    pub fire_control_cells: u32,
    pub empty_corridor_cells: u32,
    pub max_edge_util_bp: u32,
    pub keel_material: KeelMaterialTier,
    pub reinforce_steel_girders: bool,
    pub embarked_marines: i64,
    pub embarked_naval_crew: i64,
    pub embarked_civilians: i64,
}

/// Deterministic encounter weight table (pure integer, sum used for `DetRng` roll).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlindBoxWeightTable {
    pub safe_passage_weight: u64,
    pub pirate_ambush_weight: u64,
    pub void_leviathan_weight: u64,
    pub ancient_derelict_weight: u64,
    pub radiation_storm_weight: u64,
}

impl BlindBoxWeightTable {
    pub fn total_weight(&self) -> u64 {
        self.safe_passage_weight
            .saturating_add(self.pirate_ambush_weight)
            .saturating_add(self.void_leviathan_weight)
            .saturating_add(self.ancient_derelict_weight)
            .saturating_add(self.radiation_storm_weight)
    }

    pub fn non_safe_weight(&self) -> u64 {
        self.pirate_ambush_weight
            .saturating_add(self.void_leviathan_weight)
            .saturating_add(self.ancient_derelict_weight)
            .saturating_add(self.radiation_storm_weight)
    }
}

#[derive(Clone, Copy)]
struct BlindBoxDailyCfg {
    rem_missing_sys_bp: u32,
    rem_capital_score_bp: u32,
    rem_unowned_base_bp: u32,
    rem_owned_base_bp: u32,
    rem_no_op_planet_add_bp: u32,
    rem_unowned_hops: u32,
    rem_max_extra_hops: u32,
    rem_per_extra_hop_bp: u32,
    rem_max_unowned_nbrs: u32,
    rem_per_unowned_nbr_bp: u32,
    rem_max_endpoint_weight: u64,
    rem_min_endpoint_weight: u64,
    min_remoteness_bp: u32,
    decision_days: u64,
    cooldown_days: u64,
    safe_below_min_weight: u64,
    min_sensor_bp: u64,
    safe_scale_target: u64,
    safe_ref_base: u64,
    safe_passage_weight_scaled: u64,
    pirate_base_term: u64,
    pirate_val_div_cr: u64,
    pirate_val_cap: u64,
    lev_base_term: u64,
    lev_therm_div: u64,
    lev_therm_cap: u64,
    lev_grav_div: u64,
    lev_grav_cap: u64,
    der_base_term: u64,
    der_sensor_mult: u64,
    storm_base_term: u64,
    storm_grav_div: u64,
    storm_grav_cap: u64,
    pirate_min: u64,
    pirate_max: u64,
    pirate_base_weight: i64,
    pirate_ref_base: u64,
    lev_min: u64,
    lev_max: u64,
    leviathan_base_weight: i64,
    lev_ref_base: u64,
    der_min: u64,
    der_max: u64,
    derelict_base_weight: i64,
    der_ref_base: u64,
    storm_min: u64,
    storm_max: u64,
    storm_base_weight: i64,
    storm_ref_base: u64,
    detour_small_fuel_bp: u16,
    detour_medium_fuel_bp: u16,
    detour_capital_fuel_bp: u16,
    detour_titan_fuel_bp: u16,
    detour_high_sensor_bp: i64,
    detour_mid_sensor_bp: u32,
    detour_high_sensor_days: u32,
    detour_low_sensor_days: u32,
}

impl BlindBoxDailyCfg {
    fn from_luts(bank: &BakedLutBank) -> Self {
        Self {
            rem_missing_sys_bp: bank.rule_i64("/blind_box_daily/rem_missing_sys_bp", 0) as u32,
            rem_capital_score_bp: bank.rule_i64("/blind_box_daily/rem_capital_score_bp", 0) as u32,
            rem_unowned_base_bp: bank.rule_i64("/blind_box_daily/rem_unowned_base_bp", 0) as u32,
            rem_owned_base_bp: bank.rule_i64("/blind_box_daily/rem_owned_base_bp", 0) as u32,
            rem_no_op_planet_add_bp: bank.rule_i64("/blind_box_daily/rem_no_op_planet_add_bp", 0)
                as u32,
            rem_unowned_hops: bank.rule_i64("/blind_box_daily/rem_unowned_hops", 1) as u32,
            rem_max_extra_hops: bank.rule_i64("/blind_box_daily/rem_max_extra_hops", 0) as u32,
            rem_per_extra_hop_bp: bank.rule_i64("/blind_box_daily/rem_per_extra_hop_bp", 0) as u32,
            rem_max_unowned_nbrs: bank.rule_i64("/blind_box_daily/rem_max_unowned_nbrs", 0) as u32,
            rem_per_unowned_nbr_bp: bank.rule_i64("/blind_box_daily/rem_per_unowned_nbr_bp", 0)
                as u32,
            rem_max_endpoint_weight: bank
                .rule_i64("/blind_box_daily/rem_max_endpoint_weight", 0)
                .max(0) as u64,
            rem_min_endpoint_weight: bank
                .rule_i64("/blind_box_daily/rem_min_endpoint_weight", 0)
                .max(0) as u64,
            min_remoteness_bp: bank.rule_i64("/blind_box_daily/min_remoteness_bp", 0) as u32,
            decision_days: bank
                .rule_i64("/blind_box_daily/anomaly_decision_window_days", 0)
                .max(0) as u64,
            cooldown_days: bank
                .rule_i64("/blind_box_daily/vessel_cooldown_days", 0)
                .max(0) as u64,
            safe_below_min_weight: bank.rule_i64("/blind_box_daily/safe_below_min_weight", 1)
                as u64,
            min_sensor_bp: bank.rule_i64("/blind_box_daily/min_sensor_bp", 0) as u64,
            safe_scale_target: bank.rule_i64("/blind_box_daily/safe_scale_target", 0) as u64,
            safe_ref_base: bank.rule_i64("/blind_box_daily/safe_ref_base", 1) as u64,
            safe_passage_weight_scaled: bank
                .rule_i64("/blind_box_daily/safe_passage_weight_scaled", 1)
                as u64,
            pirate_base_term: bank.rule_i64("/blind_box_daily/pirate_base_term", 0) as u64,
            pirate_val_div_cr: bank.rule_i64("/blind_box_daily/pirate_val_div_cr", 1) as u64,
            pirate_val_cap: bank.rule_i64("/blind_box_daily/pirate_val_cap", 0) as u64,
            lev_base_term: bank.rule_i64("/blind_box_daily/lev_base_term", 0) as u64,
            lev_therm_div: bank.rule_i64("/blind_box_daily/lev_therm_div", 1) as u64,
            lev_therm_cap: bank.rule_i64("/blind_box_daily/lev_therm_cap", 0) as u64,
            lev_grav_div: bank.rule_i64("/blind_box_daily/lev_grav_div", 1) as u64,
            lev_grav_cap: bank.rule_i64("/blind_box_daily/lev_grav_cap", 0) as u64,
            der_base_term: bank.rule_i64("/blind_box_daily/der_base_term", 0) as u64,
            der_sensor_mult: bank.rule_i64("/blind_box_daily/der_sensor_mult", 0) as u64,
            storm_base_term: bank.rule_i64("/blind_box_daily/storm_base_term", 0) as u64,
            storm_grav_div: bank.rule_i64("/blind_box_daily/storm_grav_div", 1) as u64,
            storm_grav_cap: bank.rule_i64("/blind_box_daily/storm_grav_cap", 0) as u64,
            pirate_min: bank.rule_i64("/blind_box_daily/pirate_min", 0) as u64,
            pirate_max: bank.rule_i64("/blind_box_daily/pirate_max", 0) as u64,
            pirate_base_weight: bank.rule_i64("/blind_box_daily/pirate_base_weight", 0),
            pirate_ref_base: bank.rule_i64("/blind_box_daily/pirate_ref_base", 1) as u64,
            lev_min: bank.rule_i64("/blind_box_daily/lev_min", 0) as u64,
            lev_max: bank.rule_i64("/blind_box_daily/lev_max", 0) as u64,
            leviathan_base_weight: bank.rule_i64("/blind_box_daily/leviathan_base_weight", 0),
            lev_ref_base: bank.rule_i64("/blind_box_daily/lev_ref_base", 1) as u64,
            der_min: bank.rule_i64("/blind_box_daily/der_min", 0) as u64,
            der_max: bank.rule_i64("/blind_box_daily/der_max", 0) as u64,
            derelict_base_weight: bank.rule_i64("/blind_box_daily/derelict_base_weight", 0),
            der_ref_base: bank.rule_i64("/blind_box_daily/der_ref_base", 1) as u64,
            storm_min: bank.rule_i64("/blind_box_daily/storm_min", 0) as u64,
            storm_max: bank.rule_i64("/blind_box_daily/storm_max", 0) as u64,
            storm_base_weight: bank.rule_i64("/blind_box_daily/storm_base_weight", 0),
            storm_ref_base: bank.rule_i64("/blind_box_daily/storm_ref_base", 1) as u64,
            detour_small_fuel_bp: bank.rule_i64("/blind_box_daily/detour_small_fuel_bp", 0) as u16,
            detour_medium_fuel_bp: bank.rule_i64("/blind_box_daily/detour_medium_fuel_bp", 0)
                as u16,
            detour_capital_fuel_bp: bank.rule_i64("/blind_box_daily/detour_capital_fuel_bp", 0)
                as u16,
            detour_titan_fuel_bp: bank.rule_i64("/blind_box_daily/detour_titan_fuel_bp", 0) as u16,
            detour_high_sensor_bp: bank.rule_i64("/blind_box_daily/detour_high_sensor_bp", 0),
            detour_mid_sensor_bp: bank.rule_i64("/blind_box_daily/detour_mid_sensor_bp", 0) as u32,
            detour_high_sensor_days: bank.rule_i64("/blind_box_daily/detour_high_sensor_days", 0)
                as u32,
            detour_low_sensor_days: bank.rule_i64("/blind_box_daily/detour_low_sensor_days", 0)
                as u32,
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> std::sync::Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<BlindBoxDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| {
            DerivedRules::load(cached, world, |_data, luts| {
                let bank = luts.expect(
                    "WorldV2.runtime_luts is unbound — construct via new_world_v2 or into_bound_world!",
                );
                Self::from_luts(bank)
            })
        })
    }
}

/// Compute `route_remoteness_bp` (`0..=10_000`) for a deep-space transit leg `(from_sys, to_sys)`.
/// - Core capital-adjacent owned systems with operational starports return `< 2_500 bp` (safe lanes);
/// - Unowned neutral frontier systems, outer-rim borderlands (`capital_hops >= 2`), and sparsely
///   settled regions return `2_500..=10_000 bp`.
pub fn compute_route_remoteness_bp(world: &WorldV2, from_sys: &str, to_sys: &str) -> u32 {
    let cfg = BlindBoxDailyCfg::from_world(world);
    compute_route_remoteness_bp_with_cfg(world, &cfg, from_sys, to_sys)
}

fn compute_route_remoteness_bp_with_cfg(
    world: &WorldV2,
    cfg: &BlindBoxDailyCfg,
    from_sys: &str,
    to_sys: &str,
) -> u32 {
    let score_sys = |sid: &str| -> u32 {
        let Some(sys) = world.galaxy.systems.get(sid) else {
            return cfg.rem_missing_sys_bp;
        };
        let is_capital = world
            .polities
            .values()
            .any(|p| !p.defeated && p.capital_system_id == sid);
        if is_capital {
            return cfg.rem_capital_score_bp;
        }
        let mut score: u32 = if sys.owner_polity.is_none() {
            cfg.rem_unowned_base_bp
        } else {
            cfg.rem_owned_base_bp
        };
        let has_operational_planet = sys.planet_ids.iter().any(|pid| {
            world
                .galaxy
                .planets
                .get(pid)
                .is_some_and(|pl| pl.stage == ColonizationStage::Operational)
        });
        if !has_operational_planet {
            score = score.saturating_add(cfg.rem_no_op_planet_add_bp);
        }
        let max_gov_hops = sys
            .planet_ids
            .iter()
            .filter_map(|pid| world.governance.planets.get(pid))
            .map(|g| g.cached_hops)
            .max()
            .unwrap_or(if sys.owner_polity.is_none() {
                cfg.rem_unowned_hops
            } else {
                1
            });
        if max_gov_hops >= 2 {
            score = score.saturating_add(
                (max_gov_hops - 1).min(cfg.rem_max_extra_hops) * cfg.rem_per_extra_hop_bp,
            );
        }
        let unowned_neighbors = sys
            .neighbors
            .iter()
            .filter(|nbr| {
                world
                    .galaxy
                    .systems
                    .get(*nbr)
                    .is_none_or(|ns| ns.owner_polity.is_none())
            })
            .count() as u32;
        score = score.saturating_add(
            unowned_neighbors.min(cfg.rem_max_unowned_nbrs) * cfg.rem_per_unowned_nbr_bp,
        );
        score.min(10_000)
    };

    let a = score_sys(from_sys);
    let b = score_sys(to_sys);
    // Dominated by the more remote endpoint so outbound frontier expeditions feel remote immediately.
    let high = cfg.rem_max_endpoint_weight;
    let low = cfg.rem_min_endpoint_weight;
    ((u64::from(a.max(b)) * high + u64::from(a.min(b)) * low) / (high + low).max(1)).min(10_000)
        as u32
}

fn fallback_layout_for_hull_class(data: &CompiledV2Data, hc: HullClass) -> MacroBlockLayout {
    let row = &blind_box_rules(data)["fallback_layouts"][hc.key()];
    let chassis = BlockChassisTier::from_key(row[0].as_str().unwrap()).unwrap();
    ship_blocks::synthesize_preset_layout_with_data(data, chassis, row[1].as_str().unwrap())
}

// The daily scanner reads frozen topology and ship telemetry. An uncached legacy hull
// can be scanned without synthesizing a blueprint or invoking a policy VM.
struct Contact {
    chassis: BlockChassisTier,
    ship_and_cargo_value: Milli,
    thermal_signature_from_blocks: i64,
    self_gravity_mass_from_blocks: i64,
    sensor_rating_bp: u32,
    point_defense_cells: u32,
    honeycomb_cells: u32,
    open_megabay_cells: u32,
    outer_open_megabay_cells: u32,
    citadel_vault_cells: u32,
    radiator_wing_cells: u32,
    bio_lab_cells: u32,
    marine_barracks_cells: u32,
    shuttle_hangar_cells: u32,
    heavy_turret_cells: u32,
    fire_control_cells: u32,
    empty_corridor_cells: u32,
    max_edge_util_bp: u32,
}

/// Extract authoritative `VesselBlindBoxProfile` from a `MacroBlockLayout` + `MacroBlockEvaluation`,
/// ship/group value, and embarked `OriginCohort` counts.
pub fn build_profile_from_macro_layout(
    layout: MacroBlockLayout,
    eval: MacroBlockEvaluation,
    ship_and_cargo_value: Milli,
    ew_bonus_bp: u32,
    is_survey_hull: bool,
    embarked_marines: i64,
    embarked_naval_crew: i64,
    embarked_civilians: i64,
) -> VesselBlindBoxProfile {
    build_profile_from_macro_layout_with_data(
        &CompiledV2Data::official_base(),
        layout,
        eval,
        ship_and_cargo_value,
        ew_bonus_bp,
        is_survey_hull,
        embarked_marines,
        embarked_naval_crew,
        embarked_civilians,
    )
}

pub fn build_profile_from_macro_layout_with_data(
    data: &CompiledV2Data,
    layout: MacroBlockLayout,
    eval: MacroBlockEvaluation,
    ship_and_cargo_value: Milli,
    ew_bonus_bp: u32,
    is_survey_hull: bool,
    embarked_marines: i64,
    embarked_naval_crew: i64,
    embarked_civilians: i64,
) -> VesselBlindBoxProfile {
    let contact = scan_layout(
        data,
        &layout,
        Some(&eval),
        &eval.synthesized_specs,
        ship_and_cargo_value,
        ew_bonus_bp,
        is_survey_hull,
    );
    VesselBlindBoxProfile {
        keel_material: layout.keel_material,
        reinforce_steel_girders: layout.reinforce_steel_girders,
        layout,
        eval,
        embarked_marines,
        embarked_naval_crew,
        embarked_civilians,
        ship_and_cargo_value: contact.ship_and_cargo_value,
        thermal_signature_from_blocks: contact.thermal_signature_from_blocks,
        self_gravity_mass_from_blocks: contact.self_gravity_mass_from_blocks,
        sensor_rating_bp: contact.sensor_rating_bp,
        point_defense_cells: contact.point_defense_cells,
        honeycomb_cells: contact.honeycomb_cells,
        open_megabay_cells: contact.open_megabay_cells,
        outer_open_megabay_cells: contact.outer_open_megabay_cells,
        citadel_vault_cells: contact.citadel_vault_cells,
        radiator_wing_cells: contact.radiator_wing_cells,
        bio_lab_cells: contact.bio_lab_cells,
        marine_barracks_cells: contact.marine_barracks_cells,
        shuttle_hangar_cells: contact.shuttle_hangar_cells,
        heavy_turret_cells: contact.heavy_turret_cells,
        fire_control_cells: contact.fire_control_cells,
        empty_corridor_cells: contact.empty_corridor_cells,
        max_edge_util_bp: contact.max_edge_util_bp,
    }
}

#[derive(Clone, Copy)]
struct BlindBoxChassisScanCfg {
    rows: u8,
    cols: u8,
    deep_core_cell_id: Option<u8>,
    perimeter_mask: u64,
    mass_scale: i128,
}

#[derive(Clone)]
struct BlindBoxDailyScanParams {
    min_ship_cr: i64,
    trade_price_cr: i64,
    convoy_price_cr: i64,
    marine_div: i64,
    min_marines: i64,
    weapon_heat_div: i64,
    cooling_pct: i64,
    radiator_cooling: i64,
    plume_per_cell: i64,
    excess_heat_mult: i64,
    hot_link_heat: i64,
    min_heat: i64,
    gravity_mult: i64,
    min_gravity: i64,
    sensor_base_bp: u32,
    sensor_bridge_cap: u32,
    sensor_bridge_bp: u32,
    sensor_fc_cap: u32,
    sensor_fc_bp: u32,
    sensor_pd_cap: u32,
    sensor_pd_bp: u32,
    sensor_ew_cap_bp: u32,
    sensor_survey_bonus_bp: u32,
    sensor_min_sensor_bp: u32,
    max_span_rows: u8,
    max_span_cols: u8,
    chassis: [BlindBoxChassisScanCfg; 4],
    shell_default_fitout: [FitOutKind; 5],
    shell_frame_mass: [i128; 5],
    keel_frame_mass_mult_bp: [i128; 3],
    keel_gravity_damping_bp: [i128; 3],
    fitout_mass: [(i128, i128); 17],
}

#[inline]
const fn bb_chassis_idx(ch: BlockChassisTier) -> usize {
    match ch {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

#[inline]
const fn bb_shell_idx(sh: HullShellKind) -> usize {
    match sh {
        HullShellKind::OpenMegaBay => 0,
        HullShellKind::HoneycombCellDeck => 1,
        HullShellKind::ArmoredCitadelVault => 2,
        HullShellKind::ExteriorApertureBay => 3,
        HullShellKind::SternNozzleBay => 4,
    }
}

#[inline]
const fn bb_keel_idx(km: KeelMaterialTier) -> usize {
    match km {
        KeelMaterialTier::StandardSteel => 0,
        KeelMaterialTier::CarbonNanoKeel => 1,
        KeelMaterialTier::InertialGravityMesh => 2,
    }
}

#[inline]
const fn bb_fitout_idx(fo: FitOutKind) -> usize {
    match fo {
        FitOutKind::BulkCargoRacks => 0,
        FitOutKind::ShipboardArmsFactory => 1,
        FitOutKind::ShipboardComponentWorkshop => 2,
        FitOutKind::StarCommercialPromenade => 3,
        FitOutKind::AssaultShuttleHangar => 4,
        FitOutKind::HeavyOreSolarRefinery => 5,
        FitOutKind::CivilianHabitatCity => 6,
        FitOutKind::HeavyMarineBarracks => 7,
        FitOutKind::FireControlSupercomputer => 8,
        FitOutKind::FieldHospitalBioLab => 9,
        FitOutKind::FusionReactorCore => 10,
        FitOutKind::ArmoredCommandBridge => 11,
        FitOutKind::HeavyTurretOrSpinalMount => 12,
        FitOutKind::PointDefenseArray => 13,
        FitOutKind::ThermalRadiatorWing => 14,
        FitOutKind::MagneticTorchEngine => 15,
    }
}

impl BlindBoxDailyScanParams {
    fn from_bundle(
        data: &CompiledV2Data,
        _luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let cfg = &blind_box_rules(data)["signature"];
        let coeff = |key: &str| cfg[key].as_i64().unwrap();
        let sensor = |key: &str| coeff(key) as u32;
        let build_chassis = |ch: BlockChassisTier| -> BlindBoxChassisScanCfg {
            let catalog = ship_blocks::chassis_cell_catalog_with_data(data, ch);
            let mut perimeter_mask = 0u64;
            for c in &catalog {
                if c.is_exterior_perimeter && (c.cell_id as u32) < 64 {
                    perimeter_mask |= 1u64 << (c.cell_id as u32);
                }
            }
            let deep_core_cell_id = if ch.has_deep_core_with_data(data) {
                Some(
                    data.u16_at(
                        &format!(
                            "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}/deep_core_cell_id",
                            ch.as_str()
                        ),
                        15,
                    ) as u8,
                )
            } else {
                None
            };
            BlindBoxChassisScanCfg {
                rows: ch.grid_rows_with_data(data),
                cols: ch.grid_cols_with_data(data),
                deep_core_cell_id,
                perimeter_mask,
                mass_scale: ch.mass_scale_with_data(data),
            }
        };
        let all_fitouts = [
            FitOutKind::BulkCargoRacks,
            FitOutKind::ShipboardArmsFactory,
            FitOutKind::ShipboardComponentWorkshop,
            FitOutKind::StarCommercialPromenade,
            FitOutKind::AssaultShuttleHangar,
            FitOutKind::HeavyOreSolarRefinery,
            FitOutKind::CivilianHabitatCity,
            FitOutKind::HeavyMarineBarracks,
            FitOutKind::FireControlSupercomputer,
            FitOutKind::FieldHospitalBioLab,
            FitOutKind::FusionReactorCore,
            FitOutKind::ArmoredCommandBridge,
            FitOutKind::HeavyTurretOrSpinalMount,
            FitOutKind::PointDefenseArray,
            FitOutKind::ThermalRadiatorWing,
            FitOutKind::MagneticTorchEngine,
        ];
        let mut fitout_mass = [(0i128, 0i128); 17];
        for fo in all_fitouts {
            fitout_mass[bb_fitout_idx(fo)] = fo.equip_and_payload_mass_units_with_data(data);
        }
        Self {
            min_ship_cr: coeff("min_ship_cr"),
            trade_price_cr: coeff("trade_price_cr"),
            convoy_price_cr: coeff("convoy_price_cr"),
            marine_div: coeff("marine_div").max(1),
            min_marines: coeff("min_marines"),
            weapon_heat_div: coeff("weapon_heat_div").max(1),
            cooling_pct: coeff("cooling_pct"),
            radiator_cooling: coeff("radiator_cooling"),
            plume_per_cell: coeff("plume_per_cell"),
            excess_heat_mult: coeff("excess_heat_mult"),
            hot_link_heat: coeff("hot_link_heat"),
            min_heat: coeff("min_heat"),
            gravity_mult: coeff("gravity_mult"),
            min_gravity: coeff("min_gravity"),
            sensor_base_bp: sensor("base_bp"),
            sensor_bridge_cap: sensor("bridge_cap"),
            sensor_bridge_bp: sensor("bridge_bp"),
            sensor_fc_cap: sensor("fc_cap"),
            sensor_fc_bp: sensor("fc_bp"),
            sensor_pd_cap: sensor("pd_cap"),
            sensor_pd_bp: sensor("pd_bp"),
            sensor_ew_cap_bp: sensor("ew_cap_bp"),
            sensor_survey_bonus_bp: sensor("survey_bonus_bp"),
            sensor_min_sensor_bp: sensor("min_sensor_bp"),
            max_span_rows: data.hull_topologies.placement_rules.max_block_span_rows.max(1),
            max_span_cols: data.hull_topologies.placement_rules.max_block_span_cols.max(1),
            chassis: [
                build_chassis(BlockChassisTier::Small),
                build_chassis(BlockChassisTier::Medium),
                build_chassis(BlockChassisTier::Capital),
                build_chassis(BlockChassisTier::Titan),
            ],
            shell_default_fitout: [
                FitOutKind::default_for_shell_with_data(data, HullShellKind::OpenMegaBay),
                FitOutKind::default_for_shell_with_data(data, HullShellKind::HoneycombCellDeck),
                FitOutKind::default_for_shell_with_data(data, HullShellKind::ArmoredCitadelVault),
                FitOutKind::default_for_shell_with_data(data, HullShellKind::ExteriorApertureBay),
                FitOutKind::default_for_shell_with_data(data, HullShellKind::SternNozzleBay),
            ],
            shell_frame_mass: [
                HullShellKind::OpenMegaBay.frame_mass_units_with_data(data),
                HullShellKind::HoneycombCellDeck.frame_mass_units_with_data(data),
                HullShellKind::ArmoredCitadelVault.frame_mass_units_with_data(data),
                HullShellKind::ExteriorApertureBay.frame_mass_units_with_data(data),
                HullShellKind::SternNozzleBay.frame_mass_units_with_data(data),
            ],
            keel_frame_mass_mult_bp: [
                KeelMaterialTier::StandardSteel.frame_mass_mult_bp_with_data(data),
                KeelMaterialTier::CarbonNanoKeel.frame_mass_mult_bp_with_data(data),
                KeelMaterialTier::InertialGravityMesh.frame_mass_mult_bp_with_data(data),
            ],
            keel_gravity_damping_bp: [
                KeelMaterialTier::StandardSteel.gravity_damping_bp_with_data(data),
                KeelMaterialTier::CarbonNanoKeel.gravity_damping_bp_with_data(data),
                KeelMaterialTier::InertialGravityMesh.gravity_damping_bp_with_data(data),
            ],
            fitout_mass,
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> std::sync::Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<BlindBoxDailyScanParams>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }

    #[inline]
    fn covered_cells_inline(
        &self,
        ch_cfg: &BlindBoxChassisScanCfg,
        blk: &ship_blocks::MacroBlockPlacement,
    ) -> ([u8; 4], usize) {
        let sr = blk.span_rows.max(1);
        let sc = blk.span_cols.max(1);
        if sr > self.max_span_rows || sc > self.max_span_cols {
            return ([blk.anchor_cell, 0, 0, 0], 1);
        }
        if let Some(dc_id) = ch_cfg.deep_core_cell_id {
            if blk.anchor_cell == dc_id {
                return ([blk.anchor_cell, 0, 0, 0], 1);
            }
        }
        let rows = ch_cfg.rows;
        let cols = ch_cfg.cols;
        let grid_cells = rows.saturating_mul(cols);
        if cols == 0 || blk.anchor_cell >= grid_cells {
            return ([blk.anchor_cell, 0, 0, 0], 1);
        }
        let r0 = blk.anchor_cell / cols;
        let c0 = blk.anchor_cell % cols;
        if r0 + sr > rows || c0 + sc > cols {
            return ([blk.anchor_cell, 0, 0, 0], 1);
        }
        let mut buf = [0u8; 4];
        let mut len = 0usize;
        for dr in 0..sr {
            for dc in 0..sc {
                if len < 4 {
                    buf[len] = (r0 + dr) * cols + (c0 + dc);
                    len += 1;
                }
            }
        }
        (buf, len.max(1))
    }
}

fn scan_layout_with_params(
    p: &BlindBoxDailyScanParams,
    layout: &MacroBlockLayout,
    eval: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    ship_and_cargo_value: Milli,
    ew_bonus_bp: u32,
    is_survey_hull: bool,
) -> Contact {
    let ch_cfg = &p.chassis[bb_chassis_idx(layout.chassis)];
    let keel_idx = bb_keel_idx(layout.keel_material);
    let keel_mult_bp = p.keel_frame_mass_mult_bp[keel_idx];
    let mass_scale = ch_cfg.mass_scale;

    let mut point_defense_cells = 0u32;
    let mut honeycomb_cells = 0u32;
    let mut open_megabay_cells = 0u32;
    let mut outer_open_megabay_cells = 0u32;
    let mut citadel_vault_cells = 0u32;
    let mut radiator_wing_cells = 0u32;
    let mut bio_lab_cells = 0u32;
    let mut marine_barracks_cells = 0u32;
    let mut shuttle_hangar_cells = 0u32;
    let mut heavy_turret_cells = 0u32;
    let mut fire_control_cells = 0u32;
    let mut reactor_cells = 0u32;
    let mut torch_cells = 0u32;
    let mut industrial_heat_cells = 0u32;
    let mut bridge_cells = 0u32;

    let mut total_cell_mass_units: i128 = 0;

    for blk in &layout.blocks {
        let (cov_buf, cov_len) = p.covered_cells_inline(ch_cfg, blk);
        let n = cov_len as u32;
        let sh_idx = bb_shell_idx(blk.shell);
        let fo = blk.fitout.unwrap_or(p.shell_default_fitout[sh_idx]);
        let (eq_m, pay_m) = p.fitout_mass[bb_fitout_idx(fo)];
        let frame_m = (p.shell_frame_mass[sh_idx] * keel_mult_bp) / 10_000;
        total_cell_mass_units += (frame_m + eq_m + pay_m) * mass_scale * (n as i128);

        match blk.shell {
            HullShellKind::HoneycombCellDeck => honeycomb_cells += n,
            HullShellKind::OpenMegaBay => {
                open_megabay_cells += n;
                let mut outer_n = 0u32;
                for &cid in &cov_buf[..cov_len] {
                    if (cid as u32) < 64 && (ch_cfg.perimeter_mask & (1u64 << (cid as u32))) != 0 {
                        outer_n += 1;
                    }
                }
                outer_open_megabay_cells += outer_n;
            }
            HullShellKind::ArmoredCitadelVault => citadel_vault_cells += n,
            HullShellKind::ExteriorApertureBay | HullShellKind::SternNozzleBay => {}
        }

        match fo {
            FitOutKind::PointDefenseArray => point_defense_cells += n,
            FitOutKind::ThermalRadiatorWing => radiator_wing_cells += n,
            FitOutKind::FieldHospitalBioLab => bio_lab_cells += n,
            FitOutKind::HeavyMarineBarracks => marine_barracks_cells += n,
            FitOutKind::AssaultShuttleHangar => shuttle_hangar_cells += n,
            FitOutKind::HeavyTurretOrSpinalMount => heavy_turret_cells += n,
            FitOutKind::FireControlSupercomputer => fire_control_cells += n,
            FitOutKind::FusionReactorCore => reactor_cells += n,
            FitOutKind::MagneticTorchEngine => torch_cells += n,
            FitOutKind::ShipboardArmsFactory
            | FitOutKind::ShipboardComponentWorkshop
            | FitOutKind::HeavyOreSolarRefinery => industrial_heat_cells += n,
            FitOutKind::ArmoredCommandBridge => bridge_cells += n,
            FitOutKind::BulkCargoRacks
            | FitOutKind::StarCommercialPromenade
            | FitOutKind::CivilianHabitatCity => {}
        }
    }

    let hot_bulkhead_links = eval.map_or(0, |ev| {
        ev.adjacency_links
            .iter()
            .filter(|l| matches!(l.kind, AdjacencyLinkKind::HabitatHeatDiscomfort))
            .count() as i64
    });
    let raw_heat_flux = eval.map_or(specs.heat_gen_milli.max(0), |ev| {
        ev.base_heat_gen_milli.max(0) + ev.weapon_heat_gen_milli.max(0) / p.weapon_heat_div
    });
    let baffled_cooling = (eval
        .map_or(specs.heat_diss_milli, |ev| ev.heat_diss_milli)
        .max(0)
        * p.cooling_pct)
        / 100
        + (radiator_wing_cells as i64) * (mass_scale as i64) * p.radiator_cooling;
    let unshielded_excess_heat = (raw_heat_flux - baffled_cooling).max(0);
    let plume_base = ((reactor_cells + torch_cells + industrial_heat_cells) as i64)
        * (mass_scale as i64)
        * p.plume_per_cell;
    let thermal_signature_from_blocks = (plume_base
        + unshielded_excess_heat * p.excess_heat_mult
        + hot_bulkhead_links * p.hot_link_heat)
        .max(p.min_heat);

    let raw_grav_mass = eval.map_or(0, |ev| ev.structural.self_gravity_total_load as i128)
        * i128::from(p.gravity_mult)
        + total_cell_mass_units;
    let damped_grav_mass = (raw_grav_mass * p.keel_gravity_damping_bp[keel_idx]) / 10_000;
    let self_gravity_mass_from_blocks =
        damped_grav_mass.clamp(i128::from(p.min_gravity), i64::MAX as i128) as i64;

    let mut sensor_bp = p.sensor_base_bp
        + bridge_cells.min(p.sensor_bridge_cap) * p.sensor_bridge_bp
        + fire_control_cells.min(p.sensor_fc_cap) * p.sensor_fc_bp
        + point_defense_cells.min(p.sensor_pd_cap) * p.sensor_pd_bp
        + ew_bonus_bp.min(p.sensor_ew_cap_bp);
    if is_survey_hull {
        sensor_bp = sensor_bp.saturating_add(p.sensor_survey_bonus_bp);
    }
    let sensor_rating_bp = sensor_bp.clamp(p.sensor_min_sensor_bp, 10_000);
    let empty_corridor_cells = eval.map_or(0, |ev| ev.empty_corridor_cells.len() as u32);
    let max_edge_util_bp = eval.map_or(0, |ev| ev.structural.max_edge_util_bp);
    Contact {
        chassis: layout.chassis,
        ship_and_cargo_value,
        thermal_signature_from_blocks,
        self_gravity_mass_from_blocks,
        sensor_rating_bp,
        point_defense_cells,
        honeycomb_cells,
        open_megabay_cells,
        outer_open_megabay_cells,
        citadel_vault_cells,
        radiator_wing_cells,
        bio_lab_cells,
        marine_barracks_cells,
        shuttle_hangar_cells,
        heavy_turret_cells,
        fire_control_cells,
        empty_corridor_cells,
        max_edge_util_bp,
    }
}

fn scan_layout(
    data: &CompiledV2Data,
    layout: &MacroBlockLayout,
    eval: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    ship_and_cargo_value: Milli,
    ew_bonus_bp: u32,
    is_survey_hull: bool,
) -> Contact {
    let params = BlindBoxDailyScanParams::from_bundle(data, None);
    scan_layout_with_params(
        &params,
        layout,
        eval,
        specs,
        ship_and_cargo_value,
        ew_bonus_bp,
        is_survey_hull,
    )
}

/// Extract live `VesselBlindBoxProfile` for a ship/group in `WorldV2`.
pub fn extract_vessel_blind_box_profile(
    world: &WorldV2,
    primary_ship_id: &str,
    group_ship_ids: &[ShipId],
    extra_cargo_value: Milli,
) -> Option<VesselBlindBoxProfile> {
    let primary_ship = world.assets.ships.get(primary_ship_id)?;
    let (layout, eval) = match ship_blocks::resolve_ship_macro_state(world, primary_ship_id) {
        Some(pair) => pair,
        None => {
            let fb = fallback_layout_for_hull_class(world.data(), primary_ship.specs.hull_class);
            let ev = ship_blocks::evaluate_macro_block_layout_with_data(
                &world.data_arc(),
                world.corps.get(&world.player_corp_id),
                &fb,
            );
            (fb, ev)
        }
    };

    let (total_val, marines, naval_crew, civilians) = group_manifest(
        world,
        primary_ship_id,
        group_ship_ids,
        extra_cargo_value,
        &layout,
    )?;
    Some(build_profile_from_macro_layout_with_data(
        world.data(),
        layout,
        eval,
        total_val,
        primary_ship.specs.ew_power_bp,
        primary_ship.specs.hull_class == HullClass::Survey,
        marines,
        naval_crew,
        civilians,
    ))
}

fn daily_contact_with_params(
    world: &WorldV2,
    scan_params: &BlindBoxDailyScanParams,
    cand: &InTransitCandidate,
) -> Option<Contact> {
    let id = &cand.primary_ship_id;
    let ship = world.assets.ships.get(id)?;
    let bp = || {
        world
            .corps
            .values()
            .find_map(|c| c.blueprints.get(&ship.blueprint_id))
    };
    let fallback;
    let (layout, eval) = if let Some(layout) = world.assets.ship_block_layouts.get(id) {
        (layout, world.assets.ship_block_evals.get(id))
    } else if let Some(b) = bp().filter(|b| b.block_layout.is_some()) {
        (b.block_layout.as_ref()?, b.block_eval.as_ref())
    } else {
        fallback = fallback_layout_for_hull_class(world.data(), ship.specs.hull_class);
        (&fallback, None)
    };
    let (total, ..) = group_manifest_with_params(
        world,
        scan_params,
        id,
        &cand.group_ship_ids,
        cand.extra_cargo_value,
        layout,
    )?;
    Some(scan_layout_with_params(
        scan_params,
        layout,
        eval,
        &ship.specs,
        total,
        ship.specs.ew_power_bp,
        ship.specs.hull_class == HullClass::Survey,
    ))
}

fn group_manifest(
    world: &WorldV2,
    primary_ship_id: &str,
    group_ship_ids: &[ShipId],
    extra_cargo_value: Milli,
    layout: &MacroBlockLayout,
) -> Option<(Milli, i64, i64, i64)> {
    let scan_params = BlindBoxDailyScanParams::from_world(world);
    group_manifest_with_params(
        world,
        &scan_params,
        primary_ship_id,
        group_ship_ids,
        extra_cargo_value,
        layout,
    )
}

fn group_manifest_with_params(
    world: &WorldV2,
    p_cfg: &BlindBoxDailyScanParams,
    primary_ship_id: &str,
    group_ship_ids: &[ShipId],
    extra_cargo_value: Milli,
    layout: &MacroBlockLayout,
) -> Option<(Milli, i64, i64, i64)> {
    let primary_ship = world.assets.ships.get(primary_ship_id)?;
    let mut total_val = extra_cargo_value.max(Milli::ZERO);
    let mut marines: i64 = 0;
    let mut naval_crew: i64 = 0;
    let mut civilians: i64 = 0;

    let single_buf = [primary_ship_id];
    let process_sid = |sid: &str,
                       total_val: &mut Milli,
                       marines: &mut i64,
                       naval_crew: &mut i64,
                       civilians: &mut i64| {
        if let Some(sh) = world.assets.ships.get(sid) {
            *total_val += sh
                .specs
                .estimated_cost
                .max(Milli::from_int(p_cfg.min_ship_cr));
        }
        if let Some(city) = world.assets.space_cities.get(sid) {
            for (res, &qty) in &city.trade_cargo_hold.commodities {
                let p = world
                    .markets
                    .international
                    .prices
                    .get(res)
                    .copied()
                    .unwrap_or(Milli::from_int(p_cfg.trade_price_cr));
                *total_val += Milli(((qty.raw() as i128 * p.raw() as i128) / 1_000) as i64);
            }
        }
        if let Some(cohorts) = world.assets.ship_cohorts.get(sid) {
            for c in cohorts {
                match c.role {
                    ShipCohortRole::Marine => *marines += c.persons,
                    ShipCohortRole::NavalCrew => *naval_crew += c.persons,
                    ShipCohortRole::Civilian | ShipCohortRole::Passenger => {
                        *civilians += c.persons
                    }
                    ShipCohortRole::Prisoner => {}
                }
            }
        }
    };
    if group_ship_ids.is_empty() {
        for &sid in &single_buf {
            process_sid(sid, &mut total_val, &mut marines, &mut naval_crew, &mut civilians);
        }
    } else {
        for sid in group_ship_ids {
            process_sid(
                sid.as_str(),
                &mut total_val,
                &mut marines,
                &mut naval_crew,
                &mut civilians,
            );
        }
    }
    if naval_crew == 0 {
        naval_crew = primary_ship.crew_assigned as i64;
    }
    if marines == 0
        && layout
            .blocks
            .iter()
            .any(|b| b.fitout == Some(FitOutKind::HeavyMarineBarracks))
    {
        marines = (naval_crew / p_cfg.marine_div).max(p_cfg.min_marines);
    }

    Some((total_val, marines, naval_crew, civilians))
}

/// Deterministically compute hidden deep-space blind-box encounter weights from the 5-tuple
/// using an explicit compiled `BlindBoxData` configuration.
pub fn compute_blind_box_weights_with_data(
    profile: &VesselBlindBoxProfile,
    route_remoteness_bp: u32,
    cfg: &sc_v2_data::types::BlindBoxData,
) -> BlindBoxWeightTable {
    let bank = official_base_luts();
    encounter_weights(
        &bank,
        Some(cfg),
        route_remoteness_bp,
        profile.ship_and_cargo_value,
        profile.thermal_signature_from_blocks,
        profile.self_gravity_mass_from_blocks,
        profile.sensor_rating_bp,
    )
}

fn encounter_weights(
    bank: &BakedLutBank,
    overrides: Option<&sc_v2_data::types::BlindBoxData>,
    route_remoteness_bp: u32,
    value: Milli,
    thermal: i64,
    gravity: i64,
    sensor: u32,
) -> BlindBoxWeightTable {
    let daily_cfg = BlindBoxDailyCfg::from_luts(bank);
    encounter_weights_with_cfg(
        &daily_cfg,
        overrides,
        route_remoteness_bp,
        value,
        thermal,
        gravity,
        sensor,
    )
}

fn encounter_weights_with_cfg(
    cfg: &BlindBoxDailyCfg,
    overrides: Option<&sc_v2_data::types::BlindBoxData>,
    route_remoteness_bp: u32,
    value: Milli,
    thermal: i64,
    gravity: i64,
    sensor: u32,
) -> BlindBoxWeightTable {
    let min = overrides.map_or(cfg.min_remoteness_bp, |c| c.min_remoteness_bp);
    if route_remoteness_bp < min {
        return BlindBoxWeightTable {
            safe_passage_weight: cfg.safe_below_min_weight,
            pirate_ambush_weight: 0,
            void_leviathan_weight: 0,
            ancient_derelict_weight: 0,
            radiation_storm_weight: 0,
        };
    }
    let rem = u64::from(route_remoteness_bp.min(10_000));
    let val_cr = value.raw().max(0) as u64 / 1_000;
    let therm = thermal.max(0) as u64;
    let grav = gravity.max(0) as u64;
    let sens = u64::from(sensor).clamp(cfg.min_sensor_bp, 10_000);
    let safe_passage_weight = if let Some(c) = overrides {
        (c.safe_passage_base_weight.max(1) as u64).saturating_mul(cfg.safe_scale_target)
            / cfg.safe_ref_base
    } else {
        cfg.safe_passage_weight_scaled
    };
    let weighted = |raw: u64, lo: u64, hi: u64, base: i64, reference: u64| {
        let scaled = raw.saturating_mul(rem) / 10_000;
        scaled
            .clamp(lo, hi.max(lo))
            .saturating_mul(base.max(0) as u64)
            / reference.max(1)
    };
    let pirate = cfg.pirate_base_term + (val_cr / cfg.pirate_val_div_cr).min(cfg.pirate_val_cap);
    let leviathan = cfg.lev_base_term
        + (therm / cfg.lev_therm_div).min(cfg.lev_therm_cap)
        + (grav / cfg.lev_grav_div).min(cfg.lev_grav_cap);
    let derelict = cfg.der_base_term + (sens * cfg.der_sensor_mult) / 10_000;
    let storm = cfg.storm_base_term + (grav / cfg.storm_grav_div).min(cfg.storm_grav_cap);
    BlindBoxWeightTable {
        safe_passage_weight,
        pirate_ambush_weight: weighted(
            pirate,
            cfg.pirate_min,
            cfg.pirate_max,
            overrides.map_or(cfg.pirate_base_weight, |c| c.pirate_base_weight),
            cfg.pirate_ref_base,
        ),
        void_leviathan_weight: weighted(
            leviathan,
            cfg.lev_min,
            cfg.lev_max,
            overrides.map_or(cfg.leviathan_base_weight, |c| c.leviathan_base_weight),
            cfg.lev_ref_base,
        ),
        ancient_derelict_weight: weighted(
            derelict,
            cfg.der_min,
            cfg.der_max,
            overrides.map_or(cfg.derelict_base_weight, |c| c.derelict_base_weight),
            cfg.der_ref_base,
        ),
        radiation_storm_weight: weighted(
            storm,
            cfg.storm_min,
            cfg.storm_max,
            overrides.map_or(cfg.storm_base_weight, |c| c.storm_base_weight),
            cfg.storm_ref_base,
        ),
    }
}

/// Deterministically compute hidden deep-space blind-box encounter weights from the 5-tuple:
/// `(route_remoteness_bp, ship_and_cargo_value, thermal_signature_from_blocks, self_gravity_mass_from_blocks, sensor_rating_bp)`.
pub fn compute_blind_box_weights(
    profile: &VesselBlindBoxProfile,
    route_remoteness_bp: u32,
) -> BlindBoxWeightTable {
    compute_blind_box_weights_with_data(
        profile,
        route_remoteness_bp,
        &sc_v2_data::types::CompiledV2Data::official_base()
            .world_systems
            .blind_box,
    )
}

/// Evaluate `world/blind_box_and_voyagers.lua::roll_encounter_weights` on the resident `PolicyHost` VM
/// with the full 5-tuple `(route_remoteness_bp, cargo_and_ship_value_cr, thermal_signature_bp, self_gravity_mass, sensor_rating_bp)`.
/// Returns `[safe_weight, pirate_weight, leviathan_weight, derelict_weight, storm_weight]`.
pub fn roll_blind_box_weights_full_with_host(
    host: &mut dyn crate::v2::policy_host::PolicyHost,
    route_remoteness_bp: i64,
    cargo_and_ship_value_cr: i64,
    thermal_signature_bp: i64,
    self_gravity_mass: i64,
    sensor_rating_bp: i64,
) -> Option<[i64; 5]> {
    let ctx = serde_json::json!({
        "route_remoteness_bp": route_remoteness_bp,
        "cargo_and_ship_value_cr": cargo_and_ship_value_cr,
        "thermal_signature_bp": thermal_signature_bp,
        "self_gravity_mass": self_gravity_mass,
        "sensor_rating_bp": sensor_rating_bp,
    });
    let val = host
        .eval_json_policy(
            "world/blind_box_and_voyagers.lua",
            "roll_encounter_weights",
            &ctx,
        )
        .ok()??;
    Some([
        val.get("safe_weight").and_then(|v| v.as_i64())?,
        val.get("pirate_weight").and_then(|v| v.as_i64())?,
        val.get("leviathan_weight").and_then(|v| v.as_i64())?,
        val.get("derelict_weight").and_then(|v| v.as_i64())?,
        val.get("storm_weight").and_then(|v| v.as_i64())?,
    ])
}

/// Evaluate `world/blind_box_and_voyagers.lua::roll_encounter_weights` on the resident `PolicyHost` VM
/// (zero-gravity convenience wrapper preserving existing signature).
pub fn roll_blind_box_weights_with_host(
    host: &mut dyn crate::v2::policy_host::PolicyHost,
    route_remoteness_bp: i64,
    cargo_and_ship_value_cr: i64,
    thermal_signature_bp: i64,
    sensor_rating_bp: i64,
) -> Option<[i64; 5]> {
    roll_blind_box_weights_full_with_host(
        host,
        route_remoteness_bp,
        cargo_and_ship_value_cr,
        thermal_signature_bp,
        0,
        sensor_rating_bp,
    )
}

/// Evaluate `world/blind_box_and_voyagers.lua::choose_ai_anomaly_option` on the resident `PolicyHost` VM
/// and map the returned policy option into an authoritative `BlindBoxTactic`.
pub fn choose_ai_anomaly_option_with_host(
    host: &mut dyn crate::v2::policy_host::PolicyHost,
    fuzzy_hint: &str,
    combat_readiness_bp: i64,
    sensor_rating_bp: i64,
    evasion_speed_bp: i64,
) -> Option<BlindBoxTactic> {
    let ctx = serde_json::json!({
        "fuzzy_hint": fuzzy_hint,
        "combat_readiness_bp": combat_readiness_bp,
        "sensor_rating_bp": sensor_rating_bp,
        "evasion_speed_bp": evasion_speed_bp,
    });
    let val = host
        .eval_json_policy(
            "world/blind_box_and_voyagers.lua",
            "choose_ai_anomaly_option",
            &ctx,
        )
        .ok()??;
    let opt = val.get("option").and_then(|v| v.as_str())?;
    match opt {
        "engage_and_board" | "salvage_and_sample" => Some(BlindBoxTactic::InvestigateAndEngage),
        "evade_full_burn" => Some(BlindBoxTactic::EvasiveDetour),
        "shield_brace" | "cautious_scan" => Some(BlindBoxTactic::SealBulkheadsAndBrace),
        other => BlindBoxTactic::parse_str(other).ok(),
    }
}

/// Build fuzzy sensor pre-warning text from `sensor_rating_bp` WITHOUT revealing the exact hidden archetype.
pub fn synthesize_fuzzy_sensor_warning(
    archetype: BlindBoxArchetype,
    sensor_rating_bp: u32,
    thermal_sig: i64,
    gravity_sig: i64,
) -> (String, String, String) {
    synthesize_fuzzy_sensor_warning_with_luts(
        &official_base_luts(),
        archetype,
        sensor_rating_bp,
        thermal_sig,
        gravity_sig,
    )
}
fn synthesize_fuzzy_sensor_warning_with_luts(
    bank: &BakedLutBank,
    archetype: BlindBoxArchetype,
    sensor_rating_bp: u32,
    thermal_sig: i64,
    gravity_sig: i64,
) -> (String, String, String) {
    synthesize_fuzzy_sensor_warning_with_thresholds(
        bank.rule_i64("/blind_box_daily/detour_high_sensor_bp", 0) as u32,
        bank.rule_i64("/blind_box_daily/detour_mid_sensor_bp", 0) as u32,
        archetype,
        sensor_rating_bp,
        thermal_sig,
        gravity_sig,
    )
}

fn synthesize_fuzzy_sensor_warning_with_thresholds(
    high_sensor_bp: u32,
    mid_sensor_bp: u32,
    archetype: BlindBoxArchetype,
    sensor_rating_bp: u32,
    thermal_sig: i64,
    gravity_sig: i64,
) -> (String, String, String) {
    if sensor_rating_bp >= high_sensor_bp {
        // High-precision FireControlSupercomputer / Survey array: narrowed dual-hypothesis fuzzy signature
        let (title, hint) = match archetype {
            BlindBoxArchetype::PirateBoardingAmbush => (
                "疑似异常民用应答机与隐蔽接舷推进尾迹".to_string(),
                "超算火控阵列识别出前方求救商船存在超标质量惯性与多组冷气突击艇待发特征，高度疑似伪装伏击，亦可能为受创武装残骸。".to_string(),
            ),
            BlindBoxArchetype::VoidLeviathanImpact => (
                "超巨型趋热/趋引力深空活体引力波回波".to_string(),
                format!(
                    "深空阵列捕捉到正朝本舰热辐射({})与自引力井({})高速收拢的巨型生物晶格引力源，极可能引发高剪切撞击或引力湍流！",
                    thermal_sig, gravity_sig
                ),
            ),
            BlindBoxArchetype::AncientDerelictGhostArk => (
                "远古超导金属巨构漂流冷回波".to_string(),
                "高灵敏传感器在航道侧翼解析出非现代制式的巨型金属龙骨反射面与微弱残余信号，疑似远古幽灵残骸或寂静伏击点。".to_string(),
            ),
            BlindBoxArchetype::ExoticRadiationGravityStorm => (
                "剧烈异星高能粒子锋面与引力剪切带".to_string(),
                "前方深空扇区出现强伽马辐射跃升与空间曲率梯度畸变，预计对无装甲遮蔽的通高巨舱与散热干线构成严峻考验。".to_string(),
            ),
        };
        (
            title,
            hint,
            "高分辨火控传感锁定 (双假设模糊研判)".to_string(),
        )
    } else if sensor_rating_bp >= mid_sensor_bp {
        // Standard naval bridge sensor: broad category hint
        let (title, hint) = match archetype {
            BlindBoxArchetype::PirateBoardingAmbush
            | BlindBoxArchetype::AncientDerelictGhostArk => (
                "深空航道侧翼不明舰体质量回波".to_string(),
                "常规舰桥雷达探测到低热信号金属质量体接近航线，信噪比不足以区分失联漂流巨舰残骸与隐蔽伪装袭击者。".to_string(),
            ),
            BlindBoxArchetype::VoidLeviathanImpact
            | BlindBoxArchetype::ExoticRadiationGravityStorm => (
                "深空高能引力畸变与异常辐射回波".to_string(),
                format!(
                    "传感器告警前方出现与本舰热源({})/引力场({})耦合的剧烈能量锋面，无法确认系深空巨兽抑或引力风暴。",
                    thermal_sig, gravity_sig
                ),
            ),
        };
        (title, hint, "标准深空雷达预警 (粗粒度波段特征)".to_string())
    } else {
        (
            "高噪深空未知高危异常接触".to_string(),
            "基础导航传感器仅检出前方跃迁航段存在强烈未知回波，具体威胁性质完全处于深空迷雾中，建议审慎抉择变轨绕行或封舱戒备。".to_string(),
            "低信噪模糊预警 (威胁类别未知)".to_string(),
        )
    }
}

// ============================= 3. Daily Deep-Space Transit Scanner =============================

struct InTransitCandidate {
    carrier_key: String,
    carrier: TransitCarrierRef,
    owner: OwnerId,
    primary_ship_id: ShipId,
    primary_ship_name: String,
    group_ship_ids: Vec<ShipId>,
    from_sys: SystemId,
    to_sys: SystemId,
    extra_cargo_value: Milli,
}

fn collect_in_transit_candidates(
    world: &WorldV2,
    convoy_fallback_price: Milli,
) -> Vec<InTransitCandidate> {
    let mut out = Vec::new();

    // 1. Polity Fleets in inter-system transit (`travel_days_left > 0` and `!route.is_empty()`)
    for (pid, pol) in &world.polities {
        if pol.defeated {
            continue;
        }
        for (fid, flt) in &pol.fleets {
            if flt.travel_days_left == 0 || flt.route.is_empty() || flt.ship_ids.is_empty() {
                continue;
            }
            let next_sys = flt.route[0].clone();
            // Pick largest/flagship hull in the fleet as primary topology target
            let primary_sid = flt
                .ship_ids
                .iter()
                .filter_map(|sid| world.assets.ships.get(sid))
                .filter(|sh| sh.hp_milli > 0)
                .max_by(|a, b| {
                    a.specs
                        .hull_class
                        .command_size_with_data(world.data())
                        .cmp(&b.specs.hull_class.command_size_with_data(world.data()))
                        .then_with(|| a.specs.max_hp_milli.cmp(&b.specs.max_hp_milli))
                        .then_with(|| b.id.cmp(&a.id))
                })
                .map(|s| (s.id.clone(), s.name.clone()));
            let Some((psid, psname)) = primary_sid else {
                continue;
            };
            out.push(InTransitCandidate {
                carrier_key: format!("fleet:{pid}:{fid}"),
                carrier: TransitCarrierRef::PolityFleet {
                    polity_id: pid.clone(),
                    fleet_id: fid.clone(),
                },
                owner: OwnerId::Polity(pid.clone()),
                primary_ship_id: psid,
                primary_ship_name: psname,
                group_ship_ids: flt.ship_ids.clone(),
                from_sys: flt.system_id.clone(),
                to_sys: next_sys,
                extra_cargo_value: Milli::ZERO,
            });
        }
    }

    // 2. Corporate Inter-System Expedition / Freighter Convoys (`ship_id.is_some()` & `days_left > 0`)
    for (cid, corp) in &world.corps {
        for cv in &corp.convoys {
            if cv.days_left == 0 {
                continue;
            }
            let Some(ref sid) = cv.ship_id else {
                continue;
            };
            let Some(sh) = world.assets.ships.get(sid) else {
                continue;
            };
            if sh.hp_milli <= 0 {
                continue;
            }
            let unit_p = world
                .markets
                .international
                .prices
                .get(&cv.item.item_id)
                .copied()
                .unwrap_or(convoy_fallback_price);
            let cargo_val =
                Milli(((cv.quantity.raw() as i128 * unit_p.raw() as i128) / 1_000) as i64);
            out.push(InTransitCandidate {
                carrier_key: format!("convoy:{cid}:{}", cv.id),
                carrier: TransitCarrierRef::CorpConvoy {
                    corp_id: cid.clone(),
                    convoy_id: cv.id.clone(),
                },
                owner: OwnerId::Corp(cid.clone()),
                primary_ship_id: sid.clone(),
                primary_ship_name: sh.name.clone(),
                group_ship_ids: vec![sid.clone()],
                from_sys: cv.from_system_id.clone(),
                to_sys: cv.to_system_id.clone(),
                extra_cargo_value: cargo_val,
            });
        }
    }

    // 3. Chartered Voyager House Arks in deep-space transit
    for (hid, rec) in &world.governance.voyager_book.charters {
        if rec.travel_days_left == 0 {
            continue;
        }
        if let crate::v2::voyagers::VoyageCharterStage::Operating {
            ref flagship_id,
            ref current_system_id,
            ref dest_system_id,
            ref cargo_lots_avg_cost,
            ..
        } = rec.state
        {
            let Some(sh) = world.assets.ships.get(flagship_id) else {
                continue;
            };
            if sh.hp_milli <= 0 {
                continue;
            }
            let cargo_val = cargo_lots_avg_cost
                .values()
                .fold(Milli::ZERO, |acc, l| acc + l.total_cost_basis);
            out.push(InTransitCandidate {
                carrier_key: format!("voyager:{hid}"),
                carrier: TransitCarrierRef::VoyagerArk {
                    polity_id: rec.polity_id.clone(),
                    house_id: hid.clone(),
                },
                owner: OwnerId::NobleHouse(hid.clone()),
                primary_ship_id: flagship_id.clone(),
                primary_ship_name: sh.name.clone(),
                group_ship_ids: vec![flagship_id.clone()],
                from_sys: current_system_id.clone(),
                to_sys: dest_system_id.clone(),
                extra_cargo_value: cargo_val,
            });
        }
    }

    // 4. Neutral Armed NomadGuild Mega-Merchant Fleets in deep-space transit
    for (gid, g) in &world.governance.voyager_book.nomad_guilds {
        if g.travel_days_left == 0 || g.ship_ids.is_empty() {
            continue;
        }
        let Some(first_sid) = g
            .ship_ids
            .iter()
            .find(|sid| world.assets.ships.get(*sid).is_some_and(|s| s.hp_milli > 0))
            .cloned()
        else {
            continue;
        };
        let sname = world.assets.ships[&first_sid].name.clone();
        let cargo_val = g
            .cargo_lots_avg_cost
            .values()
            .fold(Milli::ZERO, |acc, l| acc + l.total_cost_basis);
        out.push(InTransitCandidate {
            carrier_key: format!("nomad:{gid}"),
            carrier: TransitCarrierRef::NomadArk {
                guild_id: gid.clone(),
            },
            owner: OwnerId::NpcEco(gid.clone()),
            primary_ship_id: first_sid,
            primary_ship_name: sname,
            group_ship_ids: g.ship_ids.clone(),
            from_sys: g.current_system_id.clone(),
            to_sys: g.dest_system_id.clone(),
            extra_cargo_value: cargo_val,
        });
    }

    out
}

fn is_human_controlled_owner(world: &WorldV2, owner: &OwnerId) -> bool {
    match owner {
        OwnerId::Polity(pid) => world
            .polities
            .get(pid)
            .is_some_and(|p| matches!(p.controller, ControllerKind::Human { .. })),
        OwnerId::Corp(cid) => world
            .corps
            .get(cid)
            .is_some_and(|c| matches!(c.controller, ControllerKind::Human { .. })),
        OwnerId::NobleHouse(hid) => world
            .governance
            .voyager_book
            .charters
            .get(hid)
            .and_then(|r| world.polities.get(&r.polity_id))
            .is_some_and(|p| matches!(p.controller, ControllerKind::Human { .. })),
        _ => false,
    }
}

fn choose_ai_default_tactic(
    world: &WorldV2,
    anom: &PendingBlindBoxAnomaly,
) -> Result<BlindBoxTactic, CoreError> {
    let Some(profile) = extract_vessel_blind_box_profile(
        world,
        &anom.primary_ship_id,
        &anom.group_ship_ids,
        Milli::ZERO,
    ) else {
        return Ok(BlindBoxTactic::SealBulkheadsAndBrace);
    };
    let need_fuel = u32::from(anom.detour_extra_fuel_bp).saturating_add(
        world
            .luts()
            .rule_i64("/blind_box_daily/ai_fuel_margin_bp", 0) as u32,
    );
    let fuel_ok = !anom.group_ship_ids.is_empty()
        && anom.group_ship_ids.iter().all(|sid| {
            world
                .assets
                .ships
                .get(sid)
                .is_none_or(|s| s.hp_milli <= 0 || s.fuel_ratio_bp > need_fuel)
        })
        && world
            .assets
            .ships
            .get(&anom.primary_ship_id)
            .is_some_and(|s| s.fuel_ratio_bp > need_fuel);

    // No hidden encounter kind enters the choice.
    let out = eval_world_lua_policy(
        world,
        "world/blind_box_and_voyagers.lua",
        "choose_ai_anomaly_option",
        &json!({
            "has_vessel_profile": true,
            "fuel_ok": fuel_ok,
            "heavy_turret_cells": profile.heavy_turret_cells,
            "point_defense_cells": profile.point_defense_cells,
            "max_edge_util_bp": profile.max_edge_util_bp,
            "bio_lab_cells": profile.bio_lab_cells,
            "outer_open_megabay_cells": profile.outer_open_megabay_cells
        }),
    )?;
    BlindBoxTactic::parse_str(out["option"].as_str().unwrap_or_default())
}

/// Resolve unattended contacts at the policy boundary before voyager accounting and R&D.
pub(super) fn settle_automatic_anomalies(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let ids: Vec<_> = world
        .contracts
        .blind_box_book
        .pending_anomalies
        .values()
        .filter(|a| !is_human_controlled_owner(world, &a.owner) || world.clock.day >= a.expires_day)
        .map(|a| a.id.clone())
        .collect();
    for id in ids {
        let tactic = choose_ai_default_tactic(
            world,
            &world.contracts.blind_box_book.pending_anomalies[&id],
        )?;
        let msg = execute_resolve_blind_box_anomaly_internal(world, &id, tactic, true)?;
        if !msg.is_empty() {
            notes.push(msg);
        }
    }
    Ok(notes)
}

/// Scan routes and emit bounded decision windows using only frozen facts and baked rules.
pub fn step_blind_box_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let daily_cfg = BlindBoxDailyCfg::from_world(world);
    let scan_params = BlindBoxDailyScanParams::from_world(world);
    let min_remoteness_bp = daily_cfg.min_remoteness_bp;
    let decision_days = daily_cfg.decision_days;
    let cooldown_days = daily_cfg.cooldown_days;
    let active_pending_ships: BTreeSet<String> = world
        .contracts
        .blind_box_book
        .pending_anomalies
        .values()
        .map(|a| a.primary_ship_id.clone())
        .collect();

    let candidates =
        collect_in_transit_candidates(world, Milli::from_int(scan_params.convoy_price_cr));
    for cand in candidates {
        if active_pending_ships.contains(&cand.primary_ship_id) {
            continue;
        }
        if world
            .contracts
            .blind_box_book
            .vessel_cooldown_until_day
            .get(&cand.carrier_key)
            .is_some_and(|&until| now_day < until)
        {
            continue;
        }

        let remoteness_bp =
            compute_route_remoteness_bp_with_cfg(world, &daily_cfg, &cand.from_sys, &cand.to_sys);
        if remoteness_bp < min_remoteness_bp {
            continue;
        }
        let Some(profile) = daily_contact_with_params(world, &scan_params, &cand) else {
            continue;
        };
        let weights = encounter_weights_with_cfg(
            &daily_cfg,
            None,
            remoteness_bp,
            profile.ship_and_cargo_value,
            profile.thermal_signature_from_blocks,
            profile.self_gravity_mass_from_blocks,
            profile.sensor_rating_bp,
        );
        let total_w = weights.total_weight();
        if total_w == 0 || weights.non_safe_weight() == 0 {
            continue;
        }

        let salt = fnv1a64(
            format!(
                "{}:{}:{}:{}",
                cand.carrier_key, cand.from_sys, cand.to_sys, now_day
            )
            .as_bytes(),
        );
        let mut rng = DetRng::from_parts(&world.rng_secret, "v2_blind_box_roll", salt);
        let roll = rng.next_u64() % total_w;
        if roll < weights.safe_passage_weight {
            continue;
        }

        let mut cursor = weights.safe_passage_weight;
        let archetype = if roll < cursor + weights.pirate_ambush_weight {
            BlindBoxArchetype::PirateBoardingAmbush
        } else {
            cursor += weights.pirate_ambush_weight;
            if roll < cursor + weights.void_leviathan_weight {
                BlindBoxArchetype::VoidLeviathanImpact
            } else {
                cursor += weights.void_leviathan_weight;
                if roll < cursor + weights.ancient_derelict_weight {
                    BlindBoxArchetype::AncientDerelictGhostArk
                } else {
                    BlindBoxArchetype::ExoticRadiationGravityStorm
                }
            }
        };

        let anom_id = world.ids.alloc("bbx");
        let (fuzzy_title, fuzzy_hint, conf_band) = synthesize_fuzzy_sensor_warning_with_thresholds(
            daily_cfg.detour_high_sensor_bp as u32,
            daily_cfg.detour_mid_sensor_bp,
            archetype,
            profile.sensor_rating_bp,
            profile.thermal_signature_from_blocks,
            profile.self_gravity_mass_from_blocks,
        );
        // Larger/slower ships spend slightly less fuel % on high-Isp torch vector detour
        let detour_extra_fuel_bp = match profile.chassis {
            BlockChassisTier::Small => daily_cfg.detour_small_fuel_bp,
            BlockChassisTier::Medium => daily_cfg.detour_medium_fuel_bp,
            BlockChassisTier::Capital => daily_cfg.detour_capital_fuel_bp,
            BlockChassisTier::Titan => daily_cfg.detour_titan_fuel_bp,
        };
        let detour_extra_days =
            if i64::from(profile.sensor_rating_bp) >= daily_cfg.detour_high_sensor_bp {
                daily_cfg.detour_high_sensor_days
            } else {
                daily_cfg.detour_low_sensor_days
            };

        let pending = PendingBlindBoxAnomaly {
            id: anom_id.clone(),
            carrier: cand.carrier,
            owner: cand.owner.clone(),
            primary_ship_id: cand.primary_ship_id.clone(),
            primary_ship_name: cand.primary_ship_name.clone(),
            group_ship_ids: cand.group_ship_ids,
            from_system_id: cand.from_sys.clone(),
            to_system_id: cand.to_sys.clone(),
            route_remoteness_bp: remoteness_bp,
            ship_and_cargo_value: profile.ship_and_cargo_value,
            thermal_signature_from_blocks: profile.thermal_signature_from_blocks,
            self_gravity_mass_from_blocks: profile.self_gravity_mass_from_blocks,
            sensor_rating_bp: profile.sensor_rating_bp,
            fuzzy_signature_title_zh: fuzzy_title.clone(),
            fuzzy_sensor_hint_zh: fuzzy_hint,
            confidence_band_zh: conf_band,
            detour_extra_fuel_bp,
            detour_extra_days,
            detected_day: now_day,
            expires_day: now_day.saturating_add(decision_days),
            hidden_archetype: archetype,
        };

        world
            .contracts
            .blind_box_book
            .vessel_cooldown_until_day
            .insert(cand.carrier_key, now_day.saturating_add(cooldown_days));
        world.contracts.blind_box_book.total_encounters_triggered += 1;
        world
            .contracts
            .blind_box_book
            .pending_anomalies
            .insert(anom_id.clone(), pending);

        let is_player_relevant = matches!(
            &cand.owner,
            OwnerId::Polity(pid) if pid == &world.player_polity_id
        ) || matches!(
            &cand.owner,
            OwnerId::Corp(cid) if cid == &world.player_corp_id
        ) || matches!(
            &cand.owner,
            OwnerId::NobleHouse(hid)
                if world
                    .governance
                    .voyager_book
                    .charters
                    .get(hid)
                    .is_some_and(|r| r.polity_id == world.player_polity_id)
        );

        if is_player_relevant {
            let from_name = world
                .galaxy
                .systems
                .get(&cand.from_sys)
                .map(|s| s.name.as_str())
                .unwrap_or(&cand.from_sys);
            let to_name = world
                .galaxy
                .systems
                .get(&cand.to_sys)
                .map(|s| s.name.as_str())
                .unwrap_or(&cand.to_sys);
            // Emitting `【深空奇遇】` triggers Phase-0 smart keyframe clock auto-slowdown to 1×!
            notes.push(format!(
                "【深空奇遇】「{}」在偏远深空航段（{} → {}，偏远度 {}.{}%）探测到模糊前兆【{}】（传感器 {}.{}%，预警编号 `{}`）——请选择「抵近勘测与迎击」「全推力变轨绕行」或「全舰封舱抗冲击通过」！",
                cand.primary_ship_name,
                from_name,
                to_name,
                remoteness_bp / 100,
                (remoteness_bp % 100) / 10,
                fuzzy_title,
                profile.sensor_rating_bp / 100,
                (profile.sensor_rating_bp % 100) / 10,
                anom_id,
            ));
        }
    }

    Ok(notes)
}

// ============================= 4. Topology-Based Encounter Resolution =============================

fn seat_owns_blind_box_item(world: &WorldV2, seat: &Seat, owner: &OwnerId) -> bool {
    match (seat, owner) {
        (Seat::System, _) => true,
        (Seat::Lord { polity_id }, OwnerId::Polity(pid)) => polity_id == pid,
        (Seat::Lord { polity_id }, OwnerId::NobleHouse(hid)) => world
            .governance
            .voyager_book
            .charters
            .get(hid)
            .is_some_and(|r| &r.polity_id == polity_id),
        (Seat::Corp { corp_id }, OwnerId::Corp(cid)) => corp_id == cid,
        _ => false,
    }
}

fn owner_account_for(owner: &OwnerId) -> Option<AccountId> {
    match owner {
        OwnerId::Polity(pid) => Some(AccountId::Polity(pid.clone())),
        OwnerId::Corp(cid) => Some(AccountId::Corp(cid.clone())),
        OwnerId::NobleHouse(hid) => Some(AccountId::NobleHouse(hid.clone())),
        OwnerId::NpcEco(nid) => Some(AccountId::NpcEco(nid.clone())),
        OwnerId::Market(_) | OwnerId::InternationalMarket => None,
    }
}

fn deposit_stock_target_for_owner(
    world: &WorldV2,
    owner: &OwnerId,
    fallback_sys: &str,
) -> (OwnerId, LocationId) {
    match owner {
        OwnerId::Polity(pid) => {
            let cap_sys = world
                .polities
                .get(pid)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_else(|| fallback_sys.to_string());
            (OwnerId::Market(pid.clone()), LocationId::System(cap_sys))
        }
        OwnerId::Corp(cid) => {
            let hq_sys = world
                .corps
                .get(cid)
                .map(|c| c.hq_system_id.clone())
                .unwrap_or_else(|| fallback_sys.to_string());
            (OwnerId::Corp(cid.clone()), LocationId::System(hq_sys))
        }
        OwnerId::NobleHouse(hid) => (
            OwnerId::NobleHouse(hid.clone()),
            LocationId::System(fallback_sys.to_string()),
        ),
        OwnerId::NpcEco(nid) => (
            OwnerId::NpcEco(nid.clone()),
            LocationId::System(fallback_sys.to_string()),
        ),
        OwnerId::Market(pid) => (
            OwnerId::Market(pid.clone()),
            LocationId::System(fallback_sys.to_string()),
        ),
        OwnerId::InternationalMarket => (
            OwnerId::InternationalMarket,
            LocationId::System(fallback_sys.to_string()),
        ),
    }
}

fn apply_detour_transit_delay_and_fuel(
    world: &mut WorldV2,
    anom: &PendingBlindBoxAnomaly,
) -> Result<(), CoreError> {
    let need_fuel = u32::from(anom.detour_extra_fuel_bp);
    for sid in &anom.group_ship_ids {
        if let Some(sh) = world.assets.ships.get(sid) {
            if sh.hp_milli > 0 && sh.fuel_ratio_bp < need_fuel {
                return Err(CoreError::InvalidAction(format!(
                    "舰船「{}」剩余推进工质不足（当前 {}.{}%，变轨绕行需 {}.{}%），请选择封舱抗冲击或正面迎击",
                    sh.name,
                    sh.fuel_ratio_bp / 100,
                    (sh.fuel_ratio_bp % 100) / 10,
                    need_fuel / 100,
                    (need_fuel % 100) / 10,
                )));
            }
        }
    }

    for sid in &anom.group_ship_ids {
        if let Some(sh) = world.assets.ships.get_mut(sid) {
            if sh.hp_milli > 0 {
                sh.fuel_ratio_bp = sh.fuel_ratio_bp.saturating_sub(need_fuel);
                let dv_burn =
                    ((sh.specs.delta_v_milli as i128 * need_fuel as i128) / 10_000) as i64;
                sh.remaining_dv_milli = (sh.remaining_dv_milli - dv_burn).max(0);
            }
        }
    }

    match &anom.carrier {
        TransitCarrierRef::PolityFleet {
            polity_id,
            fleet_id,
        } => {
            if let Some(flt) = world
                .polities
                .get_mut(polity_id)
                .and_then(|p| p.fleets.get_mut(fleet_id))
            {
                if flt.travel_days_left > 0 {
                    flt.travel_days_left =
                        flt.travel_days_left.saturating_add(anom.detour_extra_days);
                }
            }
        }
        TransitCarrierRef::CorpConvoy { corp_id, convoy_id } => {
            if let Some(cv) = world
                .corps
                .get_mut(corp_id)
                .and_then(|c| c.convoys.iter_mut().find(|x| &x.id == convoy_id))
            {
                if cv.days_left > 0 {
                    cv.days_left = cv.days_left.saturating_add(anom.detour_extra_days);
                }
            }
        }
        TransitCarrierRef::VoyagerArk { house_id, .. } => {
            if let Some(rec) = world.governance.voyager_book.charters.get_mut(house_id) {
                if rec.travel_days_left > 0 {
                    rec.travel_days_left =
                        rec.travel_days_left.saturating_add(anom.detour_extra_days);
                }
            }
        }
        TransitCarrierRef::NomadArk { guild_id } => {
            if let Some(g) = world.governance.voyager_book.nomad_guilds.get_mut(guild_id) {
                if g.travel_days_left > 0 {
                    g.travel_days_left = g.travel_days_left.saturating_add(anom.detour_extra_days);
                }
            }
        }
    }

    Ok(())
}

/// Apply non-lethal hull damage (`hp_milli` clamped to `>= 1` so ships limp home with intact cohort conservation)
/// and apply conserved casualties back to exact `origin_planet` pools via `apply_cohort_casualties_by_origin`.
fn apply_hull_damage_and_conserved_casualties(
    world: &mut WorldV2,
    ship_id: &str,
    damage_bp: u32,
    raw_casualties: i64,
    max_survivable_casualty_pct: i64,
) -> Result<(i64, i64), CoreError> {
    let mut hp_lost: i64 = 0;
    if damage_bp > 0 {
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            let loss =
                ((sh.specs.max_hp_milli as i128 * damage_bp.min(10_000) as i128) / 10_000) as i64;
            let next_hp = (sh.hp_milli - loss).max(1);
            hp_lost = (sh.hp_milli - next_hp).max(0);
            sh.hp_milli = next_hp;
        }
    }

    let mut actual_casualties: i64 = 0;
    if raw_casualties > 0 && world.assets.ship_cohorts.contains_key(ship_id) {
        let total_onboard = ship_cohorts::total_shipboard_persons(world, ship_id);
        // Never wipe out the operating watch crew in a survivable blind-box hazard
        let max_survivable_loss = (total_onboard * max_survivable_casualty_pct.clamp(0, 100)) / 100;
        let capped = raw_casualties.min(max_survivable_loss).max(0);
        if capped > 0 {
            let lost_map = ship_cohorts::apply_cohort_casualties_by_origin(world, ship_id, capped)?;
            actual_casualties = lost_map.values().sum();
        }
    }
    Ok((hp_lost, actual_casualties))
}

fn mint_relic_sample(
    world: &mut WorldV2,
    kind: RelicSampleKind,
    owner: &OwnerId,
    ship_id: &str,
    ship_name: &str,
    sys_id: &str,
    bio_lab_catalyzed: bool,
    bonus_work: Milli,
) -> BlindBoxRelicSample {
    let sample_id = world.ids.alloc("relic");
    let sample = BlindBoxRelicSample {
        id: sample_id.clone(),
        kind,
        owner: owner.clone(),
        source_ship_id: ship_id.to_string(),
        source_ship_name: ship_name.to_string(),
        system_id: sys_id.to_string(),
        acquired_day: world.clock.day,
        rd_work_bonus: bonus_work,
        bio_lab_catalyzed,
        redeemed: false,
        redeemed_day: None,
        redeemed_frontier: None,
    };
    world.contracts.blind_box_book.total_relics_harvested += 1;
    world
        .contracts
        .blind_box_book
        .relic_samples
        .insert(sample_id, sample.clone());
    sample
}

/// Authoritative command handler for `SeatCommand::ResolveBlindBoxAnomaly`.
pub fn resolve_blind_box_anomaly(
    world: &mut WorldV2,
    seat: &Seat,
    anomaly_id: &str,
    tactic_str: &str,
) -> Result<String, CoreError> {
    let tactic = BlindBoxTactic::parse_str(tactic_str)?;
    let anom = world
        .contracts
        .blind_box_book
        .pending_anomalies
        .get(anomaly_id)
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到待处置的深空盲盒预警: {anomaly_id}"))
        })?;
    if !seat_owns_blind_box_item(world, seat, &anom.owner) {
        return Err(CoreError::InvalidAction(
            "无权处置其他势力或企业的深空盲盒预警".into(),
        ));
    }
    if world.clock.day >= anom.expires_day {
        return Err(CoreError::InvalidAction(
            "深空奇遇战术决策窗口已关闭".into(),
        ));
    }
    execute_resolve_blind_box_anomaly_internal(world, anomaly_id, tactic, false)
}

#[derive(Deserialize)]
struct AnomalyOutcome {
    outcome_tag: String,
    post_impact_util_bp: u32,
    damage_bp: u32,
    max_survivable_casualty_pct: i64,
    raw_casualties: i64,
    bounty_milli: i64,
    raid_loss_bp: i64,
    raid_loss_cap_milli: i64,
    physical_loot: Vec<(String, i64)>,
    relic_kind: String,
    relic_work_milli: i64,
    bio_lab_catalyzed: bool,
}

fn anomaly_outcome(
    world: &WorldV2,
    prof: &VesselBlindBoxProfile,
    archetype: BlindBoxArchetype,
    tactic: BlindBoxTactic,
) -> Result<AnomalyOutcome, CoreError> {
    let mut out = eval_world_lua_policy(
        world,
        "world/blind_box_and_voyagers.lua",
        "resolve_anomaly_outcome",
        &json!({
            "archetype": archetype.as_str(),
            "brace_mode": tactic==BlindBoxTactic::SealBulkheadsAndBrace,
            "chassis": prof.layout.chassis.as_str(),
            "keel_material": prof.keel_material.as_str(),
            "reinforce_steel_girders": prof.reinforce_steel_girders,
            "point_defense_cells": prof.point_defense_cells,
            "honeycomb_cells": prof.honeycomb_cells,
            "open_megabay_cells": prof.open_megabay_cells,
            "outer_open_megabay_cells": prof.outer_open_megabay_cells,
            "citadel_vault_cells": prof.citadel_vault_cells,
            "radiator_wing_cells": prof.radiator_wing_cells,
            "bio_lab_cells": prof.bio_lab_cells,
            "marine_barracks_cells": prof.marine_barracks_cells,
            "shuttle_hangar_cells": prof.shuttle_hangar_cells,
            "heavy_turret_cells": prof.heavy_turret_cells,
            "fire_control_cells": prof.fire_control_cells,
            "empty_corridor_cells": prof.empty_corridor_cells,
            "max_edge_util_bp": prof.max_edge_util_bp,
            "embarked_marines": prof.embarked_marines,
            "embarked_naval_crew": prof.embarked_naval_crew,
            "embarked_civilians": prof.embarked_civilians
        }),
    )?;
    // An empty Lua table is decoded as an object by the VM.
    if out["physical_loot"]
        .as_object()
        .is_some_and(|v| v.is_empty())
    {
        out["physical_loot"] = json!([]);
    }
    serde_json::from_value(out)
        .map_err(|e| CoreError::InvalidAction(format!("深空奇遇结算无效: {e}")))
}

fn execute_resolve_blind_box_anomaly_internal(
    world: &mut WorldV2,
    anomaly_id: &str,
    tactic: BlindBoxTactic,
    is_auto_timeout: bool,
) -> Result<String, CoreError> {
    let anom = world
        .contracts
        .blind_box_book
        .pending_anomalies
        .get(anomaly_id)
        .cloned()
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到待处置的深空盲盒预警: {anomaly_id}"))
        })?;

    // Validate detour fuel BEFORE removing pending anomaly so failed detour commands leave anomaly intact!
    if tactic == BlindBoxTactic::EvasiveDetour {
        apply_detour_transit_delay_and_fuel(world, &anom)?;
    }

    let now_day = world.clock.day;
    let profile = extract_vessel_blind_box_profile(
        world,
        &anom.primary_ship_id,
        &anom.group_ship_ids,
        Milli::ZERO,
    );

    if tactic == BlindBoxTactic::EvasiveDetour {
        world
            .contracts
            .blind_box_book
            .pending_anomalies
            .remove(anomaly_id);
        world.contracts.blind_box_book.total_detours_taken += 1;
        let max_util = profile.as_ref().map_or(0, |p| p.max_edge_util_bp);
        let summary = format!(
            "【深空变轨规避】「{}」消耗 +{}.{}% 推进工质、延后 +{} 日大角度变轨绕开深空盲盒险区，全舰零损伤平安通行。",
            anom.primary_ship_name,
            anom.detour_extra_fuel_bp / 100,
            (anom.detour_extra_fuel_bp % 100) / 10,
            anom.detour_extra_days,
        );
        push_resolved_report(
            world,
            ResolvedBlindBoxReport {
                anomaly_id: anom.id,
                day: now_day,
                owner: anom.owner,
                primary_ship_id: anom.primary_ship_id,
                primary_ship_name: anom.primary_ship_name,
                from_system_id: anom.from_system_id,
                to_system_id: anom.to_system_id,
                archetype: anom.hidden_archetype,
                tactic,
                max_edge_util_bp: max_util,
                post_impact_edge_util_bp: max_util,
                hull_damage_milli: 0,
                casualties_persons: 0,
                bounty_cash_awarded: Milli::ZERO,
                physical_loot_awarded: BTreeMap::new(),
                relic_sample_dropped: None,
                topology_highlights_zh: vec![
                    "传感器提前预警锁定异常边界，主火炬变轨机动成功避开直接接触".into(),
                ],
                summary_zh: summary.clone(),
            },
        );
        return Ok(summary);
    }

    let Some(prof) = profile else {
        world
            .contracts
            .blind_box_book
            .pending_anomalies
            .remove(anomaly_id);
        return Ok(String::new());
    };

    let decision = anomaly_outcome(world, &prof, anom.hidden_archetype, tactic)?;
    let post_impact_util_bp = decision.post_impact_util_bp;
    let mut highlights = vec![match decision.outcome_tag.as_str() {
        "repelled" => format!(
            "{} 格近防阵列和 {} 格蜂窝隔舱协同击退海盗",
            prof.point_defense_cells, prof.honeycomb_cells
        ),
        "breached" => format!(
            "海盗突入舰体，{} 格外缘通高巨舱暴露在接舷火力下",
            prof.outer_open_megabay_cells
        ),
        "shrugged_off" => "承重龙骨与蜂窝隔舱抵御了巨兽撞击".into(),
        "sheared" => format!("巨兽冲击造成龙骨剪切，应力峰值 {} bp", post_impact_util_bp),
        "silent_pass" => "封舱静默通过远古残骸区".into(),
        "boarded" => format!(
            "突击艇登上远古残骸，{} 格穿梭机库参与打捞",
            prof.shuttle_hangar_cells
        ),
        "buffered" => "核心装甲井与散热翼有效屏蔽高能粒子流".into(),
        "penetrated" => format!(
            "高能粒子穿透通高巨舱，{} 格开放舱室受到辐射",
            prof.open_megabay_cells
        ),
        _ => return Err(CoreError::InvalidAction("未知深空奇遇结算结果".into())),
    }];
    let kind = if decision.relic_kind.is_empty() {
        None
    } else {
        Some(
            serde_json::from_value::<RelicSampleKind>(json!(decision.relic_kind))
                .map_err(|e| CoreError::InvalidAction(format!("深空样本类型无效: {e}")))?,
        )
    };
    let (hull_damage_milli, casualties_persons) = apply_hull_damage_and_conserved_casualties(
        world,
        &anom.primary_ship_id,
        decision.damage_bp,
        decision.raw_casualties,
        decision.max_survivable_casualty_pct,
    )?;
    let mut physical_loot = BTreeMap::new();
    if !decision.physical_loot.is_empty() {
        let (owner, loc) = deposit_stock_target_for_owner(world, &anom.owner, &anom.to_system_id);
        for (res, raw) in decision.physical_loot {
            if raw <= 0 {
                continue;
            }
            let quantity = Milli(raw);
            world.assets.add_stock(
                owner.clone(),
                loc.clone(),
                ItemKey::resource(&res),
                None,
                quantity,
            )?;
            *physical_loot.entry(res).or_insert(Milli::ZERO) += quantity;
        }
    }
    let mut bounty_cash = Milli::ZERO;
    let salvage_pool = void_salvage_pool_account();
    if let Some(owner) = owner_account_for(&anom.owner).filter(|a| a != &salvage_pool) {
        let bounty = Milli(decision.bounty_milli).min(world.ledger.balance(&salvage_pool));
        let balance = world.ledger.balance(&owner);
        let ransom = balance
            .mul_bp_floor(decision.raid_loss_bp)
            .min(Milli(decision.raid_loss_cap_milli))
            .min(balance);
        if bounty > Milli::ZERO {
            world.ledger.transfer(
                salvage_pool,
                owner,
                bounty,
                format!("blind_box_pirate_contraband_bounty:{}", anom.id),
                None,
            )?;
            bounty_cash = bounty;
        } else if ransom > Milli::ZERO {
            world.ledger.transfer(
                owner,
                salvage_pool,
                ransom,
                format!("blind_box_pirate_raid_loss:{}", anom.id),
                None,
            )?;
        }
    }
    if prof.bio_lab_cells > 0 && decision.raw_casualties > 0 {
        highlights.push("随舰战地医院参与救治伤员".into());
    }
    let relic_dropped_id = kind.map(|kind| {
        let sample = mint_relic_sample(
            world,
            kind,
            &anom.owner,
            &anom.primary_ship_id,
            &anom.primary_ship_name,
            &anom.to_system_id,
            decision.bio_lab_catalyzed,
            Milli(decision.relic_work_milli),
        );
        highlights.push(format!(
            "封存【{}】(`{}`)",
            sample.kind.label_zh(),
            sample.id
        ));
        sample.id
    });
    world
        .contracts
        .blind_box_book
        .pending_anomalies
        .remove(anomaly_id);

    let loot_desc =
        if physical_loot.is_empty() && bounty_cash == Milli::ZERO && relic_dropped_id.is_none() {
            "无额外战利品".to_string()
        } else {
            let mut parts = Vec::new();
            if bounty_cash > Milli::ZERO {
                parts.push(format!("缉私赏金 +{} Cr", fmt_milli(bounty_cash)));
            }
            for (k, v) in &physical_loot {
                parts.push(format!("{k} +{}", fmt_milli(*v)));
            }
            if let Some(ref rid) = relic_dropped_id {
                parts.push(format!("稀有科研样本 `{rid}`"));
            }
            parts.join(" · ")
        };

    let mode_prefix = if is_auto_timeout {
        "【深空奇遇自动结算】"
    } else {
        "【深空奇遇结算】"
    };
    let summary = format!(
        "{mode_prefix}「{}」遭遇【{}】（战术：{}）→ 峰值龙骨应力 {}.{}%，船体损耗 {} HP，人员减员 {} 人，收获：{}",
        anom.primary_ship_name,
        anom.hidden_archetype.title_zh(),
        tactic.label_zh(),
        post_impact_util_bp / 100,
        (post_impact_util_bp % 100) / 10,
        hull_damage_milli / 1_000,
        casualties_persons,
        loot_desc,
    );

    // --- [p4a-workshop-voyager] Award empirical deep-space R&D points to Chartered Voyager Houses ---
    if let TransitCarrierRef::VoyagerArk { ref house_id, .. } = anom.carrier {
        crate::v2::voyagers::grant_voyager_blind_box_rd(
            world,
            house_id,
            anom.hidden_archetype,
            relic_dropped_id.is_some(),
        );
    } else if let OwnerId::NobleHouse(ref house_id) = anom.owner {
        if world
            .governance
            .voyager_book
            .charters
            .contains_key(house_id)
        {
            crate::v2::voyagers::grant_voyager_blind_box_rd(
                world,
                house_id,
                anom.hidden_archetype,
                relic_dropped_id.is_some(),
            );
        }
    }

    push_resolved_report(
        world,
        ResolvedBlindBoxReport {
            anomaly_id: anom.id,
            day: now_day,
            owner: anom.owner,
            primary_ship_id: anom.primary_ship_id,
            primary_ship_name: anom.primary_ship_name,
            from_system_id: anom.from_system_id,
            to_system_id: anom.to_system_id,
            archetype: anom.hidden_archetype,
            tactic,
            max_edge_util_bp: prof.max_edge_util_bp,
            post_impact_edge_util_bp: post_impact_util_bp,
            hull_damage_milli,
            casualties_persons,
            bounty_cash_awarded: bounty_cash,
            physical_loot_awarded: physical_loot,
            relic_sample_dropped: relic_dropped_id,
            topology_highlights_zh: highlights,
            summary_zh: summary.clone(),
        },
    );

    Ok(summary)
}

fn push_resolved_report(world: &mut WorldV2, report: ResolvedBlindBoxReport) {
    let max_history = world
        .data()
        .world_systems
        .blind_box
        .max_resolved_history
        .max(1);
    world.contracts.blind_box_book.resolved_history.push(report);
    if world.contracts.blind_box_book.resolved_history.len() > max_history {
        let drain = world.contracts.blind_box_book.resolved_history.len() - max_history;
        world
            .contracts
            .blind_box_book
            .resolved_history
            .drain(0..drain);
    }
}

// ============================= 5. Exclusive Relic Sample R&D Redemption =============================

/// Authoritative handler for `SeatCommand::RedeemBlindBoxSampleForRd`.
/// Redeems an unredeemed `BlindBoxRelicSample` into massive `patent_ecosystem` (`TechFrontier`)
/// and `corp_science` R&D breakthroughs without minting any money!
pub fn redeem_blind_box_sample_for_rd(
    world: &mut WorldV2,
    seat: &Seat,
    sample_id: &str,
    target_frontier_raw: &str,
) -> Result<String, CoreError> {
    let target_frontier = TechFrontier::parse(target_frontier_raw).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "未知的专精科研战线 `{target_frontier_raw}`（可选: KeelGravityMaterials | MagneticTorchPropulsion | ThermalSuperconductors | FireControlSupercomputing | HeavyNavalOrdnance | ClosedLoopBiosphere | SpaceFoldAndComms）"
        ))
    })?;

    let sample = world
        .contracts
        .blind_box_book
        .relic_samples
        .get(sample_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到深空科研样本: {sample_id}")))?;

    if sample.redeemed {
        return Err(CoreError::InvalidAction(format!(
            "深空科研样本 `{sample_id}` 已完成解析兑换，不可重复使用"
        )));
    }
    if !seat_owns_blind_box_item(world, seat, &sample.owner) {
        return Err(CoreError::InvalidAction(
            "无权兑换不属于本席位管辖的深空科研样本".into(),
        ));
    }

    let target_corp_id = match seat {
        Seat::Corp { corp_id } => corp_id.clone(),
        Seat::Lord { .. } | Seat::System => world.player_corp_id.clone(),
    };

    let data = world.data_arc();
    let reward = eval_world_lua_policy(
        world,
        "world/blind_box_and_voyagers.lua",
        "redeem_relic_sample",
        &json!({
            "rd_work_bonus_milli": sample.rd_work_bonus.raw(),
            "is_recommended_frontier": target_frontier==sample.kind.recommended_frontier()
        }),
    )?;
    let effective_work = Milli(reward["effective_work_milli"].as_i64().unwrap());

    // Ensure `patent_ecosystem` frontier plan is initialized even on bare unit-test worlds
    patent_ecosystem::ensure_patent_ecosystem_initialized(world);
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let thresholds = patent_ecosystem::resolve_world_rd_gen_thresholds_bp(world);
    let (gen_before, gen_after) = {
        let plan = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .entry(target_corp_id.clone())
            .or_default();
        for fr in TechFrontier::ALL {
            plan.frontiers
                .entry(fr)
                .or_insert_with(|| patent_ecosystem::CorpFrontierProgress::new(fr));
        }
        let entry = plan.frontiers.get_mut(&target_frontier).unwrap();
        let before = entry.own_gen;
        entry.progress += effective_work;
        while usize::from(entry.own_gen) <= thresholds.len() {
            let req = patent_ecosystem::frontier_work_required_with_data(entry.own_gen, &data);
            if entry.progress >= req {
                entry.progress -= req;
                entry.own_gen += 1;
                entry.mil_spec_gen = entry.mil_spec_gen.max(entry.own_gen);
            } else {
                break;
            }
        }
        let add_fom_bp = reward["add_fom_bp"].as_i64().unwrap();
        entry.figure_of_merit_bp =
            (entry.figure_of_merit_bp.max(10_000) + add_fom_bp).min(spec_cap);
        entry.empirical_samples = entry
            .empirical_samples
            .saturating_add(reward["empirical_samples_add"].as_u64().unwrap() as u32);
        let fom_gen =
            patent_ecosystem::classify_gen_from_fom_bp(entry.figure_of_merit_bp, &thresholds);
        if fom_gen > entry.own_gen {
            entry.own_gen = fom_gen;
            let cur_floor = if entry.own_gen <= 1 {
                10_000
            } else {
                thresholds[(entry.own_gen - 2) as usize]
            };
            entry.progress = Milli((entry.figure_of_merit_bp - cur_floor).max(0) * 1_000);
        }
        entry.mil_spec_gen = entry.mil_spec_gen.max(entry.own_gen);
        (before, entry.own_gen)
    };
    let cur_gal = world
        .contracts
        .patent_ecosystem
        .galactic_frontier_gen
        .get(&target_frontier)
        .copied()
        .unwrap_or(1);
    if gen_after > cur_gal {
        world
            .contracts
            .patent_ecosystem
            .galactic_frontier_gen
            .insert(target_frontier, gen_after);
    }
    patent_ecosystem::sync_corp_frontier_unlocks(world, &target_corp_id);

    // Also boost `corp_science` physical law fitting precision, material characterization,
    // unlocked keel/process tags, and any active R&D project!
    let (cat, _sub, mat_fam, proc_id) = target_frontier.component_mapping_with_data(&data);
    let law_dom = cat.governing_law();
    if let Some(corp) = world.corps.get_mut(&target_corp_id) {
        if let Some(law) = corp.science.physics_laws.get_mut(&law_dom) {
            law.fit_precision_bp = (law.fit_precision_bp
                + reward["law_precision_add_bp"].as_u64().unwrap() as u32)
                .min(10_000);
            law.empirical_test_count += 1;
        }
        if let Some(mat) = corp.science.materials.get_mut(&mat_fam) {
            mat.characterization_bp = (mat.characterization_bp
                + reward["mat_char_add_bp"].as_u64().unwrap() as u32)
                .min(10_000);
            if gen_after > mat.grade_unlocked {
                mat.grade_unlocked = gen_after.min(5);
            }
        }
        if gen_after >= 2 {
            corp.unlocked_tags.insert(proc_id.to_string());
        }
        if target_frontier == TechFrontier::KeelGravityMaterials {
            if gen_after >= 2 {
                corp.unlocked_tags.insert("keel_carbon_nano".to_string());
            }
            if gen_after >= 3 {
                corp.unlocked_tags
                    .insert("keel_inertial_gravity_mesh".to_string());
            }
        }
        for proj in &mut corp.rd_projects {
            if !proj.completed {
                proj.progress += Milli(reward["active_rd_proj_add_milli"].as_i64().unwrap());
                if proj.progress >= proj.work_required {
                    proj.completed = true;
                    proj.assigned_teams = 0;
                    corp.unlocked_tags.insert(proj.unlock_tag.clone());
                }
                break;
            }
        }
    }

    let now_day = world.clock.day;
    if let Some(rec) = world
        .contracts
        .blind_box_book
        .relic_samples
        .get_mut(sample_id)
    {
        rec.redeemed = true;
        rec.redeemed_day = Some(now_day);
        rec.redeemed_frontier = Some(target_frontier.as_str().to_string());
    }
    world.contracts.blind_box_book.total_relics_redeemed += 1;

    let breakthrough_tag = if gen_after > gen_before {
        format!("直接实现跨代技术突破（Gen.{gen_before} → Gen.{gen_after}）！")
    } else {
        format!("当前技术代 Gen.{gen_after} 研发进度大幅跃升！")
    };

    Ok(format!(
        "【深空样本破译】成功解析【{}】(`{sample_id}`) 注入「{}」战线（有效科研功 +{}）→ {breakthrough_tag}",
        sample.kind.label_zh(),
        target_frontier.label_zh(),
        fmt_milli(effective_work),
    ))
}

// ============================= 6. Privacy-Scoped `SeatView` Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPendingBlindBoxAnomaly {
    pub id: String,
    pub primary_ship_id: String,
    pub primary_ship_name: String,
    pub from_system_id: String,
    pub from_system_name: String,
    pub to_system_id: String,
    pub to_system_name: String,
    pub route_remoteness_bp: u32,
    pub sensor_rating_bp: u32,
    pub fuzzy_signature_title_zh: String,
    pub fuzzy_sensor_hint_zh: String,
    pub confidence_band_zh: String,
    pub detour_extra_fuel_bp: u16,
    pub detour_extra_days: u32,
    pub can_afford_detour_fuel: bool,
    pub detected_day: u64,
    pub expires_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBlindBoxRelicSample {
    pub id: String,
    pub kind: String,
    pub label_zh: String,
    pub source_ship_id: String,
    pub source_ship_name: String,
    pub system_id: String,
    pub acquired_day: u64,
    pub rd_work_bonus: Milli,
    pub recommended_frontier: String,
    pub recommended_frontier_label_zh: String,
    pub bio_lab_catalyzed: bool,
    pub redeemed: bool,
    pub redeemed_day: Option<u64>,
    pub redeemed_frontier: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewResolvedBlindBoxReport {
    pub anomaly_id: String,
    pub day: u64,
    pub primary_ship_id: String,
    pub primary_ship_name: String,
    pub archetype_id: String,
    pub archetype_title_zh: String,
    pub tactic_id: String,
    pub tactic_label_zh: String,
    pub max_edge_util_bp: u32,
    pub post_impact_edge_util_bp: u32,
    pub hull_damage_milli: i64,
    pub casualties_persons: i64,
    pub bounty_cash_awarded: Milli,
    pub physical_loot_awarded: BTreeMap<String, Milli>,
    pub relic_sample_dropped: Option<String>,
    pub topology_highlights_zh: Vec<String>,
    pub summary_zh: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBlindBoxBook {
    pub pending_anomalies: Vec<ViewPendingBlindBoxAnomaly>,
    pub relic_samples: Vec<ViewBlindBoxRelicSample>,
    pub recent_reports: Vec<ViewResolvedBlindBoxReport>,
    pub unredeemed_sample_count: u32,
    pub total_encounters_triggered: u32,
    pub total_detours_taken: u32,
    pub total_relics_harvested: u32,
    pub total_relics_redeemed: u32,
}

/// Project seat-scoped `ViewBlindBoxBook` (ZERO `hidden_archetype` or `rng_secret` leakage!).
pub fn project_blind_box_book(world: &WorldV2, seat: &Seat) -> ViewBlindBoxBook {
    let book = &world.contracts.blind_box_book;
    let sys_name = |sid: &str| -> String {
        let known = match seat {
            Seat::System => true,
            Seat::Lord { polity_id } => world.galaxy.systems.get(sid).is_some_and(|s| {
                s.owner_polity.as_deref() == Some(polity_id.as_str())
                    || s.surveyed_by.contains(polity_id)
            }),
            Seat::Corp { corp_id } => {
                let host = world
                    .corps
                    .get(corp_id)
                    .map(|c| c.host_polity_id.as_str())
                    .unwrap_or("");
                world.galaxy.systems.get(sid).is_some_and(|s| {
                    s.owner_polity.as_deref() == Some(host) || s.surveyed_by.contains(host)
                })
            }
        };
        if known {
            world
                .galaxy
                .systems
                .get(sid)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| sid.to_string())
        } else {
            "未知深空星系".to_string()
        }
    };

    let mut pending_anomalies = Vec::new();
    for a in book.pending_anomalies.values() {
        if world.clock.day >= a.expires_day || !seat_owns_blind_box_item(world, seat, &a.owner) {
            continue;
        }
        let can_afford_detour_fuel = a.group_ship_ids.iter().all(|sid| {
            world.assets.ships.get(sid).is_none_or(|sh| {
                sh.hp_milli <= 0 || sh.fuel_ratio_bp >= u32::from(a.detour_extra_fuel_bp)
            })
        });
        pending_anomalies.push(ViewPendingBlindBoxAnomaly {
            id: a.id.clone(),
            primary_ship_id: a.primary_ship_id.clone(),
            primary_ship_name: a.primary_ship_name.clone(),
            from_system_id: a.from_system_id.clone(),
            from_system_name: sys_name(&a.from_system_id),
            to_system_id: a.to_system_id.clone(),
            to_system_name: sys_name(&a.to_system_id),
            route_remoteness_bp: a.route_remoteness_bp,
            sensor_rating_bp: a.sensor_rating_bp,
            fuzzy_signature_title_zh: a.fuzzy_signature_title_zh.clone(),
            fuzzy_sensor_hint_zh: a.fuzzy_sensor_hint_zh.clone(),
            confidence_band_zh: a.confidence_band_zh.clone(),
            detour_extra_fuel_bp: a.detour_extra_fuel_bp,
            detour_extra_days: a.detour_extra_days,
            can_afford_detour_fuel,
            detected_day: a.detected_day,
            expires_day: a.expires_day,
        });
    }

    let mut relic_samples = Vec::new();
    let mut unredeemed_sample_count = 0u32;
    for s in book.relic_samples.values() {
        if !seat_owns_blind_box_item(world, seat, &s.owner) {
            continue;
        }
        if !s.redeemed {
            unredeemed_sample_count += 1;
        }
        let rec_fr = s.kind.recommended_frontier();
        relic_samples.push(ViewBlindBoxRelicSample {
            id: s.id.clone(),
            kind: format!("{:?}", s.kind),
            label_zh: s.kind.label_zh().to_string(),
            source_ship_id: s.source_ship_id.clone(),
            source_ship_name: s.source_ship_name.clone(),
            system_id: s.system_id.clone(),
            acquired_day: s.acquired_day,
            rd_work_bonus: s.rd_work_bonus,
            recommended_frontier: rec_fr.as_str().to_string(),
            recommended_frontier_label_zh: rec_fr.label_zh().to_string(),
            bio_lab_catalyzed: s.bio_lab_catalyzed,
            redeemed: s.redeemed,
            redeemed_day: s.redeemed_day,
            redeemed_frontier: s.redeemed_frontier.clone(),
        });
    }

    let recent_reports: Vec<ViewResolvedBlindBoxReport> = book
        .resolved_history
        .iter()
        .rev()
        .filter(|r| seat_owns_blind_box_item(world, seat, &r.owner))
        .take(12)
        .map(|r| ViewResolvedBlindBoxReport {
            anomaly_id: r.anomaly_id.clone(),
            day: r.day,
            primary_ship_id: r.primary_ship_id.clone(),
            primary_ship_name: r.primary_ship_name.clone(),
            archetype_id: r.archetype.as_str().to_string(),
            archetype_title_zh: r.archetype.title_zh().to_string(),
            tactic_id: r.tactic.as_str().to_string(),
            tactic_label_zh: r.tactic.label_zh().to_string(),
            max_edge_util_bp: r.max_edge_util_bp,
            post_impact_edge_util_bp: r.post_impact_edge_util_bp,
            hull_damage_milli: r.hull_damage_milli,
            casualties_persons: r.casualties_persons,
            bounty_cash_awarded: r.bounty_cash_awarded,
            physical_loot_awarded: r.physical_loot_awarded.clone(),
            relic_sample_dropped: r.relic_sample_dropped.clone(),
            topology_highlights_zh: r.topology_highlights_zh.clone(),
            summary_zh: r.summary_zh.clone(),
        })
        .collect();

    ViewBlindBoxBook {
        pending_anomalies,
        relic_samples,
        recent_reports,
        unredeemed_sample_count,
        total_encounters_triggered: book.total_encounters_triggered,
        total_detours_taken: book.total_detours_taken,
        total_relics_harvested: book.total_relics_harvested,
        total_relics_redeemed: book.total_relics_redeemed,
    }
}

/// Optional AI monthly helper: automatically redeem unredeemed `BlindBoxRelicSample`s
/// for AI-controlled `Corp` or `Lord` seats (including chartered `NobleHouse` voyager arks
/// under `player_polity_id`) onto their highest-synergy `TechFrontier`.
pub fn plan_ai_blind_box_sample_redemptions(
    world: &WorldV2,
) -> Vec<(Seat, crate::v2::types::SeatCommand)> {
    let mut cmds = Vec::new();
    let limit = blind_box_rules(world.data())["relic_samples"]["max_ai_redemptions_per_month"]
        .as_u64()
        .expect("AI sample redemption limit") as usize;
    for sample in world.contracts.blind_box_book.relic_samples.values() {
        if cmds.len() >= limit {
            break;
        }
        if sample.redeemed {
            continue;
        }
        let target_frontier = sample.kind.recommended_frontier().as_str().to_string();
        match &sample.owner {
            OwnerId::Corp(cid) => {
                if world
                    .corps
                    .get(cid)
                    .is_some_and(|c| matches!(c.controller, ControllerKind::Ai { .. }))
                {
                    cmds.push((
                        Seat::Corp {
                            corp_id: cid.clone(),
                        },
                        crate::v2::types::SeatCommand::RedeemBlindBoxSampleForRd {
                            sample_id: sample.id.clone(),
                            target_frontier,
                        },
                    ));
                }
            }
            OwnerId::Polity(pid) => {
                if world.polities.get(pid).is_some_and(|p| {
                    !p.defeated && matches!(p.controller, ControllerKind::Ai { .. })
                }) {
                    cmds.push((
                        Seat::Lord {
                            polity_id: pid.clone(),
                        },
                        crate::v2::types::SeatCommand::RedeemBlindBoxSampleForRd {
                            sample_id: sample.id.clone(),
                            target_frontier,
                        },
                    ));
                }
            }
            OwnerId::NobleHouse(hid) => {
                let is_player_polity_voyager = world
                    .governance
                    .voyager_book
                    .charters
                    .get(hid)
                    .is_some_and(|r| r.polity_id == world.player_polity_id);
                if is_player_polity_voyager
                    && world
                        .polities
                        .get(&world.player_polity_id)
                        .is_some_and(|p| matches!(p.controller, ControllerKind::Ai { .. }))
                {
                    cmds.push((
                        Seat::Lord {
                            polity_id: world.player_polity_id.clone(),
                        },
                        crate::v2::types::SeatCommand::RedeemBlindBoxSampleForRd {
                            sample_id: sample.id.clone(),
                            target_frontier,
                        },
                    ));
                }
            }
            _ => {}
        }
    }
    cmds
}

// ============================= 7. Unit Tests (Done Criteria 1 & 2) =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::projection::project_both_seats;
    use crate::v2::ship_blocks::{MacroBlockPlacement, evaluate_macro_block_layout};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, SeatCommand, V2RulesConfig};

    fn make_blind_box_test_world(seed: &str) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_blind_box_test".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn exec_cmd(w: &mut WorldV2, seq: u64, seat: Seat, cmd: SeatCommand) -> String {
        let rec = apply_command(
            w,
            &CommandEnvelope {
                room_id: w.room_id.clone(),
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: None,
                cmd,
            },
        );
        assert!(rec.ok, "command failed (seq={seq}): {}", rec.message);
        w.ledger.verify_invariants().unwrap();
        ship_cohorts::verify_all_ship_cohorts_conserved(w).unwrap();
        rec.message
    }

    #[test]
    fn high_heat_high_gravity_capital_attracts_leviathan_prewarning_detour_vs_topology_biolab_relic_rd() {
        let mut w = make_blind_box_test_world("blindbox_leviathan_topology_42");
        let polity_id = w.player_polity_id.clone();
        let corp_id = w.player_corp_id.clone();
        let lord_seat = Seat::Lord {
            polity_id: polity_id.clone(),
        };
        let corp_seat = Seat::Corp {
            corp_id: corp_id.clone(),
        };
        let genesis_ext = w.ledger.cumulative_external_flow;

        // 1. Compare cool low-mass Small escort vs hot high-gravity Capital industrial/torch flagship
        let small_cool_layout =
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Small, "escort");
        let small_eval = evaluate_macro_block_layout(w.corps.get(&corp_id), &small_cool_layout);
        let small_prof = build_profile_from_macro_layout(
            small_cool_layout,
            small_eval,
            Milli::from_int(900),
            400,
            false,
            40,
            60,
            0,
        );

        // Build two Capital layouts:
        // (A) Reinforced Honeycomb + CarbonNanoKeel + FieldHospitalBioLab + HeavyTurrets + Dual Reactors/Smelter (high heat & gravity, strong keel!)
        let b = |cell: u8, shell: HullShellKind, fo: FitOutKind| MacroBlockPlacement {
            anchor_cell: cell,
            span_rows: 1,
            span_cols: 1,
            shell,
            fitout: Some(fo),
        };
        let reinforced_cap_layout = MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                b(0, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(3, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(4, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(5, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(6, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(7, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
                b(9, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(11, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            reinforce_steel_girders: true,
            keel_material: KeelMaterialTier::InertialGravityMesh,
            material_family: crate::v2::types::MaterialFamily::Superalloy,
            process_id: "proc_standard".into(),
            preferred_hull_class: Some(HullClass::Battleship),
        };
        let reinforced_eval =
            evaluate_macro_block_layout(w.corps.get(&corp_id), &reinforced_cap_layout);

        // (B) Fragile Capital layout with outer OpenMegaBays (heavy factories/cargo on perimeter) & StandardSteel
        let fragile_cap_layout = MacroBlockLayout {
            chassis: BlockChassisTier::Capital,
            blocks: vec![
                b(0, HullShellKind::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery),
                b(1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, HullShellKind::OpenMegaBay, FitOutKind::ShipboardArmsFactory),
                b(3, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(4, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(5, HullShellKind::OpenMegaBay, FitOutKind::StarCommercialPromenade),
                b(6, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(7, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(9, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(11, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            reinforce_steel_girders: false,
            keel_material: KeelMaterialTier::StandardSteel,
            material_family: crate::v2::types::MaterialFamily::Superalloy,
            process_id: "proc_standard".into(),
            preferred_hull_class: Some(HullClass::Battleship),
        };
        let fragile_eval = evaluate_macro_block_layout(w.corps.get(&corp_id), &fragile_cap_layout);
        let fragile_prof = build_profile_from_macro_layout(
            fragile_cap_layout.clone(),
            fragile_eval.clone(),
            Milli::from_int(9_500),
            600,
            false,
            0,
            460,
            40_000,
        );

        assert!(
            fragile_prof.thermal_signature_from_blocks > small_prof.thermal_signature_from_blocks * 5,
            "High-heat Capital must emit >>5x thermal signature vs cool Small escort ({} vs {})",
            fragile_prof.thermal_signature_from_blocks,
            small_prof.thermal_signature_from_blocks
        );
        assert!(
            fragile_prof.self_gravity_mass_from_blocks > small_prof.self_gravity_mass_from_blocks * 15,
            "High-mass Capital must generate >>15x self-gravity signature vs Small escort ({} vs {})",
            fragile_prof.self_gravity_mass_from_blocks,
            small_prof.self_gravity_mass_from_blocks
        );

        let w_small = compute_blind_box_weights(&small_prof, 8_500);
        let w_cap = compute_blind_box_weights(&fragile_prof, 8_500);
        assert!(
            w_cap.void_leviathan_weight >= w_small.void_leviathan_weight * 6,
            "High-heat/high-gravity Capital MUST strongly attract Void Leviathan weight ({} vs {})",
            w_cap.void_leviathan_weight,
            w_small.void_leviathan_weight
        );
        assert!(
            w_cap.safe_passage_weight >= 90_000,
            "Safe-passage weight must remain dominant so deep-space encounters stay mysterious"
        );

        // 2. Put player fleet on a remote frontier hop and verify `【深空奇遇】` pre-warning + zero hidden archetype leakage + `evasive_detour` fuel trade-off!
        let cap_sys = w.polities[&polity_id].capital_system_id.clone();
        let remote_sys = w
            .galaxy
            .systems
            .values()
            .find(|s| s.owner_polity.is_none() && compute_route_remoteness_bp(&w, &cap_sys, &s.id) >= 5_000)
            .unwrap()
            .id
            .clone();
        let fleet_id = w.polities[&polity_id].fleets.keys().next().unwrap().clone();
        let flagship_id = w.polities[&polity_id].fleets[&fleet_id]
            .ship_ids
            .iter()
            .find(|sid| w.assets.ships[*sid].specs.hull_class == HullClass::Cruiser)
            .cloned()
            .unwrap();

        // Install the reinforced Honeycomb + FieldHospitalBioLab Capital layout onto flagship
        w.assets
            .ship_block_layouts
            .insert(flagship_id.clone(), reinforced_cap_layout.clone());
        w.assets
            .ship_block_evals
            .insert(flagship_id.clone(), reinforced_eval.clone());
        if let Some(sh) = w.assets.ships.get_mut(&flagship_id) {
            sh.specs.max_hp_milli = reinforced_eval.synthesized_specs.max_hp_milli;
            sh.hp_milli = sh.specs.max_hp_milli;
        }
        if let Some(flt) = w.polities.get_mut(&polity_id).unwrap().fleets.get_mut(&fleet_id) {
            flt.route = vec![remote_sys.clone()];
            flt.travel_days_left = 12;
        }

        // Force-trigger a deterministic deep-space scan across days until an anomaly triggers (or seed RNG)
        let mut triggered_note = None;
        for d in 1..=180u64 {
            w.clock.day = d;
            w.contracts.blind_box_book.vessel_cooldown_until_day.clear();
            let day_notes = step_blind_box_day(&mut w).unwrap();
            if let Some(n) = day_notes.iter().find(|s| s.contains("【深空奇遇】")) {
                triggered_note = Some(n.clone());
                break;
            }
        }
        let note = triggered_note.expect("remote deep-space transit must emit 【深空奇遇】 pre-warning");
        assert!(
            crates::room_like_slowdown_tag(&note),
            "Pre-warning note must carry 【深空奇遇】 tag for Phase-0 clock auto-slowdown: {note}"
        );

        let anom_id = w
            .contracts
            .blind_box_book
            .pending_anomalies
            .keys()
            .next()
            .unwrap()
            .clone();

        // Verify SeatView projects fuzzy warning ONLY and NEVER leaks `hidden_archetype`!
        let (lord_view_a, _) = project_both_seats(&w, &lord_seat, &corp_seat);
        let mut w_swapped = w.clone();
        w_swapped
            .contracts
            .blind_box_book
            .pending_anomalies
            .get_mut(&anom_id)
            .unwrap()
            .hidden_archetype = BlindBoxArchetype::AncientDerelictGhostArk;
        // Keep same fuzzy strings to confirm `hidden_archetype` itself is 100% excluded from `SeatView`
        let (lord_view_b, _) = project_both_seats(&w_swapped, &lord_seat, &corp_seat);
        assert_eq!(
            lord_view_a, lord_view_b,
            "PendingBlindBoxAnomaly MUST NOT leak hidden_archetype into SeatView!"
        );

        // 3. Test `"evasive_detour"` fuel & transit-days trade-off (0 damage, 0 casualties, burns fuel & adds days)
        let fuel_before = w.assets.ships[&flagship_id].fuel_ratio_bp;
        let days_before = w.polities[&polity_id].fleets[&fleet_id].travel_days_left;
        let hp_before = w.assets.ships[&flagship_id].hp_milli;
        let detour_msg = exec_cmd(
            &mut w,
            10,
            lord_seat.clone(),
            SeatCommand::ResolveBlindBoxAnomaly {
                anomaly_id: anom_id,
                tactic: "evasive_detour".into(),
            },
        );
        assert!(detour_msg.contains("变轨规避"));
        assert!(w.assets.ships[&flagship_id].fuel_ratio_bp < fuel_before);
        assert!(w.polities[&polity_id].fleets[&fleet_id].travel_days_left > days_before);
        assert_eq!(w.assets.ships[&flagship_id].hp_milli, hp_before);

        // 4. Test `"investigate_and_engage"` against `VoidLeviathanImpact`:
        // Compare Reinforced Honeycomb + InertialGravityMesh + FieldHospitalBioLab vs Fragile Outer OpenMegaBay!
        let cur_day = w.clock.day;
        let make_leviathan_anom = |id: &str, ship_id: &str, sname: &str| PendingBlindBoxAnomaly {
            id: id.into(),
            carrier: TransitCarrierRef::PolityFleet {
                polity_id: polity_id.clone(),
                fleet_id: fleet_id.clone(),
            },
            owner: OwnerId::Polity(polity_id.clone()),
            primary_ship_id: ship_id.into(),
            primary_ship_name: sname.into(),
            group_ship_ids: vec![ship_id.into()],
            from_system_id: cap_sys.clone(),
            to_system_id: remote_sys.clone(),
            route_remoteness_bp: 8_500,
            ship_and_cargo_value: Milli::from_int(9_000),
            thermal_signature_from_blocks: 12_000,
            self_gravity_mass_from_blocks: 18_000,
            sensor_rating_bp: 8_500,
            fuzzy_signature_title_zh: "超巨型趋热/趋引力深空活体引力波回波".into(),
            fuzzy_sensor_hint_zh: "高分辨预警".into(),
            confidence_band_zh: "高分辨".into(),
            detour_extra_fuel_bp: 1_300,
            detour_extra_days: 2,
            detected_day: cur_day,
            expires_day: cur_day + 3,
            hidden_archetype: BlindBoxArchetype::VoidLeviathanImpact,
        };

        w.contracts.blind_box_book.pending_anomalies.insert(
            "bbx_reinf".into(),
            make_leviathan_anom("bbx_reinf", &flagship_id, "蜂窝重装旗舰"),
        );
        exec_cmd(
            &mut w,
            11,
            lord_seat.clone(),
            SeatCommand::ResolveBlindBoxAnomaly {
                anomaly_id: "bbx_reinf".into(),
                tactic: "investigate_and_engage".into(),
            },
        );
        let rep_reinf = w
            .contracts
            .blind_box_book
            .resolved_history
            .last()
            .unwrap()
            .clone();
        let dropped_sample_id = rep_reinf
            .relic_sample_dropped
            .clone()
            .expect("FieldHospitalBioLab surviving VoidLeviathanImpact MUST drop exclusive relic sample");

        // Swap flagship to fragile outer OpenMegaBay layout and run identical VoidLeviathanImpact
        w.assets
            .ship_block_layouts
            .insert(flagship_id.clone(), fragile_cap_layout);
        w.assets
            .ship_block_evals
            .insert(flagship_id.clone(), fragile_eval);
        let max_hp = w.assets.ships[&flagship_id].specs.max_hp_milli;
        w.assets.ships.get_mut(&flagship_id).unwrap().hp_milli = max_hp;
        w.contracts.blind_box_book.pending_anomalies.insert(
            "bbx_fragile".into(),
            make_leviathan_anom("bbx_fragile", &flagship_id, "脆弱巨舱船"),
        );
        exec_cmd(
            &mut w,
            12,
            lord_seat.clone(),
            SeatCommand::ResolveBlindBoxAnomaly {
                anomaly_id: "bbx_fragile".into(),
                tactic: "investigate_and_engage".into(),
            },
        );
        let rep_fragile = w
            .contracts
            .blind_box_book
            .resolved_history
            .last()
            .unwrap()
            .clone();

        assert!(
            rep_fragile.hull_damage_milli >= rep_reinf.hull_damage_milli * 4,
            "Fragile outer OpenMegaBay hull must suffer >=4x structural shear damage vs Honeycomb + InertialGravityMesh ({} vs {})",
            rep_fragile.hull_damage_milli,
            rep_reinf.hull_damage_milli
        );

        // 5. Redeem the exclusive Leviathan Bio-Lattice sample via `RedeemBlindBoxSampleForRd` -> breakthrough!
        let gen_before = w.contracts.patent_ecosystem.corp_rd_plans[&corp_id].frontiers[&TechFrontier::ClosedLoopBiosphere].own_gen;
        let redeem_msg = exec_cmd(
            &mut w,
            13,
            lord_seat,
            SeatCommand::RedeemBlindBoxSampleForRd {
                sample_id: dropped_sample_id.clone(),
                target_frontier: "ClosedLoopBiosphere".into(),
            },
        );
        assert!(redeem_msg.contains("深空样本破译"));
        let gen_after = w.contracts.patent_ecosystem.corp_rd_plans[&corp_id].frontiers[&TechFrontier::ClosedLoopBiosphere].own_gen;
        assert!(
            gen_after > gen_before,
            "Redeeming catalyzed Leviathan Bio-Lattice sample must advance ClosedLoopBiosphere generation ({} -> {})",
            gen_before,
            gen_after
        );

        // Strictly zero post-genesis External money creation & 100% conserved population!
        assert_eq!(w.ledger.cumulative_external_flow, genesis_ext);
        let _ = step_day_v2(&mut w, &V2AiWeights::default()).unwrap();
        assert_eq!(w.ledger.cumulative_external_flow, genesis_ext);
        w.ledger.verify_invariants().unwrap();
        ship_cohorts::verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    mod crates {
        pub fn room_like_slowdown_tag(s: &str) -> bool {
            s.contains("【深空奇遇】")
        }
    }

    #[test]
    fn all_four_blind_box_archetypes_conserve_sfc_money_and_natural_persons_to_zero_drift() {
        let mut w = make_blind_box_test_world("blindbox_four_archetypes_sfc_99");
        let polity_id = w.player_polity_id.clone();
        let corp_id = w.player_corp_id.clone();
        let lord_seat = Seat::Lord {
            polity_id: polity_id.clone(),
        };
        let genesis_ext = w.ledger.cumulative_external_flow;
        let salvage_pool_before = w.ledger.balance(&void_salvage_pool_account());
        assert_eq!(
            salvage_pool_before,
            Milli::from_int(VOID_SALVAGE_POOL_GENESIS_CR)
        );

        let cap_sys = w.polities[&polity_id].capital_system_id.clone();
        let remote_sys = w
            .galaxy
            .systems
            .keys()
            .find(|k| *k != &cap_sys)
            .unwrap()
            .clone();
        let fleet_id = w.polities[&polity_id].fleets.keys().next().unwrap().clone();
        let ship_id = w.polities[&polity_id].fleets[&fleet_id].ship_ids[0].clone();

        // Equip ship with armed star-liner Capital layout (has PointDefenseArray, HoneycombCellDeck,
        // FieldHospitalBioLab, HeavyMarineBarracks, ThermalRadiatorWing, HeavyTurret) so all 4 archetypes exercise full branches!
        let liner_layout =
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Capital, "armed_star_liner");
        let liner_eval = evaluate_macro_block_layout(w.corps.get(&corp_id), &liner_layout);
        w.assets
            .ship_block_layouts
            .insert(ship_id.clone(), liner_layout);
        w.assets
            .ship_block_evals
            .insert(ship_id.clone(), liner_eval.clone());
        w.assets.ships.get_mut(&ship_id).unwrap().specs.max_hp_milli =
            liner_eval.synthesized_specs.max_hp_milli;
        w.assets.ships.get_mut(&ship_id).unwrap().hp_milli =
            liner_eval.synthesized_specs.max_hp_milli;

        for (idx, arch) in BlindBoxArchetype::ALL.into_iter().enumerate() {
            let aid = format!("bbx_arch_{idx}");
            w.contracts.blind_box_book.pending_anomalies.insert(
                aid.clone(),
                PendingBlindBoxAnomaly {
                    id: aid.clone(),
                    carrier: TransitCarrierRef::PolityFleet {
                        polity_id: polity_id.clone(),
                        fleet_id: fleet_id.clone(),
                    },
                    owner: OwnerId::Polity(polity_id.clone()),
                    primary_ship_id: ship_id.clone(),
                    primary_ship_name: "天穹巡星舰".into(),
                    group_ship_ids: vec![ship_id.clone()],
                    from_system_id: cap_sys.clone(),
                    to_system_id: remote_sys.clone(),
                    route_remoteness_bp: 8_200,
                    ship_and_cargo_value: Milli::from_int(7_500),
                    thermal_signature_from_blocks: 8_400,
                    self_gravity_mass_from_blocks: 14_200,
                    sensor_rating_bp: 7_600,
                    fuzzy_signature_title_zh: "深空异常回波".into(),
                    fuzzy_sensor_hint_zh: "传感器预警".into(),
                    confidence_band_zh: "高分辨".into(),
                    detour_extra_fuel_bp: 1_300,
                    detour_extra_days: 2,
                    detected_day: w.clock.day,
                    expires_day: w.clock.day + 3,
                    hidden_archetype: arch,
                },
            );
            exec_cmd(
                &mut w,
                20 + idx as u64,
                lord_seat.clone(),
                SeatCommand::ResolveBlindBoxAnomaly {
                    anomaly_id: aid,
                    tactic: "investigate_and_engage".into(),
                },
            );
            // Zero post-genesis External money creation & zero natural-person cohort drift after EVERY archetype!
            assert_eq!(
                w.ledger.cumulative_external_flow, genesis_ext,
                "Archetype {arch:?} MUST NOT create post-genesis External money!"
            );
            w.ledger.verify_invariants().unwrap();
            ship_cohorts::verify_all_ship_cohorts_conserved(&w).unwrap();
        }

        // Pirate contraband bounty must have transferred strictly from `void_salvage_pool`!
        let salvage_pool_after = w.ledger.balance(&void_salvage_pool_account());
        assert!(
            salvage_pool_after < salvage_pool_before,
            "Pirate contraband bounty must transfer from conserved void_salvage_pool ({} -> {})",
            fmt_milli(salvage_pool_before),
            fmt_milli(salvage_pool_after)
        );
        // Physical contraband (`rare_gas`, `luxury_goods`) and Ghost-Ark salvage (`superconductors`, `composites`) must exist in physical stock!
        let mkt_owner = OwnerId::Market(polity_id);
        let cap_loc = LocationId::System(cap_sys);
        assert!(
            w.assets
                .stock(&mkt_owner, &cap_loc, &ItemKey::resource("superconductors"), None)
                > Milli::from_int(40),
            "Ghost-Ark salvage must deposit real superconductors stock"
        );
    }

    #[test]
    fn blind_box_reload_changes_daily_weights_and_command_outcomes() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        let mut w = make_blind_box_test_world("s5_contact");
        let mut data = (*w.data_arc()).clone();
        data.bundle_hash = "s5_blind_box_override".into();
        let bb = &mut data.merged_json_root["world"]["voyagers_blindbox_rebellion"]["blind_box"];
        bb["weights"]["safe_scale_target"] = json!(123456);
        bb["archetype_resolution"]["derelict"]["base_dmg_bp"] = json!(123);
        bb["relic_samples"]["ancient_fire_control_core_work_cr"] = json!(999);
        bb["relic_samples"]["empirical_samples_add"] = json!(33);
        let data = std::sync::Arc::new(data);
        let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
        w.bundle_hash = data.bundle_hash.clone();
        w.bind_runtime(data, host.luts());
        let layout = ship_blocks::synthesize_preset_layout(BlockChassisTier::Small, "escort");
        let eval = evaluate_macro_block_layout(None, &layout);
        let mut prof = build_profile_from_macro_layout_with_data(
            w.data(),
            layout,
            eval,
            Milli::ZERO,
            0,
            false,
            0,
            10,
            0,
        );
        prof.bio_lab_cells = 0;
        let weights = encounter_weights(w.luts(), None, 8000, Milli::ZERO, 0, 0, 0);
        assert_eq!(weights.safe_passage_weight, 123456);
        let outcome = anomaly_outcome(
            &w,
            &prof,
            BlindBoxArchetype::AncientDerelictGhostArk,
            BlindBoxTactic::InvestigateAndEngage,
        )
        .unwrap();
        assert_eq!(outcome.damage_bp, 123);
        assert_eq!(outcome.relic_work_milli, 999000);
        let cid = w.player_corp_id.clone();
        let kind = RelicSampleKind::AncientFireControlCore;
        let target = kind.recommended_frontier();
        let before =
            w.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers[&target].empirical_samples;
        let sample = mint_relic_sample(
            &mut w,
            kind,
            &OwnerId::Corp(cid.clone()),
            "s5",
            "深空探测舰",
            "sys",
            false,
            Milli(outcome.relic_work_milli),
        );
        redeem_blind_box_sample_for_rd(
            &mut w,
            &Seat::Corp {
                corp_id: cid.clone(),
            },
            &sample.id,
            target.as_str(),
        )
        .unwrap();
        assert_eq!(
            w.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers[&target].empirical_samples,
            before + 33
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn blind_box_lua_host_evaluators_run_cleanly_and_honor_world_systems_json() {
        let w = make_blind_box_test_world("blindbox_lua_host_eval_test");
        let bcfg = &w.data().world_systems.blind_box;
        assert_eq!(
            w.ledger.balance(&void_salvage_pool_account()),
            Milli::from_int(bcfg.void_salvage_pool_genesis_cr)
        );

        let mut host = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        // Below min_remoteness_bp => safe only, zero hazard weights, 100% identical to baked `encounter_weights`
        let below_rem = bcfg.min_remoteness_bp.saturating_sub(100);
        let safe_only = roll_blind_box_weights_with_host(
            &mut host,
            i64::from(below_rem),
            8_000,
            6_000,
            6_000,
        )
        .expect("V2LuaPolicyHost must return blind-box encounter weights");
        let baked_below =
            encounter_weights(w.luts(), None, below_rem, Milli::from_int(8_000), 6_000, 0, 6_000);
        assert_eq!(
            safe_only,
            [
                baked_below.safe_passage_weight as i64,
                0,
                0,
                0,
                0
            ]
        );

        // Above min_remoteness_bp => Lua `roll_encounter_weights` and baked `encounter_weights` agree 100% bit-for-bit (incl. gravity)!
        let remote_w = roll_blind_box_weights_full_with_host(
            &mut host,
            8_500,
            8_000,
            6_000,
            180_000,
            6_000,
        )
        .expect("V2LuaPolicyHost must return remote blind-box encounter weights");
        let baked_remote = encounter_weights(
            w.luts(),
            None,
            8_500,
            Milli::from_int(8_000),
            6_000,
            180_000,
            6_000,
        );
        assert_eq!(
            remote_w,
            [
                baked_remote.safe_passage_weight as i64,
                baked_remote.pirate_ambush_weight as i64,
                baked_remote.void_leviathan_weight as i64,
                baked_remote.ancient_derelict_weight as i64,
                baked_remote.radiation_storm_weight as i64,
            ]
        );
        assert!(remote_w[1] > 0 && remote_w[2] > 0 && remote_w[3] > 0 && remote_w[4] > 0);

        // Verify Lua AI anomaly option selector across archetypes
        assert_eq!(
            choose_ai_anomaly_option_with_host(&mut host, "pirate_boarding_ambush", 7_200, 5_000, 5_000),
            Some(BlindBoxTactic::InvestigateAndEngage)
        );
        assert_eq!(
            choose_ai_anomaly_option_with_host(&mut host, "pirate_boarding_ambush", 4_000, 5_000, 5_000),
            Some(BlindBoxTactic::EvasiveDetour)
        );
        assert_eq!(
            choose_ai_anomaly_option_with_host(&mut host, "void_leviathan_impact", 5_000, 5_000, 6_500),
            Some(BlindBoxTactic::EvasiveDetour)
        );
        assert_eq!(
            choose_ai_anomaly_option_with_host(&mut host, "void_leviathan_impact", 5_000, 5_000, 4_000),
            Some(BlindBoxTactic::SealBulkheadsAndBrace)
        );
        assert_eq!(
            choose_ai_anomaly_option_with_host(&mut host, "ancient_derelict_ghost_ark", 5_000, 6_000, 5_000),
            Some(BlindBoxTactic::InvestigateAndEngage)
        );
        assert_eq!(
            choose_ai_anomaly_option_with_host(&mut host, "ancient_derelict_ghost_ark", 5_000, 4_000, 5_000),
            Some(BlindBoxTactic::SealBulkheadsAndBrace)
        );

        // Verify Rust compute_blind_box_weights_with_data honors customized BlindBoxData JSON parameters
        let layout = ship_blocks::synthesize_preset_layout(BlockChassisTier::Capital, "armed_star_liner");
        let eval = evaluate_macro_block_layout(w.corps.get(&w.player_corp_id), &layout);
        let prof = build_profile_from_macro_layout(
            layout,
            eval,
            Milli::from_int(8_000),
            500,
            false,
            100,
            400,
            20_000,
        );
        let base_tbl = compute_blind_box_weights_with_data(&prof, 8_000, bcfg);
        let mut custom_cfg = bcfg.clone();
        custom_cfg.min_remoteness_bp = 9_000;
        let gated_tbl = compute_blind_box_weights_with_data(&prof, 8_000, &custom_cfg);
        assert_eq!(gated_tbl.non_safe_weight(), 0);
        custom_cfg.min_remoteness_bp = bcfg.min_remoteness_bp;
        custom_cfg.pirate_base_weight = bcfg.pirate_base_weight * 2;
        let boosted_tbl = compute_blind_box_weights_with_data(&prof, 8_000, &custom_cfg);
        assert!(boosted_tbl.pirate_ambush_weight >= base_tbl.pirate_ambush_weight * 2 - 1);
    }
}
