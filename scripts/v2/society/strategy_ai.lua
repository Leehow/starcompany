-- StarCompany V2 七国季度社会演化组合包 AI 与政体自主演进脚本 (`scripts/v2/society/strategy_ai.lua`)
-- 仅消费公开 SeatObservation，全部权重、宪章模板与演进门槛源自 `DATA.society.compact_and_ascension.ai_strategy`。

local M = {}

function M.plan_quarterly_directive(ctx)
  local cfg = DATA.society.compact_and_ascension.ai_strategy
  local sc = cfg.focus_scoring or {}
  local ce = cfg.constitutional_evolution or {}

  local month = ctx.month or 0
  local avg_hops_milli = ctx.avg_hops_milli or 1000
  local operational_planets = ctx.operational_planets or 1
  local skilled_shortage_bp = ctx.skilled_shortage_bp or 0
  local literate_plus_bp = ctx.literate_plus_bp or 3000
  local orthodoxy_convergence_bp = CTX.clamp(ctx.orthodoxy_convergence_bp or 0, 0, 9000)
  local border_threat_bp = ctx.border_threat_bp or 0
  local machinery_intensity_bp = ctx.machinery_intensity_bp or 0
  local current_focus = ctx.current_focus or "balanced_feudal"
  local candidate_wins = ctx.pending_wins or 0
  local pending_focus = ctx.pending_focus or ""
  local at_war = ctx.at_war == true
  local treasury_mcr = ctx.treasury_mcr or 0
  local at_war_shortage = (ctx.at_war_shortage == true)
    or (at_war and treasury_mcr < (cfg.war_shortage_treasury_mcr or 300000))
  local dynasty_pref = ctx.dynasty_preference or "pragmatic"
  local noble_house_count = ctx.noble_house_count or 0
  local appointed_gov_count = ctx.appointed_gov_count or 0
  local has_active_compact = ctx.has_active_compact == true
  local is_republic = ctx.is_republic == true
  local charter_requires_assembly_amend = ctx.charter_requires_assembly_amend == true
  local current_charter_has_chambers = ctx.current_charter_has_chambers == true
  local current_charter_has_cabinet = ctx.current_charter_has_cabinet == true
  local current_charter_has_hereditary = ctx.current_charter_has_hereditary == true
  local last_charter_amend_month = ctx.last_charter_amend_month or 0
  local last_compact_offer_month = ctx.last_compact_offer_month or 0
  local living_deity = ctx.living_deity_proclaimed == true
  local prelate_appointed = ctx.prelate_appointed == true
  local laureate_hall_unlocked = ctx.laureate_hall_unlocked == true
  local self_held_titles = ctx.self_held_titles or 0

  local avg_min_bp = ctx.avg_mineral_grade_bp or 10000
  local avg_en_bp = ctx.avg_energy_grade_bp or 10000
  local avg_agri_bp = ctx.avg_agri_grade_bp or 10000
  local avg_gas_bp = ctx.avg_rare_gas_grade_bp or 10000
  local industrial_endow_delta = ((avg_min_bp - 10000) + (avg_en_bp - 10000)) // 2
  local agrarian_endow_delta = (avg_agri_bp - 10000)
  local frontier_gas_delta = (avg_gas_bp - 10000)

  local switch_cost = cfg.switch_cost_bp or 450
  local req_wins = cfg.hysteresis_required_wins or 2

  -- ZERO scripted dynasty_preference rigging: every empire scores paths strictly from real
  -- planetary resource endowments, spatial spread, literacy, machinery, and security pressure!
  local scores = {
    {
      focus = "survival_floor",
      score = at_war_shortage and (sc.survival_war_shortage_score or 5400) or (sc.survival_peace_score or 2200),
      steer_practice = "l4_wartime_ration_requisition",
      secondary_practice = "l2_night_school_craft",
      tertiary_practice = "",
      decree_practice = "",
      media_share_bp = sc.survival_media_bp or 1000,
      want_compact = false,
    },
    {
      focus = "mercantilist_versailles",
      score = (sc.mercantilist_base or 2400)
        + math.min(sc.mercantilist_hops_cap or 1400, avg_hops_milli // math.max(1, sc.mercantilist_hops_div or 2))
        + math.min(sc.mercantilist_planet_cap or 1200, operational_planets * (sc.mercantilist_per_planet or 120))
        + (noble_house_count * 260)
        + math.max(0, frontier_gas_delta // 2),
      steer_practice = "l3_mercantilist_core",
      secondary_practice = "l4_capital_charter_monopoly",
      tertiary_practice = "l2_courtly_patronage",
      decree_practice = "",
      media_share_bp = sc.mercantilist_media_bp or 1500,
      want_compact = operational_planets >= (sc.mercantilist_compact_min_planets or 3),
    },
    {
      focus = "enlightenment_civic",
      score = (sc.enlightenment_base or 2500)
        + math.min(sc.enlightenment_lit_cap or 1800, literate_plus_bp // math.max(1, sc.enlightenment_lit_div or 4))
        + (skilled_shortage_bp // math.max(1, sc.enlightenment_short_div or 3))
        + (appointed_gov_count * 220)
        - (orthodoxy_convergence_bp // math.max(1, sc.enlightenment_conv_div or 4))
        - (border_threat_bp // math.max(1, sc.enlightenment_threat_div or 5)),
      steer_practice = "l2_vernacular_print",
      secondary_practice = "l3_social_contract",
      tertiary_practice = "l1_clockwork_empiricism",
      decree_practice = "l4_royal_salon_subsidy",
      media_share_bp = sc.enlightenment_media_bp or 4500,
      want_compact = false,
    },
    {
      focus = "silicon_technocracy",
      score = (sc.silicon_base or 2600)
        + math.min(sc.silicon_mach_cap or 1500, machinery_intensity_bp // math.max(1, sc.silicon_mach_div or 2))
        + math.min(sc.silicon_short_cap or 1000, skilled_shortage_bp // math.max(1, sc.silicon_short_div or 2))
        + (industrial_endow_delta // 2),
      steer_practice = "l2_cybernetic_pragmatism",
      secondary_practice = "l3_technocratic_directorate",
      tertiary_practice = "l1_silicon_transcendence",
      decree_practice = (machinery_intensity_bp >= (ce.silicon_coprocessor_min_mach_bp or 600)) and "l4_neural_coprocessor_grid" or "",
      media_share_bp = sc.silicon_media_bp or 3500,
      want_compact = false,
    },
    {
      focus = "martial_mobilization",
      score = (sc.martial_base or 2400)
        + ((border_threat_bp * (sc.martial_threat_pct or 90)) // 100)
        + math.max(0, (avg_min_bp - 10000) // 2),
      steer_practice = "l3_martial_meritocracy",
      secondary_practice = "l2_adaptive_eugenics",
      tertiary_practice = "l1_somatic_perfection",
      decree_practice = "",
      media_share_bp = sc.martial_media_bp or 1500,
      want_compact = false,
    },
    {
      focus = "orthodox_sanctum",
      score = (sc.orthodox_base or 2800)
        + (orthodoxy_convergence_bp // math.max(1, sc.orthodox_conv_div or 2))
        + (agrarian_endow_delta // 2)
        - (machinery_intensity_bp // 6),
      steer_practice = "l1_noospheric_awakening",
      secondary_practice = "l3_theocratic_unity",
      tertiary_practice = "l2_void_meditation",
      decree_practice = "l4_customs_ideology_quarantine",
      media_share_bp = sc.orthodox_media_bp or 2000,
      want_compact = false,
    },
  }

  local current_score = sc.default_current_score or 3000
  local best = scores[1]
  for i = 1, #scores do
    local cand = scores[i]
    if cand.focus == current_focus then
      current_score = cand.score
    end
    if cand.score > best.score then
      best = cand
    end
  end

  local chosen_focus = current_focus
  local next_pending = pending_focus
  local next_wins = candidate_wins
  local switched = false

  if best.focus == current_focus then
    next_pending = ""
    next_wins = 0
  elseif at_war_shortage and best.focus == "survival_floor" then
    chosen_focus = best.focus
    next_pending = ""
    next_wins = 0
    switched = true
  elseif best.score > current_score + switch_cost then
    if best.focus == pending_focus then
      next_wins = candidate_wins + 1
    else
      next_pending = best.focus
      next_wins = 1
    end
    if next_wins >= req_wins then
      chosen_focus = best.focus
      next_pending = ""
      next_wins = 0
      switched = true
    end
  else
    next_pending = ""
    next_wins = 0
  end

  local active = best
  for i = 1, #scores do
    if scores[i].focus == chosen_focus then
      active = scores[i]
    end
  end

  -- 1. 典籍印务产线配额（战时/平时范围由配置表统一约束）
  local media_bp = active.media_share_bp
  if at_war then
    media_bp = CTX.clamp(media_bp, cfg.war_media_share_min_bp or 500, cfg.war_media_share_max_bp or 1000)
  else
    media_bp = CTX.clamp(media_bp, cfg.peace_media_share_min_bp or 800, cfg.peace_media_share_max_bp or 1800)
  end

  -- 2. 皇家商议厅宪章自主演化（和平渐进演进：严禁无故强拆已有贵族世袭席位自爆内战！）
  local charter_min_m = ce.charter_eval_min_month or 24
  local charter_cd = ce.charter_amend_cooldown_months or 96
  local want_charter_tpl = ""
  if not is_republic and not charter_requires_assembly_amend
    and month >= charter_min_m
    and (last_charter_amend_month == 0 or (month - last_charter_amend_month) >= charter_cd)
  then
    if chosen_focus == "enlightenment_civic"
      and literate_plus_bp >= (ce.bicameral_min_literacy_bp or 3000)
      and orthodoxy_convergence_bp <= (ce.bicameral_max_convergence_bp or 4500)
    then
      if not current_charter_has_chambers then
        want_charter_tpl = "constitutional_bicameral"
      end
    elseif chosen_focus == "mercantilist_versailles" then
      if noble_house_count >= 2 and operational_planets >= (ce.estates_min_planets or 5) and not current_charter_has_chambers then
        want_charter_tpl = "estates_tripartite"
      elseif not current_charter_has_cabinet and not current_charter_has_chambers then
        want_charter_tpl = "noble_cabinet"
      end
    elseif chosen_focus == "martial_mobilization" then
      if not current_charter_has_cabinet and not current_charter_has_chambers then
        want_charter_tpl = "crown_responsible_cabinet"
      end
    elseif chosen_focus == "silicon_technocracy" then
      if machinery_intensity_bp >= (ce.silicon_coprocessor_min_mach_bp or 600) then
        if not current_charter_has_chambers and not current_charter_has_hereditary then
          want_charter_tpl = "silicon_autocracy"
        end
      elseif not current_charter_has_cabinet and not current_charter_has_chambers then
        want_charter_tpl = "crown_responsible_cabinet"
      end
    elseif chosen_focus == "orthodox_sanctum" then
      -- 正统神权保持皇权亲政并在礼仪殿加冕活神或大祭司
      want_charter_tpl = ""
    elseif (noble_house_count + appointed_gov_count) >= 3 and operational_planets >= (ce.estates_min_planets or 5) and not current_charter_has_chambers then
      want_charter_tpl = "estates_tripartite"
    end
  end

  -- 3. 凡尔赛首都核心-边缘特许契约自主签发判定
  local compact_min_m = ce.compact_eval_min_month or 36
  local compact_cd = ce.compact_offer_cooldown_months or 72
  local compact_min_cash = ce.compact_min_treasury_mcr or 600000
  local should_offer_compact = active.want_compact
    and (not has_active_compact)
    and (not at_war)
    and month >= compact_min_m
    and (last_compact_offer_month == 0 or (month - last_compact_offer_month) >= compact_cd)
    and treasury_mcr >= compact_min_cash
    and (noble_house_count + appointed_gov_count) > 0

  -- 4. 礼仪偏殿（圣殿宗座 / 活体真神 / 桂冠殿名士 / 《大独裁者》自封）
  -- 严禁议会共和或已立商议院的立宪国加冕活体真神；是否称神完全由思想收束度与集权结构自然涌现！
  local prelate_mode = "" -- "living_deity" | "notable" | "crown" | ""
  local laureate_mode = "" -- "appoint_notables" | "self_crown_one" | ""
  local deity_min_conv = ce.living_deity_min_convergence_bp or 1800
  local can_proclaim_deity = (not is_republic)
    and (not current_charter_has_chambers)
    and (orthodoxy_convergence_bp >= deity_min_conv)
  if chosen_focus == "orthodox_sanctum" then
    if can_proclaim_deity and (not living_deity) then
      prelate_mode = "living_deity"
    elseif (not prelate_appointed) and (not living_deity) then
      prelate_mode = "notable"
    end
    if can_proclaim_deity and laureate_hall_unlocked and self_held_titles == 0 then
      laureate_mode = "self_crown_one"
    end
  elseif chosen_focus == "enlightenment_civic" or chosen_focus == "silicon_technocracy" then
    if laureate_hall_unlocked and literate_plus_bp >= (ce.laureate_civic_min_literacy_bp or 2600) then
      laureate_mode = "appoint_notables"
    end
  elseif chosen_focus == "mercantilist_versailles" then
    if not prelate_appointed and not living_deity then
      prelate_mode = "notable"
    end
    if laureate_hall_unlocked then
      laureate_mode = "appoint_notables"
    end
  end

  return {
    chosen_focus = chosen_focus,
    pending_focus = next_pending,
    pending_wins = next_wins,
    switched = switched,
    steer_practice = active.steer_practice,
    secondary_steer_practice = active.secondary_practice,
    tertiary_steer_practice = active.tertiary_practice,
    decree_steer_practice = active.decree_practice or "",
    media_share_bp = media_bp,
    steer_monthly_budget_cap_cr = cfg.steer_monthly_budget_cap_cr or 25,
    want_compact = active.want_compact,
    want_charter_template = want_charter_tpl,
    should_offer_compact = should_offer_compact,
    compact_preferred_pool_cap_bp = ce.compact_preferred_pool_cap_bp or 3200,
    compact_governor_rebate_bp = ce.compact_governor_rebate_bp or 900,
    compact_invite_residual_bp = ce.compact_invite_residual_bp or 900,
    compact_invite_priority_bp = ce.compact_invite_priority_bp or 900,
    compact_invite_sweetener_cr = ce.compact_invite_sweetener_cr or 120,
    compact_expiry_months = ce.compact_expiry_months or 96,
    prelate_mode = prelate_mode,
    laureate_mode = laureate_mode,
    best_score_bp = active.score,
  }
end

return M
