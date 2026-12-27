-- StarCompany V2 封臣与行星总督自治施政策略脚本 (`scripts/v2/governance/vassal_governor.lua`)
-- 运行于月结边界 `SeatHost` VM（零日级调用），纯整数确定性（禁 `/`、`^`、`pairs`、`OP_SETUPVAL`）。

local M = {}

local function gov_cfg(key, fallback)
  if DATA and DATA.governance and DATA.governance.vassal_governor then
    local v = DATA.governance.vassal_governor[key]
    if v ~= nil then
      return v
    end
  end
  return fallback
end

-- 输入 `ctx`:
-- {
--   is_feudal = bool,
--   retention_bp = int,
--   cash_milli = int,
--   population = int,
--   infra_score_bp = int,
--   academy_level = int,
--   at_war = bool,
--   has_unrest = bool,
--   mineral_shortage_bp = int,
--   food_shortage_bp = int,
-- }
-- 返回决策：`{ recommended_focus = string, invest_budget_bp = int, prefer_academy = bool, prefer_fortress = bool }`
function M.evaluate_planet_plan(ctx)
  local is_feudal = ctx.is_feudal == true
  local retention_bp = CTX.clamp(ctx.retention_bp or 3500, 0, 10000)
  local pop = ctx.population or 0
  local infra = ctx.infra_score_bp or 10000
  local academy_lvl = ctx.academy_level or 0
  local at_war = ctx.at_war == true
  local has_unrest = ctx.has_unrest == true

  local base_reinvest = gov_cfg("governor_base_dev_reinvest_bp", 5500)
  if is_feudal then
    base_reinvest = gov_cfg("vassal_base_dev_reinvest_bp", 7200)
  end
  local invest_bp = CTX.clamp(base_reinvest + (retention_bp - 3000) // 2, 2000, 8500)
  if at_war then
    invest_bp = CTX.clamp(invest_bp - 1200, 1500, 8000)
  end

  local focus = "balanced"
  if (ctx.food_shortage_bp or 0) >= 2000 then
    focus = "agriculture"
  elseif at_war or (ctx.mineral_shortage_bp or 0) >= 2000 then
    focus = "heavy_industry"
  elseif infra >= gov_cfg("vassal_hitech_priority_infra_bp", 11500) and pop >= 800 then
    focus = "high_tech"
  elseif is_feudal and pop >= 600 then
    focus = "trade_hub"
  end

  local acad_pop = gov_cfg("vassal_academy_priority_pop", 1200)
  local prefer_academy = (not at_war) and (pop >= acad_pop) and (academy_lvl < 3)
  local prefer_fortress = at_war or has_unrest

  return {
    recommended_focus = focus,
    invest_budget_bp = invest_bp,
    prefer_academy = prefer_academy,
    prefer_fortress = prefer_fortress,
  }
end

return M
