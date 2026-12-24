//! Paired control experiment. Only bilateral diplomacy is pinned before each day.
use sc_core::v2::{
    ai::V2AiWeights,
    engine::{new_world_v2, step_day_v2},
    types::*,
};
fn main() {
    let months = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(12);
    println!("seed,war,months,hull,tendered,contracted,delivered,defaulted");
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
            for _ in 0..months * 30 {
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
            }
            eprintln!(
                "{seed} war={war} elapsed={} end={:?}",
                w.clock.day - start,
                w.game_over_reason
            );
            for hull in [
                HullClass::Corvette,
                HullClass::Destroyer,
                HullClass::Cruiser,
                HullClass::Battleship,
            ] {
                let offered: u32 = w
                    .contracts
                    .tenders
                    .values()
                    .filter(|t| &t.buyer_polity == id && t.spec.hull_class == hull)
                    .map(|t| t.spec.quantity)
                    .sum();
                let lots: Vec<_> = w
                    .contracts
                    .procurements
                    .values()
                    .filter(|p| &p.buyer_polity == id && p.hull_class == hull)
                    .flat_map(|p| p.lots.iter())
                    .collect();
                let count = |s| lots.iter().filter(|l| l.status == s).count();
                println!(
                    "{seed},{war},{months},{hull:?},{offered},{},{},{}",
                    lots.len(),
                    count(DeliveryLotStatus::Delivered),
                    count(DeliveryLotStatus::Defaulted)
                );
            }
        }
    }
}
