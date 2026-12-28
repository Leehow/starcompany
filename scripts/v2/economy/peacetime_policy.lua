-- StarCompany V2 和平期中大型主力舰双用运营策略与月结脚本 (`scripts/v2/economy/peacetime_policy.lua`)
-- 玩家 UI 推荐 (`project_peacetime_ops_summary`)、AI 帝国调度与和平期月结共用同一权威脚本（纯整数确定性，零浮点/禁 `pairs`）。

local M = {}

local function pt_root()
  if DATA and DATA.economy and DATA.economy.peacetime_and_pitch then
    return DATA.economy.peacetime_and_pitch
  end
  return nil
end

local function pitch_cfg(key, fallback)
  local r = pt_root()
  if r and r.pitch and r.pitch[key] ~= nil then
    return r.pitch[key]
  end
  return fallback
end

local function ops_cfg()
  local r = pt_root()
  if r and r.operations then
    return r.operations
  end
  return {}
end

local function mode_def(mode_key)
  local r = pt_root()
  if r and r.peacetime_modes and r.peacetime_modes[mode_key] then
    return r.peacetime_modes[mode_key]
  end
  return {
    label_zh = "全装战备待命",
    mobilization_days = 0,
    compatible_with_rolling_refit = true,
    combat_ready_now = true,
    upkeep_offset_bp = 0,
    rent_mult_bp = 0,
    training_delta_bp = 0,
    extra_rel_months = 0,
  }
end

-- 1. 由公开星系接壤与外交态势在 Lua 内统一计算 `border_tension_bp`
function M.compute_border_tension_bp(ctx)
  local ops = ops_cfg()
  local thr = ops.recommend_thresholds or {}
  local occ_tension = thr.border_occupied_tension_bp or 10000
  if ctx.any_system_occupied == true then
    return occ_tension
  end
  local tension = ctx.border_tension_bp or 0
  local war_n = ctx.border_war_contacts or 0
  local truce_n = ctx.border_truce_contacts or 0
  local pact_n = ctx.border_pact_contacts or 0
  local other_n = ctx.border_other_contacts or 0
  local add = war_n * (thr.border_war_delta_bp or 6000)
    + truce_n * (thr.border_truce_delta_bp or 3000)
    + pact_n * (thr.border_pact_delta_bp or 0)
    + other_n * (thr.border_other_delta_bp or 1500)
  return CTX.clamp(tension + add, 0, occ_tension)
end

-- 2. 权威态势预设推荐（UI 投影与 AI 决策共用同一函数，零重复 Rust 分支）
function M.recommend_preset(ctx)
  local ops = ops_cfg()
  local thr = ops.recommend_thresholds or {}
  local at_war = ctx.at_war == true
  local swarm_active = ctx.swarm_active == true
  local imminent = (ctx.swarm_or_wild_imminent == true) or swarm_active
  local tension = M.compute_border_tension_bp(ctx)
  local net_cf = ctx.monthly_net_cashflow_milli or 0
  local dev_cols = ctx.developing_colonies or 0
  local corrupt_provs = ctx.high_corruption_provinces or 0
  local has_trade_pact = ctx.has_trade_pact == true
  local floor_cr = pitch_cfg("treasury_surplus_floor_cr", 3000)
  local treasury_cr = (ctx.treasury_milli or 0) // 1000

  if at_war or imminent then
    local reason = "战事或异星危机已迫近，立即清租召回全部主力舰转入满弹全装战备。"
    if swarm_active then
      reason = "深空噬星虫潮危急，建议立刻清租召回全部主力舰进入全装决战状态。"
    elseif at_war then
      reason = "帝国正处战争状态，建议紧急征召全部外租与商营巨舰回归战斗队列。"
    end
    return {
      recommended_preset = "full_war_mobilization",
      reason_zh = reason,
      reserve_standby_share_bp = 10000,
      border_tension_bp = tension,
    }
  end

  local vig_tension = thr.vigilance_tension_bp or 5500
  local vig_corrupt = thr.vigilance_corrupt_provinces or 1
  if tension >= vig_tension or corrupt_provs >= vig_corrupt then
    return {
      recommended_preset = "imperial_vigilance",
      reason_zh = "边境摩擦升级或地方封臣离心/总督腐败抬头，派旗舰皇家巡狩威慑并维持半月快反戒备。",
      reserve_standby_share_bp = 5000,
      border_tension_bp = tension,
    }
  end

  if net_cf < 0 or treasury_cr < floor_cr then
    return {
      recommended_preset = "trade_finances_war",
      reason_zh = "国库现金流偏紧，将闲置中大型舰转入停港租舱与武装商运以商养战，大幅冲抵维保并积累可靠性。",
      reserve_standby_share_bp = 2000,
      border_tension_bp = tension,
    }
  end

  local min_dev = thr.min_developing_colonies or 2
  if dev_cols >= min_dev and (not has_trade_pact) then
    return {
      recommended_preset = "frontier_build_and_science",
      reason_zh = "和平富余且多颗边疆殖民星急需基建爬坡，将巨舰改装为轨道移动基建工厂与深空科研母舰拉动种田与科技。",
      reserve_standby_share_bp = 2500,
      border_tension_bp = tension,
    }
  end

  local trade_reason = "星区承平无警，优先通过停港商业租舱与远洋武装商运回收维保、锻炼水兵并提升设备可靠性。"
  if has_trade_pact then
    trade_reason = "和平期且已签互开市场条约，推荐以商养战：近防停港租舱军训 + 富余主力外租贸易公司全包维保并磨合可靠性。"
  end
  return {
    recommended_preset = "trade_finances_war",
    reason_zh = trade_reason,
    reserve_standby_share_bp = 2500,
    border_tension_bp = tension,
  }
end

-- 3. 轻量平战改舱工费与转换工期公式
function M.compute_conversion_quote(ctx)
  local ops = ops_cfg()
  local fees = ops.conversion_fees_cr or {}
  local timing = ops.conversion_timing or {}
  local cur_mode = ctx.current_mode or "combat_standby"
  local tgt_mode = ctx.target_mode or "combat_standby"
  local hull_tier = ctx.hull_tier or "medium"
  local is_titan = ctx.is_titan == true

  local fee_cr = 0
  if tgt_mode == "orbital_mothball" then
    fee_cr = fees.orbital_mothball or 15
  elseif is_titan then
    fee_cr = fees.titan or 120
  elseif hull_tier == "capital" then
    fee_cr = fees.capital or 48
  elseif hull_tier == "medium" then
    fee_cr = fees.medium or 22
  else
    fee_cr = fees.small or 0
  end

  local cur_def = mode_def(cur_mode)
  local tgt_def = mode_def(tgt_mode)
  local raw_days = 0
  if tgt_mode == "combat_standby" then
    raw_days = cur_def.mobilization_days or 0
  else
    local div = timing.enter_mode_div or 2
    if div < 1 then div = 1 end
    raw_days = (tgt_def.mobilization_days or 0) // div
    local min_enter = timing.enter_mode_min_days or 8
    if raw_days < min_enter then
      raw_days = min_enter
    end
  end

  local scale_bp = CTX.clamp(
    ctx.ship_build_time_scale_bp or 10000,
    timing.time_scale_min_bp or 500,
    timing.time_scale_max_bp or 30000
  )
  local conv_days = CTX.clamp(
    (raw_days * scale_bp) // 10000,
    timing.min_conv_days or 1,
    timing.max_conv_days or 90
  )

  return {
    conv_fee_milli = fee_cr * 1000,
    conv_days = conv_days,
  }
end

-- 4. 四大和平运营预设的逐舰分配算法 (`plan_preset_assignments`)
-- 输入：`{ preset = string, has_trade_partner = bool, capital_planet_id = string, frontier_planets = {string...}, ship_ids = {string...} }`
function M.plan_preset_assignments(ctx)
  local preset = ctx.preset or "trade_finances_war"
  local has_trade = ctx.has_trade_partner == true
  local cap_pid = ctx.capital_planet_id or ""
  local frontiers = ctx.frontier_planets or {}
  local ship_ids = ctx.ship_ids or {}
  local f_len = #frontiers
  local out = {}

  for i = 1, #ship_ids do
    local sid = ship_ids[i]
    local idx0 = i - 1
    local mode = "combat_standby"
    local target_pid = ""

    if preset == "full_war_mobilization" then
      mode = "combat_standby"
      target_pid = ""
    elseif preset == "imperial_vigilance" then
      if idx0 == 0 then
        mode = "royal_circuit_inspection"
      else
        mode = "port_lease_and_drill"
      end
      target_pid = cap_pid
    elseif preset == "frontier_build_and_science" then
      if idx0 == 0 then
        mode = "orbital_mobile_factory"
        if f_len >= 1 then
          target_pid = frontiers[1]
        else
          target_pid = cap_pid
        end
      elseif idx0 == 1 then
        mode = "deep_space_science"
        target_pid = cap_pid
      elseif (idx0 % 2) == 0 then
        mode = "orbital_mobile_factory"
        if f_len >= 1 then
          target_pid = frontiers[(idx0 % f_len) + 1]
        else
          target_pid = cap_pid
        end
      else
        mode = "port_lease_and_drill"
        target_pid = cap_pid
      end
    else
      -- trade_finances_war
      if idx0 == 0 then
        mode = "port_lease_and_drill"
      elseif has_trade or ((idx0 % 2) == 1) then
        mode = "armed_merchant_charter"
      else
        mode = "royal_circuit_inspection"
      end
      target_pid = cap_pid
    end

    out[i] = {
      ship_id = sid,
      mode = mode,
      target_planet_id = target_pid,
    }
  end

  return { assignments = out }
end

-- 5. 单舰和平期月度收益、维保冲抵、科研/基建/反腐与可靠性磨合结算公式
function M.settle_peacetime_ship_month(ctx)
  local ops = ops_cfg()
  local effs = ops.mode_effects or {}
  local rents = ops.hull_monthly_rent_base_cr or {}
  local mode = ctx.mode or "combat_standby"
  local mdef = mode_def(mode)
  local is_titan = ctx.is_titan == true
  local hull_tier = ctx.hull_tier or "medium"
  local rolling_refit = ctx.rolling_refit == true

  local noise_bp = 10000
  if rolling_refit then
    noise_bp = ops.rolling_refit_noise_discount_bp or 8500
  end

  local base_rent_cr = 0
  if is_titan then
    base_rent_cr = rents.titan or 260
  elseif hull_tier == "capital" then
    base_rent_cr = rents.capital or 78
  elseif hull_tier == "medium" then
    base_rent_cr = rents.medium or 28
  else
    base_rent_cr = rents.small or 0
  end
  local base_rent_milli = base_rent_cr * 1000
  local est_sla_milli = ctx.est_sla_milli or 0
  local hh_bal = ctx.hh_balance_milli or 0
  local carrier_bal = ctx.carrier_balance_milli or 0
  local corp_bal = ctx.corp_balance_milli or 0
  local has_host_corp = ctx.has_host_corp == true

  local t_clamp = ops.training_delta_clamp_bp or 2000
  local training_delta = CTX.clamp(mdef.training_delta_bp or 0, -t_clamp, t_clamp)
  local extra_rel_months = mdef.extra_rel_months or 0
  local bonus_rel_bp = extra_rel_months * (ops.duane_bonus_rel_per_extra_month_bp or 14)

  local res = {
    ship_id = ctx.ship_id or "",
    expose_civilian_intel = false,
    from_hh_milli = 0,
    from_carrier_milli = 0,
    from_corp_milli = 0,
    hh_reason = "",
    carrier_reason = "",
    corp_reason = "",
    tax_rev_credit_milli = 0,
    corp_rd_acc_add_milli = 0,
    upkeep_offset_milli = 0,
    rent_income_milli = 0,
    law_fit_gain_bp = 0,
    mat_char_gain_bp = 0,
    science_cap_bp = 9950,
    frontier_gain_milli = 0,
    lab_intel_bp = 0,
    planet_infra_add_bp = 0,
    max_planet_infra_bp = 22000,
    gov_greed_cut_bp = 0,
    gov_greed_floor_bp = 400,
    gov_loyalty_gain_bp = 0,
    house_loyalty_gain_bp = 0,
    max_loyalty_bp = 10000,
    corp_smuggling_heat_cut_bp = 0,
    training_delta_bp = training_delta,
    min_training_bp = ops.min_ship_training_bp or 5000,
    max_training_bp = ops.max_ship_training_bp or 10000,
    extra_rel_months = extra_rel_months,
    bonus_rel_bp = bonus_rel_bp,
    max_reliability_bp = ops.max_ship_reliability_bp or 9920,
  }

  if mode == "port_lease_and_drill" then
    local pe = effs.port_lease_and_drill or {}
    res.expose_civilian_intel = true
    local host_infra = CTX.clamp(
      ctx.host_infra_bp or 10000,
      pe.infra_min_bp or 8000,
      pe.infra_max_bp or 22000
    )
    local raw_lease = CTX.mul_bp(base_rent_milli, mdef.rent_mult_bp or 0)
      + CTX.mul_bp(est_sla_milli, mdef.upkeep_offset_bp or 0)
    local target_lease = CTX.mul_bp(CTX.mul_bp(raw_lease, host_infra), noise_bp)
    local hh_cap = (hh_bal * (pe.hh_cap_bp or 400)) // 10000
    if hh_cap < 0 then hh_cap = 0 end
    local paid = math.min(target_lease, hh_cap)
    if paid > 0 then
      res.from_hh_milli = paid
      res.hh_reason = "巨舰停港商用租舱租金（娱乐/商贸/仓储）"
      res.tax_rev_credit_milli = paid
      local cover_bp = math.min((mdef.upkeep_offset_bp or 0) + (pe.upkeep_cover_extra_bp or 1000), 10000)
      local max_cover = CTX.mul_bp(est_sla_milli, cover_bp)
      res.upkeep_offset_milli = math.min(paid, max_cover)
      res.rent_income_milli = math.max(0, paid - res.upkeep_offset_milli)
    end
  elseif mode == "armed_merchant_charter" then
    local ae = effs.armed_merchant_charter or {}
    res.expose_civilian_intel = true
    local trade_mult = mdef.rent_mult_bp or 0
    if ctx.has_trade_pact ~= true then
      trade_mult = (trade_mult * (ae.no_pact_rent_scale_bp or 7500)) // 10000
    end
    local target_cover = CTX.mul_bp(est_sla_milli, mdef.upkeep_offset_bp or 0)
    local target_rent = CTX.mul_bp(base_rent_milli, trade_mult)
    local target_total = target_cover + target_rent

    local carrier_avail = math.max(0, (carrier_bal * (ae.carrier_cap_bp or 2500)) // 10000)
    local from_carrier = math.min(target_total, carrier_avail)
    local rem = math.max(0, target_total - from_carrier)
    local hh_avail = math.max(0, (hh_bal * (ae.hh_cap_bp or 450)) // 10000)
    local from_hh = math.min(rem, hh_avail)
    local total_rec = from_carrier + from_hh

    res.from_carrier_milli = from_carrier
    res.carrier_reason = "武装商运巨舰带员租船费与维保代缴"
    res.from_hh_milli = from_hh
    res.hh_reason = "星际商团承租武装巨舰租金与维保补贴"
    if total_rec > 0 then
      res.tax_rev_credit_milli = total_rec
      res.upkeep_offset_milli = math.min(total_rec, target_cover)
      res.rent_income_milli = math.max(0, total_rec - res.upkeep_offset_milli)
    end
  elseif mode == "deep_space_science" then
    local se = effs.deep_space_science or {}
    local raw_grant = CTX.mul_bp(base_rent_milli, mdef.rent_mult_bp or 0)
      + CTX.mul_bp(est_sla_milli, mdef.upkeep_offset_bp or 0)
    local target_grant = CTX.mul_bp(raw_grant, noise_bp)
    local from_corp = 0
    if has_host_corp then
      local floor_milli = (se.corp_cash_floor_cr or 2200) * 1000
      local corp_surplus = math.max(0, corp_bal - floor_milli)
      local corp_avail = (corp_surplus * (se.corp_surplus_share_bp or 1000)) // 10000
      from_corp = math.min(target_grant, corp_avail)
      res.from_corp_milli = from_corp
      res.corp_reason = "深空科研母舰租舱实验费"
      res.corp_rd_acc_add_milli = from_corp
      res.law_fit_gain_bp = se.law_fit_gain_bp or 35
      res.mat_char_gain_bp = se.mat_char_gain_bp or 30
      res.science_cap_bp = se.science_cap_bp or 9950
      local f_pts = se.frontier_pts_medium or 20
      if is_titan then
        f_pts = se.frontier_pts_titan or 60
      elseif hull_tier == "capital" then
        f_pts = se.frontier_pts_capital or 36
      end
      res.frontier_gain_milli = f_pts * 1000
    end
    local rem = math.max(0, target_grant - from_corp)
    local from_hh = 0
    if rem > 0 then
      local hh_cap = math.max(0, (hh_bal * (se.hh_cap_bp or 250)) // 10000)
      from_hh = math.min(rem, hh_cap)
      res.from_hh_milli = from_hh
      res.hh_reason = "深空巡天科研院所联合经费"
    end
    local tot = from_corp + from_hh
    res.upkeep_offset_milli = tot
    res.tax_rev_credit_milli = tot

    local intel_bp = se.lab_intel_bp_medium or 160
    if is_titan then
      intel_bp = se.lab_intel_bp_titan or 420
    elseif hull_tier == "capital" then
      intel_bp = se.lab_intel_bp_capital or 280
    end
    res.lab_intel_bp = intel_bp
  elseif mode == "orbital_mobile_factory" then
    local fe = effs.orbital_mobile_factory or {}
    local raw_boost = fe.infra_boost_medium_bp or 50
    if is_titan then
      raw_boost = fe.infra_boost_titan_bp or 120
    elseif hull_tier == "capital" then
      raw_boost = fe.infra_boost_capital_bp or 85
    end
    res.planet_infra_add_bp = math.max(0, (raw_boost * noise_bp) // 10000)
    res.max_planet_infra_bp = fe.max_planet_infra_bp or 22000

    local raw_fee = CTX.mul_bp(base_rent_milli, mdef.rent_mult_bp or 0)
      + CTX.mul_bp(est_sla_milli, mdef.upkeep_offset_bp or 0)
    local target_fee = CTX.mul_bp(raw_fee, noise_bp)
    local hh_cap = math.max(0, (hh_bal * (fe.hh_cap_bp or 400)) // 10000)
    local paid = math.min(target_fee, hh_cap)
    if paid > 0 then
      res.from_hh_milli = paid
      res.hh_reason = "轨道移动工厂边疆预制代工费"
      res.tax_rev_credit_milli = paid
      local cover_bp = math.min((mdef.upkeep_offset_bp or 0) + (fe.upkeep_cover_extra_bp or 700), 10000)
      local max_cover = CTX.mul_bp(est_sla_milli, cover_bp)
      res.upkeep_offset_milli = math.min(paid, max_cover)
      res.rent_income_milli = math.max(0, paid - res.upkeep_offset_milli)
    end
  elseif mode == "royal_circuit_inspection" then
    local re = effs.royal_circuit_inspection or {}
    res.gov_greed_cut_bp = re.gov_greed_cut_bp or 60
    res.gov_greed_floor_bp = re.gov_greed_floor_bp or 400
    res.gov_loyalty_gain_bp = re.gov_loyalty_gain_bp or 120
    res.house_loyalty_gain_bp = re.house_loyalty_gain_bp or 120
    res.max_loyalty_bp = re.max_loyalty_bp or 10000
    res.corp_smuggling_heat_cut_bp = re.corp_smuggling_heat_cut_bp or 160
  end

  return res
end

-- 6. 批量月结入口（单次跨 FFI 结算多个在役主力舰）
function M.settle_peacetime_ships_month_batch(ctx)
  local ships = ctx.ships or {}
  local results = {}
  for i = 1, #ships do
    results[i] = M.settle_peacetime_ship_month(ships[i])
  end
  return { results = results }
end

return M
