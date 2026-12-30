-- StarCompany V2 10 大跨国部件商、星际专利生态、民间创新气候/VC 与地方诸侯船厂纯整数规则 (`scripts/v2/science/vendors_and_regional.lua`)
-- 铁律：100% 纯整数运算，零隐藏宇宙真值读取，严禁浮点、`/`、`^`、`pairs`/`next` 及可变 Upvalue (`OP_SETUPVAL == 0`)。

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

local function mul_bp_floor(raw, bp)
  return mul_div_trunc(raw, bp, 10000)
end

local function classify_gen_from_thresholds(fom_bp, th)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local g = 1
  for i = 1, #th do
    if fom_bp >= th[i] then
      g = g + 1
    else
      break
    end
  end
  return math.min(pe.max_tech_gen, g)
end

local function resolve_thresholds_5(ctx_th)
  if ctx_th and #ctx_th >= 5 then
    return { ctx_th[1], ctx_th[2], ctx_th[3], ctx_th[4], ctx_th[5] }
  end
  local rds = DATA.shipbuilding.shipbuilding_formulas.rd_specialization.fom_gen_thresholds_bp
  if #rds >= 6 then
    return { rds[2], rds[3], rds[4], rds[5], rds[6] }
  end
  return { 10600, 11300, 12050, 12750, 13400 }
end

local function compute_cosmos_fom_bp(yield_bp, instability_bp, heat_mod_bp, mass_saving_bp)
  local instab = CTX.clamp(instability_bp or 0, 0, 10000)
  local heat = heat_mod_bp or 10000
  local mass_sav = mass_saving_bp or 10000

  local instab_pen = 0
  if instab <= 1800 then
    instab_pen = instab // 12
  else
    instab_pen = 150 + (instab - 1800) // 2
  end

  local heat_pen = 0
  if heat > 12500 then
    heat_pen = (heat - 12500) // 5
  elseif heat < 9500 then
    heat_pen = -((9500 - heat) // 10)
  end

  local mass_bonus = CTX.clamp(trunc_div(mass_sav - 10000, 4), -300, 450)
  local eff = (yield_bp or 10000) - instab_pen - heat_pen + mass_bonus
  if eff <= 10000 then
    return CTX.clamp(eff, 7000, 10000)
  end

  local excess = eff - 10000
  local raw_fom = 10000 + CTX.mul_div_round(excess, 92, 100)
  local knee = 12800
  local headroom = 650
  if raw_fom <= knee then
    return raw_fom
  end
  local ov = raw_fom - knee
  local sat = knee + CTX.mul_div_round(ov, headroom, ov + headroom)
  return CTX.clamp(sat, 10000, 13450)
end

local function compute_achievable_ceiling_core(focus_share_bp, monthly_budget_milli, empirical_samples, gen_cap_in, spec_cap_in, focus_lut_bp)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local rcfg = DATA.shipbuilding.shipbuilding_formulas.rd_specialization
  if (monthly_budget_milli or 0) <= 0 or (focus_share_bp or 0) <= 0 then
    return 10000
  end
  local gen_cap = CTX.clamp(gen_cap_in or 11450, 10800, 12800)
  local spec_cap = math.min(14800, math.max(gen_cap + 500, spec_cap_in or 13400))

  local budget_cr = CTX.clamp((monthly_budget_milli or 0) // 1000, 1, 3000)
  local invest_bp = math.min(
    pe.ceiling_invest_cap_bp,
    (CTX.isqrt(budget_cr * 100) * pe.ceiling_invest_sqrt_num) // pe.ceiling_invest_sqrt_den
  )

  local s = CTX.clamp(focus_share_bp or 0, 0, 10000)
  local focus_bp = focus_lut_bp
  if not focus_bp then
    local lin = CTX.mul_div_round(s, rcfg.focus_linear_gain_bp, 10000)
    local s2 = CTX.mul_div_round(s, s, 10000)
    local quad = CTX.mul_div_round(s2, rcfg.focus_quad_gain_bp, 10000)
    focus_bp = CTX.clamp(lin + quad, 0, 4000)
  end

  local sample_bp = math.min(
    pe.ceiling_sample_cap_bp,
    (CTX.isqrt(math.max(0, empirical_samples or 0) * 100) * pe.ceiling_sample_sqrt_num) // pe.ceiling_sample_sqrt_den
  )

  local focus_env = gen_cap
  if s > pe.ceiling_generalist_knee_bp then
    local span_s = math.min(pe.ceiling_specialist_span_bp, s - pe.ceiling_generalist_knee_bp)
    focus_env = gen_cap + mul_div_trunc(spec_cap - gen_cap, span_s, pe.ceiling_specialist_span_bp)
  end

  local raw_ceil = 10000 + invest_bp + focus_bp + sample_bp
  return CTX.clamp(math.min(raw_ceil, focus_env), 10000, spec_cap)
end

local function advance_fom_core(cur_fom_bp, ceiling_bp, monthly_budget_milli, focus_share_bp, damping_bp)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local cur = math.max(10000, cur_fom_bp or 10000)
  local ceil_v = ceiling_bp or 10000
  local budget = monthly_budget_milli or 0
  if budget <= 0 or cur >= ceil_v then
    return cur
  end

  local gap = ceil_v - cur
  local b_scaled = math.max(0, budget) // 10
  local s = CTX.clamp(focus_share_bp or 0, 0, 10000)
  local focus_factor = pe.advance_focus_base_bp + (s * pe.advance_focus_gain_bp) // 10000
  local vel_base = (CTX.isqrt(b_scaled) * pe.advance_vel_mult * focus_factor) // 100000
  local gap_pull = mul_div_trunc(vel_base, gap + pe.advance_gap_num_add, gap + pe.advance_gap_den_add)

  local h = math.max(0, cur - 10000)
  local alt_drag_milli = 1000 + (h * h) // pe.advance_alt_drag_div
  local after_drag = mul_div_trunc(gap_pull, 1000, alt_drag_milli)
  local eff_damp = CTX.clamp(damping_bp or 10000, 2000, 17500)
  local damped = mul_div_trunc(after_drag, eff_damp, 10000)
  local step = math.min(ceil_v - cur, math.max(pe.advance_min_step_bp, damped))
  return cur + step
end

-- 1. 付费科研探针实测 FoM 统一映射与代际推进（彻底消除 `patent_ecosystem.rs` 对 `cosmos/eval.lua` 的重复硬编码！）
function M.compute_probe_observed_fom_bp(ctx)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local th = resolve_thresholds_5(ctx.thresholds)
  local discovered_fom_bp = compute_cosmos_fom_bp(
    ctx.measured_y_bp or 10000,
    ctx.measured_instability_bp or 0,
    ctx.measured_heat_bp or 10000,
    10000
  )

  local fail = ctx.failure_code or 0
  local samples_add = 1
  if fail == 0 then
    samples_add = 2
  end

  local cur_fom = ctx.cur_fom_bp or 10000
  local cur_gen = ctx.cur_own_gen or 1
  local gen_cap = ctx.gen_cap_bp or 11450
  local spec_cap = ctx.spec_cap_bp or 13400

  local next_fom = cur_fom
  local fom_improved = false
  local promoted = false
  local new_gen = cur_gen

  if fail == 0 and discovered_fom_bp > cur_fom then
    -- Continuous resource dilution across active frontier count (eliminates hard `<= 2` cliff):
    -- Concentrating on 1-2 frontiers keeps full specialist depth; spreading across 3..7 smoothly dilutes ceiling!
    local focus_ceiling = gen_cap
    if ctx.is_active then
      local n_act = math.max(1, ctx.active_count or 1)
      local dilution_bp = math.min(10000, 20000 // n_act)
      local smooth_cap = gen_cap + (((spec_cap - gen_cap) * dilution_bp) // 10000)
      focus_ceiling = math.max(smooth_cap, ctx.achievable_ceiling_bp or gen_cap)
    end
    local target_fom = math.min(spec_cap, math.min(discovered_fom_bp, focus_ceiling))
    if target_fom > cur_fom then
      local delta = math.max(pe.probe_fom_min_step_bp, ((target_fom - cur_fom) * pe.probe_fom_step_pct) // 100)
      next_fom = math.min(target_fom, cur_fom + delta)
      fom_improved = true
      local cand_gen = classify_gen_from_thresholds(next_fom, th)
      if cand_gen > cur_gen then
        new_gen = cand_gen
        promoted = true
      end
    end
  end

  return {
    discovered_fom_bp = discovered_fom_bp,
    samples_add = samples_add,
    next_fom_bp = next_fom,
    fom_improved = fom_improved,
    promoted = promoted,
    new_gen = new_gen,
  }
end

-- 2. 组织专注度天花板包络与高海拔二次阻尼推进 (`compute_domain_achievable_ceiling_bp` + `advance_fom_toward_ceiling_bp`)
function M.compute_achievable_ceiling_and_advance(ctx)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local th = resolve_thresholds_5(ctx.thresholds)
  local spec_cap = ctx.specialist_cap_bp or 13400
  local ceil_bp = compute_achievable_ceiling_core(
    ctx.focus_share_bp or 0,
    ctx.monthly_budget_milli or 0,
    ctx.empirical_samples or 0,
    ctx.generalist_cap_bp or 11450,
    spec_cap,
    ctx.focus_lut_bp
  )
  local eff_ceil = ctx.ceiling_override_bp or ceil_bp
  if ctx.has_empirical_probes then
    local emp_fom = 10000 + (math.max(0, (ctx.best_ok_y_bp or 10000) - 10000) * pe.empirical_fom_yield_pct) // 100
    local conv_floor = ctx.conventional_floor_bp or (th[2] + pe.corp_empirical_floor_offset_bp)
    local emp_cap = CTX.clamp(math.max(emp_fom, conv_floor), 10000, spec_cap)
    eff_ceil = math.min(eff_ceil, emp_cap)
  elseif ctx.empirical_phys_cap_bp then
    eff_ceil = math.min(ceil_bp, ctx.empirical_phys_cap_bp)
  end
  local spent = math.max(0, ctx.advance_budget_milli or ctx.monthly_budget_milli or 0)
  local next_fom = advance_fom_core(
    ctx.cur_fom_bp or 10000,
    eff_ceil,
    spent,
    ctx.focus_share_bp or 0,
    ctx.damping_bp or 10000
  )
  local cert_gen = classify_gen_from_thresholds(next_fom, th)

  local vel = CTX.clamp(CTX.isqrt(spent), pe.trunk_vel_min, pe.trunk_vel_max)
  local law_cap = math.min(10000, pe.trunk_law_base_cap_bp + math.max(0, ctx.law_test_count or 0) * pe.trunk_per_test_cap_bp)
  local cur_law = ctx.cur_law_fit_bp or 3000
  local next_law = cur_law
  if cur_law < law_cap then
    next_law = math.min(law_cap, cur_law + vel)
  elseif cur_law < 10000 then
    next_law = math.min(10000, cur_law + math.max(pe.trunk_post_cap_min, vel // pe.trunk_post_cap_div))
  end

  local mat_cap = math.min(10000, pe.trunk_mat_base_cap_bp + math.max(0, ctx.mat_test_count or 0) * pe.trunk_per_test_cap_bp)
  local cur_mat = ctx.cur_mat_char_bp or 3800
  local next_mat = cur_mat
  if cur_mat < mat_cap then
    next_mat = math.min(mat_cap, cur_mat + vel)
  elseif cur_mat < 10000 then
    next_mat = math.min(10000, cur_mat + math.max(pe.trunk_post_cap_min, vel // pe.trunk_post_cap_div))
  end

  return {
    raw_ceiling_bp = ceil_bp,
    effective_ceiling_bp = eff_ceil,
    next_fom_bp = next_fom,
    certified_gen = cert_gen,
    next_law_fit_bp = next_law,
    next_mat_char_bp = next_mat,
  }
end

-- 3. 前沿科技达标标签解锁与路线部件 SKU 参数合成 (`sync_corp_frontier_unlocks`)
function M.synthesize_frontier_unlock_profile(ctx)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local th = resolve_thresholds_5(ctx.thresholds)
  local slug = ctx.frontier_slug or "keel_gravity_materials"
  local gen = ctx.gen or 1
  local fom_bp = ctx.fom_bp or 10000

  if fom_bp < th[1] and gen < 2 then
    return { active = false, tags = {} }
  end

  local tags = { "frontier_" .. slug .. "_gen" .. tostring(gen) }
  local nano_min = 0
  local meta_min = 0
  local supercond_min = 0
  local superalloy_min = 0
  local mag_law_min = 0

  if slug == "keel_gravity_materials" then
    if fom_bp >= th[1] then
      tags[#tags + 1] = "keel_carbon_nano"
      tags[#tags + 1] = "macro_span_2"
      tags[#tags + 1] = "proc_precision_light"
      nano_min = 5200 + math.max(0, fom_bp - 10000)
    end
    if fom_bp >= th[2] then
      tags[#tags + 1] = "keel_inertial_gravity_mesh"
      tags[#tags + 1] = "macro_span_4"
      meta_min = 6400 + math.max(0, fom_bp - th[1])
    end
  elseif slug == "magnetic_torch_propulsion" then
    tags[#tags + 1] = "thruster_t3"
    mag_law_min = 5200 + math.max(0, fom_bp - 10000)
  elseif slug == "thermal_superconductors" then
    tags[#tags + 1] = "proc_cryo_thermal"
    supercond_min = 5800 + math.max(0, fom_bp - 10000)
  elseif slug == "fire_control_supercomputing" then
    tags[#tags + 1] = "automation_t3"
  elseif slug == "heavy_naval_ordnance" then
    tags[#tags + 1] = "armor_t3"
    tags[#tags + 1] = "proc_mil_spec"
    superalloy_min = 5400 + math.max(0, fom_bp - 10000)
  elseif slug == "closed_loop_biosphere" then
    tags[#tags + 1] = "biosphere_closed_loop"
  end

  local sku_inten = math.min(8800, 4600 + CTX.clamp(fom_bp - 10000, 0, 3600))
  local sku_tune = 6600
  local clamped_fom = CTX.clamp(fom_bp, 10000, 13500)
  local target_mature = math.min(9880, 9350 + gen * 80)
  local init_teething = CTX.clamp(math.max(0, 8200 - math.max(0, gen - 2) * 120), 7550, 8250)
  local min_part_months = math.max(0, ctx.own_empirical_samples or 0) * 3
  if ctx.vendor_or_public_proven then
    min_part_months = math.max(min_part_months, pe.vendor_proven_min_part_months)
  end

  return {
    active = true,
    tags = tags,
    nanocomposite_min_char_bp = nano_min,
    metamaterial_min_char_bp = meta_min,
    superconductor_min_char_bp = supercond_min,
    superalloy_min_char_bp = superalloy_min,
    magnetoplasma_min_fit_bp = mag_law_min,
    sku_intensity_bp = sku_inten,
    sku_tuning_bp = sku_tune,
    clamped_fom_bp = clamped_fom,
    target_mature_rel_bp = target_mature,
    init_teething_rel_bp = init_teething,
    min_operating_part_months = min_part_months,
  }
end

-- 4. 国家民间创新气候与风险投资 (VC) 注资全套公式 (`compute_polity_private_innovation_climate` + `refresh_..._venture_inflow`)
function M.evaluate_private_innovation_climate_and_vc(ctx)
  local ic = DATA.shipbuilding.vendors_and_regional_yards.innovation_climate
  local rcfg = DATA.shipbuilding.shipbuilding_formulas.rd_specialization

  local hitech_tax = ctx.hitech_tax_bp or 1500
  local alloy_tax = ctx.alloy_tax_bp or 1500
  local poll_tax = ctx.poll_tax_bp or 1000
  local corp_tax_avg = (hitech_tax + alloy_tax) // 2
  local eff_tax_bp = CTX.clamp(
    (corp_tax_avg * ic.corp_tax_weight_pct + poll_tax * ic.poll_tax_weight_pct) // 100,
    ic.min_effective_tax_bp,
    ic.max_effective_tax_bp
  )

  local op_planets = math.max(0, ctx.op_planets or 0)
  local avg_infra = 10000
  if op_planets > 0 then
    avg_infra = trunc_div(ctx.infra_sum_bp or 10000, op_planets)
  end
  local acad_lv = math.max(0, ctx.academy_levels or 0)
  local hitech_pts = math.max(0, ctx.hitech_scale_pts or 0)
  local dev_bonus = math.min(ic.academy_dev_bonus_cap, acad_lv * ic.academy_dev_bonus_per_lv)
    + math.min(ic.hitech_dev_bonus_cap, hitech_pts * ic.hitech_dev_bonus_mult)
  local social_dev_bp = CTX.clamp(avg_infra + dev_bonus, ic.min_social_dev_bp, ic.max_social_dev_bp)

  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local vc_w = cpl.risk_trust_to_vc_bp or 3000
  local open_w = cpl.openness_to_lab_vel_bp or 3500
  local res_bp = ctx.researcher_bp or 200
  local lit_bp = ctx.literate_plus_bp or 3000
  local edu_open = ctx.edu_openness_bp or 0
  local ort_bp = ctx.orthodoxy_convergence_bp or 0
  local sav_bp = ctx.savings_bp or 0
  local nov_bp = ctx.novelty_openness_bp or 5000
  local risk_bp = ctx.risk_tolerance_bp or 5000
  local cg_kpi = ctx.corp_gov_kpi_bp or 10000
  local rt_kpi = ctx.research_talent_kpi_bp or 10000
  local has_reg = ctx.has_property_registry == true
  local asc_noo = ctx.asc_noosphere_proclaimed == true

  -- Basic science foundation responds organically to researcher strata, openness, ResearchAndTalent, and Noosphere Ascension.
  local sci_soc_shift = ((res_bp - 200) * 3)
    + (((edu_open + (nov_bp - 5000) // 2 - ort_bp // 3) * open_w) // 20000)
    + ((rt_kpi - 10000) // 3)
    + (asc_noo and 1200 or 0)
  local law_avg = ctx.law_avg_bp or 4000
  local mat_avg = ctx.mat_avg_bp or 4000
  local pub_gen_sum = math.max(6, ctx.public_pool_gen_sum or 6)
  local basic_sci_bp = CTX.clamp(
    (law_avg * ic.basic_sci_law_weight_pct + mat_avg * ic.basic_sci_mat_weight_pct) // 100
      + math.min(ic.basic_sci_academy_cap, acad_lv * ic.basic_sci_academy_per_lv)
      + pub_gen_sum * ic.basic_sci_pub_pool_per_gen
      + sci_soc_shift,
    ic.min_basic_sci_bp,
    ic.max_basic_sci_bp
  )

  local pool_cr = math.max(0, ctx.pool_balance_milli or 0) // 1000
  local hh_cr = math.max(0, ctx.hh_balance_milli or 0) // 1000
  local savings_per_pl = (pool_cr * 2 + hh_cr) // math.max(1, op_planets)
  local liquidity_bp = CTX.clamp(
    ic.liquidity_base_bp + (savings_per_pl // math.max(1, ic.liquidity_savings_div)),
    ic.min_liquidity_bp,
    ic.max_liquidity_bp
  )
  local tax_ret_bp = CTX.clamp(
    ic.tax_retention_base_bp - (eff_tax_bp * ic.tax_retention_slope_num) // ic.tax_retention_slope_den,
    ic.min_tax_retention_bp,
    ic.max_tax_retention_bp
  )
  local dev_mult_bp = CTX.clamp(
    ic.dev_mult_base_bp + trunc_div((social_dev_bp - ic.dev_mult_ref_bp) * ic.dev_mult_slope_pct, 100),
    ic.min_dev_mult_bp,
    ic.max_dev_mult_bp
  )
  -- Private VC vitality reflects risk tolerance, savings capital depth, CorporateGovernance & property registry!
  local vc_soc_mult_bp = CTX.clamp(
    10000
      + (((risk_bp - 5000) + sav_bp + (cg_kpi - 10000) + (has_reg and 900 or 0) + ((lit_bp - 3000) // 3)) * vc_w) // 15000,
    7000,
    14500
  )
  local priv_cap_bp = CTX.clamp(
    mul_div_trunc(mul_div_trunc(mul_div_trunc(liquidity_bp, tax_ret_bp, 10000), dev_mult_bp, 10000), vc_soc_mult_bp, 10000),
    ic.min_private_capital_bp,
    ic.max_private_capital_bp
  )

  local ag_max = math.max(7000, rcfg.vendor_agility_max_mult_bp)
  local vendor_ag_cap_bp = CTX.clamp(8500 + (priv_cap_bp * 4500) // 10000, 7000, ag_max)
  local priv_rd_eff_bp = CTX.clamp(
    ic.priv_rd_eff_base_bp + ((priv_cap_bp - ic.min_private_capital_bp) * ic.priv_rd_eff_slope_pct) // 100,
    ic.min_priv_rd_eff_bp,
    vendor_ag_cap_bp
  )
  if ctx.lua_vendor_agility_mult_bp then
    priv_rd_eff_bp = math.max(ic.min_priv_rd_eff_bp, math.min(priv_rd_eff_bp, ctx.lua_vendor_agility_mult_bp))
  end

  local active_cnt = ctx.active_frontiers_count or 0
  local neglect_bonus_bp = ic.neglect_bonus_broad_bp
  if active_cnt == 0 then
    neglect_bonus_bp = ic.neglect_bonus_idle_bp
  elseif active_cnt <= 2 then
    neglect_bonus_bp = CTX.clamp(
      ic.neglect_bonus_focused_base_bp + math.max(0, priv_cap_bp - 8000) // 5,
      ic.neglect_bonus_focused_min_bp,
      ic.neglect_bonus_focused_max_bp
    )
  end

  local forced_broad = priv_cap_bp < rcfg.private_capital_broad_rd_threshold_bp
  if ctx.has_lua_forced_broad then
    forced_broad = ctx.lua_forced_broad and true or false
  end

  -- VC 风险投资注入核算
  local pool_surplus = math.max(0, (ctx.pool_balance_milli or 0) - ic.vc_pool_floor_cr * 1000)
  local hh_surplus = math.max(0, (ctx.hh_balance_milli or 0) - ic.vc_hh_floor_cr * 1000)
  local investor_kind = "none"
  local avail_cap = 0
  local min_sur = ic.vc_investor_min_surplus_cr * 1000
  if pool_surplus >= min_sur then
    investor_kind = "pool"
    avail_cap = pool_surplus
  elseif hh_surplus >= min_sur then
    investor_kind = "households"
    avail_cap = hh_surplus
  end

  local target_cnt = ctx.vc_target_count or 0
  local per_vendor_milli = 0
  local vc_eligible = false
  if priv_cap_bp >= ic.vc_min_private_capital_bp
    and (ctx.neglected_count or 0) > 0
    and avail_cap >= ic.vc_min_avail_cap_cr * 1000
    and target_cnt > 0
  then
    local intensity = CTX.clamp(priv_cap_bp - 8000, ic.vc_intensity_floor_bp, ic.vc_intensity_cap_bp)
    local sci_mult = CTX.clamp(ic.vc_sci_mult_base_bp + (basic_sci_bp // 2), ic.vc_sci_mult_min_bp, ic.vc_sci_mult_max_bp)
    local raw_vc_cr = CTX.clamp((intensity * sci_mult) // ic.vc_raw_div, ic.vc_min_total_cr, ic.vc_max_total_cr)
    local total_budget = math.min(raw_vc_cr * 1000, CTX.mul_bp(avail_cap, ic.vc_avail_cap_share_bp))
    local pv = total_budget // target_cnt
    if pv >= ic.vc_min_per_vendor_cr * 1000 then
      per_vendor_milli = pv
      vc_eligible = true
    end
  end

  return {
    effective_tax_bp = eff_tax_bp,
    social_development_bp = social_dev_bp,
    basic_science_foundation_bp = basic_sci_bp,
    private_capital_index_bp = priv_cap_bp,
    private_rd_efficiency_bp = priv_rd_eff_bp,
    neglect_margin_bonus_bp = neglect_bonus_bp,
    corp_forced_broad_rd = forced_broad,
    vc_eligible = vc_eligible,
    vc_investor_kind = investor_kind,
    vc_per_vendor_milli = per_vendor_milli,
  }
end

-- 5. 民间商船队有机需求目标、折旧退役与部件商双源/避险评分选型 (`settle_civilian_demand` + `select_vendor_for_polity_build`)
function M.evaluate_civilian_demand_and_vendor_choice(ctx)
  local vry = DATA.shipbuilding.vendors_and_regional_yards
  local pe = vry.patent_ecosystem
  local cs = vry.civilian_sectors
  local mode = ctx.mode or "demand"

  if mode == "demand" then
    local op_pl = math.max(1, ctx.operational_planets or 1)
    local pop_factor = CTX.clamp((ctx.total_population or 0) // pe.civilian_pop_div, 1, pe.civilian_pop_factor_max)
    local t_haul = cs.hauling.base_target + op_pl * cs.hauling.per_planet + (pop_factor // cs.hauling.pop_factor_div)
    local t_mine = cs.mining.base_target + op_pl * cs.mining.per_planet + (pop_factor // cs.mining.pop_factor_div)
    local t_solar = cs.solar_harvest.base_target + op_pl * cs.solar_harvest.per_planet + (pop_factor // cs.solar_harvest.pop_factor_div)
    local t_surv = cs.deep_survey.base_target + ((op_pl + cs.deep_survey.planet_add) // cs.deep_survey.planet_div)

    local active_hulls = math.max(0, ctx.active_civilian_hulls or 0)
    local attr = (ctx.attrition_counter or 0) + 1
    if active_hulls >= pe.civilian_attrition_min_hulls and attr >= pe.civilian_attrition_months then
      attr = 0
      local retire = math.max(1, active_hulls // pe.civilian_attrition_retire_div)
      active_hulls = math.max(0, active_hulls - retire)
    end

    local target_total = t_haul + t_mine + t_solar + t_surv
    local covered = active_hulls + math.max(0, ctx.in_build_hulls or 0)
    local net_demand = math.max(0, target_total - covered)
    local to_order = math.min(pe.civilian_max_monthly_orders, net_demand)

    return {
      target_hauling_hulls = t_haul,
      target_mining_hulls = t_mine,
      target_solar_hulls = t_solar,
      target_survey_hulls = t_surv,
      next_active_hulls = active_hulls,
      next_attrition_counter = attr,
      net_demand = net_demand,
      to_order = to_order,
    }
  end

  -- `"select_vendor"` 模式
  local cands = ctx.vendors or {}
  local had_mono = ctx.had_monopoly_or_embargo and true or false
  local slot_salt = ctx.slot_salt or 0
  local pid_byte = ctx.polity_last_byte or 0

  local has_best = false
  local best_id = ""
  local best_score = math.mininteger
  local best_price = 0
  local best_is_buyout = false

  for i = 1, #cands do
    local v = cands[i]
    if v.is_full_buyout then
      had_mono = true
    end
    if not v.blocked then
      local price_cr = CTX.clamp((v.base_part_price_milli or 90000) // 1000, pe.vendor_score_price_min_cr, pe.vendor_score_price_ref_cr)
      local sc = (v.tech_gen or 1) * pe.vendor_score_per_gen
        + (pe.vendor_score_price_ref_cr - price_cr) * pe.vendor_score_price_weight
      if v.is_primary then
        sc = sc + pe.vendor_score_primary_bonus
      end
      if v.is_full_buyout then
        if v.is_foreign_to_owner then
          sc = sc - pe.vendor_score_foreign_buyout_pen
        else
          sc = sc - pe.vendor_score_domestic_buyout_pen
        end
      end
      if ((slot_salt + pid_byte + (v.domain_idx or 0)) % 2) == 0 then
        sc = sc + pe.vendor_score_dual_source_bonus
      end
      local better = (not has_best) or (sc > best_score) or (sc == best_score and v.id < best_id)
      if better then
        has_best = true
        best_id = v.id
        best_score = sc
        best_price = v.base_part_price_milli or 90000
        best_is_buyout = v.is_full_buyout and true or false
      end
    else
      had_mono = true
    end
  end

  if not has_best then
    return {
      use_fallback = true,
      fallback_cost_milli = pe.domestic_fallback_part_cost_cr * 1000,
      vendor_id = "",
      eff_price_milli = 0,
      diverted_from_monopoly = false,
    }
  end

  local margin_bp = ctx.neglect_margin_bonus_bp or 0
  local eff_price = best_price
  if (not best_is_buyout) and margin_bp > 0 then
    eff_price = CTX.mul_bp(best_price, 10000 + margin_bp)
  end

  return {
    use_fallback = false,
    fallback_cost_milli = 0,
    vendor_id = best_id,
    eff_price_milli = eff_price,
    diverted_from_monopoly = had_mono and (not best_is_buyout),
  }
end

-- 6. 部件商企业估值、股权收购、专利许可报价、月度损益/R&D 与皇室反垄断累进税 (`ComponentVendorRecord` + `settle_vendors_*`)
function M.evaluate_vendor_quotes_pnl_and_antimonopoly(ctx)
  local pe = DATA.shipbuilding.vendors_and_regional_yards.patent_ecosystem
  local ic = DATA.shipbuilding.vendors_and_regional_yards.innovation_climate
  local mode = ctx.mode or "quotes"

  if mode == "anti_monopoly_levy" then
    local cnt = math.max(0, ctx.buyout_count or 0)
    if cnt <= 0 then
      return { want_levy_milli = 0 }
    end
    local base_levy = pe.anti_monopoly_levy_per_vendor_cr * 1000 * cnt
    local mult_bp = 10000 + math.max(0, cnt - 1) * pe.anti_monopoly_extra_vendor_step_bp
    return { want_levy_milli = CTX.mul_bp(base_levy, mult_bp) }
  end

  if mode == "quotes" then
    local g = math.max(1, ctx.tech_gen or 1)
    local gen_bonus = math.max(0, g - 1) * pe.valuation_per_gen_bonus_cr * 1000
    local ord_bonus = math.min(pe.valuation_max_order_count, math.max(0, ctx.last_month_orders or 0))
      * pe.valuation_per_order_bonus_cr * 1000
    local ev = (ctx.base_valuation_milli or 0)
      + gen_bonus
      + ord_bonus
      + CTX.mul_bp(ctx.cash_balance_milli or 0, pe.valuation_cash_weight_bp)

    local cur_eq = ctx.corp_equity_bp or 0
    local target_eq = ctx.target_share_bp or 0
    local eq_cost = 0
    if target_eq > cur_eq then
      local raw_slice = CTX.mul_bp(ev, target_eq - cur_eq)
      if target_eq >= pe.full_buyout_bp then
        eq_cost = CTX.mul_bp(raw_slice, pe.full_buyout_control_premium_bp)
      else
        eq_cost = raw_slice
      end
    end
    local to_vendor = CTX.mul_bp(eq_cost, pe.equity_primary_injection_bp)
    local to_founders = eq_cost - to_vendor

    local single_up = g * pe.license_single_hull_per_gen_cr * 1000
    local per_up = g * pe.license_per_hull_upfront_per_gen_cr * 1000
    local per_roy = g * pe.license_per_hull_royalty_per_gen_cr * 1000
    local excl_up = g * pe.license_exclusive_per_gen_cr * 1000

    if ctx.corp_is_full_owner then
      single_up = 0
      per_up = 0
      per_roy = 0
      excl_up = 0
    elseif ctx.corp_is_minority_owner then
      local disc = pe.minority_license_discount_bp
      single_up = CTX.mul_bp(single_up, disc)
      per_up = CTX.mul_bp(per_up, disc)
      per_roy = CTX.mul_bp(per_roy, disc)
      excl_up = CTX.mul_bp(excl_up, disc)
    end

    return {
      enterprise_valuation_milli = ev,
      equity_acquisition_cost_milli = eq_cost,
      equity_to_vendor_milli = to_vendor,
      equity_to_founders_milli = to_founders,
      single_hull_upfront_milli = single_up,
      per_hull_upfront_milli = per_up,
      per_hull_royalty_milli = per_roy,
      exclusive_upfront_milli = excl_up,
    }
  end

  -- `"monthly_pnl_rd"` 模式
  local th = resolve_thresholds_5(ctx.thresholds)
  local rev = math.max(0, ctx.revenue_milli or 0)
  local cash0 = math.max(0, ctx.vendor_cash_milli or 0)
  local royalties_paid = math.max(0, ctx.royalties_paid_milli or 0)

  local opex_paid = math.min(cash0, CTX.mul_bp(rev, pe.vendor_opex_bp))
  local cash1 = cash0 - opex_paid
  local gross_profit = math.max(0, rev - opex_paid - royalties_paid)

  local tax_bp = CTX.clamp(ctx.effective_tax_bp or pe.vendor_default_profit_tax_bp, pe.vendor_min_tax_bp, pe.vendor_max_tax_bp)
  local tax_paid = math.min(cash1, CTX.mul_bp(gross_profit, tax_bp))
  local cash2 = cash1 - tax_paid
  local net_profit = math.max(0, gross_profit - tax_paid)

  local work_res = pe.vendor_working_reserve_cr * 1000
  local free_cash = math.max(0, cash2 - work_res)
  local equity_bp = ctx.corp_equity_bp or 0
  local eff_reinvest_bp = ctx.rd_reinvest_bp or 3500
  if ctx.is_neglected_niche and equity_bp < pe.full_buyout_bp then
    eff_reinvest_bp = math.min(pe.vendor_max_reinvest_bp, eff_reinvest_bp + pe.vendor_neglected_reinvest_add_bp)
  end
  local rd_spend = math.min(free_cash, CTX.mul_bp(net_profit, eff_reinvest_bp))
  local cash3 = cash2 - rd_spend

  local free_after_rd = math.max(0, cash3 - work_res)
  local excess_retained = math.max(0, cash3 - pe.vendor_excess_cash_sweep_floor_cr * 1000)
  local div_pool = math.min(
    free_after_rd,
    CTX.mul_bp(math.max(0, net_profit - rd_spend), pe.vendor_dividend_payout_bp) + excess_retained
  )
  local corp_div = 0
  if div_pool > 0 and equity_bp > 0 and ctx.has_holder_corp then
    corp_div = CTX.mul_bp(div_pool, equity_bp)
  end
  local founder_div = math.max(0, div_pool - corp_div)

  -- R&D 迭代推进
  local is_buyout = equity_bp >= pe.full_buyout_bp
  local vol_mult_bp = 10000
  local damp_bp = 10000
  if is_buyout then
    vol_mult_bp = pe.full_buyout_volume_learning_mult_bp
    damp_bp = pe.full_buyout_conglomerate_damping_bp
  end

  local private_eff_bp = damp_bp
  if not is_buyout then
    local base_eff = ctx.climate_private_rd_eff_bp or 11500
    local basic_boost = 400
    if ctx.has_climate then
      basic_boost = ((ctx.climate_basic_sci_bp or 5000) * ic.vendor_basic_sci_boost_bp) // 10000
    end
    local hustle = 0
    if ctx.is_neglected_niche then
      hustle = ic.vendor_neglected_hustle_bp
    end
    private_eff_bp = CTX.clamp(base_eff + basic_boost + hustle, ic.min_priv_rd_eff_bp, ic.vendor_max_private_eff_bp)
  end

  local v_focus_bp = pe.vendor_single_domain_focus_bp
  if is_buyout then
    v_focus_bp = pe.vendor_buyout_focus_bp
  elseif ctx.has_secondary_frontier then
    v_focus_bp = pe.vendor_dual_domain_focus_bp
  end

  local cum_orders = math.min(80000, math.max(0, ctx.next_cumulative_orders or 0))
  local eff_samples = (cum_orders * vol_mult_bp) // 10000
  local civ_orders = math.max(0, ctx.civ_orders or 0)
  local sample_equiv_milli = ((civ_orders * vol_mult_bp) // pe.vendor_sample_equiv_div) * 1000
  local eff_budget = rd_spend + sample_equiv_milli

  local cur_gen = math.max(1, ctx.tech_gen or 1)
  local cur_mil_gen = math.max(1, ctx.mil_spec_gen or 1)
  local cur_fom = ctx.cur_fom_bp or 10000
  local base_gen_fom = 10000
  if cur_gen >= 2 then
    base_gen_fom = th[math.min(#th, cur_gen - 1)] + pe.baseline_gen_fom_offset_bp
  end
  cur_fom = math.max(cur_fom, base_gen_fom)

  local next_ceil = ctx.prev_ceiling_bp or 10000
  local next_fom = cur_fom
  local next_gen = cur_gen
  local next_mil_gen = cur_mil_gen
  local upgraded = false
  local rd_prog = ctx.prev_rd_progress_milli or 0

  if eff_budget > 0 then
    local spec_cap = ctx.spec_cap_bp or 13400
    local gal_cap = ctx.galactic_emp_cap_bp or spec_cap
    if ctx.has_galactic_probes then
      local emp_fom = 10000 + (math.max(0, (ctx.galactic_best_ok_y_bp or 10000) - 10000) * pe.empirical_fom_yield_pct) // 100
      local gal_floor = ctx.galactic_floor_bp or (th[2] + pe.galactic_empirical_floor_offset_bp)
      gal_cap = CTX.clamp(math.max(emp_fom, gal_floor), 10000, spec_cap)
    end
    local raw_ceil = compute_achievable_ceiling_core(
      v_focus_bp,
      math.max(pe.vendor_min_ceil_budget_cr * 1000, eff_budget),
      eff_samples,
      ctx.gen_cap_bp or 11450,
      spec_cap,
      ctx.focus_lut_bp
    )
    next_ceil = math.min(raw_ceil, gal_cap)
    next_fom = advance_fom_core(cur_fom, next_ceil, eff_budget, v_focus_bp, private_eff_bp)
    local cand_gen = classify_gen_from_thresholds(next_fom, th)
    if cand_gen > cur_gen then
      next_gen = cand_gen
      upgraded = true
      if equity_bp >= pe.minority_min_bp then
        next_mil_gen = next_gen
      else
        next_mil_gen = math.max(1, next_gen - 1)
      end
    end
    local cur_floor = 10000
    if next_gen >= 2 then
      cur_floor = th[math.min(#th, next_gen - 1)]
    end
    rd_prog = math.max(0, next_fom - cur_floor) * 1000
  end

  return {
    opex_paid_milli = opex_paid,
    tax_paid_milli = tax_paid,
    net_profit_milli = net_profit,
    rd_spend_milli = rd_spend,
    corp_div_milli = corp_div,
    founder_div_milli = founder_div,
    achievable_ceiling_bp = next_ceil,
    next_fom_bp = next_fom,
    next_gen = next_gen,
    next_mil_spec_gen = next_mil_gen,
    upgraded = upgraded,
    rd_progress_milli = rd_prog,
  }
end

local function clamp_specs_t3_core(specs, t3_ref, raw_max_boost_bp)
  local rsy = DATA.shipbuilding.vendors_and_regional_yards.regional_shipyards
  local max_boost_bp = CTX.clamp(raw_max_boost_bp or 18500, rsy.t3_min_boost_bp, rsy.t3_max_boost_bp)
  local max_kin_bp = 10000 + ((max_boost_bp - 10000) * rsy.t3_kinematics_pct) // 100

  local max_armor = mul_bp_floor(math.max(0, t3_ref.armor_milli or 0), max_boost_bp)
  local max_fp = mul_bp_floor(math.max(0, t3_ref.firepower_milli or 0), max_boost_bp)
  local max_pen = mul_bp_floor(math.max(0, t3_ref.penetration_milli or 0), max_boost_bp)
  local max_hp = mul_bp_floor(math.max(0, t3_ref.max_hp_milli or 0), max_boost_bp)
  local ref_pd = t3_ref.pd_intercept_milli or 0
  if ref_pd <= 0 then
    ref_pd = math.max(rsy.t3_min_pd_milli, trunc_div(t3_ref.firepower_milli or 0, rsy.t3_pd_div))
  end
  local max_pd = mul_bp_floor(math.max(0, ref_pd), max_boost_bp)
  local max_dv = mul_bp_floor(math.max(0, t3_ref.delta_v_milli or 0), max_kin_bp)
  local max_accel = mul_bp_floor(math.max(0, t3_ref.accel_milli or 0), max_kin_bp)

  local armor = math.min(specs.armor_milli or 0, max_armor)
  local pen = math.min(specs.penetration_milli or 0, max_pen)
  local hp = math.min(specs.max_hp_milli or 0, max_hp)
  local pd = math.min(specs.pd_intercept_milli or 0, max_pd)
  local dv = math.min(specs.delta_v_milli or 0, max_dv)
  local accel = math.min(specs.accel_milli or 0, max_accel)
  local fp = math.min(specs.firepower_milli or 0, max_fp)

  local kin0 = math.max(0, specs.kinetic_firepower_milli or 0)
  local thm0 = math.max(0, specs.thermal_firepower_milli or 0)
  local mis0 = math.max(0, specs.missile_firepower_milli or 0)
  local axis_sum = kin0 + thm0 + mis0
  local target_fp = math.max(0, fp)
  local n_kin = math.min(kin0, max_fp)
  local n_thm = math.min(thm0, max_fp)
  local n_mis = math.min(mis0, max_fp)

  if axis_sum > target_fp and axis_sum > 0 then
    n_kin = mul_div_trunc(kin0, target_fp, axis_sum)
    n_thm = mul_div_trunc(thm0, target_fp, axis_sum)
    n_mis = mul_div_trunc(mis0, target_fp, axis_sum)
    local rem = math.max(0, target_fp - (n_kin + n_thm + n_mis))
    if rem > 0 then
      if kin0 >= thm0 and kin0 >= mis0 then
        n_kin = n_kin + rem
      elseif thm0 >= mis0 then
        n_thm = n_thm + rem
      else
        n_mis = n_mis + rem
      end
    end
    n_kin = math.min(n_kin, max_fp)
    n_thm = math.min(n_thm, max_fp)
    n_mis = math.min(n_mis, max_fp)
  end

  return {
    armor_milli = armor,
    firepower_milli = fp,
    penetration_milli = pen,
    max_hp_milli = hp,
    pd_intercept_milli = pd,
    delta_v_milli = dv,
    accel_milli = accel,
    kinetic_firepower_milli = n_kin,
    thermal_firepower_milli = n_thm,
    missile_firepower_milli = n_mis,
  }
end

local function resolve_t3_ref_with_civ_floors(t3_in, hull_class, is_warship)
  if is_warship then
    return t3_in or {}
  end
  local rsy = DATA.shipbuilding.vendors_and_regional_yards.regional_shipyards
  local fl_tbl = rsy.civilian_t3_ref_floors
  local fl = fl_tbl[hull_class or "fallback"] or fl_tbl.fallback
  local base = t3_in or {}
  local fp = math.max(base.firepower_milli or 0, fl.firepower_milli)
  return {
    armor_milli = math.max(base.armor_milli or 0, fl.armor_milli),
    firepower_milli = fp,
    kinetic_firepower_milli = fp,
    penetration_milli = math.max(base.penetration_milli or 0, fl.penetration_milli),
    max_hp_milli = math.max(base.max_hp_milli or 0, fl.max_hp_milli),
    pd_intercept_milli = base.pd_intercept_milli or 0,
    delta_v_milli = math.max(base.delta_v_milli or 0, fl.delta_v_milli),
    accel_milli = math.max(base.accel_milli or 0, fl.accel_milli),
  }
end

-- 7. 地方船厂规格合成与 T3 天花板压顶 (`clamp_regional_specs_to_t3_ceiling` / `synthesize_static_regional_baseline_specs`)
function M.clamp_and_synthesize_regional_specs(ctx)
  local rsy = DATA.shipbuilding.vendors_and_regional_yards.regional_shipyards
  local mode = ctx.mode or "clamp_t3"

  local t3_eff = resolve_t3_ref_with_civ_floors(ctx.t3_ref, ctx.hull_class, ctx.is_warship)

  if mode == "clamp_t3" then
    return clamp_specs_t3_core(ctx.specs or {}, t3_eff, ctx.max_boost_bp)
  end

  if mode == "adapt_shared" then
    local sp = ctx.specs or {}
    local prof_bp = ctx.proficiency_bp or 6200
    local rel_mult = rsy.shared_rel_base_bp + (prof_bp // math.max(1, rsy.shared_rel_prof_div))
    local clamped = clamp_specs_t3_core(sp, t3_eff, ctx.max_boost_bp)
    clamped.reliability_bp = CTX.clamp(mul_bp_floor(sp.reliability_bp or 8800, rel_mult), rsy.shared_rel_min_bp, rsy.shared_rel_max_bp)
    return clamped
  end

  -- `"synthesize_baseline"` 模式
  if mode == "breakthrough" then
    local sp = ctx.specs
    sp.armor_milli = mul_bp_floor(sp.armor_milli, ctx.mult_bp)
    sp.firepower_milli = mul_bp_floor(sp.firepower_milli, ctx.mult_bp)
    sp.kinetic_firepower_milli = sp.firepower_milli
    sp.penetration_milli = mul_bp_floor(sp.penetration_milli, ctx.mult_bp)
    sp.max_hp_milli = mul_bp_floor(sp.max_hp_milli, ctx.mult_bp)
    sp.delta_v_milli = mul_bp_floor(sp.delta_v_milli, ctx.dv_mult_bp)
    return clamp_specs_t3_core(sp, t3_eff, ctx.max_boost_bp)
  end
  local sbon = rsy.specialization_bonuses
  local spec_key = ctx.specialization or "escort_screen"
  local req_scale = ctx.req_scale or "small"
  local spec_entry = sbon[spec_key]
  local spec_fit_bp = sbon.off_spec_fit_bp
  if spec_entry and spec_entry.favored_scale == req_scale then
    spec_fit_bp = spec_entry.spec_fit_bp
  end

  local local_gen = math.min(rsy.rd_max_local_tech_gen, math.max(1, ctx.local_tech_gen or 1))
  local own_gen_bp = (local_gen - 1) * 450
  local prof_bp = ctx.proficiency_bp or 6200
  local prof_bonus_bp = trunc_div(CTX.clamp(prof_bp - 6500, -800, 2400), 3)
  local total_boost_bp = CTX.clamp(
    10000 + spec_fit_bp + own_gen_bp + prof_bonus_bp + (ctx.best_subsystem_bonus_bp or 0),
    9000,
    18500
  )

  local bsp = ctx.specs or {}
  local boosted_fp = mul_bp_floor(bsp.firepower_milli or 0, total_boost_bp)
  local raw_boosted = {
    armor_milli = mul_bp_floor(bsp.armor_milli or 0, total_boost_bp),
    firepower_milli = boosted_fp,
    kinetic_firepower_milli = boosted_fp,
    thermal_firepower_milli = bsp.thermal_firepower_milli or 0,
    missile_firepower_milli = bsp.missile_firepower_milli or 0,
    penetration_milli = mul_bp_floor(bsp.penetration_milli or 0, total_boost_bp),
    max_hp_milli = mul_bp_floor(bsp.max_hp_milli or 0, total_boost_bp),
    pd_intercept_milli = bsp.pd_intercept_milli or 0,
    delta_v_milli = bsp.delta_v_milli or 0,
    accel_milli = bsp.accel_milli or 0,
  }
  local clamped = clamp_specs_t3_core(raw_boosted, t3_eff, ctx.max_boost_bp)
  clamped.reliability_bp = CTX.clamp(8600 + (prof_bp // 12), 8000, 9850)
  clamped.tech_quality_bp = math.max(0, total_boost_bp - 10000)
  return clamped
end

local function score_ship_bid_raw_core(specs, rfq, unit_price_milli, delivery_days, proficiency_bp)
  local rsy = DATA.shipbuilding.vendors_and_regional_yards.regional_shipyards
  if unit_price_milli <= 0 or unit_price_milli > (rfq.price_cap_milli or 0) then
    return 0
  end
  if (specs.hull_class ~= rfq.hull_class)
    or ((specs.armor_milli or 0) < (rfq.min_armor_milli or 0))
    or ((specs.firepower_milli or 0) < (rfq.min_firepower_milli or 0))
    or ((specs.delta_v_milli or 0) < (rfq.min_delta_v_milli or 0))
  then
    return 0
  end
  local max_crew = rfq.max_crew_nominal or 0
  if max_crew > 0 and (specs.crew_nominal or 0) > max_crew then
    return 0
  end

  local cap_util = (specs.armor_milli or 0) * 2
    + (specs.firepower_milli or 0) * 3
    + (specs.penetration_milli or 0)
    + trunc_div(specs.max_hp_milli or 0, 3)
    + (specs.delta_v_milli or 0) * 14
    + (specs.cargo_cap_milli or 0) * 2
    + (specs.reliability_bp or 8800) * 8

  local hull_key = rfq.hull_class or "corvette"
  local bref = rsy.bid_reference_by_hull[hull_key] or rsy.bid_reference_by_hull.corvette
  local ref_price = bref.ref_price_milli
  local price_eff_bp = CTX.clamp(mul_div_trunc(ref_price, 10000, unit_price_milli), 2000, 22000)

  local ref_days = bref.ref_days
  local eff_days = math.max(ref_days // 2, math.max(3, delivery_days or 3))
  local sched_eff_bp = CTX.clamp(mul_div_trunc(ref_days, 10000, eff_days), 3500, 15000)
  local prof_bp = CTX.clamp(proficiency_bp or 6200, 3500, 14500)

  local norm_cap = mul_div_trunc(cap_util, 10000, math.max(100000, ref_price))
  local s1 = mul_div_trunc(norm_cap, price_eff_bp, 10000)
  local s2 = mul_div_trunc(s1, sched_eff_bp, 10000)
  return mul_div_trunc(s2, prof_bp, 10000)
end

-- 8. 地方船厂军购 RFQ 竞标定价、工期与皇家/地方竞争评标 (`score_ship_bid_raw` / `compute_regional_yard_bid` / `evaluate_rfq_competitive_bids`)
function M.evaluate_regional_rfq_and_competition(ctx)
  local rsy = DATA.shipbuilding.vendors_and_regional_yards.regional_shipyards
  local mode = ctx.mode or "yard_bid"

  if mode == "imperial_bid" then
    local daily = math.max(1, ctx.daily_labor_per_bay)
    local wait = ctx.backlog_labor // math.max(1, daily * ctx.slipway_bays)
    local factor = CTX.clamp(ctx.ship_build_time_scale_bp, rsy.labor_time_min_bp, rsy.labor_time_max_bp)
    local labor = math.max(rsy.min_bid_labor, (ctx.specs.labor_hours * factor) // 10000)
    local days = math.max(rsy.min_delivery_days, (labor + daily - 1) // daily) + wait // math.max(1, ctx.rfq.quantity)
    return {
      valid = ctx.now_day + days * ctx.rfq.quantity <= ctx.rfq.deadline_day,
      delivery_days_per_ship = days,
      raw_score_bp = score_ship_bid_raw_core(ctx.specs, ctx.rfq, ctx.unit_price_milli, days, ctx.proficiency_bp)
    }
  end

  if mode == "score_raw" then
    local raw = score_ship_bid_raw_core(
      ctx.specs or {},
      ctx.rfq or {},
      ctx.unit_price_milli or 0,
      ctx.delivery_days_per_ship or 0,
      ctx.proficiency_bp or 6200
    )
    return { raw_score_bp = raw }
  end

  if mode == "imperial_vs_regional" then
    local imp_raw = ctx.imperial_raw_score_bp or 0
    local pref_bp = ctx.imperial_yard_preference_bp or 0
    local imp_award = mul_div_trunc(imp_raw, 10000 + pref_bp, 10000)
    local top_reg = ctx.top_regional_award_score_bp or 0
    local has_reg = ctx.has_top_regional and true or false

    local rec_imp = false
    if not has_reg then
      rec_imp = imp_award > 0
    else
      rec_imp = (imp_award > 0) and (imp_award >= top_reg)
    end

    return {
      imperial_award_score_bp = imp_award,
      recommended_winner_is_imperial_corp = rec_imp,
    }
  end

  if mode == "best_domestic_rfq_batch" then
    local yards = ctx.yards
    if not yards or #yards == 0 then
      return { found = false }
    end
    local rfq = ctx.rfq or {}
    local price_cap = rfq.price_cap_milli or 0
    local now_day = ctx.now_day or 0
    local deadline_day = rfq.deadline_day or 0
    local qty = math.max(1, rfq.quantity or 1)
    if price_cap <= 0 or now_day + 4 * qty > deadline_day then
      return { found = false }
    end

    local sbon = rsy.specialization_bonuses
    local smg = rsy.scale_margins_and_gains
    local both_mat_bp = rsy.local_mat_both_buildings_bp
    local one_mat_bp = rsy.local_mat_one_building_bp
    local labor_prof_num = rsy.regional_labor_prof_num
    local labor_wage_milli = rsy.regional_labor_wage_milli
    local stat_roy_bp = rsy.statutory_tech_royalty_bp
    local min_bid_price_milli = rsy.regional_min_bid_price_cr * 1000
    local time_scale_bp = CTX.clamp(ctx.ship_build_time_scale_bp or 10000, 500, 30000)

    local rfq_hull = rfq.hull_class
    local min_armor = rfq.min_armor_milli or 0
    local min_fp = rfq.min_firepower_milli or 0
    local min_dv = rfq.min_delta_v_milli or 0
    local max_crew = rfq.max_crew_nominal or 0
    local bref = rsy.bid_reference_by_hull[rfq_hull or "corvette"] or rsy.bid_reference_by_hull.corvette
    local ref_price = bref.ref_price_milli
    local norm_denom = math.max(100000, ref_price)
    local ref_days = bref.ref_days
    local min_sched_days = math.max(3, ref_days // 2)

    local specs_pool = ctx.specs_pool
    local ctx_req_scale = ctx.req_scale
    local shared_rel_base = rsy.shared_rel_base_bp
    local shared_rel_div = math.max(1, rsy.shared_rel_prof_div)
    local shared_rel_min = rsy.shared_rel_min_bp
    local shared_rel_max = rsy.shared_rel_max_bp
    local rd_max_gen = rsy.rd_max_local_tech_gen
    local off_spec_fit = sbon.off_spec_fit_bp

    -- Lazily compute T3 ceiling reference & caps ONCE on the first yard surviving price/deadline/hull/crew.
    local t3_ready = false
    local t3_eff = nil
    local max_armor = 0
    local max_fp = 0
    local max_pen = 0
    local max_hp = 0
    local max_dv = 0

    local best_idx = nil
    local best_yard_id = nil
    local best_eff_lh = 0
    local best_est_cost = 0
    local best_unit_price = 0
    local best_eff_days = 0
    local best_raw_score = 0
    local best_syn_override = nil

    for i = 1, #yards do
      local y = yards[i]
      local sp0 = nil
      if specs_pool and y.specs_idx then
        sp0 = specs_pool[y.specs_idx]
      end
      if not sp0 then
        sp0 = y.specs or {}
      end

      local mat_mult_bp = 10000
      if y.has_foundry and y.has_hitech then
        mat_mult_bp = both_mat_bp
      elseif y.has_foundry or y.has_hitech then
        mat_mult_bp = one_mat_bp
      end
      local bom_cost = CTX.mul_bp(y.raw_bom_cost_milli or 0, mat_mult_bp)

      local req_scale = y.req_scale or ctx_req_scale or "small"
      local spec_key = y.specialization or "escort_screen"
      local spec_entry = sbon[spec_key]
      local favored = spec_entry ~= nil and spec_entry.favored_scale == req_scale
      local spec_cost_mult_bp = 10000
      if favored then
        spec_cost_mult_bp = spec_entry.cost_mult_bp
      end

      local raw_prof = y.proficiency_bp or 6200
      local bid_prof_bp = math.max(4000, raw_prof)
      local base_lh = y.base_labor_hours or 120
      local raw_eff_lh = math.max(
        40,
        (((base_lh * labor_prof_num) // bid_prof_bp) * spec_cost_mult_bp) // 10000
      )
      local eff_lh = math.max(40, (raw_eff_lh * time_scale_bp) // 10000)

      local est_cost = bom_cost + raw_eff_lh * labor_wage_milli
      local scale_cfg = smg[req_scale] or smg.small
      local margin_bp = scale_cfg.rfq_margin_bp
      local roy_bp = 0
      if y.uses_shared_tech then
        roy_bp = stat_roy_bp
      end
      local unit_price = math.max(min_bid_price_milli, CTX.mul_bp(est_cost, margin_bp + roy_bp))

      if unit_price > 0
        and unit_price <= price_cap
        and sp0.hull_class == rfq_hull
        and (max_crew <= 0 or (sp0.crew_nominal or 0) <= max_crew)
      then
        local single_bay_cap = math.max(1, y.daily_labor_per_bay or 12)
        local total_daily_cap = math.max(1, single_bay_cap * math.max(1, y.slipway_bays or 1))
        local queue_wait = (y.backlog_labor or 0) // total_daily_cap
        local build_days = math.max(4, (eff_lh + single_bay_cap - 1) // single_bay_cap)
        local eff_days = build_days + (queue_wait // qty)

        if now_day + eff_days * qty <= deadline_day then
          if not t3_ready then
            t3_ready = true
            t3_eff = resolve_t3_ref_with_civ_floors(ctx.t3_ref, ctx.hull_class, ctx.is_warship)
            local max_boost_bp = CTX.clamp(ctx.max_boost_bp or 18500, rsy.t3_min_boost_bp, rsy.t3_max_boost_bp)
            local max_kin_bp = 10000 + ((max_boost_bp - 10000) * rsy.t3_kinematics_pct) // 100
            max_armor = mul_bp_floor(math.max(0, t3_eff.armor_milli or 0), max_boost_bp)
            max_fp = mul_bp_floor(math.max(0, t3_eff.firepower_milli or 0), max_boost_bp)
            max_pen = mul_bp_floor(math.max(0, t3_eff.penetration_milli or 0), max_boost_bp)
            max_hp = mul_bp_floor(math.max(0, t3_eff.max_hp_milli or 0), max_boost_bp)
            max_dv = mul_bp_floor(math.max(0, t3_eff.delta_v_milli or 0), max_kin_bp)
          end

          local smode = y.synth_mode or "clamp_t3"
          local armor = 0
          local fp = 0
          local pen = 0
          local hp = 0
          local dv = 0
          local eff_rel = sp0.reliability_bp or 8800
          local syn_override = nil

          if smode == "adapt_shared" then
            armor = math.min(sp0.armor_milli or 0, max_armor)
            fp = math.min(sp0.firepower_milli or 0, max_fp)
            dv = math.min(sp0.delta_v_milli or 0, max_dv)
            pen = math.min(sp0.penetration_milli or 0, max_pen)
            hp = math.min(sp0.max_hp_milli or 0, max_hp)
            local rel_mult = shared_rel_base + (raw_prof // shared_rel_div)
            local rel_bp = CTX.clamp(mul_bp_floor(sp0.reliability_bp or 8800, rel_mult), shared_rel_min, shared_rel_max)
            if rel_bp >= 0 then
              eff_rel = rel_bp
            end
          elseif smode == "static_baseline" then
            local spec_fit_bp = off_spec_fit
            if favored then
              spec_fit_bp = spec_entry.spec_fit_bp
            end
            local local_gen = math.min(rd_max_gen, math.max(1, y.local_tech_gen or 1))
            local own_gen_bp = (local_gen - 1) * 450
            local prof_bonus_bp = trunc_div(CTX.clamp(raw_prof - 6500, -800, 2400), 3)
            local total_boost_bp = CTX.clamp(
              10000 + spec_fit_bp + own_gen_bp + prof_bonus_bp + (y.best_subsystem_bonus_bp or 0),
              9000,
              18500
            )
            armor = math.min(mul_bp_floor(sp0.armor_milli or 0, total_boost_bp), max_armor)
            fp = math.min(mul_bp_floor(sp0.firepower_milli or 0, total_boost_bp), max_fp)
            dv = math.min(sp0.delta_v_milli or 0, max_dv)
            pen = math.min(mul_bp_floor(sp0.penetration_milli or 0, total_boost_bp), max_pen)
            hp = math.min(mul_bp_floor(sp0.max_hp_milli or 0, total_boost_bp), max_hp)
            local rel_bp = CTX.clamp(8600 + (raw_prof // 12), 8000, 9850)
            if rel_bp >= 0 then
              eff_rel = rel_bp
            end
          else
            syn_override = M.clamp_and_synthesize_regional_specs({
              mode = smode,
              hull_class = ctx.hull_class,
              is_warship = ctx.is_warship,
              t3_ref = ctx.t3_ref,
              max_boost_bp = ctx.max_boost_bp,
              specs = sp0,
              specialization = y.specialization,
              req_scale = req_scale,
              local_tech_gen = y.local_tech_gen,
              proficiency_bp = y.proficiency_bp,
              best_subsystem_bonus_bp = y.best_subsystem_bonus_bp,
            })
            armor = syn_override.armor_milli or 0
            fp = syn_override.firepower_milli or 0
            pen = syn_override.penetration_milli or 0
            hp = syn_override.max_hp_milli or 0
            dv = syn_override.delta_v_milli or 0
            if syn_override.reliability_bp ~= nil and syn_override.reliability_bp >= 0 then
              eff_rel = syn_override.reliability_bp
            end
          end

          if armor >= min_armor and fp >= min_fp and dv >= min_dv then
            local cap_util = armor * 2
              + fp * 3
              + pen
              + trunc_div(hp, 3)
              + dv * 14
              + (sp0.cargo_cap_milli or 0) * 2
              + eff_rel * 8
            local price_eff_bp = CTX.clamp(mul_div_trunc(ref_price, 10000, unit_price), 2000, 22000)
            local sched_days = math.max(min_sched_days, eff_days)
            local sched_eff_bp = CTX.clamp(mul_div_trunc(ref_days, 10000, sched_days), 3500, 15000)
            local score_prof_bp = CTX.clamp(raw_prof, 3500, 14500)
            local norm_cap = mul_div_trunc(cap_util, 10000, norm_denom)
            local s1 = mul_div_trunc(norm_cap, price_eff_bp, 10000)
            local s2 = mul_div_trunc(s1, sched_eff_bp, 10000)
            local raw_score = mul_div_trunc(s2, score_prof_bp, 10000)

            if raw_score > 0 then
              local yid = y.yard_id or ""
              if best_idx == nil
                or raw_score > best_raw_score
                or (raw_score == best_raw_score and yid < best_yard_id)
              then
                best_idx = i
                best_yard_id = yid
                best_eff_lh = eff_lh
                best_est_cost = est_cost
                best_unit_price = unit_price
                best_eff_days = eff_days
                best_raw_score = raw_score
                best_syn_override = syn_override
              end
            end
          end
        end
      end
    end

    if best_idx == nil then
      return { found = false }
    end

    local best_syn = best_syn_override
    if best_syn == nil then
      local wy = yards[best_idx]
      local wsp0 = nil
      if specs_pool and wy.specs_idx then
        wsp0 = specs_pool[wy.specs_idx]
      end
      if not wsp0 then
        wsp0 = wy.specs or {}
      end
      local wmode = wy.synth_mode or "clamp_t3"
      local wreq_scale = wy.req_scale or ctx_req_scale or "small"
      local wprof = wy.proficiency_bp or 6200
      if wmode == "adapt_shared" then
        local rel_mult = shared_rel_base + (wprof // shared_rel_div)
        best_syn = clamp_specs_t3_core(wsp0, t3_eff, ctx.max_boost_bp)
        best_syn.reliability_bp = CTX.clamp(mul_bp_floor(wsp0.reliability_bp or 8800, rel_mult), shared_rel_min, shared_rel_max)
      else
        local wspec_entry = sbon[wy.specialization or "escort_screen"]
        local wspec_fit_bp = off_spec_fit
        if wspec_entry ~= nil and wspec_entry.favored_scale == wreq_scale then
          wspec_fit_bp = wspec_entry.spec_fit_bp
        end
        local wlocal_gen = math.min(rd_max_gen, math.max(1, wy.local_tech_gen or 1))
        local wown_gen_bp = (wlocal_gen - 1) * 450
        local wprof_bonus_bp = trunc_div(CTX.clamp(wprof - 6500, -800, 2400), 3)
        local wtotal_boost_bp = CTX.clamp(
          10000 + wspec_fit_bp + wown_gen_bp + wprof_bonus_bp + (wy.best_subsystem_bonus_bp or 0),
          9000,
          18500
        )
        local wboosted_fp = mul_bp_floor(wsp0.firepower_milli or 0, wtotal_boost_bp)
        local wraw_boosted = {
          armor_milli = mul_bp_floor(wsp0.armor_milli or 0, wtotal_boost_bp),
          firepower_milli = wboosted_fp,
          kinetic_firepower_milli = wboosted_fp,
          thermal_firepower_milli = wsp0.thermal_firepower_milli or 0,
          missile_firepower_milli = wsp0.missile_firepower_milli or 0,
          penetration_milli = mul_bp_floor(wsp0.penetration_milli or 0, wtotal_boost_bp),
          max_hp_milli = mul_bp_floor(wsp0.max_hp_milli or 0, wtotal_boost_bp),
          pd_intercept_milli = wsp0.pd_intercept_milli or 0,
          delta_v_milli = wsp0.delta_v_milli or 0,
          accel_milli = wsp0.accel_milli or 0,
        }
        best_syn = clamp_specs_t3_core(wraw_boosted, t3_eff, ctx.max_boost_bp)
        best_syn.reliability_bp = CTX.clamp(8600 + (wprof // 12), 8000, 9850)
        best_syn.tech_quality_bp = math.max(0, wtotal_boost_bp - 10000)
      end
    end

    return {
      found = true,
      winner_idx = best_idx,
      synth = best_syn,
      eff_labor_hours = best_eff_lh,
      estimated_cost_milli = best_est_cost,
      unit_price_milli = best_unit_price,
      delivery_days_per_ship = best_eff_days,
      raw_score_bp = best_raw_score,
      award_score_bp = best_raw_score,
    }
  end

  -- `"yard_bid"` 模式
  local sbon = rsy.specialization_bonuses
  local smg = rsy.scale_margins_and_gains

  local mat_mult_bp = 10000
  if ctx.has_foundry and ctx.has_hitech then
    mat_mult_bp = rsy.local_mat_both_buildings_bp
  elseif ctx.has_foundry or ctx.has_hitech then
    mat_mult_bp = rsy.local_mat_one_building_bp
  end
  local bom_cost = CTX.mul_bp(ctx.raw_bom_cost_milli or 0, mat_mult_bp)

  local req_scale = ctx.req_scale or "small"
  local spec_key = ctx.specialization or "escort_screen"
  local spec_entry = sbon[spec_key]
  local spec_cost_mult_bp = 10000
  if spec_entry and spec_entry.favored_scale == req_scale then
    spec_cost_mult_bp = spec_entry.cost_mult_bp
  end

  local prof_bp = math.max(4000, ctx.proficiency_bp or 6200)
  local base_lh = ctx.base_labor_hours or 120
  local raw_eff_lh = math.max(
    40,
    (((base_lh * rsy.regional_labor_prof_num) // prof_bp) * spec_cost_mult_bp) // 10000
  )
  local time_scale_bp = CTX.clamp(ctx.ship_build_time_scale_bp or 10000, 500, 30000)
  local eff_lh = math.max(40, (raw_eff_lh * time_scale_bp) // 10000)

  local wage_cost = raw_eff_lh * rsy.regional_labor_wage_milli
  local est_cost = bom_cost + wage_cost

  local scale_cfg = smg[req_scale] or smg.small
  local margin_bp = scale_cfg.rfq_margin_bp
  local roy_bp = 0
  if ctx.uses_shared_tech then
    roy_bp = rsy.statutory_tech_royalty_bp
  end
  local unit_price = math.max(rsy.regional_min_bid_price_cr * 1000, CTX.mul_bp(est_cost, margin_bp + roy_bp))

  local rfq = ctx.rfq or {}
  if unit_price > (rfq.price_cap_milli or 0) then
    return { valid = false }
  end

  local single_bay_cap = math.max(1, ctx.daily_labor_per_bay or 12)
  local total_daily_cap = math.max(1, single_bay_cap * math.max(1, ctx.slipway_bays or 1))
  local queue_wait = (ctx.backlog_labor or 0) // total_daily_cap
  local build_days = math.max(4, (eff_lh + single_bay_cap - 1) // single_bay_cap)
  local qty = math.max(1, rfq.quantity or 1)
  local eff_days = build_days + (queue_wait // qty)

  if (ctx.now_day or 0) + eff_days * qty > (rfq.deadline_day or 0) then
    return { valid = false }
  end

  local raw_score = score_ship_bid_raw_core(
    ctx.specs or {},
    rfq,
    unit_price,
    eff_days,
    ctx.proficiency_bp or 6200
  )
  if raw_score <= 0 then
    return { valid = false }
  end

  return {
    valid = true,
    eff_labor_hours = eff_lh,
    estimated_cost_milli = est_cost,
    unit_price_milli = unit_price,
    delivery_days_per_ship = eff_days,
    raw_score_bp = raw_score,
    award_score_bp = raw_score,
  }
end

-- Atrophy tests are ordered. The daily delivery path bakes the same rows at startup.
local function atrophy_stage(atd, peak, idle, lost)
  for i = 1, #atd.stages do
    local row = atd.stages[i]
    if (not row.below or peak < atd[row.below])
        and (not row.idle or idle >= atd[row.idle])
        and (not row.lost or lost >= atd[row.lost]) then
      return row.stage
    end
  end
  error("incomplete atrophy table")
end

-- 9. 地方船厂创设、扩建、自主募兵、自主下单、月度研发突破、查封冲击与熟练度退化 (`regional_shipyards`)
function M.evaluate_regional_operations_and_month(ctx)
  local rsy = DATA.shipbuilding.vendors_and_regional_yards.regional_shipyards
  local smg = rsy.scale_margins_and_gains
  local atd = rsy.atrophy_and_decay
  local auo = rsy.autonomous_orders
  local mode = ctx.mode or "monthly_rd"

  if mode == "founding" then
    local total_d = ctx.total_districts or 0
    local has_foundry = ctx.has_foundry and true or false
    local has_hitech = ctx.has_hitech and true or false
    if total_d < rsy.min_districts and (not has_foundry) and (not has_hitech) then
      return { eligible = false }
    end

    local res_cr = rsy.gov_founding_reserve_cr
    if ctx.is_noble then
      res_cr = rsy.noble_founding_reserve_cr
    end
    local capex = rsy.founding_capex_cr * 1000
    if (ctx.sponsor_balance_milli or 0) < capex + res_cr * 1000 then
      return { eligible = false }
    end

    local h_mod2 = ctx.hash_mod2 or 0
    local h_mod4 = ctx.hash_mod4 or 0
    local spec = "escort_screen"
    if has_foundry and has_hitech then
      spec = "heavy_capital_shipbuilding"
    elseif has_foundry and total_d >= 6 then
      if h_mod2 == 0 then
        spec = "heavy_capital_shipbuilding"
      else
        spec = "cruiser_line"
      end
    elseif has_hitech then
      spec = "cruiser_line"
    elseif h_mod4 == 0 then
      spec = "merchant_logistics"
    end

    local start_scale = "small"
    if has_foundry and has_hitech and total_d >= rsy.founding_medium_min_districts then
      start_scale = "medium"
    end
    local small_prof = rsy.founding_other_small_prof_bp
    if spec == "escort_screen" then
      small_prof = rsy.founding_escort_small_prof_bp
    end

    local work_cap = rsy.founding_working_capital_cr * 1000
    local equip_cap = rsy.founding_equip_cr * 1000
    local wage_cap = capex - work_cap - equip_cap

    return {
      eligible = true,
      specialization = spec,
      start_scale = start_scale,
      slipway_bays = rsy.founding_slipway_bays,
      small_prof_bp = small_prof,
      medium_prof_bp = rsy.founding_medium_prof_bp,
      working_cap_milli = work_cap,
      equip_cap_milli = equip_cap,
      wage_cap_milli = wage_cap,
    }
  end

  if mode == "upgrade" then
    local cur_scale = ctx.max_yard_scale or "small"
    local total_d = ctx.total_districts or 0
    local has_foundry = ctx.has_foundry and true or false
    local has_hitech = ctx.has_hitech and true or false
    local spec = ctx.specialization or "escort_screen"

    local target_scale = ""
    local capex = 0
    if cur_scale == "small" then
      if total_d >= rsy.upgrade_medium_min_districts or has_foundry or has_hitech then
        target_scale = "medium"
        capex = rsy.upgrade_medium_capex_cr * 1000
      end
    elseif cur_scale == "medium" then
      local heavy_spec = (spec == "heavy_capital_shipbuilding") or (spec == "cruiser_line")
      local strong_ind = (total_d >= rsy.upgrade_capital_min_districts) or (has_foundry and has_hitech)
      if strong_ind and (heavy_spec or (ctx.medium_prof_bp or 4800) >= rsy.upgrade_capital_min_med_prof_bp) then
        target_scale = "capital"
        capex = rsy.upgrade_capital_capex_cr * 1000
      end
    end

    local yard_bal = ctx.yard_balance_milli or 0
    local cur_bays = ctx.slipway_bays or 2

    if target_scale ~= "" then
      local yard_avail = math.max(0, yard_bal - rsy.upgrade_yard_cash_reserve_cr * 1000)
      local spon_avail = 0
      if ctx.has_valid_sponsor then
        spon_avail = math.max(0, (ctx.sponsor_balance_milli or 0) - rsy.upgrade_sponsor_cash_reserve_cr * 1000)
      end
      if yard_avail + spon_avail >= capex then
        local from_yard = math.min(yard_avail, capex)
        local from_sponsor = capex - from_yard
        local steel = mul_bp_floor(capex, rsy.upgrade_steel_share_bp)
        local labor = capex - steel
        local seed_prof = 7000
        if target_scale == "medium" then
          if spec == "cruiser_line" or spec == "heavy_capital_shipbuilding" then
            seed_prof = 7400
          else
            seed_prof = 6400
          end
        elseif target_scale == "capital" then
          if spec == "heavy_capital_shipbuilding" then
            seed_prof = 8200
          else
            seed_prof = 6800
          end
        end
        return {
          action = "scale_upgrade",
          target_scale = target_scale,
          from_yard_milli = from_yard,
          from_sponsor_milli = from_sponsor,
          steel_milli = steel,
          labor_milli = labor,
          next_bays = math.min(rsy.upgrade_max_bays, cur_bays + 1),
          seed_prof_bp = seed_prof,
        }
      end
    elseif cur_bays < rsy.add_bay_max_bays then
      local bay_capex = rsy.add_bay_capex_cr * 1000
      if yard_bal >= bay_capex + rsy.add_bay_cash_reserve_cr * 1000
        and (ctx.active_jobs_count or 0) >= cur_bays
      then
        local steel = mul_bp_floor(bay_capex, rsy.add_bay_steel_share_bp)
        local labor = bay_capex - steel
        return {
          action = "add_bay",
          target_scale = cur_scale,
          from_yard_milli = bay_capex,
          from_sponsor_milli = 0,
          steel_milli = steel,
          labor_milli = labor,
          next_bays = cur_bays + 1,
          seed_prof_bp = 0,
        }
      end
    end

    return { action = "none" }
  end

  if mode == "troop_draft" then
    local tot = ctx.total_persons or 0
    if tot <= 0 then
      return { to_draft = 0, wage_cost_milli = 0 }
    end
    local at_war = ctx.at_war == true
    local buf_cr = at_war and (rsy.gov_draft_war_cash_buffer_cr or 110) or rsy.gov_draft_cash_buffer_cr
    local per_dist_res = rsy.gov_garrison_per_district_persons or 5000
    if ctx.is_noble then
      buf_cr = at_war and (rsy.noble_draft_war_cash_buffer_cr or 150) or rsy.noble_draft_cash_buffer_cr
      per_dist_res = rsy.noble_garrison_per_district_persons or 7500
    end

    local prot_bp = CTX.clamp(rsy.survival_workforce_floor_bp + (ctx.reserved_labor_bp or 2000), 2500, 9200)
    local prot_floor = mul_div_ceil_pos(tot, prot_bp, 10000)
    local draftable_civ = math.max(0, (ctx.civilian_persons or 0) - prot_floor)
    if draftable_civ < 1000 then
      return { to_draft = 0, wage_cost_milli = 0 }
    end

    -- Scale-invariant garrison demand derived from real districts, fortresses, local fleet crew, and war footing
    -- (never breaks when total civilian workforce scales 10x or experiences migration waves!).
    local used_dist = math.max(1, ctx.used_districts or 4)
    local fort_add = (ctx.has_fortress == true) and (rsy.fortress_garrison_persons or 15000) or 0
    local fleet_crew = math.max(0, ctx.local_fleet_crew_need or 0)
    local desired_res = used_dist * per_dist_res + fort_add + mul_div_ceil_pos(fleet_crew, 12000, 10000)
    if at_war then
      desired_res = mul_div_ceil_pos(desired_res, 15000, 10000)
    end
    local max_pop_share = mul_div_trunc(tot, rsy.max_local_garrison_pop_bp or 250, 10000)
    desired_res = math.min(desired_res, max_pop_share)
    local gap = math.max(0, desired_res - (ctx.active_reserve_and_training or 0))
    if gap < 1000 then
      return { to_draft = 0, wage_cost_milli = 0 }
    end

    local m_cap = mul_div_trunc(tot, ctx.max_monthly_draft_bp or 50, 10000)
    local rem_m_cap = math.max(0, m_cap - (ctx.monthly_drafted or 0))
    if rem_m_cap < 1000 then
      return { to_draft = 0, wage_cost_milli = 0 }
    end

    local spendable = math.max(0, (ctx.sponsor_balance_milli or 0) - buf_cr * 1000)
    local affordable = mul_div_trunc(spendable, 1000, rsy.training_cost_per_1k_milli)
    local raw_draft = math.min(
      gap,
      math.min(draftable_civ, math.min(rem_m_cap, math.min(affordable, rsy.max_monthly_local_draft_persons)))
    )
    local to_draft = (raw_draft // 1000) * 1000
    if to_draft < 1000 then
      return { to_draft = 0, wage_cost_milli = 0 }
    end
    local wage_cost = math.max(1000, mul_div_ceil_pos(to_draft, rsy.training_cost_per_1k_milli, 1000))

    return {
      to_draft = to_draft,
      wage_cost_milli = wage_cost,
      training_days = rsy.training_days,
      target_training_bp = rsy.target_training_bp,
    }
  end

  if mode == "sovereign_port_draft" then
    local shortfall = math.max(0, (ctx.shortfall_persons or 0) - (ctx.in_training_persons or 0))
    local rem_draft = math.min(rsy.sovereign_port_max_draft_persons, ((shortfall + 999) // 1000) * 1000)
    if rem_draft < 1000 then
      return { total_target = 0, allocations = {} }
    end
    local spendable = math.max(0, (ctx.treasury_balance_milli or 0) - rsy.sovereign_port_treasury_buffer_cr * 1000)
    local affordable = mul_div_trunc(spendable, 1000, rsy.training_cost_per_1k_milli)
    local planets = ctx.planets or {}
    local allocs = {}
    for i = 1, #planets do
      if rem_draft < 1000 or affordable < 1000 then
        break
      end
      local pl = planets[i]
      local tot = pl.total_persons or 0
      if tot > 0 then
        local m_cap = mul_div_trunc(tot, ctx.max_monthly_draft_bp or 50, 10000)
        local rem_m_cap = math.max(0, m_cap - (pl.monthly_drafted or 0))
        local prot_bp = rsy.survival_workforce_floor_bp + rsy.default_reserved_labor_bp
        local floor_p = mul_div_ceil_pos(tot, prot_bp, 10000)
        local avail_civ = math.max(0, (pl.civilian_persons or 0) - floor_p)
        local raw = math.min(rem_draft, math.min(affordable, math.min(rem_m_cap, avail_civ)))
        local take = (raw // 1000) * 1000
        if take >= 1000 then
          allocs[#allocs + 1] = {
            planet_id = pl.planet_id,
            take_persons = take,
          }
          rem_draft = rem_draft - take
          affordable = affordable - take
        end
      end
    end
    return {
      total_target = rem_draft,
      allocations = allocs,
    }
  end

  if mode == "local_quote" then
    local royalty = ctx.uses_shared_tech and rsy.statutory_tech_royalty_bp or 0
    local scale = CTX.clamp(ctx.ship_build_time_scale_bp or 10000, rsy.labor_time_min_bp, rsy.labor_time_max_bp)
    return {
      price_milli = math.max(auo.local_order_min_price_cr * 1000, CTX.mul_bp(ctx.estimated_cost_milli or 0, auo.local_order_margin_bp + royalty)),
      total_labor = math.max(rsy.min_order_labor, mul_bp_floor(ctx.labor_hours or 0, scale))
    }
  end

  if mode == "autonomous_order_plan" then
    local min_res_cr = auo.gov_min_reserve_after_cr
    if ctx.is_noble then
      min_res_cr = auo.noble_min_reserve_after_cr
    end
    local spendable = math.max(0, (ctx.sponsor_balance_milli or 0) - min_res_cr * 1000)
    local crew = ctx.ready_or_training or 0
    local pending = ctx.pending_jobs or 0
    local sust = CTX.clamp(
      (ctx.pop_persons or 0) // auo.persons_per_sustainable_ship,
      auo.min_sustainable_ships,
      auo.max_sustainable_ships
    )
    if spendable < auo.min_spendable_cr * 1000
      or crew < auo.min_ready_or_training_crew
      or pending >= auo.max_pending_jobs_per_planet
      or ((ctx.current_ships or 0) + pending) >= sust
    then
      return { eligible = false, desired_hulls = {} }
    end

    local desired = { "corvette" }
    if spendable >= auo.battleship_min_spendable_cr * 1000 and crew >= auo.battleship_min_crew then
      desired = { "battleship", "cruiser", "destroyer", "corvette" }
    elseif spendable >= auo.cruiser_min_spendable_cr * 1000 and crew >= auo.cruiser_min_crew then
      desired = { "cruiser", "destroyer", "corvette" }
    elseif spendable >= auo.destroyer_min_spendable_cr * 1000 and crew >= auo.destroyer_min_crew then
      desired = { "destroyer", "corvette" }
    end

    return {
      eligible = true,
      spendable_milli = spendable,
      desired_hulls = desired,
      local_order_margin_bp = auo.local_order_margin_bp,
      statutory_royalty_bp = rsy.statutory_tech_royalty_bp,
      local_order_min_price_milli = auo.local_order_min_price_cr * 1000,
      labor_wage_milli = rsy.regional_labor_wage_milli,
      house_deal_price_milli = math.min(spendable, auo.house_deal_max_price_cr * 1000),
      house_deal_expire_days = auo.house_deal_expire_days,
    }
  end

  if mode == "shutdown_shock" then
    local action = ctx.action or "shutdown"
    local cur_g = ctx.cur_grievance_bp or 0
    local cur_loy = ctx.cur_loyalty_bp or 5000
    local cur_stab = ctx.cur_stability_bp or 7000
    local cur_hap = ctx.cur_happiness_bp or 7000
    local cur_crime = ctx.cur_crime_bp or 1000

    if action == "shutdown" then
      return {
        next_grievance_bp = CTX.clamp(cur_g + rsy.shutdown_grievance_add_bp, rsy.shutdown_grievance_min_bp, 10000),
        next_loyalty_bp = CTX.clamp(cur_loy + rsy.shutdown_gov_loyalty_delta_bp, 0, 10000),
        next_stability_bp = CTX.clamp(cur_stab + rsy.shutdown_stability_delta_bp, 0, 10000),
        next_happiness_bp = CTX.clamp(cur_hap + rsy.shutdown_happiness_delta_bp, 0, 10000),
        next_crime_bp = CTX.clamp(cur_crime + rsy.shutdown_crime_delta_bp, 0, 10000),
      }
    elseif action == "reopen" then
      return {
        next_grievance_bp = math.max(0, cur_g - rsy.reopen_grievance_sub_bp),
        next_loyalty_bp = CTX.clamp(cur_loy + rsy.reopen_gov_loyalty_delta_bp, 0, 10000),
        next_stability_bp = CTX.clamp(cur_stab + rsy.reopen_stability_delta_bp, 0, 10000),
        next_happiness_bp = CTX.clamp(cur_hap + rsy.reopen_happiness_delta_bp, 0, 10000),
        next_crime_bp = cur_crime,
      }
    else
      -- "monthly_ongoing"
      local base_g = cur_g
      if not ctx.had_grievance_entry then
        base_g = rsy.shutdown_grievance_min_bp
      end
      return {
        next_grievance_bp = math.min(10000, base_g + rsy.monthly_shutdown_grievance_add_bp),
        next_loyalty_bp = CTX.clamp(cur_loy - rsy.monthly_shutdown_loyalty_sub_bp, 0, 10000),
        next_stability_bp = CTX.clamp(cur_stab - rsy.monthly_shutdown_stability_sub_bp, 0, 10000),
        next_happiness_bp = cur_hap,
        next_crime_bp = cur_crime,
      }
    end
  end

  if mode == "proficiency_and_atrophy" then
    local target = ctx.target or "imperial"
    local max_prof = rsy.proficiency_defaults_bp.max_proficiency_bp
    local scales = ctx.scales or {}
    local out_scales = {}

    for i = 1, #scales do
      local s = scales[i]
      local cur_p = s.prof_bp or 6200
      local cur_idle = s.idle_months or 0
      local next_p = cur_p
      local next_idle = cur_idle

      if target == "imperial" then
        if (s.deliveries or 0) > 0 or s.is_active then
          next_idle = 0
          if s.is_active and (s.deliveries or 0) == 0 then
            next_p = math.min(max_prof, cur_p + atd.imperial_active_monthly_gain_bp)
          end
        else
          next_idle = cur_idle + 1
          if next_idle >= atd.imperial_idle_decay_start_months then
            local dec = atd.imperial_idle_decay_normal_bp
            if next_idle >= atd.imperial_idle_decay_heavy_months then
              dec = atd.imperial_idle_decay_heavy_bp
            end
            next_p = math.max(atd.imperial_min_prof_bp, cur_p - dec)
          end
        end
      else
        -- "regional"
        if (s.deliveries or 0) > 0 or s.is_active or ctx.is_shutdown then
          if ctx.is_shutdown then
            next_p = math.max(atd.regional_shutdown_min_prof_bp, cur_p - atd.regional_shutdown_monthly_decay_bp)
          else
            next_idle = 0
          end
        else
          next_idle = cur_idle + 1
          if next_idle >= atd.regional_idle_decay_start_months then
            next_p = math.max(atd.regional_idle_min_prof_bp, cur_p - atd.regional_idle_decay_bp)
          end
        end
      end

      out_scales[i] = {
        scale = s.scale,
        next_prof_bp = next_p,
        next_idle_months = next_idle,
      }
    end

    local stage = "healthy"
    if target == "imperial" then
      local med_p = rsy.proficiency_defaults_bp.imperial_medium
      local cap_p = rsy.proficiency_defaults_bp.imperial_capital
      local med_i = 0
      local cap_i = 0
      for i = 1, #out_scales do
        local entry_s = out_scales[i]
        if entry_s.scale == "medium" then
          med_p = entry_s.next_prof_bp
          med_i = entry_s.next_idle_months
        elseif entry_s.scale == "capital" then
          cap_p = entry_s.next_prof_bp
          cap_i = entry_s.next_idle_months
        end
      end
      stage = atrophy_stage(atd, math.max(cap_p, med_p), math.max(cap_i, med_i), ctx.lost_main_contracts or 0)
    end

    return {
      scales = out_scales,
      atrophy_stage = stage,
    }
  end

  if mode == "refresh_atrophy_only" then
    local p = rsy.proficiency_defaults_bp
    local peak = math.max(ctx.cap_prof_bp or p.imperial_capital, ctx.med_prof_bp or p.imperial_medium)
    local idle = math.max(ctx.cap_idle_months or 0, ctx.med_idle_months or 0)
    return { atrophy_stage = atrophy_stage(atd, peak, idle, ctx.lost_main_contracts or 0) }
  end

  -- `"monthly_rd"` 模式
  local scale_mult = 1
  if ctx.max_yard_scale == "medium" then
    scale_mult = 2
  elseif ctx.max_yard_scale == "capital" then
    scale_mult = 3
  end
  local rd_fee = rsy.rd_fee_per_scale_cr * 1000 * scale_mult
  local yard_ok = (ctx.yard_balance_milli or 0) >= rd_fee + rsy.rd_yard_cash_reserve_cr * 1000
  local spon_ok = ctx.has_valid_sponsor
    and ((ctx.sponsor_balance_milli or 0) >= rd_fee + rsy.rd_sponsor_cash_reserve_cr * 1000)
  local payer = "none"
  if yard_ok then
    payer = "yard"
  elseif spon_ok then
    payer = "sponsor"
  end
  if payer == "none" then
    return { funded = false }
  end

  local base_pts = rsy.rd_base_pts_milli
    + scale_mult * rsy.rd_per_scale_pts_milli
    + (ctx.slipway_bays or 1) * rsy.rd_per_bay_pts_milli
    + (ctx.total_districts or 0) * rsy.rd_per_district_pts_milli
    + (ctx.has_academy and rsy.rd_academy_pts_milli or 0)
    + (ctx.has_hitech and rsy.rd_hitech_pts_milli or 0)
    + (ctx.has_foundry and rsy.rd_foundry_pts_milli or 0)
  local rd_bp_gain = math.max(rsy.rd_min_bp_gain, base_pts // rsy.rd_bp_gain_div)

  local next_prog = (ctx.cur_rd_progress_milli or 0) + base_pts
  local trigger = false
  if next_prog >= rsy.rd_breakthrough_threshold_milli then
    next_prog = next_prog - rsy.rd_breakthrough_threshold_milli
    trigger = true
  end

  local capped_gen = math.min(rsy.rd_max_local_tech_gen, (ctx.local_tech_gen or 1) + 1)
  local q_bonus_bp = math.min(
    rsy.rd_breakthrough_max_bonus_bp,
    rsy.rd_breakthrough_base_bonus_bp + capped_gen * rsy.rd_breakthrough_per_gen_bonus_bp
  )
  local mult_bp = 10000 + (q_bonus_bp // 2)
  local dv_mult_bp = 10000 + (q_bonus_bp // 4)

  return {
    funded = true,
    payer = payer,
    rd_fee_milli = rd_fee,
    base_pts_milli = base_pts,
    rd_bp_gain = rd_bp_gain,
    next_progress_milli = next_prog,
    trigger_breakthrough = trigger,
    capped_gen = capped_gen,
    quality_bonus_bp = q_bonus_bp,
    mult_bp = mult_bp,
    dv_mult_bp = dv_mult_bp,
  }
end

return M
