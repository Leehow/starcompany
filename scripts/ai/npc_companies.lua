-- StarCompany 多 NPC 飞船公司月度粗粒度战略模拟器（每回合一次跨语言调用）
-- 三类战略定位（mass_budget / heavy_defense / rd_patent）在 10 年（120 月）内走出清晰的资产、工艺、专利与船型分化。

local M = {}

local function has_item(list, value)
  if not list then return false end
  for _, v in ipairs(list) do
    if v == value then return true end
  end
  return false
end

local function find_patent(patents, proc_id)
  if not patents then return nil end
  for _, p in ipairs(patents) do
    if p.process_id == proc_id then
      return p
    end
  end
  return nil
end

local function pick_contract_for(npc, contracts, claimed, war)
  local best = nil
  local best_score = -1e9
  local strat = npc.strategy

  for _, ctr in ipairs(contracts or {}) do
    if not claimed[ctr.id] then
      local s = ctr.reward_trade * 0.1
      local role = ctr.role
      if strat == "mass_budget" then
        if role == "mining" then s = s + 60
        elseif role == "transport" then s = s + 52
        else s = s - 35 -- 平价厂尽量避开高要求军规战船
        end
      elseif strat == "heavy_defense" then
        if role == "warship" then s = s + 75 + war * 25
        elseif role == "transport" and war >= 0.6 then s = s + 25
        else s = s - 15
        end
      elseif strat == "rd_patent" then
        if role == "transport" then s = s + 55
        elseif role == "warship" then s = s + 42
        else s = s + 10
        end
      end

      if s > best_score then
        best_score = s
        best = ctr
      end
    end
  end
  return best
end

function M.simulate_npc_month(ctx)
  local npcs = ctx.npc_companies or {}
  local contracts = ctx.contracts_available or {}
  local patents = ctx.patents or {}
  local prices = ctx.market_prices or {}
  local pack = ctx.world_pack or {}
  local war = pack.war_intensity or 0.25

  local claimed = {}
  local instructions = {}

  local alloy_p = prices["alloys"] or 5.0
  local comp_p = prices["composites"] or 6.0
  local armor_p = prices["armor_plate"] or 9.0
  local super_p = prices["superconductors"] or 10.0

  for _, npc in ipairs(npcs) do
    local strat = npc.strategy
    local inst = {
      npc_id = npc.id,
      rd_spend = 0.0,
      expand_shipyard = false,
      note = "",
    }

    -- 1. 研发投资与工艺专利策略分化
    if strat == "rd_patent" then
      -- 研发专利派：稳定重投研发，抢先申请轻量化精锻与超导热控专利
      if npc.cash > 240 then
        inst.rd_spend = 42.0
      end
      if (npc.rd_points or 0) >= 220 then
        if not has_item(npc.unlocked_processes, "proc_precision_light") then
          inst.unlock_and_patent_process = "proc_precision_light"
          inst.note = "突破并注册「精锻轻量化工艺」专利，开启授权版税收益"
        elseif not has_item(npc.unlocked_processes, "proc_cryo_thermal") then
          inst.unlock_and_patent_process = "proc_cryo_thermal"
          inst.note = "突破并注册「超导热控微蚀工艺」专利"
        end
      end
    elseif strat == "heavy_defense" then
      -- 军工巨头：定向攻克军规硬化工艺，同时按需购买超导热控专利授权
      if npc.cash > 300 and not has_item(npc.unlocked_processes, "proc_mil_spec") then
        inst.rd_spend = 28.0
      elseif npc.cash > 600 then
        inst.rd_spend = 10.0
      end
      if (npc.rd_points or 0) >= 220 and not has_item(npc.unlocked_processes, "proc_mil_spec") then
        inst.unlock_and_patent_process = "proc_mil_spec"
        inst.note = "攻克并注册「军规硬化与冗余工艺」专利"
      end
      -- 若研发实验室已注册超导或精锻专利且军工巨头现金充裕，付费购入授权
      local cryo_pat = find_patent(patents, "proc_cryo_thermal")
      if cryo_pat and cryo_pat.owner_id ~= npc.id and npc.cash > 520
          and not has_item(npc.licensed_processes, "proc_cryo_thermal")
          and not has_item(npc.unlocked_processes, "proc_cryo_thermal") then
        inst.license_process = "proc_cryo_thermal"
      end
    else
      -- 平价量产厂：极低研发投入，专注船坞产能扩张；若精锻工艺可显著降耗且现金充裕则购入授权
      if npc.cash > 480 then
        inst.rd_spend = 6.0
      end
      local light_pat = find_patent(patents, "proc_precision_light")
      if light_pat and light_pat.owner_id ~= npc.id and npc.cash > 560
          and not has_item(npc.licensed_processes, "proc_precision_light")
          and not has_item(npc.unlocked_processes, "proc_precision_light") then
        inst.license_process = "proc_precision_light"
      end
      if npc.cash >= 980 and (npc.shipyard_capacity or 120) < 220 then
        inst.expand_shipyard = true
      end
    end

    -- 2. 闲置船坞抢单与材料采购核算
    if (npc.active_build_months or 0) == 0 then
      local ctr = pick_contract_for(npc, contracts, claimed, war)
      if ctr then
        claimed[ctr.id] = true
        inst.accept_contract_id = ctr.id

        local role = ctr.role
        local mat_demand = {}
        local raw_cost = 0.0
        local months = 2

        if role == "mining" then
          mat_demand = { alloys = 14, composites = 10 }
          raw_cost = 14 * alloy_p + 10 * comp_p
          months = (strat == "mass_budget") and 1 or 2
        elseif role == "warship" then
          mat_demand = { alloys = 24, armor_plate = 12, superconductors = 8 }
          raw_cost = 24 * alloy_p + 12 * armor_p + 8 * super_p
          months = (strat == "heavy_defense") and 2 or 3
        else
          mat_demand = { alloys = 18, composites = 16, armor_plate = (war >= 0.6 and 9 or 3) }
          raw_cost = 18 * alloy_p + 16 * comp_p + mat_demand.armor_plate * armor_p
          months = (strat == "mass_budget") and 2 or 2
        end

        -- 工艺成本差异：廉价厂压材料成本但效率略低；研发/军工高端工艺提升毛利空间
        if strat == "mass_budget" then
          raw_cost = raw_cost * 0.84
        elseif strat == "heavy_defense" and has_item(npc.unlocked_processes, "proc_mil_spec") then
          raw_cost = raw_cost * 0.90
        elseif strat == "rd_patent" and has_item(npc.unlocked_processes, "proc_precision_light") then
          raw_cost = raw_cost * 0.86
        end

        -- 高船坞产能进一步缩短工期
        if (npc.shipyard_capacity or 120) >= 180 and months > 1 then
          months = months - 1
        end

        inst.build_months = months
        inst.material_cost = math.floor(raw_cost * 100 + 0.5) / 100
        inst.material_demand = mat_demand
        if inst.note == "" then
          inst.note = string.format("承接 %s（%d月交付，料本 %.0f）", ctr.title, months, inst.material_cost)
        end
      else
        if inst.note == "" then
          inst.note = "评估星区订单市场，暂未出手"
        end
      end
    else
      if inst.note == "" then
        inst.note = string.format("船坞装配中（剩余 %d 个月）", npc.active_build_months)
      end
    end

    table.insert(instructions, inst)
  end

  return instructions
end

return M
