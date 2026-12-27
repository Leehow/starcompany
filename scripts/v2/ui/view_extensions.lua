-- StarCompany V2 零重编译前端面板动态字段投影脚本 (`scripts/v2/ui/view_extensions.lua`)
-- 任何新增前端 UI 指标、状态徽章、体验提示或自定义状态均在此计算并输出至 `SeatView.ui_ext`：
-- 1. 严格席位隔离：领主席仅收到领主可见脱敏摘要，公司席仅收到公司可见摘要，零隐藏真值泄露；
-- 2. 自动接入 `diff_seat_views` ("ui_ext")，任何字段变化自动通过 WebSocket Patch 零刷新推送至浏览器；
-- 3. 仅在生成玩家/CLI 视图快照时调用，无头高速仿真日跳期间 0 次调用！

local M = {}

function M.project_seat_ui(ctx)
  local seat_role = ctx.seat_role or "lord"
  local custom = ctx.seat_custom_state or {}

  if seat_role == "corp" then
    local cash_cr = (ctx.corp_cash_milli or 0) // 1000
    local sla_rev_cr = (ctx.last_month_sla_rev_milli or 0) // 1000
    local part_cost_cr = (ctx.last_month_part_cost_milli or 0) // 1000
    local net_aftermarket_cr = sla_rev_cr - part_cost_cr
    local health_badge = "steady"
    if net_aftermarket_cr > 0 and cash_cr >= 1500 then
      health_badge = "thriving_flywheel"
    elseif cash_cr < 500 then
      health_badge = "cash_tight"
    end
    return {
      schema_rev = 1,
      seat_role = "corp",
      aftermarket_net_monthly_cr = net_aftermarket_cr,
      corp_health_badge = health_badge,
      testbed_count = ctx.testbed_count or 0,
      active_outfitting_count = ctx.active_outfitting_count or 0,
      custom_notes = custom,
    }
  end

  local treas_cr = (ctx.treasury_milli or 0) // 1000
  local net_tax_cr = ((ctx.monthly_tax_milli or 0) - (ctx.monthly_expense_milli or 0)) // 1000
  local fiscal_badge = "balanced"
  if net_tax_cr > 50 and treas_cr >= 2500 then
    fiscal_badge = "surplus_ready_for_fleet"
  elseif net_tax_cr < 0 and treas_cr < 800 then
    fiscal_badge = "deficit_warning"
  end

  return {
    schema_rev = 1,
    seat_role = "lord",
    net_monthly_fiscal_cr = net_tax_cr,
    fiscal_posture_badge = fiscal_badge,
    owned_systems = ctx.owned_systems or 1,
    fleet_count = ctx.fleet_count or 0,
    custom_notes = custom,
  }
end

return M
