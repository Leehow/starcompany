//! Phase 2: Specialized Multi-Frontier R&D Quadratic Cost Escalation,
//! Bidirectional Interstellar `PatentExchange`, and 3-Tier Supply Flywheel
//! (`CivilianDemandRegistry` & 10 Multi-Lineage `ComponentVendors`).
//!
//! Hard Engineering Invariants (`AGENTS.md` & Master Spec §3.1–§3.2):
//! - 100% pure-integer fixed-point math (`Milli(i64)` / `i128` / `bp` / integer `isqrt`).
//!   ZERO `f64`, ZERO `f32`, ZERO `HashMap` / `HashSet`.
//! - Strictly closed SFC double-entry ledger (`I1–I4`):
//!   10 `AccountId::NpcEco("vendor:<id>")` accounts are seeded ONLY at genesis in
//!   `new_world_v2` via `ExternalTxKind::Genesis` (or lazily initialized at `0 Cr` on legacy
//!   saves with ZERO post-genesis `External` flow).
//! - Every functional domain has >= 2 independent physics lineages across distinct vendors
//!   PLUS 1 domestic low-efficiency baseline fallback so wartime embargoes or 100% vendor
//!   buyouts NEVER soft-lock civilian or naval shipbuilding.
//! - Anti-extortion public reference pool: any technology `>= 2` generations behind the
//!   galactic frontier automatically enters the low-cost public reference pool.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::corp_science::evaluate_component_specs;
use crate::v2::ship_blocks::KeelMaterialTier;
use crate::v2::types::{
    AccountId, CertifiedComponentSnapshotV2, ColonizationStage, ComponentCategory,
    ComponentDesignV2, ComponentDevStage, DiplomaticState, ExternalTxKind, MaterialFamily,
    PhysicsDomain, Seat, WorldV2,
};

const VENDOR_GENESIS_CAPITAL_CR: i64 = 1_800;
const FRONTIER_MAINT_PER_GEN_CR: i64 = 18;
const ANTI_MONOPOLY_LEVY_PER_VENDOR_CR: i64 = 95;
const FULL_BUYOUT_VOLUME_LEARNING_MULT_BP: i64 = 5_500; // -45% civilian volume learning speed
const FULL_BUYOUT_CONGLOMERATE_DAMPING_BP: i64 = 7_500; // -25% conglomerate bureaucratic damping
const MINORITY_LICENSE_DISCOUNT_BP: i64 = 7_500; // -25% license fee discount for 10%..=49% stake
const VENDOR_PROFIT_TAX_BP: i64 = 1_500; // 15% corporate income tax to home Polity
const VENDOR_DIVIDEND_PAYOUT_BP: i64 = 5_000; // 50% of post-tax, post-R&D net profit distributed
const MAX_TECH_GEN: u8 = 6;

#[inline]
fn isqrt_i128(x: i128) -> i128 {
    if x <= 0 {
        0
    } else {
        (x as u128).isqrt() as i128
    }
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn normalize_token(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn normalize_vendor_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(stripped) = trimmed.strip_prefix("vendor:") {
        stripped.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

// ============================= 1. Six Technological Frontiers =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TechFrontier {
    KeelGravityMaterials,
    MagneticTorchPropulsion,
    ThermalSuperconductors,
    FireControlSupercomputing,
    HeavyNavalOrdnance,
    ClosedLoopBiosphere,
}

impl TechFrontier {
    pub const ALL: [Self; 6] = [
        Self::KeelGravityMaterials,
        Self::MagneticTorchPropulsion,
        Self::ThermalSuperconductors,
        Self::FireControlSupercomputing,
        Self::HeavyNavalOrdnance,
        Self::ClosedLoopBiosphere,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "KeelGravityMaterials",
            Self::MagneticTorchPropulsion => "MagneticTorchPropulsion",
            Self::ThermalSuperconductors => "ThermalSuperconductors",
            Self::FireControlSupercomputing => "FireControlSupercomputing",
            Self::HeavyNavalOrdnance => "HeavyNavalOrdnance",
            Self::ClosedLoopBiosphere => "ClosedLoopBiosphere",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "keel_gravity_materials",
            Self::MagneticTorchPropulsion => "magnetic_torch_propulsion",
            Self::ThermalSuperconductors => "thermal_superconductors",
            Self::FireControlSupercomputing => "fire_control_supercomputing",
            Self::HeavyNavalOrdnance => "heavy_naval_ordnance",
            Self::ClosedLoopBiosphere => "closed_loop_biosphere",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match normalize_token(raw).as_str() {
            "keelgravitymaterials" | "keelgravity" | "keelmaterials" => {
                Some(Self::KeelGravityMaterials)
            }
            "magnetictorchpropulsion" | "magnetictorch" | "torchpropulsion" => {
                Some(Self::MagneticTorchPropulsion)
            }
            "thermalsuperconductors" | "thermalsuperconductor" => {
                Some(Self::ThermalSuperconductors)
            }
            "firecontrolsupercomputing" | "firecontrol" => Some(Self::FireControlSupercomputing),
            "heavynavalordnance" | "navalordnance" | "heavyordnance" => {
                Some(Self::HeavyNavalOrdnance)
            }
            "closedloopbiosphere" | "biosphere" => Some(Self::ClosedLoopBiosphere),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "超巨型引力承力材料",
            Self::MagneticTorchPropulsion => "长喷管磁约束聚变火炬",
            Self::ThermalSuperconductors => "极低温超导配电与相变排热",
            Self::FireControlSupercomputing => "分布式抗扰火控超算",
            Self::HeavyNavalOrdnance => "脊柱电磁重炮与近防阵列",
            Self::ClosedLoopBiosphere => "百万人口闭环生态穹顶",
        }
    }

    pub fn domestic_fallback_name_zh(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "本国高强舰用钢铆焊保底工艺",
            Self::MagneticTorchPropulsion => "本国高压电弧工质推进保底工艺",
            Self::ThermalSuperconductors => "本国相变铜铝热管排热保底工艺",
            Self::FireControlSupercomputing => "本国冗余模拟解算火控保底工艺",
            Self::HeavyNavalOrdnance => "本国常规装药重炮保底工艺",
            Self::ClosedLoopBiosphere => "本国开环机械再生维生保底工艺",
        }
    }

    pub fn domestic_fallback_efficiency_bp(self) -> u16 {
        7_800
    }

    pub fn component_mapping(self) -> (ComponentCategory, &'static str, MaterialFamily, &'static str) {
        match self {
            Self::KeelGravityMaterials => (
                ComponentCategory::HullShell,
                "nanoweave_frame",
                MaterialFamily::Nanocomposite,
                "proc_precision_light",
            ),
            Self::MagneticTorchPropulsion => (
                ComponentCategory::Thruster,
                "plasma_pinch",
                MaterialFamily::Superalloy,
                "proc_standard",
            ),
            Self::ThermalSuperconductors => (
                ComponentCategory::Radiator,
                "droplet_radiator",
                MaterialFamily::Superconductor,
                "proc_cryo_thermal",
            ),
            Self::FireControlSupercomputing => (
                ComponentCategory::Control,
                "quantum_ai_cic",
                MaterialFamily::Superconductor,
                "proc_standard",
            ),
            Self::HeavyNavalOrdnance => (
                ComponentCategory::Weapon,
                "railgun_turret",
                MaterialFamily::MetamaterialArmor,
                "proc_mil_spec",
            ),
            Self::ClosedLoopBiosphere => (
                ComponentCategory::Cabin,
                "crew_habitat",
                MaterialFamily::Nanocomposite,
                "proc_standard",
            ),
        }
    }

    pub fn from_component_category(cat: ComponentCategory) -> Self {
        match cat {
            ComponentCategory::HullShell => Self::KeelGravityMaterials,
            ComponentCategory::Thruster => Self::MagneticTorchPropulsion,
            ComponentCategory::Reactor | ComponentCategory::Radiator => {
                Self::ThermalSuperconductors
            }
            ComponentCategory::Control => Self::FireControlSupercomputing,
            ComponentCategory::Weapon => Self::HeavyNavalOrdnance,
            ComponentCategory::Cabin => Self::ClosedLoopBiosphere,
        }
    }
}

/// Work required (in `Milli`) to advance from `current_gen` to `current_gen + 1`.
pub fn frontier_work_required(current_gen: u8) -> Milli {
    match current_gen {
        0 | 1 => Milli::from_int(260),
        2 => Milli::from_int(440),
        3 => Milli::from_int(680),
        4 => Milli::from_int(980),
        _ => Milli::from_int(1_360),
    }
}

/// Quadratic organization cost multiplier `[1 + max(0, N - 2)^2]`:
/// - `N = 0, 1, 2` => `1x` (golden specialization zone)
/// - `N = 3` => `2x`
/// - `N = 4` => `5x`
/// - `N = 5` => `10x`
/// - `N = 6` => `17x`
#[inline]
pub fn compute_rd_org_multiplier(active_frontiers_count: usize) -> i64 {
    let extra = active_frontiers_count.saturating_sub(2) as i64;
    1 + extra * extra
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpFrontierProgress {
    pub frontier: TechFrontier,
    pub own_gen: u8,
    pub mil_spec_gen: u8,
    pub progress: Milli,
    pub cumulative_rd_invested: Milli,
}

impl CorpFrontierProgress {
    pub fn new(frontier: TechFrontier) -> Self {
        Self {
            frontier,
            own_gen: 1,
            mil_spec_gen: 1,
            progress: Milli::ZERO,
            cumulative_rd_invested: Milli::ZERO,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RdCostQuote {
    pub active_count: usize,
    pub org_multiplier: i64,
    pub per_frontier_base_budget: Milli,
    pub per_frontier_escalated_cost: Milli,
    pub base_cost_sum: Milli,
    pub escalated_org_cost: Milli,
    pub frontier_maintenance_cost: Milli,
    pub total_monthly_required: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpFrontierRdPlan {
    pub active_frontiers: Vec<TechFrontier>,
    pub monthly_budget_per_frontier: Milli,
    pub frontiers: BTreeMap<TechFrontier, CorpFrontierProgress>,
    pub last_month_org_multiplier: i64,
    pub last_month_required_cost: Milli,
    pub last_month_paid_cost: Milli,
    pub last_month_maintenance_paid: Milli,
    pub last_month_funded_frontiers: Vec<TechFrontier>,
    pub last_month_stalled_frontiers: Vec<TechFrontier>,
}

impl Default for CorpFrontierRdPlan {
    fn default() -> Self {
        let mut frontiers = BTreeMap::new();
        for f in TechFrontier::ALL {
            frontiers.insert(f, CorpFrontierProgress::new(f));
        }
        Self {
            active_frontiers: Vec::new(),
            monthly_budget_per_frontier: Milli::from_int(100),
            frontiers,
            last_month_org_multiplier: 1,
            last_month_required_cost: Milli::ZERO,
            last_month_paid_cost: Milli::ZERO,
            last_month_maintenance_paid: Milli::ZERO,
            last_month_funded_frontiers: Vec::new(),
            last_month_stalled_frontiers: Vec::new(),
        }
    }
}

impl CorpFrontierRdPlan {
    pub fn quote(&self) -> RdCostQuote {
        let active_count = self.active_frontiers.len();
        let org_multiplier = compute_rd_org_multiplier(active_count);
        let b = self.monthly_budget_per_frontier.max(Milli::ZERO);
        let per_frontier_escalated_cost = Milli(b.raw().saturating_mul(org_multiplier));
        let base_cost_sum = Milli(b.raw().saturating_mul(active_count as i64));
        let escalated_org_cost = Milli(base_cost_sum.raw().saturating_mul(org_multiplier));
        let mut maint_cr: i64 = 0;
        for p in self.frontiers.values() {
            maint_cr = maint_cr.saturating_add(
                (p.own_gen.saturating_sub(1) as i64).saturating_mul(FRONTIER_MAINT_PER_GEN_CR),
            );
        }
        let frontier_maintenance_cost = Milli::from_int(maint_cr);
        RdCostQuote {
            active_count,
            org_multiplier,
            per_frontier_base_budget: b,
            per_frontier_escalated_cost,
            base_cost_sum,
            escalated_org_cost,
            frontier_maintenance_cost,
            total_monthly_required: escalated_org_cost + frontier_maintenance_cost,
        }
    }
}

// ============================= 2. Ten Multi-Lineage ComponentVendors =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentVendorRecord {
    pub id: String,
    pub name: String,
    pub home_polity_id: String,
    pub primary_frontier: TechFrontier,
    pub primary_lineage_id: String,
    pub primary_lineage_zh: String,
    pub secondary_frontier: Option<TechFrontier>,
    pub secondary_lineage_id: Option<String>,
    pub secondary_lineage_zh: Option<String>,
    pub tech_gen: u8,
    pub mil_spec_gen: u8,
    pub rd_progress: Milli,
    /// Post-tax net profit reinvestment rate (`2_500..=4_500 bp` = `25%..=45%`).
    pub rd_reinvest_bp: u16,
    pub base_part_price: Milli,
    pub base_enterprise_valuation: Milli,
    /// Player Corp equity share (`0`, `1_000..=4_900` minority symbiosis, or `10_000` full buyout).
    pub corp_equity_bp: u16,
    pub equity_holder_corp: Option<String>,
    pub embargo_foreign: bool,
    pub exclusive_licensee_corp: Option<String>,
    pub exclusive_until_month: u32,
    pub monthly_revenue_acc: Milli,
    pub monthly_royalty_paid_acc: Milli,
    pub monthly_civilian_orders_acc: u32,
    pub last_month_revenue: Milli,
    pub last_month_net_profit: Milli,
    pub last_month_rd_spend: Milli,
    pub last_month_civilian_orders: u32,
    pub last_month_corp_dividend: Milli,
    pub cumulative_civilian_orders: u64,
    pub cumulative_rd_spend: Milli,
    pub cumulative_corp_dividends: Milli,
}

impl ComponentVendorRecord {
    #[inline]
    pub fn account_key(&self) -> String {
        format!("vendor:{}", self.id)
    }

    #[inline]
    pub fn account_id(&self) -> AccountId {
        AccountId::NpcEco(self.account_key())
    }

    pub fn serves_frontier(&self, frontier: TechFrontier) -> bool {
        self.primary_frontier == frontier || self.secondary_frontier == Some(frontier)
    }

    pub fn lineage_for_frontier(&self, frontier: TechFrontier) -> Option<(&str, &str)> {
        if self.primary_frontier == frontier {
            Some((&self.primary_lineage_id, &self.primary_lineage_zh))
        } else if self.secondary_frontier == Some(frontier) {
            match (
                self.secondary_lineage_id.as_deref(),
                self.secondary_lineage_zh.as_deref(),
            ) {
                (Some(id), Some(zh)) => Some((id, zh)),
                _ => None,
            }
        } else {
            None
        }
    }

    #[inline]
    pub fn is_full_buyout(&self) -> bool {
        self.corp_equity_bp >= 10_000
    }

    #[inline]
    pub fn is_minority_symbiosis(&self) -> bool {
        (1_000..=4_900).contains(&self.corp_equity_bp)
    }

    #[inline]
    pub fn volume_learning_mult_bp(&self) -> i64 {
        if self.is_full_buyout() {
            FULL_BUYOUT_VOLUME_LEARNING_MULT_BP
        } else {
            10_000
        }
    }

    #[inline]
    pub fn conglomerate_damping_bp(&self) -> i64 {
        if self.is_full_buyout() {
            FULL_BUYOUT_CONGLOMERATE_DAMPING_BP
        } else {
            10_000
        }
    }

    pub fn enterprise_valuation(&self, cash_balance: Milli) -> Milli {
        let gen_bonus = Milli::from_int((self.tech_gen.saturating_sub(1) as i64) * 650);
        let order_bonus = Milli::from_int((self.last_month_civilian_orders.min(20) as i64) * 35);
        self.base_enterprise_valuation + gen_bonus + order_bonus + cash_balance.mul_bp(5_000)
    }

    /// Cost to increase stake from `self.corp_equity_bp` to `target_share_bp`.
    /// Full buyout (`10_000 bp`) includes a `25%` control acquisition premium.
    pub fn equity_acquisition_cost(&self, target_share_bp: u16, cash_balance: Milli) -> Milli {
        if target_share_bp <= self.corp_equity_bp {
            return Milli::ZERO;
        }
        let delta_bp = (target_share_bp - self.corp_equity_bp) as i64;
        let ev = self.enterprise_valuation(cash_balance);
        let raw_slice = ev.mul_bp(delta_bp);
        if target_share_bp >= 10_000 {
            raw_slice.mul_bp(12_500)
        } else {
            raw_slice
        }
    }

    /// Precomputed vendor patent license fee quotes `(upfront_fee, per_hull_royalty)` for a Corp.
    pub fn license_fee_quote(&self, corp_id: &str, mode: VendorLicenseMode) -> (Milli, Milli) {
        if self.is_full_buyout() && self.equity_holder_corp.as_deref() == Some(corp_id) {
            return (Milli::ZERO, Milli::ZERO);
        }
        let g = (self.tech_gen.max(1)) as i64;
        let (base_upfront, base_royalty) = match mode {
            VendorLicenseMode::SingleHull => (Milli::from_int(130 * g), Milli::ZERO),
            VendorLicenseMode::PerHull => (Milli::from_int(220 * g), Milli::from_int(55 * g)),
            VendorLicenseMode::Exclusive => (Milli::from_int(620 * g), Milli::ZERO),
        };
        if self.is_minority_symbiosis() && self.equity_holder_corp.as_deref() == Some(corp_id) {
            (
                base_upfront.mul_bp(MINORITY_LICENSE_DISCOUNT_BP),
                base_royalty.mul_bp(MINORITY_LICENSE_DISCOUNT_BP),
            )
        } else {
            (base_upfront, base_royalty)
        }
    }
}

// ============================= 3. Bidirectional PatentExchange =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatentListingMode {
    PerHull,
    RegionalExclusive,
    Buyout,
}

impl PatentListingMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "per_hull" | "perhull" => Some(Self::PerHull),
            "regional_exclusive" | "regionalexclusive" | "exclusive" => {
                Some(Self::RegionalExclusive)
            }
            "buyout" => Some(Self::Buyout),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PerHull => "per_hull",
            Self::RegionalExclusive => "regional_exclusive",
            Self::Buyout => "buyout",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::PerHull => "按船计件许可",
            Self::RegionalExclusive => "区域独占许可",
            Self::Buyout => "专利一次性买断",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VendorLicenseMode {
    SingleHull,
    PerHull,
    Exclusive,
}

impl VendorLicenseMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "single_hull" | "singlehull" => Some(Self::SingleHull),
            "per_hull" | "perhull" => Some(Self::PerHull),
            "exclusive" => Some(Self::Exclusive),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleHull => "single_hull",
            Self::PerHull => "per_hull",
            Self::Exclusive => "exclusive",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::SingleHull => "单船制造许可",
            Self::PerHull => "按船计件长期授权",
            Self::Exclusive => "限时排他独占授权",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedPatentListing {
    pub id: String,
    pub owner_corp_id: String,
    #[serde(default)]
    pub owner_house_id: Option<String>,
    #[serde(default)]
    pub owner_display_name: Option<String>,
    pub source_id: String,
    pub title: String,
    pub frontier: TechFrontier,
    pub tech_gen: u8,
    pub mode: PatentListingMode,
    pub upfront_fee: Milli,
    pub per_hull_royalty: Milli,
    pub active: bool,
    pub in_public_pool: bool,
    pub bought_out_by: Option<String>,
    pub regional_polity_id: Option<String>,
    pub licensed_entities: BTreeSet<String>,
    pub hulls_royalty_collected: u64,
    pub last_month_royalties: Milli,
    pub total_upfront_earned: Milli,
    pub total_royalties_earned: Milli,
    pub created_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpVendorLicense {
    pub id: String,
    pub corp_id: String,
    pub vendor_id: String,
    pub vendor_name: String,
    pub frontiers: Vec<TechFrontier>,
    pub licensed_gen: u8,
    pub mode: VendorLicenseMode,
    pub upfront_paid: Milli,
    pub per_hull_royalty: Milli,
    pub remaining_hulls: Option<u32>,
    pub total_royalties_paid: Milli,
    pub active: bool,
    pub acquired_day: u64,
}

// ============================= 4. CivilianDemandRegistry =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CivilianShipSector {
    Hauling,
    Mining,
    SolarHarvest,
    DeepSurvey,
}

impl CivilianShipSector {
    pub const ALL: [Self; 4] = [
        Self::Hauling,
        Self::Mining,
        Self::SolarHarvest,
        Self::DeepSurvey,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Hauling => "城际货运驳船",
            Self::Mining => "小行星采矿船",
            Self::SolarHarvest => "日冕采能传输艇",
            Self::DeepSurvey => "商业深空勘探艇",
        }
    }

    pub fn required_frontiers(self) -> [TechFrontier; 2] {
        match self {
            Self::Hauling => [
                TechFrontier::MagneticTorchPropulsion,
                TechFrontier::KeelGravityMaterials,
            ],
            Self::Mining => [
                TechFrontier::HeavyNavalOrdnance,
                TechFrontier::KeelGravityMaterials,
            ],
            Self::SolarHarvest => [
                TechFrontier::ThermalSuperconductors,
                TechFrontier::ClosedLoopBiosphere,
            ],
            Self::DeepSurvey => [
                TechFrontier::FireControlSupercomputing,
                TechFrontier::MagneticTorchPropulsion,
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CivilianInBuildBatch {
    pub sector: CivilianShipSector,
    pub hulls: u32,
    pub months_remaining: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PolityCivilianDemandState {
    pub polity_id: String,
    pub target_hauling_hulls: u32,
    pub target_mining_hulls: u32,
    pub target_solar_hulls: u32,
    pub target_survey_hulls: u32,
    pub active_civilian_hulls: u32,
    pub in_build_batches: Vec<CivilianInBuildBatch>,
    pub attrition_counter: u32,
    pub last_month_net_demand: u32,
    pub last_month_hulls_ordered: u32,
    pub last_month_vendor_sourced_hulls: u32,
    pub last_month_alt_lineage_diverted_hulls: u32,
    pub last_month_domestic_fallback_hulls: u32,
    pub last_month_private_spend: Milli,
    pub cumulative_hulls_built: u64,
    pub cumulative_alt_lineage_hulls: u64,
    pub cumulative_domestic_fallback_hulls: u64,
}

impl PolityCivilianDemandState {
    #[inline]
    pub fn total_target_hulls(&self) -> u32 {
        self.target_hauling_hulls
            + self.target_mining_hulls
            + self.target_solar_hulls
            + self.target_survey_hulls
    }

    #[inline]
    pub fn in_build_hulls(&self) -> u32 {
        self.in_build_batches.iter().map(|b| b.hulls).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CivilianDemandRegistry {
    pub by_polity: BTreeMap<String, PolityCivilianDemandState>,
}

// ============================= 5. Master PatentEcosystemBook =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PatentEcosystemBook {
    pub initialized: bool,
    pub corp_rd_plans: BTreeMap<String, CorpFrontierRdPlan>,
    pub vendors: BTreeMap<String, ComponentVendorRecord>,
    pub listings: BTreeMap<String, PublishedPatentListing>,
    pub corp_vendor_licenses: Vec<CorpVendorLicense>,
    pub civilian_demand: CivilianDemandRegistry,
    pub public_pool_gen: BTreeMap<TechFrontier, u8>,
    pub galactic_frontier_gen: BTreeMap<TechFrontier, u8>,
    pub processed_corp_job_ids: BTreeSet<String>,
    pub last_month_anti_monopoly_levy: Milli,
    pub cumulative_anti_monopoly_levy: Milli,
    pub last_month_patent_royalties_to_corp: Milli,
    pub cumulative_patent_royalties_to_corp: Milli,
    pub last_month_vendor_dividends_to_corp: Milli,
    pub cumulative_vendor_dividends_to_corp: Milli,
    pub next_seq: u64,
    #[serde(default)]
    pub months_settled: u32,
}

impl PatentEcosystemBook {
    fn alloc_id(&mut self, prefix: &str) -> String {
        self.next_seq += 1;
        format!("{prefix}_{}", self.next_seq)
    }

    pub fn effective_corp_frontier_gen(&self, corp_id: &str, frontier: TechFrontier) -> u8 {
        let own = self
            .corp_rd_plans
            .get(corp_id)
            .and_then(|p| p.frontiers.get(&frontier))
            .map(|f| f.own_gen)
            .unwrap_or(1);
        let pub_gen = self.public_pool_gen.get(&frontier).copied().unwrap_or(1);
        let licensed = self
            .corp_vendor_licenses
            .iter()
            .filter(|l| {
                l.corp_id == corp_id
                    && l.active
                    && l.remaining_hulls.map_or(true, |r| r > 0)
                    && l.frontiers.contains(&frontier)
            })
            .map(|l| l.licensed_gen)
            .max()
            .unwrap_or(1);
        let owned_vendor = self
            .vendors
            .values()
            .filter(|v| {
                v.is_full_buyout()
                    && v.equity_holder_corp.as_deref() == Some(corp_id)
                    && v.serves_frontier(frontier)
            })
            .map(|v| v.tech_gen)
            .max()
            .unwrap_or(1);
        own.max(pub_gen).max(licensed).max(owned_vendor)
    }

    pub fn unlocked_keel_materials(&self, corp_id: &str) -> Vec<KeelMaterialTier> {
        let gen = self.effective_corp_frontier_gen(corp_id, TechFrontier::KeelGravityMaterials);
        let mut out = vec![KeelMaterialTier::StandardSteel];
        if gen >= 2 {
            out.push(KeelMaterialTier::CarbonNanoKeel);
        }
        if gen >= 3 {
            out.push(KeelMaterialTier::InertialGravityMesh);
        }
        out
    }
}

// ============================= 6. Genesis & Lazy Seeding =============================

struct VendorSeedSpec {
    id: &'static str,
    name: &'static str,
    primary_frontier: TechFrontier,
    primary_lineage_id: &'static str,
    primary_lineage_zh: &'static str,
    secondary_frontier: Option<TechFrontier>,
    secondary_lineage_id: Option<&'static str>,
    secondary_lineage_zh: Option<&'static str>,
    start_gen: u8,
    rd_reinvest_bp: u16,
    base_part_price_cr: i64,
    base_valuation_cr: i64,
}

const VENDOR_SEEDS: [VendorSeedSpec; 10] = [
    VendorSeedSpec {
        id: "tianshu_lattice",
        name: "天枢碳晶架构局",
        primary_frontier: TechFrontier::KeelGravityMaterials,
        primary_lineage_id: "carbon_lattice",
        primary_lineage_zh: "碳纳米晶格编织流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 3_800,
        base_part_price_cr: 95,
        base_valuation_cr: 2_600,
    },
    VendorSeedSpec {
        id: "xuantie_mechanics",
        name: "玄铁重工力学所",
        primary_frontier: TechFrontier::KeelGravityMaterials,
        primary_lineage_id: "gravimetric_prestress",
        primary_lineage_zh: "引力预应力张拉流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 3_400,
        base_part_price_cr: 88,
        base_valuation_cr: 2_400,
    },
    VendorSeedSpec {
        id: "chiyao_torch",
        name: "赤曜磁火炬动力公司",
        primary_frontier: TechFrontier::MagneticTorchPropulsion,
        primary_lineage_id: "z_pinch_torch",
        primary_lineage_zh: "轴向磁箍缩火炬流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 4_200,
        base_part_price_cr: 105,
        base_valuation_cr: 2_800,
    },
    VendorSeedSpec {
        id: "cangqiong_drive",
        name: "苍穹远航推进联合体",
        primary_frontier: TechFrontier::MagneticTorchPropulsion,
        primary_lineage_id: "helicon_mirror_drive",
        primary_lineage_zh: "螺旋波磁镜等离子流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 1,
        rd_reinvest_bp: 3_600,
        base_part_price_cr: 82,
        base_valuation_cr: 2_100,
    },
    VendorSeedSpec {
        id: "hanxing_cryo",
        name: "寒星超导热控院",
        primary_frontier: TechFrontier::ThermalSuperconductors,
        primary_lineage_id: "cryo_flux_bus",
        primary_lineage_zh: "液氦超导磁通母线流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 4_000,
        base_part_price_cr: 92,
        base_valuation_cr: 2_500,
    },
    VendorSeedSpec {
        id: "liujin_thermal",
        name: "流金热力学技术社",
        primary_frontier: TechFrontier::ThermalSuperconductors,
        primary_lineage_id: "liquid_metal_droplet",
        primary_lineage_zh: "液态金属微滴排热流派",
        secondary_frontier: Some(TechFrontier::HeavyNavalOrdnance),
        secondary_lineage_id: Some("thermal_fel_lance"),
        secondary_lineage_zh: Some("热泵自由电子高能束流派"),
        start_gen: 2,
        rd_reinvest_bp: 3_500,
        base_part_price_cr: 90,
        base_valuation_cr: 2_550,
    },
    VendorSeedSpec {
        id: "lingmou_photonics",
        name: "灵眸光子火控集团",
        primary_frontier: TechFrontier::FireControlSupercomputing,
        primary_lineage_id: "photonic_matrix",
        primary_lineage_zh: "光子阵列弹道超算流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 4_400,
        base_part_price_cr: 98,
        base_valuation_cr: 2_700,
    },
    VendorSeedSpec {
        id: "tianheng_avionics",
        name: "天衡星舰电子研究院",
        primary_frontier: TechFrontier::FireControlSupercomputing,
        primary_lineage_id: "neuromorphic_radar",
        primary_lineage_zh: "脉冲抗扰相控阵流派",
        secondary_frontier: Some(TechFrontier::ClosedLoopBiosphere),
        secondary_lineage_id: Some("synthetic_cycle_dome"),
        secondary_lineage_zh: Some("合成碳氮闭环维生流派"),
        start_gen: 1,
        rd_reinvest_bp: 3_200,
        base_part_price_cr: 84,
        base_valuation_cr: 2_200,
    },
    VendorSeedSpec {
        id: "leiting_ordnance",
        name: "雷霆重装军械制造局",
        primary_frontier: TechFrontier::HeavyNavalOrdnance,
        primary_lineage_id: "coilgun_spinal",
        primary_lineage_zh: "多级磁阻脊柱电磁炮流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 3_900,
        base_part_price_cr: 102,
        base_valuation_cr: 2_650,
    },
    VendorSeedSpec {
        id: "qingnang_biosphere",
        name: "青囊深空生态科技",
        primary_frontier: TechFrontier::ClosedLoopBiosphere,
        primary_lineage_id: "algae_bioreactor",
        primary_lineage_zh: "微藻光生物反应穹顶流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 2_900,
        base_part_price_cr: 86,
        base_valuation_cr: 2_300,
    },
];

fn populate_ecosystem_structures(world: &mut WorldV2) {
    let polity_ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| pid.as_str() != crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
        .cloned()
        .collect();
    let fallback_polity = world.player_polity_id.clone();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    let book = &mut world.contracts.patent_ecosystem;
    for cid in corp_ids {
        book.corp_rd_plans.entry(cid).or_default();
    }

    if book.vendors.is_empty() {
        for (idx, spec) in VENDOR_SEEDS.iter().enumerate() {
            let home_pid = if polity_ids.is_empty() {
                fallback_polity.clone()
            } else {
                polity_ids[idx % polity_ids.len()].clone()
            };
            book.vendors.insert(
                spec.id.to_string(),
                ComponentVendorRecord {
                    id: spec.id.to_string(),
                    name: spec.name.to_string(),
                    home_polity_id: home_pid,
                    primary_frontier: spec.primary_frontier,
                    primary_lineage_id: spec.primary_lineage_id.to_string(),
                    primary_lineage_zh: spec.primary_lineage_zh.to_string(),
                    secondary_frontier: spec.secondary_frontier,
                    secondary_lineage_id: spec.secondary_lineage_id.map(str::to_string),
                    secondary_lineage_zh: spec.secondary_lineage_zh.map(str::to_string),
                    tech_gen: spec.start_gen,
                    mil_spec_gen: spec.start_gen.saturating_sub(1).max(1),
                    rd_progress: Milli::ZERO,
                    rd_reinvest_bp: spec.rd_reinvest_bp,
                    base_part_price: Milli::from_int(spec.base_part_price_cr),
                    base_enterprise_valuation: Milli::from_int(spec.base_valuation_cr),
                    corp_equity_bp: 0,
                    equity_holder_corp: None,
                    embargo_foreign: false,
                    exclusive_licensee_corp: None,
                    exclusive_until_month: 0,
                    monthly_revenue_acc: Milli::ZERO,
                    monthly_royalty_paid_acc: Milli::ZERO,
                    monthly_civilian_orders_acc: 0,
                    last_month_revenue: Milli::ZERO,
                    last_month_net_profit: Milli::ZERO,
                    last_month_rd_spend: Milli::ZERO,
                    last_month_civilian_orders: 0,
                    last_month_corp_dividend: Milli::ZERO,
                    cumulative_civilian_orders: 0,
                    cumulative_rd_spend: Milli::ZERO,
                    cumulative_corp_dividends: Milli::ZERO,
                },
            );
        }
    }

    for pid in &polity_ids {
        book.civilian_demand
            .by_polity
            .entry(pid.clone())
            .or_insert_with(|| PolityCivilianDemandState {
                polity_id: pid.clone(),
                target_hauling_hulls: 4,
                target_mining_hulls: 3,
                target_solar_hulls: 2,
                target_survey_hulls: 2,
                active_civilian_hulls: 5,
                in_build_batches: Vec::new(),
                attrition_counter: 0,
                last_month_net_demand: 6,
                last_month_hulls_ordered: 0,
                last_month_vendor_sourced_hulls: 0,
                last_month_alt_lineage_diverted_hulls: 0,
                last_month_domestic_fallback_hulls: 0,
                last_month_private_spend: Milli::ZERO,
                cumulative_hulls_built: 0,
                cumulative_alt_lineage_hulls: 0,
                cumulative_domestic_fallback_hulls: 0,
            });
    }

    book.initialized = true;
    recompute_galactic_frontier_and_public_pool(world);
}

/// Called during `new_world_v2` BEFORE `world.ledger.seal()`: seeds the 10 cross-national
/// `ComponentVendor` accounts via `ExternalTxKind::Genesis`.
pub fn init_patent_ecosystem_genesis(world: &mut WorldV2) -> Result<(), CoreError> {
    populate_ecosystem_structures(world);
    let vendor_accounts: Vec<AccountId> = world
        .contracts
        .patent_ecosystem
        .vendors
        .values()
        .map(ComponentVendorRecord::account_id)
        .collect();
    for acc in vendor_accounts {
        if world.ledger.balance(&acc) == Milli::ZERO {
            world.ledger.transfer(
                AccountId::External,
                acc,
                Milli::from_int(VENDOR_GENESIS_CAPITAL_CR),
                "genesis_component_vendor_capital",
                Some(ExternalTxKind::Genesis),
            )?;
        }
    }
    Ok(())
}

/// Safe lazy initializer for legacy saves / unit tests constructed post-seal (ZERO `External` flow!).
pub fn ensure_patent_ecosystem_initialized(world: &mut WorldV2) {
    if !world.contracts.patent_ecosystem.initialized
        || world.contracts.patent_ecosystem.vendors.is_empty()
    {
        populate_ecosystem_structures(world);
    }
}

/// Recomputes galactic frontier generations, updates the `>= 2`-gen-behind public reference pool,
/// retires obsolete monopoly patent listings into the public pool, and syncs Corp unlocks.
pub fn recompute_galactic_frontier_and_public_pool(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    {
        let book = &mut world.contracts.patent_ecosystem;
        for frontier in TechFrontier::ALL {
            let max_vendor = book
                .vendors
                .values()
                .filter(|v| v.serves_frontier(frontier))
                .map(|v| v.tech_gen)
                .max()
                .unwrap_or(1);
            let max_corp = book
                .corp_rd_plans
                .values()
                .filter_map(|p| p.frontiers.get(&frontier))
                .map(|f| f.own_gen)
                .max()
                .unwrap_or(1);
            let max_listing = book
                .listings
                .values()
                .filter(|l| l.frontier == frontier)
                .map(|l| l.tech_gen)
                .max()
                .unwrap_or(1);
            let gal_gen = max_vendor.max(max_corp).max(max_listing).max(1);
            let pub_gen = gal_gen.saturating_sub(2).max(1);
            book.galactic_frontier_gen.insert(frontier, gal_gen);
            let prev_pub = book.public_pool_gen.insert(frontier, pub_gen).unwrap_or(1);
            if pub_gen > prev_pub {
                notes.push(format!(
                    "星际公共参照池扩散：「{}」前沿已达 Gen.{}，落后两代及以上的 Gen.{} 技术自动纳入低价公共参照池",
                    frontier.label_zh(),
                    gal_gen,
                    pub_gen
                ));
            }
        }

        for listing in book.listings.values_mut() {
            let pub_gen = book
                .public_pool_gen
                .get(&listing.frontier)
                .copied()
                .unwrap_or(1);
            if listing.tech_gen <= pub_gen && !listing.in_public_pool {
                listing.in_public_pool = true;
                listing.active = false;
                notes.push(format!(
                    "专利进入公共参照池：「{}」(Gen.{}) 已落后银河前沿两代以上，自动转为公共参照技术",
                    listing.title, listing.tech_gen
                ));
            }
        }
    }

    for cid in corp_ids {
        sync_corp_frontier_unlocks(world, &cid);
    }
    notes
}

/// Synchronizes a Corp's effective frontier generations (own R&D + vendor licenses + 100% vendor
/// ownership + public pool) into `corp.unlocked_tags`, `corp.science.materials`, and certified
/// component snapshots so the Corp can immediately build ships using unlocked/licensed tech!
pub fn sync_corp_frontier_unlocks(world: &mut WorldV2, corp_id: &str) {
    let eff_gens: Vec<(TechFrontier, u8)> = TechFrontier::ALL
        .into_iter()
        .map(|f| {
            let g = world
                .contracts
                .patent_ecosystem
                .effective_corp_frontier_gen(corp_id, f);
            (f, g)
        })
        .collect();
    let now_day = world.clock.day;

    let Some(corp) = world.corps.get_mut(corp_id) else {
        return;
    };

    for (frontier, gen) in eff_gens {
        if gen < 2 {
            continue;
        }
        corp.unlocked_tags
            .insert(format!("frontier_{}_gen{}", frontier.slug(), gen));
        match frontier {
            TechFrontier::KeelGravityMaterials => {
                corp.unlocked_tags.insert("keel_carbon_nano".into());
                corp.unlocked_tags.insert("macro_span_2".into());
                corp.unlocked_tags.insert("proc_precision_light".into());
                if let Some(mat) = corp.science.materials.get_mut(&MaterialFamily::Nanocomposite) {
                    mat.characterization_bp = mat.characterization_bp.max(5_200);
                    mat.grade_unlocked = mat.grade_unlocked.max(gen);
                }
                if gen >= 3 {
                    corp.unlocked_tags
                        .insert("keel_inertial_gravity_mesh".into());
                    corp.unlocked_tags.insert("macro_span_4".into());
                    if let Some(mat) = corp
                        .science
                        .materials
                        .get_mut(&MaterialFamily::MetamaterialArmor)
                    {
                        mat.characterization_bp = mat.characterization_bp.max(6_400);
                        mat.grade_unlocked = mat.grade_unlocked.max(gen);
                    }
                }
            }
            TechFrontier::MagneticTorchPropulsion => {
                corp.unlocked_tags.insert("thruster_t3".into());
                if let Some(law) = corp
                    .science
                    .physics_laws
                    .get_mut(&PhysicsDomain::Magnetoplasma)
                {
                    law.fit_precision_bp = law.fit_precision_bp.max(5_200 + (gen as u32) * 400);
                }
            }
            TechFrontier::ThermalSuperconductors => {
                corp.unlocked_tags.insert("proc_cryo_thermal".into());
                if let Some(mat) = corp
                    .science
                    .materials
                    .get_mut(&MaterialFamily::Superconductor)
                {
                    mat.characterization_bp = mat.characterization_bp.max(5_800);
                    mat.grade_unlocked = mat.grade_unlocked.max(gen);
                }
            }
            TechFrontier::FireControlSupercomputing => {
                corp.unlocked_tags.insert("automation_t3".into());
            }
            TechFrontier::HeavyNavalOrdnance => {
                corp.unlocked_tags.insert("armor_t3".into());
                corp.unlocked_tags.insert("proc_mil_spec".into());
                if let Some(mat) = corp.science.materials.get_mut(&MaterialFamily::Superalloy) {
                    mat.characterization_bp = mat.characterization_bp.max(5_400);
                    mat.grade_unlocked = mat.grade_unlocked.max(gen);
                }
            }
            TechFrontier::ClosedLoopBiosphere => {
                corp.unlocked_tags.insert("biosphere_closed_loop".into());
            }
        }

        // Materialize certified component snapshot for this frontier generation if not yet present
        let comp_id = format!("comp_frontier_{}_gen{}", frontier.slug(), gen);
        if !corp.science.components.contains_key(&comp_id) {
            let (cat, sub, mat_fam, proc_id) = frontier.component_mapping();
            let inten = (4_600 + (gen as u16).saturating_sub(1) * 750).min(8_800);
            let tune = 6_400;
            let mut specs = evaluate_component_specs(
                &corp.science,
                cat,
                sub,
                mat_fam,
                proc_id,
                inten,
                tune,
                false,
            );
            let target_innov = 10_000 + (gen as u32).saturating_sub(1) * 1_100;
            specs.innovation_score_bp = specs.innovation_score_bp.max(target_innov);
            specs.reliability_bp = specs.reliability_bp.max(9_200);
            let cname = format!("{} Gen.{}", frontier.label_zh(), gen);
            let rev_key = format!("{comp_id}@r1");
            corp.science.certified_snapshots.insert(
                rev_key.clone(),
                CertifiedComponentSnapshotV2 {
                    revision_key: rev_key,
                    component_id: comp_id.clone(),
                    name: cname.clone(),
                    category: cat,
                    subtype: sub.to_string(),
                    material_family: mat_fam,
                    process_id: proc_id.to_string(),
                    revision: 1,
                    intensity_bp: inten,
                    tuning_bp: tune,
                    certified_day: now_day,
                    specs: specs.clone(),
                },
            );
            corp.science.components.insert(
                comp_id.clone(),
                ComponentDesignV2 {
                    id: comp_id,
                    name: cname,
                    category: cat,
                    subtype: sub.to_string(),
                    material_family: mat_fam,
                    process_id: proc_id.to_string(),
                    intensity_bp: inten,
                    tuning_bp: tune,
                    is_baseline_gen0: false,
                    stage: ComponentDevStage::Certified,
                    revision: 1,
                    tests_run: 1,
                    empirical_fit_bp: 10_000,
                    predicted_specs: specs.clone(),
                    measured_specs: Some(specs),
                    last_report: None,
                    patent_id: None,
                    built_units: 0,
                    created_day: now_day,
                },
            );
        }
    }
}

// ============================= 7. Authoritative Command Handlers =============================

pub fn set_active_rd_frontiers(
    world: &mut WorldV2,
    corp_id: &str,
    frontiers: Vec<String>,
    monthly_budget_per_frontier: Milli,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到企业: {corp_id}")));
    }
    if monthly_budget_per_frontier.raw() < 0
        || monthly_budget_per_frontier > Milli::from_int(5_000)
    {
        return Err(CoreError::InvalidAction(
            "单战线月度基础科研预算须在 0 ..= 5000 信用币之间".into(),
        ));
    }

    let mut parsed = Vec::new();
    for raw in &frontiers {
        let f = TechFrontier::parse(raw).ok_or_else(|| {
            CoreError::InvalidAction(format!(
                "未知核心科研战线 `{raw}`（可选：KeelGravityMaterials, MagneticTorchPropulsion, ThermalSuperconductors, FireControlSupercomputing, HeavyNavalOrdnance, ClosedLoopBiosphere）"
            ))
        })?;
        if !parsed.contains(&f) {
            parsed.push(f);
        }
    }
    if !parsed.is_empty() && monthly_budget_per_frontier < Milli::from_int(20) {
        return Err(CoreError::InvalidAction(
            "开启前沿科研战线时，单战线基础月经费至少为 20 信用币".into(),
        ));
    }

    let plan = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .entry(corp_id.to_string())
        .or_default();
    plan.active_frontiers = parsed.clone();
    plan.monthly_budget_per_frontier = monthly_budget_per_frontier;
    let quote = plan.quote();
    plan.last_month_org_multiplier = quote.org_multiplier;
    plan.last_month_required_cost = quote.total_monthly_required;

    if parsed.is_empty() {
        return Ok(format!(
            "已暂停多战线前沿攻关（前沿实验室维护费 {}/月）",
            fmt_milli(quote.frontier_maintenance_cost)
        ));
    }
    let names: Vec<&str> = parsed.iter().map(|f| f.label_zh()).collect();
    let zone_note = if quote.active_count <= 2 {
        "处于 1–2 项黄金专精效率区 (1×)"
    } else {
        "触发跨战线组织协调平方递增惩罚！"
    };
    Ok(format!(
        "配置前沿科研战线 ({} 项：{}) · 组织成本倍率 {}× ({}) · 预计月度总研发支出 {}（含前沿维护 {}）",
        quote.active_count,
        names.join("、"),
        quote.org_multiplier,
        zone_note,
        fmt_milli(quote.total_monthly_required),
        fmt_milli(quote.frontier_maintenance_cost),
    ))
}

pub fn publish_patent_listing(
    world: &mut WorldV2,
    corp_id: &str,
    frontier_or_patent_id: String,
    license_mode: String,
    upfront_fee: Milli,
    per_hull_royalty: Milli,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let mode = PatentListingMode::parse(&license_mode).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "无效专利挂牌模式 `{license_mode}`（可选：per_hull, regional_exclusive, buyout）"
        ))
    })?;
    if upfront_fee.raw() < 0 || per_hull_royalty.raw() < 0 {
        return Err(CoreError::InvalidAction(
            "专利首付许可费与单船版税不得为负数".into(),
        ));
    }
    if upfront_fee.raw() == 0 && per_hull_royalty.raw() == 0 {
        return Err(CoreError::InvalidAction(
            "专利挂牌至少需设定首付许可费或单船计件版税之一".into(),
        ));
    }

    let (frontier, tech_gen, title) = if let Some(f) = TechFrontier::parse(&frontier_or_patent_id)
    {
        let own_gen = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(corp_id)
            .and_then(|p| p.frontiers.get(&f))
            .map(|fp| fp.own_gen)
            .unwrap_or(1);
        if own_gen < 2 {
            return Err(CoreError::InvalidAction(format!(
                "本厂「{}」尚处 Gen.1 基础代，须自研突破至 Gen.2 及以上方可向星际专利交易所挂牌授权",
                f.label_zh()
            )));
        }
        (
            f,
            own_gen,
            format!("{} Gen.{} 核心专利包", f.label_zh(), own_gen),
        )
    } else {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到企业: {corp_id}")))?;
        let pat = corp
            .science
            .patents
            .get(frontier_or_patent_id.trim())
            .ok_or_else(|| {
                CoreError::InvalidAction(format!(
                    "找不到前沿方向或已注册专利 ID: `{frontier_or_patent_id}`"
                ))
            })?;
        let mapped_frontier = if pat.target_kind == "component" {
            corp.science
                .components
                .get(&pat.target_id)
                .map(|c| TechFrontier::from_component_category(c.category))
                .unwrap_or(TechFrontier::KeelGravityMaterials)
        } else if pat.target_id == "proc_cryo_thermal" {
            TechFrontier::ThermalSuperconductors
        } else if pat.target_id == "proc_mil_spec" {
            TechFrontier::HeavyNavalOrdnance
        } else {
            TechFrontier::KeelGravityMaterials
        };
        let derived_gen = if pat.innovation_score_bp >= 13_000 {
            4
        } else if pat.innovation_score_bp >= 11_800 {
            3
        } else {
            2
        };
        (mapped_frontier, derived_gen, pat.title.clone())
    };

    let pub_gen = world
        .contracts
        .patent_ecosystem
        .public_pool_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    let gal_gen = world
        .contracts
        .patent_ecosystem
        .galactic_frontier_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    if tech_gen <= pub_gen {
        return Err(CoreError::InvalidAction(format!(
            "反专利敲诈保护：Gen.{} 「{}」已落后银河前沿 (Gen.{}) 两代及以上，属公共参照池技术，不可挂牌收取垄断版税",
            tech_gen,
            frontier.label_zh(),
            gal_gen
        )));
    }

    let max_upfront = Milli::from_int((tech_gen as i64) * 900);
    let max_royalty = Milli::from_int((tech_gen as i64) * 160);
    if upfront_fee > max_upfront || per_hull_royalty > max_royalty {
        return Err(CoreError::InvalidAction(format!(
            "挂牌要价超出全银河船厂/部件商承受上限（Gen.{} 合理首付上限 {}，单船版税上限 {}）",
            tech_gen,
            fmt_milli(max_upfront),
            fmt_milli(max_royalty)
        )));
    }

    let effective_royalty = if mode == PatentListingMode::Buyout {
        Milli::ZERO
    } else {
        per_hull_royalty
    };

    // Replace any older active listing by the same corp on the same source/frontier
    for old in world.contracts.patent_ecosystem.listings.values_mut() {
        if old.owner_house_id.is_none()
            && old.owner_corp_id == corp_id
            && old.frontier == frontier
            && old.active
        {
            old.active = false;
        }
    }

    let listing_id = world.contracts.patent_ecosystem.alloc_id("plst");
    let now_day = world.clock.day;
    let corp_disp = world.corps.get(corp_id).map(|c| c.name.clone());
    let mut listing = PublishedPatentListing {
        id: listing_id.clone(),
        owner_corp_id: corp_id.to_string(),
        owner_house_id: None,
        owner_display_name: corp_disp,
        source_id: frontier_or_patent_id.trim().to_string(),
        title: title.clone(),
        frontier,
        tech_gen,
        mode,
        upfront_fee,
        per_hull_royalty: effective_royalty,
        active: true,
        in_public_pool: false,
        bought_out_by: None,
        regional_polity_id: None,
        licensed_entities: BTreeSet::new(),
        hulls_royalty_collected: 0,
        last_month_royalties: Milli::ZERO,
        total_upfront_earned: Milli::ZERO,
        total_royalties_earned: Milli::ZERO,
        created_day: now_day,
    };

    // Check immediate upfront licensee adoption by solvent ComponentVendors in this domain!
    let mut upfront_collected = Milli::ZERO;
    let mut adopter_names = Vec::new();
    let candidate_vendors: Vec<(String, String, AccountId, String, u8)> = world
        .contracts
        .patent_ecosystem
        .vendors
        .values()
        .filter(|v| {
            v.serves_frontier(frontier)
                && (!v.is_full_buyout() || v.equity_holder_corp.as_deref() != Some(corp_id))
                && v.tech_gen <= tech_gen
        })
        .map(|v| {
            (
                v.id.clone(),
                v.name.clone(),
                v.account_id(),
                v.home_polity_id.clone(),
                v.tech_gen,
            )
        })
        .collect();

    for (vid, vname, vacc, v_home_pid, v_gen) in candidate_vendors {
        let v_cash = world.ledger.balance(&vacc);
        let reserve = Milli::from_int(300);
        if upfront_fee.raw() > 0 && v_cash < upfront_fee + reserve {
            continue;
        }
        // Only adopt if listing is superior or equal-frontier commercial standard
        if v_gen > tech_gen {
            continue;
        }
        if upfront_fee.raw() > 0 {
            world.ledger.transfer(
                vacc,
                AccountId::Corp(corp_id.to_string()),
                upfront_fee,
                format!("patent_listing_upfront:{listing_id}:{vid}"),
                None,
            )?;
            upfront_collected += upfront_fee;
            listing.total_upfront_earned += upfront_fee;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_revenue_acc += upfront_fee;
                c.science.royalties_this_month += upfront_fee;
            }
            if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                v.monthly_royalty_paid_acc += upfront_fee;
            }
        }
        listing.licensed_entities.insert(format!("vendor:{vid}"));
        adopter_names.push(vname.clone());

        if mode == PatentListingMode::Buyout {
            listing.bought_out_by = Some(vname);
            listing.active = false;
            if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                v.tech_gen = v.tech_gen.max(tech_gen);
            }
            break;
        } else if mode == PatentListingMode::RegionalExclusive {
            listing.regional_polity_id = Some(v_home_pid);
            break;
        }
    }

    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_to_corp += upfront_collected;
    world
        .contracts
        .patent_ecosystem
        .cumulative_patent_royalties_to_corp += upfront_collected;
    world
        .contracts
        .patent_ecosystem
        .listings
        .insert(listing_id.clone(), listing);

    let adopt_msg = if adopter_names.is_empty() {
        "已挂牌开放全星系民船厂与部件商签约结算".to_string()
    } else {
        format!(
            "首批签约方 [{}] 当场实付首付许可金 {}",
            adopter_names.join("、"),
            fmt_milli(upfront_collected)
        )
    };
    Ok(format!(
        "星际专利挂牌成功 `{listing_id}`：「{title}」[{}] · 首付 {} + 单船版税 {} · {adopt_msg}",
        mode.label_zh(),
        fmt_milli(upfront_fee),
        fmt_milli(effective_royalty),
    ))
}

/// --- [p4a-workshop-voyager] Publish a high-gen Chartered Voyager House's bespoke deep-space patent onto `PatentExchange` ---
pub fn publish_voyager_house_patent_listing(
    world: &mut WorldV2,
    house_id: &str,
    house_name: &str,
    variant_code: &str,
    title: String,
    frontier: TechFrontier,
    tech_gen: u8,
) -> Option<String> {
    ensure_patent_ecosystem_initialized(world);
    let clamped_gen = tech_gen.clamp(2, MAX_TECH_GEN);
    let pub_gen = world
        .contracts
        .patent_ecosystem
        .public_pool_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    if clamped_gen <= pub_gen {
        return None;
    }

    // Deactivate older active listing by the same Voyager House on the same frontier
    for old in world.contracts.patent_ecosystem.listings.values_mut() {
        if old.owner_house_id.as_deref() == Some(house_id) && old.frontier == frontier && old.active
        {
            old.active = false;
        }
    }

    let listing_id = world.contracts.patent_ecosystem.alloc_id("plst");
    let upfront_fee = Milli::from_int((clamped_gen as i64) * 140);
    let per_hull_royalty = Milli::from_int((clamped_gen as i64) * 38);
    let listing = PublishedPatentListing {
        id: listing_id.clone(),
        owner_corp_id: String::new(),
        owner_house_id: Some(house_id.to_string()),
        owner_display_name: Some(format!("特许远洋世家「{house_name}」")),
        source_id: variant_code.to_string(),
        title,
        frontier,
        tech_gen: clamped_gen,
        mode: PatentListingMode::PerHull,
        upfront_fee,
        per_hull_royalty,
        active: true,
        in_public_pool: false,
        bought_out_by: None,
        regional_polity_id: None,
        licensed_entities: BTreeSet::new(),
        hulls_royalty_collected: 0,
        last_month_royalties: Milli::ZERO,
        total_upfront_earned: Milli::ZERO,
        total_royalties_earned: Milli::ZERO,
        created_day: world.clock.day,
    };
    world
        .contracts
        .patent_ecosystem
        .listings
        .insert(listing_id.clone(), listing);
    let cur_gal = world
        .contracts
        .patent_ecosystem
        .galactic_frontier_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    if clamped_gen > cur_gal {
        world
            .contracts
            .patent_ecosystem
            .galactic_frontier_gen
            .insert(frontier, clamped_gen);
    }
    Some(listing_id)
}

/// Deactivate all active `PatentExchange` listings owned by `house_id` upon bankruptcy dissolution
/// so closed `AccountId::NobleHouse(house_id)` accounts stay strictly closed (SFC I4).
pub fn deactivate_voyager_house_patents(world: &mut WorldV2, house_id: &str) {
    for l in world.contracts.patent_ecosystem.listings.values_mut() {
        if l.owner_house_id.as_deref() == Some(house_id) {
            l.active = false;
        }
    }
    let prefix = format!("voyager:{house_id}:");
    for lic in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
        if lic.vendor_id.starts_with(&prefix) || lic.vendor_id == format!("voyager:{house_id}") {
            lic.per_hull_royalty = Milli::ZERO;
        }
    }
}

pub fn license_vendor_patent(
    world: &mut WorldV2,
    corp_id: &str,
    vendor_id: String,
    license_mode: String,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let mode = VendorLicenseMode::parse(&license_mode).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "无效部件商专利引进模式 `{license_mode}`（可选：single_hull, per_hull, exclusive）"
        ))
    })?;

    // --- [p4a-workshop-voyager] Support licensing bespoke deep-space Voyager House patents on `PatentExchange` (`Corp -> NobleHouse`) ---
    let trimmed_target = vendor_id.trim();
    let voyager_listing_opt = if let Some(hid) = trimmed_target.strip_prefix("voyager:") {
        let clean_hid = hid.split(':').next().unwrap_or(hid).trim();
        world
            .contracts
            .patent_ecosystem
            .listings
            .values()
            .filter(|l| l.active && !l.in_public_pool && l.owner_house_id.as_deref() == Some(clean_hid))
            .max_by_key(|l| l.tech_gen)
            .cloned()
    } else {
        world
            .contracts
            .patent_ecosystem
            .listings
            .get(trimmed_target)
            .filter(|l| l.active && !l.in_public_pool && l.owner_house_id.is_some())
            .cloned()
    };

    if let Some(v_listing) = voyager_listing_opt {
        let house_id = v_listing.owner_house_id.clone().unwrap();
        let house_alive = world
            .governance
            .voyager_book
            .charters
            .get(&house_id)
            .is_some_and(|r| !matches!(r.state, crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }));
        if !house_alive {
            return Err(CoreError::InvalidAction(
                "该特许远洋行商世家皇状已注销清算，对应专利不再接受新签约".into(),
            ));
        }
        if !world.corps.contains_key(corp_id) {
            return Err(CoreError::InvalidAction(format!("找不到企业: {corp_id}")));
        }
        let (upfront_fee, per_hull_royalty) = match mode {
            VendorLicenseMode::SingleHull => (
                v_listing.upfront_fee.mul_bp(7_000).max(Milli::from_int(60)),
                Milli::ZERO,
            ),
            VendorLicenseMode::PerHull => (v_listing.upfront_fee, v_listing.per_hull_royalty),
            VendorLicenseMode::Exclusive => (
                Milli(v_listing.upfront_fee.raw().saturating_mul(3)),
                Milli::ZERO,
            ),
        };
        let corp_acc = AccountId::Corp(corp_id.to_string());
        let house_acc = AccountId::NobleHouse(house_id.clone());
        if upfront_fee.raw() > 0 {
            let have = world.ledger.balance(&corp_acc);
            if have < upfront_fee {
                return Err(CoreError::InvalidAction(format!(
                    "公司现金不足：引进远洋世家专利「{}」需首付 {}，当前现金 {}",
                    v_listing.title,
                    fmt_milli(upfront_fee),
                    fmt_milli(have)
                )));
            }
            world.ledger.transfer(
                corp_acc,
                house_acc,
                upfront_fee,
                format!("license_voyager_patent:{}:{house_id}", v_listing.id),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_rd_acc += upfront_fee;
            }
        }
        if let Some(l_mut) = world
            .contracts
            .patent_ecosystem
            .listings
            .get_mut(&v_listing.id)
        {
            l_mut.licensed_entities.insert(format!("corp:{corp_id}"));
            l_mut.total_upfront_earned += upfront_fee;
            if mode == VendorLicenseMode::Exclusive {
                l_mut.bought_out_by = world.corps.get(corp_id).map(|c| c.name.clone());
                l_mut.active = false;
            }
        }
        let v_key = format!("voyager:{house_id}:{}", v_listing.id);
        for old in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
            if old.corp_id == corp_id && old.vendor_id == v_key {
                old.active = false;
            }
        }
        let lic_id = world.contracts.patent_ecosystem.alloc_id("vlic");
        let remaining_hulls = match mode {
            VendorLicenseMode::SingleHull => Some(1),
            VendorLicenseMode::PerHull | VendorLicenseMode::Exclusive => None,
        };
        let disp_name = v_listing
            .owner_display_name
            .clone()
            .unwrap_or_else(|| format!("远洋世家({house_id})"));
        world
            .contracts
            .patent_ecosystem
            .corp_vendor_licenses
            .push(CorpVendorLicense {
                id: lic_id.clone(),
                corp_id: corp_id.to_string(),
                vendor_id: v_key,
                vendor_name: disp_name.clone(),
                frontiers: vec![v_listing.frontier],
                licensed_gen: v_listing.tech_gen,
                mode,
                upfront_paid: upfront_fee,
                per_hull_royalty,
                remaining_hulls,
                total_royalties_paid: Milli::ZERO,
                active: true,
                acquired_day: world.clock.day,
            });
        sync_corp_frontier_unlocks(world, corp_id);
        return Ok(format!(
            "成功向{}签约引进深空实测专利「{}」(Gen.{} · `{lic_id}` [{}]) · 实付首付版税 {}，单船版税 {}",
            disp_name,
            v_listing.title,
            v_listing.tech_gen,
            mode.label_zh(),
            fmt_milli(upfront_fee),
            fmt_milli(per_hull_royalty),
        ));
    }

    let vid = normalize_vendor_id(&vendor_id);

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到企业: {corp_id}")))?;

    let (
        vname,
        vacc,
        v_home_pid,
        v_gen,
        frontiers,
        upfront_fee,
        per_hull_royalty,
        embargoed_by_rival,
        exclusive_blocked,
    ) = {
        let vendor = world
            .contracts
            .patent_ecosystem
            .vendors
            .get(&vid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到专业部件巨头: `{vid}`")))?;
        let now_month = world.clock.month_index();
        let is_foreign = vendor.home_polity_id != host_polity;
        let at_war = is_foreign
            && matches!(
                world
                    .polities
                    .get(&host_polity)
                    .and_then(|p| p.diplomacy.get(&vendor.home_polity_id)),
                Some(DiplomaticState::War { .. })
            );
        let corp_owns =
            vendor.is_full_buyout() && vendor.equity_holder_corp.as_deref() == Some(corp_id);
        let embargoed = !corp_owns && ((vendor.embargo_foreign && is_foreign) || at_war);
        let excl_blocked = vendor
            .exclusive_licensee_corp
            .as_deref()
            .is_some_and(|holder| holder != corp_id && now_month < vendor.exclusive_until_month);
        let mut fs = vec![vendor.primary_frontier];
        if let Some(sf) = vendor.secondary_frontier {
            fs.push(sf);
        }
        let (upfront, royalty) = vendor.license_fee_quote(corp_id, mode);
        (
            vendor.name.clone(),
            vendor.account_id(),
            vendor.home_polity_id.clone(),
            vendor.tech_gen,
            fs,
            upfront,
            royalty,
            embargoed,
            excl_blocked,
        )
    };

    if embargoed_by_rival {
        return Err(CoreError::InvalidAction(format!(
            "跨国技术禁运：「{vname}」(母国 {v_home_pid}) 当前对本国实施战时/垄断禁运；请改签同赛道替代物理流派部件商或启用公共参照池/本国保底工艺！"
        )));
    }
    if exclusive_blocked {
        return Err(CoreError::InvalidAction(format!(
            "「{vname}」当前处于排他独占授权期内，请改选同领域另一物理流派部件巨头"
        )));
    }

    let corp_acc = AccountId::Corp(corp_id.to_string());
    if upfront_fee.raw() > 0 {
        let have = world.ledger.balance(&corp_acc);
        if have < upfront_fee {
            return Err(CoreError::InvalidAction(format!(
                "公司现金不足：引进「{vname}」专利需首付 {}，当前现金 {}",
                fmt_milli(upfront_fee),
                fmt_milli(have)
            )));
        }
        world.ledger.transfer(
            corp_acc,
            vacc,
            upfront_fee,
            format!("license_vendor_patent:{vid}:{}", mode.as_str()),
            None,
        )?;
        if let Some(c) = world.corps.get_mut(corp_id) {
            c.monthly_rd_acc += upfront_fee;
        }
    }

    let now_month = world.clock.month_index();
    let now_day = world.clock.day;
    let lic_id = world.contracts.patent_ecosystem.alloc_id("vlic");
    if let Some(vendor) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
        vendor.monthly_revenue_acc += upfront_fee;
        if mode == VendorLicenseMode::Exclusive {
            vendor.exclusive_licensee_corp = Some(corp_id.to_string());
            vendor.exclusive_until_month = now_month + 24;
        }
    }

    // Deactivate older licenses from the same vendor for this corp
    for old in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
        if old.corp_id == corp_id && old.vendor_id == vid {
            old.active = false;
        }
    }

    let remaining_hulls = match mode {
        VendorLicenseMode::SingleHull => Some(1),
        VendorLicenseMode::PerHull | VendorLicenseMode::Exclusive => None,
    };
    let frontier_labels: Vec<&str> = frontiers.iter().map(|f| f.label_zh()).collect();

    world
        .contracts
        .patent_ecosystem
        .corp_vendor_licenses
        .push(CorpVendorLicense {
            id: lic_id.clone(),
            corp_id: corp_id.to_string(),
            vendor_id: vid,
            vendor_name: vname.clone(),
            frontiers,
            licensed_gen: v_gen,
            mode,
            upfront_paid: upfront_fee,
            per_hull_royalty,
            remaining_hulls,
            total_royalties_paid: Milli::ZERO,
            active: true,
            acquired_day: now_day,
        });

    sync_corp_frontier_unlocks(world, corp_id);
    let keel_list: Vec<&str> = world
        .contracts
        .patent_ecosystem
        .unlocked_keel_materials(corp_id)
        .into_iter()
        .map(KeelMaterialTier::label_zh)
        .collect();

    Ok(format!(
        "成功签约引进「{vname}」Gen.{v_gen} 专精专利 `{lic_id}` [{}]（覆盖：{}）· 实付首付 {}，单船版税 {} · 当前可用承力龙骨：[{}]",
        mode.label_zh(),
        frontier_labels.join("、"),
        fmt_milli(upfront_fee),
        fmt_milli(per_hull_royalty),
        keel_list.join(" / "),
    ))
}

pub fn acquire_vendor_equity(
    world: &mut WorldV2,
    corp_id: &str,
    vendor_id: String,
    target_share_bp: u16,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let vid = normalize_vendor_id(&vendor_id);
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到企业: {corp_id}")));
    }
    let valid_band = (1_000..=4_900).contains(&target_share_bp) || target_share_bp == 10_000;
    if !valid_band {
        return Err(CoreError::InvalidAction(format!(
            "目标持股比例 `{target_share_bp} bp` 不符合星际部件商资本章程：仅允许「参股共生 (1000..=4900 bp = 10%–49%)」或「全资控股吞并 (10000 bp = 100%)」"
        )));
    }

    let (vname, vacc, v_home_pid, cur_bp, holder, cost) = {
        let vendor = world
            .contracts
            .patent_ecosystem
            .vendors
            .get(&vid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到专业部件巨头: `{vid}`")))?;
        if let Some(ref existing_holder) = vendor.equity_holder_corp {
            if existing_holder != corp_id {
                return Err(CoreError::InvalidAction(format!(
                    "「{}」已被其他财团参股/控股",
                    vendor.name
                )));
            }
        }
        if target_share_bp <= vendor.corp_equity_bp {
            return Err(CoreError::InvalidAction(format!(
                "当前已持有「{}」{} bp 股权，目标股权须高于现持比例",
                vendor.name, vendor.corp_equity_bp
            )));
        }
        let v_cash = world.ledger.balance(&vendor.account_id());
        let cost = vendor.equity_acquisition_cost(target_share_bp, v_cash);
        (
            vendor.name.clone(),
            vendor.account_id(),
            vendor.home_polity_id.clone(),
            vendor.corp_equity_bp,
            vendor.equity_holder_corp.clone(),
            cost,
        )
    };
    let _ = holder;

    let corp_acc = AccountId::Corp(corp_id.to_string());
    let have = world.ledger.balance(&corp_acc);
    if have < cost {
        return Err(CoreError::InvalidAction(format!(
            "公司现金不足：收购「{vname}」股权 ({cur_bp} -> {target_share_bp} bp) 需 {}，当前现金 {}",
            fmt_milli(cost),
            fmt_milli(have)
        )));
    }

    // 50% primary capital injection into Vendor NpcEco, 50% secondary buyout paid to private founder Households!
    let to_vendor = cost.mul_bp(5_000);
    let to_founders = cost - to_vendor;
    if to_vendor.raw() > 0 {
        world.ledger.transfer(
            corp_acc.clone(),
            vacc,
            to_vendor,
            format!("vendor_equity_primary_injection:{vid}:{target_share_bp}bp"),
            None,
        )?;
    }
    if to_founders.raw() > 0 {
        world.ledger.transfer(
            corp_acc,
            AccountId::Households(v_home_pid),
            to_founders,
            format!("vendor_equity_founder_buyout:{vid}:{target_share_bp}bp"),
            None,
        )?;
    }

    let v_gen = if let Some(vendor) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
        vendor.corp_equity_bp = target_share_bp;
        vendor.equity_holder_corp = Some(corp_id.to_string());
        if target_share_bp >= 10_000 {
            vendor.mil_spec_gen = vendor.mil_spec_gen.max(vendor.tech_gen);
        }
        vendor.tech_gen
    } else {
        1
    };

    sync_corp_frontier_unlocks(world, corp_id);

    if target_share_bp >= 10_000 {
        Ok(format!(
            "全资吞并「{vname}」(100% 控股 · Gen.{v_gen})，实付收购金 {}！已直接解锁该流派全部技术与对外禁运权，但将触发独立民船厂/外国避险转单 (-45% 民用量产喂研发速度)、集团管理阻尼与每月 {} 皇室反垄断税",
            fmt_milli(cost),
            fmt_milli(Milli::from_int(ANTI_MONOPOLY_LEVY_PER_VENDOR_CR)),
        ))
    } else {
        Ok(format!(
            "战略参股「{vname}」({}.{}% 共生股权 · Gen.{v_gen})，实付注资/购股款 {}！享按股比月度现金分红、专利授权 -25% 折扣与优先供货，且 100% 保留全球独立民船订单飞轮",
            target_share_bp / 100,
            (target_share_bp % 100) / 10,
            fmt_milli(cost),
        ))
    }
}

pub fn toggle_vendor_export_embargo(
    world: &mut WorldV2,
    corp_id: &str,
    vendor_id: String,
    embargo_foreign: bool,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let vid = normalize_vendor_id(&vendor_id);
    let vendor = world
        .contracts
        .patent_ecosystem
        .vendors
        .get_mut(&vid)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到专业部件巨头: `{vid}`")))?;
    if !vendor.is_full_buyout() || vendor.equity_holder_corp.as_deref() != Some(corp_id) {
        return Err(CoreError::InvalidAction(format!(
            "仅 100% 全资控股「{}」后方可强制下达跨国技术禁运令（当前持股 {} bp）",
            vendor.name, vendor.corp_equity_bp
        )));
    }
    vendor.embargo_foreign = embargo_foreign;
    let status = if embargo_foreign {
        "已开启对外国禁运（敌国/外国船厂将被迫转向替代物理流派或本国低效保底工艺）"
    } else {
        "已解除对外国禁运（恢复跨国商业供货）"
    };
    Ok(format!("「{}」跨国出口管制更新：{status}", vendor.name))
}

// ============================= 8. Monthly Macro Settlement Loop =============================

pub fn settle_patent_ecosystem_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let mut notes = Vec::new();
    world.contracts.patent_ecosystem.months_settled = world
        .contracts
        .patent_ecosystem
        .months_settled
        .saturating_add(1);

    world
        .contracts
        .patent_ecosystem
        .last_month_anti_monopoly_levy = Milli::ZERO;
    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_to_corp = Milli::ZERO;
    world
        .contracts
        .patent_ecosystem
        .last_month_vendor_dividends_to_corp = Milli::ZERO;
    for listing in world.contracts.patent_ecosystem.listings.values_mut() {
        listing.last_month_royalties = Milli::ZERO;
    }

    // Step 1: Settle Multi-Frontier Quadratic R&D for each Corp (`Corp -> Households`)
    notes.extend(settle_corp_multi_frontier_rd_month(world)?);

    // Step 2: Settle Corp per-hull royalties owed on newly started Corp shipyard jobs using licensed vendor tech
    settle_corp_vendor_license_hull_royalties(world)?;

    // Step 3: Settle 3-Tier Supply Flywheel (`CivilianDemandRegistry` -> `ComponentVendors` + `PatentExchange` per-hull royalties)
    notes.extend(settle_civilian_demand_and_patent_royalties_month(world)?);

    // Step 4: Settle ComponentVendor P&L, tax, 25%-45% R&D reinvestment (`isqrt` + civilian sample bonus), and shareholder dividends
    notes.extend(settle_vendors_pnl_rd_and_dividends_month(world)?);

    // Step 5: Settle Imperial Anti-Monopoly Levy on 100%-annexed vendors (`Corp -> Polity`)
    notes.extend(settle_imperial_anti_monopoly_levy_month(world)?);

    // Step 6: Recompute galactic frontier & `>= 2`-gen public reference pool diffusion
    notes.extend(recompute_galactic_frontier_and_public_pool(world));

    Ok(notes)
}

fn settle_corp_multi_frontier_rd_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        let (host_pid, wage_reserve) = {
            let Some(c) = world.corps.get(&cid) else {
                continue;
            };
            let active_opex = crate::v2::vic3_economy::fixed_operating_costs(c, false).2;
            let reserve = (Milli(active_opex.raw().saturating_mul(2)) + c.wages_payable)
                .max(Milli::from_int(200));
            (c.host_polity_id.clone(), reserve)
        };

        let quote = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .entry(cid.clone())
            .or_default()
            .quote();

        if quote.active_count == 0 && quote.frontier_maintenance_cost == Milli::ZERO {
            if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
                plan.last_month_org_multiplier = 1;
                plan.last_month_required_cost = Milli::ZERO;
                plan.last_month_paid_cost = Milli::ZERO;
                plan.last_month_maintenance_paid = Milli::ZERO;
                plan.last_month_funded_frontiers.clear();
                plan.last_month_stalled_frontiers.clear();
            }
            continue;
        }

        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid);
        let mut avail = (world.ledger.balance(&corp_acc) - wage_reserve).max(Milli::ZERO);
        let mut total_paid = Milli::ZERO;

        // 1) Pay frontier cleanroom maintenance first (bounded by avail cash; zero money creation!)
        let maint_paid = quote.frontier_maintenance_cost.min(avail);
        if maint_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                hh_acc.clone(),
                maint_paid,
                "frontier_lab_maintenance_payroll",
                None,
            )?;
            avail -= maint_paid;
            total_paid += maint_paid;
        }

        // 2) Fund active frontiers in priority order at `per_frontier_escalated_cost = B * [1 + max(0, N-2)^2]`
        let active_list = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(&cid)
            .map(|p| p.active_frontiers.clone())
            .unwrap_or_default();

        let mut funded = Vec::new();
        let mut stalled = Vec::new();
        let mut breakthroughs: Vec<(TechFrontier, u8)> = Vec::new();

        for frontier in active_list {
            let cost_needed = quote.per_frontier_escalated_cost;
            if cost_needed.raw() > 0 && avail >= cost_needed {
                world.ledger.transfer(
                    corp_acc.clone(),
                    hh_acc.clone(),
                    cost_needed,
                    format!("frontier_rd_payroll:{}", frontier.as_str()),
                    None,
                )?;
                avail -= cost_needed;
                total_paid += cost_needed;
                funded.push(frontier);

                // Progress depends ONLY on `per_frontier_base_budget` (organizational multiplier > 1x is bureaucratic coordination friction!)
                let b_raw = quote.per_frontier_base_budget.raw() as i128;
                let gain_raw = isqrt_i128(b_raw * 1_000) * 8 + b_raw / 3;
                let gain = Milli(gain_raw.clamp(0, i64::MAX as i128) as i64);

                if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
                    let entry = plan
                        .frontiers
                        .entry(frontier)
                        .or_insert_with(|| CorpFrontierProgress::new(frontier));
                    entry.cumulative_rd_invested += cost_needed;
                    if entry.own_gen < MAX_TECH_GEN {
                        entry.progress += gain;
                        let req = frontier_work_required(entry.own_gen);
                        if entry.progress >= req {
                            entry.progress -= req;
                            entry.own_gen += 1;
                            entry.mil_spec_gen = entry.own_gen;
                            breakthroughs.push((frontier, entry.own_gen));
                        }
                    }
                }
            } else if cost_needed.raw() > 0 {
                stalled.push(frontier);
            }
        }

        if let Some(c) = world.corps.get_mut(&cid) {
            c.monthly_rd_acc += total_paid;
        }
        if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
            plan.last_month_org_multiplier = quote.org_multiplier;
            plan.last_month_required_cost = quote.total_monthly_required;
            plan.last_month_paid_cost = total_paid;
            plan.last_month_maintenance_paid = maint_paid;
            plan.last_month_funded_frontiers = funded;
            plan.last_month_stalled_frontiers = stalled.clone();
        }

        if !stalled.is_empty() {
            let stalled_names: Vec<&str> = stalled.iter().map(|f| f.label_zh()).collect();
            notes.push(format!(
                "科研现金流预警：同时开启 {} 条战线 ({}× 组织成本) 超出安全现金储备，[{}] 本月经费不足暂停推进！建议收缩至 1–2 个专精方向并通过专利交易所补齐短板",
                quote.active_count,
                quote.org_multiplier,
                stalled_names.join("、"),
            ));
        }

        if !breakthroughs.is_empty() {
            sync_corp_frontier_unlocks(world, &cid);
            for (f, new_gen) in breakthroughs {
                let extra = if f == TechFrontier::KeelGravityMaterials && new_gen == 2 {
                    "（已解锁「碳纳米复合承力龙骨」！）"
                } else if f == TechFrontier::KeelGravityMaterials && new_gen >= 3 {
                    "（已解锁顶阶「惯性引力平衡承力网」！）"
                } else {
                    ""
                };
                notes.push(format!(
                    "王牌专精突破：「{}」晋升至 Gen.{}{extra}，可前往星际专利交易所挂牌收取全银河版税！",
                    f.label_zh(),
                    new_gen
                ));
            }
        }
    }

    Ok(notes)
}

fn settle_corp_vendor_license_hull_royalties(world: &mut WorldV2) -> Result<(), CoreError> {
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    for cid in corp_ids {
        let new_job_ids: Vec<String> = world
            .corps
            .get(&cid)
            .map(|c| {
                c.shipyard_jobs
                    .iter()
                    .filter(|j| {
                        !world
                            .contracts
                            .patent_ecosystem
                            .processed_corp_job_ids
                            .contains(&j.id)
                    })
                    .map(|j| j.id.clone())
                    .collect()
            })
            .unwrap_or_default();

        for jid in new_job_ids {
            world
                .contracts
                .patent_ecosystem
                .processed_corp_job_ids
                .insert(jid);

            let lic_indices: Vec<usize> = world
                .contracts
                .patent_ecosystem
                .corp_vendor_licenses
                .iter()
                .enumerate()
                .filter(|(_, l)| l.corp_id == cid && l.active)
                .map(|(i, _)| i)
                .collect();

            for idx in lic_indices {
                let (vid, mode, royalty, rem) = {
                    let l = &world.contracts.patent_ecosystem.corp_vendor_licenses[idx];
                    (
                        l.vendor_id.clone(),
                        l.mode,
                        l.per_hull_royalty,
                        l.remaining_hulls,
                    )
                };
                if mode == VendorLicenseMode::SingleHull {
                    if let Some(r) = rem {
                        let next_r = r.saturating_sub(1);
                        let l = &mut world.contracts.patent_ecosystem.corp_vendor_licenses[idx];
                        l.remaining_hulls = Some(next_r);
                        if next_r == 0 {
                            l.active = false;
                        }
                    }
                } else if mode == VendorLicenseMode::PerHull && royalty.raw() > 0 {
                    let corp_acc = AccountId::Corp(cid.clone());
                    if let Some(rest) = vid.strip_prefix("voyager:") {
                        let mut sp = rest.split(':');
                        let hid = sp.next().unwrap_or("");
                        let lid = sp.next().unwrap_or("");
                        let house_alive = !hid.is_empty()
                            && world
                                .governance
                                .voyager_book
                                .charters
                                .get(hid)
                                .is_some_and(|r| {
                                    !matches!(
                                        r.state,
                                        crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
                                    )
                                });
                        if house_alive {
                            let pay = world.ledger.balance(&corp_acc).min(royalty);
                            if pay.raw() > 0 {
                                world.ledger.transfer(
                                    corp_acc,
                                    AccountId::NobleHouse(hid.to_string()),
                                    pay,
                                    format!("corp_per_hull_voyager_patent_royalty:{hid}:{lid}"),
                                    None,
                                )?;
                                world.contracts.patent_ecosystem.corp_vendor_licenses[idx]
                                    .total_royalties_paid += pay;
                                if let Some(l_mut) =
                                    world.contracts.patent_ecosystem.listings.get_mut(lid)
                                {
                                    l_mut.hulls_royalty_collected += 1;
                                    l_mut.last_month_royalties += pay;
                                    l_mut.total_royalties_earned += pay;
                                }
                            }
                        }
                    } else {
                        let vacc = AccountId::NpcEco(format!("vendor:{vid}"));
                        let pay = world.ledger.balance(&corp_acc).min(royalty);
                        if pay.raw() > 0 {
                            world.ledger.transfer(
                                corp_acc,
                                vacc,
                                pay,
                                format!("corp_per_hull_vendor_royalty:{vid}"),
                                None,
                            )?;
                            world.contracts.patent_ecosystem.corp_vendor_licenses[idx]
                                .total_royalties_paid += pay;
                            if let Some(v) =
                                world.contracts.patent_ecosystem.vendors.get_mut(&vid)
                            {
                                v.monthly_revenue_acc += pay;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn settle_civilian_demand_and_patent_royalties_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let notes = Vec::new();
    let polity_ids: Vec<String> = world
        .polities
        .iter()
        .filter(|(_, p)| !p.defeated)
        .map(|(id, _)| id.clone())
        .collect();

    for pid in polity_ids {
        // Compute organic civilian hull targets from operational planets & population
        let (planet_count, total_pop) = world
            .galaxy
            .planets
            .values()
            .filter(|pl| {
                pl.owner_polity.as_deref() == Some(pid.as_str())
                    && matches!(pl.stage, ColonizationStage::Operational)
            })
            .fold((0u32, 0i64), |(cnt, pop), pl| {
                (cnt + 1, pop + pl.population.max(0))
            });
        if planet_count == 0 {
            continue;
        }

        let pop_factor = (total_pop / 600).clamp(1, 30) as u32;
        let target_hauling = 2 + planet_count * 2 + pop_factor / 2;
        let target_mining = 2 + planet_count + pop_factor / 3;
        let target_solar = 1 + planet_count + pop_factor / 4;
        let target_survey = 1 + (planet_count + 1) / 2;

        // Advance in-build civilian batches & natural hull retirement
        let net_demand = {
            let st = world
                .contracts
                .patent_ecosystem
                .civilian_demand
                .by_polity
                .entry(pid.clone())
                .or_insert_with(|| PolityCivilianDemandState {
                    polity_id: pid.clone(),
                    active_civilian_hulls: 4,
                    ..Default::default()
                });
            st.target_hauling_hulls = target_hauling;
            st.target_mining_hulls = target_mining;
            st.target_solar_hulls = target_solar;
            st.target_survey_hulls = target_survey;

            let mut completed_now = 0u32;
            for batch in &mut st.in_build_batches {
                if batch.months_remaining <= 1 {
                    completed_now += batch.hulls;
                    batch.months_remaining = 0;
                } else {
                    batch.months_remaining -= 1;
                }
            }
            st.in_build_batches.retain(|b| b.months_remaining > 0);
            st.active_civilian_hulls = st.active_civilian_hulls.saturating_add(completed_now);

            // Natural civilian hull wear & replacement cycle (~1 hull retired every 2 months once fleet >= 4)
            st.attrition_counter += 1;
            if st.active_civilian_hulls >= 4 && st.attrition_counter >= 2 {
                st.attrition_counter = 0;
                let retire = (st.active_civilian_hulls / 6).max(1);
                st.active_civilian_hulls = st.active_civilian_hulls.saturating_sub(retire);
            }

            let target_total = st.total_target_hulls();
            let covered = st.active_civilian_hulls.saturating_add(st.in_build_hulls());
            let net = target_total.saturating_sub(covered);
            st.last_month_net_demand = net;
            st.last_month_hulls_ordered = 0;
            st.last_month_vendor_sourced_hulls = 0;
            st.last_month_alt_lineage_diverted_hulls = 0;
            st.last_month_domestic_fallback_hulls = 0;
            st.last_month_private_spend = Milli::ZERO;
            net
        };

        if net_demand == 0 {
            continue;
        }

        // Order up to 4 small civilian hulls per polity per month (funded strictly by local private sector!)
        let to_order = net_demand.min(4);
        let month_idx = (world.clock.month_index() as usize)
            .max(world.contracts.patent_ecosystem.months_settled as usize);

        for slot_i in 0..(to_order as usize) {
            let sector = CivilianShipSector::ALL[(month_idx + slot_i) % 4];
            let req_frontiers = sector.required_frontiers();

            // Private buyer account: DomesticCorpPool (above 1,600 Cr floor) or Households (above 7,500 Cr floor)
            let pool_acc = AccountId::DomesticCorpPool(pid.clone());
            let hh_acc = AccountId::Households(pid.clone());
            let pool_surplus =
                (world.ledger.balance(&pool_acc) - Milli::from_int(1_600)).max(Milli::ZERO);
            let hh_surplus =
                (world.ledger.balance(&hh_acc) - Milli::from_int(7_500)).max(Milli::ZERO);

            let (buyer_acc, buyer_avail) = if pool_surplus >= Milli::from_int(220) {
                (pool_acc, pool_surplus)
            } else if hh_surplus >= Milli::from_int(220) {
                (hh_acc.clone(), hh_surplus)
            } else {
                break;
            };

            let mut hull_spent = Milli::ZERO;
            let mut used_vendor = false;
            let mut diverted_alt = false;
            let mut used_fallback = false;

            for frontier in req_frontiers {
                // Select best available vendor in `frontier` for polity `pid`
                let selection =
                    select_vendor_for_polity_build(world, &pid, frontier, month_idx + slot_i);

                match selection {
                    VendorSelectionOutcome::Selected {
                        vendor_id,
                        part_price,
                        diverted_from_monopoly,
                    } => {
                        let vacc = AccountId::NpcEco(format!("vendor:{vendor_id}"));
                        let cur_buyer_bal = world.ledger.balance(&buyer_acc);
                        if cur_buyer_bal < part_price {
                            continue;
                        }
                        world.ledger.transfer(
                            buyer_acc.clone(),
                            vacc.clone(),
                            part_price,
                            format!("civilian_ship_component:{}:{vendor_id}", sector.label_zh()),
                            None,
                        )?;
                        hull_spent += part_price;
                        used_vendor = true;
                        if diverted_from_monopoly {
                            diverted_alt = true;
                        }

                        if let Some(v) =
                            world.contracts.patent_ecosystem.vendors.get_mut(&vendor_id)
                        {
                            v.monthly_revenue_acc += part_price;
                            v.monthly_civilian_orders_acc += 1;
                        }

                        // Settle per-hull patent royalty if an active superior PublishedPatentListing applies!
                        settle_listing_royalty_on_hull_part(
                            world,
                            &pid,
                            &vendor_id,
                            frontier,
                            &vacc,
                        )?;
                    }
                    VendorSelectionOutcome::DomesticBaselineFallback { fallback_cost } => {
                        // Domestic baseline fallback: local shipyard fabricates heavy baseline parts internally (`buyer -> Households`)
                        let cur_buyer_bal = world.ledger.balance(&buyer_acc);
                        let actual_pay = fallback_cost.min(cur_buyer_bal);
                        if actual_pay.raw() > 0 && buyer_acc != hh_acc {
                            world.ledger.transfer(
                                buyer_acc.clone(),
                                hh_acc.clone(),
                                actual_pay,
                                format!("domestic_baseline_fallback:{}", frontier.as_str()),
                                None,
                            )?;
                            hull_spent += actual_pay;
                        }
                        used_fallback = true;
                    }
                }
            }

            // Local civilian drydock assembly wages (`45 Cr`, `buyer -> Households(pid)`)
            let wage = Milli::from_int(45).min(buyer_avail.saturating_sub_milli(hull_spent));
            if wage.raw() > 0 && buyer_acc != hh_acc && world.ledger.balance(&buyer_acc) >= wage {
                world.ledger.transfer(
                    buyer_acc,
                    hh_acc,
                    wage,
                    "civilian_shipyard_assembly_wages",
                    None,
                )?;
                hull_spent += wage;
            }

            if used_vendor || used_fallback {
                if let Some(st) = world
                    .contracts
                    .patent_ecosystem
                    .civilian_demand
                    .by_polity
                    .get_mut(&pid)
                {
                    st.in_build_batches.push(CivilianInBuildBatch {
                        sector,
                        hulls: 1,
                        months_remaining: 2,
                    });
                    st.last_month_hulls_ordered += 1;
                    st.cumulative_hulls_built += 1;
                    st.last_month_private_spend += hull_spent;
                    if used_vendor {
                        st.last_month_vendor_sourced_hulls += 1;
                    }
                    if diverted_alt {
                        st.last_month_alt_lineage_diverted_hulls += 1;
                        st.cumulative_alt_lineage_hulls += 1;
                    }
                    if used_fallback {
                        st.last_month_domestic_fallback_hulls += 1;
                        st.cumulative_domestic_fallback_hulls += 1;
                    }
                }
            }
        }
    }

    Ok(notes)
}

trait MilliSatSub {
    fn saturating_sub_milli(self, rhs: Milli) -> Milli;
}

impl MilliSatSub for Milli {
    #[inline]
    fn saturating_sub_milli(self, rhs: Milli) -> Milli {
        (self - rhs).max(Milli::ZERO)
    }
}

enum VendorSelectionOutcome {
    Selected {
        vendor_id: String,
        part_price: Milli,
        diverted_from_monopoly: bool,
    },
    DomesticBaselineFallback {
        fallback_cost: Milli,
    },
}

fn select_vendor_for_polity_build(
    world: &WorldV2,
    polity_id: &str,
    frontier: TechFrontier,
    slot_salt: usize,
) -> VendorSelectionOutcome {
    let book = &world.contracts.patent_ecosystem;
    let mut had_monopoly_or_embargo_in_domain = false;
    let mut candidates: Vec<(String, i64, Milli, bool)> = Vec::new();

    let mut domain_idx: usize = 0;
    for v in book.vendors.values() {
        if !v.serves_frontier(frontier) {
            continue;
        }
        let cur_domain_idx = domain_idx;
        domain_idx += 1;
        let owner_host_pid = v
            .equity_holder_corp
            .as_ref()
            .and_then(|cid| world.corps.get(cid))
            .map(|c| c.host_polity_id.as_str());
        let is_foreign_to_owner = owner_host_pid.is_some_and(|hp| hp != polity_id);
        let is_foreign_to_vendor = v.home_polity_id != polity_id;
        let at_war = is_foreign_to_vendor
            && matches!(
                world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.diplomacy.get(&v.home_polity_id)),
                Some(DiplomaticState::War { .. })
            );

        if v.is_full_buyout() {
            had_monopoly_or_embargo_in_domain = true;
        }
        if (v.embargo_foreign && (is_foreign_to_owner || is_foreign_to_vendor)) || at_war {
            had_monopoly_or_embargo_in_domain = true;
            continue;
        }

        // Price-value + dual-sourcing scoring: small civilian yards balance tech_gen against unit part cost
        // and dual-source across independent physics lineages; 100%-annexed conglomerate vendors suffer
        // strong order diversion from rival polities and risk-averse civilian shipbuilders!
        let price_cr = (v.base_part_price.raw() / 1_000).clamp(50, 140);
        let mut score = (v.tech_gen as i64) * 650 + (140 - price_cr) * 28;
        if v.primary_frontier == frontier {
            score += 120;
        }
        if v.is_full_buyout() {
            if is_foreign_to_owner {
                score -= 2_400; // Foreign yards strongly divert to independent lineage!
            } else {
                score -= 1_100; // Domestic independent civilian yards also diversify away!
            }
        }
        let pid_byte = polity_id.as_bytes().last().copied().unwrap_or(0) as usize;
        if (slot_salt + pid_byte + cur_domain_idx) % 2 == 0 {
            score += 360;
        }
        candidates.push((v.id.clone(), score, v.base_part_price, v.is_full_buyout()));
    }

    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if let Some((best_id, _, price, best_is_buyout)) = candidates.first() {
        VendorSelectionOutcome::Selected {
            vendor_id: best_id.clone(),
            part_price: *price,
            diverted_from_monopoly: had_monopoly_or_embargo_in_domain && !*best_is_buyout,
        }
    } else {
        // Every cross-national vendor in this domain is embargoed/at war -> Domestic Baseline Fallback!
        VendorSelectionOutcome::DomesticBaselineFallback {
            fallback_cost: Milli::from_int(112), // +18% cost/mass low-efficiency domestic baseline, ZERO soft-lock!
        }
    }
}

fn settle_listing_royalty_on_hull_part(
    world: &mut WorldV2,
    polity_id: &str,
    vendor_id: &str,
    frontier: TechFrontier,
    vendor_acc: &AccountId,
) -> Result<(), CoreError> {
    let pub_gen = world
        .contracts
        .patent_ecosystem
        .public_pool_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);

    let matching_listing_id = world
        .contracts
        .patent_ecosystem
        .listings
        .values()
        .filter(|l| {
            l.active
                && !l.in_public_pool
                && l.frontier == frontier
                && l.tech_gen > pub_gen
                && l.per_hull_royalty.raw() > 0
                && l.regional_polity_id
                    .as_deref()
                    .map_or(true, |rp| rp == polity_id)
        })
        .max_by_key(|l| l.tech_gen)
        .map(|l| l.id.clone());

    let Some(lid) = matching_listing_id else {
        return Ok(());
    };

    let (owner_corp_id, owner_house_opt, royalty) = {
        let l = &world.contracts.patent_ecosystem.listings[&lid];
        (
            l.owner_corp_id.clone(),
            l.owner_house_id.clone(),
            l.per_hull_royalty,
        )
    };

    let v_bal = world.ledger.balance(vendor_acc);
    let pay = royalty.min((v_bal - Milli::from_int(120)).max(Milli::ZERO));
    if pay.raw() <= 0 {
        return Ok(());
    }

    if let Some(hid) = owner_house_opt {
        let house_alive = world
            .governance
            .voyager_book
            .charters
            .get(&hid)
            .is_some_and(|r| {
                !matches!(
                    r.state,
                    crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
                )
            });
        if !house_alive {
            return Ok(());
        }
        world.ledger.transfer(
            vendor_acc.clone(),
            AccountId::NobleHouse(hid),
            pay,
            format!("voyager_patent_per_hull_royalty:{lid}:{vendor_id}"),
            None,
        )?;
        if let Some(l) = world.contracts.patent_ecosystem.listings.get_mut(&lid) {
            l.licensed_entities.insert(format!("vendor:{vendor_id}"));
            l.hulls_royalty_collected += 1;
            l.last_month_royalties += pay;
            l.total_royalties_earned += pay;
        }
        if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(vendor_id) {
            v.monthly_royalty_paid_acc += pay;
        }
        return Ok(());
    }

    world.ledger.transfer(
        vendor_acc.clone(),
        AccountId::Corp(owner_corp_id.clone()),
        pay,
        format!("patent_per_hull_royalty:{lid}:{vendor_id}"),
        None,
    )?;

    if let Some(l) = world.contracts.patent_ecosystem.listings.get_mut(&lid) {
        l.licensed_entities.insert(format!("vendor:{vendor_id}"));
        l.hulls_royalty_collected += 1;
        l.last_month_royalties += pay;
        l.total_royalties_earned += pay;
    }
    if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(vendor_id) {
        v.monthly_royalty_paid_acc += pay;
    }
    if let Some(c) = world.corps.get_mut(&owner_corp_id) {
        c.monthly_revenue_acc += pay;
        c.science.royalties_this_month += pay;
    }
    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_to_corp += pay;
    world
        .contracts
        .patent_ecosystem
        .cumulative_patent_royalties_to_corp += pay;

    Ok(())
}

fn settle_vendors_pnl_rd_and_dividends_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let vendor_ids: Vec<String> = world
        .contracts
        .patent_ecosystem
        .vendors
        .keys()
        .cloned()
        .collect();

    for vid in vendor_ids {
        let (
            vname,
            vacc,
            home_pid,
            rev,
            royalties_paid,
            civ_orders,
            reinvest_bp,
            equity_bp,
            holder_corp,
            vol_mult_bp,
            damp_bp,
            primary_f,
        ) = {
            let v = &world.contracts.patent_ecosystem.vendors[&vid];
            (
                v.name.clone(),
                v.account_id(),
                v.home_polity_id.clone(),
                v.monthly_revenue_acc,
                v.monthly_royalty_paid_acc,
                v.monthly_civilian_orders_acc,
                v.rd_reinvest_bp,
                v.corp_equity_bp,
                v.equity_holder_corp.clone(),
                v.volume_learning_mult_bp(),
                v.conglomerate_damping_bp(),
                v.primary_frontier,
            )
        };

        let hh_acc = AccountId::Households(home_pid.clone());
        let pol_acc = AccountId::Polity(home_pid.clone());

        // 1) Operating manufacturing payroll (`28%` of revenue -> `Households(home_polity)`)
        let want_opex = rev.mul_bp(2_800);
        let opex_paid = want_opex.min(world.ledger.balance(&vacc));
        if opex_paid.raw() > 0 {
            world.ledger.transfer(
                vacc.clone(),
                hh_acc.clone(),
                opex_paid,
                format!("vendor_manufacturing_payroll:{vid}"),
                None,
            )?;
        }

        let gross_profit = (rev - opex_paid - royalties_paid).max(Milli::ZERO);

        // 2) Corporate income tax (`15%` -> `Polity(home_polity)`)
        let want_tax = gross_profit.mul_bp(VENDOR_PROFIT_TAX_BP);
        let tax_paid = want_tax.min(world.ledger.balance(&vacc));
        if tax_paid.raw() > 0 {
            world.ledger.transfer(
                vacc.clone(),
                pol_acc,
                tax_paid,
                format!("vendor_corporate_tax:{vid}"),
                None,
            )?;
            if let Some(pol) = world.polities.get_mut(&home_pid) {
                pol.last_monthly_tax_revenue += tax_paid;
            }
        }

        let net_profit = (gross_profit - tax_paid).max(Milli::ZERO);

        // 3) Specialized R&D reinvestment (`25%..=45%` of post-tax net profit -> `Households(home_polity)`)
        let working_reserve = Milli::from_int(350);
        let free_cash = (world.ledger.balance(&vacc) - working_reserve).max(Milli::ZERO);
        let rd_spend = net_profit.mul_bp(reinvest_bp as i64).min(free_cash);
        if rd_spend.raw() > 0 {
            world.ledger.transfer(
                vacc.clone(),
                hh_acc.clone(),
                rd_spend,
                format!("vendor_specialized_rd_payroll:{vid}"),
                None,
            )?;
        }

        // 4) Shareholder dividends from post-R&D net profit (`NpcEco -> Corp` proportional to equity_bp + `NpcEco -> Households`)
        // --- [p3-blindbox-century] Sweep excess retained cash above 2,400 Cr capex cushion so vendors never hoard galaxy liquidity over a century ---
        let free_after_rd = (world.ledger.balance(&vacc) - working_reserve).max(Milli::ZERO);
        let excess_retained = (world.ledger.balance(&vacc) - Milli::from_int(2_400)).max(Milli::ZERO);
        let div_pool = ((net_profit - rd_spend)
            .max(Milli::ZERO)
            .mul_bp(VENDOR_DIVIDEND_PAYOUT_BP)
            + excess_retained)
            .min(free_after_rd);
        let mut corp_div_paid = Milli::ZERO;
        if div_pool.raw() > 0 {
            if equity_bp > 0 {
                if let Some(ref cid) = holder_corp {
                    let want_corp_div = div_pool.mul_bp(equity_bp as i64);
                    if want_corp_div.raw() > 0 {
                        world.ledger.transfer(
                            vacc.clone(),
                            AccountId::Corp(cid.clone()),
                            want_corp_div,
                            format!("vendor_equity_dividend:{vid}:{equity_bp}bp"),
                            None,
                        )?;
                        corp_div_paid = want_corp_div;
                        if let Some(c) = world.corps.get_mut(cid) {
                            c.monthly_revenue_acc += want_corp_div;
                        }
                        world
                            .contracts
                            .patent_ecosystem
                            .last_month_vendor_dividends_to_corp += want_corp_div;
                        world
                            .contracts
                            .patent_ecosystem
                            .cumulative_vendor_dividends_to_corp += want_corp_div;
                    }
                }
            }
            let founder_div = (div_pool - corp_div_paid).max(Milli::ZERO);
            if founder_div.raw() > 0 {
                world.ledger.transfer(
                    vacc,
                    hh_acc,
                    founder_div,
                    format!("vendor_private_founder_dividend:{vid}"),
                    None,
                )?;
            }
        }

        // 5) Advance Vendor specialized tech generation (`isqrt` diminishing returns + civilian production sample bonus!)
        let mut upgraded_to: Option<u8> = None;
        if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
            v.last_month_revenue = rev;
            v.last_month_net_profit = net_profit;
            v.last_month_rd_spend = rd_spend;
            v.last_month_civilian_orders = civ_orders;
            v.last_month_corp_dividend = corp_div_paid;
            v.cumulative_civilian_orders += civ_orders as u64;
            v.cumulative_rd_spend += rd_spend;
            v.cumulative_corp_dividends += corp_div_paid;
            v.monthly_revenue_acc = Milli::ZERO;
            v.monthly_royalty_paid_acc = Milli::ZERO;
            v.monthly_civilian_orders_acc = 0;

            if v.tech_gen < MAX_TECH_GEN && (rd_spend.raw() > 0 || civ_orders > 0) {
                let base_rd_work = isqrt_i128((rd_spend.raw() as i128) * 1_000) * 5;
                let raw_sample_work = isqrt_i128((civ_orders as i128) * 1_000_000) * 14;
                let eff_sample_work = (raw_sample_work * (vol_mult_bp as i128)) / 10_000;
                let damped_total =
                    ((base_rd_work + eff_sample_work) * (damp_bp as i128)) / 10_000;
                let gain = Milli(damped_total.clamp(0, i64::MAX as i128) as i64);
                v.rd_progress += gain;
                let req = frontier_work_required(v.tech_gen);
                if v.rd_progress >= req {
                    v.rd_progress -= req;
                    v.tech_gen += 1;
                    if v.corp_equity_bp >= 1_000 {
                        v.mil_spec_gen = v.tech_gen;
                    } else {
                        v.mil_spec_gen = v.tech_gen.saturating_sub(1).max(1);
                    }
                    upgraded_to = Some(v.tech_gen);
                }
            }
        }

        if let Some(new_gen) = upgraded_to {
            // Propagate upgrade to active `per_hull` / `exclusive` Corp licenses on this vendor!
            for lic in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
                if lic.vendor_id == vid
                    && lic.active
                    && matches!(
                        lic.mode,
                        VendorLicenseMode::PerHull | VendorLicenseMode::Exclusive
                    )
                {
                    lic.licensed_gen = lic.licensed_gen.max(new_gen);
                }
            }
            notes.push(format!(
                "跨国部件商技术迭代：「{vname}」凭民船量产经验与研发提留晋升「{}」至 Gen.{new_gen}！",
                primary_f.label_zh()
            ));
        }
    }

    Ok(notes)
}

fn settle_imperial_anti_monopoly_levy_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        let buyout_count = world
            .contracts
            .patent_ecosystem
            .vendors
            .values()
            .filter(|v| v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(cid.as_str()))
            .count() as i64;
        if buyout_count == 0 {
            continue;
        }

        let Some(host_pid) = world.corps.get(&cid).map(|c| c.host_polity_id.clone()) else {
            continue;
        };
        // Escalating anti-monopoly levy: `95 Cr * count * (1 + (count - 1) / 2)`
        let base_levy = Milli::from_int(ANTI_MONOPOLY_LEVY_PER_VENDOR_CR * buyout_count);
        let mult_bp = 10_000 + (buyout_count.saturating_sub(1)) * 2_500;
        let want_levy = base_levy.mul_bp(mult_bp);

        let corp_acc = AccountId::Corp(cid.clone());
        let paid = want_levy.min(world.ledger.balance(&corp_acc));
        if paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc,
                AccountId::Polity(host_pid.clone()),
                paid,
                format!("imperial_anti_monopoly_levy:{buyout_count}_vendors"),
                None,
            )?;
            if let Some(pol) = world.polities.get_mut(&host_pid) {
                pol.last_monthly_tax_revenue += paid;
                pol.last_player_corp_tax += paid;
            }
            world
                .contracts
                .patent_ecosystem
                .last_month_anti_monopoly_levy += paid;
            world
                .contracts
                .patent_ecosystem
                .cumulative_anti_monopoly_levy += paid;
            notes.push(format!(
                "皇室反垄断特别税：全资吞并 {buyout_count} 家跨国部件商，本月向帝国国库实缴反垄断税 {}",
                fmt_milli(paid)
            ));
        }
    }

    Ok(notes)
}

// ============================= 9. Pure-Rust SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFrontierStatus {
    pub id: String,
    pub label_zh: String,
    pub active: bool,
    pub corp_own_gen: u8,
    pub corp_effective_gen: u8,
    pub galactic_frontier_gen: u8,
    pub public_pool_gen: u8,
    pub progress: Milli,
    pub work_required: Milli,
    pub progress_pct: u32,
    pub domestic_fallback_name_zh: String,
    pub domestic_fallback_efficiency_bp: u16,
    pub independent_lineage_count: u8,
    pub stalled_last_month: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRdMultiplierTier {
    pub active_count: u8,
    pub org_multiplier: i64,
    pub projected_monthly_org_cost: Milli,
    pub is_golden_zone: bool,
    pub is_current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewComponentVendor {
    pub id: String,
    pub name: String,
    pub home_polity_id: String,
    pub home_polity_name: String,
    pub primary_frontier: String,
    pub primary_frontier_zh: String,
    pub primary_lineage_id: String,
    pub primary_lineage_zh: String,
    pub secondary_frontier: Option<String>,
    pub secondary_frontier_zh: Option<String>,
    pub secondary_lineage_zh: Option<String>,
    pub tech_gen: u8,
    pub mil_spec_gen: u8,
    pub rd_progress_pct: u32,
    pub rd_reinvest_bp: u16,
    pub cash_balance: Milli,
    pub enterprise_valuation: Milli,
    pub corp_equity_bp: u16,
    pub embargo_foreign: bool,
    pub can_license: bool,
    pub blocked_reason: Option<String>,
    pub volume_learning_mult_bp: i64,
    pub conglomerate_damping_bp: i64,
    pub quote_single_hull_fee: Milli,
    pub quote_per_hull_upfront: Milli,
    pub quote_per_hull_royalty: Milli,
    pub quote_exclusive_fee: Milli,
    pub quote_buy_15pct_cost: Milli,
    pub quote_buy_30pct_cost: Milli,
    pub quote_buy_49pct_cost: Milli,
    pub quote_buy_100pct_cost: Milli,
    pub last_month_revenue: Milli,
    pub last_month_net_profit: Milli,
    pub last_month_rd_spend: Milli,
    pub last_month_civilian_orders: u32,
    pub last_month_corp_dividend: Milli,
    pub cumulative_civilian_orders: u64,
    pub cumulative_corp_dividends: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPublishedPatentListing {
    pub id: String,
    pub owner_corp_id: String,
    #[serde(default)]
    pub owner_house_id: Option<String>,
    #[serde(default)]
    pub owner_display_name: Option<String>,
    pub source_id: String,
    pub title: String,
    pub frontier: String,
    pub frontier_zh: String,
    pub tech_gen: u8,
    pub mode: String,
    pub mode_zh: String,
    pub upfront_fee: Milli,
    pub per_hull_royalty: Milli,
    pub active: bool,
    pub in_public_pool: bool,
    pub bought_out_by: Option<String>,
    pub licensee_count: u32,
    pub hulls_royalty_collected: u64,
    pub last_month_royalties: Milli,
    pub total_upfront_earned: Milli,
    pub total_royalties_earned: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpVendorLicense {
    pub id: String,
    pub vendor_id: String,
    pub vendor_name: String,
    pub frontiers_zh: Vec<String>,
    pub licensed_gen: u8,
    pub mode: String,
    pub mode_zh: String,
    pub upfront_paid: Milli,
    pub per_hull_royalty: Milli,
    pub remaining_hulls: Option<u32>,
    pub total_royalties_paid: Milli,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPolityCivilianDemand {
    pub polity_id: String,
    pub polity_name: String,
    pub target_total_hulls: u32,
    pub target_hauling_hulls: u32,
    pub target_mining_hulls: u32,
    pub target_solar_hulls: u32,
    pub target_survey_hulls: u32,
    pub active_civilian_hulls: u32,
    pub in_build_civilian_hulls: u32,
    pub net_open_demand: u32,
    pub last_month_hulls_ordered: u32,
    pub last_month_vendor_sourced_hulls: u32,
    pub last_month_alt_lineage_diverted_hulls: u32,
    pub last_month_domestic_fallback_hulls: u32,
    pub last_month_private_spend: Milli,
    pub cumulative_hulls_built: u64,
    pub cumulative_alt_lineage_hulls: u64,
    pub cumulative_domestic_fallback_hulls: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewPatentEcosystem {
    pub active_frontiers: Vec<String>,
    pub monthly_budget_per_frontier: Milli,
    pub active_count: u8,
    pub org_cost_multiplier: i64,
    pub base_cost_sum: Milli,
    pub escalated_org_cost: Milli,
    pub frontier_maintenance_cost: Milli,
    pub total_monthly_required_cost: Milli,
    pub last_month_paid_rd_cost: Milli,
    pub stalled_frontiers_zh: Vec<String>,
    pub unlocked_keel_materials: Vec<String>,
    pub unlocked_keel_materials_zh: Vec<String>,
    pub multiplier_ladder: Vec<ViewRdMultiplierTier>,
    pub frontiers: Vec<ViewFrontierStatus>,
    pub vendors: Vec<ViewComponentVendor>,
    pub listings: Vec<ViewPublishedPatentListing>,
    pub corp_vendor_licenses: Vec<ViewCorpVendorLicense>,
    pub civilian_demand: Vec<ViewPolityCivilianDemand>,
    pub anti_monopoly_levy_per_vendor: Milli,
    pub last_month_anti_monopoly_levy: Milli,
    pub cumulative_anti_monopoly_levy: Milli,
    pub last_month_patent_royalties_to_corp: Milli,
    pub cumulative_patent_royalties_to_corp: Milli,
    pub last_month_vendor_dividends_to_corp: Milli,
    pub cumulative_vendor_dividends_to_corp: Milli,
}

pub fn project_patent_ecosystem(world: &WorldV2, seat: &Seat) -> ViewPatentEcosystem {
    let book = &world.contracts.patent_ecosystem;
    let resolved_host_corp = match seat {
        Seat::Corp { corp_id } => Some(corp_id.clone()),
        Seat::Lord { polity_id } => world.host_corp_id_for_polity(polity_id),
        Seat::System => Some(world.player_corp_id.clone()),
    };
    let corp_id: &String = resolved_host_corp
        .as_ref()
        .unwrap_or(&world.player_corp_id);
    let default_plan = CorpFrontierRdPlan::default();
    let plan = book.corp_rd_plans.get(corp_id).unwrap_or(&default_plan);
    let quote = plan.quote();

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.as_str())
        .unwrap_or(world.player_polity_id.as_str());
    let now_month = world.clock.month_index();

    let keels = book.unlocked_keel_materials(corp_id);
    let unlocked_keel_materials = keels
        .iter()
        .map(|k| match k {
            KeelMaterialTier::StandardSteel => "standard_steel".to_string(),
            KeelMaterialTier::CarbonNanoKeel => "carbon_nano_keel".to_string(),
            KeelMaterialTier::InertialGravityMesh => "inertial_gravity_mesh".to_string(),
        })
        .collect();
    let unlocked_keel_materials_zh = keels
        .iter()
        .map(|k| k.label_zh().to_string())
        .collect();

    let mut multiplier_ladder = Vec::new();
    for n in 1u8..=6u8 {
        let mult = compute_rd_org_multiplier(n as usize);
        let proj_cost = Milli(
            plan.monthly_budget_per_frontier
                .raw()
                .saturating_mul(n as i64)
                .saturating_mul(mult),
        );
        multiplier_ladder.push(ViewRdMultiplierTier {
            active_count: n,
            org_multiplier: mult,
            projected_monthly_org_cost: proj_cost,
            is_golden_zone: n <= 2,
            is_current: (quote.active_count as u8) == n,
        });
    }

    let frontiers = TechFrontier::ALL
        .into_iter()
        .map(|f| {
            let fp = plan
                .frontiers
                .get(&f)
                .cloned()
                .unwrap_or_else(|| CorpFrontierProgress::new(f));
            let req = frontier_work_required(fp.own_gen);
            let pct = if fp.own_gen >= MAX_TECH_GEN {
                100
            } else {
                ((fp.progress.raw().max(0) as u128 * 100) / (req.raw().max(1) as u128)).min(100)
                    as u32
            };
            let gal = book.galactic_frontier_gen.get(&f).copied().unwrap_or(2);
            let pub_g = book.public_pool_gen.get(&f).copied().unwrap_or(1);
            let lin_cnt = if book.vendors.is_empty() {
                2
            } else {
                book.vendors
                    .values()
                    .filter(|v| v.serves_frontier(f))
                    .count() as u8
            };
            ViewFrontierStatus {
                id: f.as_str().to_string(),
                label_zh: f.label_zh().to_string(),
                active: plan.active_frontiers.contains(&f),
                corp_own_gen: fp.own_gen,
                corp_effective_gen: book.effective_corp_frontier_gen(corp_id, f),
                galactic_frontier_gen: gal,
                public_pool_gen: pub_g,
                progress: fp.progress,
                work_required: req,
                progress_pct: pct,
                domestic_fallback_name_zh: f.domestic_fallback_name_zh().to_string(),
                domestic_fallback_efficiency_bp: f.domestic_fallback_efficiency_bp(),
                independent_lineage_count: lin_cnt,
                stalled_last_month: plan.last_month_stalled_frontiers.contains(&f),
            }
        })
        .collect();

    let vendors = book
        .vendors
        .values()
        .map(|v| {
            let cash = world.ledger.balance(&v.account_id());
            let req = frontier_work_required(v.tech_gen);
            let pct = if v.tech_gen >= MAX_TECH_GEN {
                100
            } else {
                ((v.rd_progress.raw().max(0) as u128 * 100) / (req.raw().max(1) as u128)).min(100)
                    as u32
            };
            let home_name = world
                .polities
                .get(&v.home_polity_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| v.home_polity_id.clone());
            let is_foreign = v.home_polity_id != host_polity;
            let at_war = is_foreign
                && matches!(
                    world
                        .polities
                        .get(host_polity)
                        .and_then(|p| p.diplomacy.get(&v.home_polity_id)),
                    Some(DiplomaticState::War { .. })
                );
            let corp_owns =
                v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(corp_id.as_str());
            let excl_blocked = v
                .exclusive_licensee_corp
                .as_deref()
                .is_some_and(|h| h != corp_id && now_month < v.exclusive_until_month);
            let blocked_reason = if !corp_owns && at_war {
                Some("母国交战禁运（可改签替代物理流派或用本国保底工艺）".to_string())
            } else if !corp_owns && v.embargo_foreign && is_foreign {
                Some("控股方出口禁运（可改签替代物理流派）".to_string())
            } else if excl_blocked {
                Some("他方排他独占期内".to_string())
            } else {
                None
            };
            let (q_single, _) = v.license_fee_quote(corp_id, VendorLicenseMode::SingleHull);
            let (q_ph_up, q_ph_roy) = v.license_fee_quote(corp_id, VendorLicenseMode::PerHull);
            let (q_excl, _) = v.license_fee_quote(corp_id, VendorLicenseMode::Exclusive);

            ViewComponentVendor {
                id: v.id.clone(),
                name: v.name.clone(),
                home_polity_id: v.home_polity_id.clone(),
                home_polity_name: home_name,
                primary_frontier: v.primary_frontier.as_str().to_string(),
                primary_frontier_zh: v.primary_frontier.label_zh().to_string(),
                primary_lineage_id: v.primary_lineage_id.clone(),
                primary_lineage_zh: v.primary_lineage_zh.clone(),
                secondary_frontier: v.secondary_frontier.map(|f| f.as_str().to_string()),
                secondary_frontier_zh: v.secondary_frontier.map(|f| f.label_zh().to_string()),
                secondary_lineage_zh: v.secondary_lineage_zh.clone(),
                tech_gen: v.tech_gen,
                mil_spec_gen: v.mil_spec_gen,
                rd_progress_pct: pct,
                rd_reinvest_bp: v.rd_reinvest_bp,
                cash_balance: cash,
                enterprise_valuation: v.enterprise_valuation(cash),
                corp_equity_bp: v.corp_equity_bp,
                embargo_foreign: v.embargo_foreign,
                can_license: blocked_reason.is_none(),
                blocked_reason,
                volume_learning_mult_bp: v.volume_learning_mult_bp(),
                conglomerate_damping_bp: v.conglomerate_damping_bp(),
                quote_single_hull_fee: q_single,
                quote_per_hull_upfront: q_ph_up,
                quote_per_hull_royalty: q_ph_roy,
                quote_exclusive_fee: q_excl,
                quote_buy_15pct_cost: v.equity_acquisition_cost(1_500, cash),
                quote_buy_30pct_cost: v.equity_acquisition_cost(3_000, cash),
                quote_buy_49pct_cost: v.equity_acquisition_cost(4_900, cash),
                quote_buy_100pct_cost: v.equity_acquisition_cost(10_000, cash),
                last_month_revenue: v.last_month_revenue,
                last_month_net_profit: v.last_month_net_profit,
                last_month_rd_spend: v.last_month_rd_spend,
                last_month_civilian_orders: v.last_month_civilian_orders,
                last_month_corp_dividend: v.last_month_corp_dividend,
                cumulative_civilian_orders: v.cumulative_civilian_orders,
                cumulative_corp_dividends: v.cumulative_corp_dividends,
            }
        })
        .collect();

    let listings = book
        .listings
        .values()
        .map(|l| ViewPublishedPatentListing {
            id: l.id.clone(),
            owner_corp_id: l.owner_corp_id.clone(),
            owner_house_id: l.owner_house_id.clone(),
            owner_display_name: l.owner_display_name.clone(),
            source_id: l.source_id.clone(),
            title: l.title.clone(),
            frontier: l.frontier.as_str().to_string(),
            frontier_zh: l.frontier.label_zh().to_string(),
            tech_gen: l.tech_gen,
            mode: l.mode.as_str().to_string(),
            mode_zh: l.mode.label_zh().to_string(),
            upfront_fee: l.upfront_fee,
            per_hull_royalty: l.per_hull_royalty,
            active: l.active,
            in_public_pool: l.in_public_pool,
            bought_out_by: l.bought_out_by.clone(),
            licensee_count: l.licensed_entities.len() as u32,
            hulls_royalty_collected: l.hulls_royalty_collected,
            last_month_royalties: l.last_month_royalties,
            total_upfront_earned: l.total_upfront_earned,
            total_royalties_earned: l.total_royalties_earned,
        })
        .collect();

    let corp_vendor_licenses = book
        .corp_vendor_licenses
        .iter()
        .filter(|l| &l.corp_id == corp_id)
        .map(|l| ViewCorpVendorLicense {
            id: l.id.clone(),
            vendor_id: l.vendor_id.clone(),
            vendor_name: l.vendor_name.clone(),
            frontiers_zh: l
                .frontiers
                .iter()
                .map(|f| f.label_zh().to_string())
                .collect(),
            licensed_gen: l.licensed_gen,
            mode: l.mode.as_str().to_string(),
            mode_zh: l.mode.label_zh().to_string(),
            upfront_paid: l.upfront_paid,
            per_hull_royalty: l.per_hull_royalty,
            remaining_hulls: l.remaining_hulls,
            total_royalties_paid: l.total_royalties_paid,
            active: l.active,
        })
        .collect();

    let civilian_demand = book
        .civilian_demand
        .by_polity
        .values()
        .map(|st| {
            let pname = world
                .polities
                .get(&st.polity_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| st.polity_id.clone());
            ViewPolityCivilianDemand {
                polity_id: st.polity_id.clone(),
                polity_name: pname,
                target_total_hulls: st.total_target_hulls(),
                target_hauling_hulls: st.target_hauling_hulls,
                target_mining_hulls: st.target_mining_hulls,
                target_solar_hulls: st.target_solar_hulls,
                target_survey_hulls: st.target_survey_hulls,
                active_civilian_hulls: st.active_civilian_hulls,
                in_build_civilian_hulls: st.in_build_hulls(),
                net_open_demand: st.last_month_net_demand,
                last_month_hulls_ordered: st.last_month_hulls_ordered,
                last_month_vendor_sourced_hulls: st.last_month_vendor_sourced_hulls,
                last_month_alt_lineage_diverted_hulls: st.last_month_alt_lineage_diverted_hulls,
                last_month_domestic_fallback_hulls: st.last_month_domestic_fallback_hulls,
                last_month_private_spend: st.last_month_private_spend,
                cumulative_hulls_built: st.cumulative_hulls_built,
                cumulative_alt_lineage_hulls: st.cumulative_alt_lineage_hulls,
                cumulative_domestic_fallback_hulls: st.cumulative_domestic_fallback_hulls,
            }
        })
        .collect();

    ViewPatentEcosystem {
        active_frontiers: plan
            .active_frontiers
            .iter()
            .map(|f| f.as_str().to_string())
            .collect(),
        monthly_budget_per_frontier: plan.monthly_budget_per_frontier,
        active_count: quote.active_count as u8,
        org_cost_multiplier: quote.org_multiplier,
        base_cost_sum: quote.base_cost_sum,
        escalated_org_cost: quote.escalated_org_cost,
        frontier_maintenance_cost: quote.frontier_maintenance_cost,
        total_monthly_required_cost: quote.total_monthly_required,
        last_month_paid_rd_cost: plan.last_month_paid_cost,
        stalled_frontiers_zh: plan
            .last_month_stalled_frontiers
            .iter()
            .map(|f| f.label_zh().to_string())
            .collect(),
        unlocked_keel_materials,
        unlocked_keel_materials_zh,
        multiplier_ladder,
        frontiers,
        vendors,
        listings,
        corp_vendor_licenses,
        civilian_demand,
        anti_monopoly_levy_per_vendor: Milli::from_int(ANTI_MONOPOLY_LEVY_PER_VENDOR_CR),
        last_month_anti_monopoly_levy: book.last_month_anti_monopoly_levy,
        cumulative_anti_monopoly_levy: book.cumulative_anti_monopoly_levy,
        last_month_patent_royalties_to_corp: book.last_month_patent_royalties_to_corp,
        cumulative_patent_royalties_to_corp: book.cumulative_patent_royalties_to_corp,
        last_month_vendor_dividends_to_corp: book.last_month_vendor_dividends_to_corp,
        cumulative_vendor_dividends_to_corp: book.cumulative_vendor_dividends_to_corp,
    }
}

// ============================= 10. Authoritative Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{
        CommandEnvelope, GalaxySpec, SeatCommand, V2RulesConfig, DAYS_PER_MONTH_V2,
    };

    fn make_test_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "patent_eco_phase2_seed".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_patent_eco".into(),
            &spec,
            "星穹皇室".into(),
            "天工总装船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2 should succeed")
    }

    fn exec_corp_cmd(world: &mut WorldV2, seq: u64, cmd: SeatCommand) -> String {
        let env = CommandEnvelope {
            room_id: world.room_id.clone(),
            server_seq: seq,
            seat: Seat::Corp {
                corp_id: world.player_corp_id.clone(),
            },
            nonce: seq,
            target_day: Some(world.clock.day),
            cmd,
        };
        let rec = apply_command(world, &env);
        assert!(rec.ok, "corp command failed: {}", rec.message);
        world
            .ledger
            .verify_invariants()
            .expect("SFC invariants after command");
        rec.message
    }

    #[test]
    fn quadratic_rd_cost_escalation_n2_vs_n5_pays_households_and_stalls_safely_with_zero_sfc_drift()
    {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();
        let host_pid = world.player_polity_id.clone();

        // Verify 10 distinct vendors seeded and >= 2 independent lineages per domain across all 6 frontiers
        assert_eq!(world.contracts.patent_ecosystem.vendors.len(), 10);
        for f in TechFrontier::ALL {
            let lineages: BTreeSet<String> = world
                .contracts
                .patent_ecosystem
                .vendors
                .values()
                .filter_map(|v| v.lineage_for_frontier(f).map(|(id, _)| id.to_string()))
                .collect();
            assert!(
                lineages.len() >= 2,
                "frontier {:?} must have >= 2 independent physics lineages, got {:?}",
                f,
                lineages
            );
        }

        // Verify multiplier formula: N=2 => 1x, N=4 => 5x, N=5 => 10x
        assert_eq!(compute_rd_org_multiplier(1), 1);
        assert_eq!(compute_rd_org_multiplier(2), 1);
        assert_eq!(compute_rd_org_multiplier(4), 5);
        assert_eq!(compute_rd_org_multiplier(5), 10);

        // 1) Focus on N=2 active frontiers at 100 Cr/frontier => 1x multiplier => 200 Cr/month paid to Households
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec![
                    "KeelGravityMaterials".into(),
                    "MagneticTorchPropulsion".into(),
                ],
                monthly_budget_per_frontier: Milli::from_int(100),
            },
        );
        let q2 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].quote();
        assert_eq!(q2.org_multiplier, 1);
        assert_eq!(q2.per_frontier_escalated_cost, Milli::from_int(100));
        assert_eq!(q2.escalated_org_cost, Milli::from_int(200));

        let corp_before_n2 = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let hh_before_n2 = world.ledger.balance(&AccountId::Households(host_pid.clone()));
        settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        world.ledger.verify_invariants().unwrap();
        let paid_n2 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].last_month_paid_cost;
        assert_eq!(paid_n2, Milli::from_int(200));
        assert_eq!(
            corp_before_n2 - world.ledger.balance(&AccountId::Corp(cid.clone())),
            Milli::from_int(200)
        );
        assert_eq!(
            world.ledger.balance(&AccountId::Households(host_pid.clone())) - hh_before_n2,
            Milli::from_int(200)
        );

        // Advance focused N=2 R&D for 2 more months to unlock Gen 2 CarbonNanoKeel!
        for _ in 0..2 {
            settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        }
        assert!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid)
                .contains(&KeelMaterialTier::CarbonNanoKeel),
            "Focused R&D on KeelGravityMaterials should unlock CarbonNanoKeel"
        );

        // 2) Greedily activate N=5 frontiers at 100 Cr/frontier => 10x org multiplier => 1,000 Cr per frontier (5,000 Cr base org cost!)
        exec_corp_cmd(
            &mut world,
            2,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec![
                    "KeelGravityMaterials".into(),
                    "MagneticTorchPropulsion".into(),
                    "ThermalSuperconductors".into(),
                    "FireControlSupercomputing".into(),
                    "HeavyNavalOrdnance".into(),
                ],
                monthly_budget_per_frontier: Milli::from_int(100),
            },
        );
        let q5 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].quote();
        assert_eq!(q5.org_multiplier, 10);
        assert_eq!(
            q5.per_frontier_escalated_cost,
            Milli(q2.per_frontier_escalated_cost.raw() * 10),
            "N=5 per-frontier org cost must be 10x N=2"
        );
        assert_eq!(q5.escalated_org_cost, Milli::from_int(5_000));

        // First N=5 month burns 5,000+ Cr -> Households; second N=5 month hits safe cash reserve and stalls excess frontiers!
        let hh_before_n5 = world.ledger.balance(&AccountId::Households(host_pid.clone()));
        let corp_before_n5 = world.ledger.balance(&AccountId::Corp(cid.clone()));
        settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        let paid_m1 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].last_month_paid_cost;
        assert_eq!(
            corp_before_n5 - world.ledger.balance(&AccountId::Corp(cid.clone())),
            paid_m1
        );
        assert_eq!(
            world.ledger.balance(&AccountId::Households(host_pid.clone())) - hh_before_n5,
            paid_m1
        );

        let notes_m2 = settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        let plan_m2 = &world.contracts.patent_ecosystem.corp_rd_plans[&cid];
        assert!(
            !plan_m2.last_month_stalled_frontiers.is_empty(),
            "Excess frontiers must stall when cash cannot cover 10x org cost"
        );
        assert!(notes_m2.iter().any(|n| n.contains("科研现金流预警")));
        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn bidirectional_patent_royalties_vendor_licensing_and_two_gen_public_pool_rule() {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();

        // 1) Corp starts at Gen 1 across all frontiers (only StandardSteel unlocked)
        assert_eq!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid),
            vec![KeelMaterialTier::StandardSteel]
        );

        // License Gen-2 `tianshu_lattice` (`KeelGravityMaterials`) without researching 5 frontiers!
        let corp_cash_before = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let vendor_cash_before =
            world.ledger.balance(&AccountId::NpcEco("vendor:tianshu_lattice".into()));
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::LicenseVendorPatent {
                vendor_id: "tianshu_lattice".into(),
                license_mode: "per_hull".into(),
            },
        );
        let corp_spent = corp_cash_before - world.ledger.balance(&AccountId::Corp(cid.clone()));
        let vendor_gained =
            world.ledger.balance(&AccountId::NpcEco("vendor:tianshu_lattice".into()))
                - vendor_cash_before;
        assert!(corp_spent > Milli::ZERO);
        assert_eq!(corp_spent, vendor_gained);
        assert!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid)
                .contains(&KeelMaterialTier::CarbonNanoKeel),
            "Licensing Gen-2 KeelGravityMaterials vendor must immediately unlock CarbonNanoKeel"
        );

        // 2) Advance Corp's own `MagneticTorchPropulsion` to Gen 3, then publish a `per_hull` patent listing!
        exec_corp_cmd(
            &mut world,
            2,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec!["MagneticTorchPropulsion".into()],
                monthly_budget_per_frontier: Milli::from_int(260),
            },
        );
        for _ in 0..5 {
            settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        }
        let own_torch_gen = world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion]
            .own_gen;
        assert!(
            own_torch_gen >= 3,
            "Expected MagneticTorchPropulsion >= Gen 3, got Gen {own_torch_gen}"
        );

        // Stop active R&D so Corp cash reflects pure incoming royalties
        exec_corp_cmd(
            &mut world,
            3,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec![],
                monthly_budget_per_frontier: Milli::from_int(100),
            },
        );

        exec_corp_cmd(
            &mut world,
            4,
            SeatCommand::PublishPatentListing {
                frontier_or_patent_id: "MagneticTorchPropulsion".into(),
                license_mode: "per_hull".into(),
                upfront_fee: Milli::from_int(120),
                per_hull_royalty: Milli::from_int(35),
            },
        );

        // Run monthly ecosystem settlement: CivilianDemandRegistry builds hauling/survey hulls and pays NpcEco -> Corp royalties!
        settle_patent_ecosystem_month(&mut world).unwrap();
        let listing = world
            .contracts
            .patent_ecosystem
            .listings
            .values()
            .next()
            .expect("published listing");
        assert!(
            listing.hulls_royalty_collected > 0 && listing.total_royalties_earned > Milli::ZERO,
            "CivilianDemandRegistry builds must pay real per-hull royalties NpcEco -> Corp"
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .cumulative_patent_royalties_to_corp
                >= listing.total_upfront_earned + listing.total_royalties_earned
        );

        // 3) Anti-extortion `>= 2`-gen public reference pool rule:
        // When galactic frontier in `ThermalSuperconductors` reaches Gen 4, Gen 2 (`4 - 2 = 2`) enters the public pool!
        if let Some(v) = world
            .contracts
            .patent_ecosystem
            .vendors
            .get_mut("hanxing_cryo")
        {
            v.tech_gen = 4;
        }
        recompute_galactic_frontier_and_public_pool(&mut world);
        assert_eq!(
            world.contracts.patent_ecosystem.public_pool_gen[&TechFrontier::ThermalSuperconductors],
            2
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .effective_corp_frontier_gen(&cid, TechFrontier::ThermalSuperconductors)
                >= 2,
            "Public reference pool (Gen 2) must automatically grant Corp Gen-2 baseline access"
        );

        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn minority_30pct_dividends_vs_100pct_buyout_diversion_levy_and_embargo_fallback_resilience() {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();
        let ai_weights = V2AiWeights::default();

        // Transfer additional domestic commercial revenue from `npc_shipyard_iron` to `Corp` (100% internal transfer, 0 External mint!)
        // so Corp can test both 30% minority acquisition and 100% dual-vendor buyout cleanly.
        for npc in ["npc_mining_guild", "npc_energy_grid", "npc_shipyard_iron"] {
            let bal = world.ledger.balance(&AccountId::NpcEco(npc.into()));
            let move_amt = (bal - Milli::from_int(500)).max(Milli::ZERO);
            if move_amt.raw() > 0 {
                world
                    .ledger
                    .transfer(
                        AccountId::NpcEco(npc.into()),
                        AccountId::Corp(cid.clone()),
                        move_amt,
                        "test_internal_capital_syndication",
                        None,
                    )
                    .unwrap();
            }
        }

        // 1) Acquire 30% (3,000 bp) minority symbiosis stake in `chiyao_torch` (`MagneticTorchPropulsion` Lineage A)
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "chiyao_torch".into(),
                target_share_bp: 3_000,
            },
        );
        // Minority holder cannot force foreign embargo!
        let bad_env = CommandEnvelope {
            room_id: world.room_id.clone(),
            server_seq: 2,
            seat: Seat::Corp {
                corp_id: cid.clone(),
            },
            nonce: 2,
            target_day: Some(world.clock.day),
            cmd: SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "chiyao_torch".into(),
                embargo_foreign: true,
            },
        };
        let bad_embargo = apply_command(&mut world, &bad_env);
        assert!(!bad_embargo.ok, "30% minority stake must not allow embargo");

        settle_patent_ecosystem_month(&mut world).unwrap();
        let chiyao_minority = &world.contracts.patent_ecosystem.vendors["chiyao_torch"];
        assert_eq!(chiyao_minority.volume_learning_mult_bp(), 10_000);
        assert!(
            chiyao_minority.last_month_corp_dividend > Milli::ZERO,
            "30% minority symbiosis stake must earn monthly vendor dividends"
        );
        assert_eq!(
            world
                .contracts
                .patent_ecosystem
                .last_month_anti_monopoly_levy,
            Milli::ZERO
        );

        // 2) Full 100% (10,000 bp) buyout of `tianshu_lattice` (`KeelGravityMaterials` Lineage A) + Foreign Embargo!
        exec_corp_cmd(
            &mut world,
            3,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "tianshu_lattice".into(),
                target_share_bp: 10_000,
            },
        );
        exec_corp_cmd(
            &mut world,
            4,
            SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "tianshu_lattice".into(),
                embargo_foreign: true,
            },
        );

        settle_patent_ecosystem_month(&mut world).unwrap();
        let tianshu = &world.contracts.patent_ecosystem.vendors["tianshu_lattice"];
        let xuantie = &world.contracts.patent_ecosystem.vendors["xuantie_mechanics"];
        assert_eq!(
            tianshu.volume_learning_mult_bp(),
            5_500,
            "100% buyout must incur -45% civilian volume learning speed"
        );
        assert_eq!(tianshu.conglomerate_damping_bp(), 7_500);
        assert!(
            xuantie.last_month_civilian_orders > tianshu.last_month_civilian_orders,
            "Independent rival lineage `xuantie_mechanics` ({}) must capture diverted civilian orders over 100%-annexed embargoed `tianshu_lattice` ({})",
            xuantie.last_month_civilian_orders,
            tianshu.last_month_civilian_orders
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .last_month_anti_monopoly_levy
                > Milli::ZERO,
            "100% buyout must pay monthly imperial anti-monopoly levy to Polity"
        );
        let total_diverted: u32 = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .values()
            .map(|p| p.last_month_alt_lineage_diverted_hulls)
            .sum();
        assert!(
            total_diverted > 0,
            "Foreign & independent civilian shipyards must divert orders to alternative physics lineage"
        );

        // 3) Even if BOTH vendors in `KeelGravityMaterials` (`tianshu_lattice` + `xuantie_mechanics`) are 100% annexed & embargo foreign polities,
        // embargoed foreign polities STILL build civilian ships via Domestic Baseline Fallback (zero soft-lock)!
        exec_corp_cmd(
            &mut world,
            5,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "xuantie_mechanics".into(),
                target_share_bp: 10_000,
            },
        );
        exec_corp_cmd(
            &mut world,
            6,
            SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "xuantie_mechanics".into(),
                embargo_foreign: true,
            },
        );

        // Step a full 30-day simulation month through `step_day_v2` to verify end-to-end engine integration!
        for _ in 0..DAYS_PER_MONTH_V2 {
            step_day_v2(&mut world, &ai_weights).unwrap();
        }
        let foreign_fallback_builds: u32 = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .iter()
            .filter(|(pid, _)| *pid != &world.player_polity_id)
            .map(|(_, st)| st.last_month_domestic_fallback_hulls)
            .sum();
        let foreign_total_ordered: u32 = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .iter()
            .filter(|(pid, _)| *pid != &world.player_polity_id)
            .map(|(_, st)| st.last_month_hulls_ordered)
            .sum();
        assert!(
            foreign_fallback_builds > 0 && foreign_total_ordered > 0,
            "Embargoed foreign polities must seamlessly fall back to domestic baseline craft without soft-locking shipbuilding"
        );
        println!(
            "[METRIC-EQUITY] chiyao_30pct_div={} | tianshu_100pct_learn={}bpord={} vs xuantie_ord={} | anti_monopoly_levy_m={} | foreign_diverted={} | foreign_fallback={}/{}",
            fmt_milli(world.contracts.patent_ecosystem.vendors["chiyao_torch"].cumulative_corp_dividends),
            world.contracts.patent_ecosystem.vendors["tianshu_lattice"].volume_learning_mult_bp(),
            world.contracts.patent_ecosystem.vendors["tianshu_lattice"].last_month_civilian_orders,
            world.contracts.patent_ecosystem.vendors["xuantie_mechanics"].cumulative_civilian_orders,
            fmt_milli(world.contracts.patent_ecosystem.last_month_anti_monopoly_levy),
            total_diverted,
            foreign_fallback_builds,
            foreign_total_ordered,
        );
        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn multi_month_vendor_rd_flywheel_overcapacity_guard_discount_and_projection_parity() {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();

        // 1) Verify 30% minority stake grants -25% vendor patent license discount
        let quote_before = world.contracts.patent_ecosystem.vendors["cangqiong_drive"]
            .license_fee_quote(&cid, VendorLicenseMode::PerHull)
            .0;
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "cangqiong_drive".into(),
                target_share_bp: 3_000,
            },
        );
        let quote_after = world.contracts.patent_ecosystem.vendors["cangqiong_drive"]
            .license_fee_quote(&cid, VendorLicenseMode::PerHull)
            .0;
        assert_eq!(
            quote_after,
            quote_before.mul_bp(7_500),
            "30% minority symbiosis must grant exact 25% vendor license fee discount"
        );

        // 2) Run 8 monthly settlements: Gen-1 `cangqiong_drive` & `tianheng_avionics` reinvest 25%-45% post-tax net profit + civilian samples to advance to Gen 2+!
        let cangqiong_gen0 = world.contracts.patent_ecosystem.vendors["cangqiong_drive"].tech_gen;
        for _ in 0..8 {
            settle_patent_ecosystem_month(&mut world).unwrap();
            world.ledger.verify_invariants().unwrap();
        }
        let cangqiong = &world.contracts.patent_ecosystem.vendors["cangqiong_drive"];
        assert!(
            cangqiong.tech_gen > cangqiong_gen0,
            "Vendor reinvesting 36% post-tax profit + civilian production samples must advance tech_gen ({} -> {})",
            cangqiong_gen0,
            cangqiong.tech_gen
        );
        assert!(cangqiong.cumulative_rd_spend > Milli::ZERO);
        assert!(cangqiong.cumulative_corp_dividends > Milli::ZERO);

        // 3) Overcapacity guard: when active + in_build >= target_total_hulls, net_demand clamps to 0!
        let pid0 = world.player_polity_id.clone();
        if let Some(st) = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .get_mut(&pid0)
        {
            st.active_civilian_hulls = 200;
            st.attrition_counter = 0;
        }
        settle_patent_ecosystem_month(&mut world).unwrap();
        let st_after = &world.contracts.patent_ecosystem.civilian_demand.by_polity[&pid0];
        assert_eq!(st_after.last_month_net_demand, 0);
        assert_eq!(
            st_after.last_month_hulls_ordered, 0,
            "CivilianDemandRegistry must halt new orders when active + in_build hulls already cover organic demand"
        );

        // 4) SeatView projection parity & determinism
        let view = crate::v2::projection::project_seat_view(
            &world,
            &Seat::Corp {
                corp_id: cid.clone(),
            },
        );
        assert_eq!(view.patent_ecosystem.vendors.len(), 10);
        assert_eq!(view.patent_ecosystem.frontiers.len(), 6);
        assert_eq!(view.patent_ecosystem.multiplier_ladder.len(), 6);
        println!(
            "[METRIC-FLYWHEEL] cangqiong_gen: {} -> {} | rd_spend={} | civ_orders={} | corp_div_30pct={} | license_discount: {} -> {}",
            cangqiong_gen0,
            view.patent_ecosystem
                .vendors
                .iter()
                .find(|v| v.id == "cangqiong_drive")
                .unwrap()
                .tech_gen,
            fmt_milli(
                world.contracts.patent_ecosystem.vendors["cangqiong_drive"].cumulative_rd_spend
            ),
            world.contracts.patent_ecosystem.vendors["cangqiong_drive"].cumulative_civilian_orders,
            fmt_milli(
                world.contracts.patent_ecosystem.vendors["cangqiong_drive"]
                    .cumulative_corp_dividends
            ),
            fmt_milli(quote_before),
            fmt_milli(quote_after),
        );
        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }
}
