//! Household wealth cohorts and parcels. A parcel conveys a share of the
//! landlord's net rent, never the right to levy taxes or appoint a governor.
use super::{banking, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Registry {
    pub members: BTreeSet<String>,
    pub parcels: BTreeMap<String, BTreeMap<String, u16>>,
    pub last_month: Option<u32>,
    pub paid: BTreeMap<String, Milli>,
}
fn landlord(w: &WorldV2, planet: &str) -> Option<String> {
    let pl = w.galaxy.planets.get(planet)?;
    if pl.owner_polity.as_ref() != Some(&w.player_polity_id)
        || pl.stage != ColonizationStage::Operational
    {
        return None;
    }
    if let PlanetGovernance::FeudalFief { house_id, .. } =
        &w.governance.planets.get(planet)?.governance
    {
        let h = w.governance.houses.get(house_id)?;
        if h.polity_id == w.player_polity_id && h.planet_id == planet {
            return Some(house_id.clone());
        }
    }
    None
}
fn family(w: &WorldV2, id: &str) -> bool {
    w.ledger.exchange.families.contains_key(id)
        || w.governance
            .houses
            .get(id)
            .is_some_and(|h| h.polity_id == w.player_polity_id)
}
fn cash(w: &WorldV2, id: &str) -> Milli {
    w.ledger.balance(&AccountId::NobleHouse(id.into()))
}
fn allocated(w: &WorldV2, planet: &str) -> i64 {
    w.ledger
        .dynasties
        .parcels
        .get(planet)
        .map_or(0, |p| p.values().map(|n| i64::from(*n)).sum())
}
/// Conservative net asset value. Share capital is marked at the shipyard's
/// cash less its recorded obligations. Uncertain future tax receipts are excluded.
pub fn wealth(w: &WorldV2, id: &str) -> Milli {
    let mut value = cash(w, id) + super::patrimony::stats(w, id).2;
    if let Some(h) = w.governance.houses.get(id) {
        value -= h.tax_arrears;
    }
    let b = &w.ledger.exchange;
    if let Some(n) = b.owners.get(id) {
        let cid = &w.player_corp_id;
        if let Some(c) = w.corps.get(cid) {
            let bank = banking::view(
                w,
                &Seat::Corp {
                    corp_id: cid.clone(),
                },
            )
            .map_or(Milli::ZERO, |v| v.payoff);
            let nav = (w.ledger.balance(&AccountId::Corp(cid.clone()))
                - bank
                - c.wages_payable
                - c.corp_bonds_issued
                - c.dividend_payable)
                .max(Milli::ZERO);
            value += Milli((nav.raw() as i128 * *n as i128 / (10000 + b.issued) as i128) as i64);
        }
    }
    for (planet, r) in &w.ledger.land {
        let Some(owner) = landlord(w, planet) else {
            continue;
        };
        let mut bp = w
            .ledger
            .dynasties
            .parcels
            .get(planet)
            .and_then(|v| v.get(id))
            .copied()
            .unwrap_or_default() as i64;
        if owner == id {
            bp += 10000 - allocated(w, planet)
        }
        value += r.value.mul_bp_floor(bp);
    }
    value
}
pub fn parcel_income(w: &WorldV2, id: &str) -> Milli {
    if w.ledger.dynasties.last_month != Some(w.clock.month_index()) {
        return Milli::ZERO;
    }
    w.ledger.dynasties.paid.get(id).copied().unwrap_or_default()
}
pub fn rank(w: &WorldV2, id: &str) -> String {
    if !family(w, id) {
        return "居民".into();
    }
    let landed = w.governance.houses.contains_key(id);
    let active = if w.ledger.dynasties.last_month.is_none() {
        wealth(w, id) >= Milli::from_int(1000)
    } else {
        w.ledger.dynasties.members.contains(id)
    };
    match (landed, active) {
        (true, true) => "显贵",
        (true, false) => "地方家族",
        (false, true) => "新兴家族",
        (false, false) => "普通家族",
    }
    .into()
}
/// Sell unencumbered parcels only. Cash and claims change hands together.
pub fn buy_parcel(w: &mut WorldV2, planet: &str, buyer: &str, bp: u16) -> Result<Milli, CoreError> {
    let err = || CoreError::InvalidAction("地块不可成交".into());
    let seller = landlord(w, planet).ok_or_else(err)?;
    if !family(w, buyer) || seller == buyer || bp == 0 || allocated(w, planet) + bp as i64 > 10000 {
        return Err(err());
    }
    let r = w.ledger.land.get(planet).ok_or_else(err)?;
    if r.month != Some(w.clock.month_index()) || (r.urban + r.farm).raw() <= 0 {
        return Err(err());
    }
    let price = r.value.mul_bp_floor(bp as i64);
    if price.raw() <= 0 || cash(w, buyer) < price {
        return Err(err());
    }
    w.ledger.transfer(
        AccountId::NobleHouse(buyer.into()),
        AccountId::NobleHouse(seller),
        price,
        "封地地块交易",
        None,
    )?;
    *w.ledger
        .dynasties
        .parcels
        .entry(planet.into())
        .or_default()
        .entry(buyer.into())
        .or_default() += bp;
    Ok(price)
}
pub fn update(w: &mut WorldV2) -> Result<(), CoreError> {
    let month = w.clock.month_index();
    if month == 0
        || w.ledger
            .dynasties
            .last_month
            .is_some_and(|prev| prev >= month)
    {
        return Ok(());
    }
    w.ledger.dynasties.paid.clear();
    // Rents first, so buyers never collect rent earned before their purchase.
    for (planet, parcels) in w.ledger.dynasties.parcels.clone() {
        let Some(owner) = landlord(w, &planet) else {
            continue;
        };
        let Some(r) = w
            .ledger
            .land
            .get(&planet)
            .filter(|r| r.month == Some(month))
        else {
            continue;
        };
        let net = (r.urban + r.farm - w.ledger.tribute.get(&planet).copied().unwrap_or_default())
            .min(cash(w, &owner));
        for (buyer, bp) in parcels {
            let pay = net.mul_bp_floor(bp as i64);
            if pay.raw() <= 0 || buyer == owner {
                continue;
            }
            let to = if family(w, &buyer) {
                AccountId::NobleHouse(buyer.clone())
            } else {
                AccountId::Households(w.player_polity_id.clone())
            };
            w.ledger.transfer(
                AccountId::NobleHouse(owner.clone()),
                to,
                pay,
                "地块净租金分配",
                None,
            )?;
            *w.ledger.dynasties.paid.entry(owner.clone()).or_default() -= pay;
            *w.ledger.dynasties.paid.entry(buyer).or_default() += pay;
        }
    }
    if month % 12 == 0 {
        let p = w.player_polity_id.clone();
        let savings = banking::surplus(w, &p).mul_bp_floor(1000);
        if savings >= Milli::from_int(1000) {
            let id = w.ids.alloc("family");
            w.ledger.transfer(
                AccountId::Households(p),
                AccountId::NobleHouse(id.clone()),
                savings,
                "富裕家庭资产从居民账户分账",
                None,
            )?;
            w.ledger
                .exchange
                .families
                .insert(id, format!("新兴家族·{}", month / 12));
        }
        // A cash-strapped landlord offers a tenth of the estate once a year.
        for planet in w.ledger.land.keys().cloned().collect::<Vec<_>>() {
            let Some(owner) = landlord(w, &planet) else {
                continue;
            };
            let r = &w.ledger.land[&planet];
            let price = r.value.mul_bp_floor(1000);
            if cash(w, &owner) >= Milli::from_int(300)
                || allocated(w, &planet) > 9000
                || price.raw() <= 0
                || r.month != Some(month)
                || (r.urban + r.farm).raw() <= 0
            {
                continue;
            }
            let bidder = w
                .ledger
                .exchange
                .families
                .keys()
                .filter(|id| cash(w, id) - price >= Milli::from_int(500))
                .max_by_key(|id| cash(w, id))
                .cloned();
            if let Some(id) = bidder {
                buy_parcel(w, &planet, &id, 1000)?;
            }
        }
    }
    let ids: BTreeSet<_> = w
        .ledger
        .exchange
        .families
        .keys()
        .chain(
            w.governance
                .houses
                .values()
                .filter(|h| h.polity_id == w.player_polity_id)
                .map(|h| &h.id),
        )
        .cloned()
        .collect();
    w.ledger.dynasties.members = ids
        .into_iter()
        .filter(|id| {
            wealth(w, id)
                >= Milli::from_int(if w.ledger.dynasties.members.contains(id) {
                    700
                } else {
                    1000
                })
        })
        .collect();
    w.ledger.dynasties.last_month = Some(month);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scenario() -> WorldV2 {
        super::super::engine::new_world_v2(
            "families".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                ..Default::default()
            },
            "星域".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }
    #[test]
    fn emergence_and_hysteresis_are_funded() {
        let mut w = scenario();
        let hh = AccountId::Households(w.player_polity_id.clone());
        let opening = w.ledger.balance(&hh);
        let ext = w.ledger.balance(&AccountId::External);
        let n = w.ledger.exchange.families.len();
        w.clock.day = 360;
        update(&mut w).unwrap();
        assert_eq!(w.ledger.exchange.families.len(), n + 1);
        let id = w
            .ledger
            .exchange
            .families
            .iter()
            .find(|(_, v)| v.starts_with("新兴家族"))
            .unwrap()
            .0
            .clone();
        assert_eq!(opening - w.ledger.balance(&hh), cash(&w, &id));
        let old = cash(&w, &id);
        update(&mut w).unwrap();
        assert_eq!(cash(&w, &id), old);
        for (target, active) in [(800, true), (690, false), (800, false), (1010, true)] {
            let a = AccountId::NobleHouse(id.clone());
            let diff = cash(&w, &id) - Milli::from_int(target);
            let (from, to, m) = if diff.raw() > 0 {
                (a, hh.clone(), diff)
            } else {
                (hh.clone(), a, Milli(-diff.raw()))
            };
            w.ledger.transfer(from, to, m, "测试收支", None).unwrap();
            w.clock.day += 30;
            update(&mut w).unwrap();
            assert_eq!(w.ledger.dynasties.members.contains(&id), active);
        }
        assert_eq!(w.ledger.balance(&AccountId::External), ext);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn parcel_moves_real_cash_and_only_future_net_rent() {
        let mut w = scenario();
        let pid = w.player_polity_id.clone();
        let cap = w.polities[&pid].capital_planet_id.clone();
        let mut pl = w.galaxy.planets[&cap].clone();
        let id = "test_estate".to_string();
        pl.id = id.clone();
        w.galaxy.planets.insert(id.clone(), pl);
        super::super::governance::enfeoff_noble(
            &mut w,
            &pid,
            &id,
            "苍栎家族".into(),
            3000,
            Milli::ZERO,
        )
        .unwrap();
        let seller = landlord(&w, &id).unwrap();
        let buyer = w.ledger.exchange.families.keys().next().unwrap().clone();
        w.clock.day = 30;
        let land = super::super::land::Rent {
            urban: Milli::from_int(100),
            farm: Milli::ZERO,
            value: Milli::from_int(1000),
            month: Some(1),
        };
        w.ledger.land.insert(id.clone(), land);
        w.ledger.tribute.insert(id.clone(), Milli::from_int(30));
        update(&mut w).unwrap();
        let start = cash(&w, &buyer);
        let sold = cash(&w, &seller);
        assert_eq!(
            buy_parcel(&mut w, &id, &buyer, 1000).unwrap(),
            Milli::from_int(100)
        );
        assert_eq!(start - cash(&w, &buyer), Milli::from_int(100));
        assert_eq!(cash(&w, &seller) - sold, Milli::from_int(100));
        assert!(buy_parcel(&mut w, &id, &buyer, 9001).is_err());
        assert_eq!(parcel_income(&w, &buyer), Milli::ZERO);
        w.clock.day = 60;
        w.ledger.land.get_mut(&id).unwrap().month = Some(2);
        update(&mut w).unwrap();
        assert_eq!(parcel_income(&w, &buyer), Milli::from_int(7));
        assert_eq!(parcel_income(&w, &seller), Milli::from_int(-7));
        assert_eq!(cash(&w, &buyer) + cash(&w, &seller), start + sold);
        w.governance.planets.get_mut(&id).unwrap().governance = PlanetGovernance::DirectRule;
        assert!(buy_parcel(&mut w, &id, &buyer, 1000).is_err());
        w.ledger.verify_invariants().unwrap();
    }
}
