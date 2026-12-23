-- StarCompany 上层规则脚本：经济修正、项目制研发并行效率曲线、市场点差
-- 修改本文件后，可在控制台点击「热重载 Lua 脚本」即时生效，无需重新编译 Rust。

local M = {}

-- 可自由调参的全局规则常数
M.RD_TEAM_EFFICIENCY = { 1.0, 1.85, 2.55 }
M.MARKET_BUY_SPREAD = 1.0

local function has_flag(state, flag)
  if not state.events or not state.events.flags then
    return false
  end
  for _, f in ipairs(state.events.flags) do
    if f == flag then
      return true
    end
  end
  return false
end

function M.compute_modifiers(state)
  local job_mult = {}
  local rd_speed_mult = 0.0
  local happiness_add = 0.0
  local crime_add = 0.0
  local survey_bonus = 0.0

  -- 1. 聚合已结项 R&D 课题解锁的工艺修正
  local unlocked = (state.rd and state.rd.unlocked_modifiers) or {}
  for key, val in pairs(unlocked) do
    local job = string.match(key, "^job_([%w_]+)_output_mult$")
    if job then
      job_mult[job] = (job_mult[job] or 0.0) + val
    elseif key == "rd_speed_mult" then
      rd_speed_mult = rd_speed_mult + val
    elseif key == "planet_happiness_add" then
      happiness_add = happiness_add + val
    elseif key == "planet_crime_add" then
      crime_add = crime_add + val
    elseif key == "survey_chance_bonus" then
      survey_bonus = survey_bonus + val
    end
  end

  -- 2. 公司事件沉淀的离散 Flags 动态修正（继承群星 Flag 记忆锚定机制）
  if has_flag(state, "flag_corporate_supply_contract") then
    job_mult["trader"] = (job_mult["trader"] or 0.0) + 0.10
  end
  if has_flag(state, "flag_open_lab_fellowship") then
    rd_speed_mult = rd_speed_mult + 0.08
  end
  if has_flag(state, "flag_strict_shift_quota") then
    job_mult["miner"] = (job_mult["miner"] or 0.0) + 0.10
    happiness_add = happiness_add - 4.0
  end

  local result = {
    rd_speed_mult = rd_speed_mult,
    rd_team_efficiency = M.RD_TEAM_EFFICIENCY,
    planet_happiness_add = happiness_add,
    planet_crime_add = crime_add,
    survey_chance_bonus = survey_bonus,
    market_buy_spread = M.MARKET_BUY_SPREAD,
  }
  if next(job_mult) ~= nil then
    result.job_output_mult = job_mult
  end
  return result
end

return M
