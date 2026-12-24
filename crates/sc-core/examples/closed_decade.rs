//! Paired experiment. By default only diplomacy is pinned.
//! --batch separately awards three cruisers at the public benchmark on day zero.
use sc_core::v2::{
    ai::V2AiWeights,
    engine::{new_world_v2, step_day_v2},
    types::*,
};
use sc_core::{milli::Milli, v2::contracts};
fn main() {
    let months = 120;
    // Optional stress only. Move excess supplier working cash to residents
    // once at inception, keeping the previous month's labour and inputs.
    let tight = std::env::args().any(|s| s == "--tight");
    let batch = tight || std::env::args().any(|s| s == "--batch");
    println!("seed,war,year,signed,big_signed,big_value,big_completed,big_defaulted,ships_delivered,treasury,year_tax,colonies,freighters,from_player,capacity,free,carrier_cash,company_delivered,unsold,money,defeated,year_low,full_months,months_on_order,company_cash,distress,households,big_to_player,all_to_player,loan_count,issued_milli,repaid_milli,interest_milli,principal_milli,overdue_milli,defaults,npc_batches,npc_spend_milli,npc_physical_deliveries,player_batches,player_spend_milli,alloy_scale_milli,tech_scale_milli,initial_deliveries,initial_defaults,batch");
    for seed in ["freight-a", "freight-b", "freight-c"] {
        let spec = GalaxySpec {
            map_seed: seed.into(),
            system_count: 30,
            empire_count: 2,
            use_static_test_map: false,
        };
        let original = new_world_v2(
            "paired".into(),
            &spec,
            "领主".into(),
            "船厂".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let id = &original.player_polity_id;
        let other = original.polities.keys().find(|s| *s != id).unwrap();
        for war in [false, true] {
            let mut w = original.clone();
            let ai = V2AiWeights::default();
            let start = w.clock.day;
            let money = w.ledger.cumulative_external_flow;
            if tight {
                let capital = w.polities[id].capital_planet_id.clone();
                for f in w
                    .galaxy
                    .planets
                    .get_mut(&capital)
                    .unwrap()
                    .dev
                    .firms
                    .values_mut()
                    .filter(|f| {
                        matches!(
                            f.sector,
                            FirmSector::HeavyAlloy
                                | FirmSector::HiTech
                                | FirmSector::Mining
                                | FirmSector::RareGas
                                | FirmSector::EnergyGrid
                        )
                    })
                {
                    let acc = AccountId::DomesticFirm(f.id.clone());
                    let surplus = (w.ledger.balance(&acc) - f.last_wage_cost - f.last_input_cost)
                        .max(Milli::ZERO);
                    w.ledger
                        .transfer(
                            acc.clone(),
                            AccountId::Households(id.clone()),
                            surplus,
                            "一次性分红压力情景",
                            None,
                        )
                        .unwrap();
                    f.cash = w.ledger.balance(&acc);
                }
            }
            let initial = if batch {
                let corp = w.player_corp_id.clone();
                let spec = RfqSpec {
                    hull_class: HullClass::Cruiser,
                    quantity: 3,
                    min_armor_milli: 1,
                    min_firepower_milli: 1,
                    min_delta_v_milli: 1,
                    max_crew_nominal: 1000,
                    deadline_day: start + 720,
                    price_cap_per_ship: Milli::from_int(8500),
                };
                let deal = contracts::publish_rfq(&mut w, id, "首批三舰".into(), spec).unwrap();
                let price = w.contracts.tenders[&deal].npc_anchor.unit_price;
                assert!(price <= Milli::from_int(8500));
                contracts::submit_rfq_quote(&mut w, &corp, &deal, "bp_cruiser_mk1", price).unwrap();
                contracts::award_rfq(&mut w, id, &deal, true).unwrap();
                Some(deal)
            } else {
                None
            };
            let mut seen = std::collections::BTreeSet::new();
            let mut prev = (0, 0, 0);
            let mut annual = (0, 0, 0i64, 0i64);
            let mut low = i64::MAX;
            let mut full = 0;
            let mut waiting = 0;
            for day in 1..=months * 30 {
                for (a, b) in [(id, other), (other, id)] {
                    w.polities.get_mut(a).unwrap().diplomacy.insert(
                        b.clone(),
                        if war {
                            DiplomaticState::War { war_score_bp: 0 }
                        } else {
                            DiplomaticState::Peace
                        },
                    );
                }
                step_day_v2(&mut w, &ai).unwrap();
                w.ledger.verify_invariants().unwrap();
                assert_eq!(w.clock.day, start + day);
                assert_eq!(w.ledger.cumulative_external_flow, money);
                let pol = &w.polities[id];
                let orders = || {
                    w.contracts
                        .procurements
                        .values()
                        .filter(|p| &p.buyer_polity == id)
                };
                let big = || orders().filter(|p| p.total_price.raw() >= 3_000_000);
                for (k, p) in &w.contracts.procurements {
                    if &p.buyer_polity == id && seen.insert(k.clone()) {
                        annual.0 += 1;
                        if p.total_price.raw() >= 3_000_000 {
                            annual.1 += 1;
                            annual.2 += p.total_price.raw();
                        }
                    }
                }
                low = low.min(w.ledger.balance(&AccountId::Polity(id.clone())).raw());
                if day % 30 == 0 {
                    let r = sc_core::v2::mobilization::report(&w, id);
                    full += u32::from(r.freight_free.raw() == 0);
                    waiting += u32::from(r.freight_ordered);
                    annual.3 += pol.last_monthly_tax_revenue.raw();
                }
                if day % 360 != 0 {
                    continue;
                }
                let now = (
                    big()
                        .filter(|p| p.status == ProcurementStatus::Completed)
                        .count(),
                    big()
                        .filter(|p| p.status == ProcurementStatus::Defaulted)
                        .count(),
                    orders()
                        .flat_map(|p| &p.lots)
                        .filter(|l| l.status == DeliveryLotStatus::Delivered)
                        .count(),
                );
                let r = sc_core::v2::mobilization::report(&w, id);
                let colonies = w
                    .galaxy
                    .planets
                    .values()
                    .filter(|p| {
                        p.owner_polity.as_ref() == Some(id)
                            && p.stage == ColonizationStage::Operational
                    })
                    .count();
                let stats = &r.upstream_credit;
                let npc = w.ledger.industry.get(id).cloned().unwrap_or_default();
                let yard = w
                    .ledger
                    .yard_batches
                    .get(&w.player_corp_id)
                    .copied()
                    .unwrap_or_default();
                let scale = |sector| {
                    w.galaxy
                        .planets
                        .values()
                        .filter(|p| p.owner_polity.as_ref() == Some(id))
                        .filter_map(|p| p.dev.firms.get(&sector))
                        .map(|f| f.installed_scale.raw())
                        .sum::<i64>()
                };
                let count = |status| {
                    initial.as_ref().map_or(0, |k| {
                        w.contracts.procurements[k]
                            .lots
                            .iter()
                            .filter(|l| l.status == status)
                            .count()
                    })
                };
                assert_eq!(stats.issued - stats.repaid, stats.principal);
                print!(
                    "{seed},{war},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                    day / 360,
                    annual.0,
                    annual.1,
                    annual.2 / 1000,
                    now.0 - prev.0,
                    now.1 - prev.1,
                    now.2 - prev.2,
                    w.ledger.balance(&AccountId::Polity(id.clone())).raw() / 1000,
                    annual.3 / 1000,
                    colonies,
                    r.freight_purchased,
                    r.freight_player_purchased,
                    r.freight_capacity.raw() / 1000,
                    r.freight_free.raw() / 1000,
                    r.freight_cash.raw() / 1000,
                    w.corps[&w.player_corp_id].total_deliveries,
                    w.ledger.offers.len(),
                    money.raw() / 1000,
                    pol.defeated,
                    low / 1000,
                    full,
                    waiting,
                    w.ledger.balance(&AccountId::Corp(w.player_corp_id.clone())).raw() / 1000,
                    w.corps[&w.player_corp_id].receivership_active,
                    w.ledger.balance(&AccountId::Households(id.clone())).raw() / 1000,
                    big().filter(|p|p.seller_is_player_corp).count(),
                    orders().filter(|p|p.seller_is_player_corp).count()
                );
                println!(
                    ",{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{batch}",
                    stats.loan_count,
                    stats.issued.raw(),
                    stats.repaid.raw(),
                    stats.interest_paid.raw(),
                    stats.principal.raw(),
                    stats.overdue.raw(),
                    stats.defaults,
                    npc.batches,
                    npc.spent.raw(),
                    npc.delivered,
                    yard.0,
                    yard.1.raw(),
                    scale(FirmSector::HeavyAlloy),
                    scale(FirmSector::HiTech),
                    count(DeliveryLotStatus::Delivered),
                    count(DeliveryLotStatus::Defaulted)
                );
                low = i64::MAX;
                full = 0;
                waiting = 0;
                prev = now;
                annual = (0, 0, 0, 0);
            }
        }
    }
}
