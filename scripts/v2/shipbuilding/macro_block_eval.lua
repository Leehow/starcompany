-- StarCompany V2 二维宏积木 (`HullShell x FitOut`) 规模突破、热电邻接、真空运动学、三场景微仿真、
-- 动态定名、三方客户估值报价与在港快速重装修定价脚本 (`scripts/v2/shipbuilding/macro_block_eval.lua`)
-- 全部数值从 `DATA.shipbuilding.macro_blocks_and_presets` 读取，纯整数确定性 Lua 5.4（零浮点、零 `/`、零 `^`）。

local M = {}
local H = {}

function H.has_substr(s, sub)
  if s == nil or sub == nil or sub == "" then
    return false
  end
  return string.find(s, sub, 1, true) ~= nil
end

function H.ln_milli_ratio(num, den)
  if den <= 0 or num <= den then
    return 0
  end
  local ONE = 1073741824
  local k = 0
  local n = num
  local d = den
  while n >= d * 2 do
    d = d * 2
    k = k + 1
  end
  while n > 4000000000 do
    n = n // 2
    d = d // 2
  end
  if d <= 0 then
    return 0
  end
  local r = (n * ONE) // d
  local y = ((r - ONE) * ONE) // (r + ONE)
  local y2 = (y * y) // ONE
  local term = y
  local s = y
  local denoms = { 3, 5, 7, 9, 11 }
  for i = 1, #denoms do
    term = (term * y2) // ONE
    s = s + (term // denoms[i])
  end
  local ln_rem = s * 2
  local LN2_Q30 = 744261118
  local total_q30 = k * LN2_Q30 + ln_rem
  return (total_q30 * 1000 + (ONE // 2)) // ONE
end

function H.is_ind_consumer(fo)
  return fo == "shipboard_arms_factory" or fo == "shipboard_component_workshop"
end

function H.is_ind_supplier(fo)
  return fo == "bulk_cargo_racks" or fo == "heavy_ore_solar_refinery" or fo == "shipboard_arms_factory"
end

function H.is_heat_buffer(fo)
  return fo == "field_hospital_bio_lab"
    or fo == "shipboard_arms_factory"
    or fo == "shipboard_component_workshop"
    or fo == "bulk_cargo_racks"
    or fo == "thermal_radiator_wing"
    or fo == "star_commercial_promenade"
end

function H.count_grid_cells(ch_cfg, cfg, fitouts_cfg, cells)
  local c = {
    cell_by_id = {},
    empty_corridor_cells = {},
    engine = 0,
    reactor = 0,
    bridge = 0,
    radiator = 0,
    heavy_gun = 0,
    spinal_supergun = 0,
    pd = 0,
    cargo = 0,
    factory = 0,
    comp_workshop = 0,
    promenade = 0,
    hangar = 0,
    refinery = 0,
    habitat = 0,
    marine = 0,
    firecontrol = 0,
    hospital = 0,
    honeycomb_shell = 0,
    open_bay_shell = 0,
    citadel_shell = 0,
    port_eng_u = 0,
    spine_eng_u = 0,
    stbd_eng_u = 0,
    civilian_cap_persons = 0,
    marine_cap_persons = 0,
    raw_watch_crew = 0,
    total_dry_units = 0,
    total_payload_and_prop_units = 0,
  }

  for i = 1, #cells do
    local cell = cells[i]
    c.cell_by_id[cell.cell_id] = cell
    c.total_dry_units = c.total_dry_units + (cell.dry_mass_units or 0)
    c.total_payload_and_prop_units = c.total_payload_and_prop_units
      + math.max((cell.wet_mass_units or 0) - (cell.dry_mass_units or 0), 0)

    if (cell.block_idx or -1) < 0 then
      c.empty_corridor_cells[#c.empty_corridor_cells + 1] = cell.cell_id
    end
    local sh = cell.shell or ""
    if sh == "honeycomb_cell_deck" then
      c.honeycomb_shell = c.honeycomb_shell + 1
    elseif sh == "open_mega_bay" then
      c.open_bay_shell = c.open_bay_shell + 1
    elseif sh == "armored_citadel_vault" then
      c.citadel_shell = c.citadel_shell + 1
    end

    local span_mult_bp = 10000
    if (cell.span_cells or 1) == 4 then
      span_mult_bp = cfg.span_4_mult_bp
    elseif (cell.span_cells or 1) == 2 then
      span_mult_bp = cfg.span_2_mult_bp
    end

    local fo = cell.fitout or ""
    if fo ~= "" then
      local fspec = fitouts_cfg[fo]
      local w_bp = (fspec and fspec.watch_weight_bp) or 10000
      c.raw_watch_crew = c.raw_watch_crew + ((ch_cfg.watch_crew_per_cell * w_bp) // 10000)

      if fo == "magnetic_torch_engine" then
        c.engine = c.engine + 1
        local ut = (1000 * span_mult_bp) // 10000
        if cell.col == 0 then
          c.port_eng_u = c.port_eng_u + ut
        elseif cell.col == 1 then
          c.spine_eng_u = c.spine_eng_u + ut
        else
          c.stbd_eng_u = c.stbd_eng_u + ut
        end
      elseif fo == "fusion_reactor_core" then
        c.reactor = c.reactor + 1
      elseif fo == "armored_command_bridge" then
        c.bridge = c.bridge + 1
      elseif fo == "thermal_radiator_wing" then
        c.radiator = c.radiator + 1
      elseif fo == "heavy_turret_or_spinal_mount" then
        c.heavy_gun = c.heavy_gun + 1
        if (cell.span_cells or 1) >= 2 and cell.is_spine == true then
          c.spinal_supergun = c.spinal_supergun + 1
        end
      elseif fo == "point_defense_array" then
        c.pd = c.pd + 1
      elseif fo == "bulk_cargo_racks" then
        c.cargo = c.cargo + 1
      elseif fo == "shipboard_arms_factory" then
        c.factory = c.factory + 1
      elseif fo == "shipboard_component_workshop" then
        c.comp_workshop = c.comp_workshop + 1
      elseif fo == "star_commercial_promenade" then
        c.promenade = c.promenade + 1
      elseif fo == "assault_shuttle_hangar" then
        c.hangar = c.hangar + 1
      elseif fo == "heavy_ore_solar_refinery" then
        c.refinery = c.refinery + 1
      elseif fo == "civilian_habitat_city" then
        c.habitat = c.habitat + 1
        local p_raw = (ch_cfg.habitat_persons_per_cell * span_mult_bp) // 10000
        c.civilian_cap_persons = c.civilian_cap_persons + math.max((p_raw + 500) // 1000, 1) * 1000
      elseif fo == "heavy_marine_barracks" then
        c.marine = c.marine + 1
        local m_raw = (ch_cfg.marine_persons_per_cell * span_mult_bp) // 10000
        c.marine_cap_persons = c.marine_cap_persons + math.max((m_raw + 500) // 1000, 1) * 1000
      elseif fo == "fire_control_supercomputer" then
        c.firecontrol = c.firecontrol + 1
      elseif fo == "field_hospital_bio_lab" then
        c.hospital = c.hospital + 1
      end
    end
  end
  return c
end

function H.compute_adjacency(ch_cfg, cfg, cells, cell_by_id, edges)
  local neighbors_of = {}
  for i = 1, #cells do
    neighbors_of[cells[i].cell_id] = {}
  end
  for i = 1, #edges do
    local u = edges[i][1]
    local v = edges[i][2]
    neighbors_of[u][#neighbors_of[u] + 1] = v
    neighbors_of[v][#neighbors_of[v] + 1] = u
  end

  local links = {}
  local cookoff_map = {}
  local direct_hot_hab = {}
  local weapon_direct_feed_bp = 0
  local engine_direct_feed_bp = 0
  local habitat_heat_disc_bp = 0
  local habitat_heating_bon_bp = 0
  local industrial_feed_bon_bp = 0

  for i = 1, #edges do
    local u = edges[i][1]
    local v = edges[i][2]
    local cu = cell_by_id[u]
    local cv = cell_by_id[v]
    local same_blk = ((cu.block_idx or -1) >= 0) and (cu.block_idx == cv.block_idx)
    if not same_blk then
      local pairs_uv = { { u, cu.fitout or "", v, cv.fitout or "" }, { v, cv.fitout or "", u, cu.fitout or "" } }
      for pi = 1, 2 do
        local src_id = pairs_uv[pi][1]
        local src_fo = pairs_uv[pi][2]
        local dst_id = pairs_uv[pi][3]
        local dst_fo = pairs_uv[pi][4]
        if src_fo == "fusion_reactor_core" then
          cookoff_map[dst_id] = true
          if dst_fo == "heavy_turret_or_spinal_mount" or dst_fo == "point_defense_array" then
            weapon_direct_feed_bp = math.min(weapon_direct_feed_bp + cfg.weapon_direct_feed_step_bp, cfg.weapon_direct_feed_cap_bp)
            links[#links + 1] = {
              from_cell = src_id,
              to_cell = dst_id,
              kind = "golden_direct_feed",
              effect_bp = cfg.weapon_direct_feed_step_bp,
              cookoff_warning = true,
              note_zh = "反应堆 #" .. tostring(src_id) .. " → 武备 #" .. tostring(dst_id) .. " 金色直连快充 (+12% 充能火力；注意核心击穿殉爆波及圈)",
            }
          elseif dst_fo == "magnetic_torch_engine" then
            engine_direct_feed_bp = math.min(engine_direct_feed_bp + cfg.engine_direct_feed_step_bp, cfg.engine_direct_feed_cap_bp)
            links[#links + 1] = {
              from_cell = src_id,
              to_cell = dst_id,
              kind = "golden_direct_feed",
              effect_bp = cfg.engine_direct_feed_step_bp,
              cookoff_warning = true,
              note_zh = "反应堆 #" .. tostring(src_id) .. " → 火炬引擎 #" .. tostring(dst_id) .. " 等离子直连导流 (+9% 推力转换率；注意殉爆波及圈)",
            }
          elseif dst_fo == "civilian_habitat_city" then
            direct_hot_hab[dst_id] = true
            habitat_heat_disc_bp = habitat_heat_disc_bp + cfg.habitat_heat_discomfort_step_bp
            links[#links + 1] = {
              from_cell = src_id,
              to_cell = dst_id,
              kind = "habitat_heat_discomfort",
              effect_bp = -cfg.habitat_heat_discomfort_step_bp,
              cookoff_warning = true,
              note_zh = "反应堆 #" .. tostring(src_id) .. " 紧贴居住舱 #" .. tostring(dst_id) .. "：舱壁高温辐射降低宜居与客运估值 (-15%，建议中间隔一格医院/工坊/货舱转余热供暖)",
            }
          end
        end
      end

      local fu = cu.fitout or ""
      local fv = cv.fitout or ""
      local is_ind = ((H.is_ind_consumer(fu) and H.is_ind_supplier(fv)) or (H.is_ind_supplier(fu) and H.is_ind_consumer(fv))) and (fu ~= fv)
      if is_ind then
        industrial_feed_bon_bp = math.min(industrial_feed_bon_bp + cfg.industrial_feed_step_bp, cfg.industrial_feed_cap_bp)
        links[#links + 1] = {
          from_cell = u,
          to_cell = v,
          kind = "industrial_feed_loop",
          effect_bp = cfg.industrial_feed_step_bp,
          cookoff_warning = false,
          note_zh = "工业舱 #" .. tostring(u) .. " ↔ #" .. tostring(v) .. " 合金超导直供流水线 (+15% 随舰精密部件与损管备件自造率)",
        }
      end
    end
  end

  for i = 1, #cells do
    local hc = cells[i]
    local hid = hc.cell_id
    if (hc.fitout or "") == "civilian_habitat_city" and direct_hot_hab[hid] ~= true then
      local nbs = neighbors_of[hid] or {}
      local buffered_from = -1
      for ni = 1, #nbs do
        local bid = nbs[ni]
        local bc = cell_by_id[bid]
        if bc ~= nil and H.is_heat_buffer(bc.fitout or "") then
          local bnbs = neighbors_of[bid] or {}
          local touches_reactor = false
          for ri = 1, #bnbs do
            local rc = cell_by_id[bnbs[ri]]
            if rc ~= nil and (rc.fitout or "") == "fusion_reactor_core" then
              touches_reactor = true
              break
            end
          end
          if touches_reactor then
            buffered_from = bid
            break
          end
        end
      end
      if buffered_from >= 0 then
        habitat_heating_bon_bp = math.min(habitat_heating_bon_bp + cfg.habitat_heating_step_bp, cfg.habitat_heating_cap_bp)
        links[#links + 1] = {
          from_cell = buffered_from,
          to_cell = hid,
          kind = "waste_heat_district_heating",
          effect_bp = cfg.habitat_heating_step_bp,
          cookoff_warning = false,
          note_zh = "缓冲舱 #" .. tostring(buffered_from) .. " 将反应堆余热导入居住社区 #" .. tostring(hid) .. " (+8% 维生舒适度与补给节能)",
        }
      end
    end
  end

  local cookoff_cells = {}
  local has_cookoff = false
  for cid = 0, ch_cfg.cell_count - 1 do
    if cookoff_map[cid] == true then
      cookoff_cells[#cookoff_cells + 1] = cid
      has_cookoff = true
    end
  end

  return {
    neighbors_of = neighbors_of,
    links = links,
    cookoff_cells = cookoff_cells,
    has_cookoff = has_cookoff,
    weapon_direct_feed_bp = weapon_direct_feed_bp,
    engine_direct_feed_bp = engine_direct_feed_bp,
    habitat_heat_disc_bp = habitat_heat_disc_bp,
    habitat_heating_bon_bp = habitat_heating_bon_bp,
    industrial_feed_bon_bp = industrial_feed_bon_bp,
  }
end

function H.compute_bom_and_cost(mb, ch_cfg, cfg, shells_cfg, fitouts_cfg, ctx, cells)
  local mass_scale = ch_cfg.mass_scale
  local proc_spec = mb.processes[ctx.process_id or "proc_standard"] or mb.processes.proc_standard
  local keel_spec = mb.keel_materials[ctx.keel_material or "standard_steel"] or mb.keel_materials.standard_steel
  local girder_alloy_bp = 10000
  if ctx.reinforce_steel_girders == true then
    girder_alloy_bp = mb.structural_graph_params.girder_alloy_cost_bp
  end

  local alloys_m = cfg.bom_base_alloys * mass_scale
  local armor_m = cfg.bom_base_armor * mass_scale
  local comp_m = cfg.bom_base_composites * mass_scale
  local sc_m = cfg.bom_base_sc * mass_scale
  local mach_m = (cfg.bom_base_machinery or 4000) * mass_scale
  local fitout_mach_cell = cfg.bom_fitout_machinery_per_cell or 450
  local ai_m = (cfg.bom_base_ai_cores or 2000) * mass_scale
  local energy_m = cfg.bom_base_energy * mass_scale
  local cg_m = 0
  local labor_h = ch_cfg.base_labor_hours
  local labor_scale = CTX.isqrt(mass_scale * 4) * ch_cfg.cell_labor_mult

  for i = 1, #cells do
    local c = cells[i]
    local sh = c.shell or ""
    if sh ~= "" then
      local ss = shells_cfg[sh]
      if ss ~= nil then
        alloys_m = alloys_m + ss.bom_alloys * mass_scale
        armor_m = armor_m + ss.bom_armor * mass_scale
        comp_m = comp_m + ss.bom_composites * mass_scale
        labor_h = labor_h + ss.bom_labor * labor_scale
      end
    end
    local fo = c.fitout or ""
    if fo ~= "" then
      local fs = fitouts_cfg[fo]
      if fs ~= nil then
        local bw = fs.bom_weights
        alloys_m = alloys_m + bw.alloys * mass_scale
        armor_m = armor_m + bw.armor * mass_scale
        comp_m = comp_m + bw.composites * mass_scale
        sc_m = sc_m + bw.superconductors * mass_scale
        mach_m = mach_m + fitout_mach_cell * mass_scale
        ai_m = ai_m + (bw.ai_cores or 0) * mass_scale
        energy_m = energy_m + bw.energy * mass_scale
        cg_m = cg_m + bw.consumer_goods * mass_scale
        labor_h = labor_h + bw.labor * labor_scale
      end
    end
  end

  comp_m = (comp_m * keel_spec.composites_mult_bp) // 10000
  sc_m = sc_m + keel_spec.extra_sc_per_scale * mass_scale
  alloys_m = (alloys_m * girder_alloy_bp) // 10000

  local p_bp = proc_spec.cost_mult_bp
  local k_bp = keel_spec.cost_mult_bp
  local h_bp = ch_cfg.hull_economy_cost_bp

  local al_q = math.max((((((alloys_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
  local ar_q = math.max((((((armor_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
  local co_q = math.max((((((comp_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
  local sc_q = math.max((((((sc_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
  local ma_q = math.max((((((mach_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
  local ai_q = 0
  local en_q = math.max((((((energy_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
  local cg_q = 0
  local bom_milli = {
    alloys = al_q,
    armor_plate = ar_q,
    composites = co_q,
    superconductors = sc_q,
    machinery = ma_q,
    energy = en_q,
  }
  if ai_m > 0 then
    ai_q = math.max((((((ai_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
    bom_milli.ai_cores = ai_q
  end
  if cg_m > 0 then
    cg_q = math.max((((((cg_m * p_bp) // 10000) * k_bp) // 10000) * h_bp) // 10000, 1000)
    bom_milli.consumer_goods = cg_q
  end

  local final_labor = CTX.clamp((labor_h * p_bp) // 10000, 60, 4000000)
  local bom_cost_raw = al_q * cfg.price_alloys
    + ar_q * cfg.price_armor_plate
    + co_q * cfg.price_composites
    + sc_q * cfg.price_superconductors
    + ma_q * (cfg.price_machinery or 10)
    + ai_q * (cfg.price_ai_cores or 12)
    + en_q * cfg.price_energy
    + cg_q * cfg.price_consumer_goods
  local estimated_cost_milli = math.max(bom_cost_raw + final_labor * cfg.price_labor_hour, cfg.min_estimated_cost_milli)
  return bom_milli, final_labor, estimated_cost_milli
end

function H.run_frontline_sim(ch_cfg, cfg, shells_cfg, cells, cell_by_id, duty_cycle_bp, sustained_fp, raw_peak_fp, pd_cells, fc_cells, bridge_cells, has_cookoff, launch_safe)
  local rows = ch_cfg.grid_rows
  local mass_scale = ch_cfg.mass_scale
  local fcfg = cfg.frontline_sim
  local salvo_per_col = fcfg.salvo_per_col * mass_scale
  local missile_salvo = math.max(fcfg.missile_salvo_base * mass_scale - pd_cells * fcfg.pd_missile_intercept * mass_scale, 0)

  local breached_set = {}
  local depress_set = {}
  local core_intact = true
  local empty_penetrations = 0
  local _ = cells

  for col = 0, 2 do
    local rem = salvo_per_col + (missile_salvo // 3)
    for row = 0, rows - 1 do
      if rem <= 0 then
        break
      end
      local cid = row * 3 + col
      local cell = cell_by_id[cid]
      local sh = cell and (cell.shell or "") or ""
      if sh == "" then
        if row == 0 then
          empty_penetrations = empty_penetrations + 1
        end
      else
        local sh_spec = shells_cfg[sh]
        local stop_power = ((sh_spec and sh_spec.frontline_stop_power_factor) or 80) * mass_scale
        if rem > stop_power then
          breached_set[cid] = true
          if sh == "open_mega_bay" then
            depress_set[cid] = true
          end
          local fo = cell.fitout or ""
          if fo == "fusion_reactor_core" or fo == "armored_command_bridge" then
            core_intact = false
          end
          rem = rem - stop_power
        else
          rem = 0
        end
      end
    end
  end

  local breached_cells = {}
  local depress_cells = {}
  for cid = 0, ch_cfg.cell_count - 1 do
    if breached_set[cid] == true then
      breached_cells[#breached_cells + 1] = cid
    end
    if depress_set[cid] == true then
      depress_cells[#depress_cells + 1] = cid
    end
  end

  local lock_mult_bp = fcfg.lock_base_bp
    + math.min(bridge_cells, 2) * fcfg.lock_bridge_bp
    + math.min(fc_cells, 2) * fcfg.lock_firecontrol_bp
  local round1_fp = raw_peak_fp
  if duty_cycle_bp < fcfg.burst_min_duty_bp then
    round1_fp = (raw_peak_fp * duty_cycle_bp * 13) // 100000
  end
  local six_round_avg_fp = (round1_fp + sustained_fp * 5) // 6
  local effective_dps = (six_round_avg_fp * lock_mult_bp) // 10000

  local breach_pen = (#breached_cells) * fcfg.breach_pen_bp + (#depress_cells) * fcfg.depress_pen_bp
  local core_pen = (core_intact and 0) or fcfg.core_lost_pen_bp
  local struct_pen = (launch_safe and 0) or fcfg.unsafe_pen_bp
  local survival_bp = CTX.clamp(math.max(10000 - (breach_pen + core_pen + struct_pen), 0), 800, 9900)

  local ref_peer_dps = math.max((fcfg.ref_peer_dps_base * mass_scale * ch_cfg.weapon_scale_fp_bp) // 10000, 1)
  local dps_ratio_bp = CTX.clamp((effective_dps * 6500) // ref_peer_dps, 0, 8500)
  local score_bp = CTX.clamp((survival_bp * fcfg.survival_weight_pct + dps_ratio_bp * fcfg.dps_weight_pct) // 100, 400, 10000)

  local highlights = {}
  if duty_cycle_bp < 7500 and raw_peak_fp > 0 then
    highlights[#highlights + 1] = "供能/排热不足：火炮轮流降频开火（持续占空比仅 "
      .. tostring(duty_cycle_bp // 100) .. "." .. tostring((duty_cycle_bp % 100) // 10)
      .. "%），有效持续火力大幅缩水"
  elseif raw_peak_fp > 0 then
    highlights[#highlights + 1] = "供电与热控充沛：6 回合主炮持续占空比 "
      .. tostring(duty_cycle_bp // 100) .. "." .. tostring((duty_cycle_bp % 100) // 10)
      .. "%，有效火力 " .. tostring(effective_dps // 1000) .. " kMW"
  end
  if empty_penetrations > 0 then
    highlights[#highlights + 1] = "舰首存在 " .. tostring(empty_penetrations) .. " 处留空骨架走廊，敌方穿甲弹零阻挡直穿内层舱段！"
  end
  if has_cookoff and (not core_intact) then
    highlights[#highlights + 1] = "核心井遭重创触发邻舱高能殉爆波及警告！"
  elseif core_intact then
    highlights[#highlights + 1] = "正面装甲与蜂窝隔舱成功遮挡中轴反应堆与中央舰桥。"
  end

  return {
    scenario_id = "frontline_battle",
    title_zh = "正面主力交火",
    score_bp = score_bp,
    survival_bp = survival_bp,
    payload_or_dps_metric = math.max(effective_dps, 0),
    core_or_bridge_held = core_intact,
    breached_cells = breached_cells,
    depressurized_cells = depress_cells,
    highlights = highlights,
  }
end

function H.run_boarding_sim(ch_cfg, cfg, shells_cfg, cells, cell_by_id, neighbors_of, pd_cells, hangar_cells, marine_cells, hospital_cells, sustained_fp)
  local rows = ch_cfg.grid_rows
  local mass_scale = ch_cfg.mass_scale
  local bcfg = cfg.boarding_sim

  local intercept_bp = CTX.clamp(
    pd_cells * bcfg.pd_intercept_bp
      + hangar_cells * bcfg.hangar_intercept_bp
      + (sustained_fp // math.max(bcfg.fp_intercept_div * mass_scale, 1)) * bcfg.fp_intercept_step_bp,
    0,
    bcfg.max_intercept_bp
  )
  local raiders_landed = math.max(10000 - intercept_bp, 2200)

  local breached = {}
  local depress_set = {}
  local corridor_rush_pen = 0
  local honeycomb_choke_def = 0
  local civ_exposed_loss = 0

  local mid_row = rows // 2
  local flank_cols = { 0, 2 }
  for fi = 1, #flank_cols do
    local entry_cid = mid_row * 3 + flank_cols[fi]
    breached[#breached + 1] = entry_cid
    local entry = cell_by_id[entry_cid]
    local sh = entry and (entry.shell or "") or ""
    if sh == "" then
      corridor_rush_pen = corridor_rush_pen + bcfg.empty_corridor_rush_pen
    elseif sh == "open_mega_bay" then
      depress_set[entry_cid] = true
      corridor_rush_pen = corridor_rush_pen + shells_cfg.open_mega_bay.boarding_corridor_rush_pen
      local fo = entry.fitout or ""
      if fo == "star_commercial_promenade" then
        civ_exposed_loss = civ_exposed_loss + bcfg.promenade_civ_loss
      elseif fo == "bulk_cargo_racks" then
        civ_exposed_loss = civ_exposed_loss + bcfg.cargo_civ_loss
      end
      local nbs = neighbors_of[entry_cid] or {}
      for ni = 1, #nbs do
        local nb_id = nbs[ni]
        local nb_c = cell_by_id[nb_id]
        if nb_c ~= nil and entry.block_idx >= 0 and nb_c.block_idx == entry.block_idx then
          depress_set[nb_id] = true
        end
      end
    else
      local sh_spec = shells_cfg[sh]
      honeycomb_choke_def = honeycomb_choke_def + ((sh_spec and sh_spec.boarding_choke_def) or 850)
    end
  end

  local depress_cells = {}
  local dep_str_parts = {}
  for cid = 0, ch_cfg.cell_count - 1 do
    if depress_set[cid] == true then
      depress_cells[#depress_cells + 1] = cid
      dep_str_parts[#dep_str_parts + 1] = tostring(cid)
    end
  end

  local spine_honeycomb = 0
  for i = 1, #cells do
    if cells[i].col == 1 and (cells[i].shell or "") == "honeycomb_cell_deck" then
      spine_honeycomb = spine_honeycomb + 1
    end
  end

  local garrison = bcfg.base_garrison
    + marine_cells * bcfg.marine_garrison
    + honeycomb_choke_def
    + spine_honeycomb * bcfg.spine_honeycomb_garrison
    + hospital_cells * bcfg.hospital_garrison
  local eff_push = math.max(raiders_landed + corridor_rush_pen, 1000)
  local bridge_held = (garrison * 11 >= eff_push * 8)
  local repelled_bp = CTX.clamp((garrison * 8500) // (eff_push + 2500), 1000, 9900)

  local med_mit_bp = (hospital_cells > 0 and bcfg.hospital_mitigation_bp) or 10000
  local net_civ_loss = ((civ_exposed_loss + ((10000 - repelled_bp) // 2)) * med_mit_bp) // 10000
  local survival_bp = CTX.clamp(10000 - net_civ_loss, 1200, 9900)
  local bonus_pts = (bridge_held and bcfg.bridge_held_bonus_pts) or 0
  local score_bp = CTX.clamp((repelled_bp * 50 + survival_bp * 50 + bonus_pts) // 100, 500, 10000)

  local highlights = {}
  if #depress_cells > 0 then
    highlights[#highlights + 1] = "侧舷通高巨舱 [" .. table.concat(dep_str_parts, ", ")
      .. "] 破口后整舱瞬间失压且缺乏掩体，跳帮敌军快速突入！"
  else
    highlights[#highlights + 1] = "外舷蜂窝隔舱/装甲平台破口自动闭锁，成功阻断失压蔓延。"
  end
  if marine_cells > 0 then
    highlights[#highlights + 1] = "舰上 " .. tostring(marine_cells) .. " 座重装陆战队兵营依托气密闸门反击，跳帮击退率 "
      .. tostring(repelled_bp // 100) .. "." .. tostring((repelled_bp % 100) // 10) .. "%"
  end
  if hospital_cells > 0 then
    highlights[#highlights + 1] = "战地医院及时救治失压与巷战伤员，乘员与货损大幅降低 -45%。"
  end

  return {
    scenario_id = "pirate_boarding",
    title_zh = "海盗侧舷破舱跳帮",
    score_bp = score_bp,
    survival_bp = survival_bp,
    payload_or_dps_metric = repelled_bp,
    core_or_bridge_held = bridge_held,
    breached_cells = breached,
    depressurized_cells = depress_cells,
    highlights = highlights,
  }
end

function H.run_escape_sim(cfg, loaded_accel_milli, max_full_load_hops, trim_loss_bp, max_edge_util_bp, heat_diss_milli, base_heat_gen_milli, hospital_cells, pd_cells)
  local ecfg = cfg.escape_sim
  local speed_bp = CTX.clamp((loaded_accel_milli * ecfg.speed_num) // ecfg.speed_den, 600, 9800)
  local range_bp = CTX.clamp((max_full_load_hops * ecfg.range_num) // ecfg.range_den, 800, 9800)
  local trim_pen_bp = (trim_loss_bp * 3) // 4

  local struct_pen_bp = 0
  if max_edge_util_bp > 10000 then
    struct_pen_bp = ecfg.crack_shock_pen_bp
  elseif max_edge_util_bp > 9000 then
    struct_pen_bp = ecfg.orange_shock_pen_bp
  end

  local thermal_pen_bp = (heat_diss_milli < base_heat_gen_milli and ecfg.thermal_plume_pen_bp) or 0
  local evade_bonus = hospital_cells * ecfg.hospital_evade_bp + pd_cells * ecfg.pd_evade_bp

  local raw_escape = ((speed_bp * 52 + range_bp * 48) // 100) + evade_bonus - trim_pen_bp - struct_pen_bp - thermal_pen_bp
  local delivered_bp = CTX.clamp(raw_escape, 800, 9900)
  local escaped_cleanly = (delivered_bp >= ecfg.clean_escape_min_bp) and (max_edge_util_bp <= 10000)

  local acc_whole = loaded_accel_milli // 1000
  local acc_frac = (math.abs(loaded_accel_milli) % 1000) // 10
  local acc_frac_str = tostring(acc_frac)
  if acc_frac < 10 then
    acc_frac_str = "0" .. acc_frac_str
  end
  local highlights = {
    "满载紧急加速 " .. tostring(acc_whole) .. "." .. acc_frac_str .. "g · 满仓可迂回 "
      .. tostring(max_full_load_hops) .. " 跳，货物与居民安全交付率 "
      .. tostring(delivered_bp // 100) .. "." .. tostring((delivered_bp % 100) // 10) .. "%"
  }
  if trim_loss_bp >= 400 then
    highlights[#highlights + 1] = "偏心喷管导致紧急规避时发生横滚降推，拖慢脱离速度！"
  end
  if max_edge_util_bp > 10000 then
    highlights[#highlights + 1] = "主龙骨剪切超限：满载强行拉起过载时发生结构裂纹损伤！"
  end

  return {
    scenario_id = "leviathan_escape",
    title_zh = "满载遭遇巨兽逃逸",
    score_bp = delivered_bp,
    survival_bp = delivered_bp,
    payload_or_dps_metric = loaded_accel_milli,
    core_or_bridge_held = escaped_cleanly,
    breached_cells = {},
    depressurized_cells = {},
    highlights = highlights,
  }
end

function H.classify_title(chassis, pref_hc, pop_cap, cargo_c, prom_c, hab_c, hangar_c, marine_c, fac_c, ref_c, gun_c, pd_c, fl_score_bp)
  local armed = (gun_c + pd_c) > 0
  local trade_score = cargo_c * 3 + prom_c * 3
  local liner_score = hab_c * 3
  local assault_score = hangar_c * 4 + marine_c * 3
  local ind_score = fac_c * 4 + ref_c * 4
  local war_score = gun_c * 4 + pd_c * 2 + (fl_score_bp // 2500)

  if chassis == "titan" then
    if pop_cap >= 1500000 and liner_score >= gun_c * 2 then
      return "星海移动都会泰坦", "space_city_titan", "battleship"
    elseif ind_score >= 8 then
      return "深空铸造工业泰坦", "industrial_titan", "battleship"
    elseif assault_score >= 10 then
      return "星际远征跳帮母舰泰坦", "assault_titan", "battleship"
    else
      return "天穹决战主力泰坦", "dreadnought_titan", "battleship"
    end
  elseif chassis == "capital" then
    if trade_score >= liner_score and trade_score >= ind_score and trade_score >= assault_score and (cargo_c + prom_c) >= 2 then
      return (armed and "巨型远洋武装商船") or "远洋巨型重货方舟", "armed_merchantman", "battleship"
    elseif liner_score > trade_score and liner_score >= ind_score and liner_score >= assault_score and hab_c >= 2 then
      return (armed and "装甲星际客轮") or "星际远洋移民邮轮", "armed_star_liner", "battleship"
    elseif assault_score >= war_score and hangar_c >= 1 and marine_c >= 1 then
      return "跳帮突击母舰", "assault_carrier", "battleship"
    elseif ind_score >= 4 then
      local t = (fac_c >= ref_c and hangar_c > 0 and "远征军火突击母舰") or "深空工业母舰"
      return t, "industrial_ark", "battleship"
    else
      return "主力决战巨舰", "dreadnought", "battleship"
    end
  elseif chassis == "medium" then
    if hab_c >= 2 and liner_score >= trade_score and gun_c <= 1 then
      local hc = (pref_hc ~= "" and pref_hc) or "colony"
      return (armed and "武装星际移民客轮") or "边疆生态殖民方舟", "armed_star_liner", hc
    elseif trade_score >= 5 then
      return "中型远洋武装商船", "armed_merchantman", "cruiser"
    elseif assault_score >= 6 then
      return "两栖跳帮突击巡洋舰", "assault_carrier", "cruiser"
    elseif ind_score >= 4 then
      return "随队军火支援母舰", "industrial_ark", "cruiser"
    else
      return "重装主力巡洋舰", "cruiser_combatant", "cruiser"
    end
  else
    if ref_c >= 1 and gun_c == 0 then
      return "深空采掘精炼船", "mining_vessel", (pref_hc ~= "" and pref_hc) or "mining"
    elseif (cargo_c + prom_c) >= 2 and gun_c <= 1 then
      local hc = (pref_hc ~= "" and pref_hc) or "freighter"
      return (armed and "轻型武装快运货船") or "星际标准物流货船", "armed_freighter", hc
    elseif gun_c == 0 and pd_c <= 1 then
      return "远航深空勘探艇", "survey_cutter", (pref_hc ~= "" and pref_hc) or "survey"
    elseif gun_c >= 2 then
      return "重火力突击驱逐舰", "strike_destroyer", (pref_hc ~= "" and pref_hc) or "destroyer"
    else
      return "高速近防护航舰", "escort_corvette", (pref_hc ~= "" and pref_hc) or "corvette"
    end
  end
end

function H.compute_quotes(ch_cfg, cfg, dyn_name, est_cost_milli, duty_bp, weapon_cells, cargo_cap_milli, pop_cap, comm_inc_milli, repair_bp, heat_disc_bp, heat_bon_bp, launch_safe, fl, bd, esc)
  local qcfg = cfg.customer_quotes
  local mass_scale = ch_cfg.mass_scale
  local cell_scale_bp = (ch_cfg.cell_count * 10000) // 6
  local mono_bp = ch_cfg.monopoly_tier_mult_bp
  local unsafe_bp = (launch_safe and 10000) or qcfg.unsafe_mult_bp

  local gun_pen_bp = 0
  if weapon_cells > 0 and duty_bp < qcfg.gun_waste_duty_threshold_bp then
    gun_pen_bp = ((qcfg.gun_waste_duty_threshold_bp - duty_bp) * qcfg.gun_waste_slope_pct) // 100
  end
  local cost_raw = math.max(est_cost_milli, 1000)

  local navy_perf = ((fl.score_bp * qcfg.navy_w_frontline + bd.score_bp * qcfg.navy_w_boarding + esc.score_bp * qcfg.navy_w_escape) // 100)
    + (repair_bp // 5) - gun_pen_bp
  local navy_rating = CTX.clamp(navy_perf, 500, 14500)
  local navy_anchor = (((qcfg.navy_anchor_base * mass_scale * cell_scale_bp) // 10000) * mono_bp) // 10000
  local navy_wtp = math.max((((navy_anchor * navy_rating) // qcfg.navy_rating_den) * unsafe_bp) // 10000, 10000)
  local navy_margin = CTX.clamp(CTX.mul_div_round(navy_wtp - cost_raw, 10000, cost_raw), -9500, 35000)
  local navy_reasons = {
    "正面主力交火评分 " .. tostring(fl.score_bp // 100) .. "." .. tostring((fl.score_bp % 100) // 10)
      .. "% · 侧舷反跳帮评分 " .. tostring(bd.score_bp // 100) .. "." .. tostring((bd.score_bp % 100) // 10) .. "%"
  }
  if gun_pen_bp > 0 then
    navy_reasons[#navy_reasons + 1] = "扣减虚高无电火炮溢价 (-" .. tostring(gun_pen_bp // 100) .. "." .. tostring((gun_pen_bp % 100) // 10)
      .. "%)：持续供电/散热占空比仅 " .. tostring(duty_bp // 100) .. "." .. tostring((duty_bp % 100) // 10) .. "%"
  end
  if repair_bp > 0 then
    navy_reasons[#navy_reasons + 1] = "随舰兵工自造弹药备件增益 +" .. tostring(repair_bp // 100) .. "." .. tostring((repair_bp % 100) // 10) .. "%"
  end

  local cargo_score = CTX.clamp(
    ((cargo_cap_milli * 3200) // math.max(280000 * mass_scale, 1))
      + ((comm_inc_milli * 2400) // math.max(150000 * mass_scale, 1)),
    0,
    7200
  )
  local merch_perf = ((cargo_score * qcfg.merch_w_cargo + esc.score_bp * qcfg.merch_w_escape + bd.score_bp * qcfg.merch_w_boarding) // 100)
    - (gun_pen_bp // 2) - (heat_disc_bp // 3)
  local merch_rating = CTX.clamp(merch_perf, 400, 14500)
  local merch_anchor = (((qcfg.merch_anchor_base * mass_scale * cell_scale_bp) // 10000) * mono_bp) // 10000
  local merch_wtp = math.max((((merch_anchor * merch_rating) // qcfg.merch_rating_den) * unsafe_bp) // 10000, 10000)
  local merch_margin = CTX.clamp(CTX.mul_div_round(merch_wtp - cost_raw, 10000, cost_raw), -9500, 35000)
  local merch_reasons = {
    "有效远洋货舱 " .. tostring(cargo_cap_milli // 1000) .. " 吨 · 巨兽逃逸货物保全率 "
      .. tostring(esc.survival_bp // 100) .. "." .. tostring((esc.survival_bp % 100) // 10) .. "%"
  }
  if comm_inc_milli > 0 then
    merch_reasons[#merch_reasons + 1] = "星际商业街靠港创收 +" .. tostring(comm_inc_milli // 1000) .. " Cr/港次"
  end
  if gun_pen_bp > 0 then
    merch_reasons[#merch_reasons + 1] = "无效无电炮塔挤占货舱净空并拖累满载逃逸航速，商团大幅压价"
  end

  local pop_ref = math.max(ch_cfg.habitat_persons_per_cell * 3, 1)
  local pax_score = CTX.clamp((pop_cap * 5600) // pop_ref, 0, 7600)
  local voy_perf = ((pax_score * qcfg.voy_w_pax + bd.score_bp * qcfg.voy_w_boarding + esc.score_bp * qcfg.voy_w_escape) // 100)
    + (heat_bon_bp // 2) - heat_disc_bp - (gun_pen_bp // 2)
  local voy_rating = CTX.clamp(voy_perf, 400, 14500)
  local voy_anchor = (((qcfg.voy_anchor_base * mass_scale * cell_scale_bp) // 10000) * mono_bp) // 10000
  local voy_wtp = math.max((((voy_anchor * voy_rating) // qcfg.voy_rating_den) * unsafe_bp) // 10000, 10000)
  local voy_margin = CTX.clamp(CTX.mul_div_round(voy_wtp - cost_raw, 10000, cost_raw), -9500, 35000)
  local voy_reasons = {
    "可承载舰城总人口 " .. tostring(pop_cap) .. " 人 · 跳帮与失压乘员存活率 "
      .. tostring(bd.survival_bp // 100) .. "." .. tostring((bd.survival_bp % 100) // 10) .. "%"
  }
  if heat_disc_bp > 0 then
    voy_reasons[#voy_reasons + 1] = "反应堆紧贴居住社区引发高温不适，世家与移民团扣减宜居溢价"
  elseif heat_bon_bp > 0 then
    voy_reasons[#voy_reasons + 1] = "缓冲舱余热供暖提升深空宜居度，获远洋客运溢价"
  end

  return {
    navy_quote = {
      buyer_id = "imperial_admiralty",
      buyer_name_zh = "帝国海军部",
      willingness_to_pay_milli = navy_wtp,
      estimated_build_cost_milli = est_cost_milli,
      projected_margin_bp = navy_margin,
      rating_bp = navy_rating,
      verdict_zh = "定名评估：「" .. dyn_name .. "」舰队作战价值",
      reasons = navy_reasons,
    },
    merchant_quote = {
      buyer_id = "merchant_consortium",
      buyer_name_zh = "星际远洋贸易财团",
      willingness_to_pay_milli = merch_wtp,
      estimated_build_cost_milli = est_cost_milli,
      projected_margin_bp = merch_margin,
      rating_bp = merch_rating,
      verdict_zh = "定名评估：「" .. dyn_name .. "」干线货运与商业价值",
      reasons = merch_reasons,
    },
    voyager_quote = {
      buyer_id = "chartered_voyager_houses",
      buyer_name_zh = "行商世家与远洋移民船团",
      willingness_to_pay_milli = voy_wtp,
      estimated_build_cost_milli = est_cost_milli,
      projected_margin_bp = voy_margin,
      rating_bp = voy_rating,
      verdict_zh = "定名评估：「" .. dyn_name .. "」移动舰城与武装远航价值",
      reasons = voy_reasons,
    },
  }
end

function H.resolve_skus(skus_in, cnt)
  local skus = skus_in or {}
  local s = {
    thruster = skus.thruster or { id = "comp_gen0_thruster", subtype = "", fom_bp = 10000 },
    reactor = skus.reactor or { id = "comp_gen0_fusion_reactor", subtype = "", fom_bp = 10000 },
    hull = skus.hull_honeycomb or { id = "comp_gen0_shell_ceramic", subtype = "", fom_bp = 10000 },
    radiator = skus.radiator or { id = "comp_gen0_radiator", subtype = "", fom_bp = 10000 },
    control = skus.control or { id = "comp_gen0_avionics", subtype = "", fom_bp = 10000 },
    heavy_w = skus.heavy_weapon or { id = "comp_gen0_railgun", subtype = "", fom_bp = 10000 },
    pd_w = skus.pd_weapon or { id = "comp_gen0_pd", subtype = "", fom_bp = 10000 },
    hab = skus.hab_cabin or { id = "comp_gen0_crew_hab", subtype = "", fom_bp = 10000 },
    cargo = skus.cargo_cabin or { id = "comp_gen0_cargo", subtype = "", fom_bp = 10000 },
  }
  if cnt.honeycomb_shell < cnt.open_bay_shell and skus.hull_open ~= nil then
    s.hull = skus.hull_open
  end
  s.thruster_d = CTX.clamp((s.thruster.fom_bp or 10000) - 10000, 0, 3500)
  s.reactor_d = CTX.clamp((s.reactor.fom_bp or 10000) - 10000, 0, 3500)
  s.hull_d = CTX.clamp((s.hull.fom_bp or 10000) - 10000, 0, 3500)
  s.radiator_d = CTX.clamp((s.radiator.fom_bp or 10000) - 10000, 0, 3500)
  s.control_d = CTX.clamp((s.control.fom_bp or 10000) - 10000, 0, 3500)
  s.heavy_w_d = CTX.clamp((s.heavy_w.fom_bp or 10000) - 10000, 0, 3500)
  s.pd_w_d = CTX.clamp((s.pd_w.fom_bp or 10000) - 10000, 0, 3500)
  s.cabin_d = CTX.clamp((s.hab.fom_bp or 10000) - 10000, 0, 3500)
  return s
end

function H.compute_power_and_kinematics(chassis, ch_cfg, cfg, fitouts_cfg, cell_total, cnt, adj, s)
  local mass_scale = ch_cfg.mass_scale
  local pk = {}

  local power_unit = (((cfg.reactor_base_power_milli * mass_scale * ch_cfg.reactor_scale_density_bp) // 10000) * (10000 + s.reactor_d)) // 10000
  pk.power_gen_milli = math.max(cnt.reactor * power_unit + cnt.refinery * (cfg.refinery_aux_power_milli * mass_scale), 0)

  local ws_fo = fitouts_cfg.shipboard_component_workshop
  pk.workshop_power_draw_milli = cnt.comp_workshop * ws_fo.power_draw_unit_milli * mass_scale
  pk.workshop_heat_gen_milli = cnt.comp_workshop * ws_fo.heat_gen_unit_milli * mass_scale
  pk.workshop_industrial_mass_milli = cnt.comp_workshop * (ws_fo.equip_dry_mass_units + ws_fo.payload_mass_units) * mass_scale * cfg.unit_to_milli_tons
  local fab_base = 0
  if chassis == "capital" then
    fab_base = ws_fo.daily_component_fab_capital_milli
  elseif chassis == "titan" then
    fab_base = ws_fo.daily_component_fab_titan_milli
  end
  pk.daily_component_fab_rating_milli = ((cnt.comp_workshop * fab_base) * (10000 + adj.industrial_feed_bon_bp)) // 10000

  pk.base_power_draw_milli = math.max(
    (cfg.base_hull_power_draw_milli
      + cnt.engine * fitouts_cfg.magnetic_torch_engine.power_draw_unit_milli
      + cnt.bridge * fitouts_cfg.armored_command_bridge.power_draw_unit_milli
      + cnt.firecontrol * fitouts_cfg.fire_control_supercomputer.power_draw_unit_milli
      + cnt.habitat * fitouts_cfg.civilian_habitat_city.power_draw_unit_milli
      + cnt.promenade * fitouts_cfg.star_commercial_promenade.power_draw_unit_milli
      + cnt.factory * fitouts_cfg.shipboard_arms_factory.power_draw_unit_milli
      + cnt.comp_workshop * ws_fo.power_draw_unit_milli
      + cnt.refinery * fitouts_cfg.heavy_ore_solar_refinery.power_draw_unit_milli
      + cnt.hangar * fitouts_cfg.assault_shuttle_hangar.power_draw_unit_milli
      + cnt.hospital * fitouts_cfg.field_hospital_bio_lab.power_draw_unit_milli
      + cnt.marine * fitouts_cfg.heavy_marine_barracks.power_draw_unit_milli
      + cnt.radiator * fitouts_cfg.thermal_radiator_wing.power_draw_unit_milli) * mass_scale,
    1000
  )
  pk.weapon_power_draw_milli = math.max(
    (cnt.heavy_gun * fitouts_cfg.heavy_turret_or_spinal_mount.power_draw_unit_milli
      + cnt.spinal_supergun * cfg.spinal_extra_power_milli
      + cnt.pd * fitouts_cfg.point_defense_array.power_draw_unit_milli) * mass_scale,
    0
  )

  local passive_cooling = (cfg.passive_cooling_base_milli + cell_total * cfg.passive_cooling_per_cell_milli) * mass_scale
  local rad_unit_cool = (((cfg.radiator_base_cooling_milli * mass_scale * ch_cfg.radiator_scale_eff_bp) // 10000)
    * (10000 + ((s.radiator_d * 115) // 100))) // 10000
  pk.heat_diss_milli = math.max(passive_cooling + cnt.radiator * rad_unit_cool, 1000)

  local reactor_heat_u = (((fitouts_cfg.fusion_reactor_core.heat_gen_unit_milli * ch_cfg.reactor_waste_heat_scale_bp) // 10000)
    * (10000 - ((s.reactor_d * 35) // 100))) // 10000
  pk.base_heat_gen_milli = math.max(
    (cfg.base_hull_heat_milli
      + cnt.reactor * reactor_heat_u
      + cnt.engine * fitouts_cfg.magnetic_torch_engine.heat_gen_unit_milli
      + cnt.firecontrol * fitouts_cfg.fire_control_supercomputer.heat_gen_unit_milli
      + cnt.factory * fitouts_cfg.shipboard_arms_factory.heat_gen_unit_milli
      + cnt.comp_workshop * ws_fo.heat_gen_unit_milli
      + cnt.refinery * fitouts_cfg.heavy_ore_solar_refinery.heat_gen_unit_milli
      + cnt.habitat * fitouts_cfg.civilian_habitat_city.heat_gen_unit_milli) * mass_scale,
    1000
  )
  pk.weapon_heat_gen_milli = math.max(
    (cnt.heavy_gun * fitouts_cfg.heavy_turret_or_spinal_mount.heat_gen_unit_milli
      + cnt.spinal_supergun * cfg.spinal_extra_heat_milli
      + cnt.pd * fitouts_cfg.point_defense_array.heat_gen_unit_milli) * mass_scale,
    0
  )

  local power_duty_bp = 10000
  if pk.weapon_power_draw_milli == 0 then
    if pk.power_gen_milli < pk.base_power_draw_milli then
      power_duty_bp = CTX.clamp((pk.power_gen_milli * 10000) // math.max(pk.base_power_draw_milli, 1), 400, 10000)
    end
  elseif pk.power_gen_milli <= pk.base_power_draw_milli then
    power_duty_bp = CTX.clamp((pk.power_gen_milli * 1200) // math.max(pk.base_power_draw_milli, 1), 250, 1200)
  else
    power_duty_bp = CTX.clamp(((pk.power_gen_milli - pk.base_power_draw_milli) * 10000) // pk.weapon_power_draw_milli, 400, 10000)
  end

  local thermal_duty_bp = 10000
  if pk.weapon_heat_gen_milli > 0 then
    if pk.heat_diss_milli <= pk.base_heat_gen_milli then
      thermal_duty_bp = CTX.clamp((pk.heat_diss_milli * 1800) // math.max(pk.base_heat_gen_milli, 1), 350, 1800)
    else
      thermal_duty_bp = CTX.clamp(((pk.heat_diss_milli - pk.base_heat_gen_milli) * 10000) // pk.weapon_heat_gen_milli, 500, 10000)
    end
  end
  pk.duty_cycle_bp = math.min(power_duty_bp, thermal_duty_bp)

  local prop_units = cell_total * cfg.propellant_per_cell_units
    + cnt.engine * cfg.propellant_per_engine_units
    + cnt.reactor * cfg.propellant_per_reactor_units
  local cargo_payload_units = math.max(
    cnt.total_payload_and_prop_units
      - cnt.engine * fitouts_cfg.magnetic_torch_engine.payload_mass_units
      - cnt.reactor * fitouts_cfg.fusion_reactor_core.payload_mass_units,
    0
  )
  pk.dry_mass_milli = math.max(cnt.total_dry_units * mass_scale * cfg.unit_to_milli_tons, 25000)
  local propellant_milli = math.max(prop_units * mass_scale * cfg.unit_to_milli_tons, 15000)
  local cargo_mass_milli = math.max(cargo_payload_units * mass_scale * cfg.unit_to_milli_tons, 0)
  pk.wet_mass_milli = pk.dry_mass_milli + propellant_milli
  local full_loaded_wet_milli = pk.wet_mass_milli + cargo_mass_milli

  local raw_eng_u = cnt.port_eng_u + cnt.spine_eng_u + cnt.stbd_eng_u
  local asym_u = math.abs(cnt.port_eng_u - cnt.stbd_eng_u)
  pk.trim_loss_bp = 0
  if raw_eng_u > 0 then
    pk.trim_loss_bp = CTX.clamp((asym_u * cfg.trim_asym_mult_bp) // raw_eng_u, 0, cfg.trim_max_bp)
  end
  pk.trim_note_zh = ""
  if pk.trim_loss_bp >= cfg.trim_note_min_bp then
    pk.trim_note_zh = "偏心推力自动降推纠偏：左舷 (" .. tostring(cnt.port_eng_u) .. ") 与右舷 (" .. tostring(cnt.stbd_eng_u)
      .. ") 喷管推力不对称，矢量配平损失 -" .. tostring(pk.trim_loss_bp // 100) .. "." .. tostring((pk.trim_loss_bp % 100) // 10) .. "% 直线推力"
  end

  local eng_pow_need = math.max(cnt.engine * cfg.engine_power_need_per_cell_milli * mass_scale, 1)
  local eng_pow_cov_bp = CTX.clamp((pk.power_gen_milli * 10000) // eng_pow_need, 1500, 11500)
  local ve_rd_bp = 10000
  local thrust_rd_bp = 10000
  if s.thruster_d > 0 then
    local st = s.thruster.subtype or ""
    if st == "ion_cruiser" or string.sub(st, 1, 3) == "ion" then
      ve_rd_bp = 10000 + s.thruster_d
      thrust_rd_bp = 10000 + ((s.thruster_d * 40) // 100)
    else
      ve_rd_bp = 10000 + ((s.thruster_d * 45) // 100)
      thrust_rd_bp = 10000 + s.thruster_d
    end
  end

  pk.exhaust_vel_milli = ((((ch_cfg.base_ve_milli * (10000 + (adj.engine_direct_feed_bp // 3))) // 10000) * ve_rd_bp) // 10000)
  local raw_thrust_milli = 0
  if cnt.engine > 0 then
    local bt = raw_eng_u * mass_scale * cfg.base_thrust_per_unit
    local ps1 = (bt * eng_pow_cov_bp) // 10000
    local ps2 = (ps1 * ch_cfg.nozzle_scale_bonus_bp) // 10000
    local ps3 = (ps2 * (10000 + adj.engine_direct_feed_bp)) // 10000
    raw_thrust_milli = (ps3 * thrust_rd_bp) // 10000
  end
  local eff_thrust_milli = (raw_thrust_milli * (10000 - pk.trim_loss_bp)) // 10000

  pk.accel_milli = 0
  pk.loaded_accel_milli = 0
  local ln_ratio_milli = 0
  if cnt.engine > 0 then
    pk.accel_milli = CTX.clamp((eff_thrust_milli * 1000) // math.max(pk.wet_mass_milli, 1), 500, 18000)
    pk.loaded_accel_milli = CTX.clamp((eff_thrust_milli * 1000) // math.max(full_loaded_wet_milli, 1), 400, 18000)
    ln_ratio_milli = H.ln_milli_ratio(pk.wet_mass_milli, math.max(pk.dry_mass_milli, 1))
  end
  pk.delta_v_milli = math.max(CTX.mul_div_round(pk.exhaust_vel_milli, ln_ratio_milli, 1000), 0)
  pk.cruise_speed_milli = pk.accel_milli + ((pk.delta_v_milli * 2) // 5)
  pk.single_hop_days = 30
  if pk.accel_milli > 0 then
    pk.single_hop_days = math.max(cfg.hop_base_days - (pk.accel_milli // cfg.hop_accel_div), cfg.hop_min_days)
  end
  pk.max_full_load_hops = pk.delta_v_milli // cfg.hop_dv_cost_milli
  pk.angular_agility_bp = 0
  if cnt.engine > 0 then
    pk.angular_agility_bp = CTX.clamp((pk.accel_milli * cfg.agility_accel_mult) // (ch_cfg.radius_gyration_sq * 1000), 180, 9800)
  end
  return pk
end

-- 1. 二维宏积木蓝图全套玩法公式与三场景微仿真合成 (`evaluate_macro_block_synthesis`)
function M.evaluate_macro_block_synthesis(ctx)
  local mb = DATA.shipbuilding.macro_blocks_and_presets
  local chassis = ctx.chassis or "capital"
  local ch_cfg = mb.chassis_2d[chassis]
  local cfg = mb.macro_eval_params
  local shells_cfg = mb.hull_shells
  local fitouts_cfg = mb.fitouts
  local mass_scale = ch_cfg.mass_scale

  local cells = ctx.cells or {}
  local edges = ctx.edges_topo or {}
  local cnt = H.count_grid_cells(ch_cfg, cfg, fitouts_cfg, cells)

  local extra_errors = {}
  if cnt.engine == 0 then
    extra_errors[#extra_errors + 1] = "缺少推进动力：须在舰尾「尾部承推喷管井」安装至少 1 组磁喷管聚变火炬引擎"
  end
  if cnt.reactor == 0 then
    extra_errors[#extra_errors + 1] = "缺少主反应堆：须在「重装甲核心井」安装至少 1 座高功率聚变反应堆核心"
  end
  if cnt.bridge == 0 then
    extra_errors[#extra_errors + 1] = "缺少指挥舰桥：须安装至少 1 座「重装甲中央指挥舰桥」"
  end

  local adj = H.compute_adjacency(ch_cfg, cfg, cells, cnt.cell_by_id, edges)
  local s = H.resolve_skus(ctx.skus, cnt)
  local pk = H.compute_power_and_kinematics(chassis, ch_cfg, cfg, fitouts_cfg, #cells, cnt, adj, s)

  local ctrl_auto_bp = 0
  local ctrl_ew_bp = 0
  local ctrl_cmd_bp = 0
  local ctrl_acc_bp = 10000
  if s.control_d > 0 then
    local cst = s.control.subtype or ""
    if H.has_substr(cst, "ew") or H.has_substr(cst, "manual") then
      ctrl_auto_bp = (s.control_d * 20) // 100
      ctrl_ew_bp = (s.control_d * 45) // 100
      ctrl_cmd_bp = s.control_d // 4
      ctrl_acc_bp = 10000 + ((s.control_d * 20) // 100)
    else
      ctrl_auto_bp = (s.control_d * 55) // 100
      ctrl_ew_bp = s.control_d // 4
      ctrl_cmd_bp = s.control_d // 8
      ctrl_acc_bp = 10000 + ((s.control_d * 30) // 100)
    end
  end
  local eff_auto_cut_bp = math.min(cnt.firecontrol * cfg.firecontrol_auto_per_cell_bp, cfg.firecontrol_auto_base_cap_bp)
  if ctrl_auto_bp > 0 then
    eff_auto_cut_bp = math.min(cnt.firecontrol * cfg.firecontrol_auto_per_cell_bp + ctrl_auto_bp, cfg.firecontrol_auto_rd_cap_bp)
  end
  local total_watch_crew = math.max((((cnt.raw_watch_crew * (10000 - eff_auto_cut_bp)) // 10000) + 500) // 1000, 1) * 1000
  local pop_cap = cnt.civilian_cap_persons + cnt.marine_cap_persons + total_watch_crew

  local hst = s.heavy_w.subtype or ""
  local is_thermal_route = (s.heavy_w_d > 0) and (H.has_substr(hst, "laser") or H.has_substr(hst, "point_defense"))
  local weapon_rd_fp_bp = 10000
  if s.heavy_w_d > 0 then
    weapon_rd_fp_bp = 10000 + ((s.heavy_w_d * ((is_thermal_route and 75) or 85)) // 100)
  end

  local w_fp_bp = ch_cfg.weapon_scale_fp_bp
  local raw_peak_base = ((cnt.heavy_gun * ((cfg.gun_fire_base_milli * mass_scale * w_fp_bp) // 10000)
    + cnt.spinal_supergun * ((cfg.spinal_fire_extra_milli * mass_scale * w_fp_bp) // 10000)
    + cnt.pd * ((cfg.pd_fire_base_milli * mass_scale * w_fp_bp) // 10000)
    + cnt.hangar * ((cfg.hangar_fire_base_milli * mass_scale * w_fp_bp) // 10000))
    * (10000 + adj.weapon_direct_feed_bp)) // 10000
  local raw_peak_fp = (((raw_peak_base * weapon_rd_fp_bp) // 10000) * ctrl_acc_bp) // 10000
  local sustained_fp = (raw_peak_fp * pk.duty_cycle_bp) // 10000

  local armor_rd_bp = 10000
  local hp_rd_bp = 10000
  local hull_kin_res_bon = 0
  if s.hull_d > 0 then
    if H.has_substr(s.hull.subtype or "", "nanoweave") then
      armor_rd_bp = 10000 + ((s.hull_d * 35) // 100)
      hp_rd_bp = 10000 + ((s.hull_d * 40) // 100)
      hull_kin_res_bon = s.hull_d // 8
    else
      armor_rd_bp = 10000 + s.hull_d
      hp_rd_bp = 10000 + ((s.hull_d * 85) // 100)
      hull_kin_res_bon = s.hull_d // 4
    end
  end
  local occupied_cnt = (#cells) - (#cnt.empty_corridor_cells)
  local armor_milli = math.max(
    (((((cfg.armor_base_milli
      + cnt.citadel_shell * cfg.armor_citadel_milli
      + cnt.honeycomb_shell * cfg.armor_honeycomb_milli
      + occupied_cnt * cfg.armor_occupied_cell_milli) * mass_scale) * ch_cfg.armor_scale_bp) // 10000) * armor_rd_bp) // 10000,
    10000
  )
  local max_hp_milli = math.max(
    (((((cfg.hp_base_milli
      + cnt.honeycomb_shell * cfg.hp_honeycomb_milli
      + cnt.citadel_shell * cfg.hp_citadel_milli
      + cnt.open_bay_shell * cfg.hp_open_bay_milli
      + occupied_cnt * cfg.hp_occupied_cell_milli) * mass_scale) * ch_cfg.hp_scale_bp) // 10000) * hp_rd_bp) // 10000,
    60000
  )

  local cargo_cap_milli = (((cnt.cargo * cfg.cargo_racks_cap_milli
    + cnt.promenade * cfg.cargo_promenade_cap_milli
    + cnt.refinery * cfg.cargo_refinery_cap_milli
    + cnt.factory * cfg.cargo_factory_cap_milli
    + cnt.comp_workshop * cfg.cargo_workshop_cap_milli) * mass_scale) * ch_cfg.cargo_cube_scale_bp) // 10000
  local comm_inc_milli = ((cnt.promenade * cfg.promenade_port_income_milli * mass_scale) * ch_cfg.cargo_cube_scale_bp) // 10000
  local underway_repair_bp = CTX.clamp(
    ((cnt.factory * cfg.underway_repair_factory_bp
      + cnt.comp_workshop * cfg.underway_repair_workshop_bp
      + cnt.refinery * cfg.underway_repair_refinery_bp) * (10000 + adj.industrial_feed_bon_bp)) // 10000,
    0,
    12000
  )

  local bom_milli, final_labor, estimated_cost_milli = H.compute_bom_and_cost(mb, ch_cfg, cfg, shells_cfg, fitouts_cfg, ctx, cells)
  local launch_safe = ctx.launch_safe == true
  local max_edge_util_bp = ctx.max_edge_util_bp or 0

  local fl_sim = H.run_frontline_sim(
    ch_cfg, cfg, shells_cfg, cells, cnt.cell_by_id, pk.duty_cycle_bp,
    sustained_fp, raw_peak_fp, cnt.pd, cnt.firecontrol, cnt.bridge, adj.has_cookoff, launch_safe
  )
  local bd_sim = H.run_boarding_sim(
    ch_cfg, cfg, shells_cfg, cells, cnt.cell_by_id, adj.neighbors_of, cnt.pd, cnt.hangar, cnt.marine, cnt.hospital, sustained_fp
  )
  local esc_sim = H.run_escape_sim(
    cfg, pk.loaded_accel_milli, pk.max_full_load_hops, pk.trim_loss_bp, max_edge_util_bp,
    pk.heat_diss_milli, pk.base_heat_gen_milli, cnt.hospital, cnt.pd
  )

  local dyn_name, role_arch, mapped_hc = H.classify_title(
    chassis, ctx.preferred_hull_class or "", pop_cap,
    cnt.cargo, cnt.promenade, cnt.habitat, cnt.hangar, cnt.marine,
    cnt.factory + cnt.comp_workshop, cnt.refinery, cnt.heavy_gun, cnt.pd, fl_sim.score_bp
  )

  local quotes = H.compute_quotes(
    ch_cfg, cfg, dyn_name, estimated_cost_milli, pk.duty_cycle_bp, cnt.heavy_gun + cnt.pd,
    cargo_cap_milli, pop_cap, comm_inc_milli, underway_repair_bp,
    adj.habitat_heat_disc_bp, adj.habitat_heating_bon_bp, launch_safe,
    fl_sim, bd_sim, esc_sim
  )

  local pen_rd_bp = 10000
  if s.heavy_w_d > 0 then
    pen_rd_bp = (is_thermal_route and (10000 + ((s.heavy_w_d * 40) // 100))) or (10000 + s.heavy_w_d)
  end
  local pen_milli = math.max(
    (((((45000 + cnt.heavy_gun * 28000 + cnt.spinal_supergun * 56000 + cnt.firecontrol * 12000)
      * CTX.isqrt(mass_scale * 100) // 10) * ch_cfg.weapon_scale_pen_bp) // 10000) * pen_rd_bp) // 10000,
    15000
  )

  local pd_rd_bp = 10000
  if s.pd_w_d > 0 then
    local pst = s.pd_w.subtype or ""
    pd_rd_bp = ((H.has_substr(pst, "laser") or H.has_substr(pst, "point_defense")) and (10000 + ((s.pd_w_d * 115) // 100)))
      or (10000 + ((s.pd_w_d * 50) // 100))
  end
  local pd_intercept_milli = ((cnt.pd * 42000 * mass_scale + cnt.hangar * 18000 * mass_scale) * pd_rd_bp) // 10000

  local kin_share = 18
  local therm_share = 18
  if is_thermal_route then
    therm_share = 64
  elseif not H.has_substr(hst, "missile") then
    local therm_tech_d = math.max(s.radiator_d, s.reactor_d)
    local w_kin = math.max(24 + cnt.spinal_supergun * 18 + cnt.heavy_gun * 8 + (s.heavy_w_d // 55), 10)
    local w_thm = math.max(22 + cnt.radiator * 12 + cnt.pd * 7 + (therm_tech_d // 45) + (s.pd_w_d // 80), 10)
    local w_mis = math.max(22 + cnt.firecontrol * 15 + cnt.hangar * 11 + (s.control_d // 45) + ((cnt.heavy_gun == 0 and 14) or 0), 10)
    local w_sum = math.max(w_kin + w_thm + w_mis, 1)
    kin_share = CTX.clamp((w_kin * 100) // w_sum, 14, 68)
    therm_share = math.min(CTX.clamp((w_thm * 100) // w_sum, 14, 68), 86 - kin_share)
  end
  local kinetic_fp = math.max((sustained_fp * kin_share) // 100, 0)
  local thermal_fp = math.max((sustained_fp * therm_share) // 100, 0)
  local missile_fp = math.max(sustained_fp - kinetic_fp - thermal_fp, 0)

  local cab_dc_bp = 0
  local cab_rel_bp = 0
  local cab_sup_bp = 0
  local cab_col_bp = 0
  if s.cabin_d > 0 then
    if H.has_substr(s.hab.subtype or "", "damage") then
      cab_dc_bp = (s.cabin_d * 50) // 100
      cab_rel_bp = s.cabin_d // 10
      cab_sup_bp = s.cabin_d // 4
      cab_col_bp = s.cabin_d // 5
    else
      cab_dc_bp = s.cabin_d // 6
      cab_rel_bp = s.cabin_d // 16
      cab_sup_bp = (s.cabin_d * 65) // 100
      cab_col_bp = (s.cabin_d * 55) // 100
    end
  end

  local over_stress_pen = math.min(math.max(max_edge_util_bp - 8500, 0) // 5, 2500)
  local brownout_pen = (pk.power_gen_milli < pk.base_power_draw_milli and 900) or 0
  local reliability_bp = CTX.clamp(
    math.max(9350 - over_stress_pen - brownout_pen, 0) + math.min(cnt.hospital * 80, 250) + cab_rel_bp,
    5200,
    9920
  )

  local base_sup_save = (adj.habitat_heating_bon_bp // 2) + (underway_repair_bp // 4) + cnt.hospital * 400
  local supply_save_bp = (cab_sup_bp == 0 and math.min(base_sup_save, 4800)) or math.min(base_sup_save + cab_sup_bp, 6500)
  local base_supply = CTX.clamp(
    ((1100 * mass_scale + (pop_cap // 45)) * ch_cfg.supply_economy_scale_bp) // 10000,
    450,
    450000
  )
  local supply_per_day_milli = math.max((base_supply * (10000 - supply_save_bp)) // 10000, 300)

  local part_bom = {}
  if cnt.engine > 0 then part_bom[s.thruster.id] = (part_bom[s.thruster.id] or 0) + math.max(cnt.engine, 1) end
  if cnt.reactor > 0 then part_bom[s.reactor.id] = (part_bom[s.reactor.id] or 0) + math.max(cnt.reactor, 1) end
  part_bom[s.hull.id] = (part_bom[s.hull.id] or 0) + 1
  if cnt.bridge > 0 then part_bom[s.control.id] = (part_bom[s.control.id] or 0) + 1 end
  if cnt.radiator > 0 then part_bom[s.radiator.id] = (part_bom[s.radiator.id] or 0) + cnt.radiator end
  if cnt.heavy_gun > 0 then part_bom[s.heavy_w.id] = (part_bom[s.heavy_w.id] or 0) + cnt.heavy_gun end
  if cnt.pd > 0 then part_bom[s.pd_w.id] = (part_bom[s.pd_w.id] or 0) + cnt.pd end
  if cnt.cargo > 0 then part_bom[s.cargo.id] = (part_bom[s.cargo.id] or 0) + cnt.cargo end
  if cnt.habitat > 0 then part_bom[s.hab.id] = (part_bom[s.hab.id] or 0) + cnt.habitat end

  local max_structural_mass_milli = pk.wet_mass_milli * 2
  if max_edge_util_bp > 0 then
    max_structural_mass_milli = math.max((pk.wet_mass_milli * 10000) // max_edge_util_bp, pk.wet_mass_milli // 2)
  end

  local rad_thm_bon = s.radiator_d // 4
  local res_scale = ch_cfg.resist_scale_bonus_bp
  local kin_res_cap = math.min(((hull_kin_res_bon == 0 and 4800) or 5650) + res_scale, 6800)
  local thm_res_cap = math.min(((rad_thm_bon == 0 and 4500) or 5400) + res_scale, 6400)
  local ew_cap = (ctrl_ew_bp == 0 and 4500) or 5800
  local dc_cap = (cab_dc_bp == 0 and 4500) or 5800
  local cmd_cap = (ctrl_cmd_bp == 0 and 2400) or 3300

  local can_fight = ((cnt.heavy_gun + cnt.pd + cnt.hangar) > 0) or (sustained_fp >= 8000)
  local can_board = (cnt.hangar > 0) or (cnt.marine > 0) or (cnt.marine_cap_persons >= 1000)
  local can_haul = (cnt.cargo > 0) or (cnt.promenade > 0) or (cargo_cap_milli > 0)
  local can_mine = cnt.refinery > 0
  local can_colonize = (cnt.habitat > 0) and (cnt.civilian_cap_persons >= 10000)
  local can_survey = (cnt.firecontrol > 0) or (cnt.bridge > 0 and cnt.heavy_gun == 0 and pk.delta_v_milli >= 4000)
  local can_voyage_flagship = (chassis == "medium" or chassis == "capital" or chassis == "titan")
    and (cnt.open_bay_shell >= 1) and (cnt.honeycomb_shell >= 1)

  local role_tags_zh = {}
  if can_fight then role_tags_zh[#role_tags_zh + 1] = "武装作战" end
  if can_board then role_tags_zh[#role_tags_zh + 1] = "跳帮突击" end
  if can_haul then role_tags_zh[#role_tags_zh + 1] = "远洋货运" end
  if can_mine then role_tags_zh[#role_tags_zh + 1] = "深空采掘" end
  if can_colonize then role_tags_zh[#role_tags_zh + 1] = "客运殖民" end
  if can_survey then role_tags_zh[#role_tags_zh + 1] = "深空勘探" end
  if can_voyage_flagship then role_tags_zh[#role_tags_zh + 1] = "可改行商旗舰" end

  local combat_out = sustained_fp + (max_hp_milli // 8) + ((armor_milli * 3) // 4) + (pen_milli // 2)
  local util_out = (cargo_cap_milli // 2) + pop_cap * 14 + (comm_inc_milli // 2)
  local dv_reach_bp = CTX.clamp(9000 + (pk.delta_v_milli // 8), 8500, 22000)
  local cost_efficiency_index_bp = CTX.clamp(
    ((((combat_out + util_out) * dv_reach_bp) // 10000) * cfg.cost_efficiency_scale_num) // math.max(estimated_cost_milli, 1000),
    2000,
    99900
  )

  local breakthroughs = {}
  for i = 1, #ch_cfg.scale_breakthroughs_zh do
    breakthroughs[i] = ch_cfg.scale_breakthroughs_zh[i]
  end

  return {
    mapped_hull_class = mapped_hc,
    dynamic_class_name = dyn_name,
    role_archetype = role_arch,
    capabilities = {
      can_fight = can_fight,
      can_board = can_board,
      can_haul = can_haul,
      can_mine = can_mine,
      can_colonize = can_colonize,
      can_survey = can_survey,
      can_voyage_flagship = can_voyage_flagship,
      skeleton_immutable = true,
      role_tags_zh = role_tags_zh,
    },
    empty_corridor_cells = cnt.empty_corridor_cells,
    population_capacity_persons = pop_cap,
    civilian_capacity_persons = cnt.civilian_cap_persons,
    marine_capacity_persons = cnt.marine_cap_persons,
    commercial_income_per_port_milli = comm_inc_milli,
    underway_ammo_repair_bp = underway_repair_bp,
    component_workshop_cells = CTX.clamp(cnt.comp_workshop, 0, 255),
    workshop_power_draw_milli = pk.workshop_power_draw_milli,
    workshop_heat_gen_milli = pk.workshop_heat_gen_milli,
    workshop_industrial_mass_milli = pk.workshop_industrial_mass_milli,
    daily_component_fab_rating_milli = pk.daily_component_fab_rating_milli,
    cruise_speed_milli = pk.cruise_speed_milli,
    accel_milli = pk.accel_milli,
    loaded_accel_milli = pk.loaded_accel_milli,
    delta_v_milli = pk.delta_v_milli,
    exhaust_vel_milli = pk.exhaust_vel_milli,
    single_hop_days = pk.single_hop_days,
    max_full_load_hops = pk.max_full_load_hops,
    angular_agility_bp = pk.angular_agility_bp,
    trim_loss_bp = pk.trim_loss_bp,
    trim_note_zh = pk.trim_note_zh,
    power_gen_milli = pk.power_gen_milli,
    base_power_draw_milli = pk.base_power_draw_milli,
    weapon_power_draw_milli = pk.weapon_power_draw_milli,
    heat_diss_milli = pk.heat_diss_milli,
    base_heat_gen_milli = pk.base_heat_gen_milli,
    weapon_heat_gen_milli = pk.weapon_heat_gen_milli,
    duty_cycle_bp = pk.duty_cycle_bp,
    cookoff_splash_cells = adj.cookoff_cells,
    adjacency_links = adj.links,
    frontline_battle_sim = fl_sim,
    pirate_boarding_sim = bd_sim,
    leviathan_escape_sim = esc_sim,
    customer_quotes = quotes,
    cost_efficiency_index_bp = cost_efficiency_index_bp,
    scale_breakthroughs = breakthroughs,
    extra_validation_errors = extra_errors,
    specs = {
      dry_mass_milli = pk.dry_mass_milli,
      wet_mass_milli = pk.wet_mass_milli,
      armor_milli = armor_milli,
      firepower_milli = math.max(sustained_fp, 0),
      penetration_milli = pen_milli,
      max_hp_milli = max_hp_milli,
      reliability_bp = reliability_bp,
      crew_nominal = total_watch_crew,
      crew_min = (total_watch_crew + 1) // 2,
      automation_bp = eff_auto_cut_bp,
      supply_per_day_milli = supply_per_day_milli,
      labor_hours = final_labor,
      material_bom_milli = bom_milli,
      estimated_cost_milli = estimated_cost_milli,
      max_structural_mass_milli = max_structural_mass_milli,
      cargo_cap_milli = cargo_cap_milli,
      mining_yield_bp = math.min(cnt.refinery * 2200, 8800),
      colony_speed_bp = (cnt.habitat > 0 and math.min(cnt.habitat * 2400 + cab_col_bp, 9900)) or 0,
      screen_bonus_bp = math.min(cnt.pd * 1400, 5600),
      part_bom = part_bom,
      kinetic_firepower_milli = kinetic_fp,
      thermal_firepower_milli = thermal_fp,
      missile_firepower_milli = missile_fp,
      pd_intercept_milli = pd_intercept_milli,
      kinetic_resist_bp = math.min(1200 + cnt.citadel_shell * 550 + cnt.honeycomb_shell * 350 + res_scale + hull_kin_res_bon, kin_res_cap),
      thermal_resist_bp = math.min(800 + cnt.radiator * 550 + res_scale + rad_thm_bon, thm_res_cap),
      evasion_bp = CTX.clamp(pk.angular_agility_bp // 4, 120, 2800),
      ew_power_bp = math.min(cnt.firecontrol * 1650 + ctrl_ew_bp, ew_cap),
      ew_resist_bp = math.min(1200 + cnt.bridge * 600 + cnt.firecontrol * 900 + ctrl_ew_bp, ew_cap),
      damage_control_bp = math.min(cnt.honeycomb_shell * 450 + cnt.factory * 700 + cnt.comp_workshop * 550 + cnt.hospital * 500 + cab_dc_bp, dc_cap),
      fleet_cmd_bp = math.min(cnt.bridge * 450 + cnt.firecontrol * 450 + ctrl_cmd_bp, cmd_cap),
      burst_rounds = ((cnt.reactor >= 2 or pk.duty_cycle_bp >= 9500) and 2) or 1,
      supply_save_bp = supply_save_bp,
    },
  }
end

-- 2. 在港快速内部重装修比例与定价公式 (`quote_interior_refit`)
function M.quote_interior_refit(ctx)
  local rcfg = DATA.shipbuilding.macro_blocks_and_presets.interior_refit
  local changed_cnt = ctx.changed_blocks or 0
  local total_blocks = math.max(ctx.total_blocks or 1, 1)
  if changed_cnt <= 0 then
    return {
      refit_ratio_bp = 0,
      min_material_demand_milli = rcfg.min_material_demand_milli,
      onboard_credit_bp = 0,
      labor_fee_milli = 0,
      turnkey_markup_bp = rcfg.turnkey_markup_bp,
      mode_label_zh = rcfg.mode_label_zh,
      mode_note_zh = rcfg.mode_note_zh,
      summary_mode_note_zh = rcfg.summary_mode_note_zh,
    }
  end

  local refit_ratio_bp = CTX.clamp(
    rcfg.ratio_base_bp + ((changed_cnt * rcfg.ratio_slope_bp) // total_blocks),
    rcfg.ratio_min_bp,
    rcfg.ratio_max_bp
  )
  local stock_qty = ctx.onboard_stock_qty or 0
  local onboard_credit_bp = 0
  if stock_qty > 0 then
    onboard_credit_bp = math.min(math.min(stock_qty, changed_cnt) * rcfg.onboard_part_credit_per_unit_bp, rcfg.onboard_part_credit_cap_bp)
  end

  local est_cost_milli = ctx.estimated_cost_milli or 0
  local labor_ratio_bp = refit_ratio_bp // math.max(rcfg.labor_ratio_div, 1)
  local labor_fee_milli = math.max((est_cost_milli * labor_ratio_bp) // 10000, rcfg.min_labor_fee_milli)

  return {
    refit_ratio_bp = refit_ratio_bp,
    min_material_demand_milli = rcfg.min_material_demand_milli,
    onboard_credit_bp = onboard_credit_bp,
    labor_fee_milli = labor_fee_milli,
    turnkey_markup_bp = rcfg.turnkey_markup_bp,
    mode_label_zh = rcfg.mode_label_zh,
    mode_note_zh = rcfg.mode_note_zh,
    summary_mode_note_zh = rcfg.summary_mode_note_zh,
  }
end

return M
