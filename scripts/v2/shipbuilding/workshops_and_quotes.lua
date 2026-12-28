-- StarCompany V2 组件车间、总装船台、学习曲线、JIT 造船报价、备料截止期与公共船坞平滑公式
-- (`scripts/v2/shipbuilding/workshops_and_quotes.lua`)
-- 100% 纯整数确定性 (ZERO floats, ZERO `/`, ZERO `^`, ZERO `pairs`/`next`, ZERO mutable upvalues)。

local M = {}

local function idiv_trunc(a, b)
  if b == 0 then
    return 0
  end
  if b < 0 then
    a = -a
    b = -b
  end
  if a >= 0 then
    return a // b
  end
  return -((-a) // b)
end

-- 1. 组件车间扩建升级费用、折旧与专精流水线锁 SKU 上限
function M.compute_workshop_upgrade(ctx)
  local ws = DATA.shipbuilding.workshops_and_yards
  local cur_lvl = ctx.current_level or 1
  local max_lvl = ws.workshop_max_level
  if cur_lvl >= max_lvl then
    return {
      ok = false,
      max_level = max_lvl,
    }
  end
  local costs = ws.workshop_upgrade_costs_cr
  local cost_cr = costs[cur_lvl]
  if cost_cr == nil then
    cost_cr = costs[#costs] or 1250
  end
  local next_lvl = cur_lvl + 1
  local depr_m = ws.capex_depreciation_months
  if depr_m < 1 then
    depr_m = 1
  end
  local cost_milli = cost_cr * 1000
  return {
    ok = true,
    next_level = next_lvl,
    cost_cr = cost_cr,
    cost_milli = cost_milli,
    depreciation_months = depr_m,
    monthly_depreciation_milli = idiv_trunc(cost_milli, depr_m),
    sku_lock_cap = next_lvl * ws.workshop_sku_cap_per_level,
  }
end

-- 2. 原型首舰快装与小型舰批量学习曲线 (中型/巨型主力舰为单舰定制 0% 整舰量产折扣)
function M.compute_blueprint_maturity_profile(ctx)
  local ws = DATA.shipbuilding.workshops_and_yards
  local mq = ws.maturity_and_quote
  local proto_tested = ctx.prototype_tested == true
  local series_idx = ctx.series_index or 0
  if series_idx < 0 then
    series_idx = 0
  end
  if (not proto_tested) and series_idx == 0 then
    return {
      maturity_bp = 0,
      labor_mult_bp = ws.prototype_labor_mult_bp,
      reliability_bonus_bp = 0,
    }
  end
  local max_steps = mq.max_series_steps
  local n = series_idx
  if n > max_steps then
    n = max_steps
  end
  local mat_bp = n * mq.maturity_step_bp
  if mat_bp > 10000 then
    mat_bp = 10000
  end
  local rel_bonus = (mat_bp * ws.small_series_reliability_bonus_bp) // 10000
  if ctx.is_small_yard ~= true then
    return {
      maturity_bp = mat_bp,
      labor_mult_bp = 10000,
      reliability_bonus_bp = rel_bonus,
    }
  end
  local min_labor_bp = 10000 - ws.small_series_max_discount_bp
  local labor_mult = 10000 - n * ws.small_series_step_discount_bp
  if labor_mult < min_labor_bp then
    labor_mult = min_labor_bp
  end
  return {
    maturity_bp = mat_bp,
    labor_mult_bp = labor_mult,
    reliability_bonus_bp = rel_bonus,
  }
end

-- 3. 模块化蓝图工程物理参数汇总评估 (`evaluate_modular_blueprint_numbers`)
function M.evaluate_modular_blueprint_numbers(ctx)
  local ws = DATA.shipbuilding.workshops_and_yards
  local ev = ws.blueprint_spec_eval
  local hf_map = ws.hull_frame_constants
  local proc_map = ws.hull_processes

  local hull_key = ctx.hull_key or "corvette"
  local hf = hf_map[hull_key]
  if hf == nil then
    hf = hf_map["corvette"]
  end
  local proc_id = ctx.process_id or "proc_standard"
  local proc = proc_map[proc_id]
  if proc == nil then
    proc = proc_map["proc_standard"]
  end

  local dry_mass = CTX.mul_bp(hf.base_dry_mass, proc.mass_bp) + (ctx.add_dry_mass_milli or 0)
  local max_struct = hf.base_max_struct_mass + (ctx.add_struct_mass_milli or 0)
  local fuel_mass = hf.base_fuel_mass + (ctx.add_fuel_mass_milli or 0)
  local cargo_cap = ctx.cargo_cap_milli or 0
  local hp_milli = hf.base_hp + (ctx.add_hp_milli or 0)
  local armor_milli = hf.base_armor + (ctx.add_armor_milli or 0)

  local frame_labor = CTX.mul_bp(hf.base_labor, proc.labor_bp)
  if frame_labor < ev.min_frame_labor_hours then
    frame_labor = ev.min_frame_labor_hours
  end
  local total_labor = frame_labor + (ctx.add_part_labor_hours or 0)

  local heat_diss = CTX.mul_bp(ev.base_heat_diss_milli, hf.slot_scale_bp) + (ctx.add_heat_diss_milli or 0)
  if ctx.has_cryo_reclaim == true then
    heat_diss = CTX.mul_bp(heat_diss, ev.cryo_reclaim_heat_diss_mult_bp)
  end

  local base_power_draw = ev.base_power_draw_milli + (ctx.add_base_power_draw_milli or 0)
  local weapon_power_draw = ctx.weapon_power_draw_milli or 0
  local base_heat_gen = ev.base_heat_gen_milli + (ctx.add_base_heat_gen_milli or 0)
  local weapon_heat_gen = ctx.weapon_heat_gen_milli or 0
  local power_gen = ctx.power_gen_milli or 0

  local wet_mass = dry_mass + fuel_mass + idiv_trunc(cargo_cap, ev.wet_mass_cargo_divisor)
  local power_draw = base_power_draw + weapon_power_draw
  local heat_gen = base_heat_gen + weapon_heat_gen

  local power_duty_bp = 10000
  if weapon_power_draw > 0 then
    local spare_p = power_gen - base_power_draw
    if spare_p < 0 then
      spare_p = 0
    end
    power_duty_bp = CTX.clamp(
      CTX.mul_div_round(spare_p, 10000, weapon_power_draw),
      ev.min_sustained_duty_bp,
      10000
    )
  end

  local heat_duty_bp = 10000
  if weapon_heat_gen > 0 then
    local spare_h = heat_diss - base_heat_gen
    if spare_h < 0 then
      spare_h = 0
    end
    heat_duty_bp = CTX.clamp(
      CTX.mul_div_round(spare_h, 10000, weapon_heat_gen),
      ev.min_sustained_duty_bp,
      10000
    )
  end

  local sustained_duty_bp = math.min(power_duty_bp, heat_duty_bp)
  local burst_rounds = 0
  if ctx.has_burst_cap == true then
    burst_rounds = ev.burst_cap_rounds
  end

  local accel_milli = ev.fallback_accel_milli
  if wet_mass > 0 then
    accel_milli = CTX.clamp(
      CTX.mul_div_round(ctx.total_thrust_milli or 0, 1000, wet_mass),
      ev.min_accel_milli,
      ev.max_accel_milli
    )
  end

  local accel_evasion = CTX.clamp(
    idiv_trunc(accel_milli - ev.accel_evasion_ref_milli, ev.accel_evasion_div),
    ev.accel_evasion_min_bp,
    ev.accel_evasion_max_bp
  )
  local evasion_bp = CTX.clamp(
    hf.base_evasion_bp + accel_evasion + (ctx.evasion_mod_bp or 0),
    0,
    ev.evasion_max_bp
  )
  local ew_resist_bp = CTX.clamp(
    ev.base_ew_resist_bp + (ctx.add_ew_resist_bp or 0),
    0,
    ev.ew_resist_max_bp
  )

  local rel_cnt = ctx.rel_cnt or 0
  local avg_comp_rel = ev.fallback_comp_rel_bp
  if rel_cnt > 0 then
    avg_comp_rel = idiv_trunc(ctx.rel_sum or 0, rel_cnt)
  end
  local weld_bonus = 0
  if ctx.has_weld_qa == true then
    weld_bonus = ev.weld_qa_rel_bonus_bp
  end
  local reliability_bp = CTX.clamp(
    avg_comp_rel + proc.rel_delta_bp + weld_bonus,
    ev.rel_min_bp,
    ev.rel_max_bp
  )

  local crew_red = math.min(ctx.crew_red_bp or 0, ev.crew_reduction_cap_bp)
  local raw_crew = CTX.mul_bp(ctx.base_crew_nominal or 1000, 10000 - crew_red)
  local q = ev.crew_quantum
  local crew_chunks = (raw_crew + (q // 2)) // q
  if crew_chunks < 1 then
    crew_chunks = 1
  end
  local crew_nominal = crew_chunks * q
  local crew_min = (crew_nominal + ev.crew_min_divisor - 1) // ev.crew_min_divisor

  local supply_save = math.min(ctx.supply_save_bp or 0, ev.supply_save_cap_bp)
  local raw_supply = (ctx.command_size or 1) * ev.supply_per_cmd_size_milli
    + idiv_trunc(power_draw, ev.supply_power_draw_div)
  local supply_per_day_milli = math.max(
    ev.min_supply_per_day_milli,
    CTX.mul_bp(raw_supply, 10000 - supply_save)
  )

  local bom_cost_raw = 0
  local ref_prices = ev.bom_ref_prices
  local def_price = ref_prices["default"] or 3
  local bom_tbl = ctx.material_bom_milli or {}
  for res, q_milli in spairs(bom_tbl) do
    local rp = ref_prices[res]
    if rp == nil then
      rp = def_price
    end
    bom_cost_raw = bom_cost_raw + q_milli * rp
  end
  local estimated_cost_milli = bom_cost_raw + total_labor * ev.labor_hour_cost_raw

  local min_fp = ev.civilian_min_firepower_milli
  if ctx.is_warship == true then
    min_fp = ev.warship_min_firepower_milli
  end
  local firepower_milli = math.max(min_fp, ctx.raw_firepower_milli or 0)
  local pen_milli = math.max(ev.base_penetration_floor_milli, ctx.max_comp_penetration_milli or 0)

  return {
    dry_mass_milli = dry_mass,
    wet_mass_milli = wet_mass,
    max_structural_mass_milli = max_struct,
    fuel_mass_milli = fuel_mass,
    hp_milli = hp_milli,
    armor_milli = armor_milli,
    firepower_milli = firepower_milli,
    penetration_milli = pen_milli,
    base_power_draw_milli = base_power_draw,
    power_draw_milli = power_draw,
    base_heat_gen_milli = base_heat_gen,
    heat_gen_milli = heat_gen,
    heat_diss_milli = heat_diss,
    sustained_duty_bp = sustained_duty_bp,
    burst_rounds = burst_rounds,
    accel_milli = accel_milli,
    evasion_bp = evasion_bp,
    ew_resist_bp = ew_resist_bp,
    reliability_bp = reliability_bp,
    crew_nominal = crew_nominal,
    crew_min = crew_min,
    supply_per_day_milli = supply_per_day_milli,
    labor_hours = total_labor,
    estimated_cost_milli = estimated_cost_milli,
  }
end

-- 4. 实时核价产线加价/折扣、瓶颈车间等待天数与总装工期评估 (`evaluate_ship_quote_terms`)
function M.evaluate_ship_quote_terms(ctx)
  local ws = DATA.shipbuilding.workshops_and_yards
  local mq = ws.maturity_and_quote
  local is_small = ctx.is_small_yard == true
  local built_count = ctx.built_count or 0
  if built_count < 0 then
    built_count = 0
  end
  local capped_built = math.min(built_count, mq.max_series_steps)
  local series_surcharge_mult_bp = 10000
  if is_small then
    series_surcharge_mult_bp = 10000 - capped_built * mq.small_series_surcharge_step_bp
  end

  local min_ref_milli = mq.component_min_ref_value_cr * 1000
  local comps = ctx.components or {}
  local out_lines = {}
  local new_shop_labor = {}
  local total_oem_surcharge_milli = 0
  local total_labor_saved = 0
  local process_match_hits = 0

  for i = 1, #comps do
    local c = comps[i]
    if c.proc_matches == true then
      process_match_hits = process_match_hits + 1
    end
    local unit_ref = c.comp_ref_val_milli or 0
    if unit_ref < min_ref_milli then
      unit_ref = min_ref_milli
    end

    local mode = c.mode or "flexible_job_shop"
    local source_kind = "inhouse_flexible_line"
    local surcharge_bp = ws.flexible_job_shop_markup_bp - 10000
    local labor_save_bp = 10000 - ws.flexible_job_shop_labor_mult_bp
    local mat_disc_bp = 0
    local shop_labor_bp = ws.flexible_job_shop_labor_mult_bp
    local uses_queue = true

    if mode == "dedicated_flow_line" and c.locked_here == true and c.retool_active ~= true then
      source_kind = "inhouse_dedicated_line"
      surcharge_bp = 0
      labor_save_bp = 10000 - ws.flow_line_labor_mult_bp
      mat_disc_bp = 10000 - ws.flow_line_material_mult_bp
      shop_labor_bp = ws.flow_line_labor_mult_bp
      uses_queue = true
    elseif mode == "oem_outsource" and c.is_baseline_gen0 == true then
      source_kind = "external_oem"
      surcharge_bp = ws.oem_outsource_markup_bp - 10000
      labor_save_bp = 0
      mat_disc_bp = 0
      shop_labor_bp = 0
      uses_queue = false
    elseif mode == "oem_outsource" and c.is_baseline_gen0 ~= true then
      source_kind = "artisan_prototype_batch"
      surcharge_bp = ws.oem_proprietary_markup_bp - 10000
      labor_save_bp = 0
      mat_disc_bp = 0
      shop_labor_bp = ws.oem_proprietary_labor_mult_bp
      uses_queue = true
    end

    local qty = c.quantity or 1
    if qty < 1 then
      qty = 1
    end
    local unit_surcharge = CTX.mul_bp(CTX.mul_bp(unit_ref, surcharge_bp), series_surcharge_mult_bp)
    local subtotal_surcharge = unit_surcharge * qty
    total_oem_surcharge_milli = total_oem_surcharge_milli + subtotal_surcharge

    local raw_comp_labor = (c.unit_labor_hours or 0) * qty
    local labor_saved = (raw_comp_labor * labor_save_bp) // 10000
    total_labor_saved = total_labor_saved + labor_saved

    local shop_labor = 0
    if uses_queue then
      shop_labor = (raw_comp_labor * shop_labor_bp) // 10000
      if shop_labor < mq.min_component_shop_labor_hours then
        shop_labor = mq.min_component_shop_labor_hours
      end
      local sid = c.workshop_id or ""
      new_shop_labor[sid] = (new_shop_labor[sid] or 0) + shop_labor
    end

    out_lines[i] = {
      source_kind = source_kind,
      unit_surcharge_milli = unit_surcharge,
      subtotal_surcharge_milli = subtotal_surcharge,
      labor_saved_hours = labor_saved,
      workshop_labor_hours = shop_labor,
      mat_disc_bp = mat_disc_bp,
    }
  end

  local backlogs = ctx.shop_backlogs or {}
  local dailies = ctx.shop_daily_labors or {}
  local shop_waits = {}
  local workshop_wait_days = 0
  local bottleneck_workshop_id = ""

  for shop_id, add_labor in spairs(new_shop_labor) do
    local existing_q = backlogs[shop_id] or 0
    local daily = dailies[shop_id] or ws.fallback_workshop_daily_labor
    if daily < 1 then
      daily = 1
    end
    local wait_d = (existing_q + add_labor + daily - 1) // daily
    shop_waits[shop_id] = wait_d
    if wait_d > workshop_wait_days then
      workshop_wait_days = wait_d
      bottleneck_workshop_id = shop_id
    end
  end

  local process_match_bonus = process_match_hits >= mq.process_match_min_hits
  local proc_bonus_bp = 10000
  if process_match_bonus then
    proc_bonus_bp = ws.process_match_labor_mult_bp
  end
  local jig_bp = 10000
  if ctx.has_quick_jig == true then
    jig_bp = ws.quick_jig_labor_mult_bp
  end
  local doc_bp = 10000
  if ctx.is_defense_prime_contract == true then
    doc_bp = ws.defense_prime_labor_mult_bp
  end

  local time_scale_bp = CTX.clamp(
    ctx.ship_build_time_scale_bp or 10000,
    mq.time_scale_min_bp,
    mq.time_scale_max_bp
  )
  local scaled_bp_labor = math.max(
    mq.min_scaled_bp_labor_hours,
    CTX.mul_bp(ctx.bp_labor_hours or 40, time_scale_bp)
  )
  local max_saved = scaled_bp_labor // mq.max_labor_saved_divisor
  local capped_saved = math.min(total_labor_saved, max_saved)
  local net_base_labor = math.max(mq.min_scaled_bp_labor_hours, scaled_bp_labor - capped_saved)

  local step1 = CTX.mul_bp(net_base_labor, ctx.series_learning_bp or 10000)
  local mult_triple = proc_bonus_bp * jig_bp * doc_bp
  local effective_labor_hours = math.max(
    mq.min_effective_labor_hours,
    CTX.mul_div_round(step1, mult_triple, 1000000000000)
  )

  local yard_daily = math.max(1, ctx.yard_daily_labor or 1)
  local assembly_days = math.max(
    mq.min_assembly_days,
    (effective_labor_hours + yard_daily - 1) // yard_daily
  )

  return {
    lines = out_lines,
    shop_waits = shop_waits,
    workshop_wait_days = workshop_wait_days,
    bottleneck_workshop_id = bottleneck_workshop_id,
    components_oem_surcharge_milli = total_oem_surcharge_milli,
    process_match_bonus = process_match_bonus,
    effective_labor_hours = effective_labor_hours,
    assembly_days = assembly_days,
    estimated_build_days = workshop_wait_days + assembly_days,
  }
end

-- 5. 备料截止期公式 (`compute_staging_deadline_day`)
function M.compute_staging_deadline_day(ctx)
  local ss = DATA.shipbuilding.workshops_and_yards.staging_and_salvage
  local now_day = ctx.now_day or 0
  local days_per_month = ctx.days_per_month or 30
  local base = now_day + ss.default_staging_months * days_per_month
  if ctx.has_contract ~= true then
    return { staging_deadline_day = base }
  end
  local ctr_deadline = ctx.contract_deadline_day or 0
  if ctr_deadline <= now_day then
    return { staging_deadline_day = base }
  end
  local est_build = ctx.estimated_build_days or 0
  local safe_stage = ctr_deadline - est_build
  if safe_stage < 0 then
    safe_stage = 0
  end
  if ctr_deadline > base then
    return { staging_deadline_day = math.max(base, safe_stage) }
  end
  local tight_floor = now_day + ss.tight_staging_min_months * days_per_month + ss.tight_staging_extra_days
  local clamped = math.min(ctr_deadline, math.max(safe_stage, tight_floor))
  return { staging_deadline_day = clamped }
end

-- 6. 公共国家船坞多月工单月度物料需求平滑公式 (`compute_public_yard_lot_demand`)
function M.compute_public_yard_lot_demand(ctx)
  local months = ctx.months or 1
  if months < 1 then
    months = 1
  end
  local cash = ctx.cash_milli or 0
  local total_val = ctx.total_missing_value_milli or 1
  if total_val < 1 then
    total_val = 1
  end
  local capped_cash = math.min(cash, total_val)
  local val = ctx.line_value_milli or 0
  local qty = ctx.line_qty_milli or 0

  local share_milli = 0
  if capped_cash > 0 and val > 0 then
    share_milli = ((val // total_val) * capped_cash) + (((val % total_val) * capped_cash) // total_val)
  end
  return {
    demand_qty_milli = qty // months,
    demand_value_milli = share_milli,
    stage_request_qty_milli = (qty + months - 1) // months,
  }
end

return M
