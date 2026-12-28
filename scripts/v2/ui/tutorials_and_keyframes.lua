-- StarCompany V2 新手引导完成判定、指令进度映射与关键帧自动降速规则 (`scripts/v2/ui/tutorials_and_keyframes.lua`)
-- 结合 `data/v2/ui/ux_and_tutorials.json`：
-- 修改引导达成条件、指令分类、毕业奖励或关键帧自动降速规则后，运行 `sc-cli lua-reload` 即刻生效。

local M = {}

local LORD_FISCAL_CMDS = {
  set_poll_tax_tier = true,
  toggle_consumption_tax = true,
  set_resource_tariff = true,
  set_commodity_tariff_fine = true,
  set_planet_tax = true,
  set_sector_tax = true,
  set_city_consumption_tax = true,
  subsidize_firm = true,
  subsidize_player_corp = true,
  build_imperial_project = true,
  start_empire_wonder = true,
  set_local_industry_policy = true,
  set_planet_routing = true,
  list_concession_auction = true,
}

local LORD_MILITARY_CMDS = {
  draft_and_train_crew = true,
  move_fleet = true,
  assign_ship_crew = true,
  recruit_ground_regiment = true,
  launch_marine_boarding_assault = true,
  launch_planetary_invasion = true,
}

local LORD_COURT_CMDS = {
  enfeoff_noble = true,
  appoint_governor = true,
  set_governor_retention = true,
  audit_planet = true,
  build_planet_district = true,
  build_planet_building = true,
  appease_house = true,
  revoke_house = true,
  purge_governor = true,
  reply_kickback = true,
  review_voyage_charter = true,
  respond_peace_petition = true,
  propose_parliament_bill = true,
  whip_parliament_vote = true,
}

local CORP_SCIENCE_CMDS = {
  configure_science_budgets = true,
  set_active_rd_frontiers = true,
  schedule_science_probe = true,
}

local CORP_PROTO_CMDS = {
  design_component_prototype = true,
  run_component_bench_test = true,
  iterate_component_prototype = true,
  certify_component = true,
}

local CORP_BP_CMDS = {
  save_blueprint = true,
  design_macro_block_blueprint = true,
  design_multi_deck_blueprint = true,
  clone_blueprint_block = true,
}

local CORP_WORKSHOP_CMDS = {
  configure_production_line = true,
  upgrade_workshop = true,
  expand_assembly_yard = true,
  expand_shipyard_bay = true,
  unlock_tooling_improvement = true,
  market_trade = true,
}

local CORP_BUILD_CMDS = {
  start_ship_build = true,
  submit_rfq_quote = true,
  pitch_blueprint_to_polity = true,
  build_demonstrator = true,
}

local CORP_PATENT_CMDS = {
  register_patent = true,
  publish_patent_listing = true,
  license_vendor_patent = true,
  bid_concession = true,
}

function M.classify_tutorial_command(ctx)
  local cmd = tostring(ctx.cmd_kind or "")
  local role = tostring(ctx.seat_role or "")
  if role == "lord" then
    return {
      fiscal_action_done = LORD_FISCAL_CMDS[cmd] == true,
      draft_or_sortie_done = LORD_MILITARY_CMDS[cmd] == true,
      court_action_done = LORD_COURT_CMDS[cmd] == true,
    }
  end
  if role == "corp" then
    return {
      science_configured = CORP_SCIENCE_CMDS[cmd] == true,
      prototype_tested = CORP_PROTO_CMDS[cmd] == true,
      blueprint_saved = CORP_BP_CMDS[cmd] == true,
      workshop_or_trade_done = CORP_WORKSHOP_CMDS[cmd] == true,
      order_or_build_done = CORP_BUILD_CMDS[cmd] == true,
      patent_or_concession_done = CORP_PATENT_CMDS[cmd] == true,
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
