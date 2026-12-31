-- StarCompany V2 宏观财政、商品市场出清、公司税/破产重整、行星人口迁移与横向并购权威规则脚本
-- (`scripts/v2/economy/macro_and_market.lua`)
-- 运行于月结边界与指令路径（`DailyLuaCalls == 0`），100% 纯整数确定性运算（零浮点/禁 `/`、`^`、`pairs`）。

local M = {}

local function ms_cfg()
  return DATA.economy.macro_and_sectors
end

local function idiv_trunc(a, b)
  if a >= 0 then
    return a // b
  end
  return -((-a) // b)
end

-- 1. 行星民意、犯罪率与稳定度公式 (`compute_polity_planets_mood`)
function M.compute_single_planet_mood(p, war_delta, poll_tax_happiness_arr)
  local pm = ms_cfg().planet_mood
  local tier_idx = CTX.clamp((p.tier_index or 2) + 1, 1, 5)
  local poll_happy = poll_tax_happiness_arr[tier_idx] or 0
  local city_tax_bp = p.city_tax_bp or 1000
  local ind_tax_bp = p.ind_tax_bp or 1500
  local ctax_count = p.ctax_goods_count or 0
  local has_palace = p.has_palace == true
  local blockaded = p.blockaded == true
  local over_domain_apply = p.apply_over_domain == true
  local over_domain = p.over_domain or 0
  local spires = p.spires or 0
  local forts = p.forts or 0
  local has_shortage = p.has_food_or_cg_shortage == true
  local infra_bp = p.infra_score_bp or 10000

  local city_pen = idiv_trunc(city_tax_bp - pm.city_tax_neutral_bp, pm.city_tax_divisor)
  local tax_happy_delta = poll_happy - city_pen
  local ind_happy_delta = -idiv_trunc(ind_tax_bp - pm.ind_tax_neutral_bp, pm.ind_tax_divisor)
  local ctax_happy_delta = pm.ctax_per_good_delta_bp * ctax_count

  local palace_bonus = 0
  if has_palace then
    palace_bonus = pm.palace_wonder_bonus_bp
  end
  local blockade_delta = 0
  if blockaded then
    blockade_delta = pm.blockade_happiness_delta_bp
  end
  local over_domain_crime = 0
  if over_domain_apply then
    over_domain_crime = over_domain * pm.over_domain_crime_per_planet_bp
  end
  local shortage_pen = 0
  if has_shortage then
    shortage_pen = pm.shortage_happiness_delta_bp
  end

  local infra_bonus = CTX.clamp(
    idiv_trunc(infra_bp - pm.infra_neutral_bp, pm.infra_divisor),
    pm.infra_bonus_min_bp,
    pm.infra_bonus_max_bp
  )

  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local ut_w = cpl.unrest_tol_weight_bp or 6500
  local def_w = cpl.deference_to_unrest_tol_bp or 3000
  local ut_bp = p.unrest_tolerance_bp or 0
  local def_bp = p.deference_bp or 5000
  local open_bp = p.edu_openness_bp or 0
  local satire_bp = p.satire_spark_bp or 0
  -- Orthogonal trade-off: high unrest tolerance & authority deference stabilize mood under shocks,
  -- while high openness amplifies tax-hike sensitivity and self-crown satire destabilizes urban mood.
  local soc_stab_shift = ((ut_bp * ut_w) // 25000) + (((def_bp - 5000) * def_w) // 30000) - (satire_bp // 6)
  local open_tax_drag = (city_pen > 0 and open_bp > 0) and ((city_pen * open_bp) // 10000) or 0

  local happy = CTX.clamp(
    pm.base_happiness_bp
      + tax_happy_delta
      - open_tax_drag
      + ind_happy_delta
      + ctax_happy_delta
      + war_delta
      + blockade_delta
      + infra_bonus
      + (palace_bonus // pm.palace_happiness_share_div)
      + shortage_pen
      + (soc_stab_shift // 2),
    pm.happiness_min_bp,
    pm.happiness_max_bp
  )

  local unhappy_gap = math.max(0, pm.crime_happy_ref_bp - happy)
  local crime = CTX.clamp(
    (unhappy_gap // pm.crime_happy_divisor)
      + pm.crime_base_bp
      + over_domain_crime
      - spires * pm.spire_crime_reduction_bp
      - forts * pm.fort_crime_reduction_bp,
    pm.crime_min_bp,
    pm.crime_max_bp
  )

  local stability = CTX.clamp(
    happy
      - (crime // pm.stability_crime_divisor)
      + pm.stability_base_offset_bp
      + palace_bonus
      + spires * pm.spire_stability_bonus_bp
      + forts * pm.fort_stability_bonus_bp
      + (soc_stab_shift // 2),
    pm.stability_min_bp,
    pm.stability_max_bp
  )

  return {
    planet_id = p.planet_id,
    happiness_bp = happy,
    crime_bp = crime,
    stability_bp = stability,
  }
end

function M.compute_polity_planets_mood(ctx)
  local pm = ms_cfg().planet_mood
  local war_delta = 0
  if ctx.at_war == true then
    war_delta = pm.war_happiness_delta_bp
  end
  local poll_arr = ctx.poll_tax_happiness_bp or DATA.rules.core_rules.poll_tax_happiness_bp
  local planets = ctx.planets or {}
  local out = {}
  for i = 1, #planets do
    out[i] = M.compute_single_planet_mood(planets[i], war_delta, poll_arr)
  end
  return { planets = out }
end

-- 2. 居民基础消费篮子与 Vic3 10% 精准消费税计算 (`compute_civilian_demand_and_ctax`)
function M.compute_civilian_demand_and_ctax(ctx)
  local cd = ms_cfg().civilian_baseline_demand
  local pop_total = math.max(0, ctx.pop_total or 0)
  local base_pop = math.max(1, ctx.baseline_colony_pop or 2000)
  local prices = ctx.domestic_prices_milli or {}
  local ctax_set = ctx.ctax_enabled or {}
  local rate_bp = cd.consumption_tax_rate_bp or 1000

  local demands = {}
  local total_ctax_milli = 0
  local basket = cd.basket_per_baseline_pop or {}

  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local sav_bp = ctx.savings_bp or 0
  local lux_bp = ctx.luxury_demand_bp or 0
  local status_bp = ctx.status_sensitivity_bp or 5000
  local cg_mult_bp = CTX.clamp(10000 - ((sav_bp * (cpl.savings_to_cg_drag_bp or 5000)) // 10000), 6500, 13500)
  local lux_mult_bp = CTX.clamp(
    10000 + ((lux_bp * (cpl.luxury_to_demand_scale_bp or 8000)) // 10000) + (((status_bp - 5000) * (cpl.status_to_luxury_scale_bp or 4000)) // 10000),
    4500,
    17500
  )

  for i = 1, #basket do
    local item = basket[i]
    local res = item.resource
    local qty_milli = (pop_total * item.units * 1000) // base_pop
    if res == "consumer_goods" then
      qty_milli = CTX.mul_bp(qty_milli, cg_mult_bp)
    end
    demands[i] = {
      resource = res,
      qty_milli = qty_milli,
    }
    if ctax_set[res] == true then
      local p_milli = prices[res] or 0
      local cons_val = CTX.mul_div_round(qty_milli, p_milli, 1000)
      total_ctax_milli = total_ctax_milli + ((cons_val * rate_bp) // 10000)
    end
  end

  if ctax_set.luxury_goods == true then
    local lux_qty = CTX.mul_bp((pop_total * (cd.luxury_ctax_milli_per_baseline_pop or 6000)) // base_pop, lux_mult_bp)
    local ref_res = cd.luxury_ref_commodity or "consumer_goods"
    local ref_p = prices[ref_res] or 3800
    local lux_p = CTX.mul_bp(ref_p, cd.luxury_price_mult_bp or 15000)
    local cons_val = CTX.mul_div_round(lux_qty, lux_p, 1000)
    total_ctax_milli = total_ctax_milli + ((cons_val * rate_bp) // 10000)
  end

  return {
    demands = demands,
    total_ctax_milli = total_ctax_milli,
  }
end

-- 3. 国际与国内商品市场平滑出清与贸易门阀调节 (`clear_market_book`)
function M.clear_market_book(ctx)
  local mc = ms_cfg().market_book_clearing
  local lut_p = DATA.formulas.luts_1d.market_price_target_1d.params
  local lut_floor_bp = lut_p.floor_bp or 5000
  local lut_ceil_bp = lut_p.ceil_bp or 20000
  local floor_bp = ctx.floor_bp or DATA.rules.core_rules.trade_gate_floor_bp
  local ceil_bp = ctx.ceil_bp or DATA.rules.core_rules.trade_gate_ceil_bp
  local depth = mc.market_depth_milli or 40000
  local old_bp = mc.price_inertia_old_bp or 7500
  local tgt_bp = mc.price_inertia_target_bp or 2500
  local hard_min_bp = mc.hard_min_bp or 6500
  local hard_max_bp = mc.hard_max_bp or 18500

  local items = ctx.items or {}
  local out = {}
  local interventions_add = 0

  for i = 1, #items do
    local it = items[i]
    local base = it.base_price_milli or 2500
    local cur = it.cur_price_milli or base
    local sup = (it.supply_milli or 0) + depth
    local dem = (it.demand_milli or 0) + depth
    if sup < 1 then sup = 1 end

    local raw_ratio_bp = CTX.clamp((dem * 10000) // sup, 0, 40000)
    local ratio_bp = it.lut_ratio_bp
    if ratio_bp == nil then
      ratio_bp = CTX.clamp(raw_ratio_bp, lut_floor_bp, lut_ceil_bp)
    end
    local target = CTX.mul_bp(base, ratio_bp)
    local next_p = CTX.mul_bp(cur, old_bp) + CTX.mul_bp(target, tgt_bp)

    local floor_price = CTX.mul_bp(base, floor_bp)
    local ceil_price = CTX.mul_bp(base, ceil_bp)
    if next_p < floor_price then
      interventions_add = interventions_add + 1
      next_p = (next_p + floor_price) // (mc.valve_blend_div or 2)
    elseif next_p > ceil_price then
      interventions_add = interventions_add + 1
      next_p = (next_p + ceil_price) // (mc.valve_blend_div or 2)
    end

    local hard_min = CTX.mul_bp(base, hard_min_bp)
    local hard_max = CTX.mul_bp(base, hard_max_bp)
    next_p = CTX.clamp(next_p, hard_min, hard_max)

    out[i] = {
      resource = it.resource,
      next_price_milli = next_p,
    }
  end

  return {
    items = out,
    interventions_add = interventions_add,
  }
end

-- 4. 造船集团月度固定运维、折旧、研发抵扣上限、NOL、AMT、C_safe 安全垫与破产托管重整 (`compute_corp_monthly_filing`)
function M.compute_fixed_operating_costs(ctx)
  local cf = ms_cfg().corp_monthly_filing
  local yard_opex_cr = ctx.assembly_yards_opex_cr
  if yard_opex_cr == nil then
    local bays = math.max(1, ctx.shipyard_bays or 1)
    yard_opex_cr = bays * cf.fallback_bay_opex_cr
  end

  local workshops = ctx.workshops or {}
  local ws_opex_cr = 0
  for i = 1, #workshops do
    local w = workshops[i]
    local extra = math.max(0, (w.level or 1) - 1)
    local mode = w.mode or "flexible"
    if mode == "oem_outsource" then
      ws_opex_cr = ws_opex_cr + cf.oem_outsource_base_cr + extra * cf.oem_outsource_per_extra_lv_cr
    elseif mode == "flow_line" then
      ws_opex_cr = ws_opex_cr + cf.flow_line_base_cr + extra * cf.flow_line_per_extra_lv_cr
    else
      ws_opex_cr = ws_opex_cr + cf.flexible_base_cr + extra * cf.flexible_per_extra_lv_cr
    end
  end

  local plant_milli = (yard_opex_cr + ws_opex_cr) * 1000
  if ctx.standby == true then
    plant_milli = CTX.mul_bp(plant_milli, cf.standby_plant_mult_bp)
  end
  local rd_teams = ctx.rd_teams or 0
  local base_opex_milli = plant_milli + (rd_teams * cf.rd_team_monthly_opex_cr + cf.hq_base_opex_cr) * 1000
  local fixed_opex_milli = base_opex_milli
  if ctx.overtime_shift == true then
    fixed_opex_milli = CTX.mul_bp(base_opex_milli, cf.overtime_mult_bp)
  end

  return {
    plant_milli = plant_milli,
    base_opex_milli = base_opex_milli,
    monthly_fixed_opex_milli = fixed_opex_milli,
  }
end

function M.compute_corp_monthly_filing(ctx)
  local cf = ms_cfg().corp_monthly_filing
  local safety = DATA.ai.prm_and_pricing.corp_safety_floor
  local rd_cap_bp = ctx.rd_deduction_cap_bp or DATA.rules.core_rules.rd_deduction_cap_bp
  local amt_bp = ctx.amt_state_rev_bp or DATA.rules.core_rules.amt_state_rev_bp
  local charter_tax_bp = ctx.charter_tax_bp or 1800
  local state_tax_bp = ctx.state_tax_bp or charter_tax_bp
  local profit_share_bp = ctx.profit_share_bp or 2000

  local active_costs = M.compute_fixed_operating_costs({
    assembly_yards_opex_cr = ctx.assembly_yards_opex_cr,
    shipyard_bays = ctx.shipyard_bays,
    workshops = ctx.workshops,
    rd_teams = ctx.rd_teams,
    standby = false,
    overtime_shift = ctx.overtime_shift,
  })
  -- Financial charges and passive receipts do not require an active production shift.
  local standby = ctx.yard_idle == true and ctx.overtime_shift ~= true
      and (ctx.revenue_milli or 0) <= (ctx.passive_revenue_milli or 0)
      and (ctx.cogs_milli or 0) <= (ctx.passive_expenses_milli or 0)
  local raw_costs = active_costs
  if standby then
    raw_costs = M.compute_fixed_operating_costs({
      assembly_yards_opex_cr = ctx.assembly_yards_opex_cr,
      shipyard_bays = ctx.shipyard_bays,
      workshops = ctx.workshops,
      rd_teams = ctx.rd_teams,
      standby = true,
      overtime_shift = ctx.overtime_shift,
    })
  end

  local active_fixed = active_costs.monthly_fixed_opex_milli
  local prev_wages_payable = ctx.prev_wages_payable_milli or 0
  local arrears_cap = active_fixed * cf.idle_receivership_arrears_cap_mult
  local monthly_fixed_opex = raw_costs.monthly_fixed_opex_milli
  if standby and ctx.receivership == true and prev_wages_payable >= arrears_cap then
    monthly_fixed_opex = 0
  end

  local revenue = ctx.revenue_milli or 0
  local state_rev = ctx.state_rev_milli or 0
  local cogs = ctx.cogs_milli or 0
  local dep = ctx.depreciation_milli or 0
  local rd_pool = (ctx.rd_cur_milli or 0) + (ctx.rd_carryforward_milli or 0)
  local prev_loss = ctx.prev_loss_carryforward_milli or 0

  local gross_profit = revenue - cogs - monthly_fixed_opex - dep
  local rd_deducted = 0
  local next_rd_carry = rd_pool
  local taxable_profit = 0
  local next_loss_carry = prev_loss

  if gross_profit > 0 then
    local cap = (gross_profit * rd_cap_bp) // 10000
    rd_deducted = math.min(rd_pool, cap)
    next_rd_carry = rd_pool - rd_deducted
    local after_rd = math.max(0, gross_profit - rd_deducted)
    local nol_used = math.min(prev_loss, after_rd)
    taxable_profit = math.max(0, after_rd - nol_used)
    next_loss_carry = prev_loss - nol_used
  else
    next_loss_carry = prev_loss + (-gross_profit)
  end

  local eff_tax_bp = charter_tax_bp
  if revenue > 0 and state_rev > 0 then
    local state_share_bp = CTX.clamp((state_rev * 10000) // revenue, 0, 10000)
    eff_tax_bp = (state_tax_bp * state_share_bp + charter_tax_bp * (10000 - state_share_bp)) // 10000
  end

  local income_tax = (taxable_profit * eff_tax_bp) // 10000
  local amt_floor = (state_rev * amt_bp) // 10000
  local tax_due = math.max(income_tax, amt_floor)

  local net_profit = math.max(0, taxable_profit - tax_due)
  local div_this_month = (net_profit * profit_share_bp) // 10000

  local sci_budget = ctx.sci_budget_milli or 0
  local frontier_rd = math.min(ctx.frontier_rd_monthly_milli or 0, cf.frontier_rd_reserve_cap_milli)
  local rd_months = cf.rd_reserve_months or 4
  local rd_reserve = math.max(safety.min_rd_reserve_milli or 0, (sci_budget + frontier_rd) * rd_months)
  local fixed_months = math.max(0, safety.fixed_cost_months or 6)
  local c_safe = active_fixed * fixed_months
    + rd_reserve
    + (ctx.min_keel_bom_milli or 0)
    + (ctx.queued_prepaid_bom_milli or 0)

  return {
    plant_milli = raw_costs.plant_milli,
    base_opex_milli = raw_costs.base_opex_milli,
    active_fixed_milli = active_fixed,
    monthly_fixed_opex_milli = monthly_fixed_opex,
    gross_profit_milli = gross_profit,
    rd_deducted_milli = rd_deducted,
    next_rd_carry_milli = next_rd_carry,
    taxable_profit_milli = taxable_profit,
    next_loss_carry_milli = next_loss_carry,
    tax_due_milli = tax_due,
    net_profit_milli = net_profit,
    div_this_month_milli = div_this_month,
    c_safe_milli = c_safe,
    fixed_reserve_milli = active_fixed * fixed_months,
    rd_reserve_milli = rd_reserve,
    receivership_distress_months = cf.receivership_distress_months,
    recovery_cash_floor_milli = active_fixed * cf.receivership_recovery_opex_mult,
    filing_history_len = cf.filing_history_len,
  }
end

-- 5. 主权偿付能力、战时紧急迁都评分与覆灭政权难民储蓄划分 (`evaluate_sovereign_month`)
function M.evaluate_sovereign_month(ctx)
  local sp = ms_cfg().sovereign_and_partition
  local cur_insolvent = ctx.insolvent_months or 0
  local treas_milli = ctx.treasury_after_milli or 0
  local at_bond_cap = ctx.at_bond_cap == true
  local orderly_amortizing = ctx.orderly_amortizing == true
  local bond_default = ctx.bond_default == true
  local fiscal_deficit = ctx.fiscal_deficit == true

  local next_insolvent = cur_insolvent
  if treas_milli == 0 and (not orderly_amortizing) and (bond_default or (at_bond_cap and fiscal_deficit)) then
    next_insolvent = cur_insolvent + 1
  elseif treas_milli > 0 or ((not bond_default) and (not at_bond_cap)) or orderly_amortizing then
    next_insolvent = 0
  end

  -- 战时迁都候选星球评分：优先人口最大，人口相同按星球 ID 字典序逆向一致决胜
  local chosen_reloc_planet_id = ""
  if ctx.capital_falls_now == true then
    local cands = ctx.relocation_candidates or {}
    local best_pop = -1
    for i = 1, #cands do
      local c = cands[i]
      local score = (c.population or 0) * (sp.relocation_pop_score_weight or 1)
      if chosen_reloc_planet_id == "" or score > best_pop or (score == best_pop and c.planet_id < chosen_reloc_planet_id) then
        best_pop = score
        chosen_reloc_planet_id = c.planet_id
      end
    end
  end

  local trigger_bankruptcy = false
  local trigger_ai_restructure = false
  if ctx.capital_falls_now ~= true and next_insolvent >= sp.insolvency_defeat_months then
    if ctx.is_human_player == true or ctx.has_operational_world ~= true then
      trigger_bankruptcy = true
    else
      next_insolvent = 0
      trigger_ai_restructure = true
    end
  end

  return {
    next_insolvent_months = next_insolvent,
    relocation_planet_id = chosen_reloc_planet_id,
    trigger_bankruptcy_defeat = trigger_bankruptcy,
    trigger_ai_debt_restructure = trigger_ai_restructure,
    restructure_stability_penalty_bp = sp.ai_debt_restructure_stability_penalty_bp,
    restructure_stability_floor_bp = sp.ai_debt_restructure_stability_floor_bp,
  }
end

function M.compute_defeated_polity_partition(ctx)
  local sp = ms_cfg().sovereign_and_partition
  local min_w = sp.refugee_min_planet_weight or 1
  local hh_bal = math.max(0, ctx.hh_balance_milli or 0)
  local living = ctx.living_polities or {}
  local shares = {}
  if hh_bal <= 0 or #living == 0 then
    return { shares = shares }
  end

  local total_w = 0
  local weights = {}
  for i = 1, #living do
    local w = math.max(min_w, living[i].operational_planets or 0)
    weights[i] = w
    total_w = total_w + w
  end
  if total_w < 1 then total_w = 1 end

  local rem = hh_bal
  local out_idx = 1
  for i = 1, #living do
    local share = 0
    if i == #living then
      share = rem
    else
      share = (hh_bal * weights[i]) // total_w
    end
    local pay = math.min(share, rem)
    if pay > 0 then
      rem = rem - pay
      shares[out_idx] = {
        polity_id = living[i].polity_id,
        amount_milli = pay,
      }
      out_idx = out_idx + 1
    end
  end
  return { shares = shares }
end

-- 6. 企业估值公式 (`compute_firm_valuation`)
function M.compute_firm_valuation(ctx)
  local lv = ms_cfg().learning_and_valuation
  local cap_milli = ctx.capital_stock_milli or 0
  local cash_milli = ctx.cash_milli or 0
  local net_profit = ctx.last_net_profit_milli or 0
  local book = ((cap_milli * lv.valuation_book_capital_bp) // 10000) + cash_milli
  local earn = 0
  if net_profit > 0 then
    earn = net_profit * lv.valuation_profit_months_mult
  end
  local val = math.max(lv.min_valuation_milli, book + earn)
  return { valuation_milli = val }
end

-- 7. 行星人口自然增长、承载力与星际移民拉力分配 (`evaluate_polity_demographics_and_migration`)
function M.evaluate_polity_demographics_and_migration(ctx)
  local dm = ms_cfg().planet_construction_and_demographics
  local is_bootstrap = ctx.is_bootstrap == true
  local persons_per_pop = ctx.persons_per_pop or 10000
  local planets = ctx.planets or {}

  local out_planets = {}
  local best_pid = ""
  local best_pull = -1
  local worst_pid = ""
  local worst_pull = -1
  local worst_pop = 0

  for i = 1, #planets do
    local p = planets[i]
    local pop = p.population or 0
    local built_housing = p.built_district_housing_persons or 0
    local housing_cap = 0
    if built_housing > 0 then
      housing_cap = built_housing + dm.built_housing_base_persons
    else
      local pop_floor = math.max(dm.unbuilt_housing_min_persons, pop * persons_per_pop)
      housing_cap = pop_floor + (p.max_districts or 0) * dm.unbuilt_housing_per_max_district_persons
    end

    local pop_persons = pop * persons_per_pop
    local headroom = math.max(0, housing_cap - pop_persons)
    -- 自然增减统一由第一性原理存量-流量人口管道（court_and_policy.lua）唯一结算，此处严禁二次叠算！
    local pop_delta = 0
    local applied_delta = 0
    local happy = p.happiness_bp or 7200
    local city_tax_bp = p.city_tax_bp or 1000
    local infra_gain = (p.academy_lv or 0) * dm.academy_monthly_infra_gain_per_lv_bp
    if is_bootstrap then
      infra_gain = 0
    end

    local headroom_bonus = CTX.clamp(headroom // dm.pull_headroom_divisor, 0, dm.pull_headroom_max_bonus)
    local raw_pull = math.max(0, happy + headroom_bonus - city_tax_bp * dm.pull_city_tax_weight)
    local pull_score = (raw_pull * (p.dev_scale_bp or 10000)) // 10000

    out_planets[i] = {
      planet_id = p.planet_id,
      housing_cap = housing_cap,
      pop_delta = pop_delta,
      applied_pop_delta = applied_delta,
      infra_gain_bp = infra_gain,
      pull_score = pull_score,
    }

    if not is_bootstrap then
      if best_pid == "" or pull_score > best_pull or (pull_score == best_pull and p.planet_id < best_pid) then
        best_pid = p.planet_id
        best_pull = pull_score
      end
      if worst_pid == "" or pull_score < worst_pull or (pull_score == worst_pull and p.planet_id > worst_pid) then
        worst_pid = p.planet_id
        worst_pull = pull_score
        worst_pop = math.max(dm.min_planet_pop, pop + applied_delta)
      end
    end
  end

  local mig_src = ""
  local mig_dst = ""
  local migrants = 0
  if (not is_bootstrap) and #planets >= 2 and best_pid ~= worst_pid then
    if (best_pull - worst_pull) >= dm.migration_min_pull_diff and worst_pop > dm.migration_min_src_pop then
      migrants = CTX.clamp(
        worst_pop // dm.migration_src_pop_divisor,
        dm.migration_min_pops,
        dm.migration_max_pops
      )
      mig_src = worst_pid
      mig_dst = best_pid
    end
  end

  return {
    planets = out_planets,
    migration_src_planet_id = mig_src,
    migration_dst_planet_id = mig_dst,
    migrants_pop = migrants,
  }
end

-- 8. 企业分红留存与超额营运资金清扫规则 (`plan_polity_firm_dividends`)
function M.compute_single_firm_dividend(f, dc, has_comm_hull, max_comm_hull_milli)
  local cash = f.cash_milli or 0
  local debt = f.debt_milli or 0
  local wage = f.last_wage_milli or 0
  local inp = f.last_input_milli or 0
  local tax = f.last_tax_milli or 0
  local dep = f.last_deprec_milli or 0
  local net_p = f.last_net_profit_milli or 0
  local scale = f.installed_scale_milli or 1000
  local learn_bp = f.learning_bonus_bp or 0
  local is_leader = f.is_leader == true
  local is_escort = f.is_escort_saver == true
  local is_cap_pl = f.is_capital_planet == true

  local min_keep = math.max(dc.keep_min_cr * 1000, (wage * dc.keep_wage_mult_bp) // 10000) + debt
  local profit_div = 0
  if is_leader or is_escort then
    if net_p > dc.leader_min_profit_milli and cash > min_keep then
      profit_div = math.min((net_p * dc.leader_profit_div_bp) // 10000, cash - min_keep)
    end
  else
    if net_p > dc.regular_min_profit_milli and cash > min_keep then
      profit_div = math.min((net_p * dc.regular_profit_div_bp) // 10000, cash - min_keep)
    end
  end

  local full_cost = wage + inp + tax
  local op_cycle = ((full_cost * dc.op_cycle_cost_mult_bp) // 10000)
    + ((dep * dc.op_cycle_deprec_mult_bp) // 10000)
  if is_cap_pl and has_comm_hull then
    op_cycle = op_cycle + dc.commercial_hull_cap_planet_buffer_cr * 1000
  end

  local strat_floor = 0
  if is_leader then
    local sc_part = math.min(dc.leader_strat_scale_cap_cr * 1000, (scale * dc.leader_strat_scale_bp) // 10000)
    local lr_part = math.min(
      dc.leader_strat_learn_cap_cr * 1000,
      (learn_bp // dc.leader_strat_learn_step_bp) * dc.leader_strat_learn_per_step_milli
    )
    strat_floor = dc.leader_strat_base_cr * 1000 + sc_part + lr_part
  else
    local sc_part = math.min(dc.regular_strat_scale_cap_cr * 1000, (scale * dc.regular_strat_scale_bp) // 10000)
    strat_floor = dc.regular_strat_base_cr * 1000 + sc_part
  end

  if is_escort then
    local hull_need = math.max(max_comm_hull_milli, dc.escort_min_hull_price_cr * 1000)
    local escort_needed = hull_need + full_cost + dc.escort_extra_cushion_cr * 1000
    if escort_needed > strat_floor then
      strat_floor = escort_needed
    end
  end

  local prudent_cap = math.max(op_cycle, strat_floor) + debt
  local excess_div = 0
  if cash > prudent_cap then
    excess_div = ((cash - prudent_cap) * dc.excess_cash_sweep_bp) // 10000
  end

  local raw_div = math.min(math.max(profit_div, excess_div), math.max(0, cash - min_keep))
  return raw_div
end

function M.plan_polity_firm_dividends(ctx)
  local dc = ms_cfg().dividends_and_capex
  local has_comm_hull = ctx.has_listed_commercial_hull == true
  local max_comm_hull = ctx.max_commercial_hull_price_milli or 0
  local firms = ctx.firms or {}
  local out = {}
  for i = 1, #firms do
    out[i] = M.compute_single_firm_dividend(firms[i], dc, has_comm_hull, max_comm_hull)
  end
  return { raw_dividends_milli = out }
end

-- 9. Hume 国际收支机制双边互开市场残差溢出评估 (`evaluate_open_market_spillover_trade`)
function M.evaluate_open_market_spillover_trade(ctx)
  local om = ms_cfg().open_market_spillover
  local p_buyer = ctx.buyer_domestic_price_milli or 0
  local landed = ctx.landed_price_milli or 0
  local max_landed = (p_buyer * om.comparative_adv_max_ratio_bp) // 10000
  if landed <= 0 or landed >= max_landed then
    return { execute = false, take_qty_milli = 0 }
  end

  local firm_surplus = ctx.firm_surplus_milli or 0
  if firm_surplus < om.min_firm_surplus_milli then
    return { execute = false, take_qty_milli = 0 }
  end

  local cap_mult_bp = 10000
  if ctx.has_grand_exchange == true then
    cap_mult_bp = om.grand_exchange_cap_mult_bp
  end
  local max_qty = (((firm_surplus * om.max_export_share_of_surplus_bp) // 10000) * cap_mult_bp) // 10000
  local buyer_surplus = ctx.buyer_surplus_milli or 0
  local rem_budget = ctx.rem_import_budget_milli or 0
  local per_trade_cap = (buyer_surplus * om.per_trade_surplus_cap_bp) // 10000
  local avail_cash = math.min(rem_budget, per_trade_cap)
  local afford_qty = (avail_cash * 1000) // landed
  local take = math.min(max_qty, afford_qty)
  if take < om.min_trade_qty_milli then
    return { execute = false, take_qty_milli = 0 }
  end
  return {
    execute = true,
    take_qty_milli = take,
    avail_cash_milli = avail_cash,
  }
end

-- 10. 同行业横向专精并购买家/标的评分与工艺转移 (`evaluate_sector_ma`)
function M.evaluate_sector_ma(ctx)
  local ma = ms_cfg().ma_and_antitrust
  local lv = ms_cfg().learning_and_valuation
  local firms = ctx.firms or {}
  local leader_scale = 0
  for i = 1, #firms do
    local sc = firms[i].installed_scale_milli or 0
    if sc > leader_scale then
      leader_scale = sc
    end
  end

  local best_target = nil
  local best_buyer = nil

  for i = 1, #firms do
    local f = firms[i]
    local fid = f.firm_id
    local has_ctrl = f.has_controller == true
    local shielded = f.shielded == true
    local on_cd = f.on_cooldown == true
    local player_bp = f.player_corp_bp or 0
    local util_bp = f.last_utilization_bp or 0
    local scale = f.installed_scale_milli or 0
    local distress = f.distress_months or 0
    local loss_streak = f.loss_streak or 0

    local small_under_util = (util_bp < ma.ma_target_low_util_bp)
      and ((scale * ma.ma_target_max_leader_scale_den) <= (leader_scale * ma.ma_target_max_leader_scale_num))
    local min_dl = ma.ma_target_min_distress_or_loss
    if (distress >= min_dl or loss_streak >= min_dl or small_under_util)
      and (not shielded)
      and (not on_cd)
      and (not has_ctrl)
      and (player_bp < ma.controlling_stake_threshold_bp)
    then
      local urg = math.max(distress, loss_streak)
      if small_under_util and urg < 1 then
        urg = 1
      end
      local book = (((f.capital_stock_milli or 0) * lv.valuation_book_capital_bp) // 10000) + (f.balance_milli or 0)
      local earn = 0
      if (f.last_net_profit_milli or 0) > 0 then
        earn = f.last_net_profit_milli * lv.valuation_profit_months_mult
      end
      local val = math.max(lv.min_valuation_milli, book + earn)
      local buyout = math.max(ma.ma_min_buyout_cr * 1000, (val * ma.ma_buyout_valuation_bp) // 10000)

      if best_target == nil
        or urg > best_target.urgency
        or (urg == best_target.urgency and fid < best_target.firm_id)
      then
        best_target = {
          planet_id = f.planet_id,
          firm_id = fid,
          urgency = urg,
          buyout_milli = buyout,
          wage_milli = f.last_wage_milli or 0,
          player_corp_bp = player_bp,
          efficiency_bp = f.efficiency_bp or 10000,
          learning_bonus_bp = f.learning_bonus_bp or 0,
        }
      end
    end

    local net_profit = f.last_net_profit_milli or 0
    local net_bal = (f.balance_milli or 0) - (f.debt_milli or 0)
    if (not has_ctrl)
      and loss_streak == 0
      and net_profit > ma.ma_buyer_min_net_profit_milli
      and net_bal > ma.ma_buyer_min_net_cash_milli
    then
      local mastery = (f.efficiency_bp or 10000) + (f.learning_bonus_bp or 0)
      if best_buyer == nil
        or mastery > best_buyer.mastery
        or (mastery == best_buyer.mastery and net_bal > best_buyer.net_bal_milli)
        or (mastery == best_buyer.mastery and net_bal == best_buyer.net_bal_milli and fid < best_buyer.firm_id)
      then
        best_buyer = {
          planet_id = f.planet_id,
          firm_id = fid,
          mastery = mastery,
          net_bal_milli = net_bal,
          efficiency_bp = f.efficiency_bp or 10000,
          learning_bonus_bp = f.learning_bonus_bp or 0,
        }
      end
    end
  end

  if best_target == nil or best_buyer == nil or best_target.firm_id == best_buyer.firm_id then
    return { approved = false }
  end

  local working_cap = math.max(
    ma.ma_min_working_cap_cr * 1000,
    (best_target.wage_milli * ma.ma_working_cap_wage_mult_bp) // 10000
  )
  local total_need = best_target.buyout_milli + working_cap
  local keep_res = ma.ma_buyer_keep_reserve_cr * 1000
  if best_buyer.net_bal_milli < (total_need + keep_res) then
    return { approved = false }
  end

  local acquire_bp = math.min(ma.ma_target_acquire_bp, 10000 - best_target.player_corp_bp)
  if acquire_bp <= ma.controlling_stake_threshold_bp then
    return { approved = false }
  end

  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local cg_kpi = ctx.corp_gov_kpi_bp or 10000
  local trust_bp = ctx.stranger_trust_bp or 5000
  local ma_w = cpl.corp_gov_to_ma_transfer_bp or 3000
  local transfer_mult_bp = CTX.clamp(
    10000 + (((cg_kpi - 10000) + ((trust_bp - 5000) // 2)) * ma_w) // 10000,
    6500,
    14500
  )

  local transferred_learn_bp = 0
  local new_learn_bp = best_target.learning_bonus_bp
  if best_buyer.learning_bonus_bp > best_target.learning_bonus_bp then
    local base_tr = (best_buyer.learning_bonus_bp - best_target.learning_bonus_bp) // ma.ma_craft_learn_transfer_div
    transferred_learn_bp = math.min(best_buyer.learning_bonus_bp - best_target.learning_bonus_bp, CTX.mul_bp(base_tr, transfer_mult_bp))
    new_learn_bp = math.min(lv.max_total_learning_bp, best_target.learning_bonus_bp + transferred_learn_bp)
  end

  local new_eff_bp = best_target.efficiency_bp
  if best_buyer.efficiency_bp > best_target.efficiency_bp then
    local base_eff = (best_buyer.efficiency_bp - best_target.efficiency_bp) // ma.ma_eff_transfer_div
    local add_eff = math.min(best_buyer.efficiency_bp - best_target.efficiency_bp, CTX.mul_bp(base_eff, transfer_mult_bp))
    new_eff_bp = math.min(best_buyer.efficiency_bp, best_target.efficiency_bp + add_eff)
  end

  return {
    approved = true,
    buyer_planet_id = best_buyer.planet_id,
    buyer_firm_id = best_buyer.firm_id,
    target_planet_id = best_target.planet_id,
    target_firm_id = best_target.firm_id,
    acquire_bp = acquire_bp,
    buyout_price_milli = best_target.buyout_milli,
    working_cap_inject_milli = working_cap,
    transferred_learn_bp = transferred_learn_bp,
    new_target_learn_bp = new_learn_bp,
    new_target_eff_bp = new_eff_bp,
    cooldown_months = ma.takeover_cooldown_months,
  }
end

return M
