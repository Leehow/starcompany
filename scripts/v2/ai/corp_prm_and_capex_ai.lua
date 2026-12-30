-- StarCompany V2 造船巨企 PRM+ 非传递克制船体架构师、产线资本开支与 6 域比较优势科研/专利/供应商博弈脚本
-- (`scripts/v2/ai/corp_prm_and_capex_ai.lua`)
-- 严守契约：
-- 1. 全部 20 套 (5 学说 x 4 船壳) 积木舰船模板、学说分类阈值、情报折叠权重、产线/船台扩容阈值与 6 域比较优势参数
--    均读取自 `DATA.ai.corp_doctrine_templates`、`DATA.ai.prm_and_pricing` 与 `DATA.ai.weights`；
-- 2. 严格 `vtruth` 隔离：绝不读取隐藏物理真值或竞争对手私有未展示草稿蓝图；
-- 3. 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`/`next`、禁可变上值 (`OP_SETUPVAL`)。

local M = {}

local DOCTRINE_ORDER = {
  "spinal_kinetic_kiter",
  "honeycomb_pd_wall",
  "boarding_assault_carrier",
  "anti_swarm_thermal_sweeper",
  "armed_logistics_ark",
}

local FRONTIER_ORDER = {
  "keel_gravity_materials",
  "magnetic_torch_propulsion",
  "thermal_superconductors",
  "fire_control_supercomputing",
  "heavy_naval_ordnance",
  "closed_loop_biosphere",
  "spacetime_fold_and_comms",
}

local NANO_PER_BP = 1000000000
local RAW_SHARE_TO_NANO = 100000

local function trunc_div(a, b)
  if b == 0 then
    return 0
  end
  if b < 0 then
    a = -a
    b = -b
  end
  if a >= 0 then
    return a // b
  end
  return -((-a) // b)
end

local function mul_bp_floor(a, b)
  return (a * b) // 10000
end

-- 1. 积木布局学说拓扑分类 (`classify_layout_doctrine`)
function M.classify_layout_doctrine(ctx)
  local cls = DATA.ai.corp_doctrine_templates.classification_rules
  local heavy_guns = ctx.heavy_guns or 0
  local pd_cells = ctx.pd_cells or 0
  local radiator_cells = ctx.radiator_cells or 0
  local honeycomb_cells = ctx.honeycomb_cells or 0
  local hangar_cells = ctx.hangar_cells or 0
  local marine_cells = ctx.marine_cells or 0
  local hospital_cells = ctx.hospital_cells or 0
  local fire_ctrl_cells = ctx.fire_ctrl_cells or 0
  local cargo_refinery_cells = ctx.cargo_refinery_cells or 0
  local workshop_cells = ctx.workshop_cells or 0

  if cargo_refinery_cells >= cls.logistics_min_cargo_cells and cargo_refinery_cells >= heavy_guns + hangar_cells then
    return { doctrine = "armed_logistics_ark" }
  end
  if hangar_cells >= cls.carrier_min_hangar_cells
    and ((hangar_cells + marine_cells + hospital_cells >= cls.carrier_min_assault_total_cells) or heavy_guns == 0)
  then
    return { doctrine = "boarding_assault_carrier" }
  end
  if pd_cells >= cls.sweeper_min_pd_cells
    and (
      radiator_cells >= cls.sweeper_min_radiators_full
      or (radiator_cells >= cls.sweeper_min_radiators_light and honeycomb_cells == 0 and heavy_guns == 0)
    )
    and (workshop_cells >= 1 or radiator_cells >= honeycomb_cells)
  then
    return { doctrine = "anti_swarm_thermal_sweeper" }
  end
  if honeycomb_cells >= cls.pd_wall_min_honeycomb_a and pd_cells >= heavy_guns and fire_ctrl_cells == 0 then
    return { doctrine = "honeycomb_pd_wall" }
  end
  if pd_cells >= cls.pd_wall_min_pd_b and honeycomb_cells >= cls.pd_wall_min_honeycomb_b then
    return { doctrine = "honeycomb_pd_wall" }
  end
  return { doctrine = "spinal_kinetic_kiter" }
end

-- 2. 从 `corp_doctrine_templates.json` 合成 20 套积木舰船模板 (`synthesize_doctrine_template`)
function M.synthesize_doctrine_template(ctx)
  local cdoc = DATA.ai.corp_doctrine_templates
  local doc_key = ctx.doctrine or "spinal_kinetic_kiter"
  local chassis = ctx.chassis or "small"
  local doc_meta = cdoc.doctrines[doc_key] or cdoc.doctrines.spinal_kinetic_kiter
  local tpl_by_ch = cdoc.templates[doc_key] or cdoc.templates.spinal_kinetic_kiter
  local tpl = tpl_by_ch[chassis] or tpl_by_ch.small

  local has_gravity_mesh = (ctx.unlocked_inertial_gravity_mesh == true)
  local has_carbon_nano = (ctx.unlocked_carbon_nano_keel == true)
  local keel = "standard_steel"
  if has_gravity_mesh and (chassis == "capital" or chassis == "titan") then
    keel = "inertial_gravity_mesh"
  elseif has_carbon_nano or chassis == "titan" then
    keel = "carbon_nano_keel"
  end

  local desired_proc = doc_meta.desired_process or "proc_mil_spec"
  local proc_id = "proc_standard"
  if ctx.has_corp == true then
    local unlocked_procs = ctx.unlocked_processes or {}
    local desired_ok = false
    local mil_ok = false
    for i = 1, #unlocked_procs do
      if unlocked_procs[i] == desired_proc then
        desired_ok = true
      end
      if unlocked_procs[i] == "proc_mil_spec" then
        mil_ok = true
      end
    end
    if desired_ok then
      proc_id = desired_proc
    elseif mil_ok then
      proc_id = "proc_mil_spec"
    end
  end

  local src_blocks = tpl.blocks
  if ctx.span2_ok == true and tpl.span2_override_blocks and #tpl.span2_override_blocks > 0 then
    src_blocks = tpl.span2_override_blocks
  end

  local out_blocks = {}
  for i = 1, #src_blocks do
    local b = src_blocks[i]
    out_blocks[i] = {
      anchor_cell = b.anchor_cell,
      span_rows = b.span_rows,
      span_cols = b.span_cols,
      shell = b.shell,
      fitout = b.fitout,
    }
  end

  return {
    chassis = chassis,
    blocks = out_blocks,
    reinforce_steel_girders = false,
    keel_material = keel,
    material_family = doc_meta.material_family or "superalloy",
    process_id = proc_id,
    preferred_hull_class = tpl.preferred_hull_class,
  }
end

-- 3. 可观测敌情遥测向量折叠与归一化 (`fold_observed_threat_vector`)
function M.fold_observed_threat_vector(ctx)
  local tel = DATA.ai.corp_doctrine_templates.threat_telemetry
  local swarm_purged = (ctx.swarm_purged == true)

  local armor_acc = 0
  local board_acc = 0
  local wolf_acc = 0
  local hollow_acc = 0
  local kiter_acc = 0
  local thm_acc = 0
  local swarm_acc = 0
  local accel_sum = 0
  local tonnage_sum = 0

  -- 1) 可见敌方/中立太空实体舰船
  local ships = ctx.visible_ships or {}
  for i = 1, #ships do
    local s = ships[i]
    local mult = tel.neutral_visible_hostility_mult
    if s.is_swarm == true then
      mult = tel.swarm_hostility_mult
    elseif s.is_active_enemy == true then
      mult = tel.active_enemy_hostility_mult
    end
    local cmd_ton = (s.command_size or 1) * mult
    local accel = s.accel_milli or tel.min_observed_accel_milli
    if accel < tel.min_observed_accel_milli then accel = tel.min_observed_accel_milli end
    tonnage_sum = tonnage_sum + cmd_ton
    accel_sum = accel_sum + accel * cmd_ton

    if s.is_swarm_signature == true then
      swarm_acc = swarm_acc + cmd_ton * tel.swarm_ship_weight
    elseif s.has_layout == true then
      local hangars = s.hangars or 0
      local marines = s.marines or 0
      local open_bays = s.open_bays or 0
      local cargo_ind = s.cargo_ind or 0
      local total_cells = s.total_cells or tel.default_layout_cells
      if total_cells < 1 then total_cells = tel.default_layout_cells end
      local honeycomb = s.honeycomb_bays or 0
      local pd_bays = s.pd_bays or 0
      local radiators = s.radiators or 0
      local heavy_guns = s.heavy_guns or 0

      if hangars > 0 and (hangars + marines >= tel.board_min_cells) then
        board_acc = board_acc + cmd_ton * (tel.lego_board_base + (hangars + marines) * tel.lego_board_per_cell)
      end
      if (open_bays >= tel.hollow_min_bays or cargo_ind >= tel.hollow_min_bays) and s.is_med_or_larger == true and hangars == 0 then
        local hollow_ratio = (open_bays * tel.lego_hollow_ratio_scale) // total_cells
        hollow_acc = hollow_acc + cmd_ton * (tel.lego_hollow_base + hollow_ratio)
      end
      if honeycomb >= tel.armor_min_bays and pd_bays >= tel.screen_min_pd_bays then
        armor_acc = armor_acc + cmd_ton * (tel.lego_armor_base + (honeycomb + pd_bays) * tel.lego_armor_per_cell)
      end
      if radiators >= tel.thermal_min_radiators and pd_bays >= tel.screen_min_pd_bays and honeycomb <= tel.thermal_max_honeycomb then
        thm_acc = thm_acc + cmd_ton * tel.lego_thermal_weight
      end
      if heavy_guns >= tel.kiter_min_guns and pd_bays <= tel.kiter_max_pd_bays and open_bays == 0 then
        kiter_acc = kiter_acc + cmd_ton * (tel.lego_kiter_base + heavy_guns * tel.lego_kiter_per_gun)
      end
    else
      local fp_tot = s.fp_tot or 1
      if fp_tot < 1 then fp_tot = 1 end
      local kin_fp = s.kinetic_fp or 0
      local thm_fp = s.thermal_fp or 0
      local mis_fp = s.missile_fp or 0

      if s.is_assault_carrier_doc == true then
        board_acc = board_acc + cmd_ton * tel.spec_assault_carrier_weight
      end
      if (s.cargo_cap_milli or 0) > tel.hollow_cargo_limit_milli
        or (s.is_capital == true and (s.pd_intercept_milli or 0) < tel.hollow_pd_limit_milli and (s.damage_control_bp or 0) < tel.hollow_damage_control_limit_bp)
      then
        hollow_acc = hollow_acc + cmd_ton * tel.spec_hollow_weight
      end
      if s.is_small_screen == true
        and (((mis_fp * 100) // fp_tot >= tel.wolf_screen_missile_pct) or (s.evasion_bp or 0) >= tel.wolf_screen_evasion_bp or (s.accel_milli or 0) >= tel.wolf_screen_accel_milli)
      then
        wolf_acc = wolf_acc + cmd_ton * tel.spec_wolf_screen_weight
      elseif (mis_fp * 100) // fp_tot >= tel.wolf_heavy_missile_pct then
        wolf_acc = wolf_acc + cmd_ton * tel.spec_wolf_heavy_weight
      end

      if ((thm_fp * 100) // fp_tot >= tel.thermal_share_pct)
        or ((s.thermal_resist_bp or 0) >= tel.thermal_resist_min_bp and (s.pd_intercept_milli or 0) >= tel.thermal_pd_min_milli)
      then
        thm_acc = thm_acc + cmd_ton * tel.spec_thermal_weight
      elseif (s.kinetic_resist_bp or 0) >= tel.armor_kinetic_resist_bp
        and ((s.pd_intercept_milli or 0) >= tel.armor_pd_min_milli or (s.damage_control_bp or 0) >= tel.armor_damage_control_min_bp or (s.armor_milli or 0) >= tel.armor_thickness_min_milli)
      then
        armor_acc = armor_acc + cmd_ton * tel.spec_armor_weight
      elseif (s.penetration_milli or 0) >= tel.kiter_penetration_min_milli or ((kin_fp * 100) // fp_tot >= tel.kiter_kinetic_pct) then
        kiter_acc = kiter_acc + cmd_ton * tel.spec_kiter_weight
      else
        armor_acc = armor_acc + cmd_ton * tel.spec_fallback_armor_weight
      end
    end
  end

  -- 2) 活跃接舷跳帮战线
  local board_marines = ctx.active_boarding_marines or {}
  for i = 1, #board_marines do
    local m = board_marines[i]
    if m < tel.boarding_marine_min then
      m = tel.boarding_marine_min
    end
    board_acc = board_acc + m * tel.boarding_marine_mult
  end

  -- 3) 历史公开战报
  local reports = ctx.battle_reports or {}
  for i = 1, #reports do
    local r = reports[i]
    local age = r.age_days or 0
    local rec_w = tel.report_old_mult
    if age <= tel.recent_report_days then
      rec_w = tel.report_recent_90d_mult
    elseif age <= tel.mid_report_days then
      rec_w = tel.report_mid_360d_mult
    end
    local lost = r.client_ships_lost or 0
    local crew_lost = r.client_crew_lost or 0
    local rounds = r.rounds or 1
    local cnt = r.count or 1
    local intensity = (lost * tel.report_ship_lost_weight + rounds * tel.report_round_weight + cnt * tel.report_base_intensity) * rec_w

    local tag = r.archetype_tag or "armor"
    if tag == "swarm" then
      if not swarm_purged then
        swarm_acc = swarm_acc + intensity * tel.report_swarm_mult
      end
    elseif tag == "boarding" or crew_lost > (lost + 1) * tel.report_board_crew_per_ship then
      board_acc = board_acc + intensity * tel.report_board_mult
    elseif tag == "wolfpack" then
      wolf_acc = wolf_acc + intensity * tel.report_wolf_mult
    elseif tag == "kiter" then
      kiter_acc = kiter_acc + intensity * tel.report_kiter_mult
    elseif tag == "armor" then
      armor_acc = armor_acc + intensity * tel.report_armor_mult
    end
  end

  -- 4) 虫潮前兆引力震颤公开预警
  if ctx.tremor_warned == true and (not swarm_purged) then
    swarm_acc = swarm_acc + tel.tremor_log_swarm_bonus
  end

  -- 5) 残骸逆向与生物解剖情报档案
  local swarm_intels = ctx.client_swarm_intel_bp or {}
  if ctx.swarm_alive == true and (not swarm_purged) then
    for i = 1, #swarm_intels do
      local sb_val = swarm_intels[i]
      if sb_val >= tel.swarm_intel_min_bp then
        swarm_acc = swarm_acc + sb_val * tel.swarm_intel_mult
      end
    end
  end

  local dossiers = ctx.combat_intel_dossiers or {}
  for i = 1, #dossiers do
    local d = dossiers[i]
    local depth = d.intel_depth_bp or 0
    if depth >= tel.human_intel_min_bp then
      local w = depth * tel.human_intel_mult
      local rc = d.recommended_counter or ""
      if rc == "anti_missile_swarm" then
        wolf_acc = wolf_acc + w
      elseif rc == "anti_kinetic_heavy" then
        armor_acc = armor_acc + w
        kiter_acc = kiter_acc + (w // 2)
      elseif rc == "anti_thermal_beam" then
        thm_acc = thm_acc + w
      elseif rc == "anti_boarding_assault" then
        board_acc = board_acc + w
      elseif rc == "anti_bio_swarm_thermal_pd" and (not swarm_purged) then
        swarm_acc = swarm_acc + w * 2
      end
    end
  end

  local mil_sum = armor_acc + board_acc + wolf_acc + hollow_acc + kiter_acc + thm_acc + swarm_acc
  local peace_acc = 0
  if (ctx.has_active_enemies ~= true) and swarm_acc == 0 then
    if mil_sum == 0 then
      peace_acc = 10000
    else
      local raw_p = (ctx.open_commissions or 0) * tel.peace_commission_weight
        + (ctx.trade_pacts or 0) * tel.peace_trade_pact_weight
      local half_mil = mil_sum // 2
      if raw_p > half_mil then
        raw_p = half_mil
      end
      peace_acc = raw_p
    end
  end

  local grand = mil_sum + peace_acc
  if grand < 1 then grand = 1 end

  local avg_accel = tel.default_enemy_accel_milli
  if tonnage_sum > 0 then
    avg_accel = CTX.clamp(accel_sum // tonnage_sum, tel.min_observed_accel_milli, tel.max_observed_accel_milli)
  end

  return {
    total_observed_threat_power = tonnage_sum,
    heavy_armor_pd_share_bp = CTX.clamp((armor_acc * 10000) // grand, 0, 10000),
    boarding_assault_share_bp = CTX.clamp((board_acc * 10000) // grand, 0, 10000),
    missile_wolfpack_share_bp = CTX.clamp((wolf_acc * 10000) // grand, 0, 10000),
    hollow_megabay_capital_share_bp = CTX.clamp((hollow_acc * 10000) // grand, 0, 10000),
    spinal_kinetic_share_bp = CTX.clamp((kiter_acc * 10000) // grand, 0, 10000),
    thermal_sweeper_share_bp = CTX.clamp((thm_acc * 10000) // grand, 0, 10000),
    bio_swarm_share_bp = CTX.clamp((swarm_acc * 10000) // grand, 0, 10000),
    avg_enemy_accel_milli = avg_accel,
    peacetime_logistics_opportunity_bp = CTX.clamp((peace_acc * 10000) // grand, 0, 10000),
  }
end

-- 4. 本企业自有认证部件与宇宙经验突破加成 (`compute_own_doctrine_tech_bonuses`)
function M.compute_own_doctrine_tech_bonuses(ctx)
  local pcfg = DATA.ai.prm_and_pricing.prm_regret_config
  local docs = ctx.doctrines or {}
  local bonuses = {}
  for i = 1, 5 do
    local d = docs[i] or {}
    local g1 = (d.g1 or 1) - 1
    if g1 < 0 then g1 = 0 end
    local g2 = (d.g2 or 1) - 1
    if g2 < 0 then g2 = 0 end
    local f_bonus = (g1 + g2) * pcfg.tech_per_gen_bp
    if f_bonus > pcfg.tech_frontier_cap_bp then
      f_bonus = pcfg.tech_frontier_cap_bp
    end

    local emp = 0
    local ys = d.best_ok_ys or {}
    for k = 1, #ys do
      local y = ys[k]
      if y > pcfg.tech_empirical_y_floor_bp then
        local add = (y - pcfg.tech_empirical_y_floor_bp) // pcfg.tech_empirical_y_div
        if add > pcfg.tech_empirical_per_domain_cap_bp then
          add = pcfg.tech_empirical_per_domain_cap_bp
        end
        emp = emp + add
      end
    end
    if emp > pcfg.tech_empirical_total_cap_bp then
      emp = pcfg.tech_empirical_total_cap_bp
    end

    local cert_cnt = d.matching_certified_components or 0
    local cert_bonus = cert_cnt * pcfg.tech_cert_comp_bonus_bp
    if cert_bonus > pcfg.tech_cert_comp_cap_bp then
      cert_bonus = pcfg.tech_cert_comp_cap_bp
    end

    local scaled = ((f_bonus + emp + cert_bonus) * pcfg.tech_total_scale_num) // pcfg.tech_total_scale_den
    bonuses[i] = CTX.clamp(scaled, 0, pcfg.tech_total_cap_bp)
  end
  return { bonuses_bp = bonuses }
end

local function normalize_weights_5(scores)
  local pos_sum = 0
  local clean = {}
  for d = 1, 5 do
    local v = scores[d] or 0
    if v < 0 then v = 0 end
    clean[d] = v
    pos_sum = pos_sum + v
  end
  if pos_sum <= 0 then
    return { 2000, 2000, 2000, 2000, 2000 }
  end
  local w = {}
  local acc = 0
  local max_idx = 1
  for d = 1, 5 do
    if (scores[d] or 0) > (scores[max_idx] or 0) then
      max_idx = d
    end
    -- Use i128-safe integer scaling: clean[d] <= 9e18, clean[d] // 10000 safe or CTX.mul_div_round!
    -- Wait: exact floor `(clean[d] * 10000) // pos_sum`: when clean[d] < 9e14, `clean[d] * 10000` NEVER overflows i64!
    local share = 0
    if clean[d] <= 900000000000000 then
      share = (clean[d] * 10000) // pos_sum
    else
      share = CTX.mul_div_round(clean[d], 10000, pos_sum)
      if share * 1 > 10000 then share = 10000 end
    end
    w[d] = share
    acc = acc + share
  end
  local rem = 10000 - acc
  if rem > 0 then
    w[max_idx] = w[max_idx] + rem
  end
  return w
end

local function eval_payoffs_nano_from_threat(threat, bonuses)
  local mat = DATA.ai.prm_and_pricing.prm_payoff_matrix
  local armor = threat.heavy_armor_pd_share_bp or 0
  local hollow = threat.hollow_megabay_capital_share_bp or 0
  local thm = threat.thermal_sweeper_share_bp or 0
  local wolf = threat.missile_wolfpack_share_bp or 0
  local board = threat.boarding_assault_share_bp or 0
  local swarm = threat.bio_swarm_share_bp or 0
  local peace = threat.peacetime_logistics_opportunity_bp or 0
  local kiter = threat.spinal_kinetic_share_bp or 0

  local out = {}
  for i = 1, 5 do
    local row = mat[DOCTRINE_ORDER[i]]
    local raw = armor * (row.heavy_armor_pd or 0)
      + hollow * (row.hollow_megabay_capital or 0)
      + thm * (row.thermal_sweeper or 0)
      + wolf * (row.missile_wolfpack or 0)
      + board * (row.boarding_assault or 0)
      + swarm * (row.bio_swarm or 0)
      + peace * (row.peacetime_logistics or 0)
      + kiter * (row.spinal_kinetic or 0)
    out[i] = raw * RAW_SHARE_TO_NANO + ((bonuses and bonuses[i]) or 0) * NANO_PER_BP
  end
  return out
end

local function step_prm_state_internal(r_plus_nano, epochs_folded, payoffs_nano, played_weights, discount_bp)
  local u_played_nano = 0
  if played_weights ~= nil and #played_weights == 5 then
    local pw_sum = 0
    for d = 1, 5 do
      local w = played_weights[d] or 0
      if w > 0 then pw_sum = pw_sum + w end
    end
    if pw_sum > 0 then
      local acc = 0
      for d = 1, 5 do
        local w = played_weights[d] or 0
        if w > 0 then
          acc = acc + CTX.mul_div_round(w, payoffs_nano[d], pw_sum)
        end
      end
      u_played_nano = acc
    else
      local s = 0
      for d = 1, 5 do s = s + payoffs_nano[d] end
      u_played_nano = trunc_div(s, 5)
    end
  else
    local r_sum = 0
    for d = 1, 5 do
      if r_plus_nano[d] > 0 then
        r_sum = r_sum + r_plus_nano[d]
      end
    end
    if r_sum > 0 then
      local acc = 0
      for d = 1, 5 do
        if r_plus_nano[d] > 0 then
          acc = acc + CTX.mul_div_round(r_plus_nano[d], payoffs_nano[d], r_sum)
        end
      end
      u_played_nano = acc
    else
      local s = 0
      for d = 1, 5 do s = s + payoffs_nano[d] end
      u_played_nano = trunc_div(s, 5)
    end
  end

  local next_r_nano = {}
  local r_plus_bp = {}
  local payoffs_bp = {}
  local pred_nano = {}
  local pred_scores_bp = {}

  for d = 1, 5 do
    local inst = payoffs_nano[d] - u_played_nano
    local disc = CTX.mul_div_round(r_plus_nano[d], discount_bp, 10000)
    -- Match exact truncating discount when small enough for i64
    if math.abs(r_plus_nano[d]) <= 900000000000000 then
      disc = trunc_div(r_plus_nano[d] * discount_bp, 10000)
    end
    local nr = disc + inst
    if nr < 0 then nr = 0 end
    local pn = nr + inst
    if pn < 0 then pn = 0 end

    next_r_nano[d] = nr
    pred_nano[d] = pn
    payoffs_bp[d] = trunc_div(payoffs_nano[d], NANO_PER_BP)
    r_plus_bp[d] = trunc_div(nr, NANO_PER_BP)
    pred_scores_bp[d] = trunc_div(pn, NANO_PER_BP)
  end

  local strat_w = normalize_weights_5(pred_nano)
  local best_d = 1
  for d = 2, 5 do
    local better = (pred_nano[d] > pred_nano[best_d])
      or (pred_nano[d] == pred_nano[best_d] and payoffs_nano[d] > payoffs_nano[best_d])
    if better then
      best_d = d
    end
  end

  return {
    r_plus_nano = next_r_nano,
    r_plus_bp = r_plus_bp,
    latest_payoffs_bp = payoffs_bp,
    predictive_scores_bp = pred_scores_bp,
    strategy_weights_bp = strat_w,
    chosen_doctrine_index = best_d - 1,
    chosen_doctrine = DOCTRINE_ORDER[best_d],
    epochs_folded = epochs_folded + 1,
  }
end

-- 5. 单步 PRM+ 折扣正遗憾更新 (`step_prm_plus_regret`)
function M.step_prm_plus_regret(ctx)
  local pcfg = DATA.ai.prm_and_pricing.prm_regret_config
  local discount_bp = pcfg.discount_bp
  local r_nano = ctx.r_plus_nano or { 0, 0, 0, 0, 0 }
  local epochs = ctx.epochs_folded or 0
  local payoffs_nano = ctx.payoffs_nano
  if payoffs_nano == nil then
    payoffs_nano = eval_payoffs_nano_from_threat(ctx.threat or {}, ctx.own_tech_bonuses_bp or { 0, 0, 0, 0, 0 })
  end
  return step_prm_state_internal(r_nano, epochs, payoffs_nano, ctx.played_weights_bp, discount_bp)
end

-- 6. 多轮战报历史 + 实时态势折叠求解 PRM+ (`evaluate_prm_plus_epochs`)
function M.evaluate_prm_plus_epochs(ctx)
  local pcfg = DATA.ai.prm_and_pricing.prm_regret_config
  local discount_bp = pcfg.discount_bp
  local bonuses = ctx.own_tech_bonuses_bp or { 0, 0, 0, 0, 0 }
  local r_nano = { 0, 0, 0, 0, 0 }
  local epochs = 0
  local state = nil

  local hist = ctx.history_threats or {}
  for i = 1, #hist do
    local p_nano = eval_payoffs_nano_from_threat(hist[i], bonuses)
    state = step_prm_state_internal(r_nano, epochs, p_nano, nil, discount_bp)
    r_nano = state.r_plus_nano
    epochs = state.epochs_folded
  end

  local live_p_nano = eval_payoffs_nano_from_threat(ctx.live_threat or {}, bonuses)
  state = step_prm_state_internal(r_nano, epochs, live_p_nano, ctx.deployed_mix_bp, discount_bp)
  return state
end

-- 7. 蓝图克制效用与 RFQ 排序评分 (`evaluate_blueprint_counter_utility` & 批量版)
local function eval_single_blueprint_counter_utility_with_payoffs(pcfg, payoffs_nano, item)
  if item.valid ~= true then
    return pcfg.invalid_specs_utility_bp, 0, 0, 0
  end
  local d_idx = (item.doctrine_index or 0) + 1
  if d_idx < 1 then d_idx = 1 end
  if d_idx > 5 then d_idx = 5 end
  local doc_payoff = trunc_div(payoffs_nano[d_idx], NANO_PER_BP)

  local cap_raw = item.capability_score or 1
  if cap_raw < 1 then cap_raw = 1 end
  local cost_raw = item.estimated_cost_milli or 1000
  if cost_raw < 1000 then cost_raw = 1000 end

  local ratio = CTX.mul_div_round(cap_raw, 10000, cost_raw)
  if cap_raw <= 900000000000000 then
    ratio = (cap_raw * 10000) // cost_raw
  end
  local eff_ratio_bp = CTX.clamp(
    CTX.isqrt(ratio) * pcfg.counter_utility_eff_scale,
    pcfg.counter_utility_eff_min_bp,
    pcfg.counter_utility_eff_max_bp
  )

  local duty_bonus_bp = 0
  if item.has_block_eval == true then
    local duty_term = trunc_div((item.duty_cycle_bp or 7500) - pcfg.duty_cycle_baseline_bp, pcfg.duty_cycle_div)
    local edge_rem = 10000 - (item.max_edge_util_bp or 10000)
    if edge_rem < 0 then edge_rem = 0 end
    local edge_term = edge_rem // pcfg.edge_headroom_div
    duty_bonus_bp = duty_term + edge_term
  end

  local util = doc_payoff * pcfg.doc_payoff_mult + eff_ratio_bp + duty_bonus_bp
  return util, doc_payoff, eff_ratio_bp, duty_bonus_bp
end

function M.evaluate_blueprint_counter_utility(ctx)
  local pcfg = DATA.ai.prm_and_pricing.prm_regret_config
  if ctx.valid ~= true then
    return { utility_bp = pcfg.invalid_specs_utility_bp }
  end
  local payoffs_nano = eval_payoffs_nano_from_threat(ctx.threat or {}, ctx.own_tech_bonuses_bp or { 0, 0, 0, 0, 0 })
  local util, doc_payoff, eff_ratio_bp, duty_bonus_bp =
    eval_single_blueprint_counter_utility_with_payoffs(pcfg, payoffs_nano, ctx)
  return {
    utility_bp = util,
    doc_payoff_bp = doc_payoff,
    eff_ratio_bp = eff_ratio_bp,
    duty_bonus_bp = duty_bonus_bp,
  }
end

function M.evaluate_blueprint_counter_utilities_batch(ctx)
  local pcfg = DATA.ai.prm_and_pricing.prm_regret_config
  local payoffs_nano = eval_payoffs_nano_from_threat(ctx.threat or {}, ctx.own_tech_bonuses_bp or { 0, 0, 0, 0, 0 })
  local items = ctx.items or {}
  local out = {}
  for i = 1, #items do
    local u = eval_single_blueprint_counter_utility_with_payoffs(pcfg, payoffs_nano, items[i])
    out[i] = u
  end
  return { utilities_bp = out }
end

-- 8. PRM+ 月度舰船目标尺度排序、蓝图上新、海军部主动推销、远洋方舟接单与在港换装 (`plan_prm_ship_design_and_sales`)
function M.plan_prm_ship_design_and_sales(ctx)
  local ds = DATA.ai.corp_doctrine_templates.design_and_sales

  -- A) 宇宙经验尺度极性排序 (Titan / Capital / Medium / Small)
  local big_cnt = ctx.big_obs_cnt or 0
  local small_cnt = ctx.small_obs_cnt or 0
  local scale_bias = 0
  if big_cnt >= ds.scale_polarity_obs_min and small_cnt >= ds.scale_polarity_obs_min then
    scale_bias = trunc_div(ctx.big_y_sum or 0, big_cnt) - trunc_div(ctx.small_y_sum or 0, small_cnt)
  end

  local tiers = {}
  local nt = 0
  local has_small = ((ctx.small_berths or 0) > 0)
  local has_med = ((ctx.med_berths or 0) > 0)
  local has_cap = ((ctx.cap_berths or 0) > 0)
  local can_titan = has_cap and ((ctx.keel_gen or 1) >= ds.titan_min_keel_gen) and (ctx.any_hegemon_for_titan == true)

  if scale_bias <= -ds.scale_bias_deadband_bp then
    if has_small then nt = nt + 1; tiers[nt] = "small" end
    if has_med then nt = nt + 1; tiers[nt] = "medium" end
    if can_titan then nt = nt + 1; tiers[nt] = "titan" end
    if has_cap then nt = nt + 1; tiers[nt] = "capital" end
  else
    if can_titan then nt = nt + 1; tiers[nt] = "titan" end
    if has_cap then nt = nt + 1; tiers[nt] = "capital" end
    if has_med then nt = nt + 1; tiers[nt] = "medium" end
    if has_small then nt = nt + 1; tiers[nt] = "small" end
  end

  -- B) 选择需上新的反制积木蓝图层级
  local chosen_designs = {}
  local n_des = 0
  local tier_evals = ctx.tier_candidates or {}
  for i = 1, #tiers do
    if n_des >= ds.max_designs_per_month then break end
    local tname = tiers[i]
    local tc = tier_evals[tname]
    if tc ~= nil and tc.valid == true then
      local new_u = tc.new_utility_bp or -50000
      local already_good = (tc.already_has_close_same_doc == true)
      if not already_good then
        local improves = false
        if tc.has_existing_lego ~= true then
          improves = true
        elseif tc.has_any_same_doc ~= true and ctx.chosen_doctrine == "anti_swarm_thermal_sweeper" then
          improves = true
        elseif new_u >= (tc.best_existing_utility_bp or -50000) + ds.counter_utility_improve_margin_bp then
          improves = true
        end
        if improves then
          n_des = n_des + 1
          chosen_designs[n_des] = {
            chassis = tname,
            doctrine = ctx.chosen_doctrine,
            overwrite_bp_id = tc.overwrite_bp_id or "",
          }
        end
      end
    end
  end

  -- 虫潮危机保底热能清虫图纸
  local need_swarm_backup = false
  local swarm_backup_tier = ""
  if n_des < ds.max_designs_per_month
    and ctx.swarm_crisis_active == true
    and ctx.has_anti_swarm_bp ~= true
    and ctx.chosen_doctrine ~= "anti_swarm_thermal_sweeper"
  then
    local pref_order = { "medium", "capital", "small" }
    for p = 1, #pref_order do
      local pt = pref_order[p]
      for i = 1, #tiers do
        if tiers[i] == pt then
          need_swarm_backup = true
          swarm_backup_tier = pt
          break
        end
      end
      if need_swarm_backup then break end
    end
  end

  -- C) 海军部主动推销评分与报价选择
  local urgent_threat = ((ctx.bio_swarm_share_bp or 0) >= ds.pitch_urgent_swarm_share_bp) or (ctx.host_at_war == true)
  local min_gain_bp = ds.pitch_peacetime_min_gain_bp
  local counter_floor_bp = ds.pitch_peacetime_counter_floor_bp
  if urgent_threat then
    min_gain_bp = ds.pitch_urgent_min_gain_bp
    counter_floor_bp = ds.pitch_urgent_counter_floor_bp
  end

  local best_pitch = nil
  local best_pitch_score = nil
  local pitch_cands = ctx.pitch_candidates or {}
  local corp_cash = ctx.corp_cash_milli or 0

  for i = 1, #pitch_cands do
    local pc = pitch_cands[i]
    local gain_bp = pc.gain_bp or 0
    local is_counter = (pc.is_counter_lego == true)
    if gain_bp >= min_gain_bp or (is_counter and gain_bp >= counter_floor_bp) then
      local series_price = pc.monopoly_series_unit_price_milli or 0
      local direct_cost = pc.estimated_direct_cost_milli or 0
      local adv_35 = CTX.mul_bp(series_price, ds.pitch_advance_share_bp)
      local pol_spend = pc.polity_spendable_milli or 0
      local min_pol_spend = CTX.mul_bp(series_price, ds.pitch_polity_min_spend_share_bp)

      if (corp_cash + adv_35 >= direct_cost + ds.pitch_corp_cash_buffer_milli) and (pol_spend >= min_pol_spend) then
        local score = (pc.counter_utility_bp or 0) + gain_bp
        if is_counter then score = score + ds.pitch_counter_lego_bonus end
        if pc.is_titan == true then score = score + ds.pitch_titan_bonus end
        if best_pitch_score == nil or score > best_pitch_score then
          best_pitch_score = score
          best_pitch = {
            blueprint_id = pc.blueprint_id,
            target_polity_id = pc.target_polity_id,
            ask_prototype_price_milli = CTX.mul_bp(series_price, ds.pitch_ask_discount_bp),
            pitch_kind = pc.pitch_kind,
          }
        end
      end
    end
  end

  -- D) 远洋世家 / 游牧行会巨舰方舟定制单利润核验
  local chosen_commission = nil
  local comms = ctx.commission_candidates or {}
  for i = 1, #comms do
    local cm = comms[i]
    local due = cm.est_due_milli or 0
    local buf = ds.commission_raw_cash_buffer_milli
    if cm.has_matching_bp == true then
      buf = ds.commission_bp_cash_buffer_milli
    else
      if due < ds.commission_raw_min_due_milli then
        due = ds.commission_raw_min_due_milli
      end
    end
    local offered = cm.offered_price_milli or 0
    local adv = cm.advance_tranche_milli or 0
    if (corp_cash + adv >= due + buf) and (offered >= CTX.mul_bp(due, ds.commission_min_margin_bp)) then
      chosen_commission = {
        commission_id = cm.commission_id,
        blueprint_id = cm.blueprint_id or "",
      }
      break
    end
  end

  return {
    target_tiers = tiers,
    chosen_designs = chosen_designs,
    need_swarm_backup = need_swarm_backup,
    swarm_backup_tier = swarm_backup_tier,
    chosen_pitch = best_pitch,
    chosen_commission = chosen_commission,
  }
end

-- 9. JIT 最优采购渠道评分 (`choose_optimal_jit_channel`)
function M.choose_optimal_jit_channel(ctx)
  local pcap = DATA.ai.corp_doctrine_templates.production_and_capex
  local cands = ctx.channels or {}
  local best_ch = "auto_cheapest"
  local best_prio = 99
  local best_cost = 0
  local found = false

  for i = 1, #cands do
    local c = cands[i]
    if c.hq_blockaded ~= true and (c.valid == true or c.can_stage == true) then
      local prio = 1
      if c.valid == true then prio = 0 end
      local eff_cost = (c.grand_total_cash_due_milli or 0) + (c.estimated_build_days or 0) * pcap.jit_day_delay_cost_milli
      if (not found) or (prio < best_prio) or (prio == best_prio and eff_cost < best_cost) then
        found = true
        best_prio = prio
        best_cost = eff_cost
        best_ch = c.channel
      end
    end
  end

  return {
    found = found,
    channel = best_ch,
  }
end

-- 10. 7 大部件车间流水线/柔性切换、船台扩容、瓶颈车间升级与工装解锁规划 (`plan_workshop_and_capex`)
function M.plan_workshop_and_capex(ctx)
  local pcap = DATA.ai.corp_doctrine_templates.production_and_capex
  local corp_cash = ctx.corp_cash_milli or 0
  local reserved_cash = ctx.reserved_cash_milli or 0
  local expand_cash_floor = ctx.corp_expand_cash_milli or 12000000
  local cur_m = ctx.cur_month or 0

  -- 1) 车间产线模式切换 (DedicatedFlowLine vs FlexibleJobShop)
  local line_cash = corp_cash - reserved_cash - pcap.line_retool_floor_milli
  if line_cash < 0 then line_cash = 0 end
  local multi_variant = ((ctx.distinct_bps_count or 0) >= pcap.flow_line_multi_variant_min)

  local line_cmds = {}
  local n_line = 0
  local workshops = ctx.workshops or {}

  for i = 1, #workshops do
    local w = workshops[i]
    if (w.retool_days_left or 0) == 0 then
      local cap = (w.level or 1)
      if cap < 1 then cap = 1 end
      cap = cap * pcap.flow_line_cap_per_level

      local ranked = w.ranked_skus or {}
      local sku_cnt = #ranked
      local bespoke = w.bespoke_hulls or 0
      if multi_variant and sku_cnt > cap then
        bespoke = bespoke + pcap.flow_line_multi_variant_bespoke_add
      end

      local max_single = 0
      if sku_cnt > 0 then
        max_single = ranked[1].count or 0
      end
      local top_cap_sum = 0
      local total_inst = 0
      for k = 1, sku_cnt do
        local c = ranked[k].count or 0
        total_inst = total_inst + c
        if k <= cap then
          top_cap_sum = top_cap_sum + c
        end
      end
      local conc_bp = 0
      if total_inst > 0 then
        conc_bp = (top_cap_sum * 10000) // total_inst
      end

      local batch_dominates = (max_single >= pcap.flow_line_min_single_sku_hulls)
        and ((w.total_hulls or 0) >= pcap.flow_line_min_total_hulls)
        and (conc_bp >= pcap.flow_line_min_concentration_bp)
        and (top_cap_sum > bespoke * pcap.flow_line_bespoke_ratio_mult)

      if batch_dominates then
        local target_skus = {}
        local nt = 0
        for k = 1, sku_cnt do
          if k > cap then break end
          local cnt = ranked[k].count or 0
          if cnt >= pcap.flow_line_min_single_sku_hulls or cnt == max_single then
            nt = nt + 1
            target_skus[nt] = ranked[k].id
          end
        end
        -- Lexicographical sort of target_skus
        for a = 1, nt - 1 do
          for b = a + 1, nt do
            if target_skus[b] < target_skus[a] then
              local tmp = target_skus[a]
              target_skus[a] = target_skus[b]
              target_skus[b] = tmp
            end
          end
        end

        local cur_asg = w.assigned_component_ids or {}
        local same_asg = (#cur_asg == nt)
        if same_asg then
          for k = 1, nt do
            if cur_asg[k] ~= target_skus[k] then
              same_asg = false
              break
            end
          end
        end

        local needs_change = (w.line_mode ~= "dedicated_flow_line") or (not same_asg)
        if needs_change and line_cash >= pcap.flow_line_min_avail_cash_milli then
          line_cash = line_cash - pcap.flow_line_retool_reserve_milli
          reserved_cash = reserved_cash + pcap.flow_line_retool_reserve_milli
          n_line = n_line + 1
          line_cmds[n_line] = {
            workshop_id = w.id,
            line_mode = "dedicated_flow_line",
            specialized_process = w.best_process or "proc_standard",
            assigned_component_ids = target_skus,
          }
        end
      elseif w.line_mode ~= "flexible_job_shop" then
        local bespoke_dom = ((bespoke > 0) and (bespoke >= max_single))
          or (sku_cnt > cap and conc_bp < pcap.flow_line_min_concentration_bp)
          or ((w.has_unassigned_active == true) and max_single < pcap.flow_line_min_single_sku_hulls)
        if bespoke_dom then
          n_line = n_line + 1
          line_cmds[n_line] = {
            workshop_id = w.id,
            line_mode = "flexible_job_shop",
            specialized_process = w.fallback_process or "proc_standard",
            assigned_component_ids = {},
          }
        end
      end
    end
  end

  if ctx.only_lines == true then
    return {
      line_commands = line_cmds,
      reserved_cash_milli = reserved_cash,
      remaining_line_cash_milli = line_cash,
    }
  end

  local avail_cash = corp_cash - reserved_cash - pcap.working_cash_floor_milli
  if avail_cash < 0 then avail_cash = 0 end

  -- 2) 船坞总装船台扩容 (Capital / Medium / Small)
  local expand_yard_scale = ""
  local cap_capex = ctx.cap_capex_milli or 4500000
  local med_capex = ctx.med_capex_milli or 2400000
  local small_capex = ctx.small_capex_milli or 1200000

  if (ctx.pending_cap or 0) == 0 and (ctx.cap_berths or 0) == 0 and (
    corp_cash >= expand_cash_floor + pcap.cap_expand_extra_cash_milli
    or (cur_m >= pcap.cap_expand_month and (corp_cash - reserved_cash) >= pcap.cap_expand_alt_cash_milli)
    or (ctx.has_cap_demand == true and (corp_cash - reserved_cash) >= cap_capex + pcap.cap_expand_demand_buffer_milli)
  ) then
    expand_yard_scale = "capital"
    reserved_cash = reserved_cash + cap_capex
    avail_cash = avail_cash - cap_capex
    if avail_cash < 0 then avail_cash = 0 end
  elseif (ctx.pending_med or 0) == 0 and (ctx.med_berths or 0) == 0 and (
    corp_cash >= expand_cash_floor
    or (cur_m >= pcap.med_expand_month and (corp_cash - reserved_cash) >= pcap.med_expand_alt_cash_milli)
  ) then
    expand_yard_scale = "medium"
    reserved_cash = reserved_cash + med_capex
    avail_cash = avail_cash - med_capex
    if avail_cash < 0 then avail_cash = 0 end
  elseif (ctx.pending_small or 0) == 0 and (ctx.small_berths or 0) < pcap.small_max_berths
    and corp_cash >= expand_cash_floor
    and (ctx.active_small_jobs or 0) >= (ctx.small_berths or 0)
    and avail_cash >= small_capex + pcap.small_expand_buffer_milli
  then
    expand_yard_scale = "small"
    reserved_cash = reserved_cash + small_capex
    avail_cash = avail_cash - small_capex
    if avail_cash < 0 then avail_cash = 0 end
  end

  -- 3) 瓶颈车间升级
  local upgrade_workshop_id = ""
  if cur_m >= pcap.workshop_upg_min_month and avail_cash >= pcap.workshop_upg_min_avail_milli then
    local worst_wait = 0
    local worst_cost = 0
    for i = 1, #workshops do
      local w = workshops[i]
      local lv = w.level or 1
      if not w.upgrading and lv < pcap.workshop_max_level then
        local upg_cost = pcap.workshop_upg_lv3_cost_milli
        if lv == 1 then
          upg_cost = pcap.workshop_upg_lv1_cost_milli
        elseif lv == 2 then
          upg_cost = pcap.workshop_upg_lv2_cost_milli
        end
        local wait_d = w.wait_days or 0
        if wait_d >= pcap.workshop_upg_min_wait_days and avail_cash >= upg_cost + pcap.workshop_upg_buffer_milli then
          if upgrade_workshop_id == "" or wait_d > worst_wait then
            worst_wait = wait_d
            worst_cost = upg_cost
            upgrade_workshop_id = w.id
          end
        end
      end
    end
    if upgrade_workshop_id ~= "" then
      reserved_cash = reserved_cash + worst_cost
      avail_cash = avail_cash - worst_cost
      if avail_cash < 0 then avail_cash = 0 end
    end
  end

  -- 4) 工装工艺解锁
  local unlock_tooling_id = ""
  if cur_m >= pcap.tooling_min_month and avail_cash >= pcap.tooling_min_avail_milli then
    local toolings = ctx.tooling_candidates or {}
    for i = 1, #toolings do
      local t = toolings[i]
      local tot_cost = t.total_cost_milli or 0
      if t.blocked ~= true and avail_cash >= tot_cost + pcap.tooling_buffer_milli then
        unlock_tooling_id = t.id
        reserved_cash = reserved_cash + tot_cost
        break
      end
    end
  end

  return {
    line_commands = line_cmds,
    expand_yard_scale = expand_yard_scale,
    upgrade_workshop_id = upgrade_workshop_id,
    unlock_tooling_id = unlock_tooling_id,
    reserved_cash_milli = reserved_cash,
  }
end

-- 11. 6 大科研前沿比较优势评分 (`score_comparative_advantage_frontiers`)
function M.score_comparative_advantage_frontiers(ctx)
  local ca = DATA.ai.corp_doctrine_templates.comparative_advantage_and_vendors
  local p_div = ctx.owned_planets_count or 1
  if p_div < 1 then p_div = 1 end

  local mineral_sum = ctx.mineral_score_sum or 0
  local rare_gas_sum = ctx.rare_gas_score_sum or 0
  local energy_sum = ctx.energy_score_sum or 0
  local agri_sum = ctx.agri_score_sum or 0
  local alloy_f = ctx.alloy_firm_score or 0
  local hitech_f = ctx.hitech_firm_score or 0
  local biomes = ctx.biome_bonus or { 0, 0, 0, 0, 0, 0, 0 }
  local padv = ctx.price_adv or {}

  if ctx.owned_planets ~= nil then
    local pls = ctx.owned_planets
    p_div = #pls
    if p_div < 1 then p_div = 1 end
    mineral_sum = 0
    rare_gas_sum = 0
    energy_sum = 0
    agri_sum = 0
    alloy_f = 0
    hitech_f = 0
    biomes = { 0, 0, 0, 0, 0, 0, 0 }

    local min_div = math.max(1, ca.endowment_mineral_div)
    local gas_div = math.max(1, ca.endowment_rare_gas_div)
    local eng_div = math.max(1, ca.endowment_energy_div)
    local agr_div = math.max(1, ca.endowment_agri_div)
    local firm_cap = ca.firm_scale_cap
    local firm_mult = ca.firm_flow_mult

    for pi = 1, #pls do
      local pl = pls[pi]
      mineral_sum = mineral_sum + trunc_div((pl.mineral_flow_milli or 0) * (pl.mineral_grade_bp or 0), min_div)
      rare_gas_sum = rare_gas_sum + trunc_div((pl.rare_gas_flow_milli or 0) * (pl.rare_gas_grade_bp or 0), gas_div)
      energy_sum = energy_sum + trunc_div((pl.energy_flow_milli or 0) * (pl.energy_grade_bp or 0), eng_div)
      agri_sum = agri_sum + trunc_div((pl.agri_flow_milli or 0) * (pl.agri_grade_bp or 0), agr_div)

      local pc = pl.planet_class or ""
      if pc == "continental" or pc == "ocean" or pc == "gaia" or pc == "tropical" then
        biomes[6] = biomes[6] + ca.biome_temperate_biosphere
        biomes[4] = biomes[4] + ca.biome_temperate_fire_control
      elseif pc == "arid" or pc == "desert" or pc == "savanna" then
        biomes[2] = biomes[2] + ca.biome_arid_propulsion
        biomes[5] = biomes[5] + ca.biome_arid_ordnance
      elseif pc == "tundra" or pc == "arctic" or pc == "alpine" or pc == "cryo" then
        biomes[3] = biomes[3] + ca.biome_cryo_thermal
        biomes[4] = biomes[4] + ca.biome_cryo_fire_control
      else
        biomes[1] = biomes[1] + ca.biome_rock_keel
        biomes[5] = biomes[5] + ca.biome_rock_ordnance
      end

      local sc = pl.star_class or ""
      if sc ~= "" then
        if sc == "O" or sc == "B" or sc == "A" then
          biomes[3] = biomes[3] + ca.star_oba_thermal
        elseif sc == "F" or sc == "G" then
          biomes[6] = biomes[6] + ca.star_fg_biosphere
        elseif sc == "K" then
          biomes[1] = biomes[1] + ca.star_k_keel
        elseif sc == "M" then
          biomes[2] = biomes[2] + ca.star_m_propulsion
        else
          biomes[4] = biomes[4] + ca.star_other_fire_control
        end
      end

      local firms = pl.firms or {}
      for fi_idx = 1, #firms do
        local fm = firms[fi_idx]
        local scale_pts = CTX.clamp(trunc_div(fm.installed_scale_milli or 0, 1000), 0, firm_cap)
        local sec = fm.sector or ""
        if sec == "mining" or sec == "heavy_alloy" then
          alloy_f = alloy_f + scale_pts
        elseif sec == "hi_tech" or sec == "luxury_atelier" then
          hitech_f = hitech_f + scale_pts
        elseif sec == "rare_gas" then
          rare_gas_sum = rare_gas_sum + scale_pts * firm_mult
        elseif sec == "energy_grid" then
          energy_sum = energy_sum + scale_pts * firm_mult
        elseif sec == "agri_food" or sec == "light_consumer" then
          agri_sum = agri_sum + scale_pts * firm_mult
        end
      end
    end
  end

  if ctx.market_prices ~= nil then
    padv = {}
    local mp = ctx.market_prices
    local res_list = {
      "alloys",
      "composites",
      "rare_gas",
      "energy",
      "superconductors",
      "luxury_goods",
      "armor_plate",
      "food",
      "consumer_goods",
    }
    for ri = 1, #res_list do
      local rname = res_list[ri]
      local row = mp[rname]
      if row ~= nil then
        local base_m = math.max(1, row.base_milli or 4000)
        local dom_m = math.max(1, row.dom_milli or base_m)
        local raw_adv = trunc_div((base_m - dom_m) * ca.price_adv_scale, base_m)
        padv[rname] = CTX.clamp(raw_adv, ca.price_adv_min, ca.price_adv_max)
      else
        padv[rname] = 0
      end
    end
  end

  local min_sc = trunc_div(mineral_sum, p_div)
  local gas_sc = trunc_div(rare_gas_sum, p_div)
  local eng_sc = trunc_div(energy_sum, p_div)
  local agr_sc = trunc_div(agri_sum, p_div)

  local f_inputs = ctx.frontiers or {}
  local rows = {}
  local n_frontiers = #FRONTIER_ORDER
  local span_mly = ctx.empire_avg_span_mly or 0
  local owned_sys_cnt = ctx.owned_systems_count or 1

  for i = 1, n_frontiers do
    local slug = FRONTIER_ORDER[i]
    local fi = f_inputs[slug] or {}
    local own_gen = fi.own_gen or 1
    local total_score = ca.max_gen_disqualify_score

    if own_gen < 6 then
      local comp_adv = trunc_div(biomes[i] or 0, p_div)
      if slug == "keel_gravity_materials" then
        comp_adv = comp_adv + trunc_div(min_sc - ca.endowment_baseline, 8) + alloy_f + (padv.alloys or 0) + (padv.composites or 0)
      elseif slug == "magnetic_torch_propulsion" then
        comp_adv = comp_adv + trunc_div(gas_sc - ca.endowment_baseline, 7) + trunc_div(eng_sc - ca.endowment_baseline, 14) + (padv.rare_gas or 0) + (padv.energy or 0)
      elseif slug == "thermal_superconductors" then
        comp_adv = comp_adv + trunc_div(eng_sc - ca.endowment_baseline, 7) + hitech_f + (padv.superconductors or 0)
      elseif slug == "fire_control_supercomputing" then
        comp_adv = comp_adv + hitech_f * 2 + (padv.superconductors or 0) + trunc_div(padv.luxury_goods or 0, 2)
      elseif slug == "heavy_naval_ordnance" then
        comp_adv = comp_adv + trunc_div(min_sc - ca.endowment_baseline, 10) + alloy_f + (padv.armor_plate or 0) + trunc_div(padv.alloys or 0, 2)
      elseif slug == "closed_loop_biosphere" then
        comp_adv = comp_adv + trunc_div(agr_sc - ca.endowment_baseline, 7) + (padv.food or 0) + (padv.consumer_goods or 0)
      elseif slug == "spacetime_fold_and_comms" then
        -- Emergent geographic demand: wider interstellar spans (in light-years) & rare-gas/superconductor base naturally prioritize Space-Fold & Subspace Comms.
        local geo_demand = trunc_div(span_mly, 450) + math.max(0, owned_sys_cnt - 2) * 3
        comp_adv = comp_adv + geo_demand + trunc_div(gas_sc - ca.endowment_baseline, 10) + hitech_f + (padv.superconductors or 0) + trunc_div(padv.rare_gas or 0, 2)
      end

      comp_adv = comp_adv
        + (fi.local_primary_vendors or 0) * ca.vendor_primary_synergy
        + (fi.local_secondary_vendors or 0) * ca.vendor_secondary_synergy
      if fi.matches_corp_doctrine == true then
        comp_adv = comp_adv + ca.corp_doctrine_synergy
      end
      if fi.matches_ship_doctrine == true then
        comp_adv = comp_adv + ca.ship_doctrine_synergy
      end

      local rival_cnt = fi.rival_listing_count or 0
      local scarcity = 0
      if rival_cnt == 0 then
        scarcity = ca.scarcity_zero_listings_bonus
      elseif rival_cnt == 1 then
        scarcity = ca.scarcity_one_listing_bonus
      end
      local civ_roy = (fi.civ_demand_hulls or 10) * ca.civ_hull_royalty_mult
      if civ_roy > ca.civ_hull_royalty_cap then
        civ_roy = ca.civ_hull_royalty_cap
      end
      local unmet_royalty = civ_roy + scarcity

      local crowding = fi.crowding_penalty
      if crowding == nil then
        crowding = (fi.vendor_gen_lead_sum or 0) * ca.crowd_vendor_per_gen
          + (fi.rival_same_or_higher_count or 0) * ca.crowd_rival_same_or_higher_base
          + (fi.rival_gen_lead_sum or 0) * ca.crowd_rival_per_gen
          + (fi.rival_lower_count or 0) * ca.crowd_rival_lower_base
      end
      local momentum = trunc_div((fi.progress_pct_bp or 0) * ca.momentum_pct_div, 100)
      if fi.is_currently_active_with_progress == true then
        momentum = momentum + ca.momentum_active_bonus
      end

      local cosmos_sig = 0
      if (fi.n_observations or 0) > 0 then
        local y_over = (fi.best_ok_y_bp or 10000) - ca.cosmos_y_floor_bp
        if y_over < 0 then y_over = 0 end
        local y_bonus = (y_over * ca.cosmos_y_mult_num) // ca.cosmos_y_mult_den
        if y_bonus > ca.cosmos_y_cap then y_bonus = ca.cosmos_y_cap end

        local cliff_pen = (fi.fail_cnt or 0) * ca.cosmos_fail_penalty
        if cliff_pen > ca.cosmos_fail_cap then cliff_pen = ca.cosmos_fail_cap end

        local anom_bonus = (fi.confirmed_anomalies or 0) * ca.cosmos_anomaly_bonus
        if anom_bonus > ca.cosmos_anomaly_cap then anom_bonus = ca.cosmos_anomaly_cap end

        local wall_pen = 0
        if (fi.n_ok_observations or 0) >= ca.cosmos_wall_min_obs and (fi.best_ok_y_bp or 10000) <= ca.cosmos_wall_y_ceil_bp then
          wall_pen = ca.cosmos_wall_penalty
        end
        cosmos_sig = y_bonus + anom_bonus - cliff_pen - wall_pen
      end

      total_score = comp_adv + unmet_royalty - crowding + momentum + cosmos_sig
    end

    rows[i] = {
      frontier = slug,
      order_idx = i,
      score = total_score,
    }
  end

  -- Sort descending by score, tie-break by TechFrontier enum order (`order_idx` asc)
  for a = 1, n_frontiers - 1 do
    for b = a + 1, n_frontiers do
      if rows[b].score > rows[a].score or (rows[b].score == rows[a].score and rows[b].order_idx < rows[a].order_idx) then
        local tmp = rows[a]
        rows[a] = rows[b]
        rows[b] = tmp
      end
    end
  end

  return { ranked = rows }
end

-- 12. 自研第 3 互补技术域的二次组织惩罚机会成本估算 (`estimate_quadratic_third_frontier_cost`)
function M.estimate_quadratic_third_frontier_cost(ctx)
  local ca = DATA.ai.corp_doctrine_templates.comparative_advantage_and_vendors
  local total_work = ctx.total_work_milli or 0
  if total_work <= 0 then
    return { cost_milli = 0 }
  end
  local b = ctx.base_budget_milli or ca.quad_rd_min_budget_milli
  if b < ca.quad_rd_min_budget_milli then
    b = ca.quad_rd_min_budget_milli
  end
  local monthly_gain = CTX.isqrt(b * 1000) * ca.quad_rd_sqrt_mult + (b // ca.quad_rd_linear_div)
  if monthly_gain < 1000 then
    monthly_gain = 1000
  end
  local months = (total_work + monthly_gain - 1) // monthly_gain
  if months < 2 then
    months = 2
  end
  return {
    cost_milli = b * ca.quad_rd_org_mult * months,
  }
end

-- 13. 月度比较优势专注科研、专利挂牌、15%-45% 共生入股与交叉许可优化 (`plan_rd_patents_and_vendors`)
function M.plan_rd_patents_and_vendors(ctx)
  local ca = DATA.ai.corp_doctrine_templates.comparative_advantage_and_vendors

  -- 1) 战时控股供应商出口禁运开关
  local void_crisis = (ctx.void_swarm_alive == true) or ((ctx.bio_swarm_share_bp or 0) >= ca.embargo_swarm_share_bp)
  local desired_embargo = (ctx.in_inter_human_war == true) and (not void_crisis)
  local embargo_toggles = {}
  local n_emb = 0
  local controlled = ctx.controlled_vendors or {}
  for i = 1, #controlled do
    local cv = controlled[i]
    if (cv.embargo_foreign == true) ~= desired_embargo then
      n_emb = n_emb + 1
      embargo_toggles[n_emb] = {
        vendor_id = cv.id,
        embargo_foreign = desired_embargo,
      }
    end
  end

  -- 2) Gen.2+ 突破专利挂牌定价
  local publish_list = {}
  local n_pub = 0
  local unpub = ctx.unpublished_breakthroughs or {}
  for i = 1, #unpub do
    local u = unpub[i]
    local g = u.own_gen or 2
    n_pub = n_pub + 1
    publish_list[n_pub] = {
      frontier = u.frontier,
      license_mode = "per_hull",
      upfront_fee_milli = ca.patent_upfront_per_gen_cr * g * 1000,
      per_hull_royalty_milli = ca.patent_royalty_per_gen_cr * g * 1000,
    }
  end

  if ctx.receivership_active == true then
    return {
      embargo_toggles = embargo_toggles,
      publish_listings = publish_list,
      stop_for_receivership = true,
    }
  end

  -- 3) 比较优势专注科研域数量与预算
  local rank_res = M.score_comparative_advantage_frontiers(ctx.frontier_scoring_ctx or {})
  local ranked = rank_res.ranked
  local avail_for_rd = ctx.avail_for_rd_milli or 0
  local cur_m = ctx.cur_month or 0

  local min_keep = ca.rd_late_keep_milli
  local min_start = ca.rd_late_start_milli
  if cur_m < ca.rd_early_month_cap then
    min_keep = ca.rd_early_keep_milli
    min_start = ca.rd_early_start_milli
  end

  if avail_for_rd < min_keep then
    return {
      embargo_toggles = embargo_toggles,
      publish_listings = publish_list,
      ranked_frontiers = ranked,
      pause_all_rd = (ctx.currently_has_active_rd == true),
    }
  end

  local desired_budget = CTX.clamp(
    CTX.mul_bp(avail_for_rd, ca.rd_budget_cash_bp),
    ca.rd_budget_min_milli,
    ca.rd_budget_max_milli
  )

  local top1_slug = ranked[1].frontier
  local top1_gen = 1
  if ctx.own_gen_by_frontier and ctx.own_gen_by_frontier[top1_slug] then
    top1_gen = ctx.own_gen_by_frontier[top1_slug]
  end

  local target_focus_count = 2
  if ctx.private_starved == true and avail_for_rd >= 800000 then
    if (ctx.private_capital_index_bp or 10000) < 5800 and avail_for_rd >= 1600000 then
      target_focus_count = 4
    else
      target_focus_count = 3
    end
  elseif cur_m >= 25 and (avail_for_rd < 1400000 or top1_gen >= 4) then
    target_focus_count = 1
  end

  local chosen_frontiers = {}
  local chosen_set = {}
  local n_ch = 0
  for i = 1, #ranked do
    if ranked[i].score > DATA.ai.prm_and_pricing.prm_regret_config.invalid_specs_utility_bp and n_ch < target_focus_count then
      n_ch = n_ch + 1
      chosen_frontiers[n_ch] = ranked[i].frontier
      chosen_set[ranked[i].frontier] = true
    end
  end

  local cur_active = ctx.cur_active_frontiers or {}
  local pair_changed = (#cur_active ~= n_ch)
  if not pair_changed then
    for i = 1, n_ch do
      if cur_active[i] ~= chosen_frontiers[i] then
        pair_changed = true
        break
      end
    end
  end
  local budget_changed = (math.abs((ctx.cur_budget_milli or 0) - desired_budget) >= ca.rd_budget_jitter_milli)
  local emit_set_rd = (n_ch > 0) and (avail_for_rd >= min_start) and (pair_changed or budget_changed)

  -- 4) 15%..=45% 共生供应商参股选择
  local spendable = avail_for_rd - ca.vendor_spend_reserve_milli
  if spendable < 0 then spendable = 0 end
  local chosen_equity = nil

  if spendable >= ca.vendor_eq_min_spend_milli and (ctx.dividend_payable_milli or 0) == 0 then
    local best_eq_sc = nil
    local eq_cands = ctx.equity_candidates or {}
    for i = 1, #eq_cands do
      local v = eq_cands[i]
      local cur_eq = v.corp_equity_bp or 0
      if cur_eq < ca.max_symbiotic_equity_bp then
        local target_bp = ca.initial_symbiotic_equity_bp
        if cur_eq > 0 then
          target_bp = cur_eq + ca.step_symbiotic_equity_bp
          if target_bp > ca.max_symbiotic_equity_bp then
            target_bp = ca.max_symbiotic_equity_bp
          end
        end
        target_bp = CTX.clamp(target_bp, ca.min_symbiotic_equity_bp, ca.max_symbiotic_equity_bp)
        local cost = v.acquisition_cost_milli or 0
        if target_bp > cur_eq and cost > 0 and cost <= spendable then
          local prof_pts = CTX.clamp(trunc_div(v.last_month_net_profit_milli or 0, ca.vendor_eq_profit_div), 0, ca.vendor_eq_profit_cap)
          local syn = (v.tech_gen or 1) * ca.vendor_eq_gen_weight + prof_pts
          if v.is_foreign ~= true then
            syn = syn + ca.vendor_eq_domestic_bonus
          end
          if not chosen_set[v.primary_frontier or ""] then
            syn = syn + ca.vendor_eq_complementary_bonus
          else
            syn = syn + ca.vendor_eq_core_bonus
          end
          if best_eq_sc == nil or syn > best_eq_sc then
            best_eq_sc = syn
            chosen_equity = {
              vendor_id = v.id,
              target_share_bp = target_bp,
              cost_milli = cost,
            }
          end
        end
      end
    end
  end

  if chosen_equity ~= nil then
    spendable = spendable - chosen_equity.cost_milli
    if spendable < 0 then spendable = 0 end
  end

  -- 5) 互补前沿交叉许可 vs 二次自研成本比较
  local chosen_license = nil
  if spendable >= ca.lic_min_spend_milli and (ctx.dividend_payable_milli or 0) == 0 then
    local best_saving = nil
    local lic_cands = ctx.license_candidates or {}
    for r = 1, #ranked do
      local f_slug = ranked[r].frontier
      if not chosen_set[f_slug] then
        for i = 1, #lic_cands do
          local lc = lic_cands[i]
          if lc.frontier == f_slug then
            local quad_res = M.estimate_quadratic_third_frontier_cost({
              base_budget_milli = desired_budget,
              total_work_milli = lc.total_work_milli or 0,
            })
            local quad_cost = quad_res.cost_milli
            local ph_up = lc.per_hull_upfront_milli or 0
            local ph_tot = ph_up + (lc.per_hull_royalty_milli or 0) * ca.lic_expected_hulls
            local sh_up = lc.single_hull_upfront_milli or 0

            local mode = ""
            local upfront = 0
            local tot_roy = 0
            if ph_tot < quad_cost and ph_up <= spendable then
              mode = "per_hull"
              upfront = ph_up
              tot_roy = ph_tot
            elseif sh_up < quad_cost and sh_up <= spendable then
              mode = "single_hull"
              upfront = sh_up
              tot_roy = sh_up
            end

            if mode ~= "" then
              local net_sav = trunc_div(quad_cost - tot_roy, 1000)
                + (lc.gen_gain or 1) * ca.lic_gen_gain_bonus
              if lc.carries_peer_patent == true then
                net_sav = net_sav + ca.lic_peer_patent_bonus
              end
              if best_saving == nil or net_sav > best_saving then
                best_saving = net_sav
                chosen_license = {
                  vendor_id = lc.id,
                  license_mode = mode,
                  upfront_milli = upfront,
                }
              end
            end
          end
        end
      end
    end
  end

  return {
    embargo_toggles = embargo_toggles,
    publish_listings = publish_list,
    ranked_frontiers = ranked,
    emit_set_rd = emit_set_rd,
    chosen_frontiers = chosen_frontiers,
    desired_budget_milli = desired_budget,
    chosen_equity = chosen_equity,
    chosen_license = chosen_license,
  }
end

return M
