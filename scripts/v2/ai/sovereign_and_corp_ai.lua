-- StarCompany V2 领主与造船巨企宏观战略及 PRM+ 博弈定价脚本 (`scripts/v2/ai/sovereign_and_corp_ai.lua`)
-- 严守契约：
-- 1. 仅消费脱敏公开事实与本方私有视角 (`ScopedFacts`)，零隐藏真值/敌方私有蓝图访问；
-- 2. 所有战略权重、5x8 PRM+ 非传递克制收益矩阵与报价利润率从 `DATA.ai` 读取；
-- 3. 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`。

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

-- 1. 领主宏观战略评估：权衡财政税负（刺激民间资本创新 vs 战时筹款）、扩张/围堵与舰队现代化
function M.evaluate_sovereign_strategy(ctx)
  local at_war = ctx.at_war == true
  local swarm_active = ctx.swarm_active == true
  local treasury_cr = (ctx.treasury_milli or 0) // 1000
  local priv_cap_bp = ctx.private_capital_index_bp or 10000
  local top_hegemon_share_bp = ctx.top_hegemon_share_bp or 1500
  local own_share_bp = ctx.own_power_share_bp or 1500
  local war_fatigue_bp = ctx.avg_war_fatigue_bp or 0

  local tax_stance = "hold"
  if swarm_active or (at_war and treasury_cr < 1800) then
    tax_stance = "wartime_raise"
  elseif (not at_war) and treasury_cr >= 2600 and priv_cap_bp < 10500 then
    tax_stance = "stimulate_private_capital"
  elseif (not at_war) and war_fatigue_bp >= 4000 then
    tax_stance = "relief_cut"
  end

  local diplo_stance = "opportunistic_balance"
  if swarm_active then
    diplo_stance = "pan_galactic_coalition"
  elseif top_hegemon_share_bp >= 3200 and own_share_bp + 600 < top_hegemon_share_bp then
    diplo_stance = "contain_hegemon"
  elseif (not at_war) and treasury_cr >= 3500 then
    local agg = w_cfg("rival_aggression_bp", 10000)
    if agg >= 10000 then
      diplo_stance = "expand_frontier"
    end
  end

  local prefer_modernize = (not at_war) and (ctx.avg_fleet_age_months or 0) >= 48
  return {
    tax_stance = tax_stance,
    diplo_stance = diplo_stance,
    prefer_modernize = prefer_modernize,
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

  local target_focus_count = 2
  if forced_broad and cash_cr >= 800 then
    if priv_cap_bp < 5800 and cash_cr >= 1600 then
      target_focus_count = 4
    else
      target_focus_count = 3
    end
  elseif month >= 25 and (cash_cr < 1400 or top_own_gen >= 4) then
    target_focus_count = 1
  end

  local should_expand_yards = (cash_cr >= expand_floor_cr) and ((ctx.active_backlog_jobs or 0) >= 2)
  local prefer_vendor_licensing = (not forced_broad) and (priv_cap_bp >= 8500)

  return {
    target_focus_count = target_focus_count,
    should_expand_yards = should_expand_yards,
    prefer_vendor_licensing = prefer_vendor_licensing,
  }
end

-- 3. PRM+ 5x8 非传递舰船学说克制收益矩阵求解 (`compute_prm_doctrine_payoffs`)
-- 彻底由 `DATA.ai.prm_and_pricing.prm_payoff_matrix` 驱动，改 JSON/Lua 即可改变全银河舰队克制博弈元！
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
    payoffs_bp[i] = (raw // 10000) + (bonuses[i] or 0)
  end

  return {
    raw_scores = raw_scores,
    payoffs_bp = payoffs_bp,
  }
end

-- 4. 造船公司 RFQ 动态报价利润率决策 (`evaluate_rfq_bid_margin`)
function M.evaluate_rfq_bid_margin(ctx)
  local cfg = DATA.ai.prm_and_pricing.rfq_pricing
  local margin = cfg.base_margin_bp
  if ctx.is_monopoly_hull == true then
    margin = margin + cfg.monopoly_bonus_bp
  end
  if ctx.at_war == true then
    margin = margin + cfg.wartime_bonus_bp
  end
  if ctx.low_cash == true then
    margin = margin + cfg.low_cash_discount_bp
  end
  margin = CTX.clamp(margin, cfg.min_margin_bp, cfg.max_margin_bp)
  return {
    margin_bp = margin,
    price_mult_bp = 10000 + margin,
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

  if outcome == "safety_redline_failed" then
    if is_bare_hull then
      return { action = "sell_bare_hull_to_voyager", revision_directive = "" }
    end
    return { action = "reject_convert_merchant", revision_directive = "" }
  end

  if swarm_active and pd_milli < 18000 and revision_count == 0 then
    return { action = "request_revision", revision_directive = "boost_thermal_anti_swarm" }
  end

  if treasury_cr * 2 < agreed_cr and is_bare_hull then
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

return M
