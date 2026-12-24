use sc_core::{
    milli::Milli,
    v2::{contracts::settle_local_yards, engine::new_world_v2, types::*},
};
#[test]
fn seal_and_local_yard_payments() {
    let mut w = new_world_v2(
        "closed".into(),
        &GalaxySpec::default(),
        "A".into(),
        "B".into(),
        true,
        true,
        Default::default(),
    )
    .unwrap();
    let pid = w.player_polity_id.clone();
    let hh = AccountId::Households(pid.clone());
    let treasury = AccountId::Polity(pid.clone());
    let yard = AccountId::NpcEco(format!("yard:{pid}"));
    let initial = w.ledger.balance(&treasury);
    let residents = w.ledger.balance(&hh);
    for kind in [
        ExternalTxKind::TradeGate,
        ExternalTxKind::Genesis,
        ExternalTxKind::WarBond,
        ExternalTxKind::BondService,
    ] {
        for (a, b) in [
            (AccountId::External, treasury.clone()),
            (treasury.clone(), AccountId::External),
        ] {
            assert!(w
                .ledger
                .transfer(a, b, Milli(1), "forbidden", Some(kind))
                .is_err());
        }
    }
    w.ledger
        .transfer(
            treasury.clone(),
            yard.clone(),
            Milli::from_int(100),
            "contract",
            None,
        )
        .unwrap();
    settle_local_yards(&mut w).unwrap();
    settle_local_yards(&mut w).unwrap();
    assert_eq!(w.ledger.balance(&yard), Milli::ZERO);
    assert_eq!(w.ledger.balance(&treasury), initial - Milli::from_int(94));
    assert_eq!(w.ledger.balance(&hh), residents + Milli::from_int(94));
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn marginal_tax_in_thousandths() {
    for (profit, due) in [
        (-1, 0),
        (0, 0),
        (100_000, 5000),
        (500_000, 65_000),
        (600_000, 90_000),
    ] {
        assert_eq!(sc_core::v2::ledger::bracket_tax(Milli(profit)), Milli(due));
    }
}
