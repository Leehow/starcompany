-- StarCompany V2 深空盲盒奇遇与远航世家研改策略脚本 (`scripts/v2/world/blind_box_and_voyagers.lua`)
-- 纯整数确定性（零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`）。

local M = {}

local function bb_cfg(key, fallback)
  if DATA and DATA.world and DATA.world.voyagers_blindbox_rebellion
    and DATA.world.voyagers_blindbox_rebellion.blind_box
  then
    local v = DATA.world.voyagers_blindbox_rebellion.blind_box[key]
    if v ~= nil then
      return v
    end
  end
  return fallback
end

-- 根据航线偏远度、船货总值、热信号、自重与传感器评分计算 5 项确定性权重（安全通行 + 4 类盲盒奇遇）
function M.roll_encounter_weights(ctx)
  local remote = CTX.clamp(ctx.route_remoteness_bp or 0, 0, 10000)
  local min_rem = bb_cfg("min_remoteness_bp", 2500)
  if remote < min_rem then
    return {
      safe_weight = 10000,
      pirate_weight = 0,
      leviathan_weight = 0,
      derelict_weight = 0,
      storm_weight = 0,
    }
  end

  local scale_bp = CTX.clamp(((remote - min_rem) * 10000) // (10000 - min_rem), 500, 10000)
  local val_boost = CTX.clamp((ctx.cargo_and_ship_value_cr or 0) // 25, 0, 900)
  local heat_boost = CTX.clamp((ctx.thermal_signature_bp or 5000) // 10, 0, 900)
  local sensor_boost = CTX.clamp((ctx.sensor_rating_bp or 5000) // 12, 0, 800)

  local w_pirate = CTX.mul_bp(bb_cfg("pirate_base_weight", 950) + val_boost, scale_bp)
  local w_lev = CTX.mul_bp(bb_cfg("leviathan_base_weight", 750) + heat_boost, scale_bp)
  local w_der = CTX.mul_bp(bb_cfg("derelict_base_weight", 600) + sensor_boost, scale_bp)
  local w_storm = CTX.mul_bp(bb_cfg("storm_base_weight", 500) + (remote // 25), scale_bp)
  local w_safe = bb_cfg("safe_passage_base_weight", 7200)

  return {
    safe_weight = w_safe,
    pirate_weight = w_pirate,
    leviathan_weight = w_lev,
    derelict_weight = w_der,
    storm_weight = w_storm,
  }
end

-- 为 AI 席位选择深空盲盒应对策略（真人玩家仍走待决弹窗，超时后调用同一函数兜底）
function M.choose_ai_anomaly_option(ctx)
  local kind = ctx.fuzzy_hint or "unknown"
  local combat_bp = ctx.combat_readiness_bp or 5000
  local sensor_bp = ctx.sensor_rating_bp or 5000
  local speed_bp = ctx.evasion_speed_bp or 5000

  if kind == "pirate_boarding_ambush" then
    if combat_bp >= 6500 then
      return { option = "engage_and_board", risk_bp = 3500 }
    end
    return { option = "evade_full_burn", risk_bp = 2000 }
  elseif kind == "void_leviathan_impact" then
    if speed_bp >= 6000 then
      return { option = "evade_full_burn", risk_bp = 2200 }
    end
    return { option = "shield_brace", risk_bp = 3200 }
  elseif kind == "ancient_derelict_ghost_ark" then
    if sensor_bp >= 5500 then
      return { option = "salvage_and_sample", risk_bp = 2800 }
    end
    return { option = "cautious_scan", risk_bp = 1200 }
  else
    return { option = "shield_brace", risk_bp = 2400 }
  end
end

-- 为远航行商世家选择下一轮 Block 迭代研改重点
function M.choose_voyager_upgrade_focus(ctx)
  local hazards = ctx.recent_hazards or 0
  local avg_hops = ctx.avg_trade_hops or 4
  local cargo_util_bp = ctx.cargo_util_bp or 7000
  local sensor_bp = ctx.sensor_rating_bp or 5000

  if hazards >= 2 then
    return { focus = "point_defense_firepower" }
  elseif avg_hops >= 6 then
    return { focus = "propulsion_delta_v" }
  elseif cargo_util_bp >= 8200 then
    return { focus = "cargo_and_hold" }
  elseif sensor_bp < 6500 then
    return { focus = "deep_space_sensor_bio" }
  else
    return { focus = "propulsion_delta_v" }
  end
end

return M
