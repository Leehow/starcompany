-- StarCompany V2 三维多甲板舰船物理合成、规模突破、电力散热优先级降载、重力舒适带、造价定名与修复顾问脚本
-- (`scripts/v2/shipbuilding/multideck_eval.lua`)
-- 全部数值从 `DATA.shipbuilding.modules_3d_catalog` 与 `DATA.shipbuilding.hull_topologies` 读取，
-- 纯整数确定性 Lua 5.4 运算（零浮点数、零 `/`、零 `^`、零可变上值）。

local M = {}
local H = {}

function H.gear_rank(g)
  if g == "full100" or g == "full_100" then
    return 1
  elseif g == "high75" or g == "high_75" then
    return 2
  elseif g == "half50" or g == "half_50" then
    return 3
  elseif g == "low25" or g == "low_25" then
    return 4
  else
    return 5
  end
end

function H.rank_to_gear(r)
  if r <= 1 then
    return "full100"
  elseif r == 2 then
    return "high75"
  elseif r == 3 then
    return "half50"
  elseif r == 4 then
    return "low25"
  else
    return "offline0"
  end
end

function H.gear_duty_bp(g, net_cfg)
  local d = net_cfg.gear_duty_bp
  local r = H.gear_rank(g)
  if r == 1 then
    return d.full_100
  elseif r == 2 then
    return d.high_75
  elseif r == 3 then
    return d.half_50
  elseif r == 4 then
    return d.low_25
  else
    return d.offline_0
  end
end

function H.select_gear_with_hysteresis(ratio_bp, prev_gear, net_cfg)
  local down = net_cfg.gear_step_down_bp
  local up = net_cfg.gear_step_up_bp
  local target_rank = 5
  if ratio_bp >= down.full_100 then
    target_rank = 1
  elseif ratio_bp >= down.high_75 then
    target_rank = 2
  elseif ratio_bp >= down.half_50 then
    target_rank = 3
  elseif ratio_bp >= down.low_25 then
    target_rank = 4
  end

  local prev_rank = H.gear_rank(prev_gear)
  if target_rank > prev_rank then
    return H.rank_to_gear(target_rank)
  elseif target_rank < prev_rank then
    local needed = 0
    if target_rank == 1 then
      needed = up.full_100
    elseif target_rank == 2 then
      needed = up.high_75
    elseif target_rank == 3 then
      needed = up.half_50
    elseif target_rank == 4 then
      needed = up.low_25
    end
    if ratio_bp >= needed then
      return H.rank_to_gear(target_rank)
    end
  end
  return H.rank_to_gear(prev_rank)
end

-- 1. 连通分量级自举优先与五级负载削减求解 (`evaluate_network_shedding`)
function M.evaluate_network_shedding(ctx)
  local net_cfg = DATA.shipbuilding.modules_3d_catalog.networks_3d
  local comps = ctx.components or {}

  local total_power_supply = 0
  local total_power_demand = 0
  local total_essential_power_demand = 0
  local total_cooling_cap = 0
  local total_heat_load = 0
  local shield_funded_total = 0
  local shield_demand_total = 0
  local weapon_power_funded = 0
  local weapon_power_demand = 0
  local weapon_cool_funded = 0
  local weapon_heat_demand = 0

  for i = 1, #comps do
    local c = comps[i]
    local bootstrap_need = (c.reactor_aux or 0) + (c.cool_pump_power or 0)
    local gen = c.power_gen or 0
    local cool = c.cool_cap or 0
    if gen < bootstrap_need then
      local ratio = 10000
      if bootstrap_need > 0 then
        ratio = CTX.clamp(CTX.mul_div_round(gen, 10000, bootstrap_need), 0, 10000)
      end
      cool = CTX.mul_bp(cool, ratio)
      gen = CTX.mul_bp(gen, ratio)
    end

    local rem_pow = math.max(gen - bootstrap_need, 0)
    local life_p = c.life_bridge_pow or 0
    local prop_p = c.min_prop_pow or 0
    local sh_p = c.shield_pow or 0
    local ws_p = c.workshop_pow or 0
    local wp_p = c.weapon_pow or 0
    local hb = c.heat_base or 0
    local hw = c.heat_weapons or 0

    rem_pow = math.max(rem_pow - life_p, 0)
    rem_pow = math.max(rem_pow - prop_p, 0)
    local sh_give = math.min(rem_pow, sh_p)
    rem_pow = rem_pow - sh_give
    shield_funded_total = shield_funded_total + sh_give
    shield_demand_total = shield_demand_total + sh_p

    local ws_give = math.min(rem_pow, ws_p)
    rem_pow = rem_pow - ws_give

    local wp_give = math.min(rem_pow, wp_p)
    weapon_power_funded = weapon_power_funded + wp_give
    weapon_power_demand = weapon_power_demand + wp_p

    local rem_cool = math.max(cool - hb, 0)
    local wc_give = math.min(rem_cool, hw)
    weapon_cool_funded = weapon_cool_funded + wc_give
    weapon_heat_demand = weapon_heat_demand + hw

    total_power_supply = total_power_supply + gen
    local ess = bootstrap_need + life_p + prop_p
    total_essential_power_demand = total_essential_power_demand + ess
    total_power_demand = total_power_demand + ess + sh_p + ws_p + wp_p
    total_cooling_cap = total_cooling_cap + cool
    total_heat_load = total_heat_load + hb + hw
  end

  local power_available_bp = 10000
  if total_power_demand > 0 then
    power_available_bp = CTX.clamp(CTX.mul_div_round(total_power_supply, 10000, total_power_demand), 0, 10000)
  end
  local cooling_available_bp = 10000
  if total_heat_load > 0 then
    cooling_available_bp = CTX.clamp(CTX.mul_div_round(total_cooling_cap, 10000, total_heat_load), 0, 10000)
  end

  local wp_pow_ratio = 10000
  if weapon_power_demand > 0 then
    wp_pow_ratio = CTX.mul_div_round(weapon_power_funded, 10000, weapon_power_demand)
  end
  local wp_cool_ratio = 10000
  if weapon_heat_demand > 0 then
    wp_cool_ratio = CTX.mul_div_round(weapon_cool_funded, 10000, weapon_heat_demand)
  end
  local joint_wp_ratio = math.min(wp_pow_ratio, wp_cool_ratio)
  local weapon_gear = H.select_gear_with_hysteresis(joint_wp_ratio, ctx.prev_weapon_gear or "full100", net_cfg)
  local shield_online = (shield_demand_total == 0)
    or (shield_funded_total * net_cfg.shield_online_den >= shield_demand_total * net_cfg.shield_online_num)

  local ammo_cnt = ctx.ammo_weapon_count or 0
  local direct_cnt = ctx.direct_fed_weapons or 0
  local ammo_direct_feed_bonus_bp = 0
  if ammo_cnt > 0 then
    ammo_direct_feed_bonus_bp = math.min(
      CTX.mul_div_round(direct_cnt, net_cfg.ammo_direct_feed_max_bp, ammo_cnt),
      net_cfg.ammo_direct_feed_max_bp
    )
  end

  return {
    power_supply_milli = total_power_supply,
    power_demand_milli = total_power_demand,
    essential_power_demand_milli = total_essential_power_demand,
    power_margin_milli = total_power_supply - total_power_demand,
    cooling_capacity_milli = total_cooling_cap,
    heat_load_milli = total_heat_load,
    heat_margin_milli = total_cooling_cap - total_heat_load,
    power_available_bp = power_available_bp,
    cooling_available_bp = cooling_available_bp,
    shield_online = shield_online,
    weapon_gear = weapon_gear,
    weapon_duty_cycle_bp = H.gear_duty_bp(weapon_gear, net_cfg),
    ammo_direct_feed_bonus_bp = ammo_direct_feed_bonus_bp,
  }
end

function H.classify_multideck_role(chassis, surf, hab_pop, marines, cargo, comm, rn)
  if chassis == "titan" and hab_pop >= rn.titan_city_min_hab_pop then
    return rn.titan_city_name_zh
  end
  if surf.firepower_thermal_milli * rn.thermal_over_kin_den > surf.firepower_kinetic_milli * rn.thermal_over_kin_num
    and surf.radiator_fin_count >= rn.thermal_min_fins
  then
    return rn.thermal_names_zh[chassis] or rn.thermal_names_zh.capital
  end
  if surf.craft_dock_count >= rn.assault_min_docks and marines >= rn.assault_min_marines then
    return rn.assault_name_zh
  end
  if cargo >= rn.merchant_min_cargo_milli or comm >= rn.merchant_min_comm_milli then
    return rn.merchant_names_zh[chassis] or rn.merchant_names_zh.default
  end
  if hab_pop >= rn.liner_min_hab_pop and surf.total_firepower_milli < rn.liner_max_fp_milli then
    return rn.liner_name_zh
  end
  return rn.default_names_zh[chassis] or rn.default_names_zh.capital
end

-- 2. 三维多甲板蓝图全套玩法公式合成 (`evaluate_multideck_synthesis`)
function M.evaluate_multideck_synthesis(ctx)
  local chassis = ctx.chassis or "capital"
  local cat3 = DATA.shipbuilding.modules_3d_catalog
  local topo = DATA.shipbuilding.hull_topologies.chassis[chassis]
  local ch2 = DATA.shipbuilding.macro_blocks_and_presets.chassis_2d[chassis]
  local sb = cat3.scale_breakthroughs_3d[chassis]
  local ps = cat3.physics_synthesis_3d

  local scale_div_bp = topo.deck_scale_divisor_bp
  local mass_scale = ch2.mass_scale
  local hull_econ_bp = sb.hull_econ_bp
  local fusion_gain_bp = topo.fusion_scale_bp or sb.fusion_gain_bp
  local weapon_scale_bp = sb.weapon_scale_bp

  local keel_mult_bp = cat3.keel_materials_3d[ctx.keel_material or "standard_steel"] or 10000
  if ctx.reinforce_steel_girders == true then
    keel_mult_bp = keel_mult_bp + cat3.keel_materials_3d.reinforce_steel_girders_bonus_bp
  end

  local exposed_faces_total = ctx.exposed_face_count or 1
  local armored_faces_count = 0
  local shield_emitter_count = 0
  local stealth_skin_count = 0
  local external_mounts_count = 0
  local craft_dock_count = 0
  local radiator_fin_count = 0
  local aperture_sum_bp = 0
  local aperture_count = 0
  local total_armor_milli = 0
  local max_shield_pool_milli = 0
  local armor_weight_sum = 0
  local kin_res_num = 0
  local thm_res_num = 0
  local mis_res_num = 0
  local fp_kin = 0
  local fp_thm = 0
  local fp_mis = 0
  local fp_pd = 0
  local surface_ext_cost_units = 0

  local faces = ctx.exposed_faces or {}
  local wp_mul = CTX.mul_div_round(mass_scale, weapon_scale_bp, scale_div_bp)

  for i = 1, #faces do
    local f = faces[i]
    local skin_id = f.skin or "bare_reinforced_hull"
    local skin = cat3.surface_mounts[skin_id] or cat3.surface_mounts.bare_reinforced_hull
    local ext_id = f.ext or ""
    local ext = nil
    local q_bp = 0
    if ext_id ~= "" then
      ext = cat3.external_mounts[ext_id]
      if ext ~= nil then
        q_bp = ext.aperture_bp
        aperture_sum_bp = aperture_sum_bp + q_bp
        aperture_count = aperture_count + 1
      end
    end

    local solid_bp = 10000 - q_bp
    local skin_cost = CTX.mul_bp(skin.base_cost_units, solid_bp)
    local ext_cost = 0
    if ext ~= nil then
      ext_cost = ext.base_cost_units
    end
    surface_ext_cost_units = surface_ext_cost_units + skin_cost + ext_cost

    if skin_id ~= "bare_reinforced_hull" then
      armored_faces_count = armored_faces_count + 1
    end
    if skin_id == "deflector_shield_emitter" then
      shield_emitter_count = shield_emitter_count + 1
    end
    if skin_id == "stealth_ecm_skin" then
      stealth_skin_count = stealth_skin_count + 1
    end

    local face_armor = CTX.mul_div_round(skin.base_armor_points * solid_bp, mass_scale, scale_div_bp)
    total_armor_milli = total_armor_milli + face_armor * ps.armor_face_mult
    local face_shield = CTX.mul_div_round(skin.base_shield_points * fusion_gain_bp, mass_scale, scale_div_bp)
    max_shield_pool_milli = max_shield_pool_milli + face_shield * ps.shield_face_mult

    local w = math.max(skin.base_armor_points * solid_bp, 10000)
    armor_weight_sum = armor_weight_sum + w
    kin_res_num = kin_res_num + skin.resist_kinetic_bp * w
    thm_res_num = thm_res_num + skin.resist_thermal_bp * w
    mis_res_num = mis_res_num + skin.resist_missile_bp * w

    if ext ~= nil then
      external_mounts_count = external_mounts_count + 1
      if ext_id == "external_craft_dock_rack" then
        craft_dock_count = craft_dock_count + 1
      end
      if ext_id == "deployable_radiator_fin" then
        radiator_fin_count = radiator_fin_count + 1
      end
      fp_kin = fp_kin + ext.fp_kinetic * wp_mul * ps.fp_main_mult
      fp_thm = fp_thm + ext.fp_thermal * wp_mul * ps.fp_main_mult
      fp_mis = fp_mis + ext.fp_missile * wp_mul * ps.fp_main_mult
      fp_pd = fp_pd + ext.fp_pd * wp_mul * ps.fp_pd_mult
    end
  end

  local avg_aperture_bp = 0
  if aperture_count > 0 then
    avg_aperture_bp = CTX.mul_div_round(aperture_sum_bp, 1, aperture_count)
  end
  local kinetic_resist_bp = 0
  local thermal_resist_bp = 0
  local missile_resist_bp = 0
  if armor_weight_sum > 0 then
    kinetic_resist_bp = CTX.clamp(CTX.mul_div_round(kin_res_num, 1, armor_weight_sum), ps.kin_resist_min_bp, ps.kin_resist_max_bp)
    thermal_resist_bp = CTX.clamp(CTX.mul_div_round(thm_res_num, 1, armor_weight_sum), ps.thm_resist_min_bp, ps.thm_resist_max_bp)
    missile_resist_bp = CTX.clamp(CTX.mul_div_round(mis_res_num, 1, armor_weight_sum), ps.mis_resist_min_bp, ps.mis_resist_max_bp)
  end
  local stealth_evasion_bonus_bp = CTX.clamp(
    CTX.mul_div_round(stealth_skin_count, ps.stealth_max_bonus_bp, math.max(exposed_faces_total, 1)),
    0,
    ps.stealth_max_bonus_bp
  )
  local total_fp = fp_kin + fp_thm + fp_mis + (fp_pd // ps.total_fp_pd_div)

  local surface_summary = {
    exposed_faces_total = exposed_faces_total,
    armored_faces_count = armored_faces_count,
    shield_emitter_count = shield_emitter_count,
    stealth_skin_count = stealth_skin_count,
    external_mounts_count = external_mounts_count,
    craft_dock_count = craft_dock_count,
    radiator_fin_count = radiator_fin_count,
    avg_aperture_bp = avg_aperture_bp,
    total_armor_milli = total_armor_milli,
    max_shield_pool_milli = max_shield_pool_milli,
    kinetic_resist_bp = kinetic_resist_bp,
    thermal_resist_bp = thermal_resist_bp,
    missile_resist_bp = missile_resist_bp,
    stealth_evasion_bonus_bp = stealth_evasion_bonus_bp,
    firepower_kinetic_milli = fp_kin,
    firepower_thermal_milli = fp_thm,
    firepower_missile_milli = fp_mis,
    firepower_pd_milli = fp_pd,
    total_firepower_milli = total_fp,
  }

  -- 内部舱格成本、运力与推进推力合成
  local internal_cost_units = 0
  local main_engine_thrust = 0
  local total_engine_y_moment = 0
  local total_engine_thrust_weight = 0
  local raw_habitat_persons = 0
  local raw_marine_persons = 0
  local raw_watch_crew = 0
  local cargo_capacity_milli = 0
  local ordnance_capacity_milli = 0
  local commercial_income_milli = 0
  local enclosed_core_occupied = 0

  local cells = ctx.active_cells or {}
  local bay_extras = cat3.space_bay_extras
  for i = 1, #cells do
    local c = cells[i]
    if c.is_enclosed_core == true then
      enclosed_core_occupied = enclosed_core_occupied + 1
    end
    raw_watch_crew = raw_watch_crew + topo.watch_crew_per_cell

    local ctag = c.comp_tag or "service_trunk"
    if ctag == "space_bay" then
      local sh_spec = cat3.space_bay_shells[c.shell or "open_mega_bay"] or cat3.space_bay_shells.open_mega_bay
      local c_u = sh_spec.base_cost_units
      local fo = c.fitout or ""
      if fo ~= "" then
        c_u = c_u + bay_extras.fitout_extra_cost_units
      end
      if c.spin_grav_ring == true then
        c_u = c_u + bay_extras.spin_ring_cost_units
      end
      internal_cost_units = internal_cost_units + c_u

      if fo == "civilian_habitat_city" then
        raw_habitat_persons = raw_habitat_persons + topo.habitat_persons_per_cell
      elseif fo == "heavy_marine_barracks" then
        raw_marine_persons = raw_marine_persons + topo.marine_persons_per_cell
      elseif fo == "bulk_cargo_racks" then
        cargo_capacity_milli = cargo_capacity_milli
          + CTX.mul_div_round(ps.cargo_base_milli * mass_scale, sb.cargo_square_cube_bp, scale_div_bp * 10)
      elseif fo == "star_commercial_promenade" then
        commercial_income_milli = commercial_income_milli
          + CTX.mul_div_round(ps.promenade_income_base_milli * mass_scale, 10000, scale_div_bp)
      elseif fo == "assault_shuttle_hangar" then
        raw_marine_persons = raw_marine_persons + (topo.marine_persons_per_cell // ps.hangar_marine_div)
      end
    else
      local fspec = cat3.fixed_compartments[ctag] or cat3.fixed_compartments.service_trunk
      internal_cost_units = internal_cost_units + fspec.base_cost_units
      if ctag == "engine_room" or ctag == "aux_engine_room" then
        local scaled_t = CTX.mul_bp(fspec.thrust_units, fusion_gain_bp)
        main_engine_thrust = main_engine_thrust + scaled_t
        total_engine_y_moment = total_engine_y_moment + scaled_t * ((c.col or 1) * 1000)
        total_engine_thrust_weight = total_engine_thrust_weight + scaled_t
      elseif ctag == "ordnance_magazine" then
        ordnance_capacity_milli = ordnance_capacity_milli
          + CTX.mul_div_round(fspec.ordnance_cap_base_milli * mass_scale, 10000, scale_div_bp)
      end
    end
  end

  local advisories = {}
  local violations = {}

  -- 偏航与运动学
  local com_y_milli = ctx.com_y_milli or 1000
  local thrust_y_milli = 1000
  if total_engine_thrust_weight > 0 then
    thrust_y_milli = CTX.mul_div_round(total_engine_y_moment, 1, total_engine_thrust_weight)
  end
  local thrust_yaw_offset_bp = math.min(
    CTX.mul_div_round(math.abs(thrust_y_milli - com_y_milli), 10000, ps.beam_milli_cols),
    10000
  )
  local yaw_agility_penalty_bp = 0
  if thrust_yaw_offset_bp > ps.yaw_warn_threshold_bp then
    yaw_agility_penalty_bp = math.min(
      ((thrust_yaw_offset_bp - ps.yaw_warn_threshold_bp) * ps.yaw_pen_num) // ps.yaw_pen_den,
      ps.yaw_pen_max_bp
    )
    advisories[#advisories + 1] = "推力合轴偏离全舰质心 "
      .. tostring(thrust_yaw_offset_bp // 100) .. "." .. tostring((thrust_yaw_offset_bp % 100) // 10)
      .. "%（>15%），产生偏航阻滞 -" .. tostring(yaw_agility_penalty_bp // 100)
      .. "% 机动；建议对称布置动力室或调整重舱配平"
  end

  local total_mass_units = math.max(ctx.total_mass_units or 1, 1)
  local thrust_to_mass_bp = CTX.mul_div_round(main_engine_thrust, 10000, total_mass_units)
  local cruise_accel_milli_g = CTX.clamp(
    CTX.mul_bp(thrust_to_mass_bp, ps.cruise_accel_factor),
    ps.cruise_accel_min_mg,
    ps.cruise_accel_max_mg
  )
  local combat_accel_milli_g = CTX.clamp(
    (cruise_accel_milli_g * ps.combat_accel_num) // ps.combat_accel_den,
    ps.combat_accel_min_mg,
    ps.combat_accel_max_mg
  )
  local delta_v_milli = CTX.clamp(
    CTX.mul_bp(ps.dv_base_milli + thrust_to_mass_bp * ps.dv_thrust_slope, sb.scale_isp_bonus_bp),
    ps.dv_min_milli,
    ps.dv_max_milli
  )
  local hop_days = CTX.clamp(
    ps.hop_base_days - (cruise_accel_milli_g // ps.hop_accel_div) + (yaw_agility_penalty_bp // ps.hop_yaw_div),
    ps.hop_min_days,
    ps.hop_max_days
  )

  -- 双通道重力舒适带与噪振效率修正
  local cell_zones = {}
  local efficiency_bonus_bp_sum = 0
  local efficiency_count = 0
  local gz_labels = ps.gravity_zone_labels_zh

  for i = 1, #cells do
    local c = cells[i]
    local ctag = c.comp_tag or "service_trunk"
    local spin_mg = 0
    if ctag == "space_bay" and c.spin_grav_ring == true then
      spin_mg = bay_extras.spin_ring_milli_g
    end
    local coast_app = spin_mg
    local cruise_app = CTX.isqrt(cruise_accel_milli_g * cruise_accel_milli_g + spin_mg * spin_mg)
    local combat_app = CTX.isqrt(combat_accel_milli_g * combat_accel_milli_g + spin_mg * spin_mg)

    local d_eng = c.min_eng_dist or 99
    local vib_bp = 0
    if d_eng <= 0 then
      vib_bp = ps.vibration_dist0_bp
    elseif d_eng == 1 then
      vib_bp = ps.vibration_dist1_bp
    elseif d_eng == 2 then
      vib_bp = ps.vibration_dist2_bp
    end

    local zone_eff_bp = 10000
    local zone_tag = "neutral"
    local zone_note = gz_labels.neutral
    local tidal = c.tidal_grad_nm_s2 or 0

    if ctag == "space_bay" then
      local fo = c.fitout or ""
      local fmeta = cat3.space_bay_fitouts_3d[fo]
      local ggroup = (fmeta and fmeta.gravity_group) or "other"
      if ggroup == "human_comfort" then
        if vib_bp >= ps.high_vib_threshold_bp then
          zone_eff_bp = ps.hab_high_vib_eff_bp
          zone_tag = "high_stress_warn"
          zone_note = "紧邻动力室噪振过强 (-25% 舒适与创收)"
        elseif (cruise_app >= ps.hab_gold_min_mg and cruise_app <= ps.hab_gold_max_mg)
          or (coast_app >= ps.hab_gold_min_mg and coast_app <= ps.hab_gold_max_mg)
        then
          zone_eff_bp = ps.hab_gold_eff_bp
          zone_tag = "comfort_gold"
          zone_note = "稳态人居舒适重力带 (+12% 士气与商街收入)"
        elseif cruise_app >= ps.hab_ok_min_mg and cruise_app <= ps.hab_ok_max_mg then
          zone_eff_bp = ps.hab_ok_eff_bp
          zone_tag = "neutral"
          zone_note = "可接受人居重力带（加装离心环可升至奖励区）"
        else
          zone_eff_bp = ps.hab_zero_g_eff_bp
          zone_tag = "neutral"
          zone_note = "滑行期失重（开启蜂窝离心环可稳定至 0.9g 黄金区）"
        end
      elseif ggroup == "micro_g_industrial" then
        local low_tidal = tidal <= ps.ind_max_tidal_nm_s2
        if coast_app <= ps.ind_max_coast_mg and low_tidal and vib_bp < ps.high_vib_threshold_bp then
          zone_eff_bp = ps.ind_gold_eff_bp
          zone_tag = "micro_gravity_gold"
          zone_note = "低潮汐真微重力黄金带 (+15% 精工良率/装卸效率)"
        elseif not low_tidal then
          zone_eff_bp = ps.ind_high_tidal_eff_bp
          zone_tag = "high_stress_warn"
          zone_note = "贴近大质量核心导致潮汐梯度偏高（移至前/外舱享微重力加成）"
        else
          zone_eff_bp = 10000
          zone_tag = "neutral"
          zone_note = "标准重力工业带"
        end
      else
        if coast_app <= ps.ind_max_coast_mg and vib_bp < ps.high_vib_threshold_bp then
          zone_tag = "micro_gravity_gold"
        elseif cruise_app >= ps.hab_ok_min_mg and cruise_app <= ps.hab_ok_max_mg then
          zone_tag = "comfort_gold"
        elseif vib_bp >= ps.high_vib_threshold_bp then
          zone_tag = "high_stress_warn"
        else
          zone_tag = "neutral"
        end
        zone_note = gz_labels[zone_tag] or gz_labels.neutral
      end
      efficiency_bonus_bp_sum = efficiency_bonus_bp_sum + zone_eff_bp
      efficiency_count = efficiency_count + 1
    elseif ctag == "engine_room" or ctag == "aux_engine_room" then
      zone_eff_bp = 10000
      zone_tag = "high_stress_warn"
      zone_note = "主推进矢量过载与振动源"
    else
      if coast_app <= ps.ind_max_coast_mg and vib_bp < ps.high_vib_threshold_bp then
        zone_tag = "micro_gravity_gold"
      elseif cruise_app >= ps.hab_ok_min_mg and cruise_app <= ps.hab_ok_max_mg then
        zone_tag = "comfort_gold"
      elseif vib_bp >= ps.high_vib_threshold_bp then
        zone_tag = "high_stress_warn"
      else
        zone_tag = "neutral"
      end
      zone_note = gz_labels[zone_tag] or gz_labels.neutral
    end

    cell_zones[#cell_zones + 1] = {
      cell_id = c.cell_id,
      coast_app_milli_g = coast_app,
      cruise_app_milli_g = cruise_app,
      combat_app_milli_g = combat_app,
      engine_vibration_bp = vib_bp,
      zone_efficiency_bp = zone_eff_bp,
      zone_tag = zone_tag,
      zone_note_zh = zone_note,
    }
  end

  -- 三轴截面剪切与弯曲利用度
  local cross_sections = {}
  local max_section_util_bp = 0
  local x_cuts = ctx.x_cuts or {}
  for i = 1, #x_cuts do
    local xc = x_cuts[i]
    local eff_cap = math.max(
      CTX.mul_bp(math.max(xc.cap_sum or 0, ps.min_cap_floor) * ps.x_cap_mult, keel_mult_bp),
      1
    )
    local load = CTX.mul_div_round(
      (xc.forward_mass_u or 0) + ((xc.moment_u or 0) // 2),
      cruise_accel_milli_g + ps.x_accel_add,
      ps.x_load_div
    )
    local util = math.min(CTX.mul_div_round(load, 10000, eff_cap), ps.max_util_cap_bp)
    if util > max_section_util_bp then
      max_section_util_bp = util
    end
    cross_sections[#cross_sections + 1] = {
      axis = "x",
      cut_index = xc.cut_index,
      util_bp = util,
      shear_load = load,
      shear_cap = eff_cap,
    }
  end

  local z_cuts = ctx.z_cuts or {}
  for i = 1, #z_cuts do
    local zc = z_cuts[i]
    local eff_cap = math.max(
      CTX.mul_bp(math.max(zc.cap_sum or 0, ps.min_cap_floor) * ps.z_cap_mult, keel_mult_bp),
      1
    )
    local load = CTX.mul_div_round(
      zc.upper_mass_u or 0,
      cruise_accel_milli_g + ps.z_accel_add,
      ps.z_load_div
    )
    local util = math.min(CTX.mul_div_round(load, 10000, eff_cap), ps.max_util_cap_bp)
    if util > max_section_util_bp then
      max_section_util_bp = util
    end
    cross_sections[#cross_sections + 1] = {
      axis = "z",
      cut_index = zc.cut_index,
      util_bp = util,
      shear_load = load,
      shear_cap = eff_cap,
    }
  end

  local launch_safe = max_section_util_bp <= ps.launch_safe_max_util_bp
  if not launch_safe then
    violations[#violations + 1] = "三维龙骨截面剪切利用度达 "
      .. tostring(max_section_util_bp // 100) .. "." .. tostring((math.abs(max_section_util_bp) % 100) // 10)
      .. "%（>100% 断裂红线），请加粗梁架、升级龙骨材料、增设蜂窝承重墙或跨层主竖井"
  end

  -- 电力/散热连通网与告警
  local net = M.evaluate_network_shedding({
    components = ctx.network_components or {},
    ammo_weapon_count = ctx.ammo_weapon_count or 0,
    direct_fed_weapons = ctx.direct_fed_weapons or 0,
    prev_weapon_gear = "full100",
  })
  local disc_cnt = ctx.disconnected_weapons_count or 0
  if disc_cnt > 0 then
    advisories[#advisories + 1] = "有 " .. tostring(disc_cnt) .. " 处外挂武备与能量池/弹药库断路，战斗时将离线"
  end
  if (ctx.magazine_heat_warnings_count or 0) > 0 then
    advisories[#advisories + 1] = "弹药库格 " .. tostring(ctx.magazine_heat_warnings_text or "[]")
      .. " 紧贴高热反应堆/动力室且无蜂窝隔爆墙，受创时殉爆风险偏高"
  end
  if net.power_supply_milli < net.essential_power_demand_milli then
    violations[#violations + 1] = "设计态供电总量不足以支撑生命维持与最低安全推进，请增设聚变能量池"
  elseif net.power_margin_milli < 0 then
    local neg_kw = -((-net.power_margin_milli) // 1000)
    advisories[#advisories + 1] = "满载电力略紧（余量 " .. tostring(neg_kw)
      .. "），高强度交火时将按优先级降载护盾或武器占空比"
  end

  -- 造价、工时、人口量子化、性价比指数与动态定名
  local total_cost_u = math.max(internal_cost_units + surface_ext_cost_units, 1)
  local surface_and_external_cost_share_bp = CTX.clamp(
    CTX.mul_div_round(surface_ext_cost_units, 10000, total_cost_u),
    0,
    10000
  )
  local estimated_cost_milli = math.max(
    CTX.mul_div_round(total_cost_u * sb.base_cost_factor, hull_econ_bp, scale_div_bp),
    ps.min_estimated_cost_milli
  )
  local build_labor_hours = math.max(
    CTX.mul_div_round(estimated_cost_milli, sb.labor_factor, 10000),
    ps.min_build_labor_hours
  )

  local habitat_capacity_persons = ((raw_habitat_persons + 500) // 1000) * 1000
  local marine_capacity_persons = ((raw_marine_persons + 500) // 1000) * 1000
  local watch_crew_nominal = math.max((raw_watch_crew + 500) // 1000, 1) * 1000

  local avg_zone_eff = 10000
  if efficiency_count > 0 then
    avg_zone_eff = efficiency_bonus_bp_sum // efficiency_count
  end
  local cost_efficiency_index_bp = CTX.mul_bp(sb.cost_efficiency_base_bp, avg_zone_eff)
  local core_penetration_depth_x100 = sb.core_pen_unoccupied_x100
  if enclosed_core_occupied > 0 then
    core_penetration_depth_x100 = sb.core_pen_occupied_x100
  end

  local dynamic_class_name = H.classify_multideck_role(
    chassis,
    surface_summary,
    habitat_capacity_persons,
    marine_capacity_persons,
    cargo_capacity_milli,
    commercial_income_milli,
    ps.role_naming
  )

  return {
    launch_safe = launch_safe,
    dynamic_class_name = dynamic_class_name,
    thrust_yaw_offset_bp = thrust_yaw_offset_bp,
    yaw_agility_penalty_bp = yaw_agility_penalty_bp,
    max_section_util_bp = max_section_util_bp,
    cross_sections = cross_sections,
    cruise_accel_milli_g = cruise_accel_milli_g,
    delta_v_milli = delta_v_milli,
    hop_days = hop_days,
    habitat_capacity_persons = habitat_capacity_persons,
    marine_capacity_persons = marine_capacity_persons,
    watch_crew_nominal = watch_crew_nominal,
    cargo_capacity_milli = cargo_capacity_milli,
    ordnance_capacity_milli = ordnance_capacity_milli,
    commercial_income_milli = commercial_income_milli,
    estimated_cost_milli = estimated_cost_milli,
    surface_and_external_cost_share_bp = surface_and_external_cost_share_bp,
    build_labor_hours = build_labor_hours,
    cost_efficiency_index_bp = cost_efficiency_index_bp,
    core_penetration_depth_x100 = core_penetration_depth_x100,
    surface_summary = surface_summary,
    network = net,
    cell_zones = cell_zones,
    extra_violations = violations,
    advisories = advisories,
  }
end

-- 3. 三维多甲板预设合成器 (`synthesize_multideck_preset`)
function M.synthesize_multideck_preset(ctx)
  local chassis = ctx.chassis or "capital"
  local preset = ctx.preset or "dreadnought"
  local cat3 = DATA.shipbuilding.modules_3d_catalog
  local role = cat3.preset_roles_3d[preset] or cat3.preset_roles_3d.default
  local ch_def = cat3.preset_chassis_defaults_3d[chassis] or cat3.preset_chassis_defaults_3d.capital

  local rows = ctx.rows or 4
  local top_z = ctx.top_z or 0
  local bot_z = ctx.bot_z or 0
  local cells = ctx.cells or {}

  local coord_key_to_cid = {}
  for i = 1, #cells do
    local c = cells[i]
    local k = tostring(c.row) .. ":" .. tostring(c.col) .. ":" .. tostring(c.z)
    coord_key_to_cid[k] = c.cell_id
  end

  local comp_by_cid = {}
  local has_bridge = false

  for i = 1, #cells do
    local c = cells[i]
    local cid = c.cell_id
    local comp = nil
    if c.is_stern_row == true then
      if c.col == 0 or c.col == 2 then
        if c.z == bot_z or c.z == 0 then
          comp = { kind = "engine_room", is_auxiliary_backup = false }
        else
          comp = { kind = "thermal_chamber" }
        end
      elseif c.z == 0 and chassis ~= "small" then
        comp = { kind = "engine_room", is_auxiliary_backup = true }
      elseif c.z == top_z and chassis == "small" then
        comp = { kind = "engine_room", is_auxiliary_backup = false }
      else
        comp = { kind = "thermal_chamber" }
      end
    elseif c.is_enclosed_core == true then
      if c.row == 1 and c.z == 0 then
        comp = { kind = "energy_pool" }
      elseif c.row == 2 and c.z == 0 then
        comp = { kind = "ordnance_magazine" }
      elseif c.row == 1 and c.z == -1 then
        comp = { kind = "energy_pool" }
      elseif c.row == 2 and c.z == -1 then
        comp = { kind = "citadel_bridge" }
      else
        comp = { kind = "service_trunk" }
      end
    elseif c.is_spine == true and c.row == 0 and c.z == top_z then
      if chassis == "small" or chassis == "medium" then
        comp = { kind = "citadel_bridge" }
      else
        comp = { kind = "service_trunk" }
      end
    elseif c.is_spine == true and c.row == 1 and c.z == 0 then
      comp = { kind = "energy_pool" }
    elseif c.is_spine == true and c.row == 0 and c.z == 0 and chassis == "medium" then
      comp = { kind = "ordnance_magazine" }
    elseif c.is_spine == true and c.row == 1 and c.z == top_z then
      if chassis == "small" then
        comp = { kind = "energy_pool" }
      elseif chassis == "capital" or chassis == "titan" then
        comp = { kind = "service_trunk" }
      else
        comp = { kind = "thermal_chamber" }
      end
    elseif c.is_spine == true and c.row == 1 and c.z == bot_z and chassis ~= "small" then
      comp = { kind = "energy_pool" }
    elseif c.is_spine == true and c.row == 2 and c.z == top_z then
      comp = { kind = "citadel_bridge" }
    elseif c.is_spine == true and c.row == 2 and c.z == bot_z then
      comp = { kind = "ordnance_magazine" }
    elseif c.row == 0 and (c.col == 0 or c.col == 2) then
      local fo = role.default_open_fitout
      if role.bow_port_capital_fitout ~= "" and (chassis == "capital" or chassis == "titan") and c.col == 0 then
        fo = role.bow_port_capital_fitout
      elseif role.bow_flank_override_fitout ~= "" then
        fo = role.bow_flank_override_fitout
      end
      if fo == "civilian_habitat_city" then
        comp = { kind = "space_bay", shell = "honeycomb_cell_deck", fitout = fo, spin_grav_ring = true }
      else
        comp = { kind = "space_bay", shell = "open_mega_bay", fitout = fo, spin_grav_ring = false }
      end
    elseif c.row + 2 == rows and (c.col == 0 or c.col == 2) and c.z == bot_z then
      comp = { kind = "thermal_chamber" }
    elseif c.col == 0 or c.col == 2 then
      local use_honey = (role.use_honey_mid_flank == true) or (c.z == 0)
      if use_honey then
        local fo = role.default_honey_fitout
        if role.mid_row1_honey_fitout ~= "" and c.row == 1 then
          fo = role.mid_row1_honey_fitout
        end
        local spin = (fo == "civilian_habitat_city") or (fo == "field_hospital_bio_lab")
        comp = { kind = "space_bay", shell = "honeycomb_cell_deck", fitout = fo, spin_grav_ring = spin }
      else
        local fo = role.default_open_fitout
        if role.mid_row1_stbd_open_fitout ~= "" and c.col == 2 and c.row == 1 then
          fo = role.mid_row1_stbd_open_fitout
        end
        comp = { kind = "space_bay", shell = "open_mega_bay", fitout = fo, spin_grav_ring = false }
      end
    else
      comp = { kind = "service_trunk" }
    end
    comp_by_cid[cid] = comp
  end

  if ch_def.open_bay_cells ~= nil then
    for i = 1, #ch_def.open_bay_cells do
      local cid = ch_def.open_bay_cells[i]
      if comp_by_cid[cid] ~= nil then
        comp_by_cid[cid] = {
          kind = "space_bay",
          shell = "open_mega_bay",
          fitout = role.default_open_fitout,
          spin_grav_ring = false,
        }
      end
    end
  end
  if ch_def.fixed_cells ~= nil then
    for k, kind_str in spairs(ch_def.fixed_cells) do
      local cid = tonumber(k)
      if cid ~= nil and comp_by_cid[cid] ~= nil then
        if kind_str == "engine_room" then
          comp_by_cid[cid] = { kind = "engine_room", is_auxiliary_backup = false }
        else
          comp_by_cid[cid] = { kind = kind_str }
        end
      end
    end
  end

  for i = 1, #cells do
    local cp = comp_by_cid[cells[i].cell_id]
    if cp ~= nil and cp.kind == "citadel_bridge" then
      has_bridge = true
    end
  end
  if not has_bridge then
    local top_bow_cid = coord_key_to_cid["0:1:" .. tostring(top_z)]
    if top_bow_cid ~= nil then
      comp_by_cid[top_bow_cid] = { kind = "citadel_bridge" }
    end
  end

  local surface_mounts = {}
  local external_mounts = {}

  for i = 1, #cells do
    local c = cells[i]
    if c.is_enclosed_core ~= true then
      local dirs = c.exposed_dirs or {}
      local exp_set = {}
      for d_i = 1, #dirs do
        local d = dirs[d_i]
        exp_set[d] = true
        local skin = "composite_kinetic_armor"
        if d == "fore" or d == "port" or d == "starboard" then
          skin = role.primary_armor
        elseif d == "dorsal" then
          if c.is_spine == true then
            skin = "deflector_shield_emitter"
          else
            skin = role.secondary_skin
          end
        elseif d == "ventral" then
          skin = role.secondary_skin
        end
        if skin ~= "bare_reinforced_hull" then
          surface_mounts[#surface_mounts + 1] = { cell = c.cell_id, dir = d, kind = skin }
        end
      end

      local cp = comp_by_cid[c.cell_id]
      local is_eng = (cp ~= nil and cp.kind == "engine_room")
      if c.is_bow_row == true and c.is_spine == true and c.z == 0
        and role.has_bow_spinal == true
        and (chassis == "capital" or chassis == "titan")
        and exp_set["fore"] == true
      then
        local behind_cid = coord_key_to_cid["1:1:0"]
        if behind_cid ~= nil then
          local bcp = comp_by_cid[behind_cid]
          if bcp ~= nil and (bcp.kind == "energy_pool" or bcp.kind == "ordnance_magazine" or bcp.kind == "service_trunk") then
            external_mounts[#external_mounts + 1] = { cell = c.cell_id, dir = "fore", kind = role.bow_spinal_mount }
          end
        end
      end

      if c.col == 0 or c.col == 2 then
        local side_dir = "port"
        if c.col == 2 then
          side_dir = "starboard"
        end
        if exp_set[side_dir] == true then
          if c.row == 0 and (c.z == top_z or c.z == 0) then
            external_mounts[#external_mounts + 1] = { cell = c.cell_id, dir = side_dir, kind = role.main_weapon }
          elseif c.row + 1 == rows and not is_eng then
            external_mounts[#external_mounts + 1] = { cell = c.cell_id, dir = side_dir, kind = "deployable_radiator_fin" }
          elseif c.row == 1 and c.z == top_z then
            external_mounts[#external_mounts + 1] = { cell = c.cell_id, dir = side_dir, kind = role.mid_top_flank_mount }
          elseif c.row == 2 and c.z == bot_z then
            external_mounts[#external_mounts + 1] = { cell = c.cell_id, dir = side_dir, kind = "deployable_radiator_fin" }
          end
        end
      end

      if c.is_bow_row == true and c.is_spine == true and c.z == top_z and exp_set["dorsal"] == true then
        external_mounts[#external_mounts + 1] = { cell = c.cell_id, dir = "dorsal", kind = "light_recon_pd_pod" }
      end
    end
  end

  if ch_def.coord_overrides ~= nil then
    for i = 1, #ch_def.coord_overrides do
      local ov = ch_def.coord_overrides[i]
      local k = tostring(ov.row) .. ":" .. tostring(ov.col) .. ":" .. tostring(ov.z)
      local cid = coord_key_to_cid[k]
      if cid ~= nil and comp_by_cid[cid] ~= nil then
        comp_by_cid[cid] = { kind = ov.compartment }
      end
    end
  end

  if ch_def.extra_external_mounts ~= nil then
    for i = 1, #ch_def.extra_external_mounts do
      local em = ch_def.extra_external_mounts[i]
      external_mounts[#external_mounts + 1] = { cell = em.cell, dir = em.dir, kind = em.mount }
    end
  end

  local blocks = {}
  for i = 1, #cells do
    local cid = cells[i].cell_id
    local cp = comp_by_cid[cid]
    if cp ~= nil then
      blocks[#blocks + 1] = {
        block_id = #blocks,
        anchor_cell = cid,
        span_rows = 1,
        span_cols = 1,
        compartment = cp,
      }
    end
  end

  return {
    reinforce_steel_girders = ch_def.reinforce_steel_girders == true,
    keel_material = ch_def.keel_material,
    material_family = ch_def.material_family,
    process_id = ch_def.process_id,
    blocks = blocks,
    surface_mounts = surface_mounts,
    external_mounts = external_mounts,
  }
end

-- 4. 三维自动修复顾问候选方案策略 (`plan_deck_repairs`)
function M.plan_deck_repairs(ctx)
  local plans_cfg = DATA.shipbuilding.modules_3d_catalog.repair_advisor_3d.plans
  local changes = math.max(ctx.changes_count or 1, 1)
  local out = {}
  for i = 1, #plans_cfg do
    local p = plans_cfg[i]
    local sum = p.summary_zh or ""
    if sum == "" then
      sum = (p.summary_prefix_zh or "") .. tostring(changes) .. (p.summary_suffix_zh or "")
    end
    out[#out + 1] = {
      plan_id = p.plan_id,
      label_zh = p.label_zh,
      summary_zh = sum,
      reinforce_steel_girders = p.reinforce_steel_girders == true,
      keel_material = p.keel_material or "",
      coat_exposed_armor = p.coat_exposed_armor or "",
      strip_shields_to_bare = p.strip_shields_to_bare == true,
    }
  end
  return { plans = out }
end

return M
