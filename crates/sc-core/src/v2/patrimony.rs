//! Fief investment acquires a fraction of the residual local shareholder pool.
//! Corporate/parent stakes have already been taken out before any split here.
use super::{corporate_market::evaluate_firm_valuation_for_world, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Holdings {
    by_firm: BTreeMap<String, Position>,
    last_invest: Option<u32>,
}

impl Holdings {
    pub(crate) fn houses_with_positions(&self) -> std::collections::BTreeSet<String> {
        self.by_firm
            .values()
            .filter(|pos| pos.residual_bp > 0)
            .map(|pos| pos.house.clone())
            .collect()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Position {
    planet: String,
    house: String,
    generation: u32,
    residual_bp: i64,
    last_payment: Option<u32>,
    dividend: Milli,
}

fn landed<'a>(w: &'a WorldV2, pl: &str) -> Option<&'a NobleHouse> {
    let PlanetGovernance::FeudalFief { house_id, .. } = &w.governance.planets.get(pl)?.governance
    else {
        return None;
    };
    let h = w.governance.houses.get(house_id)?;
    let p = w.galaxy.planets.get(pl)?;
    (h.polity_id == w.player_polity_id
        && h.planet_id == pl
        && p.stage == ColonizationStage::Operational
        && p.owner_polity.as_ref() == Some(&h.polity_id)
        && h.stance != HouseStance::Revolting)
        .then_some(h)
}
fn free(f: &DomesticFirm) -> i64 {
    10_000u16
        .saturating_sub(f.ownership.player_corp_bp)
        .saturating_sub(f.ownership.parent_firm_bp) as i64
}
fn price(w: &WorldV2, f: &DomesticFirm) -> Milli {
    evaluate_firm_valuation_for_world(w, f)
}
fn current<'a>(w: &'a WorldV2, fid: &str, pos: &Position) -> Option<&'a DomesticFirm> {
    if landed(w, &pos.planet)?.id != pos.house {
        return None;
    }
    w.galaxy
        .planets
        .get(&pos.planet)?
        .dev
        .firms
        .values()
        .find(|f| f.id == fid && f.generation == pos.generation && free(f) > 0)
}
pub fn invest(w: &mut WorldV2) -> Result<(), CoreError> {
    let month = w.clock.month_index();
    if w.ledger.holdings.last_invest == Some(month) {
        return Ok(());
    }
    // Lost fiefs, reorganized firms and fully acquired firms no longer pay the old owner.
    let mut positions = std::mem::take(&mut w.ledger.holdings.by_firm);
    positions.retain(|fid, pos| current(w, fid, pos).is_some());
    w.ledger.holdings.by_firm = positions;
    // Sync active local patrimony stakes into the unified ResidualEquityBook registry.
    let sync_rows: Vec<(String, u32, String, String, u16)> = w
        .ledger
        .holdings
        .by_firm
        .iter()
        .map(|(fid, pos)| {
            (
                fid.clone(),
                pos.generation,
                pos.planet.clone(),
                pos.house.clone(),
                pos.residual_bp.clamp(0, 10_000) as u16,
            )
        })
        .collect();
    for (fid, generation, planet, house, local_bp) in sync_rows {
        super::society::equity_registry::sync_patrimony_into_registry(
            w,
            &fid,
            generation,
            &planet,
            Some(&house),
            local_bp,
        );
    }
    let house_ids: Vec<String> = w.governance.houses.keys().cloned().collect();
    for hid in house_ids {
        let (planet_id, polity_id, last_ret, tax_arr) = {
            let Some(h) = w.governance.houses.get(&hid) else {
                continue;
            };
            if landed(w, &h.planet_id).map(|x| &x.id) != Some(&h.id) {
                continue;
            }
            (
                h.planet_id.clone(),
                h.polity_id.clone(),
                h.last_monthly_retention,
                h.tax_arrears,
            )
        };
        let from = AccountId::NobleHouse(hid.clone());
        let house_bal = w.ledger.balance(&from);
        let candidates: Vec<serde_json::Value> = w.galaxy.planets[&planet_id]
            .dev
            .firms
            .values()
            .filter_map(|f| {
                if f.suspended || f.last_net_profit.raw() <= 0 || free(f) == 0 {
                    return None;
                }
                let owned = w
                    .ledger
                    .holdings
                    .by_firm
                    .get(&f.id)
                    .map_or(0, |p| p.residual_bp);
                let value = price(w, f);
                Some(serde_json::json!({
                    "id": f.id,
                    "generation": f.generation,
                    "net_profit_milli": f.last_net_profit.raw(),
                    "valuation_milli": value.raw(),
                    "free_bp": free(f),
                    "owned_bp": owned,
                }))
            })
            .collect();
        if candidates.is_empty() {
            continue;
        }
        let lua_out = crate::v2::policy_host::eval_world_lua_policy(
            w,
            "economy/finance_and_contracts.lua",
            "evaluate_patrimony_investment",
            &serde_json::json!({
                "house_balance_milli": house_bal.raw(),
                "last_retention_milli": last_ret.raw(),
                "tax_arrears_milli": tax_arr.raw(),
                "candidates": candidates,
            }),
        )?;
        if lua_out["has_target"].as_bool() == Some(true) {
            let fid = lua_out["firm_id"].as_str().unwrap_or_default().to_string();
            let generation = lua_out["generation"].as_u64().unwrap_or(0) as u32;
            let raw_bp = lua_out["buy_bp"].as_i64().unwrap_or(0);
            let avail_bp = super::society::equity_registry::available_household_residual_bp(
                w, &fid, generation,
            ) as i64;
            let bp = raw_bp.min(avail_bp);
            let raw_cost = Milli(lua_out["cost_milli"].as_i64().unwrap_or(0));
            let cost = if raw_bp > 0 && bp < raw_bp {
                Milli(((i128::from(raw_cost.raw()) * i128::from(bp)) / i128::from(raw_bp)) as i64)
            } else {
                raw_cost
            };
            if !fid.is_empty() && bp > 0 && cost > Milli::ZERO {
                w.ledger.transfer(
                    from,
                    AccountId::Households(polity_id),
                    cost,
                    format!("封地家族受让居民股权 {fid}"),
                    None,
                )?;
                let pos = w
                    .ledger
                    .holdings
                    .by_firm
                    .entry(fid.clone())
                    .or_insert_with(|| Position {
                        planet: planet_id.clone(),
                        house: hid.clone(),
                        generation,
                        residual_bp: 0,
                        last_payment: None,
                        dividend: Milli::ZERO,
                    });
                pos.residual_bp += bp;
                let total_local_bp = pos.residual_bp.clamp(0, 10_000) as u16;
                super::society::equity_registry::sync_patrimony_into_registry(
                    w,
                    &fid,
                    generation,
                    &planet_id,
                    Some(&hid),
                    total_local_bp,
                );
            }
        }
    }
    w.ledger.holdings.last_invest = Some(month);
    Ok(())
}

fn split(
    w: &mut WorldV2,
    planet_id: &str,
    firm_id: &str,
    payer: AccountId,
    amount: Milli,
    dividend: bool,
) -> Result<Milli, CoreError> {
    let Some(pos) = w.ledger.holdings.by_firm.get(firm_id) else {
        return Ok(amount);
    };
    if pos.planet != planet_id || current(w, firm_id, pos).is_none() || amount.raw() <= 0 {
        return Ok(amount);
    }
    let month = w.clock.month_index();
    if dividend && pos.last_payment == Some(month) {
        return Err(CoreError::InvalidAction("本月该企业已向家族分红".into()));
    }
    if w.ledger.balance(&payer) < amount {
        return Err(CoreError::InvalidAction("股权结算资金不足".into()));
    }
    let share = amount.mul_bp_floor(pos.residual_bp);
    if share.raw() > 0 {
        let to = AccountId::NobleHouse(pos.house.clone());
        let reason = if dividend {
            "封地企业分红"
        } else {
            "封地股权出售"
        };
        w.ledger
            .transfer(payer, to, share, format!("{reason} {firm_id}"), None)?;
    }
    if dividend {
        let m = w.ledger.holdings.by_firm.get_mut(firm_id).unwrap();
        m.dividend = share;
        m.last_payment = Some(month);
    }
    Ok(amount - share)
}
pub fn pay(
    w: &mut WorldV2,
    planet_id: &str,
    firm_id: &str,
    amount: Milli,
) -> Result<Milli, CoreError> {
    split(
        w,
        planet_id,
        firm_id,
        AccountId::DomesticFirm(firm_id.into()),
        amount,
        true,
    )
}
pub fn sale(
    w: &mut WorldV2,
    planet_id: &str,
    firm_id: &str,
    amount: Milli,
) -> Result<Milli, CoreError> {
    let payer = AccountId::Corp(w.player_corp_id.clone());
    split(w, planet_id, firm_id, payer, amount, false)
}
pub fn ma_sale(
    w: &mut WorldV2,
    planet_id: &str,
    firm_id: &str,
    payer: &AccountId,
    amount: Milli,
) -> Result<Milli, CoreError> {
    split(w, planet_id, firm_id, payer.clone(), amount, false)
}
pub fn stats(w: &WorldV2, id: &str) -> (usize, Milli, Milli) {
    let mut out = (0, Milli::ZERO, Milli::ZERO);
    for (fid, pos) in &w.ledger.holdings.by_firm {
        if pos.house != id && pos.planet != id {
            continue;
        }
        let Some(f) = current(w, fid, pos) else {
            continue;
        };
        out.0 += 1;
        if pos.last_payment == Some(w.clock.month_index()) {
            out.1 += pos.dividend
        }
        out.2 += price(w, f)
            .mul_bp_floor(free(f))
            .mul_bp_floor(pos.residual_bp);
    }
    out
}

/// Read-only liquidation plan for residual local firm stakes held by `house_id` on planets
/// other than `exclude_planet`. Only funded local `Households` surplus can buy back stakes.
pub(crate) fn plan_liquidate_house_positions(
    w: &WorldV2,
    polity_id: &str,
    house_id: &str,
    exclude_planet: &str,
    spent: &mut BTreeMap<AccountId, Milli>,
) -> Vec<(String, i64, Milli)> {
    let mut fills = Vec::new();
    let hh_acc = AccountId::Households(polity_id.to_string());
    let prior = spent.get(&hh_acc).copied().unwrap_or(Milli::ZERO);
    let mut avail = (super::banking::surplus(w, polity_id) - prior).max(Milli::ZERO);
    if avail.raw() <= 0 {
        return fills;
    }

    for (fid, pos) in &w.ledger.holdings.by_firm {
        if pos.house != house_id || pos.planet == exclude_planet || pos.residual_bp <= 0 {
            continue;
        }
        let Some(f) = w
            .galaxy
            .planets
            .get(&pos.planet)
            .and_then(|pl| {
                pl.dev
                    .firms
                    .values()
                    .find(|f| f.id == *fid && f.generation == pos.generation && free(f) > 0)
            })
        else {
            continue;
        };
        let full_val = price(w, f)
            .mul_bp_floor(free(f))
            .mul_bp_floor(pos.residual_bp);
        if full_val.raw() <= 0 || avail.raw() <= 0 {
            continue;
        }
        let (sell_bp, pay) = if avail >= full_val {
            (pos.residual_bp, full_val)
        } else {
            let bp = (i128::from(avail.raw()) * i128::from(pos.residual_bp)
                / i128::from(full_val.raw())) as i64;
            if bp <= 0 {
                continue;
            }
            let p = price(w, f).mul_bp_floor(free(f)).mul_bp_floor(bp).min(avail);
            if p.raw() <= 0 {
                continue;
            }
            (bp, p)
        };
        avail -= pay;
        *spent.entry(hh_acc.clone()).or_default() += pay;
        fills.push((fid.clone(), sell_bp, pay));
    }
    fills
}

pub(crate) fn apply_liquidate_house_positions(
    w: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    fills: &[(String, i64, Milli)],
) -> Result<(usize, Milli), CoreError> {
    if fills.is_empty() {
        return Ok((0, Milli::ZERO));
    }
    let hh_acc = AccountId::Households(polity_id.to_string());
    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let mut postings = Vec::with_capacity(fills.len());
    let mut sold_cnt = 0usize;
    let mut proceeds = Milli::ZERO;
    for (fid, sell_bp, pay) in fills {
        if *sell_bp <= 0 || pay.raw() <= 0 {
            continue;
        }
        postings.push(super::ledger::Posting {
            from: hh_acc.clone(),
            to: house_acc.clone(),
            amount: *pay,
            reason: format!("迁徙家族转让本地企业股权 {fid}"),
            external_kind: None,
        });
        sold_cnt += 1;
        proceeds += *pay;
    }
    if !postings.is_empty() {
        w.ledger.commit_batch(postings)?;
    }
    for (fid, sell_bp, pay) in fills {
        if *sell_bp <= 0 || pay.raw() <= 0 {
            continue;
        }
        if let Some(pos) = w.ledger.holdings.by_firm.get_mut(fid) {
            pos.residual_bp = (pos.residual_bp - *sell_bp).max(0);
            if pos.residual_bp == 0 {
                w.ledger.holdings.by_firm.remove(fid);
            }
        }
    }
    Ok((sold_cnt, proceeds))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (WorldV2, String, String, String) {
        let mut w = crate::v2::engine::new_world_v2(
            "patrimony".into(),
            &GalaxySpec::default(),
            "国".into(),
            "船".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let p = w.player_polity_id.clone();
        let pl = w.polities[&p].capital_planet_id.clone();
        // Reuse a fully funded industrial planet as an ordinary fief.
        w.polities.get_mut(&p).unwrap().capital_planet_id = "test_other_capital".into();
        crate::v2::governance::enfeoff_noble(
            &mut w,
            &p,
            &pl,
            "星河".into(),
            2500,
            Milli::from_int(1500),
        )
        .unwrap();
        let h = landed(&w, &pl).unwrap().id.clone();
        let firms = &mut w.galaxy.planets.get_mut(&pl).unwrap().dev.firms;
        for f in firms.values_mut() {
            f.last_net_profit = Milli::ZERO;
        }
        let f = firms.values_mut().next().unwrap();
        f.last_net_profit = Milli::from_int(20);
        f.suspended = false;
        f.ownership.player_corp_bp = 3000;
        let fid = f.id.clone();
        (w, pl, h, fid)
    }
    #[test]
    fn seller_and_dividend_cash_balance() {
        let (mut w, pl, h, fid) = fixture();
        let hh = AccountId::Households(w.player_polity_id.clone());
        let firm = AccountId::DomesticFirm(fid.clone());
        let owner = AccountId::NobleHouse(h.clone());
        let balances = |w: &WorldV2| {
            (
                w.ledger.balance(&hh),
                w.ledger.balance(&owner),
                w.ledger.balance(&firm),
            )
        };
        let before = balances(&w);
        invest(&mut w).unwrap();
        let after = balances(&w);
        assert_eq!(before.0 + before.1, after.0 + after.1);
        assert!(after.0 > before.0);
        assert_eq!(before.2, after.2);
        invest(&mut w).unwrap();
        assert_eq!(balances(&w), after);
        let amount = Milli::from_int(7);
        let remainder = pay(&mut w, &pl, &fid, amount).unwrap();
        assert_eq!(remainder, Milli(6300));
        assert_eq!(stats(&w, &h).1, Milli(700));
        assert!(pay(&mut w, &pl, &fid, amount).is_err());
        assert_eq!(balances(&w).1, after.1 + Milli(700));
        assert_eq!(balances(&w).2, after.2 - Milli(700));
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn no_purchases_from_governors_or_reserved_cash() {
        let (mut w, pl, h, _) = fixture();
        w.governance.houses.get_mut(&h).unwrap().tax_arrears = Milli::from_int(10000);
        invest(&mut w).unwrap();
        assert!(w.ledger.holdings.by_firm.is_empty());
        w.clock.day += 30;
        w.governance.houses.get_mut(&h).unwrap().tax_arrears = Milli::ZERO;
        w.governance.planets.get_mut(&pl).unwrap().governance = PlanetGovernance::AppointedGov {
            gov_id: "gov".into(),
            salary: Milli::ZERO,
            local_retention_bp: 3_500,
        };
        invest(&mut w).unwrap();
        assert!(w.ledger.holdings.by_firm.is_empty());
    }
}
