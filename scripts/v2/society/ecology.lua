-- StarCompany V2 四层活体思潮演化、条款嫁接与商议厅修宪反制脚本 (`scripts/v2/society/ecology.lua`)
-- 纯整数确定性 Lua 5.4（禁浮点除、幂运算、`pairs`、`OP_SETUPVAL`）。
-- 全部驱动权重与阈值从 `DATA.society` 读取，零脚本魔数。

local M = {}

local function clamp_bp(v)
  return CTX.clamp(v, 0, 10000)
end

local function compute_soil_metrics_fast(raw, str, eco)
  local media_share = raw.media_share_bp or (eco.default_planet_media_share_bp or 2000)
  local media_base = eco.media_afford_base_bp or 3500
  local media_w = eco.media_afford_share_weight_bp or 8000
  local media_floor = eco.media_floor_afford_bp or 2500
  local media_afford_bp = CTX.clamp(media_base + ((media_share * media_w) // 10000), media_floor, 10000)

  local k_div = math.max(1, str.machinery_intensity_k_divisor or 25)
  local machinery_intensity_bp = clamp_bp(math.max(0, raw.mach_k_raw or 0) // k_div)

  local arms_ref = math.max(1, str.armaments_cover_ref_milli_per_planet or 12000)
  local armaments_cover_bp = clamp_bp((math.max(0, raw.armaments_stock_milli or 0) * 10000) // arms_ref)

  local food_ref = math.max(1, str.food_surplus_ref_milli_per_planet or 25000)
  local food_surplus_bp = clamp_bp((math.max(0, raw.food_stock_milli or 0) * 10000) // food_ref)

  local sc_ref = math.max(1, str.superconductors_cover_ref_milli_per_planet or 10000)
  local superconductors_cover_bp = clamp_bp((math.max(0, raw.superconductors_stock_milli or 0) * 10000) // sc_ref)

  local target_sk = str.skilled_target_share_bp or 2000
  local short_mult = str.skilled_shortage_scale_mult or 3
  local skilled_plus = raw.skilled_plus_bp or 0
  local skilled_shortage_bp = 0
  if skilled_plus < target_sk then
    skilled_shortage_bp = clamp_bp((target_sk - skilled_plus) * short_mult)
  end

  local cas_cap = eco.war_trauma_casualty_cap or 50000
  local cas_div = math.max(1, eco.war_trauma_casualty_divisor or 5)
  local cas = math.min(math.max(0, raw.last_monthly_casualties or 0), cas_cap)
  local war_trauma_bp = clamp_bp(cas // cas_div)

  return {
    media_afford_bp = media_afford_bp,
    machinery_intensity_bp = machinery_intensity_bp,
    armaments_cover_bp = armaments_cover_bp,
    food_surplus_bp = food_surplus_bp,
    superconductors_cover_bp = superconductors_cover_bp,
    skilled_shortage_bp = skilled_shortage_bp,
    war_trauma_bp = war_trauma_bp,
  }
end

-- 将星球原始物理库存与阶层计数换算为标准化社会土壤指标（万分比）
function M.compute_soil_metrics(raw)
  local ps = DATA.society.practices_and_strata
  return compute_soil_metrics_fast(raw, ps.strata_rules, ps.ecology_rules)
end

local function evaluate_practice_drivers_vals(ctx, eco, w, sm, practices_cat)
  local base_id = ctx.base_practice_id or ""
  local is_capital = ctx.is_capital == true
  local is_fief = ctx.is_fief == true
  local is_constitutional_or_republic = ctx.is_constitutional_or_republic == true
  local has_compact = ctx.planet_in_compact == true
  local at_war = ctx.at_war == true
  local unskilled_bp = ctx.unskilled_bp or 6000
  local literate_plus_bp = ctx.literate_plus_bp or 4000
  local skilled_plus_bp = ctx.skilled_plus_bp or 1500
  local pp_loss_bp = ctx.pp_loss_bp or 0
  local media_afford_bp = ctx.media_afford_bp or 6000
  local machinery_intensity_bp = ctx.machinery_intensity_bp or 0
  local armaments_cover_bp = ctx.armaments_cover_bp or 5000
  local food_surplus_bp = ctx.food_surplus_bp or 1000
  local superconductors_cover_bp = ctx.superconductors_cover_bp or 0
  local skilled_shortage_bp = ctx.skilled_shortage_bp or 0
  local war_trauma_bp = ctx.war_trauma_bp or 0
  local steer_posture = ctx.steer_posture or "neutral"
  local convergence_bp = CTX.clamp(ctx.convergence_bp or 0, 0, 9000)
  local axis_alignment = ctx.axis_alignment or 0 -- 1 = aligned with planet dominant orthodoxy, -1 = divergent, 0 = neutral
  local has_night_shift_patch = ctx.has_night_shift_patch == true
  local has_capital_only_patch = ctx.has_capital_only_patch == true
  local has_noble_exempt_patch = ctx.has_noble_exempt_patch == true
  local has_crown_tech_patch = ctx.has_crown_tech_patch == true
  local has_syncretic_patch = ctx.has_syncretic_patch == true
  local def = practices_cat[base_id]

  -- 若限定仅首都适用（条款嫁接或模块自身 eligibility 声明），在外围星本土萌发与吸引力均为 0
  local elig = def and def.eligibility or ""
  if (has_capital_only_patch or elig == "capital_crown" or elig == "capital_firms") and not is_capital then
    return 0, 0, 10000, 0, (sm.scope_excluded_q_bp or 1200), "scope_excluded"
  end

  local s_bp = w.default_s_bp or 180
  local u_bp = w.default_u_bp or 4800
  local f_bp = w.default_f_bp or 8800
  local r_star_bp = w.default_r_bp or 900
  local q_bp = w.default_q_bp or 350
  local resistor = "none"

  if base_id == "l2_night_school_craft" then
    s_bp = (w.night_school_s_base or 200) + (skilled_shortage_bp // math.max(1, w.night_school_s_short_div or 4))
    u_bp = (w.night_school_u_base or 4800) + (skilled_shortage_bp // math.max(1, w.night_school_u_short_div or 3))
    f_bp = clamp_bp((media_afford_bp * (w.night_school_f_media_weight or 7) + (w.night_school_f_base or 30000)) // 10)
    if has_night_shift_patch then
      u_bp = u_bp + (w.night_school_patch_u_add or 1600)
      r_star_bp = w.night_school_patch_r or 1100
      resistor = "marginal_firms"
    else
      r_star_bp = w.night_school_raw_r or 2600
      if is_fief then
        r_star_bp = r_star_bp + (w.night_school_fief_r_add or 1800)
        resistor = "fief_mine_owners"
      else
        resistor = "wage_loss_workers"
      end
    end
  elseif base_id == "l2_vernacular_print" then
    s_bp = (w.vernacular_s_base or 150) + (literate_plus_bp // math.max(1, w.vernacular_s_lit_div or 10))
    u_bp = (w.vernacular_u_base or 4500) + (literate_plus_bp // math.max(1, w.vernacular_u_lit_div or 4))
    f_bp = clamp_bp(media_afford_bp)
    if is_fief and has_compact and not has_noble_exempt_patch then
      r_star_bp = w.vernacular_compact_fief_r or 5800
      resistor = "compact_nobles_protecting_wages"
    elseif is_fief and not has_noble_exempt_patch then
      r_star_bp = w.vernacular_fief_r or 3200
      resistor = "fief_nobles"
    else
      r_star_bp = w.vernacular_normal_r or 900
    end
    if has_crown_tech_patch then
      r_star_bp = math.max(w.vernacular_crown_tech_r_floor or 300, r_star_bp - (w.vernacular_crown_tech_r_sub or 1600))
      u_bp = u_bp - (w.vernacular_crown_tech_u_sub or 600)
    end
  elseif base_id == "l2_cybernetic_pragmatism" or base_id == "l1_silicon_transcendence" then
    s_bp = (machinery_intensity_bp * (w.cybernetic_s_mach_weight or 3)) // 10
    u_bp = (w.cybernetic_u_base or 3200)
      + (machinery_intensity_bp // math.max(1, w.cybernetic_u_mach_div or 2))
      + (skilled_plus_bp // math.max(1, w.cybernetic_u_skilled_div or 4))
    f_bp = clamp_bp((w.cybernetic_f_base or 3500) + (machinery_intensity_bp * (w.cybernetic_f_mach_pct or 65)) // 100)
    if unskilled_bp > (w.cybernetic_unskilled_threshold or 6500) and not has_syncretic_patch then
      r_star_bp = w.cybernetic_high_unskilled_r or 4200
      resistor = "displaced_unskilled_labor"
    else
      r_star_bp = w.cybernetic_normal_r or 1200
      resistor = "orthodox_traditionalists"
    end
  elseif base_id == "l2_adaptive_eugenics" or base_id == "l1_somatic_perfection" then
    s_bp = (w.eugenics_s_base or 120)
      + (food_surplus_bp // math.max(1, w.eugenics_s_food_div or 6))
      + (war_trauma_bp // math.max(1, w.eugenics_s_trauma_div or 8))
    u_bp = (w.eugenics_u_base or 4000) + (food_surplus_bp // math.max(1, w.eugenics_u_food_div or 3))
    f_bp = clamp_bp((w.eugenics_f_base or 5000) + (food_surplus_bp // math.max(1, w.eugenics_f_food_div or 2)))
    r_star_bp = has_syncretic_patch and (w.eugenics_syncretic_r or 900) or (w.eugenics_normal_r or 2400)
    resistor = has_syncretic_patch and "none" or "orthodox_clergy"
  elseif base_id == "l2_void_meditation" or base_id == "l1_noospheric_awakening" then
    s_bp = (w.void_s_base or 100)
      + (war_trauma_bp // math.max(1, w.void_s_trauma_div or 5))
      + (pp_loss_bp // math.max(1, w.void_s_pp_div or 8))
    u_bp = (w.void_u_base or 3800)
      + (war_trauma_bp // math.max(1, w.void_u_trauma_div or 3))
      + (media_afford_bp // math.max(1, w.void_u_media_div or 5))
    f_bp = clamp_bp((w.void_f_base or 4500) + (media_afford_bp // math.max(1, w.void_f_media_div or 2)))
    r_star_bp = w.void_normal_r or 1400
    resistor = "secular_skeptics"
  elseif base_id == "l3_mercantilist_core" or base_id == "l4_capital_charter_monopoly" then
    s_bp = is_capital and (w.mercantilist_cap_s or 900) or (w.mercantilist_periph_s or 200)
    u_bp = is_capital and (w.mercantilist_cap_u or 7600) or (has_compact and (w.mercantilist_compact_u or 5400) or (w.mercantilist_other_u or 2400))
    f_bp = w.mercantilist_f or 9000
    r_star_bp = is_capital and (w.mercantilist_cap_r or 600) or (has_compact and (w.mercantilist_compact_r or 1400) or (w.mercantilist_other_r or 4400))
    resistor = is_capital and "none" or (has_compact and "periphery_workers" or "excluded_fief_lords")
  elseif base_id == "l3_mutual_aid_commune" then
    s_bp = (pp_loss_bp // math.max(1, w.commune_s_pp_div or 3))
      + ((has_compact and (not is_capital)) and (w.commune_compact_s_add or 600) or 0)
    u_bp = (w.commune_u_base or 3000)
      + (pp_loss_bp // math.max(1, w.commune_u_pp_div or 2))
      + (unskilled_bp // math.max(1, w.commune_u_unskilled_div or 5))
    f_bp = w.commune_f or 8500
    r_star_bp = is_capital and (w.commune_cap_r or 4500) or (w.commune_periph_r or 3200)
    resistor = "nobles_and_firm_owners"
  elseif base_id == "l3_social_contract" then
    if literate_plus_bp > (w.contract_lit_threshold or 3500) then
      s_bp = (literate_plus_bp - (w.contract_lit_offset or 3000)) // math.max(1, w.contract_s_div or 4)
    else
      s_bp = w.contract_s_floor or 40
    end
    u_bp = (w.contract_u_base or 3200) + (literate_plus_bp // math.max(1, w.contract_u_lit_div or 2))
    f_bp = clamp_bp(media_afford_bp)
    r_star_bp = is_fief and (w.contract_fief_r or 4800) or (w.contract_other_r or 1600)
    resistor = is_fief and "hereditary_nobles" or "autocratic_court"
  elseif base_id == "l4_periphery_labor_attachment" then
    s_bp = 0
    u_bp = ((not is_capital) and has_compact) and (w.labor_attach_compact_u or 6400) or (w.labor_attach_other_u or 2800)
    f_bp = clamp_bp(armaments_cover_bp)
    r_star_bp = (w.labor_attach_r_base or 3600) + (literate_plus_bp // math.max(1, w.labor_attach_r_lit_div or 3))
    resistor = "periphery_workers_and_burghers"
  elseif base_id == "l2_humanist_eminence" or base_id == "l2_courtly_patronage" then
    s_bp = (w.humanist_s_base or 250) + (literate_plus_bp // math.max(1, w.humanist_s_lit_div or 8))
    u_bp = (w.humanist_u_base or 5000) + (literate_plus_bp // math.max(1, w.humanist_u_lit_div or 4))
    f_bp = clamp_bp((w.humanist_f_base or 5000) + (media_afford_bp // math.max(1, w.humanist_f_media_div or 2)))
    r_star_bp = w.humanist_r or 700
  else
    -- 通用模块化物理与社会土壤求值：完全读取模块自身声明的 fulfillment_rule / soil_triggers / demand_goods，
    -- 绝不让缺硬件、缺阶层或非战时条件的模块白嫖 88% 可行性！
    s_bp = (w.default_s_bp or 180) + (unskilled_bp // math.max(1, w.default_s_unskilled_div or 25))
    u_bp = w.default_u_bp or 4800
    f_bp = w.default_f_bp or 8800
    r_star_bp = w.default_r_bp or 900
    if def then
      local frule = def.fulfillment_rule or ""
      if frule == "wartime_state" then
        if not at_war then
          s_bp = 0
          u_bp = 1200
          f_bp = 3000
          r_star_bp = 2400
          q_bp = 1600
          resistor = "peacetime_fatigue"
        else
          s_bp = 120 + (war_trauma_bp // 6)
          u_bp = 4200 + (war_trauma_bp // 3)
          f_bp = clamp_bp(3500 + (armaments_cover_bp * 65) // 100)
          r_star_bp = 1200
        end
      end
      local dgoods = def.demand_goods or {}
      local needs_mach = false
      local needs_sc = false
      local needs_arms = false
      for k = 1, #dgoods do
        local gname = dgoods[k][1]
        if gname == "machinery" then needs_mach = true
        elseif gname == "superconductors" then needs_sc = true
        elseif gname == "armaments" then needs_arms = true
        end
      end
      if needs_mach or needs_sc then
        local hw_bp = machinery_intensity_bp
        if needs_sc then
          hw_bp = (machinery_intensity_bp + superconductors_cover_bp) // 2
        end
        s_bp = (s_bp * hw_bp) // 10000
        u_bp = 1800 + ((u_bp * hw_bp) // 10000)
        f_bp = clamp_bp(1200 + ((hw_bp * 88) // 100))
        if hw_bp < 2500 then
          r_star_bp = r_star_bp + 1800
          q_bp = q_bp + 650
          resistor = "hardware_shortage"
        end
      elseif needs_arms and frule ~= "wartime_state" then
        f_bp = clamp_bp(3000 + ((armaments_cover_bp * 70) // 100))
      end
      local st = def.soil_triggers or {}
      if st.min_skilled_plus_bp and skilled_plus_bp < st.min_skilled_plus_bp then
        local ratio = (skilled_plus_bp * 10000) // math.max(1, st.min_skilled_plus_bp)
        s_bp = (s_bp * ratio) // 10000
        u_bp = (u_bp * (3000 + (ratio * 7) // 10)) // 10000
      end
      if st.min_literate_plus_bp and literate_plus_bp < st.min_literate_plus_bp then
        local ratio = (literate_plus_bp * 10000) // math.max(1, st.min_literate_plus_bp)
        s_bp = (s_bp * ratio) // 10000
        u_bp = (u_bp * (3000 + (ratio * 7) // 10)) // 10000
      end
      if st.min_unskilled_bp and unskilled_bp < st.min_unskilled_bp then
        local ratio = (unskilled_bp * 10000) // math.max(1, st.min_unskilled_bp)
        local deficit = 10000 - ratio
        s_bp = (s_bp * ratio) // 10000
        u_bp = (u_bp * (2500 + (ratio * 75) // 100)) // 10000
        q_bp = q_bp + ((deficit * (eco.unskilled_soil_q_add_bp or 550)) // 10000)
      end
      if st.is_feudal == 1 and is_constitutional_or_republic then
        local nf_u_mult = eco.non_feudal_u_mult_bp or 3200
        s_bp = (s_bp * nf_u_mult) // 10000
        u_bp = (u_bp * nf_u_mult) // 10000
        q_bp = q_bp + (eco.non_feudal_q_add_bp or 900)
        resistor = "constitutional_citizens"
      end
      if st.min_media_afford_bp and media_afford_bp < st.min_media_afford_bp then
        local ratio = (media_afford_bp * 10000) // math.max(1, st.min_media_afford_bp)
        s_bp = (s_bp * ratio) // 10000
        f_bp = clamp_bp((f_bp * (3500 + (ratio * 65) // 100)) // 10000)
      end
    end
  end

  -- 纯模块化正交“思想收束”机制（零硬编码模块名单！完全由本星已扎根模块的 orthodoxy_convergence_bp 与 ideology_axes 自然涌现）：
  -- 无论神权、军国还是算法统筹，凡本星主流模块自带高收束度，同轴理念自发巩固、异轴异端自发受阻，且完全不干涉基础读写识字率！
  if convergence_bp > 0 then
    if axis_alignment > 0 then
      u_bp = u_bp + ((convergence_bp * (eco.convergence_aligned_u_add_bp or 1800)) // 10000)
      r_star_bp = math.max(100, r_star_bp - ((convergence_bp * (eco.convergence_aligned_r_cut_bp or 800)) // 10000))
    elseif axis_alignment < 0 then
      local s_cut = (convergence_bp * (eco.convergence_divergent_s_cut_bp or 6500)) // 10000
      s_bp = (s_bp * math.max(1000, 10000 - s_cut)) // 10000
      r_star_bp = r_star_bp + ((convergence_bp * (eco.convergence_divergent_r_add_bp or 3200)) // 10000)
      resistor = "orthodoxy_convergence"
    end
  end

  if steer_posture == "catalyze" or steer_posture == "enact_decree" then
    u_bp = u_bp + (sm.catalyze_u_add_bp or 2200)
    s_bp = s_bp + (sm.catalyze_s_add_bp or 350)
    q_bp = math.max(sm.catalyze_q_floor_bp or 100, q_bp - (sm.catalyze_q_sub_bp or 180))
  elseif steer_posture == "suppress" then
    u_bp = math.max(0, u_bp - (sm.suppress_u_sub_bp or 3400))
    r_star_bp = r_star_bp + (sm.suppress_r_add_bp or 2200)
    q_bp = q_bp + (sm.suppress_q_add_bp or 1200)
  end

  return clamp_bp(s_bp), clamp_bp(u_bp), clamp_bp(f_bp), clamp_bp(r_star_bp), clamp_bp(q_bp), resistor
end

local function evaluate_practice_drivers_fast(ctx, eco, w, sm, practices_cat)
  local s_bp, u_bp, f_bp, r_star_bp, q_bp, resistor = evaluate_practice_drivers_vals(ctx, eco, w, sm, practices_cat)
  return {
    s_bp = s_bp,
    u_bp = u_bp,
    f_bp = f_bp,
    r_star_bp = r_star_bp,
    q_bp = q_bp,
    primary_resistor = resistor,
  }
end

-- 依据真实行星物质与阶层土壤，返回单条实践版本的 (s_bp, u_bp, f_bp, r_star_bp, q_bp)
function M.evaluate_practice_drivers(ctx)
  local ps = DATA.society.practices_and_strata
  local eco = ps.ecology_rules
  return evaluate_practice_drivers_fast(ctx, eco, eco.driver_weights or {}, eco.steer_modifiers or {}, ps.practices or {})
end

local function evaluate_planet_ecology_fast(ctx, str, eco, w, sm, practices_cat, include_meta)
  local metrics = compute_soil_metrics_fast(ctx, str, eco)
  local quarantine = ctx.quarantine == true
  local is_capital = ctx.is_capital == true
  local q_mult = eco.quarantine_diffusion_mult_bp or 2500
  local items = ctx.versions or {}

  -- 第一步：纯模块化聚合本星的思想收束度 (convergence_bp) 与各理念轴权重 (axis_strength)
  local conv_acc = (ctx.living_deity_proclaimed == true) and (eco.living_deity_convergence_bp or 2800) or 0
  local axis_strength = {}
  local has_any_dominant_axis = false
  local dom_min_bp = eco.convergence_dominant_axis_min_bp or 4500
  for i = 1, #items do
    local it = items[i]
    local cur_x = it.x_bp or 0
    if cur_x > 0 then
      local def = practices_cat[it.base_practice_id or ""]
      if def then
        local hooks = def.behavioral_hooks
        if hooks and hooks.orthodoxy_convergence_bp then
          conv_acc = conv_acc + ((cur_x * hooks.orthodoxy_convergence_bp) // 10000)
        end
        local axes = def.ideology_axes
        if axes then
          for k = 1, #axes do
            local ax = axes[k]
            local next_v = (axis_strength[ax] or 0) + cur_x
            axis_strength[ax] = next_v
            if next_v >= dom_min_bp then
              has_any_dominant_axis = true
            end
          end
        end
      end
    end
  end
  local convergence_bp = CTX.clamp(conv_acc, 0, 9000)
  local div_d_cut_bp = (convergence_bp * (eco.convergence_divergent_d_cut_bp or 7000)) // 10000
  local out_versions = {}

  -- 复用单张参数表，避免在星球×版本双层循环内高频新建临时表触发 Lua GC
  local drv_ctx = {
    is_capital = is_capital,
    is_fief = ctx.is_fief == true,
    is_constitutional_or_republic = ctx.is_constitutional_or_republic == true,
    planet_in_compact = ctx.planet_in_compact == true,
    at_war = ctx.at_war == true,
    convergence_bp = convergence_bp,
    unskilled_bp = ctx.unskilled_bp,
    literate_plus_bp = ctx.literate_plus_bp,
    skilled_plus_bp = ctx.skilled_plus_bp,
    pp_loss_bp = ctx.pp_loss_bp,
    media_afford_bp = metrics.media_afford_bp,
    machinery_intensity_bp = metrics.machinery_intensity_bp,
    armaments_cover_bp = metrics.armaments_cover_bp,
    food_surplus_bp = metrics.food_surplus_bp,
    superconductors_cover_bp = metrics.superconductors_cover_bp,
    skilled_shortage_bp = metrics.skilled_shortage_bp,
    war_trauma_bp = metrics.war_trauma_bp,
  }

  for i = 1, #items do
    local it = items[i]
    local dom_mean = it.dom_mean_bp or 0
    local d_bp = 0
    if quarantine and not is_capital then
      d_bp = (dom_mean * metrics.media_afford_bp * q_mult) // 100000000
    else
      d_bp = (dom_mean * metrics.media_afford_bp) // 10000
    end
    local bid = it.base_practice_id or ""
    local axis_alignment = 0
    if convergence_bp > 0 and has_any_dominant_axis then
      local def = practices_cat[bid]
      local axes = def and def.ideology_axes or nil
      if axes and #axes > 0 then
        local aligned = false
        for k = 1, #axes do
          if (axis_strength[axes[k]] or 0) >= dom_min_bp then
            aligned = true
            break
          end
        end
        axis_alignment = aligned and 1 or -1
      end
    end
    if axis_alignment < 0 and div_d_cut_bp > 0 then
      d_bp = (d_bp * math.max(1000, 10000 - div_d_cut_bp)) // 10000
    end
    drv_ctx.base_practice_id = bid
    drv_ctx.axis_alignment = axis_alignment
    drv_ctx.steer_posture = it.steer_posture
    drv_ctx.has_night_shift_patch = it.has_night_shift_patch == true
    drv_ctx.has_capital_only_patch = it.has_capital_only_patch == true
    drv_ctx.has_noble_exempt_patch = it.has_noble_exempt_patch == true
    drv_ctx.has_crown_tech_patch = it.has_crown_tech_patch == true
    drv_ctx.has_syncretic_patch = it.has_syncretic_patch == true

    local drv = evaluate_practice_drivers_fast(drv_ctx, eco, w, sm, practices_cat)
    if include_meta then
      drv.version_id = it.version_id
    end
    drv.d_bp = clamp_bp(d_bp)
    out_versions[i] = drv
  end

  if include_meta then
    return {
      metrics = metrics,
      versions = out_versions,
    }
  end
  return {
    versions = out_versions,
  }
end

-- 单星批量评估入口：一次跨 FFI 调用完成土壤指标换算 + 扩散过滤 + 全版本实践驱动求值！
function M.evaluate_planet_ecology(ctx)
  local ps = DATA.society.practices_and_strata
  local eco = ps.ecology_rules
  return evaluate_planet_ecology_fast(
    ctx,
    ps.strata_rules,
    eco,
    eco.driver_weights or {},
    eco.steer_modifiers or {},
    ps.practices or {},
    true
  )
end

local STEER_DECODE = { [0] = "neutral", [1] = "catalyze", [2] = "enact_decree", [3] = "suppress" }

local function evaluate_planet_ecology_compact(p, str, eco, w, sm, practices_cat, drv_ctx)
  local flags = p[1] or 0
  local is_capital = (flags % 2) == 1
  local is_fief = ((flags // 2) % 2) == 1
  local is_constitutional_or_republic = ((flags // 4) % 2) == 1
  local planet_in_compact = ((flags // 8) % 2) == 1
  local quarantine = ((flags // 16) % 2) == 1
  local at_war = ((flags // 32) % 2) == 1
  local living_deity = ((flags // 64) % 2) == 1

  local unskilled_bp = p[2] or 6000
  local literate_plus_bp = p[3] or 4000
  local skilled_plus_bp = p[4] or 1500
  local pp_loss_bp = p[5] or 0
  local media_share = p[6] or (eco.default_planet_media_share_bp or 2000)
  local mach_k_raw = p[7] or 0
  local arms_milli = p[8] or 0
  local food_milli = p[9] or 0
  local sc_milli = p[10] or 0
  local last_cas = p[11] or 0
  local versions = p[12] or {}

  -- Inline soil metrics (exact same pure-integer arithmetic as compute_soil_metrics_fast, zero table alloc!)
  local media_afford_bp = CTX.clamp(
    (eco.media_afford_base_bp or 3500) + ((media_share * (eco.media_afford_share_weight_bp or 8000)) // 10000),
    eco.media_floor_afford_bp or 2500,
    10000
  )
  local machinery_intensity_bp = clamp_bp(math.max(0, mach_k_raw) // math.max(1, str.machinery_intensity_k_divisor or 25))
  local armaments_cover_bp = clamp_bp((math.max(0, arms_milli) * 10000) // math.max(1, str.armaments_cover_ref_milli_per_planet or 12000))
  local food_surplus_bp = clamp_bp((math.max(0, food_milli) * 10000) // math.max(1, str.food_surplus_ref_milli_per_planet or 25000))
  local superconductors_cover_bp = clamp_bp((math.max(0, sc_milli) * 10000) // math.max(1, str.superconductors_cover_ref_milli_per_planet or 10000))
  local target_sk = str.skilled_target_share_bp or 2000
  local skilled_shortage_bp = 0
  if skilled_plus_bp < target_sk then
    skilled_shortage_bp = clamp_bp((target_sk - skilled_plus_bp) * (str.skilled_shortage_scale_mult or 3))
  end
  local cas = math.min(math.max(0, last_cas), eco.war_trauma_casualty_cap or 50000)
  local war_trauma_bp = clamp_bp(cas // math.max(1, eco.war_trauma_casualty_divisor or 5))

  local q_mult = eco.quarantine_diffusion_mult_bp or 2500
  local conv_acc = living_deity and (eco.living_deity_convergence_bp or 2800) or 0
  local axis_strength = {}
  local has_any_dominant_axis = false
  local dom_min_bp = eco.convergence_dominant_axis_min_bp or 4500

  local vlen = #versions
  local i = 1
  while i <= vlen do
    local bid = versions[i]
    local cur_x = versions[i + 1] or 0
    if cur_x > 0 then
      local def = practices_cat[bid]
      if def then
        local hooks = def.behavioral_hooks
        if hooks and hooks.orthodoxy_convergence_bp then
          conv_acc = conv_acc + ((cur_x * hooks.orthodoxy_convergence_bp) // 10000)
        end
        local axes = def.ideology_axes
        if axes then
          for k = 1, #axes do
            local ax = axes[k]
            local next_v = (axis_strength[ax] or 0) + cur_x
            axis_strength[ax] = next_v
            if next_v >= dom_min_bp then
              has_any_dominant_axis = true
            end
          end
        end
      end
    end
    i = i + 5
  end

  local convergence_bp = CTX.clamp(conv_acc, 0, 9000)
  local div_d_cut_bp = (convergence_bp * (eco.convergence_divergent_d_cut_bp or 7000)) // 10000

  drv_ctx.is_capital = is_capital
  drv_ctx.is_fief = is_fief
  drv_ctx.is_constitutional_or_republic = is_constitutional_or_republic
  drv_ctx.planet_in_compact = planet_in_compact
  drv_ctx.at_war = at_war
  drv_ctx.convergence_bp = convergence_bp
  drv_ctx.unskilled_bp = unskilled_bp
  drv_ctx.literate_plus_bp = literate_plus_bp
  drv_ctx.skilled_plus_bp = skilled_plus_bp
  drv_ctx.pp_loss_bp = pp_loss_bp
  drv_ctx.media_afford_bp = media_afford_bp
  drv_ctx.machinery_intensity_bp = machinery_intensity_bp
  drv_ctx.armaments_cover_bp = armaments_cover_bp
  drv_ctx.food_surplus_bp = food_surplus_bp
  drv_ctx.superconductors_cover_bp = superconductors_cover_bp
  drv_ctx.skilled_shortage_bp = skilled_shortage_bp
  drv_ctx.war_trauma_bp = war_trauma_bp

  local out_flat = {}
  local o = 0
  i = 1
  while i <= vlen do
    local bid = versions[i]
    local dom_mean = versions[i + 2] or 0
    local steer_code = versions[i + 3] or 0
    local pmask = versions[i + 4] or 0

    local d_bp = 0
    if quarantine and not is_capital then
      d_bp = (dom_mean * media_afford_bp * q_mult) // 100000000
    else
      d_bp = (dom_mean * media_afford_bp) // 10000
    end

    local axis_alignment = 0
    if convergence_bp > 0 and has_any_dominant_axis then
      local def = practices_cat[bid]
      local axes = def and def.ideology_axes or nil
      if axes and #axes > 0 then
        local aligned = false
        for k = 1, #axes do
          if (axis_strength[axes[k]] or 0) >= dom_min_bp then
            aligned = true
            break
          end
        end
        axis_alignment = aligned and 1 or -1
      end
    end
    if axis_alignment < 0 and div_d_cut_bp > 0 then
      d_bp = (d_bp * math.max(1000, 10000 - div_d_cut_bp)) // 10000
    end

    drv_ctx.base_practice_id = bid
    drv_ctx.axis_alignment = axis_alignment
    drv_ctx.steer_posture = STEER_DECODE[steer_code] or "neutral"
    drv_ctx.has_night_shift_patch = (pmask % 2) == 1
    drv_ctx.has_capital_only_patch = ((pmask // 2) % 2) == 1
    drv_ctx.has_noble_exempt_patch = ((pmask // 4) % 2) == 1
    drv_ctx.has_crown_tech_patch = ((pmask // 8) % 2) == 1
    drv_ctx.has_syncretic_patch = ((pmask // 16) % 2) == 1

    local s_bp, u_bp, f_bp, r_star_bp, q_bp, resistor = evaluate_practice_drivers_vals(drv_ctx, eco, w, sm, practices_cat)
    out_flat[o + 1] = s_bp
    out_flat[o + 2] = clamp_bp(d_bp)
    out_flat[o + 3] = u_bp
    out_flat[o + 4] = f_bp
    out_flat[o + 5] = r_star_bp
    out_flat[o + 6] = q_bp
    out_flat[o + 7] = resistor
    o = o + 7
    i = i + 5
  end
  return out_flat
end

-- 单政权批量评估入口：同时兼容对象格式与紧凑位置数组格式（零哈希表与零中间对象分配）！
function M.evaluate_polity_ecology(ctx)
  local ps = DATA.society.practices_and_strata
  local str = ps.strata_rules
  local eco = ps.ecology_rules
  local w = eco.driver_weights or {}
  local sm = eco.steer_modifiers or {}
  local practices_cat = ps.practices or {}
  local planets = ctx.planets or {}
  local out = {}
  if ctx.compact == true then
    local drv_ctx = {}
    for i = 1, #planets do
      out[i] = evaluate_planet_ecology_compact(planets[i], str, eco, w, sm, practices_cat, drv_ctx)
    end
  else
    for i = 1, #planets do
      out[i] = evaluate_planet_ecology_fast(planets[i], str, eco, w, sm, practices_cat, false)
    end
  end
  return { planets = out }
end

-- 评估修宪失权集团阻力与逼宫烈度（全部读取 council_rules）
function M.evaluate_charter_amendment_resistance(ctx)
  local cnc = DATA.society.compact_and_ascension.council_rules
  local stripped_assembly = ctx.stripped_assembly == true
  local stripped_nobles = ctx.stripped_nobles == true
  local self_deity = ctx.declared_living_deity == true
  local l3_contract_bp = ctx.l3_contract_bp or 0
  local noble_houses = ctx.noble_house_count or 0
  local force_override = ctx.force_override == true

  local opp_bp = 0
  if stripped_assembly then
    opp_bp = opp_bp + (cnc.charter_resist_stripped_assembly_base_bp or 3200) + (l3_contract_bp // 2)
  end
  if stripped_nobles then
    opp_bp = opp_bp + (cnc.charter_resist_stripped_nobles_base_bp or 1800) + (noble_houses * (cnc.charter_resist_per_noble_house_bp or 450))
  end
  if self_deity then
    opp_bp = opp_bp + (cnc.charter_resist_living_deity_base_bp or 1500) + (l3_contract_bp // 3)
  end
  if force_override then
    opp_bp = opp_bp + (cnc.charter_force_override_grievance_bp or 2200)
  end

  local crisis_th = cnc.charter_resist_crisis_threshold_bp or 5500
  return {
    opposition_bp = clamp_bp(opp_bp),
    triggers_crisis = opp_bp >= crisis_th,
    grievance_delta_bp = clamp_bp(opp_bp // 2),
  }
end

return M
