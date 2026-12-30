-- StarCompany V2 主权帝国地缘博弈、B2 稳态反霸联盟、边疆 NPV、分而治之与奥尔森坐寇财政脚本
-- (`scripts/v2/ai/geopolitical_game_ai.lua`)
-- 严守契约：
-- 1. 100% 地缘阈值、距离衰减表、综合国力权重、拉票单席成本与坐寇税率包读取自 `DATA.ai.sovereign_geopolitics`；
-- 2. 严格 `vtruth` 隔离：仅消费公开可见舰队/行星/船坞/外交事实与本国已揭露情报，绝不访问隐藏真值；
-- 3. 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`/`next`、禁可变上值 (`OP_SETUPVAL`)。

local M = {}

local function trunc_div(a, b)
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

local function mul_bp_floor(a, b)
  return (a * b) // 10000
end

local function proximity_weight_bp(hops)
  local p = DATA.ai.sovereign_geopolitics.proximity_decay_bp
  if hops == nil or hops < 0 then
    return p.unreachable
  end
  if hops <= 1 then
    return p.hop_0_1
  elseif hops == 2 then
    return p.hop_2
  elseif hops == 3 then
    return p.hop_3
  elseif hops <= 5 then
    return p.hop_4_5
  elseif hops <= 8 then
    return p.hop_6_8
  end
  return p.hop_far
end

local function swarm_proximity_weight_bp(hops)
  local p = DATA.ai.sovereign_geopolitics.swarm_proximity_decay_bp
  if hops == nil or hops < 0 then
    return p.hop_far
  end
  if hops == 0 then
    return p.hop_0
  elseif hops == 1 then
    return p.hop_1
  elseif hops == 2 then
    return p.hop_2
  elseif hops <= 4 then
    return p.hop_3_4
  elseif hops <= 7 then
    return p.hop_5_7
  end
  return p.hop_far
end

local function eval_warship_list_power(ships)
  local cp = DATA.ai.sovereign_geopolitics.composite_power
  local total = 0
  if not ships then
    return 0
  end
  for i = 1, #ships do
    local s = ships[i]
    local fp = s.firepower_milli or 0
    if fp < 0 then fp = 0 end
    local hp = s.max_hp_milli or 0
    if hp < 0 then hp = 0 end
    local arm = s.armor_milli or 0
    if arm < 0 then arm = 0 end

    local crew_factor_bp = 10000
    if s.non_civ == true then
      crew_factor_bp = 10000
    elseif (s.crew_assigned or 0) < (s.crew_min or 0) then
      crew_factor_bp = cp.uncrewed_warship_factor_bp
    elseif (s.crew_nominal or 0) > 0 then
      local eff_crew = s.crew_assigned or 0
      if eff_crew > s.crew_nominal then
        eff_crew = s.crew_nominal
      end
      crew_factor_bp = (eff_crew * 10000) // s.crew_nominal
    end

    local base = fp + (hp // cp.warship_hp_div) + (arm // cp.warship_armor_div)
    local count = s.count or 1
    total = total + ((base * crew_factor_bp) // 10000) * count
  end
  return total
end

local function eval_planet_list_power(planets)
  local cp = DATA.ai.sovereign_geopolitics.composite_power
  local total = 0
  if not planets then
    return 0
  end
  for i = 1, #planets do
    local pl = planets[i]
    local districts = pl.districts or 1
    if districts < 1 then districts = 1 end
    local fh = (pl.foundries or 0) + (pl.hitech or 0)
    local fort = pl.fortresses or 0
    local gdp = pl.monthly_gdp_milli or 0
    if gdp < 0 then gdp = 0 end
    local pop = pl.population or 0
    if pop < 0 then pop = 0 end

    local raw_pl = districts * cp.planet_district_weight
      + fh * cp.planet_foundry_hitech_weight
      + fort * cp.planet_fortress_weight
      + (gdp // cp.planet_gdp_div)
      + (pop * cp.planet_pop_mult)
    local infra_bp = CTX.clamp(pl.infra_score_bp or 10000, cp.planet_infra_min_bp, cp.planet_infra_max_bp)
    total = total + ((raw_pl * infra_bp) // 10000)
  end
  return total
end

local function eval_slipway_power(corp_small, corp_med, corp_cap, reg_yards)
  local cp = DATA.ai.sovereign_geopolitics.composite_power
  local slip = (corp_small or 0) * cp.corp_berth_small
    + (corp_med or 0) * cp.corp_berth_medium
    + (corp_cap or 0) * cp.corp_berth_capital
  if reg_yards then
    for i = 1, #reg_yards do
      local y = reg_yards[i]
      local sc = y.scale or "small"
      local base_bay = cp.regional_bay_small
      if sc == "capital" then
        base_bay = cp.regional_bay_capital
      elseif sc == "medium" then
        base_bay = cp.regional_bay_medium
      end
      local bays = y.bays or 1
      if bays < 1 then bays = 1 end
      local prof = CTX.clamp(y.prof_bp or 10000, cp.regional_prof_min_bp, cp.regional_prof_max_bp)
      slip = slip + ((base_bay * bays * prof) // 10000)
    end
  end
  return slip
end

local function compute_aggression_posture_internal(target_info, dip_from_observer)
  local wcfg = DATA.ai.sovereign_geopolitics.walt_aggression
  local thr = DATA.ai.sovereign_geopolitics.thresholds
  local posture = wcfg.base_posture_bp
    + (target_info.offensive_wars_initiated or 0) * wcfg.annex_vassalize_war_bonus_bp

  local occ_bonus = (target_info.occupied_foreign_systems or 0) * wcfg.occupied_foreign_per_sys_bp
  if occ_bonus > wcfg.occupied_foreign_cap_bp then
    occ_bonus = wcfg.occupied_foreign_cap_bp
  end
  posture = posture + occ_bonus

  if (target_info.power_share_bp or 0) >= thr.hegemon_power_share_threshold_bp then
    posture = posture + wcfg.hegemon_bonus_bp
  end

  if dip_from_observer == "trade_pact" then
    posture = posture - wcfg.trade_pact_discount_bp
  elseif dip_from_observer == "war" then
    posture = posture + wcfg.active_war_bonus_bp
  end

  return CTX.clamp(posture, wcfg.min_posture_bp, wcfg.max_posture_bp)
end

local function compute_walt_threat_internal(observer_id, target_id, target_info, hops, dip_from_observer)
  if observer_id == target_id then
    return 0
  end
  local wcfg = DATA.ai.sovereign_geopolitics.walt_aggression
  local share_j = target_info.power_share_bp or 0
  local prox_bp = proximity_weight_bp(hops)
  local aggr_bp = compute_aggression_posture_internal(target_info, dip_from_observer)
  local prod_hi = CTX.mul_div_round(share_j * prox_bp, aggr_bp, 100000000)
  -- Match exact integer floor truncation `(share_j * prox_bp * aggr_bp) // 100_000_000`
  -- Note: max share_j=10000, prox_bp=13500, aggr_bp=22000 -> product = 2.97e12 << 9.22e18 (fits in i64!)
  local _ = prod_hi
  local exact_trunc = (share_j * prox_bp * aggr_bp) // 100000000
  return CTX.clamp(exact_trunc, 0, wcfg.max_walt_threat_bp)
end

-- 0. 单政权可见舰队战力计算 (`compute_observable_warship_power`)
function M.compute_observable_warship_power(ctx)
  return {
    warship_power = eval_warship_list_power(ctx.ships),
  }
end

-- 1. 银河综合国力、虫潮危机感知、霸权识别与 `socialsim B2` 有界稳态反霸联盟求解 (`evaluate_geopolitical_system`)
function M.evaluate_geopolitical_system(ctx)
  local thr = DATA.ai.sovereign_geopolitics.thresholds
  local pols = ctx.polities or {}
  local civ_count = #pols

  local power_list = {}
  local power_by_id = {}
  local total_civ_power = 0

  for i = 1, civ_count do
    local p = pols[i]
    local wp = p.warship_power_override
    if wp == nil then
      wp = eval_warship_list_power(p.ships)
    end
    local ip = p.industrial_power_override
    if ip == nil then
      ip = eval_planet_list_power(p.planets)
    end
    local sp = p.slipway_power_override
    if sp == nil then
      sp = eval_slipway_power(p.corp_small_berths, p.corp_medium_berths, p.corp_capital_berths, p.regional_yards)
    end
    local tot = wp + ip + sp
    if tot < 1 then
      tot = 1
    end
    total_civ_power = total_civ_power + tot
    local rec = {
      polity_id = p.id,
      warship_power = wp,
      industrial_power = ip,
      slipway_power = sp,
      total_power = tot,
      power_share_bp = 0,
      offensive_wars_initiated = p.offensive_wars_initiated or 0,
      occupied_foreign_systems = p.occupied_foreign_systems or 0,
      max_fatigue_bp = p.max_fatigue_bp or 0,
      at_war_any_alive = p.at_war_any_alive == true,
      diplomacy = p.diplomacy or {},
      truce_map = p.truce_map or {},
      hops_map = p.hops_map or {},
      min_swarm_hops = p.min_swarm_hops,
      engine_swarm_threat_bp = p.engine_swarm_threat_bp or 0,
    }
    power_list[i] = rec
    power_by_id[p.id] = rec
  end

  local denom = total_civ_power
  if denom < 1 then
    denom = 1
  end

  local max_power_share_bp = 0
  local top_share = -1
  local top_total = -1
  local top_id = nil

  for i = 1, civ_count do
    local rec = power_list[i]
    -- Use CTX.mul_div_round safe path or exact floor: `total_power * 10000` fits i64 up to 9e14!
    local share = CTX.clamp((rec.total_power * 10000) // denom, 0, 10000)
    rec.power_share_bp = share
    if share > max_power_share_bp then
      max_power_share_bp = share
    end
    local replace = false
    if top_id == nil then
      replace = true
    elseif share > top_share then
      replace = true
    elseif share == top_share then
      if rec.total_power > top_total then
        replace = true
      elseif rec.total_power == top_total and rec.polity_id < top_id then
        replace = true
      end
    end
    if replace then
      top_share = share
      top_total = rec.total_power
      top_id = rec.polity_id
    end
  end

  -- 虫潮危机功率与威胁度聚合
  local swarm_warship_power = ctx.swarm_warship_power or 0
  local swarm_hive_nodes = ctx.swarm_hive_node_count or 0
  local swarm_total_power = swarm_warship_power + swarm_hive_nodes * thr.swarm_hive_node_power
  local swarm_active = (ctx.swarm_has_active_presence == true) and (swarm_total_power > 0)

  local swarm_threat_by_polity = {}
  if swarm_active then
    local ref_denom = total_civ_power // thr.swarm_civ_power_ref_div
    if ref_denom < 1 then
      ref_denom = 1
    end
    local base_ratio_bp = CTX.clamp((swarm_total_power * 10000) // ref_denom, thr.swarm_base_ratio_floor_bp, 10000)
    for i = 1, civ_count do
      local rec = power_list[i]
      local prox_bp = swarm_proximity_weight_bp(rec.min_swarm_hops)
      local t_bp = CTX.clamp((base_ratio_bp * prox_bp) // 10000, thr.swarm_unity_front_threshold_bp, 10000)
      if rec.engine_swarm_threat_bp > t_bp then
        t_bp = rec.engine_swarm_threat_bp
      end
      swarm_threat_by_polity[rec.polity_id] = t_bp
    end
  else
    for i = 1, civ_count do
      local rec = power_list[i]
      swarm_threat_by_polity[rec.polity_id] = rec.engine_swarm_threat_bp
    end
  end

  -- 霸权识别阈值
  local hegemon_threshold_bp = thr.hegemon_disabled_threshold_bp
  if civ_count >= thr.hegemon_min_polities then
    local sym_plus = (10000 // civ_count) + thr.hegemon_symmetric_margin_bp
    hegemon_threshold_bp = thr.hegemon_power_share_threshold_bp
    if sym_plus > hegemon_threshold_bp then
      hegemon_threshold_bp = sym_plus
    end
  end

  local hegemon_polity_id = ""
  if civ_count >= thr.hegemon_min_polities and top_id ~= nil and top_share >= hegemon_threshold_bp then
    hegemon_polity_id = top_id
  end

  -- `socialsim B2` 有界非单调稳态反霸联盟不动点求解 `D(n) <= S <= E(n)`
  local coalition_list = {}
  local coalition_ready = false

  if (not swarm_active) and hegemon_polity_id ~= "" then
    local heg_rec = power_by_id[hegemon_polity_id]
    local p_h = 1
    local heg_at_war = false
    if heg_rec ~= nil then
      p_h = heg_rec.total_power
      if p_h < 1 then p_h = 1 end
      heg_at_war = heg_rec.at_war_any_alive
    end

    local committed_d = {}
    local coalition_s = {}
    local eligible_ids = {}
    local n_elig = 0

    for i = 1, civ_count do
      local rec = power_list[i]
      local pid = rec.polity_id
      if pid ~= hegemon_polity_id then
        local dip_h = rec.diplomacy[hegemon_polity_id] or "peace"
        if dip_h == "war" then
          committed_d[pid] = true
          coalition_s[pid] = true
          n_elig = n_elig + 1
          eligible_ids[n_elig] = pid
        elseif rec.truce_map[hegemon_polity_id] ~= true and rec.max_fatigue_bp < thr.b2_max_fatigue_bp then
          local hops_h = rec.hops_map[hegemon_polity_id]
          if hops_h ~= nil and hops_h >= 0 then
            coalition_s[pid] = true
            n_elig = n_elig + 1
            eligible_ids[n_elig] = pid
            local threat_h = compute_walt_threat_internal(pid, hegemon_polity_id, heg_rec, hops_h, dip_h)
            if hops_h <= thr.b2_committed_max_hops or threat_h >= thr.b2_committed_walt_threat_bp then
              committed_d[pid] = true
            end
          end
        end
      end
    end

    for _pass = 1, civ_count do
      local to_remove = nil
      for i = 1, n_elig do
        local cand = eligible_ids[i]
        if coalition_s[cand] and (not committed_d[cand]) then
          local cand_rec = power_by_id[cand]
          local dip_h = cand_rec.diplomacy[hegemon_polity_id] or "peace"
          local hops_h = cand_rec.hops_map[hegemon_polity_id]
          local threat_h = compute_walt_threat_internal(cand, hegemon_polity_id, heg_rec, hops_h, dip_h)

          local outside_flank = 0
          for j = 1, civ_count do
            local other_rec = power_list[j]
            local oid = other_rec.polity_id
            if oid ~= cand and oid ~= hegemon_polity_id and (not coalition_s[oid]) then
              local h_co = cand_rec.hops_map[oid]
              if h_co ~= nil and h_co >= 0 and h_co <= thr.b2_flank_max_hops then
                local dip_o = cand_rec.diplomacy[oid] or "peace"
                local wt = compute_walt_threat_internal(cand, oid, other_rec, h_co, dip_o)
                outside_flank = outside_flank + (wt // thr.b2_flank_weight_div)
              end
            end
          end

          if outside_flank > threat_h * thr.b2_defect_flank_mult + thr.b2_defect_flank_margin_bp then
            to_remove = cand
            break
          end
        end
      end
      if to_remove ~= nil then
        coalition_s[to_remove] = nil
      else
        break
      end
    end

    local sum_s_power = 0
    local n_s = 0
    for i = 1, n_elig do
      local pid = eligible_ids[i]
      if coalition_s[pid] then
        n_s = n_s + 1
        coalition_list[n_s] = pid
        sum_s_power = sum_s_power + power_by_id[pid].total_power
      end
    end

    local threshold_power = (p_h * thr.b2_coalition_containment_ratio_bp) // 10000
    if n_s >= thr.b2_min_coalition_members then
      if sum_s_power >= threshold_power then
        coalition_ready = true
      elseif heg_at_war and (sum_s_power * 10000 >= p_h * thr.b2_pinned_hegemon_ratio_bp) then
        coalition_ready = true
      end
    end
  end

  local out_powers = {}
  local equilibria = {}
  for i = 1, civ_count do
    local rec = power_list[i]
    out_powers[i] = {
      polity_id = rec.polity_id,
      warship_power = rec.warship_power,
      industrial_power = rec.industrial_power,
      slipway_power = rec.slipway_power,
      total_power = rec.total_power,
      power_share_bp = rec.power_share_bp,
    }
    local ts = swarm_threat_by_polity[rec.polity_id] or 0
    if ts >= thr.swarm_unity_front_threshold_bp then
      equilibria[rec.polity_id] = "pan_galactic_anti_swarm_front"
    elseif hegemon_polity_id ~= "" then
      equilibria[rec.polity_id] = "anti_hegemon_balancing_coalition"
    else
      equilibria[rec.polity_id] = "multipolar_predatory_expansion"
    end
  end

  return {
    powers = out_powers,
    total_civilized_power = total_civ_power,
    max_power_share_bp = max_power_share_bp,
    hegemon_threshold_bp = hegemon_threshold_bp,
    hegemon_polity_id = hegemon_polity_id,
    b2_balancing_coalition = coalition_list,
    b2_coalition_ready_to_contain = coalition_ready,
    swarm_active = swarm_active,
    swarm_total_power = swarm_total_power,
    swarm_threat_bp_by_polity = swarm_threat_by_polity,
    equilibria_by_polity = equilibria,
  }
end

-- 2. 三大国际秩序均衡分类 (`classify_polity_equilibrium`)
function M.classify_polity_equilibrium(ctx)
  local thr = DATA.ai.sovereign_geopolitics.thresholds
  local t_swarm = ctx.swarm_threat_bp or 0
  local has_hegemon = (ctx.has_hegemon == true)
  local eq = "multipolar_predatory_expansion"
  if t_swarm >= thr.swarm_unity_front_threshold_bp then
    eq = "pan_galactic_anti_swarm_front"
  elseif has_hegemon then
    eq = "anti_hegemon_balancing_coalition"
  end
  return { equilibrium = eq }
end

-- 3. Stephen Walt (1987) 威胁平衡度与攻击姿态 (`compute_aggression_and_walt_threat`)
function M.compute_aggression_and_walt_threat(ctx)
  local target_info = {
    offensive_wars_initiated = ctx.offensive_wars_initiated or 0,
    occupied_foreign_systems = ctx.occupied_foreign_systems or 0,
    power_share_bp = ctx.target_power_share_bp or 0,
  }
  local dip = ctx.dip_state or "peace"
  local aggr = compute_aggression_posture_internal(target_info, dip)
  local walt = compute_walt_threat_internal(
    ctx.observer_id or "",
    ctx.target_id or "",
    target_info,
    ctx.min_border_hops,
    dip
  )
  return {
    aggression_posture_bp = aggr,
    walt_threat_bp = walt,
  }
end

-- 4. Powell 战争议价期望净盈余 (`compute_war_bargaining_surplus`)
function M.compute_war_bargaining_surplus(ctx)
  local pw = DATA.ai.sovereign_geopolitics.powell_war_bargaining
  local thr = DATA.ai.sovereign_geopolitics.thresholds

  if ctx.attacker_id == ctx.target_id then
    return { u_war_bp = pw.self_target_surplus_bp }
  end
  if ctx.target_is_crisis == true then
    return { u_war_bp = pw.crisis_target_surplus_bp }
  end

  local own_ship = ctx.own_ship_power or 0
  local own_comp = ctx.own_comp_power or 1
  if own_comp < 1 then own_comp = 1 end

  local tgt_ship = ctx.target_ship_power or 0
  local tgt_comp = ctx.target_comp_power or 1
  if tgt_comp < 1 then tgt_comp = 1 end

  local eff_att = (own_ship * pw.ship_power_blend_num + own_comp * pw.comp_power_blend_num) // pw.power_blend_den
  if ctx.is_containing_hegemon == true then
    local ally_sum = ctx.coalition_allies_power or 0
    eff_att = eff_att + (ally_sum * pw.coalition_ally_power_share_pct) // 100
  end

  local disc = 10000 - (ctx.target_other_wars or 0) * pw.distraction_per_other_war_bp
  if ctx.target_has_revolt == true then
    disc = disc - pw.distraction_revolt_bp
  end
  disc = CTX.clamp(disc, pw.distraction_min_bp, 10000)

  local def_ship_eff = tgt_ship
  if def_ship_eff < pw.defender_ship_floor then
    def_ship_eff = pw.defender_ship_floor
  end
  local base_def = (def_ship_eff * pw.ship_power_blend_num + tgt_comp * pw.comp_power_blend_num) // pw.power_blend_den
  local eff_def = (base_def * disc) // 10000
  if eff_def < 1 then eff_def = 1 end

  local sum_pwr = eff_att + eff_def
  if sum_pwr < 1 then sum_pwr = 1 end
  local p_win_bp = CTX.clamp((eff_att * 10000) // sum_pwr, 0, 10000)

  local prize_add = (ctx.border_planets or 0) * pw.border_planet_prize_bp
    + (ctx.border_chokepoints or 0) * pw.border_chokepoint_prize_bp
  if prize_add > pw.border_prize_add_cap_bp then
    prize_add = pw.border_prize_add_cap_bp
  end
  local hops = ctx.min_border_hops
  if hops == nil or hops < 0 then
    hops = pw.default_unreachable_hops
  end
  local hop_sub = hops - 1
  if hop_sub < 0 then hop_sub = 0 end
  local dist_drag = hop_sub * pw.hop_dist_drag_per_hop_bp

  local contain_bonus = 0
  if ctx.is_containing_hegemon == true then
    contain_bonus = pw.containment_bonus_bp
  end
  local closed_drive = 0
  if ctx.has_open_frontier ~= true then
    closed_drive = pw.closed_frontier_drive_bp
  end

  local v_border_bp = pw.border_base_prize_bp + prize_add + contain_bonus + closed_drive - dist_drag
  if v_border_bp < pw.min_border_prize_bp then
    v_border_bp = pw.min_border_prize_bp
  end

  local low_cash_pen = 0
  if (ctx.treasury_milli or 0) < pw.low_treasury_milli then
    low_cash_pen = pw.low_treasury_penalty_bp
  end
  local excess_fat = (ctx.max_fatigue_bp or 0) - pw.fatigue_free_baseline_bp
  if excess_fat < 0 then excess_fat = 0 end
  local c_fatigue_bp = pw.fatigue_base_cost_bp + (excess_fat * pw.excess_fatigue_pct) // 100 + low_cash_pen

  -- Top-2 侧翼威胁排序
  local flanks = ctx.flank_walt_threats or {}
  local f1 = 0
  local f2 = 0
  for i = 1, #flanks do
    local v = flanks[i]
    if v > f1 then
      f2 = f1
      f1 = v
    elseif v > f2 then
      f2 = v
    end
  end
  local r_flank_bp = (f1 * pw.primary_flank_pct) // 100 + (f2 * pw.secondary_flank_pct) // 100

  local hegemon_pen_bp = 0
  local hid = ctx.hegemon_polity_id or ""
  if hid ~= "" and ctx.attacker_id ~= hid and ctx.target_id ~= hid then
    local share_h = ctx.hegemon_power_share_bp or thr.hegemon_power_share_threshold_bp
    hegemon_pen_bp = (pw.hegemon_rel_gain_lambda_bp * share_h) // 10000
  end

  local t_swarm = ctx.swarm_threat_bp or 0
  local swarm_pen_bp = 0
  if t_swarm >= thr.swarm_multipolar_ceiling_bp then
    swarm_pen_bp = t_swarm * pw.swarm_survival_mult
  end

  local expected_prize = (p_win_bp * v_border_bp) // 10000
  local u_war = expected_prize - c_fatigue_bp - r_flank_bp - hegemon_pen_bp - swarm_pen_bp

  return {
    u_war_bp = u_war,
    p_win_bp = p_win_bp,
    v_border_bp = v_border_bp,
    c_fatigue_bp = c_fatigue_bp,
    r_flank_bp = r_flank_bp,
    hegemon_penalty_bp = hegemon_pen_bp,
    swarm_penalty_bp = swarm_pen_bp,
  }
end

-- 5. 72 个月期边疆治理模式净现值比较 (`choose_optimal_frontier_settlement`)
function M.choose_optimal_frontier_settlement(ctx)
  local cfg = DATA.ai.sovereign_geopolitics.frontier_settlement_npv
  local spendable = ctx.spendable_milli or 0
  local gov_bias_bp = ctx.gov_vs_fief_bias_bp or 0
  if gov_bias_bp < 0 then gov_bias_bp = 0 end

  local direct_used = ctx.direct_used or 0
  local direct_limit = ctx.direct_limit or 1
  local over_domain_pen_bp = ctx.over_domain_tax_pen_bp or 0
  if over_domain_pen_bp < 0 then over_domain_pen_bp = 0 end
  local existing_direct_gross = ctx.existing_direct_gross_milli or 0
  local owned_houses = ctx.owned_houses_count or 0
  local is_feudal = (ctx.is_feudal == true)
  local month = ctx.month or 0
  local is_player_polity = (ctx.is_player_polity == true)
  local has_exchange_families = (ctx.has_exchange_families == true)
  local households_cash = ctx.households_cash_milli or 0

  local best_cand = ctx.best_gov_candidate
  local targets = ctx.target_planets or {}

  for i = 1, #targets do
    local t = targets[i]
    local hops = t.hops or 1
    local crown_outlay = t.crown_outlay_milli or 0
    local charter_fee = t.feudal_charter_fee_milli or 0
    local required_startup = t.feudal_required_startup_milli or 0
    local funded_family = t.funded_legacy_family_id or ""
    local has_funded_family = (funded_family ~= "")

    local base_gross = cfg.base_monthly_gross_milli
    local op_m = cfg.horizon_months

    local best_mode = nil
    local best_npv = 0
    local best_cand_id = ""
    local best_ret_bp = 0
    local best_house_id = ""
    local best_due_bp = 0

    -- Option 1: direct_rule
    if spendable >= crown_outlay then
      local direct_eff_bp = CTX.clamp(10000 - hops * cfg.direct_hop_decay_bp, cfg.direct_min_eff_bp, 10000)
      local over_pen = 0
      if direct_used >= direct_limit then
        local tax_drag = mul_bp_floor(existing_direct_gross, over_domain_pen_bp)
        over_pen = (tax_drag + cfg.direct_over_admin_drag_milli) * op_m
      end
      local monthly_net = mul_bp_floor(base_gross, direct_eff_bp)
        - (cfg.direct_base_admin_milli + hops * cfg.direct_hop_admin_milli)
      local npv = monthly_net * op_m - crown_outlay - over_pen
      best_mode = "direct_rule"
      best_npv = npv
    end

    -- Option 2: appointed_gov
    if best_cand ~= nil then
      local sal = best_cand.expected_salary_milli or 0
      local sal_res = sal * cfg.gov_salary_reserve_months
      if spendable >= crown_outlay + sal_res then
        local ret_bp = cfg.gov_near_retention_bp
        if hops >= cfg.gov_far_hops then
          ret_bp = cfg.gov_far_retention_bp
        end
        local abil = best_cand.ability_bp or 5000
        local abil_eff_bp = CTX.clamp(
          cfg.gov_base_eff_bp + (abil // cfg.gov_ability_div) - hops * cfg.gov_hop_decay_bp,
          cfg.gov_min_eff_bp,
          cfg.gov_max_eff_bp
        )
        local growth_bp = 10000 + (ret_bp * cfg.gov_growth_ret_pct) // 100
        local grown = mul_bp_floor(mul_bp_floor(base_gross, growth_bp), abil_eff_bp)
        local remitted = mul_bp_floor(grown, 10000 - ret_bp) - sal

        local cent_bonus = 0
        if hops <= cfg.gov_centralization_max_hops
          and direct_used >= direct_limit
          and owned_houses >= 1
          and (not has_funded_family)
          and gov_bias_bp > 0
          and spendable >= crown_outlay + sal_res + cfg.gov_centralization_buffer_milli
        then
          local revoc = mul_bp_floor(crown_outlay, cfg.gov_revocable_asset_bp)
          local reinvest_rate = (ret_bp * gov_bias_bp) // cfg.gov_reinvest_div
          local reinvest = mul_bp_floor(grown, reinvest_rate) * op_m
          local tax_bias = mul_bp_floor(base_gross, gov_bias_bp) * op_m
          cent_bonus = revoc + reinvest + tax_bias
        end

        local npv = remitted * op_m - crown_outlay + cent_bonus
        if best_mode == nil or npv > best_npv then
          best_mode = "appointed_gov"
          best_npv = npv
          best_cand_id = best_cand.id or ""
          best_ret_bp = ret_bp
        end
      end
    end

    -- Option 3: feudal_fief
    if is_feudal and owned_houses < cfg.fief_max_houses then
      local min_charter = cfg.fief_min_charter_floor_milli
      local req_plus = required_startup + cfg.fief_startup_extra_milli
      if req_plus > min_charter then
        min_charter = req_plus
      end
      local can_seed = (month >= cfg.fief_seed_min_month)
        and (direct_used >= direct_limit)
        and (owned_houses < cfg.fief_seed_low_houses or spendable < crown_outlay + cfg.fief_tight_cash_buffer_milli)
        and ((not is_player_polity) or (not has_exchange_families))
        and (households_cash >= min_charter + cfg.fief_household_extra_milli)

      if has_funded_family or can_seed then
        local due_bp = t.due_bp or cfg.fief_default_due_bp
        local trib = mul_bp_floor(mul_bp_floor(mul_bp_floor(base_gross, cfg.fief_growth_bp), cfg.fief_eff_bp), due_bp)
        local eff_hops = hops
        if eff_hops > cfg.fief_retinue_hop_cap then
          eff_hops = cfg.fief_retinue_hop_cap
        end
        local ret_minus_ag = cfg.fief_retinue_per_hop_milli * eff_hops - cfg.fief_agency_drag_milli
        local liq_bonus = 0
        if has_funded_family and direct_used >= direct_limit and owned_houses < cfg.fief_legacy_max_houses then
          liq_bonus = cfg.fief_legacy_liquidity_bonus_milli
        elseif has_funded_family or spendable < crown_outlay + cfg.fief_tight_spendable_margin_milli then
          liq_bonus = cfg.fief_tight_liquidity_bonus_milli
        end
        local npv = charter_fee + liq_bonus + (trib + ret_minus_ag) * op_m
        if best_mode == nil or npv > best_npv then
          best_mode = "feudal_fief"
          best_npv = npv
          best_cand_id = ""
          best_ret_bp = 0
          best_house_id = funded_family
          best_due_bp = due_bp
        end
      end
    end

    if best_mode ~= nil then
      return {
        found = true,
        system_id = t.system_id,
        planet_id = t.planet_id,
        mode = best_mode,
        expected_net_sovereign_milli = best_npv,
        candidate_id = best_cand_id,
        local_retention_bp = best_ret_bp,
        house_id = best_house_id,
        due_bp = best_due_bp,
      }
    end
  end

  return { found = false }
end

local function eval_active_war_goal_or_peace_item(dc, w_item, own_power, war_support_bp, homeland_threatened, max_fatigue, actions, n_act)
  local oid = w_item.other_id
  local war_score = w_item.war_score_bp or 0

  if w_item.can_switch_defender_goal == true and war_support_bp >= dc.counter_goal_min_support_bp then
    local enemy_pwr = w_item.enemy_power or 1
    if enemy_pwr < 1 then enemy_pwr = 1 end
    local clear_sup = (own_power >= dc.counter_goal_min_power)
      and (own_power * 10000 >= enemy_pwr * dc.counter_goal_superiority_bp)
    if (w_item.occupied_enemy_total or 0) > 0 and clear_sup then
      local goal = "vassalize"
      if (w_item.occupied_enemy_non_cap or 0) > 0 and war_support_bp >= dc.counter_goal_annex_support_bp then
        goal = "annex"
      end
      n_act = n_act + 1
      actions[n_act] = { kind = "set_war_goal", target_polity = oid, goal = goal }
    end
  end

  local pair_secure = (not homeland_threatened) and (w_item.enemy_occupies_own ~= true)
  local abs_score = math.abs(war_score)
  local stalemated = (abs_score <= dc.stalemate_score_bp)
  local fatigue_peace = (max_fatigue >= dc.fatigue_peace_bp) and (pair_secure or stalemated)
  local emerg_collapse = (war_score <= dc.emergency_collapse_score_bp) and (own_power < dc.emergency_collapse_power)
  local normal_exit = (w_item.has_active_invasion_lock ~= true)
    and (
      war_score >= dc.victory_offer_score_bp
      or (war_score <= dc.defeat_offer_score_bp and own_power < dc.defeat_offer_power)
      or fatigue_peace
    )

  if emerg_collapse or normal_exit then
    n_act = n_act + 1
    actions[n_act] = { kind = "set_diplomacy", target_polity = oid, action = "offer_peace" }
  end
  return n_act
end

-- 6. 三大国际均衡下的外交、宣战/停战、战争目标与军火出口特许状规划 (`plan_geopolitical_diplomacy_and_charter`)
function M.plan_geopolitical_diplomacy_and_charter(ctx)
  local dc = DATA.ai.sovereign_geopolitics.diplomacy_and_war_goals
  local thr = DATA.ai.sovereign_geopolitics.thresholds
  local eq = ctx.equilibrium or "multipolar_predatory_expansion"
  local is_republic = (ctx.is_republic == true)
  local war_req_asm = (ctx.war_requires_assembly == true) or is_republic
  local now_month = ctx.now_month or 0
  local own_power = ctx.own_power or 0
  local war_support_bp = ctx.war_support_bp or 0
  local homeland_threatened = (ctx.homeland_threatened == true)
  local max_fatigue = ctx.max_fatigue_bp or 0

  local actions = {}
  local n_act = 0

  -- Pending Corp charter proposal reply
  if ctx.pending_corp_charter ~= nil then
    local pc = ctx.pending_corp_charter
    local crisis_arms = (eq == "pan_galactic_anti_swarm_front")
      and (pc.arms_export == true)
      and ((pc.corp_tax_bp or 0) >= dc.charter_crisis_min_tax_bp)
    local fair_peace = ((pc.corp_tax_bp or 0) >= dc.charter_fair_min_tax_bp)
      and ((pc.profit_share_bp or 0) >= dc.charter_fair_min_profit_bp)
      and ((pc.reserved_labor_bp or 0) <= dc.charter_fair_max_labor_bp)
    n_act = n_act + 1
    actions[n_act] = {
      kind = "respond_charter",
      accept = (crisis_arms or fair_peace),
    }
  end

  -- Equilibrium 3: Pan-Galactic Anti-Swarm Defense Front
  if eq == "pan_galactic_anti_swarm_front" then
    local crisis_targets = ctx.crisis_polities or {}
    for i = 1, #crisis_targets do
      local cp = crisis_targets[i]
      if cp.at_war ~= true and cp.in_truce ~= true then
        if war_req_asm then
          if cp.has_war_mandate == true then
            n_act = n_act + 1
            actions[n_act] = { kind = "set_diplomacy", target_polity = cp.id, action = "declare_war" }
          elseif cp.has_open_war_bill ~= true then
            n_act = n_act + 1
            actions[n_act] = { kind = "propose_bill", bill_kind = "declare_war", target_id = cp.id, param_bp = 0 }
          end
        else
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = cp.id, action = "declare_war" }
        end
      end
    end

    local others = ctx.other_human_polities or {}
    for i = 1, #others do
      local o = others[i]
      if o.is_civil_war_pair ~= true then
        if o.dip_state == "war" then
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = o.id, action = "offer_peace" }
        end
        if o.dip_state ~= "trade_pact" and o.has_contact == true then
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = o.id, action = "trade_pact" }
        end
      end
    end

    if ctx.charter_arms_export ~= true and ctx.has_pending_charter ~= true then
      n_act = n_act + 1
      actions[n_act] = {
        kind = "propose_charter",
        corp_tax_bp = CTX.clamp(ctx.cur_corp_tax_bp or 1500, dc.propose_charter_tax_min_bp, dc.propose_charter_tax_max_bp),
        profit_share_bp = CTX.clamp(ctx.cur_profit_share_bp or 1200, dc.propose_charter_profit_min_bp, dc.propose_charter_profit_max_bp),
        audit_right = (ctx.cur_audit_right == true),
        reserved_labor_bp = CTX.clamp(ctx.cur_reserved_labor_bp or 2000, dc.propose_charter_labor_min_bp, dc.propose_charter_labor_max_bp),
        arms_export = true,
      }
    end
    return { actions = actions }
  end

  -- Equilibrium 2: Anti-Hegemon Balancing Coalition
  local hid = ctx.hegemon_polity_id or ""
  if eq == "anti_hegemon_balancing_coalition" and hid ~= "" and ctx.polity_id ~= hid then
    local others = ctx.other_human_polities or {}
    local heg_entry = nil
    for i = 1, #others do
      local o = others[i]
      if o.id == hid then
        heg_entry = o
      elseif o.is_civil_war_pair ~= true then
        if o.dip_state == "war" then
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = o.id, action = "offer_peace" }
        end
        if o.dip_state ~= "trade_pact" and o.has_contact == true then
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = o.id, action = "trade_pact" }
        end
      end
    end

    if heg_entry ~= nil then
      if ctx.b2_ready == true and ctx.in_b2_coalition == true and heg_entry.dip_state ~= "war" and heg_entry.in_truce ~= true then
        if war_req_asm then
          if heg_entry.has_war_mandate == true then
            n_act = n_act + 1
            actions[n_act] = { kind = "set_diplomacy", target_polity = hid, action = "declare_war" }
          elseif heg_entry.has_open_war_bill ~= true then
            n_act = n_act + 1
            actions[n_act] = { kind = "propose_bill", bill_kind = "declare_war", target_id = hid, param_bp = 0 }
          end
        else
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = hid, action = "declare_war" }
        end
      elseif heg_entry.dip_state == "war" and heg_entry.war_info ~= nil then
        n_act = eval_active_war_goal_or_peace_item(
          dc,
          heg_entry.war_info,
          own_power,
          war_support_bp,
          homeland_threatened,
          max_fatigue,
          actions,
          n_act
        )
      end
    end
    return { actions = actions }
  end

  -- Equilibrium 1 (or Hegemon perspective): Multipolar Predatory Expansion & War Bargaining
  local others = ctx.other_human_polities or {}
  for i = 1, #others do
    local o = others[i]
    if o.dip_state == "war" and o.war_info ~= nil then
      n_act = eval_active_war_goal_or_peace_item(
        dc,
        o.war_info,
        own_power,
        war_support_bp,
        homeland_threatened,
        max_fatigue,
        actions,
        n_act
      )
    end
  end

  if ctx.at_war_human ~= true and now_month >= dc.peacetime_grace_months and max_fatigue < dc.max_war_init_fatigue_bp then
    local has_open_frontier = (ctx.has_open_frontier == true)
    local aggr_bp = ctx.aggr_bp or 10000
    if aggr_bp < 1000 then aggr_bp = 1000 end
    local war_ratio_bp = ctx.war_strength_ratio_bp or 13500

    local best_u = 0
    local best_tid = ""

    for i = 1, #others do
      local o = others[i]
      if o.dip_state ~= "war" and o.in_truce ~= true and o.hops ~= nil and o.hops >= 0 and o.hops <= dc.max_war_hops then
        local u_war_bp = o.u_war_bp or -50000
        local tgt_pwr = o.target_warship_power or 80000
        if tgt_pwr < 80000 then tgt_pwr = 80000 end

        local thresh_bp = (war_ratio_bp * 10000) // aggr_bp
        if not has_open_frontier then
          thresh_bp = (thresh_bp * dc.closed_frontier_ratio_mult_bp) // 10000
        end
        if o.target_has_revolt == true or o.target_distracted == true then
          thresh_bp = (thresh_bp * dc.distracted_target_ratio_mult_bp) // 10000
        end

        local fleet_ready = (own_power >= dc.min_own_fleet_power)
          and (now_month >= dc.early_open_frontier_war_month or (not has_open_frontier))
          and (own_power * 10000 >= tgt_pwr * thresh_bp)
        local pact_allows = (o.dip_state ~= "trade_pact")
          or ((not has_open_frontier) and u_war_bp >= dc.break_trade_pact_surplus_bp)

        if u_war_bp > 0 and war_support_bp >= thr.multipolar_war_support_floor_bp and fleet_ready and pact_allows then
          if best_tid == "" or u_war_bp > best_u or (u_war_bp == best_u and o.id < best_tid) then
            best_u = u_war_bp
            best_tid = o.id
          end
        elseif o.dip_state == "peace" then
          local own_eff = own_power
          if own_eff < 1 then own_eff = 1 end
          if (tgt_pwr * 10000 > own_eff * dc.defensive_pact_power_ratio_bp)
            and (now_month % dc.defensive_pact_cadence_months == 0)
            and o.has_contact == true
          then
            n_act = n_act + 1
            actions[n_act] = { kind = "set_diplomacy", target_polity = o.id, action = "trade_pact" }
          end
        end
      end
    end

    if best_tid ~= "" then
      local chosen_o = nil
      for i = 1, #others do
        if others[i].id == best_tid then
          chosen_o = others[i]
          break
        end
      end
      if war_req_asm and chosen_o ~= nil then
        if chosen_o.has_war_mandate == true then
          n_act = n_act + 1
          actions[n_act] = { kind = "set_diplomacy", target_polity = best_tid, action = "declare_war" }
        elseif chosen_o.has_open_war_bill ~= true then
          n_act = n_act + 1
          actions[n_act] = { kind = "propose_bill", bill_kind = "declare_war", target_id = best_tid, param_bp = 0 }
        end
      else
        n_act = n_act + 1
        actions[n_act] = { kind = "set_diplomacy", target_polity = best_tid, action = "declare_war" }
      end
    end
  end

  return { actions = actions }
end

-- 7. 全银河抗虫统一战线远征目标分级评分 (`score_crisis_expeditionary_targets`)
-- 优先收复零虫舰驻守的沦陷工业星系与孢子母巢（零战损恢复税基、切断虫群被动生物质），
-- 并从有虫舰驻守的星系中确定唯一的全银河首要集火目标（优先围歼兵力最薄弱的分兵虫群以按兰彻斯特平方律各个击破并攒解剖弱点情报）。
function M.score_crisis_expeditionary_targets(ctx)
  local sys_list = ctx.swarm_systems or {}
  local has_power_telemetry = false
  local primary_focus_id = ""
  local best_focus_pwr = 0
  local best_focus_human = false

  for i = 1, #sys_list do
    local s = sys_list[i]
    if s.swarm_power ~= nil then
      has_power_telemetry = true
      local sp = s.swarm_power or 0
      if sp > 0 then
        local hum = (s.is_own == true) or (s.is_populated_human == true)
        local better = false
        if primary_focus_id == "" then
          better = true
        elseif sp ~= best_focus_pwr then
          better = sp < best_focus_pwr
        elseif hum ~= best_focus_human then
          better = hum and (not best_focus_human)
        else
          better = (s.system_id or "") < primary_focus_id
        end
        if better then
          primary_focus_id = s.system_id or ""
          best_focus_pwr = sp
          best_focus_human = hum
        end
      end
    end
  end

  local out = {}
  local n = 0
  for i = 1, #sys_list do
    local s = sys_list[i]
    local tier = 2
    if not has_power_telemetry then
      if s.is_own == true or s.is_populated_human == true then
        tier = 0
      elseif s.is_active_hive == true or s.is_allied_human == true or s.is_chokepoint == true then
        tier = 1
      end
    else
      local sp = s.swarm_power or 0
      if sp <= 0 then
        if s.is_own == true or s.is_populated_human == true then
          tier = 0
        else
          tier = 1
        end
      else
        if (s.system_id or "") == primary_focus_id then
          tier = 2
        elseif s.is_own == true or s.is_populated_human == true then
          tier = 3
        else
          tier = 4
        end
      end
    end
    n = n + 1
    out[n] = { system_id = s.system_id, tier = tier }
  end
  return {
    targets = out,
    primary_focus_system_id = primary_focus_id,
  }
end

-- 8. 四支柱闭环叛乱瓶颈分而治之求解器 (`compute_bottleneck_divide_and_rule`)
function M.compute_bottleneck_divide_and_rule(ctx)
  local cfg = DATA.ai.sovereign_geopolitics.divide_and_rule_and_court
  local spendable = ctx.spendable_milli or 0
  local pact_join_griev = ctx.pact_join_grievance_bp or 5200
  local candidates = ctx.candidates or {}

  if (ctx.full_completed_pillars or 0) < cfg.min_pillars_or_planets and (ctx.risk_planet_count or 0) < cfg.min_pillars_or_planets then
    return { found = false }
  end

  local best = nil

  for i = 1, #candidates do
    local c = candidates[i]
    local rare_flag = 0
    if c.breaks_rare_pillar == true then
      rare_flag = 1
    end
    local reg_yard_flag = 0
    if c.has_regional_yard == true then
      reg_yard_flag = 1
    end
    local ind_weight = reg_yard_flag * cfg.ind_weight_regional_yard
      + rare_flag * cfg.ind_weight_rare_pillar
      + ((c.foundry_cnt or 0) + (c.hitech_cnt or 0)) * cfg.ind_weight_foundry_hitech
      + (c.hub_lvl or 0) * cfg.ind_weight_trade_hub

    local act_kind = ""
    local fiscal_cost = 0
    local target_ret = 0
    local house_id = ""
    local gift_milli = 0

    if c.gov_kind == "appointed_gov" then
      local cur_ret = c.local_retention_bp or 0
      if cur_ret < cfg.gov_ret_max_bp then
        local tr = cur_ret + cfg.gov_ret_bump_bp
        if tr < cfg.gov_ret_min_target_bp then
          tr = cfg.gov_ret_min_target_bp
        end
        if tr > cfg.gov_ret_max_bp then
          tr = cfg.gov_ret_max_bp
        end
        if tr > cur_ret then
          local delta_bp = tr - cur_ret
          local gross = c.last_tax_gross_milli or 0
          if gross < cfg.gov_min_gross_milli then
            gross = cfg.gov_min_gross_milli
          end
          fiscal_cost = mul_bp_floor(gross, delta_bp) * cfg.gov_ret_cost_months
          act_kind = "set_governor_retention"
          target_ret = tr
        end
      end
    elseif c.gov_kind == "feudal_fief" then
      if c.house_revolting ~= true and (c.house_appease_count or 0) < cfg.house_max_appease_count then
        local g = c.house_grievance_bp or 0
        local needed_drop = g - pact_join_griev + cfg.house_gift_margin_bp
        if needed_drop < cfg.house_gift_margin_bp then
          needed_drop = cfg.house_gift_margin_bp
        end
        local step = cfg.house_gift_relief_per_100cr_bp
        local hundreds = CTX.clamp((needed_drop + step - 1) // step, cfg.house_gift_min_hundreds, cfg.house_gift_max_hundreds)
        local ideal_gift = hundreds * 100000
        local gift = 0
        if spendable >= ideal_gift then
          gift = ideal_gift
        elseif spendable >= cfg.house_min_gift_milli then
          gift = spendable
          if gift > cfg.house_fallback_max_gift_milli then
            gift = cfg.house_fallback_max_gift_milli
          end
        end
        if gift >= cfg.house_min_gift_milli then
          act_kind = "appease_house"
          fiscal_cost = gift
          house_id = c.house_id or ""
          gift_milli = gift
        end
      end
    end

    if act_kind ~= "" then
      local cand_plan = {
        planet_id = c.planet_id,
        pillars_broken = c.pillars_broken or 0,
        breaks_complete_loop = (c.breaks_complete_loop == true),
        industrial_weight = ind_weight,
        estimated_fiscal_cost_milli = fiscal_cost,
        action_kind = act_kind,
        local_retention_bp = target_ret,
        house_id = house_id,
        gift_milli = gift_milli,
      }
      local better = false
      if best == nil then
        better = true
      else
        local cb = 0
        if cand_plan.breaks_complete_loop then cb = 1 end
        local pb = 0
        if best.breaks_complete_loop then pb = 1 end
        if cb ~= pb then
          better = cb > pb
        elseif cand_plan.pillars_broken ~= best.pillars_broken then
          better = cand_plan.pillars_broken > best.pillars_broken
        elseif cand_plan.industrial_weight ~= best.industrial_weight then
          better = cand_plan.industrial_weight > best.industrial_weight
        elseif cand_plan.estimated_fiscal_cost_milli ~= best.estimated_fiscal_cost_milli then
          better = cand_plan.estimated_fiscal_cost_milli < best.estimated_fiscal_cost_milli
        else
          better = cand_plan.planet_id < best.planet_id
        end
      end
      if better then
        best = cand_plan
      end
    end
  end

  if best == nil then
    return { found = false }
  end
  best.found = true
  return best
end

-- 9. 帝国朝堂 Stackelberg 内政博弈总规划 (`plan_stackelberg_internal_governance`)
function M.plan_stackelberg_internal_governance(ctx)
  local cfg = DATA.ai.sovereign_geopolitics.divide_and_rule_and_court
  local thr = DATA.ai.sovereign_geopolitics.thresholds
  local spendable = ctx.spendable_milli or 0
  local eq = ctx.equilibrium or "multipolar_predatory_expansion"
  local t_swarm = ctx.swarm_threat_bp or 0
  local support_bp = ctx.support_bp or 0
  local homeland_threatened = (ctx.homeland_threatened == true)
  local is_republic = (ctx.is_republic == true)
  local war_req_asm = (ctx.war_requires_assembly == true) or is_republic
  local now_month = ctx.now_month or 0
  local pact_join_griev = ctx.pact_join_grievance_bp or 5200

  local actions = {}
  local n_act = 0

  -- 1. Peace petitions
  local petitions = ctx.peace_petitions or {}
  for i = 1, #petitions do
    local pet = petitions[i]
    local sig_req = (pet.sig_power or 0) * cfg.garrison_deterrence_mult
    if sig_req < cfg.garrison_min_power then
      sig_req = cfg.garrison_min_power
    end
    local garrison_secure = (not homeland_threatened) and ((pet.crown_power or 0) >= sig_req)
    local rebel_exceeds = ((pet.completed_pillars or 0) >= cfg.peace_petition_rebel_pillars) and (not garrison_secure)
    local wrong_war = (t_swarm >= thr.swarm_multipolar_ceiling_bp)
      or (eq == "anti_hegemon_balancing_coalition" and (ctx.hegemon_polity_id or "") ~= (pet.war_target_polity or ""))
    local accept = true
    if support_bp >= cfg.peace_petition_min_support_bp and (not wrong_war) and (not rebel_exceeds) then
      if (pet.war_score_bp or 0) >= cfg.peace_petition_win_score_bp and garrison_secure then
        accept = false
      end
    end
    n_act = n_act + 1
    actions[n_act] = { kind = "respond_peace_petition", petition_id = pet.petition_id, accept = accept }
  end

  -- 2. Voyage charters
  local vcharters = ctx.voyage_petitions or {}
  for i = 1, #vcharters do
    local vc = vcharters[i]
    local desired_due = CTX.clamp(vc.proposed_due_bp or cfg.voyage_default_due_bp, cfg.voyage_default_due_bp, cfg.voyage_peacetime_max_due_bp)
    if ctx.at_war == true or (ctx.treasury_milli or 0) < cfg.voyage_wartime_treasury_milli then
      desired_due = cfg.voyage_wartime_due_bp
    end
    desired_due = CTX.clamp(desired_due, cfg.voyage_min_due_bp, cfg.voyage_max_due_bp)
    local chosen_due = desired_due
    if vc.can_afford_desired_fee ~= true then
      chosen_due = CTX.clamp(cfg.voyage_low_cash_due_bp, cfg.voyage_min_due_bp, cfg.voyage_max_due_bp)
    end
    n_act = n_act + 1
    actions[n_act] = { kind = "review_voyage_charter", house_id = vc.house_id, approve = true, voyage_due_bp = chosen_due }
  end

  -- 3. Purge corrupt governor OR Audit high-risk industrial province
  local purged_any = false
  local govs = ctx.governors or {}
  for i = 1, #govs do
    local g = govs[i]
    if (g.proven_illicit_milli or 0) >= cfg.purge_proven_illicit_milli
      or (g.audit_revealed == true and (g.revealed_estate_milli or 0) >= cfg.purge_revealed_estate_milli)
    then
      n_act = n_act + 1
      actions[n_act] = { kind = "purge_governor", planet_id = g.planet_id }
      purged_any = true
      break
    end
  end

  if (not purged_any) and spendable >= cfg.audit_min_spendable_milli then
    local best_sc = 0
    local best_pid = ""
    local aprovs = ctx.audit_provinces or {}
    for i = 1, #aprovs do
      local ap = aprovs[i]
      local fh = ap.foundry_hitech or 0
      local hy = ap.has_yard or 0
      local sc = nil
      if ap.gov_kind == "appointed_gov" and ap.recently_audited ~= true then
        local griev = ap.grievance_bp or 0
        local loy = ap.loyalty_bp or 7500
        local ten = ap.tenure_months or 0
        local high_risk = (fh > 0 or hy > 0) and (griev >= cfg.audit_gov_grievance_bp or loy < cfg.audit_gov_loyalty_bp)
        local routine = (ap.ever_audited ~= true) and (ten >= cfg.audit_routine_tenure_months)
        if high_risk or routine then
          local loy_gap = cfg.audit_gov_loyalty_ref_bp - loy
          if loy_gap < 0 then loy_gap = 0 end
          sc = griev + fh * cfg.audit_gov_foundry_weight + hy * cfg.audit_gov_yard_weight + ten * cfg.audit_gov_tenure_weight + loy_gap
        end
      elseif ap.gov_kind == "feudal_fief" then
        local griev = ap.grievance_bp or 0
        if griev >= cfg.audit_house_grievance_bp and (fh > 0 or hy > 0) and (now_month % cfg.audit_house_cadence_mod == 0) then
          sc = griev + fh * cfg.audit_house_foundry_weight + hy * cfg.audit_house_yard_weight + cfg.audit_house_base_offset
        end
      end
      if sc ~= nil then
        if best_pid == "" or sc > best_sc or (sc == best_sc and ap.planet_id < best_pid) then
          best_sc = sc
          best_pid = ap.planet_id
        end
      end
    end
    if best_pid ~= "" then
      spendable = spendable - cfg.audit_budget_milli
      if spendable < 0 then spendable = 0 end
      n_act = n_act + 1
      actions[n_act] = { kind = "audit_planet", planet_id = best_pid, budget_milli = cfg.audit_budget_milli }
    end
  end

  -- 4. Bottleneck Divide-and-Rule
  local appeased_any = false
  if ctx.bottleneck_ctx ~= nil then
    local b_in = {
      spendable_milli = spendable,
      pact_join_grievance_bp = pact_join_griev,
      full_completed_pillars = ctx.bottleneck_ctx.full_completed_pillars,
      risk_planet_count = ctx.bottleneck_ctx.risk_planet_count,
      candidates = ctx.bottleneck_ctx.candidates,
    }
    local b_res = M.compute_bottleneck_divide_and_rule(b_in)
    if b_res.found == true then
      if b_res.action_kind == "appease_house" then
        spendable = spendable - b_res.gift_milli
        if spendable < 0 then spendable = 0 end
        appeased_any = true
        n_act = n_act + 1
        actions[n_act] = { kind = "appease_house", house_id = b_res.house_id, gift_milli = b_res.gift_milli }
      elseif b_res.action_kind == "set_governor_retention" then
        n_act = n_act + 1
        actions[n_act] = { kind = "set_governor_retention", planet_id = b_res.planet_id, local_retention_bp = b_res.local_retention_bp }
      end
    end
  end

  if not appeased_any then
    local fhouses = ctx.fallback_houses or {}
    for i = 1, #fhouses do
      local h = fhouses[i]
      if (h.loyalty_bp or 10000) < cfg.fallback_appease_loyalty_bp
        and h.revolting ~= true
        and (h.appease_count or 0) < cfg.fallback_appease_max_count
        and spendable >= cfg.fallback_appease_min_spend_milli
      then
        spendable = spendable - cfg.fallback_appease_gift_milli
        n_act = n_act + 1
        actions[n_act] = { kind = "appease_house", house_id = h.house_id, gift_milli = cfg.fallback_appease_gift_milli }
        break
      end
    end
  end

  -- 5. Strategic Governor Shipyard Shutdown & Reopening
  local prov_req = (ctx.total_prov_power or 0) * cfg.garrison_deterrence_mult
  if prov_req < cfg.garrison_min_power then
    prov_req = cfg.garrison_min_power
  end
  local crown_deters = (ctx.crown_garrison_power or 0) >= prov_req
  local at_major_war = (t_swarm >= thr.swarm_multipolar_ceiling_bp)
    or homeland_threatened
    or (eq == "anti_hegemon_balancing_coalition" and ctx.at_war == true)

  local gyards = ctx.governor_yards or {}
  for i = 1, #gyards do
    local gy = gyards[i]
    if gy.currently_shutdown == true then
      if at_major_war or (not crown_deters) or is_republic then
        n_act = n_act + 1
        actions[n_act] = { kind = "set_governor_shipyard_shutdown", planet_id = gy.planet_id, shutdown = false }
      end
    elseif (not is_republic) and (not at_major_war) and (ctx.corp_starved == true) and crown_deters then
      if (gy.grievance_bp or 0) + cfg.yard_shutdown_grievance_cost_bp < pact_join_griev + cfg.yard_shutdown_grievance_headroom_bp then
        n_act = n_act + 1
        actions[n_act] = { kind = "set_governor_shipyard_shutdown", planet_id = gy.planet_id, shutdown = true }
        break
      end
    end
  end

  return {
    actions = actions,
    remaining_spendable_milli = spendable,
  }
end

-- 10. 1A 议会共和内阁首辅最小成本拉票求解器 (`compute_parliament_whip_plan`)
function M.compute_parliament_whip_plan(ctx)
  local wcfg = DATA.ai.sovereign_geopolitics.parliament_whip
  local yea = ctx.yea_seats or 0
  local maj = ctx.majority_seats or 1
  if yea >= maj then
    return { needed = false }
  end
  local cpl = (DATA.society and DATA.society.practices_and_strata and DATA.society.practices_and_strata.society_couplings) or {}
  local lit_w = cpl.literacy_feudal_grievance_bp or 2500
  local lit_bp = ctx.literate_plus_bp or 3000
  local open_bp = ctx.edu_openness_bp or 0
  local whip_mult_bp = CTX.clamp(10000 + ((math.max(0, lit_bp - 5000) + math.max(0, open_bp)) * lit_w) // 15000, 9000, 16000)
  local und_per = CTX.mul_bp(wcfg.undecided_per_seat_milli, whip_mult_bp)
  local nay_per = CTX.mul_bp(wcfg.nay_per_seat_milli, whip_mult_bp)

  local seats_needed = maj - yea
  local acc_seats = 0
  local acc_cost = 0

  local u_planets = ctx.undecided_planet_seats or {}
  for i = 1, #u_planets do
    if acc_seats >= seats_needed then break end
    local s = u_planets[i]
    local c = s * und_per
    if c < wcfg.undecided_planet_min_milli then
      c = wcfg.undecided_planet_min_milli
    end
    acc_seats = acc_seats + s
    acc_cost = acc_cost + c
  end

  local u_blocs = ctx.undecided_bloc_seats or {}
  for i = 1, #u_blocs do
    if acc_seats >= seats_needed then break end
    local s = u_blocs[i]
    acc_seats = acc_seats + s
    acc_cost = acc_cost + s * und_per
  end

  local n_planets = ctx.nay_planet_seats or {}
  for i = 1, #n_planets do
    if acc_seats >= seats_needed then break end
    local s = n_planets[i]
    acc_seats = acc_seats + s
    acc_cost = acc_cost + s * nay_per
  end

  local n_blocs = ctx.nay_bloc_seats or {}
  for i = 1, #n_blocs do
    if acc_seats >= seats_needed then break end
    local s = n_blocs[i]
    acc_seats = acc_seats + s
    acc_cost = acc_cost + s * nay_per
  end

  if acc_cost <= 0 then
    return { needed = false }
  end

  local bk = ctx.bill_kind or ""
  local tactic = "infra_grant"
  if bk == "declare_war" or bk == "emergency_defense_budget" then
    tactic = "defense_pork"
  elseif bk == "tax_reform" then
    tactic = "fiscal_concession"
  end

  return {
    needed = true,
    tactic = tactic,
    grant_amount_milli = acc_cost,
  }
end

-- 11. Mancur Olson (1993) 坐寇边际财政税负、生活品进口补贴、治安与战债优化器 (`optimize_stationary_bandit_fiscal`)
function M.optimize_stationary_bandit_fiscal(ctx)
  local sb = DATA.ai.sovereign_geopolitics.stationary_bandit_fiscal
  local thr = DATA.ai.sovereign_geopolitics.thresholds

  local t_swarm = ctx.swarm_threat_bp or 0
  local at_war = (ctx.at_war == true)
  local homeland_threatened = (ctx.homeland_threatened == true)
  local existential = homeland_threatened or (t_swarm >= thr.swarm_unity_front_threshold_bp)

  local max_fatigue = ctx.max_fatigue_bp or 0
  local max_pp_loss = ctx.max_pp_loss_bp or 0
  local any_warning = (ctx.any_warning_or_worse == true)
  local total_sec_need = ctx.total_sec_need_milli or 0
  local total_pop = ctx.total_pop or 0
  local total_cons_spend = ctx.total_consumption_spend_milli or 0
  local delegated_provinces = ctx.delegated_provinces or 0

  local subsidize_subsistence = (max_pp_loss > sb.subsistence_pp_loss_bp)
    or (ctx.living_prices_elevated == true)
    or (max_fatigue >= sb.subsistence_fatigue_bp)

  local unrest_cliff_bp = ctx.policy_unrest_threshold_bp or 4500
  if unrest_cliff_bp < sb.min_unrest_cliff_bp then
    unrest_cliff_bp = sb.min_unrest_cliff_bp
  end

  local treasury = ctx.treasury_milli or 0
  local hh_cash = ctx.households_cash_milli or 0
  local treasury_floor = ctx.treasury_floor_milli or 800000
  local target_order = ctx.target_procurement_order_milli or 0

  local pop_for_hh = total_pop
  if pop_for_hh < sb.poll_pop_floor then
    pop_for_hh = sb.poll_pop_floor
  end
  local bonds_issued = ctx.war_bonds_issued_milli or 0
  local treasury_healthy = (treasury >= treasury_floor) and (bonds_issued <= treasury + treasury_floor)
  local preserve_private_liquidity = (not at_war)
    and (not existential)
    and (not subsidize_subsistence)
    and (
      treasury > treasury_floor * sb.vault_overflow_floor_mult + target_order
      or (treasury_healthy and hh_cash < pop_for_hh * sb.household_liquidity_per_pop_milli)
    )

  local gamma_bp = sb.gamma_peace_bp
  if existential then
    gamma_bp = sb.gamma_existential_bp
  elseif at_war then
    gamma_bp = sb.gamma_war_bp
  end

  local desired_mode = "peace"
  if existential then
    desired_mode = "war"
  elseif at_war then
    desired_mode = "mobilization"
  end
  local desired_credit = homeland_threatened or existential

  local cur_poll_bp = ctx.cur_poll_bp or 1200
  local cur_city_bp = ctx.cur_city_bp or 1000
  local last_tax_rev = ctx.last_monthly_tax_revenue_milli or 0
  if last_tax_rev < sb.sec_rev_floor_milli then
    last_tax_rev = sb.sec_rev_floor_milli
  end
  local sec_cap = mul_bp_floor(last_tax_rev, sb.sec_rev_cap_bp)
  local sec_cap_tr = mul_bp_floor(treasury, sb.sec_treasury_cap_bp)
  if sec_cap_tr > sec_cap then
    sec_cap = sec_cap_tr
  end

  local previews = ctx.bundle_previews or {}
  local best_poll_tier = "medium"
  local best_city_bp = 1100
  local best_sector_bp = 1600
  local best_rates = ctx.default_rates or { 1600, 1100, 1000, 1000, 1000, 1000, 1000, 1000 }
  local best_sec = 0
  local best_obj = nil

  for i = 1, #previews do
    local cand = previews[i]
    local pt = cand.poll_tier or "medium"
    local city_bp = cand.city_bp or 1100
    local sector_bp = cand.sector_bp or 1600
    local payroll_bp = cand.payroll_bp or 1100

    local skip = false
    if preserve_private_liquidity then
      if (pt ~= "low" and pt ~= "medium") or city_bp > sb.preserve_max_city_bp then
        skip = true
      end
    end
    if (not skip) and (not existential) and (any_warning or max_fatigue >= unrest_cliff_bp - sb.strike_guard_cliff_margin_bp) then
      if payroll_bp > sb.strike_guard_max_payroll_bp or city_bp > sb.strike_guard_max_city_bp then
        skip = true
      end
    end

    if not skip then
      local proj_fat = CTX.clamp(max_fatigue + (cand.projected_max_fatigue_delta_bp or 0), 0, 10000)
      local sec_need = cand.projected_security_need_milli or 0
      if total_sec_need > sec_need then
        sec_need = total_sec_need
      end
      local security = 0
      if proj_fat >= sb.sec_activate_fatigue_bp or any_warning then
        security = sec_need
        if security > sec_cap then
          security = sec_cap
        end
        if security < 0 then
          security = 0
        end
      end

      local new_poll_bp = cand.poll_rate_bp or cur_poll_bp
      local poll_delta = trunc_div(pop_for_hh * sb.poll_yield_per_pop_milli * (new_poll_bp - cur_poll_bp), 10000)
      local cons_base = total_cons_spend
      local pop_cons_floor = total_pop * sb.cons_spend_per_pop_floor_milli
      if pop_cons_floor > cons_base then
        cons_base = pop_cons_floor
      end
      local city_delta = trunc_div(cons_base * (city_bp - cur_city_bp), 10000)

      local city_over = city_bp - sb.city_basket_base_bp
      if city_over < 0 then city_over = 0 end
      local basket_adj = (city_over // sb.city_basket_div)
      if subsidize_subsistence then
        basket_adj = basket_adj - sb.subsistence_fatigue_relief_bp
      end
      local eff_fatigue = CTX.clamp(proj_fat + basket_adj, 0, 10000)

      local cliff_start = unrest_cliff_bp - sb.cliff_offset_bp
      if cliff_start < sb.cliff_min_bp then
        cliff_start = sb.cliff_min_bp
      end
      local over_cliff = eff_fatigue - cliff_start
      if over_cliff < 0 then over_cliff = 0 end

      local birth_loss = (pop_for_hh * eff_fatigue * sb.birth_loss_weight) // 10000
      local cov_bp = 10000
      if sec_need > 0 then
        cov_bp = CTX.clamp((security * 10000) // sec_need, 0, 10000)
      end
      local denom_cov = sb.strike_cov_base_bp + cov_bp
      if denom_cov < 1 then denom_cov = 1 end
      local strike_cliff = (over_cliff * over_cliff * sb.strike_cliff_weight * sb.strike_cov_base_bp) // denom_cov
      local unrest_pen = ((birth_loss + strike_cliff) * gamma_bp) // 10000

      local elite_hazard = 0
      if delegated_provinces >= sb.elite_hazard_min_provinces and (not at_war) and (not existential) then
        if pt == "very_high" then
          elite_hazard = delegated_provinces * sb.elite_hazard_very_high_milli
        elseif pt == "high" then
          elite_hazard = delegated_provinces * sb.elite_hazard_high_milli
        end
      end

      local treasury_net = (cand.projected_treasury_net_milli or 0) + poll_delta + city_delta - security
      local obj = treasury_net - unrest_pen - elite_hazard

      if best_obj == nil or obj > best_obj then
        best_obj = obj
        best_poll_tier = pt
        best_city_bp = city_bp
        best_sector_bp = sector_bp
        best_rates = cand.rates
        best_sec = security
      end
    end
  end

  local avail_bond = ctx.avail_bond_limit_milli or 0
  local liq_gap = treasury_floor + target_order - treasury
  if liq_gap < 0 then liq_gap = 0 end
  local war_bond_issue = 0
  if (existential or (at_war and treasury < treasury_floor)) and avail_bond >= sb.war_bond_min_limit_milli then
    local desired_issue = sb.war_bond_default_issue_milli
    if liq_gap > 0 then
      desired_issue = liq_gap
      if desired_issue < sb.war_bond_min_gap_issue_milli then
        desired_issue = sb.war_bond_min_gap_issue_milli
      end
    end
    war_bond_issue = desired_issue
    if war_bond_issue > avail_bond then
      war_bond_issue = avail_bond
    end
  end

  return {
    mode = desired_mode,
    rates = best_rates,
    security_milli = best_sec,
    defense_credit = desired_credit,
    poll_tax_tier = best_poll_tier,
    city_consumption_tax_bp = best_city_bp,
    high_margin_sector_tax_bp = best_sector_bp,
    subsidize_subsistence_imports = subsidize_subsistence,
    war_bond_issue_milli = war_bond_issue,
  }
end

-- 12. 坐寇边际财政具体指令集规划（含关税保护比、议会加税法案门槛与战债发行）(`plan_stationary_bandit_commands`)
function M.plan_stationary_bandit_commands(ctx)
  local sb = DATA.ai.sovereign_geopolitics.stationary_bandit_fiscal
  local thr = DATA.ai.sovereign_geopolitics.thresholds
  local plan = M.optimize_stationary_bandit_fiscal(ctx)

  local at_war = (ctx.at_war == true)
  local t_swarm = ctx.swarm_threat_bp or 0
  local homeland_threatened = (ctx.homeland_threatened == true)
  local existential = homeland_threatened or (t_swarm >= thr.swarm_unity_front_threshold_bp)
  local is_republic = (ctx.is_republic == true)
  local tax_req_asm = (ctx.tax_requires_assembly == true) or is_republic
  local is_feudal = (ctx.is_feudal == true)

  local actions = {}
  local n_act = 0

  -- 1. 生活必需品进口补贴关税 (food & consumer_goods)
  if plan.subsidize_subsistence_imports == true then
    local want_exp = "balanced"
    if (ctx.max_pp_loss_bp or 0) > sb.subsistence_pp_loss_bp then
      want_exp = "protect"
    end
    local sub_goods = ctx.subsistence_tariffs or {}
    for i = 1, #sub_goods do
      local g = sub_goods[i]
      if g.cur_import ~= "encourage" or g.cur_export ~= want_exp then
        n_act = n_act + 1
        actions[n_act] = {
          kind = "set_resource_tariff",
          resource_id = g.resource_id,
          import_policy = "encourage",
          export_policy = want_exp,
        }
      end
    end
  end

  -- 2. 工业原材料动态关税 (minerals, energy, alloys)
  local protect_ratio_bp = ctx.tariff_protect_ratio_bp or 8800
  local ind_goods = ctx.industrial_tariffs or {}
  for i = 1, #ind_goods do
    local g = ind_goods[i]
    local intl_p = g.intl_price_milli or 0
    local dom_p = g.dom_price_milli or 0
    if intl_p > 0 then
      local want_imp = "balanced"
      local want_exp = "balanced"
      if (at_war or existential) and g.resource_id == "alloys" then
        want_imp = "encourage"
        want_exp = "protect"
      elseif g.resource_id == "energy" and plan.subsidize_subsistence_imports == true then
        want_imp = "encourage"
        want_exp = "balanced"
      elseif dom_p * 10000 < intl_p * protect_ratio_bp then
        want_imp = "protect"
        want_exp = "balanced"
      elseif dom_p * 10000 > intl_p * sb.tariff_encourage_high_ratio_bp then
        want_imp = "encourage"
        want_exp = "protect"
      end
      if g.cur_import ~= want_imp or g.cur_export ~= want_exp then
        n_act = n_act + 1
        actions[n_act] = {
          kind = "set_resource_tariff",
          resource_id = g.resource_id,
          import_policy = want_imp,
          export_policy = want_exp,
        }
      end
    end
  end

  -- 3. 城市消费税
  if plan.city_consumption_tax_bp ~= (ctx.cur_city_bp or 1000) then
    n_act = n_act + 1
    actions[n_act] = {
      kind = "set_city_consumption_tax",
      tax_bp = plan.city_consumption_tax_bp,
    }
  end

  -- 4. 人头税档位与奢侈品行业税（遵守地方怨气红线与 1A 议会加税授权法案）
  local pact_join_griev = ctx.pact_join_grievance_bp or 5200
  local max_prov_griev = ctx.max_prov_grievance_bp or 0
  local cur_poll_bp = ctx.cur_poll_bp or 1200
  local want_poll_bp = (ctx.poll_rate_by_tier and ctx.poll_rate_by_tier[plan.poll_tax_tier]) or cur_poll_bp

  local griev_blocks_hike = is_feudal
    and (not existential)
    and (max_prov_griev >= pact_join_griev - sb.feudal_hike_grievance_margin_bp)
    and (want_poll_bp > cur_poll_bp)

  local proposed_tax_bill = false
  local cur_poll_tier = ctx.cur_poll_tier or "medium"
  if plan.poll_tax_tier ~= cur_poll_tier and (not griev_blocks_hike) then
    if tax_req_asm and want_poll_bp > cur_poll_bp then
      if ctx.has_poll_tax_mandate == true and (ctx.max_tax_mandate_bp or 0) >= want_poll_bp then
        n_act = n_act + 1
        actions[n_act] = { kind = "set_poll_tax_tier", tier = plan.poll_tax_tier }
      elseif ctx.has_open_tax_bill ~= true then
        local req_bp = want_poll_bp
        if plan.high_margin_sector_tax_bp > req_bp then
          req_bp = plan.high_margin_sector_tax_bp
        end
        n_act = n_act + 1
        actions[n_act] = { kind = "propose_bill", bill_kind = "tax_reform", param_bp = req_bp }
        proposed_tax_bill = true
      end
    else
      n_act = n_act + 1
      actions[n_act] = { kind = "set_poll_tax_tier", tier = plan.poll_tax_tier }
    end
  end

  local target_lux_bp = plan.high_margin_sector_tax_bp
  if target_lux_bp > sb.luxury_tax_cap_bp then
    target_lux_bp = sb.luxury_tax_cap_bp
  end
  local cur_lux_bp = ctx.cur_lux_tax_bp or 1800
  local griev_blocks_lux = is_feudal
    and (not existential)
    and (max_prov_griev >= pact_join_griev - sb.feudal_hike_grievance_margin_bp)
    and (target_lux_bp > cur_lux_bp)

  if target_lux_bp ~= cur_lux_bp and (not griev_blocks_hike) and (not griev_blocks_lux) then
    if tax_req_asm and target_lux_bp > cur_lux_bp then
      if (not proposed_tax_bill)
        and (plan.poll_tax_tier == cur_poll_tier)
        and (ctx.has_poll_tax_mandate == true)
        and ((ctx.max_tax_mandate_bp or 0) >= target_lux_bp)
      then
        n_act = n_act + 1
        actions[n_act] = { kind = "set_luxury_sector_tax", tax_bp = target_lux_bp }
      elseif (not proposed_tax_bill) and (ctx.has_open_tax_bill ~= true) then
        n_act = n_act + 1
        actions[n_act] = { kind = "propose_bill", bill_kind = "tax_reform", param_bp = target_lux_bp }
      end
    else
      n_act = n_act + 1
      actions[n_act] = { kind = "set_luxury_sector_tax", tax_bp = target_lux_bp }
    end
  end

  -- 5. 国家经济政策、治安经费与国防信贷
  local active_needed = ((ctx.policy_applied_month or 0) > 0)
    or existential
    or at_war
    or (plan.subsidize_subsistence_imports == true)
    or ((ctx.max_fatigue_bp or 0) >= sb.policy_activate_fatigue_bp)
    or (plan.security_milli > 0)

  local rates_diff = false
  local cur_rates = ctx.cur_plan_rates or {}
  for r = 1, 8 do
    if (cur_rates[r] or 0) ~= (plan.rates[r] or 0) then
      rates_diff = true
      break
    end
  end
  local sec_diff = math.abs(plan.security_milli - (ctx.cur_plan_security_milli or 0))
  if active_needed and (
    (ctx.cur_plan_mode or "") ~= plan.mode
    or rates_diff
    or (ctx.cur_plan_defense_credit == true) ~= plan.defense_credit
    or sec_diff > sb.policy_sec_diff_floor_milli
  ) then
    n_act = n_act + 1
    actions[n_act] = {
      kind = "set_economic_policy",
      mode = plan.mode,
      rates = plan.rates,
      security_milli = plan.security_milli,
      defense_credit = plan.defense_credit,
    }
  end

  -- 6. 议会紧急国防预算法案与战债发行
  local bond_issued = ctx.war_bonds_issued_milli or 0
  local bond_cap = ctx.war_bond_cap_milli or 0
  local high_bond_util = (at_war and bond_issued * 10000 >= bond_cap * sb.emergency_bill_bond_util_bp)
  if is_republic and (existential or high_bond_util)
    and ctx.has_emergency_budget_mandate ~= true
    and ctx.has_open_emergency_budget_bill ~= true
  then
    n_act = n_act + 1
    actions[n_act] = {
      kind = "propose_bill",
      bill_kind = "emergency_defense_budget",
      param_bp = sb.emergency_bill_param_bp,
    }
  end

  if plan.war_bond_issue_milli >= sb.war_bond_emit_floor_milli then
    n_act = n_act + 1
    actions[n_act] = {
      kind = "issue_war_bond",
      amount_milli = plan.war_bond_issue_milli,
    }
  end

  return {
    plan = plan,
    actions = actions,
  }
end

return M
