//! Monthly household funding and shared, rolling freight reservations.
use super::{banking, types::*, vic3_economy::domestic_price};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub policy: super::policy::State,
    pub tax_bp: u16,
    pub monthly_offer: Milli,
    pub unpaid: BTreeMap<String, Milli>,
    tax: Milli,
    net: Milli,
    last_tax: Milli,
    bought: Milli,
    paid: Milli,
    unpaid_interest: Milli,
    lots: Vec<Lot>,
    basket: Milli,
    inflation_bp: i64,
    requests: BTreeMap<String, Request>,
    // Delivered volume, revenue and COGS since the last industrial settlement.
    pub(super) pending_sales: BTreeMap<String, (Milli, Milli, Milli)>,
    trips: BTreeMap<u64, Milli>,
    pub(super) carrier: super::haulers::Carrier,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Lot {
    due: u32,
    principal: Milli,
    bp: i64,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Report {
    pub tax_bp: u16,
    pub monthly_offer: Milli,
    pub last_tax: Milli,
    pub last_subscription: Milli,
    pub debt_service: Milli,
    pub overdue: Milli,
    pub next_due_month: Option<u32>,
    pub next_principal: Milli,
    pub available: Milli,
    pub coupon_bp: i64,
    pub term: u32,
    #[serde(default)]
    pub upstream_credit: super::banking::FirmStats,
    #[serde(default)]
    pub procurement_batches: u64,
    #[serde(default)]
    pub procurement_spent: Milli,
    #[serde(default)]
    pub freight_purchased: u32,
    #[serde(default)]
    pub freight_player_purchased: u32,
    #[serde(default)]
    pub freight_cash: Milli,
    #[serde(default)]
    pub freight_revenue: Milli,
    #[serde(default)]
    pub freight_ordered: bool,
    pub freight_capacity: Milli,
    pub freight_free: Milli,
    pub freight_return_day: Option<u64>,
}

#[inline]
pub fn book_from_data(data: &sc_v2_data::types::CompiledV2Data) -> Book {
    Book {
        policy: super::policy::policy_state_from_data(data),
        ..Default::default()
    }
}

fn ensure_book<'a>(w: &'a mut WorldV2, id: &str) -> &'a mut Book {
    if !w.ledger.mobilization.contains_key(id) {
        let init = book_from_data(w.data());
        w.ledger.mobilization.insert(id.to_string(), init);
    }
    w.ledger.mobilization.get_mut(id).unwrap()
}

#[inline]
fn mob_rule_i64(w: &WorldV2, baked_ptr: &str, data_ptr: &str, fallback: i64) -> i64 {
    w.try_luts()
        .map(|l| l.rule_i64(baked_ptr, fallback))
        .unwrap_or_else(|| w.data().i64_at(data_ptr, fallback))
}

pub fn limit(w: &WorldV2, id: &str) -> Milli {
    let Some(p) = w.polities.get(id) else {
        return Milli::ZERO;
    };
    let b = w.ledger.mobilization.get(id);
    if banking::guard_bond(w, &AccountId::Polity(id.into())).is_err()
        || b.is_some_and(|x| {
            x.unpaid_interest.raw() > 0 || x.lots.iter().any(|l| l.due <= w.clock.month_index())
        })
    {
        return Milli::ZERO;
    }
    let bp = w.rules_cfg.bond_coupon_bp;
    let inflation = b.map_or(0, |x| x.inflation_bp);
    // A single portfolio ceiling, not a fresh fraction of cash on each click.
    let room = (p.war_bond_cap - p.war_bonds_issued).max(Milli::ZERO);
    let cash = banking::surplus(w, id);
    let weight =
        ((bp - inflation).max(0) * 10000 / (bp.max(1) + (bp - inflation).max(0))).clamp(0, 10000);
    let mandate_den = mob_rule_i64(
        w,
        "/intel_mob/mobilization/mandate_weight_den",
        "/combat/intel_and_mobilization/mobilization/mandate_weight_den",
        20_000,
    )
    .max(1);
    // A household can devote more of its surplus to defence, never its living reserve.
    // Savings ideology + stranger trust organically deepen household war-bond absorption!
    let fx = crate::v2::society::effects::authoritative_polity_effects(w, id);
    let sav_wb_w = crate::v2::society::effects::coupling_i64(w, "savings_to_war_bond_scale_bp", 5_000);
    let wb_soc_mult_bp = (10_000
        + crate::v2::society::effects::bp_delta(fx.hooks.savings_bp, sav_wb_w)
        + crate::v2::society::effects::bp_delta(fx.theta_bp[2] - 5_000, sav_wb_w / 2))
    .clamp(6_500, 15_000);
    let base_weight = weight + (10000 - weight) * super::policy::mandate_bp(w, id) / mandate_den;
    let weight = (base_weight * wb_soc_mult_bp / 10_000).clamp(0, 10_000);
    let target = (cash + p.war_bonds_issued).mul_bp_floor(weight);
    room.min(cash)
        .min((target - p.war_bonds_issued).max(Milli::ZERO))
}
/// Fast `O(lots)` overdue bond balance (avoids `banking::firm_stats` + `capacity` + `free` in `report`).
pub fn overdue_bonds(w: &WorldV2, id: &str) -> Milli {
    let Some(b) = w.ledger.mobilization.get(id) else {
        return Milli::ZERO;
    };
    let now_m = w.clock.month_index();
    let due_now = b
        .lots
        .iter()
        .filter(|l| l.due <= now_m)
        .fold(Milli::ZERO, |a, l| a + l.principal);
    b.unpaid_interest + due_now
}

/// Fast `O(lots)` bond principal + overdue payable within the next month (bit-exact with `report`).
pub fn bond_payable_soon(w: &WorldV2, id: &str) -> Milli {
    let Some(b) = w.ledger.mobilization.get(id) else {
        return Milli::ZERO;
    };
    let now_m = w.clock.month_index();
    let sum = |m: u32| {
        b.lots
            .iter()
            .filter(|l| l.due <= m)
            .fold(Milli::ZERO, |a, l| a + l.principal)
    };
    let overdue = b.unpaid_interest + sum(now_m);
    let due = b.lots.iter().map(|l| l.due).min();
    if due.is_some_and(|m| m <= now_m + 1) {
        due.map_or(Milli::ZERO, sum).max(overdue)
    } else {
        overdue
    }
}

/// Fast `O(1)` last-month debt service paid (`report(w, id).debt_service`).
#[inline]
pub fn debt_service(w: &WorldV2, id: &str) -> Milli {
    w.ledger
        .mobilization
        .get(id)
        .map_or(Milli::ZERO, |b| b.paid)
}

/// Fast `O(1)` payroll fields `(tax_bp, monthly_offer, last_tax)` (matches `report(w, id)`).
#[inline]
pub fn payroll_fields(w: &WorldV2, id: &str) -> (u16, Milli, Milli) {
    w.ledger
        .mobilization
        .get(id)
        .map_or((0, Milli::ZERO, Milli::ZERO), |b| {
            (b.tax_bp, b.monthly_offer, b.last_tax)
        })
}

pub fn report(w: &WorldV2, id: &str) -> Report {
    let blank = book_from_data(w.data());
    let b = w.ledger.mobilization.get(id).unwrap_or(&blank);
    let due = b.lots.iter().map(|l| l.due).min();
    let sum = |m: u32| {
        b.lots
            .iter()
            .filter(|l| l.due <= m)
            .fold(Milli::ZERO, |a, l| a + l.principal)
    };
    Report {
        tax_bp: b.tax_bp,
        monthly_offer: b.monthly_offer,
        last_tax: b.last_tax,
        last_subscription: b.bought,
        debt_service: b.paid,
        overdue: b.unpaid_interest + sum(w.clock.month_index()),
        next_due_month: due,
        next_principal: due.map_or(Milli::ZERO, sum),
        available: limit(w, id),
        coupon_bp: w.rules_cfg.bond_coupon_bp,
        term: w.rules_cfg.bond_months,
        upstream_credit: super::banking::firm_stats(w,id),
        procurement_batches: w.ledger.industry.get(id).map_or(0,|b|b.batches),
        procurement_spent: w.ledger.industry.get(id).map_or(Milli::ZERO,|b|b.spent),
        freight_purchased: b.carrier.purchased,
        freight_player_purchased: b.carrier.from_player,
        freight_cash: w.ledger.balance(&super::haulers::account(id)),
        freight_revenue: b.carrier.revenue,
        freight_ordered: b.carrier.ordered(),
        freight_capacity: capacity(w, id),
        freight_free: free(w, id),
        freight_return_day: b.trips.keys().copied().find(|d| *d > w.clock.day),
    }
}
fn migrate(w: &mut WorldV2, id: &str) {
    let Some(outstanding) = w.polities.get(id).map(|p| p.war_bonds_issued) else {
        return;
    };
    let mig_bp = mob_rule_i64(
        w,
        "/intel_mob/mobilization/legacy_migration_coupon_bp",
        "/combat/intel_and_mobilization/mobilization/legacy_migration_coupon_bp",
        100,
    );
    let next_due = w.clock.month_index() + w.rules_cfg.bond_months;
    let b = ensure_book(w, id);
    if outstanding.raw() > 0 && b.lots.is_empty() {
        b.lots.push(Lot {
            due: next_due,
            principal: outstanding,
            bp: mig_bp,
        });
    }
}
pub fn issue(w: &mut WorldV2, id: &str, amount: Milli) -> Result<(), CoreError> {
    let max = limit(w, id);
    if amount.raw() <= 0 || amount > max {
        return Err(CoreError::InvalidAction(format!(
            "居民可认购额度不足或金额无效（当前上限 {} 毫信用）",
            max.raw()
        )));
    }
    w.ledger.transfer(
        AccountId::Households(id.into()),
        AccountId::Polity(id.into()),
        amount,
        "issue_war_bond",
        None,
    )?;
    migrate(w, id);
    let book = w.ledger.mobilization.get_mut(id).unwrap();
    let due = w.clock.month_index() + w.rules_cfg.bond_months;
    let bp = w.rules_cfg.bond_coupon_bp;
    if let Some(l) = book.lots.iter_mut().find(|l| l.due == due && l.bp == bp) {
        l.principal += amount
    } else {
        book.lots.push(Lot {
            due,
            principal: amount,
            bp,
        });
        book.lots.sort_by_key(|l| l.due);
    }
    w.polities.get_mut(id).unwrap().war_bonds_issued += amount;
    Ok(())
}
pub fn withhold(w: &mut WorldV2, id: &str, gross: Milli) -> Result<Milli, CoreError> {
    let tax_bp = ensure_book(w, id).tax_bp;
    let tax = gross.mul_bp_floor(tax_bp as i64);
    if tax.raw() > 0 {
        w.ledger.transfer(
            AccountId::Households(id.into()),
            AccountId::Polity(id.into()),
            tax,
            "工资代扣税",
            None,
        )?;
    }
    let b = w.ledger.mobilization.get_mut(id).unwrap();
    b.tax += tax;
    b.net += gross - tax;
    Ok(tax)
}
pub(crate) fn has_unpaid_interest(w: &WorldV2, id: &str) -> bool {
    w.ledger
        .mobilization
        .get(id)
        .is_some_and(|b| b.unpaid_interest.raw() > 0)
}

/// Restructure overdue matured domestic war bonds & unpaid coupon arrears for a distressed sovereign
/// (100% SFC-pure internal IOU haircut: 0 External cash creation/destruction).
pub(crate) fn restructure_overdue_domestic_bonds(w: &mut WorldV2, id: &str) -> Milli {
    let haircut_bp = mob_rule_i64(
        w,
        "/intel_mob/mobilization/unmatured_haircut_bp",
        "/combat/intel_and_mobilization/mobilization/unmatured_haircut_bp",
        4_000,
    )
    .clamp(0, 10_000);
    let now_m = w.clock.month_index();
    let mut written_down = Milli::ZERO;
    if let Some(b) = w.ledger.mobilization.get_mut(id) {
        written_down += b.unpaid_interest;
        b.unpaid_interest = Milli::ZERO;
        let mut principal_cut = Milli::ZERO;
        b.lots.retain(|l| {
            if l.due <= now_m {
                principal_cut += l.principal;
                false
            } else {
                true
            }
        });
        if principal_cut == Milli::ZERO && !b.lots.is_empty() {
            for l in &mut b.lots {
                let cut = l.principal.mul_bp_floor(haircut_bp);
                l.principal -= cut;
                principal_cut += cut;
            }
            b.lots.retain(|l| l.principal.raw() > 0);
        }
        written_down += principal_cut;
        if let Some(p) = w.polities.get_mut(id) {
            p.war_bonds_issued = (p.war_bonds_issued - principal_cut).max(Milli::ZERO);
        }
    }
    written_down
}

pub fn close_month(w: &mut WorldV2, id: &str) -> Result<bool, CoreError> {
    super::haulers::settle(w, id)?;
    migrate(w, id);
    let basket = domestic_price(w, id, "food") + domestic_price(w, id, "consumer_goods");
    let a = AccountId::Polity(id.into());
    let cash = w.ledger.balance(&a);
    let Some(pol_last_tax) = w.polities.get(id).map(|p| p.last_monthly_tax_revenue) else {
        return Ok(false);
    };
    let (prev_basket, next_tax_rev, monthly_offer_snap_net) = {
        let b = w.ledger.mobilization.get(id).unwrap();
        (b.basket, pol_last_tax + b.tax, (b.monthly_offer, b.net))
    };
    let lua_mob = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "combat/combat_rules.lua",
        "evaluate_mobilization_month",
        &serde_json::json!({
            "prev_basket_milli": prev_basket.raw(),
            "cur_basket_milli": basket.raw(),
            "last_monthly_tax_milli": next_tax_rev.raw(),
            "households_balance_milli": w.ledger.balance(&AccountId::Households(id.into())).raw(),
            "monthly_offer_milli": monthly_offer_snap_net.0.raw(),
            "net_wage_milli": monthly_offer_snap_net.1.raw(),
        }),
    )?;
    let cap_milli = lua_mob
        .get("war_bond_cap_milli")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| next_tax_rev.raw().saturating_mul(12).max(5_000_000));
    let lua_inflation_bp = lua_mob
        .get("inflation_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
        .clamp(-10_000, 10_000);
    let lua_eff_offer = lua_mob
        .get("effective_offer_milli")
        .and_then(serde_json::Value::as_i64)
        .map(|v| Milli(v.max(0)));

    let b = w.ledger.mobilization.get_mut(id).unwrap();
    b.inflation_bp = lua_inflation_bp;
    b.basket = basket;
    b.last_tax = std::mem::take(&mut b.tax);
    let raw_net = std::mem::take(&mut b.net);
    let offer = lua_eff_offer.unwrap_or_else(|| b.monthly_offer.min(raw_net));
    let p = w.polities.get_mut(id).unwrap();
    p.last_monthly_tax_revenue += b.last_tax;
    p.war_bond_cap = Milli(cap_milli.max(0));
    let interest = b
        .lots
        .iter()
        .fold(b.unpaid_interest, |a, l| a + l.principal.mul_bp(l.bp));
    let coupon = cash.min(interest);
    b.unpaid_interest = interest - coupon;
    let mut paid = coupon;
    for l in &mut b.lots {
        if l.due > w.clock.month_index() {
            break;
        }
        let amt = l.principal.min(cash - paid);
        l.principal -= amt;
        paid += amt;
        p.war_bonds_issued -= amt;
    }
    b.lots.retain(|l| l.principal.raw() > 0);
    let default =
        b.unpaid_interest.raw() > 0 || b.lots.iter().any(|l| l.due <= w.clock.month_index());
    b.paid = paid;
    p.last_monthly_expense += coupon;
    if paid.raw() > 0 {
        w.ledger.transfer(
            a,
            AccountId::Households(id.into()),
            paid,
            "战争债券还本付息",
            None,
        )?;
    }
    let buy = offer.min(limit(w, id));
    if buy.raw() > 0 {
        issue(w, id, buy)?;
    }
    w.ledger.mobilization.get_mut(id).unwrap().bought = buy;
    Ok(default)
}

/// Zero-allocation exact equivalent of `super::ship_blocks::resolve_ship_capabilities(w, s).can_haul`
/// for ships with `s.specs.cargo_cap_milli > 0` (avoids cloning `ShipCapabilities` / `Vec<String>` `role_tags_zh`).
#[inline]
fn ship_can_haul_positive_cargo(
    w: &WorldV2,
    s: &ShipInstance,
    has_ship_block_evals: bool,
    any_corp_block_layout: &mut Option<bool>,
) -> bool {
    if has_ship_block_evals {
        if let Some(ev) = w.assets.ship_block_evals.get(&s.id) {
            if w.assets.ship_block_layouts.contains_key(&s.id) {
                return if !ev.capabilities.role_tags_zh.is_empty()
                    || ev.capabilities.skeleton_immutable
                {
                    ev.capabilities.can_haul
                } else {
                    true
                };
            }
        }
    }
    let corp_has_layouts = *any_corp_block_layout.get_or_insert_with(|| {
        w.corps
            .values()
            .any(|c| c.blueprints.values().any(|bp| bp.block_layout.is_some()))
    });
    if !corp_has_layouts {
        return true;
    }
    let Some(bp) = w
        .corps
        .values()
        .find_map(|c| c.blueprints.get(&s.blueprint_id))
    else {
        return true;
    };
    if bp.block_layout.is_none() {
        return true;
    }
    let no_fitout = w
        .assets
        .ship_fitouts
        .get(&s.id)
        .is_none_or(|m| m.is_empty());
    if no_fitout {
        if let Some(ev) = bp.block_eval.as_ref() {
            return if !ev.capabilities.role_tags_zh.is_empty()
                || ev.capabilities.skeleton_immutable
            {
                ev.capabilities.can_haul
            } else {
                true
            };
        }
    }
    super::ship_blocks::resolve_ship_capabilities(w, s).can_haul
}

// Divisible freight slots. Quantity is committed until the round trip ends.
// Private company vessels remain dedicated to explicit warehouse convoys.
pub fn capacity(w: &WorldV2, id: &str) -> Milli {
    // Module-driven freight capacity: any unattached cargo-capable vessel (`can_haul` + `cargo_cap_milli > 0`)
    // — including a big-belly warship refitted with `BulkCargoRacks` — adds real freight capacity!
    let has_ship_block_evals =
        !w.assets.ship_block_evals.is_empty() && !w.assets.ship_block_layouts.is_empty();
    let mut any_corp_block_layout: Option<bool> = None;
    let mut extra_cap: i64 = 0;
    for s in w.assets.ships.values() {
        if s.fleet_id.is_some() || s.hp_milli <= 0 || s.specs.cargo_cap_milli <= 0 {
            continue;
        }
        let owned = match &s.owner {
            OwnerId::Polity(p) | OwnerId::Market(p) => p == id,
            OwnerId::NpcEco(n) => {
                n.strip_prefix("carrier:").is_some_and(|rest| rest == id)
            }
            _ => false,
        };
        if !owned {
            continue;
        }
        if let LocationId::System(sys) = &s.location {
            if w.galaxy
                .systems
                .get(sys)
                .is_some_and(|x| x.blockaded_days == 0 && x.occupied_by.is_none())
                && ship_can_haul_positive_cargo(w, s, has_ship_block_evals, &mut any_corp_block_layout)
            {
                extra_cap += s.specs.cargo_cap_milli;
            }
        }
    }
    let charter_bonus = super::peacetime_ops::armed_merchant_charter_bonus_cargo_milli(w, id);
    Milli::from_int(w.rules_cfg.merchant_capacity) + Milli(extra_cap.saturating_add(charter_bonus))
}
/// Cached blueprint-level `can_haul` probe for un-refitted cargo hulls:
/// - `Some(b)`: blueprint is either legacy (no `block_layout`) or has a static `block_eval` (`can_haul = b`)
/// - `None`: blueprint has a `block_layout` without static `block_eval` -> requires `resolve_ship_capabilities`
fn ship_can_haul_positive_cargo_cached<'a>(
    w: &'a WorldV2,
    s: &'a ShipInstance,
    has_ship_block_evals: bool,
    any_corp_block_layout: &mut Option<bool>,
    bp_cache: &mut BTreeMap<&'a str, Option<bool>>,
) -> bool {
    if has_ship_block_evals {
        if let Some(ev) = w.assets.ship_block_evals.get(&s.id) {
            if w.assets.ship_block_layouts.contains_key(&s.id) {
                return if !ev.capabilities.role_tags_zh.is_empty()
                    || ev.capabilities.skeleton_immutable
                {
                    ev.capabilities.can_haul
                } else {
                    true
                };
            }
        }
    }
    let corp_has_layouts = *any_corp_block_layout.get_or_insert_with(|| {
        w.corps
            .values()
            .any(|c| c.blueprints.values().any(|bp| bp.block_layout.is_some()))
    });
    if !corp_has_layouts {
        return true;
    }
    let bp_res: Option<bool> = if let Some(&cached) = bp_cache.get(s.blueprint_id.as_str()) {
        cached
    } else {
        let computed = match w
            .corps
            .values()
            .find_map(|c| c.blueprints.get(&s.blueprint_id))
        {
            None => Some(true),
            Some(bp) if bp.block_layout.is_none() => Some(true),
            Some(bp) => bp.block_eval.as_ref().map(|ev| {
                if !ev.capabilities.role_tags_zh.is_empty() || ev.capabilities.skeleton_immutable {
                    ev.capabilities.can_haul
                } else {
                    true
                }
            }),
        };
        bp_cache.insert(s.blueprint_id.as_str(), computed);
        computed
    };
    if let Some(static_can_haul) = bp_res {
        // Legacy/no-layout blueprints always return true regardless of fitout; layout blueprints
        // with static `block_eval` return `static_can_haul` whenever `ship_fitouts` is empty.
        let no_fitout = w
            .assets
            .ship_fitouts
            .get(&s.id)
            .is_none_or(|m| m.is_empty());
        if no_fitout {
            return static_can_haul;
        }
        // Only fall through to `resolve_ship_capabilities` when the blueprint actually has a `block_layout`.
        let has_layout = w
            .corps
            .values()
            .find_map(|c| c.blueprints.get(&s.blueprint_id))
            .is_some_and(|bp| bp.block_layout.is_some());
        if !has_layout {
            return true;
        }
    }
    super::ship_blocks::resolve_ship_capabilities(w, s).can_haul
}

/// Single O(ships + peacetime_ops) pass computing freight `capacity` for EVERY polity at once
/// (100% bit-exact identical to calling `capacity(w, pid)` per polity, eliminating O(fills * ships)!).
pub fn all_polity_capacities(w: &WorldV2) -> BTreeMap<String, Milli> {
    let base = Milli::from_int(w.rules_cfg.merchant_capacity);
    let has_ship_block_evals =
        !w.assets.ship_block_evals.is_empty() && !w.assets.ship_block_layouts.is_empty();
    let mut any_corp_block_layout: Option<bool> = None;
    let mut bp_cache: BTreeMap<&str, Option<bool>> = BTreeMap::new();
    let mut extra_by_pol: BTreeMap<&str, i64> = BTreeMap::new();
    for s in w.assets.ships.values() {
        if s.fleet_id.is_some() || s.hp_milli <= 0 || s.specs.cargo_cap_milli <= 0 {
            continue;
        }
        let pid_opt: Option<&str> = match &s.owner {
            OwnerId::Polity(p) | OwnerId::Market(p) => Some(p.as_str()),
            OwnerId::NpcEco(n) => n.strip_prefix("carrier:"),
            _ => None,
        };
        let Some(pid) = pid_opt else {
            continue;
        };
        if let LocationId::System(sys) = &s.location {
            if w.galaxy
                .systems
                .get(sys)
                .is_some_and(|x| x.blockaded_days == 0 && x.occupied_by.is_none())
                && ship_can_haul_positive_cargo_cached(
                    w,
                    s,
                    has_ship_block_evals,
                    &mut any_corp_block_layout,
                    &mut bp_cache,
                )
            {
                let e = extra_by_pol.entry(pid).or_insert(0);
                *e = e.saturating_add(s.specs.cargo_cap_milli);
            }
        }
    }
    if !w.assets.peacetime_ship_ops.is_empty() {
        let mut charter_fallbacks: Option<[i64; 4]> = None;
        for (sid, rec) in &w.assets.peacetime_ship_ops {
            if rec.mode != super::peacetime_ops::PeacetimeShipMode::ArmedMerchantCharter
                || rec.conversion_days_left > 0
            {
                continue;
            }
            let Some(sh) = w.assets.ships.get(sid) else {
                continue;
            };
            if sh.hp_milli <= 0 {
                continue;
            }
            let OwnerId::Polity(ref pid) = sh.owner else {
                continue;
            };
            let hull_cargo = if sh.specs.cargo_cap_milli > 0 {
                sh.specs.cargo_cap_milli
            } else {
                let fb = *charter_fallbacks.get_or_insert_with(|| {
                    [
                        mob_rule_i64(
                            w,
                            "/intel_mob/mobilization/armed_charter_fallback_cargo_milli/titan",
                            "/combat/intel_and_mobilization/mobilization/armed_charter_fallback_cargo_milli/titan",
                            4_800_000,
                        ),
                        mob_rule_i64(
                            w,
                            "/intel_mob/mobilization/armed_charter_fallback_cargo_milli/capital",
                            "/combat/intel_and_mobilization/mobilization/armed_charter_fallback_cargo_milli/capital",
                            1_200_000,
                        ),
                        mob_rule_i64(
                            w,
                            "/intel_mob/mobilization/armed_charter_fallback_cargo_milli/medium",
                            "/combat/intel_and_mobilization/mobilization/armed_charter_fallback_cargo_milli/medium",
                            420_000,
                        ),
                        mob_rule_i64(
                            w,
                            "/intel_mob/mobilization/armed_charter_fallback_cargo_milli/small",
                            "/combat/intel_and_mobilization/mobilization/armed_charter_fallback_cargo_milli/small",
                            0,
                        ),
                    ]
                });
                if super::ship_pitch::is_ship_titan_chassis(w, sid, &sh.blueprint_id) {
                    fb[0]
                } else {
                    match sh.specs.hull_class.yard_scale() {
                        super::types::YardScale::Capital => fb[1],
                        super::types::YardScale::Medium => fb[2],
                        super::types::YardScale::Small => fb[3],
                    }
                }
            };
            if hull_cargo > 0 {
                let e = extra_by_pol.entry(pid.as_str()).or_insert(0);
                *e = e.saturating_add(hull_cargo);
            }
        }
    }
    let mut out: BTreeMap<String, Milli> = BTreeMap::new();
    for pid in w.polities.keys() {
        let extra = extra_by_pol.get(pid.as_str()).copied().unwrap_or(0);
        out.insert(pid.clone(), base + Milli(extra));
    }
    for (pid, extra) in extra_by_pol {
        if !out.contains_key(pid) {
            out.insert(pid.to_string(), base + Milli(extra));
        }
    }
    out
}

pub fn free_with_cap(w: &WorldV2, id: &str, cap: Milli) -> Milli {
    w.ledger.mobilization.get(id).map_or(cap, |b| {
        b.trips
            .range((
                std::ops::Bound::Excluded(w.clock.day),
                std::ops::Bound::Unbounded,
            ))
            .fold(cap, |a, (_, q)| a - *q)
            .max(Milli::ZERO)
    })
}

pub fn free(w: &WorldV2, id: &str) -> Milli {
    let cap = capacity(w, id);
    free_with_cap(w, id, cap)
}

pub fn reserve_with_cap(
    w: &mut WorldV2,
    id: &str,
    qty: Milli,
    days: u64,
    precomputed_cap: Option<Milli>,
) {
    if qty.raw() <= 0 || days == 0 {
        return;
    }
    let already_sat = w
        .ledger
        .mobilization
        .get(id)
        .is_some_and(|b| b.carrier.saturated);
    let full = if already_sat {
        true
    } else {
        let cur_free = match precomputed_cap {
            Some(c) => free_with_cap(w, id, c),
            None => free(w, id),
        };
        qty >= cur_free
    };
    let now_day = w.clock.day;
    let book = ensure_book(w, id);
    book.carrier.saturated |= full;
    let trips = &mut book.trips;
    while trips
        .first_key_value()
        .is_some_and(|(&day, _)| day <= now_day)
    {
        trips.pop_first();
    }
    *trips.entry(now_day + days).or_default() += qty;
}

pub(super) fn release_reservation(w: &mut WorldV2, id: &str, day: u64, qty: Milli) {
    let book = ensure_book(w, id);
    if let Some(t) = book.trips.get_mut(&day) {
        *t -= qty;
        if *t <= Milli::ZERO { book.trips.remove(&day); }
    }
    if free(w, id) > Milli::ZERO { ensure_book(w, id).carrier.saturated = false; }
}

pub fn reserve(w: &mut WorldV2, id: &str, qty: Milli, days: u64) {
    reserve_with_cap(w, id, qty, days, None);
}

pub(super) fn reserve_from_prechecked(
    w: &mut WorldV2,
    id: &str,
    qty: Milli,
    days: u64,
    newly_saturated: bool,
) {
    if qty.raw() <= 0 || days == 0 {
        return;
    }
    let now_day = w.clock.day;
    let book = ensure_book(w, id);
    book.carrier.saturated |= newly_saturated;
    let trips = &mut book.trips;
    while trips
        .first_key_value()
        .is_some_and(|(&day, _)| day <= now_day)
    {
        trips.pop_first();
    }
    *trips.entry(now_day + days).or_default() += qty;
}

// Paid batches move to the yard. Only the outstanding balance signals unmet demand.
// One rolling request per yard design. Daily retries refresh, never multiply it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Request {
    expires: u64,
    quantities: BTreeMap<String, Milli>,
}

pub(super) fn available(w: &WorldV2, id: &str, res: &str) -> Milli {
    let Some(cap) = w.polities.get(id).map(|p| &p.capital_system_id) else {
        return Milli::ZERO;
    };
    let market = w.assets.stock(
        &OwnerId::Market(id.into()),
        &LocationId::System(cap.clone()),
        &ItemKey::resource(res),
        None,
    );
    let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), res) else {
        return market;
    };
    w.galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(id) && p.stage == ColonizationStage::Operational
        })
        .filter_map(|p| p.dev.firms.get(&sector)?.output_inventory.get(res))
        .fold(market, |a, b| a + *b)
}

fn requested(w: &WorldV2, id: &str, res: &str) -> Milli {
    w.ledger
        .mobilization
        .get(id)
        .into_iter()
        .flat_map(|b| b.requests.values())
        .filter(|r| r.expires > w.clock.day)
        .filter_map(|r| r.quantities.get(res))
        .fold(Milli::ZERO, |a, b| a + *b)
}

pub(super) fn unmet(w: &WorldV2, id: &str, res: &str) -> Milli {
    let target = requested(w, id, res);
    if target <= Milli::ZERO {
        return Milli::ZERO;
    }
    (target - available(w, id, res)).max(Milli::ZERO)
}

pub(super) fn exportable(w: &WorldV2, id: &str, res: &str) -> Milli {
    let target = requested(w, id, res);
    if target <= Milli::ZERO {
        return Milli(i64::MAX);
    }
    (available(w, id, res) - target).max(Milli::ZERO)
}

pub(super) fn can_stage(quote: &ShipBuildQuoteV2) -> bool {
    let blocked = quote
        .material_lines
        .iter()
        .filter(|l| l.channel == "blocked" && !l.embargo_blocked)
        .count();
    blocked > 0
        && blocked == quote.errors.len()
        && quote.channel_mode != JitProcurementChannel::InternationalOnly
        && quote.affordable
        && !quote.hq_blockaded
}

pub(super) fn request(w: &mut WorldV2, cid: &str, bp: &str, quote: &ShipBuildQuoteV2) {
    let Some(c) = w.corps.get(cid) else { return };
    let id = c.host_polity_id.clone();
    if !can_stage(quote) {
        filled(w, cid, bp);
        return;
    }
    let quantities: BTreeMap<_, _> = quote
        .material_lines
        .iter()
        .filter(|l| {
            l.channel == "blocked"
                && !l.embargo_blocked
                && l.order_qty > available(w, &id, &l.resource_id)
        })
        .map(|l| (l.resource_id.clone(), l.order_qty))
        .collect();
    if quantities.is_empty() {
        filled(w, cid, bp);
        return;
    }
    let exp_months = mob_rule_i64(
        w,
        "/intel_mob/mobilization/staging_request_expiry_months",
        "/combat/intel_and_mobilization/mobilization/staging_request_expiry_months",
        2,
    )
    .max(1) as u64;
    let now_day = w.clock.day;
    let book = ensure_book(w, &id);
    book.requests.retain(|_, r| r.expires > now_day);
    book.requests.insert(
        format!("{cid}/{bp}"),
        Request {
            expires: now_day + exp_months * DAYS_PER_MONTH_V2,
            quantities,
        },
    );
}
pub(super) fn filled(w: &mut WorldV2, cid: &str, bp: &str) {
    let id = &w.corps[cid].host_polity_id;
    if let Some(book) = w.ledger.mobilization.get_mut(id) {
        book.requests.remove(&format!("{cid}/{bp}"));
    }
}

pub struct Load {
    pub planet: Option<String>,
    pub qty: Milli,
    pub days: u64,
    pub seller: AccountId,
}
/// Owned reusable domestic sourcing context for one `(polity_id, hq_system_id)` that can be held
/// across multiple unmutated JIT quotes (e.g. `yard_orders::stage_with_supply_cache`) without
/// borrowing `WorldV2`, and invalidated whenever a ship build mutates `WorldV2`.
pub(in crate::v2) struct OwnedDomesticPlanCtx {
    pub(in crate::v2) cap_hops: Option<u32>,
    pub(in crate::v2) days_per_hop: u64,
    pub(in crate::v2) owned_planets: Vec<(PlanetId, u32)>,
    pub(in crate::v2) free_space: Milli,
    pub(in crate::v2) open_partners_with_hops: Vec<(String, u32)>,
}

impl OwnedDomesticPlanCtx {
    pub(in crate::v2) fn build(w: &WorldV2, id: &str, hq: &str) -> Self {
        let hops = crate::v2::corporate_market::PolityTargetHopMap::build(w, id, hq);
        let cap_hops = w
            .polities
            .get(id)
            .and_then(|pol| hops.hop_from(&pol.capital_system_id));
        let days_per_hop = mob_rule_i64(
            w,
            "/intel_mob/mobilization/freight_days_per_hop",
            "/combat/intel_and_mobilization/mobilization/freight_days_per_hop",
            8,
        )
        .max(1) as u64;
        let mut owned_planets = Vec::new();
        for (pid, p) in &w.galaxy.planets {
            if p.owner_polity.as_deref() == Some(id) && p.stage == ColonizationStage::Operational {
                if let Some(h) = hops.hop_from(&p.system_id) {
                    owned_planets.push((pid.clone(), h));
                }
            }
        }
        let free_space = free(w, id);
        let open_partners_with_hops =
            crate::v2::vic3_economy::open_market_partners_with_hops(w, id);
        Self {
            cap_hops,
            days_per_hop,
            owned_planets,
            free_space,
            open_partners_with_hops,
        }
    }
}

/// Reusable read-only domestic sourcing context for one `(polity_id, hq_system_id)` across a
/// multi-resource JIT quote batch: runs ONE reverse BFS + ONE galaxy planet filter instead of
/// O(resources × planets) full BFS + hostile-fleet scans (100% bit-exact with `plan`).
pub(in crate::v2) struct DomesticPlanCtx<'a> {
    cap_hops: Option<u32>,
    days_per_hop: u64,
    owned_planets: Vec<(&'a str, &'a crate::v2::types::PlanetNode, u32)>,
}

impl<'a> DomesticPlanCtx<'a> {
    pub(in crate::v2) fn from_owned(w: &'a WorldV2, owned: &OwnedDomesticPlanCtx) -> Self {
        let mut owned_planets = Vec::with_capacity(owned.owned_planets.len());
        for (pid, h) in &owned.owned_planets {
            if let Some(p) = w.galaxy.planets.get(pid.as_str()) {
                owned_planets.push((p.id.as_str(), p, *h));
            }
        }
        Self {
            cap_hops: owned.cap_hops,
            days_per_hop: owned.days_per_hop,
            owned_planets,
        }
    }

    pub(in crate::v2) fn build(w: &'a WorldV2, id: &str, hq: &str) -> Self {
        let hops = crate::v2::corporate_market::PolityTargetHopMap::build(w, id, hq);
        let cap_hops = w
            .polities
            .get(id)
            .and_then(|pol| hops.hop_from(&pol.capital_system_id));
        let days_per_hop = mob_rule_i64(
            w,
            "/intel_mob/mobilization/freight_days_per_hop",
            "/combat/intel_and_mobilization/mobilization/freight_days_per_hop",
            8,
        )
        .max(1) as u64;
        let mut owned_planets = Vec::new();
        for (pid, p) in &w.galaxy.planets {
            if p.owner_polity.as_deref() == Some(id) && p.stage == ColonizationStage::Operational {
                if let Some(h) = hops.hop_from(&p.system_id) {
                    owned_planets.push((pid.as_str(), p, h));
                }
            }
        }
        Self {
            cap_hops,
            days_per_hop,
            owned_planets,
        }
    }
}

// Plan the entire manifest without mutating inventories, cash or fleet reservations.
pub fn plan(
    w: &WorldV2,
    id: &str,
    hq: &str,
    line: &MaterialQuoteLineV2,
    space: &mut Milli,
) -> Result<Vec<Load>, String> {
    plan_with_ctx(w, id, hq, line, space, None)
}

pub(in crate::v2) fn plan_with_ctx<'a>(
    w: &'a WorldV2,
    id: &str,
    hq: &str,
    line: &MaterialQuoteLineV2,
    space: &mut Milli,
    ctx: Option<&DomesticPlanCtx<'a>>,
) -> Result<Vec<Load>, String> {
    use super::{corporate_market::system_hop_distance, vic3_economy::*};
    let left = line.order_qty;
    if left.raw() <= 0 || line.channel == "blocked" {
        return Ok(vec![]);
    }
    let Some(cap) = w.polities.get(id).map(|p| &p.capital_system_id) else {
        return Err("所属政权不存在".into());
    };
    let res = &line.resource_id;
    if line.channel == "international" {
        let partner = open_market_partners(w, id)
            .into_iter()
            .min_by_key(|p| partner_import_quote(w, id, p, res).0)
            .ok_or("国际航道中断")?;
        let Some(partner_cap) = w.polities.get(&partner).map(|p| &p.capital_system_id) else {
            return Err("贸易伙伴不存在".into());
        };
        let cap_to_hq = match ctx {
            Some(c) => c.cap_hops,
            None => system_hop_distance(w, id, cap, hq),
        };
        let hops = trade_hops(w, id, &partner).ok_or("国际航道中断")?
            + cap_to_hq.ok_or("国内转运航道中断")?;
        if left > *space {
            return Err("进口舱位不足，等待商船返航".into());
        }
        let stock = w.assets.stock(
            &OwnerId::Market(partner.clone()),
            &LocationId::System(partner_cap.clone()),
            &ItemKey::resource(res),
            None,
        );
        if stock < left {
            return Err("贸易伙伴首都现货不足".into());
        }
        *space -= left;
        let days_per_hop = match ctx {
            Some(c) => c.days_per_hop,
            None => mob_rule_i64(
                w,
                "/intel_mob/mobilization/freight_days_per_hop",
                "/combat/intel_and_mobilization/mobilization/freight_days_per_hop",
                8,
            )
            .max(1) as u64,
        };
        return Ok(vec![Load {
            planet: None,
            qty: left,
            days: hops as u64 * days_per_hop,
            seller: AccountId::DomesticCorpPool(partner),
        }]);
    }
    let mut remaining = *space;
    let (manifest, missing) = domestic_loads_with_ctx(w, id, hq, res, left, &mut remaining, ctx)?;
    if missing > Milli::ZERO {
        let rounded_tenths = (missing.raw() + 50) / 100;
        let whole = rounded_tenths / 10;
        let tenths = rounded_tenths % 10;
        return Err(format!(
            "{}可达库存或运力不足，还缺 {}.{} 单位",
            resource_zh(res),
            whole,
            tenths
        ));
    }
    *space = remaining;
    Ok(manifest)
}

// Same sourcing order and shared freight pool as a full JIT settlement. The
// returned demands include existing HQ credits because JIT deducts them first.
// Only a positive incremental shipment may enter this batch.
#[cfg(test)]
pub(super) fn partial_batch(
    w: &WorldV2,
    cid: &str,
    quote: &ShipBuildQuoteV2,
) -> BTreeMap<String, Milli> {
    if !can_stage(quote) {
        return BTreeMap::new();
    }
    domestic_batch(w, cid, &quote.material_lines)
}

#[cfg(test)]
pub(super) fn domestic_batch(
    w: &WorldV2,
    cid: &str,
    lines: &[MaterialQuoteLineV2],
) -> BTreeMap<String, Milli> {
    let mut batch = BTreeMap::new();
    let Some(c) = w.corps.get(cid) else {
        return batch;
    };
    let id = &c.host_polity_id;
    let mut space = free(w, id);
    for line in lines {
        if line.order_qty <= Milli::ZERO
            || line.embargo_blocked
            || !matches!(line.channel.as_str(), "domestic" | "blocked")
        {
            continue;
        }
        let Ok((_, missing)) = domestic_loads(
            w,
            id,
            &c.hq_system_id,
            &line.resource_id,
            line.order_qty,
            &mut space,
        ) else {
            continue;
        };
        let added = line.order_qty - missing;
        if added > Milli::ZERO {
            batch.insert(line.resource_id.clone(), line.concession_credit_qty + added);
        }
    }
    batch
}

#[cfg(test)]
fn domestic_loads(
    w: &WorldV2,
    id: &str,
    hq: &str,
    res: &str,
    left: Milli,
    space: &mut Milli,
) -> Result<(Vec<Load>, Milli), String> {
    domestic_loads_with_ctx(w, id, hq, res, left, space, None)
}

fn domestic_loads_with_ctx<'a>(
    w: &'a WorldV2,
    id: &str,
    hq: &str,
    res: &str,
    mut left: Milli,
    space: &mut Milli,
    ctx: Option<&DomesticPlanCtx<'a>>,
) -> Result<(Vec<Load>, Milli), String> {
    use super::corporate_market::system_hop_distance;
    let Some(cap) = w.polities.get(id).map(|p| &p.capital_system_id) else {
        return Err("所属政权不存在".into());
    };
    let sector =
        crate::v2::corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), res)
            .ok_or("未知原料")?;
    let mut sources = vec![];
    let cap_h = match ctx {
        Some(c) => c.cap_hops,
        None => system_hop_distance(w, id, cap, hq),
    };
    if let Some(h) = cap_h {
        let stock = w.assets.stock(
            &OwnerId::Market(id.into()),
            &LocationId::System(cap.clone()),
            &ItemKey::resource(res),
            None,
        );
        sources.push((h, None, stock, AccountId::Households(id.into())))
    }
    if let Some(c) = ctx {
        for &(pid, p, h) in &c.owned_planets {
            let Some(f) = p.dev.firms.get(&sector) else {
                continue;
            };
            let q = f.output_inventory.get(res).copied().unwrap_or_default();
            if q.raw() <= 0 {
                continue;
            }
            sources.push((
                h,
                Some(pid.to_string()),
                q,
                AccountId::DomesticFirm(f.id.clone()),
            ));
        }
    } else {
        for (pid, p) in &w.galaxy.planets {
            if p.owner_polity.as_deref() != Some(id) || p.stage != ColonizationStage::Operational {
                continue;
            }
            let Some(f) = p.dev.firms.get(&sector) else {
                continue;
            };
            let q = f.output_inventory.get(res).copied().unwrap_or_default();
            if q.raw() <= 0 {
                continue;
            }
            if let Some(h) = system_hop_distance(w, id, &p.system_id, hq) {
                sources.push((
                    h,
                    Some(pid.clone()),
                    q,
                    AccountId::DomesticFirm(f.id.clone()),
                ))
            }
        }
    }
    sources.sort_by_key(|s| s.0);
    let days_per_hop = match ctx {
        Some(c) => c.days_per_hop,
        None => mob_rule_i64(
            w,
            "/intel_mob/mobilization/freight_days_per_hop",
            "/combat/intel_and_mobilization/mobilization/freight_days_per_hop",
            8,
        )
        .max(1) as u64,
    };
    let mut manifest = Vec::new();
    for (h, planet, have, seller) in sources {
        let mut qty = have.min(left);
        if h > 0 {
            qty = qty.min(*space);
            *space -= qty;
        }
        if qty.raw() > 0 {
            manifest.push(Load {
                planet,
                qty,
                days: h as u64 * days_per_hop,
                seller,
            });
            left -= qty;
        }
        if left.raw() == 0 {
            break;
        }
    }
    Ok((manifest, left))
}

pub fn extend_trip(w: &mut WorldV2, id: &str, qty: Milli, until: u64, delay: u64) {
    let now_day = w.clock.day;
    let trips = &mut ensure_book(w, id).trips;
    if let Some(old) = trips.get_mut(&until) {
        *old = (*old - qty).max(Milli::ZERO);
    }
    trips.retain(|_, v| v.raw() > 0);
    *trips.entry(until.max(now_day) + delay).or_default() += qty;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::vic3_economy::*;
    fn world() -> WorldV2 {
        crate::v2::engine::new_world_v2(
            "mobilization".into(),
            &GalaxySpec {
                map_seed: "convoy".into(),
                empire_count: 2,
                ..Default::default()
            },
            "财政测试".into(),
            "造船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }
    #[test]
    fn staged_supply_counts_only_missing_stock_once_and_expires() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let id = w.player_polity_id.clone();
        let bp = "bp_corvette_mk1";
        let mut q = super::super::corp_industry::quote_ship_build_jit(
            &w,
            &cid,
            bp,
            None,
            None,
            JitProcurementChannel::DomesticOnly,
        );
        let have = available(&w, &id, "alloys");
        q.material_lines.retain(|l| l.resource_id == "alloys");
        let l = &mut q.material_lines[0];
        l.channel = "blocked".into();
        l.order_qty = have + Milli::from_int(8);
        q.errors = vec!["short".into()];
        let posted = w.ledger.tx_count;
        q.affordable = false;
        request(&mut w, &cid, bp, &q);
        assert_eq!(unmet(&w, &id, "alloys"), Milli::ZERO);
        q.affordable = true;
        for _ in 0..3 {
            request(&mut w, &cid, bp, &q);
        }
        assert_eq!(unmet(&w, &id, "alloys"), Milli::from_int(8));
        assert_eq!(exportable(&w, &id, "alloys"), Milli::ZERO);
        assert_eq!(w.ledger.tx_count, posted);
        assert_eq!(available(&w, &id, "alloys"), have);
        let cap = w.polities[&id].capital_system_id.clone();
        w.assets
            .add_stock(
                OwnerId::Market(id.clone()),
                LocationId::System(cap),
                ItemKey::resource("alloys"),
                None,
                Milli::from_int(3),
            )
            .unwrap();
        assert_eq!(unmet(&w, &id, "alloys"), Milli::from_int(5));
        w.clock.day += 2 * DAYS_PER_MONTH_V2;
        assert_eq!(unmet(&w, &id, "alloys"), Milli::ZERO);
        request(&mut w, &cid, bp, &q);
        filled(&mut w, &cid, bp);
        assert_eq!(requested(&w, &id, "alloys"), Milli::ZERO);
    }

    #[test]
    fn partial_supply_reuses_hq_credit_and_respects_one_shared_freight_budget() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let id = w.player_polity_id.clone();
        let cap = w.polities[&id].capital_system_id.clone();
        let dest = w
            .galaxy
            .systems
            .values()
            .find(|s| s.owner_polity.is_none())
            .unwrap()
            .id
            .clone();
        w.galaxy
            .systems
            .get_mut(&cap)
            .unwrap()
            .neighbors
            .push(dest.clone());
        w.galaxy
            .systems
            .get_mut(&dest)
            .unwrap()
            .neighbors
            .push(cap.clone());
        w.corps.get_mut(&cid).unwrap().hq_system_id = dest.clone();
        let credit = Milli(700);
        w.assets
            .add_stock(
                OwnerId::Corp(cid.clone()),
                LocationId::System(dest.clone()),
                ItemKey::resource("energy"),
                None,
                credit,
            )
            .unwrap();
        let room = Milli(1500);
        let taken = free(&w, &id) - room;
        reserve(&mut w, &id, taken, 8);
        let mut q = super::super::corp_industry::quote_ship_build_jit(
            &w,
            &cid,
            "bp_corvette_mk1",
            None,
            None,
            JitProcurementChannel::DomesticOnly,
        );
        let demands = BTreeMap::from([
            ("energy".into(), credit + Milli(1000)),
            ("minerals".into(), Milli(1000)),
        ]);
        q.material_lines = jit_quote_materials_batch(
            &w,
            &cid,
            &demands,
            JitProcurementChannel::DomesticOnly,
            None,
        )
        .unwrap()
        .0;
        assert_eq!(q.material_lines[1].channel, "blocked");
        q.errors = vec!["short".into()];
        q.affordable = true;
        let before = w.ledger.tx_count;
        let batch = partial_batch(&w, &cid, &q);
        assert_eq!(batch["energy"], credit + Milli(1000));
        assert_eq!(batch["minerals"], Milli(500));
        assert_eq!(partial_batch(&w, &cid, &q), batch);
        assert_eq!(free(&w, &id), room);
        assert_eq!(w.ledger.tx_count, before);
        w.galaxy.systems.get_mut(&cap).unwrap().blockaded_days = 1;
        assert!(partial_batch(&w, &cid, &q).is_empty());
        w.galaxy.systems.get_mut(&cap).unwrap().blockaded_days = 0;
        let (_, _, lines) = jit_procure_materials(
            &mut w,
            &cid,
            &batch,
            JitProcurementChannel::DomesticOnly,
            None,
            "备货",
        )
        .unwrap();
        assert_eq!(lines[0].order_qty, Milli(1000));
        assert_eq!(lines[1].order_qty, Milli(500));
        assert_eq!(free(&w, &id), Milli::ZERO);
        assert!(partial_batch(&w, &cid, &q).is_empty());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn local_jit_needs_no_freight_even_when_every_slot_is_busy() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap = w.polities[&id].capital_system_id.clone();
        assert_eq!(w.corps[&cid].hq_system_id, cap);
        let room = free(&w, &id);
        assert!(room > Milli::ZERO);
        reserve(&mut w, &id, room, 8);
        let trips = w.ledger.mobilization[&id].trips.clone();
        let stock = |w: &WorldV2| {
            w.assets.stock(
                &OwnerId::Market(id.clone()),
                &LocationId::System(cap.clone()),
                &ItemKey::resource("minerals"),
                None,
            )
        };
        let before = stock(&w);
        let cash = w.ledger.balance(&AccountId::Corp(cid.clone()));
        let qty = Milli::from_int(2);
        let (paid, _, _) = jit_procure_materials(
            &mut w,
            &cid,
            &BTreeMap::from([("minerals".into(), qty)]),
            JitProcurementChannel::DomesticOnly,
            None,
            "本地供料",
        )
        .unwrap();
        assert!(paid > Milli::ZERO);
        assert_eq!(w.ledger.balance(&AccountId::Corp(cid)), cash - paid);
        assert_eq!(stock(&w), before - qty);
        assert_eq!(free(&w, &id), Milli::ZERO);
        assert_eq!(w.ledger.mobilization[&id].trips, trips);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn third_party_haul_and_remote_jit_share_one_finite_manifest() {
        use crate::v2::corp_logistics::dispatch_warehouse_haul;
        let mut w = world();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cap = w.polities[&id].capital_system_id.clone();
        let dest = w
            .galaxy
            .systems
            .values()
            .find(|s| s.owner_polity.is_none())
            .unwrap()
            .id
            .clone();
        w.galaxy
            .systems
            .get_mut(&cap)
            .unwrap()
            .neighbors
            .push(dest.clone());
        w.galaxy
            .systems
            .get_mut(&dest)
            .unwrap()
            .neighbors
            .push(cap.clone());
        w.corps.get_mut(&cid).unwrap().hq_system_id = dest.clone();
        w.rules_cfg.merchant_capacity = 2;
        let initial = free(&w, &id);
        assert!(initial >= Milli::from_int(2));
        let remaining = Milli(1500);
        let shipment = initial - remaining;
        w.assets
            .add_stock(
                OwnerId::Corp(cid.clone()),
                LocationId::System(cap.clone()),
                ItemKey::resource("food"),
                None,
                shipment + Milli(1),
            )
            .unwrap();
        dispatch_warehouse_haul(&mut w, &cid, &cap, &dest, "food", shipment).unwrap();
        assert!(w.corps[&cid].convoys.last().unwrap().ship_id.is_none());
        assert_eq!(free(&w, &id), remaining);

        // Each line fits individually. The manifest as a whole is one milli-unit too large.
        let order = |w: &mut WorldV2, minerals: Milli| {
            jit_procure_materials(
                w,
                &cid,
                &BTreeMap::from([
                    ("energy".into(), Milli(1000)),
                    ("minerals".into(), minerals),
                ]),
                JitProcurementChannel::DomesticOnly,
                None,
                "跨星系联合采购",
            )
        };
        let balances = w.ledger.balances.clone();
        let stocks = w.assets.stocks.clone();
        let tx_count = w.ledger.tx_count;
        let trips = w.ledger.mobilization[&id].trips.clone();
        assert!(order(&mut w, Milli(501)).is_err());
        assert_eq!(w.ledger.tx_count, tx_count);
        assert_eq!(w.ledger.balances, balances);
        assert_eq!(w.assets.stocks, stocks);
        assert_eq!(w.ledger.mobilization[&id].trips, trips);
        order(&mut w, Milli(500)).unwrap();
        assert_eq!(free(&w, &id), Milli::ZERO);
        let stocks = w.assets.stocks.clone();
        let tx_count = w.ledger.tx_count;
        assert!(dispatch_warehouse_haul(&mut w, &cid, &cap, &dest, "food", Milli(1)).is_err());
        assert!(order(&mut w, Milli(1)).is_err());
        assert_eq!(w.ledger.tx_count, tx_count);
        assert_eq!(w.assets.stocks, stocks);
        let max_until = w.ledger.mobilization[&id]
            .trips
            .keys()
            .copied()
            .max()
            .unwrap_or(w.clock.day + 8);
        assert!(max_until > w.clock.day + 1);
        w.clock.day = max_until - 1;
        assert!(free(&w, &id) < initial);
        w.clock.day = max_until;
        assert_eq!(free(&w, &id), initial);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn interrupted_trade_and_detour() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let other = w.polities.keys().find(|p| **p != id).unwrap().clone();
        let a = w.polities[&id].capital_system_id.clone();
        let z = w.polities[&other].capital_system_id.clone();
        let nodes = w
            .galaxy
            .systems
            .keys()
            .filter(|n| **n != a && **n != z)
            .take(3)
            .cloned()
            .collect::<Vec<_>>();
        let (b, c, d) = (&nodes[0], &nodes[1], &nodes[2]);
        for (k, s) in &mut w.galaxy.systems {
            s.neighbors.clear();
            if nodes.contains(k) {
                s.owner_polity = None;
            }
        }
        for (src, dst) in [(&a, b), (b, &z), (&a, c), (c, d), (d, &z)] {
            w.galaxy
                .systems
                .get_mut(src)
                .unwrap()
                .neighbors
                .push(dst.clone());
            w.galaxy
                .systems
                .get_mut(dst)
                .unwrap()
                .neighbors
                .push(src.clone());
        }
        w.polities
            .get_mut(&id)
            .unwrap()
            .diplomacy
            .insert(other.clone(), DiplomaticState::TradePact);
        let quote = |w: &WorldV2| partner_import_quote(w, &id, &other, "minerals").2;
        let cost = quote(&w);
        assert_eq!(trade_hops(&w, &id, &other), Some(2));
        w.galaxy.systems.get_mut(b).unwrap().blockaded_days = 10;
        assert_eq!(trade_hops(&w, &id, &other), Some(3));
        assert!(quote(&w) > cost);
        let cid = w
            .corps
            .values()
            .find(|c| c.host_polity_id == id)
            .unwrap()
            .id
            .clone();
        let buy = |w: &mut WorldV2| {
            jit_procure_materials(
                w,
                &cid,
                &BTreeMap::from([("minerals".to_string(), Milli::from_int(1))]),
                JitProcurementChannel::InternationalOnly,
                None,
                "航运测试",
            )
        };
        let cap = free(&w, &id);
        let carrier = super::super::haulers::account(&id);
        let supplier = AccountId::DomesticCorpPool(other.clone());
        let inventory = |w: &WorldV2| w.assets.stock(
            &OwnerId::Market(other.clone()), &LocationId::System(z.clone()),
            &ItemKey::resource("minerals"), None,
        );
        let initial = inventory(&w);
        let shipping = w.ledger.balance(&carrier);
        let receipts = w.ledger.balance(&supplier);
        buy(&mut w).unwrap();
        assert_eq!(inventory(&w), initial - Milli::from_int(1));
        assert_eq!(w.ledger.balance(&carrier), shipping + quote(&w));
        assert!(w.ledger.balance(&supplier) > receipts);
        assert_eq!(free(&w, &id), cap - Milli::from_int(1));
        w.galaxy.systems.get_mut(c).unwrap().blockaded_days = 10;
        assert!(open_market_partners(&w, &id).is_empty());
        let before = w.ledger.tx_count;
        assert!(buy(&mut w).is_err());
        assert_eq!(before, w.ledger.tx_count);
        w.clock.day += 23;
        assert!(free(&w, &id) < cap);
        w.clock.day += 1;
        assert_eq!(free(&w, &id), cap);
        w.galaxy.systems.get_mut(b).unwrap().blockaded_days = 0;
        buy(&mut w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn payroll_maturity_and_arrears() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let h = AccountId::Households(id.clone());
        let a = AccountId::Polity(id.clone());
        let start = w.ledger.balance(&a);
        w.rules_cfg.bond_months = 1;
        let b = w.ledger.mobilization.entry(id.clone()).or_default();
        b.tax_bp = 1000;
        b.monthly_offer = Milli::from_int(100);
        withhold(&mut w, &id, Milli::from_int(1000)).unwrap();
        close_month(&mut w, &id).unwrap();
        assert_eq!(w.ledger.balance(&a), start + Milli::from_int(200));
        let cash = w.ledger.balance(&a);
        w.ledger
            .transfer(a.clone(), h.clone(), cash, "财政压力", None)
            .unwrap();
        w.clock.day += 30;
        assert!(close_month(&mut w, &id).unwrap());
        assert_eq!(report(&w, &id).overdue, Milli::from_int(101));
        assert!(issue(&mut w, &id, Milli::from_int(1)).is_err());
        w.ledger
            .transfer(h, a.clone(), Milli::from_int(102), "税收入库", None)
            .unwrap();
        w.clock.day += 30;
        assert!(!close_month(&mut w, &id).unwrap());
        assert_eq!(w.polities[&id].war_bonds_issued, Milli::ZERO);
        assert_eq!(w.ledger.balance(&a), Milli::ZERO);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn mobilization_close_month_respects_hot_reloaded_war_bond_cap_floor() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = world();
        let id = w.player_polity_id.clone();
        w.polities.get_mut(&id).unwrap().last_monthly_tax_revenue = Milli::from_int(100);

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-mob-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/intel_and_mobilization/mobilization/war_bond_cap_floor_milli")
            .unwrap() = serde_json::json!(9_500_000);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        close_month(&mut w, &id).unwrap();
        assert_eq!(w.polities[&id].war_bond_cap, Milli(9_500_000));
    }
}
