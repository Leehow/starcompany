//! A domestic carrier has its own cash, receipts, orders and delivered hulls.
//! The initial common capacity is unchanged. Only delivered assets add slots.
use super::{buyers, corporate_market, military, mobilization, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    solicitation: Option<(u64, Milli)>,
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
        // An inquiry about future listed stock is not a signed commission.
        self.order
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

fn quote_assembly(w: &WorldV2, id: &str, missing: &BTreeMap<String, Milli>, labor: Milli) -> Milli {
    // Price at replacement cost with a fixed-price contractor's margin.
    let cap = &w.galaxy.planets[&w.polities[id].capital_planet_id];
    let cost = missing.iter().fold(labor, |sum, (res, qty)| {
        let market = super::vic3_economy::domestic_price(w, id, res);
        let ask = corporate_market::sector_for_commodity(res)
            .and_then(|sec| cap.dev.firms.get(&sec))
            .map_or(market, |f| corporate_market::firm_ask_price(w, f, res, id));
        sum + super::vic3_economy::mul_milli(*qty, market.max(ask))
    });
    cost.mul_bp(12000)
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

pub fn wants_freighter(w: &WorldV2, cid: &str) -> bool {
    let Some(c) = w.corps.get(cid) else {
        return false;
    };
    w.ledger
        .mobilization
        .get(&c.host_polity_id)
        .is_some_and(|b| b.carrier.solicitation.is_some())
        && !c.shipyard_jobs.iter().any(|j| {
            j.deployment_mode == "export"
                && c.blueprints
                    .get(&j.blueprint_id)
                    .is_some_and(|bp| bp.hull_class == HullClass::Freighter)
        })
}

// A marginal ship competes with the current return on domestic bonds. Estimate
// a conservative contribution, never more than today's whole route earnings.
fn pays_back(w: &WorldV2, id: &str, profit: Milli, cargo: i64, price: Milli) -> bool {
    let cap = mobilization::capacity(w, id).raw();
    if cap <= 0 || cargo <= 0 || price <= Milli::ZERO || profit <= Milli::ZERO {
        return false;
    }
    profit.raw() as i128 * cargo.min(cap) as i128 * 10000
        > price.raw() as i128 * w.rules_cfg.bond_coupon_bp.max(1) as i128 * cap as i128
}

pub(super) fn settle(w: &mut WorldV2, id: &str) -> Result<(), CoreError> {
    let mut c = std::mem::take(&mut w.ledger.mobilization.entry(id.into()).or_default().carrier);
    let result = settle_inner(w, id, &mut c);
    c.closing = w.ledger.balance(&account(id));
    let book = w.ledger.mobilization.get_mut(id).unwrap();
    c.saturated |= book.carrier.saturated;
    book.carrier = c;
    result
}
fn settle_inner(w: &mut WorldV2, id: &str, c: &mut Carrier) -> Result<(), CoreError> {
    let acc = account(id);
    let opening = w.ledger.balance(&acc);
    c.revenue = (opening - c.closing).max(Milli::ZERO);
    // Account separately for ongoing loading and maintenance. Only actual
    // receipts can be spent, so the reserve for a hull cannot fund itself.
    c.earning_months = if c.revenue > Milli::ZERO {
        c.earning_months.saturating_add(1)
    } else {
        0
    };
    let operating = c.revenue.mul_bp_floor(2500);
    w.ledger.transfer(
        acc.clone(),
        AccountId::Households(id.into()),
        operating,
        "航运装卸和检修",
        None,
    )?;
    mobilization::withhold(w, id, operating)?;
    // The carrier is domiciled in the capital. Its operating surplus is
    // taxed once, independently of the manufacturers that supply the fleet.
    let cap = &w.galaxy.planets[&w.polities[id].capital_planet_id];
    let rate = cap.tax.industry_tax_bp.min(4500);
    let tax = (c.revenue - operating).mul_bp_floor(i64::from(rate));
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
    let profit = c.revenue - operating - tax;
    let sustainable = profit.min(std::mem::replace(&mut c.prior_profit, profit));
    let specs =
        military::compute_frozen_blueprint_specs(HullClass::Freighter, 1, 1, 1, 0, "proc_standard");
    let quote = w
        .corps
        .values()
        .find(|y| y.host_polity_id == id)
        .and_then(|y| {
            y.blueprints
                .get("bp_freighter_mk1")
                .map(|bp| buyers::ask(w, &y.id, &bp.specs))
        })
        .unwrap_or_default();
    let labor = Milli(specs.labor_hours as i64 * 300);
    let price = quote_assembly(w, id, &specs.material_bom, labor).max(specs.estimated_cost);
    let reserve = quote.max(price) + operating.mul_bp(30000);
    let dividend = (w.ledger.balance(&acc) - reserve).max(Milli::ZERO);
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
                Milli(order.specs.labor_hours as i64 * 300),
            );
            if cash < remaining {
                return Ok(());
            }
            pay_assembly(w, id, remaining)?;
            order.prepaid = remaining;
        }
        return advance_order(w, id, c);
    }
    if c.peak_months < 2 && c.solicitation.is_none() {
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
                || ship.specs.hull_class != HullClass::Freighter
                || price > cash
                || ship.fleet_id.is_some()
                || ship.specs.cargo_cap_milli <= 0
                || !buyers::reachable(w, cid, ship, id, &sys)
            {
                return None;
            }
            if !c.solicitation.is_some_and(|(_, limit)| price <= limit)
                && !pays_back(w, id, profit, ship.specs.cargo_cap_milli, price)
            {
                return None;
            }
            Some((price, sid.clone()))
        })
        .min();
    if let Some((price, sid)) = offer {
        buyers::deliver(w, &sid, acc, owner(id), &sys, price)?;
        c.solicitation = None;
        c.purchased += 1;
        c.from_player += 1;
        c.peak_months = 0;
        return Ok(());
    }
    let expired = c.solicitation.is_some();
    if let Some((expires, _)) = c.solicitation {
        if w.clock.day < expires {
            return Ok(());
        }
        c.solicitation = None;
    }
    if !busy {
        return Ok(());
    }
    if let Some(yard) = w.corps.values().find(|y| y.host_polity_id == id) {
        if yard.shipyard_jobs.iter().any(|j| {
            j.deployment_mode == "export"
                && yard
                    .blueprints
                    .get(&j.blueprint_id)
                    .is_some_and(|b| b.hull_class == HullClass::Freighter)
        }) {
            return Ok(());
        }
        if let Some(bp) = yard.blueprints.get("bp_freighter_mk1") {
            if !expired
                && bp.specs.valid
                && pays_back(w, id, sustainable, bp.specs.cargo_cap_milli, quote)
            {
                let build = super::corp_industry::quote_ship_build_jit(
                    w,
                    &yard.id,
                    &bp.id,
                    None,
                    Some("export"),
                    JitProcurementChannel::AutoCheapest,
                );
                // Only count recurring net income earned by the projected
                // delivery settlement. A forecast never funds a transfer.
                let months = u64::from(build.estimated_build_days)
                    .div_ceil(DAYS_PER_MONTH_V2)
                    .clamp(1, 6);
                let projected = cash + Milli(sustainable.raw().saturating_mul(months as i64));
                if projected >= quote && (build.valid || build.can_stage) {
                    c.solicitation = Some((w.clock.day + (months + 1) * DAYS_PER_MONTH_V2, quote));
                    return Ok(());
                }
            }
        }
    }
    // A binding commission is created only after the entire hull price
    // has cleared. All further spending is the contractor's responsibility.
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
                .unwrap_or_else(|| sector.default_tax_bp());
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
    let labor = Milli(order.specs.labor_hours as i64 * 300);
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
            let batch = (*left).min(Milli((order.specs.material_bom[res].raw() + 2) / 3));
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
                order.ready =
                    Some(w.clock.day + (order.specs.labor_hours as u64).div_ceil(15).max(1));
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
    fn orders_require_sustained_paid_traffic_and_add_slots_only_after_delivery() {
        let mut w = seed();
        let id = w
            .polities
            .keys()
            .find(|p| **p != w.player_polity_id)
            .unwrap()
            .clone();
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
}
