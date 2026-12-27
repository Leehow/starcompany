-- StarCompany V2 零日跳开销预烘焙规则与公式合成器 (`scripts/v2/formulas/baked_rules.lua`)
-- 在服务器启动与每次执行 `sc-cli lua-reload` 时，由瞬态确定性沙箱一次性运行 `M.build_baked_rules()`：
-- 把需要在每日多核热循环中高频查询的派生规则表、兵种/舰船/危机合成系数表预先按 Lua 公式算好并存入 `BakedLutBank.baked_rules`，
-- 既保证 100% 游戏逻辑与公式定义在 Lua 中，又保证日常推进 `DailyLuaCalls == 0`！

local M = {}

function M.build_baked_rules()
  local ws = DATA.shipbuilding.workshops_and_yards
  local sc = DATA.economy.space_city
  return {
    schema_rev = 1,
    ship_daily_supply = {
      food_per_1k_milli = sc.daily_ship_food_per_1k_persons_milli,
      cg_per_1k_milli = sc.daily_ship_cg_per_1k_persons_milli,
      prisoner_cg_weight_num = 1,
      prisoner_cg_weight_den = 4,
      underway_prop_mass_div = 2200,
      docked_prop_mass_div = 5500,
      prop_per_1k_persons_milli = 12,
      min_prop_milli = 5,
      spares_min_wear_bp = 250,
      spares_mass_wear_div = 18000000,
      spares_per_1k_persons_milli = 6,
      ordnance_firepower_div = 4,
      ordnance_per_1k_marines_milli = 250,
      ordnance_min_milli = 2000,
      ordnance_max_milli = 2500000,
      feedstock_per_ind_cell_scale_milli = 2400,
      feedstock_cargo_fallback_div = 20,
      feedstock_cargo_fallback_cap_milli = 10000,
    },
    workshop_modes = {
      flow_line_labor_mult_bp = ws.flow_line_labor_mult_bp,
      flow_line_material_mult_bp = ws.flow_line_material_mult_bp,
      oem_outsource_markup_bp = ws.oem_outsource_markup_bp,
      oem_proprietary_markup_bp = ws.oem_proprietary_markup_bp,
      oem_proprietary_labor_mult_bp = ws.oem_proprietary_labor_mult_bp,
      flexible_job_shop_markup_bp = ws.flexible_job_shop_markup_bp,
      flexible_job_shop_labor_mult_bp = ws.flexible_job_shop_labor_mult_bp,
    },
  }
end

return M
