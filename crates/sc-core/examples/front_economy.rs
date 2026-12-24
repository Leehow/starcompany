//! Run with months and optionally "reverse" or "control". No forced occupation or subsidies.
use sc_core::v2::{
    ai::V2AiWeights,
    banking,
    engine::{new_world_v2, step_day_v2},
    military,
    types::*,
};
fn main() {
    let months = std::env::args()
        .nth(1)
        .map(|x| x.parse::<u64>().unwrap())
        .unwrap_or(24);
    let mode = std::env::args().nth(2).unwrap_or_else(|| "forward".into());
    let mut w = new_world_v2(
        "front".into(),
        &GalaxySpec {
            map_seed: "border-seven".into(),
            system_count: 128,
            empire_count: 7,
            use_static_test_map: false,
        },
        "王室".into(),
        "船厂".into(),
        true,
        true,
        V2RulesConfig::default(),
    )
    .unwrap();
    assert_eq!(w.polities.len(), 7);
    let mut pair = None;
    for a in w.polities.values() {
        for b in w.polities.values().filter(|b| b.id > a.id) {
            let x = &w.galaxy.systems[&a.capital_system_id];
            let y = &w.galaxy.systems[&b.capital_system_id];
            let v = (
                (x.x - y.x).pow(2) + (x.y - y.y).pow(2),
                a.id.clone(),
                b.id.clone(),
            );
            if pair.as_ref().is_none_or(|best| &v < best) {
                pair = Some(v)
            }
        }
    }
    let (_, mut a, mut b) = pair.unwrap();
    if mode == "reverse" {
        std::mem::swap(&mut a, &mut b)
    }
    if mode != "control" {
        military::set_diplomacy(&mut w, &a, &b, "declare_war").unwrap();
    }
    for id in [&a, &b] {
        sc_core::v2::policy::schedule(
            &mut w,
            id,
            "mobilization",
            None,
            sc_core::milli::Milli::from_int(50),
            true,
        )
        .unwrap();
    }
    let target = w.polities[&b].capital_system_id.clone();
    let start = w.clock.day;
    let mut entered = 0;
    let mut orders = 0;
    println!("month,polity,role,war,orders,incursion_days,treasury,tax,expense,bonds,loans,overdue,ships,pop,shortage_planets,occupied,support_bp,max_fatigue_bp,security,defense_limit");
    for day in 0..=months * 30 {
        if day % 30 == 0 {
            for (id, other, side) in [(&a, &b, "attacker"), (&b, &a, "defender")] {
                let p = &w.polities[id];
                let loan = banking::view(
                    &w,
                    &Seat::Lord {
                        polity_id: id.clone(),
                    },
                )
                .unwrap();
                let planets = w
                    .galaxy
                    .planets
                    .values()
                    .filter(|pl| pl.owner_polity.as_ref() == Some(id));
                let report = sc_core::v2::policy::report(&w, id);
                let support = report.support_bp;
                let fatigue = report
                    .state
                    .planets
                    .values()
                    .map(|x| x.fatigue_bp)
                    .max()
                    .unwrap_or(0);
                let security = report
                    .state
                    .planets
                    .values()
                    .map(|x| x.paid.to_f64())
                    .sum::<f64>();
                let credit = report.defense_limit.to_f64();
                println!("{},{id},{side},{},{orders},{entered},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{},{},{},{},{support},{fatigue},{security:.3},{credit:.3}",day/30,matches!(p.diplomacy.get(other),Some(DiplomaticState::War{..})),w.ledger.balance(&AccountId::Polity(id.clone())).to_f64(),p.last_monthly_tax_revenue.to_f64(),p.last_monthly_expense.to_f64(),p.war_bonds_issued.to_f64(),loan.principal.to_f64(),loan.overdue.to_f64(),p.fleets.values().map(|f|f.ship_ids.len()).sum::<usize>(),planets.clone().map(|pl|pl.population).sum::<i64>(),planets.filter(|pl|!pl.dev.economy.shortage_tags.is_empty()).count(),w.galaxy.systems.values().filter(|s|s.owner_polity.as_ref()==Some(id)&&s.occupied_by.as_ref()==Some(other)).count());
            }
        }
        if day == months * 30 || w.game_over_reason.is_some() {
            break;
        }
        if mode != "control"
            && day % 30 == 0
            && matches!(
                w.polities[&a].diplomacy.get(&b),
                Some(DiplomaticState::War { .. })
            )
        {
            let fleets: Vec<_> = w.polities[&a]
                .fleets
                .values()
                .filter(|f| f.owner_house.is_none() && f.route.is_empty() && f.system_id != target)
                .map(|f| f.id.clone())
                .collect();
            for f in fleets {
                match military::move_fleet(&mut w, &a, &f, &target) {
                    Ok(_) => orders += 1,
                    Err(e) => {
                        if day == 0 {
                            eprintln!("{e:?}")
                        }
                    }
                }
            }
        }
        step_day_v2(&mut w, &V2AiWeights::default()).unwrap();
        w.ledger.verify_invariants().unwrap();
        if w.polities[&a].fleets.values().any(|f| {
            !f.ship_ids.is_empty()
                && w.galaxy.systems[&f.system_id].owner_polity.as_ref() == Some(&b)
        }) {
            entered += 1;
        }
    }
    eprintln!(
        "elapsed={} end={:?}",
        w.clock.day - start,
        w.game_over_reason
    );
}
