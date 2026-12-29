-- StarCompany V2 宏观经济、企业市场与太空舰城预烘焙 1D 公式曲线 (`scripts/v2/formulas/curves_economy.lua`)
-- 启动与 `sc-cli lua-reload` 时在瞬态沙箱中构建纯整数 `FormulaExprDag`，由 Rust 批量烘焙为 `BakedLut1D`（日级与并行分片 0 Lua 调用）。

local M = {}

-- 曲线 1: Wright's Law 干中学累积产量加成 (`econ_wright_learning_vol_1d`)
-- 输入 x = cum_output * 10000 // half_vol ∈ [0, 100000]，输出 vol_bp ∈ [0, 3500]
function M.build_econ_wright_learning_vol_1d()
  local lv = DATA.economy.macro_and_sectors.learning_and_valuation
  local max_v = lv.max_vol_bonus_bp
  local g = EXPR.new()
  local x = g:max(g:input_x(), g:const(0))
  local num = g:mul(g:const(max_v), x)
  local den = g:add(x, g:const(10000))
  local raw = g:div_round(num, den)
  local out = g:clamp(raw, g:const(0), g:const(max_v))
  return {
    name = "econ_wright_learning_vol_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 2: 国内竞争市场相对送达价三次方反比需求权重 (`econ_rel_price_demand_weight_1d`)
-- 输入 x = rel_bp = delivered_price * 10000 // min_delivered_price ∈ [10000, 35000]
-- 输出 w_bp = 10000 * (10000^3) // (x^3) ∈ [233, 10000]（严格正值，无阶梯跳变）
function M.build_econ_rel_price_demand_weight_1d()
  local spec = DATA.formulas.luts_economy.luts_1d.econ_rel_price_demand_weight_1d
  local unit_w = spec.params.unit_weight_bp
  local g = EXPR.new()
  local x = g:clamp(g:input_x(), g:const(spec.x_min), g:const(spec.x_max))
  local x2 = g:mul(x, x)
  local x3 = g:mul(x2, x)
  local num = g:const(unit_w * 1000000000000)
  local raw = g:div_round(num, x3)
  local out = g:clamp(raw, g:const(spec.y_min), g:const(spec.y_max))
  return {
    name = "econ_rel_price_demand_weight_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 3: 企业资本存量饱和度因子 (`econ_capital_saturation_1d`)
-- 输入 x = K * 10000 // H_K ∈ [0, 80000]，输出 cap_factor_bp = 20000 * x // (x + 10000) ∈ [0, 20000]
function M.build_econ_capital_saturation_1d()
  local pp = DATA.economy.macro_and_sectors.production_and_pricing
  local asym = pp.cap_sat_max_bp
  local g = EXPR.new()
  local x = g:max(g:input_x(), g:const(0))
  local num = g:mul(g:const(asym), x)
  local den = g:add(x, g:const(10000))
  local raw = g:div_round(num, den)
  local out = g:clamp(raw, g:const(0), g:const(asym))
  return {
    name = "econ_capital_saturation_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 4: 行星可枯竭自然储量 Michaelis-Menten 衰减系数 (`econ_mm_depletion_1d`)
-- 输入 x = rem * 10000 // recoverable ∈ [0, 10000]，输出 flow_mult_bp = 10000 * x // (x + 10000 // mm_div)
function M.build_econ_mm_depletion_1d()
  local pp = DATA.economy.macro_and_sectors.production_and_pricing
  local half_bp = 10000 // pp.mm_half_reserve_div
  local g = EXPR.new()
  local x = g:clamp(g:input_x(), g:const(0), g:const(10000))
  local num = g:mul(g:const(10000), x)
  local den = g:add(x, g:const(half_bp))
  local raw = g:div_round(num, den)
  local out = g:clamp(raw, g:const(0), g:const(10000))
  return {
    name = "econ_mm_depletion_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 5: 行星劳动力市场内生目标薪资曲线 (`econ_endogenous_wage_target_1d`)
-- 输入 x = rho_bp ∈ [4000, 22000]，输出 w_target_milli ∈ [4500, 16000]
function M.build_econ_endogenous_wage_target_1d()
  local pp = DATA.economy.macro_and_sectors.production_and_pricing
  local g = EXPR.new()
  local rho = g:clamp(g:input_x(), g:const(pp.wage_rho_min_bp), g:const(pp.wage_rho_max_bp))
  local slope_term = g:mul_bp(rho, g:const(pp.wage_curve_slope_bp))
  local mult_bp = g:add(g:const(pp.wage_curve_intercept_bp), slope_term)
  local raw = g:mul_bp(g:const(pp.wage_base_milli), mult_bp)
  local out = g:clamp(raw, g:const(pp.wage_min_milli), g:const(pp.wage_max_milli))
  return {
    name = "econ_endogenous_wage_target_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 6: 太空舰城免税商业天街租税弹性曲线 (`econ_promenade_rent_elasticity_1d`)
-- 输入 x = rent_bp ∈ [0, 5000]，输出 elasticity_bp = clamp(11200 - x // 3, 5500, 11200)
function M.build_econ_promenade_rent_elasticity_1d()
  local prom = DATA.economy.space_city.promenade
  local g = EXPR.new()
  local x = g:clamp(g:input_x(), g:const(0), g:const(DATA.economy.space_city.max_promenade_rent_bp))
  local drop = g:div_round(x, g:const(prom.rent_elasticity_div))
  local raw = g:sub(g:const(prom.rent_elasticity_base_bp), drop)
  local out = g:clamp(raw, g:const(prom.rent_elasticity_min_bp), g:const(prom.rent_elasticity_max_bp))
  return {
    name = "econ_promenade_rent_elasticity_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

-- 曲线 7: 行星工厂物理机械资本 K 自动化增产饱和曲线 (`econ_machinery_k_automation_1d`)
-- 输入 x = mach_k_raw * 10000 // max(1, half_mach) ∈ [0, 80000]，输出 bonus_bp = max_bonus * x // (x + 10000)
function M.build_econ_machinery_k_automation_1d()
  local pp = DATA.economy.macro_and_sectors.production_and_pricing
  local max_bonus = pp.machinery_k_automation_max_bonus_bp or 1500
  local spec = DATA.formulas.luts_economy.luts_1d.econ_machinery_k_automation_1d
  local half_ratio = (spec and spec.params and spec.params.half_ratio_bp) or 10000
  local g = EXPR.new()
  local x = g:max(g:input_x(), g:const(0))
  local num = g:mul(g:const(max_bonus), x)
  local den = g:add(x, g:const(half_ratio))
  local raw = g:div_round(num, den)
  local out = g:clamp(raw, g:const(0), g:const(max_bonus))
  return {
    name = "econ_machinery_k_automation_1d",
    root = out,
    nodes = g:finish(),
    breakpoints = {},
  }
end

function M.build_all()
  return {
    M.build_econ_wright_learning_vol_1d(),
    M.build_econ_rel_price_demand_weight_1d(),
    M.build_econ_capital_saturation_1d(),
    M.build_econ_mm_depletion_1d(),
    M.build_econ_endogenous_wage_target_1d(),
    M.build_econ_promenade_rent_elasticity_1d(),
    M.build_econ_machinery_k_automation_1d(),
  }
end

return M
