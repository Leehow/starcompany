//! Phase 3 Deep-Space Mystery `BlindBoxEncounter` Engine (§5.3 — Zero Map Monster Icons,
//! Deterministic Hidden Encounter Weights, Fuzzy Sensor Pre-Warning, and Real
//! `MacroBlockLayout` × `StructuralGraph` Topology Resolution).
//!
//! Strict Engineering Invariants (`AGENTS.md` & Master Spec §5.3, §7.2):
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`),
//!   ZERO `f64`, ZERO `f32`, ZERO `HashMap` / `HashSet`.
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

use serde::{Deserialize, Serialize};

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

/// Maximum retained historical encounter reports in `BlindBoxBook`.
#[allow(dead_code)]
const MAX_RESOLVED_HISTORY: usize = 48;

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
        match self {
            Self::LeviathanBioLattice => Milli::from_int(320),
            Self::ExoticGravityMarrow => Milli::from_int(360),
            Self::AncientFireControlCore => Milli::from_int(300),
            Self::ExoticRadiationFluxSample => Milli::from_int(280),
        }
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

/// Compute `route_remoteness_bp` (`0..=10_000`) for a deep-space transit leg `(from_sys, to_sys)`.
/// - Core capital-adjacent owned systems with operational starports return `< 2_500 bp` (safe lanes);
/// - Unowned neutral frontier systems, outer-rim borderlands (`capital_hops >= 2`), and sparsely
///   settled regions return `2_500..=10_000 bp`.
pub fn compute_route_remoteness_bp(world: &WorldV2, from_sys: &str, to_sys: &str) -> u32 {
    let score_sys = |sid: &str| -> u32 {
        let Some(sys) = world.galaxy.systems.get(sid) else {
            return 6_000;
        };
        let is_capital = world
            .polities
            .values()
            .any(|p| !p.defeated && p.capital_system_id == sid);
        if is_capital {
            return 300;
        }
        let mut score: u32 = if sys.owner_polity.is_none() {
            5_600
        } else {
            1_400
        };
        let has_operational_planet = sys.planet_ids.iter().any(|pid| {
            world
                .galaxy
                .planets
                .get(pid)
                .is_some_and(|pl| pl.stage == ColonizationStage::Operational)
        });
        if !has_operational_planet {
            score = score.saturating_add(1_800);
        }
        let max_gov_hops = sys
            .planet_ids
            .iter()
            .filter_map(|pid| world.governance.planets.get(pid))
            .map(|g| g.cached_hops)
            .max()
            .unwrap_or(if sys.owner_polity.is_none() { 3 } else { 1 });
        if max_gov_hops >= 2 {
            score = score.saturating_add(((max_gov_hops - 1).min(5)) * 950);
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
        score = score.saturating_add(unowned_neighbors.min(4) * 550);
        score.min(10_000)
    };

    let a = score_sys(from_sys);
    let b = score_sys(to_sys);
    // Dominated by the more remote endpoint so outbound frontier expeditions feel remote immediately.
    ((a.max(b) * 7 + a.min(b) * 3) / 10).min(10_000)
}

fn fallback_layout_for_hull_class(hc: HullClass) -> MacroBlockLayout {
    match hc {
        HullClass::Corvette | HullClass::Survey => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Small, "escort")
        }
        HullClass::Destroyer => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Small, "escort")
        }
        HullClass::Mining => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Small, "industrial_ark")
        }
        HullClass::Freighter => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Medium, "armed_merchantman")
        }
        HullClass::Colony => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Medium, "armed_star_liner")
        }
        HullClass::Cruiser => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Medium, "cruiser")
        }
        HullClass::Battleship => {
            ship_blocks::synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought")
        }
    }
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
    let catalog = ship_blocks::chassis_cell_catalog(layout.chassis);
    let mut perimeter_cells = BTreeSet::new();
    for c in &catalog {
        if c.is_exterior_perimeter {
            perimeter_cells.insert(c.cell_id);
        }
    }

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
    let mass_scale = layout.chassis.mass_scale();

    for blk in &layout.blocks {
        let covered = blk
            .covered_cells(layout.chassis)
            .unwrap_or_else(|_| vec![blk.anchor_cell]);
        let n = covered.len() as u32;
        let fo = blk
            .fitout
            .unwrap_or_else(|| FitOutKind::default_for_shell(blk.shell));
        let (eq_m, pay_m) = fo.equip_and_payload_mass_units();
        let frame_m = (blk.shell.frame_mass_units() * layout.keel_material.frame_mass_mult_bp())
            / 10_000;
        total_cell_mass_units += (frame_m + eq_m + pay_m) * mass_scale * (n as i128);

        match blk.shell {
            HullShellKind::HoneycombCellDeck => honeycomb_cells += n,
            HullShellKind::OpenMegaBay => {
                open_megabay_cells += n;
                let outer_n = covered
                    .iter()
                    .filter(|cid| perimeter_cells.contains(cid))
                    .count() as u32;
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

    let hot_bulkhead_links = eval
        .adjacency_links
        .iter()
        .filter(|l| matches!(l.kind, AdjacencyLinkKind::HabitatHeatDiscomfort))
        .count() as i64;

    // 1. Unshielded thermal signature:
    // High-power reactors, magnetic torches, and onboard smelters emit strong IR plumes,
    // especially when heat generation approaches/exceeds radiator baffling or leaks into hot bulkheads!
    let raw_heat_flux = eval.base_heat_gen_milli.max(0) + (eval.weapon_heat_gen_milli.max(0) / 2);
    let baffled_cooling = (eval.heat_diss_milli.max(0) * 65) / 100
        + (radiator_wing_cells as i64) * (mass_scale as i64) * 380;
    let unshielded_excess_heat = (raw_heat_flux - baffled_cooling).max(0);
    let plume_base = ((reactor_cells + torch_cells + industrial_heat_cells) as i64)
        * (mass_scale as i64)
        * 260;
    let thermal_signature_from_blocks =
        (plume_base + unshielded_excess_heat * 2 + hot_bulkhead_links * 1_800).max(100);

    // 2. Self-gravity tidal mass signature:
    // Combines `StructuralGraphEval::self_gravity_total_load` with chassis-scaled wet mass,
    // damped by `InertialGravityMesh` (-35% tidal gravity signature!).
    let raw_grav_mass = (eval.structural.self_gravity_total_load as i128) * 3 + total_cell_mass_units;
    let damped_grav_mass =
        (raw_grav_mass * layout.keel_material.gravity_damping_bp()) / 10_000;
    let self_gravity_mass_from_blocks = damped_grav_mass.clamp(50, i64::MAX as i128) as i64;

    // 3. Sensor & deep-space pre-warning rating (`1_500..=10_000 bp`):
    let mut sensor_bp: u32 = 2_400
        + bridge_cells.min(2) * 1_300
        + fire_control_cells.min(3) * 2_100
        + point_defense_cells.min(3) * 500
        + ew_bonus_bp.min(2_000);
    if is_survey_hull {
        sensor_bp = sensor_bp.saturating_add(2_200);
    }
    let sensor_rating_bp = sensor_bp.clamp(1_500, 10_000);

    let empty_corridor_cells = eval.empty_corridor_cells.len() as u32;
    let max_edge_util_bp = eval.structural.max_edge_util_bp;
    let keel_material = layout.keel_material;
    let reinforce_steel_girders = layout.reinforce_steel_girders;

    VesselBlindBoxProfile {
        layout,
        eval,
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
        keel_material,
        reinforce_steel_girders,
        embarked_marines,
        embarked_naval_crew,
        embarked_civilians,
    }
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
            let fb = fallback_layout_for_hull_class(primary_ship.specs.hull_class);
            let ev = ship_blocks::evaluate_macro_block_layout(
                world.corps.get(&world.player_corp_id),
                &fb,
            );
            (fb, ev)
        }
    };

    let mut total_val = extra_cargo_value.max(Milli::ZERO);
    let mut marines: i64 = 0;
    let mut naval_crew: i64 = 0;
    let mut civilians: i64 = 0;

    let ship_iter: Vec<&str> = if group_ship_ids.is_empty() {
        vec![primary_ship_id]
    } else {
        group_ship_ids.iter().map(String::as_str).collect()
    };

    for sid in ship_iter {
        if let Some(sh) = world.assets.ships.get(sid) {
            total_val += sh.specs.estimated_cost.max(Milli::from_int(350));
        }
        if let Some(city) = world.assets.space_cities.get(sid) {
            for (res, &qty) in &city.trade_cargo_hold.commodities {
                let p = world
                    .markets
                    .international
                    .prices
                    .get(res)
                    .copied()
                    .unwrap_or(Milli::from_int(6));
                total_val += Milli(((qty.raw() as i128 * p.raw() as i128) / 1_000) as i64);
            }
        }
        if let Some(cohorts) = world.assets.ship_cohorts.get(sid) {
            for c in cohorts {
                match c.role {
                    ShipCohortRole::Marine => marines += c.persons,
                    ShipCohortRole::NavalCrew => naval_crew += c.persons,
                    ShipCohortRole::Civilian | ShipCohortRole::Passenger => civilians += c.persons,
                    ShipCohortRole::Prisoner => {}
                }
            }
        }
    }
    if naval_crew == 0 {
        naval_crew = primary_ship.crew_assigned as i64;
    }
    if marines == 0 && layout.blocks.iter().any(|b| b.fitout == Some(FitOutKind::HeavyMarineBarracks))
    {
        marines = (naval_crew / 5).max(12);
    }

    Some(build_profile_from_macro_layout(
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

/// Deterministically compute hidden deep-space blind-box encounter weights from the 5-tuple
/// using an explicit compiled `BlindBoxData` configuration.
pub fn compute_blind_box_weights_with_data(
    profile: &VesselBlindBoxProfile,
    route_remoteness_bp: u32,
    cfg: &sc_v2_data::types::BlindBoxData,
) -> BlindBoxWeightTable {
    if route_remoteness_bp < cfg.min_remoteness_bp {
        return BlindBoxWeightTable {
            safe_passage_weight: 100_000,
            pirate_ambush_weight: 0,
            void_leviathan_weight: 0,
            ancient_derelict_weight: 0,
            radiation_storm_weight: 0,
        };
    }

    let rem = route_remoteness_bp.min(10_000) as u64;
    let val_cr = (profile.ship_and_cargo_value.raw().max(0) / 1_000) as u64;
    let therm = profile.thermal_signature_from_blocks.max(0) as u64;
    let grav = profile.self_gravity_mass_from_blocks.max(0) as u64;
    let sens = profile.sensor_rating_bp.clamp(1_500, 10_000) as u64;

    // Scale against official Layer-1 `BlindBoxData` base weights (`7200 / 950 / 750 / 600 / 500`)
    // so official base stays bit-exact while mod JSON overrides linearly modulate every archetype!
    let safe_passage_weight: u64 =
        ((cfg.safe_passage_base_weight.max(1) as u64).saturating_mul(96_000)) / 7_200;

    // 1. Pirate Disguised Merchant Ambush: drawn to high ship+cargo value on remote routes
    let cargo_attract = (val_cr / 45).min(1_150);
    let pirate_raw = (((260 + cargo_attract) * rem) / 10_000).clamp(45, 1_400);
    let pirate_ambush_weight =
        (pirate_raw.saturating_mul(cfg.pirate_base_weight.max(0) as u64)) / 950;

    // 2. Thermotactic / Gravitactic Void Leviathan: drawn strongly to unshielded thermal plumes
    //    AND massive Capital/Titan self-gravity signatures!
    let therm_term = (therm / 1_200).min(1_550);
    let grav_term = (grav / 35_000).min(1_850);
    let leviathan_raw = 35 + therm_term + grav_term;
    let lev_base = ((leviathan_raw * rem) / 10_000).clamp(20, 3_200);
    let void_leviathan_weight =
        (lev_base.saturating_mul(cfg.leviathan_base_weight.max(0) as u64)) / 750;

    // 3. Ancient Derelict Ghost-Ark: high-resolution deep-space sensors pick up faint ancient beacon echoes
    let sensor_discovery = (sens * 580) / 10_000;
    let derelict_raw = (((110 + sensor_discovery) * rem) / 10_000).clamp(30, 720);
    let ancient_derelict_weight =
        (derelict_raw.saturating_mul(cfg.derelict_base_weight.max(0) as u64)) / 600;

    // 4. Exotic Radiation & Gravity-Shear Storm: remote gravitational shear corridors
    let shear_coupling = (grav / 140).min(450);
    let storm_raw = (((180 + shear_coupling) * rem) / 10_000).clamp(40, 680);
    let radiation_storm_weight =
        (storm_raw.saturating_mul(cfg.storm_base_weight.max(0) as u64)) / 500;

    BlindBoxWeightTable {
        safe_passage_weight,
        pirate_ambush_weight,
        void_leviathan_weight,
        ancient_derelict_weight,
        radiation_storm_weight,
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
        &sc_v2_data::types::CompiledV2Data::official_base_static()
            .world_systems
            .blind_box,
    )
}

/// Evaluate `world/blind_box_and_voyagers.lua::roll_encounter_weights` on the resident `PolicyHost` VM.
/// Returns `[safe_weight, pirate_weight, leviathan_weight, derelict_weight, storm_weight]`.
pub fn roll_blind_box_weights_with_host(
    host: &mut dyn crate::v2::policy_host::PolicyHost,
    route_remoteness_bp: i64,
    cargo_and_ship_value_cr: i64,
    thermal_signature_bp: i64,
    sensor_rating_bp: i64,
) -> Option<[i64; 5]> {
    let ctx = serde_json::json!({
        "route_remoteness_bp": route_remoteness_bp,
        "cargo_and_ship_value_cr": cargo_and_ship_value_cr,
        "thermal_signature_bp": thermal_signature_bp,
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
    if sensor_rating_bp >= 7_200 {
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
        (title, hint, "高分辨火控传感锁定 (双假设模糊研判)".to_string())
    } else if sensor_rating_bp >= 4_200 {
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

fn collect_in_transit_candidates(world: &WorldV2) -> Vec<InTransitCandidate> {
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
                        .command_size()
                        .cmp(&b.specs.hull_class.command_size())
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
                .unwrap_or(Milli::from_int(5));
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

fn choose_ai_default_tactic(world: &WorldV2, anom: &PendingBlindBoxAnomaly) -> BlindBoxTactic {
    let Some(profile) = extract_vessel_blind_box_profile(
        world,
        &anom.primary_ship_id,
        &anom.group_ship_ids,
        Milli::ZERO,
    ) else {
        return BlindBoxTactic::SealBulkheadsAndBrace;
    };
    let need_fuel = u32::from(anom.detour_extra_fuel_bp);
    let fuel_ok = !anom.group_ship_ids.is_empty()
        && anom.group_ship_ids.iter().all(|sid| {
            world
                .assets
                .ships
                .get(sid)
                .is_none_or(|s| s.hp_milli <= 0 || s.fuel_ratio_bp > need_fuel + 1_500)
        })
        && world
            .assets
            .ships
            .get(&anom.primary_ship_id)
            .is_some_and(|s| s.fuel_ratio_bp > need_fuel + 1_500);

    let well_armed_or_scientific = (profile.heavy_turret_cells + profile.point_defense_cells >= 2
        && profile.max_edge_util_bp <= 8_800)
        || profile.bio_lab_cells > 0;

    if well_armed_or_scientific {
        BlindBoxTactic::InvestigateAndEngage
    } else if fuel_ok && profile.outer_open_megabay_cells >= 2 {
        BlindBoxTactic::EvasiveDetour
    } else {
        BlindBoxTactic::SealBulkheadsAndBrace
    }
}

/// Daily step wired into `step_day_v2`:
/// 1. Auto-resolves unattended timed-out anomalies or AI/NPC anomalies;
/// 2. Deterministically rolls hidden weights on remote deep-space transit legs and emits
///    `【深空奇遇】` pre-warnings (auto-slowing Phase-0 smart keyframe clock to `1×` for players!).
pub fn step_blind_box_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let bcfg = world.data().world_systems.blind_box.clone();

    // 1. Auto-resolve timed-out or AI-controlled pending anomalies
    let auto_ids: Vec<(String, BlindBoxTactic)> = world
        .contracts
        .blind_box_book
        .pending_anomalies
        .values()
        .filter_map(|anom| {
            let human = is_human_controlled_owner(world, &anom.owner);
            if !human || now_day >= anom.expires_day {
                Some((anom.id.clone(), choose_ai_default_tactic(world, anom)))
            } else {
                None
            }
        })
        .collect();

    for (aid, tactic) in auto_ids {
        let msg = execute_resolve_blind_box_anomaly_internal(world, &aid, tactic, true)?;
        if !msg.is_empty() {
            notes.push(msg);
        }
    }

    // 2. Scan active deep-space transit legs for new hidden encounters
    let active_pending_ships: BTreeSet<String> = world
        .contracts
        .blind_box_book
        .pending_anomalies
        .values()
        .map(|a| a.primary_ship_id.clone())
        .collect();

    let candidates = collect_in_transit_candidates(world);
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

        let remoteness_bp = compute_route_remoteness_bp(world, &cand.from_sys, &cand.to_sys);
        if remoteness_bp < bcfg.min_remoteness_bp {
            continue;
        }
        let Some(profile) = extract_vessel_blind_box_profile(
            world,
            &cand.primary_ship_id,
            &cand.group_ship_ids,
            cand.extra_cargo_value,
        ) else {
            continue;
        };

        let weights = compute_blind_box_weights_with_data(&profile, remoteness_bp, &bcfg);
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
        let (fuzzy_title, fuzzy_hint, conf_band) = synthesize_fuzzy_sensor_warning(
            archetype,
            profile.sensor_rating_bp,
            profile.thermal_signature_from_blocks,
            profile.self_gravity_mass_from_blocks,
        );
        // Larger/slower ships spend slightly less fuel % on high-Isp torch vector detour
        let detour_extra_fuel_bp: u16 = match profile.layout.chassis {
            BlockChassisTier::Small => 1_800,
            BlockChassisTier::Medium => 1_500,
            BlockChassisTier::Capital => 1_300,
            BlockChassisTier::Titan => 1_100,
        };
        let detour_extra_days: u32 = if profile.sensor_rating_bp >= 7_200 {
            2
        } else {
            3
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
            expires_day: now_day + bcfg.anomaly_decision_window_days,
            hidden_archetype: archetype,
        };

        world
            .contracts
            .blind_box_book
            .vessel_cooldown_until_day
            .insert(cand.carrier_key, now_day + bcfg.vessel_cooldown_days);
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
) -> Result<(i64, i64), CoreError> {
    let mut hp_lost: i64 = 0;
    if damage_bp > 0 {
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            let loss = ((sh.specs.max_hp_milli as i128 * damage_bp.min(8_500) as i128) / 10_000)
                as i64;
            let next_hp = (sh.hp_milli - loss).max(1);
            hp_lost = (sh.hp_milli - next_hp).max(0);
            sh.hp_milli = next_hp;
        }
    }

    let mut actual_casualties: i64 = 0;
    if raw_casualties > 0 && world.assets.ship_cohorts.contains_key(ship_id) {
        let total_onboard = ship_cohorts::total_shipboard_persons(world, ship_id);
        // Never wipe out the operating watch crew in a survivable blind-box hazard
        let max_survivable_loss = (total_onboard * 35) / 100;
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
) -> BlindBoxRelicSample {
    let sample_id = world.ids.alloc("relic");
    let base_work = kind.base_rd_work_bonus();
    let bonus_work = if bio_lab_catalyzed {
        base_work.mul_bp(12_500)
    } else {
        base_work
    };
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
    execute_resolve_blind_box_anomaly_internal(world, anomaly_id, tactic, false)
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

    world
        .contracts
        .blind_box_book
        .pending_anomalies
        .remove(anomaly_id);

    let now_day = world.clock.day;
    let profile = extract_vessel_blind_box_profile(
        world,
        &anom.primary_ship_id,
        &anom.group_ship_ids,
        Milli::ZERO,
    );

    if tactic == BlindBoxTactic::EvasiveDetour {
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
        return Ok(String::new());
    };

    let brace_mode = tactic == BlindBoxTactic::SealBulkheadsAndBrace;
    let mut highlights: Vec<String> = Vec::new();
    let mut bounty_cash = Milli::ZERO;
    let mut physical_loot: BTreeMap<String, Milli> = BTreeMap::new();
    let mut relic_dropped_id: Option<String> = None;
    let mut post_impact_util_bp = prof.max_edge_util_bp;
    let hull_damage_milli: i64;
    let casualties_persons: i64;

    match anom.hidden_archetype {
        // ==================== ARCHETYPE 1: PIRATE DISGUISED MERCHANT BOARDING AMBUSH ====================
        BlindBoxArchetype::PirateBoardingAmbush => {
            let pd_shield = prof.point_defense_cells * 1_650 + prof.heavy_turret_cells * 850;
            let corridor_def = (prof.honeycomb_cells * 1_250 + prof.marine_barracks_cells * 2_400)
                .saturating_sub(
                    prof.outer_open_megabay_cells * 850 + prof.empty_corridor_cells * 1_100,
                );
            let marine_bonus = ((prof.embarked_marines.min(40_000) * 2_500) / 5_000)
                .clamp(0, 3_500) as u32;
            let brace_bonus = if brace_mode { 1_800 } else { 0 };
            let total_defense_score =
                3_200u32.saturating_add(pd_shield + corridor_def + marine_bonus + brace_bonus);

            if prof.point_defense_cells > 0 {
                highlights.push(format!(
                    "外舷近防阵列 ({} 格) 在接舷前凌空击毁多艘海盗破舱突击艇",
                    prof.point_defense_cells
                ));
            } else {
                highlights.push("外舷缺乏近防反导网，海盗强袭接舷舱直接贴靠船壳".into());
            }
            if prof.honeycomb_cells >= prof.open_megabay_cells {
                highlights.push(format!(
                    "多分隔蜂窝舱 ({} 格) 与陆战兵营 ({} 格 · 驻舰陆战队 {} 人) 构筑层层防爆街垒",
                    prof.honeycomb_cells, prof.marine_barracks_cells, prof.embarked_marines
                ));
            } else {
                highlights.push(format!(
                    "大跨度通高巨舱 ({} 格) 缺乏内部掩体，接舷走廊防御吃紧",
                    prof.open_megabay_cells
                ));
            }

            let repelled = total_defense_score >= 6_200;
            let base_dmg_bp = if repelled {
                if brace_mode { 220 } else { 380 }
            } else if brace_mode {
                850
            } else {
                1_650
            };
            let mut raw_cas = if repelled {
                (prof.embarked_naval_crew + prof.embarked_marines) / 140
            } else {
                (prof.embarked_naval_crew + prof.embarked_marines + prof.embarked_civilians / 8)
                    / 32
            };
            if prof.bio_lab_cells > 0 {
                raw_cas = (raw_cas * 55) / 100;
                highlights.push("战地医院与异星生物实验室抢救重伤员，接舷伤亡率下降 45%".into());
            }
            if brace_mode {
                raw_cas = (raw_cas * 45) / 100;
            }
            let (hp_lost, cas_lost) = apply_hull_damage_and_conserved_casualties(
                world,
                &anom.primary_ship_id,
                base_dmg_bp,
                raw_cas,
            )?;
            hull_damage_milli = hp_lost;
            casualties_persons = cas_lost;

            if repelled && !brace_mode {
                // Seize physical contraband cargo + conserved bounty from genesis-seeded `void_salvage_pool`!
                let scale_mult: i64 = match prof.layout.chassis {
                    BlockChassisTier::Small => 1,
                    BlockChassisTier::Medium => 2,
                    BlockChassisTier::Capital => 4,
                    BlockChassisTier::Titan => 7,
                };
                let (stock_owner, stock_loc) =
                    deposit_stock_target_for_owner(world, &anom.owner, &anom.to_system_id);
                for (res, base_q) in [("rare_gas", 14i64), ("luxury_goods", 10), ("alloys", 18)] {
                    let q = Milli::from_int(base_q * scale_mult);
                    world.assets.add_stock(
                        stock_owner.clone(),
                        stock_loc.clone(),
                        ItemKey::resource(res),
                        None,
                        q,
                    )?;
                    physical_loot.insert(res.to_string(), q);
                }

                if let Some(owner_acc) = owner_account_for(&anom.owner) {
                    let salvage_pool = void_salvage_pool_account();
                    let pool_avail = world.ledger.balance(&salvage_pool);
                    let target_bounty = Milli::from_int(180 * scale_mult).min(pool_avail);
                    if target_bounty > Milli::ZERO && owner_acc != salvage_pool {
                        world.ledger.transfer(
                            salvage_pool,
                            owner_acc,
                            target_bounty,
                            format!("blind_box_pirate_contraband_bounty:{}", anom.id),
                            None,
                        )?;
                        bounty_cash = target_bounty;
                    }
                }
            } else if !repelled && !brace_mode {
                // Pirates raid a modest cash ransom back into `void_salvage_pool` (keeping galaxy salvage pool liquid!)
                if let Some(owner_acc) = owner_account_for(&anom.owner) {
                    let salvage_pool = void_salvage_pool_account();
                    let raid_loss = world
                        .ledger
                        .balance(&owner_acc)
                        .mul_bp_floor(250)
                        .min(Milli::from_int(220));
                    if raid_loss > Milli::ZERO && owner_acc != salvage_pool {
                        world.ledger.transfer(
                            owner_acc,
                            salvage_pool,
                            raid_loss,
                            format!("blind_box_pirate_raid_loss:{}", anom.id),
                            None,
                        )?;
                    }
                }
            }
        }

        // ==================== ARCHETYPE 2: THERMOTACTIC / GRAVITACTIC VOID LEVIATHAN IMPACT ====================
        BlindBoxArchetype::VoidLeviathanImpact => {
            // Directly evaluates impact shear against `StructuralGraph` `max_edge_util_bp`,
            // `HoneycombCellDeck` shear-walls, `KeelMaterialTier`, and outer `OpenMegaBay` fragility!
            let keel_relief_bp: i32 = match prof.keel_material {
                KeelMaterialTier::StandardSteel => 0,
                KeelMaterialTier::CarbonNanoKeel => 1_850,
                KeelMaterialTier::InertialGravityMesh => 3_100,
            } + if prof.reinforce_steel_girders {
                750
            } else {
                0
            };
            let honeycomb_shear_relief = (prof.honeycomb_cells.min(6) as i32) * 420;
            let outer_megabay_penalty = (prof.outer_open_megabay_cells.min(6) as i32) * 980;
            let impact_surge_bp = (2_900 + outer_megabay_penalty
                - keel_relief_bp
                - honeycomb_shear_relief
                - if brace_mode { 900 } else { 0 })
            .max(350) as u32;

            post_impact_util_bp = prof.max_edge_util_bp.saturating_add(impact_surge_bp);
            let shrugged_off = post_impact_util_bp <= 9_600 && prof.outer_open_megabay_cells == 0;

            if shrugged_off {
                highlights.push(format!(
                    "{} 配合多分隔蜂窝承重墙 ({} 格) 稳稳卸开巨兽撞击剪切（撞击峰值应力 {}.{}% ≤ 安全阈值）！",
                    prof.keel_material.label_zh(),
                    prof.honeycomb_cells,
                    post_impact_util_bp / 100,
                    (post_impact_util_bp % 100) / 10,
                ));
            } else {
                highlights.push(format!(
                    "巨兽趋热/趋引力猛烈撞击引发龙骨峰值剪切应力飙至 {}.{}%（外圈大跨度通高巨舱 {} 格受冲击波破损）！",
                    post_impact_util_bp / 100,
                    (post_impact_util_bp % 100) / 10,
                    prof.outer_open_megabay_cells,
                ));
            }

            let dmg_bp: u32 = if shrugged_off {
                210
            } else {
                let over_bp = post_impact_util_bp.saturating_sub(8_500);
                let raw = 950 + (over_bp / 3) + prof.outer_open_megabay_cells * 420;
                if brace_mode {
                    (raw * 48) / 100
                } else {
                    raw.min(3_800)
                }
            };

            let mut raw_cas: i64 = if shrugged_off {
                0
            } else {
                let onboard =
                    prof.embarked_naval_crew + prof.embarked_marines + prof.embarked_civilians;
                let outer_breach_factor = (1 + prof.outer_open_megabay_cells as i64).min(5);
                ((onboard * outer_breach_factor) / 220).max(2)
            };
            if prof.bio_lab_cells > 0 {
                raw_cas = (raw_cas * 50) / 100;
            }
            if brace_mode {
                raw_cas = (raw_cas * 45) / 100;
            }
            let (hp_lost, cas_lost) = apply_hull_damage_and_conserved_casualties(
                world,
                &anom.primary_ship_id,
                dmg_bp,
                raw_cas,
            )?;
            hull_damage_milli = hp_lost;
            casualties_persons = cas_lost;

            // Exclusive Relic Sample Drop: defeating Leviathan with HeavyTurretOrSpinalMount on engage,
            // OR surviving impact with onboard `FieldHospitalBioLab`!
            let defeated_with_guns = !brace_mode && prof.heavy_turret_cells >= 2;
            let harvested_with_biolab = prof.bio_lab_cells > 0;
            if defeated_with_guns || harvested_with_biolab {
                let sample_kind = if harvested_with_biolab {
                    RelicSampleKind::LeviathanBioLattice
                } else {
                    RelicSampleKind::ExoticGravityMarrow
                };
                let sample = mint_relic_sample(
                    world,
                    sample_kind,
                    &anom.owner,
                    &anom.primary_ship_id,
                    &anom.primary_ship_name,
                    &anom.to_system_id,
                    harvested_with_biolab,
                );
                highlights.push(format!(
                    "成功截获深空盲盒限定珍稀样本【{}】(`{}` · 可兑换 +{} 专精前沿科研突破点)！",
                    sample_kind.label_zh(),
                    sample.id,
                    fmt_milli(sample.rd_work_bonus),
                ));
                relic_dropped_id = Some(sample.id);
            }
        }

        // ==================== ARCHETYPE 3: ANCIENT DERELICT GHOST-ARK ====================
        BlindBoxArchetype::AncientDerelictGhostArk => {
            if brace_mode {
                highlights.push(
                    "全舰封舱静默擦过远古幽灵残骸外围，未派登舰队进入异星孢子污染舱段".into(),
                );
                hull_damage_milli = 0;
                casualties_persons = 0;
            } else {
                // Embarked Marine & Civilian tech teams board the ancient hull!
                let hangar_mult_bp: i64 = if prof.shuttle_hangar_cells > 0 {
                    13_500
                } else {
                    10_000
                };
                let scale_mult: i64 = match prof.layout.chassis {
                    BlockChassisTier::Small => 1,
                    BlockChassisTier::Medium => 2,
                    BlockChassisTier::Capital => 4,
                    BlockChassisTier::Titan => 6,
                };
                let (stock_owner, stock_loc) =
                    deposit_stock_target_for_owner(world, &anom.owner, &anom.to_system_id);
                for (res, base_q) in [("superconductors", 12i64), ("composites", 16)] {
                    let q = Milli::from_int(base_q * scale_mult).mul_bp(hangar_mult_bp);
                    world.assets.add_stock(
                        stock_owner.clone(),
                        stock_loc.clone(),
                        ItemKey::resource(res),
                        None,
                        q,
                    )?;
                    physical_loot.insert(res.to_string(), q);
                }

                // `FieldHospitalBioLab` completely prevents alien pathogen casualties!
                let pathogen_cas = if prof.bio_lab_cells > 0 {
                    highlights.push(
                        "战地医院与异星生物实验室启动三级负压洗消隔离，登舰队实现零异星病原体减员！"
                            .into(),
                    );
                    0
                } else {
                    let boarding_pool = (prof.embarked_marines + prof.embarked_civilians / 10)
                        .max(prof.embarked_naval_crew);
                    let loss = (boarding_pool / 45).max(3);
                    highlights.push(
                        "舰上未配置异星生物实验室，登舰工程队遭遇远古休眠孢子感染出现非战斗减员"
                            .into(),
                    );
                    loss
                };

                let (hp_lost, cas_lost) = apply_hull_damage_and_conserved_casualties(
                    world,
                    &anom.primary_ship_id,
                    160,
                    pathogen_cas,
                )?;
                hull_damage_milli = hp_lost;
                casualties_persons = cas_lost;

                let sample = mint_relic_sample(
                    world,
                    RelicSampleKind::AncientFireControlCore,
                    &anom.owner,
                    &anom.primary_ship_id,
                    &anom.primary_ship_name,
                    &anom.to_system_id,
                    prof.bio_lab_cells > 0,
                );
                highlights.push(format!(
                    "陆战与工程队从幽灵舰中央主脑井拆回【{}】(`{}` · +{} 科研突破点)！",
                    sample.kind.label_zh(),
                    sample.id,
                    fmt_milli(sample.rd_work_bonus),
                ));
                relic_dropped_id = Some(sample.id);
            }
        }

        // ==================== ARCHETYPE 4: EXOTIC RADIATION & GRAVITY-SHEAR STORM ====================
        BlindBoxArchetype::ExoticRadiationGravityStorm => {
            let shielding_score = prof.citadel_vault_cells * 1_500
                + prof.radiator_wing_cells * 1_350
                + prof.honeycomb_cells * 850
                + prof.bio_lab_cells * 1_600
                + if brace_mode { 1_800 } else { 0 };
            let exposure_penalty =
                prof.open_megabay_cells * 1_150 + prof.empty_corridor_cells * 900;

            let well_buffered = shielding_score >= exposure_penalty + 3_200;
            if well_buffered {
                highlights.push(format!(
                    "重装甲核心井 ({} 格)、散热翼阵 ({} 格) 与蜂窝隔舱有效屏蔽高能粒子流",
                    prof.citadel_vault_cells, prof.radiator_wing_cells
                ));
            } else {
                highlights.push(format!(
                    "无隔墙通高巨舱 ({} 格) 遭异星强辐射与引力湍流穿透，舱内人员发病率与热应力上升",
                    prof.open_megabay_cells
                ));
            }

            let dmg_bp: u32 = if well_buffered {
                180
            } else if brace_mode {
                620
            } else {
                1_280
            };

            let mut raw_cas: i64 = if well_buffered {
                0
            } else {
                let onboard =
                    prof.embarked_naval_crew + prof.embarked_marines + prof.embarked_civilians;
                ((onboard * (1 + prof.open_megabay_cells as i64)) / 180).max(2)
            };
            if prof.bio_lab_cells > 0 {
                raw_cas = (raw_cas * 30) / 100;
                highlights.push("战地医院辐射病特效血浆救治使辐射致死率直降 70%".into());
            }
            if brace_mode {
                raw_cas = (raw_cas * 45) / 100;
            }
            let (hp_lost, cas_lost) = apply_hull_damage_and_conserved_casualties(
                world,
                &anom.primary_ship_id,
                dmg_bp,
                raw_cas,
            )?;
            hull_damage_milli = hp_lost;
            casualties_persons = cas_lost;

            if !brace_mode && (prof.fire_control_cells > 0 || prof.bio_lab_cells > 0) {
                let sample = mint_relic_sample(
                    world,
                    RelicSampleKind::ExoticRadiationFluxSample,
                    &anom.owner,
                    &anom.primary_ship_id,
                    &anom.primary_ship_name,
                    &anom.to_system_id,
                    prof.bio_lab_cells > 0,
                );
                highlights.push(format!(
                    "实测捕获风暴奇点频谱，封存【{}】(`{}`)！",
                    sample.kind.label_zh(),
                    sample.id
                ));
                relic_dropped_id = Some(sample.id);
            }
        }
    }

    let loot_desc = if physical_loot.is_empty() && bounty_cash == Milli::ZERO && relic_dropped_id.is_none()
    {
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
        if world.governance.voyager_book.charters.contains_key(house_id) {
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
            "未知的专精科研战线 `{target_frontier_raw}`（可选: KeelGravityMaterials | MagneticTorchPropulsion | ThermalSuperconductors | FireControlSupercomputing | HeavyNavalOrdnance | ClosedLoopBiosphere）"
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

    // 1.35x domain resonance bonus when matched to the sample's primary physical/biological frontier!
    let effective_work = if target_frontier == sample.kind.recommended_frontier() {
        sample.rd_work_bonus.mul_bp(13_500)
    } else {
        sample.rd_work_bonus
    };

    // Ensure `patent_ecosystem` frontier plan is initialized even on bare unit-test worlds
    patent_ecosystem::ensure_patent_ecosystem_initialized(world);
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let thresholds = world.rules_cfg.rd_gen_metric_thresholds_bp;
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
        while entry.own_gen < 6 {
            let req = patent_ecosystem::frontier_work_required(entry.own_gen);
            if entry.progress >= req {
                entry.progress -= req;
                entry.own_gen += 1;
                entry.mil_spec_gen = entry.mil_spec_gen.max(entry.own_gen);
            } else {
                break;
            }
        }
        let add_fom_bp = ((effective_work.raw() / 1_000) * 18) / 10;
        entry.figure_of_merit_bp =
            (entry.figure_of_merit_bp.max(10_000) + add_fom_bp).min(spec_cap);
        entry.empirical_samples = entry.empirical_samples.saturating_add(6);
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
    let (cat, _sub, mat_fam, proc_id) = target_frontier.component_mapping();
    let law_dom = cat.governing_law();
    if let Some(corp) = world.corps.get_mut(&target_corp_id) {
        if let Some(law) = corp.science.physics_laws.get_mut(&law_dom) {
            law.fit_precision_bp = (law.fit_precision_bp + 950).min(10_000);
            law.empirical_test_count += 1;
        }
        if let Some(mat) = corp.science.materials.get_mut(&mat_fam) {
            mat.characterization_bp = (mat.characterization_bp + 1_100).min(10_000);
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
                proj.progress += Milli::from_int(55);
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
        if !seat_owns_blind_box_item(world, seat, &a.owner) {
            continue;
        }
        let can_afford_detour_fuel = a.group_ship_ids.iter().all(|sid| {
            world
                .assets
                .ships
                .get(sid)
                .is_none_or(|sh| sh.hp_milli <= 0 || sh.fuel_ratio_bp >= u32::from(a.detour_extra_fuel_bp))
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
pub fn plan_ai_blind_box_sample_redemptions(world: &WorldV2) -> Vec<(Seat, crate::v2::types::SeatCommand)> {
    let mut cmds = Vec::new();
    for sample in world.contracts.blind_box_book.relic_samples.values() {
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
                    if cmds.len() >= 2 {
                        break;
                    }
                }
            }
            OwnerId::Polity(pid) => {
                if world
                    .polities
                    .get(pid)
                    .is_some_and(|p| !p.defeated && matches!(p.controller, ControllerKind::Ai { .. }))
                {
                    cmds.push((
                        Seat::Lord {
                            polity_id: pid.clone(),
                        },
                        crate::v2::types::SeatCommand::RedeemBlindBoxSampleForRd {
                            sample_id: sample.id.clone(),
                            target_frontier,
                        },
                    ));
                    if cmds.len() >= 2 {
                        break;
                    }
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
                    if cmds.len() >= 2 {
                        break;
                    }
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
        // Below min_remoteness_bp => safe only, zero hazard weights
        let safe_only = roll_blind_box_weights_with_host(
            &mut host,
            i64::from(bcfg.min_remoteness_bp) - 100,
            8_000,
            6_000,
            6_000,
        )
        .expect("V2LuaPolicyHost must return blind-box encounter weights");
        assert_eq!(safe_only, [10_000, 0, 0, 0, 0]);

        // Above min_remoteness_bp => matches JSON safe_passage_base_weight & positive archetype weights
        let remote_w = roll_blind_box_weights_with_host(&mut host, 8_500, 8_000, 6_000, 6_000)
            .expect("V2LuaPolicyHost must return remote blind-box encounter weights");
        assert_eq!(remote_w[0], bcfg.safe_passage_base_weight);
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
