//! Economic policy is scheduled independently from diplomacy. A pre-policy
//! save keeps its legacy tax schedule until its lord adopts a bundle.
use super::types::*;
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
pub fn presets() -> [Plan; 3] {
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnrestStage {
    #[default]
    Calm,
    Warning,
    Strike,
    Sabotage,
    Rebellion,
}

impl UnrestStage {
    pub fn label_zh(self) -> &'static str {
        match self {
            UnrestStage::Calm => "平稳",
            UnrestStage::Warning => "骚乱预警",
            UnrestStage::Strike => "大罢工",
            UnrestStage::Sabotage => "蓄意破坏",
            UnrestStage::Rebellion => "武装叛乱",
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PolicyPreview {
    pub mode: String,
    pub projected_treasury_net: Milli,
    pub treasury_net_delta: Milli,
    pub projected_corp_profit: Milli,
    pub corp_profit_delta: Milli,
    pub ship_cost_delta_bp: i64,
    pub living_price_delta_bp: i64,
    pub projected_max_fatigue_delta_bp: i64,
    pub projected_security_need: Milli,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pressure {
    pub fatigue_bp: i64,
    pub support_bp: i64,
    pub need: Milli,
    pub paid: Milli,
    pub risk_bp: i64,
    pub months: u32,
    pub cooldown: u32,
    pub unrest: bool,
    pub purchasing_power_loss_bp: i64,
    pub baseline_real_pp: i64,
    pub monthly_casualties: i64,
    pub last_monthly_casualties: i64,
    pub cumulative_casualties: i64,
    /// FIFO queue of recent monthly birth cohorts (pop units) awaiting maturation into adult workforce.
    pub youth_cohorts: Vec<i64>,
    pub last_births: i64,
    pub baseline_births: i64,
    pub last_maturing_workforce: i64,
    pub birth_trend_bp: i64,
    pub cumulative_birth_deficit: i64,
    pub stage: UnrestStage,
    pub warning_months: u32,
    pub last_incident: Option<String>,
    pub strike_count: u32,
    pub sabotage_count: u32,
    pub rebellion_count: u32,
    pub top_drivers: Vec<(String, i64)>,
    pub recovery_months_est: u32,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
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
    #[serde(default)]
    pub defense_credit_reason: String,
    #[serde(default)]
    pub defense_credit_drawn: Milli,
    #[serde(default)]
    pub defense_credit_draws: u64,
    #[serde(default)]
    pub homeland_threatened: bool,
    pub support_bp: i64,
    #[serde(default)]
    pub previews: [PolicyPreview; 3],
    #[serde(default)]
    pub pending_preview: Option<PolicyPreview>,
}

pub fn report(w: &WorldV2, id: &str) -> Report {
    let state = w
        .ledger
        .mobilization
        .get(id)
        .map(|b| b.policy.clone())
        .unwrap_or_default();
    let all_presets = presets();
    let custom = all_presets
        .iter()
        .all(|p| p.mode != state.active.mode || p.rates != state.active.rates);
    let (defense_limit, defense_credit_reason) = super::banking::defense_credit_status(w, id);
    let (defense_credit_drawn, defense_credit_draws) = super::banking::defense_credit_stats(w, id);
    let previews = [
        preview_plan(w, id, &all_presets[0]),
        preview_plan(w, id, &all_presets[1]),
        preview_plan(w, id, &all_presets[2]),
    ];
    let pending_preview = state.pending.as_ref().map(|pl| preview_plan(w, id, pl));
    Report {
        state,
        presets: all_presets,
        custom,
        defense_limit,
        defense_credit_reason,
        defense_credit_drawn,
        defense_credit_draws,
        homeland_threatened: homeland_threatened(w, id),
        support_bp: support_bp(w, id),
        previews,
        pending_preview,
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
    let emergency_home_defense = defense_credit && homeland_threatened(w, id);
    let policy = &mut w
        .ledger
        .mobilization
        .entry(id.into())
        .or_default()
        .policy;
    if emergency_home_defense {
        // Emergency homeland defense credit authorization takes effect immediately when home
        // territory is already under active attack/occupation/blockade; fiscal tax/tariff schedules
        // remain queued for the next monthly boundary.
        policy.active.defense_credit = true;
    }
    policy.pending = Some(plan);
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
    /// Rolling war-support drag from real combat crew casualties (capped globally per polity).
    pub recent_casualty_drag_bp: i64,
    /// Cumulative war-support shocks absorbed from switching war goals.
    pub goal_shock_total_bp: i64,
    /// Ongoing target weariness when pressing an offensive Annex/Vassalize war goal with safe homeland.
    pub offensive_weariness_bp: i64,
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

/// Apply an immediate war-support shock (e.g., defender switching war goal during counter-offensive).
pub(super) fn apply_war_goal_shock(w: &mut WorldV2, id: &str, shock_bp: i64) {
    if shock_bp <= 0 {
        return;
    }
    let old = support_bp(w, id);
    let next = (old - shock_bp).clamp(0, 10_000);
    let s = &mut w
        .ledger
        .mobilization
        .entry(id.into())
        .or_default()
        .policy
        .sentiment;
    s.current = Some(next);
    s.change_bp = next - old;
    s.goal_shock_total_bp = s.goal_shock_total_bp.saturating_add(old - next);
}

/// Feed real combat crew casualties from `military::record_ship_crew_casualties` into both
/// planetary war fatigue and polity-wide war support drag (globally capped so multi-front wars
/// cannot farm or overflow sentiment).
pub(super) fn record_casualties(w: &mut WorldV2, polity_id: &str, planet_id: &str, crew_lost: i64) {
    if crew_lost <= 0 || !w.polities.contains_key(polity_id) {
        return;
    }
    let total_polity_persons: i64 = w.polities[polity_id]
        .pop_pools
        .values()
        .map(|pool| pool.total_persons().max(0))
        .sum::<i64>()
        .max(1);
    let drag_weight = w.rules_cfg.war_support_casualty_drag_bp.max(0);
    let drag_add = ((crew_lost as i128 * drag_weight as i128 * 100)
        / (total_polity_persons as i128 * 10_000))
        .clamp(0, 1_500) as i64;
    // Ensure even small real crew losses register at least 1 bp per 50 crew lost when weight > 0.
    let drag_add = if drag_weight > 0 && drag_add == 0 && crew_lost >= 20 {
        ((crew_lost * drag_weight) / (total_polity_persons.max(1) * 10)).max(1)
    } else {
        drag_add
    };

    let policy = &mut w
        .ledger
        .mobilization
        .entry(polity_id.into())
        .or_default()
        .policy;
    let p = policy.planets.entry(planet_id.into()).or_default();
    p.monthly_casualties = p.monthly_casualties.saturating_add(crew_lost);
    p.cumulative_casualties = p.cumulative_casualties.saturating_add(crew_lost);

    policy.sentiment.recent_casualty_drag_bp = (policy.sentiment.recent_casualty_drag_bp + drag_add)
        .clamp(0, 3_500);
}

/// True iff any owned star system of `id` is currently occupied, blockaded, under battle,
/// or entered by active hostile warships of a polity at war with `id`.
pub fn homeland_threatened(w: &WorldV2, id: &str) -> bool {
    let Some(p) = w.polities.get(id) else {
        return false;
    };
    let war_enemies: BTreeSet<&str> = p
        .diplomacy
        .iter()
        .filter_map(|(enemy, rel)| {
            matches!(rel, DiplomaticState::War { .. }).then_some(enemy.as_str())
        })
        .collect();
    for sys in w
        .galaxy
        .systems
        .values()
        .filter(|sys| sys.owner_polity.as_deref() == Some(id))
    {
        if sys.occupied_by.as_deref().is_some_and(|occ| occ != id) {
            return true;
        }
        if sys.blockaded_days > 0 {
            return true;
        }
        if w.battles.iter().any(|b| {
            b.system_id == sys.id && (b.attacker_polity == id || b.defender_polity == id)
        }) {
            return true;
        }
        if war_enemies.iter().any(|enemy| {
            w.polities.get(*enemy).is_some_and(|e| {
                e.fleets.values().any(|f| {
                    f.system_id == sys.id
                        && f.ship_ids.iter().any(|ship| {
                            w.assets.ships.get(ship).is_some_and(|h| {
                                h.hp_milli > 0 && super::military::is_warship(h.specs.hull_class)
                            })
                        })
                })
            })
        }) {
            return true;
        }
    }
    false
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

fn polity_has_warships_in_system(w: &WorldV2, polity_id: &str, system_id: &str) -> bool {
    w.polities.get(polity_id).is_some_and(|pol| {
        pol.fleets.values().any(|f| {
            f.system_id == system_id
                && f.owner_house.is_none()
                && f.ship_ids.iter().any(|ship| {
                    w.assets.ships.get(ship).is_some_and(|h| {
                        h.hp_milli > 0 && super::military::is_warship(h.specs.hull_class)
                    })
                })
        })
    })
}

/// Returns true iff `war.defender` currently has no home systems occupied by `war.initiator`
/// and no active initiator warships inside its owned systems.
pub fn is_defender_homeland_safe(w: &WorldV2, war: &WarRecord) -> bool {
    for sys in w
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(war.defender.as_str()))
    {
        if sys.occupied_by.as_deref() == Some(war.initiator.as_str()) {
            return false;
        }
        if polity_has_warships_in_system(w, &war.initiator, &sys.id) {
            return false;
        }
    }
    true
}

/// Returns true iff `war.defender` has active warships in or occupies at least one system of `war.initiator`.
pub fn defender_in_enemy_territory(w: &WorldV2, war: &WarRecord) -> bool {
    w.galaxy.systems.values().any(|sys| {
        sys.owner_polity.as_deref() == Some(war.initiator.as_str())
            && (sys.occupied_by.as_deref() == Some(war.defender.as_str())
                || polity_has_warships_in_system(w, &war.defender, &sys.id))
    })
}

fn sync_war_records(w: &mut WorldV2) {
    let day = w.clock.day;
    let keys: Vec<String> = w.ledger.wars.keys().cloned().collect();
    for key in keys {
        let Some(war_snap) = w.ledger.wars.get(&key).cloned() else {
            continue;
        };
        let active = w
            .polities
            .get(&war_snap.initiator)
            .and_then(|p| p.diplomacy.get(&war_snap.defender))
            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        if !active {
            w.ledger.wars.remove(&key);
            continue;
        }
        let safe = is_defender_homeland_safe(w, &war_snap);
        let in_enemy = defender_in_enemy_territory(w, &war_snap);
        if let Some(war) = w.ledger.wars.get_mut(&key) {
            if !safe {
                war.defender_homeland_invaded = true;
                war.defender_counter_offensive = false;
            } else {
                if war.defender_homeland_invaded && war.last_safety_restored_day.is_none() {
                    war.last_safety_restored_day = Some(day);
                }
                if in_enemy {
                    war.defender_counter_offensive = true;
                }
            }
        }
    }
}

// One update per simulated day. Territory changes influence the target,
// never grant repeatable points. Civilian and industrial exposure are
// measured once per world even when several enemy fleets are present.
pub(super) fn advance_support(w: &mut WorldV2) {
    sync_war_records(w);
    let day = w.clock.day;
    let gain_cap = w.rules_cfg.war_support_daily_gain_cap_bp.max(1);
    let decay_cap = w.rules_cfg.war_support_daily_decay_cap_bp.max(1);

    let polity_ids: Vec<String> = w.polities.keys().cloned().collect();
    for id in polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(&id) {
            continue;
        }
        let Some(p) = w.polities.get(&id) else {
            continue;
        };
        if p.defeated {
            continue;
        }
        let mut s = w
            .ledger
            .mobilization
            .get(&id)
            .map(|b| b.policy.sentiment.clone())
            .unwrap_or_default();
        if s.last_day == Some(day) {
            continue;
        }
        let war = |who: &str| matches!(p.diplomacy.get(who), Some(DiplomaticState::War { .. }));
        let any_war = p
            .diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::War { .. }));
        s.incoming.retain(|who, _| war(who));
        let mut danger = BTreeSet::new();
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
                .filter(|sys| sys.owner_polity.as_deref() == Some(id.as_str()))
            {
                let occupied = sys.occupied_by.as_ref() == Some(enemy);
                let in_battle = w.battles.iter().any(|b| {
                    b.system_id == sys.id
                        && ((b.attacker_polity == id && &b.defender_polity == enemy)
                            || (&b.attacker_polity == enemy && b.defender_polity == id))
                });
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
                if occupied || fleet || in_battle {
                    danger.insert(sys.id.clone());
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
            pl.owner_polity.as_deref() == Some(id.as_str())
                && matches!(
                    pl.stage,
                    ColonizationStage::Operational | ColonizationStage::Colony { .. }
                )
                && pl.population > 0
        }) {
            let labor_units_per_pop =
                (crate::v2::types::PERSONS_PER_POP / crate::v2::types::LABOR_PERSONS_PER_UNIT).max(1);
            let weight = i128::from(pl.population.max(0))
                + pl.dev
                    .firms
                    .values()
                    .map(|f| i128::from(f.labor_employed.max(0)) / i128::from(labor_units_per_pop))
                    .sum::<i128>();
            total += weight;
            if danger.contains(&pl.system_id) {
                exposed += weight;
            }
            shortage += weight * pl.dev.economy.shortage_tags.len().min(3) as i128;
        }
        let capital = danger.contains(&p.capital_system_id);

        // Pursuing an offensive Annex/Vassalize goal while homeland is already safe applies a
        // modest weariness drag so counter-offensive wars of conquest visibly test public backing.
        let offensive_goal_active = danger.is_empty()
            && w.ledger.wars.values().any(|war| {
                (war.defender == id
                    && matches!(war.defender_goal, WarGoal::Annex | WarGoal::Vassalize))
                    || (war.initiator == id
                        && war.start_day + 180 <= day
                        && matches!(war.initiator_goal, WarGoal::Annex | WarGoal::Vassalize))
            });
        s.offensive_weariness_bp = if offensive_goal_active { 400 } else { 0 };

        // Populated homeland invasion rallies public defense backing (while empty unpopulated border
        // rocks keep `exposed == 0` and pay zero support); local trade specialization tags only erode
        // support during foreign wars when the homeland itself is safe.
        let homeland_rally_bp = if exposed > 0 { 1_500 } else { 0 };
        let shortage_drag_bp = if any_war && danger.is_empty() {
            (shortage * 350 / total.max(1)) as i64
        } else {
            0
        };

        let casualty_drag = s.recent_casualty_drag_bp.clamp(0, 3_500);
        let old = support_bp(w, &id);
        s.target_bp = (base(w, &id)
            + homeland_rally_bp
            + (exposed * 5500 / total.max(1)) as i64
            + if capital { 3000 } else { 0 }
            - shortage_drag_bp
            - casualty_drag
            - s.offensive_weariness_bp)
            .clamp(0, 10000);
        let mut value = old + (s.target_bp - old).clamp(-decay_cap, gain_cap);
        if shock
            && s.last_shock
                .is_none_or(|last| day.saturating_sub(last) >= 360)
        {
            value = value.max((old + 3500).min(s.target_bp));
            s.last_shock = Some(day);
            // Consume all current windows so simultaneous attacks cannot stack.
            s.incoming.clear();
        }
        // Gently decay rolling casualty drag over time so post-war recovery works smoothly.
        let drag_decay = if any_war { 4 } else { 10 };
        s.recent_casualty_drag_bp = s.recent_casualty_drag_bp.saturating_sub(drag_decay);

        s.change_bp = value - old;
        s.current = Some(value);
        s.last_day = Some(day);
        w.ledger
            .mobilization
            .entry(id)
            .or_default()
            .policy
            .sentiment = s;
    }
}

fn is_mobilized_posture(mode: &str, payroll_tax_bp: i64) -> bool {
    mode != "peace" || payroll_tax_bp > 1_500
}

fn effective_fatigue_recovery_bp(
    cur_fatigue_bp: i64,
    war: bool,
    local: bool,
    mode: &str,
    payroll_tax_bp: i64,
    base_recovery_bp: i64,
) -> i64 {
    if !war && !local && !is_mobilized_posture(mode, payroll_tax_bp) {
        base_recovery_bp.saturating_mul(2) + cur_fatigue_bp.max(0) / 10
    } else {
        base_recovery_bp
    }
}

/// Real post-tax purchasing power index (pure integer Milli-baskets per 1000 pop).
/// Unified ratio: `after_tax_wage_capacity / (population * effective_living_basket)` — avoids
/// double-counting tax rates and nominal income loss, and avoids false peacetime collapses when
/// healthy non-distressed firms pause a monthly shift with full output warehouses ("控产保本").
fn compute_real_pp(w: &WorldV2, polity_id: &str, pl: &PlanetNode, payroll_tax_bp: i64) -> i64 {
    let unit = if pl.dev.local_wage_milli.raw() > 0 {
        pl.dev.local_wage_milli.raw()
    } else {
        6_500
    };
    let firm_health_bp: i128 = if pl.dev.firms.is_empty() {
        10_000
    } else {
        let mut tot_scale = 0i128;
        let mut active_scale = 0i128;
        for f in pl.dev.firms.values() {
            let sc = f.installed_scale.raw().max(1) as i128;
            tot_scale += sc;
            if !f.suspended {
                if f.distress_months >= 2 {
                    active_scale += sc / 2;
                } else {
                    active_scale += sc;
                }
            }
        }
        if tot_scale > 0 {
            ((active_scale * 10_000) / tot_scale).clamp(2_000, 10_000)
        } else {
            10_000
        }
    };
    let gross_wages = Milli(
        (((unit as i128 * pl.population.max(1) as i128 * firm_health_bp) / (100 * 10_000)).max(1))
            as i64,
    );
    let after_tax = gross_wages.mul_bp_floor((10_000 - payroll_tax_bp.clamp(0, 10_000)).max(0));
    let food = super::vic3_economy::domestic_price(w, polity_id, "food");
    let energy = super::vic3_economy::domestic_price(w, polity_id, "energy");
    let goods = super::vic3_economy::domestic_price(w, polity_id, "consumer_goods");
    let city_tax_bp = super::planetary::effective_city_consumption_tax_bp(w, polity_id, pl) as i64;
    let basket = (food + energy + goods)
        .mul_bp(10_000 + city_tax_bp)
        .max(Milli(1));
    let denom = (pl.population.max(1) as i128) * (basket.raw() as i128);
    ((after_tax.raw() as i128 * 1_000_000) / denom.max(1)).clamp(0, i64::MAX as i128) as i64
}

fn compute_planet_burden(
    w: &WorldV2,
    id: &str,
    p: &PlanetNode,
    payroll_tax_bp: i64,
    baseline_real_pp: i64,
    monthly_casualties: i64,
    war: bool,
    mode: &str,
) -> (i64, i64, bool, Vec<(String, i64)>) {
    let s = &w.galaxy.systems[&p.system_id];
    let local = s.blockaded_days > 0 || s.occupied_by.as_deref().is_some_and(|owner| owner != id);
    let drafted = w.polities[id]
        .pop_pools
        .get(&p.id)
        .map_or(0, |pool| pool.monthly_drafted_persons);
    let pop_persons = (p.population * PERSONS_PER_POP).max(1);
    // Military-age mobilization pool (`1%` of total planetary residents, e.g. 3.5M on a 3.5亿 world),
    // keeping draft & combat casualty fatigue calibrated to `1k`-unit interstellar fleets!
    let military_pool_base = (pop_persons / 100).max(1);

    let real_pp = compute_real_pp(w, id, p, payroll_tax_bp);
    let pp_loss_bp = if baseline_real_pp > 0 {
        (((baseline_real_pp - real_pp).max(0) as i128 * 10_000) / baseline_real_pp as i128)
            .clamp(0, 10_000) as i64
    } else {
        0
    };
    let pp_burden = ((pp_loss_bp as i128 * w.rules_cfg.policy_fatigue_pp_weight_bp as i128)
        / 10_000) as i64;
    let draft_burden = drafted.saturating_mul(10_000) / military_pool_base;
    let casualty_burden = if monthly_casualties > 0 {
        (((monthly_casualties as i128 * w.rules_cfg.policy_fatigue_casualty_weight_bp as i128)
            + military_pool_base as i128
            - 1)
            / military_pool_base as i128)
            .clamp(1, 4_000) as i64
    } else {
        0
    };
    let lack = p.dev.economy.shortage_tags.len().min(3) as i64;
    let mobilized = is_mobilized_posture(mode, payroll_tax_bp);
    let shortage_burden = if war || local || mobilized {
        lack * w.rules_cfg.policy_fatigue_shortage_bp
    } else {
        0
    };
    let local_burden = if local { 650 } else { 0 };

    let mut drivers: Vec<(String, i64)> = Vec::new();
    if pp_burden > 0 {
        drivers.push(("实际购买力下降".into(), pp_burden));
    }
    if shortage_burden > 0 {
        drivers.push(("民生物资短缺".into(), shortage_burden));
    }
    if draft_burden > 0 {
        drivers.push(("战时征兵负担".into(), draft_burden));
    }
    if casualty_burden > 0 {
        drivers.push(("战斗人员伤亡".into(), casualty_burden));
    }
    if local_burden > 0 {
        drivers.push(("星系封锁/占领".into(), local_burden));
    }
    drivers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    drivers.truncate(3);

    let base_burden = pp_burden + draft_burden + casualty_burden + shortage_burden + local_burden;
    (base_burden, pp_loss_bp, local, drivers)
}

/// Pure-Rust preview of adopting `plan` next month (treasury net, corp profit, ship cost,
/// living prices, pressure, and security need — strictly ZERO JS gameplay math!).
pub fn preview_plan(w: &WorldV2, id: &str, plan: &Plan) -> PolicyPreview {
    let Some(pol) = w.polities.get(id) else {
        return PolicyPreview {
            mode: plan.mode.clone(),
            ..Default::default()
        };
    };
    let book_opt = w.ledger.mobilization.get(id);
    let cur_payroll_bp = book_opt.map_or(0, |b| b.tax_bp as i64);
    let cur_corp_bp = pol
        .fiscal
        .sector_tax_bp
        .get(&FirmSector::HeavyAlloy)
        .copied()
        .unwrap_or(1500) as i64;
    let cur_raw_bp = pol
        .fiscal
        .tariffs
        .get("minerals")
        .map_or(500, |t| t.import_bp as i64);
    let cur_alloy_bp = pol
        .fiscal
        .tariffs
        .get("alloys")
        .map_or(1000, |t| t.import_bp as i64);
    let cur_goods_bp = pol
        .fiscal
        .tariffs
        .get("consumer_goods")
        .map_or(1500, |t| t.import_bp as i64);
    let cur_parts_bp = pol
        .fiscal
        .tariffs
        .get("composites")
        .map_or(2000, |t| t.import_bp as i64);
    let cur_security = book_opt.map_or(Milli::ZERO, |b| b.policy.active.security);

    let mut total_wages = Milli::ZERO;
    let mut total_corp_profit = Milli::ZERO;
    let mut max_fatigue_delta_bp = 0i64;
    let mut projected_security_need = Milli::ZERO;

    let war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let cur_mode = book_opt.map_or("peace", |b| b.policy.active.mode.as_str());

    for pl in w.galaxy.planets.values().filter(|pl| {
        pl.owner_polity.as_deref() == Some(id) && pl.stage == ColonizationStage::Operational
    }) {
        total_wages += pl.dev.economy.household_wage_income;
        total_corp_profit += pl.dev.economy.corporate_profit_total.max(Milli::ZERO);

        let cur_p = book_opt
            .and_then(|b| b.policy.planets.get(&pl.id))
            .cloned()
            .unwrap_or_default();
        let baseline_pp = if cur_p.baseline_real_pp > 0 {
            cur_p.baseline_real_pp
        } else {
            compute_real_pp(w, id, pl, cur_payroll_bp.min(1_500))
        };
        let (cur_b, _, local, _) = compute_planet_burden(
            w,
            id,
            pl,
            cur_payroll_bp,
            baseline_pp,
            cur_p.monthly_casualties,
            war,
            cur_mode,
        );
        let new_payroll_bp = i64::from(plan.rates[1]);
        let (new_b, _, _, _) = compute_planet_burden(
            w,
            id,
            pl,
            new_payroll_bp,
            baseline_pp,
            cur_p.monthly_casualties,
            war,
            &plan.mode,
        );
        let amp = w.rules_cfg.policy_fatigue_war_amp_bp.max(0);
        let rec = w.rules_cfg.policy_fatigue_recovery_bp.max(1);
        let step = |b: i64, mode: &str, tax_bp: i64| {
            let amp = if war && b > 0 {
                (b as i128 * amp as i128 / 10_000) as i64
            } else {
                0
            };
            let eff_rec =
                effective_fatigue_recovery_bp(cur_p.fatigue_bp, war, local, mode, tax_bp, rec);
            let net = b + amp - eff_rec;
            (cur_p.fatigue_bp + net).clamp(0, 10_000)
        };
        let cur_next = step(cur_b, cur_mode, cur_payroll_bp);
        let new_next = step(new_b, &plan.mode, new_payroll_bp);
        let delta = new_next - cur_next;
        if delta.abs() > max_fatigue_delta_bp.abs() {
            max_fatigue_delta_bp = delta;
        }
        projected_security_need += Milli((new_next - 1_500).max(0) * pl.population.max(0) / 1_000);
    }

    let corp_tax_delta = total_corp_profit.mul_bp_floor(i64::from(plan.rates[0]) - cur_corp_bp);
    let payroll_tax_delta = total_wages.mul_bp_floor(i64::from(plan.rates[1]) - cur_payroll_bp);
    let security_delta =
        plan.security.min(projected_security_need) - cur_security.min(projected_security_need);

    let cur_recurring = super::public_finance::recurring_expense(w, pol);
    let cur_treasury_net = pol.last_monthly_tax_revenue - cur_recurring;
    let treasury_net_delta = corp_tax_delta + payroll_tax_delta - security_delta;
    let projected_treasury_net = cur_treasury_net + treasury_net_delta;

    let cur_after_tax_profit = total_corp_profit.mul_bp_floor((10_000 - cur_corp_bp).max(0));
    let corp_profit_delta = -corp_tax_delta;
    let projected_corp_profit = (cur_after_tax_profit + corp_profit_delta).max(Milli::ZERO);

    let ship_cost_delta_bp = ((i64::from(plan.rates[2]) - cur_raw_bp) * 15
        + (i64::from(plan.rates[3]) - cur_alloy_bp) * 45
        + (i64::from(plan.rates[5]) - cur_parts_bp) * 40)
        / 100;
    let living_price_delta_bp = ((i64::from(plan.rates[2]) - cur_raw_bp) * 50
        + (i64::from(plan.rates[4]) - cur_goods_bp) * 50)
        / 100;

    PolicyPreview {
        mode: plan.mode.clone(),
        projected_treasury_net,
        treasury_net_delta,
        projected_corp_profit,
        corp_profit_delta,
        ship_cost_delta_bp,
        living_price_delta_bp,
        projected_max_fatigue_delta_bp: max_fatigue_delta_bp,
        projected_security_need,
    }
}

/// Advance monthly birth cohorts with age-cohort workforce lag.
///
/// Returns `(actual_births_pop, maturing_workforce_pop)`:
/// - `actual_births_pop` is added to total planet population immediately (reflecting birth drop right away).
/// - `maturing_workforce_pop` is added to `PlanetPopPool::civilian_persons` ONLY after the cohort ages
///   through `rules_cfg.policy_birth_workforce_lag_months` (default 18 months).
pub(super) fn advance_planet_demographics(
    w: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    current_pop: i64,
) -> (i64, i64) {
    let lag = w.rules_cfg.policy_birth_workforce_lag_months.max(1) as usize;
    let birth_pen_bp = w.rules_cfg.policy_fatigue_birth_penalty_bp.clamp(0, 10_000);
    let baseline_births = ((current_pop * 4) / 1_000).max(2);

    let policy = &mut w
        .ledger
        .mobilization
        .entry(polity_id.into())
        .or_default()
        .policy;
    let pressure = policy.planets.entry(planet_id.into()).or_default();

    let fatigue = pressure.fatigue_bp.clamp(0, 10_000);
    let reduction = (baseline_births * fatigue * birth_pen_bp) / (10_000 * 10_000);
    let actual_births = (baseline_births - reduction).max(0);

    pressure.youth_cohorts.push(actual_births);
    let maturing = if pressure.youth_cohorts.len() > lag {
        pressure.youth_cohorts.remove(0)
    } else {
        // Pre-war cohort born before tracking started matures at peacetime baseline rate.
        baseline_births
    };

    pressure.baseline_births = baseline_births;
    pressure.last_births = actual_births;
    pressure.last_maturing_workforce = maturing;
    pressure.birth_trend_bp = ((actual_births * 10_000) / baseline_births.max(1)).clamp(0, 15_000);
    pressure.cumulative_birth_deficit = pressure
        .cumulative_birth_deficit
        .saturating_add((baseline_births - actual_births).max(0));

    (actual_births, maturing)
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

pub fn apply_pending(w: &mut WorldV2) {
    for id in w.ledger.mobilization.keys().cloned().collect::<Vec<_>>() {
        if crate::v2::wild_factions::is_non_civilized_polity(&id) || !w.polities.contains_key(&id)
        {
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
    }
}

pub fn settle(w: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    apply_pending(w);
    let mut notes = vec![];
    let war_amp_bp = w.rules_cfg.policy_fatigue_war_amp_bp.max(0);
    let recovery_bp = w.rules_cfg.policy_fatigue_recovery_bp.max(1);
    let unrest_thresh = w.rules_cfg.policy_unrest_threshold_bp;
    let unrest_cooldown = w.rules_cfg.policy_unrest_cooldown_months.max(1);

    for id in w.ledger.mobilization.keys().cloned().collect::<Vec<_>>() {
        if crate::v2::wild_factions::is_non_civilized_polity(&id) || !w.polities.contains_key(&id)
        {
            continue;
        }
        let book = &w.ledger.mobilization[&id];
        let tax = i64::from(book.tax_bp);
        let mut state = book.policy.clone();
        let support = support_bp(w, &id);
        let war = w.polities[&id].diplomacy.iter().any(|(oid, d)| {
            !crate::v2::wild_factions::is_wild_faction_polity(oid)
                && matches!(d, DiplomaticState::War { .. })
        });
        state.planets.retain(|key, _| {
            w.galaxy
                .planets
                .get(key)
                .is_some_and(|p| p.owner_polity.as_deref() == Some(id.as_str()))
        });
        let mut total = Milli::ZERO;
        for p in w.galaxy.planets.values().filter(|p| {
            p.owner_polity.as_deref() == Some(id.as_str())
                && p.stage == ColonizationStage::Operational
        }) {
            let v = state.planets.entry(p.id.clone()).or_default();
            let cur_real_pp = compute_real_pp(w, &id, p, tax);
            if v.baseline_real_pp <= 0
                || (state.applied_month == 0 && !war && w.clock.month_index() <= 2 && cur_real_pp > 0)
            {
                // Anchor baseline real purchasing power at <= 15% reference payroll tax after initial
                // real market clearing (avoiding Day-0 synthetic bootstrap cliff while keeping
                // higher taxes or basket inflation cleanly captured with zero double-counting).
                v.baseline_real_pp = compute_real_pp(w, &id, p, tax.min(1_500)).max(1);
            }
            let monthly_cas = std::mem::take(&mut v.monthly_casualties);
            v.last_monthly_casualties = monthly_cas;

            let (burden, pp_loss_bp, local, drivers) = compute_planet_burden(
                w,
                &id,
                p,
                tax,
                v.baseline_real_pp,
                monthly_cas,
                war,
                &state.active.mode,
            );
            // In peace with non-punitive payroll tax (<= 15%), adapt baseline living-standard
            // expectations (50%/month EMA) so normal multi-year demographic/frontier transitions
            // and post-war stabilization do not lock in stale pre-war baselines, while sudden
            // inflation shocks or wartime tax/price squeezes still bite immediately!
            if !war && tax <= 1_500 && cur_real_pp > 0 {
                v.baseline_real_pp = ((v.baseline_real_pp as i128 * 50 + cur_real_pp as i128 * 50) / 100)
                    .max(1) as i64;
            }
            v.purchasing_power_loss_bp = pp_loss_bp;
            v.top_drivers = drivers;
            v.support_bp = support;

            // Net monthly fatigue flow: burden (amplified in war) minus natural recovery.
            // Peacetime demobilization (!war && !local && peace posture) recovers faster than
            // wartime lull recovery so post-war fatigue genuinely decays from wartime peaks.
            let amp = if war && burden > 0 {
                (burden as i128 * war_amp_bp as i128 / 10_000) as i64
            } else {
                0
            };
            let eff_recovery_bp = effective_fatigue_recovery_bp(
                v.fatigue_bp,
                war,
                local,
                &state.active.mode,
                tax,
                recovery_bp,
            );
            let net_delta = burden + amp - eff_recovery_bp;
            if net_delta > 0 {
                v.months = v.months.saturating_add(1);
                v.fatigue_bp = (v.fatigue_bp + net_delta).min(10_000);
            } else {
                v.months = 0;
                v.fatigue_bp = (v.fatigue_bp + net_delta).max(0);
            }
            v.recovery_months_est = if v.fatigue_bp <= 0 {
                0
            } else {
                ((v.fatigue_bp + eff_recovery_bp - 1) / eff_recovery_bp) as u32
            };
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
        let map_seed = w.galaxy.report.map_seed.clone();
        let now_day = w.clock.day;
        for (pid, v) in &mut state.planets {
            running += v.need.raw() as i128;
            let cumulative =
                Milli((running * i128::from(paid.raw()) / i128::from(total.raw().max(1))) as i64);
            v.paid = cumulative - assigned;
            assigned = cumulative;
            let coverage = v.paid.raw() * 10000 / v.need.raw().max(1);
            v.risk_bp = (v.fatigue_bp - unrest_thresh).max(0) * (10000 - support / 2) / 10000
                * 5000
                / (5000 + coverage);

            v.unrest = false;
            v.last_incident = None;

            // De-escalate unrest stage smoothly when pressure is relieved.
            if v.fatigue_bp < unrest_thresh || v.risk_bp == 0 {
                v.stage = match v.stage {
                    UnrestStage::Rebellion => UnrestStage::Sabotage,
                    UnrestStage::Sabotage => UnrestStage::Strike,
                    UnrestStage::Strike => UnrestStage::Warning,
                    UnrestStage::Warning | UnrestStage::Calm => {
                        v.warning_months = 0;
                        UnrestStage::Calm
                    }
                };
                if v.fatigue_bp < 2_500 {
                    v.stage = UnrestStage::Calm;
                    v.warning_months = 0;
                }
                v.cooldown = v.cooldown.saturating_sub(1);
                continue;
            }

            // Escalation requires entering explicit Warning state BEFORE Strike -> Sabotage -> Rebellion.
            if v.stage == UnrestStage::Calm {
                if v.months >= 2 {
                    v.stage = UnrestStage::Warning;
                    v.warning_months = 1;
                    let pname = w
                        .galaxy
                        .planets
                        .get(pid)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| pid.clone());
                    v.last_incident = Some("骚乱预警".into());
                    notes.push(format!("{pname} 社会疲劳持续偏高，进入骚乱预警状态"));
                }
                v.cooldown = v.cooldown.saturating_sub(1);
                continue;
            }

            let can_roll = v.cooldown == 0 && v.months >= 3;
            v.cooldown = v.cooldown.saturating_sub(1);
            if can_roll {
                let roll = DetRng::from_parts(&map_seed, pid, now_day).next_u64() % 10_000;
                if roll < v.risk_bp as u64 {
                    v.unrest = true;
                    let next_stage = match v.stage {
                        UnrestStage::Calm | UnrestStage::Warning => UnrestStage::Strike,
                        UnrestStage::Strike => UnrestStage::Sabotage,
                        UnrestStage::Sabotage | UnrestStage::Rebellion => UnrestStage::Rebellion,
                    };
                    v.stage = next_stage;
                    match next_stage {
                        UnrestStage::Strike => {
                            v.strike_count = v.strike_count.saturating_add(1);
                            v.cooldown = unrest_cooldown;
                            v.last_incident = Some("大罢工".into());
                            if let Some(p) = w.galaxy.planets.get_mut(pid) {
                                p.stability_bp = (p.stability_bp - 450).max(0);
                                p.happiness_bp = (p.happiness_bp - 350).max(0);
                                for firm in p.dev.firms.values_mut() {
                                    firm.efficiency_bp = firm.efficiency_bp.saturating_sub(250).max(4_000);
                                }
                                notes.push(format!("{} 爆发大罢工，稳定度与工业效率受损", p.name));
                            }
                        }
                        UnrestStage::Sabotage => {
                            v.sabotage_count = v.sabotage_count.saturating_add(1);
                            v.cooldown = unrest_cooldown;
                            v.last_incident = Some("蓄意破坏".into());
                            if let Some(p) = w.galaxy.planets.get_mut(pid) {
                                p.stability_bp = (p.stability_bp - 750).max(0);
                                p.infra_score_bp = p.infra_score_bp.saturating_sub(400);
                                // Real physical inventory loss (15% of local finished stocks; zero money created).
                                for firm in p.dev.firms.values_mut() {
                                    for qty in firm.output_inventory.values_mut() {
                                        *qty = qty.mul_bp_floor(8_500);
                                    }
                                }
                                notes.push(format!("{} 发生蓄意破坏，基础设施与成品库存受损", p.name));
                            }
                        }
                        UnrestStage::Rebellion => {
                            v.rebellion_count = v.rebellion_count.saturating_add(1);
                            v.cooldown = unrest_cooldown + 1;
                            v.last_incident = Some("武装叛乱".into());
                            let sys_id_opt = w.galaxy.planets.get(pid).map(|p| p.system_id.clone());
                            if let Some(p) = w.galaxy.planets.get_mut(pid) {
                                p.stability_bp = (p.stability_bp - 1_200).max(0);
                                p.happiness_bp = (p.happiness_bp - 800).max(0);
                                notes.push(format!("{} 爆发武装叛乱，稳定度重创、防务受损！", p.name));
                            }
                            if let Some(sid) = sys_id_opt {
                                if let Some(sys) = w.galaxy.systems.get_mut(&sid) {
                                    sys.starbase_hp = sys.starbase_hp.mul_div_floor_75();
                                }
                            }
                        }
                        UnrestStage::Calm | UnrestStage::Warning => {}
                    }
                } else {
                    v.warning_months = v.warning_months.saturating_add(1);
                }
            } else {
                v.warning_months = v.warning_months.saturating_add(1);
            }
        }
        w.ledger.mobilization.get_mut(&id).unwrap().policy = state;
    }

    // Settle monthly tributary vassal payments (pure zero-sum ledger transfers).
    let now_month = w.clock.month_index();
    let vassal_keys: Vec<String> = w.ledger.vassals.keys().cloned().collect();
    for vassal_id in vassal_keys {
        let Some(term) = w.ledger.vassals.get(&vassal_id).cloned() else {
            continue;
        };
        let valid = now_month < term.until_month
            && w.polities.get(&vassal_id).is_some_and(|p| !p.defeated)
            && w.polities.get(&term.overlord).is_some_and(|p| !p.defeated)
            && !super::military::polities_at_war(w, &vassal_id, &term.overlord);
        if !valid {
            w.ledger.vassals.remove(&vassal_id);
            continue;
        }
        let tax_rev = w.polities[&vassal_id].last_monthly_tax_revenue;
        let due = tax_rev.mul_bp_floor(i64::from(term.tribute_bp));
        let avail = w.ledger.balance(&AccountId::Polity(vassal_id.clone()));
        let paid = due.min(avail).max(Milli::ZERO);
        if paid > Milli::ZERO {
            w.ledger.transfer(
                AccountId::Polity(vassal_id.clone()),
                AccountId::Polity(term.overlord.clone()),
                paid,
                format!("附庸国月度贡赋 ({vassal_id} -> {})", term.overlord),
                None,
            )?;
            if let Some(vp) = w.polities.get_mut(&vassal_id) {
                vp.last_monthly_expense += paid;
            }
            if let Some(op) = w.polities.get_mut(&term.overlord) {
                op.last_monthly_tax_revenue += paid;
            }
        }
    }

    Ok(notes)
}

trait StarbaseDamageExt {
    fn mul_div_floor_75(self) -> Self;
}
impl StarbaseDamageExt for i64 {
    fn mul_div_floor_75(self) -> Self {
        (self.max(0) * 75) / 100
    }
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

    #[test]
    fn casualties_feed_planet_fatigue_and_war_support_drag() {
        let mut w = world();
        let a = w.player_polity_id.clone();
        let b = w.polities.keys().find(|id| **id != a).unwrap().clone();
        let pid = w.polities[&a].capital_planet_id.clone();
        super::super::military::set_diplomacy(&mut w, &a, &b, "declare_war").unwrap();
        let base_sup = support_bp(&w, &a);
        record_casualties(&mut w, &a, &pid, 120_000);
        w.clock.day += 1;
        advance_support(&mut w);
        let after_sup = support_bp(&w, &a);
        assert!(after_sup < base_sup, "casualties must drag war support down: {base_sup} -> {after_sup}");
        settle(&mut w).unwrap();
        let p = &report(&w, &a).state.planets[&pid];
        assert_eq!(p.last_monthly_casualties, 120_000);
        assert_eq!(p.cumulative_casualties, 120_000);
        assert!(p.fatigue_bp > 0, "casualties must add planet fatigue");
        assert!(p.top_drivers.iter().any(|(k, _)| k.contains("伤亡")));
    }

    #[test]
    fn real_purchasing_power_avoids_double_counting_and_reacts_to_inflation() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        // Month 1 baseline at peace (10% payroll tax <= 15% ref -> 0 pp loss).
        schedule(&mut w, &id, "peace", None, Milli::ZERO, false).unwrap();
        settle(&mut w).unwrap();
        let p0 = report(&w, &id).state.planets[&pid].clone();
        assert_eq!(p0.purchasing_power_loss_bp, 0);

        // Double consumer basket prices (food + energy + consumer_goods) while keeping tax unchanged:
        // real purchasing power drops by ~50% (5000 bp) without changing tax!
        if let Some(dom) = w.markets.domestic.get_mut(&id) {
            for k in ["food", "energy", "consumer_goods"] {
                if let Some(pr) = dom.prices.get_mut(k) {
                    *pr = Milli(pr.raw() * 2);
                }
            }
        }
        settle(&mut w).unwrap();
        let p1 = report(&w, &id).state.planets[&pid].clone();
        assert!(
            p1.purchasing_power_loss_bp >= 4_500 && p1.purchasing_power_loss_bp <= 5_500,
            "doubled prices should yield ~50% real purchasing power loss, got {}",
            p1.purchasing_power_loss_bp
        );
        assert!(p1.fatigue_bp > 0);
    }

    #[test]
    fn population_age_lag_delays_workforce_impact_and_roundtrips() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        w.rules_cfg.policy_birth_workforce_lag_months = 4;
        // Inject heavy fatigue (8000 bp) so births drop sharply immediately.
        w.ledger
            .mobilization
            .entry(id.clone())
            .or_default()
            .policy
            .planets
            .entry(pid.clone())
            .or_default()
            .fatigue_bp = 8_000;
        let pop = w.galaxy.planets[&pid].population;
        let baseline = ((pop * 4) / 1_000).max(2);

        // Months 1..=4: actual births drop immediately, while maturing workforce STILL uses pre-war baseline!
        for _ in 0..4 {
            let (births, maturing) = advance_planet_demographics(&mut w, &id, &pid, pop);
            assert!(births < baseline, "births should drop under fatigue");
            assert_eq!(maturing, baseline, "workforce must not drop before age lag");
        }
        // Save/load roundtrip preserves youth_cohorts!
        let saved = serde_json::to_string(&w.ledger.mobilization[&id].policy).unwrap();
        w.ledger.mobilization.get_mut(&id).unwrap().policy = serde_json::from_str(&saved).unwrap();

        // Month 5 (after lag=4): wartime low-birth cohort reaches workforce age!
        let (births5, maturing5) = advance_planet_demographics(&mut w, &id, &pid, pop);
        assert!(births5 < baseline);
        assert!(
            maturing5 < baseline,
            "after lag=4 months, reduced birth cohort must hit workforce: maturing={maturing5} vs baseline={baseline}"
        );
    }

    #[test]
    fn unrest_requires_warning_before_escalating_strike_sabotage_rebellion_with_cooldown() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        let mut rates = Plan::default().rates;
        rates[1] = 10_000;
        w.rules_cfg.policy_unrest_cooldown_months = 2;
        schedule(&mut w, &id, "war", Some(rates), Milli::ZERO, false).unwrap();

        let mut saw_warning_before_strike = false;
        let mut stages_seen = Vec::new();
        for m in 1..=40u64 {
            w.clock.day = m * DAYS_PER_MONTH_V2;
            // Keep support low so risk is high and escalation progresses deterministically.
            w.ledger
                .mobilization
                .entry(id.clone())
                .or_default()
                .policy
                .sentiment
                .current = Some(0);
            settle(&mut w).unwrap();
            let p = report(&w, &id).state.planets[&pid].clone();
            stages_seen.push((m, p.stage, p.unrest, p.cooldown));
            if p.stage == UnrestStage::Warning {
                assert!(!p.unrest, "warning month must not trigger immediate strike/rebellion");
                assert_eq!(p.strike_count, 0);
                saw_warning_before_strike = true;
            }
            if p.stage >= UnrestStage::Strike {
                assert!(saw_warning_before_strike, "cannot reach Strike without prior Warning");
            }
            if p.unrest {
                assert!(p.cooldown >= 2, "incident must arm cooldown");
            }
        }
        let final_p = &report(&w, &id).state.planets[&pid];
        assert!(saw_warning_before_strike, "must enter Warning state first");
        assert!(final_p.strike_count >= 1, "must escalate to Strike: {stages_seen:?}");
        assert!(final_p.sabotage_count >= 1, "must escalate to Sabotage: {stages_seen:?}");
        assert!(final_p.rebellion_count >= 1, "must escalate to Rebellion: {stages_seen:?}");
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn policy_preview_computes_pure_rust_projections() {
        let w = world();
        let id = w.player_polity_id.clone();
        let r = report(&w, &id);
        assert_eq!(r.previews.len(), 3);
        assert_eq!(r.previews[0].mode, "peace");
        assert_eq!(r.previews[1].mode, "mobilization");
        assert_eq!(r.previews[2].mode, "war");
        // War preset cuts raw/alloy/parts tariffs to 0 -> negative ship_cost_delta_bp vs peace!
        assert!(
            r.previews[2].ship_cost_delta_bp < r.previews[0].ship_cost_delta_bp,
            "war tariffs should lower ship material cost delta vs peace: {:?}",
            r.previews
        );
        // War preset raises payroll tax from 10% to 20% -> higher fatigue delta than peace!
        assert!(
            r.previews[2].projected_max_fatigue_delta_bp
                >= r.previews[0].projected_max_fatigue_delta_bp
        );
    }

    #[test]
    fn multi_front_wars_cannot_farm_war_support_from_one_battlefield() {
        let mut w1 = super::super::engine::new_world_v2(
            "mf1".into(),
            &GalaxySpec {
                map_seed: "multifront".into(),
                system_count: 36,
                empire_count: 3,
                use_static_test_map: false,
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let mut w2 = w1.clone();

        let a = w1.player_polity_id.clone();
        let others: Vec<String> = w1.polities.keys().filter(|id| **id != a).cloned().collect();
        let b = others[0].clone();
        let c = others[1].clone();
        let home = w1.polities[&a].capital_system_id.clone();

        // Single-front war: b declares war on a, occupies capital.
        super::super::military::set_diplomacy(&mut w1, &b, &a, "declare_war").unwrap();
        w1.galaxy.systems.get_mut(&home).unwrap().occupied_by = Some(b.clone());
        advance_support(&mut w1);

        // Two-front war: BOTH b and c declare war on a; b occupies capital AND c's fleet sits in capital!
        super::super::military::set_diplomacy(&mut w2, &b, &a, "declare_war").unwrap();
        super::super::military::set_diplomacy(&mut w2, &c, &a, "declare_war").unwrap();
        w2.galaxy.systems.get_mut(&home).unwrap().occupied_by = Some(b.clone());
        if let Some(flt) = w2.polities.get_mut(&c).unwrap().fleets.values_mut().next() {
            flt.system_id = home.clone();
        }
        advance_support(&mut w2);

        // Target and actual support MUST be identical — zero multi-front stacking!
        assert_eq!(support_bp(&w1, &a), support_bp(&w2, &a));
        assert_eq!(
            report(&w1, &a).state.sentiment.target_bp,
            report(&w2, &a).state.sentiment.target_bp
        );

        // Repeatedly toggling enemy occupation & hostile fleet in/out of the same battlefield
        // across 6 days cannot re-trigger surprise shocks or exceed the daily clamp!
        let peak = support_bp(&w2, &a);
        let c_cap = w2.polities[&c].capital_system_id.clone();
        for d in 1..=6u64 {
            w2.clock.day = d;
            let clear = d % 2 == 1;
            w2.galaxy.systems.get_mut(&home).unwrap().occupied_by =
                if clear { None } else { Some(b.clone()) };
            if let Some(flt) = w2.polities.get_mut(&c).unwrap().fleets.values_mut().next() {
                flt.system_id = if clear { c_cap.clone() } else { home.clone() };
            }
            advance_support(&mut w2);
        }
        // 3 clear days (-10 each = -30) + 3 re-entry days (+15 each = +45) = net +15 (strictly no shock replay!)
        assert_eq!(
            support_bp(&w2, &a),
            peak + 15,
            "oscillating one battlefield across two fronts must not farm war support"
        );
    }

    #[test]
    fn peacetime_shortages_do_not_lock_in_war_fatigue_after_policy_schedule_and_post_war_recovers() {
        let mut w = world();
        let a = w.player_polity_id.clone();
        let b = w.polities.keys().find(|id| **id != a).unwrap().clone();
        let pid = w.polities[&a].capital_planet_id.clone();

        // Simulate a specialized planet that imports food/energy/consumer_goods domestically (3 shortage tags).
        w.galaxy.planets.get_mut(&pid).unwrap().dev.economy.shortage_tags = vec![
            "缺粮".into(),
            "缺电".into(),
            "缺消费品".into(),
        ];

        // Schedule a peace policy with security > 0 (sets applied_month > 0).
        schedule(&mut w, &a, "peace", None, Milli::from_int(25), false).unwrap();
        for m in 1..=12u64 {
            w.clock.day = m * DAYS_PER_MONTH_V2;
            settle(&mut w).unwrap();
        }
        let p_peace = report(&w, &a).state.planets[&pid].clone();
        assert_eq!(
            p_peace.fatigue_bp, 0,
            "routine peacetime specialization shortages under peace policy must not accumulate war fatigue"
        );
        assert_eq!(p_peace.stage, UnrestStage::Calm);

        // Now enter real war + total mobilization ("war" policy) + casualties -> fatigue climbs sharply!
        super::super::military::set_diplomacy(&mut w, &a, &b, "declare_war").unwrap();
        let mut war_rates = presets()[2].rates;
        war_rates[1] = 3_500;
        schedule(&mut w, &a, "war", Some(war_rates), Milli::from_int(25), false).unwrap();
        for m in 13..=22u64 {
            w.clock.day = m * DAYS_PER_MONTH_V2;
            record_casualties(&mut w, &a, &pid, 350);
            settle(&mut w).unwrap();
        }
        let peak_fatigue = report(&w, &a).state.planets[&pid].fatigue_bp;
        assert!(
            peak_fatigue >= 8_500,
            "active war + mobilization + casualties must build heavy war fatigue, got {peak_fatigue}"
        );

        // Sign peace and return to "peace" policy while keeping all 3 local trade shortage_tags intact!
        super::super::military::set_diplomacy(&mut w, &a, &b, "offer_peace").unwrap();
        schedule(&mut w, &a, "peace", None, Milli::from_int(25), false).unwrap();
        // Force peak 10_000 right after peace to verify 12-month post-war recovery from max saturation.
        w.ledger
            .mobilization
            .get_mut(&a)
            .unwrap()
            .policy
            .planets
            .get_mut(&pid)
            .unwrap()
            .fatigue_bp = 10_000;
        for m in 23..=34u64 {
            w.clock.day = m * DAYS_PER_MONTH_V2;
            settle(&mut w).unwrap();
        }
        let recovered = report(&w, &a).state.planets[&pid].fatigue_bp;
        assert!(
            recovered < 3_500,
            "12 months of post-war peace must decay 10,000 war fatigue below 3,500 even with 3 local shortage tags, got {recovered}"
        );
        w.ledger.verify_invariants().unwrap();
    }
}
