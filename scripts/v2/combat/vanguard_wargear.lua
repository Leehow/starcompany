-- StarCompany V2 战神与星际战士单兵战甲六槽位合成与研发公式 (`scripts/v2/combat/vanguard_wargear.lua`)
-- 100% 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`/`next`、禁可变上值。

local M = {}

local function wg_root()
  if DATA and DATA.combat and DATA.combat.vanguard_wargear then
    return DATA.combat.vanguard_wargear
  end
  return {}
end

local function find_part(catalog, part_id)
  if not catalog or not part_id or part_id == "" then
    return nil
  end
  for i = 1, #catalog do
    local p = catalog[i]
    if p.id == part_id then
      return p
    end
  end
  return nil
end

-- 1. 计算单个战神或星际战士在当前六槽位部件 + 文明七大基础科研代际 + 建军学说下的实时物理战力与功率/散热合法性
function M.evaluate_wargear_loadout(ctx)
  local root = wg_root()
  local routes = root.ascension_routes or {}
  local docs = root.force_doctrines or {}
  local catalog = root.wargear_catalog or {}

  local route_key = ctx.route_kind or "mortal_sovereign"
  local rdef = routes[route_key] or routes.mortal_sovereign or {}
  local is_apex = ctx.is_apex == true
  local doc_key = ctx.doctrine_posture or "balanced_arms"
  local ddef = docs[doc_key] or docs.balanced_arms or {}
  local gens = ctx.frontier_gens or {}
  local custom_bonuses = ctx.part_quality_bp or {}

  local armor = is_apex and (rdef.base_armor_tier or 700) or (rdef.warrior_base_armor or 440)
  local pen = is_apex and (rdef.base_penetration or 720) or (rdef.warrior_base_pen or 440)
  local fp = is_apex and (rdef.base_firepower or 3900) or (rdef.warrior_base_fp or 560)
  local def = is_apex and (rdef.base_defense or 4200) or (rdef.warrior_base_def or 620)
  local breach = is_apex and (rdef.base_fort_breach_bp or 5000) or 1400
  local shock = is_apex and (rdef.base_shock_pressure or 640) or (rdef.warrior_base_shock or 320)
  local cohesion = is_apex and (rdef.base_cohesion or 920) or 820
  local regen = is_apex and (rdef.base_regen_bp or 500) or 150
  local pd_ev = is_apex and 2200 or 1200
  local mob = 10000
  local power_out = is_apex and 120 or 50
  local power_draw = 0
  local heat_cap = is_apex and 120 or 55
  local heat_gen = 0
  local mass = is_apex and 90 or 55
  local aura_bp = is_apex and (1200 + (rdef.base_cohesion_aura_bp or 0)) or (250 + (rdef.warrior_cohesion_aura_bp or 0))

  local equipped = ctx.equipped_part_ids or {}
  local errors = {}
  local slot_seen = {}

  for i = 1, #equipped do
    local pid = equipped[i]
    local part = find_part(catalog, pid)
    if part ~= nil then
      if part.apex_only == true and not is_apex then
        errors[#errors + 1] = (part.label_zh or pid) .. " 仅限国家顶点战神装备"
      end
      local slot = part.slot or ""
      if slot ~= "" and slot_seen[slot] == true then
        errors[#errors + 1] = "同一装备槽位重复装配：" .. slot
      end
      slot_seen[slot] = true

      local fgen = gens[part.frontier or ""] or 1
      local tech_mult_bp = 10000 + math.max(0, fgen - (part.min_gen or 1)) * 1200
      local qual_bp = custom_bonuses[pid] or 10000
      local syn_bp = 10000
      if (part.route_synergy or "") ~= "" and part.route_synergy == route_key then
        syn_bp = 11800
      end
      local scale_bp = CTX.clamp((((tech_mult_bp * qual_bp) // 10000) * syn_bp) // 10000, 8000, 22000)

      armor = armor + (((part.armor_tier or 0) * scale_bp) // 10000)
      pen = pen + (((part.penetration or 0) * scale_bp) // 10000)
      fp = fp + (((part.firepower or 0) * scale_bp) // 10000)
      def = def + (((part.defense or 0) * scale_bp) // 10000)
      breach = breach + (((part.fort_breach_bp or 0) * scale_bp) // 10000)
      shock = shock + (((part.shock_pressure or 0) * scale_bp) // 10000)
      aura_bp = aura_bp + (((part.cohesion_aura_bp or 0) * scale_bp) // 10000)
      regen = regen + (((part.regen_bp or 0) * scale_bp) // 10000)
      pd_ev = pd_ev + (part.pd_evasion_bp or 0)
      mob = mob + (part.mobility_bp or 0)
      power_out = power_out + (((part.power_output or 0) * tech_mult_bp) // 10000)
      power_draw = power_draw + (part.power_draw or 0)
      heat_cap = heat_cap + (((part.heat_capacity or 0) * tech_mult_bp) // 10000)
      heat_gen = heat_gen + (part.heat_gen or 0)
      mass = mass + (part.mass or 0)
    end
  end

  -- Apply force doctrine adjustments (orthogonal, zero special-casing)
  armor = math.max(50, armor + (ddef.armor_bonus or 0))
  pen = math.max(50, pen + (ddef.penetration_bonus or 0))
  cohesion = CTX.clamp(cohesion + (ddef.cohesion_bonus or 0), 300, 1200)
  local v_bonus_bp = 10000 + (ddef.vanguard_power_bonus_bp or 0)
  fp = (fp * v_bonus_bp) // 10000
  def = (def * v_bonus_bp) // 10000

  -- Real physical engineering constraints: Power & Heat budget (just like StarCompany ships!)
  if power_draw > power_out then
    errors[#errors + 1] = "微型能源核心供电不足（需 " .. tostring(power_draw) .. " / 供 " .. tostring(power_out) .. "）"
  end
  if heat_gen > heat_cap then
    errors[#errors + 1] = "单兵散热过载（产热 " .. tostring(heat_gen) .. " / 散热上限 " .. tostring(heat_cap) .. "）"
  end

  -- Mobility degrades organically with excessive armor/weapon mass
  local mass_pen_bp = math.max(0, (mass - (is_apex and 240 or 160)) * 15)
  mob = CTX.clamp(mob - mass_pen_bp, 5500, 16500)
  pd_ev = CTX.clamp(pd_ev, 500, 7500)
  breach = CTX.clamp(breach, 0, 9500)

  -- Apply battle-experience veteran seasoning (`xp_battles`: +2% per battle up to +30%)
  local xp_mult_bp = 10000 + math.min(3000, (ctx.xp_battles or 0) * 200)
  fp = (fp * xp_mult_bp) // 10000
  def = (def * xp_mult_bp) // 10000

  return {
    valid = (#errors == 0),
    errors = errors,
    armor_tier = CTX.clamp(armor, 50, 1400),
    penetration = CTX.clamp(pen, 50, 1400),
    firepower = math.max(50, fp),
    defense = math.max(50, def),
    fort_breach_bp = breach,
    shock_pressure = CTX.clamp(shock, 0, 1500),
    cohesion = cohesion,
    cohesion_aura_bp = CTX.clamp(aura_bp, 0, 3500),
    regen_bp = CTX.clamp(regen, 0, 3500),
    pd_evasion_bp = pd_ev,
    mobility_bp = mob,
    power_output = power_out,
    power_draw = power_draw,
    heat_capacity = heat_cap,
    heat_gen = heat_gen,
    total_mass = mass,
  }
end

-- 2. 评估政权当前 4 大战法（3 飞升 + 凡人合成）渐进演化等级（Lv.1..Lv.5，完全由真实科研代际、工业品供给与飞升进程自然涌现！）
function M.evaluate_polity_army_evolution(ctx)
  local root = wg_root()
  local stages_by_route = root.doctrine_evolution_stages or {}
  local route_key = ctx.route_kind or "mortal_sovereign"
  local stages = stages_by_route[route_key] or stages_by_route.mortal_sovereign or {}

  local key_gen = ctx.key_frontier_gen or 1
  local asc_bp = ctx.ascension_progress_bp or 0
  local proclaimed = ctx.ascension_proclaimed == true
  local supply_bp = CTX.clamp(ctx.industrial_supply_cover_bp or 10000, 2000, 10000)

  local best = stages[1]
  for i = 1, #stages do
    local st = stages[i]
    local gen_ok = key_gen >= (st.min_gen or 1)
    local asc_ok = asc_bp >= (st.min_asc_progress_bp or 0)
    local proc_ok = (st.requires_proclaimed ~= true) or proclaimed
    if gen_ok and asc_ok and proc_ok then
      best = st
    end
  end

  if best == nil then
    return {
      level = 1,
      stage_label_zh = "I阶 · 制式军团",
      army_flavor_zh = "常规制式部队",
      armor_add = 0,
      pen_add = 0,
      casualty_mitigation_bp = 0,
      fort_breach_add_bp = 0,
      armor_bypass_bp = 0,
      shock_add = 0,
      cohesion_add = 0,
      combined_arms_bonus_bp = 0,
      regen_recovery_bp = 0,
      upkeep_good = "armaments",
      supply_scale_bp = supply_bp,
    }
  end

  -- Industrial hardware shortage smoothly throttles higher-tier gear bonuses (zero magic free robots without machinery/AI cores!)
  local scale_bp = 5000 + (supply_bp // 2)
  return {
    level = best.level or 1,
    stage_label_zh = best.stage_label_zh or "",
    army_flavor_zh = best.army_flavor_zh or "",
    armor_add = ((best.armor_add or 0) * scale_bp) // 10000,
    pen_add = ((best.pen_add or 0) * scale_bp) // 10000,
    casualty_mitigation_bp = ((best.casualty_mitigation_bp or 0) * scale_bp) // 10000,
    fort_breach_add_bp = ((best.fort_breach_add_bp or 0) * scale_bp) // 10000,
    armor_bypass_bp = ((best.armor_bypass_bp or 0) * scale_bp) // 10000,
    shock_add = ((best.shock_add or 0) * scale_bp) // 10000,
    cohesion_add = ((best.cohesion_add or 0) * scale_bp) // 10000,
    combined_arms_bonus_bp = ((best.combined_arms_bonus_bp or 0) * scale_bp) // 10000,
    regen_recovery_bp = ((best.regen_recovery_bp or 0) * scale_bp) // 10000,
    upkeep_good = best.upkeep_good or "armaments",
    supply_scale_bp = scale_bp,
  }
end

-- 3. 战舰级单兵征募边际成本与月维护费报价（无人数硬上限，靠真实国库/人才筛选边际递涨与月维护自然限流）
function M.compute_vanguard_recruit_quote(ctx)
  local root = wg_root()
  local tp = root.tier_physics or {}
  local is_apex = ctx.is_apex == true
  local is_monarch = ctx.is_monarch_self == true
  local active_warriors = math.max(0, ctx.active_warrior_count or 0)
  if is_apex then
    local cost = is_monarch and (tp.apex_monarch_self_cost_cr or 6500) or (tp.apex_awaken_cost_cr or 4500)
    local draft = is_monarch and 0 or (tp.apex_awaken_manpower_draft or 25000)
    return {
      cost_cr = math.max(100, cost),
      manpower_draft = math.max(0, draft),
      total_days = math.max(10, tp.apex_awaken_days or 360),
      monthly_upkeep_cr = math.max(10, tp.apex_monthly_upkeep_cr or 120),
    }
  end
  local base_cost = math.max(100, tp.warrior_recruit_cost_cr or 1800)
  local step_bp = math.max(0, tp.warrior_marginal_cost_step_bp or 2500)
  local mult_bp = 10000 + active_warriors * step_bp
  local cost = (base_cost * mult_bp) // 10000
  return {
    cost_cr = math.max(base_cost, cost),
    manpower_draft = math.max(100, tp.warrior_recruit_manpower_draft or 10000),
    total_days = math.max(10, tp.warrior_recruit_days or 180),
    monthly_upkeep_cr = math.max(5, tp.warrior_monthly_upkeep_cr or 45),
  }
end

return M
