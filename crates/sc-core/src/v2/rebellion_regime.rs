//! Phase 4C (`p4c-rebellion-parliament`):
//! Grievance & Low-Support Peace Petitions (`PeacePetition`), Closed-Loop Underground Alliances
//! (`UndergroundPact`), Secession vs Usurpation Rebellion, and Confirmed Rule `1A` Seamless
//! Player-Seat Transition into `ParliamentaryRepublic` (`议会共和制`).
//!
//! Hard Engineering & Economic Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i128` / `bp`), ZERO floating-point.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO randomized hash maps/sets), zero random UUIDs.
//! - 100% Stock-Flow Consistent (`world.ledger.verify_invariants()` holds across every command,
//!   secession split, civil-war reunification, parliamentary whip grant, and fief abolition;
//!   zero post-genesis `External` money creation; strict I4 `close_account` on dissolved accounts).
//! - 100% conserved natural persons (`PlanetPopPool` & `ShipOriginCohort` invariant across polity
//!   secession, civil war, and regime transitions).

use std::collections::{BTreeMap, BTreeSet};

use crate::v2::policy_host::{eval_data_lua_policy, eval_world_lua_policy};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn regime_rules(world: &WorldV2) -> &Value {
    world
        .data()
        .merged_json_root
        .pointer("/world/voyagers_blindbox_rebellion/rebellion_parliament")
        .expect("rebellion rules")
}

fn pact_policy(world: &WorldV2, ctx: Value) -> Result<Value, CoreError> {
    eval_world_lua_policy(
        world,
        "world/parliament_rebellion.lua",
        "evaluate_closed_loop_and_pact",
        &ctx,
    )
}

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ledger::Posting;
use crate::v2::ship_cohorts::{
    embark_persons_to_ship, reconcile_or_migrate_ship_cohorts, verify_all_ship_cohorts_conserved,
    ShipCohortRole,
};
use crate::v2::types::{
    fnv1a64, AccountId, ColonizationStage, ControllerKind, DetRng, DiplomaticState, FirmSector,
    FleetDoctrine, FleetV2, Governor, HouseId, HouseStance, HullClass, ImperialProjectKind,
    ItemKey, LocationId, MarketBook, OwnerId, PlanetBuildingKind, PlanetDistrictKind,
    PlanetGovernance, PlanetId, PlanetaryResourceRouting, PolityId, PolityState, PollTaxTier,
    RfqStatus, Seat, SeatCommand, ShipInstance, Vic3FiscalPolicy, WarGoal, WarRecord, WorldV2,
};
use crate::v2::vic3_economy::poll_tax_rate_bp;

/// Default Imperial Chartered Shipyard procurement preference under `FeudalEmpire` (`1,800 bp` = `+18.0%`).
pub const FEUDAL_IMPERIAL_YARD_PREFERENCE_BP: u16 = 1_800;
/// Open-competition procurement preference cap under `ParliamentaryRepublic` (`250 bp` = `+2.5%`).
pub const REPUBLIC_IMPERIAL_YARD_PREFERENCE_BP: u16 = 250;
/// Minimum `grievance_bp` (`0..=10_000`) for a Noble House or Governor Province to join an `UndergroundPact`.
pub const PACT_JOIN_GRIEVANCE_THRESHOLD_BP: u16 = 5_400;
/// Post-secession cooldown (`48` months = 4 years) preventing repeated cascading fragmentation of one polity.
pub const POST_SECESSION_COOLDOWN_MONTHS: u32 = 48;
/// Low national war support threshold (`< 3,800 bp`) triggering a joint `PeacePetition`.
pub const PEACE_PETITION_LOW_SUPPORT_BP: i64 = 3_800;
/// High planetary war fatigue threshold (`>= 5,500 bp`) triggering a joint `PeacePetition`.
pub const PEACE_PETITION_HIGH_FATIGUE_BP: i64 = 5_500;

// ============================= 1. Polity Regime & Parliament Model =============================

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RegimeKind {
    #[default]
    FeudalEmpire,
    ParliamentaryRepublic,
}

impl RegimeKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            RegimeKind::FeudalEmpire => "封建帝制",
            RegimeKind::ParliamentaryRepublic => "议会共和制",
        }
    }

    pub fn ruler_title_zh(self) -> &'static str {
        match self {
            RegimeKind::FeudalEmpire => "帝国君主",
            RegimeKind::ParliamentaryRepublic => "议会内阁首辅",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndustrialBloc {
    pub bloc_id: String,
    pub name_zh: String,
    pub seats: u16,
    /// Baseline policy lean (`-10_000..=10_000 bp`).
    pub lean_bp: i32,
    pub focus_tag: String,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParliamentBillStatus {
    #[default]
    OpenForVote,
    Passed,
    Rejected,
    Expired,
}

impl ParliamentBillStatus {
    pub fn label_zh(self) -> &'static str {
        match self {
            ParliamentBillStatus::OpenForVote => "院内审议表决中",
            ParliamentBillStatus::Passed => "已获议会多数通过",
            ParliamentBillStatus::Rejected => "已遭议会否决",
            ParliamentBillStatus::Expired => "届满自动失效",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParliamentBill {
    pub bill_id: String,
    /// `"declare_war"` | `"tax_reform"` | `"emergency_defense_budget"` | `"shipyard_regulation"`
    pub bill_kind: String,
    pub title_zh: String,
    pub summary_zh: String,
    pub target_id: Option<String>,
    pub param_bp: Option<u16>,
    pub created_day: u64,
    pub expires_day: u64,
    pub status: ParliamentBillStatus,
    pub total_seats: u16,
    pub majority_seats: u16,
    pub yea_seats: u16,
    pub nay_seats: u16,
    pub undecided_seats: u16,
    pub planet_votes: BTreeMap<PlanetId, String>,
    pub bloc_votes: BTreeMap<String, String>,
    pub grants_disbursed: Milli,
    pub whip_rounds: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedParliamentMandate {
    pub bill_id: String,
    pub bill_kind: String,
    pub target_id: Option<String>,
    pub param_bp: Option<u16>,
    pub granted_day: u64,
    pub expires_day: u64,
    pub consumed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParliamentState {
    pub prime_minister_title: String,
    pub seats_by_planet: BTreeMap<PlanetId, u16>,
    pub industrial_blocs: Vec<IndustrialBloc>,
    pub active_bills: Vec<ParliamentBill>,
    pub approved_mandates: Vec<ApprovedParliamentMandate>,
    pub open_procurement_mandate: bool,
    pub imperial_yard_preference_cap_bp: u16,
}

impl Default for ParliamentState {
    fn default() -> Self {
        Self::with_data(&sc_v2_data::types::CompiledV2Data::official_base())
    }
}

impl ParliamentState {
    fn with_data(data: &sc_v2_data::types::CompiledV2Data) -> Self {
        let feudal_pref = data
            .world_systems
            .rebellion_parliament
            .feudal_imperial_yard_preference_bp;
        Self {
            prime_minister_title: "议会内阁首辅".to_string(),
            seats_by_planet: BTreeMap::new(),
            industrial_blocs: Vec::new(),
            active_bills: Vec::new(),
            approved_mandates: Vec::new(),
            open_procurement_mandate: false,
            imperial_yard_preference_cap_bp: feudal_pref,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PolityRegimeState {
    pub regime: RegimeKind,
    pub dynasty_name: String,
    pub legitimacy_crisis: bool,
    pub transition_count: u16,
    pub last_transition_summary_zh: String,
    pub parliament: ParliamentState,
    #[serde(default)]
    pub last_secession_month: Option<u32>,
    /// Historical magnate turmoil stage: `"stable"` | `"puppet_regency"` | `"regent_terror"` | `"consolidated"`.
    #[serde(default)]
    pub turmoil_stage: String,
    #[serde(default)]
    pub puppet_monarch_active: bool,
    #[serde(default)]
    pub regent_house_id: Option<HouseId>,
    #[serde(default)]
    pub regent_house_name: Option<String>,
    #[serde(default)]
    pub regent_ally_houses: BTreeSet<HouseId>,
    #[serde(default)]
    pub turmoil_coup_count: u16,
    #[serde(default)]
    pub purged_houses_count: u16,
    #[serde(default)]
    pub strongman_consolidations: u16,
    #[serde(default)]
    pub last_coup_month: Option<u32>,
}

impl Default for PolityRegimeState {
    fn default() -> Self {
        Self::with_data(&sc_v2_data::types::CompiledV2Data::official_base())
    }
}

impl PolityRegimeState {
    fn with_data(data: &sc_v2_data::types::CompiledV2Data) -> Self {
        Self {
            regime: RegimeKind::FeudalEmpire,
            dynasty_name: "正统皇室".to_string(),
            legitimacy_crisis: false,
            transition_count: 0,
            last_transition_summary_zh: String::new(),
            parliament: ParliamentState::with_data(data),
            last_secession_month: None,
            turmoil_stage: "stable".to_string(),
            puppet_monarch_active: false,
            regent_house_id: None,
            regent_house_name: None,
            regent_ally_houses: BTreeSet::new(),
            turmoil_coup_count: 0,
            purged_houses_count: 0,
            strongman_consolidations: 0,
            last_coup_month: None,
        }
    }
}

// ============================= 2. PeacePetition & UndergroundPact =============================

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeacePetitionStatus {
    #[default]
    Pending,
    Accepted,
    Rejected,
    ExpiredIgnored,
}

impl PeacePetitionStatus {
    pub fn label_zh(self) -> &'static str {
        match self {
            PeacePetitionStatus::Pending => "待御批",
            PeacePetitionStatus::Accepted => "已准奏停战",
            PeacePetitionStatus::Rejected => "遭强行驳回",
            PeacePetitionStatus::ExpiredIgnored => "逾期搁置视同驳回",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeacePetition {
    pub petition_id: String,
    pub polity_id: PolityId,
    pub signatory_planets: BTreeSet<PlanetId>,
    pub signatory_houses: BTreeSet<HouseId>,
    pub war_target_polity: PolityId,
    pub support_bp_snapshot: i64,
    pub max_planet_fatigue_bp: i64,
    pub created_day: u64,
    pub expires_day: u64,
    pub status: PeacePetitionStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum PactLeaderKind {
    NobleLeader(HouseId),
    GovernorCoalition(PlanetId),
}

impl PactLeaderKind {
    pub fn label_zh(&self) -> &'static str {
        match self {
            PactLeaderKind::NobleLeader(_) => "世袭藩王盟主",
            PactLeaderKind::GovernorCoalition(_) => "流官总督联省议团",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PactWarGoal {
    Secession,
    Usurpation,
}

impl PactWarGoal {
    pub fn label_zh(self) -> &'static str {
        match self {
            PactWarGoal::Secession => "裂土独立",
            PactWarGoal::Usurpation => "逼宫夺权",
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClosedLoopStatus {
    pub has_raw_subsistence: bool,
    pub has_refined_industry: bool,
    pub has_shipbuilding_capacity: bool,
    pub has_armed_forces: bool,
    pub mining_units: u32,
    pub energy_units: u32,
    pub agri_units: u32,
    pub alloy_units: u32,
    pub precision_units: u32,
    pub active_shipyards: u32,
    pub trained_personnel: i64,
    pub combat_ships: u32,
    pub missing_pillars_zh: Vec<String>,
}

impl ClosedLoopStatus {
    pub fn is_complete(&self) -> bool {
        self.has_raw_subsistence
            && self.has_refined_industry
            && self.has_shipbuilding_capacity
            && self.has_armed_forces
    }

    pub fn completed_count(&self) -> u8 {
        u8::from(self.has_raw_subsistence)
            + u8::from(self.has_refined_industry)
            + u8::from(self.has_shipbuilding_capacity)
            + u8::from(self.has_armed_forces)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndergroundPactStage {
    #[default]
    Forming,
    ClosedLoopReady,
    Triggered,
    Dismantled,
}

impl UndergroundPactStage {
    pub fn label_zh(self) -> &'static str {
        match self {
            UndergroundPactStage::Forming => "秘密串联补链中",
            UndergroundPactStage::ClosedLoopReady => "四维生产闭环就绪",
            UndergroundPactStage::Triggered => "已公开举事",
            UndergroundPactStage::Dismantled => "已瓦解",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndergroundPact {
    pub pact_id: String,
    pub polity_id: PolityId,
    pub leader_kind: PactLeaderKind,
    pub member_planets: BTreeSet<PlanetId>,
    pub member_houses: BTreeSet<HouseId>,
    pub goal: PactWarGoal,
    pub secrecy_bp: u16,
    pub detected_by_lord: bool,
    pub stage: UndergroundPactStage,
    pub closed_loop_checklist: ClosedLoopStatus,
    pub formed_month: u32,
    pub outbreak_polity_id: Option<PolityId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCivilWarRecord {
    pub rebel_polity_id: PolityId,
    pub parent_polity_id: PolityId,
    pub pact_id: String,
    pub leader_kind: PactLeaderKind,
    pub leader_house_name: Option<String>,
    #[serde(default)]
    pub ally_houses: BTreeSet<HouseId>,
    pub started_day: u64,
}

/// Authoritative persistent book stored on `GovernanceBook::regime_book`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RebellionRegimeBook {
    pub polities: BTreeMap<PolityId, PolityRegimeState>,
    pub house_grievance_bp: BTreeMap<HouseId, u16>,
    pub house_grievance_drivers: BTreeMap<HouseId, Vec<String>>,
    pub planet_grievance_bp: BTreeMap<PlanetId, u16>,
    pub planet_grievance_drivers: BTreeMap<PlanetId, Vec<String>>,
    pub shutdown_governor_shipyards: BTreeSet<PlanetId>,
    pub peace_petitions: Vec<PeacePetition>,
    pub last_petition_month_by_war: BTreeMap<String, u32>,
    pub underground_pacts: BTreeMap<String, UndergroundPact>,
    pub active_civil_wars: BTreeMap<PolityId, ActiveCivilWarRecord>,
}

// ============================= 3. Privacy-Scoped SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGrievanceEntry {
    pub subject_kind: String,
    pub subject_id: String,
    pub subject_name: String,
    pub planet_id: String,
    pub planet_name: String,
    pub grievance_bp: u16,
    pub shipyard_shutdown: bool,
    pub drivers_zh: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPeacePetition {
    pub petition_id: String,
    pub war_target_polity: String,
    pub war_target_name: String,
    pub signatory_planets: Vec<String>,
    pub signatory_planet_names: Vec<String>,
    pub signatory_houses: Vec<String>,
    pub signatory_house_names: Vec<String>,
    pub support_bp_snapshot: i64,
    pub max_planet_fatigue_bp: i64,
    pub created_day: u64,
    pub expires_day: u64,
    pub status: PeacePetitionStatus,
    pub status_label_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewUndergroundPact {
    pub pact_id: String,
    pub leader_kind: String,
    pub leader_id: String,
    pub leader_label_zh: String,
    pub goal: PactWarGoal,
    pub goal_label_zh: String,
    pub stage: UndergroundPactStage,
    pub stage_label_zh: String,
    pub secrecy_bp: u16,
    pub detected_by_lord: bool,
    pub member_planets: Vec<String>,
    pub member_planet_names: Vec<String>,
    pub member_houses: Vec<String>,
    pub member_house_names: Vec<String>,
    pub closed_loop_checklist: ClosedLoopStatus,
    pub outbreak_polity_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewParliamentPlanetSeat {
    pub planet_id: String,
    pub planet_name: String,
    pub seats: u16,
    pub fatigue_bp: i64,
    pub grievance_bp: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewParliamentBill {
    pub bill_id: String,
    pub bill_kind: String,
    pub title_zh: String,
    pub summary_zh: String,
    pub target_id: Option<String>,
    pub param_bp: Option<u16>,
    pub status: ParliamentBillStatus,
    pub status_label_zh: String,
    pub total_seats: u16,
    pub majority_seats: u16,
    pub yea_seats: u16,
    pub nay_seats: u16,
    pub undecided_seats: u16,
    pub grants_disbursed: Milli,
    pub whip_rounds: u16,
    pub expires_day: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewRegimeAndParliament {
    pub polity_id: String,
    pub polity_name: String,
    pub regime: RegimeKind,
    pub regime_label_zh: String,
    pub ruler_title_zh: String,
    pub dynasty_name: String,
    pub legitimacy_crisis: bool,
    pub transition_count: u16,
    pub last_transition_summary_zh: String,
    pub turmoil_stage: String,
    pub puppet_monarch_active: bool,
    pub regent_house_name: Option<String>,
    pub turmoil_coup_count: u16,
    pub purged_houses_count: u16,
    pub strongman_consolidations: u16,
    pub open_procurement_mandate: bool,
    pub imperial_yard_preference_cap_bp: u16,
    pub total_parliament_seats: u16,
    pub majority_parliament_seats: u16,
    pub planet_seats: Vec<ViewParliamentPlanetSeat>,
    pub industrial_blocs: Vec<IndustrialBloc>,
    pub active_bills: Vec<ViewParliamentBill>,
    pub active_mandate_tags: Vec<String>,
    /// Strictly Lord-only (empty for `Seat::Corp`!).
    pub grievances: Vec<ViewGrievanceEntry>,
    /// Strictly Lord-only (empty for `Seat::Corp`!).
    pub peace_petitions: Vec<ViewPeacePetition>,
    /// Strictly Lord-only AND strictly filtered to `detected_by_lord || stage == Triggered`!
    pub visible_underground_pacts: Vec<ViewUndergroundPact>,
}

// ============================= 4. Public Helpers & Queries =============================

pub fn polity_regime(world: &WorldV2, polity_id: &str) -> RegimeKind {
    world
        .governance
        .regime_book
        .polities
        .get(polity_id)
        .map(|s| s.regime)
        .unwrap_or(RegimeKind::FeudalEmpire)
}

/// Authoritative Imperial Chartered Shipyard RFQ scoring/price preference in basis points (`bp`).
/// - `FeudalEmpire`: `1_800 bp` (`+18.0%` crown favoritism).
/// - `ParliamentaryRepublic`: `250 bp` (`+2.5%` open-procurement competitive cap, unless temporarily
///   adjusted by an enacted `"shipyard_regulation"` parliamentary bill).
pub fn polity_imperial_yard_preference_bp(world: &WorldV2, polity_id: &str) -> u16 {
    let feudal_pref = world
        .data()
        .world_systems
        .rebellion_parliament
        .feudal_imperial_yard_preference_bp;
    if let Some(st) = world.governance.regime_book.polities.get(polity_id) {
        match st.regime {
            RegimeKind::FeudalEmpire => feudal_pref,
            RegimeKind::ParliamentaryRepublic => st.parliament.imperial_yard_preference_cap_bp,
        }
    } else {
        feudal_pref
    }
}

/// Returns `true` when `polity_id` operates a parliamentary/representative assembly
/// (either a legacy `ParliamentaryRepublic` or a composable `CouncilCharter` with chambers).
pub fn polity_has_assembly(world: &WorldV2, polity_id: &str) -> bool {
    polity_regime(world, polity_id) == RegimeKind::ParliamentaryRepublic
        || world
            .society
            .polities
            .get(polity_id)
            .is_some_and(|ps| !ps.charter.chambers.is_empty())
}

/// Returns `true` when tax/budget hikes require an approved Assembly mandate.
pub fn polity_tax_requires_assembly(world: &WorldV2, polity_id: &str) -> bool {
    polity_regime(world, polity_id) == RegimeKind::ParliamentaryRepublic
        || world.society.polities.get(polity_id).is_some_and(|ps| {
            !ps.charter.chambers.is_empty()
                && ps
                    .charter
                    .domain_requires_assembly_approval(crate::v2::society::state::domain_bits::TAX_BUDGET)
        })
}

/// Returns `true` when declaring war requires an approved Assembly mandate.
pub fn polity_war_requires_assembly(world: &WorldV2, polity_id: &str) -> bool {
    polity_regime(world, polity_id) == RegimeKind::ParliamentaryRepublic
        || world.society.polities.get(polity_id).is_some_and(|ps| {
            !ps.charter.chambers.is_empty()
                && ps
                    .charter
                    .domain_requires_assembly_approval(crate::v2::society::state::domain_bits::WAR_PEACE)
        })
}

/// Configured rebellion launch grievance threshold (`bp`) loaded from `world_systems.rebellion_parliament`.
pub fn polity_rebellion_launch_grievance_bp(world: &WorldV2) -> i64 {
    world
        .data()
        .world_systems
        .rebellion_parliament
        .rebellion_launch_grievance_bp
}

/// Evaluate `world/parliament_rebellion.lua::evaluate_polity_politics` on the resident `PolicyHost` VM
/// using authoritative polity war-support, fatigue, and underground-pact metrics.
pub fn evaluate_polity_politics_with_host(
    world: &WorldV2,
    polity_id: &str,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Option<serde_json::Value> {
    host.eval_json_policy(
        "world/parliament_rebellion.lua",
        "evaluate_polity_politics",
        &politics_snapshot(world, polity_id)?,
    )
    .ok()?
}

fn politics_snapshot(world: &WorldV2, polity_id: &str) -> Option<Value> {
    if !world.polities.contains_key(polity_id) {
        return None;
    }
    let rcfg = &world.data().world_systems.rebellion_parliament;
    let is_republic = polity_regime(world, polity_id) == RegimeKind::ParliamentaryRepublic;
    let at_war = active_external_war_target(world, polity_id).is_some();
    let war_support_bp = super::policy::support_bp(world, polity_id);

    let max_planet_fatigue_bp = world
        .ledger
        .mobilization
        .get(polity_id)
        .map(|b| {
            b.policy
                .planets
                .iter()
                .filter(|(pl_id, _)| {
                    world
                        .galaxy
                        .planets
                        .get(*pl_id)
                        .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id))
                })
                .map(|(_, pr)| pr.fatigue_bp)
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);

    let active_pact = world
        .governance
        .regime_book
        .underground_pacts
        .values()
        .find(|p| {
            p.polity_id == polity_id
                && matches!(
                    p.stage,
                    UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
                )
        });

    let (
        pact_member_count,
        pact_avg_grievance_bp,
        pact_has_closed_supply_loop,
        governor_member_count,
        noble_member_count,
    ) = if let Some(pact) = active_pact {
        let mut g_sum: i64 = 0;
        let mut g_cnt: i64 = 0;
        let mut gov_cnt: i64 = 0;
        let mut nob_cnt: i64 = 0;
        for pl_id in &pact.member_planets {
            match world.governance.planets.get(pl_id).map(|r| &r.governance) {
                Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
                    nob_cnt += 1;
                    g_sum += i64::from(
                        world
                            .governance
                            .regime_book
                            .house_grievance_bp
                            .get(house_id)
                            .copied()
                            .unwrap_or(0),
                    );
                    g_cnt += 1;
                }
                Some(PlanetGovernance::AppointedGov { .. }) => {
                    gov_cnt += 1;
                    g_sum += i64::from(
                        world
                            .governance
                            .regime_book
                            .planet_grievance_bp
                            .get(pl_id)
                            .copied()
                            .unwrap_or(0),
                    );
                    g_cnt += 1;
                }
                _ => {}
            }
        }
        let avg_g = if g_cnt > 0 { g_sum / g_cnt } else { 0 };
        (
            pact.member_planets.len() as i64,
            avg_g,
            pact.closed_loop_checklist.is_complete(),
            gov_cnt,
            nob_cnt,
        )
    } else {
        let cap_planet = &world.polities[polity_id].capital_planet_id;
        let join_thresh = rcfg.pact_join_grievance_threshold_bp;
        let mut dis_planets = BTreeSet::new();
        let mut dis_houses = BTreeSet::new();
        let mut g_sum: i64 = 0;
        let mut gov_cnt: i64 = 0;
        let mut nob_cnt: i64 = 0;
        for (pl_id, rec) in &world.governance.planets {
            if pl_id == cap_planet {
                continue;
            }
            if !world.galaxy.planets.get(pl_id).is_some_and(|p| {
                p.owner_polity.as_deref() == Some(polity_id)
                    && p.stage == ColonizationStage::Operational
            }) {
                continue;
            }
            match &rec.governance {
                PlanetGovernance::FeudalFief { house_id, .. } => {
                    let g = world
                        .governance
                        .regime_book
                        .house_grievance_bp
                        .get(house_id)
                        .copied()
                        .unwrap_or(0);
                    if g >= join_thresh {
                        dis_planets.insert(pl_id.clone());
                        dis_houses.insert(house_id.clone());
                        g_sum += i64::from(g);
                        nob_cnt += 1;
                    }
                }
                PlanetGovernance::AppointedGov { .. } => {
                    let g = world
                        .governance
                        .regime_book
                        .planet_grievance_bp
                        .get(pl_id)
                        .copied()
                        .unwrap_or(0);
                    if g >= join_thresh {
                        dis_planets.insert(pl_id.clone());
                        g_sum += i64::from(g);
                        gov_cnt += 1;
                    }
                }
                _ => {}
            }
        }
        let cnt = dis_planets.len() as i64;
        let avg_g = if cnt > 0 { g_sum / cnt } else { 0 };
        let closed_loop = dis_planets.len() >= rcfg.rebellion_min_members.max(1)
            && evaluate_closed_loop_status(world, polity_id, &dis_planets, &dis_houses)
                .is_complete();
        (cnt, avg_g, closed_loop, gov_cnt, nob_cnt)
    };

    let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
    let ctx = serde_json::json!({
        "is_republic": is_republic,
        "at_war": at_war,
        "war_support_bp": war_support_bp,
        "max_planet_fatigue_bp": max_planet_fatigue_bp,
        "pact_member_count": pact_member_count,
        "pact_avg_grievance_bp": pact_avg_grievance_bp,
        "pact_has_closed_supply_loop": pact_has_closed_supply_loop,
        "governor_member_count": governor_member_count,
        "noble_member_count": noble_member_count,
        "unrest_tolerance_bp": soc_fx.hooks.unrest_tolerance_bp,
        "risk_tolerance_bp": soc_fx.theta_bp[5],
        "literate_plus_bp": soc_fx.hooks.literate_plus_bp,
        "edu_openness_bp": soc_fx.hooks.edu_openness_bp,
    });
    Some(ctx)
}

pub fn ensure_polity_regime_initialized(world: &mut WorldV2, polity_id: &str) {
    let data = world.data_arc();
    let default_dynasty = world
        .polities
        .get(polity_id)
        .map(|p| format!("{}皇室", p.name))
        .unwrap_or_else(|| "正统皇室".to_string());
    world
        .governance
        .regime_book
        .polities
        .entry(polity_id.to_string())
        .or_insert_with(|| PolityRegimeState {
            dynasty_name: default_dynasty,
            ..PolityRegimeState::with_data(&data)
        });
}

fn clamp_bp(val: i32) -> u16 {
    val.clamp(0, 10_000) as u16
}

fn fmt_milli_int(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn fmt_bp_pct_int(bp: i64) -> String {
    let sign = if bp < 0 { "-" } else { "" };
    let abs = bp.unsigned_abs();
    format!("{sign}{}.{}%", abs / 100, (abs % 100) / 10)
}

fn push_unique_driver(map: &mut BTreeMap<String, Vec<String>>, key: &str, driver: &str) {
    let list = map.entry(key.to_string()).or_default();
    if !list.iter().any(|d| d == driver) {
        list.push(driver.to_string());
        if list.len() > 5 {
            list.remove(0);
        }
    }
}

pub fn bump_house_grievance(world: &mut WorldV2, house_id: &str, delta_bp: i32, reason_zh: &str) {
    let cur = world
        .governance
        .regime_book
        .house_grievance_bp
        .get(house_id)
        .copied()
        .unwrap_or(0) as i32;
    let next = clamp_bp(cur + delta_bp);
    world
        .governance
        .regime_book
        .house_grievance_bp
        .insert(house_id.to_string(), next);
    if delta_bp > 0 && !reason_zh.is_empty() {
        push_unique_driver(
            &mut world.governance.regime_book.house_grievance_drivers,
            house_id,
            reason_zh,
        );
    }
}

pub fn bump_planet_grievance(world: &mut WorldV2, planet_id: &str, delta_bp: i32, reason_zh: &str) {
    let cur = world
        .governance
        .regime_book
        .planet_grievance_bp
        .get(planet_id)
        .copied()
        .unwrap_or(0) as i32;
    let next = clamp_bp(cur + delta_bp);
    world
        .governance
        .regime_book
        .planet_grievance_bp
        .insert(planet_id.to_string(), next);
    if delta_bp > 0 && !reason_zh.is_empty() {
        push_unique_driver(
            &mut world.governance.regime_book.planet_grievance_drivers,
            planet_id,
            reason_zh,
        );
    }
}

#[inline]
fn reb_cmd_i64(world: &WorldV2, baked_sub: &str, data_sub: &str, fallback: i64) -> i64 {
    world
        .try_luts()
        .and_then(|l| l.rule_at(&format!("/rebellion_commands/{baked_sub}")))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| {
            world.data().i64_at(
                &format!("/world/voyagers_blindbox_rebellion/rebellion_parliament/{data_sub}"),
                fallback,
            )
        })
}

/// Record or clear a Crown shutdown of a Governor's local shipyard (`Driver #2: Privilege Revocation`).
pub fn record_governor_shipyard_shutdown(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    shutdown: bool,
) -> Result<(), CoreError> {
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("无权管制非本国星球船厂".into()));
    }
    let (delta, reason_cow): (i32, std::borrow::Cow<'static, str>) =
        if crate::v2::policy_host::is_in_daily_sim_phase() {
            if shutdown {
                (
                    reb_cmd_i64(
                        world,
                        "command_grievances/shutdown_yard_bump_bp",
                        "command_grievances/shutdown_yard_bump_bp",
                        1_800,
                    ) as i32,
                    std::borrow::Cow::Borrowed("皇室强行查封关停地方总督船厂"),
                )
            } else {
                (
                    -(reb_cmd_i64(
                        world,
                        "command_grievances/reopen_yard_relief_bp",
                        "command_grievances/reopen_yard_relief_bp",
                        600,
                    ) as i32),
                    std::borrow::Cow::Borrowed(""),
                )
            }
        } else {
            let decision = eval_world_lua_policy(
                world,
                "world/parliament_rebellion.lua",
                "evaluate_command_grievance",
                &json!({
                    "cmd_kind": "shutdown_yard",
                    "shutdown": shutdown
                }),
            )?;
            (
                decision["delta_bp"].as_i64().unwrap_or(0) as i32,
                std::borrow::Cow::Owned(
                    decision["reason_zh"].as_str().unwrap_or("").to_string(),
                ),
            )
        };
    let reason = reason_cow.as_ref();
    if shutdown {
        let inserted = world
            .governance
            .regime_book
            .shutdown_governor_shipyards
            .insert(planet_id.to_string());
        if inserted {
            bump_planet_grievance(world, planet_id, delta, reason);
        }
    } else if world
        .governance
        .regime_book
        .shutdown_governor_shipyards
        .remove(planet_id)
    {
        bump_planet_grievance(world, planet_id, delta, reason);
    }
    refresh_polity_pacts_checklist(world, polity_id);
    Ok(())
}

/// Reactive grievance hook invoked after Lord commands (`RevokeHouse`, `DismissGovernor`,
/// `SetGovernorRetention`, `EnfeoffNoble`, `AppeaseHouse`, `SetPollTaxTier`, `SetSectorTax`,
/// `SetPlanetTax`, `SetCorpTaxRate`, `IssueRequisition`).
/// Uses `world/parliament_rebellion.lua::evaluate_command_grievance` outside daily ticks and
/// baked `/rebellion_commands/command_grievances/*` rules during daily ticks (`DailyLuaCalls == 0`).
pub fn on_lord_command_applied(world: &mut WorldV2, polity_id: &str, cmd: &SeatCommand) {
    let baked_eval = |w: &WorldV2| -> Option<(i32, &'static str, i32, &'static str)> {
        let cg = |key: &str, fb: i64| -> i64 {
            let path = format!("command_grievances/{key}");
            reb_cmd_i64(w, &path, &path, fb)
        };
        let out = match cmd {
            SeatCommand::EnfeoffNoble { due_bp, .. } => {
                let due = i64::from(*due_bp);
                let cut = cg("harsh_fief_due_cutoff_bp", 3_800);
                if due > cut {
                    let bump = cg("harsh_fief_base_bp", 500)
                        + ((due - cut) / cg("harsh_fief_div", 3).max(1));
                    (bump as i32, "苛刻分封贡赋率(>38%)", 0, "")
                } else {
                    (0, "", 0, "")
                }
            }
            SeatCommand::SetGovernorRetention {
                local_retention_bp, ..
            } => {
                let ret = i64::from(*local_retention_bp);
                let low_cut = cg("low_gov_ret_cutoff_bp", 1_500);
                if ret < low_cut {
                    let bump = cg("low_gov_ret_base_bp", 700)
                        + ((low_cut - ret) / cg("low_gov_ret_div", 2).max(1));
                    (bump as i32, "地方财政留存遭压榨(<15%)", 0, "")
                } else if ret >= cg("high_gov_ret_tier1_bp", 4_000) {
                    (-(cg("high_gov_ret_relief1_bp", 550) as i32), "", 0, "")
                } else if ret >= cg("high_gov_ret_tier2_bp", 3_500) {
                    (-(cg("high_gov_ret_relief2_bp", 450) as i32), "", 0, "")
                } else {
                    (0, "", 0, "")
                }
            }
            SeatCommand::RevokeHouse { .. } => (
                cg("revoke_target_bump_bp", 3_500) as i32,
                "皇室下诏削藩夺爵",
                cg("revoke_peer_bump_bp", 1_800) as i32,
                "兔死狐悲：皇室单方削藩毁约",
            ),
            SeatCommand::DismissGovernor { .. } => (
                cg("dismiss_target_bump_bp", 1_100) as i32,
                "皇室任意罢免在任流官总督",
                cg("dismiss_peer_bump_bp", 450) as i32,
                "流官群体寒心：总督遭无过罢免",
            ),
            SeatCommand::AppeaseHouse { gift, .. } => {
                let gift_100cr = gift.raw().max(0) / 100_000;
                let relief = (gift_100cr * cg("appease_relief_per_100cr_bp", 250)).clamp(
                    cg("appease_relief_min_bp", 350),
                    cg("appease_relief_max_bp", 1_600),
                );
                (-(relief as i32), "", 0, "")
            }
            SeatCommand::SetPollTaxTier { tier } => match tier {
                PollTaxTier::VeryHigh => (
                    cg("poll_very_high_bump_bp", 700) as i32,
                    "帝国强征重度人头税",
                    0,
                    "",
                ),
                PollTaxTier::High => (
                    cg("poll_high_bump_bp", 350) as i32,
                    "帝国强征重度人头税",
                    0,
                    "",
                ),
                _ => (0, "", 0, ""),
            },
            SeatCommand::SetSectorTax {
                tax_bp, planet_id, ..
            } => {
                let tax = i64::from(*tax_bp);
                let cut = cg("sector_tax_cutoff_bp", 2_800);
                if tax > cut {
                    let bump = cg("sector_tax_base_bp", 300)
                        + ((tax - cut) / cg("sector_tax_div", 4).max(1));
                    let rsn = if planet_id.is_some() {
                        "重征属地行业企业苛税"
                    } else {
                        "全国大幅加征行业企业税"
                    };
                    (bump as i32, rsn, 0, "")
                } else {
                    (0, "", 0, "")
                }
            }
            SeatCommand::SetPlanetTax {
                industry_tax_bp,
                poll_tax_tier,
                ..
            } => {
                let ind = i64::from(*industry_tax_bp);
                if ind > cg("sector_tax_cutoff_bp", 2_800)
                    || matches!(poll_tax_tier, PollTaxTier::High | PollTaxTier::VeryHigh)
                {
                    (
                        cg("planet_tax_bump_bp", 550) as i32,
                        "单星苛税盘剥法令",
                        0,
                        "",
                    )
                } else {
                    (0, "", 0, "")
                }
            }
            SeatCommand::SetCorpTaxRate { new_tax_bp } => {
                if i64::from(*new_tax_bp) >= cg("corp_tax_cutoff_bp", 3_000) {
                    (
                        cg("corp_tax_bump_bp", 350) as i32,
                        "单方颁布惩罚性特许重税诏令",
                        0,
                        "",
                    )
                } else {
                    (0, "", 0, "")
                }
            }
            SeatCommand::IssueRequisition { .. } => (
                cg("requisition_bump_bp", 400) as i32,
                "皇室强制军工征用令冲击产权",
                0,
                "",
            ),
            _ => return None,
        };
        Some(out)
    };

    let (delta, reason_cow, peer_delta, peer_reason_cow): (
        i32,
        std::borrow::Cow<'static, str>,
        i32,
        std::borrow::Cow<'static, str>,
    ) = if crate::v2::policy_host::is_in_daily_sim_phase() {
        let Some((d, r, pd, pr)) = baked_eval(world) else {
            return;
        };
        (
            d,
            std::borrow::Cow::Borrowed(r),
            pd,
            std::borrow::Cow::Borrowed(pr),
        )
    } else {
        let ctx = match cmd {
            SeatCommand::EnfeoffNoble { due_bp, .. } => json!({
                "cmd_kind": "enfeoff_noble",
                "due_bp": due_bp
            }),
            SeatCommand::SetGovernorRetention {
                local_retention_bp, ..
            } => json!({
                "cmd_kind": "set_governor_retention",
                "local_retention_bp": local_retention_bp
            }),
            SeatCommand::RevokeHouse { .. } => json!({ "cmd_kind": "revoke_house" }),
            SeatCommand::DismissGovernor { .. } => json!({ "cmd_kind": "dismiss_governor" }),
            SeatCommand::AppeaseHouse { gift, .. } => json!({
                "cmd_kind": "appease_house",
                "gift_milli": gift.raw()
            }),
            SeatCommand::SetPollTaxTier { tier } => json!({
                "cmd_kind": "set_poll_tax_tier",
                "tier": tier
            }),
            SeatCommand::SetSectorTax {
                tax_bp, planet_id, ..
            } => json!({
                "cmd_kind": "set_sector_tax",
                "tax_bp": tax_bp,
                "single_planet": planet_id.is_some()
            }),
            SeatCommand::SetPlanetTax {
                industry_tax_bp,
                poll_tax_tier,
                ..
            } => json!({
                "cmd_kind": "set_planet_tax",
                "industry_tax_bp": industry_tax_bp,
                "tier": poll_tax_tier
            }),
            SeatCommand::SetCorpTaxRate { new_tax_bp } => json!({
                "cmd_kind": "set_corp_tax_rate",
                "new_tax_bp": new_tax_bp
            }),
            SeatCommand::IssueRequisition { .. } => json!({ "cmd_kind": "issue_requisition" }),
            _ => return,
        };
        match eval_world_lua_policy(
            world,
            "world/parliament_rebellion.lua",
            "evaluate_command_grievance",
            &ctx,
        ) {
            Ok(decision) => (
                decision["delta_bp"].as_i64().unwrap_or(0) as i32,
                std::borrow::Cow::Owned(
                    decision["reason_zh"].as_str().unwrap_or("").to_string(),
                ),
                decision["peer_delta_bp"].as_i64().unwrap_or_default() as i32,
                std::borrow::Cow::Owned(
                    decision["peer_reason_zh"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ),
            ),
            Err(_) => {
                let Some((d, r, pd, pr)) = baked_eval(world) else {
                    return;
                };
                (
                    d,
                    std::borrow::Cow::Borrowed(r),
                    pd,
                    std::borrow::Cow::Borrowed(pr),
                )
            }
        }
    };
    let reason = reason_cow.as_ref();
    let peer_reason = peer_reason_cow.as_ref();
    if delta == 0 && peer_delta == 0 {
        return;
    }
    match cmd {
        SeatCommand::EnfeoffNoble { planet_id, .. } => {
            if let Some(PlanetGovernance::FeudalFief { house_id, .. }) = world
                .governance
                .planets
                .get(planet_id)
                .map(|r| r.governance.clone())
            {
                bump_house_grievance(world, &house_id, delta, reason);
            }
        }
        SeatCommand::SetGovernorRetention { planet_id, .. } => {
            bump_planet_grievance(world, planet_id, delta, reason)
        }
        SeatCommand::RevokeHouse { house_id } => {
            bump_house_grievance(world, house_id, delta, reason);
            let other_hids: Vec<String> = world
                .governance
                .houses
                .values()
                .filter(|h| h.polity_id == polity_id && h.id != *house_id)
                .map(|h| h.id.clone())
                .collect();
            for hid in other_hids {
                bump_house_grievance(world, &hid, peer_delta, peer_reason);
            }
        }
        SeatCommand::DismissGovernor { planet_id } => {
            bump_planet_grievance(world, planet_id, delta, reason);
            let fellow_pids: Vec<String> = world
                .governance
                .planets
                .iter()
                .filter(|(pid, r)| {
                    *pid != planet_id
                        && matches!(r.governance, PlanetGovernance::AppointedGov { .. })
                        && world
                            .galaxy
                            .planets
                            .get(*pid)
                            .and_then(|p| p.owner_polity.as_deref())
                            == Some(polity_id)
                })
                .map(|(pid, _)| pid.clone())
                .collect();
            for pid in fellow_pids {
                bump_planet_grievance(world, &pid, peer_delta, peer_reason);
            }
        }
        SeatCommand::AppeaseHouse { house_id, .. } => {
            bump_house_grievance(world, house_id, delta, reason)
        }
        SeatCommand::SetSectorTax {
            planet_id: Some(pid),
            ..
        }
        | SeatCommand::SetPlanetTax { planet_id: pid, .. } => {
            bump_planet_or_house_on_planet(world, pid, delta, reason)
        }
        _ => apply_polity_wide_tax_grievance(world, polity_id, delta, reason),
    }
}

fn bump_planet_or_house_on_planet(
    world: &mut WorldV2,
    planet_id: &str,
    delta_bp: i32,
    reason_zh: &str,
) {
    match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| r.governance.clone())
    {
        Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
            bump_house_grievance(world, &house_id, delta_bp, reason_zh);
        }
        Some(PlanetGovernance::AppointedGov { .. }) => {
            bump_planet_grievance(world, planet_id, delta_bp, reason_zh);
        }
        _ => {}
    }
}

fn apply_polity_wide_tax_grievance(
    world: &mut WorldV2,
    polity_id: &str,
    delta_bp: i32,
    reason_zh: &str,
) {
    let hids: Vec<String> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id)
        .map(|h| h.id.clone())
        .collect();
    for hid in hids {
        bump_house_grievance(world, &hid, delta_bp, reason_zh);
    }
    let pids: Vec<String> = world
        .governance
        .planets
        .iter()
        .filter(|(pid, r)| {
            matches!(r.governance, PlanetGovernance::AppointedGov { .. })
                && world
                    .galaxy
                    .planets
                    .get(*pid)
                    .and_then(|p| p.owner_polity.as_deref())
                    == Some(polity_id)
        })
        .map(|(pid, _)| pid.clone())
        .collect();
    for pid in pids {
        bump_planet_grievance(world, &pid, delta_bp, reason_zh);
    }
}

// ============================= 5. PeacePetition Submission & Response =============================

fn active_external_war_target(world: &WorldV2, polity_id: &str) -> Option<PolityId> {
    let pol = world.polities.get(polity_id)?;
    for (target_id, state) in &pol.diplomacy {
        if matches!(state, DiplomaticState::War { .. })
            && !crate::v2::wild_factions::is_non_civilized_polity(target_id)
            && !world
                .governance
                .regime_book
                .active_civil_wars
                .contains_key(target_id)
            && !world
                .governance
                .regime_book
                .active_civil_wars
                .contains_key(polity_id)
        {
            return Some(target_id.clone());
        }
    }
    None
}

/// Evaluate low-support / high-fatigue war conditions and generate a joint `PeacePetition`
/// (`《停战请愿书》`) from dissatisfied Nobles & Governors if warranted.
pub fn check_and_issue_peace_petitions(world: &mut WorldV2, polity_id: &str) -> Vec<String> {
    let mut cached_rules = None;
    check_and_issue_peace_petitions_with_pre(world, polity_id, &mut cached_rules, None)
}

fn build_peace_petition_scan(
    world: &WorldV2,
    polity_id: &str,
    rules: &Value,
) -> Option<(
    PolityId,
    String,
    u32,
    i64,
    i64,
    BTreeSet<PlanetId>,
    BTreeSet<HouseId>,
    Value,
)> {
    let war_target = active_external_war_target(world, polity_id)?;
    let already_pending = world
        .governance
        .regime_book
        .peace_petitions
        .iter()
        .any(|p| {
            p.polity_id == polity_id
                && p.war_target_polity == war_target
                && p.status == PeacePetitionStatus::Pending
        });
    if already_pending {
        return None;
    }
    let now_month = world.clock.month_index();
    let war_key = format!("{polity_id}:{war_target}");
    if let Some(&last_m) = world
        .governance
        .regime_book
        .last_petition_month_by_war
        .get(&war_key)
    {
        if now_month < last_m.saturating_add(rules["cooldown_months"].as_u64().unwrap() as u32) {
            return None;
        }
    }

    let low_support_bp = rules["low_support_bp"].as_i64().unwrap();
    let support_bp = super::policy::support_bp(world, polity_id);
    let mob_planets = world
        .ledger
        .mobilization
        .get(polity_id)
        .map(|b| &b.policy.planets);

    let mut max_vassal_gov_fatigue_bp: i64 = 0;
    let mut candidate_planets: BTreeSet<PlanetId> = BTreeSet::new();
    let mut candidate_houses: BTreeSet<HouseId> = BTreeSet::new();

    for (pl_id, rec) in &world.governance.planets {
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let fat = mob_planets
            .and_then(|m| m.get(pl_id))
            .map(|pr| pr.fatigue_bp)
            .unwrap_or(0);

        match &rec.governance {
            PlanetGovernance::FeudalFief { house_id, due_bp } => {
                max_vassal_gov_fatigue_bp = max_vassal_gov_fatigue_bp.max(fat);
                let g = world
                    .governance
                    .regime_book
                    .house_grievance_bp
                    .get(house_id)
                    .copied()
                    .unwrap_or(0);
                let h_loy = world
                    .governance
                    .houses
                    .get(house_id)
                    .map(|h| h.loyalty_bp)
                    .unwrap_or(i32::MAX);
                if g >= rules["sig_grievance_bp"].as_i64().unwrap() as u16
                    || fat >= rules["sig_fatigue_bp"].as_i64().unwrap()
                    || support_bp < low_support_bp
                    || *due_bp > rules["sig_fief_due_bp"].as_i64().unwrap() as u16
                    || h_loy < rules["sig_fief_loyalty_bp"].as_i64().unwrap() as i32
                {
                    candidate_planets.insert(pl_id.clone());
                    candidate_houses.insert(house_id.clone());
                }
            }
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => {
                max_vassal_gov_fatigue_bp = max_vassal_gov_fatigue_bp.max(fat);
                let g = world
                    .governance
                    .regime_book
                    .planet_grievance_bp
                    .get(pl_id)
                    .copied()
                    .unwrap_or(0);
                if g >= rules["sig_grievance_bp"].as_i64().unwrap() as u16
                    || fat >= rules["sig_fatigue_bp"].as_i64().unwrap()
                    || support_bp < low_support_bp
                    || *local_retention_bp < rules["sig_gov_ret_bp"].as_i64().unwrap() as u16
                {
                    candidate_planets.insert(pl_id.clone());
                }
            }
            _ => {}
        }
    }
    let ctx = json!({
        "at_war": true,
        "war_support_bp": support_bp,
        "max_planet_fatigue_bp": max_vassal_gov_fatigue_bp
    });
    Some((
        war_target,
        war_key,
        now_month,
        support_bp,
        max_vassal_gov_fatigue_bp,
        candidate_planets,
        candidate_houses,
        ctx,
    ))
}

fn check_and_issue_peace_petitions_with_pre(
    world: &mut WorldV2,
    polity_id: &str,
    cached_rules: &mut Option<Value>,
    pre_pol: Option<&(Value, Value)>,
) -> Vec<String> {
    let mut notes = Vec::new();
    let Some(war_target_probe) = active_external_war_target(world, polity_id) else {
        return notes;
    };
    let already_pending = world
        .governance
        .regime_book
        .peace_petitions
        .iter()
        .any(|p| {
            p.polity_id == polity_id
                && p.war_target_polity == war_target_probe
                && p.status == PeacePetitionStatus::Pending
        });
    if already_pending {
        return notes;
    }

    let rules = cached_rules.get_or_insert_with(|| {
        pact_policy(world, json!({ "op": "petition_rules" })).expect("petition policy")
    });
    let Some((
        war_target,
        war_key,
        now_month,
        support_bp,
        max_vassal_gov_fatigue_bp,
        candidate_planets,
        candidate_houses,
        cur_ctx,
    )) = build_peace_petition_scan(world, polity_id, rules)
    else {
        return notes;
    };

    let politics = match pre_pol {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => eval_world_lua_policy(
            world,
            "world/parliament_rebellion.lua",
            "evaluate_polity_politics",
            &cur_ctx,
        )
        .expect("peace petition trigger"),
    };
    let triggered = politics["trigger_peace_petition"] == true;
    if !triggered || (candidate_planets.is_empty() && candidate_houses.is_empty()) {
        return notes;
    }

    let petition_id = world.ids.alloc("pet");
    let target_name = world
        .polities
        .get(&war_target)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| war_target.clone());
    let expires_day = world.clock.day + rules["expiry_days"].as_u64().unwrap();
    let sig_count = candidate_planets.len().max(candidate_houses.len());

    world
        .governance
        .regime_book
        .last_petition_month_by_war
        .insert(war_key, now_month);
    world
        .governance
        .regime_book
        .peace_petitions
        .push(PeacePetition {
            petition_id: petition_id.clone(),
            polity_id: polity_id.to_string(),
            signatory_planets: candidate_planets,
            signatory_houses: candidate_houses,
            war_target_polity: war_target,
            support_bp_snapshot: support_bp,
            max_planet_fatigue_bp: max_vassal_gov_fatigue_bp,
            created_day: world.clock.day,
            expires_day,
            status: PeacePetitionStatus::Pending,
        });

    notes.push(format!(
        "【停战请愿书】对「{target_name}」战事低迷（全国支持度 {} / 地方峰值厌战 {}），{sig_count} 地贵族与流官总督联名呈递《停战请愿书》({petition_id})，限第 {expires_day} 日前批复！",
        fmt_bp_pct_int(support_bp),
        fmt_bp_pct_int(max_vassal_gov_fatigue_bp)
    ));
    notes
}

pub fn respond_peace_petition(
    world: &mut WorldV2,
    polity_id: &str,
    petition_id: &str,
    accept: bool,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .regime_book
        .peace_petitions
        .iter()
        .position(|p| p.petition_id == petition_id && p.polity_id == polity_id)
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("找不到待批复的《停战请愿书》: {petition_id}"))
        })?;

    let pet = world.governance.regime_book.peace_petitions[idx].clone();
    if pet.status != PeacePetitionStatus::Pending {
        return Err(CoreError::InvalidAction(format!(
            "《停战请愿书》({petition_id}) 已处于「{}」状态，无需重复批复",
            pet.status.label_zh()
        )));
    }

    ensure_polity_regime_initialized(world, polity_id);

    let rules = pact_policy(world, json!({ "op": "petition_rules" }))?;
    if accept {
        let relief = rules["accept_relief_bp"].as_i64().unwrap() as i32;
        let loyalty_add = rules["accept_loyalty_add_bp"].as_i64().unwrap() as i32;
        world.governance.regime_book.peace_petitions[idx].status = PeacePetitionStatus::Accepted;
        let still_at_war = world
            .polities
            .get(polity_id)
            .and_then(|p| p.diplomacy.get(&pet.war_target_polity))
            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        let peace_note = if still_at_war {
            super::military::set_diplomacy(world, polity_id, &pet.war_target_polity, "offer_peace")?
        } else {
            "战事已平息".to_string()
        };

        for hid in &pet.signatory_houses {
            bump_house_grievance(world, hid, -relief, "");
            if let Some(h) = world.governance.houses.get_mut(hid) {
                h.loyalty_bp = (h.loyalty_bp + loyalty_add).min(10_000);
            }
        }
        for pid in &pet.signatory_planets {
            bump_planet_grievance(world, pid, -relief, "");
        }
        if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
            st.legitimacy_crisis = false;
        }
        refresh_polity_pacts_checklist(world, polity_id);

        Ok(format!(
            "已准奏《停战请愿书》({petition_id})：{peace_note}；联署贵族与总督不满度回落 -{relief} bp"
        ))
    } else {
        let message = apply_petition_rejection_penalty(
            world,
            polity_id,
            idx,
            false,
            rules["reject_grievance_bp"].as_i64().unwrap() as i32,
            rules["reject_loyalty_hit_bp"].as_i64().unwrap() as i32,
        )?;
        update_underground_pacts_for_polity(world, polity_id);
        Ok(message)
    }
}

fn apply_petition_rejection_penalty(
    world: &mut WorldV2,
    polity_id: &str,
    idx: usize,
    expired_ignored: bool,
    grievance: i32,
    hit: i32,
) -> Result<String, CoreError> {
    world.governance.regime_book.peace_petitions[idx].status = if expired_ignored {
        PeacePetitionStatus::ExpiredIgnored
    } else {
        PeacePetitionStatus::Rejected
    };
    let pet = world.governance.regime_book.peace_petitions[idx].clone();
    ensure_polity_regime_initialized(world, polity_id);
    if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
        st.legitimacy_crisis = true;
    }

    let reason = if expired_ignored {
        "无视搁置《停战请愿书》强行黩武"
    } else {
        "强行驳回《停战请愿书》一意孤行"
    };
    for hid in &pet.signatory_houses {
        bump_house_grievance(world, hid, grievance, reason);
        if let Some(h) = world.governance.houses.get_mut(hid) {
            h.loyalty_bp = (h.loyalty_bp - hit).max(0);
        }
    }
    for pid in &pet.signatory_planets {
        bump_planet_grievance(world, pid, grievance, reason);
    }

    let action_zh = if expired_ignored {
        "逾期未批视同驳回"
    } else {
        "强行驳回"
    };
    Ok(format!(
        "【正统性危机】已{action_zh}《停战请愿书》({})：联署诸侯与总督不满度暴涨 +{grievance} bp，朝野陷入正统性危机！",
        pet.petition_id
    ))
}

// ============================= 6. Closed-Loop UndergroundPact Solver =============================

/// Evaluate the 4 hard material war-economy pillars across `member_planets` and `member_houses`.
pub fn evaluate_closed_loop_status(
    world: &WorldV2,
    polity_id: &str,
    member_planets: &BTreeSet<PlanetId>,
    member_houses: &BTreeSet<HouseId>,
) -> ClosedLoopStatus {
    evaluate_closed_loop_status_with_pre(world, polity_id, member_planets, member_houses, None)
}

fn build_closed_loop_ctx(
    world: &WorldV2,
    polity_id: &str,
    member_planets: &BTreeSet<PlanetId>,
    member_houses: &BTreeSet<HouseId>,
) -> Value {
    let cl = &regime_rules(world)["closed_loop"];
    let mut mining_units: u32 = 0;
    let mut energy_units: u32 = 0;
    let mut agri_units: u32 = 0;
    let mut alloy_units: u32 = 0;
    let mut precision_units: u32 = 0;
    let mut active_shipyards: u32 = 0;
    let mut trained_personnel: i64 = 0;
    let mut member_systems: BTreeSet<String> = BTreeSet::new();

    let cap_sys_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");

    for pl_id in member_planets {
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        member_systems.insert(pl.system_id.clone());

        let d_mining = pl
            .dev
            .districts
            .get(&PlanetDistrictKind::Mining)
            .copied()
            .unwrap_or(0) as u32;
        let d_energy = pl
            .dev
            .districts
            .get(&PlanetDistrictKind::Energy)
            .copied()
            .unwrap_or(0) as u32;
        let d_agri = pl
            .dev
            .districts
            .get(&PlanetDistrictKind::Agri)
            .copied()
            .unwrap_or(0) as u32;
        let d_city = pl
            .dev
            .districts
            .get(&PlanetDistrictKind::City)
            .copied()
            .unwrap_or(0) as u32;
        let total_districts = d_mining + d_energy + d_agri + d_city;

        mining_units += d_mining;
        energy_units += d_energy;
        agri_units += d_agri;

        let foundry_cnt =
            super::planetary::count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry);
        let hitech_cnt = super::planetary::count_building(&pl.dev, PlanetBuildingKind::HiTechFab);
        let fortress_cnt =
            super::planetary::count_building(&pl.dev, PlanetBuildingKind::PlanetaryFortress);
        let hub_lvl =
            super::planetary::civic_project_level(&pl.dev, ImperialProjectKind::OrbitalTradeHub)
                as u32;

        let heavy_alloy_firm_lvl = pl
            .dev
            .firms
            .get(&FirmSector::HeavyAlloy)
            .filter(|f| {
                !f.suspended
                    && f.level
                        >= regime_rules(world)["closed_loop"]["min_firm_level"]
                            .as_u64()
                            .unwrap() as u16
            })
            .map(|f| u32::from(f.level - 1))
            .unwrap_or(0);
        let hitech_firm_lvl = pl
            .dev
            .firms
            .get(&FirmSector::HiTech)
            .filter(|f| {
                !f.suspended
                    && f.level
                        >= regime_rules(world)["closed_loop"]["min_firm_level"]
                            .as_u64()
                            .unwrap() as u16
            })
            .map(|f| u32::from(f.level - 1))
            .unwrap_or(0);

        alloy_units += foundry_cnt + heavy_alloy_firm_lvl;
        precision_units += hitech_cnt + hitech_firm_lvl;

        // Pillar 3: Non-shutdown local shipbuilding capacity (prefer real RegionalShipyard registry!)
        let reg_yards_on_planet: Vec<bool> = world
            .contracts
            .regional_shipyards
            .yards
            .values()
            .filter(|y| y.planet_id == *pl_id)
            .map(|y| y.is_shutdown_by_crown)
            .collect();
        let is_shutdown = world
            .governance
            .regime_book
            .shutdown_governor_shipyards
            .contains(pl_id)
            || (!reg_yards_on_planet.is_empty() && reg_yards_on_planet.iter().all(|&s| s));
        if !is_shutdown {
            let has_real_regional_yard = reg_yards_on_planet.iter().any(|&s| !s);
            let is_fief = matches!(
                world.governance.planets.get(pl_id).map(|r| &r.governance),
                Some(PlanetGovernance::FeudalFief { .. })
            );
            let has_orbital_yard = hub_lvl > 0
                && (foundry_cnt > 0
                    || total_districts >= cl["orbital_min_districts"].as_u64().unwrap() as u32);
            let has_heavy_yard = total_districts
                >= cl["heavy_min_districts"].as_u64().unwrap() as u32
                && d_city >= cl["yard_min_cities"].as_u64().unwrap() as u32
                && foundry_cnt > 0
                && hitech_cnt > 0;
            let has_fief_yard = is_fief
                && foundry_cnt > 0
                && (d_city >= cl["yard_min_cities"].as_u64().unwrap() as u32 || hub_lvl > 0);
            if has_real_regional_yard || has_orbital_yard || has_heavy_yard || has_fief_yard {
                active_shipyards += 1;
            }
        }

        if let Some(pool) = world
            .polities
            .get(polity_id)
            .and_then(|pol| pol.pop_pools.get(pl_id))
        {
            trained_personnel += pool.naval_reserve_persons + pool.assigned_ship_persons;
            if fortress_cnt > 0
                && pool.civilian_persons >= cl["fortress_min_civ_persons"].as_i64().unwrap()
            {
                trained_personnel +=
                    i64::from(fortress_cnt) * cl["fortress_personnel_bonus"].as_i64().unwrap();
            }
        }
    }

    // Also count unencumbered war-material stocks parked in member systems / noble depots.
    let mut stock_minerals = Milli::ZERO;
    let mut stock_energy = Milli::ZERO;
    let mut stock_food = Milli::ZERO;
    let mut stock_precision = Milli::ZERO;
    let mut stock_armaments = Milli::ZERO;
    let mut ordnance_units: u32 = 0;
    for pl_id in member_planets {
        if let Some(pl) = world.galaxy.planets.get(pl_id) {
            if let Some(f) = pl.dev.firms.get(&FirmSector::OrdnanceWorks) {
                if !f.suspended && f.installed_scale.raw() >= 500 {
                    ordnance_units += 1;
                }
                if let Some(&q) = f.output_inventory.get("armaments") {
                    stock_armaments += q.max(Milli::ZERO);
                }
            }
        }
    }
    let compact_disarms_pact = world
        .society
        .polities
        .get(polity_id)
        .and_then(|ps| ps.active_compact.as_ref())
        .is_some_and(|c| {
            c.active
                && c.monopoly_sectors.contains(&FirmSector::OrdnanceWorks)
                && member_planets.iter().all(|pl_id| c.signatory_planets.contains(pl_id))
        });

    for (k, &qty) in &world.assets.stocks {
        if k.lien.is_some() || qty.raw() <= 0 {
            continue;
        }
        let in_pact_scope = match &k.owner {
            OwnerId::NobleHouse(hid) => member_houses.contains(hid),
            OwnerId::Market(pid) | OwnerId::Polity(pid) if pid == polity_id => match &k.location {
                LocationId::System(sid) | LocationId::Depot(sid) => {
                    sid != cap_sys_id && member_systems.contains(sid)
                }
                _ => false,
            },
            _ => false,
        };
        if !in_pact_scope {
            continue;
        }
        match k.item.item_id.as_str() {
            "minerals" => stock_minerals += qty,
            "energy" => stock_energy += qty,
            "food" => stock_food += qty,
            "superconductors" | "armor_plate" | "composites" => stock_precision += qty,
            "armaments" => stock_armaments += qty,
            _ => {}
        }
    }

    // Pillar 4: Real warships owned by member houses OR provincial fleets stationed in member non-capital systems.
    let mut combat_ships: u32 = 0;
    if let Some(pol) = world.polities.get(polity_id) {
        for flt in pol.fleets.values() {
            let belongs_to_pact = if let Some(ref hid) = flt.owner_house {
                member_houses.contains(hid)
            } else {
                flt.system_id != cap_sys_id && member_systems.contains(&flt.system_id)
            };
            if !belongs_to_pact {
                continue;
            }
            for sid in &flt.ship_ids {
                if let Some(ship) = world.assets.ships.get(sid) {
                    let is_combat = matches!(
                        ship.specs.hull_class,
                        HullClass::Corvette
                            | HullClass::Destroyer
                            | HullClass::Cruiser
                            | HullClass::Battleship
                    );
                    if is_combat && ship.crew_assigned >= ship.specs.crew_min {
                        combat_ships += 1;
                        if flt.owner_house.is_some() {
                            trained_personnel =
                                trained_personnel.max(i64::from(ship.crew_assigned));
                        }
                    }
                }
            }
        }
    }

    json!({
        "op": "closed_loop",
        "mining_units": mining_units,
        "energy_units": energy_units,
        "agri_units": agri_units,
        "alloy_units": alloy_units,
        "precision_units": precision_units,
        "active_shipyards": active_shipyards,
        "trained_personnel": trained_personnel,
        "combat_ships": combat_ships,
        "stock_minerals_milli": stock_minerals.raw(),
        "stock_food_milli": stock_food.raw(),
        "stock_energy_milli": stock_energy.raw(),
        "stock_precision_milli": stock_precision.raw(),
        "stock_armaments_milli": stock_armaments.raw(),
        "ordnance_units": ordnance_units,
        "compact_disarms_pact": compact_disarms_pact
    })
}

fn parse_closed_loop_status(status: &Value) -> ClosedLoopStatus {
    let has_raw_subsistence = status["has_raw_subsistence"] == true;
    let has_refined_industry = status["has_refined_industry"] == true;
    let has_shipbuilding_capacity = status["has_shipbuilding_capacity"] == true;
    let has_armed_forces = status["has_armed_forces"] == true;

    let mut missing_pillars_zh = Vec::new();
    if !has_raw_subsistence {
        missing_pillars_zh.push("缺原矿/能源/粮食基础自给".to_string());
    }
    if !has_refined_industry {
        missing_pillars_zh.push("缺星舰合金与精密超导/装甲精炼厂".to_string());
    }
    if !has_shipbuilding_capacity {
        missing_pillars_zh.push("缺正常运作的地方造船厂/星港船坞".to_string());
    }
    if !has_armed_forces {
        missing_pillars_zh.push("缺达标已训兵员或地方在编战舰".to_string());
    }

    ClosedLoopStatus {
        has_raw_subsistence,
        has_refined_industry,
        has_shipbuilding_capacity,
        has_armed_forces,
        mining_units: status["mining_units"].as_i64().unwrap() as u32,
        energy_units: status["energy_units"].as_i64().unwrap() as u32,
        agri_units: status["agri_units"].as_i64().unwrap() as u32,
        alloy_units: status["alloy_units"].as_i64().unwrap() as u32,
        precision_units: status["precision_units"].as_i64().unwrap() as u32,
        active_shipyards: status["active_shipyards"].as_i64().unwrap() as u32,
        trained_personnel: status["trained_personnel"].as_i64().unwrap(),
        combat_ships: status["combat_ships"].as_i64().unwrap() as u32,
        missing_pillars_zh,
    }
}

fn evaluate_closed_loop_status_with_pre(
    world: &WorldV2,
    polity_id: &str,
    member_planets: &BTreeSet<PlanetId>,
    member_houses: &BTreeSet<HouseId>,
    pre: Option<&(Value, Value)>,
) -> ClosedLoopStatus {
    let cur_ctx = build_closed_loop_ctx(world, polity_id, member_planets, member_houses);
    let status = match pre {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => pact_policy(world, cur_ctx).expect("closed loop"),
    };
    parse_closed_loop_status(&status)
}

pub fn refresh_polity_pacts_checklist(world: &mut WorldV2, polity_id: &str) {
    let pact_ids: Vec<String> = world
        .governance
        .regime_book
        .underground_pacts
        .iter()
        .filter(|(_, p)| {
            p.polity_id == polity_id
                && matches!(
                    p.stage,
                    UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
                )
        })
        .map(|(id, _)| id.clone())
        .collect();

    for pid in pact_ids {
        let (planets, houses) = {
            let p = &world.governance.regime_book.underground_pacts[&pid];
            (p.member_planets.clone(), p.member_houses.clone())
        };
        if planets.len()
            < world
                .data()
                .world_systems
                .rebellion_parliament
                .rebellion_min_members
                .max(1)
        {
            if let Some(p) = world.governance.regime_book.underground_pacts.get_mut(&pid) {
                p.stage = UndergroundPactStage::Dismantled;
            }
            continue;
        }
        let status = evaluate_closed_loop_status(world, polity_id, &planets, &houses);
        if let Some(p) = world.governance.regime_book.underground_pacts.get_mut(&pid) {
            p.stage = if status.is_complete() {
                UndergroundPactStage::ClosedLoopReady
            } else {
                UndergroundPactStage::Forming
            };
            p.closed_loop_checklist = status;
        }
    }
}

fn build_pact_solve_ctx_with_overrides(
    world: &WorldV2,
    polity_id: &str,
    house_ov: Option<&BTreeMap<HouseId, u16>>,
    planet_ov: Option<&BTreeMap<PlanetId, u16>>,
) -> Option<(BTreeSet<PlanetId>, BTreeSet<HouseId>, Value)> {
    let regime = polity_regime(world, polity_id);
    let cap_planet_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.as_str())?;

    let mut dissatisfied_planets: BTreeSet<PlanetId> = BTreeSet::new();
    let mut dissatisfied_houses: BTreeSet<HouseId> = BTreeSet::new();

    let join_thresh_bp = regime_rules(world)["pact_join_grievance_threshold_bp"]
        .as_u64()
        .unwrap() as u16;

    let house_g = |hid: &String| -> u16 {
        house_ov
            .and_then(|m| m.get(hid).copied())
            .or_else(|| world.governance.regime_book.house_grievance_bp.get(hid).copied())
            .unwrap_or(0)
    };
    let planet_g = |pid: &String| -> u16 {
        planet_ov
            .and_then(|m| m.get(pid).copied())
            .or_else(|| world.governance.regime_book.planet_grievance_bp.get(pid).copied())
            .unwrap_or(0)
    };

    for (pl_id, rec) in &world.governance.planets {
        if pl_id == cap_planet_id {
            continue;
        }
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        match &rec.governance {
            PlanetGovernance::FeudalFief { house_id, .. } => {
                if house_g(house_id) >= join_thresh_bp {
                    dissatisfied_planets.insert(pl_id.clone());
                    dissatisfied_houses.insert(house_id.clone());
                }
            }
            PlanetGovernance::AppointedGov { .. } => {
                if planet_g(pl_id) >= join_thresh_bp {
                    dissatisfied_planets.insert(pl_id.clone());
                }
            }
            _ => {}
        }
    }

    let members: Vec<_> = dissatisfied_planets
        .iter()
        .map(|pid| {
            let rec = &world.governance.planets[pid];
            let (hid, g) = match &rec.governance {
                PlanetGovernance::FeudalFief { house_id, .. } => {
                    (house_id.as_str(), house_g(house_id))
                }
                _ => ("", planet_g(pid)),
            };
            json!({
                "planet_id": pid,
                "house_id": hid,
                "is_feudal": !hid.is_empty(),
                "population": world.galaxy.planets[pid].population,
                "effective_hops": rec.effective_hops,
                "grievance_bp": g
            })
        })
        .collect();
    let total_op_planets = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && p.stage == ColonizationStage::Operational
        })
        .count()
        .max(1);
    let living_human_polities = world
        .polities
        .iter()
        .filter(|(pid, p)| {
            !p.defeated
                && !crate::v2::wild_factions::is_non_civilized_polity(pid)
                && !world
                    .governance
                    .regime_book
                    .active_civil_wars
                    .contains_key(*pid)
        })
        .count();
    let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
    let ctx = json!({
        "op": "pact_solve",
        "members": members,
        "total_op_planets": total_op_planets,
        "living_human_polities": living_human_polities,
        "is_republic": regime == RegimeKind::ParliamentaryRepublic,
        "stranger_trust_bp": soc_fx.theta_bp[2],
        "has_fiscal_cross_audit": soc_fx.has_fiscal_cross_audit,
    });
    Some((dissatisfied_planets, dissatisfied_houses, ctx))
}

/// Deterministic monthly graph solver linking dissatisfied Nobles & Governors (`grievance_bp >= 5_200`)
/// into `UndergroundPact` coalitions (`Secession` on outer frontier vs `Usurpation` near core / supermajority).
pub fn update_underground_pacts_for_polity(world: &mut WorldV2, polity_id: &str) {
    update_underground_pacts_for_polity_with_pre(world, polity_id, None, None);
}

fn update_underground_pacts_for_polity_with_pre(
    world: &mut WorldV2,
    polity_id: &str,
    pre_solve: Option<&(Value, Value)>,
    pre_cl: Option<&(Value, Value)>,
) {
    let Some((dissatisfied_planets, dissatisfied_houses, cur_ctx)) =
        build_pact_solve_ctx_with_overrides(world, polity_id, None, None)
    else {
        return;
    };

    // Find existing active (non-triggered, non-dismantled) pact for this polity.
    let existing_id = world
        .governance
        .regime_book
        .underground_pacts
        .iter()
        .find(|(_, p)| {
            p.polity_id == polity_id
                && matches!(
                    p.stage,
                    UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
                )
        })
        .map(|(id, _)| id.clone());

    let solve = match pre_solve {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => pact_policy(world, cur_ctx).expect("pact solver"),
    };
    if solve["valid"] != true {
        if let Some(eid) = existing_id {
            if let Some(p) = world.governance.regime_book.underground_pacts.get_mut(&eid) {
                p.stage = UndergroundPactStage::Dismantled;
            }
        }
        return;
    }

    let leader_id = solve["leader_id"].as_str().unwrap().to_owned();
    let leader_kind = if solve["leader_kind"] == "noble_leader" {
        PactLeaderKind::NobleLeader(leader_id)
    } else {
        PactLeaderKind::GovernorCoalition(leader_id)
    };
    let goal = if solve["goal"] == "secession" {
        PactWarGoal::Secession
    } else {
        PactWarGoal::Usurpation
    };
    let secrecy_bp = solve["secrecy_bp"].as_u64().unwrap() as u16;
    let checklist = evaluate_closed_loop_status_with_pre(
        world,
        polity_id,
        &dissatisfied_planets,
        &dissatisfied_houses,
        pre_cl,
    );
    let stage = if checklist.is_complete() {
        UndergroundPactStage::ClosedLoopReady
    } else {
        UndergroundPactStage::Forming
    };

    if let Some(eid) = existing_id {
        if let Some(pact) = world.governance.regime_book.underground_pacts.get_mut(&eid) {
            pact.leader_kind = leader_kind;
            pact.member_planets = dissatisfied_planets;
            pact.member_houses = dissatisfied_houses;
            pact.goal = goal;
            pact.stage = stage;
            pact.closed_loop_checklist = checklist;
            pact.secrecy_bp = secrecy_bp;
        }
    } else {
        let pact_id = world.ids.alloc("pact");
        let now_month = world.clock.month_index();
        world.governance.regime_book.underground_pacts.insert(
            pact_id.clone(),
            UndergroundPact {
                pact_id,
                polity_id: polity_id.to_string(),
                leader_kind,
                member_planets: dissatisfied_planets,
                member_houses: dissatisfied_houses,
                goal,
                secrecy_bp,
                detected_by_lord: false,
                stage,
                closed_loop_checklist: checklist,
                formed_month: now_month,
                outbreak_polity_id: None,
            },
        );
    }
}

/// Budget-scaled deterministic underground pact detection when `AuditPlanet` targets a member planet.
pub fn on_audit_planet_for_pacts(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    budget: Milli,
) -> Option<String> {
    // Refresh pact linkage first in case grievances already crossed 5,200 bp before the audit!
    update_underground_pacts_for_polity(world, polity_id);

    let target_pact_id = world
        .governance
        .regime_book
        .underground_pacts
        .iter()
        .find(|(_, p)| {
            p.polity_id == polity_id
                && !p.detected_by_lord
                && matches!(
                    p.stage,
                    UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
                )
                && p.member_planets.contains(planet_id)
        })
        .map(|(id, _)| id.clone())?;

    let secrecy_bp = world.governance.regime_book.underground_pacts[&target_pact_id].secrecy_bp;
    let effective_chance_bp = pact_policy(
        world,
        json!({
            "op": "audit_detect",
            "budget_milli": budget.raw(),
            "secrecy_bp": secrecy_bp
        }),
    )
    .expect("audit detection")["effective_chance_bp"]
        .as_u64()
        .unwrap() as u16;

    let salt = fnv1a64(planet_id.as_bytes()) ^ world.clock.day;
    let mut rng = DetRng::from_parts(&world.rng_secret, "audit_pact_detect", salt);
    let roll_bp = (rng.next_u64() % 10_000) as u16;

    if roll_bp < effective_chance_bp {
        let pact = world
            .governance
            .regime_book
            .underground_pacts
            .get_mut(&target_pact_id)?;
        pact.detected_by_lord = true;
        pact.secrecy_bp = 0;
        let done = pact.closed_loop_checklist.completed_count();
        return Some(format!(
            "【密探侦破地下同盟】钦差在 {planet_id} 搜获加密串联盟书！破获地下同盟 `{}`（目标：{}，成员星 {} 颗，战备生产闭环 {done}/4 项）",
            pact.pact_id,
            pact.goal.label_zh(),
            pact.member_planets.len()
        ));
    }
    None
}

/// Pre-evaluate underground-pact detection odds at command-submission time (`queue_audit_planet`),
/// so timed audit arrival runs purely in Rust (`DailyLuaCalls == 0`).
pub fn eval_audit_pact_detection_odds(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    budget: Milli,
) -> Option<(String, u16)> {
    update_underground_pacts_for_polity(world, polity_id);
    let target_pact_id = world
        .governance
        .regime_book
        .underground_pacts
        .iter()
        .find(|(_, p)| {
            p.polity_id == polity_id
                && !p.detected_by_lord
                && matches!(
                    p.stage,
                    UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
                )
                && p.member_planets.contains(planet_id)
        })
        .map(|(id, _)| id.clone())?;
    let secrecy_bp = world.governance.regime_book.underground_pacts[&target_pact_id].secrecy_bp;
    let effective_chance_bp = pact_policy(
        world,
        json!({
            "op": "audit_detect",
            "budget_milli": budget.raw(),
            "secrecy_bp": secrecy_bp
        }),
    )
    .ok()
    .and_then(|v| v["effective_chance_bp"].as_u64())
    .unwrap_or(0) as u16;
    Some((target_pact_id, effective_chance_bp))
}

/// Pure-Rust arrival commit for timed audit underground-pact detection (`DailyLuaCalls == 0`).
pub fn commit_audit_pact_detection_no_lua(
    world: &mut WorldV2,
    planet_id: &str,
    target_pact_id: &str,
    effective_chance_bp: u16,
) -> Option<String> {
    let salt = fnv1a64(planet_id.as_bytes()) ^ world.clock.day;
    let mut rng = DetRng::from_parts(&world.rng_secret, "audit_pact_detect", salt);
    let roll_bp = (rng.next_u64() % 10_000) as u16;
    if roll_bp < effective_chance_bp {
        let pact = world
            .governance
            .regime_book
            .underground_pacts
            .get_mut(target_pact_id)?;
        if !pact.detected_by_lord {
            pact.detected_by_lord = true;
            pact.secrecy_bp = 0;
            let done = pact.closed_loop_checklist.completed_count();
            return Some(format!(
                "【密探侦破地下同盟】钦差在 {planet_id} 搜获加密串联盟书！破获地下同盟 `{}`（目标：{}，成员星 {} 颗，战备生产闭环 {done}/4 项）",
                pact.pact_id,
                pact.goal.label_zh(),
                pact.member_planets.len()
            ));
        }
    }
    None
}

fn make_domestic_market_book_from_parent(world: &WorldV2, parent_polity_id: &str) -> MarketBook {
    let mut prices = BTreeMap::new();
    let mut base_prices = BTreeMap::new();
    let mut monthly_supply = BTreeMap::new();
    let mut monthly_demand = BTreeMap::new();
    let mut last_monthly_supply = BTreeMap::new();
    let mut last_monthly_demand = BTreeMap::new();
    let mut price_history = BTreeMap::new();

    let parent_book = world.markets.domestic.get(parent_polity_id);
    for key in crate::v2::vic3_economy::commodity_ids_with_data(world.data()) {
        let base_price = world
            .markets
            .international
            .base_prices
            .get(&key)
            .copied()
            .unwrap_or_else(|| {
                crate::v2::vic3_economy::default_base_price_with_data(world.data(), &key)
            });
        let cur_price = parent_book
            .and_then(|b| b.prices.get(&key).copied())
            .unwrap_or(base_price);
        prices.insert(key.clone(), cur_price);
        base_prices.insert(key.clone(), base_price);
        monthly_supply.insert(key.clone(), Milli::ZERO);
        monthly_demand.insert(key.clone(), Milli::ZERO);
        last_monthly_supply.insert(key.clone(), Milli::ZERO);
        last_monthly_demand.insert(key.clone(), Milli::ZERO);
        price_history.insert(key, vec![cur_price]);
    }
    MarketBook {
        prices,
        base_prices,
        monthly_supply,
        monthly_demand,
        last_monthly_supply,
        last_monthly_demand,
        price_history,
    }
}

/// Trigger any `ClosedLoopReady` underground pacts for `polity_id`.
/// - `PactWarGoal::Secession`: executes Trajectory A (`execute_pact_secession`), spawning a full
///   independent sovereign `Polity` with 0 SFC drift and 0 natural-person drift.
/// - `PactWarGoal::Usurpation`:
///   - If coalition combat power exceeds loyalist capital garrison power (or capital ring is
///     undefended), executes immediate coalition coup (`execute_usurpation_regime_transition`);
///   - Otherwise launches an armed civil-war provisional faction marching on the capital,
///     which triggers `execute_usurpation_regime_transition` upon capturing `capital_system_id`!
pub fn trigger_ready_underground_pacts(
    world: &mut WorldV2,
    polity_id: &str,
) -> Result<Vec<String>, CoreError> {
    trigger_ready_underground_pacts_with_rules(world, polity_id, None)
}

fn trigger_ready_underground_pacts_with_rules(
    world: &mut WorldV2,
    polity_id: &str,
    cached_mob_rules: Option<&Value>,
) -> Result<Vec<String>, CoreError> {
    let ready_ids: Vec<String> = world
        .governance
        .regime_book
        .underground_pacts
        .iter()
        .filter(|(_, p)| {
            p.polity_id == polity_id && p.stage == UndergroundPactStage::ClosedLoopReady
        })
        .map(|(id, _)| id.clone())
        .collect();

    if ready_ids.is_empty() {
        return Ok(Vec::new());
    }
    let owned_rules;
    let rules = match cached_mob_rules {
        Some(r) => r,
        None => {
            owned_rules = pact_policy(world, json!({ "op": "mobilization" }))?;
            &owned_rules
        }
    };
    let cooldown = rules["post_secession_cooldown_months"].as_u64().unwrap() as u32;
    let min_members = world
        .data()
        .world_systems
        .rebellion_parliament
        .rebellion_min_members
        .max(1);
    let swarm_brood_active = matches!(
        world.governance.void_swarm.stage,
        crate::v2::void_swarm::VoidSwarmStage::SubspaceTremors
            | crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
    );
    let now_month = world.clock.month_index();
    let mut notes = Vec::new();
    for pact_id in ready_ids {
        // Re-verify all 4 pillars right before outbreak!
        let (planets, houses, goal, leader_kind) = {
            let p = &world.governance.regime_book.underground_pacts[&pact_id];
            (
                p.member_planets.clone(),
                p.member_houses.clone(),
                p.goal,
                p.leader_kind.clone(),
            )
        };
        if planets.len() < min_members {
            if let Some(p) = world
                .governance
                .regime_book
                .underground_pacts
                .get_mut(&pact_id)
            {
                p.stage = UndergroundPactStage::Dismantled;
            }
            continue;
        }
        let status = evaluate_closed_loop_status(world, polity_id, &planets, &houses);
        if !status.is_complete() {
            if let Some(p) = world
                .governance
                .regime_book
                .underground_pacts
                .get_mut(&pact_id)
            {
                p.stage = UndergroundPactStage::Forming;
                p.closed_loop_checklist = status;
            }
            continue;
        }

        let is_ai_feudal = world
            .polities
            .get(polity_id)
            .is_some_and(|p| matches!(p.controller, ControllerKind::Ai { .. }))
            && polity_regime(world, polity_id) == RegimeKind::FeudalEmpire;
        let op_planet_count = world
            .galaxy
            .planets
            .values()
            .filter(|p| {
                p.owner_polity.as_deref() == Some(polity_id)
                    && p.stage == ColonizationStage::Operational
            })
            .count();
        let secession_cooldown_active = world
            .governance
            .regime_book
            .polities
            .get(polity_id)
            .and_then(|st| st.last_secession_month)
            .is_some_and(|last_m| now_month < last_m.saturating_add(cooldown));
        let coup_reorg_months = regime_rules(world)
            .get("magnate_turmoil")
            .and_then(|m| m.get("coup_reorg_min_months"))
            .and_then(Value::as_u64)
            .unwrap_or(12) as u32;
        let coup_reorg_active = world
            .governance
            .regime_book
            .polities
            .get(polity_id)
            .and_then(|st| st.last_coup_month)
            .is_some_and(|last_m| now_month < last_m.saturating_add(coup_reorg_months));
        let living_human_polities = world
            .polities
            .iter()
            .filter(|(pid, p)| {
                !p.defeated
                    && !crate::v2::wild_factions::is_non_civilized_polity(pid)
                    && !world
                        .governance
                        .regime_book
                        .active_civil_wars
                        .contains_key(*pid)
            })
            .count();

        let (capital_ships, coalition_ships) =
            capital_and_coalition_ships(world, polity_id, &planets, &houses);
        let outbreak = pact_policy(
            world,
            json!({
                "op": "outbreak",
                "is_secession": goal == PactWarGoal::Secession,
                "ai_governor_pact": is_ai_feudal && matches!(leader_kind, PactLeaderKind::GovernorCoalition(_)),
                "swarm_active": swarm_brood_active,
                "cooldown_active": secession_cooldown_active,
                "coup_reorg_active": coup_reorg_active,
                "total_op_planets": op_planet_count,
                "living_human_polities": living_human_polities,
                "member_count": planets.len(),
                "capital_ships": capital_ships,
                "coalition_ships": coalition_ships
            }),
        )?;
        match outbreak["action"].as_str() {
            Some("transition") => {
                if let Some(pact) = world
                    .governance
                    .regime_book
                    .underground_pacts
                    .get_mut(&pact_id)
                {
                    pact.stage = UndergroundPactStage::Triggered;
                    pact.detected_by_lord = true;
                    pact.secrecy_bp = 0;
                }
                notes.push(execute_usurpation_regime_transition_with_allies(
                    world,
                    polity_id,
                    &leader_kind,
                    None,
                    &houses,
                )?);
            }
            Some("secede") => {
                notes.push(execute_pact_secession(world, polity_id, &pact_id, false)?)
            }
            Some("civil_war") => {
                notes.push(execute_pact_secession(world, polity_id, &pact_id, true)?)
            }
            Some("defer") => continue,
            _ => return Err(CoreError::InvalidAction("无效的地下同盟决策".into())),
        }
    }
    Ok(notes)
}

fn capital_and_coalition_ships(
    world: &WorldV2,
    polity_id: &str,
    member_planets: &BTreeSet<PlanetId>,
    member_houses: &BTreeSet<HouseId>,
) -> (Vec<[i64; 2]>, Vec<[i64; 2]>) {
    let Some(pol) = world.polities.get(polity_id) else {
        return (Vec::new(), Vec::new());
    };
    let cap_sys = &pol.capital_system_id;
    let member_systems: BTreeSet<String> = member_planets
        .iter()
        .filter_map(|pid| world.galaxy.planets.get(pid).map(|p| p.system_id.clone()))
        .collect();

    let mut capital = Vec::new();
    let mut coalition = Vec::new();
    for flt in pol.fleets.values() {
        let is_coalition = if let Some(ref hid) = flt.owner_house {
            member_houses.contains(hid)
        } else {
            flt.system_id != *cap_sys && member_systems.contains(&flt.system_id)
        };
        let ships = if is_coalition {
            &mut coalition
        } else if flt.system_id == *cap_sys {
            &mut capital
        } else {
            continue;
        };
        ships.extend(flt.ship_ids.iter().filter_map(|id| {
            let ship = world.assets.ships.get(id)?;
            (ship.crew_assigned >= ship.specs.crew_min)
                .then_some([ship.hp_milli, ship.specs.firepower_milli])
        }));
    }
    (capital, coalition)
}

/// Trajectory A (`Secession` = `裂土独立`, or `is_civil_war_march = true` provisional rebel polity):
/// Splits off `member_planets` into a brand-new `PolityState` in `world.polities` with 0 mCr SFC
/// drift and 0 natural-person drift!
pub fn execute_pact_secession(
    world: &mut WorldV2,
    parent_polity_id: &str,
    pact_id: &str,
    is_civil_war_march: bool,
) -> Result<String, CoreError> {
    reconcile_or_migrate_ship_cohorts(world);

    let pact = world
        .governance
        .regime_book
        .underground_pacts
        .get(pact_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到地下同盟: {pact_id}")))?;

    let parent_cap_planet = world
        .polities
        .get(parent_polity_id)
        .map(|p| p.capital_planet_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到宗主政权: {parent_polity_id}")))?;
    let parent_cap_sys = world.polities[parent_polity_id].capital_system_id.clone();
    let parent_name = world.polities[parent_polity_id].name.clone();

    let seceding_planets: BTreeSet<PlanetId> = pact
        .member_planets
        .iter()
        .filter(|pid| {
            *pid != &parent_cap_planet
                && world.galaxy.planets.get(*pid).is_some_and(|pl| {
                    pl.owner_polity.as_deref() == Some(parent_polity_id)
                        && pl.system_id != parent_cap_sys
                })
        })
        .cloned()
        .collect();

    if seceding_planets.is_empty() {
        return Err(CoreError::InvalidAction(
            "独立同盟缺少可脱离的非首都成员星系".into(),
        ));
    }

    // Choose new capital planet (largest population among seceding_planets, tie-break by ID).
    let new_cap_planet_id = seceding_planets
        .iter()
        .max_by(|a, b| {
            let pa = world
                .galaxy
                .planets
                .get(*a)
                .map(|p| p.population)
                .unwrap_or(0);
            let pb = world
                .galaxy
                .planets
                .get(*b)
                .map(|p| p.population)
                .unwrap_or(0);
            pa.cmp(&pb).then_with(|| b.cmp(a))
        })
        .unwrap()
        .clone();
    let new_cap_sys_id = world.galaxy.planets[&new_cap_planet_id].system_id.clone();
    let new_cap_planet_name = world.galaxy.planets[&new_cap_planet_id].name.clone();

    let new_polity_id = world.ids.alloc("polity");
    let (new_polity_name, new_regime, new_dynasty_name, leader_house_name_opt) =
        match &pact.leader_kind {
            PactLeaderKind::NobleLeader(hid) => {
                let hname = world
                    .governance
                    .houses
                    .get(hid)
                    .map(|h| h.name.clone())
                    .unwrap_or_else(|| new_cap_planet_name.clone());
                let suffix = if is_civil_war_march {
                    "讨逆军政府"
                } else {
                    "独立王国"
                };
                (
                    format!("{hname}{suffix}"),
                    RegimeKind::FeudalEmpire,
                    format!("{hname}王室"),
                    Some(hname),
                )
            }
            PactLeaderKind::GovernorCoalition(_) => {
                let suffix = if is_civil_war_march {
                    "护宪联省军"
                } else {
                    "自由共和邦联"
                };
                (
                    format!("{new_cap_planet_name}{suffix}"),
                    RegimeKind::ParliamentaryRepublic,
                    format!("{new_cap_planet_name}共和内阁"),
                    None,
                )
            }
        };

    // Compute population share of seceding planets vs parent polity total population for proportional SFC transfers.
    let mut parent_total_pop: i128 = 0;
    let mut seceding_pop: i128 = 0;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() == Some(parent_polity_id)
            && pl.stage == ColonizationStage::Operational
        {
            let p = pl.population.max(1) as i128;
            parent_total_pop += p;
            if seceding_planets.contains(&pl.id) {
                seceding_pop += p;
            }
        }
    }
    let split = pact_policy(
        world,
        json!({
            "op": "secession",
            "parent_pop": parent_total_pop as i64,
            "seceding_pop": seceding_pop as i64
        }),
    )?;
    let pop_share_bp = split["pop_share_bp"].as_i64().unwrap();

    // 1. SFC Ledger Transfers (`0` External flow!):
    //    - Proportional Households wealth split (`Households(parent) -> Households(new)`)
    //    - Proportional DomesticCorpPool working capital (`DomesticCorpPool(parent) -> DomesticCorpPool(new)`)
    //    - Local provincial treasuries (`LocalAdmin(pl_id) -> Polity(new)` / retained) + modest seized local tax chest
    let parent_hh_bal = world
        .ledger
        .balance(&AccountId::Households(parent_polity_id.to_string()));
    let hh_transfer = parent_hh_bal.mul_bp_floor(pop_share_bp);
    if hh_transfer.raw() > 0 {
        world.ledger.transfer(
            AccountId::Households(parent_polity_id.to_string()),
            AccountId::Households(new_polity_id.clone()),
            hh_transfer,
            format!("裂土独立人口家计财富随迁 ({new_polity_name})"),
            None,
        )?;
    }

    let parent_dcp_bal = world
        .ledger
        .balance(&AccountId::DomesticCorpPool(parent_polity_id.to_string()));
    let dcp_transfer = parent_dcp_bal.mul_bp_floor(pop_share_bp);
    if dcp_transfer.raw() > 0 {
        world.ledger.transfer(
            AccountId::DomesticCorpPool(parent_polity_id.to_string()),
            AccountId::DomesticCorpPool(new_polity_id.clone()),
            dcp_transfer,
            format!("裂土独立属地工商流动资金划转 ({new_polity_name})"),
            None,
        )?;
    }

    // Intercepted local tax chest in transit (`Polity(parent) -> Polity(new)`, capped at 25% of pop_share)
    let parent_pol_bal = world
        .ledger
        .balance(&AccountId::Polity(parent_polity_id.to_string()));
    let pol_seized = parent_pol_bal.mul_bp_floor(split["treasury_bp"].as_i64().unwrap());
    if pol_seized.raw() > 0 {
        world.ledger.transfer(
            AccountId::Polity(parent_polity_id.to_string()),
            AccountId::Polity(new_polity_id.clone()),
            pol_seized,
            format!("独立同盟截留地方上解税银充作开国国库 ({new_polity_name})"),
            None,
        )?;
    }

    // Also sweep 40% of seceding planets' `LocalAdmin` war chest into `AccountId::Polity(new_polity_id)`.
    for pl_id in &seceding_planets {
        let local_acc = AccountId::LocalAdmin(pl_id.clone());
        let lbal = world.ledger.balance(&local_acc);
        let contrib = lbal.mul_bp_floor(split["local_bp"].as_i64().unwrap());
        if contrib.raw() > 0 {
            world.ledger.transfer(
                local_acc,
                AccountId::Polity(new_polity_id.clone()),
                contrib,
                format!("成员星 {pl_id} 认缴独立盟约军费"),
                None,
            )?;
        }
    }

    // 2. Transfer Star Systems & Planets + `PlanetPopPool`s (100% Natural-Person Conservation!).
    let mut seceding_systems: BTreeSet<String> = BTreeSet::new();
    for pl_id in &seceding_planets {
        if let Some(pl) = world.galaxy.planets.get_mut(pl_id) {
            pl.owner_polity = Some(new_polity_id.clone());
            seceding_systems.insert(pl.system_id.clone());
        }
    }
    for sys_id in &seceding_systems {
        // Transfer system ownership if all operational planets in that system now belong to `new_polity_id`.
        let all_new = world.galaxy.systems.get(sys_id).is_some_and(|sys| {
            sys.planet_ids.iter().all(|pid| {
                world.galaxy.planets.get(pid).is_none_or(|p| {
                    p.stage != ColonizationStage::Operational
                        || p.owner_polity.as_deref() == Some(new_polity_id.as_str())
                })
            })
        });
        if all_new {
            if let Some(sys) = world.galaxy.systems.get_mut(sys_id) {
                sys.owner_polity = Some(new_polity_id.clone());
                sys.occupied_by = None;
                sys.surveyed_by.insert(new_polity_id.clone());
            }
        }
    }

    let mut new_pop_pools = BTreeMap::new();
    let mut new_fiscal = Vic3FiscalPolicy::from_data(world.data());
    if let Some(parent_pol) = world.polities.get_mut(parent_polity_id) {
        for pl_id in &seceding_planets {
            if let Some(pool) = parent_pol.pop_pools.remove(pl_id) {
                new_pop_pools.insert(pl_id.clone(), pool);
            }
            parent_pol.fiscal.planet_routing.remove(pl_id);
            new_fiscal.planet_routing.insert(
                pl_id.clone(),
                PlanetaryResourceRouting {
                    depot_system_id: new_cap_sys_id.clone(),
                    store_depot_bp: 0,
                    sell_domestic_bp: 10_000,
                    export_intl_bp: 0,
                },
            );
        }
    }

    // 3. Re-home `NobleHouse`s and `Governor`s on `seceding_planets` to `new_polity_id`,
    //    and promote `new_cap_planet_id` cleanly.
    let mut transferred_houses: BTreeSet<HouseId> = BTreeSet::new();
    for (hid, house) in world.governance.houses.iter_mut() {
        if seceding_planets.contains(&house.planet_id) {
            house.polity_id = new_polity_id.clone();
            house.stance = HouseStance::Loyal;
            house.loyalty_bp = split["loyalty_bp"].as_i64().unwrap() as i32;
            transferred_houses.insert(hid.clone());
        }
    }
    for gov in world.governance.governors.values_mut() {
        if seceding_planets.contains(&gov.planet_id) {
            gov.polity_id = new_polity_id.clone();
            gov.loyalty_bp = split["loyalty_bp"].as_i64().unwrap() as i32;
        }
    }
    for yard in world.contracts.regional_shipyards.yards.values_mut() {
        if seceding_planets.contains(&yard.planet_id) {
            yard.polity_id = new_polity_id.clone();
        }
    }

    // 4. Transfer Fleets & Ships stationed in `seceding_systems` or owned by `transferred_houses`,
    //    PLUS local `Market` / `Polity` stocks in `seceding_systems`!
    let mut new_fleets: BTreeMap<String, FleetV2> = BTreeMap::new();
    if let Some(parent_pol) = world.polities.get_mut(parent_polity_id) {
        let move_fids: Vec<String> = parent_pol
            .fleets
            .iter()
            .filter(|(_, flt)| {
                if let Some(ref hid) = flt.owner_house {
                    transferred_houses.contains(hid)
                } else {
                    flt.system_id != parent_cap_sys && seceding_systems.contains(&flt.system_id)
                }
            })
            .map(|(fid, _)| fid.clone())
            .collect();

        for fid in move_fids {
            if let Some(mut flt) = parent_pol.fleets.remove(&fid) {
                flt.owner_polity = new_polity_id.clone();
                if is_civil_war_march {
                    flt.route = vec![parent_cap_sys.clone()];
                    flt.travel_days_left = split["travel_days"].as_i64().unwrap() as u32;
                } else {
                    flt.route.clear();
                    flt.travel_days_left = 0;
                }
                for sid in &flt.ship_ids {
                    if let Some(ship) = world.assets.ships.get(sid) {
                        if ship.owner == OwnerId::Polity(parent_polity_id.to_string()) {
                            world
                                .assets
                                .transfer_ship_owner(sid, OwnerId::Polity(new_polity_id.clone()))?;
                        }
                    }
                }
                new_fleets.insert(fid, flt);
            }
        }
    }
    let new_pol_owner = OwnerId::Polity(new_polity_id.clone());
    for flt in new_fleets.values() {
        for sid in &flt.ship_ids {
            crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                world,
                sid,
                &new_pol_owner,
            );
        }
    }

    // Transfer domestic market & polity depot stocks located inside `seceding_systems`.
    let stock_moves: Vec<(OwnerId, LocationId, ItemKey, Milli, OwnerId)> = world
        .assets
        .stocks
        .iter()
        .filter_map(|(k, &qty)| {
            if k.lien.is_some() || qty.raw() <= 0 {
                return None;
            }
            let in_sec_sys = match &k.location {
                LocationId::System(sid) | LocationId::Depot(sid) => seceding_systems.contains(sid),
                _ => false,
            };
            if !in_sec_sys {
                return None;
            }
            if k.owner == OwnerId::Market(parent_polity_id.to_string()) {
                Some((
                    k.owner.clone(),
                    k.location.clone(),
                    k.item.clone(),
                    qty,
                    OwnerId::Market(new_polity_id.clone()),
                ))
            } else if k.owner == OwnerId::Polity(parent_polity_id.to_string()) {
                Some((
                    k.owner.clone(),
                    k.location.clone(),
                    k.item.clone(),
                    qty,
                    OwnerId::Polity(new_polity_id.clone()),
                ))
            } else {
                None
            }
        })
        .collect();

    for (from_owner, loc, item, qty, to_owner) in stock_moves {
        world.assets.transfer_stock(
            &from_owner,
            &loc,
            None,
            to_owner,
            loc.clone(),
            None,
            &item,
            qty,
        )?;
    }

    // 5. Initialize `MarketBook`, pairwise `DiplomaticState` (`War` with parent empire!), and insert `PolityState`!
    let dom_book = make_domestic_market_book_from_parent(world, parent_polity_id);
    world
        .markets
        .domestic
        .insert(new_polity_id.clone(), dom_book);

    let existing_polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    let mut new_diplomacy = BTreeMap::new();
    for other_id in &existing_polity_ids {
        let rel = if other_id == parent_polity_id {
            DiplomaticState::War { war_score_bp: 0 }
        } else {
            DiplomaticState::Peace
        };
        new_diplomacy.insert(other_id.clone(), rel);
        if let Some(other_pol) = world.polities.get_mut(other_id) {
            other_pol.diplomacy.insert(new_polity_id.clone(), rel);
        }
    }

    let mut original_borders = BTreeMap::new();
    for sys in world.galaxy.systems.values() {
        if let Some(ref own) = sys.owner_polity {
            if own == parent_polity_id || own == &new_polity_id {
                original_borders.insert(sys.id.clone(), own.clone());
            }
        }
    }
    let war_key = if new_polity_id.as_str() < parent_polity_id {
        format!("{new_polity_id}:{parent_polity_id}")
    } else {
        format!("{parent_polity_id}:{new_polity_id}")
    };
    world.ledger.wars.insert(
        war_key,
        WarRecord {
            initiator: new_polity_id.clone(),
            defender: parent_polity_id.to_string(),
            start_day: world.clock.day,
            original_borders,
            initiator_goal: if is_civil_war_march {
                WarGoal::Annex
            } else {
                WarGoal::DefeatInvader
            },
            defender_goal: WarGoal::Annex,
            initiator_goal_switched: false,
            defender_goal_switched: false,
            defender_homeland_invaded: false,
            defender_counter_offensive: false,
            last_safety_restored_day: None,
        },
    );

    world.polities.insert(
        new_polity_id.clone(),
        PolityState {
            id: new_polity_id.clone(),
            name: new_polity_name.clone(),
            color: "#f97316".to_string(),
            is_player_lord: false,
            controller: ControllerKind::Ai {
                profile: "rival_empire".into(),
            },
            capital_system_id: new_cap_sys_id,
            capital_planet_id: new_cap_planet_id,
            war_bonds_issued: Milli::ZERO,
            war_bond_cap: Milli::from_int(split["war_bond_cap_cr"].as_i64().unwrap()),
            fiscal: new_fiscal,
            diplomacy: new_diplomacy,
            pop_pools: new_pop_pools,
            fleets: new_fleets,
            last_monthly_tax_revenue: Milli::ZERO,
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

    // Initialize regime of the newly born breakaway polity & record 48-month post-secession cooldown!
    let secession_month = world.clock.month_index();
    if new_regime == RegimeKind::ParliamentaryRepublic && !is_civil_war_march {
        transition_polity_to_parliamentary_republic(
            world,
            &new_polity_id,
            "独立建国制宪议会确立议会共和制",
        )?;
    } else {
        let parliament = ParliamentState::with_data(world.data());
        world.governance.regime_book.polities.insert(
            new_polity_id.clone(),
            PolityRegimeState {
                regime: RegimeKind::FeudalEmpire,
                dynasty_name: new_dynasty_name,
                legitimacy_crisis: false,
                transition_count: 1,
                last_transition_summary_zh: "裂土自立开国".to_string(),
                parliament,
                last_secession_month: Some(secession_month),
                turmoil_stage: "stable".to_string(),
                puppet_monarch_active: false,
                regent_house_id: None,
                regent_house_name: None,
                regent_ally_houses: BTreeSet::new(),
                turmoil_coup_count: 0,
                purged_houses_count: 0,
                strongman_consolidations: 0,
                last_coup_month: None,
            },
        );
    }
    ensure_polity_regime_initialized(world, parent_polity_id);
    if let Some(parent_st) = world
        .governance
        .regime_book
        .polities
        .get_mut(parent_polity_id)
    {
        parent_st.last_secession_month = Some(secession_month);
    }
    if let Some(child_st) = world
        .governance
        .regime_book
        .polities
        .get_mut(&new_polity_id)
    {
        child_st.last_secession_month = Some(secession_month);
    }

    if is_civil_war_march {
        world.governance.regime_book.active_civil_wars.insert(
            new_polity_id.clone(),
            ActiveCivilWarRecord {
                rebel_polity_id: new_polity_id.clone(),
                parent_polity_id: parent_polity_id.to_string(),
                pact_id: pact_id.to_string(),
                leader_kind: pact.leader_kind.clone(),
                leader_house_name: leader_house_name_opt,
                ally_houses: pact.member_houses.clone(),
                started_day: world.clock.day,
            },
        );
    }

    // Clear grievances on departed planets/houses and mark pact Triggered!
    for pl_id in &seceding_planets {
        world
            .governance
            .regime_book
            .planet_grievance_bp
            .remove(pl_id);
        world
            .governance
            .regime_book
            .planet_grievance_drivers
            .remove(pl_id);
        world
            .governance
            .regime_book
            .shutdown_governor_shipyards
            .remove(pl_id);
    }
    for hid in &transferred_houses {
        world.governance.regime_book.house_grievance_bp.remove(hid);
        world
            .governance
            .regime_book
            .house_grievance_drivers
            .remove(hid);
    }
    if let Some(p) = world
        .governance
        .regime_book
        .underground_pacts
        .get_mut(pact_id)
    {
        p.stage = UndergroundPactStage::Triggered;
        p.detected_by_lord = true;
        p.secrecy_bp = 0;
        p.outbreak_polity_id = Some(new_polity_id.clone());
    }

    super::governance::refresh_capital_distances(world);
    world.ledger.verify_invariants()?;
    verify_all_ship_cohorts_conserved(world)?;

    if is_civil_war_march {
        Ok(format!(
            "【靖难内战爆发】地下同盟 `{pact_id}` 四维生产闭环齐备，于 {} 举兵成立「{new_polity_name}」({new_polity_id})，挥师直扑「{parent_name}」首都逼宫！",
            seceding_planets.len()
        ))
    } else {
        Ok(format!(
            "【裂土独立】边疆地下同盟 `{pact_id}` 完成原矿/精炼/船厂/军力四维闭环，携 {} 颗行星脱离「{parent_name}」，正式宣告成立独立主权国家「{new_polity_name}」({new_polity_id})！",
            seceding_planets.len()
        ))
    }
}

/// Trajectory B (`Usurpation` = `逼宫夺权`):
/// - `NobleLeader(house_id)`: Crowns the Noble leader as the new ruling dynasty (`RegimeKind::FeudalEmpire`
///   preserved, lowers noble `due_bp` concessions, `world.game_over_reason` remains `None`!).
/// - `GovernorCoalition(_)` (`Confirmed Rule 1A`): Abolishes hereditary monarchy & feudal fiefs,
///   converts remaining `FeudalFief` planets cleanly into constituent parliamentary provinces via
///   `world.ledger`, switches polity to `RegimeKind::ParliamentaryRepublic`, and keeps
///   `world.game_over_reason == None` so the human `Lord` seat continues seamlessly as `议会内阁首辅`!
pub fn execute_usurpation_regime_transition(
    world: &mut WorldV2,
    polity_id: &str,
    leader_kind: &PactLeaderKind,
    override_house_name: Option<String>,
) -> Result<String, CoreError> {
    let empty_allies = BTreeSet::new();
    execute_usurpation_regime_transition_with_allies(
        world,
        polity_id,
        leader_kind,
        override_house_name,
        &empty_allies,
    )
}

pub fn execute_usurpation_regime_transition_with_allies(
    world: &mut WorldV2,
    polity_id: &str,
    leader_kind: &PactLeaderKind,
    override_house_name: Option<String>,
    ally_houses: &BTreeSet<HouseId>,
) -> Result<String, CoreError> {
    let summary = apply_usurpation(
        world,
        polity_id,
        leader_kind,
        override_house_name,
        ally_houses,
    )?;
    if matches!(leader_kind, PactLeaderKind::GovernorCoalition(_))
        || polity_has_assembly(world, polity_id)
    {
        recompute_parliament_apportionment(world, polity_id);
    }
    Ok(summary)
}

/// Proscribe & confiscate a defeated rival noble house during Regent Terror or Strongman
/// Consolidation with 100% SFC conservation (I1–I4 account closure), compact claim forfeiture,
/// ship cohort normalization, and clean fief conversion to Crown/AppointedGov.
fn confiscate_rival_noble_house_sfc_clean(
    world: &mut WorldV2,
    polity_id: &str,
    victim_house_id: &str,
    regent_house_id: Option<&str>,
    crown_share_bp: i64,
    transition: &Value,
) -> Result<Option<(String, PlanetId)>, CoreError> {
    let Some(victim_snap) = world.governance.houses.get(victim_house_id).cloned() else {
        return Ok(None);
    };
    if victim_snap.polity_id != polity_id
        || world
            .governance
            .voyager_book
            .charters
            .contains_key(victim_house_id)
    {
        return Ok(None);
    }
    let _ = crate::v2::society::equity_registry::forfeit_beneficiary_claims(
        world,
        &crate::v2::society::CompactBeneficiary::NobleHouse {
            house_id: victim_house_id.to_string(),
        },
    );

    let victim_acc = AccountId::NobleHouse(victim_house_id.to_string());
    let bal = world.ledger.balance(&victim_acc);
    if bal.raw() > 0 {
        let to_crown = bal.mul_bp_floor(crown_share_bp.clamp(0, 10_000));
        let to_regent = bal - to_crown;
        let mut postings = Vec::new();
        if to_crown.raw() > 0 {
            postings.push(Posting {
                from: victim_acc.clone(),
                to: AccountId::Polity(polity_id.to_string()),
                amount: to_crown,
                reason: format!("权臣清算抄家充公：{} 财货收归国库", victim_snap.name),
                external_kind: None,
            });
        }
        if to_regent.raw() > 0 {
            let dst = regent_house_id
                .filter(|rid| *rid != victim_house_id && world.governance.houses.contains_key(*rid))
                .map(|rid| AccountId::NobleHouse(rid.to_string()))
                .unwrap_or_else(|| AccountId::Polity(polity_id.to_string()));
            postings.push(Posting {
                from: victim_acc.clone(),
                to: dst,
                amount: to_regent,
                reason: format!("权臣清算分赃：{} 抄没家产", victim_snap.name),
                external_kind: None,
            });
        }
        if !postings.is_empty() {
            world.ledger.commit_batch(postings)?;
        }
    }
    if world.ledger.balances.contains_key(&victim_acc) {
        world.ledger.close_account(&victim_acc)?;
    }

    let victim_owner = OwnerId::NobleHouse(victim_house_id.to_string());
    let pol_owner = OwnerId::Polity(polity_id.to_string());
    let ship_ids: Vec<String> = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == victim_owner)
        .map(|s| s.id.clone())
        .collect();
    for sid in ship_ids {
        world.assets.transfer_ship_owner(&sid, pol_owner.clone())?;
        crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(world, &sid, &pol_owner);
    }
    let stock_keys: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, _)| k.owner == victim_owner && k.lien.is_none())
        .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
        .collect();
    for (loc, item, qty) in stock_keys {
        world.assets.transfer_stock(
            &victim_owner,
            &loc,
            None,
            pol_owner.clone(),
            loc.clone(),
            None,
            &item,
            qty,
        )?;
    }
    if let Some(pol) = world.polities.get_mut(polity_id) {
        for fl in pol.fleets.values_mut() {
            if fl.owner_house.as_deref() == Some(victim_house_id) {
                fl.owner_house = None;
                fl.name = format!("收编藩镇舰队·{}", fl.id);
            }
        }
    }
    super::exchange::retire(world, victim_house_id);
    world.ledger.exchange.families.remove(victim_house_id);
    world.governance.houses.remove(victim_house_id);
    world
        .governance
        .active_house_deals
        .retain(|d| d.house_id != victim_house_id);
    world
        .governance
        .regime_book
        .house_grievance_bp
        .remove(victim_house_id);
    world
        .governance
        .regime_book
        .house_grievance_drivers
        .remove(victim_house_id);

    let holder_tag = format!("noble_house:{victim_house_id}");
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        for seat in &mut ps.charter.minister_seats {
            if seat.holder_id.as_deref() == Some(holder_tag.as_str()) {
                seat.holder_id = None;
                seat.holder_name_zh = None;
            }
        }
    }

    let cap_planet_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let now_month = world.clock.month_index();
    let pl_id = victim_snap.planet_id.clone();
    if let Some(rec) = world.governance.planets.get_mut(&pl_id) {
        if matches!(
            &rec.governance,
            PlanetGovernance::FeudalFief { house_id, .. }
                | PlanetGovernance::Revolt { house_id, .. }
                if house_id == victim_house_id
        ) {
            if pl_id == cap_planet_id {
                rec.governance = PlanetGovernance::DirectRule;
            } else {
                let gov_id = world.ids.alloc("gov");
                let pl_name = world
                    .galaxy
                    .planets
                    .get(&pl_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| pl_id.clone());
                world.governance.governors.insert(
                    gov_id.clone(),
                    Governor {
                        id: gov_id.clone(),
                        polity_id: polity_id.to_string(),
                        name: format!("{pl_name}抄没军管总督"),
                        planet_id: pl_id.clone(),
                        appointed_month: now_month,
                        term_end_month: now_month + transition["term_months"].as_i64().unwrap_or(48) as u32,
                        death_month: now_month + transition["death_months"].as_i64().unwrap_or(240) as u32,
                        greed_bp: transition["greed_bp"].as_i64().unwrap_or(750) as u16,
                        ability_bp: transition["ability_bp"].as_i64().unwrap_or(6800) as u16,
                        loyalty_bp: transition["loyalty_bp"].as_i64().unwrap_or(8200) as i32,
                        proven_illicit: Milli::ZERO,
                        cumulative_skim: Milli::ZERO,
                        last_month_skim: Milli::ZERO,
                        audited_reveal_month: None,
                    },
                );
                rec.governance = PlanetGovernance::AppointedGov {
                    gov_id,
                    salary: Milli::from_int(transition["salary_cr"].as_i64().unwrap_or(35)),
                    local_retention_bp: transition["retention_reset_bp"].as_i64().unwrap_or(2800) as u16,
                };
                rec.turnover_penalty_months = 0;
            }
        }
    }

    Ok(Some((victim_snap.name, pl_id)))
}

fn apply_usurpation(
    world: &mut WorldV2,
    polity_id: &str,
    leader_kind: &PactLeaderKind,
    override_house_name: Option<String>,
    ally_houses: &BTreeSet<HouseId>,
) -> Result<String, CoreError> {
    apply_usurpation_inner(world, polity_id, leader_kind, override_house_name, ally_houses, true)
}

fn evaluate_noble_coup_outcome_baked(
    world: &WorldV2,
    rival_payload: &[serde_json::Value],
    prior_coups: u16,
    gov_cnt: usize,
    treasury_milli: i64,
    cap_pow: i64,
    coal_pow: i64,
    lit_bp: i64,
) -> serde_json::Value {
    let mt = world
        .luts()
        .rule_at("/rebellion_daily/magnate_turmoil");
    let mt_i64 = |k: &str, d: i64| -> i64 {
        mt.and_then(|v| v.get(k))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(d)
    };
    let rival_cnt = rival_payload.len() as i64;
    let prior = i64::from(prior_coups);
    let govs = gov_cnt as i64;
    let treas_cr = treasury_milli / 1_000;
    let cap_p = cap_pow.max(1);

    let min_rivals = mt_i64("kingmaker_min_rival_houses", 1);
    let terror_coups = mt_i64("terror_min_prior_coups", 1);
    let terror_rivals = mt_i64("terror_min_rival_houses", 2);
    let low_treas = mt_i64("terror_low_treasury_cr", 1200);
    let sm_min_coups = mt_i64("strongman_min_coups", 3);
    let sm_max_rivals = mt_i64("strongman_max_rival_houses", 1);
    let sm_ratio_bp = mt_i64("strongman_fleet_ratio_bp", 15_000);
    let sm_const_lit = mt_i64("strongman_constitutional_min_lit_bp", 5500);
    let sm_const_govs = mt_i64("strongman_constitutional_min_govs", 2);

    let mut purge_hid = String::new();
    let mut best_cash = -1i64;
    for rv in rival_payload {
        if rv.get("has_voyager").and_then(serde_json::Value::as_bool) != Some(true) {
            let c = rv
                .get("cash_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let hid = rv
                .get("house_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if purge_hid.is_empty() || c > best_cash || (c == best_cash && hid < purge_hid.as_str())
            {
                best_cash = c;
                purge_hid = hid.to_string();
            }
        }
    }

    let strongman_ready = (prior >= sm_min_coups
        && (rival_cnt <= sm_max_rivals
            || (i128::from(coal_pow) * 10_000 >= i128::from(cap_p) * i128::from(sm_ratio_bp))))
        || (prior >= 2 && rival_cnt == 0);

    let (
        mode,
        next_stage,
        puppet_active,
        set_crisis,
        hike_poll_high,
        reset_poll_medium,
        calm_governors,
        strongman_charter,
        do_purge_hid,
    ) = if strongman_ready {
        let ch = if lit_bp >= sm_const_lit && govs >= sm_const_govs {
            "constitutional_bicameral"
        } else {
            "crown_responsible_cabinet"
        };
        (
            "strongman_consolidation",
            "consolidated",
            false,
            false,
            false,
            true,
            true,
            ch,
            purge_hid,
        )
    } else if rival_cnt >= min_rivals {
        if prior >= terror_coups || rival_cnt >= terror_rivals || treas_cr < low_treas {
            (
                "puppet_regent_terror",
                "regent_terror",
                true,
                true,
                treas_cr < low_treas,
                false,
                false,
                "",
                purge_hid,
            )
        } else {
            (
                "puppet_regent_oligarchy",
                "puppet_regency",
                true,
                false,
                false,
                false,
                false,
                "",
                String::new(),
            )
        }
    } else {
        (
            "dynastic_replacement",
            "stable",
            false,
            false,
            false,
            true,
            true,
            "",
            String::new(),
        )
    };

    let is_terror = mode == "puppet_regent_terror";
    json!({
        "mode": mode,
        "next_turmoil_stage": next_stage,
        "puppet_monarch_active": puppet_active,
        "legitimacy_crisis": set_crisis,
        "hike_poll_high": hike_poll_high,
        "reset_poll_medium": reset_poll_medium,
        "calm_governors": calm_governors,
        "purge_house_id": do_purge_hid,
        "strongman_charter": strongman_charter,
        "ally_due_cut_bp": mt_i64("ally_due_cut_bp", 800),
        "ally_min_due_bp": mt_i64("ally_min_due_bp", 1200),
        "ally_loyalty_bp": mt_i64("ally_loyalty_bp", 8800),
        "ally_grievance_bp": mt_i64("ally_grievance_bp", 400),
        "rival_due_hike_bp": mt_i64("rival_due_hike_bp", 600),
        "rival_max_due_bp": mt_i64("rival_max_due_bp", 4800),
        "rival_grievance_add_bp": if is_terror {
            mt_i64("rival_terror_grievance_add_bp", 1400)
        } else {
            mt_i64("rival_puppet_grievance_add_bp", 500)
        },
        "terror_gov_retention_cut_bp": if is_terror { mt_i64("terror_gov_retention_cut_bp", 500) } else { 0 },
        "terror_gov_min_retention_bp": mt_i64("terror_gov_min_retention_bp", 1200),
        "terror_gov_grievance_add_bp": if is_terror { mt_i64("terror_gov_grievance_add_bp", 900) } else { 0 },
        "confiscate_crown_share_bp": mt_i64("confiscate_crown_share_bp", 6000),
        "coup_reorg_min_months": mt_i64("coup_reorg_min_months", 12),
    })
}

fn apply_usurpation_inner(
    world: &mut WorldV2,
    polity_id: &str,
    leader_kind: &PactLeaderKind,
    override_house_name: Option<String>,
    ally_houses: &BTreeSet<HouseId>,
    allow_live_lua: bool,
) -> Result<String, CoreError> {
    let transition = world
        .luts()
        .rule_at("/rebellion_daily/transition")
        .unwrap()
        .clone();
    ensure_polity_regime_initialized(world, polity_id);

    match leader_kind {
        PactLeaderKind::NobleLeader(house_id) => {
            let house_name = override_house_name
                .or_else(|| {
                    world
                        .governance
                        .houses
                        .get(house_id)
                        .map(|h| h.name.clone())
                })
                .unwrap_or_else(|| "新朝藩王".to_string());
            let mut allies: BTreeSet<HouseId> = ally_houses.clone();
            if world.governance.houses.contains_key(house_id) {
                allies.insert(house_id.clone());
            }

            let mut rival_payload = Vec::new();
            for h in world.governance.houses.values() {
                if h.polity_id == polity_id && !allies.contains(&h.id) {
                    let cash = world
                        .ledger
                        .balance(&AccountId::NobleHouse(h.id.clone()))
                        .raw();
                    let has_voy = world.governance.voyager_book.charters.contains_key(&h.id);
                    rival_payload.push(json!({
                        "house_id": h.id,
                        "planet_id": h.planet_id,
                        "cash_milli": cash,
                        "has_voyager": has_voy,
                    }));
                }
            }
            let gov_cnt = world
                .governance
                .planets
                .iter()
                .filter(|(pl_id, rec)| {
                    matches!(rec.governance, PlanetGovernance::AppointedGov { .. })
                        && world
                            .galaxy
                            .planets
                            .get(*pl_id)
                            .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id))
                })
                .count();
            let prior_coups = world
                .governance
                .regime_book
                .polities
                .get(polity_id)
                .map(|s| s.turmoil_coup_count)
                .unwrap_or(0);
            let treasury_milli = world
                .ledger
                .balance(&AccountId::Polity(polity_id.to_string()))
                .raw();
            let mut tot_civ = 0i64;
            let mut tot_lit = 0i64;
            for pl in world.galaxy.planets.values() {
                if pl.stage == ColonizationStage::Operational
                    && pl.owner_polity.as_deref() == Some(polity_id)
                {
                    if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
                        tot_civ += sv.total();
                        tot_lit += sv.literate + sv.skilled + sv.researcher;
                    }
                }
            }
            let lit_bp = if tot_civ > 0 {
                ((i128::from(tot_lit) * 10_000) / i128::from(tot_civ)).clamp(0, 10_000) as i64
            } else {
                3_000
            };
            let cap_sys = world
                .polities
                .get(polity_id)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_default();
            let mut cap_pow = 0i64;
            let mut coal_pow = 0i64;
            if let Some(pol) = world.polities.get(polity_id) {
                for fl in pol.fleets.values() {
                    let fp: i64 = fl
                        .ship_ids
                        .iter()
                        .filter_map(|sid| world.assets.ships.get(sid))
                        .map(|s| s.hp_milli / 1_000 + s.specs.firepower_milli / 100)
                        .sum();
                    if fl.owner_house.as_ref().is_some_and(|h| allies.contains(h)) {
                        coal_pow += fp;
                    } else if fl.system_id == cap_sys {
                        cap_pow += fp;
                    }
                }
            }

            let eval = if allow_live_lua {
                eval_world_lua_policy(
                    world,
                    "world/parliament_rebellion.lua",
                    "evaluate_noble_coup_outcome",
                    &json!({
                        "rival_houses": rival_payload,
                        "current_turmoil_coups": prior_coups,
                        "governor_count": gov_cnt,
                        "treasury_milli": treasury_milli,
                        "capital_power": cap_pow,
                        "coalition_power": coal_pow,
                        "literate_plus_bp": lit_bp,
                    }),
                )?
            } else {
                evaluate_noble_coup_outcome_baked(
                    world,
                    &rival_payload,
                    prior_coups,
                    gov_cnt,
                    treasury_milli,
                    cap_pow,
                    coal_pow,
                    lit_bp,
                )
            };

            let mode = eval["mode"].as_str().unwrap_or("dynastic_replacement");
            let next_stage = eval["next_turmoil_stage"].as_str().unwrap_or("stable");
            let puppet_active = eval["puppet_monarch_active"].as_bool().unwrap_or(false);
            let set_crisis = eval["legitimacy_crisis"].as_bool().unwrap_or(false);
            let hike_poll_high = eval["hike_poll_high"].as_bool().unwrap_or(false);
            let reset_poll_med = eval["reset_poll_medium"].as_bool().unwrap_or(false);
            let calm_governors = eval["calm_governors"].as_bool().unwrap_or(false);
            let purge_hid = eval["purge_house_id"].as_str().unwrap_or("").to_string();
            let strongman_charter = eval["strongman_charter"].as_str().unwrap_or("").to_string();
            let ally_due_cut = eval["ally_due_cut_bp"].as_u64().unwrap_or(800) as u16;
            let ally_min_due = eval["ally_min_due_bp"].as_u64().unwrap_or(1200) as u16;
            let ally_loyalty = eval["ally_loyalty_bp"].as_i64().unwrap_or(8800) as i32;
            let ally_griev = eval["ally_grievance_bp"].as_u64().unwrap_or(400) as u16;
            let rival_due_hike = eval["rival_due_hike_bp"].as_u64().unwrap_or(600) as u16;
            let rival_max_due = eval["rival_max_due_bp"].as_u64().unwrap_or(4800) as u16;
            let rival_griev_add = eval["rival_grievance_add_bp"].as_i64().unwrap_or(0) as i32;
            let gov_ret_cut = eval["terror_gov_retention_cut_bp"].as_u64().unwrap_or(0) as u16;
            let gov_ret_min = eval["terror_gov_min_retention_bp"].as_u64().unwrap_or(1200) as u16;
            let gov_griev_add = eval["terror_gov_grievance_add_bp"].as_i64().unwrap_or(0) as i32;
            let crown_share_bp = eval["confiscate_crown_share_bp"].as_i64().unwrap_or(6000);
            let calm_planet_g = transition["grievance_bp"].as_u64().unwrap_or(600) as u16;

            let mut purged_name_opt: Option<String> = None;
            let mut confiscated_garrison_planet: Option<PlanetId> = None;
            if !purge_hid.is_empty() {
                if let Some((v_name, v_pl)) = confiscate_rival_noble_house_sfc_clean(
                    world,
                    polity_id,
                    &purge_hid,
                    Some(house_id.as_str()),
                    crown_share_bp,
                    &transition,
                )? {
                    purged_name_opt = Some(v_name);
                    confiscated_garrison_planet = Some(v_pl);
                }
            }

            let mut squeezed_gov_planets = Vec::new();
            let mut calmed_gov_planets = Vec::new();
            for (pl_id, rec) in world.governance.planets.iter_mut() {
                let owned = world
                    .galaxy
                    .planets
                    .get(pl_id)
                    .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id));
                if !owned {
                    continue;
                }
                match &mut rec.governance {
                    PlanetGovernance::FeudalFief {
                        house_id: fief_hid,
                        due_bp,
                    } => {
                        if allies.contains(fief_hid) || calm_governors {
                            *due_bp = due_bp.saturating_sub(ally_due_cut).max(ally_min_due);
                        } else if mode == "puppet_regent_terror" {
                            *due_bp = due_bp.saturating_add(rival_due_hike).min(rival_max_due);
                        }
                    }
                    PlanetGovernance::AppointedGov {
                        local_retention_bp, ..
                    } => {
                        if confiscated_garrison_planet.as_deref() == Some(pl_id.as_str()) {
                            // Freshly installed military garrison loyal to the regent's purge
                            calmed_gov_planets.push(pl_id.clone());
                        } else if gov_ret_cut > 0 {
                            *local_retention_bp =
                                local_retention_bp.saturating_sub(gov_ret_cut).max(gov_ret_min);
                            squeezed_gov_planets.push(pl_id.clone());
                        } else if calm_governors {
                            calmed_gov_planets.push(pl_id.clone());
                        }
                    }
                    _ => {}
                }
            }
            for pl_id in squeezed_gov_planets {
                bump_planet_grievance(world, &pl_id, gov_griev_add, "摄政权臣高压镇压与削减省库留存");
            }
            for pl_id in calmed_gov_planets {
                world
                    .governance
                    .regime_book
                    .planet_grievance_bp
                    .insert(pl_id.clone(), calm_planet_g);
                world
                    .governance
                    .regime_book
                    .planet_grievance_drivers
                    .remove(&pl_id);
            }

            if let Some(pol) = world.polities.get_mut(polity_id) {
                if hike_poll_high
                    && matches!(
                        pol.fiscal.poll_tax_tier,
                        PollTaxTier::VeryLow | PollTaxTier::Low | PollTaxTier::Medium
                    )
                {
                    pol.fiscal.poll_tax_tier = PollTaxTier::High;
                } else if reset_poll_med
                    && matches!(
                        pol.fiscal.poll_tax_tier,
                        PollTaxTier::High | PollTaxTier::VeryHigh
                    )
                {
                    pol.fiscal.poll_tax_tier = PollTaxTier::Medium;
                }
            }

            let hids: Vec<String> = world
                .governance
                .houses
                .values()
                .filter(|h| h.polity_id == polity_id)
                .map(|h| h.id.clone())
                .collect();
            for hid in hids {
                if allies.contains(&hid) || calm_governors {
                    if let Some(h) = world.governance.houses.get_mut(&hid) {
                        h.stance = HouseStance::Loyal;
                        h.loyalty_bp = ally_loyalty;
                    }
                    world
                        .governance
                        .regime_book
                        .house_grievance_bp
                        .insert(hid.clone(), ally_griev);
                    world
                        .governance
                        .regime_book
                        .house_grievance_drivers
                        .remove(&hid);
                } else if rival_griev_add > 0 {
                    if let Some(h) = world.governance.houses.get_mut(&hid) {
                        h.loyalty_bp = (h.loyalty_bp - (rival_griev_add / 2)).clamp(0, 10_000);
                    }
                    let rsn = if mode == "puppet_regent_terror" {
                        "权臣恐怖清算与迫害异己"
                    } else {
                        "摄政权臣挟傀儡专权偏私"
                    };
                    bump_house_grievance(world, &hid, rival_griev_add, rsn);
                }
            }

            for pact in world.governance.regime_book.underground_pacts.values_mut() {
                if pact.polity_id == polity_id
                    && matches!(
                        pact.stage,
                        UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
                    )
                {
                    pact.stage = UndergroundPactStage::Dismantled;
                }
            }

            if puppet_active {
                let tpl_ptr = "/society/compact_and_ascension/ai_strategy/charter_templates/noble_cabinet";
                let mut regent_charter = world
                    .data()
                    .section(tpl_ptr)
                    .and_then(|v| serde_json::from_value::<crate::v2::society::CouncilCharter>(v.clone()).ok())
                    .unwrap_or_default();
                if let Some(seat) = regent_charter.minister_seats.first_mut() {
                    seat.title_zh = if mode == "puppet_regent_terror" {
                        "铁血摄政大宰相".into()
                    } else {
                        "挟主摄政大宰相".into()
                    };
                    seat.source = crate::v2::society::MinisterSource::Hereditary;
                    seat.holder_id = Some(format!("noble_house:{house_id}"));
                    seat.holder_name_zh = Some(house_name.clone());
                }
                if let Some(ps) = world.society.polities.get_mut(polity_id) {
                    regent_charter.revision = ps.charter.revision.saturating_add(1);
                    ps.charter = regent_charter;
                    ps.wings.living_deity_proclaimed = false;
                }
                crate::v2::society::council::refresh_council_channels(world, polity_id);
            } else if !strongman_charter.is_empty() {
                let tpl_ptr = format!(
                    "/society/compact_and_ascension/ai_strategy/charter_templates/{strongman_charter}"
                );
                if let Some(ch) = world
                    .data()
                    .section(&tpl_ptr)
                    .and_then(|v| serde_json::from_value::<crate::v2::society::CouncilCharter>(v.clone()).ok())
                {
                    if let Some(ps) = world.society.polities.get_mut(polity_id) {
                        let mut next_ch = ch;
                        next_ch.revision = ps.charter.revision.saturating_add(1);
                        ps.charter = next_ch;
                        ps.wings.living_deity_proclaimed = false;
                    }
                    crate::v2::society::council::refresh_council_channels(world, polity_id);
                }
            }

            let purge_note = purged_name_opt
                .as_deref()
                .map(|nm| format!("并抄家除爵政敌「{nm}」"))
                .unwrap_or_default();
            let (new_dynasty, summary) = match mode {
                "puppet_regent_terror" => (
                    format!("傀儡虚君（{house_name}铁血摄政）"),
                    format!(
                        "【逼宫易代 · 拥立傀儡与恐怖清算】权臣「{house_name}」入主帝都拥立傀儡虚君、自任铁血摄政大宰相，仅厚赏同盟藩阀，对异己加贡镇压{purge_note}，朝野陷入动荡清洗！"
                    ),
                ),
                "puppet_regent_oligarchy" => (
                    format!("傀儡虚君（{house_name}摄政）"),
                    format!(
                        "【逼宫易代 · 造王拥立傀儡】大贵族「{house_name}」未敢贸然称帝，改立宗室傀儡并坐镇皇家商议厅出任摄政大宰相，仅减免本派同盟贡赋，其余藩镇与总督怨气未消。"
                    ),
                ),
                "strongman_consolidation" => (
                    format!("{house_name}中兴强权朝"),
                    format!(
                        "【逼宫易代 · 强人定鼎终结乱世】历次豪族混战清洗之后，强人「{house_name}」终结傀儡摄政{purge_note}，重整商议厅军政秩序并平复税负，乱世自此收束！"
                    ),
                ),
                _ => (
                    format!("{house_name}皇朝"),
                    format!(
                        "【逼宫易代】藩王盟主「{house_name}」入主帝都废黜旧主，登基开创「{house_name}皇朝」！维持封建帝制并颁布减贡诏书，玩家继续执掌新朝皇权。"
                    ),
                ),
            };

            let feudal_pref = world
                .data()
                .world_systems
                .rebellion_parliament
                .feudal_imperial_yard_preference_bp;
            let now_month = world.clock.month_index();
            if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
                st.regime = RegimeKind::FeudalEmpire;
                st.dynasty_name = new_dynasty;
                st.legitimacy_crisis = set_crisis;
                st.last_coup_month = Some(now_month);
                st.transition_count = st.transition_count.saturating_add(1);
                st.last_transition_summary_zh = summary.clone();
                st.parliament.open_procurement_mandate = false;
                st.parliament.imperial_yard_preference_cap_bp = feudal_pref;
                st.turmoil_stage = next_stage.to_string();
                st.puppet_monarch_active = puppet_active;
                if purged_name_opt.is_some() {
                    st.purged_houses_count = st.purged_houses_count.saturating_add(1);
                }
                if puppet_active {
                    st.regent_house_id = Some(house_id.clone());
                    st.regent_house_name = Some(house_name);
                    st.regent_ally_houses = allies;
                    st.turmoil_coup_count = st.turmoil_coup_count.saturating_add(1);
                } else {
                    st.regent_house_id = None;
                    st.regent_house_name = None;
                    st.regent_ally_houses.clear();
                    if mode == "strongman_consolidation" {
                        st.turmoil_coup_count = 0;
                        st.strongman_consolidations = st.strongman_consolidations.saturating_add(1);
                    }
                }
            }
            if polity_id == world.player_polity_id {
                world.game_over_reason = None;
            }
            world.ledger.verify_invariants()?;
            verify_all_ship_cohorts_conserved(world)?;
            Ok(summary)
        }
        PactLeaderKind::GovernorCoalition(lead_planet_id) => {
            let lead_name = world
                .galaxy
                .planets
                .get(lead_planet_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| lead_planet_id.clone());
            let reason = format!(
                "【1A 宪政革命 · 议会共和制】以「{lead_name}」为首的流官总督联省议团逼宫退位成功！正式废除世袭帝制与贵族封藩，改制为「议会共和制」；玩家席位无缝留任「议会内阁首辅」继续执政！"
            );
            apply_republic(world, polity_id, &reason)?;
            if polity_id == world.player_polity_id {
                world.game_over_reason = None;
            }
            world.ledger.verify_invariants()?;
            verify_all_ship_cohorts_conserved(world)?;
            Ok(reason)
        }
    }
}

/// Convert `polity_id` into `RegimeKind::ParliamentaryRepublic`:
/// 1. Abolishes all remaining `FeudalFief` / `Revolt` landed noble houses in `polity_id`,
///    settling `AccountId::NobleHouse` 50% to provincial `AccountId::LocalAdmin(planet_id)` and
///    50% to `AccountId::Households(polity_id)`, retiring exchange shares to `"public"`,
///    closing `AccountId::NobleHouse` cleanly (I4), nationalizing retinue fleets into Republic
///    fleets, and converting those planets into constituent parliamentary provinces (`AppointedGov`
///    with `local_retention_bp = 3_500`).
/// 2. Recomputes `ParliamentState` (`seats_by_planet`, `industrial_blocs`,
///    `open_procurement_mandate = true`, `imperial_yard_preference_cap_bp = 250`).
pub fn transition_polity_to_parliamentary_republic(
    world: &mut WorldV2,
    polity_id: &str,
    summary_zh: &str,
) -> Result<(), CoreError> {
    apply_republic(world, polity_id, summary_zh)?;
    recompute_parliament_apportionment(world, polity_id);
    Ok(())
}

fn apply_republic(world: &mut WorldV2, polity_id: &str, summary_zh: &str) -> Result<(), CoreError> {
    let transition = world
        .luts()
        .rule_at("/rebellion_daily/transition")
        .unwrap()
        .clone();
    ensure_polity_regime_initialized(world, polity_id);
    let cap_planet_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let now_month = world.clock.month_index();

    // Collect all landed feudal houses belonging to `polity_id` (skipping unlanded Voyager charter houses!).
    let fief_planets: Vec<(PlanetId, HouseId)> = world
        .governance
        .planets
        .iter()
        .filter_map(|(pl_id, rec)| {
            let owned = world
                .galaxy
                .planets
                .get(pl_id)
                .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id));
            if !owned {
                return None;
            }
            match &rec.governance {
                PlanetGovernance::FeudalFief { house_id, .. }
                | PlanetGovernance::Revolt { house_id, .. } => {
                    Some((pl_id.clone(), house_id.clone()))
                }
                _ => None,
            }
        })
        .collect();

    for (pl_id, house_id) in fief_planets {
        let has_active_voyager = world
            .governance
            .voyager_book
            .charters
            .contains_key(&house_id);

        if !has_active_voyager {
            let house_acc = AccountId::NobleHouse(house_id.clone());
            let bal = world.ledger.balance(&house_acc);
            let to_local = bal.mul_bp_floor(transition["local_share_bp"].as_i64().unwrap());
            let to_hh = bal - to_local;
            let mut postings = Vec::new();
            if to_local.raw() > 0 {
                postings.push(Posting {
                    from: house_acc.clone(),
                    to: AccountId::LocalAdmin(pl_id.clone()),
                    amount: to_local,
                    reason: format!("共和改制废藩置省：{house_id} 封邑公产拨入行星省库"),
                    external_kind: None,
                });
            }
            if to_hh.raw() > 0 {
                postings.push(Posting {
                    from: house_acc.clone(),
                    to: AccountId::Households(polity_id.to_string()),
                    amount: to_hh,
                    reason: format!("共和改制废藩置省：{house_id} 家族私产归入民间家计"),
                    external_kind: None,
                });
            }
            if !postings.is_empty() {
                world.ledger.commit_batch(postings)?;
            }
            if world.ledger.balances.contains_key(&house_acc) {
                world.ledger.close_account(&house_acc)?;
            }

            let house_owner = OwnerId::NobleHouse(house_id.clone());
            let pol_owner = OwnerId::Polity(polity_id.to_string());
            let ship_ids: Vec<String> = world
                .assets
                .ships
                .values()
                .filter(|s| s.owner == house_owner)
                .map(|s| s.id.clone())
                .collect();
            for sid in ship_ids {
                world.assets.transfer_ship_owner(&sid, pol_owner.clone())?;
                crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                    world, &sid, &pol_owner,
                );
            }
            let stock_keys: Vec<(LocationId, ItemKey, Milli)> = world
                .assets
                .stocks
                .iter()
                .filter(|(k, _)| k.owner == house_owner && k.lien.is_none())
                .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
                .collect();
            for (loc, item, qty) in stock_keys {
                world.assets.transfer_stock(
                    &house_owner,
                    &loc,
                    None,
                    pol_owner.clone(),
                    loc.clone(),
                    None,
                    &item,
                    qty,
                )?;
            }
            if let Some(pol) = world.polities.get_mut(polity_id) {
                for fl in pol.fleets.values_mut() {
                    if fl.owner_house.as_deref() == Some(house_id.as_str()) {
                        fl.owner_house = None;
                        fl.name = format!("共和省防舰队·{}", fl.id);
                    }
                }
            }
            super::exchange::retire(world, &house_id);
            world.ledger.exchange.families.remove(&house_id);
        }

        world.governance.houses.remove(&house_id);
        world
            .governance
            .active_house_deals
            .retain(|d| d.house_id != house_id);
        world
            .governance
            .regime_book
            .house_grievance_bp
            .remove(&house_id);
        world
            .governance
            .regime_book
            .house_grievance_drivers
            .remove(&house_id);

        // Convert former fief into constituent parliamentary province!
        if pl_id == cap_planet_id {
            if let Some(rec) = world.governance.planets.get_mut(&pl_id) {
                rec.governance = PlanetGovernance::DirectRule;
            }
        } else {
            let gov_id = world.ids.alloc("gov");
            let pl_name = world
                .galaxy
                .planets
                .get(&pl_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pl_id.clone());
            world.governance.governors.insert(
                gov_id.clone(),
                Governor {
                    id: gov_id.clone(),
                    polity_id: polity_id.to_string(),
                    name: format!("{pl_name}省民选执政"),
                    planet_id: pl_id.clone(),
                    appointed_month: now_month,
                    term_end_month: now_month + transition["term_months"].as_i64().unwrap() as u32,
                    death_month: now_month + transition["death_months"].as_i64().unwrap() as u32,
                    greed_bp: transition["greed_bp"].as_i64().unwrap() as u16,
                    ability_bp: transition["ability_bp"].as_i64().unwrap() as u16,
                    loyalty_bp: transition["loyalty_bp"].as_i64().unwrap() as i32,
                    proven_illicit: Milli::ZERO,
                    cumulative_skim: Milli::ZERO,
                    last_month_skim: Milli::ZERO,
                    audited_reveal_month: None,
                },
            );
            if let Some(rec) = world.governance.planets.get_mut(&pl_id) {
                rec.governance = PlanetGovernance::AppointedGov {
                    gov_id,
                    salary: Milli::from_int(transition["salary_cr"].as_i64().unwrap()),
                    local_retention_bp: transition["retention_bp"].as_i64().unwrap() as u16,
                };
                rec.turnover_penalty_months = 0;
            }
        }
    }

    // Also restore fair local retention (>= 2,500 bp) & reopen shutdown governor shipyards across republic provinces!
    let mut republic_planets: Vec<String> = Vec::new();
    for (pl_id, rec) in world.governance.planets.iter_mut() {
        let owned = world
            .galaxy
            .planets
            .get(pl_id)
            .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id));
        if !owned {
            continue;
        }
        republic_planets.push(pl_id.clone());
        if let PlanetGovernance::AppointedGov {
            local_retention_bp, ..
        } = &mut rec.governance
        {
            if *local_retention_bp < transition["retention_threshold_bp"].as_i64().unwrap() as u16 {
                *local_retention_bp = transition["retention_reset_bp"].as_i64().unwrap() as u16;
            }
        }
    }
    for pl_id in republic_planets {
        world
            .governance
            .regime_book
            .shutdown_governor_shipyards
            .remove(&pl_id);
        for yard in world.contracts.regional_shipyards.yards.values_mut() {
            if yard.planet_id == pl_id && yard.is_shutdown_by_crown {
                yard.is_shutdown_by_crown = false;
            }
        }
        world
            .governance
            .regime_book
            .planet_grievance_bp
            .insert(pl_id, transition["grievance_bp"].as_i64().unwrap() as u16);
    }

    let pol_name = world
        .polities
        .get(polity_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| polity_id.to_string());

    let republic_pref = world
        .data()
        .world_systems
        .rebellion_parliament
        .republic_imperial_yard_preference_bp;
    if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
        st.regime = RegimeKind::ParliamentaryRepublic;
        st.dynasty_name = format!("{pol_name}联省议会内阁");
        st.legitimacy_crisis = false;
        st.turmoil_stage = "stable".to_string();
        st.puppet_monarch_active = false;
        st.regent_house_id = None;
        st.regent_house_name = None;
        st.regent_ally_houses.clear();
        st.turmoil_coup_count = 0;
        st.transition_count = st.transition_count.saturating_add(1);
        st.last_transition_summary_zh = summary_zh.to_string();
        st.parliament.prime_minister_title = "议会内阁首辅".to_string();
        st.parliament.open_procurement_mandate = true;
        st.parliament.imperial_yard_preference_cap_bp = republic_pref;
    }
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        ps.charter = crate::v2::society::CouncilCharter::parliamentary_republic_default();
        ps.wings.living_deity_proclaimed = false;
        if matches!(
            ps.wings.ecclesiastical_seat,
            crate::v2::society::CeremonialSeatState::SelfHeldCrown
        ) {
            ps.wings.ecclesiastical_seat = crate::v2::society::CeremonialSeatState::Vacant;
        }
        crate::v2::society::council::refresh_council_channels(world, polity_id);
    }

    Ok(())
}

/// Recompute deterministic `seats_by_planet` and `industrial_blocs` for `polity_id`.
fn parliament_decision(
    world: &WorldV2,
    polity_id: &str,
    bill_kind: &str,
    param_bp: Option<u16>,
) -> Result<Value, CoreError> {
    let pol = world.polities.get(polity_id);
    let fleet_ship_count: usize = pol
        .map(|p| p.fleets.values().map(|f| f.ship_ids.len()).sum())
        .unwrap_or_default();
    let mut planets = Vec::new();
    for (pid, pl) in &world.galaxy.planets {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let buildings = |kind| super::planetary::count_building(&pl.dev, kind);
        let districts = |kind| pl.dev.districts.get(&kind).copied().unwrap_or_default();
        let firm_scale = |sec: crate::v2::types::FirmSector| -> u64 {
            pl.dev
                .firms
                .get(&sec)
                .map(|f| u64::from(f.level.min(6)))
                .unwrap_or(0)
        };
        let fortress_civic = u64::from(
            pl.dev
                .civic_projects
                .get(&crate::v2::types::ImperialProjectKind::PlanetaryFortress)
                .copied()
                .unwrap_or(0),
        );
        let mut item = json!({
            "planet_id": pid,
            "population": pl.population,
            "is_capital": pol.is_some_and(|p|pid==&p.capital_planet_id),
            "foundry_cnt": (buildings(PlanetBuildingKind::AlloyFoundry) as u64).max(firm_scale(crate::v2::types::FirmSector::HeavyAlloy) + firm_scale(crate::v2::types::FirmSector::OrdnanceWorks)),
            "hitech_cnt": (buildings(PlanetBuildingKind::HiTechFab) as u64).max(firm_scale(crate::v2::types::FirmSector::HiTech) + firm_scale(crate::v2::types::FirmSector::AiCompute)),
            "consumer_cnt": (buildings(PlanetBuildingKind::ConsumerPlant) as u64).max(firm_scale(crate::v2::types::FirmSector::LightConsumer) + firm_scale(crate::v2::types::FirmSector::MachineWorks)),
            "fortress_cnt": (buildings(PlanetBuildingKind::PlanetaryFortress) as u64).max(fortress_civic),
            "mining_cnt": districts(PlanetDistrictKind::Mining),
            "energy_cnt": districts(PlanetDistrictKind::Energy),
            "agri_cnt": districts(PlanetDistrictKind::Agri),
            "city_cnt": districts(PlanetDistrictKind::City)
        });
        if !bill_kind.is_empty() {
            if let Some(g) = world.governance.regime_book.planet_grievance_bp.get(pid) {
                item["grievance_bp"] = json!(g);
            }
            if let Some(f) = world
                .ledger
                .mobilization
                .get(polity_id)
                .and_then(|b| b.policy.planets.get(pid))
            {
                item["fatigue_bp"] = json!(f.fatigue_bp);
            }
        }
        planets.push(item);
    }
    let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
    let mut ctx = json!({
        "planets": planets,
        "fleet_ship_count": fleet_ship_count,
        "bill_kind": bill_kind,
        "risk_tolerance_bp": soc_fx.theta_bp[5],
    });
    if !bill_kind.is_empty() {
        ctx["war_bond_cap_milli"] = json!(pol.map_or(0, |p| p.war_bond_cap.raw()));
        ctx["support_bp"] = json!(super::policy::support_bp(world, polity_id));
        ctx["homeland_threatened"] = json!(super::policy::homeland_threatened(world, polity_id));
        if let Some(bp) = param_bp {
            ctx["param_bp"] = json!(bp);
        }
    }
    eval_world_lua_policy(
        world,
        "world/parliament_rebellion.lua",
        "evaluate_parliament_apportionment_and_bill",
        &ctx,
    )
}

fn apply_apportionment(world: &mut WorldV2, polity_id: &str, out: &Value) {
    ensure_polity_regime_initialized(world, polity_id);
    let st = world
        .governance
        .regime_book
        .polities
        .get_mut(polity_id)
        .unwrap();
    st.parliament.seats_by_planet = out["seats_by_planet"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.as_u64().unwrap() as u16))
        .collect();
    st.parliament.industrial_blocs =
        serde_json::from_value(out["industrial_blocs"].clone()).expect("industrial blocs");
}

pub fn recompute_parliament_apportionment(world: &mut WorldV2, polity_id: &str) {
    let decision = parliament_decision(world, polity_id, "", None).expect("apportionment");
    apply_apportionment(world, polity_id, &decision);
}

// ============================= 8. Parliamentary Bills, Whipping & Autocratic Gates =============================

pub fn propose_parliament_bill(
    world: &mut WorldV2,
    polity_id: &str,
    bill_kind: &str,
    target_id: Option<String>,
    param_bp: Option<u16>,
) -> Result<String, CoreError> {
    if !polity_has_assembly(world, polity_id) {
        return Err(CoreError::InvalidAction(
            "当前政体未设代议商议院，无需向议会提交法案".into(),
        ));
    }
    if !matches!(
        bill_kind,
        "declare_war" | "tax_reform" | "emergency_defense_budget" | "shipyard_regulation"
    ) {
        return Err(CoreError::InvalidAction(format!(
            "不支持的议会议案类别 `{bill_kind}`（可选：declare_war | tax_reform | emergency_defense_budget | shipyard_regulation）"
        )));
    }
    if bill_kind == "declare_war" {
        let Some(ref tid) = target_id else {
            return Err(CoreError::InvalidAction(
                "宣战授权议案 (declare_war) 必须指定目标政权 target_id".into(),
            ));
        };
        if !world.polities.contains_key(tid) || tid == polity_id {
            return Err(CoreError::InvalidAction(format!(
                "宣战议案目标政权无效: {tid}"
            )));
        }
    }

    let out = parliament_decision(world, polity_id, bill_kind, param_bp)?;
    apply_apportionment(world, polity_id, &out);
    let total_seats = out["total_seats"].as_u64().unwrap() as u16;
    let majority_seats = out["majority_seats"].as_u64().unwrap() as u16;
    let yea_seats = out["yea_seats"].as_u64().unwrap() as u16;
    let nay_seats = out["nay_seats"].as_u64().unwrap() as u16;
    let undecided_seats = out["undecided_seats"].as_u64().unwrap() as u16;
    let planet_votes = serde_json::from_value(out["planet_votes"].clone()).expect("planet votes");
    let bloc_votes = serde_json::from_value(out["bloc_votes"].clone()).expect("bloc votes");
    let passed_now = out["passed_now"] == true;
    let status = if passed_now {
        ParliamentBillStatus::Passed
    } else {
        ParliamentBillStatus::OpenForVote
    };

    let (title_zh, summary_zh) =
        describe_bill_zh(world, bill_kind, target_id.as_deref(), &out["terms"]);
    let bill_id = world.ids.alloc("bill");
    let now_day = world.clock.day;
    let expires_day = now_day + out["bill_expiry_days"].as_u64().unwrap();

    let bill = ParliamentBill {
        bill_id: bill_id.clone(),
        bill_kind: bill_kind.to_string(),
        title_zh: title_zh.clone(),
        summary_zh,
        target_id: target_id.clone(),
        param_bp,
        created_day: now_day,
        expires_day,
        status,
        total_seats,
        majority_seats,
        yea_seats,
        nay_seats,
        undecided_seats,
        planet_votes,
        bloc_votes,
        grants_disbursed: Milli::ZERO,
        whip_rounds: 0,
    };

    if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
        st.parliament.active_bills.push(bill);
    }

    if passed_now {
        enact_passed_parliament_bill(world, polity_id, &bill_id, &out)?;
        Ok(format!(
            "【议会表决通过】议案「{title_zh}」({bill_id}) 首轮即获 {yea_seats}/{total_seats} 席（法定过半 {majority_seats} 席）高票通过并正式生效！"
        ))
    } else {
        let short = majority_seats.saturating_sub(yea_seats);
        Ok(format!(
            "【议案交付院内表决】已提交「{title_zh}」({bill_id})：当前赞成 {yea_seats} 席 / 反对 {nay_seats} 席 / 摇摆待决 {undecided_seats} 席（过半需 {majority_seats} 席，尚差 {short} 席；可通过 whip_parliament_vote 向地方省库拨付基建补助争取摇摆议员）"
        ))
    }
}

fn describe_bill_zh(
    world: &WorldV2,
    bill_kind: &str,
    target_id: Option<&str>,
    terms: &Value,
) -> (String, String) {
    match bill_kind {
        "declare_war" => {
            let tname = target_id
                .and_then(|t| world.polities.get(t))
                .map(|p| p.name.as_str())
                .or(target_id)
                .unwrap_or("目标政权");
            (
                format!("《对「{tname}」交战授权法案》"),
                format!("授权内阁首辅对「{tname}」进入战争状态并动员联邦舰队"),
            )
        }
        "tax_reform" => {
            let bp = terms["tax_bp"].as_u64().unwrap();
            (
                format!(
                    "《联邦财政加税授权法案（上限 {}.{}%）》",
                    bp / 100,
                    (bp % 100) / 10
                ),
                "授权内阁上调全国人头税档位、行业税率或特许企业税率".to_string(),
            )
        }
        "emergency_defense_budget" => {
            let bp = terms["defense_bp"].as_u64().unwrap();
            (
                "《紧急国防特别战债扩容法案》".to_string(),
                format!("批准战债发行上限扩容 +{}% 并充实联邦防务信贷", bp / 100),
            )
        }
        "shipyard_regulation" => {
            let bp = terms["yard_bp"].as_u64().unwrap();
            (
                format!("《战略军工定向授标豁免法案（偏好上限 {} bp）》", bp),
                "在公开公平军购框架下，授权一次战略主力舰定向授标豁免并微调嫡系评分上限"
                    .to_string(),
            )
        }
        _ => (
            "《联邦议会特别议案》".to_string(),
            "议会宪制审议事项".to_string(),
        ),
    }
}

fn enact_passed_parliament_bill(
    world: &mut WorldV2,
    polity_id: &str,
    bill_id: &str,
    decision: &Value,
) -> Result<(), CoreError> {
    let bill = world
        .governance
        .regime_book
        .polities
        .get(polity_id)
        .and_then(|st| {
            st.parliament
                .active_bills
                .iter()
                .find(|b| b.bill_id == bill_id)
        })
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到议案: {bill_id}")))?;

    let now_day = world.clock.day;
    let mandate = ApprovedParliamentMandate {
        bill_id: bill.bill_id.clone(),
        bill_kind: bill.bill_kind.clone(),
        target_id: bill.target_id.clone(),
        param_bp: bill.param_bp,
        granted_day: now_day,
        expires_day: now_day + decision["mandate_expiry_days"].as_u64().unwrap(),
        consumed: false,
    };

    if bill.bill_kind == "emergency_defense_budget" {
        if let Some(pol) = world.polities.get_mut(polity_id) {
            pol.war_bond_cap += Milli(decision["terms"]["defense_extra_milli"].as_i64().unwrap());
        }
    } else if bill.bill_kind == "shipyard_regulation" {
        let new_cap = decision["terms"]["yard_bp"].as_u64().unwrap() as u16;
        if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
            st.parliament.imperial_yard_preference_cap_bp = new_cap;
        }
    }

    if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
        st.parliament.approved_mandates.push(mandate);
    }
    Ok(())
}

/// Spend real central treasury funds (`AccountId::Polity -> AccountId::LocalAdmin(planet_id)`)
/// on local infrastructure grants / fiscal concessions to swing undecided & moderate opposing
/// planetary representatives and industrial blocs!
pub fn whip_parliament_vote(
    world: &mut WorldV2,
    polity_id: &str,
    bill_id: &str,
    tactic: &str,
    grant_amount: Milli,
) -> Result<String, CoreError> {
    if !polity_has_assembly(world, polity_id) {
        return Err(CoreError::InvalidAction(
            "仅设代议商议院的政体可执行议会党鞭拉票与地方基建拨款".into(),
        ));
    }
    if grant_amount.raw() <= 0 {
        return Err(CoreError::InvalidAction(
            "地方基建拉票拨款金额 grant_amount 必须大于 0".into(),
        ));
    }
    if !matches!(
        tactic,
        "infra_grant" | "fiscal_concession" | "defense_pork" | ""
    ) {
        return Err(CoreError::InvalidAction(format!(
            "不支持的拉票策略 `{tactic}`（可选：infra_grant | fiscal_concession | defense_pork）"
        )));
    }

    let bill_idx = world
        .governance
        .regime_book
        .polities
        .get(polity_id)
        .and_then(|st| {
            st.parliament
                .active_bills
                .iter()
                .position(|b| b.bill_id == bill_id)
        })
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到议会议案: {bill_id}")))?;

    let (bill_snap, seats_by_planet, blocs) = {
        let st = &world.governance.regime_book.polities[polity_id];
        (
            st.parliament.active_bills[bill_idx].clone(),
            st.parliament.seats_by_planet.clone(),
            st.parliament.industrial_blocs.clone(),
        )
    };

    if bill_snap.status != ParliamentBillStatus::OpenForVote {
        return Err(CoreError::InvalidAction(format!(
            "议案 `{bill_id}` 当前状态为「{}」，不在可拉票表决期",
            bill_snap.status.label_zh()
        )));
    }

    // Collect recipient constituent provinces: prioritize `"undecided"` planets first, then `"nay"` planets!
    let base_seats = regime_rules(world)["parliament"]["base_planet_seats"]
        .as_u64()
        .unwrap() as u16;
    let mut swing_planets: Vec<(PlanetId, u16, bool)> = Vec::new();
    for (pl_id, vote) in &bill_snap.planet_votes {
        if vote == "undecided" {
            let s = seats_by_planet.get(pl_id).copied().unwrap_or(base_seats);
            swing_planets.push((pl_id.clone(), s, true));
        }
    }
    for (pl_id, vote) in &bill_snap.planet_votes {
        if vote == "nay" {
            let s = seats_by_planet.get(pl_id).copied().unwrap_or(base_seats);
            swing_planets.push((pl_id.clone(), s, false));
        }
    }
    // Fallback if all planetary seats already voted Yea (only blocs undecided/nay): disburse to non-capital provinces.
    let grant_recipients: Vec<(PlanetId, u16)> = if !swing_planets.is_empty() {
        swing_planets
            .iter()
            .map(|(pid, s, _)| (pid.clone(), *s))
            .collect()
    } else {
        seats_by_planet
            .iter()
            .map(|(pid, &s)| (pid.clone(), s))
            .collect()
    };

    if grant_recipients.is_empty() {
        return Err(CoreError::InvalidAction(
            "无有效行星议席可接收地方基建拨款".into(),
        ));
    }

    // Pure-integer SFC batch transfer: `AccountId::Polity(polity_id) -> AccountId::LocalAdmin(planet_id)`
    // guaranteeing exact sum == `grant_amount` (0 residual, 0 External flow!).
    let total_recipient_seats: i128 = grant_recipients.iter().map(|(_, s)| i128::from(*s)).sum();
    let mut postings = Vec::new();
    let mut allocated = Milli::ZERO;
    for (idx, (pl_id, seats)) in grant_recipients.iter().enumerate() {
        let share = if idx + 1 == grant_recipients.len() {
            grant_amount - allocated
        } else {
            let raw = (i128::from(grant_amount.raw()) * i128::from(*seats))
                / total_recipient_seats.max(1);
            Milli(raw as i64)
        };
        allocated += share;
        if share.raw() > 0 {
            postings.push(Posting {
                from: AccountId::Polity(polity_id.to_string()),
                to: AccountId::LocalAdmin(pl_id.clone()),
                amount: share,
                reason: format!("议会法案 ({bill_id}) 地方基建拉票拨款 -> {pl_id}"),
                external_kind: None,
            });
        }
    }
    // Compute the complete conversion plan before committing any of the grant
    // (authoritative `evaluate_whip_vote` Lua outside daily ticks; zero-Lua baked LUTs during daily ticks).
    let (
        new_planet_votes,
        new_bloc_votes,
        planet_relief,
        yea_seats,
        nay_seats,
        undecided_seats,
        passed,
        out,
    ): (
        BTreeMap<PlanetId, String>,
        BTreeMap<String, String>,
        BTreeMap<PlanetId, i32>,
        u16,
        u16,
        u16,
        bool,
        Value,
    ) = if crate::v2::policy_host::is_in_daily_sim_phase() {
        let pw = |baked_key: &str, data_sub: &str, fb: i64| -> i64 {
            reb_cmd_i64(
                world,
                &format!("parliament_whip_rules/{baked_key}"),
                data_sub,
                fb,
            )
        };
        let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
        let lit_w = crate::v2::society::effects::coupling_i64(
            world,
            "literacy_feudal_grievance_bp",
            2_500,
        );
        let whip_mult_bp = (10_000
            + (((soc_fx.hooks.literate_plus_bp - 5_000).max(0)
                + soc_fx.hooks.edu_openness_bp.max(0))
                * lit_w)
                / 15_000)
            .clamp(9_000, 16_000);
        let mut pool = grant_amount.raw().max(0);
        let und_cost = sc_v2_data::ops::math::mul_div_round(
            pw(
                "whip_undecided_cost_per_seat_milli",
                "parliament/whip_undecided_cost_per_seat_milli",
                25_000,
            ),
            whip_mult_bp,
            10_000,
        );
        let und_min_pool = pw(
            "whip_undecided_min_pool_milli",
            "parliament/whip_undecided_min_pool_milli",
            40_000,
        );
        let nay_cost = sc_v2_data::ops::math::mul_div_round(
            pw(
                "whip_nay_cost_per_seat_milli",
                "parliament/whip_nay_cost_per_seat_milli",
                55_000,
            ),
            whip_mult_bp,
            10_000,
        );
        let und_relief = pw(
            "whip_undecided_grievance_relief_bp",
            "parliament/whip_undecided_grievance_relief_bp",
            250,
        ) as i32;
        let nay_relief = pw(
            "whip_nay_grievance_relief_bp",
            "parliament/whip_nay_grievance_relief_bp",
            350,
        ) as i32;

        let planet_rows: Vec<(PlanetId, u16, String)> = bill_snap
            .planet_votes
            .iter()
            .map(|(id, vote)| {
                (
                    id.clone(),
                    seats_by_planet.get(id).copied().unwrap_or(base_seats),
                    vote.clone(),
                )
            })
            .collect();
        let bloc_rows: Vec<(String, u16, String)> = blocs
            .iter()
            .map(|b| {
                let vote = bill_snap
                    .bloc_votes
                    .get(&b.bloc_id)
                    .cloned()
                    .unwrap_or_else(|| "undecided".to_string());
                (b.bloc_id.clone(), b.seats, vote)
            })
            .collect();

        let mut new_planet_votes: BTreeMap<PlanetId, String> = planet_rows
            .iter()
            .map(|(id, _, v)| (id.clone(), v.clone()))
            .collect();
        let mut new_bloc_votes: BTreeMap<String, String> = bloc_rows
            .iter()
            .map(|(id, _, v)| (id.clone(), v.clone()))
            .collect();
        let mut planet_relief: BTreeMap<PlanetId, i32> = BTreeMap::new();

        // 1) Flip undecided planetary delegations
        for (pid, seats, _) in &planet_rows {
            if new_planet_votes.get(pid).map(String::as_str) == Some("undecided") {
                let cost = i64::from(*seats) * und_cost;
                if pool >= cost || pool >= und_min_pool {
                    pool = (pool - cost).max(0);
                    new_planet_votes.insert(pid.clone(), "yea".to_string());
                    planet_relief.insert(pid.clone(), -und_relief);
                }
            }
        }
        // 2) Flip undecided industrial blocs
        for (bid, seats, _) in &bloc_rows {
            if new_bloc_votes.get(bid).map(String::as_str) == Some("undecided") {
                let cost = i64::from(*seats) * und_cost;
                if pool >= cost {
                    pool -= cost;
                    new_bloc_votes.insert(bid.clone(), "yea".to_string());
                }
            }
        }
        // 3) Flip opposing Nay planetary delegations
        for (pid, seats, _) in &planet_rows {
            if new_planet_votes.get(pid).map(String::as_str) == Some("nay") {
                let cost = i64::from(*seats) * nay_cost;
                if pool >= cost {
                    pool -= cost;
                    new_planet_votes.insert(pid.clone(), "yea".to_string());
                    planet_relief.insert(pid.clone(), -nay_relief);
                }
            }
        }
        // 4) Flip opposing Nay industrial blocs
        for (bid, seats, _) in &bloc_rows {
            if new_bloc_votes.get(bid).map(String::as_str) == Some("nay") {
                let cost = i64::from(*seats) * nay_cost;
                if pool >= cost {
                    pool -= cost;
                    new_bloc_votes.insert(bid.clone(), "yea".to_string());
                }
            }
        }

        let mut yea_seats = 0u16;
        let mut nay_seats = 0u16;
        let mut undecided_seats = 0u16;
        for (pid, seats, _) in &planet_rows {
            match new_planet_votes
                .get(pid)
                .map(String::as_str)
                .unwrap_or("undecided")
            {
                "yea" => yea_seats = yea_seats.saturating_add(*seats),
                "nay" => nay_seats = nay_seats.saturating_add(*seats),
                _ => undecided_seats = undecided_seats.saturating_add(*seats),
            }
        }
        for (bid, seats, _) in &bloc_rows {
            match new_bloc_votes
                .get(bid)
                .map(String::as_str)
                .unwrap_or("undecided")
            {
                "yea" => yea_seats = yea_seats.saturating_add(*seats),
                "nay" => nay_seats = nay_seats.saturating_add(*seats),
                _ => undecided_seats = undecided_seats.saturating_add(*seats),
            }
        }
        let passed = yea_seats >= bill_snap.majority_seats;

        let pref = pw(
            "republic_imperial_yard_preference_bp",
            "republic_imperial_yard_preference_bp",
            350,
        );
        let yard_max_pref = pw(
            "yard_max_pref_cap_bp",
            "parliament/yard_max_pref_cap_bp",
            900,
        );
        let default_yard_bp = pw("default_yard_bp", "parliament/default_yard_bp", 600);
        let default_def_bp = pw("default_defense_bp", "parliament/default_defense_bp", 3_500);
        let def_min_bp = pw("defense_min_bp", "parliament/defense_min_bp", 1_500);
        let def_max_bp = pw("defense_max_bp", "parliament/defense_max_bp", 7_500);
        let default_tax_bp = pw("default_tax_bp", "parliament/default_tax_bp", 2_200);
        let def_min_cr = pw("defense_min_cr", "parliament/defense_min_cr", 450);
        let mandate_expiry_days = pw(
            "mandate_expiry_days",
            "parliament/mandate_expiry_days",
            120,
        )
        .max(1) as u64;

        let param_opt = bill_snap.param_bp.map(i64::from);
        let yard_bp = param_opt
            .unwrap_or(default_yard_bp)
            .clamp(pref, pref.max(yard_max_pref));
        let boost_bp = param_opt
            .unwrap_or(default_def_bp)
            .clamp(def_min_bp, def_max_bp);
        let tax_bp = param_opt.unwrap_or(default_tax_bp);
        let war_bond_cap_milli = world
            .polities
            .get(polity_id)
            .map_or(0, |p| p.war_bond_cap.raw());
        let scaled_def_extra =
            (((i128::from(war_bond_cap_milli) * i128::from(boost_bp)) + 5_000) / 10_000) as i64;
        let defense_extra_milli = (def_min_cr * 1_000).max(scaled_def_extra);
        let out = json!({
            "mandate_expiry_days": mandate_expiry_days,
            "yard_max_pref_cap_bp": yard_max_pref,
            "terms": {
                "yard_bp": yard_bp,
                "defense_bp": boost_bp,
                "tax_bp": tax_bp,
                "defense_extra_milli": defense_extra_milli,
            }
        });
        (
            new_planet_votes,
            new_bloc_votes,
            planet_relief,
            yea_seats,
            nay_seats,
            undecided_seats,
            passed,
            out,
        )
    } else {
        let planets: Vec<_> = bill_snap
            .planet_votes
            .iter()
            .map(|(id, vote)| {
                json!({
                    "planet_id": id,
                    "seats": seats_by_planet.get(id).copied().unwrap_or(base_seats),
                    "vote": vote
                })
            })
            .collect();
        let groups: Vec<_> = blocs
            .iter()
            .map(|b| {
                let vote = bill_snap
                    .bloc_votes
                    .get(&b.bloc_id)
                    .map(String::as_str)
                    .unwrap_or("undecided");
                json!({ "bloc_id": b.bloc_id, "seats": b.seats, "vote": vote })
            })
            .collect();
        let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
        let mut ctx = json!({
            "planets": planets,
            "blocs": groups,
            "grant_milli": grant_amount.raw(),
            "majority_seats": bill_snap.majority_seats,
            "war_bond_cap_milli": world.polities.get(polity_id).map_or(0, |p| p.war_bond_cap.raw()),
            "literate_plus_bp": soc_fx.hooks.literate_plus_bp,
            "edu_openness_bp": soc_fx.hooks.edu_openness_bp,
        });
        if let Some(bp) = bill_snap.param_bp {
            ctx["param_bp"] = json!(bp);
        }
        let out = eval_world_lua_policy(
            world,
            "world/parliament_rebellion.lua",
            "evaluate_whip_vote",
            &ctx,
        )?;
        let new_planet_votes: BTreeMap<PlanetId, String> =
            serde_json::from_value(out["planet_votes"].clone()).expect("whipped planets");
        let new_bloc_votes: BTreeMap<String, String> =
            serde_json::from_value(out["bloc_votes"].clone()).expect("whipped blocs");
        let mut planet_relief: BTreeMap<PlanetId, i32> = BTreeMap::new();
        if let Some(relief) = out["planet_relief"].as_object() {
            for (pid, delta) in relief {
                if let Some(d) = delta.as_i64() {
                    planet_relief.insert(pid.clone(), d as i32);
                }
            }
        }
        let yea_seats = out["yea_seats"].as_u64().unwrap_or(0) as u16;
        let nay_seats = out["nay_seats"].as_u64().unwrap_or(0) as u16;
        let undecided_seats = out["undecided_seats"].as_u64().unwrap_or(0) as u16;
        let passed = out["passed"] == true;
        (
            new_planet_votes,
            new_bloc_votes,
            planet_relief,
            yea_seats,
            nay_seats,
            undecided_seats,
            passed,
            out,
        )
    };

    world.ledger.commit_batch(postings)?;
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_expense += grant_amount;
    }

    for (pid, delta) in &planet_relief {
        bump_planet_grievance(world, pid, *delta, "");
    }
    if let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) {
        let b = &mut st.parliament.active_bills[bill_idx];
        b.planet_votes = new_planet_votes;
        b.bloc_votes = new_bloc_votes;
        b.yea_seats = yea_seats;
        b.nay_seats = nay_seats;
        b.undecided_seats = undecided_seats;
        b.grants_disbursed += grant_amount;
        b.whip_rounds = b.whip_rounds.saturating_add(1);
        if passed {
            b.status = ParliamentBillStatus::Passed;
        }
    }

    world.ledger.verify_invariants()?;

    if passed {
        enact_passed_parliament_bill(world, polity_id, bill_id, &out)?;
        Ok(format!(
            "【党鞭拉票成功 · 法案通过】已向地方省库实拨 {} Cr 基建经费，议案「{}」({bill_id}) 赞成票升至 {yea_seats}/{} 席（过半 {} 席），正式获议会批准生效！",
            grant_amount.raw() / 1_000,
            bill_snap.title_zh,
            bill_snap.total_seats,
            bill_snap.majority_seats
        ))
    } else {
        let short = bill_snap.majority_seats.saturating_sub(yea_seats);
        Ok(format!(
            "【议会拉票进展】已向地方省库实拨 {} Cr 基建经费，议案「{}」({bill_id}) 当前赞成 {yea_seats} 席 / 反对 {nay_seats} 席 / 摇摆 {undecided_seats} 席（距过半尚差 {short} 席）",
            grant_amount.raw() / 1_000,
            bill_snap.title_zh
        ))
    }
}

fn try_consume_mandate(
    world: &mut WorldV2,
    polity_id: &str,
    bill_kind: &str,
    target_match: Option<&str>,
    min_param_bp: Option<u16>,
) -> bool {
    let now_day = world.clock.day;
    let Some(st) = world.governance.regime_book.polities.get_mut(polity_id) else {
        return false;
    };
    for m in &mut st.parliament.approved_mandates {
        if m.consumed || m.expires_day < now_day || m.bill_kind != bill_kind {
            continue;
        }
        if let Some(req_target) = target_match {
            if m.target_id.as_deref() != Some(req_target) {
                continue;
            }
        }
        if let Some(req_bp) = min_param_bp {
            if let Some(granted_bp) = m.param_bp {
                if granted_bp < req_bp {
                    continue;
                }
            }
        }
        m.consumed = true;
        return true;
    }
    false
}

/// Constitutional command gate under `RegimeKind::ParliamentaryRepublic` (`1A`).
/// Blocks unilateral autocratic decrees (`declare_war`, tax hikes, `RevokeHouse`, `EnfeoffNoble`)
/// with an actionable prompt unless an approved Parliamentary Bill mandate exists!
pub fn enforce_parliament_command_gate(
    world: &mut WorldV2,
    polity_id: &str,
    cmd: &SeatCommand,
) -> Result<(), CoreError> {
    let is_republic = polity_regime(world, polity_id) == RegimeKind::ParliamentaryRepublic;
    let charter_gated =
        crate::v2::society::council::charter_requires_assembly_mandate(world, polity_id, cmd);
    // Respect explicit modular `CouncilCharter` domain allocation when chambers exist:
    // if the charter explicitly grants the Crown unilateral authority over this domain, do NOT let
    // legacy binary `RegimeKind` override it!
    let charter_explicitly_allows_crown = world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| {
            !ps.charter.authority_rules.is_empty()
                && ps.charter.derived_regime_kind() != RegimeKind::ParliamentaryRepublic
                && charter_gated.is_none()
        });
    if charter_explicitly_allows_crown || (!is_republic && charter_gated.is_none()) {
        return Ok(());
    }

    let gate = |ctx: Value| -> Result<bool, CoreError> {
        let g = ctx.get("gate").and_then(Value::as_str).unwrap_or("");
        let restricted = match g {
            "tax" => {
                let new_bp = ctx.get("new_bp").and_then(Value::as_i64).unwrap_or(0);
                let cur_bp = ctx.get("current_bp").and_then(Value::as_i64).unwrap_or(0);
                let new_ind = ctx.get("new_ind_bp").and_then(Value::as_i64).unwrap_or(0);
                let cur_ind = ctx
                    .get("current_ind_bp")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let adds_cons = ctx
                    .get("adds_consumption")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                new_bp > cur_bp || new_ind > cur_ind || adds_cons
            }
            "retention" => {
                let new_bp = ctx.get("new_bp").and_then(Value::as_i64).unwrap_or(0);
                let cur_bp = ctx.get("current_bp").and_then(Value::as_i64).unwrap_or(0);
                new_bp < cur_bp
            }
            "declare_war" | "shutdown_yard" | "feudal_fief" | "revoke_house" | "enfeoff_noble" => {
                true
            }
            _ => false,
        };
        Ok(restricted)
    };
    match cmd {
        SeatCommand::SetDiplomacy {
            target_polity,
            action,
        } if action == "declare_war" => {
            if !gate(json!({ "gate": "declare_war" }))? {
                return Ok(());
            }
            if try_consume_mandate(world, polity_id, "declare_war", Some(target_polity), None) {
                return Ok(());
            }
            return Err(CoreError::InvalidAction(format!(
                "【议会宪制约束】议会共和制下内阁首辅无权单方宣战！请先向议会提交《交战授权法案》(propose_parliament_bill bill_kind=declare_war target_id={target_polity})，并在票数不足时通过 whip_parliament_vote 拉票通过后再执行宣战。"
            )));
        }
        SeatCommand::SetPollTaxTier { tier } => {
            let cur_tier = world
                .polities
                .get(polity_id)
                .map(|p| p.fiscal.poll_tax_tier)
                .unwrap_or(PollTaxTier::Medium);
            let cur_bp = poll_tax_rate_bp(&world.rules_cfg, cur_tier);
            let new_bp = poll_tax_rate_bp(&world.rules_cfg, *tier);
            if gate(json!({
                "gate": "tax",
                "new_bp": new_bp,
                "current_bp": cur_bp
            }))? {
                if try_consume_mandate(world, polity_id, "tax_reform", None, Some(new_bp)) {
                    return Ok(());
                }
                return Err(CoreError::InvalidAction(format!(
                    "【议会宪制约束】上调全国人头税（{cur_bp} bp -> {new_bp} bp）须获议会《财政加税授权法案》批准！请先执行 propose_parliament_bill bill_kind=tax_reform param_bp={new_bp}。"
                )));
            }
        }
        SeatCommand::SetSectorTax {
            sector,
            tax_bp,
            planet_id,
        } => {
            let clamped = (*tax_bp).clamp(
                0,
                world
                    .data()
                    .merged_json_root
                    .pointer("/governance/planetary_catalogs/slot_rules/sector_tax_max_bp")
                    .unwrap()
                    .as_u64()
                    .unwrap() as u16,
            );
            let cur_bp = if let Some(pid) = planet_id {
                world
                    .galaxy
                    .planets
                    .get(pid)
                    .map(|pl| {
                        super::planetary::effective_sector_tax_bp(world, polity_id, pl, *sector)
                    })
                    .unwrap_or_else(|| sector.default_tax_bp_with_data(world.data()))
            } else {
                world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.fiscal.sector_tax_bp.get(sector).copied())
                    .unwrap_or_else(|| sector.default_tax_bp_with_data(world.data()))
            };
            if gate(json!({
                "gate": "tax",
                "new_bp": clamped,
                "current_bp": cur_bp
            }))? {
                if try_consume_mandate(world, polity_id, "tax_reform", None, Some(clamped)) {
                    return Ok(());
                }
                return Err(CoreError::InvalidAction(format!(
                    "【议会宪制约束】上调{}企业税率（{cur_bp} bp -> {clamped} bp）须获议会《财政加税授权法案》批准！请先执行 propose_parliament_bill bill_kind=tax_reform param_bp={clamped}。",
                    sector.zh_name()
                )));
            }
        }
        SeatCommand::SetCorpTaxRate { new_tax_bp } => {
            if polity_id == world.player_polity_id
                && gate(json!({
                    "gate": "tax",
                    "new_bp": new_tax_bp,
                    "current_bp": world.charter.corp_tax_bp
                }))?
            {
                if try_consume_mandate(world, polity_id, "tax_reform", None, Some(*new_tax_bp)) {
                    return Ok(());
                }
                return Err(CoreError::InvalidAction(format!(
                    "【议会宪制约束】上调特许船厂企业税率（{} bp -> {} bp）须获议会《财政加税授权法案》批准！请先执行 propose_parliament_bill bill_kind=tax_reform param_bp={}。",
                    world.charter.corp_tax_bp, new_tax_bp, new_tax_bp
                )));
            }
        }
        SeatCommand::SetPlanetTax {
            planet_id,
            use_empire_default,
            poll_tax_tier,
            industry_tax_bp,
            consumption_tax_goods,
        } => {
            if !*use_empire_default {
                if let Some(pl) = world.galaxy.planets.get(planet_id) {
                    let cur_poll_tier = if pl.tax.use_empire_default {
                        world
                            .polities
                            .get(polity_id)
                            .map(|p| p.fiscal.poll_tax_tier)
                            .unwrap_or(PollTaxTier::Medium)
                    } else {
                        pl.tax.poll_tax_tier
                    };
                    let cur_poll_bp = poll_tax_rate_bp(&world.rules_cfg, cur_poll_tier);
                    let new_poll_bp = poll_tax_rate_bp(&world.rules_cfg, *poll_tax_tier);
                    let cur_ind_bp = if pl.tax.use_empire_default {
                        regime_rules(world)["parliament"]["default_industry_bp"]
                            .as_u64()
                            .unwrap() as u16
                    } else {
                        pl.tax.industry_tax_bp
                    };
                    let new_ind_bp = (*industry_tax_bp).clamp(
                        0,
                        world
                            .data()
                            .merged_json_root
                            .pointer("/governance/planetary_catalogs/slot_rules/sector_tax_max_bp")
                            .unwrap()
                            .as_u64()
                            .unwrap() as u16,
                    );
                    let adds_cons_tax = consumption_tax_goods
                        .iter()
                        .any(|g| !pl.tax.consumption_tax_goods.contains(g));
                    let target_bp = new_poll_bp.max(new_ind_bp);
                    if gate(json!({
                        "gate": "tax",
                        "new_bp": new_poll_bp,
                        "current_bp": cur_poll_bp,
                        "new_ind_bp": new_ind_bp,
                        "current_ind_bp": cur_ind_bp,
                        "adds_consumption": adds_cons_tax
                    }))? {
                        if try_consume_mandate(
                            world,
                            polity_id,
                            "tax_reform",
                            None,
                            Some(target_bp),
                        ) {
                            return Ok(());
                        }
                        return Err(CoreError::InvalidAction(format!(
                            "【议会宪制约束】上调行星 `{planet_id}` 地方税率或加征消费税须获议会《财政加税授权法案》批准！请先执行 propose_parliament_bill bill_kind=tax_reform param_bp={target_bp}。"
                        )));
                    }
                }
            }
        }
        SeatCommand::ToggleConsumptionTax {
            resource_id,
            enabled,
        } if *enabled => {
            let already_on = world
                .polities
                .get(polity_id)
                .is_some_and(|p| p.fiscal.consumption_tax_goods.contains(resource_id));
            if gate(json!({
                "gate": "tax",
                "adds_consumption": !already_on
            }))? {
                if try_consume_mandate(world, polity_id, "tax_reform", None, None) {
                    return Ok(());
                }
                return Err(CoreError::InvalidAction(format!(
                    "【议会宪制约束】全国加征 `{resource_id}` 消费税须获议会《财政加税授权法案》批准！请先执行 propose_parliament_bill bill_kind=tax_reform。"
                )));
            }
        }
        SeatCommand::SetGovernorRetention {
            planet_id,
            local_retention_bp,
        } => {
            let cur_ret = world
                .governance
                .planets
                .get(planet_id)
                .and_then(|rec| match rec.governance {
                    PlanetGovernance::AppointedGov {
                        local_retention_bp: r,
                        ..
                    } => Some(r),
                    _ => None,
                })
                .unwrap_or(
                    regime_rules(world)["transition"]["retention_reset_bp"]
                        .as_u64()
                        .unwrap() as u16,
                );
            if gate(json!({
                "gate": "retention",
                "new_bp": local_retention_bp,
                "current_bp": cur_ret
            }))? {
                if try_consume_mandate(world, polity_id, "tax_reform", None, None) {
                    return Ok(());
                }
                return Err(CoreError::InvalidAction(format!(
                    "【议会宪制约束】议会共和制下削减行星省 `{planet_id}` 地方留存（{cur_ret} bp -> {local_retention_bp} bp）须获议会《财政税改法案》批准！"
                )));
            }
        }
        SeatCommand::SetGovernorShipyardShutdown {
            planet_id,
            shutdown,
        } if *shutdown => {
            if !gate(json!({ "gate": "shutdown_yard" }))? {
                return Ok(());
            }
            if try_consume_mandate(world, polity_id, "shipyard_regulation", None, None) {
                return Ok(());
            }
            return Err(CoreError::InvalidAction(format!(
                "【议会宪制约束】议会共和制下内阁首辅无权单方查封行星省 `{planet_id}` 地方船厂！请先向议会提交《战略船厂管制法案》(propose_parliament_bill bill_kind=shipyard_regulation)。"
            )));
        }
        SeatCommand::SettleSystem { mode, .. }
            if mode.trim().eq_ignore_ascii_case("feudal_fief") =>
        {
            if !gate(json!({ "gate": "feudal_fief" }))? {
                return Ok(());
            }
            return Err(CoreError::InvalidAction(
                "【议会宪制约束】议会共和制禁止以封建分封模式开拓殖民星；请改用省督委任 (appointed_gov) 或直辖模式。".into(),
            ));
        }
        SeatCommand::RevokeHouse { .. } => {
            if !gate(json!({ "gate": "revoke_house" }))? {
                return Ok(());
            }
            return Err(CoreError::InvalidAction(
                "【议会宪制约束】议会共和制已废除封建世袭爵位与君主专断削藩权；各行星省受《联省共和宪章》保护。".into(),
            ));
        }
        SeatCommand::EnfeoffNoble { .. } => {
            if !gate(json!({ "gate": "enfeoff_noble" }))? {
                return Ok(());
            }
            return Err(CoreError::InvalidAction(
                "【议会宪制约束】议会共和制禁止恢复封建世袭分封；请委任有任期的行星省流官执政官 (appoint_governor)。".into(),
            ));
        }
        _ => {}
    }
    Ok(())
}

/// Enforces the `ParliamentaryRepublic` Open Procurement Mandate (`open_procurement_mandate = true`,
/// `imperial_yard_preference_cap_bp = 250` vs `1,800` under `FeudalEmpire`) when awarding naval RFQs.
pub fn enforce_parliament_rfq_award_gate(
    world: &mut WorldV2,
    polity_id: &str,
    contract_id: &str,
    to_corp: bool,
) -> Result<(), CoreError> {
    if !to_corp || polity_regime(world, polity_id) != RegimeKind::ParliamentaryRepublic {
        return Ok(());
    }
    let charter_open_proc = world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| ps.charter.open_procurement_mandate);
    let Some(st) = world.governance.regime_book.polities.get(polity_id) else {
        return Ok(());
    };
    if !st.parliament.open_procurement_mandate && !charter_open_proc {
        return Ok(());
    }
    let pref_cap_bp = i64::from(st.parliament.imperial_yard_preference_cap_bp);

    let Some(tender) = world.contracts.tenders.get(contract_id) else {
        return Ok(());
    };
    if !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted) {
        return Ok(());
    }
    let Some(corp_price) = tender.corp_quote_unit_price else {
        return Ok(());
    };

    // Check if competitive NPC/regional yard anchor can validly fulfill the tender spec.
    let now_day = world.clock.day;
    let npc_unit_price = tender.npc_anchor.unit_price;
    let npc_can_fulfill = npc_unit_price <= tender.spec.price_cap_per_ship
        && tender.npc_anchor.specs.delta_v_milli >= tender.spec.min_delta_v_milli
        && now_day
            + u64::from(tender.npc_anchor.delivery_days_per_ship) * u64::from(tender.spec.quantity)
            <= tender.spec.deadline_day;

    if !npc_can_fulfill {
        return Ok(());
    }

    // Fair open-competition ceiling: `npc_anchor.unit_price * (10_000 + pref_cap_bp) / 10_000`.
    let max_fair_price = npc_unit_price.mul_bp_floor(10_000 + pref_cap_bp);
    if corp_price > max_fair_price {
        if try_consume_mandate(world, polity_id, "shipyard_regulation", None, None) {
            return Ok(());
        }
        return Err(CoreError::InvalidAction(format!(
            "【议会公开军购法案约束】议会共和制实行公开公平竞标（嫡系溢价上限仅 {} bp = {} Cr），特许公司报价 {} Cr 高于竞标基准 {} Cr！请要求公司降价，或向议会提交《战略军工定向授标豁免法案》(propose_parliament_bill bill_kind=shipyard_regulation param_bp=600)。",
            pref_cap_bp,
            fmt_milli_int(max_fair_price),
            fmt_milli_int(corp_price),
            fmt_milli_int(npc_unit_price)
        )));
    }
    Ok(())
}

// ============================= 9. Daily & Monthly Simulation Hooks =============================

/// Daily check:
/// 1. Expire ignored `PeacePetition`s if `world.clock.day > expires_day` while war continues
///    (spiking `+2,400 bp` grievance across signatories & setting `legitimacy_crisis = true`).
/// 2. Expire stale `ParliamentBill`s.
/// 3. Resolve Civil-War capital capture (`Usurpation` transition with `game_over_reason == None`)
///    or loyalist civil-war victory reunification!
pub fn step_rebellion_regime_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;

    // 1. Check expired pending PeacePetitions.
    let expired_indices: Vec<(usize, PolityId, PolityId)> = world
        .governance
        .regime_book
        .peace_petitions
        .iter()
        .enumerate()
        .filter_map(|(idx, p)| {
            if p.status == PeacePetitionStatus::Pending && now_day > p.expires_day {
                Some((idx, p.polity_id.clone(), p.war_target_polity.clone()))
            } else {
                None
            }
        })
        .collect();

    for (idx, pid, war_target) in expired_indices {
        let still_at_war = world
            .polities
            .get(&pid)
            .and_then(|p| p.diplomacy.get(&war_target))
            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        if still_at_war {
            let grievance = world
                .luts()
                .rule_i64("/rebellion_daily/reject_grievance_bp", 0)
                as i32;
            let hit = world
                .luts()
                .rule_i64("/rebellion_daily/reject_loyalty_hit_bp", 0) as i32;
            let msg = apply_petition_rejection_penalty(world, &pid, idx, true, grievance, hit)?;
            notes.push(msg);
        } else {
            world.governance.regime_book.peace_petitions[idx].status =
                PeacePetitionStatus::Accepted;
        }
    }

    // 2. Expire old open Parliament bills.
    for st in world.governance.regime_book.polities.values_mut() {
        for bill in &mut st.parliament.active_bills {
            if bill.status == ParliamentBillStatus::OpenForVote && now_day > bill.expires_day {
                bill.status = ParliamentBillStatus::Expired;
            }
        }
    }

    // 3. Check active civil wars for capital capture -> Usurpation OR rebel defeat!
    let cw_records: Vec<ActiveCivilWarRecord> = world
        .governance
        .regime_book
        .active_civil_wars
        .values()
        .cloned()
        .collect();

    let swarm_existential =
        world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
    for cw in cw_records {
        if swarm_existential {
            reunify_civil_war_polity(world, &cw.rebel_polity_id, &cw.parent_polity_id)?;
            world
                .governance
                .regime_book
                .active_civil_wars
                .remove(&cw.rebel_polity_id);
            let calm_g = world
                .luts()
                .rule_i64("/rebellion_daily/transition/grievance_bp", 600)
                as u16;
            let hids: Vec<String> = world
                .governance
                .houses
                .values()
                .filter(|h| h.polity_id == cw.parent_polity_id)
                .map(|h| h.id.clone())
                .collect();
            for hid in hids {
                if let Some(h) = world.governance.houses.get_mut(&hid) {
                    h.stance = HouseStance::Loyal;
                }
                world
                    .governance
                    .regime_book
                    .house_grievance_bp
                    .insert(hid, calm_g);
            }
            let pids: Vec<String> = world
                .galaxy
                .planets
                .values()
                .filter(|p| p.owner_polity.as_deref() == Some(cw.parent_polity_id.as_str()))
                .map(|p| p.id.clone())
                .collect();
            for pl_id in pids {
                world
                    .governance
                    .regime_book
                    .planet_grievance_bp
                    .insert(pl_id, calm_g);
            }
            notes.push(format!(
                "【共御虫潮 · 停止内战】深空噬星虫潮全面入侵，叛军派系 `{}` 与母国 `{}` 达成国难特赦停火，全军重新合流共抗母巢！",
                cw.rebel_polity_id, cw.parent_polity_id
            ));
            continue;
        }
        let parent_cap_occupied_by_rebel = world
            .polities
            .get(&cw.parent_polity_id)
            .and_then(|p| world.galaxy.systems.get(&p.capital_system_id))
            .is_some_and(|sys| sys.occupied_by.as_deref() == Some(cw.rebel_polity_id.as_str()));

        let rebel_cap_occupied_by_parent = world
            .polities
            .get(&cw.rebel_polity_id)
            .and_then(|p| world.galaxy.systems.get(&p.capital_system_id))
            .is_some_and(|sys| sys.occupied_by.as_deref() == Some(cw.parent_polity_id.as_str()));

        if parent_cap_occupied_by_rebel {
            reunify_civil_war_polity(world, &cw.rebel_polity_id, &cw.parent_polity_id)?;
            world
                .governance
                .regime_book
                .active_civil_wars
                .remove(&cw.rebel_polity_id);
            let msg = apply_usurpation_inner(
                world,
                &cw.parent_polity_id,
                &cw.leader_kind,
                cw.leader_house_name,
                &cw.ally_houses,
                false,
            )?;
            notes.push(msg);
        } else if rebel_cap_occupied_by_parent {
            reunify_civil_war_polity(world, &cw.rebel_polity_id, &cw.parent_polity_id)?;
            world
                .governance
                .regime_book
                .active_civil_wars
                .remove(&cw.rebel_polity_id);
            notes.push(format!(
                "【平定内战】中央军攻克叛军首府，平定内战派系 `{}` 并收回全部叛乱行星！",
                cw.rebel_polity_id
            ));
        }
    }

    Ok(notes)
}

/// Reunify a temporary civil-war rebel polity back into `parent_polity_id` with 100% SFC I1–I4
/// (`close_account` on every temporary rebel account) and 100% conserved `PlanetPopPool` & `OriginCohort`.
fn reunify_civil_war_polity(
    world: &mut WorldV2,
    rebel_polity_id: &str,
    parent_polity_id: &str,
) -> Result<(), CoreError> {
    reconcile_or_migrate_ship_cohorts(world);

    // 1. Sweep & close all 3 temporary sovereign accounts of `rebel_polity_id`.
    for (from_acc, to_acc, label) in [
        (
            AccountId::Polity(rebel_polity_id.to_string()),
            AccountId::Polity(parent_polity_id.to_string()),
            "内战终结国库合流",
        ),
        (
            AccountId::Households(rebel_polity_id.to_string()),
            AccountId::Households(parent_polity_id.to_string()),
            "内战终结民间家计合流",
        ),
        (
            AccountId::DomesticCorpPool(rebel_polity_id.to_string()),
            AccountId::DomesticCorpPool(parent_polity_id.to_string()),
            "内战终结工商资金池合流",
        ),
    ] {
        let bal = world.ledger.balance(&from_acc);
        if bal.raw() > 0 {
            world
                .ledger
                .transfer(from_acc.clone(), to_acc, bal, label, None)?;
        }
        if world.ledger.balances.contains_key(&from_acc) {
            world.ledger.close_account(&from_acc)?;
        }
    }
    let survey_acc = AccountId::SurveyAgency(rebel_polity_id.to_string());
    if world.ledger.balances.contains_key(&survey_acc) {
        let sbal = world.ledger.balance(&survey_acc);
        if sbal.raw() > 0 {
            world.ledger.transfer(
                survey_acc.clone(),
                AccountId::Polity(parent_polity_id.to_string()),
                sbal,
                "内战终结勘探署经费合流",
                None,
            )?;
        }
        world.ledger.close_account(&survey_acc)?;
    }
    world.survey_agencies.remove(rebel_polity_id);

    // 2. Return systems, planets, houses, governors, ships, stocks, pop_pools, and fleets.
    for sys in world.galaxy.systems.values_mut() {
        if sys.owner_polity.as_deref() == Some(rebel_polity_id) {
            sys.owner_polity = Some(parent_polity_id.to_string());
        }
        if sys.occupied_by.as_deref() == Some(rebel_polity_id)
            || sys.occupied_by.as_deref() == Some(parent_polity_id)
        {
            sys.occupied_by = None;
        }
        sys.surveyed_by.remove(rebel_polity_id);
    }
    let parent_cap_sys = world.polities[parent_polity_id].capital_system_id.clone();
    let mut returned_planets = Vec::new();
    for pl in world.galaxy.planets.values_mut() {
        if pl.owner_polity.as_deref() == Some(rebel_polity_id) {
            pl.owner_polity = Some(parent_polity_id.to_string());
            returned_planets.push(pl.id.clone());
        }
    }
    for house in world.governance.houses.values_mut() {
        if house.polity_id == rebel_polity_id {
            house.polity_id = parent_polity_id.to_string();
        }
    }
    for gov in world.governance.governors.values_mut() {
        if gov.polity_id == rebel_polity_id {
            gov.polity_id = parent_polity_id.to_string();
        }
    }
    for yard in world.contracts.regional_shipyards.yards.values_mut() {
        if yard.polity_id == rebel_polity_id || returned_planets.contains(&yard.planet_id) {
            yard.polity_id = parent_polity_id.to_string();
        }
    }
    for corp in world.corps.values_mut() {
        if corp.host_polity_id == rebel_polity_id {
            corp.host_polity_id = parent_polity_id.to_string();
        }
    }
    for vendor in world.contracts.patent_ecosystem.vendors.values_mut() {
        if vendor.home_polity_id == rebel_polity_id {
            vendor.home_polity_id = parent_polity_id.to_string();
        }
    }

    let ship_ids: Vec<String> = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == OwnerId::Polity(rebel_polity_id.to_string()))
        .map(|s| s.id.clone())
        .collect();
    let parent_owner = OwnerId::Polity(parent_polity_id.to_string());
    for sid in ship_ids {
        world
            .assets
            .transfer_ship_owner(&sid, parent_owner.clone())?;
        crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
            world,
            &sid,
            &parent_owner,
        );
    }

    let stock_moves: Vec<(OwnerId, LocationId, ItemKey, Milli, OwnerId)> = world
        .assets
        .stocks
        .iter()
        .filter_map(|(k, &qty)| {
            if k.lien.is_some() || qty.raw() <= 0 {
                return None;
            }
            if k.owner == OwnerId::Market(rebel_polity_id.to_string()) {
                Some((
                    k.owner.clone(),
                    k.location.clone(),
                    k.item.clone(),
                    qty,
                    OwnerId::Market(parent_polity_id.to_string()),
                ))
            } else if k.owner == OwnerId::Polity(rebel_polity_id.to_string()) {
                Some((
                    k.owner.clone(),
                    k.location.clone(),
                    k.item.clone(),
                    qty,
                    OwnerId::Polity(parent_polity_id.to_string()),
                ))
            } else {
                None
            }
        })
        .collect();
    for (fo, loc, item, qty, to) in stock_moves {
        world
            .assets
            .transfer_stock(&fo, &loc, None, to, loc.clone(), None, &item, qty)?;
    }

    if let Some(rebel_pol) = world.polities.remove(rebel_polity_id) {
        if let Some(parent_pol) = world.polities.get_mut(parent_polity_id) {
            parent_pol.capital_occupied_months = 0;
            for (pl_id, pool) in rebel_pol.pop_pools {
                crate::v2::ship_cohorts::merge_planet_pop_pool(
                    &mut parent_pol.pop_pools,
                    pl_id,
                    pool,
                );
            }
            for pl_id in returned_planets {
                parent_pol.fiscal.planet_routing.insert(
                    pl_id,
                    PlanetaryResourceRouting {
                        depot_system_id: parent_cap_sys.clone(),
                        store_depot_bp: 0,
                        sell_domestic_bp: 10_000,
                        export_intl_bp: 0,
                    },
                );
            }
            for (fid, mut flt) in rebel_pol.fleets {
                flt.owner_polity = parent_polity_id.to_string();
                flt.route.clear();
                flt.travel_days_left = 0;
                parent_pol.fleets.insert(fid, flt);
            }
        }
    }

    for pol in world.polities.values_mut() {
        pol.diplomacy.remove(rebel_polity_id);
    }
    world
        .battles
        .retain(|b| b.attacker_polity != rebel_polity_id && b.defender_polity != rebel_polity_id);
    world
        .ledger
        .wars
        .retain(|_, w| w.initiator != rebel_polity_id && w.defender != rebel_polity_id);
    world.markets.domestic.remove(rebel_polity_id);
    world.society.polities.remove(rebel_polity_id);
    world
        .governance
        .regime_book
        .polities
        .remove(rebel_polity_id);

    super::governance::refresh_capital_distances(world);
    world.ledger.verify_invariants()?;
    verify_all_ship_cohorts_conserved(world)?;
    Ok(())
}

/// Monthly macro boundary settlement for Phase 4C:
/// 1. Accumulates monthly grievance drivers (Tax / Retention Oppression, Shutdown Shipyards,
///    Legitimacy Crisis) or cools grievances under benevolent governance.
/// 2. Allows funded, industrially closed-loop dissatisfied Governor provinces to train local
///    guard reserves and commission real paid provincial defense vessels (`0` thin-air spawns!).
/// 3. Evaluates low-war-support / high-fatigue `PeacePetition` submissions.
/// 4. Runs the deterministic `UndergroundPact` closed-loop graph solver and triggers any
///    `ClosedLoopReady` pacts (`Secession` or `Usurpation`).
#[derive(Default)]
struct PreRebellionPolityEval {
    grievance: Option<(Value, Value)>,
    peace_politics: Option<(Value, Value)>,
    pact_solve: Option<(Value, Value)>,
    closed_loop: Option<(Value, Value)>,
    ready_politics: Option<(Value, Value)>,
}

pub fn settle_rebellion_and_parliament_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let polity_ids: Vec<PolityId> = world.polities.keys().cloned().collect();
    let cand_pids: Vec<PolityId> = polity_ids
        .iter()
        .filter(|pid| {
            !crate::v2::wild_factions::is_non_civilized_polity(pid)
                && world.polities.get(*pid).is_some_and(|p| !p.defeated)
                && !world
                    .governance
                    .regime_book
                    .active_civil_wars
                    .contains_key(*pid)
        })
        .cloned()
        .collect();
    if cand_pids.is_empty() {
        return Ok(notes);
    }

    let data_arc = world.data_arc();
    let mob_rules = eval_data_lua_policy(
        &data_arc,
        "world/parliament_rebellion.lua",
        "evaluate_closed_loop_and_pact",
        &json!({ "op": "mobilization" }),
    )?;
    let any_war_for_petition = cand_pids.iter().any(|pid| {
        active_external_war_target(world, pid).is_some_and(|wt| {
            !world.governance.regime_book.peace_petitions.iter().any(|p| {
                &p.polity_id == pid
                    && p.war_target_polity == wt
                    && p.status == PeacePetitionStatus::Pending
            })
        })
    });
    let mut cached_pet_rules: Option<Value> = if any_war_for_petition {
        Some(eval_data_lua_policy(
            &data_arc,
            "world/parliament_rebellion.lua",
            "evaluate_closed_loop_and_pact",
            &json!({ "op": "petition_rules" }),
        )?)
    } else {
        None
    };

    // Wave 1: Pre-evaluate `evaluate_monthly_grievances` in parallel across eligible polities (`>= 2`).
    let grievance_tasks: Vec<(PolityId, Value)> = cand_pids
        .iter()
        .filter_map(|pid| Some((pid.clone(), build_monthly_grievances_ctx(world, pid)?)))
        .collect();
    let wave1_grievances: BTreeMap<PolityId, (Value, Value)> = if grievance_tasks.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&grievance_tasks, |(pid, ctx)| {
            let out = eval_data_lua_policy(
                &data_arc,
                "world/parliament_rebellion.lua",
                "evaluate_monthly_grievances",
                ctx,
            )
            .expect("monthly grievances");
            (pid.clone(), (ctx.clone(), out))
        })
        .into_iter()
        .collect()
    } else {
        grievance_tasks
            .into_iter()
            .map(|(pid, ctx)| {
                let out = eval_data_lua_policy(
                    &data_arc,
                    "world/parliament_rebellion.lua",
                    "evaluate_monthly_grievances",
                    &ctx,
                )
                .expect("monthly grievances");
                (pid, (ctx, out))
            })
            .collect()
    };

    // Wave 2: Using predicted post-grievance state, pre-evaluate `pact_solve` (+ `closed_loop` & `evaluate_polity_politics`) in parallel!
    let world_ref: &WorldV2 = &*world;
    let eval_wave2_one = |pid: &PolityId| -> (PolityId, PreRebellionPolityEval) {
        let world = world_ref;
        let mut ev = PreRebellionPolityEval::default();
        let mut house_ov: BTreeMap<HouseId, u16> = BTreeMap::new();
        let mut planet_ov: BTreeMap<PlanetId, u16> = BTreeMap::new();
        if let Some((g_ctx, g_out)) = wave1_grievances.get(pid) {
            if let Some(arr) = g_out["results"].as_array() {
                for change in arr {
                    let delta = change["delta_bp"].as_i64().unwrap_or(0) as i32;
                    if delta == 0 {
                        continue;
                    }
                    if change["gov_kind"] == "feudal_fief" {
                        if let Some(hid) = change["house_id"].as_str() {
                            let cur = house_ov
                                .get(hid)
                                .copied()
                                .or_else(|| {
                                    world.governance.regime_book.house_grievance_bp.get(hid).copied()
                                })
                                .unwrap_or(0) as i32;
                            house_ov.insert(hid.to_string(), clamp_bp(cur + delta));
                        }
                    } else if let Some(pl_id) = change["planet_id"].as_str() {
                        let cur = planet_ov
                            .get(pl_id)
                            .copied()
                            .or_else(|| {
                                world
                                    .governance
                                    .regime_book
                                    .planet_grievance_bp
                                    .get(pl_id)
                                    .copied()
                            })
                            .unwrap_or(0) as i32;
                        planet_ov.insert(pl_id.to_string(), clamp_bp(cur + delta));
                    }
                }
            }
            ev.grievance = Some((g_ctx.clone(), g_out.clone()));
        }

        if let Some(ref pet_r) = cached_pet_rules {
            if let Some((_, _, _, support_bp, max_fat, _, _, _)) =
                build_peace_petition_scan(world, pid, pet_r)
            {
                let p_ctx = json!({
                    "at_war": true,
                    "war_support_bp": support_bp,
                    "max_planet_fatigue_bp": max_fat
                });
                if let Ok(p_out) = eval_data_lua_policy(
                    &data_arc,
                    "world/parliament_rebellion.lua",
                    "evaluate_polity_politics",
                    &p_ctx,
                ) {
                    ev.peace_politics = Some((p_ctx, p_out));
                }
            }
        }

        if let Some((dis_pl, dis_hs, pact_ctx)) =
            build_pact_solve_ctx_with_overrides(world, pid, Some(&house_ov), Some(&planet_ov))
        {
            let solve = eval_data_lua_policy(
                &data_arc,
                "world/parliament_rebellion.lua",
                "evaluate_closed_loop_and_pact",
                &pact_ctx,
            )
            .expect("pact solver");
            if solve["valid"] == true {
                let cl_ctx = build_closed_loop_ctx(world, pid, &dis_pl, &dis_hs);
                let cl_out = eval_data_lua_policy(
                    &data_arc,
                    "world/parliament_rebellion.lua",
                    "evaluate_closed_loop_and_pact",
                    &cl_ctx,
                )
                .expect("closed loop");
                let cl_status = parse_closed_loop_status(&cl_out);
                if cl_status.is_complete() {
                    let is_rep = polity_regime(world, pid) == RegimeKind::ParliamentaryRepublic;
                    let at_war = active_external_war_target(world, pid).is_some();
                    let war_sup = super::policy::support_bp(world, pid);
                    let max_fat = world
                        .ledger
                        .mobilization
                        .get(pid)
                        .map(|b| {
                            b.policy
                                .planets
                                .iter()
                                .filter(|(pl_id, _)| {
                                    world.galaxy.planets.get(*pl_id).is_some_and(|p| {
                                        p.owner_polity.as_deref() == Some(pid.as_str())
                                    })
                                })
                                .map(|(_, pr)| pr.fatigue_bp)
                                .max()
                                .unwrap_or(0)
                        })
                        .unwrap_or(0);
                    let mut g_sum: i64 = 0;
                    let mut g_cnt: i64 = 0;
                    let mut gov_cnt: i64 = 0;
                    let mut nob_cnt: i64 = 0;
                    for pl_id in &dis_pl {
                        match world.governance.planets.get(pl_id).map(|r| &r.governance) {
                            Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
                                nob_cnt += 1;
                                let g = house_ov
                                    .get(house_id)
                                    .copied()
                                    .or_else(|| {
                                        world
                                            .governance
                                            .regime_book
                                            .house_grievance_bp
                                            .get(house_id)
                                            .copied()
                                    })
                                    .unwrap_or(0);
                                g_sum += i64::from(g);
                                g_cnt += 1;
                            }
                            Some(PlanetGovernance::AppointedGov { .. }) => {
                                gov_cnt += 1;
                                let g = planet_ov
                                    .get(pl_id)
                                    .copied()
                                    .or_else(|| {
                                        world
                                            .governance
                                            .regime_book
                                            .planet_grievance_bp
                                            .get(pl_id)
                                            .copied()
                                    })
                                    .unwrap_or(0);
                                g_sum += i64::from(g);
                                g_cnt += 1;
                            }
                            _ => {}
                        }
                    }
                    let avg_g = if g_cnt > 0 { g_sum / g_cnt } else { 0 };
                    let soc_fx_w2 =
                        crate::v2::society::effects::authoritative_polity_effects(world, pid);
                    let pol_ctx = json!({
                        "is_republic": is_rep,
                        "at_war": at_war,
                        "war_support_bp": war_sup,
                        "max_planet_fatigue_bp": max_fat,
                        "pact_member_count": dis_pl.len() as i64,
                        "pact_avg_grievance_bp": avg_g,
                        "pact_has_closed_supply_loop": true,
                        "governor_member_count": gov_cnt,
                        "noble_member_count": nob_cnt,
                        "unrest_tolerance_bp": soc_fx_w2.hooks.unrest_tolerance_bp,
                        "risk_tolerance_bp": soc_fx_w2.theta_bp[5],
                        "literate_plus_bp": soc_fx_w2.hooks.literate_plus_bp,
                        "edu_openness_bp": soc_fx_w2.hooks.edu_openness_bp,
                    });
                    if let Ok(pol_out) = eval_data_lua_policy(
                        &data_arc,
                        "world/parliament_rebellion.lua",
                        "evaluate_polity_politics",
                        &pol_ctx,
                    ) {
                        ev.ready_politics = Some((pol_ctx, pol_out));
                    }
                }
                ev.closed_loop = Some((cl_ctx, cl_out));
            }
            ev.pact_solve = Some((pact_ctx, solve));
        }
        (pid.clone(), ev)
    };
    let pre_by_polity: BTreeMap<PolityId, PreRebellionPolityEval> = if cand_pids.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&cand_pids, eval_wave2_one)
            .into_iter()
            .collect()
    } else {
        cand_pids.iter().map(eval_wave2_one).collect()
    };

    for pid in polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(&pid)
            || !world.polities.contains_key(&pid)
            || world.polities[&pid].defeated
        {
            continue;
        }
        if world
            .governance
            .regime_book
            .active_civil_wars
            .contains_key(&pid)
        {
            continue;
        }
        ensure_polity_regime_initialized(world, &pid);

        if polity_has_assembly(world, &pid) {
            recompute_parliament_apportionment(world, &pid);
        }

        let pre_ev = pre_by_polity.get(&pid);

        // 1. Monthly Grievance Drift across NobleHouses & AppointedGov planets
        settle_polity_monthly_grievances_with_pre(
            world,
            &pid,
            pre_ev.and_then(|e| e.grievance.as_ref()),
        );

        // 2. Real paid provincial defense mobilization on industrial dissatisfied Governor worlds
        //    (strictly paid from `AccountId::LocalAdmin -> DomesticCorpPool` + real `PlanetPopPool`!)
        mobilize_dissatisfied_governor_defense_with_rules(world, &pid, &mob_rules)?;

        // 3. Check Low-War-Support / High-Fatigue PeacePetition
        notes.extend(check_and_issue_peace_petitions_with_pre(
            world,
            &pid,
            &mut cached_pet_rules,
            pre_ev.and_then(|e| e.peace_politics.as_ref()),
        ));

        // 4. Solve UndergroundPact closed-loop graph & trigger ClosedLoopReady pacts!
        update_underground_pacts_for_polity_with_pre(
            world,
            &pid,
            pre_ev.and_then(|e| e.pact_solve.as_ref()),
            pre_ev.and_then(|e| e.closed_loop.as_ref()),
        );
        if world
            .governance
            .regime_book
            .underground_pacts
            .values()
            .any(|p| p.polity_id == pid && p.stage == UndergroundPactStage::ClosedLoopReady)
        {
            if let Some(ctx) = politics_snapshot(world, &pid) {
                let politics = match pre_ev.and_then(|e| e.ready_politics.as_ref()) {
                    Some((pre_ctx, pre_out)) if pre_ctx == &ctx => pre_out.clone(),
                    _ => eval_world_lua_policy(
                        world,
                        "world/parliament_rebellion.lua",
                        "evaluate_polity_politics",
                        &ctx,
                    )?,
                };
                if politics["launch_rebellion"] == true {
                    notes.extend(trigger_ready_underground_pacts_with_rules(
                        world,
                        &pid,
                        Some(&mob_rules),
                    )?);
                }
            }
        }
    }

    Ok(notes)
}

fn build_monthly_grievances_ctx(world: &WorldV2, polity_id: &str) -> Option<Value> {
    let pol = world.polities.get(polity_id)?;
    let poll_tier = pol.fiscal.poll_tax_tier;
    let pol_city_tax_bp = pol.fiscal.city_consumption_tax_bp;
    let max_emp_sector_tax = pol.fiscal.sector_tax_bp.values().copied().max().unwrap_or(
        regime_rules(world)["parliament"]["default_industry_bp"]
            .as_u64()
            .unwrap() as u16,
    );
    let regime = polity_regime(world, polity_id);
    let has_assembly = polity_has_assembly(world, polity_id);
    let is_autocratic_feudal = regime == RegimeKind::FeudalEmpire && !has_assembly;
    let at_external_war = active_external_war_target(world, polity_id).is_some();
    let legitimacy_crisis = world
        .governance
        .regime_book
        .polities
        .get(polity_id)
        .is_some_and(|s| s.legitimacy_crisis);

    let min_pop = regime_rules(world)["monthly_grievance"]["burgher_min_pop"]
        .as_i64()
        .unwrap();
    let min_firm_lvl = regime_rules(world)["closed_loop"]["min_firm_level"]
        .as_u64()
        .unwrap() as u16;
    let mut planets = Vec::new();
    for (pl_id, rec) in &world.governance.planets {
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let pl_poll_tier = if pl.tax.use_empire_default {
            poll_tier
        } else {
            pl.tax.poll_tax_tier
        };
        let pl_max_sec_tax = if pl.tax.use_empire_default {
            max_emp_sector_tax
        } else {
            pl.tax
                .sector_tax_overrides
                .values()
                .copied()
                .max()
                .unwrap_or(pl.tax.industry_tax_bp)
        };
        let pl_city_tax = if pl.tax.use_empire_default {
            pol_city_tax_bp
        } else {
            pl.tax.city_consumption_tax_bp
        };
        let planet_fatigue_bp = world
            .ledger
            .mobilization
            .get(polity_id)
            .and_then(|b| b.policy.planets.get(pl_id))
            .map(|pr| pr.fatigue_bp)
            .unwrap_or(0);

        let mut item = json!({
            "planet_id": pl_id,
            "poll_tier": pl_poll_tier,
            "max_sec_tax_bp": pl_max_sec_tax,
            "city_tax_bp": pl_city_tax,
            "fatigue_bp": planet_fatigue_bp
        });
        match &rec.governance {
            PlanetGovernance::FeudalFief { house_id, due_bp } => {
                item["gov_kind"] = json!("feudal_fief");
                item["house_id"] = json!(house_id);
                item["due_bp"] = json!(due_bp);
            }
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => {
                let yard_shut = world
                    .governance
                    .regime_book
                    .shutdown_governor_shipyards
                    .contains(pl_id);
                let is_industrial_burgher_prov = is_autocratic_feudal && {
                    let has_ind = super::planetary::count_building(
                        &pl.dev,
                        PlanetBuildingKind::AlloyFoundry,
                    ) > 0
                        || super::planetary::count_building(
                            &pl.dev,
                            PlanetBuildingKind::HiTechFab,
                        ) > 0
                        || pl
                            .dev
                            .firms
                            .get(&FirmSector::HeavyAlloy)
                            .is_some_and(|f| !f.suspended && f.level >= min_firm_lvl)
                        || pl
                            .dev
                            .firms
                            .get(&FirmSector::HiTech)
                            .is_some_and(|f| !f.suspended && f.level >= min_firm_lvl)
                        || world
                            .contracts
                            .regional_shipyards
                            .yard_by_planet
                            .contains_key(pl_id);
                    pl.population >= min_pop && has_ind
                };
                item["gov_kind"] = json!("appointed_gov");
                item["local_retention_bp"] = json!(local_retention_bp);
                item["yard_shut"] = json!(yard_shut);
                item["is_industrial_burgher"] = json!(is_industrial_burgher_prov);
            }
            _ => continue,
        }
        planets.push(item);
    }
    if planets.is_empty() {
        return None;
    }
    let (turmoil_stage, regent_house_id, regent_ally_houses) = world
        .governance
        .regime_book
        .polities
        .get(polity_id)
        .map(|s| {
            (
                if s.turmoil_stage.is_empty() {
                    "stable".to_string()
                } else {
                    s.turmoil_stage.clone()
                },
                s.regent_house_id.clone().unwrap_or_default(),
                s.regent_ally_houses.iter().cloned().collect::<Vec<_>>(),
            )
        })
        .unwrap_or_else(|| ("stable".to_string(), String::new(), Vec::new()));
    Some(json!({
        "is_feudal_regime": is_autocratic_feudal,
        "at_external_war": at_external_war,
        "legitimacy_crisis": legitimacy_crisis,
        "turmoil_stage": turmoil_stage,
        "regent_house_id": regent_house_id,
        "regent_ally_houses": regent_ally_houses,
        "planets": planets
    }))
}

#[cfg(test)]
fn settle_polity_monthly_grievances(world: &mut WorldV2, polity_id: &str) {
    settle_polity_monthly_grievances_with_pre(world, polity_id, None);
}

fn settle_polity_monthly_grievances_with_pre(
    world: &mut WorldV2,
    polity_id: &str,
    pre: Option<&(Value, Value)>,
) {
    let Some(cur_ctx) = build_monthly_grievances_ctx(world, polity_id) else {
        return;
    };
    let changes = match pre {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => eval_world_lua_policy(
            world,
            "world/parliament_rebellion.lua",
            "evaluate_monthly_grievances",
            &cur_ctx,
        )
        .expect("monthly grievances"),
    };
    for change in changes["results"].as_array().unwrap() {
        let delta = change["delta_bp"].as_i64().unwrap() as i32;
        if delta == 0 {
            continue;
        }
        let reason = change["reason_zh"].as_str().unwrap();
        if change["gov_kind"] == "feudal_fief" {
            bump_house_grievance(world, change["house_id"].as_str().unwrap(), delta, reason);
        } else {
            bump_planet_grievance(world, change["planet_id"].as_str().unwrap(), delta, reason);
        }
    }
}

/// When an `AppointedGov` province has high grievance (`>= 4_500 bp`), an active non-shutdown
/// local shipyard + alloy foundry, real cash in `AccountId::LocalAdmin(pl_id)`, and real population
/// in `PlanetPopPool`, it trains real civilian reserves (`LocalAdmin -> Households`) and builds
/// up to 2 paid provincial defense corvettes (`LocalAdmin -> DomesticCorpPool`), strictly conserving
/// both money and natural persons!
#[cfg(test)]
fn mobilize_dissatisfied_governor_defense(
    world: &mut WorldV2,
    polity_id: &str,
) -> Result<(), CoreError> {
    let rules = pact_policy(world, json!({ "op": "mobilization" }))?;
    mobilize_dissatisfied_governor_defense_with_rules(world, polity_id, &rules)
}

fn mobilize_dissatisfied_governor_defense_with_rules(
    world: &mut WorldV2,
    polity_id: &str,
    rules: &Value,
) -> Result<(), CoreError> {
    let potential = rules["potential_member_grievance_bp"].as_u64().unwrap() as u16;
    let reserve = rules["reserve_target_persons"].as_i64().unwrap();
    let cost = Milli::from_int(rules["reserve_train_cost_cr"].as_i64().unwrap());
    let ship_cost = Milli::from_int(rules["corvette_cost_cr"].as_i64().unwrap());
    let (cap_sys, cap_planet) = match world.polities.get(polity_id) {
        Some(p) => (p.capital_system_id.clone(), p.capital_planet_id.clone()),
        None => return Ok(()),
    };
    let potential_coalition_members = world
        .governance
        .planets
        .iter()
        .filter(|(pl_id, rec)| {
            if *pl_id == &cap_planet {
                return false;
            }
            let is_op = world.galaxy.planets.get(*pl_id).is_some_and(|pl| {
                pl.owner_polity.as_deref() == Some(polity_id)
                    && pl.stage == ColonizationStage::Operational
            });
            if !is_op {
                return false;
            }
            match &rec.governance {
                PlanetGovernance::FeudalFief { house_id, .. } => {
                    world
                        .governance
                        .regime_book
                        .house_grievance_bp
                        .get(house_id)
                        .copied()
                        .unwrap_or(0)
                        >= potential
                }
                PlanetGovernance::AppointedGov { .. } => {
                    world
                        .governance
                        .regime_book
                        .planet_grievance_bp
                        .get(*pl_id)
                        .copied()
                        .unwrap_or(0)
                        >= potential
                }
                _ => false,
            }
        })
        .count();
    let min_members = world
        .data()
        .world_systems
        .rebellion_parliament
        .rebellion_min_members
        .max(1);
    if potential_coalition_members < min_members {
        return Ok(());
    }

    let candidate_planets: Vec<(PlanetId, String, String)> = world
        .governance
        .planets
        .iter()
        .filter_map(|(pl_id, rec)| {
            if !matches!(rec.governance, PlanetGovernance::AppointedGov { .. }) {
                return None;
            }
            let g = world
                .governance
                .regime_book
                .planet_grievance_bp
                .get(pl_id)
                .copied()
                .unwrap_or(0);
            if g < rules["mobilize_grievance_bp"].as_u64().unwrap() as u16
                || world
                    .governance
                    .regime_book
                    .shutdown_governor_shipyards
                    .contains(pl_id)
            {
                return None;
            }
            let pl = world.galaxy.planets.get(pl_id)?;
            if pl.owner_polity.as_deref() != Some(polity_id)
                || pl.stage != ColonizationStage::Operational
                || pl.system_id == cap_sys
            {
                return None;
            }
            let has_open_reg_yard = world
                .contracts
                .regional_shipyards
                .yards
                .values()
                .any(|y| y.planet_id == *pl_id && !y.is_shutdown_by_crown);
            let has_alloy_cap =
                super::planetary::count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry) > 0
                    || pl.dev.firms.get(&FirmSector::HeavyAlloy).is_some_and(|f| {
                        !f.suspended
                            && f.level
                                >= regime_rules(world)["closed_loop"]["min_firm_level"]
                                    .as_u64()
                                    .unwrap() as u16
                    });
            let has_prec_or_hub = super::planetary::civic_project_level(
                &pl.dev,
                ImperialProjectKind::OrbitalTradeHub,
            ) > 0
                || super::planetary::count_building(&pl.dev, PlanetBuildingKind::HiTechFab) > 0
                || pl.dev.firms.get(&FirmSector::HiTech).is_some_and(|f| {
                    !f.suspended
                        && f.level
                            >= regime_rules(world)["closed_loop"]["min_firm_level"]
                                .as_u64()
                                .unwrap() as u16
                });
            let has_built_yard_anchor =
                super::planetary::count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry) > 0
                    || super::planetary::count_building(&pl.dev, PlanetBuildingKind::HiTechFab) > 0
                    || super::planetary::civic_project_level(
                        &pl.dev,
                        ImperialProjectKind::OrbitalTradeHub,
                    ) > 0;
            let has_yard_infra =
                has_open_reg_yard || (has_built_yard_anchor && has_alloy_cap && has_prec_or_hub);
            if !has_yard_infra {
                return None;
            }
            Some((pl_id.clone(), pl.system_id.clone(), pl.name.clone()))
        })
        .collect();

    for (pl_id, sys_id, pl_name) in candidate_planets {
        let local_acc = AccountId::LocalAdmin(pl_id.clone());
        let mut bal = world.ledger.balance(&local_acc);

        // Step A: Train up to 180 naval reserve personnel from real `civilian_persons` (`LocalAdmin -> Households`).
        let need_reserve = world
            .polities
            .get(polity_id)
            .and_then(|p| p.pop_pools.get(&pl_id))
            .is_some_and(|pool| {
                (pool.naval_reserve_persons + pool.assigned_ship_persons) < reserve
                    && pool.civilian_persons >= rules["reserve_min_civ_persons"].as_i64().unwrap()
            });
        if need_reserve && bal >= cost {
            world.ledger.transfer(
                local_acc.clone(),
                AccountId::Households(polity_id.to_string()),
                cost,
                format!("{pl_name} 地方省防预备役实饷集训"),
                None,
            )?;
            bal -= cost;
            if let Some(pool) = world
                .polities
                .get_mut(polity_id)
                .and_then(|p| p.pop_pools.get_mut(&pl_id))
            {
                let drafted = reserve.min(pool.civilian_persons - reserve).max(0);
                pool.civilian_persons -= drafted;
                pool.naval_reserve_persons += drafted;
            }
        }

        // Step B: If fewer than 2 provincial defense ships exist in `sys_id`, commission 1 paid Corvette (`420 Cr`).
        let existing_sys_ships: usize = world
            .polities
            .get(polity_id)
            .map(|pol| {
                pol.fleets
                    .values()
                    .filter(|f| f.owner_house.is_none() && f.system_id == sys_id)
                    .map(|f| f.ship_ids.len())
                    .sum()
            })
            .unwrap_or(0);
        let specs = super::military::compute_frozen_blueprint_specs_for_data(
            world.data(),
            HullClass::Corvette,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        let crew_need = i64::from(specs.crew_nominal);
        let has_crew = world
            .polities
            .get(polity_id)
            .and_then(|p| p.pop_pools.get(&pl_id))
            .is_some_and(|pool| pool.naval_reserve_persons >= crew_need);

        if existing_sys_ships < rules["max_provincial_ships"].as_u64().unwrap() as usize
            && has_crew
            && bal >= ship_cost
        {
            world.ledger.transfer(
                local_acc,
                AccountId::DomesticCorpPool(polity_id.to_string()),
                ship_cost,
                format!("{pl_name} 地方船坞建造省防护卫舰采购款"),
                None,
            )?;
            let ship_id = world.ids.alloc("shp");
            let flt_id = world
                .polities
                .get(polity_id)
                .and_then(|pol| {
                    pol.fleets
                        .values()
                        .find(|f| f.owner_house.is_none() && f.system_id == sys_id)
                        .map(|f| f.id.clone())
                })
                .unwrap_or_else(|| {
                    let fid = world.ids.alloc("flt");
                    if let Some(pol) = world.polities.get_mut(polity_id) {
                        pol.fleets.insert(
                            fid.clone(),
                            FleetV2 {
                                id: fid.clone(),
                                name: format!("{pl_name}·总督辖区防卫舰队"),
                                owner_polity: polity_id.to_string(),
                                owner_house: None,
                                system_id: sys_id.clone(),
                                route: Vec::new(),
                                travel_days_left: 0,
                                ship_ids: Vec::new(),
                                doctrine: FleetDoctrine::PatrolEscort,
                                retreat_threshold_bp: rules["retreat_threshold_bp"]
                                    .as_u64()
                                    .unwrap()
                                    as u32,
                            },
                        );
                    }
                    fid
                });

            world.assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: format!("{pl_name}·省防护卫舰"),
                owner: OwnerId::Polity(polity_id.to_string()),
                blueprint_id: "bp_std_corvette".to_string(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(sys_id),
                fleet_id: Some(flt_id.clone()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })?;
            embark_persons_to_ship(
                world,
                polity_id,
                &pl_id,
                &ship_id,
                ShipCohortRole::NavalCrew,
                crew_need,
            )?;
            if let Some(flt) = world
                .polities
                .get_mut(polity_id)
                .and_then(|p| p.fleets.get_mut(&flt_id))
            {
                flt.ship_ids.push(ship_id);
            }
        }
    }
    Ok(())
}

// ============================= 10. Projection Builder (`project_regime_and_parliament`) =============================

pub fn project_regime_and_parliament(world: &WorldV2, seat: &Seat) -> ViewRegimeAndParliament {
    let (viewer_polity_id, is_lord) = match seat {
        Seat::Lord { polity_id } => (polity_id.clone(), true),
        Seat::Corp { corp_id } => {
            let host = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .unwrap_or_else(|| world.player_polity_id.clone());
            (host, false)
        }
        Seat::System => (world.player_polity_id.clone(), false),
    };

    let polity_name = world
        .polities
        .get(&viewer_polity_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| viewer_polity_id.clone());

    let st = world
        .governance
        .regime_book
        .polities
        .get(&viewer_polity_id)
        .cloned()
        .unwrap_or_else(|| PolityRegimeState {
            dynasty_name: format!("{polity_name}皇室"),
            ..PolityRegimeState::with_data(world.data())
        });

    let pref_bp = polity_imperial_yard_preference_bp(world, &viewer_polity_id);
    let mob_planets = world
        .ledger
        .mobilization
        .get(&viewer_polity_id)
        .map(|b| &b.policy.planets);

    let mut planet_seats = Vec::new();
    let mut total_seats: u16 = 0;
    for (pl_id, &seats) in &st.parliament.seats_by_planet {
        total_seats = total_seats.saturating_add(seats);
        let pl_name = world
            .galaxy
            .planets
            .get(pl_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| pl_id.clone());
        let fat = mob_planets
            .and_then(|m| m.get(pl_id))
            .map(|pr| pr.fatigue_bp)
            .unwrap_or(0);
        let griev = if is_lord {
            world
                .governance
                .regime_book
                .planet_grievance_bp
                .get(pl_id)
                .copied()
                .unwrap_or(0)
        } else {
            0
        };
        planet_seats.push(ViewParliamentPlanetSeat {
            planet_id: pl_id.clone(),
            planet_name: pl_name,
            seats,
            fatigue_bp: fat,
            grievance_bp: griev,
        });
    }
    for bloc in &st.parliament.industrial_blocs {
        total_seats = total_seats.saturating_add(bloc.seats);
    }
    let majority_seats = if total_seats > 0 {
        total_seats / 2 + 1
    } else {
        0
    };

    let active_bills: Vec<ViewParliamentBill> = st
        .parliament
        .active_bills
        .iter()
        .rev()
        .take(8)
        .map(|b| ViewParliamentBill {
            bill_id: b.bill_id.clone(),
            bill_kind: b.bill_kind.clone(),
            title_zh: b.title_zh.clone(),
            summary_zh: b.summary_zh.clone(),
            target_id: b.target_id.clone(),
            param_bp: b.param_bp,
            status: b.status,
            status_label_zh: b.status.label_zh().to_string(),
            total_seats: b.total_seats,
            majority_seats: b.majority_seats,
            yea_seats: b.yea_seats,
            nay_seats: b.nay_seats,
            undecided_seats: b.undecided_seats,
            grants_disbursed: b.grants_disbursed,
            whip_rounds: b.whip_rounds,
            expires_day: b.expires_day,
        })
        .collect();

    let now_day = world.clock.day;
    let active_mandate_tags: Vec<String> = st
        .parliament
        .approved_mandates
        .iter()
        .filter(|m| !m.consumed && m.expires_day >= now_day)
        .map(|m| match (&m.target_id, m.param_bp) {
            (Some(t), _) => format!("{}({})", m.bill_kind, t),
            (None, Some(bp)) => format!("{}({}bp)", m.bill_kind, bp),
            (None, None) => m.bill_kind.clone(),
        })
        .collect();

    // Strictly zero leakage of internal court grievances, peace petitions, or underground pacts to Corp!
    let mut grievances = Vec::new();
    let mut peace_petitions = Vec::new();
    let mut visible_underground_pacts = Vec::new();

    if is_lord {
        for (pl_id, rec) in &world.governance.planets {
            let Some(pl) = world.galaxy.planets.get(pl_id) else {
                continue;
            };
            if pl.owner_polity.as_deref() != Some(viewer_polity_id.as_str())
                || pl.stage != ColonizationStage::Operational
            {
                continue;
            }
            match &rec.governance {
                PlanetGovernance::FeudalFief { house_id, .. } => {
                    let g = world
                        .governance
                        .regime_book
                        .house_grievance_bp
                        .get(house_id)
                        .copied()
                        .unwrap_or(0);
                    let h_name = world
                        .governance
                        .houses
                        .get(house_id)
                        .map(|h| h.name.clone())
                        .unwrap_or_else(|| house_id.clone());
                    let drivers = world
                        .governance
                        .regime_book
                        .house_grievance_drivers
                        .get(house_id)
                        .cloned()
                        .unwrap_or_default();
                    grievances.push(ViewGrievanceEntry {
                        subject_kind: "noble_house".to_string(),
                        subject_id: house_id.clone(),
                        subject_name: h_name,
                        planet_id: pl_id.clone(),
                        planet_name: pl.name.clone(),
                        grievance_bp: g,
                        shipyard_shutdown: false,
                        drivers_zh: drivers,
                    });
                }
                PlanetGovernance::AppointedGov { gov_id, .. } => {
                    let g = world
                        .governance
                        .regime_book
                        .planet_grievance_bp
                        .get(pl_id)
                        .copied()
                        .unwrap_or(0);
                    let gov_name = world
                        .governance
                        .governors
                        .get(gov_id)
                        .map(|gv| gv.name.clone())
                        .unwrap_or_else(|| gov_id.clone());
                    let drivers = world
                        .governance
                        .regime_book
                        .planet_grievance_drivers
                        .get(pl_id)
                        .cloned()
                        .unwrap_or_default();
                    let shutdown = world
                        .governance
                        .regime_book
                        .shutdown_governor_shipyards
                        .contains(pl_id);
                    grievances.push(ViewGrievanceEntry {
                        subject_kind: "governor_planet".to_string(),
                        subject_id: gov_id.clone(),
                        subject_name: gov_name,
                        planet_id: pl_id.clone(),
                        planet_name: pl.name.clone(),
                        grievance_bp: g,
                        shipyard_shutdown: shutdown,
                        drivers_zh: drivers,
                    });
                }
                _ => {}
            }
        }
        grievances.sort_by(|a, b| {
            b.grievance_bp
                .cmp(&a.grievance_bp)
                .then_with(|| a.planet_id.cmp(&b.planet_id))
        });

        for p in world
            .governance
            .regime_book
            .peace_petitions
            .iter()
            .filter(|p| p.polity_id == viewer_polity_id)
            .rev()
            .take(6)
        {
            let target_name = world
                .polities
                .get(&p.war_target_polity)
                .map(|pol| pol.name.clone())
                .unwrap_or_else(|| p.war_target_polity.clone());
            let sig_planets: Vec<String> = p.signatory_planets.iter().cloned().collect();
            let sig_planet_names: Vec<String> = sig_planets
                .iter()
                .map(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(pid)
                        .map(|pl| pl.name.clone())
                        .unwrap_or_else(|| pid.clone())
                })
                .collect();
            let sig_houses: Vec<String> = p.signatory_houses.iter().cloned().collect();
            let sig_house_names: Vec<String> = sig_houses
                .iter()
                .map(|hid| {
                    world
                        .governance
                        .houses
                        .get(hid)
                        .map(|h| h.name.clone())
                        .unwrap_or_else(|| hid.clone())
                })
                .collect();
            peace_petitions.push(ViewPeacePetition {
                petition_id: p.petition_id.clone(),
                war_target_polity: p.war_target_polity.clone(),
                war_target_name: target_name,
                signatory_planets: sig_planets,
                signatory_planet_names: sig_planet_names,
                signatory_houses: sig_houses,
                signatory_house_names: sig_house_names,
                support_bp_snapshot: p.support_bp_snapshot,
                max_planet_fatigue_bp: p.max_planet_fatigue_bp,
                created_day: p.created_day,
                expires_day: p.expires_day,
                status: p.status,
                status_label_zh: p.status.label_zh().to_string(),
            });
        }

        // Strict secrecy filter: ONLY expose pacts where `detected_by_lord || stage == Triggered`!
        for pact in world.governance.regime_book.underground_pacts.values() {
            if pact.polity_id != viewer_polity_id {
                continue;
            }
            if !pact.detected_by_lord && pact.stage != UndergroundPactStage::Triggered {
                continue;
            }
            let (leader_kind_str, leader_id) = match &pact.leader_kind {
                PactLeaderKind::NobleLeader(hid) => ("noble_leader".to_string(), hid.clone()),
                PactLeaderKind::GovernorCoalition(pid) => {
                    ("governor_coalition".to_string(), pid.clone())
                }
            };
            let m_planets: Vec<String> = pact.member_planets.iter().cloned().collect();
            let m_planet_names: Vec<String> = m_planets
                .iter()
                .map(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(pid)
                        .map(|pl| pl.name.clone())
                        .unwrap_or_else(|| pid.clone())
                })
                .collect();
            let m_houses: Vec<String> = pact.member_houses.iter().cloned().collect();
            let m_house_names: Vec<String> = m_houses
                .iter()
                .map(|hid| {
                    world
                        .governance
                        .houses
                        .get(hid)
                        .map(|h| h.name.clone())
                        .unwrap_or_else(|| hid.clone())
                })
                .collect();
            visible_underground_pacts.push(ViewUndergroundPact {
                pact_id: pact.pact_id.clone(),
                leader_kind: leader_kind_str,
                leader_id,
                leader_label_zh: pact.leader_kind.label_zh().to_string(),
                goal: pact.goal,
                goal_label_zh: pact.goal.label_zh().to_string(),
                stage: pact.stage,
                stage_label_zh: pact.stage.label_zh().to_string(),
                secrecy_bp: pact.secrecy_bp,
                detected_by_lord: pact.detected_by_lord,
                member_planets: m_planets,
                member_planet_names: m_planet_names,
                member_houses: m_houses,
                member_house_names: m_house_names,
                closed_loop_checklist: pact.closed_loop_checklist.clone(),
                outbreak_polity_id: pact.outbreak_polity_id.clone(),
            });
        }
    }

    ViewRegimeAndParliament {
        polity_id: viewer_polity_id,
        polity_name,
        regime: st.regime,
        regime_label_zh: st.regime.label_zh().to_string(),
        ruler_title_zh: st.regime.ruler_title_zh().to_string(),
        dynasty_name: st.dynasty_name,
        legitimacy_crisis: st.legitimacy_crisis,
        transition_count: st.transition_count,
        last_transition_summary_zh: st.last_transition_summary_zh,
        turmoil_stage: if st.turmoil_stage.is_empty() {
            "stable".to_string()
        } else {
            st.turmoil_stage
        },
        puppet_monarch_active: st.puppet_monarch_active,
        regent_house_name: st.regent_house_name,
        turmoil_coup_count: st.turmoil_coup_count,
        purged_houses_count: st.purged_houses_count,
        strongman_consolidations: st.strongman_consolidations,
        open_procurement_mandate: st.parliament.open_procurement_mandate,
        imperial_yard_preference_cap_bp: pref_bp,
        total_parliament_seats: total_seats,
        majority_parliament_seats: majority_seats,
        planet_seats,
        industrial_blocs: st.parliament.industrial_blocs,
        active_bills,
        active_mandate_tags,
        grievances,
        peace_petitions,
        visible_underground_pacts,
    }
}

// ============================= 11. Unit & Integration Verification Suite =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::contracts::{award_rfq, submit_rfq_quote};
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::governance::{appoint_governor, enfeoff_noble};
    use crate::v2::planetary::init_new_colony_development;
    use crate::v2::projection::project_seat_view;
    use crate::v2::types::{
        CommandEnvelope, GalaxySpec, NpcShipyardQuote, PlanetGovRecord, PlanetPopPool, RfqSpec,
        RfqTender, V2RulesConfig, PERSONS_PER_POP,
    };

    fn setup_multi_province_world() -> (WorldV2, String, Vec<String>) {
        let spec = GalaxySpec {
            map_seed: "p4c_rebellion_parliament_seed".to_string(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_p4c".to_string(),
            &spec,
            "天枢皇朝".to_string(),
            "天枢重工船厂".to_string(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        world.ledger.verify_invariants().unwrap();

        let pid = world.player_polity_id.clone();
        let cap_sys = world.polities[&pid].capital_system_id.clone();

        // Claim & operationalize 3 extra star systems (1 inner neighbor + 2 frontier outer systems).
        let neighbor_sys = world.galaxy.systems[&cap_sys]
            .neighbors
            .iter()
            .find(|sid| world.galaxy.systems[*sid].owner_polity.is_none())
            .cloned()
            .unwrap();
        let outer_candidates: Vec<String> = world
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.owner_polity.is_none()
                    && s.id != neighbor_sys
                    && !world.galaxy.systems[&cap_sys].neighbors.contains(&s.id)
            })
            .take(2)
            .map(|s| s.id.clone())
            .collect();

        let mut added_planets = Vec::new();
        for (idx, sid) in std::iter::once(neighbor_sys)
            .chain(outer_candidates)
            .enumerate()
        {
            let pl_id = world.galaxy.systems[&sid].planet_ids[0].clone();
            if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                sys.owner_polity = Some(pid.clone());
                sys.surveyed_by.insert(pid.clone());
            }
            if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                pl.owner_polity = Some(pid.clone());
                pl.stage = ColonizationStage::Operational;
                pl.population = 1_400 + (idx as i64) * 200;
                init_new_colony_development(pl);
            }
            let total_persons = (1_400 + (idx as i64) * 200) * PERSONS_PER_POP;
            world.polities.get_mut(&pid).unwrap().pop_pools.insert(
                pl_id.clone(),
                PlanetPopPool {
                    civilian_persons: total_persons - 220,
                    training_persons: 0,
                    naval_reserve_persons: 220,
                    demob_persons: 0,
                    assigned_ship_persons: 0,
                    training_cohorts: Vec::new(),
                    demob_cohorts: Vec::new(),
                    monthly_drafted_persons: 0,
                    ..Default::default()
                },
            );
            world.governance.planets.insert(
                pl_id.clone(),
                PlanetGovRecord {
                    planet_id: pl_id.clone(),
                    governance: PlanetGovernance::DirectRule,
                    cached_hops: if idx == 0 { 1 } else { 3 },
                    effective_hops: if idx == 0 { 1 } else { 3 },
                    blockade_hysteresis_months: 0,
                    turnover_penalty_months: 0,
                    kickback_refused_months: 0,
                    last_tax_gross: Milli::ZERO,
                    last_tax_remitted: Milli::ZERO,
                    last_admin_cost: Milli::ZERO,
                },
            );
            added_planets.push(pl_id);
        }

        // Refresh candidate pool and distances.
        crate::v2::governance::settle_governance_month(&mut world).unwrap();
        // Force predictable hops for inner (`added_planets[0]` = 1 hop) vs frontier (`added_planets[1..]` = 3 hops).
        world
            .governance
            .planets
            .get_mut(&added_planets[0])
            .unwrap()
            .effective_hops = 1;
        for frontier_pl in &added_planets[1..] {
            world
                .governance
                .planets
                .get_mut(frontier_pl)
                .unwrap()
                .effective_hops = 3;
        }
        reconcile_or_migrate_ship_cohorts(&mut world);
        verify_all_ship_cohorts_conserved(&world).unwrap();
        (world, pid, added_planets)
    }

    fn total_galaxy_persons(world: &WorldV2) -> i64 {
        world
            .polities
            .values()
            .flat_map(|p| p.pop_pools.values())
            .map(PlanetPopPool::total_persons)
            .sum()
    }

    #[test]
    fn low_war_support_triggers_peace_petition_and_rejection_spikes_grievance() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_noble = planets[0].clone();
        let p_gov = planets[1].clone();

        enfeoff_noble(
            &mut world,
            &pid,
            &p_noble,
            "铁壁公爵家族".to_string(),
            4_200,
            Milli::from_int(400),
        )
        .unwrap();
        let cand_id = world.governance.candidates[0].id.clone();
        appoint_governor(&mut world, &pid, &p_gov, &cand_id, None).unwrap();

        // Enter active war with empire_1 and drop war fatigue high so support_bp < 3,800 / fatigue_bp >= 5,500.
        crate::v2::military::set_diplomacy(&mut world, &pid, "empire_1", "declare_war").unwrap();
        {
            let mob = world.ledger.mobilization.entry(pid.clone()).or_default();
            mob.policy
                .planets
                .entry(p_gov.clone())
                .or_default()
                .fatigue_bp = 6_200;
        }

        let notes = check_and_issue_peace_petitions(&mut world, &pid);
        assert_eq!(notes.len(), 1);
        assert_eq!(world.governance.regime_book.peace_petitions.len(), 1);
        let pet_id = world.governance.regime_book.peace_petitions[0]
            .petition_id
            .clone();

        let house_id = match &world.governance.planets[&p_noble].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            other => panic!("expected fief, got {other:?}"),
        };
        let g_house_before = world
            .governance
            .regime_book
            .house_grievance_bp
            .get(&house_id)
            .copied()
            .unwrap_or(0);
        let g_gov_before = world
            .governance
            .regime_book
            .planet_grievance_bp
            .get(&p_gov)
            .copied()
            .unwrap_or(0);

        // Lord rejects the PeacePetition via authoritative SeatCommand!
        let rec = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 10,
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::RespondPeacePetition {
                    petition_id: pet_id,
                    accept: false,
                },
            },
        );
        assert!(rec.ok, "{}", rec.message);

        let g_house_after = world.governance.regime_book.house_grievance_bp[&house_id];
        let g_gov_after = world.governance.regime_book.planet_grievance_bp[&p_gov];
        assert_eq!(g_house_after - g_house_before, 2_400);
        assert_eq!(g_gov_after - g_gov_before, 2_400);
        assert!(world.governance.regime_book.polities[&pid].legitimacy_crisis);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn incomplete_production_loop_never_rebels_until_all_four_pillars_close() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_frontier_a = planets[1].clone();
        let p_frontier_b = planets[2].clone();

        // Frontier A: Noble fief (has raw districts + armed Marcher fleet, NO AlloyFoundry, NO HiTechFab, NO shipyard!)
        enfeoff_noble(
            &mut world,
            &pid,
            &p_frontier_a,
            "北境侯爵氏族".to_string(),
            4_500,
            Milli::from_int(500),
        )
        .unwrap();
        let cand_id = world.governance.candidates[0].id.clone();
        appoint_governor(&mut world, &pid, &p_frontier_b, &cand_id, None).unwrap();

        let house_id = match &world.governance.planets[&p_frontier_a].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        bump_house_grievance(&mut world, &house_id, 6_000, "重税削权");
        bump_planet_grievance(&mut world, &p_frontier_b, 6_000, "留存压榨");

        update_underground_pacts_for_polity(&mut world, &pid);
        assert_eq!(world.governance.regime_book.underground_pacts.len(), 1);
        let pact = world
            .governance
            .regime_book
            .underground_pacts
            .values()
            .next()
            .unwrap();
        assert!(pact.closed_loop_checklist.has_raw_subsistence);
        assert!(pact.closed_loop_checklist.has_armed_forces);
        assert!(
            !pact.closed_loop_checklist.has_refined_industry,
            "missing AlloyFoundry/HiTechFab must fail refined industry pillar"
        );
        assert!(
            !pact.closed_loop_checklist.has_shipbuilding_capacity,
            "missing shipyard must fail shipbuilding pillar"
        );
        assert!(!pact.closed_loop_checklist.is_complete());
        assert_eq!(pact.stage, UndergroundPactStage::Forming);

        // Attempting to trigger pacts while incomplete MUST produce ZERO outbreaks and ZERO new polities!
        let polities_before = world.polities.len();
        let notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert!(notes.is_empty());
        assert_eq!(world.polities.len(), polities_before);

        // Now complete Pillar 2 (AlloyFoundry + HiTechFab) on Frontier B AND Pillar 3 (OrbitalTradeHub shipyard),
        // then test Crown governor shipyard shutdown blocking Pillar 3!
        {
            let pl_b = world.galaxy.planets.get_mut(&p_frontier_b).unwrap();
            pl_b.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl_b.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl_b.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }
        record_governor_shipyard_shutdown(&mut world, &pid, &p_frontier_b, true).unwrap();
        update_underground_pacts_for_polity(&mut world, &pid);
        let pact_blocked = world
            .governance
            .regime_book
            .underground_pacts
            .values()
            .next()
            .unwrap();
        assert!(pact_blocked.closed_loop_checklist.has_refined_industry);
        assert!(
            !pact_blocked
                .closed_loop_checklist
                .has_shipbuilding_capacity,
            "Crown shutdown of governor shipyard must block shipbuilding pillar"
        );
        assert_eq!(pact_blocked.stage, UndergroundPactStage::Forming);

        // Reopen shipyard -> all 4 pillars complete -> enters `ClosedLoopReady`!
        record_governor_shipyard_shutdown(&mut world, &pid, &p_frontier_b, false).unwrap();
        update_underground_pacts_for_polity(&mut world, &pid);
        let pact_ready = world
            .governance
            .regime_book
            .underground_pacts
            .values()
            .next()
            .unwrap();
        assert!(pact_ready.closed_loop_checklist.is_complete());
        assert_eq!(pact_ready.stage, UndergroundPactStage::ClosedLoopReady);
    }

    #[test]
    fn audit_planet_early_detection_exposes_pact_to_lord_with_zero_corp_leak() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_gov = planets[1].clone();
        let p_gov_2 = planets[2].clone();
        let c0 = world.governance.candidates[0].id.clone();
        let c1 = world.governance.candidates[1].id.clone();
        appoint_governor(&mut world, &pid, &p_gov, &c0, None).unwrap();
        appoint_governor(&mut world, &pid, &p_gov_2, &c1, None).unwrap();
        bump_planet_grievance(&mut world, &p_gov, 6_200, "留存压榨");
        bump_planet_grievance(&mut world, &p_gov_2, 5_800, "边疆重税压迫");
        update_underground_pacts_for_polity(&mut world, &pid);

        let lord_seat = Seat::Lord {
            polity_id: pid.clone(),
        };
        let corp_seat = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };

        // Before AuditPlanet: undetected pact MUST be hidden even from Lord SeatView!
        let lord_view_before = project_seat_view(&world, &lord_seat);
        assert!(
            lord_view_before
                .regime_and_parliament
                .visible_underground_pacts
                .is_empty(),
            "Undetected underground pact must stay hidden from Lord before AuditPlanet"
        );

        // Dispatch AuditPlanet with 160 Cr budget -> deterministically uncovers the pact!
        let rec = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 20,
                seat: lord_seat.clone(),
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::AuditPlanet {
                    planet_id: p_gov.clone(),
                    budget: Milli::from_int(160),
                },
            },
        );
        assert!(rec.ok, "{}", rec.message);
        let mut audit_notes = Vec::new();
        for _ in 0..80 {
            audit_notes.extend(crate::v2::timed_ops::step_timed_ops_day(&mut world).unwrap());
            if world
                .governance
                .regime_book
                .underground_pacts
                .values()
                .any(|p| p.detected_by_lord)
            {
                break;
            }
        }
        assert!(
            audit_notes.iter().any(|n| n.contains("密探侦破地下同盟")),
            "Timed imperial audit must arrive and uncover underground pact: {audit_notes:?}"
        );

        let lord_view_after = project_seat_view(&world, &lord_seat);
        assert_eq!(
            lord_view_after
                .regime_and_parliament
                .visible_underground_pacts
                .len(),
            1
        );
        assert!(
            lord_view_after.regime_and_parliament.visible_underground_pacts[0].detected_by_lord
        );

        // Corp SeatView MUST NEVER leak court grievances, peace petitions, or underground pacts!
        let corp_view = project_seat_view(&world, &corp_seat);
        assert!(corp_view.regime_and_parliament.grievances.is_empty());
        assert!(corp_view.regime_and_parliament.peace_petitions.is_empty());
        assert!(
            corp_view
                .regime_and_parliament
                .visible_underground_pacts
                .is_empty()
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn frontier_secession_creates_valid_new_polity_with_zero_sfc_and_zero_person_drift() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_frontier_a = planets[1].clone();
        let p_frontier_b = planets[2].clone();
        world
            .governance
            .planets
            .get_mut(&p_frontier_a)
            .unwrap()
            .effective_hops = 3;
        world
            .governance
            .planets
            .get_mut(&p_frontier_b)
            .unwrap()
            .effective_hops = 3;

        enfeoff_noble(
            &mut world,
            &pid,
            &p_frontier_a,
            "裂星公爵氏族".to_string(),
            4_500,
            Milli::from_int(500),
        )
        .unwrap();
        let cand_id = world.governance.candidates[0].id.clone();
        appoint_governor(&mut world, &pid, &p_frontier_b, &cand_id, None).unwrap();

        // Equip 4-pillar closed loop on the two frontier planets (`effective_hops == 3` -> `PactWarGoal::Secession`!).
        {
            let pl_b = world.galaxy.planets.get_mut(&p_frontier_b).unwrap();
            pl_b.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl_b.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl_b.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }

        let house_id = match &world.governance.planets[&p_frontier_a].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        bump_house_grievance(&mut world, &house_id, 6_500, "边疆重税压迫");
        bump_planet_grievance(&mut world, &p_frontier_b, 6_500, "边疆留存剥夺");

        reconcile_or_migrate_ship_cohorts(&mut world);
        let persons_before = total_galaxy_persons(&world);
        let ext_flow_before = world.ledger.cumulative_external_flow;
        let polities_before = world.polities.len();

        update_underground_pacts_for_polity(&mut world, &pid);
        let pact = world
            .governance
            .regime_book
            .underground_pacts
            .values()
            .next()
            .unwrap();
        assert_eq!(pact.goal, PactWarGoal::Secession);
        assert_eq!(pact.stage, UndergroundPactStage::ClosedLoopReady);

        let notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("裂土独立"));
        assert_eq!(world.polities.len(), polities_before + 1);

        let new_pid = world.galaxy.planets[&p_frontier_a]
            .owner_polity
            .clone()
            .unwrap();
        assert_ne!(new_pid, pid);
        assert_eq!(
            world.galaxy.planets[&p_frontier_b].owner_polity.as_deref(),
            Some(new_pid.as_str())
        );
        assert!(world.markets.domestic.contains_key(&new_pid));
        assert!(matches!(
            world.polities[&pid].diplomacy.get(&new_pid),
            Some(DiplomaticState::War { .. })
        ));
        assert!(
            world.ledger.balance(&AccountId::Polity(new_pid.clone())) > Milli::ZERO,
            "Seceded polity must receive real transferred treasury funds"
        );

        // Hard SFC & Natural-Person Conservation Assertions:
        world.ledger.verify_invariants().unwrap();
        assert_eq!(
            world.ledger.cumulative_external_flow, ext_flow_before,
            "Post-genesis External flow drift must be strictly 0 mCr"
        );
        verify_all_ship_cohorts_conserved(&world).unwrap();
        assert_eq!(
            total_galaxy_persons(&world),
            persons_before,
            "Natural person drift across Secession must be strictly 0"
        );
        assert!(world.game_over_reason.is_none());
    }

    #[test]
    fn noble_usurpation_crowns_new_dynasty_keeping_feudal_empire_and_no_game_over() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_inner = planets[0].clone();
        let p_ally = planets[1].clone();
        world
            .governance
            .planets
            .get_mut(&p_inner)
            .unwrap()
            .effective_hops = 1;

        enfeoff_noble(
            &mut world,
            &pid,
            &p_inner,
            "金狮大公氏族".to_string(),
            4_400,
            Milli::from_int(500),
        )
        .unwrap();
        enfeoff_noble(
            &mut world,
            &pid,
            &p_ally,
            "银鹰伯爵氏族".to_string(),
            4_200,
            Milli::from_int(250),
        )
        .unwrap();
        {
            let pl = world.galaxy.planets.get_mut(&p_inner).unwrap();
            pl.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }
        // Move loyalist fleet out of capital so the Grand Duke's inner-ring Marcher fleet overwhelms capital garrison!
        let outer_sys = world.galaxy.planets[&planets[2]].system_id.clone();
        for flt in world.polities.get_mut(&pid).unwrap().fleets.values_mut() {
            if flt.owner_house.is_none() {
                flt.system_id = outer_sys.clone();
            }
        }

        let house_id = match &world.governance.planets[&p_inner].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        let ally_house_id = match &world.governance.planets[&p_ally].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        bump_house_grievance(&mut world, &house_id, 7_800, "皇室暴政削藩");
        bump_house_grievance(&mut world, &ally_house_id, 5_600, "边疆加派军赋");

        update_underground_pacts_for_polity(&mut world, &pid);
        let notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("逼宫易代"));

        assert_eq!(polity_regime(&world, &pid), RegimeKind::FeudalEmpire);
        assert_eq!(
            world.governance.regime_book.polities[&pid].dynasty_name,
            "金狮大公氏族皇朝"
        );
        assert_eq!(
            polity_imperial_yard_preference_bp(&world, &pid),
            FEUDAL_IMPERIAL_YARD_PREFERENCE_BP
        );
        assert!(world.game_over_reason.is_none());
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn governor_usurpation_transitions_seamlessly_to_parliamentary_republic_1a_and_gates_decrees() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_gov_inner = planets[0].clone();
        let p_gov_2 = planets[1].clone();
        let p_fief_3 = planets[2].clone();
        world
            .governance
            .planets
            .get_mut(&p_gov_inner)
            .unwrap()
            .effective_hops = 1;

        let c0 = world.governance.candidates[0].id.clone();
        let c1 = world.governance.candidates[1].id.clone();
        appoint_governor(&mut world, &pid, &p_gov_inner, &c0, None).unwrap();
        appoint_governor(&mut world, &pid, &p_gov_2, &c1, None).unwrap();
        // Also have 1 remaining FeudalFief on p_fief_3 so we verify clean fief abolition & I4 close_account!
        enfeoff_noble(
            &mut world,
            &pid,
            &p_fief_3,
            "旧制伯爵家族".to_string(),
            3_000,
            Milli::from_int(500),
        )
        .unwrap();
        let old_fief_house_id = match &world.governance.planets[&p_fief_3].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };

        // Equip closed-loop industry & shipyard on governor coalition planets, and station provincial fleet at p_gov_inner.
        for gpl in [&p_gov_inner, &p_gov_2] {
            let pl = world.galaxy.planets.get_mut(gpl).unwrap();
            pl.population = 2_600;
            pl.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }
        let inner_sys = world.galaxy.planets[&p_gov_inner].system_id.clone();
        for flt in world.polities.get_mut(&pid).unwrap().fleets.values_mut() {
            if flt.owner_house.is_none() {
                flt.system_id = inner_sys.clone();
            }
        }

        let persons_before = total_galaxy_persons(&world);
        let ext_before = world.ledger.cumulative_external_flow;

        bump_planet_grievance(&mut world, &p_gov_inner, 6_800, "留存剥夺与重税");
        bump_planet_grievance(&mut world, &p_gov_2, 6_600, "任意罢官与查封");

        update_underground_pacts_for_polity(&mut world, &pid);
        let pact = world
            .governance
            .regime_book
            .underground_pacts
            .values()
            .next()
            .unwrap();
        assert!(matches!(pact.leader_kind, PactLeaderKind::GovernorCoalition(_)));
        assert_eq!(pact.goal, PactWarGoal::Usurpation);
        assert_eq!(pact.stage, UndergroundPactStage::ClosedLoopReady);

        // Trigger Usurpation -> Rule 1A Seamless Transition to `ParliamentaryRepublic`!
        let notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("议会共和制"));
        assert_eq!(polity_regime(&world, &pid), RegimeKind::ParliamentaryRepublic);
        assert!(
            world.game_over_reason.is_none(),
            "Rule 1A: Lord player seat MUST NOT game-over on transition to ParliamentaryRepublic!"
        );

        // Verify old feudal fief was abolished into constituent province and its NobleHouse account closed (I4)!
        assert!(!world.governance.houses.contains_key(&old_fief_house_id));
        assert!(
            !world
                .ledger
                .balances
                .contains_key(&AccountId::NobleHouse(old_fief_house_id)),
            "Abolished feudal house account must be cleanly closed under SFC I4"
        );
        assert!(matches!(
            world.governance.planets[&p_fief_3].governance,
            PlanetGovernance::AppointedGov { .. }
        ));

        // Verify open procurement mandate & preference cut (`1,800 bp -> 250 bp`)!
        let p_state = &world.governance.regime_book.polities[&pid].parliament;
        assert!(p_state.open_procurement_mandate);
        assert_eq!(
            polity_imperial_yard_preference_bp(&world, &pid),
            REPUBLIC_IMPERIAL_YARD_PREFERENCE_BP
        );

        let lord_seat = Seat::Lord {
            polity_id: pid.clone(),
        };

        // 1) Autocratic unilateral `declare_war` MUST be blocked without a Parliamentary Bill!
        let blocked_war = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 30,
                seat: lord_seat.clone(),
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::SetDiplomacy {
                    target_polity: "empire_1".to_string(),
                    action: "declare_war".to_string(),
                },
            },
        );
        assert!(!blocked_war.ok);
        assert!(blocked_war.message.contains("议会宪制约束"));

        // 2) Autocratic unilateral tax hike (`SetPollTaxTier::VeryHigh`) MUST also be blocked!
        let blocked_tax = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 31,
                seat: lord_seat.clone(),
                nonce: 4,
                target_day: None,
                cmd: SeatCommand::SetPollTaxTier {
                    tier: PollTaxTier::VeryHigh,
                },
            },
        );
        assert!(!blocked_tax.ok);
        assert!(blocked_tax.message.contains("议会宪制约束"));

        // 3) Overpriced imperial yard RFQ award (`+12%` above NPC anchor > `250 bp` cap) MUST be blocked!
        let rfq_id = "rfq_republic_open_test".to_string();
        let npc_specs = crate::v2::military::compute_frozen_blueprint_specs(
            HullClass::Corvette,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        world.contracts.tenders.insert(
            rfq_id.clone(),
            RfqTender {
                id: rfq_id.clone(),
                buyer_polity: pid.clone(),
                title: "联邦护航舰公开招标".to_string(),
                spec: RfqSpec {
                    hull_class: HullClass::Corvette,
                    quantity: 1,
                    min_delta_v_milli: 1_000,
                    min_firepower_milli: 100,
                    min_armor_milli: 0,
                    max_crew_nominal: 2_500,
                    price_cap_per_ship: Milli::from_int(900),
                    deadline_day: world.clock.day + 360,
                },
                created_day: world.clock.day,
                matching_deadline_day: world.clock.day + 3,
                corp_quote_unit_price: None,
                corp_quote_blueprint_id: None,
                corp_quote_seller_id: None,
                npc_anchor: NpcShipyardQuote {
                    npc_id: "npc_shipyard_iron".to_string(),
                    npc_name: "铁锚通用造船局".to_string(),
                    unit_price: Milli::from_int(500),
                    delivery_days_per_ship: 20,
                    specs: npc_specs,
                },
                is_requisition: false,
                status: RfqStatus::Open,
            },
        );
        submit_rfq_quote(
            &mut world,
            "corp_0",
            &rfq_id,
            "bp_corvette_mk1",
            Milli::from_int(560), // +12% over 500 Cr NPC benchmark (> +2.5% Republic cap!)
        )
        .unwrap();
        let blocked_rfq = award_rfq(&mut world, &pid, &rfq_id, true);
        assert!(
            blocked_rfq.is_err(),
            "Overpriced imperial RFQ award must be blocked by Open Procurement Mandate"
        );

        // 4) Prime Minister proposes `declare_war` bill -> uses `WhipParliamentVote` transferring real
        //    treasury funds (`AccountId::Polity -> AccountId::LocalAdmin`) -> bill passes -> `declare_war` succeeds!
        let prop_res = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 32,
                seat: lord_seat.clone(),
                nonce: 5,
                target_day: None,
                cmd: SeatCommand::ProposeParliamentBill {
                    bill_kind: "declare_war".to_string(),
                    target_id: Some("empire_1".to_string()),
                    param_bp: None,
                },
            },
        );
        assert!(prop_res.ok, "{}", prop_res.message);
        let bill_id = world.governance.regime_book.polities[&pid]
            .parliament
            .active_bills
            .last()
            .unwrap()
            .bill_id
            .clone();
        let bill_status = world.governance.regime_book.polities[&pid]
            .parliament
            .active_bills
            .last()
            .unwrap()
            .status;

        if bill_status == ParliamentBillStatus::OpenForVote {
            let local_sum_before: i64 = planets
                .iter()
                .map(|pl_id| {
                    world
                        .ledger
                        .balance(&AccountId::LocalAdmin(pl_id.clone()))
                        .raw()
                })
                .sum();
            let treas_before = world.ledger.balance(&AccountId::Polity(pid.clone()));

            let whip_res = apply_command(
                &mut world,
                &CommandEnvelope {
                    room_id: "room_p4c".to_string(),
                    server_seq: 33,
                    seat: lord_seat.clone(),
                    nonce: 6,
                    target_day: None,
                    cmd: SeatCommand::WhipParliamentVote {
                        bill_id: bill_id.clone(),
                        tactic: "infra_grant".to_string(),
                        grant_amount: Milli::from_int(1_200),
                    },
                },
            );
            assert!(whip_res.ok, "{}", whip_res.message);
            assert_eq!(
                treas_before - world.ledger.balance(&AccountId::Polity(pid.clone())),
                Milli::from_int(1_200)
            );
            let local_sum_after: i64 = planets
                .iter()
                .chain(std::iter::once(&world.polities[&pid].capital_planet_id))
                .map(|pl_id| {
                    world
                        .ledger
                        .balance(&AccountId::LocalAdmin(pl_id.clone()))
                        .raw()
                })
                .sum();
            assert_eq!(local_sum_after - local_sum_before, 1_200_000);
        }

        assert_eq!(
            world.governance.regime_book.polities[&pid]
                .parliament
                .active_bills
                .last()
                .unwrap()
                .status,
            ParliamentBillStatus::Passed
        );

        let approved_war = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 34,
                seat: lord_seat,
                nonce: 7,
                target_day: None,
                cmd: SeatCommand::SetDiplomacy {
                    target_polity: "empire_1".to_string(),
                    action: "declare_war".to_string(),
                },
            },
        );
        assert!(approved_war.ok, "{}", approved_war.message);
        assert!(matches!(
            world.polities[&pid].diplomacy.get("empire_1"),
            Some(DiplomaticState::War { .. })
        ));

        // Final SFC & Population Conservation Verification!
        world.ledger.verify_invariants().unwrap();
        assert_eq!(world.ledger.cumulative_external_flow, ext_before);
        verify_all_ship_cohorts_conserved(&world).unwrap();
        assert_eq!(total_galaxy_persons(&world), persons_before);
    }

    #[test]
    fn civil_war_capital_capture_triggers_usurpation_reunification_without_game_over() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_gov_inner = planets[0].clone();
        let p_gov_ally = planets[1].clone();
        world
            .governance
            .planets
            .get_mut(&p_gov_inner)
            .unwrap()
            .effective_hops = 1;

        let c0 = world.governance.candidates[0].id.clone();
        let c1 = world.governance.candidates[1].id.clone();
        appoint_governor(&mut world, &pid, &p_gov_inner, &c0, None).unwrap();
        appoint_governor(&mut world, &pid, &p_gov_ally, &c1, None).unwrap();
        world
            .ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::LocalAdmin(p_gov_inner.clone()),
                Milli::from_int(1_200),
                "省库拨款测试",
                None,
            )
            .unwrap();
        {
            let pl = world.galaxy.planets.get_mut(&p_gov_inner).unwrap();
            pl.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }

        bump_planet_grievance(&mut world, &p_gov_inner, 7_000, "横征暴敛");
        bump_planet_grievance(&mut world, &p_gov_ally, 5_800, "留存剥夺");
        // Let the dissatisfied industrial governor province mobilize 1 real paid provincial corvette
        // while the stronger 3-ship royal fleet stays at the capital (`cap_power > coalition_power`)!
        mobilize_dissatisfied_governor_defense(&mut world, &pid).unwrap();
        update_underground_pacts_for_polity(&mut world, &pid);

        let persons_before = total_galaxy_persons(&world);
        let ext_before = world.ledger.cumulative_external_flow;

        let notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("靖难内战爆发"));
        assert_eq!(world.governance.regime_book.active_civil_wars.len(), 1);

        let rebel_pid = world
            .governance
            .regime_book
            .active_civil_wars
            .keys()
            .next()
            .unwrap()
            .clone();

        // Simulate rebel coalition capturing the capital system -> reunifies & transitions to ParliamentaryRepublic!
        let cap_sys = world.polities[&pid].capital_system_id.clone();
        world.galaxy.systems.get_mut(&cap_sys).unwrap().occupied_by = Some(rebel_pid.clone());

        let day_notes = step_rebellion_regime_day(&mut world).unwrap();
        assert!(!day_notes.is_empty());
        assert_eq!(polity_regime(&world, &pid), RegimeKind::ParliamentaryRepublic);
        assert!(!world.polities.contains_key(&rebel_pid));
        assert!(world.game_over_reason.is_none());
        world.ledger.verify_invariants().unwrap();
        assert_eq!(world.ledger.cumulative_external_flow, ext_before);
        verify_all_ship_cohorts_conserved(&world).unwrap();
        assert_eq!(total_galaxy_persons(&world), persons_before);
    }

    #[test]
    fn reactive_grievance_drivers_and_peace_petition_acceptance_or_expiry_work() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_fief_1 = planets[0].clone();
        let p_fief_2 = planets[1].clone();
        let p_gov = planets[2].clone();

        enfeoff_noble(
            &mut world,
            &pid,
            &p_fief_1,
            "苍狼伯爵家族".to_string(),
            3_000,
            Milli::from_int(300),
        )
        .unwrap();
        enfeoff_noble(
            &mut world,
            &pid,
            &p_fief_2,
            "白隼男爵家族".to_string(),
            3_000,
            Milli::from_int(300),
        )
        .unwrap();
        let cand_id = world.governance.candidates[0].id.clone();
        appoint_governor(&mut world, &pid, &p_gov, &cand_id, None).unwrap();

        let h2_id = match &world.governance.planets[&p_fief_2].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        let h1_id = match &world.governance.planets[&p_fief_1].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };

        let lord_seat = Seat::Lord {
            polity_id: pid.clone(),
        };

        // Driver 1: Low governor retention (< 1,500 bp) & heavy poll tax (`VeryHigh`)
        let r_ret = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 40,
                seat: lord_seat.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SetGovernorRetention {
                    planet_id: p_gov.clone(),
                    local_retention_bp: 800,
                },
            },
        );
        assert!(r_ret.ok, "{}", r_ret.message);
        assert!(world.governance.regime_book.planet_grievance_bp[&p_gov] >= 1_000);

        // Driver 2: RevokeHouse spikes +1,800 bp across fellow noble houses!
        let g_h2_before = world
            .governance
            .regime_book
            .house_grievance_bp
            .get(&h2_id)
            .copied()
            .unwrap_or(0);
        let r_rev = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 41,
                seat: lord_seat.clone(),
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::RevokeHouse { house_id: h1_id },
            },
        );
        assert!(r_rev.ok, "{}", r_rev.message);
        assert_eq!(
            world.governance.regime_book.house_grievance_bp[&h2_id] - g_h2_before,
            1_800
        );

        // Driver 3a: Expired-ignored PeacePetition while war continues -> +2,400 bp & legitimacy_crisis!
        crate::v2::military::set_diplomacy(&mut world, &pid, "empire_1", "declare_war").unwrap();
        world
            .ledger
            .mobilization
            .entry(pid.clone())
            .or_default()
            .policy
            .planets
            .entry(p_gov.clone())
            .or_default()
            .fatigue_bp = 6_000;
        check_and_issue_peace_petitions(&mut world, &pid);
        assert_eq!(world.governance.regime_book.peace_petitions.len(), 1);
        let exp_day = world.governance.regime_book.peace_petitions[0].expires_day;
        let g_gov_pre_exp = world.governance.regime_book.planet_grievance_bp[&p_gov];
        world.clock.day = exp_day + 1;
        step_rebellion_regime_day(&mut world).unwrap();
        assert_eq!(
            world.governance.regime_book.peace_petitions[0].status,
            PeacePetitionStatus::ExpiredIgnored
        );
        assert_eq!(
            world.governance.regime_book.planet_grievance_bp[&p_gov] - g_gov_pre_exp,
            2_400
        );
        assert!(world.governance.regime_book.polities[&pid].legitimacy_crisis);

        // Driver 3b: Second PeacePetition after 3 months -> `accept: true` ends war & cools grievance -1,200 bp!
        world.clock.day += 100;
        check_and_issue_peace_petitions(&mut world, &pid);
        assert_eq!(world.governance.regime_book.peace_petitions.len(), 2);
        let pet2_id = world.governance.regime_book.peace_petitions[1]
            .petition_id
            .clone();
        let g_gov_pre_acc = world.governance.regime_book.planet_grievance_bp[&p_gov];
        let r_acc = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_p4c".to_string(),
                server_seq: 42,
                seat: lord_seat,
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::RespondPeacePetition {
                    petition_id: pet2_id,
                    accept: true,
                },
            },
        );
        assert!(r_acc.ok, "{}", r_acc.message);
        assert_eq!(
            g_gov_pre_acc - world.governance.regime_book.planet_grievance_bp[&p_gov],
            1_200
        );
        assert!(matches!(
            world.polities[&pid].diplomacy.get("empire_1"),
            Some(DiplomaticState::Truce { .. })
        ));
        assert!(!world.governance.regime_book.polities[&pid].legitimacy_crisis);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn regime_bundle_changes_grievances_and_parliament() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        let (mut w, pid, planets) = setup_multi_province_world();
        let mut data = (*w.data_arc()).clone();
        data.bundle_hash = "s5_parliament_override".into();
        let rp =
            &mut data.merged_json_root["world"]["voyagers_blindbox_rebellion"]["rebellion_parliament"];
        rp["command_grievances"]["shutdown_yard_bump_bp"] = json!(1234);
        rp["parliament"]["base_planet_seats"] = json!(44);
        rp["petition_reject_grievance_bp"] = json!(2718);
        rp["monthly_grievance"]["yard_shutdown_add_bp"] = json!(5555);
        rp["parliament"]["vote_yea_thresh"] = json!(20000);
        rp["parliament"]["vote_nay_thresh"] = json!(-20000);
        rp["parliament"]["whip_undecided_cost_per_seat_milli"] = json!(1);
        rp["parliament"]["mandate_expiry_days"] = json!(111);
        rp["parliament_bill_expiry_days"] = json!(55);
        rp["pact_solver"]["audit_full_budget_milli"] = json!(1000);
        rp["pact_solver"]["power_firepower_div_milli"] = json!(1);
        rp["parliament"]["yard_max_pref_cap_bp"] = json!(525);
        let data = std::sync::Arc::new(data);
        let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
        w.bundle_hash = data.bundle_hash.clone();
        w.bind_runtime(data, host.luts());
        let capital = w.polities[&pid].capital_planet_id.clone();
        let gov = &planets[0];
        let candidate = w.governance.candidates[0].id.clone();
        appoint_governor(&mut w, &pid, gov, &candidate, None).unwrap();
        record_governor_shipyard_shutdown(&mut w, &pid, gov, true).unwrap();
        assert_eq!(w.governance.regime_book.planet_grievance_bp[gov], 1234);
        settle_polity_monthly_grievances(&mut w, &pid);
        assert!(w.governance.regime_book.planet_grievance_bp[gov] >= 1234 + 5555);
        let audit = pact_policy(
            &w,
            json!({"op":"audit_detect","budget_milli":1000,"secrecy_bp":9500}),
        )
        .unwrap();
        assert_eq!(audit["effective_chance_bp"], 10000);
        let outbreak = pact_policy(
            &w,
            json!({
                "op": "outbreak", "is_secession": false, "ai_governor_pact": false,
                "total_op_planets": 5, "capital_ships": [[2000, 0]], "coalition_ships": [[0, 3]]
            }),
        ).unwrap();
        assert_eq!(outbreak["action"], "transition");
        let yard = parliament_decision(&w, &pid, "shipyard_regulation", Some(800)).unwrap();
        assert_eq!(yard["terms"]["yard_bp"], 525);
        transition_polity_to_parliamentary_republic(&mut w, &pid, "议会成立").unwrap();
        propose_parliament_bill(&mut w, &pid, "tax_reform", None, Some(3000)).unwrap();
        let bill = w.governance.regime_book.polities[&pid]
            .parliament
            .active_bills
            .last()
            .unwrap()
            .clone();
        assert_eq!(bill.expires_day, w.clock.day + 55);
        assert_eq!(bill.undecided_seats, bill.total_seats);
        whip_parliament_vote(
            &mut w,
            &pid,
            &bill.bill_id,
            "infra_grant",
            Milli(i64::from(bill.total_seats)),
        )
        .unwrap();
        let parliament = &w.governance.regime_book.polities[&pid].parliament;
        assert_eq!(
            parliament.approved_mandates.last().unwrap().expires_day,
            w.clock.day + 111
        );
        w.ledger.verify_invariants().unwrap();
        assert!(
            w.governance.regime_book.polities[&pid]
                .parliament
                .seats_by_planet[&capital]
                > 44
        );
        assert_eq!(
            w.luts().rule_i64("/rebellion_daily/reject_grievance_bp", 0),
            2718
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn evaluate_polity_politics_with_host_runs_cleanly_and_honors_world_systems_json() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let rcfg = world.data().world_systems.rebellion_parliament.clone();

        // Verify JSON yard preference & rebellion launch grievance accessors
        assert_eq!(
            polity_imperial_yard_preference_bp(&world, &pid),
            rcfg.feudal_imperial_yard_preference_bp
        );
        assert_eq!(
            polity_rebellion_launch_grievance_bp(&world),
            rcfg.rebellion_launch_grievance_bp
        );

        let p_gov_a = planets[0].clone();
        let p_gov_b = planets[1].clone();
        let c0 = world.governance.candidates[0].id.clone();
        let c1 = world.governance.candidates[1].id.clone();
        appoint_governor(&mut world, &pid, &p_gov_a, &c0, None).unwrap();
        appoint_governor(&mut world, &pid, &p_gov_b, &c1, None).unwrap();

        // Equip 4-pillar closed loop on governor coalition and trigger high war fatigue + grievance
        for gpl in [&p_gov_a, &p_gov_b] {
            let pl = world.galaxy.planets.get_mut(gpl).unwrap();
            pl.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }
        let inner_sys = world.galaxy.planets[&p_gov_a].system_id.clone();
        for flt in world.polities.get_mut(&pid).unwrap().fleets.values_mut() {
            if flt.owner_house.is_none() {
                flt.system_id = inner_sys.clone();
            }
        }
        bump_planet_grievance(&mut world, &p_gov_a, 7_200, "横征暴敛");
        bump_planet_grievance(&mut world, &p_gov_b, 7_000, "留存剥夺");
        update_underground_pacts_for_polity(&mut world, &pid);

        crate::v2::military::set_diplomacy(&mut world, &pid, "empire_1", "declare_war").unwrap();
        world
            .ledger
            .mobilization
            .entry(pid.clone())
            .or_default()
            .policy
            .planets
            .entry(p_gov_a.clone())
            .or_default()
            .fatigue_bp = rcfg.peace_petition_high_fatigue_bp + 400;

        let mut host = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        let eval = evaluate_polity_politics_with_host(&world, &pid, &mut host)
            .expect("V2LuaPolicyHost must return evaluate_polity_politics JSON");
        assert_eq!(eval.get("trigger_peace_petition").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(eval.get("launch_rebellion").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            eval.get("rebel_regime_target").and_then(|v| v.as_str()),
            Some("parliamentary_republic")
        );
        assert!(eval.get("urgency_bp").and_then(|v| v.as_i64()).unwrap_or(0) >= rcfg.rebellion_launch_grievance_bp);

        // Transition to ParliamentaryRepublic and verify bill expiry days & republic yard cap honor JSON
        transition_polity_to_parliamentary_republic(&mut world, &pid, "测试宪政转型").unwrap();
        assert_eq!(
            polity_imperial_yard_preference_bp(&world, &pid),
            rcfg.republic_imperial_yard_preference_bp
        );
        let day_before = world.clock.day;
        propose_parliament_bill(&mut world, &pid, "tax_reform", None, Some(3_000)).unwrap();
        let bill = world.governance.regime_book.polities[&pid]
            .parliament
            .active_bills
            .last()
            .unwrap();
        assert_eq!(bill.expires_day, day_before + rcfg.parliament_bill_expiry_days);
    }

    #[test]
    fn void_swarm_brood_invasion_defers_armed_secession_and_records_post_secession_cooldown() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_frontier_a = planets[1].clone();
        let p_frontier_b = planets[2].clone();
        world
            .governance
            .planets
            .get_mut(&p_frontier_a)
            .unwrap()
            .effective_hops = 3;
        world
            .governance
            .planets
            .get_mut(&p_frontier_b)
            .unwrap()
            .effective_hops = 3;

        enfeoff_noble(
            &mut world,
            &pid,
            &p_frontier_a,
            "边疆镇守公爵".to_string(),
            4_500,
            Milli::from_int(500),
        )
        .unwrap();
        let cand_id = world.governance.candidates[0].id.clone();
        appoint_governor(&mut world, &pid, &p_frontier_b, &cand_id, None).unwrap();

        {
            let pl_b = world.galaxy.planets.get_mut(&p_frontier_b).unwrap();
            pl_b.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl_b.dev.buildings.push(PlanetBuildingKind::HiTechFab);
            pl_b.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
        }

        let house_id = match &world.governance.planets[&p_frontier_a].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        bump_house_grievance(&mut world, &house_id, 6_500, "边疆重税压迫");
        bump_planet_grievance(&mut world, &p_frontier_b, 6_500, "边疆留存剥夺");

        reconcile_or_migrate_ship_cohorts(&mut world);
        update_underground_pacts_for_polity(&mut world, &pid);
        let pact_id = world
            .governance
            .regime_book
            .underground_pacts
            .keys()
            .next()
            .unwrap()
            .clone();
        assert_eq!(
            world.governance.regime_book.underground_pacts[&pact_id].goal,
            PactWarGoal::Secession
        );
        assert_eq!(
            world.governance.regime_book.underground_pacts[&pact_id].stage,
            UndergroundPactStage::ClosedLoopReady
        );

        // 1. During active `VoidSwarmStage::BroodInvasion`, armed Secession is cleanly deferred
        //    AND war against `void_swarm` never triggers an impossible PeacePetition.
        world.governance.void_swarm.stage = crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
        world
            .polities
            .get_mut(&pid)
            .unwrap()
            .diplomacy
            .insert(
                crate::v2::void_swarm::VOID_SWARM_POLITY_ID.to_string(),
                DiplomaticState::War { war_score_bp: 0 },
            );
        assert!(
            active_external_war_target(&world, &pid).is_none(),
            "Existential war against void_swarm must not produce a PeacePetition war target"
        );
        world
            .polities
            .get_mut(&pid)
            .unwrap()
            .diplomacy
            .remove(crate::v2::void_swarm::VOID_SWARM_POLITY_ID);

        let polities_before = world.polities.len();
        let deferred_notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert!(
            deferred_notes.is_empty(),
            "Armed Secession must be deferred during VoidSwarmStage::BroodInvasion"
        );
        assert_eq!(world.polities.len(), polities_before);
        assert_eq!(
            world.governance.regime_book.underground_pacts[&pact_id].stage,
            UndergroundPactStage::ClosedLoopReady
        );

        // 2. Once Void Swarm is Purged, deferred Secession triggers cleanly and records the 48-month cooldown.
        world.governance.void_swarm.stage = crate::v2::void_swarm::VoidSwarmStage::Purged;
        let post_swarm_notes = trigger_ready_underground_pacts(&mut world, &pid).unwrap();
        assert_eq!(post_swarm_notes.len(), 1);
        assert!(post_swarm_notes[0].contains("裂土独立"));
        assert_eq!(world.polities.len(), polities_before + 1);
        assert_eq!(
            world.governance.regime_book.polities[&pid].last_secession_month,
            Some(world.clock.month_index())
        );

        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn magnate_coup_crowns_puppet_regent_runs_terror_purge_and_converges_via_strongman() {
        let (mut world, pid, planets) = setup_multi_province_world();
        let p_a = planets[0].clone();
        let p_b = planets[1].clone();
        let p_c = planets[2].clone();

        enfeoff_noble(&mut world, &pid, &p_a, "金狮公爵家族".into(), 3_500, Milli::from_int(800)).unwrap();
        enfeoff_noble(&mut world, &pid, &p_b, "黑鹰侯爵家族".into(), 3_500, Milli::from_int(1_200)).unwrap();
        enfeoff_noble(&mut world, &pid, &p_c, "赤狼伯爵家族".into(), 3_500, Milli::from_int(900)).unwrap();

        let h_a = match &world.governance.planets[&p_a].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        let h_b = match &world.governance.planets[&p_b].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };
        let h_c = match &world.governance.planets[&p_c].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => unreachable!(),
        };

        // Wave 1: Magnate A coups with 2 rival houses (B & C) & solvent treasury -> Stage 1 Puppet Oligarchy!
        let mut allies_1 = BTreeSet::new();
        allies_1.insert(h_a.clone());
        let msg1 = execute_usurpation_regime_transition_with_allies(
            &mut world,
            &pid,
            &PactLeaderKind::NobleLeader(h_a.clone()),
            None,
            &allies_1,
        )
        .unwrap();
        assert!(msg1.contains("傀儡"), "Expected puppet regency on magnate coup with rivals: {msg1}");
        let st1 = &world.governance.regime_book.polities[&pid];
        assert!(st1.puppet_monarch_active, "Puppet monarch must be active");
        assert_eq!(st1.regent_house_id.as_deref(), Some(h_a.as_str()));
        assert_eq!(st1.turmoil_stage, "puppet_regency");
        assert_eq!(st1.purged_houses_count, 0, "Stage 1 oligarchy rewards allies without instant terror purge");
        let due_a = match world.governance.planets[&p_a].governance {
            PlanetGovernance::FeudalFief { due_bp, .. } => due_bp,
            _ => unreachable!(),
        };
        let due_c_1 = match world.governance.planets[&p_c].governance {
            PlanetGovernance::FeudalFief { due_bp, .. } => due_bp,
            _ => unreachable!(),
        };
        assert!(due_a < 3_500 && due_c_1 == 3_500, "Allies get due cut ({due_a}), rivals left unappeased ({due_c_1})");
        let soc_view1 = crate::v2::society::project_society_view(
            &world,
            &crate::v2::types::Seat::Lord { polity_id: pid.clone() },
        );
        assert_eq!(soc_view1.emergent_regime_zh, "权臣傀儡摄政制");
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();

        // Wave 2: Rival C strikes back (`prior_coups == 1`) -> escalates into Regent Terror & confiscates richest rival (B)!
        let mut allies_2 = BTreeSet::new();
        allies_2.insert(h_c.clone());
        let msg2 = execute_usurpation_regime_transition_with_allies(
            &mut world,
            &pid,
            &PactLeaderKind::NobleLeader(h_c.clone()),
            None,
            &allies_2,
        )
        .unwrap();
        assert!(msg2.contains("恐怖清算"), "Wave 2 counter-coup escalates to terror purge: {msg2}");
        let st2 = &world.governance.regime_book.polities[&pid];
        assert_eq!(st2.turmoil_stage, "regent_terror");
        assert_eq!(st2.purged_houses_count, 1, "Richest rival house B must be confiscated");
        assert!(!world.governance.houses.contains_key(&h_b), "Confiscated house B must be eliminated cleanly");
        assert!(world.governance.houses.contains_key(&h_a), "Former regent A survives and gets squeezed");
        let soc_view2 = crate::v2::society::project_society_view(
            &world,
            &crate::v2::types::Seat::Lord { polity_id: pid.clone() },
        );
        assert_eq!(soc_view2.emergent_regime_zh, "权臣恐怖摄政制");
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();

        // Wave 3: Counter-coup after 2 prior turmoil waves with <= 1 rival -> Strongman consolidates & ends puppet farce!
        let msg3 = execute_usurpation_regime_transition_with_allies(
            &mut world,
            &pid,
            &PactLeaderKind::NobleLeader(h_c.clone()),
            None,
            &allies_2,
        )
        .unwrap();
        assert!(msg3.contains("恐怖清算") || msg3.contains("强人定鼎"), "Wave 3 purges final rival or consolidates: {msg3}");
        if world.governance.regime_book.polities[&pid].puppet_monarch_active {
            let msg4 = execute_usurpation_regime_transition_with_allies(
                &mut world,
                &pid,
                &PactLeaderKind::NobleLeader(h_c.clone()),
                None,
                &allies_2,
            )
            .unwrap();
            assert!(msg4.contains("强人定鼎"), "Exhausted turmoil must converge via strongman: {msg4}");
        }
        let st3 = &world.governance.regime_book.polities[&pid];
        assert!(!st3.puppet_monarch_active);
        assert_eq!(st3.turmoil_stage, "consolidated");
        assert_eq!(st3.strongman_consolidations, 1);
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn civil_war_reunion_rehomes_corps_and_vendors_and_mobilization_handles_missing_polity() {
        use crate::milli::Milli;
        use crate::v2::engine::new_world_v2;
        use crate::v2::types::{GalaxySpec, MaterialQuoteLineV2, V2RulesConfig};

        let mut world = new_world_v2(
            "reunion_corp_rehome".into(),
            &GalaxySpec {
                map_seed: "reunion_corp_rehome_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "皇室".into(),
            "巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let parent_pid = world.player_polity_id.clone();
        let mut pol_ids: Vec<String> = world.polities.keys().cloned().collect();
        pol_ids.retain(|id| id != &parent_pid);
        let rebel_pid = pol_ids[0].clone();

        // Point a corp and a specialty vendor at the rebel polity prior to civil-war reunion.
        let corp_id = world
            .corps
            .values()
            .find(|c| c.host_polity_id == rebel_pid)
            .map(|c| c.id.clone())
            .expect("rebel polity has a corp");
        let vendor_id = world
            .contracts
            .patent_ecosystem
            .vendors
            .keys()
            .next()
            .cloned();
        if let Some(ref vid) = vendor_id {
            world
                .contracts
                .patent_ecosystem
                .vendors
                .get_mut(vid)
                .unwrap()
                .home_polity_id = rebel_pid.clone();
        }

        reunify_civil_war_polity(&mut world, &rebel_pid, &parent_pid).unwrap();

        assert!(
            !world.polities.contains_key(&rebel_pid),
            "rebel polity must be removed after reunion"
        );
        assert_eq!(
            world.corps[&corp_id].host_polity_id, parent_pid,
            "MegaCorp hosted in reunified rebel polity must be re-homed to parent polity"
        );
        if let Some(ref vid) = vendor_id {
            assert_eq!(
                world.contracts.patent_ecosystem.vendors[vid].home_polity_id, parent_pid,
                "Specialty vendor hosted in reunified rebel polity must be re-homed to parent polity"
            );
        }

        // Defense-in-depth: mobilization planning against a non-existent polity must return Err, never panic.
        let mut space = Milli::from_int(1_000);
        let hq = world.corps[&corp_id].hq_system_id.clone();
        let line = MaterialQuoteLineV2 {
            resource_id: "alloys".into(),
            required_qty: Milli::from_int(10),
            concession_credit_qty: Milli::ZERO,
            order_qty: Milli::from_int(10),
            channel: "domestic".into(),
            unit_price: Milli::from_int(100),
            tariff_or_subsidy_total: Milli::ZERO,
            subtotal: Milli::from_int(1_000),
            embargo_blocked: false,
            note: String::new(),
        };
        assert!(
            crate::v2::mobilization::plan(&world, &rebel_pid, &hq, &line, &mut space).is_err(),
            "mobilization::plan on removed polity must return Err cleanly instead of panicking"
        );
    }
}
