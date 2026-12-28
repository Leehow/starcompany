-- StarCompany V2 双层 SLA 维保动态凸权重裁减 (MEL)、Duane 可靠性增长、老舰磨合与月结损耗脚本
-- (`scripts/v2/shipbuilding/maintenance_and_trials.lua`)
-- 全部参数从 `DATA.shipbuilding.maintenance_and_reliability` 与 `DATA.shipbuilding.logistics_and_overhaul` 读取，
-- 纯整数确定性 (ZERO floats, ZERO `/`, ZERO `^`, ZERO `pairs`/`next`, ZERO mutable upvalues)，支持热重载与 Mod 覆盖。

local M = {}

local function base_weight_of(cat)
  local wmap = DATA.shipbuilding.maintenance_and_reliability.category_criticality_weights
  local v = wmap[cat]
  if v ~= nil then
    return v
  end
  return 100
end

local function dynamic_marginal_weight(cat, funding_bp)
  local r = DATA.shipbuilding.maintenance_and_reliability.convex_rationing
  local base_w = base_weight_of(cat)
  local f = CTX.clamp(funding_bp, 0, 10000)
  local d = 10000 - f
  local convex_mult_bp = 10000 + (d * d) // r.convex_overtake_divisor
  return (base_w * convex_mult_bp) // 10000
end

local function perf_from_funding(funding_bp)
  local r = DATA.shipbuilding.maintenance_and_reliability.convex_rationing
  local f = CTX.clamp(funding_bp, 0, 10000)
  local d = 10000 - f
  local lin = (d * r.perf_linear_bp) // 10000
  local quad = (d * d * r.perf_quad_bp) // 100000000
  return CTX.clamp(10000 - lin - quad, r.perf_floor_bp, 10000)
end

-- 1. 动态凸权重维保裁减分配算法 (`allocate_convex_maintenance_rationing`)
function M.allocate_convex_maintenance_rationing(ctx)
  local r = DATA.shipbuilding.maintenance_and_reliability.convex_rationing
  local step_bp = r.step_bp
  if step_bp < 50 then step_bp = 50 end
  local parts = ctx.parts or {}
  local n = #parts
  local funding = {}
  local billable = {}
  local full_fees = {}
  local full_sum = 0

  for i = 1, n do
    local p = parts[i]
    local fee = p.full_fee_milli or 0
    if p.billable == true and fee > 0 then
      billable[i] = true
      funding[i] = 10000
      full_fees[i] = fee
      full_sum = full_sum + fee
    else
      billable[i] = false
      funding[i] = 0
      full_fees[i] = 0
    end
  end

  local budget = ctx.target_budget_milli or 0
  if budget < 0 then budget = 0 end

  if full_sum > 0 and full_sum > budget then
    if budget == 0 then
      for i = 1, n do
        funding[i] = 0
      end
    else
      local max_iters = n * 22
      if max_iters < 1 then max_iters = 1 end
      for _ = 1, max_iters do
        local proj = 0
        for i = 1, n do
          if billable[i] then
            proj = proj + (full_fees[i] * funding[i]) // 10000
          end
        end
        if proj <= budget then
          break
        end
        local best_idx = 0
        local best_w = 0
        local best_id = ""
        for i = 1, n do
          if billable[i] and funding[i] > 0 then
            local p = parts[i]
            local w = dynamic_marginal_weight(p.category, funding[i])
            local pid = p.id or ""
            if best_idx == 0 or w < best_w or (w == best_w and pid < best_id) then
              best_idx = i
              best_w = w
              best_id = pid
            end
          end
        end
        if best_idx == 0 then
          break
        end
        local next_f = funding[best_idx] - step_bp
        if next_f < 0 then next_f = 0 end
        funding[best_idx] = next_f
      end
    end
  end

  local perfs = {}
  local w_num = 0
  local w_den = 0
  for i = 1, n do
    local p = parts[i]
    local perf = 10000
    if billable[i] then
      perf = perf_from_funding(funding[i])
      local qty = p.quantity or 1
      if qty < 1 then qty = 1 end
      local cw = base_weight_of(p.category) * qty
      w_num = w_num + cw * perf
      w_den = w_den + cw
    end
    perfs[i] = perf
  end

  local hull_perf = 10000
  if w_den > 0 then
    hull_perf = CTX.clamp(w_num // w_den, r.perf_floor_bp, 10000)
  end

  return {
    funding_bp = funding,
    effective_perf_bp = perfs,
    hull_deferred_maint_perf_bp = hull_perf,
  }
end

-- 1b. 基于实际到账出资率向量求解单件与整舰维保效能 (`evaluate_realized_maintenance_perf`)
function M.evaluate_realized_maintenance_perf(ctx)
  local r = DATA.shipbuilding.maintenance_and_reliability.convex_rationing
  local parts = ctx.parts or {}
  local n = #parts
  local perfs = {}
  local w_num = 0
  local w_den = 0

  for i = 1, n do
    local p = parts[i]
    local perf = 10000
    if p.billable == true then
      perf = perf_from_funding(p.funding_bp or 0)
      local qty = p.quantity or 1
      if qty < 1 then qty = 1 end
      local cw = base_weight_of(p.category) * qty
      w_num = w_num + cw * perf
      w_den = w_den + cw
    else
      perf = r.perf_floor_bp
    end
    perfs[i] = perf
  end

  local hull_perf = 10000
  if w_den > 0 then
    hull_perf = CTX.clamp(w_num // w_den, r.perf_floor_bp, 10000)
  end

  return {
    effective_perf_bp = perfs,
    hull_deferred_maint_perf_bp = hull_perf,
  }
end

-- 2. Duane / Crow-AMSAA 可靠性成熟曲线
function M.compute_duane_reliability(ctx)
  local cfg = DATA.shipbuilding.maintenance_and_reliability.duane_reliability
  local init = CTX.clamp(ctx.initial_rel_bp or 7000, cfg.min_init_bp, cfg.max_rel_bp)
  local target_in = ctx.target_mature_rel_bp or init
  if target_in < init then target_in = init end
  local target = CTX.clamp(target_in, cfg.min_target_bp, cfg.max_rel_bp)
  if target <= init then
    return { matured_rel_bp = init, maturity_bp = 10000 }
  end
  local spm = CTX.clamp(ctx.service_part_months or 0, 0, cfg.max_service_part_months)
  local e = (ctx.bench_cycles or 0) * cfg.bench_cycle_weight
    + (ctx.sea_trial_cycles or 0) * cfg.sea_trial_cycle_weight
    + (ctx.combat_cycles or 0) * cfg.combat_cycle_weight
    + spm * cfg.service_part_month_weight
  local maturity_bp = CTX.clamp(
    (CTX.isqrt(e * 100) * cfg.maturity_isqrt_scale) // cfg.maturity_isqrt_div,
    0,
    10000
  )
  local matured = init + ((target - init) * maturity_bp) // 10000
  return {
    matured_rel_bp = matured,
    maturity_bp = maturity_bp,
  }
end

-- 3. 可靠度 -> 月度维保费率倍率
function M.compute_reliability_upkeep_mult(ctx)
  local cfg = DATA.shipbuilding.maintenance_and_reliability.reliability_upkeep
  local rel = ctx.reliability_bp or 9000
  local wear = ctx.wear_bp or 0
  local eff_rel = CTX.clamp(rel - (wear // cfg.wear_penalty_div), cfg.eff_rel_min_bp, cfg.eff_rel_max_bp)
  local u = 10000 - eff_rel
  local mult = cfg.base_mult_bp
    + (u * cfg.linear_num) // cfg.linear_den
    + (u * u) // cfg.quad_div
  return {
    mult_bp = CTX.clamp(mult, cfg.min_mult_bp, cfg.max_mult_bp),
    eff_rel_bp = eff_rel,
  }
end

-- 4. 加权整舰可靠性与老舰磨合继承奖励 (`compute_weighted_hull_reliability`)
function M.compute_weighted_hull_reliability(ctx)
  local ms = DATA.shipbuilding.logistics_and_overhaul.maintenance_settlement
  local parts = ctx.parts or {}
  local num = 0
  local den = 0
  local wear_div = math.max(1, ms.wear_to_rel_penalty_div)

  for i = 1, #parts do
    local p = parts[i]
    if p.billable == true then
      local q = math.max(1, p.quantity or 1)
      local eff_rel = CTX.clamp(
        (p.reliability_bp or 8800) - ((p.wear_bp or 0) // wear_div),
        ms.part_rel_min_bp,
        ms.part_rel_max_bp
      )
      num = num + eff_rel * q
      den = den + q
    end
  end

  local raw_hull_rel = CTX.clamp(ctx.fallback_rel_bp or 8800, ms.hull_rel_min_bp, ms.hull_rel_max_bp)
  if den > 0 then
    raw_hull_rel = CTX.clamp(num // den, ms.part_rel_min_bp, ms.part_rel_max_bp)
  end

  return {
    weighted_rel_bp = raw_hull_rel,
    clamped_hull_rel_bp = CTX.clamp(raw_hull_rel, ms.hull_rel_min_bp, ms.hull_rel_max_bp),
  }
end

-- 5. 统一老船管线磨合可靠性加成 (`compute_veteran_shakedown_bonus`)
function M.compute_veteran_shakedown_bonus(ctx)
  local ms = DATA.shipbuilding.logistics_and_overhaul.maintenance_settlement
  local age_m = math.max(0, ctx.ship_age_months or 0)
  local mode = ctx.mode or "register"

  if mode == "surgical_refit" then
    local bonus = math.min(
      ms.surgical_refit_shakedown_cap_bp,
      age_m * ms.surgical_refit_shakedown_per_month_bp
    )
    return {
      part_bonus_bp = bonus,
      hull_bonus_bp = 0,
    }
  end

  local is_vet = (ctx.has_prev_record == true) or (age_m >= ms.veteran_min_age_months)
  if not is_vet then
    return {
      part_bonus_bp = 0,
      hull_bonus_bp = 0,
    }
  end
  local raw = math.min(ms.veteran_register_shakedown_cap_bp, age_m * ms.veteran_shakedown_per_month_bp)
  local p_div = math.max(1, ms.veteran_part_bonus_div)
  local h_div = math.max(1, ms.veteran_hull_bonus_div)
  return {
    part_bonus_bp = raw // p_div,
    hull_bonus_bp = raw // h_div,
  }
end

-- 6. 月度双层 SLA 账单上限、欠费磨损与长寿服役熟化步进 (`evaluate_monthly_hull_maintenance_step`)
function M.evaluate_monthly_hull_maintenance_step(ctx)
  local ms = DATA.shipbuilding.logistics_and_overhaul.maintenance_settlement
  local base_class_sla = ctx.base_class_sla_milli or 0
  local parts_base_sum = ctx.billable_parts_base_sum_milli or 0
  local parts_floor = (parts_base_sum * ms.hull_sla_floor_over_parts_bp) // 10000
  local base_hull_sla = math.max(base_class_sla, parts_floor)

  local avg_rel_mult = ctx.avg_rel_mult_bp or 10000
  if ctx.has_degraded_part == true then
    avg_rel_mult = (avg_rel_mult * ms.degraded_part_sla_surcharge_mult_bp) // 10000
  end
  local peace_scale = ctx.peacetime_scale_bp or 10000
  local sla_due = CTX.mul_bp(CTX.mul_bp(base_hull_sla, avg_rel_mult), peace_scale)

  return {
    base_hull_sla_milli = base_hull_sla,
    adjusted_rel_mult_bp = avg_rel_mult,
    sla_due_milli = sla_due,
    inhouse_part_service_rate_bp = ms.inhouse_part_service_rate_bp,
    unpaid_sla_wear_add_bp = ms.unpaid_sla_wear_add_bp,
    unpaid_sla_wear_cap_bp = ms.unpaid_sla_wear_cap_bp,
    paid_sla_active_wear_recovery_bp = ms.paid_sla_active_wear_recovery_bp,
  }
end

-- 7. 月度部件欠资磨损与整舰长年维保熟化演进 (`evaluate_post_payment_reliability_step`)
function M.evaluate_post_payment_reliability_step(ctx)
  local ms = DATA.shipbuilding.logistics_and_overhaul.maintenance_settlement
  local weighted_rel = ctx.weighted_rel_bp or 8800
  local cur_hull_rel = ctx.current_hull_rel_bp or weighted_rel
  local deferred_months = ctx.deferred_months or 0
  local hull_perf_bp = ctx.deferred_maint_perf_bp or 10000
  local ship_age = math.max(0, ctx.ship_age_months or 0)

  local next_hull_rel = weighted_rel
  if deferred_months == 0 and hull_perf_bp >= ms.hull_rel_maturation_min_perf_bp then
    local age_bonus = math.min(ms.veteran_hull_floor_max_age_bonus_bp, ship_age * ms.veteran_hull_floor_per_month_bp)
    local vet_floor = math.min(ms.hull_rel_max_bp, ms.veteran_hull_floor_base_bp + age_bonus)
    local lifted_floor = math.min(vet_floor, weighted_rel + ms.veteran_hull_max_lift_over_weighted_bp)
    local crept = cur_hull_rel + ms.hull_monthly_rel_creep_bp
    next_hull_rel = CTX.clamp(
      math.max(weighted_rel, math.max(crept, lifted_floor)),
      ms.hull_rel_min_bp,
      ms.hull_rel_max_bp
    )
  end

  return {
    next_hull_reliability_bp = next_hull_rel,
  }
end

return M
