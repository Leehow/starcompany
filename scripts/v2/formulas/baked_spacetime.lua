-- StarCompany V2 星际时空、光速、空间折越与亚空间通讯日级预烘焙规则 (`scripts/v2/formulas/baked_spacetime.lua`)
-- 仅在启动与 `sc-cli lua-reload` 时求值写入 `BakedLutBank.baked_rules.spacetime_daily`，确保 `DailyLuaCalls == 0`。

local M = {}

function M.build_baked_rules()
  local st = (DATA and DATA.physics and DATA.physics.spacetime) or {}
  local sc = st.spatial_scale or {}
  local fp = st.fold_propulsion or {}
  local ic = st.interstellar_comms or {}
  local il = st.intra_system_logistics or {}
  local gl = st.governance_latency_physics or {}
  local mc = fp.mass_class_mult_bp or {}
  local da = fp.default_ship_accel_milli or {}

  return {
    spacetime_daily = {
      scale_mly_per_1000_map_units = sc.scale_mly_per_1000_map_units or 3333,
      days_per_year = sc.days_per_year or 360,
      min_interstellar_mly = sc.min_interstellar_mly or 250,
      intra_system_comm_days = sc.intra_system_comm_days or 1,

      fold_cruise_milli_c_by_gen = fp.fold_cruise_milli_c_by_gen or { 95000, 145000, 225000, 350000, 540000, 840000 },
      fom_speed_anchor_bp = fp.fom_speed_anchor_bp or 10000,
      fom_speed_sensitivity_bp = fp.fom_speed_sensitivity_bp or 8000,
      fom_speed_min_mult_bp = fp.fom_speed_min_mult_bp or 8500,
      fom_speed_max_mult_bp = fp.fom_speed_max_mult_bp or 14500,
      in_system_burn_numerator_days_milli = fp.in_system_burn_numerator_days_milli or 9000,
      in_system_burn_min_days = fp.in_system_burn_min_days or 1,
      in_system_burn_max_days = fp.in_system_burn_max_days or 6,
      edge_min_transit_days = fp.edge_min_transit_days or 2,
      edge_max_transit_days = fp.edge_max_transit_days or 120,

      mass_mult_courier_bp = mc.courier or 6500,
      mass_mult_survey_bp = mc.survey or 9000,
      mass_mult_warship_bp = mc.warship or 10000,
      mass_mult_freighter_bp = mc.freighter or 11500,
      mass_mult_troop_transport_bp = mc.troop_transport or 12000,
      mass_mult_voyager_ark_bp = mc.voyager_ark or 14500,
      mass_mult_colony_ark_bp = mc.colony_ark or 15500,

      accel_courier_milli = da.courier or 8500,
      accel_survey_milli = da.survey or 4800,
      accel_warship_milli = da.warship or 4000,
      accel_freighter_milli = da.freighter or 2600,
      accel_troop_transport_milli = da.troop_transport or 3200,
      accel_voyager_ark_milli = da.voyager_ark or 2200,
      accel_colony_ark_milli = da.colony_ark or 1800,

      vacuum_light_milli_c = ic.vacuum_light_milli_c or 1000,
      direct_comm_milli_c_by_gen = ic.direct_comm_milli_c_by_gen or { 1000, 1000, 4500, 48000, 220000, 900000 },
      relay_comm_milli_c_by_gen = ic.relay_comm_milli_c_by_gen or { 240000, 520000, 1150000, 2500000, 5000000, 9500000 },
      relay_edge_min_days = ic.relay_edge_min_days or 1,
      relay_hop_handover_days = ic.relay_hop_handover_days or 0,
      astral_beacon_direct_bonus_milli_c = ic.astral_beacon_direct_bonus_milli_c or 180000,
      noosphere_direct_bonus_milli_c = ic.noosphere_direct_bonus_milli_c or 420000,
      silicon_relay_mult_bp = ic.silicon_relay_mult_bp or 13500,
      max_comm_delay_days = ic.max_comm_delay_days or 3600,

      shuttle_base_days = il.shuttle_base_days or 2,
      shuttle_min_days = il.shuttle_min_days or 1,
      shuttle_max_days = il.shuttle_max_days or 12,
      shuttle_persons_per_extra_day = il.shuttle_persons_per_extra_day or 25000,

      days_per_month = gl.days_per_month or 30,
      autocracy_processing_days = gl.autocracy_processing_days or 20,
      cabinet_processing_days = gl.cabinet_processing_days or 8,
      assembly_processing_days = gl.assembly_processing_days or 4,
      silicon_processing_days = gl.silicon_processing_days or 0,
      direct_rule_roundtrip_mult = gl.direct_rule_roundtrip_mult or 2,
      direct_rule_lag_max_months = gl.direct_rule_lag_max_months or 36,
      oversight_delay_ref_days = gl.oversight_delay_ref_days or 15,
      freight_cost_per_ly_cr = gl.freight_cost_per_ly_cr or 18,
    },
  }
end

return M
