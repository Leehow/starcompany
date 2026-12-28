-- StarCompany V2 造船定向改图、差量换件改装报价、毛坯原地舾装、Block IA 返坞整改与红线退单商船改建公式
-- (`scripts/v2/shipbuilding/ship_pricing_and_revision.lua`)
-- 全部参数从 `DATA.shipbuilding.shipbuilding_formulas` 与 `DATA.shipbuilding.pitch_and_admiralty` 读取，
-- 纯整数确定性 (ZERO floats, ZERO `/`, ZERO `^`, ZERO `pairs`/`next`, ZERO mutable upvalues)，支持热重载与 Mod 覆盖。

local M = {}

local function mul_bp_floor_pos(val, bp)
  if val <= 0 or bp <= 0 then
    return 0
  end
  return (val // 10000) * bp + ((val % 10000) * bp) // 10000
end

-- 1. 客户 4 种定向改图公式 (`apply_targeted_design_revision`)
function M.apply_targeted_design_revision(ctx)
  local directives = DATA.shipbuilding.shipbuilding_formulas.targeted_revisions
  local dir_name = ctx.directive or ""
  local spec = directives[dir_name]
  if spec == nil then
    return {
      ok = false,
      error = "未知定向改图指令 `" .. tostring(dir_name) .. "`",
    }
  end

  local cost = CTX.mul_bp(ctx.estimated_cost_milli or 0, spec.cost_mult_bp)
  if cost < spec.min_cost_milli then
    cost = spec.min_cost_milli
  end

  local armor = ((ctx.armor_milli or 0) * spec.armor_mult_bp) // 10000
  if spec.armor_min_add_milli > 0 then
    local floor_a = (ctx.armor_milli or 0) + spec.armor_min_add_milli
    if armor < floor_a then armor = floor_a end
  end

  local max_hp = ((ctx.max_hp_milli or 0) * spec.max_hp_mult_bp) // 10000
  local dv = ((ctx.delta_v_milli or 0) * spec.dv_mult_bp) // 10000
  local accel = ((ctx.accel_milli or 0) * spec.accel_mult_bp) // 10000
  local fp = ((ctx.firepower_milli or 0) * spec.firepower_mult_bp) // 10000
  local pen = ((ctx.penetration_milli or 0) * spec.penetration_mult_bp) // 10000

  local pd = ((ctx.pd_intercept_milli or 0) * spec.pd_mult_bp) // 10000
  if spec.pd_min_firepower_pct > 0 or spec.pd_min_add_milli > 0 then
    local add_pd = ((ctx.firepower_milli or 0) * spec.pd_min_firepower_pct) // 100
    if add_pd < spec.pd_min_add_milli then
      add_pd = spec.pd_min_add_milli
    end
    local floor_pd = (ctx.pd_intercept_milli or 0) + add_pd
    if pd < floor_pd then pd = floor_pd end
  end

  local ew = (ctx.ew_power_bp or 0) + spec.ew_power_delta_bp
  if ew < 0 then ew = 0 end

  local rel = (ctx.reliability_bp or 9000) + spec.reliability_delta_bp
  rel = CTX.clamp(rel, 5000, spec.reliability_cap_bp)

  return {
    ok = true,
    estimated_cost_milli = cost,
    armor_milli = armor,
    max_hp_milli = max_hp,
    delta_v_milli = dv,
    accel_milli = accel,
    pd_intercept_milli = pd,
    firepower_milli = fp,
    penetration_milli = pen,
    ew_power_bp = ew,
    reliability_bp = rel,
    price_scale_bp = spec.price_scale_bp,
    label_zh = spec.label_zh,
  }
end

-- 2. 差量换件现代化改装价格与工期公式 (`compute_component_diff_refit_quote`)
function M.compute_component_diff_refit_quote(ctx)
  local cfg = DATA.shipbuilding.shipbuilding_formulas.component_diff_refit
  local scaled_hull_labor = ctx.scaled_hull_labor or 240
  local share_bp = ctx.changed_subsystem_share_bp or 1500
  local changed_parts = ctx.changed_parts_count or 1
  if changed_parts < 1 then changed_parts = 1 end
  local daily_labor = ctx.daily_labor or 1
  if daily_labor < 1 then daily_labor = 1 end

  local new_bom_cost = ctx.new_parts_bom_cost_milli or 0
  local old_salvage = ctx.old_parts_salvage_credit_milli or 0
  local daily_berth_opex = ctx.daily_berth_opex_milli or 0
  local monopoly_markup_bp = ctx.monopoly_markup_bp or 12000
  local tech_premium_bp = ctx.tech_premium_bp or 0
  local active_frontiers = ctx.active_frontiers or 0

  local refit_labor_raw = (((scaled_hull_labor * cfg.non_keel_labor_pct) // 100) * share_bp // 10000)
    * cfg.strip_and_install_pct // 100
  local refit_labor_hours = CTX.clamp(refit_labor_raw, cfg.min_refit_labor_hours, cfg.max_refit_labor_hours)
  local refit_drydock_days = (refit_labor_hours + daily_labor - 1) // daily_labor
  if refit_drydock_days < cfg.min_refit_days then
    refit_drydock_days = cfg.min_refit_days
  end

  local dock_opex_cost = daily_berth_opex * refit_drydock_days
  local conversion_overhead_cost = CTX.mul_bp(new_bom_cost, cfg.conversion_overhead_bp)
    + cfg.conversion_per_part_milli * changed_parts

  local corp_rd_scale_bp = CTX.clamp(
    cfg.rd_amort_base_bp
      + (tech_premium_bp * cfg.rd_amort_tech_num) // cfg.rd_amort_tech_den
      + active_frontiers * cfg.rd_amort_per_frontier_bp,
    cfg.rd_amort_min_bp,
    cfg.rd_amort_max_bp
  )
  local rd_amortization_cost = CTX.mul_bp(new_bom_cost, corp_rd_scale_bp)

  local gross_before_salvage = new_bom_cost + dock_opex_cost + conversion_overhead_cost + rd_amortization_cost
  local direct_after_salvage = gross_before_salvage - old_salvage
  if direct_after_salvage < cfg.min_direct_cost_milli then
    direct_after_salvage = cfg.min_direct_cost_milli
  end

  local profit_margin_bp = CTX.clamp(
    monopoly_markup_bp - 10000,
    cfg.profit_margin_min_bp,
    cfg.profit_margin_max_bp
  )
  local corp_profit = CTX.mul_bp(gross_before_salvage, profit_margin_bp)
  if corp_profit < cfg.min_profit_milli then
    corp_profit = cfg.min_profit_milli
  end

  local net_contract_price = direct_after_salvage + corp_profit
  local net_profit_per_slipway_day = corp_profit // refit_drydock_days
  local is_rolling_zone = (share_bp <= cfg.rolling_zone_max_share_bp) and (ctx.keel_changed ~= true)

  return {
    refit_labor_hours = refit_labor_hours,
    refit_drydock_days = refit_drydock_days,
    dock_opex_cost_milli = dock_opex_cost,
    conversion_overhead_cost_milli = conversion_overhead_cost,
    rd_amortization_cost_milli = rd_amortization_cost,
    direct_cost_after_salvage_milli = direct_after_salvage,
    corp_profit_milli = corp_profit,
    net_contract_price_milli = net_contract_price,
    net_profit_per_slipway_day_milli = net_profit_per_slipway_day,
    is_rolling_zone = is_rolling_zone,
  }
end

-- 3. 毛坯原地舾装与退单转卖行商参数 (`compute_bare_hull_outfitting_params`)
function M.compute_bare_hull_outfitting_params(ctx)
  local cfg = DATA.shipbuilding.shipbuilding_formulas.bare_hull_outfitting
  local full_labor = ctx.full_labor or 240
  local has_revision = ctx.has_revision == true
  local pct = cfg.standard_outfitting_labor_pct
  if has_revision then
    pct = cfg.revised_outfitting_labor_pct
  end
  local outfitting_labor = (full_labor * pct) // 100
  if outfitting_labor < 24 then
    outfitting_labor = 24
  end
  local agreed = ctx.agreed_price_milli or 1000000
  local liquidation_ask = CTX.mul_bp(agreed, cfg.voyager_liquidation_price_bp)
  if liquidation_ask < cfg.voyager_liquidation_min_price_milli then
    liquidation_ask = cfg.voyager_liquidation_min_price_milli
  end
  return {
    outfitting_labor = outfitting_labor,
    lead_ship_test_wiring_mass_pct = cfg.lead_ship_test_wiring_mass_pct,
    truncate_series_discount_bp = cfg.truncate_series_discount_bp,
    liquidation_ask_milli = liquidation_ask,
  }
end

-- 4. 海试实测结果校准、船厂信誉奖惩与整改费公式 (`evaluate_sea_trial_calibration`)
function M.evaluate_sea_trial_calibration(ctx)
  local cfg = DATA.shipbuilding.shipbuilding_formulas.sea_trial_calibration
  local pitch_cfg = DATA.economy.peacetime_and_pitch.pitch
  local outcome = ctx.outcome or "on_target_or_exceeded"
  local comp_delta_bp = ctx.composite_perf_delta_bp or 0
  local min_unc = pitch_cfg.min_family_uncertainty_bp
  local unc_before = ctx.uncertainty_before_bp or pitch_cfg.default_family_uncertainty_bp
  if unc_before < min_unc then unc_before = min_unc end

  local div_u = cfg.uncertainty_halving_div
  if div_u < 1 then div_u = 2 end
  local unc_after = unc_before // div_u
  if unc_after < min_unc then unc_after = min_unc end

  local cred_delta = cfg.cred_delta_on_target_bp
  if outcome == "on_target_or_exceeded" then
    if comp_delta_bp >= cfg.exceed_bonus_threshold_bp then
      cred_delta = cfg.cred_delta_exceeded_high_bp
    else
      cred_delta = cfg.cred_delta_on_target_bp
    end
  elseif outcome == "minor_shortfall" then
    cred_delta = cfg.cred_delta_minor_shortfall_bp
  else
    cred_delta = cfg.cred_delta_redline_failed_bp
  end

  local cred_before = ctx.credibility_before_bp or pitch_cfg.default_corp_credibility_bp
  local cred_after = CTX.clamp(
    cred_before + cred_delta,
    pitch_cfg.min_corp_credibility_bp,
    pitch_cfg.max_corp_credibility_bp
  )

  local base_agreed = ctx.base_agreed_price_milli or 1000000
  local ceiling_price = base_agreed
  local rect_cost = 0
  if outcome == "minor_shortfall" then
    local mult = CTX.clamp(
      10000 + comp_delta_bp + cfg.minor_shortfall_price_offset_bp,
      cfg.minor_shortfall_price_min_bp,
      cfg.minor_shortfall_price_max_bp
    )
    ceiling_price = CTX.mul_bp(base_agreed, mult)
    rect_cost = CTX.mul_bp(base_agreed, cfg.minor_rect_cost_bp)
    if rect_cost < cfg.minor_rect_min_milli then
      rect_cost = cfg.minor_rect_min_milli
    end
  elseif outcome == "safety_redline_failed" then
    ceiling_price = CTX.mul_bp(base_agreed, cfg.redline_failed_price_bp)
    rect_cost = CTX.mul_bp(base_agreed, cfg.redline_rect_cost_bp)
    if rect_cost < cfg.redline_rect_min_milli then
      rect_cost = cfg.redline_rect_min_milli
    end
  end

  return {
    uncertainty_after_bp = unc_after,
    credibility_delta_bp = cred_delta,
    credibility_after_bp = cred_after,
    adjusted_ceiling_price_milli = ceiling_price,
    rect_cost_milli = rect_cost,
  }
end

-- 5. 客观工程指标 FoM 定代认证与民间创新气候评估 (`evaluate_rd_generation_and_climate`)
function M.evaluate_rd_generation_and_climate(ctx)
  local rcfg = DATA.shipbuilding.shipbuilding_formulas.rd_specialization
  local fom = ctx.figure_of_merit_bp or 10000
  local thrs = rcfg.fom_gen_thresholds_bp
  local gen = 1
  for g = 1, #thrs do
    if fom >= thrs[g] then
      gen = g
    end
  end
  local priv_idx = ctx.private_capital_index_bp or 10000
  local forced_broad = priv_idx < rcfg.private_capital_broad_rd_threshold_bp
  local vendor_mult = CTX.clamp(
    8500 + (priv_idx * 4500) // 10000,
    7000,
    rcfg.vendor_agility_max_mult_bp
  )
  return {
    certified_gen = gen,
    corp_forced_broad_rd = forced_broad,
    vendor_rd_agility_mult_bp = vendor_mult,
  }
end

local function fix_shortfall_axis(meas, pred, pct)
  if meas < pred then
    return meas + ((pred - meas) * pct) // 100
  end
  return meas
end

-- 6. Block IA 返坞工程整改费用分担与性能修复 (`evaluate_block_1a_rectification`)
function M.evaluate_block_1a_rectification(ctx)
  local rl = DATA.shipbuilding.pitch_and_admiralty.rectification_and_liquidation
  local rect_cost = math.max(0, ctx.rect_cost_milli or 0)
  local share_bp = CTX.clamp(
    ctx.cost_overrun_share_bp or 5000,
    rl.rect_crown_share_min_bp,
    rl.rect_crown_share_max_bp
  )
  local crown_share = mul_bp_floor_pos(rect_cost, share_bp)
  local corp_outlay = math.max(rl.rect_min_corp_outlay_cr * 1000, rect_cost - crown_share)
  local pct = rl.rect_shortfall_recovery_pct

  local meas = ctx.measured_specs or {}
  local pred = ctx.predicted_specs or {}
  local p_gen = math.max(meas.power_gen_milli or 0, meas.power_draw_milli or 0)
  local h_diss = math.max(meas.heat_diss_milli or 0, meas.heat_gen_milli or 0)

  return {
    crown_rect_share_milli = crown_share,
    corp_rework_outlay_milli = corp_outlay,
    firepower_milli = fix_shortfall_axis(meas.firepower_milli or 0, pred.firepower_milli or 0, pct),
    delta_v_milli = fix_shortfall_axis(meas.delta_v_milli or 0, pred.delta_v_milli or 0, pct),
    armor_milli = fix_shortfall_axis(meas.armor_milli or 0, pred.armor_milli or 0, pct),
    max_hp_milli = fix_shortfall_axis(meas.max_hp_milli or 0, pred.max_hp_milli or 0, pct),
    power_gen_milli = p_gen,
    heat_diss_milli = h_diss,
    credibility_recovery_bp = rl.rect_credibility_recovery_bp,
    follow_on_price_scale_bp = rl.rect_follow_on_price_scale_bp,
  }
end

-- 7. 退单毛坯改行商方舟 / 红线失败船体降级改重商船参数 (`evaluate_failed_hull_conversion`)
function M.evaluate_failed_hull_conversion(ctx)
  local rl = DATA.shipbuilding.pitch_and_admiralty.rectification_and_liquidation
  local cmd_sz = math.max(1, ctx.command_size or 1)
  local cur_fp = ctx.firepower_milli or 0
  local cur_cargo = ctx.cargo_cap_milli or 0
  local mode = ctx.mode or "redline_merchant"

  if mode == "voyager_ark" then
    local f_div = math.max(1, rl.voyager_ark_firepower_div)
    local next_fp = math.max(rl.voyager_ark_min_firepower_milli, cur_fp // f_div)
    local next_cargo = math.max(cur_cargo, cmd_sz * rl.voyager_ark_cargo_per_cmd_milli)
    return {
      voyager_spendable_share_bp = rl.voyager_spendable_share_bp,
      voyager_min_accept_share_bp = rl.voyager_min_accept_share_bp,
      nomad_spendable_share_bp = rl.nomad_spendable_share_bp,
      nomad_min_accept_share_bp = rl.nomad_min_accept_share_bp,
      iron_guild_spendable_share_bp = rl.iron_guild_spendable_share_bp,
      firepower_milli = next_fp,
      cargo_cap_milli = next_cargo,
    }
  end

  local base_val = math.max(rl.redline_merchant_min_hull_val_cr * 1000, ctx.estimated_cost_milli or 0)
  local merchant_ask = mul_bp_floor_pos(base_val, rl.redline_merchant_ask_bp)
  local m_div = math.max(1, rl.redline_merchant_firepower_div)
  local next_fp = math.max(rl.redline_merchant_min_firepower_milli, cur_fp // m_div)
  local next_cargo = math.max(cur_cargo, cmd_sz * rl.redline_merchant_cargo_per_cmd_milli)

  return {
    merchant_ask_milli = merchant_ask,
    firepower_milli = next_fp,
    cargo_cap_milli = next_cargo,
  }
end

return M
