-- StarCompany 世界包宏观市场周期与稀缺度规则（粗粒度月度调用，支持热重载）
-- 不同世界包（frontier_trade / iron_bastion 等）在此注入周期波动、战备溢价和材料压力。

local M = {}

function M.evaluate_world_market(ctx)
  local pack = ctx.world_pack or {}
  local month = ctx.months_elapsed or 0
  local war = pack.war_intensity or 0.25

  -- 温和的宏观商贸/军备周期（周期约 36 个月，阻尼防震荡失控）
  local wave = math.sin(month * (2.0 * math.pi / 36.0))
  local reward_mult = 1.0 + wave * 0.06 + (war - 0.3) * 0.08

  local pressure = {}
  if war >= 0.6 then
    -- 铁幕军备纪元：战备周期拉动合金与复合装甲板溢价
    pressure["alloys"] = 0.025 + math.max(0, wave) * 0.02
    pressure["armor_plate"] = 0.03 + math.max(0, wave) * 0.02
    pressure["composites"] = 0.01
  else
    -- 边境商路纪元：商船扩建温和拉动复合材料，能源矿物平稳
    pressure["composites"] = 0.015 + math.max(0, wave) * 0.015
    pressure["minerals"] = -0.005
  end

  return {
    reward_mult = reward_mult,
    price_pressure = pressure,
  }
end

return M
