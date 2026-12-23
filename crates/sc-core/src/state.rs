//! Complete serializable game state, ledgers, R&D projects, events, tasks, and AI snapshots.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::milli::Milli;
use crate::ship_company::ShipCompanyState;
use crate::ship_design::ShipBlueprint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveKind {
    Active,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketQuote {
    pub buy: Milli,
    pub sell: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingOrder {
    pub action: String,
    pub summary: String,
    pub delta: BTreeMap<String, Milli>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobReport {
    pub name: String,
    pub slots: i64,
    pub staffed: i64,
    pub inputs: BTreeMap<String, Milli>,
    pub outputs: BTreeMap<String, Milli>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpenseLine {
    pub kind: String,
    pub id: String,
    pub resource: String,
    pub quantity: i64,
    pub due: Milli,
    pub paid: Milli,
    pub short: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetSocietyReport {
    pub happiness: f64,
    pub approval: f64,
    pub population: i64,
    pub enforcer_staffed: i64,
    pub crime: f64,
    pub stability: f64,
    pub crime_from_pops: f64,
    pub crime_from_enforcers: f64,
    pub stability_from_approval: f64,
    pub stability_from_enforcers: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocietyProgramInstallment {
    pub month: u32,
    pub covered_population: i64,
    pub funded: bool,
    pub due: Milli,
    pub paid: Milli,
    pub short: Milli,
    pub feedback: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocietyProgramState {
    pub status: String,
    pub started_on: String,
    pub months: u32,
    pub elapsed: u32,
    pub remaining: u32,
    pub funded_months: u32,
    pub total_paid: Milli,
    pub baseline_happiness: f64,
    pub baseline_crime: f64,
    pub last_installment: Option<SocietyProgramInstallment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RdProgressLine {
    pub project_id: String,
    pub project_name: String,
    pub discipline: String,
    pub teams: u32,
    pub effective_multiplier: f64,
    pub budget_funded: bool,
    pub research_gained: Milli,
    pub progress_after: Milli,
    pub work_required: Milli,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashflowLine {
    pub kind: String,
    pub label: String,
    pub resource: String,
    pub amount: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyLedger {
    pub date: Option<String>,
    pub before_orders: BTreeMap<String, Milli>,
    pub opening: BTreeMap<String, Milli>,
    pub produced: BTreeMap<String, Milli>,
    pub consumed: BTreeMap<String, Milli>,
    pub overflow: BTreeMap<String, Milli>,
    pub closing: BTreeMap<String, Milli>,
    pub net: BTreeMap<String, Milli>,
    pub shortages: BTreeMap<String, BTreeMap<String, Milli>>,
    pub expenses: Vec<ExpenseLine>,
    #[serde(default)]
    pub cashflows: Vec<CashflowLine>,
    pub orders: Vec<PendingOrder>,
    pub population: i64,
    pub growth: i64,
    pub unemployed: i64,
    pub jobs: BTreeMap<String, JobReport>,
    pub buildings_online: BTreeMap<String, u32>,
    pub research_points: BTreeMap<String, Milli>,
    pub rd_progress: Vec<RdProgressLine>,
    pub planet_society: PlanetSocietyReport,
    pub society_program: Option<SocietyProgramInstallment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeworldState {
    pub name: String,
    pub planet_class: String,
    pub stellaris_planet_class: Option<String>,
    pub population: i64,
    pub base_slots: BTreeMap<String, i64>,
    pub buildings: BTreeMap<String, u32>,
    pub priority_job: Option<String>,
    pub society_program: Option<SocietyProgramState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveRdProject {
    pub project_id: String,
    pub assigned_teams: u32,
    pub progress: Milli,
    pub work_required: Milli,
    pub started_on: String,
    pub months_spent: u32,
    pub total_budget_spent: BTreeMap<String, Milli>,
    pub funded_last_month: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RdState {
    pub base_team_capacity: u32,
    pub team_capacity: u32,
    pub completed: Vec<String>,
    pub active: Vec<ActiveRdProject>,
    pub stored_points: BTreeMap<String, Milli>,
    pub unlocked_modifiers: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildOrder {
    pub id: u64,
    pub item_id: String,
    pub kind: String,
    pub remaining_months: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetState {
    pub id: String,
    pub name: String,
    pub ship_type: String,
    pub ships: u32,
    pub system: String,
    pub route: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndustryState {
    pub queue: Vec<BuildOrder>,
    pub fleets: Vec<FleetState>,
    pub next_order_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurveyTargetRecord {
    pub target_id: String,
    pub system: String,
    pub asteroid_index: u32,
    pub survey_date: String,
    pub status: String,
    pub event_id: Option<String>,
    pub deposits: Vec<String>,
    pub modifiers: Vec<String>,
    pub outcome: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurveyState {
    pub enabled: bool,
    pub failures: u32,
    pub last_month: Option<u32>,
    pub targets: BTreeMap<String, SurveyTargetRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventOption {
    pub id: String,
    pub label: String,
    pub tooltip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventCard {
    pub instance_id: String,
    pub id: String,
    pub title: String,
    pub text: String,
    pub source: String,
    pub target: Option<String>,
    pub date: String,
    pub options: Vec<EventOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventHistoryEntry {
    pub instance_id: String,
    pub id: String,
    pub title: String,
    pub date: String,
    pub option_id: String,
    pub option_label: String,
    pub outcome: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsState {
    pub pending: Vec<EventCard>,
    pub history: Vec<EventHistoryEntry>,
    pub flags: BTreeSet<String>,
    pub vars: BTreeMap<String, f64>,
    pub instance_sequence: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTask {
    pub id: String,
    pub scheduled_on: String,
    pub date: String,
    pub status: String,
    pub weight: i32,
    pub preview: String,
    pub outcome: String,
    pub action: Action,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepSummary {
    pub start_date: String,
    pub end_date: String,
    pub months: u32,
    pub resource_delta: BTreeMap<String, Milli>,
    pub notes: Vec<String>,
    pub interrupted_by_event: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCandidateScore {
    pub action: Action,
    pub label: String,
    pub score: f64,
    pub factors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiDecision {
    pub profile: String,
    pub action: Action,
    pub label: String,
    pub reason: String,
    pub top_candidates: Vec<AiCandidateScore>,
}

pub const DAYS_PER_MONTH: u32 = 30;
pub const MONTHS_PER_YEAR: u32 = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Wait,
    Advance {
        months: u32,
    },
    AdvanceDays {
        days: u32,
        #[serde(default)]
        stop_on_delivery: bool,
    },
    Trade {
        side: String,
        resource: String,
        amount: i64,
    },
    Build {
        item_id: String,
    },
    MoveFleet {
        fleet_id: String,
        destination: String,
    },
    PrioritizeJob {
        job_id: String,
    },
    GovernHomeworld {
        months: u32,
    },
    SetSurvey {
        enabled: bool,
    },
    StartRdProject {
        project_id: String,
        teams: u32,
    },
    AssignRdTeams {
        project_id: String,
        teams: u32,
    },
    CancelRdProject {
        project_id: String,
    },
    ResolveEvent {
        instance_id: String,
        option_id: String,
    },
    SetStrategy {
        profile: String,
    },
    SetAiProfile {
        profile: String,
    },
    ScheduleTask {
        offset: u32,
        action: Box<Action>,
    },
    CancelTask {
        task_id: String,
    },
    SwitchWorldPack {
        world_pack_id: String,
    },
    ProduceIndustrialGood {
        good_id: String,
        quantity: u32,
    },
    ProduceShipPart {
        part_id: String,
        process_id: String,
        quantity: u32,
    },
    SaveBlueprint {
        blueprint: ShipBlueprint,
    },
    AcceptContract {
        contract_id: String,
    },
    StartShipyardBuild {
        blueprint_id: String,
        contract_id: Option<String>,
        #[serde(default)]
        auto_procure: bool,
    },
    RegisterPatent {
        process_id: String,
    },
    UnlockWorkshopImprovement {
        improvement_id: String,
    },
    LicensePatent {
        patent_id: String,
    },
    PromotePatent {
        patent_id: String,
    },
    SetCorporateStrategy {
        focus_mode: String,
        #[serde(default)]
        sourcing_policies: BTreeMap<String, String>,
    },
    BuyFromEcosystemCompany {
        company_id: String,
        quantity: u32,
    },
    SellToEcosystem {
        item_kind: String,
        item_id: String,
        quantity: u32,
    },
    LicenseBlueprintOut {
        blueprint_id: String,
        buyer_company_id: String,
    },
    BuyStudioBlueprint {
        company_id: String,
    },
    OutsourceBuildAssembly {
        build_id: String,
        company_id: String,
        labor_hours: u32,
    },
    FulfillSystemBuyOrder {
        order_id: String,
    },
    UpdateTutorial {
        #[serde(default)]
        active: Option<bool>,
        #[serde(default)]
        step: Option<u8>,
        #[serde(default)]
        completed: Option<bool>,
        #[serde(default)]
        skipped: Option<bool>,
        #[serde(default)]
        claim_reward: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TutorialState {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub skipped: bool,
    /// 0=HUD/Clock, 1=Accept Contract, 2=Blueprint Studio, 3=Manufacture/Build/Deliver, 4=Map/Ecosystem Graduation
    #[serde(default)]
    pub step: u8,
    #[serde(default)]
    pub reward_claimed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegalAction {
    pub action: Action,
    pub category: String,
    pub label: String,
    #[serde(default)]
    pub meta: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldState {
    pub save_id: String,
    pub save_kind: SaveKind,
    pub preset_id: String,
    pub stellaris_preset_ref: Option<String>,
    pub company_name: String,
    pub date: String,
    #[serde(default)]
    pub days_elapsed: u32,
    pub months_elapsed: u32,
    #[serde(default)]
    pub auto_pause_reason: Option<String>,
    pub seed: String,
    pub resources: BTreeMap<String, Milli>,
    pub capacity: BTreeMap<String, Milli>,
    pub market: BTreeMap<String, MarketQuote>,
    pub pending_orders: Vec<PendingOrder>,
    pub homeworld: HomeworldState,
    pub rd: RdState,
    pub industry: IndustryState,
    pub survey: SurveyState,
    pub events: EventsState,
    pub ship_company: ShipCompanyState,
    #[serde(default)]
    pub tutorial: TutorialState,
    pub strategy: String,
    pub ai_profile: String,
    pub tasks: Vec<ScheduledTask>,
    pub forecast: Option<EconomyLedger>,
    pub last_ledger: Option<EconomyLedger>,
    pub recent_reports: Vec<StepSummary>,
    pub last_ai_decision: Option<AiDecision>,
    /// Cached monthly Lua modifiers so mid-month daily ticks (`AdvanceDays`) execute with 0 Lua calls.
    #[serde(default)]
    pub cached_monthly_mods: Option<crate::hooks::ScriptModifiers>,
}

impl WorldState {
    pub fn format_date_from_days(start_year: i32, days_elapsed: u32) -> String {
        let total_months = days_elapsed / DAYS_PER_MONTH;
        let day = (days_elapsed % DAYS_PER_MONTH) + 1;
        let years = (total_months / MONTHS_PER_YEAR) as i32;
        let month = (total_months % MONTHS_PER_YEAR) + 1;
        format!("{:04}.{:02}.{:02}", start_year + years, month, day)
    }

    pub fn format_date(start_year: i32, months_elapsed: u32) -> String {
        Self::format_date_from_days(start_year, months_elapsed * DAYS_PER_MONTH)
    }

    pub fn day_of_month(&self) -> u32 {
        (self.days_elapsed % DAYS_PER_MONTH) + 1
    }

    pub fn used_rd_teams(&self) -> u32 {
        self.rd.active.iter().map(|p| p.assigned_teams).sum()
    }

    pub fn free_rd_teams(&self) -> u32 {
        self.rd.team_capacity.saturating_sub(self.used_rd_teams())
    }
}
