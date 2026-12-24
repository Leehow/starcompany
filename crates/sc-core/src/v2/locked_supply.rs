//! A materials contractor bears the price risk after a fixed-price sale.
//! One paid bill funds one account. The caller owns the delivery schedule
//! and credits the warehouse only for the quantity returned here.
use super::{corporate_market, military, types::*};
use crate::{hooks::CoreError, milli::Milli};

pub(super) fn account(order: &str) -> AccountId {
    AccountId::NpcEco(format!("materials_contract:{order}"))
}

pub(super) fn deliver(
    w: &mut WorldV2,
    cid: &str,
    order: &str,
    res: &str,
    qty: Milli,
) -> Result<Milli, CoreError> {
    if !w.ledger.balances.contains_key(&account(order)) {
        return Ok(Milli::ZERO);
    }
    fill(w, cid, Some(order), res, qty, Milli::ZERO)
}

// A cancelled contractor cannot draw on the yard or the buffer pool.
// Replacement orders pay reachable sellers directly for actual spot fills.
pub(super) fn fill(
    w: &mut WorldV2,
    cid: &str,
    order: Option<&str>,
    res: &str,
    qty: Milli,
    cash: Milli,
) -> Result<Milli, CoreError> {
    if qty <= Milli::ZERO {
        return Ok(Milli::ZERO);
    }
    let corp = w
        .corps
        .get(cid)
        .ok_or_else(|| CoreError::InvalidAction("采购企业不存在".into()))?;
    let id = corp.host_polity_id.clone();
    let hq = &corp.hq_system_id;
    if w.galaxy
        .systems
        .get(hq)
        .is_none_or(|s| s.occupied_by.is_some() || s.blockaded_days > 0)
        || military::hostile_fleet_systems_for(w, &id).contains(hq)
    {
        return Ok(Milli::ZERO);
    }
    let Some(dest) = w
        .galaxy
        .planets
        .values()
        .find(|p| {
            p.system_id == *hq
                && p.owner_polity.as_deref() == Some(id.as_str())
                && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.id.clone())
    else {
        return Ok(Milli::ZERO);
    };
    let Some(sector) = corporate_market::sector_for_commodity(res) else {
        return Ok(Milli::ZERO);
    };
    let prior: Vec<_> = w
        .galaxy
        .planets
        .values()
        .filter(|p| p.owner_polity.as_deref() == Some(&id))
        .filter_map(|p| {
            let f = p.dev.firms.get(&sector)?;
            Some((
                p.id.clone(),
                f.last_sales_volume,
                f.last_revenue,
                f.last_input_cost,
            ))
        })
        .collect();
    let mut delivered = Milli::ZERO;
    // The pool owns the capital buffer. Its own cash may subsidise another
    // manufacturer's invoice, never a zero-cost purchase from itself.
    let payers = match order {
        Some(job) => vec![
            (account(job), true),
            (AccountId::DomesticCorpPool(id.clone()), false),
        ],
        None => vec![(AccountId::Corp(cid.into()), true)],
    };
    for (payer, buffer) in payers {
        let budget = if order.is_some() {
            w.ledger.balance(&payer)
        } else {
            cash
        };
        if delivered >= qty {
            break;
        }
        if budget <= Milli::ZERO {
            continue;
        }
        let fill = corporate_market::execute_domestic_fill(
            w,
            &id,
            &dest,
            &payer,
            res,
            qty - delivered,
            budget,
            false,
            None,
            buffer,
        )?;
        delivered += fill.qty_filled;
    }
    // These are daily deliveries outside market clearing. Carry their
    // realised sales into the next tax period without charging anyone again.
    for (pid, volume, revenue, cogs) in prior {
        let f = w
            .galaxy
            .planets
            .get_mut(&pid)
            .unwrap()
            .dev
            .firms
            .get_mut(&sector)
            .unwrap();
        if f.last_sales_volume == volume {
            continue;
        }
        let sale = w
            .ledger
            .mobilization
            .entry(id.clone())
            .or_default()
            .pending_sales
            .entry(f.id.clone())
            .or_default();
        sale.0 += f.last_sales_volume - volume;
        sale.1 += f.last_revenue - revenue;
        sale.2 += f.last_input_cost - cogs;
        f.last_sales_volume = volume;
        f.last_revenue = revenue;
        f.last_input_cost = cogs;
    }
    if let Some(m) = w.markets.domestic.get_mut(&id) {
        *m.monthly_demand.entry(res.into()).or_default() += delivered;
    }
    Ok(delivered)
}

pub(super) fn finish(w: &mut WorldV2, cid: &str, order: &str) -> Result<(), CoreError> {
    let id = &w
        .corps
        .get(cid)
        .ok_or_else(|| CoreError::InvalidAction("采购企业不存在".into()))?
        .host_polity_id;
    let bill = account(order);
    let profit = w.ledger.balance(&bill);
    let sector = FirmSector::HeavyAlloy;
    let rate = w.polities[id]
        .fiscal
        .sector_tax_bp
        .get(&sector)
        .copied()
        .unwrap_or_else(|| sector.default_tax_bp());
    let tax = profit.mul_bp_floor(i64::from(rate));
    // Daily completions use the same accrued tax account as yard jobs.
    w.ledger.transfer(
        bill.clone(),
        AccountId::NpcEco(format!("yard_profit_tax:{id}")),
        tax,
        "材料总包利润税",
        None,
    )?;
    w.ledger.transfer(
        bill.clone(),
        AccountId::Households(id.clone()),
        profit - tax,
        "材料总包税后分红",
        None,
    )?;
    w.ledger.close_account(&bill)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_price_uses_an_isolated_order_and_real_suppliers() {
        let mut w = super::super::engine::new_world_v2(
            "locked".into(),
            &GalaxySpec {
                map_seed: "locked".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = w.player_corp_id.clone();
        let corp = AccountId::Corp(cid.clone());
        let id = w.player_polity_id.clone();
        let sys = w.polities[&id].capital_system_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        let res = "alloys";
        let seller = &w.galaxy.planets[&pid].dev.firms[&FirmSector::HeavyAlloy];
        let fid = seller.id.clone();
        let inventory = seller.output_inventory[res];
        let supplier = AccountId::DomesticFirm(fid.clone());
        let pool = AccountId::DomesticCorpPool(id.clone());
        let available = w.ledger.balance(&pool);
        let revenue = w.ledger.balance(&supplier);
        let q = Milli::from_int(1);
        assert!(inventory >= q);
        assert_eq!(
            deliver(&mut w, &cid, "unpaid", res, q).unwrap(),
            Milli::ZERO
        );
        for (order, amount) in [("a", Milli(1)), ("b", Milli::from_int(100))] {
            w.ledger
                .transfer(corp.clone(), account(order), amount, "prepaid", None)
                .unwrap();
        }
        let cash = w.ledger.balance(&corp);
        w.galaxy.systems.get_mut(&sys).unwrap().blockaded_days = 1;
        assert_eq!(deliver(&mut w, &cid, "a", res, q).unwrap(), Milli::ZERO);
        w.galaxy.systems.get_mut(&sys).unwrap().blockaded_days = 0;
        assert_eq!(deliver(&mut w, &cid, "a", res, q).unwrap(), q);
        assert_eq!(w.ledger.balance(&account("b")), Milli::from_int(100));
        assert!(w.ledger.balance(&pool) < available);
        assert!(w.ledger.balance(&supplier) > revenue);
        assert_eq!(
            w.galaxy.planets[&pid].dev.firms[&FirmSector::HeavyAlloy].output_inventory[res],
            inventory - q
        );
        assert_eq!(w.ledger.mobilization[&id].pending_sales[&fid].0, q);
        finish(&mut w, &cid, "a").unwrap();
        assert_eq!(deliver(&mut w, &cid, "a", res, q).unwrap(), Milli::ZERO);
        assert_eq!(deliver(&mut w, &cid, "b", res, q).unwrap(), q);
        finish(&mut w, &cid, "b").unwrap();
        assert_eq!(w.ledger.balance(&account("b")), Milli::ZERO);
        assert_eq!(w.ledger.balance(&corp), cash);
        w.ledger.verify_invariants().unwrap();
    }
}
