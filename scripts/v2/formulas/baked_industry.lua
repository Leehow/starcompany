-- StarCompany V2 工业、物流与海军推销日常热路径预烘焙系数表 (`scripts/v2/formulas/baked_industry.lua`)
-- 在加载与 `sc-cli lua-reload` 时由瞬态沙箱一次性计算，合并入 `BakedLutBank.baked_rules`，
-- 保证日常推进 `DailyLuaCalls == 0` 且 100% 响应热重载！

local M = {}

function M.build_baked_rules()
  local ws = DATA.shipbuilding.workshops_and_yards
  local wf = ws.workforce_staffing
  local ss = ws.staging_and_salvage
  local cr = ws.cash_reserves
  local lg = DATA.shipbuilding.logistics_and_overhaul
  local pa = DATA.shipbuilding.pitch_and_admiralty
  local sf = DATA.shipbuilding.shipbuilding_formulas

  return {
    industry_daily = {
      retool_flow_line_cost_cr = ws.retool_flow_line_cost_cr,
      retool_flow_line_days = ws.retool_flow_line_days,
      workshop_level_labor_step_bp = ws.workshop_level_labor_step_bp,
      overtime_shift_labor_mult_bp = ws.overtime_shift_labor_mult_bp,
      vertical_titan_workshop_mult_bp = ws.vertical_titan_workshop_mult_bp,
      weld_qa_workshop_mult_bp = ws.weld_qa_workshop_mult_bp,
      cryo_reclaim_workshop_mult_bp = ws.cryo_reclaim_workshop_mult_bp,
      quick_jig_yard_daily_mult_bp = ws.quick_jig_yard_daily_mult_bp,
      min_workshop_base_daily_labor = ws.min_workshop_base_daily_labor,
      min_workshop_effective_daily_labor = ws.min_workshop_effective_daily_labor,
      min_yard_base_daily_labor = ws.min_yard_base_daily_labor,
      min_yard_effective_daily_labor = ws.min_yard_effective_daily_labor,
      legacy_staff_per_bay = wf.legacy_staff_per_bay,
      oem_workshop_staff = wf.oem_workshop_staff,
      flexible_base_staff = wf.flexible_base_staff,
      flexible_per_extra_level_staff = wf.flexible_per_extra_level_staff,
      flow_line_base_staff = wf.flow_line_base_staff,
      flow_line_per_extra_level_staff = wf.flow_line_per_extra_level_staff,
      min_total_corp_staff = wf.min_total_corp_staff,
      planet_survival_floor_bp = wf.planet_survival_floor_bp,
      layup_trigger_days = ws.layup_trigger_days,
      layup_foreclosure_days = ws.layup_foreclosure_days,
      private_cancel_salvage_bp = ss.private_cancel_salvage_bp,
      default_forfeit_salvage_bp = ss.default_forfeit_salvage_bp,
      contract_overdue_grace_days = ss.contract_overdue_grace_days,
      completed_ship_reliability_cap_bp = ss.completed_ship_reliability_cap_bp,
      deck_init_default_integrity_bp = ss.deck_init_default_integrity_bp,
      house_private_fleet_retreat_bp = ss.house_private_fleet_retreat_bp,
      house_civilian_ship_infra_bonus_bp = ss.house_civilian_ship_infra_bonus_bp,
      house_civilian_ship_infra_cap_bp = ss.house_civilian_ship_infra_cap_bp,
      stage_pct_phase1_max = ss.stage_pct_phase1_max,
      stage_pct_phase2_max = ss.stage_pct_phase2_max,
      legacy_progress_milestone_pct = ss.legacy_progress_milestone_pct,
      free_cash_fixed_opex_months = cr.free_cash_fixed_opex_months,
      committed_cash_fixed_opex_months = cr.committed_cash_fixed_opex_months,
      include_wages_payable = cr.include_wages_payable,
      include_science_budgets = cr.include_science_budgets,
    },
    logistics_daily = {
      charter_transit_days_per_hop = lg.convoys.charter_transit_days_per_hop,
      auto_haul_period_days = lg.convoys.auto_haul_period_days,
      auto_haul_phase_day = lg.convoys.auto_haul_phase_day,
      auto_haul_min_stock_milli = lg.convoys.auto_haul_min_stock_cr * 1000,
      auto_haul_max_batches_per_tick = lg.convoys.auto_haul_max_batches_per_tick,
      auto_haul_charter_min_cash_milli = lg.convoys.auto_haul_charter_min_cash_cr * 1000,
      min_ship_rig_yield_bp = lg.mining.min_ship_rig_yield_bp,
      max_concession_ship_bonus_bp = lg.mining.max_concession_ship_bonus_bp,
    },
    pitch_daily = {
      proto_advance_tranche_bp = pa.escrow_and_sea_trial.proto_advance_tranche_bp,
      proto_progress_release_pct = pa.escrow_and_sea_trial.proto_progress_release_pct,
      min_daily_refit_rate = pa.modernization_and_follow_on.min_daily_refit_rate,
      fallback_daily_refit_rate = pa.modernization_and_follow_on.fallback_daily_refit_rate,
      undock_fleet_retreat_bp = pa.modernization_and_follow_on.undock_fleet_retreat_bp,
      hull_rel_min_bp = lg.maintenance_settlement.hull_rel_min_bp,
      hull_rel_max_bp = lg.maintenance_settlement.hull_rel_max_bp,
      lead_ship_test_wiring_mass_pct = sf.bare_hull_outfitting.lead_ship_test_wiring_mass_pct,
      ai_daily_counter_floor_markup_bp = pa.testbed_and_ai.ai_daily_counter_floor_markup_bp,
      ai_daily_counter_min_floor_milli = pa.testbed_and_ai.ai_daily_counter_min_floor_cr * 1000,
      ai_daily_counter_accept_ask_share_bp = pa.testbed_and_ai.ai_daily_counter_accept_ask_share_bp,
    },
  }
end

return M
