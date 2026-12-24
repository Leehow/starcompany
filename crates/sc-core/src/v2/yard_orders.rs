//! Clear prepaid input deliveries before opening new keels. Manual and
//! automatic builds use the same binding price and construction checks.
use super::quote_ship_build_jit;
use crate::v2::{locked_supply, types::*, vic3_economy as market};
use crate::{hooks::CoreError, milli::Milli};
use std::collections::BTreeMap;

const DOMESTIC: JitProcurementChannel = JitProcurementChannel::DomesticOnly;

fn free_cash(w: &WorldV2, c: &CorpState) -> Milli {
    let fixed = market::fixed_operating_costs(c, false).2;
    let protected = fixed
        + fixed
        + c.wages_payable
        + c.science.basic_monthly_budget
        + c.science.materials_monthly_budget;
    (w.ledger.balance(&AccountId::Corp(c.id.clone())) - protected).max(Milli::ZERO)
}

struct Order {
    id: String,
    blueprint: String,
    count: i64,
    months: i64,
    lots: Vec<String>,
    quote: ShipBuildQuoteV2,
}

fn backlog(w: &WorldV2, c: &CorpState) -> Vec<Order> {
    if c.receivership_active {
        return vec![];
    }
    let mut contracts: Vec<_> = w
        .contracts
        .procurements
        .values()
        .filter(|p| {
            p.seller_is_player_corp
                && p.seller_id == c.id
                && p.status == ProcurementStatus::Active
                && p.deadline_day >= w.clock.day
        })
        .collect();
    contracts.sort_by_key(|p| p.deadline_day);
    contracts
        .into_iter()
        .filter_map(|p| {
            let lots: Vec<_> = p
                .lots
                .iter()
                .filter(|l| {
                    l.status == DeliveryLotStatus::Queued
                        && l.build_job_id.is_none()
                        && l.delivered_ship_id.is_none()
                        && l.advance_released
                })
                .map(|l| l.lot_id.clone())
                .collect();
            let count = lots.len() as i64;
            let bp = c.blueprints.get(p.blueprint_id.as_ref()?)?;
            let berths = c.assembly_yards.get(&p.hull_class.yard_scale())?.berths as i64;
            if count == 0 || bp.hull_class != p.hull_class || !bp.specs.valid || berths == 0 {
                return None;
            }
            let quote = quote_ship_build_jit(w, &c.id, &bp.id, Some(&p.id), None, DOMESTIC);
            if quote.hq_blockaded || quote.material_lines.is_empty() {
                return None;
            }
            Some(Order {
                id: p.id.clone(),
                blueprint: bp.id.clone(),
                count,
                lots,
                months: (p.deadline_day - w.clock.day)
                    .div_ceil(DAYS_PER_MONTH_V2)
                    .max(1) as i64,
                quote,
            })
        })
        .collect()
}

/// Monthly outstanding volume and its cash-backed value. The same unrestricted
/// inventory and working capital cannot back two different awards.
pub(in crate::v2) fn contract_demand(
    w: &WorldV2,
    polity: &str,
) -> BTreeMap<String, (Milli, Milli)> {
    let mut totals = BTreeMap::new();
    let mut pool = w
        .ledger
        .balance(&AccountId::DomesticCorpPool(polity.into()));
    for c in w.corps.values().filter(|c| c.host_polity_id == polity) {
        let mut cash = free_cash(w, c);
        // Waiting jobs have already paid for their outstanding physical
        // requirements. Never charge their value against free cash again.
        for job in &c.shipyard_jobs {
            let bill = locked_supply::account(&job.id);
            if job.spot_replacement {
                for (res, &qty) in &job.materials_due {
                    let value =
                        market::mul_milli(qty, market::domestic_price(w, polity, res)).min(cash);
                    cash -= value;
                    let row = totals
                        .entry(res.clone())
                        .or_insert((Milli::ZERO, Milli::ZERO));
                    row.0 += qty;
                    row.1 += value;
                }
                continue;
            }
            if !w.ledger.balances.contains_key(&bill) {
                continue;
            }
            let mut funded = w.ledger.balance(&bill);
            for (res, &qty) in &job.materials_due {
                if qty <= Milli::ZERO {
                    continue;
                }
                let cost = market::mul_milli(qty, market::domestic_price(w, polity, res));
                let prepaid = cost.min(funded);
                funded -= prepaid;
                let support = (cost - prepaid).min(pool);
                pool -= support;
                let entry = totals
                    .entry(res.clone())
                    .or_insert((Milli::ZERO, Milli::ZERO));
                entry.0 += qty;
                entry.1 += prepaid + support;
            }
        }
        let mut available = BTreeMap::new();
        let owner = OwnerId::Corp(c.id.clone());
        let hq = LocationId::System(c.hq_system_id.clone());
        for order in backlog(w, c) {
            cash = (cash - order.quote.components_oem_surcharge).max(Milli::ZERO);
            for line in order.quote.material_lines {
                let res = line.resource_id;
                let key = ItemKey::resource(&res);
                let lien = w.assets.stock(&owner, &hq, &key, Some(&order.id));
                let free = available
                    .entry(res.clone())
                    .or_insert_with(|| w.assets.stock(&owner, &hq, &key, None));
                let due = (Milli(line.required_qty.raw().saturating_mul(order.count)) - lien)
                    .max(Milli::ZERO);
                let credit = due.min(*free);
                *free -= credit;
                let qty = Milli((due - credit).raw() / order.months);
                if qty <= Milli::ZERO {
                    continue;
                }
                let value =
                    market::mul_milli(qty, market::domestic_price(w, polity, &res)).min(cash);
                cash -= value;
                let entry = totals.entry(res).or_insert((Milli::ZERO, Milli::ZERO));
                entry.0 += qty;
                entry.1 += value;
            }
        }
    }
    totals
}

// The domestic market settles purchases immediately. materials_due contains
// only unpurchased inputs. Legacy saves have no frozen prices, so retain
// their original fixed-price contract instead of inventing a refund amount.
fn release_unfilled(
    w: &mut WorldV2,
    cid: &str,
    i: usize,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let c = &w.corps[cid];
    let j = &c.shipyard_jobs[i];
    if j.spot_replacement || j.materials_prepaid.is_empty() {
        return Ok(());
    }
    let mut refund = Milli::ZERO;
    for (res, qty) in &j.materials_due {
        let (Some(total), Some(cost)) =
            (j.materials_ordered.get(res), j.materials_prepaid.get(res))
        else {
            return Ok(());
        };
        if total.raw() <= 0 || qty > total {
            return Ok(());
        }
        refund += Milli(
            (i128::from(cost.raw()) * i128::from(qty.raw()) / i128::from(total.raw())) as i64,
        );
    }
    let id = j.id.clone();
    let bill = locked_supply::account(&id);
    let pool = AccountId::DomesticCorpPool(c.host_polity_id.clone());
    let paid = w.ledger.balance(&bill).min(refund);
    // Never create money to honour a price guarantee. If the contractor
    // cannot fund the refund, the original obligation stays in force.
    if !w.ledger.balances.contains_key(&bill) || w.ledger.balance(&pool) < refund - paid {
        return Ok(());
    }
    for (src, amt) in [(bill, paid), (pool, refund - paid)] {
        if amt > Milli::ZERO {
            w.ledger.transfer(
                src,
                AccountId::Corp(cid.into()),
                amt,
                format!("工单 {id} 未采购余料退款"),
                None,
            )?;
        }
    }
    locked_supply::finish(w, cid, &id)?;
    let c = w.corps.get_mut(cid).unwrap();
    c.monthly_cogs_acc -= refund;
    c.shipyard_jobs[i].bom_cost_paid -= refund;
    c.shipyard_jobs[i].spot_replacement = true;
    notes.push(format!(
        "工单 {id} 未采购余料已退款 {:.3}，自动转现货补购",
        refund.to_f64()
    ));
    Ok(())
}

pub(super) fn stage(w: &mut WorldV2, cid: &str, notes: &mut Vec<String>) -> Result<(), CoreError> {
    // Each delivery is consumed by its own job, never by free warehouse
    // stock. Progress is committed before requesting the next material.
    let mut waiting: Vec<_> = w.corps[cid]
        .shipyard_jobs
        .iter()
        .enumerate()
        .filter(|(_, j)| !j.materials_due.is_empty())
        .map(|(i, j)| (i, j.id.clone(), j.materials_due.clone()))
        .collect();
    // Original order date survives retries and save/load. An unavailable
    // material never stops other orders from accessing unrelated inventory.
    waiting.sort_by_key(|(i, id, _)| (w.corps[cid].shipyard_jobs[*i].keel_laid_day, id.clone()));
    for (i, job_id, due) in waiting {
        let age = w
            .clock
            .day
            .saturating_sub(w.corps[cid].shipyard_jobs[i].keel_laid_day);
        if age >= 2 * DAYS_PER_MONTH_V2 {
            release_unfilled(w, cid, i, notes)?;
        }
        let spot = w.corps[cid].shipyard_jobs[i].spot_replacement;
        for (res, qty) in due {
            let got = if spot {
                let cash = free_cash(w, &w.corps[cid]);
                let buyer = AccountId::Corp(cid.into());
                let before = w.ledger.balance(&buyer);
                let got = locked_supply::fill(w, cid, None, &res, qty, cash)?;
                let cost = before - w.ledger.balance(&buyer);
                let c = w.corps.get_mut(cid).unwrap();
                c.monthly_cogs_acc += cost;
                c.shipyard_jobs[i].bom_cost_paid += cost;
                if got > Milli::ZERO {
                    notes.push(format!(
                        "工单 {job_id} 现货补购 {res} {:.3}，支出 {:.3}",
                        got.to_f64(),
                        cost.to_f64()
                    ));
                }
                got
            } else {
                locked_supply::deliver(w, cid, &job_id, &res, qty)?
            };
            let outstanding = &mut w.corps.get_mut(cid).unwrap().shipyard_jobs[i].materials_due;
            if got >= qty {
                outstanding.remove(&res);
            } else if got > Milli::ZERO {
                outstanding.insert(res, qty - got);
            }
        }
        if w.corps[cid].shipyard_jobs[i].materials_due.is_empty() {
            if !spot {
                locked_supply::finish(w, cid, &job_id)?;
            }
            notes.push(format!("工单 {job_id} 的材料已全部到齐"));
        } else if age == DAYS_PER_MONTH_V2 && !spot {
            notes.push(format!("工单 {job_id} 余料延期，优先供货"));
        }
    }

    let buyer = AccountId::Corp(cid.into());
    for order in backlog(w, &w.corps[cid]) {
        for lot in &order.lots {
            // Requote after each keel, since each consumes real stock, cash
            // and a berth. The reserve is never offered to the supplier.
            let quote =
                quote_ship_build_jit(w, cid, &order.blueprint, Some(&order.id), None, DOMESTIC);
            let limit = free_cash(w, &w.corps[cid]);
            if !(quote.valid || quote.can_stage) || quote.grand_total_cash_due > limit {
                break;
            }
            let before = w.ledger.balance(&buyer);
            let receipt = super::start_ship_build_v2(
                w,
                cid,
                &order.blueprint,
                Some(&order.id),
                Some(lot),
                None,
                None,
                None,
                Some(DOMESTIC),
                Some(limit),
                Some(&quote.quote_hash),
            )?;
            let paid = before - w.ledger.balance(&buyer);
            if paid > Milli::ZERO {
                let counter = w.ledger.yard_batches.entry(cid.into()).or_default();
                counter.0 += 1;
                counter.1 += paid;
            }
            notes.push(receipt);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> WorldV2 {
        let mut w = crate::v2::engine::new_world_v2(
            "yard".into(),
            &GalaxySpec {
                map_seed: "yard".into(),
                empire_count: 2,
                ..Default::default()
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = w.player_corp_id.clone();
        let host = w.player_polity_id.clone();
        let bp = "bp_corvette_mk1";
        let s = w
            .corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .get_mut(bp)
            .unwrap();
        s.specs.material_bom = BTreeMap::from([("energy".into(), Milli::from_int(1))]);
        w.assets
            .add_stock(
                OwnerId::Market(host.clone()),
                LocationId::System(w.polities[&host].capital_system_id.clone()),
                ItemKey::resource("energy"),
                None,
                Milli::from_int(10),
            )
            .unwrap();
        w.contracts.procurements.insert(
            "order".into(),
            ProcurementContract {
                id: "order".into(),
                buyer_polity: host,
                seller_id: cid,
                seller_is_player_corp: true,
                blueprint_id: Some(bp.into()),
                hull_class: HullClass::Corvette,
                total_price: Milli::from_int(4000),
                tax_bp_at_award: 0,
                deadline_day: w.clock.day + DAYS_PER_MONTH_V2 * 2,
                is_requisition: false,
                status: ProcurementStatus::Active,
                lots: (0..3)
                    .map(|n| DeliveryLot {
                        lot_id: format!("lot{n}"),
                        contract_id: "order".into(),
                        unit_price: Milli::from_int(1000),
                        advance_released: true,
                        progress_released: true,
                        retention_released: true,
                        build_job_id: None,
                        delivered_ship_id: None,
                        status: if n == 0 {
                            DeliveryLotStatus::InProduction
                        } else {
                            DeliveryLotStatus::Queued
                        },
                    })
                    .collect(),
            },
        );
        w
    }
    #[test]
    fn staged_contract_deducts_running_keels_and_never_pays_twice() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let host = w.player_polity_id.clone();
        let acc = AccountId::Corp(cid.clone());
        let cash = w.ledger.balance(&acc);
        let before = w.ledger.cumulative_external_flow;
        assert_eq!(contract_demand(&w, &host)["energy"].0, Milli::from_int(1));
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let (count, paid) = w.ledger.yard_batches[&cid];
        assert_eq!(count, 2);
        assert_eq!(w.ledger.balance(&acc), cash - paid);
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 2);
        assert!(w.contracts.procurements["order"]
            .lots
            .iter()
            .all(|l| l.status == DeliveryLotStatus::InProduction));
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert!(contract_demand(&w, &host).is_empty());
        assert!(w.corps[&cid]
            .shipyard_jobs
            .iter()
            .all(|j| j.materials_due.is_empty()));
        assert_eq!(w.ledger.yard_batches[&cid], (count, paid));
        assert_eq!(w.ledger.balance(&acc), cash - paid);
        assert_eq!(w.ledger.cumulative_external_flow, before);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn single_queued_keel_starts_once() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        w.contracts
            .procurements
            .get_mut("order")
            .unwrap()
            .lots
            .drain(..2);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let cash = w.ledger.balance(&AccountId::Corp(cid.clone()));
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 1);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 1);
        assert_eq!(w.ledger.balance(&AccountId::Corp(cid)), cash);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn prepaid_missing_inputs_remain_in_demand_until_delivery() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        w.contracts
            .procurements
            .get_mut("order")
            .unwrap()
            .lots
            .drain(..2);
        let market = OwnerId::Market(id.clone());
        let loc = LocationId::System(w.polities[&id].capital_system_id.clone());
        let energy = ItemKey::resource("energy");
        let withheld = w.assets.stock(&market, &loc, &energy, None);
        w.assets
            .remove_stock(&market, &loc, &energy, None, withheld)
            .unwrap();
        for pl in w.galaxy.planets.values_mut() {
            if let Some(f) = pl.dev.firms.get_mut(&FirmSector::EnergyGrid) {
                f.output_inventory.remove("energy");
            }
        }
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let acc = AccountId::Corp(cid.clone());
        let cash = w.ledger.balance(&acc);
        let bill = locked_supply::account(&w.corps[&cid].shipyard_jobs[0].id);
        assert!(w.ledger.balance(&bill) > Milli::ZERO);
        assert_eq!(contract_demand(&w, &id)["energy"].0, Milli::from_int(1));
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(w.ledger.balance(&acc), cash);
        w.assets
            .add_stock(market, loc, energy, None, withheld)
            .unwrap();
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert!(contract_demand(&w, &id).is_empty());
        assert!(!w.ledger.balances.contains_key(&bill));
        assert_eq!(w.ledger.balance(&acc), cash);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn advance_procurement_preserves_reserves() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        w.corps.get_mut(&cid).unwrap().wages_payable =
            w.ledger.balance(&AccountId::Corp(cid.clone()));
        let before = w.ledger.tx_count;
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(before, w.ledger.tx_count);
        assert!(!w.ledger.yard_batches.contains_key(&cid));
    }
    #[test]
    fn partial_refund_survives_reload_and_spot_fills_only_the_gap() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cash = AccountId::Corp(cid.clone());
        w.contracts
            .procurements
            .get_mut("order")
            .unwrap()
            .lots
            .drain(..2);
        let market = OwnerId::Market(id.clone());
        let loc = LocationId::System(w.polities[&id].capital_system_id.clone());
        let energy = ItemKey::resource("energy");
        let withheld = w.assets.stock(&market, &loc, &energy, None) - Milli(500);
        w.assets
            .remove_stock(&market, &loc, &energy, None, withheld)
            .unwrap();
        for pl in w.galaxy.planets.values_mut() {
            if let Some(f) = pl.dev.firms.get_mut(&FirmSector::EnergyGrid) {
                f.output_inventory.remove("energy");
            }
        }
        let before = w.ledger.balance(&cash);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let paid = w.ledger.balance(&cash);
        w.clock.day += DAYS_PER_MONTH_V2;
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let job = &w.corps[&cid].shipyard_jobs[0];
        assert_eq!(job.materials_due["energy"], Milli(500));
        assert!(!job.spot_replacement);
        let refund = Milli(job.materials_prepaid["energy"].raw() / 2);
        assert!(refund > Milli::ZERO);
        assert_eq!(paid, w.ledger.balance(&cash));
        w.clock.day += DAYS_PER_MONTH_V2;
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(paid + refund, w.ledger.balance(&cash));
        let job = &mut w.corps.get_mut(&cid).unwrap().shipyard_jobs[0];
        *job = serde_json::from_slice(&serde_json::to_vec(&*job).unwrap()).unwrap();
        assert!(job.spot_replacement);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(paid + refund, w.ledger.balance(&cash));
        w.assets
            .add_stock(market.clone(), loc.clone(), energy.clone(), None, withheld)
            .unwrap();
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let job = &w.corps[&cid].shipyard_jobs[0];
        assert!(job.materials_due.is_empty());
        assert_eq!(
            w.assets.stock(&market, &loc, &energy, None),
            withheld - Milli(500)
        );
        assert_eq!(before - w.ledger.balance(&cash), job.bom_cost_paid);
        w.ledger.verify_invariants().unwrap();
    }
}
