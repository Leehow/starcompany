-- StarCompany V2 日级热路径与高频纯整数公式定义 (`scripts/v2/formulas/daily_curves.lua`)
-- 契约 2 (`BakedFunction`): 启动/热重载时仅跨 FFI 调用 1 次，返回纯整数 `FormulaExprDag` 与 `BakedMatrix2D`，
-- 由 Rust 在原生循环中批烘焙为 L2 驻留 `BakedLutBank`，日级循环 0 Lua 调用，修改本脚本或 JSON 热重载即生效！

local M = {}

-- 曲线 1: 跨尺度重甲跳弹曲线 (`combat_heavy_armor_deflect_1d`)
-- 输入 x = armor_milli * 10000 // max(1, pen_milli) ∈ [0, 200000]
function M.build_combat_heavy_armor_deflect_1d()
  local p = DATA.combat.combat_formulas.heavy_armor_deflect
  local g = EXPR.new()
  local x = g:input_x()
  local thr = g:const(p.threshold_ratio_bp)
  local full = g:const(p.full_bp)
  local floor_v = g:const(p.floor_bp)
  local num = g:const(p.threshold_ratio_bp * p.full_bp)
  local safe_x = g:max(x, g:const(1))
  local decayed = g:clamp(g:div_round(num, safe_x), floor_v, full)
  local out = g:select_le(x, thr, full, decayed)
  return {
    name = "combat_heavy_armor_deflect_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = { p.threshold_ratio_bp },
  }
end

-- 曲线 2: 市场供需比目标价格弹性曲线 (`market_price_target_1d`)
-- 输入 x = dem * 10000 // max(1, sup) ∈ [0, 40000]
function M.build_market_price_target_1d()
  local spec = DATA.formulas.luts_1d.market_price_target_1d
  local p = spec.params
  local g = EXPR.new()
  local x = g:input_x()
  local out = g:clamp(x, g:const(p.floor_bp), g:const(p.ceil_bp))
  return {
    name = "market_price_target_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = { p.floor_bp, p.ceil_bp },
  }
end

-- 曲线 3: 噬星虫潮三幕尸检 — 动能杀伤倍率 (`swarm_kinetic_autopsy_1d`)
function M.build_swarm_kinetic_autopsy_1d()
  local c = DATA.combat.combat_formulas.swarm_autopsy_curve
  local g = EXPR.new()
  local x = g:input_x()
  local gain = g:mul_bp(x, g:const(c.kinetic_span_bp))
  local raw = g:add(g:const(c.kinetic_base_bp), gain)
  local out = g:clamp(raw, g:const(c.kinetic_min_bp), g:const(c.kinetic_max_bp))
  return {
    name = "swarm_kinetic_autopsy_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 4: 噬星虫潮三幕尸检 — 热能烧灼杀伤倍率 (`swarm_thermal_autopsy_1d`)
function M.build_swarm_thermal_autopsy_1d()
  local c = DATA.combat.combat_formulas.swarm_autopsy_curve
  local knee_val = c.thermal_knee_intel_bp
  local hi_span_x = 10000 - knee_val
  if hi_span_x < 1 then
    hi_span_x = 1
  end
  local g = EXPR.new()
  local x = g:input_x()
  local knee = g:const(knee_val)
  local low_branch = g:add(
    g:const(c.thermal_low_base_bp),
    g:div_round(g:mul(x, g:const(c.thermal_low_span_bp)), g:const(knee_val))
  )
  local high_branch = g:add(
    g:const(c.thermal_high_base_bp),
    g:div_round(g:mul(g:sub(x, knee), g:const(c.thermal_high_span_bp)), g:const(hi_span_x))
  )
  local raw = g:select_lt(x, knee, low_branch, high_branch)
  local out = g:clamp(raw, g:const(c.thermal_min_bp), g:const(c.thermal_max_bp))
  return {
    name = "swarm_thermal_autopsy_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = { knee_val },
  }
end

-- 曲线 5: 噬星虫潮三幕尸检 — 导弹杀伤倍率 (`swarm_missile_autopsy_1d`)
function M.build_swarm_missile_autopsy_1d()
  local c = DATA.combat.combat_formulas.swarm_autopsy_curve
  local g = EXPR.new()
  local x = g:input_x()
  local gain = g:mul_bp(x, g:const(c.missile_span_bp))
  local raw = g:add(g:const(c.missile_base_bp), gain)
  local out = g:clamp(raw, g:const(c.missile_min_bp), g:const(c.missile_max_bp))
  return {
    name = "swarm_missile_autopsy_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 6: 噬星虫潮三幕尸检 — 人类对强酸/孢子减伤倍率 (`swarm_incoming_mitigation_1d`)
function M.build_swarm_incoming_mitigation_1d()
  local c = DATA.combat.combat_formulas.swarm_autopsy_curve
  local g = EXPR.new()
  local x = g:input_x()
  local cut = g:mul_bp(x, g:const(c.incoming_mitigation_span_bp))
  local raw = g:sub(g:const(10000), cut)
  local out = g:clamp(raw, g:const(c.incoming_mitigation_min_bp), g:const(10000))
  return {
    name = "swarm_incoming_mitigation_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 7: 维保裁减动态凸权重反超倍率 (`maint_convex_weight_mult_1d`)
function M.build_maint_convex_weight_mult_1d()
  local r = DATA.shipbuilding.maintenance_and_reliability.convex_rationing
  local g = EXPR.new()
  local d = g:input_x()
  local d2 = g:mul(d, d)
  local add_v = g:div_round(d2, g:const(r.convex_overtake_divisor))
  local out = g:clamp(g:add(g:const(10000), add_v), g:const(10000), g:const(150000))
  return {
    name = "maint_convex_weight_mult_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 8: 部件维保到位率 -> 实时性能倍率 (`maint_perf_from_funding_1d`)
function M.build_maint_perf_from_funding_1d()
  local r = DATA.shipbuilding.maintenance_and_reliability.convex_rationing
  local g = EXPR.new()
  local f = g:clamp(g:input_x(), g:const(0), g:const(10000))
  local d = g:sub(g:const(10000), f)
  local lin = g:mul_bp(d, g:const(r.perf_linear_bp))
  local quad = g:mul_bp(g:mul_bp(d, d), g:const(r.perf_quad_bp))
  local raw = g:sub(g:sub(g:const(10000), lin), quad)
  local out = g:clamp(raw, g:const(r.perf_floor_bp), g:const(10000))
  return {
    name = "maint_perf_from_funding_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 9: 有效可靠性 -> 月度维保费率倍率 (`reliability_upkeep_mult_1d`)
function M.build_reliability_upkeep_mult_1d()
  local ucfg = DATA.shipbuilding.maintenance_and_reliability.reliability_upkeep
  local g = EXPR.new()
  local rel = g:clamp(g:input_x(), g:const(ucfg.eff_rel_min_bp), g:const(ucfg.eff_rel_max_bp))
  local u = g:sub(g:const(10000), rel)
  local lin = g:div_round(g:mul(u, g:const(ucfg.linear_num)), g:const(ucfg.linear_den))
  local quad = g:div_round(g:mul(u, u), g:const(ucfg.quad_div))
  local raw = g:add(g:add(g:const(ucfg.base_mult_bp), lin), quad)
  local out = g:clamp(raw, g:const(ucfg.min_mult_bp), g:const(ucfg.max_mult_bp))
  return {
    name = "reliability_upkeep_mult_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 10: Duane 可靠性增长等效试验件月 -> 成熟度进度 (`duane_maturity_progress_1d`)
function M.build_duane_maturity_progress_1d()
  local dcfg = DATA.shipbuilding.maintenance_and_reliability.duane_reliability
  local g = EXPR.new()
  local e = g:clamp(g:input_x(), g:const(0), g:const(360))
  local sq = g:isqrt(g:mul(e, g:const(100)))
  local raw = g:div_round(g:mul(sq, g:const(dcfg.maturity_isqrt_scale)), g:const(dcfg.maturity_isqrt_div))
  local out = g:clamp(raw, g:const(0), g:const(10000))
  return {
    name = "duane_maturity_progress_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = { 1, 319 },
  }
end

-- 曲线 11: 有效闪避率 -> 齐射命中倍率 (`combat_evasion_hit_1d`)
function M.build_combat_evasion_hit_1d()
  local ecfg = DATA.combat.combat_formulas.regional_damage_and_malfunction
  local floor_v = ecfg.evasion_min_hit_bp
  local knee_x = 10000 - floor_v
  local g = EXPR.new()
  local x = g:clamp(g:input_x(), g:const(0), g:const(10000))
  local raw = g:sub(g:const(10000), x)
  local out = g:clamp(raw, g:const(floor_v), g:const(10000))
  return {
    name = "combat_evasion_hit_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = { knee_x },
  }
end

-- 曲线 12: 装舰零件有效可靠度 -> 高负荷交战单轮故障触发率 (`combat_malfunction_prob_1d`)
function M.build_combat_malfunction_prob_1d()
  local mcfg = DATA.combat.combat_formulas.regional_damage_and_malfunction
  local thr = mcfg.malfunction_rel_threshold_bp
  local g = EXPR.new()
  local rel = g:clamp(g:input_x(), g:const(5000), g:const(10000))
  local deficit = g:max(g:sub(g:const(thr), rel), g:const(0))
  local scaled = g:div_round(
    g:mul(deficit, g:const(mcfg.malfunction_slope_num)),
    g:const(mcfg.malfunction_slope_den)
  )
  local out = g:clamp(scaled, g:const(0), g:const(mcfg.malfunction_max_prob_bp))
  return {
    name = "combat_malfunction_prob_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = { thr },
  }
end

-- 曲线 13: 研发组织专注度份额 s_i -> 领域稳态天花板加成 (`rd_focus_ceiling_bonus_1d`)
-- 输入 x = focus_share_bp ∈ [0, 10000]（6 线平摊 ~1667 bp 封顶低阶，单点深耕 8000~10000 bp 冲顶 Gen.6）
function M.build_rd_focus_ceiling_bonus_1d()
  local rcfg = DATA.shipbuilding.shipbuilding_formulas.rd_specialization
  local g = EXPR.new()
  local s = g:clamp(g:input_x(), g:const(0), g:const(10000))
  local lin = g:mul_bp(s, g:const(rcfg.focus_linear_gain_bp))
  local quad = g:mul_bp(g:mul_bp(s, s), g:const(rcfg.focus_quad_gain_bp))
  local out = g:clamp(g:add(lin, quad), g:const(0), g:const(4000))
  return {
    name = "rd_focus_ceiling_bonus_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

function M.build_all()
  return {
    M.build_combat_heavy_armor_deflect_1d(),
    M.build_market_price_target_1d(),
    M.build_swarm_kinetic_autopsy_1d(),
    M.build_swarm_thermal_autopsy_1d(),
    M.build_swarm_missile_autopsy_1d(),
    M.build_swarm_incoming_mitigation_1d(),
    M.build_maint_convex_weight_mult_1d(),
    M.build_maint_perf_from_funding_1d(),
    M.build_reliability_upkeep_mult_1d(),
    M.build_duane_maturity_progress_1d(),
    M.build_combat_evasion_hit_1d(),
    M.build_combat_malfunction_prob_1d(),
    M.build_rd_focus_ceiling_bonus_1d(),
  }
end

-- 批量烘培离散矩阵（如日级 RFQ 投标与月结 PRM+ 共用的 5x8 非传递舰船克制收益矩阵，日级 0 Lua 调用！）
function M.build_matrices()
  local mat = DATA.ai.prm_and_pricing.prm_payoff_matrix
  local rows_order = {
    "spinal_kinetic_kiter",
    "honeycomb_pd_wall",
    "boarding_assault_carrier",
    "anti_swarm_thermal_sweeper",
    "armed_logistics_ark",
  }
  local cols_order = {
    "heavy_armor_pd",
    "hollow_megabay_capital",
    "thermal_sweeper",
    "missile_wolfpack",
    "boarding_assault",
    "bio_swarm",
    "peacetime_logistics",
    "spinal_kinetic",
  }
  local vals = {}
  local idx = 1
  for r = 1, 5 do
    local row_tbl = mat[rows_order[r]]
    for c = 1, 8 do
      vals[idx] = row_tbl[cols_order[c]] or 0
      idx = idx + 1
    end
  end
  return {
    {
      name = "prm_payoff_5x8",
      rows = 5,
      cols = 8,
      values = vals,
    },
  }
end

return M
