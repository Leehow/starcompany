-- StarCompany V2 行星四阶层教育流水线与物理机械资本 K 月度演化脚本 (`scripts/v2/society/strata_and_machinery.lua`)
-- 纯整数确定性 Lua 5.4（禁浮点除、幂运算、`pairs`、`OP_SETUPVAL`）。
-- 每月每个政权仅跨 FFI 调用 1 次，全部平衡参数从 `DATA.society.practices_and_strata.strata_rules` 读取。

local M = {}

-- 评估单个政权所有运营星球的月度教育晋升与典籍/学费消耗：
-- 1) AI 助教与物理机械化存量内生放大单校/单城吞吐并大幅压低人均教育成本；
-- 2) 缺技工的高工资溢价自动催生“缺工企业自费委培 + 居民自费商业教培”双市场渠道；
-- 3) 仅当领主通过凡尔赛外围附庸契约或思想压制法令刻意封锁民间办学时，市场教培开放度才会被压低！
function M.evaluate_polity_education(ctx)
  local rules = DATA.society.practices_and_strata.strata_rules
  local persons_per_pop = math.max(1, ctx.persons_per_pop or 1000000)
  local unit_persons = math.max(
    1,
    rules.education_unit_persons or ((rules.education_unit_pops or 1) * persons_per_pop)
  )
  local oral_per_acad = math.max(
    0,
    rules.oral_baseline_persons_per_academy or ((rules.oral_baseline_pops_per_academy or 6) * persons_per_pop)
  )
  local oral_per_city = math.max(
    0,
    rules.oral_baseline_persons_per_city or ((rules.oral_baseline_pops_per_city or 2) * persons_per_pop)
  )
  local teach_per_acad = math.max(
    1,
    rules.teacher_capacity_per_academy or ((rules.teacher_capacity_pops_per_academy or 40) * persons_per_pop)
  )
  local teach_per_city = math.max(
    1,
    rules.teacher_capacity_per_city or ((rules.teacher_capacity_pops_per_city or 12) * persons_per_pop)
  )
  local teach_floor = math.max(
    0,
    rules.base_teacher_capacity_floor or ((rules.base_teacher_capacity_pops_floor or 4) * persons_per_pop)
  )
  local oral_floor = math.max(
    0,
    rules.base_oral_capacity_floor or ((rules.base_oral_capacity_pops_floor or 1) * persons_per_pop)
  )
  local mentor_share_bp = CTX.clamp(rules.mentor_capacity_share_bp or 600, 0, 5000)
  local releasable_bp = CTX.clamp(rules.max_releasable_share_bp or 450, 50, 2000)
  local savant_bonus_bp = rules.savant_capital_edu_bonus_bp or 1500
  local compact_pen_bp = rules.compact_fief_edu_penalty_bp or -3500
  local mot_min = rules.motivation_mult_min_bp or 2000
  local mot_max = rules.motivation_mult_max_bp or 22000
  local war_chest_floor = math.max(0, rules.treasury_war_chest_floor_mcr or 2500000)
  local surplus_cap_bp = CTX.clamp(rules.treasury_surplus_edu_cap_bp or 150, 0, 5000)
  local max_per_planet = math.max(0, rules.max_monthly_edu_budget_per_planet_mcr or 15000)
  local budget_oral_div = math.max(1, rules.budget_oral_free_div or 2)

  -- AI 与机械化降本增效系数 + 市场高利润自发填补缺口参数
  local ai_mach_thr = math.max(0, rules.ai_mach_throughput_bp or 22000)
  local ai_cores_thr = math.max(0, rules.ai_cores_edu_throughput_bp or 18000)
  local ai_gen_thr = math.max(0, rules.ai_gen_throughput_bp or 4500)
  local ai_sil_thr = math.max(0, rules.ai_silicon_throughput_bp or 8000)
  local ai_mach_cut = math.max(0, rules.ai_mach_cost_cut_bp or 4000)
  local ai_cores_cut = math.max(0, rules.ai_cores_edu_cost_cut_bp or 3000)
  local ai_gen_cut = math.max(0, rules.ai_gen_cost_cut_bp or 800)
  local ai_cost_floor = CTX.clamp(rules.ai_cost_floor_bp or 2500, 1000, 10000)
  local hh_edu_share_bp = CTX.clamp(rules.hh_commercial_edu_share_bp or 200, 0, 2000)
  local hh_edu_floor_mcr = math.max(0, (rules.hh_commercial_edu_floor_cr or 1500) * 1000)
  local hh_edu_pl_cap = math.max(0, rules.hh_commercial_edu_planet_cap_mcr or 25000)
  local compact_throttle_bp = CTX.clamp(rules.compact_market_edu_throttle_bp or 7500, 0, 9500)
  local open_floor_bp = CTX.clamp(rules.suppress_edu_openness_floor_bp or 1500, 500, 10000)
  local skilled_target_bp = CTX.clamp(rules.skilled_target_share_bp or 2000, 500, 8000)

  local mq = rules.media_milli_per_1000_students or {}
  local tc = rules.tuition_mcr_per_1000_students or {}
  local ba = rules.base_applicant_share_bp or {}
  local media_q_base = {
    math.max(1, mq.unskilled_to_literate or 450),
    math.max(1, mq.literate_to_skilled or 850),
    math.max(1, mq.skilled_to_researcher or 1600),
  }
  local tuition_c_base = {
    math.max(1, tc.unskilled_to_literate or 80),
    math.max(1, tc.literate_to_skilled or 180),
    math.max(1, tc.skilled_to_researcher or 400),
  }
  local base_app_bp = {
    math.max(10, ba.unskilled_to_literate or 220),
    math.max(10, ba.literate_to_skilled or 160),
    math.max(5, ba.skilled_to_researcher or 90),
  }

  local planets = ctx.planets or {}
  local planet_cnt = math.max(1, #planets)
  local pol_cash = math.max(0, ctx.polity_cash_mcr or 0)
  local hh_cash = math.max(0, ctx.households_cash_mcr or 0)
  local supercomp_gen = math.max(1, ctx.supercomp_gen or 1)
  local silicon_online = ctx.silicon_online == true
  local surplus_cash = math.max(0, pol_cash - war_chest_floor)
  local state_per_planet = math.min(max_per_planet, (surplus_cash * surplus_cap_bp) // (10000 * planet_cnt))
  local hh_surplus = math.max(0, hh_cash - hh_edu_floor_mcr)
  local hh_base_per_planet = math.min(hh_edu_pl_cap, (hh_surplus * hh_edu_share_bp) // (10000 * planet_cnt))
  local has_real_savant = ctx.has_real_savant == true

  local out_planets = {}
  for idx = 1, #planets do
    local pl = planets[idx]
    local pops = {
      math.max(0, pl.unskilled or 0),
      math.max(0, pl.literate or 0),
      math.max(0, pl.skilled or 0),
    }
    local tot_civ = math.max(1, pops[1] + pops[2] + pops[3] + math.max(0, pl.researcher or 0))
    local cur_skilled_bp = ((pops[3] + math.max(0, pl.researcher or 0)) * 10000) // tot_civ
    local skilled_gap_bp = math.max(0, skilled_target_bp - cur_skilled_bp)

    -- 1. 市场办学开放度（纯模块化正交驱动：由各实践模块声明的 edu_openness_bp + 凡尔赛外围依附 + 显式压制令决定，不与思想收束/神权混为一谈！）
    local suppress_bp = CTX.clamp(pl.suppress_private_edu_bp or 0, 0, 10000)
    local mod_open_bp = pl.ideology_edu_openness_bp or 0
    local compact_cut = (pl.in_compact_fief == true) and compact_throttle_bp or 0
    local openness_bp = CTX.clamp(10000 + mod_open_bp - suppress_bp - compact_cut, open_floor_bp, 10000)

    -- 2. AI 智脑算力 + 物理机械化效率放大 & 边际成本崩塌
    local mach_bp = CTX.clamp(pl.machinery_intensity_bp or 0, 0, 10000)
    local ai_cores_bp = CTX.clamp(pl.ai_cores_cover_bp or 0, 0, 10000)
    local raw_ai_boost = ((mach_bp * ai_mach_thr) // 10000)
      + ((ai_cores_bp * ai_cores_thr) // 10000)
      + ((supercomp_gen - 1) * ai_gen_thr)
      + (silicon_online and ai_sil_thr or 0)
    local ai_thr_bp = 10000 + ((raw_ai_boost * openness_bp) // 10000)
    local raw_cost_cut = ((mach_bp * ai_mach_cut) // 10000)
      + ((ai_cores_bp * ai_cores_cut) // 10000)
      + ((supercomp_gen - 1) * ai_gen_cut)
    local ai_cost_bp = math.max(
      ai_cost_floor,
      10000 - ((raw_cost_cut * openness_bp) // 10000)
    )

    -- 3. 缺技工溢价自发拉动入学意愿 + 企业定向委培 + 居民商业 AI 教培
    local edu_bonus = (pl.ideology_edu_bonus_bp or 0)
      + ((skilled_gap_bp * openness_bp) // 10000)
    if has_real_savant and pl.is_capital == true then
      edu_bonus = edu_bonus + savant_bonus_bp
    end
    if pl.in_compact_fief == true then
      edu_bonus = edu_bonus + compact_pen_bp
    end
    local mot_mult = CTX.clamp(10000 + edu_bonus, mot_min, mot_max)

    local firm_pool_raw = math.max(0, pl.firm_training_pool_mcr or 0)
    local firm_budget = 0
    if skilled_gap_bp > 0 and firm_pool_raw > 0 then
      -- 技工缺口越大，企业越愿意把超额利润投入定向委培（高利润填补市场缺口！）
      local gap_intensity_bp = CTX.clamp(4000 + skilled_gap_bp * 3, 4000, 10000)
      firm_budget = (((firm_pool_raw * openness_bp) // 10000) * gap_intensity_bp) // 10000
    end
    local hh_comm_budget = (((hh_base_per_planet * (10000 + skilled_gap_bp)) // 10000) * openness_bp) // 10000

    local academies = math.max(0, pl.academies or 0)
    local cities = math.max(0, pl.cities or 0)
    -- 尺度无关教学席位：既含学院/城市固定硬件席位（随标准人口单位自动缩放），又含本地受教育群体的师徒传帮带比例席位，
    -- 确保百亿人口超级都会或大规模移民潮都能自然承接教育，不撞硬编码人头墙！
    local educated_pool = pops[2] + pops[3] + math.max(0, pl.researcher or 0)
    local mentor_seats = (educated_pool * mentor_share_bp) // 10000
    local base_teachers = academies * teach_per_acad + cities * teach_per_city + teach_floor + mentor_seats
    -- 开放市场 + 商业教培与企业实训基地同样提供额外教学席位！
    local market_seat_mult_bp = 10000 + ((openness_bp * (firm_budget > 0 and 6000 or 3000)) // 10000)
    local rem_teachers = (((base_teachers * ai_thr_bp) // 10000) * market_seat_mult_bp) // 10000
    local oral_base = ((academies * oral_per_acad + cities * oral_per_city + oral_floor + (mentor_seats // 4)) * ai_thr_bp) // 10000
    local avail_media = math.max(0, pl.avail_media_milli or 0)

    local rem_firm_b = firm_budget
    local rem_hh_b = hh_comm_budget
    local rem_state_b = state_per_planet

    local prom = { 0, 0, 0 }
    local media_used = 0
    local firm_spent = 0
    local hh_spent = 0
    local state_spent = 0

    for tier = 1, 3 do
      local src_pop = pops[tier]
      if src_pop > 0 and rem_teachers > 0 then
        local eff_media_q = math.max(1, (media_q_base[tier] * ai_cost_bp) // 10000)
        local eff_tuition_c = math.max(1, (tuition_c_base[tier] * ai_cost_bp) // 10000)
        local applicants = (src_pop * base_app_bp[tier] * mot_mult) // 100000000
        local releasable = (src_pop * releasable_bp) // 10000
        local tier_oral = oral_base // tier
        local media_cap = ((avail_media * unit_persons) // eff_media_q) + tier_oral
        local total_rem_b = rem_firm_b + rem_hh_b + rem_state_b
        local budget_cap = ((total_rem_b * unit_persons) // eff_tuition_c) + (oral_base // budget_oral_div)

        local n = applicants
        if rem_teachers < n then n = rem_teachers end
        if media_cap < n then n = media_cap end
        if budget_cap < n then n = budget_cap end
        if releasable < n then n = releasable end
        if src_pop < n then n = src_pop end
        if n < 0 then n = 0 end

        if n > 0 then
          prom[tier] = n
          rem_teachers = rem_teachers - n
          local beyond_oral = math.max(0, n - tier_oral)
          local m_need = (beyond_oral * eff_media_q) // unit_persons
          local m_take = math.min(m_need, avail_media)
          avail_media = avail_media - m_take
          media_used = media_used + m_take

          -- 市场优先填补：先由缺工企业定向委培 + 居民自费商业 AI 教培买单，最后才动用皇室财政！
          local t_need = (beyond_oral * eff_tuition_c) // unit_persons
          local f_take = math.min(t_need, rem_firm_b)
          rem_firm_b = rem_firm_b - f_take
          firm_spent = firm_spent + f_take
          t_need = t_need - f_take

          local h_take = math.min(t_need, rem_hh_b)
          rem_hh_b = rem_hh_b - h_take
          hh_spent = hh_spent + h_take
          t_need = t_need - h_take

          local s_take = math.min(t_need, rem_state_b)
          rem_state_b = rem_state_b - s_take
          state_spent = state_spent + s_take
        end
      end
    end

    out_planets[idx] = {
      planet_id = pl.planet_id,
      system_id = pl.system_id,
      p0 = prom[1],
      p1 = prom[2],
      p2 = prom[3],
      media_used_milli = media_used,
      tuition_mcr = state_spent,
      firm_training_mcr = firm_spent,
      hh_commercial_mcr = hh_spent,
      ai_throughput_bp = ai_thr_bp,
      ai_cost_bp = ai_cost_bp,
      market_openness_bp = openness_bp,
    }
  end

  return { planets = out_planets }
end

return M
