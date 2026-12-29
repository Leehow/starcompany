-- StarCompany V2 社会科研五学科与九维制度工程预烘焙规则 (`scripts/v2/formulas/baked_society_institutions.lua`)
-- 启动与 `sc-cli lua-reload` 时一次性预烘焙进 `BakedLutBank.baked_rules["society_inst"]`，严守 `DailyLuaCalls == 0`。

local M = {}

function M.build_baked_rules()
  local cfg = DATA.society.institutional_engineering
  local rr = cfg.reliability_rules
  local cr = cfg.consortium_rules or {}
  return {
    society_inst = {
      scale_bp = rr.scale_bp or 10000,
      m_floor_bp = rr.m_floor_bp or 6800,
      m_ceil_bp = rr.m_ceil_bp or 9900,
      default_half_saturation_exposure = rr.default_half_saturation_exposure or 900,
      max_monthly_exposure_per_counterparty = rr.max_monthly_exposure_per_counterparty or 240,
      pilot_min_months = rr.pilot_min_months or 6,
      pilot_max_months = rr.pilot_max_months or 60,
      min_study_months = rr.min_study_months or 12,
      max_study_months = rr.max_study_months or 60,
      stratified_blocks_m = rr.stratified_blocks_m or 8,
      baseline_method_quality_bp = rr.baseline_method_quality_bp or 7600,
      max_method_quality_bp = rr.max_method_quality_bp or 9800,
      research_talent_min_eff_bp = rr.research_talent_min_eff_bp or 7000,
      research_talent_max_eff_bp = rr.research_talent_max_eff_bp or 15500,
      ore_unit_equity_bp_per_1000_milli = cr.ore_unit_equity_bp_per_1000_milli or 25,
      max_single_batch_equity_bp = cr.max_single_batch_equity_bp or 250,
      max_total_consortium_equity_bp_per_firm = cr.max_total_consortium_equity_bp_per_firm or 3500,
      freight_hop_cost_bp_per_hop = cr.freight_hop_cost_bp_per_hop or 650,
      freight_mcr_per_1000_milli_per_hop = cr.freight_mcr_per_1000_milli_per_hop or 180,
      max_freight_mcr_per_batch = cr.max_freight_mcr_per_batch or 6000,
      min_treasury_reserve_cr = cr.min_treasury_reserve_cr or 200,
      min_delivery_milli_per_fief = cr.min_delivery_milli_per_fief or 1000,
      max_delivery_milli_per_fief = cr.max_delivery_milli_per_fief or 12000,
    },
  }
end

return M
