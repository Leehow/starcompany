//! The seat approves a complete settlement, never an unbounded market order.
use super::{banking, ledger::Posting, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[inline]
fn base_shares(w: &WorldV2) -> i64 {
    w.data()
        .i64_at("/economy/finance_contracts_supply/exchange/base_shares", 10_000)
        .max(1)
}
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
    let x = n * 10000 / d.max(1);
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
    let fam_seeds: Vec<(String, i64)> = w.data()
        .section("/economy/finance_contracts_supply/exchange/genesis_families")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .enumerate()
                .map(|(i, v)| {
                    let name = v["name_zh"]
                        .as_str()
                        .unwrap_or(if i == 0 { "苍栎家族" } else { "长庚家族" })
                        .to_string();
                    let cap = v["capital_cr"].as_i64().unwrap_or(2_000 + i as i64 * 500);
                    (name, cap)
                })
                .collect()
        })
        .unwrap_or_else(|| {
            vec![
                ("苍栎家族".to_string(), 2_000),
                ("长庚家族".to_string(), 2_500),
            ]
        });
    for (i, (name, cap_cr)) in fam_seeds.into_iter().enumerate() {
        let id = format!("estate_{p}_{i}");
        w.ledger.transfer(
            AccountId::External,
            AccountId::NobleHouse(id.clone()),
            Milli::from_int(cap_cr),
            "开局未受封家产",
            Some(ExternalTxKind::Genesis),
        )?;
        w.ledger.exchange.families.insert(id, name);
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
    let dep_assets = Milli(
        c.capex_depreciation
            .iter()
            .map(|(m, a)| *m as i64 * a.raw())
            .sum(),
    );
    let income = forecast(w, c);
    let bank_overdue = bank.map_or(0, |v| v.overdue.raw());
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_exchange_valuation",
        &serde_json::json!({
            "issued_shares": b.issued,
            "sold_shares": b.sold,
            "cash_milli": cash.raw(),
            "depreciation_assets_milli": dep_assets.raw(),
            "forecast_income_milli": income.raw(),
            "liabilities_milli": liabilities.raw(),
            "receivership_active": c.receivership_active,
            "bank_overdue_milli": bank_overdue,
        }),
    )
    .ok()?;
    (lua_out["has_unit_price"].as_bool() == Some(true))
        .then(|| lua_out["unit_price_milli"].as_i64().unwrap_or(0))
        .filter(|&u| u > 0)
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
    let total = base_shares(w) + b.issued;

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

    let buyers_json: Vec<serde_json::Value> = buyer_ids
        .into_iter()
        .map(|bid| {
            let acc = account(&bid, polity_id);
            let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
            let avail_base = if bid == "public" {
                (banking::surplus(w, polity_id) - prior).max(Milli::ZERO)
            } else {
                (w.ledger.balance(&acc) - prior).max(Milli::ZERO)
            };
            let cur_owned = b.owners.get(&bid).copied().unwrap_or(0);
            serde_json::json!({
                "id": bid,
                "is_public": bid == "public",
                "avail_base_milli": avail_base.raw(),
                "cur_owned": cur_owned,
            })
        })
        .collect();

    let Ok(lua_out) = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_exchange_share_liquidation",
        &serde_json::json!({
            "owned_shares": owned,
            "unit_price_milli": unit,
            "total_shares": total,
            "buyers": buyers_json,
        }),
    ) else {
        return (Vec::new(), owned);
    };

    let rem = lua_out["rem_shares"].as_i64().unwrap_or(owned);
    let mut fills = Vec::new();
    if let Some(arr) = lua_out["fills"].as_array() {
        for item in arr {
            let bid = item["id"].as_str().unwrap_or_default().to_string();
            let take = item["qty"].as_i64().unwrap_or(0);
            let price = Milli(item["price_milli"].as_i64().unwrap_or(0));
            if !bid.is_empty() && take > 0 && price.raw() > 0 {
                let acc = account(&bid, polity_id);
                *spent.entry(acc).or_default() += price;
                fills.push((bid, take, price));
            }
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
    let last_tax_remitted = w
        .governance
        .planets
        .get(&right.planet)
        .map_or(Milli::ZERO, |v| v.last_tax_remitted)
        .max(Milli::ZERO);
    let families_json: Vec<serde_json::Value> = w
        .ledger
        .exchange
        .families
        .keys()
        .filter(|id| id.as_str() != seller_id)
        .map(|id| {
            let acc = account(id, polity_id);
            let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
            let avail_after = (w.ledger.balance(&acc) - prior).max(Milli::ZERO);
            serde_json::json!({
                "id": id,
                "avail_after_prior_milli": avail_after.raw(),
            })
        })
        .collect();
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let crown_prior = spent.get(&pol_acc).copied().unwrap_or(Milli::ZERO);
    let crown_after = (w.ledger.balance(&pol_acc) - crown_prior).max(Milli::ZERO);

    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_tax_right_resale_and_auction",
        &serde_json::json!({
            "mode": "resale",
            "last_tax_remitted_milli": last_tax_remitted.raw(),
            "left_months": right.left,
            "families": families_json,
            "crown_balance_after_prior_milli": crown_after.raw(),
        }),
    )
    .ok()?;
    if lua_out["valid"].as_bool() != Some(true) {
        return None;
    }
    let price = Milli(lua_out["price_milli"].as_i64().unwrap_or(0));
    if price.raw() <= 0 {
        return None;
    }
    if lua_out["has_family_buyer"].as_bool() == Some(true) {
        let buyer_id = lua_out["buyer_id"].as_str().unwrap_or_default().to_string();
        if !buyer_id.is_empty() {
            *spent.entry(account(&buyer_id, polity_id)).or_default() += price;
            return Some((Some(buyer_id), price));
        }
    }
    if lua_out["crown_redeem"].as_bool() == Some(true) {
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
fn forecast(w: &WorldV2, c: &CorpState) -> Milli {
    let take_months = w.data()
        .u32_at(
            "/economy/finance_contracts_supply/exchange/forecast_filings_months",
            12,
        )
        .max(1) as usize;
    let mut income = 0;
    for f in c.filings.iter().rev().take(take_months) {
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
    let base_sh = base_shares(w);
    let total = base_sh + b.issued;
    let own = base_sh - b.sold;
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
        let last_tax_remitted = w
            .governance
            .planets
            .get(planet)?
            .last_tax_remitted
            .max(Milli::ZERO);
        let families_json: Vec<serde_json::Value> = houses
            .iter()
            .map(|id| {
                serde_json::json!({
                    "id": id,
                    "avail_after_prior_milli": w.ledger.balance(&account(id, p)).raw(),
                })
            })
            .collect();
        let auc_out = crate::v2::policy_host::eval_world_lua_policy(
            w,
            "economy/finance_and_contracts.lua",
            "evaluate_tax_right_resale_and_auction",
            &serde_json::json!({
                "mode": "auction",
                "last_tax_remitted_milli": last_tax_remitted.raw(),
                "families": families_json,
            }),
        )
        .ok()?;
        let tax = Milli(auc_out["monthly_tax_share_milli"].as_i64().unwrap_or(0));
        if auc_out["valid"].as_bool() != Some(true) || tax.raw() == 0 {
            hall.reason = "等待首都产生首笔实收税款".into();
            return Some(hall);
        }
        if auc_out["has_winner"].as_bool() == Some(true) {
            let id = auc_out["winner_id"].as_str().unwrap_or_default().to_string();
            let price = Milli(auc_out["price_milli"].as_i64().unwrap_or(0));
            let term_months = auc_out["term_months"].as_i64().unwrap_or(60);
            let share_pct = w.data().i64_at(
                "/economy/finance_contracts_supply/exchange/tax_right_share_bp",
                2_000,
            ) / 100;
            if !id.is_empty() && price.raw() > 0 {
                let mut x = blank("assign", "提前取得财政收入");
                x.treasury = price;
                x.forgone = tax;
                x.explanation = format!(
                    "{} 出资，未来 {} 个月取得首都实收税款的 {}%，月均按上月估算",
                    label(w, &id),
                    term_months,
                    share_pct
                );
                x.fills.push((id, 0, price));
                hall.choices.push(seal(x));
            }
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
    let dep_assets = Milli(
        c.capex_depreciation
            .iter()
            .map(|(m, a)| *m as i64 * a.raw())
            .sum(),
    );
    let assets = cash + dep_assets;
    let income = forecast(w, c);
    hall.yard = Some((c.name.clone(), assets, liabilities, income, b.last_dividend));
    if founder.raw() > 0 {
        let mut x = blank("inject", "将个人现金全部投入公司");
        x.company = founder;
        x.personal = Milli(-founder.raw());
        x.explanation = "不改变股份，资金转入船厂".into();
        hall.choices.push(seal(x));
    }
    let bank_overdue = bank.as_ref().map_or(0, |v| v.overdue.raw());
    let val_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_exchange_valuation",
        &serde_json::json!({
            "issued_shares": b.issued,
            "sold_shares": b.sold,
            "cash_milli": cash.raw(),
            "depreciation_assets_milli": dep_assets.raw(),
            "forecast_income_milli": income.raw(),
            "liabilities_milli": liabilities.raw(),
            "receivership_active": c.receivership_active,
            "bank_overdue_milli": bank_overdue,
        }),
    )
    .ok()?;
    let market_val = Milli(val_out["market_val_milli"].as_i64().unwrap_or(0));
    if c.receivership_active || bank_overdue > 0 || market_val.raw() <= 0 {
        hall.reason = "企业处于托管、逾期或估值不足，无法发行或转让".into();
        return Some(hall);
    }
    let unit = val_out["unit_price_milli"].as_i64().unwrap_or(0);
    if val_out["can_offer"].as_bool() != Some(true) || unit <= 0 {
        return Some(hall);
    }

    let buyers_json: Vec<serde_json::Value> = std::iter::once("public".to_string())
        .chain(houses)
        .map(|id| {
            let avail_base = if id == "public" {
                banking::surplus(w, p)
            } else {
                w.ledger.balance(&account(&id, p))
            };
            serde_json::json!({
                "id": id,
                "is_public": id == "public",
                "avail_base_milli": avail_base.raw(),
                "cur_owned": b.owners.get(&id).copied().unwrap_or(0),
            })
        })
        .collect();
    let last_opex = c.filings.last().map_or(Milli::ZERO, |f| f.wages_and_opex);
    let expand_capex = Milli::from_int(YardScale::Medium.expand_capex_trade_with_data(w.data()));
    let off_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_exchange_offerings_and_dividend",
        &serde_json::json!({
            "mode": "offerings",
            "total_shares": total,
            "founder_shares": own,
            "unit_price_milli": unit,
            "market_val_milli": market_val.raw(),
            "last_dividend_milli": b.last_dividend.raw(),
            "last_opex_milli": last_opex.raw(),
            "expand_capex_milli": expand_capex.raw(),
            "cash_milli": cash.raw(),
            "buyers": buyers_json,
        }),
    )
    .ok()?;
    if let Some(plans) = off_out["plans"].as_array() {
        for plan in plans {
            let act = plan["action"].as_str().unwrap_or_default();
            let title = if act == "issue" {
                "公司融资 · 扩建预算"
            } else {
                "个人变现 · 出售老股"
            };
            let n = plan["shares"].as_i64().unwrap_or(0);
            if n <= 0 {
                continue;
            }
            let mut x = blank(act, title);
            x.shares = n;
            if let Some(fills) = plan["fills"].as_array() {
                for fl in fills {
                    let fid = fl["id"].as_str().unwrap_or_default().to_string();
                    let fqty = fl["qty"].as_i64().unwrap_or(0);
                    let fprice = Milli(fl["price_milli"].as_i64().unwrap_or(0));
                    if !fid.is_empty() && fqty > 0 {
                        x.fills.push((fid, fqty, fprice));
                    }
                }
            }
            let proceeds = Milli(plan["proceeds_milli"].as_i64().unwrap_or(0));
            if act == "issue" {
                x.company = proceeds;
            } else {
                x.personal = proceeds;
            }
            let after = plan["after_shares"].as_i64().unwrap_or(own);
            let new_total = plan["new_total"].as_i64().unwrap_or(total);
            x.retained = pct(after, new_total);
            x.forgone = Milli(plan["forgone_milli"].as_i64().unwrap_or(0));
            let partial = plan["partial"].as_bool() == Some(true);
            x.explanation = if partial {
                "仅能部分成交，保留创始人过半持股"
            } else if act == "issue" {
                "资金进入船厂，原股东按比例稀释，不自动扩建"
            } else {
                "款项归创始人，公司现金不变"
            }
            .into();
            hall.choices.push(seal(x));
        }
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
    let base_sh = base_shares(w);
    let term_months = w.data()
        .u32_at(
            "/economy/finance_contracts_supply/exchange/tax_right_term_months",
            60,
        )
        .max(1);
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
                left: term_months,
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
    if b.owners.values().sum::<i64>() + base_sh - b.sold != base_sh + b.issued
        || 2 * (base_sh - b.sold) <= base_sh + b.issued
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
    let share_bp = w.data().i64_at(
        "/economy/finance_contracts_supply/exchange/tax_right_share_bp",
        2_000,
    );
    if active(w, &r.planet) {
        let due = w
            .governance
            .planets
            .get(&r.planet)
            .map_or(Milli::ZERO, |v| v.last_tax_remitted)
            .mul_bp_floor(share_bp)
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
    let blocked = c.receivership_active
        || c.wages_payable.raw() > 0
        || c.dividend_payable.raw() > 0
        || banking::view(
            w,
            &Seat::Corp {
                corp_id: cid.into(),
            },
        )
        .is_some_and(|v| v.overdue.raw() > 0);
    let total_shares = base_shares(w) + b.issued;
    let owners_json: Vec<serde_json::Value> = b
        .owners
        .iter()
        .map(|(id, n)| serde_json::json!({ "id": id, "shares": *n }))
        .collect();
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_exchange_offerings_and_dividend",
        &serde_json::json!({
            "mode": "dividend",
            "total_shares": total_shares,
            "blocked": blocked,
            "profit_milli": profit.raw(),
            "available_cash_milli": available.raw(),
            "owners": owners_json,
        }),
    )?;
    let amount = Milli(lua_out["total_dividend_milli"].as_i64().unwrap_or(0));
    let rem = Milli(lua_out["founder_rem_milli"].as_i64().unwrap_or(0));
    let host_polity = c.host_polity_id.clone();
    let mut tx = vec![];
    let mut paid = BTreeMap::new();
    if let Some(payouts) = lua_out["payouts"].as_array() {
        for item in payouts {
            let id = item["id"].as_str().unwrap_or_default().to_string();
            let part = Milli(item["amount_milli"].as_i64().unwrap_or(0));
            if !id.is_empty() && part.raw() > 0 {
                paid.insert(id.clone(), part);
                tx.push(Posting {
                    from: a.clone(),
                    to: account(&id, &host_polity),
                    amount: part,
                    reason: "股东分红".into(),
                    external_kind: None,
                });
            }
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
