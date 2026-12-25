//! Monthly rent from occupied city housing and productive agricultural land.
//! The governance pass selects the landlord. This module pays rent, never taxes.
use super::{banking, ledger::Posting, planetary::district_spec, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rent {
    pub urban: Milli,
    pub farm: Milli,
    /// Estimated capital value, not a cash balance.
    pub value: Milli,
    #[serde(default)]
    pub month: Option<u32>,
}

/// Call after production and before reading the planet's tentative tax dues.
pub fn collect(
    world: &mut WorldV2,
    planet_id: &str,
    pid: &str,
    house_id: &str,
) -> Result<Milli, CoreError> {
    collect_to(world, planet_id, pid, AccountId::NobleHouse(house_id.to_owned()))
}

pub(super) fn collect_to(world: &mut WorldV2, planet_id: &str, pid: &str, owner: AccountId) -> Result<Milli, CoreError> {
    let month = world.clock.month_index();
    let old = world
        .ledger
        .land
        .get(planet_id)
        .cloned()
        .unwrap_or_default();
    if old.month == Some(month) || world.clock.day == 0 {
        return Ok(Milli::ZERO);
    }
    let Some(pl) = world.galaxy.planets.get(planet_id) else {
        return Ok(Milli::ZERO);
    };
    if pl.owner_polity.as_deref() != Some(pid)
        || pl.stage != ColonizationStage::Operational
        || world
            .galaxy
            .systems
            .get(&pl.system_id)
            .is_none_or(|s| s.occupied_by.is_some())
    {
        return Ok(Milli::ZERO);
    }
    let districts = |kind| i64::from(pl.dev.districts.get(&kind).copied().unwrap_or(0));
    let e = &pl.dev.economy;
    let residents = pl.population.max(0).saturating_mul(PERSONS_PER_POP);
    let city_capacity = districts(PlanetDistrictKind::City)
        * district_spec(PlanetDistrictKind::City).housing_persons;
    let occupied = residents.min(city_capacity).min(e.housing_cap.max(0));
    let occupied_units = occupied / crate::v2::types::LABOR_PERSONS_PER_UNIT;
    // 0.001 credits per occupied macro-housing unit (10k residents), capped at 8% of the wage income
    // attributable to these tenants. Keep the common household cash reserve
    // and this month's pending city tax available for settlement.
    let wage_share = Milli(
        (i128::from(e.household_wage_income.raw()) * i128::from(occupied)
            / i128::from(residents.max(1))) as i64,
    );
    let urban = Milli(occupied_units)
        .min(wage_share.mul_bp_floor(800))
        .min(banking::surplus(world, pid) - e.city_consumption_tax)
        .max(Milli::ZERO);
    let agri = districts(PlanetDistrictKind::Agri);

    let mut tx = vec![];
    if urban.raw() > 0 {
        tx.push(Posting {
            from: AccountId::Households(pid.to_owned()),
            to: owner.clone(),
            amount: urban,
            reason: format!("{} 居住房租", pl.name),
            external_kind: None,
        });
    }
    let mut farm = Milli::ZERO;
    if let Some(f) = pl.dev.firms.get(&FirmSector::AgriFood) {
        if agri > 0 && !f.suspended && f.last_net_profit.raw() > 0 && f.last_actual_output.raw() > 0
        {
            let from = AccountId::DomesticFirm(f.id.clone());
            let after_tax = world.ledger.balance(&from) - f.last_tax_paid;
            let rate = i64::from(f.last_utilization_bp.min(10_000));
            // Up to one credit per active district. An idle district or a
            // business selling only old inventory cannot generate farm rent.
            farm = Milli::from_int(agri)
                .mul_bp_floor(rate)
                .min(f.last_revenue.mul_bp_floor(500))
                .min(f.last_net_profit.mul_bp_floor(2500))
                .min(after_tax)
                .max(Milli::ZERO);
            if farm.raw() > 0 {
                tx.push(Posting {
                    from,
                    to: owner,
                    amount: farm,
                    reason: format!("{} 农地租金", pl.name),
                    external_kind: None,
                });
            }
        }
    }
    if !tx.is_empty() {
        world.ledger.commit_batch(tx)?;
    }
    if farm.raw() > 0 {
        let dev = &mut world.galaxy.planets.get_mut(planet_id).unwrap().dev;
        let f = dev.firms.get_mut(&FirmSector::AgriFood).unwrap();
        let old_net = f.last_net_profit;
        let old_tax = f.last_tax_paid;
        f.cash = world.ledger.balance(&AccountId::DomesticFirm(f.id.clone()));
        f.last_input_cost += farm;
        f.last_gross_profit -= farm;
        f.last_tax_paid = f
            .last_gross_profit
            .max(Milli::ZERO)
            .mul_bp_floor(i64::from(f.last_tax_rate_bp));
        f.last_net_profit = f.last_gross_profit - f.last_tax_paid;
        dev.economy.corporate_profit_total += f.last_net_profit - old_net;
        dev.economy.corporate_tax_total =
            (dev.economy.corporate_tax_total + f.last_tax_paid - old_tax).max(Milli::ZERO);
    }
    // Six-month EMA (1/6 current observation), valued at 60 months' rent.
    // Gaps in tenure do not count as months of continuing income.
    let mut prior = old.value.raw();
    let gap = old
        .month
        .map_or(0, |prev| month.saturating_sub(prev).saturating_sub(1));
    for _ in 0..gap {
        if prior <= 0 {
            break;
        }
        prior = prior / 6 * 5 + (prior % 6) * 5 / 6;
    }
    let total = urban + farm;
    let value = Milli(
        ((i128::from(prior) * 5 + i128::from(total.raw()) * 60) / 6).min(i128::from(i64::MAX))
            as i64,
    );
    world.ledger.land.insert(
        planet_id.to_owned(),
        Rent {
            urban,
            farm,
            value,
            month: Some(month),
        },
    );
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (WorldV2, String, String) {
        let mut w = super::super::engine::new_world_v2(
            "land".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                ..Default::default()
            },
            "帝国".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let id = w.polities[&pid].capital_planet_id.clone();
        w.clock.day = 30;
        let pl = w.galaxy.planets.get_mut(&id).unwrap();
        pl.population = 1200;
        let dev = &mut pl.dev;
        dev.districts.insert(PlanetDistrictKind::City, 1);
        dev.districts.insert(PlanetDistrictKind::Agri, 2);
        dev.economy.housing_cap = 120_000_000;
        dev.economy.household_wage_income = Milli::from_int(100);
        dev.economy.city_consumption_spend = Milli::from_int(100);
        dev.economy.city_consumption_tax = Milli::from_int(10);
        let f = dev.firms.get_mut(&FirmSector::AgriFood).unwrap();
        f.suspended = false;
        f.last_actual_output = Milli::from_int(20);
        f.last_utilization_bp = 5000;
        f.last_revenue = Milli::from_int(100);
        f.last_input_cost = Milli::from_int(60);
        f.last_gross_profit = Milli::from_int(40);
        f.last_tax_rate_bp = 1500;
        f.last_tax_paid = Milli::from_int(6);
        f.last_net_profit = Milli::from_int(34);
        dev.economy.corporate_tax_total = f.last_tax_paid;
        dev.economy.corporate_profit_total = f.last_net_profit;
        (w, pid, id)
    }
    #[test]
    fn rents_settle_once_and_reduce_farm_tax() {
        let (mut w, p, id) = setup();
        let hh = AccountId::Households(p.clone());
        let house = AccountId::NobleHouse("tenant_test".into());
        let farm = AccountId::DomesticFirm(
            w.galaxy.planets[&id].dev.firms[&FirmSector::AgriFood]
                .id
                .clone(),
        );
        let holdings = w.ledger.balance(&hh);
        let cash = w.ledger.balance(&farm);
        let ext = w.ledger.balance(&AccountId::External);
        assert_eq!(
            collect(&mut w, &id, &p, "tenant_test").unwrap(),
            Milli::from_int(9)
        );
        assert_eq!(w.ledger.balance(&house), Milli::from_int(9));
        assert_eq!(holdings - w.ledger.balance(&hh), Milli::from_int(8));
        assert_eq!(cash - w.ledger.balance(&farm), Milli::from_int(1));
        let dev = &w.galaxy.planets[&id].dev;
        let f = &dev.firms[&FirmSector::AgriFood];
        assert_eq!(f.cash, w.ledger.balance(&farm));
        assert_eq!(f.last_tax_paid, Milli(5850));
        assert_eq!(dev.economy.corporate_tax_total, Milli(5850));
        assert_eq!(dev.economy.corporate_profit_total, Milli(33150));
        let value = w.ledger.land[&id].value;
        let snapshot = w.ledger.balances.clone();
        assert_eq!(
            collect(&mut w, &id, &p, "tenant_test").unwrap(),
            Milli::ZERO
        );
        assert_eq!(snapshot, w.ledger.balances);
        w.clock.day = 60;
        let pl = w.galaxy.planets.get_mut(&id).unwrap();
        pl.population = 0;
        pl.dev
            .firms
            .get_mut(&FirmSector::AgriFood)
            .unwrap()
            .last_utilization_bp = 0;
        assert_eq!(
            collect(&mut w, &id, &p, "tenant_test").unwrap(),
            Milli::ZERO
        );
        assert!(w.ledger.land[&id].value < value);
        assert_eq!(w.ledger.balance(&AccountId::External), ext);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn poverty_fallow_land_and_insufficient_cash_do_not_create_rent() {
        let (mut w, p, id) = setup();
        let pl = w.galaxy.planets.get_mut(&id).unwrap();
        pl.dev.economy.household_wage_income = Milli::ZERO;
        pl.dev
            .firms
            .get_mut(&FirmSector::AgriFood)
            .unwrap()
            .last_net_profit = Milli(-1);
        assert_eq!(
            collect(&mut w, &id, &p, "tenant_test").unwrap(),
            Milli::ZERO
        );
        let (mut w, p, id) = setup();
        let hh = AccountId::Households(p.clone());
        let farm = AccountId::DomesticFirm(
            w.galaxy.planets[&id].dev.firms[&FirmSector::AgriFood]
                .id
                .clone(),
        );
        for (a, keep) in [(hh, Milli::from_int(2500)), (farm, Milli::ZERO)] {
            let amount = w.ledger.balance(&a) - keep;
            w.ledger
                .transfer(a, AccountId::Polity(p.clone()), amount, "测试流动性", None)
                .unwrap();
        }
        assert_eq!(
            collect(&mut w, &id, &p, "tenant_test").unwrap(),
            Milli::ZERO
        );
        w.ledger.verify_invariants().unwrap();
    }
}
