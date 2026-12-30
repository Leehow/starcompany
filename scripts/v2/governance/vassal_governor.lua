-- StarCompany V2 封臣与行星总督效率公式、册封金与自治施政策略脚本 (`scripts/v2/governance/vassal_governor.lua`)
-- 运行于月结边界与指令预览路径（零日级调用），100% 纯整数确定性（禁浮点除、幂运算、`pairs`、`OP_SETUPVAL`）。

local M = {}

local function trunc_div(a, b)
  if b == 0 then
    return 0
  end
  if (a < 0) ~= (b < 0) then
    return -((-a) // math.abs(b))
  end
  return a // b
end

local function mul_bp_floor(raw, bp)
  return (raw * bp) // 10000
end

local function vg_root()
  if DATA and DATA.governance and DATA.governance.vassal_governor then
    return DATA.governance.vassal_governor
  end
  return {}
end

local function gov_cfg(key, fallback)
  local r = vg_root()
  local v = r[key]
  if v ~= nil then
    return v
  end
  return fallback
end

local function pf_cfg(key, fallback)
  local r = vg_root()
  if r.planetary_formulas ~= nil and r.planetary_formulas[key] ~= nil then
    return r.planetary_formulas[key]
  end
  return fallback
end

local function ap_cfg(key, fallback)
  local r = vg_root()
  if r.autonomous_planner ~= nil and r.autonomous_planner[key] ~= nil then
    return r.autonomous_planner[key]
  end
  return fallback
end

local function direct_eff_inner(hops, has_admin_spire, over_domain, turnover_pen_bp, over_domain_tax_pen_bp)
  local hop_tbl = pf_cfg("direct_rule_hop_base_bp", { 10000, 4500, 2200, 1000, 500 })
  local idx = math.min(hops, #hop_tbl - 1) + 1
  local base = hop_tbl[idx] or 500
  local spire_bonus = 0
  if has_admin_spire and hops > 0 then
    spire_bonus = pf_cfg("direct_rule_spire_bonus_bp", 800)
  end
  local over_pen = 0
  if hops == 0 then
    over_pen = over_domain * (over_domain_tax_pen_bp // 2)
  else
    over_pen = over_domain * over_domain_tax_pen_bp
  end
  local floor_bp = pf_cfg("direct_rule_remote_floor_bp", 400)
  if hops == 0 then
    floor_bp = pf_cfg("direct_rule_capital_floor_bp", 5000)
  end
  return CTX.clamp(base + spire_bonus - over_pen - turnover_pen_bp, floor_bp, 10000)
end

local function feudal_eff_inner(has_admin_spire, turnover_pen_bp)
  local base = pf_cfg("feudal_base_eff_bp", 9200)
  local spire = 0
  if has_admin_spire then
    spire = pf_cfg("feudal_spire_bonus_bp", 500)
  end
  local lo = pf_cfg("feudal_min_eff_bp", 2000)
  local hi = pf_cfg("feudal_max_eff_bp", 9700)
  return CTX.clamp(base + spire - turnover_pen_bp, lo, hi)
end

-- 1. 全部 9 项行星距离衰减、行政费、封建/总督征管效率、开发缩放与跨跳运费/审批延迟公式
function M.evaluate_planetary_efficiency(ctx)
  local mode = ctx.mode or "all"
  local hops = math.max(0, ctx.hops or 0)
  local has_spire = ctx.has_admin_spire == true
  local over_domain = math.max(0, ctx.over_domain or 0)
  local domain_limit = math.max(1, ctx.domain_limit or 1)
  local turnover_pen = ctx.turnover_pen_bp or 0
  local over_tax_pen = ctx.over_domain_tax_pen_bp or 2000
  local over_admin_mult = ctx.over_domain_admin_mult_bp or 8500

  if mode == "direct_eff" then
    return {
      efficiency_bp = direct_eff_inner(hops, has_spire, over_domain, turnover_pen, over_tax_pen),
    }
  elseif mode == "feudal_eff" then
    return {
      efficiency_bp = feudal_eff_inner(has_spire, turnover_pen),
    }
  elseif mode == "governor_eff" then
    local direct_eff = direct_eff_inner(hops, has_spire, over_domain, turnover_pen, over_tax_pen)
    local feudal_eff = feudal_eff_inner(has_spire, turnover_pen)
    local center = pf_cfg("governor_ability_center_bp", 10000)
    local ab_div = math.max(1, pf_cfg("governor_ability_div", 8))
    local ability_adj = trunc_div((ctx.ability_bp or 10000) - center, ab_div)
    local cap_gap = pf_cfg("governor_feudal_cap_gap_bp", 200)
    local base_gap = pf_cfg("governor_feudal_base_gap_bp", 400)
    local cap_eff = math.max(direct_eff, feudal_eff - cap_gap)
    local max_gov_eff = CTX.clamp(feudal_eff - base_gap + ability_adj, direct_eff, cap_eff)
    local max_ret = math.max(1, gov_cfg("governor_retention_max_bp", 6500))
    local ret = math.min(math.max(0, ctx.local_retention_bp or 0), max_ret)
    local t_bp = (ret * 10000) // max_ret
    local gov_eff = direct_eff + trunc_div((max_gov_eff - direct_eff) * t_bp, 10000)
    return {
      efficiency_bp = gov_eff,
    }
  elseif mode == "admin_cost" then
    if hops == 0 then
      return { admin_cost_milli = 0 }
    end
    local max_h = pf_cfg("direct_rule_admin_max_hops", 8)
    local d = math.min(hops, max_h)
    local min_pop = pf_cfg("direct_rule_admin_min_pop", 100)
    local baseline_pop = math.max(1, ctx.baseline_colony_pop or 1000)
    local pop = math.max(min_pop, ctx.pop or 0)
    local s_p_milli = (pop * 1000) // baseline_pop
    local base_cr = pf_cfg("direct_rule_admin_base_cr", 45)
    local hop_sq_cr = pf_cfg("direct_rule_admin_hop_sq_cr", 22)
    local base_raw = (base_cr + hop_sq_cr * d * d) * s_p_milli
    if has_spire then
      base_raw = (base_raw * pf_cfg("direct_rule_admin_spire_mult_bp", 7500)) // 10000
    end
    local over_mult_bp = 10000 + over_domain * over_admin_mult
    local final_raw = (base_raw * over_mult_bp) // 10000
    return { admin_cost_milli = math.max(0, final_raw) }
  elseif mode == "dev_eff" then
    local d = math.min(hops, pf_cfg("direct_rule_dev_eff_max_hops", 16))
    local base_den = pf_cfg("direct_rule_dev_eff_base_denom", 10000)
    local hop_coeff = pf_cfg("direct_rule_dev_eff_hop_sq_coeff", 1200)
    local over_coeff = pf_cfg("direct_rule_dev_eff_over_domain_coeff", 15000)
    local denom = math.max(1, base_den + hop_coeff * d * d + (over_coeff * over_domain) // domain_limit)
    local e_bp = CTX.clamp(
      100000000 // denom,
      pf_cfg("direct_rule_dev_eff_min_bp", 100),
      pf_cfg("direct_rule_dev_eff_max_bp", 10000)
    )
    local scale_floor = pf_cfg("dev_scale_floor_bp", 2500)
    local scale_span = pf_cfg("dev_scale_span_bp", 7500)
    local dev_scale = 10000
    if not (hops == 0 and over_domain == 0) then
      dev_scale = CTX.clamp(scale_floor + (scale_span * e_bp) // 10000, scale_floor, 10000)
    end
    return {
      dev_efficiency_bp = e_bp,
      dev_scale_bp = dev_scale,
    }
  else
    local freight_bp = 0
    if hops > 0 then
      local fh = math.min(hops, pf_cfg("direct_rule_build_freight_max_hops", 12))
      freight_bp = pf_cfg("direct_rule_build_freight_per_hop_bp", 400) * fh
    end
    local lag_months = 0
    if hops > 0 then
      local num = hops * domain_limit + pf_cfg("direct_rule_lag_over_num", 6) * over_domain
      local den = math.max(1, pf_cfg("direct_rule_lag_den_mult", 2) * domain_limit)
      lag_months = math.min(pf_cfg("direct_rule_lag_max_months", 36), (num + den - 1) // den)
    end
    local col_hops = math.min(hops, pf_cfg("initial_colony_freight_max_hops", 10))
    local col_cr = pf_cfg("initial_colony_freight_base_cr", 80)
      + pf_cfg("initial_colony_freight_per_hop_cr", 70) * col_hops
    return {
      freight_bp = freight_bp,
      lag_months = lag_months,
      initial_colony_freight_cr = col_cr,
    }
  end
end

-- 2. 封建拓荒册封金与已运营行星分封册封金公式
function M.compute_charter_fees(ctx)
  local function fee_cfg(key, fallback)
    if ctx.cfg and ctx.cfg[key] ~= nil then
      return ctx.cfg[key]
    end
    return gov_cfg(key, fallback)
  end
  local due_bp = ctx.due_bp or fee_cfg("default_new_fief_due_bp", 3000)
  local claim_milli = math.max(0, ctx.claim_cost_milli or 0)
  local dist_cnt = math.max(0, ctx.district_count or 0)

  local f_ceil = fee_cfg("feudal_charter_due_ceiling_bp", 6500)
  local f_div = math.max(1, fee_cfg("feudal_charter_due_divisor_bp", 3500))
  local f_max_delta = math.max(0, f_ceil - 1500)
  local f_scale_bp = (CTX.clamp(f_ceil - due_bp, 0, f_max_delta) * 10000) // f_div
  local f_base_milli = math.max(0, fee_cfg("feudal_charter_base_cr", 400)) * 1000
  local feudal_fee_milli = claim_milli + mul_bp_floor(f_base_milli, f_scale_bp)

  local o_base_cr = math.max(0, fee_cfg("operational_fief_base_cr", 300))
    + math.max(0, fee_cfg("operational_fief_per_district_cr", 45)) * dist_cnt
  local o_ceil = fee_cfg("operational_fief_due_ceiling_bp", 7000)
  local o_div = math.max(1, fee_cfg("operational_fief_due_divisor_bp", 4000))
  local o_max_delta = math.max(0, o_ceil - 1500)
  local o_scale_bp = (CTX.clamp(o_ceil - due_bp, 0, o_max_delta) * 10000) // o_div
  local op_fee_milli = mul_bp_floor(o_base_cr * 1000, o_scale_bp)

  return {
    feudal_charter_fee_milli = feudal_fee_milli,
    operational_fief_charter_fee_milli = op_fee_milli,
  }
end

-- 3. 封臣与总督自治施政方针 (`evaluate_planet_plan`)
function M.evaluate_planet_plan(ctx)
  local is_feudal = ctx.is_feudal == true
  local retention_bp = CTX.clamp(ctx.retention_bp or 3500, 0, 10000)
  local pop = ctx.population or 0
  local infra = ctx.infra_score_bp or 10000
  local academy_lvl = ctx.academy_level or 0
  local at_war = ctx.at_war == true
  local has_unrest = ctx.has_unrest == true

  local base_reinvest = gov_cfg("governor_base_dev_reinvest_bp", 5500)
  if is_feudal then
    base_reinvest = gov_cfg("vassal_base_dev_reinvest_bp", 7200)
  end
  local anchor = ap_cfg("reinvest_retention_anchor_bp", 3000)
  local rdiv = math.max(1, ap_cfg("reinvest_retention_div", 2))
  local invest_bp = CTX.clamp(
    base_reinvest + trunc_div(retention_bp - anchor, rdiv),
    ap_cfg("reinvest_min_bp", 2000),
    ap_cfg("reinvest_max_bp", 8500)
  )
  if at_war then
    invest_bp = CTX.clamp(
      invest_bp - ap_cfg("war_reinvest_penalty_bp", 1200),
      ap_cfg("war_reinvest_min_bp", 1500),
      ap_cfg("war_reinvest_max_bp", 8000)
    )
  end

  local short_th = ap_cfg("shortage_focus_threshold_bp", 2000)
  local ht_infra = gov_cfg("vassal_hitech_priority_infra_bp", 11500)
  local ht_pop = ap_cfg("hitech_min_pop", 800)
  local focus = "balanced"
  if (ctx.food_shortage_bp or 0) >= short_th then
    focus = "agriculture"
  elseif at_war or (ctx.mineral_shortage_bp or 0) >= short_th then
    focus = "heavy_industry"
  elseif infra >= ht_infra and pop >= ht_pop then
    focus = "high_tech"
  elseif is_feudal and pop >= ap_cfg("trade_hub_min_pop", 600) then
    focus = "trade_hub"
  end

  local acad_pop = gov_cfg("vassal_academy_priority_pop", 1200)
  local acad_max = ap_cfg("academy_max_level", 3)
  local prefer_academy = (not at_war) and (pop >= acad_pop) and (academy_lvl < acad_max)
  local prefer_fortress = at_war or has_unrest
  local prefer_hitech = (focus == "high_tech") or (infra >= ht_infra and pop >= ht_pop)

  return {
    recommended_focus = focus,
    invest_budget_bp = invest_bp,
    prefer_academy = prefer_academy,
    prefer_fortress = prefer_fortress,
    prefer_hitech = prefer_hitech,
  }
end

-- 4. 地方自主城区、专业建筑、公共基建工程与储备预算选择器
function M.choose_autonomous_development(ctx)
  local is_feudal = ctx.is_feudal == true
  local loyal = ctx.loyal ~= false
  local shield_on = ctx.shield_on == true
  local base_res_cr = gov_cfg("governor_min_cash_reserve_cr", 180)
  if is_feudal then
    base_res_cr = gov_cfg("vassal_min_cash_reserve_cr", 240)
  end
  local unrest_add_cr = 0
  if not loyal then
    unrest_add_cr = ap_cfg("unrest_reserve_add_cr", 120)
  end
  local shield_add_cr = 0
  if shield_on then
    shield_add_cr = ap_cfg("shield_reserve_add_cr", 35)
  end
  local working_reserve_milli = math.max(0, base_res_cr + unrest_add_cr + shield_add_cr) * 1000

  local pop_persons = math.max(0, ctx.pop_persons or 0)
  local built_housing = math.max(0, ctx.built_housing or 0)
  local city_cnt = ctx.city_cnt or 0
  local mining_cnt = ctx.mining_cnt or 0
  local energy_cnt = ctx.energy_cnt or 0
  local agri_cnt = ctx.agri_cnt or 0
  local total_used = ctx.used_districts or 0
  local max_districts = ctx.max_districts or 12
  local used_bldg_slots = ctx.used_building_slots or 0
  local max_bldg_slots = ctx.max_building_slots or 2
  local focus = ctx.focus or "balanced"

  local chosen_district = "city"
  if pop_persons + ap_cfg("housing_squeeze_margin_persons", 3500) >= built_housing
    or (total_used >= ap_cfg("city_slot_unlock_min_districts", 6)
      and used_bldg_slots >= max_bldg_slots
      and city_cnt < ap_cfg("city_slot_unlock_max_cities", 6))
  then
    chosen_district = "city"
  elseif (ctx.net_energy_milli or 0) < ap_cfg("energy_deficit_milli", -2000) or ctx.has_energy_shortage == true then
    chosen_district = "energy"
  elseif (ctx.net_food_milli or 0) < ap_cfg("food_deficit_milli", -2000) or ctx.has_food_shortage == true then
    chosen_district = "agri"
  else
    local dep_bonus = ap_cfg("deposit_bonus_bp", 450)
    local min_focus_b = 0
    if focus == "extraction" or focus == "industry" then
      min_focus_b = ap_cfg("mining_focus_bonus_bp", 1600)
    end
    local en_focus_b = 0
    if focus == "extraction" then
      en_focus_b = ap_cfg("energy_focus_bonus_bp", 1400)
    end
    local ag_focus_b = 0
    if focus == "civic" then
      ag_focus_b = ap_cfg("agri_focus_bonus_bp", 1200)
    end
    local ct_focus_b = 0
    if focus == "civic" or focus == "industry" then
      ct_focus_b = ap_cfg("city_focus_bonus_bp", 1300)
    end

    local min_score = (ctx.mineral_grade_bp or 10000)
      + (ctx.min_deps or 0) * dep_bonus
      + (ctx.price_prem_minerals or 0)
      + min_focus_b
      - mining_cnt * ap_cfg("mining_count_pen_bp", 900)
    local en_score = (ctx.energy_grade_bp or 10000)
      + (ctx.en_deps or 0) * dep_bonus
      + (ctx.price_prem_energy or 0)
      + en_focus_b
      - energy_cnt * ap_cfg("energy_count_pen_bp", 900)
    local agri_score = (ctx.agri_grade_bp or 10000)
      + (ctx.food_deps or 0) * dep_bonus
      + (ctx.price_prem_food or 0)
      + ag_focus_b
      - agri_cnt * ap_cfg("agri_count_pen_bp", 950)

    local city_score = ap_cfg("city_base_score_bp", 10100)
      + ct_focus_b
      - city_cnt * ap_cfg("city_count_pen_bp", 850)
    if pop_persons + ap_cfg("city_housing_warn_persons", 7500) >= built_housing then
      city_score = city_score + ap_cfg("city_housing_warn_bonus_bp", 2400)
    end
    if city_cnt * ap_cfg("city_ratio_mult", 4) < total_used then
      city_score = city_score + ap_cfg("city_ratio_bonus_bp", 1500)
    end

    -- Exact Rust `max_by_key` tie-breaking order: Mining, Energy, Agri, City (last equal wins in Rust Iterator::max_by_key!)
    local best_score = min_score
    chosen_district = "mining"
    if en_score >= best_score then
      best_score = en_score
      chosen_district = "energy"
    end
    if agri_score >= best_score then
      best_score = agri_score
      chosen_district = "agri"
    end
    if city_score >= best_score then
      chosen_district = "city"
    end
  end

  local chosen_building = ""
  if used_bldg_slots < max_bldg_slots then
    local ht_infra = gov_cfg("vassal_hitech_priority_infra_bp", 11500)
    local infra_bp = ctx.infra_score_bp or 10000
    local wants_hitech = (ctx.prefer_hitech == true)
      or (total_used >= ap_cfg("hitech_unlock_districts", 8))
      or (infra_bp >= ht_infra)
    local has_gas = (ctx.has_gas_dep == true)
      or ((ctx.rare_gas_grade_bp or 10000) >= ap_cfg("rare_gas_endowment_thresh_bp", 10800))

    if has_gas and not (ctx.has_gas_harvester == true) then
      chosen_building = "gas_harvester"
    elseif not (ctx.has_alloy_foundry == true) then
      chosen_building = "alloy_foundry"
    elseif wants_hitech and infra_bp >= ht_infra and not (ctx.has_hi_tech_fab == true) then
      chosen_building = "hi_tech_fab"
    elseif not (ctx.has_consumer_plant == true) then
      chosen_building = "consumer_plant"
    elseif wants_hitech and not (ctx.has_hi_tech_fab == true) then
      chosen_building = "hi_tech_fab"
    elseif total_used >= ap_cfg("luxury_unlock_districts", 10) and not (ctx.has_luxury_atelier == true) then
      chosen_building = "luxury_atelier"
    end
  end

  local built_bldgs = ctx.built_buildings_len or 0
  local want_building = (chosen_building ~= "")
    and (total_used >= max_districts or (total_used >= 7 and (built_bldgs * 3 + 5 <= total_used)))

  -- Civic project priority order
  local order = {}
  if (not loyal) or (ctx.prefer_fortress == true) then
    order[#order + 1] = "planetary_fortress"
  end
  if loyal and (ctx.prefer_academy == true) and not (ctx.prefer_fortress == true) then
    order[#order + 1] = "imperial_academy"
  end
  local base_order = { "orbital_trade_hub", "planetary_logistics_grid", "subspace_relay", "admin_spire", "imperial_academy" }
  if not loyal then
    base_order = { "planetary_fortress", "orbital_trade_hub" }
  elseif focus == "industry" then
    base_order = { "orbital_trade_hub", "planetary_logistics_grid", "subspace_relay", "imperial_academy", "admin_spire" }
  elseif focus == "civic" then
    base_order = { "orbital_trade_hub", "imperial_academy", "subspace_relay", "planetary_logistics_grid", "admin_spire" }
  elseif focus == "fortress" then
    base_order = { "planetary_fortress", "subspace_relay", "orbital_trade_hub", "planetary_logistics_grid" }
  end
  for i = 1, #base_order do
    local cand = base_order[i]
    local seen = false
    for j = 1, #order do
      if order[j] == cand then
        seen = true
      end
    end
    if not seen then
      order[#order + 1] = cand
    end
  end

  local civic_cat = {}
  if DATA and DATA.governance and DATA.governance.planetary_catalogs and DATA.governance.planetary_catalogs.civic_projects then
    civic_cat = DATA.governance.planetary_catalogs.civic_projects
  end
  local lv_map = ctx.civic_next_levels or {}
  local chosen_civic = ""
  local civic_cost_milli = 0
  local step_bp = ap_cfg("civic_level_step_bp", 3500)
  for i = 1, #order do
    local pk = order[i]
    local sp = civic_cat[pk]
    if sp ~= nil then
      local next_lv = lv_map[pk] or 1
      if next_lv <= (sp.max_level or 3) then
        local mult_bp = 10000 + (next_lv - 1) * step_bp
        chosen_civic = pk
        civic_cost_milli = CTX.mul_bp((sp.cost_trade or 320) * 1000, mult_bp)
        break
      end
    end
  end

  return {
    working_reserve_milli = working_reserve_milli,
    maint_min_milli = ap_cfg("maint_min_cr", 25) * 1000,
    maint_max_milli = ap_cfg("maint_max_cr", 40) * 1000,
    maint_milli_per_bp = math.max(1, ap_cfg("maint_milli_per_bp", 500)),
    maint_min_gain_bp = ap_cfg("maint_min_gain_bp", 20),
    chosen_district = chosen_district,
    chosen_building = chosen_building,
    want_building = want_building,
    chosen_civic_project = chosen_civic,
    civic_cost_milli = civic_cost_milli,
    civic_dist_buffer_milli = ap_cfg("civic_dist_buffer_cr", 90) * 1000,
    firm_subsidy_milli = ap_cfg("firm_subsidy_cr", 140) * 1000,
    subsidy_dist_buffer_growing_milli = ap_cfg("subsidy_dist_buffer_growing_cr", 180) * 1000,
    subsidy_dist_buffer_full_milli = ap_cfg("subsidy_dist_buffer_full_cr", 60) * 1000,
  }
end

-- 5. 世袭贵族与流官总督自主税率、地方贸易壁垒与工程暗扣决策
function M.evaluate_vassal_or_governor_fiscal(ctx)
  local is_feudal = ctx.is_feudal == true
  local focus = ctx.focus or "balanced"
  local sectors = {
    "mining", "energy_grid", "agri_food", "rare_gas",
    "heavy_alloy", "hi_tech", "light_consumer", "luxury_atelier",
  }
  local sector_taxes = {}

  if is_feudal then
    local loyal = (ctx.loyalty_bp or 9000) >= ap_cfg("noble_loyal_thresh_bp", 4500)
    local cash_milli = ctx.cash_milli or 0
    local city_tax_bp = ap_cfg("noble_norm_city_tax_bp", 1050)
    local poll_tier = "medium"
    if not loyal then
      city_tax_bp = ap_cfg("noble_disloyal_city_tax_bp", 1800)
      poll_tier = "high"
    elseif cash_milli > ap_cfg("noble_rich_cash_milli", 600000) then
      city_tax_bp = ap_cfg("noble_rich_city_tax_bp", 850)
    end

    for i = 1, #sectors do
      local s = sectors[i]
      local t = ap_cfg("noble_default_sector_tax_bp", 1300)
      if not loyal then
        t = ap_cfg("noble_disloyal_sector_tax_bp", 2600)
      elseif s == "luxury_atelier" then
        t = ap_cfg("noble_luxury_sector_tax_bp", 2000)
      elseif focus == "industry" and (s == "heavy_alloy" or s == "hi_tech") then
        t = ap_cfg("noble_focus_sector_tax_bp", 900)
      elseif focus == "extraction" and (s == "mining" or s == "energy_grid" or s == "rare_gas") then
        t = ap_cfg("noble_focus_sector_tax_bp", 900)
      elseif focus == "civic" and (s == "light_consumer" or s == "agri_food") then
        t = ap_cfg("noble_focus_sector_tax_bp", 900)
      end
      sector_taxes[s] = t
    end

    local has_distressed = ctx.has_distressed_sector == true
    local emp_bp = ctx.employment_bp or 10000
    local cur_barrier = ctx.cur_barrier_bp or 0
    local prem_months = ctx.local_price_premium_months or 0
    local want_protect = has_distressed or (emp_bp < ap_cfg("noble_employment_protect_bp", 8500)) or (not loyal)
    local step_down = ap_cfg("noble_barrier_step_down_bp", 400)
    local next_barrier = math.min(cur_barrier, step_down)
    if want_protect then
      if not loyal then
        next_barrier = ap_cfg("noble_disloyal_barrier_bp", 1200)
      else
        next_barrier = ap_cfg("noble_protect_barrier_bp", 800)
      end
    elseif prem_months >= 2 and cur_barrier > 0 then
      next_barrier = math.max(0, cur_barrier - step_down)
    end
    local next_pref = ap_cfg("noble_open_pref_bp", 1000)
    if want_protect then
      next_pref = ap_cfg("noble_protect_pref_bp", 2500)
    end
    local shield_on = ((ctx.truly_distressed == true) or (not loyal))
      and (cash_milli >= ap_cfg("noble_shield_min_cash_milli", 1200000))

    return {
      loyal = loyal,
      city_consumption_tax_bp = city_tax_bp,
      poll_tax_tier = poll_tier,
      sector_taxes = sector_taxes,
      next_barrier_bp = next_barrier,
      next_pref_bp = next_pref,
      shield_on = shield_on,
      is_greedy_or_lame_duck = false,
      kickback_bp = 0,
    }
  else
    local retention_bp = math.max(0, ctx.retention_bp or 3500)
    local max_gov_ret = math.max(1, gov_cfg("governor_retention_max_bp", 6500))
    local max_autonomy_barrier = (retention_bp * ap_cfg("gov_max_autonomy_barrier_bp", 1200)) // max_gov_ret
    local rem_term = ctx.rem_term_months or 24
    local ema_milli = ctx.lord_tenure_ema_milli or 24000

    -- 连续环境腐败强度（0..10000 bp）：完全由环境驱动的 `effective_skim_bp` 决定，彻底取消静态贪欲一刀切开关！
    local eff_skim = ctx.effective_skim_bp
    if eff_skim == nil then
      -- 兼容旧调用方回退：仅按奥尔森任期视野+轻微先验估算，不硬编码二元开关
      local greed_bp = ctx.greed_bp or 1000
      local h = math.max(0, math.min(rem_term, math.max(1, ema_milli // 1000)))
      eff_skim = ((greed_bp * 3500) // 10000) + ((2400 * 18) // (h + 18))
    end
    local clean_th = math.max(0, ap_cfg("gov_clean_skim_threshold_bp", 1200))
    local max_ref = math.max(clean_th + 100, ap_cfg("gov_max_skim_ref_bp", 3600))
    local corrupt_intensity_bp = CTX.clamp(
      ((math.max(0, eff_skim - clean_th) * 10000) // (max_ref - clean_th)),
      0,
      10000
    )

    local clean_city = ap_cfg("gov_clean_city_tax_bp", 1050)
    local harsh_city = ap_cfg("gov_very_greedy_city_tax_bp", 1900)
    local city_tax_bp = clean_city + (((harsh_city - clean_city) * corrupt_intensity_bp) // 10000)

    local clean_default_corp = ap_cfg("gov_clean_default_tax_bp", 1300)
    local clean_focus_corp = ap_cfg("gov_clean_focus_tax_bp", 950)
    local clean_lux_corp = ap_cfg("gov_clean_luxury_tax_bp", 1900)
    local harsh_corp = ap_cfg("gov_very_greedy_corp_tax_bp", 2500)

    for i = 1, #sectors do
      local s = sectors[i]
      local base_t = clean_default_corp
      if s == "luxury_atelier" then
        base_t = clean_lux_corp
      elseif focus == "industry" and (s == "heavy_alloy" or s == "hi_tech") then
        base_t = clean_focus_corp
      elseif focus == "extraction" and (s == "mining" or s == "energy_grid" or s == "rare_gas") then
        base_t = clean_focus_corp
      elseif focus == "civic" and (s == "light_consumer" or s == "agri_food") then
        base_t = clean_focus_corp
      end
      local extra = ((math.max(0, harsh_corp - base_t) * corrupt_intensity_bp) // 10000)
      sector_taxes[s] = base_t + extra
    end

    local clean_barrier = 0
    if ctx.has_distressed_sector == true then
      clean_barrier = math.min(ap_cfg("gov_clean_barrier_bp", 400), max_autonomy_barrier)
    end
    local max_greedy_barrier = math.min(ap_cfg("gov_greedy_barrier_bp", 1100), max_autonomy_barrier)
    local next_barrier = clean_barrier + (((math.max(0, max_greedy_barrier - clean_barrier) * corrupt_intensity_bp) // 10000))
    local clean_pref = ap_cfg("gov_clean_pref_bp", 1000)
    local greedy_pref = ap_cfg("gov_greedy_pref_bp", 1500)
    local next_pref = clean_pref + (((math.max(0, greedy_pref - clean_pref) * corrupt_intensity_bp) // 10000))

    -- 工程发包暗扣随环境腐败强度连续平滑增长：清廉环境下（corrupt_intensity_bp == 0）暗扣严格为 0！
    local max_kb = ap_cfg("gov_kickback_max_bp", 6000)
    local kickback_bp = (max_kb * corrupt_intensity_bp) // 10000

    return {
      loyal = true,
      city_consumption_tax_bp = city_tax_bp,
      poll_tax_tier = (corrupt_intensity_bp >= 4000) and "keep" or "medium",
      sector_taxes = sector_taxes,
      next_barrier_bp = next_barrier,
      next_pref_bp = next_pref,
      shield_on = false,
      is_greedy_or_lame_duck = corrupt_intensity_bp >= 2500,
      kickback_bp = kickback_bp,
    }
  end
end

return M
