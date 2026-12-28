-- StarCompany V2 核心引擎月度事件市场冲击、旧版课题推进与展示样船试制公式 (`scripts/v2/narrative/engine_rules.lua`)

local M = {}

function M.compute_narrative_market_shock(ctx)
  local cfg = DATA.rules.genesis_and_engine.colony_and_events
  local bonus_bp = ctx.supply_bonus_bp or 0
  local base_milli = ctx.base_price_milli or 2000
  local cur_milli = ctx.cur_price_milli or base_milli

  local raw_factor = 10000 - (bonus_bp // 2)
  local price_factor_bp = CTX.clamp(raw_factor, cfg.event_price_factor_min_bp, cfg.event_price_factor_max_bp)
  local qty_shock_milli = CTX.mul_bp(cfg.event_shock_base_qty_cr * 1000, math.abs(bonus_bp))

  local lo = math.max(100, CTX.mul_bp(base_milli, cfg.market_price_floor_bp))
  local hi = CTX.mul_bp(base_milli, cfg.market_price_ceil_bp)
  local next_price_milli = CTX.clamp(CTX.mul_bp(cur_milli, price_factor_bp), lo, hi)

  return {
    price_factor_bp = price_factor_bp,
    qty_shock_milli = qty_shock_milli,
    next_price_milli = next_price_milli,
    is_supply_shock = bonus_bp > 0,
  }
end

function M.compute_legacy_rd_project_gain(ctx)
  local cfg = DATA.rules.genesis_and_engine.legacy_rd_projects
  local curve = cfg.team_eff_curve_bp
  local teams = CTX.clamp(ctx.assigned_teams or 0, 0, cfg.max_teams_per_project)
  local eff_bp = curve[teams + 1] or 0
  local gain_milli = CTX.mul_bp(cfg.base_monthly_gain_cr * 1000, eff_bp)
  return {
    eff_bp = eff_bp,
    gain_milli = gain_milli,
  }
end

function M.compute_demonstrator_plan(ctx)
  local cfg = DATA.rules.genesis_and_engine.demonstrator
  local bom_in = ctx.material_bom_milli or {}
  local parts_out = {}
  for mat, q_milli in spairs(bom_in) do
    if q_milli > 0 then
      local red = math.min(q_milli, CTX.isqrt(q_milli * 1000))
      parts_out[mat] = red
    end
  end
  local labor_hours = math.max(1, ctx.labor_hours or 1)
  local root_h = math.max(1, CTX.isqrt(labor_hours))
  local div = math.max(1, cfg.days_divisor)
  local days = (root_h + div - 1) // div
  return {
    parts_milli = parts_out,
    days = days,
    max_lead_days = cfg.max_lead_days,
  }
end

return M
