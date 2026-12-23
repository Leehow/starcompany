-- StarCompany 世界包宏观市场周期与消费端稀缺度规则（粗粒度月度调用，支持热重载）
-- 不同世界包（frontier_trade / iron_bastion 等）在此注入周期波动、民用/军工消费权重与材料压力。

local M = {}

function M.evaluate_world_market(ctx)
  local pack = ctx.world_pack or {}
  local prof = pack.consumption_profile or {}
  local macro = ctx.macro_summary or {}
  local month = ctx.months_elapsed or 0
  local war = pack.war_intensity or 0.25
  local civ_share = prof.civilian_share or 0.65
  local mil_share = prof.military_share or 0.35

  -- 温和的宏观商贸/军备周期（周期约 36 个月，阻尼防震荡失控）
  local wave = math.sin(month * (2.0 * math.pi / 36.0))
  local reserve_avg = macro.avg_reserve_months or 6.0
  local fiscal_boost = math.max(-0.06, math.min(0.08, (reserve_avg - 5.5) * 0.015))
  local reward_mult = 1.0 + wave * 0.06 + (war - 0.3) * 0.08 + fiscal_boost

  local pressure = {}
  if mil_share >= 0.55 or war >= 0.6 then
    -- 铁幕军备纪元（70% 军工 / 30% 民用）：战备周期拉动合金、装甲板与军用能源溢价
    pressure["alloys"] = 0.025 + math.max(0, wave) * 0.02
    pressure["armor_plate"] = 0.03 + math.max(0, wave) * 0.02
    pressure["energy"] = 0.012
    pressure["composites"] = 0.01
  else
    -- 边境商路纪元（70% 民用 / 30% 军工）：商船换新与殖民基建温和拉动复合材料与能源
    pressure["composites"] = 0.015 + math.max(0, wave) * 0.015 * civ_share
    pressure["energy"] = 0.008
    pressure["minerals"] = -0.005
  end

  return {
    reward_mult = reward_mult,
    price_pressure = pressure,
  }
end

return M
