-- StarCompany 传统确定性 AI 决策器（效用评分 / ai_weight 模式）
-- 零 LLM、100% 确定性、透明可解释；所有打分因子会返回前端「传统 AI 控制台」便于随时调优。

local M = {}

local PROFILE_WEIGHTS = {
  balanced = {
    rd_start = 1.0,
    rd_boost = 0.9,
    industry = 1.0,
    trade = 1.0,
    security = 1.0,
    survey = 1.0,
    preferred_domain = nil,
  },
  industrial = {
    rd_start = 0.95,
    rd_boost = 0.85,
    industry = 1.35,
    trade = 1.05,
    security = 0.9,
    survey = 0.9,
    preferred_domain = "mining_industry",
  },
  rd_rush = {
    rd_start = 1.4,
    rd_boost = 1.35,
    industry = 0.85,
    trade = 1.05,
    security = 0.85,
    survey = 1.25,
    preferred_domain = "energy_propulsion",
  },
  security_first = {
    rd_start = 0.95,
    rd_boost = 0.85,
    industry = 0.95,
    trade = 1.0,
    security = 1.5,
    survey = 0.85,
    preferred_domain = "life_governance",
  },
}

local function add_factor(factors, score, delta, reason)
  if delta ~= 0 then
    table.insert(factors, string.format("%s (%+.1f)", reason, delta))
  end
  return score + delta
end

local function score_candidate(state, cand, profile, weights)
  local cat = cand.category
  local meta = cand.meta or {}
  local fc = state.forecast or {}
  local net = fc.net or {}
  local stock = state.resources or {}
  local society = fc.planet_society or { crime = 0, stability = 50, happiness = 50 }
  local factors = {}
  local score = 0.0

  if cat == "event" then
    score = add_factor(factors, score, 100.0, "待决事件优先级最高")
    local opt = meta.option_id or ""
    if profile == "rd_rush" and (opt == "study_sample" or opt == "reverse_engineer" or opt == "analyze_prism" or opt == "open_fellowship") then
      score = add_factor(factors, score, 35.0, "契合研发驱动档案")
    elseif profile == "industrial" and (opt == "extract_ore" or opt == "strict_quota") then
      score = add_factor(factors, score, 30.0, "契合重工矿业档案")
    elseif opt == "supply_contract" or opt == "study_sample" or opt == "reverse_engineer" or opt == "analyze_prism" then
      score = add_factor(factors, score, 18.0, "长期复合收益更优")
    end
    return score, factors
  end

  if cat == "wait" then
    score = add_factor(factors, score, 22.0, "稳健推进基准线")
    if state.industry and state.industry.queue and #state.industry.queue > 0 then
      score = add_factor(factors, score, 6.0, "建造队列正在施工")
    end
    return score, factors
  end

  -- 1. 紧急赤字修复（市场买入或优先岗位）
  if cat == "trade_buy" then
    local res = meta.resource
    local cur = stock[res] or 0
    local monthly = net[res] or 0
    local trade_stock = stock["trade"] or 0
    score = add_factor(factors, score, 5.0, "市场采购基础分")
    if monthly < 0 and cur < 60 then
      score = add_factor(factors, score, 65.0 * weights.trade, string.format("%s低库存且月赤字 %.1f", res, monthly))
    elseif cur < 25 then
      score = add_factor(factors, score, 42.0 * weights.trade, string.format("%s库存紧缺(%.1f)", res, cur))
    else
      score = add_factor(factors, score, -15.0, "库存充足无需紧急采购")
    end
    if trade_stock < 80 then
      score = add_factor(factors, score, -20.0, "保留贸易信用应对研发预算")
    end
    return score, factors
  end

  if cat == "trade_sell" then
    local res = meta.resource
    local cur = stock[res] or 0
    local monthly = net[res] or 0
    local trade_stock = stock["trade"] or 0
    local trade_net = net["trade"] or 0
    score = add_factor(factors, score, 4.0, "市场变现基础分")
    if (trade_stock < 120 or trade_net < 0) and cur > 260 and monthly > 0 then
      score = add_factor(factors, score, 54.0 * weights.trade, "补充贸易信用保障研发预算")
    elseif cur > 900 and monthly > 5 then
      score = add_factor(factors, score, 28.0 * weights.trade, "消化高库存盈余换取资金")
    else
      score = add_factor(factors, score, -12.0, "暂不急于抛售资源")
    end
    return score, factors
  end

  -- 2. 项目制研发 R&D 立项与并行团队调配
  if cat == "rd_start" then
    local trade_stock = stock["trade"] or 0
    local cg_stock = stock["consumer_goods"] or 0
    score = add_factor(factors, score, 48.0 * weights.rd_start, "存在空闲研发团队可立项")
    if state.rd and state.rd.active and #state.rd.active == 0 then
      score = add_factor(factors, score, 24.0, "当前无在研课题，急需启动研发")
    end
    if meta.project_id == "rd_matrix_organization" then
      score = add_factor(factors, score, 16.0, "扩容研发团队名额的战略课题")
    end
    if meta.unlocks_buildings and #meta.unlocks_buildings > 0 then
      score = add_factor(factors, score, 10.0, "结项可解锁核心建筑")
    end
    if weights.preferred_domain and meta.domain == weights.preferred_domain then
      score = add_factor(factors, score, 15.0, "契合策略主攻领域 " .. meta.domain)
    end
    if trade_stock < 60 or cg_stock < 20 then
      score = add_factor(factors, score, -35.0, "预算库存偏紧，谨慎新立项")
    end
    return score, factors
  end

  if cat == "rd_boost" then
    local trade_stock = stock["trade"] or 0
    local cg_stock = stock["consumer_goods"] or 0
    score = add_factor(factors, score, 34.0 * weights.rd_boost, "向在研课题增派并行团队加速")
    if trade_stock > 180 and cg_stock > 45 then
      score = add_factor(factors, score, 18.0, "经费充裕适合多团队并行冲刺")
    else
      score = add_factor(factors, score, -22.0, "经费储备一般，控制月预算支出")
    end
    if weights.preferred_domain and meta.domain == weights.preferred_domain then
      score = add_factor(factors, score, 10.0, "契合主攻研发领域")
    end
    return score, factors
  end

  -- 3. 建筑建造
  if cat == "build_building" then
    local item = meta.item_id
    local unemployed = fc.unemployed or 0
    score = add_factor(factors, score, 20.0 * weights.industry, "基建产能扩张基础分")

    if item == "building_mineral_purification_plant" or item == "building_energy_grid" then
      score = add_factor(factors, score, 38.0 * weights.industry, "高性价比星球全局增产建筑")
    elseif item == "building_rd_campus" then
      score = add_factor(factors, score, 42.0 * weights.rd_start, "研发园区直接增加可并行研发团队")
    elseif item == "building_precinct_house" then
      if society.crime >= 20 then
        score = add_factor(factors, score, 45.0 * weights.security, string.format("总部犯罪度 %.1f 偏高，需要安保分局", society.crime))
      else
        score = add_factor(factors, score, -15.0, "治安尚稳，暂缓扩建安保")
      end
    elseif item == "building_factory_1" and (net["consumer_goods"] or 0) < 4 then
      score = add_factor(factors, score, 36.0 * weights.industry, "消费品净产出偏低，扩建民用工厂")
    elseif item == "building_commercial_zone" and (net["trade"] or 0) < 12 then
      score = add_factor(factors, score, 32.0 * weights.trade, "扩充商贸席位支撑研发经费")
    elseif item == "building_research_lab_1" then
      score = add_factor(factors, score, 28.0 * weights.rd_start, "扩充三系科研席位")
    elseif item == "building_foundry_1" and (net["alloys"] or 0) < 8 then
      score = add_factor(factors, score, 26.0 * weights.industry, "提升合金产能")
    elseif item == "building_hydroponics_farm" and (net["food"] or 0) < 5 then
      score = add_factor(factors, score, 34.0, "保障总部人口口粮盈余")
    end

    if unemployed > 40 then
      score = add_factor(factors, score, 14.0, string.format("存在 %d 未就业人口，急需新增岗位", unemployed))
    end
    if (net["energy"] or 0) < 4 then
      score = add_factor(factors, score, -18.0, "能源净盈余紧张，控制新增建筑维护费")
    end
    return score, factors
  end

  -- 4. 舰船建造
  if cat == "build_ship" then
    local fleet_cnt = meta.fleet_count or 1
    score = add_factor(factors, score, 12.0, "舰队扩编基础分")
    if meta.item_id == "survey_vessel" and fleet_cnt < 3 then
      score = add_factor(factors, score, 30.0 * weights.survey, "增配深空勘探舰提高异常发现率")
    elseif fleet_cnt < 2 then
      score = add_factor(factors, score, 14.0, "补充基础护航编制")
    else
      score = add_factor(factors, score, -8.0, "现有舰队规模已够用")
    end
    return score, factors
  end

  -- 5. 岗位优先级调度
  if cat == "prioritize_job" then
    local job = meta.job_id
    score = add_factor(factors, score, 8.0, "岗位微调基础分")
    if job == "enforcer" and society.crime >= 18 then
      score = add_factor(factors, score, 44.0 * weights.security, "犯罪度抬升，优先补满安保执法岗")
    elseif job == "artisan" and (net["consumer_goods"] or 0) < 2 then
      score = add_factor(factors, score, 42.0, "消费品吃紧，优先保障精密工匠")
    elseif job == "miner" and (net["minerals"] or 0) < 12 then
      score = add_factor(factors, score, 34.0 * weights.industry, "优先补员采矿工保障基建原料")
    elseif job == "technician" and (net["energy"] or 0) < 6 then
      score = add_factor(factors, score, 38.0, "能源盈余不足，优先补员能源技工")
    elseif job == "trader" and (net["trade"] or 0) < 10 then
      score = add_factor(factors, score, 30.0, "优先补员商贸专员保障现金流")
    elseif (job == "physicist" or job == "biologist" or job == "engineer") and profile == "rd_rush" then
      score = add_factor(factors, score, 26.0, "研发优先档案补员科研岗位")
    end
    return score, factors
  end

  -- 6. 总部民生福利治理
  if cat == "govern" then
    local cg_stock = stock["consumer_goods"] or 0
    local cg_net = net["consumer_goods"] or 0
    score = add_factor(factors, score, 6.0, "民生福利评估")
    if society.crime >= 22 and cg_stock >= 40 and cg_net >= 2 then
      score = add_factor(factors, score, 38.0 * weights.security, "消费品充裕，用福利降低犯罪并提升稳定度")
    else
      score = add_factor(factors, score, -10.0, "当前无需额外开启消费品福利")
    end
    return score, factors
  end

  -- 7. 小行星调查队
  if cat == "survey" then
    score = add_factor(factors, score, 46.0 * weights.survey, "启动免费深空小行星调查队获取异常与科研点")
    return score, factors
  end

  -- 8. 飞船公司闭环：接单、船坞排产与工艺专利注册
  if cat == "start_shipyard_build" then
    local reward = meta.reward_trade or 300
    local cost = meta.estimated_cost or 150
    local margin = reward - cost
    score = add_factor(factors, score, 64.0 * weights.industry, "活跃订单立即排产交付变现")
    if margin > 120 then
      score = add_factor(factors, score, 22.0, string.format("预计毛利 %.0f 贸易信用", margin))
    end
    return score, factors
  end

  if cat == "accept_contract" then
    local reward = meta.reward_trade or 300
    score = add_factor(factors, score, 52.0 * weights.industry, string.format("承接可交付订单（报酬 %.0f）", reward))
    if meta.role == "warship" and profile == "industrial" then
      score = add_factor(factors, score, 16.0, "重工路线偏爱高溢价战船订单")
    elseif meta.role == "transport" and profile == "balanced" then
      score = add_factor(factors, score, 12.0, "均衡路线稳健承接货运订单")
    end
    return score, factors
  end

  if cat == "register_patent" then
    local royalty = meta.royalty_per_month or 18
    score = add_factor(factors, score, 58.0 * weights.rd_start, string.format("抢注工艺专利赚取 %.0f/月版税", royalty))
    return score, factors
  end

  return score, factors
end

function M.choose_ai_action(ctx)
  local state = ctx.state
  local candidates = ctx.candidates or {}
  local profile = ctx.profile or "balanced"
  local weights = PROFILE_WEIGHTS[profile] or PROFILE_WEIGHTS.balanced

  local scored = {}
  for _, cand in ipairs(candidates) do
    local s, factors = score_candidate(state, cand, profile, weights)
    table.insert(scored, {
      action = cand.action,
      label = cand.label,
      score = math.floor(s * 10 + 0.5) / 10,
      factors = factors,
    })
  end

  table.sort(scored, function(a, b)
    if a.score ~= b.score then
      return a.score > b.score
    end
    return a.label < b.label
  end)

  local top = {}
  for i = 1, math.min(6, #scored) do
    table.insert(top, scored[i])
  end

  local best = scored[1] or {
    action = { type = "wait" },
    label = "维持现状并推进下月",
    score = 0.0,
    factors = { "无其他可执行选项" },
  }

  local reason = string.format(
    "[%s] 选中「%s」（综合效用 %.1f）：%s",
    profile,
    best.label,
    best.score,
    table.concat(best.factors, "；")
  )

  return {
    profile = profile,
    action = best.action,
    label = best.label,
    reason = reason,
    top_candidates = top,
  }
end

return M
