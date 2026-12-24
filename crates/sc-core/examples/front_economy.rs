//! Reproducible 7-polity real invasion & war-tempo economy harness on `border-seven` (128 stars, 7 polities).
//!
//! Usage:
//!   cargo run -p sc-core --example front_economy -- [months=24] [mode=forward] [prelude_months=12]
//!
//! Modes:
//!   forward           - Nearest border pair (a -> b) war after shared peaceful expansion prelude
//!   reverse           - Same border pair swapped (b -> a)
//!   control           - No forced declaration on (a, b); other AI polities act normally
//!   peace             - Independent zero-war baseline (no polity at war)
//!   tempo_peace       - War-tempo comparison: zero-war baseline (recommended months=36)
//!   tempo_short       - War-tempo comparison: annual 3-month short expeditions (respecting 36m truces)
//!   tempo_total       - War-tempo comparison: sustained total mobilization war ("war" policy)
//!   tempo_long_supply - War-tempo comparison: war against the farthest polity (long supply line)
//!   tempo_recovery    - War-tempo comparison: war for first half, then peace & post-war recovery
//!
//! Strictly ZERO forced occupation, ZERO subsidies, ZERO fake ships; daily `verify_invariants()`.

use sc_core::{
    milli::Milli,
    v2::{
        ai::V2AiWeights,
        banking,
        engine::{new_world_v2, step_day_v2},
        military, policy,
        types::*,
    },
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug, Clone)]
struct PairStats {
    declarer: String,
    defender: String,
    start_day: u64,
    end_day: Option<u64>,
    initiator_goal: String,
    defender_goal: String,
    incursion_days_a_to_b: u64,
    incursion_days_b_to_a: u64,
    occupations_by_a: u64,
    occupations_by_b: u64,
    liberations_by_a: u64,
    liberations_by_b: u64,
    battles: u64,
    crew_lost_a: i64,
    crew_lost_b: i64,
}

#[derive(Default, Debug, Clone)]
struct PolityAudit {
    start_systems: usize,
    start_treasury: Milli,
    min_treasury: Milli,
    max_bonds: Milli,
    max_loans: Milli,
    peak_defense_limit: Milli,
    peak_defense_reason: String,
    peak_support_bp: i64,
    max_fatigue_bp: i64,
    unrest_events: u64,
    shortage_planet_months: u64,
    cumulative_tax: Milli,
    cumulative_security: Milli,
}

fn peace_weights() -> V2AiWeights {
    V2AiWeights {
        war_strength_ratio_bp: 1_000_000,
        ..V2AiWeights::default()
    }
}

fn border_hop_distance(w: &WorldV2, a: &str, b: &str) -> Option<(usize, usize)> {
    let a_sys: Vec<&str> = w
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(a))
        .map(|s| s.id.as_str())
        .collect();
    let b_sys: Vec<&str> = w
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(b))
        .map(|s| s.id.as_str())
        .collect();
    let mut best_border = usize::MAX;
    for sa in &a_sys {
        for sb in &b_sys {
            if let Some(path) = military::find_system_route(w, sa, sb, None) {
                best_border = best_border.min(path.len().saturating_sub(1));
            }
        }
    }
    let cap_hops = military::find_system_route(
        w,
        &w.polities[a].capital_system_id,
        &w.polities[b].capital_system_id,
        None,
    )?
    .len()
    .saturating_sub(1);
    if best_border == usize::MAX {
        None
    } else {
        Some((best_border, cap_hops))
    }
}

fn has_warships_in_enemy_space(w: &WorldV2, attacker: &str, victim: &str) -> bool {
    w.polities.get(attacker).is_some_and(|p| {
        p.fleets.values().any(|f| {
            f.owner_house.is_none()
                && w.galaxy
                    .systems
                    .get(&f.system_id)
                    .is_some_and(|s| s.owner_polity.as_deref() == Some(victim))
                && f.ship_ids.iter().any(|sid| {
                    w.assets.ships.get(sid).is_some_and(|s| {
                        s.hp_milli > 0 && military::is_warship(s.specs.hull_class)
                    })
                })
        })
    })
}

fn main() {
    let months = std::env::args()
        .nth(1)
        .map(|x| x.parse::<u64>().unwrap())
        .unwrap_or(24);
    let mode = std::env::args().nth(2).unwrap_or_else(|| "forward".into());
    let prelude_months = std::env::args()
        .nth(3)
        .map(|x| x.parse::<u64>().unwrap())
        .unwrap_or(12);

    let mut w = new_world_v2(
        "front".into(),
        &GalaxySpec {
            map_seed: "border-seven".into(),
            system_count: 128,
            empire_count: 7,
            use_static_test_map: false,
        },
        "王室".into(),
        "船厂".into(),
        true,
        true,
        V2RulesConfig::default(),
    )
    .unwrap();
    assert_eq!(w.polities.len(), 7, "must keep 7-polity cap");

    // 1. Shared peaceful expansion prelude (identical across all modes so comparisons are exact).
    // All 7 polities legitimately survey, claim border systems, build fleets, and establish real borders.
    let prelude_w = peace_weights();
    for _ in 0..(prelude_months * DAYS_PER_MONTH_V2) {
        step_day_v2(&mut w, &prelude_w).unwrap();
        w.ledger.verify_invariants().unwrap();
        if w.game_over_reason.is_some() {
            break;
        }
    }

    // 2. Rank all polity pairs by actual owned-border hyperlane hop distance at prelude end.
    let mut ranked_pairs: Vec<(usize, usize, String, String)> = Vec::new();
    let pids: Vec<String> = w.polities.keys().cloned().collect();
    for (idx, p1) in pids.iter().enumerate() {
        for p2 in pids.iter().skip(idx + 1) {
            if let Some((bh, ch)) = border_hop_distance(&w, p1, p2) {
                ranked_pairs.push((bh, ch, p1.clone(), p2.clone()));
            }
        }
    }
    ranked_pairs.sort();
    eprintln!(
        "=== PRELUDE COMPLETE (day={}, month={}) BORDER HOP DISTANCES ===",
        w.clock.day,
        w.clock.month_index()
    );
    for (bh, ch, p1, p2) in ranked_pairs.iter().take(7) {
        eprintln!("  {p1} <-> {p2}: border_hops={bh}, capital_hops={ch}");
    }

    let (nearest_bh, nearest_ch, mut a, mut b) = ranked_pairs[0].clone();
    let (_, far_ch, _, far_b) = ranked_pairs
        .iter()
        .filter(|(_, _, p1, p2)| p1 == &a || p2 == &a)
        .max_by_key(|(bh, ch, _, _)| (*bh, *ch))
        .map(|(bh, ch, p1, p2)| {
            let other = if p1 == &a { p2.clone() } else { p1.clone() };
            (*bh, *ch, a.clone(), other)
        })
        .unwrap_or((nearest_bh, nearest_ch, a.clone(), b.clone()));

    if mode == "reverse" {
        std::mem::swap(&mut a, &mut b);
    } else if mode == "tempo_long_supply" {
        b = far_b;
    }

    // Neighbor list for `tempo_short` (annual 3-month short expeditions respecting 36-month truce).
    let mut short_targets: Vec<String> = pids
        .iter()
        .filter(|id| **id != a)
        .filter_map(|id| border_hop_distance(&w, &a, id).map(|(bh, ch)| (bh, ch, id.clone())))
        .collect::<Vec<_>>()
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(_, _, id)| id)
        .collect();
    if short_targets.is_empty() {
        short_targets.push(b.clone());
    }
    let mut short_war_active: Option<(String, u64)> = None;
    let mut short_target_idx = 0usize;

    let initial_bh = border_hop_distance(&w, &a, &b).unwrap_or((nearest_bh, far_ch));
    eprintln!(
        "mode={mode} months={months} prelude_months={prelude_months} designated_pair=({a} -> {b}) border_hops={} cap_hops={}",
        initial_bh.0, initial_bh.1
    );

    // 3. Initialize designated war / economic policy according to scenario mode.
    match mode.as_str() {
        "forward" | "reverse" | "tempo_long_supply" | "tempo_recovery" => {
            military::set_diplomacy(&mut w, &a, &b, "declare_war").unwrap();
        }
        "tempo_total" => {
            military::set_diplomacy(&mut w, &a, &b, "declare_war").unwrap();
            policy::schedule(&mut w, &a, "war", None, Milli::from_int(80), true).unwrap();
            policy::schedule(&mut w, &b, "war", None, Milli::from_int(80), true).unwrap();
        }
        "tempo_short" => {
            let first = short_targets[0].clone();
            military::set_diplomacy(&mut w, &a, &first, "declare_war").unwrap();
            short_war_active = Some((first, 0));
            short_target_idx = 1;
        }
        "control" | "peace" | "tempo_peace" => {}
        other => panic!("unknown mode: {other}"),
    }

    let step_weights = match mode.as_str() {
        "peace" | "tempo_peace" | "tempo_short" | "tempo_total" | "tempo_long_supply"
        | "tempo_recovery" => peace_weights(),
        _ => V2AiWeights::default(),
    };

    // 4. Tracking structures for full audit.
    let mut audits: BTreeMap<String, PolityAudit> = BTreeMap::new();
    for id in &pids {
        let bal = w.ledger.balance(&AccountId::Polity(id.clone()));
        let start_sys = w
            .galaxy
            .systems
            .values()
            .filter(|s| s.owner_polity.as_deref() == Some(id.as_str()))
            .count();
        audits.insert(
            id.clone(),
            PolityAudit {
                start_systems: start_sys,
                start_treasury: bal,
                min_treasury: bal,
                peak_defense_reason: banking::defense_credit_status(&w, id).1,
                ..Default::default()
            },
        );
    }

    let mut pair_stats: BTreeMap<String, PairStats> = BTreeMap::new();
    let mut prev_occ: BTreeMap<String, (Option<String>, Option<String>)> = w
        .galaxy
        .systems
        .iter()
        .map(|(sid, s)| (sid.clone(), (s.owner_polity.clone(), s.occupied_by.clone())))
        .collect();
    let mut prev_routes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut route_logs: Vec<String> = Vec::new();
    let mut seen_battles: BTreeSet<String> = w.battle_reports.iter().map(|r| r.id.clone()).collect();
    let mut total_occ_events: u64 = 0;
    let mut total_lib_events: u64 = 0;

    let start_day = w.clock.day;
    let recovery_peace_day = (months / 2) * DAYS_PER_MONTH_V2;

    println!(
        "month,polity,role,war,incursion_a_to_b,incursion_b_to_a,treasury,tax,expense,bonds,loans,overdue,def_credit_drawn,def_credit_limit,ships,pop,shortage_planets,occupied_own,occupied_enemy,support_bp,max_fatigue_bp,unrest_events,birth_deficit,security,war_goal"
    );

    for day in 0..=months * DAYS_PER_MONTH_V2 {
        // Monthly telemetry snapshot
        if day % DAYS_PER_MONTH_V2 == 0 {
            let m = day / DAYS_PER_MONTH_V2;
            // Record monthly audit aggregates for all 7 polities
            for id in &pids {
                let p = &w.polities[id];
                let rep = policy::report(&w, id);
                let aud = audits.get_mut(id).unwrap();
                aud.cumulative_tax += p.last_monthly_tax_revenue;
                let sec_paid = rep
                    .state
                    .planets
                    .values()
                    .fold(Milli::ZERO, |acc, v| acc + v.paid);
                aud.cumulative_security += sec_paid;
                let max_fat = rep
                    .state
                    .planets
                    .values()
                    .map(|v| v.fatigue_bp)
                    .max()
                    .unwrap_or(0);
                aud.max_fatigue_bp = aud.max_fatigue_bp.max(max_fat);
                let unrest_now = rep
                    .state
                    .planets
                    .values()
                    .filter(|v| v.unrest)
                    .count() as u64;
                aud.unrest_events += unrest_now;
                let shortage_n = w
                    .galaxy
                    .planets
                    .values()
                    .filter(|pl| {
                        pl.owner_polity.as_deref() == Some(id.as_str())
                            && !pl.dev.economy.shortage_tags.is_empty()
                    })
                    .count() as u64;
                aud.shortage_planet_months += shortage_n;
            }

            let designated_key = canonical_war_key(&a, &b);
            let ps = pair_stats.get(&designated_key).cloned().unwrap_or_default();
            let (inc_ab, inc_ba) = if a <= b {
                (ps.incursion_days_a_to_b, ps.incursion_days_b_to_a)
            } else {
                (ps.incursion_days_b_to_a, ps.incursion_days_a_to_b)
            };

            for (id, other, side) in [(&a, &b, "attacker"), (&b, &a, "defender")] {
                let p = &w.polities[id];
                let loan = banking::view(
                    &w,
                    &Seat::Lord {
                        polity_id: id.clone(),
                    },
                )
                .unwrap();
                let planets: Vec<&PlanetNode> = w
                    .galaxy
                    .planets
                    .values()
                    .filter(|pl| pl.owner_polity.as_ref() == Some(id))
                    .collect();
                let rep = policy::report(&w, id);
                let fatigue = rep
                    .state
                    .planets
                    .values()
                    .map(|x| x.fatigue_bp)
                    .max()
                    .unwrap_or(0);
                let security = rep
                    .state
                    .planets
                    .values()
                    .fold(Milli::ZERO, |acc, x| acc + x.paid)
                    .to_f64();
                let birth_def: i64 = rep
                    .state
                    .planets
                    .values()
                    .map(|x| x.cumulative_birth_deficit)
                    .sum();
                let occ_own = w
                    .galaxy
                    .systems
                    .values()
                    .filter(|s| {
                        s.owner_polity.as_ref() == Some(id) && s.occupied_by.as_ref() == Some(other)
                    })
                    .count();
                let occ_enemy = w
                    .galaxy
                    .systems
                    .values()
                    .filter(|s| {
                        s.owner_polity.as_ref() == Some(other) && s.occupied_by.as_ref() == Some(id)
                    })
                    .count();
                let war_goal = w
                    .ledger
                    .wars
                    .get(&designated_key)
                    .map(|wr| {
                        if wr.initiator == *id {
                            format!("{:?}", wr.initiator_goal)
                        } else {
                            format!("{:?}", wr.defender_goal)
                        }
                    })
                    .unwrap_or_else(|| "None".into());
                let ships: usize = p.fleets.values().map(|f| f.ship_ids.len()).sum();
                let pop: i64 = planets.iter().map(|pl| pl.population).sum();
                let shortages = planets
                    .iter()
                    .filter(|pl| !pl.dev.economy.shortage_tags.is_empty())
                    .count();
                println!(
                    "{m},{id},{side},{},{inc_ab},{inc_ba},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{ships},{pop},{shortages},{occ_own},{occ_enemy},{},{fatigue},{},{birth_def},{security:.3},{war_goal}",
                    matches!(p.diplomacy.get(other), Some(DiplomaticState::War { .. })),
                    w.ledger.balance(&AccountId::Polity(id.clone())).to_f64(),
                    p.last_monthly_tax_revenue.to_f64(),
                    p.last_monthly_expense.to_f64(),
                    p.war_bonds_issued.to_f64(),
                    loan.principal.to_f64(),
                    loan.overdue.to_f64(),
                    rep.defense_credit_drawn.to_f64(),
                    rep.defense_limit.to_f64(),
                    rep.support_bp,
                    audits[id].unrest_events,
                );
            }
        }

        if day == months * DAYS_PER_MONTH_V2 || w.game_over_reason.is_some() {
            break;
        }

        // Scenario-specific tempo schedules (strictly legal commands only).
        if mode == "tempo_short" {
            if let Some((ref enemy, started)) = short_war_active.clone() {
                if day >= started + 3 * DAYS_PER_MONTH_V2 {
                    let _ = military::set_diplomacy(&mut w, &a, enemy, "offer_peace");
                    short_war_active = None;
                }
            } else if day > 0 && day % (12 * DAYS_PER_MONTH_V2) == 0 {
                let candidate = short_targets[short_target_idx % short_targets.len()].clone();
                short_target_idx += 1;
                if military::set_diplomacy(&mut w, &a, &candidate, "declare_war").is_ok() {
                    short_war_active = Some((candidate, day));
                }
            }
        } else if mode == "tempo_total" && day % DAYS_PER_MONTH_V2 == 1 {
            // Keep attacker locked in 3-year total mobilization ("war" economic policy) throughout the
            // 36-month window so we measure true sustained total-mobilization fiscal & demographic cost.
            let _ = policy::schedule(&mut w, &a, "war", None, Milli::from_int(80), true);
        } else if mode == "tempo_recovery" && day == recovery_peace_day {
            let _ = military::set_diplomacy(&mut w, &a, &b, "offer_peace");
            let _ = policy::schedule(&mut w, &a, "peace", None, Milli::ZERO, false);
            let _ = policy::schedule(&mut w, &b, "peace", None, Milli::ZERO, false);
        }

        step_day_v2(&mut w, &step_weights).unwrap();
        w.ledger.verify_invariants().unwrap();

        // Peace baseline hard check: zero wars across all 7 polities.
        if mode == "peace" || mode == "tempo_peace" {
            assert!(
                w.ledger.wars.is_empty(),
                "peace baseline must have ZERO active wars, found {:?}",
                w.ledger.wars.keys().collect::<Vec<_>>()
            );
        }

        // Track every active warring pair across all 7 polities.
        let mut active_keys_today: BTreeSet<String> = BTreeSet::new();
        for (i_idx, p1) in pids.iter().enumerate() {
            for p2 in pids.iter().skip(i_idx + 1) {
                if !matches!(
                    w.polities[p1].diplomacy.get(p2),
                    Some(DiplomaticState::War { .. })
                ) {
                    continue;
                }
                let key = canonical_war_key(p1, p2);
                active_keys_today.insert(key.clone());
                let wr_opt = w.ledger.wars.get(&key);
                let entry = pair_stats.entry(key.clone()).or_insert_with(|| PairStats {
                    declarer: wr_opt
                        .map(|r| r.initiator.clone())
                        .unwrap_or_else(|| p1.clone()),
                    defender: wr_opt
                        .map(|r| r.defender.clone())
                        .unwrap_or_else(|| p2.clone()),
                    start_day: wr_opt.map(|r| r.start_day).unwrap_or(w.clock.day),
                    ..Default::default()
                });
                if let Some(wr) = wr_opt {
                    entry.initiator_goal = format!("{:?}", wr.initiator_goal);
                    entry.defender_goal = format!("{:?}", wr.defender_goal);
                }
                if has_warships_in_enemy_space(&w, p1, p2) {
                    entry.incursion_days_a_to_b += 1;
                }
                if has_warships_in_enemy_space(&w, p2, p1) {
                    entry.incursion_days_b_to_a += 1;
                }
            }
        }
        for (key, ps) in &mut pair_stats {
            if ps.end_day.is_none() && !active_keys_today.contains(key) {
                ps.end_day = Some(w.clock.day);
            }
        }

        // Track occupation, liberation & peace-annexation transitions across ALL systems.
        for (sid, sys) in &w.galaxy.systems {
            let (old_owner, old_occ) = prev_occ.get(sid).cloned().unwrap_or((None, None));
            let now_owner = sys.owner_polity.clone();
            let now_occ = sys.occupied_by.clone();
            if old_occ != now_occ || old_owner != now_owner {
                if old_owner != now_owner {
                    if let (Some(from_p), Some(to_p)) = (&old_owner, &now_owner) {
                        if route_logs.len() < 40 {
                            route_logs.push(format!(
                                "D{} ANNEX sys={} from={} to={}",
                                w.clock.day, sid, from_p, to_p
                            ));
                        }
                    }
                } else if let Some(ref owner) = now_owner {
                    match (&old_occ, &now_occ) {
                        (None, Some(occ)) => {
                            total_occ_events += 1;
                            let key = canonical_war_key(owner, occ);
                            if let Some(ps) = pair_stats.get_mut(&key) {
                                if occ < owner {
                                    ps.occupations_by_a += 1;
                                } else {
                                    ps.occupations_by_b += 1;
                                }
                            }
                            if route_logs.len() < 40 {
                                route_logs.push(format!(
                                    "D{} OCCUPY sys={} owner={} by={}",
                                    w.clock.day, sid, owner, occ
                                ));
                            }
                        }
                        (Some(prev_occ_id), None) => {
                            total_lib_events += 1;
                            let key = canonical_war_key(owner, prev_occ_id);
                            if let Some(ps) = pair_stats.get_mut(&key) {
                                if owner < prev_occ_id {
                                    ps.liberations_by_a += 1;
                                } else {
                                    ps.liberations_by_b += 1;
                                }
                            }
                            if route_logs.len() < 40 {
                                route_logs.push(format!(
                                    "D{} LIBERATE sys={} owner={} from={}",
                                    w.clock.day, sid, owner, prev_occ_id
                                ));
                            }
                        }
                        _ => {}
                    }
                }
                prev_occ.insert(sid.clone(), (now_owner, now_occ));
            }
        }

        // Track new battle reports.
        for rep in &w.battle_reports {
            if seen_battles.insert(rep.id.clone()) {
                let key = canonical_war_key(&rep.attacker_polity, &rep.defender_polity);
                if let Some(ps) = pair_stats.get_mut(&key) {
                    ps.battles += 1;
                    if rep.attacker_polity <= rep.defender_polity {
                        ps.crew_lost_a += rep.attacker_crew_lost;
                        ps.crew_lost_b += rep.defender_crew_lost;
                    } else {
                        ps.crew_lost_a += rep.defender_crew_lost;
                        ps.crew_lost_b += rep.attacker_crew_lost;
                    }
                }
            }
        }

        // Track wartime fleet route dispatches (bounded sample for audit).
        for id in &pids {
            let at_war = w.polities[id]
                .diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }));
            if !at_war {
                continue;
            }
            for f in w.polities[id].fleets.values() {
                if f.owner_house.is_some() || f.route.is_empty() {
                    continue;
                }
                let prev = prev_routes.get(&f.id);
                if prev.is_none_or(|r| r.last() != f.route.last()) {
                    if route_logs.len() < 40 {
                        let dest = f.route.last().cloned().unwrap_or_default();
                        let min_fuel = f
                            .ship_ids
                            .iter()
                            .filter_map(|sid| w.assets.ships.get(sid))
                            .map(|s| s.fuel_ratio_bp)
                            .min()
                            .unwrap_or(0);
                        route_logs.push(format!(
                            "D{} ROUTE {} {} {} -> {} (hops={}, ships={}, min_fuel={}bp)",
                            w.clock.day,
                            id,
                            f.id,
                            f.system_id,
                            dest,
                            f.route.len(),
                            f.ship_ids.len(),
                            min_fuel
                        ));
                    }
                    prev_routes.insert(f.id.clone(), f.route.clone());
                }
            }
        }

        // Track daily treasury/loan/defense-credit peaks across all 7 polities.
        for id in &pids {
            let bal = w.ledger.balance(&AccountId::Polity(id.clone()));
            let loan = banking::view(
                &w,
                &Seat::Lord {
                    polity_id: id.clone(),
                },
            )
            .unwrap();
            let (def_lim, def_reason) = banking::defense_credit_status(&w, id);
            let sup = policy::support_bp(&w, id);
            let aud = audits.get_mut(id).unwrap();
            if bal < aud.min_treasury {
                aud.min_treasury = bal;
            }
            if w.polities[id].war_bonds_issued > aud.max_bonds {
                aud.max_bonds = w.polities[id].war_bonds_issued;
            }
            if loan.principal > aud.max_loans {
                aud.max_loans = loan.principal;
            }
            if def_lim > aud.peak_defense_limit {
                aud.peak_defense_limit = def_lim;
                aud.peak_defense_reason = def_reason;
            }
            if sup > aud.peak_support_bp {
                aud.peak_support_bp = sup;
            }
        }
    }

    // 5. Structured audit summary on stderr.
    eprintln!(
        "=== AUDIT SUMMARY mode={mode} elapsed_days={} end={:?} occ_events={total_occ_events} lib_events={total_lib_events} ===",
        w.clock.day - start_day,
        w.game_over_reason
    );
    eprintln!("--- WARRING PAIRS ({}) ---", pair_stats.len());
    for (key, ps) in &pair_stats {
        let mut parts = key.split("::");
        let p1 = parts.next().unwrap_or("");
        let p2 = parts.next().unwrap_or("");
        let mut invaders = Vec::new();
        if ps.incursion_days_a_to_b > 0 {
            invaders.push(p1);
        }
        if ps.incursion_days_b_to_a > 0 {
            invaders.push(p2);
        }
        eprintln!(
            "  pair={key} declarer={} defender={} start={} end={:?} goals=({}/{}) inc=({}->{}: {}d, {}->{}: {}d) actual_invaders={:?} occ=({}/{}) lib=({}/{}) battles={} crew_lost=({}/{})",
            ps.declarer,
            ps.defender,
            ps.start_day,
            ps.end_day,
            ps.initiator_goal,
            ps.defender_goal,
            p1,
            p2,
            ps.incursion_days_a_to_b,
            p2,
            p1,
            ps.incursion_days_b_to_a,
            invaders,
            ps.occupations_by_a,
            ps.occupations_by_b,
            ps.liberations_by_a,
            ps.liberations_by_b,
            ps.battles,
            ps.crew_lost_a,
            ps.crew_lost_b,
        );
    }
    eprintln!("--- PER-POLITY FISCAL, CREDIT & TERRITORY AUDIT ---");
    for id in &pids {
        let aud = &audits[id];
        let end_bal = w.ledger.balance(&AccountId::Polity(id.clone()));
        let end_sys = w
            .galaxy
            .systems
            .values()
            .filter(|s| s.owner_polity.as_deref() == Some(id.as_str()))
            .count();
        let (drawn, draws) = banking::defense_credit_stats(&w, id);
        let (end_lim, end_reason) = banking::defense_credit_status(&w, id);
        let rep = policy::report(&w, id);
        let cas: i64 = rep.state.planets.values().map(|v| v.cumulative_casualties).sum();
        let end_fat: i64 = rep
            .state
            .planets
            .values()
            .map(|v| v.fatigue_bp)
            .max()
            .unwrap_or(0);
        let bdef: i64 = rep
            .state
            .planets
            .values()
            .map(|v| v.cumulative_birth_deficit)
            .sum();
        let loan = banking::view(
            &w,
            &Seat::Lord {
                polity_id: id.clone(),
            },
        )
        .unwrap();
        eprintln!(
            "  {id}: sys={}->{} ({:+}) cash={:.1}->{:.1}(min={:.1}) cum_tax={:.1} max_bonds={:.1} max_loan={:.1} overdue={:.1} def_credit(peak_lim={:.1} end_lim={:.1} drawn={:.1} x{} reason='{}') peak_sup={} fat(max={} end={}) unrest={} cas={} bdef={} sec={:.1}",
            aud.start_systems,
            end_sys,
            end_sys as i64 - aud.start_systems as i64,
            aud.start_treasury.to_f64(),
            end_bal.to_f64(),
            aud.min_treasury.to_f64(),
            aud.cumulative_tax.to_f64(),
            aud.max_bonds.to_f64(),
            aud.max_loans.to_f64(),
            loan.overdue.to_f64(),
            aud.peak_defense_limit.to_f64(),
            end_lim.to_f64(),
            drawn.to_f64(),
            draws,
            if aud.peak_defense_limit > Milli::ZERO {
                &aud.peak_defense_reason
            } else {
                &end_reason
            },
            aud.peak_support_bp,
            aud.max_fatigue_bp,
            end_fat,
            aud.unrest_events,
            cas,
            bdef,
            aud.cumulative_security.to_f64(),
        );
    }
    if !route_logs.is_empty() {
        eprintln!("--- SAMPLE ROUTES / OCCUPATIONS / LIBERATIONS ({}) ---", route_logs.len());
        for l in &route_logs {
            eprintln!("  {l}");
        }
    }
}
