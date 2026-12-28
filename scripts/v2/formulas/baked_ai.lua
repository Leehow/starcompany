-- StarCompany V2 零日跳开销预烘焙 AI 战术规则与阈值合成器 (`scripts/v2/formulas/baked_ai.lua`)
-- 在服务器启动与每次执行 `sc-cli lua-reload` 时，由瞬态确定性沙箱一次性运行 `M.build_baked_rules()`：
-- 从 `DATA.ai.weights`、`DATA.ai.prm_and_pricing`、`DATA.ai.sovereign_geopolitics` 与
-- `DATA.ai.corp_doctrine_templates` 预先合成每日热循环 (`react_corp_daily`、`react_polity_daily_with_routes`、
-- `react_corp_game_daily`、`plan_admiralty_counter_threat_pitches_daily`、`plan_tactical_fleet_aim_and_boarding_commands`)
-- 所需的全部派生规则表与多状态报价查表，严格保证 `DailyLuaCalls == 0` 且 100% 规则来自 Lua + JSON！
-- 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`。

local M = {}

local function bake_rfq_margin_combo(rfq, is_monopoly, at_war, low_cash)
  local m = rfq.base_margin_bp
  if is_monopoly then
    m = m + rfq.monopoly_bonus_bp
  end
  if at_war then
    m = m + rfq.wartime_bonus_bp
  end
  if low_cash then
    m = m + rfq.low_cash_discount_bp
  end
  return m
end

function M.build_baked_rules()
  local w = DATA.ai.weights
  local prm_root = DATA.ai.prm_and_pricing
  local rfq = prm_root.rfq_pricing
  local prm_cfg = prm_root.prm_regret_config
  local safety = prm_root.corp_safety_floor
  local geo = DATA.ai.sovereign_geopolitics
  local thr = geo.thresholds
  local cp = geo.composite_power
  local prox = geo.proximity_decay_bp
  local sprox = geo.swarm_proximity_decay_bp
  local walt = geo.walt_aggression
  local whip = geo.parliament_whip
  local tac = geo.tactical_and_admiralty
  local cdoc = DATA.ai.corp_doctrine_templates
  local cls = cdoc.classification_rules
  local tel = cdoc.threat_telemetry
  local pcap = cdoc.production_and_capex

  -- 预烘焙 8 种 (monopoly, war, low_cash) 组合下的基础未截断 RFQ 利润率 (bp)，日循环仅需加权重偏移并 clamp
  local rfq_combo_raw_margins_bp = {
    m0_w0_c0 = bake_rfq_margin_combo(rfq, false, false, false),
    m0_w0_c1 = bake_rfq_margin_combo(rfq, false, false, true),
    m0_w1_c0 = bake_rfq_margin_combo(rfq, false, true, false),
    m0_w1_c1 = bake_rfq_margin_combo(rfq, false, true, true),
    m1_w0_c0 = bake_rfq_margin_combo(rfq, true, false, false),
    m1_w0_c1 = bake_rfq_margin_combo(rfq, true, false, true),
    m1_w1_c0 = bake_rfq_margin_combo(rfq, true, true, false),
    m1_w1_c1 = bake_rfq_margin_combo(rfq, true, true, true),
  }

  local min_m = rfq.min_margin_bp
  if min_m < 0 then
    min_m = 0
  end
  local max_m = rfq.max_margin_bp
  if max_m < min_m then
    max_m = min_m
  end

  return {
    daily_corp = {
      capability_score_weights = DATA.shipbuilding.pitch_and_admiralty.capability_score_weights,
      baseline_weight_markup_bp = w.baseline_corp_rfq_markup_bp,
      base_margin_bp = rfq.base_margin_bp,
      monopoly_bonus_bp = rfq.monopoly_bonus_bp,
      wartime_bonus_bp = rfq.wartime_bonus_bp,
      low_cash_discount_bp = rfq.low_cash_discount_bp,
      min_margin_bp = min_m,
      max_margin_bp = max_m,
      min_no_loss_mult_bp = CTX.clamp(10000 + min_m, 10000, 50000),
      rfq_combo_raw_margins_bp = rfq_combo_raw_margins_bp,
      npc_anchor_undercut_bp = w.rfq_npc_anchor_undercut_bp,
      min_rd_reserve_milli = safety.min_rd_reserve_milli,
      shared_bp_cap = 4,
      per_lot_overhead_days = 16,
      min_per_lot_days = 24,
      fallback_lot_days = 30,
      survey_offer_min_cash_milli = w.survey_offer_min_cash_milli,
      layup_hold_days = pcap.layup_hold_days,
      foreclose_hold_days = pcap.foreclose_hold_days,
      layup_resume_polity_buffer_milli = pcap.layup_resume_polity_buffer_milli,
      rect_polity_buffer_milli = pcap.rect_polity_buffer_milli,
      rect_corp_buffer_milli = pcap.rect_corp_buffer_milli,
      rect_share_min_bp = pcap.rect_share_min_bp,
      rect_share_max_bp = pcap.rect_share_max_bp,
      prm_discount_bp = prm_cfg.discount_bp,
      prm_history_cap = prm_cfg.history_report_cap,
      prm_uniform_weight_bp = prm_cfg.uniform_weight_bp,
      counter_utility_invalid_bp = prm_cfg.invalid_specs_utility_bp,
      counter_utility_eff_scale = prm_cfg.counter_utility_eff_scale,
      counter_utility_eff_min_bp = prm_cfg.counter_utility_eff_min_bp,
      counter_utility_eff_max_bp = prm_cfg.counter_utility_eff_max_bp,
      duty_cycle_baseline_bp = prm_cfg.duty_cycle_baseline_bp,
      duty_cycle_div = prm_cfg.duty_cycle_div,
      edge_headroom_div = prm_cfg.edge_headroom_div,
      doc_payoff_mult = prm_cfg.doc_payoff_mult,
      tech_per_gen_bp = prm_cfg.tech_per_gen_bp,
      tech_frontier_cap_bp = prm_cfg.tech_frontier_cap_bp,
      tech_empirical_y_floor_bp = prm_cfg.tech_empirical_y_floor_bp,
      tech_empirical_y_div = prm_cfg.tech_empirical_y_div,
      tech_empirical_per_domain_cap_bp = prm_cfg.tech_empirical_per_domain_cap_bp,
      tech_empirical_total_cap_bp = prm_cfg.tech_empirical_total_cap_bp,
      tech_cert_comp_bonus_bp = prm_cfg.tech_cert_comp_bonus_bp,
      tech_cert_comp_cap_bp = prm_cfg.tech_cert_comp_cap_bp,
      tech_total_scale_num = prm_cfg.tech_total_scale_num,
      tech_total_scale_den = prm_cfg.tech_total_scale_den,
      tech_total_cap_bp = prm_cfg.tech_total_cap_bp,
      classification_rules = cls,
      threat_telemetry = tel,
    },
    daily_polity = {
      lord_treasury_floor_milli = w.lord_treasury_floor_milli,
      zombie_tender_grace_days = tac.zombie_tender_grace_days,
      strategic_tax_div = 1,
      non_strategic_tax_div = 2,
      gov_coverage_months = 12,
      whip_undecided_per_seat_milli = whip.undecided_per_seat_milli,
      whip_undecided_planet_min_milli = whip.undecided_planet_min_milli,
      whip_nay_per_seat_milli = whip.nay_per_seat_milli,
      whip_partial_min_spend_milli = whip.partial_whip_min_spendable_milli,
      whip_partial_share_bp = whip.partial_whip_share_bp,
      whip_partial_floor_milli = whip.partial_whip_floor_milli,
      mission_medium_min_window_days = tac.mission_medium_min_window_days,
      mission_capital_min_window_days = tac.mission_capital_min_window_days,
      mission_energy_supply_div = tac.mission_energy_supply_div,
      mission_energy_min_milli = tac.mission_energy_min_milli,
      mission_food_per_1k_crew_milli = tac.mission_food_per_1k_crew_milli,
      mission_alloy_rel_denom = tac.mission_alloy_rel_denom,
      mission_armor_hp_mult = tac.mission_armor_hp_mult,
      mission_min_pen_milli = tac.mission_min_pen_milli,
      mission_power_div = tac.mission_power_div,
      admiralty_reserve_extra_milli = tac.admiralty_reserve_extra_milli,
      counter_pitch_series_mult_bp = tac.counter_pitch_series_mult_bp,
      counter_pitch_spend_cap_bp = tac.counter_pitch_spend_cap_bp,
      counter_pitch_direct_cost_floor_bp = tac.counter_pitch_direct_cost_floor_bp,
      counter_pitch_overrun_share_bp = tac.counter_pitch_overrun_share_bp,
      counter_pitch_advance_bp = tac.counter_pitch_advance_bp,
      sea_trial_swarm_min_pd_milli = w.sea_trial_swarm_min_pd_milli,
      sea_trial_truncate_treasury_mult = w.sea_trial_truncate_treasury_mult,
      geopolitics = {
        thresholds = thr,
        composite_power = cp,
        proximity_decay_bp = prox,
        swarm_proximity_decay_bp = sprox,
        walt_aggression = walt,
      },
    },
    tactical_fleet = {
      near_guard_max_hops = tac.near_guard_max_hops,
      provincial_guard_grievance_bp = tac.provincial_guard_grievance_bp,
      critical_hp_pct = tac.critical_hp_pct,
      low_hp_pct = tac.low_hp_pct,
      low_fuel_bp = tac.low_fuel_bp,
      swarm_launch_fuel_bp = tac.swarm_launch_fuel_bp,
      normal_launch_fuel_bp = tac.normal_launch_fuel_bp,
      expedition_swarm_cap_guard_hops = tac.expedition_swarm_cap_guard_hops,
      expedition_min_hp_pct = tac.expedition_min_hp_pct,
      expedition_min_fuel_bp = tac.expedition_min_fuel_bp,
      expedition_port_full_fuel_bp = tac.expedition_port_full_fuel_bp,
    },
    tactical_aim_boarding = {
      aim_near_hops = tac.aim_near_hops,
      aim_kiter_rel_accel_bp = tac.aim_kiter_rel_accel_bp,
      aim_kiter_abs_accel_milli = tac.aim_kiter_abs_accel_milli,
      aim_kiter_evasion_bp = tac.aim_kiter_evasion_bp,
      boarding_spare_crew_min = tac.boarding_spare_crew_min,
      prize_firepower_weight = tac.prize_firepower_weight,
      swarm_unity_front_threshold_bp = thr.swarm_unity_front_threshold_bp,
      swarm_multipolar_ceiling_bp = thr.swarm_multipolar_ceiling_bp,
    },
  }
end

return M
