//! Sovereign operating reserves and settlement of completed subcontract lots.
use super::{banking, mobilization, types::*, vic3_economy::domestic_price};
use crate::{hooks::CoreError, milli::Milli};

#[inline]
fn pf_rule_i64(w: &WorldV2, field: &str, banking_alias: Option<&str>, fallback: i64) -> i64 {
    let contracts_ptr = format!("/contracts_daily/public_finance/{field}");
    if let Some(v) = w
        .try_luts()
        .and_then(|l| l.rule_at(&contracts_ptr))
        .and_then(serde_json::Value::as_i64)
    {
        return v;
    }
    if let Some(alias) = banking_alias {
        if let Some(v) = w
            .try_luts()
            .and_then(|l| l.rule_at(alias))
            .and_then(serde_json::Value::as_i64)
        {
            return v;
        }
    }
    w.data().i64_at(
        &format!("/economy/finance_contracts_supply/public_finance/{field}"),
        fallback,
    )
}

pub(super) fn settle_yard(
    w: &mut WorldV2,
    contract: &ProcurementContract,
    specs: &FrozenShipSpecs,
    proceeds: Milli,
    supplier: Option<(OwnerId, Milli)>,
    prepaid: Option<Milli>,
) -> Result<(), CoreError> {
    let rules_data = w.data_arc();
    let id = &super::contracts::producer(contract).to_owned();
    let yard = AccountId::NpcEco(contract.seller_id.clone());
    let households = AccountId::Households(id.clone());
    let avail_yard = w.ledger.balance(&yard);
    let sector = FirmSector::HeavyAlloy;
    let rate = w
        .polities
        .get(id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp_with_data(&rules_data));

    let (has_supplier, sup_cid_opt, sup_price) = match supplier {
        Some((OwnerId::Corp(cid), price)) => (true, Some(cid), price),
        _ => (false, None, Milli::ZERO),
    };
    let (has_prepaid, prepaid_val) = match prepaid {
        Some(materials) => (true, materials),
        None => (false, Milli::ZERO),
    };

    // Zero-Lua daily-safe settlement matching `finance_and_contracts.lua::evaluate_npc_yard_settlement`.
    let wage_rate = pf_rule_i64(w, "npc_yard_labor_wage_milli", None, 60);
    let avail = avail_yard.raw().max(0);
    let proc_raw = proceeds.raw().max(0);
    let labor_bill = i64::from(specs.labor_hours).saturating_mul(wage_rate);

    let (pay_sup_raw, wages_raw, local_parts_raw, rem_proceeds, cost) = if has_supplier {
        let ps = sup_price.raw().max(0).min(avail);
        let rem = ps.max(proc_raw.min(avail));
        (ps, 0, 0, rem, ps)
    } else if has_prepaid {
        let mat_paid = prepaid_val.raw().max(0).min(proc_raw);
        let rem = avail.min((proc_raw - mat_paid).max(0));
        let wg = rem.min(labor_bill);
        (0, wg, 0, rem, wg)
    } else {
        let rem = proc_raw.min(avail);
        let cst = rem.min(specs.estimated_cost.raw().max(0));
        let wg = cst.min(labor_bill);
        let lp = (cst - wg).max(0);
        (0, wg, lp, rem, cst)
    };

    let profit = (rem_proceeds - cost).max(0);
    let tax_raw = ((profit as i128 * i128::from(rate)) / 10_000) as i64;
    let div_raw = (profit - tax_raw).max(0);

    let pay_supplier = Milli(pay_sup_raw);
    let wages = Milli(wages_raw);
    let local_parts = Milli(local_parts_raw);
    let tax = Milli(tax_raw);
    let dividend = Milli(div_raw);

    if let Some(cid) = sup_cid_opt {
        if pay_supplier > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::Corp(cid.clone()),
                pay_supplier,
                "总包船厂采购现舰",
                None,
            )?;
        }
        if let Some(c) = w.corps.get_mut(&cid) {
            c.monthly_revenue_acc += pay_supplier;
            c.total_deliveries += 1;
        }
    } else if has_prepaid {
        if wages > Milli::ZERO {
            w.ledger
                .transfer(yard.clone(), households.clone(), wages, "长单总装与检验", None)?;
            mobilization::withhold(w, id, wages)?;
        }
    } else {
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
    }

    if tax > Milli::ZERO {
        w.ledger.transfer(
            yard.clone(),
            AccountId::NpcEco(format!("yard_profit_tax:{id}")),
            tax,
            "总包船厂已交付批次利润税",
            None,
        )?;
    }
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

fn compute_sla_upkeep(w: &WorldV2, p: &PolityState) -> Milli {
    let owner = OwnerId::Polity(p.id.clone());
    let data = w.data();
    let luts = w.luts();
    let parts_floor_bp = luts.rule_i64(
        "/banking_daily/pf_parts_sla_floor_bp",
        data.i64_at(
            "/economy/finance_contracts_supply/public_finance/parts_sla_floor_bp",
            13_500,
        ),
    );
    w.assets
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
                    Milli(((billable_parts_base_sum as i128 * parts_floor_bp as i128) / 10_000) as i64),
                );
            let rel_mult_bp =
                reliability_upkeep_mult_bp_with_bundle(data, luts, m.hull_reliability_bp, 0);
            let projected_sla = data_base_sla.mul_bp(rel_mult_bp);
            Some(m.last_month_sla_due.max(data_base_sla).max(projected_sla))
        })
        .fold(Milli::ZERO, |acc, v| acc + v)
}

fn fleet_ships_json(w: &WorldV2, p: &PolityState) -> Vec<serde_json::Value> {
    let owner = OwnerId::Polity(p.id.clone());
    w.assets
        .ships
        .values()
        .filter(|s| s.owner == owner && s.fleet_id.is_some())
        .map(|ship| {
            serde_json::json!({
                "supply_per_day_milli": ship.specs.supply_per_day_milli,
                "crew_nominal": ship.specs.crew_nominal,
                "reliability_bp": ship.specs.reliability_bp,
            })
        })
        .collect()
}

/// Zero-Lua daily-safe fleet upkeep projection consuming shared `/contracts_daily/public_finance/*`
/// and `/banking_daily/pf_*` rules (`DailyLuaCalls == 0` inside `ai::react_daily`, identical to
/// `finance_and_contracts.lua::evaluate_polity_upkeep_and_payroll`).
fn monthly_upkeep(w: &WorldV2, p: &PolityState) -> Milli {
    use super::vic3_economy::mul_milli;
    let sla_upkeep = compute_sla_upkeep(w, p);
    let e_div = pf_rule_i64(
        w,
        "ship_daily_energy_supply_div",
        Some("/banking_daily/pf_ship_daily_energy_supply_div"),
        12,
    )
    .max(1);
    let e_min = pf_rule_i64(
        w,
        "ship_daily_min_energy_milli",
        Some("/banking_daily/pf_ship_daily_min_energy_milli"),
        50,
    );
    let f_per_1k = pf_rule_i64(
        w,
        "ship_daily_food_per_1k_crew_milli",
        Some("/banking_daily/pf_ship_daily_food_per_1k_crew_milli"),
        8,
    );
    let a_add = pf_rule_i64(
        w,
        "ship_daily_alloys_round_add",
        Some("/banking_daily/pf_ship_daily_alloys_round_add"),
        40_000,
    );
    let a_div = pf_rule_i64(
        w,
        "ship_daily_alloys_div",
        Some("/banking_daily/pf_ship_daily_alloys_div"),
        80_000,
    )
    .max(1);
    let month_days = pf_rule_i64(w, "month_days", Some("/banking_daily/pf_month_days"), 30).max(1);

    let owner = OwnerId::Polity(p.id.clone());
    let mut food = Milli::ZERO;
    let mut energy = Milli::ZERO;
    let mut alloys = Milli::ZERO;
    for ship in w
        .assets
        .ships
        .values()
        .filter(|s| s.owner == owner && s.fleet_id.is_some())
    {
        let sup = ship.specs.supply_per_day_milli;
        let crew = i64::from(ship.specs.crew_nominal);
        let rel = i64::from(ship.specs.reliability_bp.min(10_000));
        energy += Milli((sup / e_div).max(e_min));
        food += Milli((crew * f_per_1k + 999) / 1_000);
        alloys += Milli((sup * (10_000 - rel) + a_add) / a_div);
    }
    let daily = mul_milli(food, domestic_price(w, &p.id, "food"))
        + mul_milli(energy, domestic_price(w, &p.id, "energy"))
        + mul_milli(alloys, domestic_price(w, &p.id, "alloys"));
    Milli(daily.raw().saturating_mul(month_days)) + sla_upkeep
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
    let sla_upkeep = compute_sla_upkeep(w, p);
    let ships = fleet_ships_json(w, p);
    let cash = w.ledger.balance(&AccountId::Polity(p.id.clone()));
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_polity_upkeep_and_payroll",
        &serde_json::json!({
            "ships": ships,
            "food_price_milli": domestic_price(w, &p.id, "food").raw(),
            "energy_price_milli": domestic_price(w, &p.id, "energy").raw(),
            "alloys_price_milli": domestic_price(w, &p.id, "alloys").raw(),
            "sla_upkeep_milli": sla_upkeep.raw(),
            "gross_wages_milli": gross,
            "polity_cash_milli": cash.raw(),
            "floor_milli": floor.raw(),
            "next_order_milli": next_order.raw(),
            "last_monthly_tax_milli": p.last_monthly_tax_revenue.raw(),
            "last_payroll_tax_milli": b.last_tax.raw(),
            "household_surplus_milli": banking::surplus(w, &p.id).raw(),
            "max_tax_bp": FirmSector::HeavyAlloy.default_tax_bp_with_data(w.data()),
        }),
    )
    .ok()?;
    if lua_out["has_payroll_plan"].as_bool() != Some(true) {
        return None;
    }
    let tax_bp = lua_out["payroll_tax_bp"].as_u64()? as u16;
    (b.tax_bp != tax_bp).then_some(SeatCommand::SetPayrollPlan {
        tax_bp,
        monthly_offer: b.monthly_offer,
    })
}
