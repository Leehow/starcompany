-- StarCompany V2 四大野生阵营月度小危机导演脚本 (`scripts/v2/directors/wild_director.lua`)
-- 职责：
-- 1. 根据银河综合实力与科技代际动态计算野生势力舰队强度倍率 (`wild_power_scale_bp`)；
-- 2. 驱动四大野生阵营按轮番队列交替发起小危机远征，避免单一阵营霸占全部危机槽位；
-- 3. 被肃清的野生阵营在 25-40 年（300-480 月）后从深空复归（织星为诚实独立姊妹方舟魂石池）。
-- 所有数值全读冻结 `DATA`，纯整数确定性，零浮点、零可变 Upvalue！

local M = {}

local function compute_wild_scale_bp(ctx)
  local cfg = DATA.crises.wild_factions
  local baseline = cfg.baseline_composite_power
  if baseline < 1 then
    baseline = 1
  end
  local comp = ctx.composite_power or baseline
  local ratio_bp = CTX.mul_div_round(comp, 10000, baseline)
  ratio_bp = CTX.clamp(ratio_bp, 10000, 120000)
  local sqrt_bp = CTX.isqrt(ratio_bp * 10000)
  local fom = ctx.avg_tech_fom_bp or 10000
  local tech_mult = 10000
  if fom > 10000 then
    tech_mult = 10000 + CTX.mul_bp(fom - 10000, cfg.tech_era_weight_bp)
  end
  local scaled = CTX.mul_bp(sqrt_bp, tech_mult)
  return CTX.clamp(scaled, cfg.scale_floor_bp, cfg.scale_cap_bp)
end

function M.evaluate_month(ctx)
  local cfg = DATA.crises.wild_factions
  local decisions = {}
  local n_dec = 0

  if not ctx.enabled or not ctx.awakened then
    return decisions
  end

  local now_m = ctx.month or 0
  local scale_bp = compute_wild_scale_bp(ctx)
  n_dec = n_dec + 1
  decisions[n_dec] = {
    action = "update_power_scale",
    wild_power_scale_bp = scale_bp,
  }

  -- 1. Deep-space resurgence scheduling & execution for purged wild factions (25-40 years = 300-480 months)
  if cfg.resurgence_enabled and ctx.factions then
    for _, f in spairs(ctx.factions) do
      if f.purged then
        local due = f.resurgence_due_month or 0
        if due == 0 then
          local span = cfg.resurgence_max_months - cfg.resurgence_min_months
          if span < 0 then
            span = 0
          end
          local roll = f.resurgence_roll_bp or 5000
          local scheduled = now_m + cfg.resurgence_min_months + CTX.mul_bp(span, roll)
          n_dec = n_dec + 1
          decisions[n_dec] = {
            action = "schedule_resurgence",
            faction_id = f.id,
            due_month = scheduled,
          }
        elseif now_m >= due and not ctx.swarm_active_or_tremors then
          n_dec = n_dec + 1
          decisions[n_dec] = {
            action = "execute_resurgence",
            faction_id = f.id,
            wild_power_scale_bp = scale_bp,
          }
        end
      end
    end
  end

  -- 2. Respect early-game expedition start month and staggered Swarm peak gate
  local start_m = DATA.rules.core_rules.wild_expedition_start_month or 96
  if now_m < start_m then
    return decisions
  end
  if ctx.swarm_active_or_tremors and (DATA.rules.core_rules.crisis_mode or "staggered") == "staggered" then
    return decisions
  end

  -- 3. Ascension blowback crisis intents (strictly governed by unified `crisis_budget` half-slots!)
  local max_slots = ctx.max_half_slots or 4
  local used_slots = ctx.used_half_slots or 0
  if ctx.ascension_intents and ctx.factions then
    for i = 1, #ctx.ascension_intents do
      local intent = ctx.ascension_intents[i]
      local fid = intent.faction_id
      local f = ctx.factions[fid]
      if f and not f.purged and (intent.pressure_bp or 0) >= 3500 then
        local localized = (ctx.swarm_active_or_tremors == true)
        local cost = localized and 1 or (f.half_slot_cost or 2)
        if used_slots + cost <= max_slots then
          n_dec = n_dec + 1
          decisions[n_dec] = {
            action = "authorize_ascension_outbreak",
            faction_id = fid,
            route_id = intent.route_id or "",
            target_polity_id = intent.source_polity_id or "",
            target_system_id = intent.target_system_id or "",
            wild_power_scale_bp = scale_bp,
            localized = localized,
          }
          used_slots = used_slots + cost
          return decisions
        end
      end
    end
  end

  -- 4. Rotation queue selection: pick the FIRST ready non-purged faction in `rotation_order`
  --    so the 4 wild factions genuinely take turns invading as Minor Crises!
  if ctx.rotation_queue and ctx.factions then
    for i = 1, #ctx.rotation_queue do
      local fid = ctx.rotation_queue[i]
      local f = ctx.factions[fid]
      if f and not f.purged and f.ready_to_launch then
        local cost = f.half_slot_cost or 2
        if used_slots + cost <= max_slots then
          n_dec = n_dec + 1
          decisions[n_dec] = {
            action = "authorize_rotation_crusade",
            faction_id = fid,
            wild_power_scale_bp = scale_bp,
          }
          used_slots = used_slots + cost
          -- Launch at most 1 new rotating minor crisis per month to keep pacing crisp!
          break
        end
      end
    end
  end

  return decisions
end

return M
