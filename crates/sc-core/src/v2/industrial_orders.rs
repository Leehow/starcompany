//! Paid, lot-specific WIP for multi-month public yard orders.
use super::{
    corporate_market::{execute_domestic_fill, FillSummary},
    types::*,
    vic3_economy::{domestic_price, mul_milli},
};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Work {
    pub paid: Milli,
    pub stock: BTreeMap<String, Milli>,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Book {
    pub lots: BTreeMap<String, Work>,
    pub batches: u64,
    pub spent: Milli,
    pub delivered: u64,
}
pub(super) fn physical(w: &WorldV2, p: &ProcurementContract) -> bool {
    let min_days = w
        .data()
        .i64_at(
            "/shipbuilding/workshops_and_yards/public_yard_wip/min_delivery_days_over_month",
            DAYS_PER_MONTH_V2 as i64,
        )
        .max(0) as u64;
    !p.seller_is_player_corp
        && p.status == ProcurementStatus::Active
        && w.contracts
            .tenders
            .get(&p.id)
            .is_some_and(|t| t.npc_anchor.delivery_days_per_ship as u64 > min_days)
        && w.polities
            .get(super::contracts::producer(p))
            .and_then(|pol| w.galaxy.planets.get(&pol.capital_planet_id))
            .is_some_and(|pl| !pl.dev.firms.is_empty())
}

fn eval_public_yard_lot_line(
    w: &WorldV2,
    months: i64,
    cash: Milli,
    total_missing_value: i64,
    line_value: Milli,
    line_qty: Milli,
) -> (Milli, Milli, Milli) {
    let m = months.max(1);
    let tot = total_missing_value.max(1);
    let ctx = serde_json::json!({
        "months": m,
        "cash_milli": cash.raw(),
        "total_missing_value_milli": tot,
        "line_value_milli": line_value.raw(),
        "line_qty_milli": line_qty.raw(),
    });
    let val = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "shipbuilding/workshops_and_quotes.lua",
        "compute_public_yard_lot_demand",
        &ctx,
    )
    .expect("workshops_and_quotes.lua::compute_public_yard_lot_demand must evaluate cleanly");
    let dq = val
        .get("demand_qty_milli")
        .and_then(|v| v.as_i64())
        .expect("compute_public_yard_lot_demand missing demand_qty_milli");
    let dv = val
        .get("demand_value_milli")
        .and_then(|v| v.as_i64())
        .expect("compute_public_yard_lot_demand missing demand_value_milli");
    let rq = val
        .get("stage_request_qty_milli")
        .and_then(|v| v.as_i64())
        .expect("compute_public_yard_lot_demand missing stage_request_qty_milli");
    (Milli(dq), Milli(dv), Milli(rq))
}

struct Plan {
    lot: String,
    account: AccountId,
    months: i64,
    cash: Milli,
    missing: BTreeMap<String, Milli>,
}

fn plans(w: &WorldV2, id: &str) -> Vec<Plan> {
    let min_months = w
        .data()
        .i64_at(
            "/shipbuilding/workshops_and_yards/public_yard_wip/min_smoothing_months",
            1,
        )
        .max(1);
    let mut result = Vec::new();
    for p in w
        .contracts
        .procurements
        .values()
        .filter(|p| super::contracts::producer(p) == id && physical(w, p))
    {
        let anchor = &w.contracts.tenders[&p.id].npc_anchor;
        for (i, l) in p.lots.iter().enumerate() {
            if !matches!(l.status, DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction) {
                continue;
            }
            let due = p.deadline_day.saturating_sub(
                (p.lots.len() - 1 - i) as u64 * anchor.delivery_days_per_ship as u64,
            );
            let months = (due
                .saturating_sub(w.clock.day)
                .div_ceil(DAYS_PER_MONTH_V2) as i64)
                .max(min_months);
            let work = w
                .ledger
                .industry
                .get(id)
                .and_then(|b| b.lots.get(&l.lot_id))
                .cloned()
                .unwrap_or_default();
            if work.stock.is_empty()
                && super::buyers::stock_offer(w, id, &anchor.specs, l.unit_price).is_some()
            {
                continue;
            }
            let missing = anchor
                .specs
                .material_bom
                .iter()
                .filter_map(|(r, q)| {
                    let n = *q - work.stock.get(r).copied().unwrap_or_default();
                    (n > Milli::ZERO).then(|| (r.clone(), n))
                })
                .collect();
            // The seller receives the full price at award. Materials already
            // purchased for this lot (and any 2A statutory royalty) may not consume its budget a second time.
            let account = AccountId::NpcEco(p.seller_id.clone());
            // --- [p4b-regional-yards] ---
            let net_unit =
                super::regional_shipyards::lot_net_budget_after_royalty(w, &p.id, &l.lot_id, l.unit_price);
            let cash = (net_unit - work.paid)
                .max(Milli::ZERO)
                .min(w.ledger.balance(&account));
            result.push(Plan {
                lot: l.lot_id.clone(),
                account,
                months,
                cash,
                missing,
            });
        }
    }
    result
}

pub(super) fn contract_demand(w: &WorldV2, id: &str) -> BTreeMap<String, (Milli, Milli)> {
    let mut demand = BTreeMap::new();
    for p in plans(w, id) {
        if p.cash <= Milli::ZERO {
            continue;
        }
        let total = p
            .missing
            .iter()
            .map(|(r, q)| mul_milli(*q, domestic_price(w, id, r)).raw())
            .sum::<i64>()
            .max(1);
        for (r, q) in p.missing {
            let value = mul_milli(q, domestic_price(w, id, &r));
            let (d_qty, share, _) = eval_public_yard_lot_line(w, p.months, p.cash, total, value, q);
            let pair = demand.entry(r).or_insert((Milli::ZERO, Milli::ZERO));
            pair.0 += d_qty;
            pair.1 += share;
        }
    }
    demand
}

pub(super) fn stage(
    w: &mut WorldV2,
    id: &str,
    mut record: impl FnMut(&str, Milli, &FillSummary),
) -> Result<(), CoreError> {
    let Some(dest) = w.polities.get(id).map(|pol| pol.capital_planet_id.clone()) else {
        return Ok(());
    };
    for p in plans(w, id) {
        let mut cash = p.cash.min(w.ledger.balance(&p.account));
        let mut batch = Milli::ZERO;
        for (r, q) in p.missing {
            cash = cash.min(w.ledger.balance(&p.account));
            if cash <= Milli::ZERO {
                break;
            }
            let (_, _, request) =
                eval_public_yard_lot_line(w, p.months, cash, 1, Milli::ZERO, q);
            let fill = execute_domestic_fill(
                w, id, &dest, &p.account, &r, request, cash, false, None, true,
            )?;
            record(&r, request, &fill);
            if fill.qty_filled <= Milli::ZERO {
                continue;
            }
            let lot = w
                .ledger
                .industry
                .entry(id.into())
                .or_default()
                .lots
                .entry(p.lot.clone())
                .or_default();
            *lot.stock.entry(r).or_default() += fill.qty_filled;
            lot.paid += fill.total_spent;
            cash -= fill.total_spent;
            batch += fill.total_spent;
        }
        if batch > Milli::ZERO {
            let book = w.ledger.industry.entry(id.into()).or_default();
            book.batches += 1;
            book.spent += batch;
        }
    }
    Ok(())
}
