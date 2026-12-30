-- StarCompany V2 每局随机隐藏未来物理宇宙生成器 (`scripts/v2/cosmos/generate.lua`)
-- 契约 1 (`DiscreteEvaluator`): 仅在开局由瞬态 `TruthHost` 执行一次，严格绑定不可变创世种子
-- `rng_secret .. ":" .. map_seed .. ":" .. cosmos_genesis_id`（彻底与 `script_bundle_epoch` / `lua-reload` 解耦）。
-- 核心机制：
-- 1. 正交三因子：4 类 2D 曲面族 × 每域尺度极性 {-1, 0, +1} × 4 材料族偏移 × 6x6 稀疏无环耦合 DAG；
-- 2. 分相区局部正交归一化：低能区 (`x1 <= 3500`) 与中能区 (`3500 < x1 <= 6000`) 独立标定，
--    28 初始部件锚点 `[1800, 3000]` 稳落 `[9750, 10250] bp`，高能模态 `x1 <= 6000` 恒 0，仅缩放 `high_amp_bp`；
-- 3. 单域独立重抽 + 6 域 × 4 材料供应链可达性探针（>= 2 域达 Gen.6 FoM >= 13150，>= 2 条 Gen.5+ 闭合路且
--    含 >= 1 条无进口路），最多重抽 16 次，失败则输出确定性安全多峰保底宇宙 (`used_safe_fallback = true`)。
-- 纯整数确定性：零浮点、禁 `/` 与 `^`、禁 `pairs`、禁 `OP_SETUPVAL`！

local M = {}

local DEFAULT_DOMAINS = {
  "keel_gravity_materials",
  "thermal_superconductors",
  "magnetic_torch_propulsion",
  "fire_control_supercomputing",
  "heavy_naval_ordnance",
  "closed_loop_biosphere",
  "spacetime_fold_and_comms",
}

local DEFAULT_MATERIALS = {
  "superalloy",
  "superconductor",
  "nanocomposite",
  "metamaterial_armor",
}

local SURFACE_FAMILIES = {
  "monotone_saturation",
  "power_cliff",
  "phase_step",
  "twin_resonance",
}

local PROBE_SCALES = { 5000, 10000, 20000 }

local function get_domain_order()
  if DATA and DATA.physics and DATA.physics.domains then
    local cfg = DATA.physics.domains
    local seq = cfg.domain_order or cfg
    if #seq >= 6 then
      local out = {}
      local ok = true
      for i = 1, #seq do
        local entry = seq[i]
        if type(entry) == "string" then
          out[i] = entry
        elseif type(entry) == "table" and entry.id then
          out[i] = entry.id
        else
          ok = false
        end
      end
      if ok then
        return out
      end
    end
  end
  local out = {}
  for i = 1, #DEFAULT_DOMAINS do
    out[i] = DEFAULT_DOMAINS[i]
  end
  return out
end

local function is_import_free_material(mat_id)
  if DATA and DATA.physics and DATA.physics.materials then
    local mats = DATA.physics.materials
    local row = mats[mat_id]
    if type(row) == "table" and row.import_free ~= nil then
      return row.import_free == true
    end
    if #mats > 0 then
      for i = 1, #mats do
        local m = mats[i]
        if type(m) == "table" and m.id == mat_id and m.import_free ~= nil then
          return m.import_free == true
        end
      end
    end
  end
  return mat_id == "superalloy" or mat_id == "nanocomposite"
end

-- 从 `DATA.physics.components_gen0` 提取该域低能锚点（若夹具无该字段则回退至 28 初始部件规范锚点集）。
local function gen0_anchors_for_domain(domain_id, topo_idx)
  local anchors = {}
  local n = 0
  if DATA and DATA.physics and DATA.physics.components_gen0 then
    local list = DATA.physics.components_gen0
    if #list > 0 then
      for i = 1, #list do
        local c = list[i]
        if type(c) == "table" then
          local dom = c.domain_id or c.physics_domain
          if dom == domain_id then
            n = n + 1
            anchors[n] = {
              x1_bp = CTX.clamp(c.anchor_x1_bp or c.x1_bp or 2400, 1800, 3000),
              x2_bp = CTX.clamp(c.anchor_x2_bp or c.x2_bp or 5000, 1000, 9000),
              material_id = c.material_id or "superalloy",
            }
          end
        end
      end
    else
      for _, c in spairs(list) do
        if type(c) == "table" then
          local dom = c.domain_id or c.physics_domain
          if dom == domain_id then
            n = n + 1
            anchors[n] = {
              x1_bp = CTX.clamp(c.anchor_x1_bp or c.x1_bp or 2400, 1800, 3000),
              x2_bp = CTX.clamp(c.anchor_x2_bp or c.x2_bp or 5000, 1000, 9000),
              material_id = c.material_id or "superalloy",
            }
          end
        end
      end
    end
  end
  if n > 0 then
    return anchors
  end
  -- 标准 28 初始部件按 6 域分布 (5+5+5+4+5+4 = 28)，全部锚定于 `[1800, 3000] bp`
  local counts = { 5, 5, 5, 4, 5, 4 }
  local cnt = counts[topo_idx] or 4
  for i = 1, cnt do
    local x1 = 1800 + ((i - 1) * 1200) // (cnt - 1)
    local x2 = 3000 + i * 900
    local mat = DEFAULT_MATERIALS[((i + topo_idx) % 4) + 1]
    anchors[i] = { x1_bp = x1, x2_bp = x2, material_id = mat }
  end
  return anchors
end

-- 与 `scripts/v2/cosmos/eval.lua` 完全同构的纯整数 FoM 映射与确定性求值（供独立调用回退及校验）。
local function compute_fom_bp(yield_bp, instability_bp, heat_mod_bp, mass_saving_bp)
  local instab = CTX.clamp(instability_bp or 0, 0, 10000)
  local heat = heat_mod_bp or 10000
  local mass_sav = mass_saving_bp or 10000

  local instab_pen = 0
  if instab <= 1800 then
    instab_pen = instab // 12
  else
    instab_pen = 150 + (instab - 1800) // 2
  end

  local heat_pen = 0
  if heat > 12500 then
    heat_pen = (heat - 12500) // 5
  elseif heat < 9500 then
    heat_pen = -((9500 - heat) // 10)
  end

  local mass_bonus = CTX.clamp((mass_sav - 10000) // 4, -300, 450)
  local eff = yield_bp - instab_pen - heat_pen + mass_bonus

  if eff <= 10000 then
    return CTX.clamp(eff, 7000, 10000)
  end

  local excess = eff - 10000
  local raw_fom = 10000 + CTX.mul_div_round(excess, 92, 100)
  local knee = 12800
  local headroom = 650
  if raw_fom <= knee then
    return raw_fom
  end
  local ov = raw_fom - knee
  local sat = knee + CTX.mul_div_round(ov, headroom, ov + headroom)
  return CTX.clamp(sat, 10000, 13450)
end

local function eval_domain_local(dom, couplings, req)
  local x1 = CTX.clamp(req.x1_bp or 2400, 0, 10000)
  local x2 = CTX.clamp(req.x2_bp or 5000, 0, 10000)
  local mat_id = req.material_id or "superalloy"

  local low_slope = dom.low_slope_bp or 10000
  local y_bp = 10000 + CTX.mul_div_round(x1 - 2400, low_slope, 36000)
  local heat_bp = dom.base_heat_bp or 10000
  local instab_bp = 120
  local failure_code = 0

  if x1 > 3500 then
    local dm = x1 - 3500
    local dm2 = dm * dm
    local m_ramp = CTX.mul_div_round(dm2, 10000, dm2 + 360000)
    local mid_rise = CTX.mul_div_round(dm2, 550, dm2 + 2000000)
    local mid_lor = CTX.lorentzian_2d_bp(
      x1, dom.mid_peak_x1_bp or 5100, dom.mid_width_x1_bp or 1100,
      x2, dom.mid_peak_x2_bp or 5000, dom.mid_width_x2_bp or 1600
    )
    local mid_peak = CTX.mul_bp(CTX.mul_bp(dom.mid_gain_bp or 750, mid_lor), m_ramp)
    y_bp = y_bp + mid_rise + mid_peak
    heat_bp = heat_bp + CTX.mul_div_round(CTX.clamp(dm, 0, 2500), 850, 2500)
    instab_bp = instab_bp + CTX.mul_div_round(CTX.clamp(dm, 0, 2500), 300, 2500)
  end

  local mat_mass_saving = 10000
  local y_base_before_high = y_bp

  if x1 > 6000 then
    local dx = x1 - 6000
    local dx2 = dx * dx
    local ramp_bp = CTX.mul_div_round(dx2, 10000, dx2 + 360000)

    local scale_bp = CTX.clamp(req.scale_bp or 10000, 2000, 35000)
    local pol = dom.scale_polarity or 0
    local scale_shift = (pol * (scale_bp - 10000)) // 25
    local scale_amp_bp = CTX.clamp(10000 + (pol * (scale_bp - 10000)) // 12, 8200, 12200)
    local amp = CTX.mul_bp(dom.high_amp_bp or 2800, scale_amp_bp)

    local mat = dom.material_offsets[mat_id]
    mat_mass_saving = mat.mass_saving_bp or 10000
    local eff_x1 = x1 + (mat.delta_x1_bp or 0)
    local eff_x2 = x2 + (mat.delta_x2_bp or 0)

    local delta_y = 0
    local delta_heat = 0
    local delta_instab = 0
    local fam = dom.surface_family

    if fam == "monotone_saturation" then
      local x_sat = CTX.sigmoid_alg_bp(eff_x1, dom.high_x1_bp + scale_shift, 900)
      local x2_aln = 6000 + CTX.mul_bp(4000, CTX.lorentzian_1d_bp(eff_x2, dom.high_x2_bp, dom.high_width_x2_bp))
      delta_y = CTX.mul_bp(CTX.mul_bp(amp, CTX.mul_bp(x_sat, x2_aln)), ramp_bp)
      delta_heat = CTX.mul_bp(CTX.mul_div_round(dx, 1400, 4000), ramp_bp)
      delta_instab = CTX.mul_bp(CTX.mul_div_round(dx, 750, 4000), ramp_bp)
    elseif fam == "power_cliff" then
      local eff_cliff = dom.cliff_x1_bp + scale_shift
      local x2_aln = 5500 + CTX.mul_bp(4500, CTX.lorentzian_1d_bp(eff_x2, dom.high_x2_bp, dom.high_width_x2_bp))
      if eff_x1 <= eff_cliff then
        local span = eff_cliff - 6000
        if span < 600 then
          span = 600
        end
        local prog_bp = CTX.clamp(CTX.mul_div_round(eff_x1 - 6000, 10000, span), 0, 10000)
        local pow_rise = CTX.pow_bp(10000 + prog_bp, 13000) - 10000
        local shape_x1 = CTX.clamp(CTX.mul_div_round(pow_rise, 10000, 14623), 0, 10000)
        delta_y = CTX.mul_bp(CTX.mul_bp(amp, CTX.mul_bp(shape_x1, x2_aln)), ramp_bp)
        delta_heat = CTX.mul_bp(CTX.mul_div_round(prog_bp, 1650, 10000), ramp_bp)
        delta_instab = CTX.mul_bp(CTX.mul_div_round(CTX.mul_bp(prog_bp, prog_bp), 900, 10000), ramp_bp)
      else
        local over = eff_x1 - eff_cliff
        local cliff_drop = CTX.mul_div_round(over, dom.cliff_severity_bp, 450)
        delta_y = CTX.mul_bp(CTX.mul_bp(amp, x2_aln) - cliff_drop, ramp_bp)
        delta_heat = CTX.mul_bp(2400 + over * 4, ramp_bp)
        delta_instab = CTX.mul_bp(3400 + over * 5, ramp_bp)
        if over > 200 then
          failure_code = 2
        end
      end
    elseif fam == "phase_step" then
      local eff_phase = dom.phase_x1_bp + scale_shift
      local step_x1 = CTX.sigmoid_alg_bp(eff_x1, eff_phase, 180)
      local win_x2 = CTX.lorentzian_1d_bp(eff_x2, dom.phase_x2_bp, dom.phase_width_x2_bp)
      local phase_lock = CTX.mul_bp(step_x1, win_x2)
      local pre_rise = CTX.mul_div_round(dx, 650, 4000)
      delta_y = CTX.mul_bp(pre_rise + CTX.mul_bp(amp, phase_lock), ramp_bp)
      delta_heat = CTX.mul_bp(
        CTX.mul_div_round(dx, 1850, 4000) - CTX.mul_bp(dom.phase_heat_drop_bp, phase_lock),
        ramp_bp
      )
      local off_win = CTX.mul_bp(step_x1, 10000 - win_x2)
      delta_instab = CTX.mul_bp(420 + CTX.mul_div_round(off_win, 2600, 10000), ramp_bp)
    else
      local eff_p2 = dom.high_x1_bp + scale_shift
      local valley_c1 = CTX.clamp(eff_p2 - 1250, 6400, 8000)
      local valley = CTX.lorentzian_1d_bp(eff_x1, valley_c1, 520)
      local peak2 = CTX.lorentzian_2d_bp(
        eff_x1, eff_p2, dom.high_width_x1_bp,
        eff_x2, dom.high_x2_bp, dom.high_width_x2_bp
      )
      local raw_twin = CTX.mul_bp(amp, peak2) - CTX.mul_bp(CTX.mul_bp(amp, 2200), valley)
      delta_y = CTX.mul_bp(raw_twin, ramp_bp)
      delta_heat = CTX.mul_bp(CTX.mul_div_round(dx, 1500, 4000) + CTX.mul_bp(850, valley), ramp_bp)
      delta_instab = CTX.mul_bp(
        480 + CTX.mul_bp(1600, valley) + CTX.mul_div_round(10000 - peak2, 850, 10000),
        ramp_bp
      )
    end

    if couplings then
      local in_slot = 0
      for i = 1, #couplings do
        local edge = couplings[i]
        if edge.dst_domain_id == dom.domain_id then
          in_slot = in_slot + 1
          local u_val = 0
          if in_slot == 1 then
            u_val = CTX.clamp(req.u1_bp or 0, 0, 10000)
          elseif in_slot == 2 then
            u_val = CTX.clamp(req.u2_bp or 0, 0, 10000)
          end
          local w = edge.weight_bp or 0
          if w > 0 then
            delta_y = delta_y + CTX.mul_bp(CTX.mul_bp(CTX.mul_div_round(w, u_val, 10000), 3200), ramp_bp)
            delta_heat = delta_heat - CTX.mul_bp(CTX.mul_div_round(w, u_val, 35000), ramp_bp)
          elseif w < 0 then
            local neg_w = -w
            delta_y = delta_y - CTX.mul_bp(CTX.mul_div_round(neg_w, u_val, 35000), ramp_bp)
            delta_heat = delta_heat + CTX.mul_bp(CTX.mul_div_round(neg_w, u_val, 30000), ramp_bp)
            delta_instab = delta_instab + CTX.mul_bp(CTX.mul_div_round(neg_w, u_val, 40000), ramp_bp)
          end
        end
      end
    end

    local therm_lim = mat.thermal_limit_bp or 9000
    if x1 > therm_lim then
      local over_t = x1 - therm_lim
      delta_heat = delta_heat + over_t * 3
      delta_instab = delta_instab + over_t * 4
      if over_t > 600 and failure_code == 0 then
        failure_code = 1
      end
    end

    y_bp = y_bp + delta_y
    heat_bp = heat_bp + delta_heat
    instab_bp = instab_bp + delta_instab
  end

  if y_bp > 15800 then
    local ov = y_bp - 15800
    y_bp = 15800 + CTX.mul_div_round(ov, 1000, ov + 1000)
  end
  y_bp = CTX.clamp(y_bp, 3000, 16800)
  heat_bp = CTX.clamp(heat_bp, 5000, 28000)
  instab_bp = CTX.clamp(instab_bp, 0, 10000)

  if instab_bp >= 6500 and failure_code == 0 then
    failure_code = 3
  elseif heat_bp >= 16500 and failure_code == 0 then
    failure_code = 1
  end

  local fom_bp = compute_fom_bp(y_bp, instab_bp, heat_bp, mat_mass_saving)
  return y_bp, heat_bp, instab_bp, failure_code, fom_bp, y_base_before_high
end

local function deterministic_shuffle(arr, base_seed, tag, attempt)
  local out = {}
  for i = 1, #arr do
    out[i] = arr[i]
  end
  local n = #out
  for i = n, 2, -1 do
    local j = CTX.hash_range(base_seed, tag, attempt * 32 + i, 1, i)
    local tmp = out[i]
    out[i] = out[j]
    out[j] = tmp
  end
  return out
end

-- 生成稀疏无环 6x6 耦合 DAG：
-- - 严格拓扑序 src_idx < dst_idx，每域最多 2 条入边；
-- - 2..=3 条协同 (+1800..+3600 bp) + 2 条拮抗 (-2800..-1200 bp)；
-- - 严禁 `thermal_superconductors <-> magnetic_torch_propulsion` (2->3) 或
--   `thermal_superconductors <-> keel_gravity_materials` (1->2) 拮抗（彻底杜绝双负死局！）。
local function generate_coupling_dag(base_seed, domain_order, attempt)
  local n_dom = #domain_order
  local all_pairs = {}
  local safe_antag_pairs = {}
  local np = 0
  local na = 0
  for s = 1, n_dom - 1 do
    for d = s + 1, n_dom do
      np = np + 1
      local pair_rec = { src = s, dst = d }
      all_pairs[np] = pair_rec
      local forbidden_antag = (s == 1 and d == 2) or (s == 2 and d == 3)
      if not forbidden_antag then
        na = na + 1
        safe_antag_pairs[na] = pair_rec
      end
    end
  end

  local in_deg = {}
  for i = 1, n_dom do
    in_deg[i] = 0
  end
  local used = {}
  local edges = {}
  local ne = 0

  -- 1. 抽取 2 条合法拮抗边 (-2800..-1200 bp)
  local shuf_a = deterministic_shuffle(safe_antag_pairs, base_seed, "dag_antag", attempt)
  local antag_added = 0
  for i = 1, #shuf_a do
    if antag_added >= 2 then
      break
    end
    local p = shuf_a[i]
    local key = p.src * 10 + p.dst
    if not used[key] and in_deg[p.dst] < 2 then
      used[key] = true
      in_deg[p.dst] = in_deg[p.dst] + 1
      antag_added = antag_added + 1
      ne = ne + 1
      local w = CTX.hash_range(base_seed, "dag_antag_w", attempt * 16 + antag_added, -2800, -1200)
      edges[ne] = {
        src_domain_id = domain_order[p.src],
        dst_domain_id = domain_order[p.dst],
        src_idx = p.src,
        dst_idx = p.dst,
        weight_bp = w,
      }
    end
  end

  -- 2. 抽取 2..=3 条强协同边 (+1800..+3600 bp)
  local syn_target = CTX.hash_range(base_seed, "dag_syn_cnt", attempt, 2, 3)
  local shuf_s = deterministic_shuffle(all_pairs, base_seed, "dag_syn", attempt)
  local syn_added = 0
  for i = 1, #shuf_s do
    if syn_added >= syn_target then
      break
    end
    local p = shuf_s[i]
    local key = p.src * 10 + p.dst
    if not used[key] and in_deg[p.dst] < 2 then
      used[key] = true
      in_deg[p.dst] = in_deg[p.dst] + 1
      syn_added = syn_added + 1
      ne = ne + 1
      local w = CTX.hash_range(base_seed, "dag_syn_w", attempt * 16 + syn_added, 1800, 3600)
      edges[ne] = {
        src_domain_id = domain_order[p.src],
        dst_domain_id = domain_order[p.dst],
        src_idx = p.src,
        dst_idx = p.dst,
        weight_bp = w,
      }
    end
  end

  return edges
end

local function coupling_inputs_for_probe(domain_id, couplings)
  local u1 = 0
  local u2 = 0
  local slot = 0
  for i = 1, #couplings do
    local e = couplings[i]
    if e.dst_domain_id == domain_id then
      slot = slot + 1
      -- 协同边按可达成工程配合度 6000 bp 评估；拮抗边按基线耦合 3500 bp 评估（非零作弊）
      local u = 6000
      if e.weight_bp < 0 then
        u = 3500
      end
      if slot == 1 then
        u1 = u
      elseif slot == 2 then
        u2 = u
      end
    end
  end
  return u1, u2
end

-- 为单域按其曲面族、材料偏移与尺度极性选取最优候选工作点（确保在材料热上限与合法定义域内）。
local function candidate_peak_coords(dom, mat, scale_bp)
  local scale_shift = (dom.scale_polarity * (scale_bp - 10000)) // 25
  local max_x1 = mat.thermal_limit_bp - 50
  if max_x1 > 9500 then
    max_x1 = 9500
  end
  if max_x1 < 6800 then
    max_x1 = 6800
  end

  local fam = dom.surface_family
  local tx1 = 8600
  local tx2 = 5000
  if fam == "monotone_saturation" then
    tx1 = max_x1
    tx2 = CTX.clamp(dom.high_x2_bp - mat.delta_x2_bp, 1200, 8800)
  elseif fam == "power_cliff" then
    local cliff_local = dom.cliff_x1_bp + scale_shift - mat.delta_x1_bp - 130
    tx1 = CTX.clamp(cliff_local, 6600, max_x1)
    tx2 = CTX.clamp(dom.high_x2_bp - mat.delta_x2_bp, 1200, 8800)
  elseif fam == "phase_step" then
    local phase_local = dom.phase_x1_bp + scale_shift - mat.delta_x1_bp + 520
    tx1 = CTX.clamp(phase_local, 6800, max_x1)
    tx2 = CTX.clamp(dom.phase_x2_bp - mat.delta_x2_bp, 1200, 8800)
  else
    -- twin_resonance
    local p2_local = dom.high_x1_bp + scale_shift - mat.delta_x1_bp
    tx1 = CTX.clamp(p2_local, 6800, max_x1)
    tx2 = CTX.clamp(dom.high_x2_bp - mat.delta_x2_bp, 1200, 8800)
  end
  return tx1, tx2
end

-- 扫描该域 4 材料 × 3 尺度，寻找最优热稳定达标峰、最高未过滤产出、以及各材料最佳可达 FoM。
local function scan_domain_envelope(dom, couplings)
  local u1, u2 = coupling_inputs_for_probe(dom.domain_id, couplings)
  local best = nil
  local max_any_yield = 0
  local mat_best_fom = {}
  local mat_viable = {}

  for mi = 1, 4 do
    local mat_id = DEFAULT_MATERIALS[mi]
    local mat = dom.material_offsets[mat_id]
    local m_best_fom = 0
    local m_ok = false
    for si = 1, #PROBE_SCALES do
      local sc = PROBE_SCALES[si]
      local tx1, tx2 = candidate_peak_coords(dom, mat, sc)
      local y, h, inst, fc, fom, y_base = eval_domain_local(dom, couplings, {
        domain_id = dom.domain_id,
        x1_bp = tx1,
        x2_bp = tx2,
        scale_bp = sc,
        material_id = mat_id,
        u1_bp = u1,
        u2_bp = u2,
      })
      if y > max_any_yield then
        max_any_yield = y
      end
      local thermal_ok = (fc == 0 and inst <= 1800 and h <= 13500 and tx1 <= mat.thermal_limit_bp)
      if thermal_ok then
        m_ok = true
        if fom > m_best_fom then
          m_best_fom = fom
        end
        if (not best) or (fom > best.fom_bp) or (fom == best.fom_bp and y > best.yield_bp) then
          best = {
            yield_bp = y,
            heat_bp = h,
            instab_bp = inst,
            fom_bp = fom,
            y_base = y_base,
            material_id = mat_id,
            x1_bp = tx1,
            x2_bp = tx2,
            scale_bp = sc,
          }
        end
      end
    end
    mat_best_fom[mat_id] = m_best_fom
    mat_viable[mat_id] = m_ok
  end

  return best, max_any_yield, mat_best_fom, mat_viable
end

-- 生成并局部归一化单个物理域（仅重抽本域参数，严禁改写低/中能区来对齐高能峰！）。
-- `domain_tier`: `2` = 本局黄金突破域 (Gen.6), `1` = 常规工业域 (Gen.3-4), `0` = 硬墙/高危悬崖域 (Gen.2-3)。
local function synthesize_domain_with_reroll(
  base_seed,
  domain_id,
  topo_idx,
  surface_family,
  scale_polarity,
  domain_tier,
  couplings,
  base_attempt
)
  local anchors = gen0_anchors_for_domain(domain_id, topo_idx)
  local last_dom = nil

  for local_try = 0, 15 do
    local att = base_attempt * 16 + local_try
    local s_idx = att * 64

    -- 1. 低/中能独立标定参数
    local low_slope_bp = CTX.hash_range(base_seed, domain_id, s_idx + 1, 9500, 10500)
    local mid_peak_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 2, 4550, 5550)
    local mid_peak_x2_bp = CTX.hash_range(base_seed, domain_id, s_idx + 3, 3000, 7000)
    local mid_gain_bp = CTX.hash_range(base_seed, domain_id, s_idx + 4, 550, 880)
    local mid_width_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 5, 900, 1350)
    local mid_width_x2_bp = CTX.hash_range(base_seed, domain_id, s_idx + 6, 1300, 1950)
    local base_heat_bp = CTX.hash_range(base_seed, domain_id, s_idx + 7, 9600, 10400)

    -- 2. 高能隐藏几何参数
    local high_x1_bp = 7400
    if surface_family == "monotone_saturation" then
      high_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 8, 6950, 7750)
    else
      high_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 8, 7850, 8750)
    end
    local high_x2_bp = CTX.hash_range(base_seed, domain_id, s_idx + 9, 2800, 7200)
    local high_width_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 10, 620, 920)
    local high_width_x2_bp = CTX.hash_range(base_seed, domain_id, s_idx + 11, 950, 1450)
    local cliff_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 12, 7950, 8850)
    local cliff_severity_bp = CTX.hash_range(base_seed, domain_id, s_idx + 13, 2800, 4200)
    if domain_tier == 0 then
      -- 硬墙/悬崖域：更高能区失稳与陡崖惩罚，自然把该宇宙全银河资本导向真正的高产黄金赛道！
      cliff_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 12, 7400, 8350)
      cliff_severity_bp = CTX.hash_range(base_seed, domain_id, s_idx + 13, 3600, 4800)
    end
    local phase_x1_bp = CTX.hash_range(base_seed, domain_id, s_idx + 14, 7150, 8050)
    local phase_x2_bp = CTX.hash_range(base_seed, domain_id, s_idx + 15, 2900, 7100)
    local phase_width_x2_bp = CTX.hash_range(base_seed, domain_id, s_idx + 16, 850, 1350)
    local phase_heat_drop_bp = CTX.hash_range(base_seed, domain_id, s_idx + 17, 1350, 2150)

    -- 3. 4 大材料族偏移（保证至少 1 种无进口材料具备高热上限热可行性）
    local mat_offsets = {}
    local guar_import_free_idx = CTX.hash_range(base_seed, domain_id, s_idx + 18, 0, 1)
    local guar_mat_id = "superalloy"
    if guar_import_free_idx == 1 then
      guar_mat_id = "nanocomposite"
    end

    for mi = 1, 4 do
      local mid = DEFAULT_MATERIALS[mi]
      local slot = s_idx + 20 + mi * 4
      local dx1 = CTX.hash_range(base_seed, domain_id, slot + 0, -340, 340)
      local dx2 = CTX.hash_range(base_seed, domain_id, slot + 1, -450, 450)
      local ms_lo = 9600
      local ms_hi = 10700
      if mid == "nanocomposite" then
        ms_lo = 10200
        ms_hi = 11200
      elseif mid == "metamaterial_armor" then
        ms_lo = 9400
        ms_hi = 10400
      end
      local mass_sav = CTX.hash_range(base_seed, domain_id, slot + 2, ms_lo, ms_hi)
      local tl_lo = 8300
      local tl_hi = 9650
      if mid == guar_mat_id then
        tl_lo = 9250
        tl_hi = 9750
      end
      local therm_lim = CTX.hash_range(base_seed, domain_id, slot + 3, tl_lo, tl_hi)
      mat_offsets[mid] = {
        material_id = mid,
        delta_x1_bp = dx1,
        delta_x2_bp = dx2,
        mass_saving_bp = mass_sav,
        thermal_limit_bp = therm_lim,
      }
    end

    local dom = {
      domain_id = domain_id,
      topo_idx = topo_idx,
      surface_family = surface_family,
      low_slope_bp = low_slope_bp,
      mid_peak_x1_bp = mid_peak_x1_bp,
      mid_peak_x2_bp = mid_peak_x2_bp,
      mid_gain_bp = mid_gain_bp,
      mid_width_x1_bp = mid_width_x1_bp,
      mid_width_x2_bp = mid_width_x2_bp,
      base_heat_bp = base_heat_bp,
      high_amp_bp = 2400,
      high_x1_bp = high_x1_bp,
      high_x2_bp = high_x2_bp,
      high_width_x1_bp = high_width_x1_bp,
      high_width_x2_bp = high_width_x2_bp,
      cliff_x1_bp = cliff_x1_bp,
      cliff_severity_bp = cliff_severity_bp,
      phase_x1_bp = phase_x1_bp,
      phase_x2_bp = phase_x2_bp,
      phase_width_x2_bp = phase_width_x2_bp,
      phase_heat_drop_bp = phase_heat_drop_bp,
      scale_polarity = scale_polarity,
      material_offsets = mat_offsets,
      certified_peak_yield_bp = 10000,
      certified_peak_fom_bp = 10000,
      certified_peak_instability_bp = 0,
      certified_peak_material_id = "superalloy",
      certified_peak_x1_bp = 8200,
      certified_peak_x2_bp = 5000,
      certified_peak_scale_bp = 10000,
      reroll_attempts = local_try,
    }

    -- 4. 校验低能 28 初始部件锚定带 `[1800, 3000] -> [9750, 10250] bp`
    local anchor_ok = true
    for ai = 1, #anchors do
      local a = anchors[ai]
      local ay, _, _, afc, _ = eval_domain_local(dom, couplings, {
        domain_id = domain_id,
        x1_bp = a.x1_bp,
        x2_bp = a.x2_bp,
        scale_bp = 10000,
        material_id = a.material_id,
        u1_bp = 0,
        u2_bp = 0,
      })
      if afc ~= 0 or ay < 9750 or ay > 10250 then
        anchor_ok = false
        break
      end
    end

    if anchor_ok then
      -- 5. 分相区局部正交归一化：仅调整 `high_amp_bp`，绝不缩放 `x1 <= 6000`！
      local best0, _, _, _ = scan_domain_envelope(dom, couplings)
      if best0 then
        local target_y = 0
        if domain_tier == 2 then
          -- 黄金突破域：高产稳定，可达 Gen.6 (`FoM >= 13150`)
          target_y = CTX.hash_range(base_seed, domain_id, s_idx + 40, 14650, 15450)
        elseif domain_tier == 1 then
          -- 常规工业域：稳健可达 Gen.3–Gen.4 (`FoM ~ 11700..12450`)
          target_y = CTX.hash_range(base_seed, domain_id, s_idx + 40, 12350, 13150)
        else
          -- 硬墙/悬崖域：高能边际收益大幅衰减，封顶 Gen.2–Gen.3 (`FoM ~ 10800..11550`)
          target_y = CTX.hash_range(base_seed, domain_id, s_idx + 40, 11100, 11850)
        end
        local cur_delta = best0.yield_bp - best0.y_base
        local need_delta = target_y - best0.y_base
        if cur_delta > 250 and need_delta > 200 then
          dom.high_amp_bp = CTX.clamp(CTX.mul_div_round(dom.high_amp_bp, need_delta, cur_delta), 550, 6200)
        elseif domain_tier == 0 then
          dom.high_amp_bp = CTX.hash_range(base_seed, domain_id, s_idx + 41, 650, 1250)
        end

        local best1, max_y1, mat_foms, mat_ok = scan_domain_envelope(dom, couplings)
        if best1 and max_y1 <= 16800 then
          local import_free_ok = false
          for mi = 1, 4 do
            local mid = DEFAULT_MATERIALS[mi]
            if is_import_free_material(mid) and mat_ok[mid] then
              import_free_ok = true
            end
          end

          local tier_ok = true
          if domain_tier == 2 then
            tier_ok = (best1.yield_bp >= 14200 and best1.fom_bp >= 13150 and best1.instab_bp <= 1800)
          elseif domain_tier == 1 then
            tier_ok = (best1.yield_bp >= 11800 and best1.fom_bp >= 11400 and best1.instab_bp <= 2200)
          else
            tier_ok = (best1.yield_bp >= 10600 and best1.fom_bp >= 10500 and best1.instab_bp <= 2600)
          end

          dom.certified_peak_yield_bp = best1.yield_bp
          dom.certified_peak_fom_bp = best1.fom_bp
          dom.certified_peak_instability_bp = best1.instab_bp
          dom.certified_peak_material_id = best1.material_id
          dom.certified_peak_x1_bp = best1.x1_bp
          dom.certified_peak_x2_bp = best1.x2_bp
          dom.certified_peak_scale_bp = best1.scale_bp
          dom.reroll_attempts = local_try
          last_dom = dom

          if import_free_ok and tier_ok then
            return dom, mat_foms, true
          end
        end
      end
    end
  end

  if last_dom then
    local _, _, mat_foms, _ = scan_domain_envelope(last_dom, couplings)
    return last_dom, mat_foms, false
  end
  return nil, {}, false
end

-- 确定性安全多峰保底宇宙（仅当 16 次重抽全部未闭合时触发，保证 0% 死局！）。
local function build_safe_fallback_cosmos(cosmos_genesis_id, map_seed, domain_order)
  local couplings = {
    {
      src_domain_id = domain_order[1],
      dst_domain_id = domain_order[2],
      src_idx = 1,
      dst_idx = 2,
      weight_bp = 2400,
    },
    {
      src_domain_id = domain_order[2],
      dst_domain_id = domain_order[3],
      src_idx = 2,
      dst_idx = 3,
      weight_bp = 2600,
    },
    {
      src_domain_id = domain_order[3],
      dst_domain_id = domain_order[5],
      src_idx = 3,
      dst_idx = 5,
      weight_bp = 2200,
    },
    {
      src_domain_id = domain_order[1],
      dst_domain_id = domain_order[4],
      src_idx = 1,
      dst_idx = 4,
      weight_bp = -1600,
    },
    {
      src_domain_id = domain_order[4],
      dst_domain_id = domain_order[6],
      src_idx = 4,
      dst_idx = 6,
      weight_bp = -1800,
    },
  }

  local fams = {
    "monotone_saturation",
    "phase_step",
    "power_cliff",
    "twin_resonance",
    "power_cliff",
    "phase_step",
    "twin_resonance",
  }
  local pols = { 1, 0, -1, 0, 1, -1, 0 }
  local domains = {}
  local gen6_cnt = 0
  local gen5_paths = 0
  local import_free_gen5 = 0
  local n_dom = #domain_order

  for i = 1, n_dom do
    local did = domain_order[i]
    local mat_offsets = {
      superalloy = {
        material_id = "superalloy",
        delta_x1_bp = 0,
        delta_x2_bp = 0,
        mass_saving_bp = 10200,
        thermal_limit_bp = 9550,
      },
      superconductor = {
        material_id = "superconductor",
        delta_x1_bp = 120,
        delta_x2_bp = -150,
        mass_saving_bp = 10100,
        thermal_limit_bp = 9250,
      },
      nanocomposite = {
        material_id = "nanocomposite",
        delta_x1_bp = -100,
        delta_x2_bp = 150,
        mass_saving_bp = 10750,
        thermal_limit_bp = 9450,
      },
      metamaterial_armor = {
        material_id = "metamaterial_armor",
        delta_x1_bp = 80,
        delta_x2_bp = 100,
        mass_saving_bp = 9950,
        thermal_limit_bp = 9300,
      },
    }
    local dom = {
      domain_id = did,
      topo_idx = i,
      surface_family = fams[i],
      low_slope_bp = 10000,
      mid_peak_x1_bp = 5100,
      mid_peak_x2_bp = 5000,
      mid_gain_bp = 700,
      mid_width_x1_bp = 1100,
      mid_width_x2_bp = 1600,
      base_heat_bp = 9900,
      high_amp_bp = 3600,
      high_x1_bp = 7600,
      high_x2_bp = 5000,
      high_width_x1_bp = 780,
      high_width_x2_bp = 1250,
      cliff_x1_bp = 8550,
      cliff_severity_bp = 3100,
      phase_x1_bp = 7550,
      phase_x2_bp = 5000,
      phase_width_x2_bp = 1150,
      phase_heat_drop_bp = 1750,
      scale_polarity = pols[i],
      material_offsets = mat_offsets,
      certified_peak_yield_bp = 14800,
      certified_peak_fom_bp = 13200,
      certified_peak_instability_bp = 900,
      certified_peak_material_id = "superalloy",
      certified_peak_x1_bp = 8400,
      certified_peak_x2_bp = 5000,
      certified_peak_scale_bp = 10000,
      reroll_attempts = 16,
    }
    if fams[i] == "twin_resonance" then
      dom.high_x1_bp = 8350
    end
    local best, _, mat_foms, _ = scan_domain_envelope(dom, couplings)
    if best then
      dom.certified_peak_yield_bp = best.yield_bp
      dom.certified_peak_fom_bp = best.fom_bp
      dom.certified_peak_instability_bp = best.instab_bp
      dom.certified_peak_material_id = best.material_id
      dom.certified_peak_x1_bp = best.x1_bp
      dom.certified_peak_x2_bp = best.x2_bp
      dom.certified_peak_scale_bp = best.scale_bp
      if best.fom_bp >= 13150 and best.yield_bp >= 14200 and best.instab_bp <= 1800 then
        gen6_cnt = gen6_cnt + 1
      end
    end
    for mi = 1, 4 do
      local mid = DEFAULT_MATERIALS[mi]
      if (mat_foms[mid] or 0) >= 12550 then
        gen5_paths = gen5_paths + 1
        if is_import_free_material(mid) then
          import_free_gen5 = import_free_gen5 + 1
        end
      end
    end
    domains[did] = dom
  end

  return {
    cosmos_genesis_id = cosmos_genesis_id,
    map_seed = map_seed,
    domain_order = domain_order,
    domains = domains,
    couplings = couplings,
    gen6_domain_count = gen6_cnt,
    reachable_gen5_path_count = gen5_paths,
    import_free_gen5_path_count = import_free_gen5,
    used_safe_fallback = true,
  }
end

-- 主入口：`M.generate_cosmos(ctx)`，其中 `ctx = { rng_secret, map_seed, cosmos_genesis_id }`。
function M.generate_cosmos(ctx)
  local rng_secret = ctx.rng_secret or "default_secret"
  local map_seed = ctx.map_seed or "default_map"
  local cosmos_genesis_id = ctx.cosmos_genesis_id or "genesis_0"
  local base_seed = rng_secret .. ":" .. map_seed .. ":" .. cosmos_genesis_id

  local domain_order = get_domain_order()

  local n_dom = #domain_order
  -- 最多 16 轮全局/瓶颈边重抽；成功立即返回，全部失败则进确定性安全多峰保底宇宙。
  for global_try = 0, 15 do
    local couplings = generate_coupling_dag(base_seed, domain_order, global_try)

    -- 4 类正交曲面族确保全部出现在所有物理域中，其余域多样化抽取
    local fam_pool = {
      SURFACE_FAMILIES[1],
      SURFACE_FAMILIES[2],
      SURFACE_FAMILIES[3],
      SURFACE_FAMILIES[4],
    }
    for extra_i = 5, n_dom do
      fam_pool[extra_i] = SURFACE_FAMILIES[CTX.hash_range(base_seed, "extra_fam", global_try * 4 + extra_i, 1, 4)]
    end
    local fams = deterministic_shuffle(fam_pool, base_seed, "fam_assign", global_try)

    local pol_base = { -1, -1, 0, 0, 1, 1, 0 }
    local pol_pool = {}
    for i = 1, n_dom do
      pol_pool[i] = pol_base[((i - 1) % #pol_base) + 1]
    end
    local pols = deterministic_shuffle(pol_pool, base_seed, "pol_assign", global_try)

    -- 明确构造每局非对称物理格局：
    -- - 2..=3 个“黄金突破赛道” (tier=2, Gen.6 可达)；
    -- - 中间为“常规工业赛道” (tier=1, Gen.3-4)；
    -- - 2 个“物理硬墙/陡崖赛道” (tier=0, Gen.2-3 封顶)，让不同宇宙呈现截然不同的银河科技重心！
    local idx_pool = {}
    local domain_tiers = {}
    for i = 1, n_dom do
      idx_pool[i] = i
      domain_tiers[i] = 1
    end
    local g6_idxs = deterministic_shuffle(idx_pool, base_seed, "gen6_pick", global_try)
    local n_golden = CTX.hash_range(base_seed, "n_golden_cnt", global_try, 2, 3)
    for k = 1, n_golden do
      domain_tiers[g6_idxs[k]] = 2
    end
    domain_tiers[g6_idxs[n_dom - 1]] = 0
    domain_tiers[g6_idxs[n_dom]] = 0

    local domains = {}
    local all_dom_ok = true
    local gen6_cnt = 0
    local gen5_paths = 0
    local import_free_gen5 = 0

    for i = 1, n_dom do
      local did = domain_order[i]
      local dom, mat_foms, ok = synthesize_domain_with_reroll(
        base_seed,
        did,
        i,
        fams[i],
        pols[i],
        domain_tiers[i],
        couplings,
        global_try
      )
      if (not dom) or (not ok) then
        all_dom_ok = false
        break
      end
      domains[did] = dom
      if dom.certified_peak_fom_bp >= 13150
        and dom.certified_peak_yield_bp >= 14200
        and dom.certified_peak_instability_bp <= 1800
      then
        gen6_cnt = gen6_cnt + 1
      end
      for mi = 1, 4 do
        local mid = DEFAULT_MATERIALS[mi]
        if (mat_foms[mid] or 0) >= 12550 then
          gen5_paths = gen5_paths + 1
          if is_import_free_material(mid) then
            import_free_gen5 = import_free_gen5 + 1
          end
        end
      end
    end

    if all_dom_ok and gen6_cnt >= 2 and gen5_paths >= 2 and import_free_gen5 >= 1 then
      return {
        cosmos_genesis_id = cosmos_genesis_id,
        map_seed = map_seed,
        domain_order = domain_order,
        domains = domains,
        couplings = couplings,
        gen6_domain_count = gen6_cnt,
        reachable_gen5_path_count = gen5_paths,
        import_free_gen5_path_count = import_free_gen5,
        used_safe_fallback = false,
      }
    end
  end

  return build_safe_fallback_cosmos(cosmos_genesis_id, map_seed, domain_order)
end

return M
