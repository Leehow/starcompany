-- StarCompany V2 海军部蓝图推销非作弊评审 AI、舰队涌现可持续性、不确定度与海试裁定公式
-- (`scripts/v2/shipbuilding/admiralty_pitch.lua`)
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

local function scale_pos_bp(val, mult_bp)
  local r = CTX.mul_bp(val, mult_bp)
  if r < 1 then
    r = 1
  end
  return r
end

local function fmt_milli_str(raw)
  local sign = ""
  local abs_v = raw
  if raw < 0 then
    sign = "-"
    abs_v = -raw
  end
  local whole = abs_v // 1000
  local frac = (abs_v % 1000) // 10
  return string.format("%s%d.%02d", sign, whole, frac)
end

local function fmt_bp_pct_str(bp)
  local sign = ""
  local abs_v = bp
  if bp < 0 then
    sign = "-"
    abs_v = -bp
  elseif bp > 0 then
    sign = "+"
  end
  local whole = abs_v // 100
  local frac = (abs_v % 100) // 10
  return string.format("%s%d.%d%%", sign, whole, frac)
end

local function fmt_bp_unsigned_pct_str(bp)
  local abs_v = bp
  if abs_v < 0 then
    abs_v = 0
  end
  local whole = abs_v // 100
  local frac = (abs_v % 100) // 10
  return string.format("%d.%d%%", whole, frac)
end

local function capability_score_from_specs(sp)
  local w = DATA.shipbuilding.pitch_and_admiralty.capability_score_weights
  local fire = math.max(0, sp.firepower_milli or 0)
  local armor = math.max(0, sp.armor_milli or 0)
  local hp_div = math.max(1, w.hp_div)
  local hp_scaled = math.max(0, sp.max_hp_milli or 0) // hp_div
  local dv = math.max(0, sp.delta_v_milli or 0)
  local pen = math.max(0, sp.penetration_milli or 0)
  local pd_ew = math.max(0, sp.pd_intercept_milli or 0) + (sp.ew_power_bp or 0) * w.ew_mult
  return fire * w.firepower_w
    + armor * w.armor_w
    + hp_scaled * w.hp_w
    + dv * w.dv_w
    + pen * w.pen_w
    + pd_ew * w.pd_ew_w
end

-- 1. 舰船综合战力评分 (`compute_ship_capability_score`)
function M.compute_ship_capability_score(ctx)
  return {
    score = capability_score_from_specs(ctx),
  }
end

local function hull_burden_and_demo(sus, profile_key, embarked, food_p, energy_p, alloys_p)
  local hp = sus.hull_profiles[profile_key]
  if hp == nil then
    hp = sus.hull_profiles["small"]
  end
  local persons = math.max(embarked, hp.min_persons)
  local demo_fp = math.max(persons, hp.footprint_floor_persons)
  local stipend_milli = hp.stipend_cr * 1000
  local port_supply = hp.food_units * food_p + hp.energy_units * energy_p + hp.alloys_units * alloys_p
  local reserve_milli = hp.drydock_reserve_cr * 1000
  return stipend_milli + port_supply + reserve_milli, demo_fp
end

-- 2. 无硬编码上限的涌现式海军财政与人口承载力评估 (`evaluate_emergent_naval_sustainability`)
function M.evaluate_emergent_naval_sustainability(ctx)
  local sus = DATA.shipbuilding.pitch_and_admiralty.sustainability
  local pitch_cfg = DATA.economy.peacetime_and_pitch.pitch

  local at_war = ctx.at_war == true
  local base_tax_rev = math.max(ctx.raw_tax_and_tariff_milli or 0, sus.min_base_tax_rev_cr * 1000)
  local floor_milli = math.max(0, pitch_cfg.treasury_surplus_floor_cr) * 1000
  local treasury_surplus = math.max(0, (ctx.treasury_milli or 0) - floor_milli)
  local amort_months = math.max(1, pitch_cfg.treasury_amortize_months)
  local reserve_flow = idiv_trunc(treasury_surplus, amort_months)
  local recurring_rev = base_tax_rev + reserve_flow

  local naval_share_bp = pitch_cfg.peacetime_naval_revenue_share_bp
  if at_war then
    naval_share_bp = pitch_cfg.wartime_naval_revenue_share_bp
  end
  local sustainable_budget = CTX.mul_bp(recurring_rev, naval_share_bp)

  local food_p = math.max(ctx.food_price_milli or 0, sus.min_food_price_cr * 1000)
  local energy_p = math.max(ctx.energy_price_milli or 0, sus.min_energy_price_cr * 1000)
  local alloys_p = math.max(ctx.alloys_price_milli or 0, sus.min_alloys_price_cr * 1000)

  local target_profile = ctx.target_profile or "small"
  local current_fleet_burden = 0
  local current_scale_burden = 0
  local current_scale_demo = 0

  local ships = ctx.active_ships or {}
  for i = 1, #ships do
    local sh = ships[i]
    local pk = sh.profile_key or "small"
    local b_cost, demo_fp = hull_burden_and_demo(sus, pk, sh.embarked_persons or 0, food_p, energy_p, alloys_p)
    local hull_burden = b_cost + (sh.sla_milli or 0)
    current_fleet_burden = current_fleet_burden + hull_burden
    local match_scale = sh.counts_for_target == true
    if sh.counts_for_target == nil then
      match_scale = (pk == target_profile)
    end
    if match_scale then
      current_scale_burden = current_scale_burden + hull_burden
      current_scale_demo = current_scale_demo + demo_fp
    end
  end

  local contracts = ctx.pending_contracts or {}
  for i = 1, #contracts do
    local pc = contracts[i]
    local lots = pc.pending_lots or 0
    if lots > 0 then
      local pk = pc.profile_key or "small"
      local b_cost, demo_fp = hull_burden_and_demo(sus, pk, 0, food_p, energy_p, alloys_p)
      b_cost = b_cost + (pc.sla_milli or 0)
      local tot_b = b_cost * lots
      current_fleet_burden = current_fleet_burden + tot_b
      local match_scale = pc.counts_for_target == true
      if pc.counts_for_target == nil then
        match_scale = (pk == target_profile)
      end
      if match_scale then
        current_scale_burden = current_scale_burden + tot_b
        current_scale_demo = current_scale_demo + demo_fp * lots
      end
    end
  end

  local raw_marg, marginal_demo = hull_burden_and_demo(sus, target_profile, 0, food_p, energy_p, alloys_p)
  local marginal_burden = raw_marg + (ctx.rep_base_sla_milli or 0)
  local projected_fleet_burden = current_fleet_burden + marginal_burden
  local projected_scale_burden = current_scale_burden + marginal_burden

  local t_prof = sus.hull_profiles[target_profile] or sus.hull_profiles["small"]
  local scale_budget_ceiling = CTX.mul_bp(sustainable_budget, t_prof.budget_ceiling_share_bp)
  local total_persons = ctx.total_empire_persons or 0
  local demo_ceiling = (total_persons * t_prof.demo_ceiling_share_bp) // 10000
  local refit_roi_bp = t_prof.refit_roi_ratio_bp

  local fiscal_ok = (projected_fleet_burden <= sustainable_budget)
    and (projected_scale_burden <= scale_budget_ceiling)
  local demo_ok = (current_scale_demo + marginal_demo) <= demo_ceiling

  local can_sustain = fiscal_ok and demo_ok
  if target_profile == "small" then
    can_sustain = projected_fleet_burden <= CTX.mul_bp(sustainable_budget, sus.small_hull_budget_flex_bp)
  end

  return {
    recurring_monthly_revenue_milli = recurring_rev,
    sustainable_naval_monthly_budget_milli = sustainable_budget,
    current_fleet_monthly_burden_milli = current_fleet_burden,
    projected_scale_monthly_burden_milli = projected_scale_burden,
    sustainable_scale_monthly_ceiling_milli = scale_budget_ceiling,
    current_scale_demographic_footprint = current_scale_demo,
    marginal_hull_demographic_footprint = marginal_demo,
    sustainable_demographic_ceiling = demo_ceiling,
    modernization_refit_roi_ratio_bp = refit_roi_bp,
    can_sustain_additional_hull = can_sustain,
  }
end

-- 3. 公开技术族初始不确定度计算 (`compute_public_pitch_uncertainty`)
function M.compute_public_pitch_uncertainty(ctx)
  local cu = DATA.shipbuilding.pitch_and_admiralty.coupling_and_uncertainty
  local min_unc = CTX.clamp(ctx.min_family_uncertainty_bp or 150, 50, cu.calibrated_uncertainty_max_bp)
  if ctx.has_calibrated == true then
    return {
      uncertainty_bp = CTX.clamp(ctx.calibrated_bp or min_unc, min_unc, cu.calibrated_uncertainty_max_bp),
    }
  end

  local base_unc = math.max(min_unc, ctx.default_family_uncertainty_bp or 1400)
  if (ctx.law_count or 0) > 0 then
    local avg_band = idiv_trunc(ctx.sum_law_band_bp or 0, ctx.law_count)
    local div_l = math.max(1, cu.law_band_div)
    base_unc = CTX.clamp(idiv_trunc(avg_band, div_l) + cu.law_band_offset_bp, cu.law_band_min_bp, cu.law_band_max_bp)
  end

  local proc_id = ctx.process_id or "proc_standard"
  if proc_id == "proc_budget_cast" then
    base_unc = math.min(cu.budget_cast_unc_cap_bp, base_unc + cu.budget_cast_unc_add_bp)
  elseif proc_id == "proc_mil_spec" then
    base_unc = math.max(cu.mil_spec_unc_floor_bp, base_unc - cu.mil_spec_unc_sub_bp)
  end

  local per_tb = math.max(0, ctx.per_testbed_reduction_bp or 0)
  local cap_bp = math.max(0, ctx.testbed_reduction_cap_bp or 0)
  local full_m = math.max(1, cu.testbed_full_tenure_months)
  local match_div = math.max(1, cu.testbed_comp_match_div)
  local tb_disc = 0
  local testbeds = ctx.testbeds or {}
  for i = 1, #testbeds do
    local tb = testbeds[i]
    local tenure_m = math.min(tb.cumulative_test_months or 0, full_m)
    local tenure_d = (per_tb * tenure_m) // full_m
    local match_d = 0
    if tb.comp_matches == true then
      match_d = per_tb // match_div
    end
    local single_d = math.min(per_tb, tenure_d + match_d)
    tb_disc = math.min(cap_bp, tb_disc + single_d)
  end
  if tb_disc > 0 then
    base_unc = math.max(min_unc, base_unc - tb_disc)
  end

  return {
    uncertainty_bp = base_unc,
  }
end

-- 4. 慢节奏项目排期与垄断毛利核心定价 (`compute_program_build_schedule_core`)
function M.compute_program_build_schedule_core(ctx)
  local sp = DATA.shipbuilding.pitch_and_admiralty.schedule_and_pricing
  local sf = DATA.shipbuilding.shipbuilding_formulas.bare_hull_outfitting
  local time_scale_bp = CTX.clamp(ctx.ship_build_time_scale_bp or 10000, 500, 30000)
  local daily_labor = math.max(1, ctx.daily_labor or 1)

  local scaled_labor = math.max(
    sp.min_scaled_labor_hours,
    ((ctx.bp_labor_hours or 240) * time_scale_bp) // 10000
  )
  local skey = ctx.scale_key or "small"
  local sc = sp.scale_schedule[skey] or sp.scale_schedule["small"]
  local scale_min_days = math.max(sc.floor_days, (sc.base_min_days * time_scale_bp) // 10000)
  local series_slipway_days = math.max(scale_min_days, (scaled_labor + daily_labor - 1) // daily_labor)

  local proto_pct = math.max(1, sf.prototype_bare_hull_labor_pct)
  local proto_labor = math.max(sp.min_prototype_drydock_labor, (scaled_labor * proto_pct) // 100)
  local prototype_drydock_days = math.max(
    sp.min_prototype_drydock_days,
    (proto_labor + daily_labor - 1) // daily_labor
  )

  local bom_cost = ctx.bom_cost_milli or 0
  if bom_cost <= 0 then
    bom_cost = math.max(ctx.estimated_cost_milli or 0, sp.min_bom_fallback_cr * 1000)
  end
  local workshop_overhead = CTX.mul_bp(bom_cost, sp.workshop_overhead_bp)
  local slipway_opex = (ctx.daily_berth_opex_milli or 0) * series_slipway_days
  local direct_cost = bom_cost + workshop_overhead + slipway_opex

  local cap_score = ctx.cap_score or 1
  local base_score = math.max(1, ctx.base_score or 1)
  local gain_raw = math.max(0, cap_score - base_score)
  local tech_premium_bp = CTX.clamp(
    (gain_raw * sp.tech_premium_scale_bp) // base_score,
    0,
    sp.tech_premium_cap_bp
  )

  local den = math.max(1, sc.tech_premium_den)
  local monopoly_markup_bp = sc.base_markup_bp + (tech_premium_bp * sc.tech_premium_num) // den
  local min_margin_cr = sc.min_series_margin_cr or sp.min_series_margin_cr
  local series_price = math.max(
    direct_cost + min_margin_cr * 1000,
    CTX.mul_bp(direct_cost, monopoly_markup_bp)
  )
  local series_profit = math.max(0, series_price - direct_cost)
  local profit_per_day = series_profit // math.max(1, series_slipway_days)

  return {
    structural_sections = sc.structural_sections,
    series_slipway_days = series_slipway_days,
    prototype_drydock_days = prototype_drydock_days,
    estimated_direct_cost_milli = direct_cost,
    tech_premium_bp = tech_premium_bp,
    monopoly_markup_bp = monopoly_markup_bp,
    monopoly_series_unit_price_milli = series_price,
    net_profit_per_slipway_day_milli = profit_per_day,
  }
end

-- 5. 100% 非作弊海军部蓝图推销评审 AI (`evaluate_pitch_for_admiralty`)
function M.evaluate_pitch_for_admiralty(ctx)
  local ae = DATA.shipbuilding.pitch_and_admiralty.admiralty_eval
  local base_pol = DATA.economy.peacetime_and_pitch.pitch
  local pol = ctx.policy or base_pol

  if ctx.seller_has_berth ~= true then
    return {
      decision = "reject",
      reason = "海军部装备局驳回：船厂尚未建成对应级别「"
        .. tostring(ctx.yard_scale_label_zh or "总装船坞")
        .. "」泊位，无法承接该原型舰合拢施工。",
    }
  end

  local cred_lo = math.min(pol.min_corp_credibility_bp, pol.max_corp_credibility_bp)
  local cred_hi = math.max(cred_lo, pol.max_corp_credibility_bp)
  local cred = CTX.clamp(ctx.corp_credibility_bp or pol.default_corp_credibility_bp, cred_lo, cred_hi)
  local min_unc = CTX.clamp(pol.min_family_uncertainty_bp, 50, ae.max_eval_uncertainty_bp)
  local unc = CTX.clamp(ctx.uncertainty_bp or pol.default_family_uncertainty_bp, min_unc, ae.max_eval_uncertainty_bp)

  local raw_skep = idiv_trunc(unc * (ae.skepticism_cred_pivot_bp - cred), 10000)
  local skepticism_discount_bp = CTX.clamp(raw_skep, 0, ae.max_skepticism_discount_bp)
  local keep_bp = 10000 - skepticism_discount_bp

  local pred = ctx.predicted_specs or {}
  local adj_specs = {
    firepower_milli = scale_pos_bp(pred.firepower_milli or 0, keep_bp),
    delta_v_milli = scale_pos_bp(pred.delta_v_milli or 0, keep_bp),
    armor_milli = scale_pos_bp(pred.armor_milli or 0, keep_bp),
    max_hp_milli = scale_pos_bp(pred.max_hp_milli or 0, keep_bp),
    penetration_milli = pred.penetration_milli or 0,
    pd_intercept_milli = pred.pd_intercept_milli or 0,
    ew_power_bp = pred.ew_power_bp or 0,
  }

  local own = ctx.own_best_class_specs or {}
  local own_score = math.max(1, capability_score_from_specs(own))
  local adj_score = capability_score_from_specs(adj_specs)
  local gen_gain_bp = idiv_trunc((adj_score - own_score) * 10000, own_score)

  local own_fp = own.firepower_milli or 0
  local own_dv = own.delta_v_milli or 0
  local own_arm = own.armor_milli or 0
  local riv_fp = ctx.rival_max_firepower_milli or 0
  local riv_dv = ctx.rival_max_dv_milli or 0
  local riv_arm = ctx.rival_max_armor_milli or 0

  local rival_leads_fire_bp = 0
  if own_fp > 0 then
    rival_leads_fire_bp = idiv_trunc((riv_fp - own_fp) * 10000, own_fp)
  end
  local rival_leads_dv_bp = 0
  if own_dv > 0 then
    rival_leads_dv_bp = idiv_trunc((riv_dv - own_dv) * 10000, own_dv)
  end
  local rival_leads_armor_bp = 0
  if own_arm > 0 then
    rival_leads_armor_bp = idiv_trunc((riv_arm - own_arm) * 10000, own_arm)
  end
  local max_rival_lead_bp = math.max(rival_leads_fire_bp, math.max(rival_leads_dv_bp, rival_leads_armor_bp))

  local gap_den = math.max(1, ae.rival_gap_close_fraction_den)
  local closes_fire = (rival_leads_fire_bp >= ae.rival_lead_trigger_bp)
    and (adj_specs.firepower_milli >= own_fp + idiv_trunc(riv_fp - own_fp, gap_den))
  local closes_dv = (rival_leads_dv_bp >= ae.rival_lead_trigger_bp)
    and (adj_specs.delta_v_milli >= own_dv + idiv_trunc(riv_dv - own_dv, gap_den))
  local closes_armor = (rival_leads_armor_bp >= ae.rival_lead_trigger_bp)
    and (adj_specs.armor_milli >= own_arm + idiv_trunc(riv_arm - own_arm, gap_den))
  local closes_rival_tech_gap = (closes_fire or closes_dv or closes_armor)
    and (gen_gain_bp >= ae.rival_gap_min_gen_gain_bp)

  local veteran_aging_bonus = ((ctx.oldest_class_age_months or 0) >= ae.veteran_aging_months)
    and (gen_gain_bp >= ae.veteran_aging_min_gain_bp)
  local gen_threshold_bp = pol.peacetime_generational_gain_threshold_bp
  local has_generational_gain = gen_gain_bp >= gen_threshold_bp

  if ctx.fleet_count_is_full == true
    and (not has_generational_gain)
    and (not closes_rival_tech_gap)
    and (not veteran_aging_bonus)
  then
    return {
      decision = "reject",
      reason = "海军部评审驳回：现役舰队编制已满，该方案经信誉("
        .. fmt_bp_unsigned_pct_str(cred)
        .. ")与不确定度(±"
        .. fmt_bp_unsigned_pct_str(unc)
        .. ")折算后较现役同级舰有效代差仅 "
        .. fmt_bp_pct_str(gen_gain_bp)
        .. "（低于 "
        .. fmt_bp_pct_str(gen_threshold_bp)
        .. " 跨代立项红线），且未形成对列强的反代差突破，拒绝重复盲目造新壳。",
    }
  end

  local at_war = ctx.at_war == true
  if (not at_war) and gen_gain_bp < ae.inferior_reject_gain_bp then
    return {
      decision = "reject",
      reason = "海军部评审驳回：信誉折算综合战力较现役基准倒退 "
        .. fmt_bp_pct_str(gen_gain_bp)
        .. "，不符合列装技术标准。",
    }
  end

  local days_per_month = ctx.days_per_month or 30
  local daily_supply = math.max(ae.min_daily_supply_milli, pred.supply_per_day_milli or 0)
  local monthly_supply_est = (daily_supply * days_per_month) // 10
  local fiscal_cap = ctx.monthly_net_fiscal_capacity_milli or 0
  if (not at_war) and monthly_supply_est > CTX.mul_bp(fiscal_cap, ae.supply_fiscal_cap_share_bp) then
    return {
      decision = "reject",
      reason = "海军部财政司驳回：全寿命预计月补给开销 ("
        .. fmt_milli_str(monthly_supply_est)
        .. " Cr/月) 超出国库月度净财力余量 ("
        .. fmt_milli_str(fiscal_cap)
        .. " Cr/月)。",
    }
  end

  local gain_clamped = CTX.clamp(gen_gain_bp, 0, ae.cap_mult_gain_cap_bp)
  local cap_mult_bp = 10000 + idiv_trunc(gain_clamped, math.max(1, ae.cap_mult_gain_div))
  if closes_rival_tech_gap then
    cap_mult_bp = cap_mult_bp + ae.cap_mult_rival_gap_bonus_bp
  end
  if at_war then
    cap_mult_bp = cap_mult_bp + ae.cap_mult_war_bonus_bp
  end
  cap_mult_bp = CTX.clamp(cap_mult_bp, ae.cap_mult_min_bp, ae.cap_mult_max_bp)

  local ref_price = ctx.monopoly_reference_price_milli or 0
  local spendable = ctx.spendable_treasury_milli or 0
  local raw_ceiling = CTX.mul_bp(CTX.mul_bp(ref_price, cap_mult_bp), ae.proto_rd_premium_mult_bp)
  local proto_ceiling = math.min(raw_ceiling, spendable)

  if spendable < CTX.mul_bp(ref_price, ae.min_treasury_vs_ref_bp) or proto_ceiling <= 0 then
    return {
      decision = "reject",
      reason = "海军部财政司驳回：国库当前可支配军购托管余量 ("
        .. fmt_milli_str(spendable)
        .. " Cr) 不足以批拨该级原型舰专款。",
    }
  end

  local round = ctx.negotiation_round or 0
  local steps = ae.round_offer_steps_bp
  local step_idx = math.min(round + 1, #steps)
  if step_idx < 1 then
    step_idx = 1
  end
  local round_step_bp = steps[step_idx] or 10000
  local target_offer = CTX.mul_bp(proto_ceiling, round_step_bp)

  local motive_tag = "编制补齐/现役迭代(" .. fmt_bp_pct_str(gen_gain_bp) .. ")"
  if closes_rival_tech_gap then
    motive_tag = "弥合列强技术代差(敌领先 " .. fmt_bp_pct_str(max_rival_lead_bp) .. ")·防降维打击"
  elseif has_generational_gain then
    motive_tag = "跨代技术跃升(" .. fmt_bp_pct_str(gen_gain_bp) .. ")"
  end

  local max_rounds = math.max(1, pol.max_negotiation_rounds)
  local ask = ctx.ask_price_milli or 0

  if ask <= target_offer or (round >= max_rounds and ask <= proto_ceiling) then
    return {
      decision = "approve_prototype",
      agreed_price_milli = ask,
      reason = "海军部批准原型首舰立项【"
        .. motive_tag
        .. "】：历史信誉 "
        .. fmt_bp_unsigned_pct_str(cred)
        .. "，接受报价 "
        .. fmt_milli_str(ask)
        .. " Cr 拨入分阶段托管账户，待海试实测校准后核定 Block I 列装与现役舰队跨代改装预算！",
    }
  end

  if round >= max_rounds then
    return {
      decision = "reject",
      reason = "海军部终止议价：历经 "
        .. tostring(max_rounds)
        .. " 轮磋商后船厂要价 ("
        .. fmt_milli_str(ask)
        .. " Cr) 仍高于海军部最高核定上限 ("
        .. fmt_milli_str(proto_ceiling)
        .. " Cr)，本轮原型立项终止。",
    }
  end

  if ask > CTX.mul_bp(proto_ceiling, ae.outrageous_ask_mult_bp) then
    return {
      decision = "reject",
      reason = "海军部驳回天价方案：要价 "
        .. fmt_milli_str(ask)
        .. " Cr 远超基于实效代差("
        .. fmt_bp_pct_str(gen_gain_bp)
        .. ")核定的预算上限 "
        .. fmt_milli_str(proto_ceiling)
        .. " Cr。",
    }
  end

  local raw_overrun = ae.overrun_share_base_bp + (cred * ae.overrun_share_cred_weight_bp) // 10000
  local overrun_share_bp = CTX.clamp(raw_overrun, ae.overrun_share_min_bp, ae.overrun_share_max_bp)
  local next_round = round + 1

  return {
    decision = "counter_offer",
    offer_price_milli = target_offer,
    cost_overrun_share_bp = overrun_share_bp,
    reason = "海军部第 "
      .. tostring(next_round)
      .. "/"
      .. tostring(max_rounds)
      .. " 轮还价【"
      .. motive_tag
      .. "】：鉴于技术族不确定度 ±"
      .. fmt_bp_unsigned_pct_str(unc)
      .. " 与船厂信誉 "
      .. fmt_bp_unsigned_pct_str(cred)
      .. "，提议原型托管价 "
      .. fmt_milli_str(target_offer)
      .. " Cr，超支风险皇室共担 "
      .. fmt_bp_unsigned_pct_str(overrun_share_bp)
      .. "。",
  }
end

-- 6. 海试实测综合偏差与安全红线/轻度偏差分级裁定 (`evaluate_sea_trial_outcome`)
function M.evaluate_sea_trial_outcome(ctx)
  local es = DATA.shipbuilding.pitch_and_admiralty.escrow_and_sea_trial
  local serial_tol = ctx.serial_tolerance_bp or 0
  local fire_delta = CTX.clamp((ctx.bias_fire_bp or 0) + serial_tol, es.perf_delta_clamp_min_bp, es.perf_delta_clamp_max_bp)
  local dv_delta = CTX.clamp(
    (ctx.bias_dv_bp or 0) + idiv_trunc(serial_tol, 2),
    es.perf_delta_clamp_min_bp,
    es.perf_delta_clamp_max_bp
  )
  local armor_delta = CTX.clamp((ctx.bias_armor_bp or 0) + serial_tol, es.perf_delta_clamp_min_bp, es.perf_delta_clamp_max_bp)
  local cost_delta = CTX.clamp(
    (ctx.bias_cost_bp or 0) - idiv_trunc(serial_tol, 2),
    es.cost_delta_clamp_min_bp,
    es.cost_delta_clamp_max_bp
  )

  local w_den = math.max(1, es.composite_weight_den)
  local composite_delta = idiv_trunc(
    fire_delta * es.composite_fire_weight
      + dv_delta * es.composite_dv_weight
      + armor_delta * es.composite_armor_weight,
    w_den
  )
  local worst_axis = math.min(fire_delta, math.min(dv_delta, armor_delta))

  local p_draw = ctx.power_draw_milli or 0
  local p_gen = ctx.power_gen_milli or 0
  local h_gen = ctx.heat_gen_milli or 0
  local h_diss = ctx.heat_diss_milli or 0
  local red_pct = es.power_heat_redline_pct
  local thermal_or_power_redline = (p_draw > 0 and p_gen * 100 < p_draw * red_pct)
    or (h_gen > 0 and h_diss * 100 < h_gen * red_pct)

  local outcome = "on_target_or_exceeded"
  if thermal_or_power_redline
    or worst_axis < es.redline_worst_axis_cutoff_bp
    or composite_delta < es.redline_composite_cutoff_bp
  then
    outcome = "safety_redline_failed"
  elseif composite_delta < es.minor_shortfall_composite_cutoff_bp
    or worst_axis < es.minor_shortfall_worst_axis_cutoff_bp
  then
    outcome = "minor_shortfall"
  end

  return {
    fire_delta_bp = fire_delta,
    dv_delta_bp = dv_delta,
    armor_delta_bp = armor_delta,
    real_cost_delta_bp = cost_delta,
    accel_delta_bp = idiv_trunc(dv_delta, 2),
    composite_perf_delta_bp = composite_delta,
    outcome = outcome,
  }
end

-- 7. Block I 定型后现役舰轮流干坞改装名额与空间覆盖后续补造规划 (`evaluate_modernization_dispatch_plan`)
function M.evaluate_modernization_dispatch_plan(ctx)
  local mf = DATA.shipbuilding.pitch_and_admiralty.modernization_and_follow_on
  local at_war = ctx.at_war == true
  local total_warships = ctx.total_warships or 0
  local owned_systems = ctx.owned_systems_count or 1
  local active_on_station = ctx.active_warships_on_station or 0
  local active_class_on_station = ctx.active_class_on_station or 0
  local any_in_refit = ctx.any_in_refit == true

  local min_on_station = 0
  if at_war then
    local den = math.max(1, mf.wartime_on_station_den)
    min_on_station = math.max(
      mf.wartime_min_on_station,
      (total_warships * mf.wartime_on_station_num + den - 1) // den
    )
  else
    local half = total_warships // math.max(1, mf.peacetime_on_station_div)
    local sg_div = math.max(1, mf.peacetime_sector_guard_div)
    local sector_guard = (owned_systems + sg_div - 1) // sg_div
    local upper = math.max(0, total_warships - 1)
    min_on_station = math.min(upper, math.max(half, sector_guard))
  end

  local raw_slots = math.max(0, active_on_station - min_on_station)
  if (not at_war) and active_class_on_station >= 1 and (not any_in_refit) and raw_slots < 1 then
    raw_slots = 1
  end
  local rotational_slots = math.min(mf.max_rotational_drydock_slots, raw_slots)

  local cov_div = math.max(1, mf.spatial_coverage_sys_div)
  local min_spatial_cov = math.max(
    mf.min_spatial_coverage_ships,
    (owned_systems + cov_div - 1) // cov_div
  )

  return {
    min_fleet_on_station = min_on_station,
    rotational_drydock_slots = rotational_slots,
    min_spatial_coverage = min_spatial_cov,
  }
end

-- 8. 企业 AI 月度主动推销跨代蓝图候选评估 (`evaluate_monthly_corp_pitch_candidate`)
function M.evaluate_monthly_corp_pitch_candidate(ctx)
  local ta = DATA.shipbuilding.pitch_and_admiralty.testbed_and_ai
  local pol_cfg = DATA.economy.peacetime_and_pitch.pitch
  local gain_bp = ctx.gain_bp or 0
  local min_gain = pol_cfg.peacetime_generational_gain_threshold_bp + ta.ai_monthly_pitch_extra_gain_bp
  if gain_bp < min_gain then
    return { eligible = false }
  end

  local is_titan = ctx.is_titan == true
  local can_sustain = ctx.can_sustain_additional_hull == true
  if is_titan and (not can_sustain) then
    return { eligible = false }
  end

  local active_same = ctx.active_same_count or 0
  local pitch_kind = ""
  if (not is_titan) and active_same > 0 and (not can_sustain) then
    pitch_kind = "fleet_modernization_refit"
  elseif (not is_titan) and active_same >= ta.ai_monthly_refit_prefer_active_count then
    pitch_kind = "fleet_modernization_refit"
  elseif can_sustain then
    pitch_kind = "new_hull_program"
  else
    return { eligible = false }
  end

  local series_price = ctx.monopoly_series_unit_price_milli or 0
  local direct_cost = ctx.estimated_direct_cost_milli or 0
  local corp_cash = ctx.corp_cash_milli or 0
  local advance_net = CTX.mul_bp(series_price, ta.ai_monthly_advance_net_bp)
  if corp_cash + advance_net < direct_cost + ta.ai_monthly_payroll_cushion_cr * 1000 then
    return { eligible = false }
  end

  local pol_spendable = ctx.polity_spendable_milli or 0
  if pol_spendable < CTX.mul_bp(series_price, ta.ai_monthly_polity_min_spendable_bp) then
    return { eligible = false }
  end

  local score = gain_bp
  if is_titan then
    score = score + ta.ai_monthly_titan_score_bonus_bp
  end
  local ask_price = CTX.mul_bp(series_price, ta.ai_monthly_initial_ask_bp)

  return {
    eligible = true,
    pitch_kind = pitch_kind,
    score = score,
    ask_prototype_price_milli = ask_price,
  }
end

return M
