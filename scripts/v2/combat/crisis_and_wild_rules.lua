-- StarCompany V2 深空噬星虫潮与四大野生阵营月度生态、外交交互、腐化起义与 AI 应对规则脚本 (`scripts/v2/combat/crisis_and_wild_rules.lua`)
-- 全部数值均从冻结 `DATA.crises.void_swarm` 与 `DATA.crises.wild_factions` 读取，100% 纯整数确定性运算。

local M = {}

-- 1. 虚空虫潮月度母巢孢子代谢结算 (`settle_void_swarm_month`)
function M.evaluate_void_swarm_month(ctx)
  local hm = DATA.crises.void_swarm.harvest_and_metabolism
  local guarded_hives = ctx.active_guarded_hives or 0
  local passive_gain = 0
  if guarded_hives > 0 then
    passive_gain = guarded_hives * hm.monthly_passive_biomass_per_hive
  end
  return {
    passive_biomass_gain = passive_gain,
    recovered_planet_min_stability_bp = hm.recovered_planet_min_stability_bp,
    abandoned_living_starbase_restore_pct = hm.abandoned_living_starbase_restore_pct or 15,
    abandoned_living_starbase_min_hp = hm.abandoned_living_starbase_min_hp or 150000,
  }
end

-- 2. 政权面临的虚空虫潮威胁度评估 (`void_swarm_threat_level_bp`)
function M.compute_void_swarm_threat_bp(ctx)
  if ctx.enabled ~= true then
    return { threat_bp = 0 }
  end
  local tm = DATA.crises.void_swarm.threat_model
  local stage = ctx.stage or "dormant"
  if stage == "dormant" or stage == "purged" then
    return { threat_bp = 0 }
  elseif stage == "subspace_tremors" then
    return { threat_bp = tm.tremors_threat_bp }
  end

  local min_hops = ctx.min_hops or 99
  local prox_bp = tm.hop_far_bonus_bp
  if min_hops <= 1 then
    prox_bp = tm.hop_0_1_bonus_bp
  elseif min_hops == 2 then
    prox_bp = tm.hop_2_bonus_bp
  elseif min_hops == 3 then
    prox_bp = tm.hop_3_bonus_bp
  elseif min_hops <= 5 then
    prox_bp = tm.hop_4_bonus_bp
  end

  prox_bp = prox_bp - (tm.hop_discount_bp[min_hops + 1] or 0)
  local ratio = CTX.clamp((ctx.swarm_power * tm.power_weight_bp) // math.max(1, ctx.civilized_power),
    tm.power_floor_bp, tm.power_cap_bp)
  local hives = ctx.hive_count or 0
  local hive_pressure = hives * tm.per_hive_pressure_bp
  if hive_pressure > tm.max_hive_pressure_bp then
    hive_pressure = tm.max_hive_pressure_bp
  end

  return {
    threat_bp = CTX.clamp(tm.invasion_base_bp + prox_bp + hive_pressure + ratio - tm.pressure_offset_bp, tm.invasion_base_bp, 10000),
  }
end

-- 3. 野生阵营外交与行星净化清扫指令参数 (`interact_wild_faction` / `purge_rift_corruption`)
function M.evaluate_wild_interaction(ctx)
  local ia = DATA.crises.wild_factions.interactions
  local ec = DATA.crises.wild_factions.ecology_and_corruption
  local action = ctx.action or ""

  if action == "trade_charts" then
    return {
      required_faction = "starweave_court",
      fee_milli = ia.trade_charts_fee_cr * 1000,
      reveal_systems = ia.trade_charts_reveal_systems,
      truce_months = ia.trade_charts_truce_months,
    }
  elseif action == "hire_escort" then
    return {
      required_faction = "starweave_court",
      fee_milli = ia.hire_escort_fee_cr * 1000,
      min_souls = ia.hire_escort_min_souls,
      truce_months = ia.hire_escort_truce_months,
    }
  elseif action == "relic_forge_exchange" then
    return {
      required_faction = "silicant_concord",
      fee_milli = ia.relic_forge_fee_cr * 1000,
      mat_char_bp = ia.relic_forge_mat_char_bp,
      frontier_work_milli = ia.relic_forge_frontier_work_cr * 1000,
      stock_gain = ia.relic_forge_stock_gain,
      stock_cap = ec.silicant_stock_cap,
      truce_months = ia.relic_forge_truce_months,
    }
  elseif action == "relic_tribute_truce" then
    return {
      required_faction = "silicant_concord",
      fee_milli = ia.relic_tribute_fee_cr * 1000,
      mat_char_bp = ia.relic_tribute_mat_char_bp,
      frontier_work_milli = ia.relic_tribute_frontier_work_cr * 1000,
      stock_gain = ia.relic_tribute_stock_gain,
      stock_cap = ec.silicant_stock_cap,
      truce_months = ia.relic_tribute_truce_months,
    }
  elseif action == "redirect_tribute" then
    return {
      required_faction = "ironfang_holds",
      fee_milli = ia.redirect_tribute_fee_cr * 1000,
      truce_months = ia.redirect_tribute_truce_months,
      momentum_gain_bp = ia.redirect_tribute_momentum_gain_bp,
    }
  elseif action == "purge_rift_corruption" then
    local cur = ctx.current_corruption_bp or 0
    local cleared = cur
    if cleared > ia.purge_corruption_max_clear_bp then
      cleared = ia.purge_corruption_max_clear_bp
    end
    local next_bp = cur - cleared
    local stab_gain = (cleared * ia.purge_stability_gain_num) // ia.purge_stability_gain_den
    return {
      fee_milli = ia.purge_corruption_fee_cr * 1000,
      cleared_bp = cleared,
      next_corruption_bp = next_bp,
      stability_gain_bp = stab_gain,
      cooldown_days = ia.purge_corruption_cooldown_days,
    }
  else
    return {
      enclave_capture_mat_char_bp = ia.enclave_capture_mat_char_bp,
      enclave_capture_frontier_work_milli = ia.enclave_capture_frontier_work_cr * 1000,
    }
  end
end

-- 4. 野生阵营非对称月度生态演化、整补与内讧退潮结算 (`settle_wild_factions_month_core`)
function M.evaluate_wild_ecology_month(ctx)
  local wf = DATA.crises.wild_factions
  local ec = wf.ecology_and_corruption
  local fid = ctx.faction_id or "ironfang_holds"
  local fcfg = wf.factions[fid]
  if fcfg == nil then
    return { skip = true }
  end

  local now_month = ctx.now_month or 0
  local cur_stock = ctx.ecological_stock or 0
  local cur_mom = ctx.momentum_bp or 0
  local phase = ctx.invasion_phase or "probing"
  local occ_planets = ctx.occupied_planets or 0
  local ship_count = ctx.ship_count or 0
  local ship_cap = fcfg.ship_cap_base + fcfg.ship_cap_per_planet * occ_planets
  if ship_cap > fcfg.ship_cap_max then
    ship_cap = fcfg.ship_cap_max
  end

  local next_stock = cur_stock
  local next_mom = cur_mom
  local trigger_splinter = false
  local trigger_starweave_withdraw = false
  local withdraw_reason = ""
  local trigger_crusade_timeout = false

  if fid == "ironfang_holds" then
    local decayed = (cur_stock * ec.ironfang_idle_decay_keep_pct) // 100
    local spore_harvest = ec.ironfang_enclave_base_spore + occ_planets * ec.ironfang_per_occupied_planet_spore
    local battle_salvage = ctx.battle_salvage_gain or 0
    next_stock = CTX.clamp(decayed + spore_harvest + battle_salvage, 0, ec.ironfang_stock_cap)
    next_mom = cur_mom - ec.ironfang_momentum_decay_bp
    if next_mom < 1500 then
      next_mom = 1500
    end
    if phase == "active_invasion" then
      local last_win = ctx.last_major_win_month or 0
      local started = ctx.crusade_started_month or 0
      if (now_month >= last_win + ec.ironfang_splinter_months_without_win)
        and (now_month >= started + ec.ironfang_splinter_months_without_win)
      then
        trigger_splinter = true
        next_stock = (next_stock * ec.ironfang_splinter_stock_keep_pct) // 100
        next_mom = 2000
      end
    end
  elseif fid == "starweave_court" then
    -- 严格守恒：零自然增长！
    next_stock = cur_stock
    if phase == "active_invasion" then
      local total_pool = ctx.starweave_total_ark_pool or wf.starweave_sister_ark_souls
      if total_pool < 1 then total_pool = wf.starweave_sister_ark_souls end
      local lost_total = ctx.starweave_souls_lost or 0
      local start_lost = ctx.strike_start_souls_lost or 0
      local strike_losses = lost_total - start_lost
      if strike_losses < 0 then strike_losses = 0 end
      local started = ctx.crusade_started_month or 0
      if strike_losses * 100 >= total_pool * ec.starweave_strike_loss_pct_limit then
        trigger_starweave_withdraw = true
        withdraw_reason = "本次天命奇袭累计折损已达方舟总魂脉 15% 红线，长老议会下令保全族裔撤回星舟"
      elseif now_month >= started + ec.starweave_strike_max_months then
        trigger_starweave_withdraw = true
        withdraw_reason = "为期 12 月的闪电奇袭窗口期满，织星舰群按预言收兵归隐古舟"
      end
    end
  elseif fid == "silicant_concord" then
    local ore_gain = ec.silicant_enclave_ore_gain + occ_planets * ec.silicant_per_occupied_ore_gain
    next_stock = CTX.clamp(cur_stock + ore_gain, 0, ec.silicant_stock_cap)
    if phase == "active_invasion" then
      local started = ctx.crusade_started_month or 0
      if ship_count == 0 or now_month >= started + ec.silicant_max_crusade_months then
        trigger_crusade_timeout = true
      end
    end
  elseif fid == "inversewake_covenant" then
    local corr_planets = ctx.corrupted_planet_count or 0
    local charge_gain = ec.inversewake_enclave_base_charge
      + corr_planets * ec.inversewake_per_corrupted_planet_charge
      + occ_planets * ec.inversewake_per_occupied_planet_charge
    next_stock = CTX.clamp(cur_stock + charge_gain, 0, ec.inversewake_stock_cap)
    if phase == "active_invasion" then
      local started = ctx.crusade_started_month or 0
      if ship_count == 0 or now_month >= started + ec.inversewake_max_crusade_months then
        trigger_crusade_timeout = true
      end
    end
  end

  -- 舰船整补规划（仅告知期望造舰数量与最低保留库存，实际扣减与生舰在 Rust 原子执行）
  local build_corvettes = 0
  local build_cruisers = 0
  local min_free_reserve = 0
  if fid == "starweave_court" then
    min_free_reserve = ec.starweave_min_free_reserve_build
  end
  if fid == "ironfang_holds" and phase ~= "active_invasion" and ship_count >= ec.ironfang_peace_reserve_ships then
    min_free_reserve = ec.ironfang_peace_reserve
  end
  local period = fcfg.replenish_period_months
  if period < 1 then period = 1 end
  local available = next_stock - min_free_reserve
  if ship_count == 0 and available >= 2 * fcfg.corvette_cost then
    build_corvettes = 2
    if available >= 2 * fcfg.corvette_cost + fcfg.cruiser_cost then build_cruisers = 1 end
  elseif ship_count < ship_cap and ((now_month % period) == 0
      or (phase == "active_invasion" and now_month % ec.active_replenish_months == 0)) then
    if ship_count % 3 == 0 and available >= fcfg.cruiser_cost then
      build_cruisers = 1
    elseif available >= fcfg.corvette_cost then
      build_corvettes = 1
    end
  end

  local exit_cooldown = false
  local last_act = ctx.last_action_month or 0
  if phase == "cooling_down" and now_month >= last_act + fcfg.cooldown_months then
    exit_cooldown = true
  end

  local launch_probing_raid = false
  if (phase == "probing" or exit_cooldown)
    and (fid == "ironfang_holds" or fid == "inversewake_covenant")
    and ship_count >= ec.raider_min_ships
    and next_stock >= fcfg.probing_raid_min_stock
    and now_month >= last_act + fcfg.probing_raid_period_months
  then
    launch_probing_raid = true
  end

  return {
    next_stock = next_stock,
    next_momentum_bp = next_mom,
    ship_cap = ship_cap,
    trigger_splinter = trigger_splinter,
    trigger_starweave_withdraw = trigger_starweave_withdraw,
    withdraw_reason = withdraw_reason,
    trigger_crusade_timeout = trigger_crusade_timeout,
    build_corvettes = build_corvettes,
    build_cruisers = build_cruisers,
    min_free_reserve = min_free_reserve,
    exit_cooldown = exit_cooldown,
    launch_probing_raid = launch_probing_raid,
  }
end

-- 5. 裂隙熵蚀行星腐化月度传播与 65% 武装叛乱判定
function M.evaluate_planetary_corruption_month(ctx)
  local ec = DATA.crises.wild_factions.ecology_and_corruption
  local cur_bp = ctx.current_corruption_bp or 0
  local stab_bp = ctx.stability_bp or 10000
  local immune = ctx.immune_active == true
  local inversewake_alive = ctx.inversewake_alive == true

  local next_bp = cur_bp
  if ctx.targeted and not immune and inversewake_alive then
    next_bp = math.min(10000, cur_bp + ec.infiltration_gain_bp)
  elseif inversewake_alive and (not immune) and stab_bp < ec.inversewake_low_stab_threshold_bp then
    local deficit = ec.inversewake_low_stab_threshold_bp - stab_bp
    local gain = deficit // ec.inversewake_corruption_gain_div
    if gain < ec.inversewake_corruption_gain_min_bp then
      gain = ec.inversewake_corruption_gain_min_bp
    end
    next_bp = CTX.clamp(cur_bp + gain, 0, 10000)
  elseif stab_bp >= ec.inversewake_natural_cleanse_threshold_bp and cur_bp > 0 then
    next_bp = cur_bp - ec.inversewake_natural_cleanse_step_bp
    if next_bp < 0 then
      next_bp = 0
    end
  end

  local trigger_uprising = false
  if inversewake_alive and (not immune) and next_bp >= ec.inversewake_uprising_corruption_bp then
    trigger_uprising = true
    next_bp = math.max(0, next_bp - ec.inversewake_uprising_corruption_spent_bp)
  end

  return {
    next_corruption_bp = next_bp,
    trigger_uprising = trigger_uprising,
    uprising_cooldown_days = ec.inversewake_uprising_cooldown_days,
    uprising_units = ec.uprising_units,
  }
end

return M
