//! Economic policy is scheduled independently from diplomacy. A pre-policy
//! save keeps its legacy tax schedule until its lord adopts a bundle.
use super::types::*;
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub mode: String,
    pub rates: [u16; 8],
    pub security: Milli,
    pub defense_credit: bool,
}
impl Default for Plan {
    fn default() -> Self {
        Self {
            mode: "peace".into(),
            rates: [1500, 1000, 500, 1000, 1500, 2000, 2500, 3000],
            security: Milli::ZERO,
            defense_credit: false,
        }
    }
}
fn presets() -> [Plan; 3] {
    [
        Plan::default(),
        Plan {
            mode: "mobilization".into(),
            rates: [2000, 1500, 200, 500, 2000, 1000, 1500, 1500],
            ..Plan::default()
        },
        Plan {
            mode: "war".into(),
            rates: [2500, 2000, 0, 0, 2500, 0, 1000, 500],
            ..Plan::default()
        },
    ]
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pressure {
    pub fatigue_bp: i64,
    pub support_bp: i64,
    pub need: Milli,
    pub paid: Milli,
    pub risk_bp: i64,
    pub months: u32,
    pub cooldown: u32,
    pub unrest: bool,
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub sentiment: Sentiment,
    pub active: Plan,
    pub pending: Option<Plan>,
    pub applied_month: u32,
    pub planets: BTreeMap<String, Pressure>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    #[serde(flatten)]
    pub state: State,
    pub presets: [Plan; 3],
    pub custom: bool,
    pub defense_limit: Milli,
    pub support_bp: i64,
}
pub fn report(w: &WorldV2, id: &str) -> Report {
    let state = w
        .ledger
        .mobilization
        .get(id)
        .map(|b| b.policy.clone())
        .unwrap_or_default();
    let custom = presets()
        .iter()
        .all(|p| p.mode != state.active.mode || p.rates != state.active.rates);
    Report {
        state,
        presets: presets(),
        custom,
        defense_limit: super::banking::defense_limit(w, id),
        support_bp: support_bp(w, id),
    }
}
pub fn schedule(
    w: &mut WorldV2,
    id: &str,
    mode: &str,
    rates: Option<[u16; 8]>,
    security: Milli,
    defense_credit: bool,
) -> Result<String, CoreError> {
    let err = || CoreError::InvalidAction("档位、税率或治安预算无效".into());
    let mut plan = presets()
        .into_iter()
        .find(|p| p.mode == mode)
        .ok_or_else(err)?;
    if let Some(r) = rates {
        plan.rates = r;
    }
    if !w.polities.contains_key(id)
        || plan.rates[0] > 4500
        || plan.rates[1] > 10000
        || plan.rates[2..].iter().any(|v| *v > 5000)
        || security < Milli::ZERO
    {
        return Err(err());
    }
    plan.security = security;
    plan.defense_credit = defense_credit;
    w.ledger
        .mobilization
        .entry(id.into())
        .or_default()
        .policy
        .pending = Some(plan);
    Ok("经济政策已排定，下月生效".into())
}
pub fn defense_credit(w: &WorldV2, id: &str) -> bool {
    w.ledger
        .mobilization
        .get(id)
        .is_some_and(|b| b.policy.active.defense_credit)
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sentiment {
    pub current: Option<i64>,
    pub target_bp: i64,
    pub change_bp: i64,
    last_day: Option<u64>,
    // Only explicit incoming declarations open a surprise window. Older
    // saves still accrue normal support and never replay old shocks.
    incoming: BTreeMap<String, u64>,
    last_shock: Option<u64>,
}

pub(super) fn declared(w: &mut WorldV2, defender: &str, attacker: &str) {
    w.ledger
        .mobilization
        .entry(defender.into())
        .or_default()
        .policy
        .sentiment
        .incoming
        .insert(attacker.into(), w.clock.day);
}

fn base(w: &WorldV2, id: &str) -> i64 {
    w.polities
        .get(id)
        .and_then(|p| w.galaxy.planets.get(&p.capital_planet_id))
        .map_or(0, |p| p.stability_bp.clamp(0, 10000) as i64 / 4)
}
pub fn support_bp(w: &WorldV2, id: &str) -> i64 {
    w.ledger
        .mobilization
        .get(id)
        .and_then(|b| b.policy.sentiment.current)
        .unwrap_or_else(|| base(w, id))
        .clamp(0, 10000)
}
pub(super) fn mandate_bp(w: &WorldV2, id: &str) -> i64 {
    if !w.polities.get(id).is_some_and(|p| {
        p.diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::War { .. }))
    }) {
        return 0;
    }
    ((support_bp(w, id) - 3000).max(0) * 10000) / 7000
}

// One update per simulated day. Territory changes influence the target,
// never grant repeatable points. Civilian and industrial exposure are
// measured once per world even when several enemy fleets are present.
pub(super) fn advance_support(w: &mut WorldV2) {
    let day = w.clock.day;
    for (id, p) in &w.polities {
        if p.defeated {
            continue;
        }
        let mut s = w
            .ledger
            .mobilization
            .get(id)
            .map(|b| b.policy.sentiment.clone())
            .unwrap_or_default();
        if s.last_day == Some(day) {
            continue;
        }
        let war = |who: &str| matches!(p.diplomacy.get(who), Some(DiplomaticState::War { .. }));
        s.incoming.retain(|who, _| war(who));
        let mut danger = std::collections::BTreeSet::new();
        let mut shock = false;
        for (enemy, rel) in &p.diplomacy {
            if !matches!(rel, DiplomaticState::War { .. }) {
                continue;
            }
            let surprise = s
                .incoming
                .get(enemy)
                .is_some_and(|start| day.saturating_sub(*start) < 7);
            for sys in w
                .galaxy
                .systems
                .values()
                .filter(|sys| sys.owner_polity.as_ref() == Some(id))
            {
                let occupied = sys.occupied_by.as_ref() == Some(enemy);
                let fleet = w.polities.get(enemy).is_some_and(|e| {
                    e.fleets.values().any(|f| {
                        f.system_id == sys.id
                            && f.ship_ids.iter().any(|ship| {
                                w.assets.ships.get(ship).is_some_and(|h| {
                                    h.hp_milli > 0
                                        && super::military::is_warship(h.specs.hull_class)
                                })
                            })
                    })
                });
                if occupied || fleet {
                    danger.insert(&sys.id);
                    if surprise && sys.id == p.capital_system_id {
                        shock = true
                    }
                }
            }
        }
        let mut total = 0i128;
        let mut exposed = 0i128;
        let mut shortage = 0i128;
        for pl in w.galaxy.planets.values().filter(|pl| {
            pl.owner_polity.as_ref() == Some(id) && pl.stage == ColonizationStage::Operational
        }) {
            let weight = i128::from(pl.population.max(0))
                + pl.dev
                    .firms
                    .values()
                    .map(|f| i128::from(f.labor_employed.max(0)) / i128::from(PERSONS_PER_POP))
                    .sum::<i128>();
            total += weight;
            if danger.contains(&pl.system_id) {
                exposed += weight;
            }
            shortage += weight * pl.dev.economy.shortage_tags.len().min(3) as i128;
        }
        let capital = danger.contains(&p.capital_system_id);
        let old = support_bp(w, id);
        s.target_bp =
            (base(w, id) + (exposed * 5500 / total.max(1)) as i64 + if capital { 3000 } else { 0 }
                - (shortage * 350 / total.max(1)) as i64)
                .clamp(0, 10000);
        let mut value = old + (s.target_bp - old).clamp(-10, 15);
        if shock
            && s.last_shock
                .is_none_or(|last| day.saturating_sub(last) >= 360)
        {
            value = value.max((old + 3500).min(s.target_bp));
            s.last_shock = Some(day);
            // Consume all current windows so simultaneous attacks cannot stack.
            s.incoming.clear();
        }
        s.change_bp = value - old;
        s.current = Some(value);
        s.last_day = Some(day);
        w.ledger
            .mobilization
            .entry(id.clone())
            .or_default()
            .policy
            .sentiment = s;
    }
}
fn apply(w: &mut WorldV2, id: &str, plan: &Plan) {
    let r = plan.rates;
    let p = w.polities.get_mut(id).unwrap();
    p.fiscal.sector_tax_bp.values_mut().for_each(|v| *v = r[0]);
    // The bilateral shipyard charter retains its own notice and cooldown rules.
    for (k, t) in &mut p.fiscal.tariffs {
        let i = match k.as_str() {
            "minerals" | "energy" | "food" | "rare_gas" => 2,
            "alloys" => 3,
            "consumer_goods" | "luxury_goods" => 4,
            "composites" | "superconductors" | "armor_plate" => 5,
            _ => continue,
        };
        t.import_bp = r[i].into();
        t.import_policy = match r[i] {
            0 => TariffPolicy::Encourage,
            2200.. => TariffPolicy::Protect,
            _ => TariffPolicy::Balanced,
        };
    }
    let b = w.ledger.mobilization.get_mut(id).unwrap();
    b.tax_bp = r[1];
    b.policy.active = plan.clone();
    b.policy.applied_month = w.clock.month_index().max(1);
}
pub fn settle(w: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = vec![];
    for id in w.ledger.mobilization.keys().cloned().collect::<Vec<_>>() {
        if !w.polities.contains_key(&id) {
            continue;
        }
        if let Some(plan) = w
            .ledger
            .mobilization
            .get_mut(&id)
            .unwrap()
            .policy
            .pending
            .take()
        {
            apply(w, &id, &plan);
        }
        let book = &w.ledger.mobilization[&id];
        let tax = i64::from(book.tax_bp);
        let mut state = book.policy.clone();
        let support = support_bp(w, &id);
        let war = w.polities[&id]
            .diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::War { .. }));
        state.planets.retain(|key, _| {
            w.galaxy
                .planets
                .get(key)
                .is_some_and(|p| p.owner_polity.as_ref() == Some(&id))
        });
        let mut total = Milli::ZERO;
        for p in w.galaxy.planets.values().filter(|p| {
            p.owner_polity.as_ref() == Some(&id) && p.stage == ColonizationStage::Operational
        }) {
            let v = state.planets.entry(p.id.clone()).or_default();
            let s = &w.galaxy.systems[&p.system_id];
            let local =
                s.blockaded_days > 0 || s.occupied_by.as_deref().is_some_and(|owner| owner != id);
            let drafted = w.polities[&id]
                .pop_pools
                .get(&p.id)
                .map_or(0, |pool| pool.monthly_drafted_persons);
            let lack = p.dev.economy.shortage_tags.len().min(3) as i64;
            let burden = (tax - 1500).max(0) / 3
                + drafted.saturating_mul(10000) / (p.population * PERSONS_PER_POP).max(1)
                + if local { 650 } else { 0 }
                + if war || local || state.applied_month > 0 {
                    lack * 125
                } else {
                    0
                };
            v.support_bp = support;
            if burden > 0 {
                v.months = v.months.saturating_add(1);
                v.fatigue_bp = (v.fatigue_bp + burden + if war { burden / 4 } else { 0 }).min(10000)
            } else {
                v.months = 0;
                v.fatigue_bp = (v.fatigue_bp - 300).max(0);
            }
            v.need = Milli((v.fatigue_bp - 1500).max(0) * p.population.max(0) / 1000);
            total += v.need;
        }
        let from = AccountId::Polity(id.clone());
        let paid = state
            .active
            .security
            .min(total)
            .min(w.ledger.balance(&from))
            .max(Milli::ZERO);
        if paid > Milli::ZERO {
            w.ledger.transfer(
                from,
                AccountId::Households(id.clone()),
                paid,
                "星球治安人员薪资",
                None,
            )?;
            w.polities.get_mut(&id).unwrap().last_monthly_expense += paid;
        }
        let mut running = 0i128;
        let mut assigned = Milli::ZERO;
        for (pid, v) in &mut state.planets {
            running += v.need.raw() as i128;
            let cumulative =
                Milli((running * i128::from(paid.raw()) / i128::from(total.raw().max(1))) as i64);
            v.paid = cumulative - assigned;
            assigned = cumulative;
            let coverage = v.paid.raw() * 10000 / v.need.raw().max(1);
            v.risk_bp = (v.fatigue_bp - 4500).max(0) * (10000 - support / 2) / 10000 * 5000
                / (5000 + coverage);
            v.unrest = v.cooldown == 0
                && v.months >= 3
                && DetRng::from_parts(&w.galaxy.report.map_seed, pid, w.clock.day).next_u64()
                    % 10000
                    < v.risk_bp as u64;
            v.cooldown = v.cooldown.saturating_sub(1);
            if v.unrest {
                v.cooldown = 3;
                let p = w.galaxy.planets.get_mut(pid).unwrap();
                p.stability_bp = (p.stability_bp - 500).max(0);
                notes.push(format!("{} 爆发骚乱，稳定度下降", p.name));
            }
        }
        w.ledger.mobilization.get_mut(&id).unwrap().policy = state;
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> WorldV2 {
        super::super::engine::new_world_v2(
            "tax".into(),
            &GalaxySpec::default(),
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }
    #[test]
    fn war_alone_does_not_unlock_home_defence() {
        let mut w = world();
        let a = w.player_polity_id.clone();
        let b = w.polities.keys().find(|id| **id != a).unwrap().clone();
        let home = w.polities[&a].capital_system_id.clone();
        let normal = support_bp(&w, &a);
        let foreign = support_bp(&w, &b);
        super::super::military::set_diplomacy(&mut w, &b, &a, "declare_war").unwrap();
        assert_eq!(support_bp(&w, &a), normal);
        w.galaxy.systems.get_mut(&home).unwrap().occupied_by = Some(b.clone());
        advance_support(&mut w);
        let peak = support_bp(&w, &a);
        assert!(peak > normal + 1000);
        assert!(mandate_bp(&w, &a) > 0);
        assert_eq!(support_bp(&w, &b), foreign);
        w.galaxy.systems.get_mut(&home).unwrap().occupied_by = None;
        w.clock.day += 1;
        advance_support(&mut w);
        assert_eq!(support_bp(&w, &a), peak - 10);
        let encoded = serde_json::to_string(&w.ledger.mobilization[&a].policy).unwrap();
        w.ledger.mobilization.get_mut(&a).unwrap().policy = serde_json::from_str(&encoded).unwrap();
        w.galaxy.systems.get_mut(&home).unwrap().occupied_by = Some(b.clone());
        w.clock.day += 1;
        advance_support(&mut w);
        advance_support(&mut w);
        assert_eq!(support_bp(&w, &a), peak + 5);
    }

    #[test]
    fn ordinary_exposure_ramps_and_empty_border_does_not_pay() {
        let mut w = world();
        let a = w.player_polity_id.clone();
        let b = w.polities.keys().find(|id| **id != a).unwrap().clone();
        let home = w.polities[&a].capital_system_id.clone();
        super::super::military::set_diplomacy(&mut w, &b, &a, "declare_war").unwrap();
        let normal = support_bp(&w, &a);
        let border = w
            .galaxy
            .systems
            .values_mut()
            .find(|s| s.owner_polity.is_none())
            .unwrap();
        border.owner_polity = Some(a.clone());
        border.occupied_by = Some(b.clone());
        advance_support(&mut w);
        assert_eq!(support_bp(&w, &a), normal);
        w.clock.day += 10;
        w.galaxy.systems.get_mut(&home).unwrap().occupied_by = Some(b.clone());
        advance_support(&mut w);
        assert_eq!(support_bp(&w, &a), normal + 15);
    }

    #[test]
    fn queue_preserves_pending_on_error_and_respects_charter() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let original = w.charter.corp_tax_bp;
        schedule(&mut w, &id, "war", None, Milli::ZERO, true).unwrap();
        assert!(!defense_credit(&w, &id));
        assert!(schedule(&mut w, &id, "peace", Some([9999; 8]), Milli::ZERO, false).is_err());
        let r = report(&w, &id);
        let data = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Report>(&data).unwrap(), r);
        assert_eq!(r.state.pending.unwrap().mode, "war");
        settle(&mut w).unwrap();
        assert_eq!(w.polities[&id].fiscal.tariffs["alloys"].import_bp, 0);
        assert_eq!(w.ledger.mobilization[&id].tax_bp, 2000);
        assert_eq!(w.charter.corp_tax_bp, original);
        assert!(defense_credit(&w, &id));
        assert_eq!(report(&w, &id).defense_limit, Milli::ZERO);
    }
    #[test]
    fn security_is_funded_and_does_not_erase_fatigue() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        let mut rates = Plan::default().rates;
        rates[1] = 10000;
        schedule(&mut w, &id, "war", Some(rates), Milli::ZERO, false).unwrap();
        for _ in 0..2 {
            settle(&mut w).unwrap();
        }
        let mut other = w.clone();
        let budget = Milli::from_int(100);
        schedule(&mut w, &id, "war", Some(rates), budget, false).unwrap();
        let treasury = AccountId::Polity(id.clone());
        let before = w.ledger.balance(&treasury);
        settle(&mut w).unwrap();
        settle(&mut other).unwrap();
        let a = report(&w, &id);
        let b = report(&other, &id);
        let paid = a
            .state
            .planets
            .values()
            .fold(Milli::ZERO, |x, v| x + v.paid);
        assert!(paid > Milli::ZERO && paid <= budget);
        assert_eq!(before - w.ledger.balance(&treasury), paid);
        assert_eq!(
            a.state.planets[&pid].fatigue_bp,
            b.state.planets[&pid].fatigue_bp
        );
        assert!(a.state.planets[&pid].risk_bp < b.state.planets[&pid].risk_bp);
        w.ledger.verify_invariants().unwrap();
        schedule(&mut w, &id, "peace", None, Milli::ZERO, false).unwrap();
        w.galaxy
            .planets
            .get_mut(&pid)
            .unwrap()
            .dev
            .economy
            .shortage_tags
            .clear();
        settle(&mut w).unwrap();
        let fatigue = report(&w, &id).state.planets[&pid].fatigue_bp;
        assert!(fatigue > 0 && fatigue < a.state.planets[&pid].fatigue_bp);
    }
}
