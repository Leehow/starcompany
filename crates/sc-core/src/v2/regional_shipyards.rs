//! Phase 4B (`p4b-regional-yards`, Master Spec §9.2):
//! Autonomous Governor & Noble Troop/Fleet Mobilization, Competing Regional Shipyards
//! (`RegionalShipyard`), Asymmetric Crown Shutdown (`SetGovernorShipyardShutdown`),
//! `2A` Empire-Wide Tech & Certified Blueprint Sharing (`15m` / `450d` Exclusivity + `400 bp` / `4.0%`
//! Statutory Internal Royalty), and Zero-Hardcoding Tier Stratification vs Imperial Shipyard Atrophy.
//!
//! Hard Engineering Invariants (`AGENTS.md`):
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i128` / `bp`), ZERO `f64` / `f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (`ZERO HashMap` / `HashSet`), zero `Uuid::new_v4()`.
//! - 100% Stock-Flow Consistent (`world.ledger.verify_invariants()`, zero post-genesis `External` money).
//! - 100% conserved natural persons (`PlanetPopPool` & `ShipOriginCohort` via `ship_cohorts`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;

use crate::v2::ledger::Posting;
use crate::v2::military;
use crate::v2::patent_ecosystem::{catalog, flag, num, rule, TechFrontier};
use crate::v2::ship_cohorts::{self, ShipCohortRole};
use crate::v2::types::{
    fnv1a64, AccountId, BlueprintV2, CharId, ColonizationStage, ComponentDevStage, ContractId,
    ControllerKind, CorpState, FleetDoctrine, FleetId, FleetV2, FrozenShipSpecs, HouseDealOffer,
    HouseId, HullClass, LocationId, NpcShipyardQuote, OwnerId, PlanetBuildingKind,
    PlanetGovernance, PlanetId, PlanetPopPool, PolityId, ProcurementContract, RfqSpec, RfqStatus,
    RfqTender, Seat, ShipId, ShipInstance, ShipOriginV2, SystemId, TrainingCohort, WorldV2,
    YardScale, PERSONS_PER_POP,
};
use sc_v2_data::{ops::lut::BakedLutBank, types::CompiledV2Data};
use serde_json::{json, Value};
use std::sync::Arc;

/// 15 months (`15 * 30 = 450` days) creator exclusivity window before empire-wide sharing (`2A`).
pub const SHARED_EXCLUSIVITY_DAYS: u64 = 450;
/// `400 bp` (`4.0%`) statutory internal tech royalty paid from build revenue to `creator_account` (`2A`).
pub const STATUTORY_TECH_ROYALTY_BP: u32 = 400;
/// Default imperial shipyard preference under feudal monarchy (`1,800 bp` = `+18.0%`).
pub const DEFAULT_MONARCHY_IMPERIAL_YARD_PREFERENCE_BP: u32 = 1_800;
/// Reduced imperial shipyard preference cap under parliamentary open-procurement regime (`250 bp`).
pub const PARLIAMENTARY_IMPERIAL_YARD_PREFERENCE_CAP_BP: u32 = 250;

pub const REGIONAL_YARD_MIN_DISTRICTS: u32 = 5;
pub const REGIONAL_YARD_FOUNDING_CAPEX_CR: i64 = 320;
pub const REGIONAL_YARD_FOUNDING_WORKING_CAPITAL_CR: i64 = 180;
pub const REGIONAL_YARD_UPGRADE_MEDIUM_CAPEX_CR: i64 = 900;
pub const REGIONAL_YARD_UPGRADE_CAPITAL_CAPEX_CR: i64 = 2_100;
pub const REGIONAL_YARD_ADD_BAY_CAPEX_CR: i64 = 420;

fn daily(luts: &BakedLutBank) -> &Value {
    luts.rule_at("/regional_daily")
        .expect("regional_daily rules")
}
fn config(world: &WorldV2) -> &Value {
    &catalog(world.data())["regional_shipyards"]
}
fn ops(data: &Arc<CompiledV2Data>, ctx: Value) -> Value {
    rule(data, "evaluate_regional_operations_and_month", ctx)
}
fn bid(data: &Arc<CompiledV2Data>, ctx: Value) -> Value {
    rule(data, "evaluate_regional_rfq_and_competition", ctx)
}
fn prof(cfg: &Value, scale: YardScale, imperial: bool) -> u32 {
    let prefix = if imperial { "imperial" } else { "regional" };
    num(cfg, &format!("{prefix}_{}_prof_bp", scale.key())) as u32
}
fn gain(cfg: &Value, scale: YardScale, kind: &str) -> u32 {
    num(cfg, &format!("{}_{kind}_gain_bp", scale.key())) as u32
}
fn labor_scale(world: &WorldV2) -> u32 {
    world.rules_cfg.ship_build_time_scale_bp
}
fn shock(world: &mut WorldV2, planet_id: &str, gov_id: Option<&str>, action: &str) -> u16 {
    let grievance = world
        .contracts
        .regional_shipyards
        .governor_yard_shutdown_grievance_bp
        .get(planet_id)
        .copied();
    let pl = world.galaxy.planets.get(planet_id);
    let out = ops(
        &world.data_arc(),
        json!({
            "mode": "shutdown_shock",
            "action": action,
            "had_grievance_entry": grievance.is_some(),
            "cur_grievance_bp": grievance,
            "cur_loyalty_bp": gov_id.and_then(|id|world.governance.governors.get(id)).map(|g|g.loyalty_bp),
            "cur_stability_bp": pl.map(|p|p.stability_bp),
            "cur_happiness_bp": pl.map(|p|p.happiness_bp),
            "cur_crime_bp": pl.map(|p|p.crime_bp),
        }),
    );
    let next = num(&out, "next_grievance_bp") as u16;
    if grievance.is_some() || action != "reopen" {
        world
            .contracts
            .regional_shipyards
            .governor_yard_shutdown_grievance_bp
            .insert(planet_id.to_owned(), next);
    }
    if let Some(g) = gov_id.and_then(|id| world.governance.governors.get_mut(id)) {
        g.loyalty_bp = num(&out, "next_loyalty_bp") as i32;
    }
    if let Some(p) = world.galaxy.planets.get_mut(planet_id) {
        p.stability_bp = num(&out, "next_stability_bp") as i32;
        p.happiness_bp = num(&out, "next_happiness_bp") as i32;
        p.crime_bp = num(&out, "next_crime_bp") as i32;
    }
    next
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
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

fn local_or_domestic_price(world: &WorldV2, polity_id: &str, res: &str) -> Milli {
    world
        .markets
        .domestic
        .get(polity_id)
        .and_then(|b| b.prices.get(res).copied())
        .or_else(|| world.markets.international.prices.get(res).copied())
        .unwrap_or_else(|| {
            let prices = world
                .luts()
                .rule_at("/supply_daily/default_prices_milli")
                .unwrap();
            Milli(
                prices[res]
                    .as_i64()
                    .unwrap_or_else(|| num(prices, "fallback")),
            )
        })
}

fn yard_scale_rank(scale: YardScale) -> u8 {
    match scale {
        YardScale::Small => 1,
        YardScale::Medium => 2,
        YardScale::Capital => 3,
    }
}

pub fn yard_scale_allows(max_scale: YardScale, req_scale: YardScale) -> bool {
    yard_scale_rank(max_scale) >= yard_scale_rank(req_scale)
}

// ============================= 1. Domain Records =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionalYardSponsorKind {
    Governor,
    NobleHouse,
}

impl RegionalYardSponsorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Governor => "governor",
            Self::NobleHouse => "noble_house",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Governor => "总督辖区官办船厂",
            Self::NobleHouse => "世袭贵族特许船厂",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionalYardSpecialization {
    EscortScreen,
    CruiserLine,
    HeavyCapitalShipbuilding,
    MerchantLogistics,
}

impl RegionalYardSpecialization {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EscortScreen => "escort_screen",
            Self::CruiserLine => "cruiser_line",
            Self::HeavyCapitalShipbuilding => "heavy_capital_shipbuilding",
            Self::MerchantLogistics => "merchant_logistics",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::EscortScreen => "轻型护航与快艇流水专精",
            Self::CruiserLine => "远洋巡洋舰队工程专精",
            Self::HeavyCapitalShipbuilding => "重型主力巨舰干坞专精",
            Self::MerchantLogistics => "武装商船与后勤工程专精",
        }
    }

    pub fn preferred_frontier(self) -> TechFrontier {
        match self {
            Self::EscortScreen => TechFrontier::MagneticTorchPropulsion,
            Self::CruiserLine => TechFrontier::FireControlSupercomputing,
            Self::HeavyCapitalShipbuilding => TechFrontier::KeelGravityMaterials,
            Self::MerchantLogistics => TechFrontier::ThermalSuperconductors,
        }
    }

    pub fn favored_hull_for_rd(self, max_scale: YardScale) -> HullClass {
        match (self, max_scale) {
            (Self::HeavyCapitalShipbuilding, YardScale::Capital) => HullClass::Battleship,
            (Self::HeavyCapitalShipbuilding, YardScale::Medium) => HullClass::Cruiser,
            (Self::CruiserLine, YardScale::Capital | YardScale::Medium) => HullClass::Cruiser,
            (Self::MerchantLogistics, _) => HullClass::Freighter,
            (_, YardScale::Small) => HullClass::Corvette,
            (Self::EscortScreen, _) => HullClass::Destroyer,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegionalBuildCustomer {
    GovernorProvince {
        planet_id: PlanetId,
    },
    NobleRetinue {
        house_id: HouseId,
        planet_id: PlanetId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionalBuildJob {
    pub job_id: String,
    pub customer: RegionalBuildCustomer,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub ship_name: String,
    pub specs: FrozenShipSpecs,
    #[serde(default)]
    pub shared_tech_entry_id: Option<String>,
    pub price_paid: Milli,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub started_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionalShipyard {
    pub yard_id: String,
    pub name_zh: String,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub polity_id: PolityId,
    pub sponsor_kind: RegionalYardSponsorKind,
    #[serde(default)]
    pub sponsor_house_id: Option<HouseId>,
    #[serde(default)]
    pub sponsor_gov_id: Option<CharId>,
    pub max_yard_scale: YardScale,
    pub slipway_bays: u8,
    pub proficiency_bp_by_scale: BTreeMap<YardScale, u32>,
    pub specialization: RegionalYardSpecialization,
    pub is_shutdown_by_crown: bool,
    #[serde(default)]
    pub active_jobs: Vec<RegionalBuildJob>,
    pub completed_deliveries: u32,
    pub rd_contribution_bp: u32,
    #[serde(default)]
    pub rd_progress_milli: i64,
    #[serde(default)]
    pub innovations_count: u32,
    #[serde(default = "default_tech_gen_one")]
    pub local_tech_gen: u16,
    #[serde(default)]
    pub royalties_earned: Milli,
    #[serde(default)]
    pub royalties_paid: Milli,
    #[serde(default)]
    pub deliveries_this_month_by_scale: BTreeMap<YardScale, u32>,
    #[serde(default)]
    pub idle_months_by_scale: BTreeMap<YardScale, u16>,
    pub founded_day: u64,
}

fn default_tech_gen_one() -> u16 {
    1
}

impl RegionalShipyard {
    pub fn ledger_account_id(yard_id: &str) -> AccountId {
        AccountId::NpcEco(format!("regional_yard:{yard_id}"))
    }

    pub fn ledger_account(&self) -> AccountId {
        Self::ledger_account_id(&self.yard_id)
    }

    pub fn npc_quote_id(&self) -> String {
        format!("regional_yard:{}", self.yard_id)
    }

    pub fn proficiency_bp(&self, scale: YardScale) -> u32 {
        self.proficiency_bp_with_luts(&crate::v2::policy_host::official_base_luts(), scale)
    }
    pub(crate) fn proficiency_bp_with_luts(&self, luts: &BakedLutBank, scale: YardScale) -> u32 {
        if let Some(&v) = self.proficiency_bp_by_scale.get(&scale) {
            return v;
        }
        self.prof(daily(luts), scale)
    }
    fn prof(&self, cfg: &Value, scale: YardScale) -> u32 {
        self.proficiency_bp_by_scale
            .get(&scale)
            .copied()
            .unwrap_or_else(|| prof(cfg, scale, false))
    }
    pub fn daily_labor_capacity(&self, scale: YardScale) -> u32 {
        self.capacity(daily(&crate::v2::policy_host::official_base_luts()), scale)
    }
    fn capacity(&self, cfg: &Value, scale: YardScale) -> u32 {
        let base = num(&cfg["scales"][scale.key()], "base_daily_labor_per_berth");
        let entry = &cfg["specializations"][self.specialization.as_str()];
        let bonus = if entry["favored_scale"] == scale.key() {
            num(entry, "daily_labor_bp")
        } else {
            10_000
        };
        ((base * i64::from(self.prof(cfg, scale)) / 10_000) * bonus / 10_000)
            .clamp(num(cfg, "daily_labor_min"), num(cfg, "daily_labor_max")) as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedTechKind {
    CertifiedBlueprint,
    SubsystemBreakthrough,
}

impl SharedTechKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::CertifiedBlueprint => "认证舰型总装蓝图",
            Self::SubsystemBreakthrough => "舰载核心子系统技术",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedTechEntry {
    pub entry_id: String,
    pub polity_id: PolityId,
    pub kind: SharedTechKind,
    pub source_id: String,
    #[serde(default)]
    pub diffused_corp_blueprint_id: Option<String>,
    pub title_zh: String,
    pub creator_account: AccountId,
    #[serde(default)]
    pub creator_yard_id: Option<String>,
    pub creator_label_zh: String,
    #[serde(default)]
    pub hull_class: Option<HullClass>,
    #[serde(default)]
    pub yard_scale: Option<YardScale>,
    pub frontier: TechFrontier,
    pub tech_gen: u16,
    pub quality_bonus_bp: u32,
    #[serde(default)]
    pub specs_snapshot: Option<FrozenShipSpecs>,
    pub created_day: u64,
    pub shared_unlock_day: u64,
    #[serde(default)]
    pub unlocked_diffused: bool,
    pub royalty_bp: u32,
    #[serde(default)]
    pub times_licensed_builds: u32,
    #[serde(default)]
    pub cumulative_royalties_paid: Milli,
}

impl SharedTechEntry {
    #[inline]
    pub fn is_unlocked_at(&self, day: u64) -> bool {
        day >= self.shared_unlock_day
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImperialTechSharingBook {
    pub polity_id: PolityId,
    pub entries: BTreeMap<String, SharedTechEntry>,
    #[serde(default)]
    pub source_to_entry_id: BTreeMap<String, String>,
    #[serde(default)]
    pub baseline_ignored_sources: BTreeSet<String>,
    #[serde(default)]
    pub contract_shared_entry_by_id: BTreeMap<ContractId, String>,
    #[serde(default)]
    pub tender_shared_entry_by_id: BTreeMap<ContractId, String>,
    #[serde(default)]
    pub royalty_settled_by_key: BTreeMap<String, Milli>,
    #[serde(default = "default_base_tech_level_bp")]
    pub empire_shared_tech_level_bp: u32,
    #[serde(default)]
    pub last_monthly_regional_rd_bp: u32,
    #[serde(default)]
    pub cumulative_royalties_to_imperial_corp: Milli,
    #[serde(default)]
    pub cumulative_royalties_to_regional_yards: Milli,
    #[serde(default)]
    pub pending_diffusion_queue: BTreeSet<(u64, String)>,
    #[serde(default)]
    pub pending_diffusion_indexed_entries: usize,
    #[serde(default)]
    pub last_corp_sync_fp: BTreeMap<String, (usize, u64, usize, u64, usize, usize)>,
}

impl ImperialTechSharingBook {
    fn insert_entry_indexed(&mut self, entry_id: String, entry: SharedTechEntry) {
        let was_synced = self.pending_diffusion_indexed_entries == self.entries.len();
        let unlock_day = entry.shared_unlock_day;
        let pending = !entry.unlocked_diffused;
        self.entries.insert(entry_id.clone(), entry);
        if was_synced {
            if pending {
                self.pending_diffusion_queue.insert((unlock_day, entry_id));
            }
            self.pending_diffusion_indexed_entries = self.entries.len();
        }
    }

    fn ensure_pending_diffusion_index(&mut self) {
        if self.pending_diffusion_indexed_entries == self.entries.len() {
            return;
        }
        self.pending_diffusion_queue.clear();
        for (eid, e) in &self.entries {
            if !e.unlocked_diffused {
                self.pending_diffusion_queue
                    .insert((e.shared_unlock_day, eid.clone()));
            }
        }
        self.pending_diffusion_indexed_entries = self.entries.len();
    }
}

fn default_base_tech_level_bp() -> u32 {
    10_000
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ImperialAtrophyStage {
    #[default]
    Healthy,
    Rusting,
    Atrophied,
    HollowedOut,
}

impl ImperialAtrophyStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Rusting => "rusting",
            Self::Atrophied => "atrophied",
            Self::HollowedOut => "hollowed_out",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Healthy => "主干坞鼎盛熟练",
            Self::Rusting => "久疏大单·产线生疏",
            Self::Atrophied => "帝国船厂退化",
            Self::HollowedOut => "主力干坞空心化",
        }
    }

    pub fn warning_zh(self) -> &'static str {
        match self {
            Self::Healthy => "帝国主船厂维持主力舰/中型舰高熟练度优势，与地方护航船厂形成健康分层。",
            Self::Rusting => "帝国主船厂连续数月缺乏主力舰/中型舰建造与改装工时，高级焊工与舾装班组开始流失。",
            Self::Atrophied => "警告：帝国主船厂因长期停滞或溢价失单发生熟练度退化，造船专精诸侯重型船坞已具备夺取皇室主力舰订单的性价比！",
            Self::HollowedOut => "危局：帝国主船厂重型干坞严重空心化，主力舰订单已倒向地方诸侯重工船坞！",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImperialShipyardHealth {
    pub proficiency_bp_by_scale: BTreeMap<YardScale, u32>,
    #[serde(default)]
    pub idle_months_by_scale: BTreeMap<YardScale, u16>,
    #[serde(default)]
    pub deliveries_this_month_by_scale: BTreeMap<YardScale, u32>,
    #[serde(default)]
    pub atrophy_stage: ImperialAtrophyStage,
    #[serde(default)]
    pub contracts_won_by_imperial: u32,
    #[serde(default)]
    pub contracts_won_by_regional: u32,
    #[serde(default)]
    pub main_fleet_contracts_lost_to_regional: u32,
}

impl Default for ImperialShipyardHealth {
    fn default() -> Self {
        Self::new(daily(&crate::v2::policy_host::official_base_luts()))
    }
}
impl ImperialShipyardHealth {
    fn new(cfg: &Value) -> Self {
        let prof = YardScale::ALL
            .into_iter()
            .map(|s| (s, prof(cfg, s, true)))
            .collect();
        Self {
            proficiency_bp_by_scale: prof,
            idle_months_by_scale: BTreeMap::new(),
            deliveries_this_month_by_scale: BTreeMap::new(),
            atrophy_stage: ImperialAtrophyStage::Healthy,
            contracts_won_by_imperial: 0,
            contracts_won_by_regional: 0,
            main_fleet_contracts_lost_to_regional: 0,
        }
    }
}

impl ImperialShipyardHealth {
    pub fn proficiency_bp(&self, scale: YardScale) -> u32 {
        self.proficiency_bp_with_luts(&crate::v2::policy_host::official_base_luts(), scale)
    }
    pub(crate) fn proficiency_bp_with_luts(&self, luts: &BakedLutBank, scale: YardScale) -> u32 {
        if let Some(&v) = self.proficiency_bp_by_scale.get(&scale) {
            return v;
        }
        self.prof(daily(luts), scale)
    }
    fn prof(&self, cfg: &Value, scale: YardScale) -> u32 {
        self.proficiency_bp_by_scale
            .get(&scale)
            .copied()
            .unwrap_or_else(|| prof(cfg, scale, true))
    }
    pub fn refresh_atrophy_stage(&mut self) {
        self.refresh(
            &CompiledV2Data::official_base(),
            daily(&crate::v2::policy_host::official_base_luts()),
        );
    }
    fn refresh(&mut self, _data: &Arc<CompiledV2Data>, cfg: &Value) {
        self.refresh_after_delivery(cfg);
    }
    fn refresh_after_delivery(&mut self, cfg: &Value) {
        let peak = self
            .prof(cfg, YardScale::Capital)
            .max(self.prof(cfg, YardScale::Medium)) as i64;
        let idle = [YardScale::Capital, YardScale::Medium]
            .iter()
            .filter_map(|s| self.idle_months_by_scale.get(s))
            .max()
            .copied()
            .unwrap_or_default() as i64;
        let lost = self.main_fleet_contracts_lost_to_regional as i64;
        let stage = cfg["atrophy"]
            .as_array()
            .expect("baked atrophy stages")
            .iter()
            .find(|row| {
                row["below"].as_i64().is_none_or(|limit| peak < limit)
                    && row["idle"].as_i64().is_none_or(|limit| idle >= limit)
                    && row["lost"].as_i64().is_none_or(|limit| lost >= limit)
            })
            .expect("exhaustive atrophy stages");
        self.atrophy_stage =
            serde_json::from_value(stage["stage"].clone()).expect("valid atrophy stage");
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalMilitaryTelemetry {
    pub planet_id: PlanetId,
    pub cumulative_drafted_persons: i64,
    pub cumulative_training_wages_paid: Milli,
    pub orders_placed_regional: u32,
    pub orders_placed_imperial_corp: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionalShipyardsBook {
    pub yards: BTreeMap<String, RegionalShipyard>,
    #[serde(default)]
    pub yard_by_planet: BTreeMap<PlanetId, String>,
    #[serde(default)]
    pub tech_sharing_by_polity: BTreeMap<PolityId, ImperialTechSharingBook>,
    #[serde(default)]
    pub imperial_health_by_polity: BTreeMap<PolityId, ImperialShipyardHealth>,
    #[serde(default)]
    pub imperial_preference_override_bp: BTreeMap<PolityId, u32>,
    #[serde(default)]
    pub provincial_fleets_by_planet: BTreeMap<PlanetId, FleetId>,
    #[serde(default)]
    pub governor_yard_shutdown_grievance_bp: BTreeMap<PlanetId, u16>,
    #[serde(default)]
    pub local_military_by_planet: BTreeMap<PlanetId, LocalMilitaryTelemetry>,
}

// ============================= 2. Genesis & Preference Helpers =============================

pub fn init_regional_shipyards_genesis(world: &mut WorldV2) {
    let luts = world.runtime_luts.as_ref().expect("bound yard runtime");
    let cfg = daily(luts);
    let polities = &world.polities;
    let corps = &world.corps;
    let book = &mut world.contracts.regional_shipyards;

    for pid in polities.keys() {
        if crate::v2::wild_factions::is_non_civilized_polity(pid.as_str()) {
            continue;
        }
        if let Some(existing) = book.tech_sharing_by_polity.get_mut(pid.as_str()) {
            if existing.polity_id.as_str() != pid.as_str() {
                existing.polity_id.clear();
                existing.polity_id.push_str(pid.as_str());
            }
            if existing.empire_shared_tech_level_bp == 0 {
                existing.empire_shared_tech_level_bp = 10_000;
            }
        } else {
            book.tech_sharing_by_polity.insert(
                pid.clone(),
                ImperialTechSharingBook {
                    polity_id: pid.clone(),
                    empire_shared_tech_level_bp: 10_000,
                    ..Default::default()
                },
            );
        }
        if !book.imperial_health_by_polity.contains_key(pid.as_str()) {
            book.imperial_health_by_polity
                .insert(pid.clone(), ImperialShipyardHealth::new(cfg));
        }
    }

    let all_valid_polities = book.tech_sharing_by_polity.keys().all(|pid| {
        polities.contains_key(pid.as_str())
            && !crate::v2::wild_factions::is_non_civilized_polity(pid.as_str())
    });

    for corp in corps.values() {
        for bp_id in corp.blueprints.keys() {
            let key = bp_id.as_str();
            for (pid, entry) in &mut book.tech_sharing_by_polity {
                if !all_valid_polities
                    && (!polities.contains_key(pid.as_str())
                        || crate::v2::wild_factions::is_non_civilized_polity(pid.as_str()))
                {
                    continue;
                }
                if !entry.baseline_ignored_sources.contains(key) {
                    entry.baseline_ignored_sources.insert(bp_id.clone());
                }
            }
        }
        for d in corp.science.components.values() {
            if !d.is_baseline_gen0 {
                continue;
            }
            let mut buf = [0u8; 128];
            let written_len: Option<usize> = {
                use std::io::Write;
                let mut cursor = &mut buf[..];
                if write!(cursor, "{}@r{}", d.id, d.revision).is_ok() {
                    let written = 128 - cursor.len();
                    std::str::from_utf8(&buf[..written]).ok().map(|_| written)
                } else {
                    None
                }
            };
            let fallback: Option<String> = if written_len.is_none() {
                Some(format!("{}@r{}", d.id, d.revision))
            } else {
                None
            };
            let key: &str = if let Some(len) = written_len {
                std::str::from_utf8(&buf[..len]).expect("validated utf8")
            } else {
                fallback.as_deref().unwrap()
            };
            for (pid, entry) in &mut book.tech_sharing_by_polity {
                if !all_valid_polities
                    && (!polities.contains_key(pid.as_str())
                        || crate::v2::wild_factions::is_non_civilized_polity(pid.as_str()))
                {
                    continue;
                }
                if !entry.baseline_ignored_sources.contains(key) {
                    entry.baseline_ignored_sources.insert(key.to_owned());
                }
            }
        }
    }
}

/// Authoritative imperial shipyard procurement preference in bp (`1,800 bp` default under monarchy;
/// `p4c` can lower this dynamically via `set_polity_imperial_yard_preference_bp` when parliamentary!).
pub fn polity_imperial_yard_preference_bp(world: &WorldV2, polity_id: &str) -> u32 {
    world
        .contracts
        .regional_shipyards
        .imperial_preference_override_bp
        .get(polity_id)
        .copied()
        .unwrap_or_else(|| {
            u32::from(
                crate::v2::rebellion_regime::polity_imperial_yard_preference_bp(world, polity_id),
            )
        })
}

pub fn set_polity_imperial_yard_preference_bp(world: &mut WorldV2, polity_id: &str, pref_bp: u32) {
    let cap = num(daily(world.luts()), "max_imperial_preference_override_bp") as u32;
    world
        .contracts
        .regional_shipyards
        .imperial_preference_override_bp
        .insert(polity_id.to_string(), pref_bp.min(cap));
}

pub fn imperial_corp_proficiency_bp(world: &WorldV2, polity_id: &str, scale: YardScale) -> u32 {
    world
        .contracts
        .regional_shipyards
        .imperial_health_by_polity
        .get(polity_id)
        .map(|h| h.prof(daily(world.luts()), scale))
        .unwrap_or_else(|| prof(daily(world.luts()), scale, true))
}

pub fn record_imperial_corp_delivery(world: &mut WorldV2, polity_id: &str, hull_class: HullClass) {
    let scale = hull_class.yard_scale();
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let health = world
        .contracts
        .regional_shipyards
        .imperial_health_by_polity
        .entry(polity_id.to_string())
        .or_insert_with(|| ImperialShipyardHealth::new(cfg));
    *health
        .deliveries_this_month_by_scale
        .entry(scale)
        .or_insert(0) += 1;
    health.idle_months_by_scale.insert(scale, 0);
    let cur = health.prof(cfg, scale);
    let gain = gain(cfg, scale, "imperial_delivery");
    health.proficiency_bp_by_scale.insert(
        scale,
        (cur + gain).min(num(cfg, "max_proficiency_bp") as u32),
    );
    health.refresh_after_delivery(cfg);
}

// ============================= 3. Asymmetric Crown Shutdown Command =============================

/// Space Lord decree to shut down or reopen an appointed Governor's `RegionalShipyard` (`§9.2.2`).
///
/// - Succeeds on `PlanetGovernance::AppointedGov` planets: halts/resumes competing RFQ bids & R&D,
///   records persistent `governor_yard_shutdown_grievance_bp`, lowers governor loyalty, and bumps local unrest.
/// - Rejects on `PlanetGovernance::FeudalFief` Noble planets: feudal charter protects hereditary fief
///   shipyards unless the fief itself is revoked!
pub fn set_governor_shipyard_shutdown(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    shutdown: bool,
) -> Result<String, CoreError> {
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星球: {planet_id}")))?
        .clone();
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction(
            "无权干预非本国管辖星球的地方船厂".into(),
        ));
    }

    let gov_mode = world
        .governance
        .planets
        .get(planet_id)
        .map(|r| r.governance.clone())
        .unwrap_or(PlanetGovernance::DirectRule);

    let gov_id = match gov_mode {
        PlanetGovernance::FeudalFief { house_id, .. }
        | PlanetGovernance::Revolt { house_id, .. } => {
            let h_name = world
                .governance
                .houses
                .get(&house_id)
                .map(|h| h.name.as_str())
                .unwrap_or(house_id.as_str());
            return Err(CoreError::InvalidAction(format!(
                "世袭贵族「{h_name}」在 {} 的特许船厂受《封建特许状》保护，皇权不可直接强制关停（除非先行撤藩收回封地）",
                planet.name
            )));
        }
        PlanetGovernance::AppointedGov { gov_id, .. } => gov_id,
        _ => {
            return Err(CoreError::InvalidAction(format!(
                "星球 {} 当前非流官总督辖区，无总督官办船厂可供裁撤或重开",
                planet.name
            )));
        }
    };

    let yard_id = world
        .contracts
        .regional_shipyards
        .yard_by_planet
        .get(planet_id)
        .cloned()
        .ok_or_else(|| {
            CoreError::InvalidAction(format!("总督辖区 {} 尚未成立地方舰船公司", planet.name))
        })?;

    let (yard_name, was_shutdown) = {
        let yard = world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(&yard_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到地方船厂档案: {yard_id}")))?;
        let prev = yard.is_shutdown_by_crown;
        yard.is_shutdown_by_crown = shutdown;
        (yard.name_zh.clone(), prev)
    };

    if shutdown == was_shutdown {
        return Ok(format!(
            "「{yard_name}」当前已处于{}状态",
            if shutdown {
                "皇室查封停摆"
            } else {
                "正常营业"
            }
        ));
    }

    if shutdown {
        let new_grievance = shock(world, planet_id, Some(&gov_id), "shutdown");
        let _ = crate::v2::rebellion_regime::record_governor_shipyard_shutdown(
            world, polity_id, planet_id, shutdown,
        );
        refresh_open_rfq_regional_anchors(world, polity_id);
        Ok(format!(
            "已颁诏查封关停流官总督辖区船厂「{yard_name}」（停止竞标与科研；总督积怨升至 {} bp，{} 治安与稳定度承压）",
            new_grievance, planet.name
        ))
    } else {
        shock(world, planet_id, Some(&gov_id), "reopen");
        let _ = crate::v2::rebellion_regime::record_governor_shipyard_shutdown(
            world, polity_id, planet_id, shutdown,
        );
        refresh_open_rfq_regional_anchors(world, polity_id);
        Ok(format!(
            "已准许总督辖区船厂「{yard_name}」启封复工，恢复军购竞标与地方舰艇研发"
        ))
    }
}

// ============================= 4. `2A` Empire Tech & Blueprint Sharing Pool =============================

fn ensure_polity_sharing_book<'a>(
    book: &'a mut RegionalShipyardsBook,
    polity_id: &str,
) -> &'a mut ImperialTechSharingBook {
    book.tech_sharing_by_polity
        .entry(polity_id.to_string())
        .or_insert_with(|| ImperialTechSharingBook {
            polity_id: polity_id.to_string(),
            empire_shared_tech_level_bp: 10_000,
            ..Default::default()
        })
}

/// Register a newly designed/certified Imperial Corp blueprint or component tech into the host
/// polity's `ImperialTechSharingBook` with a 15-month (`450`-day) exclusivity window (`2A`).
pub fn register_imperial_corp_blueprint_for_sharing(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: &str,
) -> Option<String> {
    let (host_polity_id, corp_name, bp) = {
        let corp = world.corps.get(corp_id)?;
        let bp = corp.blueprints.get(blueprint_id)?.clone();
        (corp.host_polity_id.clone(), corp.name.clone(), bp)
    };

    // Never re-register a blueprint that itself came from a Regional Shipyard shared diffusion!
    if blueprint_id.starts_with("bp_reg_shared_") {
        return None;
    }

    let source_key = format!("corp_bp:{corp_id}:{blueprint_id}");
    {
        let sbook =
            ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, &host_polity_id);
        if sbook.baseline_ignored_sources.contains(blueprint_id)
            || sbook.baseline_ignored_sources.contains(&source_key)
        {
            return None;
        }
        if let Some(existing) = sbook.source_to_entry_id.get(&source_key) {
            return Some(existing.clone());
        }
    }

    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let entry_id = world.ids.alloc("shrd");
    let now_day = world.clock.day;
    let scale = bp.hull_class.yard_scale();
    let frontier = match scale {
        YardScale::Capital => TechFrontier::KeelGravityMaterials,
        YardScale::Medium => TechFrontier::HeavyNavalOrdnance,
        YardScale::Small => TechFrontier::MagneticTorchPropulsion,
    };
    let quality_bonus_bp = compute_specs_quality_bonus_bp(cfg, &bp.specs);
    let tech_gen = bp.block_number.max(2);

    let entry = SharedTechEntry {
        entry_id: entry_id.clone(),
        polity_id: host_polity_id.clone(),
        kind: SharedTechKind::CertifiedBlueprint,
        source_id: blueprint_id.to_string(),
        diffused_corp_blueprint_id: Some(blueprint_id.to_string()),
        title_zh: format!("{} ({})", bp.name, corp_name),
        creator_account: AccountId::Corp(corp_id.to_string()),
        creator_yard_id: None,
        creator_label_zh: corp_name,
        hull_class: Some(bp.hull_class),
        yard_scale: Some(scale),
        frontier,
        tech_gen,
        quality_bonus_bp,
        specs_snapshot: Some(bp.specs),
        created_day: now_day,
        shared_unlock_day: now_day + num(cfg, "shared_exclusivity_days") as u64,
        unlocked_diffused: false,
        royalty_bp: num(cfg, "statutory_tech_royalty_bp") as u32,
        times_licensed_builds: 0,
        cumulative_royalties_paid: Milli::ZERO,
    };

    let sbook =
        ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, &host_polity_id);
    sbook
        .source_to_entry_id
        .insert(source_key, entry_id.clone());
    sbook
        .source_to_entry_id
        .insert(blueprint_id.to_string(), entry_id.clone());
    sbook.empire_shared_tech_level_bp = sbook
        .empire_shared_tech_level_bp
        .saturating_add(num(cfg, "corp_bp_tech_level_add_bp") as u32)
        .min(num(cfg, "empire_tech_max_bp") as u32);
    sbook.insert_entry_indexed(entry_id.clone(), entry);
    Some(entry_id)
}

#[inline]
fn sharing_book_has_component_rev(
    sb: &ImperialTechSharingBook,
    comp_id: &str,
    revision: u16,
) -> bool {
    use std::io::Write;
    let mut buf = [0u8; 128];
    let mut cursor = &mut buf[..];
    if write!(cursor, "{comp_id}@r{revision}").is_ok() {
        let written = 128 - cursor.len();
        if let Ok(key) = std::str::from_utf8(&buf[..written]) {
            return sb.baseline_ignored_sources.contains(key)
                || sb.source_to_entry_id.contains_key(key);
        }
    }
    let fallback = format!("{comp_id}@r{revision}");
    sb.baseline_ignored_sources.contains(fallback.as_str())
        || sb.source_to_entry_id.contains_key(fallback.as_str())
}

#[inline]
fn mix_corp_sync_u64(mut acc: u64, x: u64) -> u64 {
    acc = acc.wrapping_add(x.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    acc ^= acc >> 30;
    acc = acc.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    acc ^= acc >> 27;
    acc
}

#[inline]
fn compute_corp_innovation_fp(corp: &CorpState) -> (usize, u64, usize, u64) {
    let mut bp_cnt: usize = 0;
    let mut bp_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in corp.blueprints.values() {
        if (b.created_day > 0 || b.block_number > 1 || b.block_layout.is_some())
            && !b.id.starts_with("bp_reg_shared_")
        {
            bp_cnt += 1;
            let bytes = b.id.as_bytes();
            let edges = if bytes.is_empty() {
                0u64
            } else {
                (u64::from(bytes[0]) << 16)
                    | (u64::from(bytes[bytes.len() / 2]) << 8)
                    | u64::from(bytes[bytes.len() - 1])
            };
            let tag = b
                .created_day
                .wrapping_mul(0x1000_0000_01b3)
                ^ (u64::from(b.block_number) << 40)
                ^ ((bytes.len() as u64) << 24)
                ^ edges;
            bp_hash = mix_corp_sync_u64(bp_hash, tag);
        }
    }

    let mut comp_cnt: usize = 0;
    let mut comp_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for d in corp.science.components.values() {
        if !d.is_baseline_gen0 && matches!(d.stage, ComponentDevStage::Certified) {
            comp_cnt += 1;
            let bytes = d.id.as_bytes();
            let edges = if bytes.is_empty() {
                0u64
            } else {
                (u64::from(bytes[0]) << 16)
                    | (u64::from(bytes[bytes.len() / 2]) << 8)
                    | u64::from(bytes[bytes.len() - 1])
            };
            let tag = (u64::from(d.revision) << 40)
                ^ ((bytes.len() as u64) << 24)
                ^ edges;
            comp_hash = mix_corp_sync_u64(comp_hash, tag);
        }
    }

    (bp_cnt, bp_hash, comp_cnt, comp_hash)
}

/// Scan Imperial Corp certified components & non-baseline blueprints to ensure all post-genesis
/// certifications enter the `450`-day `ImperialTechSharingBook` exclusivity pipeline.
pub fn sync_corp_innovations_to_sharing_pool(world: &mut WorldV2) {
    let mut pending: Vec<(
        String,
        String,
        String,
        Vec<String>,
        Vec<(String, String, u16, u32)>,
    )> = Vec::new();
    let mut fp_updates: Vec<(String, String, (usize, u64, usize, u64))> = Vec::new();
    for (cid, corp) in &world.corps {
        let sbook = world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .get(&corp.host_polity_id);
        let (bp_cnt, bp_hash, comp_cnt, comp_hash) = compute_corp_innovation_fp(corp);
        let ignored_len = sbook.map_or(0, |sb| sb.baseline_ignored_sources.len());
        let source_len = sbook.map_or(0, |sb| sb.source_to_entry_id.len());
        let fp = (bp_cnt, bp_hash, comp_cnt, comp_hash, ignored_len, source_len);
        if sbook.and_then(|sb| sb.last_corp_sync_fp.get(cid)) == Some(&fp) {
            continue;
        }

        let has_new_bp = bp_cnt > 0
            && corp.blueprints.values().any(|b| {
                !b.id.starts_with("bp_reg_shared_")
                    && (b.created_day > 0 || b.block_number > 1 || b.block_layout.is_some())
                    && !sbook.is_some_and(|sb| {
                        sb.baseline_ignored_sources.contains(b.id.as_str())
                            || sb.source_to_entry_id.contains_key(b.id.as_str())
                    })
            });
        let has_new_comp = comp_cnt > 0
            && corp.science.components.values().any(|d| {
                !d.is_baseline_gen0
                    && matches!(d.stage, ComponentDevStage::Certified)
                    && !sbook
                        .is_some_and(|sb| sharing_book_has_component_rev(sb, &d.id, d.revision))
            });
        if !has_new_bp && !has_new_comp {
            if sbook.is_some() {
                fp_updates.push((
                    corp.host_polity_id.clone(),
                    cid.clone(),
                    (bp_cnt, bp_hash, comp_cnt, comp_hash),
                ));
            }
            continue;
        }
        let bps: Vec<String> = if has_new_bp {
            corp.blueprints
                .values()
                .filter(|b| {
                    !b.id.starts_with("bp_reg_shared_")
                        && (b.created_day > 0 || b.block_number > 1 || b.block_layout.is_some())
                        && !sbook.is_some_and(|sb| {
                            sb.baseline_ignored_sources.contains(b.id.as_str())
                                || sb.source_to_entry_id.contains_key(b.id.as_str())
                        })
                })
                .map(|b| b.id.clone())
                .collect()
        } else {
            Vec::new()
        };
        let comps: Vec<(String, String, u16, u32)> = if has_new_comp {
            corp.science
                .components
                .values()
                .filter(|d| {
                    !d.is_baseline_gen0
                        && matches!(d.stage, ComponentDevStage::Certified)
                        && !sbook
                            .is_some_and(|sb| sharing_book_has_component_rev(sb, &d.id, d.revision))
                })
                .map(|d| {
                    let rev_key = format!("{}@r{}", d.id, d.revision);
                    let inn = d
                        .measured_specs
                        .as_ref()
                        .unwrap_or(&d.predicted_specs)
                        .innovation_score_bp;
                    (rev_key, d.name.clone(), d.revision.max(2), inn)
                })
                .collect()
        } else {
            Vec::new()
        };
        pending.push((
            cid.clone(),
            corp.host_polity_id.clone(),
            corp.name.clone(),
            bps,
            comps,
        ));
        fp_updates.push((
            corp.host_polity_id.clone(),
            cid.clone(),
            (bp_cnt, bp_hash, comp_cnt, comp_hash),
        ));
    }

    if !pending.is_empty() {
        let luts = world.runtime_luts.clone().expect("bound yard runtime");
        let cfg = daily(&luts);
        for (cid, host_pid, corp_name, new_bps, new_comps) in pending {
            for bp_id in new_bps {
                let _ = register_imperial_corp_blueprint_for_sharing(world, &cid, &bp_id);
            }
            for (rev_key, cname, rev, inn_bp) in new_comps {
                if world
                    .contracts
                    .regional_shipyards
                    .tech_sharing_by_polity
                    .get(&host_pid)
                    .is_some_and(|sb| {
                        sb.baseline_ignored_sources.contains(rev_key.as_str())
                            || sb.source_to_entry_id.contains_key(rev_key.as_str())
                    })
                {
                    continue;
                }
                let entry_id = world.ids.alloc("shrd");
                let now_day = world.clock.day;
                let entry = SharedTechEntry {
                    entry_id: entry_id.clone(),
                    polity_id: host_pid.clone(),
                    kind: SharedTechKind::SubsystemBreakthrough,
                    source_id: rev_key.clone(),
                    diffused_corp_blueprint_id: None,
                    title_zh: format!("{cname} ({corp_name})"),
                    creator_account: AccountId::Corp(cid.clone()),
                    creator_yard_id: None,
                    creator_label_zh: corp_name.clone(),
                    hull_class: None,
                    yard_scale: None,
                    frontier: TechFrontier::FireControlSupercomputing,
                    tech_gen: rev,
                    quality_bonus_bp: (inn_bp / num(cfg, "corp_comp_quality_div") as u32).clamp(
                        num(cfg, "corp_comp_quality_min_bp") as u32,
                        num(cfg, "corp_comp_quality_max_bp") as u32,
                    ),
                    specs_snapshot: None,
                    created_day: now_day,
                    shared_unlock_day: now_day + num(cfg, "shared_exclusivity_days") as u64,
                    unlocked_diffused: false,
                    royalty_bp: num(cfg, "statutory_tech_royalty_bp") as u32,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                };
                let sbook =
                    ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, &host_pid);
                sbook.source_to_entry_id.insert(rev_key, entry_id.clone());
                sbook.empire_shared_tech_level_bp = sbook
                    .empire_shared_tech_level_bp
                    .saturating_add(num(cfg, "corp_comp_tech_level_add_bp") as u32)
                    .min(num(cfg, "empire_tech_max_bp") as u32);
                sbook.insert_entry_indexed(entry_id, entry);
            }
        }
    }

    for (host_pid, cid, (bp_cnt, bp_hash, comp_cnt, comp_hash)) in fp_updates {
        if let Some(sbook) = world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .get_mut(&host_pid)
        {
            let updated_fp = (
                bp_cnt,
                bp_hash,
                comp_cnt,
                comp_hash,
                sbook.baseline_ignored_sources.len(),
                sbook.source_to_entry_id.len(),
            );
            sbook.last_corp_sync_fp.insert(cid, updated_fp);
        }
    }
}

/// Register a regional shipyard innovation (specialist blueprint + tech frontier breakthrough)
/// into `ImperialTechSharingBook` with `shared_unlock_day = now_day + 450`.
pub fn register_regional_yard_innovation(
    world: &mut WorldV2,
    yard_id: &str,
    hull_class: HullClass,
    title_zh: String,
    mut specs: FrozenShipSpecs,
    quality_bonus_bp: u32,
) -> Result<String, CoreError> {
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    clamp_regional_specs_to_t3_ceiling(world, hull_class, &mut specs);
    let max_gen = num(config(world), "rd_max_local_tech_gen") as u16;
    let floor = num(config(world), "innovation_min_bp") as u32;
    let (polity_id, yard_name, yard_acc, frontier, tech_gen) = {
        let yard = world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(yard_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到地方船厂: {yard_id}")))?;
        yard.innovations_count += 1;
        yard.local_tech_gen = yard.local_tech_gen.saturating_add(1).min(max_gen);
        yard.rd_contribution_bp = yard
            .rd_contribution_bp
            .saturating_add(quality_bonus_bp.max(floor));
        (
            yard.polity_id.clone(),
            yard.name_zh.clone(),
            yard.ledger_account(),
            yard.specialization.preferred_frontier(),
            yard.local_tech_gen,
        )
    };

    let entry_id = world.ids.alloc("shrd");
    let now_day = world.clock.day;
    let diffused_bp_id = format!("bp_reg_shared_{entry_id}");
    let source_id = format!("reg_bp:{yard_id}:{entry_id}");

    let entry = SharedTechEntry {
        entry_id: entry_id.clone(),
        polity_id: polity_id.clone(),
        kind: SharedTechKind::CertifiedBlueprint,
        source_id: source_id.clone(),
        diffused_corp_blueprint_id: Some(diffused_bp_id.clone()),
        title_zh,
        creator_account: yard_acc,
        creator_yard_id: Some(yard_id.to_string()),
        creator_label_zh: yard_name,
        hull_class: Some(hull_class),
        yard_scale: Some(hull_class.yard_scale()),
        frontier,
        tech_gen,
        quality_bonus_bp,
        specs_snapshot: Some(specs),
        created_day: now_day,
        shared_unlock_day: now_day + num(cfg, "shared_exclusivity_days") as u64,
        unlocked_diffused: false,
        royalty_bp: num(cfg, "statutory_tech_royalty_bp") as u32,
        times_licensed_builds: 0,
        cumulative_royalties_paid: Milli::ZERO,
    };

    let sbook = ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, &polity_id);
    sbook.source_to_entry_id.insert(source_id, entry_id.clone());
    sbook
        .source_to_entry_id
        .insert(diffused_bp_id, entry_id.clone());
    sbook.empire_shared_tech_level_bp = sbook
        .empire_shared_tech_level_bp
        .saturating_add(
            num(cfg, "reg_bp_tech_level_base_add_bp") as u32
                + quality_bonus_bp / num(cfg, "reg_bp_tech_level_bonus_div") as u32,
        )
        .min(num(cfg, "empire_tech_max_bp") as u32);
    sbook.insert_entry_indexed(entry_id.clone(), entry);

    Ok(entry_id)
}

/// Diffuse any `SharedTechEntry` whose `world.clock.day >= shared_unlock_day` into the domestic
/// ecosystem: regional specialist designs materialize as certified buildable `BlueprintV2`s in
/// the host polity's Imperial Corp catalog and boost shared scientific characterization!
pub fn diffuse_unlocked_shared_techs(world: &mut WorldV2) -> Vec<String> {
    let rules_data = world.data_arc();
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let polity_ids: Vec<PolityId> = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .keys()
        .cloned()
        .collect();

    for pid in polity_ids {
        let unlocked_to_diffuse: Vec<SharedTechEntry> = {
            let Some(sb) = world
                .contracts
                .regional_shipyards
                .tech_sharing_by_polity
                .get_mut(&pid)
            else {
                continue;
            };
            sb.ensure_pending_diffusion_index();
            if sb
                .pending_diffusion_queue
                .first()
                .is_none_or(|&(unlock_day, _)| unlock_day > now_day)
            {
                continue;
            }
            let mut due_keys: Vec<(u64, String)> = Vec::new();
            for &(unlock_day, ref eid) in &sb.pending_diffusion_queue {
                if unlock_day > now_day {
                    break;
                }
                due_keys.push((unlock_day, eid.clone()));
            }
            let mut due_entries: Vec<SharedTechEntry> = Vec::with_capacity(due_keys.len());
            for key in due_keys {
                sb.pending_diffusion_queue.remove(&key);
                if let Some(e) = sb.entries.get(&key.1) {
                    if !e.unlocked_diffused && e.is_unlocked_at(now_day) {
                        due_entries.push(e.clone());
                    }
                }
            }
            // Match `sb.entries.values()` canonical `entry_id` ascending order for 100% bit-exact parity.
            due_entries.sort_by(|a, b| a.entry_id.cmp(&b.entry_id));
            due_entries
        };

        if unlocked_to_diffuse.is_empty() {
            continue;
        }

        // Find any Corp hosted in `pid`.
        let host_corps: Vec<String> = world
            .corps
            .values()
            .filter(|c| c.host_polity_id == pid)
            .map(|c| c.id.clone())
            .collect();

        for entry in unlocked_to_diffuse {
            if entry.creator_yard_id.is_some() {
                if let (Some(hc), Some(mut specs), Some(bp_id)) = (
                    entry.hull_class,
                    entry.specs_snapshot.clone(),
                    entry.diffused_corp_blueprint_id.clone(),
                ) {
                    clamp_for_diffusion(world, hc, &mut specs);
                    // Collect blueprint IDs actively referenced by contracts/tenders/demos/pitches so pruning never touches them.
                    let mut protected_bps: BTreeSet<String> = BTreeSet::new();
                    for pc in world.contracts.procurements.values() {
                        if pc.status == crate::v2::types::ProcurementStatus::Active {
                            if let Some(ref bid) = pc.blueprint_id {
                                protected_bps.insert(bid.clone());
                            }
                        }
                    }
                    for td in world.contracts.tenders.values() {
                        if matches!(td.status, RfqStatus::Open | RfqStatus::CorpQuoted) {
                            if let Some(ref bid) = td.corp_quote_blueprint_id {
                                protected_bps.insert(bid.clone());
                            }
                        }
                    }
                    for bid in world.ledger.demos.keys() {
                        protected_bps.insert(bid.clone());
                    }
                    for pr in world.contracts.pitch_book.proposals.values() {
                        if pr.stage.is_active_open() {
                            protected_bps.insert(pr.blueprint_id.clone());
                        }
                    }
                    for cid in &host_corps {
                        if let Some(corp) = world.corps.get_mut(cid) {
                            if !corp.blueprints.contains_key(&bp_id) {
                                let slots =
                                    crate::v2::corp_industry::synthesize_slots_for_role_with_data(
                                        &rules_data,
                                        None,
                                        hc,
                                        "balanced",
                                    );
                                corp.blueprints.insert(
                                    bp_id.clone(),
                                    BlueprintV2 {
                                        id: bp_id.clone(),
                                        owner_corp: cid.clone(),
                                        name: format!("【帝国共享】{}", entry.title_zh),
                                        hull_class: hc,
                                        thruster_tier: 2,
                                        armor_tier: 2,
                                        weapon_tier: 2,
                                        automation_tier: 1,
                                        process_id: "proc_standard".into(),
                                        slots,
                                        parent_blueprint_id: None,
                                        block_number: entry.tech_gen,
                                        prototype_tested: true,
                                        maturity_bp: num(cfg, "shared_maturity_bp") as _,
                                        patent_id: Some(entry.entry_id.clone()),
                                        specs: specs.clone(),
                                        built_count: 0,
                                        created_day: now_day,
                                        block_layout: None,
                                        block_eval: None,
                                    },
                                );
                                // Keep at most the 2 newest unbuilt `bp_reg_shared_*` designs per HullClass
                                // in `corp.blueprints` so multi-century diffusion never bloats RFQ scans or clones!
                                let job_bps: BTreeSet<String> = corp
                                    .shipyard_jobs
                                    .iter()
                                    .map(|j| j.blueprint_id.clone())
                                    .collect();
                                let mut unbuilt_shared: Vec<(u64, u16, String)> = corp
                                    .blueprints
                                    .values()
                                    .filter(|b| {
                                        b.hull_class == hc
                                            && b.built_count == 0
                                            && b.id.starts_with("bp_reg_shared_")
                                            && !job_bps.contains(&b.id)
                                            && !protected_bps.contains(&b.id)
                                    })
                                    .map(|b| (b.created_day, b.block_number, b.id.clone()))
                                    .collect();
                                let keep = num(cfg, "diffuse_max_unbuilt_shared_bps") as usize;
                                if unbuilt_shared.len() > keep {
                                    unbuilt_shared.sort();
                                    let drop_n = unbuilt_shared.len() - keep;
                                    for (_, _, old_bid) in unbuilt_shared.into_iter().take(drop_n) {
                                        corp.blueprints.remove(&old_bid);
                                    }
                                }
                            }
                            // Boost Corp law fit precision slightly from regional empirical sharing!
                            for law in corp.science.physics_laws.values_mut() {
                                law.fit_precision_bp = (law.fit_precision_bp
                                    + num(cfg, "diffuse_law_fit_gain_bp") as u32)
                                    .min(10_000);
                            }
                        }
                    }
                }
            }

            if let Some(sb) = world
                .contracts
                .regional_shipyards
                .tech_sharing_by_polity
                .get_mut(&pid)
            {
                if let Some(e_mut) = sb.entries.get_mut(&entry.entry_id) {
                    e_mut.unlocked_diffused = true;
                }
            }

            if pid == world.player_polity_id {
                notes.push(format!(
                    "【2A技术共享】「{}」15个月首发独占期满，正式并入帝国共享技术与认证蓝图池（国内他厂采用须缴纳 4.0% 法定技术分成）",
                    entry.title_zh
                ));
            }
        }
        prune_superseded_shared_tech_entries(world, &pid);
    }
    notes
}

/// Prune superseded, already-unlocked & diffused regional-yard `SharedTechEntry` records
/// for `polity_id` so `sb.entries` remains bounded across multi-century runs.
///
/// Preserves:
/// - All entries still in their 450-day exclusivity window (`!e.is_unlocked_at(now_day)`) or not yet diffused;
/// - All non-regional-yard entries (`e.creator_yard_id.is_none()`, e.g., Imperial Corp designs);
/// - All entries referenced by active `RegionalBuildJob`s, open `RfqTender`s, active `ProcurementContract`s,
///   or `BlueprintV2::patent_id`;
/// - Top 2 best unlocked entries per `(creator_yard_id, hull_class)` sorted by
///   `(quality_bonus_bp DESC, tech_gen DESC, created_day DESC, entry_id ASC)`.
pub fn prune_superseded_shared_tech_entries(world: &mut WorldV2, polity_id: &str) {
    let now_day = world.clock.day;
    let Some(sb_ref) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(polity_id)
    else {
        return;
    };
    if sb_ref.entries.len() <= 2 {
        return;
    }

    let mut protected_ids: BTreeSet<String> = BTreeSet::new();
    for yard in world.contracts.regional_shipyards.yards.values() {
        if yard.polity_id != polity_id {
            continue;
        }
        for job in &yard.active_jobs {
            if let Some(ref eid) = job.shared_tech_entry_id {
                protected_ids.insert(eid.clone());
            }
        }
    }
    for (tid, eid) in &sb_ref.tender_shared_entry_by_id {
        if world
            .contracts
            .tenders
            .get(tid)
            .is_some_and(|t| matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted))
        {
            protected_ids.insert(eid.clone());
        }
    }
    for (cid, eid) in &sb_ref.contract_shared_entry_by_id {
        if world
            .contracts
            .procurements
            .get(cid)
            .is_some_and(|pc| pc.status == crate::v2::types::ProcurementStatus::Active)
        {
            protected_ids.insert(eid.clone());
        }
    }
    for corp in world.corps.values() {
        if corp.host_polity_id != polity_id {
            continue;
        }
        for bp in corp.blueprints.values() {
            if let Some(ref pid_ref) = bp.patent_id {
                protected_ids.insert(pid_ref.clone());
            }
        }
    }

    let mut groups: BTreeMap<(String, HullClass), Vec<(u32, u16, u64, String)>> = BTreeMap::new();
    for entry in sb_ref.entries.values() {
        if !entry.unlocked_diffused || !entry.is_unlocked_at(now_day) {
            continue;
        }
        let (Some(ref yid), Some(hc)) = (&entry.creator_yard_id, entry.hull_class) else {
            continue;
        };
        groups.entry((yid.clone(), hc)).or_default().push((
            entry.quality_bonus_bp,
            entry.tech_gen,
            entry.created_day,
            entry.entry_id.clone(),
        ));
    }

    let mut to_remove: BTreeSet<String> = BTreeSet::new();
    let keep = num(daily(world.luts()), "prune_keep_top_per_hull") as usize;
    for (_key, mut list) in groups {
        if list.len() <= keep {
            continue;
        }
        list.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.cmp(&b.3))
        });
        for (_, _, _, eid) in list.into_iter().skip(keep) {
            if !protected_ids.contains(&eid) {
                to_remove.insert(eid);
            }
        }
    }

    if to_remove.is_empty() {
        return;
    }

    if let Some(sb) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get_mut(polity_id)
    {
        for eid in &to_remove {
            sb.entries.remove(eid);
        }
        sb.source_to_entry_id.retain(|_, v| !to_remove.contains(v));
        sb.last_corp_sync_fp.clear();
        sb.tender_shared_entry_by_id
            .retain(|_, v| !to_remove.contains(v));
        sb.contract_shared_entry_by_id
            .retain(|_, v| !to_remove.contains(v));
    }
}

/// Look up whether `blueprint_or_entry_id` resolves to a `SharedTechEntry` in `polity_id`.
pub fn resolve_shared_tech_entry(
    world: &WorldV2,
    polity_id: &str,
    blueprint_or_entry_id: &str,
) -> Option<SharedTechEntry> {
    let sb = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(polity_id)?;
    if let Some(e) = sb.entries.get(blueprint_or_entry_id) {
        return Some(e.clone());
    }
    let eid = sb.source_to_entry_id.get(blueprint_or_entry_id)?;
    sb.entries.get(eid).cloned()
}

/// Enforce `450`-day exclusivity AND execute the `400 bp` (`4.0%`) bidirectional statutory
/// internal tech royalty (`payer_account -> entry.creator_account`) via `world.ledger`.
///
/// - If `payer_account == entry.creator_account`, no royalty is owed (`Ok(Milli::ZERO)`).
/// - If `payer_account != entry.creator_account` and `world.clock.day < entry.shared_unlock_day`,
///   rejects with an exclusivity `CoreError`!
/// - Deduplicates by `dedup_key` so each ship/lot pays once and only once.
pub fn settle_statutory_shared_tech_royalty(
    world: &mut WorldV2,
    polity_id: &str,
    payer_account: AccountId,
    blueprint_or_entry_id: &str,
    build_revenue: Milli,
    dedup_key: &str,
) -> Result<Milli, CoreError> {
    if build_revenue <= Milli::ZERO {
        return Ok(Milli::ZERO);
    }
    let Some(entry) = resolve_shared_tech_entry(world, polity_id, blueprint_or_entry_id) else {
        return Ok(Milli::ZERO);
    };
    if entry.creator_account == payer_account {
        return Ok(Milli::ZERO);
    }
    if !entry.is_unlocked_at(world.clock.day) {
        return Err(CoreError::InvalidAction(format!(
            "技术/蓝图「{}」尚处于 15 个月首发独占保护期内（第 {} 日解锁共享，当前第 {} 日）",
            entry.title_zh, entry.shared_unlock_day, world.clock.day
        )));
    }
    if let Some(already) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(polity_id)
        .and_then(|sb| sb.royalty_settled_by_key.get(dedup_key).copied())
    {
        return Ok(already);
    }

    let royalty = build_revenue.mul_bp_floor(entry.royalty_bp as i64);
    if royalty <= Milli::ZERO {
        return Ok(Milli::ZERO);
    }
    let have = world.ledger.balance(&payer_account);
    if have < royalty {
        return Err(CoreError::InvalidAction(format!(
            "账户余额不足以清偿 4.0% 法定技术分成（需 {}，可用 {}）",
            fmt_milli(royalty),
            fmt_milli(have)
        )));
    }

    world.ledger.transfer(
        payer_account.clone(),
        entry.creator_account.clone(),
        royalty,
        format!(
            "2A法定技术分成 (4.0%): 采用共享技术「{}」({dedup_key})",
            entry.title_zh
        ),
        None,
    )?;

    // Update telemetry on Imperial Corp / RegionalShipyard / SharingBook.
    if let AccountId::Corp(ref cid) = entry.creator_account {
        if let Some(corp) = world.corps.get_mut(cid) {
            corp.monthly_revenue_acc += royalty;
            corp.science.royalties_this_month += royalty;
        }
    }
    if let Some(ref creator_yid) = entry.creator_yard_id {
        if let Some(yard) = world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(creator_yid)
        {
            yard.royalties_earned += royalty;
        }
    }
    if let AccountId::NpcEco(ref tag) = payer_account {
        if let Some(payer_yid) = tag.strip_prefix("regional_yard:") {
            if let Some(pyard) = world.contracts.regional_shipyards.yards.get_mut(payer_yid) {
                pyard.royalties_paid += royalty;
            }
        }
    }

    if let Some(sb) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get_mut(polity_id)
    {
        sb.royalty_settled_by_key
            .insert(dedup_key.to_string(), royalty);
        if matches!(entry.creator_account, AccountId::Corp(_)) {
            sb.cumulative_royalties_to_imperial_corp += royalty;
        } else {
            sb.cumulative_royalties_to_regional_yards += royalty;
        }
        if let Some(e_mut) = sb.entries.get_mut(&entry.entry_id) {
            e_mut.times_licensed_builds += 1;
            e_mut.cumulative_royalties_paid += royalty;
        }
    }

    Ok(royalty)
}

/// Net lot working budget remaining on an RFQ contract lot after any `400 bp` statutory royalty.
pub fn lot_net_budget_after_royalty(
    world: &WorldV2,
    contract_id: &str,
    lot_id: &str,
    gross_unit_price: Milli,
) -> Milli {
    let Some(pc) = world.contracts.procurements.get(contract_id) else {
        return gross_unit_price;
    };
    let key = format!("lot:{lot_id}");
    let paid_royalty = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(&pc.buyer_polity)
        .and_then(|sb| sb.royalty_settled_by_key.get(&key).copied())
        .unwrap_or(Milli::ZERO);
    (gross_unit_price - paid_royalty).max(Milli::ZERO)
}

// ============================= 5. Competitive RFQ Bidding & Tier Stratification =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionalRfqBid {
    pub yard_id: String,
    pub yard_name_zh: String,
    pub planet_id: PlanetId,
    pub sponsor_kind: RegionalYardSponsorKind,
    pub yard_scale: YardScale,
    pub proficiency_bp: u32,
    pub unit_price: Milli,
    pub delivery_days_per_ship: u32,
    pub shared_tech_entry_id: Option<String>,
    pub specs: FrozenShipSpecs,
    pub raw_score_bp: i128,
    pub award_score_bp: i128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqCompetitiveBoard {
    pub contract_id: ContractId,
    pub buyer_polity: PolityId,
    pub hull_class: HullClass,
    pub required_scale: YardScale,
    pub imperial_yard_preference_bp: u32,
    pub imperial_proficiency_bp: u32,
    pub imperial_unit_price: Option<Milli>,
    pub imperial_delivery_days_per_ship: Option<u32>,
    pub imperial_raw_score_bp: i128,
    pub imperial_award_score_bp: i128,
    pub regional_bids: Vec<RegionalRfqBid>,
    pub recommended_winner_is_imperial_corp: bool,
    pub winning_regional_yard_id: Option<String>,
}

fn compute_specs_quality_bonus_bp(cfg: &Value, specs: &FrozenShipSpecs) -> u32 {
    let base_ref = i128::from(num(
        &cfg["quality_references"][specs.hull_class.key()],
        "quality_ref",
    ));
    let cap = (specs.armor_milli as i128)
        + (specs.firepower_milli as i128)
        + (specs.penetration_milli as i128) / i128::from(num(cfg, "quality_pen_div"))
        + (specs.max_hp_milli as i128) / i128::from(num(cfg, "quality_hp_div"))
        + (specs.delta_v_milli as i128) * i128::from(num(cfg, "quality_dv_mult"));
    ((cap * 10_000) / base_ref.max(1) - 10_000)
        .clamp(0, i128::from(num(cfg, "quality_max_bonus_bp"))) as u32
}

/// Pure-integer capability-to-price-and-schedule bid score (`raw_score_bp`).
pub fn score_ship_bid_raw(
    specs: &FrozenShipSpecs,
    rfq: &RfqSpec,
    unit_price: Milli,
    delivery_days_per_ship: u32,
    proficiency_bp: u32,
) -> i128 {
    let out = bid(
        &CompiledV2Data::official_base(),
        json!({
            "mode": "score_raw",
            "rfq": rfq_ctx(rfq),
            "specs": spec_ctx(specs),
            "unit_price_milli": unit_price.raw(),
            "delivery_days_per_ship": delivery_days_per_ship,
            "proficiency_bp": proficiency_bp,
        }),
    );
    i128::from(num(&out, "raw_score_bp"))
}
// Only integer engineering facts cross the sandbox. Milli's public wire
// format and material BOM are deliberately excluded from this interface.
fn spec_ctx(s: &FrozenShipSpecs) -> Value {
    json!({
        "hull_class": s.hull_class,
        "armor_milli": s.armor_milli,
        "penetration_milli": s.penetration_milli,
        "max_hp_milli": s.max_hp_milli,
        "pd_intercept_milli": s.pd_intercept_milli,
        "delta_v_milli": s.delta_v_milli,
        "accel_milli": s.accel_milli,
        "firepower_milli": s.firepower_milli,
        "kinetic_firepower_milli": s.kinetic_firepower_milli,
        "thermal_firepower_milli": s.thermal_firepower_milli,
        "missile_firepower_milli": s.missile_firepower_milli,
        "cargo_cap_milli": s.cargo_cap_milli,
        "crew_nominal": s.crew_nominal,
        "reliability_bp": s.reliability_bp,
        "labor_hours": s.labor_hours,
    })
}
fn rfq_ctx(r: &RfqSpec) -> Value {
    json!({
        "hull_class": r.hull_class,
        "price_cap_milli": r.price_cap_per_ship.raw(),
        "min_armor_milli": r.min_armor_milli,
        "min_firepower_milli": r.min_firepower_milli,
        "min_delta_v_milli": r.min_delta_v_milli,
        "max_crew_nominal": r.max_crew_nominal,
        "quantity": r.quantity,
        "deadline_day": r.deadline_day,
    })
}
fn t3(world: &WorldV2, hull: HullClass) -> FrozenShipSpecs {
    let t = if military::is_warship(hull) { 3 } else { 2 };
    military::compute_frozen_blueprint_specs_for_data(
        world.data(),
        hull,
        t,
        t,
        t,
        0,
        "proc_standard",
    )
}
fn apply_specs(specs: &mut FrozenShipSpecs, out: &Value) {
    specs.armor_milli = num(out, "armor_milli");
    specs.firepower_milli = num(out, "firepower_milli");
    specs.penetration_milli = num(out, "penetration_milli");
    specs.max_hp_milli = num(out, "max_hp_milli");
    specs.pd_intercept_milli = num(out, "pd_intercept_milli");
    specs.delta_v_milli = num(out, "delta_v_milli");
    specs.accel_milli = num(out, "accel_milli");
    specs.kinetic_firepower_milli = num(out, "kinetic_firepower_milli");
    specs.thermal_firepower_milli = num(out, "thermal_firepower_milli");
    specs.missile_firepower_milli = num(out, "missile_firepower_milli");

    if let Some(rel) = out["reliability_bp"].as_u64() {
        specs.reliability_bp = rel as u32;
    }
}
fn synthesize(
    world: &WorldV2,
    hull: HullClass,
    specs: &mut FrozenShipSpecs,
    mut ctx: Value,
) -> Value {
    ctx["hull_class"] = json!(hull);
    ctx["is_warship"] = json!(military::is_warship(hull));
    ctx["t3_ref"] = spec_ctx(&t3(world, hull));
    ctx["max_boost_bp"] = json!(world.rules_cfg.regional_yard_max_boost_bp);
    ctx["specs"] = spec_ctx(specs);
    let out = rule(
        &world.data_arc(),
        "clamp_and_synthesize_regional_specs",
        ctx,
    );
    apply_specs(specs, &out);
    out
}

/// Clamp regional shipyard `FrozenShipSpecs` strictly to the T3 standard reference ceiling
/// (`world.rules_cfg.regional_yard_max_boost_bp`, clamped to `10_500..=24_000`, default `18_500` = `1.85x`;
/// kinematics ceiling `max_kin_bp = 10_000 + ((max_boost_bp - 10_000) * 55) / 100`).
pub fn clamp_regional_specs_to_t3_ceiling(
    world: &WorldV2,
    hull_class: HullClass,
    specs: &mut FrozenShipSpecs,
) {
    clamp_for_diffusion(world, hull_class, specs);
}
fn clamp_for_diffusion(world: &WorldV2, hull_class: HullClass, specs: &mut FrozenShipSpecs) {
    let cfg = daily(world.luts());
    let mut t3_ref = t3(world, hull_class);
    if !military::is_warship(hull_class) {
        let fl_tbl = &cfg["civilian_t3_ref_floors"];
        let fl = fl_tbl
            .get(hull_class.key())
            .unwrap_or_else(|| &fl_tbl["fallback"]);
        t3_ref.armor_milli = t3_ref.armor_milli.max(num(fl, "armor_milli"));
        t3_ref.firepower_milli = t3_ref.firepower_milli.max(num(fl, "firepower_milli"));
        t3_ref.kinetic_firepower_milli = t3_ref.firepower_milli;
        t3_ref.penetration_milli = t3_ref.penetration_milli.max(num(fl, "penetration_milli"));
        t3_ref.max_hp_milli = t3_ref.max_hp_milli.max(num(fl, "max_hp_milli"));
        t3_ref.delta_v_milli = t3_ref.delta_v_milli.max(num(fl, "delta_v_milli"));
        t3_ref.accel_milli = t3_ref.accel_milli.max(num(fl, "accel_milli"));
    }
    // Emergent tech-generation scaling: regional shipyards advance with actual galactic public-pool
    // physics maturity rather than hitting an artificial fixed 1.85x ceiling.
    let avg_pub_gen: u32 = {
        let pe = &world.contracts.patent_ecosystem;
        let sum: u32 = pe.public_pool_gen.values().map(|&g| u32::from(g)).sum();
        let cnt = pe.public_pool_gen.len().max(1) as u32;
        (sum / cnt).clamp(1, 6)
    };
    let gen_headroom = i64::from(avg_pub_gen.saturating_sub(1)) * 1_600;
    let max_boost_bp = (world.rules_cfg.regional_yard_max_boost_bp + gen_headroom).clamp(
        num(cfg, "t3_min_boost_bp"),
        num(cfg, "t3_max_boost_bp").max(28_000),
    );
    let max_kin_bp = 10_000 + ((max_boost_bp - 10_000) * num(cfg, "t3_kinematics_pct")) / 100;

    let scale_cap_bp = |ref_val: i64, boost_bp: i64| -> i64 {
        (((ref_val.max(0) as i128) * (boost_bp as i128)) / 10_000).clamp(0, i64::MAX as i128) as i64
    };

    let max_armor = scale_cap_bp(t3_ref.armor_milli, max_boost_bp);
    let max_fp = scale_cap_bp(t3_ref.firepower_milli, max_boost_bp);
    let max_pen = scale_cap_bp(t3_ref.penetration_milli, max_boost_bp);
    let max_hp = scale_cap_bp(t3_ref.max_hp_milli, max_boost_bp);
    let ref_pd = if t3_ref.pd_intercept_milli > 0 {
        t3_ref.pd_intercept_milli
    } else {
        (t3_ref.firepower_milli / num(cfg, "t3_pd_div")).max(num(cfg, "t3_min_pd_milli"))
    };
    let max_pd = scale_cap_bp(ref_pd, max_boost_bp);
    let max_dv = scale_cap_bp(t3_ref.delta_v_milli, max_kin_bp);
    let max_accel = scale_cap_bp(t3_ref.accel_milli, max_kin_bp);

    specs.armor_milli = specs.armor_milli.min(max_armor);
    specs.penetration_milli = specs.penetration_milli.min(max_pen);
    specs.max_hp_milli = specs.max_hp_milli.min(max_hp);
    specs.pd_intercept_milli = specs.pd_intercept_milli.min(max_pd);
    specs.delta_v_milli = specs.delta_v_milli.min(max_dv);
    specs.accel_milli = specs.accel_milli.min(max_accel);

    specs.firepower_milli = specs.firepower_milli.min(max_fp);
    let kin0 = specs.kinetic_firepower_milli.max(0) as i128;
    let thm0 = specs.thermal_firepower_milli.max(0) as i128;
    let mis0 = specs.missile_firepower_milli.max(0) as i128;
    let axis_sum = kin0 + thm0 + mis0;
    let target_fp = specs.firepower_milli.max(0) as i128;
    if axis_sum > target_fp && axis_sum > 0 {
        let mut n_kin = (kin0 * target_fp) / axis_sum;
        let mut n_thm = (thm0 * target_fp) / axis_sum;
        let mut n_mis = (mis0 * target_fp) / axis_sum;
        let rem = (target_fp - (n_kin + n_thm + n_mis)).max(0);
        if rem > 0 {
            if kin0 >= thm0 && kin0 >= mis0 {
                n_kin += rem;
            } else if thm0 >= mis0 {
                n_thm += rem;
            } else {
                n_mis += rem;
            }
        }
        specs.kinetic_firepower_milli = (n_kin as i64).min(max_fp);
        specs.thermal_firepower_milli = (n_thm as i64).min(max_fp);
        specs.missile_firepower_milli = (n_mis as i64).min(max_fp);
    } else {
        specs.kinetic_firepower_milli = specs.kinetic_firepower_milli.min(max_fp);
        specs.thermal_firepower_milli = specs.thermal_firepower_milli.min(max_fp);
        specs.missile_firepower_milli = specs.missile_firepower_milli.min(max_fp);
    }
}

/// Compute non-compounding static baseline specs for `yard` building `hull_class`:
/// starts strictly from `military::compute_frozen_blueprint_specs` for warships or
/// `contracts::build_npc_anchor_quote` for civilian hulls, plus bounded yard specialization,
/// `local_tech_gen`, proficiency, and unlocked `SubsystemBreakthrough` bonus — NEVER reading
/// `CertifiedBlueprint` `specs_snapshot`.
pub fn synthesize_static_regional_baseline_specs(
    world: &WorldV2,
    yard: &RegionalShipyard,
    hull_class: HullClass,
    min_rfq: Option<&RfqSpec>,
) -> (FrozenShipSpecs, Option<String>, u32) {
    let now_day = world.clock.day;
    let req_scale = hull_class.yard_scale();

    let mut best_subsystem_bonus_bp: u32 = 0;
    let mut best_subsystem_entry_id: Option<&str> = None;

    if let Some(sb) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(&yard.polity_id)
    {
        for entry in sb.entries.values() {
            let is_own = entry.creator_yard_id.as_deref() == Some(yard.yard_id.as_str());
            if !is_own && !entry.is_unlocked_at(now_day) {
                continue;
            }
            if entry.kind == SharedTechKind::SubsystemBreakthrough
                && entry.quality_bonus_bp > best_subsystem_bonus_bp
            {
                best_subsystem_bonus_bp = entry.quality_bonus_bp;
                best_subsystem_entry_id = if is_own {
                    None
                } else {
                    Some(entry.entry_id.as_str())
                };
            }
        }
    }

    let base_specs = if military::is_warship(hull_class) {
        let standard = |engine, armor, weapon| {
            military::compute_frozen_blueprint_specs_for_data(
                world.data(),
                hull_class,
                engine,
                armor,
                weapon,
                0,
                "proc_standard",
            )
        };
        let (arm_t, wpn_t, thr_t) = if let Some(rfq) = min_rfq {
            let a = (1..=3)
                .find(|&t| standard(1, t, 1).armor_milli >= rfq.min_armor_milli)
                .unwrap_or(3);
            let w = (1..=3)
                .find(|&t| standard(1, 1, t).firepower_milli >= rfq.min_firepower_milli)
                .unwrap_or(3);
            let mut e = 1u8;
            for cand_e in 1..=3 {
                e = cand_e;
                if standard(cand_e, a, w).delta_v_milli >= rfq.min_delta_v_milli {
                    break;
                }
            }
            (a, w, e)
        } else {
            let tier = yard
                .local_tech_gen
                .clamp(1, num(config(world), "base_local_tier_cap") as u16)
                as u8;
            (tier, tier, 1)
        };
        let mut s = standard(thr_t, arm_t, wpn_t);
        let mut bom_val = Milli::ZERO;
        for (res, &qty) in &s.material_bom {
            bom_val += mul_milli(qty, local_or_domestic_price(world, &yard.polity_id, res));
        }
        s.estimated_cost = bom_val
            + Milli((s.labor_hours as i64) * num(config(world), "regional_labor_wage_milli"));
        s
    } else if let Some(rfq) = min_rfq {
        super::contracts::build_npc_anchor_quote(world, &yard.polity_id, rfq).specs
    } else {
        let dummy_rfq = RfqSpec {
            hull_class,
            quantity: 1,
            min_armor_milli: 0,
            min_firepower_milli: 0,
            min_delta_v_milli: num(config(world), "base_civ_dv_milli") as i64,
            max_crew_nominal: 0,
            deadline_day: now_day + num(config(world), "base_civ_deadline_days") as u64,
            price_cap_per_ship: Milli::from_int(num(config(world), "base_civ_cap_cr") as i64),
        };
        super::contracts::build_npc_anchor_quote(world, &yard.polity_id, &dummy_rfq).specs
    };

    let mut specs = base_specs;
    let out = synthesize(
        world,
        hull_class,
        &mut specs,
        json!({
            "mode": "static_baseline",
            "specialization": yard.specialization,
            "req_scale": req_scale,
            "local_tech_gen": yard.local_tech_gen,
            "proficiency_bp": yard.prof(daily(world.luts()),req_scale),
            "best_subsystem_bonus_bp": best_subsystem_bonus_bp,
        }),
    );
    (
        specs,
        best_subsystem_entry_id.map(str::to_string),
        num(&out, "tech_quality_bp") as u32,
    )
}

/// Select the best available tech/specs (`own innovation` OR `unlocked 2A shared tech`) for `yard`
/// building `hull_class`, returning `(specs, Option<shared_entry_id>, tech_quality_bp)`.
pub fn synthesize_regional_yard_specs_for_hull(
    world: &WorldV2,
    yard: &RegionalShipyard,
    hull_class: HullClass,
    min_rfq: Option<&RfqSpec>,
) -> (FrozenShipSpecs, Option<String>, u32) {
    let now_day = world.clock.day;
    let req_scale = hull_class.yard_scale();

    // 1. Check `ImperialTechSharingBook` for either `yard`'s own exclusive/shared designs OR
    //    other domestic creators' unlocked (`now_day >= shared_unlock_day`) designs (zero-clone scan)!
    let mut best_shared: Option<&SharedTechEntry> = None;

    if let Some(sb) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(&yard.polity_id)
    {
        for entry in sb.entries.values() {
            let is_own = entry.creator_yard_id.as_deref() == Some(yard.yard_id.as_str());
            if !is_own && !entry.is_unlocked_at(now_day) {
                continue;
            }
            if entry.kind == SharedTechKind::CertifiedBlueprint
                && entry.hull_class == Some(hull_class)
            {
                if let Some(ref sp) = entry.specs_snapshot {
                    let meets_rfq = min_rfq.is_none_or(|r| {
                        sp.armor_milli >= r.min_armor_milli
                            && sp.firepower_milli >= r.min_firepower_milli
                            && sp.delta_v_milli >= r.min_delta_v_milli
                            && (r.max_crew_nominal == 0 || sp.crew_nominal <= r.max_crew_nominal)
                    });
                    if meets_rfq
                        && best_shared.is_none_or(|prev| {
                            let prev_is_own =
                                prev.creator_yard_id.as_deref() == Some(yard.yard_id.as_str());
                            entry.quality_bonus_bp > prev.quality_bonus_bp
                                || (entry.quality_bonus_bp == prev.quality_bonus_bp
                                    && ((is_own && !prev_is_own)
                                        || (is_own == prev_is_own
                                            && entry.created_day >= prev.created_day)))
                        })
                    {
                        best_shared = Some(entry);
                    }
                }
            }
        }
    }

    if let Some(shared) = best_shared {
        let mut specs = shared.specs_snapshot.clone().unwrap();
        synthesize(
            world,
            hull_class,
            &mut specs,
            json!({"mode":"adapt_shared","proficiency_bp":yard.prof(daily(world.luts()),req_scale)}),
        );
        let is_own = shared.creator_yard_id.as_deref() == Some(yard.yard_id.as_str());
        let licensed_id = if is_own {
            None
        } else {
            Some(shared.entry_id.clone())
        };
        return (specs, licensed_id, shared.quality_bonus_bp);
    }

    // 2. Otherwise synthesize non-compounding static regional baseline + yard specialization + unlocked subsystem tech!
    synthesize_static_regional_baseline_specs(world, yard, hull_class, min_rfq)
}

/// Compute a concrete `RegionalRfqBid` from an open `RegionalShipyard` on `rfq`.
pub fn compute_regional_yard_bid(
    world: &WorldV2,
    yard: &RegionalShipyard,
    polity_id: &str,
    rfq: &RfqSpec,
    now_day: u64,
) -> Option<RegionalRfqBid> {
    if yard.is_shutdown_by_crown || yard.polity_id != polity_id {
        return None;
    }
    let req_scale = rfq.hull_class.yard_scale();
    if !yard_scale_allows(yard.max_yard_scale, req_scale) || yard.slipway_bays == 0 {
        return None;
    }

    let (mut specs, shared_entry_id, _tech_bonus_bp) =
        synthesize_regional_yard_specs_for_hull(world, yard, rfq.hull_class, Some(rfq));
    let cfg = daily(world.luts());
    let prof_bp = yard.prof(cfg, req_scale);
    let buildings = world
        .galaxy
        .planets
        .get(&yard.planet_id)
        .map(|p| &p.dev.buildings);
    let mut bom_cost = Milli::ZERO;
    for (res, &qty) in &specs.material_bom {
        bom_cost += mul_milli(qty, local_or_domestic_price(world, polity_id, res));
    }
    let backlog_labor: u32 = yard
        .active_jobs
        .iter()
        .map(|j| j.total_labor.saturating_sub(j.completed_labor))
        .sum();

    let out = bid(
        &world.data_arc(),
        json!({
            "mode": "yard_bid",
            "specs": spec_ctx(&specs),
            "rfq": rfq_ctx(rfq),
            "now_day": now_day,
            "has_foundry": buildings.is_some_and(|b|b.contains(&PlanetBuildingKind::AlloyFoundry)),
            "has_hitech": buildings.is_some_and(|b|b.contains(&PlanetBuildingKind::HiTechFab)),
            "raw_bom_cost_milli": bom_cost.raw(),
            "req_scale": req_scale,
            "specialization": yard.specialization,
            "proficiency_bp": prof_bp,
            "base_labor_hours": specs.labor_hours,
            "ship_build_time_scale_bp": labor_scale(world),
            "uses_shared_tech": shared_entry_id.is_some(),
            "daily_labor_per_bay": yard.capacity(cfg,req_scale),
            "slipway_bays": yard.slipway_bays,
            "backlog_labor": backlog_labor,
        }),
    );
    if !flag(&out, "valid") {
        return None;
    }
    specs.labor_hours = num(&out, "eff_labor_hours") as u32;
    specs.estimated_cost = Milli(num(&out, "estimated_cost_milli"));
    let unit_price = Milli(num(&out, "unit_price_milli"));
    let eff_per_ship_days = num(&out, "delivery_days_per_ship") as u32;
    let raw_score = i128::from(num(&out, "raw_score_bp"));
    Some(RegionalRfqBid {
        yard_id: yard.yard_id.clone(),
        yard_name_zh: yard.name_zh.clone(),
        planet_id: yard.planet_id.clone(),
        sponsor_kind: yard.sponsor_kind,
        yard_scale: yard.max_yard_scale,
        proficiency_bp: prof_bp,
        unit_price,
        delivery_days_per_ship: eff_per_ship_days,
        shared_tech_entry_id: shared_entry_id,
        specs,
        raw_score_bp: raw_score,
        award_score_bp: i128::from(num(&out, "award_score_bp")),
    })
}

/// Find the best competing domestic `RegionalShipyard` quote for an RFQ in `polity_id`.
pub fn best_domestic_regional_rfq_quote(
    world: &WorldV2,
    polity_id: &str,
    rfq: &RfqSpec,
    now_day: u64,
) -> Option<(NpcShipyardQuote, Option<String>)> {
    let mut best: Option<RegionalRfqBid> = None;
    for yard in world.contracts.regional_shipyards.yards.values() {
        if let Some(bid) = compute_regional_yard_bid(world, yard, polity_id, rfq, now_day) {
            if best.as_ref().is_none_or(|prev| {
                bid.award_score_bp > prev.award_score_bp
                    || (bid.award_score_bp == prev.award_score_bp && bid.yard_id < prev.yard_id)
            }) {
                best = Some(bid);
            }
        }
    }
    best.map(|b| {
        (
            NpcShipyardQuote {
                npc_id: format!("regional_yard:{}", b.yard_id),
                npc_name: format!("{} ({})", b.yard_name_zh, b.sponsor_kind.label_zh()),
                unit_price: b.unit_price,
                delivery_days_per_ship: b.delivery_days_per_ship,
                specs: b.specs,
            },
            b.shared_tech_entry_id,
        )
    })
}

pub fn is_regional_yard_eligible_for_rfq(
    world: &WorldV2,
    yard_id: &str,
    tender: &RfqTender,
) -> bool {
    let Some(yard) = world.contracts.regional_shipyards.yards.get(yard_id) else {
        return false;
    };
    !yard.is_shutdown_by_crown
        && yard.polity_id == tender.buyer_polity
        && yard.slipway_bays > 0
        && yard_scale_allows(yard.max_yard_scale, tender.spec.hull_class.yard_scale())
}

/// Re-evaluate open un-awarded RFQs in `polity_id` whenever regional shipyards open, upgrade, or
/// get shut down by the Crown so `tender.npc_anchor` always reflects live domestic competition.
pub fn refresh_open_rfq_regional_anchors(world: &mut WorldV2, polity_id: &str) {
    let single = [polity_id.to_string()];
    refresh_all_open_rfq_regional_anchors_parallel(world, &single);
}

/// Parallel batch re-evaluation of all open un-awarded RFQs across `polity_ids` using
/// `daily_pool::daily_par_map` over immutable `&WorldV2`, committing results back in strict
/// sorted `(polity_id, tender_id)` order for 100% bit-exact multi-core determinism.
///
/// Pre-indexes active domestic yards, T3 hull ceilings, per-polity `SharedTechEntry` tables, and
/// market prices once before parallel dispatch, then evaluates all eligible domestic yards for each
/// RFQ in a single batched Lua call (`mode = "best_domestic_rfq_batch"`).
pub fn refresh_all_open_rfq_regional_anchors_parallel(
    world: &mut WorldV2,
    polity_ids: &[PolityId],
) {
    #[inline]
    fn scale_idx(scale: YardScale) -> usize {
        match scale {
            YardScale::Small => 0,
            YardScale::Medium => 1,
            YardScale::Capital => 2,
        }
    }

    struct PreparedYard<'a> {
        yard: &'a RegionalShipyard,
        has_foundry: bool,
        has_hitech: bool,
        backlog_labor: u32,
        prof_by_scale: [u32; 3],
        cap_by_scale: [u32; 3],
        best_subsystem_bonus_bp: u32,
        best_subsystem_entry_id: Option<&'a str>,
    }

    struct PolitySharedIndex<'a> {
        unlocked_certified_by_hull: BTreeMap<HullClass, Vec<&'a SharedTechEntry>>,
        locked_own_certified_by_yard_hull: BTreeMap<(&'a str, HullClass), Vec<&'a SharedTechEntry>>,
    }

    struct PolityPriceLookup<'a> {
        domestic: Option<&'a BTreeMap<String, Milli>>,
        international: &'a BTreeMap<String, Milli>,
        default_prices: Option<&'a Value>,
        fallback_price: Option<Milli>,
    }

    impl<'a> PolityPriceLookup<'a> {
        #[inline]
        fn price(&self, res: &str) -> Milli {
            self.domestic
                .and_then(|m| m.get(res).copied())
                .or_else(|| self.international.get(res).copied())
                .unwrap_or_else(|| {
                    let prices = self
                        .default_prices
                        .expect("supply_daily/default_prices_milli");
                    Milli(
                        prices[res]
                            .as_i64()
                            .unwrap_or_else(|| self.fallback_price.expect("fallback price").raw()),
                    )
                })
        }

        #[inline]
        fn bom_cost(&self, material_bom: &BTreeMap<String, Milli>) -> Milli {
            let mut total = Milli::ZERO;
            for (res, &qty) in material_bom {
                total += mul_milli(qty, self.price(res));
            }
            total
        }
    }

    enum CandidateSpecs<'a> {
        Shared(&'a FrozenShipSpecs),
        StaticBaseline,
    }

    struct CandidateYard<'a> {
        yard: &'a RegionalShipyard,
        specs_src: CandidateSpecs<'a>,
        shared_entry_id: Option<&'a str>,
    }

    let now_day = world.clock.day;
    let polity_set: BTreeSet<&str> = polity_ids.iter().map(String::as_str).collect();
    let has_any_task = world.contracts.tenders.values().any(|t| {
        polity_set.contains(t.buyer_polity.as_str())
            && matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted)
    });
    if !has_any_task {
        return;
    }

    let results: Vec<Option<(
        PolityId,
        ContractId,
        Option<(NpcShipyardQuote, Option<String>)>,
        Option<NpcShipyardQuote>,
    )>> = {
        let world_ref: &WorldV2 = &*world;
        let mut tasks: Vec<&RfqTender> = world_ref
            .contracts
            .tenders
            .values()
            .filter(|t| {
                polity_set.contains(t.buyer_polity.as_str())
                    && matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted)
            })
            .collect();
        tasks.sort_by(|a, b| {
            a.buyer_polity
                .cmp(&b.buyer_polity)
                .then_with(|| a.id.cmp(&b.id))
        });

        #[inline]
        fn is_live_rfq(spec: &RfqSpec, now_day: u64) -> bool {
            spec.deadline_day > now_day && spec.price_cap_per_ship.raw() > 0
        }

        let active_polities: BTreeSet<&str> = tasks
            .iter()
            .filter(|t| is_live_rfq(&t.spec, now_day))
            .map(|t| t.buyer_polity.as_str())
            .collect();

        // Collect active domestic yards (preserving ascending `yard_id` BTreeMap order).
        let mut raw_yards_by_polity: BTreeMap<&str, Vec<&RegionalShipyard>> = BTreeMap::new();
        if !active_polities.is_empty() {
            for yard in world_ref.contracts.regional_shipyards.yards.values() {
                if !yard.is_shutdown_by_crown
                    && yard.slipway_bays > 0
                    && active_polities.contains(yard.polity_id.as_str())
                {
                    raw_yards_by_polity
                        .entry(yard.polity_id.as_str())
                        .or_default()
                        .push(yard);
                }
            }
        }

        let world_data = world_ref.data_arc();
        let max_boost_bp = world_ref.rules_cfg.regional_yard_max_boost_bp;
        let ship_build_time_scale_bp = labor_scale(world_ref);
        let regional_labor_wage_milli = num(config(world_ref), "regional_labor_wage_milli");

        let mut t3_ctx_by_hull: BTreeMap<HullClass, Value> = BTreeMap::new();
        let mut yards_by_polity: BTreeMap<&str, Vec<PreparedYard<'_>>> = BTreeMap::new();
        let mut shared_index_by_polity: BTreeMap<&str, PolitySharedIndex<'_>> = BTreeMap::new();
        let mut price_by_polity: BTreeMap<&str, PolityPriceLookup<'_>> = BTreeMap::new();

        if !raw_yards_by_polity.is_empty() {
            let cfg = daily(world_ref.luts());
            let default_prices = world_ref.luts().rule_at("/supply_daily/default_prices_milli");
            let fallback_price = default_prices.map(|p| Milli(num(p, "fallback")));

            let mut needed_hulls_by_polity: BTreeMap<&str, BTreeSet<HullClass>> = BTreeMap::new();
            for t in &tasks {
                if is_live_rfq(&t.spec, now_day)
                    && raw_yards_by_polity.contains_key(t.buyer_polity.as_str())
                {
                    needed_hulls_by_polity
                        .entry(t.buyer_polity.as_str())
                        .or_default()
                        .insert(t.spec.hull_class);
                    t3_ctx_by_hull
                        .entry(t.spec.hull_class)
                        .or_insert_with(|| spec_ctx(&t3(world_ref, t.spec.hull_class)));
                }
            }

            let cmp_cert_desc = |a: &&SharedTechEntry, b: &&SharedTechEntry| {
                b.quality_bonus_bp
                    .cmp(&a.quality_bonus_bp)
                    .then_with(|| b.created_day.cmp(&a.created_day))
                    .then_with(|| b.entry_id.cmp(&a.entry_id))
            };

            for (pid, raw_yards) in raw_yards_by_polity {
                price_by_polity.insert(
                    pid,
                    PolityPriceLookup {
                        domestic: world_ref.markets.domestic.get(pid).map(|b| &b.prices),
                        international: &world_ref.markets.international.prices,
                        default_prices,
                        fallback_price,
                    },
                );

                let mut best_unlocked_sub: Option<&SharedTechEntry> = None;
                let mut best_locked_own_sub: BTreeMap<&str, &SharedTechEntry> = BTreeMap::new();
                let mut unlocked_certified_by_hull: BTreeMap<HullClass, Vec<&SharedTechEntry>> =
                    BTreeMap::new();
                let mut locked_own_certified_by_yard_hull: BTreeMap<
                    (&str, HullClass),
                    Vec<&SharedTechEntry>,
                > = BTreeMap::new();

                if let Some(sb) = world_ref
                    .contracts
                    .regional_shipyards
                    .tech_sharing_by_polity
                    .get(pid)
                {
                    let needed_hulls = needed_hulls_by_polity.get(pid);
                    for entry in sb.entries.values() {
                        let unlocked = entry.is_unlocked_at(now_day);
                        match entry.kind {
                            SharedTechKind::CertifiedBlueprint => {
                                let Some(hull) = entry.hull_class else {
                                    continue;
                                };
                                if !needed_hulls.is_some_and(|s| s.contains(&hull)) {
                                    continue;
                                }
                                if entry.specs_snapshot.is_none() {
                                    continue;
                                }
                                if unlocked {
                                    unlocked_certified_by_hull
                                        .entry(hull)
                                        .or_default()
                                        .push(entry);
                                } else if let Some(cy) = entry.creator_yard_id.as_deref() {
                                    locked_own_certified_by_yard_hull
                                        .entry((cy, hull))
                                        .or_default()
                                        .push(entry);
                                }
                            }
                            SharedTechKind::SubsystemBreakthrough => {
                                if entry.quality_bonus_bp == 0 {
                                    continue;
                                }
                                if unlocked {
                                    if best_unlocked_sub.is_none_or(|prev| {
                                        entry.quality_bonus_bp > prev.quality_bonus_bp
                                    }) {
                                        best_unlocked_sub = Some(entry);
                                    }
                                } else if let Some(cy) = entry.creator_yard_id.as_deref() {
                                    match best_locked_own_sub.entry(cy) {
                                        std::collections::btree_map::Entry::Vacant(v) => {
                                            v.insert(entry);
                                        }
                                        std::collections::btree_map::Entry::Occupied(mut o) => {
                                            if entry.quality_bonus_bp > o.get().quality_bonus_bp {
                                                o.insert(entry);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                for list in unlocked_certified_by_hull.values_mut() {
                    list.sort_by(cmp_cert_desc);
                }
                for list in locked_own_certified_by_yard_hull.values_mut() {
                    list.sort_by(cmp_cert_desc);
                }
                shared_index_by_polity.insert(
                    pid,
                    PolitySharedIndex {
                        unlocked_certified_by_hull,
                        locked_own_certified_by_yard_hull,
                    },
                );

                let mut prepared = Vec::with_capacity(raw_yards.len());
                for yard in raw_yards {
                    let yid = yard.yard_id.as_str();
                    let best_sub = match (best_unlocked_sub, best_locked_own_sub.get(yid).copied())
                    {
                        (Some(u), Some(l)) => {
                            if l.quality_bonus_bp > u.quality_bonus_bp
                                || (l.quality_bonus_bp == u.quality_bonus_bp
                                    && l.entry_id < u.entry_id)
                            {
                                Some(l)
                            } else {
                                Some(u)
                            }
                        }
                        (Some(u), None) => Some(u),
                        (None, Some(l)) => Some(l),
                        (None, None) => None,
                    };
                    let (best_subsystem_bonus_bp, best_subsystem_entry_id) = match best_sub {
                        Some(e) => {
                            let is_own = e.creator_yard_id.as_deref() == Some(yid);
                            (
                                e.quality_bonus_bp,
                                if is_own {
                                    None
                                } else {
                                    Some(e.entry_id.as_str())
                                },
                            )
                        }
                        None => (0, None),
                    };
                    let buildings = world_ref
                        .galaxy
                        .planets
                        .get(&yard.planet_id)
                        .map(|p| &p.dev.buildings);
                    let has_foundry =
                        buildings.is_some_and(|b| b.contains(&PlanetBuildingKind::AlloyFoundry));
                    let has_hitech =
                        buildings.is_some_and(|b| b.contains(&PlanetBuildingKind::HiTechFab));
                    let backlog_labor: u32 = yard
                        .active_jobs
                        .iter()
                        .map(|j| j.total_labor.saturating_sub(j.completed_labor))
                        .sum();
                    prepared.push(PreparedYard {
                        yard,
                        has_foundry,
                        has_hitech,
                        backlog_labor,
                        prof_by_scale: [
                            yard.prof(cfg, YardScale::Small),
                            yard.prof(cfg, YardScale::Medium),
                            yard.prof(cfg, YardScale::Capital),
                        ],
                        cap_by_scale: [
                            yard.capacity(cfg, YardScale::Small),
                            yard.capacity(cfg, YardScale::Medium),
                            yard.capacity(cfg, YardScale::Capital),
                        ],
                        best_subsystem_bonus_bp,
                        best_subsystem_entry_id,
                    });
                }
                yards_by_polity.insert(pid, prepared);
            }
        }

        let eval_one = |tender: &&RfqTender| {
            let pid = tender.buyer_polity.as_str();
            let tid = tender.id.as_str();
            let spec = &tender.spec;

            // Already-expired (`spec.deadline_day <= now_day`) or zero-cap tenders can never yield a
            // valid regional bid (`eff_days >= 1, qty >= 1 => now_day + eff_days * qty > deadline_day`),
            // so skip Lua entirely while still running the exact stale-anchor fallback below.
            let best_reg: Option<(NpcShipyardQuote, Option<String>)> = if !is_live_rfq(spec, now_day) {
                None
            } else if let Some(polity_yards) = yards_by_polity.get(pid) {
                let hull = spec.hull_class;
                let req_scale = hull.yard_scale();
                let sidx = scale_idx(req_scale);
                let is_warship = military::is_warship(hull);
                let p_index = shared_index_by_polity.get(pid);
                let price_lookup = &price_by_polity[pid];

                let meets_rfq = |sp: &FrozenShipSpecs| -> bool {
                    sp.armor_milli >= spec.min_armor_milli
                        && sp.firepower_milli >= spec.min_firepower_milli
                        && sp.delta_v_milli >= spec.min_delta_v_milli
                        && (spec.max_crew_nominal == 0
                            || sp.crew_nominal <= spec.max_crew_nominal)
                };

                let mut eligible_yards: Vec<&PreparedYard<'_>> =
                    Vec::with_capacity(polity_yards.len());
                for py in polity_yards {
                    if yard_scale_allows(py.yard.max_yard_scale, req_scale) {
                        eligible_yards.push(py);
                    }
                }

                if eligible_yards.is_empty() {
                    None
                } else {
                    let mut top_unlocked_any: Option<&SharedTechEntry> = None;
                    let mut top_unlocked_own_at_qmax: Vec<(&str, &SharedTechEntry)> = Vec::new();
                    if let Some(unlocked_list) =
                        p_index.and_then(|idx| idx.unlocked_certified_by_hull.get(&hull))
                    {
                        let mut top_q: Option<u32> = None;
                        for &entry in unlocked_list {
                            if let Some(q) = top_q {
                                if entry.quality_bonus_bp < q {
                                    break;
                                }
                            }
                            if let Some(ref sp) = entry.specs_snapshot {
                                if meets_rfq(sp) {
                                    if top_q.is_none() {
                                        top_q = Some(entry.quality_bonus_bp);
                                        top_unlocked_any = Some(entry);
                                    }
                                    if let Some(cy) = entry.creator_yard_id.as_deref() {
                                        if !top_unlocked_own_at_qmax
                                            .iter()
                                            .any(|(k, _)| *k == cy)
                                        {
                                            top_unlocked_own_at_qmax.push((cy, entry));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Deduplicate `spec_ctx` JSON maps across yards via 1-indexed `specs_pool`!
                    let mut specs_pool: Vec<Value> = Vec::with_capacity(2);
                    let mut top_unlocked_cached: Option<(usize, Milli)> = None;
                    let mut static_base_cached: Option<(FrozenShipSpecs, usize, Milli)> = None;

                    let mut candidates: Vec<CandidateYard<'_>> =
                        Vec::with_capacity(eligible_yards.len());
                    let mut yard_payloads: Vec<Value> = Vec::with_capacity(eligible_yards.len());

                    for py in eligible_yards {
                        let yard = py.yard;
                        let yid = yard.yard_id.as_str();
                        let best_unlocked = top_unlocked_own_at_qmax
                            .iter()
                            .find(|(k, _)| *k == yid)
                            .map(|(_, e)| *e)
                            .or(top_unlocked_any);
                        let best_locked_own = p_index
                            .and_then(|idx| {
                                idx.locked_own_certified_by_yard_hull.get(&(yid, hull))
                            })
                            .and_then(|list| {
                                list.iter()
                                    .copied()
                                    .find(|e| e.specs_snapshot.as_ref().is_some_and(&meets_rfq))
                            });
                        let best_shared: Option<&SharedTechEntry> =
                            match (best_unlocked, best_locked_own) {
                                (Some(u), Some(l)) => {
                                    let u_key = (
                                        u.quality_bonus_bp,
                                        u.creator_yard_id.as_deref() == Some(yid),
                                        u.created_day,
                                        u.entry_id.as_str(),
                                    );
                                    let l_key = (
                                        l.quality_bonus_bp,
                                        true,
                                        l.created_day,
                                        l.entry_id.as_str(),
                                    );
                                    if l_key > u_key {
                                        Some(l)
                                    } else {
                                        Some(u)
                                    }
                                }
                                (Some(u), None) => Some(u),
                                (None, Some(l)) => Some(l),
                                (None, None) => None,
                            };

                        let (
                            synth_mode,
                            specs_idx,
                            bom_cost,
                            base_labor_hours,
                            best_subsystem_bonus_bp,
                            shared_entry_id,
                            specs_src,
                        ) = if let Some(shared) = best_shared {
                            let is_own = shared.creator_yard_id.as_deref() == Some(yid);
                            let licensed_id = if is_own {
                                None
                            } else {
                                Some(shared.entry_id.as_str())
                            };
                            let sp = shared.specs_snapshot.as_ref().unwrap();
                            let (sp_idx, bom_val) = if top_unlocked_any
                                .is_some_and(|u| std::ptr::eq(u, shared))
                            {
                                *top_unlocked_cached.get_or_insert_with(|| {
                                    specs_pool.push(spec_ctx(sp));
                                    (specs_pool.len(), price_lookup.bom_cost(&sp.material_bom))
                                })
                            } else {
                                specs_pool.push(spec_ctx(sp));
                                (specs_pool.len(), price_lookup.bom_cost(&sp.material_bom))
                            };
                            (
                                "adapt_shared",
                                sp_idx,
                                bom_val,
                                sp.labor_hours,
                                0u32,
                                licensed_id,
                                CandidateSpecs::Shared(sp),
                            )
                        } else {
                            let (base_specs, base_idx, bom_val) =
                                static_base_cached.get_or_insert_with(|| {
                                    let (bs, b_cost) = if is_warship {
                                        let standard = |engine, armor, weapon| {
                                            military::compute_frozen_blueprint_specs_for_data(
                                                world_ref.data(),
                                                hull,
                                                engine,
                                                armor,
                                                weapon,
                                                0,
                                                "proc_standard",
                                            )
                                        };
                                        let a = (1..=3)
                                            .find(|&t| {
                                                standard(1, t, 1).armor_milli
                                                    >= spec.min_armor_milli
                                            })
                                            .unwrap_or(3);
                                        let w = (1..=3)
                                            .find(|&t| {
                                                standard(1, 1, t).firepower_milli
                                                    >= spec.min_firepower_milli
                                            })
                                            .unwrap_or(3);
                                        let mut e = 1u8;
                                        for cand_e in 1..=3 {
                                            e = cand_e;
                                            if standard(cand_e, a, w).delta_v_milli
                                                >= spec.min_delta_v_milli
                                            {
                                                break;
                                            }
                                        }
                                        let mut s = standard(e, a, w);
                                        let bv = price_lookup.bom_cost(&s.material_bom);
                                        s.estimated_cost = bv
                                            + Milli(
                                                (s.labor_hours as i64) * regional_labor_wage_milli,
                                            );
                                        (s, bv)
                                    } else {
                                        let s = super::contracts::build_npc_anchor_quote(
                                            world_ref, pid, spec,
                                        )
                                        .specs;
                                        let bv = price_lookup.bom_cost(&s.material_bom);
                                        (s, bv)
                                    };
                                    specs_pool.push(spec_ctx(&bs));
                                    (bs, specs_pool.len(), b_cost)
                                });
                            (
                                "static_baseline",
                                *base_idx,
                                *bom_val,
                                base_specs.labor_hours,
                                py.best_subsystem_bonus_bp,
                                py.best_subsystem_entry_id,
                                CandidateSpecs::StaticBaseline,
                            )
                        };

                        candidates.push(CandidateYard {
                            yard,
                            specs_src,
                            shared_entry_id,
                        });
                        yard_payloads.push(json!({
                            "yard_id": yard.yard_id,
                            "synth_mode": synth_mode,
                            "specs_idx": specs_idx,
                            "specialization": yard.specialization,
                            "local_tech_gen": yard.local_tech_gen,
                            "proficiency_bp": py.prof_by_scale[sidx],
                            "best_subsystem_bonus_bp": best_subsystem_bonus_bp,
                            "has_foundry": py.has_foundry,
                            "has_hitech": py.has_hitech,
                            "raw_bom_cost_milli": bom_cost.raw(),
                            "base_labor_hours": base_labor_hours,
                            "uses_shared_tech": shared_entry_id.is_some(),
                            "daily_labor_per_bay": py.cap_by_scale[sidx],
                            "slipway_bays": yard.slipway_bays,
                            "backlog_labor": py.backlog_labor,
                        }));
                    }

                    let mut payload = json!({
                        "mode": "best_domestic_rfq_batch",
                        "rfq": rfq_ctx(spec),
                        "hull_class": hull,
                        "req_scale": req_scale,
                        "is_warship": is_warship,
                        "max_boost_bp": max_boost_bp,
                        "now_day": now_day,
                        "ship_build_time_scale_bp": ship_build_time_scale_bp,
                    });
                    payload["t3_ref"] = t3_ctx_by_hull[&hull].clone();
                    payload["specs_pool"] = Value::Array(specs_pool);
                    payload["yards"] = Value::Array(yard_payloads);

                    let out = bid(&world_data, payload);
                    if flag(&out, "found") {
                        let winner_idx = (num(&out, "winner_idx") as usize)
                            .checked_sub(1)
                            .expect("1-indexed winner_idx from best_domestic_rfq_batch");
                        let cand = &candidates[winner_idx];
                        let mut specs = match cand.specs_src {
                            CandidateSpecs::Shared(sp) => sp.clone(),
                            CandidateSpecs::StaticBaseline => static_base_cached
                                .take()
                                .expect("static_base_cached populated for StaticBaseline winner")
                                .0,
                        };
                        apply_specs(&mut specs, &out["synth"]);
                        specs.labor_hours = num(&out, "eff_labor_hours") as u32;
                        specs.estimated_cost = Milli(num(&out, "estimated_cost_milli"));
                        let unit_price = Milli(num(&out, "unit_price_milli"));
                        let delivery_days_per_ship = num(&out, "delivery_days_per_ship") as u32;
                        Some((
                            NpcShipyardQuote {
                                npc_id: format!("regional_yard:{}", cand.yard.yard_id),
                                npc_name: format!(
                                    "{} ({})",
                                    cand.yard.name_zh,
                                    cand.yard.sponsor_kind.label_zh()
                                ),
                                unit_price,
                                delivery_days_per_ship,
                                specs,
                            },
                            cand.shared_entry_id.map(str::to_string),
                        ))
                    } else {
                        None
                    }
                }
            } else {
                None
            };

            let fallback_opt = if best_reg.is_none()
                && tender.npc_anchor.npc_id.starts_with("regional_yard:")
            {
                let mut fb = super::contracts::build_npc_anchor_quote(world_ref, pid, spec);
                if pid == world_ref.player_polity_id.as_str() {
                    fb.npc_name = "国内独家 · 地方船厂已查封/无适格船台".into();
                }
                Some(fb)
            } else {
                None
            };
            if best_reg.is_none() && fallback_opt.is_none() {
                None
            } else {
                Some((pid.to_string(), tid.to_string(), best_reg, fallback_opt))
            }
        };

        if tasks.len() >= 2 {
            crate::v2::daily_pool::daily_par_map(&tasks, eval_one)
        } else {
            tasks.iter().map(eval_one).collect()
        }
    };

    for (pid, tid, best_reg, fallback_opt) in results.into_iter().flatten() {
        if let Some((quote, shared_eid)) = best_reg {
            let mut replaced = false;
            if let Some(t) = world.contracts.tenders.get_mut(&tid) {
                let replace = !t.npc_anchor.npc_id.starts_with("partner_yard:")
                    || quote.unit_price <= t.npc_anchor.unit_price;
                if replace {
                    t.npc_anchor = quote;
                    replaced = true;
                }
            }
            if replaced {
                let sbook =
                    ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, &pid);
                if let Some(eid) = shared_eid {
                    sbook.tender_shared_entry_by_id.insert(tid, eid);
                } else {
                    sbook.tender_shared_entry_by_id.remove(&tid);
                }
            }
        } else if let Some(fallback) = fallback_opt {
            if let Some(t) = world.contracts.tenders.get_mut(&tid) {
                t.npc_anchor = fallback;
            }
            if let Some(sb) = world
                .contracts
                .regional_shipyards
                .tech_sharing_by_polity
                .get_mut(&pid)
            {
                sb.tender_shared_entry_by_id.remove(&tid);
            }
        }
    }
}

/// Evaluate all competing bids on `contract_id`: Imperial Corp (`+ imperial_yard_preference_bp`)
/// vs all active domestic `RegionalShipyard`s.
pub fn evaluate_rfq_competitive_bids(
    world: &WorldV2,
    contract_id: &str,
) -> Result<RfqCompetitiveBoard, CoreError> {
    let tender = world
        .contracts
        .tenders
        .get(contract_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到招标书: {contract_id}")))?;
    let polity_id = &tender.buyer_polity;
    let req_scale = tender.spec.hull_class.yard_scale();
    let pref_bp = polity_imperial_yard_preference_bp(world, polity_id);
    let imp_prof_bp = imperial_corp_proficiency_bp(world, polity_id, req_scale);
    let now_day = world.clock.day;

    let mut imp_price_opt: Option<Milli> = None;
    let mut imp_days_opt: Option<u32> = None;
    let mut imp_raw: i128 = 0;

    if let Some(corp) = world
        .corps
        .values()
        .find(|c| c.host_polity_id == *polity_id)
    {
        let berths = corp
            .assembly_yards
            .get(&req_scale)
            .map(|y| y.berths)
            .unwrap_or(0);
        if berths > 0 {
            let quoted_pair = tender.corp_quote_unit_price.zip(
                tender
                    .corp_quote_blueprint_id
                    .as_ref()
                    .and_then(|id| corp.blueprints.get(id)),
            );
            if let Some((q_price, bp)) = quoted_pair {
                let daily_per_berth = scale_daily_labor_for_corp(world, corp, req_scale);
                let backlog_labor: u32 = corp
                    .shipyard_jobs
                    .iter()
                    .filter(|j| j.yard_scale.unwrap_or(req_scale) == req_scale)
                    .map(|j| j.total_labor.saturating_sub(j.completed_labor))
                    .sum();
                let out = bid(
                    &world.data_arc(),
                    json!({
                        "mode": "imperial_bid",
                        "rfq": rfq_ctx(&tender.spec),
                        "specs": spec_ctx(&bp.specs),
                        "now_day": now_day,
                        "backlog_labor": backlog_labor,
                        "daily_labor_per_bay": daily_per_berth,
                        "slipway_bays": berths,
                        "ship_build_time_scale_bp": labor_scale(world),
                        "unit_price_milli": q_price.raw(),
                        "proficiency_bp": imp_prof_bp,
                    }),
                );
                imp_price_opt = Some(q_price);
                imp_days_opt = Some(num(&out, "delivery_days_per_ship").max(1) as u32);
                if flag(&out, "valid") {
                    imp_raw = i128::from(num(&out, "raw_score_bp"));
                } else if q_price <= tender.spec.price_cap_per_ship {
                    // Corp submitted an in-cap bid that Lord can award (`可授标`), even if current
                    // slipway backlog makes projected ETA tight; keep it visible with penalized score.
                    imp_raw = i128::from(num(&out, "raw_score_bp").max(2_500));
                }
            }
        }
    }

    let mut regional_bids = Vec::new();
    for yard in world.contracts.regional_shipyards.yards.values() {
        if let Some(bid) = compute_regional_yard_bid(world, yard, polity_id, &tender.spec, now_day)
        {
            regional_bids.push(bid);
        }
    }
    regional_bids.sort_by(|a, b| {
        b.award_score_bp
            .cmp(&a.award_score_bp)
            .then_with(|| a.yard_id.cmp(&b.yard_id))
    });

    let top_reg = regional_bids.first();
    let out = bid(
        &world.data_arc(),
        json!({
            "mode": "imperial_vs_regional",
            "imperial_raw_score_bp": imp_raw,
            "imperial_yard_preference_bp": pref_bp,
            "top_regional_award_score_bp": top_reg.map(|b|b.award_score_bp),
            "has_top_regional": top_reg.is_some(),
        }),
    );
    let imp_award = i128::from(num(&out, "imperial_award_score_bp"));
    let rec_imperial = flag(&out, "recommended_winner_is_imperial_corp");
    let winning_reg_id = if !rec_imperial {
        top_reg.map(|r| r.yard_id.clone())
    } else {
        None
    };

    Ok(RfqCompetitiveBoard {
        contract_id: contract_id.to_string(),
        buyer_polity: polity_id.clone(),
        hull_class: tender.spec.hull_class,
        required_scale: req_scale,
        imperial_yard_preference_bp: pref_bp,
        imperial_proficiency_bp: imp_prof_bp,
        imperial_unit_price: imp_price_opt,
        imperial_delivery_days_per_ship: imp_days_opt,
        imperial_raw_score_bp: imp_raw,
        imperial_award_score_bp: imp_award,
        regional_bids,
        recommended_winner_is_imperial_corp: rec_imperial,
        winning_regional_yard_id: winning_reg_id,
    })
}

fn scale_daily_labor_for_corp(
    world: &WorldV2,
    corp: &crate::v2::types::CorpState,
    scale: YardScale,
) -> u32 {
    corp.assembly_yards
        .get(&scale)
        .map(|y| {
            y.daily_labor_per_berth.max(
                world
                    .data()
                    .section("/shipbuilding/workshops_and_yards/min_yard_base_daily_labor")
                    .and_then(Value::as_u64)
                    .unwrap() as u32,
            )
        })
        .unwrap_or_else(|| scale.base_daily_labor_per_berth_with_data(world.data()))
}

/// Evaluate open bids on `contract_id` (respecting `polity_imperial_yard_preference_bp` and
/// `proficiency_bp_by_scale`) and execute `contracts::award_rfq` to the winning bidder!
pub fn award_rfq_by_competitive_score(
    world: &mut WorldV2,
    polity_id: &str,
    contract_id: &str,
) -> Result<(bool, String), CoreError> {
    refresh_open_rfq_regional_anchors(world, polity_id);
    let board = evaluate_rfq_competitive_bids(world, contract_id)?;
    if !board.recommended_winner_is_imperial_corp && board.winning_regional_yard_id.is_none() {
        return Err(CoreError::InvalidAction(
            "当前无满足技术规格、限价与工期的合格投标船厂".into(),
        ));
    }
    let to_corp = board.recommended_winner_is_imperial_corp;
    let msg = super::contracts::award_rfq(world, polity_id, contract_id, to_corp)?;
    Ok((to_corp, msg))
}

/// Hook invoked right after `contracts::award_rfq` commits payment to record award telemetry
/// and settle `2A` `400 bp` statutory internal tech royalties on upfront-paid lots!
pub fn on_rfq_awarded_hook(
    world: &mut WorldV2,
    polity_id: &str,
    contract_id: &str,
    to_corp: bool,
) -> Result<(), CoreError> {
    let Some(pc) = world.contracts.procurements.get(contract_id).cloned() else {
        return Ok(());
    };
    let data = world.data_arc();
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let req_scale = pc.hull_class.yard_scale();

    if to_corp {
        {
            let health = world
                .contracts
                .regional_shipyards
                .imperial_health_by_polity
                .entry(polity_id.to_string())
                .or_insert_with(|| ImperialShipyardHealth::new(cfg));
            health.contracts_won_by_imperial += 1;
            health.refresh(&data, cfg);
        }
        // If Imperial Corp won using a Regional Shipyard's shared blueprint, pay 4.0% statutory royalty!
        if let Some(ref bp_id) = pc.blueprint_id {
            let payer = AccountId::Corp(pc.seller_id.clone());
            for lot in &pc.lots {
                let dedup = format!("lot:{}", lot.lot_id);
                let _ = settle_statutory_shared_tech_royalty(
                    world,
                    polity_id,
                    payer.clone(),
                    bp_id,
                    lot.unit_price,
                    &dedup,
                )?;
            }
        }
    } else if let Some(yard_id) = pc.seller_id.strip_prefix("regional_yard:") {
        let had_domestic_corp_competitor =
            world.corps.values().any(|c| c.host_polity_id == polity_id);
        {
            let health = world
                .contracts
                .regional_shipyards
                .imperial_health_by_polity
                .entry(polity_id.to_string())
                .or_insert_with(|| ImperialShipyardHealth::new(cfg));
            health.contracts_won_by_regional += 1;
            if had_domestic_corp_competitor
                && matches!(req_scale, YardScale::Medium | YardScale::Capital)
            {
                health.main_fleet_contracts_lost_to_regional += 1;
            }
            health.refresh(&data, cfg);
        }

        let shared_eid = world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .get(polity_id)
            .and_then(|sb| sb.tender_shared_entry_by_id.get(contract_id).cloned());
        if let Some(eid) = shared_eid {
            if let Some(sb) = world
                .contracts
                .regional_shipyards
                .tech_sharing_by_polity
                .get_mut(polity_id)
            {
                sb.contract_shared_entry_by_id
                    .insert(contract_id.to_string(), eid.clone());
            }
            let payer = RegionalShipyard::ledger_account_id(yard_id);
            for lot in &pc.lots {
                let dedup = format!("lot:{}", lot.lot_id);
                let _ = settle_statutory_shared_tech_royalty(
                    world,
                    polity_id,
                    payer.clone(),
                    &eid,
                    lot.unit_price,
                    &dedup,
                )?;
            }
        }
    }
    Ok(())
}

/// Settle lot delivery financials, proficiency learning-by-doing, profit tax, retained yard equity,
/// and sponsor dividend for a `ProcurementContract` awarded to `"regional_yard:{yard_id}"`.
pub fn settle_regional_yard_contract_lot_delivery(
    world: &mut WorldV2,
    contract: &ProcurementContract,
    lot_id: &str,
    specs: &FrozenShipSpecs,
    gross_proceeds: Milli,
    prepaid_materials: Option<Milli>,
) -> Result<(), CoreError> {
    let Some(yard_id) = contract.seller_id.strip_prefix("regional_yard:") else {
        return Ok(());
    };
    let polity_id = contract.buyer_polity.clone();
    let yard_acc = RegionalShipyard::ledger_account_id(yard_id);

    // Ensure 4.0% statutory royalty was settled if contract used a shared tech entry.
    let shared_eid = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(&polity_id)
        .and_then(|sb| sb.contract_shared_entry_by_id.get(&contract.id).cloned());
    if let Some(ref eid) = shared_eid {
        let _ = settle_statutory_shared_tech_royalty(
            world,
            &polity_id,
            yard_acc.clone(),
            eid,
            gross_proceeds,
            &format!("lot:{lot_id}"),
        )?;
    }

    let net_proceeds = lot_net_budget_after_royalty(world, &contract.id, lot_id, gross_proceeds);
    let mat_already_paid = prepaid_materials.unwrap_or(Milli::ZERO).min(net_proceeds);
    let rem_budget = (net_proceeds - mat_already_paid).min(world.ledger.balance(&yard_acc));

    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let households = AccountId::Households(polity_id.clone());
    let wages_target = Milli((specs.labor_hours as i64) * num(cfg, "regional_labor_wage_milli"));

    let total_cost_from_rem = if prepaid_materials.is_some() {
        let wages = wages_target.min(rem_budget);
        if wages > Milli::ZERO {
            world.ledger.transfer(
                yard_acc.clone(),
                households.clone(),
                wages,
                format!("地方船厂 {yard_id} 军购总装人工"),
                None,
            )?;
        }
        wages
    } else {
        let est_cost = specs.estimated_cost.min(rem_budget);
        let wages = wages_target.min(est_cost);
        let mat_cost = (est_cost - wages).max(Milli::ZERO);
        if mat_cost > Milli::ZERO {
            world.ledger.transfer(
                yard_acc.clone(),
                AccountId::DomesticCorpPool(polity_id.clone()),
                mat_cost,
                format!("地方船厂 {yard_id} 军购本地材料配套"),
                None,
            )?;
        }
        if wages > Milli::ZERO {
            world.ledger.transfer(
                yard_acc.clone(),
                households.clone(),
                wages,
                format!("地方船厂 {yard_id} 军购装配人工"),
                None,
            )?;
        }
        est_cost
    };

    let gross_profit = (rem_budget - total_cost_from_rem).max(Milli::ZERO);
    let tax = gross_profit.mul_bp_floor(num(cfg, "lot_profit_tax_bp"));
    if tax > Milli::ZERO {
        world.ledger.transfer(
            yard_acc.clone(),
            AccountId::NpcEco(format!("yard_profit_tax:{polity_id}")),
            tax,
            format!("地方船厂 {yard_id} 交付批次企业所得税"),
            None,
        )?;
    }
    let post_tax = (gross_profit - tax).max(Milli::ZERO);
    // Retain 55% inside the RegionalShipyard company for future YardScale expansion & R&D,
    // and pay 45% dividend to its Governor (`LocalAdmin`) or Noble (`NobleHouse`) sponsor!
    let sponsor_div = post_tax.mul_bp_floor(num(cfg, "lot_sponsor_dividend_bp"));
    if sponsor_div > Milli::ZERO {
        if let Some(sponsor_acc) = resolve_yard_sponsor_account(world, yard_id) {
            if sponsor_acc != yard_acc {
                world.ledger.transfer(
                    yard_acc,
                    sponsor_acc,
                    sponsor_div,
                    format!("地方船厂 {yard_id} 税后股东分红"),
                    None,
                )?;
            }
        }
    }

    // Learning-by-doing proficiency gain on the delivered hull's YardScale!
    let scale = specs.hull_class.yard_scale();
    if let Some(yard) = world.contracts.regional_shipyards.yards.get_mut(yard_id) {
        yard.completed_deliveries += 1;
        *yard
            .deliveries_this_month_by_scale
            .entry(scale)
            .or_insert(0) += 1;
        yard.idle_months_by_scale.insert(scale, 0);
        let cur = yard.prof(cfg, scale);
        let gain = gain(cfg, scale, "regional_contract");
        yard.proficiency_bp_by_scale.insert(
            scale,
            (cur + gain).min(num(cfg, "max_proficiency_bp") as u32),
        );
    }
    Ok(())
}

fn resolve_yard_sponsor_account(world: &WorldV2, yard_id: &str) -> Option<AccountId> {
    let yard = world.contracts.regional_shipyards.yards.get(yard_id)?;
    match yard.sponsor_kind {
        RegionalYardSponsorKind::NobleHouse => yard
            .sponsor_house_id
            .as_ref()
            .filter(|hid| world.governance.houses.contains_key(*hid))
            .map(|hid| AccountId::NobleHouse(hid.clone()))
            .or_else(|| Some(AccountId::Polity(yard.polity_id.clone()))),
        RegionalYardSponsorKind::Governor => {
            let is_gov = world
                .governance
                .planets
                .get(&yard.planet_id)
                .is_some_and(|r| matches!(r.governance, PlanetGovernance::AppointedGov { .. }));
            if is_gov {
                Some(AccountId::LocalAdmin(yard.planet_id.clone()))
            } else {
                Some(AccountId::Polity(yard.polity_id.clone()))
            }
        }
    }
}

// ============================= 6. Autonomous Governor & Noble Mobilization, Yards & R&D =============================

fn planet_total_districts(world: &WorldV2, planet_id: &str) -> u32 {
    world
        .galaxy
        .planets
        .get(planet_id)
        .map(|p| p.dev.districts.values().map(|&c| c as u32).sum())
        .unwrap_or(0)
}

fn build_yard_founding_ctx(world: &WorldV2, planet_id: &str) -> Option<Value> {
    if world
        .contracts
        .regional_shipyards
        .yard_by_planet
        .contains_key(planet_id)
    {
        return None;
    }
    let pl = world.galaxy.planets.get(planet_id)?;
    if pl.stage != ColonizationStage::Operational || pl.owner_polity.is_none() {
        return None;
    }
    let is_occupied = world
        .galaxy
        .systems
        .get(&pl.system_id)
        .and_then(|s| s.occupied_by.as_ref())
        .is_some();
    if is_occupied {
        return None;
    }
    let (sponsor_acc, is_noble) = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { .. }) => {
            (AccountId::LocalAdmin(planet_id.to_string()), false)
        }
        Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
            if crate::v2::voyagers::has_committed_voyage_charter(world, house_id) {
                return None;
            }
            (AccountId::NobleHouse(house_id.clone()), true)
        }
        _ => return None,
    };
    let hash = fnv1a64(planet_id.as_bytes());
    Some(json!({
        "mode": "founding",
        "total_districts": planet_total_districts(world, planet_id),
        "has_foundry": pl.dev.buildings.contains(&PlanetBuildingKind::AlloyFoundry),
        "has_hitech": pl.dev.buildings.contains(&PlanetBuildingKind::HiTechFab),
        "is_noble": is_noble,
        "sponsor_balance_milli": world.ledger.balance(&sponsor_acc).raw(),
        "hash_mod2": hash % 2,
        "hash_mod4": hash % 4,
    }))
}

/// Establish a new `RegionalShipyard` on an eligible Governor or Noble planet via closed-loop SFC CapEx.
pub fn try_found_regional_shipyard(
    world: &mut WorldV2,
    planet_id: &str,
) -> Result<Option<String>, CoreError> {
    try_found_regional_shipyard_inner(world, planet_id, None, false)
}

fn try_found_regional_shipyard_inner(
    world: &mut WorldV2,
    planet_id: &str,
    pre: Option<&(Value, Value)>,
    defer_rfq_refresh: bool,
) -> Result<Option<String>, CoreError> {
    if world
        .contracts
        .regional_shipyards
        .yard_by_planet
        .contains_key(planet_id)
    {
        return Ok(None);
    }
    let Some(pl) = world.galaxy.planets.get(planet_id).cloned() else {
        return Ok(None);
    };
    if pl.stage != ColonizationStage::Operational {
        return Ok(None);
    }
    let Some(polity_id) = pl.owner_polity.clone() else {
        return Ok(None);
    };
    // Never found a regional rival on the sovereign capital planet itself unless delegated.
    let is_occupied = world
        .galaxy
        .systems
        .get(&pl.system_id)
        .and_then(|s| s.occupied_by.as_ref())
        .is_some();
    if is_occupied {
        return Ok(None);
    }

    let gov = world
        .governance
        .planets
        .get(planet_id)
        .map(|r| r.governance.clone())
        .unwrap_or(PlanetGovernance::DirectRule);

    let (sponsor_kind, sponsor_acc, sponsor_house_id, sponsor_gov_id, yard_name) = match gov {
        PlanetGovernance::AppointedGov { gov_id, .. } => (
            RegionalYardSponsorKind::Governor,
            AccountId::LocalAdmin(planet_id.to_string()),
            None,
            Some(gov_id),
            format!("{}总督官办造船局", pl.name),
        ),
        PlanetGovernance::FeudalFief { house_id, .. } => {
            if crate::v2::voyagers::has_committed_voyage_charter(world, &house_id) {
                return Ok(None);
            }
            let h_name = world
                .governance
                .houses
                .get(&house_id)
                .map(|h| h.name.clone())
                .or_else(|| world.galaxy.planets.get(planet_id).map(|p| p.name.clone()))
                .unwrap_or_else(|| planet_id.to_string());
            (
                RegionalYardSponsorKind::NobleHouse,
                AccountId::NobleHouse(house_id.clone()),
                Some(house_id),
                None,
                format!("{h_name}领主重工船坞"),
            )
        }
        _ => return Ok(None),
    };

    let hash = fnv1a64(planet_id.as_bytes());
    let cur_ctx = json!({
        "mode": "founding",
        "total_districts": planet_total_districts(world, planet_id),
        "has_foundry": pl.dev.buildings.contains(&PlanetBuildingKind::AlloyFoundry),
        "has_hitech": pl.dev.buildings.contains(&PlanetBuildingKind::HiTechFab),
        "is_noble": sponsor_house_id.is_some(),
        "sponsor_balance_milli": world.ledger.balance(&sponsor_acc).raw(),
        "hash_mod2": hash % 2,
        "hash_mod4": hash % 4,
    });
    let out = match pre {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => ops(&world.data_arc(), cur_ctx),
    };
    if !flag(&out, "eligible") {
        return Ok(None);
    }
    let yard_id = world.ids.alloc("ryd");
    let yard_acc = RegionalShipyard::ledger_account_id(&yard_id);
    let working_cap = Milli(num(&out, "working_cap_milli"));
    let equip_cap = Milli(num(&out, "equip_cap_milli"));
    let wage_cap = Milli(num(&out, "wage_cap_milli"));

    world.ledger.commit_batch(vec![
        Posting {
            from: sponsor_acc.clone(),
            to: yard_acc,
            amount: working_cap,
            reason: format!("注资创立地方船厂「{yard_name}」运营资本金"),
            external_kind: None,
        },
        Posting {
            from: sponsor_acc.clone(),
            to: AccountId::DomesticCorpPool(polity_id.clone()),
            amount: equip_cap,
            reason: format!("地方船厂「{yard_name}」船台龙门与设备购置"),
            external_kind: None,
        },
        Posting {
            from: sponsor_acc,
            to: AccountId::Households(polity_id.clone()),
            amount: wage_cap,
            reason: format!("地方船厂「{yard_name}」建坞工程人工"),
            external_kind: None,
        },
    ])?;

    let specialization = serde_json::from_value(out["specialization"].clone()).unwrap();
    let start_scale = serde_json::from_value(out["start_scale"].clone()).unwrap();
    let mut prof = BTreeMap::from([(YardScale::Small, num(&out, "small_prof_bp") as u32)]);
    if yard_scale_allows(start_scale, YardScale::Medium) {
        prof.insert(YardScale::Medium, num(&out, "medium_prof_bp") as u32);
    }

    let yard = RegionalShipyard {
        yard_id: yard_id.clone(),
        name_zh: yard_name,
        planet_id: planet_id.to_string(),
        system_id: pl.system_id.clone(),
        polity_id: polity_id.clone(),
        sponsor_kind,
        sponsor_house_id,
        sponsor_gov_id,
        max_yard_scale: start_scale,
        slipway_bays: num(&out, "slipway_bays") as _,
        proficiency_bp_by_scale: prof,
        specialization,
        is_shutdown_by_crown: false,
        active_jobs: Vec::new(),
        completed_deliveries: 0,
        rd_contribution_bp: 0,
        rd_progress_milli: 0,
        innovations_count: 0,
        local_tech_gen: 1,
        royalties_earned: Milli::ZERO,
        royalties_paid: Milli::ZERO,
        deliveries_this_month_by_scale: BTreeMap::new(),
        idle_months_by_scale: BTreeMap::new(),
        founded_day: world.clock.day,
    };

    world
        .contracts
        .regional_shipyards
        .yard_by_planet
        .insert(planet_id.to_string(), yard_id.clone());
    world
        .contracts
        .regional_shipyards
        .yards
        .insert(yard_id.clone(), yard);
    if !defer_rfq_refresh {
        refresh_open_rfq_regional_anchors(world, &polity_id);
    }
    Ok(Some(yard_id))
}

fn build_yard_upgrade_ctx(world: &WorldV2, yard_id: &str) -> Option<Value> {
    let yard_snap = world.contracts.regional_shipyards.yards.get(yard_id)?;
    if yard_snap.is_shutdown_by_crown {
        return None;
    }
    let pl = world.galaxy.planets.get(&yard_snap.planet_id)?;
    if pl.stage != ColonizationStage::Operational {
        return None;
    }
    let total_d = planet_total_districts(world, &yard_snap.planet_id);
    let has_foundry = pl.dev.buildings.contains(&PlanetBuildingKind::AlloyFoundry);
    let has_hitech = pl.dev.buildings.contains(&PlanetBuildingKind::HiTechFab);
    let yard_acc = yard_snap.ledger_account();
    let sponsor_acc_opt = resolve_yard_sponsor_account(world, yard_id)
        .filter(|a| *a != yard_acc && !matches!(a, AccountId::Polity(_)));
    Some(json!({
        "mode": "upgrade",
        "max_yard_scale": yard_snap.max_yard_scale,
        "total_districts": total_d,
        "has_foundry": has_foundry,
        "has_hitech": has_hitech,
        "specialization": yard_snap.specialization,
        "medium_prof_bp": yard_snap.prof(daily(world.luts()), YardScale::Medium),
        "yard_balance_milli": world.ledger.balance(&yard_acc).raw(),
        "slipway_bays": yard_snap.slipway_bays,
        "has_valid_sponsor": sponsor_acc_opt.is_some(),
        "sponsor_balance_milli": sponsor_acc_opt.as_ref().map(|a| world.ledger.balance(a).raw()),
        "active_jobs_count": yard_snap.active_jobs.len(),
    }))
}

/// Wealthy shipbuilding-specialist Nobles & Governors expand `RegionalShipyard` drydocks
/// (`Small -> Medium -> Capital` and `slipway_bays`) using real retained earnings & local treasury.
pub fn try_upgrade_regional_shipyard(
    world: &mut WorldV2,
    yard_id: &str,
) -> Result<Option<String>, CoreError> {
    try_upgrade_regional_shipyard_with_pre(world, yard_id, None, false)
}

fn try_upgrade_regional_shipyard_with_pre(
    world: &mut WorldV2,
    yard_id: &str,
    pre: Option<&(Value, Value)>,
    defer_rfq_refresh: bool,
) -> Result<Option<String>, CoreError> {
    let Some(cur_ctx) = build_yard_upgrade_ctx(world, yard_id) else {
        return Ok(None);
    };
    let Some(yard_snap) = world
        .contracts
        .regional_shipyards
        .yards
        .get(yard_id)
        .cloned()
    else {
        return Ok(None);
    };
    let yard_acc = yard_snap.ledger_account();
    let sponsor_acc_opt = resolve_yard_sponsor_account(world, yard_id)
        .filter(|a| *a != yard_acc && !matches!(a, AccountId::Polity(_)));
    let out = match pre {
        Some((pre_ctx, pre_out)) if pre_ctx == &cur_ctx => pre_out.clone(),
        _ => ops(&world.data_arc(), cur_ctx),
    };
    if out["action"] == "none" {
        return Ok(None);
    }
    let target_scale: YardScale = serde_json::from_value(out["target_scale"].clone()).unwrap();
    let from_sponsor = Milli(num(&out, "from_sponsor_milli"));
    let next_bays = num(&out, "next_bays") as u32;
    let mut postings = Vec::new();
    if from_sponsor > Milli::ZERO {
        if let Some(s_acc) = sponsor_acc_opt {
            postings.push(Posting {
                from: s_acc,
                to: yard_acc.clone(),
                amount: from_sponsor,
                reason: format!("地方船厂「{}」干坞扩建增资", yard_snap.name_zh),
                external_kind: None,
            });
        }
    }
    let steel_share = Milli(num(&out, "steel_milli"));
    let labor_share = Milli(num(&out, "labor_milli"));
    postings.push(Posting {
        from: yard_acc.clone(),
        to: AccountId::DomesticCorpPool(yard_snap.polity_id.clone()),
        amount: steel_share,
        reason: format!(
            "地方船厂「{}」扩建 {:?} 干坞钢构采购",
            yard_snap.name_zh, target_scale
        ),
        external_kind: None,
    });
    postings.push(Posting {
        from: yard_acc,
        to: AccountId::Households(yard_snap.polity_id.clone()),
        amount: labor_share,
        reason: format!(
            "地方船厂「{}」扩建 {:?} 干坞施工薪资",
            yard_snap.name_zh, target_scale
        ),
        external_kind: None,
    });
    world.ledger.commit_batch(postings)?;

    if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(yard_id) {
        y.max_yard_scale = target_scale;
        y.slipway_bays = next_bays as _;
        if out["action"] == "scale_upgrade" {
            y.proficiency_bp_by_scale
                .entry(target_scale)
                .or_insert(num(&out, "seed_prof_bp") as u32);
        }
    }
    if !defer_rfq_refresh {
        refresh_open_rfq_regional_anchors(world, &yard_snap.polity_id);
    }
    Ok(Some(format!(
        "地方船厂「{}」成功竣工「{}」扩建工程（泊位升至 {} 座）",
        yard_snap.name_zh,
        target_scale.label_zh(),
        next_bays
    )))
}

fn build_troop_draft_ctx(
    world: &WorldV2,
    planet_id: &str,
) -> Option<(PolityId, String, i64, AccountId, Value)> {
    let pl = world.galaxy.planets.get(planet_id)?;
    if pl.stage != ColonizationStage::Operational {
        return None;
    }
    let polity_id = pl.owner_polity.clone()?;
    let is_occupied = world
        .galaxy
        .systems
        .get(&pl.system_id)
        .and_then(|s| s.occupied_by.as_ref())
        .is_some();
    if is_occupied {
        return None;
    }
    let gov = world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance);
    let sponsor_acc = match gov {
        Some(PlanetGovernance::AppointedGov { .. }) => AccountId::LocalAdmin(planet_id.to_owned()),
        Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
            if crate::v2::voyagers::has_committed_voyage_charter(world, house_id) {
                return None;
            }
            AccountId::NobleHouse(house_id.clone())
        }
        _ => return None,
    };
    let pol = world.polities.get(&polity_id)?;
    let (total_persons, civilian_persons, active_reserve_and_training, monthly_drafted) =
        if let Some(pool) = pol.pop_pools.get(planet_id) {
            (
                pool.total_persons(),
                pool.civilian_persons,
                pool.naval_reserve_persons + pool.training_persons,
                pool.monthly_drafted_persons,
            )
        } else {
            let init = pl.population.max(0) * PERSONS_PER_POP;
            (init, init, 0, 0)
        };
    if total_persons <= 0 {
        return None;
    }
    let reserved_bp: i64 = if polity_id == world.player_polity_id {
        world.charter.reserved_labor_bp as i64
    } else {
        num(config(world), "default_reserved_labor_bp")
    };
    let used_districts: u32 = pl.dev.districts.values().map(|&v| u32::from(v)).sum();
    let at_war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, crate::v2::types::DiplomaticState::War { .. }));
    let local_fleet_crew_need: i64 = match gov {
        Some(PlanetGovernance::FeudalFief { house_id, .. }) => world
            .assets
            .ships
            .values()
            .filter(|s| matches!(&s.owner, OwnerId::NobleHouse(h) if h == house_id))
            .map(|s| i64::from(s.specs.crew_nominal))
            .sum(),
        _ => 0,
    };
    let ctx = json!({
        "mode": "troop_draft",
        "total_persons": total_persons,
        "used_districts": used_districts,
        "local_fleet_crew_need": local_fleet_crew_need,
        "at_war": at_war,
        "is_noble": matches!(sponsor_acc, AccountId::NobleHouse(_)),
        "has_fortress": pl.dev.buildings.contains(&PlanetBuildingKind::PlanetaryFortress),
        "reserved_labor_bp": reserved_bp,
        "civilian_persons": civilian_persons,
        "active_reserve_and_training": active_reserve_and_training,
        "max_monthly_draft_bp": world.rules_cfg.max_monthly_draft_bp,
        "monthly_drafted": monthly_drafted,
        "sponsor_balance_milli": world.ledger.balance(&sponsor_acc).raw(),
    });
    Some((polity_id, pl.name.clone(), pl.population, sponsor_acc, ctx))
}

/// Autonomous Governor (`LocalAdmin`) & Noble (`NobleHouse`) soldier/marine & naval crew drafting.
/// Conserves `PlanetPopPool::total_persons()` 100% and pays real wages into `AccountId::Households`.
pub fn run_autonomous_planet_troop_and_crew_training(
    world: &mut WorldV2,
    planet_id: &str,
) -> Result<i64, CoreError> {
    run_autonomous_planet_troop_and_crew_training_with_pre(world, planet_id, None)
}

fn run_autonomous_planet_troop_and_crew_training_with_pre(
    world: &mut WorldV2,
    planet_id: &str,
    pre: Option<&(Value, Value)>,
) -> Result<i64, CoreError> {
    let Some((polity_id, pl_name, pl_population, sponsor_acc, cur_ctx)) =
        build_troop_draft_ctx(world, planet_id)
    else {
        return Ok(0);
    };
    let plan = match pre {
        Some((pre_ctx, pre_plan)) if pre_ctx == &cur_ctx => pre_plan.clone(),
        _ => ops(&world.data_arc(), cur_ctx),
    };
    let to_draft = num(&plan, "to_draft");
    if to_draft <= 0 {
        return Ok(0);
    }
    let wage_cost = Milli(num(&plan, "wage_cost_milli"));
    world.ledger.transfer(
        sponsor_acc,
        AccountId::Households(polity_id.clone()),
        wage_cost,
        format!("地方驻军与舰员自主募兵训练费 ({pl_name}, {to_draft}人)"),
        None,
    )?;

    let cohort_id = world.ids.alloc("trn");
    if let Some(pol) = world.polities.get_mut(&polity_id) {
        let pool = pol
            .pop_pools
            .entry(planet_id.to_string())
            .or_insert_with(|| PlanetPopPool {
                civilian_persons: pl_population.max(0) * PERSONS_PER_POP,
                ..Default::default()
            });
        pool.civilian_persons -= to_draft;
        pool.training_persons += to_draft;
        pool.monthly_drafted_persons += to_draft;
        pool.training_cohorts.push(TrainingCohort {
            id: cohort_id,
            planet_id: planet_id.to_string(),
            persons: to_draft,
            days_left: num(&plan, "training_days") as _,
            target_training_bp: num(&plan, "target_training_bp") as _,
        });
    }

    let telem = world
        .contracts
        .regional_shipyards
        .local_military_by_planet
        .entry(planet_id.to_string())
        .or_insert_with(|| LocalMilitaryTelemetry {
            planet_id: planet_id.to_string(),
            ..Default::default()
        });
    telem.cumulative_drafted_persons += to_draft;
    telem.cumulative_training_wages_paid += wage_cost;

    Ok(to_draft)
}

/// Embark ready `naval_reserve_persons` (`NavalCrew` + `Marine`) from `planet_id` (and fallback
/// friendly-port same-system / capital reserves for remaining `NavalCrew`) onto any undercrewed
/// local ships in `fleet_id`.
pub fn staff_local_fleet_from_planet_reserve(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    fleet_id: &str,
) -> Result<i64, CoreError> {
    let marine_div = num(daily(world.luts()), "ship_marine_crew_div");
    let (ship_ids, fleet_sys) = match world
        .polities
        .get(polity_id)
        .and_then(|p| p.fleets.get(fleet_id))
    {
        Some(f) => (f.ship_ids.clone(), f.system_id.clone()),
        None => return Ok(0),
    };
    let in_friendly_unblockaded_port = world.galaxy.systems.get(&fleet_sys).is_some_and(|s| {
        s.owner_polity.as_deref() == Some(polity_id)
            && s.occupied_by.is_none()
            && s.blockaded_days == 0
    });
    let fallback_planets: Vec<PlanetId> = if in_friendly_unblockaded_port {
        let mut list = Vec::new();
        if let Some(sys) = world.galaxy.systems.get(&fleet_sys) {
            let mut local_owned: Vec<PlanetId> = sys
                .planet_ids
                .iter()
                .filter(|pid| {
                    pid.as_str() != planet_id
                        && world.galaxy.planets.get(*pid).is_some_and(|p| {
                            p.owner_polity.as_deref() == Some(polity_id)
                                && p.stage == ColonizationStage::Operational
                        })
                })
                .cloned()
                .collect();
            local_owned.sort();
            list.extend(local_owned);
        }
        if let Some(cap_pl) = world
            .polities
            .get(polity_id)
            .map(|p| p.capital_planet_id.clone())
        {
            if cap_pl != planet_id && !list.contains(&cap_pl) {
                list.push(cap_pl);
            }
        }
        list
    } else {
        Vec::new()
    };

    let mut total_embarked = 0_i64;
    for sid in ship_ids {
        let Some((crew_assigned, crew_nominal)) = world
            .assets
            .ships
            .get(&sid)
            .map(|s| (s.crew_assigned, s.specs.crew_nominal))
        else {
            continue;
        };
        let tracked_cohorts = world.assets.ship_cohorts.get(&sid);
        // Only embark via `ship_cohorts` on ships that either have `crew_assigned == 0` or are already cohort-tracked!
        if crew_assigned > 0 && tracked_cohorts.is_none() {
            continue;
        }
        let cur_nav = tracked_cohorts
            .map(|cs| ship_cohorts::naval_crew_persons(cs))
            .unwrap_or(0);
        let cur_marines: i64 = tracked_cohorts
            .map(|cs| {
                cs.iter()
                    .filter(|c| c.role == ShipCohortRole::Marine)
                    .map(|c| c.persons)
                    .sum()
            })
            .unwrap_or(0);

        let mut need_nav = (crew_nominal as i64 - cur_nav).max(0);
        let target_marines = ((((crew_nominal as i64) / marine_div) + 500) / 1_000).max(1) * 1_000;
        let need_marines = (target_marines - cur_marines).max(0);

        let avail_primary = world
            .polities
            .get(polity_id)
            .and_then(|p| p.pop_pools.get(planet_id))
            .map(|pool| pool.naval_reserve_persons)
            .unwrap_or(0);
        if avail_primary > 0 {
            let take_nav = need_nav.min(avail_primary);
            if take_nav > 0 {
                ship_cohorts::embark_persons_to_ship(
                    world,
                    polity_id,
                    planet_id,
                    &sid,
                    ShipCohortRole::NavalCrew,
                    take_nav,
                )?;
                total_embarked += take_nav;
                need_nav -= take_nav;
            }
            let rem_reserve = avail_primary - take_nav;
            let take_marines = need_marines.min(rem_reserve);
            if take_marines > 0 {
                ship_cohorts::embark_persons_to_ship(
                    world,
                    polity_id,
                    planet_id,
                    &sid,
                    ShipCohortRole::Marine,
                    take_marines,
                )?;
                total_embarked += take_marines;
            }
        }

        if need_nav > 0 {
            for fb_pl in &fallback_planets {
                if need_nav <= 0 {
                    break;
                }
                let avail_fb = world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.pop_pools.get(fb_pl))
                    .map(|pool| pool.naval_reserve_persons)
                    .unwrap_or(0);
                let take = need_nav.min(avail_fb);
                if take > 0 {
                    ship_cohorts::embark_persons_to_ship(
                        world,
                        polity_id,
                        fb_pl,
                        &sid,
                        ShipCohortRole::NavalCrew,
                        take,
                    )?;
                    total_embarked += take;
                    need_nav -= take;
                }
            }
        }
    }
    Ok(total_embarked)
}

fn is_splinter_fleet_name(name: &str) -> bool {
    name.starts_with("待编预备分舰队")
        || name.starts_with("撤退分舰队")
        || name.starts_with("残躯返航编队")
}

/// Monthly staffing pass for living civilized AI polities:
/// 1. Embarks available `naval_reserve_persons` onto undercrewed warships stationed in friendly
///    unblockaded ports (local system -> capital -> other owned operational pools, 100% conserved!).
/// 2. If warships remain below `crew_min` and training pipeline is smaller than the shortfall,
///    triggers a bounded `1k`-quantized naval draft on an eligible DirectRule/capital planet.
pub fn staff_undercrewed_ai_fleets_in_friendly_ports_month(
    world: &mut WorldV2,
) -> Result<i64, CoreError> {
    let active_battle_sys: BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();
    let ai_polities: Vec<PolityId> = world
        .polities
        .values()
        .filter(|p| {
            !crate::v2::wild_factions::is_non_civilized_polity(&p.id)
                && !p.defeated
                && matches!(p.controller, ControllerKind::Ai { .. })
        })
        .map(|p| p.id.clone())
        .collect();

    let mut total_embarked = 0_i64;
    for pid in ai_polities {
        let cap_pl = world.polities[&pid].capital_planet_id.clone();
        let mut owned_op_planets: Vec<PlanetId> = world
            .polities
            .get(&pid)
            .map(|p| {
                p.pop_pools
                    .keys()
                    .filter(|pl_id| {
                        world.galaxy.planets.get(*pl_id).is_some_and(|pl| {
                            pl.owner_polity.as_deref() == Some(pid.as_str())
                                && pl.stage == ColonizationStage::Operational
                        })
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        owned_op_planets.sort();

        // Collect all undercrewed warships in stationary fleets parked in friendly unblockaded ports.
        let targets: Vec<(SystemId, ShipId)> = world
            .polities
            .get(&pid)
            .map(|pol| {
                let mut list = Vec::new();
                for f in pol.fleets.values() {
                    if !f.route.is_empty()
                        || f.travel_days_left > 0
                        || active_battle_sys.contains(&f.system_id)
                    {
                        continue;
                    }
                    let is_friendly = world.galaxy.systems.get(&f.system_id).is_some_and(|s| {
                        s.owner_polity.as_deref() == Some(pid.as_str())
                            && s.occupied_by.is_none()
                            && s.blockaded_days == 0
                    });
                    if !is_friendly {
                        continue;
                    }
                    for sid in &f.ship_ids {
                        if let Some(sh) = world.assets.ships.get(sid) {
                            if sh.hp_milli > 0
                                && military::is_warship(sh.specs.hull_class)
                                && sh.crew_assigned < sh.specs.crew_nominal
                            {
                                list.push((f.system_id.clone(), sid.clone()));
                            }
                        }
                    }
                }
                list
            })
            .unwrap_or_default();

        if targets.is_empty() {
            continue;
        }

        let mut still_under_min_shortfall = 0_i64;
        for (sys_id, sid) in targets {
            let Some((crew_assigned, crew_min, crew_nominal)) = world
                .assets
                .ships
                .get(&sid)
                .map(|s| (s.crew_assigned, s.specs.crew_min, s.specs.crew_nominal))
            else {
                continue;
            };
            let tracked = world.assets.ship_cohorts.get(&sid);
            if crew_assigned > 0 && tracked.is_none() {
                continue;
            }
            let cur_nav = tracked
                .map(|cs| ship_cohorts::naval_crew_persons(cs))
                .unwrap_or(0);
            let mut need_nav = (crew_nominal as i64 - cur_nav).max(0);
            if need_nav <= 0 {
                continue;
            }

            let mut candidate_pls: Vec<PlanetId> = Vec::new();
            if let Some(sys) = world.galaxy.systems.get(&sys_id) {
                let mut local_pls: Vec<PlanetId> = sys
                    .planet_ids
                    .iter()
                    .filter(|pl_id| {
                        world.galaxy.planets.get(*pl_id).is_some_and(|pl| {
                            pl.owner_polity.as_deref() == Some(pid.as_str())
                                && pl.stage == ColonizationStage::Operational
                        })
                    })
                    .cloned()
                    .collect();
                local_pls.sort();
                candidate_pls.extend(local_pls);
            }
            if !candidate_pls.contains(&cap_pl) {
                candidate_pls.push(cap_pl.clone());
            }
            for pl_id in &owned_op_planets {
                if !candidate_pls.contains(pl_id) {
                    candidate_pls.push(pl_id.clone());
                }
            }

            for src_pl in candidate_pls {
                if need_nav <= 0 {
                    break;
                }
                let avail = world
                    .polities
                    .get(&pid)
                    .and_then(|p| p.pop_pools.get(&src_pl))
                    .map(|pool| pool.naval_reserve_persons)
                    .unwrap_or(0);
                let take = need_nav.min(avail);
                if take > 0 {
                    ship_cohorts::embark_persons_to_ship(
                        world,
                        &pid,
                        &src_pl,
                        &sid,
                        ShipCohortRole::NavalCrew,
                        take,
                    )?;
                    total_embarked += take;
                    need_nav -= take;
                }
            }

            if let Some(sh_now) = world.assets.ships.get(&sid) {
                if sh_now.crew_assigned < crew_min {
                    still_under_min_shortfall = still_under_min_shortfall
                        .saturating_add((crew_nominal as i64 - sh_now.crew_assigned as i64).max(0));
                }
            }
        }

        // If warships in friendly ports still lack minimum crew and training pipeline is too small,
        // initiate a bounded sovereign draft on DirectRule / capital operational planets.
        if still_under_min_shortfall > 0 {
            let in_training: i64 = world
                .polities
                .get(&pid)
                .map(|p| p.pop_pools.values().map(|pool| pool.training_persons).sum())
                .unwrap_or(0);
            let mut draft_planets: Vec<PlanetId> = Vec::new();
            draft_planets.push(cap_pl.clone());
            for pl_id in &owned_op_planets {
                if !draft_planets.contains(pl_id) {
                    draft_planets.push(pl_id.clone());
                }
            }
            let mut planets = Vec::new();
            for pl_id in draft_planets {
                let gov_ok = !matches!(
                    world.governance.planets.get(&pl_id).map(|r| &r.governance),
                    Some(PlanetGovernance::FeudalFief { .. } | PlanetGovernance::Revolt { .. })
                );
                if !gov_ok {
                    continue;
                }
                let (tot, civ, m_draft) = world
                    .polities
                    .get(&pid)
                    .and_then(|p| p.pop_pools.get(&pl_id))
                    .map(|pool| {
                        (
                            pool.total_persons(),
                            pool.civilian_persons,
                            pool.monthly_drafted_persons,
                        )
                    })
                    .unwrap_or((0, 0, 0));
                if tot <= 0 {
                    continue;
                }
                planets.push(json!({"planet_id":pl_id,"total_persons":tot,"civilian_persons":civ,"monthly_drafted":m_draft}));
            }
            let plan = ops(
                &world.data_arc(),
                json!({
                    "mode": "sovereign_port_draft",
                    "shortfall_persons": still_under_min_shortfall,
                    "in_training_persons": in_training,
                    "treasury_balance_milli": world.ledger.balance(&AccountId::Polity(pid.clone())).raw(),
                    "max_monthly_draft_bp": world.rules_cfg.max_monthly_draft_bp,
                    "planets": planets,
                }),
            );
            if let Some(allocs) = plan["allocations"].as_array() {
                for row in allocs {
                    let _ = military::draft_and_train_crew(
                        world,
                        &pid,
                        row["planet_id"].as_str().unwrap(),
                        num(row, "take_persons"),
                    );
                }
            }
        }
    }

    Ok(total_embarked)
}

/// Deterministic monthly fleet consolidation for living civilized AI polities:
/// in each non-battle system containing `>= 2` idle stationary (`route.is_empty() && travel_days_left == 0`)
/// fleets of the same `(polity, owner_house)` where at least one fleet is small (`<= 3` ships),
/// merges detached ships into the lowest-ID stationary fleet(s) capped at `<= 24` ships per fleet,
/// keeping `ship.fleet_id`, `provincial_fleets_by_planet`, and `house.fleet_id` invariants 100% consistent!
pub fn consolidate_ai_idle_fleets_month(world: &mut WorldV2) -> usize {
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let active_battle_sys: BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();
    let ai_polities: Vec<PolityId> = world
        .polities
        .values()
        .filter(|p| {
            !crate::v2::wild_factions::is_non_civilized_polity(&p.id)
                && !p.defeated
                && matches!(p.controller, ControllerKind::Ai { .. })
        })
        .map(|p| p.id.clone())
        .collect();

    let mut total_merged_fleets = 0usize;

    for pid in ai_polities {
        // Group stationary non-battle fleets by `(system_id, owner_house)` in deterministic sorted order.
        // Because `pol.fleets` is a `BTreeMap`, `fids` in each group is already sorted ascending (lowest ID first).
        let merge_ops: Vec<(SystemId, FleetId, FleetId, Vec<ShipId>, Option<String>)> = {
            let Some(pol) = world.polities.get(&pid) else {
                continue;
            };
            if pol.fleets.len() < 2 {
                continue;
            }
            let mut groups: BTreeMap<(SystemId, Option<HouseId>), Vec<FleetId>> = BTreeMap::new();
            for f in pol.fleets.values() {
                if f.route.is_empty()
                    && f.travel_days_left == 0
                    && !active_battle_sys.contains(&f.system_id)
                {
                    groups
                        .entry((f.system_id.clone(), f.owner_house.clone()))
                        .or_default()
                        .push(f.id.clone());
                }
            }

            let mut ops = Vec::new();
            for ((sys_id, _owner_house), fids) in groups {
                if fids.len() < 2 {
                    continue;
                }
                let has_small = fids
                    .iter()
                    .any(|fid| pol.fleets.get(fid).is_none_or(|f| f.ship_ids.len() <= 3));
                if !has_small {
                    continue;
                }

                // Target buckets `(dst_fid, current_ship_count, is_splinter_name)`, lowest-ID first.
                let mut targets: Vec<(FleetId, usize, bool)> = Vec::new();
                let mut empty_fids: Vec<FleetId> = Vec::new();
                for fid in fids {
                    let Some(flt) = pol.fleets.get(&fid) else {
                        continue;
                    };
                    let src_ships = flt.ship_ids.clone();
                    let src_len = src_ships.len();
                    if src_len == 0 {
                        empty_fids.push(fid);
                        continue;
                    }
                    if let Some((dst_fid, dst_len, dst_is_splinter)) =
                        targets.iter_mut().find(|(_, len, _)| {
                            *len + src_len <= num(cfg, "ai_consolidated_fleet_max_ships") as usize
                        })
                    {
                        *dst_len += src_len;
                        let adopt_name = if *dst_is_splinter && !is_splinter_fleet_name(&flt.name) {
                            *dst_is_splinter = false;
                            Some(flt.name.clone())
                        } else {
                            None
                        };
                        ops.push((sys_id.clone(), fid, dst_fid.clone(), src_ships, adopt_name));
                    } else {
                        targets.push((fid, src_len, is_splinter_fleet_name(&flt.name)));
                    }
                }
                if let Some((first_dst, _, _)) = targets.first() {
                    for efid in empty_fids {
                        ops.push((sys_id.clone(), efid, first_dst.clone(), Vec::new(), None));
                    }
                }
            }
            ops
        };

        if merge_ops.is_empty() {
            continue;
        }

        let mut remap_fids: BTreeMap<FleetId, FleetId> = BTreeMap::new();
        for (sys_id, src_fid, dst_fid, ship_ids, adopt_name) in merge_ops {
            if src_fid == dst_fid {
                continue;
            }
            for sid in &ship_ids {
                if let Some(sh) = world.assets.ships.get_mut(sid) {
                    sh.fleet_id = Some(dst_fid.clone());
                    sh.location = LocationId::System(sys_id.clone());
                }
            }
            if let Some(pol) = world.polities.get_mut(&pid) {
                if let Some(dst) = pol.fleets.get_mut(&dst_fid) {
                    if let Some(clean_name) = adopt_name {
                        dst.name = clean_name;
                    }
                    for sid in ship_ids {
                        if !dst.ship_ids.contains(&sid) {
                            dst.ship_ids.push(sid);
                        }
                    }
                }
                pol.fleets.remove(&src_fid);
            }
            world.assets.fleet_aim_doctrines.remove(&src_fid);
            remap_fids.insert(src_fid, dst_fid);
            total_merged_fleets += 1;
        }

        if !remap_fids.is_empty() {
            for tracked_fid in world
                .contracts
                .regional_shipyards
                .provincial_fleets_by_planet
                .values_mut()
            {
                if let Some(dst) = remap_fids.get(tracked_fid) {
                    *tracked_fid = dst.clone();
                }
            }
            for house in world.governance.houses.values_mut() {
                if let Some(ref cur_fid) = house.fleet_id {
                    if let Some(dst) = remap_fids.get(cur_fid) {
                        house.fleet_id = Some(dst.clone());
                    }
                }
            }
        }
    }

    total_merged_fleets
}

fn ensure_governor_provincial_fleet(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Option<String> {
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let pl = world.galaxy.planets.get(planet_id)?.clone();
    if let Some(existing) = world
        .contracts
        .regional_shipyards
        .provincial_fleets_by_planet
        .get(planet_id)
        .cloned()
    {
        if world
            .polities
            .get(polity_id)
            .and_then(|p| p.fleets.get(&existing))
            .is_some_and(|f| {
                f.owner_house.is_none()
                    && f.system_id == pl.system_id
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && f.ship_ids.len() < num(cfg, "delivery_fleet_soft_cap") as usize
            })
        {
            return Some(existing);
        }
    }
    // Reuse an existing stationary friendly fleet in the same system (`owner_house == None`, `< 18` ships)
    // before spawning a brand-new 1-ship fleet!
    if let Some(reused) = world.polities.get(polity_id).and_then(|p| {
        p.fleets
            .values()
            .filter(|f| {
                f.owner_house.is_none()
                    && f.system_id == pl.system_id
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && !f.name.starts_with("待编预备分舰队")
                    && f.ship_ids.len() < num(cfg, "delivery_fleet_soft_cap") as usize
            })
            .min_by(|a, b| {
                let a_prov = a.name.contains("总督辖区防卫舰队");
                let b_prov = b.name.contains("总督辖区防卫舰队");
                b_prov.cmp(&a_prov).then_with(|| a.id.cmp(&b.id))
            })
            .map(|f| f.id.clone())
    }) {
        world
            .contracts
            .regional_shipyards
            .provincial_fleets_by_planet
            .insert(planet_id.to_string(), reused.clone());
        return Some(reused);
    }
    let fid = world.ids.alloc("flt");
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.fleets.insert(
            fid.clone(),
            FleetV2 {
                id: fid.clone(),
                name: format!("{}·总督辖区防卫舰队", pl.name),
                owner_polity: polity_id.to_string(),
                owner_house: None,
                system_id: pl.system_id.clone(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: Vec::new(),
                doctrine: FleetDoctrine::PatrolEscort,
                retreat_threshold_bp: num(cfg, "governor_retreat_bp") as u32,
            },
        );
    }
    world
        .contracts
        .regional_shipyards
        .provincial_fleets_by_planet
        .insert(planet_id.to_string(), fid.clone());
    Some(fid)
}

fn ensure_noble_retinue_fleet(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    planet_id: &str,
) -> Option<String> {
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let pl = world.galaxy.planets.get(planet_id)?.clone();
    let h_name = world.governance.houses.get(house_id)?.name.clone();
    if let Some(existing) = world
        .governance
        .houses
        .get(house_id)
        .and_then(|h| h.fleet_id.clone())
    {
        if world
            .polities
            .get(polity_id)
            .and_then(|p| p.fleets.get(&existing))
            .is_some_and(|f| {
                f.owner_house.as_deref() == Some(house_id)
                    && f.system_id == pl.system_id
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && f.ship_ids.len() < num(cfg, "delivery_fleet_soft_cap") as usize
            })
        {
            return Some(existing);
        }
    }
    // Reuse an existing stationary fleet of the same noble house in the same system before creating a new one!
    if let Some(reused) = world.polities.get(polity_id).and_then(|p| {
        p.fleets
            .values()
            .find(|f| {
                f.owner_house.as_deref() == Some(house_id)
                    && f.system_id == pl.system_id
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && f.ship_ids.len() < num(cfg, "delivery_fleet_soft_cap") as usize
            })
            .map(|f| f.id.clone())
    }) {
        if let Some(h) = world.governance.houses.get_mut(house_id) {
            h.fleet_id = Some(reused.clone());
        }
        return Some(reused);
    }
    let fid = world.ids.alloc("flt");
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.fleets.insert(
            fid.clone(),
            FleetV2 {
                id: fid.clone(),
                name: format!("{h_name}·贵族封臣舰队"),
                owner_polity: polity_id.to_string(),
                owner_house: Some(house_id.to_string()),
                system_id: pl.system_id.clone(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: Vec::new(),
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: num(cfg, "noble_retreat_bp") as u32,
            },
        );
    }
    if let Some(h) = world.governance.houses.get_mut(house_id) {
        h.fleet_id = Some(fid.clone());
    }
    Some(fid)
}

fn build_autonomous_order_plan_ctx(world: &WorldV2, planet_id: &str) -> Option<Value> {
    let (polity_id, pl_population) = match world.galaxy.planets.get(planet_id) {
        Some(pl) if pl.stage == ColonizationStage::Operational => match pl.owner_polity.as_ref() {
            Some(pid) => (pid, pl.population),
            None => return None,
        },
        _ => return None,
    };
    let (is_gov, house_id_opt) = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { .. }) => (true, None),
        Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
            if crate::v2::voyagers::has_committed_voyage_charter(world, house_id) {
                return None;
            }
            (false, Some(house_id))
        }
        _ => return None,
    };
    let (sponsor_acc, existing_fleet_id) = if is_gov {
        let existing_fid = world
            .contracts
            .regional_shipyards
            .provincial_fleets_by_planet
            .get(planet_id)
            .filter(|fid| {
                world
                    .polities
                    .get(polity_id)
                    .is_some_and(|p| p.fleets.contains_key(*fid))
            });
        (AccountId::LocalAdmin(planet_id.to_string()), existing_fid)
    } else {
        let house_id = house_id_opt.unwrap();
        let existing_fid = world
            .governance
            .houses
            .get(house_id)
            .and_then(|h| h.fleet_id.as_ref())
            .filter(|fid| {
                world
                    .polities
                    .get(polity_id)
                    .is_some_and(|p| p.fleets.contains_key(*fid))
            });
        (AccountId::NobleHouse(house_id.clone()), existing_fid)
    };
    let ready_or_training = world
        .polities
        .get(polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pool| pool.naval_reserve_persons + pool.training_persons)
        .unwrap_or(0);
    let current_ships = existing_fleet_id
        .and_then(|fid| world.polities.get(polity_id)?.fleets.get(fid))
        .map(|f| f.ship_ids.len() as u32)
        .unwrap_or(0);
    let pending_jobs: u32 = world
        .contracts
        .regional_shipyards
        .yards
        .values()
        .flat_map(|y| y.active_jobs.iter())
        .filter(|j| match &j.customer {
            RegionalBuildCustomer::GovernorProvince { planet_id: p }
            | RegionalBuildCustomer::NobleRetinue { planet_id: p, .. } => p == planet_id,
        })
        .count() as u32;
    let pop_persons = world
        .polities
        .get(polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pool| pool.total_persons())
        .unwrap_or(pl_population.max(0) * PERSONS_PER_POP);
    Some(json!({
        "mode": "autonomous_order_plan",
        "is_noble": !is_gov,
        "sponsor_balance_milli": world.ledger.balance(&sponsor_acc).raw(),
        "ready_or_training": ready_or_training,
        "pending_jobs": pending_jobs,
        "pop_persons": pop_persons,
        "current_ships": current_ships,
    }))
}

/// Governors and Nobles autonomously commission paid warships for their `总督辖区防卫舰队` and
/// `贵族封臣舰队` — placing real paid orders on their own/peer `RegionalShipyard` slipway queue
/// OR issuing paid orders to the Imperial Corp (`HouseDealOffer`).
pub fn try_place_autonomous_local_fleet_order(
    world: &mut WorldV2,
    planet_id: &str,
) -> Result<Option<String>, CoreError> {
    try_place_autonomous_local_fleet_order_with_pre(world, planet_id, None)
}

fn try_place_autonomous_local_fleet_order_with_pre(
    world: &mut WorldV2,
    planet_id: &str,
    pre: Option<&(Value, Value)>,
) -> Result<Option<String>, CoreError> {
    // Fast pre-check BEFORE any PlanetNode / RegionalShipyard / String clones!
    let (polity_id, pl_population) = match world.galaxy.planets.get(planet_id) {
        Some(pl) if pl.stage == ColonizationStage::Operational => match pl.owner_polity.as_ref() {
            Some(pid) => (pid.clone(), pl.population),
            None => return Ok(None),
        },
        _ => return Ok(None),
    };

    let (is_gov, house_id_opt) = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { .. }) => (true, None),
        Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
            if crate::v2::voyagers::has_committed_voyage_charter(world, house_id) {
                return Ok(None);
            }
            (false, Some(house_id.clone()))
        }
        _ => return Ok(None),
    };

    let (sponsor_acc, existing_fleet_id) = if is_gov {
        let existing_fid = world
            .contracts
            .regional_shipyards
            .provincial_fleets_by_planet
            .get(planet_id)
            .cloned()
            .filter(|fid| {
                world
                    .polities
                    .get(&polity_id)
                    .is_some_and(|p| p.fleets.contains_key(fid))
            });
        (AccountId::LocalAdmin(planet_id.to_string()), existing_fid)
    } else {
        let house_id = house_id_opt.as_ref().unwrap();
        let existing_fid = world
            .governance
            .houses
            .get(house_id)
            .and_then(|h| h.fleet_id.clone())
            .filter(|fid| {
                world
                    .polities
                    .get(&polity_id)
                    .is_some_and(|p| p.fleets.contains_key(fid))
            });
        (AccountId::NobleHouse(house_id.clone()), existing_fid)
    };

    if let Some(ref fid) = existing_fleet_id {
        let has_reserve = world
            .polities
            .get(&polity_id)
            .and_then(|p| p.pop_pools.get(planet_id))
            .is_some_and(|pool| pool.naval_reserve_persons > 0);
        if has_reserve {
            let _ = staff_local_fleet_from_planet_reserve(world, &polity_id, planet_id, fid)?;
        }
    }

    // Fast-exit on insufficient spendable balance or crew reserve before scanning jobs/yards.
    let ready_or_training = world
        .polities
        .get(&polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pool| pool.naval_reserve_persons + pool.training_persons)
        .unwrap_or(0);
    // Check existing fleet size & pending regional build jobs for this planet so fleet scales organically with pop.
    let current_ships = existing_fleet_id
        .as_ref()
        .and_then(|fid| world.polities.get(&polity_id)?.fleets.get(fid))
        .map(|f| f.ship_ids.len() as u32)
        .unwrap_or(0);
    let pending_jobs: u32 = world
        .contracts
        .regional_shipyards
        .yards
        .values()
        .flat_map(|y| y.active_jobs.iter())
        .filter(|j| match &j.customer {
            RegionalBuildCustomer::GovernorProvince { planet_id: p }
            | RegionalBuildCustomer::NobleRetinue { planet_id: p, .. } => p == planet_id,
        })
        .count() as u32;
    // Emergent local fleet cap scaled by planetary population & industrial output (zero magic swarm).
    let pop_persons = world
        .polities
        .get(&polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pool| pool.total_persons())
        .unwrap_or(pl_population.max(0) * PERSONS_PER_POP);
    let cur_ctx = json!({
        "mode": "autonomous_order_plan",
        "is_noble": !is_gov,
        "sponsor_balance_milli": world.ledger.balance(&sponsor_acc).raw(),
        "ready_or_training": ready_or_training,
        "pending_jobs": pending_jobs,
        "pop_persons": pop_persons,
        "current_ships": current_ships,
    });
    let plan = match pre {
        Some((pre_ctx, pre_plan)) if pre_ctx == &cur_ctx => pre_plan.clone(),
        _ => ops(&world.data_arc(), cur_ctx),
    };
    if !flag(&plan, "eligible") {
        return Ok(None);
    }
    let spendable = Milli(num(&plan, "spendable_milli"));

    let (customer, ship_prefix) = if is_gov {
        let pl_name = world
            .galaxy
            .planets
            .get(planet_id)
            .map(|p| p.name.as_str())
            .unwrap_or(planet_id);
        (
            RegionalBuildCustomer::GovernorProvince {
                planet_id: planet_id.to_string(),
            },
            format!("{pl_name}总督防卫"),
        )
    } else {
        let house_id = house_id_opt.unwrap();
        let h_name = world
            .governance
            .houses
            .get(&house_id)
            .map(|h| h.name.as_str())
            .or_else(|| world.galaxy.planets.get(planet_id).map(|p| p.name.as_str()))
            .unwrap_or(planet_id);
        (
            RegionalBuildCustomer::NobleRetinue {
                house_id,
                planet_id: planet_id.to_string(),
            },
            format!("{h_name}封臣"),
        )
    };

    // Pick desired hull class based on budget & trained crew availability.
    let desired_hulls: Vec<HullClass> =
        serde_json::from_value(plan["desired_hulls"].clone()).unwrap();

    // Prefer own planet's open `RegionalShipyard`, then best peer open `RegionalShipyard` in same polity
    // using zero-clone `&RegionalShipyard` references.
    let mut chosen_order: Option<(String, HullClass, FrozenShipSpecs, Option<String>, Milli)> =
        None;
    for hc in desired_hulls {
        let req_scale = hc.yard_scale();
        let mut cand_yards: Vec<&RegionalShipyard> = world
            .contracts
            .regional_shipyards
            .yards
            .values()
            .filter(|y| {
                !y.is_shutdown_by_crown
                    && y.polity_id == polity_id
                    && y.slipway_bays > 0
                    && yard_scale_allows(y.max_yard_scale, req_scale)
                    && (y.active_jobs.len() as u8) < y.slipway_bays.saturating_mul(2)
            })
            .collect();
        cand_yards.sort_by(|a, b| {
            let a_own = a.planet_id == planet_id;
            let b_own = b.planet_id == planet_id;
            b_own
                .cmp(&a_own)
                .then_with(|| {
                    b.prof(daily(world.luts()), req_scale)
                        .cmp(&a.prof(daily(world.luts()), req_scale))
                })
                .then_with(|| a.yard_id.cmp(&b.yard_id))
        });

        if let Some(&yard) = cand_yards.first() {
            let (specs, shared_eid, _) =
                synthesize_regional_yard_specs_for_hull(world, yard, hc, None);
            let price = Milli(num(
                &ops(
                    &world.data_arc(),
                    json!({
                        "mode": "local_quote",
                        "estimated_cost_milli": specs.estimated_cost.raw(),
                        "uses_shared_tech": shared_eid.is_some(),
                    }),
                ),
                "price_milli",
            ));
            if price <= spendable {
                chosen_order = Some((yard.yard_id.clone(), hc, specs, shared_eid, price));
                break;
            }
        }
    }

    if let Some((yard_id, hc, specs, shared_eid, price)) = chosen_order {
        let yard_acc = RegionalShipyard::ledger_account_id(&yard_id);
        let job_id = world.ids.alloc("rjob");

        // 1. Customer (`LocalAdmin` or `NobleHouse`) pays full ship order price to `RegionalShipyard`.
        world.ledger.transfer(
            sponsor_acc,
            yard_acc.clone(),
            price,
            format!("地方舰队订造 {:?} ({job_id})", hc),
            None,
        )?;

        // 2. If using a shared tech/blueprint from another domestic creator, pay 4.0% statutory royalty!
        let mut royalty_paid = Milli::ZERO;
        if let Some(ref eid) = shared_eid {
            royalty_paid = settle_statutory_shared_tech_royalty(
                world,
                &polity_id,
                yard_acc.clone(),
                eid,
                price,
                &format!("rjob:{job_id}"),
            )?;
        }

        // 3. Yard immediately procures domestic materials & pays advance dockyard wages into local circulation.
        let net_after_royalty = (price - royalty_paid).max(Milli::ZERO);
        let est_cost = specs.estimated_cost.min(net_after_royalty);
        let wages =
            Milli((specs.labor_hours as i64) * num(&plan, "labor_wage_milli")).min(est_cost);
        let mat_cost = (est_cost - wages).max(Milli::ZERO);
        if mat_cost > Milli::ZERO {
            world.ledger.transfer(
                yard_acc.clone(),
                AccountId::DomesticCorpPool(polity_id.clone()),
                mat_cost,
                format!("地方船厂 {yard_id} 建造 {job_id} 材料采购"),
                None,
            )?;
        }
        if wages > Milli::ZERO {
            world.ledger.transfer(
                yard_acc,
                AccountId::Households(polity_id.clone()),
                wages,
                format!("地方船厂 {yard_id} 建造 {job_id} 船台人工"),
                None,
            )?;
        }

        let ship_name = format!("{ship_prefix}·{}号", current_ships + pending_jobs + 1);
        let total_labor = num(
            &ops(
                &world.data_arc(),
                json!({
                    "mode": "local_quote",
                    "labor_hours": specs.labor_hours,
                    "ship_build_time_scale_bp": labor_scale(world),
                }),
            ),
            "total_labor",
        ) as u32;
        if let Some(yard) = world.contracts.regional_shipyards.yards.get_mut(&yard_id) {
            yard.active_jobs.push(RegionalBuildJob {
                job_id: job_id.clone(),
                customer,
                hull_class: hc,
                yard_scale: hc.yard_scale(),
                ship_name: ship_name.clone(),
                specs,
                shared_tech_entry_id: shared_eid,
                price_paid: price,
                total_labor,
                completed_labor: 0,
                started_day: world.clock.day,
            });
        }
        let telem = world
            .contracts
            .regional_shipyards
            .local_military_by_planet
            .entry(planet_id.to_string())
            .or_insert_with(|| LocalMilitaryTelemetry {
                planet_id: planet_id.to_string(),
                ..Default::default()
            });
        telem.orders_placed_regional += 1;

        return Ok(Some(format!(
            "「{ship_name}」({hc:?}) 已在地方船厂 {yard_id} 下单铺设龙骨（合同额 {} Cr）",
            fmt_milli(price)
        )));
    }

    // Fallback Route B: No open domestic RegionalShipyard can build this hull -> order from Imperial Corp!
    if let RegionalBuildCustomer::NobleRetinue { house_id, .. } = customer {
        if polity_id == world.player_polity_id {
            let already_open = world
                .governance
                .active_house_deals
                .iter()
                .any(|d| d.house_id == house_id && d.is_arms_contraband);
            if !already_open {
                let h_name = world
                    .governance
                    .houses
                    .get(&house_id)
                    .map(|h| h.name.clone())
                    .or_else(|| world.galaxy.planets.get(planet_id).map(|p| p.name.clone()))
                    .unwrap_or_else(|| planet_id.to_string());
                let offer_price = Milli(num(&plan, "house_deal_price_milli"));
                let deal_id = world.ids.alloc("hdeal");
                world.governance.active_house_deals.push(HouseDealOffer {
                    id: deal_id,
                    house_id,
                    house_name: h_name.clone(),
                    planet_id: planet_id.to_string(),
                    is_arms_contraband: true,
                    ship_role: "贵族封臣舰队巡防舰采购".into(),
                    hull_class: HullClass::Corvette,
                    reward_trade: offer_price,
                    expires_day: world.clock.day + num(&plan, "house_deal_expire_days") as u64,
                });
                let telem = world
                    .contracts
                    .regional_shipyards
                    .local_military_by_planet
                    .entry(planet_id.to_string())
                    .or_insert_with(|| LocalMilitaryTelemetry {
                        planet_id: planet_id.to_string(),
                        ..Default::default()
                    });
                telem.orders_placed_imperial_corp += 1;
                return Ok(Some(format!(
                    "贵族「{h_name}」向帝国特许主船厂发出封臣护卫舰采购要约（{} Cr）",
                    fmt_milli(offer_price)
                )));
            }
        }
    }

    Ok(None)
}

fn build_yard_monthly_rd_ctx(
    world: &WorldV2,
    yid: &str,
) -> Option<(PolityId, String, AccountId, Option<AccountId>, Value)> {
    let yard_ref = world.contracts.regional_shipyards.yards.get(yid)?;
    if yard_ref.is_shutdown_by_crown {
        return None;
    }
    let pl = world.galaxy.planets.get(&yard_ref.planet_id)?;
    if pl.stage != ColonizationStage::Operational {
        return None;
    }
    let has_academy = pl
        .dev
        .buildings
        .contains(&PlanetBuildingKind::ResearchAcademy);
    let has_hitech = pl.dev.buildings.contains(&PlanetBuildingKind::HiTechFab);
    let has_foundry = pl.dev.buildings.contains(&PlanetBuildingKind::AlloyFoundry);
    let total_d: i64 = pl.dev.districts.values().map(|&c| c as i64).sum();
    let yard_acc = yard_ref.ledger_account();
    let sponsor =
        resolve_yard_sponsor_account(world, yid).filter(|acc| !matches!(acc, AccountId::Polity(_)));
    let ctx = json!({
        "mode": "monthly_rd",
        "max_yard_scale": yard_ref.max_yard_scale,
        "yard_balance_milli": world.ledger.balance(&yard_acc).raw(),
        "has_valid_sponsor": sponsor.is_some(),
        "sponsor_balance_milli": sponsor.as_ref().map(|acc| world.ledger.balance(acc).raw()),
        "slipway_bays": yard_ref.slipway_bays,
        "total_districts": total_d,
        "has_academy": has_academy,
        "has_hitech": has_hitech,
        "has_foundry": has_foundry,
        "cur_rd_progress_milli": yard_ref.rd_progress_milli,
        "local_tech_gen": yard_ref.local_tech_gen,
    });
    Some((
        yard_ref.polity_id.clone(),
        yard_ref.name_zh.clone(),
        yard_acc,
        sponsor,
        ctx,
    ))
}

/// Monthly R&D bench execution across all active (`!is_shutdown_by_crown`) `RegionalShipyard`s.
/// More active regional yards + stronger planetary industry/academies -> proportionally faster
/// empire-wide technological breakthroughs!
fn step_regional_yards_monthly_rd(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let rsy = config(world);
    let empire_gain_div = num(rsy, "rd_empire_gain_div") as u32;
    let empire_max = num(rsy, "empire_tech_max_bp") as u32;
    let mut notes = Vec::new();
    let yard_ids: Vec<String> = world
        .contracts
        .regional_shipyards
        .yards
        .keys()
        .cloned()
        .collect();
    let rd_tasks: Vec<(String, Value)> = yard_ids
        .iter()
        .filter_map(|yid| {
            let (_, _, _, _, ctx) = build_yard_monthly_rd_ctx(world, yid)?;
            Some((yid.clone(), ctx))
        })
        .collect();
    let pre_rd: BTreeMap<String, (Value, Value)> = if rd_tasks.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&rd_tasks, |(yid, ctx)| {
            let plan = ops(&data, ctx.clone());
            (yid.clone(), (ctx.clone(), plan))
        })
        .into_iter()
        .collect()
    } else {
        rd_tasks
            .into_iter()
            .map(|(yid, ctx)| {
                let plan = ops(&data, ctx.clone());
                (yid, (ctx, plan))
            })
            .collect()
    };

    let mut monthly_rd_by_polity: BTreeMap<PolityId, u32> = BTreeMap::new();

    for yid in yard_ids {
        let Some((yard_polity_id, yard_name_zh, yard_acc, sponsor, cur_ctx)) =
            build_yard_monthly_rd_ctx(world, &yid)
        else {
            continue;
        };
        let plan = match pre_rd.get(&yid) {
            Some((pre_ctx, pre_plan)) if pre_ctx == &cur_ctx => pre_plan.clone(),
            _ => ops(&data, cur_ctx),
        };
        if !flag(&plan, "funded") {
            continue;
        }
        let payer = if plan["payer"] == "yard" {
            yard_acc
        } else {
            sponsor.expect("valid yard sponsor")
        };
        let rd_fee = Milli(num(&plan, "rd_fee_milli"));
        world.ledger.transfer(
            payer,
            AccountId::Households(yard_polity_id.clone()),
            rd_fee,
            format!("地方船厂「{yard_name_zh}」舰艇设计室月度研发经费"),
            None,
        )?;

        // Deterministic pure-integer R&D points per month (`Milli`-scaled: 1_000 = 1.0 pt).
        let rd_bp_gain = num(&plan, "rd_bp_gain") as u32;
        *monthly_rd_by_polity
            .entry(yard_polity_id.clone())
            .or_insert(0) += rd_bp_gain;

        let trigger_breakthrough = flag(&plan, "trigger_breakthrough");
        let y = world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(&yid)
            .unwrap();
        y.rd_progress_milli = num(&plan, "next_progress_milli");
        y.rd_contribution_bp = y.rd_contribution_bp.saturating_add(rd_bp_gain);
        let target_hull = y.specialization.favored_hull_for_rd(y.max_yard_scale);
        if trigger_breakthrough {
            let Some(y_now) = world.contracts.regional_shipyards.yards.get(&yid).cloned() else {
                continue;
            };
            let (mut specs, _, _) =
                synthesize_static_regional_baseline_specs(world, &y_now, target_hull, None);
            let capped_gen = num(&plan, "capped_gen");
            let quality_bonus_bp = num(&plan, "quality_bonus_bp") as u32;
            synthesize(
                world,
                target_hull,
                &mut specs,
                json!({"mode":"breakthrough","mult_bp":plan["mult_bp"],"dv_mult_bp":plan["dv_mult_bp"]}),
            );

            let title = format!(
                "{}·第{}代{:?}专精型",
                y_now.name_zh, capped_gen, target_hull
            );
            let _ = register_regional_yard_innovation(
                world,
                &yid,
                target_hull,
                title.clone(),
                specs,
                quality_bonus_bp,
            )?;
            if y_now.polity_id == world.player_polity_id {
                notes.push(format!(
                    "【地方船厂研发突破】「{}」成功定型「{}」（享 15 个月首发独占，期满并入帝国 2A 共享技术池）",
                    y_now.name_zh, title
                ));
            }
        }
    }

    // Record monthly regional R&D velocity on each polity's sharing book & boost empire tech frontier!
    let all_pids: Vec<PolityId> = world.polities.keys().cloned().collect();
    for pid in all_pids {
        let month_bp = monthly_rd_by_polity.get(&pid).copied().unwrap_or(0);
        let sb = ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, &pid);
        sb.last_monthly_regional_rd_bp = month_bp;
        if month_bp > 0 {
            sb.empire_shared_tech_level_bp = sb
                .empire_shared_tech_level_bp
                .saturating_add(month_bp / empire_gain_div)
                .min(empire_max);
        }
    }

    Ok(notes)
}

/// Daily tick for `regional_shipyards`:
/// 1. Sync post-genesis Imperial Corp blueprints & certified components into `ImperialTechSharingBook`.
/// 2. Unlock & diffuse any `SharedTechEntry` whose `world.clock.day >= shared_unlock_day` (`450` days).
/// 3. Advance active `RegionalBuildJob`s across open `RegionalShipyard` slipways and commission completed
///    ships into `总督辖区防卫舰队` / `贵族封臣舰队` with 100% conserved `PlanetPopPool` cohorts!
pub fn step_regional_shipyards_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let mut notes = Vec::new();
    sync_corp_innovations_to_sharing_pool(world);
    notes.extend(diffuse_unlocked_shared_techs(world));

    let now_day = world.clock.day;
    let yard_ids: Vec<String> = world
        .contracts
        .regional_shipyards
        .yards
        .keys()
        .cloned()
        .collect();

    for yid in yard_ids {
        let completed_jobs: Vec<(PolityId, SystemId, String, RegionalBuildJob)> = {
            let Some(yard) = world.contracts.regional_shipyards.yards.get_mut(&yid) else {
                continue;
            };
            if yard.is_shutdown_by_crown || yard.active_jobs.is_empty() {
                continue;
            }
            let bays = yard.slipway_bays.max(1) as usize;
            let daily_small = yard.capacity(cfg, YardScale::Small);
            let daily_med = yard.capacity(cfg, YardScale::Medium);
            let daily_cap = yard.capacity(cfg, YardScale::Capital);
            for (idx, job) in yard.active_jobs.iter_mut().enumerate() {
                if idx >= bays {
                    break;
                }
                let rate = match job.yard_scale {
                    YardScale::Small => daily_small,
                    YardScale::Medium => daily_med,
                    YardScale::Capital => daily_cap,
                };
                job.completed_labor = job.completed_labor.saturating_add(rate);
            }

            let mut finished = Vec::new();
            let mut remaining = Vec::new();
            let pid = yard.polity_id.clone();
            let sys_id = yard.system_id.clone();
            let yname = yard.name_zh.clone();
            for job in yard.active_jobs.drain(..) {
                if job.completed_labor >= job.total_labor {
                    finished.push((pid.clone(), sys_id.clone(), yname.clone(), job));
                } else {
                    remaining.push(job);
                }
            }
            yard.active_jobs = remaining;
            finished
        };

        for (polity_id, yard_sys_id, yard_name, job) in completed_jobs {
            let ship_id = world.ids.alloc("shp");
            let (delivery_polity, owner, home_planet, fleet_id_opt) = match &job.customer {
                RegionalBuildCustomer::GovernorProvince { planet_id } => {
                    let live_pol = world
                        .galaxy
                        .planets
                        .get(planet_id)
                        .and_then(|p| p.owner_polity.clone())
                        .filter(|p| world.polities.contains_key(p))
                        .unwrap_or_else(|| polity_id.clone());
                    let fid = ensure_governor_provincial_fleet(world, &live_pol, planet_id);
                    (
                        live_pol.clone(),
                        OwnerId::Polity(live_pol),
                        planet_id.clone(),
                        fid,
                    )
                }
                RegionalBuildCustomer::NobleRetinue {
                    house_id,
                    planet_id,
                } => {
                    if let Some(live_pol) = world
                        .governance
                        .houses
                        .get(house_id)
                        .map(|h| h.polity_id.clone())
                        .filter(|p| world.polities.contains_key(p))
                    {
                        let fid = ensure_noble_retinue_fleet(world, &live_pol, house_id, planet_id);
                        (
                            live_pol,
                            OwnerId::NobleHouse(house_id.clone()),
                            planet_id.clone(),
                            fid,
                        )
                    } else {
                        let live_pol = world
                            .galaxy
                            .planets
                            .get(planet_id)
                            .and_then(|p| p.owner_polity.clone())
                            .filter(|p| world.polities.contains_key(p))
                            .unwrap_or_else(|| polity_id.clone());
                        let fid = ensure_governor_provincial_fleet(world, &live_pol, planet_id);
                        (
                            live_pol.clone(),
                            OwnerId::Polity(live_pol),
                            planet_id.clone(),
                            fid,
                        )
                    }
                }
            };
            let deploy_sys = world
                .galaxy
                .planets
                .get(&home_planet)
                .map(|p| p.system_id.clone())
                .unwrap_or(yard_sys_id);

            world.assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: job.ship_name.clone(),
                owner,
                blueprint_id: job
                    .shared_tech_entry_id
                    .clone()
                    .unwrap_or_else(|| format!("reg_std_{:?}", job.hull_class).to_lowercase()),
                hp_milli: job.specs.max_hp_milli,
                remaining_dv_milli: job.specs.delta_v_milli,
                specs: job.specs.clone(),
                crew_assigned: 0,
                training_bp: num(cfg, "target_training_bp") as _,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(deploy_sys),
                fleet_id: fleet_id_opt.clone(),
                damage_remainder: 0,
                age_months: 0,
                origin: Some(ShipOriginV2 {
                    hull_serial: format!("{yid}-{}", ship_id),
                    block_label: "Regional-Block".into(),
                    keel_laid_day: job.started_day,
                    commissioned_day: now_day,
                    yard_scale: job.yard_scale,
                    installed_components: Vec::new(),
                }),
            })?;

            if let Some(ref fid) = fleet_id_opt {
                if let Some(pol) = world.polities.get_mut(&delivery_polity) {
                    if let Some(fl) = pol.fleets.get_mut(fid) {
                        fl.ship_ids.push(ship_id.clone());
                    }
                }
                let _ = staff_local_fleet_from_planet_reserve(
                    world,
                    &delivery_polity,
                    &home_planet,
                    fid,
                )?;
            }

            if let Some(yard) = world.contracts.regional_shipyards.yards.get_mut(&yid) {
                yard.completed_deliveries += 1;
                *yard
                    .deliveries_this_month_by_scale
                    .entry(job.yard_scale)
                    .or_insert(0) += 1;
                yard.idle_months_by_scale.insert(job.yard_scale, 0);
                let cur = yard.prof(cfg, job.yard_scale);
                let gain = gain(cfg, job.yard_scale, "regional_local");
                yard.proficiency_bp_by_scale.insert(
                    job.yard_scale,
                    (cur + gain).min(num(cfg, "max_proficiency_bp") as u32),
                );
            }

            if delivery_polity == world.player_polity_id || polity_id == world.player_polity_id {
                notes.push(format!(
                    "地方船厂「{yard_name}」竣工交付地方舰艇「{}」({:?})",
                    job.ship_name, job.hull_class
                ));
            }
        }
    }

    Ok(notes)
}

fn polity_has_prunable_shared_entries_with_open_tenders(
    world: &WorldV2,
    polity_id: &str,
    now_day: u64,
    keep: usize,
) -> bool {
    let Some(sb) = world
        .contracts
        .regional_shipyards
        .tech_sharing_by_polity
        .get(polity_id)
    else {
        return false;
    };
    if sb.entries.len() <= keep.max(2) {
        return false;
    }
    let has_open_tender = world.contracts.tenders.values().any(|t| {
        t.buyer_polity == polity_id && matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted)
    });
    if !has_open_tender {
        return false;
    }
    let mut counts: BTreeMap<(&str, HullClass), usize> = BTreeMap::new();
    for entry in sb.entries.values() {
        if !entry.unlocked_diffused || !entry.is_unlocked_at(now_day) {
            continue;
        }
        let (Some(ref yid), Some(hc)) = (&entry.creator_yard_id, entry.hull_class) else {
            continue;
        };
        let cnt = counts.entry((yid.as_str(), hc)).or_insert(0);
        *cnt += 1;
        if *cnt > keep {
            return true;
        }
    }
    false
}

/// Monthly settlement for `regional_shipyards`:
/// 1. Autonomous Governor & Noble troop/marine/crew drafting (`PlanetPopPool` conserved 100%).
/// 2. Founding & drydock scale upgrades (`Small -> Medium -> Capital`) of `RegionalShipyard`s.
/// 3. Regional R&D benches & `2A` `ImperialTechSharingBook` breakthroughs.
/// 4. Autonomous Provincial Defense Fleet & Noble Retinue Fleet ship orders.
/// 5. Proficiency sharpening vs idle decay (`Imperial Shipyard Atrophy` / `帝国船厂退化`) & shutdown grievance pressure.
pub fn settle_regional_shipyards_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let luts = world.runtime_luts.clone().expect("bound yard runtime");
    let cfg = daily(&luts);
    let mut notes = Vec::new();
    init_regional_shipyards_genesis(world);

    let planet_ids: Vec<PlanetId> = world.galaxy.planets.keys().cloned().collect();
    let delegated_planet_ids: Vec<PlanetId> = planet_ids
        .iter()
        .filter(|pl_id| {
            matches!(
                world.governance.planets.get(*pl_id).map(|r| &r.governance),
                Some(PlanetGovernance::AppointedGov { .. } | PlanetGovernance::FeudalFief { .. })
            )
        })
        .cloned()
        .collect();

    // 1. Autonomous soldier/crew training & RegionalShipyard founding on eligible delegated planets.
    //    Fused parallel pre-evaluation of both troop-drafting and shipyard-founding Lua policies!
    enum Step1LuaTask {
        Troop(PlanetId, Value),
        Found(PlanetId, Value),
    }
    let mut step1_tasks: Vec<Step1LuaTask> = Vec::with_capacity(delegated_planet_ids.len() * 2);
    for pl_id in &delegated_planet_ids {
        if let Some((_, _, _, _, ctx)) = build_troop_draft_ctx(world, pl_id) {
            step1_tasks.push(Step1LuaTask::Troop(pl_id.clone(), ctx));
        }
        if let Some(ctx) = build_yard_founding_ctx(world, pl_id) {
            step1_tasks.push(Step1LuaTask::Found(pl_id.clone(), ctx));
        }
    }
    let mut pre_troop: BTreeMap<PlanetId, (Value, Value)> = BTreeMap::new();
    let mut pre_found: BTreeMap<PlanetId, (Value, Value)> = BTreeMap::new();
    if step1_tasks.len() >= 2 {
        let eval_outs: Vec<Value> = crate::v2::daily_pool::daily_par_map(&step1_tasks, |task| {
            let ctx = match task {
                Step1LuaTask::Troop(_, ctx) | Step1LuaTask::Found(_, ctx) => ctx,
            };
            ops(&data, ctx.clone())
        });
        for (task, out) in step1_tasks.into_iter().zip(eval_outs) {
            match task {
                Step1LuaTask::Troop(pl_id, ctx) => {
                    pre_troop.insert(pl_id, (ctx, out));
                }
                Step1LuaTask::Found(pl_id, ctx) => {
                    pre_found.insert(pl_id, (ctx, out));
                }
            }
        }
    }
    let mut dirty_rfq_polities: BTreeSet<PolityId> = BTreeSet::new();
    for pl_id in &delegated_planet_ids {
        let _ = run_autonomous_planet_troop_and_crew_training_with_pre(
            world,
            pl_id,
            pre_troop.get(pl_id),
        )?;
        if let Some(new_yid) =
            try_found_regional_shipyard_inner(world, pl_id, pre_found.get(pl_id), true)?
        {
            if let Some(y) = world.contracts.regional_shipyards.yards.get(&new_yid) {
                dirty_rfq_polities.insert(y.polity_id.clone());
                if y.polity_id == world.player_polity_id {
                    notes.push(format!(
                        "【地方舰船公司创立】{} 工业达标，{}投资成立「{}」（初始船台：{}，专精：{}）",
                        pl_id,
                        y.sponsor_kind.label_zh(),
                        y.name_zh,
                        y.max_yard_scale.label_zh(),
                        y.specialization.label_zh()
                    ));
                }
            }
        }
    }

    // 2. Drydock scale upgrades (`Small -> Medium -> Capital`) & ongoing shutdown grievance pressure.
    let yard_ids: Vec<String> = world
        .contracts
        .regional_shipyards
        .yards
        .keys()
        .cloned()
        .collect();
    let upgrade_tasks: Vec<(String, Value)> = yard_ids
        .iter()
        .filter_map(|yid| Some((yid.clone(), build_yard_upgrade_ctx(world, yid)?)))
        .collect();
    let pre_upgrades: BTreeMap<String, (Value, Value)> = if upgrade_tasks.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&upgrade_tasks, |(yid, ctx)| {
            (yid.clone(), (ctx.clone(), ops(&data, ctx.clone())))
        })
        .into_iter()
        .collect()
    } else {
        BTreeMap::new()
    };
    for yid in &yard_ids {
        if let Some(up_msg) =
            try_upgrade_regional_shipyard_with_pre(world, yid, pre_upgrades.get(yid), true)?
        {
            if let Some(y) = world.contracts.regional_shipyards.yards.get(yid) {
                dirty_rfq_polities.insert(y.polity_id.clone());
                if y.polity_id == world.player_polity_id {
                    notes.push(format!("【地方船厂扩建】{up_msg}"));
                }
            }
        }

        // Ongoing grievance & unrest pressure while a Governor's shipyard remains forcibly shut down by Crown!
        let shutdown_gov_planet = world
            .contracts
            .regional_shipyards
            .yards
            .get(yid)
            .filter(|y| {
                y.is_shutdown_by_crown && y.sponsor_kind == RegionalYardSponsorKind::Governor
            })
            .map(|y| (y.planet_id.clone(), y.sponsor_gov_id.clone()));
        if let Some((pl_id, gov_id_opt)) = shutdown_gov_planet {
            shock(world, &pl_id, gov_id_opt.as_deref(), "monthly");
        }
    }

    // Coalesce deferred Step 1/2 RFQ refreshes: only flush before `prune_superseded_shared_tech_entries`
    // for the rare polity that BOTH founded/upgraded a yard AND has prunable shared-tech buckets with
    // open tenders; otherwise the unconditional end-of-month parallel refresh handles everything once!
    if !dirty_rfq_polities.is_empty() {
        let keep = num(cfg, "prune_keep_top_per_hull") as usize;
        let now_day = world.clock.day;
        let pre_prune_refresh: Vec<PolityId> = dirty_rfq_polities
            .into_iter()
            .filter(|pid| {
                polity_has_prunable_shared_entries_with_open_tenders(world, pid, now_day, keep)
            })
            .collect();
        if !pre_prune_refresh.is_empty() {
            refresh_all_open_rfq_regional_anchors_parallel(world, &pre_prune_refresh);
        }
    }

    // 3. Monthly Regional R&D benches + prune superseded unlocked SharedTechEntry records.
    notes.extend(step_regional_yards_monthly_rd(world)?);
    let polity_ids: Vec<PolityId> = world
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid.as_str()))
        .cloned()
        .collect();
    for pid in &polity_ids {
        prune_superseded_shared_tech_entries(world, pid);
    }

    // 4. Autonomous local fleet ship orders & crew/marine embarkation (fast-skip non-delegated planets).
    let order_tasks: Vec<(PlanetId, Value)> = planet_ids
        .iter()
        .filter(|pl_id| {
            matches!(
                world.governance.planets.get(*pl_id).map(|r| &r.governance),
                Some(PlanetGovernance::AppointedGov { .. } | PlanetGovernance::FeudalFief { .. })
            )
        })
        .filter_map(|pl_id| Some((pl_id.clone(), build_autonomous_order_plan_ctx(world, pl_id)?)))
        .collect();
    let pre_orders: BTreeMap<PlanetId, (Value, Value)> = if order_tasks.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&order_tasks, |(pl_id, ctx)| {
            (pl_id.clone(), (ctx.clone(), ops(&data, ctx.clone())))
        })
        .into_iter()
        .collect()
    } else {
        BTreeMap::new()
    };
    for pl_id in &planet_ids {
        let is_delegated = matches!(
            world.governance.planets.get(pl_id).map(|r| &r.governance),
            Some(PlanetGovernance::AppointedGov { .. } | PlanetGovernance::FeudalFief { .. })
        );
        if !is_delegated {
            continue;
        }
        if let Some(order_note) =
            try_place_autonomous_local_fleet_order_with_pre(world, pl_id, pre_orders.get(pl_id))?
        {
            let is_player = world.galaxy.planets.get(pl_id).is_some_and(|p| {
                p.owner_polity.as_deref() == Some(world.player_polity_id.as_str())
            });
            if is_player {
                notes.push(order_note);
            }
        }
    }

    // 4b. Monthly friendly-port crew staffing + deterministic AI idle fleet consolidation
    //     (eliminates 50+ unmerged single-ship fleets & ready=0 bottlenecks while conserving all cohorts!).
    let _ = staff_undercrewed_ai_fleets_in_friendly_ports_month(world)?;
    let _ = consolidate_ai_idle_fleets_month(world);

    // 5. Update Imperial Corp & Regional Shipyard proficiency / idle atrophy (`帝国船厂退化`).
    for pid in &polity_ids {
        world
            .contracts
            .regional_shipyards
            .imperial_health_by_polity
            .entry(pid.clone())
            .or_insert_with(|| ImperialShipyardHealth::new(cfg));
    }
    let imp_tasks: Vec<(PolityId, Value)> = polity_ids
        .iter()
        .map(|pid| {
            let active_corp_scales: BTreeSet<YardScale> = world
                .corps
                .values()
                .filter(|c| &c.host_polity_id == pid)
                .flat_map(|c| {
                    c.shipyard_jobs
                        .iter()
                        .map(|j| j.yard_scale.unwrap_or(YardScale::Small))
                })
                .collect();
            let health = &world.contracts.regional_shipyards.imperial_health_by_polity[pid];
            let scales: Vec<_> = YardScale::ALL
                .into_iter()
                .map(|s| {
                    json!({
                        "scale": s,
                        "prof_bp": health.prof(cfg, s),
                        "idle_months": health.idle_months_by_scale.get(&s),
                        "deliveries": health.deliveries_this_month_by_scale.get(&s),
                        "is_active": active_corp_scales.contains(&s),
                    })
                })
                .collect();
            (
                pid.clone(),
                json!({
                    "mode": "proficiency_and_atrophy",
                    "target": "imperial",
                    "scales": scales,
                    "lost_main_contracts": health.main_fleet_contracts_lost_to_regional,
                }),
            )
        })
        .collect();
    let imp_outs: Vec<(PolityId, Value)> = if imp_tasks.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&imp_tasks, |(pid, ctx)| {
            (pid.clone(), ops(&data, ctx.clone()))
        })
    } else {
        imp_tasks
            .into_iter()
            .map(|(pid, ctx)| (pid, ops(&data, ctx)))
            .collect()
    };
    for (pid, out) in imp_outs {
        let health = world
            .contracts
            .regional_shipyards
            .imperial_health_by_polity
            .get_mut(&pid)
            .expect("initialized above");
        let prev_stage = health.atrophy_stage;
        for row in out["scales"].as_array().unwrap() {
            let s: YardScale = serde_json::from_value(row["scale"].clone()).unwrap();
            health
                .proficiency_bp_by_scale
                .insert(s, num(row, "next_prof_bp") as u32);
            health
                .idle_months_by_scale
                .insert(s, num(row, "next_idle_months") as _);
            health.deliveries_this_month_by_scale.insert(s, 0);
        }
        health.atrophy_stage = serde_json::from_value(out["atrophy_stage"].clone()).unwrap();
        if pid == world.player_polity_id
            && health.atrophy_stage != prev_stage
            && matches!(
                health.atrophy_stage,
                ImperialAtrophyStage::Atrophied | ImperialAtrophyStage::HollowedOut
            )
        {
            notes.push(format!(
                "【{}】{}",
                health.atrophy_stage.label_zh(),
                health.atrophy_stage.warning_zh()
            ));
        }
    }

    // Gentle idle decay on Regional Shipyards too (sharpening active tier specialization!).
    let reg_atrophy_tasks: Vec<(String, Value)> = world
        .contracts
        .regional_shipyards
        .yards
        .iter()
        .map(|(yid, yard)| {
            let active_scales: BTreeSet<YardScale> =
                yard.active_jobs.iter().map(|j| j.yard_scale).collect();
            let scales: Vec<_> = YardScale::ALL
                .into_iter()
                .filter(|&s| yard_scale_allows(yard.max_yard_scale, s))
                .map(|s| {
                    json!({
                        "scale": s,
                        "prof_bp": yard.prof(cfg, s),
                        "idle_months": yard.idle_months_by_scale.get(&s),
                        "deliveries": yard.deliveries_this_month_by_scale.get(&s),
                        "is_active": active_scales.contains(&s),
                    })
                })
                .collect();
            (
                yid.clone(),
                json!({
                    "mode": "proficiency_and_atrophy",
                    "target": "regional",
                    "scales": scales,
                    "is_shutdown": yard.is_shutdown_by_crown,
                }),
            )
        })
        .collect();
    let reg_atrophy_outs: Vec<(String, Value)> = if reg_atrophy_tasks.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&reg_atrophy_tasks, |(yid, ctx)| {
            (yid.clone(), ops(&data, ctx.clone()))
        })
    } else {
        reg_atrophy_tasks
            .into_iter()
            .map(|(yid, ctx)| (yid, ops(&data, ctx)))
            .collect()
    };
    for (yid, out) in reg_atrophy_outs {
        if let Some(yard) = world.contracts.regional_shipyards.yards.get_mut(&yid) {
            for row in out["scales"].as_array().unwrap() {
                let s: YardScale = serde_json::from_value(row["scale"].clone()).unwrap();
                yard.proficiency_bp_by_scale
                    .insert(s, num(row, "next_prof_bp") as u32);
                yard.idle_months_by_scale
                    .insert(s, num(row, "next_idle_months") as _);
                yard.deliveries_this_month_by_scale.insert(s, 0);
            }
        }
    }

    refresh_all_open_rfq_regional_anchors_parallel(world, &polity_ids);

    Ok(notes)
}

// ============================= 7. Zero-Leakage Projection (`SeatView`) =============================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewImperialShipyardHealth {
    pub small_proficiency_bp: u32,
    pub medium_proficiency_bp: u32,
    pub capital_proficiency_bp: u32,
    pub idle_months_small: u16,
    pub idle_months_medium: u16,
    pub idle_months_capital: u16,
    pub atrophy_stage: String,
    pub atrophy_label_zh: String,
    pub atrophy_warning_zh: String,
    pub contracts_won_by_imperial: u32,
    pub contracts_won_by_regional: u32,
    pub main_fleet_contracts_lost_to_regional: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRegionalBuildJob {
    pub job_id: String,
    pub ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub progress_bp: u32,
    pub price_paid: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRegionalShipyard {
    pub yard_id: String,
    pub name_zh: String,
    pub planet_id: PlanetId,
    pub planet_name: String,
    pub system_id: SystemId,
    pub polity_id: PolityId,
    pub sponsor_kind: String,
    pub sponsor_label_zh: String,
    pub max_yard_scale: YardScale,
    pub max_yard_scale_label_zh: String,
    pub slipway_bays: u8,
    pub active_job_count: u32,
    pub completed_deliveries: u32,
    pub small_proficiency_bp: u32,
    pub medium_proficiency_bp: u32,
    pub capital_proficiency_bp: u32,
    pub specialization: String,
    pub specialization_label_zh: String,
    pub is_shutdown_by_crown: bool,
    pub can_lord_toggle_shutdown: bool,
    pub shutdown_block_reason_zh: Option<String>,
    /// Visible ONLY to Lord seat (`None` for Corp seat).
    pub shutdown_grievance_bp: Option<u16>,
    pub working_capital: Milli,
    pub rd_contribution_bp: u32,
    pub innovations_count: u32,
    pub local_tech_gen: u16,
    pub royalties_earned: Milli,
    pub royalties_paid: Milli,
    pub active_jobs: Vec<ViewRegionalBuildJob>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlanetLocalForce {
    pub planet_id: PlanetId,
    pub planet_name: String,
    pub sponsor_kind: String,
    pub sponsor_label_zh: String,
    pub fleet_id: Option<String>,
    pub fleet_name: String,
    pub ship_count: u32,
    pub embarked_crew_persons: i64,
    pub embarked_marine_persons: i64,
    /// Visible ONLY to Lord seat (`None` for Corp seat).
    pub local_trained_reserve_persons: Option<i64>,
    /// Visible ONLY to Lord seat (`None` for Corp seat).
    pub local_training_persons: Option<i64>,
    pub orders_placed_regional: u32,
    pub orders_placed_imperial_corp: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSharedTechEntry {
    pub entry_id: String,
    pub title_zh: String,
    pub kind_label_zh: String,
    pub creator_label_zh: String,
    pub is_imperial_corp_creator: bool,
    pub hull_class: Option<HullClass>,
    pub yard_scale: Option<YardScale>,
    pub diffused_corp_blueprint_id: Option<String>,
    pub frontier_label_zh: String,
    pub tech_gen: u16,
    pub quality_bonus_bp: u32,
    pub created_day: u64,
    pub shared_unlock_day: u64,
    pub days_until_shared: u64,
    pub is_unlocked: bool,
    pub royalty_bp: u32,
    pub times_licensed_builds: u32,
    pub cumulative_royalties_paid: Milli,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewImperialTechSharing {
    pub exclusivity_window_days: u64,
    pub statutory_royalty_bp: u32,
    pub empire_shared_tech_level_bp: u32,
    pub monthly_regional_rd_output_bp: u32,
    pub total_shared_entries: u32,
    pub unlocked_shared_entries: u32,
    pub exclusive_window_entries: u32,
    pub cumulative_royalties_to_imperial_corp: Milli,
    pub cumulative_royalties_to_regional_yards: Milli,
    pub entries: Vec<ViewSharedTechEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRfqCompetitorLine {
    pub tender_id: String,
    pub title: String,
    pub hull_class: HullClass,
    pub required_scale: YardScale,
    pub imperial_preference_bp: u32,
    pub imperial_proficiency_bp: u32,
    pub imperial_unit_price: Option<Milli>,
    pub imperial_award_score_bp: i64,
    pub top_regional_yard_id: Option<String>,
    pub top_regional_yard_name_zh: Option<String>,
    pub top_regional_unit_price: Option<Milli>,
    pub top_regional_proficiency_bp: Option<u32>,
    pub top_regional_award_score_bp: i64,
    pub recommended_winner_label_zh: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRegionalShipyardsBook {
    pub polity_id: String,
    pub imperial_yard_preference_bp: u32,
    pub active_regional_yard_count: u32,
    pub shutdown_regional_yard_count: u32,
    pub total_regional_slipway_bays: u32,
    pub imperial_health: ViewImperialShipyardHealth,
    pub yards: Vec<ViewRegionalShipyard>,
    pub local_forces: Vec<ViewPlanetLocalForce>,
    pub tech_sharing: ViewImperialTechSharing,
    pub rfq_competitions: Vec<ViewRfqCompetitorLine>,
}

pub fn project_regional_shipyards_book(world: &WorldV2, seat: &Seat) -> ViewRegionalShipyardsBook {
    let (polity_id, is_lord) = match seat {
        Seat::Lord { polity_id } => (polity_id.clone(), true),
        Seat::Corp { corp_id } => {
            let pid = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .unwrap_or_else(|| world.player_polity_id.clone());
            (pid, false)
        }
        Seat::System => (world.player_polity_id.clone(), false),
    };

    let pref_bp = polity_imperial_yard_preference_bp(world, &polity_id);
    let now_day = world.clock.day;
    let book = &world.contracts.regional_shipyards;

    let cfg = daily(world.luts());
    let h = book
        .imperial_health_by_polity
        .get(&polity_id)
        .cloned()
        .unwrap_or_else(|| ImperialShipyardHealth::new(cfg));
    let imperial_health = ViewImperialShipyardHealth {
        small_proficiency_bp: h.prof(cfg, YardScale::Small),
        medium_proficiency_bp: h.prof(cfg, YardScale::Medium),
        capital_proficiency_bp: h.prof(cfg, YardScale::Capital),
        idle_months_small: h
            .idle_months_by_scale
            .get(&YardScale::Small)
            .copied()
            .unwrap_or(0),
        idle_months_medium: h
            .idle_months_by_scale
            .get(&YardScale::Medium)
            .copied()
            .unwrap_or(0),
        idle_months_capital: h
            .idle_months_by_scale
            .get(&YardScale::Capital)
            .copied()
            .unwrap_or(0),
        atrophy_stage: h.atrophy_stage.as_str().to_string(),
        atrophy_label_zh: h.atrophy_stage.label_zh().to_string(),
        atrophy_warning_zh: h.atrophy_stage.warning_zh().to_string(),
        contracts_won_by_imperial: h.contracts_won_by_imperial,
        contracts_won_by_regional: h.contracts_won_by_regional,
        main_fleet_contracts_lost_to_regional: h.main_fleet_contracts_lost_to_regional,
    };

    let mut active_cnt = 0u32;
    let mut shutdown_cnt = 0u32;
    let mut total_bays = 0u32;
    let mut yards = Vec::new();

    for y in book.yards.values().filter(|y| y.polity_id == polity_id) {
        if y.is_shutdown_by_crown {
            shutdown_cnt += 1;
        } else {
            active_cnt += 1;
            total_bays += y.slipway_bays as u32;
        }
        let planet_name = world
            .galaxy
            .planets
            .get(&y.planet_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| y.planet_id.clone());
        let is_gov_now = world
            .governance
            .planets
            .get(&y.planet_id)
            .is_some_and(|r| matches!(r.governance, PlanetGovernance::AppointedGov { .. }));
        let can_toggle = is_lord && is_gov_now;
        let block_reason = if !is_lord {
            None
        } else if !is_gov_now {
            Some("《封建特许状》保护世袭贵族船厂，皇权不可无代价关停".into())
        } else {
            None
        };
        let grievance = if is_lord {
            Some(
                book.governor_yard_shutdown_grievance_bp
                    .get(&y.planet_id)
                    .copied()
                    .unwrap_or(0),
            )
        } else {
            None
        };
        let jobs = y
            .active_jobs
            .iter()
            .map(|j| ViewRegionalBuildJob {
                job_id: j.job_id.clone(),
                ship_name: j.ship_name.clone(),
                hull_class: j.hull_class,
                yard_scale: j.yard_scale,
                progress_bp: ((j.completed_labor as u64 * 10_000) / (j.total_labor.max(1) as u64))
                    .min(10_000) as u32,
                price_paid: j.price_paid,
            })
            .collect();

        yards.push(ViewRegionalShipyard {
            yard_id: y.yard_id.clone(),
            name_zh: y.name_zh.clone(),
            planet_id: y.planet_id.clone(),
            planet_name,
            system_id: y.system_id.clone(),
            polity_id: y.polity_id.clone(),
            sponsor_kind: y.sponsor_kind.as_str().to_string(),
            sponsor_label_zh: y.sponsor_kind.label_zh().to_string(),
            max_yard_scale: y.max_yard_scale,
            max_yard_scale_label_zh: y.max_yard_scale.label_zh().to_string(),
            slipway_bays: y.slipway_bays,
            active_job_count: y.active_jobs.len() as u32,
            completed_deliveries: y.completed_deliveries,
            small_proficiency_bp: y.prof(cfg, YardScale::Small),
            medium_proficiency_bp: y.prof(cfg, YardScale::Medium),
            capital_proficiency_bp: y.prof(cfg, YardScale::Capital),
            specialization: y.specialization.as_str().to_string(),
            specialization_label_zh: y.specialization.label_zh().to_string(),
            is_shutdown_by_crown: y.is_shutdown_by_crown,
            can_lord_toggle_shutdown: can_toggle,
            shutdown_block_reason_zh: block_reason,
            shutdown_grievance_bp: grievance,
            working_capital: world.ledger.balance(&y.ledger_account()),
            rd_contribution_bp: y.rd_contribution_bp,
            innovations_count: y.innovations_count,
            local_tech_gen: y.local_tech_gen,
            royalties_earned: y.royalties_earned,
            royalties_paid: y.royalties_paid,
            active_jobs: jobs,
        });
    }

    let mut local_forces = Vec::new();
    for (pl_id, rec) in &world.governance.planets {
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity_id.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let (sp_kind, sp_label, fid_opt, default_fname) = match &rec.governance {
            PlanetGovernance::AppointedGov { .. } => (
                "governor",
                "总督辖区防卫舰队",
                book.provincial_fleets_by_planet.get(pl_id).cloned(),
                format!("{}·总督辖区防卫舰队", pl.name),
            ),
            PlanetGovernance::FeudalFief { house_id, .. } => {
                let h_opt = world.governance.houses.get(house_id);
                (
                    "noble_house",
                    "贵族封臣舰队",
                    h_opt.and_then(|h| h.fleet_id.clone()),
                    format!(
                        "{}·贵族封臣舰队",
                        h_opt.map(|h| h.name.as_str()).unwrap_or(pl.name.as_str())
                    ),
                )
            }
            _ => continue,
        };

        let (fname, ship_ids) = fid_opt
            .as_ref()
            .and_then(|fid| world.polities.get(&polity_id)?.fleets.get(fid))
            .map(|f| (f.name.clone(), f.ship_ids.clone()))
            .unwrap_or((default_fname, Vec::new()));

        let mut embarked_crew = 0_i64;
        let mut embarked_marines = 0_i64;
        for sid in &ship_ids {
            if let Some(cs) = world.assets.ship_cohorts.get(sid) {
                for c in cs {
                    match c.role {
                        ShipCohortRole::NavalCrew => embarked_crew += c.persons,
                        ShipCohortRole::Marine => embarked_marines += c.persons,
                        _ => {}
                    }
                }
            } else if let Some(s) = world.assets.ships.get(sid) {
                embarked_crew += s.crew_assigned as i64;
            }
        }

        let (res_opt, trn_opt) = if is_lord {
            let pool = world
                .polities
                .get(&polity_id)
                .and_then(|p| p.pop_pools.get(pl_id));
            (
                Some(pool.map(|p| p.naval_reserve_persons).unwrap_or(0)),
                Some(pool.map(|p| p.training_persons).unwrap_or(0)),
            )
        } else {
            (None, None)
        };
        let telem = book.local_military_by_planet.get(pl_id);
        local_forces.push(ViewPlanetLocalForce {
            planet_id: pl_id.clone(),
            planet_name: pl.name.clone(),
            sponsor_kind: sp_kind.to_string(),
            sponsor_label_zh: sp_label.to_string(),
            fleet_id: fid_opt,
            fleet_name: fname,
            ship_count: ship_ids.len() as u32,
            embarked_crew_persons: embarked_crew,
            embarked_marine_persons: embarked_marines,
            local_trained_reserve_persons: res_opt,
            local_training_persons: trn_opt,
            orders_placed_regional: telem.map(|t| t.orders_placed_regional).unwrap_or(0),
            orders_placed_imperial_corp: telem.map(|t| t.orders_placed_imperial_corp).unwrap_or(0),
        });
    }

    let tech_sharing = if let Some(sb) = book.tech_sharing_by_polity.get(&polity_id) {
        let mut unlocked_cnt = 0u32;
        let mut excl_cnt = 0u32;
        let mut entries_view: Vec<ViewSharedTechEntry> = sb
            .entries
            .values()
            .map(|e| {
                let is_unlocked = e.is_unlocked_at(now_day);
                if is_unlocked {
                    unlocked_cnt += 1;
                } else {
                    excl_cnt += 1;
                }
                ViewSharedTechEntry {
                    entry_id: e.entry_id.clone(),
                    title_zh: e.title_zh.clone(),
                    kind_label_zh: e.kind.label_zh().to_string(),
                    creator_label_zh: e.creator_label_zh.clone(),
                    is_imperial_corp_creator: e.creator_yard_id.is_none(),
                    hull_class: e.hull_class,
                    yard_scale: e.yard_scale,
                    diffused_corp_blueprint_id: e.diffused_corp_blueprint_id.clone(),
                    frontier_label_zh: e.frontier.label_with_data(world.data()).to_string(),
                    tech_gen: e.tech_gen,
                    quality_bonus_bp: e.quality_bonus_bp,
                    created_day: e.created_day,
                    shared_unlock_day: e.shared_unlock_day,
                    days_until_shared: e.shared_unlock_day.saturating_sub(now_day),
                    is_unlocked,
                    royalty_bp: e.royalty_bp,
                    times_licensed_builds: e.times_licensed_builds,
                    cumulative_royalties_paid: e.cumulative_royalties_paid,
                }
            })
            .collect();
        entries_view.sort_by(|a, b| {
            b.created_day
                .cmp(&a.created_day)
                .then_with(|| a.entry_id.cmp(&b.entry_id))
        });

        ViewImperialTechSharing {
            exclusivity_window_days: num(cfg, "shared_exclusivity_days") as u64,
            statutory_royalty_bp: num(cfg, "statutory_tech_royalty_bp") as u32,
            empire_shared_tech_level_bp: sb.empire_shared_tech_level_bp.max(10_000),
            monthly_regional_rd_output_bp: sb.last_monthly_regional_rd_bp,
            total_shared_entries: entries_view.len() as u32,
            unlocked_shared_entries: unlocked_cnt,
            exclusive_window_entries: excl_cnt,
            cumulative_royalties_to_imperial_corp: sb.cumulative_royalties_to_imperial_corp,
            cumulative_royalties_to_regional_yards: sb.cumulative_royalties_to_regional_yards,
            entries: entries_view,
        }
    } else {
        ViewImperialTechSharing {
            exclusivity_window_days: num(cfg, "shared_exclusivity_days") as u64,
            statutory_royalty_bp: num(cfg, "statutory_tech_royalty_bp") as u32,
            empire_shared_tech_level_bp: 10_000,
            ..Default::default()
        }
    };

    let mut rfq_competitions = Vec::new();
    for t in world.contracts.tenders.values() {
        if t.buyer_polity != polity_id
            || !matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted)
        {
            continue;
        }
        if let Ok(board) = evaluate_rfq_competitive_bids(world, &t.id) {
            let top_reg = board.regional_bids.first();
            let rec_label = if board.recommended_winner_is_imperial_corp {
                "帝国特许主船厂胜出".to_string()
            } else if let Some(rb) = top_reg {
                format!("地方船厂「{}」胜出", rb.yard_name_zh)
            } else {
                "暂无合规报价".to_string()
            };
            rfq_competitions.push(ViewRfqCompetitorLine {
                tender_id: t.id.clone(),
                title: t.title.clone(),
                hull_class: t.spec.hull_class,
                required_scale: board.required_scale,
                imperial_preference_bp: board.imperial_yard_preference_bp,
                imperial_proficiency_bp: board.imperial_proficiency_bp,
                imperial_unit_price: board.imperial_unit_price,
                imperial_award_score_bp: board.imperial_award_score_bp.clamp(0, i64::MAX as i128)
                    as i64,
                top_regional_yard_id: top_reg.map(|r| r.yard_id.clone()),
                top_regional_yard_name_zh: top_reg.map(|r| r.yard_name_zh.clone()),
                top_regional_unit_price: top_reg.map(|r| r.unit_price),
                top_regional_proficiency_bp: top_reg.map(|r| r.proficiency_bp),
                top_regional_award_score_bp: top_reg
                    .map(|r| r.award_score_bp.clamp(0, i64::MAX as i128) as i64)
                    .unwrap_or(0),
                recommended_winner_label_zh: rec_label,
            });
        }
    }

    ViewRegionalShipyardsBook {
        polity_id,
        imperial_yard_preference_bp: pref_bp,
        active_regional_yard_count: active_cnt,
        shutdown_regional_yard_count: shutdown_cnt,
        total_regional_slipway_bays: total_bays,
        imperial_health,
        yards,
        local_forces,
        tech_sharing,
        rfq_competitions,
    }
}

// ============================= 8. Unit & Integration Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::contracts::{publish_rfq, submit_rfq_quote};
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::governance::{appoint_governor, enfeoff_noble};
    use crate::v2::types::{
        CommandEnvelope, GalaxySpec, PlanetDistrictKind, PlanetPopPool, SeatCommand, V2RulesConfig,
    };

    fn make_p4b_world(seed: &str) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.to_string(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            "p4b_test_room".into(),
            &spec,
            "星穹神圣皇朝".into(),
            "皇家特许总装集团".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2")
    }

    /// Helper: operationalize an uninhabited/unowned non-capital planet for `polity_id` with
    /// real districts/buildings, conserved `PlanetPopPool`, and internal treasury funding (`Polity -> sponsor`)
    /// so `world.ledger.verify_invariants()` and `verify_all_ship_cohorts_conserved` stay 100% exact!
    fn setup_industrial_delegated_planet(
        world: &mut WorldV2,
        polity_id: &str,
        pick_index: usize,
        as_noble: bool,
        districts_count: u16,
        grant_cr: i64,
    ) -> PlanetId {
        let cap_pid = world.polities[polity_id].capital_planet_id.clone();
        let candidate_planets: Vec<PlanetId> = world
            .galaxy
            .planets
            .values()
            .filter(|p| p.id != cap_pid && p.owner_polity.is_none())
            .map(|p| p.id.clone())
            .collect();
        let planet_id = candidate_planets[pick_index % candidate_planets.len()].clone();
        let sys_id = world.galaxy.planets[&planet_id].system_id.clone();

        if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
            sys.owner_polity = Some(polity_id.to_string());
            sys.surveyed_by.insert(polity_id.to_string());
        }
        if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
            pl.owner_polity = Some(polity_id.to_string());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_800; // 18,000 conserved persons
            pl.stability_bp = 8_200;
            pl.happiness_bp = 8_000;
            pl.dev.districts.insert(PlanetDistrictKind::City, 2);
            pl.dev.districts.insert(
                PlanetDistrictKind::Mining,
                districts_count.saturating_sub(2).max(1),
            );
            pl.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            pl.dev.buildings.push(PlanetBuildingKind::HiTechFab);
        }
        if let Some(pol) = world.polities.get_mut(polity_id) {
            pol.pop_pools.insert(
                planet_id.clone(),
                PlanetPopPool {
                    civilian_persons: 1_800 * PERSONS_PER_POP,
                    ..Default::default()
                },
            );
        }
        world.governance.planets.insert(
            planet_id.clone(),
            crate::v2::types::PlanetGovRecord {
                planet_id: planet_id.clone(),
                governance: PlanetGovernance::DirectRule,
                cached_hops: 2,
                effective_hops: 2,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );

        if as_noble {
            // Seed capital family /Polity grant cleanly via `enfeoff_noble`.
            enfeoff_noble(
                world,
                polity_id,
                &planet_id,
                format!("铁脊造船公爵_{pick_index}"),
                3_000,
                Milli::from_int(grant_cr),
            )
            .expect("enfeoff_noble");
            // Reconcile any legacy guard ships spawned by `enfeoff_noble` if needed, and verify invariants!
        } else {
            if world.governance.candidates.is_empty() {
                let _ = crate::v2::governance::settle_governance_month(world);
            }
            let cand_id = world.governance.candidates[0].id.clone();
            appoint_governor(world, polity_id, &planet_id, &cand_id, Some(4_500))
                .expect("appoint_governor");
            if grant_cr > 0 {
                world
                    .ledger
                    .transfer(
                        AccountId::Polity(polity_id.to_string()),
                        AccountId::LocalAdmin(planet_id.clone()),
                        Milli::from_int(grant_cr),
                        "测试拨付总督辖区工业建设基金",
                        None,
                    )
                    .expect("fund local admin");
            }
        }
        world.ledger.verify_invariants().expect("ledger invariants");
        planet_id
    }

    #[test]
    fn regional_bundle_drives_bids_proficiency_and_baked_daily_labor() {
        use crate::v2::policy_host::{trace_policy_calls, PolicyHost, V2LuaPolicyHost};
        let mut w = make_p4b_world("yard_reload");
        let planet = setup_industrial_delegated_planet(&mut w, "empire_0", 0, false, 6, 3600);
        let id = try_found_regional_shipyard(&mut w, &planet)
            .unwrap()
            .unwrap();
        let rfq = RfqSpec {
            hull_class: HullClass::Corvette,
            quantity: 1,
            min_armor_milli: 0,
            min_firepower_milli: 0,
            min_delta_v_milli: 0,
            max_crew_nominal: 0,
            deadline_day: 10000,
            price_cap_per_ship: Milli(99_000_001),
        };
        let quote = |w: &WorldV2| {
            compute_regional_yard_bid(
                w,
                &w.contracts.regional_shipyards.yards[&id],
                "empire_0",
                &rfq,
                w.clock.day,
            )
            .unwrap()
        };
        let before = quote(&w);
        let mut custom = (*w.data()).clone();
        let r = &mut custom.merged_json_root["shipbuilding"]["vendors_and_regional_yards"]
            ["regional_shipyards"];
        r["daily_labor_min"] = json!(107);
        r["scale_margins_and_gains"]["small"]["rfq_margin_bp"] = json!(22200);
        r["atrophy_and_decay"]["imperial_idle_decay_normal_bp"] = json!(333);
        r["shared_exclusivity_days"] = json!(123);
        r["atrophy_and_decay"]["rusting_idle_months"] = json!(1);
        let script = custom
            .lua_sources
            .get_mut("science/vendors_and_regional.lua")
            .unwrap();
        *script = script
            .replace(
                "award_score_bp = raw_score,",
                "award_score_bp = raw_score + 17,",
            )
            .replace(
                "clamped.reliability_bp = CTX.clamp(8600",
                "clamped.reliability_bp = CTX.clamp(8100",
            );
        custom.bundle_hash.push_str("-regional-override");
        let data = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
        w.bundle_hash = data.bundle_hash.clone();
        w.bind_runtime(data, host.luts());
        let mut health = ImperialShipyardHealth::new(daily(w.luts()));
        health.idle_months_by_scale.insert(YardScale::Medium, 1);
        health.refresh_after_delivery(daily(w.luts()));
        assert_eq!(health.atrophy_stage, ImperialAtrophyStage::Rusting);
        health.refresh(&w.data_arc(), daily(w.luts()));
        assert_eq!(health.atrophy_stage, ImperialAtrophyStage::Rusting);
        let after = quote(&w);
        assert!(after.unit_price > before.unit_price);
        assert_eq!(after.award_score_bp, after.raw_score_bp + 17);
        assert!(after.specs.reliability_bp < before.specs.reliability_bp);
        let yard = w.contracts.regional_shipyards.yards.get_mut(&id).unwrap();
        yard.active_jobs.push(RegionalBuildJob {
            job_id: "reload".into(),
            customer: RegionalBuildCustomer::GovernorProvince {
                planet_id: planet.clone(),
            },
            hull_class: HullClass::Corvette,
            yard_scale: YardScale::Small,
            ship_name: "实测".into(),
            specs: after.specs,
            shared_tech_entry_id: None,
            price_paid: Milli::ZERO,
            total_labor: 1000,
            completed_labor: 0,
            started_day: w.clock.day,
        });
        let calls = trace_policy_calls(|| {
            step_regional_shipyards_day(&mut w).unwrap();
        });
        assert!(calls.is_empty(), "{calls:?}");
        assert_eq!(
            w.contracts.regional_shipyards.yards[&id].active_jobs[0].completed_labor,
            107
        );
        let before_prof = imperial_corp_proficiency_bp(&w, "empire_0", YardScale::Capital);
        for _ in 0..2 {
            settle_regional_shipyards_month(&mut w).unwrap();
        }
        assert_eq!(
            imperial_corp_proficiency_bp(&w, "empire_0", YardScale::Capital),
            before_prof - 333
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_1_autonomous_governor_and_noble_troop_training_and_local_fleets_zero_person_drift() {
        let mut world = make_p4b_world("p4b_troops_and_local_fleets");
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let gov_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, false, 6, 3_200);
        let noble_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 1, true, 6, 3_600);

        let gov_initial_total = world.polities["empire_0"].pop_pools[&gov_planet].total_persons();
        let noble_initial_total =
            world.polities["empire_0"].pop_pools[&noble_planet].total_persons();

        // Month 1: both Governor and Noble draft troops/crews & establish their RegionalShipyard!
        settle_regional_shipyards_month(&mut world).expect("month 1 regional settle");
        assert!(
            world
                .contracts
                .regional_shipyards
                .yard_by_planet
                .contains_key(&gov_planet),
            "Governor industrial planet should found a RegionalShipyard"
        );
        assert!(
            world
                .contracts
                .regional_shipyards
                .yard_by_planet
                .contains_key(&noble_planet),
            "Noble industrial planet should found a RegionalShipyard"
        );
        assert!(
            world.polities["empire_0"].pop_pools[&gov_planet].training_persons > 0,
            "Governor should autonomously draft & pay training wages for local troops/crews"
        );
        assert!(
            world.polities["empire_0"].pop_pools[&noble_planet].training_persons > 0,
            "Noble should autonomously draft & pay training wages for fief retinue/crews"
        );

        // Advance 65 days so 60-day training cohorts graduate into `naval_reserve_persons`,
        // local ship orders get placed, built on regional slipways, delivered, and manned!
        for _ in 0..95 {
            military::step_military_day(&mut world);
            step_regional_shipyards_day(&mut world).expect("daily regional step");
            world.clock.day += 1;
            if world.clock.day % 30 == 0 {
                settle_regional_shipyards_month(&mut world).expect("monthly regional settle");
            }
        }

        // Verify Governor Provincial Defense Fleet (`总督辖区防卫舰队`) received real built & manned warship(s)!
        let prov_fid = world
            .contracts
            .regional_shipyards
            .provincial_fleets_by_planet
            .get(&gov_planet)
            .expect("Governor Provincial Defense Fleet created")
            .clone();
        let prov_fleet = &world.polities["empire_0"].fleets[&prov_fid];
        assert!(prov_fleet.name.contains("总督辖区防卫舰队"));
        assert!(
            !prov_fleet.ship_ids.is_empty(),
            "Provincial Defense Fleet should have received completed regional warship(s)"
        );
        let first_prov_ship = &prov_fleet.ship_ids[0];
        let prov_cohorts = world
            .assets
            .ship_cohorts
            .get(first_prov_ship)
            .expect("Provincial warship must track ShipOriginCohort");
        assert!(
            prov_cohorts
                .iter()
                .any(|c| c.role == ShipCohortRole::NavalCrew && c.persons > 0),
            "Provincial warship must embark real NavalCrew from planet pool"
        );
        assert!(
            prov_cohorts
                .iter()
                .any(|c| c.role == ShipCohortRole::Marine && c.persons > 0),
            "Provincial warship must embark real Marines from planet pool"
        );

        // Verify ZERO person drift and 100% SFC ledger invariants!
        assert_eq!(
            world.polities["empire_0"].pop_pools[&gov_planet].total_persons(),
            gov_initial_total,
            "Governor planet total natural persons must have 0 drift"
        );
        assert_eq!(
            world.polities["empire_0"].pop_pools[&noble_planet].total_persons(),
            noble_initial_total,
            "Noble planet total natural persons must have 0 drift"
        );
        ship_cohorts::verify_all_ship_cohorts_conserved(&world)
            .expect("100% global OriginCohort conservation");
        world
            .ledger
            .verify_invariants()
            .expect("100% SFC ledger invariants");
    }

    #[test]
    fn test_2_crown_shutdown_succeeds_on_governor_raising_grievance_and_rejects_on_feudal_noble() {
        let mut world = make_p4b_world("p4b_asymmetric_shutdown");
        let gov_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, false, 6, 2_000);
        let noble_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 1, true, 6, 2_500);
        settle_regional_shipyards_month(&mut world).expect("found regional shipyards");

        let stab_before = world.galaxy.planets[&gov_planet].stability_bp;

        // 1. Shutting down Governor shipyard via authoritative `SeatCommand::SetGovernorShipyardShutdown` succeeds!
        let room_id = world.room_id.clone();
        let rec_gov = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: Seat::Lord {
                    polity_id: "empire_0".into(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SetGovernorShipyardShutdown {
                    planet_id: gov_planet.clone(),
                    shutdown: true,
                },
            },
        );
        assert!(
            rec_gov.ok,
            "Governor shipyard shutdown should succeed: {}",
            rec_gov.message
        );

        let gov_yid = world.contracts.regional_shipyards.yard_by_planet[&gov_planet].clone();
        assert!(world.contracts.regional_shipyards.yards[&gov_yid].is_shutdown_by_crown);
        let grievance = world
            .contracts
            .regional_shipyards
            .governor_yard_shutdown_grievance_bp
            .get(&gov_planet)
            .copied()
            .unwrap_or(0);
        assert!(
            grievance >= 3_200,
            "Shutting down Governor shipyard must record persistent grievance >= 3200 bp (got {grievance})"
        );
        assert!(
            world.galaxy.planets[&gov_planet].stability_bp < stab_before,
            "Shutting down Governor shipyard must increase local unrest / reduce stability"
        );

        // Verify shut-down Governor yard halts RFQ bidding!
        let rfq_spec = RfqSpec {
            hull_class: HullClass::Corvette,
            quantity: 1,
            min_armor_milli: 20_000,
            min_firepower_milli: 25_000,
            min_delta_v_milli: 3_000,
            max_crew_nominal: 0,
            deadline_day: world.clock.day + 180,
            price_cap_per_ship: Milli::from_int(3_500),
        };
        let gov_yard_ref = &world.contracts.regional_shipyards.yards[&gov_yid];
        assert!(
            compute_regional_yard_bid(&world, gov_yard_ref, "empire_0", &rfq_spec, world.clock.day)
                .is_none(),
            "Shut-down Governor yard must not submit competing RFQ bids"
        );

        // 2. Attempting `SetGovernorShipyardShutdown` on a Feudal Noble shipyard MUST REJECT!
        let rec_noble = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 2,
                seat: Seat::Lord {
                    polity_id: "empire_0".into(),
                },
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::SetGovernorShipyardShutdown {
                    planet_id: noble_planet.clone(),
                    shutdown: true,
                },
            },
        );
        assert!(
            !rec_noble.ok,
            "Crown must NOT be allowed to directly shut down a Feudal Noble shipyard"
        );
        assert!(
            rec_noble.message.contains("封建特许状"),
            "Rejection message should cite feudal charter protection: {}",
            rec_noble.message
        );
        let noble_yid = world.contracts.regional_shipyards.yard_by_planet[&noble_planet].clone();
        assert!(!world.contracts.regional_shipyards.yards[&noble_yid].is_shutdown_by_crown);

        // 3. Reopening the Governor shipyard succeeds and restores bidding!
        let rec_reopen = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 3,
                seat: Seat::Lord {
                    polity_id: "empire_0".into(),
                },
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::SetGovernorShipyardShutdown {
                    planet_id: gov_planet.clone(),
                    shutdown: false,
                },
            },
        );
        assert!(rec_reopen.ok);
        assert!(!world.contracts.regional_shipyards.yards[&gov_yid].is_shutdown_by_crown);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_3_multi_yard_empire_out_researches_single_planet_empire() {
        let mut world = make_p4b_world("p4b_multi_yard_rd_scaling");
        // `empire_0` expands to 4 delegated industrial planets with active RegionalShipyards;
        // `empire_1` stays a 1-planet empire with 0 RegionalShipyards.
        for idx in 0..4 {
            let as_noble = idx % 2 == 1;
            let pl_id =
                setup_industrial_delegated_planet(&mut world, "empire_0", idx, as_noble, 7, 2_200);
            if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                pl.dev.buildings.push(PlanetBuildingKind::ResearchAcademy);
            }
        }

        for _month in 0..14 {
            world.clock.day += 30;
            settle_regional_shipyards_month(&mut world).expect("settle month");
            step_regional_shipyards_day(&mut world).expect("step day");
        }

        let sb0 = &world.contracts.regional_shipyards.tech_sharing_by_polity["empire_0"];
        let sb1 = &world.contracts.regional_shipyards.tech_sharing_by_polity["empire_1"];

        let emp0_yards = world
            .contracts
            .regional_shipyards
            .yards
            .values()
            .filter(|y| y.polity_id == "empire_0" && !y.is_shutdown_by_crown)
            .count();
        assert_eq!(emp0_yards, 4);
        assert!(
            sb0.entries.len() >= 4,
            "4-regional-yard empire should generate >= 4 R&D breakthroughs in 14 months (got {})",
            sb0.entries.len()
        );
        assert_eq!(sb1.entries.len(), 0);
        assert!(
            sb0.empire_shared_tech_level_bp > sb1.empire_shared_tech_level_bp + 800,
            "Multi-yard empire shared tech frontier ({}) must substantially out-research 1-planet empire ({})",
            sb0.empire_shared_tech_level_bp,
            sb1.empire_shared_tech_level_bp
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_4_exclusivity_450_days_and_exact_400_bp_bidirectional_statutory_royalty() {
        let mut world = make_p4b_world("p4b_2a_royalty_bidirectional");
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let noble_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, true, 7, 3_500);
        settle_regional_shipyards_month(&mut world).expect("found noble regional yard");
        let noble_yid = world.contracts.regional_shipyards.yard_by_planet[&noble_planet].clone();
        let noble_yard_acc = RegionalShipyard::ledger_account_id(&noble_yid);
        let corp_id = world.player_corp_id.clone();
        let corp_acc = AccountId::Corp(corp_id.clone());

        // --- Part A: Imperial Corp designs a new Block II blueprint at Day 10 ---
        world.clock.day = 10;
        let room_id = world.room_id.clone();
        let rec_save = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 1,
                seat: Seat::Corp {
                    corp_id: corp_id.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SaveBlueprint {
                    name: "新锐神盾护卫舰BlockII".into(),
                    hull_class: HullClass::Corvette,
                    thruster_tier: 2,
                    armor_tier: 2,
                    weapon_tier: 2,
                    automation_tier: 1,
                    process_id: "proc_standard".into(),
                    slots: None,
                },
            },
        );
        assert!(rec_save.ok, "SaveBlueprint failed: {}", rec_save.message);
        let corp_new_bp_id = world.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "新锐神盾护卫舰BlockII")
            .unwrap()
            .id
            .clone();
        let corp_entry =
            resolve_shared_tech_entry(&world, "empire_0", &corp_new_bp_id).expect("registered 2A");
        assert_eq!(corp_entry.created_day, 10);
        assert_eq!(
            corp_entry.shared_unlock_day,
            10 + 450,
            "Exclusivity window must be exact 450 days (15 months)"
        );

        // At Day 459 (still inside 450-day exclusivity window!), Regional Yard CANNOT license it!
        world.clock.day = 459;
        let premature = settle_statutory_shared_tech_royalty(
            &mut world,
            "empire_0",
            noble_yard_acc.clone(),
            &corp_entry.entry_id,
            Milli::from_int(1_000),
            "test_premature",
        );
        assert!(
            premature.is_err(),
            "Must enforce strict 450-day exclusivity before shared_unlock_day=460"
        );

        // At Day 460 (`10 + 450`), exclusivity unlocks! Regional Yard wins an RFQ using this shared
        // Imperial Corp design and automatically pays exact `400 bp` (`4.0%`) to `AccountId::Corp`!
        world.rules_cfg.ship_build_time_scale_bp = 500;
        world.clock.day = 460;
        diffuse_unlocked_shared_techs(&mut world);
        let rfq_id = publish_rfq(
            &mut world,
            "empire_0",
            "地方巡防舰批次".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 20_000,
                min_firepower_milli: 25_000,
                min_delta_v_milli: 3_000,
                max_crew_nominal: 0,
                deadline_day: 700,
                price_cap_per_ship: Milli::from_int(4_000),
            },
        )
        .expect("publish_rfq");
        let reg_unit_price = world.contracts.tenders[&rfq_id].npc_anchor.unit_price;
        assert!(
            world.contracts.tenders[&rfq_id]
                .npc_anchor
                .npc_id
                .starts_with("regional_yard:"),
            "Active RegionalShipyard should anchor domestic RFQ"
        );
        // Advance past 3-day Corp matching window without Corp bidding -> award to Regional Shipyard!
        world.clock.day = 464;
        let corp_bal_before = world.ledger.balance(&corp_acc);
        super::super::contracts::award_rfq(&mut world, "empire_0", &rfq_id, false)
            .expect("award_rfq to RegionalShipyard");
        let expected_royalty_to_corp = reg_unit_price.mul_bp_floor(400);
        assert_eq!(
            world.ledger.balance(&corp_acc) - corp_bal_before,
            expected_royalty_to_corp,
            "Imperial Corp must receive exact 400 bp (4.0%) statutory royalty from Regional Shipyard"
        );

        // --- Part B: Reverse Direction — Regional Shipyard innovates a specialist design,
        //     unlocks after 450 days, and Imperial Corp builds it paying exact 4.0% to Regional Yard! ---
        world.clock.day = 500;
        let reg_specs = military::compute_frozen_blueprint_specs(
            HullClass::Corvette,
            2,
            2,
            2,
            1,
            "proc_standard",
        );
        let reg_entry_id = register_regional_yard_innovation(
            &mut world,
            &noble_yid,
            HullClass::Corvette,
            "铁脊公爵高速截击舰BlockII".into(),
            reg_specs,
            1_200,
        )
        .expect("register regional innovation");
        let reg_entry = resolve_shared_tech_entry(&world, "empire_0", &reg_entry_id).unwrap();
        assert_eq!(reg_entry.shared_unlock_day, 500 + 450);

        // Before day 950, blueprint is NOT yet diffused into Imperial Corp catalog.
        world.clock.day = 949;
        diffuse_unlocked_shared_techs(&mut world);
        let shared_bp_id = reg_entry.diffused_corp_blueprint_id.clone().unwrap();
        assert!(
            !world.corps[&corp_id].blueprints.contains_key(&shared_bp_id),
            "Regional design must remain exclusive to creator yard until day 950"
        );

        // At day 950, it diffuses into Imperial Corp's blueprint catalog!
        world.clock.day = 950;
        diffuse_unlocked_shared_techs(&mut world);
        assert!(
            world.corps[&corp_id].blueprints.contains_key(&shared_bp_id),
            "Unlocked regional design must diffuse into Imperial Corp blueprints at day 950"
        );

        // Imperial Corp bids & wins a 2,000 Cr RFQ using `shared_bp_id` -> pays exact 80.00 Cr (4.0%) to `noble_yard_acc`!
        let rfq2_id = publish_rfq(
            &mut world,
            "empire_0",
            "皇家截击舰采购".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 20_000,
                min_firepower_milli: 25_000,
                min_delta_v_milli: 3_000,
                max_crew_nominal: 0,
                deadline_day: 1_200,
                price_cap_per_ship: Milli::from_int(3_000),
            },
        )
        .expect("publish_rfq 2");
        submit_rfq_quote(
            &mut world,
            &corp_id,
            &rfq2_id,
            &shared_bp_id,
            Milli::from_int(2_000),
        )
        .expect("submit_rfq_quote with shared regional blueprint");

        let yard_bal_before = world.ledger.balance(&noble_yard_acc);
        let corp_bal_pre_award2 = world.ledger.balance(&corp_acc);
        super::super::contracts::award_rfq(&mut world, "empire_0", &rfq2_id, true)
            .expect("award_rfq 2 to Imperial Corp");

        // Exact 4.0% of 2,000 Cr = 80 Cr (`Milli::from_int(80)`):
        assert_eq!(
            world.ledger.balance(&noble_yard_acc) - yard_bal_before,
            Milli::from_int(80),
            "Regional Shipyard creator must receive exact 400 bp (80 Cr on 2000 Cr) statutory royalty from Imperial Corp"
        );
        assert_eq!(
            world.ledger.balance(&corp_acc) - corp_bal_pre_award2,
            Milli::from_int(2_000 - 80),
            "Imperial Corp net receipt must equal 2000 Cr build price minus 80 Cr statutory royalty"
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_5_emergent_tier_stratification_healthy_imperial_corp_vs_small_regional_specialist() {
        let mut world = make_p4b_world("p4b_tier_stratification");
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let gov_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, false, 5, 1_800);
        // Remove HiTechFab so gov yard starts as a lean `Small` `EscortScreen` regional yard!
        if let Some(pl) = world.galaxy.planets.get_mut(&gov_planet) {
            pl.dev
                .buildings
                .retain(|b| *b != PlanetBuildingKind::HiTechFab);
        }
        settle_regional_shipyards_month(&mut world).expect("found small escort regional yard");
        let gov_yid = world.contracts.regional_shipyards.yard_by_planet[&gov_planet].clone();
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&gov_yid) {
            y.specialization = RegionalYardSpecialization::EscortScreen;
            y.max_yard_scale = YardScale::Small;
            y.proficiency_bp_by_scale.insert(YardScale::Small, 11_200);
        }

        // Give Imperial Corp an expanded `Capital` drydock (`1` berth) and strong `Capital` proficiency (`10,600 bp`).
        let corp_id = world.player_corp_id.clone();
        if let Some(corp) = world.corps.get_mut(&corp_id) {
            corp.assembly_yards
                .get_mut(&YardScale::Capital)
                .unwrap()
                .berths = 1;
        }
        world
            .contracts
            .regional_shipyards
            .imperial_health_by_polity
            .get_mut("empire_0")
            .unwrap()
            .proficiency_bp_by_scale
            .insert(YardScale::Capital, 10_600);

        // 1. On a `Battleship` (`Capital`) RFQ, Imperial Corp quotes a healthy margin -> wins easily!
        let d0 = world.clock.day;
        let cap_rfq = publish_rfq(
            &mut world,
            "empire_0",
            "主力战列舰一号工程".into(),
            RfqSpec {
                hull_class: HullClass::Battleship,
                quantity: 1,
                min_armor_milli: 150_000,
                min_firepower_milli: 250_000,
                min_delta_v_milli: 2_800,
                max_crew_nominal: 0,
                deadline_day: d0 + 450,
                price_cap_per_ship: Milli::from_int(9_500),
            },
        )
        .unwrap();
        submit_rfq_quote(
            &mut world,
            &corp_id,
            &cap_rfq,
            "bp_battleship_mk1",
            Milli::from_int(7_200),
        )
        .unwrap();
        let cap_board = evaluate_rfq_competitive_bids(&world, &cap_rfq).unwrap();
        assert!(
            cap_board.recommended_winner_is_imperial_corp,
            "Healthy Imperial Corp with Capital drydock + 1800bp preference must win Capital hulls"
        );

        // 2. On a routine `Corvette` (`Small`) RFQ where Imperial Corp charges high corporate overhead
        //    (`1,750 Cr`) while the lean `EscortScreen` Regional Yard (`11,200 bp` Small proficiency) bids competitively:
        let d1 = world.clock.day;
        let small_rfq = publish_rfq(
            &mut world,
            "empire_0",
            "近海巡逻护卫艇批次".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 2,
                min_armor_milli: 25_000,
                min_firepower_milli: 35_000,
                min_delta_v_milli: 3_500,
                max_crew_nominal: 0,
                deadline_day: d1 + 240,
                price_cap_per_ship: Milli::from_int(2_200),
            },
        )
        .unwrap();
        submit_rfq_quote(
            &mut world,
            &corp_id,
            &small_rfq,
            "bp_corvette_mk1",
            Milli::from_int(1_750),
        )
        .unwrap();
        let small_board = evaluate_rfq_competitive_bids(&world, &small_rfq).unwrap();
        assert!(
            !small_board.recommended_winner_is_imperial_corp,
            "High-proficiency lean Regional Escort Yard should naturally win routine Small patrol contracts when Corp focuses high-margin overhead (imp={} vs reg={:?})",
            small_board.imperial_award_score_bp,
            small_board.regional_bids.first().map(|b| b.award_score_bp)
        );
        assert_eq!(
            small_board.winning_regional_yard_id.as_deref(),
            Some(gov_yid.as_str())
        );
    }

    #[test]
    fn test_6_imperial_shipyard_atrophy_when_corp_stagnates_and_specialist_noble_upgrades_to_capital(
    ) {
        let mut world = make_p4b_world("p4b_imperial_atrophy");
        world.rules_cfg.ship_build_time_scale_bp = 500;
        // Wealthy shipbuilding-specialist Noble fief with 8 districts, AlloyFoundry + HiTechFab, and rich treasury!
        let noble_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, true, 8, 7_500);
        let corp_id = world.player_corp_id.clone();
        if let Some(corp) = world.corps.get_mut(&corp_id) {
            corp.assembly_yards
                .get_mut(&YardScale::Capital)
                .unwrap()
                .berths = 1;
        }

        // Found Noble shipyard (`Medium` initial because `AlloyFoundry + HiTechFab + >= 7 districts`, `HeavyCapitalShipbuilding`).
        settle_regional_shipyards_month(&mut world).expect("month 1");
        let noble_yid = world.contracts.regional_shipyards.yard_by_planet[&noble_planet].clone();
        assert_eq!(
            world.contracts.regional_shipyards.yards[&noble_yid].specialization,
            RegionalYardSpecialization::HeavyCapitalShipbuilding
        );

        // Simulate 18 months where Imperial Corp completely idles (`0` jobs, `0` R&D) while the
        // wealthy Noble specialist upgrades its RegionalShipyard to `YardScale::Capital` and innovates!
        for _m in 0..18 {
            world.clock.day += 30;
            settle_regional_shipyards_month(&mut world).expect("monthly step");
            step_regional_shipyards_day(&mut world).expect("daily step");
        }

        let noble_yard = world.contracts.regional_shipyards.yards[&noble_yid].clone();
        assert_eq!(
            noble_yard.max_yard_scale,
            YardScale::Capital,
            "Wealthy HeavyCapitalShipbuilding Noble must autonomously upgrade RegionalShipyard to Capital scale"
        );
        // Boost Noble yard Capital proficiency from active regional builds while Imperial Corp decayed!
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&noble_yid) {
            let cur = y.proficiency_bp(YardScale::Capital);
            y.proficiency_bp_by_scale
                .insert(YardScale::Capital, (cur + 2_600).min(12_200));
        }

        let imp_cap_prof = imperial_corp_proficiency_bp(&world, "empire_0", YardScale::Capital);
        assert!(
            imp_cap_prof < 7_000,
            "Idle Imperial Corp Capital proficiency must decay significantly (< 7000 bp, got {imp_cap_prof})"
        );

        // Now Royal Navy opens a main-fleet `Battleship` (`Capital`) RFQ; stagnant Imperial Corp
        // quotes bloated Gen-1 price (`8,800 Cr`), while the specialist Noble Capital Shipyard competes!
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let d_bship = world.clock.day;
        let bship_rfq = publish_rfq(
            &mut world,
            "empire_0",
            "皇家主力战列舰换代招标".into(),
            RfqSpec {
                hull_class: HullClass::Battleship,
                quantity: 1,
                min_armor_milli: 160_000,
                min_firepower_milli: 280_000,
                min_delta_v_milli: 2_800,
                max_crew_nominal: 0,
                deadline_day: d_bship + 480,
                price_cap_per_ship: Milli::from_int(10_500),
            },
        )
        .expect("publish battleship rfq");
        submit_rfq_quote(
            &mut world,
            &corp_id,
            &bship_rfq,
            "bp_battleship_mk1",
            Milli::from_int(8_800),
        )
        .expect("corp stagnant battleship quote");

        world.clock.day += 4; // past 72h matching window
        let board = evaluate_rfq_competitive_bids(&world, &bship_rfq).unwrap();
        assert_eq!(board.imperial_yard_preference_bp, 1_800);
        assert!(
            !board.recommended_winner_is_imperial_corp,
            "High-proficiency Capital Noble Shipyard must surpass stagnant Imperial Corp + 1800bp monarchy preference (imp_award={} vs noble_award={:?})",
            board.imperial_award_score_bp,
            board.regional_bids.first().map(|b| b.award_score_bp)
        );

        let (won_by_corp, _) =
            award_rfq_by_competitive_score(&mut world, "empire_0", &bship_rfq).unwrap();
        assert!(
            !won_by_corp,
            "Main-fleet Battleship contract must be captured by Noble Capital Shipyard"
        );

        let health = &world.contracts.regional_shipyards.imperial_health_by_polity["empire_0"];
        assert!(health.main_fleet_contracts_lost_to_regional >= 1);
        assert!(
            matches!(
                health.atrophy_stage,
                ImperialAtrophyStage::Atrophied | ImperialAtrophyStage::HollowedOut
            ),
            "Imperial Shipyard must enter Atrophied/HollowedOut (`帝国船厂退化`) state, got {:?}",
            health.atrophy_stage
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_7_regional_yard_rfq_full_delivery_lifecycle_and_projection_privacy() {
        let mut world = make_p4b_world("p4b_delivery_and_projection");
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let gov_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, false, 6, 2_400);
        settle_regional_shipyards_month(&mut world).expect("found gov yard");
        let gov_yid = world.contracts.regional_shipyards.yard_by_planet[&gov_planet].clone();

        // Shut down and reopen once to verify grievance privacy between Lord and Corp `SeatView`s!
        set_governor_shipyard_shutdown(&mut world, "empire_0", &gov_planet, true).unwrap();
        let lord_view = project_regional_shipyards_book(
            &world,
            &Seat::Lord {
                polity_id: "empire_0".into(),
            },
        );
        let corp_view = project_regional_shipyards_book(
            &world,
            &Seat::Corp {
                corp_id: world.player_corp_id.clone(),
            },
        );
        assert!(
            lord_view.yards[0].shutdown_grievance_bp.unwrap_or(0) >= 3_200,
            "Lord SeatView must expose governor_yard_shutdown_grievance_bp"
        );
        assert!(
            corp_view.yards[0].shutdown_grievance_bp.is_none(),
            "Corp SeatView must NEVER leak private governor grievance_bp"
        );
        assert!(
            corp_view.local_forces[0]
                .local_trained_reserve_persons
                .is_none(),
            "Corp SeatView must NEVER leak private planetary military reserve counts"
        );

        // Reopen yard, award a Corvette RFQ to the Regional Shipyard, and step until ship delivers!
        set_governor_shipyard_shutdown(&mut world, "empire_0", &gov_planet, false).unwrap();
        let d_deliv = world.clock.day;
        let rfq_id = publish_rfq(
            &mut world,
            "empire_0",
            "地方建造护卫舰交付测试".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 20_000,
                min_firepower_milli: 25_000,
                min_delta_v_milli: 3_000,
                max_crew_nominal: 0,
                deadline_day: d_deliv + 120,
                price_cap_per_ship: Milli::from_int(3_000),
            },
        )
        .unwrap();
        world.clock.day += 4;
        super::super::contracts::award_rfq(&mut world, "empire_0", &rfq_id, false).unwrap();

        let prev_deliv = world.contracts.regional_shipyards.yards[&gov_yid].completed_deliveries;
        let ai_w = crate::v2::ai::V2AiWeights::default();
        for _ in 0..40 {
            step_day_v2(&mut world, &ai_w).expect("step_day_v2");
        }

        assert_eq!(
            world.contracts.procurements[&rfq_id].status,
            crate::v2::types::ProcurementStatus::Completed,
            "Regional Shipyard must physically deliver the RFQ warship lot on schedule"
        );
        assert!(
            world.contracts.regional_shipyards.yards[&gov_yid].completed_deliveries > prev_deliv,
            "Regional Shipyard completed_deliveries must increment on RFQ delivery"
        );
        ship_cohorts::verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn regional_yard_25_consecutive_breakthroughs_never_compound_past_t3_ceiling() {
        let mut world = make_p4b_world("p4b_25_consecutive_breakthroughs_no_compound");
        let noble_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, true, 8, 7_500);
        if let Some(pl) = world.galaxy.planets.get_mut(&noble_planet) {
            pl.dev.buildings.push(PlanetBuildingKind::ResearchAcademy);
        }

        // Month 0: found the Noble RegionalShipyard (`HeavyCapitalShipbuilding`).
        settle_regional_shipyards_month(&mut world).expect("found noble regional yard");
        let noble_yid = world.contracts.regional_shipyards.yard_by_planet[&noble_planet].clone();

        // Fund working capital and ensure Capital drydock scale so 25 consecutive monthly
        // breakthroughs execute cleanly on `HullClass::Battleship`.
        let yard_acc = RegionalShipyard::ledger_account_id(&noble_yid);
        world
            .ledger
            .transfer(
                AccountId::Polity("empire_0".into()),
                yard_acc,
                Milli::from_int(4_000),
                "测试拨付地方船厂持续研发资本金",
                None,
            )
            .expect("fund regional yard R&D working capital");
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&noble_yid) {
            y.max_yard_scale = YardScale::Capital;
            y.specialization = RegionalYardSpecialization::HeavyCapitalShipbuilding;
            y.proficiency_bp_by_scale.insert(YardScale::Capital, 11_800);
            y.rd_progress_milli = 0;
        }
        assert_eq!(
            world.contracts.regional_shipyards.yards[&noble_yid].innovations_count,
            0
        );

        let t3_ref = military::compute_frozen_blueprint_specs(
            HullClass::Battleship,
            3,
            3,
            3,
            0,
            "proc_standard",
        );
        let max_boost_bp = world
            .rules_cfg
            .regional_yard_max_boost_bp
            .clamp(10_500, 24_000);
        let max_kin_bp = 10_000 + ((max_boost_bp - 10_000) * 55) / 100;
        let max_fp = ((t3_ref.firepower_milli as i128 * max_boost_bp as i128) / 10_000) as i64;
        let max_hp = ((t3_ref.max_hp_milli as i128 * max_boost_bp as i128) / 10_000) as i64;
        let max_armor = ((t3_ref.armor_milli as i128 * max_boost_bp as i128) / 10_000) as i64;
        let max_dv = ((t3_ref.delta_v_milli as i128 * max_kin_bp as i128) / 10_000) as i64;

        let mut saturated_specs: Option<FrozenShipSpecs> = None;

        for round in 1..=25_u32 {
            let gen_before_round = {
                let y = world
                    .contracts
                    .regional_shipyards
                    .yards
                    .get_mut(&noble_yid)
                    .unwrap();
                y.rd_progress_milli = 1_200_000;
                y.local_tech_gen
            };

            world.clock.day += 30;
            settle_regional_shipyards_month(&mut world).expect("monthly regional settle");
            step_regional_shipyards_day(&mut world).expect("daily regional step");

            let yard_after = &world.contracts.regional_shipyards.yards[&noble_yid];
            assert_eq!(
                yard_after.innovations_count, round,
                "Expected exact breakthrough #{round} on regional yard"
            );

            let (specs, _, _) = synthesize_regional_yard_specs_for_hull(
                &world,
                yard_after,
                HullClass::Battleship,
                None,
            );

            assert!(
                specs.firepower_milli <= max_fp,
                "Round {round}: firepower_milli {} exceeded T3 ceiling {max_fp}",
                specs.firepower_milli
            );
            assert!(
                specs.max_hp_milli <= max_hp,
                "Round {round}: max_hp_milli {} exceeded T3 ceiling {max_hp}",
                specs.max_hp_milli
            );
            assert!(
                specs.armor_milli <= max_armor,
                "Round {round}: armor_milli {} exceeded T3 ceiling {max_armor}",
                specs.armor_milli
            );
            assert!(
                specs.delta_v_milli <= max_dv,
                "Round {round}: delta_v_milli {} exceeded T3 kinematics ceiling {max_dv}",
                specs.delta_v_milli
            );
            assert_eq!(
                specs.kinetic_firepower_milli
                    + specs.thermal_firepower_milli
                    + specs.missile_firepower_milli,
                specs.firepower_milli,
                "Round {round}: multi-axis firepower sum must equal firepower_milli"
            );

            if gen_before_round == 8 {
                if let Some(ref sat) = saturated_specs {
                    assert_eq!(
                        specs.firepower_milli, sat.firepower_milli,
                        "Round {round}: firepower_milli must stop growing once local_tech_gen saturates at 8"
                    );
                    assert_eq!(
                        specs.max_hp_milli, sat.max_hp_milli,
                        "Round {round}: max_hp_milli must stop growing once local_tech_gen saturates at 8"
                    );
                    assert_eq!(
                        specs.armor_milli, sat.armor_milli,
                        "Round {round}: armor_milli must stop growing once local_tech_gen saturates at 8"
                    );
                    assert_eq!(
                        specs.delta_v_milli, sat.delta_v_milli,
                        "Round {round}: delta_v_milli must stop growing once local_tech_gen saturates at 8"
                    );
                } else {
                    saturated_specs = Some(specs);
                }
            }
        }

        assert!(
            saturated_specs.is_some(),
            "local_tech_gen must reach saturation (8) well before breakthrough #25"
        );

        // Verify direct multi-axis clamping on an inflated legacy snapshot (`3.55B` explosion scenario).
        let mut legacy_inflated = t3_ref;
        legacy_inflated.firepower_milli = 3_550_000_000;
        legacy_inflated.kinetic_firepower_milli = 1_600_000_000;
        legacy_inflated.thermal_firepower_milli = 1_200_000_000;
        legacy_inflated.missile_firepower_milli = 750_000_000;
        legacy_inflated.max_hp_milli = 3_550_000_000;
        legacy_inflated.armor_milli = 3_550_000_000;
        legacy_inflated.delta_v_milli = 500_000;
        clamp_regional_specs_to_t3_ceiling(&world, HullClass::Battleship, &mut legacy_inflated);
        assert_eq!(legacy_inflated.firepower_milli, max_fp);
        assert_eq!(
            legacy_inflated.kinetic_firepower_milli
                + legacy_inflated.thermal_firepower_milli
                + legacy_inflated.missile_firepower_milli,
            legacy_inflated.firepower_milli
        );
        assert_eq!(legacy_inflated.max_hp_milli, max_hp);
        assert_eq!(legacy_inflated.armor_milli, max_armor);
        assert_eq!(legacy_inflated.delta_v_milli, max_dv);

        ship_cohorts::verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn prune_superseded_shared_tech_entries_bounds_unlocked_while_preserving_top2_locked_and_protected(
    ) {
        let mut world = make_p4b_world("p4b_prune_shared_tech_entries");
        let noble_planet =
            setup_industrial_delegated_planet(&mut world, "empire_0", 0, true, 7, 3_500);
        settle_regional_shipyards_month(&mut world).expect("found noble yard");
        let yard_id = world.contracts.regional_shipyards.yard_by_planet[&noble_planet].clone();
        let corp_id = world.player_corp_id.clone();

        // 1. Register a non-yard Imperial Corp entry at day 5 (must NEVER be pruned).
        world.clock.day = 5;
        let room_id = world.room_id.clone();
        let rec_save = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 1,
                seat: Seat::Corp {
                    corp_id: corp_id.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SaveBlueprint {
                    name: "皇室长青护卫舰BlockII".into(),
                    hull_class: HullClass::Corvette,
                    thruster_tier: 2,
                    armor_tier: 2,
                    weapon_tier: 2,
                    automation_tier: 1,
                    process_id: "proc_standard".into(),
                    slots: None,
                },
            },
        );
        assert!(rec_save.ok, "SaveBlueprint failed: {}", rec_save.message);
        let corp_bp_id = world.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "皇室长青护卫舰BlockII")
            .unwrap()
            .id
            .clone();
        let corp_entry_id = resolve_shared_tech_entry(&world, "empire_0", &corp_bp_id)
            .unwrap()
            .entry_id;

        // 2. Register 6 regional yard innovations for the same `(yard_id, Corvette)` at day 10
        //    with ascending quality_bonus_bp (`500..=1700`), all unlocking at day 460.
        world.clock.day = 10;
        let base_specs = military::compute_frozen_blueprint_specs(
            HullClass::Corvette,
            2,
            2,
            2,
            0,
            "proc_standard",
        );
        let mut reg_ids = Vec::new();
        for (idx, q_bp) in [500u32, 700, 900, 1_100, 1_400, 1_700]
            .into_iter()
            .enumerate()
        {
            let eid = register_regional_yard_innovation(
                &mut world,
                &yard_id,
                HullClass::Corvette,
                format!("地方护卫改型#{idx}"),
                base_specs.clone(),
                q_bp,
            )
            .expect("register regional innovation");
            reg_ids.push(eid);
        }

        // 3. Register 1 still-locked innovation at day 400 (unlocks at day 850 > 500).
        world.clock.day = 400;
        let locked_id = register_regional_yard_innovation(
            &mut world,
            &yard_id,
            HullClass::Corvette,
            "地方护卫最新独占型".into(),
            base_specs.clone(),
            400,
        )
        .expect("register locked regional innovation");

        // 4. Advance to day 500; protect `reg_ids[0]` via active `RegionalBuildJob`
        //    and `reg_ids[1]` via an open `RfqTender` in `tender_shared_entry_by_id`.
        world.clock.day = 500;
        world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(&yard_id)
            .unwrap()
            .active_jobs
            .push(RegionalBuildJob {
                job_id: "rjob_protect_test".into(),
                customer: RegionalBuildCustomer::GovernorProvince {
                    planet_id: noble_planet.clone(),
                },
                hull_class: HullClass::Corvette,
                yard_scale: YardScale::Small,
                ship_name: "在建保护护卫舰".into(),
                specs: base_specs,
                shared_tech_entry_id: Some(reg_ids[0].clone()),
                price_paid: Milli::from_int(1_000),
                total_labor: 500,
                completed_labor: 0,
                started_day: 490,
            });
        let rfq_id = publish_rfq(
            &mut world,
            "empire_0",
            "在标保护测试招标".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 20_000,
                min_firepower_milli: 25_000,
                min_delta_v_milli: 3_000,
                max_crew_nominal: 0,
                deadline_day: 800,
                price_cap_per_ship: Milli::from_int(4_000),
            },
        )
        .expect("publish_rfq");
        world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .get_mut("empire_0")
            .unwrap()
            .tender_shared_entry_by_id
            .insert(rfq_id.clone(), reg_ids[1].clone());

        // Trigger diffusion + automatic pruning at day 500!
        diffuse_unlocked_shared_techs(&mut world);

        let sb = &world.contracts.regional_shipyards.tech_sharing_by_polity["empire_0"];
        assert!(
            sb.entries.contains_key(&corp_entry_id),
            "Non-yard Imperial Corp entry must never be pruned"
        );
        assert!(
            sb.entries.contains_key(&locked_id),
            "Locked entry must never be pruned"
        );
        assert!(
            sb.entries.contains_key(&reg_ids[5]),
            "Top #1 unlocked entry must be kept"
        );
        assert!(
            sb.entries.contains_key(&reg_ids[4]),
            "Top #2 unlocked entry must be kept"
        );
        assert!(
            sb.entries.contains_key(&reg_ids[0]),
            "Entry referenced by active RegionalBuildJob must be protected"
        );
        assert!(
            sb.entries.contains_key(&reg_ids[1]),
            "Entry referenced by open RfqTender must be protected"
        );
        assert!(
            !sb.entries.contains_key(&reg_ids[2]),
            "Superseded unreferenced unlocked entry #2 must be pruned"
        );
        assert!(
            !sb.entries.contains_key(&reg_ids[3]),
            "Superseded unreferenced unlocked entry #3 must be pruned"
        );

        // 5. Once active job finishes and tender closes, previously protected entries are also pruned cleanly!
        world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(&yard_id)
            .unwrap()
            .active_jobs
            .clear();
        world.contracts.tenders.get_mut(&rfq_id).unwrap().status = RfqStatus::Cancelled;
        prune_superseded_shared_tech_entries(&mut world, "empire_0");

        let sb2 = &world.contracts.regional_shipyards.tech_sharing_by_polity["empire_0"];
        assert!(
            !sb2.entries.contains_key(&reg_ids[0]),
            "Unprotected superseded entry #0 must be pruned"
        );
        assert!(
            !sb2.entries.contains_key(&reg_ids[1]),
            "Unprotected superseded entry #1 must be pruned"
        );
        assert!(sb2.entries.contains_key(&reg_ids[5]));
        assert!(sb2.entries.contains_key(&reg_ids[4]));
        assert!(sb2.entries.contains_key(&locked_id));
        assert!(sb2.entries.contains_key(&corp_entry_id));
        assert_eq!(sb2.entries.len(), 4);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_8_regional_deliveries_and_idle_single_ship_fleets_consolidate_and_staff_cleanly() {
        let mut world = make_p4b_world("p4b_fleet_consolidation_and_staffing");
        // `empire_1` is an AI-controlled living civilized polity.
        assert!(matches!(
            world.polities["empire_1"].controller,
            ControllerKind::Ai { .. }
        ));
        let gov_planet =
            setup_industrial_delegated_planet(&mut world, "empire_1", 0, false, 6, 3_200);
        let gov_sys = world.galaxy.planets[&gov_planet].system_id.clone();

        // Seed naval reserve persons cleanly by converting civilian workforce -> naval_reserve_persons
        // (100% total_persons invariant!) so delivered & undercrewed ships can be staffed immediately.
        if let Some(pool) = world
            .polities
            .get_mut("empire_1")
            .and_then(|p| p.pop_pools.get_mut(&gov_planet))
        {
            let reserve_move = 250_000_i64.min(pool.civilian_persons / 2);
            pool.civilian_persons -= reserve_move;
            pool.naval_reserve_persons += reserve_move;
        }
        let initial_total_persons =
            world.polities["empire_1"].pop_pools[&gov_planet].total_persons();

        // 1. Found regional shipyard and queue 3 completed Governor deliveries at `gov_planet`:
        //    all 3 must append into ONE stationary fleet in `gov_sys` instead of creating 3 fleets!
        let initial_gov_sys_ships: usize = world.polities["empire_1"]
            .fleets
            .values()
            .filter(|f| f.system_id == gov_sys && f.owner_house.is_none())
            .map(|f| f.ship_ids.len())
            .sum();
        settle_regional_shipyards_month(&mut world).expect("found regional yard");
        let yid = world.contracts.regional_shipyards.yard_by_planet[&gov_planet].clone();
        let corv_specs = military::compute_frozen_blueprint_specs(
            HullClass::Corvette,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        if let Some(yard) = world.contracts.regional_shipyards.yards.get_mut(&yid) {
            yard.active_jobs.clear();
            for idx in 1..=3_u32 {
                yard.active_jobs.push(RegionalBuildJob {
                    job_id: format!("rjob_deliv_{idx}"),
                    customer: RegionalBuildCustomer::GovernorProvince {
                        planet_id: gov_planet.clone(),
                    },
                    hull_class: HullClass::Corvette,
                    yard_scale: YardScale::Small,
                    ship_name: format!("辖区护卫交付-{idx}"),
                    specs: corv_specs.clone(),
                    shared_tech_entry_id: None,
                    price_paid: Milli::from_int(900),
                    total_labor: 10,
                    completed_labor: 10,
                    started_day: world.clock.day,
                });
            }
        }
        let daily_calls = crate::v2::policy_host::trace_policy_calls(|| {
            step_regional_shipyards_day(&mut world).expect("deliver 3 regional warships");
        });
        assert!(daily_calls.is_empty(), "{daily_calls:?}");

        let gov_sys_fleets_after_delivery: Vec<FleetId> = world.polities["empire_1"]
            .fleets
            .values()
            .filter(|f| f.system_id == gov_sys && f.owner_house.is_none())
            .map(|f| f.id.clone())
            .collect();
        assert_eq!(
            gov_sys_fleets_after_delivery.len(),
            1,
            "3 regional deliveries in the same system must reuse 1 stationary fleet, got {:?}",
            gov_sys_fleets_after_delivery
        );
        let unified_fid = gov_sys_fleets_after_delivery[0].clone();
        assert_eq!(
            world.polities["empire_1"].fleets[&unified_fid]
                .ship_ids
                .len(),
            initial_gov_sys_ships + 3,
            "all 3 delivered warships must be in the unified stationary fleet"
        );

        // 2. Inject 28 separate idle 1-ship fleets (including limp-home splinters and undercrewed ships!)
        //    into `gov_sys`, then run monthly staffing + consolidation.
        let mut injected_ship_ids = Vec::new();
        for idx in 0..28_u32 {
            let sid = world.ids.alloc("shp");
            let fid = world.ids.alloc("flt");
            world
                .assets
                .register_ship(ShipInstance {
                    id: sid.clone(),
                    name: format!("零散单舰-{idx}"),
                    owner: OwnerId::Polity("empire_1".into()),
                    blueprint_id: "reg_std_corvette".into(),
                    hp_milli: corv_specs.max_hp_milli,
                    remaining_dv_milli: corv_specs.delta_v_milli,
                    specs: corv_specs.clone(),
                    crew_assigned: 0,
                    training_bp: 10_000,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(gov_sys.clone()),
                    fleet_id: Some(fid.clone()),
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            let fname = if idx % 2 == 0 {
                format!("残躯返航编队·零散单舰-{idx}")
            } else {
                format!("孤立分舰队-{idx}")
            };
            world.polities.get_mut("empire_1").unwrap().fleets.insert(
                fid.clone(),
                FleetV2 {
                    id: fid,
                    name: fname,
                    owner_polity: "empire_1".into(),
                    owner_house: None,
                    system_id: gov_sys.clone(),
                    route: Vec::new(),
                    travel_days_left: 0,
                    ship_ids: vec![sid.clone()],
                    doctrine: FleetDoctrine::BattleLine,
                    retreat_threshold_bp: 3_000,
                },
            );
            injected_ship_ids.push(sid);
        }

        // Before consolidation: 1 + 28 = 29 stationary royal fleets in `gov_sys`.
        let before_cnt = world.polities["empire_1"]
            .fleets
            .values()
            .filter(|f| f.system_id == gov_sys && f.owner_house.is_none())
            .count();
        assert_eq!(before_cnt, 29);

        let embarked = staff_undercrewed_ai_fleets_in_friendly_ports_month(&mut world).unwrap();
        assert!(
            embarked > 0,
            "monthly staffing must embark available naval reserve onto undercrewed AI warships"
        );
        let expected_total_ships = initial_gov_sys_ships + 31;
        let expected_fleets = expected_total_ships
            .div_ceil(num(daily(world.luts()), "ai_consolidated_fleet_max_ships") as usize);
        let merged = consolidate_ai_idle_fleets_month(&mut world);
        assert_eq!(
            merged,
            29 - expected_fleets,
            "29 fleets ({expected_total_ships} ships) should consolidate down to {expected_fleets} fleets"
        );

        let after_fleets: Vec<&FleetV2> = world.polities["empire_1"]
            .fleets
            .values()
            .filter(|f| f.system_id == gov_sys && f.owner_house.is_none())
            .collect();
        assert_eq!(after_fleets.len(), expected_fleets);
        let mut total_ships = 0usize;
        for f in &after_fleets {
            assert!(
                f.ship_ids.len()
                    <= num(daily(world.luts()), "ai_consolidated_fleet_max_ships") as usize,
                "consolidated fleet {} exceeded cap 24 (got {})",
                f.id,
                f.ship_ids.len()
            );
            total_ships += f.ship_ids.len();
            for sid in &f.ship_ids {
                let sh = &world.assets.ships[sid];
                assert_eq!(
                    sh.fleet_id.as_deref(),
                    Some(f.id.as_str()),
                    "ship {sid} fleet_id invariant must point to owning consolidated fleet {}",
                    f.id
                );
                if military::is_warship(sh.specs.hull_class) {
                    assert!(
                        sh.crew_assigned >= sh.specs.crew_min,
                        "warship {sid} must be staffed above crew_min after monthly staffing"
                    );
                }
            }
        }
        assert_eq!(total_ships, expected_total_ships);
        for sid in &injected_ship_ids {
            let fid = world.assets.ships[sid].fleet_id.as_ref().unwrap();
            assert!(
                world.polities["empire_1"].fleets.contains_key(fid),
                "ship {sid} must never reference a removed fleet {fid}"
            );
        }

        assert_eq!(
            world.polities["empire_1"].pop_pools[&gov_planet].total_persons(),
            initial_total_persons,
            "population must remain 100% conserved across staffing & consolidation"
        );
        ship_cohorts::verify_all_ship_cohorts_conserved(&world).unwrap();
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn test_9_refresh_all_open_rfq_regional_anchors_parallel_matches_single_quote_oracle() {
        let mut world = make_p4b_world("p4b_rfq_batch_parity");
        world.rules_cfg.ship_build_time_scale_bp = 800;

        // Found 3 active regional yards + 1 shutdown yard in `empire_0`, plus 2 active yards in `empire_1`.
        let p0_a = setup_industrial_delegated_planet(&mut world, "empire_0", 0, false, 7, 1_800);
        let p0_b = setup_industrial_delegated_planet(&mut world, "empire_0", 1, true, 7, 1_800);
        let p0_c = setup_industrial_delegated_planet(&mut world, "empire_0", 2, false, 6, 1_800);
        let p0_shut = setup_industrial_delegated_planet(&mut world, "empire_0", 3, false, 6, 1_800);
        let p1_a = setup_industrial_delegated_planet(&mut world, "empire_1", 0, false, 7, 1_800);
        let p1_b = setup_industrial_delegated_planet(&mut world, "empire_1", 1, true, 7, 1_800);

        let y0_a = try_found_regional_shipyard(&mut world, &p0_a)
            .expect("found y0_a")
            .expect("y0_a id");
        let y0_b = try_found_regional_shipyard(&mut world, &p0_b)
            .expect("found y0_b")
            .expect("y0_b id");
        let y0_c = try_found_regional_shipyard(&mut world, &p0_c)
            .expect("found y0_c")
            .expect("y0_c id");
        let y0_shut = try_found_regional_shipyard(&mut world, &p0_shut)
            .expect("found y0_shut")
            .expect("y0_shut id");
        let y1_a = try_found_regional_shipyard(&mut world, &p1_a)
            .expect("found y1_a")
            .expect("y1_a id");
        let _y1_b = try_found_regional_shipyard(&mut world, &p1_b)
            .expect("found y1_b")
            .expect("y1_b id");

        // Differentiate yard scales, specializations, proficiencies, tech gen, buildings, and backlogs.
        world.galaxy.planets.get_mut(&p0_c).unwrap().dev.buildings.clear();
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&y0_a) {
            y.max_yard_scale = YardScale::Medium;
            y.specialization = RegionalYardSpecialization::CruiserLine;
            y.local_tech_gen = 3;
            y.proficiency_bp_by_scale.insert(YardScale::Small, 7_600);
            y.proficiency_bp_by_scale.insert(YardScale::Medium, 7_900);
        }
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&y0_b) {
            y.max_yard_scale = YardScale::Medium;
            y.specialization = RegionalYardSpecialization::EscortScreen;
            y.local_tech_gen = 2;
            y.proficiency_bp_by_scale.insert(YardScale::Small, 8_200);
            y.proficiency_bp_by_scale.insert(YardScale::Medium, 6_800);
        }
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&y0_c) {
            y.max_yard_scale = YardScale::Small;
            y.specialization = RegionalYardSpecialization::MerchantLogistics;
            y.local_tech_gen = 4;
            y.proficiency_bp_by_scale.insert(YardScale::Small, 8_400);
        }
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&y0_shut) {
            y.is_shutdown_by_crown = true;
            y.max_yard_scale = YardScale::Capital;
            y.proficiency_bp_by_scale.insert(YardScale::Small, 12_000);
        }
        if let Some(y) = world.contracts.regional_shipyards.yards.get_mut(&y1_a) {
            y.max_yard_scale = YardScale::Medium;
            y.local_tech_gen = 3;
        }

        let corv_t2 = military::compute_frozen_blueprint_specs(
            HullClass::Corvette,
            2,
            2,
            2,
            0,
            "proc_standard",
        );
        let cruiser_t2 = military::compute_frozen_blueprint_specs(
            HullClass::Cruiser,
            2,
            2,
            2,
            0,
            "proc_standard",
        );
        let mut corv_hi = corv_t2.clone();
        corv_hi.armor_milli += 6_000;
        corv_hi.firepower_milli += 7_000;
        corv_hi.kinetic_firepower_milli += 7_000;

        // Add active backlog to `y0_b` to test queue wait handling.
        world
            .contracts
            .regional_shipyards
            .yards
            .get_mut(&y0_b)
            .unwrap()
            .active_jobs
            .push(RegionalBuildJob {
                job_id: "rjob_parity_backlog".into(),
                customer: RegionalBuildCustomer::GovernorProvince {
                    planet_id: p0_b.clone(),
                },
                hull_class: HullClass::Corvette,
                yard_scale: YardScale::Small,
                ship_name: "积压测试舰".into(),
                specs: corv_t2.clone(),
                shared_tech_entry_id: None,
                price_paid: Milli::from_int(1_200),
                total_labor: 640,
                completed_labor: 120,
                started_day: 480,
            });

        // Seed mixed `SharedTechEntry` records in `empire_0`:
        // 1) Unlocked corp certified Corvette blueprint (shared royalty)
        // 2) Unlocked tied-quality yard `y0_a` certified Corvette blueprint (tests `is_own` & `created_day >=` tie-break)
        // 3) Locked exclusive `y0_b` higher-quality Corvette blueprint (only `y0_b` may use it)
        // 4) Tied `SubsystemBreakthrough` entries (unlocked vs locked-own, testing strict `>` & ascending `entry_id`)
        world.clock.day = 520;
        {
            let sb = ensure_polity_sharing_book(&mut world.contracts.regional_shipyards, "empire_0");
            sb.insert_entry_indexed(
                "sh_cert_01_corp".into(),
                SharedTechEntry {
                    entry_id: "sh_cert_01_corp".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::CertifiedBlueprint,
                    source_id: "bp_corp_corv".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "皇室共享护卫蓝图".into(),
                    creator_account: AccountId::Corp(world.player_corp_id.clone()),
                    creator_yard_id: None,
                    creator_label_zh: "皇室总装".into(),
                    hull_class: Some(HullClass::Corvette),
                    yard_scale: Some(YardScale::Small),
                    frontier: TechFrontier::KeelGravityMaterials,
                    tech_gen: 2,
                    quality_bonus_bp: 1_200,
                    specs_snapshot: Some(corv_t2.clone()),
                    created_day: 50,
                    shared_unlock_day: 500,
                    unlocked_diffused: true,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
            sb.insert_entry_indexed(
                "sh_cert_02_y0a".into(),
                SharedTechEntry {
                    entry_id: "sh_cert_02_y0a".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::CertifiedBlueprint,
                    source_id: "bp_y0a_corv".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "甲厂同质护卫蓝图".into(),
                    creator_account: RegionalShipyard::ledger_account_id(&y0_a),
                    creator_yard_id: Some(y0_a.clone()),
                    creator_label_zh: "甲厂".into(),
                    hull_class: Some(HullClass::Corvette),
                    yard_scale: Some(YardScale::Small),
                    frontier: TechFrontier::MagneticTorchPropulsion,
                    tech_gen: 2,
                    quality_bonus_bp: 1_200,
                    specs_snapshot: Some(corv_t2.clone()),
                    created_day: 40,
                    shared_unlock_day: 490,
                    unlocked_diffused: true,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
            sb.insert_entry_indexed(
                "sh_cert_03_y0b_locked".into(),
                SharedTechEntry {
                    entry_id: "sh_cert_03_y0b_locked".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::CertifiedBlueprint,
                    source_id: "bp_y0b_corv_locked".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "乙厂独占高配护卫蓝图".into(),
                    creator_account: RegionalShipyard::ledger_account_id(&y0_b),
                    creator_yard_id: Some(y0_b.clone()),
                    creator_label_zh: "乙厂".into(),
                    hull_class: Some(HullClass::Corvette),
                    yard_scale: Some(YardScale::Small),
                    frontier: TechFrontier::HeavyNavalOrdnance,
                    tech_gen: 3,
                    quality_bonus_bp: 1_650,
                    specs_snapshot: Some(corv_hi.clone()),
                    created_day: 480,
                    shared_unlock_day: 930,
                    unlocked_diffused: false,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
            sb.insert_entry_indexed(
                "sh_cert_04_corp_cruiser".into(),
                SharedTechEntry {
                    entry_id: "sh_cert_04_corp_cruiser".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::CertifiedBlueprint,
                    source_id: "bp_corp_cruiser".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "皇室共享巡洋舰蓝图".into(),
                    creator_account: AccountId::Corp(world.player_corp_id.clone()),
                    creator_yard_id: None,
                    creator_label_zh: "皇室总装".into(),
                    hull_class: Some(HullClass::Cruiser),
                    yard_scale: Some(YardScale::Medium),
                    frontier: TechFrontier::KeelGravityMaterials,
                    tech_gen: 2,
                    quality_bonus_bp: 1_300,
                    specs_snapshot: Some(cruiser_t2.clone()),
                    created_day: 60,
                    shared_unlock_day: 510,
                    unlocked_diffused: true,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
            // Tied SubsystemBreakthrough entries: unlocked `sh_sub_01_unlocked` vs locked-own `sh_sub_02_y0a_locked`
            // (same bonus -> smaller entry_id `sh_sub_01_unlocked` must win) + higher locked-own for `y0_b`.
            sb.insert_entry_indexed(
                "sh_sub_01_unlocked".into(),
                SharedTechEntry {
                    entry_id: "sh_sub_01_unlocked".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::SubsystemBreakthrough,
                    source_id: "sub_01".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "共享子系统突破".into(),
                    creator_account: AccountId::Corp(world.player_corp_id.clone()),
                    creator_yard_id: None,
                    creator_label_zh: "皇室总装".into(),
                    hull_class: None,
                    yard_scale: None,
                    frontier: TechFrontier::FireControlSupercomputing,
                    tech_gen: 2,
                    quality_bonus_bp: 550,
                    specs_snapshot: None,
                    created_day: 30,
                    shared_unlock_day: 480,
                    unlocked_diffused: true,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
            sb.insert_entry_indexed(
                "sh_sub_02_y0a_locked".into(),
                SharedTechEntry {
                    entry_id: "sh_sub_02_y0a_locked".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::SubsystemBreakthrough,
                    source_id: "sub_02".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "甲厂同分独占子系统".into(),
                    creator_account: RegionalShipyard::ledger_account_id(&y0_a),
                    creator_yard_id: Some(y0_a.clone()),
                    creator_label_zh: "甲厂".into(),
                    hull_class: None,
                    yard_scale: None,
                    frontier: TechFrontier::FireControlSupercomputing,
                    tech_gen: 2,
                    quality_bonus_bp: 550,
                    specs_snapshot: None,
                    created_day: 490,
                    shared_unlock_day: 940,
                    unlocked_diffused: false,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
            sb.insert_entry_indexed(
                "sh_sub_03_y0b_locked".into(),
                SharedTechEntry {
                    entry_id: "sh_sub_03_y0b_locked".into(),
                    polity_id: "empire_0".into(),
                    kind: SharedTechKind::SubsystemBreakthrough,
                    source_id: "sub_03".into(),
                    diffused_corp_blueprint_id: None,
                    title_zh: "乙厂高分独占子系统".into(),
                    creator_account: RegionalShipyard::ledger_account_id(&y0_b),
                    creator_yard_id: Some(y0_b.clone()),
                    creator_label_zh: "乙厂".into(),
                    hull_class: None,
                    yard_scale: None,
                    frontier: TechFrontier::ThermalSuperconductors,
                    tech_gen: 3,
                    quality_bonus_bp: 820,
                    specs_snapshot: None,
                    created_day: 500,
                    shared_unlock_day: 950,
                    unlocked_diffused: false,
                    royalty_bp: STATUTORY_TECH_ROYALTY_BP,
                    times_licensed_builds: 0,
                    cumulative_royalties_paid: Milli::ZERO,
                },
            );
        }

        // Publish diverse open RFQs across both polities:
        // - Corvette (hits shared certified blueprints + locked own blueprint)
        // - Destroyer (hits static_baseline + SubsystemBreakthrough)
        // - Freighter (civilian hull static_baseline with civilian T3 floors)
        // - Battleship (no eligible non-shutdown Capital yard -> fallback path)
        // - empire_1 Corvette (pure static_baseline with no shared tech book)
        let rfq_specs: Vec<(&str, &str, RfqSpec)> = vec![
            (
                "empire_0",
                "护卫舰批量竞标",
                RfqSpec {
                    hull_class: HullClass::Corvette,
                    quantity: 2,
                    min_armor_milli: 20_000,
                    min_firepower_milli: 25_000,
                    min_delta_v_milli: 2_500,
                    max_crew_nominal: 0,
                    deadline_day: 900,
                    price_cap_per_ship: Milli::from_int(6_000),
                },
            ),
            (
                "empire_0",
                "巡洋舰共享蓝图竞标",
                RfqSpec {
                    hull_class: HullClass::Cruiser,
                    quantity: 1,
                    min_armor_milli: cruiser_t2.armor_milli / 2,
                    min_firepower_milli: cruiser_t2.firepower_milli / 2,
                    min_delta_v_milli: cruiser_t2.delta_v_milli / 2,
                    max_crew_nominal: 0,
                    deadline_day: 1_200,
                    price_cap_per_ship: Milli::from_int(25_000),
                },
            ),
            (
                "empire_0",
                "驱逐舰静态基线竞标",
                RfqSpec {
                    hull_class: HullClass::Destroyer,
                    quantity: 1,
                    min_armor_milli: 30_000,
                    min_firepower_milli: 35_000,
                    min_delta_v_milli: 2_500,
                    max_crew_nominal: 0,
                    deadline_day: 950,
                    price_cap_per_ship: Milli::from_int(12_000),
                },
            ),
            (
                "empire_0",
                "民用货船基线竞标",
                RfqSpec {
                    hull_class: HullClass::Freighter,
                    quantity: 1,
                    min_armor_milli: 0,
                    min_firepower_milli: 0,
                    min_delta_v_milli: 1_500,
                    max_crew_nominal: 0,
                    deadline_day: 950,
                    price_cap_per_ship: Milli::from_int(9_000),
                },
            ),
            (
                "empire_0",
                "战列舰无适格船台回退",
                RfqSpec {
                    hull_class: HullClass::Battleship,
                    quantity: 1,
                    min_armor_milli: 50_000,
                    min_firepower_milli: 60_000,
                    min_delta_v_milli: 2_000,
                    max_crew_nominal: 0,
                    deadline_day: 1_200,
                    price_cap_per_ship: Milli::from_int(40_000),
                },
            ),
            (
                "empire_1",
                "邻国护卫舰基线竞标",
                RfqSpec {
                    hull_class: HullClass::Corvette,
                    quantity: 1,
                    min_armor_milli: 18_000,
                    min_firepower_milli: 22_000,
                    min_delta_v_milli: 2_000,
                    max_crew_nominal: 0,
                    deadline_day: 900,
                    price_cap_per_ship: Milli::from_int(6_000),
                },
            ),
        ];

        let mut tender_ids = Vec::new();
        for (pid, title, spec) in rfq_specs {
            let tid = publish_rfq(&mut world, pid, title.into(), spec).expect("publish_rfq");
            tender_ids.push((pid.to_string(), tid));
        }

        // Force stale sentinel anchors on all tenders so refresh must overwrite every eligible one
        // and trigger fallback on the Battleship tender.
        for (_, tid) in &tender_ids {
            if let Some(t) = world.contracts.tenders.get_mut(tid) {
                t.npc_anchor.npc_id = "regional_yard:stale_sentinel".into();
                t.npc_anchor.unit_price = Milli::from_int(999_999);
            }
        }
        if let Some(sb) = world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .get_mut("empire_0")
        {
            sb.tender_shared_entry_by_id.clear();
        }

        // Compute single-quote oracle BEFORE parallel batch refresh (pure read on `&WorldV2`).
        let oracle: Vec<(String, String, Option<(NpcShipyardQuote, Option<String>)>)> = tender_ids
            .iter()
            .map(|(pid, tid)| {
                let spec = &world.contracts.tenders[tid].spec;
                let expected =
                    best_domestic_regional_rfq_quote(&world, pid, spec, world.clock.day);
                (pid.clone(), tid.clone(), expected)
            })
            .collect();

        // Sanity check: oracle actually exercises shared-own, shared-licensed, static_baseline, and None!
        assert!(oracle[0].2.is_some(), "Corvette RFQ must get a regional quote");
        assert_eq!(
            oracle[1].2.as_ref().and_then(|(_, eid)| eid.as_deref()),
            Some("sh_cert_04_corp_cruiser"),
            "Cruiser RFQ must license unlocked corp blueprint across competing Medium yards"
        );
        assert!(oracle[2].2.is_some(), "Destroyer RFQ must get a regional quote");
        assert!(oracle[3].2.is_some(), "Freighter RFQ must get a regional quote");
        assert!(oracle[4].2.is_none(), "Battleship RFQ must have no eligible non-shutdown yard");
        assert!(oracle[5].2.is_some(), "empire_1 Corvette RFQ must get a regional quote");

        let all_polities = vec!["empire_0".to_string(), "empire_1".to_string()];
        refresh_all_open_rfq_regional_anchors_parallel(&mut world, &all_polities);

        for (pid, tid, expected_opt) in oracle {
            let tender = &world.contracts.tenders[&tid];
            let actual_shared = world
                .contracts
                .regional_shipyards
                .tech_sharing_by_polity
                .get(&pid)
                .and_then(|sb| sb.tender_shared_entry_by_id.get(&tid))
                .cloned();
            match expected_opt {
                Some((expected_quote, expected_shared)) => {
                    assert_eq!(
                        serde_json::to_value(&tender.npc_anchor).unwrap(),
                        serde_json::to_value(&expected_quote).unwrap(),
                        "Parallel batch npc_anchor must be 100% bit-identical to best_domestic_regional_rfq_quote for {pid}/{tid}"
                    );
                    assert_eq!(
                        actual_shared, expected_shared,
                        "Parallel batch tender_shared_entry_by_id must be 100% identical for {pid}/{tid}"
                    );
                }
                None => {
                    assert!(
                        !tender.npc_anchor.npc_id.starts_with("regional_yard:"),
                        "Stale regional anchor on {pid}/{tid} must fall back to non-regional anchor"
                    );
                    assert_eq!(
                        actual_shared, None,
                        "Fallback tender {pid}/{tid} must clear tender_shared_entry_by_id"
                    );
                }
            }
        }
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn regional_shipyard_delivery_resolves_live_house_polity_and_preserves_ledger_i1() {
        let mut world = make_p4b_world("p4b_rehome_delivery_i1");
        let fief_pid = setup_industrial_delegated_planet(&mut world, "empire_0", 0, true, 6, 5_000);
        let fief_sys = world.galaxy.planets[&fief_pid].system_id.clone();
        let house_id = world
            .governance
            .houses
            .values()
            .find(|h| h.planet_id == fief_pid)
            .map(|h| h.id.clone())
            .expect("noble house on fief planet");

        // Build a regional shipyard on `fief_pid` under `empire_0`.
        let yard_id = "reg_yard_rehome_test".to_string();
        let specs = world
            .assets
            .ships
            .values()
            .next()
            .expect("existing ship specs")
            .specs
            .clone();
        world.contracts.regional_shipyards.yards.insert(
            yard_id.clone(),
            RegionalShipyard {
                yard_id: yard_id.clone(),
                name_zh: "边疆家族船厂".into(),
                planet_id: fief_pid.clone(),
                system_id: fief_sys.clone(),
                polity_id: "empire_0".into(),
                sponsor_kind: RegionalYardSponsorKind::NobleHouse,
                sponsor_house_id: Some(house_id.clone()),
                sponsor_gov_id: None,
                max_yard_scale: YardScale::Small,
                slipway_bays: 2,
                proficiency_bp_by_scale: BTreeMap::from([(YardScale::Small, 10_000)]),
                specialization: RegionalYardSpecialization::EscortScreen,
                is_shutdown_by_crown: false,
                active_jobs: vec![
                    RegionalBuildJob {
                        job_id: "job_moved_house".into(),
                        customer: RegionalBuildCustomer::NobleRetinue {
                            house_id: house_id.clone(),
                            planet_id: fief_pid.clone(),
                        },
                        hull_class: HullClass::Corvette,
                        yard_scale: YardScale::Small,
                        ship_name: "转籍护卫舰".into(),
                        specs: specs.clone(),
                        shared_tech_entry_id: None,
                        price_paid: Milli::from_int(1_000),
                        total_labor: 1,
                        completed_labor: 1,
                        started_day: 0,
                    },
                    RegionalBuildJob {
                        job_id: "job_dissolved_house".into(),
                        customer: RegionalBuildCustomer::NobleRetinue {
                            house_id: "house_already_dissolved".into(),
                            planet_id: fief_pid.clone(),
                        },
                        hull_class: HullClass::Corvette,
                        yard_scale: YardScale::Small,
                        ship_name: "无主充公护卫舰".into(),
                        specs,
                        shared_tech_entry_id: None,
                        price_paid: Milli::from_int(1_000),
                        total_labor: 1,
                        completed_labor: 1,
                        started_day: 0,
                    },
                ],
                completed_deliveries: 0,
                rd_contribution_bp: 0,
                rd_progress_milli: 0,
                innovations_count: 0,
                local_tech_gen: 1,
                royalties_earned: Milli::ZERO,
                royalties_paid: Milli::ZERO,
                deliveries_this_month_by_scale: BTreeMap::new(),
                idle_months_by_scale: BTreeMap::new(),
                founded_day: 0,
            },
        );

        // Re-home the noble house, its planet, and its existing private fleet(s) to `empire_1`
        // while leaving `yard.polity_id == "empire_0"` to simulate a mid-build secession or
        // cross-polity contract completion!
        world.governance.houses.get_mut(&house_id).unwrap().polity_id = "empire_1".into();
        world.galaxy.planets.get_mut(&fief_pid).unwrap().owner_polity = Some("empire_1".into());
        let moved_fids: Vec<String> = world.polities["empire_0"]
            .fleets
            .iter()
            .filter(|(_, f)| f.owner_house.as_deref() == Some(house_id.as_str()))
            .map(|(fid, _)| fid.clone())
            .collect();
        for fid in moved_fids {
            if let Some(mut fl) = world.polities.get_mut("empire_0").unwrap().fleets.remove(&fid) {
                fl.owner_polity = "empire_1".into();
                world.polities.get_mut("empire_1").unwrap().fleets.insert(fid, fl);
            }
        }
        if let Some(pool) = world
            .polities
            .get_mut("empire_0")
            .and_then(|p| p.pop_pools.remove(&fief_pid))
        {
            world
                .polities
                .get_mut("empire_1")
                .unwrap()
                .pop_pools
                .insert(fief_pid.clone(), pool);
        }

        step_regional_shipyards_day(&mut world).unwrap();

        // 1. `empire_0` MUST NOT gain any duplicate fleet pointing to `house_id`!
        let emp0_has_house = world.polities["empire_0"]
            .fleets
            .values()
            .any(|f| f.owner_house.as_deref() == Some(house_id.as_str()));
        assert!(
            !emp0_has_house,
            "stale yard.polity_id must never spawn a duplicate house fleet inside the old polity"
        );
        let emp1_has_house = world.polities["empire_1"]
            .fleets
            .values()
            .any(|f| f.owner_house.as_deref() == Some(house_id.as_str()));
        assert!(
            emp1_has_house,
            "completed NobleRetinue ship must be delivered to the house's live polity"
        );
        // 2. Dissolved house job must fall back cleanly to live planet polity (`OwnerId::Polity("empire_1")`),
        //    never spawning an orphaned `OwnerId::NobleHouse("house_already_dissolved")` ship!
        assert!(
            !world
                .assets
                .ships
                .values()
                .any(|s| s.owner == OwnerId::NobleHouse("house_already_dissolved".into())),
            "dissolved house job must not spawn a ghost NobleHouse ship"
        );

        // 3. `on_planet_conquered` must transfer the regional shipyard's `polity_id` too!
        crate::v2::governance::on_planet_conquered(&mut world, &fief_pid, Some("empire_1"), "empire_0")
            .unwrap();
        assert_eq!(
            world.contracts.regional_shipyards.yards[&yard_id].polity_id,
            "empire_0"
        );

        // 4. Parallel military logistics + full ledger invariants must stay 100% conserved!
        let _ = crate::v2::military::step_military_day(&mut world);
        world.ledger.verify_invariants().unwrap();
    }
}
