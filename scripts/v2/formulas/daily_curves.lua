-- StarCompany V2 日级热路径低维公式定义 (`scripts/v2/formulas/daily_curves.lua`)
-- 契约 2 (`BakedFunction`): 启动/热重载时仅跨 FFI 调用 1 次，返回纯整数 `FormulaExprDag`，
-- 由 Rust 在原生循环中 `< 3ms` 批烘焙为 L2 驻留 `BakedLut1D`/`BakedLut2D`，日级循环 0 Lua 调用！

local M = {}

-- 曲线 1: 跨尺度重甲跳弹曲线 (`combat_heavy_armor_deflect_1d`)
-- 输入 x = armor_milli * 10000 // max(1, pen_milli) ∈ [0, 200000]
-- 当 x <= threshold_ratio_bp (30000 = 3.0x) 时全穿 (10000 bp)；
-- 当 x > threshold_ratio_bp 时按 threshold_ratio_bp * full_bp // x 衰减并钳制在 [floor_bp, full_bp]。
function M.build_combat_heavy_armor_deflect_1d()
  local spec = DATA.formulas.luts_1d.combat_heavy_armor_deflect_1d
  local p = spec.params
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
-- 输出相对基准价的纯整数目标倍率 bp ∈ [floor_bp, ceil_bp]。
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

function M.build_all()
  return {
    M.build_combat_heavy_armor_deflect_1d(),
    M.build_market_price_target_1d(),
  }
end

return M
