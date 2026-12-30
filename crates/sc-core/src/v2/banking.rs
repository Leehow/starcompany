//! Finite national credit. Only ledger cash is spendable. Claims are never cash.
use super::types::*;
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Loan {
    principal: Milli,
    #[serde(default)]
    paid_interest: Milli,
    start: u64,
    due: u64,
    bp: i64,
}
// An overdue claim stays off the performing loan book. Only outstanding
// principal accrues simple interest, including after a partial recovery.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Delinquency {
    principal: Milli,
    since: u64,
    bp: i64,
    paid_since: Milli,
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Bank {
    #[serde(with = "crate::v2::types::map_as_vec")]
    deposits: BTreeMap<AccountId, Milli>,
    #[serde(with = "crate::v2::types::map_as_vec")]
    loans: BTreeMap<AccountId, Loan>,
    #[serde(with = "crate::v2::types::map_as_vec")]
    arrears: BTreeMap<AccountId, Milli>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    delinquency: BTreeMap<AccountId, Delinquency>,
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    recovered: BTreeMap<AccountId, Milli>,
    #[serde(default)]
    firm_totals: FirmStats,
    #[serde(default)]
    defense_credit_drawn: Milli,
    #[serde(default)]
    defense_credit_draws: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankView {
    pub available: Milli,
    pub annual_bp: i64,
    pub principal: Milli,
    #[serde(default)]
    pub paid_interest: Milli,
    #[serde(default)]
    pub overdue: Milli,
    #[serde(default)]
    pub overdue_interest: Milli,
    #[serde(default)]
    pub recovered: Milli,
    pub payoff: Milli,
    pub due_day: Option<u64>,
    pub deposit: Milli,
    pub equity: Milli,
    pub reserve: Milli,
}

#[inline]
fn fmt_milli_3dp(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    format!("{sign}{}.{:03}", abs / 1_000, abs % 1_000)
}

#[derive(Clone, Copy)]
struct BankingDailyCfg {
    interest_year_bp_divisor: i64,
    coupon_interval_days: u64,
    household_spend_reserve_num: i64,
    household_spend_reserve_den: i64,
    household_min_reserve_milli: i64,
    reserve_ratio_den: i64,
    max_leverage_bp: i64,
    sovereign_equity_limit_mult: i64,
    corp_equity_limit_mult: i64,
    stress_limit_bp: i64,
    sovereign_base_annual_bp: i64,
    corp_base_annual_bp: i64,
    stress_surcharge_bp: i64,
    firm_loan_months: u64,
    max_borrow_days: u32,
    withdraw_reserve_release_bp: i64,
}

impl BankingDailyCfg {
    fn from_bundle(
        d: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let get = |lut_ptr: &str, data_ptr: &str, fb: i64| -> i64 {
            if let Some(v) = luts
                .and_then(|l| l.rule_at(lut_ptr))
                .and_then(serde_json::Value::as_i64)
            {
                return v;
            }
            d.i64_at(data_ptr, fb)
        };
        Self {
            interest_year_bp_divisor: get(
                "/banking_daily/interest_year_bp_divisor",
                "/economy/finance_contracts_supply/banking/interest_year_bp_divisor",
                3_600_000,
            )
            .max(1),
            coupon_interval_days: get(
                "/banking_daily/coupon_interval_days",
                "/economy/finance_contracts_supply/banking/coupon_interval_days",
                30,
            )
            .max(1) as u64,
            household_spend_reserve_num: get(
                "/banking_daily/household_spend_reserve_num",
                "/economy/finance_contracts_supply/banking/household_spend_reserve_num",
                25,
            ),
            household_spend_reserve_den: get(
                "/banking_daily/household_spend_reserve_den",
                "/economy/finance_contracts_supply/banking/household_spend_reserve_den",
                10,
            )
            .max(1),
            household_min_reserve_milli: get(
                "/banking_daily/household_min_reserve_milli",
                "/economy/finance_contracts_supply/banking/household_min_reserve_milli",
                2_500_000,
            ),
            reserve_ratio_den: get(
                "/banking_daily/reserve_ratio_den",
                "/economy/finance_contracts_supply/banking/reserve_ratio_den",
                5,
            )
            .max(1),
            max_leverage_bp: get(
                "/banking_daily/max_leverage_bp",
                "/economy/finance_contracts_supply/banking/max_leverage_bp",
                30_000,
            ),
            sovereign_equity_limit_mult: get(
                "/banking_daily/sovereign_equity_limit_mult",
                "/economy/finance_contracts_supply/banking/sovereign_equity_limit_mult",
                2,
            )
            .max(1),
            corp_equity_limit_mult: get(
                "/banking_daily/corp_equity_limit_mult",
                "/economy/finance_contracts_supply/banking/corp_equity_limit_mult",
                1,
            )
            .max(1),
            stress_limit_bp: get(
                "/banking_daily/stress_limit_bp",
                "/economy/finance_contracts_supply/banking/stress_limit_bp",
                5_000,
            ),
            sovereign_base_annual_bp: get(
                "/banking_daily/sovereign_base_annual_bp",
                "/economy/finance_contracts_supply/banking/sovereign_base_annual_bp",
                400,
            ),
            corp_base_annual_bp: get(
                "/banking_daily/corp_base_annual_bp",
                "/economy/finance_contracts_supply/banking/corp_base_annual_bp",
                800,
            ),
            stress_surcharge_bp: get(
                "/banking_daily/stress_surcharge_bp",
                "/economy/finance_contracts_supply/banking/stress_surcharge_bp",
                400,
            ),
            firm_loan_months: get(
                "/banking_daily/firm_loan_months",
                "/economy/finance_contracts_supply/banking/firm_loan_months",
                12,
            )
            .max(1) as u64,
            max_borrow_days: get(
                "/banking_daily/max_borrow_days",
                "/economy/finance_contracts_supply/banking/max_borrow_days",
                1_080,
            )
            .max(1) as u32,
            withdraw_reserve_release_bp: get(
                "/banking_daily/withdraw_reserve_release_bp",
                "/economy/finance_contracts_supply/banking/withdraw_reserve_release_bp",
                2_000,
            ),
        }
    }

    #[inline]
    fn from_world(w: &WorldV2) -> Self {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<BankingDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }
}

#[inline]
fn interest_with_divisor(p: Milli, bp: i64, days: u64, divisor: i64) -> Milli {
    let div = i128::from(divisor.max(1));
    Milli(((i128::from(p.raw()) * i128::from(bp) * i128::from(days) + (div - 1)) / div) as i64)
}

pub fn interest_with_luts(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    p: Milli,
    bp: i64,
    days: u64,
) -> Milli {
    let divisor = luts
        .rule_i64("/banking_daily/interest_year_bp_divisor", 3_600_000)
        .max(1);
    interest_with_divisor(p, bp, days, divisor)
}

pub fn interest(p: Milli, bp: i64, days: u64) -> Milli {
    let luts = crate::v2::policy_host::official_base_luts();
    interest_with_luts(&luts, p, bp, days)
}
pub fn surplus(w: &WorldV2, id: &str) -> Milli {
    liquid_margin(w, id).max(Milli::ZERO)
}
fn liquid_margin(w: &WorldV2, id: &str) -> Milli {
    let cfg = BankingDailyCfg::from_world(w);
    let spend: i64 = w
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(id) && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.dev.economy.city_consumption_spend.raw())
        .sum();
    let reserve_milli = ((spend * cfg.household_spend_reserve_num)
        / cfg.household_spend_reserve_den)
        .max(cfg.household_min_reserve_milli);
    w.ledger.balance(&AccountId::Households(id.into())) - Milli(reserve_milli)
}
pub fn init(w: &mut WorldV2, id: &str) -> Result<(), CoreError> {
    if w.ledger.banks.contains_key(id) {
        return Ok(());
    }
    let pol = AccountId::Polity(id.into());
    let bank = AccountId::Bank(id.into());
    let hh = AccountId::Households(id.into());
    let pol_bal = w.ledger.balance(&pol);
    let surp = surplus(w, id);
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_bank_genesis_and_rebalance",
        &serde_json::json!({
            "polity_cash_milli": pol_bal.raw(),
            "surplus_milli": surp.raw(),
        }),
    )?;
    let capital = Milli(lua_out["genesis_capital_milli"].as_i64().unwrap_or(0));
    let deposit = Milli(lua_out["genesis_deposit_milli"].as_i64().unwrap_or(0));
    if capital.raw() > 0 {
        w.ledger
            .transfer(pol, bank.clone(), capital, "国家银行实缴资本", None)?;
    }
    if deposit.raw() > 0 {
        w.ledger
            .transfer(hh.clone(), bank, deposit, "居民储蓄存入", None)?;
    }
    let mut b = Bank::default();
    b.deposits.insert(hh, deposit);
    w.ledger.banks.insert(id.into(), b);
    Ok(())
}
fn identity(w: &WorldV2, s: &Seat) -> Option<(String, AccountId)> {
    match s {
        Seat::Lord { polity_id: id } => Some((id.clone(), AccountId::Polity(id.clone()))),
        Seat::Corp { corp_id: id } => Some((
            w.corps.get(id)?.host_polity_id.clone(),
            AccountId::Corp(id.clone()),
        )),
        _ => None,
    }
}
fn due_with_div(l: &Loan, day: u64, divisor: i64) -> Milli {
    l.principal - l.paid_interest
        + interest_with_divisor(
            l.principal,
            l.bp,
            day.min(l.due).saturating_sub(l.start),
            divisor,
        )
}
fn extra_with_div(b: &Bank, a: &AccountId, day: u64, divisor: i64) -> Milli {
    b.delinquency.get(a).map_or(Milli::ZERO, |d| {
        interest_with_divisor(d.principal, d.bp, day.saturating_sub(d.since), divisor)
            - d.paid_since
    })
}

pub fn guard_bond(w: &WorldV2, a: &AccountId) -> Result<(), CoreError> {
    if w.ledger.banks.values().any(|b| b.arrears.contains_key(a)) {
        return Err(CoreError::InvalidAction(
            "银行逾期债务尚未清偿，不能增发债券".into(),
        ));
    }
    Ok(())
}

pub fn view(w: &WorldV2, s: &Seat) -> Option<BankView> {
    let cfg = BankingDailyCfg::from_world(w);
    let (id, a) = identity(w, s)?;
    let b = w.ledger.banks.get(&id)?;
    let cash = w.ledger.balance(&AccountId::Bank(id.clone()));
    let deposits = b.deposits.values().map(|x| x.raw()).sum::<i64>();
    let reserve = Milli((deposits + cfg.reserve_ratio_den - 1) / cfg.reserve_ratio_den);
    let outstanding = Milli(b.loans.values().map(|l| l.principal.raw()).sum());
    let equity = cash + outstanding - Milli(deposits);
    let l = b.loans.get(&a);
    let day = w.clock.day;
    let p = w.polities.get(&id)?;
    let sovereign = AccountId::Polity(id.clone());
    let stress = a == sovereign
        && (b.arrears.contains_key(&sovereign)
            || p.war_bonds_issued > w.ledger.balance(&sovereign) + p.last_monthly_tax_revenue);
    let limit = Milli(equity.raw().saturating_mul(if a == sovereign {
        cfg.sovereign_equity_limit_mult
    } else {
        cfg.corp_equity_limit_mult
    }));
    let available = if l.is_some() || b.arrears.contains_key(&a) {
        Milli::ZERO
    } else {
        (cash - reserve)
            .min(equity.mul_bp_floor(cfg.max_leverage_bp) - outstanding)
            .min(if stress {
                limit.mul_bp_floor(cfg.stress_limit_bp)
            } else {
                limit
            })
            .max(Milli::ZERO)
    };
    let overdue_interest = extra_with_div(b, &a, day, cfg.interest_year_bp_divisor);
    let overdue = b.arrears.get(&a).copied().unwrap_or_default() + overdue_interest;
    Some(BankView {
        available,
        annual_bp: l.map_or_else(
            || {
                (if a == sovereign {
                    cfg.sovereign_base_annual_bp
                } else {
                    cfg.corp_base_annual_bp
                }) + if stress {
                    cfg.stress_surcharge_bp
                } else {
                    0
                }
            },
            |loan| loan.bp,
        ),
        principal: l.map_or(Milli::ZERO, |x| x.principal),
        paid_interest: l.map_or(Milli::ZERO, |l| l.paid_interest),
        overdue,
        overdue_interest,
        recovered: b.recovered.get(&a).copied().unwrap_or_default(),
        payoff: l.map_or(overdue, |x| {
            due_with_div(x, day, cfg.interest_year_bp_divisor)
        }),
        due_day: l.map(|x| x.due),
        deposit: b.deposits.get(&a).copied().unwrap_or_default(),
        equity,
        reserve,
    })
}

pub fn defense_credit_stats(w: &WorldV2, id: &str) -> (Milli, u64) {
    w.ledger
        .banks
        .get(id)
        .map_or((Milli::ZERO, 0), |b| {
            (b.defense_credit_drawn, b.defense_credit_draws)
        })
}

fn defense_credit_eval(w: &WorldV2, id: &str) -> (Milli, String, u64) {
    let default_days = w.data()
        .i64_at(
            "/economy/finance_contracts_supply/banking/defense_loan_days",
            360,
        )
        .max(1) as u64;
    let Some(p) = w.polities.get(id) else {
        return (Milli::ZERO, "未知政权".into(), default_days);
    };
    if p.defeated {
        return (Milli::ZERO, "政权已覆灭".into(), default_days);
    }
    if !super::policy::defense_credit(w, id) {
        return (Milli::ZERO, "未启用卫国授信政策".into(), default_days);
    }
    let at_war = p
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    if !at_war {
        return (Milli::ZERO, "当前未处于战争状态".into(), default_days);
    }
    if !super::policy::homeland_threatened(w, id) {
        return (
            Milli::ZERO,
            "本土未遇袭或被占（仅卫国防御开放）".into(),
            default_days,
        );
    }
    let mandate_bp = super::policy::mandate_bp(w, id).clamp(0, 10_000);
    if mandate_bp == 0 {
        return (
            Milli::ZERO,
            "战争支持度低于 30%（授权不足）".into(),
            default_days,
        );
    }
    let Some(credit) = view(
        w,
        &Seat::Lord {
            polity_id: id.into(),
        },
    ) else {
        return (Milli::ZERO, "国家银行尚未设立".into(), default_days);
    };
    if credit.available <= Milli::ZERO {
        return (
            Milli::ZERO,
            "银行可贷流动性不足或存在未结清主权贷款/逾期".into(),
            default_days,
        );
    }
    if credit.deposit > Milli::ZERO {
        return (
            Milli::ZERO,
            "国库在银行尚有存款，须先动用自有存款".into(),
            default_days,
        );
    }
    if super::mobilization::overdue_bonds(w, id) > Milli::ZERO {
        return (
            Milli::ZERO,
            "存在战争债券逾期，暂停新增卫国授信".into(),
            default_days,
        );
    }
    let recurring = super::public_finance::recurring_expense(w, p);
    let support_scale_bp = super::policy::support_bp(w, id).clamp(0, 10_000);
    let (limit, loan_days) = if crate::v2::policy_host::is_in_daily_sim_phase() {
        let d = w.data();
        let luts = w.try_luts();
        let rule_bk = |field: &str, fb: i64| -> i64 {
            luts.and_then(|l| l.rule_at(&format!("/contracts_daily/defense_credit/{field}")))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    d.i64_at(
                        &format!("/economy/finance_contracts_supply/banking/{field}"),
                        fb,
                    )
                })
        };
        let haircut_bp = rule_bk("defense_revenue_haircut_bp", 7_500);
        let fiscal_months_bp = rule_bk("defense_fiscal_months_bp", 60_000);
        let equity_cap_bp = rule_bk("defense_equity_cap_bp", 5_000);
        let loan_days = rule_bk("defense_loan_days", default_days as i64).max(1) as u64;

        let mul_bp_trunc = |raw: i64, bp: i64| -> i64 {
            (((raw as i128) * (bp as i128)) / 10_000)
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64
        };
        let net =
            mul_bp_trunc(p.last_monthly_tax_revenue.raw(), haircut_bp) - recurring.raw().max(0);
        let fiscal = mul_bp_trunc(net.max(0), fiscal_months_bp) - p.war_bonds_issued.raw();
        let half_eq = mul_bp_trunc(credit.equity.raw(), equity_cap_bp);
        let mandate = mul_bp_trunc(half_eq, support_scale_bp);
        let limit = Milli(0.max(credit.available.raw().min(fiscal.min(mandate))));
        (limit, loan_days)
    } else {
        let Ok(lua_out) = crate::v2::policy_host::eval_world_lua_policy(
            w,
            "economy/finance_and_contracts.lua",
            "evaluate_defense_credit",
            &serde_json::json!({
                "last_monthly_tax_milli": p.last_monthly_tax_revenue.raw(),
                "recurring_expense_milli": recurring.raw(),
                "war_bonds_issued_milli": p.war_bonds_issued.raw(),
                "support_scale_bp": support_scale_bp,
                "equity_milli": credit.equity.raw(),
                "available_milli": credit.available.raw(),
            }),
        ) else {
            return (Milli::ZERO, "卫国授信评估异常".into(), default_days);
        };
        let limit = Milli(lua_out["limit_milli"].as_i64().unwrap_or(0)).max(Milli::ZERO);
        let loan_days = lua_out["loan_days"]
            .as_i64()
            .unwrap_or(default_days as i64)
            .max(1) as u64;
        (limit, loan_days)
    };
    if limit <= Milli::ZERO {
        (
            Milli::ZERO,
            "保守财政偿债空间不足（已扣减战争债券与经常性支出）".into(),
            loan_days,
        )
    } else {
        (
            limit,
            "可用（本土遇袭/被占，支持度、银行流动性与偿债能力核验通过）".into(),
            loan_days,
        )
    }
}

/// Evaluate defensive procurement credit limit alongside its explicit eligibility reason.
/// Strictly requires active war AND genuine homeland attack/occupation/blockade.
pub fn defense_credit_status(w: &WorldV2, id: &str) -> (Milli, String) {
    let (limit, reason, _) = defense_credit_eval(w, id);
    (limit, reason)
}

/// One non-revolving advance, due after twelve 30-day months. No separate
/// spending balance: only a validated military tender can draw the shortfall.
pub fn defense_limit(w: &WorldV2, id: &str) -> Milli {
    defense_credit_status(w, id).0
}

pub(super) fn pay_defense_order(
    w: &mut WorldV2,
    id: &str,
    contract: &str,
    seller: AccountId,
    total: Milli,
) -> Result<(), CoreError> {
    use super::ledger::Posting;
    let treasury = AccountId::Polity(id.into());
    let gap = total - w.ledger.balance(&treasury);
    let (limit, _, loan_days) = defense_credit_eval(w, id);
    if gap <= Milli::ZERO || gap > limit {
        return Err(CoreError::InvalidAction(
            "国库与可用卫国无息额度不足，未付款".into(),
        ));
    }
    let start = w.clock.day;
    let due = start
        .checked_add(loan_days)
        .ok_or_else(|| CoreError::InvalidAction("贷款期限越界".into()))?;
    let bank = AccountId::Bank(id.into());
    w.ledger.commit_batch(vec![
        Posting {
            from: bank,
            to: treasury.clone(),
            amount: gap,
            reason: format!("卫国无息垫款 {contract}"),
            external_kind: None,
        },
        Posting {
            from: treasury.clone(),
            to: seller,
            amount: total,
            reason: format!("军购 {contract} 成交全款"),
            external_kind: None,
        },
    ])?;
    // The positive limit guarantees an existing bank with no sovereign loan.
    let bank_book = w.ledger.banks.get_mut(id).unwrap();
    bank_book.loans.insert(
        treasury,
        Loan {
            principal: gap,
            paid_interest: Milli::ZERO,
            bp: 0,
            start,
            due,
        },
    );
    bank_book.defense_credit_drawn += gap;
    bank_book.defense_credit_draws += 1;
    Ok(())
}

/// Cumulative cash flows, plus the current (performing + overdue) principal
/// and outstanding arrears including simple interest. All amounts are in Milli.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FirmStats {
    pub issued: Milli,
    pub repaid: Milli,
    pub interest_paid: Milli,
    pub principal: Milli,
    pub overdue: Milli,
    pub loan_count: u64,
    pub defaults: u64,
}

pub fn firm_stats(w: &WorldV2, id: &str) -> FirmStats {
    let cfg = BankingDailyCfg::from_world(w);
    let Some(b) = w.ledger.banks.get(id) else {
        return FirmStats::default();
    };
    let mut totals = b.firm_totals.clone();
    for (a, l) in &b.loans {
        if matches!(a, AccountId::DomesticFirm(_)) {
            totals.principal += l.principal;
        }
    }
    for (a, debt) in &b.arrears {
        if matches!(a, AccountId::DomesticFirm(_)) {
            totals.overdue +=
                *debt + extra_with_div(b, a, w.clock.day, cfg.interest_year_bp_divisor);
            totals.principal += b.delinquency.get(a).map_or(Milli::ZERO, |d| d.principal);
        }
    }
    totals
}

pub fn firm_debt(w: &WorldV2, fid: &str) -> Milli {
    let cfg = BankingDailyCfg::from_world(w);
    let a = AccountId::DomesticFirm(fid.into());
    w.ledger.banks.values().fold(Milli::ZERO, |total, b| {
        total
            + b.loans.get(&a).map_or(Milli::ZERO, |l| {
                due_with_div(l, w.clock.day, cfg.interest_year_bp_divisor)
            })
            + b.arrears.get(&a).copied().unwrap_or_default()
            + extra_with_div(b, &a, w.clock.day, cfg.interest_year_bp_divisor)
    })
}

fn firm<'a>(w: &'a WorldV2, fid: &str) -> Option<&'a DomesticFirm> {
    w.galaxy
        .planets
        .values()
        .flat_map(|pl| pl.dev.firms.values())
        .find(|f| f.id == fid)
}
fn sync_firm_cash(w: &mut WorldV2, a: &AccountId) {
    let AccountId::DomesticFirm(fid) = a else {
        return;
    };
    if let Some(f) = w
        .galaxy
        .planets
        .values_mut()
        .flat_map(|pl| pl.dev.firms.values_mut())
        .find(|f| f.id == *fid)
    {
        f.cash = w.ledger.balance(a);
    }
}
fn working_cash(w: &WorldV2, fid: &str) -> Milli {
    firm(w, fid).map_or(Milli::ZERO, |f| {
        (f.last_input_cost + f.last_wage_cost).max(Milli::ZERO)
    })
}

fn firm_offer(w: &WorldV2, id: &str, fid: &str, expected: Milli) -> Option<(Milli, i64, u64)> {
    if expected <= Milli::ZERO || firm_debt(w, fid) > Milli::ZERO {
        return None;
    }
    let f = w
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.owner_polity.as_deref() == Some(id) && pl.stage == ColonizationStage::Operational
        })
        .flat_map(|pl| pl.dev.firms.values())
        .find(|f| f.id == fid)?;
    if f.suspended
        || f.distress_months > 0
        || f.capital_stock <= Milli::ZERO
        || f.last_revenue <= Milli::ZERO
    {
        return None;
    }
    let b = w.ledger.banks.get(id)?;
    let cash = w.ledger.balance(&AccountId::Bank(id.to_owned()));
    let deposits = Milli(b.deposits.values().map(|x| x.raw()).sum());
    let active = Milli(b.loans.values().map(|l| l.principal.raw()).sum());
    let fx = crate::v2::society::effects::polity_structural_effects(w, id);
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_firm_credit_offer",
        &serde_json::json!({
            "expected_milli": expected.raw(),
            "last_revenue_milli": f.last_revenue.raw(),
            "last_net_profit_milli": f.last_net_profit.raw(),
            "capital_stock_milli": f.capital_stock.raw(),
            "bank_cash_milli": cash.raw(),
            "deposits_milli": deposits.raw(),
            "active_loans_milli": active.raw(),
            "corp_gov_kpi_bp": fx.corp_gov_kpi_bp,
            "stranger_trust_bp": fx.theta_bp[2],
            "has_property_registry": fx.has_property_registry,
            "has_corp_cross_audit": fx.has_corp_cross_audit,
        }),
    )
    .ok()?;
    if lua_out["eligible"].as_bool() != Some(true) {
        return None;
    }
    let available = Milli(lua_out["available_milli"].as_i64().unwrap_or(0)).max(Milli::ZERO);
    let rate = lua_out["rate_bp"].as_i64().unwrap_or(800);
    let months = lua_out["loan_months"].as_i64().unwrap_or(12).max(1) as u64;
    Some((available, rate, months))
}
pub fn firm_credit(w: &WorldV2, id: &str, fid: &str, expected_recurring_income: Milli) -> Milli {
    firm_offer(w, id, fid, expected_recurring_income).map_or(Milli::ZERO, |q| q.0)
}
/// Only a real transfer creates a loan. Applicants share the same capital,
/// deposits, reserve and leverage ceiling as sovereign and shipyard borrowers.
pub fn lend_firm(
    w: &mut WorldV2,
    id: &str,
    fid: &str,
    requested: Milli,
    expected_recurring_income: Milli,
) -> Result<Milli, CoreError> {
    let Some((limit, bp, loan_months)) = firm_offer(w, id, fid, expected_recurring_income) else {
        return Ok(Milli::ZERO);
    };
    let amount = requested.min(limit);
    if amount <= Milli::ZERO {
        return Ok(Milli::ZERO);
    }
    let a = AccountId::DomesticFirm(fid.to_owned());
    w.ledger.transfer(
        AccountId::Bank(id.to_owned()),
        a.clone(),
        amount,
        "供应商扩产贷款",
        None,
    )?;
    let b = w.ledger.banks.get_mut(id).unwrap();
    b.loans.insert(
        a.clone(),
        Loan {
            principal: amount,
            paid_interest: Milli::ZERO,
            start: w.clock.day,
            due: w.clock.day + loan_months * DAYS_PER_MONTH_V2,
            bp,
        },
    );
    b.firm_totals.issued += amount;
    b.firm_totals.loan_count += 1;
    sync_firm_cash(w, &a);
    Ok(amount)
}

/// Reverse the undrawn part of an equipment purchase on origination day.
/// An instalment also resets 'start', so check the full remaining term too.
/// This is a cancellation, not principal repayment or another loan.
pub fn return_unused_firm_credit(
    w: &mut WorldV2,
    id: &str,
    fid: &str,
    unused: Milli,
) -> Result<(), CoreError> {
    if unused == Milli::ZERO {
        return Ok(());
    }
    let cfg = BankingDailyCfg::from_world(w);
    let a = AccountId::DomesticFirm(fid.to_owned());
    let invalid = || CoreError::InvalidAction("只能退回当日发放且尚未使用的企业贷款".into());
    let b = w.ledger.banks.get(id).ok_or_else(invalid)?;
    let loan = b.loans.get(&a).ok_or_else(invalid)?;
    if unused < Milli::ZERO
        || unused > loan.principal
        || loan.start != w.clock.day
        || loan.due.saturating_sub(w.clock.day) != cfg.firm_loan_months * DAYS_PER_MONTH_V2
        || b.firm_totals.issued < unused
        || b.firm_totals.loan_count == 0
    {
        return Err(invalid());
    }
    let left = loan.principal - unused;
    w.ledger.transfer(
        a.clone(),
        AccountId::Bank(id.to_owned()),
        unused,
        "退回未交付设备对应的扩产授信",
        None,
    )?;
    let b = w.ledger.banks.get_mut(id).unwrap();
    b.firm_totals.issued -= unused;
    if left == Milli::ZERO {
        b.loans.remove(&a);
        b.firm_totals.loan_count -= 1;
    } else {
        b.loans.get_mut(&a).unwrap().principal = left;
    }
    sync_firm_cash(w, &a);
    Ok(())
}

fn service_firm(w: &mut WorldV2, id: &str, a: &AccountId) -> Result<bool, CoreError> {
    let AccountId::DomesticFirm(fid) = a else {
        unreachable!()
    };
    let cfg = BankingDailyCfg::from_world(w);
    let day = w.clock.day;
    let l = &w.ledger.banks[id].loans[a];
    let periods = (l.due.saturating_sub(day)).div_ceil(DAYS_PER_MONTH_V2) as i64 + 1;
    let installment = Milli((l.principal.raw() + periods - 1) / periods);
    let coupon = due_with_div(l, day, cfg.interest_year_bp_divisor) - l.principal;
    let due_now = installment + coupon;
    let paid = due_now.min((w.ledger.balance(a) - working_cash(w, fid)).max(Milli::ZERO));
    let principal_paid = (paid - coupon).max(Milli::ZERO);
    let remaining = l.principal - principal_paid;
    let bp = l.bp;
    w.ledger.transfer(
        a.clone(),
        AccountId::Bank(id.into()),
        paid,
        "供应商贷款月度还本付息",
        None,
    )?;
    let b = w.ledger.banks.get_mut(id).unwrap();
    b.firm_totals.repaid += principal_paid;
    b.firm_totals.interest_paid += paid - principal_paid;
    if paid < due_now {
        // Accelerate the remaining claim and remove it from performing assets.
        // Unpaid interest is carried separately and never capitalized.
        b.loans.remove(a);
        b.arrears
            .insert(a.clone(), remaining + coupon - paid.min(coupon));
        b.delinquency.insert(
            a.clone(),
            Delinquency {
                principal: remaining,
                since: day,
                bp,
                paid_since: Milli::ZERO,
            },
        );
        b.firm_totals.defaults += 1;
    } else if remaining == Milli::ZERO {
        b.loans.remove(a);
    } else {
        let loan = b.loans.get_mut(a).unwrap();
        loan.principal = remaining;
        loan.start = day;
    }
    sync_firm_cash(w, a);
    Ok(paid < due_now)
}

pub fn operate(
    w: &mut WorldV2,
    s: &Seat,
    action: &str,
    m: Milli,
    days: u32,
) -> Result<String, CoreError> {
    let cfg = BankingDailyCfg::from_world(w);
    let err = || CoreError::InvalidAction("银行操作无效、额度不足或期限超限".into());
    let (id, a) = identity(w, s).ok_or_else(err)?;
    let v = view(w, s).ok_or_else(err)?;
    let bank = AccountId::Bank(id.clone());
    let day = w.clock.day;
    let mut b = w.ledger.banks[&id].clone();
    let (from, to, value) = match action {
        "borrow"
            if m.raw() > 0 && m <= v.available && (1..=cfg.max_borrow_days).contains(&days) =>
        {
            b.loans.insert(
                a.clone(),
                Loan {
                    principal: m,
                    bp: v.annual_bp,
                    paid_interest: Milli::ZERO,
                    start: day,
                    due: day + days as u64,
                },
            );
            (bank, a, m)
        }
        "repay" if v.overdue.raw() > 0 => {
            b.arrears.remove(&a);
            b.delinquency.remove(&a);
            *b.recovered.entry(a.clone()).or_default() += v.overdue;
            (a, bank, v.overdue)
        }
        "repay" if v.principal.raw() > 0 => {
            b.loans.remove(&a);
            (a, bank, v.payoff)
        }
        "deposit"
            if v.overdue == Milli::ZERO
                && v.equity.raw() > 0
                && m.raw() > 0
                && m <= w.ledger.balance(&a) =>
        {
            b.deposits.insert(a.clone(), v.deposit + m);
            (a, bank, m)
        }
        "withdraw"
            if m.raw() > 0
                && m <= v.deposit
                && w.ledger.balance(&bank) - m
                    >= v.reserve - m.mul_bp_floor(cfg.withdraw_reserve_release_bp) =>
        {
            b.deposits.insert(a.clone(), v.deposit - m);
            (bank, a, m)
        }
        _ => return Err(err()),
    };
    w.ledger
        .transfer(from, to, value, format!("bank:{action}"), None)?;
    w.ledger.banks.insert(id.clone(), b);
    if action == "repay" && v.overdue.raw() > 0 && v.equity.raw() <= 0 {
        release_claims(w, &id)?;
    }
    Ok(format!("银行 {action} {}", fmt_milli_3dp(value)))
}
fn release_claims(w: &mut WorldV2, id: &str) -> Result<(), CoreError> {
    if insolvent(w, id) {
        resolve(w, id)?;
    } else {
        let bank = AccountId::Bank(id.to_string());
        let claims = w.ledger.banks[id].deposits.clone();
        let total: i64 = claims.values().map(|x| x.raw()).sum();
        if w.ledger.balance(&bank).raw() >= total {
            for (to, m) in claims {
                if m.raw() > 0 {
                    w.ledger
                        .transfer(bank.clone(), to, m, "清偿冻结存款", None)?;
                }
            }
            w.ledger.banks.get_mut(id).unwrap().deposits.clear();
        }
    }
    Ok(())
}

// Recover only spendable money left after tax collection, payroll, social
// spending and the contractual assignments already paid to third parties.
pub fn recover_month(w: &mut WorldV2) -> Result<(), CoreError> {
    let cfg = BankingDailyCfg::from_world(w);
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_bank_genesis_and_rebalance",
        &serde_json::json!({}),
    )?;
    let polity_floor = Milli(
        lua_out["polity_recovery_floor_milli"]
            .as_i64()
            .unwrap_or(1_200_000),
    );
    let day = w.clock.day;
    for id in w.ledger.banks.keys().cloned().collect::<Vec<_>>() {
        let debtors = w.ledger.banks[&id]
            .arrears
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for a in debtors {
            let floor = match &a {
                AccountId::Polity(_) => polity_floor,
                AccountId::Corp(cid) => {
                    let Some(c) = w.corps.get(cid) else { continue };
                    c.wages_payable + c.filings.last().map_or(Milli::ZERO, |f| f.wages_and_opex)
                }
                AccountId::DomesticFirm(fid) => working_cash(w, fid),
                _ => continue,
            };
            let spare = (w.ledger.balance(&a) - floor).max(Milli::ZERO);
            if spare.raw() == 0 {
                continue;
            }
            let was_insolvent = insolvent(w, &id);
            let b = &w.ledger.banks[&id];
            let late_interest = extra_with_div(b, &a, day, cfg.interest_year_bp_divisor);
            let total = b.arrears[&a] + late_interest;
            let paid = total.min(spare);
            w.ledger.transfer(
                a.clone(),
                AccountId::Bank(id.clone()),
                paid,
                "月末可用余款清偿银行逾期债务",
                None,
            )?;
            let b = w.ledger.banks.get_mut(&id).unwrap();
            *b.recovered.entry(a.clone()).or_default() += paid;
            if matches!(&a, AccountId::DomesticFirm(_)) {
                let principal = b.delinquency.get(&a).map_or(Milli::ZERO, |d| d.principal);
                let principal_paid = (principal - (total - paid)).max(Milli::ZERO);
                b.firm_totals.repaid += principal_paid;
                b.firm_totals.interest_paid += paid - principal_paid;
            }
            if paid == total {
                b.arrears.remove(&a);
                b.delinquency.remove(&a);
            } else {
                // Use cumulative accrual when income cannot even cover coupon.
                // Reset the accrual clock only once principal actually falls.
                let remaining = total - paid;
                if let Some(d) = b.delinquency.get_mut(&a) {
                    if remaining < d.principal {
                        d.principal = remaining;
                        d.since = day;
                        d.paid_since = Milli::ZERO;
                    } else {
                        d.paid_since += paid.min(late_interest);
                    }
                }
                let carried = remaining - extra_with_div(b, &a, day, cfg.interest_year_bp_divisor);
                b.arrears.insert(a.clone(), carried);
            }
            sync_firm_cash(w, &a);
            if was_insolvent {
                release_claims(w, &id)?;
            }
        }
    }
    Ok(())
}
pub fn settle(w: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let cfg = BankingDailyCfg::from_world(w);
    let day = w.clock.day;
    let mut notes = vec![];

    for id in w.ledger.banks.keys().cloned().collect::<Vec<_>>() {
        let bank = AccountId::Bank(id.clone());
        let matured: Vec<_> = w.ledger.banks[&id]
            .loans
            .iter()
            .filter(|(_, l)| {
                l.due <= day
                    || (day > l.start && (day - l.start) % cfg.coupon_interval_days == 0)
            })
            .map(|(a, l)| {
                let d_tot = due_with_div(l, day, cfg.interest_year_bp_divisor);
                (
                    a.clone(),
                    if day >= l.due {
                        d_tot
                    } else {
                        d_tot - l.principal
                    },
                    day >= l.due,
                )
            })
            .collect();
        for (a, d, maturity) in matured {
            if matches!(&a, AccountId::DomesticFirm(_)) {
                if service_firm(w, &id, &a)? {
                    notes.push(format!("{id} 供应商 {a:?} 贷款转入逾期，暂停新增授信"));
                }
                continue;
            }
            let cash_paid = d.min(w.ledger.balance(&a));
            let b = w.ledger.banks.get_mut(&id).unwrap();
            // A debtor cannot hide funds in the same bank's deposit account.
            let offset = (d - cash_paid).min(b.deposits.get(&a).copied().unwrap_or_default());
            if offset.raw() > 0 {
                *b.deposits.get_mut(&a).unwrap() -= offset;
            }
            let paid = cash_paid + offset;
            if cash_paid.raw() > 0 {
                w.ledger.transfer(
                    a.clone(),
                    bank.clone(),
                    cash_paid,
                    if maturity {
                        "贷款到期扣款"
                    } else {
                        "月度利息"
                    },
                    None,
                )?;
            }
            let b = w.ledger.banks.get_mut(&id).unwrap();
            if !maturity && paid == d {
                b.loans.get_mut(&a).unwrap().paid_interest += paid;
                continue;
            }
            let loan = b.loans.remove(&a).unwrap();
            if paid < d {
                if let AccountId::Corp(cid) = &a {
                    if let Some(c) = w.corps.get_mut(cid) {
                        c.receivership_active = true;
                    }
                }
                let unpaid = due_with_div(&loan, day, cfg.interest_year_bp_divisor) - paid;
                b.delinquency.insert(
                    a.clone(),
                    Delinquency {
                        principal: unpaid.min(loan.principal),
                        since: day,
                        bp: loan.bp,
                        paid_since: Milli::ZERO,
                    },
                );
                b.arrears.insert(a, unpaid);
                notes.push(format!(
                    "{id} 银行发生贷款违约，未清偿债权保留，结清前无法再借"
                ));
            }
        }
        if resolve(w, &id)? {
            notes.push(format!(
                "{id} 银行进入清算，按存款比例兑付现金，未兑付部分保留债权"
            ));
        }
    }
    Ok(notes)
}

// After monthly consumption, restore liquid spending money first. No external backstop.
pub fn rebalance(w: &mut WorldV2) -> Result<(), CoreError> {
    for id in w.ledger.banks.keys().cloned().collect::<Vec<_>>() {
        let hh = AccountId::Households(id.clone());
        let bank = AccountId::Bank(id.clone());
        let saved = w.ledger.banks[&id]
            .deposits
            .get(&hh)
            .copied()
            .unwrap_or_default();
        if insolvent(w, &id) {
            continue;
        }
        let margin = liquid_margin(w, &id);
        let fx = crate::v2::society::effects::authoritative_polity_effects(w, &id);
        let lua_out = crate::v2::policy_host::eval_world_lua_policy(
            w,
            "economy/finance_and_contracts.lua",
            "evaluate_bank_genesis_and_rebalance",
            &serde_json::json!({
                "liquid_margin_milli": margin.raw(),
                "saved_milli": saved.raw(),
                "savings_bp": fx.hooks.savings_bp,
                "stranger_trust_bp": fx.theta_bp[2],
            }),
        )?;
        let target = Milli(lua_out["rebalance_target_milli"].as_i64().unwrap_or(0));
        if target > saved {
            w.ledger
                .transfer(hh.clone(), bank, target - saved, "居民月末储蓄", None)?;
        } else if target < saved {
            let paid = (saved - target).min(w.ledger.balance(&bank));
            if paid.raw() == 0 {
                continue;
            }
            w.ledger
                .transfer(bank, hh.clone(), paid, "居民提取储蓄", None)?;
            w.ledger
                .banks
                .get_mut(&id)
                .unwrap()
                .deposits
                .insert(hh, saved - paid);
            continue;
        }
        w.ledger
            .banks
            .get_mut(&id)
            .unwrap()
            .deposits
            .insert(hh, target);
    }
    Ok(())
}

pub fn household_deposit(w: &WorldV2, id: &str) -> Milli {
    w.ledger
        .banks
        .get(id)
        .and_then(|b| b.deposits.get(&AccountId::Households(id.into())))
        .copied()
        .unwrap_or_default()
}

/// Merge a defeated polity's bank ledger (deposits & loan books) into its successor polity's bank
/// after cash balances have already been transferred via the authoritative ledger.
pub(crate) fn merge_defeated_bank(w: &mut WorldV2, dead_pid: &str, succ_pid: &str) {
    let Some(dead_bank) = w.ledger.banks.remove(dead_pid) else {
        return;
    };
    let succ_bank = w.ledger.banks.entry(succ_pid.to_string()).or_default();
    for (acc, dep) in dead_bank.deposits {
        let mapped = match acc {
            AccountId::Households(ref p) if p == dead_pid => {
                AccountId::Households(succ_pid.to_string())
            }
            AccountId::Polity(ref p) if p == dead_pid => AccountId::Polity(succ_pid.to_string()),
            other => other,
        };
        *succ_bank.deposits.entry(mapped).or_default() += dep;
    }
}

fn insolvent(w: &WorldV2, id: &str) -> bool {
    view(
        w,
        &Seat::Lord {
            polity_id: id.into(),
        },
    )
    .is_some_and(|v| v.equity.raw() <= 0)
}
// Insolvent banks collect existing debts but never accept new savings.
// Keep unpaid balances as claims. Rounding dust stays in the bank.
fn resolve(w: &mut WorldV2, id: &str) -> Result<bool, CoreError> {
    let bank = AccountId::Bank(id.into());
    let cash = w.ledger.balance(&bank);
    if cash.raw() == 0 || !insolvent(w, id) {
        return Ok(false);
    }
    let debts = w.ledger.banks[id].deposits.clone();
    let total: i128 = debts.values().map(|x| x.raw() as i128).sum();
    if total <= 0 {
        return Ok(false);
    }
    let mut paid = false;
    for (depositor, claim) in debts {
        let amt = Milli((claim.raw() as i128 * cash.raw() as i128 / total) as i64).min(claim);
        if amt.raw() > 0 {
            w.ledger.transfer(
                bank.clone(),
                depositor.clone(),
                amt,
                "银行清算按比例兑付",
                None,
            )?;
            w.ledger
                .banks
                .get_mut(id)
                .unwrap()
                .deposits
                .insert(depositor, claim - amt);
            paid = true;
        }
    }
    Ok(paid)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn supplier_fixture() -> (WorldV2, String, String) {
        let mut w = crate::v2::engine::new_world_v2(
            "capital_goods".into(),
            &GalaxySpec {
                map_seed: "credit".into(),
                ..Default::default()
            },
            "领主".into(),
            "企业".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let id = w.player_polity_id.clone();
        let pl = w.polities[&id].capital_planet_id.clone();
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, &id, &pl, true, false)
            .unwrap();
        let f = w
            .galaxy
            .planets
            .get_mut(&pl)
            .unwrap()
            .dev
            .firms
            .get_mut(&FirmSector::HeavyAlloy)
            .unwrap();
        f.last_revenue = Milli::from_int(100);
        f.last_net_profit = Milli::from_int(20);
        f.capital_stock = Milli::from_int(500);
        f.last_wage_cost = Milli::from_int(5);
        f.last_input_cost = Milli::from_int(5);
        let fid = f.id.clone();
        (w, id, fid)
    }

    #[test]
    fn unused_supplier_credit_reverses_cash_and_volume_before_interest() {
        let (mut w, id, fid) = supplier_fixture();
        let bank = AccountId::Bank(id.clone());
        let initial = w.ledger.balance(&bank);
        let full = Milli::from_int(120);
        let income = Milli::from_int(20);
        lend_firm(&mut w, &id, &fid, full, income).unwrap();
        return_unused_firm_credit(&mut w, &id, &fid, full).unwrap();
        assert_eq!(firm_stats(&w, &id).loan_count, 0);
        assert_eq!(firm_stats(&w, &id).issued, Milli::ZERO);
        assert_eq!(w.ledger.balance(&bank), initial);
        lend_firm(&mut w, &id, &fid, full, income).unwrap();
        return_unused_firm_credit(&mut w, &id, &fid, Milli::from_int(60)).unwrap();
        assert!(return_unused_firm_credit(&mut w, &id, &fid, full).is_err());
        let stats = firm_stats(&w, &id);
        assert_eq!(stats.loan_count, 1);
        assert_eq!(stats.issued, Milli::from_int(60));
        assert_eq!(stats.repaid, Milli::ZERO);
        assert_eq!(w.ledger.balance(&bank), initial - stats.issued);
        w.clock.day += 30;
        settle(&mut w).unwrap();
        assert_eq!(firm_stats(&w, &id).interest_paid, Milli(400));
        assert!(return_unused_firm_credit(&mut w, &id, &fid, Milli(1)).is_err());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn supplier_credit_is_funded_and_amortizes_without_money_creation() {
        let (mut w, id, fid) = supplier_fixture();
        let bank = AccountId::Bank(id.clone());
        let acc = AccountId::DomesticFirm(fid.clone());
        let external = w.ledger.cumulative_external_flow;
        let cash = w.ledger.balance(&bank);
        let opened = w.clock.day;
        let income = Milli::from_int(20);
        let amount = Milli::from_int(120);
        assert_eq!(firm_credit(&w, &id, &fid, Milli::ZERO), Milli::ZERO);
        assert!(firm_credit(&w, &id, &fid, Milli::from_int(1)) < amount);
        assert_eq!(
            lend_firm(&mut w, &id, &fid, amount, income).unwrap(),
            amount
        );
        assert_eq!(w.ledger.balance(&bank), cash - amount);
        assert_eq!(firm(&w, &fid).unwrap().cash, w.ledger.balance(&acc));
        assert_eq!(
            lend_firm(&mut w, &id, &fid, amount, income).unwrap(),
            Milli::ZERO
        );
        for month in 1..=12 {
            w.clock.day = opened + month * DAYS_PER_MONTH_V2;
            settle(&mut w).unwrap();
            settle(&mut w).unwrap();
            let stats = firm_stats(&w, &id);
            assert_eq!(stats.repaid, Milli::from_int(10 * month as i64));
            assert_eq!(stats.repaid + stats.principal, stats.issued);
            assert_eq!(stats.defaults, 0);
            assert_eq!(firm(&w, &fid).unwrap().cash, w.ledger.balance(&acc));
            assert_eq!(
                w.ledger.balance(&bank),
                cash - stats.principal + stats.interest_paid
            );
        }
        assert_eq!(firm_debt(&w, &fid), Milli::ZERO);
        assert_eq!(w.ledger.cumulative_external_flow, external);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn supplier_default_protects_working_cash_and_blocks_refinancing() {
        let (mut w, id, fid) = supplier_fixture();
        let acc = AccountId::DomesticFirm(fid.clone());
        let hh = AccountId::Households(id.clone());
        let income = Milli::from_int(20);
        let amount = Milli::from_int(120);
        let floor = working_cash(&w, &fid);
        assert_eq!(
            lend_firm(&mut w, &id, &fid, amount, income).unwrap(),
            amount
        );
        let spent = w.ledger.balance(&acc) - floor;
        w.ledger
            .transfer(acc.clone(), hh.clone(), spent, "设备支出", None)
            .unwrap();
        w.clock.day += 30;
        settle(&mut w).unwrap();
        assert_eq!(firm_stats(&w, &id).defaults, 1);
        assert_eq!(w.ledger.balance(&acc), floor);
        assert_eq!(firm_credit(&w, &id, &fid, income), Milli::ZERO);
        w.clock.day += 30;
        assert_eq!(firm_stats(&w, &id).overdue, Milli(121_600));
        w.ledger
            .transfer(hh.clone(), acc.clone(), Milli(11_600), "订单回款", None)
            .unwrap();
        recover_month(&mut w).unwrap();
        assert_eq!(firm_stats(&w, &id).principal, Milli::from_int(110));
        w.ledger
            .transfer(hh, acc.clone(), Milli::from_int(110), "订单回款", None)
            .unwrap();
        recover_month(&mut w).unwrap();
        let stats = firm_stats(&w, &id);
        assert_eq!(stats.repaid, stats.issued);
        assert_eq!(stats.interest_paid, Milli(1_600));
        assert_eq!(stats.overdue, Milli::ZERO);
        assert_eq!(w.ledger.balance(&acc), floor);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn overdue_interest_is_simple_and_collections_preserve_operating_cash() {
        let mut w = crate::v2::engine::new_world_v2(
            "recovery".into(),
            &GalaxySpec {
                map_seed: "recovery".into(),
                ..Default::default()
            },
            "测试".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let id = w.player_polity_id.clone();
        let seat = Seat::Lord {
            polity_id: id.clone(),
        };
        let treasury = AccountId::Polity(id.clone());
        let hh = AccountId::Households(id);
        let initial_external = w.ledger.balance(&AccountId::External);
        operate(&mut w, &seat, "borrow", Milli::from_int(900), 30).unwrap();
        operate(&mut w, &seat, "deposit", Milli::from_int(1), 0).unwrap();
        let cash = w.ledger.balance(&treasury);
        w.ledger
            .transfer(treasury.clone(), hh.clone(), cash, "测试：既有支出", None)
            .unwrap();
        w.clock.day = 30;
        settle(&mut w).unwrap();
        let v = view(&w, &seat).unwrap();
        assert_eq!(v.overdue, Milli::from_int(902));
        assert_eq!(v.deposit, Milli::ZERO);
        assert!(guard_bond(&w, &treasury).is_err());
        w.clock.day = 60;
        assert_eq!(
            view(&w, &seat).unwrap().overdue_interest,
            Milli::from_int(3)
        );
        w.ledger
            .transfer(
                hh.clone(),
                treasury.clone(),
                Milli::from_int(1201),
                "测试税收",
                None,
            )
            .unwrap();
        recover_month(&mut w).unwrap();
        assert_eq!(w.ledger.balance(&treasury), Milli::from_int(1200));
        assert_eq!(view(&w, &seat).unwrap().overdue, Milli::from_int(904));
        w.clock.day = 90;
        assert_eq!(view(&w, &seat).unwrap().overdue, Milli::from_int(907));
        w.ledger
            .transfer(
                hh.clone(),
                treasury.clone(),
                Milli::from_int(457),
                "测试税收",
                None,
            )
            .unwrap();
        recover_month(&mut w).unwrap();
        w.clock.day = 120;
        assert_eq!(view(&w, &seat).unwrap().overdue, Milli(451500));
        w.ledger
            .transfer(hh, treasury.clone(), Milli::from_int(500), "测试税收", None)
            .unwrap();
        recover_month(&mut w).unwrap();
        assert!(guard_bond(&w, &treasury).is_ok());
        assert_eq!(view(&w, &seat).unwrap().recovered, Milli(909500));
        assert_eq!(view(&w, &seat).unwrap().overdue, Milli::ZERO);
        assert_eq!(w.ledger.balance(&AccountId::External), initial_external);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn cash_constrained_invaded_polity_draws_defense_credit_strictly_under_30pct_and_7d_rules() {
        let mut w = crate::v2::engine::new_world_v2(
            "def_audit".into(),
            &GalaxySpec {
                map_seed: "def_credit_30_7d".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "守方".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let def_id = w.player_polity_id.clone();
        let att_id = w.polities.keys().find(|id| **id != def_id).unwrap().clone();
        let def_cap = w.polities[&def_id].capital_system_id.clone();
        let def_acc = AccountId::Polity(def_id.clone());
        let hh_acc = AccountId::Households(def_id.clone());

        // Give defender solid recurring tax capacity, but drain liquid treasury to 900 Cr
        // (below 1-Corvette purchase price ~1,200 Cr) so cash alone cannot fund the tender.
        w.polities.get_mut(&def_id).unwrap().last_monthly_tax_revenue = Milli::from_int(1_200);
        let cur_bal = w.ledger.balance(&def_acc);
        w.ledger
            .transfer(
                def_acc.clone(),
                hh_acc,
                cur_bal - Milli::from_int(900),
                "战前国库紧缩",
                None,
            )
            .unwrap();

        // 1. Declare war on Day 0, wait 10 days (PAST the 7-day surprise-attack window!), then occupy capital.
        crate::v2::military::set_diplomacy(&mut w, &att_id, &def_id, "declare_war").unwrap();
        w.clock.day = 10;
        w.galaxy.systems.get_mut(&def_cap).unwrap().occupied_by = Some(att_id.clone());
        crate::v2::policy::advance_support(&mut w);

        // Immediately decree emergency "war" policy + defense_credit=true during active homeland invasion:
        // authorization activates on the spot without waiting for month-end, BUT 30% war-support gate STILL holds!
        crate::v2::policy::schedule(&mut w, &def_id, "war", None, Milli::ZERO, true).unwrap();
        assert!(
            crate::v2::policy::defense_credit(&w, &def_id),
            "emergency defense_credit decree must activate immediately when homeland is already threatened"
        );
        let sup_after_7d = crate::v2::policy::support_bp(&w, &def_id);
        assert!(
            sup_after_7d < 3_000,
            "outside 7-day surprise window, day-1 support must ramp by +15bp (<30%): got {sup_after_7d}"
        );
        let (lim_low_sup, reason_low_sup) = defense_credit_status(&w, &def_id);
        assert_eq!(lim_low_sup, Milli::ZERO);
        assert!(
            reason_low_sup.contains("30%"),
            "must strictly enforce 30% war-support threshold: got {reason_low_sup}"
        );

        // 2. Sustained homeland occupation ramps war support at +15bp/day legitimately past 30% (3,000 bp)
        // -> defense_limit opens cleanly and cash-constrained defender draws exact shortfall via bank!
        for _ in 0..95 {
            w.clock.day += 1;
            crate::v2::policy::advance_support(&mut w);
        }
        let sup_rallied = crate::v2::policy::support_bp(&w, &def_id);
        assert!(
            sup_rallied > 3_300,
            "sustained homeland occupation must rally support past 30%: got {sup_rallied}"
        );
        let (limit, reason) = defense_credit_status(&w, &def_id);
        assert!(
            limit >= Milli::from_int(350),
            "defense credit limit must open once support > 30%: limit={limit:?}, reason={reason}"
        );

        let baseline = crate::v2::military::compute_frozen_blueprint_specs(
            HullClass::Corvette,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        let spec = RfqSpec {
            hull_class: HullClass::Corvette,
            quantity: 1,
            min_armor_milli: baseline.armor_milli * 9 / 10,
            min_firepower_milli: baseline.firepower_milli * 9 / 10,
            min_delta_v_milli: 1_100,
            max_crew_nominal: baseline.crew_nominal,
            deadline_day: w.clock.day + 120,
            price_cap_per_ship: Milli::from_int(1_800),
        };
        let cid = crate::v2::contracts::publish_rfq(&mut w, &def_id, "卫国应急护卫舰".into(), spec).unwrap();
        let price = Milli::from_int(1_200);
        let corp_id = w.player_corp_id.clone();
        crate::v2::contracts::submit_rfq_quote(
            &mut w,
            &corp_id,
            &cid,
            "bp_corvette_mk1",
            price,
        )
        .unwrap();
        let bank_before = w.ledger.balance(&AccountId::Bank(def_id.clone()));
        crate::v2::contracts::award_rfq(&mut w, &def_id, &cid, true).unwrap();

        let expected_gap = Milli::from_int(300); // 1,200 price - 900 treasury
        let (drawn, draws) = defense_credit_stats(&w, &def_id);
        assert_eq!(draws, 1);
        assert_eq!(drawn, expected_gap);
        assert_eq!(w.ledger.balance(&def_acc), Milli::ZERO);
        assert_eq!(
            w.ledger.balance(&AccountId::Bank(def_id.clone())),
            bank_before - expected_gap
        );
        let bv = view(
            &w,
            &Seat::Lord {
                polity_id: def_id.clone(),
            },
        )
        .unwrap();
        assert_eq!(bv.principal, expected_gap);
        assert_eq!(bv.annual_bp, 0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn banking_hot_reload_overrides_rates_and_firm_credit_via_lua_and_baked_rules() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let (mut w, id, fid) = supplier_fixture();
        let lord_seat = Seat::Lord {
            polity_id: id.clone(),
        };
        assert_eq!(view(&w, &lord_seat).unwrap().annual_bp, 400);

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        *custom
            .merged_json_root
            .pointer_mut("/economy/finance_contracts_supply/banking/sovereign_base_annual_bp")
            .unwrap() = serde_json::json!(950);
        *custom
            .merged_json_root
            .pointer_mut("/economy/finance_contracts_supply/banking/firm_base_annual_bp")
            .unwrap() = serde_json::json!(1350);
        custom.bundle_hash = "test_banking_hot_reload_override_v1".to_string();
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        // Baked daily rules update immediately (`0` daily Lua calls on `view`/`settle`!).
        assert_eq!(view(&w, &lord_seat).unwrap().annual_bp, 950);

        // Monthly/command Lua credit underwriting (`evaluate_firm_credit_offer`) reflects 1350 bp immediately!
        let lent = lend_firm(&mut w, &id, &fid, Milli::from_int(60), Milli::from_int(20)).unwrap();
        assert_eq!(lent, Milli::from_int(60));
        assert_eq!(
            w.ledger.banks[&id].loans[&AccountId::DomesticFirm(fid)].bp,
            1_350
        );
        w.clock.day += 30;
        settle(&mut w).unwrap();
        // 60_000 mCr * 1350 bp * 30 days / 3_600_000 = 675 mCr
        assert_eq!(firm_stats(&w, &id).interest_paid, Milli(675));
        w.ledger.verify_invariants().unwrap();
    }
}
