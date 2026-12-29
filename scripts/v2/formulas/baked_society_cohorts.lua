-- StarCompany V2 行为真值与五年龄段联合人口模型日/月级预烘焙规则 (`scripts/v2/formulas/baked_society_cohorts.lua`)
-- 仅在启动与 `sc-cli lua-reload` 时一次性求值写入 `BakedLutBank.baked_rules`，严守 `DailyLuaCalls == 0` 与纯整数零浮点约束。

local M = {}

-- 严格向零截断整数除法，杜绝负数地板除偏移
local function div_trunc_zero(num, den)
  if den == 0 then
    return 0
  end
  if num < 0 then
    return -((-num) // den)
  end
  return num // den
end

-- 纯整数计算 exp(x_bp / 10000) * 10000，x_bp ∈ [-80000, 0] (即 [-8.0, 0.0])：
-- 采用 S = 10^8 精度与 6 次平方缩放 exp(x/64)^64，单点误差 < 1 bp，全程零浮点零溢出。
local function int_exp_bp(x_bp)
  if x_bp >= 0 then
    return 10000
  end
  if x_bp <= -80000 then
    return 3
  end
  local S = 100000000
  local u = div_trunc_zero(x_bp * 10000, 64)
  local t1 = u
  local t2 = div_trunc_zero(u * u, 2 * S)
  local t3 = div_trunc_zero(t2 * u, 3 * S)
  local t4 = div_trunc_zero(t3 * u, 4 * S)
  local t5 = div_trunc_zero(t4 * u, 5 * S)
  local base = S + t1 + t2 + t3 + t4 + t5
  if base < 1 then
    base = 1
  end
  local p = base
  for _ = 1, 6 do
    p = (p * p + (S // 2)) // S
  end
  local out = (p + 5000) // 10000
  if out < 1 then
    out = 1
  end
  if out > 10000 then
    out = 10000
  end
  return out
end

function M.build_baked_rules()
  local cfg = DATA.society.behavioral_truth_and_cohorts
  local inv = cfg.human_invariants
  local ht = cfg.hidden_trait_rules
  local ab = cfg.age_bands
  local ar = cfg.archetypes
  local dc = cfg.discrete_choice
  local st = cfg.statistics

  local min_bp = dc.exp_lut_min_bp or -80000
  local step_bp = dc.exp_lut_step_bp or 2000
  local count = dc.exp_lut_count or 41
  local exp_lut = {}
  for i = 0, count - 1 do
    local x = min_bp + i * step_bp
    exp_lut[i + 1] = int_exp_bp(x)
  end

  return {
    society_cohorts = {
      scale_bp = inv.scale_bp or 10000,
      survival_food_shortage_bp = inv.survival_food_shortage_bp or 1800,
      survival_cg_shortage_bp = inv.survival_cg_shortage_bp or 2200,
      survival_honor_attenuation_bp = inv.survival_honor_attenuation_bp or 2500,
      loss_aversion_mult_bp = inv.loss_aversion_mult_bp or 16500,
      attention_cap_actions = inv.attention_cap_actions or 4,
      value_inertia_bp = inv.value_inertia_bp or 7500,
      min_trait_bp = ht.min_trait_bp or 500,
      max_trait_bp = ht.max_trait_bp or 9500,
      drift_tau_months = ht.drift_tau_months or 420,
      baseline_mean_bp = ht.baseline_mean_bp or 5000,
      init_spread_bp = ht.init_spread_bp or 2600,
      slope_min_bp = ht.slope_min_bp or -3500,
      slope_max_bp = ht.slope_max_bp or 3500,
      era_staleness_start_months = ht.era_staleness_start_months or 240,
      era_staleness_rate_bp_per_decade = ht.era_staleness_rate_bp_per_decade or 450,
      era_staleness_max_add_bp = ht.era_staleness_max_add_bp or 2500,
      band_years = ab.band_years,
      plasticity_bp = ab.plasticity_bp,
      initial_share_bp = ab.initial_share_bp,
      death_weight_bp = ab.death_weight_bp,
      max_cumulative_vocational_shift_bp = ab.max_cumulative_vocational_shift_bp or 1500,
      monthly_training_step_cap_bp = ab.monthly_training_step_cap_bp or 120,
      parent_young_weight_bp = (ab.parent_cohort_weights_bp and ab.parent_cohort_weights_bp.young_adult) or 5500,
      parent_mid_weight_bp = (ab.parent_cohort_weights_bp and ab.parent_cohort_weights_bp.mid_adult) or 4500,
      active_k = ar.active_k or 8,
      k4_corners_bp = ar.k4_corners_bp,
      k8_corners_bp = ar.k8_corners_bp,
      k16_corners_bp = ar.k16_corners_bp,
      exp_lut_min_bp = min_bp,
      exp_lut_step_bp = step_bp,
      exp_lut_bp = exp_lut,
      temperature_bp = dc.temperature_bp or 1400,
      t_crit_k1_bp = st.t_crit_k1_bp,
      t_crit_k2_bp = st.t_crit_k2_bp,
      t_crit_k4_bp = st.t_crit_k4_bp,
    },
  }
end

return M
