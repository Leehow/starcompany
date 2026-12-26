//! Sandboxed, Hot-Reloadable Lua 5.4 Host for StarCompany V2 Rules, AI Weights & Monthly Events.
//!
//! Strict determinism & security contract:
//! - Evaluated ONLY on game bootstrap, monthly 1st boundaries, or explicit hot-reload
//!   (STRICTLY ZERO Lua calls inside daily ticks!).
//! - Disables `os`, `io`, `debug`, `dofile`, `loadfile`, `package`, `math.random`, `math.randomseed`.
//! - Installs deterministic `spairs` helper so table iteration is 100% platform-independent.

use std::fs;
use std::path::Path;

use mlua::{Function, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value};
use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::types::V2RulesConfig;
use serde::{Deserialize, Serialize};

use crate::ScriptHostError;

const SPAIRS_LUA: &str = r#"
function spairs(t)
  local keys = {}
  local n = 0
  for k in next, t do
    n = n + 1
    keys[n] = k
  end
  table.sort(keys, function(a, b)
    local ta, tb = type(a), type(b)
    if ta ~= tb then
      return ta < tb
    end
    if ta == "number" or ta == "string" then
      return a < b
    end
    return tostring(a) < tostring(b)
  end)
  local i = 0
  return function()
    i = i + 1
    local k = keys[i]
    if k ~= nil then
      return k, t[k]
    end
  end
end
"#;

/// Monthly read-only context passed into `scripts/events/v2_events.lua`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct V2EventEvalCtx {
    pub month: u32,
    pub month_roll: u32,
    pub system_count: u32,
    pub operational_planets: u32,
    pub governor_count: u32,
    pub noble_house_count: u32,
    pub corp_shipyard_bays: u32,
}

/// Dual-perspective monthly narrative event emitted by `scripts/events/v2_events.lua`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2NarrativeEvent {
    pub id: String,
    pub title: String,
    pub category: String,
    pub lord_brief: String,
    pub corp_brief: String,
    pub effect_tag: String,
    pub market_resource: String,
    pub supply_bonus_bp: i32,
}

/// Convenience wrapper creating an isolated sandboxed V2 Lua VM and loading `v2_rules.lua` + `v2_ai.lua`.
pub fn load_v2_rules_from_dir(
    scripts_dir: &Path,
) -> Result<(V2RulesConfig, V2AiWeights), ScriptHostError> {
    let lua = create_sandboxed_v2_lua()?;
    load_v2_rules(&lua, scripts_dir)
}

/// Create a fresh sandboxed Lua 5.4 VM configured for StarCompany V2 scripts.
pub fn create_sandboxed_v2_lua() -> Result<Lua, ScriptHostError> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    let lua = Lua::new_with(libs, LuaOptions::default())
        .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    install_v2_sandbox(&lua)?;
    Ok(lua)
}

/// Harden an existing `mlua::Lua` VM by disabling non-deterministic / unsafe libraries
/// (`os`, `io`, `debug`, `dofile`, `loadfile`, `package`, `math.random`, `math.randomseed`)
/// and installing the deterministic `spairs` global helper.
pub fn install_v2_sandbox(lua: &Lua) -> Result<(), ScriptHostError> {
    let globals = lua.globals();
    for banned in ["os", "io", "debug", "dofile", "loadfile", "package"] {
        globals
            .set(banned, Value::Nil)
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    }

    if let Ok(Value::Table(math_tbl)) = globals.get::<Value>("math") {
        for banned_math in ["random", "randomseed"] {
            math_tbl
                .set(banned_math, Value::Nil)
                .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
        }
    }

    lua.load(SPAIRS_LUA)
        .set_name("@v2_sandbox_spairs.lua")
        .exec()
        .map_err(|e| ScriptHostError::Lua(e.to_string()))?;

    Ok(())
}

fn read_opt_i64(tbl: &Table, key: &str, default: i64) -> Result<i64, ScriptHostError> {
    match tbl
        .get::<Value>(key)
        .map_err(|e| ScriptHostError::Lua(format!("读取 Lua 键 `{key}` 失败: {e}")))?
    {
        Value::Nil => Ok(default),
        Value::Integer(v) => Ok(v),
        Value::Number(n) if n.is_finite() => Ok(n.round() as i64),
        other => Err(ScriptHostError::Lua(format!(
            "Lua 键 `{key}` 应为整数，实际类型: {}",
            other.type_name()
        ))),
    }
}

fn read_opt_bool(tbl: &Table, key: &str, default: bool) -> Result<bool, ScriptHostError> {
    match tbl
        .get::<Value>(key)
        .map_err(|e| ScriptHostError::Lua(format!("读取 Lua 键 `{key}` 失败: {e}")))?
    {
        Value::Nil => Ok(default),
        Value::Boolean(b) => Ok(b),
        Value::Integer(v) => Ok(v != 0),
        other => Err(ScriptHostError::Lua(format!(
            "Lua 键 `{key}` 应为布尔值或 0/1，实际类型: {}",
            other.type_name()
        ))),
    }
}

fn read_i64_array<const N: usize>(
    tbl: &Table,
    key: &str,
    defaults: [i64; N],
) -> Result<[i64; N], ScriptHostError> {
    match tbl
        .get::<Value>(key)
        .map_err(|e| ScriptHostError::Lua(format!("读取 Lua 数组 `{key}` 失败: {e}")))?
    {
        Value::Nil => Ok(defaults),
        Value::Table(arr) => {
            let mut out = defaults;
            for i in 0..N {
                let idx = (i + 1) as i64;
                let val = arr.get::<Value>(idx).map_err(|e| {
                    ScriptHostError::Lua(format!("读取 Lua 数组 `{key}[{idx}]` 失败: {e}"))
                })?;
                out[i] = match val {
                    Value::Integer(v) => v,
                    Value::Number(n) if n.is_finite() => n.round() as i64,
                    other => {
                        return Err(ScriptHostError::Lua(format!(
                            "Lua 数组 `{key}[{idx}]` 应为整数，实际类型: {}",
                            other.type_name()
                        )));
                    }
                };
            }
            Ok(out)
        }
        other => Err(ScriptHostError::Lua(format!(
            "Lua 键 `{key}` 应为长度 {N} 的整数表，实际类型: {}",
            other.type_name()
        ))),
    }
}

fn parse_v2_rules_table(tbl: &Table) -> Result<V2RulesConfig, ScriptHostError> {
    let def = V2RulesConfig::default();

    let poll_rates_i64 = read_i64_array(
        tbl,
        "poll_tax_rates_bp",
        def.poll_tax_rates_bp.map(|v| v as i64),
    )?;
    let mut poll_tax_rates_bp = [0u16; 5];
    for i in 0..5 {
        if !(0..=6_000).contains(&poll_rates_i64[i]) {
            return Err(ScriptHostError::Lua(format!(
                "poll_tax_rates_bp[{}] 超出允许范围 0..=6000: {}",
                i + 1,
                poll_rates_i64[i]
            )));
        }
        poll_tax_rates_bp[i] = poll_rates_i64[i] as u16;
    }

    let poll_hap_i64 = read_i64_array(
        tbl,
        "poll_tax_happiness_bp",
        def.poll_tax_happiness_bp.map(|v| v as i64),
    )?;
    let mut poll_tax_happiness_bp = [0i32; 5];
    for i in 0..5 {
        poll_tax_happiness_bp[i] = poll_hap_i64[i].clamp(-5_000, 5_000) as i32;
    }

    let imp_i64 = read_i64_array(
        tbl,
        "tariff_import_bp",
        def.tariff_import_bp.map(|v| v as i64),
    )?;
    let mut tariff_import_bp = [0i32; 3];
    for i in 0..3 {
        tariff_import_bp[i] = imp_i64[i].clamp(-5_000, 8_000) as i32;
    }

    let exp_i64 = read_i64_array(
        tbl,
        "tariff_export_bp",
        def.tariff_export_bp.map(|v| v as i64),
    )?;
    let mut tariff_export_bp = [0i32; 3];
    for i in 0..3 {
        tariff_export_bp[i] = exp_i64[i].clamp(-5_000, 8_000) as i32;
    }

    let rd_deduction_cap_bp = read_opt_i64(tbl, "rd_deduction_cap_bp", def.rd_deduction_cap_bp as i64)?
        .clamp(0, 10_000) as u16;
    let amt_state_rev_bp = read_opt_i64(tbl, "amt_state_rev_bp", def.amt_state_rev_bp as i64)?
        .clamp(0, 2_500) as u16;

    let noble_handover_min_months = read_opt_i64(
        tbl,
        "noble_handover_min_months",
        def.noble_handover_min_months as i64,
    )?
    .clamp(6, 120) as u32;
    let noble_handover_max_months = read_opt_i64(
        tbl,
        "noble_handover_max_months",
        def.noble_handover_max_months as i64,
    )?
    .max(noble_handover_min_months as i64)
    .min(180) as u32;
    let noble_loyalty_decay_bp = read_opt_i64(
        tbl,
        "noble_loyalty_decay_bp",
        def.noble_loyalty_decay_bp as i64,
    )?
    .clamp(2_000, 10_000) as u16;

    let gov_term_months =
        read_opt_i64(tbl, "gov_term_months", def.gov_term_months as i64)?.clamp(6, 120) as u32;
    let gov_olson_h0 = read_opt_i64(tbl, "gov_olson_h0", def.gov_olson_h0)?.clamp(1, 120);
    let gov_purge_recovery_bp = read_opt_i64(
        tbl,
        "gov_purge_recovery_bp",
        def.gov_purge_recovery_bp as i64,
    )?
    .clamp(0, 9_000) as u16;

    let max_monthly_draft_bp = read_opt_i64(
        tbl,
        "max_monthly_draft_bp",
        def.max_monthly_draft_bp as i64,
    )?
    .clamp(10, 2_000) as u16;

    let trade_gate_floor_bp = read_opt_i64(
        tbl,
        "trade_gate_floor_bp",
        def.trade_gate_floor_bp as i64,
    )?
    .clamp(1_000, 10_000) as u32;
    let trade_gate_ceil_bp = read_opt_i64(
        tbl,
        "trade_gate_ceil_bp",
        def.trade_gate_ceil_bp as i64,
    )?
    .max((trade_gate_floor_bp + 500) as i64)
    .min(50_000) as u32;

    let shipping_cost_per_hop_milli = read_opt_i64(
        tbl,
        "shipping_cost_per_hop_milli",
        def.shipping_cost_per_hop_milli,
    )?
    .clamp(0, 50_000);
    let direct_domain_base_limit = read_opt_i64(
        tbl,
        "direct_domain_base_limit",
        def.direct_domain_base_limit as i64,
    )?
    .clamp(1, 6) as u16;
    let over_domain_tax_pen_bp = read_opt_i64(
        tbl,
        "over_domain_tax_pen_bp",
        def.over_domain_tax_pen_bp as i64,
    )?
    .clamp(500, 6_000) as i32;
    let over_domain_admin_mult_bp = read_opt_i64(
        tbl,
        "over_domain_admin_mult_bp",
        def.over_domain_admin_mult_bp as i64,
    )?
    .clamp(0, 30_000) as i32;

    let policy_fatigue_pp_weight_bp = read_opt_i64(
        tbl,
        "policy_fatigue_pp_weight_bp",
        def.policy_fatigue_pp_weight_bp,
    )?
    .clamp(0, 10_000);
    let policy_fatigue_shortage_bp = read_opt_i64(
        tbl,
        "policy_fatigue_shortage_bp",
        def.policy_fatigue_shortage_bp,
    )?
    .clamp(0, 2_000);
    let policy_fatigue_casualty_weight_bp = read_opt_i64(
        tbl,
        "policy_fatigue_casualty_weight_bp",
        def.policy_fatigue_casualty_weight_bp,
    )?
    .clamp(0, 50_000);
    let policy_fatigue_war_amp_bp = read_opt_i64(
        tbl,
        "policy_fatigue_war_amp_bp",
        def.policy_fatigue_war_amp_bp,
    )?
    .clamp(0, 10_000);
    let policy_fatigue_recovery_bp = read_opt_i64(
        tbl,
        "policy_fatigue_recovery_bp",
        def.policy_fatigue_recovery_bp,
    )?
    .clamp(10, 3_000);
    let policy_unrest_threshold_bp = read_opt_i64(
        tbl,
        "policy_unrest_threshold_bp",
        def.policy_unrest_threshold_bp,
    )?
    .clamp(500, 9_500);
    let policy_unrest_cooldown_months = read_opt_i64(
        tbl,
        "policy_unrest_cooldown_months",
        def.policy_unrest_cooldown_months as i64,
    )?
    .clamp(1, 24) as u32;
    let policy_birth_workforce_lag_months = read_opt_i64(
        tbl,
        "policy_birth_workforce_lag_months",
        def.policy_birth_workforce_lag_months as i64,
    )?
    .clamp(1, 120) as u32;
    let policy_fatigue_birth_penalty_bp = read_opt_i64(
        tbl,
        "policy_fatigue_birth_penalty_bp",
        def.policy_fatigue_birth_penalty_bp,
    )?
    .clamp(0, 10_000);
    let war_support_daily_gain_cap_bp = read_opt_i64(
        tbl,
        "war_support_daily_gain_cap_bp",
        def.war_support_daily_gain_cap_bp,
    )?
    .clamp(1, 200);
    let war_support_daily_decay_cap_bp = read_opt_i64(
        tbl,
        "war_support_daily_decay_cap_bp",
        def.war_support_daily_decay_cap_bp,
    )?
    .clamp(1, 200);
    let war_support_casualty_drag_bp = read_opt_i64(
        tbl,
        "war_support_casualty_drag_bp",
        def.war_support_casualty_drag_bp,
    )?
    .clamp(0, 30_000);
    let war_goal_switch_annex_shock_bp = read_opt_i64(
        tbl,
        "war_goal_switch_annex_shock_bp",
        def.war_goal_switch_annex_shock_bp,
    )?
    .clamp(0, 6_000);
    let war_goal_switch_vassalize_shock_bp = read_opt_i64(
        tbl,
        "war_goal_switch_vassalize_shock_bp",
        def.war_goal_switch_vassalize_shock_bp,
    )?
    .clamp(0, 6_000);

    let regional_yard_max_boost_bp = read_opt_i64(
        tbl,
        "regional_yard_max_boost_bp",
        def.regional_yard_max_boost_bp,
    )?
    .clamp(10_500, 24_000);
    let pact_join_grievance_bp = read_opt_i64(
        tbl,
        "pact_join_grievance_bp",
        def.pact_join_grievance_bp as i64,
    )?
    .clamp(2_000, 9_500) as u16;
    let void_swarm_wave_cooldown_days = read_opt_i64(
        tbl,
        "void_swarm_wave_cooldown_days",
        def.void_swarm_wave_cooldown_days as i64,
    )?
    .clamp(15, 720) as u32;
    let void_swarm_scale_cap_bp = read_opt_i64(
        tbl,
        "void_swarm_scale_cap_bp",
        def.void_swarm_scale_cap_bp as i64,
    )?
    .clamp(2_000, 12_000) as u32;
    let rolling_milestone_capital_enabled = read_opt_bool(
        tbl,
        "rolling_milestone_capital_enabled",
        def.rolling_milestone_capital_enabled,
    )?;
    let rd_generalist_ceiling_bp = read_opt_i64(
        tbl,
        "rd_generalist_ceiling_bp",
        def.rd_generalist_ceiling_bp,
    )?
    .clamp(10_500, 13_000);
    let rd_specialist_ceiling_bp = read_opt_i64(
        tbl,
        "rd_specialist_ceiling_bp",
        def.rd_specialist_ceiling_bp,
    )?
    .max(rd_generalist_ceiling_bp + 500)
    .min(15_000);
    let raw_gen_lines = read_i64_array(
        tbl,
        "rd_gen_metric_thresholds_bp",
        def.rd_gen_metric_thresholds_bp,
    )?;
    let mut rd_gen_metric_thresholds_bp = [0i64; 5];
    let mut prev_line = 10_100i64;
    for i in 0..5 {
        let clamped = raw_gen_lines[i].max(prev_line + 150).min(14_900);
        rd_gen_metric_thresholds_bp[i] = clamped;
        prev_line = clamped;
    }

    let ship_build_time_scale_bp = read_opt_i64(
        tbl,
        "ship_build_time_scale_bp",
        def.ship_build_time_scale_bp as i64,
    )?
    .clamp(500, 30_000) as u32;
    let require_ground_invasion_for_operational_planets = read_opt_bool(
        tbl,
        "require_ground_invasion_for_operational_planets",
        def.require_ground_invasion_for_operational_planets,
    )?;
    let crisis_mode = match tbl
        .get::<Value>("crisis_mode")
        .map_err(|e| ScriptHostError::Lua(format!("读取 Lua 键 `crisis_mode` 失败: {e}")))?
    {
        Value::Nil => def.crisis_mode.clone(),
        Value::String(s) => s
            .to_str()
            .map_err(|e| ScriptHostError::Lua(format!("crisis_mode 字符串无效: {e}")))?
            .to_string(),
        other => {
            return Err(ScriptHostError::Lua(format!(
                "Lua 键 `crisis_mode` 应为字符串，实际类型: {}",
                other.type_name()
            )));
        }
    };
    let max_crisis_half_slots = read_opt_i64(
        tbl,
        "max_crisis_half_slots",
        def.max_crisis_half_slots as i64,
    )?
    .clamp(2, 12) as u8;
    let wild_expedition_start_month = read_opt_i64(
        tbl,
        "wild_expedition_start_month",
        def.wild_expedition_start_month as i64,
    )?
    .clamp(36, 600) as u32;

    Ok(V2RulesConfig {
        procurement_horizon_days: read_opt_i64(tbl,"procurement_horizon_days",def.procurement_horizon_days as i64)?.clamp(1,3600) as u32,
        merchant_capacity: read_opt_i64(tbl, "merchant_capacity", def.merchant_capacity)?.clamp(0,1000000),
        yard_pay_share_bp: read_opt_i64(tbl, "yard_pay_share_bp", def.yard_pay_share_bp)?.clamp(0,10000),
        bond_months: read_opt_i64(tbl, "bond_months", def.bond_months as i64)?.clamp(1,360) as u32,
        bond_coupon_bp: read_opt_i64(tbl, "bond_coupon_bp", def.bond_coupon_bp)?.clamp(0,1000),
        poll_tax_rates_bp,
        poll_tax_happiness_bp,
        tariff_import_bp,
        tariff_export_bp,
        rd_deduction_cap_bp,
        amt_state_rev_bp,
        noble_handover_min_months,
        noble_handover_max_months,
        noble_loyalty_decay_bp,
        gov_term_months,
        gov_olson_h0,
        gov_purge_recovery_bp,
        max_monthly_draft_bp,
        trade_gate_floor_bp,
        trade_gate_ceil_bp,
        shipping_cost_per_hop_milli,
        direct_domain_base_limit,
        over_domain_tax_pen_bp,
        over_domain_admin_mult_bp,
        policy_fatigue_pp_weight_bp,
        policy_fatigue_shortage_bp,
        policy_fatigue_casualty_weight_bp,
        policy_fatigue_war_amp_bp,
        policy_fatigue_recovery_bp,
        policy_unrest_threshold_bp,
        policy_unrest_cooldown_months,
        policy_birth_workforce_lag_months,
        policy_fatigue_birth_penalty_bp,
        war_support_daily_gain_cap_bp,
        war_support_daily_decay_cap_bp,
        war_support_casualty_drag_bp,
        war_goal_switch_annex_shock_bp,
        war_goal_switch_vassalize_shock_bp,
        regional_yard_max_boost_bp,
        pact_join_grievance_bp,
        void_swarm_wave_cooldown_days,
        void_swarm_scale_cap_bp,
        rolling_milestone_capital_enabled,
        rd_generalist_ceiling_bp,
        rd_specialist_ceiling_bp,
        rd_gen_metric_thresholds_bp,
        ship_build_time_scale_bp,
        require_ground_invasion_for_operational_planets,
        crisis_mode,
        max_crisis_half_slots,
        wild_expedition_start_month,
        lua_revision: def.lua_revision,
    })
}

fn parse_v2_ai_table(tbl: &Table) -> Result<V2AiWeights, ScriptHostError> {
    let def = V2AiWeights::default();
    Ok(V2AiWeights {
        corp_rfq_markup_bp: read_opt_i64(tbl, "corp_rfq_markup_bp", def.corp_rfq_markup_bp as i64)?
            .clamp(10_000, 25_000) as u32,
        corp_restock_cash_bp: read_opt_i64(
            tbl,
            "corp_restock_cash_bp",
            def.corp_restock_cash_bp as i64,
        )?
        .clamp(0, 8_000) as u32,
        corp_expand_cash_milli: read_opt_i64(
            tbl,
            "corp_expand_cash_milli",
            def.corp_expand_cash_milli,
        )?
        .max(0),
        lord_ships_per_system_bp: read_opt_i64(
            tbl,
            "lord_ships_per_system_bp",
            def.lord_ships_per_system_bp as i64,
        )?
        .clamp(2_000, 50_000) as u32,
        lord_treasury_floor_milli: read_opt_i64(
            tbl,
            "lord_treasury_floor_milli",
            def.lord_treasury_floor_milli,
        )?
        .max(0),
        lord_enfeoff_min_hops: read_opt_i64(
            tbl,
            "lord_enfeoff_min_hops",
            def.lord_enfeoff_min_hops as i64,
        )?
        .clamp(1, 10) as u32,
        lord_gov_min_hops: read_opt_i64(tbl, "lord_gov_min_hops", def.lord_gov_min_hops as i64)?
            .clamp(1, 10) as u32,
        lord_aggression_bp: read_opt_i64(tbl, "lord_aggression_bp", def.lord_aggression_bp as i64)?
            .clamp(2_000, 30_000) as u32,
        war_strength_ratio_bp: read_opt_i64(
            tbl,
            "war_strength_ratio_bp",
            def.war_strength_ratio_bp as i64,
        )?
        .clamp(8_000, 30_000) as u32,
        rival_aggression_bp: read_opt_i64(
            tbl,
            "rival_aggression_bp",
            def.rival_aggression_bp as i64,
        )?
        .clamp(2_000, 30_000) as u32,
        rival_expansion_bp: read_opt_i64(tbl, "rival_expansion_bp", def.rival_expansion_bp as i64)?
            .clamp(2_000, 30_000) as u32,
        tariff_protect_ratio_bp: read_opt_i64(
            tbl,
            "tariff_protect_ratio_bp",
            def.tariff_protect_ratio_bp as i64,
        )?
        .clamp(4_000, 12_000) as u32,
        ai_draft_utilization_bp: read_opt_i64(
            tbl,
            "ai_draft_utilization_bp",
            def.ai_draft_utilization_bp as i64,
        )?
        .clamp(0, 10_000) as u32,
        corp_rd_pause_cash_milli: read_opt_i64(
            tbl,
            "corp_rd_pause_cash_milli",
            def.corp_rd_pause_cash_milli,
        )?
        .max(0),
        corp_rd_full_cash_milli: read_opt_i64(
            tbl,
            "corp_rd_full_cash_milli",
            def.corp_rd_full_cash_milli,
        )?
        .max(100_000),
        gov_vs_fief_bias_bp: read_opt_i64(
            tbl,
            "gov_vs_fief_bias_bp",
            def.gov_vs_fief_bias_bp,
        )?
        .clamp(-5_000, 10_000),
    })
}

/// Harden the Lua VM (`spairs` + ban `os`/`io`/`debug`/`math.random`) and parse
/// `scripts/rules/v2_rules.lua` + `scripts/ai/v2_ai.lua` into validated Rust structs.
///
/// Safe to invoke repeatedly for zero-restart live hot-reloading!
pub fn load_v2_rules(
    lua: &Lua,
    scripts_dir: &Path,
) -> Result<(V2RulesConfig, V2AiWeights), ScriptHostError> {
    if !scripts_dir.is_dir() {
        return Err(ScriptHostError::MissingDir(
            scripts_dir.display().to_string(),
        ));
    }

    install_v2_sandbox(lua)?;

    let rules_path = scripts_dir.join("rules").join("v2_rules.lua");
    let rules_code = fs::read_to_string(&rules_path).map_err(|source| ScriptHostError::Io {
        path: rules_path.display().to_string(),
        source,
    })?;
    let rules_tbl: Table = lua
        .load(&rules_code)
        .set_name("@rules/v2_rules.lua")
        .eval()
        .map_err(|e| ScriptHostError::Lua(format!("解析 v2_rules.lua 失败: {e}")))?;
    let rules_cfg = parse_v2_rules_table(&rules_tbl)?;

    let ai_path = scripts_dir.join("ai").join("v2_ai.lua");
    let ai_code = fs::read_to_string(&ai_path).map_err(|source| ScriptHostError::Io {
        path: ai_path.display().to_string(),
        source,
    })?;
    let ai_tbl: Table = lua
        .load(&ai_code)
        .set_name("@ai/v2_ai.lua")
        .eval()
        .map_err(|e| ScriptHostError::Lua(format!("解析 v2_ai.lua 失败: {e}")))?;
    let ai_weights = parse_v2_ai_table(&ai_tbl)?;

    Ok((rules_cfg, ai_weights))
}

/// Evaluate dual-player monthly narrative events from `scripts/events/v2_events.lua`
/// using deterministic `spairs` (invoked strictly at monthly boundaries, NEVER inside daily ticks!).
pub fn evaluate_v2_month_events(
    lua: &Lua,
    scripts_dir: &Path,
    ctx: &V2EventEvalCtx,
) -> Result<Vec<V2NarrativeEvent>, ScriptHostError> {
    install_v2_sandbox(lua)?;

    let evt_path = scripts_dir.join("events").join("v2_events.lua");
    let evt_code = fs::read_to_string(&evt_path).map_err(|source| ScriptHostError::Io {
        path: evt_path.display().to_string(),
        source,
    })?;
    let module: Table = lua
        .load(&evt_code)
        .set_name("@events/v2_events.lua")
        .eval()
        .map_err(|e| ScriptHostError::Lua(format!("加载 v2_events.lua 失败: {e}")))?;
    let eval_fn: Function = module
        .get("evaluate_month")
        .map_err(|e| ScriptHostError::Lua(format!("v2_events.lua 缺少 evaluate_month: {e}")))?;

    let lua_ctx = lua
        .to_value(ctx)
        .map_err(|e| ScriptHostError::Lua(format!("序列化事件上下文失败: {e}")))?;
    let raw: Table = eval_fn
        .call(lua_ctx)
        .map_err(|e| ScriptHostError::Lua(format!("执行 v2_events.evaluate_month 失败: {e}")))?;
    let mut events = Vec::new();
    for item in raw.sequence_values::<Value>() {
        let val = item
            .map_err(|e| ScriptHostError::Lua(format!("遍历 V2 月度事件表失败: {e}")))?;
        let evt: V2NarrativeEvent = lua
            .from_value(val)
            .map_err(|e| ScriptHostError::Lua(format!("反序列化 V2 月度事件失败: {e}")))?;
        events.push(evt);
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_scripts_dir() -> PathBuf {
        std::env::var_os("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
            .join("../../scripts")
    }

    #[test]
    fn load_v2_rules_parses_workspace_scripts_and_enforces_sandbox() {
        let lua = create_sandboxed_v2_lua().unwrap();
        let (rules, ai) = load_v2_rules(&lua, &workspace_scripts_dir()).unwrap();

        assert_eq!(rules.poll_tax_rates_bp, [600, 1000, 1500, 2200, 3000]);
        assert_eq!(rules.tariff_import_bp, [-1000, 1000, 3000]);
        assert_eq!(rules.tariff_export_bp, [-500, 1000, 3000]);
        assert_eq!(rules.gov_olson_h0, 18);
        assert_eq!(rules.max_monthly_draft_bp, 150);
        assert_eq!(rules.policy_fatigue_pp_weight_bp, 2800);
        assert_eq!(rules.policy_birth_workforce_lag_months, 18);
        assert_eq!(rules.war_goal_switch_annex_shock_bp, 1800);
        assert_eq!(ai.corp_rfq_markup_bp, 12_200);
        assert_eq!(ai.war_strength_ratio_bp, 13_500);

        // Verify sandbox bans os/io/debug/math.random!
        let banned_check: bool = lua
            .load("return os == nil and io == nil and debug == nil and math.random == nil and math.randomseed == nil")
            .eval()
            .unwrap();
        assert!(banned_check);

        // Verify deterministic `spairs` ordering!
        let ordered: Vec<String> = lua
            .load(
                r#"
                local t = { zeta = 1, alpha = 2, mid = 3 }
                local out = {}
                for k, _ in spairs(t) do
                  out[#out + 1] = k
                end
                return out
                "#,
            )
            .eval()
            .unwrap();
        assert_eq!(ordered, vec!["alpha", "mid", "zeta"]);
    }

    #[test]
    fn hot_reload_immediately_updates_v2_rules_and_ai_weights() {
        let base = std::env::temp_dir().join(format!("sc_v2_hotreload_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("rules")).unwrap();
        fs::create_dir_all(base.join("ai")).unwrap();

        fs::write(
            base.join("rules/v2_rules.lua"),
            "return { max_monthly_draft_bp = 180, shipping_cost_per_hop_milli = 250 }",
        )
        .unwrap();
        fs::write(
            base.join("ai/v2_ai.lua"),
            "return { corp_rfq_markup_bp = 14000, rival_aggression_bp = 15000 }",
        )
        .unwrap();

        let lua = create_sandboxed_v2_lua().unwrap();
        let (r1, a1) = load_v2_rules(&lua, &base).unwrap();
        assert_eq!(r1.max_monthly_draft_bp, 180);
        assert_eq!(r1.shipping_cost_per_hop_milli, 250);
        assert_eq!(a1.corp_rfq_markup_bp, 14_000);
        assert_eq!(a1.rival_aggression_bp, 15_000);

        // Hot-edit on disk and reload on the same VM!
        fs::write(
            base.join("rules/v2_rules.lua"),
            "return { max_monthly_draft_bp = 120, gov_olson_h0 = 24, policy_birth_workforce_lag_months = 24, war_goal_switch_annex_shock_bp = 2100 }",
        )
        .unwrap();
        let (r2, _) = load_v2_rules(&lua, &base).unwrap();
        assert_eq!(r2.max_monthly_draft_bp, 120);
        assert_eq!(r2.gov_olson_h0, 24);
        assert_eq!(r2.policy_birth_workforce_lag_months, 24);
        assert_eq!(r2.war_goal_switch_annex_shock_bp, 2100);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn evaluate_v2_month_events_deterministic_with_spairs() {
        let lua = create_sandboxed_v2_lua().unwrap();
        let ctx = V2EventEvalCtx {
            month: 12,
            month_roll: 250,
            system_count: 48,
            operational_planets: 3,
            governor_count: 1,
            noble_house_count: 1,
            corp_shipyard_bays: 2,
        };
        let evts1 = evaluate_v2_month_events(&lua, &workspace_scripts_dir(), &ctx).unwrap();
        let evts2 = evaluate_v2_month_events(&lua, &workspace_scripts_dir(), &ctx).unwrap();
        assert_eq!(evts1, evts2);
        assert_eq!(evts1.len(), 1);
        assert_eq!(evts1[0].id, "evt_01_frontier_ore_strike");

        // High roll triggers no event and must deserialize empty Lua `{}` cleanly!
        let quiet_ctx = V2EventEvalCtx {
            month_roll: 9_999,
            ..ctx
        };
        let empty = evaluate_v2_month_events(&lua, &workspace_scripts_dir(), &quiet_ctx).unwrap();
        assert!(empty.is_empty());
    }
}
