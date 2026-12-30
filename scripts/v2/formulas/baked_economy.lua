-- StarCompany V2 经济、企业市场与太空舰城预烘焙派生规则合成器 (`scripts/v2/formulas/baked_economy.lua`)
-- 启动与 `sc-cli lua-reload` 时在瞬态沙箱中一次性求值，供日级循环与多核并行分片零开销读取（`DailyLuaCalls == 0`）。

local M = {}

function M.build_baked_rules()
  local ms = DATA.economy.macro_and_sectors
  local sc = DATA.economy.space_city
  local prm = DATA.ai.prm_and_pricing
  local fcs = DATA.economy.finance_contracts_supply
  local bk = fcs.banking
  local sf = DATA.physics.subtypes_and_fitting
  local wy = DATA.shipbuilding.workshops_and_yards
  local nav = DATA.combat.naval_and_regional

  -- 1. 合成商品目录、默认基准价与消费税白名单
  local commodity_base_prices = {}
  local contract_default_prices = {}
  local commodity_to_sector = {}
  local consumption_tax_goods = {}
  local ctax_idx = 1
  for i = 1, #ms.commodity_order do
    local res = ms.commodity_order[i]
    local meta = ms.commodities[res]
    local bp = prm.default_base_prices_milli[res] or prm.default_base_prices_milli.fallback or 2500
    commodity_base_prices[res] = bp
    contract_default_prices[res] = fcs.default_market_prices_milli[res] or bp
    if meta ~= nil then
      commodity_to_sector[res] = meta.sector
      if meta.consumption_tax_allowed == true then
        consumption_tax_goods[ctax_idx] = res
        ctax_idx = ctax_idx + 1
      end
    end
  end
  contract_default_prices.fallback = fcs.default_market_prices_milli.fallback or 3000

  local yard_opex_by_scale = {}
  for scale_key, scale_spec in spairs(wy.yard_scale_specs) do
    yard_opex_by_scale[scale_key] = scale_spec.monthly_opex_per_berth_cr
  end

  -- 2. 合成 8 大行业连续生产配方与 Wright's Law 半饱和产量常数
  local lv = ms.learning_and_valuation
  local derived_sectors = {}
  for sec_key, sec_def in spairs(ms.sectors) do
    local sum_out = 0
    local primary_out = "minerals"
    for i = 1, #sec_def.outputs_per_scale do
      local row = sec_def.outputs_per_scale[i]
      if i == 1 then
        primary_out = row.resource
      end
      sum_out = sum_out + row.qty
    end
    local half_vol = sum_out * lv.ref_steady_scale * lv.ref_steady_months * 1000
    if half_vol < lv.min_half_vol_milli then
      half_vol = lv.min_half_vol_milli
    end
    derived_sectors[sec_key] = {
      jobs_per_scale = sec_def.jobs_per_scale,
      half_cap_per_scale = sec_def.half_cap_per_scale,
      sum_outputs_per_scale = sum_out,
      primary_output = primary_out,
      wright_half_vol_milli = half_vol,
      inputs_per_scale = sec_def.inputs_per_scale,
      outputs_per_scale = sec_def.outputs_per_scale,
      capex_materials_per_100cr = sec_def.capex_materials_per_100cr,
    }
  end

  -- 3. 合成太空舰城日级与星港保底预计算常数
  local prot_days = sc.planet_subsistence_protection_days
  local food_30d_per_1k_units_milli = sc.daily_planet_food_subsistence_per_1k_persons_milli * prot_days
  local cg_30d_per_1k_units_milli = sc.daily_planet_cg_subsistence_per_1k_persons_milli * prot_days

  local nt = DATA.physics.noise_tiers
  local noise_sigmas = {
    (nt and (nt[0] or nt["0"])) or 60,
    (nt and (nt[1] or nt["1"])) or 160,
    (nt and (nt[2] or nt["2"])) or 340,
    (nt and (nt[3] or nt["3"])) or 520,
  }

  return {
    vic3_daily = {
      commodity_order = ms.commodity_order,
      commodity_base_prices_milli = commodity_base_prices,
      consumption_tax_goods = consumption_tax_goods,
      smuggling_postures = ms.smuggling_postures,
      shipping_and_tariffs = ms.shipping_and_tariffs,
      planet_mood = ms.planet_mood,
      state_extraction = ms.state_extraction,
      corp_fixed_opex = ms.corp_monthly_filing,
      yard_scale_monthly_opex_per_berth_cr = yard_opex_by_scale,
    },
    contracts_daily = {
      default_market_prices_milli = contract_default_prices,
      npc_anchor_common = fcs.npc_anchor_common,
      npc_anchor_hulls = fcs.npc_anchor_hulls,
      rfq_and_requisition = fcs.rfq_and_requisition,
      rolling_milestone = fcs.rolling_milestone,
      buyers = fcs.buyers,
      public_finance = fcs.public_finance,
      defense_credit = {
        defense_revenue_haircut_bp = bk.defense_revenue_haircut_bp,
        defense_fiscal_months_bp = bk.defense_fiscal_months_bp,
        defense_equity_cap_bp = bk.defense_equity_cap_bp,
        defense_loan_days = bk.defense_loan_days,
      },
      hop_delta_v_cost_milli = nav.movement_and_logistics.hop_delta_v_cost_milli,
    },
    science_daily = {
      noise_sigma_by_tier = noise_sigmas,
      law_and_spec_curves = sf.law_and_spec_curves,
      processes = sf.processes,
      subtypes = sf.subtypes,
      fom_formulas = sf.fom_formulas,
      lab_and_royalties = sf.lab_and_royalties,
      material_grades = sf.material_grades,
      fees_and_gates = sf.fees_and_gates,
    },
    market_tables = {
      commodity_to_sector = commodity_to_sector,
      sectors = derived_sectors,
      firm_valuation = {
        book_capital_bp = lv.valuation_book_capital_bp,
        profit_months_mult = lv.valuation_profit_months_mult,
        min_valuation_milli = lv.min_valuation_milli,
      },
      learning_and_valuation = ms.learning_and_valuation,
      production_and_pricing = ms.production_and_pricing,
      domestic_clearing = ms.domestic_clearing,
      dividends_and_capex = ms.dividends_and_capex,
      ma_and_antitrust = ms.ma_and_antitrust,
      planet_construction_and_demographics = ms.planet_construction_and_demographics,
    },
    space_city_daily = {
      daily_ship_food_per_1k_persons_milli = sc.daily_ship_food_per_1k_persons_milli,
      daily_ship_cg_per_1k_persons_milli = sc.daily_ship_cg_per_1k_persons_milli,
      food_subsistence_window_per_1k_units_milli = food_30d_per_1k_units_milli,
      cg_subsistence_window_per_1k_units_milli = cg_30d_per_1k_units_milli,
      planet_subsistence_protection_days = prot_days,
      starport_base_daily_cap_milli = sc.starport_base_daily_cap_milli,
      starport_per_city_ind_district_milli = sc.starport_per_city_ind_district_milli,
      starport_orbital_hub_bonus_per_lv_milli = sc.starport_orbital_hub_bonus_per_lv_milli,
      default_promenade_rent_bp = sc.default_promenade_rent_bp,
      max_promenade_rent_bp = sc.max_promenade_rent_bp,
      commissioning_supply_days = sc.commissioning_supply_days,
      default_morale_bp = sc.default_morale_bp,
      resupply_target_days = sc.resupply_target_days,
      city_tier_person_thresholds = sc.city_tier_person_thresholds,
      daily_supply = sc.daily_supply,
      port_dues = sc.port_dues,
      resupply = sc.resupply,
      readiness_and_consumption = sc.readiness_and_consumption,
      promenade = sc.promenade,
      onboard_factories = sc.onboard_factories,
      component_workshop = sc.component_workshop,
    },
  }
end

return M
