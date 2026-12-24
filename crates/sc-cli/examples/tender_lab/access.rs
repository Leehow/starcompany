//! Access belongs to the buyer's jurisdiction, not the bidder's self-description.
use super::*;
use sc_core::v2::{military::set_diplomacy, vic3_economy::open_market_partners};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Registry {
    by_country: BTreeMap<String, Yard>,
    pub blocked: BTreeSet<String>,
}
impl Registry {
    pub fn register(&mut self, country: &str, y: Yard) -> Result<(), &'static str> {
        if self.by_country.contains_key(country)
            || self.by_country.values().any(|a| a.name == y.name)
        {
            return Err("duplicate concession");
        }
        self.by_country.insert(country.into(), y);
        Ok(())
    }
    pub fn eligible(&self, w: &WorldV2, home: &str) -> Vec<Yard> {
        if !w.polities.get(home).is_some_and(|p| !p.defeated) {
            return vec![];
        }
        let partners = open_market_partners(w, home);
        self.by_country
            .iter()
            .filter(|(country, _)| {
                country.as_str() == home
                    || (!self.blocked.contains(*country)
                        && partners.contains(country)
                        && open_market_partners(w, country).iter().any(|s| s == home))
            })
            .map(|(_, y)| y.clone())
            .collect()
    }
}
fn snapshot(w: &WorldV2, reg: &Registry, stage: &str, budget: i64) -> serde_json::Value {
    let mut n = buyer(1, 1000);
    n.budget = budget;
    let list = reg.eligible(w, &w.player_polity_id);
    let winner = choose(n, &list).map(|p| p.offer.yard);
    json!({"stage":stage,"eligible":list.iter().map(|y|&y.name).collect::<Vec<_>>(),"winner":winner})
}
// The lab supplies contact by marking one surveyed capital. Treaty changes use the real engine.
pub fn scenarios() -> R<Vec<serde_json::Value>> {
    let mut w = world()?;
    let home = w.player_polity_id.clone();
    let others: Vec<_> = w.polities.keys().filter(|p| **p != home).cloned().collect();
    let mut reg = Registry::default();
    let mut out = vec![];
    for (country, y) in [&home, &others[0], &others[1]].into_iter().zip(yards()) {
        reg.register(country, y)?;
    }
    let cap = 16_000_000;
    out.push(snapshot(&w, &reg, "closed", cap));
    out.push(snapshot(&w, &reg, "closed_underfunded", 11_999_999));
    for (i, c) in others.iter().take(2).enumerate() {
        let sys = w.polities[c].capital_system_id.clone();
        w.galaxy
            .systems
            .get_mut(&sys)
            .unwrap()
            .surveyed_by
            .insert(home.clone());
        if i == 0 {
            out.push(snapshot(&w, &reg, "contact_only", cap));
        }
        set_diplomacy(&mut w, &home, c, "open_market")?;
        out.push(snapshot(
            &w,
            &reg,
            if i == 0 {
                "first_treaty"
            } else {
                "two_treaties"
            },
            cap,
        ));
    }
    reg.blocked.insert(others[0].clone());
    out.push(snapshot(&w, &reg, "bar_B", cap));
    reg.blocked.clear();
    set_diplomacy(&mut w, &home, &others[0], "declare_war")?;
    out.push(snapshot(&w, &reg, "war_B", cap));
    set_diplomacy(&mut w, &home, &others[1], "close_market")?;
    out.push(snapshot(&w, &reg, "closed_again", cap));
    Ok(out)
}
