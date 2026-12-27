-- StarCompany V2 随机隐藏未来物理宇宙求值器 (`scripts/v2/cosmos/eval.lua`)
-- 契约 1 (`DiscreteEvaluator`): 仅由瞬态 `TruthHost` 执行，严禁在日级热路径调用。
-- 绝对铁律：
-- 1. 纯整数运算，零浮点（仅用 `//` 与 `CTX.*`，禁 `/` 与 `^`）、禁 `pairs`、禁 `OP_SETUPVAL` 可变 Upvalue；
-- 2. 0-bit 低能侧信道隔离：对任意 `x1_bp <= 6000`，高能隐藏参数（`high_amp_bp`、`high_x1_bp`、`high_x2_bp`、
--    `cliff_x1_bp`、`phase_x1_bp`、`scale_polarity`、`surface_family` 及高能耦合边）严禁读取且贡献恒为 0；
-- 3. `evaluate_sample` 仅返回严格脱敏的 `ObservationOutcome` 五字段，零隐藏真值与方向提示！

local M = {}

local DEFAULT_NOISE_SIGMA = {
  [0] = 60,
  [1] = 160,
  [2] = 340,
  [3] = 520,
}

local function noise_sigma_for_tier(tier)
  if DATA and DATA.physics and DATA.physics.noise_tiers then
    local cfg = DATA.physics.noise_tiers
    local v = cfg[tier] or cfg[tostring(tier)]
    if v then
      return v
    end
  end
  return DEFAULT_NOISE_SIGMA[tier] or 160
end

local function lookup_material_offset(dom, material_id)
  if dom and dom.material_offsets and dom.material_offsets[material_id] then
    return dom.material_offsets[material_id]
  end
  return {
    material_id = material_id,
    delta_x1_bp = 0,
    delta_x2_bp = 0,
    mass_saving_bp = 10000,
    thermal_limit_bp = 9000,
  }
end

-- 将纯整数物理产出、失稳度、热负荷与材料减重映射至客观物理优值 FoM (`bp`，`10000 = Gen.0`，渐近封顶 `13450`)。
-- `raw_yield >= 14200` 且 `instability <= 1800` 时稳定跨过 `FoM >= 13150 (Gen.6)`。
function M.compute_fom_bp(yield_bp, instability_bp, heat_mod_bp, mass_saving_bp)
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

-- 核心确定性物理求值（零噪声）。
-- 数学不变量：当 `x1 <= 6000` 时绝不进入高能分支，绝不读取任何高能参数或 `scale_polarity`！
local function eval_core_deterministic(truth, req)
  local domain_id = req.domain_id
  local dom = truth.domains[domain_id]
  if not dom then
    return 10000, 10000, 0, 0, 10000
  end

  local x1 = CTX.clamp(req.x1_bp or 2400, 0, 10000)
  local x2 = CTX.clamp(req.x2_bp or 5000, 0, 10000)
  local mat_id = req.material_id or "superalloy"

  -- 1. 低能已知区（严格锚定 `x1 in [1800, 3000]` 于 `[9750, 10250] bp`，跨种子偏差 <= +-2.5%）
  local low_slope = dom.low_slope_bp or 10000
  local y_bp = 10000 + CTX.mul_div_round(x1 - 2400, low_slope, 36000)
  local heat_bp = dom.base_heat_bp or 10000
  local instab_bp = 120
  local failure_code = 0

  -- 2. 中能常规区（`3500 < x1 <= 6000`，仅依赖低/中能参数，C1 平滑起步，严格位于 Gen.1..Gen.3）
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

  -- 3. 高能隐藏模态：`x1 <= 6000` 处恒等于 0 且绝不读取任何高能/尺度极性/曲面族/耦合参数！
  if x1 > 6000 then
    local dx = x1 - 6000
    local dx2 = dx * dx
    -- C1 连续平滑启坡：在 `x1 == 6000` 处值为 0 且一阶导为 0
    local ramp_bp = CTX.mul_div_round(dx2, 10000, dx2 + 360000)

    local scale_bp = CTX.clamp(req.scale_bp or 10000, 2000, 35000)
    local pol = dom.scale_polarity or 0
    local scale_shift = (pol * (scale_bp - 10000)) // 25
    local scale_amp_bp = CTX.clamp(10000 + (pol * (scale_bp - 10000)) // 12, 8200, 12200)
    local amp = CTX.mul_bp(dom.high_amp_bp or 2800, scale_amp_bp)

    local mat = lookup_material_offset(dom, mat_id)
    mat_mass_saving = mat.mass_saving_bp or 10000
    local eff_x1 = x1 + (mat.delta_x1_bp or 0)
    local eff_x2 = x2 + (mat.delta_x2_bp or 0)

    local delta_y = 0
    local delta_heat = 0
    local delta_instab = 0
    local fam = dom.surface_family or "monotone_saturation"

    if fam == "monotone_saturation" then
      local x_sat = CTX.sigmoid_alg_bp(eff_x1, (dom.high_x1_bp or 7400) + scale_shift, 900)
      local x2_aln = 6000 + CTX.mul_bp(4000, CTX.lorentzian_1d_bp(eff_x2, dom.high_x2_bp or 5000, dom.high_width_x2_bp or 1500))
      delta_y = CTX.mul_bp(CTX.mul_bp(amp, CTX.mul_bp(x_sat, x2_aln)), ramp_bp)
      delta_heat = CTX.mul_bp(CTX.mul_div_round(dx, 1400, 4000), ramp_bp)
      delta_instab = CTX.mul_bp(CTX.mul_div_round(dx, 750, 4000), ramp_bp)
    elseif fam == "power_cliff" then
      local eff_cliff = (dom.cliff_x1_bp or 8400) + scale_shift
      local x2_aln = 5500 + CTX.mul_bp(4500, CTX.lorentzian_1d_bp(eff_x2, dom.high_x2_bp or 5000, dom.high_width_x2_bp or 1400))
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
        local sev = dom.cliff_severity_bp or 3200
        local cliff_drop = CTX.mul_div_round(over, sev, 450)
        delta_y = CTX.mul_bp(CTX.mul_bp(amp, x2_aln) - cliff_drop, ramp_bp)
        delta_heat = CTX.mul_bp(2400 + over * 4, ramp_bp)
        delta_instab = CTX.mul_bp(3400 + over * 5, ramp_bp)
        if over > 200 then
          failure_code = 2
        end
      end
    elseif fam == "phase_step" then
      local eff_phase = (dom.phase_x1_bp or 7600) + scale_shift
      local step_x1 = CTX.sigmoid_alg_bp(eff_x1, eff_phase, 180)
      local win_x2 = CTX.lorentzian_1d_bp(eff_x2, dom.phase_x2_bp or 5200, dom.phase_width_x2_bp or 1100)
      local phase_lock = CTX.mul_bp(step_x1, win_x2)
      local pre_rise = CTX.mul_div_round(dx, 650, 4000)
      delta_y = CTX.mul_bp(pre_rise + CTX.mul_bp(amp, phase_lock), ramp_bp)
      delta_heat = CTX.mul_bp(
        CTX.mul_div_round(dx, 1850, 4000) - CTX.mul_bp(dom.phase_heat_drop_bp or 1700, phase_lock),
        ramp_bp
      )
      local off_win = CTX.mul_bp(step_x1, 10000 - win_x2)
      delta_instab = CTX.mul_bp(420 + CTX.mul_div_round(off_win, 2600, 10000), ramp_bp)
    else
      -- "twin_resonance": 中能第一峰 + 干涉暗谷 + 高能窄带第二倍频峰
      local eff_p2 = (dom.high_x1_bp or 8300) + scale_shift
      local valley_c1 = CTX.clamp(eff_p2 - 1250, 6400, 8000)
      local valley = CTX.lorentzian_1d_bp(eff_x1, valley_c1, 520)
      local peak2 = CTX.lorentzian_2d_bp(
        eff_x1, eff_p2, dom.high_width_x1_bp or 720,
        eff_x2, dom.high_x2_bp or 5000, dom.high_width_x2_bp or 1150
      )
      local raw_twin = CTX.mul_bp(amp, peak2) - CTX.mul_bp(CTX.mul_bp(amp, 2200), valley)
      delta_y = CTX.mul_bp(raw_twin, ramp_bp)
      delta_heat = CTX.mul_bp(CTX.mul_div_round(dx, 1500, 4000) + CTX.mul_bp(850, valley), ramp_bp)
      delta_instab = CTX.mul_bp(
        480 + CTX.mul_bp(1600, valley) + CTX.mul_div_round(10000 - peak2, 850, 10000),
        ramp_bp
      )
    end

    -- 4. 稀疏无环 6x6 耦合 DAG 贡献（按数组确定性顺序，最多 2 条入边）
    if truth.couplings then
      local in_slot = 0
      for i = 1, #truth.couplings do
        local edge = truth.couplings[i]
        if edge.dst_domain_id == domain_id then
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

    -- 5. 材料高能热应力上限校验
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

  -- 6. 软饱和上限（Lua 渐近软压顶，杜绝非泰坦越界）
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

  local fom_bp = M.compute_fom_bp(y_bp, instab_bp, heat_bp, mat_mass_saving)
  return y_bp, heat_bp, instab_bp, failure_code, fom_bp
end

-- 面向付费采样/台架/海试/残骸的脱敏采样入口：严格仅返 5 字段 `ObservationOutcome`！
function M.evaluate_sample(truth, req)
  local y_true, h_true, i_true, failure_code, _ = eval_core_deterministic(truth, req)
  local tier = CTX.clamp(req.noise_tier or 0, 0, 3)
  local sigma = noise_sigma_for_tier(tier)
  local roll = CTX.clamp(req.noise_roll_bp or 0, -10000, 10000)

  local y_noise = CTX.mul_bp(sigma, roll)
  local h_noise = y_noise // 2
  local i_noise = y_noise // 3

  return {
    measured_y_bp = CTX.clamp(y_true + y_noise, 2500, 17500),
    measured_heat_bp = CTX.clamp(h_true + h_noise, 4500, 29000),
    measured_instability_bp = CTX.clamp(i_true + i_noise, 0, 10000),
    noise_tier = tier,
    failure_code = failure_code,
  }
end

-- 仅限 `TruthHost` 内部认证与生成器可达性校验使用（严禁暴露至 `SeatView`！）。
function M.evaluate_deterministic_truth(truth, req)
  local y_true, h_true, i_true, failure_code, fom_bp = eval_core_deterministic(truth, req)
  return {
    measured_y_bp = y_true,
    measured_heat_bp = h_true,
    measured_instability_bp = i_true,
    noise_tier = 0,
    failure_code = failure_code,
    fom_bp = fom_bp,
  }
end

return M
