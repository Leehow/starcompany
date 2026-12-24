use sc_core::{
    milli::Milli,
    v2::{
        ai::V2AiWeights,
        circulation,
        engine::{new_world_v2, step_day_v2},
        types::*,
    },
};

fn world() -> WorldV2 {
    new_world_v2(
        "cycle".into(),
        &GalaxySpec::default(),
        "领主".into(),
        "船厂".into(),
        false,
        false,
        V2RulesConfig::default(),
    )
    .unwrap()
}

#[test]
fn service_receipts_need_real_spending_and_settle_once() {
    let mut w = world();
    let id = w.player_polity_id.clone();
    let hh = AccountId::Households(id.clone());
    let gov = AccountId::Polity(id.clone());
    let service = AccountId::NpcEco(format!("city_services:{id}"));
    let private = |w: &WorldV2| {
        w.ledger
            .exchange
            .families
            .keys()
            .fold(w.ledger.balance(&hh), |sum, id| {
                sum + w.ledger.balance(&AccountId::NobleHouse(id.clone()))
            })
    };
    let opening = private(&w);
    let cash = w.ledger.balance(&gov);
    let outside = w.ledger.cumulative_external_flow;
    circulation::settle(&mut w).unwrap();
    let c = &w.ledger.cycles[&id];
    assert!(c.services > Milli::ZERO && c.service_tax > Milli::ZERO);
    assert_eq!(c.supplier_tax, Milli::ZERO);
    assert_eq!(opening - private(&w), c.services + c.service_tax);
    assert_eq!(w.ledger.balance(&gov) - cash, c.service_tax);
    let booked = w.ledger.balance(&service);
    assert_eq!(booked, c.services);
    w.polities
        .get_mut(&id)
        .unwrap()
        .fiscal
        .city_consumption_tax_bp = 0;
    circulation::settle(&mut w).unwrap();
    let c = &w.ledger.cycles[&id];
    assert_eq!(c.service_tax, Milli::ZERO);
    assert_eq!(booked, c.supplier_tax + c.household_receipts + c.freight);
    assert_eq!(w.ledger.balance(&service), c.services);
    assert_eq!(outside, w.ledger.cumulative_external_flow);
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn overtime_does_not_multiply_scientist_cost_or_bill_ordinary_payroll() {
    let mut w = world();
    let id = w.player_corp_id.clone();
    let c = w.corps.get_mut(&id).unwrap();
    c.overtime_shift = true;
    c.rd_projects[0].assigned_teams = 1;
    c.rd_projects[0].work_required = Milli::from_int(1);
    for month in 1..=2 {
        for _ in 0..30 {
            step_day_v2(&mut w, &V2AiWeights::default()).unwrap();
        }
        let c = &w.corps[&id];
        let f = c.filings.last().unwrap();
        assert_eq!(
            f.scientist_cost,
            Milli::from_int(if month == 1 { 60 } else { 0 })
        );
        assert_eq!(f.gross_profit, f.revenue - f.cogs - f.wages_and_opex);
        assert_eq!(c.rd_projects[0].assigned_teams, 0);
    }
    let filings = &w.corps[&id].filings;
    assert_eq!(
        filings[0].wages_and_opex - filings[1].wages_and_opex,
        Milli::from_int(60)
    );
}

#[test]
fn no_runtime_issuance_destruction_or_phantom_batch_turnover() {
    use sc_core::v2::ledger::Posting;
    let mut w = world();
    let pid = w.player_polity_id.clone();
    let gov = AccountId::Polity(pid.clone());
    let hh = AccountId::Households(pid);
    let cash = w.ledger.balance(&gov);
    w.ledger.audit = Some(Default::default());
    for (a, b, k) in [
        (AccountId::External, gov.clone(), ExternalTxKind::Genesis),
        (gov.clone(), AccountId::External, ExternalTxKind::TradeGate),
    ] {
        assert!(w
            .ledger
            .transfer(a, b, Milli::from_int(1), "illegal", Some(k))
            .is_err());
    }
    let leg = Posting {
        from: gov.clone(),
        to: hh,
        amount: cash,
        reason: "audit".into(),
        external_kind: None,
    };
    assert!(w.ledger.commit_batch(vec![leg.clone(), leg]).is_err());
    assert!(w.ledger.audit.as_ref().unwrap().is_empty());
    assert_eq!(cash, w.ledger.balance(&gov));
    w.ledger.verify_invariants().unwrap();
}
