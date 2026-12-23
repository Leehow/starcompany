-- StarCompany Lua 脚本总入口（供 Rust `sc-script` 宿主机加载与热重载）
local economy = require("rules/economy")
local world_pack = require("rules/world_pack")
local events = require("events/catalog")
local utility_ai = require("ai/utility_ai")
local npc_companies = require("ai/npc_companies")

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

function M.simulate_npc_month(ctx)
  return npc_companies.simulate_npc_month(ctx)
end

function M.evaluate_world_market(ctx)
  return world_pack.evaluate_world_market(ctx)
end

return M
