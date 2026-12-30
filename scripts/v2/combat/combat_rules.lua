-- StarCompany V2 战斗克制、残骸取证、活体切除、外交战争指令、情报与战时动员规则脚本 (`scripts/v2/combat/combat_rules.lua`)
-- 全部数值均从冻结 `DATA.combat.*` 读取，纯整数确定性运算，零浮点，支持热重载与 Mod 覆盖。

local M = {}

-- 1. 根据观测敌方武装配比分类克制标签
function M.classify_counter_strategy(ctx)
  if ctx.is_void_swarm == true then
    return { tag = "anti_bio_swarm_thermal_pd" }
  end
  local cfg = DATA.combat.combat_formulas.human_wreckage_intel
  local depth = ctx.intel_depth_bp or 0
  if depth < cfg.classify_min_depth_bp then
    return { tag = "balanced_recon" }
  end
  if (ctx.observed_missile_bp or 0) >= cfg.classify_missile_min_bp then
    return { tag = "anti_missile_swarm" }
  elseif (ctx.observed_thermal_bp or 0) >= cfg.classify_thermal_min_bp then
    return { tag = "anti_thermal_beam" }
  elseif (ctx.observed_kinetic_bp or 0) >= cfg.classify_kinetic_min_bp or (ctx.observed_heavy_armor_bp or 0) >= cfg.classify_armor_min_bp then
    return { tag = "anti_kinetic_heavy" }
  else
    return { tag = "anti_boarding_assault" }
  end
end

-- 2. 人类列强残骸情报矛与盾克制倍率计算
function M.compute_human_intel_modifiers(ctx)
  local cfg = DATA.combat.combat_formulas.human_wreckage_intel
  local depth = CTX.clamp(ctx.intel_depth_bp or 0, 0, 10000)
  if depth < cfg.min_active_depth_bp then
    return {
      kinetic_mult_bp = 10000,
      thermal_mult_bp = 10000,
      missile_mult_bp = 10000,
      incoming_mitigation_bp = 10000,
    }
  end

  local kin_m = 10000
  local thm_m = 10000
  local mis_m = 10000
  local kin_r = ctx.observed_kin_resist_bp or 0
  local thm_r = ctx.observed_thm_resist_bp or 0
  local pd_r = ctx.observed_pd_ratio_bp or 0

  if kin_r >= thm_r + cfg.resist_asymmetry_threshold_bp then
    thm_m = thm_m + (depth * cfg.asymmetry_primary_bonus_bp) // 10000
    mis_m = mis_m + (depth * cfg.asymmetry_missile_bonus_bp) // 10000
  elseif thm_r >= kin_r + cfg.resist_asymmetry_threshold_bp then
    kin_m = kin_m + (depth * cfg.asymmetry_primary_bonus_bp) // 10000
  else
    kin_m = kin_m + (depth * cfg.balanced_calibration_bonus_bp) // 10000
    thm_m = thm_m + (depth * cfg.balanced_calibration_bonus_bp) // 10000
  end

  if pd_r < cfg.thin_pd_threshold_bp then
    mis_m = mis_m + (depth * cfg.thin_pd_missile_bonus_bp) // 10000
  end

  local mit = CTX.clamp(
    10000 - (depth * cfg.incoming_mitigation_span_bp) // 10000,
    cfg.incoming_mitigation_min_bp,
    10000
  )

  return {
    kinetic_mult_bp = CTX.clamp(kin_m, 10000, cfg.max_volley_mult_bp),
    thermal_mult_bp = CTX.clamp(thm_m, 10000, cfg.max_volley_mult_bp),
    missile_mult_bp = CTX.clamp(mis_m, 10000, cfg.max_volley_mult_bp),
    incoming_mitigation_bp = mit,
  }
end

-- 3. 活体虫舰跳帮样本切除收益与幕次上限
function M.compute_bio_excision_gain(ctx)
  local cfg = DATA.combat.combat_formulas.bio_excision
  local raw = cfg.other_hull_raw_bp
  if ctx.is_battleship == true then
    raw = cfg.battleship_raw_bp
  end
  local eff_before = ctx.eff_before_bp or 0
  local rem_act = 0
  if eff_before < cfg.act1_threshold_bp then
    rem_act = cfg.act1_ceiling_bp - eff_before
  elseif eff_before < cfg.act2_threshold_bp then
    rem_act = cfg.act2_ceiling_bp - eff_before
  end
  if rem_act < 0 then
    rem_act = 0
  end
  local rem_galaxy = cfg.galaxy_crisis_cap_bp - (ctx.galaxy_used_bp or 0)
  if rem_galaxy < 0 then
    rem_galaxy = 0
  end
  local rem_polity = cfg.polity_crisis_cap_bp - (ctx.polity_used_bp or 0)
  if rem_polity < 0 then
    rem_polity = 0
  end
  local gain = raw
  if rem_polity < gain then gain = rem_polity end
  if rem_galaxy < gain then gain = rem_galaxy end
  if rem_act < gain then gain = rem_act end
  local global_step = (gain * cfg.global_propagation_pct) // 100
  return {
    gain_bp = gain,
    global_step_bp = global_step,
  }
end

-- 4. 单回合残骸取证深度增长计算 (同时支持科技表征观测乘数 `obs_mult_bp`)
function M.compute_wreckage_depth_gain(ctx)
  local cfg = DATA.combat.combat_formulas.human_wreckage_intel
  local kills = ctx.enemy_hulls_destroyed or 0
  local losses = ctx.own_hulls_lost or 0
  local obs_mult_bp = ctx.obs_mult_bp or 10000
  local samples_added = 1 + kills * 2 + CTX.clamp(losses, 0, 2)
  if ctx.is_void_swarm == true then
    local raw = cfg.swarm_round_base_depth_gain
      + kills * cfg.swarm_round_kill_depth_gain
      + losses * cfg.swarm_round_loss_depth_gain
    local scaled = (raw * obs_mult_bp) // 10000
    local depth_gain = CTX.clamp(scaled, 1, cfg.swarm_round_depth_cap)
    local global_gain = (depth_gain * cfg.swarm_global_share_pct) // 100
    if global_gain < cfg.swarm_global_min_gain then
      global_gain = cfg.swarm_global_min_gain
    end
    return {
      samples_added = samples_added,
      depth_gain_bp = depth_gain,
      global_gain_bp = global_gain,
      smooth_old_pct = cfg.smooth_old_weight_pct,
      smooth_new_pct = cfg.smooth_new_weight_pct,
    }
  else
    local raw = cfg.human_round_base_depth_gain
      + kills * cfg.human_round_kill_depth_gain
      + losses * cfg.human_round_loss_depth_gain
    local scaled = (raw * obs_mult_bp) // 10000
    local depth_gain = CTX.clamp(scaled, 1, cfg.human_round_depth_cap)
    return {
      samples_added = samples_added,
      depth_gain_bp = depth_gain,
      global_gain_bp = 0,
      smooth_old_pct = cfg.smooth_old_weight_pct,
      smooth_new_pct = cfg.smooth_new_weight_pct,
    }
  end
end

-- 5. 星港月度和平重建与首都围城与迁都规则
function M.evaluate_starbase_and_siege_policy(ctx)
  local cfg = DATA.combat.combat_formulas.starbase_and_siege
  local cap_swarm_occ = ctx.cap_swarm_occ == true
  local swarm_present = ctx.swarm_present == true
  local cap_devoured = ctx.cap_devoured == true
  local cap_occupied_any = ctx.cap_occupied_any == true
  local cur_months = ctx.capital_occupied_months or 0

  local active_siege = cap_occupied_any
  if cap_swarm_occ then
    active_siege = swarm_present or cap_devoured
  end

  local next_months = 0
  if active_siege then
    next_months = cur_months + 1
  elseif cap_swarm_occ then
    next_months = cur_months - cfg.swarm_unmanned_occ_decay_months
    if next_months < 0 then
      next_months = 0
    end
  end

  local fall_months = cfg.human_capital_fall_months
  if cap_swarm_occ then
    fall_months = cfg.swarm_capital_fall_months
  end

  return {
    next_capital_occupied_months = next_months,
    fall_threshold_months = fall_months,
    capital_falls_now = next_months >= fall_months,
    allow_unmanned_swarm_relocation = cap_swarm_occ,
    relocation_stability_penalty_bp = cfg.relocation_stability_penalty_bp,
    relocation_stability_floor_bp = cfg.relocation_stability_floor_bp,
  }
end

-- 6. 跳帮战术计划选择规则 (`select_boarding_assault_plan`)
function M.select_boarding_assault_plan(ctx)
  local cfg = DATA.combat.combat_formulas.boarding_tactics
  local bio = DATA.combat.combat_formulas.bio_excision
  if ctx.is_void_swarm == true then
    local sample_done = ctx.sample_done == true
    local eff_intel = ctx.eff_swarm_intel_bp or 0
    local gal_excision = ctx.galaxy_bio_excision_bp or 0
    if (not sample_done) and eff_intel < bio.act2_threshold_bp and gal_excision < bio.galaxy_crisis_cap_bp then
      return { plan = "visceral_sample" }
    end
    return { plan = "destroy_magazine" }
  end

  local cmd_sz = ctx.target_cmd_size or 1
  local target_accel = ctx.target_accel_milli or 0
  local enemy_fp_ratio_bp = ctx.enemy_fp_ratio_bp or 10000
  local attacker_is_wild = ctx.attacker_is_wild == true
  local already_sabotaged = ctx.already_sabotaged == true
  local can_capture = true
  if ctx.can_capture_hull == false then
    can_capture = false
  end

  if attacker_is_wild then
    if can_capture and cmd_sz >= cfg.capture_min_cmd_size then
      return { plan = "capture_intact" }
    end
    return { plan = "destroy_magazine" }
  end
  if can_capture and cmd_sz >= cfg.capture_min_cmd_size and enemy_fp_ratio_bp < cfg.destroy_magazine_fp_ratio_bp then
    return { plan = "capture_intact" }
  elseif (not already_sabotaged) and target_accel >= cfg.sabotage_accel_threshold_milli then
    return { plan = "sabotage_propulsion" }
  elseif enemy_fp_ratio_bp >= cfg.destroy_magazine_fp_ratio_bp then
    return { plan = "destroy_magazine" }
  else
    return { plan = "delay_and_attrit" }
  end
end

-- 7. 月度战斗情报院精炼与盟友共享规则
function M.evaluate_intel_lab_month(ctx)
  local lab = DATA.combat.combat_formulas.intel_lab_and_sharing
  local swarm_active = ctx.swarm_active == true
  local samples = ctx.wreckage_samples_collected or 0
  local max_lab_obs_bp = ctx.max_lab_obs_bp or 10000
  local swarm_passive_gain_bp = 0
  if swarm_active and samples > 0 then
    local sample_bonus = samples * lab.swarm_lab_per_sample_gain_bp
    if sample_bonus > lab.swarm_lab_per_sample_cap_bp then
      sample_bonus = lab.swarm_lab_per_sample_cap_bp
    end
    local raw = ((lab.swarm_lab_passive_base_gain_bp + sample_bonus) * max_lab_obs_bp) // 10000
    swarm_passive_gain_bp = CTX.clamp(raw, 25, lab.swarm_lab_monthly_cap_bp)
  end
  return {
    swarm_passive_gain_bp = swarm_passive_gain_bp,
    act1_milestone_bp = lab.swarm_act1_milestone_bp,
    act2_milestone_bp = lab.swarm_act2_milestone_bp,
    act3_milestone_bp = lab.swarm_act3_milestone_bp,
    trade_pact_share_num = lab.trade_pact_swarm_share_num,
    trade_pact_share_den = lab.trade_pact_swarm_share_den,
    human_decay_with_lab_bp = lab.human_monthly_decay_with_lab_bp,
    human_decay_no_lab_bp = lab.human_monthly_decay_no_lab_bp,
    human_refinement_min_samples = lab.human_lab_refinement_min_samples,
    human_refinement_max_depth_bp = lab.human_lab_refinement_max_depth_bp,
    human_refinement_gain_bp = lab.human_lab_refinement_gain_bp,
  }
end

-- 8. 征兵训练与退伍复员指令规则 (`draft_and_train_crew` / `demobilize_reserve_crew`)
function M.evaluate_draft_and_demob_policy(ctx)
  local cd = DATA.combat.naval_and_regional.commands_and_diplomacy
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local total_persons = ctx.total_persons or 0
  local civilian_persons = ctx.civilian_persons or 0
  local already_drafted = ctx.monthly_drafted_persons or 0
  local base_draft_rate_bp = ctx.max_draft_rate_bp or 500
  local cent_bonus = cpl.centralized_draft_rate_bonus_bp or 1500
  local is_cent = ctx.is_centralized_mil == true
  local has_task = ctx.has_task_command == true
  local def_bp = ctx.deference_bp or 5000
  -- Two-sided military organization trade-off:
  -- Centralized/high-deference conscript forces expand mass draft ceiling;
  -- task-command professional forces keep a tighter draft ceiling in exchange for elite crew training.
  local draft_rate_mult_bp = CTX.clamp(
    10000
      + (is_cent and cent_bonus or 0)
      - (has_task and (cent_bonus // 2) or 0)
      + (((def_bp - 5000) * cent_bonus) // 25000),
    7500,
    14000
  )
  local max_draft_rate_bp = math.max(100, CTX.mul_bp(base_draft_rate_bp, draft_rate_mult_bp))
  local surv_floor_bp = cd.survival_workforce_floor_bp or 2500

  local protected_bp = ctx.reserved_labor_bp
  if protected_bp == nil then
    local res_bp = cd.ai_default_reserved_labor_bp or 2000
    if ctx.is_player_polity == true then
      res_bp = ctx.charter_reserved_labor_bp or 0
    end
    protected_bp = CTX.clamp(surv_floor_bp + res_bp, surv_floor_bp, 9500)
  else
    protected_bp = CTX.clamp(protected_bp, surv_floor_bp, 9500)
  end

  local monthly_cap = (total_persons * max_draft_rate_bp) // 10000
  local remaining_cap = monthly_cap - already_drafted
  if remaining_cap < 0 then
    remaining_cap = 0
  end
  local protected_floor = (total_persons * protected_bp + 9999) // 10000
  local draftable_civ = civilian_persons - protected_floor
  if draftable_civ < 0 then
    draftable_civ = 0
  end
  local req = ctx.requested_persons or 0
  local exceeds_monthly_cap = (already_drafted + req) > monthly_cap
  local below_protected_floor = (civilian_persons - req) < protected_floor

  local clamped = req
  if remaining_cap < clamped then clamped = remaining_cap end
  if draftable_civ < clamped then clamped = draftable_civ end
  if clamped < 0 then clamped = 0 end

  local actual = req
  if req <= 0 or exceeds_monthly_cap or below_protected_floor then
    actual = 0
  end

  local res_pool = math.max(0, ctx.mil_reserve_persons or 0)
  local res_cover_bp = (actual > 0) and CTX.clamp((res_pool * 10000) // math.max(1, actual), 0, 10000) or 0
  local res_disc_w = cpl.mil_reserve_draft_discount_bp or 3000
  local honor_disc = (ctx.has_mil_honor_citation == true) and 600 or 0
  local status_disc = (((ctx.status_sensitivity_bp or 5000) - 5000) * 1000) // 10000
  local cost_mult_bp = CTX.clamp(
    10000 - ((res_cover_bp * res_disc_w) // 10000) - honor_disc - status_disc + (has_task and 1000 or 0),
    5500,
    13500
  )
  local rate = math.max(1, CTX.mul_bp(cd.training_cost_per_1k_persons_milli or 15000, cost_mult_bp))
  local fee_milli = 0
  if actual > 0 then
    fee_milli = (actual * rate + 999) // 1000
    if fee_milli < 1000 then
      fee_milli = 1000
    end
  end

  local sk_bp = ctx.skilled_plus_bp or 2000
  local mil_kpi = ctx.mil_org_kpi_bp or 10000
  local sk_shift = (sk_bp > 2500) and ((sk_bp - 2500) // 4) or 0
  local days_mult_bp = CTX.clamp(
    10000 - ((res_cover_bp * res_disc_w) // 15000) - sk_shift - ((mil_kpi - 10000) // 4),
    5500,
    13000
  )
  local train_days = math.max(10, CTX.mul_bp(cd.training_duration_days or 60, days_mult_bp))

  return {
    monthly_cap = monthly_cap,
    protected_bp = protected_bp,
    protected_floor = protected_floor,
    exceeds_monthly_cap = exceeds_monthly_cap,
    below_protected_floor = below_protected_floor,
    clamped_persons = clamped,
    actual_persons = actual,
    fee_milli = fee_milli,
    training_duration_days = train_days,
    demob_duration_days = cd.demob_duration_days,
  }
end

-- 9. 勘探、宣称与殖民指令成本及参数规则
function M.evaluate_frontier_expansion_cost(ctx)
  local cd = DATA.combat.naval_and_regional.commands_and_diplomacy
  local survey_milli = cd.system_survey_cost_trade * 1000
  if ctx.has_astral_beacon == true then
    survey_milli = (survey_milli * cd.astral_beacon_survey_mult_bp) // 10000
    if survey_milli < cd.astral_beacon_survey_min_milli then
      survey_milli = cd.astral_beacon_survey_min_milli
    end
  end
  return {
    survey_fee_milli = survey_milli,
    claim_fee_milli = cd.system_claim_cost_trade * 1000,
    colonize_fee_milli = cd.planet_colonize_cost_trade * 1000,
    colony_init_months = cd.colony_init_months,
    colony_init_population = cd.colony_init_population,
  }
end

-- 10. 外交停战、附庸与战争目标切换规则
function M.evaluate_diplomacy_and_peace(ctx)
  local cd = DATA.combat.naval_and_regional.commands_and_diplomacy
  local war_score_a = ctx.actor_war_score_bp or 0
  local war_score_b = ctx.target_war_score_bp or (-war_score_a)
  local occ_a = ctx.actor_occupied_systems or 0
  local occ_b = ctx.target_occupied_systems or 0
  local goal_a = ctx.actor_goal or "defeat_invader"
  local goal_b = ctx.target_goal or "defeat_invader"
  local thresh = cd.vassal_war_score_threshold_bp
  local actor_vassal_ok = (goal_a == "vassalize") and (occ_a > 0 or war_score_a >= thresh)
  local target_vassal_ok = (not actor_vassal_ok) and (goal_b == "vassalize") and (occ_b > 0 or war_score_b >= thresh)
  return {
    truce_duration_months = cd.truce_duration_months,
    vassal_eligible = (occ_a > 0 or war_score_a >= thresh),
    actor_vassal_eligible = actor_vassal_ok,
    target_vassal_eligible = target_vassal_ok,
    vassal_war_score_threshold_bp = thresh,
    vassal_tribute_bp = cd.vassal_tribute_bp,
    vassal_duration_months = cd.vassal_duration_months,
    peace_starbase_restore_div = cd.peace_starbase_restore_div,
    liberation_starbase_restore_div = cd.liberation_starbase_restore_div,
    liberation_starbase_min_hp = cd.liberation_starbase_min_hp,
    war_goal_switch_initiator_shock_bp = cd.war_goal_switch_initiator_shock_bp,
    war_goal_switch_defender_shock_bp = cd.war_goal_switch_defender_shock_bp,
  }
end

-- 11. 敌舰内部蓝图间谍渗透规则 (`infiltrate_ship_intel`)
function M.evaluate_espionage_probe(ctx)
  local esp = DATA.combat.intel_and_mobilization.ship_espionage
  local deep = ctx.deep_core_focus == true
  local fee_milli = esp.standard_fee_milli
  local max_reveal = esp.standard_reveal_cells
  if deep then
    fee_milli = esp.deep_core_fee_milli
    max_reveal = esp.deep_core_reveal_cells
  end
  return {
    fee_milli = fee_milli,
    max_reveal_cells = max_reveal,
    cooldown_days = esp.cooldown_days,
  }
end

-- 12. 战时金融与前线集结月结规则 (`mobilization::close_month`)
function M.evaluate_mobilization_month(ctx)
  local mob = DATA.combat.intel_and_mobilization.mobilization
  local prev_basket = ctx.prev_basket_milli or 0
  local cur_basket = ctx.cur_basket_milli or 0
  local inflation_bp = 0
  if prev_basket > 0 then
    local diff = cur_basket - prev_basket
    local raw_infl = 0
    if (diff < 0) then
      raw_infl = -(((-diff) * 10000) // prev_basket)
    else
      raw_infl = (diff * 10000) // prev_basket
    end
    inflation_bp = CTX.clamp(raw_infl, -10000, 10000)
  elseif ctx.base_inflation_bp ~= nil then
    local gdp_milli = ctx.monthly_gdp_milli or 1
    if gdp_milli < 1 then gdp_milli = 1 end
    local mandate_milli = ctx.mandate_spending_milli or 0
    local mandate_bp = CTX.clamp((mandate_milli * 10000) // gdp_milli, 0, 10000)
    local base_infl = ctx.base_inflation_bp or 0
    local max_infl = ctx.max_inflation_bp or 2500
    inflation_bp = CTX.clamp(
      base_infl + (mandate_bp * base_infl) // math.max(1, mob.mandate_weight_den),
      0,
      max_infl
    )
  end

  local tax_milli = ctx.last_monthly_tax_milli or 0
  local cap_milli = tax_milli * mob.war_bond_cap_tax_months
  if cap_milli < mob.war_bond_cap_floor_milli then
    cap_milli = mob.war_bond_cap_floor_milli
  end

  local hh_bal_milli = ctx.households_balance_milli or 0
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local sav_wb_w = cpl.savings_to_war_bond_scale_bp or 5000
  local wb_mult_bp = CTX.clamp(
    10000 + (((ctx.savings_bp or 0) * sav_wb_w) // 10000) + ((((ctx.stranger_trust_bp or 5000) - 5000) * sav_wb_w) // 20000),
    6500,
    15000
  )
  local max_sub_bp = CTX.clamp(CTX.mul_bp(ctx.max_household_sub_bp or 3500, wb_mult_bp), 1500, 7500)
  local sub_limit_milli = (hh_bal_milli * max_sub_bp) // 10000

  local offer_milli = ctx.monthly_offer_milli or 0
  local net_wage = ctx.net_wage_milli or 0
  local eff_offer = offer_milli
  if net_wage < eff_offer then
    eff_offer = net_wage
  end
  if eff_offer < 0 then
    eff_offer = 0
  end

  return {
    inflation_bp = inflation_bp,
    war_bond_cap_milli = cap_milli,
    effective_offer_milli = eff_offer,
    household_sub_limit_milli = sub_limit_milli,
    unmatured_haircut_bp = mob.unmatured_haircut_bp,
    legacy_migration_coupon_bp = mob.legacy_migration_coupon_bp,
    staging_request_expiry_months = mob.staging_request_expiry_months,
  }
end

-- 13. 星港击毁后占领或制轨战果分判定 (`occupation::on_starbase_destroyed`)
function M.evaluate_starbase_destroyed_war_score(ctx)
  local occ = DATA.combat.intel_and_mobilization.occupation
  local has_inhabited = ctx.has_inhabited_planets == true
  local score_bp = occ.starbase_capture_empty_war_score_bp
  if has_inhabited then
    score_bp = occ.orbital_supremacy_war_score_bp
  end
  return {
    war_score_delta_bp = score_bp,
  }
end

return M
