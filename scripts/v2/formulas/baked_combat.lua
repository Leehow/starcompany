-- StarCompany V2 战斗与危机零日跳预烘焙公式与查找表合成器 (`scripts/v2/formulas/baked_combat.lua`)
-- 在启动与每次 `sc-cli lua-reload` 时由确定性沙箱执行 `M.build_baked_rules()`，
-- 将舰队海战、部位毁伤、跳帮走廊战、行星陆战、人类残骸克制、虚空虫潮与四大野生阵营的所有日常曲线与派生表预先烘焙至 `BakedLutBank.baked_rules`，
-- 确保所有多核 Rayon 战斗与日常循环 `DailyLuaCalls == 0` 且 100% 公式由 Lua + JSON 驱动。

local M = {}

function M.build_baked_rules()
  local nr = DATA.combat.naval_and_regional
  local bg = DATA.combat.boarding_and_ground
  local im = DATA.combat.intel_and_mobilization
  local cf = DATA.combat.combat_formulas
  local vs = DATA.crises.void_swarm
  local wf = DATA.crises.wild_factions
  local tm = vs.threat_model
  local proximity = { tm.hop_0_1_bonus_bp, tm.hop_0_1_bonus_bp, tm.hop_2_bonus_bp,
    tm.hop_3_bonus_bp, tm.hop_4_bonus_bp, tm.hop_4_bonus_bp }
  for i = 1, #proximity do
    proximity[i] = proximity[i] - tm.hop_discount_bp[i]
  end

  -- 1. 海战二次方战备曲线 `readiness_x2_bp[1..101]` (0..100% -> 0..10000 bp)
  local readiness_x2_bp = {}
  for pct = 0, 100 do
    readiness_x2_bp[pct + 1] = pct * pct
  end

  -- 2. 伤舰集火权重表 `wounded_focus_bonus[1..101]` (hp_pct = 0..100)
  local wmax = nr.naval_combat.wounded_focus_weight_max
  local wounded_focus_bonus = {}
  for hp_pct = 0, 100 do
    wounded_focus_bonus[hp_pct + 1] = ((100 - hp_pct) * wmax) // 100
  end

  -- 3. 战场拥挤度衰减表 `crowding_phi_bp[1..401]` (ratio_pct = 100..500, 步长 100 bp = 1%, 线性插值)
  -- 公式: `phi(ratio_bp) = clamp((10000 * 10000 + cw * (ratio_bp - 10000)) // ratio_bp, min_phi, 10000)`
  local cw = nr.naval_combat.crowding_overflow_weight_bp
  local min_phi = nr.naval_combat.crowding_min_phi_bp
  local crowding_phi_bp = {}
  for idx = 0, 400 do
    local ratio_bp = 10000 + idx * 100
    if ratio_bp <= 10000 then
      crowding_phi_bp[idx + 1] = 10000
    else
      local num = 100000000 + cw * (ratio_bp - 10000)
      local phi = num // ratio_bp
      crowding_phi_bp[idx + 1] = CTX.clamp(phi, min_phi, 10000)
    end
  end

  -- 4. 部位装甲破口阈值矩阵 `shell_breach_matrix[shell][keel_material]`
  local rc = nr.regional_combat
  local shell_breach_matrix = {}
  for sk, base_bp in spairs(rc.shell_breach_base_bp) do
    local row = {}
    for mk, mult_bp in spairs(rc.keel_material_breach_mult_bp) do
      local v = (base_bp * mult_bp) // 10000
      row[mk] = CTX.clamp(v, rc.shell_breach_min_bp, rc.shell_breach_max_bp)
    end
    shell_breach_matrix[sk] = row
  end

  -- 5. 五大部位性能退化 101 点查找表 (0..100% 完好度)
  local sc = rc.subsystem_curves
  local subsys_accel_lut = {}
  local subsys_duty_lut = {}
  local subsys_acc_lut = {}
  for pct = 0, 100 do
    local bp = pct * 100
    if bp <= rc.thruster_immobilized_bp then
      subsys_accel_lut[pct + 1] = sc.immobilized_accel_bp
    else
      subsys_accel_lut[pct + 1] = CTX.clamp(
        sc.accel_base_bp + (bp * sc.accel_span_bp) // 10000,
        sc.accel_min_bp,
        10000
      )
    end
    subsys_duty_lut[pct + 1] = CTX.clamp(
      sc.duty_base_bp + (bp * sc.duty_span_bp) // 10000,
      sc.duty_base_bp,
      10000
    )
    subsys_acc_lut[pct + 1] = CTX.clamp(
      sc.accuracy_base_bp + (bp * sc.accuracy_span_bp) // 10000,
      sc.accuracy_base_bp,
      10000
    )
  end

  -- 6. 跳帮突击艇防空拦截折损 1D 查找表 (ratio_hundredths = 100 * d_batch // n_batch, k = 0..400, 步长 2, 覆盖 r = 0..800)
  local spd = bg.shuttle_and_pd
  local pd_loss_t1 = {}
  local pd_loss_t2 = {}
  local pd_loss_t3 = {}
  local a1 = spd.shuttle_armor_per_head.t1_standard
  local a2 = spd.shuttle_armor_per_head.t2_armored
  local a3 = spd.shuttle_armor_per_head.t3_heavy
  for k = 0, 400 do
    local r = k * 2
    if r <= 0 then
      pd_loss_t1[k + 1] = spd.pd_loss_min_bp
      pd_loss_t2[k + 1] = spd.pd_loss_min_bp
      pd_loss_t3[k + 1] = spd.pd_loss_min_bp
    else
      pd_loss_t1[k + 1] = CTX.clamp((r * 10000) // (r + a1), spd.pd_loss_min_bp, spd.pd_loss_max_bp)
      pd_loss_t2[k + 1] = CTX.clamp((r * 10000) // (r + a2), spd.pd_loss_min_bp, spd.pd_loss_max_bp)
      pd_loss_t3[k + 1] = CTX.clamp((r * 10000) // (r + a3), spd.pd_loss_min_bp, spd.pd_loss_max_bp)
    end
  end

  -- 7. 陆战工事等级倍率表 (level 0..5 -> index 1..6)
  local gw = bg.ground_warfare
  local fort_def_power_lut = {}
  local fort_def_stat_lut = {}
  for lv = 0, gw.fort_max_level do
    fort_def_power_lut[lv + 1] = 10000 + lv * gw.fort_def_power_per_level_bp
    fort_def_stat_lut[lv + 1] = 10000 + lv * gw.fort_def_stat_per_level_bp
  end

  -- 8. 人类残骸矛与盾克制曲线 101 点预烘焙查找表 (0..100% 深度 -> index 1..101，与 combat_rules.lua 同源)
  local hw = cf.human_wreckage_intel
  local asym_primary_add_lut = {}
  local asym_missile_add_lut = {}
  local balanced_cal_add_lut = {}
  local thin_pd_mis_add_lut = {}
  local human_incoming_mit_lut = {}
  for pct = 0, 100 do
    local depth = pct * 100
    asym_primary_add_lut[pct + 1] = (depth * hw.asymmetry_primary_bonus_bp) // 10000
    asym_missile_add_lut[pct + 1] = (depth * hw.asymmetry_missile_bonus_bp) // 10000
    balanced_cal_add_lut[pct + 1] = (depth * hw.balanced_calibration_bonus_bp) // 10000
    thin_pd_mis_add_lut[pct + 1] = (depth * hw.thin_pd_missile_bonus_bp) // 10000
    human_incoming_mit_lut[pct + 1] = CTX.clamp(
      10000 - (depth * hw.incoming_mitigation_span_bp) // 10000,
      hw.incoming_mitigation_min_bp,
      10000
    )
  end

  -- 9. 虚空虫潮三阶生物种姓基准战力表
  local cp = im.crisis_budget
  local swarm_castes = {}
  for cname, cdef in spairs(vs.castes) do
    local comp_power = cdef.firepower_milli
      + (cdef.armor_milli // cp.hull_power_armor_div)
      + (cdef.max_hp_milli // cp.hull_power_hp_div)
    swarm_castes[cname] = {
      unscaled_composite_power = comp_power,
      armor_milli = cdef.armor_milli,
      firepower_milli = cdef.firepower_milli,
      kinetic_firepower_milli = cdef.kinetic_firepower_milli,
      thermal_firepower_milli = cdef.thermal_firepower_milli,
      missile_firepower_milli = cdef.missile_firepower_milli,
      pd_intercept_milli = cdef.pd_intercept_milli,
      penetration_milli = cdef.penetration_milli,
      max_hp_milli = cdef.max_hp_milli,
      accel_milli = cdef.accel_milli,
      evasion_bp = cdef.evasion_bp,
      kinetic_resist_bp = cdef.kinetic_resist_bp,
      thermal_resist_bp = cdef.thermal_resist_bp,
      doctrine = cdef.doctrine,
    }
  end

  -- 10. 四大野生阵营舰船规格、动态上限 (0..8 占领球 -> index 1..9) 与登陆参数烘焙表
  local bmod = wf.battleship_modifiers
  local wild_ships = {}
  for fid, fdef in spairs(wf.factions) do
    local cap_by_planets = {}
    for hp_cnt = 0, 8 do
      local c = fdef.ship_cap_base + fdef.ship_cap_per_planet * hp_cnt
      if c > fdef.ship_cap_max then
        c = fdef.ship_cap_max
      end
      cap_by_planets[hp_cnt + 1] = c
    end
    local ct = fdef.cruiser_template
    local bs_scale = fdef.battleship_scale_bp or bmod.stat_scale_bp
    local battleship_template = {
      armor = (ct.armor * bs_scale) // 10000,
      kin = (ct.kin * bs_scale) // 10000,
      thm = (ct.thm * bs_scale) // 10000,
      mis = (ct.mis * bs_scale) // 10000,
      pd = (ct.pd * bs_scale) // 10000,
      pen = (ct.pen * bmod.pen_scale_bp) // 10000,
      hp = (ct.hp * bs_scale) // 10000,
      accel = (ct.accel * bmod.accel_scale_bp) // 10000,
      ev = (ct.ev * bmod.evasion_pct) // 100,
      kres = ct.kres,
      tres = ct.tres,
      ew = ct.ew,
      doctrine = ct.doctrine,
    }
    wild_ships[fid] = {
      corvette_cost = fdef.corvette_cost,
      cruiser_cost = fdef.cruiser_cost,
      max_held_planets = fdef.max_held_planets,
      dynamic_ship_caps = cap_by_planets,
      corvette_template = fdef.corvette_template,
      cruiser_template = fdef.cruiser_template,
      battleship_template = battleship_template,
      salvage_bom = fdef.salvage_bom,
      ship_garrison_per_scale = fdef.ship_garrison_per_scale,
      boarding_wave_per_scale = fdef.boarding_wave_per_scale,
      landing_stock_cost = fdef.landing_stock_cost,
      landing_units = fdef.landing_units,
    }
  end

  return {
    naval = {
      readiness_x2_bp = readiness_x2_bp,
      wounded_focus_bonus = wounded_focus_bonus,
      crowding_phi_bp = crowding_phi_bp,
      heavy_armor_deflect = cf.heavy_armor_deflect,
      evasion_min_hit_bp = cf.regional_damage_and_malfunction.evasion_min_hit_bp,
      movement = nr.movement_and_logistics,
      combat = nr.naval_combat,
      commands_and_diplomacy = nr.commands_and_diplomacy,
      blueprint_processes = nr.blueprint_processes,
      hull_baselines = nr.hull_baselines,
      blueprint_engineering = nr.blueprint_engineering,
    },
    regional = {
      shell_breach_matrix = shell_breach_matrix,
      shell_occlusion_absorb_bp = rc.shell_occlusion_absorb_bp,
      subsys_accel_lut = subsys_accel_lut,
      subsys_duty_lut = subsys_duty_lut,
      subsys_acc_lut = subsys_acc_lut,
      thresholds = {
        max_integrity_bp = rc.max_integrity_bp,
        thruster_immobilized_bp = rc.thruster_immobilized_bp,
        pd_airlock_breach_bp = rc.pd_airlock_breach_bp,
        pd_airlock_breach_with_cells_bp = rc.pd_airlock_breach_with_cells_bp,
        limp_home_subsystem_bp = rc.limp_home_subsystem_bp,
        limp_home_hp_bp = rc.limp_home_hp_bp,
        portless_starvation_collapse_days = rc.portless_starvation_collapse_days,
      },
      subsystem_curves = sc,
      keel_and_hull = rc.keel_and_hull,
      ray_and_decompression = rc.ray_and_decompression,
      dockyard_and_exile = rc.dockyard_and_exile,
    },
    boarding = {
      compartment_topology = bg.compartment_topology,
      shuttle_and_pd = spd,
      pd_loss_t1 = pd_loss_t1,
      pd_loss_t2 = pd_loss_t2,
      pd_loss_t3 = pd_loss_t3,
      pd_loss_step = 2,
      corridor_combat = bg.corridor_combat,
      boarding_tactics = cf.boarding_tactics,
      emergency_actions = bg.emergency_actions,
      prisoners_and_reverse_engineering = bg.prisoners_and_reverse_engineering,
      bio_excision = cf.bio_excision,
    },
    ground = {
      fort_def_power_lut = fort_def_power_lut,
      fort_def_stat_lut = fort_def_stat_lut,
      rules = gw,
    },
    intel_mob = {
      wild_capture_evac_loss_bp = im.force_transfer.wild_capture_evac_loss_bp,
      mobilization = im.mobilization,
      occupation = im.occupation,
      bio_excision = cf.bio_excision,
      intel_lab = cf.intel_lab_and_sharing,
      human_intel = {
        min_active_depth_bp = hw.min_active_depth_bp,
        classify_min_depth_bp = hw.classify_min_depth_bp,
        classify_missile_bp = 3200,
        classify_thermal_bp = 3500,
        classify_kinetic_bp = 4500,
        classify_heavy_armor_bp = 4000,
        smooth_old_weight_pct = hw.smooth_old_weight_pct,
        smooth_new_weight_pct = hw.smooth_new_weight_pct,
        swarm_round_base_depth_gain = hw.swarm_round_base_depth_gain,
        swarm_round_kill_depth_gain = hw.swarm_round_kill_depth_gain,
        swarm_round_loss_depth_gain = hw.swarm_round_loss_depth_gain,
        swarm_round_depth_cap = hw.swarm_round_depth_cap,
        swarm_global_share_pct = hw.swarm_global_share_pct,
        swarm_global_min_gain = hw.swarm_global_min_gain,
        human_round_base_depth_gain = hw.human_round_base_depth_gain,
        human_round_kill_depth_gain = hw.human_round_kill_depth_gain,
        human_round_loss_depth_gain = hw.human_round_loss_depth_gain,
        human_round_depth_cap = hw.human_round_depth_cap,
        resist_asymmetry_threshold_bp = hw.resist_asymmetry_threshold_bp,
        thin_pd_threshold_bp = hw.thin_pd_threshold_bp,
        max_volley_mult_bp = hw.max_volley_mult_bp,
        asym_primary_add_lut = asym_primary_add_lut,
        asym_missile_add_lut = asym_missile_add_lut,
        balanced_cal_add_lut = balanced_cal_add_lut,
        thin_pd_mis_add_lut = thin_pd_mis_add_lut,
        incoming_mit_lut = human_incoming_mit_lut,
      },
    },
    wild_interactions = {
      enclave_capture_mat_char_bp = wf.interactions.enclave_capture_mat_char_bp,
      enclave_capture_frontier_work_milli = wf.interactions.enclave_capture_frontier_work_cr * 1000,
    },
    swarm_castes = swarm_castes,
    swarm_daily = {
      threat = tm,
      proximity = proximity,
      tremor_lead_months = vs.tremor_lead_months,
      brood_wave_biomass_cost = vs.brood_wave_biomass_cost,
      max_active_ships = vs.max_active_ships,
      max_waves_per_cycle = vs.max_waves_per_cycle,
      brood_counts = vs.brood_counts,
      replication_pacing = vs.replication_pacing,
      harvest = vs.harvest_and_metabolism,
      brood_routing = vs.brood_routing,
      hull_caps = vs.caste_hull_caps,
    },
    wild_ships = wild_ships,
    crisis_power = cp,
  }
end

return M
