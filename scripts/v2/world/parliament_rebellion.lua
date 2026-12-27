-- StarCompany V2 议会共和制与贵族/总督叛乱演化策略脚本 (`scripts/v2/world/parliament_rebellion.lua`)
-- 纯整数确定性（零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`）。

local M = {}

local function reb_cfg(key, fallback)
  if DATA and DATA.world and DATA.world.voyagers_blindbox_rebellion
    and DATA.world.voyagers_blindbox_rebellion.rebellion_parliament
  then
    local v = DATA.world.voyagers_blindbox_rebellion.rebellion_parliament[key]
    if v ~= nil then
      return v
    end
  end
  return fallback
end

-- 输入 `ctx`:
-- {
--   is_republic = bool,
--   at_war = bool,
--   war_support_bp = int,
--   max_planet_fatigue_bp = int,
--   pact_member_count = int,
--   pact_avg_grievance_bp = int,
--   pact_has_closed_supply_loop = bool,
--   governor_member_count = int,
--   noble_member_count = int,
-- }
-- 返回：`{ trigger_peace_petition = bool, launch_rebellion = bool, rebel_regime_target = string, urgency_bp = int }`
function M.evaluate_polity_politics(ctx)
  local low_sup = reb_cfg("peace_petition_low_support_bp", 3800)
  local high_fat = reb_cfg("peace_petition_high_fatigue_bp", 5500)
  local launch_griev = reb_cfg("rebellion_launch_grievance_bp", 7400)
  local min_mem = reb_cfg("rebellion_min_members", 2)
  local rep_share = reb_cfg("republic_reform_gov_share_bp", 5000)

  local at_war = ctx.at_war == true
  local ws = ctx.war_support_bp or 10000
  local fat = ctx.max_planet_fatigue_bp or 0
  local trigger_petition = at_war and (ws < low_sup or fat >= high_fat)

  local members = ctx.pact_member_count or 0
  local avg_g = ctx.pact_avg_grievance_bp or 0
  local closed_loop = ctx.pact_has_closed_supply_loop == true
  local eff_g = avg_g
  if closed_loop then
    eff_g = eff_g + 850
  end

  local launch_rebellion = (members >= min_mem) and (eff_g >= launch_griev)
  local gov_cnt = ctx.governor_member_count or 0
  local nob_cnt = ctx.noble_member_count or 0
  local total_leaders = gov_cnt + nob_cnt
  local target = "feudal_usurpation"
  if total_leaders > 0 and (gov_cnt * 10000) // total_leaders >= rep_share then
    target = "parliamentary_republic"
  elseif members == 1 or (not closed_loop) then
    target = "secession"
  end

  local urgency = CTX.clamp(eff_g, 0, 10000)
  return {
    trigger_peace_petition = trigger_petition,
    launch_rebellion = launch_rebellion,
    rebel_regime_target = target,
    urgency_bp = urgency,
  }
end

return M
