-- StarCompany V2 和平期中大型主力舰双用运营策略脚本 (`scripts/v2/economy/peacetime_policy.lua`)
-- 玩家 UI 推荐与 AI 帝国和平期舰队调度共用同一权威脚本（纯整数确定性，零浮点/禁 `pairs`）。

local M = {}

local function pitch_cfg(key, fallback)
  if DATA and DATA.economy and DATA.economy.peacetime_and_pitch and DATA.economy.peacetime_and_pitch.pitch then
    local v = DATA.economy.peacetime_and_pitch.pitch[key]
    if v ~= nil then
      return v
    end
  end
  return fallback
end

-- 输入 `ctx`:
-- {
--   at_war = bool,
--   swarm_or_wild_imminent = bool,
--   eligible_ship_count = int,
--   treasury_milli = int,
--   monthly_net_cashflow_milli = int,
--   developing_colonies = int,
--   high_corruption_provinces = int,
--   border_tension_bp = int,
-- }
-- 返回：`{ recommended_preset = string, reason_zh = string, reserve_standby_share_bp = int }`
function M.recommend_preset(ctx)
  local at_war = ctx.at_war == true
  local imminent = ctx.swarm_or_wild_imminent == true
  local tension = ctx.border_tension_bp or 0
  local net_cf = ctx.monthly_net_cashflow_milli or 0
  local dev_cols = ctx.developing_colonies or 0
  local corrupt_provs = ctx.high_corruption_provinces or 0
  local floor_cr = pitch_cfg("treasury_surplus_floor_cr", 3000)
  local treasury_cr = (ctx.treasury_milli or 0) // 1000

  if at_war or imminent then
    return {
      recommended_preset = "full_war_mobilization",
      reason_zh = "战事或异星危机已迫近，立即清租召回全部主力舰转入满弹全装战备。",
      reserve_standby_share_bp = 10000,
    }
  end

  if tension >= 5500 or corrupt_provs >= 2 then
    return {
      recommended_preset = "imperial_vigilance",
      reason_zh = "边境摩擦升级或行省腐败/离心抬头，派旗舰皇家巡狩威慑并维持半月快反戒备。",
      reserve_standby_share_bp = 5000,
    }
  end

  if net_cf < 0 or treasury_cr < floor_cr then
    return {
      recommended_preset = "trade_finances_war",
      reason_zh = "国库现金流偏紧，将闲置中大型舰转入停港租舱与武装商运以商养战，大幅冲抵维保并积累可靠性。",
      reserve_standby_share_bp = 2000,
    }
  end

  if dev_cols >= 2 then
    return {
      recommended_preset = "frontier_build_and_science",
      reason_zh = "和平富余且边疆殖民星正在爬坡，将巨舰改装为轨道移动基建工厂与深空科研母舰拉动种田与科技。",
      reserve_standby_share_bp = 2500,
    }
  end

  return {
    recommended_preset = "trade_finances_war",
    reason_zh = "星区承平无警，优先通过停港商业租舱与远洋武装商运回收维保、锻炼水兵并提升设备可靠性。",
    reserve_standby_share_bp = 2500,
  }
end

return M
