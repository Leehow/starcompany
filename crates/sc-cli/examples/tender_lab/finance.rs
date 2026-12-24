use super::*;
pub fn gap(free: Milli, capex: Milli, rd: Milli, materials: Milli, advance: Milli) -> Milli {
    // Research and expansion precede acceptance. The advance only arrives at build start.
    (capex + rd - free + (materials - advance).max(Milli::ZERO)).max(Milli::ZERO)
}
pub fn household_trace() -> R<serde_json::Value> {
    let mut w = world()?;
    let id = w.player_polity_id.clone();
    let hh = AccountId::Households(id.clone());
    let seat = Seat::Lord {
        polity_id: id.clone(),
    };
    let mut rows = vec![];
    for month in 0..=12 {
        if month > 0 {
            advance(&mut w, 30)?
        }
        let e = &w.galaxy.planets[&w.polities[&id].capital_planet_id]
            .dev
            .economy;
        let cash = w.ledger.balance(&hh);
        let deposits = banking::view(&w, &seat).unwrap().reserve;
        let saved = banking::household_deposit(&w, &id);
        rows.push(json!({"day":w.clock.day,"cash":cash,"deposit":saved,"total":cash+saved,"spend":e.city_consumption_spend,"wages":e.household_wage_income,"city_tax":e.city_consumption_tax,"surplus_cash":banking::surplus(&w,&id),"bank_reserve":deposits}));
        w.ledger.verify_invariants()?;
    }
    Ok(json!(rows))
}
