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

fn dynasty_json(w: &WorldV2) -> Option<&serde_json::Value> {
    w.data()
        .merged_json_root
        .pointer("/governance/court_dynasty_policy/dynasty")
}

fn dynasty_i64(w: &WorldV2, key: &str, fallback: i64) -> i64 {
    dynasty_json(w)
        .and_then(|v| v.get(key))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback)
}

fn dynasty_daily_i64(w: &WorldV2, baked_key: &str, json_key: &str, fallback: i64) -> i64 {
    w.try_luts()
        .and_then(|l| l.rule_at(&format!("/dynasty_daily/{baked_key}")))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| dynasty_i64(w, json_key, fallback))
}

fn max_capital_families(w: &WorldV2) -> usize {
    dynasty_daily_i64(w, "max_capital_families", "max_capital_families", 6).max(1) as usize
}

fn candidate_noble_names(w: &WorldV2) -> Vec<String> {
    dynasty_json(w)
        .and_then(|v| v.get("candidate_noble_names"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            vec![
                "玄松家族".into(),
                "清衡家族".into(),
                "赤枫家族".into(),
                "霜华家族".into(),
                "北溟家族".into(),
                "丹丘家族".into(),
            ]
        })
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
            let base_sh = dynasty_i64(w, "base_shares", 10_000).max(1);
            value += Milli(
                (nav.raw() as i128 * *n as i128 / (base_sh + b.issued).max(1) as i128) as i64,
            );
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
/// Driven 100% by baked `/dynasty_daily/*` rules (`baked_ai.lua`, `DailyLuaCalls == 0`).
pub fn target_influence_bp(w: &WorldV2, id: &str) -> i32 {
    let net_raw = wealth(w, id).raw().max(0);
    let w_cap = dynasty_daily_i64(w, "wealth_cap_milli", "wealth_cap_milli", 10_000_000).max(1);
    let w_max_bp = dynasty_daily_i64(w, "wealth_max_score_bp", "wealth_max_score_bp", 4_500);
    let wealth_score = ((i128::from(net_raw.min(w_cap)) * i128::from(w_max_bp)) / i128::from(w_cap)) as i64;

    if let Some(h) = w
        .governance
        .houses
        .get(id)
        .filter(|h| h.polity_id == w.player_polity_id)
    {
        let active_fief = matches!(
            w.governance.planets.get(&h.planet_id).map(|r| &r.governance),
            Some(PlanetGovernance::FeudalFief { house_id, .. }) if house_id == id
        );
        if active_fief {
            let raw_hops = i64::from(
                w.governance
                    .planets
                    .get(&h.planet_id)
                    .map(|r| r.effective_hops)
                    .unwrap_or(2),
            );
            let max_hops = dynasty_daily_i64(w, "fief_max_hops", "fief_max_hops", 8).max(0);
            let hops = raw_hops.clamp(0, max_hops);
            let d_cap = hops.min(dynasty_daily_i64(w, "fief_dist_hop_cap", "fief_dist_hop_cap", 6));
            let decay_per_hop =
                dynasty_daily_i64(w, "fief_dist_decay_per_hop_bp", "fief_dist_decay_per_hop_bp", 1_100);
            let min_w =
                dynasty_daily_i64(w, "fief_dist_min_weight_bp", "fief_dist_min_weight_bp", 3_000);
            let dist_w = (10_000 - d_cap * decay_per_hop).clamp(min_w, 10_000);
            let prest_base =
                dynasty_daily_i64(w, "fief_prestige_base_bp", "fief_prestige_base_bp", 2_500);
            let prest_hop =
                dynasty_daily_i64(w, "fief_prestige_per_hop_bp", "fief_prestige_per_hop_bp", 550);
            let prestige = (prest_base - hops * prest_hop).max(0);
            let honors_cap =
                dynasty_daily_i64(w, "fief_honors_cap_bp", "fief_honors_cap_bp", 1_200);
            let honors = i64::from(h.honors_bp).clamp(0, honors_cap);
            let mut target = (wealth_score * dist_w) / 10_000 + prestige + honors;
            match h.stance {
                HouseStance::Revolting => target = 0,
                HouseStance::Defiant | HouseStance::Ultimatum { .. } => {
                    let div =
                        dynasty_daily_i64(w, "stance_defiant_div", "stance_defiant_div", 3).max(1);
                    target /= div;
                }
                HouseStance::Restive => {
                    let rest_bp =
                        dynasty_daily_i64(w, "stance_restive_bp", "stance_restive_bp", 7_500);
                    target = (target * rest_bp) / 10_000;
                }
                HouseStance::Loyal => {}
            }
            return target.clamp(0, 10_000) as i32;
        }
        if h.stance == HouseStance::Revolting {
            return 0;
        }
        let unlanded_div =
            dynasty_daily_i64(w, "unlanded_house_div", "unlanded_house_div", 4).max(1);
        let unlanded_cap =
            dynasty_daily_i64(w, "unlanded_house_cap_bp", "unlanded_house_cap_bp", 1_500);
        return (wealth_score / unlanded_div).clamp(0, unlanded_cap) as i32;
    }

    let b = &w.ledger.exchange;
    if b.families.contains_key(id) {
        if w.ledger.dynasties.displaced.contains(id) {
            let disp_div =
                dynasty_daily_i64(w, "displaced_family_div", "displaced_family_div", 3).max(1);
            let disp_cap =
                dynasty_daily_i64(w, "displaced_family_cap_bp", "displaced_family_cap_bp", 1_500);
            return (wealth_score / disp_div).clamp(0, disp_cap) as i32;
        }
        let pres_full = dynasty_daily_i64(
            w,
            "capital_presence_full_milli",
            "capital_presence_full_milli",
            700_000,
        )
        .max(1);
        let pres_max =
            dynasty_daily_i64(w, "capital_presence_max_bp", "capital_presence_max_bp", 2_000);
        let cap_pres = if net_raw < pres_full {
            ((i128::from(net_raw) * i128::from(pres_max)) / i128::from(pres_full)) as i64
        } else {
            pres_max
        };
        let base_sh = dynasty_daily_i64(w, "base_shares", "base_shares", 10_000);
        let total_sh = (base_sh + i64::from(b.issued)).max(1);
        let owned_sh = i64::from(b.owners.get(id).copied().unwrap_or(0)).max(0);
        let sh_max = dynasty_daily_i64(w, "shares_max_bonus_bp", "shares_max_bonus_bp", 1_500);
        let sh_bonus =
            sh_max.min(((i128::from(owned_sh) * i128::from(sh_max)) / i128::from(total_sh)) as i64);
        let right_bonus = if b.right.as_ref().is_some_and(|r| r.buyer == id) {
            dynasty_daily_i64(w, "tax_right_bonus_bp", "tax_right_bonus_bp", 1_000)
        } else {
            0
        };
        return (wealth_score + cap_pres + sh_bonus + right_bonus).clamp(0, 10_000) as i32;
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

        let landlord_res_cr = dynasty_i64(w, "landlord_buyback_reserve_cr", 300);
        let family_res_cr = dynasty_i64(w, "family_bid_reserve_cr", 500);
        let owner_opt = landlord(w, &planet);
        let mut candidates: Vec<(bool, i64, String, Milli)> = Vec::new();
        if let Some(ref own) = owner_opt {
            if own != seller_id {
                let acc = AccountId::NobleHouse(own.clone());
                let prior = spent.get(&acc).copied().unwrap_or(Milli::ZERO);
                let avail = (w.ledger.balance(&acc) - prior - Milli::from_int(landlord_res_cr)).max(Milli::ZERO);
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
            let avail = (w.ledger.balance(&acc) - prior - Milli::from_int(family_res_cr)).max(Milli::ZERO);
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
    if w.ledger.exchange.families.len() >= max_capital_families(w) {
        return Ok(None);
    }
    let names = candidate_noble_names(w);
    let used_names: BTreeSet<String> = w
        .ledger
        .exchange
        .families
        .values()
        .cloned()
        .chain(
            w.governance
                .houses
                .values()
                .filter(|h| h.polity_id == polity_id)
                .map(|h| h.name.clone()),
        )
        .collect();
    let seq_idx = w.ledger.exchange.families.len()
        + w.governance
            .houses
            .values()
            .filter(|h| h.polity_id == polity_id)
            .count()
        + 1;
    let name = names
        .into_iter()
        .find(|n| !used_names.contains(n.as_str()))
        .unwrap_or_else(|| format!("首都新晋家族·{seq_idx}"));

    let surplus = banking::surplus(w, polity_id);
    let high_milli = w
        .try_luts()
        .and_then(|l| l.rule_at("/dynasty_daily/candidate_surplus_high_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| dynasty_i64(w, "candidate_surplus_high_cr", 1_000) * 1_000);
    let seed_bp = dynasty_daily_i64(w, "candidate_seed_bp", "candidate_seed_bp", 1_000);
    let min_seed_milli = w
        .try_luts()
        .and_then(|l| l.rule_at("/dynasty_daily/candidate_seed_min_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| dynasty_i64(w, "candidate_seed_min_cr", 1_500) * 1_000);
    let max_seed_milli = w
        .try_luts()
        .and_then(|l| l.rule_at("/dynasty_daily/candidate_seed_max_milli"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| dynasty_i64(w, "candidate_seed_max_cr", 2_500) * 1_000);
    let surplus_raw = surplus.raw().max(0);
    let seed_raw = if surplus_raw >= high_milli {
        let raw_seed = ((i128::from(surplus_raw) * i128::from(seed_bp)) / 10_000) as i64;
        max_seed_milli.min(surplus_raw.min(min_seed_milli.max(raw_seed)))
    } else {
        surplus_raw.min(high_milli)
    };
    let seed = Milli(seed_raw.max(0)).min(surplus);
    let floor_bp = dynasty_daily_i64(
        w,
        "candidate_init_inf_floor_bp",
        "candidate_init_inf_floor_bp",
        800,
    ) as i32;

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
    let init_inf = (target / 2).clamp(floor_bp, target.max(floor_bp));
    w.ledger.dynasties.influence_bp.insert(id.clone(), init_inf);
    Ok(Some((id, name, seed)))
}
pub fn rank(w: &WorldV2, id: &str) -> String {
    if !family(w, id) {
        return "居民".into();
    }
    let landed = w.governance.houses.contains_key(id);
    let enter_cr = dynasty_i64(w, "member_enter_wealth_cr", 1000);
    let active = if w.ledger.dynasties.last_month.is_none() {
        wealth(w, id) >= Milli::from_int(enter_cr)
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
    let p_id = w.player_polity_id.clone();
    let m_eval = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "governance/court_and_policy.lua",
        "evaluate_dynasty_influence",
        &serde_json::json!({
            "mode": "monthly",
            "month": month,
            "families_empty": w.ledger.exchange.families.is_empty(),
            "family_count": w.ledger.exchange.families.len(),
            "surplus_milli": banking::surplus(w, &p_id).raw(),
        }),
    )?;
    let emerge_ok = m_eval
        .get("emerge_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let savings = Milli(
        m_eval
            .get("emergence_savings_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0),
    );
    let is_annual = m_eval
        .get("is_annual")
        .and_then(|v| v.as_bool())
        .unwrap_or(month % 12 == 0);
    let distressed_cash_lt = Milli(
        m_eval
            .get("distressed_sale_cash_lt_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(300_000),
    );
    let distressed_max_alloc = m_eval
        .get("distressed_sale_max_allocated_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(9_000);
    let distressed_parcel_bp = m_eval
        .get("distressed_sale_parcel_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(1_000) as u16;
    let bid_reserve = Milli(
        m_eval
            .get("family_bid_reserve_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(500_000),
    );
    let decay_div = m_eval
        .get("influence_decay_div")
        .and_then(|v| v.as_i64())
        .unwrap_or(12)
        .max(1) as i32;
    let decay_max_step = m_eval
        .get("influence_decay_max_step_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(350) as i32;
    let rise_div = m_eval
        .get("influence_rise_div")
        .and_then(|v| v.as_i64())
        .unwrap_or(18)
        .max(1) as i32;
    let rise_max_step = m_eval
        .get("influence_rise_max_step_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(250) as i32;
    let init_floor_bp = m_eval
        .get("candidate_init_inf_floor_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(800) as i32;
    let disp_exit_wealth = Milli(
        m_eval
            .get("displaced_exit_wealth_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(3_000_000),
    );
    let retain_wealth = Milli(
        m_eval
            .get("member_retain_wealth_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(700_000),
    );
    let enter_wealth = Milli(
        m_eval
            .get("member_enter_wealth_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(1_000_000),
    );

    let mut newly_emerged: Option<String> = None;
    if emerge_ok && savings.raw() > 0 {
        let id = w.ids.alloc("family");
        w.ledger.transfer(
            AccountId::Households(p_id),
            AccountId::NobleHouse(id.clone()),
            savings,
            "富裕家庭资产从居民账户分账",
            None,
        )?;
        let label = if is_annual {
            format!("新兴家族·{}", month / 12)
        } else {
            format!("新兴家族·{}年下", month / 12)
        };
        w.ledger.exchange.families.insert(id.clone(), label);
        newly_emerged = Some(id);
    }
    if is_annual {
        // A cash-strapped landlord offers a tenth of the estate once a year.
        for planet in w.ledger.land.keys().cloned().collect::<Vec<_>>() {
            let Some(owner) = landlord(w, &planet) else {
                continue;
            };
            let r = &w.ledger.land[&planet];
            let price = r.value.mul_bp_floor(i64::from(distressed_parcel_bp));
            if cash(w, &owner) >= distressed_cash_lt
                || allocated(w, &planet) > distressed_max_alloc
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
                .filter(|id| cash(w, id) - price >= bid_reserve)
                .max_by_key(|id| cash(w, id))
                .cloned();
            if let Some(id) = bidder {
                buy_parcel(w, &planet, &id, distressed_parcel_bp)?;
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
                let step = ((*cur - target + (decay_div - 1)) / decay_div).clamp(1, decay_max_step);
                *cur = (*cur - step).max(target);
            } else if *cur < target {
                let step = ((target - *cur + (rise_div - 1)) / rise_div).clamp(1, rise_max_step);
                *cur = (*cur + step).min(target);
            }
        } else {
            let init = if newly_emerged.as_deref() == Some(id.as_str()) {
                (target / 2).clamp(init_floor_bp, target.max(init_floor_bp))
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
                    && wealth(w, id) >= disp_exit_wealth
                    && w.ledger.exchange.owners.get(*id).copied().unwrap_or(0) > 0)
        })
        .cloned()
        .collect();
    w.ledger.dynasties.displaced = keep_displaced;
    w.ledger.dynasties.members = ids
        .into_iter()
        .filter(|id| {
            wealth(w, id)
                >= if w.ledger.dynasties.members.contains(id) {
                    retain_wealth
                } else {
                    enter_wealth
                }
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

    #[test]
    fn dynasty_hot_reload_override_modulates_influence_and_member_threshold() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let w_base = scenario();
        let fam_id = w_base.ledger.exchange.families.keys().next().unwrap().clone();
        let base_inf = target_influence_bp(&w_base, &fam_id);

        let mut w_mod = w_base.clone();
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_dynasty_influence_override".to_string();
        if let Some(dyn_obj) = custom
            .merged_json_root
            .pointer_mut("/governance/court_dynasty_policy/dynasty")
            .and_then(|v| v.as_object_mut())
        {
            dyn_obj.insert("capital_presence_max_bp".to_string(), serde_json::json!(4200));
            dyn_obj.insert("member_enter_wealth_cr".to_string(), serde_json::json!(999999));
        }
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w_mod.bundle_hash = custom_arc.bundle_hash.clone();
        w_mod.bind_runtime(custom_arc, host.luts());

        let mod_inf = target_influence_bp(&w_mod, &fam_id);
        assert!(mod_inf > base_inf, "overriding capital_presence_max_bp must increase target influence ({mod_inf} > {base_inf})");
        assert_eq!(rank(&w_mod, &fam_id), "普通家族");
    }
}
