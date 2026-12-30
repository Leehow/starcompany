-- StarCompany V2 星际物流船队、区域精炼分厂、企业债券、海关缉私、贵族游说、殖民船买断与海军战损大修公式
-- (`scripts/v2/shipbuilding/logistics_and_overhaul.lua`)
-- 100% 纯整数确定性 (ZERO floats, ZERO `/`, ZERO `^`, ZERO `pairs`/`next`, ZERO mutable upvalues)。

local M = {}

local function mul_bp_floor_pos(val, bp)
  if val <= 0 or bp <= 0 then
    return 0
  end
  return (val // 10000) * bp + ((val % 10000) * bp) // 10000
end

-- 1. 跨星系货运编队舱位、自由贸易商学说加成与第三方航运运费 (`evaluate_convoy_dispatch`)
function M.evaluate_convoy_dispatch(ctx)
  local cv = DATA.shipbuilding.logistics_and_overhaul.convoys
  local hops = ctx.hops or 1
  if hops < 1 then
    hops = 1
  end
  local is_free_trader = ctx.is_free_trader == true
  local phys_td = ctx.physical_transit_days
  local dist_mly = ctx.distance_mly or (hops * 3000)

  if ctx.has_idle_freighter == true then
    local base_cap = math.max(ctx.freighter_cargo_cap_milli or 0, cv.freighter_min_cargo_cap_milli)
    local eff_cap = base_cap
    if is_free_trader then
      eff_cap = (base_cap * cv.free_trader_cargo_mult_bp) // 10000
    end
    local req_qty = ctx.quantity_milli or 0
    local ship_qty = math.min(req_qty, eff_cap)
    local hop_days = ctx.ship_hop_travel_days or cv.charter_transit_days_per_hop
    local transit_days = phys_td or math.max(cv.min_freighter_transit_days, hops * hop_days)
    if transit_days < 1 then transit_days = 1 end
    return {
      use_own_freighter = true,
      ship_qty_milli = ship_qty,
      transit_days = transit_days,
      freight_fee_milli = 0,
      reserve_days = math.max(2, transit_days * 2),
    }
  end

  local per_hop = math.max(ctx.base_shipping_cost_per_hop_milli or 60, cv.min_shipping_cost_per_hop_milli)
  if is_free_trader then
    per_hop = (per_hop * cv.free_trader_fee_mult_bp) // 10000
  end
  local dist_scale_bp = CTX.clamp((dist_mly * 10000) // 3000, 5000, 120000)
  local unit_fee = math.max(per_hop, (per_hop * dist_scale_bp) // 10000)
  local qty = ctx.quantity_milli or 0
  local raw_fee = CTX.mul_div_round(qty, unit_fee, 1000)
  local freight_fee = math.max(cv.min_charter_freight_fee_milli, raw_fee)
  local transit_days = phys_td or math.max(cv.min_charter_transit_days, hops * cv.charter_transit_days_per_hop)
  if transit_days < 1 then transit_days = 1 end

  return {
    use_own_freighter = false,
    ship_qty_milli = qty,
    transit_days = transit_days,
    freight_fee_milli = freight_fee,
    reserve_days = math.max(2, transit_days * 2),
  }
end

-- 2. 区域矿石精炼分厂月度就地冶炼配方 (`minerals + energy -> alloys`)
function M.compute_refinery_smelting(ctx)
  local br = DATA.shipbuilding.logistics_and_overhaul.branches
  local min_have = ctx.minerals_have_milli or 0
  local ene_have = ctx.energy_have_milli or 0
  local min_step = math.max(1, br.refinery_minerals_per_batch_milli)
  local ene_step = math.max(1, br.refinery_energy_per_batch_milli)

  local by_min = min_have // min_step
  local by_ene = ene_have // ene_step
  local batches = CTX.clamp(math.min(by_min, by_ene), 0, br.refinery_max_batches_per_month)

  return {
    batches = batches,
    minerals_use_milli = batches * min_step,
    energy_use_milli = batches * ene_step,
    alloys_out_milli = batches * br.refinery_alloys_out_per_batch_milli,
  }
end

-- 3. 企业债券月度票息与海关走私热度衰减/稽查罚没 (`evaluate_bond_and_smuggling_month`)
function M.evaluate_bond_and_smuggling_month(ctx)
  local cfg = DATA.shipbuilding.logistics_and_overhaul
  local bd = cfg.bonds
  local sm = cfg.customs_smuggling

  local bonds = ctx.bonds_issued_milli or 0
  local bond_interest_want = 0
  if bonds > 0 then
    bond_interest_want = math.max(bd.min_monthly_coupon_milli, CTX.mul_bp(bonds, bd.monthly_coupon_bp))
  end

  local heat = ctx.smuggling_heat_bp or 0
  local audit_on = ctx.audit_on == true
  local audit_triggered = false
  local fine_want_milli = 0
  local fine_cap_share_bp = sm.audit_fine_max_balance_share_bp
  local next_heat_if_fined = heat
  local next_heat_passive = heat

  if heat > 0 then
    next_heat_passive = math.max(0, heat - sm.passive_monthly_heat_decay_bp)
    if audit_on and heat >= sm.audit_heat_threshold_bp then
      audit_triggered = true
      local div_h = math.max(1, sm.audit_fine_heat_divisor)
      local fine_cr = sm.audit_fine_base_cr + (heat // div_h)
      fine_want_milli = fine_cr * 1000
      next_heat_if_fined = math.max(0, heat - sm.audit_heat_reduction_bp)
    end
  end

  return {
    bond_interest_want_milli = bond_interest_want,
    audit_triggered = audit_triggered,
    fine_want_milli = fine_want_milli,
    fine_cap_share_bp = fine_cap_share_bp,
    next_heat_if_fined_bp = next_heat_if_fined,
    next_heat_passive_bp = next_heat_passive,
  }
end

-- 4. 贵族家族商务游说回报单报价公式 (`evaluate_noble_lobby_deal`)
function M.evaluate_noble_lobby_deal(ctx)
  local lb = DATA.shipbuilding.logistics_and_overhaul.lobbying
  local gift = ctx.gift_milli or 0
  local min_gift = lb.min_gift_cr * 1000
  if gift < min_gift then
    return {
      ok = false,
      min_gift_cr = lb.min_gift_cr,
    }
  end
  local house_bal = math.max(0, ctx.house_balance_milli or 0)
  local want_reward = math.max(lb.min_want_reward_cr * 1000, CTX.mul_bp(gift, lb.reward_gift_mult_bp))
  local capped = math.min(want_reward, mul_bp_floor_pos(house_bal, lb.house_balance_cap_bp))
  local reward = math.max(gift, capped)
  return {
    ok = true,
    reward_milli = reward,
    deal_expiry_days = lb.deal_expiry_days,
  }
end

-- 5. 皇家拓荒署采购现成企业殖民船定价与基建提速 (`evaluate_colony_ship_buyout`)
function M.evaluate_colony_ship_buyout(ctx)
  local cb = DATA.shipbuilding.logistics_and_overhaul.colony_ship_buyout
  local est_cost = ctx.estimated_cost_milli or 0
  local buy_price = math.max(cb.min_buy_price_cr * 1000, CTX.mul_bp(est_cost, cb.cost_markup_bp))
  local speed_bp = ctx.colony_speed_bp or 0
  local months_fast = cb.standard_colony_months
  if speed_bp >= cb.fast_speed_threshold_bp then
    months_fast = cb.fast_colony_months
  end
  local cur_infra = ctx.current_infra_bp or 10000
  local next_infra = math.min(cb.infra_cap_bp, cur_infra + cb.infra_bonus_bp)
  return {
    buy_price_milli = buy_price,
    months_fast = months_fast,
    next_infra_bp = next_infra,
  }
end

-- 6. 海军战损与高磨损子系统入坞大修需求及结算公式 (`compute_naval_overhaul_quote`)
function M.compute_naval_overhaul_quote(ctx)
  local ov = DATA.shipbuilding.logistics_and_overhaul.overhaul
  local cur_hp = ctx.cur_hp_milli or 0
  local max_hp = math.max(1, ctx.max_hp_milli or 1)
  local cmd_size = math.max(1, ctx.command_size or 1)

  local dmg_ratio_bp = ov.full_hp_dmg_ratio_bp
  if cur_hp < max_hp then
    local missing = math.max(1, max_hp - cur_hp)
    dmg_ratio_bp = CTX.clamp((missing * 10000) // max_hp, ov.min_dmg_ratio_bp, ov.max_dmg_ratio_bp)
  end

  local orig_alloys_milli = math.max(
    ov.min_alloys_cr * 1000,
    CTX.mul_bp(cmd_size * ov.alloys_per_cmd_size_cr * 1000, dmg_ratio_bp)
  )
  local orig_armor_milli = math.max(
    ov.min_armor_cr * 1000,
    CTX.mul_bp(cmd_size * ov.armor_per_cmd_size_cr * 1000, dmg_ratio_bp)
  )

  local berth_labor_fee = cmd_size * ov.berth_labor_fee_per_cmd_size_cr * 1000
  local replaced_units = ctx.replaced_units or 0
  local onboard_used = ctx.onboard_parts_used or 0
  local net_units = math.max(0, replaced_units - onboard_used)

  local part_surcharge_base = replaced_units * ov.part_replacement_surcharge_per_unit_cr * 1000
  local part_surcharge_net = net_units * ov.part_replacement_surcharge_per_unit_cr * 1000

  local base_mat_val = math.max(ctx.baseline_ref_val_milli or 0, ctx.baseline_est_mat_cost_milli or 0)
  local baseline_service_fee = CTX.mul_bp(base_mat_val, ov.material_service_markup_bp)
    + berth_labor_fee
    + part_surcharge_base

  local rem_mat_val = math.max(ctx.rem_ref_val_milli or 0, ctx.rem_est_mat_cost_milli or 0)
  local service_fee = CTX.mul_bp(rem_mat_val, ov.material_service_markup_bp)
    + berth_labor_fee
    + part_surcharge_net

  local bom_credit_saved = math.max(0, baseline_service_fee - service_fee)
  local dockworker_wage = CTX.mul_bp(berth_labor_fee, ov.dockworker_wage_share_of_berth_fee_bp)

  return {
    dmg_ratio_bp = dmg_ratio_bp,
    orig_alloys_need_milli = orig_alloys_milli,
    orig_armor_need_milli = orig_armor_milli,
    berth_labor_fee_milli = berth_labor_fee,
    baseline_service_fee_milli = baseline_service_fee,
    service_fee_milli = service_fee,
    bom_credit_saved_milli = bom_credit_saved,
    dockworker_wage_milli = dockworker_wage,
  }
end

return M
