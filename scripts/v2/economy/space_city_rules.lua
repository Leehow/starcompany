-- StarCompany V2 百万级太空舰城月度薪酬分红与随舰部件大修抵扣脚本 (`scripts/v2/economy/space_city_rules.lua`)
-- 运行于月结边界与大修指令路径（`DailyLuaCalls == 0`，纯整数确定性，零浮点/禁 `pairs`）。

local M = {}

local function sc_cfg()
  if DATA and DATA.economy and DATA.economy.space_city then
    return DATA.economy.space_city
  end
  return {}
end

-- 1. 单艘太空舰城月度军人津贴、工坊托底补贴、平民薪资与零售盈余回流计算
function M.settle_space_city_ship_month(ctx)
  local sc = sc_cfg()
  local ms = sc.monthly_settlement or {}
  local mil_rate = sc.monthly_military_stipend_per_1k_persons_milli or 500
  local civ_rate = sc.monthly_civilian_wage_per_1k_persons_milli or 400
  local payroll_cap_bp = ms.civ_payroll_max_firm_cash_bp or 8500
  local cushion_base = ms.retail_working_cushion_base_milli or 140000
  local cushion_months = ms.retail_working_cushion_wage_months or 2
  local morale_pen = ms.mil_shortfall_morale_penalty_bp or 600
  local morale_floor = ms.mil_shortfall_morale_floor_bp or 1500

  local owner_bal = math.max(0, ctx.owner_balance_milli or 0)
  local firm_bal = math.max(0, ctx.shipfirm_balance_milli or 0)
  local owner_is_firm = ctx.owner_equals_shipfirm == true
  local ind_cells = ctx.ind_cells or 0

  -- (a) 军人津贴（按籍贯政权逐笔扣减船东余额，严格零透支）
  local mil_cohorts = ctx.mil_by_polity or {}
  local mil_payments = {}
  local mil_pay_idx = 1
  local total_mil_persons = 0
  local total_mil_paid = 0
  local mil_shortfall = false

  for i = 1, #mil_cohorts do
    local row = mil_cohorts[i]
    local persons = row.persons or 0
    total_mil_persons = total_mil_persons + persons
    local due = (persons * mil_rate) // 1000
    if due > 0 then
      local pay = math.min(due, owner_bal)
      if pay < due then
        mil_shortfall = true
      end
      if pay > 0 and row.owner_equals_hh ~= true then
        owner_bal = owner_bal - pay
        if owner_is_firm then
          firm_bal = owner_bal
        end
        total_mil_paid = total_mil_paid + pay
        mil_payments[mil_pay_idx] = {
          polity_id = row.polity_id,
          amount_milli = pay,
        }
        mil_pay_idx = mil_pay_idx + 1
      end
    end
  end

  -- (b) 随舰企业平民薪资与随舰工坊技师托底补贴
  local civ_cohorts = ctx.civ_by_polity or {}
  local total_civ_persons = 0
  for i = 1, #civ_cohorts do
    total_civ_persons = total_civ_persons + (civ_cohorts[i].persons or 0)
  end

  local retainer_topup = 0
  local civ_payments = {}
  local civ_pay_idx = 1
  local total_civ_paid = 0

  if total_civ_persons > 0 then
    local total_wage_due = (total_civ_persons * civ_rate) // 1000
    if ind_cells > 0 and firm_bal < total_wage_due and (not owner_is_firm) then
      local gap = total_wage_due - firm_bal
      retainer_topup = math.min(gap, owner_bal)
      if retainer_topup > 0 then
        owner_bal = owner_bal - retainer_topup
        firm_bal = firm_bal + retainer_topup
      end
    end

    local max_from_firm = (firm_bal * payroll_cap_bp) // 10000
    local payroll_budget = math.min(max_from_firm, total_wage_due)
    if payroll_budget > 0 then
      local rem_budget = payroll_budget
      for i = 1, #civ_cohorts do
        if rem_budget <= 0 then
          break
        end
        local row = civ_cohorts[i]
        local persons = row.persons or 0
        local share = (payroll_budget * persons) // total_civ_persons
        if share > rem_budget then
          share = rem_budget
        end
        if share > 0 and row.firm_equals_hh ~= true then
          rem_budget = rem_budget - share
          firm_bal = firm_bal - share
          total_civ_paid = total_civ_paid + share
          civ_payments[civ_pay_idx] = {
            polity_id = row.polity_id,
            amount_milli = share,
          }
          civ_pay_idx = civ_pay_idx + 1
        end
      end
    end
  end

  -- (c) 商业天街超额工作现金回流所属国居民池（防止数十年货币沉淀）
  local working_cushion = cushion_base + (total_civ_persons * civ_rate * cushion_months) // 1000
  local retail_dividend = 0
  if firm_bal > working_cushion and ctx.firm_equals_default_hh ~= true then
    retail_dividend = firm_bal - working_cushion
  end

  local next_morale = ctx.morale_bp or (sc.default_morale_bp or 9000)
  if mil_shortfall then
    next_morale = math.max(morale_floor, next_morale - morale_pen)
  end

  local note_min_persons = ms.monthly_note_min_persons or 50000
  local emit_summary_note = ((total_mil_persons + total_civ_persons) >= note_min_persons)

  return {
    ship_id = ctx.ship_id or "",
    mil_payments = mil_payments,
    total_mil_paid_milli = total_mil_paid,
    mil_shortfall = mil_shortfall,
    retainer_topup_milli = retainer_topup,
    civ_payments = civ_payments,
    total_civ_paid_milli = total_civ_paid,
    retail_dividend_milli = retail_dividend,
    next_morale_bp = next_morale,
    next_owner_balance_milli = owner_bal,
    emit_summary_note = emit_summary_note,
  }
end

-- 2. 批量月结入口（分批调用防止超单次指令 Gas 上限，并按船序实时扣减同一船东共享现金池）
function M.settle_space_city_ships_batch(ctx)
  local ships = ctx.ships or {}
  local owner_bals = ctx.owner_balances or {}
  local tracked = {}
  local out = {}
  for i = 1, #ships do
    local s = ships[i]
    local okey = s.owner_key
    local cur_owner_bal = s.owner_balance_milli or 0
    if okey ~= nil and okey ~= "" then
      if tracked[okey] ~= nil then
        cur_owner_bal = tracked[okey]
      elseif owner_bals[okey] ~= nil then
        cur_owner_bal = owner_bals[okey]
      end
    end
    local ship_ctx = {
      ship_id = s.ship_id,
      owner_balance_milli = cur_owner_bal,
      shipfirm_balance_milli = s.shipfirm_balance_milli,
      owner_equals_shipfirm = s.owner_equals_shipfirm,
      ind_cells = s.ind_cells,
      mil_by_polity = s.mil_by_polity,
      civ_by_polity = s.civ_by_polity,
      firm_equals_default_hh = s.firm_equals_default_hh,
      morale_bp = s.morale_bp,
    }
    local res = M.settle_space_city_ship_month(ship_ctx)
    if okey ~= nil and okey ~= "" then
      tracked[okey] = res.next_owner_balance_milli
    end
    out[i] = res
  end
  return { results = out }
end

-- 3. 战损大修 (`ServiceNavalOverhaul`) 消耗随舰自产功能件抵扣合金与装甲板 BOM 规则
function M.plan_overhaul_component_consumption(ctx)
  local sc = sc_cfg()
  local cw = sc.component_workshop or {}
  local alloys_disc = cw.overhaul_alloys_discount_per_unit_milli or 8000
  local armor_disc = cw.overhaul_armor_discount_per_unit_milli or 5000
  local prio = cw.overhaul_priority or {
    "turret_assembly",
    "propulsion_kit",
    "specialty_hold_rig",
    "fire_control_module",
  }

  local stock_map = ctx.stock or {}
  local ordered = {}
  local seen = {}
  local ord_idx = 1

  for i = 1, #prio do
    local k = prio[i]
    local cnt = stock_map[k] or 0
    if cnt > 0 then
      ordered[ord_idx] = { key = k, count = cnt }
      ord_idx = ord_idx + 1
      seen[k] = true
    end
  end
  for k, cnt in spairs(stock_map) do
    if (cnt or 0) > 0 and (not seen[k]) then
      ordered[ord_idx] = { key = k, count = cnt }
      ord_idx = ord_idx + 1
    end
  end

  local alloys_need = math.max(0, ctx.alloys_need_milli or 0)
  local armor_need = math.max(0, ctx.armor_need_milli or 0)
  local consumed = {}
  local cons_idx = 1
  local total_used = 0

  for i = 1, #ordered do
    if alloys_need <= 0 and armor_need <= 0 then
      break
    end
    local item = ordered[i]
    local used_k = 0
    while item.count > 0 and (alloys_need > 0 or armor_need > 0) do
      item.count = item.count - 1
      used_k = used_k + 1
      total_used = total_used + 1
      alloys_need = math.max(0, alloys_need - alloys_disc)
      armor_need = math.max(0, armor_need - armor_disc)
    end
    if used_k > 0 then
      consumed[cons_idx] = { key = item.key, used = used_k }
      cons_idx = cons_idx + 1
    end
  end

  return {
    total_used = total_used,
    alloys_need_after_milli = alloys_need,
    armor_need_after_milli = armor_need,
    consumed = consumed,
  }
end

return M
