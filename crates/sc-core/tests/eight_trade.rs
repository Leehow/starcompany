use sc_core::{
    milli::Milli,
    v2::{corporate_market::freight_budget, engine::new_world_v2, types::*, vic3_economy::*},
};

#[test]
fn eight_capitals_freight_and_blockade() {
    let spec = GalaxySpec {
        map_seed: "lab".into(),
        system_count: 96,
        empire_count: 8,
        ..Default::default()
    };
    let mut w = new_world_v2(
        "lab".into(),
        &spec,
        "Lord".into(),
        "Corp".into(),
        true,
        true,
        Default::default(),
    )
    .unwrap();
    assert_eq!(w.polities.len(), 8);
    let host = "empire_0";
    let mut routes: Vec<_> = w
        .polities
        .keys()
        .filter(|id| id.as_str() != host)
        .map(|id| (bilateral_hops(&w, host, id).unwrap(), id.clone()))
        .collect();
    routes.sort();
    let (near, partner) = routes.first().unwrap();
    let (far, distant) = routes.last().unwrap();
    assert!(*near >= 5 && far > near);
    let fee = partner_import_quote(&w, host, partner, "minerals").2;
    assert!(fee < partner_import_quote(&w, host, distant, "minerals").2);
    let cap = w.polities[partner].capital_system_id.clone();
    w.polities
        .get_mut(host)
        .unwrap()
        .diplomacy
        .insert(partner.clone(), DiplomaticState::TradePact);
    w.polities
        .get_mut(partner)
        .unwrap()
        .diplomacy
        .insert(host.into(), DiplomaticState::TradePact);
    let residents = AccountId::Households(partner.clone());
    let before = w.ledger.balance(&residents);
    let external = w.ledger.balance(&AccountId::External);
    let market = format!("partner:{partner}");
    execute_corp_market_trade(
        &mut w,
        "corp_0",
        &market,
        "buy",
        "minerals",
        Milli::from_int(1),
    )
    .unwrap();
    assert_eq!(w.ledger.balance(&residents) - before, fee);
    assert_eq!(w.ledger.balance(&AccountId::External), external);
    w.galaxy.systems.get_mut(&cap).unwrap().blockaded_days = 5;
    assert_eq!(bilateral_hops(&w, host, partner), None);
    assert!(!open_market_partners(&w, host).contains(partner));
    assert!(execute_corp_market_trade(
        &mut w,
        "corp_0",
        &market,
        "buy",
        "minerals",
        Milli::from_int(1)
    )
    .is_err());
    let mut ship = w.assets.ships.values().next().unwrap().clone();
    ship.id = "test_hauler".into();
    ship.owner = OwnerId::Corp(w.player_corp_id.clone());
    ship.fleet_id = None;
    ship.specs.hull_class = HullClass::Freighter;
    ship.specs.cargo_cap_milli = 150_000;
    ship.specs.accel_milli = 2000;
    let initial = freight_budget(&w, host);
    w.assets.ships.insert(ship.id.clone(), ship);
    let slow = freight_budget(&w, host);
    w.assets
        .ships
        .get_mut("test_hauler")
        .unwrap()
        .specs
        .accel_milli = 8000;
    let fast = freight_budget(&w, host);
    assert!(initial < slow && slow < fast);
    eprintln!("routes={routes:?}, baseline={initial}, slow={slow}, fast={fast}");
}
