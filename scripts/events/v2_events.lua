-- StarCompany V2 双人非对称月度叙事事件脚本 (`scripts/events/v2_events.lua`)
-- 严禁使用无序 `pairs` 或 `math.random`；所有表遍历必须使用宿主注入的确定性 `spairs`！
-- 仅在每月 1 日边界评估，日级循环严格 0 Lua 调用。

local M = {}

-- 确定性事件目录（键按字典序经 `spairs` 稳定遍历）
M.catalog = {
  evt_01_frontier_ore_strike = {
    id = "evt_01_frontier_ore_strike",
    title = "边疆富矿脉勘探突破",
    category = "economy",
    min_month = 2,
    roll_min = 0,
    roll_max = 1199,
    condition = function(ctx)
      return (ctx.operational_planets or 0) >= 2
    end,
    lord_brief = "边疆勘探署在前沿殖民星发现高品位稀土与矿脉。您可以保持官营内销以压低国内矿价，或挂牌特许开采权吸引公司高价竞标。",
    corp_brief = "情报部获悉帝国边疆探明高品位富矿脉。请提前备足现金与履约保证金，准备在特许权拍卖中竞标核心矿床以摆脱高关税进口原料。",
    effect_tag = "frontier_ore_boom",
    market_resource = "minerals",
    supply_bonus_bp = 1200,
  },

  evt_02_guild_audit_scandal = {
    id = "evt_02_guild_audit_scandal",
    title = "总督行会审计风波",
    category = "governance",
    min_month = 6,
    roll_min = 900,
    roll_max = 1799,
    condition = function(ctx)
      return (ctx.governor_count or 0) >= 1
    end,
    lord_brief = "帝国监察院收到匿名账簿，指控外环流官总督通过地方税关与矿税暗中截留公款。发动专项审计可合法取证并追缴，但盲目撤换将加剧奥尔森短视效应。",
    corp_brief = "行会内部流传外环总督被监察院盯上的风声。若公司曾配合总督截留矿税，需警惕连带处罚；若选择举报贪官，可协助领主零暴政清肃地方。",
    effect_tag = "audit_scandal_pressure",
    market_resource = "consumer_goods",
    supply_bonus_bp = 0,
  },

  evt_03_warp_storm_disruption = {
    id = "evt_03_warp_storm_disruption",
    title = "超空间风暴航道扰动",
    category = "logistics",
    min_month = 9,
    roll_min = 1800,
    roll_max = 2599,
    condition = function(ctx)
      return (ctx.system_count or 0) >= 12
    end,
    lord_brief = "跨星区贸易门外围爆发强超空间电磁风暴，星际运费短期攀升。建议提高关键战备星球的战略储运配比（StoreAtDepot），保障前线舰队油料不断供。",
    corp_brief = "跨星区航道扰动推高了国际市场到岸采购成本。若国内原料供给充裕，转入国内市场采购或启用自有特许矿床将显著拉开成本优势。",
    effect_tag = "warp_storm_shipping_spike",
    market_resource = "energy",
    supply_bonus_bp = -600,
  },

  evt_04_noble_succession_gala = {
    id = "evt_04_noble_succession_gala",
    title = "封臣家族仪典与权柄试探",
    category = "feudal",
    min_month = 18,
    roll_min = 2600,
    roll_max = 3399,
    condition = function(ctx)
      return (ctx.noble_house_count or 0) >= 1
    end,
    lord_brief = "受封大贵族在封地举行盛大联姻与家督庆典，各方家臣暗中试探皇室对封臣赋税与私兵的底线。请密切关注多代贵族的忠诚滑坡与扩军动向。",
    corp_brief = "多家大贵族在庆典期间派特使接触公司商务部，探询民用运输船与护航舰只的长期商业订单——若对方已显离心，请审慎核对帝国宪章军火条款。",
    effect_tag = "noble_patronage_orders",
    market_resource = "alloys",
    supply_bonus_bp = 0,
  },

  evt_05_automation_breakthrough = {
    id = "evt_05_automation_breakthrough",
    title = "轨道船坞自动化工艺突破",
    category = "industry",
    min_month = 12,
    roll_min = 3400,
    roll_max = 4099,
    condition = function(ctx)
      return (ctx.corp_shipyard_bays or 0) >= 1
    end,
    lord_brief = "国家垄断公司展示了新一代高自动化舰桥方案，可显著削减战舰额定舰员编制，缓解征兵对国内民用劳动力的抽干压力，但超导材料单价随之攀升。",
    corp_brief = "研发院突破高集成度自动火控与损管子系统！在新蓝图中提升 automation_tier 至 2-3 级可把舰员压低 30%-45%，大幅增强军购 RFQ 竞标差异化优势。",
    effect_tag = "automation_showcase",
    market_resource = "superconductors",
    supply_bonus_bp = 500,
  },
}

-- 确定性月度事件评估入口：使用 `spairs` 按字典序严格评估，单月最多触发 1 起核心叙事事件。
function M.evaluate_month(ctx)
  local triggered = {}
  local month = ctx.month or 0
  local roll = ctx.month_roll or 9999

  for _, evt in spairs(M.catalog) do
    if month >= evt.min_month
      and roll >= evt.roll_min
      and roll <= evt.roll_max
      and evt.condition(ctx)
    then
      triggered[#triggered + 1] = {
        id = evt.id,
        title = evt.title,
        category = evt.category,
        lord_brief = evt.lord_brief,
        corp_brief = evt.corp_brief,
        effect_tag = evt.effect_tag,
        market_resource = evt.market_resource,
        supply_bonus_bp = evt.supply_bonus_bp,
      }
      break
    end
  end

  return triggered
end

return M
