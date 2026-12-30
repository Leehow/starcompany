//! Economic policy is scheduled independently from diplomacy. A pre-policy
//! save keeps its legacy tax schedule until its lord adopts a bundle.
use super::types::*;
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const PAR_POLICY_SETTLE_THRESHOLD: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub mode: String,
    pub rates: [u16; 8],
    pub security: Milli,
    pub defense_credit: bool,
}
impl Default for Plan {
    fn default() -> Self {
        plan_default_from_data(sc_v2_data::types::CompiledV2Data::official_base_static())
    }
}

struct PolicyDataCache {
    default_plan: Plan,
    presets: [Plan; 3],
    rate_caps: BTreeMap<String, u16>,
    distressed_firm_months: u32,
    min_firm_health_bp: i128,
    mobilized_payroll_cutoff_bp: i64,
}

impl PolicyDataCache {
    fn from_data(data: &sc_v2_data::types::CompiledV2Data) -> Self {
        let policy_root = data
            .merged_json_root
            .get("governance")
            .and_then(|v| v.get("court_dynasty_policy"))
            .and_then(|v| v.get("policy"));
        let presets_arr = policy_root
            .and_then(|v| v.get("presets"))
            .and_then(|v| v.as_array());

        let default_plan = presets_arr
            .and_then(|arr| arr.first())
            .and_then(parse_plan_preset_json)
            .unwrap_or_else(|| Plan {
                mode: "peace".into(),
                rates: [1500, 1000, 500, 1000, 1500, 2000, 2500, 3000],
                security: Milli::ZERO,
                defense_credit: false,
            });

        let presets = presets_arr
            .filter(|arr| arr.len() >= 3)
            .and_then(|arr| {
                Some([
                    parse_plan_preset_json(&arr[0])?,
                    parse_plan_preset_json(&arr[1])?,
                    parse_plan_preset_json(&arr[2])?,
                ])
            })
            .unwrap_or_else(|| {
                [
                    Plan {
                        mode: "peace".into(),
                        rates: [1500, 1000, 500, 1000, 1500, 2000, 2500, 3000],
                        security: Milli::ZERO,
                        defense_credit: false,
                    },
                    Plan {
                        mode: "mobilization".into(),
                        rates: [2000, 1500, 200, 500, 2000, 1000, 1500, 1500],
                        security: Milli::ZERO,
                        defense_credit: false,
                    },
                    Plan {
                        mode: "war".into(),
                        rates: [2500, 2000, 0, 0, 2500, 0, 1000, 500],
                        security: Milli::ZERO,
                        defense_credit: false,
                    },
                ]
            });

        let mut rate_caps = BTreeMap::new();
        if let Some(map) = policy_root
            .and_then(|v| v.get("rate_caps"))
            .and_then(|v| v.as_object())
        {
            for (k, v) in map {
                if let Some(x) = v.as_u64() {
                    rate_caps.insert(k.clone(), x.min(10_000) as u16);
                }
            }
        }

        let fatigue = policy_root.and_then(|v| v.get("fatigue_and_pp"));
        let distressed_firm_months = fatigue
            .and_then(|v| v.get("distressed_firm_months"))
            .and_then(|v| v.as_u64())
            .unwrap_or(2) as u32;
        let min_firm_health_bp = fatigue
            .and_then(|v| v.get("min_firm_health_bp"))
            .and_then(|v| v.as_i64())
            .unwrap_or(2_000) as i128;
        let mobilized_payroll_cutoff_bp = fatigue
            .and_then(|v| v.get("mobilized_payroll_cutoff_bp"))
            .and_then(|v| v.as_i64())
            .unwrap_or(1_500);

        Self {
            default_plan,
            presets,
            rate_caps,
            distressed_firm_months,
            min_firm_health_bp,
            mobilized_payroll_cutoff_bp,
        }
    }
}

thread_local! {
    static POLICY_DATA_CACHE: std::cell::RefCell<Option<(String, PolicyDataCache)>> =
        const { std::cell::RefCell::new(None) };
}

#[inline]
fn with_policy_data_cache<R>(
    data: &sc_v2_data::types::CompiledV2Data,
    f: impl FnOnce(&PolicyDataCache) -> R,
) -> R {
    POLICY_DATA_CACHE.with(|cell| {
        {
            let borrow = cell.borrow();
            if let Some((ref hash, ref cached)) = *borrow {
                if hash == &data.bundle_hash {
                    return f(cached);
                }
            }
        }
        let built = PolicyDataCache::from_data(data);
        let out = f(&built);
        cell.replace(Some((data.bundle_hash.clone(), built)));
        out
    })
}

pub fn plan_default_from_data(data: &sc_v2_data::types::CompiledV2Data) -> Plan {
    with_policy_data_cache(data, |c| c.default_plan.clone())
}

fn parse_plan_preset_json(val: &serde_json::Value) -> Option<Plan> {
    let mode = val.get("mode")?.as_str()?.to_string();
    let arr = val.get("rates")?.as_array()?;
    if arr.len() != 8 {
        return None;
    }
    let mut rates = [0u16; 8];
    for (i, item) in arr.iter().enumerate() {
        rates[i] = item.as_u64()?.min(10_000) as u16;
    }
    Some(Plan {
        mode,
        rates,
        security: Milli::ZERO,
        defense_credit: false,
    })
}

pub fn presets_with_data(data: &sc_v2_data::types::CompiledV2Data) -> [Plan; 3] {
    with_policy_data_cache(data, |c| c.presets.clone())
}

pub fn presets() -> [Plan; 3] {
    presets_with_data(sc_v2_data::types::CompiledV2Data::official_base_static())
}

fn policy_rate_cap_u16(w: &WorldV2, key: &str, fallback: u16) -> u16 {
    with_policy_data_cache(w.data(), |c| {
        c.rate_caps.get(key).copied().unwrap_or(fallback)
    })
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
    /// Smooth monthly entry rate (`ppm`) recorded alongside each queued birth cohort for jitter-free display.
    pub youth_cohort_rates_ppm: Vec<i32>,
    pub last_births: i64,
    pub baseline_births: i64,
    pub last_maturing_workforce: i64,
    pub birth_trend_bp: i64,
    pub cumulative_birth_deficit: i64,
    /// Exact integer remainder (`0..1_000_000`) for smooth sub-pop monthly cohort entry accumulation.
    pub birth_rem_ppm_pop: i64,
    /// Exact integer remainder (`0..1_000_000`) for smooth sub-pop monthly retirement & excess exit accumulation.
    pub exit_rem_ppm_pop: i64,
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

pub type PolicyState = State;

pub fn policy_state_from_data(data: &sc_v2_data::types::CompiledV2Data) -> State {
    State {
        active: plan_default_from_data(data),
        ..Default::default()
    }
}

/// Zero-Lua active or pending policy plan lookup safe for ordinary-day tactical AI (`DailyLuaCalls == 0`).
pub fn active_or_pending_plan(w: &WorldV2, id: &str) -> Plan {
    if let Some(b) = w.ledger.mobilization.get(id) {
        b.policy
            .pending
            .clone()
            .unwrap_or_else(|| b.policy.active.clone())
    } else {
        plan_default_from_data(w.data())
    }
}

/// Zero-Lua borrowed lookup for a polity's economic policy state (`None` before first policy mutation).
pub fn state_ref<'a>(w: &'a WorldV2, id: &str) -> Option<&'a State> {
    w.ledger.mobilization.get(id).map(|b| &b.policy)
}

/// Zero-Lua maximum planetary war fatigue (bp) across a polity's tracked planets (`0` if none).
pub fn max_planet_fatigue_bp(w: &WorldV2, id: &str) -> i64 {
    state_ref(w, id)
        .and_then(|s| s.planets.values().map(|p| p.fatigue_bp).max())
        .unwrap_or(0)
}

fn ensure_mob_book<'a>(w: &'a mut WorldV2, id: &str) -> &'a mut super::mobilization::Book {
    if !w.ledger.mobilization.contains_key(id) {
        let init = super::mobilization::book_from_data(w.data());
        w.ledger.mobilization.insert(id.to_string(), init);
    }
    w.ledger.mobilization.get_mut(id).unwrap()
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
        .unwrap_or_else(|| policy_state_from_data(w.data()));
    let all_presets = presets_with_data(w.data());
    let custom = all_presets
        .iter()
        .all(|p| p.mode != state.active.mode || p.rates != state.active.rates);
    let (defense_limit, defense_credit_reason) = super::banking::defense_credit_status(w, id);
    let (defense_credit_drawn, defense_credit_draws) = super::banking::defense_credit_stats(w, id);
    let mut batch_plans: Vec<Plan> = all_presets.to_vec();
    if let Some(pl) = state.pending.as_ref() {
        batch_plans.push(pl.clone());
    }
    let mut batch_previews = preview_plans_batch(w, id, &batch_plans);
    let pending_preview = if state.pending.is_some() {
        batch_previews.pop()
    } else {
        None
    };
    let previews = [
        batch_previews.remove(0),
        batch_previews.remove(0),
        batch_previews.remove(0),
    ];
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
    let mut plan = presets_with_data(w.data())
        .into_iter()
        .find(|p| p.mode == mode)
        .ok_or_else(err)?;
    if let Some(r) = rates {
        plan.rates = r;
    }
    let corp_max = policy_rate_cap_u16(w, "corp_tax_max_bp", 4_500);
    let payroll_max = policy_rate_cap_u16(w, "payroll_tax_max_bp", 10_000);
    let tariff_max = policy_rate_cap_u16(w, "tariff_max_bp", 5_000);
    if !w.polities.contains_key(id)
        || plan.rates[0] > corp_max
        || plan.rates[1] > payroll_max
        || plan.rates[2..].iter().any(|v| *v > tariff_max)
        || security < Milli::ZERO
    {
        return Err(err());
    }
    plan.security = security;
    plan.defense_credit = defense_credit;
    let emergency_home_defense = defense_credit && homeland_threatened(w, id);
    let policy = &mut ensure_mob_book(w, id).policy;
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
    let day = w.clock.day;
    ensure_mob_book(w, defender)
        .policy
        .sentiment
        .incoming
        .insert(attacker.into(), day);
}

/// Apply an immediate war-support shock (e.g., defender switching war goal during counter-offensive).
pub(super) fn apply_war_goal_shock(w: &mut WorldV2, id: &str, shock_bp: i64) {
    if shock_bp <= 0 {
        return;
    }
    let old = support_bp(w, id);
    let next = (old - shock_bp).clamp(0, 10_000);
    let s = &mut ensure_mob_book(w, id).policy.sentiment;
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
    let hit_cap = w
        .luts()
        .rule_i64("/policy_daily/casualty_single_hit_cap_bp", 1_500)
        .max(1);
    let min_crew_floor = w
        .luts()
        .rule_i64("/policy_daily/casualty_min_crew_for_floor", 20);
    let drag_cap = w
        .luts()
        .rule_i64("/policy_daily/casualty_drag_cap_bp", 3_500)
        .max(1);
    let drag_weight = w.rules_cfg.war_support_casualty_drag_bp.max(0);
    let drag_add = ((crew_lost as i128 * drag_weight as i128 * 100)
        / (total_polity_persons as i128 * 10_000))
        .clamp(0, hit_cap as i128) as i64;
    // Ensure even small real crew losses register at least 1 bp per 50 crew lost when weight > 0.
    let drag_add = if drag_weight > 0 && drag_add == 0 && crew_lost >= min_crew_floor {
        ((crew_lost * drag_weight) / (total_polity_persons.max(1) * 10)).max(1)
    } else {
        drag_add
    };

    let policy = &mut ensure_mob_book(w, polity_id).policy;
    let p = policy.planets.entry(planet_id.into()).or_default();
    p.monthly_casualties = p.monthly_casualties.saturating_add(crew_lost);
    p.cumulative_casualties = p.cumulative_casualties.saturating_add(crew_lost);

    policy.sentiment.recent_casualty_drag_bp = (policy.sentiment.recent_casualty_drag_bp + drag_add)
        .clamp(0, drag_cap);
}

/// True iff any owned star system of `id` is currently occupied, blockaded, under battle,
/// or entered by active hostile warships of a polity at war with `id`.
pub fn homeland_threatened(w: &WorldV2, id: &str) -> bool {
    let Some(p) = w.polities.get(id) else {
        return false;
    };
    let mut has_owned_sys = false;
    for sys in w.galaxy.systems.values() {
        if sys.owner_polity.as_deref() != Some(id) {
            continue;
        }
        has_owned_sys = true;
        if sys.occupied_by.as_deref().is_some_and(|occ| occ != id) || sys.blockaded_days > 0 {
            return true;
        }
    }
    if !has_owned_sys {
        return false;
    }
    for b in &w.battles {
        if (b.attacker_polity == id || b.defender_polity == id)
            && w.galaxy
                .systems
                .get(&b.system_id)
                .is_some_and(|s| s.owner_polity.as_deref() == Some(id))
        {
            return true;
        }
    }
    for (enemy, rel) in &p.diplomacy {
        if !matches!(rel, DiplomaticState::War { .. }) {
            continue;
        }
        let Some(e) = w.polities.get(enemy) else {
            continue;
        };
        for f in e.fleets.values() {
            if w.galaxy
                .systems
                .get(&f.system_id)
                .is_some_and(|s| s.owner_polity.as_deref() == Some(id))
                && f.ship_ids.iter().any(|ship| {
                    w.assets.ships.get(ship).is_some_and(|h| {
                        h.hp_milli > 0 && super::military::is_warship(h.specs.hull_class)
                    })
                })
            {
                return true;
            }
        }
    }
    false
}

fn base(w: &WorldV2, id: &str) -> i64 {
    let div = w
        .luts()
        .rule_i64("/policy_daily/base_stability_div", 4)
        .max(1);
    w.polities
        .get(id)
        .and_then(|p| w.galaxy.planets.get(&p.capital_planet_id))
        .map_or(0, |p| p.stability_bp.clamp(0, 10000) as i64 / div)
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
    let floor_bp = w.luts().rule_i64("/policy_daily/mandate_floor_bp", 3_000);
    let span_bp = w
        .luts()
        .rule_i64("/policy_daily/mandate_span_bp", 7_000)
        .max(1);
    ((support_bp(w, id) - floor_bp).max(0) * 10000) / span_bp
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
    if w.ledger.wars.is_empty() {
        return;
    }
    let day = w.clock.day;
    let mut inactive_keys: Vec<String> = Vec::new();
    let mut active_updates: Vec<(String, bool, bool)> = Vec::new();
    {
        let mut active_wars: Vec<(&str, &str, &str)> = Vec::new();
        let mut involved: BTreeSet<&str> = BTreeSet::new();
        for (key, war) in &w.ledger.wars {
            let active = w
                .polities
                .get(&war.initiator)
                .and_then(|p| p.diplomacy.get(&war.defender))
                .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
            if !active {
                inactive_keys.push(key.clone());
            } else {
                involved.insert(war.initiator.as_str());
                involved.insert(war.defender.as_str());
                active_wars.push((key.as_str(), war.initiator.as_str(), war.defender.as_str()));
            }
        }
        if !active_wars.is_empty() {
            let mut non_house_warship_sys: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
            for &pid in &involved {
                if let Some(pol) = w.polities.get(pid) {
                    let mut sys_set: BTreeSet<&str> = BTreeSet::new();
                    for f in pol.fleets.values() {
                        if f.owner_house.is_some() || sys_set.contains(f.system_id.as_str()) {
                            continue;
                        }
                        if f.ship_ids.iter().any(|ship| {
                            w.assets.ships.get(ship).is_some_and(|h| {
                                h.hp_milli > 0 && super::military::is_warship(h.specs.hull_class)
                            })
                        }) {
                            sys_set.insert(f.system_id.as_str());
                        }
                    }
                    if !sys_set.is_empty() {
                        non_house_warship_sys.insert(pid, sys_set);
                    }
                }
            }
            let mut owned_sys: BTreeMap<&str, Vec<(&str, Option<&str>)>> = BTreeMap::new();
            for sys in w.galaxy.systems.values() {
                if let Some(owner) = sys.owner_polity.as_deref() {
                    if involved.contains(owner) {
                        owned_sys
                            .entry(owner)
                            .or_default()
                            .push((sys.id.as_str(), sys.occupied_by.as_deref()));
                    }
                }
            }
            for (key, initiator, defender) in active_wars {
                let init_ships = non_house_warship_sys.get(initiator);
                let def_ships = non_house_warship_sys.get(defender);
                let safe = !owned_sys.get(defender).is_some_and(|syss| {
                    syss.iter().any(|&(sid, occ)| {
                        occ == Some(initiator) || init_ships.is_some_and(|set| set.contains(sid))
                    })
                });
                let in_enemy = owned_sys.get(initiator).is_some_and(|syss| {
                    syss.iter().any(|&(sid, occ)| {
                        occ == Some(defender) || def_ships.is_some_and(|set| set.contains(sid))
                    })
                });
                active_updates.push((key.to_string(), safe, in_enemy));
            }
        }
    }
    for key in inactive_keys {
        w.ledger.wars.remove(&key);
    }
    for (key, safe, in_enemy) in active_updates {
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

    let mut updates: Vec<(String, Sentiment)> = Vec::new();
    {
        let luts = w.luts();
        let base_div = luts.rule_i64("/policy_daily/base_stability_div", 4).max(1);
        let surprise_window = luts
            .rule_i64("/policy_daily/surprise_window_days", 7)
            .max(1) as u64;
        let max_shortage_tags = luts
            .rule_i64("/policy_daily/max_shortage_tags", 3)
            .max(0) as usize;
        let offensive_after_days = luts
            .rule_i64("/policy_daily/offensive_after_days", 180)
            .max(0) as u64;
        let offensive_weariness_cfg = luts.rule_i64("/policy_daily/offensive_weariness_bp", 400);
        let homeland_rally_cfg = luts.rule_i64("/policy_daily/homeland_rally_bp", 1_500);
        let shortage_drag_wt =
            luts.rule_i64("/policy_daily/shortage_drag_weight_bp", 350) as i128;
        let exposure_wt = luts.rule_i64("/policy_daily/exposure_weight_bp", 5_500) as i128;
        let cap_danger_bonus = luts.rule_i64("/policy_daily/capital_danger_bonus_bp", 3_000);
        let casualty_drag_cap = luts.rule_i64("/policy_daily/casualty_drag_cap_bp", 3_500);
        let shock_cd_days = luts
            .rule_i64("/policy_daily/shock_cooldown_days", 360)
            .max(1) as u64;
        let shock_boost = luts.rule_i64("/policy_daily/shock_boost_bp", 3_500);
        let drag_decay_war = luts.rule_i64("/policy_daily/drag_decay_war_bp", 4);
        let drag_decay_peace = luts.rule_i64("/policy_daily/drag_decay_peace_bp", 10);

        let mut eligible: Vec<(&str, &PolityState, bool)> = Vec::new();
        let mut war_polities: BTreeSet<&str> = BTreeSet::new();
        let mut war_enemies: BTreeSet<&str> = BTreeSet::new();

        for (id, p) in &w.polities {
            if crate::v2::wild_factions::is_non_civilized_polity(id) || p.defeated {
                continue;
            }
            if w.ledger
                .mobilization
                .get(id)
                .and_then(|b| b.policy.sentiment.last_day)
                == Some(day)
            {
                continue;
            }
            let mut any_war = false;
            for (enemy, rel) in &p.diplomacy {
                if matches!(rel, DiplomaticState::War { .. }) {
                    any_war = true;
                    war_enemies.insert(enemy.as_str());
                }
            }
            if any_war {
                war_polities.insert(id.as_str());
            }
            eligible.push((id.as_str(), p, any_war));
        }

        if eligible.is_empty() {
            return;
        }

        let mut owned_systems_by_polity: BTreeMap<&str, Vec<&SystemNode>> = BTreeMap::new();
        let mut planets_by_polity: BTreeMap<&str, Vec<&PlanetNode>> = BTreeMap::new();
        let mut enemy_warship_systems: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

        if !war_polities.is_empty() {
            for sys in w.galaxy.systems.values() {
                if let Some(owner) = sys.owner_polity.as_deref() {
                    if war_polities.contains(owner) {
                        owned_systems_by_polity.entry(owner).or_default().push(sys);
                    }
                }
            }
            for pl in w.galaxy.planets.values() {
                if let Some(owner) = pl.owner_polity.as_deref() {
                    if war_polities.contains(owner)
                        && matches!(
                            pl.stage,
                            ColonizationStage::Operational | ColonizationStage::Colony { .. }
                        )
                        && pl.population > 0
                    {
                        planets_by_polity.entry(owner).or_default().push(pl);
                    }
                }
            }
            for &enemy in &war_enemies {
                if let Some(e) = w.polities.get(enemy) {
                    let mut sys_set: BTreeSet<&str> = BTreeSet::new();
                    for f in e.fleets.values() {
                        if sys_set.contains(f.system_id.as_str()) {
                            continue;
                        }
                        if f.ship_ids.iter().any(|ship| {
                            w.assets.ships.get(ship).is_some_and(|h| {
                                h.hp_milli > 0 && super::military::is_warship(h.specs.hull_class)
                            })
                        }) {
                            sys_set.insert(f.system_id.as_str());
                        }
                    }
                    if !sys_set.is_empty() {
                        enemy_warship_systems.insert(enemy, sys_set);
                    }
                }
            }
        }

        let labor_units_per_pop =
            (crate::v2::types::PERSONS_PER_POP / crate::v2::types::LABOR_PERSONS_PER_UNIT).max(1);
        let has_wars = !w.ledger.wars.is_empty();
        updates.reserve(eligible.len());

        for (id, p, any_war) in eligible {
            let mut s = w
                .ledger
                .mobilization
                .get(id)
                .map(|b| b.policy.sentiment.clone())
                .unwrap_or_default();
            if !s.incoming.is_empty() {
                if any_war {
                    s.incoming.retain(|who, _| {
                        matches!(p.diplomacy.get(who), Some(DiplomaticState::War { .. }))
                    });
                } else {
                    s.incoming.clear();
                }
            }

            let mut danger: BTreeSet<&str> = BTreeSet::new();
            let mut shock = false;
            let mut total = 0i128;
            let mut exposed = 0i128;
            let mut shortage = 0i128;
            let mut capital = false;

            if any_war {
                if let Some(syss) = owned_systems_by_polity.get(id) {
                    for (enemy, rel) in &p.diplomacy {
                        if !matches!(rel, DiplomaticState::War { .. }) {
                            continue;
                        }
                        let surprise = s
                            .incoming
                            .get(enemy)
                            .is_some_and(|start| day.saturating_sub(*start) < surprise_window);
                        let enemy_fleets = enemy_warship_systems.get(enemy.as_str());
                        for &sys in syss {
                            let occupied = sys.occupied_by.as_ref() == Some(enemy);
                            let fleet =
                                enemy_fleets.is_some_and(|set| set.contains(sys.id.as_str()));
                            let in_battle = !occupied
                                && !fleet
                                && w.battles.iter().any(|b| {
                                    b.system_id == sys.id
                                        && ((b.attacker_polity == id
                                            && &b.defender_polity == enemy)
                                            || (&b.attacker_polity == enemy
                                                && b.defender_polity == id))
                                });
                            if occupied || fleet || in_battle {
                                danger.insert(sys.id.as_str());
                                if surprise && sys.id == p.capital_system_id {
                                    shock = true;
                                }
                            }
                        }
                    }
                }
                if let Some(pls) = planets_by_polity.get(id) {
                    for &pl in pls {
                        let weight = i128::from(pl.population.max(0))
                            + pl.dev
                                .firms
                                .values()
                                .map(|f| {
                                    i128::from(f.labor_employed.max(0))
                                        / i128::from(labor_units_per_pop)
                                })
                                .sum::<i128>();
                        total += weight;
                        if danger.contains(pl.system_id.as_str()) {
                            exposed += weight;
                        }
                        shortage += weight
                            * pl.dev.economy.shortage_tags.len().min(max_shortage_tags) as i128;
                    }
                }
                capital = danger.contains(p.capital_system_id.as_str());
            }

            // Pursuing an offensive Annex/Vassalize goal while homeland is already safe applies a
            // modest weariness drag so counter-offensive wars of conquest visibly test public backing.
            let offensive_goal_active = danger.is_empty()
                && has_wars
                && w.ledger.wars.values().any(|war| {
                    (war.defender == id
                        && matches!(war.defender_goal, WarGoal::Annex | WarGoal::Vassalize))
                        || (war.initiator == id
                            && war.start_day + offensive_after_days <= day
                            && matches!(war.initiator_goal, WarGoal::Annex | WarGoal::Vassalize))
                });
            s.offensive_weariness_bp = if offensive_goal_active {
                offensive_weariness_cfg
            } else {
                0
            };

            // Populated homeland invasion rallies public defense backing (while empty unpopulated border
            // rocks keep `exposed == 0` and pay zero support); local trade specialization tags only erode
            // support during foreign wars when the homeland itself is safe.
            let homeland_rally_bp = if exposed > 0 { homeland_rally_cfg } else { 0 };
            let shortage_drag_bp = if any_war && danger.is_empty() {
                (shortage * shortage_drag_wt / total.max(1)) as i64
            } else {
                0
            };

            let base_bp = w
                .galaxy
                .planets
                .get(&p.capital_planet_id)
                .map_or(0, |pl| pl.stability_bp.clamp(0, 10000) as i64 / base_div);
            let raw_casualty_drag = s.recent_casualty_drag_bp.clamp(0, casualty_drag_cap);
            let (soc_rally_bonus, eff_casualty_drag, eff_offensive_weariness, satire_drag) =
                if exposed == 0 && raw_casualty_drag == 0 && s.offensive_weariness_bp == 0 {
                    // O(1) peacetime fast path: zero planet scans (100% bit-exact!)
                    let sat = w
                        .society
                        .polities
                        .get(id)
                        .map_or(0, |ps| i64::from(ps.wings.last_satire_spark_bp));
                    (0, 0, 0, (sat / 4).clamp(0, 1_200))
                } else {
                    let mut soc_fx =
                        crate::v2::society::effects::polity_structural_effects(w, id);
                    soc_fx.hooks = if let Some(pls) = planets_by_polity.get(id) {
                        crate::v2::society::effects::authoritative_polity_hooks_for_planets(
                            w, id, pls,
                        )
                    } else {
                        crate::v2::society::effects::authoritative_polity_hooks(w, id)
                    };
                    let ort_rally_w =
                        crate::v2::society::effects::coupling_i64(w, "orthodoxy_to_rally_bp", 4_000);
                    let ort_signal = soc_fx.hooks.orthodoxy_convergence_bp
                        + if soc_fx.living_deity_proclaimed { 1_200 } else { 0 }
                        + soc_fx.cult_zeal_bp;
                    let rally = if exposed > 0 {
                        crate::v2::society::effects::bp_delta(
                            ort_signal + soc_fx.hooks.edu_openness_bp / 2,
                            ort_rally_w,
                        )
                        .clamp(-400, 1_400)
                    } else {
                        0
                    };
                    let casualty_drag_mult_bp = (10_000
                        - crate::v2::society::effects::bp_delta(ort_signal, ort_rally_w / 2))
                    .clamp(6_500, 12_500);
                    let eff_cas = if raw_casualty_drag > 0 {
                        ((raw_casualty_drag * casualty_drag_mult_bp + 5_000) / 10_000).max(1)
                    } else {
                        0
                    };
                    let eff_off = if s.offensive_weariness_bp > 0 {
                        let open_wear_mult_bp = (10_000
                            + crate::v2::society::effects::bp_delta(
                                soc_fx.hooks.edu_openness_bp
                                    + (soc_fx.hooks.literate_plus_bp - 3_000) / 2,
                                ort_rally_w / 2,
                            ))
                        .clamp(7_000, 15_000);
                        (s.offensive_weariness_bp * open_wear_mult_bp) / 10_000
                    } else {
                        0
                    };
                    let sat_drag = (soc_fx.satire_spark_bp / 4).clamp(0, 1_200);
                    (rally, eff_cas, eff_off, sat_drag)
                };
            let old = s.current.unwrap_or(base_bp).clamp(0, 10000);
            s.target_bp = (base_bp
                + homeland_rally_bp
                + soc_rally_bonus
                + (exposed * exposure_wt / total.max(1)) as i64
                + if capital { cap_danger_bonus } else { 0 }
                - shortage_drag_bp
                - eff_casualty_drag
                - eff_offensive_weariness
                - satire_drag)
                .clamp(0, 10000);
            let mut value = old + (s.target_bp - old).clamp(-decay_cap, gain_cap);
            if shock
                && s.last_shock
                    .is_none_or(|last| day.saturating_sub(last) >= shock_cd_days)
            {
                value = value.max((old + shock_boost).min(s.target_bp));
                s.last_shock = Some(day);
                // Consume all current windows so simultaneous attacks cannot stack.
                s.incoming.clear();
            }
            // Gently decay rolling casualty drag over time so post-war recovery works smoothly.
            let drag_decay = if any_war {
                drag_decay_war
            } else {
                drag_decay_peace
            };
            s.recent_casualty_drag_bp = s.recent_casualty_drag_bp.saturating_sub(drag_decay);

            s.change_bp = value - old;
            s.current = Some(value);
            s.last_day = Some(day);
            updates.push((id.to_string(), s));
        }
    }

    for (id, s) in updates {
        ensure_mob_book(w, &id).policy.sentiment = s;
    }
}

fn firm_health_bounds(w: &WorldV2) -> (u32, i128) {
    with_policy_data_cache(w.data(), |c| {
        (c.distressed_firm_months, c.min_firm_health_bp)
    })
}

fn compute_firm_health_bp_with_bounds(
    pl: &PlanetNode,
    distressed_m: u32,
    min_health: i128,
) -> i64 {
    if pl.dev.firms.is_empty() {
        return 10_000;
    }
    let mut tot_scale = 0i128;
    let mut active_scale = 0i128;
    for f in pl.dev.firms.values() {
        let sc = f.installed_scale.raw().max(1) as i128;
        tot_scale += sc;
        if !f.suspended {
            if u32::from(f.distress_months) >= distressed_m {
                active_scale += sc / 2;
            } else {
                active_scale += sc;
            }
        }
    }
    if tot_scale > 0 {
        ((active_scale * 10_000) / tot_scale).clamp(min_health, 10_000) as i64
    } else {
        10_000
    }
}

fn compute_firm_health_bp(w: &WorldV2, pl: &PlanetNode) -> i64 {
    if pl.dev.firms.is_empty() {
        return 10_000;
    }
    let (distressed_m, min_health) = firm_health_bounds(w);
    compute_firm_health_bp_with_bounds(pl, distressed_m, min_health)
}

struct PlanetBurdenEval {
    real_pp: i64,
    pp_loss_bp: i64,
    local: bool,
    drivers: Vec<(String, i64)>,
    net_delta: i64,
    next_fatigue_bp: i64,
    recovery_months_est: u32,
    need: Milli,
    next_baseline_pp: i64,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_planet_burden_and_step(
    w: &WorldV2,
    id: &str,
    p: &PlanetNode,
    payroll_tax_bp: i64,
    baseline_real_pp: i64,
    monthly_casualties: i64,
    cur_fatigue_bp: i64,
    war: bool,
    mode: &str,
) -> PlanetBurdenEval {
    let s = &w.galaxy.systems[&p.system_id];
    let local = s.blockaded_days > 0 || s.occupied_by.as_deref().is_some_and(|owner| owner != id);
    let drafted = w.polities[id]
        .pop_pools
        .get(&p.id)
        .map_or(0, |pool| pool.monthly_drafted_persons);
    let food = super::vic3_economy::domestic_price(w, id, "food");
    let energy = super::vic3_economy::domestic_price(w, id, "energy");
    let goods = super::vic3_economy::domestic_price(w, id, "consumer_goods");
    let city_tax_bp = super::planetary::effective_city_consumption_tax_bp(w, id, p) as i64;
    let firm_health_bp = compute_firm_health_bp(w, p);
    let pop_persons = (p.population * PERSONS_PER_POP).max(1);

    let ctx = serde_json::json!({
        "op": "burden_and_step",
        "local_wage_milli": p.dev.local_wage_milli.raw(),
        "firm_health_bp": firm_health_bp,
        "population": p.population.max(0),
        "pop_persons": pop_persons,
        "payroll_tax_bp": payroll_tax_bp,
        "basket_base_milli": (food + energy + goods).raw().max(1),
        "city_tax_bp": city_tax_bp,
        "baseline_real_pp": baseline_real_pp,
        "pp_weight_bp": w.rules_cfg.policy_fatigue_pp_weight_bp,
        "drafted_persons": drafted,
        "monthly_casualties": monthly_casualties,
        "casualty_weight_bp": w.rules_cfg.policy_fatigue_casualty_weight_bp,
        "shortage_tags_len": p.dev.economy.shortage_tags.len(),
        "shortage_weight_bp": w.rules_cfg.policy_fatigue_shortage_bp,
        "war": war,
        "local_blockade": local,
        "plan_mode": mode,
        "war_amp_bp": w.rules_cfg.policy_fatigue_war_amp_bp.max(0),
        "recovery_bp": w.rules_cfg.policy_fatigue_recovery_bp.max(1),
        "cur_fatigue_bp": cur_fatigue_bp,
    });
    let val = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "governance/court_and_policy.lua",
        "evaluate_policy_planet",
        &ctx,
    )
    .unwrap_or_default();

    let i = |k: &str| val.get(k).and_then(serde_json::Value::as_i64).unwrap_or(0);
    let pp_burden = i("pp_burden");
    let shortage_burden = i("shortage_burden");
    let draft_burden = i("draft_burden");
    let casualty_burden = i("casualty_burden");
    let local_burden = i("local_burden");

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

    PlanetBurdenEval {
        real_pp: i("real_pp"),
        pp_loss_bp: i("pp_loss_bp"),
        local,
        drivers,
        net_delta: i("net_delta"),
        next_fatigue_bp: i("next_fatigue_bp").clamp(0, 10_000),
        recovery_months_est: i("recovery_months_est").max(0) as u32,
        need: Milli(i("need_milli").max(0)),
        next_baseline_pp: i("next_baseline_pp"),
    }
}

/// Real post-tax purchasing power index (pure integer Milli-baskets per 1000 pop).
fn compute_real_pp(w: &WorldV2, polity_id: &str, pl: &PlanetNode, payroll_tax_bp: i64) -> i64 {
    evaluate_planet_burden_and_step(
        w,
        polity_id,
        pl,
        payroll_tax_bp,
        0,
        0,
        0,
        false,
        "peace",
    )
    .real_pp
}

/// Pure-Rust preview of adopting `plan` next month (treasury net, corp profit, ship cost,
/// living prices, pressure, and security need — strictly ZERO JS gameplay math!).
pub fn preview_plan(w: &WorldV2, id: &str, plan: &Plan) -> PolicyPreview {
    preview_plans_batch(w, id, std::slice::from_ref(plan))
        .into_iter()
        .next()
        .unwrap_or_else(|| PolicyPreview {
            mode: plan.mode.clone(),
            ..Default::default()
        })
}

/// Evaluate one or more candidate `Plan`s for polity `id` in a single batched Lua invocation
/// (`governance/court_and_policy.lua::evaluate_policy_planet` `op = "preview_polity_batch"`),
/// hoisting polity-wide domestic prices and firm-health rules once and avoiding nested Rayon fan-out.
pub fn preview_plans_batch(w: &WorldV2, id: &str, plans: &[Plan]) -> Vec<PolicyPreview> {
    if plans.is_empty() {
        return Vec::new();
    }
    let Some(pol) = w.polities.get(id) else {
        return plans
            .iter()
            .map(|plan| PolicyPreview {
                mode: plan.mode.clone(),
                ..Default::default()
            })
            .collect();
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

    let war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let cur_mode = book_opt.map_or("peace", |b| b.policy.active.mode.as_str());

    let food = super::vic3_economy::domestic_price(w, id, "food");
    let energy = super::vic3_economy::domestic_price(w, id, "energy");
    let goods = super::vic3_economy::domestic_price(w, id, "consumer_goods");
    let basket_base_milli = (food + energy + goods).raw().max(1);
    let (distressed_m, min_health) = firm_health_bounds(w);

    let op_planets: Vec<&PlanetNode> = w
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.owner_polity.as_deref() == Some(id) && pl.stage == ColonizationStage::Operational
        })
        .collect();

    let mut total_wages = Milli::ZERO;
    let mut total_corp_profit = Milli::ZERO;
    let mut planets_json = Vec::with_capacity(op_planets.len());
    for pl in &op_planets {
        total_wages += pl.dev.economy.household_wage_income;
        total_corp_profit += pl.dev.economy.corporate_profit_total.max(Milli::ZERO);

        let s = &w.galaxy.systems[&pl.system_id];
        let local_blockade =
            s.blockaded_days > 0 || s.occupied_by.as_deref().is_some_and(|owner| owner != id);
        let drafted_persons = pol
            .pop_pools
            .get(&pl.id)
            .map_or(0, |pool| pool.monthly_drafted_persons);
        let city_tax_bp = super::planetary::effective_city_consumption_tax_bp(w, id, pl) as i64;
        let firm_health_bp = compute_firm_health_bp_with_bounds(pl, distressed_m, min_health);
        let pop_persons = (pl.population * PERSONS_PER_POP).max(1);
        let (baseline_real_pp, monthly_casualties, cur_fatigue_bp) = book_opt
            .and_then(|b| b.policy.planets.get(&pl.id))
            .map_or((0, 0, 0), |p| {
                (p.baseline_real_pp, p.monthly_casualties, p.fatigue_bp)
            });

        planets_json.push(serde_json::json!({
            "local_wage_milli": pl.dev.local_wage_milli.raw(),
            "firm_health_bp": firm_health_bp,
            "population": pl.population.max(0),
            "pop_persons": pop_persons,
            "basket_base_milli": basket_base_milli,
            "city_tax_bp": city_tax_bp,
            "baseline_real_pp": baseline_real_pp,
            "drafted_persons": drafted_persons,
            "monthly_casualties": monthly_casualties,
            "shortage_tags_len": pl.dev.economy.shortage_tags.len(),
            "local_blockade": local_blockade,
            "cur_fatigue_bp": cur_fatigue_bp,
        }));
    }

    let plans_json: Vec<serde_json::Value> = plans
        .iter()
        .map(|plan| {
            serde_json::json!({
                "mode": plan.mode,
                "payroll_bp": i64::from(plan.rates[1]),
                "raw_bp": i64::from(plan.rates[2]),
                "alloy_bp": i64::from(plan.rates[3]),
                "goods_bp": i64::from(plan.rates[4]),
                "parts_bp": i64::from(plan.rates[5]),
            })
        })
        .collect();

    let batch_ctx = serde_json::json!({
        "op": "preview_polity_batch",
        "cur_payroll_bp": cur_payroll_bp,
        "cur_mode": cur_mode,
        "war": war,
        "mobilized_cutoff_bp": 1_500i64,
        "cur_raw_bp": cur_raw_bp,
        "cur_alloy_bp": cur_alloy_bp,
        "cur_goods_bp": cur_goods_bp,
        "cur_parts_bp": cur_parts_bp,
        "pp_weight_bp": w.rules_cfg.policy_fatigue_pp_weight_bp,
        "casualty_weight_bp": w.rules_cfg.policy_fatigue_casualty_weight_bp,
        "shortage_weight_bp": w.rules_cfg.policy_fatigue_shortage_bp,
        "war_amp_bp": w.rules_cfg.policy_fatigue_war_amp_bp.max(0),
        "recovery_bp": w.rules_cfg.policy_fatigue_recovery_bp.max(1),
        "plans": plans_json,
        "planets": planets_json,
    });

    let batch_val = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "governance/court_and_policy.lua",
        "evaluate_policy_planet",
        &batch_ctx,
    )
    .unwrap_or_default();
    let batch_plans_arr = batch_val.get("plans").and_then(serde_json::Value::as_array);

    let cur_recurring = super::public_finance::recurring_expense(w, pol);
    let cur_treasury_net = pol.last_monthly_tax_revenue - cur_recurring;
    let cur_after_tax_profit = total_corp_profit.mul_bp_floor((10_000 - cur_corp_bp).max(0));

    plans
        .iter()
        .enumerate()
        .map(|(plan_idx, plan)| {
            let plan_eval = batch_plans_arr.and_then(|arr| arr.get(plan_idx));
            let max_fatigue_delta_bp = plan_eval
                .and_then(|v| v.get("max_fatigue_delta_bp"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let projected_security_need = Milli(
                plan_eval
                    .and_then(|v| v.get("projected_security_need_milli"))
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0)
                    .max(0),
            );
            let ship_cost_delta_bp = plan_eval
                .and_then(|v| v.get("ship_cost_delta_bp"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let living_price_delta_bp = plan_eval
                .and_then(|v| v.get("living_price_delta_bp"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);

            let corp_tax_delta =
                total_corp_profit.mul_bp_floor(i64::from(plan.rates[0]) - cur_corp_bp);
            let payroll_tax_delta =
                total_wages.mul_bp_floor(i64::from(plan.rates[1]) - cur_payroll_bp);
            let security_delta = plan.security.min(projected_security_need)
                - cur_security.min(projected_security_need);

            let treasury_net_delta = corp_tax_delta + payroll_tax_delta - security_delta;
            let projected_treasury_net = cur_treasury_net + treasury_net_delta;

            let corp_profit_delta = -corp_tax_delta;
            let projected_corp_profit = (cur_after_tax_profit + corp_profit_delta).max(Milli::ZERO);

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
        })
        .collect()
}

/// Advance monthly birth cohorts with age-cohort workforce lag.
///
/// Returns `(actual_births_pop, maturing_workforce_pop)`:
/// - `actual_births_pop` is added to total planet population immediately (reflecting birth drop right away).
/// - `maturing_workforce_pop` is added to `PlanetPopPool::civilian_persons` ONLY after the cohort ages
///   through `rules_cfg.policy_birth_workforce_lag_months` (default 18 months).
#[derive(Debug, Clone)]
pub(super) struct DemographicStepOutcome {
    #[cfg(test)]
    pub actual_births: i64,
    pub maturing_workforce: i64,
    pub total_exits: i64,
    pub breakdown: crate::v2::types::PlanetDemographicBreakdown,
}

#[derive(Debug, Clone)]
struct PlanetDemoInput {
    current_pop: i64,
    housing_cap: i64,
    net_food_milli: i64,
    happiness_bp: i64,
    city_tax_bp: i64,
    unskilled_bp: i64,
    literate_bp: i64,
    skilled_bp: i64,
    researcher_bp: i64,
    local_blockade: bool,
    fatigue_bp: i64,
    birth_rem_ppm_pop: i64,
    exit_rem_ppm_pop: i64,
    bio_career_bonus_months: i64,
}

fn collect_planet_demo_input(
    w: &WorldV2,
    polity_id: &str,
    planet_id: &str,
    current_pop: i64,
) -> PlanetDemoInput {
    let pl_opt = w.galaxy.planets.get(planet_id);
    let pop_persons = current_pop.max(0).saturating_mul(PERSONS_PER_POP);
    let housing_cap = pl_opt
        .map(|pl| pl.dev.economy.housing_cap)
        .filter(|&c| c > 0)
        .unwrap_or_else(|| pop_persons.saturating_mul(2).max(PERSONS_PER_POP));
    let local_blockade = pl_opt
        .and_then(|pl| w.galaxy.systems.get(&pl.system_id))
        .is_some_and(|s| {
            s.blockaded_days > 0 || s.occupied_by.as_deref().is_some_and(|o| o != polity_id)
        });
    let local_net_food = pl_opt.map_or(0, |pl| pl.dev.economy.net_food.raw());
    // Real food availability: a non-blockaded importing city/industrial world does NOT suffer
    // famine simply because local farms produce less than urban residents eat—imperial grain
    // shipping feeds it whenever the empire's domestic food supply + reserves cover demand.
    // Real famine strikes ONLY under siege blockade (`local_blockade && local_net_food < 0`)
    // OR an actual empire-wide domestic food shortage (`dom_sup + dom_reserves < dom_dem`).
    let net_food_milli = if local_net_food >= 0 || local_blockade {
        local_net_food
    } else if let Some(dom) = w.markets.domestic.get(polity_id) {
        let dom_dem = dom
            .last_monthly_demand
            .get("food")
            .copied()
            .unwrap_or(Milli::ZERO)
            .raw();
        if dom_dem <= 0 {
            local_net_food
        } else {
            let dom_sup = dom
                .last_monthly_supply
                .get("food")
                .copied()
                .unwrap_or(Milli::ZERO)
                .raw();
            let mut dom_reserves = 0i64;
            for other in w.galaxy.planets.values() {
                if other.owner_polity.as_deref() == Some(polity_id)
                    && other.stage == ColonizationStage::Operational
                    && !w
                        .galaxy
                        .systems
                        .get(&other.system_id)
                        .is_some_and(|s| s.blockaded_days > 0)
                {
                    if let Some(af) = other.dev.firms.get(&crate::v2::types::FirmSector::AgriFood) {
                        dom_reserves = dom_reserves.saturating_add(
                            af.output_inventory
                                .get("food")
                                .copied()
                                .unwrap_or(Milli::ZERO)
                                .raw(),
                        );
                    }
                }
            }
            let empire_balance = dom_sup.saturating_add(dom_reserves) - dom_dem;
            if empire_balance >= 0 {
                empire_balance
            } else {
                local_net_food
            }
        }
    } else {
        local_net_food
    };
    let happiness_bp = pl_opt.map_or(6_500, |pl| i64::from(pl.happiness_bp));
    let city_tax_bp = pl_opt.map_or(1_000, |pl| {
        i64::from(super::planetary::effective_city_consumption_tax_bp(
            w, polity_id, pl,
        ))
    });
    let (unskilled_bp, literate_bp, skilled_bp, researcher_bp) = w
        .society
        .strata
        .planet_civilians
        .get(planet_id)
        .map(|sv| {
            let tot = sv.total().max(1);
            (
                (sv.unskilled.max(0) * 10_000) / tot,
                (sv.literate.max(0) * 10_000) / tot,
                (sv.skilled.max(0) * 10_000) / tot,
                (sv.researcher.max(0) * 10_000) / tot,
            )
        })
        .unwrap_or((5_500, 2_700, 1_400, 400));
    let (fatigue_bp, birth_rem_ppm_pop, exit_rem_ppm_pop) = w
        .ledger
        .mobilization
        .get(polity_id)
        .and_then(|b| b.policy.planets.get(planet_id))
        .map_or((0, 0, 0), |p| {
            (p.fatigue_bp, p.birth_rem_ppm_pop, p.exit_rem_ppm_pop)
        });
    let bio_career_bonus_months = if w
        .society
        .polities
        .get(polity_id)
        .and_then(|ps| ps.ascension_routes.get("bio_evolution"))
        .is_some_and(|r| r.proclaimed)
    {
        w.data().i64_at(
            "/society/compact_and_ascension/ascension_rules/proclamation_bio_career_bonus_months",
            120,
        )
    } else {
        0
    };
    PlanetDemoInput {
        current_pop,
        housing_cap,
        net_food_milli,
        happiness_bp,
        city_tax_bp,
        unskilled_bp,
        literate_bp,
        skilled_bp,
        researcher_bp,
        local_blockade,
        fatigue_bp,
        birth_rem_ppm_pop,
        exit_rem_ppm_pop,
        bio_career_bonus_months,
    }
}

fn demo_input_to_json(inp: &PlanetDemoInput, birth_pen_bp: i64) -> serde_json::Value {
    serde_json::json!({
        "op": "demographics",
        "current_pop": inp.current_pop,
        "persons_per_pop": PERSONS_PER_POP,
        "housing_cap": inp.housing_cap,
        "net_food_milli": inp.net_food_milli,
        "happiness_bp": inp.happiness_bp,
        "city_tax_bp": inp.city_tax_bp,
        "unskilled_bp": inp.unskilled_bp,
        "literate_bp": inp.literate_bp,
        "skilled_bp": inp.skilled_bp,
        "researcher_bp": inp.researcher_bp,
        "local_blockade": inp.local_blockade,
        "fatigue_bp": inp.fatigue_bp,
        "birth_penalty_bp": birth_pen_bp,
        "birth_rem_ppm_pop": inp.birth_rem_ppm_pop,
        "exit_rem_ppm_pop": inp.exit_rem_ppm_pop,
        "bio_career_bonus_months": inp.bio_career_bonus_months,
    })
}

fn parse_demo_eval(
    dem_eval: &serde_json::Value,
    current_pop: i64,
    lag_months: u32,
) -> (i64, i64, i64, i64, i64, i64, crate::v2::types::PlanetDemographicBreakdown) {
    let gi = |k: &str, fb: i64| dem_eval.get(k).and_then(serde_json::Value::as_i64).unwrap_or(fb);
    let baseline_births = gi("baseline_births", (current_pop * 3_300) / 1_000_000);
    let actual_births = gi("actual_births", baseline_births);
    let next_birth_rem = gi("next_birth_rem", 0);
    let total_exits = gi("total_exits", (current_pop * 2_083) / 1_000_000);
    let next_exit_rem = gi("next_exit_rem", 0);
    let trend_bp = gi("birth_trend_bp", 10_000);

    let effective_birth_entry_ppm = gi("effective_birth_entry_ppm", 3_000) as i32;
    let retirement_outflow_ppm = gi("retirement_outflow_ppm", 2_083) as i32;
    let excess_mortality_ppm = gi("excess_mortality_ppm", 0) as i32;

    let breakdown = crate::v2::types::PlanetDemographicBreakdown {
        working_career_months: gi("working_career_months", 480).max(1) as u32,
        lag_months,
        base_entry_ppm: gi("base_entry_ppm", 3_300) as i32,
        weighted_skill_bp: gi("weighted_skill_bp", 0).clamp(0, 10_000) as u16,
        rearing_drag_ppm: gi("rearing_drag_ppm", 0) as i32,
        housing_occupancy_bp: gi("housing_occupancy_bp", 5_000).clamp(0, 15_000) as u16,
        housing_effect_ppm: gi("housing_effect_ppm", 0) as i32,
        food_effect_ppm: gi("food_effect_ppm", 0) as i32,
        happiness_effect_ppm: gi("happiness_effect_ppm", 0) as i32,
        city_tax_effect_ppm: gi("city_tax_effect_ppm", 0) as i32,
        war_fatigue_bp: gi("war_fatigue_bp", 0).clamp(0, 10_000) as u16,
        war_fatigue_drag_ppm: gi("war_fatigue_drag_ppm", 0) as i32,
        peacetime_entry_ppm: gi("peacetime_entry_ppm", 3_000) as i32,
        effective_birth_entry_ppm,
        maturing_inflow_ppm: effective_birth_entry_ppm,
        retirement_outflow_ppm,
        excess_mortality_ppm,
        net_natural_ppm: effective_birth_entry_ppm - retirement_outflow_ppm - excess_mortality_ppm,
        annualized_natural_bp: ((effective_birth_entry_ppm - retirement_outflow_ppm - excess_mortality_ppm) * 12) / 100,
        last_maturing_persons: 0,
        last_exits_persons: total_exits * PERSONS_PER_POP,
        last_migration_persons: 0,
        net_change_persons: 0,
    };
    (
        baseline_births,
        actual_births,
        next_birth_rem,
        total_exits,
        next_exit_rem,
        trend_bp,
        breakdown,
    )
}

/// Populate read-only initial Day-0 `PlanetDemographicBreakdown` snapshots across operational planets
/// so players can inspect every demographic factor immediately upon entering Year 2200.01.01.
pub(super) fn refresh_initial_demographic_breakdowns(w: &mut WorldV2) {
    let lag_months = w.rules_cfg.policy_birth_workforce_lag_months.max(1);
    let birth_pen_bp = w.rules_cfg.policy_fatigue_birth_penalty_bp.clamp(0, 10_000);
    let targets: Vec<(String, String, PlanetDemoInput)> = w
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.stage == ColonizationStage::Operational && pl.owner_polity.is_some()
        })
        .map(|pl| {
            let pid = pl.owner_polity.clone().unwrap_or_default();
            let inp = collect_planet_demo_input(w, &pid, &pl.id, pl.population);
            (pid, pl.id.clone(), inp)
        })
        .collect();
    let data_arc = w.data_arc();
    for (_, pl_id, inp) in targets {
        let payload = demo_input_to_json(&inp, birth_pen_bp);
        if let Ok(dem_eval) = crate::v2::policy_host::eval_data_lua_policy(
            &data_arc,
            "governance/court_and_policy.lua",
            "evaluate_policy_planet",
            &payload,
        ) {
            let (_, _, _, _, _, _, mut bd) = parse_demo_eval(&dem_eval, inp.current_pop, lag_months);
            // At Day 0 before Month 1 settlement, maturing inflow equals peacetime entry rate.
            bd.maturing_inflow_ppm = bd.peacetime_entry_ppm;
            bd.net_natural_ppm =
                bd.maturing_inflow_ppm - bd.retirement_outflow_ppm - bd.excess_mortality_ppm;
            bd.annualized_natural_bp = (bd.net_natural_ppm * 12) / 100;
            if let Some(pl) = w.galaxy.planets.get_mut(&pl_id) {
                pl.dev.economy.demographics = bd;
            }
        }
    }
}

pub(super) fn advance_planet_demographics(
    w: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    current_pop: i64,
) -> DemographicStepOutcome {
    let lag = w.rules_cfg.policy_birth_workforce_lag_months.max(1) as usize;
    let birth_pen_bp = w.rules_cfg.policy_fatigue_birth_penalty_bp.clamp(0, 10_000);
    let inp = collect_planet_demo_input(w, polity_id, planet_id, current_pop);
    let payload = demo_input_to_json(&inp, birth_pen_bp);
    let dem_eval = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "governance/court_and_policy.lua",
        "evaluate_policy_planet",
        &payload,
    )
    .unwrap_or_default();
    let (
        baseline_births,
        actual_births,
        next_birth_rem,
        total_exits,
        next_exit_rem,
        trend_bp,
        mut breakdown,
    ) = parse_demo_eval(&dem_eval, current_pop, lag as u32);

    let policy = &mut ensure_mob_book(w, polity_id).policy;
    let pressure = policy.planets.entry(planet_id.into()).or_default();

    pressure.youth_cohorts.push(actual_births);
    pressure
        .youth_cohort_rates_ppm
        .push(breakdown.effective_birth_entry_ppm);
    let (maturing, maturing_ppm) = if pressure.youth_cohorts.len() > lag {
        let m = pressure.youth_cohorts.remove(0);
        let r = if pressure.youth_cohort_rates_ppm.len() > lag {
            pressure.youth_cohort_rates_ppm.remove(0)
        } else {
            breakdown.effective_birth_entry_ppm
        };
        (m, r)
    } else {
        // Pre-war cohort born before tracking started matures at peacetime entry rate.
        (baseline_births, breakdown.peacetime_entry_ppm)
    };

    pressure.baseline_births = baseline_births;
    pressure.last_births = actual_births;
    pressure.last_maturing_workforce = maturing;
    pressure.birth_trend_bp = trend_bp;
    pressure.birth_rem_ppm_pop = next_birth_rem;
    pressure.exit_rem_ppm_pop = next_exit_rem;
    pressure.cumulative_birth_deficit = pressure
        .cumulative_birth_deficit
        .saturating_add((baseline_births - actual_births).max(0));

    breakdown.maturing_inflow_ppm = maturing_ppm;
    breakdown.net_natural_ppm =
        maturing_ppm - breakdown.retirement_outflow_ppm - breakdown.excess_mortality_ppm;
    breakdown.annualized_natural_bp = (breakdown.net_natural_ppm * 12) / 100;
    breakdown.last_maturing_persons = maturing.saturating_mul(PERSONS_PER_POP);
    breakdown.last_exits_persons = total_exits.saturating_mul(PERSONS_PER_POP);
    breakdown.net_change_persons = (maturing - total_exits).saturating_mul(PERSONS_PER_POP);

    DemographicStepOutcome {
        #[cfg(test)]
        actual_births,
        maturing_workforce: maturing,
        total_exits,
        breakdown,
    }
}

pub(super) fn advance_planet_demographics_batch(
    w: &mut WorldV2,
    operational_planets: &[(String, String, i64)],
) -> Vec<DemographicStepOutcome> {
    if operational_planets.len() < PAR_POLICY_SETTLE_THRESHOLD || w.runtime_data.is_none() {
        return operational_planets
            .iter()
            .map(|(pid, pl_id, cur_pop)| advance_planet_demographics(w, pid, pl_id, *cur_pop))
            .collect();
    }

    let lag = w.rules_cfg.policy_birth_workforce_lag_months.max(1) as usize;
    let birth_pen_bp = w.rules_cfg.policy_fatigue_birth_penalty_bp.clamp(0, 10_000);
    let data_arc = w.data_arc();
    let inputs: Vec<PlanetDemoInput> = operational_planets
        .iter()
        .map(|(pid, pl_id, cur_pop)| collect_planet_demo_input(w, pid, pl_id, *cur_pop))
        .collect();

    let evals = crate::v2::daily_pool::daily_par_map(&inputs, |inp| {
        let payload = demo_input_to_json(inp, birth_pen_bp);
        let dem_eval = crate::v2::policy_host::eval_data_lua_policy(
            &data_arc,
            "governance/court_and_policy.lua",
            "evaluate_policy_planet",
            &payload,
        )
        .unwrap_or_default();
        parse_demo_eval(&dem_eval, inp.current_pop, lag as u32)
    });

    let mut out = Vec::with_capacity(operational_planets.len());
    for (
        (pid, pl_id, cur_pop),
        (
            baseline_births,
            actual_births,
            next_birth_rem,
            total_exits,
            next_exit_rem,
            trend_bp,
            mut breakdown,
        ),
    ) in operational_planets.iter().zip(evals)
    {
        let policy = &mut ensure_mob_book(w, pid).policy;
        let pressure = policy.planets.entry(pl_id.clone()).or_default();
        pressure.youth_cohorts.push(actual_births);
        pressure
            .youth_cohort_rates_ppm
            .push(breakdown.effective_birth_entry_ppm);
        let (maturing, maturing_ppm) = if pressure.youth_cohorts.len() > lag {
            let m = pressure.youth_cohorts.remove(0);
            let r = if pressure.youth_cohort_rates_ppm.len() > lag {
                pressure.youth_cohort_rates_ppm.remove(0)
            } else {
                breakdown.effective_birth_entry_ppm
            };
            (m, r)
        } else {
            (baseline_births, breakdown.peacetime_entry_ppm)
        };
        let _ = cur_pop;
        pressure.baseline_births = baseline_births;
        pressure.last_births = actual_births;
        pressure.last_maturing_workforce = maturing;
        pressure.birth_trend_bp = trend_bp;
        pressure.birth_rem_ppm_pop = next_birth_rem;
        pressure.exit_rem_ppm_pop = next_exit_rem;
        pressure.cumulative_birth_deficit = pressure
            .cumulative_birth_deficit
            .saturating_add((baseline_births - actual_births).max(0));

        breakdown.maturing_inflow_ppm = maturing_ppm;
        breakdown.net_natural_ppm =
            maturing_ppm - breakdown.retirement_outflow_ppm - breakdown.excess_mortality_ppm;
        breakdown.annualized_natural_bp = (breakdown.net_natural_ppm * 12) / 100;
        breakdown.last_maturing_persons = maturing.saturating_mul(PERSONS_PER_POP);
        breakdown.last_exits_persons = total_exits.saturating_mul(PERSONS_PER_POP);
        breakdown.net_change_persons = (maturing - total_exits).saturating_mul(PERSONS_PER_POP);

        out.push(DemographicStepOutcome {
            #[cfg(test)]
            actual_births,
            maturing_workforce: maturing,
            total_exits,
            breakdown,
        });
    }
    out
}

fn apply(w: &mut WorldV2, id: &str, plan: &Plan) {
    let protect_cutoff = policy_rate_cap_u16(w, "protect_tariff_cutoff_bp", 2_200);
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
        t.import_policy = if r[i] == 0 {
            TariffPolicy::Encourage
        } else if r[i] >= protect_cutoff {
            TariffPolicy::Protect
        } else {
            TariffPolicy::Balanced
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
    let unrest_thresh = w.rules_cfg.policy_unrest_threshold_bp;
    let unrest_cooldown = w.rules_cfg.policy_unrest_cooldown_months.max(1);
    let mobilized_cutoff_bp =
        with_policy_data_cache(w.data(), |c| c.mobilized_payroll_cutoff_bp);
    let month_idx = w.clock.month_index();

    struct PolitySettleWork {
        id: String,
        tax: i64,
        support: i64,
        war: bool,
        state: State,
        op_planet_ids: Vec<String>,
    }

    struct BurdenTaskInput {
        polity_idx: usize,
        planet_id: String,
        prev_baseline_real_pp: i64,
        applied_month: u32,
        monthly_cas: i64,
        fatigue_bp: i64,
    }

    let mut polity_works: Vec<PolitySettleWork> = Vec::new();
    let mut burden_inputs: Vec<BurdenTaskInput> = Vec::new();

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
        let mut op_planet_ids: Vec<String> = Vec::new();
        let polity_idx = polity_works.len();
        for p in w.galaxy.planets.values().filter(|p| {
            p.owner_polity.as_deref() == Some(id.as_str())
                && p.stage == ColonizationStage::Operational
        }) {
            let v = state.planets.entry(p.id.clone()).or_default();
            let monthly_cas = std::mem::take(&mut v.monthly_casualties);
            v.last_monthly_casualties = monthly_cas;
            burden_inputs.push(BurdenTaskInput {
                polity_idx,
                planet_id: p.id.clone(),
                prev_baseline_real_pp: v.baseline_real_pp,
                applied_month: state.applied_month,
                monthly_cas,
                fatigue_bp: v.fatigue_bp,
            });
            op_planet_ids.push(p.id.clone());
        }
        polity_works.push(PolitySettleWork {
            id,
            tax,
            support,
            war,
            state,
            op_planet_ids,
        });
    }

    let eval_burden_task = |inp: &BurdenTaskInput| -> (i64, PlanetBurdenEval) {
        let pw = &polity_works[inp.polity_idx];
        let p = &w.galaxy.planets[&inp.planet_id];
        let mut baseline_pp = inp.prev_baseline_real_pp;
        let need_early_refresh = inp.applied_month == 0 && !pw.war && month_idx <= 2;
        if baseline_pp <= 0 || need_early_refresh {
            let cur_real_pp = if baseline_pp <= 0 {
                1
            } else {
                compute_real_pp(w, &pw.id, p, pw.tax)
            };
            if baseline_pp <= 0 || cur_real_pp > 0 {
                baseline_pp = compute_real_pp(w, &pw.id, p, pw.tax.min(mobilized_cutoff_bp)).max(1);
            }
        }
        let ev = evaluate_planet_burden_and_step(
            w,
            &pw.id,
            p,
            pw.tax,
            baseline_pp,
            inp.monthly_cas,
            inp.fatigue_bp,
            pw.war,
            &pw.state.active.mode,
        );
        (baseline_pp, ev)
    };

    let burden_outputs: Vec<(i64, PlanetBurdenEval)> =
        if burden_inputs.len() >= PAR_POLICY_SETTLE_THRESHOLD {
            crate::v2::daily_pool::daily_par_map(&burden_inputs, eval_burden_task)
        } else {
            burden_inputs.iter().map(eval_burden_task).collect()
        };

    let mut burden_cursor = 0usize;
    struct UnrestTaskInput {
        polity_idx: usize,
        planet_id: String,
        ctx: serde_json::Value,
    }
    let mut unrest_inputs: Vec<UnrestTaskInput> = Vec::new();
    let map_seed = w.galaxy.report.map_seed.clone();
    let now_day = w.clock.day;

    for (polity_idx, pw) in polity_works.iter_mut().enumerate() {
        let mut total = Milli::ZERO;
        for pid in &pw.op_planet_ids {
            let (init_baseline, ref ev) = burden_outputs[burden_cursor];
            burden_cursor += 1;
            let v = pw.state.planets.get_mut(pid).unwrap();
            v.baseline_real_pp = init_baseline;
            let _ = ev.local;
            if ev.next_baseline_pp > 0 {
                v.baseline_real_pp = ev.next_baseline_pp;
            }
            v.purchasing_power_loss_bp = ev.pp_loss_bp;
            v.top_drivers = ev.drivers.clone();
            v.support_bp = pw.support;

            if ev.net_delta > 0 {
                v.months = v.months.saturating_add(1);
            } else {
                v.months = 0;
            }
            v.fatigue_bp = ev.next_fatigue_bp;
            v.recovery_months_est = ev.recovery_months_est;
            v.need = ev.need;
            total += v.need;
        }
        let from = AccountId::Polity(pw.id.clone());
        let paid = pw
            .state
            .active
            .security
            .min(total)
            .min(w.ledger.balance(&from))
            .max(Milli::ZERO);
        if paid > Milli::ZERO {
            w.ledger.transfer(
                from,
                AccountId::Households(pw.id.clone()),
                paid,
                "星球治安人员薪资",
                None,
            )?;
            w.polities.get_mut(&pw.id).unwrap().last_monthly_expense += paid;
        }
        let mut running = 0i128;
        let mut assigned = Milli::ZERO;
        for (pid, v) in &mut pw.state.planets {
            running += v.need.raw() as i128;
            let cumulative =
                Milli((running * i128::from(paid.raw()) / i128::from(total.raw().max(1))) as i64);
            v.paid = cumulative - assigned;
            assigned = cumulative;

            let stage_str = match v.stage {
                UnrestStage::Calm => "calm",
                UnrestStage::Warning => "warning",
                UnrestStage::Strike => "strike",
                UnrestStage::Sabotage => "sabotage",
                UnrestStage::Rebellion => "rebellion",
            };
            let roll = if v.cooldown == 0 && v.months >= 3 && v.stage != UnrestStage::Calm {
                (DetRng::from_parts(&map_seed, pid, now_day).next_u64() % 10_000) as i64
            } else {
                99_999
            };
            let pe = crate::v2::society::effects::planet_society_effects(w, &pw.id, pid);
            let pfx = crate::v2::society::effects::polity_structural_effects(w, &pw.id);
            let ut_w = crate::v2::society::effects::coupling_i64(w, "unrest_tol_weight_bp", 6_500);
            let def_w =
                crate::v2::society::effects::coupling_i64(w, "deference_to_unrest_tol_bp", 3_000);
            let eff_unrest_thresh = (unrest_thresh
                + crate::v2::society::effects::bp_delta(pe.unrest_tolerance_bp, ut_w)
                + crate::v2::society::effects::bp_delta(pfx.theta_bp[1] - 5_000, def_w)
                - (pfx.satire_spark_bp / 4))
                .clamp(2_500, 8_500);
            unrest_inputs.push(UnrestTaskInput {
                polity_idx,
                planet_id: pid.clone(),
                ctx: serde_json::json!({
                    "op": "unrest",
                    "fatigue_bp": v.fatigue_bp,
                    "unrest_threshold_bp": eff_unrest_thresh,
                    "support_bp": pw.support,
                    "need_milli": v.need.raw(),
                    "paid_milli": v.paid.raw(),
                    "stage": stage_str,
                    "months": v.months,
                    "cooldown": v.cooldown,
                    "warning_months": v.warning_months,
                    "unrest_cooldown_months": unrest_cooldown,
                    "roll_bp": roll,
                }),
            });
        }
    }

    let eval_unrest_task = |inp: &UnrestTaskInput| -> Result<serde_json::Value, CoreError> {
        crate::v2::policy_host::eval_world_lua_policy(
            w,
            "governance/court_and_policy.lua",
            "evaluate_policy_planet",
            &inp.ctx,
        )
    };

    let unrest_results: Vec<Result<serde_json::Value, CoreError>> =
        if unrest_inputs.len() >= PAR_POLICY_SETTLE_THRESHOLD {
            crate::v2::daily_pool::daily_par_map(&unrest_inputs, eval_unrest_task)
        } else {
            unrest_inputs.iter().map(eval_unrest_task).collect()
        };

    let parse_stage = |s: &str| match s {
        "warning" => UnrestStage::Warning,
        "strike" => UnrestStage::Strike,
        "sabotage" => UnrestStage::Sabotage,
        "rebellion" => UnrestStage::Rebellion,
        _ => UnrestStage::Calm,
    };

    for (inp, res) in unrest_inputs.into_iter().zip(unrest_results) {
        let unr_eval = res?;
        let pw = &mut polity_works[inp.polity_idx];
        let pid = &inp.planet_id;
        let v = pw.state.planets.get_mut(pid).unwrap();
        v.risk_bp = unr_eval
            .get("risk_bp")
            .and_then(|x| x.as_i64())
            .unwrap_or(0);
        v.unrest = unr_eval
            .get("unrest")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        v.stage = unr_eval
            .get("next_stage")
            .and_then(|x| x.as_str())
            .map(parse_stage)
            .unwrap_or(UnrestStage::Calm);
        v.cooldown = unr_eval
            .get("next_cooldown")
            .and_then(|x| x.as_i64())
            .unwrap_or(0)
            .max(0) as u32;
        v.warning_months = unr_eval
            .get("next_warning_months")
            .and_then(|x| x.as_i64())
            .unwrap_or(0)
            .max(0) as u32;
        v.last_incident = None;

        if unr_eval
            .get("entered_warning")
            .and_then(|x| x.as_bool())
            .unwrap_or(false)
        {
            let pname = w
                .galaxy
                .planets
                .get(pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pid.clone());
            v.last_incident = Some("骚乱预警".into());
            notes.push(format!("{pname} 社会疲劳持续偏高，进入骚乱预警状态"));
            continue;
        }

        if v.unrest {
            let ui64 = |k: &str, d: i64| {
                unr_eval
                    .get(k)
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(d)
            };
            match v.stage {
                UnrestStage::Strike => {
                    v.strike_count = v.strike_count.saturating_add(1);
                    v.last_incident = Some("大罢工".into());
                    let stab_hit = ui64("strike_stability_hit_bp", 450) as i32;
                    let hap_hit = ui64("strike_happiness_hit_bp", 350) as i32;
                    let eff_hit = ui64("strike_firm_eff_hit_bp", 250) as u32;
                    let eff_floor = ui64("strike_firm_eff_floor_bp", 4_000) as u32;
                    if let Some(p) = w.galaxy.planets.get_mut(pid) {
                        p.stability_bp = (p.stability_bp - stab_hit).max(0);
                        p.happiness_bp = (p.happiness_bp - hap_hit).max(0);
                        for firm in p.dev.firms.values_mut() {
                            firm.efficiency_bp =
                                firm.efficiency_bp.saturating_sub(eff_hit).max(eff_floor);
                        }
                        notes.push(format!("{} 爆发大罢工，稳定度与工业效率受损", p.name));
                    }
                }
                UnrestStage::Sabotage => {
                    v.sabotage_count = v.sabotage_count.saturating_add(1);
                    v.last_incident = Some("蓄意破坏".into());
                    let stab_hit = ui64("sabotage_stability_hit_bp", 750) as i32;
                    let inf_hit = ui64("sabotage_infra_hit_bp", 400) as u32;
                    let keep_bp = ui64("sabotage_inventory_keep_bp", 8_500);
                    if let Some(p) = w.galaxy.planets.get_mut(pid) {
                        p.stability_bp = (p.stability_bp - stab_hit).max(0);
                        p.infra_score_bp = p.infra_score_bp.saturating_sub(inf_hit);
                        for firm in p.dev.firms.values_mut() {
                            for qty in firm.output_inventory.values_mut() {
                                *qty = qty.mul_bp_floor(keep_bp);
                            }
                        }
                        notes.push(format!("{} 发生蓄意破坏，基础设施与成品库存受损", p.name));
                    }
                }
                UnrestStage::Rebellion => {
                    v.rebellion_count = v.rebellion_count.saturating_add(1);
                    v.last_incident = Some("武装叛乱".into());
                    let stab_hit = ui64("rebellion_stability_hit_bp", 1_200) as i32;
                    let hap_hit = ui64("rebellion_happiness_hit_bp", 800) as i32;
                    let keep_pct = ui64("rebellion_starbase_keep_pct", 75).clamp(1, 100);
                    let sys_id_opt = w.galaxy.planets.get(pid).map(|p| p.system_id.clone());
                    if let Some(p) = w.galaxy.planets.get_mut(pid) {
                        p.stability_bp = (p.stability_bp - stab_hit).max(0);
                        p.happiness_bp = (p.happiness_bp - hap_hit).max(0);
                        notes.push(format!("{} 爆发武装叛乱，稳定度重创、防务受损！", p.name));
                    }
                    if let Some(sid) = sys_id_opt {
                        if let Some(sys) = w.galaxy.systems.get_mut(&sid) {
                            sys.starbase_hp = (sys.starbase_hp.max(0) * keep_pct) / 100;
                        }
                    }
                }
                UnrestStage::Calm | UnrestStage::Warning => {}
            }
        }
    }

    for pw in polity_works {
        w.ledger.mobilization.get_mut(&pw.id).unwrap().policy = pw.state;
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

        // Months 1..=4: actual births drop immediately under war fatigue, while maturing workforce
        // STILL draws pre-war baseline cohort before age lag completes!
        let mut seen_baseline = 0i64;
        for _ in 0..4 {
            let res = advance_planet_demographics(&mut w, &id, &pid, pop);
            let baseline = w.ledger.mobilization[&id].policy.planets[&pid].baseline_births;
            seen_baseline = baseline;
            assert!(res.actual_births < baseline, "births should drop under fatigue: {} vs {}", res.actual_births, baseline);
            assert_eq!(res.maturing_workforce, baseline, "workforce must not drop before age lag");
            assert!(res.total_exits > 0, "working-career retirement outflow must be positive");
            assert!(res.breakdown.war_fatigue_drag_ppm > 0, "war fatigue drag must be transparent in breakdown");
        }
        // Save/load roundtrip preserves youth_cohorts & sub-pop remainders!
        let saved = serde_json::to_string(&w.ledger.mobilization[&id].policy).unwrap();
        w.ledger.mobilization.get_mut(&id).unwrap().policy = serde_json::from_str(&saved).unwrap();

        // Month 5 (after lag=4): wartime low-birth cohort reaches workforce age!
        let res5 = advance_planet_demographics(&mut w, &id, &pid, pop);
        assert!(res5.actual_births < seen_baseline);
        assert!(
            res5.maturing_workforce < seen_baseline,
            "after lag=4 months, reduced birth cohort must hit workforce: maturing={} vs baseline={seen_baseline}",
            res5.maturing_workforce
        );
    }

    #[test]
    fn first_principles_demography_emerges_frontier_boom_mature_slowdown_and_famine_shrinkage() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        let pop = w.galaxy.planets[&pid].population;

        // 1. Frontier agrarian profile: spacious housing (30% occ), unskilled-dominant, food surplus, low city tax
        {
            let pl = w.galaxy.planets.get_mut(&pid).unwrap();
            pl.dev.economy.housing_cap = (pop * PERSONS_PER_POP * 10) / 3;
            pl.dev.economy.net_food = Milli::from_int(50);
            pl.happiness_bp = 7_500;
            w.polities.get_mut(&id).unwrap().fiscal.city_consumption_tax_bp = 600;
            if let Some(sv) = w.society.strata.planet_civilians.get_mut(&pid) {
                let tot = sv.total().max(1_000_000);
                sv.unskilled = (tot * 85) / 100;
                sv.literate = (tot * 12) / 100;
                sv.skilled = tot - sv.unskilled - sv.literate;
                sv.researcher = 0;
            }
        }
        let frontier = advance_planet_demographics(&mut w, &id, &pid, pop);
        assert!(
            (100..=260).contains(&frontier.breakdown.annualized_natural_bp),
            "Spacious low-skill frontier should naturally emerge ~1.0%-2.6%/yr growth, got {} bp",
            frontier.breakdown.annualized_natural_bp
        );

        // 2. Mature educated urban core: high skill/researcher rearing cost + tight 82% housing occupancy
        {
            let pl = w.galaxy.planets.get_mut(&pid).unwrap();
            pl.dev.economy.housing_cap = (pop * PERSONS_PER_POP * 100) / 82;
            pl.dev.economy.net_food = Milli::from_int(50);
            pl.happiness_bp = 7_000;
            w.polities.get_mut(&id).unwrap().fiscal.city_consumption_tax_bp = 1_200;
            if let Some(sv) = w.society.strata.planet_civilians.get_mut(&pid) {
                let tot = sv.total().max(1_000_000);
                sv.unskilled = (tot * 15) / 100;
                sv.literate = (tot * 25) / 100;
                sv.skilled = (tot * 40) / 100;
                sv.researcher = tot - sv.unskilled - sv.literate - sv.skilled;
            }
        }
        let mature = advance_planet_demographics(&mut w, &id, &pid, pop);
        assert!(
            mature.breakdown.rearing_drag_ppm > frontier.breakdown.rearing_drag_ppm + 350,
            "High-skill society must emerge strictly higher Becker rearing drag"
        );
        assert!(
            mature.breakdown.annualized_natural_bp < frontier.breakdown.annualized_natural_bp - 80,
            "Mature crowded educated core ({} bp) must naturally slow down vs frontier ({} bp)",
            mature.breakdown.annualized_natural_bp,
            frontier.breakdown.annualized_natural_bp
        );

        // 3. Real empire-wide famine + war fatigue -> genuine negative natural growth!
        {
            let pl = w.galaxy.planets.get_mut(&pid).unwrap();
            pl.dev.economy.net_food = Milli::from_int(-40);
            pl.happiness_bp = 3_800;
            if let Some(dom) = w.markets.domestic.get_mut(&id) {
                dom.last_monthly_demand.insert("food".into(), Milli::from_int(200));
                dom.last_monthly_supply.insert("food".into(), Milli::from_int(20));
            }
            for other in w.galaxy.planets.values_mut() {
                if let Some(af) = other.dev.firms.get_mut(&crate::v2::types::FirmSector::AgriFood) {
                    af.output_inventory.insert("food".into(), Milli::ZERO);
                }
            }
            w.ledger.mobilization.entry(id.clone()).or_default().policy.planets.entry(pid.clone()).or_default().fatigue_bp = 7_000;
        }
        let famine = advance_planet_demographics(&mut w, &id, &pid, pop);
        assert!(
            famine.breakdown.excess_mortality_ppm > 0 && famine.breakdown.annualized_natural_bp < 0,
            "Famine + war must produce real excess mortality & negative natural growth, got {} bp",
            famine.breakdown.annualized_natural_bp
        );
    }

    #[test]
    fn first_principles_demography_json_hot_reload_overrides_career_and_rearing_drag() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        let pop = w.galaxy.planets[&pid].population;

        let base = advance_planet_demographics(&mut w, &id, &pid, pop);

        // Mutate Layer-1 JSON in memory (working_career_months 480 -> 300, rearing_cost_max_drag_ppm 1350 -> 2600)
        // and verify live demographic rates update immediately without recompiling Rust!
        let mut patched = (*w.data_arc()).clone();
        let dem = patched
            .merged_json_root
            .pointer_mut("/governance/court_dynasty_policy/policy/demographics")
            .expect("policy.demographics JSON object");
        dem["working_career_months"] = serde_json::json!(300);
        dem["rearing_cost_max_drag_ppm"] = serde_json::json!(2600);
        patched.bundle_hash = format!("{}_demo_override", patched.bundle_hash);
        w.runtime_data = Some(std::sync::Arc::new(patched));

        let mutated = advance_planet_demographics(&mut w, &id, &pid, pop);
        assert_eq!(mutated.breakdown.working_career_months, 300);
        assert!(
            mutated.breakdown.retirement_outflow_ppm > base.breakdown.retirement_outflow_ppm + 1_000,
            "Shorter working career in JSON must raise retirement outflow live: {} vs {}",
            mutated.breakdown.retirement_outflow_ppm,
            base.breakdown.retirement_outflow_ppm
        );
        assert!(
            mutated.breakdown.rearing_drag_ppm > base.breakdown.rearing_drag_ppm,
            "Higher rearing drag in JSON must lower entry live: {} vs {}",
            mutated.breakdown.rearing_drag_ppm,
            base.breakdown.rearing_drag_ppm
        );
        assert!(
            mutated.breakdown.annualized_natural_bp < base.breakdown.annualized_natural_bp - 100,
            "Hot-reloaded JSON must immediately shift annualized growth: {} vs {}",
            mutated.breakdown.annualized_natural_bp,
            base.breakdown.annualized_natural_bp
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

    #[test]
    fn policy_hot_reload_override_updates_baked_daily_support_and_presets() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = world();
        let a = w.player_polity_id.clone();
        let base_sup = support_bp(&w, &a);

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_policy_daily_and_preset_override".to_string();
        if let Some(wsd) = custom
            .merged_json_root
            .pointer_mut("/governance/court_dynasty_policy/policy/war_support_daily")
            .and_then(|v| v.as_object_mut())
        {
            wsd.insert("base_stability_div".to_string(), serde_json::json!(2));
        }
        if let Some(war_preset) = custom
            .merged_json_root
            .pointer_mut("/governance/court_dynasty_policy/policy/presets/2")
            .and_then(|v| v.as_object_mut())
        {
            war_preset.insert(
                "rates".to_string(),
                serde_json::json!([3000, 2400, 0, 0, 2500, 0, 1000, 500]),
            );
        }
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        // Baked daily rule (`/policy_daily/base_stability_div`) doubles peacetime baseline support with 0 daily Lua calls!
        assert!(support_bp(&w, &a) > base_sup);
        let rep = report(&w, &a);
        assert_eq!(rep.presets[2].rates[0], 3000);
        assert_eq!(rep.presets[2].rates[1], 2400);
    }

    #[test]
    fn preview_plans_batch_matches_per_planet_burden_and_step_bit_identically() {
        let mut w = world();
        let a = w.player_polity_id.clone();
        let b = w.polities.keys().find(|id| **id != a).unwrap().clone();
        let cap_pid = w.polities[&a].capital_planet_id.clone();

        // Assign a second operational planet with distinct population, shortages, fatigue,
        // casualties, nonzero baseline_real_pp, and local system blockade so both baseline branches
        // and multi-planet tie-breaking are exercised.
        let extra_pid = w
            .galaxy
            .planets
            .keys()
            .find(|pid| **pid != cap_pid)
            .cloned()
            .expect("second planet exists");
        let extra_sys = w.galaxy.planets[&extra_pid].system_id.clone();
        if let Some(pl) = w.galaxy.planets.get_mut(&extra_pid) {
            pl.owner_polity = Some(a.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 420;
            pl.dev.economy.shortage_tags = vec!["缺粮".into(), "缺电".into()];
            pl.dev.economy.household_wage_income = Milli::from_int(1_250);
            pl.dev.economy.corporate_profit_total = Milli::from_int(840);
        }
        if let Some(sys) = w.galaxy.systems.get_mut(&extra_sys) {
            sys.blockaded_days = 4;
        }
        {
            let book = ensure_mob_book(&mut w, &a);
            book.tax_bp = 1_800;
            let p_cap = book.policy.planets.entry(cap_pid.clone()).or_default();
            p_cap.baseline_real_pp = 0; // exercises dynamic baseline_pp computation
            p_cap.fatigue_bp = 1_400;
            let p_extra = book.policy.planets.entry(extra_pid.clone()).or_default();
            p_extra.baseline_real_pp = 6_500;
            p_extra.fatigue_bp = 4_200;
            p_extra.monthly_casualties = 120;
        }

        let mut candidate_plans: Vec<Plan> = presets().to_vec();
        candidate_plans.push(Plan {
            mode: "war".into(),
            rates: [2_800, 3_200, 150, 750, 2_200, 1_100, 1_000, 500],
            security: Milli::from_int(80),
            defense_credit: true,
        });

        let verify_against_per_planet = |world_ref: &WorldV2, plans: &[Plan]| {
            let batched = preview_plans_batch(world_ref, &a, plans);
            let pol = &world_ref.polities[&a];
            let book_opt = world_ref.ledger.mobilization.get(&a);
            let cur_payroll_bp = book_opt.map_or(0, |bk| bk.tax_bp as i64);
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
            let cur_security = book_opt.map_or(Milli::ZERO, |bk| bk.policy.active.security);
            let war = pol
                .diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }));
            let cur_mode = book_opt.map_or("peace", |bk| bk.policy.active.mode.as_str());
            let op_planets: Vec<&PlanetNode> = world_ref
                .galaxy
                .planets
                .values()
                .filter(|pl| {
                    pl.owner_polity.as_deref() == Some(a.as_str())
                        && pl.stage == ColonizationStage::Operational
                })
                .collect();
            let mut total_wages = Milli::ZERO;
            let mut total_corp_profit = Milli::ZERO;
            for pl in &op_planets {
                total_wages += pl.dev.economy.household_wage_income;
                total_corp_profit += pl.dev.economy.corporate_profit_total.max(Milli::ZERO);
            }
            let cur_recurring = crate::v2::public_finance::recurring_expense(world_ref, pol);
            let cur_treasury_net = pol.last_monthly_tax_revenue - cur_recurring;
            let cur_after_tax_profit = total_corp_profit.mul_bp_floor((10_000 - cur_corp_bp).max(0));

            let per_planet: Vec<Vec<(i64, Milli)>> = op_planets
                .iter()
                .map(|pl| {
                    let cur_p = book_opt
                        .and_then(|bk| bk.policy.planets.get(&pl.id))
                        .cloned()
                        .unwrap_or_default();
                    let baseline_pp = if cur_p.baseline_real_pp > 0 {
                        cur_p.baseline_real_pp
                    } else {
                        compute_real_pp(world_ref, &a, pl, cur_payroll_bp.min(1_500))
                    };
                    let cur_eval = evaluate_planet_burden_and_step(
                        world_ref,
                        &a,
                        pl,
                        cur_payroll_bp,
                        baseline_pp,
                        cur_p.monthly_casualties,
                        cur_p.fatigue_bp,
                        war,
                        cur_mode,
                    );
                    plans
                        .iter()
                        .map(|plan| {
                            let new_eval = evaluate_planet_burden_and_step(
                                world_ref,
                                &a,
                                pl,
                                i64::from(plan.rates[1]),
                                baseline_pp,
                                cur_p.monthly_casualties,
                                cur_p.fatigue_bp,
                                war,
                                &plan.mode,
                            );
                            (
                                new_eval.next_fatigue_bp - cur_eval.next_fatigue_bp,
                                new_eval.need,
                            )
                        })
                        .collect()
                })
                .collect();

            let expected: Vec<PolicyPreview> = plans
                .iter()
                .enumerate()
                .map(|(plan_idx, plan)| {
                    let mut max_fatigue_delta_bp = 0i64;
                    let mut projected_security_need = Milli::ZERO;
                    for pl_vec in &per_planet {
                        let (delta, need) = pl_vec[plan_idx];
                        if delta.abs() > max_fatigue_delta_bp.abs() {
                            max_fatigue_delta_bp = delta;
                        }
                        projected_security_need += need;
                    }
                    let corp_tax_delta =
                        total_corp_profit.mul_bp_floor(i64::from(plan.rates[0]) - cur_corp_bp);
                    let payroll_tax_delta =
                        total_wages.mul_bp_floor(i64::from(plan.rates[1]) - cur_payroll_bp);
                    let security_delta = plan.security.min(projected_security_need)
                        - cur_security.min(projected_security_need);
                    let treasury_net_delta = corp_tax_delta + payroll_tax_delta - security_delta;
                    let projected_treasury_net = cur_treasury_net + treasury_net_delta;
                    let corp_profit_delta = -corp_tax_delta;
                    let projected_corp_profit =
                        (cur_after_tax_profit + corp_profit_delta).max(Milli::ZERO);
                    let idx_eval = crate::v2::policy_host::eval_world_lua_policy(
                        world_ref,
                        "governance/court_and_policy.lua",
                        "evaluate_policy_planet",
                        &serde_json::json!({
                            "op": "preview_indices",
                            "cur_raw_bp": cur_raw_bp,
                            "new_raw_bp": i64::from(plan.rates[2]),
                            "cur_alloy_bp": cur_alloy_bp,
                            "new_alloy_bp": i64::from(plan.rates[3]),
                            "cur_goods_bp": cur_goods_bp,
                            "new_goods_bp": i64::from(plan.rates[4]),
                            "cur_parts_bp": cur_parts_bp,
                            "new_parts_bp": i64::from(plan.rates[5]),
                        }),
                    )
                    .unwrap_or_default();
                    PolicyPreview {
                        mode: plan.mode.clone(),
                        projected_treasury_net,
                        treasury_net_delta,
                        projected_corp_profit,
                        corp_profit_delta,
                        ship_cost_delta_bp: idx_eval
                            .get("ship_cost_delta_bp")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0),
                        living_price_delta_bp: idx_eval
                            .get("living_price_delta_bp")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0),
                        projected_max_fatigue_delta_bp: max_fatigue_delta_bp,
                        projected_security_need,
                    }
                })
                .collect();

            assert_eq!(batched, expected);
        };

        // Check peacetime parity.
        verify_against_per_planet(&w, &candidate_plans);

        // Check wartime parity with active mobilization policy.
        super::super::military::set_diplomacy(&mut w, &a, &b, "declare_war").unwrap();
        ensure_mob_book(&mut w, &a).policy.active.mode = "mobilization".into();
        verify_against_per_planet(&w, &candidate_plans);
    }
}
