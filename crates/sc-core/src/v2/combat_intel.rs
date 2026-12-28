//! Spear-vs-Shield Battle Telemetry, Wreckage Salvage Intel & 3-Act Void Bio-Swarm Weakness Autopsy.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer fixed-point arithmetic (`i64` / `i128` / `bp`), ZERO `f64`/`f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`).
//! - Zero credit creation (`0 mCr` SFC drift), zero hidden-truth cheating (`vtruth` respected:
//!   nations ONLY learn an enemy's weapon/defense mix & Swarm weaknesses from real battles,
//!   salvaged wreckage, TradePact allied intel sharing, and DeepSpaceScienceAndSurvey lab analysis!).

use serde::{Deserialize, Serialize};

use crate::v2::types::{DiplomaticState, PolityId, WorldV2};
use crate::v2::void_swarm::VOID_SWARM_POLITY_ID;

/// Tactical counter recommendation derived strictly from observed enemy combat telemetry & wreckage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CounterStrategyTag {
    #[default]
    BalancedRecon,
    /// Enemy relies on heavy Kinetic railguns + thick armor -> counter with Missile saturation, high kinetic resist & Boarding.
    AntiKineticHeavy,
    /// Enemy relies on high-tracking Thermal laser beams -> counter with Ablative Mirror thermal resist & heavy kinetic snipers.
    AntiThermalBeam,
    /// Enemy relies on Missile salvos -> counter with dense Point-Defense laser wall (`HoneycombPDWall`).
    AntiMissileSwarm,
    /// Enemy relies on Marine boarding carriers -> counter with Honeycomb blast doors & heavy Marine garrisons.
    AntiBoardingAssault,
    /// Enemy is Void Bio-Swarm -> counter with High-Thermal Bio-Cauterizer Beams + Dense PD Spore-Intercept!
    AntiBioSwarmThermalPd,
}

impl CounterStrategyTag {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BalancedRecon => "balanced_recon",
            Self::AntiKineticHeavy => "anti_kinetic_heavy",
            Self::AntiThermalBeam => "anti_thermal_beam",
            Self::AntiMissileSwarm => "anti_missile_swarm",
            Self::AntiBoardingAssault => "anti_boarding_assault",
            Self::AntiBioSwarmThermalPd => "anti_bio_swarm_thermal_pd",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BalancedRecon => "常规侦察期（尚未积累足够敌舰残骸样本）",
            Self::AntiKineticHeavy => "反重炮厚甲方案（高动能抗性复合甲 + 导弹饱和 / 跳帮绕甲）",
            Self::AntiThermalBeam => "反热能光束方案（烧蚀镜面高热抗装甲 + 远程动能重炮）",
            Self::AntiMissileSwarm => "反导弹集群方案（蜂窝密集近防激光阵列 `HoneycombPDWall`）",
            Self::AntiBoardingAssault => "反跳帮突击方案（多层蜂窝气密隔舱 + 驻舰重装陆战队）",
            Self::AntiBioSwarmThermalPd => "反噬星虫群方案（高能热能烧灼光束阻断再生 + 密集近防拦截孢子）",
        }
    }

    pub fn from_lua_tag(tag: &str) -> Self {
        match tag {
            "anti_kinetic_heavy" => Self::AntiKineticHeavy,
            "anti_thermal_beam" => Self::AntiThermalBeam,
            "anti_missile_swarm" => Self::AntiMissileSwarm,
            "anti_boarding_assault" => Self::AntiBoardingAssault,
            "anti_bio_swarm_thermal_pd" => Self::AntiBioSwarmThermalPd,
            _ => Self::BalancedRecon,
        }
    }
}

/// Persistent enemy combat telemetry & salvaged wreckage dossier held by `observer_polity` on `enemy_polity`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EnemyCombatIntel {
    pub observer_polity: PolityId,
    pub enemy_polity: PolityId,
    /// `0..=10_000 bp`: cumulative analytical depth from real battles, wreckage autopsies & lab research.
    pub intel_depth_bp: u32,
    pub battles_analyzed: u32,
    pub wreckage_samples: u32,
    /// Exponentially smoothed observed enemy weapon shares (`0..=10_000 bp`, sum ~ 10_000).
    pub observed_kinetic_bp: u32,
    pub observed_thermal_bp: u32,
    pub observed_missile_bp: u32,
    /// Exponentially smoothed observed enemy defensive traits (`0..=10_000 bp`).
    pub observed_kin_resist_bp: u32,
    pub observed_thm_resist_bp: u32,
    pub observed_pd_ratio_bp: u32,
    pub observed_heavy_armor_bp: u32,
    /// Current deterministic spear-and-shield counter recommendation derived from observed telemetry.
    pub recommended_counter: CounterStrategyTag,
    /// Highest milestone broadcast (`0`, `4000`, `7500`, `10000`) for narrative alerts.
    #[serde(default)]
    pub last_milestone_bp: u32,
    #[serde(default)]
    pub last_updated_day: u64,
    /// Cumulative Void Bio-Swarm `VisceralSample` bio-excision bonus granted to this polity (`<= 2_400 bp`, closes Codex M2!).
    #[serde(default)]
    pub bio_excision_bonus_bp: u32,
}

/// Pure-integer volley multipliers applied during space battle resolution (`10_000 = 1.00x`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatIntelVolleyModifiers {
    pub kinetic_mult_bp: i128,
    pub thermal_mult_bp: i128,
    pub missile_mult_bp: i128,
    /// Incoming damage multiplier for this faction when defending against the analyzed enemy (`<= 10_000`).
    pub incoming_mitigation_bp: i128,
}

impl Default for CombatIntelVolleyModifiers {
    fn default() -> Self {
        Self {
            kinetic_mult_bp: 10_000,
            thermal_mult_bp: 10_000,
            missile_mult_bp: 10_000,
            incoming_mitigation_bp: 10_000,
        }
    }
}

/// Projected view of an enemy intelligence dossier for `SeatView` / CLI / Web UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewEnemyCombatIntel {
    pub enemy_polity: String,
    pub enemy_name: String,
    pub intel_depth_bp: u32,
    pub battles_analyzed: u32,
    pub wreckage_samples: u32,
    pub observed_kinetic_bp: u32,
    pub observed_thermal_bp: u32,
    pub observed_missile_bp: u32,
    pub observed_kin_resist_bp: u32,
    pub observed_thm_resist_bp: u32,
    pub observed_pd_ratio_bp: u32,
    pub recommended_counter: String,
    pub recommended_counter_zh: String,
    pub is_void_swarm: bool,
    /// Effective damage multipliers against this enemy (e.g. `3800` -> `16500` for Thermal vs Swarm!).
    pub effective_kinetic_mult_bp: i64,
    pub effective_thermal_mult_bp: i64,
    pub effective_missile_mult_bp: i64,
}

/// Compute effective Swarm weakness autopsy progress (`0..=10_000 bp`) available to `polity_id`:
/// combines own autopsy intel, `TradePact` coalition shared intel (`trade_pact_swarm_share_num/den` from `combat_formulas.json`), and global milestone floor.
pub fn effective_swarm_weakness_intel_bp(world: &WorldV2, polity_id: &str) -> u32 {
    let mut best = world.governance.void_swarm.weakness_intel_bp;
    if let Some(own) = world
        .governance
        .combat_intel
        .get(&(polity_id.to_string(), VOID_SWARM_POLITY_ID.to_string()))
    {
        best = best.max(own.intel_depth_bp);
    }
    let root = &world.data().merged_json_root;
    let share_num = root
        .pointer("/combat/combat_formulas/intel_lab_and_sharing/trade_pact_swarm_share_num")
        .and_then(|v| v.as_u64())
        .unwrap_or(9) as u32;
    let share_den = root
        .pointer("/combat/combat_formulas/intel_lab_and_sharing/trade_pact_swarm_share_den")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .max(1) as u32;
    if let Some(pol) = world.polities.get(polity_id) {
        for (ally_pid, dip) in &pol.diplomacy {
            if matches!(dip, DiplomaticState::TradePact) {
                if let Some(ally_rec) = world
                    .governance
                    .combat_intel
                    .get(&(ally_pid.clone(), VOID_SWARM_POLITY_ID.to_string()))
                {
                    best = best.max(ally_rec.intel_depth_bp.saturating_mul(share_num) / share_den);
                }
            }
        }
    }
    best.clamp(0, 10_000)
}

#[inline]
fn ci_rule_i64(world: &WorldV2, baked_ptr: &str, data_ptr: &str, fallback: i64) -> i64 {
    world
        .try_luts()
        .and_then(|l| l.rule_at(baked_ptr))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| world.data().i64_at(data_ptr, fallback))
}

/// Commit an extracted Void Bio-Swarm `VisceralSample` into the polity's & galaxy's 3-Act Weakness Autopsy ledger.
/// Driven directly by baked `/intel_mob/bio_excision/*` rules (`baked_combat.lua`, `DailyLuaCalls == 0`)!
/// Returns `(applied_gain_bp, new_effective_intel_bp)`.
pub fn record_bio_excision_sample(
    world: &mut WorldV2,
    polity_id: &str,
    hull_class: crate::v2::types::HullClass,
) -> (u32, u32) {
    let eff_before = effective_swarm_weakness_intel_bp(world, polity_id);
    let polity_used = world
        .governance
        .combat_intel
        .get(&(polity_id.to_string(), VOID_SWARM_POLITY_ID.to_string()))
        .map(|r| r.bio_excision_bonus_bp)
        .unwrap_or(0);
    let bio_u32 = |key: &str, fb: i64| -> u32 {
        ci_rule_i64(
            world,
            &format!("/intel_mob/bio_excision/{key}"),
            &format!("/combat/combat_formulas/bio_excision/{key}"),
            fb,
        )
        .max(0) as u32
    };
    let raw = if matches!(hull_class, crate::v2::types::HullClass::Battleship) {
        bio_u32("battleship_raw_bp", 1_400)
    } else {
        bio_u32("other_hull_raw_bp", 900)
    };
    let act1_th = bio_u32("act1_threshold_bp", 4_000);
    let act1_ceil = bio_u32("act1_ceiling_bp", 4_500);
    let act2_th = bio_u32("act2_threshold_bp", 7_500);
    let act2_ceil = bio_u32("act2_ceiling_bp", 8_000);
    let rem_act = if eff_before < act1_th {
        act1_ceil.saturating_sub(eff_before)
    } else if eff_before < act2_th {
        act2_ceil.saturating_sub(eff_before)
    } else {
        0
    };
    let gal_cap = bio_u32("galaxy_crisis_cap_bp", 3_600);
    let pol_cap = bio_u32("polity_crisis_cap_bp", 2_400);
    let prop_pct = bio_u32("global_propagation_pct", 65);
    let rem_galaxy = gal_cap.saturating_sub(world.governance.void_swarm.galaxy_bio_excision_bonus_bp);
    let rem_polity = pol_cap.saturating_sub(polity_used);
    let (gain, global_step) = if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let is_battleship = matches!(hull_class, crate::v2::types::HullClass::Battleship);
        let ctx = serde_json::json!({
            "is_battleship": is_battleship,
            "eff_before_bp": eff_before,
            "galaxy_used_bp": world.governance.void_swarm.galaxy_bio_excision_bonus_bp,
            "polity_used_bp": polity_used,
        });
        if let Ok(res) = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "combat/combat_rules.lua",
            "compute_bio_excision_gain",
            &ctx,
        ) {
            (
                res["gain_bp"].as_u64().unwrap_or(0) as u32,
                res["global_step_bp"].as_u64().unwrap_or(0) as u32,
            )
        } else {
            (
                raw.min(rem_polity).min(rem_galaxy).min(rem_act),
                (raw.min(rem_polity).min(rem_galaxy).min(rem_act).saturating_mul(prop_pct)) / 100,
            )
        }
    } else {
        let g = raw.min(rem_polity).min(rem_galaxy).min(rem_act);
        (g, (g.saturating_mul(prop_pct)) / 100)
    };
    let now_day = world.clock.day;

    world.governance.void_swarm.bio_excision_samples_extracted = world
        .governance
        .void_swarm
        .bio_excision_samples_extracted
        .saturating_add(1);
    world.governance.void_swarm.wreckage_samples_collected = world
        .governance
        .void_swarm
        .wreckage_samples_collected
        .saturating_add(1);

    if gain > 0 {
        world.governance.void_swarm.galaxy_bio_excision_bonus_bp = world
            .governance
            .void_swarm
            .galaxy_bio_excision_bonus_bp
            .saturating_add(gain);
        let rec = world
            .governance
            .combat_intel
            .entry((polity_id.to_string(), VOID_SWARM_POLITY_ID.to_string()))
            .or_insert_with(|| EnemyCombatIntel {
                observer_polity: polity_id.to_string(),
                enemy_polity: VOID_SWARM_POLITY_ID.to_string(),
                recommended_counter: CounterStrategyTag::AntiBioSwarmThermalPd,
                ..Default::default()
            });
        rec.bio_excision_bonus_bp = rec.bio_excision_bonus_bp.saturating_add(gain);
        rec.intel_depth_bp = rec.intel_depth_bp.saturating_add(gain).min(10_000);
        rec.wreckage_samples = rec.wreckage_samples.saturating_add(1);
        rec.recommended_counter = CounterStrategyTag::AntiBioSwarmThermalPd;
        rec.last_updated_day = now_day;

        world.governance.void_swarm.weakness_intel_bp = world
            .governance
            .void_swarm
            .weakness_intel_bp
            .saturating_add(global_step)
            .min(10_000);
    }

    let eff_after = effective_swarm_weakness_intel_bp(world, polity_id);
    (gain, eff_after)
}

#[inline]
fn interp_baked_101_lut(baked: &serde_json::Value, ptr_prefix: &str, depth_bp: u32) -> Option<i128> {
    let clamped = depth_bp.clamp(0, 10_000);
    let idx = (clamped / 100) as usize;
    let rem = (clamped % 100) as i128;
    let v0 = baked
        .pointer(&format!("{ptr_prefix}/{idx}"))
        .and_then(|v| v.as_i64())? as i128;
    if rem == 0 || idx >= 100 {
        return Some(v0);
    }
    let v1 = baked
        .pointer(&format!("{ptr_prefix}/{}", idx + 1))
        .and_then(|v| v.as_i64())? as i128;
    Some(v0 + ((v1 - v0) * rem) / 100)
}

/// Evaluate inter-human spear-vs-shield modifiers directly via live Lua `combat/combat_rules.lua::compute_human_intel_modifiers`
/// (used on non-daily projection / command / verification paths).
pub fn eval_human_intel_modifiers_via_lua(
    world: &WorldV2,
    rec: &EnemyCombatIntel,
) -> CombatIntelVolleyModifiers {
    let Some(ref data_arc) = world.runtime_data else {
        return CombatIntelVolleyModifiers::default();
    };
    let Ok(out) = crate::v2::policy_host::eval_data_lua_policy(
        data_arc,
        "combat/combat_rules.lua",
        "compute_human_intel_modifiers",
        &serde_json::json!({
            "intel_depth_bp": rec.intel_depth_bp,
            "observed_kin_resist_bp": rec.observed_kin_resist_bp,
            "observed_thm_resist_bp": rec.observed_thm_resist_bp,
            "observed_pd_ratio_bp": rec.observed_pd_ratio_bp,
        }),
    ) else {
        return CombatIntelVolleyModifiers::default();
    };
    CombatIntelVolleyModifiers {
        kinetic_mult_bp: out
            .get("kinetic_mult_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(10_000) as i128,
        thermal_mult_bp: out
            .get("thermal_mult_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(10_000) as i128,
        missile_mult_bp: out
            .get("missile_mult_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(10_000) as i128,
        incoming_mitigation_bp: out
            .get("incoming_mitigation_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(10_000) as i128,
    }
}

/// Pure-integer spear-vs-shield & 3-Act Void Bio-Swarm volley modifier lookup (read-only, Rayon-safe, `DailyLuaCalls == 0`!).
/// Both Swarm 3-Act curves (`daily_curves.lua`) and inter-human telemetry curves (`baked_combat.lua`)
/// read directly from Lua-baked `world.luts()`!
pub fn compute_intel_volley_modifiers(
    world: &WorldV2,
    attacker_polity: &str,
    defender_polity: &str,
) -> CombatIntelVolleyModifiers {
    let luts = world
        .runtime_luts
        .clone()
        .unwrap_or_else(crate::v2::policy_host::official_base_luts);

    if attacker_polity == VOID_SWARM_POLITY_ID {
        let def_intel = effective_swarm_weakness_intel_bp(world, defender_polity) as i64;
        let def_mitigation = luts
            .eval_1d("swarm_incoming_mitigation_1d", def_intel)
            .unwrap_or(10_000) as i128;
        return CombatIntelVolleyModifiers {
            kinetic_mult_bp: 10_000,
            thermal_mult_bp: 10_000,
            missile_mult_bp: 10_000,
            incoming_mitigation_bp: def_mitigation,
        };
    }

    if defender_polity == VOID_SWARM_POLITY_ID {
        let intel = effective_swarm_weakness_intel_bp(world, attacker_polity) as i64;
        let kinetic_mult_bp = luts
            .eval_1d("swarm_kinetic_autopsy_1d", intel)
            .unwrap_or(10_000) as i128;
        let missile_mult_bp = luts
            .eval_1d("swarm_missile_autopsy_1d", intel)
            .unwrap_or(10_000) as i128;
        let thermal_mult_bp = luts
            .eval_1d("swarm_thermal_autopsy_1d", intel)
            .unwrap_or(10_000) as i128;
        let incoming_mitigation_bp = luts
            .eval_1d("swarm_incoming_mitigation_1d", intel)
            .unwrap_or(10_000) as i128;
        return CombatIntelVolleyModifiers {
            kinetic_mult_bp,
            thermal_mult_bp,
            missile_mult_bp,
            incoming_mitigation_bp,
        };
    }

    // ==================== Inter-Human Spear-vs-Shield Wreckage Telemetry Bonus ====================
    let Some(rec) = world
        .governance
        .combat_intel
        .get(&(attacker_polity.to_string(), defender_polity.to_string()))
    else {
        return CombatIntelVolleyModifiers::default();
    };
    let baked = &luts.baked_rules;
    let min_active = baked
        .pointer("/intel_mob/human_intel/min_active_depth_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(500) as u32;
    let depth_u32 = rec.intel_depth_bp.clamp(0, 10_000);
    if depth_u32 < min_active {
        return CombatIntelVolleyModifiers::default();
    }

    let asym_thr = baked
        .pointer("/intel_mob/human_intel/resist_asymmetry_threshold_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(600) as u32;
    let thin_pd_thr = baked
        .pointer("/intel_mob/human_intel/thin_pd_threshold_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(1_500) as u32;
    let max_mult = baked
        .pointer("/intel_mob/human_intel/max_volley_mult_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(12_800)
        .max(10_000) as i128;

    let mut kin_m: i128 = 10_000;
    let mut thm_m: i128 = 10_000;
    let mut mis_m: i128 = 10_000;

    if rec.observed_kin_resist_bp >= rec.observed_thm_resist_bp.saturating_add(asym_thr) {
        thm_m += interp_baked_101_lut(baked, "/intel_mob/human_intel/asym_primary_add_lut", depth_u32)
            .unwrap_or(0);
        mis_m += interp_baked_101_lut(baked, "/intel_mob/human_intel/asym_missile_add_lut", depth_u32)
            .unwrap_or(0);
    } else if rec.observed_thm_resist_bp >= rec.observed_kin_resist_bp.saturating_add(asym_thr) {
        kin_m += interp_baked_101_lut(baked, "/intel_mob/human_intel/asym_primary_add_lut", depth_u32)
            .unwrap_or(0);
    } else {
        let cal = interp_baked_101_lut(baked, "/intel_mob/human_intel/balanced_cal_add_lut", depth_u32)
            .unwrap_or(0);
        kin_m += cal;
        thm_m += cal;
    }
    if rec.observed_pd_ratio_bp < thin_pd_thr {
        mis_m += interp_baked_101_lut(baked, "/intel_mob/human_intel/thin_pd_mis_add_lut", depth_u32)
            .unwrap_or(0);
    }
    let incoming_mitigation_bp =
        interp_baked_101_lut(baked, "/intel_mob/human_intel/incoming_mit_lut", depth_u32)
            .unwrap_or(10_000);

    CombatIntelVolleyModifiers {
        kinetic_mult_bp: kin_m.clamp(10_000, max_mult),
        thermal_mult_bp: thm_m.clamp(10_000, max_mult),
        missile_mult_bp: mis_m.clamp(10_000, max_mult),
        incoming_mitigation_bp,
    }
}

/// Summary snapshot of one side's observed weapon/shield makeup in a battle round.
#[derive(Debug, Clone, Copy, Default)]
pub struct ObservedFleetProfile {
    pub kin_bp: u32,
    pub thm_bp: u32,
    pub mis_bp: u32,
    pub kin_resist_bp: u32,
    pub thm_resist_bp: u32,
    pub pd_ratio_bp: u32,
    pub heavy_armor_bp: u32,
}

#[inline]
fn smooth_u32(
    old_val: u32,
    new_val: u32,
    battles: u32,
    old_weight_pct: u32,
    new_weight_pct: u32,
) -> u32 {
    if battles <= 1 {
        new_val
    } else {
        let denom = (old_weight_pct as u64)
            .saturating_add(new_weight_pct as u64)
            .max(1);
        ((old_val as u64 * old_weight_pct as u64 + new_val as u64 * new_weight_pct as u64) / denom)
            as u32
    }
}

/// Record live combat telemetry & salvaged hull wreckage after a fleet battle round.
/// Evaluates `combat/combat_rules.lua::compute_wreckage_depth_gain` and `classify_counter_strategy`
/// on the post-battle commit path, propagates Swarm bio-autopsy progress across the galactic coalition,
/// and returns milestone alert strings!
pub fn record_battle_round_wreckage_intel(
    world: &mut WorldV2,
    observer_polity: &str,
    enemy_polity: &str,
    enemy_profile: ObservedFleetProfile,
    enemy_hulls_destroyed: u32,
    own_hulls_lost: u32,
) -> Vec<String> {
    if observer_polity == enemy_polity
        || crate::v2::wild_factions::is_non_civilized_polity(observer_polity)
    {
        return Vec::new();
    }
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let is_swarm = enemy_polity == VOID_SWARM_POLITY_ID;

    let hi_i64 = |w: &WorldV2, key: &str, fb: i64| -> i64 {
        ci_rule_i64(
            w,
            &format!("/intel_mob/human_intel/{key}"),
            &format!("/combat/combat_formulas/human_wreckage_intel/{key}"),
            fb,
        )
    };
    let baked_gain = |w: &WorldV2| -> (u32, u32, u32, u32, u32) {
        let kills = i64::from(enemy_hulls_destroyed);
        let losses = i64::from(own_hulls_lost);
        let samples_added = (1 + kills * 2 + losses.clamp(0, 2)).max(1) as u32;
        let old_w = hi_i64(w, "smooth_old_weight_pct", 65).max(0) as u32;
        let new_w = hi_i64(w, "smooth_new_weight_pct", 35).max(0) as u32;
        let (depth_gain, global_gain) = if is_swarm {
            let raw = hi_i64(w, "swarm_round_base_depth_gain", 110)
                + kills * hi_i64(w, "swarm_round_kill_depth_gain", 35)
                + losses * hi_i64(w, "swarm_round_loss_depth_gain", 40);
            let cap = hi_i64(w, "swarm_round_depth_cap", 450).max(1);
            let dg = raw.clamp(1, cap);
            let share_pct = hi_i64(w, "swarm_global_share_pct", 60).max(0);
            let min_glob = hi_i64(w, "swarm_global_min_gain", 25).max(0);
            let gg = ((dg * share_pct) / 100).max(min_glob);
            (dg as u32, gg as u32)
        } else {
            let raw = hi_i64(w, "human_round_base_depth_gain", 95)
                + kills * hi_i64(w, "human_round_kill_depth_gain", 55)
                + losses * hi_i64(w, "human_round_loss_depth_gain", 45);
            let cap = hi_i64(w, "human_round_depth_cap", 380).max(1);
            (raw.clamp(1, cap) as u32, 0u32)
        };
        (samples_added, depth_gain, global_gain, old_w, new_w)
    };
    let (samples_added, depth_gain, global_gain, old_w, new_w) =
        if crate::v2::policy_host::is_in_daily_sim_phase() {
            baked_gain(world)
        } else {
            match crate::v2::policy_host::eval_world_lua_policy(
                world,
                "combat/combat_rules.lua",
                "compute_wreckage_depth_gain",
                &serde_json::json!({
                    "is_void_swarm": is_swarm,
                    "enemy_hulls_destroyed": enemy_hulls_destroyed,
                    "own_hulls_lost": own_hulls_lost,
                    "obs_mult_bp": 10_000,
                }),
            ) {
                Ok(gain_out) => {
                    let sa = gain_out
                        .get("samples_added")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(1) as u32;
                    let dg = gain_out
                        .get("depth_gain_bp")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(45) as u32;
                    let gg = gain_out
                        .get("global_gain_bp")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0) as u32;
                    let ow = gain_out
                        .get("smooth_old_pct")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(65) as u32;
                    let nw = gain_out
                        .get("smooth_new_pct")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(35) as u32;
                    (sa, dg, gg, ow, nw)
                }
                Err(_) => baked_gain(world),
            }
        };

    let classify_min_depth = hi_i64(world, "classify_min_depth_bp", 1_500).max(0) as u32;
    let classify_mis = hi_i64(world, "classify_missile_bp", 3_200).max(0) as u32;
    let classify_thm = hi_i64(world, "classify_thermal_bp", 3_500).max(0) as u32;
    let classify_kin = hi_i64(world, "classify_kinetic_bp", 4_500).max(0) as u32;
    let classify_arm = hi_i64(world, "classify_heavy_armor_bp", 4_000).max(0) as u32;

    let key = (observer_polity.to_string(), enemy_polity.to_string());
    {
        let rec = world
            .governance
            .combat_intel
            .entry(key.clone())
            .or_insert_with(|| EnemyCombatIntel {
                observer_polity: observer_polity.to_string(),
                enemy_polity: enemy_polity.to_string(),
                ..Default::default()
            });
        rec.battles_analyzed = rec.battles_analyzed.saturating_add(1);
        rec.wreckage_samples = rec.wreckage_samples.saturating_add(samples_added);
        rec.intel_depth_bp = rec.intel_depth_bp.saturating_add(depth_gain).min(10_000);
        rec.observed_kinetic_bp = smooth_u32(
            rec.observed_kinetic_bp,
            enemy_profile.kin_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.observed_thermal_bp = smooth_u32(
            rec.observed_thermal_bp,
            enemy_profile.thm_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.observed_missile_bp = smooth_u32(
            rec.observed_missile_bp,
            enemy_profile.mis_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.observed_kin_resist_bp = smooth_u32(
            rec.observed_kin_resist_bp,
            enemy_profile.kin_resist_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.observed_thm_resist_bp = smooth_u32(
            rec.observed_thm_resist_bp,
            enemy_profile.thm_resist_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.observed_pd_ratio_bp = smooth_u32(
            rec.observed_pd_ratio_bp,
            enemy_profile.pd_ratio_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.observed_heavy_armor_bp = smooth_u32(
            rec.observed_heavy_armor_bp,
            enemy_profile.heavy_armor_bp,
            rec.battles_analyzed,
            old_w,
            new_w,
        );
        rec.last_updated_day = now_day;
        let baked_counter = if is_swarm {
            CounterStrategyTag::AntiBioSwarmThermalPd
        } else if rec.intel_depth_bp < classify_min_depth {
            CounterStrategyTag::BalancedRecon
        } else if rec.observed_missile_bp >= classify_mis {
            CounterStrategyTag::AntiMissileSwarm
        } else if rec.observed_thermal_bp >= classify_thm {
            CounterStrategyTag::AntiThermalBeam
        } else if rec.observed_kinetic_bp >= classify_kin
            || rec.observed_heavy_armor_bp >= classify_arm
        {
            CounterStrategyTag::AntiKineticHeavy
        } else {
            CounterStrategyTag::AntiBoardingAssault
        };
        let (obs_depth, obs_mis, obs_thm, obs_kin, obs_arm) = (
            rec.intel_depth_bp,
            rec.observed_missile_bp,
            rec.observed_thermal_bp,
            rec.observed_kinetic_bp,
            rec.observed_heavy_armor_bp,
        );
        let counter_tag = if !crate::v2::policy_host::is_in_daily_sim_phase() {
            crate::v2::policy_host::eval_world_lua_policy(
                world,
                "combat/combat_rules.lua",
                "classify_counter_strategy",
                &serde_json::json!({
                    "is_void_swarm": is_swarm,
                    "intel_depth_bp": obs_depth,
                    "observed_missile_bp": obs_mis,
                    "observed_thermal_bp": obs_thm,
                    "observed_kinetic_bp": obs_kin,
                    "observed_heavy_armor_bp": obs_arm,
                }),
            )
            .ok()
            .and_then(|v| match v["tag"].as_str()? {
                "anti_bio_swarm_thermal_pd" => Some(CounterStrategyTag::AntiBioSwarmThermalPd),
                "balanced_recon" => Some(CounterStrategyTag::BalancedRecon),
                "anti_missile_swarm" => Some(CounterStrategyTag::AntiMissileSwarm),
                "anti_thermal_beam" => Some(CounterStrategyTag::AntiThermalBeam),
                "anti_kinetic_heavy" => Some(CounterStrategyTag::AntiKineticHeavy),
                "anti_boarding_assault" => Some(CounterStrategyTag::AntiBoardingAssault),
                _ => None,
            })
            .unwrap_or(baked_counter)
        } else {
            baked_counter
        };
        if let Some(rec_mut) = world
            .governance
            .combat_intel
            .get_mut(&(observer_polity.to_string(), enemy_polity.to_string()))
        {
            rec_mut.recommended_counter = counter_tag;
        }
    }

    if is_swarm {
        let root = &world.data().merged_json_root;
        let m1 = root
            .pointer("/combat/combat_formulas/intel_lab_and_sharing/swarm_act1_milestone_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(4_000) as u32;
        let m2 = root
            .pointer("/combat/combat_formulas/intel_lab_and_sharing/swarm_act2_milestone_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(7_500) as u32;
        let m3 = root
            .pointer("/combat/combat_formulas/intel_lab_and_sharing/swarm_act3_milestone_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(10_000) as u32;

        let prev_global = world.governance.void_swarm.weakness_intel_bp;
        let next_global = prev_global.saturating_add(global_gain).min(10_000);
        world.governance.void_swarm.weakness_intel_bp = next_global;
        world.governance.void_swarm.wreckage_samples_collected = world
            .governance
            .void_swarm
            .wreckage_samples_collected
            .saturating_add(samples_added);

        if prev_global < m1 && next_global >= m1 {
            notes.push("【虫群尸检突破 40%】联军分析战场生物残骸，初步锁定噬星甲壳再生腺体的高能热能烧灼弱点，各大巨企已启动抗虫热能改型研发！".into());
        } else if prev_global < m2 && next_global >= m2 {
            notes.push("【虫群弱点破译 75%】全银河科研网络破译母巢突触频段！换装高热能烧灼光束与密集近防的抗虫战舰已可对虫群造成超额致命杀伤！".into());
        } else if prev_global < m3 && next_global >= m3 {
            notes.push("【虫群弱点 100% 全面破译】生物再生甲壳与强酸孢子机制彻底暴露（热能抗虫战舰杀伤率跃升至 2.00×，酸蚀损伤减免 -30%），全人类联军吹响反攻号角！".into());
        }
    }

    if enemy_hulls_destroyed > 0 {
        let host_corp_id = world
            .corps
            .values()
            .find(|c| c.host_polity_id == observer_polity)
            .map(|c| c.id.clone());
        if let Some(cid) = host_corp_id {
            let (dom_id, mat_fam) = if enemy_profile.thm_bp >= enemy_profile.kin_bp
                && enemy_profile.thm_bp >= enemy_profile.mis_bp
            {
                (
                    "thermal_superconductors",
                    crate::v2::types::MaterialFamily::Superconductor,
                )
            } else if enemy_profile.heavy_armor_bp >= 5_500 {
                (
                    "keel_gravity_materials",
                    crate::v2::types::MaterialFamily::MetamaterialArmor,
                )
            } else {
                (
                    "heavy_naval_ordnance",
                    crate::v2::types::MaterialFamily::Superalloy,
                )
            };
            let obs_x1 = (5_400 + (enemy_profile.kin_resist_bp.max(enemy_profile.thm_resist_bp) as i64))
                .clamp(4_800, 8_600);
            let obs_x2 = (4_200 + ((enemy_profile.pd_ratio_bp as i64) / 3)).clamp(2_500, 7_500);
            let obs_scale = if enemy_profile.heavy_armor_bp >= 6_000 {
                20_000
            } else {
                12_000
            };
            let bp_hash = format!(
                "{}:{}:{}:{}",
                enemy_polity,
                enemy_profile.kin_bp / 1_000,
                enemy_profile.thm_bp / 1_000,
                enemy_profile.heavy_armor_bp / 1_000
            );
            let _ = crate::v2::corp_science::record_wreckage_science_observation(
                world, &cid, &bp_hash, dom_id, obs_x1, obs_x2, mat_fam, obs_scale,
            );
        }
    }

    notes
}

/// Monthly boost from `DeepSpaceScienceAndSurvey` lab ships & active `TradePact` intel exchange.
pub fn advance_lab_and_allied_combat_intel_month(
    world: &mut WorldV2,
    polity_id: &str,
    lab_boost_bp: u32,
) {
    if lab_boost_bp == 0 {
        return;
    }
    let is_swarm_active = matches!(
        world.governance.void_swarm.stage,
        crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
    );
    let lab_policy = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_intel_lab_month",
        &serde_json::json!({
            "swarm_active": is_swarm_active,
            "wreckage_samples_collected": world.governance.void_swarm.wreckage_samples_collected,
            "max_lab_obs_bp": 10_000,
        }),
    )
    .ok();
    let lp_u32 = |key: &str, fb: u32| -> u32 {
        lab_policy
            .as_ref()
            .and_then(|v| v.get(key))
            .and_then(serde_json::Value::as_u64)
            .map(|x| x as u32)
            .unwrap_or(fb)
    };
    if is_swarm_active {
        let swarm_passive = lp_u32("swarm_passive_gain_bp", 0);
        let eff_swarm_boost = lab_boost_bp.saturating_add(swarm_passive);
        let share_num = lp_u32("trade_pact_share_num", 0);
        let share_den = lp_u32("trade_pact_share_den", 100).max(1);
        let swarm_share_pct = world
            .data()
            .combat_formulas
            .human_wreckage_intel
            .swarm_global_share_pct;
        let key = (polity_id.to_string(), VOID_SWARM_POLITY_ID.to_string());
        let rec = world
            .governance
            .combat_intel
            .entry(key)
            .or_insert_with(|| EnemyCombatIntel {
                observer_polity: polity_id.to_string(),
                enemy_polity: VOID_SWARM_POLITY_ID.to_string(),
                recommended_counter: CounterStrategyTag::AntiBioSwarmThermalPd,
                ..Default::default()
            });
        rec.intel_depth_bp = rec.intel_depth_bp.saturating_add(eff_swarm_boost).min(10_000);
        world.governance.void_swarm.weakness_intel_bp = world
            .governance
            .void_swarm
            .weakness_intel_bp
            .saturating_add((eff_swarm_boost.saturating_mul(swarm_share_pct)) / 100)
            .min(10_000);

        if share_num > 0 {
            let shared_gain = (eff_swarm_boost.saturating_mul(share_num)) / share_den;
            if shared_gain > 0 {
                let allies: Vec<String> = world
                    .polities
                    .get(polity_id)
                    .map(|p| {
                        p.diplomacy
                            .iter()
                            .filter_map(|(aid, rel)| {
                                matches!(rel, crate::v2::types::DiplomaticState::TradePact)
                                    .then_some(aid.clone())
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for ally_id in allies {
                    let ally_rec = world
                        .governance
                        .combat_intel
                        .entry((ally_id.clone(), VOID_SWARM_POLITY_ID.to_string()))
                        .or_insert_with(|| EnemyCombatIntel {
                            observer_polity: ally_id,
                            enemy_polity: VOID_SWARM_POLITY_ID.to_string(),
                            recommended_counter: CounterStrategyTag::AntiBioSwarmThermalPd,
                            ..Default::default()
                        });
                    ally_rec.intel_depth_bp = ally_rec
                        .intel_depth_bp
                        .saturating_add(shared_gain)
                        .min(10_000);
                }
            }
        }
    } else {
        let min_samples = lp_u32("human_refinement_min_samples", 1).max(1);
        let max_depth = lp_u32("human_refinement_max_depth_bp", 10_000).min(10_000);
        let ref_gain = lp_u32("human_refinement_gain_bp", 0);
        let eff_gain = lab_boost_bp.max(ref_gain);
        // Advance analysis on any active enemy dossiers with collected wreckage
        for ((obs, _enemy), rec) in world.governance.combat_intel.iter_mut() {
            if obs == polity_id
                && rec.wreckage_samples >= min_samples
                && rec.intel_depth_bp < max_depth
            {
                rec.intel_depth_bp = rec.intel_depth_bp.saturating_add(eff_gain).min(max_depth);
            }
        }
    }
}

/// Project all enemy combat intel dossiers visible to `viewer_polity_id` (zero JS calculation!).
pub fn project_combat_intel_for_polity(
    world: &WorldV2,
    viewer_polity_id: &str,
) -> Vec<ViewEnemyCombatIntel> {
    let mut out = Vec::new();
    for ((obs, enemy), rec) in &world.governance.combat_intel {
        if obs != viewer_polity_id {
            continue;
        }
        let enemy_name = if enemy == VOID_SWARM_POLITY_ID {
            crate::v2::void_swarm::VOID_SWARM_NAME_ZH.to_string()
        } else {
            world
                .polities
                .get(enemy)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| enemy.clone())
        };
        let mods = if enemy == VOID_SWARM_POLITY_ID {
            compute_intel_volley_modifiers(world, viewer_polity_id, enemy)
        } else {
            eval_human_intel_modifiers_via_lua(world, rec)
        };
        let eff_depth = if enemy == VOID_SWARM_POLITY_ID {
            effective_swarm_weakness_intel_bp(world, viewer_polity_id)
        } else {
            rec.intel_depth_bp
        };
        out.push(ViewEnemyCombatIntel {
            enemy_polity: enemy.clone(),
            enemy_name,
            intel_depth_bp: eff_depth,
            battles_analyzed: rec.battles_analyzed,
            wreckage_samples: rec.wreckage_samples,
            observed_kinetic_bp: rec.observed_kinetic_bp,
            observed_thermal_bp: rec.observed_thermal_bp,
            observed_missile_bp: rec.observed_missile_bp,
            observed_kin_resist_bp: rec.observed_kin_resist_bp,
            observed_thm_resist_bp: rec.observed_thm_resist_bp,
            observed_pd_ratio_bp: rec.observed_pd_ratio_bp,
            recommended_counter: rec.recommended_counter.as_str().to_string(),
            recommended_counter_zh: rec.recommended_counter.label_zh().to_string(),
            is_void_swarm: enemy == VOID_SWARM_POLITY_ID,
            effective_kinetic_mult_bp: mods.kinetic_mult_bp as i64,
            effective_thermal_mult_bp: mods.thermal_mult_bp as i64,
            effective_missile_mult_bp: mods.missile_mult_bp as i64,
        });
    }
    // Sort Void Swarm first, then highest intel depth
    out.sort_by(|a, b| {
        b.is_void_swarm
            .cmp(&a.is_void_swarm)
            .then_with(|| b.intel_depth_bp.cmp(&a.intel_depth_bp))
            .then_with(|| a.enemy_polity.cmp(&b.enemy_polity))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::types::{GalaxySpec, V2RulesConfig};

    #[test]
    fn three_act_void_swarm_weakness_curve_and_inter_human_wreckage_counter_intel() {
        let mut w = new_world_v2(
            "intel_test_room".into(),
            &GalaxySpec {
                map_seed: "intel_seed_77".into(),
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

        // 1. Act 1 Ambush (0% Swarm intel): unknown alien biology shrugs off 55% of conventional kinetic fire!
        let act1 = compute_intel_volley_modifiers(&w, &pid, VOID_SWARM_POLITY_ID);
        assert_eq!(act1.kinetic_mult_bp, 4_500);
        assert_eq!(act1.thermal_mult_bp, 5_500);
        assert_eq!(act1.incoming_mitigation_bp, 10_000);

        // 2. Act 2-3 Battle Wreckage Autopsy: bloody engagements + lab analysis push Swarm weakness intel -> 100%!
        let swarm_prof = ObservedFleetProfile {
            kin_bp: 3_500,
            thm_bp: 3_000,
            mis_bp: 3_500,
            kin_resist_bp: 2_400,
            thm_resist_bp: 400,
            pd_ratio_bp: 1_200,
            heavy_armor_bp: 4_500,
        };
        let mut saw_milestone = false;
        for _ in 0..45 {
            let notes = record_battle_round_wreckage_intel(
                &mut w,
                &pid,
                VOID_SWARM_POLITY_ID,
                swarm_prof,
                4,
                2,
            );
            if !notes.is_empty() {
                saw_milestone = true;
            }
        }
        assert!(saw_milestone, "Swarm autopsy milestones must emit alerts");
        assert_eq!(effective_swarm_weakness_intel_bp(&w, &pid), 10_000);

        let act3 = compute_intel_volley_modifiers(&w, &pid, VOID_SWARM_POLITY_ID);
        assert_eq!(
            act3.thermal_mult_bp, 20_000,
            "Full Swarm bio-autopsy must unlock 2.00x Thermal cauterization weakness multiplier"
        );
        assert!(
            act3.thermal_mult_bp > act3.kinetic_mult_bp * 15 / 10,
            "Adapted Thermal sweepers ({}) must massively outperform Kinetic guns ({}) vs Swarm",
            act3.thermal_mult_bp,
            act3.kinetic_mult_bp
        );
        assert_eq!(act3.incoming_mitigation_bp, 7_000);

        // 3. Inter-Human Spear-vs-Shield Wreckage Intel: fighting a Kinetic-heavy + high-kinetic-resist rival
        //    collects wreckage samples and unlocks AntiKineticHeavy counter + Thermal/Missile weakness targeting!
        let rival_prof = ObservedFleetProfile {
            kin_bp: 7_200,
            thm_bp: 1_500,
            mis_bp: 1_300,
            kin_resist_bp: 4_200,
            thm_resist_bp: 900,
            pd_ratio_bp: 900,
            heavy_armor_bp: 6_500,
        };
        for _ in 0..10 {
            record_battle_round_wreckage_intel(&mut w, &pid, "empire_1", rival_prof, 2, 1);
        }
        let rec = &w.governance.combat_intel[&(pid.clone(), "empire_1".to_string())];
        assert_eq!(rec.recommended_counter, CounterStrategyTag::AntiKineticHeavy);
        assert!(rec.wreckage_samples >= 50 && rec.intel_depth_bp >= 5_000);
        let h_mods = compute_intel_volley_modifiers(&w, &pid, "empire_1");
        assert!(
            h_mods.thermal_mult_bp > 11_000 && h_mods.missile_mult_bp > 11_500,
            "Wreckage intel on high-kinetic-resist low-PD rival must grant Thermal ({}) & Missile ({}) targeting bonus",
            h_mods.thermal_mult_bp,
            h_mods.missile_mult_bp
        );
        assert!(h_mods.incoming_mitigation_bp < 9_500);
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn combat_formulas_json_and_baked_lut_override_changes_swarm_and_human_modifiers() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = new_world_v2(
            "intel_lut_override_room".into(),
            &GalaxySpec {
                map_seed: "intel_lut_override_seed".into(),
                system_count: 32,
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
        let enemy_pid = if pid == "empire_1" {
            "empire_0".to_string()
        } else {
            "empire_1".to_string()
        };

        // Max Swarm autopsy intel & max inter-human wreckage intel against kinetic-heavy enemy
        w.governance.void_swarm.weakness_intel_bp = 10_000;
        w.governance.combat_intel.insert(
            (pid.clone(), enemy_pid.clone()),
            EnemyCombatIntel {
                observer_polity: pid.clone(),
                enemy_polity: enemy_pid.clone(),
                intel_depth_bp: 10_000,
                battles_analyzed: 10,
                wreckage_samples: 30,
                observed_kin_resist_bp: 4_500,
                observed_thm_resist_bp: 500,
                observed_pd_ratio_bp: 2_500,
                ..Default::default()
            },
        );

        let base_swarm = compute_intel_volley_modifiers(&w, &pid, VOID_SWARM_POLITY_ID);
        assert_eq!(base_swarm.thermal_mult_bp, 20_000);
        let base_human = compute_intel_volley_modifiers(&w, &pid, &enemy_pid);
        assert_eq!(base_human.thermal_mult_bp, 12_200);

        // Mutate `/combat/combat_formulas/swarm_autopsy_curve/thermal_max_bp` (20_000 -> 16_000)
        // and `/combat/combat_formulas/human_wreckage_intel/asymmetry_primary_bonus_bp` (2_200 -> 2_600),
        // re-bake LUTs from Lua (`daily_curves.lua`), bind to WorldV2, and verify live change!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-combat-formula-override", custom.bundle_hash);
        custom.combat_formulas.swarm_autopsy_curve.thermal_max_bp = 16_000;
        custom
            .combat_formulas
            .human_wreckage_intel
            .asymmetry_primary_bonus_bp = 2_600;
        *custom
            .merged_json_root
            .pointer_mut("/combat/combat_formulas/swarm_autopsy_curve/thermal_max_bp")
            .expect("thermal_max_bp pointer must exist") = serde_json::json!(16_000);
        *custom
            .merged_json_root
            .pointer_mut("/combat/combat_formulas/human_wreckage_intel/asymmetry_primary_bonus_bp")
            .expect("asymmetry_primary_bonus_bp pointer must exist") = serde_json::json!(2_600);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let mod_swarm = compute_intel_volley_modifiers(&w, &pid, VOID_SWARM_POLITY_ID);
        assert_eq!(
            mod_swarm.thermal_mult_bp, 16_000,
            "Baked Lua LUT must reflect overridden swarm_autopsy_curve.thermal_max_bp"
        );
        let mod_human = compute_intel_volley_modifiers(&w, &pid, &enemy_pid);
        assert_eq!(
            mod_human.thermal_mult_bp, 12_600,
            "Inter-human modifiers must reflect overridden human_wreckage_intel.asymmetry_primary_bonus_bp"
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn combat_rules_lua_hot_reload_drives_bio_excision_and_counter_classification() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = new_world_v2(
            "intel_lua_override_room".into(),
            &GalaxySpec {
                map_seed: "intel_lua_override_seed".into(),
                system_count: 32,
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

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-combat-rules-lua-override", custom.bundle_hash);
        let script_src = custom
            .lua_sources
            .get_mut("combat/combat_rules.lua")
            .expect("combat/combat_rules.lua must exist in bundle");
        *script_src = script_src
            .replace(
                "function M.compute_bio_excision_gain(ctx)",
                "function M.compute_bio_excision_gain(ctx)\n  if true then return { gain_bp = 1925, global_step_bp = 888 } end",
            )
            .replace(
                "function M.classify_counter_strategy(ctx)",
                "function M.classify_counter_strategy(ctx)\n  if not ctx.is_void_swarm then return { tag = \"anti_thermal_beam\" } end",
            );
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let (gain_bp, _) =
            record_bio_excision_sample(&mut w, &pid, crate::v2::types::HullClass::Battleship);
        assert_eq!(
            gain_bp, 1_925,
            "record_bio_excision_sample must evaluate live hot-reloaded combat_rules.lua::compute_bio_excision_gain"
        );

        let rival_id = "empire_99";
        record_battle_round_wreckage_intel(
            &mut w,
            &pid,
            rival_id,
            ObservedFleetProfile {
                kin_bp: 9_000,
                thm_bp: 500,
                mis_bp: 500,
                kin_resist_bp: 4_000,
                thm_resist_bp: 1_000,
                pd_ratio_bp: 1_000,
                heavy_armor_bp: 5_000,
            },
            2,
            0,
        );
        let rec = &w.governance.combat_intel[&(pid, rival_id.to_string())];
        assert_eq!(
            rec.recommended_counter,
            CounterStrategyTag::AntiThermalBeam,
            "record_battle_round_wreckage_intel must evaluate live hot-reloaded combat_rules.lua::classify_counter_strategy"
        );
    }
}
