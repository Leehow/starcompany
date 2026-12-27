//! The seat approves a complete settlement, never an unbounded market order.
use super::{banking, ledger::Posting, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
const BASE: i64 = 10000;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub history: BTreeMap<String, Vec<Milli>>,
    #[serde(default)]
    pub dividends: BTreeMap<String, Milli>,
    #[serde(default)]
    pub royalties: BTreeMap<String, Milli>,
    pub families: BTreeMap<String, String>,
    pub issued: i64,
    pub sold: i64,
    pub owners: BTreeMap<String, i64>,
    pub last_dividend: Milli,
    pub right: Option<Right>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Right {
    pub buyer: String,
    pub planet: String,
    pub left: u32,
    pub paid: Milli,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub title: String,
    pub action: String,
    pub quote: String,
    pub company: Milli,
    pub personal: Milli,
    pub treasury: Milli,
    pub shares: i64,
    pub retained: String,
    pub forgone: Milli,
    pub explanation: String,
    pub fills: Vec<(String, i64, Milli)>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hall {
    #[serde(default)]
    pub nobles: Vec<super::nobility::Row>,
    pub choices: Vec<Choice>,
    pub reason: String,
    pub owner_cash: Option<Milli>,
    pub districts: Vec<(String, String, Milli, Milli, Milli, Milli, Milli)>,
    pub total: i64,
    pub control: String,
    pub families: Vec<(String, String, Option<Milli>, i64)>,
    pub positions: Vec<(String, i64)>,
    pub firms: Vec<(String, Milli, Milli, Milli, Milli)>,
    pub right: Option<Right>,
    pub yard: Option<(String, Milli, Milli, Milli, Milli)>,
}
fn pct(n: i64, d: i64) -> String {
    let x = n * 10000 / d;
    format!("{}.{:02}%", x / 100, x % 100)
}
fn account(id: &str, p: &str) -> AccountId {
    if id == "public" {
        AccountId::Households(p.into())
    } else {
        AccountId::NobleHouse(id.into())
    }
}
pub fn seed(w: &mut WorldV2) -> Result<(), CoreError> {
    let p = w.player_polity_id.clone();
    for (i, name) in ["苍栎家族", "长庚家族"].iter().enumerate() {
        let id = format!("estate_{p}_{i}");
        w.ledger.transfer(
            AccountId::External,
            AccountId::NobleHouse(id.clone()),
            Milli::from_int(2000 + i as i64 * 500),
            "开局未受封家产",
            Some(ExternalTxKind::Genesis),
        )?;
        w.ledger.exchange.families.insert(id, name.to_string());
    }
    Ok(())
}
pub fn retire(w: &mut WorldV2, id: &str) {
    let b = &mut w.ledger.exchange;
    if let Some(n) = b.owners.remove(id) {
        *b.owners.entry("public".into()).or_default() += n;
    }
    if let Some(r) = &mut b.right {
        if r.buyer == id {
            r.buyer = "public".into();
        }
    }
}

/// Pure-integer valuation per share of the chartered monopoly shipyard.
/// Uses the same earnings + asset formula as `exchange::view`, falling back to
/// conservative NAV when the firm is young or unprofitable. Returns `None` if <= 0.
pub fn share_unit_price(w: &WorldV2) -> Option<i64> {
    let cid = &w.player_corp_id;
    let c = w.corps.get(cid)?;
    let b = &w.ledger.exchange;
    let total = BASE + b.issued;
    if total <= 0 {
        return None;
    }
    let cash = w.ledger.balance(&AccountId::Corp(cid.clone()));
    let bank = banking::view(
        w,
        &Seat::Corp {
            corp_id: cid.clone(),
        },
    );
    let liabilities = c.corp_bonds_issued
        + c.wages_payable
        + c.dividend_payable
        + bank.as_ref().map_or(Milli::ZERO, |v| v.payoff);
    let assets = cash
        + Milli(
            c.capex_depreciation
                .iter()
                .map(|(m, a)| *m as i64 * a.raw())
                .sum(),
        );
    let income = forecast(c);
    let market_val = assets + income - liabilities;
    if !c.receivership_active
        && !bank.is_some_and(|v| v.overdue.raw() > 0)
        && market_val.raw() > 0
    {
        let unit = market_val.raw() / total;
        if unit > 0 {
            return Some(unit);
        }
    }
    let nav = (cash - liabilities).max(Milli::ZERO);
    let nav_unit = nav.raw() / total;
    (nav_unit > 0).then_some(nav_unit)
}

/// Read-only liquidation plan for a migrating family's shipyard shares against real funded buyers.
/// Tracks committed buyer spend in `spent` so downstream asset sales never double-count buyer cash.
/// Unsold shares stay with `seller_id` — zero fabricated money.
pub(crate) fn plan_sell_family_shares(
    w: &WorldV2,
    polity_id: &str,
    seller_id: &str,
    spent: &mut BTreeMap<AccountId, Milli>,
) -> (Vec<(String, i64, Milli)>, i64) {
    let owned = w.ledger.exchange.owners.get(seller_id).copied().unwrap_or(0);
    if owned <= 0 || polity_id != w.player_polity_id {
        return (Vec::new(), owned.max(0));
    }
    let Some(unit) = share_unit_price(w) else {
        return (Vec::new(), owned);
    };
    let b = &w.ledger.exchange;
    let total = BASE + b.issued;

    let mut buyer_ids = std::collections::BTreeSet::new();
    for id in b.families.keys() {
        if id != seller_id {
            buyer_ids.insert(id.clone());
        }
    }
    for h in w.governance.houses.values() {
        if h.polity_id == polity_id && h.stance == HouseStance::Loyal && h.id != seller_id {
            buyer_ids.insert(h.id.clone());
        }
    }
    buyer_ids.insert("public".to_string());

    let mut bids: Vec<(bool, i64, String, i64)> = Vec::new();
    for bid in buyer_ids {
        let acc = account(&bid, polity_id);
        let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
        let cap = if bid == "public" {
            (banking::surplus(w, polity_id) - prior)
                .max(Milli::ZERO)
                .mul_bp_floor(1_000)
        } else {
            (w.ledger.balance(&acc) - prior)
                .max(Milli::ZERO)
                .mul_bp_floor(4_000)
        };
        let room = (total / 4 - b.owners.get(&bid).copied().unwrap_or(0)).max(0);
        let qty = (cap.raw() / unit).min(room).max(0);
        if qty > 0 {
            bids.push((bid == "public", cap.raw(), bid, qty));
        }
    }
    // Prefer real noble/capital family buyers first, then public households; richest first, deterministic ID tie-break.
    bids.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));

    let mut rem = owned;
    let mut fills = Vec::new();
    for (_, _, bid, qty) in bids {
        if rem <= 0 {
            break;
        }
        let take = rem.min(qty);
        let price = Milli(unit * take);
        if take > 0 && price.raw() > 0 {
            let acc = account(&bid, polity_id);
            *spent.entry(acc).or_default() += price;
            fills.push((bid, take, price));
            rem -= take;
        }
    }
    (fills, rem)
}

/// Execute planned share transfers atomically via `world.ledger` (zero external flow).
pub(crate) fn apply_sell_family_shares(
    w: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    fills: &[(String, i64, Milli)],
) -> Result<(i64, i64, Milli), CoreError> {
    if fills.is_empty() {
        let rem = w.ledger.exchange.owners.get(seller_id).copied().unwrap_or(0);
        return Ok((0, rem, Milli::ZERO));
    }
    let seller_acc = AccountId::NobleHouse(seller_id.to_string());
    let mut postings = Vec::with_capacity(fills.len());
    let mut sold = 0i64;
    let mut proceeds = Milli::ZERO;
    for (bid, qty, price) in fills {
        if *qty <= 0 || price.raw() <= 0 {
            continue;
        }
        postings.push(Posting {
            from: account(bid, polity_id),
            to: seller_acc.clone(),
            amount: *price,
            reason: format!("迁徙家族出售船厂股权 ({qty}股)"),
            external_kind: None,
        });
        sold += *qty;
        proceeds += *price;
    }
    if !postings.is_empty() {
        w.ledger.commit_batch(postings)?;
    }
    let b = &mut w.ledger.exchange;
    let cur = b.owners.get(seller_id).copied().unwrap_or(0);
    let rem = (cur - sold).max(0);
    if rem == 0 {
        b.owners.remove(seller_id);
    } else {
        b.owners.insert(seller_id.to_string(), rem);
    }
    for (bid, qty, price) in fills {
        if *qty > 0 && price.raw() > 0 {
            *b.owners.entry(bid.clone()).or_default() += *qty;
        }
    }
    Ok((sold, rem, proceeds))
}

/// Read-only buyout plan for a migrating family's capital tax-assignment right.
/// Returns `Some((Some(buyer_family_id), price))` for transfer to another capital family,
/// or `Some((None, price))` for Crown redemption by `Polity(polity_id)`.
pub(crate) fn plan_sell_family_tax_right(
    w: &WorldV2,
    polity_id: &str,
    seller_id: &str,
    spent: &mut BTreeMap<AccountId, Milli>,
) -> Option<(Option<String>, Milli)> {
    if polity_id != w.player_polity_id {
        return None;
    }
    let right = w.ledger.exchange.right.as_ref()?;
    if right.buyer != seller_id || right.left == 0 {
        return None;
    }
    let monthly = w
        .governance
        .planets
        .get(&right.planet)
        .map_or(Milli::ZERO, |v| v.last_tax_remitted)
        .max(Milli::ZERO)
        .mul_bp_floor(2_000);
    if monthly.raw() <= 0 {
        return None;
    }
    let price = Milli(
        ((i128::from(monthly.raw()) * i128::from(right.left) * 70) / 100)
            .min(i128::from(i64::MAX)) as i64,
    );
    if price.raw() <= 0 {
        return None;
    }

    // 1. Try another funded capital family first (within 60% of its remaining liquid cash).
    let mut fam_bids: Vec<(i64, String)> = w
        .ledger
        .exchange
        .families
        .keys()
        .filter(|id| id.as_str() != seller_id)
        .filter_map(|id| {
            let acc = account(id, polity_id);
            let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
            let avail = (w.ledger.balance(&acc) - prior)
                .max(Milli::ZERO)
                .mul_bp_floor(6_000);
            (avail >= price).then_some((avail.raw(), id.clone()))
        })
        .collect();
    fam_bids.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    if let Some((_, buyer_id)) = fam_bids.into_iter().next() {
        *spent.entry(account(&buyer_id, polity_id)).or_default() += price;
        return Some((Some(buyer_id), price));
    }

    // 2. Otherwise allow Crown redemption if treasury keeps >= 500 Cr buffer.
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let prior = spent.get(&pol_acc).copied().unwrap_or(Milli::ZERO);
    let pol_avail = (w.ledger.balance(&pol_acc) - prior - Milli::from_int(500)).max(Milli::ZERO);
    if pol_avail >= price {
        *spent.entry(pol_acc).or_default() += price;
        return Some((None, price));
    }
    None
}

pub(crate) fn apply_sell_family_tax_right(
    w: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    plan: Option<&(Option<String>, Milli)>,
) -> Result<(bool, Milli), CoreError> {
    let Some((buyer_opt, price)) = plan else {
        return Ok((false, Milli::ZERO));
    };
    if price.raw() <= 0 {
        return Ok((false, Milli::ZERO));
    }
    let seller_acc = AccountId::NobleHouse(seller_id.to_string());
    match buyer_opt {
        Some(buyer_id) => {
            w.ledger.transfer(
                account(buyer_id, polity_id),
                seller_acc,
                *price,
                "迁徙家族转让首都税收权",
                None,
            )?;
            if let Some(r) = &mut w.ledger.exchange.right {
                r.buyer = buyer_id.clone();
            }
        }
        None => {
            w.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                seller_acc,
                *price,
                "皇室赎回迁徙家族首都税收权",
                None,
            )?;
            if let Some(pol) = w.polities.get_mut(polity_id) {
                pol.last_monthly_expense += *price;
            }
            w.ledger.exchange.right = None;
        }
    }
    Ok((true, *price))
}
fn label(w: &WorldV2, id: &str) -> String {
    if id == "public" {
        return "居民".into();
    }
    w.ledger
        .exchange
        .families
        .get(id)
        .cloned()
        .or_else(|| w.governance.houses.get(id).map(|h| h.name.clone()))
        .unwrap_or_else(|| id.into())
}
fn forecast(c: &CorpState) -> Milli {
    let mut income = 0;
    for f in c.filings.iter().rev().take(12) {
        income += (f.gross_profit - f.rd_expense - f.tax_paid - f.profit_share_paid).raw()
    }
    Milli(income)
}
fn seal(mut x: Choice) -> Choice {
    x.quote = format!("q{:016x}", fnv1a64(format!("{x:?}").as_bytes()));
    x
}
fn active(w: &WorldV2, id: &str) -> bool {
    w.galaxy.planets.get(id).is_some_and(|pl| {
        pl.owner_polity.as_ref() == Some(&w.player_polity_id)
            && pl.stage == ColonizationStage::Operational
            && w.galaxy
                .systems
                .get(&pl.system_id)
                .is_some_and(|sys| sys.occupied_by.is_none())
    })
}
pub fn view(w: &WorldV2, s: &Seat) -> Option<Hall> {
    let p = &w.player_polity_id;
    let cid = &w.player_corp_id;
    let corp = match s {
        Seat::Corp { corp_id } if corp_id == cid => true,
        Seat::Lord { polity_id } if polity_id == p => false,
        _ => return None,
    };
    let b = &w.ledger.exchange;
    let total = BASE + b.issued;
    let own = BASE - b.sold;
    let mut positions = vec![("创始人".into(), own)];
    for (id, n) in &b.owners {
        positions.push((label(w, id), *n));
    }
    let mut firms = vec![];
    for pl in w
        .galaxy
        .planets
        .values()
        .filter(|pl| pl.owner_polity.as_ref() == Some(p))
    {
        for f in pl.dev.firms.values() {
            firms.push((
                f.name.clone(),
                f.cash + f.capital_stock,
                f.last_net_profit,
                f.last_dividend_paid,
                f.valuation,
            ));
        }
    }
    let mut hall = Hall {
        nobles: if corp {
            vec![]
        } else {
            super::nobility::roll(w)
        },
        choices: vec![],
        owner_cash: None,
        districts: w
            .galaxy
            .planets
            .values()
            .filter(|pl| {
                pl.owner_polity.as_ref() == Some(p) && pl.stage == ColonizationStage::Operational
            })
            .map(|pl| {
                let lord = match w.governance.planets.get(&pl.id).map(|r| &r.governance) {
                    Some(PlanetGovernance::FeudalFief { house_id, .. }) => label(w, house_id),
                    _ => "—".into(),
                };
                let rent = w
                    .ledger
                    .land
                    .get(&pl.id)
                    .filter(|r| r.month == Some(w.clock.month_index()))
                    .cloned()
                    .unwrap_or_default();
                (
                    pl.name.clone(),
                    lord,
                    rent.value,
                    rent.urban,
                    rent.farm,
                    w.ledger.tribute.get(&pl.id).copied().unwrap_or_default(),
                    w.ledger.poll.get(&pl.id).copied().unwrap_or_default(),
                )
            })
            .collect(),
        control: pct(own, total),
        total,
        families: b
            .families
            .keys()
            .chain(
                w.governance
                    .houses
                    .values()
                    .filter(|h| &h.polity_id == p)
                    .map(|h| &h.id),
            )
            .map(|id| {
                let home = w
                    .governance
                    .houses
                    .get(id)
                    .and_then(|h| w.galaxy.planets.get(&h.planet_id))
                    .map(|pl| pl.name.clone())
                    .unwrap_or_else(|| "未受封".into());
                (
                    label(w, id),
                    home,
                    (!corp).then(|| w.ledger.balance(&account(id, p))),
                    b.owners.get(id).copied().unwrap_or(0),
                )
            })
            .collect(),
        positions,
        firms,
        right: b.right.clone(),
        yard: None,
        reason: "暂无可成交方案，现有资金或持股不足".into(),
    };
    let mut houses: Vec<_> = b
        .families
        .keys()
        .cloned()
        .chain(
            w.governance
                .houses
                .values()
                .filter(|x| &x.polity_id == p && x.stance == HouseStance::Loyal)
                .map(|h| h.id.clone()),
        )
        .collect();
    houses.sort();
    houses.dedup();
    let blank = |act: &str, title: &str| Choice {
        title: title.into(),
        action: act.into(),
        quote: String::new(),
        company: Milli::ZERO,
        personal: Milli::ZERO,
        treasury: Milli::ZERO,
        shares: 0,
        retained: pct(own, total),
        forgone: Milli::ZERO,
        explanation: String::new(),
        fills: vec![],
    };
    if !corp {
        if b.right.is_some() {
            hall.reason = "首都税收权已让渡，合约结束后可再融资".into();
            return Some(hall);
        }
        let planet = &w.polities.get(p)?.capital_planet_id;
        if !active(w, planet) {
            hall.reason = "首都无法征税".into();
            return Some(hall);
        }
        let tax = w
            .governance
            .planets
            .get(planet)?
            .last_tax_remitted
            .max(Milli::ZERO)
            .mul_bp_floor(2000);
        if tax.raw() == 0 {
            hall.reason = "等待首都产生首笔实收税款".into();
            return Some(hall);
        }
        let mut bids = vec![];
        for (i, id) in houses.into_iter().enumerate() {
            let funds = w.ledger.balance(&account(&id, p)).mul_bp_floor(6000);
            let bid = Milli(tax.raw() * (42 + i as i64 % 7)).min(funds);
            if bid.raw() >= tax.raw() * 30 {
                bids.push((bid, id))
            }
        }
        if let Some((price, id)) = bids.into_iter().max() {
            let mut x = blank("assign", "提前取得财政收入");
            x.treasury = price;
            x.forgone = tax;
            x.explanation = format!(
                "{} 出资，未来 60 个月取得首都实收税款的 20%，月均按上月估算",
                label(w, &id)
            );
            x.fills.push((id, 0, price));
            hall.choices.push(seal(x));
        }
        return Some(hall);
    }
    let c = w.corps.get(cid)?;
    let cash = w.ledger.balance(&AccountId::Corp(cid.clone()));
    let founder = w.ledger.balance(&AccountId::Founder(cid.clone()));
    hall.owner_cash = Some(founder);
    let bank = banking::view(w, s);
    let liabilities = c.corp_bonds_issued
        + c.wages_payable
        + c.dividend_payable
        + bank.as_ref().map_or(Milli::ZERO, |v| v.payoff);
    let assets = cash
        + Milli(
            c.capex_depreciation
                .iter()
                .map(|(m, a)| *m as i64 * a.raw())
                .sum(),
        );
    let income = forecast(c);
    hall.yard = Some((c.name.clone(), assets, liabilities, income, b.last_dividend));
    if founder.raw() > 0 {
        let mut x = blank("inject", "将个人现金全部投入公司");
        x.company = founder;
        x.personal = Milli(-founder.raw());
        x.explanation = "不改变股份，资金转入船厂".into();
        hall.choices.push(seal(x));
    }
    if c.receivership_active
        || bank.is_some_and(|v| v.overdue.raw() > 0)
        || assets + income <= liabilities
    {
        hall.reason = "企业处于托管、逾期或估值不足，无法发行或转让".into();
        return Some(hall);
    }
    let value = assets + income - liabilities;
    let unit = value.raw() / total;
    if unit <= 0 {
        return Some(hall);
    }
    let mut bids = vec![];
    for id in std::iter::once("public".to_string()).chain(houses) {
        let cap = if id == "public" {
            banking::surplus(w, p).mul_bp_floor(1000)
        } else {
            w.ledger.balance(&account(&id, p)).mul_bp_floor(4000)
        };
        let qty =
            (cap.raw() / unit).min((total / 4 - b.owners.get(&id).copied().unwrap_or(0)).max(0));
        if qty > 0 {
            bids.push((id, qty))
        }
    }
    let demand: i64 = bids.iter().map(|(_, n)| *n).sum();
    let reserve = c
        .filings
        .last()
        .map_or(Milli::ZERO, |f| f.wages_and_opex + f.wages_and_opex);
    let target =
        Milli::from_int(YardScale::Medium.expand_capex_trade()) + (reserve - cash).max(Milli::ZERO);
    for (act, title, goal, limit) in [
        ("issue", "公司融资 · 扩建预算", target, 2 * own - total - 1),
        (
            "sell",
            "个人变现 · 出售老股",
            Milli(value.raw() / 10),
            own - total / 2 - 1,
        ),
    ] {
        let n = ((goal.raw() + unit - 1) / unit).min(demand).min(limit);
        if n <= 0 {
            continue;
        }
        let mut x = blank(act, title);
        x.shares = n;
        let mut left = n;
        let mut book = demand;
        for (id, q) in &bids {
            let fill = (left * q + book - 1) / book;
            book -= q;
            left -= fill;
            if fill > 0 {
                x.fills.push((id.clone(), fill, Milli(unit * fill)))
            }
        }
        let proceeds = Milli(unit * n);
        let (after, new_total) = if act == "issue" {
            x.company = proceeds;
            (own, total + n)
        } else {
            x.personal = proceeds;
            (own - n, total)
        };
        x.retained = pct(after, new_total);
        x.forgone =
            Milli(b.last_dividend.raw() * own / total - b.last_dividend.raw() * after / new_total);
        x.explanation = if proceeds < goal {
            "仅能部分成交，保留创始人过半持股"
        } else if act == "issue" {
            "资金进入船厂，原股东按比例稀释，不自动扩建"
        } else {
            "款项归创始人，公司现金不变"
        }
        .into();
        hall.choices.push(seal(x));
    }
    Some(hall)
}
pub fn trade(w: &mut WorldV2, s: &Seat, quote: &str) -> Result<String, CoreError> {
    let fail = || CoreError::InvalidAction("无权执行或报价已经改变，请重新确认".into());
    let x = view(w, s)
        .and_then(|h| h.choices.into_iter().find(|x| x.quote == quote))
        .ok_or_else(fail)?;
    let p = &w.player_polity_id;
    let cid = &w.player_corp_id;
    let mut b = w.ledger.exchange.clone();
    let mut tx = vec![];
    let mut post = |from, to, amount| {
        tx.push(Posting {
            from,
            to,
            amount,
            reason: x.title.clone(),
            external_kind: None,
        })
    };
    let yard = AccountId::Corp(cid.clone());
    let founder = AccountId::Founder(cid.clone());
    if x.action == "inject" {
        post(founder.clone(), yard.clone(), x.company)
    }
    for (id, n, price) in &x.fills {
        let from = account(id, p);
        if x.action == "assign" {
            post(from, AccountId::Polity(p.clone()), *price);
            b.right = Some(Right {
                buyer: id.clone(),
                planet: w.polities[p].capital_planet_id.clone(),
                left: 60,
                paid: Milli::ZERO,
            });
        } else {
            if x.action == "issue" {
                post(from, yard.clone(), *price);
                b.issued += n
            } else {
                post(from, founder.clone(), *price);
                b.sold += n
            }
            *b.owners.entry(id.clone()).or_default() += n;
        }
    }
    if b.owners.values().sum::<i64>() + BASE - b.sold != BASE + b.issued
        || 2 * (BASE - b.sold) <= BASE + b.issued
    {
        return Err(fail());
    }
    w.ledger.commit_batch(tx)?;
    w.ledger.exchange = b;
    Ok(format!("证券大厅 · {} 已成交", x.title))
}
pub fn tax(w: &mut WorldV2) -> Result<(), CoreError> {
    let Some(mut r) = w.ledger.exchange.right.clone() else {
        return Ok(());
    };
    let p = w.player_polity_id.clone();
    let a = AccountId::Polity(p.clone());
    if active(w, &r.planet) {
        let due = w
            .governance
            .planets
            .get(&r.planet)
            .map_or(Milli::ZERO, |v| v.last_tax_remitted)
            .mul_bp_floor(2000)
            .min(w.ledger.balance(&a));
        if due.raw() > 0 {
            w.ledger
                .transfer(a, account(&r.buyer, &p), due, "首都税收权支付", None)?;
            w.ledger.exchange.royalties.insert(r.buyer.clone(), due);
            r.paid += due;
            w.polities.get_mut(&p).unwrap().last_monthly_expense += due;
        }
    }
    r.left -= 1;
    w.ledger.exchange.right = if r.left == 0 { None } else { Some(r) };
    Ok(())
}
pub fn distribute(
    w: &mut WorldV2,
    cid: &str,
    profit: Milli,
    floor: Milli,
) -> Result<(), CoreError> {
    if cid != w.player_corp_id {
        return Ok(());
    }
    let b = &w.ledger.exchange;
    if b.owners.is_empty() {
        return Ok(());
    }
    let a = AccountId::Corp(cid.into());
    let c = &w.corps[cid];
    let available = w.ledger.balance(&a) - floor - c.wages_payable - c.dividend_payable;
    let mut amount = profit.mul_bp_floor(3000).min(available).max(Milli::ZERO);
    if c.receivership_active
        || c.wages_payable.raw() > 0
        || c.dividend_payable.raw() > 0
        || banking::view(
            w,
            &Seat::Corp {
                corp_id: cid.into(),
            },
        )
        .is_some_and(|v| v.overdue.raw() > 0)
    {
        amount = Milli::ZERO
    }
    let host_polity = c.host_polity_id.clone();
    let mut tx = vec![];
    let mut paid = BTreeMap::new();
    let mut rem = amount;
    for (id, n) in &b.owners {
        let part = Milli(amount.raw() * n / (BASE + b.issued));
        if part.raw() > 0 {
            paid.insert(id.clone(), part);
            rem -= part;
            tx.push(Posting {
                from: a.clone(),
                to: account(id, &host_polity),
                amount: part,
                reason: "股东分红".into(),
                external_kind: None,
            });
        }
    }
    if rem.raw() > 0 {
        tx.push(Posting {
            from: a,
            to: AccountId::Founder(cid.into()),
            amount: rem,
            reason: "创始人分红".into(),
            external_kind: None,
        });
    }
    w.ledger.commit_batch(tx)?;
    w.ledger.exchange.dividends = paid;
    w.ledger.exchange.last_dividend = amount;
    Ok(())
}
