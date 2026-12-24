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
pub fn interest(p: Milli, bp: i64, days: u64) -> Milli {
    Milli(((p.raw() as i128 * bp as i128 * days as i128 + 3599999) / 3600000) as i64)
}
pub fn surplus(w: &WorldV2, id: &str) -> Milli {
    liquid_margin(w, id).max(Milli::ZERO)
}
fn liquid_margin(w: &WorldV2, id: &str) -> Milli {
    let spend: i64 = w
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(id) && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.dev.economy.city_consumption_spend.raw())
        .sum();
    w.ledger.balance(&AccountId::Households(id.into())) - Milli((spend * 25 / 10).max(2500000))
}
pub fn init(w: &mut WorldV2, id: &str) -> Result<(), CoreError> {
    if w.ledger.banks.contains_key(id) {
        return Ok(());
    }
    let pol = AccountId::Polity(id.into());
    let bank = AccountId::Bank(id.into());
    let hh = AccountId::Households(id.into());
    let capital = w.ledger.balance(&pol).mul_bp_floor(1000);
    let deposit = surplus(w, id).mul_bp_floor(1000);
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
fn due(l: &Loan, day: u64) -> Milli {
    l.principal - l.paid_interest
        + interest(l.principal, l.bp, day.min(l.due).saturating_sub(l.start))
}
fn extra(b: &Bank, a: &AccountId, day: u64) -> Milli {
    b.delinquency.get(a).map_or(Milli::ZERO, |d| {
        interest(d.principal, d.bp, day.saturating_sub(d.since)) - d.paid_since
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
    let (id, a) = identity(w, s)?;
    let b = w.ledger.banks.get(&id)?;
    let cash = w.ledger.balance(&AccountId::Bank(id.clone()));
    let deposits = b.deposits.values().map(|x| x.raw()).sum::<i64>();
    let reserve = Milli((deposits + 4) / 5);
    let outstanding = Milli(b.loans.values().map(|l| l.principal.raw()).sum());
    let equity = cash + outstanding - Milli(deposits);
    let l = b.loans.get(&a);
    let day = w.clock.day;
    let p = w.polities.get(&id)?;
    let sovereign = AccountId::Polity(id.clone());
    let stress = a == sovereign
        && (b.arrears.contains_key(&sovereign)
            || p.war_bonds_issued > w.ledger.balance(&sovereign) + p.last_monthly_tax_revenue);
    // Budget credit against tax receipts and funded, unreleased milestones.
    // A tender or a paid deposit cannot support an extra loan.
    let mut secured = Milli::ZERO;
    let limit = if a == sovereign {
        let tax_cover = p.last_monthly_tax_revenue.mul_bp_floor(120_000);
        (equity.mul_bp_floor(5_000) + tax_cover - p.war_bonds_issued).max(Milli::ZERO)
            .min(equity + equity)
    } else if let Seat::Corp { corp_id } = s {
        let c = w.corps.get(corp_id)?;
        if c.receivership_active || c.wages_payable > Milli::ZERO {
            Milli::ZERO
        } else {
            for pc in w.contracts.procurements.values().filter(|pc| {
                pc.seller_is_player_corp && pc.seller_id == *corp_id
                    && pc.status == ProcurementStatus::Active && pc.deadline_day >= day
            }) {
                for sub in [EscrowSubAccount::Progress, EscrowSubAccount::Retention] {
                    secured += w.ledger.balance(&AccountId::Escrow {
                        contract_id: pc.id.clone(), sub,
                    }).mul_bp_floor(2_500);
                }
            }
            (equity.mul_bp_floor(2_500) + secured).min(equity)
        }
    } else {
        Milli::ZERO
    };
    let available = if l.is_some() || b.arrears.contains_key(&a) {
        Milli::ZERO
    } else {
        (cash - reserve)
            .min(equity.mul_bp_floor(30000) - outstanding)
            .min(if stress {
                limit.mul_bp_floor(5000)
            } else {
                limit
            })
            .max(Milli::ZERO)
    };
    let overdue_interest = extra(b, &a, day);
    let overdue = b.arrears.get(&a).copied().unwrap_or_default() + overdue_interest;
    Some(BankView {
        available,
        annual_bp: if a == sovereign { 400 } else if secured > Milli::ZERO { 600 } else { 800 } + if stress { 400 } else { 0 },
        principal: l.map_or(Milli::ZERO, |x| x.principal),
        paid_interest: l.map_or(Milli::ZERO, |l| l.paid_interest),
        overdue,
        overdue_interest,
        recovered: b.recovered.get(&a).copied().unwrap_or_default(),
        payoff: l.map_or(overdue, |x| due(x, day)),
        due_day: l.map(|x| x.due),
        deposit: b.deposits.get(&a).copied().unwrap_or_default(),
        equity,
        reserve,
    })
}
pub fn operate(
    w: &mut WorldV2,
    s: &Seat,
    action: &str,
    m: Milli,
    days: u32,
) -> Result<String, CoreError> {
    let err = || CoreError::InvalidAction("银行操作无效、额度不足或期限超限".into());
    let (id, a) = identity(w, s).ok_or_else(err)?;
    let v = view(w, s).ok_or_else(err)?;
    let bank = AccountId::Bank(id.clone());
    let day = w.clock.day;
    let mut b = w.ledger.banks[&id].clone();
    let (from, to, value) = match action {
        "borrow" if m.raw() > 0 && m <= v.available && (1..=1080).contains(&days) => {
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
                && w.ledger.balance(&bank) - m >= v.reserve - m.mul_bp_floor(2000) =>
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
    Ok(format!("银行 {action} {:.3}", value.to_f64()))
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
    let day = w.clock.day;
    for id in w.ledger.banks.keys().cloned().collect::<Vec<_>>() {
        let debtors = w.ledger.banks[&id]
            .arrears
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for a in debtors {
            let floor = match &a {
                AccountId::Polity(_) => Milli::from_int(1200),
                AccountId::Corp(cid) => {
                    let Some(c) = w.corps.get(cid) else { continue };
                    c.wages_payable + c.filings.last().map_or(Milli::ZERO, |f| f.wages_and_opex)
                }
                _ => continue,
            };
            let spare = (w.ledger.balance(&a) - floor).max(Milli::ZERO);
            if spare.raw() == 0 {
                continue;
            }
            let was_insolvent = insolvent(w, &id);
            let b = &w.ledger.banks[&id];
            let late_interest = extra(b, &a, day);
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
                let carried = remaining - extra(b, &a, day);
                b.arrears.insert(a.clone(), carried);
            }
            if was_insolvent {
                release_claims(w, &id)?;
            }
        }
    }
    Ok(())
}
pub fn settle(w: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let day = w.clock.day;
    let mut notes = vec![];

    for id in w.ledger.banks.keys().cloned().collect::<Vec<_>>() {
        let bank = AccountId::Bank(id.clone());
        let matured: Vec<_> = w.ledger.banks[&id]
            .loans
            .iter()
            .filter(|(_, l)| l.due <= day || (day > l.start && (day - l.start) % 30 == 0))
            .map(|(a, l)| {
                (
                    a.clone(),
                    if day >= l.due {
                        due(l, day)
                    } else {
                        due(l, day) - l.principal
                    },
                    day >= l.due,
                )
            })
            .collect();
        for (a, d, maturity) in matured {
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
                let unpaid = due(&loan, day) - paid;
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
        let target = (liquid_margin(w, &id) + saved)
            .max(Milli::ZERO)
            .mul_bp_floor(1000);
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
    #[test]
    fn credit_requires_cash_and_excludes_distressed_yards() {
        let mut w = crate::v2::engine::new_world_v2(
            "credit".into(), &GalaxySpec::default(), "国库".into(), "船厂".into(),
            false, false, V2RulesConfig::default(),
        ).unwrap();
        let id = w.player_corp_id.clone();
        let seat = Seat::Corp { corp_id: id.clone() };
        let v = view(&w, &seat).unwrap();
        assert_eq!(v.available, Milli::from_int(3_000));
        assert!(operate(&mut w, &seat, "borrow", v.available + Milli(1), 180).is_err());
        let lord = Seat::Lord { polity_id: w.player_polity_id.clone() };
        let initial = view(&w, &lord).unwrap();
        operate(&mut w, &seat, "borrow", v.available, 180).unwrap();
        assert_eq!(view(&w, &seat).unwrap().available, Milli::ZERO);
        let bank = AccountId::Bank(w.player_polity_id.clone());
        assert!(view(&w, &lord).unwrap().available <= w.ledger.balance(&bank) - initial.reserve);
        operate(&mut w, &seat, "repay", Milli::ZERO, 0).unwrap();
        w.corps.get_mut(&id).unwrap().receivership_active = true;
        assert_eq!(view(&w, &seat).unwrap().available, Milli::ZERO);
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
}
