//! Offline procurement experiment. No live rooms or saved games are modified.
mod access;
mod finance;
mod family;
mod market;
mod stress;
use sc_core::v2::banking;
#[cfg(test)]
mod tests;
use market::*;
use sc_core::{
    milli::Milli,
    v2::{ai::V2AiWeights, contracts, corp_industry, engine, types::*},
};
use serde_json::json;
use std::collections::BTreeMap;
use std::error::Error;
type R<T> = Result<T, Box<dyn Error>>;
fn requirements(qual: i64) -> BTreeMap<String, i64> {
    BTreeMap::from([
        ("armor".into(), 153000),
        ("firepower".into(), 274500),
        ("delta_v".into(), 4800),
        ("qualification".into(), qual),
    ])
}
fn buyer(day: i64, loss: i64) -> Need {
    Need {
        buyer: AccountId::Polity("empire_0".into()),
        mission: "cruiser".into(),
        budget: 16_000_000,
        deadline: 360,
        min: requirements(1),
        day_cost: day * 1000,
        failure_loss: loss * 1000,
    }
}
fn yards() -> Vec<Yard> {
    // Scenario fixtures. No bidder is given a sale price.
    [
        ("A", 4400, 2000, 3000, 60, 17, 0, 0),
        ("B", 2200, 1200, 2800, 135, 11, 2, 0),
        ("C", 6200, 3100, 3700, 0, 18, 0, 1),
    ]
    .into_iter()
    .map(|(name, h, n, b, d, k, late, q)| Yard {
        name: name.into(),
        cash: 6_500_000,
        history: h * 1000,
        next_research: n * 1000,
        buffer: b * 1000,
        forecast: 1,
        delivered: 18,
        late,
        capabilities: requirements(q),
        tasks: vec![Task {
            axis: "qualification".into(),
            gain: 1,
            days: d,
            cost: 600000,
            passed: k,
            attempts: 18,
        }],
        materials: 1_800_000,
        labor: 200_000,
        queue: 0,
        build: 90,
        trial: 10,
    })
    .collect()
}
fn choose(n: Need, ys: &[Yard]) -> Option<Plan> {
    let mut r = Round::new(n.clone());
    let plans: Vec<_> = ys.iter().filter_map(|y| y.design(&n.min)).collect();
    for p in &plans {
        let _ = r.submit(p);
    }
    let name = r.close().ok()??.yard;
    plans.into_iter().find(|p| p.offer.yard == name)
}
fn advance(w: &mut WorldV2, days: u32) -> R<()> {
    for _ in 0..days {
        engine::step_day_v2(w, &V2AiWeights::default())?;
        w.ledger.verify_invariants()?;
    }
    Ok(())
}
fn world() -> R<WorldV2> {
    Ok(engine::new_world_v2(
        "lab".into(),
        &GalaxySpec {
            map_seed: "test827aa7".into(),
            ..Default::default()
        },
        "中央".into(),
        "A".into(),
        false,
        false,
        V2RulesConfig::default(),
    )?)
}
fn project(seed: u64, shock: u32) -> R<serde_json::Value> {
    run_project(seed, shock, false)
}
fn run_project(seed: u64, shock: u32, expand: bool) -> R<serde_json::Value> {
    in_world(world()?, seed, shock, expand)
}
fn in_world(mut w: WorldV2, seed: u64, shock: u32, expand: bool) -> R<serde_json::Value> {
    let start = w.clock.day;
    let pid = w.player_polity_id.clone();
    let cid = w.player_corp_id.clone();
    let corp = AccountId::Corp(cid.clone());
    let pol = AccountId::Polity(pid.clone());
    let bp = "bp_cruiser_mk1";
    let mut ys = yards();
    let q = corp_industry::quote_ship_build_jit(
        &w,
        &cid,
        bp,
        None,
        Some("contract"),
        JitProcurementChannel::AutoCheapest,
    );
    if !q.valid {
        return Err("JIT quote invalid".into());
    }
    let specs = &w.corps[&cid].blueprints[bp].specs;
    let a = &mut ys[0];
    a.cash = w.ledger.balance(&corp).raw();
    a.materials = q.grand_total_cash_due.raw();
    a.labor = 0;
    a.build = q.estimated_build_days;
    a.capabilities.extend([
        ("armor".into(), specs.armor_milli),
        ("firepower".into(), specs.firepower_milli),
        ("delta_v".into(), specs.delta_v_milli),
    ]);
    let mut n = buyer(6, 15000);
    n.buyer = pol.clone();
    n.budget = n.budget.min(w.ledger.balance(&pol).raw());
    n.deadline = 240;
    let mut registry = access::Registry::default();
    registry.register(&pid, ys[0].clone())?;
    for (c, y) in w
        .polities
        .keys()
        .filter(|c| **c != pid)
        .zip(ys.into_iter().skip(1))
    {
        registry.register(c, y)?;
    }
    let seat = Seat::Corp {
        corp_id: cid.clone(),
    };
    let bank = banking::view(&w, &seat).ok_or("no bank")?;
    let mut draw = Milli::ZERO;
    let mut quoted = Milli::ZERO;
    let mut round = Round::new(n.clone());
    let mut plans = vec![];
    for y in registry.eligible(&w, &pid) {
        if let Some(mut p) = y.design(&n.min) {
            if expand && y.name == "A" {
                // Scenario assumption: retain 5900 for ongoing operations. Yard is a reusable asset.
                let free = (Milli(y.cash) - Milli::from_int(5900)).max(Milli::ZERO);
                draw = finance::gap(
                    free,
                    Milli::from_int(YardScale::Medium.expand_capex_trade()),
                    Milli(p.research),
                    Milli(p.direct),
                    Milli(p.offer.price).mul_bp_floor(3500),
                );
                if draw > bank.available {
                    continue;
                }
                quoted = banking::interest(draw, bank.annual_bp, p.offer.eta as u64);
                p.offer.price += quoted.raw();
            }
            if round.submit(&p).is_ok() {
                plans.push(p)
            }
        }
    }
    if draw > bank.available && plans.is_empty() {
        return Ok(
            json!({"status":"CreditShortfall","required":draw,"available":bank.available,"ships":0}),
        );
    }
    let winner = round.close()?.ok_or("no award")?.yard;
    let plan = plans
        .into_iter()
        .find(|p| p.offer.yard == winner)
        .ok_or("missing bid")?;
    if plan.offer.yard != "A" {
        return Err("native adapter only supports A".into());
    }
    let price = Milli(plan.offer.price);
    let hold = AccountId::Escrow {
        contract_id: w.ids.alloc("development"),
        sub: EscrowSubAccount::SecurityReserve,
    };
    w.ledger
        .transfer(pol.clone(), hold.clone(), price, "预留合同款", None)?;
    if draw.raw() > 0 {
        banking::operate(&mut w, &seat, "borrow", draw, n.deadline + 30)?;
    }
    if expand {
        corp_industry::expand_assembly_yard(&mut w, &cid, YardScale::Medium)?;
    }
    let rd = Milli(plan.research);
    w.ledger.transfer(
        corp.clone(),
        AccountId::Households(pid.clone()),
        rd,
        "专项研制人工",
        None,
    )?;
    w.corps.get_mut(&cid).unwrap().monthly_rd_acc += rd;
    let qualification = plan.offer.eta - plan.build_days;
    // Overruns only occur in preproduction. No ship exists until the prototype passes.
    let elapsed = qualification.saturating_add(shock).min(n.deadline + 30);
    advance(&mut w, elapsed)?;
    let result = trial(&plan, seed, shock, n.deadline);
    let before = w.ledger.balance(&pol);
    w.ledger
        .transfer(hold.clone(), pol.clone(), price, "解除预留", None)?;
    w.ledger.close_account(&hold)?;
    if result == Outcome::Failed || result == Outcome::Default {
        w.ledger.verify_invariants()?;
        return Ok(
            json!({"debt":banking::view(&w,&seat).unwrap().principal,"status":format!("{result:?}"),"day":w.clock.day,"refund":w.ledger.balance(&pol)-before,"seller_rd_spent":rd,"ships":0,"held":w.ledger.balance(&hold)}),
        );
    }
    // Handoff uses a private world. Discard the whole run on an unexpected engine error.
    let spec = RfqSpec {
        hull_class: HullClass::Cruiser,
        quantity: 1,
        min_armor_milli: n.min["armor"],
        min_firepower_milli: n.min["firepower"],
        min_delta_v_milli: n.min["delta_v"],
        max_crew_nominal: 200,
        deadline_day: start + n.deadline as u64,
        price_cap_per_ship: Milli(n.budget),
    };
    let id = contracts::publish_rfq(&mut w, &pid, "巡洋舰验收".into(), spec)?;
    contracts::submit_rfq_quote(&mut w, &cid, &id, bp, price)?;
    contracts::award_rfq(&mut w, &pid, &id, true)?;
    let lot = w.contracts.procurements[&id].lots[0].lot_id.clone();
    let actual = corp_industry::quote_ship_build_jit(
        &w,
        &cid,
        bp,
        Some(&id),
        Some("contract"),
        JitProcurementChannel::AutoCheapest,
    );
    corp_industry::start_ship_build_v2(
        &mut w,
        &cid,
        bp,
        Some(&id),
        Some(&lot),
        None,
        Some("contract"),
        None,
        None,
        Some(actual.grand_total_cash_due),
        Some(&actual.quote_hash),
    )?;
    while w.clock.day <= start + n.deadline as u64 + 30
        && w.contracts.procurements[&id].status == ProcurementStatus::Active
    {
        advance(&mut w, 1)?
    }
    let lot = &w.contracts.procurements[&id].lots[0];
    let ship = lot.delivered_ship_id.clone().ok_or("no ship")?;
    if w.assets.ships[&ship].owner != OwnerId::Polity(pid.clone())
        || !lot.retention_released
        || !lot.progress_released
    {
        return Err("handoff incomplete".into());
    }
    w.ledger.verify_invariants()?;
    let retention = AccountId::Escrow {
        contract_id: id.clone(),
        sub: EscrowSubAccount::Retention,
    };
    let penalty = Milli(
        w.ledger
            .recent_postings
            .iter()
            .filter(|tx| tx.from == retention && tx.to == pol)
            .map(|tx| tx.amount.raw())
            .sum(),
    );
    for sub in [
        EscrowSubAccount::Advance,
        EscrowSubAccount::Progress,
        EscrowSubAccount::Retention,
    ] {
        if w.ledger.balance(&AccountId::Escrow {
            contract_id: id.clone(),
            sub,
        }) != Milli::ZERO
        {
            return Err("uncleared escrow".into());
        }
    }
    let v = banking::view(&w, &seat).unwrap();
    let paid = v.payoff + v.paid_interest - draw;
    if draw.raw() > 0 {
        banking::operate(&mut w, &seat, "repay", Milli::ZERO, 0)?;
    }
    w.ledger.verify_invariants()?;
    Ok(
        json!({"principal":draw,"interest_quote":quoted,"interest_paid":paid,"debt":banking::view(&w,&seat).unwrap().principal,"penalty":penalty,"status":if w.clock.day>start+n.deadline as u64{"Delayed"}else{"Delivered"},"day":w.clock.day,"predicted_days":plan.offer.eta,"price":price,"planned_direct":Milli(plan.direct),"actual_direct":actual.grand_total_cash_due,"seller_rd_spent":rd,"ship":ship,"ships":1,"held":w.ledger.balance(&hold)}),
    )
}
fn seed_for(success: bool) -> u64 {
    let p = yards()[0].design(&requirements(1)).unwrap();
    (0..10000)
        .find(|s| (trial(&p, *s, 0, 360) == Outcome::Delivered) == success)
        .unwrap()
}
fn main() -> R<()> {
    let ys = yards();
    let mut results = vec![];
    for (scenario, day, risk) in [
        ("economy", 1, 1000),
        ("reliability", 6, 15000),
        ("urgent", 90, 15000),
    ] {
        let n = buyer(day, risk);
        let p = choose(n, &ys).unwrap();
        results.push(json!({"case":scenario,"winner":p.offer.yard,"price":Milli(p.offer.price),"eta":p.offer.eta}));
    }
    let seed = seed_for(true);
    let mut follow = ys[0].clone();
    let first = follow.design(&requirements(1)).unwrap();
    follow.record_sale(&first);
    let repeat = follow.design(&requirements(1)).unwrap();
    let pass_count = (0..10000)
        .filter(|&s| trial(&first, s, 0, 360) == Outcome::Delivered)
        .count();
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"family":family::trace()?,"stress":stress::report()?,"households":finance::household_trace()?,"financed":run_project(seed,0,true)?,"qualification_pass_count_of_10000":pass_count,"repeat_if_all_reserves_already_funded":Milli(repeat.offer.price),"bids":ys.iter().map(|y|{let o=y.design(&requirements(1)).unwrap().offer;json!({"yard":o.yard,"price":Milli(o.price),"eta":o.eta,"technical_bp":o.success_bp,"schedule_bp":o.schedule_bp})}).collect::<Vec<_>>(),"market_access":access::scenarios()?,"open_market_awards":results,"native":[project(seed,0)?,project(seed_for(false),0)?,project(seed,100)?,project(seed,150)?]})
        )?
    );
    Ok(())
}
