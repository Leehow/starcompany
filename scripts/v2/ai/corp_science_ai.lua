-- StarCompany V2 巨企月度认知科研选点 AI (`scripts/v2/ai/corp_science_ai.lua`)
-- 运行于常驻 `SeatHost` VM（月结边界，绝不读取隐藏真值，仅消费本企业自身拟合预测与不确定带）。
-- 核心机制（闭环 `C-M4`, `M6`）：
-- 1. 存活折算期望产出：`eff_yield = CTX.mul_bp(pred_y_bp, clamp(10000 - p_fail_est_bp, 0, 10000))`；
-- 2. 悬崖探索门控：`cliff_gate_bp = max(0, 10000 - (4 * p_fail_lower_bp) // 3)`，
--    一旦 `p_fail_lower_bp >= 7500` 探索奖励严格归零并拒绝自杀式悬崖探针，杜绝无限炸船破产；
-- 3. 结合复测确认加成 (+2400)、便宜原料禀赋加成 (+900)、专注剩余天花板空间与专利拥挤排斥 (`crowding_bp // 4`)；
-- 4. 严格执行现金安全垫 (`cash_milli - probe_cost_milli >= cash_floor_milli`) 与单月损毁预算上限。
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

local function ai_param(name, fallback)
  if DATA and DATA.physics and DATA.physics.science_ai then
    local v = DATA.physics.science_ai[name]
    if v ~= nil then
      return v
    end
  end
  return fallback
end

local function list_to_set(arr)
  local set = {}
  if arr then
    for i = 1, #arr do
      set[arr[i]] = true
    end
  end
  return set
end

local function collect_known_domains(ctx)
  local seen = {}
  local out = {}
  local n = 0

  for i = 1, #DEFAULT_DOMAINS do
    local d = DEFAULT_DOMAINS[i]
    seen[d] = true
    n = n + 1
    out[n] = d
  end

  if ctx.candidate_probes then
    for i = 1, #ctx.candidate_probes do
      local d = ctx.candidate_probes[i].domain_id
      if d and not seen[d] then
        seen[d] = true
        n = n + 1
        out[n] = d
      end
    end
  end

  if ctx.patent_crowding_bp_by_domain then
    for d, _ in spairs(ctx.patent_crowding_bp_by_domain) do
      if not seen[d] then
        seen[d] = true
        n = n + 1
        out[n] = d
      end
    end
  end

  return out
end

function M.decide_month(ctx)
  local confirm_bonus_cfg = ai_param("confirmation_bonus_bp", 2400)
  local anomaly_bonus_cfg = ai_param("anomaly_followup_bonus_bp", 1200)
  local feedstock_bonus_cfg = ai_param("feedstock_bonus_bp", 900)
  local max_probes_per_month = ai_param("max_probes_per_month", 2)

  local focus_set = list_to_set(ctx.focus_domains)
  local cheap_set = list_to_set(ctx.feedstock_cheap_domains)
  local crowding_map = ctx.patent_crowding_bp_by_domain or {}

  local candidates = ctx.candidate_probes or {}
  local scored_candidates = {}
  local n_scored = 0

  -- 记录每域最佳风险折算 UCB（用于推荐 Top-2 专注前沿领域）
  local domain_best_ucb = {}

  for i = 1, #candidates do
    local c = candidates[i]
    local dom = c.domain_id or ""
    local pred_y = c.pred_y_bp or 10000
    local unc = c.uncertainty_bp or 0
    local p_fail_est = CTX.clamp(c.p_fail_est_bp or 0, 0, 10000)
    local p_fail_lower = CTX.clamp(c.p_fail_lower_bp or 0, 0, 10000)

    local survival_bp = CTX.clamp(10000 - p_fail_est, 0, 10000)
    local cliff_gate_bp = 10000 - (4 * p_fail_lower) // 3
    if cliff_gate_bp < 0 then
      cliff_gate_bp = 0
    end

    local eff_yield = CTX.mul_bp(pred_y, survival_bp)
    local explore_bonus = CTX.mul_bp(unc, cliff_gate_bp)

    local confirm_bonus = 0
    if c.is_confirmation and cliff_gate_bp > 0 then
      confirm_bonus = confirm_bonus_cfg
    end

    local anomaly_bonus = 0
    if c.is_anomaly_followup and cliff_gate_bp > 0 then
      anomaly_bonus = CTX.mul_bp(anomaly_bonus_cfg, cliff_gate_bp)
    end

    local feedstock_bonus = 0
    if cheap_set[dom] then
      feedstock_bonus = feedstock_bonus_cfg
    end

    local current_fom = c.current_fom_bp or 10000
    local ceiling = c.ceiling_bp or 13400
    local headroom = ceiling - current_fom
    if headroom < 0 then
      headroom = 0
    end
    local headroom_bonus = CTX.clamp(headroom // 2, 0, 1500)
    if focus_set[dom] then
      headroom_bonus = headroom_bonus + 400
    else
      headroom_bonus = headroom_bonus // 2
    end

    local crowding = crowding_map[dom] or 0
    local crowding_pen = crowding // 4

    local score = eff_yield + explore_bonus + confirm_bonus + anomaly_bonus + feedstock_bonus + headroom_bonus - crowding_pen

    -- 更新域级风险折算前沿分（不包含确认单次加成，聚焦长期路线价值）
    local domain_frontier_val = eff_yield + explore_bonus + CTX.clamp(headroom // 2, 0, 1500)
    if (not domain_best_ucb[dom]) or (domain_frontier_val > domain_best_ucb[dom]) then
      domain_best_ucb[dom] = domain_frontier_val
    end

    -- 严格悬崖安全门控：当 `p_fail_lower_bp >= 7500` (`cliff_gate_bp == 0`) 时拒绝该自杀式探针
    if cliff_gate_bp > 0 then
      n_scored = n_scored + 1
      scored_candidates[n_scored] = {
        id = c.id or ("probe_" .. tostring(i)),
        domain_id = dom,
        x1_bp = c.x1_bp or 2400,
        x2_bp = c.x2_bp or 5000,
        material_id = c.material_id or "superalloy",
        scale_bp = c.scale_bp or 10000,
        score = score,
        survival_bp = survival_bp,
        cliff_gate_bp = cliff_gate_bp,
        eff_yield_bp = eff_yield,
        explore_bonus_bp = explore_bonus,
      }
    end
  end

  local sorted_probes = CTX.sort_scored(scored_candidates)

  -- 执行现金安全垫与单月科研损毁预算硬约束，最多选出 2 项实验探针
  local chosen = {}
  local n_chosen = 0
  local rem_cash = ctx.cash_milli or 0
  local cash_floor = ctx.cash_floor_milli or 0
  local probe_cost = ctx.probe_cost_milli or 0
  local loss_budget = ctx.monthly_loss_budget or 0
  local losses_used = ctx.monthly_losses_used or 0

  if losses_used < loss_budget then
    local chosen_sig = {}
    for i = 1, #sorted_probes do
      if n_chosen >= max_probes_per_month then
        break
      end
      local p = sorted_probes[i]
      local sig = p.domain_id .. ":" .. tostring(p.x1_bp) .. ":" .. tostring(p.x2_bp) .. ":" .. p.material_id
      if (not chosen_sig[sig]) and (rem_cash - probe_cost >= cash_floor) then
        chosen_sig[sig] = true
        rem_cash = rem_cash - probe_cost
        n_chosen = n_chosen + 1
        chosen[n_chosen] = p
      end
    end
  end

  -- 计算推荐 Top-2 专注前沿领域（按风险折算 UCB + 便宜原料禀赋 - 专利拥挤排斥排序）
  local all_domains = collect_known_domains(ctx)
  local domain_scores = {}
  for i = 1, #all_domains do
    local dom = all_domains[i]
    local base_ucb = domain_best_ucb[dom] or 8000
    local f_bonus = 0
    if cheap_set[dom] then
      f_bonus = feedstock_bonus_cfg
    end
    local crowd_pen = (crowding_map[dom] or 0) // 4
    domain_scores[i] = {
      id = dom,
      score = base_ucb + f_bonus - crowd_pen,
    }
  end

  local sorted_domains = CTX.sort_scored(domain_scores)
  local recommended = {}
  local n_rec = 0
  for i = 1, #sorted_domains do
    if n_rec >= 2 then
      break
    end
    n_rec = n_rec + 1
    recommended[n_rec] = sorted_domains[i].id
  end

  return {
    probes = chosen,
    recommended_focus_frontiers = recommended,
  }
end

return M
