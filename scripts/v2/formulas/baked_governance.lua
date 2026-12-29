-- StarCompany V2 治理、经济政策、深空盲盒、远航世家与星海勘探日级预烘焙规则 (`scripts/v2/formulas/baked_governance.lua`)
-- 在服务器启动与 `sc-cli lua-reload` 时由瞬态确定性沙箱一次性运行 `M.build_baked_rules()`，
-- 将日级多核热循环所需的全部派生公式系数写入 `BakedLutBank.baked_rules`，确保 `DailyLuaCalls == 0`。
-- 严格遵守纯整数 Lua 5.4 字节码门禁（零浮点、禁浮点除与幂运算、禁无序遍历、禁可变上值）。

local M = {}

local function compute_baked_charter_fee_milli(voy, due_bp)
  local min_due = voy.min_voyage_due_bp or 1500
  local max_due = voy.max_voyage_due_bp or 5500
  local base_cr = voy.charter_fee_base_cr or 350
  local span_cr = voy.charter_fee_span_cr or 450
  local span = math.max(1, max_due - min_due)
  local weight_bp = (CTX.clamp(max_due - due_bp, 0, span) * 10000) // span
  return base_cr * 1000 + ((span_cr * 1000 * weight_bp) // 10000)
end

local function build_baked_charter_schedule(voy)
  local min_due = voy.min_voyage_due_bp or 1500
  local max_due = voy.max_voyage_due_bp or 5500
  local def_due = voy.default_voyage_due_bp or 2500
  local raw_bps = voy.schedule_due_bps or { 1500, 2000, 2500, 3000, 3500, 4500, 5500 }
  local cands = { min_due, def_due, max_due }
  for i = 1, #raw_bps do
    cands[#cands + 1] = raw_bps[i]
  end
  local out = {}
  local seen = {}
  for i = 1, #cands do
    local bp = cands[i]
    if bp >= min_due and bp <= max_due and not seen[bp] then
      seen[bp] = true
      out[#out + 1] = { bp, compute_baked_charter_fee_milli(voy, bp) }
    end
  end
  return out
end

function M.build_baked_rules()
  local cdp = DATA.governance.court_dynasty_policy
  local pol = cdp.policy
  local wsd = pol.war_support_daily
  local fpp = pol.fatigue_and_pp

  local wbr = DATA.world.voyagers_blindbox_rebellion
  local transition = wbr.rebellion_parliament.transition
  local bb = wbr.blind_box
  local bbw = bb.weights
  local bbr = bb.remoteness
  local bbd = bb.detour

  local voy = wbr.voyagers
  local varb = voy.arbitrage
  local vrd = voy.rd_and_drydock

  local sag = DATA.world.survey_and_galaxy
  local sv = sag.survey
  local svo = sv.ship_offers

  local safe_base = math.max(1, bb.safe_passage_base_weight)
  local safe_ref = math.max(1, bbw.safe_ref_base)
  local safe_scaled = (safe_base * bbw.safe_scale_target) // safe_ref

  return {
    policy_daily = {
      base_stability_div = math.max(1, wsd.base_stability_div),
      mandate_floor_bp = wsd.mandate_floor_bp,
      mandate_span_bp = math.max(1, wsd.mandate_span_bp),
      surprise_window_days = wsd.surprise_window_days,
      offensive_after_days = wsd.offensive_after_days,
      offensive_weariness_bp = wsd.offensive_weariness_bp,
      homeland_rally_bp = wsd.homeland_rally_bp,
      shortage_drag_weight_bp = wsd.shortage_drag_weight_bp,
      max_shortage_tags = fpp.max_shortage_tags,
      exposure_weight_bp = wsd.exposure_weight_bp,
      capital_danger_bonus_bp = wsd.capital_danger_bonus_bp,
      casualty_drag_cap_bp = wsd.casualty_drag_cap_bp,
      casualty_single_hit_cap_bp = wsd.casualty_single_hit_cap_bp,
      casualty_min_crew_for_floor = wsd.casualty_min_crew_for_floor,
      shock_cooldown_days = wsd.shock_cooldown_days,
      shock_boost_bp = wsd.shock_boost_bp,
      drag_decay_war_bp = wsd.drag_decay_war_bp,
      drag_decay_peace_bp = wsd.drag_decay_peace_bp,
    },
    rebellion_daily = {
      reject_grievance_bp = wbr.rebellion_parliament.petition_reject_grievance_bp,
      reject_loyalty_hit_bp = wbr.rebellion_parliament.petition_reject_loyalty_hit_bp,
      usurpation_due_concession_bp = wbr.rebellion_parliament.pact_solver.usurpation_due_concession_bp,
      usurpation_min_due_bp = wbr.rebellion_parliament.pact_solver.usurpation_min_due_bp,
      magnate_turmoil = wbr.rebellion_parliament.magnate_turmoil,
      transition = {
        local_share_bp = transition.local_share_bp,
        term_months = transition.term_months,
        death_months = transition.death_months,
        greed_bp = transition.greed_bp,
        ability_bp = transition.ability_bp,
        loyalty_bp = transition.loyalty_bp,
        salary_cr = transition.salary_cr,
        retention_bp = transition.retention_bp,
        retention_threshold_bp = transition.retention_threshold_bp,
        retention_reset_bp = transition.retention_reset_bp,
        grievance_bp = transition.grievance_bp,
        house_grievance_bp = transition.house_grievance_bp,
      },
    },
    blind_box_daily = {
      min_remoteness_bp = bb.min_remoteness_bp,
      vessel_cooldown_days = bb.vessel_cooldown_days,
      anomaly_decision_window_days = bb.anomaly_decision_window_days,
      safe_below_min_weight = bbw.safe_below_min_weight,
      safe_passage_weight_scaled = safe_scaled,
      safe_scale_target = bbw.safe_scale_target,
      safe_ref_base = safe_ref,
      rem_unowned_hops = bbr.unowned_hops,
      min_sensor_bp = bb.signature.min_sensor_bp,
      pirate_base_weight = bb.pirate_base_weight,
      pirate_base_term = bbw.pirate_base_term,
      pirate_val_div_cr = math.max(1, bbw.pirate_val_div_cr),
      pirate_val_cap = bbw.pirate_val_cap,
      pirate_min = bbw.pirate_min,
      pirate_max = bbw.pirate_max,
      pirate_ref_base = math.max(1, bbw.pirate_ref_base),
      leviathan_base_weight = bb.leviathan_base_weight,
      lev_base_term = bbw.lev_base_term,
      lev_therm_div = math.max(1, bbw.lev_therm_div),
      lev_therm_cap = bbw.lev_therm_cap,
      lev_grav_div = math.max(1, bbw.lev_grav_div),
      lev_grav_cap = bbw.lev_grav_cap,
      lev_min = bbw.lev_min,
      lev_max = bbw.lev_max,
      lev_ref_base = math.max(1, bbw.lev_ref_base),
      derelict_base_weight = bb.derelict_base_weight,
      der_base_term = bbw.der_base_term,
      der_sensor_mult = bbw.der_sensor_mult,
      der_min = bbw.der_min,
      der_max = bbw.der_max,
      der_ref_base = math.max(1, bbw.der_ref_base),
      storm_base_weight = bb.storm_base_weight,
      storm_base_term = bbw.storm_base_term,
      storm_grav_div = math.max(1, bbw.storm_grav_div),
      storm_grav_cap = bbw.storm_grav_cap,
      storm_min = bbw.storm_min,
      storm_max = bbw.storm_max,
      storm_ref_base = math.max(1, bbw.storm_ref_base),
      rem_missing_sys_bp = bbr.missing_sys_bp,
      rem_capital_score_bp = bbr.capital_score_bp,
      rem_unowned_base_bp = bbr.unowned_base_bp,
      rem_owned_base_bp = bbr.owned_base_bp,
      rem_no_op_planet_add_bp = bbr.no_op_planet_add_bp,
      rem_per_extra_hop_bp = bbr.per_extra_hop_bp,
      rem_max_extra_hops = bbr.max_extra_hops,
      rem_per_unowned_nbr_bp = bbr.per_unowned_nbr_bp,
      rem_max_unowned_nbrs = bbr.max_unowned_nbrs,
      rem_max_endpoint_weight = bbr.max_endpoint_weight,
      rem_min_endpoint_weight = bbr.min_endpoint_weight,
      detour_small_fuel_bp = bbd.small_fuel_bp,
      detour_medium_fuel_bp = bbd.medium_fuel_bp,
      detour_capital_fuel_bp = bbd.capital_fuel_bp,
      detour_titan_fuel_bp = bbd.titan_fuel_bp,
      detour_high_sensor_bp = bbd.high_sensor_bp,
      detour_mid_sensor_bp = bbd.mid_sensor_bp,
      detour_high_sensor_days = bbd.high_sensor_days,
      detour_low_sensor_days = bbd.low_sensor_days,
      ai_fuel_margin_bp = bbd.ai_fuel_margin_bp,
      ai_engage_max_edge_util_bp = bbd.ai_engage_max_edge_util_bp,
      ai_detour_min_outer_megabay = bbd.ai_detour_min_outer_megabay,
    },
    voyager_daily = {
      voyager_monthly_opex_base_cr = voy.voyager_monthly_opex_base_cr,
      voyager_port_reserve_cr = voy.voyager_monthly_opex_base_cr * 6,
      nomad_working_reserve_cr = voy.nomad_working_reserve_cr,
      nomad_opex_per_ship_cr = varb.nomad_opex_per_ship_cr,
      nomad_dues_per_ship_cr = varb.nomad_dues_per_ship_cr,
      voyager_monthly_dues_cr = varb.voyager_monthly_dues_cr,
      distressed_monthly_dues_cr = varb.distressed_monthly_dues_cr,
      dest_margin_mult = varb.dest_margin_mult,
      dest_firm_inv_min_milli = varb.dest_firm_inv_min_milli,
      dest_firm_inv_div = math.max(1, varb.dest_firm_inv_div),
      dest_firm_inv_cap = varb.dest_firm_inv_cap,
      dest_mkt_stk_div = math.max(1, varb.dest_mkt_stk_div),
      dest_mkt_stk_cap = varb.dest_mkt_stk_cap,
      dest_base_bonus = varb.dest_base_bonus,
      dest_per_hop_pen = varb.dest_per_hop_pen,
      travel_days_per_hop = varb.travel_days_per_hop,
      min_travel_days = varb.min_travel_days,
      scarcity_tier1_units = varb.scarcity_tier1_units,
      scarcity_tier1_mult_bp = varb.scarcity_tier1_mult_bp,
      scarcity_tier2_units = varb.scarcity_tier2_units,
      scarcity_tier2_mult_bp = varb.scarcity_tier2_mult_bp,
      scarcity_base_mult_bp = varb.scarcity_base_mult_bp,
      min_sell_margin_bp = varb.min_sell_margin_bp,
      buyer_pool_reserve_cr = varb.buyer_pool_reserve_cr,
      buyer_hh_surplus_bp = varb.buyer_hh_surplus_bp,
      tariff_min_bp = varb.tariff_min_bp,
      tariff_fallback_bp = varb.tariff_fallback_bp,
      tariff_max_bp = varb.tariff_max_bp,
      max_port_spend_cr = varb.max_port_spend_cr,
      min_port_spend_cr = varb.min_port_spend_cr,
      cargo_hold_cap_milli = varb.cargo_hold_cap_milli,
      firm_local_buffer_units = varb.firm_local_buffer_units,
      firm_buy_discount_bp = varb.firm_buy_discount_bp,
      firm_max_lot_units = varb.firm_max_lot_units,
      mkt_local_buffer_units = varb.mkt_local_buffer_units,
      mkt_buy_discount_bp = varb.mkt_buy_discount_bp,
      mkt_max_lot_units = varb.mkt_max_lot_units,
      damaged_cell_bp = vrd.damaged_cell_bp,
      fc_cell_bonus_bp = vrd.fc_cell_bonus_bp,
      fc_cap_bp = vrd.fc_cap_bp,
      bio_cell_bonus_bp = vrd.bio_cell_bonus_bp,
      bio_cap_bp = vrd.bio_cap_bp,
      trade_base_rd_pts = vrd.trade_base_rd_pts,
      trade_rev_div_milli = math.max(1, vrd.trade_rev_div_milli),
      trade_rev_max_pts = vrd.trade_rev_max_pts,
      ws_cash_floor_cr = vrd.ws_cash_floor_cr,
      voyager_seed_and_6m_reserve_cr = voy.voyager_seed_and_6m_reserve_cr,
      min_voyage_due_bp = voy.min_voyage_due_bp,
      max_voyage_due_bp = voy.max_voyage_due_bp,
      default_voyage_due_bp = voy.default_voyage_due_bp,
      charter_fee_base_cr = voy.charter_fee_base_cr,
      charter_fee_span_cr = voy.charter_fee_span_cr,
      charter_fee_schedule = build_baked_charter_schedule(voy),
    },
    survey_daily = {
      base_daily_rate_bp = sv.base_daily_rate_bp,
      min_daily_rate_bp = sv.min_daily_rate_bp,
      max_daily_rate_bp = sv.max_daily_rate_bp,
      min_ship_cap_bp = sv.min_ship_cap_bp,
      min_skill_bp = sv.min_skill_bp,
      initial_ship_cap_bp = sv.initial_ship_cap_bp,
      initial_crew_skill_bp = sv.initial_crew_skill_bp,
      skill_gain_per_survey_bp = sv.skill_gain_per_survey_bp,
      max_crew_skill_bp = sv.max_crew_skill_bp,
      max_agency_ships = svo.max_agency_ships,
      ai_commercial_max_ships = svo.ai_commercial_max_ships,
      min_price_cr = svo.min_price_cr,
      max_offer_reward_cr = svo.max_offer_reward_cr,
      offer_expiry_days = svo.offer_expiry_days,
      min_capability_bp = svo.min_capability_bp,
      commercial_ship_cap_bp = svo.commercial_ship_cap_bp,
      standard_base_fee_cr = (sv.tiers and sv.tiers.standard and sv.tiers.standard.base_fee_cr) or 40,
      astral_beacon_fee_mult_bp = sv.astral_beacon_fee_mult_bp or 6000,
      astral_beacon_min_fee_cr = sv.astral_beacon_min_fee_cr or 10,
      blueprint_capability = {
        base_bp = (sv.blueprint_capability and sv.blueprint_capability.base_bp) or 10500,
        max_bp = (sv.blueprint_capability and sv.blueprint_capability.max_bp) or 18000,
        dv_cap_bp = (sv.blueprint_capability and sv.blueprint_capability.dv_cap_bp) or 3000,
        dv_floor_milli = (sv.blueprint_capability and sv.blueprint_capability.dv_floor_milli) or 3500,
        dv_div = math.max(1, (sv.blueprint_capability and sv.blueprint_capability.dv_div) or 2),
        accel_cap_bp = (sv.blueprint_capability and sv.blueprint_capability.accel_cap_bp) or 1500,
        accel_floor_milli = (sv.blueprint_capability and sv.blueprint_capability.accel_floor_milli) or 1200,
        accel_div = math.max(1, (sv.blueprint_capability and sv.blueprint_capability.accel_div) or 2),
        ew_cap_bp = (sv.blueprint_capability and sv.blueprint_capability.ew_cap_bp) or 1500,
        ew_div = math.max(1, (sv.blueprint_capability and sv.blueprint_capability.ew_div) or 2),
        rel_cap_bp = (sv.blueprint_capability and sv.blueprint_capability.rel_cap_bp) or 1500,
        rel_floor_bp = (sv.blueprint_capability and sv.blueprint_capability.rel_floor_bp) or 8000,
        rel_div = math.max(1, (sv.blueprint_capability and sv.blueprint_capability.rel_div) or 2),
      },
    },
  }
end

return M
