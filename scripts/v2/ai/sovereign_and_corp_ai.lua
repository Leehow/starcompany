-- StarCompany V2 领主与造船巨企宏观战略政策脚本 (`scripts/v2/ai/sovereign_and_corp_ai.lua`)
-- 严守契约：
-- 1. 仅消费脱敏公开事实与本方私有视角 (`ScopedFacts`)，零隐藏真值/敌方私有蓝图访问；
-- 2. 战略倾向与优先级建议输出给 Rust 权威仲裁层 (`ai.rs:3588-3622`) 统一核验落账；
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

-- 领主宏观战略评估：权衡财政税负（刺激民间资本创新 vs 战时筹款）、扩张/围堵与舰队现代化
function M.evaluate_sovereign_strategy(ctx)
  local at_war = ctx.at_war == true
  local swarm_active = ctx.swarm_active == true
  local treasury_cr = (ctx.treasury_milli or 0) // 1000
  local priv_cap_bp = ctx.private_capital_index_bp or 10000
  local top_hegemon_share_bp = ctx.top_hegemon_share_bp or 1500
  local own_share_bp = ctx.own_power_share_bp or 1500
  local war_fatigue_bp = ctx.avg_war_fatigue_bp or 0

  -- 1. 财政税率倾向：和平期若民间资本活力偏低 (<9500) 且国库充裕，主动降税养民间创新飞轮！
  local tax_stance = "hold"
  if swarm_active or (at_war and treasury_cr < 1800) then
    tax_stance = "wartime_raise"
  elseif (not at_war) and treasury_cr >= 2600 and priv_cap_bp < 10500 then
    tax_stance = "stimulate_private_capital"
  elseif (not at_war) and war_fatigue_bp >= 4000 then
    tax_stance = "relief_cut"
  end

  -- 2. 地缘战略倾向：虫潮危机下全银河停战结盟；和平期制衡超级霸权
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

  -- 3. 舰船采购偏好：优先升级改造还是扩编新舰
  local prefer_modernize = (not at_war) and (ctx.avg_fleet_age_months or 0) >= 48
  return {
    tax_stance = tax_stance,
    diplo_stance = diplo_stance,
    prefer_modernize = prefer_modernize,
  }
end

-- 造船巨企宏观战略评估：结合母国民间资本生态决定 1-2 线深耕还是被迫 3-4 线兜底，以及产线扩张阈值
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

return M
