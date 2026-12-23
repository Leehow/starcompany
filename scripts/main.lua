-- StarCompany Lua 脚本总入口（供 Rust `sc-script` 宿主机加载与热重载）
local economy = require("rules/economy")
local events = require("events/catalog")
local utility_ai = require("ai/utility_ai")

local M = {}

function M.compute_modifiers(ctx)
  return economy.compute_modifiers(ctx.state)
end

function M.on_month_tick(ctx)
  return events.on_month_tick(ctx)
end

function M.resolve_event_choice(ctx)
  return events.resolve_event_choice(ctx)
end

function M.choose_ai_action(ctx)
  return utility_ai.choose_ai_action(ctx)
end

return M
