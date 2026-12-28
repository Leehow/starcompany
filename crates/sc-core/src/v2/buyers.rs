//! Finished hulls stay in the yard until a funded buyer takes title.
use super::{contracts, corporate_market::system_hop_distance, military, types::*};
use crate::{hooks::CoreError, milli::Milli};

fn fmt_milli_2dp(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

pub(super) fn ask(w: &WorldV2, cid: &str, s: &FrozenShipSpecs) -> Milli {
    use sc_v2_data::ops::math as v2math;

    let home = &w.corps[cid].host_polity_id;
    let reference = contracts::build_npc_anchor_quote(
        w,
        home,
        &RfqSpec {
            hull_class: s.hull_class,
            quantity: 1,
            min_armor_milli: s.armor_milli,
            min_firepower_milli: s.firepower_milli,
            min_delta_v_milli: s.delta_v_milli,
            max_crew_nominal: s.crew_nominal,
            deadline_day: w.clock.day,
            price_cap_per_ship: Milli::ZERO,
        },
    );
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        if let Some(ask_milli) = crate::v2::policy_host::eval_world_lua_policy(
            w,
            "economy/finance_and_contracts.lua",
            "evaluate_commercial_ship_ask",
            &serde_json::json!({
                "estimated_cost_milli": s.estimated_cost.raw(),
                "reference_price_milli": reference.unit_price.raw(),
            }),
        )
        .ok()
        .and_then(|v| v["ask_milli"].as_i64())
        {
            return Milli(ask_milli);
        }
    }
    let est = s.estimated_cost.raw();
    let ref_p = reference.unit_price.raw();
    if est <= 0 {
        return reference.unit_price;
    }
    let d = w.data();
    let luts = w.try_luts();
    let ask_min_bp = luts
        .and_then(|l| l.rule_at("/contracts_daily/buyers/ask_min_markup_bp"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| {
            d.i64_at(
                "/economy/finance_contracts_supply/buyers/ask_min_markup_bp",
                11_000,
            )
        });
    let ask_cost_bp = luts
        .and_then(|l| l.rule_at("/contracts_daily/buyers/ask_cost_markup_bp"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| {
            d.i64_at(
                "/economy/finance_contracts_supply/buyers/ask_cost_markup_bp",
                13_500,
            )
        });
    let ask_raw =
        v2math::mul_bp(est, ask_min_bp).max(ref_p.min(v2math::mul_bp(est, ask_cost_bp)));
    Milli(ask_raw)
}

fn listed<'a>(w: &'a WorldV2, id: &str) -> Option<(&'a str, &'a ShipInstance)> {
    let ship = w.assets.ships.get(id)?;
    let OwnerId::Corp(cid) = &ship.owner else {
        return None;
    };
    (ship.hp_milli > 0
        && ship.fleet_id.is_none()
        && matches!(ship.location, LocationId::System(_))
        && w.corps.contains_key(cid)
        && w.ledger.offers.contains_key(id))
    .then_some((cid.as_str(), ship))
}

pub(super) fn reachable(
    w: &WorldV2,
    cid: &str,
    ship: &ShipInstance,
    buyer: &str,
    dest: &str,
) -> bool {
    let home = &w.corps[cid].host_polity_id;
    let LocationId::System(from) = &ship.location else {
        return false;
    };
    if w.polities.get(buyer).is_none_or(|p| p.defeated) || w.polities[home].defeated {
        return false;
    }
    if home != buyer
        && ((military::is_warship(ship.specs.hull_class) && !w.charter.arms_export)
            || !matches!(
                w.polities[home].diplomacy.get(buyer),
                Some(DiplomaticState::TradePact)
            )
            || !matches!(
                w.polities[buyer].diplomacy.get(home),
                Some(DiplomaticState::TradePact)
            ))
    {
        return false;
    }
    if [from.as_str(), dest].into_iter().any(|sys| {
        w.galaxy
            .systems
            .get(sys)
            .is_none_or(|s| s.blockaded_days > 0 || s.occupied_by.is_some())
    }) {
        return false;
    }
    let hop_dv_cost = w
        .try_luts()
        .and_then(|l| l.rule_at("/contracts_daily/hop_delta_v_cost_milli"))
        .and_then(serde_json::Value::as_i64)
        .filter(|&v| v > 0)
        .unwrap_or_else(|| {
            w.data().i64_at(
                "/combat/naval_and_regional/movement_and_logistics/hop_delta_v_cost_milli",
                military::HOP_DELTA_V_COST_MILLI,
            )
        });
    system_hop_distance(w, home, from, dest)
        .is_some_and(|h| ship.remaining_dv_milli >= i64::from(h) * hop_dv_cost)
}

/// Finished, listed ships owned by `cid` that already satisfy an RFQ spec and can
/// be delivered to `buyer_polity`'s capital.
pub(super) fn corp_ready_stock_for_rfq(
    w: &WorldV2,
    cid: &str,
    buyer_polity: &str,
    spec: &RfqSpec,
) -> Vec<String> {
    let Some(to) = w.polities.get(buyer_polity).map(|p| p.capital_system_id.as_str()) else {
        return Vec::new();
    };
    w.ledger
        .offers
        .keys()
        .filter(|id| {
            listed(w, id).is_some_and(|(seller, ship)| {
                let s = &ship.specs;
                seller == cid
                    && s.hull_class == spec.hull_class
                    && s.armor_milli >= spec.min_armor_milli
                    && s.firepower_milli >= spec.min_firepower_milli
                    && s.delta_v_milli >= spec.min_delta_v_milli
                    && (spec.max_crew_nominal == 0 || s.crew_nominal <= spec.max_crew_nominal)
                    && reachable(w, cid, ship, buyer_polity, to)
            })
        })
        .cloned()
        .collect()
}

/// Existing sovereign orders may source a compliant hull from the secondary
/// market. The contract settlement owns both payment and transfer of title.
pub(super) fn stock_offer(
    w: &WorldV2,
    polity_id: &str,
    specs: &FrozenShipSpecs,
    budget: Milli,
) -> Option<(String, Milli)> {
    let to = &w.polities.get(polity_id)?.capital_system_id;
    w.ledger
        .offers
        .iter()
        .filter_map(|(id, &price)| {
            let (cid, ship) = listed(w, id)?;
            let s = &ship.specs;
            (price > Milli::ZERO
                && price <= budget
                && s.hull_class == specs.hull_class
                && s.firepower_milli >= specs.firepower_milli
                && s.armor_milli >= specs.armor_milli
                && s.delta_v_milli >= specs.delta_v_milli
                && s.crew_nominal <= specs.crew_nominal
                && reachable(w, cid, ship, polity_id, to))
            .then(|| (id.clone(), price))
        })
        .min_by_key(|(_, price)| *price)
}

// Private importers pay the destination customs office. Direct sovereign
// imports have no net customs cash flow within the same treasury.
pub(super) fn duty(w: &WorldV2, cid: &str, dest: &str, price: Milli, hull: HullClass) -> Milli {
    if w.corps[cid].host_polity_id == dest {
        return Milli::ZERO;
    }
    if let Some(book) = w.ledger.mobilization.get(dest).filter(|b| b.policy.applied_month > 0) {
        let data = w.data();
        let i = if military::is_warship(hull) {
            data.u32_at("/economy/finance_contracts_supply/buyers/policy_warship_rate_idx", 7) as usize
        } else {
            data.u32_at("/economy/finance_contracts_supply/buyers/policy_civilian_ship_rate_idx", 6) as usize
        };
        if let Some(&r) = book.policy.active.rates.get(i) {
            return price.mul_bp(i64::from(r));
        }
    }
    let bp = w.polities[dest]
        .fiscal
        .tariffs
        .get("ships")
        .map_or(w.rules_cfg.tariff_import_bp[1], |t| t.import_bp);
    price.mul_bp(i64::from(bp.max(0)))
}

pub(super) fn deliver(
    w: &mut WorldV2,
    id: &str,
    account: AccountId,
    owner: OwnerId,
    system: &str,
    price: Milli,
) -> Result<(), CoreError> {
    let invalid = || CoreError::InvalidAction("待售船体、买家或交付航道无效".into());
    let (cid, ship) = listed(w, id).ok_or_else(invalid)?;
    let dest = w
        .galaxy
        .systems
        .get(system)
        .and_then(|s| s.owner_polity.as_deref())
        .ok_or_else(invalid)?;
    if price <= Milli::ZERO
        || w.ledger.offers[id] != price
        || matches!(account, AccountId::External | AccountId::Corp(_))
        || owner == ship.owner
        || !reachable(w, cid, ship, dest, system)
    {
        return Err(invalid());
    }
    let duty = if matches!(account,AccountId::Polity(_)) { Milli::ZERO }
        else { duty(w, cid, dest, price, ship.specs.hull_class) };
    if w.ledger.balance(&account) < price + duty { return Err(invalid()); }
    let dest = dest.to_owned();
    let cid = cid.to_owned();
    if duty > Milli::ZERO {
        w.ledger.transfer(account.clone(), AccountId::Polity(dest.clone()), duty, "成舰进口关税", None)?;
        w.polities.get_mut(&dest).unwrap().current_month_tariff_acc += duty;
    }
    w.ledger.transfer(
        account,
        AccountId::Corp(cid.clone()),
        price,
        format!("成舰购买 {id} → {system}"),
        None,
    )?;
    settle_title(w, id, &cid, owner, system, price);
    Ok(())
}

fn settle_title(w: &mut WorldV2, id: &str, cid: &str, owner: OwnerId, system: &str, price: Milli) {
    let _ = crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(w, id);
    let ship = w.assets.ships.get_mut(id).unwrap();
    ship.owner = owner.clone();
    ship.location = LocationId::System(system.into());
    crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(w, id, &owner);
    w.ledger.offers.remove(id);
    let corp = w.corps.get_mut(cid).unwrap();
    corp.monthly_revenue_acc += price;
    corp.total_deliveries += 1;
}

/// A firm needs a working vessel per operating site, not another hull each
/// time a seller retries. Idle ships continue to satisfy the local need.
fn has(w: &WorldV2, owner: &OwnerId, system: &str, hull: HullClass) -> bool {
    w.assets.ships.values().any(|s| {
        &s.owner == owner
            && s.hp_milli > 0
            && s.specs.hull_class == hull
            && matches!(&s.location,LocationId::System(sys) if sys==system)
    })
}
fn client(w: &WorldV2, id: &str) -> Option<(AccountId, OwnerId, String, String)> {
    let (cid, ship) = listed(w, id)?;
    let home = &w.corps[cid].host_polity_id;
    let price = w.ledger.offers[id];
    let hull = ship.specs.hull_class;
    // Haulers buy from the same order book, using measured capacity pressure.
    if !matches!(hull, HullClass::Mining | HullClass::Corvette) {
        return None;
    }
    for pl in w
        .galaxy
        .planets
        .values()
        .filter(|p| p.stage == ColonizationStage::Operational && p.population > 0)
    {
        let Some(pol) = pl.owner_polity.as_ref() else {
            continue;
        };
        let sys = &pl.system_id;
        if !reachable(w, cid, ship, pol, sys)
            || (hull == HullClass::Corvette && has(w, &OwnerId::Market(pol.clone()), sys, hull))
        {
            continue;
        }
        for firm in pl.dev.firms.values() {
            if firm.suspended || firm.last_actual_output <= Milli::ZERO || firm.labor_employed <= 0
            {
                continue;
            }
            if hull == HullClass::Mining && firm.sector != FirmSector::Mining {
                continue;
            }
            if hull == HullClass::Corvette && firm.last_sales_volume <= Milli::ZERO {
                continue;
            }
            let mut candidates = vec![(
                AccountId::DomesticFirm(firm.id.clone()),
                firm.id.clone(),
                firm.name.clone(),
            )];
            if pol == home && sys == &w.polities[home].capital_system_id {
                let data = w.data();
                let guild = match firm.sector {
                    FirmSector::Mining => Some((
                        data.str_at(
                            "/economy/finance_contracts_supply/buyers/capital_guilds/mining/account_key",
                            "npc_mining_guild",
                        ),
                        data.str_at(
                            "/economy/finance_contracts_supply/buyers/capital_guilds/mining/label_zh",
                            "采矿行会",
                        ),
                    )),
                    FirmSector::EnergyGrid => Some((
                        data.str_at(
                            "/economy/finance_contracts_supply/buyers/capital_guilds/energy_grid/account_key",
                            "npc_energy_grid",
                        ),
                        data.str_at(
                            "/economy/finance_contracts_supply/buyers/capital_guilds/energy_grid/label_zh",
                            "能源集团",
                        ),
                    )),
                    FirmSector::HeavyAlloy => Some((
                        data.str_at(
                            "/economy/finance_contracts_supply/buyers/capital_guilds/heavy_alloy/account_key",
                            "npc_shipyard_iron",
                        ),
                        data.str_at(
                            "/economy/finance_contracts_supply/buyers/capital_guilds/heavy_alloy/label_zh",
                            "钢铁船厂",
                        ),
                    )),
                    _ => None,
                };
                if let Some((key, label)) = guild {
                    candidates.push((AccountId::NpcEco(key.into()), key.into(), label.into()));
                }
            }
            for (account, key, label) in candidates {
                let owner = OwnerId::NpcEco(key);
                let reserve = firm.last_wage_cost + firm.last_input_cost + firm.last_tax_paid;
                if w.ledger.balance(&account) >= price + duty(w,cid,pol,price,hull) + reserve && !has(w, &owner, sys, hull) {
                    return Some((account, owner, sys.clone(), label));
                }
            }
        }
    }
    None
}

/// Commercial convoys can share an escort. Count busy cargo space only
/// after consecutive months of paid traffic, net of existing guards.
fn joint_escort(w: &mut WorldV2, id: &str) -> Result<bool, CoreError> {
    let Some((cid, ship)) = listed(w, id) else {
        return Ok(false);
    };
    let yard = &w.corps[cid];
    let pol = &yard.host_polity_id;
    let sys = &w.polities[pol].capital_system_id;
    let price = w.ledger.offers[id];
    let data = w.data();
    let min_earning_months =
        data.u32_at("/economy/finance_contracts_supply/buyers/joint_escort_min_earning_months", 2);
    let min_spec_months =
        data.u32_at("/economy/finance_contracts_supply/buyers/joint_escort_min_spec_months", 2);
    let cost_reserve_mult =
        data.i64_at("/economy/finance_contracts_supply/buyers/joint_escort_cost_reserve_mult", 2)
            .max(1);
    let min_firms =
        data.u32_at("/economy/finance_contracts_supply/buyers/joint_escort_min_firms", 2) as usize;
    if ship.specs.hull_class != HullClass::Corvette
        || price <= Milli::ZERO
        || !w
            .ledger
            .mobilization
            .get(pol)
            .is_some_and(|b| b.carrier.earning_months >= min_earning_months)
        || !reachable(w, cid, ship, pol, sys)
    {
        return Ok(false);
    }
    let busy = super::mobilization::capacity(w, pol) - super::mobilization::free(w, pol);
    let Some(cap) = yard
        .blueprints
        .values()
        .filter(|bp| bp.hull_class == HullClass::Freighter && bp.specs.cargo_cap_milli > 0)
        .map(|bp| bp.specs.cargo_cap_milli)
        .max()
    else {
        return Ok(false);
    };
    let guards = w
        .assets
        .ships
        .values()
        .filter(|s| {
            s.hp_milli > 0
                && s.specs.hull_class == HullClass::Corvette
                && matches!(&s.location, LocationId::System(at) if at == sys)
                && matches!(&s.owner, OwnerId::Market(p) if p == pol)
        })
        .count() as i64;
    if busy.raw() <= guards.saturating_mul(cap) {
        return Ok(false);
    }
    let mut shares = Vec::new();
    let mut total = 0i128;
    for planet in w.galaxy.planets.values().filter(|p| {
        p.owner_polity.as_ref() == Some(pol)
            && p.system_id == *sys
            && p.stage == ColonizationStage::Operational
    }) {
        for f in planet.dev.firms.values() {
            if f.suspended
                || f.specialization_months < min_spec_months
                || f.last_net_profit <= Milli::ZERO
                || f.last_sales_volume <= Milli::ZERO
            {
                continue;
            }
            let account = AccountId::DomesticFirm(f.id.clone());
            let costs = f.last_input_cost + f.last_wage_cost + f.last_tax_paid;
            let surplus = w.ledger.balance(&account) - Milli(costs.raw().saturating_mul(cost_reserve_mult));
            if surplus > Milli::ZERO {
                total += i128::from(surplus.raw());
                shares.push((account, total));
            }
        }
    }
    if shares.len() < min_firms || total < i128::from(price.raw()) {
        return Ok(false);
    }
    let cid = cid.to_owned();
    let sys = sys.clone();
    let owner = OwnerId::Market(pol.clone());
    // Cumulative allocation conserves every milli even after rounding.
    let mut previous = Milli::ZERO;
    let postings = shares
        .into_iter()
        .filter_map(|(from, subtotal)| {
            let due = Milli((i128::from(price.raw()) * subtotal / total) as i64);
            let amount = due - previous;
            previous = due;
            (amount > Milli::ZERO).then(|| super::ledger::Posting {
                from,
                to: AccountId::Corp(cid.clone()),
                amount,
                reason: format!("商团合购护航舰 {id}"),
                external_kind: None,
            })
        })
        .collect();
    w.ledger.commit_batch(postings)?;
    for f in w
        .galaxy
        .planets
        .values_mut()
        .filter(|p| p.system_id == sys)
        .flat_map(|p| p.dev.firms.values_mut())
    {
        f.cash = w.ledger.balance(&AccountId::DomesticFirm(f.id.clone()));
    }
    settle_title(w, id, &cid, owner, &sys, price);
    Ok(true)
}

pub(super) fn clear(w: &mut WorldV2, notes: &mut Vec<String>) -> Result<(), CoreError> {
    let ids: Vec<_> = w.ledger.offers.keys().cloned().collect();
    for id in ids {
        if listed(w, &id).is_none() {
            w.ledger.offers.remove(&id);
            continue;
        }
        if let Some((account, owner, sys, name)) = client(w, &id) {
            let price = w.ledger.offers[&id];
            deliver(w, &id, account.clone(), owner, &sys, price)?;
            if let AccountId::DomesticFirm(fid) = account {
                let cash = w.ledger.balance(&AccountId::DomesticFirm(fid.clone()));
                if let Some(f) = w
                    .galaxy
                    .planets
                    .values_mut()
                    .flat_map(|p| p.dev.firms.values_mut())
                    .find(|f| f.id == fid)
                {
                    f.cash = cash;
                }
            }
            notes.push(format!(
                "{}购入「{}」，船厂实收 {}",
                name,
                w.assets.ships[&id].name,
                fmt_milli_2dp(price)
            ));
        } else if joint_escort(w, &id)? {
            notes.push(format!(
                "商团联合购入护航舰「{}」",
                w.assets.ships[&id].name
            ));
        }
    }
    Ok(())
}

pub(super) fn unsold(w: &WorldV2, cid: &str, hull: HullClass) -> bool {
    w.ledger.offers.keys().any(|id| {
        listed(w, id).is_some_and(|(seller, s)| seller == cid && s.specs.hull_class == hull)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seed() -> WorldV2 {
        let mut w = super::super::engine::new_world_v2(
            "real_buyer".into(),
            &GalaxySpec {
                map_seed: "buyers".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let corp = &w.corps[&w.player_corp_id];
        let mut hull = w.assets.ships.values().next().unwrap().clone();
        hull.id = "offer".into();
        hull.owner = OwnerId::Corp(corp.id.clone());
        hull.location = LocationId::System(corp.hq_system_id.clone());
        hull.fleet_id = None;
        hull.specs = corp.blueprints["bp_corvette_mk1"].specs.clone();
        hull.remaining_dv_milli = hull.specs.delta_v_milli;
        hull.hp_milli = hull.specs.max_hp_milli;
        w.ledger
            .offers
            .insert(hull.id.clone(), ask(&w, &corp.id, &hull.specs));
        w.assets.register_ship(hull).unwrap();
        w
    }
    #[test]
    fn title_changes_only_after_payment_and_survives_unsold_retry() {
        let mut w = seed();
        let home = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let dest = w.corps[&cid].hq_system_id.clone();
        let ask = w.ledger.offers["offer"];
        let firm = AccountId::NpcEco("npc_mining_guild".into());
        let seller = AccountId::Corp(cid.clone());
        let cash = w.ledger.balance(&seller);
        let external = w.ledger.cumulative_external_flow;
        w.ledger
            .offers
            .insert("offer".into(), Milli::from_int(1_000_000));
        clear(&mut w, &mut vec![]).unwrap();
        assert!(unsold(&w, &cid, HullClass::Corvette));
        assert_eq!(w.ledger.balance(&seller), cash);
        let deliveries = w.corps[&cid].total_deliveries;
        w.ledger.offers.insert("offer".into(), ask);
        let original = w.ledger.balance(&firm);
        let missing = AccountId::NpcEco("bankrupt".into());
        assert!(deliver(
            &mut w,
            "offer",
            missing,
            OwnerId::NpcEco("bankrupt".into()),
            &dest,
            ask
        )
        .is_err());
        assert_eq!(w.ledger.balance(&seller), cash);
        assert_eq!(w.corps[&cid].total_deliveries, deliveries);
        let owner = OwnerId::NpcEco("npc_mining_guild".into());
        w.galaxy.systems.get_mut(&dest).unwrap().blockaded_days = 1;
        assert!(deliver(&mut w, "offer", firm.clone(), owner.clone(), &dest, ask).is_err());
        assert_eq!(w.ledger.balance(&firm), original);
        w.galaxy.systems.get_mut(&dest).unwrap().blockaded_days = 0;
        deliver(&mut w, "offer", firm.clone(), owner.clone(), &dest, ask).unwrap();
        assert_eq!(w.assets.ships["offer"].owner, owner);
        assert!(!w.ledger.offers.contains_key("offer"));
        assert!(deliver(
            &mut w,
            "offer",
            firm.clone(),
            OwnerId::Market(home),
            &dest,
            ask
        )
        .is_err());
        assert_eq!(w.ledger.balance(&firm), original - ask);
        assert_eq!(w.ledger.balance(&seller), cash + ask);
        assert_eq!(w.corps[&cid].total_deliveries, deliveries + 1);
        assert_eq!(w.ledger.cumulative_external_flow, external);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn pooled_escort_needs_paid_traffic_and_only_spends_firm_surplus() {
        let mut w = seed();
        let home = w.player_polity_id.clone();
        let capital = w.polities[&home].capital_system_id.clone();
        let yard = AccountId::Corp(w.player_corp_id.clone());
        let before = w.ledger.balance(&yard);
        let families = AccountId::Households(home.clone());
        let savings = w.ledger.balance(&families);
        let ask = Milli(101);
        w.ledger.offers.insert("offer".into(), ask);
        let mut ids = vec![];
        for f in w
            .galaxy
            .planets
            .values_mut()
            .filter(|p| p.system_id == capital && p.stage == ColonizationStage::Operational)
            .flat_map(|p| p.dev.firms.values_mut())
            .take(2)
        {
            f.suspended = false;
            f.specialization_months = 2;
            f.last_net_profit = Milli::from_int(1);
            f.last_sales_volume = Milli::from_int(1);
            f.last_input_cost = Milli::ZERO;
            f.last_wage_cost = Milli::ZERO;
            f.last_tax_paid = Milli::ZERO;
            let acc = AccountId::DomesticFirm(f.id.clone());
            w.ledger
                .transfer(
                    AccountId::NpcEco("npc_mining_guild".into()),
                    acc.clone(),
                    Milli::from_int(1),
                    "test",
                    None,
                )
                .unwrap();
            ids.push(acc);
        }
        assert_eq!(ids.len(), 2);
        let total = |w: &WorldV2| ids.iter().fold(Milli::ZERO, |a, b| a + w.ledger.balance(b));
        let cash = total(&w);
        super::super::mobilization::reserve(&mut w, &home, Milli::from_int(1), 12);
        assert!(!joint_escort(&mut w, "offer").unwrap());
        w.ledger
            .mobilization
            .get_mut(&home)
            .unwrap()
            .carrier
            .earning_months = 2;
        assert!(joint_escort(&mut w, "offer").unwrap());
        assert_eq!(w.ledger.balance(&yard), before + ask);
        assert_eq!(w.ledger.balance(&families), savings);
        assert_eq!(total(&w), cash - ask);
        assert_eq!(w.assets.ships["offer"].owner, OwnerId::Market(home));
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn foreign_arms_need_license_pact_route_and_budget() {
        let mut w = seed();
        let home = w.player_polity_id.clone();
        let abroad = w.polities.keys().find(|id| **id != home).unwrap().clone();
        let from = w.polities[&home].capital_system_id.clone();
        let to = w.polities[&abroad].capital_system_id.clone();
        w.galaxy
            .systems
            .get_mut(&from)
            .unwrap()
            .neighbors
            .push(to.clone());
        let price = w.ledger.offers["offer"];
        let s = w.assets.ships["offer"].specs.clone();
        assert!(stock_offer(&w, &home, &s, price).is_some());
        assert!(stock_offer(&w, &abroad, &s, price).is_none());
        w.polities
            .get_mut(&home)
            .unwrap()
            .diplomacy
            .insert(abroad.clone(), DiplomaticState::TradePact);
        w.polities
            .get_mut(&abroad)
            .unwrap()
            .diplomacy
            .insert(home.clone(), DiplomaticState::TradePact);
        assert!(stock_offer(&w, &abroad, &s, price).is_none());
        w.charter.arms_export = true;
        assert!(stock_offer(&w, &abroad, &s, price - Milli(1)).is_none());
        assert!(stock_offer(&w, &abroad, &s, price).is_some());
        let mut sale = w.clone();
        let treasury=AccountId::Polity(abroad.clone());
        let buyer=AccountId::NpcEco("test_importer".into());
        let tax=duty(&sale,&sale.player_corp_id,&abroad,price,s.hull_class);
        assert!(tax>Milli::ZERO);
        sale.ledger.transfer(treasury.clone(),buyer.clone(),price+tax,"test capital",None).unwrap();
        let before=sale.ledger.balance(&treasury);
        deliver(&mut sale,"offer",buyer.clone(),OwnerId::NpcEco("test_importer".into()),&to,price).unwrap();
        assert_eq!(sale.ledger.balance(&treasury),before+tax);
        assert_eq!(sale.ledger.balance(&buyer),Milli::ZERO);
        sale.ledger.verify_invariants().unwrap();
        w.galaxy.systems.get_mut(&to).unwrap().blockaded_days = 1;
        assert!(stock_offer(&w, &abroad, &s, price).is_none());
    }
}
