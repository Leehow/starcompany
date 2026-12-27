-- Example Behavior Mod override: favors Frontier Build & Science earlier during peacetime!
-- Strictly pure-integer deterministic Lua 5.4.7 (zero floats, zero `pairs`, zero `OP_SETUPVAL`).

local M = {}

function M.recommend_preset(ctx)
  local at_war = ctx.at_war == true
  local imminent = ctx.swarm_or_wild_imminent == true
  local dev_cols = ctx.developing_colonies or 0
  local tension = ctx.border_tension_bp or 0

  if at_war or imminent then
    return {
      recommended_preset = "full_war_mobilization",
      reason_zh = "[Mod策略] 危急临战，立刻全面清租召回主力舰！",
      reserve_standby_share_bp = 10000,
    }
  end
  if dev_cols >= 1 then
    return {
      recommended_preset = "frontier_build_and_science",
      reason_zh = "[Mod策略] 只要存在成长殖民星，优先以轨道基建工厂与深空科研母舰拉动星区跃迁。",
      reserve_standby_share_bp = 2000,
    }
  end
  if tension >= 6000 then
    return {
      recommended_preset = "imperial_vigilance",
      reason_zh = "[Mod策略] 边境高度紧张，转入皇家巡狩戒备。",
      reserve_standby_share_bp = 5000,
    }
  end
  return {
    recommended_preset = "trade_finances_war",
    reason_zh = "[Mod策略] 和平无事，优先停港租舱与武装商运以商养战。",
    reserve_standby_share_bp = 2000,
  }
end

return M
