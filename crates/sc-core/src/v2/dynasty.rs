//! Household wealth cohorts and parcels. A parcel conveys a share of the
//! landlord's net rent, never the right to levy taxes or appoint a governor.
use super::{banking, ledger::Posting, types::*};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Registry {
    pub members: BTreeSet<String>,
    pub parcels: BTreeMap<String, BTreeMap<String, u16>>,
    pub last_month: Option<u32>,
    pub paid: BTreeMap<String, Milli>,
    /// Gradual capital political influence in basis points (`0..=10_000`),
    /// decaying smoothly when a house loses land/power or relocates far from capital.
    #[serde(default)]
    pub influence_bp: BTreeMap<String, i32>,
    /// Houses displaced from a former fief (e.g. foreign conquest), subject to influence decay.
    #[serde(default)]
    pub displaced: BTreeSet<String>,
}

const MAX_CAPITAL_FAMILIES: usize = 6;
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

/// Pure-integer equilibrium capital political influence (`0..=10_000 bp`) for a family or house.
/// Landed houses far from the capital and displaced/landless ex-lords have sharply lower court pull.
pub fn target_influence_bp(w: &WorldV2, id: &str) -> i32 {
    let net_raw = wealth(w, id).raw().max(0);
    let wealth_score = ((i128::from(net_raw.min(10_000_000)) * 4_500) / 10_000_000) as i32;

    if let Some(h) = w.governance.houses.get(id) {
        if h.polity_id == w.player_polity_id {
            let active_fief = matches!(
                w.governance.planets.get(&h.planet_id).map(|r| &r.governance),
                Some(PlanetGovernance::FeudalFief { house_id, .. }) if house_id == id
            );
            if active_fief {
                let hops = w
                    .governance
                    .planets
                    .get(&h.planet_id)
                    .map(|r| r.effective_hops)
                    .unwrap_or(2)
                    .min(8) as i32;
                let dist_weight_bp = (10_000 - hops.min(6) * 1_100).clamp(3_000, 10_000);
                let land_prestige = (2_500 - hops * 550).max(0);
                let honors = h.honors_bp.clamp(0, 1_200);
                let mut target = (wealth_score * dist_weight_bp) / 10_000 + land_prestige + honors;
                match h.stance {
                    HouseStance::Revolting => target = 0,
                    HouseStance::Defiant | HouseStance::Ultimatum { .. } => target /= 3,
                    HouseStance::Restive => target = (target * 7_500) / 10_000,
                    HouseStance::Loyal => {}
                }
                return target.clamp(0, 10_000);
            }
            if h.stance == HouseStance::Revolting {
                return 0;
            }
            return (wealth_score / 4).clamp(0, 1_500);
        }
    }

    if w.ledger.exchange.families.contains_key(id) {
        if w.ledger.dynasties.displaced.contains(id) {
            return (wealth_score / 3).clamp(0, 1_500);
        }
        let capital_presence = if net_raw >= 700_000 {
            2_000
        } else {
            ((i128::from(net_raw) * 2_000) / 700_000) as i32
        };
        let b = &w.ledger.exchange;
        let total = (10_000 + b.issued).max(1);
        let shares_bonus = ((i128::from(b.owners.get(id).copied().unwrap_or(0).max(0)) * 1_500)
            / i128::from(total))
            .min(1_500) as i32;
        let right_bonus = if b.right.as_ref().is_some_and(|r| r.buyer == id) {
            1_000
        } else {
            0
        };
        return (wealth_score + capital_presence + shares_bonus + right_bonus).clamp(0, 10_000);
    }

    0
}

/// Current stored political influence (`0..=10_000 bp`), defaulting to initial equilibrium before first tick.
pub fn influence_bp(w: &WorldV2, id: &str) -> i32 {
    w.ledger
        .dynasties
        .influence_bp
        .get(id)
        .copied()
        .unwrap_or_else(|| target_influence_bp(w, id))
}

/// Record a family's pre-transition influence so migration or loss of land decays gradually rather than cliff-dropping.
pub(crate) fn snapshot_influence(w: &mut WorldV2, id: &str) {
    if !w.ledger.dynasties.influence_bp.contains_key(id) {
        let cur = target_influence_bp(w, id);
        w.ledger.dynasties.influence_bp.insert(id.to_string(), cur);
    }
}

/// Mark a displaced house that lost its fief so its capital political influence decays gradually.
pub(crate) fn mark_displaced(w: &mut WorldV2, id: &str) {
    snapshot_influence(w, id);
    w.ledger.dynasties.displaced.insert(id.to_string());
}

/// Read-only liquidation plan for a migrating family's parcels on planets other than `exclude_planet`.
/// Only funded landlords, capital families, or loyal houses can buy; unsold `bp` stays with `seller_id`.
pub(crate) fn plan_sell_family_parcels(
    w: &WorldV2,
    polity_id: &str,
    seller_id: &str,
    exclude_planet: &str,
    spent: &mut BTreeMap<AccountId, Milli>,
) -> (Vec<(String, String, u16, Milli, bool)>, u32) {
    let mut fills = Vec::new();
    let mut remaining_bp = 0u32;
    if polity_id != w.player_polity_id {
        return (fills, 0);
    }

    let planets: Vec<String> = w.ledger.dynasties.parcels.keys().cloned().collect();
    for planet in planets {
        if planet == exclude_planet {
            continue;
        }
        let Some(seller_bp) = w
            .ledger
            .dynasties
            .parcels
            .get(&planet)
            .and_then(|m| m.get(seller_id).copied())
            .filter(|&bp| bp > 0)
        else {
            continue;
        };
        let land_val = w
            .ledger
            .land
            .get(&planet)
            .map(|r| r.value)
            .unwrap_or(Milli::ZERO);
        if land_val.raw() <= 0 {
            remaining_bp += u32::from(seller_bp);
            continue;
        }

        let owner_opt = landlord(w, &planet);
        let mut candidates: Vec<(bool, i64, String, Milli)> = Vec::new();
        if let Some(ref own) = owner_opt {
            if own != seller_id {
                let acc = AccountId::NobleHouse(own.clone());
                let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
                let avail = (w.ledger.balance(&acc) - prior - Milli::from_int(300)).max(Milli::ZERO);
                if avail.raw() > 0 {
                    candidates.push((true, avail.raw(), own.clone(), avail));
                }
            }
        }
        let mut other_ids = BTreeSet::new();
        for id in w.ledger.exchange.families.keys() {
            if id != seller_id && owner_opt.as_deref() != Some(id.as_str()) {
                other_ids.insert(id.clone());
            }
        }
        for h in w.governance.houses.values() {
            if h.polity_id == polity_id
                && h.stance == HouseStance::Loyal
                && h.id != seller_id
                && owner_opt.as_deref() != Some(h.id.as_str())
            {
                other_ids.insert(h.id.clone());
            }
        }
        for bid in other_ids {
            let acc = AccountId::NobleHouse(bid.clone());
            let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
            let avail = (w.ledger.balance(&acc) - prior - Milli::from_int(500)).max(Milli::ZERO);
            if avail.raw() > 0 {
                candidates.push((false, avail.raw(), bid, avail));
            }
        }
        // Landlord buyback first, then wealthiest other family/house, deterministic ID tie-break.
        candidates.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let mut rem = seller_bp;
        for (is_landlord, _, bid, avail) in candidates {
            if rem == 0 {
                break;
            }
            let max_bp = ((i128::from(avail.raw()) * 10_000) / i128::from(land_val.raw()))
                .min(i128::from(rem)) as u16;
            if max_bp == 0 {
                continue;
            }
            let price = land_val.mul_bp_floor(i64::from(max_bp));
            if price.raw() <= 0 || price > avail {
                continue;
            }
            *spent.entry(AccountId::NobleHouse(bid.clone())).or_default() += price;
            fills.push((planet.clone(), bid, max_bp, price, is_landlord));
            rem -= max_bp;
        }
        // Fallback real domestic public buyer (`Households` within `banking::surplus`)
        // so migrating families can liquidate remaining capital/origin parcels for colonization
        // without fabricating cash.
        if rem > 0 {
            let hh_acc = AccountId::Households(polity_id.to_string());
            let prior = spent.get(&hh_acc).copied().unwrap_or(Milli::ZERO);
            let avail = (banking::surplus(w, polity_id) - prior).max(Milli::ZERO);
            let max_bp = ((i128::from(avail.raw()) * 10_000) / i128::from(land_val.raw()))
                .min(i128::from(rem)) as u16;
            if max_bp > 0 {
                let price = land_val.mul_bp_floor(i64::from(max_bp));
                if price.raw() > 0 && price <= avail {
                    *spent.entry(hh_acc).or_default() += price;
                    fills.push((planet.clone(), "public".to_string(), max_bp, price, false));
                    rem -= max_bp;
                }
            }
        }
        remaining_bp += u32::from(rem);
    }

    (fills, remaining_bp)
}

pub(crate) fn apply_sell_family_parcels(
    w: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    fills: &[(String, String, u16, Milli, bool)],
) -> Result<(u32, Milli), CoreError> {
    if fills.is_empty() {
        return Ok((0, Milli::ZERO));
    }
    let seller_acc = AccountId::NobleHouse(seller_id.to_string());
    let mut postings = Vec::with_capacity(fills.len());
    let mut sold_bp = 0u32;
    let mut proceeds = Milli::ZERO;
    for (planet, buyer, bp, price, _) in fills {
        if *bp == 0 || price.raw() <= 0 {
            continue;
        }
        let from_acc = if buyer == "public" {
            AccountId::Households(polity_id.to_string())
        } else {
            AccountId::NobleHouse(buyer.clone())
        };
        postings.push(Posting {
            from: from_acc,
            to: seller_acc.clone(),
            amount: *price,
            reason: format!("迁徙家族出售封地地块 ({planet})"),
            external_kind: None,
        });
        sold_bp += u32::from(*bp);
        proceeds += *price;
    }
    if !postings.is_empty() {
        w.ledger.commit_batch(postings)?;
    }
    for (planet, buyer, bp, price, is_landlord) in fills {
        if *bp == 0 || price.raw() <= 0 {
            continue;
        }
        if let Some(holders) = w.ledger.dynasties.parcels.get_mut(planet) {
            if let Some(cur) = holders.get_mut(seller_id) {
                *cur = cur.saturating_sub(*bp);
                if *cur == 0 {
                    holders.remove(seller_id);
                }
            }
            if !*is_landlord {
                *holders.entry(buyer.clone()).or_default() += *bp;
            }
        }
    }
    w.ledger.dynasties.parcels.retain(|_, h| !h.is_empty());
    Ok((sold_bp, proceeds))
}

const CANDIDATE_NOBLE_NAMES: &[&str] = &[
    "玄松家族",
    "清衡家族",
    "赤枫家族",
    "霜华家族",
    "北溟家族",
    "丹丘家族",
    "玉衡家族",
    "青梧家族",
    "南山家族",
    "景阳家族",
    "兰亭家族",
    "星澜家族",
    "望舒家族",
    "紫微家族",
    "墨渊家族",
    "临川家族",
];

/// Immediately emerge a new unlanded candidate noble family on the capital planet whenever
/// a noble leaves the capital to receive its first fief/colony. Strictly funded from real
/// `Households` surplus (zero money creation, preserving household living reserve).
pub(crate) fn spawn_capital_candidate_noble(
    w: &mut WorldV2,
    polity_id: &str,
) -> Result<Option<(String, String, Milli)>, CoreError> {
    if polity_id != w.player_polity_id {
        return Ok(None);
    }
    if w.ledger.exchange.families.len() >= MAX_CAPITAL_FAMILIES {
        return Ok(None);
    }
    let used_names: BTreeSet<&str> = w
        .ledger
        .exchange
        .families
        .values()
        .map(String::as_str)
        .chain(
            w.governance
                .houses
                .values()
                .filter(|h| h.polity_id == polity_id)
                .map(|h| h.name.as_str()),
        )
        .collect();
    let seq_idx = w.ledger.exchange.families.len()
        + w.governance
            .houses
            .values()
            .filter(|h| h.polity_id == polity_id)
            .count()
        + 1;
    let name = CANDIDATE_NOBLE_NAMES
        .iter()
        .copied()
        .find(|n| !used_names.contains(*n))
        .map(str::to_string)
        .unwrap_or_else(|| format!("首都新晋家族·{seq_idx}"));

    let surplus = banking::surplus(w, polity_id);
    let seed = if surplus >= Milli::from_int(1_000) {
        surplus
            .mul_bp_floor(1_000)
            .max(Milli::from_int(1_500))
            .min(surplus)
            .min(Milli::from_int(2_500))
    } else {
        surplus.min(Milli::from_int(1_000))
    };

    let id = w.ids.alloc("family");
    if seed.raw() > 0 {
        w.ledger.transfer(
            AccountId::Households(polity_id.to_string()),
            AccountId::NobleHouse(id.clone()),
            seed,
            format!("首都新晋候补贵族「{name}」自居民盈余分账立户"),
            None,
        )?;
    }
    w.ledger.exchange.families.insert(id.clone(), name.clone());
    let target = target_influence_bp(w, &id);
    let init_inf = (target / 2).clamp(800, target.max(800));
    w.ledger.dynasties.influence_bp.insert(id.clone(), init_inf);
    Ok(Some((id, name, seed)))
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
    let should_emerge = month % 12 == 0
        || (month % 6 == 0 && w.ledger.exchange.families.is_empty());
    let mut newly_emerged: Option<String> = None;
    if should_emerge && w.ledger.exchange.families.len() < MAX_CAPITAL_FAMILIES {
        let p = w.player_polity_id.clone();
        let savings = banking::surplus(w, &p)
            .mul_bp_floor(1000)
            .min(Milli::from_int(5_000));
        if savings >= Milli::from_int(1000) {
            let id = w.ids.alloc("family");
            w.ledger.transfer(
                AccountId::Households(p),
                AccountId::NobleHouse(id.clone()),
                savings,
                "富裕家庭资产从居民账户分账",
                None,
            )?;
            let label = if month % 12 == 0 {
                format!("新兴家族·{}", month / 12)
            } else {
                format!("新兴家族·{}年下", month / 12)
            };
            w.ledger.exchange.families.insert(id.clone(), label);
            newly_emerged = Some(id);
        }
    }
    if month % 12 == 0 {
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
    // Gradually drift capital political influence toward equilibrium (decay on distance/loss, organic ascent for new nobility).
    for id in &ids {
        let target = target_influence_bp(w, id);
        if let Some(cur) = w.ledger.dynasties.influence_bp.get_mut(id) {
            if *cur > target {
                let step = ((*cur - target + 11) / 12).clamp(1, 350);
                *cur = (*cur - step).max(target);
            } else if *cur < target {
                let step = ((target - *cur + 17) / 18).clamp(1, 250);
                *cur = (*cur + step).min(target);
            }
        } else {
            let init = if newly_emerged.as_deref() == Some(id.as_str()) {
                (target / 2).clamp(800, target)
            } else {
                target
            };
            w.ledger.dynasties.influence_bp.insert(id.clone(), init);
        }
    }
    w.ledger
        .dynasties
        .influence_bp
        .retain(|id, _| ids.contains(id));
    let keep_displaced: BTreeSet<String> = w
        .ledger
        .dynasties
        .displaced
        .iter()
        .filter(|id| {
            ids.contains(*id)
                && !(w.ledger.exchange.families.contains_key(*id)
                    && wealth(w, id) >= Milli::from_int(3_000)
                    && w.ledger.exchange.owners.get(*id).copied().unwrap_or(0) > 0)
        })
        .cloned()
        .collect();
    w.ledger.dynasties.displaced = keep_displaced;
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
