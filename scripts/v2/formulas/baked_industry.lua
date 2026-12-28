-- StarCompany V2 工业、物流与海军推销日常热路径预烘焙系数表 (`scripts/v2/formulas/baked_industry.lua`)
-- 在加载与 `sc-cli lua-reload` 时由瞬态沙箱一次性计算，合并入 `BakedLutBank.baked_rules`，
-- 保证日常推进 `DailyLuaCalls == 0` 且 100% 响应热重载！

local M = {}

function M.build_baked_rules()
  local ws = DATA.shipbuilding.workshops_and_yards
  local wf = ws.workforce_staffing
  local ss = ws.staging_and_salvage
  local cr = ws.cash_reserves
  local mq = ws.maturity_and_quote
  local lg = DATA.shipbuilding.logistics_and_overhaul
  local pa = DATA.shipbuilding.pitch_and_admiralty
  local sf = DATA.shipbuilding.shipbuilding_formulas
  local cat3 = DATA.shipbuilding.modules_3d_catalog
  local ps = cat3.physics_synthesis_3d

  -- Pre-bake 3D exposed-face shield pool per (chassis, skin_id) (`multideck_eval.lua:301-302`)
  local deck_face_shield_pool_milli = {}
  for ch, topo in spairs(DATA.shipbuilding.hull_topologies.chassis) do
    local ch2 = DATA.shipbuilding.macro_blocks_and_presets.chassis_2d[ch]
    local sb = cat3.scale_breakthroughs_3d[ch]
    if ch2 ~= nil and sb ~= nil then
      local scale_div_bp = math.max(1, topo.deck_scale_divisor_bp or 10000)
      local mass_scale = ch2.mass_scale or 10000
      local fusion_gain_bp = topo.fusion_scale_bp or sb.fusion_gain_bp or 10000
      local by_skin = {}
      for skin_id, skin in spairs(cat3.surface_mounts) do
        local face_shield = CTX.mul_div_round(
          (skin.base_shield_points or 0) * fusion_gain_bp,
          mass_scale,
          scale_div_bp
        )
        by_skin[skin_id] = face_shield * (ps.shield_face_mult or 1)
      end
      deck_face_shield_pool_milli[ch] = by_skin
    end
  end

  -- Pre-bake series maturity profiles (`workshops_and_quotes.lua::compute_blueprint_maturity_profile`)
  local max_steps = math.max(0, mq.max_series_steps or 10)
  local mat_small = {}
  local mat_large = {}
  local min_small_labor_bp = 10000 - ws.small_series_max_discount_bp
  for n = 0, max_steps do
    local mat_bp = math.min(10000, n * mq.maturity_step_bp)
    local rel_bonus = (mat_bp * ws.small_series_reliability_bonus_bp) // 10000
    local small_labor = math.max(min_small_labor_bp, 10000 - n * ws.small_series_step_discount_bp)
    mat_small[n + 1] = {
      maturity_bp = mat_bp,
      labor_mult_bp = small_labor,
      reliability_bonus_bp = rel_bonus,
    }
    mat_large[n + 1] = {
      maturity_bp = mat_bp,
      labor_mult_bp = 10000,
      reliability_bonus_bp = rel_bonus,
    }
  end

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
      deck_face_shield_pool_milli = deck_face_shield_pool_milli,
      maturity_profiles = {
        prototype_labor_mult_bp = ws.prototype_labor_mult_bp,
        small = mat_small,
        large = mat_large,
      },
      quote_terms = {
        max_series_steps = mq.max_series_steps,
        small_series_surcharge_step_bp = mq.small_series_surcharge_step_bp,
        component_min_ref_value_cr = mq.component_min_ref_value_cr,
        min_component_shop_labor_hours = mq.min_component_shop_labor_hours,
        flexible_job_shop_markup_bp = ws.flexible_job_shop_markup_bp,
        flexible_job_shop_labor_mult_bp = ws.flexible_job_shop_labor_mult_bp,
        flow_line_labor_mult_bp = ws.flow_line_labor_mult_bp,
        flow_line_material_mult_bp = ws.flow_line_material_mult_bp,
        oem_outsource_markup_bp = ws.oem_outsource_markup_bp,
        oem_proprietary_markup_bp = ws.oem_proprietary_markup_bp,
        oem_proprietary_labor_mult_bp = ws.oem_proprietary_labor_mult_bp,
        fallback_workshop_daily_labor = ws.fallback_workshop_daily_labor,
        process_match_min_hits = mq.process_match_min_hits,
        process_match_labor_mult_bp = ws.process_match_labor_mult_bp,
        quick_jig_labor_mult_bp = ws.quick_jig_labor_mult_bp,
        defense_prime_labor_mult_bp = ws.defense_prime_labor_mult_bp,
        time_scale_min_bp = mq.time_scale_min_bp,
        time_scale_max_bp = mq.time_scale_max_bp,
        min_scaled_bp_labor_hours = mq.min_scaled_bp_labor_hours,
        max_labor_saved_divisor = mq.max_labor_saved_divisor,
        min_effective_labor_hours = mq.min_effective_labor_hours,
        min_assembly_days = mq.min_assembly_days,
      },
      staging_deadline = {
        default_staging_months = ss.default_staging_months,
        tight_staging_min_months = ss.tight_staging_min_months,
        tight_staging_extra_days = ss.tight_staging_extra_days,
      },
    },
    logistics_daily = {
      freighter_min_cargo_cap_milli = lg.convoys.freighter_min_cargo_cap_milli,
      free_trader_cargo_mult_bp = lg.convoys.free_trader_cargo_mult_bp,
      min_freighter_transit_days = lg.convoys.min_freighter_transit_days,
      min_shipping_cost_per_hop_milli = lg.convoys.min_shipping_cost_per_hop_milli,
      free_trader_fee_mult_bp = lg.convoys.free_trader_fee_mult_bp,
      min_charter_freight_fee_milli = lg.convoys.min_charter_freight_fee_milli,
      charter_reserve_days_per_hop = lg.convoys.charter_reserve_days_per_hop,
      charter_transit_days_per_hop = lg.convoys.charter_transit_days_per_hop,
      min_charter_transit_days = lg.convoys.min_charter_transit_days,
      auto_haul_period_days = lg.convoys.auto_haul_period_days,
      auto_haul_phase_day = lg.convoys.auto_haul_phase_day,
      auto_haul_min_stock_milli = lg.convoys.auto_haul_min_stock_cr * 1000,
      auto_haul_max_batches_per_tick = lg.convoys.auto_haul_max_batches_per_tick,
      auto_haul_charter_min_cash_milli = lg.convoys.auto_haul_charter_min_cash_cr * 1000,
      min_ship_rig_yield_bp = lg.mining.min_ship_rig_yield_bp,
      max_concession_ship_bonus_bp = lg.mining.max_concession_ship_bonus_bp,
      maintenance_settlement = lg.maintenance_settlement,
      colony_ship_buyout = lg.colony_ship_buyout,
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
      capability_score_weights = pa.capability_score_weights,
      sustainability = pa.sustainability,
      pitch_policy = DATA.economy.peacetime_and_pitch.pitch,
      coupling_and_uncertainty = pa.coupling_and_uncertainty,
      schedule_and_pricing = pa.schedule_and_pricing,
      admiralty_eval = pa.admiralty_eval,
      escrow_and_sea_trial = pa.escrow_and_sea_trial,
      modernization_and_follow_on = pa.modernization_and_follow_on,
      rectification_and_liquidation = pa.rectification_and_liquidation,
      testbed_and_ai = pa.testbed_and_ai,
      targeted_revisions = sf.targeted_revisions,
      component_diff_refit = sf.component_diff_refit,
      bare_hull_outfitting = sf.bare_hull_outfitting,
      sea_trial_calibration = sf.sea_trial_calibration,
    },
  }
end

return M
