-- StarCompany V2 战神与五档精兵降维物理日级烘焙表 (`scripts/v2/formulas/baked_vanguard.lua`)
-- 仅在启动或热重载时执行一次，零日级 Lua 调用 (`DailyLuaCalls == 0`)。

local M = {}

function M.build_baked_rules()
  local vg = (DATA and DATA.combat and DATA.combat.vanguard_wargear) or {}
  local tp = vg.tier_physics or {}
  local td = (DATA and DATA.world and DATA.world.timed_operations) or {}
  local sv = td.iterative_survey or {}
  local pr = td.iterative_science_probe or {}
  local ov = td.naval_overhaul or {}
  local rf = td.ship_interior_refit or {}
  local fe = td.frontier_expansion or {}
  local dp = td.imperial_dispatches or {}
  local ir = td.institution_rollout or {}
  local pc = td.procurement_cancel or {}

  return {
    vanguard_daily = {
      pen_overmatch_max_bp = tp.pen_overmatch_max_bp or 16000,
      pen_overmatch_slope_bp = tp.pen_overmatch_slope_bp or 3500,
      glancing_min_bp = tp.glancing_min_bp or 200,
      shock_morale_max_penalty_bp = tp.shock_morale_max_penalty_bp or 4500,
      shock_morale_scale_bp = tp.shock_morale_scale_bp or 4000,
      fort_breach_max_reduction_bp = tp.fort_breach_max_reduction_bp or 7500,
      vanguard_embark_days = tp.vanguard_embark_days or 1,
      vanguard_shuttle_slot_weight = tp.vanguard_shuttle_slot_weight or 5,
      apex_max_per_polity = tp.apex_max_per_polity or 1,
      warriors_max_per_polity = tp.warriors_max_per_polity or 0,
      warrior_wound_recovery_days = tp.warrior_wound_recovery_days or 90,
      apex_wound_recovery_days = tp.apex_wound_recovery_days or 180,
      apex_reawaken_cooldown_days = tp.apex_reawaken_cooldown_days or 720,
      warrior_recruit_days = tp.warrior_recruit_days or 180,
      warrior_recruit_cost_cr = tp.warrior_recruit_cost_cr or 1800,
      warrior_marginal_cost_step_bp = tp.warrior_marginal_cost_step_bp or 2500,
      warrior_recruit_manpower_draft = tp.warrior_recruit_manpower_draft or 10000,
      warrior_monthly_upkeep_cr = tp.warrior_monthly_upkeep_cr or 45,
      apex_awaken_days = tp.apex_awaken_days or 360,
      apex_awaken_cost_cr = tp.apex_awaken_cost_cr or 4500,
      apex_monarch_self_cost_cr = tp.apex_monarch_self_cost_cr or 6500,
      apex_awaken_manpower_draft = tp.apex_awaken_manpower_draft or 25000,
      apex_monthly_upkeep_cr = tp.apex_monthly_upkeep_cr or 120,
      warrior_unlock_mortal_min_gen = tp.warrior_unlock_mortal_min_gen or 3,
      apex_unlock_mortal_min_gen = tp.apex_unlock_mortal_min_gen or 4,
      warrior_unlock_ascension_progress_bp = tp.warrior_unlock_ascension_progress_bp or 5000,
      unfunded_upkeep_readiness_decay_bp = tp.unfunded_upkeep_readiness_decay_bp or 1800,
      funded_upkeep_readiness_recover_bp = tp.funded_upkeep_readiness_recover_bp or 1200,
      min_unfunded_readiness_bp = tp.min_unfunded_readiness_bp or 3500,
      wargear_refit_base_days = tp.wargear_refit_base_days or 6,
      wargear_rd_base_days = tp.wargear_rd_base_days or 30,
      wargear_rd_cost_cr = tp.wargear_rd_cost_cr or 140,
      wargear_forge_base_days = tp.wargear_forge_base_days or 20,
    },
    timed_ops_daily = {
      unbuilt_refund_bp = td.unbuilt_refund_bp or 8500,
      survey_stage1_bp = sv.stage1_reveal_bp or 2500,
      survey_stage2_bp = sv.stage2_reveal_bp or 6000,
      survey_stage3_bp = sv.stage3_complete_bp or 10000,
      probe_base_days = pr.base_days or 18,
      probe_skunkworks_days = pr.skunkworks_days or 14,
      probe_checkpoints = pr.checkpoints or 3,
      probe_max_concurrent = pr.max_concurrent_probes_per_corp or 4,
      overhaul_base_days = ov.base_dock_days or 10,
      overhaul_days_per_size = ov.days_per_command_size or 4,
      overhaul_days_per_part = ov.days_per_replaced_part or 2,
      overhaul_min_days = ov.min_days or 6,
      overhaul_max_days = ov.max_days or 90,
      refit_base_days = rf.base_refit_days or 8,
      refit_days_per_block = rf.days_per_changed_block or 5,
      refit_min_days = rf.min_days or 5,
      refit_max_days = rf.max_days or 75,
      outpost_build_days = fe.outpost_build_days or 30,
      colony_min_transit_days = fe.colony_min_transit_days or 6,
      colony_conserved_migrants_pops = fe.colony_conserved_migrants_pops or 200,
      colony_min_source_remaining_pops = fe.colony_min_source_remaining_pops or 300,
      audit_on_site_days = dp.audit_on_site_days or 12,
      appoint_governor_on_site_days = dp.appoint_governor_on_site_days or 6,
      dismiss_governor_on_site_days = dp.dismiss_governor_on_site_days or 5,
      purge_governor_on_site_days = dp.purge_governor_on_site_days or 10,
      enfeoff_noble_on_site_days = dp.enfeoff_noble_on_site_days or 14,
      revoke_house_on_site_days = dp.revoke_house_on_site_days or 12,
      appease_house_on_site_days = dp.appease_house_on_site_days or 6,
      invest_planet_work_days = dp.invest_planet_work_days or 15,
      subsidize_firm_work_days = dp.subsidize_firm_work_days or 10,
      subsidize_corp_work_days = dp.subsidize_corp_work_days or 10,
      infiltrate_intel_on_site_days = dp.infiltrate_intel_on_site_days or 18,
      reverse_engineer_base_days = dp.reverse_engineer_base_days or 24,
      purge_rift_work_days = dp.purge_rift_work_days or 20,
      inst_rollout_base_days = ir.base_days or 18,
      inst_rollout_cancel_refund_bp = ir.cancel_refund_bp or 8000,
      proc_cancel_unstarted_refund_bp = pc.unstarted_lot_refund_bp or 9000,
    },
  }
end

return M
