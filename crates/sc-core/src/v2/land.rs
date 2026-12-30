//! Monthly rent from occupied city housing and productive agricultural land.
//! The governance pass selects the landlord. This module pays rent, never taxes.
use super::{banking, ledger::Posting, planetary::district_spec_with_data, types::*};
use crate::{hooks::CoreError, milli::Milli};
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rent {
    pub urban: Milli,
    pub farm: Milli,
    /// Estimated capital value, not a cash balance.
    pub value: Milli,
    #[serde(default)]
    pub month: Option<u32>,
}

/// Pre-evaluated Lua land rent outputs paired with the exact `hh_surplus_milli` input they
/// were computed from so sequential commit can verify 100% bit-exactness before applying.
#[derive(Debug, Clone)]
pub(super) struct PreEvalLandRent {
    pub hh_surplus_milli: i64,
    pub urban: Milli,
    pub farm: Milli,
    pub total: Milli,
    pub value: Milli,
}

#[inline]
fn household_reserve_params(world: &WorldV2) -> (i64, i64, i64) {
    let data = world.data();
    let luts = world.try_luts();
    let get = |lut_ptr: &str, data_ptr: &str, fb: i64| -> i64 {
        if let Some(v) = luts
            .and_then(|l| l.rule_at(lut_ptr))
            .and_then(serde_json::Value::as_i64)
        {
            return v;
        }
        data.i64_at(data_ptr, fb)
    };
    let num = get(
        "/banking_daily/household_spend_reserve_num",
        "/economy/finance_contracts_supply/banking/household_spend_reserve_num",
        25,
    );
    let den = get(
        "/banking_daily/household_spend_reserve_den",
        "/economy/finance_contracts_supply/banking/household_spend_reserve_den",
        10,
    )
    .max(1);
    let min_res = get(
        "/banking_daily/household_min_reserve_milli",
        "/economy/finance_contracts_supply/banking/household_min_reserve_milli",
        2_500_000,
    );
    (num, den, min_res)
}

/// Compute household liquidity reserve for a single polity matching `banking::surplus`.
pub(super) fn household_reserve_milli(world: &WorldV2, pid: &str) -> Milli {
    let (num, den, min_res) = household_reserve_params(world);
    let spend: i64 = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(pid) && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.dev.economy.city_consumption_spend.raw())
        .sum();
    Milli(((spend * num) / den).max(min_res))
}

/// Single-pass computation of household liquidity reserves for all polities before the
/// governance planet loop (`city_consumption_spend` is immutable during tax/rent settlement).
pub(super) fn household_reserves_by_polity(world: &WorldV2) -> BTreeMap<String, Milli> {
    let (num, den, min_res) = household_reserve_params(world);
    let mut spend_by_polity: BTreeMap<String, i64> = BTreeMap::new();
    for p in world.galaxy.planets.values() {
        if p.stage == ColonizationStage::Operational {
            if let Some(ref pid) = p.owner_polity {
                *spend_by_polity.entry(pid.clone()).or_insert(0) +=
                    p.dev.economy.city_consumption_spend.raw();
            }
        }
    }
    let mut out = BTreeMap::new();
    for pid in world.polities.keys() {
        let spend = spend_by_polity.get(pid).copied().unwrap_or(0);
        out.insert(pid.clone(), Milli(((spend * num) / den).max(min_res)));
    }
    for (pid, spend) in spend_by_polity {
        out.entry(pid)
            .or_insert_with(|| Milli(((spend * num) / den).max(min_res)));
    }
    out
}

/// Pure read-only Lua evaluation of `governance/court_and_policy.lua::evaluate_land_rent`
/// safe to execute across Rayon worker threads with an explicit `hh_surplus`.
pub(super) fn pre_eval_collect_lua_with_hh_surplus(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    planet_id: &str,
    pid: &str,
    hh_surplus: Milli,
) -> Result<Option<PreEvalLandRent>, CoreError> {
    let month = world.clock.month_index();
    let old = world
        .ledger
        .land
        .get(planet_id)
        .cloned()
        .unwrap_or_default();
    if old.month == Some(month) || world.clock.day == 0 {
        return Ok(None);
    }
    let Some(pl) = world.galaxy.planets.get(planet_id) else {
        return Ok(None);
    };
    if pl.owner_polity.as_deref() != Some(pid)
        || pl.stage != ColonizationStage::Operational
        || world
            .galaxy
            .systems
            .get(&pl.system_id)
            .is_none_or(|s| s.occupied_by.is_some())
    {
        return Ok(None);
    }
    let districts = |kind| i64::from(pl.dev.districts.get(&kind).copied().unwrap_or(0));
    let e = &pl.dev.economy;
    let residents = pl.population.max(0).saturating_mul(PERSONS_PER_POP);
    let city_capacity = districts(PlanetDistrictKind::City)
        * district_spec_with_data(PlanetDistrictKind::City, data).housing_persons;
    let occupied = residents.min(city_capacity).min(e.housing_cap.max(0));
    let occupied_units = occupied / crate::v2::types::LABOR_PERSONS_PER_UNIT;
    let agri = districts(PlanetDistrictKind::Agri);
    let city_tax = e.city_consumption_tax;
    let hh_wage = e.household_wage_income;

    let (
        agri_suspended,
        agri_net_profit,
        agri_actual_output,
        agri_util_bp,
        agri_rev,
        agri_after_tax,
    ) = if let Some(f) = pl.dev.firms.get(&FirmSector::AgriFood) {
        let from = AccountId::DomesticFirm(f.id.clone());
        let after_tax = world.ledger.balance(&from) - f.last_tax_paid;
        (
            f.suspended,
            f.last_net_profit.raw(),
            f.last_actual_output.raw(),
            i64::from(f.last_utilization_bp),
            f.last_revenue.raw(),
            after_tax.raw(),
        )
    } else {
        (true, 0, 0, 0, 0, 0)
    };

    let gap = old
        .month
        .map_or(0, |prev| month.saturating_sub(prev).saturating_sub(1));
    let lua_ctx = serde_json::json!({
        "residents": residents,
        "occupied": occupied,
        "occupied_units": occupied_units,
        "household_wage_milli": hh_wage.raw(),
        "hh_surplus_milli": hh_surplus.raw(),
        "city_tax_milli": city_tax.raw(),
        "agri_districts": agri,
        "agri_suspended": agri_suspended,
        "agri_net_profit_milli": agri_net_profit,
        "agri_actual_output_milli": agri_actual_output,
        "agri_utilization_bp": agri_util_bp,
        "agri_revenue_milli": agri_rev,
        "agri_after_tax_cash_milli": agri_after_tax,
        "prior_value_milli": old.value.raw(),
        "gap_months": gap,
    });
    let rent_eval = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "governance/court_and_policy.lua",
        "evaluate_land_rent",
        &lua_ctx,
    )?;
    let urban = Milli(
        rent_eval
            .get("urban_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0),
    );
    let farm = Milli(
        rent_eval
            .get("farm_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0),
    );
    let total = Milli(
        rent_eval
            .get("total_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(urban.raw() + farm.raw())
            .max(0),
    );
    let value = Milli(
        rent_eval
            .get("value_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0),
    );
    Ok(Some(PreEvalLandRent {
        hh_surplus_milli: hh_surplus.raw(),
        urban,
        farm,
        total,
        value,
    }))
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

pub(super) fn collect_with_pre_eval(
    world: &mut WorldV2,
    planet_id: &str,
    pid: &str,
    house_id: &str,
    pre_eval: Option<&PreEvalLandRent>,
) -> Result<Milli, CoreError> {
    collect_to_with_pre_eval(
        world,
        planet_id,
        pid,
        AccountId::NobleHouse(house_id.to_owned()),
        pre_eval,
    )
}

pub(super) fn collect_to(
    world: &mut WorldV2,
    planet_id: &str,
    pid: &str,
    owner: AccountId,
) -> Result<Milli, CoreError> {
    collect_to_with_pre_eval(world, planet_id, pid, owner, None)
}

pub(super) fn collect_to_with_pre_eval(
    world: &mut WorldV2,
    planet_id: &str,
    pid: &str,
    owner: AccountId,
    pre_eval: Option<&PreEvalLandRent>,
) -> Result<Milli, CoreError> {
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
    let agri_firm_id = pl.dev.firms.get(&FirmSector::AgriFood).map(|f| f.id.clone());
    let pl_name = pl.name.clone();
    let hh_surplus = banking::surplus(world, pid);

    let (urban, farm, total, value) = match pre_eval {
        Some(pre) if pre.hh_surplus_milli == hh_surplus.raw() => {
            (pre.urban, pre.farm, pre.total, pre.value)
        }
        _ => {
            let data = world.data_arc();
            let Some(eval) =
                pre_eval_collect_lua_with_hh_surplus(world, &data, planet_id, pid, hh_surplus)?
            else {
                return Ok(Milli::ZERO);
            };
            (eval.urban, eval.farm, eval.total, eval.value)
        }
    };

    let mut tx = vec![];
    if urban.raw() > 0 {
        tx.push(Posting {
            from: AccountId::Households(pid.to_owned()),
            to: owner.clone(),
            amount: urban,
            reason: format!("{pl_name} 居住房租"),
            external_kind: None,
        });
    }
    if farm.raw() > 0 {
        if let Some(fid) = agri_firm_id {
            tx.push(Posting {
                from: AccountId::DomesticFirm(fid),
                to: owner,
                amount: farm,
                reason: format!("{pl_name} 农地租金"),
                external_kind: None,
            });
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
        dev.economy.housing_cap = 1_200 * PERSONS_PER_POP;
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

    #[test]
    fn land_rent_hot_reload_override_adjusts_urban_cap_and_valuation() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let (mut w_base, p, id) = setup();
        let mut w_mod = w_base.clone();

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_land_rent_urban_cap_override".to_string();
        if let Some(lr) = custom
            .merged_json_root
            .pointer_mut("/governance/court_dynasty_policy/land_rent")
            .and_then(|v| v.as_object_mut())
        {
            lr.insert("urban_wage_cap_bp".to_string(), serde_json::json!(400));
        }
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w_mod.bundle_hash = custom_arc.bundle_hash.clone();
        w_mod.bind_runtime(custom_arc, host.luts());

        let base_total = collect(&mut w_base, &id, &p, "tenant_test").unwrap();
        let mod_total = collect(&mut w_mod, &id, &p, "tenant_test").unwrap();
        assert_eq!(base_total, Milli::from_int(9));
        assert_eq!(mod_total, Milli::from_int(5));
        assert!(w_mod.ledger.land[&id].value < w_base.ledger.land[&id].value);
    }
}
