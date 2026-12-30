//! Elite 5-Tier Force Doctrine, Gradual 4-Path + 5-Crisis Army Evolution,
//! Unique National Ascension Apex Champion (max 1 per polity),
//! Up to 10 Individually Named & Equipped Space Warriors, and 6-Slot Modular Wargear R&D & Forging!
//!
//! Hard Invariants:
//! - 100% pure-integer deterministic arithmetic (`i64` / `i128` / `Milli` / `bp`), ZERO floats.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap` / `HashSet`).
//! - Daily ticks execute strictly with `DailyLuaCalls == 0` using `BakedLutBank` (`vanguard_daily`).
//! - ZERO instant completions: every recruit, apex awakening, wargear R&D prototype, forging,
//!   and loadout refit runs as a timed escrow job (`work_orders::hold`) with live progress bars
//!   and fair regret/cancellation refunding unworked escrow and conserved personnel/materials!
//! - 100% SFC Money & `OriginCohort` Natural-Person conservation.

use std::collections::BTreeMap;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::patent_ecosystem::TechFrontier;
use crate::v2::policy_host::{eval_world_lua_policy, DerivedRules};
use crate::v2::ship_cohorts::{embark_persons_to_ship, ShipCohortRole};
use crate::v2::types::{
    AccountId, ColonizationStage, ItemKey, LocationId, OwnerId, PlanetId, PolityId, Seat, ShipId,
    WorldV2,
};

// ============================= 1. Orthogonal Enums & State =============================

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum ForceDoctrinePosture {
    MassLevy,
    #[default]
    BalancedArms,
    EliteSpearhead,
}

impl ForceDoctrinePosture {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MassLevy => "mass_levy",
            Self::BalancedArms => "balanced_arms",
            Self::EliteSpearhead => "elite_spearhead",
        }
    }

    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mass_levy" => Ok(Self::MassLevy),
            "balanced_arms" => Ok(Self::BalancedArms),
            "elite_spearhead" => Ok(Self::EliteSpearhead),
            other => Err(CoreError::InvalidAction(format!("未知建军路线: {other}"))),
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::MassLevy => "大众动员与要塞守土",
            Self::BalancedArms => "合成兵种均衡体系",
            Self::EliteSpearhead => "精兵简政·超凡突击",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum VanguardRouteKind {
    GeneSplicing,
    SiliconSingularity,
    NoosphereResonance,
    #[default]
    MortalSovereign,
}

impl VanguardRouteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GeneSplicing => "gene_splicing",
            Self::SiliconSingularity => "silicon_singularity",
            Self::NoosphereResonance => "noosphere_resonance",
            Self::MortalSovereign => "mortal_sovereign",
        }
    }

    pub fn parse_str(s: &str) -> Result<Self, CoreError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gene_splicing" | "bio" | "gene" => Ok(Self::GeneSplicing),
            "silicon_singularity" | "mech" | "silicon" => Ok(Self::SiliconSingularity),
            "noosphere_resonance" | "psionic" | "psi" => Ok(Self::NoosphereResonance),
            "mortal_sovereign" | "mortal" => Ok(Self::MortalSovereign),
            other => Err(CoreError::InvalidAction(format!("未知战法路线: {other}"))),
        }
    }

    pub fn society_ascension_key(self) -> Option<&'static str> {
        match self {
            Self::SiliconSingularity => Some("silicon_forge"),
            Self::GeneSplicing => Some("bio_evolution"),
            Self::NoosphereResonance => Some("noosphere_resonance"),
            Self::MortalSovereign => None,
        }
    }

    pub fn apex_title_zh(self) -> &'static str {
        match self {
            Self::GeneSplicing => "基因原体 · 创世战尊",
            Self::SiliconSingularity => "超智战神 · 天枢终裁",
            Self::NoosphereResonance => "星渊巫王 · 虚空灵主",
            Self::MortalSovereign => "天穹大元帅 · 苍穹铁冠",
        }
    }

    pub fn warrior_title_zh(self) -> &'static str {
        match self {
            Self::GeneSplicing => "原铸星际战士",
            Self::SiliconSingularity => "铁枢裁决骑士",
            Self::NoosphereResonance => "星渊灵刃行者",
            Self::MortalSovereign => "苍穹圣盾骑士",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum WargearSlot {
    ArmorShell,
    PrimaryWeapon,
    TacticalOffhand,
    MicroReactor,
    MobilityPack,
    NeuralLifesupport,
}

impl WargearSlot {
    pub const ALL: [Self; 6] = [
        Self::ArmorShell,
        Self::PrimaryWeapon,
        Self::TacticalOffhand,
        Self::MicroReactor,
        Self::MobilityPack,
        Self::NeuralLifesupport,
    ];

    pub fn idx(self) -> usize {
        match self {
            Self::ArmorShell => 0,
            Self::PrimaryWeapon => 1,
            Self::TacticalOffhand => 2,
            Self::MicroReactor => 3,
            Self::MobilityPack => 4,
            Self::NeuralLifesupport => 5,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ArmorShell => "armor_shell",
            Self::PrimaryWeapon => "primary_weapon",
            Self::TacticalOffhand => "tactical_offhand",
            Self::MicroReactor => "micro_reactor",
            Self::MobilityPack => "mobility_pack",
            Self::NeuralLifesupport => "neural_lifesupport",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim() {
            "armor_shell" => Some(Self::ArmorShell),
            "primary_weapon" => Some(Self::PrimaryWeapon),
            "tactical_offhand" => Some(Self::TacticalOffhand),
            "micro_reactor" => Some(Self::MicroReactor),
            "mobility_pack" => Some(Self::MobilityPack),
            "neural_lifesupport" => Some(Self::NeuralLifesupport),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VanguardLocation {
    Planet { planet_id: PlanetId },
    Ship { ship_id: ShipId },
    Recovering { planet_id: PlanetId, days_left: u32 },
    /// Fallen in combat with recoverable remains/neural core awaiting costly Revival (can fail!).
    Fallen {
        recovery_planet_id: PlanetId,
        fallen_day: u64,
        core_integrity_bp: u32,
        revivals_attempted: u32,
    },
    /// Permanently immortalized in the Hall of Heroes after core integrity is exhausted.
    HallOfHeroes {
        fallen_day: u64,
        epitaph_zh: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct VanguardCombatStats {
    pub valid: bool,
    pub errors: Vec<String>,
    pub armor_tier: i64,
    pub penetration: i64,
    pub firepower: i64,
    pub defense: i64,
    pub fort_breach_bp: i64,
    pub shock_pressure: i64,
    pub cohesion: i64,
    pub cohesion_aura_bp: i64,
    pub regen_bp: i64,
    pub pd_evasion_bp: i64,
    pub mobility_bp: i64,
    pub power_output: i64,
    pub power_draw: i64,
    pub heat_capacity: i64,
    pub heat_gen: i64,
    pub total_mass: i64,
}

/// Physical forged wargear item sitting in the polity's Armory or equipped on an individual warrior/Apex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WargearItem {
    pub item_id: String,
    pub part_id: String,
    pub slot: WargearSlot,
    pub label_zh: String,
    pub quality_bp: i64,
    pub forged_gen: u8,
    pub equipped_by: Option<String>,
    pub crafted_by_corp_id: Option<String>,
}

fn default_readiness_bp() -> u32 {
    10_000
}

/// One individually named & kitted Vanguard Champion (Hall-of-Laureates unique Apex + battleship-cost Space Warriors).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VanguardWarrior {
    pub id: String,
    pub name: String,
    pub title_zh: String,
    /// Player-granted personal honorific / epithet (e.g., "破星之刃", "不朽铁壁").
    #[serde(default)]
    pub honorific_title: String,
    pub is_apex: bool,
    /// True when the reigning Monarch personally underwent royal self-augmentation to take the
    /// Hall of Laureates Champion seat (campaigning away from the capital locks direct-rule planets!).
    #[serde(default)]
    pub is_monarch_self: bool,
    pub route_kind: VanguardRouteKind,
    pub origin_planet_id: PlanetId,
    pub location: VanguardLocation,
    /// Current integrity / health (`0..=10_000 bp`; `0` -> Fallen awaiting costly Revival!).
    pub hp_bp: u32,
    /// Real upkeep-backed combat readiness (`3_500..=10_000 bp`; decays organically when battleship-grade upkeep is underfunded!).
    #[serde(default = "default_readiness_bp")]
    pub readiness_bp: u32,
    pub xp_battles: u32,
    pub kills_total: i64,
    #[serde(default)]
    pub revivals_succeeded: u32,
    /// 6 individual equipment slots (`item_id`s in `PolityVanguardState.armory`).
    pub slots: [Option<String>; 6],
    /// Cached authoritative combat stats recomputed strictly on equip/tech/doctrine change (`DailyLuaCalls == 0`).
    pub stats: VanguardCombatStats,
}

/// Timed high-cost Revival job attempting to bring back a Fallen Apex or Space Warrior (with real failure odds!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VanguardRevivalJob {
    pub job_id: String,
    pub warrior_id: String,
    pub warrior_name: String,
    pub deluxe_protocol: bool,
    pub success_chance_bp: u32,
    pub started_day: u64,
    pub total_days: u32,
    pub days_left: u32,
    pub cost_escrowed: Milli,
}

/// Timed escrow job for recruiting a Space Warrior or awakening the Hall-of-Laureates Champion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VanguardRecruitJob {
    pub job_id: String,
    pub is_apex: bool,
    #[serde(default)]
    pub is_monarch_self: bool,
    pub route_kind: VanguardRouteKind,
    pub planet_id: PlanetId,
    pub custom_name: String,
    pub drafted_persons: i64,
    pub started_day: u64,
    pub total_days: u32,
    pub days_left: u32,
    pub cost_escrowed: Milli,
}

/// Timed escrow job for researching/refining a Wargear Part prototype (iterative bench quality boost!)
/// or forging a physical `WargearItem` into the polity's Armory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WargearForgeJob {
    pub job_id: String,
    pub is_rd_prototype: bool,
    pub part_id: String,
    pub label_zh: String,
    pub sponsor_is_corp: bool,
    pub corp_id: Option<String>,
    pub started_day: u64,
    pub total_days: u32,
    pub days_left: u32,
    pub cost_escrowed: Milli,
    pub quality_target_bp: i64,
}

/// Timed armory refit job swapping one or more wargear slots on a specific Warrior/Apex (zero instant swap!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VanguardRefitJob {
    pub job_id: String,
    pub warrior_id: String,
    pub target_slots: [Option<String>; 6],
    pub started_day: u64,
    pub total_days: u32,
    pub days_left: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PolityVanguardState {
    pub doctrine_posture: ForceDoctrinePosture,
    pub preferred_route: VanguardRouteKind,
    pub apex: Option<VanguardWarrior>,
    pub warriors: Vec<VanguardWarrior>,
    /// Research quality multipliers per `part_id` (`10_000` = baseline, upgraded iteratively via Corp/Armory R&D!).
    #[serde(default)]
    pub researched_part_quality_bp: BTreeMap<String, i64>,
    #[serde(default)]
    pub armory: BTreeMap<String, WargearItem>,
    #[serde(default)]
    pub recruit_queue: Vec<VanguardRecruitJob>,
    #[serde(default)]
    pub forge_queue: Vec<WargearForgeJob>,
    #[serde(default)]
    pub refit_queue: Vec<VanguardRefitJob>,
    #[serde(default)]
    pub revival_queue: Vec<VanguardRevivalJob>,
    #[serde(default)]
    pub apex_reawaken_ready_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct VanguardBook {
    pub polities: BTreeMap<PolityId, PolityVanguardState>,
    /// Cumulative battles fought by each Wild/Crisis faction driving emergent Lv.1..Lv.5 evolution!
    #[serde(default)]
    pub crisis_battle_xp: BTreeMap<String, u32>,
}

/// Live resolved 4-path or 5-crisis gradual army evolution stage (`Lv.1..Lv.5`),
/// computed deterministically with ZERO daily Lua calls!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ResolvedArmyEvolution {
    pub route_key: String,
    pub level: u8,
    pub stage_label_zh: String,
    pub army_flavor_zh: String,
    pub armor_add: i64,
    pub pen_add: i64,
    pub casualty_mitigation_bp: i64,
    pub fort_breach_add_bp: i64,
    pub armor_bypass_bp: i64,
    pub shock_add: i64,
    pub cohesion_add: i64,
    pub combined_arms_bonus_bp: i64,
    pub regen_recovery_bp: i64,
    pub supply_scale_bp: i64,
}

// ============================= 2. Baked Daily Physics Kernel (0 Daily Lua!) =============================

#[derive(Debug, Clone, Copy)]
pub struct VanguardDailyCfg {
    pub pen_overmatch_max_bp: i64,
    pub pen_overmatch_slope_bp: i64,
    pub glancing_min_bp: i64,
    pub shock_morale_max_penalty_bp: i64,
    pub shock_morale_scale_bp: i64,
    pub fort_breach_max_reduction_bp: i64,
    pub vanguard_embark_days: u32,
    pub apex_max_per_polity: usize,
    pub warriors_max_per_polity: usize,
    pub warrior_wound_recovery_days: u32,
    pub apex_wound_recovery_days: u32,
    pub apex_reawaken_cooldown_days: u64,
    pub warrior_recruit_days: u32,
    pub warrior_recruit_cost_cr: i64,
    pub warrior_marginal_cost_step_bp: i64,
    pub warrior_recruit_manpower_draft: i64,
    pub warrior_monthly_upkeep_cr: i64,
    pub apex_awaken_days: u32,
    pub apex_awaken_cost_cr: i64,
    pub apex_monarch_self_cost_cr: i64,
    pub apex_awaken_manpower_draft: i64,
    pub apex_monthly_upkeep_cr: i64,
    pub warrior_unlock_mortal_min_gen: u8,
    pub apex_unlock_mortal_min_gen: u8,
    pub warrior_unlock_ascension_progress_bp: i64,
    pub unfunded_upkeep_readiness_decay_bp: u32,
    pub funded_upkeep_readiness_recover_bp: u32,
    pub min_unfunded_readiness_bp: u32,
    pub wargear_refit_base_days: u32,
    pub wargear_rd_base_days: u32,
    pub wargear_rd_cost_cr: i64,
    pub wargear_forge_base_days: u32,
    pub revival_standard_days: u32,
    pub revival_deluxe_days: u32,
    pub revival_warrior_cost_cr: i64,
    pub revival_apex_cost_cr: i64,
    pub revival_deluxe_cost_mult_bp: i64,
    pub revival_base_success_bp: i64,
    pub revival_per_tech_gen_bonus_bp: i64,
    pub revival_deluxe_bonus_bp: i64,
    pub revival_prior_attempt_penalty_bp: i64,
    pub revival_fail_integrity_loss_bp: u32,
}

impl VanguardDailyCfg {
    fn from_bundle(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        let lut_root = luts.and_then(|l| l.rule_at("/vanguard_daily"));
        let data_root = data.section("/combat/vanguard_wargear/tier_physics");
        let get = |k: &str, fb: i64| -> i64 {
            lut_root
                .and_then(|m| m.get(k))
                .and_then(Value::as_i64)
                .or_else(|| data_root.and_then(|m| m.get(k)).and_then(Value::as_i64))
                .unwrap_or(fb)
        };
        Self {
            pen_overmatch_max_bp: get("pen_overmatch_max_bp", 16_000),
            pen_overmatch_slope_bp: get("pen_overmatch_slope_bp", 3_500),
            glancing_min_bp: get("glancing_min_bp", 200).clamp(50, 5_000),
            shock_morale_max_penalty_bp: get("shock_morale_max_penalty_bp", 4_500).clamp(0, 8_000),
            shock_morale_scale_bp: get("shock_morale_scale_bp", 4_000).max(500),
            fort_breach_max_reduction_bp: get("fort_breach_max_reduction_bp", 7_500).clamp(0, 9_500),
            vanguard_embark_days: get("vanguard_embark_days", 1).max(1) as u32,
            apex_max_per_polity: get("apex_max_per_polity", 1).max(1) as usize,
            warriors_max_per_polity: get("warriors_max_per_polity", 0).max(0) as usize,
            warrior_wound_recovery_days: get("warrior_wound_recovery_days", 90).max(1) as u32,
            apex_wound_recovery_days: get("apex_wound_recovery_days", 180).max(1) as u32,
            apex_reawaken_cooldown_days: get("apex_reawaken_cooldown_days", 720).max(30) as u64,
            warrior_recruit_days: get("warrior_recruit_days", 180).max(1) as u32,
            warrior_recruit_cost_cr: get("warrior_recruit_cost_cr", 1_800).max(100),
            warrior_marginal_cost_step_bp: get("warrior_marginal_cost_step_bp", 2_500).max(0),
            warrior_recruit_manpower_draft: get("warrior_recruit_manpower_draft", 10_000).max(100),
            warrior_monthly_upkeep_cr: get("warrior_monthly_upkeep_cr", 45).max(5),
            apex_awaken_days: get("apex_awaken_days", 360).max(10) as u32,
            apex_awaken_cost_cr: get("apex_awaken_cost_cr", 4_500).max(100),
            apex_monarch_self_cost_cr: get("apex_monarch_self_cost_cr", 6_500).max(100),
            apex_awaken_manpower_draft: get("apex_awaken_manpower_draft", 25_000).max(1_000),
            apex_monthly_upkeep_cr: get("apex_monthly_upkeep_cr", 120).max(10),
            warrior_unlock_mortal_min_gen: get("warrior_unlock_mortal_min_gen", 3).clamp(1, 6) as u8,
            apex_unlock_mortal_min_gen: get("apex_unlock_mortal_min_gen", 4).clamp(1, 6) as u8,
            warrior_unlock_ascension_progress_bp: get("warrior_unlock_ascension_progress_bp", 5_000).clamp(1_000, 10_000),
            unfunded_upkeep_readiness_decay_bp: get("unfunded_upkeep_readiness_decay_bp", 1_800).clamp(100, 5_000) as u32,
            funded_upkeep_readiness_recover_bp: get("funded_upkeep_readiness_recover_bp", 1_200).clamp(100, 5_000) as u32,
            min_unfunded_readiness_bp: get("min_unfunded_readiness_bp", 3_500).clamp(1_000, 8_000) as u32,
            wargear_refit_base_days: get("wargear_refit_base_days", 6).max(1) as u32,
            wargear_rd_base_days: get("wargear_rd_base_days", 30).max(1) as u32,
            wargear_rd_cost_cr: get("wargear_rd_cost_cr", 140).max(10),
            wargear_forge_base_days: get("wargear_forge_base_days", 20).max(1) as u32,
            revival_standard_days: get("revival_standard_days", 120).max(15) as u32,
            revival_deluxe_days: get("revival_deluxe_days", 180).max(20) as u32,
            revival_warrior_cost_cr: get("revival_warrior_cost_cr", 480).max(50),
            revival_apex_cost_cr: get("revival_apex_cost_cr", 2_200).max(200),
            revival_deluxe_cost_mult_bp: get("revival_deluxe_cost_mult_bp", 18_500).max(11_000),
            revival_base_success_bp: get("revival_base_success_bp", 5_800).clamp(1_000, 9_500),
            revival_per_tech_gen_bonus_bp: get("revival_per_tech_gen_bonus_bp", 650).clamp(0, 1_500),
            revival_deluxe_bonus_bp: get("revival_deluxe_bonus_bp", 1_600).clamp(0, 3_500),
            revival_prior_attempt_penalty_bp: get("revival_prior_attempt_penalty_bp", 1_100).clamp(0, 4_000),
            revival_fail_integrity_loss_bp: get("revival_fail_integrity_loss_bp", 3_500).clamp(1_000, 10_000) as u32,
        }
    }

    #[inline]
    pub fn from_world(w: &WorldV2) -> Self {
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<VanguardDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }

    #[inline]
    pub fn from_data_and_luts(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        Self::from_bundle(data, luts)
    }
}

/// Pure-integer physical Armor-vs-Penetration multiplier (`bp`, `10_000 = 1.00×`).
/// - When `pen >= eff_armor`: full penetration + overmatch shock (`1.00× .. 1.60×`).
/// - When `pen < eff_armor`: cubic glancing attenuation `(pen / eff_armor)^3` down to `2%` seam floor!
/// This produces authentic dimensional dominance of higher tiers over mass levies purely from physics!
#[inline]
pub fn compute_armor_pen_mult_bp(
    pen: i64,
    armor: i64,
    armor_bypass_bp: i64,
    cfg: &VanguardDailyCfg,
) -> i128 {
    let bypass = armor_bypass_bp.clamp(0, 7_500);
    let eff_armor = ((armor.max(40) * (10_000 - bypass)) / 10_000).max(40) as i128;
    let eff_pen = pen.max(20) as i128;
    if eff_pen >= eff_armor {
        let excess_bp = ((eff_pen - eff_armor) * 10_000) / eff_armor;
        let bonus = (excess_bp * i128::from(cfg.pen_overmatch_slope_bp)) / 10_000;
        (10_000 + bonus).clamp(10_000, i128::from(cfg.pen_overmatch_max_bp))
    } else {
        // Pure-integer cubic decay: 10_000 * (pen / armor)^3
        let r_bp = (eff_pen * 10_000) / eff_armor; // 0..10_000
        let r2_bp = (r_bp * r_bp) / 10_000;
        let r3_bp = (r2_bp * r_bp) / 10_000;
        r3_bp.clamp(i128::from(cfg.glancing_min_bp), 10_000)
    }
}

/// Pure-integer Morale Shock multiplier (`bp`, `5_500..=10_000`):
/// When enemy peak shock pressure exceeds a formation's cohesion, mass levies suffer severe morale shock!
#[inline]
pub fn compute_shock_morale_mult_bp(
    enemy_shock: i64,
    defender_cohesion: i64,
    entropy_immune: bool,
    cfg: &VanguardDailyCfg,
) -> i128 {
    if enemy_shock <= defender_cohesion {
        return 10_000;
    }
    let gap = (enemy_shock - defender_cohesion) as i128;
    let mut pen_bp = (gap * i128::from(cfg.shock_morale_scale_bp)) / 600;
    if entropy_immune {
        pen_bp /= 3;
    }
    let clamped = pen_bp.clamp(0, i128::from(cfg.shock_morale_max_penalty_bp));
    (10_000 - clamped).max(5_000)
}

/// Resolve a polity's 7 basic-science frontier generations (`1..=6`) from its chartered Corp or public pool.
pub fn polity_frontier_gens(world: &WorldV2, polity_id: &str) -> BTreeMap<String, u8> {
    let pe = &world.contracts.patent_ecosystem;
    let cid_opt = world.host_corp_id_for_polity(polity_id);
    let mut out = BTreeMap::new();
    for f in TechFrontier::ALL {
        let g = if let Some(ref cid) = cid_opt {
            pe.effective_corp_frontier_gen_with_data(cid, f, world.data())
                .clamp(1, 6)
        } else {
            pe.public_pool_gen
                .get(&f)
                .copied()
                .unwrap_or(1)
                .clamp(1, 6)
        };
        out.insert(f.slug().to_string(), g);
    }
    out
}

/// Determine a polity's live natural route (from proclaimed/leading Ascension or preferred route)
/// and evaluate its gradual `Lv.1..Lv.5` army evolution stage purely from real tech, real industrial stock,
/// and real ascension progress (`DailyLuaCalls == 0`).
pub fn resolve_polity_army_evolution(world: &WorldV2, polity_id: &str) -> ResolvedArmyEvolution {
    let gens = polity_frontier_gens(world, polity_id);
    let vstate = world.governance.vanguard.polities.get(polity_id);
    let ps_opt = world.society.polities.get(polity_id);

    // Determine active route: proclaimed Ascension takes precedence, else highest-progress Ascension (>= 15%), else preferred_route.
    let mut chosen_route = vstate
        .map(|v| v.preferred_route)
        .unwrap_or(VanguardRouteKind::MortalSovereign);
    let mut asc_bp: i64 = 0;
    let mut asc_proclaimed = false;

    if let Some(ps) = ps_opt {
        let asc_score = |ar: &crate::v2::society::state::AscensionRouteState| -> i64 {
            if ar.proclaimed {
                10_000
            } else {
                ((i64::from(ar.tag_coverage_bp) + i64::from(ar.material_coverage_bp)) / 2)
                    .clamp(0, 10_000)
            }
        };
        for (rk, key) in [
            (VanguardRouteKind::SiliconSingularity, "silicon_forge"),
            (VanguardRouteKind::GeneSplicing, "bio_evolution"),
            (VanguardRouteKind::NoosphereResonance, "noosphere_resonance"),
        ] {
            if let Some(ar) = ps.ascension_routes.get(key) {
                let p = asc_score(ar);
                if ar.proclaimed {
                    chosen_route = rk;
                    asc_bp = p.max(9_000);
                    asc_proclaimed = true;
                    break;
                }
                if p > asc_bp && p >= 1_500 {
                    asc_bp = p;
                    if chosen_route == VanguardRouteKind::MortalSovereign {
                        chosen_route = rk;
                    }
                }
            }
        }
        if !asc_proclaimed {
            if let Some(k) = chosen_route.society_ascension_key() {
                if let Some(ar) = ps.ascension_routes.get(k) {
                    asc_bp = asc_score(ar);
                    asc_proclaimed = ar.proclaimed;
                }
            }
        }
    }

    let key_gen: u8 = match chosen_route {
        VanguardRouteKind::SiliconSingularity => gens
            .get("fire_control_supercomputing")
            .copied()
            .unwrap_or(1)
            .max(gens.get("keel_gravity_materials").copied().unwrap_or(1)),
        VanguardRouteKind::GeneSplicing => gens
            .get("closed_loop_biosphere")
            .copied()
            .unwrap_or(1),
        VanguardRouteKind::NoosphereResonance => gens
            .get("spacetime_fold_and_comms")
            .copied()
            .unwrap_or(1)
            .max(gens.get("fire_control_supercomputing").copied().unwrap_or(1)),
        VanguardRouteKind::MortalSovereign => gens
            .get("heavy_naval_ordnance")
            .copied()
            .unwrap_or(1)
            .max(gens.get("keel_gravity_materials").copied().unwrap_or(1)),
    };

    let route_key = chosen_route.as_str();
    let stages_opt = world
        .data()
        .section(&format!(
            "/combat/vanguard_wargear/doctrine_evolution_stages/{route_key}"
        ))
        .and_then(Value::as_array);
    let Some(stages) = stages_opt else {
        return ResolvedArmyEvolution {
            route_key: route_key.to_string(),
            level: 1,
            stage_label_zh: "I阶 · 制式军团".into(),
            army_flavor_zh: "常规制式部队".into(),
            supply_scale_bp: 10_000,
            ..Default::default()
        };
    };

    let mut best = stages.first();
    for st in stages {
        let min_gen = st.get("min_gen").and_then(Value::as_u64).unwrap_or(1) as u8;
        let min_asc = st
            .get("min_asc_progress_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let req_proc = st
            .get("requires_proclaimed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if key_gen >= min_gen && asc_bp >= min_asc && (!req_proc || asc_proclaimed) {
            best = Some(st);
        }
    }
    let Some(st) = best else {
        return ResolvedArmyEvolution::default();
    };

    // Real physical industrial supply coverage for the path's required hardware good!
    let upkeep_good = st
        .get("upkeep_good")
        .and_then(Value::as_str)
        .unwrap_or("armaments");
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    let stock_milli = if !cap_sys.is_empty() {
        world
            .assets
            .stock(
                &OwnerId::Market(polity_id.to_string()),
                &LocationId::System(cap_sys.to_string()),
                &ItemKey::resource(upkeep_good),
                None,
            )
            .raw()
            .max(0)
    } else {
        20_000
    };
    let supply_cover_bp = ((stock_milli * 10_000) / 15_000).clamp(2_000, 10_000);
    let scale_bp = 5_000 + supply_cover_bp / 2;
    let sc = |k: &str| -> i64 {
        (st.get(k).and_then(Value::as_i64).unwrap_or(0) * scale_bp) / 10_000
    };

    ResolvedArmyEvolution {
        route_key: route_key.to_string(),
        level: st.get("level").and_then(Value::as_u64).unwrap_or(1) as u8,
        stage_label_zh: st
            .get("stage_label_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        army_flavor_zh: st
            .get("army_flavor_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        armor_add: sc("armor_add"),
        pen_add: sc("pen_add"),
        casualty_mitigation_bp: sc("casualty_mitigation_bp"),
        fort_breach_add_bp: sc("fort_breach_add_bp"),
        armor_bypass_bp: sc("armor_bypass_bp"),
        shock_add: sc("shock_add"),
        cohesion_add: sc("cohesion_add"),
        combined_arms_bonus_bp: sc("combined_arms_bonus_bp"),
        regen_recovery_bp: sc("regen_recovery_bp"),
        supply_scale_bp: scale_bp,
    }
}

/// Resolve emergent `Lv.1..Lv.5` evolution stage for any of the 5 Wild/Crisis factions
/// directly from real galactic state (battles fought, Swarm cycle, rift corruption, galactic tech!).
pub fn resolve_crisis_faction_evolution(world: &WorldV2, faction_tag: &str) -> ResolvedArmyEvolution {
    let stages_opt = world
        .data()
        .section(&format!(
            "/combat/vanguard_wargear/crisis_faction_doctrines/{faction_tag}/stages"
        ))
        .and_then(Value::as_array);
    let Some(stages) = stages_opt else {
        return ResolvedArmyEvolution::default();
    };
    let xp = world
        .governance
        .vanguard
        .crisis_battle_xp
        .get(faction_tag)
        .copied()
        .unwrap_or(0);
    let year = (world.clock.day / 360) as u32;
    let level: usize = match faction_tag {
        // Ironfang grows organically from nonstop fighting + raids!
        "ironfang_holds" => (1 + (xp / 3).min(4)) as usize,
        // Void Swarm escalates across cycles & brood generations!
        "void_swarm" => {
            let cyc = world.governance.void_swarm.cycle_count.max(1);
            (cyc as usize + (xp / 4) as usize).clamp(1, 5)
        }
        // Silicant scales with galactic supercomputing tech + elapsed decades
        "silicant_concord" => {
            let max_ai_gen = world
                .contracts
                .patent_ecosystem
                .public_pool_gen
                .get(&TechFrontier::FireControlSupercomputing)
                .copied()
                .unwrap_or(1) as usize;
            (max_ai_gen.max(1 + (year / 25) as usize)).clamp(1, 5)
        }
        // Starweave awakens with psionic/noosphere activity + elapsed decades
        "starweave_court" => {
            let psi_pols = world
                .society
                .polities
                .values()
                .filter(|ps| {
                    ps.ascension_routes
                        .get("noosphere_resonance")
                        .is_some_and(|r| r.proclaimed || r.tag_coverage_bp >= 3_000)
                })
                .count();
            (1 + psi_pols + (year / 30) as usize).clamp(1, 5)
        }
        // Inversewake grows with rift corruption / chaos presence
        "inversewake_covenant" => (1 + (xp / 3) as usize + (year / 35) as usize).clamp(1, 5),
        _ => 1,
    };
    let st = &stages[(level - 1).min(stages.len().saturating_sub(1))];
    let g = |k: &str| st.get(k).and_then(Value::as_i64).unwrap_or(0);
    ResolvedArmyEvolution {
        route_key: faction_tag.to_string(),
        level: st.get("level").and_then(Value::as_u64).unwrap_or(level as u64) as u8,
        stage_label_zh: st
            .get("stage_label_zh")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        army_flavor_zh: String::new(),
        armor_add: g("armor_add"),
        pen_add: g("pen_add"),
        casualty_mitigation_bp: g("casualty_mitigation_bp"),
        fort_breach_add_bp: g("fort_breach_add_bp"),
        armor_bypass_bp: g("armor_bypass_bp"),
        shock_add: g("shock_add"),
        cohesion_add: g("cohesion_add"),
        combined_arms_bonus_bp: 0,
        regen_recovery_bp: g("regen_recovery_bp"),
        supply_scale_bp: 10_000,
    }
}

// ============================= 3. Authoritative Loadout Evaluation (Lua / Zero JS Math) =============================

pub fn evaluate_loadout_via_lua(
    world: &WorldV2,
    polity_id: &str,
    route_kind: VanguardRouteKind,
    is_apex: bool,
    doctrine_posture: ForceDoctrinePosture,
    equipped_part_ids: &[String],
    xp_battles: u32,
) -> Result<VanguardCombatStats, CoreError> {
    let gens = polity_frontier_gens(world, polity_id);
    let mut part_q = serde_json::Map::new();
    if let Some(vs) = world.governance.vanguard.polities.get(polity_id) {
        for (pid, &qbp) in &vs.researched_part_quality_bp {
            part_q.insert(pid.clone(), json!(qbp));
        }
    }
    let ctx = json!({
        "route_kind": route_kind.as_str(),
        "is_apex": is_apex,
        "doctrine_posture": doctrine_posture.as_str(),
        "frontier_gens": gens,
        "part_quality_bp": part_q,
        "equipped_part_ids": equipped_part_ids,
        "xp_battles": xp_battles,
    });
    let val = eval_world_lua_policy(
        world,
        "combat/vanguard_wargear.lua",
        "evaluate_wargear_loadout",
        &ctx,
    )?;
    let errors: Vec<String> = val
        .get("errors")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let gi = |k: &str, fb: i64| val.get(k).and_then(Value::as_i64).unwrap_or(fb);
    Ok(VanguardCombatStats {
        valid: val.get("valid").and_then(Value::as_bool).unwrap_or(errors.is_empty()),
        errors,
        armor_tier: gi("armor_tier", 400),
        penetration: gi("penetration", 400),
        firepower: gi("firepower", 500),
        defense: gi("defense", 500),
        fort_breach_bp: gi("fort_breach_bp", 1_000),
        shock_pressure: gi("shock_pressure", 300),
        cohesion: gi("cohesion", 800),
        cohesion_aura_bp: gi("cohesion_aura_bp", 250),
        regen_bp: gi("regen_bp", 150),
        pd_evasion_bp: gi("pd_evasion_bp", 1_200),
        mobility_bp: gi("mobility_bp", 10_000),
        power_output: gi("power_output", 100),
        power_draw: gi("power_draw", 0),
        heat_capacity: gi("heat_capacity", 100),
        heat_gen: gi("heat_gen", 0),
        total_mass: gi("total_mass", 60),
    })
}

fn find_catalog_part<'a>(data: &'a CompiledV2Data, part_id: &str) -> Option<&'a Value> {
    data.section("/combat/vanguard_wargear/wargear_catalog")
        .and_then(Value::as_array)?
        .iter()
        .find(|p| p.get("id").and_then(Value::as_str) == Some(part_id))
}

fn recompute_warrior_stats(world: &mut WorldV2, polity_id: &str, warrior_id: &str) -> Result<(), CoreError> {
    let (route_kind, is_apex, posture, part_ids, xp) = {
        let Some(vs) = world.governance.vanguard.polities.get(polity_id) else {
            return Ok(());
        };
        let w = if vs.apex.as_ref().is_some_and(|a| a.id == warrior_id) {
            vs.apex.as_ref().unwrap()
        } else if let Some(found) = vs.warriors.iter().find(|x| x.id == warrior_id) {
            found
        } else {
            return Ok(());
        };
        let pids: Vec<String> = w
            .slots
            .iter()
            .filter_map(|opt| {
                opt.as_ref()
                    .and_then(|iid| vs.armory.get(iid))
                    .map(|it| it.part_id.clone())
            })
            .collect();
        (w.route_kind, w.is_apex, vs.doctrine_posture, pids, w.xp_battles)
    };
    let stats = evaluate_loadout_via_lua(world, polity_id, route_kind, is_apex, posture, &part_ids, xp)?;
    if let Some(vs) = world.governance.vanguard.polities.get_mut(polity_id) {
        if let Some(ref mut a) = vs.apex {
            if a.id == warrior_id {
                a.stats = stats;
                return Ok(());
            }
        }
        if let Some(w) = vs.warriors.iter_mut().find(|x| x.id == warrior_id) {
            w.stats = stats;
        }
    }
    Ok(())
}

// ============================= 4. Player & AI Commands (100% Timed + Cancellable!) =============================

/// Set polity's Force Quality Doctrine (`MassLevy` / `BalancedArms` / `EliteSpearhead`) & preferred evolution route.
pub fn set_force_doctrine(
    world: &mut WorldV2,
    polity_id: &str,
    posture_str: &str,
    preferred_route_str: Option<&str>,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    let posture = ForceDoctrinePosture::parse_str(posture_str)?;
    let route = match preferred_route_str {
        Some(s) if !s.trim().is_empty() => Some(VanguardRouteKind::parse_str(s)?),
        _ => None,
    };
    let warrior_ids: Vec<String> = {
        let vs = world
            .governance
            .vanguard
            .polities
            .entry(polity_id.to_string())
            .or_default();
        vs.doctrine_posture = posture;
        if let Some(r) = route {
            vs.preferred_route = r;
        }
        let mut ids: Vec<String> = vs.warriors.iter().map(|w| w.id.clone()).collect();
        if let Some(ref a) = vs.apex {
            ids.push(a.id.clone());
        }
        ids
    };
    for wid in warrior_ids {
        recompute_warrior_stats(world, polity_id, &wid)?;
    }
    let evo = resolve_polity_army_evolution(world, polity_id);
    Ok(format!(
        "建军路线已切换为「{}」，当前战法演化：{}",
        posture.label_zh(),
        evo.stage_label_zh
    ))
}

/// Evaluate strict 2-stage route-locked unlock eligibility for ALL 4 vanguard routes:
/// - Transcendent Ascensions (`gene_splicing`, `silicon_singularity`, `noosphere_resonance`):
///   Stage 1 (Space Warriors): Phase-transition depth (`covered_layers >= req`, `tag_coverage >= req * 50%`,
///     `material_coverage >= req * 50%`, `corp_gen >= min_gen - 1`) OR already proclaimed.
///   Stage 2 (National Champion in Hall of Laureates): Corresponding ascension `proclaimed == true`.
/// - Pure Unascended Humanity (`mortal_sovereign`, Option A):
///   Superseded once any of the 3 transcendent ascensions is proclaimed!
///   Stage 1 (Space Warriors): `keel_gravity_materials >= G3 && heavy_naval_ordnance >= G3`.
///   Stage 2 (National Champion): `(keel_gravity_materials >= G4 && heavy_naval_ordnance >= G4) || cosmopolitan_ark.proclaimed`.
pub fn evaluate_vanguard_route_gates(
    world: &WorldV2,
    polity_id: &str,
) -> (VanguardRouteKind, Vec<ViewVanguardRouteGate>) {
    let cfg = VanguardDailyCfg::from_world(world);
    let data = world.data();
    let gens = polity_frontier_gens(world, polity_id);
    let ps = world.society.polities.get(polity_id);

    // Check if any of the 3 transcendent ascensions is already proclaimed (locks empire strictly to that path!)
    let proclaimed_transcendent: Option<VanguardRouteKind> = [
        VanguardRouteKind::GeneSplicing,
        VanguardRouteKind::SiliconSingularity,
        VanguardRouteKind::NoosphereResonance,
    ]
    .into_iter()
    .find(|r| {
        r.society_ascension_key()
            .and_then(|k| ps.and_then(|s| s.ascension_routes.get(k)))
            .is_some_and(|ar| ar.proclaimed)
    });

    let cosmopolitan_proclaimed = ps
        .and_then(|s| s.ascension_routes.get("cosmopolitan_ark"))
        .is_some_and(|ar| ar.proclaimed);

    let keel_gen = gens.get("keel_gravity_materials").copied().unwrap_or(1);
    let ord_gen = gens.get("heavy_naval_ordnance").copied().unwrap_or(1);

    let all_routes = [
        VanguardRouteKind::MortalSovereign,
        VanguardRouteKind::GeneSplicing,
        VanguardRouteKind::SiliconSingularity,
        VanguardRouteKind::NoosphereResonance,
    ];
    let mut gates = Vec::with_capacity(4);
    for r in all_routes {
        let superseded = proclaimed_transcendent.is_some_and(|p| p != r);
        let (label_zh, warrior_unlocked, apex_unlocked, progress_bp, warrior_hint, apex_hint) =
            if r == VanguardRouteKind::MortalSovereign {
                let w_gen = cfg.warrior_unlock_mortal_min_gen;
                let a_gen = cfg.apex_unlock_mortal_min_gen;
                let w_ok = !superseded && keel_gen >= w_gen && ord_gen >= w_gen;
                let a_ok = !superseded
                    && ((keel_gen >= a_gen && ord_gen >= a_gen) || cosmopolitan_proclaimed);
                let p_bp = if superseded {
                    0
                } else if a_ok {
                    10_000
                } else {
                    let denom = (i64::from(a_gen) * 2).max(2);
                    let num = i64::from(keel_gen.min(a_gen)) + i64::from(ord_gen.min(a_gen));
                    ((num * 10_000) / denom).clamp(0, 9_500) as u32
                };
                let w_hint = if superseded {
                    format!(
                        "本国已宣告「{}」，精英体系已唯一绑定该飞升路线",
                        proclaimed_transcendent.unwrap().apex_title_zh()
                    )
                } else if w_ok {
                    format!("已解锁：纯人类军工达标（龙骨 G{keel_gen} / 重炮 G{ord_gen}），可遴选「铁誓破阵者」")
                } else {
                    format!(
                        "未解锁：需龙骨材料与电磁重炮基础科研均达 G{w_gen}（当前 龙骨 G{keel_gen} / 重炮 G{ord_gen}）"
                    )
                };
                let a_hint = if superseded {
                    w_hint.clone()
                } else if a_ok {
                    "已解锁：可铸造名人堂唯一冠军「万军执旗者」，或由皇帝亲身自我改造御驾亲征".to_string()
                } else {
                    format!(
                        "未解锁：需龙骨材料与电磁重炮均达 G{a_gen}（当前 G{keel_gen}/G{ord_gen}）或完成「星城启蒙共同体」宣告"
                    )
                };
                ("凡人巅峰 · 纯工业重装", w_ok, a_ok, p_bp, w_hint, a_hint)
            } else {
                let soc_key = r.society_ascension_key().unwrap_or("");
                let rdef = data.section(&format!("/society/compact_and_ascension/ascension_routes/{soc_key}"));
                let soc_label = rdef
                    .and_then(|v| v.get("label_zh"))
                    .and_then(Value::as_str)
                    .unwrap_or(soc_key);
                let req_layers = rdef
                    .and_then(|v| v.get("required_layers"))
                    .and_then(Value::as_u64)
                    .unwrap_or(3) as u8;
                let req_tag = rdef
                    .and_then(|v| v.get("min_tag_coverage_bp"))
                    .and_then(Value::as_i64)
                    .unwrap_or(16_000);
                let req_mat = rdef
                    .and_then(|v| v.get("min_material_intensity_bp"))
                    .and_then(Value::as_i64)
                    .unwrap_or(4_000);
                let req_frontier = rdef
                    .and_then(|v| v.get("min_corp_frontier"))
                    .and_then(Value::as_str)
                    .unwrap_or("closed_loop_biosphere");
                let req_gen = rdef
                    .and_then(|v| v.get("min_corp_gen"))
                    .and_then(Value::as_u64)
                    .unwrap_or(4) as u8;
                let stage1_gen = req_gen.saturating_sub(1).max(2);
                let stage1_tag = (req_tag * cfg.warrior_unlock_ascension_progress_bp) / 10_000;
                let stage1_mat = (req_mat * cfg.warrior_unlock_ascension_progress_bp) / 10_000;

                let ar = ps.and_then(|s| s.ascension_routes.get(soc_key));
                let cur_layers = ar.map(|a| a.covered_layers).unwrap_or(0);
                let cur_tag = ar.map(|a| i64::from(a.tag_coverage_bp)).unwrap_or(0);
                let cur_mat = ar.map(|a| i64::from(a.material_coverage_bp)).unwrap_or(0);
                let proclaimed = ar.is_some_and(|a| a.proclaimed);
                let cur_gen = gens.get(req_frontier).copied().unwrap_or(1);

                let phase_ready = cur_layers >= req_layers
                    && cur_tag >= stage1_tag
                    && cur_mat >= stage1_mat
                    && cur_gen >= stage1_gen;
                let w_ok = !superseded && (proclaimed || phase_ready);
                let a_ok = !superseded && proclaimed;

                let p_bp = if superseded {
                    0
                } else if proclaimed {
                    10_000
                } else {
                    let l_p = ((i64::from(cur_layers.min(req_layers)) * 10_000) / i64::from(req_layers.max(1))).min(10_000);
                    let t_p = ((cur_tag.min(req_tag) * 10_000) / req_tag.max(1)).min(10_000);
                    let m_p = ((cur_mat.min(req_mat) * 10_000) / req_mat.max(1)).min(10_000);
                    let g_p = ((i64::from(cur_gen.min(req_gen)) * 10_000) / i64::from(req_gen.max(1))).min(10_000);
                    ((l_p + t_p + m_p + g_p) / 4).clamp(0, 9_500) as u32
                };

                let w_hint = if superseded {
                    format!(
                        "本国已锁定其他飞升路线，无法跨线征募「{}」",
                        r.warrior_title_zh()
                    )
                } else if w_ok {
                    format!("第一段已解锁：「{soc_label}」已进入相变期，可遴选「{}」", r.warrior_title_zh())
                } else {
                    format!(
                        "第一段未解锁：需「{soc_label}」三层思潮齐全（{cur_layers}/{req_layers}层）、思潮≥{}%（{}%）、产业≥{}%（{}%）且核心科研≥G{stage1_gen}（G{cur_gen}）",
                        stage1_tag / 100,
                        cur_tag / 100,
                        stage1_mat / 100,
                        cur_mat / 100,
                    )
                };
                let a_hint = if superseded {
                    w_hint.clone()
                } else if a_ok {
                    format!("第二段已解锁：已完成「{soc_label}」宣告，可觉醒名人堂唯一冠军「{}」或由皇帝自我改造", r.apex_title_zh())
                } else {
                    format!("第二段未解锁：需在「主体思想 → 飞升相变征兆」正式完成「{soc_label}」飞升宣告")
                };
                (soc_label, w_ok, a_ok, p_bp, w_hint, a_hint)
            };

        gates.push(ViewVanguardRouteGate {
            route_key: r.as_str().to_string(),
            label_zh: label_zh.to_string(),
            warrior_title_zh: r.warrior_title_zh().to_string(),
            apex_title_zh: r.apex_title_zh().to_string(),
            warrior_unlocked,
            apex_unlocked,
            superseded,
            is_active_path: false,
            progress_bp,
            warrior_gate_hint_zh: warrior_hint,
            apex_gate_hint_zh: apex_hint,
        });
    }

    let pref = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .map(|v| v.preferred_route)
        .unwrap_or(VanguardRouteKind::MortalSovereign);
    let active_route = if let Some(p) = proclaimed_transcendent {
        p
    } else if gates
        .iter()
        .any(|g| g.route_key == pref.as_str() && g.warrior_unlocked)
    {
        pref
    } else if let Some(best) = gates
        .iter()
        .filter(|g| g.warrior_unlocked)
        .max_by_key(|g| g.progress_bp)
    {
        VanguardRouteKind::parse_str(&best.route_key).unwrap_or(VanguardRouteKind::MortalSovereign)
    } else {
        pref
    };

    for g in &mut gates {
        if g.route_key == active_route.as_str() {
            g.is_active_path = true;
        }
    }

    (active_route, gates)
}

/// Authoritative battleship-grade recruitment cost & upkeep quote via `combat/vanguard_wargear.lua`.
pub fn quote_vanguard_recruit_via_lua(
    world: &WorldV2,
    is_apex: bool,
    is_monarch_self: bool,
    active_warrior_count: usize,
) -> (i64, i64, u32, i64) {
    let cfg = VanguardDailyCfg::from_world(world);
    let ctx = json!({
        "is_apex": is_apex,
        "is_monarch_self": is_monarch_self,
        "active_warrior_count": active_warrior_count as i64,
    });
    if let Ok(val) = eval_world_lua_policy(
        world,
        "combat/vanguard_wargear.lua",
        "compute_vanguard_recruit_quote",
        &ctx,
    ) {
        let cost = val.get("cost_cr").and_then(Value::as_i64).unwrap_or(0);
        let draft = val.get("manpower_draft").and_then(Value::as_i64).unwrap_or(-1);
        let days = val.get("total_days").and_then(Value::as_u64).unwrap_or(0) as u32;
        let upkeep = val.get("monthly_upkeep_cr").and_then(Value::as_i64).unwrap_or(0);
        if cost > 0 && draft >= 0 && days > 0 && upkeep > 0 {
            return (cost, draft, days, upkeep);
        }
    }
    if is_apex {
        let cost = if is_monarch_self {
            cfg.apex_monarch_self_cost_cr
        } else {
            cfg.apex_awaken_cost_cr
        };
        let draft = if is_monarch_self {
            0
        } else {
            cfg.apex_awaken_manpower_draft
        };
        (cost, draft, cfg.apex_awaken_days, cfg.apex_monthly_upkeep_cr)
    } else {
        let mult_bp = 10_000 + (active_warrior_count as i64) * cfg.warrior_marginal_cost_step_bp;
        let cost = ((cfg.warrior_recruit_cost_cr * mult_bp) / 10_000).max(cfg.warrior_recruit_cost_cr);
        (
            cost,
            cfg.warrior_recruit_manpower_draft,
            cfg.warrior_recruit_days,
            cfg.warrior_monthly_upkeep_cr,
        )
    }
}

/// Returns `Some(reason_zh)` whenever the reigning Emperor personally underwent self-augmentation
/// (`apex.is_monarch_self == true`) and is currently away from the Empire's capital planet on campaign,
/// locking all manual Direct-Rule planetary controls until the Monarch returns home to the capital!
pub fn is_monarch_away_direct_rule_locked(world: &WorldV2, polity_id: &str) -> Option<String> {
    let apex = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .and_then(|vs| vs.apex.as_ref())?;
    if !apex.is_monarch_self {
        return None;
    }
    let cap_pl = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.as_str())
        .unwrap_or("");
    match &apex.location {
        VanguardLocation::Planet { planet_id } if planet_id == cap_pl => None,
        VanguardLocation::HallOfHeroes { .. } => None,
        VanguardLocation::Ship { ship_id } => {
            let sname = world
                .assets
                .ships
                .get(ship_id)
                .map(|s| s.name.as_str())
                .unwrap_or(ship_id.as_str());
            Some(format!(
                "皇帝正御驾亲征在舰「{sname}」，离京出征期间所有直辖领无法亲自操控！请让皇帝返回首都行星下舰即可恢复亲政。"
            ))
        }
        VanguardLocation::Planet { planet_id } => {
            let pname = world
                .galaxy
                .planets
                .get(planet_id)
                .map(|p| p.name.as_str())
                .unwrap_or(planet_id.as_str());
            Some(format!(
                "皇帝正亲征驻守外星「{pname}」，未坐镇首都期间所有直辖领无法亲自操控！班师回首都即可恢复亲政。"
            ))
        }
        VanguardLocation::Recovering { days_left, .. } => Some(format!(
            "皇帝御驾亲征重伤休养中（余 {days_left} 日），伤愈归朝前所有直辖领暂无法亲自操控！"
        )),
        VanguardLocation::Fallen { .. } => Some(
            "皇帝御驾亲征陨落停灵休眠棺，直辖领陷入摄政停摆！请立即前往装甲整备殿启动圣匣抢救复活皇帝！"
                .to_string(),
        ),
    }
}

/// Queue timed recruitment of an individually named Space Warrior (NO hard count cap — naturally limited
/// by battleship-grade progressive cost, manpower screening & monthly upkeep!) OR awakening of the
/// Hall-of-Laureates unique National Apex Champion (subject OR Emperor self-augmentation).
/// Strictly enforces 2-stage route-locked unlock gates and conserves money & natural persons!
pub fn start_vanguard_recruit(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    is_apex: bool,
    is_monarch_self: bool,
    route_str: Option<&str>,
    custom_name: Option<&str>,
) -> Result<String, CoreError> {
    let cfg = VanguardDailyCfg::from_world(world);
    let cap_pl = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let effective_planet_id = if is_apex && is_monarch_self {
        cap_pl.clone()
    } else {
        planet_id.to_string()
    };
    let Some(pl) = world.galaxy.planets.get(&effective_planet_id) else {
        return Err(CoreError::InvalidAction(format!(
            "找不到星球: {effective_planet_id}"
        )));
    };
    if pl.owner_polity.as_deref() != Some(polity_id) || pl.stage != ColonizationStage::Operational {
        return Err(CoreError::InvalidAction(
            "只能在已运营的本国星球启动遴选/觉醒试炼".into(),
        ));
    }

    let (active_route, route_gates) = evaluate_vanguard_route_gates(world, polity_id);
    let route_kind = match route_str {
        Some(s) if !s.trim().is_empty() => VanguardRouteKind::parse_str(s)?,
        _ => active_route,
    };
    let gate = route_gates
        .iter()
        .find(|g| g.route_key == route_kind.as_str())
        .ok_or_else(|| CoreError::InvalidAction("未知精英演化路线".into()))?;

    let active_warrior_count = {
        let vs = world
            .governance
            .vanguard
            .polities
            .entry(polity_id.to_string())
            .or_default();
        if is_apex {
            let apex_active = vs.apex.as_ref().is_some_and(|a| {
                !matches!(a.location, VanguardLocation::HallOfHeroes { .. })
            });
            if apex_active || vs.recruit_queue.iter().any(|j| j.is_apex) {
                return Err(CoreError::InvalidAction(
                    "圣殿与桂冠殿堂的「帝国至高战神（国家冠军）」席位已有在任或在铸者，该席位天然唯一".into(),
                ));
            }
            if world.clock.day < vs.apex_reawaken_ready_day {
                return Err(CoreError::InvalidAction(format!(
                    "战神陨落后需重新蓄能，还需等待 {} 日",
                    vs.apex_reawaken_ready_day - world.clock.day
                )));
            }
            if !gate.apex_unlocked {
                return Err(CoreError::InvalidAction(gate.apex_gate_hint_zh.clone()));
            }
        } else {
            if is_monarch_self {
                return Err(CoreError::InvalidAction(
                    "皇帝亲身自我改造仅适用于进入圣殿与桂冠殿堂的「国家冠军（战神）」唯一席位".into(),
                ));
            }
            if !gate.warrior_unlocked {
                return Err(CoreError::InvalidAction(gate.warrior_gate_hint_zh.clone()));
            }
            let cur_cnt = vs
                .warriors
                .iter()
                .filter(|w| !matches!(w.location, VanguardLocation::HallOfHeroes { .. }))
                .count()
                + vs.recruit_queue.iter().filter(|j| !j.is_apex).count();
            if cfg.warriors_max_per_polity > 0 && cur_cnt >= cfg.warriors_max_per_polity {
                return Err(CoreError::InvalidAction(format!(
                    "独立星际战士编制已达上限（{}/{} 名）",
                    cur_cnt, cfg.warriors_max_per_polity
                )));
            }
        }
        vs.warriors
            .iter()
            .filter(|w| !matches!(w.location, VanguardLocation::HallOfHeroes { .. }))
            .count()
            + vs.recruit_queue.iter().filter(|j| !j.is_apex).count()
    };

    let (cost_cr, draft_need, total_days, _upkeep_cr) =
        quote_vanguard_recruit_via_lua(world, is_apex, is_apex && is_monarch_self, active_warrior_count);
    let cost = Milli::from_int(cost_cr);

    // Reserve conserved candidate manpower when drafting subjects (Emperor self-augmentation drafts 0 conscripts!)
    let (mut from_res, mut from_civ) = (0i64, 0i64);
    if draft_need > 0 {
        let pool = world
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.pop_pools.get_mut(&effective_planet_id))
            .ok_or_else(|| CoreError::InvalidAction("找不到星球人口池".into()))?;
        let avail = pool.naval_reserve_persons + pool.civilian_persons;
        if avail < draft_need {
            return Err(CoreError::InvalidAction(format!(
                "星球可遴选兵源不足（需 {draft_need} 人参与淬炼，当前可用 {avail} 人）"
            )));
        }
        from_res = pool.naval_reserve_persons.min(draft_need);
        from_civ = draft_need - from_res;
        pool.naval_reserve_persons -= from_res;
        pool.civilian_persons -= from_civ;
        pool.ground_training_persons += draft_need;
    }

    let job_id = world.ids.alloc(if is_apex { "vapx" } else { "vwarr" });
    if let Err(e) = super::work_orders::hold(
        world,
        &job_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        cost,
        u64::from(total_days),
        if is_apex && is_monarch_self {
            format!("皇帝亲身终极改造：{}", route_kind.apex_title_zh())
        } else if is_apex {
            format!("国家冠军觉醒铸造：{}", route_kind.apex_title_zh())
        } else {
            format!("星际战士战舰级遴选淬炼：{}", route_kind.warrior_title_zh())
        },
    ) {
        if draft_need > 0 {
            if let Some(pool) = world
                .polities
                .get_mut(polity_id)
                .and_then(|p| p.pop_pools.get_mut(&effective_planet_id))
            {
                pool.ground_training_persons -= draft_need;
                pool.naval_reserve_persons += from_res;
                pool.civilian_persons += from_civ;
            }
        }
        return Err(e);
    }

    let next_idx = active_warrior_count + 1;
    let monarch_title = world
        .polities
        .get(polity_id)
        .map(|p| format!("{}·御驾亲征", p.name))
        .unwrap_or_else(|| "帝国皇帝·御驾亲征".to_string());
    let name = custom_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if is_apex && is_monarch_self {
                monarch_title
            } else if is_apex {
                route_kind.apex_title_zh().to_string()
            } else {
                format!("{}·第{}号", route_kind.warrior_title_zh(), next_idx)
            }
        });

    world
        .governance
        .vanguard
        .polities
        .entry(polity_id.to_string())
        .or_default()
        .recruit_queue
        .push(VanguardRecruitJob {
            job_id: job_id.clone(),
            is_apex,
            is_monarch_self: is_apex && is_monarch_self,
            route_kind,
            planet_id: effective_planet_id,
            custom_name: name.clone(),
            drafted_persons: draft_need,
            started_day: world.clock.day,
            total_days,
            days_left: total_days,
            cost_escrowed: cost,
        });

    if is_apex && is_monarch_self {
        Ok(format!(
            "👑 已启动皇帝亲身终极改造「{name}」（{job_id} · 工期 {total_days} 日 · 托管 {cost_cr} Cr；改造完成并登舰出征离京期间，所有直辖领将锁定无法亲自操控）"
        ))
    } else {
        Ok(format!(
            "已立项「{name}」试炼工单（{job_id} · 工期 {total_days} 日 · 托管 {cost_cr} Cr · 抽调 {draft_need} 兵源，可随时取消）"
        ))
    }
}

/// Fair regret/cancellation for any in-progress Space Warrior recruit or Apex awakening job (100% conserved!).
pub fn cancel_vanguard_recruit(
    world: &mut WorldV2,
    polity_id: &str,
    job_id: &str,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .and_then(|v| v.recruit_queue.iter().position(|j| j.job_id == job_id))
        .ok_or_else(|| CoreError::InvalidAction("未找到对应战神/星际战士试炼工单".into()))?;
    let job = world
        .governance
        .vanguard
        .polities
        .get_mut(polity_id)
        .unwrap()
        .recruit_queue
        .remove(idx);
    let refund = super::work_orders::settle(&mut world.ledger, &job.job_id, u64::from(job.days_left))?;
    if job.drafted_persons > 0 {
        if let Some(pool) = world
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.pop_pools.get_mut(&job.planet_id))
        {
            pool.ground_training_persons -= job.drafted_persons;
            pool.naval_reserve_persons += job.drafted_persons;
        }
    }
    Ok(format!(
        "已取消「{}」试炼，退回 {} Cr 且 {} 名候选人全数归队",
        job.custom_name,
        refund.raw() / 1_000,
        job.drafted_persons
    ))
}

/// Queue timed Wargear Part R&D prototype (raises quality_bp iteratively!) or physical Wargear Forging into Armory.
/// Can be executed by EITHER the Lord (Imperial Armory) OR the host MegaCorp (Corporate Wargear Lab)!
pub fn start_wargear_forge_or_rd(
    world: &mut WorldV2,
    polity_id: &str,
    corp_id: Option<&str>,
    part_id: &str,
    is_rd_prototype: bool,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = VanguardDailyCfg::from_world(world);
    let Some(part) = find_catalog_part(&data, part_id) else {
        return Err(CoreError::InvalidAction(format!("未知单兵战甲部件: {part_id}")));
    };
    let label_zh = part
        .get("label_zh")
        .and_then(Value::as_str)
        .unwrap_or(part_id)
        .to_string();
    let frontier = part.get("frontier").and_then(Value::as_str).unwrap_or("");
    let min_gen = part.get("min_gen").and_then(Value::as_u64).unwrap_or(1) as u8;
    let gens = polity_frontier_gens(world, polity_id);
    let cur_gen = gens.get(frontier).copied().unwrap_or(1);
    if cur_gen < min_gen {
        return Err(CoreError::InvalidAction(format!(
            "「{label_zh}」需要对应基础科学领域达 G{min_gen}（当前 G{cur_gen}）"
        )));
    }

    let cost_cr = if is_rd_prototype {
        cfg.wargear_rd_cost_cr
    } else {
        part.get("forge_cost_cr")
            .and_then(Value::as_i64)
            .unwrap_or(100)
    };
    let total_days = if is_rd_prototype {
        cfg.wargear_rd_base_days
    } else {
        part.get("forge_days")
            .and_then(Value::as_u64)
            .unwrap_or(u64::from(cfg.wargear_forge_base_days)) as u32
    };
    let cost = Milli::from_int(cost_cr);

    let (payer, sponsor_is_corp) = if let Some(cid) = corp_id {
        (AccountId::Corp(cid.to_string()), true)
    } else {
        (AccountId::Polity(polity_id.to_string()), false)
    };
    let job_id = world.ids.alloc(if is_rd_prototype { "wgrd" } else { "wgfg" });
    super::work_orders::hold(
        world,
        &job_id,
        payer,
        AccountId::Households(polity_id.to_string()),
        cost,
        u64::from(total_days),
        if is_rd_prototype {
            format!("单兵部件迭代试制研发：{label_zh}")
        } else {
            format!("单兵战甲部件锻造：{label_zh}")
        },
    )?;

    let cur_q = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .and_then(|v| v.researched_part_quality_bp.get(part_id).copied())
        .unwrap_or(10_000);
    let target_q = if is_rd_prototype {
        (cur_q + 750).min(14_500)
    } else {
        cur_q
    };

    world
        .governance
        .vanguard
        .polities
        .entry(polity_id.to_string())
        .or_default()
        .forge_queue
        .push(WargearForgeJob {
            job_id: job_id.clone(),
            is_rd_prototype,
            part_id: part_id.to_string(),
            label_zh: label_zh.clone(),
            sponsor_is_corp,
            corp_id: corp_id.map(str::to_string),
            started_day: world.clock.day,
            total_days,
            days_left: total_days,
            cost_escrowed: cost,
            quality_target_bp: target_q,
        });

    Ok(format!(
        "已排入「{label_zh}」{}队列（{job_id} · 工期 {total_days} 日 · 托管 {} Cr，可随时取消）",
        if is_rd_prototype { "迭代研发" } else { "锻造" },
        cost_cr
    ))
}

/// Fair regret/cancellation for any in-progress wargear R&D or forging job.
pub fn cancel_wargear_job(
    world: &mut WorldV2,
    polity_id: &str,
    job_id: &str,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .and_then(|v| v.forge_queue.iter().position(|j| j.job_id == job_id))
        .ok_or_else(|| CoreError::InvalidAction("未找到对应单兵装备研发/锻造工单".into()))?;
    let job = world
        .governance
        .vanguard
        .polities
        .get_mut(polity_id)
        .unwrap()
        .forge_queue
        .remove(idx);
    let refund = super::work_orders::settle(&mut world.ledger, &job.job_id, u64::from(job.days_left))?;
    Ok(format!(
        "已取消「{}」工单，退回 {} Cr",
        job.label_zh,
        refund.raw() / 1_000
    ))
}

/// Queue a timed armory refit installing specific forged `WargearItem`s onto an individual Warrior or Apex!
/// Validates power/heat/apex-only rules via authoritative `vanguard_wargear.lua` BEFORE queuing!
pub fn start_vanguard_equip_refit(
    world: &mut WorldV2,
    polity_id: &str,
    warrior_id: &str,
    slot_items: &BTreeMap<String, Option<String>>,
) -> Result<String, CoreError> {
    let cfg = VanguardDailyCfg::from_world(world);
    let (route_kind, is_apex, posture, mut next_slots, xp, loc_sys) = {
        let Some(vs) = world.governance.vanguard.polities.get(polity_id) else {
            return Err(CoreError::InvalidAction("尚未组建战神/星际战士军械库".into()));
        };
        if vs.refit_queue.iter().any(|r| r.warrior_id == warrior_id) {
            return Err(CoreError::InvalidAction("该战士正在军械库换装调试中，请先等待或取消".into()));
        }
        let w = if vs.apex.as_ref().is_some_and(|a| a.id == warrior_id) {
            vs.apex.as_ref().unwrap()
        } else if let Some(found) = vs.warriors.iter().find(|x| x.id == warrior_id) {
            found
        } else {
            return Err(CoreError::InvalidAction(format!("找不到战神/星际战士: {warrior_id}")));
        };
        let sys = match &w.location {
            VanguardLocation::Planet { planet_id }
            | VanguardLocation::Recovering { planet_id, .. }
            | VanguardLocation::Fallen {
                recovery_planet_id: planet_id,
                ..
            } => world
                .galaxy
                .planets
                .get(planet_id)
                .map(|p| p.system_id.clone())
                .unwrap_or_default(),
            VanguardLocation::Ship { ship_id } => world
                .assets
                .ships
                .get(ship_id)
                .and_then(|s| match &s.location {
                    LocationId::System(sid) | LocationId::Depot(sid) => Some(sid.clone()),
                    _ => None,
                })
                .unwrap_or_default(),
            VanguardLocation::HallOfHeroes { .. } => {
                return Err(CoreError::InvalidAction("该英灵已永铭英灵殿，无法换装".into()));
            }
        };
        (w.route_kind, w.is_apex, vs.doctrine_posture, w.slots.clone(), w.xp_battles, sys)
    };

    {
        let vs = &world.governance.vanguard.polities[polity_id];
        for (slot_key, item_opt) in slot_items {
            let Some(slot) = WargearSlot::parse_str(slot_key) else {
                return Err(CoreError::InvalidAction(format!("未知装备槽位: {slot_key}")));
            };
            if let Some(iid) = item_opt {
                let Some(it) = vs.armory.get(iid) else {
                    return Err(CoreError::InvalidAction(format!("军械库中找不到装备件: {iid}")));
                };
                if it.slot != slot {
                    return Err(CoreError::InvalidAction("装备件与目标槽位不匹配".into()));
                }
                if let Some(ref holder) = it.equipped_by {
                    if holder != warrior_id {
                        return Err(CoreError::InvalidAction("该部件已装备在其他战士身上，请先卸下".into()));
                    }
                }
                next_slots[slot.idx()] = Some(iid.clone());
            } else {
                next_slots[slot.idx()] = None;
            }
        }
    }

    let part_ids: Vec<String> = {
        let vs = &world.governance.vanguard.polities[polity_id];
        next_slots
            .iter()
            .filter_map(|opt| {
                opt.as_ref()
                    .and_then(|iid| vs.armory.get(iid))
                    .map(|it| it.part_id.clone())
            })
            .collect()
    };
    let check = evaluate_loadout_via_lua(world, polity_id, route_kind, is_apex, posture, &part_ids, xp)?;
    if !check.valid {
        return Err(CoreError::InvalidAction(format!(
            "单兵战甲配装物理校验未通过：{}",
            check.errors.join("；")
        )));
    }

    // Distance-driven refit duration: base armory fitting days + real light-year courier/freighter delivery from Capital if deployed away!
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    let transit_days = if !cap_sys.is_empty() && !loc_sys.is_empty() && cap_sys != loc_sys {
        crate::v2::spacetime::ship_path_transit(
            world,
            polity_id,
            cap_sys,
            &loc_sys,
            0,
            crate::v2::spacetime::MassTransitClass::Courier,
            false,
        )
        .map(|p| p.total_days)
        .unwrap_or(10)
    } else {
        0
    };
    let total_days = cfg.wargear_refit_base_days.saturating_add(transit_days).max(1);
    let job_id = world.ids.alloc("wgrf");
    world
        .governance
        .vanguard
        .polities
        .get_mut(polity_id)
        .unwrap()
        .refit_queue
        .push(VanguardRefitJob {
            job_id: job_id.clone(),
            warrior_id: warrior_id.to_string(),
            target_slots: next_slots,
            started_day: world.clock.day,
            total_days,
            days_left: total_days,
        });
    Ok(format!(
        "已排入单兵战甲换装调试工单（{job_id} · 工期 {total_days} 日，含星际送件 {transit_days} 日）"
    ))
}

pub fn cancel_vanguard_refit(
    world: &mut WorldV2,
    polity_id: &str,
    job_id: &str,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .and_then(|v| v.refit_queue.iter().position(|j| j.job_id == job_id))
        .ok_or_else(|| CoreError::InvalidAction("未找到对应战甲换装工单".into()))?;
    world
        .governance
        .vanguard
        .polities
        .get_mut(polity_id)
        .unwrap()
        .refit_queue
        .remove(idx);
    Ok("已取消单兵战甲换装调试工单".into())
}

/// Fast embark/disembark of an individual Apex or Space Warrior onto a docked friendly ship (even a fast Corvette!).
/// Conserves `OriginCohort` headcount (`1` person) and fits effortlessly on fast boarding vessels!
pub fn embark_vanguard_warrior(
    world: &mut WorldV2,
    polity_id: &str,
    warrior_id: &str,
    target_ship_id: Option<&str>,
) -> Result<String, CoreError> {
    let (w_name, cur_loc, orig_pl) = {
        let Some(vs) = world.governance.vanguard.polities.get(polity_id) else {
            return Err(CoreError::InvalidAction("尚未拥有现役战神或星际战士".into()));
        };
        let w = if vs.apex.as_ref().is_some_and(|a| a.id == warrior_id) {
            vs.apex.as_ref().unwrap()
        } else if let Some(found) = vs.warriors.iter().find(|x| x.id == warrior_id) {
            found
        } else {
            return Err(CoreError::InvalidAction(format!("找不到战神/星际战士: {warrior_id}")));
        };
        if matches!(
            w.location,
            VanguardLocation::Recovering { .. }
                | VanguardLocation::Fallen { .. }
                | VanguardLocation::HallOfHeroes { .. }
        ) {
            return Err(CoreError::InvalidAction(
                "该战士当前重伤或陨落待复活，暂无法登舰出征".into(),
            ));
        }
        (w.name.clone(), w.location.clone(), w.origin_planet_id.clone())
    };

    if let Some(ship_id) = target_ship_id {
        let cur_sys = match &cur_loc {
            VanguardLocation::Planet { planet_id } => world
                .galaxy
                .planets
                .get(planet_id)
                .map(|p| p.system_id.clone())
                .unwrap_or_default(),
            VanguardLocation::Ship { ship_id: old_sid } => world
                .assets
                .ships
                .get(old_sid)
                .and_then(|s| match &s.location {
                    LocationId::System(sid) | LocationId::Depot(sid) => Some(sid.clone()),
                    _ => None,
                })
                .unwrap_or_default(),
            VanguardLocation::Recovering { .. }
            | VanguardLocation::Fallen { .. }
            | VanguardLocation::HallOfHeroes { .. } => String::new(),
        };
        let ship_ok = world.assets.ships.get(ship_id).is_some_and(|s| {
            s.hp_milli > 0
                && s.owner == OwnerId::Polity(polity_id.to_string())
                && matches!(&s.location, LocationId::System(sid) | LocationId::Depot(sid) if sid == &cur_sys)
        });
        if !ship_ok {
            return Err(CoreError::InvalidAction(
                "目标本国战舰必须停泊在该战士所在星系方可快速登舰".into(),
            ));
        }
        // Ensure a minimal 1-head marine cohort binding if moving from planet so ship knows it carries boarding forces
        if matches!(cur_loc, VanguardLocation::Planet { .. }) {
            if let Some(pool) = world
                .polities
                .get_mut(polity_id)
                .and_then(|p| p.pop_pools.get_mut(&orig_pl))
            {
                if pool.ground_garrison_persons >= 1 {
                    pool.ground_garrison_persons -= 1;
                    pool.naval_reserve_persons += 1;
                    let _ = embark_persons_to_ship(
                        world,
                        polity_id,
                        &orig_pl,
                        ship_id,
                        ShipCohortRole::Marine,
                        1,
                    );
                }
            }
        }
        let vs = world.governance.vanguard.polities.get_mut(polity_id).unwrap();
        if let Some(ref mut a) = vs.apex {
            if a.id == warrior_id {
                a.location = VanguardLocation::Ship {
                    ship_id: ship_id.to_string(),
                };
            }
        }
        if let Some(w) = vs.warriors.iter_mut().find(|x| x.id == warrior_id) {
            w.location = VanguardLocation::Ship {
                ship_id: ship_id.to_string(),
            };
        }
        Ok(format!(
            "「{w_name}」已登舰进驻 {ship_id}（轻装极速跳帮就绪，随舰跨星系折越奔袭）"
        ))
    } else {
        // Disembark to friendly operational planet in ship's current system (or origin planet fallback)
        let dest_pl = match &cur_loc {
            VanguardLocation::Ship { ship_id } => world
                .assets
                .ships
                .get(ship_id)
                .and_then(|s| match &s.location {
                    LocationId::System(sid) | LocationId::Depot(sid) => {
                        world.galaxy.systems.get(sid).and_then(|sn| {
                            sn.planet_ids
                                .iter()
                                .find(|pid| {
                                    world.galaxy.planets.get(*pid).is_some_and(|p| {
                                        p.owner_polity.as_deref() == Some(polity_id)
                                            && p.stage == ColonizationStage::Operational
                                    })
                                })
                                .cloned()
                        })
                    }
                    _ => None,
                })
                .unwrap_or_else(|| orig_pl.clone()),
            _ => orig_pl.clone(),
        };
        let vs = world.governance.vanguard.polities.get_mut(polity_id).unwrap();
        if let Some(ref mut a) = vs.apex {
            if a.id == warrior_id {
                a.location = VanguardLocation::Planet {
                    planet_id: dest_pl.clone(),
                };
            }
        }
        if let Some(w) = vs.warriors.iter_mut().find(|x| x.id == warrior_id) {
            w.location = VanguardLocation::Planet {
                planet_id: dest_pl.clone(),
            };
        }
        Ok(format!("「{w_name}」已下舰驻防星球 {dest_pl}"))
    }
}

/// Grant a custom name and/or personal honorific epithet/title to an individual Apex or Space Warrior!
pub fn customize_vanguard_warrior(
    world: &mut WorldV2,
    polity_id: &str,
    warrior_id: &str,
    custom_name: Option<&str>,
    honorific_title: Option<&str>,
) -> Result<String, CoreError> {
    let Some(vs) = world.governance.vanguard.polities.get_mut(polity_id) else {
        return Err(CoreError::InvalidAction("尚未拥有战神或星际战士".into()));
    };
    let target = if vs.apex.as_ref().is_some_and(|a| a.id == warrior_id) {
        vs.apex.as_mut()
    } else {
        vs.warriors.iter_mut().find(|x| x.id == warrior_id)
    };
    let Some(w) = target else {
        return Err(CoreError::InvalidAction(format!("找不到战神/星际战士: {warrior_id}")));
    };
    if let Some(n) = custom_name.map(str::trim).filter(|s| !s.is_empty()) {
        w.name = n.chars().take(24).collect();
    }
    if let Some(t) = honorific_title {
        w.honorific_title = t.trim().chars().take(24).collect();
    }
    let disp = if w.honorific_title.is_empty() {
        w.name.clone()
    } else {
        format!("「{}」{}", w.honorific_title, w.name)
    };
    Ok(format!("🏅 已授勋赐号：{disp}"))
}

/// Preview revival success chance (`bp`, `1500..=9400`) & credit cost for a Fallen Apex or Space Warrior!
pub fn compute_vanguard_revival_terms(
    world: &WorldV2,
    polity_id: &str,
    w: &VanguardWarrior,
    deluxe_protocol: bool,
) -> (u32, Milli, u32) {
    let cfg = VanguardDailyCfg::from_world(world);
    let gens = polity_frontier_gens(world, polity_id);
    let relevant_gen = match w.route_kind {
        VanguardRouteKind::GeneSplicing => gens.get("closed_loop_biosphere").copied().unwrap_or(1),
        VanguardRouteKind::SiliconSingularity => gens.get("fire_control_supercomputing").copied().unwrap_or(1),
        VanguardRouteKind::NoosphereResonance => gens.get("spacetime_fold_and_comms").copied().unwrap_or(1),
        VanguardRouteKind::MortalSovereign => gens
            .get("closed_loop_biosphere")
            .copied()
            .unwrap_or(1)
            .max(gens.get("fire_control_supercomputing").copied().unwrap_or(1)),
    } as i64;
    let (integrity_bp, attempts) = match &w.location {
        VanguardLocation::Fallen {
            core_integrity_bp,
            revivals_attempted,
            ..
        } => (*core_integrity_bp as i64, *revivals_attempted as i64),
        _ => (10_000, 0),
    };
    let mut chance_bp = cfg.revival_base_success_bp
        + (relevant_gen - 1).max(0) * cfg.revival_per_tech_gen_bonus_bp
        + if deluxe_protocol { cfg.revival_deluxe_bonus_bp } else { 0 }
        - (attempts + i64::from(w.revivals_succeeded)) * cfg.revival_prior_attempt_penalty_bp
        - ((10_000 - integrity_bp) / 4);
    chance_bp = chance_bp.clamp(1_500, 9_400);

    let base_cr = if w.is_apex {
        cfg.revival_apex_cost_cr
    } else {
        cfg.revival_warrior_cost_cr
    };
    let attempt_scale_bp = 10_000 + (attempts + i64::from(w.revivals_succeeded)) * 3_500;
    let deluxe_mult_bp = if deluxe_protocol {
        cfg.revival_deluxe_cost_mult_bp
    } else {
        10_000
    };
    let cost_cr = (((base_cr * attempt_scale_bp) / 10_000) * deluxe_mult_bp) / 10_000;
    let days = if deluxe_protocol {
        cfg.revival_deluxe_days
    } else {
        cfg.revival_standard_days
    };
    (chance_bp as u32, Milli::from_int(cost_cr.max(100)), days)
}

/// Launch a costly, timed Revival operation for a Fallen Apex Champion or Space Warrior (real failure odds!).
pub fn start_vanguard_revival(
    world: &mut WorldV2,
    polity_id: &str,
    warrior_id: &str,
    deluxe_protocol: bool,
) -> Result<String, CoreError> {
    let w_snap = {
        let Some(vs) = world.governance.vanguard.polities.get(polity_id) else {
            return Err(CoreError::InvalidAction("尚未拥有战神或星际战士".into()));
        };
        if vs.revival_queue.iter().any(|r| r.warrior_id == warrior_id) {
            return Err(CoreError::InvalidAction("该英雄正在复活抢救程序中".into()));
        }
        let w = if vs.apex.as_ref().is_some_and(|a| a.id == warrior_id) {
            vs.apex.as_ref().unwrap()
        } else if let Some(found) = vs.warriors.iter().find(|x| x.id == warrior_id) {
            found
        } else {
            return Err(CoreError::InvalidAction(format!("找不到战神/星际战士: {warrior_id}")));
        };
        if !matches!(w.location, VanguardLocation::Fallen { .. }) {
            return Err(CoreError::InvalidAction(
                "仅陨落待复活状态的战神或星际战士可启动复活仪式/重铸程序".into(),
            ));
        }
        w.clone()
    };

    let (chance_bp, cost, total_days) =
        compute_vanguard_revival_terms(world, polity_id, &w_snap, deluxe_protocol);
    let job_id = world.ids.alloc("vrev");
    super::work_orders::hold(
        world,
        &job_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        cost,
        u64::from(total_days),
        format!(
            "{}复活重铸：{}",
            if deluxe_protocol { "圣匣高配" } else { "标准" },
            w_snap.name
        ),
    )?;
    world
        .governance
        .vanguard
        .polities
        .get_mut(polity_id)
        .unwrap()
        .revival_queue
        .push(VanguardRevivalJob {
            job_id: job_id.clone(),
            warrior_id: warrior_id.to_string(),
            warrior_name: w_snap.name.clone(),
            deluxe_protocol,
            success_chance_bp: chance_bp,
            started_day: world.clock.day,
            total_days,
            days_left: total_days,
            cost_escrowed: cost,
        });
    Ok(format!(
        "🕊 已启动「{}」{}复活抢救（{job_id} · 工期 {total_days} 日 · 托管 {} Cr · 预计成功率 {}.{}%，完成前可取消退还剩余资金）",
        w_snap.name,
        if deluxe_protocol { "圣匣高配" } else { "标准" },
        cost.raw() / 1_000,
        chance_bp / 100,
        (chance_bp % 100) / 10
    ))
}

pub fn cancel_vanguard_revival(
    world: &mut WorldV2,
    polity_id: &str,
    job_id: &str,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .and_then(|v| v.revival_queue.iter().position(|j| j.job_id == job_id))
        .ok_or_else(|| CoreError::InvalidAction("未找到对应英雄复活工单".into()))?;
    let job = world
        .governance
        .vanguard
        .polities
        .get_mut(polity_id)
        .unwrap()
        .revival_queue
        .remove(idx);
    let refund = super::work_orders::settle(&mut world.ledger, &job.job_id, u64::from(job.days_left))?;
    Ok(format!(
        "已中止「{}」复活程序，退回剩余资金 {} Cr（遗骸仍保存在休眠棺中）",
        job.warrior_name,
        refund.raw() / 1_000
    ))
}

// ============================= 5. Daily Tick (Strict `DailyLuaCalls == 0`!) =============================

/// Advance all timed Vanguard recruiting/awakening, wargear R&D/forging, armory refits, and wound recovery.
/// Strictly ZERO daily Lua calls!
pub fn step_vanguard_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let cfg = VanguardDailyCfg::from_world(world);
    let data = world.data_arc();
    let pids: Vec<String> = world.governance.vanguard.polities.keys().cloned().collect();

    let mut completed_recruits: Vec<(String, VanguardRecruitJob)> = Vec::new();
    let mut completed_forges: Vec<(String, WargearForgeJob)> = Vec::new();
    let mut completed_refits: Vec<(String, VanguardRefitJob)> = Vec::new();
    let mut completed_revivals: Vec<(String, VanguardRevivalJob)> = Vec::new();

    for pid in &pids {
        let Some(vs) = world.governance.vanguard.polities.get_mut(pid) else {
            continue;
        };
        // 1. Wound recovery
        if let Some(ref mut a) = vs.apex {
            if let VanguardLocation::Recovering {
                planet_id,
                days_left,
            } = &mut a.location
            {
                if *days_left <= 1 {
                    let pl = planet_id.clone();
                    a.location = VanguardLocation::Planet { planet_id: pl };
                    a.hp_bp = 10_000;
                    notes.push(format!("👑 国家战神「{}」伤愈重返战阵！", a.name));
                } else {
                    *days_left -= 1;
                }
            }
        }
        for w in &mut vs.warriors {
            if let VanguardLocation::Recovering {
                planet_id,
                days_left,
            } = &mut w.location
            {
                if *days_left <= 1 {
                    let pl = planet_id.clone();
                    w.location = VanguardLocation::Planet { planet_id: pl };
                    w.hp_bp = 10_000;
                } else {
                    *days_left -= 1;
                }
            }
        }

        // 2. Recruit / Awakening queue
        let mut i = 0;
        while i < vs.recruit_queue.len() {
            if vs.recruit_queue[i].days_left <= 1 {
                completed_recruits.push((pid.clone(), vs.recruit_queue.remove(i)));
            } else {
                vs.recruit_queue[i].days_left -= 1;
                i += 1;
            }
        }

        // 3. Wargear R&D / Forge queue
        let mut j = 0;
        while j < vs.forge_queue.len() {
            if vs.forge_queue[j].days_left <= 1 {
                completed_forges.push((pid.clone(), vs.forge_queue.remove(j)));
            } else {
                vs.forge_queue[j].days_left -= 1;
                j += 1;
            }
        }

        // 4. Armory Refit queue
        let mut k = 0;
        while k < vs.refit_queue.len() {
            if vs.refit_queue[k].days_left <= 1 {
                completed_refits.push((pid.clone(), vs.refit_queue.remove(k)));
            } else {
                vs.refit_queue[k].days_left -= 1;
                k += 1;
            }
        }

        // 5. Fallen Hero Revival queue
        let mut r = 0;
        while r < vs.revival_queue.len() {
            if vs.revival_queue[r].days_left <= 1 {
                completed_revivals.push((pid.clone(), vs.revival_queue.remove(r)));
            } else {
                vs.revival_queue[r].days_left -= 1;
                r += 1;
            }
        }
    }

    // Commit completed recruits/awakenings with exact manpower & escrow conservation
    for (pid, job) in completed_recruits {
        let _ = super::work_orders::settle(&mut world.ledger, &job.job_id, 0);
        // 1 subject champion emerges; remaining candidates return to `naval_reserve_persons` (0 person drift!)
        if job.drafted_persons > 0 {
            if let Some(pool) = world
                .polities
                .get_mut(&pid)
                .and_then(|p| p.pop_pools.get_mut(&job.planet_id))
            {
                pool.ground_training_persons -= job.drafted_persons;
                pool.ground_garrison_persons += 1;
                pool.naval_reserve_persons += job.drafted_persons - 1;
            }
        }
        let wid = world.ids.alloc(if job.is_apex { "apex" } else { "swar" });
        let base_stats = compute_baked_loadout_stats(
            world,
            &pid,
            job.route_kind,
            job.is_apex,
            &[],
            0,
        );
        let warrior = VanguardWarrior {
            id: wid,
            name: job.custom_name.clone(),
            title_zh: if job.is_apex {
                job.route_kind.apex_title_zh().to_string()
            } else {
                job.route_kind.warrior_title_zh().to_string()
            },
            honorific_title: if job.is_monarch_self {
                "御驾亲征".to_string()
            } else {
                String::new()
            },
            is_apex: job.is_apex,
            is_monarch_self: job.is_monarch_self,
            route_kind: job.route_kind,
            origin_planet_id: job.planet_id.clone(),
            location: VanguardLocation::Planet {
                planet_id: job.planet_id.clone(),
            },
            hp_bp: 10_000,
            readiness_bp: 10_000,
            xp_battles: 0,
            kills_total: 0,
            revivals_succeeded: 0,
            slots: [None, None, None, None, None, None],
            stats: base_stats,
        };
        let vs = world.governance.vanguard.polities.entry(pid.clone()).or_default();
        if job.is_apex {
            vs.apex = Some(warrior);
            if job.is_monarch_self {
                notes.push(format!(
                    "👑 【皇帝亲身改造完成】「{}」已入驻圣殿与桂冠殿堂唯一冠军席位！登舰出征离京期间，帝国所有直辖领将暂锁定无法操控。",
                    job.custom_name
                ));
            } else {
                notes.push(format!(
                    "👑 【帝国冠军降临】「{}」觉醒铸成并入驻圣殿与桂冠殿堂唯一冠军席位，可在军械库装配六槽神装出征！",
                    job.custom_name
                ));
            }
        } else if cfg.warriors_max_per_polity == 0 || vs.warriors.len() < cfg.warriors_max_per_polity {
            vs.warriors.push(warrior);
            notes.push(format!(
                "⚔ 【星际战士入列】「{}」完成淬炼，现可单独配置六槽位战斗部件！",
                job.custom_name
            ));
        }
    }

    // Commit completed wargear R&D prototypes & forged armory items
    for (pid, job) in completed_forges {
        let _ = super::work_orders::settle(&mut world.ledger, &job.job_id, 0);
        if job.is_rd_prototype {
            let vs = world.governance.vanguard.polities.entry(pid.clone()).or_default();
            vs.researched_part_quality_bp
                .insert(job.part_id.clone(), job.quality_target_bp);
            notes.push(format!(
                "🔬 【单兵战甲研发完成】「{}」试制性能提升至 {}%！",
                job.label_zh,
                job.quality_target_bp / 100
            ));
        } else if let Some(part) = find_catalog_part(&data, &job.part_id) {
            let slot = part
                .get("slot")
                .and_then(Value::as_str)
                .and_then(WargearSlot::parse_str)
                .unwrap_or(WargearSlot::ArmorShell);
            let frontier = part.get("frontier").and_then(Value::as_str).unwrap_or("");
            let gens = polity_frontier_gens(world, &pid);
            let fgen = gens.get(frontier).copied().unwrap_or(1);
            let iid = world.ids.alloc("wgit");
            let vs = world.governance.vanguard.polities.entry(pid.clone()).or_default();
            vs.armory.insert(
                iid.clone(),
                WargearItem {
                    item_id: iid,
                    part_id: job.part_id.clone(),
                    slot,
                    label_zh: job.label_zh.clone(),
                    quality_bp: job.quality_target_bp,
                    forged_gen: fgen,
                    equipped_by: None,
                    crafted_by_corp_id: job.corp_id.clone(),
                },
            );
            notes.push(format!(
                "🛠 【单兵战甲入库】「{}」(G{} · 品质 {}%) 已入库，可立即为战神或星际战士换装！",
                job.label_zh,
                fgen,
                job.quality_target_bp / 100
            ));
        }
    }

    // Commit completed armory refits (zero daily Lua calls: uses baked pure-Rust mirror of Lua formula!)
    for (pid, job) in completed_refits {
        let mut recompute_info = None;
        if let Some(vs) = world.governance.vanguard.polities.get_mut(&pid) {
            // Release previously held items by this warrior
            for it in vs.armory.values_mut() {
                if it.equipped_by.as_deref() == Some(job.warrior_id.as_str()) {
                    it.equipped_by = None;
                }
            }
            for iid in job.target_slots.iter().flatten() {
                if let Some(it) = vs.armory.get_mut(iid) {
                    it.equipped_by = Some(job.warrior_id.clone());
                }
            }
            let part_ids: Vec<String> = job
                .target_slots
                .iter()
                .filter_map(|opt| {
                    opt.as_ref()
                        .and_then(|iid| vs.armory.get(iid))
                        .map(|it| it.part_id.clone())
                })
                .collect();
            if let Some(ref mut a) = vs.apex {
                if a.id == job.warrior_id {
                    a.slots = job.target_slots.clone();
                    recompute_info = Some((a.route_kind, true, part_ids.clone(), a.xp_battles, a.name.clone()));
                }
            }
            if recompute_info.is_none() {
                if let Some(w) = vs.warriors.iter_mut().find(|x| x.id == job.warrior_id) {
                    w.slots = job.target_slots.clone();
                    recompute_info = Some((w.route_kind, false, part_ids, w.xp_battles, w.name.clone()));
                }
            }
        }
        if let Some((rk, is_apex, part_ids, xp, wname)) = recompute_info {
            let stats = compute_baked_loadout_stats(world, &pid, rk, is_apex, &part_ids, xp);
            if let Some(vs) = world.governance.vanguard.polities.get_mut(&pid) {
                if let Some(ref mut a) = vs.apex {
                    if a.id == job.warrior_id {
                        a.stats = stats.clone();
                    }
                }
                if let Some(w) = vs.warriors.iter_mut().find(|x| x.id == job.warrior_id) {
                    w.stats = stats;
                }
            }
            notes.push(format!("⚙ 「{wname}」六槽位战甲换装调试完成！"));
        }
    }

    // Commit completed Fallen Hero Revivals using deterministic FNV-1a roll (`1T == 5T` bit-exact!)
    let now_day = world.clock.day;
    let seed_tag = world.room_id.clone();
    for (pid, job) in completed_revivals {
        let _ = super::work_orders::settle(&mut world.ledger, &job.job_id, 0);
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in seed_tag
            .as_bytes()
            .iter()
            .chain(job.job_id.as_bytes())
            .chain(job.warrior_id.as_bytes())
            .chain(&now_day.to_le_bytes())
        {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        let roll_bp = (h % 10_000) as u32;
        let succeeded = roll_bp < job.success_chance_bp;

        if let Some(vs) = world.governance.vanguard.polities.get_mut(&pid) {
            let target = if vs.apex.as_ref().is_some_and(|a| a.id == job.warrior_id) {
                vs.apex.as_mut()
            } else {
                vs.warriors.iter_mut().find(|x| x.id == job.warrior_id)
            };
            if let Some(w) = target {
                if let VanguardLocation::Fallen {
                    recovery_planet_id,
                    fallen_day,
                    core_integrity_bp,
                    revivals_attempted,
                } = w.location.clone()
                {
                    if succeeded {
                        w.location = VanguardLocation::Planet {
                            planet_id: recovery_planet_id,
                        };
                        w.hp_bp = 8_500;
                        w.revivals_succeeded = w.revivals_succeeded.saturating_add(1);
                        if w.honorific_title.is_empty() {
                            w.honorific_title = "浴火复生".into();
                        }
                        notes.push(format!(
                            "🌟 【复生归来】「{}」成功复活重返战阵（保留全部封号、战绩与六槽神装）！",
                            w.name
                        ));
                    } else {
                        let next_integrity =
                            core_integrity_bp.saturating_sub(cfg.revival_fail_integrity_loss_bp);
                        let next_attempts = revivals_attempted.saturating_add(1);
                        if next_integrity == 0 {
                            // Release equipped gear safely back to Armory so player never loses forged relics!
                            for slot in &mut w.slots {
                                if let Some(iid) = slot.take() {
                                    if let Some(it) = vs.armory.get_mut(&iid) {
                                        it.equipped_by = None;
                                    }
                                }
                            }
                            w.location = VanguardLocation::HallOfHeroes {
                                fallen_day,
                                epitaph_zh: format!(
                                    "历经 {} 战、斩敌 {}，遗骸耗竭永铭英灵殿",
                                    w.xp_battles, w.kills_total
                                ),
                            };
                            notes.push(format!(
                                "🕯 【英灵永垂】「{}」复活失败且核心彻底耗竭，已铭刻入帝国英灵殿（六槽圣物已全数归库）",
                                w.name
                            ));
                        } else {
                            w.location = VanguardLocation::Fallen {
                                recovery_planet_id,
                                fallen_day,
                                core_integrity_bp: next_integrity,
                                revivals_attempted: next_attempts,
                            };
                            notes.push(format!(
                                "⚠ 【复活失败】「{}」本次抢救失败（核心完好度降至 {}%），可加大投入再次尝试复活！",
                                w.name,
                                next_integrity / 100
                            ));
                        }
                    }
                }
            }
        }
    }

    Ok(notes)
}

/// Zero-Lua baked pure-integer mirror of `vanguard_wargear.lua::evaluate_wargear_loadout`
/// used strictly inside daily tick completions (`DailyLuaCalls == 0`).
pub fn compute_baked_loadout_stats(
    world: &WorldV2,
    polity_id: &str,
    route_kind: VanguardRouteKind,
    is_apex: bool,
    equipped_part_ids: &[String],
    xp_battles: u32,
) -> VanguardCombatStats {
    let data = world.data();
    let root = data.section("/combat/vanguard_wargear");
    let rdef = root
        .and_then(|r| r.pointer(&format!("/ascension_routes/{}", route_kind.as_str())));
    let posture = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .map(|v| v.doctrine_posture)
        .unwrap_or_default();
    let ddef = root
        .and_then(|r| r.pointer(&format!("/force_doctrines/{}", posture.as_str())));
    let gens = polity_frontier_gens(world, polity_id);

    let rg = |k: &str, fb: i64| rdef.and_then(|m| m.get(k)).and_then(Value::as_i64).unwrap_or(fb);
    let dg = |k: &str, fb: i64| ddef.and_then(|m| m.get(k)).and_then(Value::as_i64).unwrap_or(fb);

    let mut armor = if is_apex { rg("base_armor_tier", 700) } else { rg("warrior_base_armor", 440) };
    let mut pen = if is_apex { rg("base_penetration", 720) } else { rg("warrior_base_pen", 440) };
    let mut fp = if is_apex { rg("base_firepower", 3900) } else { rg("warrior_base_fp", 560) };
    let mut def = if is_apex { rg("base_defense", 4200) } else { rg("warrior_base_def", 620) };
    let mut breach = if is_apex { rg("base_fort_breach_bp", 5000) } else { 1400 };
    let mut shock = if is_apex { rg("base_shock_pressure", 640) } else { rg("warrior_base_shock", 320) };
    let mut cohesion = if is_apex { rg("base_cohesion", 920) } else { 820 };
    let mut regen = if is_apex { rg("base_regen_bp", 500) } else { 150 };
    let mut pd_ev = if is_apex { 2200i64 } else { 1200i64 };
    let mut mob = 10_000i64;
    let mut power_out = if is_apex { 120i64 } else { 50i64 };
    let mut power_draw = 0i64;
    let mut heat_cap = if is_apex { 120i64 } else { 55i64 };
    let mut heat_gen = 0i64;
    let mut mass = if is_apex { 90i64 } else { 55i64 };
    let mut aura_bp = if is_apex {
        1_200i64 + rg("base_cohesion_aura_bp", 0)
    } else {
        250i64 + rg("warrior_cohesion_aura_bp", 0)
    };

    for pid in equipped_part_ids {
        let Some(part) = find_catalog_part(data, pid) else {
            continue;
        };
        let pg = |k: &str| part.get(k).and_then(Value::as_i64).unwrap_or(0);
        let fgen = gens
            .get(part.get("frontier").and_then(Value::as_str).unwrap_or(""))
            .copied()
            .unwrap_or(1) as i64;
        let min_gen = pg("min_gen").max(1);
        let tech_mult_bp = 10_000 + (fgen - min_gen).max(0) * 1_200;
        let qual_bp = world
            .governance
            .vanguard
            .polities
            .get(polity_id)
            .and_then(|v| v.researched_part_quality_bp.get(pid).copied())
            .unwrap_or(10_000);
        let syn_bp = if part.get("route_synergy").and_then(Value::as_str) == Some(route_kind.as_str()) {
            11_800
        } else {
            10_000
        };
        let scale_bp = (((tech_mult_bp * qual_bp) / 10_000) * syn_bp / 10_000).clamp(8_000, 22_000);

        armor += (pg("armor_tier") * scale_bp) / 10_000;
        pen += (pg("penetration") * scale_bp) / 10_000;
        fp += (pg("firepower") * scale_bp) / 10_000;
        def += (pg("defense") * scale_bp) / 10_000;
        breach += (pg("fort_breach_bp") * scale_bp) / 10_000;
        shock += (pg("shock_pressure") * scale_bp) / 10_000;
        aura_bp += (pg("cohesion_aura_bp") * scale_bp) / 10_000;
        regen += (pg("regen_bp") * scale_bp) / 10_000;
        pd_ev += pg("pd_evasion_bp");
        mob += pg("mobility_bp");
        power_out += (pg("power_output") * tech_mult_bp) / 10_000;
        power_draw += pg("power_draw");
        heat_cap += (pg("heat_capacity") * tech_mult_bp) / 10_000;
        heat_gen += pg("heat_gen");
        mass += pg("mass");
    }

    armor = (armor + dg("armor_bonus", 0)).max(50);
    pen = (pen + dg("penetration_bonus", 0)).max(50);
    cohesion = (cohesion + dg("cohesion_bonus", 0)).clamp(300, 1_200);
    let v_bonus_bp = 10_000 + dg("vanguard_power_bonus_bp", 0);
    fp = (fp * v_bonus_bp) / 10_000;
    def = (def * v_bonus_bp) / 10_000;
    let xp_mult_bp = 10_000 + i64::from((xp_battles * 200).min(3_000));
    fp = (fp * xp_mult_bp) / 10_000;
    def = (def * xp_mult_bp) / 10_000;

    let mass_pen_bp = (mass - if is_apex { 240 } else { 160 }).max(0) * 15;
    VanguardCombatStats {
        valid: power_draw <= power_out && heat_gen <= heat_cap,
        errors: Vec::new(),
        armor_tier: armor.clamp(50, 1_400),
        penetration: pen.clamp(50, 1_400),
        firepower: fp.max(50),
        defense: def.max(50),
        fort_breach_bp: breach.clamp(0, 9_500),
        shock_pressure: shock.clamp(0, 1_500),
        cohesion,
        cohesion_aura_bp: aura_bp.clamp(0, 3_500),
        regen_bp: regen.clamp(0, 3_500),
        pd_evasion_bp: pd_ev.clamp(500, 7_500),
        mobility_bp: (mob - mass_pen_bp).clamp(5_500, 16_500),
        power_output: power_out,
        power_draw,
        heat_capacity: heat_cap,
        heat_gen,
        total_mass: mass,
    }
}

/// Aggregate active deployed Vanguard Champion + Space Warriors participating in a battle on `planet_id`
/// or embarked on any ship in `fleet_ship_ids`!
#[derive(Debug, Clone, Default)]
pub struct DeployedVanguardForce {
    pub count: u32,
    pub has_apex: bool,
    pub total_firepower: i128,
    pub total_defense: i128,
    pub peak_armor_tier: i64,
    pub peak_penetration: i64,
    pub peak_shock: i64,
    pub peak_fort_breach_bp: i64,
    pub aura_bp: i64,
    pub pd_evasion_bp: i64,
}

pub fn collect_deployed_vanguard_for_fleet(
    world: &WorldV2,
    polity_id: &str,
    ship_ids: &[String],
) -> DeployedVanguardForce {
    let mut out = DeployedVanguardForce::default();
    let Some(vs) = world.governance.vanguard.polities.get(polity_id) else {
        return out;
    };
    let mut add = |w: &VanguardWarrior| {
        if w.hp_bp == 0 {
            return;
        }
        let on_fleet = matches!(&w.location, VanguardLocation::Ship { ship_id } if ship_ids.contains(ship_id));
        if !on_fleet {
            return;
        }
        let hp_scale = i128::from(w.hp_bp.clamp(2_000, 10_000));
        let ready_scale = i128::from(w.readiness_bp.clamp(3_500, 10_000));
        let eff_scale = (hp_scale * ready_scale) / 10_000;
        out.count += 1;
        out.has_apex |= w.is_apex;
        out.total_firepower += (i128::from(w.stats.firepower) * eff_scale) / 10_000;
        out.total_defense += (i128::from(w.stats.defense) * eff_scale) / 10_000;
        out.peak_armor_tier = out.peak_armor_tier.max(w.stats.armor_tier);
        out.peak_penetration = out.peak_penetration.max(w.stats.penetration);
        out.peak_shock = out.peak_shock.max(w.stats.shock_pressure);
        out.peak_fort_breach_bp = out.peak_fort_breach_bp.max(w.stats.fort_breach_bp);
        out.aura_bp = (out.aura_bp + w.stats.cohesion_aura_bp).min(3_500);
        out.pd_evasion_bp = out.pd_evasion_bp.max(w.stats.pd_evasion_bp);
    };
    if let Some(ref a) = vs.apex {
        add(a);
    }
    for w in &vs.warriors {
        add(w);
    }
    out
}

pub fn collect_deployed_vanguard_for_planet(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> DeployedVanguardForce {
    let mut out = DeployedVanguardForce::default();
    let Some(vs) = world.governance.vanguard.polities.get(polity_id) else {
        return out;
    };
    let mut add = |w: &VanguardWarrior| {
        if w.hp_bp == 0 {
            return;
        }
        let on_pl = matches!(&w.location, VanguardLocation::Planet { planet_id: pid } if pid == planet_id);
        if !on_pl {
            return;
        }
        let hp_scale = i128::from(w.hp_bp.clamp(2_000, 10_000));
        let ready_scale = i128::from(w.readiness_bp.clamp(3_500, 10_000));
        let eff_scale = (hp_scale * ready_scale) / 10_000;
        out.count += 1;
        out.has_apex |= w.is_apex;
        out.total_firepower += (i128::from(w.stats.firepower) * eff_scale) / 10_000;
        out.total_defense += (i128::from(w.stats.defense) * eff_scale) / 10_000;
        out.peak_armor_tier = out.peak_armor_tier.max(w.stats.armor_tier);
        out.peak_penetration = out.peak_penetration.max(w.stats.penetration);
        out.peak_shock = out.peak_shock.max(w.stats.shock_pressure);
        out.peak_fort_breach_bp = out.peak_fort_breach_bp.max(w.stats.fort_breach_bp);
        out.aura_bp = (out.aura_bp + w.stats.cohesion_aura_bp).min(3_500);
        out.pd_evasion_bp = out.pd_evasion_bp.max(w.stats.pd_evasion_bp);
    };
    if let Some(ref a) = vs.apex {
        add(a);
    }
    for w in &vs.warriors {
        add(w);
    }
    out
}

/// Monthly conserved battleship-grade upkeep settlement for all active Space Warriors and Apex Champions.
/// Naturally bounds elite roster size by fiscal solvency without hardcoded count caps!
pub fn settle_vanguard_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let cfg = VanguardDailyCfg::from_world(world);
    let pids: Vec<String> = world.governance.vanguard.polities.keys().cloned().collect();

    for pid in pids {
        let (apex_alive, alive_warriors) = {
            let Some(vs) = world.governance.vanguard.polities.get(&pid) else {
                continue;
            };
            let is_live = |loc: &VanguardLocation| {
                !matches!(
                    loc,
                    VanguardLocation::Fallen { .. } | VanguardLocation::HallOfHeroes { .. }
                )
            };
            let a = vs.apex.as_ref().is_some_and(|w| is_live(&w.location));
            let wc = vs.warriors.iter().filter(|w| is_live(&w.location)).count() as i64;
            (a, wc)
        };
        let due_cr = (if apex_alive { cfg.apex_monthly_upkeep_cr } else { 0 })
            + alive_warriors * cfg.warrior_monthly_upkeep_cr;
        if due_cr <= 0 {
            continue;
        }
        let due_m = Milli::from_int(due_cr);
        let bal = world.ledger.balance(&AccountId::Polity(pid.clone()));
        let pay_m = bal.min(due_m).max(Milli::ZERO);
        if pay_m > Milli::ZERO {
            world.ledger.transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Households(pid.clone()),
                pay_m,
                format!("精锐战神与星际战士月度战舰级维保（{due_cr} Cr/月）"),
                None,
            )?;
        }
        let funded = pay_m >= due_m;
        if let Some(vs) = world.governance.vanguard.polities.get_mut(&pid) {
            let adjust = |w: &mut VanguardWarrior| {
                if matches!(
                    w.location,
                    VanguardLocation::Fallen { .. } | VanguardLocation::HallOfHeroes { .. }
                ) {
                    return;
                }
                if funded {
                    w.readiness_bp = w
                        .readiness_bp
                        .saturating_add(cfg.funded_upkeep_readiness_recover_bp)
                        .min(10_000);
                } else {
                    w.readiness_bp = w
                        .readiness_bp
                        .saturating_sub(cfg.unfunded_upkeep_readiness_decay_bp)
                        .max(cfg.min_unfunded_readiness_bp);
                }
            };
            if let Some(ref mut a) = vs.apex {
                adjust(a);
            }
            for w in &mut vs.warriors {
                adjust(w);
            }
        }
        if !funded {
            notes.push(format!(
                "⚠ 【精锐维保欠费】国库无法全额支付战神与星际战士月度维保（实付 {}/{} Cr），全员战备度下滑！",
                pay_m.raw() / 1_000,
                due_cr
            ));
        }
    }

    Ok(notes)
}

/// Record battle XP for any Wild / Crisis faction so factions (especially Ironfang!) organically
/// level up `Lv.1 -> Lv.5` through actual galactic combat.
pub fn record_crisis_battle_xp(world: &mut WorldV2, polity_id: &str, xp_add: u32) {
    let tag = if polity_id == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
        Some("void_swarm")
    } else if polity_id.contains("ironfang") {
        Some("ironfang_holds")
    } else if polity_id.contains("silicant") {
        Some("silicant_concord")
    } else if polity_id.contains("starweave") {
        Some("starweave_court")
    } else if polity_id.contains("inversewake") {
        Some("inversewake_covenant")
    } else {
        None
    };
    if let Some(t) = tag {
        let entry = world
            .governance
            .vanguard
            .crisis_battle_xp
            .entry(t.to_string())
            .or_insert(0);
        *entry = entry.saturating_add(xp_add);
    }
}

/// Apply realistic armor-mitigated HP wear, regen recovery, and battle XP to deployed Apex & Space Warriors
/// after a ground or boarding combat round (`DailyLuaCalls == 0`).
pub fn apply_vanguard_battle_round_outcome(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: Option<&str>,
    ship_ids: &[String],
    enemy_peak_pen: i64,
    enemy_armor_bypass_bp: i64,
    enemy_engaged_power: i128,
    enemy_losses_heads: i64,
    battle_won: bool,
) -> Vec<String> {
    let mut notes = Vec::new();
    let cfg = VanguardDailyCfg::from_world(world);
    let now_day = world.clock.day;
    let Some(vs) = world.governance.vanguard.polities.get_mut(polity_id) else {
        return notes;
    };
    let mut apply_to = |w: &mut VanguardWarrior| {
        if w.hp_bp == 0 {
            return;
        }
        let in_fight = match &w.location {
            VanguardLocation::Planet { planet_id: pl } => planet_id == Some(pl.as_str()),
            VanguardLocation::Ship { ship_id } => ship_ids.contains(ship_id),
            VanguardLocation::Recovering { .. }
            | VanguardLocation::Fallen { .. }
            | VanguardLocation::HallOfHeroes { .. } => false,
        };
        if !in_fight {
            return;
        }
        // Cubic armor-vs-penetration glancing: T1 militia rifles (pen=120) barely scratch T5 Apex (armor=960)!
        let mult_bp = compute_armor_pen_mult_bp(
            enemy_peak_pen,
            w.stats.armor_tier,
            enemy_armor_bypass_bp,
            &cfg,
        );
        let raw_pressure = (enemy_engaged_power / 35).clamp(0, 6_000);
        let def_scale = i128::from(w.stats.defense.max(200));
        let wear = ((raw_pressure * mult_bp) / (def_scale * 22)).clamp(0, 2_400) as u32;
        let heal = (w.stats.regen_bp / 3).clamp(0, 600) as u32;
        let next_hp = w.hp_bp.saturating_sub(wear).saturating_add(heal).min(10_000);
        w.hp_bp = next_hp;
        w.kills_total = w.kills_total.saturating_add(enemy_losses_heads.max(0));
        if battle_won {
            w.xp_battles = w.xp_battles.saturating_add(1);
        }
        if w.hp_bp == 0 {
            w.location = VanguardLocation::Fallen {
                recovery_planet_id: w.origin_planet_id.clone(),
                fallen_day: now_day,
                core_integrity_bp: 10_000,
                revivals_attempted: 0,
            };
            notes.push(format!(
                "🕯 {}「{}」力战陨落！遗骸/核心已回收至休眠棺，可投入重金启动复活仪式抢救！",
                if w.is_apex { "国家战神" } else { "星际战士" },
                w.name
            ));
        }
    };
    if let Some(ref mut a) = vs.apex {
        apply_to(a);
    }
    for w in &mut vs.warriors {
        apply_to(w);
    }
    notes
}

/// Consolidate stationary sovereign combat fleets into 1..=3 sleek Expeditionary Strike Armadas
/// (merging same-system sovereign splinters immediately, and routing excess distant splinters to rally!).
pub fn consolidate_strike_fleets(
    world: &mut WorldV2,
    polity_id: &str,
    rally_distant_splinters: bool,
) -> Result<String, CoreError> {
    // Zero-allocation fast path for daily maintenance when no two stationary royal fleets share a system.
    if !rally_distant_splinters {
        let Some(pol) = world.polities.get(polity_id) else {
            return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
        };
        if pol.fleets.len() <= 1 {
            return Ok(String::new());
        }
        let mut has_same_sys_pair = false;
        let mut seen: [&str; 16] = [""; 16];
        let mut seen_len = 0usize;
        for f in pol.fleets.values() {
            if f.owner_house.is_some()
                || !f.route.is_empty()
                || f.travel_days_left > 0
                || f.ship_ids.is_empty()
            {
                continue;
            }
            let sid = f.system_id.as_str();
            if seen[..seen_len].contains(&sid) {
                has_same_sys_pair = true;
                break;
            }
            if seen_len < seen.len() {
                seen[seen_len] = sid;
                seen_len += 1;
            } else {
                has_same_sys_pair = true;
                break;
            }
        }
        if !has_same_sys_pair {
            return Ok(String::new());
        }
    }

    let battle_sys: std::collections::BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();
    let prov_fleets: std::collections::BTreeSet<String> = world
        .contracts
        .regional_shipyards
        .provincial_fleets_by_planet
        .values()
        .cloned()
        .collect();
    let max_strike = world
        .data()
        .i64_at("/combat/vanguard_wargear/tier_physics/max_expeditionary_fleets", 3)
        .clamp(1, 5) as usize;

    let mut merged_ships = 0usize;
    let mut merged_fleets = 0usize;

    // Pass 1: Merge stationary non-battle sovereign warship fleets sitting in the SAME system
    let same_sys_merges: Vec<(String, String, Vec<String>)> = {
        let Some(pol) = world.polities.get(polity_id) else {
            return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
        };
        let mut by_sys: BTreeMap<String, Vec<(i128, String)>> = BTreeMap::new();
        for f in pol.fleets.values() {
            if f.owner_house.is_some()
                || prov_fleets.contains(&f.id)
                || !f.route.is_empty()
                || f.travel_days_left > 0
                || battle_sys.contains(&f.system_id)
                || f.ship_ids.is_empty()
            {
                continue;
            }
            let has_warship = f.ship_ids.iter().any(|sid| {
                world
                    .assets
                    .ships
                    .get(sid)
                    .is_some_and(|s| crate::v2::military::is_warship(s.specs.hull_class))
            });
            if !has_warship {
                continue;
            }
            let pwr: i128 = f
                .ship_ids
                .iter()
                .filter_map(|sid| world.assets.ships.get(sid))
                .map(|s| i128::from(s.specs.firepower_milli.max(1)))
                .sum();
            by_sys
                .entry(f.system_id.clone())
                .or_default()
                .push((pwr, f.id.clone()));
        }
        let mut out = Vec::new();
        for (_, mut list) in by_sys {
            if list.len() <= 1 {
                continue;
            }
            list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let anchor_id = list[0].1.clone();
            for (_, src_id) in list.into_iter().skip(1) {
                if let Some(src) = pol.fleets.get(&src_id) {
                    out.push((src_id, anchor_id.clone(), src.ship_ids.clone()));
                }
            }
        }
        out
    };

    let mut ship_fleet_updates: Vec<(String, String)> = Vec::new();
    if let Some(pol) = world.polities.get_mut(polity_id) {
        for (src_id, dst_id, sids) in same_sys_merges {
            if pol.fleets.contains_key(&dst_id) {
                pol.fleets.remove(&src_id);
                if let Some(dst) = pol.fleets.get_mut(&dst_id) {
                    for sid in sids {
                        ship_fleet_updates.push((sid.clone(), dst_id.clone()));
                        if !dst.ship_ids.contains(&sid) {
                            dst.ship_ids.push(sid);
                            merged_ships += 1;
                        }
                    }
                }
                merged_fleets += 1;
            }
        }
    }
    for (sid, dst_id) in ship_fleet_updates {
        if let Some(sh) = world.assets.ships.get_mut(&sid) {
            sh.fleet_id = Some(dst_id);
        }
    }

    // Pass 2 (optional player one-click): rally excess 4th+ smaller idle fleets to the #1 Armada's port!
    let mut rallied = 0usize;
    if rally_distant_splinters {
        let rally_orders: Vec<(String, String)> = {
            let Some(pol) = world.polities.get(polity_id) else {
                return Ok("无可用主力舰队".into());
            };
            let mut active: Vec<(i128, String, String)> = Vec::new();
            for f in pol.fleets.values() {
                if f.owner_house.is_some()
                    || prov_fleets.contains(&f.id)
                    || f.ship_ids.is_empty()
                {
                    continue;
                }
                let has_warship = f.ship_ids.iter().any(|sid| {
                    world
                        .assets
                        .ships
                        .get(sid)
                        .is_some_and(|s| crate::v2::military::is_warship(s.specs.hull_class))
                });
                if !has_warship {
                    continue;
                }
                let pwr: i128 = f
                    .ship_ids
                    .iter()
                    .filter_map(|sid| world.assets.ships.get(sid))
                    .map(|s| i128::from(s.specs.firepower_milli.max(1)))
                    .sum();
                active.push((pwr, f.id.clone(), f.system_id.clone()));
            }
            active.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            if active.len() <= max_strike {
                Vec::new()
            } else {
                let primary_sys = active[0].2.clone();
                active
                    .into_iter()
                    .skip(max_strike)
                    .filter(|(_, fid, sys)| {
                        sys != &primary_sys
                            && !battle_sys.contains(sys)
                            && pol
                                .fleets
                                .get(fid)
                                .is_some_and(|f| f.route.is_empty() && f.travel_days_left == 0)
                    })
                    .map(|(_, fid, _)| (fid, primary_sys.clone()))
                    .collect()
            }
        };
        for (fid, dst_sys) in rally_orders {
            if crate::v2::military::move_fleet(world, polity_id, &fid, &dst_sys).is_ok() {
                rallied += 1;
            }
        }
    }

    if merged_fleets == 0 && rallied == 0 {
        Ok(format!(
            "当前主力远征编队已足够精简（严格控制在 1~{max_strike} 支核心编队内）"
        ))
    } else {
        Ok(format!(
            "⚜ 已合流 {merged_fleets} 支同星系零散分舰队（并入 {merged_ships} 艘战舰），并召回 {rallied} 支远方小分队向第1主力远征舰队集结"
        ))
    }
}

// ============================= 6. Authoritative SeatView Projection & Live Preview =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardSlot {
    pub slot: String,
    pub item_id: Option<String>,
    pub part_id: Option<String>,
    pub label_zh: String,
    pub quality_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardWarrior {
    pub id: String,
    pub name: String,
    pub title_zh: String,
    pub honorific_title: String,
    pub is_apex: bool,
    pub is_monarch_self: bool,
    pub route_kind: String,
    pub origin_planet_id: String,
    pub status_kind: String,
    pub location_id: String,
    pub location_label_zh: String,
    pub hp_bp: u32,
    pub readiness_bp: u32,
    pub xp_battles: u32,
    pub kills_total: i64,
    pub revivals_succeeded: u32,
    pub core_integrity_bp: u32,
    pub revivals_attempted: u32,
    pub revival_std_chance_bp: u32,
    pub revival_std_cost_cr: i64,
    pub revival_deluxe_chance_bp: u32,
    pub revival_deluxe_cost_cr: i64,
    pub epitaph_zh: String,
    pub slots: Vec<ViewVanguardSlot>,
    pub stats: VanguardCombatStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewWargearCatalogEntry {
    pub id: String,
    pub slot: String,
    pub label_zh: String,
    pub frontier: String,
    pub min_gen: u8,
    pub current_gen: u8,
    pub unlocked: bool,
    pub apex_only: bool,
    pub route_synergy: String,
    pub forge_cost_cr: i64,
    pub forge_days: u32,
    pub rd_cost_cr: i64,
    pub rd_days: u32,
    pub quality_bp: i64,
    pub armor_tier: i64,
    pub penetration: i64,
    pub firepower: i64,
    pub defense: i64,
    pub fort_breach_bp: i64,
    pub shock_pressure: i64,
    pub power_output: i64,
    pub power_draw: i64,
    pub heat_capacity: i64,
    pub heat_gen: i64,
    pub mass: i64,
    pub summary_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewCrisisEvolution {
    pub faction_tag: String,
    pub label_zh: String,
    pub level: u8,
    pub stage_label_zh: String,
    pub boss_title_zh: String,
    pub battle_xp: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardRouteGate {
    pub route_key: String,
    pub label_zh: String,
    pub warrior_title_zh: String,
    pub apex_title_zh: String,
    pub warrior_unlocked: bool,
    pub apex_unlocked: bool,
    pub superseded: bool,
    pub is_active_path: bool,
    pub progress_bp: u32,
    pub warrior_gate_hint_zh: String,
    pub apex_gate_hint_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardRecruitJob {
    pub job_id: String,
    pub is_apex: bool,
    pub is_monarch_self: bool,
    pub route_kind: String,
    pub planet_id: String,
    pub custom_name: String,
    pub total_days: u32,
    pub days_left: u32,
    pub completed_days: u32,
    pub refundable: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewWargearForgeJob {
    pub job_id: String,
    pub is_rd_prototype: bool,
    pub part_id: String,
    pub label_zh: String,
    pub sponsor_is_corp: bool,
    pub total_days: u32,
    pub days_left: u32,
    pub completed_days: u32,
    pub refundable: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardRefitJob {
    pub job_id: String,
    pub warrior_id: String,
    pub warrior_name: String,
    pub total_days: u32,
    pub days_left: u32,
    pub completed_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardRevivalJob {
    pub job_id: String,
    pub warrior_id: String,
    pub warrior_name: String,
    pub deluxe_protocol: bool,
    pub success_chance_bp: u32,
    pub total_days: u32,
    pub days_left: u32,
    pub completed_days: u32,
    pub refundable: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewVanguardSummary {
    pub doctrine_posture: String,
    pub doctrine_label_zh: String,
    pub preferred_route: String,
    pub evolution: ResolvedArmyEvolution,
    pub crisis_evolutions: Vec<ViewCrisisEvolution>,
    pub apex: Option<ViewVanguardWarrior>,
    pub warriors: Vec<ViewVanguardWarrior>,
    pub max_warriors: usize,
    pub active_route_key: String,
    pub route_gates: Vec<ViewVanguardRouteGate>,
    pub warrior_eligible: bool,
    pub warrior_gate_hint_zh: String,
    pub next_warrior_cost_cr: i64,
    pub warrior_recruit_days: u32,
    pub warrior_manpower_draft: i64,
    pub warrior_monthly_upkeep_cr: i64,
    pub apex_cost_cr: i64,
    pub apex_monarch_self_cost_cr: i64,
    pub apex_awaken_days: u32,
    pub apex_manpower_draft: i64,
    pub apex_monthly_upkeep_cr: i64,
    pub total_vanguard_monthly_upkeep_cr: i64,
    pub monarch_away_direct_rule_locked: bool,
    pub monarch_away_reason_zh: String,
    pub armory: Vec<WargearItem>,
    pub catalog: Vec<ViewWargearCatalogEntry>,
    pub recruit_queue: Vec<ViewVanguardRecruitJob>,
    pub forge_queue: Vec<ViewWargearForgeJob>,
    pub refit_queue: Vec<ViewVanguardRefitJob>,
    pub revival_queue: Vec<ViewVanguardRevivalJob>,
    pub apex_eligible: bool,
    pub apex_gate_hint_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WargearPreviewResponse {
    pub ok: bool,
    pub error_zh: Option<String>,
    pub stats: VanguardCombatStats,
}

fn project_warrior(
    world: &WorldV2,
    polity_id: &str,
    vs: &PolityVanguardState,
    w: &VanguardWarrior,
) -> ViewVanguardWarrior {
    let (status_kind, location_id, location_label_zh, core_integrity_bp, revivals_attempted, epitaph_zh) =
        match &w.location {
            VanguardLocation::Planet { planet_id } => {
                let pname = world
                    .galaxy
                    .planets
                    .get(planet_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| planet_id.clone());
                (
                    "planet".to_string(),
                    planet_id.clone(),
                    format!("{pname} · 驻防"),
                    10_000,
                    0,
                    String::new(),
                )
            }
            VanguardLocation::Ship { ship_id } => {
                let sname = world
                    .assets
                    .ships
                    .get(ship_id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| ship_id.clone());
                (
                    "ship".to_string(),
                    ship_id.clone(),
                    format!("在舰：{sname}"),
                    10_000,
                    0,
                    String::new(),
                )
            }
            VanguardLocation::Recovering { planet_id, days_left } => (
                "recovering".to_string(),
                planet_id.clone(),
                format!("医疗恢复中 · 余 {days_left} 日"),
                10_000,
                0,
                String::new(),
            ),
            VanguardLocation::Fallen {
                recovery_planet_id,
                core_integrity_bp,
                revivals_attempted,
                ..
            } => (
                "fallen".to_string(),
                recovery_planet_id.clone(),
                "休眠棺遗骸 · 待复活".to_string(),
                *core_integrity_bp,
                *revivals_attempted,
                String::new(),
            ),
            VanguardLocation::HallOfHeroes { epitaph_zh, .. } => (
                "hall_of_heroes".to_string(),
                String::new(),
                "永铭英灵殿".to_string(),
                0,
                0,
                epitaph_zh.clone(),
            ),
        };

    let (std_ch, std_cost, _) = compute_vanguard_revival_terms(world, polity_id, w, false);
    let (dlx_ch, dlx_cost, _) = compute_vanguard_revival_terms(world, polity_id, w, true);
    let slots = WargearSlot::ALL
        .iter()
        .map(|sl| {
            let iid = w.slots[sl.idx()].clone();
            let item = iid.as_ref().and_then(|id| vs.armory.get(id));
            ViewVanguardSlot {
                slot: sl.as_str().to_string(),
                item_id: iid,
                part_id: item.map(|it| it.part_id.clone()),
                label_zh: item.map(|it| it.label_zh.clone()).unwrap_or_default(),
                quality_bp: item.map(|it| it.quality_bp).unwrap_or(10_000),
            }
        })
        .collect();

    ViewVanguardWarrior {
        id: w.id.clone(),
        name: w.name.clone(),
        title_zh: w.title_zh.clone(),
        honorific_title: w.honorific_title.clone(),
        is_apex: w.is_apex,
        is_monarch_self: w.is_monarch_self,
        route_kind: w.route_kind.as_str().to_string(),
        origin_planet_id: w.origin_planet_id.clone(),
        status_kind,
        location_id,
        location_label_zh,
        hp_bp: w.hp_bp,
        readiness_bp: w.readiness_bp,
        xp_battles: w.xp_battles,
        kills_total: w.kills_total,
        revivals_succeeded: w.revivals_succeeded,
        core_integrity_bp,
        revivals_attempted,
        revival_std_chance_bp: std_ch,
        revival_std_cost_cr: std_cost.raw() / 1_000,
        revival_deluxe_chance_bp: dlx_ch,
        revival_deluxe_cost_cr: dlx_cost.raw() / 1_000,
        epitaph_zh,
        slots,
        stats: w.stats.clone(),
    }
}

pub fn project_vanguard_summary(world: &WorldV2, polity_id: &str) -> ViewVanguardSummary {
    let cfg = VanguardDailyCfg::from_world(world);
    let data = world.data();
    let gens = polity_frontier_gens(world, polity_id);
    let evo = resolve_polity_army_evolution(world, polity_id);
    let empty_vs = PolityVanguardState::default();
    let vs = world
        .governance
        .vanguard
        .polities
        .get(polity_id)
        .unwrap_or(&empty_vs);

    let (active_route, route_gates) = evaluate_vanguard_route_gates(world, polity_id);
    let active_gate = route_gates
        .iter()
        .find(|g| g.route_key == active_route.as_str())
        .cloned()
        .unwrap_or_default();
    let warrior_eligible = active_gate.warrior_unlocked;
    let warrior_gate_hint_zh = active_gate.warrior_gate_hint_zh.clone();
    let apex_eligible = active_gate.apex_unlocked;
    let apex_gate_hint_zh = active_gate.apex_gate_hint_zh.clone();

    let active_warrior_count = vs
        .warriors
        .iter()
        .filter(|w| !matches!(w.location, VanguardLocation::HallOfHeroes { .. }))
        .count()
        + vs.recruit_queue.iter().filter(|j| !j.is_apex).count();
    let (next_warrior_cost_cr, warrior_manpower_draft, warrior_recruit_days, warrior_monthly_upkeep_cr) =
        quote_vanguard_recruit_via_lua(world, false, false, active_warrior_count);
    let (apex_cost_cr, apex_manpower_draft, apex_awaken_days, apex_monthly_upkeep_cr) =
        quote_vanguard_recruit_via_lua(world, true, false, active_warrior_count);
    let (apex_monarch_self_cost_cr, _, _, _) =
        quote_vanguard_recruit_via_lua(world, true, true, active_warrior_count);

    let live_warriors = vs
        .warriors
        .iter()
        .filter(|w| {
            !matches!(
                w.location,
                VanguardLocation::Fallen { .. } | VanguardLocation::HallOfHeroes { .. }
            )
        })
        .count() as i64;
    let live_apex = vs.apex.as_ref().is_some_and(|a| {
        !matches!(
            a.location,
            VanguardLocation::Fallen { .. } | VanguardLocation::HallOfHeroes { .. }
        )
    });
    let total_vanguard_monthly_upkeep_cr =
        (if live_apex { apex_monthly_upkeep_cr } else { 0 }) + live_warriors * warrior_monthly_upkeep_cr;
    let monarch_lock = is_monarch_away_direct_rule_locked(world, polity_id);

    let catalog: Vec<ViewWargearCatalogEntry> = data
        .section("/combat/vanguard_wargear/wargear_catalog")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|p| {
                    let id = p.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                    let frontier = p
                        .get("frontier")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let min_gen = p.get("min_gen").and_then(Value::as_u64).unwrap_or(1) as u8;
                    let cur_gen = gens.get(&frontier).copied().unwrap_or(1);
                    let gi = |k: &str| p.get(k).and_then(Value::as_i64).unwrap_or(0);
                    ViewWargearCatalogEntry {
                        id: id.clone(),
                        slot: p.get("slot").and_then(Value::as_str).unwrap_or("").to_string(),
                        label_zh: p
                            .get("label_zh")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        frontier,
                        min_gen,
                        current_gen: cur_gen,
                        unlocked: cur_gen >= min_gen,
                        apex_only: p.get("apex_only").and_then(Value::as_bool).unwrap_or(false),
                        route_synergy: p
                            .get("route_synergy")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        forge_cost_cr: gi("forge_cost_cr").max(50),
                        forge_days: gi("forge_days").max(1) as u32,
                        rd_cost_cr: cfg.wargear_rd_cost_cr,
                        rd_days: cfg.wargear_rd_base_days,
                        quality_bp: vs
                            .researched_part_quality_bp
                            .get(&id)
                            .copied()
                            .unwrap_or(10_000),
                        armor_tier: gi("armor_tier"),
                        penetration: gi("penetration"),
                        firepower: gi("firepower"),
                        defense: gi("defense"),
                        fort_breach_bp: gi("fort_breach_bp"),
                        shock_pressure: gi("shock_pressure"),
                        power_output: gi("power_output"),
                        power_draw: gi("power_draw"),
                        heat_capacity: gi("heat_capacity"),
                        heat_gen: gi("heat_gen"),
                        mass: gi("mass"),
                        summary_zh: p
                            .get("summary_zh")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let crisis_evolutions: Vec<ViewCrisisEvolution> = [
        ("ironfang_holds", "铁牙裂颅群落", "孢子霸主 · 裂星巨酋"),
        ("silicant_concord", "铸炉智械协约", "铸炉神机 · 终末主脑"),
        ("starweave_court", "古舟星灵庭", "古舟星灵主 · 辉光织主"),
        ("inversewake_covenant", "逆醒裂隙教团", "裂隙灾主 · 终焉吞噬者"),
        ("void_swarm", "虚空噬星虫潮", "噬星母巢主宰"),
    ]
    .iter()
    .map(|&(tag, lbl, boss)| {
        let ce = resolve_crisis_faction_evolution(world, tag);
        let xp = world
            .governance
            .vanguard
            .crisis_battle_xp
            .get(tag)
            .copied()
            .unwrap_or(0);
        ViewCrisisEvolution {
            faction_tag: tag.to_string(),
            label_zh: lbl.to_string(),
            level: ce.level.max(1),
            stage_label_zh: ce.stage_label_zh,
            boss_title_zh: boss.to_string(),
            battle_xp: xp,
        }
    })
    .collect();

    let name_for_w = |wid: &str| -> String {
        if let Some(ref a) = vs.apex {
            if a.id == wid {
                return a.name.clone();
            }
        }
        vs.warriors
            .iter()
            .find(|x| x.id == wid)
            .map(|x| x.name.clone())
            .unwrap_or_else(|| wid.to_string())
    };

    ViewVanguardSummary {
        doctrine_posture: vs.doctrine_posture.as_str().to_string(),
        doctrine_label_zh: vs.doctrine_posture.label_zh().to_string(),
        preferred_route: vs.preferred_route.as_str().to_string(),
        evolution: evo,
        crisis_evolutions,
        apex: vs
            .apex
            .as_ref()
            .map(|a| project_warrior(world, polity_id, vs, a)),
        warriors: vs
            .warriors
            .iter()
            .map(|w| project_warrior(world, polity_id, vs, w))
            .collect(),
        max_warriors: cfg.warriors_max_per_polity,
        active_route_key: active_route.as_str().to_string(),
        route_gates,
        warrior_eligible,
        warrior_gate_hint_zh,
        next_warrior_cost_cr,
        warrior_recruit_days,
        warrior_manpower_draft,
        warrior_monthly_upkeep_cr,
        apex_cost_cr,
        apex_monarch_self_cost_cr,
        apex_awaken_days,
        apex_manpower_draft,
        apex_monthly_upkeep_cr,
        total_vanguard_monthly_upkeep_cr,
        monarch_away_direct_rule_locked: monarch_lock.is_some(),
        monarch_away_reason_zh: monarch_lock.unwrap_or_default(),
        armory: vs.armory.values().cloned().collect(),
        catalog,
        recruit_queue: vs
            .recruit_queue
            .iter()
            .map(|j| ViewVanguardRecruitJob {
                job_id: j.job_id.clone(),
                is_apex: j.is_apex,
                is_monarch_self: j.is_monarch_self,
                route_kind: j.route_kind.as_str().to_string(),
                planet_id: j.planet_id.clone(),
                custom_name: j.custom_name.clone(),
                total_days: j.total_days,
                days_left: j.days_left,
                completed_days: j.total_days.saturating_sub(j.days_left),
                refundable: super::work_orders::refundable(
                    &world.ledger,
                    &j.job_id,
                    u64::from(j.days_left),
                ),
            })
            .collect(),
        forge_queue: vs
            .forge_queue
            .iter()
            .map(|j| ViewWargearForgeJob {
                job_id: j.job_id.clone(),
                is_rd_prototype: j.is_rd_prototype,
                part_id: j.part_id.clone(),
                label_zh: j.label_zh.clone(),
                sponsor_is_corp: j.sponsor_is_corp,
                total_days: j.total_days,
                days_left: j.days_left,
                completed_days: j.total_days.saturating_sub(j.days_left),
                refundable: super::work_orders::refundable(
                    &world.ledger,
                    &j.job_id,
                    u64::from(j.days_left),
                ),
            })
            .collect(),
        refit_queue: vs
            .refit_queue
            .iter()
            .map(|j| ViewVanguardRefitJob {
                job_id: j.job_id.clone(),
                warrior_id: j.warrior_id.clone(),
                warrior_name: name_for_w(&j.warrior_id),
                total_days: j.total_days,
                days_left: j.days_left,
                completed_days: j.total_days.saturating_sub(j.days_left),
            })
            .collect(),
        revival_queue: vs
            .revival_queue
            .iter()
            .map(|j| ViewVanguardRevivalJob {
                job_id: j.job_id.clone(),
                warrior_id: j.warrior_id.clone(),
                warrior_name: j.warrior_name.clone(),
                deluxe_protocol: j.deluxe_protocol,
                success_chance_bp: j.success_chance_bp,
                total_days: j.total_days,
                days_left: j.days_left,
                completed_days: j.total_days.saturating_sub(j.days_left),
                refundable: super::work_orders::refundable(
                    &world.ledger,
                    &j.job_id,
                    u64::from(j.days_left),
                ),
            })
            .collect(),
        apex_eligible,
        apex_gate_hint_zh,
    }
}

/// Pure read-only live 6-slot Wargear Loadout Preview evaluated via authoritative `vanguard_wargear.lua` (ZERO JS math!).
pub fn preview_wargear_loadout(
    world: &WorldV2,
    seat: &Seat,
    warrior_id: &str,
    slot_items: &BTreeMap<String, Option<String>>,
) -> WargearPreviewResponse {
    let polity_id = match seat {
        Seat::Lord { polity_id } => polity_id.clone(),
        Seat::Corp { corp_id } => world
            .corps
            .get(corp_id)
            .map(|c| c.host_polity_id.clone())
            .unwrap_or_else(|| world.player_polity_id.clone()),
        Seat::System => world.player_polity_id.clone(),
    };
    let Some(vs) = world.governance.vanguard.polities.get(&polity_id) else {
        return WargearPreviewResponse {
            ok: false,
            error_zh: Some("尚未建立战神/星际战士军械库".into()),
            stats: VanguardCombatStats::default(),
        };
    };
    let Some(w) = vs
        .apex
        .as_ref()
        .filter(|a| a.id == warrior_id)
        .or_else(|| vs.warriors.iter().find(|x| x.id == warrior_id))
    else {
        return WargearPreviewResponse {
            ok: false,
            error_zh: Some(format!("找不到战神/星际战士: {warrior_id}")),
            stats: VanguardCombatStats::default(),
        };
    };
    let mut slots = w.slots.clone();
    for (sk, item_opt) in slot_items {
        if let Some(sl) = WargearSlot::parse_str(sk) {
            slots[sl.idx()] = item_opt.clone();
        }
    }
    let part_ids: Vec<String> = slots
        .iter()
        .filter_map(|opt| {
            opt.as_ref()
                .and_then(|iid| vs.armory.get(iid))
                .map(|it| it.part_id.clone())
        })
        .collect();
    match evaluate_loadout_via_lua(
        world,
        &polity_id,
        w.route_kind,
        w.is_apex,
        vs.doctrine_posture,
        &part_ids,
        w.xp_battles,
    ) {
        Ok(stats) => WargearPreviewResponse {
            ok: true,
            error_zh: None,
            stats,
        },
        Err(e) => WargearPreviewResponse {
            ok: false,
            error_zh: Some(e.to_string()),
            stats: VanguardCombatStats::default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use crate::v2::engine::new_world_v2;
    use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
    use crate::v2::types::{GalaxySpec, V2RulesConfig};

    fn make_world(tag: &str) -> WorldV2 {
        let mut spec = GalaxySpec::default();
        spec.map_seed = format!("vanguard-{tag}");
        new_world_v2(
            format!("room-{tag}"),
            &spec,
            "天枢帝国".into(),
            "圣铸巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    #[test]
    fn armor_pen_cubic_glancing_creates_emergent_dimensional_dominance() {
        let w = make_world("cubic");
        let cfg = VanguardDailyCfg::from_world(&w);
        // Tier-1 militia (pen=120) firing at Apex Primarch (armor=960): (120/960)^3 = 1/512 -> 2% floor!
        let militia_vs_apex = compute_armor_pen_mult_bp(120, 960, 0, &cfg);
        assert_eq!(militia_vs_apex, 200, "T1 rifles must bounce off T5 Apex armor at 2% critical seam floor");
        // Apex Primarch (pen=980) firing at Tier-1 militia (armor=120): full overmatch (1.60x)!
        let apex_vs_militia = compute_armor_pen_mult_bp(980, 120, 0, &cfg);
        assert_eq!(apex_vs_militia, 16_000, "T5 Apex must overmatch T1 militia at 1.60x");
        // Psionic armor bypass (50%) lets mid-pen psy-blades pierce heavy mechanical armor!
        let normal_hit = compute_armor_pen_mult_bp(350, 700, 0, &cfg);
        let psi_hit = compute_armor_pen_mult_bp(350, 700, 5_000, &cfg);
        assert!(psi_hit > normal_hit * 5, "Psionic armor bypass must pierce heavy armor ({normal_hit} vs {psi_hit})");
    }

    fn unlock_route_stage1(w: &mut WorldV2, pid: &str, route: VanguardRouteKind) {
        let set_frontier_gen = |w: &mut WorldV2, f: TechFrontier, g: u8| {
            let cid = w.host_corp_id_for_polity(pid);
            if let Some(fp) = cid
                .as_deref()
                .and_then(|c| w.contracts.patent_ecosystem.corp_rd_plans.get_mut(c))
                .and_then(|p| p.frontiers.get_mut(&f))
            {
                fp.own_gen = fp.own_gen.max(g);
            } else {
                w.contracts.patent_ecosystem.public_pool_gen.insert(f, g);
            }
        };
        if route == VanguardRouteKind::MortalSovereign {
            for f in [TechFrontier::KeelGravityMaterials, TechFrontier::HeavyNavalOrdnance] {
                set_frontier_gen(w, f, 3);
            }
            return;
        }
        let soc_key = route.society_ascension_key().unwrap();
        let frontier = match route {
            VanguardRouteKind::SiliconSingularity => TechFrontier::FireControlSupercomputing,
            VanguardRouteKind::GeneSplicing | VanguardRouteKind::NoosphereResonance => {
                TechFrontier::ClosedLoopBiosphere
            }
            VanguardRouteKind::MortalSovereign => TechFrontier::KeelGravityMaterials,
        };
        set_frontier_gen(w, frontier, 3);
        let ps = w.society.polities.entry(pid.to_string()).or_default();
        let ar = ps.ascension_routes.entry(soc_key.to_string()).or_default();
        ar.route_id = soc_key.to_string();
        ar.covered_layers = 3;
        ar.tag_coverage_bp = 9_000;
        ar.material_coverage_bp = 2_600;
    }

    #[test]
    fn timed_warrior_recruit_forge_equip_cancel_and_hot_reload_conserve_everything() {
        let mut w = make_world("lifecycle");
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let ext0 = w.ledger.cumulative_external_flow;

        // Day 0 unascended empire CANNOT recruit before unlocking Stage 1!
        assert!(start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("silicon_singularity"), Some("铁卫一号")).is_err());
        unlock_route_stage1(&mut w, &pid, VanguardRouteKind::SiliconSingularity);

        // 1. Start timed warrior recruit -> cancel -> 100% manpower & escrow conserved!
        let bal0 = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let res0 = w.polities[&pid].pop_pools[&cap_pl].total_persons();
        start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("silicon_singularity"), Some("铁卫一号")).unwrap();
        let jid = w.governance.vanguard.polities[&pid].recruit_queue[0].job_id.clone();
        cancel_vanguard_recruit(&mut w, &pid, &jid).unwrap();
        assert_eq!(w.ledger.balance(&AccountId::Polity(pid.clone())), bal0);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pl].total_persons(), res0);

        // 2. Complete timed recruit (180d battleship-grade trial) + forge 3 items + timed equip refit!
        start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("silicon_singularity"), Some("铁卫阿尔法")).unwrap();
        start_wargear_forge_or_rd(&mut w, &pid, None, "wg_micro_fusion_core_mk1", false).unwrap();
        start_wargear_forge_or_rd(&mut w, &pid, None, "wg_carapace_mk1", false).unwrap();
        start_wargear_forge_or_rd(&mut w, &pid, None, "wg_rail_bolter_mk1", false).unwrap();
        for _ in 0..185 {
            step_vanguard_day(&mut w).unwrap();
        }
        assert_eq!(w.governance.vanguard.polities[&pid].warriors.len(), 1);
        assert_eq!(w.governance.vanguard.polities[&pid].armory.len(), 3);
        let wid = w.governance.vanguard.polities[&pid].warriors[0].id.clone();
        let base_armor = w.governance.vanguard.polities[&pid].warriors[0].stats.armor_tier;

        let mut slot_map = BTreeMap::new();
        for it in w.governance.vanguard.polities[&pid].armory.values() {
            slot_map.insert(it.slot.as_str().to_string(), Some(it.item_id.clone()));
        }
        start_vanguard_equip_refit(&mut w, &pid, &wid, &slot_map).unwrap();
        for _ in 0..10 {
            step_vanguard_day(&mut w).unwrap();
        }
        let armed_armor = w.governance.vanguard.polities[&pid].warriors[0].stats.armor_tier;
        assert!(armed_armor > base_armor + 100, "Equipping armor must raise warrior armor tier ({base_armor} -> {armed_armor})");

        // 3. Hot-reload override proof: mutating `vanguard_wargear.json` changes cubic floor & marginal cost without Rust recompile!
        let mut custom = (*w.data_arc()).clone();
        custom.bundle_hash = format!("{}-vanguard-override", custom.bundle_hash);
        if let Some(tp) = custom.merged_json_root.pointer_mut("/combat/vanguard_wargear/tier_physics") {
            tp["glancing_min_bp"] = json!(1500);
            tp["warrior_recruit_cost_cr"] = json!(3200);
        }
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());
        let cfg2 = VanguardDailyCfg::from_world(&w);
        assert_eq!(compute_armor_pen_mult_bp(120, 960, 0, &cfg2), 1500);
        let (q_cost, _, _, _) = quote_vanguard_recruit_via_lua(&w, false, false, 0);
        assert_eq!(q_cost, 3200, "Hot-reloaded warrior_recruit_cost_cr must change Lua quote live!");

        assert_eq!(w.ledger.cumulative_external_flow, ext0);
        assert_eq!(w.polities[&pid].pop_pools[&cap_pl].total_persons(), res0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn warrior_custom_title_and_costly_revival_with_cancel_conserve_money() {
        let mut w = make_world("revival");
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        unlock_route_stage1(&mut w, &pid, VanguardRouteKind::GeneSplicing);
        start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("gene_splicing"), Some("阿瑞斯")).unwrap();
        for _ in 0..185 {
            step_vanguard_day(&mut w).unwrap();
        }
        let wid = w.governance.vanguard.polities[&pid].warriors[0].id.clone();
        customize_vanguard_warrior(&mut w, &pid, &wid, Some("凯恩"), Some("破星之刃")).unwrap();
        assert_eq!(w.governance.vanguard.polities[&pid].warriors[0].name, "凯恩");
        assert_eq!(w.governance.vanguard.polities[&pid].warriors[0].honorific_title, "破星之刃");

        // Simulate warrior falling in battle -> Fallen stasis awaiting high-cost Revival
        w.governance.vanguard.polities.get_mut(&pid).unwrap().warriors[0].hp_bp = 0;
        w.governance.vanguard.polities.get_mut(&pid).unwrap().warriors[0].location =
            VanguardLocation::Fallen {
                recovery_planet_id: cap_pl.clone(),
                fallen_day: w.clock.day,
                core_integrity_bp: 10_000,
                revivals_attempted: 0,
            };

        let bal_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        start_vanguard_revival(&mut w, &pid, &wid, true).unwrap();
        let rjid = w.governance.vanguard.polities[&pid].revival_queue[0].job_id.clone();
        cancel_vanguard_revival(&mut w, &pid, &rjid).unwrap();
        assert_eq!(w.ledger.balance(&AccountId::Polity(pid.clone())), bal_before);

        // Execute full timed revival and verify deterministic outcome (revived OR degraded core, 0 ledger drift!)
        start_vanguard_revival(&mut w, &pid, &wid, true).unwrap();
        for _ in 0..185 {
            step_vanguard_day(&mut w).unwrap();
        }
        assert!(w.governance.vanguard.polities[&pid].revival_queue.is_empty());
        let loc_after = &w.governance.vanguard.polities[&pid].warriors[0].location;
        assert!(
            matches!(loc_after, VanguardLocation::Planet { .. } | VanguardLocation::Fallen { .. }),
            "Revival must either restore warrior or degrade core integrity for retry (got {loc_after:?})"
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn two_stage_ascension_mortal_option_a_progressive_cost_and_emperor_campaign_direct_rule_lock() {
        let mut w = make_world("ascension-gates-emperor");
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();

        // 1. Day 0: ALL 4 routes strictly locked (neither warriors nor apex can be recruited!).
        for rk in ["mortal_sovereign", "gene_splicing", "silicon_singularity", "noosphere_resonance"] {
            assert!(
                start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some(rk), None).is_err(),
                "Day 0 must block {rk} Space Warrior!"
            );
            assert!(
                start_vanguard_recruit(&mut w, &pid, &cap_pl, true, false, Some(rk), None).is_err(),
                "Day 0 must block {rk} Apex!"
            );
        }

        // 2. Option A Pure Humanity: G3 Keel + G3 Ordnance unlocks Mortal Warrior, NOT Mortal Apex (needs G4).
        unlock_route_stage1(&mut w, &pid, VanguardRouteKind::MortalSovereign);
        let (_, gates_m3) = evaluate_vanguard_route_gates(&w, &pid);
        let mg = gates_m3.iter().find(|g| g.route_key == "mortal_sovereign").unwrap();
        assert!(mg.warrior_unlocked && !mg.apex_unlocked);
        // Transcendent routes remain strictly locked!
        assert!(start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("gene_splicing"), None).is_err());

        // 3. Zero hardcoded 10-cap + progressive battleship-grade cost scaling (+25%/warrior)!
        let (c0, _, _, _) = quote_vanguard_recruit_via_lua(&w, false, false, 0);
        let (c1, _, _, _) = quote_vanguard_recruit_via_lua(&w, false, false, 1);
        let (c12, _, _, _) = quote_vanguard_recruit_via_lua(&w, false, false, 12);
        assert_eq!(c0, 1800);
        assert_eq!(c1, 2250);
        assert!(c12 > c0 * 3, "Progressive battleship-grade scarcity must scale smoothly past 10 without hard cap!");
        start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("mortal_sovereign"), Some("铁誓一")).unwrap();
        let bal_after_1 = w.ledger.balance(&AccountId::Polity(pid.clone()));
        start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("mortal_sovereign"), Some("铁誓二")).unwrap();
        let paid_second = bal_after_1 - w.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(paid_second, Milli::from_int(2250), "2nd warrior must pay +25% marginal cost (2250 Cr)");

        // 4. Proclaiming Gene Ascension exclusively binds empire to Gene (superseding Mortal!) & unlocks Stage-2 Apex.
        unlock_route_stage1(&mut w, &pid, VanguardRouteKind::GeneSplicing);
        w.society.polities.entry(pid.clone()).or_default()
            .ascension_routes.entry("bio_evolution".into()).or_default().proclaimed = true;
        assert!(
            start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("mortal_sovereign"), None).is_err(),
            "Proclaimed Gene Ascension must supersede Mortal recruitment!"
        );
        assert!(
            start_vanguard_recruit(&mut w, &pid, &cap_pl, false, false, Some("silicon_singularity"), None).is_err(),
            "Proclaimed Gene Ascension must reject Silicon recruitment!"
        );

        // 5. Emperor Self-Augmentation into unique Hall of Laureates Champion Seat (6500 Cr, 0 conscripts drafted)!
        let pop_before_emp = w.polities[&pid].pop_pools[&cap_pl].total_persons();
        start_vanguard_recruit(&mut w, &pid, &cap_pl, true, true, Some("gene_splicing"), Some("神皇亲征")).unwrap();
        for _ in 0..365 {
            step_vanguard_day(&mut w).unwrap();
        }
        assert_eq!(w.polities[&pid].pop_pools[&cap_pl].total_persons(), pop_before_emp, "Emperor self-aug must not change total pop");
        let apex_id = w.governance.vanguard.polities[&pid].apex.as_ref().unwrap().id.clone();
        assert!(w.governance.vanguard.polities[&pid].apex.as_ref().unwrap().is_monarch_self);
        // On capital -> direct rule unlocked!
        assert!(is_monarch_away_direct_rule_locked(&w, &pid).is_none());

        // 6. Monthly upkeep settles conserved funds; underfunded treasury decays readiness_bp naturally!
        let due_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        settle_vanguard_month(&mut w).unwrap();
        let paid_upkeep = due_before - w.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(paid_upkeep, Milli::from_int(120 + 2 * 45), "1 Apex (120) + 2 Warriors (90) = 210 Cr/month");
        assert_eq!(w.governance.vanguard.polities[&pid].apex.as_ref().unwrap().readiness_bp, 10_000);

        // Drain polity treasury to 0 -> next month upkeep underfunded -> readiness decays smoothly!
        let cur_bal = w.ledger.balance(&AccountId::Polity(pid.clone()));
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Households(pid.clone()),
                cur_bal,
                "drain test",
                None,
            )
            .unwrap();
        settle_vanguard_month(&mut w).unwrap();
        assert!(w.governance.vanguard.polities[&pid].apex.as_ref().unwrap().readiness_bp < 10_000);

        // 7. Emperor embarks onto capital warship -> ALL direct-rule controls LOCKED until return!
        let cap_sys = w.galaxy.planets[&cap_pl].system_id.clone();
        let ship_id = w.assets.ships.values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()) && matches!(&s.location, LocationId::System(sid) if sid == &cap_sys))
            .unwrap().id.clone();
        embark_vanguard_warrior(&mut w, &pid, &apex_id, Some(&ship_id)).unwrap();
        assert!(is_monarch_away_direct_rule_locked(&w, &pid).is_some(), "Emperor away in ship MUST lock direct-rule!");

        // Execute real SeatCommand on direct-rule planet -> MUST be rejected!
        let lock_res = crate::v2::engine::apply_internal_command(
            &mut w,
            &Seat::Lord { polity_id: pid.clone() },
            &crate::v2::types::SeatCommand::SetPlanetDevFocus {
                planet_id: cap_pl.clone(),
                focus: crate::v2::types::PlanetDevFocus::Industry,
            },
        );
        assert!(!lock_res.ok, "Direct-rule planet command must be blocked while Emperor campaigns away!");

        // Emperor disembarks back onto capital planet -> direct-rule control IMMEDIATELY restored!
        embark_vanguard_warrior(&mut w, &pid, &apex_id, None).unwrap();
        assert!(is_monarch_away_direct_rule_locked(&w, &pid).is_none());
        let unlock_res = crate::v2::engine::apply_internal_command(
            &mut w,
            &Seat::Lord { polity_id: pid.clone() },
            &crate::v2::types::SeatCommand::SetPlanetDevFocus {
                planet_id: cap_pl.clone(),
                focus: crate::v2::types::PlanetDevFocus::Industry,
            },
        );
        assert!(unlock_res.ok, "Direct-rule planet command must succeed once Emperor returns to capital: {}", unlock_res.message);
        w.ledger.verify_invariants().unwrap();
    }
}
