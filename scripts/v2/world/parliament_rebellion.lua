-- StarCompany V2 议会共和制与贵族/总督叛乱演化策略脚本 (`scripts/v2/world/parliament_rebellion.lua`)
-- 100% 纯整数确定性（零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`）。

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

local function rp_root()
  if DATA and DATA.world and DATA.world.voyagers_blindbox_rebellion
    and DATA.world.voyagers_blindbox_rebellion.rebellion_parliament
  then
    return DATA.world.voyagers_blindbox_rebellion.rebellion_parliament
  end
  return {}
end

local function reb_cfg(key, fallback)
  local r = rp_root()
  if r[key] ~= nil then
    return r[key]
  end
  return fallback
end

-- 1. 宏观政体政治评估 (`evaluate_polity_politics`)
function M.evaluate_polity_politics(ctx)
  if ctx.gate then
    if ctx.gate == "tax" then
      return { restricted = (ctx.new_bp or 0) > (ctx.current_bp or 0)
        or (ctx.new_ind_bp or 0) > (ctx.current_ind_bp or 0) or ctx.adds_consumption == true }
    elseif ctx.gate == "retention" then
      return { restricted = ctx.new_bp < ctx.current_bp }
    end
    return { restricted = ctx.gate == "declare_war" or ctx.gate == "shutdown_yard"
      or ctx.gate == "feudal_fief" or ctx.gate == "revoke_house" or ctx.gate == "enfeoff_noble" }
  end
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local lit_w = cpl.literacy_feudal_grievance_bp or 2500
  local lit_bp = ctx.literate_plus_bp or 3000
  local open_bp = ctx.edu_openness_bp or 0

  -- Continuous observable civic engagement effect on war-peace petition sensitivity (zero artificial deadbands or hidden-truth spray).
  local low_sup = CTX.clamp(
    reb_cfg("peace_petition_low_support_bp", 3800) + (((lit_bp - 3000) + open_bp) * lit_w) // 25000,
    2000,
    6500
  )
  local high_fat = reb_cfg("peace_petition_high_fatigue_bp", 5500)
  local launch_griev = reb_cfg("rebellion_launch_grievance_bp", 7800)
  local min_mem = reb_cfg("rebellion_min_members", 2)
  local rep_share = reb_cfg("republic_reform_gov_share_bp", 5000)

  local at_war = ctx.at_war == true
  local ws = ctx.war_support_bp or 10000
  local fat = ctx.max_planet_fatigue_bp or 0
  local trigger_petition = at_war and (ws < low_sup or fat >= high_fat)

  local members = ctx.pact_member_count or 0
  local avg_g = ctx.pact_avg_grievance_bp or 0
  local closed_loop = ctx.pact_has_closed_supply_loop == true
  local eff_g = avg_g
  if closed_loop then
    eff_g = eff_g + reb_cfg("closed_loop_urgency_bonus_bp", 850)
  end

  local launch_rebellion = (members >= min_mem) and (eff_g >= launch_griev)
  local gov_cnt = ctx.governor_member_count or 0
  local nob_cnt = ctx.noble_member_count or 0
  local total_leaders = gov_cnt + nob_cnt
  local target = "feudal_usurpation"
  if total_leaders > 0 and (gov_cnt * 10000) // total_leaders >= rep_share then
    target = "parliamentary_republic"
  elseif members == 1 or (not closed_loop) then
    target = "secession"
  end

  return {
    trigger_peace_petition = trigger_petition,
    launch_rebellion = launch_rebellion,
    rebel_regime_target = target,
    urgency_bp = CTX.clamp(eff_g, 0, 10000),
  }
end

-- 2. 君主指令触发的即时不满度反应 (`evaluate_command_grievance`)
function M.evaluate_command_grievance(ctx)
  local cg = rp_root().command_grievances or {}
  local kind = ctx.cmd_kind or ""
  if kind == "shutdown_yard" then
    if ctx.shutdown == true then
      return { delta_bp = cg.shutdown_yard_bump_bp or 1800, reason_zh = "皇室强行查封关停地方总督船厂" }
    else
      return { delta_bp = -(cg.reopen_yard_relief_bp or 600), reason_zh = "" }
    end
  elseif kind == "enfeoff_noble" then
    local due = ctx.due_bp or 3000
    local cut = cg.harsh_fief_due_cutoff_bp or 3800
    if due > cut then
      local bump = (cg.harsh_fief_base_bp or 500) + ((due - cut) // math.max(1, cg.harsh_fief_div or 3))
      return { delta_bp = bump, reason_zh = "苛刻分封贡赋率(>38%)" }
    end
    return { delta_bp = 0, reason_zh = "" }
  elseif kind == "set_governor_retention" then
    local ret = ctx.local_retention_bp or 3500
    local low_cut = cg.low_gov_ret_cutoff_bp or 1500
    if ret < low_cut then
      local bump = (cg.low_gov_ret_base_bp or 700) + ((low_cut - ret) // math.max(1, cg.low_gov_ret_div or 2))
      return { delta_bp = bump, reason_zh = "地方财政留存遭压榨(<15%)" }
    elseif ret >= (cg.high_gov_ret_tier1_bp or 4000) then
      return { delta_bp = -(cg.high_gov_ret_relief1_bp or 550), reason_zh = "" }
    elseif ret >= (cg.high_gov_ret_tier2_bp or 3500) then
      return { delta_bp = -(cg.high_gov_ret_relief2_bp or 450), reason_zh = "" }
    end
    return { delta_bp = 0, reason_zh = "" }
  elseif kind == "revoke_house" then
    return {
      delta_bp = cg.revoke_target_bump_bp or 3500,
      peer_delta_bp = cg.revoke_peer_bump_bp or 1800,
      reason_zh = "皇室下诏削藩夺爵",
      peer_reason_zh = "兔死狐悲：皇室单方削藩毁约",
    }
  elseif kind == "dismiss_governor" then
    return {
      delta_bp = cg.dismiss_target_bump_bp or 1100,
      peer_delta_bp = cg.dismiss_peer_bump_bp or 450,
      reason_zh = "皇室任意罢免在任流官总督",
      peer_reason_zh = "流官群体寒心：总督遭无过罢免",
    }
  elseif kind == "appease_house" then
    local gift_100cr = math.max(0, ctx.gift_milli or 0) // 100000
    local relief = CTX.clamp(
      gift_100cr * (cg.appease_relief_per_100cr_bp or 250),
      cg.appease_relief_min_bp or 350,
      cg.appease_relief_max_bp or 1600
    )
    return { delta_bp = -relief, reason_zh = "" }
  elseif kind == "set_poll_tax_tier" then
    local tier = ctx.tier or "medium"
    if tier == "very_high" then
      return { delta_bp = cg.poll_very_high_bump_bp or 700, reason_zh = "帝国强征重度人头税" }
    elseif tier == "high" then
      return { delta_bp = cg.poll_high_bump_bp or 350, reason_zh = "帝国强征重度人头税" }
    end
    return { delta_bp = 0, reason_zh = "" }
  elseif kind == "set_sector_tax" then
    local tax = ctx.tax_bp or 0
    local cut = cg.sector_tax_cutoff_bp or 2800
    if tax > cut then
      local bump = (cg.sector_tax_base_bp or 300) + ((tax - cut) // math.max(1, cg.sector_tax_div or 4))
      local rsn = "全国大幅加征行业企业税"
      if ctx.single_planet == true then
        rsn = "重征属地行业企业苛税"
      end
      return { delta_bp = bump, reason_zh = rsn }
    end
    return { delta_bp = 0, reason_zh = "" }
  elseif kind == "set_planet_tax" then
    local ind = ctx.industry_tax_bp or 0
    local tier = ctx.tier or "medium"
    if ind > (cg.sector_tax_cutoff_bp or 2800) or tier == "high" or tier == "very_high" then
      return { delta_bp = cg.planet_tax_bump_bp or 550, reason_zh = "单星苛税盘剥法令" }
    end
    return { delta_bp = 0, reason_zh = "" }
  elseif kind == "set_corp_tax_rate" then
    if (ctx.new_tax_bp or 0) >= (cg.corp_tax_cutoff_bp or 3000) then
      return { delta_bp = cg.corp_tax_bump_bp or 350, reason_zh = "单方颁布惩罚性特许重税诏令" }
    end
    return { delta_bp = 0, reason_zh = "" }
  elseif kind == "issue_requisition" then
    return { delta_bp = cg.requisition_bump_bp or 400, reason_zh = "皇室强制军工征用令冲击产权" }
  end
  return { delta_bp = 0, reason_zh = "" }
end

-- 3. 月度各封地与行省不满度演化 (`evaluate_monthly_grievances`)
function M.evaluate_monthly_grievances(ctx)
  local mg = rp_root().monthly_grievance or {}
  local mt = rp_root().magnate_turmoil or {}
  local is_feudal_regime = ctx.is_feudal_regime == true
  local at_war = ctx.at_external_war == true
  local leg_crisis = ctx.legitimacy_crisis == true
  local turmoil_stage = ctx.turmoil_stage or "stable"
  local regent_hid = ctx.regent_house_id or ""
  local ally_map = {}
  local allies = ctx.regent_ally_houses or {}
  for i = 1, #allies do
    ally_map[allies[i]] = true
  end
  if regent_hid ~= "" then
    ally_map[regent_hid] = true
  end
  local items = ctx.planets or {}
  local out = {}

  for i = 1, #items do
    local it = items[i]
    local tax_delta = 0
    local reason = ""
    local poll = it.poll_tier or "medium"
    if poll == "very_high" then
      tax_delta = tax_delta + (mg.poll_very_high_bp or 500)
      reason = "帝国长期横征暴敛(极高人头苛税)"
    elseif poll == "high" then
      tax_delta = tax_delta + (mg.poll_high_bp or 220)
      reason = "帝国高额人头税负压迫"
    end

    local sec_tax = it.max_sec_tax_bp or 1500
    if sec_tax > (mg.sec_tax_high_cutoff_bp or 2800) then
      tax_delta = tax_delta
        + ((sec_tax - (mg.sec_tax_high_cutoff_bp or 2800)) // math.max(1, mg.sec_tax_high_div or 5))
        + (mg.sec_tax_high_add_bp or 220)
      reason = "属地行业企业重税盘剥(>28%)"
    elseif is_feudal_regime and sec_tax > (mg.sec_tax_feudal_cutoff_bp or 1850) then
      tax_delta = tax_delta
        + ((sec_tax - (mg.sec_tax_feudal_cutoff_bp or 1850)) // math.max(1, mg.sec_tax_feudal_div or 6))
        + (mg.sec_tax_feudal_add_bp or 90)
      if reason == "" then
        reason = "专制皇室加征属地行业企业重税"
      end
    end

    local city_tax = it.city_tax_bp or 1000
    if is_feudal_regime and city_tax > (mg.city_tax_feudal_cutoff_bp or 1300) then
      tax_delta = tax_delta
        + ((city_tax - (mg.city_tax_feudal_cutoff_bp or 1300)) // math.max(1, mg.city_tax_feudal_div or 5))
        + (mg.city_tax_feudal_add_bp or 85)
      if reason == "" then
        reason = "无代议士加征城市消费苛税"
      end
    end

    local fat = it.fatigue_bp or 0
    if fat >= (mg.fatigue_severe_cutoff_bp or 4800) then
      tax_delta = tax_delta
        + ((fat - (mg.fatigue_severe_cutoff_bp or 4800)) // math.max(1, mg.fatigue_severe_div or 14))
        + (mg.fatigue_severe_add_bp or 220)
      if reason == "" then
        reason = "长期战乱征兵与民生疲敝引发地方反弹"
      end
    elseif at_war and fat >= (mg.fatigue_war_cutoff_bp or 1800) then
      tax_delta = tax_delta
        + ((fat - (mg.fatigue_war_cutoff_bp or 1800)) // math.max(1, mg.fatigue_war_div or 16))
        + (mg.fatigue_war_add_bp or 135)
      if reason == "" then
        reason = "战时军费征调与兵役疲敝"
      end
    elseif fat >= (mg.fatigue_high_cutoff_bp or 3600) then
      tax_delta = tax_delta
        + ((fat - (mg.fatigue_high_cutoff_bp or 3600)) // math.max(1, mg.fatigue_high_div or 16))
        + (mg.fatigue_high_add_bp or 95)
      if reason == "" then
        reason = "高压榨民生疲敝引发地方不满"
      end
    end

    if leg_crisis then
      tax_delta = tax_delta + (mg.legitimacy_crisis_add_bp or 200)
    end

    local delta = tax_delta
    if it.gov_kind == "feudal_fief" then
      local hid = it.house_id or ""
      local is_regent_ally = ally_map[hid] == true
      local due = it.due_bp or 3000
      if due > (mg.fief_due_high_cutoff_bp or 3800) then
        delta = delta
          + ((due - (mg.fief_due_high_cutoff_bp or 3800)) // math.max(1, mg.fief_due_high_div or 3))
          + (mg.fief_due_high_add_bp or 280)
        reason = "封建贡赋盘剥过重(贡率>38%)"
      elseif due <= (mg.fief_due_low_cutoff_bp or 2500) and tax_delta == 0 then
        delta = delta - (mg.fief_due_low_relief_bp or 180)
      elseif due <= (mg.fief_due_mid_cutoff_bp or 3200)
        and tax_delta == 0
        and fat < (mg.fief_due_mid_max_fatigue_bp or 3500)
      then
        delta = delta - (mg.fief_due_mid_relief_bp or 80)
      end
      if turmoil_stage == "regent_terror" then
        if is_regent_ally then
          delta = delta - (mt.ally_monthly_grievance_relief_bp or 80)
        else
          delta = delta + (mt.terror_monthly_grievance_add_bp or 140)
          reason = "权臣摄政恐怖清洗与高压盘剥"
        end
      elseif turmoil_stage == "puppet_regency" then
        if is_regent_ally then
          delta = delta - (mt.ally_monthly_grievance_relief_bp or 80)
        else
          delta = delta + (mt.puppet_monthly_grievance_add_bp or 65)
          if reason == "" then
            reason = "摄政权臣挟天子偏私本族"
          end
        end
      end
    elseif it.gov_kind == "appointed_gov" then
      local ret = it.local_retention_bp or 3500
      local yard_shut = it.yard_shut == true
      if is_feudal_regime and (it.is_industrial_burgher == true) then
        if at_war then
          delta = delta + (mg.burgher_war_add_bp or 165)
          if reason == "" then
            reason = "工业行省要求设立联省议会监督战时拨款"
          end
        elseif ret < (mg.burgher_ret_cutoff_bp or 4800) then
          delta = delta + (mg.burgher_peace_add_bp or 115)
          if reason == "" then
            reason = "新兴工商行省立宪参政诉求"
          end
        end
      end
      if ret < (mg.gov_ret_low_cutoff_bp or 1500) then
        delta = delta
          + (((mg.gov_ret_low_cutoff_bp or 1500) - ret) // math.max(1, mg.gov_ret_low_div or 2))
          + (mg.gov_ret_low_add_bp or 320)
        reason = "总督地方财政留存过低(<15%)"
      elseif ret >= (mg.gov_ret_high_cutoff_bp or 4000)
        and delta == 0
        and (not yard_shut)
        and fat < (mg.gov_ret_high_max_fatigue_bp or 2500)
      then
        delta = delta - (mg.gov_ret_high_relief_bp or 120)
      elseif ret >= (mg.gov_ret_mid_cutoff_bp or 2500)
        and delta == 0
        and (not yard_shut)
        and fat < (mg.gov_ret_mid_max_fatigue_bp or 2200)
      then
        delta = delta - (mg.gov_ret_mid_relief_bp or 50)
      end
      if yard_shut then
        delta = delta + (mg.yard_shutdown_add_bp or 350)
        reason = "地方总督船厂遭皇室持续查封关停"
      end
      if turmoil_stage == "regent_terror" then
        delta = delta + (mt.terror_monthly_grievance_add_bp or 140)
        reason = "摄政权臣加税镇压与搜刮行省"
      end
    end

    out[i] = {
      planet_id = it.planet_id,
      house_id = it.house_id or "",
      gov_kind = it.gov_kind,
      delta_bp = delta,
      reason_zh = reason,
    }
  end

  return { results = out }
end

-- 4. 停战请愿书联署判定、四维军工闭环与地下同盟图求解 (`evaluate_closed_loop_and_pact`)
function M.evaluate_closed_loop_and_pact(ctx)
  local r = rp_root()
  local cl = r.closed_loop or {}
  local ps = r.pact_solver or {}
  local gm = r.governor_mobilization or {}
  local op = ctx.op or "closed_loop"

  if op == "closed_loop" then
    local stk_min = (cl.stock_fallback_units or 60) * 1000
    local min_u = ctx.mining_units or 0
    if min_u == 0 and (ctx.stock_minerals_milli or 0) >= stk_min then
      min_u = 1
    end
    local en_u = ctx.energy_units or 0
    if en_u == 0 and (ctx.stock_energy_milli or 0) >= stk_min then
      en_u = 1
    end
    local ag_u = ctx.agri_units or 0
    if ag_u == 0 and (ctx.stock_food_milli or 0) >= stk_min then
      ag_u = 1
    end
    local al_u = ctx.alloy_units or 0
    local pr_u = ctx.precision_units or 0
    if pr_u == 0 and al_u > 0 and (ctx.stock_precision_milli or 0) >= stk_min then
      pr_u = 1
    end
    local yards = ctx.active_shipyards or 0
    local personnel = ctx.trained_personnel or 0
    local ships = ctx.combat_ships or 0
    local ord_u = ctx.ordnance_units or 0
    local stk_arms = ctx.stock_armaments_milli or 0
    local disarmed = (ctx.compact_disarms_pact == true) and ord_u == 0 and stk_arms < stk_min

    return {
      mining_units = min_u,
      energy_units = en_u,
      agri_units = ag_u,
      alloy_units = al_u,
      precision_units = pr_u,
      active_shipyards = yards,
      trained_personnel = personnel,
      combat_ships = ships,
      has_raw_subsistence = (min_u > 0 and en_u > 0 and ag_u > 0),
      has_refined_industry = (al_u > 0 and pr_u > 0),
      has_shipbuilding_capacity = (yards > 0),
      has_armed_forces = (not disarmed) and (personnel >= (cl.min_trained_personnel or 160) and ships >= (cl.min_combat_ships or 1)),
    }
  elseif op == "pact_solve" then
    local members = ctx.members or {}
    local min_members = math.max(1, r.rebellion_min_members or 2)
    if #members < min_members then
      return { valid = false }
    end

    local best_noble_w = -1
    local best_noble_id = ""
    local noble_tot = 0
    local best_gov_w = -1
    local best_gov_id = ""
    local gov_tot = 0
    local min_hops = 999999

    for i = 1, #members do
      local m = members[i]
      local pop = math.max(100, m.population or 100)
      local hops = m.effective_hops or 2
      if hops < min_hops then
        min_hops = hops
      end
      local g = m.grievance_bp or 0
      if m.is_feudal == true then
        local w = pop + g
        noble_tot = noble_tot + w
        if w > best_noble_w then
          best_noble_w = w
          best_noble_id = m.house_id or ""
        end
      else
        local w = ((pop * (ps.gov_pop_num or 3)) // math.max(1, ps.gov_pop_den or 2))
          + g
          + (ps.gov_base_bonus or 1200)
        gov_tot = gov_tot + w
        if w > best_gov_w then
          best_gov_w = w
          best_gov_id = m.planet_id or ""
        end
      end
    end

    local tot_w = gov_tot + noble_tot
    local rep_share = CTX.clamp(r.republic_reform_gov_share_bp or 5000, 0, 10000)
    local leader_kind = "governor_coalition"
    local leader_id = best_gov_id
    if tot_w > 0 and (gov_tot * 10000 >= tot_w * rep_share) and best_gov_id ~= "" then
      leader_kind = "governor_coalition"
      leader_id = best_gov_id
    elseif best_noble_id ~= "" then
      leader_kind = "noble_leader"
      leader_id = best_noble_id
    elseif #members > 0 then
      leader_kind = "governor_coalition"
      leader_id = members[1].planet_id or ""
    end

    local total_op = math.max(1, ctx.total_op_planets or 1)
    local non_cap = math.max(1, total_op - 1)
    local share_bp = (#members * 10000) // non_cap
    local is_republic = ctx.is_republic == true
    local living_pols = ctx.living_human_polities or 2

    local goal = "usurpation"
    if total_op <= (ps.micro_state_max_planets or 3)
      or (living_pols >= (ps.galaxy_polity_cap or 11) and (not is_republic))
    then
      goal = "usurpation"
    elseif is_republic then
      goal = "secession"
    elseif min_hops >= (ps.secession_min_hops or 3) and share_bp <= (ps.secession_max_share_bp or 7000) then
      goal = "secession"
    else
      goal = "usurpation"
    end

    local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
    local trust_aud_w = cpl.trust_audit_secrecy_pen_bp or 3000
    local trust_bp = ctx.stranger_trust_bp or 5000
    local has_aud = ctx.has_fiscal_cross_audit == true
    local soc_sec_pen = (((trust_bp - 5000) * trust_aud_w) // 20000) + (has_aud and (trust_aud_w // 4) or 0)
    local member_pen = math.max(0, #members - 1) * (ps.secrecy_per_member_pen_bp or 350)
    local secrecy_bp = math.max(
      ps.secrecy_min_bp or 3500,
      math.max(0, (ps.secrecy_base_bp or 8000) - member_pen - soc_sec_pen)
    )

    return {
      valid = true,
      leader_kind = leader_kind,
      leader_id = leader_id,
      goal = goal,
      secrecy_bp = secrecy_bp,
    }
  elseif op == "outbreak" then
    local paused = ctx.swarm_active or ctx.cooldown_active or ctx.total_op_planets <= ps.micro_state_max_planets
    if ctx.is_secession then
      if not paused and ctx.living_human_polities < ps.galaxy_polity_cap then
        return { action = "secede" }
      end
      if ctx.ai_governor_pact then return { action = "transition" } end
    else
      if ctx.coup_reorg_active == true then
        return { action = "defer" }
      end
      local function power(ships)
        local total = 0
        for i = 1, #ships do
          total = total + ships[i][1] // math.max(1, ps.power_hp_div_milli)
            + ships[i][2] // math.max(1, ps.power_firepower_div_milli)
        end
        return total
      end
      local capital, coalition = power(ctx.capital_ships), power(ctx.coalition_ships)
      local concede = ctx.ai_governor_pact and (ctx.member_count >= r.rebellion_min_members
        or coalition * 10000 >= math.max(1, capital) * ps.ai_concession_power_ratio_bp)
      if coalition > capital or concede then return { action = "transition" } end
      if not paused then return { action = "civil_war" } end
    end
    return { action = "defer" }
  elseif op == "secession" then
    local s = r.secession
    local share = s.fallback_pop_bp
    if ctx.parent_pop > 0 then
      share = CTX.clamp((ctx.seceding_pop * 10000) // ctx.parent_pop, s.min_pop_bp, s.max_pop_bp)
    end
    return { pop_share_bp = share, treasury_bp = CTX.clamp(share // math.max(1, s.treasury_div),
      s.min_treasury_bp, s.max_treasury_bp), local_bp = s.local_bp, loyalty_bp = s.loyalty_bp,
      travel_days = s.travel_days, war_bond_cap_cr = s.war_bond_cap_cr }
  elseif op == "audit_detect" then
    local budget_milli = math.max(0, ctx.budget_milli or 0)
    local full_milli = math.max(1, ps.audit_full_budget_milli or 150000)
    local power_bp = CTX.clamp((budget_milli * 10000) // full_milli, ps.audit_min_power_bp or 2000, 10000)
    local secrecy_bp = ctx.secrecy_bp or 8000
    local chance_bp = 10000
    if power_bp < 10000 then
      chance_bp = math.min(10000, power_bp + (math.max(0, 10000 - secrecy_bp) // 2))
    end
    return { effective_chance_bp = chance_bp }
  elseif op == "petition_rules" then
    return {
      cooldown_months = r.petition_cooldown_months or 3,
      expiry_days = r.petition_expiry_days or 30,
      low_support_bp = r.peace_petition_low_support_bp or 3800,
      high_fatigue_bp = r.peace_petition_high_fatigue_bp or 5500,
      sig_grievance_bp = r.petition_signatory_grievance_bp or 1200,
      sig_fatigue_bp = r.petition_signatory_fatigue_bp or 4500,
      sig_fief_due_bp = r.petition_signatory_fief_due_bp or 3500,
      sig_fief_loyalty_bp = r.petition_signatory_fief_loyalty_bp or 6500,
      sig_gov_ret_bp = r.petition_signatory_gov_ret_bp or 2000,
      accept_relief_bp = r.petition_accept_relief_bp or 1200,
      accept_loyalty_add_bp = r.petition_accept_loyalty_add_bp or 600,
      reject_grievance_bp = r.petition_reject_grievance_bp or 2400,
      reject_loyalty_hit_bp = r.petition_reject_loyalty_hit_bp or 1200,
    }
  else
    return {
      post_secession_cooldown_months = r.post_secession_cooldown_months or 48,
      micro_state_max_planets = ps.micro_state_max_planets or 3,
      galaxy_polity_cap = ps.galaxy_polity_cap or 11,
      ai_concession_power_ratio_bp = ps.ai_concession_power_ratio_bp or 6000,
      potential_member_grievance_bp = gm.potential_member_grievance_bp or 3500,
      mobilize_grievance_bp = gm.mobilize_grievance_bp or 4500,
      reserve_target_persons = gm.reserve_target_persons or 4000,
      reserve_min_civ_persons = gm.reserve_min_civ_persons or 10000,
      reserve_train_cost_cr = gm.reserve_train_cost_cr or 80,
      max_provincial_ships = gm.max_provincial_ships or 2,
      corvette_cost_cr = gm.corvette_cost_cr or 420,
      retreat_threshold_bp = gm.retreat_threshold_bp,
    }
  end
end

-- 5. 议会席位分配与四类法案投票计分 (`evaluate_parliament_apportionment_and_bill`)
local function mandate_terms(ctx)
  local r = rp_root()
  local pm = r.parliament
  local pref = r.republic_imperial_yard_preference_bp
  local yard = CTX.clamp(ctx.param_bp or pm.default_yard_bp, pref, math.max(pref, pm.yard_max_pref_cap_bp))
  local boost = CTX.clamp(ctx.param_bp or pm.default_defense_bp, pm.defense_min_bp, pm.defense_max_bp)
  return { yard_bp = yard, defense_bp = boost, tax_bp = ctx.param_bp or pm.default_tax_bp,
    defense_extra_milli = math.max(pm.defense_min_cr * 1000, CTX.mul_bp(ctx.war_bond_cap_milli or 0, boost)) }
end

function M.evaluate_parliament_apportionment_and_bill(ctx)
  local r = rp_root()
  local pm = r.parliament or {}
  local planets = ctx.planets or {}

  local seats_by_planet = {}
  local shipyard_w = 2
  local extraction_w = 2
  local commerce_w = 2
  local defense_w = 2 + math.max(0, ctx.fleet_ship_count or 0)

  local base_seats = pm.base_planet_seats or 2
  local pop_per_seat = math.max(1, pm.pop_per_seat or 350)
  local max_extra = pm.max_extra_planet_seats or 24

  for i = 1, #planets do
    local p = planets[i]
    local pop = math.max(100, p.population or 100)
    local seats = base_seats + CTX.clamp(pop // pop_per_seat, 1, max_extra)
    seats_by_planet[p.planet_id] = seats
    shipyard_w = shipyard_w + (p.foundry_cnt or 0) * 2 + (p.hitech_cnt or 0) * 2
    extraction_w = extraction_w + (p.mining_cnt or 0) + (p.energy_cnt or 0) + (p.agri_cnt or 0)
    commerce_w = commerce_w + (p.city_cnt or 0) + (p.consumer_cnt or 0)
    defense_w = defense_w + (p.fortress_cnt or 0) * 3
  end

  local bmin = pm.bloc_min_seats or 2
  local bmax = pm.bloc_max_seats or 16
  local blocs = {
    {
      bloc_id = "bloc_shipbuilding",
      name_zh = "重工造船产业党团",
      seats = CTX.clamp(shipyard_w, bmin, bmax),
      lean_bp = pm.bloc_shipbuilding_lean_bp or 800,
      focus_tag = "shipyard_regulation",
    },
    {
      bloc_id = "bloc_extraction",
      name_zh = "矿能原材产业党团",
      seats = CTX.clamp(extraction_w, bmin, bmax),
      lean_bp = pm.bloc_extraction_lean_bp or -600,
      focus_tag = "tax_relief",
    },
    {
      bloc_id = "bloc_commerce",
      name_zh = "民生商贸产业党团",
      seats = CTX.clamp(commerce_w, bmin, bmax),
      lean_bp = pm.bloc_commerce_lean_bp or -1200,
      focus_tag = "peace_trade",
    },
    {
      bloc_id = "bloc_defense",
      name_zh = "国防军务将校团",
      seats = CTX.clamp(defense_w, bmin, bmax),
      lean_bp = pm.bloc_defense_lean_bp or 1500,
      focus_tag = "emergency_defense_budget",
    },
  }

  local bill_kind = ctx.bill_kind or ""
  if bill_kind == "" then
    return {
      seats_by_planet = seats_by_planet,
      industrial_blocs = blocs,
    }
  end

  local support_bp = ctx.support_bp or 5000
  local homeland_threatened = ctx.homeland_threatened == true
  local param_bp = ctx.param_bp
  local yea_th = pm.vote_yea_thresh or 1800
  local nay_th = pm.vote_nay_thresh or -1800

  local total_seats = 0
  local yea_seats = 0
  local nay_seats = 0
  local undecided_seats = 0
  local planet_votes = {}
  local bloc_votes = {}

  for i = 1, #planets do
    local p = planets[i]
    local pid = p.planet_id
    local s = seats_by_planet[pid] or 2
    total_seats = total_seats + s
    local fat = p.fatigue_bp or 0
    local griev = p.grievance_bp or 600
    local is_cap = p.is_capital == true

    local score = 0
    if bill_kind == "declare_war" then
      local cap_b = pm.war_prov_pen or -600
      if is_cap then
        cap_b = pm.war_cap_bonus or 2200
      end
      local risk_shift = (((ctx.risk_tolerance_bp or 5000) - 5000) * 1800) // 10000
      score = (support_bp - (pm.war_support_anchor_bp or 5200)) - trunc_div(fat, 2) - trunc_div(griev, 2) + cap_b + risk_shift
    elseif bill_kind == "tax_reform" then
      local req_bp = param_bp or pm.default_tax_bp
      local cap_b = pm.tax_prov_pen or -700
      if is_cap then
        cap_b = pm.tax_cap_bonus or 2400
      end
      score = ((pm.tax_anchor_bp or 2200) - req_bp) - trunc_div(griev, 3) + cap_b
    elseif bill_kind == "emergency_defense_budget" then
      local th_b = pm.def_peace_bonus or 400
      if homeland_threatened then
        th_b = pm.def_threat_bonus or 2600
      end
      local cap_b = 0
      if is_cap then
        cap_b = pm.def_cap_bonus or 1800
      end
      score = th_b + trunc_div(support_bp - (pm.def_support_anchor_bp or 4500), 2) - trunc_div(fat, 3) + cap_b
    elseif bill_kind == "shipyard_regulation" then
      local req_pref = param_bp or pm.default_yard_bp
      local cap_b = pm.yard_prov_pen or -900
      if is_cap then
        cap_b = pm.yard_cap_bonus or 2200
      end
      score = ((pm.yard_anchor_bp or 800) - req_pref) + cap_b
    end

    if score >= yea_th then
      yea_seats = yea_seats + s
      planet_votes[pid] = "yea"
    elseif score <= nay_th then
      nay_seats = nay_seats + s
      planet_votes[pid] = "nay"
    else
      undecided_seats = undecided_seats + s
      planet_votes[pid] = "undecided"
    end
  end

  for i = 1, #blocs do
    local b = blocs[i]
    total_seats = total_seats + b.seats
    local bscore = b.lean_bp
    if bill_kind == "declare_war" then
      if b.bloc_id == "bloc_defense" then
        bscore = 2200
      elseif b.bloc_id == "bloc_commerce" then
        bscore = -2200
      else
        bscore = -400
      end
    elseif bill_kind == "tax_reform" then
      if b.bloc_id == "bloc_extraction" or b.bloc_id == "bloc_commerce" then
        bscore = -1900
      elseif b.bloc_id == "bloc_defense" then
        bscore = 1200
      else
        bscore = -300
      end
    elseif bill_kind == "emergency_defense_budget" then
      if b.bloc_id == "bloc_defense" or b.bloc_id == "bloc_shipbuilding" then
        bscore = 2400
      else
        bscore = 200
      end
    elseif bill_kind == "shipyard_regulation" then
      if b.bloc_id == "bloc_shipbuilding" then
        bscore = -600
      elseif b.bloc_id == "bloc_commerce" then
        bscore = -2000
      end
    end

    if bscore >= yea_th then
      yea_seats = yea_seats + b.seats
      bloc_votes[b.bloc_id] = "yea"
    elseif bscore <= nay_th then
      nay_seats = nay_seats + b.seats
      bloc_votes[b.bloc_id] = "nay"
    else
      undecided_seats = undecided_seats + b.seats
      bloc_votes[b.bloc_id] = "undecided"
    end
  end

  local majority_seats = (total_seats // 2) + 1
  return {
    seats_by_planet = seats_by_planet,
    industrial_blocs = blocs,
    total_seats = total_seats,
    majority_seats = majority_seats,
    yea_seats = yea_seats,
    nay_seats = nay_seats,
    undecided_seats = undecided_seats,
    planet_votes = planet_votes,
    bloc_votes = bloc_votes,
    passed_now = (yea_seats >= majority_seats),
    terms = mandate_terms(ctx),
    bill_expiry_days = r.parliament_bill_expiry_days or 90,
    mandate_expiry_days = pm.mandate_expiry_days or 120,
    yard_max_pref_cap_bp = pm.yard_max_pref_cap_bp or 900,
  }
end

-- 6. 议会党鞭地方基建拨款拉票翻盘计算 (`evaluate_whip_vote`)
function M.evaluate_whip_vote(ctx)
  local pm = rp_root().parliament or {}
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local lit_w = cpl.literacy_feudal_grievance_bp or 2500
  local lit_bp = ctx.literate_plus_bp or 3000
  local open_bp = ctx.edu_openness_bp or 0
  -- Continuous observable civic-scrutiny scaling (matches AI whip planner with zero hidden truth).
  local lit_excess = math.max(0, lit_bp - 5000)
  local open_excess = math.max(0, open_bp)
  local whip_mult_bp = CTX.clamp(10000 + ((lit_excess + open_excess) * lit_w) // 15000, 9000, 16000)
  local pool = math.max(0, ctx.grant_milli or 0)
  local und_cost = CTX.mul_bp(pm.whip_undecided_cost_per_seat_milli or 25000, whip_mult_bp)
  local und_min_pool = pm.whip_undecided_min_pool_milli or 40000
  local nay_cost = CTX.mul_bp(pm.whip_nay_cost_per_seat_milli or 55000, whip_mult_bp)
  local und_relief = pm.whip_undecided_grievance_relief_bp or 250
  local nay_relief = pm.whip_nay_grievance_relief_bp or 350

  local planets = ctx.planets or {}
  local blocs = ctx.blocs or {}
  local planet_votes = {}
  local bloc_votes = {}
  local planet_relief = {}

  for i = 1, #planets do
    local p = planets[i]
    planet_votes[p.planet_id] = p.vote or "undecided"
  end
  for i = 1, #blocs do
    local b = blocs[i]
    bloc_votes[b.bloc_id] = b.vote or "undecided"
  end

  -- 1) Flip undecided planetary delegations
  for i = 1, #planets do
    local p = planets[i]
    if planet_votes[p.planet_id] == "undecided" then
      local cost = (p.seats or 2) * und_cost
      if pool >= cost or pool >= und_min_pool then
        pool = math.max(0, pool - cost)
        planet_votes[p.planet_id] = "yea"
        planet_relief[p.planet_id] = -und_relief
      end
    end
  end
  -- 2) Flip undecided industrial blocs
  for i = 1, #blocs do
    local b = blocs[i]
    if bloc_votes[b.bloc_id] == "undecided" then
      local cost = (b.seats or 2) * und_cost
      if pool >= cost then
        pool = pool - cost
        bloc_votes[b.bloc_id] = "yea"
      end
    end
  end
  -- 3) Flip opposing Nay planetary delegations
  for i = 1, #planets do
    local p = planets[i]
    if planet_votes[p.planet_id] == "nay" then
      local cost = (p.seats or 2) * nay_cost
      if pool >= cost then
        pool = pool - cost
        planet_votes[p.planet_id] = "yea"
        planet_relief[p.planet_id] = -nay_relief
      end
    end
  end
  -- 4) Flip opposing Nay industrial blocs
  for i = 1, #blocs do
    local b = blocs[i]
    if bloc_votes[b.bloc_id] == "nay" then
      local cost = (b.seats or 2) * nay_cost
      if pool >= cost then
        pool = pool - cost
        bloc_votes[b.bloc_id] = "yea"
      end
    end
  end

  local yea = 0
  local nay = 0
  local und = 0
  for i = 1, #planets do
    local p = planets[i]
    local v = planet_votes[p.planet_id]
    local s = p.seats or 2
    if v == "yea" then
      yea = yea + s
    elseif v == "nay" then
      nay = nay + s
    else
      und = und + s
    end
  end
  for i = 1, #blocs do
    local b = blocs[i]
    local v = bloc_votes[b.bloc_id]
    local s = b.seats or 2
    if v == "yea" then
      yea = yea + s
    elseif v == "nay" then
      nay = nay + s
    else
      und = und + s
    end
  end

  local maj = ctx.majority_seats or 1
  return {
    planet_votes = planet_votes,
    bloc_votes = bloc_votes,
    planet_relief = planet_relief,
    yea_seats = yea,
    nay_seats = nay,
    undecided_seats = und,
    passed = (yea >= maj),
    terms = mandate_terms(ctx),
    mandate_expiry_days = pm.mandate_expiry_days,
    yard_max_pref_cap_bp = pm.yard_max_pref_cap_bp,
  }
end

-- 6. 贵族造王拥立傀儡、权臣恐怖清算与乱世强人/宪政收束决策 (`evaluate_noble_coup_outcome`)
function M.evaluate_noble_coup_outcome(ctx)
  local mt = rp_root().magnate_turmoil or {}
  local rivals = ctx.rival_houses or {}
  local rival_cnt = #rivals
  local prior_coups = ctx.current_turmoil_coups or 0
  local gov_cnt = ctx.governor_count or 0
  local treas_cr = (ctx.treasury_milli or 0) // 1000
  local cap_pow = math.max(1, ctx.capital_power or 1)
  local coal_pow = ctx.coalition_power or 0
  local lit_bp = ctx.literate_plus_bp or 3000

  local min_rivals = mt.kingmaker_min_rival_houses or 1
  local terror_coups = mt.terror_min_prior_coups or 1
  local terror_rivals = mt.terror_min_rival_houses or 2
  local low_treas = mt.terror_low_treasury_cr or 1200
  local sm_min_coups = mt.strongman_min_coups or 3
  local sm_max_rivals = mt.strongman_max_rival_houses or 1
  local sm_ratio_bp = mt.strongman_fleet_ratio_bp or 15000
  local sm_const_lit = mt.strongman_constitutional_min_lit_bp or 5500
  local sm_const_govs = mt.strongman_constitutional_min_govs or 2

  -- Pick wealthiest non-voyager rival house deterministically for confiscation/purge if needed
  local purge_hid = ""
  local best_cash = -1
  for i = 1, rival_cnt do
    local rv = rivals[i]
    if rv.has_voyager ~= true then
      local c = rv.cash_milli or 0
      if purge_hid == "" or c > best_cash or (c == best_cash and (rv.house_id or "") < purge_hid) then
        best_cash = c
        purge_hid = rv.house_id or ""
      end
    end
  end

  local mode = "dynastic_replacement"
  local next_stage = "stable"
  local puppet_active = false
  local set_crisis = false
  local hike_poll_high = false
  local reset_poll_medium = false
  local calm_governors = false
  local strongman_charter = ""
  local do_purge_hid = ""

  local strongman_ready = (prior_coups >= sm_min_coups and (rival_cnt <= sm_max_rivals or (coal_pow * 10000 >= cap_pow * sm_ratio_bp)))
    or (prior_coups >= 2 and rival_cnt == 0)

  if strongman_ready then
    mode = "strongman_consolidation"
    next_stage = "consolidated"
    puppet_active = false
    set_crisis = false
    reset_poll_medium = true
    calm_governors = true
    do_purge_hid = purge_hid
    if lit_bp >= sm_const_lit and gov_cnt >= sm_const_govs then
      strongman_charter = "constitutional_bicameral"
    else
      strongman_charter = "crown_responsible_cabinet"
    end
  elseif rival_cnt >= min_rivals then
    puppet_active = true
    if prior_coups >= terror_coups or rival_cnt >= terror_rivals or treas_cr < low_treas then
      mode = "puppet_regent_terror"
      next_stage = "regent_terror"
      set_crisis = true
      hike_poll_high = (treas_cr < low_treas)
      do_purge_hid = purge_hid
    else
      mode = "puppet_regent_oligarchy"
      next_stage = "puppet_regency"
      set_crisis = false
    end
  else
    -- Sole surviving magnate with no prior turmoil: clean dynastic replacement
    mode = "dynastic_replacement"
    next_stage = "stable"
    puppet_active = false
    calm_governors = true
    reset_poll_medium = true
  end

  return {
    mode = mode,
    next_turmoil_stage = next_stage,
    puppet_monarch_active = puppet_active,
    legitimacy_crisis = set_crisis,
    hike_poll_high = hike_poll_high,
    reset_poll_medium = reset_poll_medium,
    calm_governors = calm_governors,
    purge_house_id = do_purge_hid,
    strongman_charter = strongman_charter,
    ally_due_cut_bp = mt.ally_due_cut_bp or 800,
    ally_min_due_bp = mt.ally_min_due_bp or 1200,
    ally_loyalty_bp = mt.ally_loyalty_bp or 8800,
    ally_grievance_bp = mt.ally_grievance_bp or 400,
    rival_due_hike_bp = mt.rival_due_hike_bp or 600,
    rival_max_due_bp = mt.rival_max_due_bp or 4800,
    rival_grievance_add_bp = (mode == "puppet_regent_terror")
      and (mt.rival_terror_grievance_add_bp or 1400)
      or (mt.rival_puppet_grievance_add_bp or 500),
    terror_gov_retention_cut_bp = (mode == "puppet_regent_terror") and (mt.terror_gov_retention_cut_bp or 500) or 0,
    terror_gov_min_retention_bp = mt.terror_gov_min_retention_bp or 1200,
    terror_gov_grievance_add_bp = (mode == "puppet_regent_terror") and (mt.terror_gov_grievance_add_bp or 900) or 0,
    confiscate_crown_share_bp = mt.confiscate_crown_share_bp or 6000,
    coup_reorg_min_months = mt.coup_reorg_min_months or 12,
  }
end

return M
