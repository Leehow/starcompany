-- StarCompany V2 深空盲盒奇遇四类拓扑结算与远航世家特许金/IAS-2会计/研改/拍卖策略脚本 (`scripts/v2/world/blind_box_and_voyagers.lua`)
-- 100% 纯整数确定性（零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`）。

local M = {}

local function mul_bp_floor(raw, bp)
  return (raw * bp) // 10000
end

local function bb_root()
  if DATA and DATA.world and DATA.world.voyagers_blindbox_rebellion
    and DATA.world.voyagers_blindbox_rebellion.blind_box
  then
    return DATA.world.voyagers_blindbox_rebellion.blind_box
  end
  return {}
end

local function bb_cfg(key, fallback)
  local r = bb_root()
  if r[key] ~= nil then
    return r[key]
  end
  return fallback
end

local function voy_root()
  if DATA and DATA.world and DATA.world.voyagers_blindbox_rebellion
    and DATA.world.voyagers_blindbox_rebellion.voyagers
  then
    return DATA.world.voyagers_blindbox_rebellion.voyagers
  end
  return {}
end

local function voy_cfg(key, fallback)
  local r = voy_root()
  if r[key] ~= nil then
    return r[key]
  end
  return fallback
end

-- 1. 深空盲盒 5 元组（航线偏远度、船货总值、热辐射、船体自引力质量、传感器评分）确定性权重公式
-- 与 `formulas/baked_governance.lua::blind_box_daily` 及 `blind_box::encounter_weights` 保持 100% 同源数学等价。
function M.roll_encounter_weights(ctx)
  local bbr = bb_root()
  local wcfg = bbr.weights or {}
  local sigcfg = bbr.signature or {}
  local remote = CTX.clamp(ctx.route_remoteness_bp or 0, 0, 10000)
  local min_rem = bb_cfg("min_remoteness_bp", 2500)
  if remote < min_rem then
    return {
      safe_weight = wcfg.safe_below_min_weight or 100000,
      pirate_weight = 0,
      leviathan_weight = 0,
      derelict_weight = 0,
      storm_weight = 0,
    }
  end

  local val_cr = math.max(0, ctx.cargo_and_ship_value_cr or ctx.ship_and_cargo_value_cr or 0)
  local therm = math.max(0, ctx.thermal_signature_bp or ctx.thermal_signature_from_blocks or 0)
  local grav = math.max(0, ctx.self_gravity_mass or ctx.self_gravity_mass_from_blocks or 0)
  local min_sens = sigcfg.min_sensor_bp or 0
  local sens = CTX.clamp(math.max(0, ctx.sensor_rating_bp or 0), min_sens, 10000)

  local safe_base = math.max(1, bb_cfg("safe_passage_base_weight", 7200))
  local safe_target = wcfg.safe_scale_target or 96000
  local safe_ref = math.max(1, wcfg.safe_ref_base or 7200)
  local w_safe = (safe_base * safe_target) // safe_ref

  local function scale_archetype(raw, lo, hi, base_w, ref_w)
    local eff_hi = math.max(lo, hi)
    local scaled = (raw * remote) // 10000
    local clamped = CTX.clamp(scaled, lo, eff_hi)
    return (clamped * math.max(0, base_w)) // math.max(1, ref_w)
  end

  local pirate_raw = (wcfg.pirate_base_term or 260)
    + math.min(val_cr // math.max(1, wcfg.pirate_val_div_cr or 45), wcfg.pirate_val_cap or 1150)
  local lev_raw = (wcfg.lev_base_term or 35)
    + math.min(therm // math.max(1, wcfg.lev_therm_div or 1200), wcfg.lev_therm_cap or 1550)
    + math.min(grav // math.max(1, wcfg.lev_grav_div or 35000), wcfg.lev_grav_cap or 1850)
  local der_raw = (wcfg.der_base_term or 110)
    + ((sens * (wcfg.der_sensor_mult or 580)) // 10000)
  local storm_raw = (wcfg.storm_base_term or 180)
    + math.min(grav // math.max(1, wcfg.storm_grav_div or 140), wcfg.storm_grav_cap or 450)

  local w_pirate = scale_archetype(
    pirate_raw,
    wcfg.pirate_min or 45,
    wcfg.pirate_max or 1400,
    bb_cfg("pirate_base_weight", 950),
    wcfg.pirate_ref_base or 950
  )
  local w_lev = scale_archetype(
    lev_raw,
    wcfg.lev_min or 20,
    wcfg.lev_max or 3200,
    bb_cfg("leviathan_base_weight", 750),
    wcfg.lev_ref_base or 750
  )
  local w_der = scale_archetype(
    der_raw,
    wcfg.der_min or 30,
    wcfg.der_max or 720,
    bb_cfg("derelict_base_weight", 600),
    wcfg.der_ref_base or 600
  )
  local w_storm = scale_archetype(
    storm_raw,
    wcfg.storm_min or 40,
    wcfg.storm_max or 680,
    bb_cfg("storm_base_weight", 500),
    wcfg.storm_ref_base or 500
  )

  return {
    safe_weight = w_safe,
    pirate_weight = w_pirate,
    leviathan_weight = w_lev,
    derelict_weight = w_der,
    storm_weight = w_storm,
  }
end

-- 2. AI 席位及真人超时兜底的深空盲盒战术决策 (`choose_ai_anomaly_option`)
function M.choose_ai_anomaly_option(ctx)
  if ctx.has_vessel_profile == true then
    local dt = bb_root().detour or {}
    local max_util_cap = dt.ai_engage_max_edge_util_bp or 8800
    local min_outer = dt.ai_detour_min_outer_megabay or 2
    local armed = ((ctx.heavy_turret_cells or 0) + (ctx.point_defense_cells or 0) >= 2)
      and ((ctx.max_edge_util_bp or 0) <= max_util_cap)
    local has_biolab = (ctx.bio_lab_cells or 0) > 0
    if armed or has_biolab then
      return { option = "investigate_and_engage", risk_bp = 2800 }
    elseif (ctx.fuel_ok == true) and ((ctx.outer_open_megabay_cells or 0) >= min_outer) then
      return { option = "evasive_detour", risk_bp = 1200 }
    else
      return { option = "seal_bulkheads_and_brace", risk_bp = 2200 }
    end
  end

  local kind = ctx.fuzzy_hint or "unknown"
  local combat_bp = ctx.combat_readiness_bp or 5000
  local sensor_bp = ctx.sensor_rating_bp or 5000
  local speed_bp = ctx.evasion_speed_bp or 5000

  if kind == "pirate_boarding_ambush" then
    if combat_bp >= 6500 then
      return { option = "engage_and_board", risk_bp = 3500 }
    end
    return { option = "evade_full_burn", risk_bp = 2000 }
  elseif kind == "void_leviathan_impact" then
    if speed_bp >= 6000 then
      return { option = "evade_full_burn", risk_bp = 2200 }
    end
    return { option = "shield_brace", risk_bp = 3200 }
  elseif kind == "ancient_derelict_ghost_ark" then
    if sensor_bp >= 5500 then
      return { option = "salvage_and_sample", risk_bp = 2800 }
    end
    return { option = "cautious_scan", risk_bp = 1200 }
  else
    return { option = "shield_brace", risk_bp = 2400 }
  end
end

local function chassis_scale_index(chassis)
  if chassis == "small" then
    return 1
  elseif chassis == "medium" then
    return 2
  elseif chassis == "capital" then
    return 3
  else
    return 4
  end
end

local function relic_work_milli(kind, bio_lab_catalyzed)
  local rs = bb_root().relic_samples or {}
  local base_cr = 280
  if kind == "leviathan_bio_lattice" then
    base_cr = rs.leviathan_bio_lattice_work_cr or 320
  elseif kind == "exotic_gravity_marrow" then
    base_cr = rs.exotic_gravity_marrow_work_cr or 360
  elseif kind == "ancient_fire_control_core" then
    base_cr = rs.ancient_fire_control_core_work_cr or 300
  else
    base_cr = rs.exotic_radiation_flux_sample_work_cr or 280
  end
  local raw = base_cr * 1000
  if bio_lab_catalyzed then
    return CTX.mul_bp(raw, rs.bio_lab_catalyze_mult_bp or 12500)
  end
  return raw
end

-- 3. 四类深空盲盒奇遇（海盗接舷、星空巨兽撞击、远古幽灵方舟、异星辐射引力风暴）完整拓扑结算公式
function M.resolve_anomaly_outcome(ctx)
  local ar = bb_root().archetype_resolution or {}
  local archetype = ctx.archetype or "pirate_boarding_ambush"
  local brace_mode = ctx.brace_mode == true
  local chassis = ctx.chassis or "capital"
  local sidx = chassis_scale_index(chassis)

  local pd_cells = ctx.point_defense_cells or 0
  local turret_cells = ctx.heavy_turret_cells or 0
  local honey_cells = ctx.honeycomb_cells or 0
  local open_cells = ctx.open_megabay_cells or 0
  local outer_open_cells = ctx.outer_open_megabay_cells or 0
  local citadel_cells = ctx.citadel_vault_cells or 0
  local rad_cells = ctx.radiator_wing_cells or 0
  local bio_cells = ctx.bio_lab_cells or 0
  local marine_cells = ctx.marine_barracks_cells or 0
  local hangar_cells = ctx.shuttle_hangar_cells or 0
  local fc_cells = ctx.fire_control_cells or 0
  local empty_cells = ctx.empty_corridor_cells or 0
  local max_util_bp = ctx.max_edge_util_bp or 0

  local marines = math.max(0, ctx.embarked_marines or 0)
  local crew = math.max(0, ctx.embarked_naval_crew or 0)
  local civs = math.max(0, ctx.embarked_civilians or 0)

  local post_impact_util_bp = max_util_bp
  local dmg_bp = 0
  local raw_cas = 0
  local bounty_milli = 0
  local raid_loss_bp = 0
  local raid_loss_cap_milli = 0
  local loot = {}
  local relic_kind = ""
  local bio_catalyzed = false
  local outcome_tag = ""

  if archetype == "pirate_boarding_ambush" then
    local pc = ar.pirate or {}
    local pd_shield = pd_cells * (pc.pd_cell_score or 1650) + turret_cells * (pc.heavy_turret_score or 850)
    local corr_raw = honey_cells * (pc.honeycomb_score or 1250) + marine_cells * (pc.marine_barracks_score or 2400)
    local corr_pen = outer_open_cells * (pc.outer_megabay_pen or 850) + empty_cells * (pc.empty_corridor_pen or 1100)
    local corr_def = math.max(0, corr_raw - corr_pen)
    local m_bonus = CTX.clamp(
      (math.min(marines, pc.marine_cap_persons or 40000) * (pc.marine_score_num or 2500))
        // math.max(1, pc.marine_score_den or 5000),
      0,
      pc.marine_score_cap or 3500
    )
    local b_bonus = 0
    if brace_mode then
      b_bonus = pc.brace_bonus or 1800
    end
    local total_def = (pc.base_def_score or 3200) + pd_shield + corr_def + m_bonus + b_bonus
    local repelled = total_def >= (pc.repel_threshold or 6200)

    if repelled then
      outcome_tag = "repelled"
      if brace_mode then
        dmg_bp = pc.dmg_repelled_brace_bp or 220
      else
        dmg_bp = pc.dmg_repelled_engage_bp or 380
      end
      raw_cas = (crew + marines) // math.max(1, pc.cas_repelled_div or 140)
    else
      outcome_tag = "breached"
      if brace_mode then
        dmg_bp = pc.dmg_breached_brace_bp or 850
      else
        dmg_bp = pc.dmg_breached_engage_bp or 1650
      end
      raw_cas = (crew + marines + (civs // math.max(1, pc.cas_breached_civ_div or 8)))
        // math.max(1, pc.cas_breached_div or 32)
    end
    if bio_cells > 0 then
      raw_cas = (raw_cas * (pc.biolab_cas_keep_pct or 55)) // 100
    end
    if brace_mode then
      raw_cas = (raw_cas * (pc.brace_cas_keep_pct or 45)) // 100
    end

    if repelled and (not brace_mode) then
      local mults = pc.scale_mults or { 1, 2, 4, 7 }
      local sm = mults[sidx] or 4
      local loot_tbl = pc.contraband_loot or { { "rare_gas", 14 }, { "luxury_goods", 10 }, { "alloys", 18 } }
      for i = 1, #loot_tbl do
        local entry = loot_tbl[i]
        loot[#loot + 1] = { entry[1], (entry[2] * sm) * 1000 }
      end
      bounty_milli = ((pc.bounty_base_cr or 180) * sm) * 1000
    elseif (not repelled) and (not brace_mode) then
      raid_loss_bp = pc.raid_loss_bp or 250
      raid_loss_cap_milli = (pc.raid_loss_cap_cr or 220) * 1000
    end
  elseif archetype == "void_leviathan_impact" then
    local lc = ar.leviathan or {}
    local keel = ctx.keel_material or "standard_steel"
    local keel_rel = 0
    if keel == "carbon_nano_keel" then
      keel_rel = lc.keel_carbon_relief_bp or 1850
    elseif keel == "inertial_gravity_mesh" then
      keel_rel = lc.keel_gravity_mesh_relief_bp or 3100
    end
    if ctx.reinforce_steel_girders == true then
      keel_rel = keel_rel + (lc.girder_relief_bp or 750)
    end
    local honey_rel = math.min(honey_cells, lc.honeycomb_cap_cells or 6) * (lc.honeycomb_cell_relief_bp or 420)
    local outer_pen = math.min(outer_open_cells, lc.outer_megabay_cap_cells or 6) * (lc.outer_megabay_cell_pen_bp or 980)
    local b_rel = 0
    if brace_mode then
      b_rel = lc.brace_relief_bp or 900
    end
    local surge = math.max(
      lc.min_surge_bp or 350,
      (lc.base_surge_bp or 2900) + outer_pen - keel_rel - honey_rel - b_rel
    )
    post_impact_util_bp = max_util_bp + surge
    local shrugged = (post_impact_util_bp <= (lc.shrug_util_threshold_bp or 9600)) and (outer_open_cells == 0)

    if shrugged then
      outcome_tag = "shrugged_off"
      dmg_bp = lc.dmg_shrugged_bp or 210
      raw_cas = 0
    else
      outcome_tag = "sheared"
      local over_bp = math.max(0, post_impact_util_bp - (lc.dmg_over_floor_bp or 8500))
      local raw_dmg = (lc.dmg_base_bp or 950)
        + (over_bp // math.max(1, lc.dmg_over_div or 3))
        + outer_open_cells * (lc.dmg_outer_megabay_bp or 420)
      if brace_mode then
        dmg_bp = (raw_dmg * (lc.dmg_brace_keep_pct or 48)) // 100
      else
        dmg_bp = math.min(lc.dmg_max_bp or 3800, raw_dmg)
      end
      local onboard = crew + marines + civs
      local breach_factor = math.min(lc.cas_max_breach_factor or 5, 1 + outer_open_cells)
      raw_cas = math.max(lc.cas_min_persons or 2, (onboard * breach_factor) // math.max(1, lc.cas_div or 220))
    end
    if bio_cells > 0 then
      raw_cas = (raw_cas * (lc.biolab_cas_keep_pct or 50)) // 100
    end
    if brace_mode then
      raw_cas = (raw_cas * (lc.brace_cas_keep_pct or 45)) // 100
    end

    local defeated_guns = (not brace_mode) and (turret_cells >= (lc.guns_defeat_min_turrets or 2))
    local harv_bio = bio_cells > 0
    if defeated_guns or harv_bio then
      if harv_bio then
        relic_kind = "leviathan_bio_lattice"
        bio_catalyzed = true
      else
        relic_kind = "exotic_gravity_marrow"
        bio_catalyzed = false
      end
    end
  elseif archetype == "ancient_derelict_ghost_ark" then
    local dc = ar.derelict or {}
    if brace_mode then
      outcome_tag = "silent_pass"
      dmg_bp = 0
      raw_cas = 0
    else
      outcome_tag = "boarded"
      local hangar_mult = 10000
      if hangar_cells > 0 then
        hangar_mult = dc.hangar_loot_mult_bp or 13500
      end
      local mults = dc.scale_mults or { 1, 2, 4, 6 }
      local sm = mults[sidx] or 4
      local loot_tbl = dc.salvage_loot or { { "superconductors", 12 }, { "composites", 16 } }
      for i = 1, #loot_tbl do
        local entry = loot_tbl[i]
        local q_milli = CTX.mul_bp((entry[2] * sm) * 1000, hangar_mult)
        loot[#loot + 1] = { entry[1], q_milli }
      end
      if bio_cells > 0 then
        raw_cas = 0
      else
        local pool = math.max(crew, marines + (civs // math.max(1, dc.pathogen_civ_div or 10)))
        raw_cas = math.max(dc.pathogen_min_cas or 3, pool // math.max(1, dc.pathogen_cas_div or 45))
      end
      dmg_bp = dc.base_dmg_bp or 160
      relic_kind = "ancient_fire_control_core"
      bio_catalyzed = (bio_cells > 0)
    end
  else
    local sc = ar.storm or {}
    local b_bonus = 0
    if brace_mode then
      b_bonus = sc.brace_bonus or 1800
    end
    local shield_score = citadel_cells * (sc.citadel_score or 1500)
      + rad_cells * (sc.radiator_score or 1350)
      + honey_cells * (sc.honeycomb_score or 850)
      + bio_cells * (sc.biolab_score or 1600)
      + b_bonus
    local exp_pen = open_cells * (sc.open_megabay_pen or 1150)
      + empty_cells * (sc.empty_corridor_pen or 900)
    local buffered = shield_score >= (exp_pen + (sc.buffer_margin or 3200))

    if buffered then
      outcome_tag = "buffered"
      dmg_bp = sc.dmg_buffered_bp or 180
      raw_cas = 0
    else
      outcome_tag = "penetrated"
      if brace_mode then
        dmg_bp = sc.dmg_brace_bp or 620
      else
        dmg_bp = sc.dmg_engage_bp or 1280
      end
      local onboard = crew + marines + civs
      raw_cas = math.max(sc.cas_min_persons or 2, (onboard * (1 + open_cells)) // math.max(1, sc.cas_div or 180))
    end
    if bio_cells > 0 then
      raw_cas = (raw_cas * (sc.biolab_cas_keep_pct or 30)) // 100
    end
    if brace_mode then
      raw_cas = (raw_cas * (sc.brace_cas_keep_pct or 45)) // 100
    end
    if (not brace_mode) and (fc_cells > 0 or bio_cells > 0) then
      relic_kind = "exotic_radiation_flux_sample"
      bio_catalyzed = (bio_cells > 0)
    end
  end

  local rw_milli = 0
  if relic_kind ~= "" then
    rw_milli = relic_work_milli(relic_kind, bio_catalyzed)
  end

  return {
    outcome_tag = outcome_tag,
    post_impact_util_bp = post_impact_util_bp,
    damage_bp = math.min(ar.max_hull_damage_bp or 8500, dmg_bp),
    max_survivable_casualty_pct = ar.max_survivable_casualty_pct or 35,
    raw_casualties = raw_cas,
    bounty_milli = bounty_milli,
    raid_loss_bp = raid_loss_bp,
    raid_loss_cap_milli = raid_loss_cap_milli,
    physical_loot = loot,
    relic_kind = relic_kind,
    relic_work_milli = rw_milli,
    bio_lab_catalyzed = bio_catalyzed,
  }
end

-- 4. 深空盲盒珍稀科研样本兑换公式 (`redeem_relic_sample`)
function M.redeem_relic_sample(ctx)
  local rs = bb_root().relic_samples or {}
  local base_milli = math.max(0, ctx.rd_work_bonus_milli or 300000)
  local eff_milli = base_milli
  if ctx.is_recommended_frontier == true then
    eff_milli = CTX.mul_bp(base_milli, rs.recommended_synergy_mult_bp or 13500)
  end
  local add_fom_bp = ((eff_milli // 1000) * (rs.fom_gain_num or 18)) // math.max(1, rs.fom_gain_den or 10)
  return {
    effective_work_milli = eff_milli,
    add_fom_bp = add_fom_bp,
    empirical_samples_add = rs.empirical_samples_add or 6,
    law_precision_add_bp = rs.law_precision_add_bp or 950,
    mat_char_add_bp = rs.mat_char_add_bp or 1100,
    active_rd_proj_add_milli = (rs.active_rd_proj_add_cr or 55) * 1000,
  }
end

-- 5. 远航行商世家下一轮 Block 迭代研改重点选择 (`choose_voyager_upgrade_focus`)
function M.choose_voyager_upgrade_focus(ctx)
  local hazards = ctx.recent_hazards or 0
  local avg_hops = ctx.avg_trade_hops or 4
  local cargo_util_bp = ctx.cargo_util_bp or 7000
  local sensor_bp = ctx.sensor_rating_bp or 5000

  if hazards >= 2 then
    return { focus = "point_defense_firepower" }
  elseif avg_hops >= 6 then
    return { focus = "propulsion_delta_v" }
  elseif cargo_util_bp >= 8200 then
    return { focus = "cargo_and_hold" }
  elseif sensor_bp < 6500 then
    return { focus = "deep_space_sensor_bio" }
  elseif ctx.next_block ~= nil then
    local cycle = (math.max(2, ctx.next_block) - 2) % 4
    if cycle == 0 then
      return { focus = "propulsion_delta_v" }
    elseif cycle == 1 then
      return { focus = "point_defense_firepower" }
    elseif cycle == 2 then
      return { focus = "cargo_and_hold" }
    else
      return { focus = "deep_space_sensor_bio" }
    end
  else
    return { focus = "propulsion_delta_v" }
  end
end

local function charter_fee_milli_inner(due_bp)
  local min_due = voy_cfg("min_voyage_due_bp", 1500)
  local max_due = voy_cfg("max_voyage_due_bp", 5500)
  local base_cr = voy_cfg("charter_fee_base_cr", 350)
  local span_cr = voy_cfg("charter_fee_span_cr", 450)
  local span = math.max(1, max_due - min_due)
  local weight_bp = (CTX.clamp(max_due - due_bp, 0, span) * 10000) // span
  return base_cr * 1000 + mul_bp_floor(span_cr * 1000, weight_bp)
end

-- 6. 星海行商皇状特许金与价目表 (`compute_voyage_charter_fee`)
function M.compute_voyage_charter_fee(ctx)
  local min_due = voy_cfg("min_voyage_due_bp", 1500)
  local max_due = voy_cfg("max_voyage_due_bp", 5500)
  local def_due = voy_cfg("default_voyage_due_bp", 2500)
  local due_bp = ctx.voyage_due_bp or def_due
  local fee_milli = charter_fee_milli_inner(due_bp)

  if ctx.include_schedule == true then
    local raw_bps = voy_cfg("schedule_due_bps", { 1500, 2000, 2500, 3000, 3500, 4500, 5500 })
    local cands = { min_due, def_due, max_due }
    for i = 1, #raw_bps do
      cands[#cands + 1] = raw_bps[i]
    end
    local pairs_out = {}
    local seen = {}
    for i = 1, #cands do
      local bp = cands[i]
      if bp >= min_due and bp <= max_due and not seen[bp] then
        seen[bp] = true
        pairs_out[#pairs_out + 1] = { bp, charter_fee_milli_inner(bp) }
      end
    end
    return {
      fee_milli = fee_milli,
      schedule = pairs_out,
    }
  end

  return { fee_milli = fee_milli }
end

-- 7. IAS-2 加权平均结转亏损与月度皇状净利贡税核算 (`evaluate_voyager_monthly_accounting`)
function M.evaluate_voyager_monthly_accounting(ctx)
  local p_raw = (ctx.sales_revenue_milli or 0)
    - (ctx.cogs_sold_milli or 0)
    - (ctx.opex_milli or 0)
    - (ctx.confirmed_cargo_loss_milli or 0)
  local prev_lc = math.max(0, ctx.prev_loss_carry_milli or 0)
  local due_bp = math.max(0, ctx.voyage_due_bp or 2500)

  local new_lc = prev_lc
  local taxable_milli = 0
  local due_milli = 0
  if p_raw < 0 then
    new_lc = prev_lc + (-p_raw)
  else
    local offset = math.min(p_raw, prev_lc)
    taxable_milli = p_raw - offset
    new_lc = prev_lc - offset
    due_milli = mul_bp_floor(taxable_milli, due_bp)
  end

  local ea = voy_root().emergence_and_auction or {}
  return {
    net_profit_milli = p_raw,
    new_loss_carry_milli = new_lc,
    taxable_profit_milli = taxable_milli,
    due_milli = due_milli,
    distressed_enter_nav_milli = (ea.distressed_enter_nav_cr or 120) * 1000,
    distressed_recover_cash_milli = (ea.distressed_recover_cash_cr or 350) * 1000,
  }
end

-- 8. 远航世家深空研发奖励与进坞 Block 迭代属性升级倍率 (`evaluate_voyager_rd_and_drydock_upgrade`)
function M.evaluate_voyager_rd_and_drydock_upgrade(ctx)
  local rd = voy_root().rd_and_drydock or {}
  local op = ctx.op or "drydock_specs"

  if op == "blind_box_rd" then
    local base_pts = rd.blind_box_base_pts or 45
    if ctx.relic_dropped == true then
      base_pts = rd.blind_box_relic_pts or 75
    end
    if ctx.is_ancient_or_leviathan == true then
      base_pts = base_pts + (rd.blind_box_ancient_bonus_pts or 10)
    end
    local mult_bp = math.max(10000, ctx.flagship_rd_mult_bp or 10000)
    local gained = math.max(1, (base_pts * mult_bp) // 10000)
    return { gained_rd_points = gained }
  else
    local focus = ctx.focus or "propulsion_delta_v"
    local dv = ctx.delta_v_milli or 0
    local acc = ctx.accel_milli or 0
    local fp = ctx.firepower_milli or 0
    local pd = ctx.pd_intercept_milli or 0
    local ew = ctx.ew_power_bp or 0
    local dc = ctx.damage_control_bp or 0
    local cargo = ctx.cargo_cap_milli or 0
    local rel = ctx.reliability_bp or 9000

    if focus == "propulsion_delta_v" then
      dv = (dv * (rd.propulsion_dv_mult_bp or 11400)) // 10000
      acc = (acc * (rd.propulsion_accel_mult_bp or 11000)) // 10000
    elseif focus == "point_defense_firepower" then
      fp = math.max(fp + (rd.pd_fp_min_add_milli or 8000), (fp * (rd.pd_fp_mult_bp or 11600)) // 10000)
      pd = math.max(pd + (rd.pd_intercept_min_add_milli or 6000), (pd * (rd.pd_intercept_mult_bp or 11800)) // 10000)
      ew = math.min(rd.pd_ew_cap_bp or 4900, ew + (rd.pd_ew_add_bp or 350))
    elseif focus == "cargo_and_hold" then
      cargo = math.max(cargo + (rd.cargo_min_add_milli or 25000), (cargo * (rd.cargo_mult_bp or 11500)) // 10000)
      rel = math.min(rd.cargo_rel_cap_bp or 9950, rel + (rd.cargo_rel_add_bp or 180))
    else
      dv = (dv * (rd.sensor_dv_mult_bp or 11000)) // 10000
      ew = math.min(rd.sensor_ew_cap_bp or 4950, ew + (rd.sensor_ew_add_bp or 500))
      dc = math.min(rd.sensor_dc_cap_bp or 4900, dc + (rd.sensor_dc_add_bp or 400))
    end

    local berth_cr = rd.capital_berth_fee_cr or 150
    if ctx.is_titan == true then
      berth_cr = rd.titan_berth_fee_cr or 320
    end
    return {
      ws_install_fee_milli = (rd.ws_install_fee_cr or 140) * 1000,
      ws_cash_floor_milli = (rd.ws_cash_floor_cr or 3400) * 1000,
      berth_rental_fee_milli = berth_cr * 1000,
      berth_cash_floor_milli = (rd.berth_cash_floor_cr or 3300) * 1000,
      dock_wage_share_bp = rd.dock_wage_share_bp or 4500,
      delta_v_milli = dv,
      accel_milli = acc,
      firepower_milli = fp,
      pd_intercept_milli = pd,
      ew_power_bp = ew,
      damage_control_bp = dc,
      cargo_cap_milli = cargo,
      reliability_bp = rel,
    }
  end
end

-- 9. 七文明远航世家涌现、泰坦/游商悬赏定价、内部重装与破产司法拍卖竞价 (`evaluate_voyager_emergence_and_auction`)
function M.evaluate_voyager_emergence_and_auction(ctx)
  local v = voy_root()
  local ea = v.emergence_and_auction or {}
  local fr = v.fitout_refit or {}
  local op = ctx.op or "emergence"

  if op == "emergence" then
    return {
      refusal_cooldown_months = ea.refusal_cooldown_months or 6,
      ai_emerge_min_month = ea.ai_emerge_min_month or 36,
      max_galaxy_active = ea.max_galaxy_active or 6,
      hh_surplus_mult = ea.hh_surplus_mult or 3,
      endow_extra_milli = (ea.endow_extra_cr or 600) * 1000,
      titan_offer_min_milli = (ea.titan_offer_min_cr or 11500) * 1000,
      titan_offer_max_milli = (ea.titan_offer_max_cr or 14200) * 1000,
      nomad_offer_markup_bp = ea.nomad_offer_markup_bp or 11200,
      nomad_offer_min_milli = (ea.nomad_offer_min_cr or 4800) * 1000,
      nomad_offer_floor_milli = (ea.nomad_offer_floor_cr or 3500) * 1000,
      advance_share_bp = v.advance_share_bp or 7500,
      fitout_base_profit_req_milli = (fr.base_profit_req_cr or 600) * 1000,
      fitout_step_profit_req_milli = (fr.step_profit_req_cr or 900) * 1000,
      fitout_max_upgrades = fr.max_upgrades or 3,
      fitout_refit_fee_milli = (fr.refit_fee_cr or 480) * 1000,
      fitout_extra_cash_buffer_milli = (fr.extra_cash_buffer_cr or 900) * 1000,
      fitout_min_nav_milli = (fr.min_nav_cr or 2600) * 1000,
      fitout_labor_share_bp = fr.labor_share_bp or 4200,
    }
  else
    -- auction valuation across real funded NomadGuilds, Corp, and Polity
    local nomads = ctx.nomad_balances or {}
    local best_bid_milli = 0
    local best_kind = "escheat"
    local best_id = ""

    local n_res = (ea.auction_nomad_reserve_cr or 2000) * 1000
    local n_cap = (ea.auction_nomad_cap_cr or 2200) * 1000
    local min_bid = (ea.auction_min_bid_cr or 450) * 1000

    for i = 1, #nomads do
      local nb = nomads[i]
      local spare = math.max(0, (nb.balance_milli or 0) - n_res)
      local bid = math.min(spare, n_cap)
      if bid >= min_bid and bid > best_bid_milli then
        best_bid_milli = bid
        best_kind = "nomad"
        best_id = nb.guild_id or ""
      end
    end

    if ctx.corp_eligible == true then
      local c_spare = math.max(0, (ctx.corp_balance_milli or 0) - (ea.auction_corp_reserve_cr or 2500) * 1000)
      local c_bid = math.min(c_spare, (ea.auction_corp_cap_cr or 2000) * 1000)
      if c_bid >= min_bid and c_bid > best_bid_milli then
        best_bid_milli = c_bid
        best_kind = "corp"
        best_id = ctx.corp_id or ""
      end
    end

    local p_spare = math.max(0, (ctx.polity_balance_milli or 0) - (ea.auction_polity_reserve_cr or 1200) * 1000)
    local p_bid = math.min(p_spare, (ea.auction_polity_cap_cr or 1800) * 1000)
    local p_min = (ea.auction_polity_min_bid_cr or 300) * 1000
    if p_bid >= p_min and p_bid > best_bid_milli then
      best_bid_milli = p_bid
      best_kind = "polity"
      best_id = ctx.polity_id or ""
    end

    return {
      winner_kind = best_kind,
      winner_id = best_id,
      winning_bid_milli = best_bid_milli,
    }
  end
end

return M
