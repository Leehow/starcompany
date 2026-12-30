-- StarCompany V2 跳帮紧急处置、战俘赎金、逆向拆解与行星陆战征募月结规则脚本 (`scripts/v2/combat/boarding_and_ground.lua`)
-- 全部数值均从冻结 `DATA.combat.boarding_and_ground` 与 `DATA.combat.intel_and_mobilization` 读取，纯整数确定性运算。

local M = {}

-- 1. 跳帮防守方紧急战术动作参数 (`trigger_boarding_emergency`)
function M.evaluate_boarding_emergency(ctx)
  local em = DATA.combat.boarding_and_ground.emergency_actions
  local total_cells = ctx.total_cells or 1
  if total_cells < 1 then total_cells = 1 end
  local seized_cells = ctx.seized_cells or 0
  local hold_days = ctx.hold_objectives_days or 0
  local scuttle_eligible = (seized_cells * 100 >= total_cells * em.scuttle_seized_pct_threshold) or (hold_days >= 1)

  return {
    vent_max_cells = em.vent_max_cells,
    vent_supply_cost_bp = em.vent_supply_cost_bp,
    vent_disable_days = em.vent_disable_days,
    vent_cooldown_days = em.vent_cooldown_days,
    seal_core_duration_days = em.seal_core_duration_days,
    seal_core_cooldown_days = em.seal_core_cooldown_days,
    scuttle_seized_pct_threshold = em.scuttle_seized_pct_threshold,
    scuttle_fuse_days = em.scuttle_fuse_days,
    scuttle_eligible = scuttle_eligible,
  }
end

-- 2. 战俘建议赎金估值计算 (`compute_suggested_ransom_price`)
function M.evaluate_prisoner_ransom(ctx)
  local pr = DATA.combat.boarding_and_ground.prisoners_and_reverse_engineering
  local heads = ctx.prisoner_persons or 0
  if heads <= 0 then
    return { suggested_ransom_milli = 0 }
  end
  local raw = pr.ransom_base_milli + heads * pr.ransom_per_prisoner_milli
  if raw < pr.ransom_base_milli then
    raw = pr.ransom_base_milli
  end
  if raw > pr.ransom_cap_milli then
    raw = pr.ransom_cap_milli
  end
  return {
    suggested_ransom_milli = raw,
  }
end

-- 3. 外邦战利舰在港逆向工程收益计算 (`reverse_engineer_captured_ship`)
function M.evaluate_reverse_engineering(ctx)
  local pr = DATA.combat.boarding_and_ground.prisoners_and_reverse_engineering
  local tier = ctx.chassis_tier or "small"
  local hull_scale = ctx.hull_scale or "small"
  local base_work_cr = pr.re_work_small_cr
  local prec_gain_bp = pr.re_precision_small_bp

  if tier == "titan" then
    base_work_cr = pr.re_work_titan_cr
    prec_gain_bp = pr.re_precision_titan_bp
  elseif tier == "capital" then
    base_work_cr = pr.re_work_capital_cr
    prec_gain_bp = pr.re_precision_capital_bp
  elseif tier == "medium" then
    base_work_cr = pr.re_work_medium_cr
    prec_gain_bp = pr.re_precision_medium_bp
  end

  local proj_work_cr = pr.re_project_work_small_cr
  if hull_scale == "battleship" then
    proj_work_cr = pr.re_project_work_capital_cr
  elseif hull_scale == "cruiser_destroyer" then
    proj_work_cr = pr.re_project_work_medium_cr
  end

  local primary_work_milli = base_work_cr * 1000
  local secondary_work_milli = (primary_work_milli * pr.re_secondary_share_pct) // 100

  return {
    primary_work_milli = primary_work_milli,
    secondary_work_milli = secondary_work_milli,
    higher_gen_mult_bp = pr.re_higher_gen_mult_bp,
    precision_gain_bp = prec_gain_bp,
    precision_cap_bp = pr.re_precision_cap_bp,
    project_work_milli = proj_work_cr * 1000,
  }
end

-- 4. 行星地面兵种征募批次参数计算 (`recruit_ground_regiment`)
function M.evaluate_ground_recruitment(ctx)
  local gw = DATA.combat.boarding_and_ground.ground_warfare
  local is_paladin = ctx.is_gene_paladin == true
  local rigor = ctx.training_rigor or "standard"
  local r_cfg = gw.training_rigor[rigor] or gw.training_rigor.standard
  local mult_bp = r_cfg.time_and_cost_mult_bp

  local max_cmd = gw.max_batches_per_command or 5
  local batches = CTX.clamp(ctx.requested_batches or 1, 1, max_cmd)
  local max_concurrent = gw.standard_max_concurrent_batches
  local eff_batches = batches
  local quantum = ctx.person_quantum or 1000
  local draft_persons = eff_batches * quantum
  local output_heads = draft_persons

  if is_paladin then
    max_concurrent = gw.paladin_max_concurrent_batches
    eff_batches = 1
    draft_persons = quantum
    output_heads = gw.paladin_crucible_output_heads
  end

  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local mil_kpi = ctx.mil_org_kpi_bp or 10000
  local res_pool = math.max(0, ctx.mil_reserve_persons or 0)
  local res_cover_bp = (draft_persons > 0) and CTX.clamp((res_pool * 10000) // math.max(1, draft_persons), 0, 10000) or 0
  local res_disc_w = cpl.mil_reserve_draft_discount_bp or 3000
  local honor_disc = (ctx.has_mil_honor_citation == true) and 500 or 0
  local cost_soc_bp = CTX.clamp(10000 - ((res_cover_bp * res_disc_w) // 10000) - honor_disc, 6000, 12500)
  local days_soc_bp = CTX.clamp(10000 - ((res_cover_bp * res_disc_w) // 15000) - ((mil_kpi - 10000) // 4), 6000, 12500)
  if is_paladin and ctx.asc_bio_proclaimed == true then
    output_heads = (output_heads * 125) // 100
  end

  local base_cost_mcr = ctx.base_recruit_cost_mcr or 0
  local base_days = ctx.base_train_days or 30
  local total_cost_milli = CTX.mul_bp((base_cost_mcr * eff_batches * mult_bp + 5000) // 10000, cost_soc_bp)
  local raw_days = CTX.mul_bp((base_days * mult_bp + 5000) // 10000, days_soc_bp)
  local train_days = CTX.clamp(raw_days, gw.train_days_min or 1, gw.train_days_max or 900)

  return {
    max_concurrent_batches = max_concurrent,
    eff_batches = eff_batches,
    draft_persons = draft_persons,
    output_heads = output_heads,
    total_cost_milli = total_cost_milli,
    train_days = train_days,
  }
end

-- 5. 陆战部队月度军饷与基因禁卫药剂补给核定 (`settle_ground_warfare_month`)
function M.evaluate_ground_month_upkeep(ctx)
  local gw = DATA.combat.boarding_and_ground.ground_warfare
  local due_milli = ctx.due_milli or 0
  local avail_milli = ctx.treasury_balance_milli or 0
  local pay_milli = due_milli
  if avail_milli < pay_milli then
    pay_milli = avail_milli
  end
  if pay_milli < 0 then
    pay_milli = 0
  end
  local paladin_supplied = true
  if due_milli > 0 then
    paladin_supplied = (pay_milli * 10000 >= due_milli * gw.paladin_supply_paid_threshold_bp)
  end
  return {
    pay_milli = pay_milli,
    paladin_supplied = paladin_supplied,
  }
end

-- 6. 行星地表攻陷后战果分参数
function M.evaluate_planet_surface_captured(_ctx)
  local occ = DATA.combat.intel_and_mobilization.occupation
  return {
    war_score_delta_bp = occ.planet_surface_capture_war_score_bp,
  }
end

return M
