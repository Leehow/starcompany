//! Zero-Leakage Role-Specific Privacy Projection (`SeatView`) & Dirty-Section Diffing.
//!
//! Strict privacy & non-interference invariants:
//! - `world.rng_secret` is NEVER read or included in any `SeatView`.
//! - `Governor::greed_bp` and `Governor::death_month` are NEVER exposed to any player seat.
//! - `Governor::last_month_skim`, `cumulative_skim`, and `GovernorEstate` balance are hidden
//!   unless `Audit` completed with a 1-month lag (`now_month > audited_reveal_month`), and even
//!   then are visible ONLY to the Lord seat (never Corp).
//! - `GovCandidate::greed_bp` is NEVER exposed (only `trait_hint`).
//! - `NobleHouse::next_handover_month` is NEVER exposed; exact `loyalty_bp` / `treasury` /
//!   `tax_arrears` are visible to Lord ONLY while Corp sees only the 5-tier `stance_label`.
//! - Corp `bom_cost_paid`, blueprint `estimated_cost` / `material_bom`, and filing `cogs` /
//!   `gross_profit` are HIDDEN from Lord unless `world.charter.audit_right == true`.
//! - Lord detailed fiscal breakdown (treasury, revenue lines, war bonds, planet routing) and
//!   private pop/reserve breakdowns are HIDDEN from Corp.
//! - Sealed `ConcessionAuction::corp_bid`, `active_kickbacks`, and `active_house_deals` are
//!   visible to Corp ONLY (never leaked to Lord).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::milli::Milli;
use crate::v2::corp_industry::hull_slot_layout_with_data;
use crate::v2::corp_science::{
    estimated_law_sweet_spot_bp_with_data,
    sample_law_curve_for_view_with_data, LawCurveSampleView,
};
use crate::v2::military::is_warship;
use crate::v2::types::{
    fnv1a64, AccountId, AssemblyYardState, BlueprintSlotInstallV2, BranchFacilityV2,
    ColonizationStage, ComponentCategory, ComponentDevStage, ComponentSpecsV2, ComponentTestReport,
    ControllerKind, CorpDoctrine, DeliveryLotStatus, DiplomaticState, DomesticFirm,
    EmpireWonderKind, EmpiricalSamplePoint, FirmSector, FleetDoctrine, HouseStance, HullClass,
    HullSlotDefV2, ImperialBuildJob, ImperialProjectKind, LocationId,
    LogisticsConvoyV2, MaterialGapNotice, MaterialPurchaseOrder,
    MaterialFamily, OwnerId, PatentRecordV2, PhysicsDomain, PlanetBuildJob, PlanetBuildingKind,
    PlanetDevFocus, PlanetDistrictKind, PlanetEconomySnapshot, PlanetGovernance, PlanetTaxPolicy,
    PollTaxTier, ProcurementStatus, RfqStatus, Seat, ShipOriginV2, SmugglingLevel, TariffPolicy,
    VassalAgreement, WarGoal, WonderProgress, WorkshopLineState, WorkshopOrderTaskV2, WorldV2,
    YardScale, canonical_war_key, MAX_GOV_RETENTION_BP, PERSONS_PER_POP,
    PLANET_RECLAMATION_COST_TRADE,
};

mod hud;
pub use hud::*;

// ============================= Root SeatView =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatView {
    #[serde(default)]
    pub hud_pulse: ViewHudPulse,
    #[serde(default)]
    pub history_series: ViewHistorySeries,
    pub schema_version: u32,
    pub room_id: String,
    pub map_seed: String,
    pub seat: Seat,
    pub day: u64,
    pub month: u32,
    pub day_of_month: u32,
    pub date: String,
    pub game_over_reason: Option<String>,
    pub galaxy: ViewGalaxy,
    pub polities: Vec<ViewPolitySummary>,
    pub governance: ViewGovernance,
    pub fiscal: ViewFiscal,
    pub markets: ViewMarkets,
    pub corp: ViewCorpSummary,
    pub contracts: ViewContracts,
    pub military: ViewMilitary,
    pub charter: ViewCharter,
    pub survey_agency: Option<ViewSurveyAgency>,
    // --- [phase2-patent-ecosystem] ---
    #[serde(default)]
    pub patent_ecosystem: crate::v2::patent_ecosystem::ViewPatentEcosystem,
    // --- [p3-blindbox-century] ---
    #[serde(default)]
    pub blind_box: crate::v2::blind_box::ViewBlindBoxBook,
    // --- [p4b-regional-yards] ---
    #[serde(default)]
    pub regional_shipyards: crate::v2::regional_shipyards::ViewRegionalShipyardsBook,
    // --- [p4c-rebellion-parliament] ---
    #[serde(default)]
    pub regime_and_parliament: crate::v2::rebellion_regime::ViewRegimeAndParliament,
    // --- [p5a-swarm-multicorp] ---
    #[serde(default)]
    pub void_swarm: crate::v2::void_swarm::ViewVoidSwarmCrisis,
    // --- [wild-deep-space-factions] ---
    #[serde(default)]
    pub wild_factions: crate::v2::wild_factions::ViewWildFactionsSummary,
    // --- [lord-social-science] ---
    #[serde(default)]
    pub society: crate::v2::society::ViewSociety,
    // --- [multideck-ship-v2] Shared static chassis deck geometries (sent ONCE per SeatView, zero fleet duplication!) ---
    #[serde(default)]
    pub deck_geometries: BTreeMap<String, crate::v2::ship::DeckGeometryCanvas>,
    pub lord_tutorial: ViewLordTutorial,
    /// Zero-recompile Lua-projected UI panel extensions (`scripts/v2/ui/view_extensions.lua`),
    /// strictly isolated per seat and diffed via `"ui_ext"` WebSocket patches!
    #[serde(default)]
    pub ui_ext: BTreeMap<String, serde_json::Value>,
    /// Unified live timed work-order & interstellar dispatch queue (zero instant actions; fair cancellation).
    #[serde(default)]
    pub timed_ops: Vec<crate::v2::timed_ops::ViewTimedOpItem>,
    pub recent_logs: Vec<String>,
    pub view_hash: String,
}

// ============================= Survey Agency & Settlement Quotes =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSurveyShip {
    pub id: String,
    pub name: String,
    pub capability_bp: u32,
    pub origin: String,
    pub assigned_system_id: Option<String>,
    #[serde(default)]
    pub current_system_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSurveyOrder {
    pub id: String,
    pub system_id: String,
    pub system_name: String,
    pub tier: String,
    pub fee_paid: Milli,
    pub funding_mult_bp: u32,
    pub progress_bp: u32,
    pub daily_rate_bp: u32,
    pub eta_days: u32,
    pub assigned_ship_id: Option<String>,
    pub assigned_ship_name: Option<String>,
    pub queued: bool,
    #[serde(default)]
    pub transit_days_left: u32,
    #[serde(default)]
    pub transit_total_days: u32,
    #[serde(default)]
    pub discovery_stage: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSurveyShipOrder {
    pub id: String,
    pub polity_id: String,
    pub agency_name: String,
    pub hull_class: HullClass,
    pub min_capability_bp: u32,
    pub reward_trade: Milli,
    pub expires_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSurveyTierQuote {
    pub tier: String,
    pub label: String,
    pub fee: Milli,
    pub funding_mult_bp: u32,
    pub est_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSurveyAgency {
    pub name: String,
    pub cash: Milli,
    pub crew_skill_bp: u32,
    pub completed_surveys: u32,
    pub ships: Vec<ViewSurveyShip>,
    pub orders: Vec<ViewSurveyOrder>,
    pub active_ship_offer: Option<ViewSurveyShipOrder>,
    pub pending_shipyard_orders: u32,
    pub tier_quotes: Vec<ViewSurveyTierQuote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSystemSettleQuote {
    pub can_settle: bool,
    pub target_planet_id: Option<String>,
    pub target_planet_name: Option<String>,
    pub claim_cost: Milli,
    pub reclamation_cost: Milli,
    pub freight_cost: Milli,
    pub direct_total_cost: Milli,
    pub gov_total_cost: Milli,
    pub feudal_lord_cost: Milli,
    pub direct_eff_bp: u32,
    pub gov_min_eff_bp: u32,
    pub gov_max_eff_bp: u32,
    pub feudal_eff_bp: u32,
    pub noble_garrison_ships: u32,
    // --- [gov-charter-dev] ---
    #[serde(default)]
    pub feudal_charter_fee_to_lord: Milli,
    #[serde(default)]
    pub feudal_noble_physical_cost: Milli,
    #[serde(default)]
    pub feudal_charter_fees_by_due_bp: BTreeMap<u16, Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTutorialStep {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub target_tab: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewLordTutorial {
    pub active: bool,
    pub skipped: bool,
    pub completed: bool,
    pub reward_claimed: bool,
    pub current_step: u8,
    pub all_core_done: bool,
    pub steps: Vec<ViewTutorialStep>,
}

// ============================= Galaxy =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSystemResource {
    pub resource_id: String,
    pub total_capacity: Milli,
    pub max_richness_bp: u32,
    pub has_concession: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDeposit {
    pub id: String,
    pub resource_id: String,
    pub remaining_reserve: Milli,
    pub base_capacity: Milli,
    pub infra_level: u8,
    pub richness_bp: u32,
    pub concession_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDistrictSpec {
    pub kind: PlanetDistrictKind,
    pub name: String,
    pub cost_trade: i64,
    pub build_months: u8,
    pub jobs_persons: i64,
    pub housing_persons: i64,
    pub energy_upkeep: i64,
    pub primary_output_res: Option<String>,
    pub primary_output_units: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBuildingSpec {
    pub kind: PlanetBuildingKind,
    pub name: String,
    pub cost_trade: i64,
    pub build_months: u8,
    pub jobs_persons: i64,
    pub inputs: Vec<(String, i64)>,
    pub outputs: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFirmSectorSpec {
    pub sector: FirmSector,
    pub name: String,
    pub company_suffix: String,
    pub default_tax_bp: u16,
    pub inputs: Vec<(String, i64)>,
    pub outputs: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewImperialProjectSpec {
    pub kind: ImperialProjectKind,
    pub name: String,
    pub cost_trade: i64,
    pub build_months: u8,
    pub max_level: u8,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewEmpireWonderSpec {
    pub kind: EmpireWonderKind,
    pub name: String,
    pub cost_trade: i64,
    pub build_months: u8,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlanet {
    pub id: String,
    pub system_id: String,
    pub name: String,
    pub planet_class: String,
    pub habitable: bool,
    pub stage: ColonizationStage,
    pub owner_polity: Option<String>,
    pub population: i64,
    pub infra_score_bp: u32,
    pub stability_bp: i32,
    pub happiness_bp: i32,
    pub crime_bp: i32,
    pub governance_mode: String,
    pub cached_hops: Option<u32>,
    pub deposits: Vec<ViewDeposit>,
    // --- Continuous Natural Endowment, Local Industrial Protection & Independent Firms (pure Rust!) ---
    pub endowment: crate::v2::types::PlanetResourceEndowment,
    #[serde(default)]
    pub surface: Option<crate::v2::planet_surface::PlanetSurfaceProfile>,
    pub industry_policy: crate::v2::types::LocalIndustryPolicy,
    pub local_wage_milli: Milli,
    pub anti_takeover_active: bool,
    pub max_districts: u16,
    pub used_districts: u16,
    pub max_building_slots: u8,
    pub used_building_slots: u8,
    pub districts: BTreeMap<PlanetDistrictKind, u16>,
    pub buildings: Vec<PlanetBuildingKind>,
    pub queue: Vec<PlanetBuildJob>,
    #[serde(default)]
    pub construction_refunds: BTreeMap<String, Milli>,
    pub firms: Vec<DomesticFirm>,
    pub civic_projects: BTreeMap<ImperialProjectKind, u8>,
    pub civic_queue: Vec<ImperialBuildJob>,
    pub focus: PlanetDevFocus,
    pub last_ai_note: String,
    pub economy: PlanetEconomySnapshot,
    pub tax: PlanetTaxPolicy,
    pub effective_poll_tier: PollTaxTier,
    pub effective_poll_bp: u16,
    pub effective_industry_bp: u16,
    pub effective_city_consumption_tax_bp: u16,
    pub effective_sector_taxes_bp: BTreeMap<FirmSector, u16>,
    pub direct_rule_eff_bp: u32,
    pub direct_rule_admin_est: Milli,
    // --- [gov-charter-dev] ---
    #[serde(default)]
    pub direct_rule_dev_eff_bp: u32,
    #[serde(default)]
    pub direct_rule_build_freight_bp: u32,
    #[serde(default)]
    pub direct_rule_approval_lag_months: u8,
    #[serde(default)]
    pub enfeoff_charter_fee_to_lord: Milli,
    #[serde(default)]
    pub enfeoff_charter_fees_by_due_bp: BTreeMap<u16, Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBorderEdge {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub is_rival_border: bool,
    pub is_war_border: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPolityTerritory {
    pub polity_id: String,
    pub color: String,
    pub label_x: i32,
    pub label_y: i32,
    pub frontier_edges: Vec<ViewBorderEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSystem {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub star_class: String,
    pub neighbors: Vec<String>,
    pub owner_polity: Option<String>,
    pub occupied_by: Option<String>,
    #[serde(default)]
    pub orbital_control_by: Option<String>,
    #[serde(default)]
    pub orbital_stance: Option<String>,
    pub starbase_hp: i64,
    pub starbase_max_hp: i64,
    pub is_chokepoint: bool,
    pub is_contested_frontier: bool,
    pub engagement_width: u32,
    pub blockaded_days: u32,
    /// Fog-of-war visibility tier computed strictly in Rust:
    /// `"visible"` (active sensor + surveyed) | `"surveyed"` (explored chart) |
    /// `"sensor"` (adjacent unknown frontier, surveyable) | `"unexplored"` (deep fog).
    pub visibility: String,
    pub can_survey: bool,
    #[serde(default)]
    pub partial_survey_stage: u8,
    pub survey_order: Option<ViewSurveyOrder>,
    pub settle_quote: Option<ViewSystemSettleQuote>,
    pub habitable_planet_count: u8,
    pub uncolonized_habitable_count: u8,
    /// Pure-Rust aggregated resource summary for explored systems (empty under fog!).
    pub resource_summary: Vec<ViewSystemResource>,
    /// Pure-Rust imperial statecraft telemetry per explored system (strictly fog- & role-gated).
    pub monthly_tax: Option<Milli>,
    pub total_population_persons: i64,
    pub military_persons: Option<i64>,
    pub stationed_ship_count: u32,
    /// Pure-Rust BFS hops from viewer's capital & exact direct-rule tax efficiency (bp).
    pub capital_hops: Option<u32>,
    pub direct_rule_eff_bp: Option<u32>,
    /// First-principles interstellar space-time telemetry from viewer's capital system:
    /// straight-line Euclidean distance in milli-light-years (`1_000` = `1.000 ly`),
    /// pure vacuum speed-of-light delay (`1.0c`), fastest active comm channel & delay,
    /// warship space-fold transit days, and whether an active Subspace Relay is online here.
    #[serde(default)]
    pub distance_from_capital_mly: Option<u64>,
    #[serde(default)]
    pub light_speed_days: Option<u32>,
    #[serde(default)]
    pub comm_delay_days: Option<u32>,
    #[serde(default)]
    pub comm_channel: Option<String>,
    #[serde(default)]
    pub comm_channel_zh: Option<String>,
    #[serde(default)]
    pub fold_transit_days: Option<u32>,
    #[serde(default)]
    pub has_subspace_relay: bool,
    /// Precomputed bounded-Voronoi world-space polygon vertices `[[x, y], ...]` for Canvas painting.
    pub cell_poly: Vec<[i32; 2]>,
    pub planets: Vec<ViewPlanet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGalaxy {
    pub system_count: u16,
    pub empire_count: u8,
    pub map_hash: String,
    pub chokepoint_count: u32,
    pub survey_cost: Milli,
    pub claim_cost: Milli,
    pub colonize_cost: Milli,
    pub surveyed_count: u32,
    pub spiral_arms: u8,
    pub spiral_base_angle_milli: i32,
    pub spiral_twist_milli: i32,
    /// Viewer polity's live Space-Fold & Subspace Comms physical capability (from Gen 1..6 basic science).
    #[serde(default)]
    pub fold_gen: u8,
    #[serde(default)]
    pub fold_cruise_milli_c: u64,
    #[serde(default)]
    pub direct_comm_milli_c: u64,
    #[serde(default)]
    pub relay_comm_milli_c: u64,
    pub district_catalog: Vec<ViewDistrictSpec>,
    pub building_catalog: Vec<ViewBuildingSpec>,
    pub sector_catalog: Vec<ViewFirmSectorSpec>,
    pub civic_project_catalog: Vec<ViewImperialProjectSpec>,
    pub wonder_catalog: Vec<ViewEmpireWonderSpec>,
    pub systems: Vec<ViewSystem>,
    pub territories: Vec<ViewPolityTerritory>,
}

// ============================= Polities =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewWarSummary {
    pub other_polity: String,
    pub initiator: String,
    pub defender: String,
    pub start_day: u64,
    pub my_goal: WarGoal,
    pub enemy_goal: WarGoal,
    pub my_goal_switched: bool,
    pub defender_homeland_invaded: bool,
    pub defender_homeland_safe: bool,
    pub defender_counter_offensive: bool,
    pub can_switch_goal: bool,
    pub switch_block_reason: Option<String>,
    pub original_own_systems: u32,
    pub original_enemy_systems: u32,
    pub occupied_own_systems: u32,
    pub occupied_enemy_systems: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPolitySummary {
    pub id: String,
    pub name: String,
    pub color: String,
    pub is_player_lord: bool,
    pub controller_kind: String,
    pub capital_system_id: String,
    pub capital_planet_id: String,
    pub owned_system_count: u32,
    pub operational_planet_count: u32,
    pub total_population: i64,
    pub warship_count: u32,
    /// Only populated for the polity's own Lord seat or System; hidden from Corp and rivals.
    pub total_military_persons: Option<i64>,
    pub direct_domain_used: u16,
    pub direct_domain_limit: u16,
    pub over_domain: u16,
    pub diplomacy_with_player: Option<DiplomaticState>,
    #[serde(default)]
    pub active_war: Option<ViewWarSummary>,
    #[serde(default)]
    pub vassal_of: Option<VassalAgreement>,
    pub is_contacted: bool,
    pub defeated: bool,
    pub capital_occupied_months: u32,
    pub insolvent_months: u32,
    /// Only populated for the polity's own Lord seat or System; hidden from Corp and rivals.
    pub treasury: Option<Milli>,
}

// ============================= CK Governance =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewHouse {
    pub id: String,
    pub polity_id: String,
    pub name: String,
    pub crest_color: String,
    pub planet_id: String,
    pub head_name: String,
    pub generation: u16,
    pub handovers_completed: u16,
    /// 5-tier public stance label: "loyal" | "restive" | "defiant" | "ultimatum" | "revolting".
    pub stance_label: String,
    pub ultimatum_deadline_month: Option<u32>,
    pub fleet_id: Option<String>,
    /// Exact loyalty & financial internals visible ONLY to Lord (hidden from Corp!).
    pub loyalty_bp: Option<i32>,
    pub honors_bp: Option<i32>,
    pub tax_arrears: Option<Milli>,
    pub treasury: Option<Milli>,
    pub last_monthly_retention: Option<Milli>,
    pub fief_gdp: Option<Milli>,
    pub ai_note: Option<String>,
    #[serde(default)]
    pub influence_bp: Option<i32>,
}

/// Strictly redacted governor view:
/// NEVER exposes `greed_bp` or `death_month`.
/// Exposes audited skim & estate balance ONLY to Lord with 1-month audit lag!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGovernor {
    pub id: String,
    pub polity_id: String,
    pub name: String,
    pub planet_id: String,
    pub appointed_month: u32,
    pub term_end_month: u32,
    pub ability_bp: u16,
    pub loyalty_bp: i32,
    pub audit_completed: bool,
    /// Visible ONLY to Lord; None for Corp.
    pub proven_illicit: Option<Milli>,
    /// Delayed 1-month post-audit reveal ONLY to Lord; None before audit+1 month or for Corp!
    pub audited_last_month_skim: Option<Milli>,
    pub audited_cumulative_skim: Option<Milli>,
    pub audited_estate_balance: Option<Milli>,
    pub planet_gdp: Option<Milli>,
    pub ai_note: Option<String>,
}

/// Strictly omits `greed_bp` — shows only public `trait_hint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGovCandidate {
    pub id: String,
    pub name: String,
    pub ability_bp: u16,
    pub trait_hint: String,
    pub expected_salary: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewKickbackDemand {
    pub id: String,
    pub planet_id: String,
    pub gov_id: String,
    pub gov_name: String,
    pub concession_id: String,
    pub bribe_amount: Milli,
    pub royalty_evasion_bp: u16,
    pub created_month: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewHouseDealOffer {
    pub id: String,
    pub house_id: String,
    pub house_name: String,
    pub planet_id: String,
    pub is_arms_contraband: bool,
    pub ship_role: String,
    pub hull_class: HullClass,
    pub reward_trade: Milli,
    pub expires_day: u64,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlanetGov {
    #[serde(default)]
    pub local_treasury: Option<Milli>,
    pub planet_id: String,
    pub mode: String,
    pub house_id: Option<String>,
    pub due_bp: Option<u16>,
    pub gov_id: Option<String>,
    pub local_retention_bp: Option<u16>,
    pub gov_eff_bp: Option<u32>,
    pub gov_min_eff_bp: Option<u32>,
    pub gov_max_eff_bp: Option<u32>,
    pub gov_capital_take_bp: Option<u32>,
    pub feudal_eff_bp: u32,
    pub feudal_locked: bool,
    /// Authoritative backend permission matching `planetary::assert_lord_may_manage_planet`.
    #[serde(default = "default_true_bool")]
    pub lord_can_manage: bool,
    /// Authoritative backend permission matching `planetary::invest_planet`.
    #[serde(default = "default_true_bool")]
    pub lord_can_invest: bool,
    pub cached_hops: u32,
    pub effective_hops: u32,
    /// Lord-only fiscal telemetry per planet; None for Corp.
    pub last_tax_gross: Option<Milli>,
    pub last_tax_remitted: Option<Milli>,
    pub last_admin_cost: Option<Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGovernance {
    pub planets: Vec<ViewPlanetGov>,
    pub houses: Vec<ViewHouse>,
    pub governors: Vec<ViewGovernor>,
    /// Lord-only candidate pool (without hidden `greed_bp`); empty for Corp.
    pub candidates: Vec<ViewGovCandidate>,
    pub tyranny_bp: Option<i32>,
    pub tyranny_months_left: Option<u32>,
    pub lord_tenure_ema_milli: Option<i64>,
    /// Corp-only secret political-business interactions; empty for Corp.
    pub active_kickbacks: Vec<ViewKickbackDemand>,
    pub active_house_deals: Vec<ViewHouseDealOffer>,
    // --- [phase2-voyager-nomads] ---
    #[serde(default)]
    pub voyager_book: crate::v2::voyagers::ViewVoyagerBook,
}

// ============================= Victoria 3 Fiscal & Tariffs =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTariffRow {
    pub resource_id: String,
    pub category: String,
    pub import_policy: TariffPolicy,
    pub export_policy: TariffPolicy,
    pub import_bp: i32,
    pub export_bp: i32,
    pub import_embargo: bool,
    pub export_embargo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlanetRouting {
    pub planet_id: String,
    pub depot_system_id: String,
    pub store_depot_bp: u16,
    pub sell_domestic_bp: u16,
    pub export_intl_bp: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewExternalFlow {
    pub month: u32,
    pub net_external_flow: Milli,
    pub internal_money_supply: Milli,
    pub zero_sum_residual: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFiscal {
    #[serde(default)]
    pub recurring_estimate: Option<Milli>,
    #[serde(default)]
    pub sla_estimate: Option<Milli>,
    #[serde(default)]
    pub demos:Vec<super::catalog::Demo>,
    #[serde(default)]
    pub demo_quotes:BTreeMap<String,super::catalog::DemoQuote>,
    #[serde(default)]
    pub demo_trials:BTreeMap<String,u64>,
    #[serde(default)]
    pub exchange: Option<super::exchange::Hall>,
    #[serde(default)]
    pub bank: Option<super::banking::BankView>,
    /// Public tax/tariff schedule visible to both Lord & Corp (Corp needs landed tariff costs).
    pub poll_tax_tier: PollTaxTier,
    pub consumption_tax_goods: BTreeSet<String>,
    pub city_consumption_tax_bp: u16,
    pub sector_tax_bp: BTreeMap<FirmSector, u16>,
    pub tariffs: Vec<ViewTariffRow>,
    pub shipping_cost_per_hop_milli: i64,
    /// Lord-only detailed fiscal breakdown (strictly None for Corp!).
    pub treasury: Option<Milli>,
    pub households_balance: Option<Milli>,
    pub domestic_corp_pool_balance: Option<Milli>,
    #[serde(default)]
    pub policy: Option<super::policy::Report>,
    #[serde(default)]
    pub active_wars: Vec<ViewWarSummary>,
    #[serde(default)]
    pub vassal_of: Option<VassalAgreement>,
    #[serde(default)]
    pub mobilization: Option<super::mobilization::Report>,
    pub war_bonds_issued: Option<Milli>,
    pub war_bond_cap: Option<Milli>,
    pub rd_monthly_subsidy: Option<Milli>,
    pub last_monthly_tax_revenue: Option<Milli>,
    pub last_city_consumption_tax: Option<Milli>,
    pub last_domestic_corp_tax: Option<Milli>,
    pub last_player_corp_tax: Option<Milli>,
    pub last_monthly_tariff_revenue: Option<Milli>,
    pub last_monthly_expense: Option<Milli>,
    pub wonders: Vec<WonderProgress>,
    pub planet_routing: Option<Vec<ViewPlanetRouting>>,
    pub depot_stocks: Option<Vec<ViewStockLine>>,
    pub recent_external_reports: Option<Vec<ViewExternalFlow>>,
}

// ============================= Dual Markets =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewOpenMarketPartner {
    pub polity_id: String,
    pub polity_name: String,
    pub color: String,
    #[serde(default)]
    pub is_trade_pact: bool,
    pub prices: BTreeMap<String, Milli>,
    pub landed_import: BTreeMap<String, Milli>,
    pub net_export: BTreeMap<String, Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewMarketRow {
    pub resource_id: String,
    pub category: String,
    pub base_price: Milli,
    pub domestic_price: Milli,
    pub international_price: Milli,
    pub corp_landed_import_price: Milli,
    pub corp_net_export_price: Milli,
    pub domestic_supply: Milli,
    pub domestic_demand: Milli,
    pub domestic_net: Milli,
    pub international_supply: Milli,
    pub international_demand: Milli,
    pub import_embargo: bool,
    pub export_embargo: bool,
    /// Signed month-over-month % change of domestic price in basis points (100 = +1.0%).
    pub domestic_change_bp: i32,
    /// Signed % deviation of domestic price vs base price in basis points.
    pub domestic_vs_base_bp: i32,
    /// Signed month-over-month % change of international/partner reference price in basis points (0 when closed).
    pub international_change_bp: i32,
    /// Signed `(domestic - international) / international` spread in bp (`None` when interstellar market is closed).
    pub dom_vs_intl_spread_bp: Option<i32>,
    /// Current active import/export tariff rates in basis points.
    pub import_tariff_bp: i32,
    pub export_tariff_bp: i32,
    /// Aggregate physical finished-goods inventory currently held across domestic operational firms.
    pub domestic_firm_stock: Milli,
    /// Lowest current ex-factory ask price among domestic operational firms holding stock.
    pub cheapest_firm_ask: Option<Milli>,
    pub cheapest_firm_name: Option<String>,
    /// Last <=12 settled monthly domestic prices (for zero-math SVG sparklines).
    pub domestic_history: Vec<Milli>,
    /// Last <=12 settled monthly partner/international prices (empty when interstellar market is closed).
    pub international_history: Vec<Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDomesticFirmListing {
    pub firm_id: String,
    pub name: String,
    pub planet_id: String,
    pub planet_name: String,
    pub sector: FirmSector,
    pub sector_zh: String,
    pub governance_mode: String,
    pub level: u16,
    pub capital_stock: Milli,
    pub installed_scale: Milli,
    pub efficiency_bp: u32,
    pub cumulative_output: Milli,
    pub specialization_months: u32,
    pub learning_bonus_bp: u32,
    pub labor_employed: i64,
    pub target_labor: i64,
    pub cash: Milli,
    pub valuation: Milli,
    pub unit_cost: Milli,
    pub ask_price: Milli,
    pub sales_volume: Milli,
    pub sales_share_bp: u16,
    pub utilization_bp: u32,
    pub net_profit: Milli,
    pub tax_rate_bp: u16,
    pub tax_paid: Milli,
    pub dividend_paid: Milli,
    pub capex_invested: Milli,
    pub player_corp_bp: u16,
    pub parent_firm_bp: u16,
    pub controller_id: Option<String>,
    pub supply_contract_player_corp: bool,
    pub anti_takeover_active: bool,
    pub output_inventory: BTreeMap<String, Milli>,
    pub status: String,
    pub ma_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewMarkets {
    pub interstellar_market_open: bool,
    pub signed_trade_pact_count: u32,
    pub open_market_partners: Vec<ViewOpenMarketPartner>,
    pub rows: Vec<ViewMarketRow>,
    /// All operational domestic competing firms in viewer's empire (for both Lord and Player B M&A/sourcing!).
    pub domestic_firms: Vec<ViewDomesticFirmListing>,
    pub price_history_index_bp: Vec<u32>,
    pub trade_gate_interventions: u32,
}

// ============================= Corp Summary =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintModel {
    MultiDeck,
    MacroBlock,
    Legacy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBlueprint {
    #[serde(default, rename = "modelKind", skip_serializing_if = "Option::is_none")]
    pub model_kind: Option<BlueprintModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck_layout: Option<crate::v2::ship::DeckLayout>,
    pub id: String,
    pub name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub parent_blueprint_id: Option<String>,
    pub block_number: u16,
    pub thruster_tier: u8,
    pub armor_tier: u8,
    pub weapon_tier: u8,
    pub automation_tier: u8,
    pub process_id: String,
    pub slots: Vec<BlueprintSlotInstallV2>,
    pub prototype_tested: bool,
    pub maturity_bp: u32,
    pub patent_id: Option<String>,
    pub dry_mass_milli: i64,
    pub wet_mass_milli: i64,
    pub max_structural_mass_milli: i64,
    pub power_gen_milli: i64,
    pub power_draw_milli: i64,
    pub heat_gen_milli: i64,
    pub heat_diss_milli: i64,
    pub accel_milli: i64,
    pub delta_v_milli: i64,
    pub armor_milli: i64,
    pub firepower_milli: i64,
    pub penetration_milli: i64,
    pub max_hp_milli: i64,
    pub cargo_cap_milli: i64,
    pub mining_yield_bp: u32,
    pub colony_speed_bp: u32,
    pub screen_bonus_bp: u32,
    pub weapon_doctrine: String,
    pub kinetic_firepower_milli: i64,
    pub thermal_firepower_milli: i64,
    pub missile_firepower_milli: i64,
    pub pd_intercept_milli: i64,
    pub kinetic_resist_bp: u32,
    pub thermal_resist_bp: u32,
    pub evasion_bp: u32,
    pub ew_power_bp: u32,
    pub ew_resist_bp: u32,
    pub damage_control_bp: u32,
    pub fleet_cmd_bp: u32,
    pub burst_rounds: u8,
    pub sustained_duty_bp: u32,
    pub supply_save_bp: u32,
    pub reliability_bp: u32,
    pub crew_nominal: u32,
    pub crew_min: u32,
    pub automation_bp: u32,
    pub labor_hours: u32,
    pub built_count: u32,
    /// Hidden from Lord unless `charter.audit_right == true`!
    pub estimated_cost: Option<Milli>,
    pub material_bom: Option<BTreeMap<String, Milli>>,
    pub part_bom: Option<BTreeMap<String, u32>>,
    // --- [lego-ship-architect] ---
    #[serde(default)]
    pub block_layout: Option<crate::v2::ship_blocks::MacroBlockLayout>,
    #[serde(default)]
    pub block_eval: Option<crate::v2::ship_blocks::MacroBlockEvaluation>,
    #[serde(default)]
    pub capabilities: crate::v2::ship_blocks::ShipCapabilities,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipyardJob {
    #[serde(default)]
    pub can_cancel: bool,
    #[serde(default)]
    pub spot_replacement: bool,
    #[serde(default)]
    pub materials_ordered: std::collections::BTreeMap<String,Milli>,
    #[serde(default)]
    pub materials_due: std::collections::BTreeMap<String,Milli>,
    #[serde(default)]
    pub staging_deadline_day: u64,
    #[serde(default)]
    pub material_orders: Vec<MaterialPurchaseOrder>,
    #[serde(default)]
    pub material_gaps: Vec<MaterialGapNotice>,
    pub id: String,
    pub blueprint_id: String,
    pub contract_id: Option<String>,
    pub lot_id: Option<String>,
    pub house_deal_id: Option<String>,
    pub deployment_mode: String,
    pub yard_scale: YardScale,
    pub hull_custom_name: Option<String>,
    pub keel_laid_day: u64,
    pub frozen_origin: Option<ShipOriginV2>,
    pub is_prototype_trial: bool,
    pub l2_parts_prestocked: u32,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub stage_index: u8,
    pub system_id: String,
    /// Hidden from Lord unless `charter.audit_right == true`!
    pub bom_cost_paid: Option<Milli>,
    // --- [phase0-clock-ledger] ---
    #[serde(default)]
    pub settlement_mode: crate::v2::types::SettlementMode,
    #[serde(default)]
    pub milestone_schedule: Option<crate::v2::types::RollingMilestoneSchedule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFactoryJob {
    pub id: String,
    pub workshop_id: String,
    pub item_id: String,
    pub process_id: Option<String>,
    pub quantity: u32,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub location_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPhysicsLaw {
    pub domain: PhysicsDomain,
    pub label_zh: String,
    pub fit_precision_bp: u32,
    pub allocated_weight_bp: u16,
    pub empirical_test_count: u32,
    pub uncertainty_band_bp: u32,
    pub estimated_sweet_spot_bp: i64,
    pub curve_points: Vec<LawCurveSampleView>,
    pub samples: Vec<EmpiricalSamplePoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewMaterialScience {
    pub family: MaterialFamily,
    pub label_zh: String,
    pub feed_resource: String,
    pub characterization_bp: u32,
    pub grade_unlocked: u8,
    pub allocated_weight_bp: u16,
    pub empirical_test_count: u32,
    pub estimated_safe_intensity_bp: i64,
    pub samples: Vec<EmpiricalSamplePoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewComponentDesign {
    pub id: String,
    pub name: String,
    pub category: ComponentCategory,
    pub allowed_zone: String,
    pub subtype: String,
    pub material_family: MaterialFamily,
    pub process_id: String,
    pub intensity_bp: u16,
    pub tuning_bp: u16,
    pub is_baseline_gen0: bool,
    pub stage: ComponentDevStage,
    pub revision: u16,
    pub tests_run: u16,
    pub empirical_fit_bp: u32,
    pub predicted_specs: ComponentSpecsV2,
    pub measured_specs: Option<ComponentSpecsV2>,
    pub last_report: Option<ComponentTestReport>,
    pub patent_id: Option<String>,
    pub built_units: u32,
    #[serde(default)]
    pub initial_teething_rel_bp: u32,
    #[serde(default)]
    pub target_mature_rel_bp: u32,
    #[serde(default)]
    pub upkeep_mult_bp: i64,
    #[serde(default)]
    pub bench_test_cycles: u32,
    #[serde(default)]
    pub sea_trial_cycles: u32,
    #[serde(default)]
    pub combat_stress_cycles: u32,
    #[serde(default)]
    pub fleet_operating_part_months: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDomainObservation {
    pub x1_bp: i64,
    pub x2_bp: i64,
    pub scale_bp: i64,
    pub material_idx: u8,
    pub y_bp: i64,
    pub heat_bp: i64,
    pub instability_bp: i64,
    pub failure_code: u8,
    pub noise_tier: u8,
    pub source_kind: u8,
    pub day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCosmicDomain {
    pub domain_id: String,
    pub label_zh: String,
    pub frontier_slug: String,
    pub active_tier: String,
    pub n_observations: u32,
    pub n_ok_observations: u32,
    pub mad_raw_bp: i64,
    pub residual_rms_bp: i64,
    pub monthly_failures: u32,
    pub coverage_hist: [u16; 16],
    pub slice: sc_v2_data::ops::fitting::SliceContext,
    pub slice_material_id: String,
    pub curve_points: Vec<sc_v2_data::ops::fitting::SliceCurvePoint>,
    pub recommended_probes: Vec<sc_v2_data::ops::fitting::RecommendedProbe>,
    pub anomaly_clusters: Vec<sc_v2_data::ops::fitting::AnomalyCluster>,
    pub pending_confirmation_tier: Option<String>,
    pub pending_confirmation_target: Option<(i64, i64)>,
    pub observations: Vec<ViewDomainObservation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpScience {
    #[serde(default)]
    pub fom_thresholds_bp: Vec<i64>,
    pub basic_monthly_budget: Milli,
    pub materials_monthly_budget: Milli,
    pub npc_tech_diffusion_bp: u32,
    pub unlocked_processes: Vec<String>,
    pub physics_laws: Vec<ViewPhysicsLaw>,
    pub materials: Vec<ViewMaterialScience>,
    pub components: Vec<ViewComponentDesign>,
    pub patents: Vec<PatentRecordV2>,
    #[serde(default)]
    pub maintenance_summary: crate::v2::types::CorpMaintenanceSummary,
    #[serde(default)]
    pub law_epoch: u32,
    #[serde(default)]
    pub probe_cost_cr: i64,
    #[serde(default)]
    pub cosmic_domains: Vec<ViewCosmicDomain>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewInstalledPartStatus {
    pub part_instance_id: String,
    pub category: ComponentCategory,
    pub component_id: String,
    pub component_name: String,
    pub subtype: String,
    pub revision: u16,
    pub quantity: u32,
    pub source_vendor_id: Option<String>,
    pub reliability_bp: u32,
    pub wear_bp: u16,
    pub condition: String,
    pub condition_zh: String,
    pub bills_upkeep: bool,
    pub upkeep_mult_bp: i64,
    pub operating_months: u32,
    pub last_month_upkeep_paid: Milli,
    #[serde(default)]
    pub maint_funding_bp: u32,
    #[serde(default)]
    pub effective_perf_bp: u32,
    #[serde(default)]
    pub dynamic_marginal_weight: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipMaintenanceStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_margin: Option<Milli>,
    pub builder_corp_id: String,
    pub builder_corp_name: String,
    pub hull_reliability_bp: u32,
    pub upkeep_mult_bp: i64,
    pub base_hull_sla_fee: Milli,
    pub last_month_sla_due: Milli,
    pub last_month_sla_paid: Milli,
    pub cumulative_sla_paid: Milli,
    pub deferred_months: u16,
    pub retired_parts_count: u32,
    pub destroyed_parts_count: u32,
    pub combat_malfunctions_suffered: u32,
    #[serde(default)]
    pub deferred_maint_perf_bp: u32,
    #[serde(default)]
    pub part_maint_budget_ratio_bp: u32,
    pub parts: Vec<ViewInstalledPartStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewToolingItem {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub cash_cost: i64,
    pub material_id: String,
    pub material_qty: i64,
    pub unlocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpShip {
    pub id: String,
    pub name: String,
    pub hull_class: HullClass,
    pub location_label: String,
    pub cargo_cap_milli: i64,
    pub mining_yield_bp: u32,
    pub colony_speed_bp: u32,
    pub assigned_concession_id: Option<String>,
    pub in_convoy: bool,
    pub origin: Option<ShipOriginV2>,
    // --- [lego-ship-architect] ---
    #[serde(default)]
    pub block_layout: Option<crate::v2::ship_blocks::MacroBlockLayout>,
    #[serde(default)]
    pub block_eval: Option<crate::v2::ship_blocks::MacroBlockEvaluation>,
    #[serde(default)]
    pub capabilities: crate::v2::ship_blocks::ShipCapabilities,
    // --- [phase2-space-city] ---
    #[serde(default)]
    pub space_city: Option<crate::v2::space_city::ViewShipSpaceCity>,
    // --- [p3-boarding-cutaway] ---
    #[serde(default)]
    pub boarding_campaign: Option<crate::v2::boarding_combat::ViewBoardingCampaign>,
    #[serde(default)]
    pub ship_chronicle: Vec<String>,
    #[serde(default)]
    pub cutaway_summary: Option<crate::v2::boarding_combat::ViewShipCutawaySummary>,
    // --- [p3-damage-limphome] ---
    #[serde(default)]
    pub regional_damage: Option<crate::v2::regional_combat::ViewShipRegionalDamage>,
    // --- [lifecycle-sla-maintenance] ---
    #[serde(default)]
    pub maintenance: Option<ViewShipMaintenanceStatus>,
    // --- [interior-fitout-refit-ui] ---
    #[serde(default)]
    pub interior_refit: Option<crate::v2::ship_blocks::ViewShipInteriorRefitSummary>,
    // --- [multideck-ship-v2] ---
    #[serde(default)]
    pub deck_runtime: Option<crate::v2::ship::ShipDeckRuntimeState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDamagedNavalShip {
    pub id: String,
    pub name: String,
    pub hull_class: HullClass,
    pub system_id: String,
    pub hp_milli: i64,
    pub max_hp_milli: i64,
    pub est_alloys_need: Milli,
    pub est_armor_need: Milli,
    #[serde(default)]
    pub damaged_parts_count: u32,
    #[serde(default)]
    pub destroyed_parts_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpTutorialStep {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub target_tab: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpTutorial {
    pub active: bool,
    pub skipped: bool,
    pub completed: bool,
    pub reward_claimed: bool,
    pub current_step: u8,
    pub all_core_done: bool,
    pub steps: Vec<ViewCorpTutorialStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRdProject {
    pub id: String,
    pub name: String,
    pub discipline: String,
    pub work_required: Milli,
    pub progress: Milli,
    pub assigned_teams: u32,
    pub monthly_cost: Milli,
    pub completed: bool,
    pub unlock_tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpFiling {
    pub month: u32,
    pub revenue: Milli,
    pub tax_paid: Milli,
    pub profit_share_paid: Milli,
    pub dividend_payable: Milli,
    /// Cost & profit internals hidden from Lord unless `charter.audit_right == true`!
    pub cogs: Option<Milli>,
    pub wages_and_opex: Option<Milli>,
    pub rd_expense: Option<Milli>,
    pub gross_profit: Option<Milli>,
    pub cash_closing: Option<Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewStockLine {
    pub location_label: String,
    pub item_id: String,
    pub process_id: Option<String>,
    pub lien_contract_id: Option<String>,
    pub quantity: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewInfraJob {
    #[serde(flatten)]
    pub job: super::types::CorpInfraBuildJob,
    pub eta_days: u32,
    pub refundable: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpSummary {
    #[serde(default)]
    pub infra_build_queue: Vec<ViewInfraJob>,
    pub id: String,
    pub name: String,
    pub host_polity_id: String,
    pub hq_system_id: String,
    pub controller_kind: String,
    pub shipyard_bays: u32,
    pub labor_per_day_per_bay: u32,
    pub rd_team_capacity: u32,
    pub unlocked_tags: BTreeSet<String>,
    pub receivership_active: bool,
    #[serde(default)]
    pub distress_months: u32,
    #[serde(default)]
    pub bank_overdue: Option<Milli>,
    #[serde(default)]
    pub recovery_cash_floor: Option<Milli>,
    pub matching_suspended_until_month: u32,
    pub total_deliveries: u32,
    #[serde(default)]
    pub unsold_hulls: Option<u32>,
    #[serde(default)]
    pub freighter_inquiry: bool,
    #[serde(default)]
    pub advance_purchases: Option<(u64,Milli)>,
    #[serde(default)]
    pub total_material_receivables: Option<Milli>,
    pub audit_cost_visible: bool,
    /// Financial internals visible to Corp, or to Lord only when `charter.audit_right == true`.
    pub cash: Option<Milli>,
    pub dividend_payable: Option<Milli>,
    pub wages_payable: Option<Milli>,
    pub rd_carryforward: Option<Milli>,
    pub cumulative_profit: Option<Milli>,
    pub blueprints: Vec<ViewBlueprint>,
    pub shipyard_jobs: Vec<ViewShipyardJob>,
    pub patent_count: u32,
    pub doctrine: CorpDoctrine,
    pub overtime_shift: bool,
    pub workforce_eff_bp: u32,
    pub branches: Vec<BranchFacilityV2>,
    /// Corp-only operational queues, science laws, prototypes, logistics & inventory (empty/None for Lord).
    pub factory_jobs: Vec<ViewFactoryJob>,
    pub rd_projects: Vec<ViewRdProject>,
    pub stocks: Vec<ViewStockLine>,
    pub recent_filings: Vec<ViewCorpFiling>,
    pub science: Option<ViewCorpScience>,
    pub workshops: Vec<WorkshopLineState>,
    pub workshop_tasks: Vec<WorkshopOrderTaskV2>,
    pub assembly_yards: Vec<AssemblyYardState>,
    pub tooling_catalog: Vec<ViewToolingItem>,
    pub unlocked_tooling: BTreeSet<String>,
    pub hull_layouts: BTreeMap<String, Vec<HullSlotDefV2>>,
    pub convoys: Vec<LogisticsConvoyV2>,
    pub auto_haul_concessions: bool,
    pub corp_ships: Vec<ViewCorpShip>,
    pub damaged_naval_ships: Vec<ViewDamagedNavalShip>,
    pub smuggling_level: SmugglingLevel,
    pub smuggling_heat_bp: Option<u32>,
    pub corp_bonds_issued: Option<Milli>,
    pub tutorial: Option<ViewCorpTutorial>,
    // --- [vanguard-elite-wargear] ---
    #[serde(default)]
    pub vanguard_workshop: Option<crate::v2::vanguard::ViewVanguardSummary>,
}

// ============================= Contracts =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRfqTender {
    pub id: String,
    pub buyer_polity: String,
    #[serde(default)]
    pub buyer_polity_name: String,
    pub title: String,
    pub hull_class: HullClass,
    pub quantity: u32,
    pub min_armor_milli: i64,
    pub min_firepower_milli: i64,
    pub min_delta_v_milli: i64,
    pub max_crew_nominal: u32,
    pub deadline_day: u64,
    pub price_cap_per_ship: Milli,
    pub matching_deadline_day: u64,
    pub corp_quote_unit_price: Option<Milli>,
    pub corp_quote_blueprint_id: Option<String>,
    // --- [p5a-swarm-multicorp] ---
    #[serde(default)]
    pub corp_quote_seller_id: Option<String>,
    #[serde(default)]
    pub corp_quote_seller_name: Option<String>,
    #[serde(default)]
    pub corp_quote_seller_polity_id: Option<String>,
    #[serde(default)]
    pub corp_quote_seller_polity_name: Option<String>,
    /// Populated ONLY when `charter.audit_right == true` (or viewer is Corp/System) and Corp has quoted.
    pub corp_audited_unit_cost: Option<Milli>,
    #[serde(default)]
    pub partner_available: bool,
    pub npc_anchor_name: String,
    pub npc_anchor_unit_price: Milli,
    pub is_requisition: bool,
    pub status: RfqStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDeliveryLot {
    pub lot_id: String,
    pub unit_price: Milli,
    pub advance_released: bool,
    pub progress_released: bool,
    pub retention_released: bool,
    pub build_job_id: Option<String>,
    pub delivered_ship_id: Option<String>,
    pub status: DeliveryLotStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewProcurement {
    pub id: String,
    pub buyer_polity: String,
    pub seller_is_player_corp: bool,
    pub seller_id: String,
    pub blueprint_id: Option<String>,
    pub hull_class: HullClass,
    pub total_price: Milli,
    pub tax_bp_at_award: u16,
    pub deadline_day: u64,
    pub is_requisition: bool,
    pub status: ProcurementStatus,
    pub lots: Vec<ViewDeliveryLot>,
    // --- [phase0-clock-ledger] ---
    #[serde(default)]
    pub settlement_mode: crate::v2::types::SettlementMode,
    #[serde(default)]
    pub milestone_schedule: Option<crate::v2::types::RollingMilestoneSchedule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewConcessionAuction {
    pub id: String,
    pub polity_id: String,
    pub deposit_id: String,
    pub planet_id: String,
    pub system_id: String,
    pub resource_id: String,
    pub term_months: u32,
    pub min_upfront: Milli,
    pub royalty_bp: u16,
    pub performance_bond: Milli,
    pub opens_month: u32,
    pub closes_month: u32,
    /// Rust-computed deposit base monthly capacity & realistic 85% suggested output commitment.
    pub deposit_capacity: Milli,
    pub suggested_committed_output: Milli,
    pub has_corp_bid: bool,
    /// Sealed bid visible ONLY to Corp until auction closes; None for Lord!
    pub my_sealed_bid: Option<(Milli, Milli)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewConcession {
    pub id: String,
    pub polity_id: String,
    pub deposit_id: String,
    pub planet_id: String,
    pub system_id: String,
    pub resource_id: String,
    pub holder_is_player_corp: bool,
    pub holder_name: String,
    pub term_months: u32,
    pub remaining_months: u32,
    pub royalty_bp: u16,
    pub committed_output: Milli,
    pub performance_bond: Milli,
    pub security_reserve: Milli,
    pub underperform_months: u8,
    pub blockaded_days_total: u32,
    pub status: crate::v2::types::ConcessionStatus,
    pub last_month_output: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewContracts {
    pub tenders: Vec<ViewRfqTender>,
    pub procurements: Vec<ViewProcurement>,
    pub auctions: Vec<ViewConcessionAuction>,
    pub concessions: Vec<ViewConcession>,
    pub survey_ship_orders: Vec<ViewSurveyShipOrder>,
    // --- [prototype-pitch-ai] ---
    #[serde(default)]
    pub pitch_book: ViewPitchBook,
    // --- [p3-blindbox-century] ---
    #[serde(default)]
    pub blind_box_book: crate::v2::blind_box::ViewBlindBoxBook,
}

// --- [prototype-pitch-ai] Privacy-Projected Blueprint Pitch, Negotiation & Sea-Trial Calibration Views ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewProgramBuildSchedule {
    pub structural_sections: u8,
    pub prototype_drydock_days: u32,
    pub slow_tempo_new_build_days: u32,
    pub modernization_refit_days: u32,
    pub modernization_refit_cost_bp: u16,
    pub monopoly_series_unit_price: Milli,
    pub modernization_refit_unit_price: Milli,
    /// Internal shipyard cost & slipway-day net profit hidden from Lord unless `charter.audit_right == true`!
    pub estimated_direct_cost: Option<Milli>,
    pub net_profit_per_slipway_day: Option<Milli>,
    pub refit_net_profit_per_slipway_day: Option<Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPitchProposal {
    pub id: String,
    pub corp_id: String,
    pub target_polity_id: String,
    pub blueprint_id: String,
    pub blueprint_name: String,
    pub hull_class: HullClass,
    pub pitch_kind: String,
    pub pitch_kind_label: String,
    pub tech_family_key: String,
    pub stage_kind: String,
    pub stage_label: String,
    pub negotiation_round: u8,
    pub initial_ask_price: Milli,
    pub current_ask_price: Milli,
    pub lord_counter_price: Option<Milli>,
    pub lord_counter_note: Option<String>,
    pub agreed_prototype_price: Option<Milli>,
    pub cost_overrun_share_bp: u16,
    pub uncertainty_bp: i64,
    pub predicted_firepower_milli: i64,
    pub predicted_dv_milli: i64,
    pub predicted_armor_milli: i64,
    pub predicted_max_hp_milli: i64,
    pub predicted_crew_nominal: u32,
    pub estimated_cost: Option<Milli>,
    pub schedule: ViewProgramBuildSchedule,
    pub prototype_contract_id: Option<String>,
    pub prototype_job_id: Option<String>,
    pub prototype_progress_pct: Option<u32>,
    pub prototype_ship_id: Option<String>,
    /// Populated ONLY AFTER prototype sea trial completes (NEVER leaks hidden bias beforehand!).
    pub measured_firepower_milli: Option<i64>,
    pub measured_dv_milli: Option<i64>,
    pub measured_armor_milli: Option<i64>,
    pub measured_max_hp_milli: Option<i64>,
    pub firepower_delta_bp: Option<i64>,
    pub dv_delta_bp: Option<i64>,
    pub armor_delta_bp: Option<i64>,
    pub composite_perf_delta_bp: Option<i64>,
    pub real_cost_delta_bp: Option<i64>,
    pub sea_trial_outcome: Option<String>,
    pub sea_trial_outcome_label: Option<String>,
    pub adjusted_ceiling_price: Option<Milli>,
    pub rect_cost: Option<Milli>,
    pub credibility_before_bp: Option<i64>,
    pub credibility_after_bp: Option<i64>,
    pub follow_on_budget: Option<Milli>,
    pub modernization_refit_slots: Option<u32>,
    pub reject_reason: Option<String>,
    pub merchant_converted: bool,
    pub bare_hull_core_stage: bool,
    pub pending_revision_directive: Option<String>,
    pub revision_count: u8,
    pub follow_on_truncated: bool,
    pub bare_hull_sold_to_buyer: Option<String>,
    pub outfitting_progress_pct: Option<u32>,
    pub is_lead_ship_refurbished: bool,
    pub admiralty_notes: Vec<String>,
    pub created_day: u64,
    pub updated_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewModernizationRefitJob {
    pub id: String,
    pub pitch_id: String,
    pub polity_id: String,
    pub ship_id: String,
    pub ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub target_blueprint_id: String,
    pub target_blueprint_name: String,
    pub contract_price: Milli,
    pub direct_cost_paid: Option<Milli>,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub progress_pct: u32,
    pub started_day: u64,
    pub estimated_days: u32,
    pub execution_style: String,
    pub execution_style_zh: String,
    pub shipyard_system_id: String,
    pub recall_transit_days_remaining: u32,
    pub inherited_reliability_bp: u32,
    pub changed_parts_summary: Vec<String>,
    pub old_parts_salvage_credit: Milli,
    pub rd_amortization_cost: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTestbedShip {
    pub ship_id: String,
    pub ship_name: String,
    pub hull_class: HullClass,
    pub mounted_component_id: Option<String>,
    pub mounted_component_name: Option<String>,
    pub cumulative_test_months: u32,
    pub cumulative_reliability_gain_bp: u32,
    pub was_secondhand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBareHullOutfittingJob {
    pub id: String,
    pub pitch_id: String,
    pub polity_id: String,
    pub ship_id: String,
    pub blueprint_name: String,
    pub hull_class: HullClass,
    pub revision_directive: Option<String>,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub progress_pct: u32,
    pub truncate_follow_on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewPitchBook {
    pub corp_credibility_bp: i64,
    pub calibrated_family_uncertainties_bp: BTreeMap<String, i64>,
    pub proposals: Vec<ViewPitchProposal>,
    pub active_refit_jobs: Vec<ViewModernizationRefitJob>,
    pub testbed_ships: Vec<ViewTestbedShip>,
    pub active_outfitting_jobs: Vec<ViewBareHullOutfittingJob>,
    /// Populated for Corp (or Lord with `charter.audit_right == true`).
    pub slipway_economics: Vec<crate::v2::ship_pitch::SlipwayClassEconomics>,
}

// ============================= Military =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTraining {
    pub id: String,
    pub label_zh: String,
    pub persons: i64,
    pub completed_days: u64,
    pub total_days: u64,
    pub refundable: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDemob {
    pub id: String,
    pub persons: i64,
    pub days_left: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPopPool {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub demob_queue: Vec<ViewDemob>,
    #[serde(default)]
    pub training_queue: Vec<ViewTraining>,
    #[serde(default)]
    pub ground_training_persons: i64,
    #[serde(default)]
    pub ground_garrison_persons: i64,
    pub planet_id: String,
    pub civilian_persons: i64,
    pub training_persons: i64,
    pub naval_reserve_persons: i64,
    pub demob_persons: i64,
    pub assigned_ship_persons: i64,
    pub total_persons: i64,
    pub monthly_drafted_persons: i64,
    pub monthly_draft_cap: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShip {
    pub id: String,
    pub name: String,
    pub owner_polity: Option<String>,
    pub hull_class: HullClass,
    pub hp_milli: i64,
    pub max_hp_milli: i64,
    pub crew_assigned: u32,
    pub crew_nominal: u32,
    pub crew_min: u32,
    /// Rust-computed exact `g(x) = x²` combat efficiency in bp (0 when `crew_assigned < crew_min`).
    pub crew_efficiency_bp: u32,
    pub training_bp: u32,
    pub fuel_ratio_bp: u32,
    pub supply_ratio_bp: u32,
    pub reliability_bp: u32,
    pub firepower_milli: i64,
    pub armor_milli: i64,
    pub accel_milli: i64,
    pub location_system_id: Option<String>,
    pub fleet_id: Option<String>,
    pub origin: Option<ShipOriginV2>,
    // --- [lego-ship-architect] ---
    #[serde(default)]
    pub block_layout: Option<crate::v2::ship_blocks::MacroBlockLayout>,
    #[serde(default)]
    pub block_eval: Option<crate::v2::ship_blocks::MacroBlockEvaluation>,
    #[serde(default)]
    pub capabilities: crate::v2::ship_blocks::ShipCapabilities,
    // --- [phase0-clock-ledger] ---
    #[serde(default)]
    pub cohorts: Vec<crate::v2::types::ShipOriginCohort>,
    // --- [phase2-space-city] ---
    #[serde(default)]
    pub space_city: Option<crate::v2::space_city::ViewShipSpaceCity>,
    // --- [p3-boarding-cutaway] ---
    #[serde(default)]
    pub boarding_campaign: Option<crate::v2::boarding_combat::ViewBoardingCampaign>,
    #[serde(default)]
    pub ship_chronicle: Vec<String>,
    #[serde(default)]
    pub cutaway_summary: Option<crate::v2::boarding_combat::ViewShipCutawaySummary>,
    // --- [p3-damage-limphome] ---
    #[serde(default)]
    pub regional_damage: Option<crate::v2::regional_combat::ViewShipRegionalDamage>,
    // --- [lifecycle-sla-maintenance] ---
    #[serde(default)]
    pub maintenance: Option<ViewShipMaintenanceStatus>,
    // --- [interior-fitout-refit-ui] ---
    #[serde(default)]
    pub interior_refit: Option<crate::v2::ship_blocks::ViewShipInteriorRefitSummary>,
    // --- [multideck-ship-v2] ---
    #[serde(default)]
    pub deck_runtime: Option<crate::v2::ship::ShipDeckRuntimeState>,
}

fn project_ship_maintenance_status(
    seat: &Seat,
    world: &WorldV2,
    ship_id: &str,
) -> Option<ViewShipMaintenanceStatus> {
    let rec = world.assets.ship_maintenance.get(ship_id)?;
    let builder_name = world
        .corps
        .get(&rec.builder_corp_id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| rec.builder_corp_id.clone());
    let data = world.data();
    let luts = world.luts();
    let parts: Vec<ViewInstalledPartStatus> = rec
        .active_parts
        .iter()
        .map(|p| {
            let mult = if p.condition.bills_monthly_upkeep() {
                (crate::v2::types::reliability_upkeep_mult_bp_with_bundle(
                    data,
                    luts,
                    p.reliability_bp,
                    p.wear_bp,
                ) * p.condition.condition_upkeep_mult_bp_with_data(data))
                    / 10_000
            } else {
                0
            };
            ViewInstalledPartStatus {
                part_instance_id: p.part_instance_id.clone(),
                category: p.category,
                component_id: p.component_id.clone(),
                component_name: p.component_name.clone(),
                subtype: p.subtype.clone(),
                revision: p.revision,
                quantity: p.quantity,
                source_vendor_id: p.source_vendor_id.clone(),
                reliability_bp: p.reliability_bp,
                wear_bp: p.wear_bp,
                condition: p.condition.as_str().to_string(),
                condition_zh: p.condition.label_zh().to_string(),
                bills_upkeep: p.condition.bills_monthly_upkeep(),
                upkeep_mult_bp: mult,
                operating_months: p.operating_months,
                last_month_upkeep_paid: p.last_month_upkeep_paid,
                maint_funding_bp: p.maint_funding_bp,
                effective_perf_bp: p.effective_perf_bp,
                dynamic_marginal_weight:
                    crate::v2::types::part_maint_dynamic_marginal_weight_with_bundle(
                        data,
                        luts,
                        p.category,
                        p.maint_funding_bp,
                    ),
            }
        })
        .collect();
    Some(ViewShipMaintenanceStatus {
        service_margin: match seat {
            Seat::Corp { corp_id } if *corp_id == rec.builder_corp_id && world.clock.month_index() > 0 =>
                Some(parts.iter().fold(rec.last_month_sla_paid, |balance, part| balance - part.last_month_upkeep_paid)),
            _ => None,
        },
        builder_corp_id: rec.builder_corp_id.clone(),
        builder_corp_name: builder_name,
        hull_reliability_bp: rec.hull_reliability_bp,
        upkeep_mult_bp: crate::v2::types::reliability_upkeep_mult_bp_with_bundle(
            data,
            luts,
            rec.hull_reliability_bp,
            0,
        ),
        base_hull_sla_fee: rec.base_hull_sla_fee,
        last_month_sla_due: rec.last_month_sla_due,
        last_month_sla_paid: rec.last_month_sla_paid,
        cumulative_sla_paid: rec.cumulative_sla_paid,
        deferred_months: rec.deferred_months,
        retired_parts_count: rec.retired_parts_count,
        destroyed_parts_count: rec.destroyed_parts_count,
        combat_malfunctions_suffered: rec.combat_malfunctions_suffered,
        deferred_maint_perf_bp: rec.deferred_maint_perf_bp,
        part_maint_budget_ratio_bp: rec.part_maint_budget_ratio_bp,
        parts,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFleet {
    #[serde(default)]
    pub screen_status_zh: String,
    pub id: String,
    pub name: String,
    pub owner_polity: String,
    pub owner_house: Option<String>,
    pub system_id: String,
    pub route: Vec<String>,
    pub travel_days_left: u32,
    pub ship_ids: Vec<String>,
    pub ship_count: u32,
    pub total_command_size: u32,
    pub doctrine: FleetDoctrine,
    pub retreat_threshold_bp: u32,
    // --- [p3-damage-limphome] ---
    #[serde(default)]
    pub target_region_doctrine: String,
    #[serde(default)]
    pub target_region_doctrine_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBattle {
    pub id: String,
    pub system_id: String,
    #[serde(default)]
    pub system_name: String,
    pub attacker_polity: String,
    #[serde(default)]
    pub attacker_name: String,
    pub defender_polity: String,
    #[serde(default)]
    pub defender_name: String,
    pub started_day: u64,
    pub rounds: u32,
    pub attacker_losses: u32,
    pub defender_losses: u32,
    #[serde(default)]
    pub attacker_ship_count: u32,
    #[serde(default)]
    pub defender_ship_count: u32,
    #[serde(default)]
    pub attacker_hp_pct: u8,
    #[serde(default)]
    pub defender_hp_pct: u8,
    #[serde(default)]
    pub attacker_firepower_k: i64,
    #[serde(default)]
    pub defender_firepower_k: i64,
    #[serde(default)]
    pub viewer_is_involved: bool,
    #[serde(default)]
    pub viewer_fleet_ids: Vec<String>,
    #[serde(default)]
    pub recommended_aim_region: String,
    #[serde(default)]
    pub recommended_aim_label_zh: String,
    #[serde(default)]
    pub recommended_aim_reason_zh: String,
    #[serde(default)]
    pub intel_mult_summary_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBattleReport {
    pub id: String,
    pub system_id: String,
    pub system_name: String,
    pub attacker_polity: String,
    pub defender_polity: String,
    pub winner_polity: Option<String>,
    pub day: u64,
    pub rounds: u32,
    pub attacker_ships_lost: u32,
    pub defender_ships_lost: u32,
    pub attacker_crew_lost: i64,
    pub defender_crew_lost: i64,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewMilitary {
    /// Lord-only manpower & reserve breakdown; empty for Corp.
    pub pop_pools: Vec<ViewPopPool>,
    pub fleets: Vec<ViewFleet>,
    pub ships: Vec<ViewShip>,
    pub active_battles: Vec<ViewBattle>,
    pub recent_reports: Vec<ViewBattleReport>,
    // --- [p3-boarding-cutaway] ---
    #[serde(default)]
    pub active_boardings: Vec<crate::v2::boarding_combat::ViewBoardingCampaign>,
    #[serde(default)]
    pub boarding_targets: Vec<crate::v2::boarding_combat::ViewBoardingTargetOption>,
    // --- [peacetime-dual-use-ops] ---
    #[serde(default)]
    pub peacetime_ops: crate::v2::peacetime_ops::ViewPeacetimeOpsSummary,
    // --- [spear-shield-combat-intel] ---
    #[serde(default)]
    pub combat_intel: Vec<crate::v2::combat_intel::ViewEnemyCombatIntel>,
    // --- [ground-boarding-multi-branch] ---
    #[serde(default)]
    pub ground_warfare: crate::v2::ground_warfare::ViewGroundWarfareSummary,
    // --- [vanguard-elite-wargear] ---
    #[serde(default)]
    pub vanguard: crate::v2::vanguard::ViewVanguardSummary,
}

// ============================= Charter =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCharterProposal {
    pub id: String,
    pub proposer: Seat,
    pub corp_tax_bp: u16,
    pub profit_share_bp: u16,
    pub audit_right: bool,
    pub reserved_labor_bp: u16,
    pub arms_export: bool,
    pub created_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCharter {
    pub corp_tax_bp: u16,
    pub pending_tax_bp: Option<(u16, u64)>,
    pub profit_share_bp: u16,
    pub audit_right: bool,
    pub reserved_labor_bp: u16,
    pub arms_export: bool,
    pub last_tax_change_day: u64,
    pub pending_proposal: Option<ViewCharterProposal>,
}

// ============================= Projection Helpers =============================

fn controller_label(c: &ControllerKind) -> String {
    match c {
        ControllerKind::Human { .. } => "human".to_string(),
        ControllerKind::Ai { profile } => format!("ai:{profile}"),
    }
}

fn stance_label(s: HouseStance) -> (&'static str, Option<u32>) {
    match s {
        HouseStance::Loyal => ("loyal", None),
        HouseStance::Restive => ("restive", None),
        HouseStance::Defiant => ("defiant", None),
        HouseStance::Ultimatum { deadline_month } => ("ultimatum", Some(deadline_month)),
        HouseStance::Revolting => ("revolting", None),
    }
}

fn gov_mode_str(g: &PlanetGovernance) -> &'static str {
    match g {
        PlanetGovernance::DirectRule => "direct_rule",
        PlanetGovernance::FeudalFief { .. } => "feudal_fief",
        PlanetGovernance::AppointedGov { .. } => "appointed_gov",
        PlanetGovernance::Vacancy { .. } => "vacancy",
        PlanetGovernance::Revolt { .. } => "revolt",
    }
}

fn format_location(loc: &LocationId) -> String {
    match loc {
        LocationId::System(s) => format!("system:{s}"),
        LocationId::Depot(s) => format!("depot:{s}"),
        LocationId::InTransit { from, to } => format!("transit:{from}->{to}"),
        LocationId::TradeGate => "trade_gate".to_string(),
    }
}

fn build_war_summary(world: &WorldV2, viewer_polity_id: &str, other_id: &str) -> Option<ViewWarSummary> {
    let at_war = world
        .polities
        .get(viewer_polity_id)
        .and_then(|p| p.diplomacy.get(other_id))
        .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
    if !at_war {
        return None;
    }
    let key = canonical_war_key(viewer_polity_id, other_id);
    let war = world.ledger.wars.get(&key);
    let (
        initiator,
        defender,
        start_day,
        my_goal,
        enemy_goal,
        my_goal_switched,
        defender_homeland_invaded,
        defender_homeland_safe,
        defender_counter_offensive,
        original_own_systems,
        original_enemy_systems,
    ) = if let Some(w) = war {
        let is_defender = viewer_polity_id == w.defender;
        let home_safe = super::policy::is_defender_homeland_safe(world, w);
        let counter_off = w.defender_counter_offensive
            || (home_safe && super::policy::defender_in_enemy_territory(world, w));
        let orig_own = w
            .original_borders
            .values()
            .filter(|own| own.as_str() == viewer_polity_id)
            .count() as u32;
        let orig_enemy = w
            .original_borders
            .values()
            .filter(|own| own.as_str() == other_id)
            .count() as u32;
        (
            w.initiator.clone(),
            w.defender.clone(),
            w.start_day,
            if is_defender { w.defender_goal } else { w.initiator_goal },
            if is_defender { w.initiator_goal } else { w.defender_goal },
            if is_defender {
                w.defender_goal_switched
            } else {
                w.initiator_goal_switched
            },
            w.defender_homeland_invaded,
            home_safe,
            counter_off,
            orig_own,
            orig_enemy,
        )
    } else {
        (
            other_id.to_string(),
            viewer_polity_id.to_string(),
            0,
            WarGoal::DefeatInvader,
            WarGoal::Annex,
            false,
            false,
            true,
            false,
            0,
            0,
        )
    };

    let occupied_own_systems = world
        .galaxy
        .systems
        .values()
        .filter(|s| {
            s.owner_polity.as_deref() == Some(viewer_polity_id)
                && s.occupied_by.as_deref() == Some(other_id)
        })
        .count() as u32;
    let occupied_enemy_systems = world
        .galaxy
        .systems
        .values()
        .filter(|s| {
            s.owner_polity.as_deref() == Some(other_id)
                && s.occupied_by.as_deref() == Some(viewer_polity_id)
        })
        .count() as u32;

    let is_defender = viewer_polity_id == defender;
    let (can_switch_goal, switch_block_reason) = if my_goal_switched {
        (false, Some("本场战争已调整过战争目标（限一次）".into()))
    } else if is_defender {
        if !defender_homeland_safe {
            (false, Some("须先收复并确保本土安全后才可反攻改设目标".into()))
        } else if !defender_counter_offensive {
            (false, Some("须将主力舰队推进敌境进入反攻阶段后才可改设目标".into()))
        } else {
            (true, None)
        }
    } else {
        (true, None)
    };

    Some(ViewWarSummary {
        other_polity: other_id.to_string(),
        initiator,
        defender,
        start_day,
        my_goal,
        enemy_goal,
        my_goal_switched,
        defender_homeland_invaded,
        defender_homeland_safe,
        defender_counter_offensive,
        can_switch_goal,
        switch_block_reason,
        original_own_systems,
        original_enemy_systems,
        occupied_own_systems,
        occupied_enemy_systems,
    })
}

/// Project an authoritative `WorldV2` into a zero-leakage, frontend-ready `SeatView` for `seat`.
///
/// Strictly NEVER includes `world.rng_secret` or hidden private fields!
pub fn project_seat_view(world: &WorldV2, seat: &Seat) -> SeatView {
    let now_month = world.clock.month_index();
    let is_lord = matches!(seat, Seat::Lord { .. });
    let is_corp = matches!(seat, Seat::Corp { .. });
    let is_system = matches!(seat, Seat::System);
    let viewer_polity_id = match seat {
        Seat::Lord { polity_id } => polity_id.as_str(),
        Seat::Corp { corp_id } => world
            .corps
            .get(corp_id)
            .map(|c| c.host_polity_id.as_str())
            .unwrap_or(world.player_polity_id.as_str()),
        Seat::System => world.player_polity_id.as_str(),
    };
    let viewer_host_corp = world.host_corp_id_for_polity(viewer_polity_id);
    let viewer_corp_id = match seat {
        Seat::Corp { corp_id } => corp_id.as_str(),
        _ => viewer_host_corp
            .as_deref()
            .unwrap_or(world.player_corp_id.as_str()),
    };
    let can_see_lord_private = is_lord || is_system;
    let can_see_corp_private = is_corp || is_system;
    let can_see_corp_bom = can_see_corp_private || world.charter.audit_right;

    // 1. Galaxy View (pure-Rust 3-tier Fog of War, bounded Voronoi territories & explored resource summaries!)
    let origin_cap_sys = world
        .polities
        .get(viewer_polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    let hops_map = crate::v2::territory_geom::compute_hop_distances(&world.galaxy, origin_cap_sys);

    // Compute exact Rust Fog-of-War sets for viewer_polity_id (System seat is omniscient).
    let mut owned_sys: BTreeSet<String> = BTreeSet::new();
    let mut fleet_sys: BTreeSet<String> = BTreeSet::new();
    let mut surveyed_sys: BTreeSet<String> = BTreeSet::new();
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() == Some(viewer_polity_id)
            || sys.occupied_by.as_deref() == Some(viewer_polity_id)
        {
            owned_sys.insert(sys.id.clone());
            surveyed_sys.insert(sys.id.clone());
        } else if sys.surveyed_by.contains(viewer_polity_id) {
            surveyed_sys.insert(sys.id.clone());
        }
    }
    if let Some(vp) = world.polities.get(viewer_polity_id) {
        for flt in vp.fleets.values() {
            if !flt.ship_ids.is_empty() {
                fleet_sys.insert(flt.system_id.clone());
                surveyed_sys.insert(flt.system_id.clone());
            }
        }
    }
    // Active sensor range: owned systems + fleet systems + their 1-hop neighbors.
    let mut active_sensor_sys: BTreeSet<String> = BTreeSet::new();
    for sid in owned_sys.iter().chain(fleet_sys.iter()) {
        active_sensor_sys.insert(sid.clone());
        if let Some(s) = world.galaxy.systems.get(sid) {
            for nb in &s.neighbors {
                active_sensor_sys.insert(nb.clone());
            }
        }
    }
    // Frontier sensor range: active sensors + 1-hop neighbors of any already-surveyed system.
    let mut frontier_sensor_sys: BTreeSet<String> = active_sensor_sys.clone();
    for sid in &surveyed_sys {
        if let Some(s) = world.galaxy.systems.get(sid) {
            for nb in &s.neighbors {
                frontier_sensor_sys.insert(nb.clone());
            }
        }
    }

    // Territory geometry only exposes sovereign borders of systems known to this seat!
    let known_for_territory: BTreeSet<String> = surveyed_sys
        .union(&active_sensor_sys)
        .cloned()
        .collect();
    let territory_layout =
        crate::v2::territory_geom::compute_galaxy_territories_filtered_with_data(
            world.data(),
            &world.galaxy,
            &world.polities,
            if is_system {
                None
            } else {
                Some(&known_for_territory)
            },
        );

    let mut contacted_polities: BTreeSet<String> = BTreeSet::new();
    contacted_polities.insert(viewer_polity_id.to_string());
    if let Some(vp) = world.polities.get(viewer_polity_id) {
        for (other_pid, dip) in &vp.diplomacy {
            if !matches!(dip, DiplomaticState::Peace) {
                contacted_polities.insert(other_pid.clone());
            }
        }
    }

    // Precompute visible stationed ship counts per system using the exact same fog rules as `fleets_view`.
    let mut visible_ships_by_sys: BTreeMap<String, u32> = BTreeMap::new();
    for pol in world.polities.values() {
        for flt in pol.fleets.values() {
            if flt.ship_ids.is_empty() {
                continue;
            }
            if !is_system
                && flt.owner_polity != viewer_polity_id
                && !active_sensor_sys.contains(&flt.system_id)
            {
                continue;
            }
            *visible_ships_by_sys
                .entry(flt.system_id.clone())
                .or_insert(0) += flt.ship_ids.len() as u32;
        }
    }

    // Precompute viewer polity's active survey orders & tier quotes in pure Rust.
    let viewer_tier_quotes: Vec<ViewSurveyTierQuote> =
        crate::v2::survey::compute_survey_tier_quotes(world, viewer_polity_id)
            .into_iter()
            .map(|(tier, label, fee, funding_mult_bp, est_days)| ViewSurveyTierQuote {
                tier,
                label,
                fee,
                funding_mult_bp,
                est_days,
            })
            .collect();
    let mut viewer_survey_orders_by_sys: BTreeMap<String, ViewSurveyOrder> = BTreeMap::new();
    let mut survey_agency_view: Option<ViewSurveyAgency> = None;
    if let Some(ag) = world.survey_agencies.get(viewer_polity_id) {
        let mut view_orders = Vec::with_capacity(ag.orders.len());
        for ord in &ag.orders {
            let sys_is_known = is_system
                || surveyed_sys.contains(&ord.system_id)
                || active_sensor_sys.contains(&ord.system_id);
            let sname = world
                .galaxy
                .systems
                .get(&ord.system_id)
                .map(|s| {
                    if sys_is_known {
                        s.name.clone()
                    } else {
                        format!("未探明星域 · {}", s.id.trim_start_matches("sys_"))
                    }
                })
                .unwrap_or_else(|| ord.system_id.clone());
            let daily_rate_bp =
                crate::v2::survey::compute_order_daily_rate_bp_with_luts(world.luts(), ag, ord);
            let rem_bp = 10_000u32.saturating_sub(ord.progress_bp);
            let eta_days = ord
                .transit_days_left
                .saturating_add(rem_bp.div_ceil(daily_rate_bp.max(1)));
            let assigned_ship_name = ord.assigned_ship_id.as_deref().and_then(|sid| {
                ag.ships
                    .iter()
                    .find(|s| s.id == sid)
                    .map(|s| s.name.clone())
            });
            let vo = ViewSurveyOrder {
                id: ord.id.clone(),
                system_id: ord.system_id.clone(),
                system_name: sname,
                tier: ord.tier.clone(),
                fee_paid: ord.fee_paid,
                funding_mult_bp: ord.funding_mult_bp,
                progress_bp: ord.progress_bp,
                daily_rate_bp,
                eta_days,
                assigned_ship_id: ord.assigned_ship_id.clone(),
                assigned_ship_name,
                queued: ord.assigned_ship_id.is_none(),
                transit_days_left: ord.transit_days_left,
                transit_total_days: ord.transit_total_days,
                discovery_stage: ord.discovery_stage,
            };
            viewer_survey_orders_by_sys.insert(ord.system_id.clone(), vo.clone());
            view_orders.push(vo);
        }
        if can_see_lord_private {
            let ships_v: Vec<ViewSurveyShip> = ag
                .ships
                .iter()
                .map(|sh| ViewSurveyShip {
                    id: sh.id.clone(),
                    name: sh.name.clone(),
                    capability_bp: sh.capability_bp,
                    origin: sh.origin.clone(),
                    assigned_system_id: sh.assigned_system_id.clone(),
                    current_system_id: sh.current_system_id.clone(),
                })
                .collect();
            let active_ship_offer = ag.active_ship_offer.as_ref().map(|o| ViewSurveyShipOrder {
                id: o.id.clone(),
                polity_id: o.polity_id.clone(),
                agency_name: o.agency_name.clone(),
                hull_class: o.hull_class,
                min_capability_bp: o.min_capability_bp,
                reward_trade: o.reward_trade,
                expires_day: o.expires_day,
            });
            survey_agency_view = Some(ViewSurveyAgency {
                name: ag.name.clone(),
                cash: world
                    .ledger
                    .balance(&AccountId::SurveyAgency(viewer_polity_id.to_string())),
                crew_skill_bp: ag.crew_skill_bp,
                completed_surveys: ag.completed_surveys,
                ships: ships_v,
                orders: view_orders,
                active_ship_offer,
                pending_shipyard_orders: ag.pending_shipyard_orders,
                tier_quotes: viewer_tier_quotes.clone(),
            });
        }
    } else if can_see_lord_private {
        survey_agency_view = Some(ViewSurveyAgency {
            name: "星海深空勘探公司".to_string(),
            cash: world
                .ledger
                .balance(&AccountId::SurveyAgency(viewer_polity_id.to_string())),
            crew_skill_bp: 10_000,
            completed_surveys: 0,
            ships: Vec::new(),
            orders: Vec::new(),
            active_ship_offer: None,
            pending_shipyard_orders: 0,
            tier_quotes: viewer_tier_quotes.clone(),
        });
    }

    let mut systems_view = Vec::with_capacity(world.galaxy.systems.len());
    for sys in world.galaxy.systems.values() {
        let is_surveyed = is_system || surveyed_sys.contains(&sys.id);
        let in_active_sensor = is_system || active_sensor_sys.contains(&sys.id);
        let in_frontier = is_system || frontier_sensor_sys.contains(&sys.id);

        let visibility = if is_surveyed && in_active_sensor {
            "visible"
        } else if is_surveyed {
            "surveyed"
        } else if in_frontier {
            "sensor"
        } else {
            "unexplored"
        };

        let reveal_owner = is_surveyed || in_active_sensor;
        if reveal_owner {
            if let Some(ref op) = sys.owner_polity {
                contacted_polities.insert(op.clone());
            }
            if let Some(ref occ) = sys.occupied_by {
                contacted_polities.insert(occ.clone());
            }
        }

        let mut planets_view = Vec::new();
        let mut hab_count = 0u8;
        let mut uncol_hab_count = 0u8;
        let mut res_acc: BTreeMap<String, (Milli, u32, bool)> = BTreeMap::new();
        let mut sys_tax_acc = Milli::ZERO;
        let mut has_own_op_planet = false;
        let mut sys_pop_persons = 0i64;
        let mut sys_mil_persons = 0i64;
        let mut has_own_mil_pool = false;

        if is_surveyed {
            planets_view.reserve(sys.planet_ids.len());
            for pid in &sys.planet_ids {
                if let Some(pl) = world.galaxy.planets.get(pid) {
                    sys_pop_persons = sys_pop_persons
                        .saturating_add(pl.population.max(0).saturating_mul(PERSONS_PER_POP));
                    if pl.habitable {
                        hab_count = hab_count.saturating_add(1);
                        if pl.owner_polity.is_none()
                            && matches!(
                                pl.stage,
                                ColonizationStage::Unexplored | ColonizationStage::Claimed
                            )
                        {
                            uncol_hab_count = uncol_hab_count.saturating_add(1);
                        }
                    }
                    let gov_rec = world.governance.planets.get(pid);
                    if can_see_lord_private
                        && (is_system || pl.owner_polity.as_deref() == Some(viewer_polity_id))
                    {
                        if pl.stage == ColonizationStage::Operational {
                            has_own_op_planet = true;
                            let planet_tax = if let Some(rec) = gov_rec.filter(|r| {
                                r.last_tax_remitted.raw() > 0 || r.last_tax_gross.raw() > 0
                            }) {
                                rec.last_tax_remitted
                            } else {
                                pl.dev.economy.city_consumption_tax
                                    + pl.dev.economy.corporate_tax_total
                            };
                            sys_tax_acc += planet_tax;
                        }
                        if let Some(owner_pid) = pl.owner_polity.as_deref() {
                            if let Some(pool) =
                                world.polities.get(owner_pid).and_then(|p| p.pop_pools.get(pid))
                            {
                                has_own_mil_pool = true;
                                sys_mil_persons = sys_mil_persons.saturating_add(
                                    pool.naval_reserve_persons
                                        + pool.assigned_ship_persons
                                        + pool.training_persons,
                                );
                            }
                        }
                    }
                    let mut deposits_view = Vec::with_capacity(pl.deposits.len());
                    for did in &pl.deposits {
                        if let Some(dep) = world.galaxy.deposits.get(did) {
                            let entry = res_acc
                                .entry(dep.resource_id.clone())
                                .or_insert((Milli::ZERO, 0, false));
                            entry.0 += dep.base_capacity;
                            entry.1 = entry.1.max(dep.richness_bp);
                            entry.2 = entry.2 || dep.concession_id.is_some();
                            deposits_view.push(ViewDeposit {
                                id: dep.id.clone(),
                                resource_id: dep.resource_id.clone(),
                                remaining_reserve: dep.remaining_reserve,
                                base_capacity: dep.base_capacity,
                                infra_level: dep.infra_level,
                                richness_bp: dep.richness_bp,
                                concession_id: dep.concession_id.clone(),
                            });
                        }
                    }
                    let owner_pid_str = pl
                        .owner_polity
                        .as_deref()
                        .unwrap_or(viewer_polity_id);
                    let (eff_tier, eff_poll_bp, eff_ind_bp, _) =
                        crate::v2::planetary::effective_planet_tax(world, owner_pid_str, pl);
                    let p_domain =
                        crate::v2::planetary::compute_polity_domain_stats(world, owner_pid_str);
                    let p_hops = gov_rec
                        .map(|r| r.effective_hops)
                        .or_else(|| hops_map.get(&sys.id).copied())
                        .unwrap_or(0);
                    let p_has_spire = crate::v2::planetary::count_building(
                        &pl.dev,
                        PlanetBuildingKind::AdminSpire,
                    ) > 0;
                    let p_direct_eff = crate::v2::planetary::direct_rule_efficiency_bp_with_data(
                        &world.data_arc(),
                        p_hops,
                        p_has_spire,
                        p_domain.over_domain,
                        0,
                        &world.rules_cfg,
                    ) as u32;
                    let p_direct_admin = crate::v2::planetary::direct_rule_admin_cost_with_data(
                        &world.data_arc(),
                        p_hops,
                        pl.population,
                        p_has_spire,
                        p_domain.over_domain,
                        &world.rules_cfg,
                    );
                    let show_planet_internals =
                        can_see_lord_private && pl.owner_polity.as_deref() == Some(viewer_polity_id);
                    // --- [gov-charter-dev] ---
                    let is_cap_planet = world
                        .polities
                        .get(owner_pid_str)
                        .is_some_and(|pol| pol.capital_planet_id == pl.id);
                    let eff_hops_for_dev = if is_cap_planet { 0 } else { p_hops };
                    let p_direct_dev_eff = crate::v2::planetary::direct_rule_dev_efficiency_bp_with_data(
                        &world.data_arc(),
                        eff_hops_for_dev,
                        p_domain.over_domain as u32,
                        p_domain.direct_limit as u32,
                    ) as u32;
                    let p_direct_freight_bp =
                        crate::v2::planetary::direct_rule_build_freight_bp_with_data(&world.data_arc(), eff_hops_for_dev) as u32;
                    let p_direct_lag_months =
                        crate::v2::spacetime::direct_rule_approval_lag_months(
                            world,
                            owner_pid_str,
                            &pl.system_id,
                            p_domain.over_domain as u32,
                            p_domain.direct_limit as u32,
                        );
                    let p_district_cnt: u32 =
                        pl.dev.districts.values().map(|&c| u32::from(c)).sum();
                    let can_preview_enfeoff = (show_planet_internals || is_system)
                        && !is_cap_planet
                        && pl.stage == ColonizationStage::Operational
                        && gov_rec.map_or(true, |r| {
                            matches!(
                                r.governance,
                                PlanetGovernance::DirectRule | PlanetGovernance::Vacancy { .. }
                            )
                        });
                    let default_fief_due_bp = world
                        .data()
                        .u32_at(
                            "/governance/court_dynasty_policy/court/default_new_fief_due_bp",
                            u32::from(crate::v2::governance::DEFAULT_NEW_FIEF_DUE_BP),
                        )
                        .min(u32::from(u16::MAX))
                        as u16;
                    let p_enfeoff_fee_default = if can_preview_enfeoff {
                        crate::v2::governance::compute_operational_fief_charter_fee_with_bundle(
                            &world.data_arc(),
                            p_district_cnt,
                            default_fief_due_bp,
                        )
                    } else {
                        Milli::ZERO
                    };
                    let p_enfeoff_fees_map: BTreeMap<u16, Milli> = if can_preview_enfeoff {
                        (15u16..=70u16)
                            .map(|pct| {
                                let bp = pct * 100;
                                (
                                    bp,
                                    crate::v2::governance::compute_operational_fief_charter_fee_with_bundle(
                                        &world.data_arc(),
                                        p_district_cnt,
                                        bp,
                                    ),
                                )
                            })
                            .collect()
                    } else {
                        BTreeMap::new()
                    };
                    planets_view.push(ViewPlanet {
                        id: pl.id.clone(),
                        system_id: pl.system_id.clone(),
                        name: pl.name.clone(),
                        planet_class: pl.planet_class.clone(),
                        habitable: pl.habitable,
                        stage: pl.stage,
                        owner_polity: pl.owner_polity.clone(),
                        population: pl.population,
                        infra_score_bp: pl.infra_score_bp,
                        stability_bp: pl.stability_bp,
                        happiness_bp: pl.happiness_bp,
                        crime_bp: pl.crime_bp,
                        governance_mode: gov_rec
                            .map(|r| gov_mode_str(&r.governance).to_string())
                            .unwrap_or_else(|| "none".to_string()),
                        cached_hops: gov_rec.map(|r| r.cached_hops),
                        deposits: deposits_view,
                        endowment: pl.endowment.clone(),
                        surface: Some(pl.surface.clone().unwrap_or_else(|| {
                            crate::v2::planet_surface::generate_planet_surface_with_data(
                                world.data(),
                                &world.galaxy.report.map_seed,
                                &pl.id,
                                &pl.planet_class,
                                pl.habitable,
                            )
                        })),
                        industry_policy: pl.dev.industry_policy.clone(),
                        local_wage_milli: pl.dev.local_wage_milli,
                        anti_takeover_active: pl.dev.industry_policy.anti_takeover_until_month
                            > (world.clock.month_index() as u64),
                        max_districts: pl.dev.max_districts,
                        used_districts: crate::v2::planetary::used_districts(&pl.dev),
                        max_building_slots: crate::v2::planetary::max_building_slots_with_data(
                            &pl.dev,
                            world.data(),
                        ),
                        used_building_slots: crate::v2::planetary::used_building_slots(&pl.dev),
                        districts: pl.dev.districts.clone(),
                        buildings: pl.dev.buildings.clone(),
                        construction_refunds: if can_see_lord_private && pl.owner_polity.as_deref()==Some(viewer_polity_id) {
                            pl.dev.queue.iter().map(|j|(&j.id,j.months_left))
                                .chain(pl.dev.civic_queue.iter().map(|j|(&j.id,j.months_left)))
                                .filter_map(|(id,left)| {
                                    let f=world.ledger.work_funds.get(id)?;
                                    matches!(&f.payer,AccountId::Polity(pid) if pid==viewer_polity_id)
                                        .then(|| (id.clone(), f.refund(left.into())))
                                }).collect()
                        } else { BTreeMap::new() },
                        queue: if show_planet_internals || is_system {
                            pl.dev.queue.clone()
                        } else {
                            Vec::new()
                        },
                        firms: if show_planet_internals || is_system {
                            FirmSector::ALL
                                .iter()
                                .filter_map(|sec| pl.dev.firms.get(sec).cloned())
                                .collect()
                        } else {
                            Vec::new()
                        },
                        civic_projects: if show_planet_internals || is_system {
                            pl.dev.civic_projects.clone()
                        } else {
                            BTreeMap::new()
                        },
                        civic_queue: if show_planet_internals || is_system {
                            pl.dev.civic_queue.clone()
                        } else {
                            Vec::new()
                        },
                        focus: pl.dev.focus,
                        last_ai_note: if show_planet_internals || is_system {
                            pl.dev.last_ai_note.clone()
                        } else {
                            String::new()
                        },
                        economy: if show_planet_internals || is_system {
                            pl.dev.economy.clone()
                        } else {
                            PlanetEconomySnapshot::default()
                        },
                        tax: pl.tax.clone(),
                        effective_poll_tier: eff_tier,
                        effective_poll_bp: eff_poll_bp,
                        effective_industry_bp: eff_ind_bp,
                        effective_city_consumption_tax_bp: crate::v2::planetary::effective_city_consumption_tax_bp(
                            world,
                            viewer_polity_id,
                            pl,
                        ),
                        effective_sector_taxes_bp: FirmSector::ALL
                            .iter()
                            .map(|&sec| {
                                (
                                    sec,
                                    crate::v2::planetary::effective_sector_tax_bp(
                                        world,
                                        viewer_polity_id,
                                        pl,
                                        sec,
                                    ),
                                )
                            })
                            .collect(),
                        direct_rule_eff_bp: p_direct_eff,
                        direct_rule_admin_est: p_direct_admin,
                        // --- [gov-charter-dev] ---
                        direct_rule_dev_eff_bp: p_direct_dev_eff,
                        direct_rule_build_freight_bp: p_direct_freight_bp,
                        direct_rule_approval_lag_months: p_direct_lag_months
                            .min(u32::from(u8::MAX)) as u8,
                        enfeoff_charter_fee_to_lord: p_enfeoff_fee_default,
                        enfeoff_charter_fees_by_due_bp: p_enfeoff_fees_map,
                    });
                }
            }
        }

        let resource_summary: Vec<ViewSystemResource> = res_acc
            .into_iter()
            .map(|(resource_id, (total_capacity, max_richness_bp, has_concession))| {
                ViewSystemResource {
                    resource_id,
                    total_capacity,
                    max_richness_bp,
                    has_concession,
                }
            })
            .collect();

        let cap_hops = if in_frontier {
            hops_map.get(&sys.id).copied()
        } else {
            None
        };
        let viewer_domain =
            crate::v2::planetary::compute_polity_domain_stats(world, viewer_polity_id);
        let eff_bp = cap_hops.map(|h| {
            crate::v2::planetary::direct_rule_efficiency_bp_with_data(
                &world.data_arc(),
                h,
                false,
                viewer_domain.over_domain,
                0,
                &world.rules_cfg,
            ) as u32
        });
        let cell_poly = if reveal_owner || is_surveyed {
            territory_layout
                .system_cells
                .get(&sys.id)
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let visible_name = if is_surveyed || in_active_sensor {
            sys.name.clone()
        } else if in_frontier {
            format!("未探明星域 · {}", sys.id.trim_start_matches("sys_"))
        } else {
            "未知深空".to_string()
        };

        let has_active_survey_order = viewer_survey_orders_by_sys.contains_key(&sys.id);
        let sys_survey_order = if can_see_lord_private {
            viewer_survey_orders_by_sys.get(&sys.id).cloned()
        } else {
            None
        };

        let settle_quote = if can_see_lord_private
            && is_surveyed
            && (sys.owner_polity.is_none()
                || (sys.owner_polity.as_deref() == Some(viewer_polity_id)
                    && sys.occupied_by.is_none()))
        {
            let target_pl = sys.planet_ids.iter().find_map(|pid| {
                world.galaxy.planets.get(pid).filter(|pl| {
                    pl.habitable
                        && pl.owner_polity.is_none()
                        && matches!(
                            pl.stage,
                            ColonizationStage::Unexplored | ColonizationStage::Claimed
                        )
                })
            });
            target_pl.map(|tpl| {
                let is_owned_sys = sys.owner_polity.as_deref() == Some(viewer_polity_id);
                let adjacent_owned = sys.neighbors.iter().any(|nbr| {
                    world.galaxy.systems.get(nbr).is_some_and(|ns| {
                        ns.owner_polity.as_deref() == Some(viewer_polity_id)
                            && ns.occupied_by.is_none()
                    })
                });
                let fleet_here = fleet_sys.contains(&sys.id);
                let can_settle = is_owned_sys || adjacent_owned || fleet_here;
                let h = cap_hops.unwrap_or(1);
                let claim_cost = if is_owned_sys {
                    Milli::ZERO
                } else {
                    Milli::from_int(150)
                };
                let reclamation_cost = Milli::from_int(PLANET_RECLAMATION_COST_TRADE);
                let freight_cost = crate::v2::planetary::initial_colony_freight_cost_with_data(&world.data_arc(), h);
                let direct_total_cost = claim_cost + reclamation_cost + freight_cost;
                let direct_eff_bp = crate::v2::planetary::direct_rule_efficiency_bp_with_data(
                    &world.data_arc(),
                    h,
                    false,
                    viewer_domain.over_domain,
                    0,
                    &world.rules_cfg,
                ) as u32;
                let gov_min_eff_bp = crate::v2::planetary::governor_efficiency_bp_with_data(
                    &world.data_arc(),
                    h,
                    0,
                    10_000,
                    false,
                    viewer_domain.over_domain,
                    0,
                    &world.rules_cfg,
                ) as u32;
                let gov_max_eff_bp = crate::v2::planetary::governor_efficiency_bp_with_data(
                    &world.data_arc(),
                    h,
                    MAX_GOV_RETENTION_BP,
                    10_000,
                    false,
                    viewer_domain.over_domain,
                    0,
                    &world.rules_cfg,
                ) as u32;
                let feudal_eff_bp =
                    crate::v2::planetary::feudal_efficiency_bp_with_data(&world.data_arc(), false, 0) as u32;
                // --- [gov-charter-dev] ---
                let feudal_charter_fee_to_lord =
                    crate::v2::governance::compute_feudal_charter_fee_with_bundle(
                        &world.data_arc(),
                        claim_cost,
                        crate::v2::governance::DEFAULT_NEW_FIEF_DUE_BP,
                    );
                let feudal_noble_physical_cost = reclamation_cost + freight_cost;
                let feudal_charter_fees_by_due_bp: BTreeMap<u16, Milli> = (15u16..=60u16)
                    .step_by(5)
                    .map(|pct| {
                        let bp = pct * 100;
                        (
                            bp,
                            crate::v2::governance::compute_feudal_charter_fee_with_bundle(&world.data_arc(), claim_cost, bp),
                        )
                    })
                    .collect();
                ViewSystemSettleQuote {
                    can_settle,
                    target_planet_id: Some(tpl.id.clone()),
                    target_planet_name: Some(tpl.name.clone()),
                    claim_cost,
                    reclamation_cost,
                    freight_cost,
                    direct_total_cost,
                    gov_total_cost: direct_total_cost,
                    feudal_lord_cost: Milli::ZERO,
                    direct_eff_bp,
                    gov_min_eff_bp,
                    gov_max_eff_bp,
                    feudal_eff_bp,
                    noble_garrison_ships: 4,
                    feudal_charter_fee_to_lord,
                    feudal_noble_physical_cost,
                    feudal_charter_fees_by_due_bp,
                }
            })
        } else {
            None
        };

        let viewer_cap_sys = world
            .polities
            .get(viewer_polity_id)
            .map(|p| p.capital_system_id.as_str())
            .unwrap_or("");
        let (
            dist_from_cap_mly,
            light_speed_days,
            comm_delay_days,
            comm_channel,
            comm_channel_zh,
            fold_transit_days,
        ) = if in_frontier && !viewer_cap_sys.is_empty() {
            let link = crate::v2::spacetime::comm_link_between(
                world,
                viewer_polity_id,
                viewer_cap_sys,
                &sys.id,
            );
            let f_days = crate::v2::spacetime::ship_path_transit(
                world,
                viewer_polity_id,
                viewer_cap_sys,
                &sys.id,
                0,
                crate::v2::spacetime::MassTransitClass::Warship,
                true,
            )
            .map(|p| p.total_days);
            (
                Some(link.direct_distance_mly),
                Some(link.direct_light_days),
                Some(link.days),
                Some(link.channel.as_str().to_string()),
                Some(link.channel.label_zh().to_string()),
                f_days,
            )
        } else {
            (None, None, None, None, None, None)
        };
        let has_subspace_relay =
            reveal_owner && crate::v2::spacetime::system_has_subspace_relay(world, &sys.id, viewer_polity_id);

        systems_view.push(ViewSystem {
            id: sys.id.clone(),
            name: visible_name,
            x: sys.x,
            y: sys.y,
            star_class: if in_frontier {
                sys.star_class.clone()
            } else {
                "unknown".to_string()
            },
            neighbors: if in_frontier {
                sys.neighbors.clone()
            } else {
                Vec::new()
            },
            owner_polity: if reveal_owner {
                sys.owner_polity.clone()
            } else {
                None
            },
            occupied_by: if reveal_owner {
                sys.occupied_by.clone()
            } else {
                None
            },
            orbital_control_by: if reveal_owner {
                sys.orbital_control_by.clone()
            } else {
                None
            },
            orbital_stance: if reveal_owner && sys.orbital_control_by.is_some() {
                world
                    .governance
                    .occupation
                    .orbital_stances
                    .get(&sys.id)
                    .map(|st| st.as_str().to_string())
            } else {
                None
            },
            starbase_hp: if reveal_owner { sys.starbase_hp } else { 0 },
            starbase_max_hp: if reveal_owner { sys.starbase_max_hp } else { 0 },
            is_chokepoint: is_surveyed && sys.is_chokepoint,
            is_contested_frontier: is_surveyed && sys.is_contested_frontier,
            engagement_width: if is_surveyed { sys.engagement_width } else { 0 },
            blockaded_days: if reveal_owner { sys.blockaded_days } else { 0 },
            visibility: visibility.to_string(),
            can_survey: !is_surveyed && in_frontier && !has_active_survey_order,
            partial_survey_stage: if is_surveyed {
                3
            } else {
                sys.partial_survey_stage_by
                    .get(viewer_polity_id)
                    .copied()
                    .unwrap_or(0)
            },
            survey_order: sys_survey_order,
            settle_quote,
            habitable_planet_count: hab_count,
            uncolonized_habitable_count: uncol_hab_count,
            resource_summary,
            monthly_tax: if has_own_op_planet {
                Some(sys_tax_acc)
            } else {
                None
            },
            total_population_persons: sys_pop_persons,
            military_persons: if has_own_mil_pool {
                Some(sys_mil_persons)
            } else {
                None
            },
            stationed_ship_count: if is_surveyed || in_active_sensor {
                visible_ships_by_sys.get(&sys.id).copied().unwrap_or(0)
            } else {
                0
            },
            capital_hops: cap_hops,
            direct_rule_eff_bp: eff_bp,
            distance_from_capital_mly: dist_from_cap_mly,
            light_speed_days,
            comm_delay_days,
            comm_channel,
            comm_channel_zh,
            fold_transit_days,
            has_subspace_relay,
            cell_poly,
            planets: planets_view,
        });
    }
    let territories_view: Vec<ViewPolityTerritory> = territory_layout
        .territories
        .into_iter()
        .map(|t| ViewPolityTerritory {
            polity_id: t.polity_id,
            color: t.color,
            label_x: t.label_x,
            label_y: t.label_y,
            frontier_edges: t
                .frontier_edges
                .into_iter()
                .map(|e| ViewBorderEdge {
                    x1: e.x1,
                    y1: e.y1,
                    x2: e.x2,
                    y2: e.y2,
                    is_rival_border: e.is_rival_border,
                    is_war_border: e.is_war_border,
                })
                .collect(),
        })
        .collect();
    let district_catalog: Vec<ViewDistrictSpec> = PlanetDistrictKind::ALL
        .iter()
        .map(|&dk| {
            let sp = crate::v2::planetary::district_spec_with_data(dk, world.data());
            ViewDistrictSpec {
                kind: dk,
                name: dk.zh_name().to_string(),
                cost_trade: sp.cost_trade,
                build_months: sp.build_months,
                jobs_persons: sp.jobs_persons,
                housing_persons: sp.housing_persons,
                energy_upkeep: sp.energy_upkeep,
                primary_output_res: sp.primary_output_res.map(str::to_string),
                primary_output_units: sp.primary_output_units,
            }
        })
        .collect();
    let building_catalog: Vec<ViewBuildingSpec> = PlanetBuildingKind::ALL
        .iter()
        .map(|&bk| {
            let sp = crate::v2::planetary::building_spec_with_data(bk, world.data());
            ViewBuildingSpec {
                kind: bk,
                name: bk.zh_name().to_string(),
                cost_trade: sp.cost_trade,
                build_months: sp.build_months,
                jobs_persons: sp.jobs_persons,
                inputs: sp
                    .inputs
                    .iter()
                    .map(|&(r, q)| (r.to_string(), q))
                    .collect(),
                outputs: sp
                    .outputs
                    .iter()
                    .map(|&(r, q)| (r.to_string(), q))
                    .collect(),
            }
        })
        .collect();
    let sector_catalog: Vec<ViewFirmSectorSpec> = FirmSector::ALL
        .iter()
        .map(|&sec| {
            let sp = crate::v2::planetary::firm_sector_spec_with_data(sec, world.data());
            ViewFirmSectorSpec {
                sector: sec,
                name: sec.zh_name().to_string(),
                company_suffix: sec.company_suffix().to_string(),
                default_tax_bp: sec.default_tax_bp_with_data(world.data()),
                inputs: sp.inputs.iter().map(|&(r, q)| (r.to_string(), q)).collect(),
                outputs: sp.outputs.iter().map(|&(r, q)| (r.to_string(), q)).collect(),
            }
        })
        .collect();
    let civic_project_catalog: Vec<ViewImperialProjectSpec> = ImperialProjectKind::ALL
        .iter()
        .map(|&pk| {
            let sp = crate::v2::planetary::imperial_project_spec_with_data(pk, world.data());
            ViewImperialProjectSpec {
                kind: pk,
                name: pk.zh_name().to_string(),
                cost_trade: sp.cost_trade,
                build_months: sp.build_months,
                max_level: sp.max_level,
                summary: sp.summary.to_string(),
            }
        })
        .collect();
    let wonder_catalog: Vec<ViewEmpireWonderSpec> = EmpireWonderKind::ALL
        .iter()
        .map(|&wk| {
            let sp = crate::v2::planetary::empire_wonder_spec_with_data(wk, world.data());
            ViewEmpireWonderSpec {
                kind: wk,
                name: wk.zh_name().to_string(),
                cost_trade: sp.cost_trade,
                build_months: sp.build_months,
                summary: sp.summary.to_string(),
            }
        })
        .collect();
    let survey_cost = viewer_tier_quotes
        .first()
        .map(|q| q.fee)
        .unwrap_or_else(|| crate::v2::survey::compute_standard_survey_cost_milli(world));
    let viewer_has_beacon = world
        .polities
        .get(viewer_polity_id)
        .and_then(|p| p.wonders.get(&EmpireWonderKind::AstralBeacon))
        .is_some_and(|w| w.completed);
    let exp_quotes = super::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_frontier_expansion_cost",
        &serde_json::json!({ "has_astral_beacon": viewer_has_beacon }),
    )
    .ok();
    let claim_cost = Milli(
        exp_quotes
            .as_ref()
            .and_then(|v| v.get("claim_fee_milli").and_then(serde_json::Value::as_i64))
            .unwrap_or(150_000)
            .max(0),
    );
    let colonize_cost = Milli(
        exp_quotes
            .as_ref()
            .and_then(|v| v.get("colonize_fee_milli").and_then(serde_json::Value::as_i64))
            .unwrap_or(350_000)
            .max(0),
    );
    let st_tech = crate::v2::spacetime::polity_spacetime_tech(world, viewer_polity_id);
    let galaxy = ViewGalaxy {
        system_count: world.galaxy.report.system_count,
        empire_count: world.galaxy.report.empire_count,
        map_hash: world.galaxy.report.map_hash.clone(),
        chokepoint_count: world.galaxy.report.chokepoint_count,
        survey_cost,
        claim_cost,
        colonize_cost,
        surveyed_count: surveyed_sys.len() as u32,
        spiral_arms: world.galaxy.report.spiral_arms,
        spiral_base_angle_milli: world.galaxy.report.spiral_base_angle_milli,
        spiral_twist_milli: world.galaxy.report.spiral_twist_milli,
        fold_gen: st_tech.fold_gen,
        fold_cruise_milli_c: st_tech.fold_cruise_milli_c,
        direct_comm_milli_c: st_tech.direct_comm_milli_c,
        relay_comm_milli_c: st_tech.relay_comm_milli_c,
        district_catalog,
        building_catalog,
        sector_catalog,
        civic_project_catalog,
        wonder_catalog,
        systems: systems_view,
        territories: territories_view,
    };

    // 2. Polities Summary
    let mut polities_view = Vec::with_capacity(world.polities.len());
    for pol in world.polities.values() {
        let owned_system_count = world
            .galaxy
            .systems
            .values()
            .filter(|s| s.owner_polity.as_deref() == Some(pol.id.as_str()))
            .count() as u32;
        let mut operational_planet_count = 0u32;
        let mut total_population = 0i64;
        for pl in world.galaxy.planets.values() {
            if pl.owner_polity.as_deref() == Some(pol.id.as_str()) {
                total_population += pl.population;
                if pl.stage == ColonizationStage::Operational {
                    operational_planet_count += 1;
                }
            }
        }
        let warship_count = world
            .assets
            .ships
            .values()
            .filter(|s| {
                s.owner == OwnerId::Polity(pol.id.clone())
                    && hud::hud_warship(s.specs.hull_class)
            })
            .count() as u32;
        let dip_with_player = if pol.id == viewer_polity_id {
            None
        } else {
            world
                .polities
                .get(viewer_polity_id)
                .and_then(|vp| vp.diplomacy.get(&pol.id).copied())
                .or(Some(DiplomaticState::Peace))
        };
        let treasury = if can_see_lord_private && (is_system || pol.id == viewer_polity_id) {
            Some(world.ledger.balance(&AccountId::Polity(pol.id.clone())))
        } else {
            None
        };
        let total_military_persons =
            if can_see_lord_private && (is_system || pol.id == viewer_polity_id) {
                Some(
                    pol.pop_pools
                        .values()
                        .map(|pool| {
                            pool.naval_reserve_persons
                                + pool.assigned_ship_persons
                                + pool.training_persons
                        })
                        .sum(),
                )
            } else {
                None
            };
        let is_contacted = is_system || contacted_polities.contains(&pol.id);
        let d_stats = crate::v2::planetary::compute_polity_domain_stats(world, &pol.id);
        let active_war = if is_contacted && pol.id != viewer_polity_id && can_see_lord_private {
            build_war_summary(world, viewer_polity_id, &pol.id)
        } else {
            None
        };
        let vassal_of = if is_contacted {
            world.ledger.vassals.get(&pol.id).cloned()
        } else {
            None
        };
        polities_view.push(ViewPolitySummary {
            id: pol.id.clone(),
            name: pol.name.clone(),
            color: pol.color.clone(),
            is_player_lord: pol.is_player_lord,
            controller_kind: controller_label(&pol.controller),
            capital_system_id: if is_contacted {
                pol.capital_system_id.clone()
            } else {
                String::new()
            },
            capital_planet_id: if is_contacted {
                pol.capital_planet_id.clone()
            } else {
                String::new()
            },
            owned_system_count: if is_contacted { owned_system_count } else { 0 },
            operational_planet_count: if is_contacted {
                operational_planet_count
            } else {
                0
            },
            total_population: if is_contacted { total_population } else { 0 },
            warship_count: if is_contacted { warship_count } else { 0 },
            total_military_persons,
            direct_domain_used: if is_contacted { d_stats.direct_used } else { 0 },
            direct_domain_limit: if is_contacted { d_stats.direct_limit } else { 1 },
            over_domain: if is_contacted { d_stats.over_domain } else { 0 },
            diplomacy_with_player: dip_with_player,
            active_war,
            vassal_of,
            is_contacted,
            defeated: pol.defeated,
            capital_occupied_months: pol.capital_occupied_months,
            insolvent_months: pol.insolvent_months,
            treasury,
        });
    }

    // 3. CK Governance View (strictly redacting hidden traits/lifespans/un-audited skims!)
    let mut gov_planets = Vec::with_capacity(world.governance.planets.len());
    for rec in world.governance.planets.values() {
        let pl_opt = world.galaxy.planets.get(&rec.planet_id);
        let owner_pid = pl_opt
            .and_then(|p| p.owner_polity.as_deref())
            .unwrap_or(viewer_polity_id);
        let has_admin_spire = pl_opt.is_some_and(|p| {
            crate::v2::planetary::civic_project_level(&p.dev, ImperialProjectKind::AdminSpire) > 0
        });
        let turnover_pen = if rec.turnover_penalty_months > 0 {
            1_000i64
        } else {
            0i64
        };
        let p_domain = crate::v2::planetary::compute_polity_domain_stats(world, owner_pid);
        let feudal_eff_bp =
            crate::v2::planetary::feudal_efficiency_bp_with_data(&world.data_arc(), has_admin_spire, turnover_pen) as u32;
        let feudal_locked = matches!(
            rec.governance,
            PlanetGovernance::FeudalFief { .. } | PlanetGovernance::Revolt { .. }
        );
        let lord_can_manage = !matches!(
            rec.governance,
            PlanetGovernance::AppointedGov { .. }
                | PlanetGovernance::FeudalFief { .. }
                | PlanetGovernance::Revolt { .. }
        );
        let lord_can_invest = !feudal_locked;
        let local_bal = world
            .ledger
            .balance(&AccountId::LocalAdmin(rec.planet_id.clone()));

        let (
            house_id,
            due_bp,
            gov_id,
            local_retention_bp,
            gov_eff_bp,
            gov_min_eff_bp,
            gov_max_eff_bp,
            gov_capital_take_bp,
        ) = match &rec.governance {
            PlanetGovernance::FeudalFief { house_id, due_bp } => (
                Some(house_id.clone()),
                Some(*due_bp),
                None,
                None,
                None,
                None,
                None,
                None,
            ),
            PlanetGovernance::AppointedGov {
                gov_id,
                local_retention_bp,
                ..
            } => {
                let ret = (*local_retention_bp).min(MAX_GOV_RETENTION_BP);
                let ability_bp = world
                    .governance
                    .governors
                    .get(gov_id)
                    .map(|g| g.ability_bp)
                    .unwrap_or(10_000);
                let cur_eff = crate::v2::planetary::governor_efficiency_bp_with_data(
                    &world.data_arc(),
                    rec.effective_hops,
                    ret,
                    ability_bp,
                    has_admin_spire,
                    p_domain.over_domain,
                    turnover_pen,
                    &world.rules_cfg,
                );
                let min_eff = crate::v2::planetary::governor_efficiency_bp_with_data(
                    &world.data_arc(),
                    rec.effective_hops,
                    0,
                    ability_bp,
                    has_admin_spire,
                    p_domain.over_domain,
                    turnover_pen,
                    &world.rules_cfg,
                );
                let max_eff = crate::v2::planetary::governor_efficiency_bp_with_data(
                    &world.data_arc(),
                    rec.effective_hops,
                    MAX_GOV_RETENTION_BP,
                    ability_bp,
                    has_admin_spire,
                    p_domain.over_domain,
                    turnover_pen,
                    &world.rules_cfg,
                );
                let cap_take = (cur_eff * (10_000 - ret as i64)) / 10_000;
                (
                    None,
                    None,
                    Some(gov_id.clone()),
                    Some(ret),
                    Some(cur_eff as u32),
                    Some(min_eff as u32),
                    Some(max_eff as u32),
                    Some(cap_take as u32),
                )
            }
            PlanetGovernance::Revolt { house_id, .. } => (
                Some(house_id.clone()),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ),
            _ => (None, None, None, None, None, None, None, None),
        };
        gov_planets.push(ViewPlanetGov {
            local_treasury: (can_see_lord_private
                && (matches!(
                    rec.governance,
                    PlanetGovernance::AppointedGov { .. } | PlanetGovernance::Vacancy { .. }
                ) || local_bal.raw() > 0))
            .then_some(local_bal),
            planet_id: rec.planet_id.clone(),
            mode: gov_mode_str(&rec.governance).to_string(),
            house_id,
            due_bp,
            gov_id,
            local_retention_bp,
            gov_eff_bp,
            gov_min_eff_bp,
            gov_max_eff_bp,
            gov_capital_take_bp,
            feudal_eff_bp,
            feudal_locked,
            lord_can_manage,
            lord_can_invest,
            cached_hops: rec.cached_hops,
            effective_hops: rec.effective_hops,
            last_tax_gross: if can_see_lord_private {
                Some(rec.last_tax_gross)
            } else {
                None
            },
            last_tax_remitted: if can_see_lord_private {
                Some(rec.last_tax_remitted)
            } else {
                None
            },
            last_admin_cost: if can_see_lord_private {
                Some(rec.last_admin_cost)
            } else {
                None
            },
        });
    }

    let mut houses_view = Vec::with_capacity(world.governance.houses.len());
    for h in world.governance.houses.values() {
        let (st_lbl, ult_deadline) = stance_label(h.stance);
        let show_exact = can_see_lord_private && (is_system || h.polity_id == viewer_polity_id);
        houses_view.push(ViewHouse {
            id: h.id.clone(),
            polity_id: h.polity_id.clone(),
            name: h.name.clone(),
            crest_color: h.crest_color.clone(),
            planet_id: h.planet_id.clone(),
            head_name: h.head_name.clone(),
            generation: h.generation,
            handovers_completed: h.handovers_completed,
            stance_label: st_lbl.to_string(),
            ultimatum_deadline_month: ult_deadline,
            fleet_id: h.fleet_id.clone(),
            loyalty_bp: if show_exact { Some(h.loyalty_bp) } else { None },
            honors_bp: if show_exact { Some(h.honors_bp) } else { None },
            tax_arrears: if show_exact { Some(h.tax_arrears) } else { None },
            treasury: if show_exact {
                Some(world.ledger.balance(&AccountId::NobleHouse(h.id.clone())))
            } else {
                None
            },
            last_monthly_retention: if show_exact {
                Some(h.last_monthly_retention)
            } else {
                None
            },
            fief_gdp: if show_exact {
                world
                    .galaxy
                    .planets
                    .get(&h.planet_id)
                    .map(|p| p.dev.economy.monthly_gdp)
            } else {
                None
            },
            ai_note: if show_exact {
                world
                    .galaxy
                    .planets
                    .get(&h.planet_id)
                    .map(|p| p.dev.last_ai_note.clone())
            } else {
                None
            },
            influence_bp: if show_exact {
                Some(crate::v2::dynasty::influence_bp(world, &h.id))
            } else {
                None
            },
        });
    }

    let mut governors_view = Vec::with_capacity(world.governance.governors.len());
    for g in world.governance.governors.values() {
        // Delayed 1-month reveal after Audit (ONLY for owning Lord / System; NEVER greed_bp or death_month!).
        let revealed = g
            .audited_reveal_month
            .is_some_and(|reveal_m| now_month > reveal_m);
        let lord_owns = can_see_lord_private && (is_system || g.polity_id == viewer_polity_id);
        governors_view.push(ViewGovernor {
            id: g.id.clone(),
            polity_id: g.polity_id.clone(),
            name: g.name.clone(),
            planet_id: g.planet_id.clone(),
            appointed_month: g.appointed_month,
            term_end_month: g.term_end_month,
            ability_bp: g.ability_bp,
            loyalty_bp: g.loyalty_bp,
            audit_completed: g.audited_reveal_month.is_some(),
            proven_illicit: if lord_owns {
                Some(g.proven_illicit)
            } else {
                None
            },
            audited_last_month_skim: if lord_owns && revealed {
                Some(g.last_month_skim)
            } else {
                None
            },
            audited_cumulative_skim: if lord_owns && revealed {
                Some(g.cumulative_skim)
            } else {
                None
            },
            audited_estate_balance: if lord_owns && revealed {
                Some(
                    world
                        .ledger
                        .balance(&AccountId::GovernorEstate(g.id.clone())),
                )
            } else {
                None
            },
            planet_gdp: if lord_owns {
                world
                    .galaxy
                    .planets
                    .get(&g.planet_id)
                    .map(|p| p.dev.economy.monthly_gdp)
            } else {
                None
            },
            ai_note: if lord_owns {
                world
                    .galaxy
                    .planets
                    .get(&g.planet_id)
                    .map(|p| p.dev.last_ai_note.clone())
            } else {
                None
            },
        });
    }

    let candidates_view = if can_see_lord_private {
        world
            .governance
            .candidates
            .iter()
            .map(|c| ViewGovCandidate {
                id: c.id.clone(),
                name: c.name.clone(),
                ability_bp: c.ability_bp,
                trait_hint: c.trait_hint.clone(),
                expected_salary: c.expected_salary,
            })
            .collect()
    } else {
        Vec::new()
    };

    let active_kickbacks = if can_see_corp_private {
        world
            .governance
            .active_kickbacks
            .iter()
            .map(|k| ViewKickbackDemand {
                id: k.id.clone(),
                planet_id: k.planet_id.clone(),
                gov_id: k.gov_id.clone(),
                gov_name: k.gov_name.clone(),
                concession_id: k.concession_id.clone(),
                bribe_amount: k.bribe_amount,
                royalty_evasion_bp: k.royalty_evasion_bp,
                created_month: k.created_month,
            })
            .collect()
    } else {
        Vec::new()
    };

    let active_house_deals = if can_see_corp_private {
        world
            .governance
            .active_house_deals
            .iter()
            .map(|d| ViewHouseDealOffer {
                id: d.id.clone(),
                house_id: d.house_id.clone(),
                house_name: d.house_name.clone(),
                planet_id: d.planet_id.clone(),
                is_arms_contraband: d.is_arms_contraband,
                ship_role: d.ship_role.clone(),
                hull_class: d.hull_class,
                reward_trade: d.reward_trade,
                expires_day: d.expires_day,
            })
            .collect()
    } else {
        Vec::new()
    };

    let governance = ViewGovernance {
        planets: gov_planets,
        houses: houses_view,
        governors: governors_view,
        candidates: candidates_view,
        tyranny_bp: if can_see_lord_private {
            Some(world.governance.tyranny_bp)
        } else {
            None
        },
        tyranny_months_left: if can_see_lord_private {
            Some(world.governance.tyranny_months_left)
        } else {
            None
        },
        lord_tenure_ema_milli: if can_see_lord_private {
            Some(world.governance.lord_tenure_ema_milli)
        } else {
            None
        },
        active_kickbacks,
        active_house_deals,
        // --- [phase2-voyager-nomads] ---
        voyager_book: crate::v2::voyagers::project_voyager_book(world, seat),
    };

    // 4. Victoria 3 Fiscal & Tariffs View
    let host_polity = world.polities.get(viewer_polity_id);
    let tariffs_vec: Vec<ViewTariffRow> = host_polity
        .map(|p| {
            p.fiscal
                .tariffs
                .iter()
                .map(|(res, cfg)| ViewTariffRow {
                    resource_id: res.clone(),
                    category: crate::v2::vic3_economy::resource_category_with_data(
                        world.data(),
                        res,
                    )
                    .to_string(),
                    import_policy: cfg.import_policy,
                    export_policy: cfg.export_policy,
                    import_bp: cfg.import_bp,
                    export_bp: cfg.export_bp,
                    import_embargo: cfg.import_embargo,
                    export_embargo: cfg.export_embargo,
                })
                .collect()
        })
        .unwrap_or_default();

    let monthly = host_polity.filter(|_| can_see_lord_private).map(|p| {
        let sla = super::public_finance::compute_sla_upkeep(world, p);
        (super::public_finance::recurring_expense_with_sla(world, p, sla), sla)
    });
    let fiscal = ViewFiscal {
        recurring_estimate: monthly.map(|v| v.0),
        sla_estimate: monthly.map(|v| v.1),
        demos:world.ledger.demos.values().filter(|d|is_system||
            (is_lord && d.visible(world,viewer_polity_id))||
            (is_corp && world.corps.get(viewer_corp_id).is_some_and(|c|c.blueprints.contains_key(&d.blueprint_id)))).cloned()
            .map(|mut d|{if is_lord { d.house_recipients.clear(); } d}).collect(),
        demo_quotes:if is_corp {
            world.corps.get(viewer_corp_id).into_iter().flat_map(|c|c.blueprints.keys())
                .filter_map(|id|super::catalog::preview(world,viewer_corp_id,id).map(|q|(id.clone(),q))).collect()
        }else{BTreeMap::new()},
        demo_trials:world.ledger.demo_trials.iter().filter(|(id,_)|is_system||
            (is_corp && world.corps.get(viewer_corp_id).is_some_and(|c|c.blueprints.contains_key(*id))))
            .map(|(k,v)|(k.clone(),*v)).collect(),
        exchange: super::exchange::view(world,seat),
        bank: super::banking::view(world,seat),
        poll_tax_tier: host_polity
            .map(|p| p.fiscal.poll_tax_tier)
            .unwrap_or(PollTaxTier::Medium),
        consumption_tax_goods: host_polity
            .map(|p| p.fiscal.consumption_tax_goods.clone())
            .unwrap_or_default(),
        city_consumption_tax_bp: host_polity
            .map(|p| p.fiscal.city_consumption_tax_bp)
            .unwrap_or(1_000),
        sector_tax_bp: host_polity
            .map(|p| p.fiscal.sector_tax_bp.clone())
            .unwrap_or_default(),
        tariffs: tariffs_vec,
        shipping_cost_per_hop_milli: world.rules_cfg.shipping_cost_per_hop_milli,
        treasury: if can_see_lord_private {
            Some(
                world
                    .ledger
                    .balance(&AccountId::Polity(viewer_polity_id.to_string())),
            )
        } else {
            None
        },
        households_balance: if can_see_lord_private {
            Some(
                world
                    .ledger
                    .balance(&AccountId::Households(viewer_polity_id.to_string())),
            )
        } else {
            None
        },
        domestic_corp_pool_balance: if can_see_lord_private {
            Some(
                world
                    .ledger
                    .balance(&AccountId::DomesticCorpPool(viewer_polity_id.to_string())),
            )
        } else {
            None
        },
        policy: can_see_lord_private.then(|| super::policy::report(world, viewer_polity_id)),
        active_wars: if can_see_lord_private {
            world
                .polities
                .keys()
                .filter(|pid| pid.as_str() != viewer_polity_id)
                .filter_map(|pid| build_war_summary(world, viewer_polity_id, pid))
                .collect()
        } else {
            Vec::new()
        },
        vassal_of: if can_see_lord_private {
            world.ledger.vassals.get(viewer_polity_id).cloned()
        } else {
            None
        },
        mobilization: can_see_lord_private.then(|| super::mobilization::report(world,viewer_polity_id)),
        war_bonds_issued: if can_see_lord_private {
            host_polity.map(|p| p.war_bonds_issued)
        } else {
            None
        },
        war_bond_cap: if can_see_lord_private {
            host_polity.map(|p| p.war_bond_cap)
        } else {
            None
        },
        rd_monthly_subsidy: if can_see_lord_private {
            host_polity.map(|p| p.fiscal.rd_monthly_subsidy)
        } else {
            None
        },
        last_monthly_tax_revenue: if can_see_lord_private {
            host_polity.map(|p| p.last_monthly_tax_revenue)
        } else {
            None
        },
        last_city_consumption_tax: if can_see_lord_private {
            host_polity.map(|p| p.last_city_consumption_tax)
        } else {
            None
        },
        last_domestic_corp_tax: if can_see_lord_private {
            host_polity.map(|p| p.last_domestic_corp_tax)
        } else {
            None
        },
        last_player_corp_tax: if can_see_lord_private {
            host_polity.map(|p| p.last_player_corp_tax)
        } else {
            None
        },
        last_monthly_tariff_revenue: if can_see_lord_private {
            host_polity.map(|p| p.last_monthly_tariff_revenue)
        } else {
            None
        },
        last_monthly_expense: if can_see_lord_private {
            host_polity.map(|p| p.last_monthly_expense)
        } else {
            None
        },
        wonders: host_polity
            .map(|p| p.wonders.values().cloned().collect())
            .unwrap_or_default(),
        planet_routing: if can_see_lord_private {
            host_polity.map(|p| {
                p.fiscal
                    .planet_routing
                    .iter()
                    .map(|(pid, r)| ViewPlanetRouting {
                        planet_id: pid.clone(),
                        depot_system_id: r.depot_system_id.clone(),
                        store_depot_bp: r.store_depot_bp,
                        sell_domestic_bp: r.sell_domestic_bp,
                        export_intl_bp: r.export_intl_bp,
                    })
                    .collect()
            })
        } else {
            None
        },
        depot_stocks: if can_see_lord_private {
            let pol_owner = OwnerId::Polity(viewer_polity_id.to_string());
            let mut list: Vec<ViewStockLine> = world
                .assets
                .stocks
                .iter()
                .filter(|(k, v)| k.owner == pol_owner && v.raw() > 0)
                .map(|(k, &v)| ViewStockLine {
                    location_label: format_location(&k.location),
                    item_id: k.item.item_id.clone(),
                    process_id: k.item.process_id.clone(),
                    lien_contract_id: k.lien.clone(),
                    quantity: v,
                })
                .collect();
            list.sort_by(|a, b| a.item_id.cmp(&b.item_id).then(a.location_label.cmp(&b.location_label)));
            Some(list)
        } else {
            None
        },
        recent_external_reports: if can_see_lord_private {
            Some(
                world
                    .ledger
                    .external_reports
                    .iter()
                    .rev()
                    .take(12)
                    .rev()
                    .map(|r| ViewExternalFlow {
                        month: r.month,
                        net_external_flow: r.net_external_flow,
                        internal_money_supply: r.internal_money_supply,
                        zero_sum_residual: r.zero_sum_residual,
                    })
                    .collect(),
            )
        } else {
            None
        },
    };

    // 5. Domestic Market & Diplomatic Open-Market Interstellar Partners View
    let open_partner_ids =
        crate::v2::vic3_economy::open_market_partners(world, viewer_polity_id);
    let dom_book = world.markets.domestic.get(viewer_polity_id);
    let intl_book = &world.markets.international;
    let mut all_res: BTreeSet<String> = BTreeSet::new();
    for k in intl_book.prices.keys() {
        all_res.insert(k.clone());
    }
    if let Some(db) = dom_book {
        for k in db.prices.keys() {
            all_res.insert(k.clone());
        }
    }
    let open_market_partners: Vec<ViewOpenMarketPartner> = open_partner_ids
        .iter()
        .filter_map(|pid| {
            let pol = world.polities.get(pid)?;
            let mut prices = BTreeMap::new();
            let mut landed_import = BTreeMap::new();
            let mut net_export = BTreeMap::new();
            for res in &all_res {
                let p_dom = crate::v2::vic3_economy::domestic_price(world, pid, res);
                let (imp_q, _, _) =
                    crate::v2::vic3_economy::partner_import_quote(world, viewer_polity_id, pid, res);
                let (exp_q, _, _) =
                    crate::v2::vic3_economy::partner_export_quote(world, viewer_polity_id, pid, res);
                prices.insert(res.clone(), p_dom);
                landed_import.insert(res.clone(), imp_q);
                net_export.insert(res.clone(), exp_q);
            }
            let is_trade_pact = world
                .polities
                .get(viewer_polity_id)
                .and_then(|vp| vp.diplomacy.get(pid))
                .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
            Some(ViewOpenMarketPartner {
                polity_id: pid.clone(),
                polity_name: pol.name.clone(),
                color: pol.color.clone(),
                is_trade_pact,
                prices,
                landed_import,
                net_export,
            })
        })
        .collect();

    let now_month_idx = world.clock.month_index() as u64;
    let mut domestic_firms: Vec<ViewDomesticFirmListing> = Vec::new();
    let mut firm_stock_by_res: BTreeMap<String, Milli> = BTreeMap::new();
    let mut cheapest_ask_by_res: BTreeMap<String, (Milli, String)> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(viewer_polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let g_mode = world
            .governance
            .planets
            .get(&pl.id)
            .map(|r| gov_mode_str(&r.governance).to_string())
            .unwrap_or_else(|| "direct_rule".to_string());
        let shield_on = pl.dev.industry_policy.anti_takeover_until_month > now_month_idx;
        for sector in FirmSector::ALL {
            let Some(f) = pl.dev.firms.get(&sector) else {
                continue;
            };
            let spec =
                crate::v2::corporate_market::continuous_sector_spec_with_world(world, sector);
            let primary_res = spec
                .outputs_per_scale
                .first()
                .map(|&(r, _)| r)
                .unwrap_or("minerals");
            let ask_p =
                crate::v2::corporate_market::firm_ask_price(world, f, primary_res, viewer_polity_id);
            for &(out_res, _) in spec.outputs_per_scale {
                let st = f.output_inventory.get(out_res).copied().unwrap_or(Milli::ZERO);
                *firm_stock_by_res.entry(out_res.to_string()).or_insert(Milli::ZERO) += st;
                let res_ask =
                    crate::v2::corporate_market::firm_ask_price(world, f, out_res, viewer_polity_id);
                let replace = match cheapest_ask_by_res.get(out_res) {
                    None => true,
                    Some((best_p, _)) => res_ask < *best_p,
                };
                if replace {
                    cheapest_ask_by_res.insert(out_res.to_string(), (res_ask, f.name.clone()));
                }
            }
            domestic_firms.push(ViewDomesticFirmListing {
                firm_id: f.id.clone(),
                name: f.name.clone(),
                planet_id: pl.id.clone(),
                planet_name: pl.name.clone(),
                sector,
                sector_zh: sector.zh_name().to_string(),
                governance_mode: g_mode.clone(),
                level: f.level,
                capital_stock: f.capital_stock,
                installed_scale: f.installed_scale,
                efficiency_bp: f.efficiency_bp,
                cumulative_output: f.cumulative_output,
                specialization_months: f.specialization_months,
                learning_bonus_bp: f.learning_bonus_bp,
                labor_employed: f.labor_employed,
                target_labor: f.target_labor,
                cash: f.cash,
                valuation: f.valuation,
                unit_cost: f.last_unit_cost,
                ask_price: ask_p,
                sales_volume: f.last_sales_volume,
                sales_share_bp: f.last_sales_share_bp,
                utilization_bp: f.last_utilization_bp,
                net_profit: f.last_net_profit,
                tax_rate_bp: f.last_tax_rate_bp,
                tax_paid: f.last_tax_paid,
                dividend_paid: f.last_dividend_paid,
                capex_invested: f.last_capex_invested,
                player_corp_bp: f.ownership.player_corp_bp,
                parent_firm_bp: f.ownership.parent_firm_bp,
                controller_id: f.ownership.controller_id.clone(),
                supply_contract_player_corp: f.ownership.supply_contract_player_corp,
                anti_takeover_active: shield_on,
                output_inventory: f.output_inventory.clone(),
                status: f.last_status.clone(),
                ma_note: f.last_ma_note.clone(),
            });
        }
    }
    domestic_firms.sort_by(|a, b| {
        a.sector
            .cmp(&b.sector)
            .then_with(|| b.sales_share_bp.cmp(&a.sales_share_bp))
            .then_with(|| a.ask_price.cmp(&b.ask_price))
            .then_with(|| a.firm_id.cmp(&b.firm_id))
    });

    let interstellar_open = !open_market_partners.is_empty();
    let calc_change_bp = |hist: &[Milli]| -> i32 {
        if hist.len() < 2 {
            return 0;
        }
        let prev = hist[hist.len() - 2].raw();
        let curr = hist[hist.len() - 1].raw();
        if prev <= 0 {
            return 0;
        }
        (((curr as i128 - prev as i128) * 10_000) / (prev as i128)).clamp(-9_999, 99_999) as i32
    };

    let mut market_rows = Vec::with_capacity(all_res.len());
    for res in all_res {
        let base_price = intl_book
            .base_prices
            .get(&res)
            .copied()
            .or_else(|| dom_book.and_then(|d| d.base_prices.get(&res).copied()))
            .unwrap_or(Milli::from_int(2));
        let dom_price = dom_book
            .and_then(|d| d.prices.get(&res).copied())
            .unwrap_or(base_price);
        let first_partner_book = open_partner_ids
            .first()
            .and_then(|pid| world.markets.domestic.get(pid));
        let intl_price = if let Some(first_p) = open_partner_ids.first() {
            crate::v2::vic3_economy::domestic_price(world, first_p, &res)
        } else {
            intl_book.prices.get(&res).copied().unwrap_or(base_price)
        };
        let (imp_bp, exp_bp, imp_emb, exp_emb) = host_polity
            .and_then(|p| p.fiscal.tariffs.get(&res))
            .map(|t| (t.import_bp, t.export_bp, t.import_embargo, t.export_embargo))
            .unwrap_or((1_000, 1_000, false, false));
        let (landed_import, _, _) =
            crate::v2::vic3_economy::effective_import_quote(world, viewer_polity_id, &res);
        let (net_export, _, _) =
            crate::v2::vic3_economy::effective_export_quote(world, viewer_polity_id, &res);
        let dom_sup = dom_book
            .and_then(|d| {
                d.last_monthly_supply
                    .get(&res)
                    .copied()
                    .filter(|v| v.raw() > 0)
                    .or_else(|| d.monthly_supply.get(&res).copied())
            })
            .unwrap_or(Milli::ZERO);
        let dom_dem = dom_book
            .and_then(|d| {
                d.last_monthly_demand
                    .get(&res)
                    .copied()
                    .filter(|v| v.raw() > 0)
                    .or_else(|| d.monthly_demand.get(&res).copied())
            })
            .unwrap_or(Milli::ZERO);
        let intl_sup = if let Some(pb) = first_partner_book {
            pb.last_monthly_supply
                .get(&res)
                .copied()
                .filter(|v| v.raw() > 0)
                .or_else(|| pb.monthly_supply.get(&res).copied())
                .unwrap_or(Milli::ZERO)
        } else {
            intl_book
                .last_monthly_supply
                .get(&res)
                .copied()
                .filter(|v| v.raw() > 0)
                .or_else(|| intl_book.monthly_supply.get(&res).copied())
                .unwrap_or(Milli::ZERO)
        };
        let intl_dem = if let Some(pb) = first_partner_book {
            pb.last_monthly_demand
                .get(&res)
                .copied()
                .filter(|v| v.raw() > 0)
                .or_else(|| pb.monthly_demand.get(&res).copied())
                .unwrap_or(Milli::ZERO)
        } else {
            intl_book
                .last_monthly_demand
                .get(&res)
                .copied()
                .filter(|v| v.raw() > 0)
                .or_else(|| intl_book.monthly_demand.get(&res).copied())
                .unwrap_or(Milli::ZERO)
        };
        let domestic_history = dom_book
            .and_then(|d| d.price_history.get(&res).cloned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![dom_price]);
        let international_history = if interstellar_open {
            first_partner_book
                .and_then(|pb| pb.price_history.get(&res).cloned())
                .filter(|v| !v.is_empty())
                .or_else(|| intl_book.price_history.get(&res).cloned().filter(|v| !v.is_empty()))
                .unwrap_or_else(|| vec![intl_price])
        } else {
            Vec::new()
        };
        let domestic_change_bp = calc_change_bp(&domestic_history);
        let international_change_bp = if interstellar_open {
            calc_change_bp(&international_history)
        } else {
            0
        };
        let domestic_vs_base_bp = if base_price.raw() > 0 {
            (((dom_price.raw() as i128 - base_price.raw() as i128) * 10_000)
                / (base_price.raw() as i128))
            .clamp(-9_999, 99_999) as i32
        } else {
            0
        };
        let dom_vs_intl_spread_bp = if interstellar_open && intl_price.raw() > 0 {
            Some(
                (((dom_price.raw() as i128 - intl_price.raw() as i128) * 10_000)
                    / (intl_price.raw() as i128))
                .clamp(-9_999, 99_999) as i32,
            )
        } else {
            None
        };
        let domestic_firm_stock = firm_stock_by_res.get(&res).copied().unwrap_or(Milli::ZERO);
        let (cheapest_firm_ask, cheapest_firm_name) = match cheapest_ask_by_res.get(&res) {
            Some((p, n)) => (Some(*p), Some(n.clone())),
            None => (None, None),
        };
        market_rows.push(ViewMarketRow {
            resource_id: res.clone(),
            category: crate::v2::vic3_economy::resource_category_with_data(world.data(), &res)
                .to_string(),
            base_price,
            domestic_price: dom_price,
            international_price: intl_price,
            corp_landed_import_price: landed_import,
            corp_net_export_price: net_export,
            domestic_supply: dom_sup,
            domestic_demand: dom_dem,
            domestic_net: dom_sup - dom_dem,
            international_supply: intl_sup,
            international_demand: intl_dem,
            import_embargo: imp_emb,
            export_embargo: exp_emb,
            domestic_change_bp,
            domestic_vs_base_bp,
            international_change_bp,
            dom_vs_intl_spread_bp,
            import_tariff_bp: imp_bp,
            export_tariff_bp: exp_bp,
            domestic_firm_stock,
            cheapest_firm_ask,
            cheapest_firm_name,
            domestic_history,
            international_history,
        });
    }

    let signed_trade_pact_count = world
        .polities
        .get(viewer_polity_id)
        .map(|pol| {
            pol.diplomacy
                .iter()
                .filter(|(other, st)| {
                    matches!(st, DiplomaticState::TradePact)
                        && !crate::v2::wild_factions::is_non_civilized_polity(other)
                        && world.polities.get(*other).is_some_and(|op| !op.defeated)
                })
                .count() as u32
        })
        .unwrap_or(0);
    let markets = ViewMarkets {
        interstellar_market_open: interstellar_open,
        signed_trade_pact_count,
        open_market_partners,
        rows: market_rows,
        domestic_firms,
        price_history_index_bp: world.markets.price_history_index_bp.clone(),
        trade_gate_interventions: world.markets.trade_gate_interventions,
    };

    // 6. Corp Summary View (respecting `charter.audit_right`!)
    let corp = if let Some(c) = world.corps.get(viewer_corp_id) {
        let blueprints: Vec<ViewBlueprint> = c
            .blueprints
            .values()
            .map(|bp| ViewBlueprint {
                // A volumetric design also has a compatibility block_layout.
                // Never open that lossy projection as its editable source.
                model_kind: can_see_corp_bom.then(|| {
                    if world.assets.blueprint_deck_layouts.contains_key(&bp.id) {
                        BlueprintModel::MultiDeck
                    } else if bp.block_layout.is_some() {
                        BlueprintModel::MacroBlock
                    } else {
                        BlueprintModel::Legacy
                    }
                }),
                deck_layout: if can_see_corp_private {
                    world.assets.blueprint_deck_layouts.get(&bp.id).cloned()
                } else { None },
                id: bp.id.clone(),
                name: bp.name.clone(),
                hull_class: bp.hull_class,
                yard_scale: bp.hull_class.yard_scale(),
                parent_blueprint_id: bp.parent_blueprint_id.clone(),
                block_number: bp.block_number.max(1),
                thruster_tier: bp.thruster_tier,
                armor_tier: bp.armor_tier,
                weapon_tier: bp.weapon_tier,
                automation_tier: bp.automation_tier,
                process_id: bp.process_id.clone(),
                slots: bp.slots.clone(),
                prototype_tested: bp.prototype_tested,
                maturity_bp: bp.maturity_bp,
                patent_id: bp.patent_id.clone(),
                dry_mass_milli: bp.specs.dry_mass_milli,
                wet_mass_milli: bp.specs.wet_mass_milli,
                max_structural_mass_milli: bp.specs.max_structural_mass_milli,
                power_gen_milli: bp.specs.power_gen_milli,
                power_draw_milli: bp.specs.power_draw_milli,
                heat_gen_milli: bp.specs.heat_gen_milli,
                heat_diss_milli: bp.specs.heat_diss_milli,
                accel_milli: bp.specs.accel_milli,
                delta_v_milli: bp.specs.delta_v_milli,
                armor_milli: bp.specs.armor_milli,
                firepower_milli: bp.specs.firepower_milli,
                penetration_milli: bp.specs.penetration_milli,
                max_hp_milli: bp.specs.max_hp_milli,
                cargo_cap_milli: bp.specs.cargo_cap_milli,
                mining_yield_bp: bp.specs.mining_yield_bp,
                colony_speed_bp: bp.specs.colony_speed_bp,
                screen_bonus_bp: bp.specs.screen_bonus_bp,
                weapon_doctrine: bp.specs.weapon_doctrine.clone(),
                kinetic_firepower_milli: bp.specs.kinetic_firepower_milli,
                thermal_firepower_milli: bp.specs.thermal_firepower_milli,
                missile_firepower_milli: bp.specs.missile_firepower_milli,
                pd_intercept_milli: bp.specs.pd_intercept_milli,
                kinetic_resist_bp: bp.specs.kinetic_resist_bp,
                thermal_resist_bp: bp.specs.thermal_resist_bp,
                evasion_bp: bp.specs.evasion_bp,
                ew_power_bp: bp.specs.ew_power_bp,
                ew_resist_bp: bp.specs.ew_resist_bp,
                damage_control_bp: bp.specs.damage_control_bp,
                fleet_cmd_bp: bp.specs.fleet_cmd_bp,
                burst_rounds: bp.specs.burst_rounds,
                sustained_duty_bp: bp.specs.sustained_duty_bp,
                supply_save_bp: bp.specs.supply_save_bp,
                reliability_bp: bp.specs.reliability_bp,
                crew_nominal: bp.specs.crew_nominal,
                crew_min: bp.specs.crew_min,
                automation_bp: bp.specs.automation_bp,
                labor_hours: bp.specs.labor_hours,
                built_count: bp.built_count,
                estimated_cost: if can_see_corp_bom {
                    Some(bp.specs.estimated_cost)
                } else {
                    None
                },
                material_bom: if can_see_corp_bom {
                    Some(bp.specs.material_bom.clone())
                } else {
                    None
                },
                part_bom: if can_see_corp_bom {
                    Some(bp.specs.part_bom.clone())
                } else {
                    None
                },
                // --- [lego-ship-architect] ---
                block_layout: if can_see_corp_bom {
                    bp.block_layout.clone()
                } else {
                    None
                },
                block_eval: if can_see_corp_bom {
                    bp.block_eval.clone()
                } else {
                    None
                },
                capabilities: crate::v2::ship_blocks::blueprint_capabilities_with_data(
                    world.data(),
                    Some(c),
                    bp,
                ),
            })
            .collect();

        let shipyard_jobs: Vec<ViewShipyardJob> = c
            .shipyard_jobs
            .iter()
            .map(|j| {
                let material_orders = if can_see_corp_bom {
                    world
                        .ledger
                        .material_orders
                        .values()
                        .filter(|po| po.job_id == j.id)
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                let material_gaps = if can_see_corp_bom {
                    world
                        .ledger
                        .material_gaps
                        .values()
                        .filter(|g| g.job_id == j.id)
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                ViewShipyardJob {
                    can_cancel: can_see_corp_private && j.can_cancel(),
                    spot_replacement: can_see_corp_bom && j.spot_replacement,
                    materials_ordered: if can_see_corp_bom {j.materials_ordered.clone()} else {Default::default()},
                    materials_due: if can_see_corp_bom {j.materials_due.clone()} else {Default::default()},
                    staging_deadline_day: if can_see_corp_bom { j.staging_deadline_day } else { 0 },
                    material_orders,
                    material_gaps,
                    id: j.id.clone(),
                    blueprint_id: j.blueprint_id.clone(),
                    contract_id: j.contract_id.clone(),
                    lot_id: j.lot_id.clone(),
                    house_deal_id: j.house_deal_id.clone(),
                    deployment_mode: j.deployment_mode.clone(),
                    yard_scale: j.yard_scale.unwrap_or_else(|| {
                        c.blueprints
                            .get(&j.blueprint_id)
                            .map(|b| b.hull_class.yard_scale())
                            .unwrap_or(YardScale::Small)
                    }),
                    hull_custom_name: j.hull_custom_name.clone(),
                    keel_laid_day: j.keel_laid_day,
                    frozen_origin: j.frozen_origin.clone(),
                    is_prototype_trial: j.is_prototype_trial,
                    l2_parts_prestocked: j.l2_parts_prestocked,
                    total_labor: j.total_labor,
                    completed_labor: j.completed_labor,
                    stage_index: j.stage_index,
                    system_id: j.system_id.clone(),
                    bom_cost_paid: if can_see_corp_bom {
                        Some(j.bom_cost_paid)
                    } else {
                        None
                    },
                    // --- [phase0-clock-ledger] ---
                    settlement_mode: j.settlement_mode,
                    milestone_schedule: j.milestone_schedule.clone(),
                }
            })
            .collect();

        let factory_jobs: Vec<ViewFactoryJob> = if can_see_corp_private {
            c.factory_jobs
                .iter()
                .map(|j| ViewFactoryJob {
                    id: j.id.clone(),
                    workshop_id: j.workshop_id.clone(),
                    item_id: j.item_id.clone(),
                    process_id: j.process_id.clone(),
                    quantity: j.quantity,
                    total_labor: j.total_labor,
                    completed_labor: j.completed_labor,
                    location_label: format_location(&j.location),
                })
                .collect()
        } else {
            Vec::new()
        };

        let rd_projects: Vec<ViewRdProject> = if can_see_corp_private {
            c.rd_projects
                .iter()
                .map(|r| ViewRdProject {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    discipline: r.discipline.clone(),
                    work_required: r.work_required,
                    progress: r.progress,
                    assigned_teams: r.assigned_teams,
                    monthly_cost: r.monthly_cost,
                    completed: r.completed,
                    unlock_tag: r.unlock_tag.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };

        let stocks: Vec<ViewStockLine> = if can_see_corp_private {
            let corp_owner = OwnerId::Corp(c.id.clone());
            world
                .assets
                .stocks
                .iter()
                .filter(|(k, v)| k.owner == corp_owner && v.raw() > 0)
                .map(|(k, &v)| ViewStockLine {
                    location_label: format_location(&k.location),
                    item_id: k.item.item_id.clone(),
                    process_id: k.item.process_id.clone(),
                    lien_contract_id: k.lien.clone(),
                    quantity: v,
                })
                .collect()
        } else {
            Vec::new()
        };

        let recent_filings: Vec<ViewCorpFiling> = c
            .filings
            .iter()
            .rev()
            .take(12)
            .rev()
            .map(|f| ViewCorpFiling {
                month: f.month,
                revenue: f.revenue,
                tax_paid: f.tax_paid,
                profit_share_paid: f.profit_share_paid,
                dividend_payable: f.dividend_payable,
                cogs: if can_see_corp_bom { Some(f.cogs) } else { None },
                wages_and_opex: if can_see_corp_bom {
                    Some(f.wages_and_opex)
                } else {
                    None
                },
                rd_expense: if can_see_corp_bom {
                    Some(f.rd_expense)
                } else {
                    None
                },
                gross_profit: if can_see_corp_bom {
                    Some(f.gross_profit)
                } else {
                    None
                },
                cash_closing: if can_see_corp_bom {
                    Some(f.cash_closing)
                } else {
                    None
                },
            })
            .collect();

        let science_view: Option<ViewCorpScience> = if can_see_corp_private {
            let mut unlocked_processes = Vec::new();
            for pid in [
                "proc_budget_cast",
                "proc_standard",
                "proc_precision_light",
                "proc_mil_spec",
                "proc_cryo_thermal",
            ] {
                if crate::v2::corp_science::is_process_unlocked_with_data(world.data(), &c.science, &c.unlocked_tags, pid) {
                    unlocked_processes.push(pid.to_string());
                }
            }
            let physics_laws: Vec<ViewPhysicsLaw> = c
                .science
                .physics_laws
                .values()
                .map(|law| ViewPhysicsLaw {
                    domain: law.domain,
                    label_zh: law.domain.label_zh().to_string(),
                    fit_precision_bp: law.fit_precision_bp,
                    allocated_weight_bp: law.allocated_weight_bp,
                    empirical_test_count: law.empirical_test_count,
                    uncertainty_band_bp: crate::v2::corp_science::law_uncertainty_band_bp_with_data(&world.data_arc(), law),
                    estimated_sweet_spot_bp: estimated_law_sweet_spot_bp_with_data(&world.data_arc(),law),
                    curve_points: sample_law_curve_for_view_with_data(&world.data_arc(),law),
                    samples: law.samples.clone(),
                })
                .collect();
            let materials: Vec<ViewMaterialScience> = c
                .science
                .materials
                .values()
                .map(|mat| ViewMaterialScience {
                    family: mat.family,
                    label_zh: mat.family.label_zh().to_string(),
                    feed_resource: mat.family.feed_resource().to_string(),
                    characterization_bp: mat.characterization_bp,
                    grade_unlocked: mat.grade_unlocked,
                    allocated_weight_bp: mat.allocated_weight_bp,
                    empirical_test_count: mat.empirical_test_count,
                    estimated_safe_intensity_bp: crate::v2::corp_science::estimated_safe_intensity_bp_with_data(
                        &world.data_arc(),
                        mat,
                        "proc_standard",
                    ),
                    samples: mat.samples.clone(),
                })
                .collect();
            let components: Vec<ViewComponentDesign> = c
                .science
                .components
                .values()
                .map(|d| {
                    let eff_rel = d
                        .measured_specs
                        .as_ref()
                        .unwrap_or(&d.predicted_specs)
                        .reliability_bp;
                    let tel = c
                        .science
                        .reliability_telemetry
                        .get(&d.id)
                        .cloned()
                        .unwrap_or_default();
                    ViewComponentDesign {
                        id: d.id.clone(),
                        name: d.name.clone(),
                        category: d.category,
                        allowed_zone: d.category.allowed_zone(&d.subtype).to_string(),
                        subtype: d.subtype.clone(),
                        material_family: d.material_family,
                        process_id: d.process_id.clone(),
                        intensity_bp: d.intensity_bp,
                        tuning_bp: d.tuning_bp,
                        is_baseline_gen0: d.is_baseline_gen0,
                        stage: d.stage,
                        revision: d.revision,
                        tests_run: d.tests_run,
                        empirical_fit_bp: d.empirical_fit_bp,
                        predicted_specs: d.predicted_specs.clone(),
                        measured_specs: d.measured_specs.clone(),
                        last_report: d.last_report.clone(),
                        patent_id: d.patent_id.clone(),
                        built_units: d.built_units,
                        initial_teething_rel_bp: if tel.initial_teething_rel_bp > 0 {
                            tel.initial_teething_rel_bp
                        } else {
                            eff_rel
                        },
                        target_mature_rel_bp: if tel.target_mature_rel_bp > 0 {
                            tel.target_mature_rel_bp
                        } else {
                            eff_rel
                        },
                        upkeep_mult_bp: crate::v2::types::reliability_upkeep_mult_bp_with_bundle(
                            world.data(),
                            world.luts(),
                            eff_rel,
                            0,
                        ),
                        bench_test_cycles: tel.bench_test_cycles.max(d.tests_run as u32),
                        sea_trial_cycles: tel.sea_trial_cycles,
                        combat_stress_cycles: tel.combat_stress_cycles,
                        fleet_operating_part_months: tel.fleet_operating_part_months,
                    }
                })
                .collect();
            let patents: Vec<PatentRecordV2> = c.science.patents.values().cloned().collect();
            let mut cosmic_domains: Vec<ViewCosmicDomain> = Vec::with_capacity(6);
            for &dom_id in &crate::v2::corp_science::CANONICAL_COSMIC_DOMAINS {
                let default_ds = crate::v2::types::DomainObservationState::new(dom_id);
                let ds = c.science.domain_states.get(dom_id).unwrap_or(&default_ds);
                let (pub_u1, pub_u2) =
                    crate::v2::corp_science::public_upstream_slice_coords(world, &c.id, dom_id);
                let slice = sc_v2_data::ops::fitting::SliceContext {
                    x2_bp: ds.last_slice_x2_bp as i64,
                    scale_bp: ds.last_slice_scale_bp.clamp(2_000, 35_000) as i64,
                    material_idx: ds.last_slice_material.index() as u8,
                    u1_bp: pub_u1,
                    u2_bp: pub_u2,
                };
                let proj = ds.fitted.project_slice_curve(&ds.pool, slice.clone());
                let mut obs_vec: Vec<ViewDomainObservation> = ds
                    .pool
                    .all_observations()
                    .into_iter()
                    .map(|o| ViewDomainObservation {
                        x1_bp: o.x1_bp,
                        x2_bp: o.x2_bp,
                        scale_bp: o.scale_bp,
                        material_idx: o.material_idx,
                        y_bp: o.y_bp,
                        heat_bp: o.heat_bp,
                        instability_bp: o.instability_bp,
                        failure_code: o.failure_code,
                        noise_tier: o.noise_tier,
                        source_kind: o.source_kind,
                        day: o.day,
                    })
                    .collect();
                obs_vec.sort_by_key(|o| (o.day, o.x1_bp, o.x2_bp, o.scale_bp));
                let frontier_slug = crate::v2::corp_science::frontier_for_cosmic_domain(dom_id)
                    .map(|f| f.slug().to_string())
                    .unwrap_or_default();
                cosmic_domains.push(ViewCosmicDomain {
                    domain_id: dom_id.to_string(),
                    label_zh: crate::v2::corp_science::cosmic_domain_label_zh(dom_id).to_string(),
                    frontier_slug,
                    active_tier: format!("{:?}", proj.active_tier),
                    n_observations: ds.fitted.n_observations,
                    n_ok_observations: ds.fitted.n_ok_observations,
                    mad_raw_bp: ds.fitted.mad_raw_bp,
                    residual_rms_bp: ds.fitted.residual_rms_bp,
                    monthly_failures: ds.monthly_failures,
                    coverage_hist: ds.pool.coverage_hist,
                    slice,
                    slice_material_id: crate::v2::corp_science::material_slug(ds.last_slice_material)
                        .to_string(),
                    curve_points: proj.points,
                    recommended_probes: proj.recommended_probes,
                    anomaly_clusters: ds.fitted.anomaly_clusters.clone(),
                    pending_confirmation_tier: ds
                        .fitted
                        .pending_candidate
                        .as_ref()
                        .map(|p| format!("{:?}", p.params.tier)),
                    pending_confirmation_target: ds
                        .fitted
                        .pending_candidate
                        .as_ref()
                        .map(|p| p.confirmation_target),
                    observations: obs_vec,
                });
            }
            Some(ViewCorpScience {
                fom_thresholds_bp: crate::v2::patent_ecosystem::resolve_world_rd_gen_thresholds_bp(world).to_vec(),
                basic_monthly_budget: c.science.basic_monthly_budget,
                materials_monthly_budget: c.science.materials_monthly_budget,
                npc_tech_diffusion_bp: c.science.npc_tech_diffusion_bp,
                unlocked_processes,
                physics_laws,
                materials,
                components,
                patents,
                maintenance_summary: c.science.maintenance_summary.clone(),
                law_epoch: world.law_epoch,
                probe_cost_cr: world.data().i64_at(
                    "/physics/subtypes_and_fitting/fees_and_gates/science_probe_cash_cost_cr",
                    crate::v2::corp_science::SCIENCE_PROBE_CASH_COST_TRADE,
                ),
                cosmic_domains,
            })
        } else {
            None
        };

        let workshops: Vec<WorkshopLineState> = if can_see_corp_private {
            ComponentCategory::ALL
                .iter()
                .filter_map(|cat| c.workshops.get(cat.workshop_id()).cloned())
                .collect()
        } else {
            Vec::new()
        };
        let workshop_tasks: Vec<WorkshopOrderTaskV2> = if can_see_corp_private {
            c.workshop_tasks.clone()
        } else {
            Vec::new()
        };
        let assembly_yards: Vec<AssemblyYardState> = if can_see_corp_private {
            YardScale::ALL
                .iter()
                .map(|scale| {
                    c.assembly_yards
                        .get(scale)
                        .cloned()
                        .unwrap_or(AssemblyYardState {
                            scale: *scale,
                            berths: 0,
                            daily_labor_per_berth: scale.base_daily_labor_per_berth_with_data(world.data()),
                        })
                })
                .collect()
        } else {
            Vec::new()
        };

        let tooling_catalog: Vec<ViewToolingItem> = if can_see_corp_private {
            world.data().workshops_and_yards.tooling_catalog
                .iter()
                .map(|e| ViewToolingItem {
                    id: e.id.to_string(),
                    name: e.name.to_string(),
                    summary: e.summary.to_string(),
                    cash_cost: e.cash_cost_cr,
                    material_id: e.material_id.to_string(),
                    material_qty: e.material_qty,
                    unlocked: c.unlocked_tooling.contains(&e.id),
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut hull_layouts = BTreeMap::new();
        if can_see_corp_private {
            for (k, hc) in [
                ("corvette", HullClass::Corvette),
                ("destroyer", HullClass::Destroyer),
                ("cruiser", HullClass::Cruiser),
                ("battleship", HullClass::Battleship),
                ("mining", HullClass::Mining),
                ("freighter", HullClass::Freighter),
                ("colony", HullClass::Colony),
                ("survey", HullClass::Survey),
            ] {
                hull_layouts.insert(
                    k.to_string(),
                    hull_slot_layout_with_data(world.data(), hc),
                );
            }
        }

        let (corp_ships, damaged_naval_ships) = if can_see_corp_private {
            let corp_owner = OwnerId::Corp(c.id.clone());
            let busy_convoy_ships: BTreeSet<String> = c
                .convoys
                .iter()
                .filter_map(|cv| cv.ship_id.clone())
                .collect();
            let cs: Vec<ViewCorpShip> = world
                .assets
                .ships
                .values()
                .filter(|s| s.owner == corp_owner)
                .map(|s| ViewCorpShip {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    hull_class: s.specs.hull_class,
                    location_label: format_location(&s.location),
                    cargo_cap_milli: s.specs.cargo_cap_milli,
                    mining_yield_bp: s.specs.mining_yield_bp,
                    colony_speed_bp: s.specs.colony_speed_bp,
                    assigned_concession_id: c.mining_assignments.get(&s.id).cloned(),
                    in_convoy: busy_convoy_ships.contains(&s.id),
                    origin: s.origin.clone(),
                    // --- [lego-ship-architect] ---
                    block_layout: crate::v2::ship_blocks::resolve_ship_macro_state(world, &s.id)
                        .map(|(l, _)| l),
                    block_eval: crate::v2::ship_blocks::resolve_ship_macro_state(world, &s.id)
                        .map(|(_, e)| e),
                    capabilities: crate::v2::ship_blocks::resolve_ship_capabilities(world, s),
                    // --- [phase2-space-city] ---
                    space_city: crate::v2::space_city::project_ship_space_city_for_seat(
                        world, seat, &s.id,
                    ),
                    // --- [p3-boarding-cutaway] ---
                    boarding_campaign:
                        crate::v2::boarding_combat::project_ship_boarding_campaign_for_viewer(
                            world,
                            &s.id,
                            if is_system { None } else { Some(viewer_polity_id) },
                        ),
                    ship_chronicle: crate::v2::boarding_combat::project_ship_chronicle(
                        world, &s.id,
                    ),
                    cutaway_summary: crate::v2::boarding_combat::project_ship_cutaway_summary(
                        world, seat, &s.id,
                    ),
                    // --- [p3-damage-limphome] ---
                    regional_damage: crate::v2::regional_combat::project_ship_regional_damage(
                        world, &s.id,
                    ),
                    // --- [lifecycle-sla-maintenance] ---
                    maintenance: project_ship_maintenance_status(seat, world, &s.id),
                    // --- [interior-fitout-refit-ui] ---
                    interior_refit: crate::v2::ship_blocks::project_ship_interior_refit_summary(
                        world, seat, &s.id,
                    ),
                    // --- [multideck-ship-v2] ---
                    deck_runtime: world.assets.ship_deck_states.get(&s.id).cloned(),
                })
                .collect();

            let overhaul_wear_thresh = world.data().u16_at(
                "/rules/genesis_and_engine/projection_rules/overhaul_wear_threshold_bp",
                2_500,
            );
            let pol_owner = OwnerId::Polity(c.host_polity_id.clone());
            let dns: Vec<ViewDamagedNavalShip> = world
                .assets
                .ships
                .values()
                .filter(|s| {
                    if s.owner != pol_owner || !is_warship(s.specs.hull_class) || s.hp_milli <= 0 {
                        return false;
                    }
                    let hp_damaged = s.hp_milli < s.specs.max_hp_milli;
                    let reg_damaged = world
                        .assets
                        .ship_damage_profiles
                        .get(&s.id)
                        .is_some_and(|d| d.has_any_regional_damage());
                    let part_damaged = world
                        .assets
                        .ship_maintenance
                        .get(&s.id)
                        .is_some_and(|m| {
                            m.active_parts.iter().any(|p| {
                                p.condition != crate::v2::types::InstalledPartCondition::Scrapped
                                    && (p.condition
                                        != crate::v2::types::InstalledPartCondition::Active
                                        || p.wear_bp >= overhaul_wear_thresh)
                            })
                        });
                    hp_damaged || reg_damaged || part_damaged
                })
                .filter_map(|s| {
                    let sys_id = match &s.location {
                        LocationId::System(sid) | LocationId::Depot(sid) => sid.clone(),
                        _ => return None,
                    };
                    let (damaged_parts_count, destroyed_parts_count) = world
                        .assets
                        .ship_maintenance
                        .get(&s.id)
                        .map(|m| {
                            let mut dmg = 0u32;
                            let mut dst = 0u32;
                            for p in &m.active_parts {
                                match p.condition {
                                    crate::v2::types::InstalledPartCondition::Damaged
                                    | crate::v2::types::InstalledPartCondition::Malfunctioning => {
                                        dmg = dmg.saturating_add(p.quantity);
                                    }
                                    crate::v2::types::InstalledPartCondition::Active
                                        if p.wear_bp >= overhaul_wear_thresh =>
                                    {
                                        dmg = dmg.saturating_add(p.quantity);
                                    }
                                    crate::v2::types::InstalledPartCondition::Destroyed => {
                                        dst = dst.saturating_add(p.quantity);
                                    }
                                    _ => {}
                                }
                            }
                            (dmg, dst)
                        })
                        .unwrap_or((0, 0));
                    let cmd = s.specs.hull_class.command_size_with_data(world.data()) as i64;
                    let est = super::policy_host::eval_world_lua_policy(
                        world,
                        "ui/projection_rules.lua",
                        "compute_damaged_ship_overhaul_estimate",
                        &serde_json::json!({
                            "command_size": cmd,
                            "hp_milli": s.hp_milli,
                            "max_hp_milli": s.specs.max_hp_milli,
                        }),
                    )
                    .ok();
                    let est_alloys_need = Milli(
                        est.as_ref()
                            .and_then(|v| v.get("est_alloys_milli").and_then(|x| x.as_i64()))
                            .unwrap_or(2_000),
                    );
                    let est_armor_need = Milli(
                        est.as_ref()
                            .and_then(|v| v.get("est_armor_milli").and_then(|x| x.as_i64()))
                            .unwrap_or(1_000),
                    );
                    Some(ViewDamagedNavalShip {
                        id: s.id.clone(),
                        name: s.name.clone(),
                        hull_class: s.specs.hull_class,
                        system_id: sys_id,
                        hp_milli: s.hp_milli,
                        max_hp_milli: s.specs.max_hp_milli,
                        est_alloys_need,
                        est_armor_need,
                        damaged_parts_count,
                        destroyed_parts_count,
                    })
                })
                .collect();
            (cs, dns)
        } else {
            (Vec::new(), Vec::new())
        };

        let tutorial_view = if can_see_corp_private {
            let t = &c.tutorial;
            let has_custom_cert = c
                .science
                .components
                .values()
                .any(|d| !d.is_baseline_gen0 && d.stage == ComponentDevStage::Certified);
            let eval_out = super::policy_host::eval_world_lua_policy(
                world,
                "ui/tutorials_and_keyframes.lua",
                "evaluate_corp_tutorial",
                &serde_json::json!({
                    "science_configured": t.science_configured,
                    "prototype_tested": t.prototype_tested,
                    "has_custom_cert": has_custom_cert,
                    "blueprint_saved": t.blueprint_saved,
                    "workshop_or_trade_done": t.workshop_or_trade_done,
                    "workshop_tasks_count": c.workshop_tasks.len(),
                    "order_or_build_done": t.order_or_build_done,
                    "total_deliveries": c.total_deliveries,
                    "shipyard_jobs_count": c.shipyard_jobs.len(),
                    "patent_or_concession_done": t.patent_or_concession_done,
                    "patents_count": c.science.patents.len(),
                }),
            )
            .ok();
            let done_flags: Vec<bool> = eval_out
                .as_ref()
                .and_then(|v| v.get("step_done").and_then(|a| a.as_array()))
                .map(|arr| arr.iter().map(|x| x.as_bool().unwrap_or(false)).collect())
                .unwrap_or_default();
            let cfg_steps = &world.data().ux_and_tutorials.corp_tutorial.steps;
            let steps: Vec<ViewCorpTutorialStep> = cfg_steps
                .iter()
                .enumerate()
                .map(|(idx, st)| ViewCorpTutorialStep {
                    id: st.id.clone(),
                    title: st.title.clone(),
                    hint: st.hint.clone(),
                    target_tab: st.target_tab.clone(),
                    done: done_flags.get(idx).copied().unwrap_or(false),
                })
                .collect();
            let current_step = eval_out
                .as_ref()
                .and_then(|v| v.get("current_step").and_then(|x| x.as_u64()))
                .map(|x| x as u8)
                .unwrap_or_else(|| {
                    steps
                        .iter()
                        .position(|s| !s.done)
                        .unwrap_or(steps.len().saturating_sub(1)) as u8
                });
            let all_core_done = eval_out
                .as_ref()
                .and_then(|v| v.get("all_core_done").and_then(|x| x.as_bool()))
                .unwrap_or_else(|| steps.iter().all(|s| s.done));
            Some(ViewCorpTutorial {
                active: t.active && !t.skipped && !t.completed,
                skipped: t.skipped,
                completed: t.completed,
                reward_claimed: t.reward_claimed,
                current_step,
                all_core_done,
                steps,
            })
        } else {
            None
        };

        ViewCorpSummary {
            id: c.id.clone(),
            name: c.name.clone(),
            host_polity_id: c.host_polity_id.clone(),
            hq_system_id: c.hq_system_id.clone(),
            controller_kind: controller_label(&c.controller),
            shipyard_bays: c.shipyard_bays,
            labor_per_day_per_bay: c.labor_per_day_per_bay,
            rd_team_capacity: c.rd_team_capacity,
            unlocked_tags: c.unlocked_tags.clone(),
            receivership_active: c.receivership_active,
            distress_months: c.distress_months,
            bank_overdue: if can_see_corp_bom || c.receivership_active || c.distress_months > 0 {
                let cseat = Seat::Corp {
                    corp_id: c.id.clone(),
                };
                Some(crate::v2::banking::view(world, &cseat).map_or(Milli::ZERO, |v| v.overdue))
            } else {
                None
            },
            recovery_cash_floor: if can_see_corp_bom || c.receivership_active || c.distress_months > 0 {
                Some(crate::v2::planetary::estimate_corp_recovery_cash_floor(world, c))
            } else {
                None
            },
            matching_suspended_until_month: c.matching_suspended_until_month,
            total_deliveries: c.total_deliveries,
            advance_purchases: can_see_corp_bom.then(||world.ledger.yard_batches.get(&c.id).copied().unwrap_or_default()),
            total_material_receivables: can_see_corp_bom.then(|| {
                world
                    .ledger
                    .material_orders
                    .values()
                    .filter(|po| po.corp_id == c.id)
                    .fold(Milli::ZERO, |acc, po| acc + po.receivable_balance)
            }),
            freighter_inquiry: can_see_corp_bom && world.ledger.mobilization.get(&c.host_polity_id).is_some_and(|b|b.carrier.prepaid_job.is_some()),
            unsold_hulls: can_see_corp_bom.then(|| world.ledger.offers.keys()
                .filter(|id| world.assets.ships.get(*id)
                    .is_some_and(|s| matches!(&s.owner, OwnerId::Corp(cid) if cid == &c.id)))
                .count() as u32),
            audit_cost_visible: can_see_corp_bom,
            cash: if can_see_corp_bom {
                Some(world.ledger.balance(&AccountId::Corp(c.id.clone())))
            } else {
                None
            },
            dividend_payable: if can_see_corp_bom {
                Some(c.dividend_payable)
            } else {
                None
            },
            wages_payable: if can_see_corp_bom {
                Some(c.wages_payable)
            } else {
                None
            },
            rd_carryforward: if can_see_corp_private {
                Some(c.rd_carryforward)
            } else {
                None
            },
            cumulative_profit: if can_see_corp_bom {
                Some(c.cumulative_profit)
            } else {
                None
            },
            blueprints,
            infra_build_queue: if can_see_corp_private {
                c.infra_build_queue.iter().map(|j| {
                    let eta_days = j.total_days.saturating_sub(j.completed_days);
                    ViewInfraJob {
                        job: j.clone(), eta_days,
                        refundable: world.ledger.work_funds.get(&j.id)
                            .map_or(Milli::ZERO, |f| f.refund(eta_days.into()))
                            + world.ledger.reserved_inputs.get(&j.id).map_or(Milli::ZERO, |r| r.paid),
                    }
                }).collect()
            } else { Vec::new() },
            shipyard_jobs,
            patent_count: c.science.patents.len() as u32,
            doctrine: c.doctrine,
            overtime_shift: c.overtime_shift,
            workforce_eff_bp: c.last_workforce_eff_bp.max(4_000),
            branches: c.branches.clone(),
            factory_jobs,
            rd_projects,
            stocks,
            recent_filings,
            science: science_view,
            workshops,
            workshop_tasks,
            assembly_yards,
            tooling_catalog,
            unlocked_tooling: if can_see_corp_private {
                c.unlocked_tooling.clone()
            } else {
                BTreeSet::new()
            },
            hull_layouts,
            convoys: if can_see_corp_private {
                c.convoys.clone()
            } else {
                Vec::new()
            },
            auto_haul_concessions: c.auto_haul_concessions,
            corp_ships,
            damaged_naval_ships,
            smuggling_level: c.smuggling_level,
            smuggling_heat_bp: if can_see_corp_private {
                Some(c.smuggling_heat_bp)
            } else {
                None
            },
            corp_bonds_issued: if can_see_corp_bom {
                Some(c.corp_bonds_issued)
            } else {
                None
            },
            tutorial: tutorial_view,
            vanguard_workshop: if is_corp || is_system {
                Some(crate::v2::vanguard::project_vanguard_summary(
                    world,
                    &c.host_polity_id,
                ))
            } else {
                None
            },
        }
    } else {
        ViewCorpSummary {
            id: viewer_corp_id.to_string(),
            name: String::new(),
            host_polity_id: viewer_polity_id.to_string(),
            hq_system_id: String::new(),
            controller_kind: "none".to_string(),
            shipyard_bays: 0,
            labor_per_day_per_bay: 0,
            rd_team_capacity: 0,
            unlocked_tags: BTreeSet::new(),
            receivership_active: false,
            distress_months: 0,
            bank_overdue: None,
            recovery_cash_floor: None,
            matching_suspended_until_month: 0,
            total_deliveries: 0,
            unsold_hulls: None,
            advance_purchases: None,
            total_material_receivables: None,
            freighter_inquiry: false,
            audit_cost_visible: can_see_corp_bom,
            cash: None,
            dividend_payable: None,
            wages_payable: None,
            rd_carryforward: None,
            cumulative_profit: None,
            blueprints: Vec::new(),
            infra_build_queue: Vec::new(),
            shipyard_jobs: Vec::new(),
            patent_count: 0,
            doctrine: CorpDoctrine::VerticalTitan,
            overtime_shift: false,
            workforce_eff_bp: 10_000,
            branches: Vec::new(),
            factory_jobs: Vec::new(),
            rd_projects: Vec::new(),
            stocks: Vec::new(),
            recent_filings: Vec::new(),
            science: None,
            workshops: Vec::new(),
            workshop_tasks: Vec::new(),
            assembly_yards: Vec::new(),
            tooling_catalog: Vec::new(),
            unlocked_tooling: BTreeSet::new(),
            hull_layouts: BTreeMap::new(),
            convoys: Vec::new(),
            auto_haul_concessions: true,
            corp_ships: Vec::new(),
            damaged_naval_ships: Vec::new(),
            smuggling_level: SmugglingLevel::None,
            smuggling_heat_bp: None,
            corp_bonds_issued: None,
            tutorial: None,
            vanguard_workshop: None,
        }
    };

    // 7. Contracts View (scoped to viewer's polity / player corp so rival AI tenders do not leak)
    let tenders: Vec<ViewRfqTender> = world
        .contracts
        .tenders
        .values()
        .filter(|t| t.status != RfqStatus::Cancelled)
        .filter(|t| is_system || hud::tender_visible(world, t, viewer_polity_id, viewer_corp_id, is_corp))
        .map(|t| {
            let quoted_seller = t
                .corp_quote_seller_id
                .as_deref()
                .unwrap_or(viewer_corp_id);
            let show_bom = is_system
                || (is_corp && quoted_seller == viewer_corp_id)
                || (can_see_corp_bom
                    && t.buyer_polity == viewer_polity_id
                    && quoted_seller == viewer_corp_id);
            let buyer_polity_name = world
                .polities
                .get(&t.buyer_polity)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| t.buyer_polity.clone());
            let (seller_name, seller_polity_id, seller_polity_name) = t
                .corp_quote_seller_id
                .as_deref()
                .and_then(|sid| world.corps.get(sid))
                .map(|c| {
                    let pname = world
                        .polities
                        .get(&c.host_polity_id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| c.host_polity_id.clone());
                    (
                        Some(c.name.clone()),
                        Some(c.host_polity_id.clone()),
                        Some(pname),
                    )
                })
                .unwrap_or((None, None, None));
            ViewRfqTender {
                id: t.id.clone(),
                buyer_polity: t.buyer_polity.clone(),
                buyer_polity_name,
                title: t.title.clone(),
                hull_class: t.spec.hull_class,
                quantity: t.spec.quantity,
                min_armor_milli: t.spec.min_armor_milli,
                min_firepower_milli: t.spec.min_firepower_milli,
                min_delta_v_milli: t.spec.min_delta_v_milli,
                max_crew_nominal: t.spec.max_crew_nominal,
                deadline_day: t.spec.deadline_day,
                price_cap_per_ship: t.spec.price_cap_per_ship,
                matching_deadline_day: t.matching_deadline_day,
                corp_quote_unit_price: t.corp_quote_unit_price,
                corp_quote_blueprint_id: t.corp_quote_blueprint_id.clone(),
                corp_quote_seller_id: t.corp_quote_seller_id.clone(),
                corp_quote_seller_name: seller_name,
                corp_quote_seller_polity_id: seller_polity_id,
                corp_quote_seller_polity_name: seller_polity_name,
                corp_audited_unit_cost: if show_bom {
                    t.corp_quote_blueprint_id.as_ref().and_then(|bp_id| {
                        world
                            .corps
                            .get(quoted_seller)
                            .and_then(|c| c.blueprints.get(bp_id))
                            .map(|bp| bp.specs.estimated_cost)
                    })
                } else {
                    None
                },
                partner_available: super::contracts::eligible_yard(world, t),
                npc_anchor_name: t.npc_anchor.npc_name.clone(),
                npc_anchor_unit_price: t.npc_anchor.unit_price,
                is_requisition: t.is_requisition,
                status: t.status,
            }
        })
        .collect();

    let procurements: Vec<ViewProcurement> = world
        .contracts
        .procurements
        .values()
        .filter(|p| {
            is_system
                || p.buyer_polity == viewer_polity_id
                || (is_corp && p.seller_id == viewer_corp_id)
        })
        .map(|p| ViewProcurement {
            id: p.id.clone(),
            buyer_polity: p.buyer_polity.clone(),
            seller_is_player_corp: p.seller_is_player_corp,
            seller_id: p.seller_id.clone(),
            blueprint_id: p.blueprint_id.clone(),
            hull_class: p.hull_class,
            total_price: p.total_price,
            tax_bp_at_award: p.tax_bp_at_award,
            deadline_day: p.deadline_day,
            is_requisition: p.is_requisition,
            status: p.status,
            lots: p
                .lots
                .iter()
                .map(|l| ViewDeliveryLot {
                    lot_id: l.lot_id.clone(),
                    unit_price: l.unit_price,
                    advance_released: l.advance_released,
                    progress_released: l.progress_released,
                    retention_released: l.retention_released,
                    build_job_id: l.build_job_id.clone(),
                    delivered_ship_id: l.delivered_ship_id.clone(),
                    status: l.status,
                })
                .collect(),
            // --- [phase0-clock-ledger] ---
            settlement_mode: p.settlement_mode,
            milestone_schedule: p.milestone_schedule.clone(),
        })
        .collect();

    let auctions: Vec<ViewConcessionAuction> = world
        .contracts
        .auctions
        .values()
        .filter(|a| is_system || a.polity_id == viewer_polity_id)
        .map(|a| ViewConcessionAuction {
            id: a.id.clone(),
            polity_id: a.polity_id.clone(),
            deposit_id: a.deposit_id.clone(),
            planet_id: a.planet_id.clone(),
            system_id: a.system_id.clone(),
            resource_id: a.resource_id.clone(),
            term_months: a.term_months,
            min_upfront: a.min_upfront,
            royalty_bp: a.royalty_bp,
            performance_bond: a.performance_bond,
            opens_month: a.opens_month,
            closes_month: a.closes_month,
            deposit_capacity: world
                .galaxy
                .deposits
                .get(&a.deposit_id)
                .map(|d| d.base_capacity)
                .unwrap_or(Milli::from_int(20)),
            suggested_committed_output: world
                .galaxy
                .deposits
                .get(&a.deposit_id)
                .map(|d| d.base_capacity.mul_bp_floor(8_500).max(Milli::from_int(5)))
                .unwrap_or(Milli::from_int(18)),
            has_corp_bid: a.corp_bid.is_some(),
            my_sealed_bid: if can_see_corp_private { a.corp_bid } else { None },
        })
        .collect();

    let concessions: Vec<ViewConcession> = world
        .contracts
        .concessions
        .values()
        .filter(|c| is_system || c.polity_id == viewer_polity_id || c.holder_is_player_corp)
        .map(|c| ViewConcession {
            id: c.id.clone(),
            polity_id: c.polity_id.clone(),
            deposit_id: c.deposit_id.clone(),
            planet_id: c.planet_id.clone(),
            system_id: c.system_id.clone(),
            resource_id: c.resource_id.clone(),
            holder_is_player_corp: c.holder_is_player_corp,
            holder_name: c.holder_name.clone(),
            term_months: c.term_months,
            remaining_months: c.remaining_months,
            royalty_bp: c.royalty_bp,
            committed_output: c.committed_output,
            performance_bond: c.performance_bond,
            security_reserve: c.security_reserve,
            underperform_months: c.underperform_months,
            blockaded_days_total: c.blockaded_days_total,
            status: c.status,
            last_month_output: c.last_month_output,
        })
        .collect();

    let survey_ship_orders: Vec<ViewSurveyShipOrder> = if can_see_corp_private {
        world
            .survey_agencies
            .get(viewer_polity_id)
            .and_then(|ag| ag.active_ship_offer.as_ref())
            .map(|o| {
                vec![ViewSurveyShipOrder {
                    id: o.id.clone(),
                    polity_id: o.polity_id.clone(),
                    agency_name: o.agency_name.clone(),
                    hull_class: o.hull_class,
                    min_capability_bp: o.min_capability_bp,
                    reward_trade: o.reward_trade,
                    expires_day: o.expires_day,
                }]
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // --- [prototype-pitch-ai] Privacy-filtered PitchBook projection (zero hidden bias leak before sea trial!) ---
    let pitch_book = {
        use crate::v2::ship_pitch::{compute_slipway_economics_comparison, PitchStage};
        let pb = &world.contracts.pitch_book;
        let cred_bp = pb.credibility_bp_with_policy(
            &world.player_corp_id,
            &world.data().peacetime_and_pitch.pitch,
        );
        let proposals: Vec<ViewPitchProposal> = pb
            .proposals
            .values()
            .filter(|p| {
                is_system
                    || can_see_corp_private && p.corp_id == world.player_corp_id
                    || is_lord && p.target_polity_id == viewer_polity_id
            })
            .map(|p| {
                let (lord_counter_price, lord_counter_note) = match &p.stage {
                    PitchStage::CounterOffered {
                        lord_offer_price,
                        requested_note,
                        ..
                    } => (Some(*lord_offer_price), Some(requested_note.clone())),
                    _ => (None, None),
                };
                let (follow_on_budget, modernization_refit_slots) = match &p.stage {
                    PitchStage::CertifiedBlockI {
                        follow_on_budget,
                        modernization_refit_slots,
                    } => (Some(*follow_on_budget), Some(*modernization_refit_slots)),
                    _ => (None, None),
                };
                let reject_reason = match &p.stage {
                    PitchStage::Rejected { reason } => Some(reason.clone()),
                    _ => None,
                };
                let prototype_progress_pct = p.prototype_job_id.as_ref().and_then(|jid| {
                    world
                        .corps
                        .get(&p.corp_id)
                        .and_then(|c| c.shipyard_jobs.iter().find(|j| &j.id == jid))
                        .map(|j| {
                            ((j.completed_labor as u128 * 100) / (j.total_labor.max(1) as u128))
                                as u32
                        })
                });
                let rep = p.sea_trial_report.as_ref();
                let (adj_ceil, r_cost) = match &p.stage {
                    PitchStage::RectificationOffered {
                        adjusted_ceiling_price,
                        rect_cost,
                    } => (Some(*adjusted_ceiling_price), Some(*rect_cost)),
                    _ => (
                        rep.map(|r| r.adjusted_ceiling_price),
                        rep.map(|r| r.rect_cost),
                    ),
                };
                let outfitting_progress_pct = match &p.stage {
                    PitchStage::OutfittingLeadShip {
                        outfitting_job_id, ..
                    } => pb.bare_hull_outfitting_jobs.get(outfitting_job_id).map(|oj| {
                        ((oj.completed_labor as u128 * 100) / (oj.total_labor.max(1) as u128))
                            as u32
                    }),
                    _ => None,
                };
                let is_lead_ship_refurbished = p
                    .prototype_ship_id
                    .as_ref()
                    .is_some_and(|sid| pb.lead_ship_refurbished_ids.contains(sid));
                ViewPitchProposal {
                    id: p.id.clone(),
                    corp_id: p.corp_id.clone(),
                    target_polity_id: p.target_polity_id.clone(),
                    blueprint_id: p.blueprint_id.clone(),
                    blueprint_name: p.blueprint_name.clone(),
                    hull_class: p.hull_class,
                    pitch_kind: p.pitch_kind.as_str().to_string(),
                    pitch_kind_label: p.pitch_kind.label_zh().to_string(),
                    tech_family_key: p.tech_family_key.clone(),
                    stage_kind: p.stage.kind_str().to_string(),
                    stage_label: p.stage.label_zh().to_string(),
                    negotiation_round: p.negotiation_round,
                    initial_ask_price: p.initial_ask_price,
                    current_ask_price: p.current_ask_price,
                    lord_counter_price,
                    lord_counter_note,
                    agreed_prototype_price: p.agreed_prototype_price,
                    cost_overrun_share_bp: p.cost_overrun_share_bp,
                    uncertainty_bp: p.uncertainty_bp,
                    predicted_firepower_milli: p.predicted_specs.firepower_milli,
                    predicted_dv_milli: p.predicted_specs.delta_v_milli,
                    predicted_armor_milli: p.predicted_specs.armor_milli,
                    predicted_max_hp_milli: p.predicted_specs.max_hp_milli,
                    predicted_crew_nominal: p.predicted_specs.crew_nominal,
                    estimated_cost: can_see_corp_bom.then_some(p.predicted_specs.estimated_cost),
                    schedule: ViewProgramBuildSchedule {
                        structural_sections: p.schedule.structural_sections,
                        prototype_drydock_days: p.schedule.prototype_drydock_days,
                        slow_tempo_new_build_days: p.schedule.slow_tempo_new_build_days,
                        modernization_refit_days: p.schedule.modernization_refit_days,
                        modernization_refit_cost_bp: p.schedule.modernization_refit_cost_bp,
                        monopoly_series_unit_price: p.schedule.monopoly_series_unit_price,
                        modernization_refit_unit_price: p.schedule.modernization_refit_unit_price,
                        estimated_direct_cost: can_see_corp_bom
                            .then_some(p.schedule.estimated_direct_cost),
                        net_profit_per_slipway_day: can_see_corp_bom
                            .then_some(p.schedule.net_profit_per_slipway_day),
                        refit_net_profit_per_slipway_day: can_see_corp_bom
                            .then_some(p.schedule.refit_net_profit_per_slipway_day),
                    },
                    prototype_contract_id: p.prototype_contract_id.clone(),
                    prototype_job_id: p.prototype_job_id.clone(),
                    prototype_progress_pct,
                    prototype_ship_id: p.prototype_ship_id.clone(),
                    measured_firepower_milli: rep.map(|r| r.measured_specs.firepower_milli),
                    measured_dv_milli: rep.map(|r| r.measured_specs.delta_v_milli),
                    measured_armor_milli: rep.map(|r| r.measured_specs.armor_milli),
                    measured_max_hp_milli: rep.map(|r| r.measured_specs.max_hp_milli),
                    firepower_delta_bp: rep.map(|r| r.firepower_delta_bp),
                    dv_delta_bp: rep.map(|r| r.dv_delta_bp),
                    armor_delta_bp: rep.map(|r| r.armor_delta_bp),
                    composite_perf_delta_bp: rep.map(|r| r.composite_perf_delta_bp),
                    real_cost_delta_bp: rep.map(|r| r.real_cost_delta_bp),
                    sea_trial_outcome: rep.map(|r| r.outcome.as_str().to_string()),
                    sea_trial_outcome_label: rep.map(|r| r.outcome.label_zh().to_string()),
                    adjusted_ceiling_price: adj_ceil,
                    rect_cost: r_cost,
                    credibility_before_bp: rep.map(|r| r.credibility_before_bp),
                    credibility_after_bp: rep.map(|r| r.credibility_after_bp),
                    follow_on_budget,
                    modernization_refit_slots,
                    reject_reason,
                    merchant_converted: p.merchant_converted,
                    bare_hull_core_stage: p.bare_hull_core_stage,
                    pending_revision_directive: p.pending_revision_directive.clone(),
                    revision_count: p.revision_count,
                    follow_on_truncated: p.follow_on_truncated,
                    bare_hull_sold_to_buyer: p.bare_hull_sold_to_buyer.clone(),
                    outfitting_progress_pct,
                    is_lead_ship_refurbished,
                    admiralty_notes: p.admiralty_notes.clone(),
                    created_day: p.created_day,
                    updated_day: p.updated_day,
                }
            })
            .collect();

        let active_refit_jobs: Vec<ViewModernizationRefitJob> = pb
            .refit_jobs
            .values()
            .filter(|r| {
                is_system
                    || can_see_corp_private && r.corp_id == world.player_corp_id
                    || is_lord && r.polity_id == viewer_polity_id
            })
            .map(|r| ViewModernizationRefitJob {
                id: r.id.clone(),
                pitch_id: r.pitch_id.clone(),
                polity_id: r.polity_id.clone(),
                ship_id: r.ship_id.clone(),
                ship_name: r.ship_name.clone(),
                hull_class: r.hull_class,
                yard_scale: r.yard_scale,
                target_blueprint_id: r.target_blueprint_id.clone(),
                target_blueprint_name: r.target_blueprint_name.clone(),
                contract_price: r.contract_price,
                direct_cost_paid: can_see_corp_bom.then_some(r.direct_cost_paid),
                total_labor: r.total_labor,
                completed_labor: r.completed_labor,
                progress_pct: ((r.completed_labor as u128 * 100) / (r.total_labor.max(1) as u128))
                    as u32,
                started_day: r.started_day,
                estimated_days: r.estimated_days,
                execution_style: r.execution_style.as_str().to_string(),
                execution_style_zh: r.execution_style.label_zh().to_string(),
                shipyard_system_id: r.shipyard_system_id.clone(),
                recall_transit_days_remaining: r.recall_transit_days_remaining,
                inherited_reliability_bp: r.inherited_reliability_bp,
                changed_parts_summary: r.quote_breakdown.changed_parts_summary.clone(),
                old_parts_salvage_credit: r.quote_breakdown.old_parts_salvage_credit,
                rd_amortization_cost: r.quote_breakdown.rd_amortization_cost,
            })
            .collect();

        let testbed_ships: Vec<ViewTestbedShip> = if is_system || can_see_corp_private {
            pb.testbed_ships
                .values()
                .filter(|t| is_system || t.corp_id == world.player_corp_id)
                .map(|t| {
                    let (ship_name, hull_class) = world
                        .assets
                        .ships
                        .get(&t.ship_id)
                        .map(|s| (s.name.clone(), s.specs.hull_class))
                        .unwrap_or_else(|| (t.ship_id.clone(), HullClass::Corvette));
                    ViewTestbedShip {
                        ship_id: t.ship_id.clone(),
                        ship_name,
                        hull_class,
                        mounted_component_id: t.mounted_component_id.clone(),
                        mounted_component_name: t.mounted_component_name.clone(),
                        cumulative_test_months: t.cumulative_test_months,
                        cumulative_reliability_gain_bp: t.cumulative_reliability_gain_bp,
                        was_secondhand: t.was_secondhand,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        let active_outfitting_jobs: Vec<ViewBareHullOutfittingJob> = pb
            .bare_hull_outfitting_jobs
            .values()
            .filter(|o| {
                is_system
                    || can_see_corp_private && o.corp_id == world.player_corp_id
                    || is_lord && o.polity_id == viewer_polity_id
            })
            .map(|o| ViewBareHullOutfittingJob {
                id: o.id.clone(),
                pitch_id: o.pitch_id.clone(),
                polity_id: o.polity_id.clone(),
                ship_id: o.ship_id.clone(),
                blueprint_name: o.blueprint_name.clone(),
                hull_class: o.hull_class,
                revision_directive: o.revision_directive.clone(),
                total_labor: o.total_labor,
                completed_labor: o.completed_labor,
                progress_pct: ((o.completed_labor as u128 * 100) / (o.total_labor.max(1) as u128))
                    as u32,
                truncate_follow_on: o.truncate_follow_on,
            })
            .collect();

        let slipway_economics = if can_see_corp_bom {
            compute_slipway_economics_comparison(world, &world.player_corp_id, viewer_polity_id)
        } else {
            Vec::new()
        };

        ViewPitchBook {
            corp_credibility_bp: cred_bp,
            calibrated_family_uncertainties_bp: pb.calibrated_family_uncertainties_bp.clone(),
            proposals,
            active_refit_jobs,
            testbed_ships,
            active_outfitting_jobs,
            slipway_economics,
        }
    };

    // --- [p3-blindbox-century] ---
    let blind_box_book = crate::v2::blind_box::project_blind_box_book(world, seat);

    let contracts = ViewContracts {
        tenders,
        procurements,
        auctions,
        concessions,
        survey_ship_orders,
        pitch_book,
        blind_box_book: blind_box_book.clone(),
    };

    // 8. Military View
    let pop_pools: Vec<ViewPopPool> = if can_see_lord_private {
        host_polity
            .map(|p| {
                p.pop_pools
                    .iter()
                    .map(|(pid, pool)| {
                        let total = pool.total_persons();
                        let cap = ((total as i128 * world.rules_cfg.max_monthly_draft_bp as i128)
                            / 10_000) as i64;
    let training = |id: &str, label_zh: String, persons, left: u32| {
        let fund = world.ledger.work_funds.get(id)?;
        if !matches!(&fund.payer, AccountId::Polity(owner) if owner == viewer_polity_id) {
            return None;
        }
        Some(ViewTraining {
            id: id.into(),
            label_zh,
            persons,
            total_days: fund.total,
            completed_days: fund.total.saturating_sub(left.into()),
            refundable: fund.refund(left.into()),
        })
    };
    let mut training_queue: Vec<_> = pool
        .training_cohorts
        .iter()
        .filter_map(|j| training(&j.id, "海军新兵".into(), j.persons, j.days_left))
        .collect();
    if let Some(g) = world.governance.ground_warfare.planet_forces.get(pid) {
        training_queue.extend(g.training_queue.iter().filter_map(|j| {
            let label = world
                .data()
                .ground_units
                .get(j.canonical_unit_id())
                .map_or_else(|| j.canonical_unit_id().into(), |d| d.label_zh.clone());
            training(&j.id, label, j.reserved_persons, j.days_left)
        }));
    }
                        ViewPopPool {
                            demob_queue: pool.demob_cohorts.iter().map(|c| ViewDemob {
                                id: c.id.clone(),
                                persons: c.persons,
                                days_left: c.days_left,
                            }).collect(),
                            training_queue,
                            ground_training_persons: pool.ground_training_persons,
                            ground_garrison_persons: pool.ground_garrison_persons,
                            planet_id: pid.clone(),
                            civilian_persons: pool.civilian_persons,
                            training_persons: pool.training_persons,
                            naval_reserve_persons: pool.naval_reserve_persons,
                            demob_persons: pool.demob_persons,
                            assigned_ship_persons: pool.assigned_ship_persons,
                            total_persons: total,
                            monthly_drafted_persons: pool.monthly_drafted_persons,
                            monthly_draft_cap: cap,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut fleets_view = Vec::new();
    for pol in world.polities.values() {
        for flt in pol.fleets.values() {
            if flt.ship_ids.is_empty() {
                continue;
            }
            // Fog of War: hide foreign fleets outside active sensor range!
            if !is_system
                && flt.owner_polity != viewer_polity_id
                && !active_sensor_sys.contains(&flt.system_id)
            {
                continue;
            }
            let (mut total_cmd, mut escorts, mut capitals) = (0u32, 0u32, 0u32);
            for sh in flt.ship_ids.iter().filter_map(|sid| world.assets.ships.get(sid)) {
                let hull = sh.specs.hull_class;
                let size = hull.command_size_with_data(world.data());
                total_cmd += size;
                if hull.is_small_screen() { escorts += size; }
                if hull.is_capital() { capitals += size; }
            }
            let ratio = world.try_luts().map_or_else(
                || world.data().i64_at("/combat/naval_and_regional/naval_combat/screening_ratio_bp", 4_000),
                |l| l.rule_i64("/naval/combat/screening_ratio_bp", 4_000),
            );
            let screen_status_zh = if capitals == 0 {
                "轻型分舰队".to_owned()
            } else if i128::from(escorts) * 10_000 >= i128::from(capitals) * i128::from(ratio) {
                format!("护屏 {escorts}/{capitals}")
            } else {
                format!("护屏不足 {escorts}/{capitals}")
            };
            let hide_route = !can_see_lord_private && flt.owner_polity == viewer_polity_id
                || (is_lord && flt.owner_polity != viewer_polity_id);
            let aim_doc = world
                .assets
                .fleet_aim_doctrines
                .get(&flt.id)
                .copied()
                .unwrap_or_default();
            fleets_view.push(ViewFleet {
                screen_status_zh,
                id: flt.id.clone(),
                name: flt.name.clone(),
                owner_polity: flt.owner_polity.clone(),
                owner_house: flt.owner_house.clone(),
                system_id: flt.system_id.clone(),
                route: if hide_route {
                    Vec::new()
                } else {
                    flt.route.clone()
                },
                travel_days_left: if hide_route { 0 } else { flt.travel_days_left },
                ship_ids: flt.ship_ids.clone(),
                ship_count: flt.ship_ids.len() as u32,
                total_command_size: total_cmd,
                doctrine: flt.doctrine,
                retreat_threshold_bp: flt.retreat_threshold_bp,
                // --- [p3-damage-limphome] ---
                target_region_doctrine: aim_doc.as_str().to_string(),
                target_region_doctrine_label: aim_doc.label_zh().to_string(),
            });
        }
    }

    let ships_view: Vec<ViewShip> = world
        .assets
        .ships
        .values()
        .filter(|s| {
            if is_system {
                true
            } else if is_lord {
                s.owner == OwnerId::Polity(viewer_polity_id.to_string())
            } else {
                // Corp sees ships belonging to Corp or host polity (without Lord secret logistics)
                s.owner == OwnerId::Corp(viewer_corp_id.to_string())
                    || s.owner == OwnerId::Polity(viewer_polity_id.to_string())
            }
        })
        .map(|s| {
            let owner_pol = match &s.owner {
                OwnerId::Polity(p) => Some(p.clone()),
                _ => None,
            };
            let loc_sys = match &s.location {
                LocationId::System(sid) | LocationId::Depot(sid) => Some(sid.clone()),
                LocationId::InTransit { from, .. } => Some(from.clone()),
                LocationId::TradeGate => None,
            };
            let is_owned_by_viewer = owner_pol.as_deref() == Some(viewer_polity_id);
            ViewShip {
                id: s.id.clone(),
                name: s.name.clone(),
                owner_polity: owner_pol,
                hull_class: s.specs.hull_class,
                hp_milli: s.hp_milli,
                max_hp_milli: s.specs.max_hp_milli,
                crew_assigned: s.crew_assigned,
                crew_nominal: s.specs.crew_nominal,
                crew_min: s.specs.crew_min,
                crew_efficiency_bp: super::policy_host::eval_world_lua_policy(
                    world,
                    "ui/projection_rules.lua",
                    "compute_crew_efficiency_bp",
                    &serde_json::json!({
                        "crew_assigned": s.crew_assigned,
                        "crew_min": s.specs.crew_min,
                        "crew_nominal": s.specs.crew_nominal,
                    }),
                )
                .ok()
                .and_then(|v| v.get("efficiency_bp").and_then(|x| x.as_u64()))
                .unwrap_or(0) as u32,
                training_bp: s.training_bp,
                fuel_ratio_bp: s.fuel_ratio_bp,
                supply_ratio_bp: s.supply_ratio_bp,
                reliability_bp: s.specs.reliability_bp,
                firepower_milli: s.specs.firepower_milli,
                armor_milli: s.specs.armor_milli,
                accel_milli: s.specs.accel_milli,
                location_system_id: loc_sys,
                fleet_id: s.fleet_id.clone(),
                origin: s.origin.clone(),
                // --- [lego-ship-architect] ---
                block_layout: if can_see_corp_bom || is_owned_by_viewer
                {
                    crate::v2::ship_blocks::resolve_ship_macro_state(world, &s.id).map(|(l, _)| l)
                } else {
                    None
                },
                block_eval: if can_see_corp_bom {
                    crate::v2::ship_blocks::resolve_ship_macro_state(world, &s.id).map(|(_, e)| e)
                } else {
                    None
                },
                capabilities: crate::v2::ship_blocks::resolve_ship_capabilities(world, s),
                // --- [phase0-clock-ledger] ---
                cohorts: world
                    .assets
                    .ship_cohorts
                    .get(&s.id)
                    .cloned()
                    .unwrap_or_default(),
                // --- [phase2-space-city] ---
                space_city: crate::v2::space_city::project_ship_space_city_for_seat(
                    world, seat, &s.id,
                ),
                // --- [p3-boarding-cutaway] ---
                boarding_campaign:
                    crate::v2::boarding_combat::project_ship_boarding_campaign_for_viewer(
                        world,
                        &s.id,
                        if is_system { None } else { Some(viewer_polity_id) },
                    ),
                ship_chronicle: crate::v2::boarding_combat::project_ship_chronicle(world, &s.id),
                cutaway_summary: crate::v2::boarding_combat::project_ship_cutaway_summary(
                    world, seat, &s.id,
                ),
                // --- [p3-damage-limphome] ---
                regional_damage: crate::v2::regional_combat::project_ship_regional_damage(
                    world, &s.id,
                ),
                // --- [lifecycle-sla-maintenance] ---
                maintenance: project_ship_maintenance_status(seat, world, &s.id),
                // --- [interior-fitout-refit-ui] ---
                interior_refit: if can_see_corp_bom || is_owned_by_viewer
                {
                    crate::v2::ship_blocks::project_ship_interior_refit_summary(
                        world, seat, &s.id,
                    )
                } else {
                    None
                },
                // --- [multideck-ship-v2] Seat-isolated: NEVER leak enemy internal decks! ---
                deck_runtime: if can_see_corp_bom || is_owned_by_viewer {
                    world.assets.ship_deck_states.get(&s.id).cloned()
                } else {
                    None
                },
            }
        })
        .collect();

    let active_battles: Vec<ViewBattle> = world
        .battles
        .iter()
        .map(|b| {
            let sys_name = world
                .galaxy
                .systems
                .get(&b.system_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| b.system_id.clone());
            let att_name = world
                .polities
                .get(&b.attacker_polity)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| b.attacker_polity.clone());
            let def_name = world
                .polities
                .get(&b.defender_polity)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| b.defender_polity.clone());

            let side_stats = |pid: &str| -> (u32, u8, i64, bool, i64) {
                let mut cnt = 0u32;
                let mut cur_hp = 0i128;
                let mut max_hp = 0i128;
                let mut fp = 0i128;
                let mut has_cap = false;
                let mut avg_ev = 0i128;
                for sh in world.assets.ships.values() {
                    if sh.hp_milli <= 0 {
                        continue;
                    }
                    let in_sys = matches!(&sh.location, LocationId::System(s) if s == &b.system_id);
                    if !in_sys {
                        continue;
                    }
                    if matches!(&sh.owner, OwnerId::Polity(op) if op == pid) {
                        cnt += 1;
                        cur_hp += sh.hp_milli as i128;
                        max_hp += sh.specs.max_hp_milli.max(1) as i128;
                        fp += sh.specs.firepower_milli.max(0) as i128;
                        avg_ev += sh.specs.evasion_bp as i128;
                        if sh.specs.hull_class.is_capital() {
                            has_cap = true;
                        }
                    }
                }
                let hp_pct = if max_hp > 0 {
                    ((cur_hp * 100) / max_hp).clamp(0, 100) as u8
                } else {
                    0
                };
                let ev = if cnt > 0 { (avg_ev / cnt as i128) as i64 } else { 0 };
                (cnt, hp_pct, (fp / 1_000) as i64, has_cap, ev)
            };

            let (att_cnt, att_hp, att_fp, att_cap, att_ev) = side_stats(&b.attacker_polity);
            let (def_cnt, def_hp, def_fp, def_cap, def_ev) = side_stats(&b.defender_polity);
            let viewer_involved =
                b.attacker_polity == viewer_polity_id || b.defender_polity == viewer_polity_id;
            let enemy_pid = if b.attacker_polity == viewer_polity_id {
                b.defender_polity.as_str()
            } else {
                b.attacker_polity.as_str()
            };
            let (enemy_has_cap, enemy_ev) = if enemy_pid == b.defender_polity {
                (def_cap, def_ev)
            } else {
                (att_cap, att_ev)
            };
            let viewer_fleet_ids: Vec<String> = if viewer_involved {
                world
                    .polities
                    .get(viewer_polity_id)
                    .map(|p| {
                        p.fleets
                            .values()
                            .filter(|f| {
                                f.owner_house.is_none()
                                    && f.system_id == b.system_id
                                    && !f.ship_ids.is_empty()
                            })
                            .map(|f| f.id.clone())
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };

            let aim_out = super::policy_host::eval_world_lua_policy(
                world,
                "ui/projection_rules.lua",
                "recommend_battle_aim_region",
                &serde_json::json!({
                    "enemy_is_void_swarm": enemy_pid == crate::v2::void_swarm::VOID_SWARM_POLITY_ID,
                    "enemy_is_non_civilized": crate::v2::wild_factions::is_non_civilized_polity(enemy_pid),
                    "enemy_has_capital": enemy_has_cap,
                    "enemy_evasion_bp": enemy_ev,
                }),
            )
            .ok();
            let rec_aim = aim_out
                .as_ref()
                .and_then(|v| v.get("region").and_then(|x| x.as_str()))
                .unwrap_or("thermal_power_trunk");
            let rec_lbl = aim_out
                .as_ref()
                .and_then(|v| v.get("label_zh").and_then(|x| x.as_str()))
                .unwrap_or("散热翼与主配电干线 (热瘫痪)");
            let rec_reason = aim_out
                .as_ref()
                .and_then(|v| v.get("reason_zh").and_then(|x| x.as_str()))
                .unwrap_or("压制敌舰散热与配电干线可使其武器充能占空比暴跌，加速全线击溃");

            let intel_mods = crate::v2::combat_intel::compute_intel_volley_modifiers(
                world,
                viewer_polity_id,
                enemy_pid,
            );
            let fmt_bp_mult = |bp: i128| -> String {
                let b = bp.max(0);
                format!("{}.{:02}×", b / 10_000, (b % 10_000) / 100)
            };
            let intel_mult_summary_zh = format!(
                "矛/盾克制倍率：动能 {} · 热能 {} · 导弹 {}",
                fmt_bp_mult(intel_mods.kinetic_mult_bp),
                fmt_bp_mult(intel_mods.thermal_mult_bp),
                fmt_bp_mult(intel_mods.missile_mult_bp),
            );

            ViewBattle {
                id: b.id.clone(),
                system_id: b.system_id.clone(),
                system_name: sys_name,
                attacker_polity: b.attacker_polity.clone(),
                attacker_name: att_name,
                defender_polity: b.defender_polity.clone(),
                defender_name: def_name,
                started_day: b.started_day,
                rounds: b.rounds,
                attacker_losses: b.attacker_losses,
                defender_losses: b.defender_losses,
                attacker_ship_count: att_cnt,
                defender_ship_count: def_cnt,
                attacker_hp_pct: att_hp,
                defender_hp_pct: def_hp,
                attacker_firepower_k: att_fp,
                defender_firepower_k: def_fp,
                viewer_is_involved: viewer_involved,
                viewer_fleet_ids,
                recommended_aim_region: rec_aim.to_string(),
                recommended_aim_label_zh: rec_lbl.to_string(),
                recommended_aim_reason_zh: rec_reason.to_string(),
                intel_mult_summary_zh,
            }
        })
        .collect();

    let recent_reports: Vec<ViewBattleReport> = world
        .battle_reports
        .iter()
        .rev()
        .take(20)
        .rev()
        .map(|r| ViewBattleReport {
            id: r.id.clone(),
            system_id: r.system_id.clone(),
            system_name: r.system_name.clone(),
            attacker_polity: r.attacker_polity.clone(),
            defender_polity: r.defender_polity.clone(),
            winner_polity: r.winner_polity.clone(),
            day: r.day,
            rounds: r.rounds,
            attacker_ships_lost: r.attacker_ships_lost,
            defender_ships_lost: r.defender_ships_lost,
            attacker_crew_lost: r.attacker_crew_lost,
            defender_crew_lost: r.defender_crew_lost,
            summary: r.summary.clone(),
        })
        .collect();

    // --- [p3-boarding-cutaway] ---
    let active_boardings = crate::v2::boarding_combat::project_visible_boarding_campaigns(
        world,
        viewer_polity_id,
        is_system,
    );
    let boarding_targets = if is_lord || is_system {
        crate::v2::boarding_combat::project_boarding_target_options(world, viewer_polity_id)
    } else {
        Vec::new()
    };

    let peacetime_ops = if is_lord || is_system {
        crate::v2::peacetime_ops::project_peacetime_ops_summary(world, viewer_polity_id)
    } else {
        crate::v2::peacetime_ops::ViewPeacetimeOpsSummary::default()
    };
    let combat_intel =
        crate::v2::combat_intel::project_combat_intel_for_polity(world, viewer_polity_id);
    let ground_warfare = if is_lord || is_system {
        crate::v2::ground_warfare::project_ground_warfare_summary(world, viewer_polity_id)
    } else {
        crate::v2::ground_warfare::ViewGroundWarfareSummary::default()
    };
    let vanguard = if is_lord || is_system {
        crate::v2::vanguard::project_vanguard_summary(world, viewer_polity_id)
    } else {
        crate::v2::vanguard::ViewVanguardSummary::default()
    };

    let military = ViewMilitary {
        pop_pools,
        fleets: fleets_view,
        ships: ships_view,
        active_battles,
        recent_reports,
        // --- [p3-boarding-cutaway] ---
        active_boardings,
        boarding_targets,
        // --- [peacetime-dual-use-ops] ---
        peacetime_ops,
        // --- [spear-shield-combat-intel] ---
        combat_intel,
        // --- [ground-boarding-multi-branch] ---
        ground_warfare,
        // --- [vanguard-elite-wargear] ---
        vanguard,
    };

    // 9. Imperial Charter View
    let charter = ViewCharter {
        corp_tax_bp: world.charter.corp_tax_bp,
        pending_tax_bp: world.charter.pending_tax_bp,
        profit_share_bp: world.charter.profit_share_bp,
        audit_right: world.charter.audit_right,
        reserved_labor_bp: world.charter.reserved_labor_bp,
        arms_export: world.charter.arms_export,
        last_tax_change_day: world.charter.last_tax_change_day,
        pending_proposal: world.charter.pending_proposal.as_ref().map(|p| {
            ViewCharterProposal {
                id: p.id.clone(),
                proposer: p.proposer.clone(),
                corp_tax_bp: p.corp_tax_bp,
                profit_share_bp: p.profit_share_bp,
                audit_right: p.audit_right,
                reserved_labor_bp: p.reserved_labor_bp,
                arms_export: p.arms_export,
                created_day: p.created_day,
            }
        }),
    };

    // 9b. Authoritative Lua+JSON Evaluation of the Space Lord Tutorial (ZERO hardcoded Rust steps!)
    let lord_tutorial = {
        let lt = &world.lord_tutorial;
        let player_pid = world.player_polity_id.as_str();
        let player_surveyed = world
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.owner_polity.as_deref() == Some(player_pid)
                    || s.surveyed_by.contains(player_pid)
            })
            .count();
        let player_owned_sys = world
            .galaxy
            .systems
            .values()
            .filter(|s| s.owner_polity.as_deref() == Some(player_pid))
            .count();
        let player_owned_or_col_planets = world
            .galaxy
            .planets
            .values()
            .filter(|p| p.owner_polity.as_deref() == Some(player_pid))
            .count();

        let eval_out = super::policy_host::eval_world_lua_policy(
            world,
            "ui/tutorials_and_keyframes.lua",
            "evaluate_lord_tutorial",
            &serde_json::json!({
                "player_surveyed": player_surveyed,
                "player_owned_sys": player_owned_sys,
                "player_owned_or_col_planets": player_owned_or_col_planets,
                "fiscal_action_done": lt.fiscal_action_done,
                "auctions_count": world.contracts.auctions.len(),
                "concessions_count": world.contracts.concessions.len(),
                "tenders_count": world.contracts.tenders.len(),
                "procurements_count": world.contracts.procurements.len(),
                "draft_or_sortie_done": lt.draft_or_sortie_done,
                "court_action_done": lt.court_action_done,
                "completed": lt.completed,
                "reward_claimed": lt.reward_claimed,
            }),
        )
        .ok();
        let done_flags: Vec<bool> = eval_out
            .as_ref()
            .and_then(|v| v.get("step_done").and_then(|a| a.as_array()))
            .map(|arr| arr.iter().map(|x| x.as_bool().unwrap_or(false)).collect())
            .unwrap_or_default();
        let cfg_steps = &world.data().ux_and_tutorials.lord_tutorial.steps;
        let steps: Vec<ViewTutorialStep> = cfg_steps
            .iter()
            .enumerate()
            .map(|(idx, st)| ViewTutorialStep {
                id: st.id.clone(),
                title: st.title.clone(),
                hint: st.hint.clone(),
                target_tab: st.target_tab.clone(),
                done: done_flags.get(idx).copied().unwrap_or(false),
            })
            .collect();
        let all_core_done = eval_out
            .as_ref()
            .and_then(|v| v.get("all_core_done").and_then(|x| x.as_bool()))
            .unwrap_or_else(|| steps.iter().take(steps.len().saturating_sub(1)).all(|s| s.done));
        let current_step = eval_out
            .as_ref()
            .and_then(|v| v.get("current_step").and_then(|x| x.as_u64()))
            .map(|x| x as u8)
            .unwrap_or_else(|| {
                steps
                    .iter()
                    .position(|st| !st.done)
                    .unwrap_or(steps.len().saturating_sub(1)) as u8
            });

        ViewLordTutorial {
            active: is_lord && lt.active,
            skipped: lt.skipped,
            completed: lt.completed,
            reward_claimed: lt.reward_claimed,
            current_step,
            all_core_done,
            steps,
        }
    };

    // 9c. Zero-recompile seat-isolated Lua UI panel extensions (`scripts/v2/ui/view_extensions.lua`)
    let ui_ext: BTreeMap<String, serde_json::Value> = {
        let mut seat_custom = world
            .custom_state()
            .get("shared")
            .cloned()
            .unwrap_or_default();
        let seat_scope_key = if is_corp {
            format!("corp:{viewer_corp_id}")
        } else {
            format!("lord:{viewer_polity_id}")
        };
        if let Some(own_custom) = world.custom_state().get(&seat_scope_key) {
            for (k, v) in own_custom {
                seat_custom.insert(k.clone(), v.clone());
            }
        }
        let ui_ctx = if is_corp {
            let corp_ref = world.corps.get(viewer_corp_id);
            let maint = corp_ref.map(|c| &c.science.maintenance_summary);
            serde_json::json!({
                "seat_role": "corp",
                "corp_cash_milli": world.ledger.balance(&AccountId::Corp(viewer_corp_id.to_string())).raw(),
                "last_month_sla_rev_milli": maint.map(|m| m.last_month_sla_revenue.raw()).unwrap_or(0),
                "last_month_part_cost_milli": maint
                    .map(|m| (m.last_month_vendor_part_upkeep + m.last_month_inhouse_service_cost).raw())
                    .unwrap_or(0),
                "testbed_count": world
                    .contracts
                    .pitch_book
                    .testbed_ships
                    .values()
                    .filter(|t| t.corp_id == viewer_corp_id)
                    .count(),
                "active_outfitting_count": world
                    .contracts
                    .pitch_book
                    .bare_hull_outfitting_jobs
                    .values()
                    .filter(|o| o.corp_id == viewer_corp_id)
                    .count(),
                "seat_custom_state": seat_custom,
            })
        } else {
            let pol_ref = world.polities.get(viewer_polity_id);
            serde_json::json!({
                "seat_role": "lord",
                "treasury_milli": world.ledger.balance(&AccountId::Polity(viewer_polity_id.to_string())).raw(),
                "monthly_tax_milli": pol_ref
                    .map(|p| (p.last_monthly_tax_revenue + p.last_monthly_tariff_revenue).raw())
                    .unwrap_or(0),
                "monthly_expense_milli": pol_ref.map(|p| p.last_monthly_expense.raw()).unwrap_or(0),
                "owned_systems": owned_sys.len(),
                "fleet_count": pol_ref.map(|p| p.fleets.len()).unwrap_or(0),
                "seat_custom_state": seat_custom,
            })
        };
        super::policy_host::eval_world_lua_policy(
            world,
            "ui/view_extensions.lua",
            "project_seat_ui",
            &ui_ctx,
        )
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
    };

    // 10. Recent logs (last 40 entries, strictly filtered by seat visibility / fog-of-war!)
    let mut recent_logs: Vec<String> = world
        .logs
        .iter()
        .rev()
        .filter(|line| {
            if (is_lord || is_corp) && line.contains("[NPC_INTERNAL]") {
                return false;
            }
            if is_lord && line.contains("[CORP_ONLY]") {
                return false;
            }
            if is_corp && line.contains("[LORD_ONLY]") {
                return false;
            }
            true
        })
        .take(40)
        .map(|line| {
            line.replace("[NPC_INTERNAL] ", "")
                .replace("[NPC_INTERNAL]", "")
                .replace("[CORP_ONLY] ", "")
                .replace("[CORP_ONLY]", "")
                .replace("[LORD_ONLY] ", "")
                .replace("[LORD_ONLY]", "")
        })
        .collect();
    recent_logs.reverse();

    let mut view = SeatView {
        hud_pulse: ViewHudPulse::default(),
        history_series: world.markets.history.for_seat(seat),
        schema_version: world.schema_version,
        room_id: world.room_id.clone(),
        map_seed: world.map_seed.clone(),
        seat: seat.clone(),
        day: world.clock.day,
        month: now_month,
        day_of_month: world.clock.day_of_month(),
        date: world.clock.format_date(),
        game_over_reason: world.game_over_reason.clone(),
        galaxy,
        polities: polities_view,
        governance,
        fiscal,
        markets,
        corp,
        contracts,
        military,
        charter,
        survey_agency: survey_agency_view,
        // --- [phase2-patent-ecosystem] ---
        patent_ecosystem: crate::v2::patent_ecosystem::project_patent_ecosystem(world, seat),
        // --- [p3-blindbox-century] ---
        blind_box: blind_box_book,
        // --- [p4b-regional-yards] ---
        regional_shipyards: crate::v2::regional_shipyards::project_regional_shipyards_book(
            world, seat,
        ),
        // --- [p4c-rebellion-parliament] ---
        regime_and_parliament: crate::v2::rebellion_regime::project_regime_and_parliament(
            world, seat,
        ),
        // --- [p5a-swarm-multicorp] ---
        void_swarm: crate::v2::void_swarm::project_void_swarm_crisis(world, seat),
        // --- [wild-deep-space-factions] ---
        wild_factions: crate::v2::wild_factions::project_wild_factions_summary(world, viewer_polity_id),
        // --- [lord-social-science] ---
        society: crate::v2::society::project_society_view(world, seat),
        // --- [multideck-ship-v2] ---
        deck_geometries: BTreeMap::from([
            (
                "small".to_string(),
                crate::v2::ship::build_deck_geometry_with_data(
                    world.data(),
                    crate::v2::ship_blocks::BlockChassisTier::Small,
                ),
            ),
            (
                "medium".to_string(),
                crate::v2::ship::build_deck_geometry_with_data(
                    world.data(),
                    crate::v2::ship_blocks::BlockChassisTier::Medium,
                ),
            ),
            (
                "capital".to_string(),
                crate::v2::ship::build_deck_geometry_with_data(
                    world.data(),
                    crate::v2::ship_blocks::BlockChassisTier::Capital,
                ),
            ),
            (
                "titan".to_string(),
                crate::v2::ship::build_deck_geometry_with_data(
                    world.data(),
                    crate::v2::ship_blocks::BlockChassisTier::Titan,
                ),
            ),
        ]),
        lord_tutorial,
        ui_ext,
        timed_ops: crate::v2::timed_ops::project_timed_ops_for_seat(
            world,
            viewer_polity_id,
            if is_corp { Some(viewer_corp_id) } else { None },
        ),
        recent_logs,
        view_hash: String::new(),
    };

    view.hud_pulse = hud::pulse(&view, world);
    let canonical = serde_json::to_string(&view).unwrap_or_default();
    view.view_hash = format!("{:016x}", fnv1a64(canonical.as_bytes()));
    view
}

/// Concurrently project both players' `SeatView`s across CPU cores via `rayon::join`.
///
/// 100% bit-exact equivalent to calling `project_seat_view` sequentially for both seats.
pub fn project_both_seats(
    world: &WorldV2,
    lord_seat: &Seat,
    corp_seat: &Seat,
) -> (SeatView, SeatView) {
    rayon::join(
        || project_seat_view(world, lord_seat),
        || project_seat_view(world, corp_seat),
    )
}

/// Compare two `SeatView` snapshots and return the ordered list of changed top-level section names.
pub fn diff_seat_views(prev: &SeatView, next: &SeatView) -> Vec<String> {
    let mut dirty = Vec::new();
    if prev.day != next.day
        || prev.month != next.month
        || prev.date != next.date
        || prev.game_over_reason != next.game_over_reason
    {
        dirty.push("clock".to_string());
    }
    if prev.galaxy != next.galaxy {
        dirty.push("galaxy".to_string());
    }
    if prev.polities != next.polities {
        dirty.push("polities".to_string());
    }
    if prev.governance != next.governance {
        dirty.push("governance".to_string());
    }
    if prev.fiscal != next.fiscal {
        dirty.push("fiscal".to_string());
    }
    if prev.markets != next.markets {
        dirty.push("markets".to_string());
    }
    if prev.corp != next.corp {
        dirty.push("corp".to_string());
    }
    if prev.contracts != next.contracts {
        dirty.push("contracts".to_string());
    }
    if prev.military != next.military {
        dirty.push("military".to_string());
    }
    if prev.charter != next.charter {
        dirty.push("charter".to_string());
    }
    if prev.survey_agency != next.survey_agency {
        dirty.push("survey_agency".to_string());
    }
    // --- [phase2-patent-ecosystem] ---
    if prev.patent_ecosystem != next.patent_ecosystem {
        dirty.push("patent_ecosystem".to_string());
    }
    // --- [p3-blindbox-century] ---
    if prev.blind_box != next.blind_box {
        dirty.push("blind_box".to_string());
    }
    // --- [p4b-regional-yards] ---
    if prev.regional_shipyards != next.regional_shipyards {
        dirty.push("regional_shipyards".to_string());
    }
    // --- [p4c-rebellion-parliament] ---
    if prev.regime_and_parliament != next.regime_and_parliament {
        dirty.push("regime_and_parliament".to_string());
    }
    // --- [p5a-swarm-multicorp] ---
    if prev.void_swarm != next.void_swarm {
        dirty.push("void_swarm".to_string());
    }
    // --- [wild-deep-space-factions] ---
    if prev.wild_factions != next.wild_factions {
        dirty.push("wild_factions".to_string());
    }
    // --- [lord-social-science] ---
    if prev.society != next.society {
        dirty.push("society".to_string());
    }
    if prev.deck_geometries != next.deck_geometries {
        dirty.push("deck_geometries".to_string());
    }
    if prev.lord_tutorial != next.lord_tutorial {
        dirty.push("lord_tutorial".to_string());
    }
    if prev.hud_pulse != next.hud_pulse {
        dirty.push("hud_pulse".into());
    }
    if prev.history_series != next.history_series {
        dirty.push("history_series".into());
    }
    if prev.ui_ext != next.ui_ext {
        dirty.push("ui_ext".to_string());
    }
    if prev.timed_ops != next.timed_ops {
        dirty.push("timed_ops".to_string());
    }
    if prev.recent_logs != next.recent_logs {
        dirty.push("logs".to_string());
    }
    dirty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ledger::{AssetRegistry, Ledger};
    use crate::v2::military::compute_frozen_blueprint_specs;
    use crate::v2::types::{
        BlueprintV2, ContractBook, CorpState, DualMarketState, ExternalTxKind, GalaxyState,
        GovCandidate, GovernanceBook, Governor, IdAllocator, ImperialCharter, MapGenReport,
        NobleHouse, PlanetGovRecord, PolityState, ShipyardJobV2, SimClock, V2RulesConfig,
        Vic3FiscalPolicy, DAYS_PER_MONTH_V2, V2_SCHEMA_VERSION,
    };

    fn sample_world() -> WorldV2 {
        let mut ledger = Ledger::new();
        ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("emp_0".into()),
                Milli::from_int(5_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        ledger
            .transfer(
                AccountId::External,
                AccountId::Corp("corp_0".into()),
                Milli::from_int(3_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        ledger
            .transfer(
                AccountId::External,
                AccountId::GovernorEstate("gov_1".into()),
                Milli::from_int(420),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();

        let mut polities = BTreeMap::new();
        polities.insert(
            "emp_0".into(),
            PolityState {
                id: "emp_0".into(),
                name: "天枢帝国".into(),
                color: "#d4a84f".into(),
                is_player_lord: true,
                controller: ControllerKind::Human { session_id: None },
                capital_system_id: "sys_0".into(),
                capital_planet_id: "pl_0".into(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(8_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::from_int(900),
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::from_int(120),
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::from_int(450),
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        let specs = compute_frozen_blueprint_specs(HullClass::Corvette, 1, 1, 1, 1, "proc_standard");
        let mut blueprints = BTreeMap::new();
        blueprints.insert(
            "bp_1".into(),
            BlueprintV2 {
                id: "bp_1".into(),
                owner_corp: "corp_0".into(),
                name: "天隼护卫舰".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 1,
                process_id: "proc_standard".into(),
                slots: Vec::new(),
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: 1_850,
                patent_id: None,
                specs,
                built_count: 1,
                created_day: 0,
                // --- [lego-ship-architect] ---
                block_layout: None,
                block_eval: None,
            },
        );

        let mut corps = BTreeMap::new();
        corps.insert(
            "corp_0".into(),
            CorpState {
                id: "corp_0".into(),
                name: "星铸重工".into(),
                host_polity_id: "emp_0".into(),
                hq_system_id: "sys_0".into(),
                controller: ControllerKind::Human { session_id: None },
                shipyard_bays: 2,
                labor_per_day_per_bay: 40,
                rd_team_capacity: 2,
                rd_projects: Vec::new(),
                unlocked_tags: BTreeSet::new(),
                blueprints,
                factory_jobs: Vec::new(),
                shipyard_jobs: vec![ShipyardJobV2 {
                    materials_prepaid: Default::default(),
                    spot_replacement: false,
                    materials_ordered: Default::default(),
                    materials_due: Default::default(),
                    procurement_channel: crate::v2::types::JitProcurementChannel::AutoCheapest,
                    staging_deadline_day: 0,
                    locked_unused_stock: Default::default(),
                    failed_suppliers: Default::default(),
                    id: "job_1".into(),
                    blueprint_id: "bp_1".into(),
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: "export".into(),
                    yard_scale: Some(YardScale::Small),
                    hull_custom_name: None,
                    keel_laid_day: 0,
                    frozen_origin: None,
                    is_prototype_trial: false,
                    l2_parts_prestocked: 0,
                    total_labor: 240,
                    completed_labor: 60,
                    stage_index: 1,
                    bom_cost_paid: Milli::from_int(195),
                    system_id: "sys_0".into(),
                    frozen_blueprint: None,
                    settlement_mode: Default::default(),
                    milestone_schedule: None,
                    spec_revision: 0,
                    law_epoch: 0,
                }],
                monthly_revenue_acc: Milli::ZERO,
                monthly_state_rev_acc: Milli::ZERO,
                monthly_cogs_acc: Milli::ZERO,
                monthly_rd_acc: Milli::ZERO,
                rd_carryforward: Milli::ZERO,
                infra_build_queue: Vec::new(),
                capex_depreciation: Vec::new(),
                dividend_payable: Milli::ZERO,
                wages_payable: Milli::ZERO,
                distress_months: 0,
                receivership_active: false,
                matching_suspended_until_month: 0,
                filings: Vec::new(),
                total_deliveries: 1,
                cumulative_profit: Milli::from_int(300),
                science: Default::default(),
                workshops: crate::v2::corp_industry::init_corp_workshops(),
                workshop_tasks: Vec::new(),
                assembly_yards: crate::v2::corp_industry::init_assembly_yards(),
                unlocked_tooling: BTreeSet::new(),
                overtime_shift: false,
                doctrine: Default::default(),
                branches: Vec::new(),
                convoys: Vec::new(),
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
        governance.governors.insert(
            "gov_1".into(),
            Governor {
                id: "gov_1".into(),
                polity_id: "emp_0".into(),
                name: "张总督".into(),
                planet_id: "pl_1".into(),
                appointed_month: 0,
                term_end_month: 27,
                death_month: 41,
                greed_bp: 2_100,
                ability_bp: 7_500,
                loyalty_bp: 9_100,
                proven_illicit: Milli::ZERO,
                cumulative_skim: Milli::from_int(320),
                last_month_skim: Milli::from_int(45),
                audited_reveal_month: Some(5),
            },
        );
        governance.candidates.push(GovCandidate {
            id: "cand_1".into(),
            name: "李幕僚".into(),
            ability_bp: 8_200,
            greed_bp: 1_900,
            trait_hint: "精明务实".into(),
            expected_salary: Milli::from_int(30),
        });
        governance.houses.insert(
            "house_1".into(),
            NobleHouse {
                id: "house_1".into(),
                polity_id: "emp_0".into(),
                name: "玄武伯爵府".into(),
                crest_color: "#7c3aed".into(),
                planet_id: "pl_2".into(),
                head_name: "玄武一世".into(),
                generation: 1,
                handovers_completed: 0,
                next_handover_month: 30,
                loyalty_bp: 7_850,
                stance: HouseStance::Loyal,
                defiant_months: 0,
                appease_count: 0,
                honors_bp: 0,
                tax_arrears: Milli::ZERO,
                last_monthly_retention: Milli::from_int(80),
                fleet_id: None,
            },
        );
        governance.planets.insert(
            "pl_1".into(),
            PlanetGovRecord {
                planet_id: "pl_1".into(),
                governance: PlanetGovernance::AppointedGov {
                    gov_id: "gov_1".into(),
                    salary: Milli::from_int(25),
                    local_retention_bp: 3_500,
                },
                cached_hops: 2,
                effective_hops: 2,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::from_int(200),
                last_tax_remitted: Milli::from_int(140),
                last_admin_cost: Milli::from_int(25),
            },
        );

        WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: "room_1".into(),
            map_seed: "public_seed".into(),
            rng_secret: "TOP_SECRET_A".into(),
            ids: IdAllocator::new(),
            clock: SimClock {
                day: 5 * DAYS_PER_MONTH_V2, // month 5 (same month as audit -> still hidden!)
                start_year: 2200,
            },
            player_polity_id: "emp_0".into(),
            player_corp_id: "corp_0".into(),
            galaxy: GalaxyState {
                systems: BTreeMap::new(),
                planets: BTreeMap::new(),
                deposits: BTreeMap::new(),
                report: MapGenReport {
                    gen_version: 1,
                    map_seed: "public_seed".into(),
                    map_hash: "deadbeef".into(),
                    system_count: 0,
                    empire_count: 1,
                    attempts: 1,
                    used_fallback: false,
                    intersections: 0,
                    connected: true,
                    gini_bp: 0,
                    max_per_res_spread_bp: 0,
                    chokepoint_count: 0,
                    min_capital_hops: 0,
                    spiral_arms: 4,
                    spiral_base_angle_milli: 0,
                    spiral_twist_milli: 2000,
                },
            },
            ledger,
            assets: AssetRegistry::default(),
            polities,
            corps,
            charter: ImperialCharter {
                audit_right: false,
                ..Default::default()
            },
            governance,
            contracts: ContractBook::default(),
            markets: DualMarketState::default(),
            battles: Vec::new(),
            battle_reports: Vec::new(),
            logs: Vec::new(),
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq: 0,
            internal_sim_seq: 0,
            cosmos_genesis_id: "test_proj".into(),
            cosmic_truth: None,
            law_epoch: 1,
            bundle_hash: String::new(),
            script_epoch: 1,
            last_monthly_event_id: None,
            pending_monthly_narrative_briefs: Vec::new(),
            game_over_reason: None,
            daily_lua_calls: 0,
            total_months_settled: 5,
            lord_tutorial: Default::default(),
            survey_agencies: Default::default(),
            society: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        }
    }

    #[test]
    fn non_interference_hides_rng_secret_and_governor_secrets() {
        let mut w1 = sample_world();
        let mut w2 = sample_world();
        // Mutate every hidden field in w2!
        w2.rng_secret = "COMPLETELY_DIFFERENT_SECRET_999".into();
        let gov2 = w2.governance.governors.get_mut("gov_1").unwrap();
        gov2.greed_bp = 650;
        gov2.death_month = 99;
        gov2.last_month_skim = Milli::from_int(999);
        gov2.cumulative_skim = Milli::from_int(9999);
        w2.governance.candidates[0].greed_bp = 777;
        w2.governance.houses.get_mut("house_1").unwrap().next_handover_month = 99;

        let lord_seat = Seat::Lord {
            polity_id: "emp_0".into(),
        };
        let corp_seat = Seat::Corp {
            corp_id: "corp_0".into(),
        };

        let (l1, c1) = project_both_seats(&w1, &lord_seat, &corp_seat);
        let (l2, c2) = project_both_seats(&w2, &lord_seat, &corp_seat);
        assert_eq!(l1, l2);
        assert_eq!(c1, c2);
        assert_eq!(l1.view_hash, l2.view_hash);
        assert_eq!(c1.view_hash, c2.view_hash);

        // Verify stringified JSON never contains rng_secret!
        let l_json = serde_json::to_string(&l1).unwrap();
        assert!(!l_json.contains("TOP_SECRET_A"));

        // Verify Corp does not see Lord's fiscal treasury or exact noble loyalty!
        assert!(c1.fiscal.treasury.is_none());
        assert!(c1.governance.houses[0].loyalty_bp.is_none());
        assert_eq!(c1.governance.houses[0].stance_label, "loyal");

        // Verify Lord does not see Corp's BOM cost when `audit_right == false`!
        assert!(l1.corp.blueprints[0].estimated_cost.is_none());
        assert!(l1.corp.shipyard_jobs[0].bom_cost_paid.is_none());

        // Enable `audit_right == true` and advance 1 month past audit -> Lord sees BOM + delayed governor skim!
        w1.charter.audit_right = true;
        w1.clock.day = 6 * DAYS_PER_MONTH_V2;
        let l_after = project_seat_view(&w1, &lord_seat);
        let c_after = project_seat_view(&w1, &corp_seat);
        assert!(l_after.corp.blueprints[0].estimated_cost.is_some());
        assert_eq!(
            l_after.corp.shipyard_jobs[0].bom_cost_paid,
            Some(Milli::from_int(195))
        );
        assert_eq!(
            l_after.governance.governors[0].audited_last_month_skim,
            Some(Milli::from_int(45))
        );
        assert_eq!(
            l_after.governance.governors[0].audited_estate_balance,
            Some(Milli::from_int(420))
        );
        // Corp STILL never sees Lord's governor audit secrets!
        assert!(c_after.governance.governors[0].audited_last_month_skim.is_none());
        assert!(c_after.governance.governors[0].audited_estate_balance.is_none());
    }

    #[test]
    fn diff_seat_views_reports_exact_dirty_sections() {
        let mut w = sample_world();
        let lord_seat = Seat::Lord {
            polity_id: "emp_0".into(),
        };
        let v1 = project_seat_view(&w, &lord_seat);
        let v2 = project_seat_view(&w, &lord_seat);
        assert!(diff_seat_views(&v1, &v2).is_empty());

        w.charter.arms_export = true;
        w.logs.push("新宪章生效".into());
        let v3 = project_seat_view(&w, &lord_seat);
        assert_eq!(diff_seat_views(&v1, &v3), vec!["charter", "logs"]);

        let mut v4 = v3.clone();
        v4.patent_ecosystem.active_count += 1;
        v4.blind_box.total_encounters_triggered += 1;
        let d4 = diff_seat_views(&v3, &v4);
        assert!(d4.contains(&"patent_ecosystem".to_string()), "dirty={d4:?}");
        assert!(d4.contains(&"blind_box".to_string()), "dirty={d4:?}");
    }

    #[test]
    fn one_star_start_fog_of_war_survey_and_lord_tutorial_flow() {
        use crate::v2::engine::{apply_command, enable_lord_tutorial, new_world_v2};
        use crate::v2::types::{CommandEnvelope, GalaxySpec, SeatCommand, V2RulesConfig};

        let spec = GalaxySpec {
            map_seed: "fog_tutorial_seed_99".into(),
            system_count: 30,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_fog_tut".into(),
            &spec,
            "大汉星际帝国".into(),
            "天工轨道巨企".into(),
            false,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        enable_lord_tutorial(&mut w);

        let lord_seat = Seat::Lord {
            polity_id: w.player_polity_id.clone(),
        };
        let v0 = project_seat_view(&w, &lord_seat);

        // 1. Every empire starts with strictly 1 owned capital star system!
        let my_pol = v0.polities.iter().find(|p| p.id == w.player_polity_id).unwrap();
        assert_eq!(my_pol.owned_system_count, 1);
        assert_eq!(v0.galaxy.surveyed_count, 1);

        // 2. Fog of War hides unexplored stars' names, planets, resources, and uncontacted rival borders!
        assert_eq!(v0.galaxy.territories.len(), 1);
        assert_eq!(v0.galaxy.territories[0].polity_id, w.player_polity_id);
        let unexplored: Vec<_> = v0
            .galaxy
            .systems
            .iter()
            .filter(|s| s.visibility == "unexplored")
            .collect();
        assert!(!unexplored.is_empty());
        for u in &unexplored {
            assert_eq!(u.name, "未知深空");
            assert!(u.planets.is_empty());
            assert!(u.resource_summary.is_empty());
            assert!(u.owner_polity.is_none());
            assert!(u.cell_poly.is_empty());
        }

        // Capital star is visible and exposes its aggregated resources directly!
        let cap_view = v0
            .galaxy
            .systems
            .iter()
            .find(|s| s.id == my_pol.capital_system_id)
            .unwrap();
        assert_eq!(cap_view.visibility, "visible");
        assert!(!cap_view.resource_summary.is_empty());

        // 3. Frontier sensor star is surveyable -> SurveySystem lifts fog & marks Tutorial Step 0 done!
        let sensor_star = v0
            .galaxy
            .systems
            .iter()
            .find(|s| s.visibility == "sensor" && s.can_survey)
            .expect("capital must have adjacent sensor frontier star")
            .id
            .clone();
        assert!(v0.lord_tutorial.active);
        assert!(!v0.lord_tutorial.steps[0].done);

        let r_surv = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_fog_tut".into(),
                server_seq: 1,
                seat: lord_seat.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SurveySystem {
                    system_id: sensor_star.clone(),
                    budget_tier: Some("royal_rush".into()),
                    extra_funding: None,
                },
            },
        );
        assert!(r_surv.ok, "{}", r_surv.message);
        let v_ord = project_seat_view(&w, &lord_seat);
        let ordered_sys = v_ord
            .galaxy
            .systems
            .iter()
            .find(|s| s.id == sensor_star)
            .unwrap();
        assert!(
            ordered_sys.survey_order.is_some(),
            "ordered system must expose active survey_order immediately"
        );
        assert!(!ordered_sys.can_survey);

        // Step days until the royal_rush survey expedition completes (~6-7 days).
        let weights = crate::v2::ai::V2AiWeights::default();
        for _ in 0..14 {
            crate::v2::engine::step_day_v2(&mut w, &weights).unwrap();
            if w.galaxy.systems[&sensor_star]
                .surveyed_by
                .contains(&w.player_polity_id)
            {
                break;
            }
        }
        let v1 = project_seat_view(&w, &lord_seat);
        let revealed = v1.galaxy.systems.iter().find(|s| s.id == sensor_star).unwrap();
        assert_eq!(revealed.visibility, "visible");
        assert!(!revealed.can_survey);
        assert!(v1.lord_tutorial.steps[0].done);
        assert_eq!(v1.lord_tutorial.current_step, 1);

        // 4. Tutorial graduation grant (+500) is strictly SFC-conserving and idempotent!
        let before_bal = w.ledger.balance(&AccountId::Polity(w.player_polity_id.clone()));
        let r_claim1 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_fog_tut".into(),
                server_seq: 2,
                seat: lord_seat.clone(),
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::UpdateLordTutorial {
                    active: None,
                    skipped: None,
                    mark_court_visited: true,
                    claim_reward: true,
                },
            },
        );
        assert!(r_claim1.ok, "{}", r_claim1.message);
        let after_bal1 = w.ledger.balance(&AccountId::Polity(w.player_polity_id.clone()));
        assert_eq!(after_bal1 - before_bal, Milli::from_int(500));
        w.ledger.verify_invariants().unwrap();

        // Calling claim_reward a second time must NOT double-grant!
        let r_claim2 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: "room_fog_tut".into(),
                server_seq: 3,
                seat: lord_seat.clone(),
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::UpdateLordTutorial {
                    active: None,
                    skipped: None,
                    mark_court_visited: false,
                    claim_reward: true,
                },
            },
        );
        assert!(r_claim2.ok);
        let after_bal2 = w.ledger.balance(&AccountId::Polity(w.player_polity_id.clone()));
        assert_eq!(after_bal2, after_bal1);
    }
}
