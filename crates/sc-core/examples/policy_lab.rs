//! Local experiment only. One decision per month, amounts in thousandths.
use sc_core::{
    milli::Milli,
    v2::{
        ai::V2AiWeights,
        engine::{new_world_v2, step_day_v2},
        types::*,
    },
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    month: u32,
    tax: BTreeMap<String, i64>,
    services: BTreeMap<String, i64>,
}
fn supply(w: &WorldV2) -> i128 {
    w.ledger
        .balances
        .iter()
        .filter(|(a, _)| **a != AccountId::External)
        .map(|(_, v)| i128::from(v.raw()))
        .sum()
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let spec = GalaxySpec {
        map_seed: std::env::args().nth(1).unwrap_or("lab".into()),
        ..Default::default()
    };
    let mut w = new_world_v2(
        "lab".into(),
        &spec,
        "Lord".into(),
        "Corp".into(),
        true,
        true,
        Default::default(),
    )?;
    let pid = w.player_polity_id.clone();
    let treasury = AccountId::Polity(pid.clone());
    let residents = AccountId::Households(pid.clone());
    let mut lines = io::stdin().lock().lines();
    let ai = V2AiWeights::default();
    let initial = supply(&w);
    loop {
        for _ in 0..DAYS_PER_MONTH_V2 {
            step_day_v2(&mut w, &ai)?;
            if let Some(reason) = &w.game_over_reason {
                return Err(reason.clone().into());
            }
        }
        let month = w.clock.month_index();
        let mut firms = BTreeMap::new();
        for (id, p) in &w.galaxy.planets {
            if p.owner_polity.as_ref() != Some(&pid)
                || p.stage != ColonizationStage::Operational
                || !matches!(
                    w.governance.planets.get(id).map(|r| &r.governance),
                    Some(PlanetGovernance::DirectRule)
                )
            {
                continue;
            }
            for (s, f) in &p.dev.firms {
                firms.insert(f.id.clone(),(id.clone(),*s,json!({"profit":f.last_gross_profit.raw(),"paid":f.last_tax_paid.raw(),"cash":w.ledger.balance(&AccountId::DomesticFirm(f.id.clone())).raw()})));
            }
        }
        let families: BTreeMap<_, _> = w
            .ledger
            .exchange
            .families
            .keys()
            .map(|id| {
                (
                    id.clone(),
                    w.ledger.balance(&AccountId::NobleHouse(id.clone())).raw(),
                )
            })
            .collect();
        let before = supply(&w);
        let resident_before = w.ledger.balance(&residents).raw();
        println!(
            "{}",
            json!({"month":month,"firms":firms.iter().map(|(k,v)|(k,&v.2)).collect::<BTreeMap<_,_>>(),"families":families,"treasury":w.ledger.balance(&treasury).raw(),"supply":before,"initial":initial})
        );
        io::stdout().flush()?;
        let Some(line) = lines.next() else { break };
        let d: Decision = serde_json::from_str(&line?)?;
        if d.month != month {
            return Err("stale decision".into());
        }
        let mut delta = 0i64;
        let mut spent = 0i64;
        for (key, target) in d.tax {
            let (id, s, _) = firms.get(&key).ok_or("unknown or non-direct firm")?;
            let f = w
                .galaxy
                .planets
                .get_mut(id)
                .unwrap()
                .dev
                .firms
                .get_mut(s)
                .unwrap();
            if !(0..=f.last_gross_profit.raw().max(0)).contains(&target) {
                return Err("invalid profit tax".into());
            }
            let account = AccountId::DomesticFirm(key);
            let diff = target - f.last_tax_paid.raw();
            let (from, to) = if diff >= 0 {
                (account.clone(), treasury.clone())
            } else {
                (treasury.clone(), account.clone())
            };
            w.ledger
                .transfer(from, to, Milli(diff.abs()), "lab tax adjustment", None)?;
            f.last_tax_paid = Milli(target);
            f.last_net_profit = f.last_gross_profit - f.last_tax_paid;
            f.cash = w.ledger.balance(&account);
            delta += diff;
        }
        for (id, amount) in d.services {
            if !(0..=*families.get(&id).ok_or("unknown family")?).contains(&amount) {
                return Err("invalid family spending".into());
            }
            w.ledger.transfer(
                AccountId::NobleHouse(id),
                residents.clone(),
                Milli(amount),
                "lab household services",
                None,
            )?;
            spent += amount;
        }
        w.ledger.verify_invariants()?;
        if w.ledger.balance(&residents).raw() - resident_before != spent {
            return Err("service payment mismatch".into());
        }
        if supply(&w) != before {
            return Err("policy changed money supply".into());
        }
        println!(
            "{}",
            json!({"month":month,"delta":delta,"services":spent,"treasury":w.ledger.balance(&treasury).raw(),"supply":supply(&w)})
        );
        io::stdout().flush()?;
        if lines.next().transpose()?.as_deref() != Some("next") {
            break;
        }
    }
    Ok(())
}
