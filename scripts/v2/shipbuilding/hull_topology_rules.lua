-- StarCompany V2 三维船体多甲板拓扑与自定义摆舱约束脚本 (`scripts/v2/shipbuilding/hull_topology_rules.lua`)
-- 配合 `data/v2/shipbuilding/hull_topologies.json`：
-- 修改甲板层数、封闭深核格、封死隔舱边 (`blocked_edges`)、跨层快捷竖井 (`extra_edges`) 或摆舱约束后，
-- 运行 `sc-cli lua-reload` 即可零重编译实时刷新三维造船器预览、电力/散热连通网与跳帮巷战连通图！

local M = {}

-- 校验由 Lua 动态定义的额外摆舱/拓扑用户体验规则
-- 输入 ctx: { chassis = "small"|"medium"|"capital"|"titan", legacy_topology_v1 = bool,
--             engine_count, energy_count, bridge_count, service_trunk_count, bridge_adjacent_to_magazine }
-- 输出: { extra_errors = [ "错误提示1", ... ] }
function M.validate_custom_deck_constraints(ctx)
  if ctx.legacy_topology_v1 == true then
    return { extra_errors = {} }
  end
  local rules = DATA.shipbuilding.hull_topologies.placement_rules
  local errs = {}

  if rules.forbid_bridge_adjacent_to_magazine == true and ctx.bridge_adjacent_to_magazine == true then
    errs[#errs + 1] = "安全规范约束：中央装甲舰桥禁止与弹药专舱直接相邻（请用走廊竖井或蜂窝舱隔离）"
  end

  if ctx.chassis == "titan" and (rules.min_titan_service_trunks or 0) > 0 then
    if (ctx.service_trunk_count or 0) < rules.min_titan_service_trunks then
      errs[#errs + 1] = "超巨型泰坦规范：全舰至少需布置 " .. tostring(rules.min_titan_service_trunks) .. " 座跨层主干竖井"
    end
  end

  return { extra_errors = errs }
end

return M
