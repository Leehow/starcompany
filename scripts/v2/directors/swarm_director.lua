-- StarCompany V2 虚空噬星虫潮月度导演脚本 (`scripts/v2/directors/swarm_director.lua`)
-- 职责：管理 50-100 年（600-1200 月）复发周期、动态银河综合实力 Lanchester 缩放、
-- 每次复发轮换 5 种生物变异株系并重置解剖基线至 15% 归档基因库。
-- 所有数值全读冻结 `DATA`，纯整数运算，零浮点、零可变 Upvalue！

local M = {}

local function pick_next_strain(last_strain, roll_bp)
  local ordered = {}
  local n = 0
  for id, _ in spairs(DATA.crises.swarm_strains) do
    n = n + 1
    ordered[n] = id
  end
  if n == 0 then
    return "chitin_carapace"
  end
  local idx = (roll_bp % n) + 1
  if ordered[idx] == last_strain and n > 1 then
    idx = (idx % n) + 1
  end
  return ordered[idx]
end

local function compute_dynamic_scale_bp(ctx, intensity_bp)
  local cfg = DATA.crises.void_swarm
  local civ_power = ctx.active_warship_power or 1200000
  if civ_power < 1200000 then
    civ_power = 1200000
  end
  local unscaled_wave = ctx.unscaled_wave_power or 10000000
  if unscaled_wave < 1 then
    unscaled_wave = 1
  end
  local wave_div = ctx.wave_divider or 3
  if wave_div < 1 then
    wave_div = 1
  end
  local target_total = CTX.mul_bp(CTX.mul_bp(civ_power, cfg.power_target_ratio_bp), intensity_bp)
  local target_per_wave = target_total // wave_div
  local linear_ratio_bp = CTX.mul_div_round(target_per_wave, 10000, unscaled_wave)
  if linear_ratio_bp < 250 then
    linear_ratio_bp = 250
  end
  local lanchester_bp = CTX.isqrt(linear_ratio_bp * 10000)
  local stage = ctx.stage or "dormant"
  local cycle_count = ctx.cycle_count or 0
  -- Completed cycles before the active/upcoming breach: 0 for Cycle 1, 1 for Cycle 2, etc.
  local cycle_tier = cycle_count
  if stage == "brood_invasion" and cycle_tier > 0 then
    cycle_tier = cycle_tier - 1
  end
  local era_bonus_bp = 10000
  local fom = ctx.avg_tech_fom_bp or 10000
  if cycle_tier > 0 and fom > 10000 then
    era_bonus_bp = 10000 + ((fom - 10000) * 12) // 100
  end
  local scaled = CTX.mul_bp(lanchester_bp, era_bonus_bp)
  local base_cap = DATA.rules.core_rules.void_swarm_scale_cap_bp or 3550
  local cycle_cap = base_cap + cycle_tier * 125
  if cycle_cap > cfg.scale_cap_bp then
    cycle_cap = cfg.scale_cap_bp
  end
  return CTX.clamp(scaled, cfg.scale_floor_bp, cycle_cap)
end

function M.evaluate_month(ctx)
  local cfg = DATA.crises.void_swarm
  if not ctx.enabled then
    return { action = "none" }
  end

  local now_m = ctx.month or 0
  local stage = ctx.stage or "dormant"
  local cycle_count = ctx.cycle_count or 0
  local intensity_bp = ctx.intensity_bp or 10000

  -- 1. When a prior cycle has been Purged and recurrence is enabled, schedule the next 50-100y cycle!
  if stage == "purged" then
    if not cfg.recurring_enabled then
      return { action = "none" }
    end
    local next_m = ctx.next_trigger_month or 0
    if next_m == 0 then
      local span = cfg.recurrence_max_months - cfg.recurrence_min_months
      if span < 0 then
        span = 0
      end
      local delay = cfg.recurrence_min_months + CTX.mul_bp(span, ctx.recurrence_roll_bp or 5000)
      local scheduled = now_m + delay
      local strain = pick_next_strain(ctx.active_strain_id or "", ctx.strain_roll_bp or 0)
      local next_intensity = intensity_bp + cfg.per_cycle_intensity_bump_bp
      if next_intensity > cfg.max_intensity_bp then
        next_intensity = cfg.max_intensity_bp
      end
      return {
        action = "schedule_next_cycle",
        next_trigger_month = scheduled,
        strain_id = strain,
        intensity_bp = next_intensity,
      }
    end
    local tremor_m = next_m - cfg.tremor_lead_months
    if tremor_m < 0 then
      tremor_m = 0
    end
    if now_m >= next_m then
      local strain = ctx.active_strain_id or pick_next_strain("", ctx.strain_roll_bp or 0)
      return {
        action = "launch_recurring_breach",
        strain_id = strain,
        scale_bp = compute_dynamic_scale_bp(ctx, intensity_bp),
        archived_gene_baseline_bp = cfg.archived_gene_baseline_bp,
      }
    elseif now_m >= tremor_m then
      return {
        action = "trigger_recurring_tremors",
        strain_id = ctx.active_strain_id or pick_next_strain("", ctx.strain_roll_bp or 0),
      }
    end
    return { action = "none" }
  end

  -- 2. Cycle 1 initial dormant/tremors -> ensure strain & dynamic scale are computed in Lua
  if stage == "dormant" then
    local trig = ctx.trigger_month or 540
    local tremor_m = trig - cfg.tremor_lead_months
    if tremor_m < 0 then
      tremor_m = 0
    end
    if now_m >= trig then
      local strain = ctx.active_strain_id
      if not strain or strain == "" then
        strain = pick_next_strain("", ctx.strain_roll_bp or 0)
      end
      return {
        action = "launch_breach",
        strain_id = strain,
        scale_bp = compute_dynamic_scale_bp(ctx, intensity_bp),
        archived_gene_baseline_bp = 0,
      }
    elseif now_m >= tremor_m then
      local strain = ctx.active_strain_id
      if not strain or strain == "" then
        strain = pick_next_strain("", ctx.strain_roll_bp or 0)
      end
      return {
        action = "trigger_tremors",
        strain_id = strain,
      }
    end
  elseif stage == "subspace_tremors" then
    local trig = ctx.trigger_month or 540
    if cycle_count > 0 and (ctx.next_trigger_month or 0) > 0 then
      trig = ctx.next_trigger_month
    end
    if now_m >= trig then
      local strain = ctx.active_strain_id
      if not strain or strain == "" then
        strain = pick_next_strain("", ctx.strain_roll_bp or 0)
      end
      local baseline = 0
      if cycle_count > 0 then
        baseline = cfg.archived_gene_baseline_bp
      end
      return {
        action = "launch_breach",
        strain_id = strain,
        scale_bp = compute_dynamic_scale_bp(ctx, intensity_bp),
        archived_gene_baseline_bp = baseline,
      }
    end
  elseif stage == "brood_invasion" then
    return {
      action = "update_scale",
      scale_bp = compute_dynamic_scale_bp(ctx, intensity_bp),
    }
  end

  return { action = "none" }
end

return M
