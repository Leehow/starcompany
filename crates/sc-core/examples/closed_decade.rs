//! Paired experiment. By default only diplomacy is pinned.
//! --batch separately awards three cruisers at the public benchmark on day zero.
use sc_core::v2::{
    ai::V2AiWeights,
    engine::{new_world_v2, step_day_v2},
    types::*,
};
use sc_core::{milli::Milli, v2::contracts};
fn dump_ledger_audit(w: &WorldV2, seed: &str, war: bool, label: &str, home: &str, rival: &str) {
    let mut buckets: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    let mut top_firms: Vec<(i64, String)> = Vec::new();
    let mut top_npc: Vec<(i64, String)> = Vec::new();
    let mut top_houses: Vec<(i64, String)> = Vec::new();
    let mut top_local: Vec<(i64, String)> = Vec::new();

    let planet_owner = |pid: &str| -> String {
        w.galaxy
            .planets
            .get(pid)
            .and_then(|p| p.owner_polity.clone())
            .unwrap_or_else(|| "unowned".into())
    };
    let house_owner = |hid: &str| -> String {
        if let Some(h) = w.governance.houses.get(hid) {
            h.polity_id.clone()
        } else if w.ledger.exchange.families.contains_key(hid) {
            w.player_polity_id.clone()
        } else {
            "other".into()
        }
    };
    let gov_owner = |gid: &str| -> String {
        w.governance
            .governors
            .get(gid)
            .map(|g| g.polity_id.clone())
            .unwrap_or_else(|| "other".into())
    };
    let tag_pol = |p: &str| -> &'static str {
        if p == home {
            "home"
        } else if p == rival {
            "rival"
        } else {
            "other"
        }
    };

    let mut internal_sum = 0i64;
    for (acc, bal) in &w.ledger.balances {
        let raw = bal.raw();
        if raw == 0 || matches!(acc, AccountId::External) {
            continue;
        }
        internal_sum += raw;
        let key = match acc {
            AccountId::Households(p) => format!("{}:Households", tag_pol(p)),
            AccountId::Polity(p) => format!("{}:Polity", tag_pol(p)),
            AccountId::Bank(p) => format!("{}:Bank", tag_pol(p)),
            AccountId::DomesticCorpPool(p) => format!("{}:DomesticCorpPool", tag_pol(p)),
            AccountId::SurveyAgency(p) => format!("{}:SurveyAgency", tag_pol(p)),
            AccountId::Corp(cid) => {
                let hp = w
                    .corps
                    .get(cid)
                    .map(|c| c.host_polity_id.as_str())
                    .unwrap_or("other");
                format!("{}:Corp", tag_pol(hp))
            }
            AccountId::Founder(cid) => {
                let hp = w
                    .corps
                    .get(cid)
                    .map(|c| c.host_polity_id.as_str())
                    .unwrap_or("other");
                format!("{}:Founder", tag_pol(hp))
            }
            AccountId::DomesticFirm(fid) => {
                // firm:{planet_id}:{sector}
                let pid = fid
                    .strip_prefix("firm:")
                    .and_then(|s| s.rsplit_once(':').map(|(pl, _)| pl))
                    .unwrap_or("");
                let own = planet_owner(pid);
                top_firms.push((raw, format!("{}({fid})", tag_pol(&own))));
                format!("{}:DomesticFirm", tag_pol(&own))
            }
            AccountId::LocalAdmin(pid) => {
                let own = planet_owner(pid);
                top_local.push((raw, format!("{}({pid})", tag_pol(&own))));
                format!("{}:LocalAdmin", tag_pol(&own))
            }
            AccountId::NobleHouse(hid) => {
                let own = house_owner(hid);
                top_houses.push((raw, format!("{}({hid})", tag_pol(&own))));
                format!("{}:NobleHouse", tag_pol(&own))
            }
            AccountId::GovernorEstate(gid) => {
                let own = gov_owner(gid);
                format!("{}:GovernorEstate", tag_pol(&own))
            }
            AccountId::NpcEco(nid) => {
                top_npc.push((raw, nid.clone()));
                if let Some(p) = nid.strip_prefix("carrier:") {
                    format!("{}:NpcEco(carrier)", tag_pol(p))
                } else if let Some(p) = nid.strip_prefix("freighter_yard:") {
                    format!("{}:NpcEco(freighter_yard)", tag_pol(p))
                } else if nid.starts_with("locked_supply:") {
                    "home:NpcEco(locked_supply)".to_string()
                } else {
                    format!("npc:NpcEco({nid})")
                }
            }
            AccountId::Escrow { .. } => "shared:Escrow".to_string(),
            AccountId::External => unreachable!(),
        };
        *buckets.entry(key).or_insert(0) += raw;
    }

    eprintln!(
        "=== AUDIT [{seed} war={war} {label}] total_internal={} Cr (ext={}) ===",
        internal_sum / 1000,
        w.ledger.cumulative_external_flow.raw() / 1000
    );
    for (k, v) in &buckets {
        eprintln!("  {k:<32} {:>8} Cr ({v} mCr)", v / 1000);
    }
    top_firms.sort_by(|a, b| b.0.cmp(&a.0));
    top_houses.sort_by(|a, b| b.0.cmp(&a.0));
    top_local.sort_by(|a, b| b.0.cmp(&a.0));
    top_npc.sort_by(|a, b| b.0.cmp(&a.0));
    if !top_firms.is_empty() {
        let s: Vec<String> = top_firms
            .iter()
            .take(8)
            .map(|(v, n)| format!("{n}={}", v / 1000))
            .collect();
        eprintln!("  top_firms: {}", s.join(", "));
    }
    if !top_houses.is_empty() {
        let s: Vec<String> = top_houses
            .iter()
            .take(8)
            .map(|(v, n)| format!("{n}={}", v / 1000))
            .collect();
        eprintln!("  top_houses: {}", s.join(", "));
    }
    if !top_local.is_empty() {
        let s: Vec<String> = top_local
            .iter()
            .take(8)
            .map(|(v, n)| format!("{n}={}", v / 1000))
            .collect();
        eprintln!("  top_local_admin: {}", s.join(", "));
    }
    if !top_npc.is_empty() {
        let s: Vec<String> = top_npc
            .iter()
            .take(8)
            .map(|(v, n)| format!("{n}={}", v / 1000))
            .collect();
        eprintln!("  top_npc: {}", s.join(", "));
    }
}

fn main() {
    let months = 120;
    // Optional stress only. Move excess supplier working cash to residents
    // once at inception, keeping the previous month's labour and inputs.
    let tight = std::env::args().any(|s| s == "--tight");
    let batch = tight || std::env::args().any(|s| s == "--batch");
    let audit = std::env::args().any(|s| s == "--audit");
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
            if audit {
                dump_ledger_audit(&w, seed, war, "Y0", id, other);
            }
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
                if audit && matches!(day / 360, 1 | 5 | 10) {
                    dump_ledger_audit(&w, seed, war, &format!("Y{}", day / 360), id, other);
                }
            }
        }
    }
}
