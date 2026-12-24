//! cargo run --release -p sc-core --example cash_audit -- orbitB
//! CSV on stdout, checkpoints on stderr. Amounts use integer milli-credits.
use sc_core::v2::{
    ai::V2AiWeights,
    banking,
    engine::{new_world_v2, step_day_v2},
    types::*,
};
use std::collections::BTreeMap;
fn check_retention(w: &WorldV2, pc: &ProcurementContract) {
    if pc.status != ProcurementStatus::Active {
        return;
    }
    let balance = w.ledger.balance(&AccountId::Escrow {
        contract_id: pc.id.clone(),
        sub: EscrowSubAccount::Retention,
    });
    let expected: i64 = pc
        .lots
        .iter()
        .filter(|lot| !lot.retention_released)
        .map(|lot| {
            let price = lot.unit_price;
            (price - price.mul_bp_floor(3500) - price.mul_bp_floor(3000)).raw()
        })
        .sum();
    assert_eq!(balance.raw(), expected, "day {} {}", w.clock.day, pc.id);
}

fn main() {
    let seed = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "test827aa7".into());
    let mut w = new_world_v2(
        "cycle".into(),
        &GalaxySpec {
            map_seed: seed.clone(),
            ..Default::default()
        },
        "领主".into(),
        "船厂".into(),
        true,
        true,
        V2RulesConfig::default(),
    )
    .unwrap();
    let pid = w.player_polity_id.clone();
    let gov = AccountId::Polity(pid.clone());
    let weights = V2AiWeights {
        lord_ships_per_system_bp: 25000,
        ..Default::default()
    };
    // Optional stress case keeps part of the opening treasury in a locked
    // escrow for all ten years without changing total money or household cash.
    if let Some(locked) = std::env::args().nth(2).filter(|s| s != "0") {
        w.ledger
            .transfer(
                gov.clone(),
                AccountId::Escrow {
                    contract_id: "locked_for_stress".into(),
                    sub: EscrowSubAccount::Retention,
                },
                sc_core::milli::Milli::from_int(locked.parse().unwrap()),
                "stress",
                None,
            )
            .unwrap();
    }
    let opening = w.ledger.balances.clone();
    let money = w.ledger.cumulative_external_flow;
    w.ledger.audit = Some(BTreeMap::new());
    let mut batches = 0;
    let mut city = 0i128;
    let mut domestic = 0i128;
    let mut operator = 0i128;
    let mut service_tax = 0i128;
    let mut orders = BTreeMap::new();
    let mut low = w.ledger.balance(&gov);
    let mut income = BTreeMap::<AccountId, i128>::new();
    let mut spent = income.clone();
    eprintln!("seed,day,orders,treasury,minimum,taxes,spent,planets,ships,internal,transactions,city,domestic,operator_tax_and_share,service_tax,unpaid_exports");
    for day in 1..=3600 {
        step_day_v2(&mut w, &weights).unwrap();
        let pending = w.assets.pending_exports.len();
        if day % 30 == 0 {
            let p = &w.polities[&pid];
            city += i128::from(p.last_city_consumption_tax.raw());
            domestic += i128::from(p.last_domestic_corp_tax.raw());
            operator += i128::from(p.last_player_corp_tax.raw());
            service_tax += i128::from(w.ledger.cycles[&pid].service_tax.raw());
        }
        for pc in w.contracts.procurements.values().filter(|p| {
            p.buyer_polity == pid && p.hull_class == HullClass::Cruiser && p.lots.len() >= 4
        }) {
            check_retention(&w, pc);
            orders.insert(
                pc.id.clone(),
                (pc.total_price.raw(), pc.seller_id.clone(), pc.status),
            );
        }
        assert_eq!(w.clock.day, day);
        let cash = w.ledger.balance(&gov);
        low = low.min(cash);
        let Some(c) = w.ledger.cycles.get(&pid) else {
            continue;
        };
        if c.batches != batches || day % 360 == 0 {
            let planets = w
                .galaxy
                .planets
                .values()
                .filter(|p| {
                    p.owner_polity.as_ref() == Some(&pid)
                        && p.stage == ColonizationStage::Operational
                })
                .count();
            eprintln!(
                "{seed},{day},{},{},{},{},{},{planets},{},{},{},{city},{domestic},{operator},{service_tax},{pending}",
                c.batches,
                cash.raw(),
                low.raw(),
                c.taxes_since_first.raw(),
                c.spent_since_first.raw(),
                w.corps[&w.player_corp_id].total_deliveries,
                money.raw(),
                w.ledger.tx_count
            );
            if c.batches > batches && batches > 0 {
                assert!(c.available().raw() >= 0);
            }
            batches = c.batches;
        }
        if day % 30 != 0 {
            continue;
        }
        w.ledger.verify_invariants().unwrap();
        assert_eq!(money, w.ledger.cumulative_external_flow);
        let bank = banking::view(
            &w,
            &Seat::Lord {
                polity_id: pid.clone(),
            },
        )
        .unwrap();
        assert_eq!(bank.principal.raw(), 0);
        income.clear();
        spent.clear();
        for ((a, b), amount) in w.ledger.audit.as_ref().unwrap() {
            assert!(!matches!(a, AccountId::External) && !matches!(b, AccountId::External));
            *spent.entry(a.clone()).or_default() += *amount;
            *income.entry(b.clone()).or_default() += *amount;
        }
        // Include accounts opened and closed between snapshots, even zeroed escrows.
        let mut accounts = opening.clone();
        for a in income
            .keys()
            .chain(spent.keys())
            .chain(w.ledger.balances.keys())
        {
            accounts.entry(a.clone()).or_default();
        }
        if day == 3600 {
            println!("account,opening,incoming,outgoing,closing");
        }
        for (a, start) in accounts {
            let credit = income.get(&a).copied().unwrap_or_default();
            let debit = spent.get(&a).copied().unwrap_or_default();
            let end = w.ledger.balance(&a).raw();
            assert_eq!(
                i128::from(start.raw()) + credit - debit,
                i128::from(end),
                "{day} {a:?}"
            );
            if day == 3600 {
                let label = format!("{a:?}").replace('"', "\"\"");
                println!("\"{label}\",{},{credit},{debit},{end}", start.raw());
            }
        }
    }
    if let Some(path) = std::env::args().nth(3) {
        use std::{fs::File, io::Write};
        let mut f = File::create(path).unwrap();
        writeln!(f, "payer,recipient,amount").unwrap();
        for ((a, b), value) in w.ledger.audit.as_ref().unwrap() {
            let label = |a: &AccountId| format!("{a:?}").replace('"', "\"\"");
            writeln!(f, "\"{}\",\"{}\",{value}", label(a), label(b)).unwrap();
        }
    }
    assert_eq!(orders.len(), batches as usize);
    if let Some(path) = std::env::args().nth(4) {
        std::fs::write(path, format!("{orders:#?}")).unwrap();
    }
    // Optional run-off: follow final outstanding orders only.
    if let Some(path) = std::env::args().nth(5) {
        use std::{fs::File, io::Write};
        let mut f = File::create(path).unwrap();
        writeln!(f, "day,contract,status,escrow,paid_to_seller,price").unwrap();
        for (id, (price, seller, state)) in &orders {
            if *state != ProcurementStatus::Active {
                continue;
            }
            for _ in 0..=360 {
                w.ledger.verify_invariants().unwrap();
                check_retention(&w, &w.contracts.procurements[id]);
                let status = w.contracts.procurements[id].status;
                let balance: i64 = w
                    .ledger
                    .balances
                    .iter()
                    .filter(
                        |(a, _)| matches!(a,AccountId::Escrow{contract_id,..} if contract_id==id),
                    )
                    .map(|(_, m)| m.raw())
                    .sum();
                let paid: i128 = w
                    .ledger
                    .audit
                    .as_ref()
                    .unwrap()
                    .iter()
                    .filter(|((from, to), _)| {
                        matches!(from,AccountId::Escrow{contract_id,..} if contract_id==id)
                            && matches!(to,AccountId::Corp(c) | AccountId::NpcEco(c) if c==seller)
                    })
                    .map(|(_, v)| *v)
                    .sum();
                writeln!(
                    f,
                    "{},{id},{status:?},{balance},{paid},{price}",
                    w.clock.day
                )
                .unwrap();
                if status != ProcurementStatus::Active {
                    assert_eq!(balance, 0);
                    assert_eq!(paid, i128::from(*price));
                    break;
                }
                step_day_v2(&mut w, &weights).unwrap();
            }
            assert_eq!(
                w.contracts.procurements[id].status,
                ProcurementStatus::Completed
            );
        }
    }
}
