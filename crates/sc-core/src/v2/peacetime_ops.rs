//! Peacetime Capital-Ship Dual-Use Fleet Operations, AI Situational Presets,
//! Player Preset Recommendations & Rolling-Zone Non-Keel Refit Coexistence.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`).
//! - 100% SFC Ledger Conservation (`world.ledger.verify_invariants()`): every charter rent,
//!   upkeep offset, port conversion fee, and academic/industrial grant transfers strictly between
//!   real funded accounts (`Households`, `carrier:{pid}`, `Corp`, `Polity`) with ZERO money creation.

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military::is_warship;
use crate::v2::ship_pitch::{is_ship_in_rolling_zone_refit, is_ship_titan_chassis};
use crate::v2::types::{
    AccountId, ColonizationStage, DiplomaticState, FleetId, OwnerId, PlanetId, Seat, SeatCommand,
    ShipId, ShipInstance, WorldV2, YardScale,
};

// ============================= 1. Seven Authoritative Peacetime Modes =============================

/// Peacetime dual-use operating doctrine for Medium, Capital, and Titan warships.
/// Every mode carries honest fiscal, crew-training, Duane reliability, and wartime mobilization trade-offs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PeacetimeShipMode {
    /// Full combat ammo & readiness, 0d mobilization delay, 100% sovereign upkeep.
    #[default]
    CombatStandby,
    /// Docked in a prosperous home port: rent massive ammo/supply/open bays to commercial/entertainment
    /// firms (35%–65% upkeep offset) while adjacent military decks keep running live drills (18d mobilization).
    /// Compatible with `RollingZoneExterior` refits (tenants keep operating at 85% rent & troops keep drilling!).
    PortLeaseAndDrill,
    /// Lease vessel + active crew to domestic interstellar freight carriers (`carrier:{pid}`) for armed
    /// trunk trade: charterer absorbs ~90% SLA upkeep + pays treasury rent, boosts national freight capacity,
    /// trains crew rapidly (+320 bp/mo), and racks up +2 extra operating months/mo on Duane reliability!
    /// Highest wartime risk: 35d reconversion + transit recall if war erupts while abroad.
    ArmedMerchantCharter,
    /// Outfit spare mega-bays as high-energy physics/materials laboratory & deep-space observatory:
    /// accelerates host MegaCorp basic/materials/frontier R&D, earns academic/research charter grants,
    /// and steadily builds reliability (25d mobilization; compatible with `RollingZoneExterior` refit!).
    DeepSpaceScienceAndSurvey,
    /// Station over a developing/frontier colony planet as an orbital mobile factory & engineering ark:
    /// accelerates planetary infrastructure (`infra_score_bp`) and collects orbital fabrication fees
    /// offsetting 45%–70% upkeep (28d mobilization; compatible with `RollingZoneExterior` refit!).
    OrbitalMobileFactory,
    /// Imperial flagship touring governor/feudal/frontier systems: suppresses local governor corruption,
    /// smuggling heat, and underground noble dissent while keeping crews sharp & high reliability (10d snap-back!).
    RoyalCircuitInspection,
    /// Bare-hull orbital mothball: stand down watch crew to reserve, cutting SLA upkeep to 22%,
    /// pausing reliability maturation and slowly decaying training (75d reactivation).
    OrbitalMothball,
}

impl PeacetimeShipMode {
    pub const ALL: [Self; 7] = [
        Self::CombatStandby,
        Self::PortLeaseAndDrill,
        Self::ArmedMerchantCharter,
        Self::DeepSpaceScienceAndSurvey,
        Self::OrbitalMobileFactory,
        Self::RoyalCircuitInspection,
        Self::OrbitalMothball,
    ];

    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim() {
            "combat_standby" => Ok(Self::CombatStandby),
            "port_lease_and_drill" => Ok(Self::PortLeaseAndDrill),
            "armed_merchant_charter" => Ok(Self::ArmedMerchantCharter),
            "deep_space_science" | "deep_space_science_and_survey" => {
                Ok(Self::DeepSpaceScienceAndSurvey)
            }
            "orbital_mobile_factory" => Ok(Self::OrbitalMobileFactory),
            "royal_circuit_inspection" => Ok(Self::RoyalCircuitInspection),
            "orbital_mothball" => Ok(Self::OrbitalMothball),
            other => Err(CoreError::InvalidAction(format!(
                "无效的和平期舰船运营模式 `{other}`（可选：combat_standby / port_lease_and_drill / armed_merchant_charter / deep_space_science / orbital_mobile_factory / royal_circuit_inspection / orbital_mothball）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CombatStandby => "combat_standby",
            Self::PortLeaseAndDrill => "port_lease_and_drill",
            Self::ArmedMerchantCharter => "armed_merchant_charter",
            Self::DeepSpaceScienceAndSurvey => "deep_space_science",
            Self::OrbitalMobileFactory => "orbital_mobile_factory",
            Self::RoyalCircuitInspection => "royal_circuit_inspection",
            Self::OrbitalMothball => "orbital_mothball",
        }
    }

    pub fn mode_def<'a>(
        self,
        data: &'a sc_v2_data::types::CompiledV2Data,
    ) -> &'a sc_v2_data::types::PeacetimeModeDef {
        data.peacetime_and_pitch
            .peacetime_modes
            .get(self.as_str())
            .unwrap_or_else(|| self.official_def())
    }

    fn official_def(self) -> &'static sc_v2_data::types::PeacetimeModeDef {
        sc_v2_data::types::CompiledV2Data::official_base_static()
            .peacetime_and_pitch
            .peacetime_modes
            .get(self.as_str())
            .expect("official_base peacetime_modes must contain all 7 canonical PeacetimeShipMode keys")
    }

    pub fn label_zh(self) -> &'static str {
        self.official_def().label_zh.as_str()
    }

    /// Days needed in port to switch into/out of this mode back to full combat readiness.
    pub fn mobilization_days(self) -> u16 {
        self.official_def().mobilization_days
    }

    /// Whether commercial/civil operations & adjacent drills keep running during a
    /// non-keel `RollingZoneExterior` refit (at a mild 85% construction-disturbance factor).
    pub fn compatible_with_rolling_refit(self) -> bool {
        self.official_def().compatible_with_rolling_refit
    }

    /// Whether the ship is allowed to join offensive frontline fleet combat without recalling first.
    pub fn combat_ready_now(self) -> bool {
        self.official_def().combat_ready_now
    }

    pub fn upkeep_offset_bp(self) -> i64 {
        self.official_def().upkeep_offset_bp
    }

    pub fn rent_mult_bp(self) -> i64 {
        self.official_def().rent_mult_bp
    }

    pub fn training_delta_bp(self) -> i64 {
        self.official_def().training_delta_bp
    }

    pub fn extra_rel_months(self) -> u32 {
        self.official_def().extra_rel_months
    }
}

// ============================= 2. Persistent Per-Ship State & Presets =============================

/// Persistent peacetime operating state for an eligible Medium / Capital / Titan warship.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeacetimeShipOpRecord {
    pub ship_id: ShipId,
    pub mode: PeacetimeShipMode,
    #[serde(default)]
    pub assigned_system_id: String,
    #[serde(default)]
    pub assigned_planet_id: Option<PlanetId>,
    /// Remaining days to complete lightweight in-port commercial/combat interior switch.
    #[serde(default)]
    pub conversion_days_left: u16,
    #[serde(default)]
    pub converting_to_mode: Option<PeacetimeShipMode>,
    #[serde(default)]
    pub last_month_rent_income: Milli,
    #[serde(default)]
    pub last_month_upkeep_offset: Milli,
    #[serde(default)]
    pub cumulative_rent_income: Milli,
    #[serde(default)]
    pub cumulative_upkeep_offset: Milli,
    #[serde(default)]
    pub operating_months_in_mode: u32,
}

/// High-level strategic peacetime fleet presets (evaluated dynamically in pure Rust for player & AI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeacetimeDoctrinePreset {
    /// Trade finances war: core home defense on `PortLeaseAndDrill`, surplus ships on `ArmedMerchantCharter`
    /// (+ 1 flagship on `RoyalCircuitInspection` if empire has multiple provinces).
    TradeFinancesWar,
    /// Frontier build & science: assign capital/medium arks to `OrbitalMobileFactory` over growing colonies,
    /// 1 to `DeepSpaceScienceAndSurvey`, rest on `PortLeaseAndDrill`.
    FrontierBuildAndScience,
    /// Imperial vigilance: flagships on `RoyalCircuitInspection`, remaining hulls on `PortLeaseAndDrill` (10–18d snap-back!).
    ImperialVigilance,
    /// Full emergency mobilization: recall ALL leased/chartered/mothballed warships to `CombatStandby`.
    FullWarMobilization,
}

impl PeacetimeDoctrinePreset {
    pub const ALL: [Self; 4] = [
        Self::TradeFinancesWar,
        Self::FrontierBuildAndScience,
        Self::ImperialVigilance,
        Self::FullWarMobilization,
    ];

    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim() {
            "trade_finances_war" => Ok(Self::TradeFinancesWar),
            "frontier_build_and_science" => Ok(Self::FrontierBuildAndScience),
            "imperial_vigilance" => Ok(Self::ImperialVigilance),
            "full_war_mobilization" => Ok(Self::FullWarMobilization),
            other => Err(CoreError::InvalidAction(format!(
                "无效舰队和平运营预设 `{other}`（可选：trade_finances_war / frontier_build_and_science / imperial_vigilance / full_war_mobilization）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TradeFinancesWar => "trade_finances_war",
            Self::FrontierBuildAndScience => "frontier_build_and_science",
            Self::ImperialVigilance => "imperial_vigilance",
            Self::FullWarMobilization => "full_war_mobilization",
        }
    }

    pub fn title_zh(self) -> &'static str {
        match self {
            Self::TradeFinancesWar => "以商养战（停港租舱 + 外租武装商运）",
            Self::FrontierBuildAndScience => "拓荒科教（轨道基建母舰 + 深空科研舰）",
            Self::ImperialVigilance => "巡狩戒备（皇家巡抚反腐 + 半月快反）",
            Self::FullWarMobilization => "全军临战（紧急清租召回 · 全弹战备）",
        }
    }
}

/// Projected view of one peacetime preset recommendation (zero JS calculation!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPeacetimePresetRecommendation {
    pub preset_id: String,
    pub title_zh: String,
    pub recommended: bool,
    pub reason_zh: String,
    pub estimated_monthly_benefit: Milli,
    pub estimated_monthly_rel_gain_bp: u32,
    pub max_mobilization_days: u16,
    pub affected_ship_count: u32,
}

/// Projected per-ship peacetime operating telemetry for SeatView / CLI / Web UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipPeacetimeOp {
    pub ship_id: String,
    pub ship_name: String,
    pub hull_class: String,
    pub yard_scale: String,
    pub mode: String,
    pub mode_label_zh: String,
    pub converting_to_mode: Option<String>,
    pub conversion_days_left: u16,
    pub assigned_planet_id: Option<String>,
    pub assigned_planet_name: Option<String>,
    pub rolling_refit_active: bool,
    pub last_month_rent_income: Milli,
    pub last_month_upkeep_offset: Milli,
    pub cumulative_benefit: Milli,
    pub reliability_bp: u32,
    pub training_bp: u32,
    pub mobilization_days: u16,
}

/// Top-level projected peacetime operations summary on `ViewMilitary`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewPeacetimeOpsSummary {
    pub eligible_ship_count: u32,
    pub active_commercial_count: u32,
    pub rolling_refit_coexisting_count: u32,
    pub total_last_month_rent: Milli,
    pub total_last_month_upkeep_offset: Milli,
    pub total_cumulative_benefit: Milli,
    pub recommended_preset_id: String,
    pub presets: Vec<ViewPeacetimePresetRecommendation>,
    pub ships: Vec<ViewShipPeacetimeOp>,
}

// ============================= 3. Helpers & Eligibility =============================

/// Only Medium, Capital, and Titan warships are eligible for peacetime dual-use operations
/// (Small corvettes remain agile everyday patrol escorts).
pub fn is_ship_eligible_for_peacetime_ops(world: &WorldV2, ship: &ShipInstance) -> bool {
    ship.hp_milli > 0
        && is_warship(ship.specs.hull_class)
        && matches!(
            ship.specs.hull_class.yard_scale(),
            YardScale::Medium | YardScale::Capital
        )
        && !crate::v2::wild_factions::is_non_civilized_owner(&ship.owner)
        && !world.assets.active_boardings.contains_key(&ship.id)
}

/// Effective peacetime mode for a ship (`CombatStandby` if no record exists).
pub fn ship_peacetime_mode(world: &WorldV2, ship_id: &str) -> PeacetimeShipMode {
    world
        .assets
        .peacetime_ship_ops
        .get(ship_id)
        .map(|r| r.mode)
        .unwrap_or(PeacetimeShipMode::CombatStandby)
}

/// Returns `true` when `ship_id` is currently in `OrbitalMothball` (pays 22% skeleton SLA upkeep).
pub fn is_ship_mothballed(world: &WorldV2, ship_id: &str) -> bool {
    ship_peacetime_mode(world, ship_id) == PeacetimeShipMode::OrbitalMothball
}

/// Returns the SLA upkeep multiplier in `bp` (`10_000 = 100%`, `10_000 - orbital_mothball.upkeep_offset_bp` when mothballed).
pub fn ship_sla_upkeep_scale_bp(world: &WorldV2, ship_id: &str) -> i64 {
    if is_ship_mothballed(world, ship_id) {
        let off = PeacetimeShipMode::OrbitalMothball
            .mode_def(world.data())
            .upkeep_offset_bp
            .clamp(0, 9_500);
        10_000 - off
    } else {
        10_000
    }
}

/// Bonus interstellar freight tonnage contributed by `ArmedMerchantCharter` warships
/// (leverages big-hull Square-Cube cargo holds without requiring permanent freighter conversion!).
pub fn armed_merchant_charter_bonus_cargo_milli(world: &WorldV2, polity_id: &str) -> i64 {
    let owner = OwnerId::Polity(polity_id.to_string());
    let mut bonus: i64 = 0;
    for (sid, rec) in &world.assets.peacetime_ship_ops {
        if rec.mode != PeacetimeShipMode::ArmedMerchantCharter || rec.conversion_days_left > 0 {
            continue;
        }
        let Some(sh) = world.assets.ships.get(sid) else {
            continue;
        };
        if sh.owner != owner || sh.hp_milli <= 0 {
            continue;
        }
        let is_titan = is_ship_titan_chassis(world, sid, &sh.blueprint_id);
        let hull_cargo = if sh.specs.cargo_cap_milli > 0 {
            sh.specs.cargo_cap_milli
        } else if is_titan {
            4_800_000
        } else {
            match sh.specs.hull_class.yard_scale() {
                YardScale::Capital => 1_200_000,
                YardScale::Medium => 420_000,
                YardScale::Small => 0,
            }
        };
        bonus = bonus.saturating_add(hull_cargo);
    }
    bonus
}

/// Combat readiness penalty in bp if a ship is caught in battle while configured for civilian/commercial
/// peacetime duties (`10_000` = full combat power; `7_500` = `-25%` if caught mid-lease/charter; `4_500` if mothballed).
pub fn peacetime_combat_readiness_mult_bp(world: &WorldV2, ship_id: &str) -> i128 {
    match ship_peacetime_mode(world, ship_id) {
        PeacetimeShipMode::CombatStandby | PeacetimeShipMode::RoyalCircuitInspection => 10_000,
        PeacetimeShipMode::PortLeaseAndDrill
        | PeacetimeShipMode::DeepSpaceScienceAndSurvey
        | PeacetimeShipMode::OrbitalMobileFactory => 8_200,
        PeacetimeShipMode::ArmedMerchantCharter => 7_500,
        PeacetimeShipMode::OrbitalMothball => 4_500,
    }
}

fn hull_scale_monthly_rent_base(ship: &ShipInstance, is_titan: bool) -> Milli {
    if is_titan {
        Milli::from_int(260)
    } else {
        match ship.specs.hull_class.yard_scale() {
            YardScale::Capital => Milli::from_int(78),
            YardScale::Medium => Milli::from_int(28),
            YardScale::Small => Milli::ZERO,
        }
    }
}

fn lightweight_conversion_fee(ship: &ShipInstance, is_titan: bool, target: PeacetimeShipMode) -> Milli {
    if target == PeacetimeShipMode::OrbitalMothball {
        return Milli::from_int(15);
    }
    if is_titan {
        Milli::from_int(120)
    } else {
        match ship.specs.hull_class.yard_scale() {
            YardScale::Capital => Milli::from_int(48),
            YardScale::Medium => Milli::from_int(22),
            YardScale::Small => Milli::ZERO,
        }
    }
}

// ============================= 4. Authoritative Commands =============================

/// Set a single Medium / Capital / Titan warship's peacetime dual-use operating mode.
/// Pays a lightweight in-port conversion fee (`Polity -> HostCorp` or `Households`, 100% SFC conserved)
/// and starts the realistic conversion countdown (`10..45d`, `0d` if unchanged).
pub fn set_ship_peacetime_mode(
    world: &mut WorldV2,
    polity_id: &str,
    ship_id: &str,
    mode_str: &str,
    target_planet_id: Option<String>,
) -> Result<String, CoreError> {
    let target_mode = PeacetimeShipMode::parse_str(mode_str)?;
    let ship = world
        .assets
        .ships
        .get(ship_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?
        .clone();
    if ship.owner != OwnerId::Polity(polity_id.to_string()) {
        return Err(CoreError::InvalidAction("只能调度本国直属军舰的和平期用途".into()));
    }
    if !is_ship_eligible_for_peacetime_ops(world, &ship) {
        return Err(CoreError::InvalidAction(
            "仅中型/大型/泰坦在役主力舰支持和平期平战结合运营模式（小型护航舰免设）".into(),
        ));
    }
    if crate::v2::ship_pitch::is_ship_in_full_drydock_refit(world, ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "「{}」正处于全舰干坞大拆改装扣留期，待出坞后再调整和平期用途",
            ship.name
        )));
    }

    let current_mode = ship_peacetime_mode(world, ship_id);
    let current_def = current_mode.mode_def(world.data()).clone();
    let target_def = target_mode.mode_def(world.data()).clone();
    let already_pending = world
        .assets
        .peacetime_ship_ops
        .get(ship_id)
        .and_then(|r| r.converting_to_mode);
    if current_mode == target_mode && already_pending.is_none() {
        return Ok(format!(
            "「{}」当前已处于「{}」运营模式",
            ship.name, target_def.label_zh
        ));
    }

    // Resolve home/target planet & system
    let cap_pid = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?
        .capital_planet_id
        .clone();
    let cap_sys = world.polities[polity_id].capital_system_id.clone();

    let resolved_planet_id: Option<String> = if let Some(pid) = target_planet_id {
        let valid = world.galaxy.planets.get(&pid).is_some_and(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && matches!(
                    p.stage,
                    ColonizationStage::Operational | ColonizationStage::Colony { .. }
                )
        });
        if !valid {
            return Err(CoreError::InvalidAction(format!(
                "目标星球 `{pid}` 不属于本国或尚未进入可驻泊建设阶段"
            )));
        }
        Some(pid)
    } else if target_mode == PeacetimeShipMode::OrbitalMobileFactory {
        // Auto-select the owned planet with the lowest `infra_score_bp` (frontier growth bottleneck!)
        world
            .galaxy
            .planets
            .values()
            .filter(|p| {
                p.owner_polity.as_deref() == Some(polity_id)
                    && matches!(
                        p.stage,
                        ColonizationStage::Operational | ColonizationStage::Colony { .. }
                    )
            })
            .min_by_key(|p| (p.infra_score_bp, p.id.clone()))
            .map(|p| p.id.clone())
            .or(Some(cap_pid.clone()))
    } else {
        Some(cap_pid.clone())
    };

    let assigned_system_id = resolved_planet_id
        .as_deref()
        .and_then(|pid| world.galaxy.planets.get(pid).map(|p| p.system_id.clone()))
        .unwrap_or(cap_sys);

    // Lightweight port-conversion fee flows strictly Polity -> HostCorp (giving shipyards real peacetime
    // interior conversion revenue!) or Polity -> Households if no host corp exists (100% SFC conserved).
    let is_titan = is_ship_titan_chassis(world, ship_id, &ship.blueprint_id);
    let conv_fee = lightweight_conversion_fee(&ship, is_titan, target_mode);
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let pay_fee = conv_fee.min(world.ledger.balance(&pol_acc).max(Milli::ZERO));
    if pay_fee > Milli::ZERO {
        if let Some(cid) = world.host_corp_id_for_polity(polity_id) {
            world.ledger.transfer(
                pol_acc,
                AccountId::Corp(cid.clone()),
                pay_fee,
                format!("平战结合轻量改舱工费 ({} → {})", ship.name, target_def.label_zh),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(&cid) {
                c.monthly_revenue_acc += pay_fee;
                c.monthly_state_rev_acc += pay_fee;
            }
        } else {
            world.ledger.transfer(
                pol_acc,
                AccountId::Households(polity_id.to_string()),
                pay_fee,
                format!("平战结合星港改舱工费 ({} → {})", ship.name, target_def.label_zh),
                None,
            )?;
        }
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += pay_fee;
        }
    }

    // Conversion days: returning to CombatStandby pays the old mode's mobilization delay;
    // entering a peacetime mode takes ~half (lightweight partition/rack installation in port).
    let raw_days: u16 = if target_mode == PeacetimeShipMode::CombatStandby {
        current_def.mobilization_days
    } else {
        (target_def.mobilization_days / 2).max(8)
    };
    let time_scale_bp = world.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as u64;
    let conv_days = ((raw_days as u64 * time_scale_bp) / 10_000).clamp(1, 90) as u16;

    let entry = world
        .assets
        .peacetime_ship_ops
        .entry(ship_id.to_string())
        .or_insert_with(|| PeacetimeShipOpRecord {
            ship_id: ship_id.to_string(),
            mode: current_mode,
            assigned_system_id: assigned_system_id.clone(),
            assigned_planet_id: resolved_planet_id.clone(),
            conversion_days_left: 0,
            converting_to_mode: None,
            last_month_rent_income: Milli::ZERO,
            last_month_upkeep_offset: Milli::ZERO,
            cumulative_rent_income: Milli::ZERO,
            cumulative_upkeep_offset: Milli::ZERO,
            operating_months_in_mode: 0,
        });
    entry.assigned_system_id = assigned_system_id;
    entry.assigned_planet_id = resolved_planet_id;
    entry.conversion_days_left = conv_days;
    entry.converting_to_mode = Some(target_mode);

    Ok(format!(
        "「{}」已下达平战转换令：{} → {}（星港轻量改舱 {} 日，支付工费 {:.1} Cr）",
        ship.name,
        current_def.label_zh,
        target_def.label_zh,
        conv_days,
        pay_fee.to_f64(),
    ))
}

/// Compute which ships receive which mode under a given `PeacetimeDoctrinePreset` (deterministic pure function).
pub fn plan_preset_assignments(
    world: &WorldV2,
    polity_id: &str,
    preset: PeacetimeDoctrinePreset,
) -> Vec<(ShipId, PeacetimeShipMode, Option<PlanetId>)> {
    let owner = OwnerId::Polity(polity_id.to_string());
    let mut eligible: Vec<&ShipInstance> = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == owner && is_ship_eligible_for_peacetime_ops(world, s))
        .filter(|s| !crate::v2::ship_pitch::is_ship_in_full_drydock_refit(world, &s.id))
        .collect();
    // Deterministic ordering: biggest hulls first (`Titan > Capital > Medium`), then ID
    eligible.sort_by(|a, b| {
        let a_t = is_ship_titan_chassis(world, &a.id, &a.blueprint_id);
        let b_t = is_ship_titan_chassis(world, &b.id, &b.blueprint_id);
        b_t.cmp(&a_t)
            .then_with(|| b.specs.max_hp_milli.cmp(&a.specs.max_hp_milli))
            .then_with(|| a.id.cmp(&b.id))
    });

    let has_trade_partner = world.polities.get(polity_id).is_some_and(|p| {
        p.diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::TradePact))
    });
    let mut frontier_planets: Vec<PlanetId> = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && matches!(
                    p.stage,
                    ColonizationStage::Operational | ColonizationStage::Colony { .. }
                )
        })
        .map(|p| (p.infra_score_bp, p.id.clone()))
        .collect::<Vec<_>>()
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    if frontier_planets.is_empty() {
        if let Some(p) = world.polities.get(polity_id) {
            frontier_planets.push(p.capital_planet_id.clone());
        }
    }
    let cap_pid = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone());

    let mut plan = Vec::with_capacity(eligible.len());
    for (idx, sh) in eligible.iter().enumerate() {
        let (mode, target_pl) = match preset {
            PeacetimeDoctrinePreset::FullWarMobilization => {
                (PeacetimeShipMode::CombatStandby, None)
            }
            PeacetimeDoctrinePreset::ImperialVigilance => {
                if idx == 0 {
                    (PeacetimeShipMode::RoyalCircuitInspection, cap_pid.clone())
                } else {
                    (PeacetimeShipMode::PortLeaseAndDrill, cap_pid.clone())
                }
            }
            PeacetimeDoctrinePreset::FrontierBuildAndScience => {
                if idx == 0 {
                    let pl = frontier_planets.first().cloned().or_else(|| cap_pid.clone());
                    (PeacetimeShipMode::OrbitalMobileFactory, pl)
                } else if idx == 1 {
                    (PeacetimeShipMode::DeepSpaceScienceAndSurvey, cap_pid.clone())
                } else if idx % 2 == 0 {
                    let pl = frontier_planets
                        .get(idx % frontier_planets.len())
                        .cloned()
                        .or_else(|| cap_pid.clone());
                    (PeacetimeShipMode::OrbitalMobileFactory, pl)
                } else {
                    (PeacetimeShipMode::PortLeaseAndDrill, cap_pid.clone())
                }
            }
            PeacetimeDoctrinePreset::TradeFinancesWar => {
                if idx == 0 {
                    // Keep primary flagship in prosperous home port (PortLeaseAndDrill: 18d quick-react + rent + drills!)
                    (PeacetimeShipMode::PortLeaseAndDrill, cap_pid.clone())
                } else if has_trade_partner || idx % 2 == 1 {
                    // Surplus hulls lease out with crews as Armed Merchantmen: full upkeep offset + rent + fast Duane reliability!
                    (PeacetimeShipMode::ArmedMerchantCharter, cap_pid.clone())
                } else {
                    (PeacetimeShipMode::RoyalCircuitInspection, cap_pid.clone())
                }
            }
        };
        plan.push((sh.id.clone(), mode, target_pl));
    }
    plan
}

/// Apply one of the 4 authoritative fleet peacetime presets across all eligible Medium/Capital/Titan warships.
pub fn apply_fleet_peacetime_preset(
    world: &mut WorldV2,
    polity_id: &str,
    preset_str: &str,
) -> Result<String, CoreError> {
    let preset = PeacetimeDoctrinePreset::parse_str(preset_str)?;
    let assignments = plan_preset_assignments(world, polity_id, preset);
    if assignments.is_empty() {
        return Ok(format!(
            "当前暂无可调度的在役中/大型/泰坦主力舰（预设「{}」已就绪）",
            preset.title_zh()
        ));
    }
    let mut changed = 0u32;
    for (sid, target_mode, target_pl) in assignments {
        let cur = ship_peacetime_mode(world, &sid);
        let pending = world
            .assets
            .peacetime_ship_ops
            .get(&sid)
            .and_then(|r| r.converting_to_mode);
        if cur == target_mode && pending.is_none() {
            continue;
        }
        if pending == Some(target_mode) {
            continue;
        }
        if set_ship_peacetime_mode(world, polity_id, &sid, target_mode.as_str(), target_pl).is_ok()
        {
            changed += 1;
        }
    }
    Ok(format!(
        "已执行舰队和平运营预设「{}」：下达 {} 艘中/大型主力舰平战转换令",
        preset.title_zh(),
        changed
    ))
}

// ============================= 5. Daily & Monthly Simulation Loops =============================

/// Daily tick: advance lightweight in-port commercial/combat interior conversion timers.
pub fn step_peacetime_ship_ops_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    // Clean up records for destroyed ships
    world
        .assets
        .peacetime_ship_ops
        .retain(|sid, _| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0));

    let sids: Vec<ShipId> = world.assets.peacetime_ship_ops.keys().cloned().collect();
    for sid in sids {
        let mut completed_to: Option<PeacetimeShipMode> = None;
        if let Some(rec) = world.assets.peacetime_ship_ops.get_mut(&sid) {
            if rec.conversion_days_left > 0 {
                rec.conversion_days_left -= 1;
                if rec.conversion_days_left == 0 {
                    if let Some(next_mode) = rec.converting_to_mode.take() {
                        rec.mode = next_mode;
                        rec.operating_months_in_mode = 0;
                        completed_to = Some(next_mode);
                    }
                }
            }
        }
        if let Some(new_mode) = completed_to {
            if let Some(sh) = world.assets.ships.get(&sid) {
                if sh.owner == OwnerId::Polity(world.player_polity_id.clone()) {
                    notes.push(format!(
                        "【平战转换完工】「{}」已切换至「{}」模式运转！",
                        sh.name,
                        new_mode.mode_def(world.data()).label_zh
                    ));
                }
            }
        }
    }
    notes
}

/// Monthly settlement (100% SFC conserved):
/// Settles charter rent, commercial bay lease income, SLA upkeep offsets, orbital factory infrastructure
/// gains, deep-space science R&D progress, royal inspection anti-corruption/unrest dampening, crew drills,
/// and Duane operating-month reliability maturation — INCLUDING coexistence with non-keel `RollingZoneExterior` refits!
pub fn settle_peacetime_ship_ops_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let sids: Vec<ShipId> = world.assets.peacetime_ship_ops.keys().cloned().collect();

    for sid in sids {
        let Some(rec_snap) = world.assets.peacetime_ship_ops.get(&sid).cloned() else {
            continue;
        };
        let Some(sh_snap) = world.assets.ships.get(&sid).cloned() else {
            continue;
        };
        if sh_snap.hp_milli <= 0 {
            continue;
        }
        let OwnerId::Polity(polity_id) = sh_snap.owner.clone() else {
            continue;
        };
        if world.polities.get(&polity_id).is_none_or(|p| p.defeated) {
            continue;
        }
        // Full drydock gutting pauses commercial leasing; non-keel `RollingZoneExterior` refit
        // keeps commercial tenants & adjacent military drills running at 85% commercial yield!
        if crate::v2::ship_pitch::is_ship_in_full_drydock_refit(world, &sid) {
            if let Some(r) = world.assets.peacetime_ship_ops.get_mut(&sid) {
                r.last_month_rent_income = Milli::ZERO;
                r.last_month_upkeep_offset = Milli::ZERO;
            }
            continue;
        }
        if rec_snap.conversion_days_left > 0 {
            continue;
        }

        let rolling_refit = is_ship_in_rolling_zone_refit(world, &sid);
        let noise_discount_bp: i64 = if rolling_refit { 8_500 } else { 10_000 };
        let is_titan = is_ship_titan_chassis(world, &sid, &sh_snap.blueprint_id);
        let base_rent = hull_scale_monthly_rent_base(&sh_snap, is_titan);
        let est_sla = world
            .assets
            .ship_maintenance
            .get(&sid)
            .map(|m| m.last_month_sla_due.max(m.base_hull_sla_fee))
            .unwrap_or_else(|| crate::v2::types::base_hull_monthly_sla_milli(sh_snap.specs.hull_class, is_titan));

        let pol_acc = AccountId::Polity(polity_id.clone());
        let hh_acc = AccountId::Households(polity_id.clone());
        let carrier_acc = super::haulers::account(&polity_id);

        let mode_def = rec_snap.mode.mode_def(world.data()).clone();
        let mut rent_paid = Milli::ZERO;
        let mut upkeep_offset_paid = Milli::ZERO;
        let training_delta: i32 = mode_def.training_delta_bp.clamp(-2_000, 2_000) as i32;
        let extra_op_months: u32 = mode_def.extra_rel_months;
        let bonus_rel_bp: u32 = mode_def.extra_rel_months.saturating_mul(14);

        match rec_snap.mode {
            PeacetimeShipMode::CombatStandby => {}
            PeacetimeShipMode::PortLeaseAndDrill => {
                // Civilian commercial lease exposes public SpaceBays + 1-hop whitelisted corridors to rival naval intel!
                crate::v2::ship_intel::refresh_public_civilian_exposure(world, &sid);
                // Prosperous home port entertainment/commercial firms lease huge ammo/supply mega-bays!
                let host_infra_bp = rec_snap
                    .assigned_planet_id
                    .as_deref()
                    .and_then(|pid| world.galaxy.planets.get(pid))
                    .map(|p| p.infra_score_bp.clamp(8_000, 22_000) as i64)
                    .unwrap_or(10_000);
                let target_lease = (base_rent.mul_bp(mode_def.rent_mult_bp)
                    + est_sla.mul_bp(mode_def.upkeep_offset_bp))
                .mul_bp(host_infra_bp)
                .mul_bp(noise_discount_bp);
                let hh_cap = world.ledger.balance(&hh_acc).mul_bp_floor(400).max(Milli::ZERO);
                let paid = target_lease.min(hh_cap);
                if paid > Milli::ZERO {
                    world.ledger.transfer(
                        hh_acc.clone(),
                        pol_acc.clone(),
                        paid,
                        "巨舰停港商用租舱租金（娱乐/商贸/仓储）",
                        None,
                    )?;
                    if let Some(p) = world.polities.get_mut(&polity_id) {
                        p.last_monthly_tax_revenue += paid;
                    }
                    upkeep_offset_paid = paid.min(
                        est_sla.mul_bp((mode_def.upkeep_offset_bp + 1_000).min(10_000)),
                    );
                    rent_paid = (paid - upkeep_offset_paid).max(Milli::ZERO);
                }
            }
            PeacetimeShipMode::ArmedMerchantCharter => {
                // Armed merchant charter docking at ports exposes civilian-accessible cargo/promenade bays!
                crate::v2::ship_intel::refresh_public_civilian_exposure(world, &sid);
                // Domestic carrier charters the armed hull + crew: absorbs SLA upkeep + pays net rent!
                let has_pact = world.polities.get(&polity_id).is_some_and(|p| {
                    p.diplomacy
                        .values()
                        .any(|d| matches!(d, DiplomaticState::TradePact))
                });
                let trade_mult_bp: i64 = if has_pact {
                    mode_def.rent_mult_bp
                } else {
                    (mode_def.rent_mult_bp * 7_500) / 10_000
                };
                let target_upkeep_cover = est_sla.mul_bp(mode_def.upkeep_offset_bp);
                let target_rent = base_rent.mul_bp(trade_mult_bp);
                let target_total = target_upkeep_cover + target_rent;

                // Pay first from domestic carrier's commercial account, then household shipping consortium pool
                let carrier_avail = world
                    .ledger
                    .balance(&carrier_acc)
                    .mul_bp_floor(2_500)
                    .max(Milli::ZERO);
                let from_carrier = target_total.min(carrier_avail);
                if from_carrier > Milli::ZERO {
                    world.ledger.transfer(
                        carrier_acc.clone(),
                        pol_acc.clone(),
                        from_carrier,
                        "武装商运巨舰带员租船费与维保代缴",
                        None,
                    )?;
                }
                let rem = (target_total - from_carrier).max(Milli::ZERO);
                let hh_avail = world.ledger.balance(&hh_acc).mul_bp_floor(450).max(Milli::ZERO);
                let from_hh = rem.min(hh_avail);
                if from_hh > Milli::ZERO {
                    world.ledger.transfer(
                        hh_acc.clone(),
                        pol_acc.clone(),
                        from_hh,
                        "星际商团承租武装巨舰租金与维保补贴",
                        None,
                    )?;
                }
                let total_received = from_carrier + from_hh;
                if total_received > Milli::ZERO {
                    if let Some(p) = world.polities.get_mut(&polity_id) {
                        p.last_monthly_tax_revenue += total_received;
                    }
                    upkeep_offset_paid = total_received.min(target_upkeep_cover);
                    rent_paid = (total_received - upkeep_offset_paid).max(Milli::ZERO);
                }
            }
            PeacetimeShipMode::DeepSpaceScienceAndSurvey => {
                // Co-operated floating national laboratory: accelerates host MegaCorp R&D & earns charter grant!
                let target_grant = (base_rent.mul_bp(mode_def.rent_mult_bp)
                    + est_sla.mul_bp(mode_def.upkeep_offset_bp))
                .mul_bp(noise_discount_bp);
                if let Some(cid) = world.host_corp_id_for_polity(&polity_id) {
                    let corp_acc = AccountId::Corp(cid.clone());
                    let corp_surplus = (world.ledger.balance(&corp_acc) - Milli::from_int(2_200))
                        .max(Milli::ZERO)
                        .mul_bp_floor(1_000);
                    let from_corp = target_grant.min(corp_surplus);
                    if from_corp > Milli::ZERO {
                        world.ledger.transfer(
                            corp_acc,
                            pol_acc.clone(),
                            from_corp,
                            "深空科研母舰租舱实验费",
                            None,
                        )?;
                        if let Some(c) = world.corps.get_mut(&cid) {
                            c.monthly_rd_acc += from_corp;
                        }
                        upkeep_offset_paid = from_corp;
                    }
                    // Directly feed deep-space experimental data into host MegaCorp's science & active frontiers!
                    if let Some(c) = world.corps.get_mut(&cid) {
                        for law in c.science.physics_laws.values_mut() {
                            law.fit_precision_bp = (law.fit_precision_bp + 35).min(9_950);
                        }
                        for mat in c.science.materials.values_mut() {
                            mat.characterization_bp = (mat.characterization_bp + 30).min(9_950);
                        }
                    }
                    if let Some(plan) = world
                        .contracts
                        .patent_ecosystem
                        .corp_rd_plans
                        .get_mut(&cid)
                    {
                        let active = plan.active_frontiers.clone();
                        let gain_pts: i64 = if is_titan {
                            60
                        } else if sh_snap.specs.hull_class.yard_scale() == YardScale::Capital {
                            36
                        } else {
                            20
                        };
                        for f in active {
                            if let Some(fp) = plan.frontiers.get_mut(&f) {
                                fp.progress += Milli::from_int(gain_pts);
                            }
                        }
                    }
                }
                if upkeep_offset_paid < target_grant {
                    let rem = target_grant - upkeep_offset_paid;
                    let hh_cap = world.ledger.balance(&hh_acc).mul_bp_floor(250).max(Milli::ZERO);
                    let from_hh = rem.min(hh_cap);
                    if from_hh > Milli::ZERO {
                        world.ledger.transfer(
                            hh_acc.clone(),
                            pol_acc.clone(),
                            from_hh,
                            "深空巡天科研院所联合经费",
                            None,
                        )?;
                        upkeep_offset_paid += from_hh;
                    }
                }
                if upkeep_offset_paid > Milli::ZERO {
                    if let Some(p) = world.polities.get_mut(&polity_id) {
                        p.last_monthly_tax_revenue += upkeep_offset_paid;
                    }
                }
                // Floating national lab accelerates salvaged enemy wreckage & Swarm bio-autopsy analysis!
                let lab_intel_bp: u32 = if is_titan {
                    420
                } else if sh_snap.specs.hull_class.yard_scale() == YardScale::Capital {
                    280
                } else {
                    160
                };
                crate::v2::combat_intel::advance_lab_and_allied_combat_intel_month(
                    world,
                    &polity_id,
                    lab_intel_bp,
                );
            }
            PeacetimeShipMode::OrbitalMobileFactory => {
                // Orbital engineering & fabrication ark: boosts target colony `infra_score_bp` & earns fab fees!
                let infra_boost: i64 = if is_titan {
                    120
                } else if sh_snap.specs.hull_class.yard_scale() == YardScale::Capital {
                    85
                } else {
                    50
                };
                if let Some(ref pid) = rec_snap.assigned_planet_id {
                    if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                        if pl.owner_polity.as_deref() == Some(polity_id.as_str()) {
                            let scaled_boost = ((infra_boost * noise_discount_bp) / 10_000).max(0) as u32;
                            pl.infra_score_bp = pl.infra_score_bp.saturating_add(scaled_boost).min(22_000);
                        }
                    }
                }
                let target_fee = (base_rent.mul_bp(mode_def.rent_mult_bp)
                    + est_sla.mul_bp(mode_def.upkeep_offset_bp))
                .mul_bp(noise_discount_bp);
                let hh_cap = world.ledger.balance(&hh_acc).mul_bp_floor(400).max(Milli::ZERO);
                let paid = target_fee.min(hh_cap);
                if paid > Milli::ZERO {
                    world.ledger.transfer(
                        hh_acc.clone(),
                        pol_acc.clone(),
                        paid,
                        "轨道移动工厂边疆预制代工费",
                        None,
                    )?;
                    if let Some(p) = world.polities.get_mut(&polity_id) {
                        p.last_monthly_tax_revenue += paid;
                    }
                    upkeep_offset_paid = paid.min(
                        est_sla.mul_bp((mode_def.upkeep_offset_bp + 700).min(10_000)),
                    );
                    rent_paid = (paid - upkeep_offset_paid).max(Milli::ZERO);
                }
            }
            PeacetimeShipMode::RoyalCircuitInspection => {
                // Imperial mobile palace: suppresses governor corruption, smuggling, & noble dissent!
                for gov in world.governance.governors.values_mut() {
                    if gov.polity_id == polity_id {
                        gov.greed_bp = gov.greed_bp.saturating_sub(60).max(400);
                        gov.loyalty_bp = (gov.loyalty_bp + 120).min(10_000);
                    }
                }
                for h in world.governance.houses.values_mut() {
                    if h.polity_id == polity_id {
                        h.loyalty_bp = (h.loyalty_bp + 120).min(10_000);
                    }
                }
                if let Some(cid) = world.host_corp_id_for_polity(&polity_id) {
                    if let Some(c) = world.corps.get_mut(&cid) {
                        c.smuggling_heat_bp = c.smuggling_heat_bp.saturating_sub(160);
                    }
                }
            }
            PeacetimeShipMode::OrbitalMothball => {}
        }

        // Apply crew training & Duane reliability maturation from active peacetime operations!
        if let Some(sh) = world.assets.ships.get_mut(&sid) {
            if training_delta > 0 {
                sh.training_bp = (sh.training_bp + training_delta as u32).min(10_000);
            } else if training_delta < 0 {
                sh.training_bp = sh
                    .training_bp
                    .saturating_sub((-training_delta) as u32)
                    .max(5_000);
            }
            if bonus_rel_bp > 0 {
                sh.specs.reliability_bp =
                    sh.specs.reliability_bp.saturating_add(bonus_rel_bp).min(9_920);
            }
        }
        if extra_op_months > 0 || bonus_rel_bp > 0 {
            let mut builder_cid: Option<String> = None;
            let mut comp_pms: Vec<(String, u64)> = Vec::new();
            if let Some(maint) = world.assets.ship_maintenance.get_mut(&sid) {
                builder_cid = Some(maint.builder_corp_id.clone());
                for p in &mut maint.active_parts {
                    if p.condition.bills_monthly_upkeep() {
                        p.operating_months = p.operating_months.saturating_add(extra_op_months);
                        p.reliability_bp =
                            p.reliability_bp.saturating_add(bonus_rel_bp).min(9_920);
                        if extra_op_months > 0 {
                            comp_pms.push((
                                p.component_id.clone(),
                                (extra_op_months as u64) * (p.quantity.max(1) as u64),
                            ));
                        }
                    }
                }
                maint.hull_reliability_bp =
                    maint.hull_reliability_bp.saturating_add(bonus_rel_bp).min(9_920);
            }
            if let Some(bcid) = builder_cid {
                if let Some(c) = world.corps.get_mut(&bcid) {
                    for (comp_id, pm) in comp_pms {
                        let _ = crate::v2::corp_science::record_component_operating_telemetry(
                            &mut c.science,
                            &comp_id,
                            0,
                            0,
                            pm,
                        );
                    }
                }
            }
        }

        if let Some(rec) = world.assets.peacetime_ship_ops.get_mut(&sid) {
            rec.last_month_rent_income = rent_paid;
            rec.last_month_upkeep_offset = upkeep_offset_paid;
            rec.cumulative_rent_income += rent_paid;
            rec.cumulative_upkeep_offset += upkeep_offset_paid;
            rec.operating_months_in_mode = rec.operating_months_in_mode.saturating_add(1);
        }
    }

    // Emit crisp monthly player summary when any commercial rent/offset accrued
    let player_pid = world.player_polity_id.clone();
    let mut tot_rent = Milli::ZERO;
    let mut tot_off = Milli::ZERO;
    let mut active_cnt = 0u32;
    for (sid, rec) in &world.assets.peacetime_ship_ops {
        if world
            .assets
            .ships
            .get(sid)
            .is_some_and(|s| s.owner == OwnerId::Polity(player_pid.clone()) && s.hp_milli > 0)
            && rec.mode != PeacetimeShipMode::CombatStandby
        {
            active_cnt += 1;
            tot_rent += rec.last_month_rent_income;
            tot_off += rec.last_month_upkeep_offset;
        }
    }
    if active_cnt > 0 && (tot_rent + tot_off) > Milli::ZERO {
        notes.push(format!(
            "中大型舰和平期平战结合月结：{} 艘在营 · 维保冲抵 {:.1} Cr · 净租金入库 {:.1} Cr",
            active_cnt,
            tot_off.to_f64(),
            tot_rent.to_f64(),
        ));
    }
    Ok(notes)
}

// ============================= 6. Situational Recommendation & AI Planner =============================

/// Pick the best situational `PeacetimeDoctrinePreset` for `polity_id` from public state (zero cheating!).
pub fn recommend_peacetime_preset_for_polity(
    world: &WorldV2,
    polity_id: &str,
) -> (PeacetimeDoctrinePreset, String) {
    let Some(pol) = world.polities.get(polity_id) else {
        return (
            PeacetimeDoctrinePreset::FullWarMobilization,
            "默认战备待命".into(),
        );
    };
    let at_war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let swarm_active = !matches!(
        world.governance.void_swarm.stage,
        crate::v2::void_swarm::VoidSwarmStage::Dormant
            | crate::v2::void_swarm::VoidSwarmStage::Purged
    );
    if at_war || swarm_active {
        return (
            PeacetimeDoctrinePreset::FullWarMobilization,
            if swarm_active {
                "深空噬星虫潮危急，建议立刻清租召回全部主力舰进入全装决战状态".into()
            } else {
                "帝国正处战争状态，建议紧急征召全部外租与商营巨舰回归战斗队列".into()
            },
        );
    }

    let has_restive_nobles = world
        .governance
        .houses
        .values()
        .any(|h| h.polity_id == polity_id && h.loyalty_bp < 5_500);
    // Strictly public audit / kickback evidence (zero hidden-truth `greed_bp` peeking!)
    let high_corruption = world.governance.governors.values().any(|g| {
        g.polity_id == polity_id
            && (g.proven_illicit > Milli::from_int(50) || g.audited_reveal_month.is_some())
    }) || world.governance.active_kickbacks.iter().any(|k| {
        world
            .galaxy
            .planets
            .get(&k.planet_id)
            .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id))
    });
    if has_restive_nobles || high_corruption {
        return (
            PeacetimeDoctrinePreset::ImperialVigilance,
            "地方封臣忠诚偏低或总督腐败抬头，建议旗舰巡狩威慑反腐 + 其余主力在港租舱保半月快反".into(),
        );
    }

    let young_colonies = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && (matches!(p.stage, ColonizationStage::Colony { .. })
                    || p.infra_score_bp < 9_500)
        })
        .count();
    let has_trade_pact = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::TradePact));
    if young_colonies >= 2 && !has_trade_pact {
        return (
            PeacetimeDoctrinePreset::FrontierBuildAndScience,
            format!(
                "当前有 {young_colonies} 颗边疆星急需基建且外贸条约较少，建议派中大型舰执行轨道基建与深空科研"
            ),
        );
    }

    (
        PeacetimeDoctrinePreset::TradeFinancesWar,
        if has_trade_pact {
            "和平期且已签互开市场条约，推荐以商养战：近防停港租舱军训 + 富余主力外租贸易公司全包维保并狂刷可靠性".into()
        } else {
            "和平期财政稳健，推荐近防停港商业租舱冲抵维保 + 富余中大舰带员承运与巡检磨合可靠性".into()
        },
    )
}

/// Query `economy/peacetime_policy.lua` (`recommend_preset`) on the resident `PolicyHost` VM
/// using strictly public polity state (zero hidden-truth cheating!).
/// Returns `None` when the host has no Lua runtime (e.g., `NullPolicyHost`) or polity is missing.
pub fn recommend_peacetime_preset_with_host(
    world: &WorldV2,
    polity_id: &str,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Option<(PeacetimeDoctrinePreset, String)> {
    let pol = world.polities.get(polity_id)?;
    let at_war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let swarm_active = !matches!(
        world.governance.void_swarm.stage,
        crate::v2::void_swarm::VoidSwarmStage::Dormant
            | crate::v2::void_swarm::VoidSwarmStage::Purged
    );
    let wild_threat = world.governance.wild_factions.awakened
        && world.assets.ships.values().any(|s| {
            s.hp_milli > 0
                && crate::v2::wild_factions::is_non_civilized_owner(&s.owner)
                && match &s.location {
                    crate::v2::types::LocationId::System(sid) => {
                        world.galaxy.systems.get(sid).is_some_and(|sys| {
                            sys.owner_polity.as_deref() == Some(polity_id)
                                || sys.neighbors.iter().any(|nb| {
                                    world.galaxy.systems.get(nb).is_some_and(|ns| {
                                        ns.owner_polity.as_deref() == Some(polity_id)
                                    })
                                })
                        })
                    }
                    _ => false,
                }
        });
    let swarm_or_wild_imminent = swarm_active || wild_threat;

    let owner = OwnerId::Polity(polity_id.to_string());
    let eligible_ship_count = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == owner && is_ship_eligible_for_peacetime_ops(world, s))
        .count() as i64;

    let treasury_milli = world
        .ledger
        .balance(&AccountId::Polity(polity_id.to_string()))
        .raw();
    let monthly_net_cashflow_milli = (pol.last_monthly_tax_revenue
        + pol.last_monthly_tariff_revenue
        - pol.last_monthly_expense)
        .raw();

    let developing_colonies = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && (matches!(p.stage, ColonizationStage::Colony { .. })
                    || p.infra_score_bp < 9_500)
        })
        .count() as i64;

    let audited_corrupt_govs = world
        .governance
        .governors
        .values()
        .filter(|g| {
            g.polity_id == polity_id
                && (g.proven_illicit > Milli::from_int(50) || g.audited_reveal_month.is_some())
        })
        .count() as i64;
    let active_kickbacks = world
        .governance
        .active_kickbacks
        .iter()
        .filter(|k| {
            world
                .galaxy
                .planets
                .get(&k.planet_id)
                .is_some_and(|p| p.owner_polity.as_deref() == Some(polity_id))
        })
        .count() as i64;
    let restive_nobles = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id && h.loyalty_bp < 5_500)
        .count() as i64;
    let high_corruption_provinces = audited_corrupt_govs + active_kickbacks + restive_nobles;

    let mut border_tension_bp: i64 = 0;
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() != Some(polity_id) {
            continue;
        }
        if sys.occupied_by.is_some() {
            border_tension_bp = 10_000;
            break;
        }
        for nb in &sys.neighbors {
            if let Some(other_pid) = world
                .galaxy
                .systems
                .get(nb)
                .and_then(|ns| ns.owner_polity.as_deref())
            {
                if other_pid != polity_id {
                    let delta = match pol.diplomacy.get(other_pid) {
                        Some(DiplomaticState::War { .. }) => 6_000,
                        Some(DiplomaticState::Truce { .. }) => 3_000,
                        Some(DiplomaticState::TradePact) => 0,
                        _ => 1_500,
                    };
                    border_tension_bp = (border_tension_bp + delta).min(10_000);
                }
            }
        }
    }

    let ctx = serde_json::json!({
        "at_war": at_war,
        "swarm_or_wild_imminent": swarm_or_wild_imminent,
        "eligible_ship_count": eligible_ship_count,
        "treasury_milli": treasury_milli,
        "monthly_net_cashflow_milli": monthly_net_cashflow_milli,
        "developing_colonies": developing_colonies,
        "high_corruption_provinces": high_corruption_provinces,
        "border_tension_bp": border_tension_bp,
    });
    let val = host
        .eval_json_policy("economy/peacetime_policy.lua", "recommend_preset", &ctx)
        .ok()??;
    let preset_str = val.get("recommended_preset").and_then(|v| v.as_str())?;
    let preset = PeacetimeDoctrinePreset::parse_str(preset_str).ok()?;
    let reason = val
        .get("reason_zh")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| preset.title_zh().to_string());
    Some((preset, reason))
}

/// Pure-Rust AI monthly decision hook: automatically toggles peacetime dual-use fleet preset
/// based on war/swarm/corruption/trade situation (zero cheating, deterministic).
pub fn plan_ai_lord_peacetime_ops_command(
    world: &WorldV2,
    polity_id: &str,
) -> Option<(Seat, SeatCommand)> {
    let (rec_preset, _) = recommend_peacetime_preset_for_polity(world, polity_id);
    plan_ai_lord_peacetime_ops_command_for_preset(world, polity_id, rec_preset)
}

/// Build the `ApplyFleetPeacetimePreset` command for an already-selected `PeacetimeDoctrinePreset`
/// (shared between pure-Rust fallback and Layer-2 Lua `economy/peacetime_policy.lua` overrides).
pub fn plan_ai_lord_peacetime_ops_command_for_preset(
    world: &WorldV2,
    polity_id: &str,
    rec_preset: PeacetimeDoctrinePreset,
) -> Option<(Seat, SeatCommand)> {
    let desired = plan_preset_assignments(world, polity_id, rec_preset);
    if desired.is_empty() {
        return None;
    }
    let needs_change = desired.iter().any(|(sid, target_mode, _)| {
        let cur = ship_peacetime_mode(world, sid);
        let pend = world
            .assets
            .peacetime_ship_ops
            .get(sid)
            .and_then(|r| r.converting_to_mode);
        cur != *target_mode && pend != Some(*target_mode)
    });
    if !needs_change {
        return None;
    }
    Some((
        Seat::Lord {
            polity_id: polity_id.to_string(),
        },
        SeatCommand::ApplyFleetPeacetimePreset {
            preset_id: rec_preset.as_str().to_string(),
        },
    ))
}

/// Build the full authoritative `ViewPeacetimeOpsSummary` for `SeatView` (zero JS math!).
pub fn project_peacetime_ops_summary(world: &WorldV2, polity_id: &str) -> ViewPeacetimeOpsSummary {
    let owner = OwnerId::Polity(polity_id.to_string());
    let (rec_preset, rec_reason) = recommend_peacetime_preset_for_polity(world, polity_id);

    let mut ships_view = Vec::new();
    let mut active_commercial_count = 0u32;
    let mut rolling_refit_coexisting_count = 0u32;
    let mut total_last_month_rent = Milli::ZERO;
    let mut total_last_month_upkeep_offset = Milli::ZERO;
    let mut total_cumulative_benefit = Milli::ZERO;

    for sh in world.assets.ships.values() {
        if sh.owner != owner || !is_ship_eligible_for_peacetime_ops(world, sh) {
            continue;
        }
        let rec_opt = world.assets.peacetime_ship_ops.get(&sh.id);
        let mode = rec_opt
            .map(|r| r.mode)
            .unwrap_or(PeacetimeShipMode::CombatStandby);
        let mode_def = mode.mode_def(world.data());
        let rolling = is_ship_in_rolling_zone_refit(world, &sh.id);
        if mode != PeacetimeShipMode::CombatStandby {
            active_commercial_count += 1;
            if rolling && mode_def.compatible_with_rolling_refit {
                rolling_refit_coexisting_count += 1;
            }
        }
        let last_rent = rec_opt.map(|r| r.last_month_rent_income).unwrap_or(Milli::ZERO);
        let last_off = rec_opt.map(|r| r.last_month_upkeep_offset).unwrap_or(Milli::ZERO);
        let cum = rec_opt
            .map(|r| r.cumulative_rent_income + r.cumulative_upkeep_offset)
            .unwrap_or(Milli::ZERO);
        total_last_month_rent += last_rent;
        total_last_month_upkeep_offset += last_off;
        total_cumulative_benefit += cum;

        let assigned_pid = rec_opt.and_then(|r| r.assigned_planet_id.clone());
        let assigned_pname = assigned_pid
            .as_deref()
            .and_then(|pid| world.galaxy.planets.get(pid).map(|p| p.name.clone()));

        ships_view.push(ViewShipPeacetimeOp {
            ship_id: sh.id.clone(),
            ship_name: sh.name.clone(),
            hull_class: format!("{:?}", sh.specs.hull_class).to_ascii_lowercase(),
            yard_scale: format!("{:?}", sh.specs.hull_class.yard_scale()).to_ascii_lowercase(),
            mode: mode.as_str().to_string(),
            mode_label_zh: mode_def.label_zh.clone(),
            converting_to_mode: rec_opt
                .and_then(|r| r.converting_to_mode)
                .map(|m| m.mode_def(world.data()).label_zh.clone()),
            conversion_days_left: rec_opt.map(|r| r.conversion_days_left).unwrap_or(0),
            assigned_planet_id: assigned_pid,
            assigned_planet_name: assigned_pname,
            rolling_refit_active: rolling,
            last_month_rent_income: last_rent,
            last_month_upkeep_offset: last_off,
            cumulative_benefit: cum,
            reliability_bp: sh.specs.reliability_bp,
            training_bp: sh.training_bp,
            mobilization_days: mode_def.mobilization_days,
        });
    }

    let mut presets = Vec::with_capacity(4);
    for preset in PeacetimeDoctrinePreset::ALL {
        let assign = plan_preset_assignments(world, polity_id, preset);
        let mut est_benefit = Milli::ZERO;
        let mut est_rel_bp = 0u32;
        let mut max_mob = 0u16;
        for (sid, m, _) in &assign {
            let mdef = m.mode_def(world.data());
            max_mob = max_mob.max(mdef.mobilization_days);
            if let Some(sh) = world.assets.ships.get(sid) {
                let is_t = is_ship_titan_chassis(world, sid, &sh.blueprint_id);
                let br = hull_scale_monthly_rent_base(sh, is_t);
                let sla = crate::v2::types::base_hull_monthly_sla_milli(sh.specs.hull_class, is_t);
                est_benefit += br.mul_bp(mdef.rent_mult_bp) + sla.mul_bp(mdef.upkeep_offset_bp);
                est_rel_bp = est_rel_bp.max(mdef.extra_rel_months.saturating_mul(14));
            }
        }
        let reason_zh = if preset == rec_preset {
            rec_reason.clone()
        } else {
            match preset {
                PeacetimeDoctrinePreset::TradeFinancesWar => {
                    "和平期最大现金流 + 船员练兵 + 可靠性爬坡，但外租船战时召回需 35 日".into()
                }
                PeacetimeDoctrinePreset::FrontierBuildAndScience => {
                    "加速新殖民星基建开发与母国巨企科研，同时赚取代工与实验经费".into()
                }
                PeacetimeDoctrinePreset::ImperialVigilance => {
                    "巡狩压制总督腐败与贵族离心，全部主力保持 10–18 日快速转战".into()
                }
                PeacetimeDoctrinePreset::FullWarMobilization => {
                    "一键清退全部商用租约并召回商运舰，全军转入 0 延迟满弹决战".into()
                }
            }
        };
        presets.push(ViewPeacetimePresetRecommendation {
            preset_id: preset.as_str().to_string(),
            title_zh: preset.title_zh().to_string(),
            recommended: preset == rec_preset,
            reason_zh,
            estimated_monthly_benefit: est_benefit,
            estimated_monthly_rel_gain_bp: est_rel_bp,
            max_mobilization_days: max_mob,
            affected_ship_count: assign.len() as u32,
        });
    }

    ViewPeacetimeOpsSummary {
        eligible_ship_count: ships_view.len() as u32,
        active_commercial_count,
        rolling_refit_coexisting_count,
        total_last_month_rent,
        total_last_month_upkeep_offset,
        total_cumulative_benefit,
        recommended_preset_id: rec_preset.as_str().to_string(),
        presets,
        ships: ships_view,
    }
}

/// Helper to check whether a fleet contains any ship currently unavailable for offensive campaign
/// due to being leased abroad or mothballed.
pub fn fleet_has_commercial_charter_or_mothball(world: &WorldV2, polity_id: &str, fleet_id: &FleetId) -> bool {
    world
        .polities
        .get(polity_id)
        .and_then(|p| p.fleets.get(fleet_id))
        .is_some_and(|f| {
            f.ship_ids.iter().any(|sid| {
                matches!(
                    ship_peacetime_mode(world, sid),
                    PeacetimeShipMode::ArmedMerchantCharter | PeacetimeShipMode::OrbitalMothball
                )
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{
        CommandEnvelope, GalaxySpec, HullClass, V2RulesConfig, DAYS_PER_MONTH_V2,
    };

    #[test]
    fn peacetime_modes_offset_upkeep_grow_reliability_and_coexist_with_rolling_refit() {
        let mut w = new_world_v2(
            "peacetime_ops_room".into(),
            &GalaxySpec {
                map_seed: "peacetime_ops_seed_42".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹皇室".into(),
            "天枢巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        // Give polity a second Cruiser so we can test PortLeaseAndDrill + ArmedMerchantCharter side by side!
        let cruiser_a = w
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()) && s.specs.hull_class == HullClass::Cruiser)
            .unwrap()
            .id
            .clone();
        let mut second = w.assets.ships[&cruiser_a].clone();
        second.id = "shp_cruiser_charter_2".into();
        second.name = "远航二号巡洋舰".into();
        second.fleet_id = None;
        second.training_bp = 7_000;
        second.specs.reliability_bp = 8_900;
        w.assets.register_ship(second).unwrap();
        if let Some(sh) = w.assets.ships.get_mut(&cruiser_a) {
            sh.training_bp = 7_000;
            sh.specs.reliability_bp = 8_900;
        }
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(&mut w, &cruiser_a, &cid);
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            &mut w,
            "shp_cruiser_charter_2",
            &cid,
        );

        let cap_before = crate::v2::mobilization::capacity(&w, &pid);
        let rel_a_before = w.assets.ships[&cruiser_a].specs.reliability_bp;
        let rel_b_before = w.assets.ships["shp_cruiser_charter_2"].specs.reliability_bp;
        let room_id = w.room_id.clone();

        // 1. Set Cruiser A to PortLeaseAndDrill, Cruiser B to ArmedMerchantCharter via authoritative SeatCommand!
        let r1 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SetShipPeacetimeMode {
                    ship_id: cruiser_a.clone(),
                    mode: "port_lease_and_drill".into(),
                    target_planet_id: Some(cap_pid.clone()),
                },
            },
        );
        assert!(r1.ok, "{}", r1.message);
        let r2 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 2,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::SetShipPeacetimeMode {
                    ship_id: "shp_cruiser_charter_2".into(),
                    mode: "armed_merchant_charter".into(),
                    target_planet_id: None,
                },
            },
        );
        assert!(r2.ok, "{}", r2.message);

        // 2. Also start a non-keel `RollingZoneExterior` weapon-only refit on Cruiser A while it stays in PortLeaseAndDrill!
        let mut gun_bp = w.corps[&cid].blueprints["bp_cruiser_mk1"].clone();
        gun_bp.id = "bp_cruiser_rolling_gun".into();
        gun_bp.name = "巡洋舰·外挂重炮局改型".into();
        gun_bp.weapon_tier = 3;
        gun_bp.specs = crate::v2::military::compute_frozen_blueprint_specs(
            HullClass::Cruiser,
            1,
            1,
            3,
            0,
            "proc_standard",
        );
        w.corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .insert(gun_bp.id.clone(), gun_bp.clone());
        let sh_a_snap = w.assets.ships[&cruiser_a].clone();
        let q_roll = crate::v2::ship_pitch::compute_component_diff_refit_quote(
            &w,
            &cid,
            &pid,
            Some(&sh_a_snap),
            &gun_bp,
            19_500,
            2_000,
            26,
        );
        assert!(
            q_roll.changed_subsystem_share_bp <= 4_500,
            "Weapon-only refit must qualify as non-keel RollingZoneExterior"
        );
        crate::v2::ship_pitch::launch_single_modernization_refit_pub(
            &mut w,
            "pitch_rolling_test",
            &cid,
            &pid,
            &cruiser_a,
            &sh_a_snap.name,
            &gun_bp,
            q_roll,
            &cap_sys,
            0,
        )
        .unwrap();
        assert!(
            crate::v2::ship_pitch::is_ship_in_rolling_zone_refit(&w, &cruiser_a),
            "Non-keel partial upgrade must execute as RollingZoneExterior"
        );
        assert!(
            w.assets.ships[&cruiser_a].fleet_id.is_some(),
            "RollingZoneExterior refit must NOT strip ship out of active port garrison!"
        );

        // Advance 3 months (90 days): both conversions finish, rent & upkeep offsets accrue,
        // national freight capacity jumps, training & reliability rise, AND rolling refit coexists with PortLeaseAndDrill!
        let weights = V2AiWeights::default();
        for _ in 0..(3 * DAYS_PER_MONTH_V2) {
            step_day_v2(&mut w, &weights).unwrap();
        }
        w.ledger.verify_invariants().unwrap();

        let cap_after = crate::v2::mobilization::capacity(&w, &pid);
        assert!(
            cap_after > cap_before,
            "ArmedMerchantCharter cruiser must expand national freight capacity ({} > {})",
            cap_after.raw(),
            cap_before.raw()
        );
        let rec_a = &w.assets.peacetime_ship_ops[&cruiser_a];
        let rec_b = &w.assets.peacetime_ship_ops["shp_cruiser_charter_2"];
        assert!(
            (rec_a.cumulative_rent_income + rec_a.cumulative_upkeep_offset) > Milli::ZERO,
            "PortLeaseAndDrill must keep earning commercial rent even alongside RollingZoneExterior refit!"
        );
        assert!(
            (rec_b.cumulative_rent_income + rec_b.cumulative_upkeep_offset) > Milli::ZERO,
            "ArmedMerchantCharter must earn charter rent & upkeep offsets!"
        );
        assert!(
            w.assets.ships[&cruiser_a].training_bp > 7_000,
            "Adjacent military drills must continue raising training_bp during PortLeaseAndDrill + RollingZoneExterior refit!"
        );
        assert!(
            w.assets.ships["shp_cruiser_charter_2"].specs.reliability_bp > rel_b_before
                && w.assets.ships["shp_cruiser_charter_2"].specs.reliability_bp
                    >= w.assets.ships[&cruiser_a].specs.reliability_bp
                && w.assets.ships[&cruiser_a].specs.reliability_bp > rel_a_before,
            "Active peacetime voyages & drills must raise reliability (charter={} >= port={} > base={})",
            w.assets.ships["shp_cruiser_charter_2"].specs.reliability_bp,
            w.assets.ships[&cruiser_a].specs.reliability_bp,
            rel_a_before
        );

        // 3. Test 1-click FullWarMobilization preset recalls both ships cleanly!
        let r_mob = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 3,
                seat: Seat::Lord { polity_id: pid.clone() },
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::ApplyFleetPeacetimePreset {
                    preset_id: "full_war_mobilization".into(),
                },
            },
        );
        assert!(r_mob.ok, "{}", r_mob.message);
        assert_eq!(
            w.assets.peacetime_ship_ops[&cruiser_a].converting_to_mode,
            Some(PeacetimeShipMode::CombatStandby)
        );
        assert_eq!(
            w.assets.peacetime_ship_ops["shp_cruiser_charter_2"].converting_to_mode,
            Some(PeacetimeShipMode::CombatStandby)
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn peacetime_mode_specs_match_json_and_lua_policy_recommends_preset() {
        let data = sc_v2_data::types::CompiledV2Data::official_base();
        for mode in PeacetimeShipMode::ALL {
            let def = data
                .peacetime_and_pitch
                .peacetime_modes
                .get(mode.as_str())
                .expect("peacetime_and_pitch.json must define every PeacetimeShipMode");
            assert_eq!(mode.label_zh(), def.label_zh.as_str());
            assert_eq!(mode.mobilization_days(), def.mobilization_days);
            assert_eq!(
                mode.compatible_with_rolling_refit(),
                def.compatible_with_rolling_refit
            );
            assert_eq!(mode.combat_ready_now(), def.combat_ready_now);
            assert_eq!(mode.upkeep_offset_bp(), def.upkeep_offset_bp);
            assert_eq!(mode.rent_mult_bp(), def.rent_mult_bp);
            assert_eq!(mode.training_delta_bp(), def.training_delta_bp);
            assert_eq!(mode.extra_rel_months(), def.extra_rel_months);
        }

        #[cfg_attr(not(feature = "lua-runtime"), allow(unused_mut))]
        let mut w = new_world_v2(
            "peacetime_policy_lua_room".into(),
            &GalaxySpec {
                map_seed: "peacetime_policy_lua_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "天枢皇室".into(),
            "星铸重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();

        let mut null_host = crate::v2::policy_host::NullPolicyHost::official_base();
        assert!(
            recommend_peacetime_preset_with_host(&w, &pid, &mut null_host).is_none(),
            "NullPolicyHost must return None for JSON Lua policy"
        );

        #[cfg(feature = "lua-runtime")]
        {
            let mut lua_host = crate::v2::policy_host::V2LuaPolicyHost::official_base()
                .expect("official_base Lua policy host must bootstrap cleanly");
            let (peace_preset, peace_reason) =
                recommend_peacetime_preset_with_host(&w, &pid, &mut lua_host)
                    .expect("economy/peacetime_policy.lua recommend_preset must return a decision");
            assert!(!peace_reason.trim().is_empty());
            assert_ne!(
                peace_preset,
                PeacetimeDoctrinePreset::FullWarMobilization,
                "Peacetime empire should not be told to full-mobilize"
            );

            w.polities
                .get_mut(&pid)
                .unwrap()
                .diplomacy
                .insert("rival_war_test".into(), DiplomaticState::War { war_score_bp: 0 });
            let (war_preset, war_reason) =
                recommend_peacetime_preset_with_host(&w, &pid, &mut lua_host)
                    .expect("Lua policy must respond during war");
            assert_eq!(war_preset, PeacetimeDoctrinePreset::FullWarMobilization);
            assert!(!war_reason.trim().is_empty());
        }
    }
}
