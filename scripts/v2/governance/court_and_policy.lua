-- StarCompany V2 朝堂官僚、奥尔森截留、贵族忠诚演化、土地地租、世家影响力与经济政策结算脚本 (`scripts/v2/governance/court_and_policy.lua`)
-- 100% 纯整数确定性（零浮点、禁浮点除与幂运算、禁无序遍历、禁可变上值）。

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

-- 无溢出非负 `floor(a * b / d)`（等价于 Rust `(i128::from(a) * i128::from(b)) / i128::from(d)`）
local function mul_div_floor(a, b, d)
  if d <= 0 or a <= 0 or b <= 0 then
    return 0
  end
  local q = a // d
  local r = a % d
  return q * b + (r * b) // d
end

local function round_toward(diff, div)
  if diff == 0 or div <= 0 then
    return 0
  end
  local half = div // 2
  if diff > 0 then
    return math.max(1, (diff + half) // div)
  else
    return -math.max(1, (-diff + half) // div)
  end
end

local function cdp()
  if DATA and DATA.governance and DATA.governance.court_dynasty_policy then
    return DATA.governance.court_dynasty_policy
  end
  return {}
end

-- 1. 第一性原理环境驱动总督清廉/贪墨率 (`compute_governor_skim_bp`)
-- 取消 6% 强制保底与终身硬编码标签：个人底色仅为温和先验，实际贪墨倾向完全由
-- 距离监管衰减 + 奥尔森任期视野 + 俸禄养廉比 + 地方行政独立审计可靠度 + 文明名誉法度风气 + 密奏震慑连续涌现。
function M.compute_governor_skim_bp(ctx)
  local court = cdp().court or {}
  local osk = court.olson_skim or {}
  local d = math.min(math.max(0, ctx.effective_hops or 0), osk.hop_cap or 6)
  local h_rem = math.max(0, ctx.rem_term_months or 0)
  local ema_milli = ctx.lord_tenure_ema_milli or 24000
  local h_ema = math.max(1, trunc_div(ema_milli, 1000))
  local h = math.max(0, math.min(h_rem, h_ema))
  local h0_safe = math.max(1, ctx.h0 or 12)
  local olson_term = ((osk.horizon_numerator_bp or 2400) * h0_safe) // (h + h0_safe)

  local personal_wt = CTX.clamp(osk.personal_prior_weight_bp or 3500, 0, 10000)
  local personal_prior = (math.max(0, ctx.greed_bp or 1000) * personal_wt) // 10000

  -- 制度监管与独立审计震慑（由颁布的「地方行政与财政监督」串联可靠度 × 信息透明/独立审计驱动）
  local inst_ov_bp = CTX.clamp(ctx.inst_oversight_bp or 0, 0, 10000)
  local inst_det = (inst_ov_bp * math.max(0, osk.inst_oversight_max_det_bp or 1800)) // 10000

  -- 养廉俸禄与辖区税基比（salary_adequacy_bp: 5000=适中, <5000=低薪逼贪, >5000=高薪养廉）
  local sal_bp = CTX.clamp(ctx.salary_adequacy_bp or 5000, 0, 10000)
  local salary_effect = 0
  if sal_bp < 5000 then
    salary_effect = ((5000 - sal_bp) * math.max(0, osk.salary_underpay_max_bp or 550)) // 5000
  elseif sal_bp > 5000 then
    salary_effect = -(((sal_bp - 5000) * math.max(0, osk.salary_wellpaid_max_det_bp or 450)) // 5000)
  end

  -- 文明名誉与法治风气（civic_norm_bp = (名誉敏感度 + 权威法度认同) / 2, 5000=中性）
  local norm_bp = CTX.clamp(ctx.civic_norm_bp or 5000, 0, 10000)
  local norm_effect = 0
  if norm_bp > 5000 then
    norm_effect = -(((norm_bp - 5000) * math.max(0, osk.civic_norm_det_max_bp or 550)) // 5000)
  elseif norm_bp < 5000 then
    norm_effect = ((5000 - norm_bp) * math.max(0, osk.civic_norm_cynical_max_bp or 400)) // 5000
  end

  local audit_det = 0
  if ctx.has_audited_reveal == true then
    audit_det = audit_det + (osk.audit_reveal_det_bp or 450)
  end
  if (ctx.proven_illicit_milli or 0) > 0 then
    audit_det = audit_det + (osk.proven_illicit_det_bp or 350)
  end

  local min_skim = osk.min_skim_bp
  if min_skim == nil then min_skim = 0 end
  local skim = personal_prior + (osk.per_hop_bp or 140) * d + olson_term + salary_effect + norm_effect - inst_det - audit_det
  return {
    skim_bp = CTX.clamp(skim, min_skim, osk.max_skim_bp or 4200),
    personal_prior_bp = personal_prior,
    distance_bp = (osk.per_hop_bp or 140) * d,
    olson_term_bp = olson_term,
    salary_effect_bp = salary_effect,
    civic_norm_effect_bp = norm_effect,
    inst_oversight_det_bp = inst_det,
    audit_det_bp = audit_det,
  }
end

-- 2. 世袭贵族代际目标忠诚度与月度漂移 (`compute_noble_target_loyalty`)
function M.compute_noble_target_loyalty(ctx)
  local court = cdp().court or {}
  local nl = court.noble_loyalty or {}
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local dec_w = cpl.deference_orthodoxy_decay_relief_bp or 500
  local hon_w = cpl.status_honors_amp_bp or 4000
  local base = nl.initial_base_bp or 9200
  local def_bp = ctx.deference_bp or 5000
  local ort_bp = ctx.orthodoxy_convergence_bp or 0
  local status_bp = ctx.status_sensitivity_bp or 5000
  local has_hered = ctx.has_hereditary_council == true
  local has_hon_cit = ctx.has_mil_honor_citation == true
  -- Authority deference, orthodoxy, and hereditary council representation slow generational decay;
  -- low deference / stripped council representation accelerate generational alienation.
  local decay_shift = (((def_bp - 5000) + ort_bp) * dec_w) // 10000 + (has_hered and (dec_w // 2) or 0)
  local decay_bp = CTX.clamp((ctx.decay_bp or 9000) + decay_shift, 7800, 9750)
  local gen = math.max(0, ctx.generation or 0)
  for _ = 1, gen do
    base = (base * decay_bp) // 10000
  end
  local d_pen = (nl.per_hop_pen_bp or 200) * math.min(math.max(0, ctx.effective_hops or 0), nl.hop_cap or 6)
  local due_pen = math.max(0, (ctx.due_bp or 3000) - (nl.due_pen_threshold_bp or 4000))
    // math.max(1, nl.due_pen_div or 2)
  local honors_mult_bp = CTX.clamp(
    10000 + (((status_bp - 5000) * hon_w) // 10000) + (has_hon_cit and 1500 or 0),
    7000,
    16000
  )
  local eff_honors = CTX.mul_bp(ctx.honors_bp or 0, honors_mult_bp)
  local raw = base - d_pen - due_pen + eff_honors - (ctx.tyranny_bp or 0)
  local target_bp = CTX.clamp(raw, nl.min_target_bp or 1000, nl.max_target_bp or 9500)
  local cur_loyalty = ctx.current_loyalty_bp or target_bp
  local drift = round_toward(target_bp - cur_loyalty, nl.monthly_drift_div or 12)
  local drifted = CTX.clamp(cur_loyalty + drift, nl.drift_min_bp or 500, nl.drift_max_bp or 9500)
  return {
    target_loyalty_bp = target_bp,
    drift_bp = drift,
    drifted_loyalty_bp = drifted,
  }
end

-- 3. 钦差审计查实率、赐金怀柔边际递减与削藩暴政计算
function M.evaluate_court_action(ctx)
  local court = cdp().court or {}
  local action = ctx.action or "audit"
  if action == "audit" then
    local au = court.audit or {}
    local budget_milli = math.max(0, ctx.budget_milli or 0)
    local ref_milli = math.max(1, au.budget_ref_milli or 200000)
    local ratio_bp = CTX.clamp(
      (budget_milli * 10000) // ref_milli,
      au.min_discovery_bp or 1500,
      au.max_discovery_bp or 8000
    )
    local unproven = math.max(0, ctx.unproven_milli or 0)
    local newly_proven = mul_bp_floor(unproven, ratio_bp)
    if newly_proven == 0 and unproven > 0 then
      newly_proven = math.min(unproven, 1000)
    end
    return {
      ratio_bp = ratio_bp,
      newly_proven_milli = newly_proven,
      fief_audit_grievance_bp = au.fief_audit_grievance_bp or 300,
    }
  elseif action == "appease" then
    local ap = court.appease or {}
    local gift_milli = math.max(0, ctx.gift_milli or 0)
    local raw_boost = CTX.clamp(
      (gift_milli * (ap.gift_scale_num or 1600)) // math.max(1, ap.gift_scale_den_milli or 500000),
      ap.raw_min_bp or 200,
      ap.raw_max_bp or 2000
    )
    local shift = math.min(math.max(0, ctx.appease_count or 0), ap.max_shift or 6)
    local eff_boost = math.max(ap.min_eff_boost_bp or 50, raw_boost >> shift)
    local next_loyalty = math.min(ap.max_loyalty_bp or 9500, (ctx.loyalty_bp or 5000) + eff_boost)
    local next_honors = math.min(
      ap.max_honors_bp or 1200,
      (ctx.honors_bp or 0) + (eff_boost // math.max(1, ap.honors_div or 4))
    )
    local exit_ultimatum = (ctx.in_ultimatum == true) and (next_loyalty >= (ap.ultimatum_exit_loyalty_bp or 5000))
    local post_stance = "keep"
    if exit_ultimatum then
      if next_loyalty >= (ap.loyal_threshold_bp or 5500) then
        post_stance = "loyal"
      else
        post_stance = "restive"
      end
    end
    return {
      eff_boost_bp = eff_boost,
      next_loyalty_bp = next_loyalty,
      next_honors_bp = next_honors,
      exit_ultimatum = exit_ultimatum,
      post_stance = post_stance,
    }
  elseif action == "revoke" then
    local rv = court.revoke or {}
    local cur_tyranny = ctx.tyranny_bp or 0
    local next_tyranny = math.min(rv.tyranny_cap_bp or 4500, cur_tyranny + (rv.tyranny_add_bp or 1500))
    local h_loyalty = ctx.loyalty_bp or 5000
    local cutoff = rv.ultimatum_loyalty_cutoff_bp or 6000
    local min_floor = rv.min_loyalty_floor_bp or 500
    if h_loyalty < cutoff then
      return {
        next_tyranny_bp = next_tyranny,
        tyranny_months = rv.tyranny_months or 36,
        other_house_loyalty_hit_bp = rv.other_house_loyalty_hit_bp or 1500,
        min_loyalty_floor_bp = min_floor,
        triggers_ultimatum = true,
        next_loyalty_bp = math.max(min_floor, h_loyalty - (rv.ultimatum_loyalty_hit_bp or 1000)),
        ultimatum_months = rv.ultimatum_months or 3,
      }
    else
      return {
        next_tyranny_bp = next_tyranny,
        tyranny_months = rv.tyranny_months or 36,
        other_house_loyalty_hit_bp = rv.other_house_loyalty_hit_bp or 1500,
        min_loyalty_floor_bp = min_floor,
        triggers_ultimatum = false,
        next_loyalty_bp = min_floor,
        ultimatum_months = rv.ultimatum_months or 3,
      }
    end
  else
    -- candidate generation evaluation
    local ability_bp = ctx.ability_bp or 10000
    local noisy = CTX.clamp(
      (ctx.greed_bp or 1000) + (ctx.noise_draw or 0),
      court.cand_noisy_min_bp or 400,
      court.cand_noisy_max_bp or 2800
    )
    local hint = "野心勃勃"
    if noisy < (court.cand_clean_cutoff_bp or 1050) then
      hint = "清廉守礼"
    elseif noisy < (court.cand_pragmatic_cutoff_bp or 1650) then
      hint = "务实圆滑"
    end
    local sal_cr = (court.cand_salary_base_cr or 60)
      + (math.max(0, ability_bp - (court.cand_salary_ability_floor_bp or 7500))
        // math.max(1, court.cand_salary_ability_div or 60))
    return {
      trait_hint = hint,
      expected_salary_milli = sal_cr * 1000,
    }
  end
end

-- 4. 三层税收瀑布单星核算 (`evaluate_tax_waterfall_planet`)
function M.evaluate_tax_waterfall_planet(ctx)
  local court = cdp().court or {}
  local tw = court.tax_waterfall or {}
  local pop = math.max(0, ctx.pop or 0)
  local baseline_pop = math.max(1, ctx.baseline_colony_pop or 1000)
  local poll_std_per_base = tw.poll_standard_per_baseline_milli or 2200000
  local standard_milli = mul_div_floor(pop, poll_std_per_base, baseline_pop)
  local wage_milli = math.max(0, ctx.household_wage_milli or 0)
  local has_activity = not ((ctx.firms_empty == true) and wage_milli == 0 and (ctx.jobs_total or 0) == 0)
  local poll_base = 0
  if has_activity then
    poll_base = math.min(standard_milli, wage_milli)
  end
  local poll_milli = mul_bp_floor(poll_base, ctx.poll_bp or 0)

  local stance = ctx.house_stance or "loyal"
  local loyalty = ctx.house_loyalty_bp or 9000
  local withhold_bp = 0
  if stance == "defiant" or stance == "ultimatum" or stance == "revolting" then
    withhold_bp = 10000
  else
    local cutoff = tw.noble_withhold_loyalty_cutoff_bp or 5500
    if loyalty < cutoff then
      local span = math.max(1, tw.noble_withhold_loyalty_span_bp or 5000)
      withhold_bp = CTX.clamp(((cutoff - loyalty) * 10000) // span, 0, tw.noble_withhold_max_bp or 9000)
    end
  end

  local d = math.min(8, math.max(0, ctx.effective_hops or 0))
  local s_p_milli = (pop * 1000) // baseline_pop
  local gov_tenths = (tw.gov_admin_base_tenths or 60) + (tw.gov_admin_hop_tenths or 12) * d
  local gov_admin_base_milli = (gov_tenths * s_p_milli) // 10

  return {
    poll_milli = poll_milli,
    noble_withhold_bp = withhold_bp,
    gov_admin_base_milli = gov_admin_base_milli,
    vacancy_collection_bp = tw.vacancy_collection_bp or 4000,
    revolt_collection_bp = tw.revolt_collection_bp or 7500,
    revolt_detach_months = tw.revolt_detach_months or 24,
  }
end

-- 5. 贵族世家月度订单与姿态升级阶梯 (`evaluate_noble_house_monthly`)
function M.evaluate_noble_house_monthly(ctx)
  local court = cdp().court or {}
  local hd = court.house_deals_and_escalation or {}
  local loy_res = M.compute_noble_target_loyalty({
    decay_bp = ctx.decay_bp,
    generation = ctx.generation,
    effective_hops = ctx.effective_hops,
    due_bp = ctx.due_bp,
    honors_bp = ctx.honors_bp,
    tyranny_bp = ctx.tyranny_bp,
    current_loyalty_bp = ctx.loyalty_bp,
    deference_bp = ctx.deference_bp,
    orthodoxy_convergence_bp = ctx.orthodoxy_convergence_bp,
    status_sensitivity_bp = ctx.status_sensitivity_bp,
    has_hereditary_council = ctx.has_hereditary_council,
    has_mil_honor_citation = ctx.has_mil_honor_citation,
  })

  local loyalty_bp = loy_res.drifted_loyalty_bp
  local b_house = math.max(0, ctx.balance_milli or 0)
  local ret_milli = math.max(0, ctx.last_monthly_retention_milli or 0)
  local k_res = ret_milli * (hd.reserve_retention_mult or 3)
  local surplus = math.max(0, b_house - k_res)
  local cap_2r = ret_milli * (hd.invest_cap_retention_mult or 2)
  local invest_milli = math.min(mul_bp_floor(surplus, hd.invest_surplus_bp or 2500), cap_2r)

  local emit_civil_deal = false
  local civil_offer_milli = 0
  local militia_upkeep_milli = 0
  local emit_arms_deal = false
  local arms_offer_milli = 0

  if invest_milli >= (hd.min_invest_cr or 25) * 1000 then
    if loyalty_bp >= (hd.loyal_cutoff_bp or 4500) then
      local period = math.max(1, hd.civil_deal_period_months or 4)
      if not (ctx.has_open_deal == true) and (ctx.is_player_polity == true) and ((ctx.now_month or 0) % period == 0) then
        local ref_cost = math.max(0, ctx.freighter_ref_cost_milli or 0)
        local margin_bp = hd.civil_offer_margin_bp or 12500
        local cost_floor = ref_cost > 0 and ((ref_cost * margin_bp + 9999) // 10000) or 0
        local min_viable = math.max((hd.civil_offer_min_cr or 200) * 1000, cost_floor)
        if b_house >= min_viable then
          local offer = math.min(
            b_house,
            math.max(min_viable, mul_bp_floor(b_house, hd.civil_offer_cash_bp or 3500))
          )
          if offer >= (hd.civil_offer_gate_cr or 150) * 1000 and offer >= cost_floor then
            emit_civil_deal = true
            civil_offer_milli = offer
          end
        end
      end
    else
      militia_upkeep_milli = math.min(b_house, mul_bp_floor(invest_milli, hd.militia_upkeep_bp or 2000))
      local post_upkeep_bal = math.max(0, b_house - militia_upkeep_milli)
      if not (ctx.has_open_deal == true) and (ctx.is_player_polity == true) then
        local ref_cost = math.max(0, ctx.corvette_ref_cost_milli or 0)
        local margin_bp = hd.arms_offer_margin_bp or 14000
        local cost_floor = ref_cost > 0 and ((ref_cost * margin_bp + 9999) // 10000) or 0
        local min_viable = math.max((hd.arms_offer_min_cr or 350) * 1000, cost_floor)
        if post_upkeep_bal >= min_viable then
          local reward = math.min(
            post_upkeep_bal,
            math.max(min_viable, CTX.mul_bp(invest_milli, hd.arms_offer_invest_mult_bp or 12000))
          )
          if reward >= (hd.arms_offer_gate_cr or 200) * 1000 and reward >= cost_floor then
            emit_arms_deal = true
            arms_offer_milli = reward
          end
        end
      end
    end
  end

  local stance = ctx.stance or "loyal"
  local defiant_months = ctx.defiant_months or 0
  local now_month = ctx.now_month or 0
  local next_stance = stance
  local next_deadline = ctx.deadline_month or 0
  local newly_revolted = false
  local canceled_ultimatum = false
  local issued_ultimatum = false

  local total_houses = math.max(1, ctx.total_houses or 1)
  local rev_div = math.max(1, hd.max_concurrent_revolts_div or 4)
  local max_concurrent = math.max(1, (total_houses + rev_div - 1) // rev_div)
  local ap = court.appease or {}
  local exit_bp = ap.ultimatum_exit_loyalty_bp or 5000
  local loyal_bp = hd.loyal_stance_bp or 5500
  local restive_bp = hd.restive_stance_bp or 3500
  local ult_len = hd.ultimatum_deadline_months or 3

  if stance == "revolting" then
    next_stance = "revolting"
  elseif stance == "ultimatum" then
    if loyalty_bp >= exit_bp then
      if loyalty_bp >= loyal_bp then
        next_stance = "loyal"
      else
        next_stance = "restive"
      end
      defiant_months = 0
      canceled_ultimatum = true
    elseif now_month >= next_deadline then
      local cooldown_ok = true
      if ctx.last_revolt_month ~= nil and ctx.last_revolt_month >= 0 then
        cooldown_ok = now_month >= (ctx.last_revolt_month + (hd.revolt_cooldown_months or 18))
      end
      if cooldown_ok and (ctx.active_revolts or 0) < max_concurrent then
        next_stance = "revolting"
        newly_revolted = true
      else
        next_stance = "ultimatum"
        next_deadline = now_month + ult_len
      end
    end
  else
    if loyalty_bp >= loyal_bp then
      next_stance = "loyal"
      defiant_months = 0
    elseif loyalty_bp >= restive_bp then
      next_stance = "restive"
      defiant_months = 0
    else
      next_stance = "defiant"
      defiant_months = defiant_months + 1
      if defiant_months >= (hd.defiant_to_ultimatum_months or 6) then
        next_stance = "ultimatum"
        next_deadline = now_month + ult_len
        issued_ultimatum = true
      end
    end
  end

  return {
    target_loyalty_bp = loy_res.target_loyalty_bp,
    loyalty_bp = loyalty_bp,
    emit_civil_deal = emit_civil_deal,
    civil_offer_milli = civil_offer_milli,
    militia_upkeep_milli = militia_upkeep_milli,
    emit_arms_deal = emit_arms_deal,
    arms_offer_milli = arms_offer_milli,
    deal_expiry_days = hd.deal_expiry_days or 45,
    next_stance = next_stance,
    next_defiant_months = defiant_months,
    next_deadline_month = next_deadline,
    newly_revolted = newly_revolted,
    canceled_ultimatum = canceled_ultimatum,
    issued_ultimatum = issued_ultimatum,
  }
end

-- 6. 城市居住房租、农地租金与 6 月 EMA 土地资本估值 (`evaluate_land_rent`)
function M.evaluate_land_rent(ctx)
  local lr = cdp().land_rent or {}
  local residents = math.max(1, ctx.residents or 1)
  local occupied = math.max(0, ctx.occupied or 0)
  local occupied_units = math.max(0, ctx.occupied_units or 0)
  local wage_milli = math.max(0, ctx.household_wage_milli or 0)
  local wage_share = mul_div_floor(wage_milli, occupied, residents)
  local urban_cap = mul_bp_floor(wage_share, lr.urban_wage_cap_bp or 800)
  local hh_avail = (ctx.hh_surplus_milli or 0) - (ctx.city_tax_milli or 0)
  local urban_milli = math.max(0, math.min(occupied_units, math.min(urban_cap, hh_avail)))

  local farm_milli = 0
  if (ctx.agri_districts or 0) > 0
    and not (ctx.agri_suspended == true)
    and (ctx.agri_net_profit_milli or 0) > 0
    and (ctx.agri_actual_output_milli or 0) > 0
  then
    local rate = math.min(10000, math.max(0, ctx.agri_utilization_bp or 0))
    local base_farm = mul_bp_floor((ctx.agri_districts or 0) * 1000, rate)
    local rev_cap = mul_bp_floor(math.max(0, ctx.agri_revenue_milli or 0), lr.farm_revenue_cap_bp or 500)
    local prof_cap = mul_bp_floor(math.max(0, ctx.agri_net_profit_milli or 0), lr.farm_net_profit_cap_bp or 2500)
    local after_tax = ctx.agri_after_tax_cash_milli or 0
    farm_milli = math.max(0, math.min(base_farm, math.min(rev_cap, math.min(prof_cap, after_tax))))
  end

  local prior_w = lr.ema_prior_weight or 5
  local ema_div = math.max(1, lr.ema_divisor or 6)
  local mult = lr.ema_rent_months_mult or 60
  local prior = math.max(0, ctx.prior_value_milli or 0)
  local gap = math.min(120, math.max(0, ctx.gap_months or 0))
  for _ = 1, gap do
    if prior <= 0 then
      break
    end
    prior = (prior // ema_div) * prior_w + ((prior % ema_div) * prior_w) // ema_div
  end
  local total_milli = urban_milli + farm_milli
  local value_milli = (prior // ema_div) * prior_w
    + (total_milli // ema_div) * mult
    + ((prior % ema_div) * prior_w + (total_milli % ema_div) * mult) // ema_div

  return {
    urban_milli = urban_milli,
    farm_milli = farm_milli,
    total_milli = total_milli,
    value_milli = value_milli,
  }
end

-- 7. 世家政治影响力、新晋候补立户与年度演化 (`evaluate_dynasty_influence`)
function M.evaluate_dynasty_influence(ctx)
  local dyn = cdp().dynasty or {}
  local mode = ctx.mode or "influence"

  if mode == "influence" then
    local net_raw = math.max(0, ctx.wealth_milli or 0)
    local w_cap = math.max(1, dyn.wealth_cap_milli or 10000000)
    local w_max_bp = dyn.wealth_max_score_bp or 4500
    local wealth_score = (math.min(net_raw, w_cap) * w_max_bp) // w_cap

    if ctx.is_player_house == true then
      local stance = ctx.stance or "loyal"
      if ctx.active_fief == true then
        local hops = math.min(dyn.fief_max_hops or 8, math.max(0, ctx.effective_hops or 2))
        local d_cap = math.min(dyn.fief_dist_hop_cap or 6, hops)
        local dist_w = CTX.clamp(
          10000 - d_cap * (dyn.fief_dist_decay_per_hop_bp or 1100),
          dyn.fief_dist_min_weight_bp or 3000,
          10000
        )
        local prestige = math.max(0, (dyn.fief_prestige_base_bp or 2500) - hops * (dyn.fief_prestige_per_hop_bp or 550))
        local honors = CTX.clamp(ctx.honors_bp or 0, 0, dyn.fief_honors_cap_bp or 1200)
        local target = (wealth_score * dist_w) // 10000 + prestige + honors
        if stance == "revolting" then
          target = 0
        elseif stance == "defiant" or stance == "ultimatum" then
          target = trunc_div(target, math.max(1, dyn.stance_defiant_div or 3))
        elseif stance == "restive" then
          target = (target * (dyn.stance_restive_bp or 7500)) // 10000
        end
        return { target_influence_bp = CTX.clamp(target, 0, 10000) }
      end
      if stance == "revolting" then
        return { target_influence_bp = 0 }
      end
      local unlanded = trunc_div(wealth_score, math.max(1, dyn.unlanded_house_div or 4))
      return { target_influence_bp = CTX.clamp(unlanded, 0, dyn.unlanded_house_cap_bp or 1500) }
    end

    if ctx.is_capital_family == true then
      if ctx.is_displaced == true then
        local disp = trunc_div(wealth_score, math.max(1, dyn.displaced_family_div or 3))
        return { target_influence_bp = CTX.clamp(disp, 0, dyn.displaced_family_cap_bp or 1500) }
      end
      local pres_full = math.max(1, dyn.capital_presence_full_milli or 700000)
      local pres_max = dyn.capital_presence_max_bp or 2000
      local cap_pres = pres_max
      if net_raw < pres_full then
        cap_pres = (net_raw * pres_max) // pres_full
      end
      local total_sh = math.max(1, (dyn.base_shares or 10000) + (ctx.issued_shares or 0))
      local owned_sh = math.max(0, ctx.owned_shares or 0)
      local sh_max = dyn.shares_max_bonus_bp or 1500
      local sh_bonus = math.min(sh_max, mul_div_floor(owned_sh, sh_max, total_sh))
      local right_bonus = 0
      if ctx.holds_tax_right == true then
        right_bonus = dyn.tax_right_bonus_bp or 1000
      end
      return {
        target_influence_bp = CTX.clamp(wealth_score + cap_pres + sh_bonus + right_bonus, 0, 10000),
      }
    end

    return { target_influence_bp = 0 }
  elseif mode == "candidate_seed" then
    local surplus = math.max(0, ctx.surplus_milli or 0)
    local high_milli = (dyn.candidate_surplus_high_cr or 1000) * 1000
    local seed_milli = math.min(surplus, high_milli)
    if surplus >= high_milli then
      local raw_seed = mul_bp_floor(surplus, dyn.candidate_seed_bp or 1000)
      local min_s = (dyn.candidate_seed_min_cr or 1500) * 1000
      local max_s = (dyn.candidate_seed_max_cr or 2500) * 1000
      seed_milli = math.min(max_s, math.min(surplus, math.max(min_s, raw_seed)))
    end
    return {
      seed_milli = seed_milli,
      init_inf_floor_bp = dyn.candidate_init_inf_floor_bp or 800,
      max_capital_families = dyn.max_capital_families or 6,
    }
  else
    -- monthly drift & emergence params
    local month = ctx.month or 1
    local ann_m = math.max(1, dyn.emergence_annual_months or 12)
    local emp_m = math.max(1, dyn.emergence_empty_months or 6)
    local should_emerge = (month % ann_m == 0) or ((month % emp_m == 0) and (ctx.families_empty == true))
    local surplus = math.max(0, ctx.surplus_milli or 0)
    local savings = math.min(
      (dyn.emergence_savings_max_cr or 5000) * 1000,
      mul_bp_floor(surplus, dyn.emergence_savings_bp or 1000)
    )
    local emerge_ok = should_emerge
      and ((ctx.family_count or 0) < (dyn.max_capital_families or 6))
      and (savings >= (dyn.emergence_savings_min_cr or 1000) * 1000)

    return {
      emerge_ok = emerge_ok,
      emergence_savings_milli = savings,
      is_annual = (month % ann_m == 0),
      max_capital_families = dyn.max_capital_families or 6,
      distressed_sale_cash_lt_milli = (dyn.distressed_sale_cash_lt_cr or 300) * 1000,
      distressed_sale_max_allocated_bp = dyn.distressed_sale_max_allocated_bp or 9000,
      distressed_sale_parcel_bp = dyn.distressed_sale_parcel_bp or 1000,
      family_bid_reserve_milli = (dyn.family_bid_reserve_cr or 500) * 1000,
      landlord_buyback_reserve_milli = (dyn.landlord_buyback_reserve_cr or 300) * 1000,
      influence_decay_div = math.max(1, dyn.influence_decay_div or 12),
      influence_decay_max_step_bp = dyn.influence_decay_max_step_bp or 350,
      influence_rise_div = math.max(1, dyn.influence_rise_div or 18),
      influence_rise_max_step_bp = dyn.influence_rise_max_step_bp or 250,
      candidate_init_inf_floor_bp = dyn.candidate_init_inf_floor_bp or 800,
      displaced_exit_wealth_milli = (dyn.displaced_exit_wealth_cr or 3000) * 1000,
      member_retain_wealth_milli = (dyn.member_retain_wealth_cr or 700) * 1000,
      member_enter_wealth_milli = (dyn.member_enter_wealth_cr or 1000) * 1000,
    }
  end
end

local function eval_burden_step_core(fpp, ctx)
  local unit = ctx.local_wage_milli or 0
  if unit <= 0 then
    unit = fpp.fallback_wage_milli or 6500
  end
  local firm_health_bp = CTX.clamp(ctx.firm_health_bp or 10000, fpp.min_firm_health_bp or 2000, 10000)
  local pop = math.max(1, ctx.population or 1)
  local gross_wages = math.max(1, mul_div_floor(unit * pop, firm_health_bp, 1000000))
  local payroll_bp = CTX.clamp(ctx.payroll_tax_bp or 0, 0, 10000)
  local after_tax = mul_bp_floor(gross_wages, math.max(0, 10000 - payroll_bp))
  local basket_raw = math.max(1, CTX.mul_bp(math.max(1, ctx.basket_base_milli or 1), 10000 + (ctx.city_tax_bp or 0)))
  local real_pp = mul_div_floor(after_tax, 1000000, pop * basket_raw)

  local baseline_pp = ctx.baseline_real_pp or 0
  local pp_loss_bp = 0
  if baseline_pp > 0 and baseline_pp > real_pp then
    pp_loss_bp = CTX.clamp(((baseline_pp - real_pp) * 10000) // baseline_pp, 0, 10000)
  end
  local pp_burden = (pp_loss_bp * (ctx.pp_weight_bp or 0)) // 10000
  local pop_persons = math.max(1, ctx.pop_persons or (pop * 1000000))
  local mil_pool = math.max(1, pop_persons // math.max(1, fpp.military_pool_pop_div or 100))
  local draft_burden = (math.max(0, ctx.drafted_persons or 0) * 10000) // mil_pool
  local cas = math.max(0, ctx.monthly_casualties or 0)
  local cas_burden = 0
  if cas > 0 then
    local num = cas * math.max(0, ctx.casualty_weight_bp or 0) + mil_pool - 1
    cas_burden = CTX.clamp(num // mil_pool, 1, fpp.max_casualty_burden_bp or 4000)
  end
  local lack = math.min(fpp.max_shortage_tags or 3, math.max(0, ctx.shortage_tags_len or 0))
  local war = ctx.war == true
  local local_blk = ctx.local_blockade == true
  local plan_mode = ctx.plan_mode or "peace"
  local mobilized = (plan_mode ~= "peace") or (payroll_bp > (fpp.mobilized_payroll_cutoff_bp or 1500))
  local shortage_burden = 0
  if war or local_blk or mobilized then
    shortage_burden = lack * (ctx.shortage_weight_bp or 0)
  end
  local local_burden = 0
  if local_blk then
    local_burden = fpp.local_blockade_burden_bp or 650
  end
  local base_burden = pp_burden + draft_burden + cas_burden + shortage_burden + local_burden

  local war_amp = 0
  if war and base_burden > 0 then
    war_amp = (base_burden * math.max(0, ctx.war_amp_bp or 0)) // 10000
  end
  local cur_fatigue = ctx.cur_fatigue_bp or 0
  local base_rec = math.max(1, ctx.recovery_bp or 1)
  local eff_rec = base_rec
  if (not war) and (not local_blk) and (not mobilized) then
    eff_rec = base_rec * (fpp.peace_recovery_mult or 2)
      + (math.max(0, cur_fatigue) // math.max(1, fpp.peace_recovery_cur_div or 10))
  end
  local net_delta = base_burden + war_amp - eff_rec
  local next_fatigue = CTX.clamp(cur_fatigue + net_delta, 0, 10000)
  local rec_est = 0
  if next_fatigue > 0 then
    rec_est = (next_fatigue + eff_rec - 1) // eff_rec
  end
  local sec_floor = fpp.security_fatigue_floor_bp or 1500
  local need_milli = (math.max(0, next_fatigue - sec_floor) * math.max(0, ctx.population or 0)) // 1000

  local next_baseline_pp = baseline_pp
  if (not war) and payroll_bp <= (fpp.mobilized_payroll_cutoff_bp or 1500) and real_pp > 0 and baseline_pp > 0 then
    local keep = fpp.baseline_ema_keep_pct or 50
    next_baseline_pp = math.max(1, (baseline_pp * keep + real_pp * (100 - keep)) // 100)
  end

  return {
    real_pp = real_pp,
    pp_loss_bp = pp_loss_bp,
    pp_burden = pp_burden,
    draft_burden = draft_burden,
    casualty_burden = cas_burden,
    shortage_burden = shortage_burden,
    local_burden = local_burden,
    base_burden = base_burden,
    eff_recovery_bp = eff_rec,
    net_delta = net_delta,
    next_fatigue_bp = next_fatigue,
    recovery_months_est = rec_est,
    need_milli = need_milli,
    next_baseline_pp = next_baseline_pp,
  }
end

-- 8. 经济政策：实际购买力、社会负担、人口队列与月结动荡阶梯 (`evaluate_policy_planet`)
function M.evaluate_policy_planet(ctx)
  local pol = cdp().policy or {}
  local fpp = pol.fatigue_and_pp or {}
  local dem = pol.demographics or {}
  local unr = pol.unrest or {}
  local mode = ctx.op or "burden"

  if mode == "demographics" then
    -- 第一性原理可工作人口存量-流量模型（零硬编码降速补丁！全部参数源自 Layer-1 JSON）：
    -- 1) 正常退龄流出 = 1_000_000 / working_career_months（480 月 ≈ -2.50%/年）；
    -- 2) 适龄新入劳力由基础潜力 − 技能教育抚养成本(Becker) + 住房宽裕/拥挤效应 + 粮食/幸福/城税家庭盈余 − 战争疲惫生育压制 自然涌现；
    -- 3) 新出生代经 policy_birth_workforce_lag_months 队列滞后入池，饥荒/封锁触发真实超额减员！
    local pop = math.max(0, ctx.current_pop or 0)
    local persons_per_pop = math.max(1, ctx.persons_per_pop or 1000000)
    local pop_persons = pop * persons_per_pop
    local career_months = math.max(120, (dem.working_career_months or 480) + math.max(0, ctx.bio_career_bonus_months or 0))
    local retirement_outflow_ppm = 1000000 // career_months

    local base_entry_ppm = math.max(100, dem.base_gross_entry_ppm_per_month or 3300)
    local sw = dem.skill_rearing_weights_bp or {}
    local lit_bp = CTX.clamp(ctx.literate_bp or 0, 0, 10000)
    local sk_bp = CTX.clamp(ctx.skilled_bp or 0, 0, 10000)
    local res_bp = CTX.clamp(ctx.researcher_bp or 0, 0, 10000)
    local unsk_bp = CTX.clamp(ctx.unskilled_bp or math.max(0, 10000 - lit_bp - sk_bp - res_bp), 0, 10000)
    local weighted_skill_bp = CTX.clamp(
      (unsk_bp * (sw.unskilled or 0)
        + lit_bp * (sw.literate or 3500)
        + sk_bp * (sw.skilled or 7500)
        + res_bp * (sw.researcher or 12000)) // 10000,
      0,
      10000
    )
    local rearing_drag_ppm = (weighted_skill_bp * (dem.rearing_cost_max_drag_ppm or 1350)) // 10000

    local housing_cap = math.max(1, ctx.housing_cap or (pop_persons * 2))
    local housing_occ_bp = CTX.clamp((pop_persons * 10000) // housing_cap, 0, 15000)
    local comfort_bp = CTX.clamp(dem.housing_comfort_occupancy_bp or 4500, 1000, 9000)
    local housing_effect_ppm = 0
    if housing_occ_bp > comfort_bp then
      local over = math.min(housing_occ_bp - comfort_bp, 10000 - comfort_bp)
      local span = math.max(1, 10000 - comfort_bp)
      housing_effect_ppm = -((over * (dem.housing_crowding_max_drag_ppm or 1100)) // span)
    elseif housing_occ_bp < comfort_bp then
      local spare = comfort_bp - housing_occ_bp
      housing_effect_ppm = (spare * (dem.housing_frontier_bonus_max_ppm or 350)) // comfort_bp
    end

    local net_food = ctx.net_food_milli or 0
    local food_effect_ppm = 0
    local excess_mortality_ppm = 0
    if net_food >= 0 then
      food_effect_ppm = dem.food_surplus_entry_bonus_ppm or 240
    else
      food_effect_ppm = -(dem.food_deficit_entry_drag_ppm or 900)
      excess_mortality_ppm = excess_mortality_ppm + (dem.food_deficit_excess_mortality_ppm or 850)
    end
    if ctx.local_blockade == true then
      excess_mortality_ppm = excess_mortality_ppm + (dem.blockade_excess_mortality_ppm or 450)
    end

    local happy_bp = CTX.clamp(ctx.happiness_bp or 6500, 0, 10000)
    local happy_neutral = dem.happiness_neutral_bp or 6000
    local happy_sens = dem.happiness_sensitivity_ppm or 350
    local happiness_effect_ppm = trunc_div((happy_bp - happy_neutral) * happy_sens, 4000)

    local city_tax_bp = CTX.clamp(ctx.city_tax_bp or 1000, 0, 5000)
    local tax_neutral = dem.city_tax_neutral_bp or 1000
    local tax_sens = dem.city_tax_sensitivity_ppm_per_1000bp or 220
    local tax_cap = dem.max_city_tax_effect_ppm or 450
    local city_tax_effect_ppm = CTX.clamp(trunc_div((tax_neutral - city_tax_bp) * tax_sens, 1000), -tax_cap, tax_cap)

    local min_ppm = dem.min_gross_entry_ppm or 400
    local max_ppm = dem.max_gross_entry_ppm or 4500
    local peacetime_entry_ppm = CTX.clamp(
      base_entry_ppm - rearing_drag_ppm + housing_effect_ppm + food_effect_ppm + happiness_effect_ppm + city_tax_effect_ppm,
      min_ppm,
      max_ppm
    )

    local fatigue = CTX.clamp(ctx.fatigue_bp or 0, 0, 10000)
    local pen_bp = CTX.clamp(ctx.birth_penalty_bp or 3000, 0, 10000)
    local war_fatigue_drag_ppm = (peacetime_entry_ppm * fatigue * pen_bp) // 100000000
    local effective_birth_entry_ppm = math.max(0, peacetime_entry_ppm - war_fatigue_drag_ppm)

    local prev_birth_rem = ctx.birth_rem_ppm_pop or 0
    local prev_exit_rem = ctx.exit_rem_ppm_pop or 0

    local base_num = pop * peacetime_entry_ppm + prev_birth_rem
    local baseline_births = math.max(0, base_num // 1000000)
    local act_num = pop * effective_birth_entry_ppm + prev_birth_rem
    local actual_births = math.max(0, act_num // 1000000)
    local next_birth_rem = act_num - actual_births * 1000000

    local total_exit_ppm = retirement_outflow_ppm + excess_mortality_ppm
    local exit_num = pop * total_exit_ppm + prev_exit_rem
    local total_exits = math.max(0, exit_num // 1000000)
    local next_exit_rem = exit_num - total_exits * 1000000

    local trend_bp = CTX.clamp(
      (effective_birth_entry_ppm * 10000) // math.max(1, peacetime_entry_ppm),
      0,
      dem.max_birth_trend_bp or 15000
    )
    return {
      working_career_months = career_months,
      base_entry_ppm = base_entry_ppm,
      weighted_skill_bp = weighted_skill_bp,
      rearing_drag_ppm = rearing_drag_ppm,
      housing_occupancy_bp = housing_occ_bp,
      housing_effect_ppm = housing_effect_ppm,
      food_effect_ppm = food_effect_ppm,
      happiness_effect_ppm = happiness_effect_ppm,
      city_tax_effect_ppm = city_tax_effect_ppm,
      war_fatigue_bp = fatigue,
      war_fatigue_drag_ppm = war_fatigue_drag_ppm,
      peacetime_entry_ppm = peacetime_entry_ppm,
      effective_birth_entry_ppm = effective_birth_entry_ppm,
      retirement_outflow_ppm = retirement_outflow_ppm,
      excess_mortality_ppm = excess_mortality_ppm,
      baseline_births = baseline_births,
      actual_births = actual_births,
      next_birth_rem = next_birth_rem,
      total_exits = total_exits,
      next_exit_rem = next_exit_rem,
      birth_trend_bp = trend_bp,
    }
  elseif mode == "preview_indices" then
    local d_raw = (ctx.new_raw_bp or 0) - (ctx.cur_raw_bp or 0)
    local d_alloy = (ctx.new_alloy_bp or 0) - (ctx.cur_alloy_bp or 0)
    local d_goods = (ctx.new_goods_bp or 0) - (ctx.cur_goods_bp or 0)
    local d_parts = (ctx.new_parts_bp or 0) - (ctx.cur_parts_bp or 0)
    local ship_delta = trunc_div(
      d_raw * (fpp.ship_cost_raw_wt or 15)
        + d_alloy * (fpp.ship_cost_alloy_wt or 45)
        + d_parts * (fpp.ship_cost_parts_wt or 40),
      100
    )
    local liv_delta = trunc_div(
      d_raw * (fpp.living_price_raw_wt or 50)
        + d_goods * (fpp.living_price_goods_wt or 50),
      100
    )
    return {
      ship_cost_delta_bp = ship_delta,
      living_price_delta_bp = liv_delta,
      security_fatigue_floor_bp = fpp.security_fatigue_floor_bp or 1500,
    }
  elseif mode == "burden_and_step" then
    return eval_burden_step_core(fpp, ctx)
  elseif mode == "preview_polity_batch" then
    local plans = ctx.plans or {}
    local planets = ctx.planets or {}
    local n_plans = #plans
    local n_planets = #planets
    local cur_payroll_bp = ctx.cur_payroll_bp or 0
    local cur_mode = ctx.cur_mode or "peace"
    local war = ctx.war == true
    local mobilized_cutoff_bp = ctx.mobilized_cutoff_bp or 1500
    local cur_raw_bp = ctx.cur_raw_bp or 0
    local cur_alloy_bp = ctx.cur_alloy_bp or 0
    local cur_goods_bp = ctx.cur_goods_bp or 0
    local cur_parts_bp = ctx.cur_parts_bp or 0
    local pp_weight_bp = ctx.pp_weight_bp or 0
    local casualty_weight_bp = ctx.casualty_weight_bp or 0
    local shortage_weight_bp = ctx.shortage_weight_bp or 0
    local war_amp_bp = ctx.war_amp_bp or 0
    local recovery_bp = ctx.recovery_bp or 1

    local max_delta = {}
    local sec_need = {}
    for i = 1, n_plans do
      max_delta[i] = 0
      sec_need[i] = 0
    end

    local baseline_payroll_bp = math.min(cur_payroll_bp, mobilized_cutoff_bp)
    for p_idx = 1, n_planets do
      local pl = planets[p_idx]
      local step_ctx = {
        local_wage_milli = pl.local_wage_milli or 0,
        firm_health_bp = pl.firm_health_bp or 10000,
        population = pl.population or 0,
        pop_persons = pl.pop_persons or 1,
        basket_base_milli = pl.basket_base_milli or 1,
        city_tax_bp = pl.city_tax_bp or 0,
        pp_weight_bp = pp_weight_bp,
        drafted_persons = pl.drafted_persons or 0,
        casualty_weight_bp = casualty_weight_bp,
        shortage_tags_len = pl.shortage_tags_len or 0,
        shortage_weight_bp = shortage_weight_bp,
        local_blockade = pl.local_blockade == true,
        war_amp_bp = war_amp_bp,
        recovery_bp = recovery_bp,
        payroll_tax_bp = baseline_payroll_bp,
        baseline_real_pp = 0,
        monthly_casualties = 0,
        cur_fatigue_bp = 0,
        war = false,
        plan_mode = "peace",
      }
      local baseline_pp = pl.baseline_real_pp or 0
      if baseline_pp <= 0 then
        baseline_pp = eval_burden_step_core(fpp, step_ctx).real_pp
      end

      step_ctx.payroll_tax_bp = cur_payroll_bp
      step_ctx.baseline_real_pp = baseline_pp
      step_ctx.monthly_casualties = pl.monthly_casualties or 0
      step_ctx.cur_fatigue_bp = pl.cur_fatigue_bp or 0
      step_ctx.war = war
      step_ctx.plan_mode = cur_mode
      local cur_eval = eval_burden_step_core(fpp, step_ctx)

      for i = 1, n_plans do
        local plan = plans[i]
        step_ctx.payroll_tax_bp = plan.payroll_bp or 0
        step_ctx.plan_mode = plan.mode or "peace"
        local new_eval = eval_burden_step_core(fpp, step_ctx)
        local delta = new_eval.next_fatigue_bp - cur_eval.next_fatigue_bp
        if math.abs(delta) > math.abs(max_delta[i]) then
          max_delta[i] = delta
        end
        sec_need[i] = sec_need[i] + math.max(0, new_eval.need_milli)
      end
    end

    local ship_raw_wt = fpp.ship_cost_raw_wt or 15
    local ship_alloy_wt = fpp.ship_cost_alloy_wt or 45
    local ship_parts_wt = fpp.ship_cost_parts_wt or 40
    local liv_raw_wt = fpp.living_price_raw_wt or 50
    local liv_goods_wt = fpp.living_price_goods_wt or 50

    local out_plans = {}
    for i = 1, n_plans do
      local plan = plans[i]
      local d_raw = (plan.raw_bp or 0) - cur_raw_bp
      local d_alloy = (plan.alloy_bp or 0) - cur_alloy_bp
      local d_goods = (plan.goods_bp or 0) - cur_goods_bp
      local d_parts = (plan.parts_bp or 0) - cur_parts_bp
      local ship_delta = trunc_div(
        d_raw * ship_raw_wt + d_alloy * ship_alloy_wt + d_parts * ship_parts_wt,
        100
      )
      local liv_delta = trunc_div(
        d_raw * liv_raw_wt + d_goods * liv_goods_wt,
        100
      )
      out_plans[i] = {
        max_fatigue_delta_bp = max_delta[i],
        projected_security_need_milli = sec_need[i],
        ship_cost_delta_bp = ship_delta,
        living_price_delta_bp = liv_delta,
      }
    end
    return { plans = out_plans }
  else
    -- unrest risk & stage escalation
    local fatigue = ctx.fatigue_bp or 0
    local thresh = ctx.unrest_threshold_bp or 5000
    local support = ctx.support_bp or 0
    local need_raw = math.max(1, ctx.need_milli or 0)
    local paid_raw = math.max(0, ctx.paid_milli or 0)
    local coverage = (paid_raw * 10000) // need_raw
    local cov_base = unr.risk_base_cov_bp or 5000
    local risk_bp = (((math.max(0, fatigue - thresh) * (10000 - (support // 2))) // 10000) * cov_base)
      // (cov_base + coverage)

    local stage = ctx.stage or "calm"
    local months = ctx.months or 0
    local cooldown = ctx.cooldown or 0
    local warn_months = ctx.warning_months or 0
    local unrest_cooldown = math.max(1, ctx.unrest_cooldown_months or 3)
    local roll = ctx.roll_bp or 99999

    if fatigue < thresh or risk_bp == 0 then
      local next_stage = "calm"
      if stage == "rebellion" then
        next_stage = "sabotage"
      elseif stage == "sabotage" then
        next_stage = "strike"
      elseif stage == "strike" then
        next_stage = "warning"
      else
        next_stage = "calm"
        warn_months = 0
      end
      if fatigue < (unr.calm_reset_fatigue_bp or 2500) then
        next_stage = "calm"
        warn_months = 0
      end
      return {
        risk_bp = risk_bp,
        unrest = false,
        next_stage = next_stage,
        next_cooldown = math.max(0, cooldown - 1),
        next_warning_months = warn_months,
        entered_warning = false,
      }
    end

    if stage == "calm" then
      local entered = false
      local next_stage = "calm"
      if months >= (unr.warning_min_months or 2) then
        next_stage = "warning"
        warn_months = 1
        entered = true
      end
      return {
        risk_bp = risk_bp,
        unrest = false,
        next_stage = next_stage,
        next_cooldown = math.max(0, cooldown - 1),
        next_warning_months = warn_months,
        entered_warning = entered,
      }
    end

    local can_roll = (cooldown == 0) and (months >= (unr.roll_min_months or 3))
    local next_cd = math.max(0, cooldown - 1)
    if can_roll and roll < risk_bp then
      local next_stage = "strike"
      if stage == "strike" then
        next_stage = "sabotage"
      elseif stage == "sabotage" or stage == "rebellion" then
        next_stage = "rebellion"
      end
      if next_stage == "rebellion" then
        next_cd = unrest_cooldown + (unr.rebellion_extra_cooldown or 1)
      else
        next_cd = unrest_cooldown
      end
      return {
        risk_bp = risk_bp,
        unrest = true,
        next_stage = next_stage,
        next_cooldown = next_cd,
        next_warning_months = warn_months,
        entered_warning = false,
        strike_stability_hit_bp = unr.strike_stability_hit_bp or 450,
        strike_happiness_hit_bp = unr.strike_happiness_hit_bp or 350,
        strike_firm_eff_hit_bp = unr.strike_firm_eff_hit_bp or 250,
        strike_firm_eff_floor_bp = unr.strike_firm_eff_floor_bp or 4000,
        sabotage_stability_hit_bp = unr.sabotage_stability_hit_bp or 750,
        sabotage_infra_hit_bp = unr.sabotage_infra_hit_bp or 400,
        sabotage_inventory_keep_bp = unr.sabotage_inventory_keep_bp or 8500,
        rebellion_stability_hit_bp = unr.rebellion_stability_hit_bp or 1200,
        rebellion_happiness_hit_bp = unr.rebellion_happiness_hit_bp or 800,
        rebellion_starbase_keep_pct = unr.rebellion_starbase_keep_pct or 75,
      }
    end

    return {
      risk_bp = risk_bp,
      unrest = false,
      next_stage = stage,
      next_cooldown = next_cd,
      next_warning_months = warn_months + 1,
      entered_warning = false,
    }
  end
end

return M
