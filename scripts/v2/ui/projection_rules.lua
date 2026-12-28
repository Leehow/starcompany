-- StarCompany V2 视图投影层玩法指标、战术瞄准推荐与大修耗材估算脚本 (`scripts/v2/ui/projection_rules.lua`)
-- 仅在生成玩家/CLI 视图快照 (`project_seat_view`) 时调用，仿真日跳期间 0 次调用。

local M = {}

function M.compute_crew_efficiency_bp(ctx)
  local assigned = ctx.crew_assigned or 0
  local crew_min = ctx.crew_min or 0
  local nominal = ctx.crew_nominal or 0
  if assigned < crew_min or nominal <= 0 then
    return { efficiency_bp = 0 }
  end
  local capped = math.min(assigned, nominal)
  local x = (capped * 10000) // nominal
  return { efficiency_bp = (x * x) // 10000 }
end

function M.compute_damaged_ship_overhaul_estimate(ctx)
  local cfg = DATA.rules.genesis_and_engine.projection_rules
  local cmd = math.max(1, ctx.command_size or 1)
  local max_hp = math.max(1, ctx.max_hp_milli or 1)
  local cur_hp = math.max(0, ctx.hp_milli or 0)
  local missing = math.max(0, max_hp - cur_hp)
  local raw_dmg_bp = (missing * 10000) // max_hp
  local dmg_bp = CTX.clamp(raw_dmg_bp, cfg.overhaul_dmg_min_bp, cfg.overhaul_dmg_max_bp)
  local alloys_milli = math.max(
    cfg.overhaul_min_alloys_cr * 1000,
    CTX.mul_bp(cmd * cfg.overhaul_alloys_per_cmd * 1000, dmg_bp)
  )
  local armor_milli = math.max(
    cfg.overhaul_min_armor_cr * 1000,
    CTX.mul_bp(cmd * cfg.overhaul_armor_per_cmd * 1000, dmg_bp)
  )
  return {
    dmg_bp = dmg_bp,
    est_alloys_milli = alloys_milli,
    est_armor_milli = armor_milli,
  }
end

function M.recommend_battle_aim_region(ctx)
  local cfg = DATA.rules.genesis_and_engine.projection_rules
  if ctx.enemy_is_void_swarm == true then
    return {
      region = "weapon_mounts",
      label_zh = "主炮塔与发射管 (压制虫潮火力)",
      reason_zh = "噬星虫群不可跳帮且无干坞返修，优先压制其酸蚀/生物武器囊大幅降低我方损耗",
    }
  end
  if ctx.enemy_has_capital == true and ctx.enemy_is_non_civilized ~= true then
    return {
      region = "point_defense_airlocks",
      label_zh = "近防阵与登舰气闸 (破防备跳帮)",
      reason_zh = "敌阵含高价值主力舰/泰坦，击毁气闸近防网后即可派陆战队/基因禁卫破舱夺舰",
    }
  end
  if (ctx.enemy_evasion_bp or 0) >= cfg.aim_high_evasion_threshold_bp then
    return {
      region = "thruster_nozzles",
      label_zh = "尾喷管与推进器 (截瘫高机动舰)",
      reason_zh = "敌舰高机动高闪避，打断其推进尾喷管可立即锁死闪避并阻止脱战逃逸",
    }
  end
  return {
    region = "thermal_power_trunk",
    label_zh = "散热翼与主配电干线 (热瘫痪)",
    reason_zh = "压制敌舰散热与配电干线可使其武器充能占空比暴跌，加速全线击溃",
  }
end

return M
