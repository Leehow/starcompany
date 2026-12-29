-- StarCompany V2 凡尔赛首都核心-边缘契约：多期整数折现自利博弈、认购条款与月度买办返点脚本 (`scripts/v2/society/compact.lua`)
-- 纯整数确定性 Lua 5.4（禁浮点、`pairs`、`OP_SETUPVAL`）。全部参数源自 `DATA.society.compact_and_ascension.compact_rules`。

local M = {}

local function present_value_annuity(monthly_milli, horizon, monthly_disc_bp)
  local acc = 0
  local factor_bp = 10000
  for _ = 1, horizon do
    factor_bp = (factor_bp * monthly_disc_bp) // 10000
    acc = acc + ((monthly_milli * factor_bp) // 10000)
  end
  return acc
end

-- 评估单个权力者（世袭贵族或流官总督）的 V_refuse / V_comply / V_defect
function M.evaluate_party_npv(ctx)
  local is_governor = ctx.is_governor == true
  local cfg = DATA.society.compact_and_ascension.compact_rules
  local horizon = is_governor and (cfg.governor_npv_horizon_months or 18) or (cfg.noble_npv_horizon_months or 36)
  if ctx.remaining_term_months and ctx.remaining_term_months > 0 then
    horizon = math.min(horizon, ctx.remaining_term_months)
  end
  local disc_bp = is_governor and (cfg.governor_discount_rate_monthly_bp or 9850) or (cfg.noble_discount_rate_monthly_bp or 9920)

  local purchase_price_milli = ctx.purchase_price_milli or 0
  local monthly_div_milli = ctx.expected_monthly_div_milli or 0
  local monthly_wage_saving_milli = ctx.expected_wage_saving_milli or 0
  local monthly_rebate_milli = ctx.expected_governor_rebate_milli or 0
  local monthly_sweetener_milli = ctx.monthly_sweetener_milli or 0
  local sweet_months = math.min(horizon, cfg.sweetener_installment_months or 12)
  local monthly_lost_local_milli = ctx.lost_local_hitech_profit_milli or 0
  local blockade_risk_bp = CTX.clamp(ctx.blockade_risk_bp or (cfg.default_blockade_risk_bp or 500), 0, 9000)
  local detect_prob_bp = CTX.clamp(ctx.detect_prob_bp or (cfg.defection_audit_detect_base_bp or 2400), 0, 10000)

  local net_comply_monthly = ((monthly_div_milli * (10000 - blockade_risk_bp)) // 10000)
    + monthly_wage_saving_milli
    + monthly_rebate_milli
    - monthly_lost_local_milli

  local pv_comply = -purchase_price_milli
    + present_value_annuity(net_comply_monthly, horizon, disc_bp)
    + present_value_annuity(monthly_sweetener_milli, sweet_months, disc_bp)

  local pv_refuse = 0
  local defect_gain_monthly = monthly_lost_local_milli + (monthly_div_milli // 2)
  local forfeiture_loss = purchase_price_milli + present_value_annuity(monthly_div_milli, horizon, disc_bp)
  local pv_defect = present_value_annuity(defect_gain_monthly, horizon, disc_bp)
    - ((forfeiture_loss * detect_prob_bp) // 10000)

  local decision = "refuse"
  if pv_comply >= pv_refuse and pv_comply >= pv_defect then
    decision = "comply"
  elseif pv_defect > pv_comply and pv_defect > pv_refuse and (ctx.already_signed == true) then
    decision = "defect"
  end

  return {
    v_refuse_milli = pv_refuse,
    v_comply_milli = pv_comply,
    v_defect_milli = pv_defect,
    decision = decision,
    horizon_months = horizon,
  }
end

-- 统一计算单份邀约的股权认购价、预期分红/节约/返点与自利博弈结论
function M.evaluate_offer_invite(ctx)
  local cfg = DATA.society.compact_and_ascension.compact_rules
  local inst_months = math.max(1, cfg.sweetener_installment_months or 12)
  local max_sweet = math.max(0, cfg.max_sweetener_cr or 2000)
  local price_div = math.max(1, cfg.equity_purchase_price_bp_divisor or 20)
  local price_min_cr = math.max(0, cfg.equity_purchase_price_min_cr or 5)
  local min_res = cfg.min_claim_residual_bp or 100
  local max_res = cfg.max_claim_residual_bp or 3000

  local eff_priority = math.min(math.max(0, ctx.priority_cap_bp or 0), math.max(0, ctx.capped_pref_bp or 0))
  local residual_bp = CTX.clamp(ctx.residual_bp or 0, min_res, max_res)
  local firm_profit_milli = math.max((cfg.default_firm_profit_floor_cr or 40) * 1000, ctx.firm_profit_milli or 0)
  local expected_div_milli = (firm_profit_milli * eff_priority) // 10000

  local eligible_sweet_cr = 0
  if ctx.had_prior_sweetener ~= true then
    eligible_sweet_cr = CTX.clamp(ctx.sweetener_cr or 0, 0, max_sweet)
  end
  local monthly_sweet_milli = (eligible_sweet_cr * 1000) // inst_months
  local purchase_price_milli = math.max(price_min_cr, residual_bp // price_div) * 1000

  local wage_saving = (ctx.periphery_labor_attachment == true)
    and (cfg.labor_attachment_wage_saving_milli or 18000)
    or (cfg.normal_compact_wage_saving_milli or 4000)
  local is_gov = ctx.is_governor == true
  local rebate_exp = is_gov and ((ctx.clamped_rebate_bp or 0) * (cfg.governor_rebate_expected_scale_mult or 12)) or 0
  local lost_local = cfg.lost_local_hitech_profit_milli or 10000

  local npv = M.evaluate_party_npv({
    is_governor = is_gov,
    remaining_term_months = ctx.remaining_term_months or 0,
    purchase_price_milli = purchase_price_milli,
    expected_monthly_div_milli = expected_div_milli,
    expected_wage_saving_milli = wage_saving,
    expected_governor_rebate_milli = rebate_exp,
    monthly_sweetener_milli = monthly_sweet_milli,
    lost_local_hitech_profit_milli = lost_local,
    blockade_risk_bp = ctx.blockade_risk_bp or (cfg.default_blockade_risk_bp or 500),
    already_signed = false,
  })

  npv.eff_priority_bp = eff_priority
  npv.residual_bp = residual_bp
  npv.purchase_price_milli = purchase_price_milli
  npv.monthly_sweetener_milli = monthly_sweet_milli
  npv.sweetener_months = (monthly_sweet_milli > 0) and inst_months or 0
  npv.sign_loyalty_bonus_bp = cfg.sign_loyalty_bonus_bp or 500
  return npv
end

-- 批量计算当月有效总督原料上供买办返点金额
function M.evaluate_monthly_governor_rebates(ctx)
  local cfg = DATA.society.compact_and_ascension.compact_rules
  local reb_div = math.max(1, cfg.governor_rebate_monthly_divisor or 80)
  local cap_div = math.max(1, cfg.governor_rebate_treasury_cap_div or 20)
  local items = ctx.items or {}
  local payouts = {}
  for i = 1, #items do
    local it = items[i]
    local base_cr = math.max(1, (it.governor_rebate_bp or 0) // reb_div)
    local raw_milli = base_cr * 1000
    local treas_cap = math.max(0, (it.polity_balance_milli or 0) // cap_div)
    payouts[i] = {
      polity_id = it.polity_id,
      planet_id = it.planet_id,
      gov_id = it.gov_id,
      pay_milli = math.min(raw_milli, treas_cap),
    }
  end
  return { payouts = payouts }
end

return M
