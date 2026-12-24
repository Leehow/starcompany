use super::*;

#[test]
fn prices_are_derived_and_do_not_look_at_ceiling() {
    let mut y = yards().remove(0);
    let p = y.design(&requirements(1)).unwrap();
    assert_eq!(p.offer.price, 12_000_000);
    assert_eq!(p.research + p.recovery, 5_000_000);
    assert_eq!(p.offer.eta, 160);
    y.forecast = 2;
    assert_eq!(y.design(&requirements(1)).unwrap().offer.price, 7_300_000);
    y.forecast = 1;
    y.record_sale(&p);
    let next = y.design(&requirements(1)).unwrap();
    assert_eq!(next.research, 0);
    assert_eq!(next.recovery, 0);
    assert!(next.offer.eta < p.offer.eta);
}
#[test]
fn choices_change_with_need() {
    let ys = yards();
    for (d, f, id) in [(1, 1000, "B"), (6, 15000, "A"), (90, 15000, "C")] {
        assert_eq!(choose(buyer(d, f), &ys).unwrap().offer.yard, id);
    }
}
#[test]
fn bad_bid_or_no_budget_can_fail() {
    let mut ys = yards();
    let mut n = buyer(0, 0);
    let cheapest = ys
        .iter()
        .map(|y| y.design(&n.min).unwrap().offer.price)
        .min()
        .unwrap();
    assert_eq!(cheapest, 8_800_000);
    n.budget = cheapest + 1;
    assert_eq!(choose(n.clone(), &ys).unwrap().offer.price, cheapest);
    n.budget = cheapest;
    assert_eq!(choose(n.clone(), &ys).unwrap().offer.price, cheapest);
    n.budget -= 1;
    assert!(choose(n.clone(), &ys).is_none());
    n.budget = 16000000;
    n.deadline = 99;
    assert!(choose(n.clone(), &ys).is_none());
    n.deadline = 360;
    n.min.insert("mining".into(), 1);
    assert!(choose(n, &ys).is_none());
    ys[0].cash = 599999;
    assert!(ys[0].design(&requirements(1)).is_none());
    ys[1].forecast = 0;
    assert!(ys[1].design(&requirements(1)).is_none());
    ys[2].history = i64::MAX;
    assert!(ys[2].design(&requirements(1)).is_none());
}
#[test]
fn sealed_round_replay_and_one_award() {
    let mut ys = yards();
    let n = buyer(6, 15000);
    let mut r = Round::new(n.clone());
    let p = ys[0].design(&n.min).unwrap();
    r.submit(&p).unwrap();
    assert_eq!(r.submit(&p), Err("duplicate"));
    let text = serde_json::to_string(&r).unwrap();
    assert!(!text.contains("recovery"));
    let mut r: Round = serde_json::from_str(&text).unwrap();
    assert_eq!(r.close().unwrap().unwrap().yard, "A");
    assert!(r.close().is_err());
    assert!(r.submit(&p).is_err());
    let mut b = ys[0].clone();
    b.name = "Z".into();
    ys = vec![b, ys[0].clone()];
    assert_eq!(choose(n.clone(), &ys).unwrap().offer.yard, "A");
    ys.reverse();
    assert_eq!(choose(n, &ys).unwrap().offer.yard, "A");
}
#[test]
fn same_rule_for_local_buyers() {
    for account in [
        AccountId::DomesticFirm("mine".into()),
        AccountId::NobleHouse("house".into()),
        AccountId::LocalAdmin("local".into()),
        AccountId::Polity("central".into()),
    ] {
        let mut n = buyer(6, 15000);
        n.buyer = account;
        assert_eq!(choose(n, &yards()).unwrap().offer.yard, "A");
    }
}
#[test]
fn risk_and_delays_are_replayable() {
    let p = yards()[0].design(&requirements(1)).unwrap();
    let s = seed_for(true);
    assert_eq!(trial(&p, s, 80, 240), Outcome::Delivered);
    assert_eq!(trial(&p, s, 81, 240), Outcome::Delayed);
    assert_eq!(trial(&p, s, 111, 240), Outcome::Default);
    let passes = (0..10000)
        .filter(|&seed| trial(&p, seed, 0, 240) == Outcome::Delivered)
        .count();
    println!("A qualification passed {passes}/10000");
    assert!((8800..9200).contains(&passes));
}
#[test]
fn native_success_failure_late_default() -> R<()> {
    let s = seed_for(true);
    let ok = project(s, 0)?;
    assert_eq!(ok["status"], "Delivered");
    assert_eq!(ok["ships"], 1);
    let late = project(s, 100)?;
    assert_eq!(late["status"], "Delayed");
    assert_eq!(late["ships"], 1);
    assert!(late["penalty"].as_f64().unwrap() > 0.0);
    assert_eq!(ok["penalty"], 0);
    for (seed, shock, status) in [(seed_for(false), 0, "Failed"), (s, 150, "Default")] {
        let r = project(seed, shock)?;
        assert_eq!(r["status"], status);
        assert_eq!(r["ships"], 0);
        assert_eq!(r["held"], 0);
        assert_eq!(r["refund"], ok["price"]);
    }
    Ok(())
}
#[test]
fn only_one_registered_yard_per_country() {
    let mut r = access::Registry::default();
    let y = yards();
    r.register("home", y[0].clone()).unwrap();
    assert!(r.register("home", y[1].clone()).is_err());
    assert!(r.register("other", y[0].clone()).is_err());
}
#[test]
fn access_tracks_contact_treaty_embargo_war_and_withdrawal() -> R<()> {
    let log = access::scenarios()?;
    for (i, (count, winner)) in [
        (1, Some("A")),
        (1, None),
        (1, Some("A")),
        (2, Some("B")),
        (3, Some("B")),
        (2, Some("A")),
        (2, Some("A")),
        (1, Some("A")),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            log[i]["eligible"].as_array().unwrap().len(),
            count,
            "{:?}",
            log[i]
        );
        assert_eq!(log[i]["winner"].as_str(), winner);
    }
    Ok(())
}
#[test]
fn no_ghost_bid_if_domestic_yard_cannot_deliver() -> R<()> {
    let w = world()?;
    let mut r = access::Registry::default();
    let mut y = yards();
    y[0].queue = 500;
    r.register(&w.player_polity_id, y[0].clone())?;
    let other = w
        .polities
        .keys()
        .find(|c| **c != w.player_polity_id)
        .unwrap();
    r.register(other, y[1].clone())?;
    assert!(choose(buyer(1, 1000), &r.eligible(&w, &w.player_polity_id)).is_none());
    Ok(())
}

#[test]
fn sovereign_cash_conserved_and_default_hits_capital() -> R<()> {
    let mut w = world()?;
    let id = w.player_polity_id.clone();
    let s = Seat::Lord {
        polity_id: id.clone(),
    };
    let a = AccountId::Polity(id.clone());
    let b = AccountId::Bank(id.clone());
    let cash = w.ledger.balance(&a) + w.ledger.balance(&b);
    let v = banking::view(&w, &s).unwrap();
    assert!(banking::operate(&mut w, &s, "borrow", v.available + Milli(1), 60).is_err());
    banking::operate(&mut w, &s, "borrow", v.available, 60)?;
    assert_eq!(cash, w.ledger.balance(&a) + w.ledger.balance(&b));
    assert!(w.ledger.balance(&b) >= v.reserve);
    assert_eq!(banking::view(&w, &s).unwrap().available, Milli::ZERO);
    let amount = w.ledger.balance(&a);
    w.ledger
        .transfer(a, AccountId::Households(id), amount, "test", None)?;
    w.clock.day += 60;
    assert!(!banking::settle(&mut w)?.is_empty());
    let after = banking::view(&w, &s).unwrap();
    assert_eq!(after.equity, v.equity - v.available);
    assert_eq!(after.available, Milli::ZERO);
    w.ledger.verify_invariants()?;
    Ok(())
}
#[test]
fn bond_and_deposit_use_real_cash() -> R<()> {
    let mut w = world()?;
    let id = w.player_polity_id.clone();
    let s = Seat::Lord {
        polity_id: id.clone(),
    };
    let hh = AccountId::Households(id.clone());
    let cash = w.ledger.balance(&hh);
    let ext = w.ledger.balance(&AccountId::External);
    let m = Milli::from_int(100);
    let rec = engine::apply_command(
        &mut w,
        &CommandEnvelope {
            room_id: "lab".into(),
            seat: s.clone(),
            server_seq: 1,
            nonce: 1,
            target_day: None,
            cmd: SeatCommand::IssueWarBond { amount: m },
        },
    );
    assert!(rec.ok, "{}", rec.message);
    assert_eq!(w.ledger.balance(&hh), cash - m);
    assert_eq!(ext, w.ledger.balance(&AccountId::External));
    banking::operate(&mut w, &s, "deposit", m, 0)?;
    assert_eq!(banking::view(&w, &s).unwrap().deposit, m);
    banking::operate(&mut w, &s, "withdraw", m, 0)?;
    assert!(banking::operate(&mut w, &s, "withdraw", m, 0).is_err());
    advance(&mut w, 30)?;
    assert!(w
        .ledger
        .recent_postings
        .iter()
        .any(|t| t.to == hh && t.reason.contains("战争债券") && t.amount == Milli::from_int(1)));
    w.ledger.verify_invariants()?;
    Ok(())
}
#[test]
fn expansion_finance_and_failure() -> R<()> {
    let r = run_project(seed_for(true), 0, true)?;
    assert_eq!(r["ships"], 1);
    assert_eq!(r["debt"].as_f64(), Some(0.0));
    assert_eq!(r["principal"].as_f64(), Some(1600.0));
    assert!(r["interest_quote"].as_f64().unwrap() > 0.);
    assert_eq!(
        r["interest_paid"],
        json!(banking::interest(
            Milli::from_int(1600),
            800,
            r["day"].as_u64().unwrap()
        ))
    );
    let f = run_project(seed_for(false), 0, true)?;
    assert_eq!(f["debt"], r["principal"]);
    assert!(
        finance::gap(Milli(0), Milli(0), Milli(10), Milli(100), Milli(50))
            < finance::gap(Milli(0), Milli(0), Milli(10), Milli(100), Milli(0))
    );
    Ok(())
}

#[test]
fn cashflow_and_bank_run() -> R<()> {
    let r = stress::report()?;
    assert_eq!(
        r["timely"]["treasury"],
        r["insolvent"]["wait_for_release"]["treasury"]
    );
    assert!(
        (r["timely"]["treasury"].as_f64().unwrap()
            - r["insolvent"]["rescue"]["treasury"].as_f64().unwrap()
            - 500.)
            .abs()
            < 0.001
    );
    assert_eq!(r["weak"][4]["overdue_after"].as_f64(), Some(0.0));
    assert_eq!(r["weak"][4]["state_outlay"].as_f64(), Some(3753.0));
    assert_eq!(r["insolvent"]["rescue"]["project"]["ships"], 1);
    assert_eq!(
        r["insolvent"]["rescue"]["cash_to_households"].as_f64(),
        Some(1150.0)
    );
    assert_eq!(r["weak"][3]["receivership"], true);
    assert_eq!(r["covered"][5]["receivership"], false);
    assert_eq!(r["insolvent"]["expansion_required"]["ships"], 0);
    assert_eq!(r["insolvent"]["existing_capacity_only"]["ships"], 1);
    assert_eq!(r["timely"]["expansion_required"]["ships"], 1);
    assert_eq!(
        r["insolvent"]["household_claim_after"].as_f64(),
        Some(920.0)
    );
    assert_eq!(r["insolvent"]["outstanding"].as_f64(), Some(0.0));
    let cure = &r["insolvent"]["market_cure"];
    assert_eq!(cure["yard_credit_before"].as_f64(), Some(0.0));
    assert!(cure["company_receipts"].as_f64().unwrap() >= 1600.);
    assert_eq!(cure["project_with_purchase_funds_released"]["ships"], 1);
    assert_eq!(
        cure["project_with_purchase_funds_released"]["principal"].as_f64(),
        Some(0.0)
    );
    assert!(cure["arrears_day30"].as_f64().unwrap() > cure["arrears_day10"].as_f64().unwrap());
    assert!(cure["rights_sale_proceeds"].as_f64().unwrap() > 0.);
    assert_eq!(cure["arrears_after"].as_f64(), Some(0.0));
    assert!(cure["yard_credit_after"].as_f64().unwrap() > 0.);
    assert_eq!(cure["tax_right"]["left"], 59);
    assert!(cure["tax_right"]["paid"].as_f64().unwrap() > 0.);
    assert_eq!(r["insolvent"]["external_delta"].as_f64(), Some(0.0));
    Ok(())
}

#[test]
fn offering_routes_cash_without_replay_or_dilution_on_resale() -> R<()> {
    use sc_core::v2::exchange;
    let mut w = world()?;
    let cid = w.player_corp_id.clone();
    let seat = Seat::Corp {
        corp_id: cid.clone(),
    };
    let lord = Seat::Lord {
        polity_id: w.player_polity_id.clone(),
    };
    let founder = AccountId::Founder(cid.clone());
    let corp = AccountId::Corp(cid);
    let external = w.ledger.balance(&AccountId::External);
    let pid = w.player_polity_id.clone();
    let investor = |id: &str| {
        if id == "public" {
            AccountId::Households(pid.clone())
        } else {
            AccountId::NobleHouse(id.to_owned())
        }
    };
    for action in ["issue", "sell", "inject"] {
        let before = exchange::view(&w, &seat).unwrap();
        let quote = before
            .choices
            .iter()
            .find(|x| x.action == action)
            .ok_or("missing offer")?;
        let balances = w.ledger.balances.clone();
        let old_firm = w.ledger.balance(&corp);
        let old_personal = w.ledger.balance(&founder);
        assert!(exchange::trade(&mut w, &lord, &quote.quote).is_err());
        assert_eq!(balances, w.ledger.balances);
        exchange::trade(&mut w, &seat, &quote.quote)?;
        let after = exchange::view(&w, &seat).unwrap();
        assert_eq!(
            after.total,
            before.total + if action == "issue" { quote.shares } else { 0 }
        );
        assert_eq!(
            after.positions.iter().map(|(_, n)| *n).sum::<i64>(),
            after.total
        );
        assert_eq!(after.control, quote.retained);
        assert_eq!(w.ledger.balance(&corp) - old_firm, quote.company);
        assert_eq!(w.ledger.balance(&founder) - old_personal, quote.personal);
        match action {
            "issue" => assert!(quote.company.raw() > 0 && quote.personal.raw() == 0),
            "sell" => assert!(quote.personal.raw() > 0 && quote.company.raw() == 0),
            _ => assert_eq!(w.ledger.balance(&founder), Milli::ZERO),
        }
        assert_eq!(
            quote.fills.iter().map(|(_, n, _)| *n).sum::<i64>(),
            quote.shares
        );
        for (id, _, payment) in &quote.fills {
            let a = investor(id);
            assert_eq!(balances[&a] - w.ledger.balance(&a), *payment);
        }
        let settled = w.ledger.balances.clone();
        assert!(exchange::trade(&mut w, &seat, &quote.quote).is_err());
        assert_eq!(settled, w.ledger.balances);
        assert_eq!(w.ledger.balance(&AccountId::External), external);
        w.ledger.verify_invariants()?;
    }
    Ok(())
}

#[test]
fn dividends_preserve_rounding_remainder_and_operating_floor() -> R<()> {
    use sc_core::v2::exchange;
    let mut w = world()?;
    let cid = w.player_corp_id.clone();
    let seat = Seat::Corp {
        corp_id: cid.clone(),
    };
    let corp = AccountId::Corp(cid.clone());
    let founder = AccountId::Founder(cid.clone());
    let q = exchange::view(&w, &seat)
        .unwrap()
        .choices
        .into_iter()
        .find(|x| x.action == "issue")
        .ok_or("no issue")?;
    exchange::trade(&mut w, &seat, &q.quote)?;
    let before = w.ledger.balances.clone();
    let room = Milli(123457);
    let floor = w.ledger.balance(&corp) - room;
    exchange::distribute(&mut w, &cid, Milli::from_int(1000), floor)?;
    let total = exchange::view(&w, &seat).unwrap().total;
    assert_eq!(w.ledger.exchange.last_dividend, room);
    assert_eq!(w.ledger.balance(&corp), floor);
    let mut distributed = Milli::ZERO;
    for (id, n) in &w.ledger.exchange.owners {
        let owner = if id == "public" {
            AccountId::Households(w.player_polity_id.clone())
        } else {
            AccountId::NobleHouse(id.clone())
        };
        let paid = w.ledger.balance(&owner) - before[&owner];
        assert_eq!(paid, Milli(room.raw() * n / total));
        distributed += paid;
    }
    assert_eq!(
        distributed + w.ledger.balance(&founder)
            - before.get(&founder).copied().unwrap_or_default(),
        room
    );
    let balances = w.ledger.balances.clone();
    exchange::distribute(&mut w, &cid, Milli::from_int(1000), floor)?;
    exchange::distribute(&mut w, &cid, Milli(-1000), Milli::ZERO)?;
    assert_eq!(w.ledger.balances, balances);
    w.ledger.verify_invariants()?;
    Ok(())
}

#[test]
fn fiscal_right_expires_after_sixty_settlements_and_cannot_be_double_sold() -> R<()> {
    use sc_core::v2::exchange;
    let mut w = world()?;
    advance(&mut w, 30)?;
    let s = Seat::Lord {
        polity_id: w.player_polity_id.clone(),
    };
    let treasury = AccountId::Polity(w.player_polity_id.clone());
    let offer = exchange::view(&w, &s)
        .unwrap()
        .choices
        .into_iter()
        .find(|x| x.action == "assign")
        .ok_or("no tax bid")?;
    let buyer = AccountId::NobleHouse(offer.fills[0].0.clone());
    let opening = w.ledger.balance(&buyer);
    let initial = w.ledger.balance(&treasury);
    exchange::trade(&mut w, &s, &offer.quote)?;
    assert_eq!(w.ledger.balance(&treasury) - initial, offer.treasury);
    assert_eq!(opening - w.ledger.balance(&buyer), offer.treasury);
    assert!(exchange::trade(&mut w, &s, &offer.quote).is_err());
    let planet = w.ledger.exchange.right.as_ref().unwrap().planet.clone();
    let mut paid = Milli::ZERO;
    // Isolate the tax waterfall, alternating profitable and zero-receipt months.
    for month in 1..=60 {
        w.clock.day += 30;
        let gross = if month % 2 == 0 {
            Milli::from_int(100)
        } else {
            Milli::ZERO
        };
        w.governance
            .planets
            .get_mut(&planet)
            .unwrap()
            .last_tax_remitted = gross;
        exchange::tax(&mut w)?;
        paid += gross.mul_bp_floor(2000);
        assert_eq!(w.ledger.balance(&buyer), opening - offer.treasury + paid);
        assert_eq!(w.ledger.balance(&treasury), initial + offer.treasury - paid);
        if month < 60 {
            let r = w.ledger.exchange.right.as_ref().unwrap();
            assert_eq!(r.left, 60 - month);
            assert_eq!(r.paid, paid);
        }
        w.ledger.verify_invariants()?;
    }
    assert!(w.ledger.exchange.right.is_none());
    let before = w.ledger.balances.clone();
    w.clock.day += 30;
    exchange::tax(&mut w)?;
    assert_eq!(w.ledger.balances, before);
    Ok(())
}
