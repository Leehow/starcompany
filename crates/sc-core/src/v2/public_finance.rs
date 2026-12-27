//! Sovereign operating reserves and settlement of completed subcontract lots.
use super::{
    banking, mobilization,
    types::*,
    vic3_economy::{domestic_price, mul_milli},
};
use crate::{hooks::CoreError, milli::Milli};

pub(super) fn settle_yard(
    w: &mut WorldV2,
    contract: &ProcurementContract,
    specs: &FrozenShipSpecs,
    proceeds: Milli,
    supplier: Option<(OwnerId, Milli)>,
    prepaid: Option<Milli>,
) -> Result<(), CoreError> {
    let id = &super::contracts::producer(contract).to_owned();
    let yard = AccountId::NpcEco(contract.seller_id.clone());
    let households = AccountId::Households(id.clone());
    let avail_yard = w.ledger.balance(&yard);
    let (rem_proceeds, cost) = if let Some((OwnerId::Corp(cid), price)) = supplier {
        let pay_price = price.min(avail_yard);
        let rem = proceeds.min(avail_yard).max(pay_price);
        if pay_price > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::Corp(cid.clone()),
                pay_price,
                "总包船厂采购现舰",
                None,
            )?;
        }
        if let Some(c) = w.corps.get_mut(&cid) {
            c.monthly_revenue_acc += pay_price;
            c.total_deliveries += 1;
        }
        (rem, pay_price)
    } else if let Some(materials) = prepaid {
        // The lot consumed paid stock. Its vendors were already credited.
        let mat_paid = materials.min(proceeds);
        let rem = (proceeds - mat_paid).max(Milli::ZERO).min(avail_yard);
        let labor = Milli(specs.labor_hours as i64 * 60).min(rem);
        if labor > Milli::ZERO {
            w.ledger.transfer(yard.clone(), households.clone(), labor, "长单总装与检验", None)?;
            mobilization::withhold(w, id, labor)?;
        }
        (rem, labor)
    } else {
        // The generic yard represents an integrated local industry. Its frozen
        // tender cost includes slow-tempo labour at 0.06 credits per hour and local inputs.
        let rem = proceeds.min(avail_yard);
        let cost = specs.estimated_cost.min(rem);
        let wages = Milli(specs.labor_hours as i64 * 60).min(cost);
        let local_parts = (cost - wages).max(Milli::ZERO);
        if local_parts > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::DomesticCorpPool(id.clone()),
                local_parts,
                "总包船厂本地配套采购",
                None,
            )?;
        }
        if wages > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                households.clone(),
                wages,
                "总包船厂装配人工",
                None,
            )?;
            mobilization::withhold(w, id, wages)?;
        }
        (rem, cost)
    };
    let profit = (rem_proceeds - cost).max(Milli::ZERO);
    let sector = FirmSector::HeavyAlloy;
    let rate = w
        .polities
        .get(id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp());
    let tax = profit.mul_bp_floor(rate as i64);
    if tax > Milli::ZERO {
        w.ledger.transfer(
            yard.clone(),
            AccountId::NpcEco(format!("yard_profit_tax:{id}")),
            tax,
            "总包船厂已交付批次利润税",
            None,
        )?;
    }
    let dividend = (profit - tax).max(Milli::ZERO);
    if dividend > Milli::ZERO {
        w.ledger
            .transfer(yard, households, dividend, "总包船厂税后分红", None)?;
    }
    Ok(())
}

// The engine clears the monthly report before settlement. Keep tax payable
// separately from advances so same-month deliveries are counted exactly once.
pub(super) fn remit_yard_tax(w: &mut WorldV2) -> Result<(), CoreError> {
    for (id, p) in &mut w.polities {
        let payable = AccountId::NpcEco(format!("yard_profit_tax:{id}"));
        let tax = w.ledger.balance(&payable);
        if tax.raw() > 0 {
            w.ledger.transfer(
                payable,
                AccountId::Polity(id.clone()),
                tax,
                "总包船厂按月汇缴利润税",
                None,
            )?;
            p.last_monthly_tax_revenue += tax;
            p.last_domestic_corp_tax += tax;
        }
    }
    Ok(())
}

fn monthly_upkeep(w: &WorldV2, p: &PolityState) -> Milli {
    let owner = OwnerId::Polity(p.id.clone());
    let data = w.data();
    let luts = w.luts();
    let mut food = Milli::ZERO;
    let mut energy = Milli::ZERO;
    let mut alloys = Milli::ZERO;
    for ship in w
        .assets
        .ships
        .values()
        .filter(|s| s.owner == owner && s.fleet_id.is_some())
    {
        let specs = &ship.specs;
        let supply = specs.supply_per_day_milli;
        energy += Milli((supply / 12).max(50));
        food += Milli(((specs.crew_nominal as i64 * 8) + 999) / 1_000);
        alloys += Milli(
            (supply * 10_000u32.saturating_sub(specs.reliability_bp) as i64 + 40_000) / 80_000,
        );
    }
    let daily = mul_milli(food, domestic_price(w, &p.id, "food"))
        + mul_milli(energy, domestic_price(w, &p.id, "energy"))
        + mul_milli(alloys, domestic_price(w, &p.id, "alloys"));
    let sla_upkeep = w
        .assets
        .ship_maintenance
        .iter()
        .filter_map(|(sid, m)| {
            let ship = w.assets.ships.get(sid)?;
            if ship.owner != owner || ship.hp_milli <= 0 {
                return None;
            }
            let is_titan = super::ship_pitch::is_ship_titan_chassis(w, sid, &ship.blueprint_id);
            let billable_parts_base_sum: i64 = m
                .active_parts
                .iter()
                .filter(|part| part.condition.bills_monthly_upkeep())
                .map(|part| {
                    base_part_unit_monthly_upkeep_milli_with_data(data, part.category)
                        .saturating_mul(i64::from(part.quantity.max(1)))
                })
                .sum();
            let data_base_sla =
                base_hull_monthly_sla_milli_with_data(data, ship.specs.hull_class, is_titan).max(
                    Milli(((billable_parts_base_sum as i128 * 13_500) / 10_000) as i64),
                );
            let rel_mult_bp =
                reliability_upkeep_mult_bp_with_bundle(data, luts, m.hull_reliability_bp, 0);
            let projected_sla = data_base_sla.mul_bp(rel_mult_bp);
            Some(m.last_month_sla_due.max(data_base_sla).max(projected_sla))
        })
        .fold(Milli::ZERO, |acc, v| acc + v);
    Milli(daily.raw() * 30) + sla_upkeep
}

pub(super) fn recurring_expense(w: &WorldV2, p: &PolityState) -> Milli {
    let admin = w
        .governance
        .planets
        .values()
        .filter(|r| {
            w.galaxy
                .planets
                .get(&r.planet_id)
                .is_some_and(|pl| pl.owner_polity.as_ref() == Some(&p.id))
        })
        .fold(Milli::ZERO, |total, r| total + r.last_admin_cost);
    let security_paid = w
        .ledger
        .mobilization
        .get(&p.id)
        .map_or(Milli::ZERO, |b| {
            b.policy
                .planets
                .values()
                .fold(Milli::ZERO, |a, v| a + v.paid)
        });
    admin
        + monthly_upkeep(w, p)
        + p.fiscal.rd_monthly_subsidy
        + mobilization::report(w, &p.id).debt_service
        + security_paid
}

pub(super) fn monthly_savings(w: &WorldV2, p: &PolityState) -> Milli {
    (p.last_monthly_tax_revenue - recurring_expense(w, p)).max(Milli::ZERO)
}

pub(super) fn reserve(w: &WorldV2, p: &PolityState) -> Milli {
    let b = mobilization::report(w, &p.id);
    let payable = if b
        .next_due_month
        .is_some_and(|m| m <= w.clock.month_index() + 1)
    {
        b.next_principal.max(b.overdue)
    } else {
        b.overdue
    };
    payable + monthly_upkeep(w, p)
}

// Spread replenishment of the treasury over a quarter. A low household
// liquidity margin reduces the levy, even during a military emergency.
pub(super) fn payroll_plan(
    w: &WorldV2,
    p: &PolityState,
    floor: Milli,
    next_order: Milli,
) -> Option<SeatCommand> {
    let b = mobilization::report(w, &p.id);
    let gross = w
        .galaxy
        .planets
        .values()
        .filter(|pl| pl.owner_polity.as_ref() == Some(&p.id))
        .flat_map(|pl| pl.dev.firms.values())
        .map(|f| f.last_wage_cost.raw())
        .sum::<i64>();
    if gross <= 0 {
        return None;
    }
    let cash = w.ledger.balance(&AccountId::Polity(p.id.clone()));
    let gap = (floor + next_order - cash).max(Milli::ZERO);
    let target = monthly_upkeep(w, p) + Milli(gap.raw() / 3);
    let ordinary = (p.last_monthly_tax_revenue - b.last_tax).max(Milli::ZERO);
    let need = (target - ordinary)
        .max(Milli::ZERO)
        .min(banking::surplus(w, &p.id));
    let tax_bp = (need.raw() as i128 * 10000 / gross as i128)
        .min(FirmSector::HeavyAlloy.default_tax_bp() as i128) as u16;
    (b.tax_bp != tax_bp).then_some(SeatCommand::SetPayrollPlan {
        tax_bp,
        monthly_offer: b.monthly_offer,
    })
}
