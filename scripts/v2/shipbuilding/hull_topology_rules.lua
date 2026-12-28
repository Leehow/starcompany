-- StarCompany V2 三维船体多甲板拓扑与自定义摆舱约束脚本 (`scripts/v2/shipbuilding/hull_topology_rules.lua`)
-- 配合 `data/v2/shipbuilding/hull_topologies.json`：
-- 修改甲板层数、封闭深核格、封死隔舱边 (`blocked_edges`)、跨层快捷竖井 (`extra_edges`) 或摆舱约束后，
-- 运行 `sc-cli lua-reload` 即可零重编译实时刷新三维造船器预览、电力/散热连通网与跳帮巷战连通图！

local M = {}

function M.validate_custom_deck_constraints(ctx)
  if ctx.legacy_topology_v1 == true then
    return { extra_errors = {} }
  end
  local rules = DATA.shipbuilding.hull_topologies.placement_rules
  local errs = {}

  if ctx.engine_count ~= nil then
    local min_eng = rules.min_engines or 1
    if ctx.engine_count < min_eng then
      errs[#errs + 1] = "全舰至少需要 " .. tostring(min_eng) .. " 座位于舰尾的动力推进室"
    end
  end

  if ctx.energy_count ~= nil then
    local min_en = rules.min_energy_pools or 1
    if ctx.energy_count < min_en then
      errs[#errs + 1] = "全舰至少需要 " .. tostring(min_en) .. " 座聚变能量池提供能源"
    end
  end

  if ctx.bridge_count ~= nil then
    local min_br = rules.min_bridges or 1
    if ctx.bridge_count < min_br then
      errs[#errs + 1] = "全舰至少需要 " .. tostring(min_br) .. " 座中央装甲舰桥作为指挥核心"
    end
  end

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
