//! Compare the same local seat under appointment and enfeoffment.
use super::*;
use sc_core::v2::{exchange, governance};
pub fn trace() -> R<serde_json::Value> {
    let mut w = world()?;
    let id = w.player_polity_id.clone();
    let cid = w.player_corp_id.clone();
    let lord = Seat::Lord {
        polity_id: id.clone(),
    };
    let seat = Seat::Corp {
        corp_id: cid.clone(),
    };
    let open = exchange::view(&w, &lord).unwrap().families;
    let issue = exchange::view(&w, &seat)
        .unwrap()
        .choices
        .into_iter()
        .find(|x| x.action == "issue")
        .ok_or("no public offering")?;
    let ext = w.ledger.balance(&AccountId::External);
    exchange::trade(&mut w, &seat, &issue.quote)?;
    let invested = exchange::view(&w, &lord).unwrap().families;
    let home = w.polities[&id].capital_planet_id.clone();
    let pl = w
        .galaxy
        .planets
        .values_mut()
        .find(|x| x.id != home && x.owner_polity.is_none())
        .ok_or("fixture needs unclaimed planet")?;
    pl.owner_polity = Some(id.clone());
    pl.stage = ColonizationStage::Operational;
    let pid = pl.id.clone();
    let mut governor = w.clone();
    let candidate = governor
        .governance
        .candidates
        .first()
        .ok_or("no candidate")?
        .id
        .clone();
    governance::appoint_governor(&mut governor, &id, &pid, &candidate, None)?;
    let gov = match &governor.governance.planets[&pid].governance {
        PlanetGovernance::AppointedGov { gov_id, .. } => gov_id.clone(),
        _ => return Err("missing governor".into()),
    };
    let acc = AccountId::GovernorEstate(gov);
    let gov_balance = governor.ledger.balance(&acc);
    let untouched = exchange::view(&governor, &lord).unwrap().families == invested;
    let family = w
        .ledger
        .exchange
        .families
        .iter()
        .find(|(_, n)| n.as_str() == "长庚家族")
        .unwrap()
        .0
        .clone();
    let noble = AccountId::NobleHouse(family.clone());
    let cash = w.ledger.balance(&noble);
    let treasury = AccountId::Polity(id.clone());
    let before = w.ledger.balance(&treasury);
    governance::enfeoff_noble(&mut w, &id, &pid, "长庚家族".into(), 2500, Milli::ZERO)?;
    let after = exchange::view(&w, &lord).unwrap().families;
    let preserved =
        w.ledger.balance(&noble) == cash && w.governance.houses[&family].planet_id == pid;
    let state_cost = before - w.ledger.balance(&treasury);
    // Matched estates. Hold wages per resident constant. Vary occupancy only.
    let mut rents = vec![];
    for residents in [0i64, 12000, 36000] {
        let mut local = w.clone();
        let pl = local.galaxy.planets.get_mut(&pid).unwrap();
        pl.population = residents / PERSONS_PER_POP;
        pl.dev.districts.insert(PlanetDistrictKind::City, 3);
        pl.dev.economy.housing_cap = 36000;
        pl.dev.economy.household_wage_income = Milli::from_int(residents / 100);
        pl.dev.economy.city_consumption_tax = Milli::from_int(residents / 2000);
        local.clock.day = 30;
        governance::settle_governance_month(&mut local)?;
        local.ledger.verify_invariants()?;
        let rent = &local.ledger.land[&pid];
        rents.push(json!({"residents":residents,"urban":rent.urban,"land_value":rent.value,"poll":local.ledger.poll.get(&pid).copied().unwrap_or_default(),"tribute":local.ledger.tribute[&pid],"noble_net_before_reinvestment":local.governance.houses[&family].last_monthly_retention,"remitted":local.governance.planets[&pid].last_tax_remitted}));
    }
    // Controlled profit to isolate allocation. Payout is debited from real yard cash.
    exchange::distribute(&mut w, &cid, Milli::from_int(1000), Milli::from_int(500))?;
    let dividend = w.ledger.balance(&noble) - cash;
    w.ledger.verify_invariants()?;
    governor.ledger.verify_invariants()?;
    Ok(
        json!({"rent_scenarios":rents,"opening":open,"buyers":issue.fills,"after_issue":invested,"after_fief":after,"family_cash_preserved":preserved,"state_cost":state_cost,"noble_dividend":dividend,"governor_private_cash":gov_balance,"families_untouched_by_appointment":untouched,"external_flow":w.ledger.balance(&AccountId::External)-ext}),
    )
}
#[test]
fn family_cash_and_shares_follow_house() -> R<()> {
    let r = trace()?;
    assert_eq!(r["family_cash_preserved"], true);
    assert_eq!(r["families_untouched_by_appointment"], true);
    assert_eq!(r["governor_private_cash"], 0);
    assert_eq!(r["state_cost"], 0);
    assert_eq!(r["rent_scenarios"][0]["urban"], 0);
    assert_eq!(r["rent_scenarios"][2]["urban"].as_f64(), Some(28.8));
    assert_eq!(r["rent_scenarios"][2]["tribute"].as_f64(), Some(7.2));
    assert_eq!(
        r["rent_scenarios"][2]["noble_net_before_reinvestment"].as_f64(),
        Some(21.6)
    );
    assert_eq!(r["external_flow"], 0);
    assert!(r["noble_dividend"].as_f64().unwrap() > 0.);
    Ok(())
}
