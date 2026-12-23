//! Shared authoritative data structures for StarCompany V2 asymmetric two-player simulation
//! (Space Lord [Stellaris × CK3 × Victoria 3] × Chartered Monopoly Corporation).
//!
//! Strict engineering invariants:
//! - Deterministic `BTreeMap`/`BTreeSet` only (zero `HashMap` iteration).
//! - All monetary, stock, combat, and galaxy geometry fields use pure integer `Milli(i64)` / `i64` / `i32`.
//! - No `Uuid::new_v4()`: every authoritative ID comes from `IdAllocator`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::milli::Milli;

pub const V2_SCHEMA_VERSION: u32 = 2;
pub const GALAXY_GEN_VERSION: u32 = 1;
pub const PERSONS_PER_POP: i64 = 10;
pub const BASELINE_COLONY_POP: i64 = 2000;
pub const DAYS_PER_MONTH_V2: u64 = 30;

pub type PolityId = String;
pub type CorpId = String;
pub type SystemId = String;
pub type PlanetId = String;
pub type DepositId = String;
pub type ContractId = String;
pub type DeliveryLotId = String;
pub type HouseId = String;
pub type CharId = String;
pub type FleetId = String;
pub type ShipId = String;
pub type BlueprintId = String;
pub type CompanyId = String;

/// Deterministic ID sequence persisted inside `WorldV2` (zero `Uuid::new_v4()`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IdAllocator {
    pub next: u64,
}

impl IdAllocator {
    pub fn new() -> Self {
        Self { next: 1 }
    }

    pub fn alloc(&mut self, prefix: &str) -> String {
        let id = self.next;
        self.next += 1;
        format!("{prefix}_{id}")
    }
}

/// Deterministic `xoshiro256**` PRNG seeded via `SplitMix64(fnv1a64(seed || domain))`.
#[derive(Debug, Clone)]
pub struct DetRng {
    s: [u64; 4],
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

impl DetRng {
    pub fn from_parts(seed: &str, domain: &str, salt: u64) -> Self {
        let mut h = fnv1a64(seed.as_bytes());
        h ^= fnv1a64(domain.as_bytes()).wrapping_mul(0x9e3779b97f4a7c15);
        h = h.wrapping_add(salt.wrapping_mul(0xbf58476d1ce4e5b9));
        let mut x = h;
        let mut next_sm = || {
            x = x.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        };
        let mut s = [next_sm(), next_sm(), next_sm(), next_sm()];
        if s == [0, 0, 0, 0] {
            s[0] = 1;
        }
        Self { s }
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = (self.s[1].wrapping_mul(5)).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    pub fn range_u64(&mut self, lo: u64, hi_inclusive: u64) -> u64 {
        if hi_inclusive <= lo {
            return lo;
        }
        let span = hi_inclusive - lo + 1;
        lo + (self.next_u64() % span)
    }

    pub fn range_i64(&mut self, lo: i64, hi_inclusive: i64) -> i64 {
        if hi_inclusive <= lo {
            return lo;
        }
        let span = (hi_inclusive as i128 - lo as i128 + 1) as u64;
        lo + (self.next_u64() % span) as i64
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

// ============================= Seats & Commands =============================

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Seat {
    Lord { polity_id: PolityId },
    Corp { corp_id: CorpId },
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ControllerKind {
    Human { session_id: Option<String> },
    Ai { profile: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockMode {
    CoopFlexible,
    TimedLease,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimClock {
    pub day: u64,
    pub start_year: i32,
}

impl SimClock {
    pub fn month_index(&self) -> u32 {
        (self.day / DAYS_PER_MONTH_V2) as u32
    }

    pub fn day_of_month(&self) -> u32 {
        ((self.day % DAYS_PER_MONTH_V2) + 1) as u32
    }

    pub fn format_date(&self) -> String {
        let total_months = self.day / DAYS_PER_MONTH_V2;
        let years = (total_months / 12) as i32;
        let month = (total_months % 12) + 1;
        let day = (self.day % DAYS_PER_MONTH_V2) + 1;
        format!("{:04}.{:02}.{:02}", self.start_year + years, month, day)
    }
}

// ============================= Ledger & Assets =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscrowSubAccount {
    Advance,
    Progress,
    Retention,
    PerformanceBond,
    SecurityReserve,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "val", rename_all = "snake_case")]
pub enum AccountId {
    Polity(PolityId),
    Corp(CorpId),
    NpcEco(CompanyId),
    Households(PolityId),
    LocalAdmin(PlanetId),
    NobleHouse(HouseId),
    GovernorEstate(CharId),
    Escrow {
        contract_id: ContractId,
        sub: EscrowSubAccount,
    },
    External,
}

/// Strictly enumerated monetary sources/sinks permitted to interact with `AccountId::External`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalTxKind {
    Genesis,
    TradeGate,
    WarBond,
    BondService,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "val", rename_all = "snake_case")]
pub enum OwnerId {
    Polity(PolityId),
    Corp(CorpId),
    NpcEco(CompanyId),
    NobleHouse(HouseId),
    Market(PolityId),
    InternationalMarket,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "val", rename_all = "snake_case")]
pub enum LocationId {
    System(SystemId),
    Depot(SystemId),
    InTransit { from: SystemId, to: SystemId },
    TradeGate,
}

/// Deterministic JSON serde helper for `BTreeMap<K, V>` with non-string struct/enum keys.
pub mod map_as_vec {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    pub fn serialize<K: Serialize, V: Serialize, S: Serializer>(
        map: &BTreeMap<K, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let pairs: Vec<(&K, &V)> = map.iter().collect();
        pairs.serialize(serializer)
    }

    pub fn deserialize<'de, K: Deserialize<'de> + Ord, V: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<K, V>, D::Error> {
        let pairs: Vec<(K, V)> = Vec::deserialize(deserializer)?;
        Ok(pairs.into_iter().collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemKey {
    pub item_id: String,
    #[serde(default)]
    pub process_id: Option<String>,
}

impl ItemKey {
    pub fn resource(id: impl Into<String>) -> Self {
        Self {
            item_id: id.into(),
            process_id: None,
        }
    }

    pub fn part(id: impl Into<String>, process_id: impl Into<String>) -> Self {
        Self {
            item_id: id.into(),
            process_id: Some(process_id.into()),
        }
    }
}

// ============================= Galaxy & Planets =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GalaxySpec {
    pub map_seed: String,
    pub system_count: u16,
    pub empire_count: u8,
    #[serde(default)]
    pub use_static_test_map: bool,
}

impl Default for GalaxySpec {
    fn default() -> Self {
        Self {
            map_seed: "starcompany_48_4".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapGenReport {
    pub gen_version: u32,
    pub map_seed: String,
    pub map_hash: String,
    pub system_count: u16,
    pub empire_count: u8,
    pub attempts: u32,
    pub used_fallback: bool,
    pub intersections: u32,
    pub connected: bool,
    pub gini_bp: u32,
    pub max_per_res_spread_bp: u32,
    pub chokepoint_count: u32,
    pub min_capital_hops: u32,
    /// Milky-Way spiral galaxy topology parameters (used by pure-display Canvas nebula backdrop).
    #[serde(default)]
    pub spiral_arms: u8,
    #[serde(default)]
    pub spiral_base_angle_milli: i32,
    #[serde(default)]
    pub spiral_twist_milli: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColonizationStage {
    Unexplored,
    Claimed,
    Colony { months_left: u32 },
    Operational,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDeposit {
    pub id: DepositId,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub resource_id: String,
    /// Remaining reserve in Milli units (finite over long horizon, replenished slowly or large pool).
    pub remaining_reserve: Milli,
    /// Base monthly extraction capacity at infra level 1 (Milli units).
    pub base_capacity: Milli,
    /// 1..=3
    pub infra_level: u8,
    /// High-value frontier richness multiplier in bp (10000 = 1.0x, 25000 = 2.5x).
    pub richness_bp: u32,
    pub concession_id: Option<ContractId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanetDistrictKind {
    City,
    Mining,
    Energy,
    Agri,
}

impl PlanetDistrictKind {
    pub const ALL: [Self; 4] = [Self::City, Self::Mining, Self::Energy, Self::Agri];

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::City => "城市穹顶",
            Self::Mining => "深层矿区",
            Self::Energy => "聚变电网",
            Self::Agri => "生态农穹",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanetBuildingKind {
    AlloyFoundry,
    ConsumerPlant,
    LuxuryAtelier,
    HiTechFab,
    GasHarvester,
    AdminSpire,
    ResearchAcademy,
    PlanetaryFortress,
}

impl PlanetBuildingKind {
    pub const ALL: [Self; 8] = [
        Self::AlloyFoundry,
        Self::ConsumerPlant,
        Self::LuxuryAtelier,
        Self::HiTechFab,
        Self::GasHarvester,
        Self::AdminSpire,
        Self::ResearchAcademy,
        Self::PlanetaryFortress,
    ];

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::AlloyFoundry => "星舰合金铸造厂",
            Self::ConsumerPlant => "轻工消费品厂",
            Self::LuxuryAtelier => "贵族奢侈品工坊",
            Self::HiTechFab => "复合超导精密厂",
            Self::GasHarvester => "星云稀有气提炼塔",
            Self::AdminSpire => "帝国行政官邸",
            Self::ResearchAcademy => "行星科研学院",
            Self::PlanetaryFortress => "行星堡垒军营",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanetDevFocus {
    #[default]
    Balanced,
    Extraction,
    Industry,
    Civic,
    Fortress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanetBuildTarget {
    District { district: PlanetDistrictKind },
    Building { building: PlanetBuildingKind },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetBuildJob {
    pub id: String,
    pub target: PlanetBuildTarget,
    pub months_left: u8,
    pub total_months: u8,
    pub cost_paid: Milli,
    /// `"crown"` | `"noble:<name>"` | `"governor:<name>"`
    pub funded_by: String,
}

/// Per-planet independent tax archive (Victoria 3 × CK3 local taxation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetTaxPolicy {
    /// When `true`, inherits the polity's default poll tax tier & consumption tax list.
    #[serde(default = "default_true_flag")]
    pub use_empire_default: bool,
    #[serde(default = "default_medium_poll")]
    pub poll_tax_tier: PollTaxTier,
    /// Local industrial & commercial value-added tax rate in bp (500..=3500, default 1500 = 15%).
    #[serde(default = "default_industry_tax_bp")]
    pub industry_tax_bp: u16,
    #[serde(default)]
    pub consumption_tax_goods: BTreeSet<String>,
}

fn default_true_flag() -> bool {
    true
}
fn default_medium_poll() -> PollTaxTier {
    PollTaxTier::Medium
}
fn default_industry_tax_bp() -> u16 {
    1_500
}

impl Default for PlanetTaxPolicy {
    fn default() -> Self {
        Self {
            use_empire_default: true,
            poll_tax_tier: PollTaxTier::Medium,
            industry_tax_bp: 1_500,
            consumption_tax_goods: BTreeSet::new(),
        }
    }
}

/// Monthly calculated planetary macroeconomic & employment telemetry (pure Rust).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetEconomySnapshot {
    pub jobs_total: i64,
    pub labor_available: i64,
    pub employment_bp: u32,
    pub housing_cap: i64,
    pub monthly_gdp: Milli,
    pub net_food: Milli,
    pub net_energy: Milli,
    pub net_consumer: Milli,
    pub pop_growth_delta: i64,
    pub shortage_tags: Vec<String>,
    pub production: BTreeMap<String, Milli>,
    pub consumption: BTreeMap<String, Milli>,
}

/// Hardcore planetary farming / development state ("种田" districts, factories, queue & AI intent).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetDevelopment {
    pub max_districts: u16,
    pub districts: BTreeMap<PlanetDistrictKind, u16>,
    pub buildings: Vec<PlanetBuildingKind>,
    pub queue: Vec<PlanetBuildJob>,
    #[serde(default)]
    pub focus: PlanetDevFocus,
    #[serde(default)]
    pub last_ai_note: String,
    #[serde(default)]
    pub economy: PlanetEconomySnapshot,
}

impl Default for PlanetDevelopment {
    fn default() -> Self {
        Self {
            max_districts: 12,
            districts: BTreeMap::new(),
            buildings: Vec::new(),
            queue: Vec::new(),
            focus: PlanetDevFocus::Balanced,
            last_ai_note: String::new(),
            economy: PlanetEconomySnapshot::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetNode {
    pub id: PlanetId,
    pub system_id: SystemId,
    pub name: String,
    pub planet_class: String,
    pub habitable: bool,
    pub stage: ColonizationStage,
    pub owner_polity: Option<PolityId>,
    /// Pop units (1 pop = `PERSONS_PER_POP` = 10 residents).
    pub population: i64,
    /// Planet infrastructure multiplier in bp (10000 = 1.0x, grows via Noble reinvestment or Academy).
    pub infra_score_bp: u32,
    pub stability_bp: i32,
    pub happiness_bp: i32,
    pub crime_bp: i32,
    pub deposits: Vec<DepositId>,
    #[serde(default)]
    pub dev: PlanetDevelopment,
    #[serde(default)]
    pub tax: PlanetTaxPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemNode {
    pub id: SystemId,
    pub name: String,
    /// Pure integer coordinates in `[0, 12000] x [0, 8000]`.
    pub x: i32,
    pub y: i32,
    pub star_class: String,
    pub neighbors: Vec<SystemId>,
    pub owner_polity: Option<PolityId>,
    pub occupied_by: Option<PolityId>,
    pub starbase_hp: i64,
    pub starbase_max_hp: i64,
    pub is_chokepoint: bool,
    pub is_contested_frontier: bool,
    pub engagement_width: u32,
    pub blockaded_days: u32,
    pub planet_ids: Vec<PlanetId>,
    pub surveyed_by: BTreeSet<PolityId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GalaxyState {
    pub systems: BTreeMap<SystemId, SystemNode>,
    pub planets: BTreeMap<PlanetId, PlanetNode>,
    pub deposits: BTreeMap<DepositId, ResourceDeposit>,
    pub report: MapGenReport,
}

// ============================= Victoria 3 Economy & Tariffs =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PollTaxTier {
    VeryLow,
    Low,
    Medium,
    High,
    VeryHigh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TariffPolicy {
    Encourage,
    Balanced,
    Protect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceTariffConfig {
    pub import_policy: TariffPolicy,
    pub export_policy: TariffPolicy,
    /// Fine-grained signed bp: e.g. -2000 (20% import subsidy) .. +5000 (50% protective tariff).
    pub import_bp: i32,
    /// Fine-grained signed bp: e.g. -1500 (15% export rebate) .. +5000 (50% export restriction).
    pub export_bp: i32,
    /// When `true`, blocks international import of this specific commodity.
    #[serde(default)]
    pub import_embargo: bool,
    /// When `true`, blocks international export of this specific commodity.
    #[serde(default)]
    pub export_embargo: bool,
}

impl Default for ResourceTariffConfig {
    fn default() -> Self {
        Self {
            import_policy: TariffPolicy::Balanced,
            export_policy: TariffPolicy::Balanced,
            import_bp: 1000,
            export_bp: 1000,
            import_embargo: false,
            export_embargo: false,
        }
    }
}

/// 4-way planetary resource disposition for state-operated deposits (`sum of 3 ratios == 10000 bp` unless franchised).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetaryResourceRouting {
    pub depot_system_id: SystemId,
    pub store_depot_bp: u16,
    pub sell_domestic_bp: u16,
    pub export_intl_bp: u16,
}

impl Default for PlanetaryResourceRouting {
    fn default() -> Self {
        Self {
            depot_system_id: String::new(),
            store_depot_bp: 2000,
            sell_domestic_bp: 6000,
            export_intl_bp: 2000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vic3FiscalPolicy {
    pub poll_tax_tier: PollTaxTier,
    pub consumption_tax_goods: BTreeSet<String>,
    pub tariffs: BTreeMap<String, ResourceTariffConfig>,
    pub planet_routing: BTreeMap<PlanetId, PlanetaryResourceRouting>,
    pub rd_monthly_subsidy: Milli,
}

impl Default for Vic3FiscalPolicy {
    fn default() -> Self {
        let mut tariffs = BTreeMap::new();
        for res in [
            "minerals",
            "energy",
            "food",
            "rare_gas",
            "alloys",
            "consumer_goods",
            "luxury_goods",
            "composites",
            "superconductors",
            "armor_plate",
        ] {
            tariffs.insert(res.to_string(), ResourceTariffConfig::default());
        }
        Self {
            poll_tax_tier: PollTaxTier::Medium,
            consumption_tax_goods: BTreeSet::new(),
            tariffs,
            planet_routing: BTreeMap::new(),
            rd_monthly_subsidy: Milli::ZERO,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketBook {
    /// Current price per unit in `Milli` (e.g., 2.0 trade = Milli(2000)).
    pub prices: BTreeMap<String, Milli>,
    pub base_prices: BTreeMap<String, Milli>,
    pub monthly_supply: BTreeMap<String, Milli>,
    pub monthly_demand: BTreeMap<String, Milli>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DualMarketState {
    pub domestic: BTreeMap<PolityId, MarketBook>,
    pub international: MarketBook,
    pub price_history_index_bp: Vec<u32>,
    pub trade_gate_interventions: u32,
}

// ============================= Imperial Charter =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharterProposal {
    pub id: String,
    pub proposer: Seat,
    pub corp_tax_bp: u16,
    pub profit_share_bp: u16,
    pub audit_right: bool,
    pub reserved_labor_bp: u16,
    pub arms_export: bool,
    pub created_day: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImperialCharter {
    pub corp_tax_bp: u16,
    pub pending_tax_bp: Option<(u16, u64)>,
    pub profit_share_bp: u16,
    pub audit_right: bool,
    pub reserved_labor_bp: u16,
    pub arms_export: bool,
    pub last_tax_change_day: u64,
    pub pending_proposal: Option<CharterProposal>,
}

impl Default for ImperialCharter {
    fn default() -> Self {
        Self {
            corp_tax_bp: 2000,       // 20%
            pending_tax_bp: None,
            profit_share_bp: 1500,   // 15% state profit share
            audit_right: true,
            reserved_labor_bp: 2000, // 20% shipyard/core labor protected from draft
            arms_export: false,
            last_tax_change_day: 0,
            pending_proposal: None,
        }
    }
}

// ============================= CK Governance =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum PlanetGovernance {
    DirectRule,
    FeudalFief { house_id: HouseId, due_bp: u16 },
    AppointedGov { gov_id: CharId, salary: Milli },
    Vacancy { since_month: u32 },
    Revolt { house_id: HouseId, since_month: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HouseStance {
    Loyal,
    Restive,
    Defiant,
    Ultimatum { deadline_month: u32 },
    Revolting,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NobleHouse {
    pub id: HouseId,
    pub polity_id: PolityId,
    pub name: String,
    pub crest_color: String,
    pub planet_id: PlanetId,
    pub head_name: String,
    pub generation: u16,
    pub handovers_completed: u16,
    pub next_handover_month: u32,
    pub loyalty_bp: i32,
    pub stance: HouseStance,
    pub defiant_months: u16,
    pub appease_count: u8,
    pub honors_bp: i32,
    pub tax_arrears: Milli,
    pub last_monthly_retention: Milli,
    pub fleet_id: Option<FleetId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Governor {
    pub id: CharId,
    pub polity_id: PolityId,
    pub name: String,
    pub planet_id: PlanetId,
    pub appointed_month: u32,
    pub term_end_month: u32,
    /// Hidden from player views!
    pub death_month: u32,
    /// Hidden true greed in bp (600..=2400).
    pub greed_bp: u16,
    pub ability_bp: u16,
    pub loyalty_bp: i32,
    /// Audit evidence accumulated (Milli currency equivalent proven).
    pub proven_illicit: Milli,
    pub cumulative_skim: Milli,
    pub last_month_skim: Milli,
    pub audited_reveal_month: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovCandidate {
    pub id: CharId,
    pub name: String,
    pub ability_bp: u16,
    /// Hidden true greed; UI only sees trait hint!
    pub greed_bp: u16,
    pub trait_hint: String,
    pub expected_salary: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickbackDemand {
    pub id: String,
    pub planet_id: PlanetId,
    pub gov_id: CharId,
    pub gov_name: String,
    pub concession_id: ContractId,
    pub bribe_amount: Milli,
    pub royalty_evasion_bp: u16,
    pub created_month: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HouseDealOffer {
    pub id: String,
    pub house_id: HouseId,
    pub house_name: String,
    pub planet_id: PlanetId,
    pub is_arms_contraband: bool,
    pub ship_role: String,
    pub hull_class: HullClass,
    pub reward_trade: Milli,
    pub expires_day: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetGovRecord {
    pub planet_id: PlanetId,
    pub governance: PlanetGovernance,
    pub cached_hops: u32,
    pub effective_hops: u32,
    pub blockade_hysteresis_months: u8,
    pub turnover_penalty_months: u8,
    pub kickback_refused_months: u8,
    pub last_tax_gross: Milli,
    pub last_tax_remitted: Milli,
    pub last_admin_cost: Milli,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GovernanceBook {
    pub planets: BTreeMap<PlanetId, PlanetGovRecord>,
    pub houses: BTreeMap<HouseId, NobleHouse>,
    pub governors: BTreeMap<CharId, Governor>,
    pub candidates: Vec<GovCandidate>,
    pub candidate_refresh_month: u32,
    /// EMA of actual governor tenure in months (scaled x1000, default 24_000 = 24 months).
    pub lord_tenure_ema_milli: i64,
    pub tyranny_bp: i32,
    pub tyranny_months_left: u32,
    pub last_revolt_month: Option<u32>,
    pub active_kickbacks: Vec<KickbackDemand>,
    pub active_house_deals: Vec<HouseDealOffer>,
}

// ============================= Military, Ships & Blueprints =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HullClass {
    Corvette,
    Destroyer,
    Cruiser,
    Battleship,
    Mining,
    Freighter,
    Colony,
}

impl HullClass {
    pub fn command_size(self) -> u32 {
        match self {
            HullClass::Corvette => 1,
            HullClass::Destroyer => 2,
            HullClass::Cruiser => 4,
            HullClass::Battleship => 8,
            HullClass::Mining | HullClass::Freighter | HullClass::Colony => 1,
        }
    }

    pub fn is_small_screen(self) -> bool {
        matches!(self, HullClass::Corvette | HullClass::Destroyer)
    }

    pub fn is_capital(self) -> bool {
        matches!(self, HullClass::Cruiser | HullClass::Battleship)
    }

    pub fn base_crew_nominal(self) -> u32 {
        match self {
            HullClass::Corvette => 40,
            HullClass::Destroyer => 90,
            HullClass::Cruiser => 200,
            HullClass::Battleship => 450,
            HullClass::Mining | HullClass::Freighter => 20,
            HullClass::Colony => 50,
        }
    }
}

/// Installed component inside a modular hull slot on a V2 ship blueprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintSlotInstallV2 {
    pub slot_id: String,
    pub component_id: String,
}

/// Authoritative hull slot definition (pure-integer coordinates & zone rule).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HullSlotDefV2 {
    pub slot_id: String,
    /// "stern" | "internal" | "exterior" | "hardpoint"
    pub zone: String,
    pub label: String,
    pub x: i32,
    pub y: i32,
}

/// Pure-integer engineering stats frozen at `SaveBlueprint` (zero `f64` in combat/procurement!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenShipSpecs {
    pub hull_class: HullClass,
    pub dry_mass_milli: i64,
    pub wet_mass_milli: i64,
    pub accel_milli: i64,
    pub delta_v_milli: i64,
    pub armor_milli: i64,
    pub firepower_milli: i64,
    pub penetration_milli: i64,
    pub max_hp_milli: i64,
    /// Reliability in bp (0..=10000).
    pub reliability_bp: u32,
    pub crew_nominal: u32,
    pub crew_min: u32,
    pub automation_bp: u32,
    pub supply_per_day_milli: i64,
    pub labor_hours: u32,
    pub material_bom: BTreeMap<String, Milli>,
    pub estimated_cost: Milli,
    // --- Hardcore Engineering 2.0 Extended Telemetry (serde-defaulted for backward compatibility) ---
    #[serde(default)]
    pub max_structural_mass_milli: i64,
    #[serde(default)]
    pub power_gen_milli: i64,
    #[serde(default)]
    pub power_draw_milli: i64,
    #[serde(default)]
    pub heat_gen_milli: i64,
    #[serde(default)]
    pub heat_diss_milli: i64,
    #[serde(default)]
    pub cargo_cap_milli: i64,
    #[serde(default)]
    pub mining_yield_bp: u32,
    #[serde(default)]
    pub colony_speed_bp: u32,
    #[serde(default)]
    pub screen_bonus_bp: u32,
    #[serde(default)]
    pub weapon_doctrine: String,
    /// Required Layer-2 certified component counts (`component_id -> count`).
    #[serde(default)]
    pub part_bom: BTreeMap<String, u32>,
    #[serde(default = "default_true_bool")]
    pub valid: bool,
    #[serde(default)]
    pub validation_errors: Vec<String>,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintV2 {
    pub id: BlueprintId,
    pub owner_corp: CorpId,
    pub name: String,
    pub hull_class: HullClass,
    /// Component choices (thruster/reactor/armor/weapon/avionics/process tier).
    pub thruster_tier: u8,
    pub armor_tier: u8,
    pub weapon_tier: u8,
    pub automation_tier: u8, // 0..=3: cuts crew up to 45%, costs superconductors & power
    pub process_id: String,  // proc_budget_cast | proc_standard | proc_precision_light | proc_mil_spec | proc_cryo_thermal
    #[serde(default)]
    pub slots: Vec<BlueprintSlotInstallV2>,
    #[serde(default)]
    pub prototype_tested: bool,
    /// Series production maturity in bp (0..=10000): cuts build labor up to -22% & adds up to +450bp reliability.
    #[serde(default)]
    pub maturity_bp: u32,
    #[serde(default)]
    pub patent_id: Option<String>,
    pub specs: FrozenShipSpecs,
    pub built_count: u32,
    pub created_day: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipInstance {
    pub id: ShipId,
    pub name: String,
    pub owner: OwnerId,
    pub blueprint_id: BlueprintId,
    pub specs: FrozenShipSpecs,
    pub hp_milli: i64,
    pub crew_assigned: u32,
    /// Training quality in bp (7000..=13000; 10000 = standard).
    pub training_bp: u32,
    pub remaining_dv_milli: i64,
    pub fuel_ratio_bp: u32,
    pub supply_ratio_bp: u32,
    pub location: LocationId,
    pub fleet_id: Option<FleetId>,
    pub damage_remainder: i64,
    pub age_months: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainingCohort {
    pub id: String,
    pub planet_id: PlanetId,
    pub persons: i64,
    pub days_left: u32,
    pub target_training_bp: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemobCohort {
    pub id: String,
    pub planet_id: PlanetId,
    pub persons: i64,
    pub days_left: u32,
}

/// Strictly conserved population pool per planet (all in persons, 1 pop = 10 persons).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanetPopPool {
    pub civilian_persons: i64,
    pub training_persons: i64,
    pub naval_reserve_persons: i64,
    pub demob_persons: i64,
    pub assigned_ship_persons: i64,
    pub training_cohorts: Vec<TrainingCohort>,
    pub demob_cohorts: Vec<DemobCohort>,
    pub monthly_drafted_persons: i64,
}

impl PlanetPopPool {
    pub fn total_persons(&self) -> i64 {
        self.civilian_persons
            + self.training_persons
            + self.naval_reserve_persons
            + self.demob_persons
            + self.assigned_ship_persons
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FleetDoctrine {
    BattleLine,
    RaiderScreen,
    PatrolEscort,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetV2 {
    pub id: FleetId,
    pub name: String,
    pub owner_polity: PolityId,
    pub owner_house: Option<HouseId>,
    pub system_id: SystemId,
    pub route: Vec<SystemId>,
    pub travel_days_left: u32,
    pub ship_ids: Vec<ShipId>,
    pub doctrine: FleetDoctrine,
    pub retreat_threshold_bp: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveBattle {
    pub id: String,
    pub system_id: SystemId,
    pub attacker_polity: PolityId,
    pub defender_polity: PolityId,
    pub started_day: u64,
    pub rounds: u32,
    pub attacker_losses: u32,
    pub defender_losses: u32,
    pub attacker_crew_lost: i64,
    pub defender_crew_lost: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BattleReport {
    pub id: String,
    pub system_id: SystemId,
    pub system_name: String,
    pub attacker_polity: PolityId,
    pub defender_polity: PolityId,
    pub winner_polity: Option<PolityId>,
    pub day: u64,
    pub rounds: u32,
    pub attacker_ships_lost: u32,
    pub defender_ships_lost: u32,
    pub attacker_crew_lost: i64,
    pub defender_crew_lost: i64,
    pub summary: String,
}

// ============================= Contracts: Procurement & Concessions =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfqSpec {
    pub hull_class: HullClass,
    pub quantity: u32,
    pub min_armor_milli: i64,
    pub min_firepower_milli: i64,
    pub min_delta_v_milli: i64,
    pub max_crew_nominal: u32,
    pub deadline_day: u64,
    pub price_cap_per_ship: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpcShipyardQuote {
    pub npc_id: CompanyId,
    pub npc_name: String,
    pub unit_price: Milli,
    pub delivery_days_per_ship: u32,
    pub specs: FrozenShipSpecs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfqTender {
    pub id: ContractId,
    pub buyer_polity: PolityId,
    pub title: String,
    pub spec: RfqSpec,
    pub created_day: u64,
    pub matching_deadline_day: u64,
    pub corp_quote_unit_price: Option<Milli>,
    pub corp_quote_blueprint_id: Option<BlueprintId>,
    pub npc_anchor: NpcShipyardQuote,
    pub is_requisition: bool,
    pub status: RfqStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RfqStatus {
    Open,
    CorpQuoted,
    AwardedToCorp,
    AwardedToNpc,
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryLotStatus {
    Queued,
    InProduction,
    Delivered,
    Defaulted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryLot {
    pub lot_id: DeliveryLotId,
    pub contract_id: ContractId,
    pub unit_price: Milli,
    pub advance_released: bool,
    pub progress_released: bool,
    pub retention_released: bool,
    pub build_job_id: Option<String>,
    pub delivered_ship_id: Option<ShipId>,
    pub status: DeliveryLotStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcurementContract {
    pub id: ContractId,
    pub buyer_polity: PolityId,
    pub seller_is_player_corp: bool,
    pub seller_id: String,
    pub blueprint_id: Option<BlueprintId>,
    pub hull_class: HullClass,
    pub total_price: Milli,
    pub tax_bp_at_award: u16,
    pub deadline_day: u64,
    pub is_requisition: bool,
    pub lots: Vec<DeliveryLot>,
    pub status: ProcurementStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcurementStatus {
    Active,
    Completed,
    Defaulted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConcessionAuction {
    pub id: ContractId,
    pub polity_id: PolityId,
    pub deposit_id: DepositId,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub resource_id: String,
    pub term_months: u32,
    pub min_upfront: Milli,
    pub royalty_bp: u16,
    pub performance_bond: Milli,
    pub opens_month: u32,
    pub closes_month: u32,
    pub corp_bid: Option<(Milli, Milli)>, // (upfront, committed_output)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConcessionStatus {
    Active,
    SuspendedBlockade,
    SuspendedRevolt,
    Depleted,
    Expired,
    Revoked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConcessionContract {
    pub id: ContractId,
    pub polity_id: PolityId,
    pub deposit_id: DepositId,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub resource_id: String,
    pub holder_is_player_corp: bool,
    pub holder_id: String,
    pub holder_name: String,
    pub term_months: u32,
    pub remaining_months: u32,
    pub royalty_bp: u16,
    pub committed_output: Milli,
    pub performance_bond: Milli,
    pub security_reserve: Milli,
    pub underperform_months: u8,
    pub blockaded_days_total: u32,
    pub status: ConcessionStatus,
    pub last_month_output: Milli,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContractBook {
    pub tenders: BTreeMap<ContractId, RfqTender>,
    pub procurements: BTreeMap<ContractId, ProcurementContract>,
    pub auctions: BTreeMap<ContractId, ConcessionAuction>,
    pub concessions: BTreeMap<ContractId, ConcessionContract>,
    pub last_requisition_day: Option<u64>,
    pub consecutive_failed_tenders: u32,
}

// ============================= Diplomacy, Polities & Corp =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiplomaticState {
    Peace,
    Truce { until_month: u32 },
    TradePact,
    War { war_score_bp: i32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolityState {
    pub id: PolityId,
    pub name: String,
    pub color: String,
    pub is_player_lord: bool,
    pub controller: ControllerKind,
    pub capital_system_id: SystemId,
    pub capital_planet_id: PlanetId,
    pub war_bonds_issued: Milli,
    pub war_bond_cap: Milli,
    pub fiscal: Vic3FiscalPolicy,
    pub diplomacy: BTreeMap<PolityId, DiplomaticState>,
    pub pop_pools: BTreeMap<PlanetId, PlanetPopPool>,
    pub fleets: BTreeMap<FleetId, FleetV2>,
    pub last_monthly_tax_revenue: Milli,
    pub last_monthly_tariff_revenue: Milli,
    #[serde(default)]
    pub current_month_tariff_acc: Milli,
    pub last_monthly_expense: Milli,
    pub capital_occupied_months: u32,
    pub insolvent_months: u32,
    pub defeated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicsDomain {
    Magnetoplasma,
    FusionEnergetics,
    RadiativeThermo,
    Electrodynamics,
}

impl PhysicsDomain {
    pub const ALL: [PhysicsDomain; 4] = [
        PhysicsDomain::Magnetoplasma,
        PhysicsDomain::FusionEnergetics,
        PhysicsDomain::RadiativeThermo,
        PhysicsDomain::Electrodynamics,
    ];

    pub fn index(self) -> usize {
        match self {
            PhysicsDomain::Magnetoplasma => 0,
            PhysicsDomain::FusionEnergetics => 1,
            PhysicsDomain::RadiativeThermo => 2,
            PhysicsDomain::Electrodynamics => 3,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            PhysicsDomain::Magnetoplasma => "磁流体与等离子推进定律",
            PhysicsDomain::FusionEnergetics => "高密度聚变与能量转换定律",
            PhysicsDomain::RadiativeThermo => "辐射传热与微通道相变热力学",
            PhysicsDomain::Electrodynamics => "超高速电磁弹道与量子飞控场论",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialFamily {
    Superalloy,
    Nanocomposite,
    Superconductor,
    MetamaterialArmor,
}

impl MaterialFamily {
    pub const ALL: [MaterialFamily; 4] = [
        MaterialFamily::Superalloy,
        MaterialFamily::Nanocomposite,
        MaterialFamily::Superconductor,
        MaterialFamily::MetamaterialArmor,
    ];

    pub fn index(self) -> usize {
        match self {
            MaterialFamily::Superalloy => 0,
            MaterialFamily::Nanocomposite => 1,
            MaterialFamily::Superconductor => 2,
            MaterialFamily::MetamaterialArmor => 3,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            MaterialFamily::Superalloy => "单晶耐热超合金系",
            MaterialFamily::Nanocomposite => "碳纳米与微晶复合材料系",
            MaterialFamily::Superconductor => "高温强场超导晶格系",
            MaterialFamily::MetamaterialArmor => "反应式纳米陶钢装甲系",
        }
    }

    pub fn feed_resource(self) -> &'static str {
        match self {
            MaterialFamily::Superalloy => "alloys",
            MaterialFamily::Nanocomposite => "composites",
            MaterialFamily::Superconductor => "superconductors",
            MaterialFamily::MetamaterialArmor => "armor_plate",
        }
    }
}

/// Empirical measurement point recorded on a Physical Law or Material curve from real prototype testing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmpiricalSamplePoint {
    pub intensity_bp: u16,
    pub tuning_bp: u16,
    pub measured_yield_bp: i64,
    pub day: u64,
}

/// Authoritative Physical Law state (hidden `true_*` constants are NEVER serialized into `SeatView`!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsLawState {
    pub domain: PhysicsDomain,
    /// Hidden per-universe true physical constants derived from `rng_secret`.
    pub true_sweet_spot_bp: i64,
    pub true_gain_slope_bp: i64,
    pub true_instability_knee_bp: i64,
    /// Public fitted model accuracy in bp (2500..=10000).
    pub fit_precision_bp: u32,
    pub allocated_weight_bp: u16,
    pub empirical_test_count: u32,
    pub samples: Vec<EmpiricalSamplePoint>,
}

/// Authoritative Materials Science characterization state (hidden `true_*` constants NEVER leak to `SeatView`!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialScienceState {
    pub family: MaterialFamily,
    /// Hidden per-universe material failure & synthesis constants.
    pub true_stress_ceiling_bp: i64,
    pub true_mass_saving_bp: i64,
    /// Public constitutive characterization fit in bp (2800..=10000).
    pub characterization_bp: u32,
    pub grade_unlocked: u8,
    pub allocated_weight_bp: u16,
    pub empirical_test_count: u32,
    pub samples: Vec<EmpiricalSamplePoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentCategory {
    Thruster,
    Reactor,
    Radiator,
    Weapon,
    Avionics,
    Payload,
}

impl ComponentCategory {
    pub fn allowed_zone(self, subtype: &str) -> &'static str {
        match self {
            ComponentCategory::Thruster => "stern",
            ComponentCategory::Reactor => "internal",
            ComponentCategory::Radiator => "exterior",
            ComponentCategory::Weapon => "hardpoint",
            ComponentCategory::Avionics => "internal",
            ComponentCategory::Payload => match subtype {
                "reactive_armor" => "exterior",
                _ => "internal",
            },
        }
    }

    pub fn governing_law(self) -> PhysicsDomain {
        match self {
            ComponentCategory::Thruster => PhysicsDomain::Magnetoplasma,
            ComponentCategory::Reactor => PhysicsDomain::FusionEnergetics,
            ComponentCategory::Radiator => PhysicsDomain::RadiativeThermo,
            ComponentCategory::Weapon | ComponentCategory::Avionics => {
                PhysicsDomain::Electrodynamics
            }
            ComponentCategory::Payload => PhysicsDomain::RadiativeThermo,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ComponentDevStage {
    Draft,
    BenchTesting { days_left: u32, total_days: u32 },
    NeedsIteration,
    Certified,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentSpecsV2 {
    pub mass_milli: i64,
    pub thrust_milli: i64,
    pub isp_milli: i64,
    pub power_gen_milli: i64,
    pub power_draw_milli: i64,
    pub heat_gen_milli: i64,
    pub heat_diss_milli: i64,
    pub armor_milli: i64,
    pub hp_bonus_milli: i64,
    pub struct_cap_bonus_milli: i64,
    pub firepower_milli: i64,
    pub penetration_milli: i64,
    pub screen_bonus_bp: u32,
    pub accuracy_bonus_bp: i32,
    pub crew_reduction_bp: u32,
    pub fuel_cap_milli: i64,
    pub cargo_cap_milli: i64,
    pub mining_yield_bp: u32,
    pub colony_speed_bp: u32,
    pub reliability_bp: u32,
    pub innovation_score_bp: u32,
    pub unit_labor_hours: u32,
    pub unit_bom: BTreeMap<String, Milli>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentTestReport {
    pub revision_tested: u16,
    pub day: u64,
    pub measured_yield_bp: i64,
    pub predicted_yield_bp: i64,
    pub model_residual_bp: i64,
    pub stress_margin_bp: i64,
    pub law_fit_gain_bp: u32,
    pub material_fit_gain_bp: u32,
    pub tuning_hint: String,
    pub failure_mode: Option<String>,
    pub certified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentDesignV2 {
    pub id: String,
    pub name: String,
    pub category: ComponentCategory,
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
    pub created_day: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatentPolicy {
    OpenLicense,
    ProprietaryMonopoly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatentRecordV2 {
    pub id: String,
    /// "component" | "process" | "ship_platform"
    pub target_kind: String,
    pub target_id: String,
    pub title: String,
    pub innovation_score_bp: u32,
    pub policy: PatentPolicy,
    pub monthly_royalty_est: Milli,
    pub total_royalties_earned: Milli,
    pub months_licensed: u32,
    pub filed_day: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpScienceBook {
    pub basic_monthly_budget: Milli,
    pub materials_monthly_budget: Milli,
    pub physics_laws: BTreeMap<PhysicsDomain, PhysicsLawState>,
    pub materials: BTreeMap<MaterialFamily, MaterialScienceState>,
    pub components: BTreeMap<String, ComponentDesignV2>,
    pub patents: BTreeMap<String, PatentRecordV2>,
    /// Tech diffusion to NPC shipyards from long-running OpenLicense patents (bp).
    pub npc_tech_diffusion_bp: u32,
}

impl Default for CorpScienceBook {
    fn default() -> Self {
        Self {
            basic_monthly_budget: Milli::from_int(120),
            materials_monthly_budget: Milli::from_int(120),
            physics_laws: BTreeMap::new(),
            materials: BTreeMap::new(),
            components: BTreeMap::new(),
            patents: BTreeMap::new(),
            npc_tech_diffusion_bp: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CorpDoctrine {
    #[default]
    VerticalTitan,
    SkunkWorks,
    DefensePrime,
    PatentSyndicate,
    FreeTrader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SmugglingLevel {
    #[default]
    None,
    Discreet,
    Aggressive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchFacilityKind {
    RegionalRefinery,
    ForwardShipyard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchFacilityV2 {
    pub id: String,
    pub planet_id: PlanetId,
    pub system_id: SystemId,
    pub kind: BranchFacilityKind,
    pub level: u8,
    pub built_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopLineState {
    /// "foundry" | "synthetics" | "cleanroom" | "subsystem_line"
    pub id: String,
    pub name: String,
    pub level: u8,
    pub base_daily_labor: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsConvoyV2 {
    pub id: String,
    pub ship_id: Option<ShipId>,
    pub from_system_id: SystemId,
    pub to_system_id: SystemId,
    pub item: ItemKey,
    pub quantity: Milli,
    pub days_left: u32,
    pub total_days: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpTutorialState {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub skipped: bool,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub reward_claimed: bool,
    #[serde(default)]
    pub science_configured: bool,
    #[serde(default)]
    pub prototype_tested: bool,
    #[serde(default)]
    pub blueprint_saved: bool,
    #[serde(default)]
    pub workshop_or_trade_done: bool,
    #[serde(default)]
    pub order_or_build_done: bool,
    #[serde(default)]
    pub patent_or_concession_done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpRdProject {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactoryJobV2 {
    pub id: String,
    /// "foundry" | "synthetics" | "cleanroom" | "subsystem_line"
    #[serde(default = "default_workshop_id")]
    pub workshop_id: String,
    pub item_id: String,
    #[serde(default)]
    pub process_id: Option<String>,
    pub quantity: u32,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub location: LocationId,
}

fn default_workshop_id() -> String {
    "foundry".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipyardJobV2 {
    pub id: String,
    pub blueprint_id: BlueprintId,
    pub contract_id: Option<ContractId>,
    pub lot_id: Option<DeliveryLotId>,
    pub house_deal_id: Option<String>,
    /// "export" | "corp_fleet" | "contract" | "house_deal"
    #[serde(default = "default_deployment_mode")]
    pub deployment_mode: String,
    #[serde(default)]
    pub is_prototype_trial: bool,
    #[serde(default)]
    pub l2_parts_prestocked: u32,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub stage_index: u8,
    pub bom_cost_paid: Milli,
    pub system_id: SystemId,
}

fn default_deployment_mode() -> String {
    "export".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpMonthlyFiling {
    pub month: u32,
    pub revenue: Milli,
    pub cogs: Milli,
    pub wages_and_opex: Milli,
    pub rd_expense: Milli,
    pub gross_profit: Milli,
    pub tax_paid: Milli,
    pub profit_share_paid: Milli,
    pub dividend_payable: Milli,
    pub cash_closing: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpState {
    pub id: CorpId,
    pub name: String,
    pub host_polity_id: PolityId,
    pub hq_system_id: SystemId,
    pub controller: ControllerKind,
    pub shipyard_bays: u32,
    pub labor_per_day_per_bay: u32,
    pub rd_team_capacity: u32,
    pub rd_projects: Vec<CorpRdProject>,
    pub unlocked_tags: BTreeSet<String>,
    pub blueprints: BTreeMap<BlueprintId, BlueprintV2>,
    pub factory_jobs: Vec<FactoryJobV2>,
    pub shipyard_jobs: Vec<ShipyardJobV2>,
    pub monthly_revenue_acc: Milli,
    pub monthly_state_rev_acc: Milli,
    pub monthly_cogs_acc: Milli,
    pub monthly_rd_acc: Milli,
    pub rd_carryforward: Milli,
    pub capex_depreciation: Vec<(u32, Milli)>,
    pub dividend_payable: Milli,
    pub wages_payable: Milli,
    pub distress_months: u32,
    pub receivership_active: bool,
    pub matching_suspended_until_month: u32,
    pub filings: Vec<CorpMonthlyFiling>,
    pub total_deliveries: u32,
    pub cumulative_profit: Milli,
    // --- Deepened Corporate Industrial, Scientific & Logistics State ---
    #[serde(default)]
    pub science: CorpScienceBook,
    #[serde(default)]
    pub workshops: BTreeMap<String, WorkshopLineState>,
    #[serde(default)]
    pub unlocked_tooling: BTreeSet<String>,
    #[serde(default)]
    pub overtime_shift: bool,
    #[serde(default)]
    pub doctrine: CorpDoctrine,
    #[serde(default)]
    pub branches: Vec<BranchFacilityV2>,
    #[serde(default)]
    pub convoys: Vec<LogisticsConvoyV2>,
    #[serde(default = "default_true_bool")]
    pub auto_haul_concessions: bool,
    /// Map of corporate `Mining` ShipId -> assigned `ConcessionContract` ID.
    #[serde(default)]
    pub mining_assignments: BTreeMap<ShipId, ContractId>,
    #[serde(default)]
    pub smuggling_level: SmugglingLevel,
    #[serde(default)]
    pub smuggling_heat_bp: u32,
    #[serde(default)]
    pub corp_bonds_issued: Milli,
    #[serde(default)]
    pub last_workforce_eff_bp: u32,
    #[serde(default)]
    pub tutorial: CorpTutorialState,
}

// ============================= Lua Hot-Reloadable V2 Rules =============================

/// Parameters loaded from `scripts/rules/v2_rules.lua` (hot-reloadable without recompiling Rust!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2RulesConfig {
    pub poll_tax_rates_bp: [u16; 5],
    pub poll_tax_happiness_bp: [i32; 5],
    pub tariff_import_bp: [i32; 3], // Encourage, Balanced, Protect
    pub tariff_export_bp: [i32; 3],
    pub rd_deduction_cap_bp: u16,
    pub amt_state_rev_bp: u16,
    pub noble_handover_min_months: u32,
    pub noble_handover_max_months: u32,
    pub noble_loyalty_decay_bp: u16, // 7800 = 0.78
    pub gov_term_months: u32,
    pub gov_olson_h0: i64,           // 18 months
    pub gov_purge_recovery_bp: u16,  // 6500 = 65%
    pub max_monthly_draft_bp: u16,   // 150 = 1.5%
    pub trade_gate_floor_bp: u32,    // 7000
    pub trade_gate_ceil_bp: u32,     // 16500
    pub shipping_cost_per_hop_milli: i64,
    /// Base direct-rule domain cap (1 = only Capital is free of over-domain collapse; Admin Spire on Capital adds +1).
    #[serde(default = "default_direct_domain_base")]
    pub direct_domain_base_limit: u16,
    /// Tax-efficiency penalty per excess direct-rule planet (bp, default 2000 = -20% each!).
    #[serde(default = "default_over_domain_tax_pen")]
    pub over_domain_tax_pen_bp: i32,
    /// Administrative upkeep multiplier added per excess direct-rule planet (bp, default 8500 = +85% each!).
    #[serde(default = "default_over_domain_admin_mult")]
    pub over_domain_admin_mult_bp: i32,
    pub lua_revision: u64,
}

fn default_direct_domain_base() -> u16 {
    1
}
fn default_over_domain_tax_pen() -> i32 {
    2_000
}
fn default_over_domain_admin_mult() -> i32 {
    8_500
}

impl Default for V2RulesConfig {
    fn default() -> Self {
        Self {
            poll_tax_rates_bp: [600, 1000, 1500, 2200, 3000],
            poll_tax_happiness_bp: [800, 300, 0, -600, -1400],
            tariff_import_bp: [-1000, 1000, 3000],
            tariff_export_bp: [-500, 1000, 3000],
            rd_deduction_cap_bp: 3000,
            amt_state_rev_bp: 200,
            noble_handover_min_months: 24,
            noble_handover_max_months: 36,
            noble_loyalty_decay_bp: 7800,
            gov_term_months: 27,
            gov_olson_h0: 18,
            gov_purge_recovery_bp: 6500,
            max_monthly_draft_bp: 150,
            trade_gate_floor_bp: 7000,
            trade_gate_ceil_bp: 16500,
            shipping_cost_per_hop_milli: 120,
            direct_domain_base_limit: 1,
            over_domain_tax_pen_bp: 2_000,
            over_domain_admin_mult_bp: 8_500,
            lua_revision: 1,
        }
    }
}

// ============================= Commands & Outcome =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SeatCommand {
    // --- Lord Political, CK, Vic3, Diplomacy, Military ---
    SetPollTaxTier { tier: PollTaxTier },
    ToggleConsumptionTax { resource_id: String, enabled: bool },
    SetResourceTariff {
        resource_id: String,
        import_policy: TariffPolicy,
        export_policy: TariffPolicy,
    },
    SetCommodityTariffFine {
        resource_id: String,
        import_bp: i32,
        export_bp: i32,
        #[serde(default)]
        import_embargo: bool,
        #[serde(default)]
        export_embargo: bool,
    },
    SetPlanetTax {
        planet_id: PlanetId,
        use_empire_default: bool,
        poll_tax_tier: PollTaxTier,
        industry_tax_bp: u16,
        #[serde(default)]
        consumption_tax_goods: BTreeSet<String>,
    },
    BuildPlanetDistrict {
        planet_id: PlanetId,
        district: PlanetDistrictKind,
    },
    BuildPlanetBuilding {
        planet_id: PlanetId,
        building: PlanetBuildingKind,
    },
    DemolishPlanetStructure {
        planet_id: PlanetId,
        target: PlanetBuildTarget,
    },
    SetPlanetDevFocus {
        planet_id: PlanetId,
        focus: PlanetDevFocus,
    },
    InvestPlanet {
        planet_id: PlanetId,
        amount: Milli,
    },
    SetPlanetRouting {
        planet_id: PlanetId,
        depot_system_id: SystemId,
        store_depot_bp: u16,
        sell_domestic_bp: u16,
        export_intl_bp: u16,
    },
    SetRdSubsidy { monthly_amount: Milli },
    SetCorpTaxRate { new_tax_bp: u16 },
    EnfeoffNoble { planet_id: PlanetId, house_name: String, due_bp: u16, seed_grant: Milli },
    AppointGovernor { planet_id: PlanetId, candidate_id: CharId },
    DismissGovernor { planet_id: PlanetId },
    AuditPlanet { planet_id: PlanetId, budget: Milli },
    PurgeGovernor { planet_id: PlanetId },
    AppeaseHouse { house_id: HouseId, gift: Milli },
    RevokeHouse { house_id: HouseId },
    SurveySystem { system_id: SystemId },
    ClaimSystem { system_id: SystemId },
    ColonizePlanet { planet_id: PlanetId },
    UpdateLordTutorial {
        #[serde(default)]
        active: Option<bool>,
        #[serde(default)]
        skipped: Option<bool>,
        #[serde(default)]
        mark_court_visited: bool,
        #[serde(default)]
        claim_reward: bool,
    },
    PublishRfq { title: String, spec: RfqSpec },
    AwardRfq { contract_id: ContractId, to_corp: bool },
    IssueRequisition { contract_id: ContractId },
    ResolveReceivership { branch: u8 }, // 1=Bailout+Share, 2=OpenMarket+Liquidate, 3=LiquidateOnly
    ListConcessionAuction {
        deposit_id: DepositId,
        term_months: u32,
        min_upfront: Milli,
        royalty_bp: u16,
    },
    DraftAndTrainCrew { planet_id: PlanetId, persons: i64 },
    DemobilizeCrew { planet_id: PlanetId, persons: i64 },
    AssignShipCrew { ship_id: ShipId, crew_count: u32 },
    MoveFleet { fleet_id: FleetId, destination: SystemId },
    SetFleetDoctrine { fleet_id: FleetId, doctrine: FleetDoctrine, retreat_threshold_bp: u32 },
    SetDiplomacy { target_polity: PolityId, action: String }, // declare_war | offer_peace | trade_pact
    IssueWarBond { amount: Milli },

    // --- Corp R&D, Blueprints, Manufacturing, Bidding, Trade, Kickbacks ---
    SaveBlueprint {
        name: String,
        hull_class: HullClass,
        #[serde(default = "default_tier_one")]
        thruster_tier: u8,
        #[serde(default = "default_tier_one")]
        armor_tier: u8,
        #[serde(default = "default_tier_one")]
        weapon_tier: u8,
        #[serde(default)]
        automation_tier: u8,
        #[serde(default = "default_process_std")]
        process_id: String,
        #[serde(default)]
        slots: Option<Vec<BlueprintSlotInstallV2>>,
    },
    SubmitRfqQuote {
        contract_id: ContractId,
        blueprint_id: BlueprintId,
        unit_price: Milli,
    },
    StartShipBuild {
        blueprint_id: BlueprintId,
        contract_id: Option<ContractId>,
        lot_id: Option<DeliveryLotId>,
        house_deal_id: Option<String>,
        #[serde(default)]
        deployment_mode: Option<String>,
    },
    QueueFactory {
        item_id: String,
        quantity: u32,
        #[serde(default)]
        process_id: Option<String>,
    },
    MarketTrade {
        market: String, // "domestic" | "international"
        side: String,   // "buy" | "sell"
        resource_id: String,
        quantity: Milli,
    },
    BidConcession {
        auction_id: ContractId,
        upfront_bid: Milli,
        committed_output: Milli,
    },
    UpgradeConcessionInfra { concession_id: ContractId },
    ReplyKickback {
        demand_id: String,
        reply: String, // "pay" | "refuse" | "report"
    },
    RespondHouseDeal {
        deal_id: String,
        accept: bool,
        #[serde(default)]
        blueprint_id: Option<BlueprintId>,
    },
    AssignRdTeams { project_id: String, teams: u32 },
    ExpandShipyardBay,
    // --- Deepened Corp Physics Laws, Materials, Component Prototypes, Patents & Logistics ---
    ConfigureScienceBudgets {
        basic_monthly_budget: Milli,
        materials_monthly_budget: Milli,
        physics_weights_bp: [u16; 4],
        materials_weights_bp: [u16; 4],
    },
    DesignComponentPrototype {
        name: String,
        category: ComponentCategory,
        subtype: String,
        material_family: MaterialFamily,
        process_id: String,
        intensity_bp: u16,
        tuning_bp: u16,
    },
    RunComponentBenchTest {
        design_id: String,
    },
    IterateComponentPrototype {
        design_id: String,
        intensity_bp: u16,
        tuning_bp: u16,
        #[serde(default)]
        material_family: Option<MaterialFamily>,
        #[serde(default)]
        process_id: Option<String>,
    },
    RegisterPatent {
        target_kind: String, // "component" | "process" | "ship_platform"
        target_id: String,
        policy: PatentPolicy,
    },
    SetPatentPolicy {
        patent_id: String,
        policy: PatentPolicy,
    },
    UpgradeWorkshop {
        workshop_id: String,
    },
    UnlockToolingImprovement {
        tooling_id: String,
    },
    SetShiftPolicy {
        overtime: bool,
    },
    SetCorpDoctrine {
        doctrine: CorpDoctrine,
    },
    BuildBranchFacility {
        planet_id: PlanetId,
        kind: BranchFacilityKind,
    },
    DispatchWarehouseHaul {
        from_system_id: SystemId,
        to_system_id: SystemId,
        item_id: String,
        quantity: Milli,
    },
    SetAutoHaulConcessions {
        enabled: bool,
    },
    AssignMiningVessel {
        ship_id: ShipId,
        concession_id: Option<ContractId>,
    },
    ServiceNavalOverhaul {
        ship_id: ShipId,
    },
    LobbyNobleHouse {
        house_id: HouseId,
        gift: Milli,
    },
    SetSmugglingPosture {
        level: SmugglingLevel,
    },
    IssueCorpBond {
        amount: Milli,
    },
    RepayCorpBond {
        amount: Milli,
    },
    UpdateCorpTutorial {
        #[serde(default)]
        active: Option<bool>,
        #[serde(default)]
        skipped: Option<bool>,
        #[serde(default)]
        claim_reward: bool,
    },

    // --- Shared Bilateral Charter ---
    ProposeCharter {
        corp_tax_bp: u16,
        profit_share_bp: u16,
        audit_right: bool,
        reserved_labor_bp: u16,
        arms_export: bool,
    },
    RespondCharterProposal { accept: bool },

    // --- System-Only (Logged Wall-Clock / Controller Transitions) ---
    SystemSwitchController {
        seat: Seat,
        controller: ControllerKind,
        reason: String,
    },
}

impl SeatCommand {
    pub fn allowed_for(&self, seat: &Seat) -> bool {
        match self {
            SeatCommand::SetPollTaxTier { .. }
            | SeatCommand::ToggleConsumptionTax { .. }
            | SeatCommand::SetResourceTariff { .. }
            | SeatCommand::SetCommodityTariffFine { .. }
            | SeatCommand::SetPlanetTax { .. }
            | SeatCommand::BuildPlanetDistrict { .. }
            | SeatCommand::BuildPlanetBuilding { .. }
            | SeatCommand::DemolishPlanetStructure { .. }
            | SeatCommand::SetPlanetDevFocus { .. }
            | SeatCommand::InvestPlanet { .. }
            | SeatCommand::SetPlanetRouting { .. }
            | SeatCommand::SetRdSubsidy { .. }
            | SeatCommand::SetCorpTaxRate { .. }
            | SeatCommand::EnfeoffNoble { .. }
            | SeatCommand::AppointGovernor { .. }
            | SeatCommand::DismissGovernor { .. }
            | SeatCommand::AuditPlanet { .. }
            | SeatCommand::PurgeGovernor { .. }
            | SeatCommand::AppeaseHouse { .. }
            | SeatCommand::RevokeHouse { .. }
            | SeatCommand::SurveySystem { .. }
            | SeatCommand::ClaimSystem { .. }
            | SeatCommand::ColonizePlanet { .. }
            | SeatCommand::UpdateLordTutorial { .. }
            | SeatCommand::PublishRfq { .. }
            | SeatCommand::AwardRfq { .. }
            | SeatCommand::IssueRequisition { .. }
            | SeatCommand::ResolveReceivership { .. }
            | SeatCommand::ListConcessionAuction { .. }
            | SeatCommand::DraftAndTrainCrew { .. }
            | SeatCommand::DemobilizeCrew { .. }
            | SeatCommand::AssignShipCrew { .. }
            | SeatCommand::MoveFleet { .. }
            | SeatCommand::SetFleetDoctrine { .. }
            | SeatCommand::SetDiplomacy { .. }
            | SeatCommand::IssueWarBond { .. } => matches!(seat, Seat::Lord { .. }),

            SeatCommand::SaveBlueprint { .. }
            | SeatCommand::SubmitRfqQuote { .. }
            | SeatCommand::StartShipBuild { .. }
            | SeatCommand::QueueFactory { .. }
            | SeatCommand::MarketTrade { .. }
            | SeatCommand::BidConcession { .. }
            | SeatCommand::UpgradeConcessionInfra { .. }
            | SeatCommand::ReplyKickback { .. }
            | SeatCommand::RespondHouseDeal { .. }
            | SeatCommand::AssignRdTeams { .. }
            | SeatCommand::ExpandShipyardBay
            | SeatCommand::ConfigureScienceBudgets { .. }
            | SeatCommand::DesignComponentPrototype { .. }
            | SeatCommand::RunComponentBenchTest { .. }
            | SeatCommand::IterateComponentPrototype { .. }
            | SeatCommand::RegisterPatent { .. }
            | SeatCommand::SetPatentPolicy { .. }
            | SeatCommand::UpgradeWorkshop { .. }
            | SeatCommand::UnlockToolingImprovement { .. }
            | SeatCommand::SetShiftPolicy { .. }
            | SeatCommand::SetCorpDoctrine { .. }
            | SeatCommand::BuildBranchFacility { .. }
            | SeatCommand::DispatchWarehouseHaul { .. }
            | SeatCommand::SetAutoHaulConcessions { .. }
            | SeatCommand::AssignMiningVessel { .. }
            | SeatCommand::ServiceNavalOverhaul { .. }
            | SeatCommand::LobbyNobleHouse { .. }
            | SeatCommand::SetSmugglingPosture { .. }
            | SeatCommand::IssueCorpBond { .. }
            | SeatCommand::RepayCorpBond { .. }
            | SeatCommand::UpdateCorpTutorial { .. } => matches!(seat, Seat::Corp { .. }),

            SeatCommand::ProposeCharter { .. } | SeatCommand::RespondCharterProposal { .. } => {
                matches!(seat, Seat::Lord { .. } | Seat::Corp { .. })
            }

            SeatCommand::SystemSwitchController { .. } => matches!(seat, Seat::System),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub room_id: String,
    pub server_seq: u64,
    pub seat: Seat,
    pub nonce: u64,
    pub target_day: Option<u64>,
    pub cmd: SeatCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandReceipt {
    pub server_seq: u64,
    pub nonce: u64,
    pub day: u64,
    pub ok: bool,
    pub message: String,
}

fn default_tier_one() -> u8 {
    1
}

fn default_process_std() -> String {
    "proc_standard".to_string()
}

// ============================= Lord Guided Tutorial =============================

/// Authoritative Rust-persisted Space Lord guided tutorial progress (ZERO JS state math).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LordTutorialState {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub skipped: bool,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub reward_claimed: bool,
    #[serde(default)]
    pub fiscal_action_done: bool,
    #[serde(default)]
    pub draft_or_sortie_done: bool,
    #[serde(default)]
    pub court_action_done: bool,
}

// ============================= WorldV2 Root =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldV2 {
    pub schema_version: u32,
    pub room_id: String,
    pub map_seed: String,
    /// Private RNG secret — persisted in SQLite, NEVER included in `SeatView`!
    pub rng_secret: String,
    pub ids: IdAllocator,
    pub clock: SimClock,
    pub player_polity_id: PolityId,
    pub player_corp_id: CorpId,
    pub galaxy: GalaxyState,
    pub ledger: super::ledger::Ledger,
    pub assets: super::ledger::AssetRegistry,
    pub polities: BTreeMap<PolityId, PolityState>,
    pub corps: BTreeMap<CorpId, CorpState>,
    pub charter: ImperialCharter,
    pub governance: GovernanceBook,
    pub contracts: ContractBook,
    pub markets: DualMarketState,
    pub battles: Vec<ActiveBattle>,
    pub battle_reports: Vec<BattleReport>,
    pub logs: Vec<String>,
    pub rules_cfg: V2RulesConfig,
    pub last_applied_seq: u64,
    pub game_over_reason: Option<String>,
    pub daily_lua_calls: u64,
    pub total_months_settled: u32,
    #[serde(default)]
    pub lord_tutorial: LordTutorialState,
}
