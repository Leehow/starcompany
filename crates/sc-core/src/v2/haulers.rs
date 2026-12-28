//! A domestic carrier has its own cash, receipts, orders and delivered hulls.
//! The initial common capacity is unchanged. Only delivered assets add slots.
use super::{buyers, corporate_market, mobilization, types::*};
use crate::{hooks::CoreError, milli::Milli};
use rayon::prelude::*;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Carrier {
    pub(super) saturated: bool,
    pub(super) revenue: Milli,
    pub(super) earning_months: u32,
    pub(super) purchased: u32,
    pub(super) from_player: u32,
    closing: Milli,
    prior_profit: Milli,
    peak_months: u32,
    pub(super) prepaid_job: Option<String>,
    order: Option<Order>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Order {
    specs: FrozenShipSpecs,
    missing: BTreeMap<String, Milli>,
    ready: Option<u64>,
    // Old saves may contain partially assembled orders paid directly by
    // the carrier. Only their outstanding materials and labour need funding.
    #[serde(default)]
    prepaid: Milli,
}

impl Carrier {
    pub fn ordered(&self) -> bool {
        self.prepaid_job.is_some() || self.order
            .as_ref()
            .is_some_and(|o| o.prepaid > Milli::ZERO || o.ready.is_some())
    }
}

pub fn account(id: &str) -> AccountId {
    AccountId::NpcEco(format!("carrier:{id}"))
}
fn assembly_account(id: &str) -> AccountId {
    AccountId::NpcEco(format!("freighter_yard:{id}"))
}

fn quote_assembly_raw_cost(
    w: &WorldV2,
    id: &str,
    missing: &BTreeMap<String, Milli>,
    labor: Milli,
) -> Milli {
    let cap = &w.galaxy.planets[&w.polities[id].capital_planet_id];
    missing.iter().fold(labor, |sum, (res, qty)| {
        let market = super::vic3_economy::domestic_price(w, id, res);
        let ask = crate::v2::corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), res)
            .and_then(|sec| cap.dev.firms.get(&sec))
            .map_or(market, |f| corporate_market::firm_ask_price(w, f, res, id));
        sum + super::vic3_economy::mul_milli(*qty, market.max(ask))
    })
}

fn quote_assembly(w: &WorldV2, id: &str, missing: &BTreeMap<String, Milli>, labor: Milli) -> Milli {
    let cost = quote_assembly_raw_cost(w, id, missing, labor);
    let margin_bp = w
        .data()
        .i64_at("/economy/finance_contracts_supply/haulers/contractor_margin_bp", 12_000);
    cost.mul_bp(margin_bp)
}

fn pay_assembly(w: &mut WorldV2, id: &str, price: Milli) -> Result<(), CoreError> {
    w.ledger.transfer(
        account(id),
        assembly_account(id),
        price,
        "星区联运货船总装委托全款",
        None,
    )
}

pub fn owner(id: &str) -> OwnerId {
    OwnerId::NpcEco(format!("carrier:{id}"))
}

// Commit payment and the exact build together. A failed JIT reservation must
// leave neither a debit nor a partially funded job behind.
fn commission(w: &mut WorldV2, id: &str, cid: &str, bp_id: &str, price: Milli) -> Option<String> {
    if price.raw() < 0 || w.ledger.balance(&account(id)) < price {
        return None;
    }
    {
        let yard = w.corps.get(cid)?;
        let bp = yard.blueprints.get(bp_id)?;
        if !bp.specs.valid {
            return None;
        }
        let scale = bp.hull_class.yard_scale();
        if !yard.assembly_yards.is_empty() {
            let berths = yard.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
            let busy_on_scale = yard
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                .count() as u32;
            if berths == 0 || busy_on_scale >= berths {
                return None;
            }
        }
        if yard.shipyard_jobs.iter().any(|j| {
            j.contract_id.is_none()
                && j.house_deal_id.is_none()
                && j.blueprint_id == bp_id
                && !j.materials_due.is_empty()
        }) || super::buyers::unsold(w, cid, bp.hull_class)
        {
            return None;
        }
        if !yard.workshops.is_empty() && !yard.assembly_yards.is_empty() {
            let pre_q = super::corp_industry::quote_with_advance(
                w,
                cid,
                bp_id,
                None,
                Some("export"),
                JitProcurementChannel::AutoCheapest,
                price,
            );
            if (!pre_q.valid && !pre_q.can_stage) || pre_q.grand_total_cash_due > price {
                return None;
            }
        }
    }

    let mut next = w.clone();
    let jobs_before = next.corps.get(cid)?.shipyard_jobs.len();
    next.ledger
        .transfer(
            account(id),
            AccountId::Corp(cid.into()),
            price,
            "航运公司订造货船 · 一次付清",
            None,
        )
        .ok()?;
    super::corp_industry::start_ship_build_v2(
        &mut next,
        cid,
        bp_id,
        None,
        None,
        None,
        Some("export"),
        None,
        Some(JitProcurementChannel::AutoCheapest),
        Some(price),
        None,
    )
    .ok()?;
    let yard = next.corps.get_mut(cid)?;
    // `start_ship_build_v2` may stage a component workshop batch (`can_stage`) without creating a new
    // shipyard assembly job yet; never hijack a pre-existing unrelated job in `yard.shipyard_jobs`!
    if yard.shipyard_jobs.len() <= jobs_before {
        return None;
    }
    let job = yard.shipyard_jobs.last_mut()?;
    job.deployment_mode = "carrier_prepaid".into();
    let key = job.id.clone();
    yard.monthly_revenue_acc += price;
    *w = next;
    Some(key)
}

#[derive(Clone, Debug)]
pub(super) struct PrecomputedHaulerMonthInput {
    opening: Milli,
    closing: Milli,
    prior_profit: Milli,
    ind_tax_bp: u16,
    specs: FrozenShipSpecs,
    yard_quote: Option<(String, String, i64, Milli, bool)>,
    raw_contractor_cost: Milli,
    initial_waterfall_wf: Option<serde_json::Value>,
}

thread_local! {
    static PRECOMPUTED_HAULER_MONTH_INPUTS: RefCell<Option<BTreeMap<String, PrecomputedHaulerMonthInput>>> =
        const { RefCell::new(None) };
}

pub(super) struct PrecomputedHaulerScopeGuard {
    prev: Option<BTreeMap<String, PrecomputedHaulerMonthInput>>,
}

impl Drop for PrecomputedHaulerScopeGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        PRECOMPUTED_HAULER_MONTH_INPUTS.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

pub(super) fn install_precomputed_hauler_month_inputs(
    inputs: BTreeMap<String, PrecomputedHaulerMonthInput>,
) -> PrecomputedHaulerScopeGuard {
    let prev = PRECOMPUTED_HAULER_MONTH_INPUTS.with(|cell| cell.borrow_mut().replace(inputs));
    PrecomputedHaulerScopeGuard { prev }
}

pub(super) fn invalidate_precomputed_hauler_month_inputs() {
    PRECOMPUTED_HAULER_MONTH_INPUTS.with(|cell| {
        if let Some(map) = cell.borrow_mut().as_mut() {
            map.clear();
        }
    });
}

fn take_precomputed_hauler_month_input(id: &str) -> Option<PrecomputedHaulerMonthInput> {
    PRECOMPUTED_HAULER_MONTH_INPUTS.with(|cell| {
        cell.borrow_mut()
            .as_mut()
            .and_then(|map| map.remove(id))
    })
}

pub(super) fn precompute_hauler_month_inputs(
    w: &WorldV2,
    polity_ids: &[String],
) -> BTreeMap<String, PrecomputedHaulerMonthInput> {
    if polity_ids.is_empty() {
        return BTreeMap::new();
    }
    let rules_data = w.data_arc();
    let wage_per_hr = rules_data.i64_at(
        "/economy/finance_contracts_supply/haulers/labor_wage_per_hour_milli",
        16,
    );
    let std_specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(
        &rules_data,
        HullClass::Freighter,
        1,
        1,
        1,
        0,
        "proc_standard",
    );
    let std_labor = Milli(std_specs.labor_hours as i64 * wage_per_hr);
    let daily_tok = crate::v2::policy_host::DailyPhaseToken::capture();

    let compute_one = |id: &String| -> Option<(String, PrecomputedHaulerMonthInput)> {
        daily_tok.run(|| {
            let pol = w.polities.get(id)?;
            let cap_pl = w.galaxy.planets.get(&pol.capital_planet_id)?;
            let ind_tax_bp = cap_pl.tax.industry_tax_bp;
            let opening = w.ledger.balance(&account(id));
            let (closing, prior_profit) = w
                .ledger
                .mobilization
                .get(id)
                .map(|b| (b.carrier.closing, b.carrier.prior_profit))
                .unwrap_or((Milli::ZERO, Milli::ZERO));
            let yard_quote = resolve_player_freighter_quote_with_data(w, &rules_data, id);
            let quote = yard_quote.as_ref().map_or(Milli::ZERO, |q| q.3);
            let raw_contractor_cost =
                quote_assembly_raw_cost(w, id, &std_specs.material_bom, std_labor);
            let initial_waterfall_wf = crate::v2::policy_host::eval_data_lua_policy(
                &rules_data,
                "economy/finance_and_contracts.lua",
                "evaluate_hauler_economics",
                &serde_json::json!({
                    "mode": "monthly_waterfall",
                    "opening_milli": opening.raw(),
                    "closing_milli": closing.raw(),
                    "capital_industry_tax_bp": ind_tax_bp,
                    "prior_profit_milli": prior_profit.raw(),
                    "player_quote_milli": quote.raw(),
                    "contractor_cost_raw_milli": raw_contractor_cost.raw(),
                    "std_estimated_cost_milli": std_specs.estimated_cost.raw(),
                }),
            )
            .ok();
            Some((
                id.clone(),
                PrecomputedHaulerMonthInput {
                    opening,
                    closing,
                    prior_profit,
                    ind_tax_bp,
                    specs: std_specs.clone(),
                    yard_quote,
                    raw_contractor_cost,
                    initial_waterfall_wf,
                },
            ))
        })
    };

    let entries: Vec<(String, PrecomputedHaulerMonthInput)> = if polity_ids.len() >= 2 {
        polity_ids.par_iter().filter_map(compute_one).collect()
    } else {
        polity_ids.iter().filter_map(compute_one).collect()
    };
    entries.into_iter().collect()
}

fn resolve_player_freighter_quote_with_data(
    w: &WorldV2,
    data: &Arc<CompiledV2Data>,
    id: &str,
) -> Option<(String, String, i64, Milli, bool)> {
    let default_bp_id = data.str_at(
        "/economy/finance_contracts_supply/haulers/default_freighter_blueprint_id",
        "bp_freighter_mk1",
    );
    let probe_cr = data.i64_at(
        "/economy/finance_contracts_supply/haulers/player_quote_advance_probe_cr",
        1_000_000,
    );
    let yard = w.corps.values().find(|y| y.host_polity_id == id)?;
    let bp = yard
        .blueprints
        .get(default_bp_id)
        .filter(|b| b.specs.valid && super::ship_blocks::blueprint_capabilities(b).can_haul)
        .or_else(|| {
            yard.blueprints
                .values()
                .filter(|b| b.specs.valid && super::ship_blocks::blueprint_capabilities(b).can_haul)
                .min_by(|a, b| {
                    a.specs
                        .estimated_cost
                        .cmp(&b.specs.estimated_cost)
                        .then_with(|| a.id.cmp(&b.id))
                })
        })?;
    let advance_probe = Milli::from_int(probe_cr);
    let q_auto = super::corp_industry::quote_with_advance(
        w,
        &yard.id,
        &bp.id,
        None,
        Some("export"),
        JitProcurementChannel::AutoCheapest,
        advance_probe,
    );
    let q_dom = super::corp_industry::quote_with_advance(
        w,
        &yard.id,
        &bp.id,
        None,
        Some("export"),
        JitProcurementChannel::DomesticOnly,
        advance_probe,
    );
    let jit_due = q_auto.grand_total_cash_due.max(q_dom.grand_total_cash_due);
    let quote_val = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "economy/finance_and_contracts.lua",
        "evaluate_hauler_economics",
        &serde_json::json!({
            "mode": "player_quote",
            "jit_due_milli": jit_due.raw(),
            "labor_hours": bp.specs.labor_hours,
            "estimated_cost_milli": bp.specs.estimated_cost.raw(),
        }),
    )
    .ok()
    .and_then(|v| v["quote_milli"].as_i64())
    .unwrap_or(0);
    let quote = Milli(quote_val);
    let yard_can_accept = quote > Milli::ZERO && q_auto.valid;
    Some((
        yard.id.clone(),
        bp.id.clone(),
        bp.specs.cargo_cap_milli,
        quote,
        yard_can_accept,
    ))
}

#[cfg(test)]
fn resolve_player_freighter_quote(
    w: &WorldV2,
    id: &str,
) -> Option<(String, String, i64, Milli, bool)> {
    let data = w.data_arc();
    resolve_player_freighter_quote_with_data(w, &data, id)
}

// A marginal ship competes with the current return on domestic bonds. Estimate
// a conservative contribution, never more than today's whole route earnings.
fn pays_back(w: &WorldV2, id: &str, profit: Milli, cargo: i64, price: Milli) -> bool {
    let cap = mobilization::capacity(w, id).raw();
    crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_hauler_economics",
        &serde_json::json!({
            "mode": "pays_back",
            "profit_milli": profit.raw(),
            "cargo_milli": cargo,
            "cap_milli": cap,
            "price_milli": price.raw(),
            "bond_coupon_bp": w.rules_cfg.bond_coupon_bp,
        }),
    )
    .ok()
    .and_then(|v| v["pays_back"].as_bool())
    .unwrap_or(false)
}

pub(super) fn settle(w: &mut WorldV2, id: &str) -> Result<(), CoreError> {
    let pre = take_precomputed_hauler_month_input(id);
    settle_with_precomputed(w, id, pre)
}

pub(super) fn settle_with_precomputed(
    w: &mut WorldV2,
    id: &str,
    precomputed: Option<PrecomputedHaulerMonthInput>,
) -> Result<(), CoreError> {
    let mut c = std::mem::take(&mut w.ledger.mobilization.entry(id.into()).or_default().carrier);
    let result = settle_inner(w, id, &mut c, precomputed);
    c.closing = w.ledger.balance(&account(id));
    let book = w.ledger.mobilization.get_mut(id).unwrap();
    c.saturated |= book.carrier.saturated;
    book.carrier = c;
    result
}
fn settle_inner(
    w: &mut WorldV2,
    id: &str,
    c: &mut Carrier,
    precomputed: Option<PrecomputedHaulerMonthInput>,
) -> Result<(), CoreError> {
    let rules_data = w.data_arc();
    let acc = account(id);
    let opening = w.ledger.balance(&acc);
    let (wage_per_hr, min_peak_buy, home_priority_months) = {
        let data = w.data();
        (
            data.i64_at("/economy/finance_contracts_supply/haulers/labor_wage_per_hour_milli", 16),
            data.u32_at("/economy/finance_contracts_supply/haulers/min_peak_months_to_buy", 2),
            data.u32_at(
                "/economy/finance_contracts_supply/haulers/home_yard_priority_peak_months",
                4,
            ),
        )
    };
    let ind_tax_bp = w.galaxy.planets[&w.polities[id].capital_planet_id]
        .tax
        .industry_tax_bp;
    let usable_pre = precomputed.filter(|p| {
        p.opening == opening
            && p.closing == c.closing
            && p.prior_profit == c.prior_profit
            && p.ind_tax_bp == ind_tax_bp
    });
    let (specs, yard_quote, quote, raw_contractor_cost, wf) = if let Some(pre) = usable_pre {
        let q = pre.yard_quote.as_ref().map_or(Milli::ZERO, |yq| yq.3);
        let wf = match pre.initial_waterfall_wf {
            Some(v) => v,
            None => crate::v2::policy_host::eval_data_lua_policy(
                &rules_data,
                "economy/finance_and_contracts.lua",
                "evaluate_hauler_economics",
                &serde_json::json!({
                    "mode": "monthly_waterfall",
                    "opening_milli": opening.raw(),
                    "closing_milli": c.closing.raw(),
                    "capital_industry_tax_bp": ind_tax_bp,
                    "prior_profit_milli": c.prior_profit.raw(),
                    "player_quote_milli": q.raw(),
                    "contractor_cost_raw_milli": pre.raw_contractor_cost.raw(),
                    "std_estimated_cost_milli": pre.specs.estimated_cost.raw(),
                }),
            )?,
        };
        (
            pre.specs,
            pre.yard_quote,
            q,
            pre.raw_contractor_cost,
            wf,
        )
    } else {
        let specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(
            &rules_data,
            HullClass::Freighter,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        let yard_quote = resolve_player_freighter_quote_with_data(w, &rules_data, id);
        let quote = yard_quote.as_ref().map_or(Milli::ZERO, |q| q.3);
        let labor = Milli(specs.labor_hours as i64 * wage_per_hr);
        let raw_contractor_cost = quote_assembly_raw_cost(w, id, &specs.material_bom, labor);
        let wf = crate::v2::policy_host::eval_data_lua_policy(
            &rules_data,
            "economy/finance_and_contracts.lua",
            "evaluate_hauler_economics",
            &serde_json::json!({
                "mode": "monthly_waterfall",
                "opening_milli": opening.raw(),
                "closing_milli": c.closing.raw(),
                "capital_industry_tax_bp": ind_tax_bp,
                "prior_profit_milli": c.prior_profit.raw(),
                "player_quote_milli": quote.raw(),
                "contractor_cost_raw_milli": raw_contractor_cost.raw(),
                "std_estimated_cost_milli": specs.estimated_cost.raw(),
            }),
        )?;
        (specs, yard_quote, quote, raw_contractor_cost, wf)
    };

    c.revenue = Milli(wf["revenue_milli"].as_i64().unwrap_or(0));
    c.earning_months = if c.revenue > Milli::ZERO {
        c.earning_months.saturating_add(1)
    } else {
        0
    };
    let operating = Milli(wf["operating_milli"].as_i64().unwrap_or(0));
    w.ledger.transfer(
        acc.clone(),
        AccountId::Households(id.into()),
        operating,
        "航运装卸和检修",
        None,
    )?;
    mobilization::withhold(w, id, operating)?;

    let tax = Milli(wf["tax_milli"].as_i64().unwrap_or(0));
    w.ledger.transfer(
        acc.clone(),
        AccountId::Polity(id.into()),
        tax,
        "航运利润税",
        None,
    )?;
    let pol = w.polities.get_mut(id).unwrap();
    pol.last_monthly_tax_revenue += tax;
    pol.last_domestic_corp_tax += tax;

    let post_tax_bal = w.ledger.balance(&acc);
    let expected_post_tax = (opening - operating - tax).max(Milli::ZERO);
    let wf = if post_tax_bal == expected_post_tax {
        wf
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            w,
            "economy/finance_and_contracts.lua",
            "evaluate_hauler_economics",
            &serde_json::json!({
                "mode": "monthly_waterfall",
                "opening_milli": opening.raw(),
                "closing_milli": c.closing.raw(),
                "capital_industry_tax_bp": ind_tax_bp,
                "prior_profit_milli": c.prior_profit.raw(),
                "player_quote_milli": quote.raw(),
                "contractor_cost_raw_milli": raw_contractor_cost.raw(),
                "std_estimated_cost_milli": specs.estimated_cost.raw(),
                "balance_after_tax_milli": post_tax_bal.raw(),
            }),
        )?
    };

    let profit = Milli(wf["profit_milli"].as_i64().unwrap_or(0));
    c.prior_profit = profit;
    let sustainable = Milli(wf["sustainable_milli"].as_i64().unwrap_or(0));
    let price = Milli(wf["contractor_price_milli"].as_i64().unwrap_or(0));
    let dividend = Milli(wf["dividend_milli"].as_i64().unwrap_or(0))
        .max(Milli::ZERO)
        .min(post_tax_bal);
    w.ledger.transfer(
        acc.clone(),
        AccountId::Households(id.into()),
        dividend,
        "航运公司股东分红",
        None,
    )?;
    let cash = w.ledger.balance(&acc);
    let busy = std::mem::take(&mut c.saturated) && profit > Milli::ZERO;
    c.peak_months = if busy {
        c.peak_months.saturating_add(1)
    } else {
        0
    };
    let p = &w.polities[id];
    let sys = p.capital_system_id.clone();
    if p.defeated
        || !w
            .galaxy
            .systems
            .get(&sys)
            .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none())
    {
        return Ok(());
    }
    if let Some(order) = c.order.as_mut() {
        if order.prepaid == Milli::ZERO && order.ready.is_none() {
            let remaining = quote_assembly(
                w,
                id,
                &order.missing,
                Milli(order.specs.labor_hours as i64 * wage_per_hr),
            );
            if cash < remaining {
                return Ok(());
            }
            pay_assembly(w, id, remaining)?;
            order.prepaid = remaining;
        }
        return advance_order(w, id, c);
    }
    if c.prepaid_job.is_some() || c.peak_months < min_peak_buy {
        return Ok(());
    }
    let offer = w
        .ledger
        .offers
        .iter()
        .filter_map(|(sid, &price)| {
            let ship = w.assets.ships.get(sid)?;
            let OwnerId::Corp(cid) = &ship.owner else {
                return None;
            };
            if !w.corps.contains_key(cid)
                || ship.hp_milli <= 0
                || !super::ship_blocks::resolve_ship_capabilities(w, ship).can_haul
                || price + buyers::duty(w, cid, id, price, ship.specs.hull_class) > cash
                || ship.fleet_id.is_some()
                || ship.specs.cargo_cap_milli <= 0
                || !buyers::reachable(w, cid, ship, id, &sys)
            {
                return None;
            }
            if !pays_back(
                w,
                id,
                profit,
                ship.specs.cargo_cap_milli,
                price + buyers::duty(w, cid, id, price, ship.specs.hull_class),
            ) {
                return None;
            }
            Some((price, sid.clone()))
        })
        .min();
    if let Some((price, sid)) = offer {
        buyers::deliver(w, &sid, acc, owner(id), &sys, price)?;
        invalidate_precomputed_hauler_month_inputs();
        c.purchased += 1;
        c.from_player += 1;
        c.peak_months = 0;
        return Ok(());
    }
    if w.corps.values().any(|y| y.host_polity_id == id) {
        if let Some((cid, bp_id, cargo_cap, quote, yard_can_accept)) = yard_quote {
            if yard_can_accept && pays_back(w, id, sustainable, cargo_cap, quote) {
                if cash >= quote {
                    c.prepaid_job = commission(w, id, &cid, &bp_id, quote);
                    if c.prepaid_job.is_some() {
                        invalidate_precomputed_hauler_month_inputs();
                        c.peak_months = 0;
                        return Ok(());
                    }
                } else {
                    return Ok(());
                }
            }
        }
        if c.peak_months < home_priority_months {
            return Ok(());
        }
    }
    if cash >= price && pays_back(w, id, profit, specs.cargo_cap_milli, price) {
        pay_assembly(w, id, price)?;
        c.order = Some(Order {
            prepaid: price,
            missing: specs.material_bom.clone(),
            specs,
            ready: None,
        });
    }
    Ok(())
}

fn advance_order(w: &mut WorldV2, id: &str, c: &mut Carrier) -> Result<(), CoreError> {
    let rules_data = w.data_arc();
    let order = c.order.as_mut().unwrap();
    let p = &w.polities[id];
    let sys = p.capital_system_id.clone();
    if let Some(ready) = order.ready {
        if w.clock.day >= ready {
            let specs = order.specs.clone();
            w.assets.register_ship(ShipInstance {
                id: w.ids.alloc("cargo"),
                name: "星区联运货船".into(),
                owner: owner(id),
                blueprint_id: "carrier_standard".into(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                crew_assigned: specs.crew_nominal,
                training_bp: 10000,
                fuel_ratio_bp: 10000,
                supply_ratio_bp: 10000,
                location: LocationId::System(sys),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
                specs,
            })?;
            // One dedicated contractor per polity and one outstanding hull.
            // The unused balance is its realised profit after delivery.
            let yard = assembly_account(id);
            let profit = w.ledger.balance(&yard);
            let sector = FirmSector::HeavyAlloy;
            let rate = w.polities[id]
                .fiscal
                .sector_tax_bp
                .get(&sector)
                .copied()
                .unwrap_or_else(|| sector.default_tax_bp_with_data(&rules_data));
            let tax = profit.mul_bp_floor(i64::from(rate));
            w.ledger.transfer(
                yard.clone(),
                AccountId::Polity(id.into()),
                tax,
                "货船总装利润税",
                None,
            )?;
            let pol = w.polities.get_mut(id).unwrap();
            pol.last_monthly_tax_revenue += tax;
            pol.last_domestic_corp_tax += tax;
            w.ledger.transfer(
                yard,
                AccountId::Households(id.into()),
                profit - tax,
                "货船总装企业税后分红",
                None,
            )?;
            c.purchased += 1;
            c.order = None;
            c.peak_months = 0;
        }
        return Ok(());
    }
    Ok(())
}

// Fill an existing purchase order just after production while firms still
// have stock. It competes for real freight and is in the same VWAP as spot demand.
pub(super) fn stage(
    w: &mut WorldV2,
    id: &str,
    mut record: impl FnMut(&str, Milli, &corporate_market::FillSummary),
) -> Result<(), CoreError> {
    let p = &w.polities[id];
    if p.defeated
        || !w
            .galaxy
            .systems
            .get(&p.capital_system_id)
            .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none())
    {
        return Ok(());
    }
    let planet = p.capital_planet_id.clone();
    let Some(mut order) = w
        .ledger
        .mobilization
        .get_mut(id)
        .and_then(|b| b.carrier.order.take())
    else {
        return Ok(());
    };
    let acc = assembly_account(id);
    let batch_div = w
        .data()
        .i64_at("/economy/finance_contracts_supply/haulers/stage_batch_bom_div", 3)
        .max(1);
    let sched = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_hauler_economics",
        &serde_json::json!({
            "mode": "stage_schedule",
            "labor_hours": order.specs.labor_hours,
            "ship_build_time_scale_bp": w.rules_cfg.ship_build_time_scale_bp,
        }),
    )?;
    let labor = Milli(sched["labor_cost_milli"].as_i64().unwrap_or(0));
    let build_days = sched["build_days"].as_u64().unwrap_or(1).max(1);
    let result = (|| {
        if order.ready.is_some() || order.prepaid == Milli::ZERO {
            return Ok(());
        }
        // The contractor uses exactly the same finite supplier stocks and cargo
        // slots as other customers. Work in progress retains the unfilled BOM.
        for (res, left) in &mut order.missing {
            if *left <= Milli::ZERO {
                continue;
            }
            let cash = (w.ledger.balance(&acc) - labor).max(Milli::ZERO);
            let batch = (*left).min(Milli(
                (order.specs.material_bom[res].raw() + batch_div - 1) / batch_div,
            ));
            let fill = corporate_market::execute_domestic_fill(
                w, id, &planet, &acc, res, batch, cash, false, None, true,
            )?;
            record(res, batch, &fill);
            *left -= fill.qty_filled;
        }
        if order.missing.values().all(|x| *x == Milli::ZERO) {
            if w.ledger.balance(&acc) >= labor {
                w.ledger.transfer(
                    acc.clone(),
                    AccountId::Households(id.into()),
                    labor,
                    "运输公司委托货船总装",
                    None,
                )?;
                mobilization::withhold(w, id, labor)?;
                order.ready = Some(w.clock.day + build_days);
            }
        }
        Ok(())
    })();
    w.ledger.mobilization.get_mut(id).unwrap().carrier.order = Some(order);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seed() -> WorldV2 {
        super::super::engine::new_world_v2(
            "carriers".into(),
            &GalaxySpec {
                map_seed: "buyers".into(),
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
        .unwrap()
    }
    fn cycle(w: &mut WorldV2, id: &str, busy: bool, income: i64) {
        if busy {
            let room = mobilization::free(w, id);
            mobilization::reserve(w, id, room, 8);
        }
        w.ledger
            .transfer(
                AccountId::Polity(id.into()),
                account(id),
                Milli::from_int(income),
                "test_freight",
                None,
            )
            .unwrap();
        w.clock.day += DAYS_PER_MONTH_V2;
        stage(w, id, |_, _, _| {}).unwrap();
        settle(w, id).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn domestic_order_prepays_and_locks_one_job() {
        let mut w=seed();
        let home=w.player_polity_id.clone();
        let cid=w.player_corp_id.clone();
        let revenue=w.corps[&cid].monthly_revenue_acc;
        let cap=mobilization::capacity(&w,&home);
        cycle(&mut w,&home,true,2000);
        cycle(&mut w,&home,true,2000);
        let job=w.ledger.mobilization[&home].carrier.prepaid_job.clone().unwrap();
        let credited=w.corps[&cid].monthly_revenue_acc;
        assert!(credited>revenue);
        assert_eq!(cap,mobilization::capacity(&w,&home));
        assert!(super::super::corp_industry::cancel_ship_build(&mut w,&cid,&job).is_err());
        cycle(&mut w,&home,true,2000);
        assert_eq!(w.corps[&cid].monthly_revenue_acc,credited);
        assert_eq!(w.ledger.mobilization[&home].carrier.prepaid_job.as_ref(),Some(&job));
    }

    #[test]
    fn orders_require_sustained_paid_traffic_and_add_slots_only_after_delivery() {
        let mut w = seed();
        w.rules_cfg.ship_build_time_scale_bp = 500;
        let id = w
            .polities
            .keys()
            .find(|p| **p != w.player_polity_id)
            .unwrap()
            .clone();
        // Isolate the non-MegaCorp domestic contractor `Order` fallback path (`assembly_account`).
        w.corps.retain(|_, c| c.host_polity_id != id);
        let initial = mobilization::capacity(&w, &id);
        let external = w.ledger.cumulative_external_flow;
        cycle(&mut w, &id, true, 0);
        cycle(&mut w, &id, true, 0);
        assert!(!mobilization::report(&w, &id).freight_ordered);
        cycle(&mut w, &id, false, 1000);
        cycle(&mut w, &id, true, 1000);
        assert!(!mobilization::report(&w, &id).freight_ordered);
        cycle(&mut w, &id, true, 1000);
        let r = mobilization::report(&w, &id);
        assert!(r.freight_ordered);
        assert_eq!(r.freight_capacity, initial);
        assert_eq!(r.freight_purchased, 0);
        let prepaid = w.ledger.mobilization[&id]
            .carrier
            .order
            .as_ref()
            .unwrap()
            .prepaid;
        assert!(prepaid > Milli::ZERO);
        let yard = assembly_account(&id);
        assert_eq!(w.ledger.balance(&yard), prepaid);
        // In the next idle month the carrier distributes the unused
        // operating reserve. Assembly costs must never reach that account.
        let paid_cash = r.freight_cash.min(prepaid);
        for _ in 0..3 {
            cycle(&mut w, &id, false, 0);
            assert_eq!(mobilization::capacity(&w, &id), initial);
            assert!(w.ledger.balance(&yard) < prepaid);
            assert_eq!(w.ledger.balance(&account(&id)), paid_cash);
        }
        cycle(&mut w, &id, false, 0);
        assert_eq!(w.ledger.balance(&account(&id)), paid_cash);
        assert_eq!(w.ledger.balance(&yard), Milli::ZERO);
        let r = mobilization::report(&w, &id);
        assert_eq!(r.freight_purchased, 1);
        assert!(r.freight_capacity > initial);
        assert_eq!(
            w.assets
                .ships
                .values()
                .filter(|s| s.owner == owner(&id))
                .count(),
            1
        );
        cycle(&mut w, &id, false, 0);
        assert_eq!(mobilization::report(&w, &id).freight_purchased, 1);
        assert_eq!(w.ledger.cumulative_external_flow, external);
    }

    #[test]
    fn partial_cash_cannot_create_a_commission() {
        let mut w = seed();
        w.rules_cfg.ship_build_time_scale_bp = 500;
        let id = w
            .polities
            .keys()
            .find(|p| **p != w.player_polity_id)
            .unwrap()
            .clone();
        for _ in 0..2 {
            cycle(&mut w, &id, true, 200);
        }
        assert!(w.ledger.balance(&account(&id)) > Milli::ZERO);
        assert_eq!(w.ledger.balance(&assembly_account(&id)), Milli::ZERO);
        assert!(!mobilization::report(&w, &id).freight_ordered);
    }

    #[test]
    fn paid_carrier_buys_listed_freighter_only_once() {
        let mut w = seed();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let yard = AccountId::Corp(cid.clone());
        let before = w.ledger.balance(&yard);
        let mut hull = w.assets.ships.values().next().unwrap().clone();
        hull.id = "offered_freighter".into();
        hull.owner = OwnerId::Corp(cid.clone());
        hull.fleet_id = None;
        hull.location = LocationId::System(w.polities[&id].capital_system_id.clone());
        hull.specs = w.corps[&cid].blueprints["bp_freighter_mk1"].specs.clone();
        hull.hp_milli = hull.specs.max_hp_milli;
        let price = Milli::from_int(800);
        w.ledger.offers.insert(hull.id.clone(), price);
        w.assets.register_ship(hull).unwrap();
        cycle(&mut w, &id, true, 1000);
        assert_eq!(w.ledger.balance(&yard), before);
        cycle(&mut w, &id, true, 1000);
        cycle(&mut w, &id, false, 0);
        assert_eq!(w.ledger.balance(&yard), before + price);
        assert_eq!(w.assets.ships["offered_freighter"].owner, owner(&id));
        assert_eq!(mobilization::report(&w, &id).freight_player_purchased, 1);
        assert!(!w.ledger.offers.contains_key("offered_freighter"));
    }

    #[test]
    fn inflated_material_prices_align_reserve_and_commission_without_deadlock() {
        let mut w = seed();
        let home = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap_pid = w.polities[&home].capital_planet_id.clone();
        // Inflate domestic material prices & firm unit costs so real JIT build cost exceeds static buyers::ask!
        let static_ask = buyers::ask(&w, &cid, &w.corps[&cid].blueprints["bp_freighter_mk1"].specs);
        if let Some(dom) = w.markets.domestic.get_mut(&home) {
            for (_, p) in dom.prices.iter_mut() {
                *p = Milli(p.raw() * 3);
            }
        }
        for (_, p) in w.markets.international.prices.iter_mut() {
            *p = Milli(p.raw() * 3);
        }
        if let Some(pl) = w.galaxy.planets.get_mut(&cap_pid) {
            for f in pl.dev.firms.values_mut() {
                for (_, c) in f.inventory_unit_cost.iter_mut() {
                    *c = Milli(c.raw() * 3);
                }
            }
        }
        let (_, _, _, live_quote, can_accept) = resolve_player_freighter_quote(&w, &home).unwrap();
        assert!(can_accept);
        assert!(
            live_quote > static_ask,
            "inflated JIT quote ({}) must exceed static ask ({})",
            live_quote.raw(),
            static_ask.raw()
        );
        // Accumulate across multiple months at modest income: dividend sweep must NOT cap cash below live_quote!
        for _ in 0..12 {
            cycle(&mut w, &home, true, 450);
            if w.ledger.mobilization[&home].carrier.prepaid_job.is_some() {
                break;
            }
        }
        assert!(
            w.ledger.mobilization[&home].carrier.prepaid_job.is_some(),
            "carrier must retain reserve up to live JIT quote and commission player yard without deadlocking"
        );
    }

    #[test]
    fn busy_medium_drydock_falls_back_to_domestic_contractor_after_four_saturated_months() {
        let mut w = seed();
        let home = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        // Remove all cargo-capable (`can_haul`) blueprints on the home player shipyard to force contractor fallback.
        w.corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .retain(|_, b| !crate::v2::ship_blocks::blueprint_capabilities(b).can_haul);
        // Months 1..=3: waits for home player yard (`peak_months < 4`).
        for _ in 0..3 {
            cycle(&mut w, &home, true, 1_500);
            assert!(w.ledger.mobilization[&home].carrier.prepaid_job.is_none());
            assert!(w.ledger.mobilization[&home].carrier.order.is_none());
        }
        // Month 4 (`peak_months == 4`): falls back to domestic contractor `Order`!
        cycle(&mut w, &home, true, 1_500);
        assert!(
            w.ledger.mobilization[&home]
                .carrier
                .order
                .as_ref()
                .is_some_and(|o| o.prepaid > Milli::ZERO),
            "sustained 4-month saturation with unavailable player yard must fall back to contractor order"
        );
    }
}
