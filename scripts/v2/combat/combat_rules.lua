-- StarCompany V2 战斗克制、残骸取证、活体切除与星港围城规则脚本 (`scripts/v2/combat/combat_rules.lua`)
-- 全部数值均从冻结 `DATA.combat.combat_formulas` 读取，纯整数确定性运算，支持热重载与 Mod 覆盖。

local M = {}

-- 1. 根据观测敌方武装配比分类克制标签
function M.classify_counter_strategy(ctx)
  if ctx.is_void_swarm == true then
    return { tag = "anti_bio_swarm_thermal_pd" }
  end
  local cfg = DATA.combat.combat_formulas.human_wreckage_intel
  local depth = ctx.intel_depth_bp or 0
  if depth < cfg.classify_min_depth_bp then
    return { tag = "balanced_recon" }
  end
  if (ctx.observed_missile_bp or 0) >= 3200 then
    return { tag = "anti_missile_swarm" }
  elseif (ctx.observed_thermal_bp or 0) >= 3500 then
    return { tag = "anti_thermal_beam" }
  elseif (ctx.observed_kinetic_bp or 0) >= 4500 or (ctx.observed_heavy_armor_bp or 0) >= 4000 then
    return { tag = "anti_kinetic_heavy" }
  else
    return { tag = "anti_boarding_assault" }
  end
end

-- 2. 人类列强残骸情报矛/盾克制倍率计算
function M.compute_human_intel_modifiers(ctx)
  local cfg = DATA.combat.combat_formulas.human_wreckage_intel
  local depth = CTX.clamp(ctx.intel_depth_bp or 0, 0, 10000)
  if depth < cfg.min_active_depth_bp then
    return {
      kinetic_mult_bp = 10000,
      thermal_mult_bp = 10000,
      missile_mult_bp = 10000,
      incoming_mitigation_bp = 10000,
    }
  end

  local kin_m = 10000
  local thm_m = 10000
  local mis_m = 10000
  local kin_r = ctx.observed_kin_resist_bp or 0
  local thm_r = ctx.observed_thm_resist_bp or 0
  local pd_r = ctx.observed_pd_ratio_bp or 0

  if kin_r >= thm_r + cfg.resist_asymmetry_threshold_bp then
    thm_m = thm_m + (depth * cfg.asymmetry_primary_bonus_bp) // 10000
    mis_m = mis_m + (depth * cfg.asymmetry_missile_bonus_bp) // 10000
  elseif thm_r >= kin_r + cfg.resist_asymmetry_threshold_bp then
    kin_m = kin_m + (depth * cfg.asymmetry_primary_bonus_bp) // 10000
  else
    kin_m = kin_m + (depth * cfg.balanced_calibration_bonus_bp) // 10000
    thm_m = thm_m + (depth * cfg.balanced_calibration_bonus_bp) // 10000
  end

  if pd_r < cfg.thin_pd_threshold_bp then
    mis_m = mis_m + (depth * cfg.thin_pd_missile_bonus_bp) // 10000
  end

  local mit = CTX.clamp(
    10000 - (depth * cfg.incoming_mitigation_span_bp) // 10000,
    cfg.incoming_mitigation_min_bp,
    10000
  )

  return {
    kinetic_mult_bp = CTX.clamp(kin_m, 10000, cfg.max_volley_mult_bp),
    thermal_mult_bp = CTX.clamp(thm_m, 10000, cfg.max_volley_mult_bp),
    missile_mult_bp = CTX.clamp(mis_m, 10000, cfg.max_volley_mult_bp),
    incoming_mitigation_bp = mit,
  }
end

-- 3. 活体虫舰跳帮样本切除收益与幕次上限
function M.compute_bio_excision_gain(ctx)
  local cfg = DATA.combat.combat_formulas.bio_excision
  local raw = cfg.other_hull_raw_bp
  if ctx.is_battleship == true then
    raw = cfg.battleship_raw_bp
  end
  local eff_before = ctx.eff_before_bp or 0
  local rem_act = 0
  if eff_before < cfg.act1_threshold_bp then
    rem_act = cfg.act1_ceiling_bp - eff_before
  elseif eff_before < cfg.act2_threshold_bp then
    rem_act = cfg.act2_ceiling_bp - eff_before
  end
  if rem_act < 0 then
    rem_act = 0
  end
  local rem_galaxy = cfg.galaxy_crisis_cap_bp - (ctx.galaxy_used_bp or 0)
  if rem_galaxy < 0 then
    rem_galaxy = 0
  end
  local rem_polity = cfg.polity_crisis_cap_bp - (ctx.polity_used_bp or 0)
  if rem_polity < 0 then
    rem_polity = 0
  end
  local gain = raw
  if rem_polity < gain then gain = rem_polity end
  if rem_galaxy < gain then gain = rem_galaxy end
  if rem_act < gain then gain = rem_act end
  local global_step = (gain * cfg.global_propagation_pct) // 100
  return {
    gain_bp = gain,
    global_step_bp = global_step,
  }
end

-- 4. 单回合残骸取证深度增长计算
function M.compute_wreckage_depth_gain(ctx)
  local cfg = DATA.combat.combat_formulas.human_wreckage_intel
  local kills = ctx.enemy_hulls_destroyed or 0
  local losses = ctx.own_hulls_lost or 0
  local samples_added = 1 + kills * 2 + CTX.clamp(losses, 0, 2)
  if ctx.is_void_swarm == true then
    local raw = cfg.swarm_round_base_depth_gain
      + kills * cfg.swarm_round_kill_depth_gain
      + losses * cfg.swarm_round_loss_depth_gain
    local depth_gain = CTX.clamp(raw, 0, cfg.swarm_round_depth_cap)
    local global_gain = (depth_gain * cfg.swarm_global_share_pct) // 100
    if global_gain < cfg.swarm_global_min_gain then
      global_gain = cfg.swarm_global_min_gain
    end
    return {
      samples_added = samples_added,
      depth_gain_bp = depth_gain,
      global_gain_bp = global_gain,
    }
  else
    local raw = cfg.human_round_base_depth_gain
      + kills * cfg.human_round_kill_depth_gain
      + losses * cfg.human_round_loss_depth_gain
    local depth_gain = CTX.clamp(raw, 0, cfg.human_round_depth_cap)
    return {
      samples_added = samples_added,
      depth_gain_bp = depth_gain,
      global_gain_bp = 0,
    }
  end
end

-- 5. 星港月度和平重建与首都围城/迁都规则
function M.evaluate_starbase_and_siege_policy(ctx)
  local cfg = DATA.combat.combat_formulas.starbase_and_siege
  local cap_swarm_occ = ctx.cap_swarm_occ == true
  local swarm_present = ctx.swarm_present == true
  local cap_devoured = ctx.cap_devoured == true
  local cap_occupied_any = ctx.cap_occupied_any == true
  local cur_months = ctx.capital_occupied_months or 0

  local active_siege = cap_occupied_any
  if cap_swarm_occ then
    active_siege = swarm_present or cap_devoured
  end

  local next_months = 0
  if active_siege then
    next_months = cur_months + 1
  elseif cap_swarm_occ then
    next_months = cur_months - cfg.swarm_unmanned_occ_decay_months
    if next_months < 0 then
      next_months = 0
    end
  end

  local fall_months = cfg.human_capital_fall_months
  if cap_swarm_occ then
    fall_months = cfg.swarm_capital_fall_months
  end

  return {
    next_capital_occupied_months = next_months,
    fall_threshold_months = fall_months,
    capital_falls_now = next_months >= fall_months,
    allow_unmanned_swarm_relocation = cap_swarm_occ,
    relocation_stability_penalty_bp = cfg.relocation_stability_penalty_bp,
    relocation_stability_floor_bp = cfg.relocation_stability_floor_bp,
  }
end

-- 6. 跳帮战术计划选择规则 (`select_boarding_assault_plan`)
function M.select_boarding_assault_plan(ctx)
  local cfg = DATA.combat.combat_formulas.boarding_tactics
  if ctx.is_void_swarm == true then
    return { plan = "destroy_magazine" }
  end
  local cmd_sz = ctx.target_cmd_size or 1
  local target_accel = ctx.target_accel_milli or 0
  local enemy_fp_ratio_bp = ctx.enemy_fp_ratio_bp or 10000
  local attacker_is_wild = ctx.attacker_is_wild == true

  if attacker_is_wild then
    if cmd_sz >= cfg.capture_min_cmd_size then
      return { plan = "capture_intact" }
    end
    return { plan = "destroy_magazine" }
  end
  if cmd_sz >= cfg.capture_min_cmd_size and enemy_fp_ratio_bp < cfg.destroy_magazine_fp_ratio_bp then
    return { plan = "capture_intact" }
  elseif target_accel >= cfg.sabotage_accel_threshold_milli then
    return { plan = "sabotage_propulsion" }
  elseif enemy_fp_ratio_bp >= cfg.destroy_magazine_fp_ratio_bp then
    return { plan = "destroy_magazine" }
  else
    return { plan = "delay_and_attrit" }
  end
end

return M
