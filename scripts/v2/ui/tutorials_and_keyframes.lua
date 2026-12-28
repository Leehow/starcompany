-- StarCompany V2 新手引导完成判定、指令进度映射与关键帧自动降速规则 (`scripts/v2/ui/tutorials_and_keyframes.lua`)
-- 单一真源来自 `data/v2/ui/ux_and_tutorials.json`，由 `scripts/v2/formulas/baked_ui.lua` 同步预烘焙。
-- 修改引导达成条件、指令分类、毕业奖励或关键帧自动降速规则后，运行 `sc-cli lua-reload` 即刻生效。

local M = {}

local function list_contains(arr, needle)
  if arr == nil then
    return false
  end
  for i = 1, #arr do
    if tostring(arr[i] or "") == needle then
      return true
    end
  end
  return false
end

function M.classify_tutorial_command(ctx)
  local cmd = tostring(ctx.cmd_kind or "")
  local role = tostring(ctx.seat_role or "")
  local cf = DATA.ui.ux_and_tutorials.command_flags
  if role == "lord" then
    return {
      fiscal_action_done = list_contains(cf.lord_fiscal_cmds, cmd),
      draft_or_sortie_done = list_contains(cf.lord_military_cmds, cmd),
      court_action_done = list_contains(cf.lord_court_cmds, cmd),
    }
  end
  if role == "corp" then
    return {
      science_configured = list_contains(cf.corp_science_cmds, cmd),
      prototype_tested = list_contains(cf.corp_proto_cmds, cmd),
      blueprint_saved = list_contains(cf.corp_bp_cmds, cmd),
      workshop_or_trade_done = list_contains(cf.corp_workshop_cmds, cmd),
      order_or_build_done = list_contains(cf.corp_build_cmds, cmd),
      patent_or_concession_done = list_contains(cf.corp_patent_cmds, cmd),
    }
  end
  return {}
end

function M.evaluate_lord_tutorial(ctx)
  local cfg = DATA.ui.ux_and_tutorials.lord_tutorial
  local done_by_id = {
    survey_frontier = (ctx.player_surveyed or 0) >= 2,
    claim_and_colonize = (ctx.player_owned_sys or 0) >= 2 and (ctx.player_owned_or_col_planets or 0) >= 2,
    fiscal_and_concession = (ctx.fiscal_action_done == true) or ((ctx.auctions_count or 0) > 0) or ((ctx.concessions_count or 0) > 0),
    charter_and_rfq = ((ctx.tenders_count or 0) > 0) or ((ctx.procurements_count or 0) > 0),
    warroom_sortie = (ctx.draft_or_sortie_done == true),
    court_graduation = (ctx.court_action_done == true) or (ctx.completed == true) or (ctx.reward_claimed == true),
  }
  local done_list = {}
  local current_step = #cfg.steps - 1
  local found_unfinished = false
  local all_core_done = true
  for i = 1, #cfg.steps do
    local st = cfg.steps[i]
    local d = done_by_id[st.id] == true
    done_list[i] = d
    if not d then
      if st.id ~= "court_graduation" then
        all_core_done = false
      end
      if not found_unfinished then
        current_step = i - 1
        found_unfinished = true
      end
    end
  end
  return {
    graduation_reward_cr = cfg.graduation_reward_cr,
    current_step = current_step,
    all_core_done = all_core_done,
    step_done = done_list,
  }
end

function M.evaluate_corp_tutorial(ctx)
  local cfg = DATA.ui.ux_and_tutorials.corp_tutorial
  local done_by_id = {
    science_budget = (ctx.science_configured == true),
    prototype_bench = (ctx.prototype_tested == true) or (ctx.has_custom_cert == true),
    modular_blueprint = (ctx.blueprint_saved == true),
    workshop_supply = (ctx.workshop_or_trade_done == true) or ((ctx.workshop_tasks_count or 0) > 0),
    drydock_launch = (ctx.order_or_build_done == true) or ((ctx.total_deliveries or 0) > 0) or ((ctx.shipyard_jobs_count or 0) > 0),
    patent_or_mine = (ctx.patent_or_concession_done == true) or ((ctx.patents_count or 0) > 0),
  }
  local done_list = {}
  local current_step = #cfg.steps - 1
  local found_unfinished = false
  local all_core_done = true
  for i = 1, #cfg.steps do
    local st = cfg.steps[i]
    local d = done_by_id[st.id] == true
    done_list[i] = d
    if not d then
      all_core_done = false
      if not found_unfinished then
        current_step = i - 1
        found_unfinished = true
      end
    end
  end
  return {
    graduation_reward_cr = cfg.graduation_reward_cr,
    current_step = current_step,
    all_core_done = all_core_done,
    step_done = done_list,
  }
end

function M.should_trigger_keyframe_slowdown(ctx)
  local evs = ctx.events or {}
  local tags = DATA.ui.ux_and_tutorials.critical_keyframe_tags
  for i = 1, #evs do
    local ev = tostring(evs[i] or "")
    for j = 1, #tags do
      local tag = tostring(tags[j] or "")
      if tag ~= "" and string.find(ev, tag, 1, true) ~= nil then
        return { trigger = true, matched_tag = tag }
      end
    end
  end
  return { trigger = false, matched_tag = "" }
end

return M
