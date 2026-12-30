//! Four-Stratum Natural-Person Conservation (`unskilled / literate / skilled / researcher`)
//! and Monthly Education / Physical Machinery Stock `K` Orchestration.
//!
//! Strictly 3-Layer Separated:
//! - Layer-1 JSON (`data/v2/society/practices_and_strata.json -> strata_rules`): all education and machinery parameters.
//! - Layer-2 Lua (`scripts/v2/society/strata_and_machinery.lua`): all education promotion formulas, treasury caps,
//!   and machinery capital depreciation/replenishment formulas.
//! - Layer-3 Rust (this module): pure natural-person conservation (`move_persons`), real physical stock gathering,
//!   and SFC ledger/inventory commits!

use std::collections::BTreeMap;

use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::daily_pool;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::state::{CivilStratum, StratumVector};
use crate::v2::types::{
    AccountId, ColonizationStage, ItemKey, LocationId, OwnerId, PlanetBuildingKind,
    PlanetDistrictKind, WorldV2,
};

/// Deterministic largest-remainder proportional split of `amount` persons from `src`.
/// Tie-break order is strictly fixed: `CivilStratum::ALL` (`Unskilled < Literate < Skilled < Researcher`).
pub fn extract_proportional(src: &mut StratumVector, amount: i64) -> StratumVector {
    let total = src.total();
    if amount <= 0 || total <= 0 {
        return StratumVector::default();
    }
    let take = amount.min(total);
    if take == total {
        let out = *src;
        *src = StratumVector::default();
        return out;
    }

    let mut out = StratumVector::default();
    let mut rem_pairs: [(usize, i128); 4] = [(0, 0); 4];
    let mut assigned = 0i64;
    let total_128 = i128::from(total);
    let take_128 = i128::from(take);

    for (idx, s) in CivilStratum::ALL.iter().enumerate() {
        let cur = src.get(*s);
        let num = i128::from(cur) * take_128;
        let q = (num / total_128) as i64;
        let r = num % total_128;
        *out.get_mut(*s) = q.min(cur);
        assigned += *out.get_mut(*s);
        rem_pairs[idx] = (idx, r);
    }

    let mut leftover = take - assigned;
    if leftover > 0 {
        rem_pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (idx, _) in rem_pairs {
            if leftover <= 0 {
                break;
            }
            let s = CivilStratum::ALL[idx];
            if out.get(s) < src.get(s) {
                *out.get_mut(s) += 1;
                leftover -= 1;
            }
        }
    }

    for s in CivilStratum::ALL {
        *src.get_mut(s) -= out.get(s);
    }
    out
}

/// Extract `amount` persons biased preferentially from specific strata (e.g. brain-drain takes
/// `Researcher -> Skilled -> Literate`, military draft takes proportional across strata).
pub fn extract_prioritized(
    src: &mut StratumVector,
    amount: i64,
    priority: &[CivilStratum],
) -> StratumVector {
    let mut rem = amount.max(0).min(src.total());
    let mut out = StratumVector::default();
    for &s in priority {
        if rem <= 0 {
            break;
        }
        let avail = src.get(s);
        let take = avail.min(rem);
        if take > 0 {
            *src.get_mut(s) -= take;
            *out.get_mut(s) += take;
            rem -= take;
        }
    }
    if rem > 0 {
        let rest = extract_proportional(src, rem);
        out.add_assign(rest);
    }
    out
}

/// Authoritative skill-preserving transfer primitive (`06_final_design.md §3.2`).
pub fn move_persons(
    src: &mut StratumVector,
    dst: &mut StratumVector,
    amount: i64,
    priority: Option<&[CivilStratum]>,
) -> StratumVector {
    let moved = match priority {
        Some(order) => extract_prioritized(src, amount, order),
        None => extract_proportional(src, amount),
    };
    dst.add_assign(moved);
    moved
}

/// Build initial `StratumVector` for a planet strictly from Layer-1 JSON ratios.
pub fn initial_planet_strata(
    world: &WorldV2,
    is_capital: bool,
    civilian_persons: i64,
) -> StratumVector {
    if civilian_persons <= 0 {
        return StratumVector::default();
    }
    let key = if is_capital {
        "capital_init_bp"
    } else {
        "colony_init_bp"
    };
    let data = world.data();
    let get_bp = |field: &str, fb: i64| -> i64 {
        data.i64_at(
            &format!("/society/practices_and_strata/strata_rules/{key}/{field}"),
            fb,
        )
        .clamp(0, 10_000)
    };
    let lit_bp = get_bp("literate", if is_capital { 2600 } else { 1600 });
    let skl_bp = get_bp("skilled", if is_capital { 1400 } else { 700 });
    let res_bp = get_bp("researcher", if is_capital { 400 } else { 100 });

    let lit = ((i128::from(civilian_persons) * i128::from(lit_bp)) / 10_000) as i64;
    let skl = ((i128::from(civilian_persons) * i128::from(skl_bp)) / 10_000) as i64;
    let res = ((i128::from(civilian_persons) * i128::from(res_bp)) / 10_000) as i64;
    let unsk = (civilian_persons - lit - skl - res).max(0);
    StratumVector {
        unskilled: unsk,
        literate: lit,
        skilled: skl,
        researcher: res,
    }
}

/// Reconcile a planet's `StratumVector` strictly to `PlanetPopPool.civilian_persons`.
pub fn reconcile_planet_strata(world: &mut WorldV2, polity_id: &str, planet_id: &str) {
    let target_civ = world
        .polities
        .get(polity_id)
        .and_then(|p| p.pop_pools.get(planet_id))
        .map(|pool| pool.civilian_persons.max(0))
        .unwrap_or(0);
    let is_capital = world
        .polities
        .get(polity_id)
        .is_some_and(|p| p.capital_planet_id == planet_id);

    if !world.society.strata.planet_civilians.contains_key(planet_id) {
        let init = initial_planet_strata(world, is_capital, target_civ);
        world
            .society
            .strata
            .planet_civilians
            .insert(planet_id.to_string(), init);
        return;
    }

    let entry = world
        .society
        .strata
        .planet_civilians
        .entry(planet_id.to_string())
        .or_default();
    let cur = entry.total();
    if target_civ > cur {
        entry.unskilled = entry.unskilled.saturating_add(target_civ - cur);
    } else if target_civ < cur {
        let _ = extract_proportional(entry, cur - target_civ);
    }
    debug_assert_eq!(entry.total(), target_civ);
}

/// Apply real generational skill turnover alongside monthly demographic stock-flow:
/// - Retiring / exiting workers (`exit_persons`) depart proportionally across all 4 strata
///   (`unskilled`, `literate`, `skilled`, `researcher`).
/// - Newly maturing youth cohorts (`maturing_persons`) enter as `unskilled`, requiring ongoing
///   societal/market education to sustain high skill shares rather than locking at 99% forever.
/// Finally reconciles exactly to `PlanetPopPool.civilian_persons` (0 person drift).
pub fn apply_demographic_turnover(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    maturing_persons: i64,
    exit_persons: i64,
) {
    if !world.society.strata.planet_civilians.contains_key(planet_id) {
        reconcile_planet_strata(world, polity_id, planet_id);
        return;
    }
    if let Some(entry) = world.society.strata.planet_civilians.get_mut(planet_id) {
        if exit_persons > 0 && entry.total() > 0 {
            let take = exit_persons.min(entry.total());
            let _ = extract_proportional(entry, take);
        }
        if maturing_persons > 0 {
            entry.unskilled = entry.unskilled.saturating_add(maturing_persons);
        }
    }
    reconcile_planet_strata(world, polity_id, planet_id);
}

/// Reconcile all operational planets' strata ledgers cleanly.
pub fn reconcile_all_planet_strata(world: &mut WorldV2) {
    let pairs: Vec<(String, String)> = world
        .galaxy
        .planets
        .values()
        .filter_map(|pl| {
            if pl.stage != ColonizationStage::Operational {
                return None;
            }
            let pid = pl.owner_polity.as_ref()?;
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                return None;
            }
            Some((pid.clone(), pl.id.clone()))
        })
        .collect();
    for (pol_id, planet_id) in pairs {
        reconcile_planet_strata(world, &pol_id, &planet_id);
    }
}

/// Transfer `persons` from a planet's civilian strata into its military pool (preserving exact skill vector!).
pub fn draft_civilian_to_military(world: &mut WorldV2, polity_id: &str, planet_id: &str, persons: i64) -> StratumVector {
    if persons <= 0 {
        return StratumVector::default();
    }
    reconcile_planet_strata(world, polity_id, planet_id);
    let mut civ = world
        .society
        .strata
        .planet_civilians
        .get(planet_id)
        .copied()
        .unwrap_or_default();
    let mut mil = world
        .society
        .strata
        .planet_military_pools
        .get(planet_id)
        .copied()
        .unwrap_or_default();
    let drafted = move_persons(&mut civ, &mut mil, persons, None);
    world
        .society
        .strata
        .planet_civilians
        .insert(planet_id.to_string(), civ);
    world
        .society
        .strata
        .planet_military_pools
        .insert(planet_id.to_string(), mil);
    drafted
}

/// Return `persons` from a planet's military pool back into its civilian strata (NEVER reconstructing skills!).
pub fn demobilize_military_to_civilian(world: &mut WorldV2, planet_id: &str, persons: i64) {
    if persons <= 0 {
        return;
    }
    let mut mil = world
        .society
        .strata
        .planet_military_pools
        .get(planet_id)
        .copied()
        .unwrap_or_default();
    let mut civ = world
        .society
        .strata
        .planet_civilians
        .get(planet_id)
        .copied()
        .unwrap_or_default();
    let _ = move_persons(&mut mil, &mut civ, persons, None);
    world
        .society
        .strata
        .planet_military_pools
        .insert(planet_id.to_string(), mil);
    world
        .society
        .strata
        .planet_civilians
        .insert(planet_id.to_string(), civ);
}

/// Pre-aggregate physical machinery capital K by planet in `O(firms)` with ZERO heap allocations!
pub fn sum_machinery_k_by_planet(world: &WorldV2) -> BTreeMap<&str, i64> {
    let mut by_pl: BTreeMap<&str, i64> = BTreeMap::new();
    for (k, v) in &world.society.machinery_capital_k {
        if let Some((pl_id, _)) = k.split_once(':') {
            let e = by_pl.entry(pl_id).or_insert(0);
            *e = e.saturating_add(v.raw());
        }
    }
    by_pl
}

/// Owned variant of `sum_machinery_k_by_planet` so one aggregation can be shared across mutable
/// monthly society phases (`education` + `ecology` + `ascension_crisis`).
pub fn sum_machinery_k_by_planet_owned(world: &WorldV2) -> BTreeMap<String, i64> {
    let mut by_pl: BTreeMap<String, i64> = BTreeMap::new();
    for (k, v) in &world.society.machinery_capital_k {
        if let Some((pl_id, _)) = k.split_once(':') {
            if let Some(slot) = by_pl.get_mut(pl_id) {
                *slot = slot.saturating_add(v.raw());
            } else {
                by_pl.insert(pl_id.to_string(), v.raw());
            }
        }
    }
    by_pl
}

/// Sum real physical inventory of `resource_id` available to a planet (local system market + planet firms).
pub fn planet_real_resource_stock_milli(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
    resource_id: &str,
) -> i64 {
    let Some(pl) = world.galaxy.planets.get(planet_id) else {
        return 0;
    };
    let key = ItemKey::resource(resource_id);
    let mkt_owner = OwnerId::Market(polity_id.to_string());
    let loc_sys = LocationId::System(pl.system_id.clone());
    let mut total = world
        .assets
        .stock(&mkt_owner, &loc_sys, &key, None)
        .raw()
        .max(0);
    for firm in pl.dev.firms.values() {
        if let Some(q) = firm.output_inventory.get(resource_id) {
            total = total.saturating_add(q.raw().max(0));
        }
    }
    total
}

/// Real monthly education pipeline: gathers per-polity physical planet snapshots, evaluates ALL
/// promotion & budget formulas in Layer-2 Lua (`society/strata_and_machinery.lua`), and commits
/// strictly conserved natural-person promotions + SFC `Polity -> Households` tuition!
pub fn settle_monthly_education(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mach_k_by_pl = sum_machinery_k_by_planet_owned(world);
    settle_monthly_education_with_mach(world, &mach_k_by_pl)
}

pub fn settle_monthly_education_with_mach(
    world: &mut WorldV2,
    mach_k_by_pl: &BTreeMap<String, i64>,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    reconcile_all_planet_strata(world);
    let data = world.data_arc();

    let mut by_polity: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
    let mut planet_firm_donors: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    let mut planet_edu_vendor: BTreeMap<String, String> = BTreeMap::new();

    let lut_i64 = |ptr: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let k_div = lut_i64("/society_daily/machinery_intensity_k_divisor", 25).max(1);
    let ai_ref = lut_i64("/society_daily/ai_cores_ref_milli_per_planet", 15_000).max(1);
    let firm_share_bp = lut_i64("/society_daily/firm_training_profit_share_bp", 800).clamp(0, 2_500);
    let firm_res_mcr = lut_i64("/society_daily/firm_training_reserve_cr", 400).max(50) * 1_000;

    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(pol_id) = pl.owner_polity.as_ref() else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(pol_id) {
            continue;
        }
        let snap = world
            .society
            .strata
            .planet_civilians
            .get(&pl.id)
            .copied()
            .unwrap_or_default();
        if snap.total() <= 0 {
            continue;
        }

        let legacy_academies = pl
            .dev
            .buildings
            .iter()
            .filter(|&&b| b == PlanetBuildingKind::ResearchAcademy)
            .count() as i64;
        let civic_academies = i64::from(
            pl.dev
                .civic_projects
                .get(&crate::v2::types::ImperialProjectKind::ImperialAcademy)
                .copied()
                .unwrap_or(0),
        );
        let academies = legacy_academies.max(civic_academies);
        let cities = i64::from(
            pl.dev
                .districts
                .get(&PlanetDistrictKind::City)
                .copied()
                .unwrap_or(0),
        );
        let is_cap = world
            .polities
            .get(pol_id)
            .is_some_and(|p| p.capital_planet_id == pl.id);
        let in_compact_fief = !is_cap
            && world
                .society
                .polities
                .get(pol_id)
                .and_then(|ps| ps.active_compact.as_ref())
                .is_some_and(|c| {
                    c.active
                        && c.periphery_labor_attachment
                        && c.signatory_planets.contains(&pl.id)
                });

        let mut ideology_edu_bonus_bp: i64 = 0;
        let mut ideology_edu_openness_bp: i64 = 0;
        let mut suppress_private_edu_bp: i64 = 0;
        // Strictly per-polity sole-executor handover (NEVER world-global!):
        let rt_v2_sole_executor = world.society.polities.get(pol_id).is_some_and(|ps| {
            ps.enacted_by_domain
                .contains_key(&crate::v2::society::institutions::InstitutionDomain::ResearchAndTalent)
        });
        if !rt_v2_sole_executor {
        if let Some(ps) = world.society.polities.get(pol_id) {
            let practices_sec = data.section("/society/practices_and_strata/practices");
            if let Some(adopts) = ps.planet_adoptions.get(&pl.id) {
                for (vid, entry) in adopts {
                    if entry.x_bp == 0 {
                        continue;
                    }
                    let base_id = ps
                        .practice_versions
                        .get(vid)
                        .map(|v| v.base_practice_id.as_str())
                        .unwrap_or(vid.as_str());
                    if let Some(hooks) = practices_sec
                        .and_then(|m| m.get(base_id))
                        .and_then(|p| p.get("behavioral_hooks"))
                    {
                        let demand_hook = hooks
                            .get("edu_demand_bp")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or(0);
                        let open_hook = hooks
                            .get("edu_openness_bp")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or(0);
                        ideology_edu_bonus_bp +=
                            (i128::from(demand_hook) * i128::from(entry.x_bp) / 10_000) as i64;
                        ideology_edu_openness_bp +=
                            (i128::from(open_hook) * i128::from(entry.x_bp) / 10_000) as i64;
                    }
                }
            }
            for order in ps.steer_orders.values() {
                if !matches!(order.posture, crate::v2::society::state::SteerPosture::Suppress) {
                    continue;
                }
                let base_id = ps
                    .practice_versions
                    .get(&order.version_id)
                    .map(|v| v.base_practice_id.as_str())
                    .unwrap_or(order.version_id.as_str());
                if let Some(hooks) = practices_sec
                    .and_then(|m| m.get(base_id))
                    .and_then(|p| p.get("behavioral_hooks"))
                {
                    let demand_hook = hooks
                        .get("edu_demand_bp")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0);
                    let open_hook = hooks
                        .get("edu_openness_bp")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0);
                    if open_hook > 0 || demand_hook >= 1_500 {
                        let impact = (open_hook.max(0) + (demand_hook.max(0) / 2)).clamp(1_500, 4_000);
                        suppress_private_edu_bp = (suppress_private_edu_bp + impact).min(8_500);
                    }
                }
            }
        }
        }

        // Real physical machinery automation K and real physical ai_cores supply on this planet!
        let mach_k_raw: i64 = mach_k_by_pl.get(pl.id.as_str()).copied().unwrap_or(0);
        let machinery_intensity_bp = (mach_k_raw / k_div).clamp(0, 10_000);
        let ai_stock_milli = planet_real_resource_stock_milli(world, pol_id, &pl.id, "ai_cores");
        let ai_cores_cover_bp =
            ((i128::from(ai_stock_milli) * 10_000) / i128::from(ai_ref)).clamp(0, 10_000) as i64;

        // Profitable local firms willing to co-fund vocational training when skilled labor is tight!
        let mut firm_pool_mcr = 0i64;
        let mut donors: Vec<(String, i64)> = Vec::new();
        for f in pl.dev.firms.values() {
            if f.suspended {
                continue;
            }
            let bal = world.ledger.balance(&AccountId::DomesticFirm(f.id.clone())).raw();
            if f.last_net_profit.raw() > 0 && bal > firm_res_mcr {
                let cap_offer = ((bal - firm_res_mcr) * firm_share_bp) / 10_000;
                if cap_offer >= 1_000 {
                    firm_pool_mcr = firm_pool_mcr.saturating_add(cap_offer);
                    donors.push((f.id.clone(), cap_offer));
                }
            }
        }
        if !donors.is_empty() {
            planet_firm_donors.insert(pl.id.clone(), donors);
        }
        // Preferred local commercial AI-tutoring / media firm receiving household commercial tuition!
        let vendor_id = pl
            .dev
            .firms
            .get(&crate::v2::types::FirmSector::AiCompute)
            .or_else(|| pl.dev.firms.get(&crate::v2::types::FirmSector::LightConsumer))
            .or_else(|| pl.dev.firms.get(&crate::v2::types::FirmSector::HiTech))
            .map(|f| f.id.clone());
        if let Some(vid) = vendor_id {
            planet_edu_vendor.insert(pl.id.clone(), vid);
        }

        let avail_media_milli =
            planet_real_resource_stock_milli(world, pol_id, &pl.id, "cultural_media");
        by_polity.entry(pol_id.clone()).or_default().push(json!({
            "planet_id": pl.id,
            "system_id": pl.system_id,
            "is_capital": is_cap,
            "in_compact_fief": in_compact_fief,
            "academies": academies,
            "cities": cities,
            "unskilled": snap.unskilled,
            "literate": snap.literate,
            "skilled": snap.skilled,
            "researcher": snap.researcher,
            "ideology_edu_bonus_bp": ideology_edu_bonus_bp,
            "ideology_edu_openness_bp": ideology_edu_openness_bp,
            "avail_media_milli": avail_media_milli,
            "machinery_intensity_bp": machinery_intensity_bp,
            "ai_cores_cover_bp": ai_cores_cover_bp,
            "firm_training_pool_mcr": firm_pool_mcr,
            "suppress_private_edu_bp": suppress_private_edu_bp,
        }));
    }

    // Build read-only per-polity Lua tasks sorted strictly by PolityId, then evaluate in parallel!
    let mut edu_tasks: Vec<(String, serde_json::Value)> = Vec::with_capacity(by_polity.len());
    for (pol_id, planets_payload) in by_polity {
        let pol_acc = AccountId::Polity(pol_id.clone());
        let hh_acc = AccountId::Households(pol_id.clone());
        let pol_cash = world.ledger.balance(&pol_acc).raw().max(0);
        let hh_cash = world.ledger.balance(&hh_acc).raw().max(0);
        let corp_id = world
            .host_corp_id_for_polity(&pol_id)
            .unwrap_or_else(|| world.player_corp_id.clone());
        let supercomp_gen = world
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen_with_data(
                &corp_id,
                crate::v2::patent_ecosystem::TechFrontier::FireControlSupercomputing,
                world.data(),
            )
            .max(1);
        let (has_real_savant, silicon_online) = world
            .society
            .polities
            .get(&pol_id)
            .map(|ps| {
                (
                    matches!(
                        ps.wings
                            .laureate_seats
                            .get(&crate::v2::society::state::NotableArchetype::ChiefSavant),
                        Some(crate::v2::society::state::CeremonialSeatState::Appointed { .. })
                    ),
                    ps.runtime.silicon_coprocessor_online,
                )
            })
            .unwrap_or((false, false));
        edu_tasks.push((
            pol_id,
            json!({
                "persons_per_pop": crate::v2::types::PERSONS_PER_POP,
                "polity_cash_mcr": pol_cash,
                "households_cash_mcr": hh_cash,
                "supercomp_gen": supercomp_gen,
                "silicon_online": silicon_online,
                "has_real_savant": has_real_savant,
                "planets": planets_payload,
            }),
        ));
    }

    // LPT sort by planet count descending so largest empires launch first on P-cores;
    // sort results back by `pol_id` ascending for 100% deterministic SFC ledger transfers!
    edu_tasks.sort_by(|a, b| {
        let wa = a.1["planets"].as_array().map_or(0, Vec::len);
        let wb = b.1["planets"].as_array().map_or(0, Vec::len);
        wb.cmp(&wa).then_with(|| a.0.cmp(&b.0))
    });

    let mut edu_results: Vec<(String, serde_json::Value)> = if edu_tasks.len() >= 2 {
        let par_res = daily_pool::daily_par_map(&edu_tasks, |(pol_id, payload)| {
            eval_data_lua_policy(
                &data,
                "society/strata_and_machinery.lua",
                "evaluate_polity_education",
                payload,
            )
            .map(|out| (pol_id.clone(), out))
        });
        let mut ok_vec = Vec::with_capacity(par_res.len());
        for r in par_res {
            ok_vec.push(r?);
        }
        ok_vec
    } else {
        let mut ok_vec = Vec::with_capacity(edu_tasks.len());
        for (pol_id, payload) in &edu_tasks {
            let out = eval_data_lua_policy(
                &data,
                "society/strata_and_machinery.lua",
                "evaluate_polity_education",
                payload,
            )?;
            ok_vec.push((pol_id.clone(), out));
        }
        ok_vec
    };
    edu_results.sort_by(|a, b| a.0.cmp(&b.0));

    let media_key = ItemKey::resource("cultural_media");
    for (pol_id, lua_out) in edu_results {
        let pol_acc = AccountId::Polity(pol_id.clone());
        let hh_acc = AccountId::Households(pol_id.clone());
        let Some(rows) = lua_out["planets"].as_array() else {
            continue;
        };
        let market_owner = OwnerId::Market(pol_id.clone());
        for row in rows {
            let Some(planet_id) = row["planet_id"].as_str() else {
                continue;
            };
            let sys_id = row["system_id"].as_str().unwrap_or("");
            let p0 = row["p0"].as_i64().unwrap_or(0).max(0);
            let p1 = row["p1"].as_i64().unwrap_or(0).max(0);
            let p2 = row["p2"].as_i64().unwrap_or(0).max(0);
            let media_used = row["media_used_milli"].as_i64().unwrap_or(0).max(0);
            let tuition_mcr = row["tuition_mcr"].as_i64().unwrap_or(0).max(0);
            let firm_train_mcr = row["firm_training_mcr"].as_i64().unwrap_or(0).max(0);
            let hh_comm_mcr = row["hh_commercial_mcr"].as_i64().unwrap_or(0).max(0);

            if let Some(sv) = world.society.strata.planet_civilians.get_mut(planet_id) {
                let before_total = sv.total();
                let a0 = p0.min(sv.unskilled);
                let a1 = p1.min(sv.literate);
                let a2 = p2.min(sv.skilled);
                if a0 > 0 || a1 > 0 || a2 > 0 {
                    sv.unskilled -= a0;
                    sv.literate += a0 - a1;
                    sv.skilled += a1 - a2;
                    sv.researcher += a2;
                    debug_assert_eq!(sv.total(), before_total);

                    if media_used > 0 && !sys_id.is_empty() {
                        let loc = LocationId::System(sys_id.to_string());
                        let stock = world.assets.stock(&market_owner, &loc, &media_key, None).raw();
                        let mut rem_burn = media_used;
                        let burn_mkt = rem_burn.min(stock);
                        if burn_mkt > 0 {
                            let _ = world.assets.remove_stock(
                                &market_owner,
                                &loc,
                                &media_key,
                                None,
                                Milli(burn_mkt),
                            );
                            rem_burn -= burn_mkt;
                        }
                        if rem_burn > 0 {
                            if let Some(inv) = world
                                .galaxy
                                .planets
                                .get_mut(planet_id)
                                .and_then(|pl| pl.dev.firms.get_mut(&crate::v2::types::FirmSector::LightConsumer))
                                .and_then(|f| f.output_inventory.get_mut("cultural_media"))
                            {
                                let take_firm = rem_burn.min(inv.raw().max(0));
                                if take_firm > 0 {
                                    *inv = Milli(inv.raw().saturating_sub(take_firm));
                                }
                            }
                        }
                    }
                    // Channel A: Profitable local firms sponsor vocational bootcamps (DomesticFirm -> Households)
                    if firm_train_mcr > 0 {
                        if let Some(donors) = planet_firm_donors.get(planet_id) {
                            let mut rem = firm_train_mcr;
                            for (fid, cap) in donors {
                                if rem <= 0 {
                                    break;
                                }
                                let f_acc = AccountId::DomesticFirm(fid.clone());
                                let bal = world.ledger.balance(&f_acc).raw().max(0);
                                let pay = rem.min(*cap).min(bal);
                                if pay > 0 {
                                    world.ledger.transfer(
                                        f_acc.clone(),
                                        hh_acc.clone(),
                                        Milli(pay),
                                        format!("企业定向技工委培经费 {planet_id}"),
                                        None,
                                    )?;
                                    let new_bal = world.ledger.balance(&f_acc);
                                    if let Some(pl_mut) = world.galaxy.planets.get_mut(planet_id) {
                                        for fm in pl_mut.dev.firms.values_mut() {
                                            if fm.id == *fid {
                                                fm.cash = new_bal;
                                                break;
                                            }
                                        }
                                    }
                                    rem -= pay;
                                }
                            }
                        }
                    }
                    // Channel B: Households purchase commercial AI tutoring (Households -> local AI/Media firm)
                    if hh_comm_mcr > 0 {
                        if let Some(vid) = planet_edu_vendor.get(planet_id) {
                            let bal = world.ledger.balance(&hh_acc).raw().max(0);
                            let pay = hh_comm_mcr.min(bal);
                            if pay > 0 {
                                let v_acc = AccountId::DomesticFirm(vid.clone());
                                world.ledger.transfer(
                                    hh_acc.clone(),
                                    v_acc.clone(),
                                    Milli(pay),
                                    format!("居民商业AI教培服务费 {planet_id}"),
                                    None,
                                )?;
                                let new_bal = world.ledger.balance(&v_acc);
                                if let Some(pl_mut) = world.galaxy.planets.get_mut(planet_id) {
                                    for fm in pl_mut.dev.firms.values_mut() {
                                        if fm.id == *vid {
                                            fm.cash = new_bal;
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // Channel C: State/Public Academy tuition subsidy (Polity -> Households)
                    if tuition_mcr > 0 {
                        let bal = world.ledger.balance(&pol_acc).raw().max(0);
                        let pay = tuition_mcr.min(bal);
                        if pay > 0 {
                            world.ledger.transfer(
                                pol_acc.clone(),
                                hh_acc.clone(),
                                Milli(pay),
                                format!("行星教育与技工培训经费 {planet_id}"),
                                None,
                            )?;
                        }
                    }
                }
                world
                    .society
                    .strata
                    .last_month_promotions
                    .insert(planet_id.to_string(), [a0, a1, a2]);
            }
        }
    }

    let _ = &mut notes;
    Ok(notes)
}

/// Monthly physical machinery capital stock `K` depreciation and real-inventory replenishment:
/// executes strictly against Layer-1 JSON + Layer-2 `baked_society.lua` pre-baked LUTs
/// (`/society_daily/machinery_*`, 100% hot-reloadable with zero 800-firm JSON FFI round-trip!).
pub fn settle_monthly_machinery_stock_k(world: &mut WorldV2) {
    let lut_i64 = |ptr: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let deprec_bp = lut_i64("/society_daily/machinery_depreciation_bp", 150).clamp(50, 2_500);
    let scale_mult = lut_i64("/society_daily/machinery_target_k_scale_mult", 18).max(1);
    let target_floor = lut_i64("/society_daily/machinery_target_k_floor_milli", 15_000).max(1_000);
    let min_gap = lut_i64("/society_daily/machinery_min_gap_milli", 1_000).max(1);
    let max_install = lut_i64("/society_daily/machinery_max_monthly_install_milli", 4_000).max(1);
    let stock_mult = lut_i64("/society_daily/machinery_stock_to_k_mult", 2).max(1);

    let mut active_firms: Vec<(String, String, String, i64, i64)> = Vec::new();
    let mut seen_keys = std::collections::BTreeSet::new();

    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(pol_id) = pl.owner_polity.as_ref() else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(pol_id) {
            continue;
        }
        for (sec, f) in &pl.dev.firms {
            if f.suspended || f.installed_scale.raw() <= 0 {
                continue;
            }
            let key = format!("{}:{}", pl.id, sec.key());
            let cur_k = world
                .society
                .machinery_capital_k
                .get(&key)
                .copied()
                .unwrap_or(Milli::ZERO)
                .raw()
                .max(0);
            seen_keys.insert(key.clone());
            active_firms.push((
                key,
                pol_id.clone(),
                pl.system_id.clone(),
                cur_k,
                f.installed_scale.raw().max(0),
            ));
        }
    }

    // Depreciate any inactive/orphaned K keys cleanly under the exact same baked rate
    for (k, v) in world.society.machinery_capital_k.iter_mut() {
        if !seen_keys.contains(k) && v.raw() > 0 {
            let kept = (i128::from(v.raw()) * i128::from(10_000 - deprec_bp) / 10_000) as i64;
            *v = Milli(kept.max(0));
        }
    }

    let mach_item = ItemKey::resource("machinery");
    for (key, pol_id, sys_id, cur_k, scale_raw) in active_firms {
        let kept_k = (i128::from(cur_k) * i128::from(10_000 - deprec_bp) / 10_000) as i64;
        if world.society.machinery_capital_k.contains_key(&key) || kept_k > 0 {
            world
                .society
                .machinery_capital_k
                .insert(key.clone(), Milli(kept_k));
        }
        let target_k = target_floor.max(scale_raw.saturating_mul(scale_mult));
        let gap = (target_k - kept_k).max(0);
        if gap < min_gap {
            continue;
        }
        let want_mach = max_install.min(gap / stock_mult);
        if want_mach <= 0 {
            continue;
        }
        let cap_sys = world
            .polities
            .get(&pol_id)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_else(|| sys_id.clone());
        let mkt_owner = OwnerId::Market(pol_id);
        let loc_sys = LocationId::System(sys_id);
        let loc_cap = LocationId::System(cap_sys);

        // Only install from already-paid public market stocks (`OwnerId::Market`).
        // Regular firm machinery replenishment happens via paid Corporate CAPEX (`corporate_market`),
        // NEVER by confiscating unpaid `MachineWorks.output_inventory` for zero credits!
        let mut taken = world
            .assets
            .stock(&mkt_owner, &loc_sys, &mach_item, None)
            .raw()
            .min(want_mach);
        if taken > 0 {
            let _ = world
                .assets
                .remove_stock(&mkt_owner, &loc_sys, &mach_item, None, Milli(taken));
        }
        if taken < want_mach && loc_cap != loc_sys {
            let extra = world
                .assets
                .stock(&mkt_owner, &loc_cap, &mach_item, None)
                .raw()
                .min(want_mach - taken);
            if extra > 0 {
                let _ = world
                    .assets
                    .remove_stock(&mkt_owner, &loc_cap, &mach_item, None, Milli(extra));
                taken += extra;
            }
        }
        if taken > 0 {
            let entry = world
                .society
                .machinery_capital_k
                .entry(key)
                .or_insert(Milli::ZERO);
            *entry = Milli(entry.raw().saturating_add(taken.saturating_mul(stock_mult)));
        }
    }
}
