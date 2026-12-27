-- StarCompany V2 双人非对称月度叙事事件逻辑 (`scripts/v2/narrative/events.lua`)
-- 全部静态文案、概率窗与数值全在 `data/v2/events/narrative_events.json` (只读冻结 `DATA`)；
-- 本脚本仅负责月结边界的纯整数谓词筛选，严禁硬编码文案与平衡常数。

local M = {}

function M.evaluate_month(ctx)
  local triggered = {}
  local month = ctx.month or 0
  local roll = ctx.month_roll or 9999
  local last_id = ctx.last_monthly_event_id or ""

  for _, evt in spairs(DATA.events.narrative_events) do
    local ok = month >= evt.min_month
      and roll >= evt.roll_min
      and roll <= evt.roll_max
      and (ctx.operational_planets or 0) >= evt.min_operational_planets
      and (ctx.governor_count or 0) >= evt.min_governor_count
      and (ctx.system_count or 0) >= evt.min_system_count
      and (ctx.noble_house_count or 0) >= evt.min_noble_house_count
      and (ctx.corp_shipyard_bays or 0) >= evt.min_corp_shipyard_bays
      and evt.id ~= last_id

    if ok then
      triggered[#triggered + 1] = evt.id
      break
    end
  end

  return triggered
end

return M
