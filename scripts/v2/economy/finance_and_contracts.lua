-- StarCompany V2 金融、银行、证券交易所、军购/矿权合同、商业买家、航运与封地投资纯整数规则 (`scripts/v2/economy/finance_and_contracts.lua`)
-- 铁律：100% 纯整数运算，严禁浮点、`/`、`^`、`pairs`/`next` 及可变 Upvalue (`OP_SETUPVAL == 0`)。

local M = {}

local function trunc_div(a, b)
  if b == 0 then
    return 0
  end
  local neg = (a < 0) ~= (b < 0)
  local ua = math.abs(a)
  local ub = math.abs(b)
  local q = ua // ub
  if neg then
    return -q
  end
  return q
end

-- 防溢出向零截断 `(a * b) / d`（与 Rust `(a as i128 * b as i128) / (d as i128)` 完全等价）
local function mul_div_trunc(a, b, d)
  if d <= 0 or a == 0 or b == 0 then
    return 0
  end
  local neg = (a < 0) ~= (b < 0)
  local ua = math.abs(a)
  local ub = math.abs(b)
  local qa = ua // d
  local ra = ua % d
  local qb = ub // d
  local rb = ub % d
  local res = qa * ub + ra * qb + (ra * rb) // d
  if neg then
    return -res
  end
  return res
end

-- 防溢出向上取整 `(a * b + d - 1) / d`（仅用于 `a >= 0, b >= 0, d > 0`）
local function mul_div_ceil_pos(a, b, d)
  if d <= 0 or a <= 0 or b <= 0 then
    return 0
  end
  local qa = a // d
  local ra = a % d
  local qb = b // d
  local rb = b % d
  local prod_r = ra * rb
  local extra = (prod_r + d - 1) // d
  return qa * b + ra * qb + extra
end

-- 与 `Milli::mul_bp_floor(bp)` 完全等价（向零截断 `(raw * bp) / 10000`）
local function mul_bp_floor(raw, bp)
  return mul_div_trunc(raw, bp, 10000)
end

-- 与 `mul_milli(a, b)` 完全等价（四舍五入 `(a * b) / 1000`）
local function mul_milli(a_raw, b_raw)
  return CTX.mul_div_round(a_raw, b_raw, 1000)
end

-- 精确无溢出比较非负整数乘积 `a * b > c * d`（21-bit 3 段肢体拆解，覆盖全部 63-bit 正整数）
local function gt_prod_pos(a, b, c, d)
  if a <= 0 or b <= 0 then
    return false
  end
  if c <= 0 or d <= 0 then
    return true
  end
  local B = 2097152 -- 2^21
  local a0 = a % B
  local t_a = a // B
  local a1 = t_a % B
  local a2 = t_a // B

  local b0 = b % B
  local t_b = b // B
  local b1 = t_b % B
  local b2 = t_b // B

  local c0 = c % B
  local t_c = c // B
  local c1 = t_c % B
  local c2 = t_c // B

  local d0 = d % B
  local t_d = d // B
  local d1 = t_d % B
  local d2 = t_d // B

  local l0 = a0 * b0
  local l1 = a0 * b1 + a1 * b0 + (l0 // B)
  l0 = l0 % B
  local l2 = a0 * b2 + a1 * b1 + a2 * b0 + (l1 // B)
  l1 = l1 % B
  local l3 = a1 * b2 + a2 * b1 + (l2 // B)
  l2 = l2 % B
  local l4 = a2 * b2 + (l3 // B)
  l3 = l3 % B

  local r0 = c0 * d0
  local r1 = c0 * d1 + c1 * d0 + (r0 // B)
  r0 = r0 % B
  local r2 = c0 * d2 + c1 * d1 + c2 * d0 + (r1 // B)
  r1 = r1 % B
  local r3 = c1 * d2 + c2 * d1 + (r2 // B)
  r2 = r2 % B
  local r4 = c2 * d2 + (r3 // B)
  r3 = r3 % B

  if l4 ~= r4 then return l4 > r4 end
  if l3 ~= r3 then return l3 > r3 end
  if l2 ~= r2 then return l2 > r2 end
  if l1 ~= r1 then return l1 > r1 end
  return l0 > r0
end

local function lookup_price_milli(prices_tbl, res_id)
  local dp = DATA.economy.finance_contracts_supply.default_market_prices_milli
  local prm_dp = DATA.ai.prm_and_pricing.default_base_prices_milli
  if prices_tbl and prices_tbl[res_id] then
    return prices_tbl[res_id]
  end
  if dp[res_id] then
    return dp[res_id]
  end
  if prm_dp and prm_dp[res_id] then
    return prm_dp[res_id]
  end
  return dp.fallback
end

-- 1. 8 舰型 NPC 通用造船局基准报价与冻结规格合成 (`contracts::build_npc_anchor_quote`)
function M.build_npc_anchor_quote(ctx)
  local fcs = DATA.economy.finance_contracts_supply
  local com = fcs.npc_anchor_common
  local hull_key = ctx.hull_class or "corvette"
  local h = fcs.npc_anchor_hulls[hull_key] or fcs.npc_anchor_hulls.corvette

  local time_scale_bp = CTX.clamp(ctx.ship_build_time_scale_bp or 10000, com.min_time_scale_bp, com.max_time_scale_bp)
  local days_per_ship = math.max(com.min_days_per_ship, (h.raw_days_per_ship * time_scale_bp) // 10000)
  local labor_hours = math.max(com.min_labor_hours, (h.raw_labor_hours * time_scale_bp) // 10000)

  local eff_armor = math.max(h.base_armor_milli, ctx.min_armor_milli or 0)
  local eff_fire = math.max(h.base_fire_milli, ctx.min_firepower_milli or 0)

  local eff_dv = h.base_dv_milli
  local base_accel = h.base_accel_milli
  if ctx.has_drive then
    eff_dv = ctx.drive_dv_milli or eff_dv
    base_accel = ctx.drive_accel_milli or base_accel
  end

  local base_crew = ctx.base_crew_nominal or 20
  local max_crew_req = ctx.max_crew_nominal or 0
  local nominal_crew = base_crew
  if max_crew_req > 0 then
    nominal_crew = math.max(com.min_nominal_crew, math.min(base_crew, max_crew_req))
  end
  local crew_min = (nominal_crew + 1) // 2

  local armor_ratio_bp = CTX.clamp(
    mul_div_trunc(eff_armor, 10000, math.max(1, h.base_armor_milli)),
    com.spec_ratio_min_bp,
    com.spec_ratio_max_bp
  )
  local fire_ratio_bp = CTX.clamp(
    mul_div_trunc(eff_fire, 10000, math.max(1, h.base_fire_milli)),
    com.spec_ratio_min_bp,
    com.spec_ratio_max_bp
  )
  local spec_mult_bp = (armor_ratio_bp + fire_ratio_bp) // 2

  local bom_map = {
    alloys = CTX.mul_bp(h.alloys_cr * 1000, spec_mult_bp),
    energy = h.energy_cr * 1000,
    armor_plate = CTX.mul_bp(h.armor_plate_cr * 1000, armor_ratio_bp),
    composites = h.composites_cr * 1000,
  }
  if ctx.has_drive and ctx.drive_bom then
    for i = 1, #ctx.drive_bom do
      local entry = ctx.drive_bom[i]
      local r = entry.resource_id
      local q = entry.qty_milli or 0
      local cur = bom_map[r] or 0
      if q > cur then
        bom_map[r] = q
      end
    end
  end

  local bom_lines = {}
  local bom_val = 0
  for r, qty in spairs(bom_map) do
    bom_lines[#bom_lines + 1] = {
      resource_id = r,
      qty_milli = qty,
    }
    bom_val = bom_val + mul_milli(qty, lookup_price_milli(ctx.prices, r))
  end

  local labor_cost = h.raw_labor_hours * com.labor_wage_per_hour_milli
  local estimated_cost = bom_val + labor_cost
  local unit_price = math.max(
    CTX.mul_bp(h.base_price_cr * 1000, spec_mult_bp),
    CTX.mul_bp(estimated_cost, com.cost_markup_bp)
  )

  local diff_mult_bp = 10000 + (ctx.npc_tech_diffusion_bp or 0)
  local dry_mass = (h.alloys_cr + h.armor_plate_cr + h.composites_cr) * com.dry_mass_mult
  local wet_mass = (h.alloys_cr + h.armor_plate_cr + h.composites_cr + h.energy_cr) * com.wet_mass_mult
  local struct_mass = (h.alloys_cr + h.armor_plate_cr + h.composites_cr + h.energy_cr) * com.struct_mass_mult
  if ctx.has_drive then
    dry_mass = ctx.drive_dry_mass_milli or dry_mass
    wet_mass = ctx.drive_wet_mass_milli or wet_mass
    struct_mass = ctx.drive_struct_mass_milli or struct_mass
  end

  local armor_scaled = mul_div_trunc(eff_armor, diff_mult_bp, 10000)
  local fire_scaled = mul_div_trunc(eff_fire, diff_mult_bp, 10000)
  local pen_scaled = math.max(h.base_pen_milli, trunc_div(eff_fire, com.pen_fire_div))
  local hp_scaled = mul_div_trunc(math.max(h.base_hp_milli, eff_armor * com.hp_armor_mult), diff_mult_bp, 10000)

  return {
    npc_id = com.npc_id,
    npc_name_zh = com.npc_name_zh,
    player_domestic_exclusive_name_zh = com.player_domestic_exclusive_name_zh,
    unit_price_milli = unit_price,
    delivery_days_per_ship = days_per_ship,
    labor_hours = labor_hours,
    estimated_cost_milli = estimated_cost,
    bom_lines = bom_lines,
    dry_mass_milli = dry_mass,
    wet_mass_milli = wet_mass,
    max_structural_mass_milli = struct_mass,
    accel_milli = base_accel,
    delta_v_milli = eff_dv,
    armor_milli = armor_scaled,
    firepower_milli = fire_scaled,
    kinetic_firepower_milli = fire_scaled,
    penetration_milli = pen_scaled,
    max_hp_milli = hp_scaled,
    reliability_bp = com.reliability_bp,
    crew_nominal = nominal_crew,
    crew_min = crew_min,
    supply_per_day_milli = (ctx.command_size or 1) * com.supply_per_cmd_size_milli,
    power_gen_milli = com.power_gen_milli,
    power_draw_milli = com.power_draw_milli,
    heat_gen_milli = com.heat_gen_milli,
    heat_diss_milli = com.heat_diss_milli,
    kinetic_resist_bp = com.kinetic_resist_bp,
    thermal_resist_bp = com.thermal_resist_bp,
    evasion_bp = com.evasion_bp,
    ew_resist_bp = com.ew_resist_bp,
    sustained_duty_bp = com.sustained_duty_bp,
  }
end

-- 2. 战时征用令直接成本与加工费定价 (`contracts::issue_requisition`)
function M.evaluate_requisition_price(ctx)
  local cfg = DATA.economy.finance_contracts_supply.rfq_and_requisition
  local bom_cost = ctx.bom_cost_milli or 0
  local labor_wages = (ctx.labor_hours or 0) * cfg.requisition_labor_wage_milli
  local direct_base = math.max(cfg.requisition_min_base_cr * 1000, bom_cost + labor_wages)
  local fee = CTX.mul_bp(direct_base, cfg.requisition_processing_fee_bp)
  return {
    direct_labor_milli = labor_wages,
    direct_base_milli = direct_base,
    fee_milli = fee,
    unit_price_milli = direct_base + fee,
  }
end

-- 3. 三阶段滚动托管拆分 (`contracts::split_price_into_three_rolling_stages`)
function M.split_rolling_milestone_stages(ctx)
  local cfg = DATA.economy.finance_contracts_supply.rolling_milestone
  local tot = math.max(cfg.min_total_milli, ctx.total_price_milli or 0)
  local st0_tot = math.max(cfg.min_stage_milli, mul_bp_floor(tot, cfg.stage0_share_bp))
  local st1_tot = math.max(cfg.min_stage_milli, mul_bp_floor(tot, cfg.stage1_share_bp))
  local st2_tot = math.max(cfg.min_stage_milli, tot - st0_tot - st1_tot)

  local totals = { st0_tot, st1_tot, st2_tot }
  local stages = {}
  for i = 1, 3 do
    local st = totals[i]
    local m = CTX.clamp(mul_bp_floor(st, cfg.material_share_bp), 1, st - 1)
    local s = st - m
    stages[i] = {
      m_milli = m,
      s_milli = s,
    }
  end
  return { stages = stages }
end

-- 4. 滚动托管阶段工程服务费进度放款 (`contracts::release_rolling_stage_payouts`)
function M.compute_rolling_service_release(ctx)
  local cfg = DATA.economy.finance_contracts_supply.rolling_milestone
  local s_raw = ctx.service_fee_milli or 0
  local s_rel = ctx.service_released_milli or 0
  local target_s = s_raw
  if not ctx.stage_completed then
    local l_k = math.max(1, ctx.work_total or 1)
    local w_k = CTX.clamp(ctx.work_done or 0, 0, l_k)
    local open_part = mul_bp_floor(s_raw, cfg.service_open_bp)
    local s_prog_pool = mul_bp_floor(s_raw, cfg.service_progress_bp)
    -- 精确匹配 `(s_raw * 7000 * w_k) / (10000 * l_k)`:
    local s_rem_bp = (s_raw * cfg.service_progress_bp) % 10000
    local prog_part = mul_div_trunc(s_prog_pool, w_k, l_k) + mul_div_trunc(s_rem_bp, w_k, 10000 * l_k)
    target_s = math.min(s_raw, open_part + prog_part)
  end
  return {
    target_service_milli = target_s,
    delta_service_milli = math.max(0, target_s - s_rel),
  }
end

-- 5. 破产托管三分支重整方案评估 (`contracts::resolve_receivership`)
function M.evaluate_receivership_plan(ctx)
  local cfg = DATA.economy.finance_contracts_supply.receivership
  local branch = ctx.branch or 1
  local wages_due = ctx.wages_due_milli or 0
  local debt = ctx.bank_overdue_milli or 0
  local cur_share = ctx.current_profit_share_bp or 2000

  local bailout = math.max(
    cfg.branch1_min_bailout_cr * 1000,
    wages_due + cfg.branch1_cash_buffer_cr * 1000
  ) + debt
  local next_share = math.min(cfg.branch1_profit_share_cap_bp, cur_share + cfg.branch1_profit_share_add_bp)
  local discount_bp = cfg.branch3_stock_discount_bp
  if branch == 2 then
    discount_bp = cfg.branch2_stock_discount_bp
  end

  local min_small = cfg.branch3_min_small_berths or 1
  if min_small < 1 then min_small = 1 end
  local small_berths = ctx.small_berths or 1
  local med_berths = ctx.med_berths or 0
  local cap_berths = ctx.cap_berths or 0
  local busy_small = ctx.busy_small or 0
  local busy_med = ctx.busy_med or 0
  local busy_cap = ctx.busy_cap or 0

  local keep_small = math.max(min_small, busy_small)
  local shed_small = math.max(0, small_berths - keep_small)
  local shed_med = math.max(0, med_berths - busy_med)
  local shed_cap = math.max(0, cap_berths - busy_cap)
  local total_shed = shed_small + shed_med + shed_cap

  local bay_proceeds = cfg.branch3_bay_sale_proceeds_cr * 1000
  local pol_cash = ctx.polity_cash_milli or 0
  local pol_reserve = (cfg.branch3_polity_reserve_floor_cr or 400) * 1000
  local state_buy_bays = 0
  if branch == 3 and total_shed > 0 and bay_proceeds > 0 then
    if pol_cash >= bay_proceeds then
      local spendable_pol = math.max(bay_proceeds, pol_cash - pol_reserve)
      state_buy_bays = math.min(total_shed, spendable_pol // bay_proceeds)
    end
  end

  local min_distress = cfg.branch3_chapter11_min_distress_months or 12
  local distress_m = ctx.distress_months or 0
  local discharge_residual = (branch == 3)
    and (cfg.branch3_restructure_discharge_residual == true)
    and (distress_m >= min_distress)
  local restructure_share = math.min(
    cfg.branch3_restructure_profit_share_cap_bp or cfg.branch1_profit_share_cap_bp,
    cur_share + (cfg.branch3_restructure_profit_share_add_bp or 500)
  )

  return {
    bailout_milli = bailout,
    next_profit_share_bp = next_share,
    stock_discount_bp = discount_bp,
    bay_sale_proceeds_milli = bay_proceeds,
    matching_suspend_months = cfg.branch2_matching_suspend_months,
    shed_small_berths = shed_small,
    shed_med_berths = shed_med,
    shed_cap_berths = shed_cap,
    state_buy_bays = state_buy_bays,
    restructure_discharge_residual = discharge_residual,
    restructure_next_profit_share_bp = restructure_share,
  }
end

-- 6. 特许矿权保证金、反垄断 60% 国内份额校验与基建升级折旧 (`contracts::list_concession_auction / upgrade_concession_infra`)
function M.evaluate_concession_upgrade_and_share(ctx)
  local cfg = DATA.economy.finance_contracts_supply.concessions
  local min_upfront = ctx.min_upfront_milli or 0
  local perf_bond = math.max(cfg.min_bond_cr * 1000, CTX.mul_bp(min_upfront, cfg.bond_upfront_bp))

  local cur_lvl = ctx.cur_infra_level or 1
  local base_cost = cfg.infra_lv3_cost_cr * 1000
  if cur_lvl <= 1 then
    base_cost = cfg.infra_lv2_cost_cr * 1000
  end
  local upg_cost = base_cost
  if ctx.is_vertical_titan then
    upg_cost = CTX.mul_bp(base_cost, cfg.vertical_titan_infra_cost_bp)
  end
  local dep_months = math.max(1, cfg.depreciation_months)

  local dep_cnt = ctx.deposit_count or 0
  local tot_cap = ctx.total_cap_milli or 0
  local corp_cap = ctx.corp_cap_milli or 0
  local cand_cap = ctx.cand_cap_milli or 0
  local proj_bp = 0
  local share_exceeded = false
  if dep_cnt > 1 and tot_cap > 0 then
    proj_bp = mul_div_trunc(corp_cap + cand_cap, 10000, tot_cap)
    if proj_bp > cfg.max_domestic_resource_share_bp then
      share_exceeded = true
    end
  end

  return {
    performance_bond_milli = perf_bond,
    upgrade_cost_milli = upg_cost,
    depreciation_months = dep_months,
    depreciation_monthly_milli = trunc_div(upg_cost, dep_months),
    projected_share_bp = proj_bp,
    share_exceeded = share_exceeded,
  }
end

-- 7. 特许矿权密封标开标 NPV 评分与获胜者裁决 (`contracts::settle_concessions_month` Part A)
function M.evaluate_concession_auction(ctx)
  local cfg = DATA.economy.finance_contracts_supply.concessions
  local term_months = ctx.term_months or 24
  local royalty_bp = ctx.royalty_bp or 1500
  local min_upfront = ctx.min_upfront_milli or 0
  local perf_bond = ctx.performance_bond_milli or 0
  local p_prev = ctx.price_prev_milli or 0
  local base_cap = ctx.base_capacity_milli or 0

  local pv_months = (math.min(cfg.pv_cap_months, term_months) * cfg.pv_discount_pct) // 100

  local has_corp = ctx.has_corp_bid and true or false
  local corp_upfront = ctx.corp_upfront_milli or 0
  local corp_comm = ctx.corp_committed_milli or 0
  local corp_score = -1
  if has_corp then
    local corp_roy = mul_bp_floor(mul_milli(corp_comm, p_prev), royalty_bp)
    corp_score = corp_upfront + pv_months * corp_roy
  end

  local est_out = CTX.mul_bp(base_cap, cfg.npc_est_out_bp)
  local gross_m = mul_milli(est_out, p_prev)
  local net_margin_bp = math.max(cfg.npc_min_net_margin_bp, 10000 - royalty_bp - cfg.npc_opex_bp)
  local net_m = mul_bp_floor(gross_m, net_margin_bp)
  local npv = math.max(0, net_m * pv_months)
  local beta_bp = CTX.clamp(ctx.npc_beta_bp or cfg.npc_beta_min_bp, cfg.npc_beta_min_bp, cfg.npc_beta_max_bp)
  local want_upfront = math.max(min_upfront, mul_bp_floor(npv, beta_bp))
  local max_aff = (ctx.npc_balance_milli or 0) - perf_bond
  local has_npc = max_aff >= min_upfront
  local npc_upfront = 0
  local npc_comm = 0
  local npc_score = -1
  if has_npc then
    npc_upfront = math.min(want_upfront, max_aff)
    npc_comm = math.max(1000, mul_bp_floor(est_out, cfg.npc_committed_out_bp))
    local npc_roy = mul_bp_floor(mul_milli(npc_comm, p_prev), royalty_bp)
    npc_score = npc_upfront + pv_months * npc_roy
  end

  local winner = "none"
  local win_upfront = 0
  local win_comm = 0
  if has_corp and has_npc then
    if corp_score >= npc_score then
      winner = "corp"
      win_upfront = corp_upfront
      win_comm = corp_comm
    else
      winner = "npc"
      win_upfront = npc_upfront
      win_comm = npc_comm
    end
  elseif has_corp then
    winner = "corp"
    win_upfront = corp_upfront
    win_comm = corp_comm
  elseif has_npc then
    winner = "npc"
    win_upfront = npc_upfront
    win_comm = npc_comm
  end

  local sec_res = mul_bp_floor(win_upfront, cfg.security_reserve_bp)
  local upfront_direct = win_upfront - sec_res
  local dep_months = math.max(1, cfg.depreciation_months)

  return {
    winner = winner,
    upfront_milli = win_upfront,
    committed_milli = win_comm,
    security_reserve_milli = sec_res,
    upfront_direct_milli = upfront_direct,
    depreciation_months = dep_months,
    depreciation_monthly_milli = trunc_div(win_upfront, dep_months),
  }
end

-- 8. 特许矿权月度开采产出、封锁赔付、奥尔森总督截留与履约考核 (`contracts::settle_concessions_month` Part B)
function M.evaluate_concession_month(ctx)
  local cfg = DATA.economy.finance_contracts_supply.concessions
  local p_prev = ctx.price_prev_milli or 0
  local committed = ctx.committed_output_milli or 0

  if ctx.is_blockaded_or_occupied then
    local next_days = (ctx.blockaded_days_total or 0) + cfg.blockade_step_days
    local comp_paid = 0
    if next_days >= cfg.blockade_comp_min_days then
      local ver_loss = mul_bp_floor(mul_milli(committed, p_prev), cfg.blockade_loss_comp_bp)
      comp_paid = math.min(ctx.sec_avail_milli or 0, ver_loss)
    end
    return {
      blockaded = true,
      next_blockaded_days = next_days,
      comp_paid_milli = comp_paid,
      q_milli = 0,
      reserve_after_milli = ctx.remaining_reserve_milli or 0,
      royalty_due_milli = 0,
      royalty_paid_milli = 0,
      skim_bp = 0,
      gov_cut_milli = 0,
      polity_cut_milli = 0,
      next_underperform_months = ctx.underperform_months or 0,
      should_revoke = false,
    }
  end

  local infra_lvl = ctx.infra_level or 1
  local eta_base = cfg.infra_eta_lv1_bp
  if infra_lvl == 2 then
    eta_base = cfg.infra_eta_lv2_bp
  elseif infra_lvl >= 3 then
    eta_base = cfg.infra_eta_lv3_bp
  end
  local eta_corp_bp = eta_base + (ctx.ship_rig_bonus_bp or 0)
  local eff_infra = math.max(1, infra_lvl)
  local cap_raw = mul_div_trunc((ctx.base_capacity_milli or 0) * eff_infra, eta_corp_bp, 10000)

  local stability_bp = CTX.clamp(ctx.planet_stability_bp or 10000, cfg.min_stability_bp, 10000)
  local security_bp = 10000
  if ctx.refused_active then
    security_bp = cfg.refused_kickback_security_bp
  end
  local eff_cap_raw = mul_div_trunc(math.max(0, cap_raw), stability_bp * security_bp, 100000000)
  local rem_res = math.max(0, ctx.remaining_reserve_milli or 0)
  local q_milli = CTX.clamp(math.min(rem_res, eff_cap_raw), 0, rem_res)
  local reserve_after = math.max(0, rem_res - q_milli)

  local royalty_due = mul_bp_floor(mul_milli(q_milli, p_prev), ctx.royalty_bp or 0)
  local royalty_paid = math.min(math.max(0, ctx.holder_balance_milli or 0), math.max(0, royalty_due))

  local skim_bp = 0
  local gov_cut = 0
  local polity_cut = royalty_paid
  local gov_kind = ctx.gov_kind or "direct"

  if royalty_paid > 0 then
    if gov_kind == "appointed_gov" then
      if ctx.gov_present then
        local d = math.min(cfg.skim_max_hops, math.max(0, ctx.effective_hops or cfg.skim_default_hops))
        local h_rem = math.max(0, ctx.gov_term_rem_months or 0)
        local h_ema = math.max(1, ctx.lord_tenure_ema_months or 1)
        local h = math.max(0, math.min(h_rem, h_ema))
        local h0 = math.max(1, ctx.gov_olson_h0 or 12)
        local det = 0
        if ctx.gov_audited then
          det = det + cfg.skim_audit_deterrence_bp
        end
        if ctx.gov_has_proven_illicit then
          det = det + cfg.skim_proven_deterrence_bp
        end
        local olson_term = trunc_div(cfg.skim_olson_num * h0, h + h0)
        -- Environment-driven GovernorIntegrityEnv (zero hardcoded greed/6% floor!):
        -- Mirrors `court_and_policy.lua::compute_governor_skim_bp` using FiscalAndAdministration,
        -- provincial fiscal adequacy, and civic norm, demoting personal greed to a mild 35% prior.
        local court_osk = (DATA.governance and DATA.governance.court_dynasty_policy
          and DATA.governance.court_dynasty_policy.court
          and DATA.governance.court_dynasty_policy.court.olson_skim) or {}
        local prior_w = court_osk.personal_prior_weight_bp or 3500
        local personal_prior = ((ctx.gov_greed_bp or 1200) * prior_w) // 10000
        local inst_over = CTX.clamp(ctx.inst_oversight_bp or 0, 0, 10000)
        local inst_det = (inst_over * (court_osk.inst_oversight_max_det_bp or 1800)) // 10000
        local sal_ad = CTX.clamp(ctx.salary_adequacy_bp or 5000, 0, 10000)
        local sal_eff = 0
        if sal_ad < 5000 then
          sal_eff = ((5000 - sal_ad) * (court_osk.salary_underpay_max_bp or 550)) // 5000
        elseif sal_ad > 5000 then
          sal_eff = -(((sal_ad - 5000) * (court_osk.salary_wellpaid_max_det_bp or 450)) // 5000)
        end
        local norm_bp = CTX.clamp(ctx.civic_norm_bp or 5000, 0, 10000)
        local norm_eff = 0
        if norm_bp > 5000 then
          norm_eff = -(((norm_bp - 5000) * (court_osk.civic_norm_det_max_bp or 550)) // 5000)
        elseif norm_bp < 5000 then
          norm_eff = ((5000 - norm_bp) * (court_osk.civic_norm_cynical_max_bp or 400)) // 5000
        end
        local min_skim = court_osk.min_skim_bp or 0
        skim_bp = CTX.clamp(
          personal_prior + cfg.skim_per_hop_bp * d + olson_term + sal_eff + norm_eff - inst_det - det,
          min_skim,
          cfg.skim_max_bp
        )
      else
        skim_bp = cfg.skim_fallback_bp
      end
      local ret_bp = math.min(ctx.max_gov_retention_bp or 6000, math.max(0, ctx.local_retention_bp or 0))
      local net = royalty_paid - mul_bp_floor(royalty_paid, ret_bp)
      gov_cut = mul_bp_floor(net, skim_bp)
      polity_cut = net - gov_cut
    elseif gov_kind == "feudal_fief" then
      polity_cut = mul_bp_floor(royalty_paid, math.max(0, ctx.feudal_due_bp or 0))
    end
  end

  local thresh_bp = cfg.underperform_normal_threshold_bp
  if ctx.refused_active then
    thresh_bp = cfg.underperform_refused_threshold_bp
  end
  local thresh_q = mul_bp_floor(committed, thresh_bp)
  local next_under = 0
  if q_milli < thresh_q and reserve_after > 0 then
    next_under = (ctx.underperform_months or 0) + 1
  end

  return {
    blockaded = false,
    next_blockaded_days = ctx.blockaded_days_total or 0,
    comp_paid_milli = 0,
    q_milli = q_milli,
    reserve_after_milli = reserve_after,
    royalty_due_milli = royalty_due,
    royalty_paid_milli = royalty_paid,
    skim_bp = skim_bp,
    gov_cut_milli = gov_cut,
    polity_cut_milli = polity_cut,
    next_underperform_months = next_under,
    should_revoke = next_under >= cfg.revoke_underperform_months,
  }
end

-- 9. 卫国应急无息授信额度核定 (`banking::defense_credit_status`)
function M.evaluate_defense_credit(ctx)
  local bk = DATA.economy.finance_contracts_supply.banking
  local tax = ctx.last_monthly_tax_milli or 0
  local recurring = math.max(0, ctx.recurring_expense_milli or 0)
  local net = mul_bp_floor(tax, bk.defense_revenue_haircut_bp) - recurring
  local fiscal = mul_bp_floor(math.max(0, net), bk.defense_fiscal_months_bp) - (ctx.war_bonds_issued_milli or 0)
  local support_bp = CTX.clamp(ctx.support_scale_bp or 0, 0, 10000)
  local half_eq = mul_bp_floor(ctx.equity_milli or 0, bk.defense_equity_cap_bp)
  local mandate = mul_bp_floor(half_eq, support_bp)
  local limit = math.max(0, math.min(ctx.available_milli or 0, math.min(fiscal, mandate)))
  return {
    limit_milli = limit,
    loan_days = bk.defense_loan_days,
  }
end

-- 10. 国内供应商扩产贷款授信核定 (`banking::firm_offer`)
function M.evaluate_firm_credit_offer(ctx)
  local bk = DATA.economy.finance_contracts_supply.banking
  local expected = ctx.expected_milli or 0
  local last_rev = ctx.last_revenue_milli or 0
  local last_prof = ctx.last_net_profit_milli or 0
  local cap_stock = ctx.capital_stock_milli or 0
  if expected <= 0 or cap_stock <= 0 or last_rev <= 0 then
    return { eligible = false, available_milli = 0, rate_bp = 0, loan_months = bk.firm_loan_months }
  end

  local cash = ctx.bank_cash_milli or 0
  local deposits = ctx.deposits_milli or 0
  local active = ctx.active_loans_milli or 0
  local equity = cash + active - deposits
  local den = math.max(1, bk.reserve_ratio_den)
  local reserve = (deposits + den - 1) // den

  local loss_flag = 0
  if last_prof <= 0 then
    loss_flag = 1
  end
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local cg_w = cpl.corp_gov_to_credit_spread_bp or 2000
  local cg_kpi = ctx.corp_gov_kpi_bp or 10000
  local has_reg = ctx.has_property_registry == true
  local has_aud = ctx.has_corp_cross_audit == true
  -- Audited property registry & enacted corporate governance institutions directly reduce lender default uncertainty
  -- (zero hidden-truth linear spray or artificial deadbands).
  local gov_signal = (cg_kpi - 10000) + (has_reg and 800 or 0) + (has_aud and 800 or 0)
  local spread_shift = -((gov_signal * cg_w) // 100000)
  local rate_bp = CTX.clamp(bk.firm_base_annual_bp + bk.firm_loss_surcharge_bp * loss_flag + spread_shift, 200, 3500)
  local net = math.min(expected, last_rev) + math.min(0, last_prof)
  if net <= 1 then
    return { eligible = false, available_milli = 0, rate_bp = rate_bp, loan_months = bk.firm_loan_months }
  end

  local months = math.max(1, bk.firm_loan_months)
  local denom = (120000 // months) + rate_bp
  local service = mul_div_trunc(net - 1, 120000, math.max(1, denom))
  local lev_shift = (gov_signal * cg_w) // 10000
  local eff_max_lev_bp = CTX.clamp(bk.max_leverage_bp + lev_shift, 12000, 80000)
  local lev_room = mul_bp_floor(equity, eff_max_lev_bp) - active
  local avail = math.max(
    0,
    math.min(
      cash - reserve,
      math.min(lev_room, math.min(equity, math.min(cap_stock, service)))
    )
  )
  return {
    eligible = true,
    available_milli = avail,
    rate_bp = rate_bp,
    loan_months = months,
  }
end

-- 11. 国家银行创世注资、月末居民储蓄再平衡与逾期回收底线 (`banking::init / rebalance / recover_month`)
function M.evaluate_bank_genesis_and_rebalance(ctx)
  local bk = DATA.economy.finance_contracts_supply.banking
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local sav_bp = ctx.savings_bp or 0
  local trust_bp = ctx.stranger_trust_bp or 5000
  local sav_w = cpl.savings_to_deposit_scale_bp or 7500
  local tr_w = cpl.trust_to_deposit_scale_bp or 3500
  -- High household savings ideology + higher stranger trust deepen formal bank deposits (more credit & war-bond depth);
  -- low savings / low trust keep cash outside the formal bank (higher liquid consumption, thinner credit pool).
  local dep_mult_bp = CTX.clamp(
    10000 + ((sav_bp * sav_w) // 10000) + (((trust_bp - 5000) * tr_w) // 10000),
    5500,
    16000
  )
  local eff_reb_bp = CTX.clamp(mul_bp_floor(bk.household_rebalance_deposit_bp, dep_mult_bp), 800, 8500)
  local gen_cap = mul_bp_floor(math.max(0, ctx.polity_cash_milli or 0), bk.genesis_polity_capital_bp)
  local gen_dep = mul_bp_floor(math.max(0, ctx.surplus_milli or 0), bk.genesis_household_deposit_bp)
  local reb_pool = math.max(0, (ctx.liquid_margin_milli or 0) + (ctx.saved_milli or 0))
  local reb_target = mul_bp_floor(reb_pool, eff_reb_bp)
  return {
    genesis_capital_milli = gen_cap,
    genesis_deposit_milli = gen_dep,
    rebalance_target_milli = reb_target,
    polity_recovery_floor_milli = bk.polity_recovery_floor_cr * 1000,
  }
end

-- 12. 证券大厅特许船厂每股估值 (`exchange::share_unit_price / view`)
function M.evaluate_exchange_valuation(ctx)
  local ex = DATA.economy.finance_contracts_supply.exchange
  local base_sh = ex.base_shares
  local total = base_sh + (ctx.issued_shares or 0)
  local own = base_sh - (ctx.sold_shares or 0)
  if total <= 0 then
    return {
      total_shares = 0,
      founder_shares = own,
      market_val_milli = 0,
      unit_price_milli = 0,
      has_unit_price = false,
      can_offer = false,
    }
  end

  local cash = ctx.cash_milli or 0
  local assets = cash + (ctx.depreciation_assets_milli or 0)
  local income = ctx.forecast_income_milli or 0
  local liab = ctx.liabilities_milli or 0
  local market_val = assets + income - liab
  local healthy = (not ctx.receivership_active) and ((ctx.bank_overdue_milli or 0) <= 0)

  if healthy and market_val > 0 then
    local unit = trunc_div(market_val, total)
    if unit > 0 then
      return {
        total_shares = total,
        founder_shares = own,
        market_val_milli = market_val,
        unit_price_milli = unit,
        has_unit_price = true,
        can_offer = true,
      }
    end
  end

  local nav = math.max(0, cash - liab)
  local nav_unit = trunc_div(nav, total)
  return {
    total_shares = total,
    founder_shares = own,
    market_val_milli = market_val,
    unit_price_milli = nav_unit,
    has_unit_price = nav_unit > 0,
    can_offer = false,
  }
end

-- 13. 迁徙家族船厂股份转让撮合 (`exchange::plan_sell_family_shares`)
function M.evaluate_exchange_share_liquidation(ctx)
  local ex = DATA.economy.finance_contracts_supply.exchange
  local owned = math.max(0, ctx.owned_shares or 0)
  local unit = ctx.unit_price_milli or 0
  local total = ctx.total_shares or ex.base_shares
  if owned <= 0 or unit <= 0 or total <= 0 then
    return { fills = {}, rem_shares = owned }
  end

  local max_per_owner = total // math.max(1, ex.max_single_owner_share_den)
  local buyers = ctx.buyers or {}
  local bids = {}
  for i = 1, #buyers do
    local b = buyers[i]
    local bp = ex.family_buy_cash_bp
    if b.is_public then
      bp = ex.public_buy_surplus_bp
    end
    local cap = mul_bp_floor(math.max(0, b.avail_base_milli or 0), bp)
    local room = math.max(0, max_per_owner - (b.cur_owned or 0))
    local qty = math.max(0, math.min(cap // unit, room))
    if qty > 0 then
      bids[#bids + 1] = {
        id = b.id,
        is_public = b.is_public and true or false,
        cap = cap,
        qty = qty,
      }
    end
  end

  -- 确定性排序：非 public 优先 -> cap 降序 -> id 字典序升序
  for i = 2, #bids do
    local cur = bids[i]
    local j = i - 1
    while j >= 1 do
      local prev = bids[j]
      local swap = false
      if prev.is_public and (not cur.is_public) then
        swap = true
      elseif prev.is_public == cur.is_public then
        if cur.cap > prev.cap then
          swap = true
        elseif cur.cap == prev.cap and cur.id < prev.id then
          swap = true
        end
      end
      if swap then
        bids[j + 1] = prev
        j = j - 1
      else
        break
      end
    end
    bids[j + 1] = cur
  end

  local rem = owned
  local fills = {}
  for i = 1, #bids do
    if rem <= 0 then
      break
    end
    local b = bids[i]
    local take = math.min(rem, b.qty)
    local price = unit * take
    if take > 0 and price > 0 then
      fills[#fills + 1] = {
        id = b.id,
        qty = take,
        price_milli = price,
      }
      rem = rem - take
    end
  end

  return {
    fills = fills,
    rem_shares = rem,
  }
end

-- 14. 首都税收权转让与拍卖竞价 (`exchange::plan_sell_family_tax_right / view`)
function M.evaluate_tax_right_resale_and_auction(ctx)
  local ex = DATA.economy.finance_contracts_supply.exchange
  local monthly = mul_bp_floor(math.max(0, ctx.last_tax_remitted_milli or 0), ex.tax_right_share_bp)
  if monthly <= 0 then
    return {
      valid = false,
      monthly_tax_share_milli = 0,
      has_family_buyer = false,
      buyer_id = "",
      crown_redeem = false,
      has_winner = false,
      winner_id = "",
      price_milli = 0,
      term_months = ex.tax_right_term_months,
    }
  end

  local mode = ctx.mode or "auction"
  local fams = ctx.families or {}

  if mode == "resale" then
    local left = ctx.left_months or 0
    local price = mul_div_trunc(monthly * left, ex.tax_right_resale_pct, 100)
    if price <= 0 then
      return {
        valid = false,
        monthly_tax_share_milli = monthly,
        has_family_buyer = false,
        buyer_id = "",
        crown_redeem = false,
        has_winner = false,
        winner_id = "",
        price_milli = 0,
        term_months = ex.tax_right_term_months,
      }
    end
    local best_avail = -1
    local best_id = ""
    for i = 1, #fams do
      local f = fams[i]
      local avail = mul_bp_floor(math.max(0, f.avail_after_prior_milli or 0), ex.tax_right_family_cash_bp)
      if avail >= price then
        if avail > best_avail or (avail == best_avail and (best_id == "" or f.id < best_id)) then
          best_avail = avail
          best_id = f.id
        end
      end
    end
    if best_id ~= "" then
      return {
        valid = true,
        monthly_tax_share_milli = monthly,
        has_family_buyer = true,
        buyer_id = best_id,
        crown_redeem = false,
        has_winner = true,
        winner_id = best_id,
        price_milli = price,
        term_months = ex.tax_right_term_months,
      }
    end
    local pol_avail = math.max(0, (ctx.crown_balance_after_prior_milli or 0) - ex.tax_right_crown_buffer_cr * 1000)
    if pol_avail >= price then
      return {
        valid = true,
        monthly_tax_share_milli = monthly,
        has_family_buyer = false,
        buyer_id = "",
        crown_redeem = true,
        has_winner = false,
        winner_id = "",
        price_milli = price,
        term_months = ex.tax_right_term_months,
      }
    end
    return {
      valid = false,
      monthly_tax_share_milli = monthly,
      has_family_buyer = false,
      buyer_id = "",
      crown_redeem = false,
      has_winner = false,
      winner_id = "",
      price_milli = price,
      term_months = ex.tax_right_term_months,
    }
  end

  -- `"auction"` 模式：按 `(bid, id)` 最大者胜出（与 Rust `bids.into_iter().max()` 一致）
  local best_bid = -1
  local best_id = ""
  local min_bid = monthly * ex.tax_right_min_bid_months
  for i = 1, #fams do
    local f = fams[i]
    local idx0 = i - 1
    local funds = mul_bp_floor(math.max(0, f.avail_after_prior_milli or 0), ex.tax_right_family_cash_bp)
    local mult_m = ex.tax_right_bid_base_months + (idx0 % math.max(1, ex.tax_right_bid_mod))
    local bid = math.min(funds, monthly * mult_m)
    if bid >= min_bid then
      if bid > best_bid or (bid == best_bid and f.id > best_id) then
        best_bid = bid
        best_id = f.id
      end
    end
  end

  return {
    valid = true,
    monthly_tax_share_milli = monthly,
    has_family_buyer = false,
    buyer_id = "",
    crown_redeem = false,
    has_winner = best_id ~= "",
    winner_id = best_id,
    price_milli = math.max(0, best_bid),
    term_months = ex.tax_right_term_months,
  }
end

-- 15. 证券大厅增发/老股变现簿记分配与月末分红 (`exchange::view / distribute`)
function M.evaluate_exchange_offerings_and_dividend(ctx)
  local ex = DATA.economy.finance_contracts_supply.exchange
  local mode = ctx.mode or "offerings"

  if mode == "dividend" then
    local total = math.max(1, ctx.total_shares or ex.base_shares)
    local amount = 0
    if not ctx.blocked then
      local raw_div = mul_bp_floor(math.max(0, ctx.profit_milli or 0), ex.dividend_payout_bp)
      amount = math.max(0, math.min(raw_div, ctx.available_cash_milli or 0))
    end
    local rem = amount
    local payouts = {}
    local owners = ctx.owners or {}
    for i = 1, #owners do
      local o = owners[i]
      local part = mul_div_trunc(amount, o.shares or 0, total)
      if part > 0 then
        payouts[#payouts + 1] = {
          id = o.id,
          amount_milli = part,
        }
        rem = rem - part
      end
    end
    return {
      total_dividend_milli = amount,
      founder_rem_milli = math.max(0, rem),
      payouts = payouts,
    }
  end

  -- `"offerings"` 模式 (`issue` + `sell`)
  local total = ctx.total_shares or ex.base_shares
  local own = ctx.founder_shares or ex.base_shares
  local unit = ctx.unit_price_milli or 0
  local market_val = ctx.market_val_milli or 0
  local last_div = ctx.last_dividend_milli or 0
  if unit <= 0 or total <= 0 then
    return { plans = {} }
  end

  local max_per_owner = total // math.max(1, ex.max_single_owner_share_den)
  local buyers = ctx.buyers or {}
  local bids = {}
  local demand = 0
  for i = 1, #buyers do
    local b = buyers[i]
    local bp = ex.family_buy_cash_bp
    if b.is_public then
      bp = ex.public_buy_surplus_bp
    end
    local cap = mul_bp_floor(math.max(0, b.avail_base_milli or 0), bp)
    local room = math.max(0, max_per_owner - (b.cur_owned or 0))
    local qty = math.min(cap // unit, room)
    if qty > 0 then
      bids[#bids + 1] = { id = b.id, qty = qty }
      demand = demand + qty
    end
  end

  local reserve = (ctx.last_opex_milli or 0) * ex.issue_opex_reserve_months
  local issue_target = (ctx.expand_capex_milli or 0) + math.max(0, reserve - (ctx.cash_milli or 0))
  local sell_target = trunc_div(market_val, math.max(1, ex.sell_valuation_den))

  local defs = {
    { action = "issue", goal = issue_target, limit = 2 * own - total - 1 },
    { action = "sell", goal = sell_target, limit = own - (total // 2) - 1 },
  }

  local plans = {}
  for d = 1, 2 do
    local def = defs[d]
    local want_n = (def.goal + unit - 1) // unit
    local n = math.min(want_n, math.min(demand, def.limit))
    if n > 0 then
      local left = n
      local book = demand
      local fills = {}
      for i = 1, #bids do
        local b = bids[i]
        local fill = mul_div_ceil_pos(left, b.qty, book)
        book = book - b.qty
        left = left - fill
        if fill > 0 then
          fills[#fills + 1] = {
            id = b.id,
            qty = fill,
            price_milli = unit * fill,
          }
        end
      end
      local proceeds = unit * n
      local after = own - n
      local new_total = total
      if def.action == "issue" then
        after = own
        new_total = total + n
      end
      local forgone = mul_div_trunc(last_div, own, total) - mul_div_trunc(last_div, after, new_total)
      plans[#plans + 1] = {
        action = def.action,
        shares = n,
        proceeds_milli = proceeds,
        after_shares = after,
        new_total = new_total,
        forgone_milli = forgone,
        partial = proceeds < def.goal,
        fills = fills,
      }
    end
  end

  return { plans = plans }
end

-- 16. 公共财政总包船厂批次结算 (`public_finance::settle_yard`)
function M.evaluate_npc_yard_settlement(ctx)
  local pf = DATA.economy.finance_contracts_supply.public_finance
  local avail = math.max(0, ctx.avail_yard_milli or 0)
  local proceeds = math.max(0, ctx.proceeds_milli or 0)
  local wage_rate = pf.npc_yard_labor_wage_milli

  local pay_supplier = 0
  local wages = 0
  local local_parts = 0
  local rem_proceeds = 0
  local cost = 0

  if ctx.has_supplier then
    pay_supplier = math.min(math.max(0, ctx.supplier_price_milli or 0), avail)
    rem_proceeds = math.max(pay_supplier, math.min(proceeds, avail))
    cost = pay_supplier
  elseif ctx.has_prepaid then
    local mat_paid = math.min(math.max(0, ctx.prepaid_milli or 0), proceeds)
    rem_proceeds = math.min(avail, math.max(0, proceeds - mat_paid))
    wages = math.min(rem_proceeds, (ctx.labor_hours or 0) * wage_rate)
    cost = wages
  else
    rem_proceeds = math.min(proceeds, avail)
    cost = math.min(rem_proceeds, math.max(0, ctx.estimated_cost_milli or 0))
    wages = math.min(cost, (ctx.labor_hours or 0) * wage_rate)
    local_parts = math.max(0, cost - wages)
  end

  local profit = math.max(0, rem_proceeds - cost)
  local tax = mul_bp_floor(profit, math.max(0, ctx.sector_tax_bp or 0))
  local dividend = math.max(0, profit - tax)

  return {
    pay_supplier_milli = pay_supplier,
    wages_milli = wages,
    local_parts_milli = local_parts,
    profit_milli = profit,
    tax_milli = tax,
    dividend_milli = dividend,
  }
end

-- 17. 主权舰队月度物资消耗维护费与薪资税补库方案 (`public_finance::monthly_upkeep / payroll_plan`)
function M.evaluate_polity_upkeep_and_payroll(ctx)
  local pf = DATA.economy.finance_contracts_supply.public_finance
  local ships = ctx.ships or {}
  local food = 0
  local energy = 0
  local alloys = 0
  for i = 1, #ships do
    local s = ships[i]
    local sup = s.supply_per_day_milli or 0
    local crew = s.crew_nominal or 0
    local rel = CTX.clamp(s.reliability_bp or 8800, 0, 10000)
    energy = energy + math.max(pf.ship_daily_min_energy_milli, trunc_div(sup, pf.ship_daily_energy_supply_div))
    food = food + ((crew * pf.ship_daily_food_per_1k_crew_milli + 999) // 1000)
    alloys = alloys + trunc_div(sup * (10000 - rel) + pf.ship_daily_alloys_round_add, pf.ship_daily_alloys_div)
  end

  local daily = mul_milli(food, ctx.food_price_milli or 0)
    + mul_milli(energy, ctx.energy_price_milli or 0)
    + mul_milli(alloys, ctx.alloys_price_milli or 0)
  local monthly_upkeep = daily * pf.month_days + (ctx.sla_upkeep_milli or 0)

  local gross = ctx.gross_wages_milli or 0
  if gross <= 0 then
    return {
      monthly_upkeep_milli = monthly_upkeep,
      has_payroll_plan = false,
      payroll_tax_bp = 0,
    }
  end

  local gap = math.max(0, (ctx.floor_milli or 0) + (ctx.next_order_milli or 0) - (ctx.polity_cash_milli or 0))
  local target = monthly_upkeep + trunc_div(gap, math.max(1, pf.payroll_replenish_months))
  local ordinary = math.max(0, (ctx.last_monthly_tax_milli or 0) - (ctx.last_payroll_tax_milli or 0))
  local need = math.min(math.max(0, ctx.household_surplus_milli or 0), math.max(0, target - ordinary))
  local raw_bp = mul_div_trunc(need, 10000, gross)
  local tax_bp = math.min(ctx.max_tax_bp or 2000, math.max(0, raw_bp))

  return {
    monthly_upkeep_milli = monthly_upkeep,
    has_payroll_plan = true,
    payroll_tax_bp = tax_bp,
  }
end

-- 18. 现货成舰商业挂牌要价 (`buyers::ask`)
function M.evaluate_commercial_ship_ask(ctx)
  local cfg = DATA.economy.finance_contracts_supply.buyers
  local est = ctx.estimated_cost_milli or 0
  local ref_p = ctx.reference_price_milli or 0
  local ask = ref_p
  if est > 0 then
    ask = math.max(
      CTX.mul_bp(est, cfg.ask_min_markup_bp),
      math.min(ref_p, CTX.mul_bp(est, cfg.ask_cost_markup_bp))
    )
  end
  return { ask_milli = ask }
end

-- 19. 国内航运公司报价、债券机会成本门槛、月度税利瀑布与备料排期 (`haulers`)
function M.evaluate_hauler_economics(ctx)
  local hl = DATA.economy.finance_contracts_supply.haulers
  local com = DATA.economy.finance_contracts_supply.npc_anchor_common
  local mode = ctx.mode or "monthly_waterfall"

  if mode == "player_quote" then
    local jit_due = ctx.jit_due_milli or 0
    local labor = (ctx.labor_hours or 0) * hl.labor_wage_per_hour_milli
    local est = ctx.estimated_cost_milli or 0
    local quote = math.max(
      CTX.mul_bp(est, hl.player_est_cost_floor_bp),
      CTX.mul_bp(jit_due + labor, hl.player_quote_margin_bp)
    )
    return { quote_milli = quote }
  end

  if mode == "pays_back" then
    local cap = ctx.cap_milli or 0
    local cargo = ctx.cargo_milli or 0
    local price = ctx.price_milli or 0
    local profit = ctx.profit_milli or 0
    if cap <= 0 or cargo <= 0 or price <= 0 or profit <= 0 then
      return { pays_back = false }
    end
    local eff_cargo = math.min(cargo, cap)
    local coupon = math.max(1, ctx.bond_coupon_bp or 1)
    -- 精确比较 `(profit * 10000) * eff_cargo > (price * coupon) * cap`
    local ok = gt_prod_pos(profit * 10000, eff_cargo, price * coupon, cap)
    return { pays_back = ok }
  end

  if mode == "stage_schedule" then
    local lh = ctx.labor_hours or 0
    local labor_cost = lh * hl.labor_wage_per_hour_milli
    local ts = CTX.clamp(ctx.ship_build_time_scale_bp or 10000, com.min_time_scale_bp, com.max_time_scale_bp)
    local scaled_labor = math.max(hl.min_scaled_labor_hours, (lh * ts) // 10000)
    local daily = math.max(1, hl.contractor_daily_labor)
    local build_days = math.max(1, (scaled_labor + daily - 1) // daily)
    return {
      labor_cost_milli = labor_cost,
      build_days = build_days,
    }
  end

  -- `"monthly_waterfall"`
  local opening = ctx.opening_milli or 0
  local closing = ctx.closing_milli or 0
  local revenue = math.max(0, opening - closing)
  local operating = mul_bp_floor(revenue, hl.operating_cost_bp)
  local tax_rate = math.min(hl.max_industry_tax_bp, math.max(0, ctx.capital_industry_tax_bp or 0))
  local tax = mul_bp_floor(revenue - operating, tax_rate)
  local profit = revenue - operating - tax
  local sustainable = math.min(profit, ctx.prior_profit_milli or 0)
  local contractor_price = math.max(
    ctx.std_estimated_cost_milli or 0,
    CTX.mul_bp(ctx.contractor_cost_raw_milli or 0, hl.contractor_margin_bp)
  )
  local reserve = math.max(ctx.player_quote_milli or 0, contractor_price) + CTX.mul_bp(operating, hl.operating_reserve_bp)
  local post_tax_bal = ctx.balance_after_tax_milli
  if post_tax_bal == nil then
    post_tax_bal = math.max(0, opening - operating - tax)
  end
  local dividend = math.max(0, post_tax_bal - reserve)

  return {
    revenue_milli = revenue,
    operating_milli = operating,
    tax_milli = tax,
    profit_milli = profit,
    sustainable_milli = sustainable,
    contractor_price_milli = contractor_price,
    reserve_milli = reserve,
    dividend_milli = dividend,
  }
end

-- 20. 封建家族领地剩余股权投资选股与配额核定 (`patrimony::invest`)
function M.evaluate_patrimony_investment(ctx)
  local pt = DATA.economy.finance_contracts_supply.patrimony
  local reserve = math.max(
    pt.min_reserve_cr * 1000,
    mul_bp_floor(ctx.last_retention_milli or 0, pt.retention_reserve_bp)
  ) + (ctx.tax_arrears_milli or 0)
  local budget = mul_bp_floor(math.max(0, (ctx.house_balance_milli or 0) - reserve), pt.invest_budget_bp)
  if budget <= 0 then
    return { has_target = false, firm_id = "", generation = 0, buy_bp = 0, cost_milli = 0 }
  end

  local cands = ctx.candidates or {}
  local has_best = false
  local best_score = -1
  local best_id = ""
  local best_gen = 0
  local best_bp = 0
  local best_cost = 0

  for i = 1, #cands do
    local c = cands[i]
    local profit = c.net_profit_milli or 0
    local val = c.valuation_milli or 0
    local free_bp = c.free_bp or 0
    local owned_bp = c.owned_bp or 0
    if profit > 0 and val > 0 and free_bp > 0 then
      local pool = mul_bp_floor(val, free_bp)
      if pool > 0 then
        local room_pos = pt.max_position_bp - owned_bp
        local aff_bp = math.min(pt.max_monthly_step_bp, mul_div_trunc(budget, 10000, pool))
        local bp = math.min(room_pos, math.min(pt.max_monthly_step_bp, aff_bp))
        if bp > 0 then
          local cost = mul_div_ceil_pos(pool, bp, 10000)
          if cost <= budget then
            local score = mul_div_trunc(profit, pt.yield_score_scale, val)
            local better = (not has_best)
              or (score > best_score)
              or (score == best_score and c.id > best_id)
            if better then
              has_best = true
              best_score = score
              best_id = c.id
              best_gen = c.generation or 0
              best_bp = bp
              best_cost = cost
            end
          end
        end
      end
    end
  end

  return {
    has_target = has_best,
    firm_id = best_id,
    generation = best_gen,
    buy_bp = best_bp,
    cost_milli = best_cost,
  }
end

return M
