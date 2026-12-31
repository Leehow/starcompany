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
// --- [phase0-clock-ledger] ---
pub use crate::v2::ship_cohorts::{ShipCohortRole, ShipOriginCohort};

pub const V2_SCHEMA_VERSION: u32 = 2;
pub const GALAXY_GEN_VERSION: u32 = 1;
/// Interstellar macro working-age population scale (excluding children, elderly & infirm):
/// `1 POP = 1,000,000` (`1M` / `100万`) working-age residents.
/// New colony (`800 POP`) = `800M` (`8.0亿`), starting capital (`2,400–2,600 POP`) = `2.4B–2.6B` (`24亿–26亿`),
/// developed megapolis (`10,000 POP`) = `10.0B` (`100亿`).
pub const PERSONS_PER_POP: i64 = 1_000_000;
/// Industrial macro labor unit (`1` unit = `100,000` workers, i.e. exact `10` labor units = `1 POP`),
/// keeping planetary employment, wages, land rent, and subsistence baselines invariant across all sectors.
pub const LABOR_PERSONS_PER_UNIT: i64 = 100_000;
/// Military & shipboard watch-crew minimum quantization step (`1k` = `1,000` personnel).
pub const MILITARY_PERSON_QUANTUM: i64 = 1_000;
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

    pub fn year(&self) -> i32 {
        self.start_year + ((self.day / DAYS_PER_MONTH_V2) / 12) as i32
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
    Bank(PolityId),
    Founder(CorpId),
    DomesticCorpPool(PolityId),
    /// Per-planet independent domestic corporation ledger account (`"firm:{planet_id}:{sector}"`).
    DomesticFirm(String),
    LocalAdmin(PlanetId),
    NobleHouse(HouseId),
    GovernorEstate(CharId),
    /// Independent Imperial Survey / Exploration Agency operating account per polity.
    SurveyAgency(PolityId),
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

/// 8 domestic corporate sectors operating on every developed planet.
/// Domestic firms buy physical inputs from the Domestic Market, pay wages, pay per-sector corporate tax
/// to the Lord (or local Noble/Governor), and reinvest retained profits into market-funded expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmSector {
    Mining,
    EnergyGrid,
    AgriFood,
    RareGas,
    HeavyAlloy,
    HiTech,
    LightConsumer,
    LuxuryAtelier,
    MachineWorks,
    OrdnanceWorks,
    AiCompute,
}

impl FirmSector {
    pub const COUNT: usize = Self::ALL.len();
    pub const ALL: [Self; 11] = [
        Self::Mining,
        Self::EnergyGrid,
        Self::AgriFood,
        Self::RareGas,
        Self::HeavyAlloy,
        Self::HiTech,
        Self::LightConsumer,
        Self::LuxuryAtelier,
        Self::MachineWorks,
        Self::OrdnanceWorks,
        Self::AiCompute,
    ];

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::Mining => "矿业开采",
            Self::EnergyGrid => "电网能源",
            Self::AgriFood => "星际农产",
            Self::RareGas => "星云采气",
            Self::HeavyAlloy => "重工冶金",
            Self::HiTech => "精密高科",
            Self::LightConsumer => "轻工民生",
            Self::LuxuryAtelier => "奢华精品",
            Self::MachineWorks => "机械制造",
            Self::OrdnanceWorks => "军工武备",
            Self::AiCompute => "智脑算力",
        }
    }

    pub fn company_suffix(self) -> &'static str {
        match self {
            Self::Mining => "矿业公司",
            Self::EnergyGrid => "电网公司",
            Self::AgriFood => "农产集团",
            Self::RareGas => "采气公司",
            Self::HeavyAlloy => "重工冶金",
            Self::HiTech => "精密高科",
            Self::LightConsumer => "轻工民生",
            Self::LuxuryAtelier => "奢华精品",
            Self::MachineWorks => "机械制造",
            Self::OrdnanceWorks => "军工武备",
            Self::AiCompute => "智脑算力",
        }
    }

    pub fn default_tax_bp_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> u16 {
        let json_key = match self {
            Self::Mining => "extraction",
            Self::EnergyGrid => "energy_grid",
            Self::AgriFood => "agri_bio",
            Self::RareGas => "extraction",
            Self::HeavyAlloy => "heavy_alloy",
            Self::HiTech => "precision_electronics",
            Self::LightConsumer => "civilian_mfg",
            Self::LuxuryAtelier => "luxury_guild",
            Self::MachineWorks => "machine_works",
            Self::OrdnanceWorks => "ordnance_works",
            Self::AiCompute => "ai_compute",
        };
        data.u16_at(
            &format!("/rules/genesis_and_engine/firm_sector_default_tax_bp/{json_key}"),
            1_500,
        )
    }

    pub fn default_tax_bp(self) -> u16 {
        self.default_tax_bp_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Mining => "mining",
            Self::EnergyGrid => "energy_grid",
            Self::AgriFood => "agri_food",
            Self::RareGas => "rare_gas",
            Self::HeavyAlloy => "heavy_alloy",
            Self::HiTech => "hi_tech",
            Self::LightConsumer => "light_consumer",
            Self::LuxuryAtelier => "luxury_atelier",
            Self::MachineWorks => "machine_works",
            Self::OrdnanceWorks => "ordnance_works",
            Self::AiCompute => "ai_compute",
        }
    }
}

/// Continuous planetary natural resource reserves and ecological/energy carrying caps.
/// Replaces discrete Stellaris-style mining/generator block stacking:
/// - Depletable minerals & rare_gas satisfy `0 <= extracted <= recoverable <= geo_cap`
///   with smooth Michaelis-Menten depletion curve `N = min(r, flow_cap * r / (r + H_r))`.
/// - Renewable energy & agri_food are bounded by continuous planetary flow caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetResourceEndowment {
    pub mineral_geo_cap: Milli,
    pub mineral_recoverable: Milli,
    pub mineral_extracted: Milli,
    pub mineral_flow_cap: Milli,
    pub mineral_grade_bp: u32,
    pub rare_gas_geo_cap: Milli,
    pub rare_gas_recoverable: Milli,
    pub rare_gas_extracted: Milli,
    pub rare_gas_flow_cap: Milli,
    pub rare_gas_grade_bp: u32,
    pub energy_flow_cap: Milli,
    pub energy_grade_bp: u32,
    pub agri_flow_cap: Milli,
    pub agri_grade_bp: u32,
}

impl Default for PlanetResourceEndowment {
    fn default() -> Self {
        Self {
            mineral_geo_cap: Milli::from_int(80_000),
            mineral_recoverable: Milli::from_int(56_000),
            mineral_extracted: Milli::ZERO,
            mineral_flow_cap: Milli::from_int(280),
            mineral_grade_bp: 10_000,
            rare_gas_geo_cap: Milli::from_int(32_000),
            rare_gas_recoverable: Milli::from_int(22_000),
            rare_gas_extracted: Milli::ZERO,
            rare_gas_flow_cap: Milli::from_int(110),
            rare_gas_grade_bp: 10_000,
            energy_flow_cap: Milli::from_int(320),
            energy_grade_bp: 10_000,
            agri_flow_cap: Milli::from_int(240),
            agri_grade_bp: 10_000,
        }
    }
}

/// Local planetary industrial protectionism enacted by direct-rule Lord, Noble House, or Governor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalIndustryPolicy {
    /// Inter-planet import levy (0..=1500 bp = 0%..15%) protecting local firms from outside rivals.
    #[serde(default)]
    pub import_barrier_bp: u16,
    /// Home-planet preference quota (0..=4500 bp = 0%..45% local demand prioritized for local firms).
    #[serde(default)]
    pub local_preference_bp: u16,
    /// Half-open month bound `[start, anti_takeover_until_month)`: blocks hostile controlling takeovers.
    #[serde(default)]
    pub anti_takeover_until_month: u64,
    /// One focus sector receiving a `-500 bp` local corporate tax rebate.
    #[serde(default)]
    pub protected_sector: Option<FirmSector>,
}

/// Strict 1-level corporate equity ownership (sum of shares always == 10_000 bp;
/// remainder `10_000 - player_corp_bp - parent_firm_bp` belongs to local planet households).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmOwnership {
    /// Controlling entity ID: `None` = independent local, `Some("player_corp")` = Player B,
    /// or `Some(parent_firm_id)` = domestic rival corporate group.
    #[serde(default)]
    pub controller_id: Option<String>,
    /// Player B Chartered MegaCorp equity stake (`0..=10000` bp).
    #[serde(default)]
    pub player_corp_bp: u16,
    /// Domestic rival parent firm equity stake (`0..=10000` bp).
    #[serde(default)]
    pub parent_firm_bp: u16,
    /// Half-open takeover cooldown month `[start, takeover_cooldown_until_month)`.
    #[serde(default)]
    pub takeover_cooldown_until_month: u64,
    /// Player B priority direct-supply contract (requires `player_corp_bp >= 2500`, caps at 40% post-survival stock).
    #[serde(default)]
    pub supply_contract_player_corp: bool,
}

/// Independent per-planet corporate entity with its own SFC ledger account (`AccountId::DomesticFirm`),
/// continuous capital/scale/efficiency/labor production function, real input & output inventories,
/// competitive delivered pricing, sales quota realization, CapEx reinvestment, and M&A ownership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomesticFirm {
    pub id: String,
    #[serde(default)]
    pub planet_id: String,
    pub name: String,
    pub sector: FirmSector,
    /// Generation counter incremented on corporate restructuring/re-charter (prevents stale buyout bids).
    #[serde(default = "default_one_u32")]
    pub generation: u32,
    /// Derived display tier (`1..=20`) reflecting installed productive scale.
    pub level: u16,
    /// Continuous productive capital stock (book value; depreciates 1.5%/mo without draining cash).
    #[serde(default)]
    pub capital_stock: Milli,
    /// Installed baseline monthly output scale `S` (grows via material-funded Expansion CapEx).
    #[serde(default)]
    pub installed_scale: Milli,
    /// Total Factor Productivity / efficiency in bp (`10_000 = 1.00x`, up to `24_000 = 2.40x`).
    #[serde(default = "default_ten_thousand_u32")]
    pub efficiency_bp: u32,
    /// Lifetime cumulative production volume in this firm's single specialty sector (Learning-by-Doing).
    #[serde(default)]
    pub cumulative_output: Milli,
    /// Active operating months spent honing its single specialty sector.
    #[serde(default)]
    pub specialization_months: u32,
    /// Earned Wright's-Law specialization efficiency bonus in bp (`0..=4_500`, up to +45% output & -22% input waste).
    #[serde(default)]
    pub learning_bonus_bp: u32,
    /// Actual local workers hired & paid this month.
    #[serde(default)]
    pub labor_employed: i64,
    /// Target full-capacity workforce `L*`.
    #[serde(default)]
    pub target_labor: i64,
    /// Pre-existing raw/intermediate inputs ready for next month's zero-cycle production.
    #[serde(default)]
    pub input_inventory: BTreeMap<String, Milli>,
    /// Unsold finished goods available for domestic/bilateral clearing and intraday spot fills.
    #[serde(default)]
    pub output_inventory: BTreeMap<String, Milli>,
    /// Moving-average book unit cost per finished good (for accurate COGS and floor pricing).
    #[serde(default)]
    pub inventory_unit_cost: BTreeMap<String, Milli>,
    /// Dynamic pricing markup in bp (`-1000..=2200`, adjusted smoothly by inventory coverage).
    #[serde(default = "default_markup_bp")]
    pub markup_bp: i32,
    /// Cached read-only mirror of `world.ledger.balance(&AccountId::DomesticFirm(self.id))`.
    pub cash: Milli,
    /// Remaining months of competitiveness & cost-efficiency boost from Lord/Vassal subsidy.
    #[serde(default)]
    pub subsidy_buff_months: u8,
    #[serde(default)]
    pub loss_streak: u8,
    #[serde(default)]
    pub distress_months: u8,
    #[serde(default)]
    pub suspended: bool,
    #[serde(default)]
    pub valuation: Milli,
    #[serde(default)]
    pub ownership: FirmOwnership,
    /// Monthly realized competitive telemetry.
    #[serde(default)]
    pub last_capacity_output: Milli,
    #[serde(default)]
    pub last_actual_output: Milli,
    #[serde(default)]
    pub last_sales_volume: Milli,
    #[serde(default)]
    pub last_sales_share_bp: u16,
    #[serde(default)]
    pub last_unit_cost: Milli,
    #[serde(default)]
    pub last_realized_price: Milli,
    pub last_utilization_bp: u32,
    pub last_revenue: Milli,
    pub last_input_cost: Milli,
    pub last_wage_cost: Milli,
    #[serde(default)]
    pub last_depreciation: Milli,
    pub last_gross_profit: Milli,
    pub last_tax_rate_bp: u16,
    pub last_tax_paid: Milli,
    pub last_net_profit: Milli,
    #[serde(default)]
    pub last_dividend_paid: Milli,
    #[serde(default)]
    pub last_capex_invested: Milli,
    pub last_status: String,
    #[serde(default)]
    pub last_ma_note: String,
}

fn default_one_u32() -> u32 {
    1
}
fn default_ten_thousand_u32() -> u32 {
    10_000
}
fn default_markup_bp() -> i32 {
    800
}

/// Credit-only planetary civic infrastructure commissioned by the Space Lord (or fief holder).
/// Contractors receive Credits and buy real construction materials on the Domestic Market.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImperialProjectKind {
    OrbitalTradeHub,
    PlanetaryLogisticsGrid,
    AdminSpire,
    ImperialAcademy,
    PlanetaryFortress,
    SubspaceRelay,
}

impl ImperialProjectKind {
    pub const ALL: [Self; 6] = [
        Self::OrbitalTradeHub,
        Self::PlanetaryLogisticsGrid,
        Self::AdminSpire,
        Self::ImperialAcademy,
        Self::PlanetaryFortress,
        Self::SubspaceRelay,
    ];

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::OrbitalTradeHub => "星港物流枢纽",
            Self::PlanetaryLogisticsGrid => "行星物流干线网",
            Self::AdminSpire => "帝国行政官邸",
            Self::ImperialAcademy => "帝国科学研究院",
            Self::PlanetaryFortress => "行星防卫堡垒",
            Self::SubspaceRelay => "折越通讯中继站",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImperialBuildJob {
    pub id: String,
    pub project: ImperialProjectKind,
    pub target_level: u8,
    pub months_left: u8,
    pub total_months: u8,
    pub cost_paid: Milli,
    pub funded_by: String,
}

/// Empire-wide Sovereign Palace & Interstellar Wonders commissioned purely with Credits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmpireWonderKind {
    ImperialPalace,
    GrandExchange,
    AstralBeacon,
    VictoryMonument,
}

impl EmpireWonderKind {
    pub const ALL: [Self; 4] = [
        Self::ImperialPalace,
        Self::GrandExchange,
        Self::AstralBeacon,
        Self::VictoryMonument,
    ];

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::ImperialPalace => "星穹皇宫",
            Self::GrandExchange => "大议会金融塔",
            Self::AstralBeacon => "星海灯塔观测阵",
            Self::VictoryMonument => "永恒军功纪念碑",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WonderProgress {
    pub kind: EmpireWonderKind,
    pub completed: bool,
    pub months_left: u8,
    pub total_months: u8,
    pub cost_paid: Milli,
}

/// Per-planet independent tax archive (city consumption tax + per-sector corporate tax overrides).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetTaxPolicy {
    /// When `true`, inherits the polity's default sector taxes & city consumption tax.
    #[serde(default = "default_true_flag")]
    pub use_empire_default: bool,
    #[serde(default = "default_medium_poll")]
    pub poll_tax_tier: PollTaxTier,
    /// Local industrial & commercial value-added tax rate in bp (500..=3500, default 1500 = 15%).
    #[serde(default = "default_industry_tax_bp")]
    pub industry_tax_bp: u16,
    #[serde(default)]
    pub consumption_tax_goods: BTreeSet<String>,
    /// City consumption tax levied on household goods spending (0..=2500 bp, default 1000 = 10%).
    #[serde(default = "default_city_consumption_tax_bp")]
    pub city_consumption_tax_bp: u16,
    /// Optional per-sector corporate profit tax overrides on this planet (0..=4500 bp).
    #[serde(default)]
    pub sector_tax_overrides: BTreeMap<FirmSector, u16>,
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
fn default_city_consumption_tax_bp() -> u16 {
    1_000
}

impl Default for PlanetTaxPolicy {
    fn default() -> Self {
        Self {
            use_empire_default: true,
            poll_tax_tier: PollTaxTier::Medium,
            industry_tax_bp: 1_500,
            consumption_tax_goods: BTreeSet::new(),
            city_consumption_tax_bp: 1_000,
            sector_tax_overrides: BTreeMap::new(),
        }
    }
}

/// Transparent monthly stock-flow factor breakdown for planetary working-age population
/// (`ΔWorkforce = lagged_maturing_births - career_retirement - excess_mortality + net_migration`).
/// Every rate is stored in pure-integer monthly parts-per-million (`ppm`, where `1,000 ppm/mo ≈ 1.20%/yr`)
/// so UI and CLI can expose every single driver without duplicating gameplay math.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetDemographicBreakdown {
    pub working_career_months: u32,
    pub lag_months: u32,
    pub base_entry_ppm: i32,
    pub weighted_skill_bp: u16,
    pub rearing_drag_ppm: i32,
    pub housing_occupancy_bp: u16,
    pub housing_effect_ppm: i32,
    pub food_effect_ppm: i32,
    pub happiness_effect_ppm: i32,
    pub city_tax_effect_ppm: i32,
    pub war_fatigue_bp: u16,
    pub war_fatigue_drag_ppm: i32,
    pub peacetime_entry_ppm: i32,
    pub effective_birth_entry_ppm: i32,
    pub maturing_inflow_ppm: i32,
    pub retirement_outflow_ppm: i32,
    pub excess_mortality_ppm: i32,
    pub net_natural_ppm: i32,
    pub annualized_natural_bp: i32,
    pub last_maturing_persons: i64,
    pub last_exits_persons: i64,
    pub last_migration_persons: i64,
    pub net_change_persons: i64,
}

/// Monthly calculated planetary fiscal & corporate macroeconomic telemetry (pure Rust).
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
    #[serde(default)]
    pub household_wage_income: Milli,
    #[serde(default)]
    pub city_consumption_spend: Milli,
    #[serde(default)]
    pub city_consumption_tax: Milli,
    #[serde(default)]
    pub corporate_revenue_total: Milli,
    #[serde(default)]
    pub corporate_profit_total: Milli,
    #[serde(default)]
    pub corporate_tax_total: Milli,
    #[serde(default)]
    pub demographics: PlanetDemographicBreakdown,
}

/// Planetary domestic corporate ecosystem & Credit-funded civic infrastructure state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanetDevelopment {
    pub max_districts: u16,
    pub districts: BTreeMap<PlanetDistrictKind, u16>,
    pub buildings: Vec<PlanetBuildingKind>,
    pub queue: Vec<PlanetBuildJob>,
    #[serde(default)]
    pub firms: BTreeMap<FirmSector, DomesticFirm>,
    #[serde(default)]
    pub civic_projects: BTreeMap<ImperialProjectKind, u8>,
    #[serde(default)]
    pub civic_queue: Vec<ImperialBuildJob>,
    #[serde(default)]
    pub industry_policy: LocalIndustryPolicy,
    /// Endogenous monthly local wage per 100 workers in Credits (pure integer `Milli`).
    #[serde(default = "default_local_wage")]
    pub local_wage_milli: Milli,
    /// Consecutive months local prices exceeded empire average by >20% (triggers AI barrier rollback).
    #[serde(default)]
    pub local_price_premium_months: u8,
    #[serde(default)]
    pub focus: PlanetDevFocus,
    #[serde(default)]
    pub last_ai_note: String,
    #[serde(default)]
    pub economy: PlanetEconomySnapshot,
}

fn default_local_wage() -> Milli {
    Milli::from_int(8)
}

impl Default for PlanetDevelopment {
    fn default() -> Self {
        Self {
            max_districts: 12,
            districts: BTreeMap::new(),
            buildings: Vec::new(),
            queue: Vec::new(),
            firms: BTreeMap::new(),
            civic_projects: BTreeMap::new(),
            civic_queue: Vec::new(),
            industry_policy: LocalIndustryPolicy::default(),
            local_wage_milli: default_local_wage(),
            local_price_premium_months: 0,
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
    /// Working-age pop units (`1 POP = PERSONS_PER_POP = 1,000,000` working-age residents).
    pub population: i64,
    /// Planet infrastructure multiplier in bp (10000 = 1.0x, grows via Noble reinvestment or Academy).
    pub infra_score_bp: u32,
    pub stability_bp: i32,
    pub happiness_bp: i32,
    pub crime_bp: i32,
    pub deposits: Vec<DepositId>,
    #[serde(default)]
    pub endowment: PlanetResourceEndowment,
    #[serde(default)]
    pub surface: Option<super::planet_surface::PlanetSurfaceProfile>,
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
    #[serde(default)]
    pub orbital_control_by: Option<PolityId>,
    pub starbase_hp: i64,
    pub starbase_max_hp: i64,
    pub is_chokepoint: bool,
    pub is_contested_frontier: bool,
    pub engagement_width: u32,
    pub blockaded_days: u32,
    pub planet_ids: Vec<PlanetId>,
    pub surveyed_by: BTreeSet<PolityId>,
    /// Iterative survey discovery stage per polity (`0` = fog, `1` = star/lanes, `2` = planets, `3` = full deposits).
    #[serde(default)]
    pub partial_survey_stage_by: BTreeMap<PolityId, u8>,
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
    #[serde(default = "default_city_consumption_tax_bp")]
    pub city_consumption_tax_bp: u16,
    #[serde(default = "default_sector_tax_map")]
    pub sector_tax_bp: BTreeMap<FirmSector, u16>,
    pub tariffs: BTreeMap<String, ResourceTariffConfig>,
    pub planet_routing: BTreeMap<PlanetId, PlanetaryResourceRouting>,
    pub rd_monthly_subsidy: Milli,
}

fn default_sector_tax_map_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
) -> BTreeMap<FirmSector, u16> {
    let mut map = BTreeMap::new();
    for s in FirmSector::ALL {
        map.insert(s, s.default_tax_bp_with_data(data));
    }
    map
}

fn default_sector_tax_map() -> BTreeMap<FirmSector, u16> {
    default_sector_tax_map_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
}

impl Vic3FiscalPolicy {
    pub fn from_data(data: &sc_v2_data::types::CompiledV2Data) -> Self {
        let mut tariffs = BTreeMap::new();
        let commodities = crate::v2::vic3_economy::commodity_ids_with_data(data);
        for res in commodities {
            tariffs.insert(res, ResourceTariffConfig::default());
        }
        let city_consumption_tax_bp = data
            .u32_at(
                "/rules/genesis_and_engine/default_fiscal/city_consumption_tax_bp",
                1_000,
            )
            .min(u32::from(u16::MAX)) as u16;
        Self {
            poll_tax_tier: PollTaxTier::Medium,
            consumption_tax_goods: BTreeSet::new(),
            city_consumption_tax_bp,
            sector_tax_bp: default_sector_tax_map_with_data(data),
            tariffs,
            planet_routing: BTreeMap::new(),
            rd_monthly_subsidy: Milli::ZERO,
        }
    }
}

impl Default for Vic3FiscalPolicy {
    fn default() -> Self {
        Self::from_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketBook {
    /// Current price per unit in `Milli` (e.g., 2.0 trade = Milli(2000)).
    pub prices: BTreeMap<String, Milli>,
    pub base_prices: BTreeMap<String, Milli>,
    pub monthly_supply: BTreeMap<String, Milli>,
    pub monthly_demand: BTreeMap<String, Milli>,
    /// Preserved last completed month's supply/demand (so UI & CLI see real monthly balance after clearing!).
    #[serde(default)]
    pub last_monthly_supply: BTreeMap<String, Milli>,
    #[serde(default)]
    pub last_monthly_demand: BTreeMap<String, Milli>,
    /// Rolling last 12 months of per-commodity settled prices for sparklines & MoM deltas.
    #[serde(default)]
    pub price_history: BTreeMap<String, Vec<Milli>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DualMarketState {
    #[serde(default)]
    pub history: super::projection::MonthlyHistory,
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

pub const MAX_GOV_RETENTION_BP: u16 = 6_500;
pub const PLANET_RECLAMATION_COST_TRADE: i64 = 350;
pub const SURVEY_SHIP_MIN_PRICE_TRADE: i64 = 320;

fn default_gov_retention_bp() -> u16 {
    3_500
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum PlanetGovernance {
    DirectRule,
    FeudalFief { house_id: HouseId, due_bp: u16 },
    AppointedGov {
        gov_id: CharId,
        salary: Milli,
        /// Local fiscal retention / autonomy in bp (`0..=6500`).
        /// 0 = 100% taken to capital (collapses efficiency to DirectRule);
        /// 6500 = max autonomy (~35% remitted to capital, efficiency approaches FeudalFief).
        #[serde(default = "default_gov_retention_bp")]
        local_retention_bp: u16,
    },
    Vacancy { since_month: u32 },
    Revolt { house_id: HouseId, since_month: u32 },
}

// ============================= Survey / Exploration Agency =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveyShip {
    pub id: String,
    pub name: String,
    /// Survey vessel capability in bp (`10_000` = 1.00x base; shipyard-built vessels reach 11_000..18_000).
    pub capability_bp: u32,
    /// `"initial"` | `"shipyard_built"` | `"commercial"`
    pub origin: String,
    pub assigned_system_id: Option<SystemId>,
    #[serde(default)]
    pub current_system_id: Option<SystemId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveyOrder {
    pub id: String,
    pub system_id: SystemId,
    /// `"standard"` | `"expedited"` | `"royal_rush"`
    pub tier: String,
    pub fee_paid: Milli,
    /// Funding speed multiplier in bp (`10_000`..`32_000`).
    pub funding_mult_bp: u32,
    /// Progress `0..=10_000` (`10_000` completes survey).
    pub progress_bp: u32,
    pub assigned_ship_id: Option<String>,
    pub ordered_day: u64,
    /// Physical interstellar flight days remaining before orbital survey scanning begins.
    #[serde(default)]
    pub transit_days_left: u32,
    #[serde(default)]
    pub transit_total_days: u32,
    /// Progressive discovery stage reached (`0` transit/start, `1` >=25%, `2` >=60%, `3` = 100%).
    #[serde(default)]
    pub discovery_stage: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveyShipOrderOffer {
    pub id: String,
    pub polity_id: PolityId,
    pub agency_name: String,
    pub hull_class: HullClass,
    pub min_capability_bp: u32,
    pub reward_trade: Milli,
    pub expires_day: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SurveyAgencyState {
    pub polity_id: PolityId,
    pub name: String,
    /// Personnel skill in bp (`10_000` initial, grows +250 bp per completed survey up to 22_000).
    pub crew_skill_bp: u32,
    pub ships: Vec<SurveyShip>,
    pub orders: Vec<SurveyOrder>,
    pub completed_surveys: u32,
    pub active_ship_offer: Option<SurveyShipOrderOffer>,
    pub pending_shipyard_orders: u32,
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
    // --- [phase2-voyager-nomads] ---
    #[serde(default)]
    pub voyager_book: crate::v2::voyagers::VoyagerBook,
    // --- [p4c-rebellion-parliament] ---
    #[serde(default)]
    pub regime_book: crate::v2::rebellion_regime::RebellionRegimeBook,
    // --- [p5a-swarm-multicorp] ---
    #[serde(default)]
    pub void_swarm: crate::v2::void_swarm::VoidSwarmBook,
    // --- [spear-shield-combat-intel] ---
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub combat_intel: BTreeMap<(PolityId, PolityId), crate::v2::combat_intel::EnemyCombatIntel>,
    // --- [ground-boarding-multi-branch] ---
    #[serde(default)]
    pub ground_warfare: crate::v2::ground_warfare::GroundWarfareBook,
    // --- [wild-deep-space-factions] ---
    #[serde(default)]
    pub wild_factions: crate::v2::wild_factions::WildFactionsBook,
    // --- [occupation-and-ship-intel] ---
    #[serde(default)]
    pub occupation: crate::v2::occupation::OccupationBook,
    #[serde(default)]
    pub ship_intel: crate::v2::ship_intel::ShipInteriorIntelBook,
    // --- [vanguard-elite-wargear] ---
    #[serde(default)]
    pub vanguard: crate::v2::vanguard::VanguardBook,
    // --- [timed-operations-zero-instant] ---
    #[serde(default)]
    pub timed_ops: crate::v2::timed_ops::TimedOpsBook,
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
    Survey,
}

impl HullClass {
    pub fn key(self) -> &'static str {
        match self {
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

    pub fn command_size_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> u32 {
        data.u32_at(
            &format!(
                "/rules/genesis_and_engine/hull_class_specs/{}/command_size",
                self.key()
            ),
            1,
        )
    }

    pub fn command_size(self) -> u32 {
        self.command_size_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }

    pub fn is_small_screen(self) -> bool {
        matches!(self, HullClass::Corvette | HullClass::Destroyer)
    }

    pub fn is_capital(self) -> bool {
        matches!(self, HullClass::Cruiser | HullClass::Battleship)
    }

    pub fn base_crew_nominal_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> u32 {
        data.u32_at(
            &format!(
                "/rules/genesis_and_engine/hull_class_specs/{}/base_crew_nominal",
                self.key()
            ),
            1_000,
        )
    }

    /// Standard watch-crew fallback derived from Layer-1 JSON `hull_class_specs`.
    pub fn base_crew_nominal(self) -> u32 {
        self.base_crew_nominal_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }

    pub fn yard_scale(self) -> YardScale {
        YardScale::for_hull(self)
    }
}

/// Three size-segregated Final Assembly Yard tiers (`Small` / `Medium` / `Capital`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YardScale {
    Small,
    Medium,
    Capital,
}

impl YardScale {
    pub const ALL: [YardScale; 3] = [YardScale::Small, YardScale::Medium, YardScale::Capital];

    pub fn key(self) -> &'static str {
        match self {
            YardScale::Small => "small",
            YardScale::Medium => "medium",
            YardScale::Capital => "capital",
        }
    }

    pub fn for_hull(hull: HullClass) -> Self {
        match hull {
            HullClass::Corvette | HullClass::Mining | HullClass::Freighter | HullClass::Survey => {
                YardScale::Small
            }
            HullClass::Destroyer | HullClass::Colony | HullClass::Cruiser => YardScale::Medium,
            HullClass::Battleship => YardScale::Capital,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            YardScale::Small => "小型舰流水滑道总装厂",
            YardScale::Medium => "中型舰轨道干船坞总装厂",
            YardScale::Capital => "巨型主力舰干船坞总装厂",
        }
    }

    pub fn art_key(self) -> &'static str {
        match self {
            YardScale::Small => "yard_slipway",
            YardScale::Medium => "yard_drydock",
            YardScale::Capital => "yard_megadock",
        }
    }

    pub fn expand_capex_trade_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> i64 {
        data.workshops_and_yards
            .yard_scale_specs
            .get(self.key())
            .map(|s| s.expand_capex_cr)
            .unwrap_or(900)
    }

    pub fn expand_capex_trade(self) -> i64 {
        self.expand_capex_trade_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }

    pub fn base_daily_labor_per_berth_with_data(
        self,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> u32 {
        data.workshops_and_yards
            .yard_scale_specs
            .get(self.key())
            .map(|s| s.base_daily_labor_per_berth)
            .unwrap_or(26)
    }

    pub fn base_daily_labor_per_berth(self) -> u32 {
        self.base_daily_labor_per_berth_with_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
        )
    }

    pub fn workforce_per_berth_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> i64 {
        data.workshops_and_yards
            .yard_scale_specs
            .get(self.key())
            .map(|s| s.workforce_per_berth)
            .unwrap_or(100)
    }

    pub fn workforce_per_berth(self) -> i64 {
        self.workforce_per_berth_with_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
        )
    }

    pub fn monthly_opex_per_berth_with_data(
        self,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> i64 {
        data.workshops_and_yards
            .yard_scale_specs
            .get(self.key())
            .map(|s| s.monthly_opex_per_berth_cr)
            .unwrap_or(60)
    }

    pub fn monthly_opex_per_berth(self) -> i64 {
        self.monthly_opex_per_berth_with_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
        )
    }

    pub fn max_berths_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> u32 {
        data.workshops_and_yards
            .yard_scale_specs
            .get(self.key())
            .map(|s| u32::from(s.max_berths))
            .unwrap_or(6)
    }

    pub fn max_berths(self) -> u32 {
        self.max_berths_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssemblyYardState {
    pub scale: YardScale,
    pub berths: u32,
    pub daily_labor_per_berth: u32,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    // --- V2.3 Multi-Axis Anti-Dominant-Meta Combat & Physics Profile ---
    #[serde(default)]
    pub kinetic_firepower_milli: i64,
    #[serde(default)]
    pub thermal_firepower_milli: i64,
    #[serde(default)]
    pub missile_firepower_milli: i64,
    #[serde(default)]
    pub pd_intercept_milli: i64,
    #[serde(default)]
    pub kinetic_resist_bp: u32,
    #[serde(default)]
    pub thermal_resist_bp: u32,
    #[serde(default)]
    pub evasion_bp: u32,
    #[serde(default)]
    pub ew_power_bp: u32,
    #[serde(default)]
    pub ew_resist_bp: u32,
    #[serde(default)]
    pub damage_control_bp: u32,
    #[serde(default)]
    pub fleet_cmd_bp: u32,
    #[serde(default)]
    pub burst_rounds: u8,
    #[serde(default = "default_10000_bp")]
    pub sustained_duty_bp: u32,
    #[serde(default)]
    pub supply_save_bp: u32,
    /// Immutable Contract-3 frozen asset markers (`06_final_design.md §2, §4.3`).
    #[serde(default)]
    pub spec_revision: u32,
    #[serde(default)]
    pub law_epoch: u32,
}

fn default_true_bool() -> bool {
    true
}

fn default_10000_bp() -> u32 {
    10_000
}

fn default_block_one() -> u16 {
    1
}

/// Immutable per-slot certified component snapshot frozen on keel laying (`ShipOriginV2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledComponentSnapV2 {
    pub slot_id: String,
    pub category: ComponentCategory,
    pub component_id: String,
    pub component_name: String,
    pub revision: u16,
    pub subtype: String,
    pub process_id: String,
    pub innovation_score_bp: u32,
}

/// Frozen ship provenance & bespoke technical generation record (`ShipOriginV2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipOriginV2 {
    pub hull_serial: String,
    pub block_label: String,
    pub keel_laid_day: u64,
    pub commissioned_day: u64,
    pub yard_scale: YardScale,
    #[serde(default)]
    pub installed_components: Vec<InstalledComponentSnapV2>,
}

/// Immutable archive of a certified component revision (`"{component_id}@r{rev}"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertifiedComponentSnapshotV2 {
    pub revision_key: String,
    pub component_id: String,
    pub name: String,
    pub category: ComponentCategory,
    pub subtype: String,
    pub material_family: MaterialFamily,
    pub process_id: String,
    pub revision: u16,
    pub intensity_bp: u16,
    pub tuning_bp: u16,
    pub certified_day: u64,
    pub specs: ComponentSpecsV2,
    #[serde(default)]
    pub spec_revision: u32,
    #[serde(default)]
    pub law_epoch: u32,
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
    pub parent_blueprint_id: Option<BlueprintId>,
    #[serde(default = "default_block_one")]
    pub block_number: u16,
    #[serde(default)]
    pub prototype_tested: bool,
    /// Series production maturity in bp (0..=10000): cuts build labor up to -25% on Small series hulls.
    #[serde(default)]
    pub maturity_bp: u32,
    #[serde(default)]
    pub patent_id: Option<String>,
    pub specs: FrozenShipSpecs,
    pub built_count: u32,
    pub created_day: u64,
    // --- [lego-ship-architect] ---
    #[serde(default)]
    pub block_layout: Option<crate::v2::ship_blocks::MacroBlockLayout>,
    #[serde(default)]
    pub block_eval: Option<crate::v2::ship_blocks::MacroBlockEvaluation>,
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
    #[serde(default)]
    pub origin: Option<ShipOriginV2>,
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

/// Strictly conserved population pool per planet (all in persons, 1 pop = 100,000 persons).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanetPopPool {
    pub civilian_persons: i64,
    pub training_persons: i64,
    pub naval_reserve_persons: i64,
    pub demob_persons: i64,
    pub assigned_ship_persons: i64,
    #[serde(default)]
    pub ground_training_persons: i64,
    #[serde(default)]
    pub ground_garrison_persons: i64,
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
            + self.ground_training_persons
            + self.ground_garrison_persons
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
    // --- [p5a-swarm-multicorp] ---
    #[serde(default)]
    pub corp_quote_seller_id: Option<CorpId>,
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

// --- [phase0-clock-ledger] ---
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettlementMode {
    #[default]
    LegacyPrepaid,
    RollingMilestone,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MilestoneStageEscrow {
    pub stage_index: u8,
    /// Stage material pass-through cost M_k.
    pub material_pass_through: Milli,
    /// Stage engineering & integration service fee S_k.
    pub service_fee: Milli,
    #[serde(default)]
    pub funded: bool,
    #[serde(default)]
    pub material_released: Milli,
    #[serde(default)]
    pub service_released: Milli,
    #[serde(default)]
    pub completed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollingMilestoneSchedule {
    pub stages: Vec<MilestoneStageEscrow>,
    pub current_stage: u8,
    #[serde(default)]
    pub funding_hold: bool,
    #[serde(default)]
    pub funding_hold_days: u32,
    #[serde(default)]
    pub in_layup_mooring: bool,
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
    // --- [phase0-clock-ledger] ---
    #[serde(default)]
    pub settlement_mode: SettlementMode,
    #[serde(default)]
    pub milestone_schedule: Option<RollingMilestoneSchedule>,
    /// Immutable Contract-3 escrow freeze markers (`06_final_design.md §2, §4.3`).
    #[serde(default)]
    pub spec_revision: u32,
    #[serde(default)]
    pub law_epoch: u32,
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
    // --- [prototype-pitch-ai] ---
    #[serde(default)]
    pub pitch_book: super::ship_pitch::PitchBook,
    // --- [phase2-patent-ecosystem] ---
    #[serde(default)]
    pub patent_ecosystem: super::patent_ecosystem::PatentEcosystemBook,
    // --- [p3-blindbox-century] ---
    #[serde(default)]
    pub blind_box_book: super::blind_box::BlindBoxBook,
    // --- [p4b-regional-yards] ---
    #[serde(default)]
    pub regional_shipyards: super::regional_shipyards::RegionalShipyardsBook,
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

/// Strategic war goal held by each belligerent in a bilateral war.
///
/// - Defender always starts at `DefeatInvader` (击退入侵), which liberates homeland and drives
///   back the invader without auto-annexing enemy border systems on peace.
/// - Attacker starts at `Annex` (有限边境兼并), authorizing transfer of occupied non-capital
///   enemy systems on peace.
/// - During an active counter-offensive after liberating homeland, a defender may switch AT MOST
///   ONCE to `Annex` or `Vassalize` (incurring an immediate war-support shock).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarGoal {
    #[default]
    DefeatInvader,
    Annex,
    Vassalize,
}

impl WarGoal {
    pub fn label_zh(self) -> &'static str {
        match self {
            WarGoal::DefeatInvader => "击退入侵",
            WarGoal::Annex => "领土兼并",
            WarGoal::Vassalize => "附庸化",
        }
    }
}

/// Canonical bilateral war key for two polities (`min::max`).
pub fn canonical_war_key(a: &str, b: &str) -> String {
    if a <= b {
        format!("{a}::{b}")
    } else {
        format!("{b}::{a}")
    }
}

/// Authoritative record of an active bilateral war, persisted in `Ledger::wars`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WarRecord {
    pub initiator: PolityId,
    pub defender: PolityId,
    pub start_day: u64,
    /// Snapshot of pre-war system ownership for both belligerents at declaration time.
    pub original_borders: BTreeMap<SystemId, PolityId>,
    pub initiator_goal: WarGoal,
    pub defender_goal: WarGoal,
    pub initiator_goal_switched: bool,
    pub defender_goal_switched: bool,
    /// True once enemy forces entered or occupied any home system of the defender.
    pub defender_homeland_invaded: bool,
    /// True once defender has liberated homeland and pushed warships into enemy space.
    pub defender_counter_offensive: bool,
    /// First day homeland safety was restored after an invasion (triggers gentle support decay).
    pub last_safety_restored_day: Option<u64>,
}

/// Tributary vassalage term established via a `Vassalize` war goal peace settlement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VassalAgreement {
    pub overlord: PolityId,
    pub tribute_bp: u16,
    pub established_month: u32,
    pub until_month: u32,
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
    #[serde(default)]
    pub last_city_consumption_tax: Milli,
    #[serde(default)]
    pub last_domestic_corp_tax: Milli,
    #[serde(default)]
    pub last_player_corp_tax: Milli,
    pub last_monthly_tariff_revenue: Milli,
    #[serde(default)]
    pub current_month_tariff_acc: Milli,
    pub last_monthly_expense: Milli,
    #[serde(default)]
    pub wonders: BTreeMap<EmpireWonderKind, WonderProgress>,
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
    #[serde(alias = "hull")]
    HullShell,
    #[serde(alias = "payload")]
    Cabin,
    #[serde(alias = "avionics")]
    Control,
    Radiator,
    Weapon,
}

impl ComponentCategory {
    pub const ALL: [ComponentCategory; 7] = [
        ComponentCategory::Thruster,
        ComponentCategory::Reactor,
        ComponentCategory::HullShell,
        ComponentCategory::Cabin,
        ComponentCategory::Control,
        ComponentCategory::Radiator,
        ComponentCategory::Weapon,
    ];

    pub fn workshop_id(self) -> &'static str {
        match self {
            ComponentCategory::Thruster => "propulsion_shop",
            ComponentCategory::Reactor => "power_shop",
            ComponentCategory::HullShell => "structures_shop",
            ComponentCategory::Cabin => "habitat_shop",
            ComponentCategory::Control => "electronics_shop",
            ComponentCategory::Radiator => "thermal_shop",
            ComponentCategory::Weapon => "ordnance_shop",
        }
    }

    pub fn workshop_name_zh(self) -> &'static str {
        match self {
            ComponentCategory::Thruster => "推进引擎车间",
            ComponentCategory::Reactor => "能源反应堆车间",
            ComponentCategory::HullShell => "船壳与装甲铸造车间",
            ComponentCategory::Cabin => "功能舱室制造车间",
            ComponentCategory::Control => "飞控与航电洁净车间",
            ComponentCategory::Radiator => "热控与散热器车间",
            ComponentCategory::Weapon => "重型武备兵工厂",
        }
    }

    pub fn art_key(self) -> &'static str {
        match self {
            ComponentCategory::Thruster => "workshop_propulsion",
            ComponentCategory::Reactor => "workshop_power",
            ComponentCategory::HullShell => "workshop_structures",
            ComponentCategory::Cabin => "workshop_habitat",
            ComponentCategory::Control => "workshop_electronics",
            ComponentCategory::Radiator => "workshop_thermal",
            ComponentCategory::Weapon => "workshop_ordnance",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            ComponentCategory::Thruster => "推进引擎",
            ComponentCategory::Reactor => "能源反应堆",
            ComponentCategory::HullShell => "舰体外壳装甲",
            ComponentCategory::Cabin => "功能舱室",
            ComponentCategory::Control => "飞控与航电",
            ComponentCategory::Radiator => "热控散热系统",
            ComponentCategory::Weapon => "舰载武备",
        }
    }

    pub fn allowed_zone(self, subtype: &str) -> &'static str {
        match self {
            ComponentCategory::Thruster => "stern",
            ComponentCategory::Reactor => "internal",
            ComponentCategory::HullShell => match subtype {
                "reactive_armor" => "exterior",
                _ => "hull_shell",
            },
            ComponentCategory::Cabin => "internal",
            ComponentCategory::Control => "internal",
            ComponentCategory::Radiator => "exterior",
            ComponentCategory::Weapon => "hardpoint",
        }
    }

    pub fn governing_law(self) -> PhysicsDomain {
        match self {
            ComponentCategory::Thruster => PhysicsDomain::Magnetoplasma,
            ComponentCategory::Reactor => PhysicsDomain::FusionEnergetics,
            ComponentCategory::HullShell
            | ComponentCategory::Cabin
            | ComponentCategory::Radiator => PhysicsDomain::RadiativeThermo,
            ComponentCategory::Weapon | ComponentCategory::Control => {
                PhysicsDomain::Electrodynamics
            }
        }
    }

    pub fn from_workshop_id(workshop_id: &str) -> Option<Self> {
        match workshop_id {
            "propulsion_shop" => Some(ComponentCategory::Thruster),
            "power_shop" => Some(ComponentCategory::Reactor),
            "structures_shop" | "foundry" => Some(ComponentCategory::HullShell),
            "habitat_shop" | "synthetics" => Some(ComponentCategory::Cabin),
            "electronics_shop" | "cleanroom" => Some(ComponentCategory::Control),
            "thermal_shop" => Some(ComponentCategory::Radiator),
            "ordnance_shop" | "subsystem_line" => Some(ComponentCategory::Weapon),
            _ => None,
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
    // --- V2.3 Orthogonal Anti-Dominant-Meta Component Axes ---
    #[serde(default)]
    pub kinetic_resist_bp: u32,
    #[serde(default)]
    pub thermal_resist_bp: u32,
    #[serde(default)]
    pub evasion_bp: i32,
    #[serde(default)]
    pub ew_power_bp: u32,
    #[serde(default)]
    pub ew_resist_bp: i32,
    #[serde(default)]
    pub damage_control_bp: u32,
    #[serde(default)]
    pub fleet_cmd_bp: u32,
    #[serde(default)]
    pub supply_save_bp: u32,
    #[serde(default)]
    pub burst_capacity_bp: u32,
    #[serde(default)]
    pub pd_intercept_milli: i64,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InstalledPartCondition {
    #[default]
    Active,
    Damaged,
    Malfunctioning,
    Destroyed,
    Scrapped,
}

impl InstalledPartCondition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Damaged => "damaged",
            Self::Malfunctioning => "malfunctioning",
            Self::Destroyed => "destroyed",
            Self::Scrapped => "scrapped",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Active => "在役正常",
            Self::Damaged => "战损带伤",
            Self::Malfunctioning => "故障限功率",
            Self::Destroyed => "损毁停机",
            Self::Scrapped => "已换装报废",
        }
    }

    /// Destroyed or scrapped parts immediately cease monthly component maintenance billing (`0 Cr/m`).
    #[inline]
    pub fn bills_monthly_upkeep(self) -> bool {
        matches!(self, Self::Active | Self::Damaged | Self::Malfunctioning)
    }

    #[inline]
    pub fn condition_key(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Malfunctioning => "malfunctioning",
            Self::Damaged => "damaged",
            Self::Destroyed => "destroyed",
            Self::Scrapped => "scrapped",
        }
    }

    #[inline]
    pub fn condition_upkeep_mult_bp_with_data(
        self,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> i64 {
        data.maintenance_and_reliability
            .condition_upkeep_mult_bp
            .get(self.condition_key())
            .copied()
            .unwrap_or(0)
    }

    #[inline]
    pub fn condition_upkeep_mult_bp(self) -> i64 {
        self.condition_upkeep_mult_bp_with_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
        )
    }
}

#[inline]
pub fn component_category_key(cat: ComponentCategory) -> &'static str {
    match cat {
        ComponentCategory::Cabin => "cabin",
        ComponentCategory::HullShell => "hull_shell",
        ComponentCategory::Weapon => "weapon",
        ComponentCategory::Control => "control",
        ComponentCategory::Thruster => "thruster",
        ComponentCategory::Radiator => "radiator",
        ComponentCategory::Reactor => "reactor",
    }
}

#[inline]
pub fn hull_class_sla_key(hull_class: HullClass, is_titan: bool) -> &'static str {
    if is_titan {
        return "titan";
    }
    match hull_class {
        HullClass::Battleship => "battleship",
        HullClass::Cruiser => "cruiser",
        HullClass::Destroyer => "destroyer",
        HullClass::Corvette => "corvette",
        HullClass::Colony => "colony",
        HullClass::Freighter => "freighter",
        HullClass::Mining => "mining",
        HullClass::Survey => "survey",
    }
}

/// Pure-integer reliability-to-maintenance cost multiplier (`bp`, `10_000 == 1.00x`),
/// evaluated directly from the active Lua-baked `reliability_upkeep_mult_1d` LUT & Layer-1 JSON!
#[inline]
pub fn reliability_upkeep_mult_bp_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    reliability_bp: u32,
    wear_bp: u16,
) -> i64 {
    let cfg = &data.maintenance_and_reliability.reliability_upkeep;
    let eff_rel = (reliability_bp as i64 - (wear_bp as i64) / cfg.wear_penalty_div.max(1))
        .clamp(cfg.eff_rel_min_bp, cfg.eff_rel_max_bp);
    luts.eval_1d("reliability_upkeep_mult_1d", eff_rel)
        .expect("validated reliability_upkeep_mult_1d curve")
}

#[inline]
pub fn reliability_upkeep_mult_bp(reliability_bp: u32, wear_bp: u16) -> i64 {
    let data = sc_v2_data::types::CompiledV2Data::official_base_static();
    let luts = super::policy_host::official_base_luts();
    reliability_upkeep_mult_bp_with_bundle(data, &luts, reliability_bp, wear_bp)
}

#[inline]
pub fn base_hull_monthly_sla_milli_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    hull_class: HullClass,
    is_titan: bool,
) -> Milli {
    let raw = data
        .maintenance_and_reliability
        .base_hull_monthly_sla_milli
        .get(hull_class_sla_key(hull_class, is_titan))
        .copied()
        .unwrap_or(4_000);
    Milli(raw)
}

#[inline]
pub fn base_hull_monthly_sla_milli(hull_class: HullClass, is_titan: bool) -> Milli {
    base_hull_monthly_sla_milli_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        hull_class,
        is_titan,
    )
}

#[inline]
pub fn base_part_unit_monthly_upkeep_milli_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    category: ComponentCategory,
) -> i64 {
    data.maintenance_and_reliability
        .base_part_unit_monthly_upkeep_milli
        .get(component_category_key(category))
        .copied()
        .unwrap_or(450)
}

#[inline]
pub fn base_part_unit_monthly_upkeep_milli(category: ComponentCategory) -> i64 {
    base_part_unit_monthly_upkeep_milli_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        category,
    )
}

/// Pure-integer Duane / Crow-AMSAA reliability growth curve (`bp`) evaluated strictly from
/// Layer-1 `maintenance_and_reliability.duane_reliability` + Lua-baked `duane_maturity_progress_1d`!
#[inline]
pub fn compute_duane_matured_reliability_bp_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    initial_rel_bp: u32,
    target_mature_rel_bp: u32,
    bench_cycles: u32,
    sea_trial_cycles: u32,
    combat_cycles: u32,
    service_part_months: u64,
) -> u32 {
    let cfg = &data.maintenance_and_reliability.duane_reliability;
    let init = initial_rel_bp.clamp(cfg.min_init_bp, cfg.max_rel_bp) as i128;
    let target = target_mature_rel_bp
        .max(initial_rel_bp)
        .clamp(cfg.min_target_bp, cfg.max_rel_bp) as i128;
    if target <= init {
        return init as u32;
    }
    let e: u128 = (bench_cycles as u128) * (cfg.bench_cycle_weight as u128)
        + (sea_trial_cycles as u128) * (cfg.sea_trial_cycle_weight as u128)
        + (combat_cycles as u128) * (cfg.combat_cycle_weight as u128)
        + (service_part_months.min(cfg.max_service_part_months) as u128)
            * (cfg.service_part_month_weight as u128);
    let max_exposure = data
        .i64_at(
            "/shipbuilding/maintenance_and_reliability/duane_reliability/max_weighted_exposure",
            360,
        )
        .max(1) as u128;
    let e_clamped = e.min(max_exposure) as i64;
    let maturity_bp = luts
        .eval_1d("duane_maturity_progress_1d", e_clamped)
        .map(|v| v as i128)
        .unwrap_or_else(|| {
            ((((e * 100).isqrt() as i128) * (cfg.maturity_isqrt_scale as i128))
                / (cfg.maturity_isqrt_div.max(1) as i128))
                .clamp(0, 10_000)
        });
    (init + ((target - init) * maturity_bp) / 10_000) as u32
}

#[inline]
pub fn compute_duane_matured_reliability_bp(
    initial_rel_bp: u32,
    target_mature_rel_bp: u32,
    bench_cycles: u32,
    sea_trial_cycles: u32,
    combat_cycles: u32,
    service_part_months: u64,
) -> u32 {
    let data = sc_v2_data::types::CompiledV2Data::official_base_static();
    let luts = super::policy_host::official_base_luts();
    compute_duane_matured_reliability_bp_with_bundle(
        data,
        &luts,
        initial_rel_bp,
        target_mature_rel_bp,
        bench_cycles,
        sea_trial_cycles,
        combat_cycles,
        service_part_months,
    )
}

fn default_maint_full_bp() -> u32 {
    10_000
}

/// Base operational criticality weight of each component category read from Layer-1 JSON.
pub fn part_maint_criticality_weight_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    cat: ComponentCategory,
) -> i64 {
    data.maintenance_and_reliability
        .category_criticality_weights
        .get(component_category_key(cat))
        .copied()
        .unwrap_or(100)
}

pub fn part_maint_criticality_weight(cat: ComponentCategory) -> i64 {
    part_maint_criticality_weight_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        cat,
    )
}

/// Pure-integer convex marginal performance impact read from Layer-1 JSON + Lua-baked `maint_convex_weight_mult_1d`.
pub fn part_maint_dynamic_marginal_weight_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    cat: ComponentCategory,
    funding_bp: u32,
) -> i64 {
    let base_w = part_maint_criticality_weight_with_data(data, cat);
    let d = 10_000i64.saturating_sub(i64::from(funding_bp.min(10_000)));
    let convex_mult_bp = luts
        .eval_1d("maint_convex_weight_mult_1d", d)
        .unwrap_or_else(|| {
            let div = data
                .maintenance_and_reliability
                .convex_rationing
                .convex_overtake_divisor
                .max(1);
            10_000i64.saturating_add((d.saturating_mul(d)) / div)
        });
    (base_w.saturating_mul(convex_mult_bp)) / 10_000
}

pub fn part_maint_dynamic_marginal_weight(cat: ComponentCategory, funding_bp: u32) -> i64 {
    let data = sc_v2_data::types::CompiledV2Data::official_base_static();
    let luts = super::policy_host::official_base_luts();
    part_maint_dynamic_marginal_weight_with_bundle(data, &luts, cat, funding_bp)
}

/// Pure-integer operational performance multiplier (`effective_perf_bp`) evaluated strictly from
/// the Lua-baked `maint_perf_from_funding_1d` LUT!
pub fn part_maint_perf_from_funding_bp_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    funding_bp: u32,
) -> u32 {
    let f = i64::from(funding_bp.min(10_000));
    let cfg = &data.maintenance_and_reliability.convex_rationing;
    luts.eval_1d("maint_perf_from_funding_1d", f)
        .map(|v| v.clamp(i64::from(cfg.perf_floor_bp), 10_000) as u32)
        .unwrap_or_else(|| {
            let d = 10_000 - f;
            let linear = (d * cfg.perf_linear_bp) / 10_000;
            let quad = (d * d * cfg.perf_quad_bp) / 100_000_000;
            (10_000 - linear - quad).clamp(i64::from(cfg.perf_floor_bp), 10_000) as u32
        })
}

pub fn part_maint_perf_from_funding_bp(funding_bp: u32) -> u32 {
    let data = sc_v2_data::types::CompiledV2Data::official_base_static();
    let luts = super::policy_host::official_base_luts();
    part_maint_perf_from_funding_bp_with_bundle(data, &luts, funding_bp)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipInstalledPartRecord {
    pub part_instance_id: String,
    pub slot_or_region: String,
    pub category: ComponentCategory,
    pub component_id: String,
    pub component_name: String,
    pub subtype: String,
    pub revision: u16,
    pub quantity: u32,
    pub source_vendor_id: Option<String>,
    pub reliability_bp: u32,
    pub wear_bp: u16,
    pub condition: InstalledPartCondition,
    pub operating_months: u32,
    pub base_unit_upkeep_milli: i64,
    pub last_month_upkeep_paid: Milli,
    /// Actual maintenance funding ratio allocated by the builder MegaCorp this month (`0..=10_000 bp`).
    #[serde(default = "default_maint_full_bp")]
    pub maint_funding_bp: u32,
    /// Real operational performance multiplier (`4_200..=10_000 bp`) derived from `maint_funding_bp`.
    #[serde(default = "default_maint_full_bp")]
    pub effective_perf_bp: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ShipMaintenanceLedgerRecord {
    pub ship_id: ShipId,
    pub builder_corp_id: CorpId,
    pub hull_reliability_bp: u32,
    pub base_hull_sla_fee: Milli,
    pub last_month_sla_due: Milli,
    pub last_month_sla_paid: Milli,
    pub cumulative_sla_paid: Milli,
    pub deferred_months: u16,
    pub active_parts: Vec<ShipInstalledPartRecord>,
    pub retired_parts_count: u32,
    pub destroyed_parts_count: u32,
    pub combat_malfunctions_suffered: u32,
    /// Criticality-weighted hull performance multiplier (`4_200..=10_000 bp`) reflecting deferred maintenance.
    #[serde(default = "default_maint_full_bp")]
    pub deferred_maint_perf_bp: u32,
    /// Ratio of builder's part maintenance budget to full demand (`0..=10_000 bp`).
    #[serde(default = "default_maint_full_bp")]
    pub part_maint_budget_ratio_bp: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ComponentReliabilityTelemetry {
    pub initial_teething_rel_bp: u32,
    pub target_mature_rel_bp: u32,
    pub current_matured_rel_bp: u32,
    pub bench_test_cycles: u32,
    pub sea_trial_cycles: u32,
    pub combat_stress_cycles: u32,
    pub fleet_operating_part_months: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CorpMaintenanceSummary {
    pub active_maintained_hulls: u32,
    pub active_maintained_parts: u32,
    pub vendor_sourced_active_parts: u32,
    pub destroyed_or_scrapped_parts_total: u32,
    pub last_month_sla_revenue: Milli,
    #[serde(default)]
    pub last_month_passive_other_revenue: Milli,
    /// Coupons are expensed but never activate idle shipyard capacity.
    #[serde(default)]
    pub bond_interest_this_month: Milli,
    pub last_month_vendor_part_upkeep: Milli,
    pub last_month_inhouse_service_cost: Milli,
    pub cumulative_sla_revenue: Milli,
    pub cumulative_vendor_part_upkeep: Milli,
    pub cumulative_inhouse_service_cost: Milli,
}

/// Per-corporation, per-future-domain empirical observation pool & Q30 `LDLᵀ` fitted model state
/// (`06_final_design.md §4.1–§4.2`). Strictly contains ZERO hidden truth fields!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainObservationState {
    pub domain_id: String,
    pub pool: sc_v2_data::ops::fitting::ObservationPool,
    pub fitted: sc_v2_data::ops::fitting::FittedDomainModel,
    /// Monotonic orthogonal sample counter used in `DetRng(rng_secret, "v2_sci_sample", (corp, domain, seq))`.
    #[serde(default)]
    pub sample_seq: u64,
    /// Probe failure count in the current month (capped by AI monthly loss budget).
    #[serde(default)]
    pub monthly_failures: u32,
    /// Last explicit UI/CLI slice context for deterministic curve rendering.
    #[serde(default = "default_slice_x2_bp")]
    pub last_slice_x2_bp: u16,
    #[serde(default)]
    pub last_slice_material: MaterialFamily,
    #[serde(default = "default_10000_bp")]
    pub last_slice_scale_bp: u32,
}

fn default_slice_x2_bp() -> u16 {
    5_000
}

impl Default for MaterialFamily {
    fn default() -> Self {
        MaterialFamily::Superalloy
    }
}

impl DomainObservationState {
    pub fn new(domain_id: impl Into<String>) -> Self {
        Self {
            domain_id: domain_id.into(),
            pool: sc_v2_data::ops::fitting::ObservationPool::new(),
            fitted: sc_v2_data::ops::fitting::FittedDomainModel::default(),
            sample_seq: 0,
            monthly_failures: 0,
            last_slice_x2_bp: 5_000,
            last_slice_material: MaterialFamily::Superalloy,
            last_slice_scale_bp: 10_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedBenchOutcomeV2 {
    pub bundle_hash: String,
    pub cosmos_genesis_id: String,
    pub reserved_sample_seq: u64,
    pub revision: u16,
    pub intensity_bp: u16,
    pub tuning_bp: u16,
    pub material_idx: u8,
    pub process_id: String,
    pub truth_u1: i64,
    pub truth_u2: i64,
    pub noise_roll_bp: i64,
    pub outcome: super::policy_host::ObservationOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingObsKindV2 {
    Wreckage,
    SeaTrial {
        pub_u1: i64,
        pub_u2: i64,
        truth_u1: i64,
        truth_u2: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingDailyScienceObsV2 {
    pub domain_id: String,
    pub x1_bp: i64,
    pub x2_bp: i64,
    pub scale_bp: i64,
    pub material_family: MaterialFamily,
    pub noise_roll_bp: i64,
    pub noise_tier: u8,
    pub grant_w: u32,
    pub day: u64,
    pub kind: PendingObsKindV2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpScienceBook {
    #[serde(default)]
    pub royalties_this_month: Milli,
    pub basic_monthly_budget: Milli,
    pub materials_monthly_budget: Milli,
    pub physics_laws: BTreeMap<PhysicsDomain, PhysicsLawState>,
    pub materials: BTreeMap<MaterialFamily, MaterialScienceState>,
    pub components: BTreeMap<String, ComponentDesignV2>,
    pub patents: BTreeMap<String, PatentRecordV2>,
    /// Tech diffusion to NPC shipyards from long-running OpenLicense patents (bp).
    pub npc_tech_diffusion_bp: u32,
    /// Immutable historical snapshots of certified component revisions (`"{id}@r{rev}"`).
    #[serde(default)]
    pub certified_snapshots: BTreeMap<String, CertifiedComponentSnapshotV2>,
    /// Deduplication registry of `(hull_class, sorted_certified_component_revs)` already sea-trialed.
    #[serde(default)]
    pub sea_trialed_signatures: BTreeSet<String>,
    /// Per-component Duane reliability maturation telemetry (bench tests + sea trials + combat + fleet part-months).
    #[serde(default)]
    pub reliability_telemetry: BTreeMap<String, ComponentReliabilityTelemetry>,
    /// Recurring aftermarket PBL hull SLA revenue & installed component vendor/in-house maintenance summary.
    #[serde(default)]
    pub maintenance_summary: CorpMaintenanceSummary,
    /// P2: Per-domain 112-slot raw immutable observation pools & Q30 `LDLᵀ` empirical models (6 future domains).
    #[serde(default)]
    pub domain_states: BTreeMap<String, DomainObservationState>,
    /// P2: Atomic idempotency registry for `ScheduleScienceProbe` anti-spam/dedup gate.
    #[serde(default)]
    pub probe_idempotency_keys: BTreeSet<String>,
    /// P2: Cumulative wreckage observation weight per `"{enemy_blueprint_tech_hash}:{domain_id}"` (capped at `15_000 bp`).
    #[serde(default)]
    pub wreckage_domain_weight_bp: BTreeMap<String, u32>,
    /// Persisted pre-staged bench-test `TruthHost` outcomes keyed by `design_id` (zero process-global static map).
    #[serde(default)]
    pub staged_bench_outcomes: BTreeMap<String, StagedBenchOutcomeV2>,
    /// Persisted daily wreckage & daily-completing sea-trial observations awaiting month-end `TruthHost` batch flush.
    #[serde(default)]
    pub pending_daily_observations: Vec<PendingDailyScienceObsV2>,
    /// Timed 3-stage iterative physical science probe campaigns (sealed checkpoints committed daily with 0 Lua calls).
    #[serde(default)]
    pub active_probes: Vec<ActiveScienceProbe>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeCheckpointSample {
    pub stage_idx: u8,
    pub noise_tier: u8,
    pub weight_bp: u32,
    pub outcome: crate::v2::policy_host::ObservationOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveScienceProbe {
    pub probe_id: String,
    pub domain_id: String,
    pub intensity_bp: u16,
    pub tuning_bp: u16,
    pub material_family: MaterialFamily,
    pub scale_bp: u32,
    pub sample_seq: u64,
    pub pub_u1: i64,
    pub pub_u2: i64,
    pub cost_escrowed: Milli,
    pub idempotency_key: String,
    pub total_days: u32,
    pub days_left: u32,
    pub stage_completed: u8,
    pub sealed_checkpoints: Vec<ProbeCheckpointSample>,
}

impl Default for CorpScienceBook {
    fn default() -> Self {
        Self {
            royalties_this_month: Milli::ZERO,
            basic_monthly_budget: Milli::from_int(120),
            materials_monthly_budget: Milli::from_int(120),
            physics_laws: BTreeMap::new(),
            materials: BTreeMap::new(),
            components: BTreeMap::new(),
            patents: BTreeMap::new(),
            npc_tech_diffusion_bp: 0,
            certified_snapshots: BTreeMap::new(),
            sea_trialed_signatures: BTreeSet::new(),
            reliability_telemetry: BTreeMap::new(),
            maintenance_summary: CorpMaintenanceSummary::default(),
            domain_states: BTreeMap::new(),
            probe_idempotency_keys: BTreeSet::new(),
            wreckage_domain_weight_bp: BTreeMap::new(),
            staged_bench_outcomes: BTreeMap::new(),
            pending_daily_observations: Vec::new(),
            active_probes: Vec::new(),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProductionLineMode {
    /// Dedicated series flow line locked to `assigned_component_ids` (0% OEM surcharge, -30% component labor, -10% component material; 120 cash + 15d retool)
    DedicatedFlowLine,
    /// Flexible multi-model job shop (default: any Certified component in-house at +8% setup surcharge, -10% labor, zero retool)
    #[default]
    #[serde(alias = "inhouse_vertical")]
    FlexibleJobShop,
    /// External OEM outsource interface (minimal opex/staff, bypasses local workshop queue; +26% OEM markup on Gen-0 parts, proprietary parts stay artisan batch)
    OemOutsource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum JitProcurementChannel {
    #[default]
    AutoCheapest,
    DomesticOnly,
    InternationalOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentQuoteLineV2 {
    pub component_id: String,
    pub component_name: String,
    pub category: ComponentCategory,
    #[serde(default)]
    pub workshop_id: String,
    pub quantity: u32,
    /// "inhouse_dedicated_line" | "inhouse_flexible_line" | "artisan_prototype_batch" | "external_oem"
    pub source_kind: String,
    pub unit_surcharge: Milli,
    pub subtotal_surcharge: Milli,
    pub labor_saved_hours: u32,
    #[serde(default)]
    pub workshop_labor_hours: u32,
    #[serde(default)]
    pub queue_wait_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialQuoteLineV2 {
    pub resource_id: String,
    pub required_qty: Milli,
    pub concession_credit_qty: Milli,
    pub order_qty: Milli,
    /// "domestic" | "international" | "concession_self" | "blocked"
    pub channel: String,
    pub unit_price: Milli,
    pub tariff_or_subsidy_total: Milli,
    pub subtotal: Milli,
    pub embargo_blocked: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipBuildQuoteV2 {
    /// The only obstacles are material shortages. A zero-cost batch only signals demand.
    #[serde(default)]
    pub can_stage: bool,
    #[serde(default)]
    pub batch_due: Milli,
    pub blueprint_id: String,
    pub blueprint_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub process_id: String,
    pub deployment_mode: String,
    pub channel_mode: JitProcurementChannel,
    pub quote_hash: String,
    pub valid: bool,
    pub errors: Vec<String>,
    pub is_prototype_trial: bool,
    pub series_index: u32,
    pub series_learning_bp: u32,
    pub effective_labor_hours: u32,
    pub workshop_wait_days: u32,
    pub assembly_days: u32,
    pub estimated_build_days: u32,
    pub bottleneck_workshop_id: Option<String>,
    pub process_match_bonus: bool,
    pub component_lines: Vec<ComponentQuoteLineV2>,
    pub material_lines: Vec<MaterialQuoteLineV2>,
    pub components_oem_surcharge: Milli,
    pub materials_total: Milli,
    pub tariff_net_total: Milli,
    pub concession_savings: Milli,
    pub grand_total_cash_due: Milli,
    pub corp_cash_available: Milli,
    pub affordable: bool,
    pub hq_blockaded: bool,
}

/// Real finite-capacity order-bound component sub-task queued inside one of the 7 Component Workshops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopOrderTaskV2 {
    pub id: String,
    pub ship_job_id: String,
    pub workshop_id: String,
    pub component_id: String,
    pub component_name: String,
    pub quantity: u32,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub dedicated_applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkshopLineState {
    /// "propulsion_shop" | "power_shop" | "structures_shop" | "habitat_shop" | "electronics_shop" | "thermal_shop" | "ordnance_shop"
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: Option<ComponentCategory>,
    #[serde(default)]
    pub art_key: String,
    pub level: u8,
    pub base_daily_labor: u32,
    #[serde(default)]
    pub line_mode: ProductionLineMode,
    #[serde(default = "default_process_std")]
    pub specialized_process: String,
    /// Certified Component IDs tooled on this DedicatedFlowLine (capacity = level * 2).
    #[serde(default)]
    pub assigned_component_ids: Vec<String>,
    /// Days remaining before a DedicatedFlowLine retooling finishes (runs at Flexible rate during retool).
    #[serde(default)]
    pub retool_days_left: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsConvoyV2 {
    #[serde(default)]
    pub reserved_until: u64,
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

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MaterialSupplierKind {
    DomesticFirm {
        planet_id: PlanetId,
        firm_id: String,
    },
    DomesticMarket {
        polity_id: PolityId,
    },
    ForeignPartner {
        polity_id: PolityId,
    },
}

impl MaterialSupplierKind {
    pub fn key(&self) -> String {
        match self {
            MaterialSupplierKind::DomesticFirm { planet_id, firm_id } => {
                format!("firm:{planet_id}:{firm_id}")
            }
            MaterialSupplierKind::DomesticMarket { polity_id } => {
                format!("market:{polity_id}")
            }
            MaterialSupplierKind::ForeignPartner { polity_id } => {
                format!("partner:{polity_id}")
            }
        }
    }

    pub fn label_zh(&self) -> String {
        match self {
            MaterialSupplierKind::DomesticFirm { firm_id, .. } => format!("国内企业 {firm_id}"),
            MaterialSupplierKind::DomesticMarket { polity_id } => format!("国内现货市场 ({polity_id})"),
            MaterialSupplierKind::ForeignPartner { polity_id } => format!("跨境贸易伙伴 ({polity_id})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitBatchStatus {
    InTransit,
    DelayedBlockade,
    Delivered,
    LostOrAborted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialTransitBatch {
    pub batch_id: String,
    pub po_id: String,
    pub job_id: String,
    pub resource_id: String,
    pub supplier: MaterialSupplierKind,
    pub origin_system_id: SystemId,
    pub dest_system_id: SystemId,
    pub qty: Milli,
    pub unit_price: Milli,
    pub dispatched_day: u64,
    pub original_eta_day: u64,
    pub latest_eta_day: u64,
    pub freight_reserved_days: u64,
    pub status: TransitBatchStatus,
    #[serde(default)]
    pub settled_notice_id: Option<String>,
    /// Where physical goods land if the linked shipyard job was already cancelled while in transit.
    #[serde(default)]
    pub fallback_owner: Option<OwnerId>,
    #[serde(default)]
    pub fallback_location: Option<LocationId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialOrderStatus {
    Open,
    OverduePriority,
    PartiallyCancelled,
    Cancelled,
    Fulfilled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialPurchaseOrder {
    pub id: String,
    pub job_id: String,
    pub corp_id: CorpId,
    pub resource_id: String,
    pub supplier: MaterialSupplierKind,
    pub supplier_key: String,
    #[serde(default)]
    pub is_replacement: bool,
    #[serde(default)]
    pub parent_po_id: Option<String>,
    pub order_day: u64,
    /// Original promised due date derived from real supplier/transit lead time. NEVER reset on extension!
    pub original_due_day: u64,
    pub latest_eta_day: u64,
    pub staging_deadline_day: u64,
    pub unit_price: Milli,
    pub prepaid_total: Milli,
    pub prepaid_remaining: Milli,
    pub ordered_qty: Milli,
    pub received_qty: Milli,
    pub in_transit_qty: Milli,
    pub pending_qty: Milli,
    pub cancelled_qty: Milli,
    pub refunded_qty: Milli,
    pub refund_cash_paid: Milli,
    /// Explicit receivable balance when real prepaid account lacked sufficient cash for refund (ZERO money creation).
    pub receivable_balance: Milli,
    pub status: MaterialOrderStatus,
    #[serde(default)]
    pub route_temporarily_blocked: bool,
    #[serde(default)]
    pub cancel_reason: Option<String>,
    #[serde(default)]
    pub in_transit_batches: Vec<MaterialTransitBatch>,
    #[serde(default)]
    pub cancellation_processed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialGapNotice {
    pub job_id: String,
    pub resource_id: String,
    pub gap_qty: Milli,
    pub estimated_cost: Milli,
    pub available_cash: Milli,
    pub reason: String,
    pub last_checked_day: u64,
}

fn default_channel_mode() -> JitProcurementChannel {
    JitProcurementChannel::AutoCheapest
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipyardJobV2 {
    // Original per-line subtotals, never repriced at refund time.
    #[serde(default)]
    pub materials_prepaid: BTreeMap<String, Milli>,
    #[serde(default)]
    pub spot_replacement: bool,
    #[serde(default)]
    pub materials_ordered: std::collections::BTreeMap<String,Milli>,
    #[serde(default)]
    pub materials_due: std::collections::BTreeMap<String,Milli>,
    #[serde(default = "default_channel_mode")]
    pub procurement_channel: JitProcurementChannel,
    #[serde(default)]
    pub staging_deadline_day: u64,
    /// Locked stock already reserved for this job that has not yet offset `materials_due`.
    #[serde(default)]
    pub locked_unused_stock: BTreeMap<String, Milli>,
    /// Per-resource canonical supplier keys that failed/halted and must be skipped until recovered.
    #[serde(default)]
    pub failed_suppliers: BTreeMap<String, Vec<String>>,
    pub id: String,
    pub blueprint_id: BlueprintId,
    pub contract_id: Option<ContractId>,
    pub lot_id: Option<DeliveryLotId>,
    pub house_deal_id: Option<String>,
    /// "export" | "corp_fleet" | "contract" | "house_deal"
    #[serde(default = "default_deployment_mode")]
    pub deployment_mode: String,
    #[serde(default)]
    pub yard_scale: Option<YardScale>,
    #[serde(default)]
    pub hull_custom_name: Option<String>,
    #[serde(default)]
    pub keel_laid_day: u64,
    #[serde(default)]
    pub frozen_origin: Option<ShipOriginV2>,
    #[serde(default)]
    pub is_prototype_trial: bool,
    #[serde(default)]
    pub l2_parts_prestocked: u32,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub stage_index: u8,
    pub bom_cost_paid: Milli,
    pub system_id: SystemId,
    // --- [phase0-clock-ledger] ---
    #[serde(default)]
    pub frozen_blueprint: Option<BlueprintV2>,
    #[serde(default)]
    pub settlement_mode: SettlementMode,
    #[serde(default)]
    pub milestone_schedule: Option<RollingMilestoneSchedule>,
    /// Immutable Contract-3 escrow freeze markers (`06_final_design.md §2, §4.3`).
    #[serde(default)]
    pub spec_revision: u32,
    #[serde(default)]
    pub law_epoch: u32,
}

// --- [phase0-clock-ledger] ---
impl ShipyardJobV2 {
    pub fn can_cancel(&self) -> bool {
        self.contract_id.is_none() && self.house_deal_id.is_none()
            && !matches!(self.deployment_mode.as_str(), "carrier_prepaid" | "pitch_prototype" | "contract" | "house_deal" | "survey_ship")
    }

    pub fn is_in_layup_mooring(&self) -> bool {
        self.milestone_schedule
            .as_ref()
            .is_some_and(|s| s.in_layup_mooring)
    }
}

fn default_deployment_mode() -> String {
    "export".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpMonthlyFiling {
    #[serde(default)]
    pub safety: Option<super::projection::SafetyReserve>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CorpInfraBuildKind {
    BranchFacility { planet_id: PlanetId, kind: BranchFacilityKind },
    WorkshopUpgrade { workshop_id: String, target_level: u8 },
    AssemblyYardExpand { scale: YardScale },
    ToolingInstall { tooling_id: String },
    ConcessionInfraUpgrade { concession_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpInfraBuildJob {
    pub id: String,
    pub kind: CorpInfraBuildKind,
    pub label_zh: String,
    pub planet_id: Option<PlanetId>,
    pub system_id: Option<SystemId>,
    pub started_day: u64,
    pub total_days: u32,
    pub completed_days: u32,
    pub escrowed_cash: Milli,
    pub materials_cost_settled: Milli,
    pub depr_months: u32,
    pub monthly_depreciation: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpState {
    #[serde(default)]
    pub infra_build_queue: Vec<CorpInfraBuildJob>,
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
    pub workshop_tasks: Vec<WorkshopOrderTaskV2>,
    #[serde(default)]
    pub assembly_yards: BTreeMap<YardScale, AssemblyYardState>,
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
#[serde(default)]
pub struct V2RulesConfig {
    pub procurement_horizon_days:u32,
    pub merchant_capacity: i64,
    pub yard_pay_share_bp: i64,
    pub bond_months: u32,
    pub bond_coupon_bp: i64,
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
    // --- Economic Policy, Planet War Fatigue & War Support (Lua-parameterized) ---
    #[serde(default = "default_policy_fatigue_pp_weight_bp")]
    pub policy_fatigue_pp_weight_bp: i64,
    #[serde(default = "default_policy_fatigue_shortage_bp")]
    pub policy_fatigue_shortage_bp: i64,
    #[serde(default = "default_policy_fatigue_casualty_weight_bp")]
    pub policy_fatigue_casualty_weight_bp: i64,
    #[serde(default = "default_policy_fatigue_war_amp_bp")]
    pub policy_fatigue_war_amp_bp: i64,
    #[serde(default = "default_policy_fatigue_recovery_bp")]
    pub policy_fatigue_recovery_bp: i64,
    #[serde(default = "default_policy_unrest_threshold_bp")]
    pub policy_unrest_threshold_bp: i64,
    #[serde(default = "default_policy_unrest_cooldown_months")]
    pub policy_unrest_cooldown_months: u32,
    #[serde(default = "default_policy_birth_workforce_lag_months")]
    pub policy_birth_workforce_lag_months: u32,
    #[serde(default = "default_policy_fatigue_birth_penalty_bp")]
    pub policy_fatigue_birth_penalty_bp: i64,
    #[serde(default = "default_war_support_daily_gain_cap_bp")]
    pub war_support_daily_gain_cap_bp: i64,
    #[serde(default = "default_war_support_daily_decay_cap_bp")]
    pub war_support_daily_decay_cap_bp: i64,
    #[serde(default = "default_war_support_casualty_drag_bp")]
    pub war_support_casualty_drag_bp: i64,
    #[serde(default = "default_war_goal_switch_annex_shock_bp")]
    pub war_goal_switch_annex_shock_bp: i64,
    #[serde(default = "default_war_goal_switch_vassalize_shock_bp")]
    pub war_goal_switch_vassalize_shock_bp: i64,
    // --- Phase 4-5 Slow-Paced Bounds, Unified Focus R&D & Metric-Based Generations ---
    #[serde(default = "default_regional_yard_max_boost_bp")]
    pub regional_yard_max_boost_bp: i64,
    #[serde(default = "default_pact_join_grievance_bp")]
    pub pact_join_grievance_bp: u16,
    #[serde(default = "default_void_swarm_wave_cooldown_days")]
    pub void_swarm_wave_cooldown_days: u32,
    #[serde(default = "default_void_swarm_scale_cap_bp")]
    pub void_swarm_scale_cap_bp: u32,
    #[serde(default = "default_rolling_milestone_capital_enabled")]
    pub rolling_milestone_capital_enabled: bool,
    #[serde(default = "default_rd_generalist_ceiling_bp")]
    pub rd_generalist_ceiling_bp: i64,
    #[serde(default = "default_rd_specialist_ceiling_bp")]
    pub rd_specialist_ceiling_bp: i64,
    #[serde(default = "default_rd_gen_metric_thresholds_bp")]
    pub rd_gen_metric_thresholds_bp: [i64; 5],
    #[serde(default = "default_ship_build_time_scale_bp")]
    pub ship_build_time_scale_bp: u32,
    // --- Ground Conquest, Multi-Deck Boarding & Multi-Crisis Director ---
    #[serde(default = "default_require_ground_invasion")]
    pub require_ground_invasion_for_operational_planets: bool,
    #[serde(default = "default_crisis_mode")]
    pub crisis_mode: String,
    #[serde(default = "default_max_crisis_half_slots")]
    pub max_crisis_half_slots: u8,
    #[serde(default = "default_wild_expedition_start_month")]
    pub wild_expedition_start_month: u32,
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
fn default_policy_fatigue_pp_weight_bp() -> i64 {
    2_800
}
fn default_policy_fatigue_shortage_bp() -> i64 {
    125
}
fn default_policy_fatigue_casualty_weight_bp() -> i64 {
    12_000
}
fn default_policy_fatigue_war_amp_bp() -> i64 {
    2_500
}
fn default_policy_fatigue_recovery_bp() -> i64 {
    300
}
fn default_policy_unrest_threshold_bp() -> i64 {
    4_500
}
fn default_policy_unrest_cooldown_months() -> u32 {
    3
}
fn default_policy_birth_workforce_lag_months() -> u32 {
    18
}
fn default_policy_fatigue_birth_penalty_bp() -> i64 {
    8_000
}
fn default_war_support_daily_gain_cap_bp() -> i64 {
    15
}
fn default_war_support_daily_decay_cap_bp() -> i64 {
    10
}
fn default_war_support_casualty_drag_bp() -> i64 {
    4_000
}
fn default_war_goal_switch_annex_shock_bp() -> i64 {
    1_800
}
fn default_war_goal_switch_vassalize_shock_bp() -> i64 {
    1_200
}
fn default_regional_yard_max_boost_bp() -> i64 {
    18_500
}
fn default_pact_join_grievance_bp() -> u16 {
    5_000
}
fn default_void_swarm_wave_cooldown_days() -> u32 {
    360
}
fn default_void_swarm_scale_cap_bp() -> u32 {
    3_550
}
fn default_rolling_milestone_capital_enabled() -> bool {
    true
}
fn default_rd_generalist_ceiling_bp() -> i64 {
    11_450
}
fn default_rd_specialist_ceiling_bp() -> i64 {
    13_400
}
fn default_rd_gen_metric_thresholds_bp() -> [i64; 5] {
    [10_650, 11_300, 11_950, 12_600, 13_150]
}
fn default_ship_build_time_scale_bp() -> u32 {
    10_000
}
fn default_require_ground_invasion() -> bool {
    true
}
fn default_crisis_mode() -> String {
    "staggered".to_string()
}
fn default_max_crisis_half_slots() -> u8 {
    4
}
fn default_wild_expedition_start_month() -> u32 {
    96
}

impl V2RulesConfig {
    /// Construct `V2RulesConfig` strictly from compiled Layer-1 JSON truth `RulesData`.
    pub fn from_rules_data(d: &sc_v2_data::types::RulesData, lua_revision: u64) -> Self {
        Self {
            procurement_horizon_days: d.procurement_horizon_days,
            merchant_capacity: d.merchant_capacity,
            yard_pay_share_bp: d.yard_pay_share_bp,
            bond_months: d.bond_months,
            bond_coupon_bp: d.bond_coupon_bp,
            poll_tax_rates_bp: d.poll_tax_rates_bp,
            poll_tax_happiness_bp: d.poll_tax_happiness_bp,
            tariff_import_bp: d.tariff_import_bp,
            tariff_export_bp: d.tariff_export_bp,
            rd_deduction_cap_bp: d.rd_deduction_cap_bp,
            amt_state_rev_bp: d.amt_state_rev_bp,
            noble_handover_min_months: d.noble_handover_min_months,
            noble_handover_max_months: d.noble_handover_max_months,
            noble_loyalty_decay_bp: d.noble_loyalty_decay_bp,
            gov_term_months: d.gov_term_months,
            gov_olson_h0: d.gov_olson_h0,
            gov_purge_recovery_bp: d.gov_purge_recovery_bp,
            max_monthly_draft_bp: d.max_monthly_draft_bp,
            trade_gate_floor_bp: d.trade_gate_floor_bp,
            trade_gate_ceil_bp: d.trade_gate_ceil_bp,
            shipping_cost_per_hop_milli: d.shipping_cost_per_hop_milli,
            direct_domain_base_limit: d.direct_domain_base_limit,
            over_domain_tax_pen_bp: d.over_domain_tax_pen_bp,
            over_domain_admin_mult_bp: d.over_domain_admin_mult_bp,
            policy_fatigue_pp_weight_bp: d.policy_fatigue_pp_weight_bp,
            policy_fatigue_shortage_bp: d.policy_fatigue_shortage_bp,
            policy_fatigue_casualty_weight_bp: d.policy_fatigue_casualty_weight_bp,
            policy_fatigue_war_amp_bp: d.policy_fatigue_war_amp_bp,
            policy_fatigue_recovery_bp: d.policy_fatigue_recovery_bp,
            policy_unrest_threshold_bp: d.policy_unrest_threshold_bp,
            policy_unrest_cooldown_months: d.policy_unrest_cooldown_months,
            policy_birth_workforce_lag_months: d.policy_birth_workforce_lag_months,
            policy_fatigue_birth_penalty_bp: d.policy_fatigue_birth_penalty_bp,
            war_support_daily_gain_cap_bp: d.war_support_daily_gain_cap_bp,
            war_support_daily_decay_cap_bp: d.war_support_daily_decay_cap_bp,
            war_support_casualty_drag_bp: d.war_support_casualty_drag_bp,
            war_goal_switch_annex_shock_bp: d.war_goal_switch_annex_shock_bp,
            war_goal_switch_vassalize_shock_bp: d.war_goal_switch_vassalize_shock_bp,
            regional_yard_max_boost_bp: d.regional_yard_max_boost_bp,
            pact_join_grievance_bp: d.pact_join_grievance_bp,
            void_swarm_wave_cooldown_days: d.void_swarm_wave_cooldown_days,
            void_swarm_scale_cap_bp: d.void_swarm_scale_cap_bp,
            rolling_milestone_capital_enabled: d.rolling_milestone_capital_enabled,
            rd_generalist_ceiling_bp: d.rd_generalist_ceiling_bp,
            rd_specialist_ceiling_bp: d.rd_specialist_ceiling_bp,
            rd_gen_metric_thresholds_bp: d.rd_gen_metric_thresholds_bp,
            ship_build_time_scale_bp: d.ship_build_time_scale_bp,
            require_ground_invasion_for_operational_planets: d
                .require_ground_invasion_for_operational_planets,
            crisis_mode: d.crisis_mode.clone(),
            max_crisis_half_slots: d.max_crisis_half_slots,
            wild_expedition_start_month: d.wild_expedition_start_month,
            lua_revision,
        }
    }
}

impl Default for V2RulesConfig {
    fn default() -> Self {
        let base = sc_v2_data::types::CompiledV2Data::official_base();
        Self::from_rules_data(&base.rules, 1)
    }
}

// ============================= Commands & Outcome =============================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SeatCommand {
    AcceptOffer { quote: String },
    BankAction { action: String, #[serde(default)] amount: Milli, #[serde(default)] days: u32 },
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
    /// Set corporate profit tax rate (0..=4500 bp) for one of the 8 domestic firm sectors
    /// empire-wide (`planet_id: None`) or on a single planet (`planet_id: Some(pid)`).
    SetSectorTax {
        sector: FirmSector,
        tax_bp: u16,
        #[serde(default)]
        planet_id: Option<PlanetId>,
    },
    /// Set city consumption tax rate (0..=2500 bp) empire-wide or on a single planet.
    SetCityConsumptionTax {
        tax_bp: u16,
        #[serde(default)]
        planet_id: Option<PlanetId>,
    },
    /// Sovereign Credit subsidy directly into a specific planet's domestic sector company
    /// (boosts its cash reserve, expansion pace, and unit cost competitiveness).
    SubsidizeFirm {
        planet_id: PlanetId,
        sector: FirmSector,
        amount: Milli,
    },
    /// Sovereign Credit subsidy directly into Player B's chartered monopoly corporation.
    SubsidizePlayerCorp {
        amount: Milli,
    },
    /// Sovereign Credit-only planetary civic infrastructure commission (contractors buy materials on Domestic Market).
    BuildImperialProject {
        planet_id: PlanetId,
        project: ImperialProjectKind,
    },
    /// Sovereign Credit-only empire-wide Royal Palace / Interstellar Wonder commission.
    StartEmpireWonder {
        wonder: EmpireWonderKind,
    },
    /// Set local planetary industrial protection policy (import barrier, local preference, anti-takeover shield, focus sector rebate).
    SetLocalIndustryPolicy {
        planet_id: PlanetId,
        import_barrier_bp: u16,
        local_preference_bp: u16,
        enable_anti_takeover: bool,
        #[serde(default)]
        protected_sector: Option<FirmSector>,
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
    AppointGovernor {
        planet_id: PlanetId,
        candidate_id: CharId,
        #[serde(default)]
        local_retention_bp: Option<u16>,
    },
    SetGovernorRetention {
        planet_id: PlanetId,
        local_retention_bp: u16,
    },
    DismissGovernor { planet_id: PlanetId },
    AuditPlanet { planet_id: PlanetId, budget: Milli },
    PurgeGovernor { planet_id: PlanetId },
    AppeaseHouse { house_id: HouseId, gift: Milli },
    RevokeHouse { house_id: HouseId },
    SurveySystem {
        system_id: SystemId,
        #[serde(default)]
        budget_tier: Option<String>,
        #[serde(default)]
        extra_funding: Option<Milli>,
    },
    SettleSystem {
        system_id: SystemId,
        /// `"direct_rule"` | `"appointed_gov"` | `"feudal_fief"`
        mode: String,
        #[serde(default)]
        planet_id: Option<PlanetId>,
        #[serde(default)]
        candidate_id: Option<CharId>,
        #[serde(default)]
        local_retention_bp: Option<u16>,
        #[serde(default)]
        house_id: Option<HouseId>,
        #[serde(default)]
        house_name: Option<String>,
        #[serde(default)]
        due_bp: Option<u16>,
    },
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
    CancelPlanetConstruction { planet_id: PlanetId, job_id: String },
    CancelEmpireWonder { wonder: EmpireWonderKind },
    CancelSurveyExpedition { system_id: SystemId },
    CancelRfq { contract_id: ContractId },
    CancelGroundTraining { planet_id: PlanetId, job_id: String },
    CancelSocialSurvey { survey_id: String },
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
    SetWarGoal { target_polity: PolityId, goal: WarGoal },
    SetEconomicPolicy { mode: String, rates: Option<[u16; 8]>, security: Milli, defense_credit: bool },
    SetPayrollPlan { tax_bp: u16, monthly_offer: Milli },
    IssueWarBond { amount: Milli },

    // --- Corp R&D, Blueprints, Manufacturing, Bidding, Trade, Kickbacks ---
    BuildDemonstrator { blueprint_id:String },
    ShowcaseBlueprint { blueprint_id:String, audience:String, price:Milli, lead_days:u32 },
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
        #[serde(default)]
        hull_custom_name: Option<String>,
        #[serde(default)]
        procurement_channel: Option<JitProcurementChannel>,
        #[serde(default)]
        max_quote_total: Option<Milli>,
        #[serde(default)]
        expected_quote_hash: Option<String>,
    },
    CancelCorpInfraBuild { job_id: String },
    WithdrawRfqQuote { contract_id: ContractId },
    CancelComponentBenchTest { component_id: String },
    CancelShipBuild {
        job_id: String,
    },
    // --- [phase0-clock-ledger] ---
    MoveBuildJobToLayupMooring {
        job_id: String,
        #[serde(default)]
        resume_to_slipway: bool,
    },
    ForecloseLayupHull {
        job_id: String,
    },
    CloneBlueprintBlock {
        source_blueprint_id: BlueprintId,
        new_name: String,
        #[serde(default)]
        slot_overrides: Vec<BlueprintSlotInstallV2>,
    },
    ExpandAssemblyYard {
        scale: YardScale,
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
    RespondSurveyShipOrder {
        offer_id: String,
        accept: bool,
        #[serde(default)]
        blueprint_id: Option<BlueprintId>,
    },
    AssignRdTeams { project_id: String, teams: u32 },
    ExpandShipyardBay,
    /// Player B Chartered MegaCorp acquires equity stake (`1000..=10000 bp`) in a domestic planetary firm
    /// (earns monthly dividends, unlocks priority direct-supply contracts at >=25%, enforces 60% antitrust).
    InvestInDomesticFirm {
        firm_id: String,
        buy_stake_bp: u16,
        #[serde(default)]
        offer_lift_veto: bool,
    },
    DivestDomesticFirmEquity {
        firm_id: String,
        sell_stake_bp: u16,
    },
    SellCorpShip {
        ship_id: String,
    },
    /// Player B toggles a priority direct-supply contract (<=40% post-survival output at fair transfer price)
    /// on a domestic planetary firm where Player B holds >=25% equity.
    ToggleFirmSupplyContract {
        firm_id: String,
        enabled: bool,
    },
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
    /// P2: Atomic paid physical probe experiment against the hidden procedural cosmos (`TruthHost`),
    /// returning strictly sanitized `ObservationOutcome` into the 112-slot raw pool & refitting `Q30` `LDLᵀ`.
    ScheduleScienceProbe {
        domain_id: String,
        intensity_bp: u16,
        tuning_bp: u16,
        material_family: MaterialFamily,
        #[serde(default = "default_10000_bp")]
        scale_bp: u32,
        #[serde(default)]
        idempotency_key: Option<String>,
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
    ConfigureProductionLine {
        workshop_id: String,
        line_mode: ProductionLineMode,
        specialized_process: String,
        #[serde(default)]
        assigned_component_ids: Vec<String>,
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
    // --- [lego-ship-architect] ---
    DesignMacroBlockBlueprint {
        name: String,
        layout: crate::v2::ship_blocks::MacroBlockLayout,
        #[serde(default)]
        blueprint_id: Option<BlueprintId>,
    },
    DesignMultiDeckBlueprint {
        name: String,
        deck_layout: crate::v2::ship::DeckLayout,
        #[serde(default)]
        blueprint_id: Option<BlueprintId>,
    },
    RefitShipInteriorFitOut {
        ship_id: String,
        #[serde(with = "u8_str_key_map")]
        cell_fitouts: BTreeMap<u8, crate::v2::ship_blocks::FitOutKind>,
    },

    // --- [prototype-pitch-ai] Active Blueprint Pitch, Max-3-Round Negotiation & Sea-Trial Calibration ---
    PitchBlueprintToPolity {
        blueprint_id: String,
        target_polity_id: String,
        ask_prototype_price: Milli,
        pitch_kind: String,
    },
    ReviewBlueprintPitch {
        pitch_id: String,
        decision: String,
        #[serde(default)]
        counter_price: Option<Milli>,
        #[serde(default)]
        overrun_share_bp: Option<u16>,
        #[serde(default)]
        reason: Option<String>,
    },
    ReplyPitchCounterOffer {
        pitch_id: String,
        accept: bool,
        #[serde(default)]
        revised_ask_price: Option<Milli>,
    },
    SettleSeaTrialCalibration {
        pitch_id: String,
        action: String,
    },
    /// Designate/retrofit a reusable standing Testbed Ship (owned or secondhand), mount a subsystem
    /// for accelerated Duane reliability maturation & uncertainty reduction, or retire it back to normal duty.
    ConfigureTestbedShip {
        ship_id: String,
        action: String,
        #[serde(default)]
        component_id: Option<String>,
    },
    /// Lord issues a targeted engineering revision directive (pre-keel OR post-bare-hull sea trial)
    /// without scrapping the program; Corp applies the non-keel engineering trade-off and resubmits/outfits!
    RevisePitchDesign {
        pitch_id: String,
        directive: String,
        #[serde(default)]
        revised_ask_price: Option<Milli>,
        #[serde(default)]
        note: Option<String>,
    },

    // --- [phase2-space-city] Million-Person Space-City Economy & PortCall Resupply Charter ---
    ConfigureShipSpaceCity {
        ship_id: String,
        resupply_policy: String,
        promenade_rent_bp: u16,
        onboard_factory_mode: String,
    },
    // --- [p4a-workshop-voyager] Capital/Titan Onboard Precision Component Workshop ---
    ConfigureShipboardWorkshop {
        ship_id: ShipId,
        target_component_kind: String,
        enabled: bool,
    },

    // --- [phase2-patent-ecosystem] Multi-Frontier R&D, PatentExchange & Vendor Equity ---
    SetActiveRdFrontiers {
        frontiers: Vec<String>,
        monthly_budget_per_frontier: Milli,
    },
    PublishPatentListing {
        frontier_or_patent_id: String,
        license_mode: String,
        upfront_fee: Milli,
        per_hull_royalty: Milli,
    },
    LicenseVendorPatent {
        vendor_id: String,
        license_mode: String,
    },
    AcquireVendorEquity {
        vendor_id: String,
        target_share_bp: u16,
    },
    ToggleVendorExportEmbargo {
        vendor_id: String,
        embargo_foreign: bool,
    },
    // --- [phase2-voyager-nomads] Chartered Voyager Houses & Neutral Nomad Guilds ---
    ReviewVoyageCharter {
        house_id: HouseId,
        approve: bool,
        voyage_due_bp: u16,
    },
    AcceptVoyagerOrNomadCommission {
        commission_id: String,
        #[serde(default)]
        blueprint_id: Option<BlueprintId>,
        /// Optional existing docked hull ("大肚子"巨舱船壳) sold directly to the Voyager House / Nomad Guild
        /// and interior-refitted on its immutable `HullShell` skeleton for immediate flagship launch!
        #[serde(default)]
        existing_ship_id: Option<ShipId>,
    },
    // --- [p3-boarding-cutaway] Marine Corridor Boarding, Prisoners & Foreign Tech Reverse-Engineering ---
    LaunchMarineBoardingAssault {
        attacker_fleet_id: String,
        target_ship_id: String,
    },
    SetShipBoardingDoctrine {
        #[serde(default)]
        fleet_id: Option<FleetId>,
        #[serde(default)]
        ship_id: Option<ShipId>,
        #[serde(default)]
        ext_offense: crate::v2::boarding_combat::BoardingExtOffense,
        #[serde(default)]
        int_offense: crate::v2::boarding_combat::BoardingIntOffense,
        #[serde(default)]
        ext_defense: crate::v2::boarding_combat::BoardingExtDefense,
        #[serde(default)]
        int_defense: crate::v2::boarding_combat::BoardingIntDefense,
    },
    RequestBoardingSupport {
        campaign_id: String,
        target_ship_id: ShipId,
        side: crate::v2::boarding_combat::BoardingSide,
        desired_heads: i64,
        expiry_day: u64,
    },
    DispatchBoardingWave {
        campaign_id: String,
        target_ship_id: ShipId,
        source_fleet_id: FleetId,
        #[serde(default)]
        source_ship_id: Option<ShipId>,
        side: crate::v2::boarding_combat::BoardingSide,
        #[serde(default)]
        unit_kind: Option<String>,
        heads: i64,
        #[serde(default)]
        entry_face_idx: Option<u8>,
    },
    TriggerBoardingEmergency {
        campaign_id: String,
        target_ship_id: ShipId,
        action: crate::v2::boarding_combat::BoardingEmergencyAction,
        #[serde(default)]
        deck_z: Option<i8>,
    },
    SetBoardingMissionPlan {
        campaign_id: String,
        target_ship_id: ShipId,
        mission_plan: crate::v2::boarding_combat::BoardingMissionPlan,
    },
    InfiltrateShipIntel {
        target_ship_id: ShipId,
        #[serde(default)]
        deep_core_probe: bool,
    },
    SetOrbitalOperation {
        system_id: SystemId,
        stance: crate::v2::occupation::OrbitalStance,
    },
    ManageShipPrisoners {
        ship_id: String,
        action: String,
        #[serde(default)]
        ransom_price: Option<Milli>,
    },
    ReverseEngineerCapturedShip {
        ship_id: String,
    },
    // --- [p3-damage-limphome] Five-Region Macro-Block Aiming Doctrine ---
    SetFleetTargetRegionDoctrine {
        fleet_id: String,
        target_region: String,
    },
    // --- [peacetime-dual-use-ops] Medium/Capital/Titan Peacetime Dual-Use Operations & Presets ---
    SetShipPeacetimeMode {
        ship_id: String,
        mode: String,
        #[serde(default)]
        target_planet_id: Option<PlanetId>,
    },
    ApplyFleetPeacetimePreset {
        preset_id: String,
    },
    // --- [ground-boarding-multi-branch] Multi-Branch Ground/Boarding Regiments & Planetary Invasion ---
    ConfigureGroundDoctrine {
        training_rigor: String,
        env_kit: String,
        paladin_lineage: String,
    },
    RecruitGroundRegiment {
        planet_id: PlanetId,
        unit_kind: String,
        count_k: u32,
    },
    EmbarkGroundForces {
        planet_id: PlanetId,
        ship_id: ShipId,
        unit_kind: String,
        heads: i64,
    },
    LaunchPlanetaryInvasion {
        planet_id: PlanetId,
        attacker_fleet_id: FleetId,
    },
    // --- [wild-deep-space-factions] Four Original Deep-Space Wild Factions & Rift Corruption Purge ---
    InteractWildFaction {
        faction_id: String,
        action: String,
        #[serde(default)]
        target_polity_id: Option<PolityId>,
    },
    PurgeRiftCorruption {
        planet_id: PlanetId,
    },
    // --- [p3-blindbox-century] Deep-Space Mystery BlindBoxEncounter & Relic R&D ---
    ResolveBlindBoxAnomaly {
        anomaly_id: String,
        tactic: String,
    },
    RedeemBlindBoxSampleForRd {
        sample_id: String,
        target_frontier: String,
    },
    // --- [p4b-regional-yards] Crown Shutdown / Reopen of Governor Regional Shipyard ---
    SetGovernorShipyardShutdown {
        planet_id: PlanetId,
        shutdown: bool,
    },
    // --- [p4c-rebellion-parliament] PeacePetition, Closed-Loop Rebellion & 1A Parliament ---
    RespondPeacePetition {
        petition_id: String,
        accept: bool,
    },
    ProposeParliamentBill {
        bill_kind: String,
        #[serde(default)]
        target_id: Option<String>,
        #[serde(default)]
        param_bp: Option<u16>,
    },
    WhipParliamentVote {
        bill_id: String,
        tactic: String,
        grant_amount: Milli,
    },

    // --- [lord-social-science] Living 4-Layer Ideology, Social Academy, Capital Compact & Composable Council ---
    LaunchSocialSurvey {
        target_kind: String,
        target_id: String,
        #[serde(default)]
        focus_strata: Vec<String>,
        budget_cr: i64,
    },
    RegisterPracticeVersion {
        base_practice_id: String,
        #[serde(default)]
        amendments: Vec<String>,
    },
    StartSocialPilot {
        version_id: String,
        treatment_planet_id: String,
        mode: String,
        #[serde(default)]
        control_planet_id: Option<String>,
        budget_cr: i64,
        months: u8,
    },
    CancelSocialPilot {
        pilot_id: String,
    },
    SetSocialSteering {
        version_id: String,
        posture: String,
        scope_kind: String,
        #[serde(default)]
        scope_planet_id: Option<String>,
        monthly_budget_cap_cr: i64,
    },
    SetCivicLineDirective {
        planet_id: String,
        cultural_media_share_bp: u16,
    },
    OfferCapitalCompact {
        monopoly_sectors: Vec<FirmSector>,
        preferred_pool_cap_bp: u16,
        governor_rebate_bp: u16,
        periphery_labor_attachment: bool,
        customs_ideology_quarantine: bool,
        invites: Vec<super::society::CompactInviteSpec>,
        expiry_months: u16,
    },
    TerminateCapitalCompact {
        compact_id: String,
    },
    AmendCouncilCharter {
        charter: super::society::CouncilCharter,
        #[serde(default)]
        force_override: bool,
    },
    AppointCouncilSeat {
        seat_kind: String,
        seat_id: String,
        holder_kind: String,
        #[serde(default)]
        holder_id: Option<String>,
    },
    SetContingencyRule {
        rule_index: u8,
        commodity_id: String,
        threshold_shortage_bp: u16,
        max_monthly_spend_cr: i64,
        enabled: bool,
    },
    // --- [social-science-institutional-engineering] Phase 1 ---
    SetCulturalVision {
        #[serde(default)]
        target_profile: BTreeMap<String, u16>,
    },
    SetSocialResearchPlan {
        #[serde(default)]
        discipline_budgets: BTreeMap<String, i64>,
        #[serde(default)]
        active_method_id: Option<String>,
    },
    LaunchCompetingStudy {
        topic_id: String,
        #[serde(default)]
        school_ids: Vec<String>,
        budget_cr: i64,
        months: u8,
        #[serde(default)]
        idempotency_key: String,
    },
    CancelSocialStudy {
        study_id: String,
    },
    SaveInstitutionBlueprint {
        domain: String,
        name_zh: String,
        axes: super::society::institutions::TypedInstitutionAxes9,
        #[serde(default)]
        method_dag: super::society::institutions::MethodDag,
        #[serde(default)]
        idempotency_key: String,
    },
    StartInstitutionPilot {
        blueprint_version_id: String,
        planet_id: String,
        months: u8,
        authorized_exposure_cap_cr: i64,
        #[serde(default)]
        idempotency_key: String,
    },
    CancelInstitutionPilot {
        pilot_id: String,
    },
    SubmitInstitutionForEnactment {
        blueprint_version_id: String,
        scope_kind: String,
        #[serde(default)]
        scope_planet_id: Option<String>,
        #[serde(default)]
        rules_rev: u32,
        #[serde(default)]
        idempotency_key: String,
    },
    RetireInstitution {
        institution_id: String,
    },
    ProclaimAscension {
        route_id: String,
    },

    // --- [vanguard-elite-wargear & streamlined 1..=3 strike armadas] ---
    SetForceDoctrine {
        posture: String,
        #[serde(default)]
        preferred_route: Option<String>,
    },
    StartVanguardRecruit {
        planet_id: String,
        #[serde(default)]
        is_apex: bool,
        #[serde(default)]
        is_monarch_self: bool,
        #[serde(default)]
        route_kind: Option<String>,
        #[serde(default)]
        custom_name: Option<String>,
    },
    CancelVanguardRecruit {
        job_id: String,
    },
    StartWargearForgeOrRd {
        part_id: String,
        #[serde(default)]
        is_rd_prototype: bool,
    },
    CancelWargearJob {
        job_id: String,
    },
    StartVanguardEquipRefit {
        warrior_id: String,
        #[serde(default)]
        slot_items: BTreeMap<String, Option<String>>,
    },
    CancelVanguardRefit {
        job_id: String,
    },
    EmbarkVanguardWarrior {
        warrior_id: String,
        #[serde(default)]
        ship_id: Option<String>,
    },
    CustomizeVanguardWarrior {
        warrior_id: String,
        #[serde(default)]
        custom_name: Option<String>,
        #[serde(default)]
        honorific_title: Option<String>,
    },
    StartVanguardRevival {
        warrior_id: String,
        #[serde(default)]
        deluxe_protocol: bool,
    },
    CancelVanguardRevival {
        job_id: String,
    },
    ConsolidateStrikeFleets,

    // --- [timed-operations-zero-instant] Fair Cancellation & Regret Controls ---
    CancelSystemClaim {
        system_id: SystemId,
    },
    CancelColonization {
        planet_id: PlanetId,
    },
    CancelDemobilization {
        planet_id: PlanetId,
        cohort_id: String,
    },
    CancelScienceProbe {
        probe_id: String,
    },
    CancelNavalOverhaul {
        job_id: String,
    },
    CancelShipRefit {
        job_id: String,
    },
    CancelImperialDispatch {
        dispatch_id: String,
    },
    CancelLogisticsConvoy {
        convoy_id: String,
    },
    CancelProcurementContract {
        contract_id: ContractId,
    },
    CancelInstitutionRollout {
        runtime_id: String,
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

    // --- [option2-zero-recompile-ux] Dynamic Data+Lua Driven Player/AI Commands ---
    CustomAction {
        action_id: String,
        #[serde(default)]
        params: BTreeMap<String, serde_json::Value>,
    },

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
            | SeatCommand::SetSectorTax { .. }
            | SeatCommand::SetCityConsumptionTax { .. }
            | SeatCommand::SubsidizeFirm { .. }
            | SeatCommand::SubsidizePlayerCorp { .. }
            | SeatCommand::BuildImperialProject { .. }
            | SeatCommand::StartEmpireWonder { .. }
            | SeatCommand::SetLocalIndustryPolicy { .. }
            | SeatCommand::SetPlanetRouting { .. }
            | SeatCommand::SetRdSubsidy { .. }
            | SeatCommand::SetCorpTaxRate { .. }
            | SeatCommand::EnfeoffNoble { .. }
            | SeatCommand::AppointGovernor { .. }
            | SeatCommand::SetGovernorRetention { .. }
            | SeatCommand::DismissGovernor { .. }
            | SeatCommand::AuditPlanet { .. }
            | SeatCommand::PurgeGovernor { .. }
            | SeatCommand::AppeaseHouse { .. }
            | SeatCommand::RevokeHouse { .. }
            | SeatCommand::SurveySystem { .. }
            | SeatCommand::SettleSystem { .. }
            | SeatCommand::ClaimSystem { .. }
            | SeatCommand::ColonizePlanet { .. }
            | SeatCommand::UpdateLordTutorial { .. }
            | SeatCommand::CancelPlanetConstruction { .. }
            | SeatCommand::CancelEmpireWonder { .. }
            | SeatCommand::CancelSurveyExpedition { .. }
            | SeatCommand::CancelRfq { .. }
            | SeatCommand::CancelGroundTraining { .. }
            | SeatCommand::CancelSocialSurvey { .. }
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
            | SeatCommand::SetWarGoal { .. }
            | SeatCommand::SetEconomicPolicy { .. }
            | SeatCommand::SetPayrollPlan { .. }
            | SeatCommand::IssueWarBond { .. }
            // --- [prototype-pitch-ai] ---
            | SeatCommand::ReviewBlueprintPitch { .. }
            // --- [phase2-voyager-nomads] ---
            | SeatCommand::ReviewVoyageCharter { .. }
            // --- [p3-boarding-cutaway] ---
            | SeatCommand::LaunchMarineBoardingAssault { .. }
            | SeatCommand::SetShipBoardingDoctrine { .. }
            | SeatCommand::RequestBoardingSupport { .. }
            | SeatCommand::DispatchBoardingWave { .. }
            | SeatCommand::TriggerBoardingEmergency { .. }
            | SeatCommand::SetBoardingMissionPlan { .. }
            | SeatCommand::InfiltrateShipIntel { .. }
            | SeatCommand::SetOrbitalOperation { .. }
            // --- [p4b-regional-yards] ---
            | SeatCommand::SetGovernorShipyardShutdown { .. }
            // --- [vanguard-elite-wargear] ---
            | SeatCommand::SetForceDoctrine { .. }
            | SeatCommand::StartVanguardRecruit { .. }
            | SeatCommand::CancelVanguardRecruit { .. }
            | SeatCommand::StartVanguardEquipRefit { .. }
            | SeatCommand::CancelVanguardRefit { .. }
            | SeatCommand::EmbarkVanguardWarrior { .. }
            | SeatCommand::CustomizeVanguardWarrior { .. }
            | SeatCommand::StartVanguardRevival { .. }
            | SeatCommand::CancelVanguardRevival { .. }
            | SeatCommand::ConsolidateStrikeFleets
            // --- [p4c-rebellion-parliament] ---
            | SeatCommand::RespondPeacePetition { .. }
            | SeatCommand::ProposeParliamentBill { .. }
            | SeatCommand::WhipParliamentVote { .. }
            // --- [peacetime-dual-use-ops] ---
            | SeatCommand::SetShipPeacetimeMode { .. }
            | SeatCommand::ApplyFleetPeacetimePreset { .. }
            // --- [ground-boarding-multi-branch] ---
            | SeatCommand::ConfigureGroundDoctrine { .. }
            | SeatCommand::RecruitGroundRegiment { .. }
            | SeatCommand::EmbarkGroundForces { .. }
            | SeatCommand::LaunchPlanetaryInvasion { .. }
            // --- [wild-deep-space-factions] ---
            | SeatCommand::PurgeRiftCorruption { .. }
            // --- [lord-social-science] ---
            | SeatCommand::LaunchSocialSurvey { .. }
            | SeatCommand::RegisterPracticeVersion { .. }
            | SeatCommand::StartSocialPilot { .. }
            | SeatCommand::CancelSocialPilot { .. }
            | SeatCommand::SetSocialSteering { .. }
            | SeatCommand::SetCivicLineDirective { .. }
            | SeatCommand::OfferCapitalCompact { .. }
            | SeatCommand::TerminateCapitalCompact { .. }
            | SeatCommand::AmendCouncilCharter { .. }
            | SeatCommand::AppointCouncilSeat { .. }
            | SeatCommand::SetContingencyRule { .. }
            | SeatCommand::SetCulturalVision { .. }
            | SeatCommand::SetSocialResearchPlan { .. }
            | SeatCommand::LaunchCompetingStudy { .. }
            | SeatCommand::CancelSocialStudy { .. }
            | SeatCommand::SaveInstitutionBlueprint { .. }
            | SeatCommand::StartInstitutionPilot { .. }
            | SeatCommand::CancelInstitutionPilot { .. }
            | SeatCommand::SubmitInstitutionForEnactment { .. }
            | SeatCommand::RetireInstitution { .. }
            | SeatCommand::CancelInstitutionRollout { .. }
            | SeatCommand::CancelSystemClaim { .. }
            | SeatCommand::CancelColonization { .. }
            | SeatCommand::CancelDemobilization { .. }
            | SeatCommand::CancelProcurementContract { .. }
            | SeatCommand::ProclaimAscension { .. } => matches!(seat, Seat::Lord { .. }),

            SeatCommand::BuildDemonstrator { .. }
            | SeatCommand::ShowcaseBlueprint { .. }
            | SeatCommand::SaveBlueprint { .. }
            | SeatCommand::SubmitRfqQuote { .. }
            | SeatCommand::StartShipBuild { .. }
            | SeatCommand::CancelCorpInfraBuild { .. }
            | SeatCommand::WithdrawRfqQuote { .. }
            | SeatCommand::CancelComponentBenchTest { .. }
            | SeatCommand::CancelShipBuild { .. }
            // --- [phase0-clock-ledger] ---
            | SeatCommand::MoveBuildJobToLayupMooring { .. }
            | SeatCommand::ForecloseLayupHull { .. }
            | SeatCommand::CloneBlueprintBlock { .. }
            | SeatCommand::ExpandAssemblyYard { .. }
            | SeatCommand::QueueFactory { .. }
            | SeatCommand::MarketTrade { .. }
            | SeatCommand::BidConcession { .. }
            | SeatCommand::UpgradeConcessionInfra { .. }
            | SeatCommand::ReplyKickback { .. }
            | SeatCommand::RespondHouseDeal { .. }
            | SeatCommand::RespondSurveyShipOrder { .. }
            | SeatCommand::AssignRdTeams { .. }
            | SeatCommand::ExpandShipyardBay
            | SeatCommand::InvestInDomesticFirm { .. }
            | SeatCommand::DivestDomesticFirmEquity { .. }
            | SeatCommand::SellCorpShip { .. }
            | SeatCommand::ToggleFirmSupplyContract { .. }
            | SeatCommand::ConfigureScienceBudgets { .. }
            | SeatCommand::DesignComponentPrototype { .. }
            | SeatCommand::RunComponentBenchTest { .. }
            | SeatCommand::ScheduleScienceProbe { .. }
            | SeatCommand::CancelScienceProbe { .. }
            | SeatCommand::IterateComponentPrototype { .. }
            | SeatCommand::RegisterPatent { .. }
            | SeatCommand::SetPatentPolicy { .. }
            | SeatCommand::UpgradeWorkshop { .. }
            | SeatCommand::ConfigureProductionLine { .. }
            | SeatCommand::UnlockToolingImprovement { .. }
            | SeatCommand::SetShiftPolicy { .. }
            | SeatCommand::SetCorpDoctrine { .. }
            | SeatCommand::BuildBranchFacility { .. }
            | SeatCommand::DispatchWarehouseHaul { .. }
            | SeatCommand::CancelLogisticsConvoy { .. }
            | SeatCommand::SetAutoHaulConcessions { .. }
            | SeatCommand::AssignMiningVessel { .. }
            | SeatCommand::ServiceNavalOverhaul { .. }
            | SeatCommand::LobbyNobleHouse { .. }
            | SeatCommand::SetSmugglingPosture { .. }
            | SeatCommand::IssueCorpBond { .. }
            | SeatCommand::RepayCorpBond { .. }
            | SeatCommand::UpdateCorpTutorial { .. }
            // --- [lego-ship-architect] ---
            | SeatCommand::DesignMacroBlockBlueprint { .. }
            | SeatCommand::DesignMultiDeckBlueprint { .. }
            // --- [prototype-pitch-ai] ---
            | SeatCommand::PitchBlueprintToPolity { .. }
            | SeatCommand::ReplyPitchCounterOffer { .. }
            | SeatCommand::ConfigureTestbedShip { .. }
            // --- [phase2-patent-ecosystem] ---
            | SeatCommand::SetActiveRdFrontiers { .. }
            | SeatCommand::PublishPatentListing { .. }
            | SeatCommand::LicenseVendorPatent { .. }
            | SeatCommand::AcquireVendorEquity { .. }
            | SeatCommand::ToggleVendorExportEmbargo { .. } => matches!(seat, Seat::Corp { .. }),

            SeatCommand::AcceptOffer { .. }
            | SeatCommand::BankAction { .. }
            | SeatCommand::ProposeCharter { .. }
            | SeatCommand::RespondCharterProposal { .. }
            // --- [lego-ship-architect] Locked skeleton + swappable interior refit (both Corp & Lord!) ---
            | SeatCommand::RefitShipInteriorFitOut { .. }
            // --- [phase2-voyager-nomads] Corp new-build OR Corp/Lord existing big-belly ship sale & refit ---
            | SeatCommand::AcceptVoyagerOrNomadCommission { .. }
            // --- [prototype-pitch-ai] ---
            | SeatCommand::SettleSeaTrialCalibration { .. }
            | SeatCommand::RevisePitchDesign { .. }
            // --- [phase2-space-city] ---
            | SeatCommand::ConfigureShipSpaceCity { .. }
            // --- [p4a-workshop-voyager] ---
            | SeatCommand::ConfigureShipboardWorkshop { .. }
            // --- [p3-boarding-cutaway] ---
            | SeatCommand::ManageShipPrisoners { .. }
            | SeatCommand::ReverseEngineerCapturedShip { .. }
            // --- [p3-damage-limphome] ---
            | SeatCommand::SetFleetTargetRegionDoctrine { .. }
            // --- [p3-blindbox-century] ---
            | SeatCommand::ResolveBlindBoxAnomaly { .. }
            | SeatCommand::RedeemBlindBoxSampleForRd { .. }
            // --- [wild-deep-space-factions] ---
            | SeatCommand::InteractWildFaction { .. }
            // --- [vanguard-elite-wargear] Both Lord Armory and Host MegaCorp Lab can R&D/Forge Wargear! ---
            | SeatCommand::StartWargearForgeOrRd { .. }
            | SeatCommand::CancelWargearJob { .. }
            | SeatCommand::CancelNavalOverhaul { .. }
            | SeatCommand::CancelShipRefit { .. }
            | SeatCommand::CancelImperialDispatch { .. }
            // --- [option2-zero-recompile-ux] Fine-grained seat check enforced inside custom_actions.lua ---
            | SeatCommand::CustomAction { .. } => {
                matches!(seat, Seat::Lord { .. } | Seat::Corp { .. })
            }

            SeatCommand::SystemSwitchController { .. } => matches!(seat, Seat::System),
        }
    }

    /// Exhaustive canonical snake_case command name matching serde's `#[serde(tag = "type")]`.
    /// No wildcard arm: adding a new `SeatCommand` variant forces updating both this match
    /// and `schema_catalog()` (verified by unit test `seat_command_schema_catalog_is_exhaustive`).
    pub fn kind_name(&self) -> &'static str {
        match self {
            SeatCommand::SetPollTaxTier { .. } => "set_poll_tax_tier",
            SeatCommand::ToggleConsumptionTax { .. } => "toggle_consumption_tax",
            SeatCommand::SetResourceTariff { .. } => "set_resource_tariff",
            SeatCommand::SetCommodityTariffFine { .. } => "set_commodity_tariff_fine",
            SeatCommand::SetPlanetTax { .. } => "set_planet_tax",
            SeatCommand::BuildPlanetDistrict { .. } => "build_planet_district",
            SeatCommand::BuildPlanetBuilding { .. } => "build_planet_building",
            SeatCommand::DemolishPlanetStructure { .. } => "demolish_planet_structure",
            SeatCommand::SetPlanetDevFocus { .. } => "set_planet_dev_focus",
            SeatCommand::InvestPlanet { .. } => "invest_planet",
            SeatCommand::SetSectorTax { .. } => "set_sector_tax",
            SeatCommand::SetCityConsumptionTax { .. } => "set_city_consumption_tax",
            SeatCommand::SubsidizeFirm { .. } => "subsidize_firm",
            SeatCommand::SubsidizePlayerCorp { .. } => "subsidize_player_corp",
            SeatCommand::BuildImperialProject { .. } => "build_imperial_project",
            SeatCommand::StartEmpireWonder { .. } => "start_empire_wonder",
            SeatCommand::SetLocalIndustryPolicy { .. } => "set_local_industry_policy",
            SeatCommand::SetPlanetRouting { .. } => "set_planet_routing",
            SeatCommand::SetRdSubsidy { .. } => "set_rd_subsidy",
            SeatCommand::SetCorpTaxRate { .. } => "set_corp_tax_rate",
            SeatCommand::EnfeoffNoble { .. } => "enfeoff_noble",
            SeatCommand::AppointGovernor { .. } => "appoint_governor",
            SeatCommand::SetGovernorRetention { .. } => "set_governor_retention",
            SeatCommand::DismissGovernor { .. } => "dismiss_governor",
            SeatCommand::AuditPlanet { .. } => "audit_planet",
            SeatCommand::PurgeGovernor { .. } => "purge_governor",
            SeatCommand::AppeaseHouse { .. } => "appease_house",
            SeatCommand::RevokeHouse { .. } => "revoke_house",
            SeatCommand::SurveySystem { .. } => "survey_system",
            SeatCommand::SettleSystem { .. } => "settle_system",
            SeatCommand::ClaimSystem { .. } => "claim_system",
            SeatCommand::ColonizePlanet { .. } => "colonize_planet",
            SeatCommand::UpdateLordTutorial { .. } => "update_lord_tutorial",
            SeatCommand::CancelPlanetConstruction { .. } => "cancel_planet_construction",
            SeatCommand::CancelEmpireWonder { .. } => "cancel_empire_wonder",
            SeatCommand::CancelSurveyExpedition { .. } => "cancel_survey_expedition",
            SeatCommand::CancelRfq { .. } => "cancel_rfq",
            SeatCommand::CancelGroundTraining { .. } => "cancel_ground_training",
            SeatCommand::CancelSocialSurvey { .. } => "cancel_social_survey",
            SeatCommand::PublishRfq { .. } => "publish_rfq",
            SeatCommand::AwardRfq { .. } => "award_rfq",
            SeatCommand::IssueRequisition { .. } => "issue_requisition",
            SeatCommand::ResolveReceivership { .. } => "resolve_receivership",
            SeatCommand::ListConcessionAuction { .. } => "list_concession_auction",
            SeatCommand::DraftAndTrainCrew { .. } => "draft_and_train_crew",
            SeatCommand::DemobilizeCrew { .. } => "demobilize_crew",
            SeatCommand::AssignShipCrew { .. } => "assign_ship_crew",
            SeatCommand::MoveFleet { .. } => "move_fleet",
            SeatCommand::SetFleetDoctrine { .. } => "set_fleet_doctrine",
            SeatCommand::SetDiplomacy { .. } => "set_diplomacy",
            SeatCommand::SetWarGoal { .. } => "set_war_goal",
            SeatCommand::SetEconomicPolicy { .. } => "set_economic_policy",
            SeatCommand::SetPayrollPlan { .. } => "set_payroll_plan",
            SeatCommand::IssueWarBond { .. } => "issue_war_bond",
            SeatCommand::BuildDemonstrator { .. } => "build_demonstrator",
            SeatCommand::ShowcaseBlueprint { .. } => "showcase_blueprint",
            SeatCommand::SaveBlueprint { .. } => "save_blueprint",
            SeatCommand::SubmitRfqQuote { .. } => "submit_rfq_quote",
            SeatCommand::StartShipBuild { .. } => "start_ship_build",
            SeatCommand::CancelCorpInfraBuild { .. } => "cancel_corp_infra_build",
            SeatCommand::WithdrawRfqQuote { .. } => "withdraw_rfq_quote",
            SeatCommand::CancelComponentBenchTest { .. } => "cancel_component_bench_test",
            SeatCommand::CancelShipBuild { .. } => "cancel_ship_build",
            // --- [phase0-clock-ledger] ---
            SeatCommand::MoveBuildJobToLayupMooring { .. } => "move_build_job_to_layup_mooring",
            SeatCommand::ForecloseLayupHull { .. } => "foreclose_layup_hull",
            SeatCommand::CloneBlueprintBlock { .. } => "clone_blueprint_block",
            SeatCommand::ExpandAssemblyYard { .. } => "expand_assembly_yard",
            SeatCommand::QueueFactory { .. } => "queue_factory",
            SeatCommand::MarketTrade { .. } => "market_trade",
            SeatCommand::BidConcession { .. } => "bid_concession",
            SeatCommand::UpgradeConcessionInfra { .. } => "upgrade_concession_infra",
            SeatCommand::ReplyKickback { .. } => "reply_kickback",
            SeatCommand::RespondHouseDeal { .. } => "respond_house_deal",
            SeatCommand::RespondSurveyShipOrder { .. } => "respond_survey_ship_order",
            SeatCommand::AssignRdTeams { .. } => "assign_rd_teams",
            SeatCommand::ExpandShipyardBay => "expand_shipyard_bay",
            SeatCommand::InvestInDomesticFirm { .. } => "invest_in_domestic_firm",
            SeatCommand::DivestDomesticFirmEquity { .. } => "divest_domestic_firm_equity",
            SeatCommand::SellCorpShip { .. } => "sell_corp_ship",
            SeatCommand::ToggleFirmSupplyContract { .. } => "toggle_firm_supply_contract",
            SeatCommand::ConfigureScienceBudgets { .. } => "configure_science_budgets",
            SeatCommand::DesignComponentPrototype { .. } => "design_component_prototype",
            SeatCommand::RunComponentBenchTest { .. } => "run_component_bench_test",
            SeatCommand::ScheduleScienceProbe { .. } => "schedule_science_probe",
            SeatCommand::IterateComponentPrototype { .. } => "iterate_component_prototype",
            SeatCommand::RegisterPatent { .. } => "register_patent",
            SeatCommand::SetPatentPolicy { .. } => "set_patent_policy",
            SeatCommand::UpgradeWorkshop { .. } => "upgrade_workshop",
            SeatCommand::ConfigureProductionLine { .. } => "configure_production_line",
            SeatCommand::UnlockToolingImprovement { .. } => "unlock_tooling_improvement",
            SeatCommand::SetShiftPolicy { .. } => "set_shift_policy",
            SeatCommand::SetCorpDoctrine { .. } => "set_corp_doctrine",
            SeatCommand::BuildBranchFacility { .. } => "build_branch_facility",
            SeatCommand::DispatchWarehouseHaul { .. } => "dispatch_warehouse_haul",
            SeatCommand::SetAutoHaulConcessions { .. } => "set_auto_haul_concessions",
            SeatCommand::AssignMiningVessel { .. } => "assign_mining_vessel",
            SeatCommand::ServiceNavalOverhaul { .. } => "service_naval_overhaul",
            SeatCommand::LobbyNobleHouse { .. } => "lobby_noble_house",
            SeatCommand::SetSmugglingPosture { .. } => "set_smuggling_posture",
            SeatCommand::AcceptOffer { .. } => "accept_offer",
            SeatCommand::BankAction { .. } => "bank_action",
            SeatCommand::IssueCorpBond { .. } => "issue_corp_bond",
            SeatCommand::RepayCorpBond { .. } => "repay_corp_bond",
            SeatCommand::UpdateCorpTutorial { .. } => "update_corp_tutorial",
            // --- [lego-ship-architect] ---
            SeatCommand::DesignMacroBlockBlueprint { .. } => "design_macro_block_blueprint",
            SeatCommand::DesignMultiDeckBlueprint { .. } => "design_multi_deck_blueprint",
            SeatCommand::RefitShipInteriorFitOut { .. } => "refit_ship_interior_fit_out",
            // --- [prototype-pitch-ai] ---
            SeatCommand::PitchBlueprintToPolity { .. } => "pitch_blueprint_to_polity",
            SeatCommand::ReviewBlueprintPitch { .. } => "review_blueprint_pitch",
            SeatCommand::ReplyPitchCounterOffer { .. } => "reply_pitch_counter_offer",
            SeatCommand::SettleSeaTrialCalibration { .. } => "settle_sea_trial_calibration",
            SeatCommand::ConfigureTestbedShip { .. } => "configure_testbed_ship",
            SeatCommand::RevisePitchDesign { .. } => "revise_pitch_design",
            // --- [phase2-space-city] ---
            SeatCommand::ConfigureShipSpaceCity { .. } => "configure_ship_space_city",
            // --- [p4a-workshop-voyager] ---
            SeatCommand::ConfigureShipboardWorkshop { .. } => "configure_shipboard_workshop",
            // --- [phase2-patent-ecosystem] ---
            SeatCommand::SetActiveRdFrontiers { .. } => "set_active_rd_frontiers",
            SeatCommand::PublishPatentListing { .. } => "publish_patent_listing",
            SeatCommand::LicenseVendorPatent { .. } => "license_vendor_patent",
            SeatCommand::AcquireVendorEquity { .. } => "acquire_vendor_equity",
            SeatCommand::ToggleVendorExportEmbargo { .. } => "toggle_vendor_export_embargo",
            // --- [phase2-voyager-nomads] ---
            SeatCommand::ReviewVoyageCharter { .. } => "review_voyage_charter",
            SeatCommand::AcceptVoyagerOrNomadCommission { .. } => {
                "accept_voyager_or_nomad_commission"
            }
            // --- [p3-boarding-cutaway] ---
            SeatCommand::LaunchMarineBoardingAssault { .. } => "launch_marine_boarding_assault",
            SeatCommand::SetShipBoardingDoctrine { .. } => "set_ship_boarding_doctrine",
            SeatCommand::RequestBoardingSupport { .. } => "request_boarding_support",
            SeatCommand::DispatchBoardingWave { .. } => "dispatch_boarding_wave",
            SeatCommand::TriggerBoardingEmergency { .. } => "trigger_boarding_emergency",
            SeatCommand::SetBoardingMissionPlan { .. } => "set_boarding_mission_plan",
            SeatCommand::InfiltrateShipIntel { .. } => "infiltrate_ship_intel",
            SeatCommand::SetOrbitalOperation { .. } => "set_orbital_operation",
            SeatCommand::ManageShipPrisoners { .. } => "manage_ship_prisoners",
            SeatCommand::ReverseEngineerCapturedShip { .. } => "reverse_engineer_captured_ship",
            // --- [p3-damage-limphome] ---
            SeatCommand::SetFleetTargetRegionDoctrine { .. } => {
                "set_fleet_target_region_doctrine"
            }
            // --- [peacetime-dual-use-ops] ---
            SeatCommand::SetShipPeacetimeMode { .. } => "set_ship_peacetime_mode",
            SeatCommand::ApplyFleetPeacetimePreset { .. } => "apply_fleet_peacetime_preset",
            // --- [ground-boarding-multi-branch] ---
            SeatCommand::ConfigureGroundDoctrine { .. } => "configure_ground_doctrine",
            SeatCommand::RecruitGroundRegiment { .. } => "recruit_ground_regiment",
            SeatCommand::EmbarkGroundForces { .. } => "embark_ground_forces",
            SeatCommand::LaunchPlanetaryInvasion { .. } => "launch_planetary_invasion",
            // --- [wild-deep-space-factions] ---
            SeatCommand::InteractWildFaction { .. } => "interact_wild_faction",
            SeatCommand::PurgeRiftCorruption { .. } => "purge_rift_corruption",
            // --- [p3-blindbox-century] ---
            SeatCommand::ResolveBlindBoxAnomaly { .. } => "resolve_blind_box_anomaly",
            SeatCommand::RedeemBlindBoxSampleForRd { .. } => "redeem_blind_box_sample_for_rd",
            // --- [p4b-regional-yards] ---
            SeatCommand::SetGovernorShipyardShutdown { .. } => "set_governor_shipyard_shutdown",
            // --- [p4c-rebellion-parliament] ---
            SeatCommand::RespondPeacePetition { .. } => "respond_peace_petition",
            SeatCommand::ProposeParliamentBill { .. } => "propose_parliament_bill",
            SeatCommand::WhipParliamentVote { .. } => "whip_parliament_vote",
            // --- [lord-social-science] ---
            SeatCommand::LaunchSocialSurvey { .. } => "launch_social_survey",
            SeatCommand::RegisterPracticeVersion { .. } => "register_practice_version",
            SeatCommand::StartSocialPilot { .. } => "start_social_pilot",
            SeatCommand::CancelSocialPilot { .. } => "cancel_social_pilot",
            SeatCommand::SetSocialSteering { .. } => "set_social_steering",
            SeatCommand::SetCivicLineDirective { .. } => "set_civic_line_directive",
            SeatCommand::OfferCapitalCompact { .. } => "offer_capital_compact",
            SeatCommand::TerminateCapitalCompact { .. } => "terminate_capital_compact",
            SeatCommand::AmendCouncilCharter { .. } => "amend_council_charter",
            SeatCommand::AppointCouncilSeat { .. } => "appoint_council_seat",
            SeatCommand::SetContingencyRule { .. } => "set_contingency_rule",
            SeatCommand::SetCulturalVision { .. } => "set_cultural_vision",
            SeatCommand::SetSocialResearchPlan { .. } => "set_social_research_plan",
            SeatCommand::LaunchCompetingStudy { .. } => "launch_competing_study",
            SeatCommand::CancelSocialStudy { .. } => "cancel_social_study",
            SeatCommand::SaveInstitutionBlueprint { .. } => "save_institution_blueprint",
            SeatCommand::StartInstitutionPilot { .. } => "start_institution_pilot",
            SeatCommand::CancelInstitutionPilot { .. } => "cancel_institution_pilot",
            SeatCommand::SubmitInstitutionForEnactment { .. } => "submit_institution_for_enactment",
            SeatCommand::RetireInstitution { .. } => "retire_institution",
            SeatCommand::ProclaimAscension { .. } => "proclaim_ascension",
            SeatCommand::SetForceDoctrine { .. } => "set_force_doctrine",
            SeatCommand::StartVanguardRecruit { .. } => "start_vanguard_recruit",
            SeatCommand::CancelVanguardRecruit { .. } => "cancel_vanguard_recruit",
            SeatCommand::StartWargearForgeOrRd { .. } => "start_wargear_forge_or_rd",
            SeatCommand::CancelWargearJob { .. } => "cancel_wargear_job",
            SeatCommand::StartVanguardEquipRefit { .. } => "start_vanguard_equip_refit",
            SeatCommand::CancelVanguardRefit { .. } => "cancel_vanguard_refit",
            SeatCommand::EmbarkVanguardWarrior { .. } => "embark_vanguard_warrior",
            SeatCommand::CustomizeVanguardWarrior { .. } => "customize_vanguard_warrior",
            SeatCommand::StartVanguardRevival { .. } => "start_vanguard_revival",
            SeatCommand::CancelVanguardRevival { .. } => "cancel_vanguard_revival",
            SeatCommand::ConsolidateStrikeFleets => "consolidate_strike_fleets",
            SeatCommand::CancelSystemClaim { .. } => "cancel_system_claim",
            SeatCommand::CancelColonization { .. } => "cancel_colonization",
            SeatCommand::CancelDemobilization { .. } => "cancel_demobilization",
            SeatCommand::CancelScienceProbe { .. } => "cancel_science_probe",
            SeatCommand::CancelNavalOverhaul { .. } => "cancel_naval_overhaul",
            SeatCommand::CancelShipRefit { .. } => "cancel_ship_refit",
            SeatCommand::CancelImperialDispatch { .. } => "cancel_imperial_dispatch",
            SeatCommand::CancelLogisticsConvoy { .. } => "cancel_logistics_convoy",
            SeatCommand::CancelProcurementContract { .. } => "cancel_procurement_contract",
            SeatCommand::CancelInstitutionRollout { .. } => "cancel_institution_rollout",
            SeatCommand::ProposeCharter { .. } => "propose_charter",
            SeatCommand::RespondCharterProposal { .. } => "respond_charter_proposal",
            SeatCommand::CustomAction { .. } => "custom_action",
            SeatCommand::SystemSwitchController { .. } => "system_switch_controller",
        }
    }

    /// Single-source-of-truth command schema shared by Web UI, `GET /api/v2/schema`, and `sc-cli`.
    pub fn schema_catalog() -> Vec<CommandSchemaSpec> {
        let f = |name: &str, ty: &str, required: bool, desc: &str| CommandFieldSpec {
            name: name.to_string(),
            ty: ty.to_string(),
            required,
            desc: desc.to_string(),
        };
        let c = |command: &str,
                 seat: &str,
                 category: &str,
                 summary: &str,
                 fields: Vec<CommandFieldSpec>,
                 example_json: &str| CommandSchemaSpec {
            command: command.to_string(),
            seat: seat.to_string(),
            category: category.to_string(),
            summary: summary.to_string(),
            fields,
            example_json: example_json.to_string(),
        };

        vec![
            // --- Lord: Exploration & Expansion ---
            c("survey_system", "lord", "map", "向星海勘探公司下单探索邻近迷雾星系（加价可提速）",
              vec![
                  f("system_id", "string", true, "目标星系 ID (见 state --section map)"),
                  f("budget_tier", "enum(standard|expedited|royal_rush)", false, "勘探加急档位 (默认 standard)"),
                  f("extra_funding", "number", false, "额外追加探索经费 (提升速度)"),
              ],
              r#"{"type":"survey_system","system_id":"sys_1","budget_tier":"expedited","extra_funding":40}"#),
            // --- [gov-charter-dev] ---
            c("settle_system", "lord", "map", "探索完毕后决定星系开拓体制：直辖 / 委派总督 / 分封贵族（贵族向领主国库实缴与贡税率反向挂钩的主权让渡册封金并另付开垦+首批运费、自带私军，直辖与总督由国库出资且可改制）",
              vec![
                  f("system_id", "string", true, "已探明星系 ID"),
                  f("mode", "enum(direct_rule|appointed_gov|feudal_fief)", true, "开拓治理体制"),
                  f("planet_id", "string", false, "目标宜居星 ID (留空默认首颗可殖民宜居星)"),
                  f("candidate_id", "string", false, "总督候选人 ID (appointed_gov 必填)"),
                  f("local_retention_bp", "u16(0..6500)", false, "总督地方税款留存比例基点 (0=全收首都，6500=最大自治)"),
                  f("house_id", "string", false, "指定已有未受封家族 ID (feudal_fief 可选)"),
                  f("house_name", "string", false, "新册封家族名 (feudal_fief 可选)"),
                  f("due_bp", "u16(1500..6000)", false, "贵族贡税率基点 (默认 3000)"),
              ],
              r#"{"type":"settle_system","system_id":"sys_1","mode":"appointed_gov","candidate_id":"char_1","local_retention_bp":4000}"#),
            c("claim_system", "lord", "map", "宣称已探明无主星系主权",
              vec![f("system_id", "string", true, "已探明无主星系 ID")],
              r#"{"type":"claim_system","system_id":"sys_1"}"#),
            c("colonize_planet", "lord", "map", "向已宣称星系的宜居星派遣殖民团建城",
              vec![f("planet_id", "string", true, "宜居行星 ID")],
              r#"{"type":"colonize_planet","planet_id":"pl_1"}"#),

            // --- Lord: Planetary Farming & Local Taxation ---
            c("build_planet_district", "lord", "planets", "在直辖星球扩建基础区划 (city|mining|energy|agri)",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("district", "enum(city|mining|energy|agri)", true, "区划类型"),
              ],
              r#"{"type":"build_planet_district","planet_id":"pl_0","district":"mining"}"#),
            c("build_planet_building", "lord", "planets", "在直辖星球兴建专精工业/行政建筑",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("building", "enum(alloy_foundry|consumer_plant|luxury_atelier|hi_tech_fab|gas_harvester|admin_spire|research_academy|planetary_fortress)", true, "建筑类型"),
              ],
              r#"{"type":"build_planet_building","planet_id":"pl_0","building":"gas_harvester"}"#),
            c("demolish_planet_structure", "lord", "planets", "拆除直辖星球已有区划或建筑",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("target", "object({kind:'district',district:...}|{kind:'building',building:...})", true, "拆除目标"),
              ],
              r#"{"type":"demolish_planet_structure","planet_id":"pl_0","target":{"kind":"building","building":"alloy_foundry"}}"#),
            c("set_planet_tax", "lord", "planets", "为单颗星球配置独立税制或恢复沿用帝国默认",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("use_empire_default", "bool", true, "true=沿用帝国默认, false=本星独立税制"),
                  f("poll_tax_tier", "enum(very_low|low|medium|high|very_high)", true, "人头税档位"),
                  f("industry_tax_bp", "u16(500..3500)", true, "工业增值税基点 (1500=15%)"),
                  f("consumption_tax_goods", "array<string>", false, "本星消费税商品列表 (consumer_goods|food|luxury_goods)"),
              ],
              r#"{"type":"set_planet_tax","planet_id":"pl_0","use_empire_default":false,"poll_tax_tier":"low","industry_tax_bp":2000,"consumption_tax_goods":["luxury_goods"]}"#),
            c("set_planet_dev_focus", "lord", "planets", "向星球/封臣下达发展导向诏令",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("focus", "enum(balanced|extraction|industry|civic|fortress)", true, "发展导向"),
              ],
              r#"{"type":"set_planet_dev_focus","planet_id":"pl_1","focus":"industry"}"#),
            c("invest_planet", "lord", "planets", "从国库向直辖星球或总督辖区公账注资加速发展（封地不可干预）",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("amount", "number", true, "注资金额 (信用币)"),
              ],
              r#"{"type":"invest_planet","planet_id":"pl_1","amount":300}"#),
            c("set_sector_tax", "lord", "fiscal", "单独调整 8 类国内行业公司税率（帝国默认或单星覆盖，直接影响企业利润与扩产）",
              vec![
                  f("sector", "enum(mining|energy_grid|agri_food|rare_gas|heavy_alloy|hi_tech|light_consumer|luxury_atelier)", true, "行业分类"),
                  f("tax_bp", "u16(0..4500)", true, "行业企业税率基点 (1500=15%)"),
                  f("planet_id", "string", false, "留空=全帝国默认税率；填星球ID=单星独立覆盖"),
              ],
              r#"{"type":"set_sector_tax","sector":"heavy_alloy","tax_bp":1000,"planet_id":null}"#),
            c("set_city_consumption_tax", "lord", "fiscal", "调整城市消费税率（针对居民生活与奢侈消费征收信用币税收）",
              vec![
                  f("tax_bp", "u16(0..2500)", true, "城市消费税率基点 (1000=10%)"),
                  f("planet_id", "string", false, "留空=帝国默认；填星球ID=单星独立消费税"),
              ],
              r#"{"type":"set_city_consumption_tax","tax_bp":1200,"planet_id":null}"#),
            c("subsidize_firm", "lord", "planets", "用国库信用币定向资助某颗星球的特定行业公司，提升现金流与竞争力",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("sector", "enum(mining|energy_grid|agri_food|rare_gas|heavy_alloy|hi_tech|light_consumer|luxury_atelier)", true, "目标行业公司"),
                  f("amount", "number", true, "资助金额 (信用币)"),
              ],
              r#"{"type":"subsidize_firm","planet_id":"pl_1","sector":"heavy_alloy","amount":300}"#),
            c("subsidize_player_corp", "lord", "contracts", "用国库信用币直接资助国家垄断公司（玩家 B）提升造船与研发竞争力",
              vec![
                  f("amount", "number", true, "资助金额 (信用币)"),
              ],
              r#"{"type":"subsidize_player_corp","amount":500}"#),
            c("build_imperial_project", "lord", "planets", "领主纯信用币修筑行星公共基础设施（由国内承建商采购建材施工）",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("project", "enum(orbital_trade_hub|planetary_logistics_grid|admin_spire|imperial_academy|planetary_fortress)", true, "基础设施类型"),
              ],
              r#"{"type":"build_imperial_project","planet_id":"pl_1","project":"orbital_trade_hub"}"#),
            c("start_empire_wonder", "lord", "planets", "领主纯信用币兴建皇室宫殿与星际奇观（全境宏观增益）",
              vec![
                  f("wonder", "enum(imperial_palace|grand_exchange|astral_beacon|victory_monument)", true, "宫殿/奇观类型"),
              ],
              r#"{"type":"start_empire_wonder","wonder":"imperial_palace"}"#),
            c("set_local_industry_policy", "lord", "planets", "制定单星地方产业保护政策（跨星输入壁垒/本地优先配额/6月反恶意收购保护令/重点减税行业）",
              vec![
                  f("planet_id", "string", true, "直辖星球 ID"),
                  f("import_barrier_bp", "u16(0..1500)", true, "跨星输入壁垒基点 (0..15%)"),
                  f("local_preference_bp", "u16(0..4500)", true, "本星需求优先配额基点 (0..45%)"),
                  f("enable_anti_takeover", "bool", true, "是否开启 6 个月反恶意收购保护令"),
                  f("protected_sector", "enum(mining|energy_grid|agri_food|rare_gas|heavy_alloy|hi_tech|light_consumer|luxury_atelier)", false, "重点减税 -5% 扶持行业"),
              ],
              r#"{"type":"set_local_industry_policy","planet_id":"pl_0","import_barrier_bp":800,"local_preference_bp":2500,"enable_anti_takeover":true,"protected_sector":"heavy_alloy"}"#),
            c("set_planet_routing", "lord", "planets", "配置直辖星球产出配流比例 (三项之和=10000 bp，总督/封地不可干预)",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("depot_system_id", "string", true, "储运目标星系 ID"),
                  f("store_depot_bp", "u16", true, "战略储运基点"),
                  f("sell_domestic_bp", "u16", true, "内销基点"),
                  f("export_intl_bp", "u16", true, "出口基点"),
              ],
              r#"{"type":"set_planet_routing","planet_id":"pl_0","depot_system_id":"sys_0","store_depot_bp":2000,"sell_domestic_bp":6000,"export_intl_bp":2000}"#),

            // --- Lord: Court, Enfeoffment & Governors ---
            // --- [gov-charter-dev] ---
            c("enfeoff_noble", "lord", "court", "将非首都星球分封给世袭贵族（贵族按已建城区规模与贡税率向国库实缴主权让渡册封金，92%税效+统一DevelopmentPlanner自主扩区，首都家族迁封自动变现首都资产并实付运费）",
              vec![
                  f("planet_id", "string", true, "目标星球 ID"),
                  f("house_name", "string", true, "新册封贵族氏族名"),
                  f("due_bp", "u16(1500..7000)", true, "上贡比例基点 (推荐新封地默认 3000=30%)"),
                  f("seed_grant", "number", true, "开府启动金"),
              ],
              r#"{"type":"enfeoff_noble","planet_id":"pl_1","house_name":"铁卫氏族","due_bp":3000,"seed_grant":500}"#),
            c("appoint_governor", "lord", "court", "向星球委派流官总督（可设初始地方留存比例）",
              vec![
                  f("planet_id", "string", true, "目标星球 ID"),
                  f("candidate_id", "string", true, "候选官 ID (见 state --section court)"),
                  f("local_retention_bp", "u16(0..6500)", false, "地方税款留存比例基点 (默认 3500)"),
              ],
              r#"{"type":"appoint_governor","planet_id":"pl_1","candidate_id":"char_1","local_retention_bp":3500}"#),
            c("set_governor_retention", "lord", "court", "调节总督星球税收留存与上缴首都比例（全收首都则效率跌至直辖，高自治逼近贵族效率）",
              vec![
                  f("planet_id", "string", true, "总督治理星球 ID"),
                  f("local_retention_bp", "u16(0..6500)", true, "地方留存比例基点 (0=全收首都，6500=最大自治)"),
              ],
              r#"{"type":"set_governor_retention","planet_id":"pl_1","local_retention_bp":4500}"#),
            c("dismiss_governor", "lord", "court", "罢免星球现任总督",
              vec![f("planet_id", "string", true, "星球 ID")],
              r#"{"type":"dismiss_governor","planet_id":"pl_1"}"#),
            c("audit_planet", "lord", "court", "派钦差审计星球流官贪墨账目",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("budget", "number", true, "审计经费 (建议 150)"),
              ],
              r#"{"type":"audit_planet","planet_id":"pl_1","budget":150}"#),
            c("purge_governor", "lord", "court", "凭审计铁证抄家惩办贪腐总督",
              vec![f("planet_id", "string", true, "星球 ID")],
              r#"{"type":"purge_governor","planet_id":"pl_1"}"#),
            c("appease_house", "lord", "court", "向贵族世家赏赐安抚提升忠诚度",
              vec![
                  f("house_id", "string", true, "贵族氏族 ID"),
                  f("gift", "number", true, "赐金金额"),
              ],
              r#"{"type":"appease_house","house_id":"house_1","gift":300}"#),
            c("revoke_house", "lord", "court", "削藩收回贵族封地（低忠时可能触发叛乱）",
              vec![f("house_id", "string", true, "贵族氏族 ID")],
              r#"{"type":"revoke_house","house_id":"house_1"}"#),

            // --- Lord: Imperial Fiscal & Fine Tariffs ---
            c("set_poll_tax_tier", "lord", "fiscal", "设置帝国默认人头税档位",
              vec![f("tier", "enum(very_low|low|medium|high|very_high)", true, "税率档位")],
              r#"{"type":"set_poll_tax_tier","tier":"medium"}"#),
            c("toggle_consumption_tax", "lord", "fiscal", "开关帝国默认 10% 定向消费税",
              vec![
                  f("resource_id", "enum(consumer_goods|food|luxury_goods)", true, "征税消费品"),
                  f("enabled", "bool", true, "是否开启"),
              ],
              r#"{"type":"toggle_consumption_tax","resource_id":"luxury_goods","enabled":true}"#),
            c("set_resource_tariff", "lord", "fiscal", "按三档策略粗调商品关税 (旧兼容入口)",
              vec![
                  f("resource_id", "string", true, "10种商品 ID 之一"),
                  f("import_policy", "enum(encourage|balanced|protect)", true, "进口档位"),
                  f("export_policy", "enum(encourage|balanced|protect)", true, "出口档位"),
              ],
              r#"{"type":"set_resource_tariff","resource_id":"minerals","import_policy":"protect","export_policy":"balanced"}"#),
            c("set_commodity_tariff_fine", "lord", "fiscal", "精细设定单商品进出口数值税率及硬禁运令",
              vec![
                  f("resource_id", "enum(minerals|energy|food|rare_gas|alloys|composites|superconductors|armor_plate|consumer_goods|luxury_goods)", true, "商品 ID"),
                  f("import_bp", "i32(-2000..5000)", true, "进口税率基点 (负数为进口补贴)"),
                  f("export_bp", "i32(-1500..5000)", true, "出口税率基点 (负数为出口退税)"),
                  f("import_embargo", "bool", false, "true=禁止进口该商品"),
                  f("export_embargo", "bool", false, "true=禁止出口该商品"),
              ],
              r#"{"type":"set_commodity_tariff_fine","resource_id":"rare_gas","import_bp":2000,"export_bp":1000,"import_embargo":true,"export_embargo":false}"#),
            c("set_rd_subsidy", "lord", "fiscal", "设定每月拨付给国家垄断公司的科研补贴",
              vec![f("monthly_amount", "number", true, "月补贴额")],
              r#"{"type":"set_rd_subsidy","monthly_amount":150}"#),
            c("set_corp_tax_rate", "lord", "fiscal", "按宪章上限微调垄断公司所得税率",
              vec![f("new_tax_bp", "u16(500..5000)", true, "税率基点")],
              r#"{"type":"set_corp_tax_rate","new_tax_bp":2200}"#),
            c("set_economic_policy", "lord", "fiscal", "下月经济政策、治安预算与卫国授信",
              vec![f("mode","string",true,"peace / mobilization / war"), f("rates","array",false,"基点：企业、工资、原料、合金、民品、零件、民船、军舰"), f("security","number",true,"每月治安预算"), f("defense_credit","bool",true,"允许动用卫国授信")],
              r#"{"type":"set_economic_policy","mode":"peace","security":0,"defense_credit":false}"#),
            c("set_payroll_plan", "lord", "fiscal", "工资代扣和每月居民债券发售上限，均可设零",
              vec![f("tax_bp","u16(0..10000)",true,"工资税基点"), f("monthly_offer","number",true,"每月发售上限")],
              r#"{"type":"set_payroll_plan","tax_bp":500,"monthly_offer":100}"#),
            c("issue_war_bond", "lord", "fiscal", "发行帝国战争债券筹集国库现金",
              vec![f("amount", "number", true, "发债金额")],
              r#"{"type":"issue_war_bond","amount":1000}"#),
            c("list_concession_auction", "lord", "fiscal", "将星球某矿脉挂牌发包特许开采权（可选）",
              vec![
                  f("deposit_id", "string", true, "矿脉 ID"),
                  f("term_months", "u32", true, "租期月数"),
                  f("min_upfront", "number", true, "最低首付"),
                  f("royalty_bp", "u16", true, "持续矿税基点"),
              ],
              r#"{"type":"list_concession_auction","deposit_id":"dep_1","term_months":36,"min_upfront":400,"royalty_bp":1500}"#),

            // --- Lord: Charter, Procurement & Receivership ---
            c("cancel_planet_construction", "lord", "orders", "取消行星建设或帝国工程", vec![f("planet_id", "string", true, "planet_id"), f("job_id", "string", true, "job_id")],
              r#"{"type":"cancel_planet_construction","planet_id":"planet_id_1","job_id":"job_id_1"}"#),
            c("cancel_empire_wonder", "lord", "orders", "取消奇观施工", vec![f("wonder", "enum(imperial_palace|grand_exchange|astral_beacon|victory_monument)", true, "wonder")],
              r#"{"type":"cancel_empire_wonder","wonder":"imperial_palace"}"#),
            c("cancel_survey_expedition", "lord", "orders", "取消勘探", vec![f("system_id", "string", true, "system_id")],
              r#"{"type":"cancel_survey_expedition","system_id":"system_id_1"}"#),
            c("cancel_rfq", "lord", "orders", "撤回未授标的招标", vec![f("contract_id", "string", true, "contract_id")],
              r#"{"type":"cancel_rfq","contract_id":"contract_id_1"}"#),
            c("cancel_ground_training", "lord", "orders", "取消海军征兵或陆军整训", vec![f("planet_id", "string", true, "planet_id"), f("job_id", "string", true, "job_id")],
              r#"{"type":"cancel_ground_training","planet_id":"planet_id_1","job_id":"job_id_1"}"#),
            c("cancel_social_survey", "lord", "orders", "取消社会调研", vec![f("survey_id", "string", true, "survey_id")],
              r#"{"type":"cancel_social_survey","survey_id":"survey_id_1"}"#),
            c("cancel_corp_infra_build", "corp", "orders", "取消企业施工", vec![f("job_id", "string", true, "job_id")],
              r#"{"type":"cancel_corp_infra_build","job_id":"job_id_1"}"#),
            c("withdraw_rfq_quote", "corp", "orders", "撤回本公司未中标报价", vec![f("contract_id", "string", true, "contract_id")],
              r#"{"type":"withdraw_rfq_quote","contract_id":"contract_id_1"}"#),
            c("cancel_component_bench_test", "corp", "orders", "取消台架试车", vec![f("component_id", "string", true, "component_id")],
              r#"{"type":"cancel_component_bench_test","component_id":"component_id_1"}"#),
            c("publish_rfq", "lord", "contracts", "发布国家定制战舰军购招标书",
              vec![
                  f("title", "string", true, "招标标题"),
                  f("spec", "object(RfqSpec)", true, "舰船规格指标"),
              ],
              r#"{"type":"publish_rfq","title":"第一批次近卫护卫舰招标","spec":{"hull_class":"corvette","quantity":2,"min_armor_milli":1000,"min_firepower_milli":1000,"min_delta_v_milli":1500,"max_crew_nominal":60,"deadline_day":180,"price_cap_per_ship":800}}"#),
            c("award_rfq", "lord", "contracts", "决标授予垄断公司或外包 NPC 船厂",
              vec![
                  f("contract_id", "string", true, "招标合同 ID"),
                  f("to_corp", "bool", true, "true=授予垄断公司, false=外包 NPC 船厂"),
              ],
              r#"{"type":"award_rfq","contract_id":"rfq_1","to_corp":true}"#),
            c("issue_requisition", "lord", "contracts", "战时紧急征用并全款支付军工订单",
              vec![f("contract_id", "string", true, "合同 ID")],
              r#"{"type":"issue_requisition","contract_id":"rfq_1"}"#),
            c("resolve_receivership", "lord", "contracts", "裁决垄断公司破产托管方案 (1=注资增股 2=开放变现 3=纯变现)",
              vec![f("branch", "u8(1|2|3)", true, "托管方案编号")],
              r#"{"type":"resolve_receivership","branch":1}"#),

            // --- Lord: Military & Diplomacy ---
            c("draft_and_train_crew", "lord", "military", "从星球民口征召新兵入训（60日结业入预备役）",
              vec![
                  f("planet_id", "string", true, "征兵星球 ID"),
                  f("persons", "i64", true, "征召人数"),
              ],
              r#"{"type":"draft_and_train_crew","planet_id":"pl_0","persons":120}"#),
            c("demobilize_crew", "lord", "military", "复员海军预备役回流民口（30日完成）",
              vec![
                  f("planet_id", "string", true, "星球 ID"),
                  f("persons", "i64", true, "复员人数"),
              ],
              r#"{"type":"demobilize_crew","planet_id":"pl_0","persons":60}"#),
            c("assign_ship_crew", "lord", "military", "为单艘战舰分配舰员编制",
              vec![
                  f("ship_id", "string", true, "舰船 ID"),
                  f("crew_count", "u32", true, "目标编制人数"),
              ],
              r#"{"type":"assign_ship_crew","ship_id":"ship_1","crew_count":40}"#),
            c("move_fleet", "lord", "military", "沿超空间航道调遣舰队前往目标星系",
              vec![
                  f("fleet_id", "string", true, "舰队 ID"),
                  f("destination", "string", true, "目标星系 ID"),
              ],
              r#"{"type":"move_fleet","fleet_id":"flt_1","destination":"sys_1"}"#),
            c("set_fleet_doctrine", "lord", "military", "调整舰队作战条令与撤退阈值",
              vec![
                  f("fleet_id", "string", true, "舰队 ID"),
                  f("doctrine", "enum(battle_line|raider_screen|patrol_escort)", true, "作战条令"),
                  f("retreat_threshold_bp", "u32(1000..8000)", true, "撤退耐久阈值基点"),
              ],
              r#"{"type":"set_fleet_doctrine","fleet_id":"flt_1","doctrine":"raider_screen","retreat_threshold_bp":3500}"#),
            c("set_diplomacy", "lord", "diplomacy", "向已接触文明宣战/议和/互开市场条约/关闭市场",
              vec![
                  f("target_polity", "string", true, "已接触的目标文明 ID"),
                  f("action", "enum(open_market|close_market|trade_pact|declare_war|offer_peace)", true, "外交动作"),
              ],
              r#"{"type":"set_diplomacy","target_polity":"empire_1","action":"open_market"}"#),
            c("set_war_goal", "lord", "diplomacy", "在反攻阶段一次性调整当前战争目标（附带战争支持度冲击，不可反复切换）",
              vec![
                  f("target_polity", "string", true, "当前交战的目标文明 ID"),
                  f("goal", "enum(defeat_invader|annex|vassalize)", true, "战争目标（defeat_invader/annex/vassalize）"),
              ],
              r#"{"type":"set_war_goal","target_polity":"empire_1","goal":"annex"}"#),
            c("update_lord_tutorial", "lord", "tutorial", "更新或领取太空领主 6 步新手教学状态",
              vec![
                  f("active", "bool", false, "开关教学浮层"),
                  f("skipped", "bool", false, "跳过教学"),
                  f("mark_court_visited", "bool", false, "标记已阅宫廷封臣"),
                  f("claim_reward", "bool", false, "领取 +500 国库毕业奖"),
              ],
              r#"{"type":"update_lord_tutorial","active":false,"skipped":true,"mark_court_visited":false,"claim_reward":false}"#),

            // --- Corp: Blueprints, Shipyard, Factory, Market, Concessions & R&D ---
            c("build_demonstrator","corp","blueprints","制造非服役技术验证舰",
              vec![f("blueprint_id","string",true,"型号")],r#"{"type":"build_demonstrator","blueprint_id":"bp_1"}"#),
            c("showcase_blueprint","corp","blueprints","发布或撤回展示；不构成订单",
              vec![f("blueprint_id","string",true,"型号"),f("audience","string",true,"lord / houses / foreign / all / withdraw"),f("price","number",true,"参考单价"),f("lead_days","u32",true,"预计交期")],
              r#"{"type":"showcase_blueprint","blueprint_id":"bp_1","audience":"lord","price":1200,"lead_days":90}"#),
            c("save_blueprint", "corp", "blueprints", "设计并定型新舰船蓝图（支持槽位级硬物理总装或分级配槽）",
              vec![
                  f("name", "string", true, "蓝图名称"),
                  f("hull_class", "enum(corvette|destroyer|cruiser|battleship|mining|freighter|colony)", true, "船体级别"),
                  f("thruster_tier", "u8(1..3)", false, "推进器等级（未传 slots 时使用，默认 1）"),
                  f("armor_tier", "u8(1..3)", false, "装甲等级（未传 slots 时使用，默认 1）"),
                  f("weapon_tier", "u8(1..3)", false, "武器等级（未传 slots 时使用，默认 1）"),
                  f("automation_tier", "u8(0..3)", false, "自动化减员等级（默认 0）"),
                  f("process_id", "enum(proc_budget_cast|proc_standard|proc_precision_light|proc_mil_spec|proc_cryo_thermal)", false, "船体制造工艺（默认 proc_standard）"),
                  f("slots", "array<object>", false, "槽位级部件清单 [{slot_id,component_id},...]（须均为 Certified 部件且满足水电热质量平衡）"),
              ],
              r#"{"type":"save_blueprint","name":"天枢 MK-I 护卫舰","hull_class":"corvette","thruster_tier":1,"armor_tier":1,"weapon_tier":1,"automation_tier":1,"process_id":"proc_standard","slots":null}"#),
            c("submit_rfq_quote", "corp", "contracts", "向领主招标提交蓝图与单舰报价",
              vec![
                  f("contract_id", "string", true, "招标合同 ID"),
                  f("blueprint_id", "string", true, "符合指标的蓝图 ID"),
                  f("unit_price", "number", true, "单舰报价"),
              ],
              r#"{"type":"submit_rfq_quote","contract_id":"rfq_1","blueprint_id":"bp_1","unit_price":680}"#),
            c("start_ship_build", "corp", "shipyard", "建造舰船，自动订料并全款锁价，分批到货后自动开工",
              vec![
                  f("blueprint_id", "string", true, "蓝图 ID"),
                  f("contract_id", "string", false, "关联军购合同 ID"),
                  f("lot_id", "string", false, "关联交船批次 ID"),
                  f("house_deal_id", "string", false, "关联贵族直单 ID"),
                  f("deployment_mode", "enum(export|corp_fleet|contract|house_deal)", false, "交付去向（export=完工挂牌，买方付款后才确认交付, corp_fleet=编入公司自营船队）"),
                  f("hull_custom_name", "string", false, "单舰专属舰名（尤其适合中巨型定制主力舰）"),
                  f("procurement_channel", "enum(auto_cheapest|domestic_only|international_only)", false, "即时订货渠道策略（默认 auto_cheapest）"),
                  f("max_quote_total", "number", false, "可选防滑点核价上限"),
                  f("expected_quote_hash", "string", false, "可选报价哈希（来自 /api/v2/order.quote 或 sc-cli order-quote，不一致则报 QuoteStale 零副作用拒绝）"),
              ],
              r#"{"type":"start_ship_build","blueprint_id":"bp_1","contract_id":null,"lot_id":null,"house_deal_id":null,"deployment_mode":"export","hull_custom_name":null,"procurement_channel":"auto_cheapest","max_quote_total":null,"expected_quote_hash":null}"#),
            c("cancel_ship_build", "corp", "shipyard", "取消自建订单，未结预付款退回，已收原料归库，签约订单不得单方撤销",
              vec![f("job_id", "string", true, "在建船坞任务 ID")],
              r#"{"type":"cancel_ship_build","job_id":"job_1"}"#),
            // --- [phase0-clock-ledger] ---
            c("move_build_job_to_layup_mooring", "corp", "shipyard", "买方断供满90天时将在建半成品拖入轨道封存锚地（立即腾出干船坞泊位），或续资后拖回船台续建",
              vec![
                  f("job_id", "string", true, "在建船坞任务 ID"),
                  f("resume_to_slipway", "bool", false, "false=拖入轨道封存锚地腾出船台；true=续资后拖回主干船台恢复施工"),
              ],
              r#"{"type":"move_build_job_to_layup_mooring","job_id":"sjob_1","resume_to_slipway":false}"#),
            c("foreclose_layup_hull", "corp", "shipyard", "封存断供满1080天（36个月）依法结清归零阶段托管账户并将船体资产收归船厂名下",
              vec![f("job_id", "string", true, "封存船坞任务 ID")],
              r#"{"type":"foreclose_layup_hull","job_id":"sjob_1"}"#),
            c("clone_blueprint_block", "corp", "blueprints", "基于既有中/巨型舰蓝图一键派生下一代 Block II/III 改型并替换升级槽位部件",
              vec![
                  f("source_blueprint_id", "string", true, "源蓝图 ID"),
                  f("new_name", "string", true, "新改型蓝图名称"),
                  f("slot_overrides", "array<object>", false, "要替换的新认证部件 [{slot_id,component_id},...]"),
              ],
              r#"{"type":"clone_blueprint_block","source_blueprint_id":"bp_1","new_name":"无畏级 Block II","slot_overrides":[]}"#),
            c("expand_assembly_yard", "corp", "shipyard", "按舰型规模资本化扩建分级最终组装厂泊位（small=900 / medium=1600 / capital=1800）",
              vec![f("scale", "enum(small|medium|capital)", true, "总装厂规模层级")],
              r#"{"type":"expand_assembly_yard","scale":"capital"}"#),
            c("queue_factory", "corp", "shipyard", "（已由按单 JIT 生产线取代，调用将提示改用 configure_production_line，禁止提前囤货）",
              vec![
                  f("item_id", "string", true, "产物 ID"),
                  f("quantity", "u32(1..50)", true, "数量"),
                  f("process_id", "string", false, "工艺 ID"),
              ],
              r#"{"type":"queue_factory","item_id":"alloys","quantity":20,"process_id":null}"#),
            c("market_trade", "corp", "supply", "仅限清仓变现矿权自产原矿（side=sell）；严禁 side=buy 手动买料囤货（造船按实时价 JIT 自动订货）",
              vec![
                  f("market", "enum(domestic|international)", true, "市场类型"),
                  f("side", "enum(sell)", true, "仅允许 sell 清仓自产矿石（buy 已被 JIT 禁囤制度拒绝）"),
                  f("resource_id", "string", true, "10种商品 ID 之一"),
                  f("quantity", "number", true, "交易数量"),
              ],
              r#"{"type":"market_trade","market":"domestic","side":"sell","resource_id":"minerals","quantity":50}"#),
            c("bid_concession", "corp", "concessions", "对领主挂牌矿权提交密封竞标",
              vec![
                  f("auction_id", "string", true, "拍卖 ID"),
                  f("upfront_bid", "number", true, "首付出价"),
                  f("committed_output", "number", true, "承诺月产"),
              ],
              r#"{"type":"bid_concession","auction_id":"auc_1","upfront_bid":500,"committed_output":80}"#),
            c("upgrade_concession_infra", "corp", "concessions", "升级持有矿区的开采基建等级 (Lv.1->3)",
              vec![f("concession_id", "string", true, "特许权 ID")],
              r#"{"type":"upgrade_concession_infra","concession_id":"conc_1"}"#),
            c("reply_kickback", "corp", "concessions", "回应总督灰色回扣索贿 (pay|refuse|report)",
              vec![
                  f("demand_id", "string", true, "索贿事件 ID"),
                  f("reply", "enum(pay|refuse|report)", true, "行贿/硬刚/举报"),
              ],
              r#"{"type":"reply_kickback","demand_id":"kb_1","reply":"report"}"#),
            c("respond_house_deal", "corp", "contracts", "接受或拒绝世袭贵族实体造船直单（接单需绑定蓝图并真实入坞建造）",
              vec![
                  f("deal_id", "string", true, "贵族订单 ID"),
                  f("accept", "bool", true, "是否接单"),
                  f("blueprint_id", "string", false, "可选指定用于履约的蓝图 ID"),
              ],
              r#"{"type":"respond_house_deal","deal_id":"hd_1","accept":true,"blueprint_id":null}"#),
            c("respond_survey_ship_order", "corp", "contracts", "接受或拒绝星海勘探公司新探测船采购单（真实入坞建造，建成交付提升全帝国探索速度）",
              vec![
                  f("offer_id", "string", true, "勘探船采购单 ID"),
                  f("accept", "bool", true, "是否接单建造"),
                  f("blueprint_id", "string", false, "可选指定适配小型舰蓝图 ID"),
              ],
              r#"{"type":"respond_survey_ship_order","offer_id":"so_1","accept":true,"blueprint_id":null}"#),
            c("assign_rd_teams", "corp", "finance", "（旧课题兼容）向企业传统科研课题分配研发团队",
              vec![
                  f("project_id", "string", true, "课题 ID"),
                  f("teams", "u32", true, "分配团队数"),
              ],
              r#"{"type":"assign_rd_teams","project_id":"rd_ai_firecontrol","teams":1}"#),
            c("expand_shipyard_bay", "corp", "shipyard", "资本化扩建一座新轨道造船泊位 (1200 Capex)",
              vec![],
              r#"{"type":"expand_shipyard_bay"}"#),
            c("invest_in_domestic_firm", "corp", "supply", "参股或收购帝国境内某颗星球的独立行业公司股权（享月度股息、持股>=25%可签直供，受60%反垄断与地方反收购令约束）",
              vec![
                  f("firm_id", "string", true, "目标星球企业 ID (形如 firm:pl_0:mining)"),
                  f("buy_stake_bp", "u16(1000..10000)", true, "拟收购股权基点 (2500=25%, 5100=51%控股)"),
                  f("offer_lift_veto", "bool", false, "若目标星有反收购保护令，true=支付25%溢价和解金解除保护"),
              ],
              r#"{"type":"invest_in_domestic_firm","firm_id":"firm:pl_0:mining","buy_stake_bp":3000,"offer_lift_veto":false}"#),
            c("divest_domestic_firm_equity", "corp", "supply", "减持或清仓已持有的国内独立企业股权以回笼公司现金（按估值与流动性折价结算）",
              vec![
                  f("firm_id", "string", true, "已持股国内企业 ID (形如 firm:pl_0:mining)"),
                  f("sell_stake_bp", "u16(500..10000)", true, "拟减持股权基点 (2500=25%, 10000=清仓)"),
              ],
              r#"{"type":"divest_domestic_firm_equity","firm_id":"firm:pl_0:mining","sell_stake_bp":2500}"#),
            c("sell_corp_ship", "corp", "supply", "在二手船市出售或拆解闲置的公司自营舰船（采矿船/货船/展舰）以回笼现金",
              vec![
                  f("ship_id", "string", true, "公司自营舰船 ID"),
              ],
              r#"{"type":"sell_corp_ship","ship_id":"shp_1"}"#),
            c("toggle_firm_supply_contract", "corp", "supply", "对已持股 >=25% 的国内实体企业开启或关闭优先直供协议（每月按公允价直供最多40%剩余产出入总部仓库）",
              vec![
                  f("firm_id", "string", true, "已参股国内企业 ID"),
                  f("enabled", "bool", true, "true=开启优先直供, false=解除"),
              ],
              r#"{"type":"toggle_firm_supply_contract","firm_id":"firm:pl_0:mining","enabled":true}"#),

            // --- Corp V2.2: First-Principles Physics Laws, Materials, Component Prototyping & Patents ---
            c("configure_science_budgets", "corp", "science", "配置基础科学与材料科学月度预算及四定律/四材料权重(各组和=10000 bp)",
              vec![
                  f("basic_monthly_budget", "number", true, "基础科学月经费 (0..5000)"),
                  f("materials_monthly_budget", "number", true, "材料科学月经费 (0..5000)"),
                  f("physics_weights_bp", "array<u16>", true, "4物理定律权重 [磁流体,聚变,热学,电磁] 和=10000"),
                  f("materials_weights_bp", "array<u16>", true, "4材料系权重 [超合金,纳米复合,超导,陶钢甲] 和=10000"),
              ],
              r#"{"type":"configure_science_budgets","basic_monthly_budget":140,"materials_monthly_budget":120,"physics_weights_bp":[4000,2000,2000,2000],"materials_weights_bp":[2500,2500,2500,2500]}"#),
            c("design_component_prototype", "corp", "science", "立项设计新舰船子系统原型机（推进/反应堆/船壳装甲/舱室/飞控航电/散热/武备七大类）",
              vec![
                  f("name", "string", true, "原型机型号名"),
                  f("category", "enum(thruster|reactor|hull_shell|cabin|control|radiator|weapon)", true, "部件七大类"),
                  f("subtype", "string", true, "子型号(如 chemical_vector|plasma_pinch|ion_cruiser|fusion_torch|fission_pile|compact_fusion|capacitor_pulse|composite_ceramic|ablative_mirror|nanoweave_frame|stealth_ram|crew_habitat|damage_control|flag_command|fuel_bunker|mining_rig|cargo_bay|colony_pod|manual_cic|neural_auto_bridge|ew_firecontrol|droplet_fin|cryo_microchannel|heatsink_bank|railgun|missile|laser|point_defense)"),
                  f("material_family", "enum(superalloy|nanocomposite|superconductor|metamaterial_armor)", true, "主体材料系"),
                  f("process_id", "enum(proc_budget_cast|proc_standard|proc_precision_light|proc_mil_spec|proc_cryo_thermal)", true, "制造工艺"),
                  f("intensity_bp", "u16(2000..10000)", true, "额定工况强度基点"),
                  f("tuning_bp", "u16(2000..10000)", true, "几何/场耦合谐振调谐基点"),
              ],
              r#"{"type":"design_component_prototype","name":"青鸾-I 磁等离子体推进器","category":"thruster","subtype":"plasma_pinch","material_family":"superalloy","process_id":"proc_standard","intensity_bp":5600,"tuning_bp":5800}"#),
            c("run_component_bench_test", "corp", "science", "将部件原型机装上高能物理试车台点火实测（8日出实测残差与调谐建议，反哺定律拟合）",
              vec![f("design_id", "string", true, "部件原型机 ID (见 state --section science)")],
              r#"{"type":"run_component_bench_test","design_id":"comp_1"}"#),
            c("schedule_science_probe", "corp", "science", "在指定未来物理域的坐标点付费执行实证探针实验（原子扣费入池，更新 Q30 LDLᵀ 拟合模型与反常复测）",
              vec![
                  f("domain_id", "enum(keel_gravity_materials|thermal_superconductors|magnetic_torch_propulsion|fire_control_supercomputing|heavy_naval_ordnance|closed_loop_biosphere|spacetime_fold_and_comms)", true, "七大未来物理域 ID"),
                  f("intensity_bp", "u16(1800..10000)", true, "驱动工况强度 x1 基点"),
                  f("tuning_bp", "u16(1000..10000)", true, "谐振/几何调谐 x2 基点"),
                  f("material_family", "enum(superalloy|nanocomposite|superconductor|metamaterial_armor)", true, "实验载体材料族"),
                  f("scale_bp", "u32(4000..30000)", false, "尺度工况基点（10000=标准台架，>=18000=巨舰级高尺度试车）"),
                  f("idempotency_key", "string", false, "可选幂等去重键（防止重放刷样本）"),
              ],
              r#"{"type":"schedule_science_probe","domain_id":"magnetic_torch_propulsion","intensity_bp":6800,"tuning_bp":5400,"material_family":"superalloy","scale_bp":10000,"idempotency_key":"probe_01"}"#),
            c("iterate_component_prototype", "corp", "science", "根据台架试车诊断报告迭代改进原型机参数（升级 Rev.N 后可再试车定型）",
              vec![
                  f("design_id", "string", true, "部件原型机 ID"),
                  f("intensity_bp", "u16(2000..10000)", true, "新版运行强度基点"),
                  f("tuning_bp", "u16(2000..10000)", true, "新版几何/谐振调谐基点"),
                  f("material_family", "enum(superalloy|nanocomposite|superconductor|metamaterial_armor)", false, "可选更换材料系"),
                  f("process_id", "string", false, "可选更换已解锁制造工艺"),
              ],
              r#"{"type":"iterate_component_prototype","design_id":"comp_1","intensity_bp":5400,"tuning_bp":6400,"material_family":null,"process_id":null}"#),
            c("register_patent", "corp", "science", "向帝国专利局申请技术专利（支持自研定型部件/特种工艺/首舰试航整舰平台）",
              vec![
                  f("target_kind", "enum(component|process|ship_platform)", true, "专利标的类型"),
                  f("target_id", "string", true, "标的 ID (部件ID / 工艺ID / 蓝图ID)"),
                  f("policy", "enum(open_license|proprietary_monopoly)", true, "授权策略（open_license 月收版税 / proprietary_monopoly 独占保密）"),
              ],
              r#"{"type":"register_patent","target_kind":"component","target_id":"comp_1","policy":"open_license"}"#),
            c("set_patent_policy", "corp", "science", "在对外开放收版税与独占技术保密之间切换已有专利策略",
              vec![
                  f("patent_id", "string", true, "专利编号 ID"),
                  f("policy", "enum(open_license|proprietary_monopoly)", true, "目标授权策略"),
              ],
              r#"{"type":"set_patent_policy","patent_id":"pat_1","policy":"proprietary_monopoly"}"#),

            // --- Corp V2.3: 7 Dedicated Component Workshops & 3 Size-Scaled Assembly Yards ---
            c("upgrade_workshop", "corp", "shipyard", "扩建七大专精组件车间等级（提升日产工时与专精流水线可锁 SKU 上限 Lv*2）",
              vec![f("workshop_id", "enum(propulsion_shop|power_shop|structures_shop|habitat_shop|electronics_shop|thermal_shop|ordnance_shop)", true, "组件车间 ID")],
              r#"{"type":"upgrade_workshop","workshop_id":"propulsion_shop"}"#),
            c("configure_production_line", "corp", "shipyard", "配置七大组件车间产线模式（专精流水线锁定小船量产 SKU[120信用/15日换线] vs 柔性定制工坊 vs 外包采购省运维绕排队）",
              vec![
                  f("workshop_id", "enum(propulsion_shop|power_shop|structures_shop|habitat_shop|electronics_shop|thermal_shop|ordnance_shop)", true, "组件车间 ID"),
                  f("line_mode", "enum(dedicated_flow_line|flexible_job_shop|oem_outsource)", true, "车间运行模式"),
                  f("specialized_process", "enum(proc_budget_cast|proc_standard|proc_precision_light|proc_mil_spec|proc_cryo_thermal)", true, "车间工艺专精（须已解锁）"),
                  f("assigned_component_ids", "array<string>", false, "专精流水线锁定的本类已定型部件 ID 列表（上限=level*2）"),
              ],
              r#"{"type":"configure_production_line","workshop_id":"propulsion_shop","line_mode":"dedicated_flow_line","specialized_process":"proc_standard","assigned_component_ids":["comp_gen0_thruster"]}"#),
            c("unlock_tooling_improvement", "corp", "shipyard", "投资解锁轨道船坞与车间工装夹具改造项目",
              vec![f("tooling_id", "enum(imp_quick_jig|imp_weld_phased_qa|imp_cryo_reclaim_loop)", true, "工装改造项目 ID")],
              r#"{"type":"unlock_tooling_improvement","tooling_id":"imp_quick_jig"}"#),
            c("set_shift_policy", "corp", "shipyard", "开关船坞与车间双班赶工制（产能+60%，月度薪资+45%）",
              vec![f("overtime", "bool", true, "true=开启双班赶工, false=标准单班")],
              r#"{"type":"set_shift_policy","overtime":true}"#),
            c("set_corp_doctrine", "corp", "concessions", "确立公司五大核心董事会战略信条",
              vec![f("doctrine", "enum(vertical_titan|skunk_works|defense_prime|patent_syndicate|free_trader)", true, "企业信条")],
              r#"{"type":"set_corp_doctrine","doctrine":"skunk_works"}"#),
            c("build_branch_facility", "corp", "supply", "在本国已建城星球投建区域精炼厂或前进分船坞",
              vec![
                  f("planet_id", "string", true, "目标星球 ID"),
                  f("kind", "enum(regional_refinery|forward_shipyard)", true, "分支设施类型"),
              ],
              r#"{"type":"build_branch_facility","planet_id":"pl_0","kind":"regional_refinery"}"#),
            c("dispatch_warehouse_haul", "corp", "supply", "派遣自营货船(免运费)或包船沿安全航道跨星系实体调拨物资",
              vec![
                  f("from_system_id", "string", true, "调出星系 ID"),
                  f("to_system_id", "string", true, "目标星系 ID"),
                  f("item_id", "string", true, "物资 ID"),
                  f("quantity", "number", true, "调运数量"),
              ],
              r#"{"type":"dispatch_warehouse_haul","from_system_id":"sys_1","to_system_id":"sys_0","item_id":"minerals","quantity":40}"#),
            c("set_auto_haul_concessions", "corp", "supply", "开关外环矿区月产自动调运回总部仓库",
              vec![f("enabled", "bool", true, "是否自动回运")],
              r#"{"type":"set_auto_haul_concessions","enabled":true}"#),
            c("assign_mining_vessel", "corp", "supply", "将企业自营采矿船派驻或撤离指定特许矿区（驻矿直接增产）",
              vec![
                  f("ship_id", "string", true, "企业自营采矿船 ID"),
                  f("concession_id", "string", false, "目标特许矿权 ID（null 表示撤回总部待命）"),
              ],
              r#"{"type":"assign_mining_vessel","ship_id":"shp_1","concession_id":"conc_1"}"#),
            c("service_naval_overhaul", "corp", "contracts", "消耗总部合金与装甲板承接皇家海军受损军舰入坞大修并收款",
              vec![f("ship_id", "string", true, "在港受损皇家军舰 ID")],
              r#"{"type":"service_naval_overhaul","ship_id":"shp_1"}"#),
            c("lobby_noble_house", "corp", "concessions", "向本国世袭贵族世家赠送商务礼金提升关系并催生高溢价造船单",
              vec![
                  f("house_id", "string", true, "本国贵族氏族 ID"),
                  f("gift", "number", true, "商务公关礼金"),
              ],
              r#"{"type":"lobby_noble_house","house_id":"house_1","gift":120}"#),
            c("set_smuggling_posture", "corp", "supply", "设置国际贸易门海关走私姿态（none=合规|discreet=-40%税|aggressive=-75%税且可强闯禁运）",
              vec![f("level", "enum(none|discreet|aggressive)", true, "走私姿态")],
              r#"{"type":"set_smuggling_posture","level":"discreet"}"#),
            c("issue_corp_bond", "corp", "concessions", "向国内民间储蓄发行企业扩产债（月息 1.2%，总上限 3500）",
              vec![f("amount", "number", true, "发债金额")],
              r#"{"type":"issue_corp_bond","amount":500}"#),
            c("repay_corp_bond", "corp", "concessions", "提前偿还企业扩产债本金降低月息负担",
              vec![f("amount", "number", true, "还本金额")],
              r#"{"type":"repay_corp_bond","amount":500}"#),
            c("update_corp_tutorial", "corp", "tutorial", "更新或领取公司 6 步总师教学状态与 +400 科研奖励",
              vec![
                  f("active", "bool", false, "开关教学浮层"),
                  f("skipped", "bool", false, "跳过教学"),
                  f("claim_reward", "bool", false, "领取 +400 毕业奖励"),
              ],
              r#"{"type":"update_corp_tutorial","active":false,"skipped":true,"claim_reward":false}"#),
            // --- [lego-ship-architect] ---
            c("design_macro_block_blueprint", "corp", "blueprints", "按积木「毛坯承力结构层 HullShell × 后期内部装修层 FitOut」设计或更新通用舰船蓝图（6/9/12/16 格立体剖面 + 四重物理承力校验 + 3 秒微缩场景自动冠名估价）",
              vec![
                  f("name", "string", true, "蓝图型号名称"),
                  f("layout", "object(MacroBlockLayout)", true, "双层大积木布局（含 chassis=small|medium|capital|titan, blocks, reinforce_steel_girders, keel_material, material_family, process_id）"),
                  f("blueprint_id", "string", false, "可选更新已有未量产蓝图 ID（留空则新建蓝图）"),
              ],
              r#"{"type":"design_macro_block_blueprint","name":"远洋天商号","layout":{"chassis":"small","blocks":[{"anchor_cell":0,"span_rows":1,"span_cols":1,"shell":"open_mega_bay","fitout":"bulk_cargo_racks"},{"anchor_cell":1,"span_rows":1,"span_cols":1,"shell":"armored_citadel_vault","fitout":"armored_command_bridge"},{"anchor_cell":2,"span_rows":1,"span_cols":1,"shell":"exterior_aperture_bay","fitout":"point_defense_array"},{"anchor_cell":3,"span_rows":1,"span_cols":1,"shell":"exterior_aperture_bay","fitout":"thermal_radiator_wing"},{"anchor_cell":4,"span_rows":1,"span_cols":1,"shell":"stern_nozzle_bay","fitout":"magnetic_torch_engine"},{"anchor_cell":5,"span_rows":1,"span_cols":1,"shell":"armored_citadel_vault","fitout":"fusion_reactor_core"}],"reinforce_steel_girders":false,"keel_material":"standard_steel","material_family":"superalloy","process_id":"proc_standard"},"blueprint_id":null}"#),
            c("design_multi_deck_blueprint", "corp", "blueprints", "按三维多甲板「表面装甲护盾 × 外挂武备小艇 × 内部固定舱与可换内饰」设计或更新舰船蓝图（1/2/3/4 层立体甲板 + 双通道微重力与三轴截面校核）",
              vec![
                  f("name", "string", true, "多甲板舰船蓝图名称"),
                  f("deck_layout", "object(DeckLayout)", true, "三维多甲板三域布局 JSON（chassis/blocks/surface_mounts/external_mounts）"),
                  f("blueprint_id", "string", false, "可选更新已有未量产蓝图 ID（留空则新建蓝图）"),
              ],
              r#"{"type":"design_multi_deck_blueprint","name":"天枢三甲板战列舰","deck_layout":{"schema_version":2,"chassis":"small","legacy_topology_v1":false,"blocks":[{"block_id":0,"anchor_cell":0,"span_rows":1,"span_cols":1,"compartment":{"kind":"space_bay","shell":"open_mega_bay","fitout":"bulk_cargo_racks","spin_grav_ring":false}},{"block_id":1,"anchor_cell":1,"span_rows":1,"span_cols":1,"compartment":{"kind":"citadel_bridge"}},{"block_id":2,"anchor_cell":2,"span_rows":1,"span_cols":1,"compartment":{"kind":"ordnance_magazine"}},{"block_id":3,"anchor_cell":3,"span_rows":1,"span_cols":1,"compartment":{"kind":"thermal_chamber"}},{"block_id":4,"anchor_cell":4,"span_rows":1,"span_cols":1,"compartment":{"kind":"engine_room","is_auxiliary_backup":false}},{"block_id":5,"anchor_cell":5,"span_rows":1,"span_cols":1,"compartment":{"kind":"energy_pool"}}],"surface_mounts":[],"external_mounts":[],"reinforce_steel_girders":false,"keel_material":"standard_steel","material_family":"superalloy","process_id":"proc_standard"},"blueprint_id":null}"#),
            c("refit_ship_interior_fit_out", "shared", "shipyard", "对在港积木架构舰船执行快速内部重装修（下水后毛坯骨架永久锁定不可变，仅耗 5%–15% 造价与工时更换兼容内部模块，大肚子战舰可随港切换跳帮母舰/运输船/行商旗舰）",
              vec![
                  f("ship_id", "string", true, "停泊星港的积木舰船 ID（支持公司、帝国、世家与游商舰船）"),
                  f("cell_fitouts", "map<u8,FitOutKind>", true, "舱格编号 -> 新内部装修用途包映射（仅换内舱，不改毛坯骨架 HullShell）"),
              ],
              r#"{"type":"refit_ship_interior_fit_out","ship_id":"shp_1","cell_fitouts":{"3":"assault_shuttle_hangar","4":"shipboard_arms_factory"}}"#),

            // --- Shared Bilateral Charter ---
            c("accept_offer","shared","fiscal","确认证券大厅方案",vec![f("quote","string",true,"fiscal.exchange.choices 中的报价编号")],r#"{"type":"accept_offer","quote":"q001"}"#),
            c("bank_action","shared","fiscal","国家银行",vec![f("action","string",true,"borrow/repay/deposit/withdraw"),f("amount","number",false,"金额"),f("days","u32",false,"期限1至1080天")],r#"{"type":"bank_action","action":"borrow","amount":500,"days":180}"#),
            c("propose_charter", "shared", "charter", "发起修订《帝国特许宪章》双边提案",
              vec![
                  f("corp_tax_bp", "u16(500..5000)", true, "公司所得税基点"),
                  f("profit_share_bp", "u16(0..4000)", true, "国有分红基点"),
                  f("audit_right", "bool", true, "是否允许皇室查账"),
                  f("reserved_labor_bp", "u16(500..4000)", true, "船坞豁免工位比例基点"),
                  f("arms_export", "bool", true, "是否允许向贵族出口武装舰"),
              ],
              r#"{"type":"propose_charter","corp_tax_bp":2000,"profit_share_bp":1500,"audit_right":true,"reserved_labor_bp":2000,"arms_export":false}"#),
            c("respond_charter_proposal", "shared", "charter", "批准或否决对方的《帝国特许宪章》修订案",
              vec![f("accept", "bool", true, "是否批准")],
              r#"{"type":"respond_charter_proposal","accept":true}"#),

            // --- [prototype-pitch-ai] Active Blueprint Pitch, Max-3-Round Negotiation & Sea-Trial Calibration ---
            c("pitch_blueprint_to_polity", "corp", "contracts", "向政权海军部主动推销新构型理论蓝图或现役舰队跨代改装方案（冻结预测指标与不确定度区间）",
              vec![
                  f("blueprint_id", "string", true, "拟推销的舰船蓝图 ID"),
                  f("target_polity_id", "string", true, "目标买方政权 ID (本国或已签通商条约且宪章允外售的外国)"),
                  f("ask_prototype_price", "number", true, "首艘原型机托管报价 (信用币)"),
                  f("pitch_kind", "enum(new_hull_program|fleet_modernization_refit)", true, "立项类型（新船壳首舰立项 / 现役舰队跨代改装立项）"),
              ],
              r#"{"type":"pitch_blueprint_to_polity","blueprint_id":"bp_cruiser_mk1","target_polity_id":"empire_0","ask_prototype_price":3600,"pitch_kind":"new_hull_program"}"#),
            c("review_blueprint_pitch", "lord", "contracts", "海军部评审船厂推销蓝图：批准1艘原型机托管立项、发起还价(最多3轮)或附理由驳回",
              vec![
                  f("pitch_id", "string", true, "推销提案 ID (见 state --section contracts)"),
                  f("decision", "enum(approve_prototype|counter_offer|reject)", true, "评审裁决"),
                  f("counter_price", "number", false, "海军部还价或核定托管金额 (counter_offer 必填)"),
                  f("overrun_share_bp", "u16(0..10000)", false, "皇室分担实测造价超支比例基点 (默认 5000=50%)"),
                  f("reason", "string", false, "可解释评审/还价/驳回说明"),
              ],
              r#"{"type":"review_blueprint_pitch","pitch_id":"pitch_1","decision":"counter_offer","counter_price":3200,"overrun_share_bp":5000,"reason":"要求共担首舰超支风险"}"#),
            c("reply_pitch_counter_offer", "corp", "contracts", "船厂回复海军部原型机还价：接受签约入坞或提交修正报价（最多3轮硬上限防死循环）",
              vec![
                  f("pitch_id", "string", true, "推销提案 ID"),
                  f("accept", "bool", true, "true=接受海军部还价并立项开工, false=拒绝或提交修正报价"),
                  f("revised_ask_price", "number", false, "accept=false 时的船厂修正要价 (第3轮未接受则自动终止议价)"),
              ],
              r#"{"type":"reply_pitch_counter_offer","pitch_id":"pitch_1","accept":true,"revised_ask_price":null}"#),
            c("settle_sea_trial_calibration", "shared", "contracts", "结算大船毛坯核心海试实测校准结果：定型认证 Block I、毛坯原地补舾装转正为正式首舰、仅收首舰砍掉后续批次、按实测调价、返坞整改或将退单毛坯壳改建商船转卖行商回血",
              vec![
                  f("pitch_id", "string", true, "已完成海试的推销提案 ID"),
                  f("action", "enum(certify_and_order_series|outfit_bare_hull_to_lead_ship|accept_lead_truncate_series|accept_adjusted_budget|fund_block_1a_rectification|convert_failed_hull_to_merchant|sell_bare_hull_to_voyager|retain_prototype)", true, "海试校准结算动作"),
              ],
              r#"{"type":"settle_sea_trial_calibration","pitch_id":"pitch_1","action":"outfit_bare_hull_to_lead_ship"}"#),
            c("configure_testbed_ship", "corp", "science", "配置公司常备可复用「综合试验舰」：将自有或二手旧船改造成永久试验母舰、挂载新研部件加速可靠性熟化并压低未来蓝图海试不确定度，或退役还俗",
              vec![
                  f("ship_id", "string", true, "目标舰船 ID（自有船或本国市场可购二手船）"),
                  f("action", "enum(convert|mount|retire)", true, "操作类型：convert 改装为常备试验舰 / mount 挂载试验部件 / retire 解除试验舰编制"),
                  f("component_id", "string", false, "可选：要挂载到试验舰持续实测的部件 ID（省略则自动选取本厂最新低可靠部件）"),
              ],
              r#"{"type":"configure_testbed_ship","ship_id":"shp_1","action":"convert","component_id":"comp_gen0_thruster"}"#),
            c("revise_pitch_design", "shared", "contracts", "客户与船厂的定向改图博弈：领主在铺龙骨前或毛坯海试后提出定向修改要求，船厂在原蓝图/原毛坯船壳上执行非龙骨工程取舍并重新送审或原地舾装",
              vec![
                  f("pitch_id", "string", true, "目标推销提案 ID"),
                  f("directive", "enum(lower_cost|boost_speed_dv|boost_thermal_anti_swarm|boost_armor_reliability)", true, "定向修改诉求（降本减配 / 提速增程 / 强化抗虫热能近防 / 增甲提可靠性）"),
                  f("revised_ask_price", "number", false, "船厂提交改图方案时的新报价 (Cr，可选)"),
                  f("note", "string", false, "附加修改说明 (可选)"),
              ],
              r#"{"type":"revise_pitch_design","pitch_id":"pitch_1","directive":"boost_thermal_anti_swarm","revised_ask_price":3400,"note":"加强抗虫近防与热能输出"}"#),
            // --- [phase2-space-city] ---
            c("configure_ship_space_city", "shared", "military", "配置舰船太空移动舰城运行宪章：过境星港付费补给策略、星际商业街舱位租金与消费税率、以及深空随舰工坊生产模式（领主可配本国皇家舰船，公司可配自营船队）",
              vec![
                  f("ship_id", "string", true, "目标舰船 ID"),
                  f("resupply_policy", "enum(standard|expedition_max|minimal|hold_purchase|emergency_cargo_draw)", true, "过境星港补给策略（standard=30日满仓, expedition_max=60日+工坊原矿, minimal=15日轻载, hold_purchase=暂停外购, emergency_cargo_draw=危急时准许动用商业货仓）"),
                  f("promenade_rent_bp", "u16(0..5000)", true, "舰内商业街舱位租金与消费税基点 (1800=18%)"),
                  f("onboard_factory_mode", "enum(auto|overdrive|conservation|standby)", true, "随舰军械与精炼工坊运行模式"),
              ],
              r#"{"type":"configure_ship_space_city","ship_id":"shp_1","resupply_policy":"standard","promenade_rent_bp":1800,"onboard_factory_mode":"auto"}"#),
            // --- [p4a-workshop-voyager] ---
            c("configure_shipboard_workshop", "shared", "military", "配置大型主力舰 (Capital) / 泰坦巨舰 (Titan) 随舰精密部件生产车间排产目标与启停（航行中消耗 industrial_hold 合金/超导/复合材/稀有气制造 Layer-2 功能部件以抵扣进坞快改与大修 BOM）",
              vec![
                  f("ship_id", "string", true, "目标大型舰/泰坦舰 ID"),
                  f("target_component_kind", "enum(auto|propulsion_kit|fire_control_module|turret_assembly|specialty_hold_rig|comp_*)", true, "目标制造组件类别或已认证组件 ID"),
                  f("enabled", "bool", true, "是否启用随舰精密部件车间排产"),
              ],
              r#"{"type":"configure_shipboard_workshop","ship_id":"shp_1","target_component_kind":"propulsion_kit","enabled":true}"#),

            // --- [phase2-patent-ecosystem] Specialized Multi-Frontier R&D, PatentExchange & 3-Tier Supply Flywheel ---
            c("set_active_rd_frontiers", "corp", "science", "配置七大核心工程领域统一研发预算（按资源稀缺度与实证样本飞轮推进基础科学突破，跨过客观物理 FoM 标尺自动定代）",
              vec![
                  f("frontiers", "array<enum(KeelGravityMaterials|MagneticTorchPropulsion|ThermalSuperconductors|FireControlSupercomputing|HeavyNavalOrdnance|ClosedLoopBiosphere|SpaceFoldAndComms)>", true, "当前激活的前沿科研战线列表 (含空间折越与亚空间通讯)"),
                  f("monthly_budget_per_frontier", "number", true, "每条战线基础月度科研预算 (信用币，实付本国居民科研薪资)"),
              ],
              r#"{"type":"set_active_rd_frontiers","frontiers":["KeelGravityMaterials","MagneticTorchPropulsion"],"monthly_budget_per_frontier":120}"#),
            c("publish_patent_listing", "corp", "science", "向星际专利交易所挂牌出售本厂突破的前沿技术/专利（向全星系民船厂、部件商与外国船厂收取首付及按船计件版税）",
              vec![
                  f("frontier_or_patent_id", "string", true, "前沿战线代号 (如 KeelGravityMaterials) 或已注册专利 ID"),
                  f("license_mode", "enum(per_hull|regional_exclusive|buyout)", true, "授权模式（按船计件 / 区域独占 / 专利一次性买断）"),
                  f("upfront_fee", "number", true, "首付签约许可金 / 买断总价 (信用币)"),
                  f("per_hull_royalty", "number", true, "每建造一艘采用该技术船体的自动计件版税 (信用币)"),
              ],
              r#"{"type":"publish_patent_listing","frontier_or_patent_id":"MagneticTorchPropulsion","license_mode":"per_hull","upfront_fee":140,"per_hull_royalty":35}"#),
            c("license_vendor_patent", "corp", "science", "向跨国专业部件巨头购买专利授权（无需盲目铺开 5 条科研战线即可合法解锁高代部件与先进承力龙骨材料）",
              vec![
                  f("vendor_id", "string", true, "目标专业部件巨头 ID (见 state --section patents)"),
                  f("license_mode", "enum(single_hull|per_hull|exclusive)", true, "引进授权模式（单船许可 / 按船计件长期授权 / 24个月排他独占）"),
              ],
              r#"{"type":"license_vendor_patent","vendor_id":"tianshu_lattice","license_mode":"per_hull"}"#),
            c("acquire_vendor_equity", "corp", "science", "对跨国专业部件巨头发起参股共生 (10%-49% 享分红与折扣且保留全球民船订单飞轮) 或 100% 全资控股吞并 (获禁运封锁权但触发避险转单与皇室反垄断税)",
              vec![
                  f("vendor_id", "string", true, "目标专业部件巨头 ID"),
                  f("target_share_bp", "u16(1000..4900|10000)", true, "目标持股基点 (1000..=4900 为参股共生，10000 为 100% 全资吞并)"),
              ],
              r#"{"type":"acquire_vendor_equity","vendor_id":"chiyao_torch","target_share_bp":3000}"#),
            c("toggle_vendor_export_embargo", "corp", "science", "对已 100% 全资控股的跨国部件商下达或解除对外国技术出口禁运令（迫使他国转向替代物理流派或本国保底工艺）",
              vec![
                  f("vendor_id", "string", true, "已 100% 控股的部件巨头 ID"),
                  f("embargo_foreign", "bool", true, "true=对外国禁运封锁该物理流派, false=恢复跨国商业供货"),
              ],
              r#"{"type":"toggle_vendor_export_embargo","vendor_id":"tianshu_lattice","embargo_foreign":true}"#),
            // --- [phase2-voyager-nomads] ---
            c("review_voyage_charter", "lord", "court", "审批未受封首都世家的《星海行商皇状》请愿：核定未来远洋净利贡税率 (1500..=5500 bp)，核准后世家向皇室实缴反向挂钩的一次性星海皇状特许金并渐进变卖首都资产订造远洋特许巨轮",
              vec![
                  f("house_id", "string", true, "请愿或适格首都氏族 ID (见 state --section court)"),
                  f("approve", "bool", true, "true=核准颁授皇状并收特许金, false=驳回请愿留驻首都"),
                  f("voyage_due_bp", "u16(1500..5500)", true, "核定未来已实现净利皇室贡税率基点 (越低则当场缴纳的一次性星海皇状特许金越高)"),
              ],
              r#"{"type":"review_voyage_charter","house_id":"estate_empire_0_0","approve":true,"voyage_due_bp":2500}"#),
            c("accept_voyager_or_nomad_commission", "shared", "contracts", "承接特许远洋行商世家或星海自由游商船团悬赏的「远洋特许巨轮」大单：公司可新建龙骨排产（75%首付+25%尾款），公司或领主也可指定 existing_ship_id 将现役/展厅「大肚子」舰船直接卖给贵族并锁骨架原地重装修为行商旗舰立即启航",
              vec![
                  f("commission_id", "string", true, "远洋巨轮/游商定制悬赏单 ID (见 state --section contracts)"),
                  f("blueprint_id", "string", false, "新建模式指定公司大型主力船壳 (Capital) 蓝图 ID（留空自动选用积木方舟蓝图）"),
                  f("existing_ship_id", "string", false, "现船转售改装模式：指定停泊在港且具备通高巨舱+蜂窝舱骨架的现有大船 ID，直接卖给贵族并原地改装修成行商旗舰"),
              ],
              r#"{"type":"accept_voyager_or_nomad_commission","commission_id":"vcomm_1","blueprint_id":null,"existing_ship_id":null}"#),
            // --- [p3-boarding-cutaway] ---
            c("launch_marine_boarding_assault", "lord", "military", "向同一交战星系外层防御受损（HP ≤ 70% 或近防/推进瘫痪）的敌方主力巨舰投送舰载陆战队破舱登舰，沿积木走廊逐格推进夺取舰桥与聚变核心整舰俘获",
              vec![
                  f("attacker_fleet_id", "string", true, "发起跳帮突击的本国舰队 ID"),
                  f("target_ship_id", "string", true, "目标敌方受损舰船 ID"),
              ],
              r#"{"type":"launch_marine_boarding_assault","attacker_fleet_id":"fleet_0","target_ship_id":"ship_enemy_1"}"#),
            c("manage_ship_prisoners", "shared", "military", "处置跳帮俘获战利舰上收容的战俘队列：repatriate 无偿遣返原籍星球平民池，或 ransom 由战俘母国国库实盘支付赎金后遣返",
              vec![
                  f("ship_id", "string", true, "收容战俘的本方战利舰 ID"),
                  f("action", "enum(repatriate|ransom)", true, "处置方式 (repatriate=无偿遣返, ransom=赎金交割遣返)"),
                  f("ransom_price", "number", false, "申请赎金总额 (信用币，留空按在押人数自动核定基准赎金，严格受对方国库真实余额约束)"),
              ],
              r#"{"type":"manage_ship_prisoners","ship_id":"ship_enemy_1","action":"ransom","ransom_price":180}"#),
            c("reverse_engineer_captured_ship", "shared", "science", "对停靠在本国安全星港或船坞星系的跳帮战利舰执行非破坏性外国备件拆解与架构测绘（保留完整船壳），斩获对应专精科研前沿突破与物理/材料表征精度",
              vec![
                  f("ship_id", "string", true, "已停靠本国星港/船坞的外国战利舰 ID"),
              ],
              r#"{"type":"reverse_engineer_captured_ship","ship_id":"ship_enemy_1"}"#),
            // --- [p3-damage-limphome] ---
            c("set_fleet_target_region_doctrine", "shared", "military", "配置舰队或企业安保编队的五区部位火控瞄准条令（狙击推进喷管断腿待擒、撕开外舷近防气闸解锁跳帮、拆炮压制、过热断电或致盲舰桥）",
              vec![
                  f("fleet_id", "string", true, "皇家舰队 ID（领主席位）或企业安保船队/舰船 ID（公司席位，如 corp_fleet:corp_0）"),
                  f("target_region", "enum(balanced|thruster_nozzles|point_defense_airlocks|weapon_mounts|thermal_power_trunk|command_bridge_sensors)", true, "瞄准部位条令"),
              ],
              r#"{"type":"set_fleet_target_region_doctrine","fleet_id":"flt_1","target_region":"thruster_nozzles"}"#),
            // --- [p3-blindbox-century] Deep-Space Mystery BlindBoxEncounter & Relic R&D ---
            c("resolve_blind_box_anomaly", "shared", "military", "处置深空航段传感器捕捉到的神秘盲盒预警：选择抵近勘测与迎击、消耗推进工质与航期全推力变轨绕行、或全舰封舱抗冲击通过（直接按真实积木拓扑与龙骨承力图结算）",
              vec![
                  f("anomaly_id", "string", true, "待处置的深空盲盒预警 ID (如 bbx_1)"),
                  f("tactic", "enum(investigate_and_engage|evasive_detour|seal_bulkheads_and_brace)", true, "应对战术（抵近勘测与迎击 / 全推力变轨绕行 / 全舰封舱抗冲击通过）"),
              ],
              r#"{"type":"resolve_blind_box_anomaly","anomaly_id":"bbx_1","tactic":"investigate_and_engage"}"#),
            c("redeem_blind_box_sample_for_rd", "shared", "science", "将深空奇遇捕获的盲盒限定珍稀生物晶格/引力髓核/远古火控核心样本兑换为指定专精科研战线的跨代突破进度",
              vec![
                  f("sample_id", "string", true, "未兑换的深空科研样本 ID (如 relic_1)"),
                  f("target_frontier", "enum(KeelGravityMaterials|MagneticTorchPropulsion|ThermalSuperconductors|FireControlSupercomputing|HeavyNavalOrdnance|ClosedLoopBiosphere|SpaceFoldAndComms)", true, "注入的目标专精科研战线（匹配样本推荐战线可获 1.35x 共振科研突破倍率）"),
              ],
              r#"{"type":"redeem_blind_box_sample_for_rd","sample_id":"relic_1","target_frontier":"ClosedLoopBiosphere"}"#),
            // --- [p4b-regional-yards] ---
            c("set_governor_shipyard_shutdown", "lord", "governance", "颁诏强制查封关停或启封重开流官总督辖区的官办地方船厂（关停可暂停其军购竞标与地方研发以保护帝国主船厂垄断，但将累积总督积怨并抬升当地治安动荡；世袭贵族特许船厂受封建特许状保护不可直接关停）",
              vec![
                  f("planet_id", "string", true, "流官总督管辖的目标星球 ID"),
                  f("shutdown", "bool", true, "true = 强制查封关停，false = 准许启封复工"),
              ],
              r#"{"type":"set_governor_shipyard_shutdown","planet_id":"pl_1","shutdown":true}"#),
            // --- [p4c-rebellion-parliament] ---
            c("respond_peace_petition", "lord", "court", "批复贵族与总督在低战争支持度/高厌战下联名呈递的《停战请愿书》（准奏则推进停战并平抚不满 -1200bp；驳回则触发正统性危机并激起联署方 +2400bp 怨愤）",
              vec![
                  f("petition_id", "string", true, "待批复的《停战请愿书》ID (如 pet_1)"),
                  f("accept", "bool", true, "true=准奏停战降级冲突，false=强行驳回继续战争"),
              ],
              r#"{"type":"respond_peace_petition","petition_id":"pet_1","accept":true}"#),
            c("propose_parliament_bill", "lord", "court", "（议会共和制 1A 专属）内阁首辅向联省议会提交重大宪制法案（宣战授权、加税改革、紧急国防战债、军工定向授标豁免），立即在各行星议员与四大产业党团间启动席位计票",
              vec![
                  f("bill_kind", "enum(declare_war|tax_reform|emergency_defense_budget|shipyard_regulation)", true, "议案类型"),
                  f("target_id", "string", false, "宣战授权目标政权 ID（bill_kind=declare_war 时必填）"),
                  f("param_bp", "u16", false, "目标税率上限、扩容比例或船厂偏好上限 bp（可选）"),
              ],
              r#"{"type":"propose_parliament_bill","bill_kind":"declare_war","target_id":"empire_1","param_bp":null}"#),
            c("whip_parliament_vote", "lord", "court", "（议会共和制 1A 专属）内阁首辅从中央国库向摇摆/反对省份的 LocalAdmin 地方省库实拨地方基建补助经费，争取议员改投赞成票以推动法案过半通过",
              vec![
                  f("bill_id", "string", true, "院内审议中的议案 ID (如 bill_1)"),
                  f("tactic", "enum(infra_grant|fiscal_concession|defense_pork)", true, "党鞭游说拨款名目"),
                  f("grant_amount", "number", true, "实拨地方基建经费总额 (信用币，由 Polity 划入各省 LocalAdmin)"),
              ],
              r#"{"type":"whip_parliament_vote","bill_id":"bill_1","tactic":"infra_grant","grant_amount":800}"#),
            // --- [peacetime-dual-use-ops] ---
            c("set_ship_peacetime_mode", "lord", "military", "为单艘中/大型/泰坦军舰切换和平期平战结合运营模式（停港商业租舱+隔壁军训 / 带员外租武装商运 / 深空科研实验母舰 / 边疆轨道移动基建工厂 / 皇家巡狩威慑反腐 / 轨道低耗封存 / 全装战备待命）",
              vec![
                  f("ship_id", "string", true, "本国直属中型/大型/泰坦军舰 ID"),
                  f("mode", "enum(combat_standby|port_lease_and_drill|armed_merchant_charter|deep_space_science|orbital_mobile_factory|royal_circuit_inspection|orbital_mothball)", true, "目标和平期运营模式"),
                  f("target_planet_id", "string", false, "可选驻泊/基建支援目标星球 ID"),
              ],
              r#"{"type":"set_ship_peacetime_mode","ship_id":"ship_cruiser_1","mode":"armed_merchant_charter","target_planet_id":null}"#),
            c("apply_fleet_peacetime_preset", "lord", "military", "一键套用中大型舰和平期推荐运营预设（以商养战 / 拓荒科教 / 巡狩戒备 / 全军临战紧急清租召回）",
              vec![
                  f("preset_id", "enum(trade_finances_war|frontier_build_and_science|imperial_vigilance|full_war_mobilization)", true, "预设方案 ID"),
              ],
              r#"{"type":"apply_fleet_peacetime_preset","preset_id":"trade_finances_war"}"#),
            // --- [ground-boarding-multi-branch] ---
            c("configure_ground_doctrine", "lord", "military", "配置陆战与跳帮军团军事教范（训练强度 / 环境装备倾向 / 曜髓基因禁卫谱系）",
              vec![
                  f("training_rigor", "enum(standard|hardened|crucible)", true, "训练强度"),
                  f("env_kit", "enum(balanced|zero_g_boarding|cryo_thermal|subterranean_siege)", true, "环境装备适应倾向"),
                  f("paladin_lineage", "enum(boarding_vanguard|relic_slayer|iron_bastion)", true, "曜髓基因禁卫谱系"),
              ],
              r#"{"type":"configure_ground_doctrine","training_rigor":"hardened","env_kit":"zero_g_boarding","paladin_lineage":"boarding_vanguard"}"#),
            c("recruit_ground_regiment", "lord", "military", "在运营星球整编指定兵种陆战/跳帮军团（含曜髓基因禁卫千人淬炼百人修院）",
              vec![
                  f("planet_id", "string", true, "运营星球 ID"),
                  f("unit_kind", "enum(line_infantry|void_breacher|mechanized_armor|siege_artillery|subterranean_sapper|exo_hazmat_ranger|gene_paladin)", true, "兵种标识"),
                  f("count_k", "u32(1..=5)", true, "征编批次数（每批抽调 1k 自由预备役；基因禁卫固定 1 批产出 100 名禁卫+900 归预备役）"),
              ],
              r#"{"type":"recruit_ground_regiment","planet_id":"pl_0","unit_kind":"gene_paladin","count_k":1}"#),
            c("embark_ground_forces", "lord", "military", "将星球常备陆战/跳帮分队登舰装载到停泊本国战舰（精确绑定原籍与兵种切片）",
              vec![
                  f("planet_id", "string", true, "驻防星球 ID"),
                  f("ship_id", "string", true, "目标战舰 ID"),
                  f("unit_kind", "string", true, "兵种标识"),
                  f("heads", "i64(>0)", true, "登舰人数（如基因禁卫 100、常规兵种 1000）"),
              ],
              r#"{"type":"embark_ground_forces","planet_id":"pl_0","ship_id":"ship_cruiser_1","unit_kind":"gene_paladin","heads":100}"#),
            c("launch_planetary_invasion", "lord", "military", "派遣轨道舰队搭载的陆战部队对敌对星球或野生阵营据点发动地表登陆入侵战役",
              vec![
                  f("planet_id", "string", true, "目标星球 ID"),
                  f("attacker_fleet_id", "string", true, "停泊在该星系的进攻舰队 ID"),
              ],
              r#"{"type":"launch_planetary_invasion","planet_id":"pl_enemy_1","attacker_fleet_id":"flt_1"}"#),
            // --- [wild-deep-space-factions] ---
            c("interact_wild_faction", "shared", "diplomacy", "与四大星海野生阵营执行特许互动（购置织星古图 / 雇佣突击 / 硅枢铸炉技贸与遗物供奉停战 / 铁牙转向贡金 / 发布清剿圣战）",
              vec![
                  f("faction_id", "enum(ironfang_holds|starweave_court|silicant_concord|inversewake_covenant)", true, "野生阵营 ID"),
                  f("action", "enum(trade_charts|hire_escort|relic_forge_exchange|relic_tribute_truce|redirect_tribute|declare_crusade)", true, "交互动作"),
                  f("target_polity_id", "string", false, "可选目标政权 ID（用于雇佣突击或铁牙转向贡金）"),
              ],
              r#"{"type":"interact_wild_faction","faction_id":"silicant_concord","action":"relic_forge_exchange","target_polity_id":null}"#),
            c("purge_rift_corruption", "lord", "governance", "在受裂隙熵蚀腐化的本国星球执行异端净化清扫（需腐化 > 0%）",
              vec![
                  f("planet_id", "string", true, "目标星球 ID"),
              ],
              r#"{"type":"purge_rift_corruption","planet_id":"pl_0"}"#),
            // --- [multideck-boarding-v2 & occupation] ---
            c("set_ship_boarding_doctrine", "lord", "military", "配置单舰或舰队的三维多甲板跳帮内外四维攻防方案（互斥指定 fleet_id 或 ship_id）",
              vec![
                  f("fleet_id", "string", false, "目标舰队 ID（与 ship_id 二选一）"),
                  f("ship_id", "string", false, "目标舰船 ID（与 fleet_id 二选一）"),
                  f("ext_offense", "enum(force_breach|suppress_and_dock)", true, "外部进攻方案"),
                  f("int_offense", "enum(spearhead_core|methodical_clear)", true, "内部进攻方案"),
                  f("ext_defense", "enum(point_defense_screen|escort_intercept)", true, "外部防守方案"),
                  f("int_defense", "enum(bulkhead_hold|counter_sortie)", true, "内部防守方案"),
              ],
              r#"{"type":"set_ship_boarding_doctrine","fleet_id":"flt_1","ship_id":null,"ext_offense":"suppress_and_dock","int_offense":"spearhead_core","ext_defense":"point_defense_screen","int_defense":"counter_sortie"}"#),
            c("request_boarding_support", "lord", "military", "向同星系及周边友军/盟军广播跳帮增援求救信标（绝不自动强征盟友）",
              vec![
                  f("campaign_id", "string", true, "跳帮战役 ID"),
                  f("target_ship_id", "string", true, "正在跳帮交战的目标舰船 ID"),
                  f("side", "enum(attack|defend)", true, "请求增援的阵营方向"),
                  f("desired_heads", "i64(>0)", true, "期望增援人数"),
                  f("expiry_day", "u64", true, "求救信标过期天数"),
              ],
              r#"{"type":"request_boarding_support","campaign_id":"bcmp_1","target_ship_id":"ship_enemy_1","side":"defend","desired_heads":2000,"expiry_day":400}"#),
            c("dispatch_boarding_wave", "lord", "military", "命令同星系外部友舰向正在进行的跳帮战役紧急投送进攻续波或反跳帮救援波次",
              vec![
                  f("campaign_id", "string", true, "跳帮战役 ID"),
                  f("target_ship_id", "string", true, "交战目标舰船 ID"),
                  f("source_fleet_id", "string", true, "同星系己方出发舰队 ID"),
                  f("source_ship_id", "string", false, "可选指定单艘出发舰船 ID"),
                  f("side", "enum(attack|defend)", true, "投送方向（进攻续波 / 反跳帮救援）"),
                  f("unit_kind", "string", false, "可选优先投送兵种标识"),
                  f("heads", "i64(>0)", true, "投送兵员人数"),
                  f("entry_face_idx", "u8", false, "可选指定外露破口/气闸面序号"),
              ],
              r#"{"type":"dispatch_boarding_wave","campaign_id":"bcmp_1","target_ship_id":"ship_enemy_1","source_fleet_id":"flt_2","source_ship_id":null,"side":"defend","unit_kind":"gene_paladin","heads":500,"entry_face_idx":null}"#),
            c("trigger_boarding_emergency", "lord", "military", "守方在跳帮战中执行紧急舱室处置（前线抽真空放气阀 / 锁死核心舱 / 启动 3 日可拆除自毁引信）",
              vec![
                  f("campaign_id", "string", true, "跳帮战役 ID"),
                  f("target_ship_id", "string", true, "被跳帮的本国舰船 ID"),
                  f("action", "enum(vent_frontline|seal_core|scuttle_charge)", true, "应急指令"),
                  f("deck_z", "i8", false, "可选指定执行甲板层"),
              ],
              r#"{"type":"trigger_boarding_emergency","campaign_id":"bcmp_1","target_ship_id":"ship_cap_1","action":"vent_frontline","deck_z":0}"#),
            c("set_boarding_mission_plan", "lord", "military", "设置或切换正在进行的跳帮战役进攻计划（夺舰强占 / 特种破袭炸完撤离 / 装药毁舰 / 牵制拖延锁船）",
              vec![
                  f("campaign_id", "string", true, "跳帮战役 ID"),
                  f("target_ship_id", "string", true, "目标敌舰 ID"),
                  f("mission_plan", "object(BoardingMissionPlan)", true, "跳帮任务计划"),
              ],
              r#"{"type":"set_boarding_mission_plan","campaign_id":"bcmp_1","target_ship_id":"ship_enemy_1","mission_plan":{"plan":"sabotage_special","target":"energy_pool"}}"#),
            c("infiltrate_ship_intel", "lord", "military", "投入间谍渗透经费摸清敌国战舰/蓝图家族的内部舱室结构与重武器布防（180 日同型冷却）",
              vec![
                  f("target_ship_id", "string", true, "目标敌国舰船 ID"),
                  f("deep_core_probe", "bool", false, "是否加价发动深核定向渗透（520 Cr vs 280 Cr）"),
              ],
              r#"{"type":"infiltrate_ship_intel","target_ship_id":"ship_enemy_1","deep_core_probe":true}"#),
            c("set_orbital_operation", "lord", "military", "在已掌握轨道制空权的敌星系切换轨道封锁或有限轰炸姿态（严密封锁 / 精准轰炸工事 / 重火力饱和压制）",
              vec![
                  f("system_id", "string", true, "已获轨道制空权的星系 ID"),
                  f("stance", "enum(blockade_only|selective_bombard|heavy_siege)", true, "轨道行动姿态"),
              ],
              r#"{"type":"set_orbital_operation","system_id":"sys_1","stance":"selective_bombard"}"#),
            c("launch_social_survey", "lord", "society", "派遣社会科学院调查团对国内星球或通商邻国进行田野调研，发掘自发涌现的社会思潮火种",
              vec![
                  f("target_kind", "enum(domestic_planet|foreign_trade_partner)", true, "调研对象类型"),
                  f("target_id", "string", true, "目标星球 ID 或通商邻国 ID"),
                  f("focus_strata", "array(string)", false, "重点访谈阶层（unskilled/literate/skilled/researcher）"),
                  f("budget_cr", "i64", true, "调研经费（Cr，20..=2000）"),
              ],
              r#"{"type":"launch_social_survey","target_kind":"domestic_planet","target_id":"pl_0","focus_strata":["unskilled","skilled"],"budget_cr":80}"#),
            c("register_practice_version", "lord", "society", "登记不可变社会实践版本（可附带具体条款修订，实现因果嫁接并自动规避旧试点污染）",
              vec![
                  f("base_practice_id", "string", true, "基础社会实践 ID（如 l2_night_school_craft）"),
                  f("amendments", "array(string)", false, "附加条款 ID 列表（如 employer_night_shift_stipend）"),
              ],
              r#"{"type":"register_practice_version","base_practice_id":"l2_night_school_craft","amendments":["employer_night_shift_stipend"]}"#),
            c("start_social_pilot", "lord", "society", "在指定星球开展社会实践实验试点（支持同星群组分层/跨星匹配双重差分/单星描述三档证据），产出四色诊断卡",
              vec![
                  f("version_id", "string", true, "不可变实践版本 ID"),
                  f("treatment_planet_id", "string", true, "实验组星球 ID"),
                  f("mode", "enum(within_planet_cohort_split|cross_planet_matched|single_planet_descriptive)", true, "实验设计档位"),
                  f("control_planet_id", "string", false, "跨星匹配对照组星球 ID"),
                  f("budget_cr", "i64", true, "托管实验经费（Cr）"),
                  f("months", "u8", true, "实验周期（3..=12 月）"),
              ],
              r#"{"type":"start_social_pilot","version_id":"l2_night_school_craft","treatment_planet_id":"pl_0","mode":"within_planet_cohort_split","budget_cr":150,"months":6}"#),
            c("cancel_social_pilot", "lord", "society", "中止进行中的社会试点并保留未拨付预算",
              vec![f("pilot_id", "string", true, "试点 ID")],
              r#"{"type":"cancel_social_pilot","pilot_id":"pilot_1"}"#),
            c("set_social_steering", "lord", "society", "通过物质土壤引导社会实践（催化/中立/压制/颁行 L4 政令/暂缓），支持全国/首都核心/边疆封地/单星范围",
              vec![
                  f("version_id", "string", true, "实践版本 ID"),
                  f("posture", "enum(catalyze|neutral|suppress|enact_decree|suspend)", true, "引导姿态"),
                  f("scope_kind", "enum(empire_wide|capital_core|periphery_fiefs|planet)", true, "作用范围"),
                  f("scope_planet_id", "string", false, "单星模式时的目标星球 ID"),
                  f("monthly_budget_cap_cr", "i64", true, "每月引导经费上限（Cr）"),
              ],
              r#"{"type":"set_social_steering","version_id":"l2_night_school_craft","posture":"catalyze","scope_kind":"empire_wide","monthly_budget_cap_cr":40}"#),
            c("set_civic_line_directive", "lord", "society", "调整星球轻工民生企业的典籍印务产线排产占比（严格切分产能，首都契约边疆受印务上限约束）",
              vec![
                  f("planet_id", "string", true, "目标运营星球 ID"),
                  f("cultural_media_share_bp", "u16", true, "典籍印务占比（0..=8000 bp）"),
              ],
              r#"{"type":"set_civic_line_directive","planet_id":"pl_0","cultural_media_share_bp":2500}"#),
            c("offer_capital_compact", "lord", "society", "发起凡尔赛式《首都特许与封地专营契约》：邀请贵族家族与行省总督按自利贴现 NPV 评估，以首都高附加值优先股分红换取边疆原料与血汗分工",
              vec![
                  f("monopoly_sectors", "array(FirmSector)", true, "首都专营行业列表"),
                  f("preferred_pool_cap_bp", "u16", true, "优先股分红池上限（<=4500 bp）"),
                  f("governor_rebate_bp", "u16", true, "总督原料外运回扣比例（<=2500 bp）"),
                  f("periphery_labor_attachment", "bool", true, "是否锁定边疆劳工迁徙"),
                  f("customs_ideology_quarantine", "bool", true, "是否对边疆实施典籍思潮隔离"),
                  f("invites", "array(CompactInviteSpec)", true, "邀请名单与股权/补贴报价"),
                  f("expiry_months", "u16", true, "契约有效期（24..=120 月）"),
              ],
              r#"{"type":"offer_capital_compact","monopoly_sectors":["hi_tech"],"preferred_pool_cap_bp":3000,"governor_rebate_bp":1200,"periphery_labor_attachment":true,"customs_ideology_quarantine":false,"invites":[{"beneficiary_kind":"noble_house","target_id":"house_1","residual_bp":1000,"priority_cap_bp":1000,"sweetener_cr":120}],"expiry_months":60}"#),
            c("terminate_capital_compact", "lord", "society", "提前解除生效中的首都特许契约并归还剩余权益份额",
              vec![f("compact_id", "string", true, "契约 ID")],
              r#"{"type":"terminate_capital_compact","compact_id":"compact_1"}"#),
            c("amend_council_charter", "lord", "society", "解构重组皇家商议厅宪章（行政中枢、内阁席位、议会结构、议长角色与分域权责矩阵），由组合自然涌现任意政体形态",
              vec![
                  f("charter", "object(CouncilCharter)", true, "完整商议厅宪章配置"),
                  f("force_override", "bool", false, "绕过旧宪章议会批准强行改制（高叛乱反制风险）"),
              ],
              r#"{"type":"amend_council_charter","charter":{"revision":1,"executive_source":"crown","minister_seats":[],"chambers":[],"speaker_role":"crown","authority_rules":[]},"force_override":false}"#),
            c("appoint_council_seat", "lord", "society", "任命皇家商议厅大臣席位、神殿教宗（或宣称朕即活神）以及桂冠荣誉殿堂名人（或《大独裁者》式朕亲自兼任）",
              vec![
                  f("seat_kind", "enum(minister|prelate|laureate)", true, "任命殿堂类别"),
                  f("seat_id", "string", true, "席位 ID（大臣 seat_id / prelate / grand_philosopher|laureate_of_letters|chief_savant|master_artisan）"),
                  f("holder_kind", "enum(noble_house|governor|notable|crown|machine_node|vacant)", true, "任职主体类型"),
                  f("holder_id", "string", false, "具体人选 ID（crown/vacant 可省略）"),
              ],
              r#"{"type":"appoint_council_seat","seat_kind":"laureate","seat_id":"grand_philosopher","holder_kind":"crown"}"#),
            c("set_contingency_rule", "lord", "society", "配置独裁/集权制下的常备物资短缺应急处置规则（零弹窗自动托底，降低并发通道占用）",
              vec![
                  f("rule_index", "u8", true, "应急规则槽位（0..=5）"),
                  f("commodity_id", "string", true, "监控商品 ID（如 food/energy/machinery）"),
                  f("threshold_shortage_bp", "u16", true, "触发短缺阈值（bp）"),
                  f("max_monthly_spend_cr", "i64", true, "单月自动托底支出上限（Cr）"),
                  f("enabled", "bool", true, "是否启用"),
              ],
              r#"{"type":"set_contingency_rule","rule_index":0,"commodity_id":"food","threshold_shortage_bp":1500,"max_monthly_spend_cr":100,"enabled":true}"#),
            c("set_cultural_vision", "lord", "society", "设定帝国主体文明愿景目标画像（作为文明落差对照基准）",
              vec![f("target_profile", "object(map<string,u16>)", true, "各文化行为维度目标值（0..=10000）")],
              r#"{"type":"set_cultural_vision","target_profile":{"novelty_openness":7500,"stranger_trust":6500}}"#),
            c("set_social_research_plan", "lord", "society", "配置社会科研院五大学科月度经费并指定主攻组织方法",
              vec![
                  f("discipline_budgets", "object(map<string,i64>)", true, "五大学科月度预算（psychology/sociology/economics/education/political_science）"),
                  f("active_method_id", "string", false, "当前主攻组织方法 ID"),
              ],
              r#"{"type":"set_social_research_plan","discipline_budgets":{"psychology":25,"education":25,"sociology":15,"economics":15,"political_science":10},"active_method_id":"blind_merit_screen"}"#),
            c("launch_competing_study", "lord", "society", "立项多学派平行社会实证研究（同星分层分组对照，附保守置信区间）",
              vec![
                  f("topic_id", "string", true, "研究课题 ID（如 research_talent_pipeline）"),
                  f("school_ids", "array(string)", false, "参与对照的学派 ID 列表（空则全选）"),
                  f("budget_cr", "i64", true, "总研究经费（Cr）"),
                  f("months", "u8", true, "实验周期（12..=60 月）"),
                  f("idempotency_key", "string", false, "幂等防重放键"),
              ],
              r#"{"type":"launch_competing_study","topic_id":"research_talent_pipeline","school_ids":["school_a_salary","school_d_autonomy"],"budget_cr":180,"months":24,"idempotency_key":"study_1"}"#),
            c("cancel_social_study", "lord", "society", "撤回进行中的社会实证对照实验并按剩余周期退回预算",
              vec![f("study_id", "string", true, "实验 ID")],
              r#"{"type":"cancel_social_study","study_id":"study_1"}"#),
            c("save_institution_blueprint", "lord", "society", "在制度蓝图台保存九维制度设计与有序方法有向图（按规范操作图哈希标识版本）",
              vec![
                  f("domain", "string", true, "制度业务域（research_and_talent / resource_consortium / corporate_governance / military_organization / fiscal_and_administration）"),
                  f("name_zh", "string", true, "蓝图名称"),
                  f("axes", "object(TypedInstitutionAxes9)", true, "九维结构化制度配置"),
                  f("method_dag", "object(MethodDag)", false, "已挂载的组织方法有向图"),
                  f("idempotency_key", "string", false, "幂等键"),
              ],
              r#"{"type":"save_institution_blueprint","domain":"research_and_talent","name_zh":"盲审自治科研院方案","axes":{"ownership":{"primary":"state_owned","primary_weight_bp":10000},"distribution":{"primary":"profit_share","primary_weight_bp":10000},"incentives":{"primary":"autonomy_grant","primary_weight_bp":10000},"decision_making":{"primary":"peer_vote","primary_weight_bp":10000},"risk_bearing":{"primary":"enterprise","primary_weight_bp":10000},"talent_selection":{"primary":"merit_track","primary_weight_bp":10000},"information_flow":{"primary":"open_public","primary_weight_bp":10000},"org_structure":{"primary":"autonomous_labs","primary_weight_bp":10000},"liability":{"primary":"limited_liability","primary_weight_bp":10000}},"method_dag":{"nodes":[],"edges":[]}}"#),
            c("start_institution_pilot", "lord", "society", "在指定行星启动带敞口预扣封顶的制度试点以积累各环节执行成熟度",
              vec![
                  f("blueprint_version_id", "string", true, "制度蓝图规范版本 ID"),
                  f("planet_id", "string", true, "试点行星 ID"),
                  f("months", "u8", true, "试点周期（6..=60 月）"),
                  f("authorized_exposure_cap_cr", "i64", true, "最大授权财政敞口上限（Cr）"),
                  f("idempotency_key", "string", false, "幂等键"),
              ],
              r#"{"type":"start_institution_pilot","blueprint_version_id":"inst_research_and_talent_0000000001","planet_id":"pl_0","months":12,"authorized_exposure_cap_cr":300,"idempotency_key":"pilot_1"}"#),
            c("cancel_institution_pilot", "lord", "society", "提前终止制度试点并释放未动用敞口",
              vec![f("pilot_id", "string", true, "制度试点运行 ID")],
              r#"{"type":"cancel_institution_pilot","pilot_id":"inst_pilot_1"}"#),
            c("submit_institution_for_enactment", "lord", "society", "锁定精确蓝图版本与适用范围正式颁布制度方案",
              vec![
                  f("blueprint_version_id", "string", true, "制度蓝图规范版本 ID"),
                  f("scope_kind", "enum(empire_wide|capital_core|periphery_fiefs|planet)", true, "生效范围"),
                  f("scope_planet_id", "string", false, "单星生效时的行星 ID"),
                  f("rules_rev", "u32", false, "锁定规则版本号（0 表示不检）"),
                  f("idempotency_key", "string", false, "幂等键"),
              ],
              r#"{"type":"submit_institution_for_enactment","blueprint_version_id":"inst_research_and_talent_0000000001","scope_kind":"empire_wide","rules_rev":0,"idempotency_key":"enact_1"}"#),
            c("retire_institution", "lord", "society", "废止现行生效中的某项制度方案",
              vec![f("institution_id", "string", true, "制度运行 ID")],
              r#"{"type":"retire_institution","institution_id":"inst_law_1"}"#),
            c("proclaim_ascension", "lord", "society", "在飞升星途满足三层共振、物质承载与持续月数条件后，正式宣告开启该文明飞升相变",
              vec![f("route_id", "enum(silicon_forge|bio_evolution|noosphere_resonance|cosmopolitan_ark)", true, "就绪的飞升星途 ID")],
              r#"{"type":"proclaim_ascension","route_id":"silicon_forge"}"#),
            c("set_force_doctrine", "lord", "military", "切换五档建军质量路线（大众守土/合成均衡/精兵超凡）与偏好的陆军渐进演化路线",
              vec![
                  f("posture", "enum(mass_levy|balanced_arms|elite_spearhead)", true, "建军质量倾向"),
                  f("preferred_route", "enum(gene_splicing|silicon_singularity|noosphere_resonance|mortal_sovereign)", false, "偏好演化路线"),
              ],
              r#"{"type":"set_force_doctrine","posture":"elite_spearhead","preferred_route":"silicon_singularity"}"#),
            c("start_vanguard_recruit", "lord", "military", "排入国家冠军（名人堂唯一席位，支持皇帝亲身自我改造）或星际战士（无硬人数上限，按战舰级递涨造价与月维护自然约束）的定时托管遴选/觉醒工单",
              vec![
                  f("planet_id", "string", true, "遴选星球 ID（皇帝自我改造须在首都执行）"),
                  f("is_apex", "bool", false, "true=觉醒名人堂唯一国家冠军，false=遴选星际战士"),
                  f("is_monarch_self", "bool", false, "仅 is_apex=true 时有效：true=皇帝亲身砸重金自我改造并亲任冠军（出征离京期间所有直辖领将锁定无法操控）"),
                  f("route_kind", "string", false, "路线（留空自动沿用当前已解锁路线；禁止跨未解锁飞升路线征募）"),
                  f("custom_name", "string", false, "自定义战神/战士名号"),
              ],
              r#"{"type":"start_vanguard_recruit","planet_id":"pl_0","is_apex":false,"is_monarch_self":false,"route_kind":"mortal_sovereign","custom_name":"铁卫一号"}"#),
            c("cancel_vanguard_recruit", "lord", "military", "取消进行中的战神或星际战士试炼工单并全额守恒退还剩余托管资金与兵源",
              vec![f("job_id", "string", true, "试炼工单 ID")],
              r#"{"type":"cancel_vanguard_recruit","job_id":"vwarr_1"}"#),
            c("start_wargear_forge_or_rd", "shared", "military", "由领主军械库或母国巨企排入单兵战甲六槽部件的迭代试制研发或实体锻造工单",
              vec![
                  f("part_id", "string", true, "单兵战甲部件目录 ID"),
                  f("is_rd_prototype", "bool", false, "true=迭代研发提升品质，false=锻造实体装备入库"),
              ],
              r#"{"type":"start_wargear_forge_or_rd","part_id":"wg_carapace_mk1","is_rd_prototype":false}"#),
            c("cancel_wargear_job", "shared", "military", "取消进行中的单兵战甲研发或锻造工单并按剩余工期公平退还托管资金",
              vec![f("job_id", "string", true, "单兵战甲工单 ID")],
              r#"{"type":"cancel_wargear_job","job_id":"wgfg_1"}"#),
            c("start_vanguard_equip_refit", "lord", "military", "为指定战神或星际战士排入六槽位战斗部件换装调试工单（自动计算光年送件与军械库调试工期）",
              vec![
                  f("warrior_id", "string", true, "战神或星际战士 ID"),
                  f("slot_items", "object(map<slot,item_id|null>)", true, "六槽位装备件映射"),
              ],
              r#"{"type":"start_vanguard_equip_refit","warrior_id":"swar_1","slot_items":{"armor_shell":"wgit_1"}}"#),
            c("cancel_vanguard_refit", "lord", "military", "取消进行中的战神或星际战士六槽换装工单",
              vec![f("job_id", "string", true, "换装工单 ID")],
              r#"{"type":"cancel_vanguard_refit","job_id":"wgrf_1"}"#),
            c("embark_vanguard_warrior", "lord", "military", "将单名战神或星际战士拖拽登舰或下舰驻防星球（轻装极速跳帮，可乘高速护卫舰直插敌后）",
              vec![
                  f("warrior_id", "string", true, "战神或星际战士 ID"),
                  f("ship_id", "string", false, "目标同星系战舰 ID（留空表示下舰驻防）"),
              ],
              r#"{"type":"embark_vanguard_warrior","warrior_id":"swar_1","ship_id":"ship_1"}"#),
            c("customize_vanguard_warrior", "lord", "military", "为单名战神或星际战士修改名号并赐予专属个人称号/封号",
              vec![
                  f("warrior_id", "string", true, "战神或星际战士 ID"),
                  f("custom_name", "string", false, "新名号"),
                  f("honorific_title", "string", false, "赐予的专属称号（如「破星之刃」）"),
              ],
              r#"{"type":"customize_vanguard_warrior","warrior_id":"swar_1","custom_name":"凯恩","honorific_title":"破星之刃"}"#),
            c("start_vanguard_revival", "lord", "military", "投入重金启动陨落战神或星际战士的复活抢救工单（按基础科学代际与核心完好度计算真实成功率，带失败风险）",
              vec![
                  f("warrior_id", "string", true, "陨落战神或星际战士 ID"),
                  f("deluxe_protocol", "bool", false, "true=圣匣高配抢救（代价更高、成功率更高），false=标准复活"),
              ],
              r#"{"type":"start_vanguard_revival","warrior_id":"swar_1","deluxe_protocol":true}"#),
            c("cancel_vanguard_revival", "lord", "military", "中止进行中的战神或星际战士复活工单并退回剩余托管资金",
              vec![f("job_id", "string", true, "复活工单 ID")],
              r#"{"type":"cancel_vanguard_revival","job_id":"vrev_1"}"#),
            c("consolidate_strike_fleets", "lord", "military", "一键将零散皇家战舰归拢编组为 1~3 支精锐主力远征舰队，减少多线操作负担",
              vec![],
              r#"{"type":"consolidate_strike_fleets"}"#),
            c("cancel_system_claim", "lord", "map", "取消在途星系前哨宣称工单并按剩余工期退还托管金",
              vec![f("system_id", "string", true, "星系 ID")],
              r#"{"type":"cancel_system_claim","system_id":"sys_1"}"#),
            c("cancel_colonization", "lord", "map", "中止建设中的行星殖民并全额召回拓荒公民与未耗托管金",
              vec![f("planet_id", "string", true, "殖民中行星 ID")],
              r#"{"type":"cancel_colonization","planet_id":"pl_1"}"#),
            c("cancel_demobilization", "lord", "military", "紧急中止进行中的海军预备役复员批次，全员召回现役预备役池",
              vec![f("planet_id", "string", true, "行星 ID"), f("cohort_id", "string", true, "复员批次 ID")],
              r#"{"type":"cancel_demobilization","planet_id":"pl_0","cohort_id":"demob_1"}"#),
            c("cancel_science_probe", "corp", "rd", "中止进行中的分阶段物理科学探针，保留已回传阶段数据并按剩余工期退费",
              vec![f("probe_id", "string", true, "探针工单 ID")],
              r#"{"type":"cancel_science_probe","probe_id":"prb_1"}"#),
            c("cancel_naval_overhaul", "shared", "military", "取消在途干船坞军舰大修工单并按剩余工期退还托管金",
              vec![f("job_id", "string", true, "大修工单 ID")],
              r#"{"type":"cancel_naval_overhaul","job_id":"ovh_1"}"#),
            c("cancel_ship_refit", "shared", "military", "取消在途舰舱内饰重装工单并按剩余工期退还托管金",
              vec![f("job_id", "string", true, "重装工单 ID")],
              r#"{"type":"cancel_ship_refit","job_id":"rft_1"}"#),
            c("cancel_imperial_dispatch", "shared", "governance", "撤回在途星际政务/审计/谍报/逆向/净化派遣并按剩余工期退费",
              vec![f("dispatch_id", "string", true, "派遣工单 ID")],
              r#"{"type":"cancel_imperial_dispatch","dispatch_id":"dsp_1"}"#),
            c("cancel_logistics_convoy", "corp", "logistics", "召回在途企业星际物流船队并将货物与货船退回出发星港",
              vec![f("convoy_id", "string", true, "物流船队 ID")],
              r#"{"type":"cancel_logistics_convoy","convoy_id":"cvy_1"}"#),
            c("cancel_procurement_contract", "lord", "contracts", "违约解除未履约的帝国军购合同，退还未交付托管款并清理待建船台队列",
              vec![f("contract_id", "string", true, "军购合同 ID")],
              r#"{"type":"cancel_procurement_contract","contract_id":"ctr_1"}"#),
            c("cancel_institution_rollout", "lord", "society", "紧急中止进行中的跨星社会制度推行并恢复原制度",
              vec![f("runtime_id", "string", true, "制度运行实例 ID")],
              r#"{"type":"cancel_institution_rollout","runtime_id":"inst_law_1"}"#),
            c("custom_action", "shared", "ux_custom", "零重编译动态脚本指令通用信封（配合 data/v2/commands/custom_commands.json 与 scripts/v2/commands/custom_actions.lua 热生效）",
              vec![
                  f("action_id", "string", true, "动态命令标识符"),
                  f("params", "object", false, "动态命令键值参数表"),
              ],
              r#"{"type":"custom_action","action_id":"set_seat_custom_note","params":{"tag":"focus","value":"anti_swarm"}}"#),
        ]
    }

    /// Dynamic command schema catalog combining built-in commands with zero-recompile
    /// custom commands declared in `data/v2/commands/custom_commands.json`!
    pub fn schema_catalog_with_data(
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> Vec<CommandSchemaSpec> {
        let mut out = Self::schema_catalog();
        for (cmd_id, def) in &data.custom_commands.commands {
            if out.iter().any(|c| &c.command == cmd_id) {
                continue;
            }
            let fields = def
                .fields
                .iter()
                .map(|fd| CommandFieldSpec {
                    name: fd.name.clone(),
                    ty: fd.ty.clone(),
                    required: fd.required,
                    desc: fd.desc.clone(),
                })
                .collect();
            let example_json = if def.example_json.trim().is_empty() {
                serde_json::json!({
                    "type": "custom_action",
                    "action_id": cmd_id,
                    "params": {},
                })
                .to_string()
            } else {
                def.example_json.clone()
            };
            out.push(CommandSchemaSpec {
                command: cmd_id.clone(),
                seat: def.seat.clone(),
                category: def.category.clone(),
                summary: def.summary.clone(),
                fields,
                example_json,
            });
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandFieldSpec {
    pub name: String,
    pub ty: String,
    pub required: bool,
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandSchemaSpec {
    pub command: String,
    pub seat: String,
    pub category: String,
    pub summary: String,
    pub fields: Vec<CommandFieldSpec>,
    pub example_json: String,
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

/// Authoritative Rust-persisted Space Lord guided tutorial progress & seat custom state.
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
    /// Persistent dynamic key-value store written by zero-recompile `CustomAction` scripts (`scope -> key -> value`).
    #[serde(default)]
    pub custom_state: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
}

// ============================= WorldV2 Root =============================

/// Dual-seat monthly narrative brief emitted inside `step_day_v2` at monthly boundaries
/// and drained by `RoomActor` for role-scoped WebSocket delivery (ZERO duplicate `sc-server` Lua!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonthlyNarrativeBrief {
    pub id: String,
    pub title: String,
    pub effect_tag: String,
    pub lord_msg: String,
    pub corp_msg: String,
}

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
    /// Strictly external human/CLI/System command sequence (NEVER bumped by internal AI ticks!).
    pub last_applied_seq: u64,
    /// Strictly internal simulation AI command sequence (cleanly separated from `v2_cmd_log`!).
    #[serde(default)]
    pub internal_sim_seq: u64,
    /// Immutable room cosmic genesis identifier (NEVER changed by `lua-reload`!).
    #[serde(default)]
    pub cosmos_genesis_id: String,
    /// Server-side hidden procedural cosmic law truth (persisted in SQLite, NEVER serialized into `SeatView`!).
    #[serde(default)]
    pub cosmic_truth: Option<super::policy_host::CosmicLawTruth>,
    /// Monotonic cosmic/formula law epoch for Contract-3 frozen asset provenance (`spec_revision, law_epoch`).
    #[serde(default)]
    pub law_epoch: u32,
    /// Active Layer-1/2 data+script SHA-256 bundle hash.
    #[serde(default)]
    pub bundle_hash: String,
    /// Monotonic hot-reload epoch counter for this room.
    #[serde(default)]
    pub script_epoch: u64,
    /// Last fired monthly narrative event ID (persisted in WorldV2 for save/load/replay parity!).
    #[serde(default)]
    pub last_monthly_event_id: Option<String>,
    /// Dual-seat narrative briefs emitted during the latest monthly boundary (drained by RoomActor).
    #[serde(default)]
    pub pending_monthly_narrative_briefs: Vec<MonthlyNarrativeBrief>,
    pub game_over_reason: Option<String>,
    pub daily_lua_calls: u64,
    pub total_months_settled: u32,
    #[serde(default)]
    pub lord_tutorial: LordTutorialState,
    #[serde(default)]
    pub survey_agencies: BTreeMap<PolityId, SurveyAgencyState>,
    // --- [lord-social-science] Living 4-Layer Ideology, Academy, Compact & Composable Council ---
    #[serde(default)]
    pub society: super::society::SocietyBook,
    /// Controlled non-defaultable runtime handle to compiled Layer-1 JSON truth (Fail-Closed!).
    #[serde(skip)]
    pub runtime_data: Option<std::sync::Arc<sc_v2_data::types::CompiledV2Data>>,
    /// Controlled non-defaultable runtime handle to batch-baked L2-resident LUTs (Fail-Closed!).
    #[serde(skip)]
    pub runtime_luts: Option<std::sync::Arc<sc_v2_data::ops::lut::BakedLutBank>>,
}

// --- [prototype-pitch-ai] Convenience accessors on WorldV2 ---
impl WorldV2 {
    /// Bind compiled Layer-1 data truth and batch-baked LUT bank (required before simulation!).
    pub fn bind_runtime(
        &mut self,
        data: std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
        luts: std::sync::Arc<sc_v2_data::ops::lut::BakedLutBank>,
    ) {
        if self.bundle_hash.is_empty() {
            self.bundle_hash = data.bundle_hash.clone();
        }
        self.runtime_data = Some(data);
        self.runtime_luts = Some(luts);
        if !crate::v2::policy_host::is_in_daily_sim_phase()
            && self.corps.values().any(|c| {
                c.science.components.values().any(|d| {
                    matches!(d.stage, ComponentDevStage::BenchTesting { .. })
                        && !c.science.staged_bench_outcomes.contains_key(&d.id)
                })
            })
        {
            crate::v2::corp_science::refresh_pending_bench_outcomes_for_world(self);
        }
    }

    /// Bind embedded official base data + pre-baked LUTs (used by `new_world_v2` & test fixtures).
    pub fn bind_official_base(&mut self) {
        let data = sc_v2_data::types::CompiledV2Data::official_base();
        let luts = super::policy_host::official_base_luts();
        self.bind_runtime(data, luts);
    }

    /// Verify persisted `bundle_hash` (if non-empty) and bind `data` + `luts` after deserialization.
    pub fn into_bound_world(
        mut self,
        data: std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
        luts: std::sync::Arc<sc_v2_data::ops::lut::BakedLutBank>,
        allow_legacy_unbound_hash: bool,
    ) -> Result<Self, String> {
        if !self.bundle_hash.is_empty() && self.bundle_hash != data.bundle_hash {
            return Err(format!(
                "WorldV2 bundle_hash mismatch: world={} vs runtime={}",
                self.bundle_hash, data.bundle_hash
            ));
        }
        if self.bundle_hash.is_empty() && !allow_legacy_unbound_hash {
            return Err("WorldV2 missing bundle_hash on strict load".to_string());
        }
        self.bundle_hash = data.bundle_hash.clone();
        self.runtime_data = Some(data);
        self.runtime_luts = Some(luts);
        if !crate::v2::policy_host::is_in_daily_sim_phase()
            && self.corps.values().any(|c| {
                c.science.components.values().any(|d| {
                    matches!(d.stage, ComponentDevStage::BenchTesting { .. })
                        && !c.science.staged_bench_outcomes.contains_key(&d.id)
                })
            })
        {
            crate::v2::corp_science::refresh_pending_bench_outcomes_for_world(&mut self);
        }
        Ok(self)
    }

    #[inline]
    pub fn is_runtime_bound(&self) -> bool {
        self.runtime_data.is_some() && self.runtime_luts.is_some()
    }

    /// Fail-Closed accessor for compiled Layer-1 data truth (panics if never bound!).
    #[inline]
    pub fn data(&self) -> &sc_v2_data::types::CompiledV2Data {
        self.runtime_data
            .as_deref()
            .expect("WorldV2.runtime_data is unbound — construct via new_world_v2 or into_bound_world!")
    }

    /// Cheap `Arc` clone of compiled Layer-1 data bundle (for bundle-hash-keyed Lua policy evaluation).
    #[inline]
    pub fn data_arc(&self) -> std::sync::Arc<sc_v2_data::types::CompiledV2Data> {
        self.runtime_data
            .as_ref()
            .expect("WorldV2.runtime_data is unbound — construct via new_world_v2 or into_bound_world!")
            .clone()
    }

    /// Fail-Closed accessor for batch-baked daily LUTs (panics if never bound!).
    #[inline]
    pub fn luts(&self) -> &sc_v2_data::ops::lut::BakedLutBank {
        self.runtime_luts
            .as_deref()
            .expect("WorldV2.runtime_luts is unbound — construct via new_world_v2 or into_bound_world!")
    }

    #[inline]
    pub fn try_luts(&self) -> Option<&sc_v2_data::ops::lut::BakedLutBank> {
        self.runtime_luts.as_deref()
    }
    #[inline]
    pub fn pitch_book(&self) -> &super::ship_pitch::PitchBook {
        &self.contracts.pitch_book
    }

    #[inline]
    pub fn pitch_book_mut(&mut self) -> &mut super::ship_pitch::PitchBook {
        &mut self.contracts.pitch_book
    }

    // --- [p4b-regional-yards] ---
    #[inline]
    pub fn regional_shipyards(&self) -> &super::regional_shipyards::RegionalShipyardsBook {
        &self.contracts.regional_shipyards
    }

    #[inline]
    pub fn regional_shipyards_mut(
        &mut self,
    ) -> &mut super::regional_shipyards::RegionalShipyardsBook {
        &mut self.contracts.regional_shipyards
    }

    // --- [p5a-swarm-multicorp] ---
    /// Resolve the sovereign Chartered Shipyard MegaCorp hosted in `polity_id`.
    pub fn host_corp_id_for_polity(&self, polity_id: &str) -> Option<CorpId> {
        if polity_id == self.player_polity_id && self.corps.contains_key(&self.player_corp_id) {
            return Some(self.player_corp_id.clone());
        }
        self.corps
            .values()
            .find(|c| c.host_polity_id == polity_id)
            .map(|c| c.id.clone())
    }

    #[inline]
    pub fn custom_state(&self) -> &BTreeMap<String, BTreeMap<String, serde_json::Value>> {
        &self.lord_tutorial.custom_state
    }

    #[inline]
    pub fn custom_state_mut(
        &mut self,
    ) -> &mut BTreeMap<String, BTreeMap<String, serde_json::Value>> {
        &mut self.lord_tutorial.custom_state
    }
}

// --- [lego-ship-architect] String-keyed u8 map serde for internally-tagged SeatCommand ---
pub mod u8_str_key_map {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    pub fn serialize<S, V>(map: &BTreeMap<u8, V>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        let str_map: BTreeMap<String, &V> = map.iter().map(|(k, v)| (k.to_string(), v)).collect();
        str_map.serialize(serializer)
    }

    pub fn deserialize<'de, D, V>(deserializer: D) -> Result<BTreeMap<u8, V>, D::Error>
    where
        D: Deserializer<'de>,
        V: Deserialize<'de>,
    {
        let str_map = BTreeMap::<String, V>::deserialize(deserializer)?;
        let mut out = BTreeMap::new();
        for (k, v) in str_map {
            let idx = k.trim().parse::<u8>().map_err(|e| {
                serde::de::Error::custom(format!("invalid u8 cell index '{k}': {e}"))
            })?;
            out.insert(idx, v);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod schema_tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Exhaustive compile-time guard: adding a new `SeatCommand` variant MUST be added here
    /// and to `SeatCommand::schema_catalog()`, guaranteeing Web UI and headless CLI never drift.
    fn all_non_system_command_names() -> BTreeSet<&'static str> {
        let samples: Vec<SeatCommand> = vec![
            SeatCommand::SetPollTaxTier { tier: PollTaxTier::Medium },
            SeatCommand::ToggleConsumptionTax { resource_id: "food".into(), enabled: true },
            SeatCommand::SetResourceTariff {
                resource_id: "minerals".into(),
                import_policy: TariffPolicy::Balanced,
                export_policy: TariffPolicy::Balanced,
            },
            SeatCommand::SetCommodityTariffFine {
                resource_id: "rare_gas".into(),
                import_bp: 1000,
                export_bp: 1000,
                import_embargo: false,
                export_embargo: false,
            },
            SeatCommand::SetPlanetTax {
                planet_id: "pl_0".into(),
                use_empire_default: true,
                poll_tax_tier: PollTaxTier::Medium,
                industry_tax_bp: 1500,
                consumption_tax_goods: BTreeSet::new(),
            },
            SeatCommand::BuildPlanetDistrict {
                planet_id: "pl_0".into(),
                district: PlanetDistrictKind::Mining,
            },
            SeatCommand::BuildPlanetBuilding {
                planet_id: "pl_0".into(),
                building: PlanetBuildingKind::GasHarvester,
            },
            SeatCommand::DemolishPlanetStructure {
                planet_id: "pl_0".into(),
                target: PlanetBuildTarget::District {
                    district: PlanetDistrictKind::Mining,
                },
            },
            SeatCommand::SetPlanetDevFocus {
                planet_id: "pl_0".into(),
                focus: PlanetDevFocus::Balanced,
            },
            SeatCommand::InvestPlanet {
                planet_id: "pl_0".into(),
                amount: Milli::from_int(100),
            },
            SeatCommand::SetSectorTax {
                sector: FirmSector::HeavyAlloy,
                tax_bp: 1000,
                planet_id: None,
            },
            SeatCommand::SetCityConsumptionTax {
                tax_bp: 1200,
                planet_id: None,
            },
            SeatCommand::SubsidizeFirm {
                planet_id: "pl_0".into(),
                sector: FirmSector::HeavyAlloy,
                amount: Milli::from_int(300),
            },
            SeatCommand::SubsidizePlayerCorp {
                amount: Milli::from_int(500),
            },
            SeatCommand::BuildImperialProject {
                planet_id: "pl_0".into(),
                project: ImperialProjectKind::OrbitalTradeHub,
            },
            SeatCommand::StartEmpireWonder {
                wonder: EmpireWonderKind::ImperialPalace,
            },
            SeatCommand::SetLocalIndustryPolicy {
                planet_id: "pl_0".into(),
                import_barrier_bp: 800,
                local_preference_bp: 2500,
                enable_anti_takeover: true,
                protected_sector: Some(FirmSector::HeavyAlloy),
            },
            SeatCommand::SetPlanetRouting {
                planet_id: "pl_0".into(),
                depot_system_id: "sys_0".into(),
                store_depot_bp: 2000,
                sell_domestic_bp: 6000,
                export_intl_bp: 2000,
            },
            SeatCommand::SetRdSubsidy { monthly_amount: Milli::from_int(100) },
            SeatCommand::SetCorpTaxRate { new_tax_bp: 2000 },
            SeatCommand::EnfeoffNoble {
                planet_id: "pl_1".into(),
                house_name: "Test".into(),
                due_bp: 3500,
                seed_grant: Milli::from_int(500),
            },
            SeatCommand::AppointGovernor {
                planet_id: "pl_1".into(),
                candidate_id: "char_1".into(),
                local_retention_bp: Some(3_500),
            },
            SeatCommand::SetGovernorRetention {
                planet_id: "pl_1".into(),
                local_retention_bp: 4_500,
            },
            SeatCommand::DismissGovernor { planet_id: "pl_1".into() },
            SeatCommand::AuditPlanet {
                planet_id: "pl_1".into(),
                budget: Milli::from_int(150),
            },
            SeatCommand::PurgeGovernor { planet_id: "pl_1".into() },
            SeatCommand::AppeaseHouse {
                house_id: "h_1".into(),
                gift: Milli::from_int(200),
            },
            SeatCommand::RevokeHouse { house_id: "h_1".into() },
            SeatCommand::SurveySystem {
                system_id: "sys_1".into(),
                budget_tier: Some("standard".into()),
                extra_funding: None,
            },
            SeatCommand::SettleSystem {
                system_id: "sys_1".into(),
                mode: "direct_rule".into(),
                planet_id: Some("pl_1".into()),
                candidate_id: None,
                local_retention_bp: None,
                house_id: None,
                house_name: None,
                due_bp: None,
            },
            SeatCommand::ClaimSystem { system_id: "sys_1".into() },
            SeatCommand::ColonizePlanet { planet_id: "pl_1".into() },
            SeatCommand::UpdateLordTutorial {
                active: Some(false),
                skipped: Some(true),
                mark_court_visited: false,
                claim_reward: false,
            },
            SeatCommand::CancelPlanetConstruction { planet_id: "planet_id_1".into(), job_id: "job_id_1".into() },
            SeatCommand::CancelEmpireWonder { wonder: EmpireWonderKind::ImperialPalace },
            SeatCommand::CancelSurveyExpedition { system_id: "system_id_1".into() },
            SeatCommand::CancelRfq { contract_id: "contract_id_1".into() },
            SeatCommand::CancelGroundTraining { planet_id: "planet_id_1".into(), job_id: "job_id_1".into() },
            SeatCommand::CancelSocialSurvey { survey_id: "survey_id_1".into() },
            SeatCommand::CancelCorpInfraBuild { job_id: "job_id_1".into() },
            SeatCommand::WithdrawRfqQuote { contract_id: "contract_id_1".into() },
            SeatCommand::CancelComponentBenchTest { component_id: "component_id_1".into() },
            SeatCommand::PublishRfq {
                title: "Test".into(),
                spec: RfqSpec {
                    hull_class: HullClass::Corvette,
                    quantity: 1,
                    min_armor_milli: 1000,
                    min_firepower_milli: 1000,
                    min_delta_v_milli: 1000,
                    max_crew_nominal: 60,
                    deadline_day: 90,
                    price_cap_per_ship: Milli::from_int(800),
                },
            },
            SeatCommand::AwardRfq { contract_id: "c_1".into(), to_corp: true },
            SeatCommand::IssueRequisition { contract_id: "c_1".into() },
            SeatCommand::ResolveReceivership { branch: 1 },
            SeatCommand::ListConcessionAuction {
                deposit_id: "dep_1".into(),
                term_months: 36,
                min_upfront: Milli::from_int(300),
                royalty_bp: 1500,
            },
            SeatCommand::DraftAndTrainCrew { planet_id: "pl_0".into(), persons: 100 },
            SeatCommand::DemobilizeCrew { planet_id: "pl_0".into(), persons: 50 },
            SeatCommand::AssignShipCrew { ship_id: "s_1".into(), crew_count: 40 },
            SeatCommand::MoveFleet { fleet_id: "f_1".into(), destination: "sys_1".into() },
            SeatCommand::SetFleetDoctrine {
                fleet_id: "f_1".into(),
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 3000,
            },
            SeatCommand::SetDiplomacy {
                target_polity: "empire_1".into(),
                action: "trade_pact".into(),
            },
            SeatCommand::SetWarGoal {
                target_polity: "empire_1".into(),
                goal: WarGoal::Annex,
            },
            SeatCommand::SetEconomicPolicy { mode: "peace".into(), rates: None, security: Milli::ZERO, defense_credit: false },
            SeatCommand::SetPayrollPlan { tax_bp: 500, monthly_offer: Milli::from_int(100) },
            SeatCommand::IssueWarBond { amount: Milli::from_int(500) },
            SeatCommand::BuildDemonstrator {blueprint_id:"bp_1".into()},
            SeatCommand::ShowcaseBlueprint {blueprint_id:"bp_1".into(),audience:"lord".into(),price:Milli::from_int(1200),lead_days:90},
            SeatCommand::SaveBlueprint {
                name: "Test".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 1,
                process_id: "proc_standard".into(),
                slots: None,
            },
            SeatCommand::SubmitRfqQuote {
                contract_id: "c_1".into(),
                blueprint_id: "bp_1".into(),
                unit_price: Milli::from_int(600),
            },
            SeatCommand::StartShipBuild {
                blueprint_id: "bp_1".into(),
                contract_id: None,
                lot_id: None,
                house_deal_id: None,
                deployment_mode: None,
                hull_custom_name: None,
                procurement_channel: None,
                max_quote_total: None,
                expected_quote_hash: None,
            },
            SeatCommand::CancelShipBuild { job_id: "job_1".into() },
            // --- [phase0-clock-ledger] ---
            SeatCommand::MoveBuildJobToLayupMooring {
                job_id: "sjob_1".into(),
                resume_to_slipway: false,
            },
            SeatCommand::ForecloseLayupHull {
                job_id: "sjob_1".into(),
            },
            SeatCommand::CloneBlueprintBlock {
                source_blueprint_id: "bp_1".into(),
                new_name: "Block II".into(),
                slot_overrides: Vec::new(),
            },
            SeatCommand::ExpandAssemblyYard { scale: YardScale::Capital },
            SeatCommand::QueueFactory {
                item_id: "alloys".into(),
                quantity: 10,
                process_id: None,
            },
            SeatCommand::MarketTrade {
                market: "domestic".into(),
                side: "buy".into(),
                resource_id: "minerals".into(),
                quantity: Milli::from_int(20),
            },
            SeatCommand::BidConcession {
                auction_id: "auc_1".into(),
                upfront_bid: Milli::from_int(400),
                committed_output: Milli::from_int(50),
            },
            SeatCommand::UpgradeConcessionInfra { concession_id: "conc_1".into() },
            SeatCommand::ReplyKickback { demand_id: "kb_1".into(), reply: "refuse".into() },
            SeatCommand::RespondHouseDeal {
                deal_id: "hd_1".into(),
                accept: true,
                blueprint_id: None,
            },
            SeatCommand::RespondSurveyShipOrder {
                offer_id: "so_1".into(),
                accept: true,
                blueprint_id: None,
            },
            SeatCommand::AssignRdTeams { project_id: "rd_1".into(), teams: 1 },
            SeatCommand::ExpandShipyardBay,
            SeatCommand::InvestInDomesticFirm {
                firm_id: "firm:pl_0:mining".into(),
                buy_stake_bp: 3000,
                offer_lift_veto: false,
            },
            SeatCommand::DivestDomesticFirmEquity {
                firm_id: "firm:pl_0:mining".into(),
                sell_stake_bp: 2500,
            },
            SeatCommand::SellCorpShip {
                ship_id: "shp_1".into(),
            },
            SeatCommand::ToggleFirmSupplyContract {
                firm_id: "firm:pl_0:mining".into(),
                enabled: true,
            },
            SeatCommand::ConfigureScienceBudgets {
                basic_monthly_budget: Milli::from_int(120),
                materials_monthly_budget: Milli::from_int(120),
                physics_weights_bp: [2500, 2500, 2500, 2500],
                materials_weights_bp: [2500, 2500, 2500, 2500],
            },
            SeatCommand::DesignComponentPrototype {
                name: "Proto".into(),
                category: ComponentCategory::Thruster,
                subtype: "plasma_pinch".into(),
                material_family: MaterialFamily::Superalloy,
                process_id: "proc_standard".into(),
                intensity_bp: 5500,
                tuning_bp: 5800,
            },
            SeatCommand::RunComponentBenchTest { design_id: "comp_1".into() },
            SeatCommand::ScheduleScienceProbe {
                domain_id: "magnetic_torch_propulsion".into(),
                intensity_bp: 6800,
                tuning_bp: 5400,
                material_family: MaterialFamily::Superalloy,
                scale_bp: 10000,
                idempotency_key: Some("probe_01".into()),
            },
            SeatCommand::IterateComponentPrototype {
                design_id: "comp_1".into(),
                intensity_bp: 5400,
                tuning_bp: 6200,
                material_family: None,
                process_id: None,
            },
            SeatCommand::RegisterPatent {
                target_kind: "component".into(),
                target_id: "comp_1".into(),
                policy: PatentPolicy::OpenLicense,
            },
            SeatCommand::SetPatentPolicy {
                patent_id: "pat_1".into(),
                policy: PatentPolicy::ProprietaryMonopoly,
            },
            SeatCommand::UpgradeWorkshop { workshop_id: "propulsion_shop".into() },
            SeatCommand::ConfigureProductionLine {
                workshop_id: "propulsion_shop".into(),
                line_mode: ProductionLineMode::DedicatedFlowLine,
                specialized_process: "proc_standard".into(),
                assigned_component_ids: vec!["comp_gen0_thruster".into()],
            },
            SeatCommand::UnlockToolingImprovement { tooling_id: "imp_quick_jig".into() },
            SeatCommand::SetShiftPolicy { overtime: true },
            SeatCommand::SetCorpDoctrine { doctrine: CorpDoctrine::SkunkWorks },
            SeatCommand::BuildBranchFacility {
                planet_id: "pl_0".into(),
                kind: BranchFacilityKind::RegionalRefinery,
            },
            SeatCommand::DispatchWarehouseHaul {
                from_system_id: "sys_1".into(),
                to_system_id: "sys_0".into(),
                item_id: "minerals".into(),
                quantity: Milli::from_int(20),
            },
            SeatCommand::SetAutoHaulConcessions { enabled: true },
            SeatCommand::AssignMiningVessel {
                ship_id: "shp_1".into(),
                concession_id: Some("conc_1".into()),
            },
            SeatCommand::ServiceNavalOverhaul { ship_id: "shp_1".into() },
            SeatCommand::LobbyNobleHouse {
                house_id: "house_1".into(),
                gift: Milli::from_int(120),
            },
            SeatCommand::SetSmugglingPosture { level: SmugglingLevel::Discreet },
            SeatCommand::AcceptOffer { quote:"q001".into() },
            SeatCommand::BankAction { action:"borrow".into(), amount:Milli::from_int(500), days:180 },
            SeatCommand::IssueCorpBond { amount: Milli::from_int(500) },
            SeatCommand::RepayCorpBond { amount: Milli::from_int(500) },
            SeatCommand::UpdateCorpTutorial {
                active: Some(false),
                skipped: Some(true),
                claim_reward: false,
            },
            // --- [lego-ship-architect] ---
            SeatCommand::DesignMacroBlockBlueprint {
                name: "远洋天商号".into(),
                layout: crate::v2::ship_blocks::synthesize_preset_layout(
                    crate::v2::ship_blocks::BlockChassisTier::Small,
                    "armed_merchantman",
                ),
                blueprint_id: None,
            },
            SeatCommand::DesignMultiDeckBlueprint {
                name: "天枢三甲板战列舰".into(),
                deck_layout: crate::v2::ship::synthesize_multideck_preset(
                    crate::v2::ship_blocks::BlockChassisTier::Small,
                    "dreadnought",
                ),
                blueprint_id: None,
            },
            SeatCommand::RefitShipInteriorFitOut {
                ship_id: "shp_1".into(),
                cell_fitouts: BTreeMap::from([(
                    3u8,
                    crate::v2::ship_blocks::FitOutKind::AssaultShuttleHangar,
                )]),
            },
            SeatCommand::ProposeCharter {
                corp_tax_bp: 2000,
                profit_share_bp: 1500,
                audit_right: true,
                reserved_labor_bp: 2000,
                arms_export: false,
            },
            SeatCommand::RespondCharterProposal { accept: true },
            // --- [prototype-pitch-ai] ---
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: "bp_cruiser_mk1".into(),
                target_polity_id: "empire_0".into(),
                ask_prototype_price: Milli::from_int(3_600),
                pitch_kind: "new_hull_program".into(),
            },
            SeatCommand::ReviewBlueprintPitch {
                pitch_id: "pitch_1".into(),
                decision: "counter_offer".into(),
                counter_price: Some(Milli::from_int(3_200)),
                overrun_share_bp: Some(5_000),
                reason: None,
            },
            SeatCommand::ReplyPitchCounterOffer {
                pitch_id: "pitch_1".into(),
                accept: true,
                revised_ask_price: None,
            },
            SeatCommand::SettleSeaTrialCalibration {
                pitch_id: "pitch_1".into(),
                action: "certify_and_order_series".into(),
            },
            SeatCommand::ConfigureTestbedShip {
                ship_id: "shp_1".into(),
                action: "convert".into(),
                component_id: Some("comp_gen0_thruster".into()),
            },
            SeatCommand::RevisePitchDesign {
                pitch_id: "pitch_1".into(),
                directive: "boost_thermal_anti_swarm".into(),
                revised_ask_price: Some(Milli::from_int(3_400)),
                note: Some("强化抗虫热能近防".into()),
            },
            // --- [phase2-space-city] ---
            SeatCommand::ConfigureShipSpaceCity {
                ship_id: "shp_1".into(),
                resupply_policy: "standard".into(),
                promenade_rent_bp: 1_800,
                onboard_factory_mode: "auto".into(),
            },
            // --- [p4a-workshop-voyager] ---
            SeatCommand::ConfigureShipboardWorkshop {
                ship_id: "shp_1".into(),
                target_component_kind: "propulsion_kit".into(),
                enabled: true,
            },
            // --- [phase2-patent-ecosystem] ---
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec!["KeelGravityMaterials".into()],
                monthly_budget_per_frontier: Milli::from_int(120),
            },
            SeatCommand::PublishPatentListing {
                frontier_or_patent_id: "KeelGravityMaterials".into(),
                license_mode: "per_hull".into(),
                upfront_fee: Milli::from_int(140),
                per_hull_royalty: Milli::from_int(35),
            },
            SeatCommand::LicenseVendorPatent {
                vendor_id: "tianshu_lattice".into(),
                license_mode: "per_hull".into(),
            },
            SeatCommand::AcquireVendorEquity {
                vendor_id: "chiyao_torch".into(),
                target_share_bp: 3_000,
            },
            SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "tianshu_lattice".into(),
                embargo_foreign: true,
            },
            // --- [phase2-voyager-nomads] ---
            SeatCommand::ReviewVoyageCharter {
                house_id: "estate_empire_0_0".into(),
                approve: true,
                voyage_due_bp: 2_500,
            },
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: "vcomm_1".into(),
                blueprint_id: None,
                existing_ship_id: None,
            },
            // --- [p3-boarding-cutaway] ---
            SeatCommand::LaunchMarineBoardingAssault {
                attacker_fleet_id: "fleet_0".into(),
                target_ship_id: "ship_enemy_1".into(),
            },
            SeatCommand::SetShipBoardingDoctrine {
                fleet_id: Some("flt_1".into()),
                ship_id: None,
                ext_offense: crate::v2::boarding_combat::BoardingExtOffense::SuppressAndDock,
                int_offense: crate::v2::boarding_combat::BoardingIntOffense::SpearheadCore,
                ext_defense: crate::v2::boarding_combat::BoardingExtDefense::PointDefenseScreen,
                int_defense: crate::v2::boarding_combat::BoardingIntDefense::CounterSortie,
            },
            SeatCommand::RequestBoardingSupport {
                campaign_id: "bcmp_1".into(),
                target_ship_id: "ship_enemy_1".into(),
                side: crate::v2::boarding_combat::BoardingSide::Defend,
                desired_heads: 2_000,
                expiry_day: 400,
            },
            SeatCommand::DispatchBoardingWave {
                campaign_id: "bcmp_1".into(),
                target_ship_id: "ship_enemy_1".into(),
                source_fleet_id: "flt_2".into(),
                source_ship_id: None,
                side: crate::v2::boarding_combat::BoardingSide::Defend,
                unit_kind: Some("gene_paladin".into()),
                heads: 500,
                entry_face_idx: None,
            },
            SeatCommand::TriggerBoardingEmergency {
                campaign_id: "bcmp_1".into(),
                target_ship_id: "ship_cap_1".into(),
                action: crate::v2::boarding_combat::BoardingEmergencyAction::VentFrontline,
                deck_z: Some(0),
            },
            SeatCommand::SetBoardingMissionPlan {
                campaign_id: "bcmp_1".into(),
                target_ship_id: "ship_enemy_1".into(),
                mission_plan: crate::v2::boarding_combat::BoardingMissionPlan::SabotageSpecial {
                    target: crate::v2::boarding_combat::SabotageTarget::EnergyPool,
                },
            },
            SeatCommand::InfiltrateShipIntel {
                target_ship_id: "ship_enemy_1".into(),
                deep_core_probe: true,
            },
            SeatCommand::SetOrbitalOperation {
                system_id: "sys_1".into(),
                stance: crate::v2::occupation::OrbitalStance::SelectiveBombard,
            },
            SeatCommand::ManageShipPrisoners {
                ship_id: "ship_enemy_1".into(),
                action: "ransom".into(),
                ransom_price: Some(Milli::from_int(180)),
            },
            SeatCommand::ReverseEngineerCapturedShip {
                ship_id: "ship_enemy_1".into(),
            },
            // --- [p3-damage-limphome] ---
            SeatCommand::SetFleetTargetRegionDoctrine {
                fleet_id: "flt_1".into(),
                target_region: "thruster_nozzles".into(),
            },
            // --- [peacetime-dual-use-ops] ---
            SeatCommand::SetShipPeacetimeMode {
                ship_id: "ship_cruiser_1".into(),
                mode: "port_lease_and_drill".into(),
                target_planet_id: Some("pl_0".into()),
            },
            SeatCommand::ApplyFleetPeacetimePreset {
                preset_id: "trade_finances_war".into(),
            },
            // --- [ground-boarding-multi-branch] ---
            SeatCommand::ConfigureGroundDoctrine {
                training_rigor: "hardened".into(),
                env_kit: "zero_g_boarding".into(),
                paladin_lineage: "boarding_vanguard".into(),
            },
            SeatCommand::RecruitGroundRegiment {
                planet_id: "pl_0".into(),
                unit_kind: "gene_paladin".into(),
                count_k: 1,
            },
            SeatCommand::EmbarkGroundForces {
                planet_id: "pl_0".into(),
                ship_id: "ship_cruiser_1".into(),
                unit_kind: "gene_paladin".into(),
                heads: 100,
            },
            SeatCommand::LaunchPlanetaryInvasion {
                planet_id: "pl_enemy_1".into(),
                attacker_fleet_id: "flt_1".into(),
            },
            // --- [wild-deep-space-factions] ---
            SeatCommand::InteractWildFaction {
                faction_id: "silicant_concord".into(),
                action: "relic_forge_exchange".into(),
                target_polity_id: None,
            },
            SeatCommand::PurgeRiftCorruption {
                planet_id: "pl_0".into(),
            },
            // --- [p3-blindbox-century] ---
            SeatCommand::ResolveBlindBoxAnomaly {
                anomaly_id: "bbx_1".into(),
                tactic: "investigate_and_engage".into(),
            },
            SeatCommand::RedeemBlindBoxSampleForRd {
                sample_id: "relic_1".into(),
                target_frontier: "ClosedLoopBiosphere".into(),
            },
            // --- [p4b-regional-yards] ---
            SeatCommand::SetGovernorShipyardShutdown {
                planet_id: "pl_1".into(),
                shutdown: true,
            },
            // --- [p4c-rebellion-parliament] ---
            SeatCommand::RespondPeacePetition {
                petition_id: "pet_1".into(),
                accept: true,
            },
            SeatCommand::ProposeParliamentBill {
                bill_kind: "declare_war".into(),
                target_id: Some("empire_1".into()),
                param_bp: None,
            },
            SeatCommand::WhipParliamentVote {
                bill_id: "bill_1".into(),
                tactic: "infra_grant".into(),
                grant_amount: Milli::from_int(800),
            },
            // --- [lord-social-science] ---
            SeatCommand::LaunchSocialSurvey {
                target_kind: "domestic_planet".into(),
                target_id: "pl_0".into(),
                focus_strata: vec!["unskilled".into(), "skilled".into()],
                budget_cr: 80,
            },
            SeatCommand::RegisterPracticeVersion {
                base_practice_id: "l2_night_school_craft".into(),
                amendments: vec!["employer_night_shift_stipend".into()],
            },
            SeatCommand::StartSocialPilot {
                version_id: "l2_night_school_craft".into(),
                treatment_planet_id: "pl_0".into(),
                mode: "within_planet_cohort_split".into(),
                control_planet_id: None,
                budget_cr: 150,
                months: 6,
            },
            SeatCommand::CancelSocialPilot {
                pilot_id: "pilot_1".into(),
            },
            SeatCommand::SetSocialSteering {
                version_id: "l2_night_school_craft".into(),
                posture: "catalyze".into(),
                scope_kind: "empire_wide".into(),
                scope_planet_id: None,
                monthly_budget_cap_cr: 40,
            },
            SeatCommand::SetCivicLineDirective {
                planet_id: "pl_0".into(),
                cultural_media_share_bp: 2500,
            },
            SeatCommand::OfferCapitalCompact {
                monopoly_sectors: vec![FirmSector::HiTech],
                preferred_pool_cap_bp: 3000,
                governor_rebate_bp: 1200,
                periphery_labor_attachment: true,
                customs_ideology_quarantine: false,
                invites: vec![crate::v2::society::CompactInviteSpec {
                    beneficiary_kind: "noble_house".into(),
                    target_id: "house_1".into(),
                    residual_bp: 1000,
                    priority_cap_bp: 1000,
                    sweetener_cr: 120,
                }],
                expiry_months: 60,
            },
            SeatCommand::TerminateCapitalCompact {
                compact_id: "compact_1".into(),
            },
            SeatCommand::AmendCouncilCharter {
                charter: crate::v2::society::CouncilCharter::default(),
                force_override: false,
            },
            SeatCommand::AppointCouncilSeat {
                seat_kind: "laureate".into(),
                seat_id: "grand_philosopher".into(),
                holder_kind: "crown".into(),
                holder_id: None,
            },
            SeatCommand::SetContingencyRule {
                rule_index: 0,
                commodity_id: "food".into(),
                threshold_shortage_bp: 1500,
                max_monthly_spend_cr: 100,
                enabled: true,
            },
            SeatCommand::SetCulturalVision {
                target_profile: BTreeMap::from([("novelty_openness".into(), 7_500)]),
            },
            SeatCommand::SetSocialResearchPlan {
                discipline_budgets: BTreeMap::from([("psychology".into(), 20)]),
                active_method_id: Some("blind_merit_screen".into()),
            },
            SeatCommand::LaunchCompetingStudy {
                topic_id: "research_talent_pipeline".into(),
                school_ids: vec!["school_a_salary".into()],
                budget_cr: 120,
                months: 24,
                idempotency_key: "study_rt".into(),
            },
            SeatCommand::CancelSocialStudy {
                study_id: "study_1".into(),
            },
            SeatCommand::SaveInstitutionBlueprint {
                domain: "research_and_talent".into(),
                name_zh: "科研试点蓝图".into(),
                axes: crate::v2::society::institutions::TypedInstitutionAxes9::default(),
                method_dag: crate::v2::society::institutions::MethodDag::default(),
                idempotency_key: "bp_rt".into(),
            },
            SeatCommand::StartInstitutionPilot {
                blueprint_version_id: "inst_research_and_talent_0000000001".into(),
                planet_id: "pl_0".into(),
                months: 12,
                authorized_exposure_cap_cr: 240,
                idempotency_key: "pilot_rt".into(),
            },
            SeatCommand::CancelInstitutionPilot {
                pilot_id: "inst_pilot_1".into(),
            },
            SeatCommand::SubmitInstitutionForEnactment {
                blueprint_version_id: "inst_research_and_talent_0000000001".into(),
                scope_kind: "empire_wide".into(),
                scope_planet_id: None,
                rules_rev: 0,
                idempotency_key: "enact_rt".into(),
            },
            SeatCommand::RetireInstitution {
                institution_id: "inst_law_1".into(),
            },
            SeatCommand::ProclaimAscension {
                route_id: "silicon_forge".into(),
            },
            SeatCommand::SetForceDoctrine {
                posture: "elite_spearhead".into(),
                preferred_route: Some("silicon_singularity".into()),
            },
            SeatCommand::StartVanguardRecruit {
                planet_id: "pl_0".into(),
                is_apex: false,
                is_monarch_self: false,
                route_kind: Some("mortal_sovereign".into()),
                custom_name: Some("铁卫一号".into()),
            },
            SeatCommand::CancelVanguardRecruit {
                job_id: "vwarr_1".into(),
            },
            SeatCommand::StartWargearForgeOrRd {
                part_id: "wg_carapace_mk1".into(),
                is_rd_prototype: false,
            },
            SeatCommand::CancelWargearJob {
                job_id: "wgfg_1".into(),
            },
            SeatCommand::StartVanguardEquipRefit {
                warrior_id: "swar_1".into(),
                slot_items: BTreeMap::from([("armor_shell".into(), Some("wgit_1".into()))]),
            },
            SeatCommand::CancelVanguardRefit {
                job_id: "wgrf_1".into(),
            },
            SeatCommand::EmbarkVanguardWarrior {
                warrior_id: "swar_1".into(),
                ship_id: Some("ship_1".into()),
            },
            SeatCommand::CustomizeVanguardWarrior {
                warrior_id: "swar_1".into(),
                custom_name: Some("凯恩".into()),
                honorific_title: Some("破星之刃".into()),
            },
            SeatCommand::StartVanguardRevival {
                warrior_id: "swar_1".into(),
                deluxe_protocol: true,
            },
            SeatCommand::CancelVanguardRevival {
                job_id: "vrev_1".into(),
            },
            SeatCommand::ConsolidateStrikeFleets,
            SeatCommand::CancelSystemClaim {
                system_id: "sys_1".into(),
            },
            SeatCommand::CancelColonization {
                planet_id: "pl_1".into(),
            },
            SeatCommand::CancelDemobilization {
                planet_id: "pl_0".into(),
                cohort_id: "demob_1".into(),
            },
            SeatCommand::CancelScienceProbe {
                probe_id: "prb_1".into(),
            },
            SeatCommand::CancelNavalOverhaul {
                job_id: "ovh_1".into(),
            },
            SeatCommand::CancelShipRefit {
                job_id: "rft_1".into(),
            },
            SeatCommand::CancelImperialDispatch {
                dispatch_id: "dsp_1".into(),
            },
            SeatCommand::CancelLogisticsConvoy {
                convoy_id: "cvy_1".into(),
            },
            SeatCommand::CancelProcurementContract {
                contract_id: "ctr_1".into(),
            },
            SeatCommand::CancelInstitutionRollout {
                runtime_id: "inst_law_1".into(),
            },
            SeatCommand::CustomAction {
                action_id: "set_seat_custom_note".into(),
                params: BTreeMap::new(),
            },
        ];
        samples.iter().map(SeatCommand::kind_name).collect()
    }

    #[test]
    fn seat_command_schema_catalog_is_exhaustive_and_roundtrips() {
        let catalog = SeatCommand::schema_catalog();
        let mut seen = BTreeSet::new();
        let lord_seat = Seat::Lord { polity_id: "empire_0".into() };
        let corp_seat = Seat::Corp { corp_id: "corp_0".into() };

        for spec in &catalog {
            assert!(
                seen.insert(spec.command.as_str()),
                "duplicate schema_catalog entry: {}",
                spec.command
            );
            let parsed: SeatCommand = serde_json::from_str(&spec.example_json).unwrap_or_else(|e| {
                panic!(
                    "schema_catalog example_json failed to deserialize for {}: {} -> {e}",
                    spec.command, spec.example_json
                )
            });
            assert_eq!(parsed.kind_name(), spec.command.as_str());
            match spec.seat.as_str() {
                "lord" => {
                    assert!(parsed.allowed_for(&lord_seat), "{} should allow lord", spec.command);
                    assert!(!parsed.allowed_for(&corp_seat), "{} should reject corp", spec.command);
                }
                "corp" => {
                    assert!(parsed.allowed_for(&corp_seat), "{} should allow corp", spec.command);
                    assert!(!parsed.allowed_for(&lord_seat), "{} should reject lord", spec.command);
                }
                "shared" => {
                    assert!(parsed.allowed_for(&lord_seat), "{} should allow lord", spec.command);
                    assert!(parsed.allowed_for(&corp_seat), "{} should allow corp", spec.command);
                }
                other => panic!("unexpected seat class {other} for {}", spec.command),
            }
        }

        let expected = all_non_system_command_names();
        assert_eq!(
            seen, expected,
            "SeatCommand::schema_catalog() must cover every non-system SeatCommand variant"
        );
    }
}
