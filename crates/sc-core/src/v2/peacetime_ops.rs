//! Peacetime Capital-Ship Dual-Use Fleet Operations, AI Situational Presets,
//! Player Preset Recommendations & Rolling-Zone Non-Keel Refit Coexistence.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`).
//! - All static coefficients live in `data/v2/economy/peacetime_and_pitch.json` and all situational
//!   recommendations, conversion quotes, preset assignments, and monthly mode settlements execute in
//!   `scripts/v2/economy/peacetime_policy.lua` (`DailyLuaCalls == 0`).
//! - 100% SFC Ledger Conservation (`world.ledger.verify_invariants()`): every charter rent,
//!   upkeep offset, port conversion fee, and academic/industrial grant transfers strictly between
//!   real funded accounts (`Households`, `carrier:{pid}`, `Corp`, `Polity`) with ZERO money creation.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military::is_warship;
use crate::v2::ship_pitch::{is_ship_in_rolling_zone_refit, is_ship_titan_chassis};
use crate::v2::types::{
    AccountId, ColonizationStage, DiplomaticState, FleetId, LocationId, OwnerId, PlanetId, Seat,
    SeatCommand, ShipId, ShipInstance, WorldV2, YardScale,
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
    /// firms while adjacent military decks keep running live drills.
    /// Compatible with `RollingZoneExterior` refits.
    PortLeaseAndDrill,
    /// Lease vessel + active crew to domestic interstellar freight carriers (`carrier:{pid}`) for armed
    /// trunk trade: charterer absorbs SLA upkeep + pays treasury rent, boosts national freight capacity,
    /// trains crew rapidly, and racks up extra operating months/mo on Duane reliability.
    ArmedMerchantCharter,
    /// Outfit spare mega-bays as high-energy physics/materials laboratory & deep-space observatory:
    /// accelerates host MegaCorp basic/materials/frontier R&D, earns academic/research charter grants,
    /// and steadily builds reliability (compatible with `RollingZoneExterior` refit).
    DeepSpaceScienceAndSurvey,
    /// Station over a developing/frontier colony planet as an orbital mobile factory & engineering ark:
    /// accelerates planetary infrastructure (`infra_score_bp`) and collects orbital fabrication fees
    /// (compatible with `RollingZoneExterior` refit).
    OrbitalMobileFactory,
    /// Imperial flagship touring governor/feudal/frontier systems: suppresses local governor corruption,
    /// smuggling heat, and underground noble dissent while keeping crews sharp & high reliability.
    RoyalCircuitInspection,
    /// Bare-hull orbital mothball: stand down watch crew to reserve, cutting SLA upkeep,
    /// pausing reliability maturation and slowly decaying training.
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
            .expect("validated peacetime mode definition")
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
    /// non-keel `RollingZoneExterior` refit.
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

/// High-level strategic peacetime fleet presets (evaluated in `scripts/v2/economy/peacetime_policy.lua`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeacetimeDoctrinePreset {
    TradeFinancesWar,
    FrontierBuildAndScience,
    ImperialVigilance,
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

    pub fn title_zh_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> String {
        let ptr = format!(
            "/economy/peacetime_and_pitch/operations/presets_meta/{}/title_zh",
            self.as_str()
        );
        data.str_at(&ptr, self.as_str()).to_string()
    }

    pub fn static_reason_zh_with_data(self, data: &sc_v2_data::types::CompiledV2Data) -> String {
        let ptr = format!(
            "/economy/peacetime_and_pitch/operations/presets_meta/{}/static_reason_zh",
            self.as_str()
        );
        data.str_at(&ptr, &self.title_zh_with_data(data)).to_string()
    }

    pub fn title_zh(self) -> &'static str {
        let ptr = match self {
            Self::TradeFinancesWar => {
                "/economy/peacetime_and_pitch/operations/presets_meta/trade_finances_war/title_zh"
            }
            Self::FrontierBuildAndScience => {
                "/economy/peacetime_and_pitch/operations/presets_meta/frontier_build_and_science/title_zh"
            }
            Self::ImperialVigilance => {
                "/economy/peacetime_and_pitch/operations/presets_meta/imperial_vigilance/title_zh"
            }
            Self::FullWarMobilization => {
                "/economy/peacetime_and_pitch/operations/presets_meta/full_war_mobilization/title_zh"
            }
        };
        sc_v2_data::types::CompiledV2Data::official_base_static().str_at(ptr, self.as_str())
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

#[inline]
fn hull_tier_key(ship: &ShipInstance, is_titan: bool) -> &'static str {
    if is_titan {
        "titan"
    } else {
        match ship.specs.hull_class.yard_scale() {
            YardScale::Capital => "capital",
            YardScale::Medium => "medium",
            YardScale::Small => "small",
        }
    }
}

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

/// Returns `true` when `ship_id` is currently in `OrbitalMothball`.
pub fn is_ship_mothballed(world: &WorldV2, ship_id: &str) -> bool {
    ship_peacetime_mode(world, ship_id) == PeacetimeShipMode::OrbitalMothball
}

/// Returns the SLA upkeep multiplier in `bp` (`10_000 = 100%`, `10_000 - orbital_mothball.upkeep_offset_bp` when mothballed).
pub fn ship_sla_upkeep_scale_bp(world: &WorldV2, ship_id: &str) -> i64 {
    if is_ship_mothballed(world, ship_id) {
        let data = world.data();
        let max_off = data
            .i64_at(
                "/economy/peacetime_and_pitch/operations/mothball_max_upkeep_offset_bp",
                9_500,
            )
            .clamp(0, 10_000);
        let off = PeacetimeShipMode::OrbitalMothball
            .mode_def(data)
            .upkeep_offset_bp
            .clamp(0, max_off);
        10_000 - off
    } else {
        10_000
    }
}

/// Bonus interstellar freight tonnage contributed by `ArmedMerchantCharter` warships
/// (leverages big-hull Square-Cube cargo holds without requiring permanent freighter conversion!).
pub fn armed_merchant_charter_bonus_cargo_milli(world: &WorldV2, polity_id: &str) -> i64 {
    let owner = OwnerId::Polity(polity_id.to_string());
    let data = world.data();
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
        } else {
            let tier = hull_tier_key(sh, is_titan);
            let ptr = format!(
                "/economy/peacetime_and_pitch/operations/armed_charter_fallback_cargo_milli/{tier}"
            );
            data.i64_at(&ptr, 0)
        };
        bonus = bonus.saturating_add(hull_cargo);
    }
    bonus
}

/// Combat readiness penalty in bp if a ship is caught in battle while configured for civilian/commercial
/// peacetime duties (`10_000` = full combat power), loaded from `peacetime_and_pitch.json`.
pub fn peacetime_combat_readiness_mult_bp(world: &WorldV2, ship_id: &str) -> i128 {
    let mode = ship_peacetime_mode(world, ship_id);
    let ptr = format!(
        "/economy/peacetime_and_pitch/operations/combat_readiness_mult_bp/{}",
        mode.as_str()
    );
    i128::from(world.data().i64_at(&ptr, 10_000).clamp(1_000, 10_000))
}

fn hull_scale_monthly_rent_base_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    ship: &ShipInstance,
    is_titan: bool,
) -> Milli {
    let tier = hull_tier_key(ship, is_titan);
    let ptr = format!("/economy/peacetime_and_pitch/operations/hull_monthly_rent_base_cr/{tier}");
    Milli::from_int(data.i64_at(&ptr, 0).max(0))
}

// ============================= 4. Authoritative Commands =============================

/// Set a single Medium / Capital / Titan warship's peacetime dual-use operating mode.
/// Pays a lightweight in-port conversion fee (`Polity -> HostCorp` or `Households`, 100% SFC conserved)
/// and starts the realistic conversion countdown evaluated by `economy/peacetime_policy.lua`.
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

    let is_titan = is_ship_titan_chassis(world, ship_id, &ship.blueprint_id);
    let quote_ctx = serde_json::json!({
        "current_mode": current_mode.as_str(),
        "target_mode": target_mode.as_str(),
        "hull_tier": hull_tier_key(&ship, is_titan),
        "is_titan": is_titan,
        "ship_build_time_scale_bp": i64::from(world.rules_cfg.ship_build_time_scale_bp),
    });
    let quote_val = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/peacetime_policy.lua",
        "compute_conversion_quote",
        &quote_ctx,
    )?;
    let conv_fee = Milli(
        quote_val
            .get("conv_fee_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0),
    );
    let conv_days = quote_val
        .get("conv_days")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(8)
        .clamp(1, i64::from(u16::MAX)) as u16;

    // Lightweight port-conversion fee flows strictly Polity -> HostCorp or Polity -> Households (100% SFC conserved).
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

    let fee_whole = pay_fee.raw() / 1_000;
    let fee_tenth = (pay_fee.raw().abs() % 1_000) / 100;
    Ok(format!(
        "「{}」已下达平战转换令：{} → {}（星港轻量改舱 {} 日，支付工费 {}.{} Cr）",
        ship.name, current_def.label_zh, target_def.label_zh, conv_days, fee_whole, fee_tenth,
    ))
}

/// Compute which ships receive which mode under a given `PeacetimeDoctrinePreset`
/// via `scripts/v2/economy/peacetime_policy.lua::plan_preset_assignments`.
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
    if eligible.is_empty() {
        return Vec::new();
    }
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
        .collect::<BTreeSet<_>>()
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
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let ship_ids: Vec<String> = eligible.iter().map(|s| s.id.clone()).collect();

    let ctx = serde_json::json!({
        "preset": preset.as_str(),
        "has_trade_partner": has_trade_partner,
        "capital_planet_id": cap_pid,
        "frontier_planets": frontier_planets,
        "ship_ids": ship_ids,
    });
    let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/peacetime_policy.lua",
        "plan_preset_assignments",
        &ctx,
    ) else {
        return Vec::new();
    };
    let Some(arr) = val.get("assignments").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };

    let mut plan = Vec::with_capacity(arr.len());
    for row in arr {
        let Some(sid) = row.get("ship_id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let mode = row
            .get("mode")
            .and_then(serde_json::Value::as_str)
            .and_then(|s| PeacetimeShipMode::parse_str(s).ok())
            .unwrap_or(PeacetimeShipMode::CombatStandby);
        let target_pl = row
            .get("target_planet_id")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        plan.push((sid.to_string(), mode, target_pl));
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
    let title_zh = preset.title_zh_with_data(world.data());
    let assignments = plan_preset_assignments(world, polity_id, preset);
    if assignments.is_empty() {
        return Ok(format!(
            "当前暂无可调度的在役中/大型/泰坦主力舰（预设「{}」已就绪）",
            title_zh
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
        title_zh, changed
    ))
}

// ============================= 5. Daily & Monthly Simulation Loops =============================

/// Daily tick: advance lightweight in-port commercial/combat interior conversion timers (`0` Lua calls).
pub fn step_peacetime_ship_ops_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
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

/// Monthly settlement (100% SFC conserved) delegated to `scripts/v2/economy/peacetime_policy.lua::settle_peacetime_ship_month`.
pub fn settle_peacetime_ship_ops_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    struct PeacetimeShipStaticInput {
        ship_id: ShipId,
        polity_id: String,
        mode_str: &'static str,
        hull_tier: &'static str,
        is_titan: bool,
        rolling_refit: bool,
        est_sla_milli: i64,
        host_corp_id: Option<String>,
        assigned_planet_id: Option<PlanetId>,
        assigned_planet_owned_by_polity: bool,
        has_trade_pact: bool,
    }

    struct PrecomputedShipDecision {
        expected_hh_bal: i64,
        expected_carrier_bal: i64,
        expected_corp_bal: i64,
        expected_host_infra_bp: i64,
        decision: serde_json::Value,
    }

    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let mut notes = Vec::new();
    let sids: Vec<ShipId> = world.assets.peacetime_ship_ops.keys().cloned().collect();

    // 1. Collect read-only static inputs per active tracked ship and pre-evaluate Lua decisions
    //    in parallel via `eval_data_lua_policy` (`>= 2` tracked ships), verifying live balances
    //    during deterministic sorted `ShipId` commit for 100% bit-exactness.
    let mut by_polity: BTreeMap<String, Vec<PeacetimeShipStaticInput>> = BTreeMap::new();
    let mut total_eligible_ships = 0usize;
    for sid in &sids {
        let Some(rec_snap) = world.assets.peacetime_ship_ops.get(sid) else {
            continue;
        };
        if rec_snap.conversion_days_left > 0 {
            continue;
        }
        let Some(sh_snap) = world.assets.ships.get(sid) else {
            continue;
        };
        if sh_snap.hp_milli <= 0 {
            continue;
        }
        let OwnerId::Polity(ref polity_id) = sh_snap.owner else {
            continue;
        };
        if world.polities.get(polity_id).is_none_or(|p| p.defeated) {
            continue;
        }
        if crate::v2::ship_pitch::is_ship_in_full_drydock_refit(world, sid) {
            continue;
        }
        let rolling_refit = is_ship_in_rolling_zone_refit(world, sid);
        let is_titan = is_ship_titan_chassis(world, sid, &sh_snap.blueprint_id);
        let est_sla = world
            .assets
            .ship_maintenance
            .get(sid)
            .map(|m| m.last_month_sla_due.max(m.base_hull_sla_fee))
            .unwrap_or_else(|| {
                crate::v2::types::base_hull_monthly_sla_milli_with_data(
                    &rules_data,
                    sh_snap.specs.hull_class,
                    is_titan,
                )
            });
        let host_corp_id = world.host_corp_id_for_polity(polity_id);
        let assigned_planet_owned_by_polity = rec_snap
            .assigned_planet_id
            .as_deref()
            .and_then(|pid| world.galaxy.planets.get(pid))
            .is_some_and(|pl| pl.owner_polity.as_deref() == Some(polity_id.as_str()));
        let has_trade_pact = world.polities.get(polity_id).is_some_and(|p| {
            p.diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::TradePact))
        });

        total_eligible_ships += 1;
        by_polity
            .entry(polity_id.clone())
            .or_default()
            .push(PeacetimeShipStaticInput {
                ship_id: sid.clone(),
                polity_id: polity_id.clone(),
                mode_str: rec_snap.mode.as_str(),
                hull_tier: hull_tier_key(sh_snap, is_titan),
                is_titan,
                rolling_refit,
                est_sla_milli: est_sla.raw(),
                host_corp_id,
                assigned_planet_id: rec_snap.assigned_planet_id.clone(),
                assigned_planet_owned_by_polity,
                has_trade_pact,
            });
    }

    let mut precomputed_by_sid: BTreeMap<ShipId, Result<PrecomputedShipDecision, CoreError>> =
        BTreeMap::new();
    if total_eligible_ships >= 2 {
        let world_ref: &WorldV2 = &*world;
        let daily_tok = crate::v2::policy_host::DailyPhaseToken::capture();
        let eval_single_ship = |s: &PeacetimeShipStaticInput,
                                hh_bal: i64,
                                carrier_bal: i64,
                                corp_bal: i64,
                                host_infra_bp: i64|
         -> Result<serde_json::Value, CoreError> {
            let ship_ctx = serde_json::json!({
                "ship_id": s.ship_id,
                "mode": s.mode_str,
                "hull_tier": s.hull_tier,
                "is_titan": s.is_titan,
                "rolling_refit": s.rolling_refit,
                "est_sla_milli": s.est_sla_milli,
                "hh_balance_milli": hh_bal,
                "carrier_balance_milli": carrier_bal,
                "corp_balance_milli": corp_bal,
                "has_host_corp": s.host_corp_id.is_some(),
                "host_infra_bp": host_infra_bp,
                "has_trade_pact": s.has_trade_pact,
            });
            let batch = crate::v2::policy_host::eval_data_lua_policy(
                &rules_data,
                "economy/peacetime_policy.lua",
                "settle_peacetime_ships_month_batch",
                &serde_json::json!({"ships": [ship_ctx]}),
            )?;
            batch["results"]
                .get(0)
                .filter(|v| v.is_object())
                .cloned()
                .ok_or_else(|| CoreError::Script("missing peacetime settlement decision".into()))
        };

        if by_polity.len() >= 2 {
            let polity_groups: Vec<(String, Vec<PeacetimeShipStaticInput>)> =
                by_polity.into_iter().collect();
            let group_results: Vec<Vec<(ShipId, Result<PrecomputedShipDecision, CoreError>)>> =
                polity_groups
                    .par_iter()
                    .with_max_len(1)
                    .map(|(pol_id, ships)| {
                        daily_tok.run(|| {
                            let mut sim_hh_bal = world_ref
                                .ledger
                                .balance(&AccountId::Households(pol_id.clone()))
                                .raw();
                            let mut sim_carrier_bal = world_ref
                                .ledger
                                .balance(&super::haulers::account(pol_id))
                                .raw();
                            let host_corp_id =
                                ships.first().and_then(|s| s.host_corp_id.as_ref());
                            let mut sim_corp_bal = host_corp_id
                                .map(|cid| {
                                    world_ref
                                        .ledger
                                        .balance(&AccountId::Corp(cid.clone()))
                                        .raw()
                                })
                                .unwrap_or(0);
                            let mut sim_planet_infra: BTreeMap<PlanetId, u32> = BTreeMap::new();
                            let mut out = Vec::with_capacity(ships.len());

                            for s in ships {
                                let cur_infra_bp = match s.assigned_planet_id.as_ref() {
                                    Some(pid) => {
                                        if let Some(&cached) = sim_planet_infra.get(pid) {
                                            i64::from(cached)
                                        } else if let Some(pl) = world_ref.galaxy.planets.get(pid) {
                                            sim_planet_infra.insert(pid.clone(), pl.infra_score_bp);
                                            i64::from(pl.infra_score_bp)
                                        } else {
                                            10_000
                                        }
                                    }
                                    None => 10_000,
                                };
                                let expected_hh = sim_hh_bal;
                                let expected_carrier = sim_carrier_bal;
                                let expected_corp = sim_corp_bal;
                                match eval_single_ship(
                                    s,
                                    expected_hh,
                                    expected_carrier,
                                    expected_corp,
                                    cur_infra_bp,
                                ) {
                                    Ok(decision) => {
                                        let from_carrier = decision
                                            .get("from_carrier_milli")
                                            .and_then(serde_json::Value::as_i64)
                                            .unwrap_or(0)
                                            .max(0);
                                        let from_corp = decision
                                            .get("from_corp_milli")
                                            .and_then(serde_json::Value::as_i64)
                                            .unwrap_or(0)
                                            .max(0);
                                        let from_hh = decision
                                            .get("from_hh_milli")
                                            .and_then(serde_json::Value::as_i64)
                                            .unwrap_or(0)
                                            .max(0);
                                        sim_carrier_bal -= from_carrier;
                                        if s.host_corp_id.is_some() {
                                            sim_corp_bal -= from_corp;
                                        }
                                        sim_hh_bal -= from_hh;

                                        let planet_infra_add = decision
                                            .get("planet_infra_add_bp")
                                            .and_then(serde_json::Value::as_i64)
                                            .unwrap_or(0)
                                            .max(0)
                                            as u32;
                                        let max_planet_infra = decision
                                            .get("max_planet_infra_bp")
                                            .and_then(serde_json::Value::as_i64)
                                            .unwrap_or(22_000)
                                            .max(0)
                                            as u32;
                                        if planet_infra_add > 0 && s.assigned_planet_owned_by_polity
                                        {
                                            if let Some(ref pid) = s.assigned_planet_id {
                                                if let Some(inf) = sim_planet_infra.get_mut(pid) {
                                                    *inf = inf
                                                        .saturating_add(planet_infra_add)
                                                        .min(max_planet_infra);
                                                }
                                            }
                                        }

                                        out.push((
                                            s.ship_id.clone(),
                                            Ok(PrecomputedShipDecision {
                                                expected_hh_bal: expected_hh,
                                                expected_carrier_bal: expected_carrier,
                                                expected_corp_bal: expected_corp,
                                                expected_host_infra_bp: cur_infra_bp,
                                                decision,
                                            }),
                                        ));
                                    }
                                    Err(e) => {
                                        out.push((s.ship_id.clone(), Err(e)));
                                        break;
                                    }
                                }
                            }
                            out
                        })
                    })
                    .collect();
            for group in group_results {
                for (sid, res) in group {
                    precomputed_by_sid.insert(sid, res);
                }
            }
        } else if let Some((_, ships)) = by_polity.into_iter().next() {
            let ship_results: Vec<(ShipId, Result<PrecomputedShipDecision, CoreError>)> = ships
                .par_iter()
                .with_max_len(1)
                .map(|s| {
                    daily_tok.run(|| {
                        let hh_bal = world_ref
                            .ledger
                            .balance(&AccountId::Households(s.polity_id.clone()))
                            .raw();
                        let carrier_bal = world_ref
                            .ledger
                            .balance(&super::haulers::account(&s.polity_id))
                            .raw();
                        let corp_bal = s
                            .host_corp_id
                            .as_ref()
                            .map(|cid| {
                                world_ref
                                    .ledger
                                    .balance(&AccountId::Corp(cid.clone()))
                                    .raw()
                            })
                            .unwrap_or(0);
                        let host_infra_bp = s
                            .assigned_planet_id
                            .as_deref()
                            .and_then(|pid| world_ref.galaxy.planets.get(pid))
                            .map(|p| i64::from(p.infra_score_bp))
                            .unwrap_or(10_000);
                        let res = eval_single_ship(s, hh_bal, carrier_bal, corp_bal, host_infra_bp)
                            .map(|decision| PrecomputedShipDecision {
                                expected_hh_bal: hh_bal,
                                expected_carrier_bal: carrier_bal,
                                expected_corp_bal: corp_bal,
                                expected_host_infra_bp: host_infra_bp,
                                decision,
                            });
                        (s.ship_id.clone(), res)
                    })
                })
                .collect();
            for (sid, res) in ship_results {
                precomputed_by_sid.insert(sid, res);
            }
        }
    }

    for sid in sids {
        let Some(rec_snap) = world.assets.peacetime_ship_ops.get(&sid).cloned() else {
            continue;
        };
        let Some(sh_snap) = world.assets.ships.get(&sid).cloned() else {
            continue;
        };
        if sh_snap.hp_milli <= 0 {
            continue;
        };
        let OwnerId::Polity(polity_id) = sh_snap.owner.clone() else {
            continue;
        };
        if world.polities.get(&polity_id).is_none_or(|p| p.defeated) {
            continue;
        }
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
        let is_titan = is_ship_titan_chassis(world, &sid, &sh_snap.blueprint_id);
        let est_sla = world
            .assets
            .ship_maintenance
            .get(&sid)
            .map(|m| m.last_month_sla_due.max(m.base_hull_sla_fee))
            .unwrap_or_else(|| {
                crate::v2::types::base_hull_monthly_sla_milli_with_data(
                    &rules_data,
                    sh_snap.specs.hull_class,
                    is_titan,
                )
            });

        let pol_acc = AccountId::Polity(polity_id.clone());
        let hh_acc = AccountId::Households(polity_id.clone());
        let carrier_acc = super::haulers::account(&polity_id);
        let host_corp_id = world.host_corp_id_for_polity(&polity_id);
        let hh_bal = world.ledger.balance(&hh_acc).raw();
        let carrier_bal = world.ledger.balance(&carrier_acc).raw();
        let corp_bal = host_corp_id
            .as_ref()
            .map(|cid| world.ledger.balance(&AccountId::Corp(cid.clone())).raw())
            .unwrap_or(0);
        let host_infra_bp = rec_snap
            .assigned_planet_id
            .as_deref()
            .and_then(|pid| world.galaxy.planets.get(pid))
            .map(|p| i64::from(p.infra_score_bp))
            .unwrap_or(10_000);
        let has_trade_pact = world.polities.get(&polity_id).is_some_and(|p| {
            p.diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::TradePact))
        });

        let decision_val = match precomputed_by_sid.remove(&sid) {
            Some(pre_res) => {
                let pre = pre_res?;
                if hh_bal == pre.expected_hh_bal
                    && carrier_bal == pre.expected_carrier_bal
                    && corp_bal == pre.expected_corp_bal
                    && host_infra_bp == pre.expected_host_infra_bp
                {
                    Some(pre.decision)
                } else {
                    None
                }
            }
            None => None,
        };
        let decision = match decision_val {
            Some(d) => d,
            None => {
                let ship_ctx = serde_json::json!({
                    "ship_id": sid,
                    "mode": rec_snap.mode.as_str(),
                    "hull_tier": hull_tier_key(&sh_snap, is_titan),
                    "is_titan": is_titan,
                    "rolling_refit": rolling_refit,
                    "est_sla_milli": est_sla.raw(),
                    "hh_balance_milli": hh_bal,
                    "carrier_balance_milli": carrier_bal,
                    "corp_balance_milli": corp_bal,
                    "has_host_corp": host_corp_id.is_some(),
                    "host_infra_bp": host_infra_bp,
                    "has_trade_pact": has_trade_pact,
                });
                let batch = crate::v2::policy_host::eval_data_lua_policy(
                    &rules_data,
                    "economy/peacetime_policy.lua",
                    "settle_peacetime_ships_month_batch",
                    &serde_json::json!({"ships": [ship_ctx]}),
                )?;
                batch["results"]
                    .get(0)
                    .filter(|v| v.is_object())
                    .cloned()
                    .ok_or_else(|| {
                        CoreError::Script("missing peacetime settlement decision".into())
                    })?
            }
        };

        if decision
            .get("expose_civilian_intel")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            crate::v2::ship_intel::refresh_public_civilian_exposure(world, &sid);
        }

        let from_carrier = Milli(
            decision
                .get("from_carrier_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        if from_carrier > Milli::ZERO {
            let reason = decision
                .get("carrier_reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("武装商运巨舰带员租船费与维保代缴");
            world
                .ledger
                .transfer(carrier_acc, pol_acc.clone(), from_carrier, reason, None)?;
        }

        let from_corp = Milli(
            decision
                .get("from_corp_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        if from_corp > Milli::ZERO {
            if let Some(ref cid) = host_corp_id {
                let reason = decision
                    .get("corp_reason")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("深空科研母舰租舱实验费");
                world.ledger.transfer(
                    AccountId::Corp(cid.clone()),
                    pol_acc.clone(),
                    from_corp,
                    reason,
                    None,
                )?;
            }
        }

        let from_hh = Milli(
            decision
                .get("from_hh_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        if from_hh > Milli::ZERO {
            let reason = decision
                .get("hh_reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("和平期舰船商用租舱租金");
            world
                .ledger
                .transfer(hh_acc, pol_acc, from_hh, reason, None)?;
        }

        let tax_rev_credit = Milli(
            decision
                .get("tax_rev_credit_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        if tax_rev_credit > Milli::ZERO {
            if let Some(p) = world.polities.get_mut(&polity_id) {
                p.last_monthly_tax_revenue += tax_rev_credit;
            }
        }

        let corp_rd_add = Milli(
            decision
                .get("corp_rd_acc_add_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        let law_fit_gain = decision
            .get("law_fit_gain_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let mat_char_gain = decision
            .get("mat_char_gain_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let science_cap = decision
            .get("science_cap_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(9_950)
            .max(0) as u32;
        let frontier_gain = Milli(
            decision
                .get("frontier_gain_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );

        if let Some(ref cid) = host_corp_id {
            if corp_rd_add > Milli::ZERO || law_fit_gain > 0 || mat_char_gain > 0 {
                if let Some(c) = world.corps.get_mut(cid) {
                    c.monthly_rd_acc += corp_rd_add;
                    if law_fit_gain > 0 {
                        for law in c.science.physics_laws.values_mut() {
                            law.fit_precision_bp =
                                (law.fit_precision_bp + law_fit_gain).min(science_cap);
                        }
                    }
                    if mat_char_gain > 0 {
                        for mat in c.science.materials.values_mut() {
                            mat.characterization_bp =
                                (mat.characterization_bp + mat_char_gain).min(science_cap);
                        }
                    }
                }
            }
            if frontier_gain > Milli::ZERO {
                if let Some(plan) = world
                    .contracts
                    .patent_ecosystem
                    .corp_rd_plans
                    .get_mut(cid)
                {
                    let active = plan.active_frontiers.clone();
                    for f in active {
                        if let Some(fp) = plan.frontiers.get_mut(&f) {
                            fp.progress += frontier_gain;
                        }
                    }
                }
            }
        }

        let lab_intel_bp = decision
            .get("lab_intel_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        if lab_intel_bp > 0 {
            crate::v2::combat_intel::advance_lab_and_allied_combat_intel_month(
                world,
                &polity_id,
                lab_intel_bp,
            );
        }

        let planet_infra_add = decision
            .get("planet_infra_add_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let max_planet_infra = decision
            .get("max_planet_infra_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(22_000)
            .max(0) as u32;
        if planet_infra_add > 0 {
            if let Some(ref pid) = rec_snap.assigned_planet_id {
                if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                    if pl.owner_polity.as_deref() == Some(polity_id.as_str()) {
                        pl.infra_score_bp = pl
                            .infra_score_bp
                            .saturating_add(planet_infra_add)
                            .min(max_planet_infra);
                    }
                }
            }
        }

        let gov_greed_cut = decision
            .get("gov_greed_cut_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u16;
        let gov_greed_floor = decision
            .get("gov_greed_floor_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(400)
            .max(0) as u16;
        let gov_loyalty_gain = decision
            .get("gov_loyalty_gain_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u16;
        let house_loyalty_gain = decision
            .get("house_loyalty_gain_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u16;
        let max_loyalty = decision
            .get("max_loyalty_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(10_000)
            .max(0) as u16;
        let heat_cut = decision
            .get("corp_smuggling_heat_cut_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;

        if gov_greed_cut > 0 || gov_loyalty_gain > 0 {
            for gov in world.governance.governors.values_mut() {
                if gov.polity_id == polity_id {
                    gov.greed_bp = gov.greed_bp.saturating_sub(gov_greed_cut).max(gov_greed_floor);
                    gov.loyalty_bp = gov.loyalty_bp.saturating_add(i32::from(gov_loyalty_gain)).min(i32::from(max_loyalty));
                }
            }
        }
        if house_loyalty_gain > 0 {
            for h in world.governance.houses.values_mut() {
                if h.polity_id == polity_id {
                    h.loyalty_bp = h
                        .loyalty_bp
                        .saturating_add(i32::from(house_loyalty_gain))
                        .min(i32::from(max_loyalty));
                }
            }
        }
        if heat_cut > 0 {
            if let Some(ref cid) = host_corp_id {
                if let Some(c) = world.corps.get_mut(cid) {
                    c.smuggling_heat_bp = c.smuggling_heat_bp.saturating_sub(heat_cut);
                }
            }
        }

        let training_delta = decision
            .get("training_delta_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let min_training = decision
            .get("min_training_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(5_000)
            .max(0) as u32;
        let max_training = decision
            .get("max_training_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(10_000)
            .max(0) as u32;
        let extra_op_months = decision
            .get("extra_rel_months")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let bonus_rel_bp = decision
            .get("bonus_rel_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let max_rel_bp = decision
            .get("max_reliability_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(9_920)
            .max(0) as u32;

        if let Some(sh) = world.assets.ships.get_mut(&sid) {
            if training_delta > 0 {
                sh.training_bp = sh
                    .training_bp
                    .saturating_add(training_delta as u32)
                    .min(max_training);
            } else if training_delta < 0 {
                sh.training_bp = sh
                    .training_bp
                    .saturating_sub((-training_delta) as u32)
                    .max(min_training);
            }
            if bonus_rel_bp > 0 {
                sh.specs.reliability_bp = sh
                    .specs
                    .reliability_bp
                    .saturating_add(bonus_rel_bp)
                    .min(max_rel_bp);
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
                        p.reliability_bp = p
                            .reliability_bp
                            .saturating_add(bonus_rel_bp)
                            .min(max_rel_bp);
                        if extra_op_months > 0 {
                            comp_pms.push((
                                p.component_id.clone(),
                                (extra_op_months as u64) * (p.quantity.max(1) as u64),
                            ));
                        }
                    }
                }
                maint.hull_reliability_bp = maint
                    .hull_reliability_bp
                    .saturating_add(bonus_rel_bp)
                    .min(max_rel_bp);
            }
            if let Some(bcid) = builder_cid {
                if let Some(c) = world.corps.get_mut(&bcid) {
                    for (comp_id, pm) in comp_pms {
                        let _ = crate::v2::corp_science::record_component_operating_telemetry_with_bundle(
                            &mut c.science,
                            &rules_data, &rules_luts,
                            &comp_id,
                            0,
                            0,
                            pm,
                        );
                    }
                }
            }
        }

        let rent_paid = Milli(
            decision
                .get("rent_income_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        let upkeep_offset_paid = Milli(
            decision
                .get("upkeep_offset_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        if let Some(rec) = world.assets.peacetime_ship_ops.get_mut(&sid) {
            rec.last_month_rent_income = rent_paid;
            rec.last_month_upkeep_offset = upkeep_offset_paid;
            rec.cumulative_rent_income += rent_paid;
            rec.cumulative_upkeep_offset += upkeep_offset_paid;
            rec.operating_months_in_mode = rec.operating_months_in_mode.saturating_add(1);
        }
    }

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
        let off_w = tot_off.raw() / 1_000;
        let off_t = (tot_off.raw().abs() % 1_000) / 100;
        let rent_w = tot_rent.raw() / 1_000;
        let rent_t = (tot_rent.raw().abs() % 1_000) / 100;
        notes.push(format!(
            "中大型舰和平期平战结合月结：{} 艘在营 · 维保冲抵 {}.{} Cr · 净租金入库 {}.{} Cr",
            active_cnt, off_w, off_t, rent_w, rent_t,
        ));
    }
    Ok(notes)
}

// ============================= 6. Unified Situational Recommendation & AI Planner =============================

/// Build strictly public polity situation facts for `scripts/v2/economy/peacetime_policy.lua::recommend_preset`
/// (shared between UI `project_peacetime_ops_summary`, `recommend_peacetime_preset_for_polity`,
/// `recommend_peacetime_preset_with_host`, and AI `plan_ai_lord_peacetime_ops_command`).
fn build_peacetime_recommend_ctx(world: &WorldV2, polity_id: &str) -> Option<serde_json::Value> {
    let pol = world.polities.get(polity_id)?;
    let data = world.data();
    let restive_loyalty_bp = data.u16_at(
        "/economy/peacetime_and_pitch/operations/recommend_thresholds/restive_noble_loyalty_bp",
        5_500,
    );
    let illicit_cr = data.i64_at(
        "/economy/peacetime_and_pitch/operations/recommend_thresholds/proven_illicit_threshold_cr",
        50,
    );
    let dev_infra_bp = data.u32_at(
        "/economy/peacetime_and_pitch/operations/recommend_thresholds/developing_colony_infra_bp",
        9_500,
    );

    let at_war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let has_trade_pact = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::TradePact));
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
                    LocationId::System(sid) => world.galaxy.systems.get(sid).is_some_and(|sys| {
                        sys.owner_polity.as_deref() == Some(polity_id)
                            || sys.neighbors.iter().any(|nb| {
                                world.galaxy.systems.get(nb).is_some_and(|ns| {
                                    ns.owner_polity.as_deref() == Some(polity_id)
                                })
                            })
                    }),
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
                    || p.infra_score_bp < dev_infra_bp)
        })
        .count() as i64;

    let audited_corrupt_govs = world
        .governance
        .governors
        .values()
        .filter(|g| {
            g.polity_id == polity_id
                && (g.proven_illicit > Milli::from_int(illicit_cr)
                    || g.audited_reveal_month.is_some())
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
        .filter(|h| h.polity_id == polity_id && h.loyalty_bp < i32::from(restive_loyalty_bp))
        .count() as i64;
    let high_corruption_provinces = audited_corrupt_govs + active_kickbacks + restive_nobles;

    // Collect raw border contact counts; `border_tension_bp` formula runs strictly inside `peacetime_policy.lua`!
    let mut any_system_occupied = false;
    let mut border_war_contacts: i64 = 0;
    let mut border_truce_contacts: i64 = 0;
    let mut border_pact_contacts: i64 = 0;
    let mut border_other_contacts: i64 = 0;
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() != Some(polity_id) {
            continue;
        }
        if sys.occupied_by.is_some() {
            any_system_occupied = true;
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
                    match pol.diplomacy.get(other_pid) {
                        Some(DiplomaticState::War { .. }) => border_war_contacts += 1,
                        Some(DiplomaticState::Truce { .. }) => border_truce_contacts += 1,
                        Some(DiplomaticState::TradePact) => border_pact_contacts += 1,
                        _ => border_other_contacts += 1,
                    }
                }
            }
        }
    }

    Some(serde_json::json!({
        "at_war": at_war,
        "swarm_active": swarm_active,
        "swarm_or_wild_imminent": swarm_or_wild_imminent,
        "has_trade_pact": has_trade_pact,
        "eligible_ship_count": eligible_ship_count,
        "treasury_milli": treasury_milli,
        "monthly_net_cashflow_milli": monthly_net_cashflow_milli,
        "developing_colonies": developing_colonies,
        "high_corruption_provinces": high_corruption_provinces,
        "any_system_occupied": any_system_occupied,
        "border_war_contacts": border_war_contacts,
        "border_truce_contacts": border_truce_contacts,
        "border_pact_contacts": border_pact_contacts,
        "border_other_contacts": border_other_contacts,
    }))
}

fn parse_lua_preset_recommendation(
    data: &sc_v2_data::types::CompiledV2Data,
    val: &serde_json::Value,
) -> Option<(PeacetimeDoctrinePreset, String)> {
    let preset_str = val.get("recommended_preset").and_then(|v| v.as_str())?;
    let preset = PeacetimeDoctrinePreset::parse_str(preset_str).ok()?;
    let reason = val
        .get("reason_zh")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| preset.title_zh_with_data(data));
    Some((preset, reason))
}

/// Pick the best situational `PeacetimeDoctrinePreset` for `polity_id` from public state via
/// authoritative `economy/peacetime_policy.lua::recommend_preset` (zero duplicate Rust logic!).
pub fn recommend_peacetime_preset_for_polity(
    world: &WorldV2,
    polity_id: &str,
) -> (PeacetimeDoctrinePreset, String) {
    let Some(ctx) = build_peacetime_recommend_ctx(world, polity_id) else {
        return (
            PeacetimeDoctrinePreset::FullWarMobilization,
            PeacetimeDoctrinePreset::FullWarMobilization.title_zh_with_data(world.data()),
        );
    };
    crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/peacetime_policy.lua",
        "recommend_preset",
        &ctx,
    )
    .ok()
    .and_then(|val| parse_lua_preset_recommendation(world.data(), &val))
    .unwrap_or_else(|| {
        (
            PeacetimeDoctrinePreset::FullWarMobilization,
            PeacetimeDoctrinePreset::FullWarMobilization.title_zh_with_data(world.data()),
        )
    })
}

/// Query `economy/peacetime_policy.lua` (`recommend_preset`) on the resident `PolicyHost` VM
/// using strictly public polity state (zero hidden-truth cheating!).
/// Returns `None` when the host has no Lua runtime (e.g., `NullPolicyHost`) or polity is missing.
pub fn recommend_peacetime_preset_with_host(
    world: &WorldV2,
    polity_id: &str,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Option<(PeacetimeDoctrinePreset, String)> {
    let ctx = build_peacetime_recommend_ctx(world, polity_id)?;
    let val = host
        .eval_json_policy("economy/peacetime_policy.lua", "recommend_preset", &ctx)
        .ok()??;
    parse_lua_preset_recommendation(world.data(), &val)
}

/// AI monthly decision hook: delegates directly to `recommend_peacetime_preset_for_polity` (`peacetime_policy.lua`).
pub fn plan_ai_lord_peacetime_ops_command(
    world: &WorldV2,
    polity_id: &str,
) -> Option<(Seat, SeatCommand)> {
    let (rec_preset, _) = recommend_peacetime_preset_for_polity(world, polity_id);
    plan_ai_lord_peacetime_ops_command_for_preset(world, polity_id, rec_preset)
}

/// Build the `ApplyFleetPeacetimePreset` command for an already-selected `PeacetimeDoctrinePreset`.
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
    let data = world.data();
    let (rec_preset, rec_reason) = recommend_peacetime_preset_for_polity(world, polity_id);
    let duane_bonus_per_mo = data.u32_at(
        "/economy/peacetime_and_pitch/operations/duane_bonus_rel_per_extra_month_bp",
        14,
    );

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
        let mode_def = mode.mode_def(data);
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
                .map(|m| m.mode_def(data).label_zh.clone()),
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

    let mut presets = Vec::with_capacity(PeacetimeDoctrinePreset::ALL.len());
    for preset in PeacetimeDoctrinePreset::ALL {
        let assign = plan_preset_assignments(world, polity_id, preset);
        let mut est_benefit = Milli::ZERO;
        let mut est_rel_bp = 0u32;
        let mut max_mob = 0u16;
        for (sid, m, _) in &assign {
            let mdef = m.mode_def(data);
            max_mob = max_mob.max(mdef.mobilization_days);
            if let Some(sh) = world.assets.ships.get(sid) {
                let is_t = is_ship_titan_chassis(world, sid, &sh.blueprint_id);
                let br = hull_scale_monthly_rent_base_with_data(data, sh, is_t);
                let sla = crate::v2::types::base_hull_monthly_sla_milli_with_data(
                    data,
                    sh.specs.hull_class,
                    is_t,
                );
                est_benefit += br.mul_bp(mdef.rent_mult_bp) + sla.mul_bp(mdef.upkeep_offset_bp);
                est_rel_bp = est_rel_bp.max(mdef.extra_rel_months.saturating_mul(duane_bonus_per_mo));
            }
        }
        let reason_zh = if preset == rec_preset {
            rec_reason.clone()
        } else {
            preset.static_reason_zh_with_data(data)
        };
        presets.push(ViewPeacetimePresetRecommendation {
            preset_id: preset.as_str().to_string(),
            title_zh: preset.title_zh_with_data(data),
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
pub fn fleet_has_commercial_charter_or_mothball(
    world: &WorldV2,
    polity_id: &str,
    fleet_id: &FleetId,
) -> bool {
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

        let cruiser_a = w
            .assets
            .ships
            .values()
            .find(|s| {
                s.owner == OwnerId::Polity(pid.clone()) && s.specs.hull_class == HullClass::Cruiser
            })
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
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            &mut w, &cruiser_a, &cid,
        );
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            &mut w,
            "shp_cruiser_charter_2",
            &cid,
        );

        let cap_before = crate::v2::mobilization::capacity(&w, &pid);
        let rel_a_before = w.assets.ships[&cruiser_a].specs.reliability_bp;
        let rel_b_before = w.assets.ships["shp_cruiser_charter_2"].specs.reliability_bp;
        let room_id = w.room_id.clone();

        let r1 = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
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
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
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

        let r_mob = apply_command(
            &mut w,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 3,
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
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

        let mut lua_host = crate::v2::policy_host::V2LuaPolicyHost::official_base()
            .expect("official_base Lua policy host must bootstrap cleanly");
        let (peace_preset, peace_reason) =
            recommend_peacetime_preset_with_host(&w, &pid, &mut lua_host)
                .expect("economy/peacetime_policy.lua recommend_preset must return a decision");
        let (direct_preset, direct_reason) = recommend_peacetime_preset_for_polity(&w, &pid);
        assert_eq!(
            peace_preset, direct_preset,
            "UI/AI recommend_peacetime_preset_for_polity and PolicyHost must return identical Lua preset"
        );
        assert_eq!(peace_reason, direct_reason);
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
        assert_eq!(
            recommend_peacetime_preset_for_polity(&w, &pid).0,
            PeacetimeDoctrinePreset::FullWarMobilization
        );
        assert!(!war_reason.trim().is_empty());
    }

    #[test]
    fn peacetime_hot_reload_json_and_lua_overrides_conversion_readiness_and_settlement() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = new_world_v2(
            "peacetime_hot_reload_room".into(),
            &GalaxySpec {
                map_seed: "peacetime_hot_reload_seed".into(),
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
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let cruiser_id = w
            .assets
            .ships
            .values()
            .find(|s| {
                s.owner == OwnerId::Polity(pid.clone()) && s.specs.hull_class == HullClass::Cruiser
            })
            .unwrap()
            .id
            .clone();

        // Build custom hot-reloaded bundle doubling medium conversion fee (22 -> 95 Cr),
        // raising port_lease_and_drill readiness (8200 -> 9100 bp), and overriding recommend_preset in Lua!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-peacetime-hot-reload", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/economy/peacetime_and_pitch/operations/conversion_fees_cr/medium")
            .unwrap() = serde_json::json!(95);
        *custom
            .merged_json_root
            .pointer_mut(
                "/economy/peacetime_and_pitch/operations/combat_readiness_mult_bp/port_lease_and_drill",
            )
            .unwrap() = serde_json::json!(9_100);
        *custom
            .merged_json_root
            .pointer_mut("/economy/peacetime_and_pitch/operations/hull_monthly_rent_base_cr/medium")
            .unwrap() = serde_json::json!(140);

        let orig_lua = custom
            .lua_sources
            .get("economy/peacetime_policy.lua")
            .unwrap()
            .clone();
        let patched_lua = orig_lua.replace(
            "return M",
            "function M.recommend_preset(_ctx)\n  return { recommended_preset = \"imperial_vigilance\", reason_zh = \"热重载巡狩测试\", reserve_standby_share_bp = 5000 }\nend\n\nreturn M",
        );
        custom
            .lua_sources
            .insert("economy/peacetime_policy.lua".into(), patched_lua);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        // 1. UI projection & AI recommendation immediately reflect hot-reloaded Lua `recommend_preset`!
        let proj = project_peacetime_ops_summary(&w, &pid);
        assert_eq!(proj.recommended_preset_id, "imperial_vigilance");

        // 2. Conversion fee reflects hot-reloaded JSON `conversion_fees_cr.medium = 95 Cr`!
        let pol_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        set_ship_peacetime_mode(
            &mut w,
            &pid,
            &cruiser_id,
            "port_lease_and_drill",
            Some(cap_pid),
        )
        .unwrap();
        let pol_after = w.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(pol_before - pol_after, Milli::from_int(95));

        // Finish conversion & verify readiness mult + boosted monthly rent base
        w.assets
            .peacetime_ship_ops
            .get_mut(&cruiser_id)
            .unwrap()
            .conversion_days_left = 1;
        step_peacetime_ship_ops_day(&mut w);
        assert_eq!(peacetime_combat_readiness_mult_bp(&w, &cruiser_id), 9_100);
        settle_peacetime_ship_ops_month(&mut w).unwrap();
        let rec = &w.assets.peacetime_ship_ops[&cruiser_id];
        assert!(
            (rec.last_month_rent_income + rec.last_month_upkeep_offset) >= Milli::from_int(140),
            "Overridden medium rent base (140 Cr) must take effect in monthly settlement"
        );
        w.ledger.verify_invariants().unwrap();
    }
}
