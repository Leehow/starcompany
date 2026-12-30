-- StarCompany V2 领主与造船巨企宏观战略、月度运营规划及 PRM+ 博弈定价脚本 (`scripts/v2/ai/sovereign_and_corp_ai.lua`)
-- 严守契约：
-- 1. 仅消费脱敏公开事实与本方私有视角 (`ScopedFacts`)，零隐藏真值/敌方私有蓝图访问；
-- 2. 所有战略权重、5x8 PRM+ 非传递克制收益矩阵、报价利润率、科研原型循环与海军采购估值均从 `DATA.ai` 读取；
-- 3. 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`/`next`、禁 `OP_SETUPVAL`。

local M = {}

local function w_cfg(key, fallback)
  if DATA and DATA.ai and DATA.ai.weights then
    local v = DATA.ai.weights[key]
    if v ~= nil then
      return v
    end
  end
  return fallback
end

local function trunc_div(a, b)
  if b == 0 then
    return 0
  end
  if b < 0 then
    a = -a
    b = -b
  end
  if a >= 0 then
    return a // b
  end
  return -((-a) // b)
end

-- 1. 领主宏观战略评估：权衡财政税负（刺激民间资本创新 vs 战时筹款）、扩张/围堵与舰队现代化
function M.evaluate_sovereign_strategy(ctx)
  local at_war = ctx.at_war == true
  local swarm_active = ctx.swarm_active == true
  local treasury_cr = (ctx.treasury_milli or 0) // 1000
  local priv_cap_bp = ctx.private_capital_index_bp or 10000
  local top_hegemon_share_bp = ctx.top_hegemon_share_bp or 1500
  local own_share_bp = ctx.own_power_share_bp or 1500
  local war_fatigue_bp = ctx.avg_war_fatigue_bp or 0

  local wart_low_cr = w_cfg("macro_wartime_low_treasury_cr", 1800)
  local stim_min_cr = w_cfg("macro_stimulate_min_treasury_cr", 2600)
  local stim_max_priv = w_cfg("macro_stimulate_max_priv_cap_bp", 10500)
  local relief_fat_bp = w_cfg("macro_relief_war_fatigue_bp", 4000)

  local tax_stance = "hold"
  if swarm_active or (at_war and treasury_cr < wart_low_cr) then
    tax_stance = "wartime_raise"
  elseif (not at_war) and treasury_cr >= stim_min_cr and priv_cap_bp < stim_max_priv then
    tax_stance = "stimulate_private_capital"
  elseif (not at_war) and war_fatigue_bp >= relief_fat_bp then
    tax_stance = "relief_cut"
  end

  local heg_share_thr = w_cfg("macro_hegemon_share_bp", 3200)
  local heg_lead_bp = w_cfg("macro_hegemon_lead_bp", 600)
  local exp_cr = w_cfg("macro_expand_treasury_cr", 3500)

  local diplo_stance = "opportunistic_balance"
  if swarm_active then
    diplo_stance = "pan_galactic_coalition"
  elseif top_hegemon_share_bp >= heg_share_thr and own_share_bp + heg_lead_bp < top_hegemon_share_bp then
    diplo_stance = "contain_hegemon"
  elseif (not at_war) and treasury_cr >= exp_cr then
    local agg = w_cfg("rival_aggression_bp", 10000)
    if agg >= 10000 then
      diplo_stance = "expand_frontier"
    end
  end

  local mod_age = w_cfg("macro_modernize_fleet_age_months", 48)
  local prefer_modernize = (not at_war) and ((ctx.avg_fleet_age_months or 0) >= mod_age)

  return {
    tax_stance = tax_stance,
    diplo_stance = diplo_stance,
    prefer_modernize = prefer_modernize,
    stim_very_low_priv_cap_bp = w_cfg("macro_stim_very_low_priv_cap_bp", 8500),
    stim_city_cut_bp = w_cfg("macro_stim_city_cut_bp", 300),
    relief_city_cut_bp = w_cfg("macro_relief_city_cut_bp", 200),
    min_city_tax_bp = w_cfg("macro_min_city_tax_bp", 400),
    stim_lux_cut_bp = w_cfg("macro_stim_lux_cut_bp", 400),
    min_lux_tax_bp = w_cfg("macro_min_lux_tax_bp", 1000),
    expand_buffer_milli = w_cfg("macro_expand_buffer_milli", 1200000),
    modernize_series_cap_bp = w_cfg("macro_modernize_series_cap_bp", 12000),
    modernize_refit_cap_bp = w_cfg("macro_modernize_refit_cap_bp", 30000),
  }
end

-- 2. 造船巨企宏观战略评估：结合母国民间资本生态决定 1-2 线深耕还是被迫 3-4 线兜底，以及产线扩张阈值
function M.evaluate_corp_strategy(ctx)
  local cash_cr = (ctx.cash_milli or 0) // 1000
  local priv_cap_bp = ctx.private_capital_index_bp or 10000
  local forced_broad = ctx.corp_forced_broad_rd == true
  local top_own_gen = ctx.top_own_gen or 1
  local month = ctx.month or 0
  local expand_floor_cr = w_cfg("corp_expand_cash_milli", 4200000) // 1000

  local broad_cr = w_cfg("macro_corp_broad_min_cash_cr", 800)
  local broad4_priv = w_cfg("macro_corp_broad4_priv_cap_bp", 5800)
  local broad4_cr = w_cfg("macro_corp_broad4_min_cash_cr", 1600)
  local deep_m = w_cfg("macro_corp_deep_month", 25)
  local deep_cr = w_cfg("macro_corp_deep_cash_cr", 1400)
  local deep_gen = w_cfg("macro_corp_deep_gen", 4)

  local target_focus_count = 2
  if forced_broad and cash_cr >= broad_cr then
    if priv_cap_bp < broad4_priv and cash_cr >= broad4_cr then
      target_focus_count = 4
    else
      target_focus_count = 3
    end
  elseif month >= deep_m and (cash_cr < deep_cr or top_own_gen >= deep_gen) then
    target_focus_count = 1
  end

  local min_jobs = w_cfg("macro_corp_expand_min_jobs", 2)
  local total_berths = math.max(1, ctx.total_berths or 1)
  local required_jobs = math.max(min_jobs, total_berths)
  local lic_priv = w_cfg("macro_corp_vendor_lic_priv_cap_bp", 8500)
  local should_expand_yards = (cash_cr >= expand_floor_cr) and ((ctx.active_backlog_jobs or 0) >= required_jobs)
  local prefer_vendor_licensing = (not forced_broad) and (priv_cap_bp >= lic_priv)

  return {
    target_focus_count = target_focus_count,
    should_expand_yards = should_expand_yards,
    prefer_vendor_licensing = prefer_vendor_licensing,
    expand_buffer_milli = w_cfg("macro_corp_expand_buffer_milli", 2000000),
    lic_buffer_milli = w_cfg("macro_corp_lic_buffer_milli", 1400000),
  }
end

-- 3. PRM+ 5x8 非传递舰船学说克制收益矩阵求解 (`compute_prm_doctrine_payoffs`)
function M.compute_prm_doctrine_payoffs(ctx)
  local mat = DATA.ai.prm_and_pricing.prm_payoff_matrix
  local order = {
    "spinal_kinetic_kiter",
    "honeycomb_pd_wall",
    "boarding_assault_carrier",
    "anti_swarm_thermal_sweeper",
    "armed_logistics_ark",
  }
  local armor = ctx.heavy_armor_pd_share_bp or 0
  local board = ctx.boarding_assault_share_bp or 0
  local wolf = ctx.missile_wolfpack_share_bp or 0
  local hollow = ctx.hollow_megabay_capital_share_bp or 0
  local kiter = ctx.spinal_kinetic_share_bp or 0
  local thm = ctx.thermal_sweeper_share_bp or 0
  local swarm = ctx.bio_swarm_share_bp or 0
  local peace = ctx.peacetime_logistics_opportunity_bp or 0
  local bonuses = ctx.own_tech_bonuses_bp or { 0, 0, 0, 0, 0 }

  local raw_scores = {}
  local payoffs_bp = {}
  for i = 1, 5 do
    local row = mat[order[i]]
    local raw = armor * (row.heavy_armor_pd or 0)
      + hollow * (row.hollow_megabay_capital or 0)
      + thm * (row.thermal_sweeper or 0)
      + wolf * (row.missile_wolfpack or 0)
      + board * (row.boarding_assault or 0)
      + swarm * (row.bio_swarm or 0)
      + peace * (row.peacetime_logistics or 0)
      + kiter * (row.spinal_kinetic or 0)
    raw_scores[i] = raw
    payoffs_bp[i] = trunc_div(raw, 10000) + (bonuses[i] or 0)
  end

  return {
    raw_scores = raw_scores,
    payoffs_bp = payoffs_bp,
  }
end

-- 4. 造船公司 RFQ 动态报价利润率决策 (`evaluate_rfq_bid_margin`)
function M.evaluate_rfq_bid_margin(ctx)
  local cfg = DATA.ai.prm_and_pricing.rfq_pricing
  local base_weight = w_cfg("baseline_corp_rfq_markup_bp", 12200)
  local live_weight = ctx.corp_rfq_markup_bp or base_weight
  local weight_delta = live_weight - base_weight

  local margin = cfg.base_margin_bp + weight_delta
  if ctx.is_monopoly_hull == true then
    margin = margin + cfg.monopoly_bonus_bp
  end
  if ctx.at_war == true then
    margin = margin + cfg.wartime_bonus_bp
  end
  if ctx.low_cash == true then
    margin = margin + cfg.low_cash_discount_bp
  end
  local min_m = cfg.min_margin_bp
  if min_m < 0 then min_m = 0 end
  local max_m = cfg.max_margin_bp
  if max_m < min_m then max_m = min_m end

  margin = CTX.clamp(margin, min_m, max_m)
  local desired_mult = CTX.clamp(10000 + margin, 10000, 50000)
  local min_no_loss_mult = CTX.clamp(10000 + min_m, 10000, desired_mult)
  return {
    margin_bp = margin,
    price_mult_bp = desired_mult,
    min_no_loss_mult_bp = min_no_loss_mult,
  }
end

-- 5. 海军部海试揭晓后的首舰转正 / 定向改图 / 裁撤后续舰 / 转卖行商决策 (`evaluate_sea_trial_settlement_choice`)
function M.evaluate_sea_trial_settlement_choice(ctx)
  local outcome = ctx.outcome or "on_target_or_exceeded"
  local swarm_active = ctx.swarm_active == true
  local treasury_cr = (ctx.treasury_milli or 0) // 1000
  local agreed_cr = (ctx.agreed_price_milli or 1000000) // 1000
  local revision_count = ctx.revision_count or 0
  local is_bare_hull = ctx.bare_hull_core_stage == true
  local pd_milli = ctx.pd_intercept_milli or 0
  local swarm_min_pd = w_cfg("sea_trial_swarm_min_pd_milli", 18000)
  local trunc_mult = w_cfg("sea_trial_truncate_treasury_mult", 2)

  if outcome == "safety_redline_failed" then
    if is_bare_hull then
      return { action = "sell_bare_hull_to_voyager", revision_directive = "" }
    end
    return { action = "reject_convert_merchant", revision_directive = "" }
  end

  if swarm_active and pd_milli < swarm_min_pd and revision_count == 0 then
    return { action = "request_revision", revision_directive = "boost_thermal_anti_swarm" }
  end

  if treasury_cr * trunc_mult < agreed_cr and is_bare_hull then
    return { action = "accept_lead_truncate_series", revision_directive = "" }
  end

  if outcome == "minor_shortfall" and revision_count == 0 and (not swarm_active) then
    return { action = "request_revision", revision_directive = "boost_armor_reliability" }
  end

  if is_bare_hull then
    return { action = "outfit_bare_hull_to_lead_ship", revision_directive = "" }
  end
  return { action = "accept_recalibrated", revision_directive = "" }
end

-- 6. 造船巨企月度运营规划（基础科研预算、4类部件原型机状态机、矿权竞拍、勘探单/出口试制/贵族私单/特许状应答）
function M.plan_corp_monthly_operations(ctx)
  local corp_cash = ctx.corp_cash_milli or 0
  local rd_pause_cash = ctx.corp_rd_pause_cash_milli or w_cfg("corp_rd_pause_cash_milli", 550000)
  if rd_pause_cash < 0 then rd_pause_cash = 0 end
  local rd_full_cash = ctx.corp_rd_full_cash_milli or w_cfg("corp_rd_full_cash_milli", 1400000)
  if rd_full_cash < rd_pause_cash then rd_full_cash = rd_pause_cash end

  local cur_month = ctx.cur_month or 0
  local dividend_payable = ctx.dividend_payable_milli or 0

  -- A) 早期基础物理/材料科研预算
  local unified_start = w_cfg("sci_unified_rd_start_month", 3)
  local desired_sci = 0
  if cur_month < unified_start and dividend_payable <= 0 and corp_cash >= rd_full_cash then
    if ctx.all_custom_certified == true then
      if corp_cash >= w_cfg("sci_all_cert_cash_milli", 9000000) then
        desired_sci = w_cfg("sci_all_cert_budget_milli", 15000)
      end
    else
      desired_sci = CTX.clamp(
        CTX.mul_bp(corp_cash, w_cfg("sci_cash_share_bp", 100)),
        w_cfg("sci_min_budget_milli", 30000),
        w_cfg("sci_max_budget_milli", 90000)
      )
    end
  end
  local cur_basic_sci = ctx.cur_basic_sci_milli or 0
  local cur_mat_sci = ctx.cur_mat_sci_milli or 0
  local need_zero = (desired_sci == 0) and (cur_basic_sci > 0 or cur_mat_sci > 0)
  local emit_sci_budget = need_zero or (math.abs(cur_basic_sci - desired_sci) >= w_cfg("sci_rebalance_delta_milli", 30000))

  -- B) 部件原型测试-迭代-新设计-专利注册状态机
  local proto_min_cash = w_cfg("sci_proto_min_cash_milli", 1200000)
  if rd_pause_cash > proto_min_cash then proto_min_cash = rd_pause_cash end
  local proto_action = "none"
  local proto_archetype_index = -1
  local should_register_patent = false

  if dividend_payable == 0 and corp_cash >= proto_min_cash then
    if ctx.any_bench_testing ~= true then
      if (ctx.first_draft_id or "") ~= "" then
        proto_action = "bench_test"
      elseif (ctx.first_iter_id or "") ~= "" then
        proto_action = "iterate"
      elseif (ctx.custom_component_count or 0) < 4 then
        proto_action = "design_new"
        proto_archetype_index = ctx.custom_component_count or 0
      end
    end
    if (ctx.unpatented_certified_innovation_bp or 0) >= w_cfg("sci_patent_min_innovation_bp", 10600) then
      should_register_patent = true
    end
  end

  -- C) 旧版 R&D 项目组暂停与分配
  local pause_legacy_rd = (cur_month >= unified_start) and (corp_cash < rd_pause_cash) and ((ctx.used_rd_teams or 0) > 0)
  local assign_legacy_rd = ((ctx.free_rd_teams or 0) > 0) and (dividend_payable == 0) and (cur_month < unified_start or corp_cash >= rd_full_cash)

  -- D) 矿权特许竞拍计算
  local reserved_cash = ctx.reserved_cash_milli or 0
  local bid_concession = nil
  if dividend_payable == 0 and ctx.first_auction ~= nil then
    local auc = ctx.first_auction
    local upfront = CTX.mul_bp(auc.min_upfront_milli or 0, w_cfg("concession_upfront_markup_bp", 10500))
    local bond = auc.performance_bond_milli or 0
    local needed = upfront + bond + w_cfg("concession_buffer_milli", 600000)
    if corp_cash - reserved_cash >= needed then
      local committed = CTX.mul_bp(auc.deposit_capacity_milli or 20000, w_cfg("concession_output_commit_bp", 8500))
      local min_out = w_cfg("concession_min_output_milli", 5000)
      if committed < min_out then committed = min_out end
      reserved_cash = reserved_cash + upfront + bond
      bid_concession = {
        auction_id = auc.id,
        upfront_bid_milli = upfront,
        committed_output_milli = committed,
      }
    end
  end

  -- E) 勘探局造船邀约收益核验
  local respond_survey = false
  local accept_survey = false
  local small_busy = ctx.small_busy or 0
  local small_berths = ctx.small_berths or 0
  if small_busy < small_berths and (corp_cash - reserved_cash >= w_cfg("survey_offer_min_cash_milli", 300000)) and ctx.survey_offer ~= nil then
    respond_survey = true
    local due = ctx.survey_offer.est_due_milli or 0
    local rew = ctx.survey_offer.reward_milli or 0
    accept_survey = (due > 0) and (rew >= CTX.mul_bp(due, w_cfg("survey_offer_min_margin_bp", 10500)))
    if accept_survey then
      small_busy = small_busy + 1
    end
  end

  -- F) 商业小船外贸试制利润率与现金安全垫核验
  local start_export_build = false
  local export_ceiling_milli = 0
  if ctx.can_consider_export == true
    and small_busy < small_berths
    and (corp_cash - reserved_cash >= w_cfg("export_build_min_cash_milli", 2200000))
    and ctx.export_quote ~= nil
  then
    local eq = ctx.export_quote
    local due = eq.due_milli or 0
    local ask = eq.ask_milli or 0
    local ceiling = CTX.mul_bp(due, w_cfg("export_build_ceiling_bp", 10500))
    local profitable = (due > 0) and (ask >= CTX.mul_bp(due, w_cfg("export_build_min_margin_bp", 11200)))
    if profitable and eq.feasible == true and (corp_cash - reserved_cash >= ceiling + w_cfg("export_build_reserve_milli", 1800000)) then
      start_export_build = true
      export_ceiling_milli = ceiling
      reserved_cash = reserved_cash + ceiling
    end
  end

  -- G) 贵族私单与特许状修订应答
  local house_replies = {}
  local deals = ctx.house_deals or {}
  local deal_margin_bp = w_cfg("house_deal_min_margin_bp", 10800)
  for i = 1, #deals do
    local d = deals[i]
    local due = d.est_due_milli or 0
    local rew = d.reward_milli or 0
    local ok = (d.legal == true) and (due > 0) and (rew >= CTX.mul_bp(due, deal_margin_bp))
    house_replies[i] = {
      deal_id = d.id,
      accept = ok,
    }
  end

  local respond_charter = false
  local accept_charter = false
  if ctx.pending_lord_charter ~= nil then
    respond_charter = true
    local p = ctx.pending_lord_charter
    accept_charter = ((p.corp_tax_bp or 9999) <= w_cfg("charter_corp_max_tax_bp", 3000))
      and ((p.profit_share_bp or 9999) <= w_cfg("charter_corp_max_profit_share_bp", 2500))
      and ((p.reserved_labor_bp or 0) >= w_cfg("charter_corp_min_reserved_labor_bp", 1500))
  end

  return {
    emit_sci_budget = emit_sci_budget,
    desired_sci_milli = desired_sci,
    physics_weights_bp = { 2800, 2600, 2200, 2400 },
    materials_weights_bp = { 2600, 2600, 2600, 2200 },
    proto_action = proto_action,
    proto_archetype_index = proto_archetype_index,
    should_register_patent = should_register_patent,
    pause_legacy_rd = pause_legacy_rd,
    assign_legacy_rd = assign_legacy_rd,
    max_teams_per_project = w_cfg("rd_max_teams_per_project", 3),
    overhaul_max_per_month = w_cfg("overhaul_max_per_month", 2),
    overhaul_min_polity_cash_milli = w_cfg("overhaul_min_polity_cash_milli", 150000),
    bid_concession = bid_concession,
    respond_survey = respond_survey,
    accept_survey = accept_survey,
    start_export_build = start_export_build,
    export_ceiling_milli = export_ceiling_milli,
    house_replies = house_replies,
    respond_charter = respond_charter,
    accept_charter = accept_charter,
    reserved_cash_milli = reserved_cash,
  }
end

-- 7. 海军部任务窗口与舰船全寿命任务效用估值 (`evaluate_mission_value`)
function M.evaluate_mission_value(ctx)
  local tac = DATA.ai.sovereign_geopolitics.tactical_and_admiralty
  local base_window = ctx.base_horizon_days or 360
  if ctx.has_reinforcement_emergency == true then
    base_window = (base_window + 1) // 2
  elseif ctx.at_war == true then
    base_window = base_window + (ctx.hops or 1) * 60
  end

  if ctx.only_window == true then
    return { window_days = base_window }
  end

  if ctx.valid ~= true or (ctx.price_milli or 0) <= 0 or (ctx.delta_v_milli or 0) < (ctx.min_required_dv_milli or 0) then
    return { window_days = base_window, value = 0 }
  end

  local window = base_window
  local scale = ctx.yard_scale or "small"
  if scale == "medium" and window < tac.mission_medium_min_window_days then
    window = tac.mission_medium_min_window_days
  elseif scale == "capital" and window < tac.mission_capital_min_window_days then
    window = tac.mission_capital_min_window_days
  end

  local travel = ctx.one_way_travel_days or 0
  local build_days = ctx.build_days or 0
  local active = window - build_days - travel * 2
  if active <= 0 then
    return { window_days = base_window, value = 0 }
  end

  local supply = ctx.supply_per_day_milli or 0
  if supply < 0 then supply = 0 end
  local e_qty = supply // tac.mission_energy_supply_div
  if e_qty < tac.mission_energy_min_milli then e_qty = tac.mission_energy_min_milli end
  local f_qty = ((ctx.crew_nominal or 0) * tac.mission_food_per_1k_crew_milli + 999) // 1000
  local rel = ctx.reliability_bp or 10000
  if rel > 10000 then rel = 10000 end
  local a_qty = (supply * (10000 - rel)) // tac.mission_alloy_rel_denom

  local per_day = ((ctx.energy_price_milli or 2000) * e_qty) // 1000
    + ((ctx.food_price_milli or 1500) * f_qty) // 1000
    + ((ctx.alloys_price_milli or 5500) * a_qty) // 1000

  local total_cost = (ctx.price_milli or 1) + per_day * (active + travel * 2)
  if total_cost < 1 then total_cost = 1 end

  local eff_hp = (ctx.max_hp_milli or 0) + (ctx.armor_milli or 0) * tac.mission_armor_hp_mult
  if eff_hp < 0 then eff_hp = 0 end
  local pen = ctx.penetration_milli or 0
  if pen < tac.mission_min_pen_milli then pen = tac.mission_min_pen_milli end

  local hp_root = CTX.isqrt(eff_hp)
  local pen_root = CTX.isqrt(pen)
  local fp = ctx.firepower_milli or 0
  if fp < 0 then fp = 0 end

  -- Intermediate product fits i128 via CTX.mul_div_round; check exact i64 fit first:
  local step1 = ((fp * hp_root * pen_root) // tac.mission_power_div) * (ctx.reliability_bp or 10000)
  local val = CTX.mul_div_round(step1, active, total_cost)
  if step1 <= (9000000000000000000 // (active + 1)) then
    val = (step1 * active) // total_cost
  end

  return {
    window_days = base_window,
    value = val,
  }
end

-- 8. 海军最佳采购批次与技术指标选择 (`select_best_procurement`)
function M.select_best_procurement(ctx)
  local tac = DATA.ai.sovereign_geopolitics.tactical_and_admiralty
  local cash = ctx.cash_milli or 0
  local gap = ctx.gap or 0
  if gap <= 0 or cash <= 0 then
    return { found = false }
  end

  local battleline_only = (ctx.battleline_only == true)
  local urgent = (ctx.urgent == true)
  local has_home_corp = (ctx.has_home_corp == true)
  local corp_tax_bp = ctx.corp_tax_bp or 1500
  local base_win_res = M.evaluate_mission_value({
    only_window = true,
    base_horizon_days = ctx.base_horizon_days or 360,
    has_reinforcement_emergency = urgent,
    at_war = ctx.at_war == true,
    hops = ctx.hops or 1,
  })
  local m_win = base_win_res.window_days

  local best = nil
  local highest = 0

  local hulls = ctx.hull_candidates or {}
  for i = 1, #hulls do
    local h = hulls[i]
    local unit_price = h.unit_price_milli or 0
    if unit_price > 0 and unit_price <= cash then
      local days = h.delivery_days_per_ship or 30
      if days < 1 then days = 1 end
      local travel_one = h.one_way_travel_days or 0
      local travel_round = 4 + 2 * travel_one
      local scale = h.yard_scale or "small"

      local eff_window = m_win
      if battleline_only and (not urgent) then
        local sh = days + tac.proc_battleline_small_horizon_days
        if scale == "capital" then
          sh = days + tac.proc_battleline_cap_horizon_days
        elseif scale == "medium" then
          sh = days + tac.proc_battleline_med_horizon_days
        end
        if sh + travel_round > eff_window then
          eff_window = sh + travel_round
        end
      else
        local mh = days + tac.proc_tactical_small_horizon_days + travel_round
        if scale == "capital" then
          mh = days + tac.proc_tactical_cap_horizon_days + travel_round
        elseif scale == "medium" then
          mh = days + tac.proc_tactical_med_horizon_days + travel_round
        end
        if mh > eff_window then
          eff_window = mh
        end
      end

      local avail_days = eff_window - travel_round
      if avail_days < 0 then avail_days = 0 end
      local max_batch = tac.proc_max_batch_screens
      if battleline_only then max_batch = tac.proc_max_batch_battleline end

      local qty = gap
      if max_batch < qty then qty = max_batch end
      local aff = cash // unit_price
      if aff < qty then qty = aff end
      local time_fit = 0
      if avail_days > 0 then
        time_fit = (avail_days - 1) // days
      end
      if time_fit < qty then qty = time_fit end

      if qty > 0 then
        local score = 0
        local eff_hp_flat = (h.max_hp_milli or 0) + (h.armor_milli or 0)
        if eff_hp_flat < 0 then eff_hp_flat = 0 end
        local flat_pwr = (h.firepower_milli or 0) * CTX.isqrt(eff_hp_flat) * (h.reliability_bp or 10000)

        if battleline_only and (not urgent) then
          local act = eff_window - (days * qty + 4) - travel_one * 2
          if act < tac.proc_min_active_days then act = tac.proc_min_active_days end
          score = (flat_pwr * act) // unit_price
        else
          local mv = M.evaluate_mission_value({
            base_horizon_days = ctx.base_horizon_days or 360,
            has_reinforcement_emergency = urgent,
            at_war = ctx.at_war == true,
            hops = ctx.hops or 1,
            valid = h.valid,
            price_milli = unit_price,
            delta_v_milli = h.delta_v_milli,
            min_required_dv_milli = ctx.need_dv_milli,
            yard_scale = scale,
            one_way_travel_days = travel_one,
            build_days = days * qty + 4,
            supply_per_day_milli = h.supply_per_day_milli,
            crew_nominal = h.crew_nominal,
            reliability_bp = h.reliability_bp,
            max_hp_milli = h.max_hp_milli,
            armor_milli = h.armor_milli,
            penetration_milli = h.penetration_milli,
            firepower_milli = h.firepower_milli,
            energy_price_milli = ctx.energy_price_milli,
            food_price_milli = ctx.food_price_milli,
            alloys_price_milli = ctx.alloys_price_milli,
          }).value
          if mv > 0 then
            score = mv
          else
            local act_eval = eff_window - (days * qty + 4)
            if act_eval < tac.proc_min_active_days then act_eval = tac.proc_min_active_days end
            score = (flat_pwr * act_eval) // unit_price
          end
        end

        if score > highest then
          local cap_price = unit_price
          if has_home_corp and (not urgent) then
            local local_lim = CTX.mul_bp(unit_price, 10000 + (corp_tax_bp // 2))
            local per_q = cash // qty
            cap_price = local_lim
            if per_q < cap_price then cap_price = per_q end
          end
          highest = score
          best = {
            found = true,
            is_demo = false,
            hull_class = h.hull_class,
            quantity = qty,
            min_armor_milli = h.min_armor_milli,
            min_firepower_milli = h.min_firepower_milli,
            min_delta_v_milli = ctx.need_dv_milli,
            max_crew_nominal = h.max_crew_nominal,
            lead_days = days * qty + 4,
            price_cap_milli = cap_price,
          }
        end
      end
    end
  end

  local demos = ctx.demo_candidates or {}
  for i = 1, #demos do
    local d = demos[i]
    local mv = M.evaluate_mission_value({
      base_horizon_days = ctx.base_horizon_days or 360,
      has_reinforcement_emergency = urgent,
      at_war = ctx.at_war == true,
      hops = ctx.hops or 1,
      valid = true,
      price_milli = d.price_milli,
      delta_v_milli = d.delta_v_milli,
      min_required_dv_milli = ctx.need_dv_milli,
      yard_scale = d.yard_scale,
      one_way_travel_days = d.one_way_travel_days,
      build_days = (d.lead_days or 30) + 4,
      supply_per_day_milli = d.supply_per_day_milli,
      crew_nominal = d.crew_nominal,
      reliability_bp = d.reliability_bp,
      max_hp_milli = d.max_hp_milli,
      armor_milli = d.armor_milli,
      penetration_milli = d.penetration_milli,
      firepower_milli = d.firepower_milli,
      energy_price_milli = ctx.energy_price_milli,
      food_price_milli = ctx.food_price_milli,
      alloys_price_milli = ctx.alloys_price_milli,
    }).value
    if mv > highest then
      highest = mv
      best = {
        found = true,
        is_demo = true,
        blueprint_id = d.blueprint_id,
        hull_class = d.hull_class,
        quantity = 1,
        min_armor_milli = d.armor_milli,
        min_firepower_milli = d.firepower_milli,
        min_delta_v_milli = ctx.need_dv_milli,
        max_crew_nominal = d.crew_nominal,
        lead_days = (d.lead_days or 30) + 4,
        price_cap_milli = d.price_milli,
      }
    end
  end

  if best == nil then
    return { found = false }
  end
  return best
end

-- 9. 领主月度战略运营规划（托管船厂纾困、征兵、舰队规模缺口、深空勘探、宣称星系评分、殖民与分封/委任）
function M.plan_sovereign_monthly_operations(ctx)
  local treasury = ctx.treasury_milli or 0
  local spendable = ctx.spendable_milli or 0
  local pub_reserve = ctx.public_reserve_milli or 0
  local at_war = (ctx.at_war == true)
  local is_rival = (ctx.is_rival == true)

  -- 1) 母国巨企破产接管纾困 / 困境早期救助 / 0欠薪复工注资（严格守住国库国防底线，仅动用真实盈余）
  local receivership_action = "none"
  local subsidy_milli = 0
  if ctx.host_corp ~= nil then
    local hc = ctx.host_corp
    local wages = hc.wages_payable_milli or 0
    local arrears = hc.arrears_milli or 0
    local corp_cash = hc.cash_milli or 0
    local recovery_floor = hc.recovery_cash_floor_milli or w_cfg("receivership_recap_buffer_milli", 450000)
    local cash_gap = recovery_floor - corp_cash
    if cash_gap < 0 then cash_gap = 0 end
    local partial_min = w_cfg("receivership_partial_min_milli", 250000)

    if hc.receivership_active == true then
      local buf = w_cfg("receivership_wage_buffer_milli", 500000)
      local need = wages + buf
      local min_need = w_cfg("receivership_min_need_milli", 600000)
      if need < min_need then need = min_need end
      need = need + arrears

      -- 若已无欠薪无逾期、仅缺复工安全垫，且和平期（或战时盈余充裕）国库有真实盈余，精准补齐复工现金解除托管
      if wages == 0 and arrears == 0 then
        local recap_need = cash_gap + 50000
        if recap_need < partial_min then recap_need = partial_min end
        if (not at_war and spendable >= recap_need) or (at_war and spendable >= recap_need * 2) then
          subsidy_milli = recap_need
          spendable = spendable - recap_need
          if spendable < 0 then spendable = 0 end
          receivership_action = "subsidize_only"
        elseif (not at_war and spendable >= need) or (at_war and spendable >= need * 2) then
          receivership_action = "branch_1"
          spendable = spendable - need
          if spendable < 0 then spendable = 0 end
        else
          receivership_action = "branch_3"
        end
      elseif (not at_war and spendable >= need) or (at_war and spendable >= need * 2) then
        receivership_action = "branch_1"
        spendable = spendable - need
        if spendable < 0 then spendable = 0 end
      else
        -- 仅在国库有真实盈余且未处于战时军费紧缺时，用不超过一半盈余做部分清欠救助
        local rescue_cap = spendable // 2
        if (not at_war) and rescue_cap >= partial_min and (wages > 0 or arrears > 0) then
          local want = wages + arrears
          local max_g = w_cfg("distress_max_grant_milli", 900000)
          if want > max_g then want = max_g end
          local part = rescue_cap
          if want < part then part = want end
          subsidy_milli = part
          spendable = spendable - part
          if spendable < 0 then spendable = 0 end
        end
        receivership_action = "branch_3"
      end
    else
      -- 事前救助仅在巨企真实出现欠薪困境或银行逾期且国库有充裕盈余时触发（战时优先下军购订单造血）
      local distress_m = hc.distress_months or 0
      local real_distress = (distress_m >= w_cfg("distress_preempt_months", 1))
        or (wages > 0)
        or (arrears > 0)
      local min_sp = w_cfg("distress_min_spendable_milli", 400000)
      if real_distress and (not at_war) and spendable >= min_sp then
        local grant = wages + arrears + w_cfg("distress_wage_extra_milli", 450000)
        local max_g = w_cfg("distress_max_grant_milli", 900000)
        if grant > max_g then grant = max_g end
        local cap = spendable // 2
        if grant > cap then grant = cap end
        if grant >= partial_min then
          subsidy_milli = grant
          spendable = spendable - grant
          if spendable < 0 then spendable = 0 end
          receivership_action = "subsidize_only"
        end
      end
    end
  end

  -- 2) 海军兵员征召与训练
  local desired_buf = w_cfg("peacetime_crew_buffer_persons", 20000)
  if at_war then
    desired_buf = w_cfg("wartime_crew_buffer_persons", 40000)
  end
  local shortfall = (ctx.unfilled_crew or 0) + desired_buf - (ctx.reserve_and_training or 0)
  local draft_planet_id = ""
  local draft_persons = 0
  if shortfall >= w_cfg("min_draft_shortfall_persons", 1000) and spendable >= w_cfg("min_draft_spendable_milli", 200000) then
    local util_bp = ctx.ai_draft_utilization_bp or w_cfg("ai_draft_utilization_bp", 8000)
    local best_want = 0
    local d_planets = ctx.draft_planets or {}
    for i = 1, #d_planets do
      local dp = d_planets[i]
      local raw_w = ((dp.allowed_persons or 0) * util_bp) // 10000
      if shortfall < raw_w then raw_w = shortfall end
      local want = (raw_w // 1000) * 1000
      if want >= 1000 and want > best_want then
        best_want = want
        draft_planet_id = dp.planet_id
      end
    end
    if draft_planet_id ~= "" then
      local cost_per_1k = ctx.training_cost_per_1k_milli or 10000
      if cost_per_1k < 1 then cost_per_1k = 1 end
      local aff = (spendable * 1000) // cost_per_1k
      local p = best_want
      if aff < p then p = aff end
      p = (p // 1000) * 1000
      if p >= 1000 then
        draft_persons = p
        spendable = spendable - (p // 1000) * cost_per_1k
        if spendable < 0 then spendable = 0 end
      else
        draft_planet_id = ""
      end
    end
  end

  -- 3) 舰队编制目标规模与护卫/主力配比
  local owned_sys = ctx.owned_sys_count or 1
  if owned_sys < 1 then owned_sys = 1 end
  local ships_bp = ctx.lord_ships_per_system_bp or w_cfg("lord_ships_per_system_bp", 15000)
  local target_ships = (owned_sys * ships_bp) // 10000
  local min_ts = w_cfg("min_target_ships", 3)
  if target_ships < min_ts then target_ships = min_ts end
  if at_war then
    target_ships = (target_ships * w_cfg("wartime_ships_mult_num", 3)) // w_cfg("wartime_ships_mult_den", 2)
  end
  local cur_plus_pend = (ctx.small_warships or 0) + (ctx.cap_warships or 0) + (ctx.pending_ships or 0)
  local fleet_gap = target_ships - cur_plus_pend
  if fleet_gap < 0 then fleet_gap = 0 end

  local scr_ratio = w_cfg("screen_to_capital_ratio", 3)
  local scr_floor = (ctx.cap_warships or 0) * scr_ratio
  local min_scr = w_cfg("min_screen_ships", 4)
  if scr_floor < min_scr then scr_floor = min_scr end
  local need_screens = ((ctx.small_warships or 0) < scr_floor)

  local bl_floor = (ctx.cap_warships or 0) * scr_ratio
  local min_bl_scr = w_cfg("battleline_min_screen_ships", 6)
  if bl_floor < min_bl_scr then bl_floor = min_bl_scr end
  local need_battleline = (not at_war) and (ctx.has_reinforcement_emergency ~= true) and ((ctx.small_warships or 0) >= bl_floor)

  -- 4) 邻接已勘探无主星系宣称节奏与评分
  local cadence_mod = w_cfg("claim_cadence_mod", 3)
  local claim_cadence_ok = ((ctx.actual_owned_sys_count or 1) < w_cfg("claim_early_owned_sys_cap", 4))
    or (
      (ctx.in_progress_colonies or 0) == 0
      and (ctx.unsettled_owned_habitable or 0) <= 1
      and (((ctx.cur_month or 0) + (ctx.polity_byte_sum or 0)) % cadence_mod == 0)
    )

  local best_claim_sys_id = ""
  local claim_cands = ctx.claim_candidates or {}
  local rival_exp_bp = ctx.rival_expansion_bp or w_cfg("rival_expansion_bp", 11000)
  local best_claim_sc = nil
  for i = 1, #claim_cands do
    local cc = claim_cands[i]
    local sc = w_cfg("claim_base_score", 100)
    if cc.is_contested_frontier == true then
      sc = sc + w_cfg("claim_contested_bonus", 180)
    end
    if cc.is_chokepoint == true then
      sc = sc + w_cfg("claim_chokepoint_bonus", 90)
    end
    if cc.has_habitable == true then
      sc = sc + w_cfg("claim_habitable_bonus", 140)
    end
    if is_rival then
      sc = (sc * rival_exp_bp) // 10000
    end
    if best_claim_sc == nil or sc > best_claim_sc or (sc == best_claim_sc and cc.system_id < best_claim_sys_id) then
      best_claim_sc = sc
      best_claim_sys_id = cc.system_id
    end
  end

  return {
    receivership_action = receivership_action,
    subsidy_milli = subsidy_milli,
    draft_planet_id = draft_planet_id,
    draft_persons = draft_persons,
    spendable_after_draft_milli = spendable,
    target_ships = target_ships,
    fleet_gap = fleet_gap,
    need_screens = need_screens,
    need_battleline = need_battleline,
    max_active_surveys = w_cfg("max_active_surveys", 4),
    max_new_surveys_per_month = w_cfg("max_new_surveys_per_month", 2),
    claim_cadence_ok = claim_cadence_ok,
    claim_min_spendable_milli = w_cfg("claim_min_spendable_milli", 200000),
    claim_cost_milli = w_cfg("claim_cost_milli", 150000),
    best_claim_sys_id = best_claim_sys_id,
    colonize_base_cost_milli = w_cfg("colonize_base_cost_milli", 350000),
    colonize_extra_frontier_cap = w_cfg("colonize_extra_frontier_cap", 4),
    colonize_extra_buffer_milli = w_cfg("colonize_extra_buffer_milli", 600000),
    delegate_rich_spend_milli = w_cfg("delegate_rich_spend_milli", 200000),
    delegate_rich_salary_floor_milli = w_cfg("delegate_rich_salary_floor_milli", 110000),
    delegate_lean_salary_floor_milli = w_cfg("delegate_lean_salary_floor_milli", 75000),
    delegate_max_seed_grant_milli = w_cfg("delegate_max_seed_grant_milli", 200000),
    delegate_min_pop = w_cfg("delegate_min_pop", 200),
    delegate_gov_retention_bp = w_cfg("delegate_gov_retention_bp", 2500),
  }
end

return M
