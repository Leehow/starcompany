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
      foreign_rfq_undercut_step_bp = (DATA.economy.finance_contracts_supply.rfq_and_requisition.foreign_rfq_undercut_step_bp or 9800),
      home_corp_rfq_preference_bp = (DATA.economy.finance_contracts_supply.rfq_and_requisition.home_corp_rfq_preference_bp or 800),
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
      home_corp_rfq_preference_bp = (DATA.economy.finance_contracts_supply.rfq_and_requisition.home_corp_rfq_preference_bp or 800),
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
      expedition_empty_hive_local_max_hops = tac.expedition_empty_hive_local_max_hops or 3,
      expedition_focus_engage_ratio_bp = tac.expedition_focus_engage_ratio_bp or 7500,
      expedition_galaxy_muster_share_bp = tac.expedition_galaxy_muster_share_bp or 6000,
      expedition_desperate_min_ratio_bp = tac.expedition_desperate_min_ratio_bp or 3000,
      expedition_rally_max_hops = tac.expedition_rally_max_hops or 2,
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
    rebellion_commands = (function()
      local rp = (DATA.world and DATA.world.voyagers_blindbox_rebellion and DATA.world.voyagers_blindbox_rebellion.rebellion_parliament) or {}
      local cg = rp.command_grievances or {}
      local pm = rp.parliament or {}
      return {
        command_grievances = {
          shutdown_yard_bump_bp = cg.shutdown_yard_bump_bp or 1800,
          reopen_yard_relief_bp = cg.reopen_yard_relief_bp or 600,
          harsh_fief_due_cutoff_bp = cg.harsh_fief_due_cutoff_bp or 3800,
          harsh_fief_base_bp = cg.harsh_fief_base_bp or 500,
          harsh_fief_div = math.max(1, cg.harsh_fief_div or 3),
          low_gov_ret_cutoff_bp = cg.low_gov_ret_cutoff_bp or 1500,
          low_gov_ret_base_bp = cg.low_gov_ret_base_bp or 700,
          low_gov_ret_div = math.max(1, cg.low_gov_ret_div or 2),
          high_gov_ret_tier1_bp = cg.high_gov_ret_tier1_bp or 4000,
          high_gov_ret_relief1_bp = cg.high_gov_ret_relief1_bp or 550,
          high_gov_ret_tier2_bp = cg.high_gov_ret_tier2_bp or 3500,
          high_gov_ret_relief2_bp = cg.high_gov_ret_relief2_bp or 450,
          revoke_target_bump_bp = cg.revoke_target_bump_bp or 3500,
          revoke_peer_bump_bp = cg.revoke_peer_bump_bp or 1800,
          dismiss_target_bump_bp = cg.dismiss_target_bump_bp or 1100,
          dismiss_peer_bump_bp = cg.dismiss_peer_bump_bp or 450,
          appease_relief_per_100cr_bp = cg.appease_relief_per_100cr_bp or 250,
          appease_relief_min_bp = cg.appease_relief_min_bp or 350,
          appease_relief_max_bp = cg.appease_relief_max_bp or 1600,
          poll_very_high_bump_bp = cg.poll_very_high_bump_bp or 700,
          poll_high_bump_bp = cg.poll_high_bump_bp or 350,
          sector_tax_cutoff_bp = cg.sector_tax_cutoff_bp or 2800,
          sector_tax_base_bp = cg.sector_tax_base_bp or 300,
          sector_tax_div = math.max(1, cg.sector_tax_div or 4),
          planet_tax_bump_bp = cg.planet_tax_bump_bp or 550,
          corp_tax_cutoff_bp = cg.corp_tax_cutoff_bp or 3000,
          corp_tax_bump_bp = cg.corp_tax_bump_bp or 350,
          requisition_bump_bp = cg.requisition_bump_bp or 400,
        },
        parliament_whip_rules = {
          whip_undecided_cost_per_seat_milli = pm.whip_undecided_cost_per_seat_milli or 25000,
          whip_undecided_min_pool_milli = pm.whip_undecided_min_pool_milli or 40000,
          whip_nay_cost_per_seat_milli = pm.whip_nay_cost_per_seat_milli or 55000,
          whip_undecided_grievance_relief_bp = pm.whip_undecided_grievance_relief_bp or 250,
          whip_nay_grievance_relief_bp = pm.whip_nay_grievance_relief_bp or 350,
          mandate_expiry_days = pm.mandate_expiry_days or 120,
          yard_max_pref_cap_bp = pm.yard_max_pref_cap_bp or 900,
          republic_imperial_yard_preference_bp = rp.republic_imperial_yard_preference_bp or 350,
          default_yard_bp = pm.default_yard_bp or 600,
          default_defense_bp = pm.default_defense_bp or 3500,
          defense_min_bp = pm.defense_min_bp or 1500,
          defense_max_bp = pm.defense_max_bp or 7500,
          default_tax_bp = pm.default_tax_bp or 2200,
          defense_min_cr = pm.defense_min_cr or 450,
        },
      }
    end)(),
    dynasty_daily = (function()
      local dyn = (DATA.governance and DATA.governance.court_dynasty_policy and DATA.governance.court_dynasty_policy.dynasty) or {}
      return {
        wealth_cap_milli = math.max(1, dyn.wealth_cap_milli or 10000000),
        wealth_max_score_bp = dyn.wealth_max_score_bp or 4500,
        fief_max_hops = dyn.fief_max_hops or 8,
        fief_dist_hop_cap = dyn.fief_dist_hop_cap or 6,
        fief_dist_decay_per_hop_bp = dyn.fief_dist_decay_per_hop_bp or 1100,
        fief_dist_min_weight_bp = dyn.fief_dist_min_weight_bp or 3000,
        fief_prestige_base_bp = dyn.fief_prestige_base_bp or 2500,
        fief_prestige_per_hop_bp = dyn.fief_prestige_per_hop_bp or 550,
        fief_honors_cap_bp = dyn.fief_honors_cap_bp or 1200,
        stance_defiant_div = math.max(1, dyn.stance_defiant_div or 3),
        stance_restive_bp = dyn.stance_restive_bp or 7500,
        unlanded_house_div = math.max(1, dyn.unlanded_house_div or 4),
        unlanded_house_cap_bp = dyn.unlanded_house_cap_bp or 1500,
        displaced_family_div = math.max(1, dyn.displaced_family_div or 3),
        displaced_family_cap_bp = dyn.displaced_family_cap_bp or 1500,
        capital_presence_full_milli = math.max(1, dyn.capital_presence_full_milli or 700000),
        capital_presence_max_bp = dyn.capital_presence_max_bp or 2000,
        base_shares = dyn.base_shares or 10000,
        shares_max_bonus_bp = dyn.shares_max_bonus_bp or 1500,
        tax_right_bonus_bp = dyn.tax_right_bonus_bp or 1000,
        candidate_surplus_high_milli = (dyn.candidate_surplus_high_cr or 1000) * 1000,
        candidate_seed_bp = dyn.candidate_seed_bp or 1000,
        candidate_seed_min_milli = (dyn.candidate_seed_min_cr or 1500) * 1000,
        candidate_seed_max_milli = (dyn.candidate_seed_max_cr or 2500) * 1000,
        candidate_init_inf_floor_bp = dyn.candidate_init_inf_floor_bp or 800,
        max_capital_families = dyn.max_capital_families or 6,
      }
    end)(),
  }
end

return M
