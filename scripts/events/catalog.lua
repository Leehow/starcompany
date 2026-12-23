-- StarCompany 事件与异常目录（Lua 热重载）
-- 所有状态变更均通过声明式 `commands` 返回给 Rust 内核校验并原子落盘。

local M = {}

local function has_flag(state, flag)
  if not state.events or not state.events.flags then
    return false
  end
  for _, f in ipairs(state.events.flags) do
    if f == flag then
      return true
    end
  end
  return false
end

function M.on_month_tick(ctx)
  local state = ctx.state
  local survey = ctx.survey
  local drafts = {}

  -- 1. 保留并对接《群星》小行星异常调查体验（基于确定性掷骰）
  if survey and survey.anomaly_hit then
    local roll = ctx.survey.anomaly_roll or 0
    local loc_name = string.format("%s第 %d 号小行星", survey.system_name, survey.asteroid_index)

    if roll < 380 then
      table.insert(drafts, {
        id = "sc_anomaly.coprolite",
        title = "异常勘探：远古生物化石层",
        text = string.format(
          "勘探队在%s的岩芯中发现保存完好的远古生物化石（参考原版 anomaly.1）。样本具有极高科研价值，也可直接交由市场拍卖。",
          loc_name
        ),
        source = "scripts/events/catalog.lua (ref: events/anomaly_events_1.txt#anomaly.1)",
        target = survey.target_id,
        options = {
          {
            id = "study_sample",
            label = "送入生物实验室深入研究",
            tooltip = "标记轨道社会学矿藏，获得 +180 储存社会学研发点",
          },
          {
            id = "auction_specimen",
            label = "向星际藏家拍卖样本",
            tooltip = "立即获得 +140 贸易信用",
          },
        },
      })
    elseif roll < 740 then
      table.insert(drafts, {
        id = "sc_anomaly.asteroid_fossils",
        title = "异常勘探：小行星微重力矿簇",
        text = string.format(
          "调查队在%s发现罕见的微重力晶体矿脉（参考原版 anomaly.15），可快速开采或用于工程工艺逆向分析。",
          loc_name
        ),
        source = "scripts/events/catalog.lua (ref: events/anomaly_events_1.txt#anomaly.15)",
        target = survey.target_id,
        options = {
          {
            id = "extract_ore",
            label = "组织紧急采掘回收",
            tooltip = "立即获得 +180 矿物与 +20 合金",
          },
          {
            id = "reverse_engineer",
            label = "归档给工程研发团队",
            tooltip = "获得 +220 储存工程学研发点",
          },
        },
      })
    else
      table.insert(drafts, {
        id = "sc_anomaly.temporal_prism",
        title = "高危异常：时间棱镜残片",
        text = string.format(
          "传感器在%s捕获到周期性相干时空畸变（参考原版 anomaly.6788）。研究它能显著加速物理学课题。",
          loc_name
        ),
        source = "scripts/events/catalog.lua (ref: events/anomaly_events_4.txt#anomaly.6788)",
        target = survey.target_id,
        options = {
          {
            id = "analyze_prism",
            label = "建立量子观测阵列解析",
            tooltip = "标记物理学轨道矿藏，获得 +240 储存物理学研发点",
          },
        },
      })
    end
  end

  -- 2. StarCompany 公司经营节点事件（不与异常同月叠加）
  if #drafts == 0 and state.months_elapsed == 6 and not has_flag(state, "event_first_board_review") then
    table.insert(drafts, {
      id = "sc_corp.board_review",
      title = "董事会半年度战略复盘",
      text = string.format(
        "「%s」已完成首阶段运转。董事会要求决定下一阶段的企业经营政策：签署长协贸易渠道、设立开放研发奖金，还是推行严苛矿区班次以冲刺原料储备？",
        state.company_name
      ),
      source = "scripts/events/catalog.lua",
      target = nil,
      options = {
        {
          id = "supply_contract",
          label = "签署星际供应链长协",
          tooltip = "永久提升商贸专员产出 +10%，立即获 +60 贸易信用",
        },
        {
          id = "open_fellowship",
          label = "设立前沿课题联合基金",
          tooltip = "支付 50 贸易信用，永久提升全公司 R&D 研发速度 +8%",
        },
        {
          id = "strict_quota",
          label = "推行重工矿区高额配额",
          tooltip = "永久提升采矿工产出 +10%，但总部幸福度 -4%",
        },
      },
    })
  end

  return drafts
end

function M.resolve_event_choice(ctx)
  local card = ctx.card
  local option_id = ctx.option_id
  local id = card.id

  if id == "sc_anomaly.coprolite" then
    if option_id == "study_sample" then
      return {
        outcome = "已完成化石采样分析：登记社会学轨道矿藏并入账 180 储存社会学研发点。",
        commands = {
          { cmd = "add_survey_deposit", target_id = card.target, deposit = "d_society_3" },
          { cmd = "add_survey_modifier", target_id = card.target, modifier = "asteroid_coprolite" },
          { cmd = "add_stored_research", discipline = "society", amount = 180 },
        },
      }
    else
      return {
        outcome = "化石标本完成星际拍卖，公司入账 140 贸易信用。",
        commands = {
          { cmd = "add_resource", resource = "trade", amount = 140 },
        },
      }
    end
  elseif id == "sc_anomaly.asteroid_fossils" then
    if option_id == "extract_ore" then
      return {
        outcome = "紧急采掘回收完成：入账 180 矿物与 20 合金。",
        commands = {
          { cmd = "add_resource", resource = "minerals", amount = 180 },
          { cmd = "add_resource", resource = "alloys", amount = 20 },
        },
      }
    else
      return {
        outcome = "晶体结构数据已移交工程研发部：入账 220 储存工程学研发点。",
        commands = {
          { cmd = "add_stored_research", discipline = "engineering", amount = 220 },
        },
      }
    end
  elseif id == "sc_anomaly.temporal_prism" then
    return {
      outcome = "时空棱镜观测建档完毕：标记物理学轨道矿藏并入账 240 储存物理学研发点。",
      commands = {
        { cmd = "add_survey_deposit", target_id = card.target, deposit = "d_physics_3" },
        { cmd = "add_stored_research", discipline = "physics", amount = 240 },
      },
    }
  elseif id == "sc_corp.board_review" then
    if option_id == "supply_contract" then
      return {
        outcome = "签署星际长协成功：商贸专员效率永久 +10%，并获 60 贸易信用预付款。",
        commands = {
          { cmd = "set_flag", flag = "event_first_board_review" },
          { cmd = "set_flag", flag = "flag_corporate_supply_contract" },
          { cmd = "add_resource", resource = "trade", amount = 60 },
        },
      }
    elseif option_id == "open_fellowship" then
      return {
        outcome = "联合研发基金设立完成：投入 50 贸易信用，全公司研发推进速度永久 +8%。",
        commands = {
          { cmd = "set_flag", flag = "event_first_board_review" },
          { cmd = "set_flag", flag = "flag_open_lab_fellowship" },
          { cmd = "add_resource", resource = "trade", amount = -50 },
        },
      }
    else
      return {
        outcome = "矿区高额配额生效：采矿工产出永久 +10%，总部星球幸福度 -4%。",
        commands = {
          { cmd = "set_flag", flag = "event_first_board_review" },
          { cmd = "set_flag", flag = "flag_strict_shift_quota" },
        },
      }
    end
  end

  return {
    outcome = "事件已归档处理。",
    commands = {},
  }
end

return M
