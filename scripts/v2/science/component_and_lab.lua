-- StarCompany V2 28 种部件工程规格合成、客观物理 FoM、科学实验室月度拟合与三档科研探针推荐 (`scripts/v2/science/component_and_lab.lua`)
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

local function scale_val(base, bp)
  return CTX.mul_div_round(base, bp, 10000)
end

local function lookup_process(process_id)
  local procs = DATA.physics.subtypes_and_fitting.processes
  if process_id and procs[process_id] then
    return procs[process_id]
  end
  return procs.proc_standard
end

local function material_grade_for_bp(char_bp)
  local mg = DATA.physics.subtypes_and_fitting.material_grades
  if char_bp >= mg.grade4_bp then
    return 4
  elseif char_bp >= mg.grade3_bp then
    return 3
  elseif char_bp >= mg.grade2_bp then
    return 2
  else
    return 1
  end
end

local function compute_sweet_spot_bp(domain_index, has_best_sample, best_sample_tuning_bp)
  local cfg = DATA.physics.subtypes_and_fitting.law_and_spec_curves
  if has_best_sample then
    return CTX.clamp(best_sample_tuning_bp or 5200, cfg.sweet_spot_min_bp, cfg.sweet_spot_max_bp)
  end
  local raw = cfg.sweet_spot_prior_base_bp + (domain_index or 0) * cfg.sweet_spot_prior_step_bp
  return CTX.clamp(raw, cfg.sweet_spot_prior_min_bp, cfg.sweet_spot_max_bp)
end

local function compute_uncertainty_band_bp(fit_precision_bp)
  local cfg = DATA.physics.subtypes_and_fitting.law_and_spec_curves
  local fit = CTX.clamp(fit_precision_bp or 3000, 0, 10000)
  local rem = 10000 - fit
  return math.max(cfg.uncertainty_band_min_bp, (rem * cfg.uncertainty_band_pct) // 100)
end

local function compute_safe_intensity_bp(mat_char_bp, process_id)
  local cfg = DATA.physics.subtypes_and_fitting.law_and_spec_curves
  local proc = lookup_process(process_id)
  local char_bp = CTX.clamp(mat_char_bp or 3800, 0, 10000)
  local base_ceil = cfg.safe_intensity_base_bp + (char_bp * cfg.safe_intensity_char_pct) // 100 + proc.safe_intensity_bonus_bp
  return CTX.clamp(base_ceil, cfg.safe_intensity_min_bp, cfg.safe_intensity_max_bp)
end

local function compute_prior_law_yield_bp(sweet_bp, intensity_bp, tuning_bp)
  local cfg = DATA.physics.subtypes_and_fitting.law_and_spec_curves
  local inten = CTX.clamp(intensity_bp or 2400, cfg.law_yield_min_inten_bp, 10000)
  local tune = CTX.clamp(tuning_bp or 5000, 0, 10000)

  local eff_inten = math.max(cfg.law_yield_eff_floor_bp, inten)
  local base_gain = cfg.law_yield_base_gain_bp
    + ((eff_inten - cfg.law_yield_eff_floor_bp) * cfg.law_yield_linear_pct) // 100
    + CTX.isqrt(eff_inten) * cfg.law_yield_sqrt_mult
  local scaled_gain = CTX.mul_div_round(base_gain, cfg.law_yield_slope_bp, 10000)

  local diff = math.abs(tune - sweet_bp)
  local res_raw = cfg.law_yield_res_peak_bp
    - ((diff * diff) // cfg.law_yield_res_quad_div)
    - (diff // cfg.law_yield_res_lin_div)
  local res_mult_bp = CTX.clamp(res_raw, cfg.law_yield_res_min_bp, cfg.law_yield_res_peak_bp)

  local over_knee = math.max(0, inten - cfg.law_yield_knee_bp)
  local knee_turb_bp = 0
  if over_knee > 0 then
    knee_turb_bp = math.min(
      cfg.law_yield_turb_max_bp,
      (over_knee * (diff + cfg.law_yield_turb_offset_bp)) // cfg.law_yield_turb_div
    )
  end

  local raw_yield = CTX.mul_div_round(scaled_gain, res_mult_bp, 10000) - knee_turb_bp
  return CTX.clamp(raw_yield, cfg.law_yield_min_bp, cfg.law_yield_max_bp)
end

-- 1. 经典物理先验/经验曲线与安全工作强度估算 (`estimated_law_sweet_spot_bp / compute_law_yield_bp / sample_law_curve_for_view`)
function M.evaluate_law_prior_and_curve(ctx)
  local cfg = DATA.physics.subtypes_and_fitting.law_and_spec_curves
  local sweet = compute_sweet_spot_bp(ctx.domain_index or 0, ctx.has_best_sample, ctx.best_sample_tuning_bp)
  local band = compute_uncertainty_band_bp(ctx.fit_precision_bp or 3000)
  local safe_inten = compute_safe_intensity_bp(ctx.mat_characterization_bp or 3800, ctx.process_id or "proc_standard")
  local y_bp = compute_prior_law_yield_bp(sweet, ctx.intensity_bp or 2400, ctx.tuning_bp or sweet)

  local pts = {}
  if ctx.include_curve then
    local x = cfg.curve_view_x_start_bp
    while x <= cfg.curve_view_x_end_bp do
      local pred = compute_prior_law_yield_bp(sweet, x, sweet)
      local regime_scale_bp = cfg.curve_view_regime_base_bp + (x * cfg.curve_view_regime_x_pct) // 100
      local local_err = CTX.mul_div_round(band, regime_scale_bp, 10000)
      pts[#pts + 1] = {
        intensity_bp = x,
        predicted_yield_bp = pred,
        lower_bound_bp = math.max(cfg.curve_view_min_lower_bp, pred - local_err),
        upper_bound_bp = pred + local_err,
      }
      x = x + cfg.curve_view_x_step_bp
    end
  end

  return {
    estimated_sweet_spot_bp = sweet,
    uncertainty_band_bp = band,
    estimated_safe_intensity_bp = safe_inten,
    law_yield_bp = y_bp,
    curve_points = pts,
  }
end

local function eval_scaled_field(scaled_cfg, eff_perf_bp)
  if not scaled_cfg then
    return nil
  end
  return CTX.clamp(scale_val(scaled_cfg.base, eff_perf_bp), scaled_cfg.min, scaled_cfg.max)
end

-- 2. 7 大类 28 子类部件纯整数工程规格与 BOM 合成器 (`corp_science::evaluate_component_specs_with_outcome`)
function M.evaluate_component_specs(ctx)
  local sf = DATA.physics.subtypes_and_fitting
  local cfg = sf.law_and_spec_curves
  local cat_key = ctx.category or "thruster"
  local cat_tbl = sf.subtypes[cat_key] or sf.subtypes.thruster

  local req_sub = ctx.subtype or cat_tbl.default_subtype
  if cat_tbl.aliases and cat_tbl.aliases[req_sub] then
    req_sub = cat_tbl.aliases[req_sub]
  end
  local entry = cat_tbl.entries[req_sub] or cat_tbl.entries[cat_tbl.default_subtype]

  local inten = CTX.clamp(ctx.intensity_bp or 2400, cfg.law_yield_min_inten_bp, 10000)
  local tune = CTX.clamp(ctx.tuning_bp or 5000, 0, 10000)
  local mat_fam = ctx.material_family or "superalloy"
  local proc_id = ctx.process_id or "proc_standard"
  local proc = lookup_process(proc_id)

  local yield_bp = 10000
  if ctx.has_outcome then
    yield_bp = CTX.clamp(ctx.measured_y_bp or 10000, cfg.law_yield_min_bp, cfg.law_yield_max_bp)
  elseif ctx.has_fitted_pred then
    yield_bp = CTX.clamp(ctx.fitted_y_bp or 10000, cfg.law_yield_min_bp, cfg.law_yield_max_bp)
  else
    local sweet = compute_sweet_spot_bp(ctx.law_domain_index or 0, ctx.has_best_sample, ctx.best_sample_tuning_bp)
    yield_bp = compute_prior_law_yield_bp(sweet, inten, tune)
  end

  local mat_char = CTX.clamp(ctx.mat_characterization_bp or 3800, 0, 10000)
  local law_fit = CTX.clamp(ctx.law_fit_precision_bp or 3000, 0, 10000)
  local safe_ceil = compute_safe_intensity_bp(mat_char, proc_id)
  local over_stress = math.max(0, inten - safe_ceil)

  local fam_mass_pct = cfg.other_material_mass_bonus_pct
  if mat_fam == "nanocomposite" then
    fam_mass_pct = cfg.nanocomposite_mass_bonus_pct
  end
  local fam_mass_bonus = (mat_char * fam_mass_pct) // 100
  local eff_mass_bp = math.max(cfg.min_eff_mass_bp, proc.mass_bp - fam_mass_bonus)
  local eff_perf_bp = CTX.clamp(scale_val(yield_bp, proc.perf_bp), cfg.min_eff_perf_bp, cfg.max_eff_perf_bp)

  local stress_heat_mult_bp = 10000 + (over_stress * cfg.stress_heat_num) // cfg.stress_heat_den
  local base_heat_term = cfg.prior_heat_base_bp + (inten * cfg.prior_heat_inten_pct) // 100
  if ctx.has_outcome then
    base_heat_term = CTX.clamp(ctx.measured_heat_bp or 10000, cfg.obs_heat_min_bp, cfg.obs_heat_max_bp)
  end
  local eff_heat_bp = scale_val(scale_val(base_heat_term, proc.heat_bp), stress_heat_mult_bp)

  local base_rel = cfg.base_rel_const_bp
    + (mat_char * cfg.base_rel_mat_pct) // 100
    + (law_fit * cfg.base_rel_law_pct) // 100
    + proc.rel_delta_bp
  local stress_rel_pen = (over_stress * cfg.stress_rel_pen_num) // cfg.stress_rel_pen_den
  local obs_instab_pen = 0
  if ctx.has_outcome then
    local instab = math.max(0, (ctx.measured_instability_bp or 0) - cfg.obs_instab_rel_floor_bp)
    local inst_pen = (instab * cfg.obs_instab_rel_num) // cfg.obs_instab_rel_den
    local fail_pen = 0
    if (ctx.failure_code or 0) ~= 0 then
      fail_pen = cfg.obs_failure_rel_pen_bp
    end
    obs_instab_pen = inst_pen + fail_pen
  end
  local reliability_bp = CTX.clamp(
    base_rel - stress_rel_pen - obs_instab_pen,
    cfg.min_component_rel_bp,
    cfg.max_component_rel_bp
  )
  if entry.reliability_sub_bp then
    reliability_bp = math.max(0, reliability_bp - entry.reliability_sub_bp)
  end

  local mass_milli = scale_val(entry.mass_milli or 10000, eff_mass_bp)
  local thrust_milli = 0
  if entry.thrust_milli then
    thrust_milli = scale_val(entry.thrust_milli, eff_perf_bp)
  end
  local isp_milli = 0
  if entry.isp_milli then
    isp_milli = scale_val(entry.isp_milli, eff_perf_bp)
  end
  local power_gen_milli = 0
  if entry.power_gen_milli then
    power_gen_milli = scale_val(entry.power_gen_milli, eff_perf_bp)
  end
  local power_draw_milli = entry.power_draw_milli or 0
  if entry.power_draw_inten_div and entry.power_draw_inten_div > 0 then
    local pd_bp = (entry.power_draw_inten_base_bp or 8500) + trunc_div(inten, entry.power_draw_inten_div)
    power_draw_milli = scale_val(power_draw_milli, pd_bp)
  end
  local heat_gen_milli = 0
  if entry.heat_gen_milli then
    heat_gen_milli = scale_val(entry.heat_gen_milli, eff_heat_bp)
  end
  local heat_diss_milli = 0
  if entry.heat_diss_milli then
    heat_diss_milli = scale_val(entry.heat_diss_milli, eff_perf_bp)
  end
  local armor_milli = 0
  if entry.armor_milli then
    armor_milli = scale_val(entry.armor_milli, eff_perf_bp)
  end
  local hp_bonus_milli = 0
  if entry.hp_bonus_milli then
    hp_bonus_milli = scale_val(entry.hp_bonus_milli, eff_perf_bp)
  end
  local struct_cap_bonus_milli = 0
  if entry.struct_cap_bonus_milli then
    struct_cap_bonus_milli = scale_val(entry.struct_cap_bonus_milli, eff_perf_bp)
  end
  local firepower_milli = 0
  if entry.firepower_milli then
    firepower_milli = scale_val(entry.firepower_milli, eff_perf_bp)
  end
  local penetration_milli = 0
  if entry.penetration_milli then
    penetration_milli = scale_val(entry.penetration_milli, eff_perf_bp)
  end
  local pd_intercept_milli = 0
  if entry.pd_intercept_milli then
    pd_intercept_milli = scale_val(entry.pd_intercept_milli, eff_perf_bp)
  end
  local fuel_cap_milli = 0
  if entry.fuel_cap_milli then
    fuel_cap_milli = scale_val(entry.fuel_cap_milli, eff_perf_bp)
  end
  local cargo_cap_milli = entry.cargo_cap_fixed_milli or 0
  if entry.cargo_cap_milli then
    cargo_cap_milli = scale_val(entry.cargo_cap_milli, eff_perf_bp)
  end

  local kinetic_resist_bp = eval_scaled_field(entry.kinetic_resist_scaled, eff_perf_bp) or (entry.kinetic_resist_bp or 0)
  local thermal_resist_bp = eval_scaled_field(entry.thermal_resist_scaled, eff_perf_bp) or (entry.thermal_resist_bp or 0)
  local evasion_bp = eval_scaled_field(entry.evasion_scaled, eff_perf_bp) or (entry.evasion_bp or 0)
  local accuracy_bonus_bp = eval_scaled_field(entry.accuracy_scaled, eff_perf_bp) or (entry.accuracy_bonus_bp or 0)
  local crew_reduction_bp = eval_scaled_field(entry.crew_reduction_scaled, eff_perf_bp) or (entry.crew_reduction_bp or 0)
  local ew_power_bp = eval_scaled_field(entry.ew_power_scaled, eff_perf_bp) or (entry.ew_power_bp or 0)
  local ew_resist_bp = entry.ew_resist_bp or 0
  local screen_bonus_bp = entry.screen_bonus_bp or 0
  local burst_capacity_bp = entry.burst_capacity_bp or 0
  local supply_save_bp = eval_scaled_field(entry.supply_save_scaled, eff_perf_bp) or 0
  local damage_control_bp = eval_scaled_field(entry.damage_control_scaled, eff_perf_bp) or 0
  local fleet_cmd_bp = eval_scaled_field(entry.fleet_cmd_scaled, eff_perf_bp) or 0
  local mining_yield_bp = eval_scaled_field(entry.mining_yield_scaled, eff_perf_bp) or 0
  local colony_speed_bp = eval_scaled_field(entry.colony_speed_scaled, eff_perf_bp) or 0

  local bom_acc = {}
  if entry.bom_milli then
    for res, base_m in spairs(entry.bom_milli) do
      local q = math.max(cfg.min_unit_bom_milli, scale_val(base_m, proc.bom_bp))
      bom_acc[res] = (bom_acc[res] or 0) + q
    end
  end
  if entry.superconductor_extra_bom_milli and mat_fam == "superconductor" then
    local extra_q = math.max(cfg.min_unit_bom_milli, scale_val(entry.superconductor_extra_bom_milli, proc.bom_bp))
    bom_acc.superconductors = (bom_acc.superconductors or 0) + extra_q
  end
  local bom_lines = {}
  for res, q in spairs(bom_acc) do
    bom_lines[#bom_lines + 1] = {
      resource_id = res,
      qty_milli = q,
    }
  end

  local unit_labor_hours = math.max(cfg.min_unit_labor_hours, scale_val(entry.base_labor or 12, proc.labor_bp))

  local mass_bonus_bp = CTX.clamp(10000 - eff_mass_bp, cfg.inno_mass_bonus_min_bp, cfg.inno_mass_bonus_max_bp)
  local rel_bonus_bp = CTX.clamp(reliability_bp - cfg.inno_rel_ref_bp, cfg.inno_rel_bonus_min_bp, cfg.inno_rel_bonus_max_bp)
  local innovation_score_bp = CTX.clamp(
    eff_perf_bp + trunc_div(mass_bonus_bp, 2) + trunc_div(rel_bonus_bp, 2),
    cfg.min_innovation_score_bp,
    cfg.max_innovation_score_bp
  )

  return {
    mass_milli = mass_milli,
    power_gen_milli = power_gen_milli,
    power_draw_milli = power_draw_milli,
    heat_gen_milli = heat_gen_milli,
    heat_diss_milli = heat_diss_milli,
    thrust_milli = thrust_milli,
    isp_milli = isp_milli,
    armor_milli = armor_milli,
    hp_bonus_milli = hp_bonus_milli,
    struct_cap_bonus_milli = struct_cap_bonus_milli,
    firepower_milli = firepower_milli,
    penetration_milli = penetration_milli,
    pd_intercept_milli = pd_intercept_milli,
    screen_bonus_bp = screen_bonus_bp,
    cargo_cap_milli = cargo_cap_milli,
    fuel_cap_milli = fuel_cap_milli,
    mining_yield_bp = mining_yield_bp,
    colony_speed_bp = colony_speed_bp,
    crew_reduction_bp = crew_reduction_bp,
    kinetic_resist_bp = kinetic_resist_bp,
    thermal_resist_bp = thermal_resist_bp,
    evasion_bp = evasion_bp,
    accuracy_bonus_bp = accuracy_bonus_bp,
    ew_power_bp = ew_power_bp,
    ew_resist_bp = ew_resist_bp,
    damage_control_bp = damage_control_bp,
    fleet_cmd_bp = fleet_cmd_bp,
    burst_capacity_bp = burst_capacity_bp,
    supply_save_bp = supply_save_bp,
    reliability_bp = reliability_bp,
    innovation_score_bp = innovation_score_bp,
    unit_labor_hours = unit_labor_hours,
    bom_lines = bom_lines,
  }
end

-- 3. 7 大类双物理路线客观品质因数计算 (`corp_science::compute_component_physical_fom_bp`)
function M.compute_component_physical_fom_bp(ctx)
  local f = DATA.physics.subtypes_and_fitting.fom_formulas
  local cat = ctx.category or "thruster"
  local mass_t = math.max(1, math.max(f.min_mass_milli, ctx.mass_milli or f.min_mass_milli) // 1000)
  local raw_route_bp = 10000

  if cat == "thruster" then
    local isp_idx = (math.max(0, ctx.isp_milli or 0) * 10000) // f.thruster_isp_ref
    local thrust_per_ton = math.max(0, ctx.thrust_milli or 0) // mass_t
    local thrust_idx = (thrust_per_ton * 10000) // f.thruster_thrust_per_ton_ref
    local high_isp = (isp_idx * f.thruster_primary_weight_pct + thrust_idx * f.thruster_secondary_weight_pct) // 100
    local high_thrust = (thrust_idx * f.thruster_primary_weight_pct + isp_idx * f.thruster_secondary_weight_pct) // 100
    raw_route_bp = math.max(high_isp, high_thrust)
  elseif cat == "hull_shell" then
    local stiff_num = math.max(0, ctx.struct_cap_bonus_milli or 0)
      + math.max(0, ctx.hp_bonus_milli or 0) * f.hull_stiff_hp_mult
    local stiff_idx = (stiff_num * 10000) // (mass_t * f.hull_stiff_per_ton_ref)
    local max_res = math.max(ctx.kinetic_resist_bp or 0, ctx.thermal_resist_bp or 0)
    local tough_num = math.max(0, ctx.armor_milli or 0) * f.hull_tough_armor_mult
      + math.max(0, ctx.hp_bonus_milli or 0)
      + max_res * f.hull_tough_resist_mult
    local tough_idx = (tough_num * 10000) // f.hull_tough_ref
    raw_route_bp = math.max(stiff_idx, tough_idx)
  elseif cat == "reactor" then
    local net_pwr = math.max(
      f.reactor_min_net_pwr,
      math.max(0, ctx.power_gen_milli or 0) * f.reactor_pwr_mult
        - math.max(0, ctx.heat_gen_milli or 0) * f.reactor_heat_mult
        + (ctx.burst_capacity_bp or 0) * f.reactor_burst_mult
    )
    raw_route_bp = (net_pwr * 10000) // (mass_t * f.reactor_per_ton_ref)
  elseif cat == "radiator" then
    local cool = math.max(0, ctx.heat_diss_milli or 0) + (ctx.burst_capacity_bp or 0) * f.radiator_burst_mult
    raw_route_bp = (cool * 10000) // (mass_t * f.radiator_per_ton_ref)
  elseif cat == "weapon" then
    local fp = math.max(0, ctx.firepower_milli or 0)
    local kin_idx = ((fp + math.max(0, ctx.penetration_milli or 0)) * 10000) // f.weapon_kin_ref
    local beam_num = fp
      + math.max(0, ctx.pd_intercept_milli or 0) * f.weapon_pd_mult
      + math.max(0, ctx.accuracy_bonus_bp or 0) * f.weapon_acc_mult
    local beam_idx = (beam_num * 10000) // f.weapon_beam_pd_ref
    raw_route_bp = math.max(kin_idx, beam_idx)
  elseif cat == "control" then
    local auto_excess = math.max(
      0,
      (ctx.crew_reduction_bp or 0) * f.control_auto_crew_mult
        + math.max(0, ctx.accuracy_bonus_bp or 0) * f.control_auto_acc_mult
        - f.control_auto_floor
    )
    local auto_idx = 10000 + (auto_excess * f.control_gain_num) // f.control_gain_den
    local ew_excess = math.max(
      0,
      (ctx.ew_power_bp or 0) * f.control_ew_mult
        + math.max(0, ctx.ew_resist_bp or 0) * f.control_ew_mult
        - f.control_ew_floor
    )
    local ew_idx = 10000 + (ew_excess * f.control_gain_num) // f.control_gain_den
    raw_route_bp = math.max(auto_idx, ew_idx)
  else
    -- "cabin"
    local col_equiv = ((ctx.colony_speed_bp or 0) * f.cabin_colony_pct) // 100
    local bio_base = math.max(ctx.supply_save_bp or 0, col_equiv)
    local bio_idx = 10000 + (math.max(0, bio_base - f.cabin_bio_floor) * f.cabin_bio_gain_num) // f.cabin_bio_gain_den
    local dc_excess = math.max(
      0,
      (ctx.damage_control_bp or 0) * f.cabin_dc_mult
        + (ctx.fleet_cmd_bp or 0) * f.cabin_cmd_mult
        - f.cabin_dc_floor
    )
    local dc_idx = 10000 + (dc_excess * f.cabin_dc_gain_num) // f.cabin_dc_gain_den
    local cargo_idx = (math.max(0, ctx.cargo_cap_milli or 0) * 10000) // f.cabin_cargo_ref
    raw_route_bp = math.max(bio_idx, math.max(dc_idx, cargo_idx))
  end

  local rel_clamped = CTX.clamp((ctx.reliability_bp or f.rel_ref_bp) - f.rel_ref_bp, f.rel_delta_min_bp, f.rel_delta_max_bp)
  local rel_adj = trunc_div(rel_clamped, f.rel_adj_div)
  local combined = math.max(f.min_fom_bp, raw_route_bp + rel_adj)
  local fom_bp = combined
  if combined > 10000 then
    local excess = combined - 10000
    local mapped = 10000 + (excess * f.asymptote_headroom_bp) // (excess + f.asymptote_half_excess_bp)
    fom_bp = CTX.clamp(mapped, 10000, f.max_fom_bp)
  end
  return { fom_bp = fom_bp }
end

-- 4. 实验室月度定律/材料拟合推进、台架/探针增益与开放专利版税 (`corp_science::settle_science_and_patents_month / estimate_patent_monthly_royalty`)
function M.evaluate_lab_monthly_and_royalties(ctx)
  local lr = DATA.physics.subtypes_and_fitting.lab_and_royalties
  local mode = ctx.mode or "monthly_lab"

  if mode == "estimate_royalty" then
    if not ctx.is_open_license then
      return { base_royalty_milli = 0, pact_mult_bp = 10000, eff_royalty_milli = 0 }
    end
    local excess = math.max(0, (ctx.innovation_score_bp or 10000) - 10000)
    local base_milli = lr.royalty_base_milli + excess * lr.royalty_per_excess_bp_milli
    local doc_bp = 10000
    if ctx.is_patent_syndicate then
      doc_bp = lr.patent_syndicate_mult_bp
    end
    local base_roy = CTX.mul_div_round(base_milli, doc_bp, 10000)
    local pact_bonus = math.min(lr.royalty_max_pact_bonus_bp, math.max(0, ctx.trade_pacts or 0) * lr.royalty_per_trade_pact_bp)
    local pact_mult_bp = 10000 + pact_bonus
    return {
      base_royalty_milli = base_roy,
      pact_mult_bp = pact_mult_bp,
      eff_royalty_milli = CTX.mul_bp(base_roy, pact_mult_bp),
    }
  end

  if mode == "bench_or_probe_gains" then
    local kind = ctx.event_kind or "bench"
    local law_fit = CTX.clamp(ctx.law_fit_bp or 3000, 0, 10000)
    local mat_char = CTX.clamp(ctx.mat_char_bp or 3800, 0, 10000)
    local law_rem = 10000 - law_fit
    local mat_rem = 10000 - mat_char

    local law_gain = 0
    local mat_gain = 0
    if kind == "bench" then
      local skunk_pct = 100
      if ctx.is_skunkworks then
        skunk_pct = lr.bench_skunkworks_gain_pct
      end
      law_gain = math.min(law_rem, ((lr.bench_law_base_gain_bp + law_rem // lr.bench_law_rem_div) * skunk_pct) // 100)
      mat_gain = math.min(mat_rem, ((lr.bench_mat_base_gain_bp + mat_rem // lr.bench_mat_rem_div) * skunk_pct) // 100)
    elseif kind == "probe" then
      law_gain = math.min(law_rem, lr.probe_law_base_gain_bp + law_rem // lr.probe_law_rem_div)
      mat_gain = math.min(mat_rem, lr.probe_mat_base_gain_bp + mat_rem // lr.probe_mat_rem_div)
    else
      -- "sea_trial"
      law_gain = math.min(law_rem, lr.sea_trial_law_base_gain_bp + law_rem // lr.sea_trial_law_rem_div)
    end

    local next_law = law_fit + law_gain
    local next_mat = mat_char + mat_gain
    local emp_boost = lr.bench_emp_boost_base_bp
      + (next_law // lr.bench_emp_boost_law_div)
      + (next_mat // lr.bench_emp_boost_mat_div)
    local next_emp_fit = math.min(10000, (ctx.prev_emp_fit_bp or 0) + emp_boost)

    return {
      law_gain_bp = law_gain,
      mat_gain_bp = mat_gain,
      next_law_fit_bp = next_law,
      next_mat_char_bp = next_mat,
      next_mat_grade = material_grade_for_bp(next_mat),
      next_emp_fit_bp = next_emp_fit,
    }
  end

  -- `"monthly_lab"`
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local open_w = cpl.openness_to_lab_vel_bp or 3500
  local ip_w = cpl.property_registry_ip_guard_bp or 3500
  local nov_bp = ctx.novelty_openness_bp or 5000
  local edu_open = ctx.edu_openness_bp or 0
  local ort_bp = ctx.orthodoxy_convergence_bp or 0
  local res_bp = ctx.researcher_bp or 200
  local rt_kpi = ctx.research_talent_kpi_bp or 10000
  local has_peer = ctx.has_peer_review_autonomy == true
  -- Open epistemology, novelty openness, researcher strata & peer-reviewed ResearchAndTalent accelerate lab velocity;
  -- strong doctrinal orthodoxy slightly dampens heterodox breakthrough speed (two-sided trade-off!).
  local lab_soc_bp = CTX.clamp(
    10000
      + (((nov_bp - 5000) + edu_open - (ort_bp // 2) + (rt_kpi - 10000) + (has_peer and 1000 or 0) + (res_bp - 200) * 2) * open_w) // 15000,
    7000,
    15000
  )

  local doc_bp = 10000
  if ctx.is_skunkworks then
    doc_bp = lr.skunkworks_sci_mult_bp
  end

  local paid_basic = math.max(0, ctx.paid_basic_milli or 0)
  local e_cat_bp = 10000
  if ctx.energy_catalyst then
    e_cat_bp = lr.energy_catalyst_mult_bp
  end

  local out_laws = {}
  local laws = ctx.laws or {}
  for i = 1, #laws do
    local l = laws[i]
    local cur_fit = CTX.clamp(l.fit_bp or 3000, 0, 10000)
    local next_fit = cur_fit
    if paid_basic > 0 then
      local dom_spend = (paid_basic * math.max(0, l.weight_bp or 0)) // 10000
      if dom_spend > 0 then
        local raw_vel = CTX.isqrt(dom_spend)
        local vel = scale_val(scale_val(scale_val(raw_vel, doc_bp), e_cat_bp), lab_soc_bp)
        local cap = math.min(10000, lr.basic_armchair_base_bp + math.max(0, l.emp_tests or 0) * lr.basic_armchair_per_test_bp)
        if cur_fit < cap then
          next_fit = math.min(cap, cur_fit + vel)
        elseif cur_fit < 10000 then
          local crawl = math.max(lr.basic_crawl_min_bp, vel // lr.basic_crawl_div)
          next_fit = math.min(10000, cur_fit + crawl)
        end
      end
    end
    out_laws[i] = { next_fit_bp = next_fit }
  end

  local paid_mat = math.max(0, ctx.paid_mat_milli or 0)
  local out_mats = {}
  local mats = ctx.materials or {}
  for i = 1, #mats do
    local m = mats[i]
    local cur_char = CTX.clamp(m.char_bp or 3800, 0, 10000)
    local next_char = cur_char
    if paid_mat > 0 then
      local fam_spend = (paid_mat * math.max(0, m.weight_bp or 0)) // 10000
      if fam_spend > 0 then
        local m_cat_bp = 10000
        if m.has_catalyst then
          m_cat_bp = lr.material_catalyst_mult_bp
        end
        local raw_vel = CTX.isqrt(fam_spend)
        local vel = scale_val(scale_val(scale_val(raw_vel, doc_bp), m_cat_bp), lab_soc_bp)
        local cap = math.min(10000, lr.material_armchair_base_bp + math.max(0, m.emp_tests or 0) * lr.material_armchair_per_test_bp)
        if cur_char < cap then
          next_char = math.min(cap, cur_char + vel)
        elseif cur_char < 10000 then
          local crawl = math.max(lr.material_crawl_min_bp, vel // lr.material_crawl_div)
          next_char = math.min(10000, cur_char + crawl)
        end
      end
    end
    out_mats[i] = {
      next_char_bp = next_char,
      next_grade = material_grade_for_bp(next_char),
    }
  end

  -- Audited property registry guards proprietary IP against unauthorized NPC tech diffusion;
  -- weak IP protection accelerates catch-up diffusion to local/regional shipyards.
  local ip_guard_bp = (ctx.has_property_registry == true and ip_w or 0) + (ctx.has_corp_cross_audit == true and (ip_w // 2) or 0)
  local diff_mult_bp = CTX.clamp(10000 - ip_guard_bp, 4500, 10000)
  local raw_diff = math.min(
    lr.max_npc_tech_diffusion_bp,
    math.max(0, ctx.open_mature_count or 0) * lr.diffusion_per_mature_bp
  )
  local diff_bp = CTX.mul_bp(raw_diff, diff_mult_bp)

  return {
    laws = out_laws,
    materials = out_mats,
    npc_tech_diffusion_bp = diff_bp,
  }
end

-- 5. 三档经验拟合科研探针推荐评分 (`corp_science::project_cosmic_domain_slice` -> 保守/平衡/前沿)
function M.recommend_three_tier_probes(ctx)
  local fit = DATA.physics.subtypes_and_fitting.fitting
  local bp_one = fit.bp_one
  local slice_x2 = ctx.slice_x2_bp or 5000
  local cands = ctx.candidates or {}

  -- 1) 保守探针 (`p_fail_est_bp <= 2500`, 最大化 `mul_bp(y - unc/2, 10000 - p_fail_est)`)
  local cons_def = ctx.cons_def_pred or {}
  local cons_x1 = fit.conservative_default_x1_bp
  local cons_x2 = slice_x2
  local cons_y = cons_def.y_bp or bp_one
  local cons_unc = cons_def.uncertainty_bp or fit.unobserved_uncertainty_bp
  local cons_fail = cons_def.p_fail_est_bp or fit.failure_prior_f_bp
  local cons_score = math.mininteger

  for i = 1, #cands do
    local c = cands[i]
    if c.p_fail_est_bp <= fit.conservative_max_fail_bp then
      local surv = math.max(0, bp_one - c.p_fail_est_bp)
      local sc = CTX.mul_bp(c.y_bp - trunc_div(c.uncertainty_bp, fit.conservative_unc_div), surv)
      if sc > cons_score then
        cons_score = sc
        cons_x1 = c.x1_bp
        cons_x2 = c.x2_bp
        cons_y = c.y_bp
        cons_unc = c.uncertainty_bp
        cons_fail = c.p_fail_est_bp
      end
    end
  end

  -- 2) 平衡探针（优先待验证高阶反常假说靶点，否则存活折算 UCB）
  local bal_def = ctx.bal_def_pred or {}
  local bal_x1 = fit.balanced_default_x1_bp
  local bal_x2 = slice_x2
  local bal_y = bal_def.y_bp or bp_one
  local bal_unc = bal_def.uncertainty_bp or fit.unobserved_uncertainty_bp
  local bal_fail = bal_def.p_fail_est_bp or fit.failure_prior_f_bp
  local bal_rat = "存活折算期望收益与探索平衡点"

  local used_confirm = false
  if ctx.has_pending and (ctx.pending_fail_lower_bp or 10000) < fit.balanced_confirm_max_fail_lower_bp then
    used_confirm = true
    bal_x1 = ctx.pending_x1_bp or bal_x1
    bal_x2 = ctx.pending_x2_bp or bal_x2
    bal_y = ctx.pending_y_bp or bal_y
    bal_unc = ctx.pending_unc_bp or bal_unc
    bal_fail = ctx.pending_fail_est_bp or bal_fail
    bal_rat = "确认待验证高阶反常假说靶点"
  end

  if not used_confirm then
    local bal_score = math.mininteger
    for i = 1, #cands do
      local c = cands[i]
      local surv = math.max(0, bp_one - c.p_fail_est_bp)
      local gate = math.max(0, bp_one - trunc_div(fit.gate_fail_num * c.p_fail_lower_bp, fit.gate_fail_den))
      local sc = CTX.mul_bp(c.y_bp, surv) + CTX.mul_bp(trunc_div(c.uncertainty_bp, fit.balanced_unc_div), gate)
      if sc > bal_score then
        bal_score = sc
        bal_x1 = c.x1_bp
        bal_x2 = c.x2_bp
        bal_y = c.y_bp
        bal_unc = c.uncertainty_bp
        bal_fail = c.p_fail_est_bp
      end
    end
  end

  -- 3) 前沿探针（避开保守与平衡靶点，奖励高不确定度探索与新邻域覆盖）
  local front_def = ctx.front_def_pred or {}
  local front_x1 = fit.frontier_default_x1_bp
  local front_x2 = slice_x2
  local front_y = front_def.y_bp or bp_one
  local front_unc = front_def.uncertainty_bp or fit.unobserved_uncertainty_bp
  local front_fail = front_def.p_fail_est_bp or fit.failure_prior_f_bp
  local front_score = math.mininteger

  for i = 1, #cands do
    local c = cands[i]
    local dup_cons = (c.x1_bp == cons_x1) and (c.x2_bp == cons_x2)
    local dup_bal = (c.x1_bp == bal_x1) and (c.x2_bp == bal_x2)
    if (not dup_cons) and (not dup_bal) then
      local surv = math.max(0, bp_one - c.p_fail_est_bp)
      local gate = math.max(0, bp_one - trunc_div(fit.gate_fail_num * c.p_fail_lower_bp, fit.gate_fail_den))
      local novel_bonus = 0
      if not c.has_novel_cov then
        novel_bonus = CTX.mul_bp(fit.frontier_novel_bonus_bp, gate)
      end
      local sc = CTX.mul_bp(c.y_bp, surv) + CTX.mul_bp(c.uncertainty_bp * fit.frontier_unc_mult, gate) + novel_bonus
      if sc > front_score then
        front_score = sc
        front_x1 = c.x1_bp
        front_x2 = c.x2_bp
        front_y = c.y_bp
        front_unc = c.uncertainty_bp
        front_fail = c.p_fail_est_bp
      end
    end
  end

  return {
    probes = {
      {
        tier = "conservative",
        x1_bp = cons_x1,
        x2_bp = cons_x2,
        expected_yield_bp = cons_y,
        uncertainty_bp = cons_unc,
        p_fail_est_bp = cons_fail,
        rationale = "低失稳风险高把握保守试车点",
      },
      {
        tier = "balanced",
        x1_bp = bal_x1,
        x2_bp = bal_x2,
        expected_yield_bp = bal_y,
        uncertainty_bp = bal_unc,
        p_fail_est_bp = bal_fail,
        rationale = bal_rat,
      },
      {
        tier = "frontier",
        x1_bp = front_x1,
        x2_bp = front_x2,
        expected_yield_bp = front_y,
        uncertainty_bp = front_unc,
        p_fail_est_bp = front_fail,
        rationale = "高信息增益未知前沿探针（受失稳下界门控）",
      },
    },
  }
end

return M
