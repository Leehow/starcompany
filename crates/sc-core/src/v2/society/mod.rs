//! StarCompany Lord Social Science, Living 4-Layer Ideology Ecosystem, Social Academy,
//! Unified Residual Equity / Versailles Capital Compact, Composable Royal Council Chamber,
//! Ceremonial Wings (*The Great Dictator* Self-Crowning), and Ascension-Crisis Intents.

pub mod academy;
pub mod ascension_crisis;
pub mod behavior;
pub mod cohort;
pub mod compact;
pub mod council;
pub mod ecology;
pub mod effects;
pub mod equity_registry;
pub mod institutions;
pub mod projection;
pub mod state;
pub mod strata;
pub mod studies;

pub use projection::{project_society_view, ViewSociety};
pub use state::*;

#[cfg(test)]
mod tests;

use serde_json::json;

use crate::hooks::CoreError;
use crate::v2::daily_pool;
use crate::v2::policy_host::{eval_data_lua_policy, PolicyHost};
use crate::v2::types::{ColonizationStage, Seat, SeatCommand, WorldV2};

/// Idempotently initialize society state, 4-stratum natural-person ledgers, starting L1–L3 baseline
/// practices, and migrated `CouncilCharter`s for every civilized polity.
pub fn ensure_society_initialized(world: &mut WorldV2) {
    let polity_ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .cloned()
        .collect();

    let base_channels = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/autocrat_base_channels"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(2) as u8;
    let init_media_bp = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/capital_initial_media_share_bp"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1_000) as u16;
    let starter_defs: Vec<(String, u16, u16, u16)> = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/starter_practices"))
        .or_else(|| world.data().section("/society/practices_and_strata/ecology_rules/starter_practices"))
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    let id = row.get("practice_id")?.as_str()?.to_string();
                    let x = row.get("x_bp").and_then(serde_json::Value::as_u64).unwrap_or(1_000) as u16;
                    let r = row.get("r_bp").and_then(serde_json::Value::as_u64).unwrap_or(500) as u16;
                    let f = row.get("f_bp").and_then(serde_json::Value::as_u64).unwrap_or(9_000) as u16;
                    Some((id, x, r, f))
                })
                .collect()
        })
        .unwrap_or_default();

    for pid in &polity_ids {
        let regime_kind = crate::v2::rebellion_regime::polity_regime(world, pid);
        let cap_planet = world
            .polities
            .get(pid)
            .map(|p| p.capital_planet_id.clone())
            .unwrap_or_default();

        if !world.society.polities.contains_key(pid) {
            // ZERO round-robin empire-index rigging: every empire starts neutrally ("emergent")
            // and diverges strictly from its real planetary endowments, geography, and history!
            let mut ps = PolitySocietyState {
                polity_id: pid.clone(),
                dynasty_preference: "emergent".to_string(),
                charter: CouncilCharter::from_legacy_regime(regime_kind),
                ..Default::default()
            };
            ps.runtime.crown_channels_total = base_channels;
            ps.wings.sanctum_unlocked = true;
            if !cap_planet.is_empty() {
                ps.planet_media_share_bp.insert(cap_planet.clone(), init_media_bp);
            }
            world.society.polities.insert(pid.clone(), ps);

            // Seed baseline organic grassroots practices strictly from Layer-1 JSON definitions!
            for (base_id, init_x, init_r, init_f) in &starter_defs {
                if let Ok(ver) = ecology::register_practice_version(world, pid, base_id, &[]) {
                    if let Some(ps_mut) = world.society.polities.get_mut(pid) {
                        let pl_ids: Vec<String> = world
                            .galaxy
                            .planets
                            .values()
                            .filter(|pl| {
                                pl.stage == ColonizationStage::Operational
                                    && pl.owner_polity.as_deref() == Some(pid.as_str())
                            })
                            .map(|pl| pl.id.clone())
                            .collect();
                        for pl_id in pl_ids {
                            ps_mut
                                .planet_adoptions
                                .entry(pl_id)
                                .or_default()
                                .insert(
                                    ver.version_id.clone(),
                                    AdoptionEntry {
                                        x_bp: *init_x,
                                        r_bp: *init_r,
                                        f_bp: *init_f,
                                        ..Default::default()
                                    },
                                );
                        }
                    }
                }
            }
            council::refresh_council_channels(world, pid);
        }
        studies::ensure_research_plan_initialized(world, pid);
    }

    strata::reconcile_all_planet_strata(world);
    behavior::ensure_hidden_truth_initialized(world);
    cohort::ensure_cohorts_initialized_and_reconciled(world);
    world.society.initialized = true;
}

/// Daily tick hook (strictly `DailyLuaCalls == 0`, `O(1)` quiet days via expiry-bucket index!).
pub fn step_society_day(world: &mut WorldV2) -> Vec<String> {
    if !world.society.initialized {
        return Vec::new();
    }
    let mut notes = academy::step_day_expiry_buckets(world);
    notes.extend(institutions::step_institution_rollouts_day(world));
    notes
}

/// Phase S0 (before `planetary::settle_planetary_economy_month`): freeze policy/demand inputs and
/// keep 4-stratum civilian ledgers reconciled.
pub fn freeze_monthly_policy_and_demand(world: &mut WorldV2) {
    ensure_society_initialized(world);
    strata::reconcile_all_planet_strata(world);
    cohort::ensure_cohorts_initialized_and_reconciled(world);
}

/// Phase S3–S4 (after ALL ownership, rebellion, ground-warfare, and wild-faction mutations,
/// and BEFORE `ai::plan_month_ai`):
/// 1. Monthly education pipeline (`strata::settle_monthly_education`)
/// 2. Parallel 4-layer living ecology evolution (`ecology::step_monthly_ecology_par`)
/// 3. Active pilot DiD/split evaluation (`academy::evaluate_active_pilots_month`)
/// 4. Compact compliance/forfeiture/rebates (`compact::settle_compacts_month`)
/// 5. Council telemetry, notable pool & *Great Dictator* self-crowning (`council::settle_council_and_wings_month`)
/// 6. Ascension signals & `CrisisIntent` emission (`ascension_crisis::evaluate_ascension_signals_and_intents`)
/// Purely modular, data-driven grassroots germination (zero hardcoded practice IDs!):
/// once per quarter, scan Layer-1 JSON `/society/practices_and_strata/practices` for any
/// L1–L3 grassroots practice whose declared `soil_triggers` are genuinely met by at least
/// one operational planet in a polity, and register it at `x_bp = 0` so citizens can
/// organically spark and diffuse it without waiting for monarch steering.
fn germinate_soil_matched_practices_quarterly(
    world: &mut WorldV2,
    mach_k_by_pl: &std::collections::BTreeMap<String, i64>,
) {
    let month = world.clock.month_index();
    if month == 0 || month % 3 != 0 {
        return;
    }
    let data = world.data_arc();
    let Some(practices_obj) = data
        .section("/society/practices_and_strata/practices")
        .and_then(serde_json::Value::as_object)
    else {
        return;
    };

    let lut_i64 = |ptr: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let k_div = lut_i64("/society_daily/machinery_intensity_k_divisor", 25).max(1);
    let food_ref = lut_i64("/society_daily/food_surplus_ref_milli_per_planet", 25_000).max(1);
    let media_base = lut_i64("/society_daily/media_afford_base_bp", 3_500);
    let media_w = lut_i64("/society_daily/media_afford_share_weight_bp", 8_000);
    let media_floor = lut_i64("/society_daily/media_floor_afford_bp", 2_500);
    let def_media_share = lut_i64("/society_daily/default_planet_media_share_bp", 2_000);
    let target_sk = lut_i64("/society_daily/skilled_target_share_bp", 2_000);
    let short_mult = lut_i64("/society_daily/skilled_shortage_scale_mult", 3);

    // Collect candidate grassroots L1–L3 base practices with at least one checkable soil trigger.
    struct CandidateTriggers<'a> {
        id: &'a str,
        min_lit: Option<i64>,
        min_sk: Option<i64>,
        min_mach: Option<i64>,
        min_food: Option<i64>,
        min_media: Option<i64>,
        min_pp_loss: Option<i64>,
        min_sk_short: Option<i64>,
        min_trade_pacts: Option<i64>,
        min_unskilled: Option<i64>,
    }
    let mut cands: Vec<CandidateTriggers<'_>> = Vec::new();
    for (id, def) in practices_obj {
        let layer = def.get("layer").and_then(serde_json::Value::as_str).unwrap_or("");
        if layer == "institutional_decree" {
            continue;
        }
        let Some(st) = def.get("soil_triggers").and_then(serde_json::Value::as_object) else {
            continue;
        };
        let get_i = |k: &str| st.get(k).and_then(serde_json::Value::as_i64);
        let cand = CandidateTriggers {
            id: id.as_str(),
            min_lit: get_i("min_literate_plus_bp"),
            min_sk: get_i("min_skilled_plus_bp"),
            min_mach: get_i("min_machinery_intensity_bp"),
            min_food: get_i("min_food_surplus_bp"),
            min_media: get_i("min_media_afford_bp"),
            min_pp_loss: get_i("low_pp_loss_min_bp"),
            min_sk_short: get_i("skilled_shortage_bp"),
            min_trade_pacts: get_i("active_trade_pacts_min"),
            min_unskilled: get_i("min_unskilled_bp"),
        };
        let has_any = cand.min_lit.is_some()
            || cand.min_sk.is_some()
            || cand.min_mach.is_some()
            || cand.min_food.is_some()
            || cand.min_media.is_some()
            || cand.min_pp_loss.is_some()
            || cand.min_sk_short.is_some()
            || cand.min_trade_pacts.is_some();
        if has_any {
            cands.push(cand);
        }
    }
    if cands.is_empty() {
        return;
    }

    // Aggregate max planet soil indicators per civilized polity in one pass over operational planets.
    #[derive(Default)]
    struct PolityMaxSoil {
        lit_bp: i64,
        sk_bp: i64,
        unsk_bp: i64,
        mach_bp: i64,
        food_bp: i64,
        media_bp: i64,
        pp_loss_bp: i64,
        sk_short_bp: i64,
        trade_pacts: i64,
    }
    let mut max_by_pol: std::collections::BTreeMap<String, PolityMaxSoil> =
        std::collections::BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(pid) = pl.owner_polity.as_deref() else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        let entry = max_by_pol.entry(pid.to_string()).or_default();
        let sv = world
            .society
            .strata
            .planet_civilians
            .get(&pl.id)
            .copied()
            .unwrap_or_default();
        let lit = i64::from(sv.literate_plus_bp());
        let sk = i64::from(sv.skilled_plus_bp());
        let unsk = i64::from(sv.unskilled_bp());
        let sk_short = if sk < target_sk {
            ((target_sk - sk) * short_mult).clamp(0, 10_000)
        } else {
            0
        };
        let mach = (mach_k_by_pl.get(pl.id.as_str()).copied().unwrap_or(0).max(0) / k_div)
            .clamp(0, 10_000);
        let food_milli = strata::planet_real_resource_stock_milli(world, pid, &pl.id, "food");
        let food = ((i128::from(food_milli.max(0)) * 10_000) / i128::from(food_ref))
            .clamp(0, 10_000) as i64;
        let m_share = world
            .society
            .polities
            .get(pid)
            .and_then(|ps| ps.planet_media_share_bp.get(&pl.id).copied())
            .map(i64::from)
            .unwrap_or(def_media_share);
        let media = (media_base + (m_share * media_w) / 10_000).clamp(media_floor, 10_000);
        let pp_loss = world
            .ledger
            .mobilization
            .get(pid)
            .and_then(|b| b.policy.planets.get(&pl.id))
            .map(|pr| pr.purchasing_power_loss_bp)
            .unwrap_or(0);

        entry.lit_bp = entry.lit_bp.max(lit);
        entry.sk_bp = entry.sk_bp.max(sk);
        entry.unsk_bp = entry.unsk_bp.max(unsk);
        entry.mach_bp = entry.mach_bp.max(mach);
        entry.food_bp = entry.food_bp.max(food);
        entry.media_bp = entry.media_bp.max(media);
        entry.pp_loss_bp = entry.pp_loss_bp.max(pp_loss);
        entry.sk_short_bp = entry.sk_short_bp.max(sk_short);
    }

    let mut to_register: Vec<(String, String)> = Vec::new();
    for (pid, mut soil) in max_by_pol {
        let Some(ps) = world.society.polities.get(&pid) else {
            continue;
        };
        soil.trade_pacts = world
            .polities
            .get(&pid)
            .map(|pol| {
                pol.diplomacy
                    .values()
                    .filter(|d| matches!(d, crate::v2::types::DiplomaticState::TradePact))
                    .count() as i64
            })
            .unwrap_or(0);
        for c in &cands {
            if ps.practice_versions.contains_key(c.id) {
                continue;
            }
            let ok = c.min_lit.is_none_or(|v| soil.lit_bp >= v)
                && c.min_sk.is_none_or(|v| soil.sk_bp >= v)
                && c.min_mach.is_none_or(|v| soil.mach_bp >= v)
                && c.min_food.is_none_or(|v| soil.food_bp >= v)
                && c.min_media.is_none_or(|v| soil.media_bp >= v)
                && c.min_pp_loss.is_none_or(|v| soil.pp_loss_bp >= v)
                && c.min_sk_short.is_none_or(|v| soil.sk_short_bp >= v)
                && c.min_trade_pacts.is_none_or(|v| soil.trade_pacts >= v)
                && c.min_unskilled.is_none_or(|v| soil.unsk_bp >= v);
            if ok {
                to_register.push((pid.clone(), c.id.to_string()));
            }
        }
    }

    for (pid, base_id) in to_register {
        let _ = ecology::register_practice_version(world, &pid, &base_id, &[]);
    }
}

pub fn settle_monthly_post_settlement(
    world: &mut WorldV2,
    _host: &mut dyn PolicyHost,
) -> Result<Vec<String>, CoreError> {
    ensure_society_initialized(world);
    let mut notes = Vec::new();
    strata::settle_monthly_machinery_stock_k(world);
    // Aggregate physical machinery capital K ONCE across all operational planets and reuse across
    // education, organic germination, living ecology, and ascension signal evaluation (zero redundant scans!).
    let mach_k_by_pl = strata::sum_machinery_k_by_planet_owned(world);
    notes.extend(strata::settle_monthly_education_with_mach(world, &mach_k_by_pl)?);
    germinate_soil_matched_practices_quarterly(world, &mach_k_by_pl);
    ecology::step_monthly_ecology_par_with_mach(world, &mach_k_by_pl)?;
    notes.extend(academy::evaluate_active_pilots_month(world)?);
    notes.extend(compact::settle_compacts_month(world)?);
    notes.extend(council::settle_council_and_wings_month(world)?);
    notes.extend(ascension_crisis::evaluate_ascension_signals_and_intents_with_mach(
        world,
        &mach_k_by_pl,
    ));
    cohort::step_all_cohorts_month(world);
    behavior::step_all_hidden_truth_drift_month(world);
    notes.extend(studies::settle_social_studies_and_disciplines_month(world)?);
    notes.extend(institutions::settle_research_and_talent_domain_month(world)?);
    notes.extend(institutions::settle_resource_consortium_domain_month(world)?);
    notes.extend(institutions::settle_remaining_three_domains_month(world)?);
    Ok(notes)
}

/// Quarterly 7-civ evolutionary social AI producing versioned `StrategicDirective`s and
/// authoritative `SeatCommand`s strictly from public `SeatObservation` (ZERO `vtruth`!).
pub fn plan_quarterly_society_ai_cmds(world: &mut WorldV2) -> Vec<(Seat, SeatCommand)> {
    let month = world.clock.month_index();
    let interval = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/re_eval_interval_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(3)
        .max(1) as u32;
    if month == 0 || month % interval != 0 {
        return Vec::new();
    }

    let ai_polities: Vec<String> = world
        .polities
        .values()
        .filter(|p| {
            !crate::v2::wild_factions::is_non_civilized_polity(&p.id)
                && matches!(p.controller, crate::v2::types::ControllerKind::Ai { .. })
        })
        .map(|p| p.id.clone())
        .collect();

    let data_arc = world.data_arc();
    let world_ref: &WorldV2 = &*world;

    struct QuarterlyAiEval {
        pid: String,
        noble_houses: Vec<String>,
        appointed_gov_planets: Vec<String>,
        res: serde_json::Value,
    }

    let eval_one = |pid: &String| -> Option<QuarterlyAiEval> {
        let obs = academy::build_seat_observation(world_ref, pid);
        if obs.operational_planets == 0 {
            return None;
        }
        #[derive(Default)]
        struct AiPolitySnap {
            cur_focus: String,
            pending_focus: String,
            pending_wins: u8,
            dynasty_pref: String,
            last_charter_m: u32,
            last_compact_m: u32,
            has_active_compact: bool,
            charter_has_chambers: bool,
            charter_has_cabinet: bool,
            charter_has_hereditary: bool,
            charter_req_asm_amend: bool,
            living_deity: bool,
            prelate_appointed: bool,
            laureate_unlocked: bool,
            self_held_titles: u32,
        }
        let snap = world_ref
            .society
            .polities
            .get(pid)
            .map(|ps| AiPolitySnap {
                cur_focus: ps.directive.focus.clone(),
                pending_focus: ps.directive.pending_focus.clone(),
                pending_wins: ps.directive.pending_wins,
                dynasty_pref: ps.dynasty_preference.clone(),
                last_charter_m: ps.directive.last_charter_amend_month,
                last_compact_m: ps.directive.last_compact_offer_month,
                has_active_compact: ps.active_compact.as_ref().is_some_and(|c| c.active),
                charter_has_chambers: !ps.charter.chambers.is_empty(),
                charter_has_cabinet: !ps.charter.minister_seats.is_empty(),
                charter_has_hereditary: ps
                    .charter
                    .minister_seats
                    .iter()
                    .any(|s| s.source == MinisterSource::Hereditary),
                charter_req_asm_amend: ps
                    .charter
                    .domain_requires_assembly_approval(domain_bits::CHARTER_AMEND),
                living_deity: ps.wings.living_deity_proclaimed,
                prelate_appointed: !matches!(
                    ps.wings.ecclesiastical_seat,
                    CeremonialSeatState::Vacant
                ),
                laureate_unlocked: ps.wings.laureate_hall_unlocked,
                self_held_titles: ps.wings.self_held_title_count(),
            })
            .unwrap_or_default();
        let AiPolitySnap {
            cur_focus,
            pending_focus,
            pending_wins,
            dynasty_pref,
            last_charter_m,
            last_compact_m,
            has_active_compact,
            charter_has_chambers,
            charter_has_cabinet,
            charter_has_hereditary,
            charter_req_asm_amend,
            living_deity,
            prelate_appointed,
            laureate_unlocked,
            self_held_titles,
        } = snap;

        let is_republic = crate::v2::rebellion_regime::polity_regime(world_ref, pid)
            == crate::v2::rebellion_regime::RegimeKind::ParliamentaryRepublic;
        let noble_houses: Vec<String> = world_ref
            .governance
            .houses
            .values()
            .filter(|h| {
                h.polity_id == *pid && h.stance != crate::v2::types::HouseStance::Revolting
            })
            .map(|h| h.id.clone())
            .collect();
        let appointed_gov_planets: Vec<String> = world_ref
            .galaxy
            .planets
            .values()
            .filter(|pl| {
                pl.stage == ColonizationStage::Operational
                    && pl.owner_polity.as_deref() == Some(pid.as_str())
                    && world_ref
                        .polities
                        .get(pid)
                        .is_some_and(|p| p.capital_planet_id != pl.id)
                    && matches!(
                        world_ref.governance.planets.get(&pl.id).map(|g| &g.governance),
                        Some(crate::v2::types::PlanetGovernance::AppointedGov { .. })
                    )
            })
            .map(|pl| pl.id.clone())
            .collect();

        let mut tot_civ = 0i64;
        let mut tot_lit = 0i64;
        let mut tot_short = 0i64;
        let mut sum_mach = 0i64;
        for pl in obs.planets.values() {
            tot_civ += pl.strata.total();
            tot_lit += pl.strata.literate + pl.strata.skilled + pl.strata.researcher;
            tot_short += pl.skilled_shortage_persons;
            sum_mach += i64::from(pl.machinery_intensity_bp);
        }
        let lit_bp = if tot_civ > 0 {
            ((i128::from(tot_lit) * 10_000) / i128::from(tot_civ)).clamp(0, 10_000) as i64
        } else {
            3_000
        };
        let short_bp = if tot_civ > 0 {
            ((i128::from(tot_short) * 10_000) / i128::from(tot_civ)).clamp(0, 10_000) as i64
        } else {
            0
        };
        let avg_mach = sum_mach / i64::from(obs.operational_planets.max(1));

        // Pure modular aggregation of empire-wide ideological orthodoxy convergence (decoupled from literacy!)
        let avg_convergence_bp: i64 = world_ref
            .society
            .polities
            .get(pid)
            .map(|ps| {
                let practices_sec = world_ref.data().section("/society/practices_and_strata/practices");
                let ld_conv = world_ref
                    .data()
                    .section("/society/practices_and_strata/ecology_rules/living_deity_convergence_bp")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(2_800);
                let mut conv_sum = 0i64;
                let mut conv_cnt = 0i64;
                for pl_id in obs.planets.keys() {
                    let mut c = if ps.wings.living_deity_proclaimed { ld_conv } else { 0 };
                    if let Some(adopts) = ps.planet_adoptions.get(pl_id) {
                        for (vid, entry) in adopts {
                            if entry.x_bp == 0 {
                                continue;
                            }
                            let base_id = ps
                                .practice_versions
                                .get(vid)
                                .map(|v| v.base_practice_id.as_str())
                                .unwrap_or(vid.as_str());
                            let hook = practices_sec
                                .and_then(|m| m.get(base_id))
                                .and_then(|p| p.get("behavioral_hooks"))
                                .and_then(|h| h.get("orthodoxy_convergence_bp"))
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0);
                            c += (i128::from(hook) * i128::from(entry.x_bp) / 10_000) as i64;
                        }
                    }
                    conv_sum += c.clamp(0, 9_000);
                    conv_cnt += 1;
                }
                if conv_cnt > 0 {
                    conv_sum / conv_cnt
                } else {
                    0
                }
            })
            .unwrap_or(0);

        let mut sum_min_grade = 0i64;
        let mut sum_en_grade = 0i64;
        let mut sum_agri_grade = 0i64;
        let mut sum_gas_grade = 0i64;
        let mut end_cnt = 0i64;
        for pl_id in obs.planets.keys() {
            if let Some(pl) = world_ref.galaxy.planets.get(pl_id) {
                sum_min_grade += i64::from(pl.endowment.mineral_grade_bp);
                sum_en_grade += i64::from(pl.endowment.energy_grade_bp);
                sum_agri_grade += i64::from(pl.endowment.agri_grade_bp);
                sum_gas_grade += i64::from(pl.endowment.rare_gas_grade_bp);
                end_cnt += 1;
            }
        }
        let end_den = end_cnt.max(1);
        let res = eval_data_lua_policy(
            &data_arc,
            "society/strategy_ai.lua",
            "plan_quarterly_directive",
            &json!({
                "month": month,
                "avg_hops_milli": obs.avg_hops_milli,
                "operational_planets": obs.operational_planets,
                "avg_mineral_grade_bp": sum_min_grade / end_den,
                "avg_energy_grade_bp": sum_en_grade / end_den,
                "avg_agri_grade_bp": sum_agri_grade / end_den,
                "avg_rare_gas_grade_bp": sum_gas_grade / end_den,
                "skilled_shortage_bp": short_bp,
                "literate_plus_bp": lit_bp,
                "orthodoxy_convergence_bp": avg_convergence_bp,
                "border_threat_bp": obs.border_threat_bp,
                "machinery_intensity_bp": avg_mach,
                "current_focus": if cur_focus.is_empty() { "balanced_feudal" } else { cur_focus.as_str() },
                "pending_focus": pending_focus,
                "pending_wins": pending_wins,
                "at_war": obs.at_war,
                "treasury_mcr": obs.treasury.raw(),
                "dynasty_preference": dynasty_pref,
                "noble_house_count": noble_houses.len(),
                "appointed_gov_count": appointed_gov_planets.len(),
                "has_active_compact": has_active_compact,
                "is_republic": is_republic,
                "charter_requires_assembly_amend": charter_req_asm_amend,
                "current_charter_has_chambers": charter_has_chambers,
                "current_charter_has_cabinet": charter_has_cabinet,
                "current_charter_has_hereditary": charter_has_hereditary,
                "last_charter_amend_month": last_charter_m,
                "last_compact_offer_month": last_compact_m,
                "living_deity_proclaimed": living_deity,
                "prelate_appointed": prelate_appointed,
                "laureate_hall_unlocked": laureate_unlocked,
                "self_held_titles": self_held_titles,
            }),
        )
        .ok()?;
        Some(QuarterlyAiEval {
            pid: pid.clone(),
            noble_houses,
            appointed_gov_planets,
            res,
        })
    };

    let evals: Vec<QuarterlyAiEval> = if ai_polities.len() >= 2 {
        daily_pool::daily_par_filter_map(&ai_polities, eval_one)
    } else {
        ai_polities.iter().filter_map(eval_one).collect()
    };

    let mut out = Vec::new();
    for QuarterlyAiEval {
        pid,
        noble_houses,
        appointed_gov_planets,
        res,
    } in evals
    {

        let chosen_focus = res["chosen_focus"]
            .as_str()
            .unwrap_or("balanced_feudal")
            .to_string();
        let next_pending = res["pending_focus"].as_str().unwrap_or("").to_string();
        let next_wins = res["pending_wins"].as_u64().unwrap_or(0) as u8;
        let steer_practice = res["steer_practice"]
            .as_str()
            .unwrap_or("l2_night_school_craft")
            .to_string();
        let secondary_steer = res["secondary_steer_practice"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let tertiary_steer = res["tertiary_steer_practice"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let decree_steer = res["decree_steer_practice"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let max_media_bp = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_daily/max_media_share_bp"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(8_000);
        let media_share_bp = res["media_share_bp"]
            .as_u64()
            .unwrap_or(1_200)
            .min(max_media_bp) as u16;
        let steer_budget_cr = res["steer_monthly_budget_cap_cr"]
            .as_i64()
            .unwrap_or(25)
            .max(0);
        let want_compact = res["want_compact"].as_bool().unwrap_or(false);
        let want_charter_tpl = res["want_charter_template"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let should_offer_compact = res["should_offer_compact"].as_bool().unwrap_or(false);
        let prelate_mode = res["prelate_mode"].as_str().unwrap_or("").to_string();
        let laureate_mode = res["laureate_mode"].as_str().unwrap_or("").to_string();

        if let Some(ps) = world.society.polities.get_mut(&pid) {
            if ps.directive.focus != chosen_focus {
                ps.directive.revision = ps.directive.revision.saturating_add(1);
            }
            ps.directive.focus = chosen_focus;
            ps.directive.pending_focus = next_pending;
            ps.directive.pending_wins = next_wins;
            ps.directive.steer_practice_id = steer_practice.clone();
            ps.directive.target_media_share_bp = media_share_bp;
            ps.directive.prefer_capital_compact = want_compact;
            ps.directive.last_eval_month = month;
            if !want_charter_tpl.is_empty() {
                ps.directive.last_charter_amend_month = month;
            }
            if should_offer_compact {
                ps.directive.last_compact_offer_month = month;
            }
        }

        let seat = Seat::Lord {
            polity_id: pid.clone(),
        };
        // 1. Multi-layer social steering: suspend stale AI orders not in current focus, then apply active multi-layer bundle
        let target_practices: Vec<String> = [steer_practice, secondary_steer, tertiary_steer, decree_steer]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        if let Some(ps) = world.society.polities.get(&pid) {
            for existing_vid in ps.steer_orders.keys() {
                if !target_practices.iter().any(|t| t == existing_vid) {
                    out.push((
                        seat.clone(),
                        SeatCommand::SetSocialSteering {
                            version_id: existing_vid.clone(),
                            posture: "suspend".into(),
                            scope_kind: "empire_wide".into(),
                            scope_planet_id: None,
                            monthly_budget_cap_cr: 0,
                        },
                    ));
                }
            }
        }
        for p_id in target_practices {
            let posture = if p_id.starts_with("l4_") {
                "enact_decree"
            } else {
                "catalyze"
            };
            out.push((
                seat.clone(),
                SeatCommand::SetSocialSteering {
                    version_id: p_id,
                    posture: posture.into(),
                    scope_kind: "empire_wide".into(),
                    scope_planet_id: None,
                    monthly_budget_cap_cr: steer_budget_cr,
                },
            ));
        }

        // 2. Capital cultural media line directive
        if let Some(cap_id) = world.polities.get(&pid).map(|p| p.capital_planet_id.clone()) {
            out.push((
                seat.clone(),
                SeatCommand::SetCivicLineDirective {
                    planet_id: cap_id,
                    cultural_media_share_bp: media_share_bp,
                },
            ));
        }

        // 3. Autonomous Composable Royal Council Charter amendment (loaded strictly from Layer-1 JSON template!)
        if !want_charter_tpl.is_empty() {
            let tpl_ptr = format!(
                "/society/compact_and_ascension/ai_strategy/charter_templates/{want_charter_tpl}"
            );
            if let Some(tpl_val) = world.data().section(&tpl_ptr) {
                if let Ok(charter) = serde_json::from_value::<CouncilCharter>(tpl_val.clone()) {
                    out.push((
                        seat.clone(),
                        SeatCommand::AmendCouncilCharter {
                            charter,
                            force_override: false,
                        },
                    ));
                }
            }
        }

        // 4. Fill vacant cabinet minister seats from real noble houses or notable pool
        if let Some(ps) = world.society.polities.get(&pid) {
            let mut house_idx = 0usize;
            let mut notable_idx = 0usize;
            let active_notables: Vec<String> = ps
                .wings
                .notable_pool
                .iter()
                .filter(|n| n.emigrated_to.is_none())
                .map(|n| n.id.clone())
                .collect();
            for mseat in &ps.charter.minister_seats {
                if mseat.holder_id.is_some() {
                    continue;
                }
                match mseat.source {
                    MinisterSource::Hereditary => {
                        if let Some(hid) = noble_houses.get(house_idx) {
                            house_idx += 1;
                            out.push((
                                seat.clone(),
                                SeatCommand::AppointCouncilSeat {
                                    seat_kind: "minister".into(),
                                    seat_id: mseat.seat_id.clone(),
                                    holder_kind: "noble_house".into(),
                                    holder_id: Some(hid.clone()),
                                },
                            ));
                        }
                    }
                    MinisterSource::Merit | MinisterSource::Court | MinisterSource::Majority => {
                        if let Some(nid) = active_notables.get(notable_idx) {
                            notable_idx += 1;
                            out.push((
                                seat.clone(),
                                SeatCommand::AppointCouncilSeat {
                                    seat_kind: "minister".into(),
                                    seat_id: mseat.seat_id.clone(),
                                    holder_kind: "notable".into(),
                                    holder_id: Some(nid.clone()),
                                },
                            ));
                        }
                    }
                    MinisterSource::Machine => {
                        out.push((
                            seat.clone(),
                            SeatCommand::AppointCouncilSeat {
                                seat_kind: "minister".into(),
                                seat_id: mseat.seat_id.clone(),
                                holder_kind: "machine_node".into(),
                                holder_id: None,
                            },
                        ));
                    }
                }
            }
        }

        // 5. Versailles Core-Periphery Capital Compact autonomous offer
        if should_offer_compact {
            let pref_cap = res["compact_preferred_pool_cap_bp"]
                .as_u64()
                .unwrap_or(3_200)
                .min(4_500) as u16;
            let gov_reb = res["compact_governor_rebate_bp"]
                .as_u64()
                .unwrap_or(900)
                .min(2_500) as u16;
            let inv_res = res["compact_invite_residual_bp"]
                .as_u64()
                .unwrap_or(900)
                .min(2_000) as u16;
            let inv_pri = res["compact_invite_priority_bp"]
                .as_u64()
                .unwrap_or(900)
                .min(pref_cap as u64) as u16;
            let inv_sw = res["compact_invite_sweetener_cr"].as_i64().unwrap_or(120);
            let exp_m = res["compact_expiry_months"]
                .as_u64()
                .unwrap_or(96)
                .clamp(24, 120) as u16;

            let mut invites = Vec::new();
            for hid in noble_houses.iter().take(2) {
                invites.push(CompactInviteSpec {
                    beneficiary_kind: "noble_house".into(),
                    target_id: hid.clone(),
                    residual_bp: inv_res,
                    priority_cap_bp: inv_pri,
                    sweetener_cr: inv_sw,
                });
            }
            for gpl in appointed_gov_planets.iter().take(2) {
                invites.push(CompactInviteSpec {
                    beneficiary_kind: "provincial_seat".into(),
                    target_id: gpl.clone(),
                    residual_bp: inv_res,
                    priority_cap_bp: inv_pri,
                    sweetener_cr: inv_sw,
                });
            }
            if !invites.is_empty() {
                out.push((
                    seat.clone(),
                    SeatCommand::OfferCapitalCompact {
                        monopoly_sectors: vec![
                            crate::v2::types::FirmSector::HiTech,
                            crate::v2::types::FirmSector::MachineWorks,
                        ],
                        preferred_pool_cap_bp: pref_cap,
                        governor_rebate_bp: gov_reb,
                        periphery_labor_attachment: true,
                        customs_ideology_quarantine: true,
                        invites,
                        expiry_months: exp_m,
                    },
                ));
            }
        }

        // 6. Ceremonial Wings (Sanctum Prelate / Living Deity / Hall of Laureates / Great Dictator)
        if prelate_mode == "living_deity" {
            out.push((
                seat.clone(),
                SeatCommand::AppointCouncilSeat {
                    seat_kind: "prelate".into(),
                    seat_id: "prelate".into(),
                    holder_kind: "living_deity".into(),
                    holder_id: None,
                },
            ));
        } else if prelate_mode == "notable" {
            let cand = world.society.polities.get(&pid).and_then(|ps| {
                ps.wings
                    .notable_pool
                    .iter()
                    .find(|n| {
                        n.emigrated_to.is_none()
                            && n.archetype == NotableArchetype::EcclesiasticalHead
                    })
                    .or_else(|| ps.wings.notable_pool.iter().find(|n| n.emigrated_to.is_none()))
                    .map(|n| n.id.clone())
            });
            if let Some(cid) = cand {
                out.push((
                    seat.clone(),
                    SeatCommand::AppointCouncilSeat {
                        seat_kind: "prelate".into(),
                        seat_id: "prelate".into(),
                        holder_kind: "notable".into(),
                        holder_id: Some(cid),
                    },
                ));
            }
        }

        if laureate_mode == "self_crown_one" {
            out.push((
                seat.clone(),
                SeatCommand::AppointCouncilSeat {
                    seat_kind: "laureate".into(),
                    seat_id: "grand_philosopher".into(),
                    holder_kind: "crown".into(),
                    holder_id: None,
                },
            ));
        } else if laureate_mode == "appoint_notables" {
            if let Some(ps) = world.society.polities.get(&pid) {
                for arch in NotableArchetype::LAUREATES {
                    let vacant = matches!(
                        ps.wings.laureate_seats.get(&arch),
                        None | Some(CeremonialSeatState::Vacant)
                    );
                    if !vacant {
                        continue;
                    }
                    if let Some(cand) = ps
                        .wings
                        .notable_pool
                        .iter()
                        .find(|n| n.emigrated_to.is_none() && n.archetype == arch)
                    {
                        let sid = match arch {
                            NotableArchetype::GrandPhilosopher => "grand_philosopher",
                            NotableArchetype::LaureateOfLetters => "laureate_of_letters",
                            NotableArchetype::ChiefSavant => "chief_savant",
                            NotableArchetype::MasterArtisan => "master_artisan",
                            NotableArchetype::EcclesiasticalHead => continue,
                        };
                        out.push((
                            seat.clone(),
                            SeatCommand::AppointCouncilSeat {
                                seat_kind: "laureate".into(),
                                seat_id: sid.into(),
                                holder_kind: "notable".into(),
                                holder_id: Some(cand.id.clone()),
                            },
                        ));
                    }
                }
            }
        }

        // 7. Phase 3 Bounded Complementary-Pair Institutional AI (strictly public observations ONLY — ZERO hidden_truth!)
        if let Some(ps) = world.society.polities.get(&pid) {
            let pol_cash_cr = world
                .ledger
                .balance(&crate::v2::types::AccountId::Polity(pid.clone()))
                .raw()
                / 1_000;
            let op_cnt = world
                .galaxy
                .planets
                .values()
                .filter(|pl| {
                    pl.stage == ColonizationStage::Operational
                        && pl.owner_polity.as_deref() == Some(pid.as_str())
                })
                .count();
            let at_war = world.polities.get(&pid).is_some_and(|pol| {
                pol.diplomacy
                    .values()
                    .any(|d| matches!(d, crate::v2::types::DiplomaticState::War { .. }))
            });
            let total_disc_b: i64 = ps.research_plan.discipline_budgets_cr.values().copied().sum();
            let focus_str = ps.directive.focus.as_str();
            let swarm_crisis = world.governance.void_swarm.stage
                == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
            let all_methods_unlocked = ps.research_plan.unlocked_methods.len() >= 8;
            let monthly_tax_cr = world
                .polities
                .get(&pid)
                .map(|p| (p.last_monthly_tax_revenue.raw() / 1_000).max(0))
                .unwrap_or(0);

            // 7a. Rational fiscal budgeting: pause discipline spend during existential war / once all
            // methods unlocked; in peacetime scale strictly to <= 12% of actual monthly tax revenue!
            if (at_war || swarm_crisis || all_methods_unlocked) && total_disc_b > 0 {
                let mut zeros = std::collections::BTreeMap::new();
                for d in ["psychology", "sociology", "economics", "education", "political_science"] {
                    zeros.insert(d.to_string(), 0);
                }
                out.push((
                    seat.clone(),
                    SeatCommand::SetSocialResearchPlan {
                        discipline_budgets: zeros,
                        active_method_id: None,
                    },
                ));
            } else if total_disc_b == 0 && !at_war && !swarm_crisis && !all_methods_unlocked && pol_cash_cr >= 450 {
                let cap_total = ((monthly_tax_cr * 12) / 100).clamp(15, 45);
                let mut budgets = std::collections::BTreeMap::new();
                let (w1, w2, w3, w4, w5, target_m) = if op_cnt >= 3 {
                    (14, 16, 28, 16, 26, "verify_delivery")
                } else if focus_str.contains("silicon") || focus_str.contains("enlightenment") {
                    (26, 18, 18, 26, 12, "blind_merit_screen")
                } else {
                    (20, 22, 22, 18, 18, "honor_citation")
                };
                budgets.insert("psychology".to_string(), (cap_total * w1 / 100).max(2));
                budgets.insert("sociology".to_string(), (cap_total * w2 / 100).max(2));
                budgets.insert("economics".to_string(), (cap_total * w3 / 100).max(2));
                budgets.insert("education".to_string(), (cap_total * w4 / 100).max(2));
                budgets.insert("political_science".to_string(), (cap_total * w5 / 100).max(2));
                out.push((
                    seat.clone(),
                    SeatCommand::SetSocialResearchPlan {
                        discipline_budgets: budgets,
                        active_method_id: Some(target_m.to_string()),
                    },
                ));
            } else if ps.active_studies.is_empty() && ps.completed_studies.is_empty() && !at_war && !swarm_crisis && pol_cash_cr >= 750 {
                // 7b. Launch a 4-school competing empirical study once affordable
                let topic = if op_cnt >= 3 {
                    "noble_ore_supply_compact"
                } else {
                    "research_talent_pipeline"
                };
                out.push((
                    seat.clone(),
                    SeatCommand::LaunchCompetingStudy {
                        topic_id: topic.to_string(),
                        school_ids: Vec::new(),
                        budget_cr: 160,
                        months: 18,
                        idempotency_key: format!("ai_study_{pid}_{month}"),
                    },
                ));
            } else {
                // 7c. Complementary-pair domain blueprint synthesis once methods unlock!
                let u = &ps.research_plan.unlocked_methods;
                let data = world.data();
                let mut emit_pair = |dom: institutions::InstitutionDomain,
                                     name: &str,
                                     axes: institutions::TypedInstitutionAxes9,
                                     nodes: Vec<String>| {
                    let mut dag = institutions::MethodDag { nodes, edges: Vec::new() };
                    dag.canonicalize();
                    let vid = institutions::canonical_institution_hash(dom, &axes, &dag);
                    out.push((
                        seat.clone(),
                        SeatCommand::SaveInstitutionBlueprint {
                            domain: dom.key().to_string(),
                            name_zh: name.to_string(),
                            axes,
                            method_dag: dag,
                            idempotency_key: format!("ai_bp_{pid}_{vid}"),
                        },
                    ));
                    out.push((
                        seat.clone(),
                        SeatCommand::SubmitInstitutionForEnactment {
                            blueprint_version_id: vid,
                            scope_kind: "empire_wide".to_string(),
                            scope_planet_id: None,
                            rules_rev: 0,
                            idempotency_key: format!("ai_en_{pid}_{month}_{}", dom.key()),
                        },
                    ));
                };

                if !ps.enacted_by_domain.contains_key(&institutions::InstitutionDomain::ResearchAndTalent)
                    && u.contains_key("blind_merit_screen")
                {
                    let mut ax = institutions::TypedInstitutionAxes9::default_for_domain(data, institutions::InstitutionDomain::ResearchAndTalent);
                    let mut nodes = vec!["blind_merit_screen".to_string()];
                    if u.contains_key("peer_review_autonomy") && !focus_str.contains("orthodox") {
                        ax.incentives = institutions::TypedAxisChoice::single("autonomy_grant");
                        ax.org_structure = institutions::TypedAxisChoice::single("autonomous_labs");
                        ax.talent_selection = institutions::TypedAxisChoice::single("merit_track");
                        ax.information_flow = institutions::TypedAxisChoice::single("open_public");
                        nodes.push("peer_review_autonomy".to_string());
                    } else if u.contains_key("honor_citation") {
                        ax.incentives = institutions::TypedAxisChoice::single("honor");
                        ax.talent_selection = institutions::TypedAxisChoice::single("open_exam");
                        nodes.push("honor_citation".to_string());
                    }
                    if u.contains_key("cross_audit") {
                        nodes.push("cross_audit".to_string());
                    }
                    emit_pair(institutions::InstitutionDomain::ResearchAndTalent, "帝国科研人才法典", ax, nodes);
                } else if op_cnt >= 2
                    && !ps.enacted_by_domain.contains_key(&institutions::InstitutionDomain::ResourceConsortium)
                    && u.contains_key("verify_delivery")
                    && u.contains_key("property_registry")
                {
                    let ax = institutions::TypedInstitutionAxes9::default_for_domain(data, institutions::InstitutionDomain::ResourceConsortium);
                    let mut nodes = vec!["verify_delivery".to_string(), "property_registry".to_string()];
                    if u.contains_key("cross_audit") {
                        nodes.push("cross_audit".to_string());
                    }
                    emit_pair(institutions::InstitutionDomain::ResourceConsortium, "星区联合持股供矿法", ax, nodes);
                } else if !ps.enacted_by_domain.contains_key(&institutions::InstitutionDomain::CorporateGovernance)
                    && u.contains_key("property_registry")
                    && u.contains_key("cross_audit")
                {
                    let ax = institutions::TypedInstitutionAxes9::default_for_domain(data, institutions::InstitutionDomain::CorporateGovernance);
                    emit_pair(
                        institutions::InstitutionDomain::CorporateGovernance,
                        "帝国公司产权与审计法",
                        ax,
                        vec!["property_registry".to_string(), "cross_audit".to_string()],
                    );
                } else if !ps.enacted_by_domain.contains_key(&institutions::InstitutionDomain::MilitaryOrganization)
                    && u.contains_key("honor_citation")
                    && u.contains_key("task_command_delegation")
                {
                    let mut ax = institutions::TypedInstitutionAxes9::default_for_domain(data, institutions::InstitutionDomain::MilitaryOrganization);
                    ax.org_structure = institutions::TypedAxisChoice::single("decentralized");
                    ax.decision_making = institutions::TypedAxisChoice::single("consultative");
                    emit_pair(
                        institutions::InstitutionDomain::MilitaryOrganization,
                        "荣誉任务式建军纲要",
                        ax,
                        vec!["honor_citation".to_string(), "task_command_delegation".to_string()],
                    );
                } else if !ps.enacted_by_domain.contains_key(&institutions::InstitutionDomain::FiscalAndAdministration)
                    && u.contains_key("cross_audit")
                    && u.contains_key("escrow_milestone")
                {
                    let ax = institutions::TypedInstitutionAxes9::default_for_domain(data, institutions::InstitutionDomain::FiscalAndAdministration);
                    emit_pair(
                        institutions::InstitutionDomain::FiscalAndAdministration,
                        "帝国财政交叉审计典章",
                        ax,
                        vec!["cross_audit".to_string(), "escrow_milestone".to_string()],
                    );
                }
            }
        }
    }
    out
}

/// Authoritative dispatcher for all 11 Lord Society & Royal Council `SeatCommand`s.
pub fn apply_society_command(
    world: &mut WorldV2,
    polity_id: &str,
    cmd: &SeatCommand,
) -> Result<String, CoreError> {
    ensure_society_initialized(world);
    match cmd {
        SeatCommand::LaunchSocialSurvey {
            target_kind,
            target_id,
            focus_strata,
            budget_cr,
        } => academy::apply_launch_survey(
            world,
            polity_id,
            target_kind,
            target_id,
            focus_strata,
            *budget_cr,
        ),
        SeatCommand::RegisterPracticeVersion {
            base_practice_id,
            amendments,
        } => {
            let ver =
                ecology::register_practice_version(world, polity_id, base_practice_id, amendments)?;
            Ok(format!("条款已应用 · {}", ver.label_zh))
        }
        SeatCommand::StartSocialPilot {
            version_id,
            treatment_planet_id,
            mode,
            control_planet_id,
            budget_cr,
            months,
        } => academy::apply_start_pilot(
            world,
            polity_id,
            version_id,
            treatment_planet_id,
            mode,
            control_planet_id.clone(),
            *budget_cr,
            *months,
        ),
        SeatCommand::CancelSocialPilot { pilot_id } => {
            academy::apply_cancel_pilot(world, polity_id, pilot_id)
        }
        SeatCommand::SetSocialSteering {
            version_id,
            posture,
            scope_kind,
            scope_planet_id,
            monthly_budget_cap_cr,
        } => {
            let p = SteerPosture::parse(posture).ok_or_else(|| {
                CoreError::InvalidAction(format!("无效引导姿态 posture={posture}"))
            })?;
            let scope = PolicyScope::parse(scope_kind, scope_planet_id.clone()).ok_or_else(|| {
                CoreError::InvalidAction(format!("无效作用范围 scope_kind={scope_kind}"))
            })?;
            ecology::apply_set_social_steering(
                world,
                polity_id,
                version_id,
                p,
                scope,
                *monthly_budget_cap_cr,
            )
        }
        SeatCommand::SetCivicLineDirective {
            planet_id,
            cultural_media_share_bp,
        } => {
            let owned = world.galaxy.planets.get(planet_id).is_some_and(|p| {
                p.stage == ColonizationStage::Operational
                    && p.owner_polity.as_deref() == Some(polity_id)
            });
            if !owned {
                return Err(CoreError::InvalidAction(format!(
                    "星球 {planet_id} 不属于本国运营领土"
                )));
            }
            let cap_id = world
                .polities
                .get(polity_id)
                .map(|p| p.capital_planet_id.clone())
                .unwrap_or_default();
            let in_compact_fief = planet_id != &cap_id
                && world
                    .society
                    .polities
                    .get(polity_id)
                    .and_then(|ps| ps.active_compact.as_ref())
                    .is_some_and(|c| c.active && c.signatory_planets.contains(planet_id));
            let max_bp = if in_compact_fief {
                world
                    .try_luts()
                    .and_then(|l| l.rule_at("/society_daily/max_media_share_on_compact_fief_bp"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1_500) as u16
            } else {
                world
                    .try_luts()
                    .and_then(|l| l.rule_at("/society_daily/max_media_share_bp"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(8_000) as u16
            };
            let clamped = (*cultural_media_share_bp).min(max_bp);
            if let Some(ps) = world.society.polities.get_mut(polity_id) {
                ps.planet_media_share_bp.insert(planet_id.clone(), clamped);
            }
            Ok(format!(
                "典籍印务配额已设为 {}%（上限 {}%）", clamped / 100, max_bp / 100
            ))
        }
        SeatCommand::OfferCapitalCompact {
            monopoly_sectors,
            preferred_pool_cap_bp,
            governor_rebate_bp,
            periphery_labor_attachment,
            customs_ideology_quarantine,
            invites,
            expiry_months,
        } => compact::apply_offer_capital_compact(
            world,
            polity_id,
            monopoly_sectors.clone(),
            *preferred_pool_cap_bp,
            *governor_rebate_bp,
            *periphery_labor_attachment,
            *customs_ideology_quarantine,
            invites.clone(),
            *expiry_months,
        ),
        SeatCommand::TerminateCapitalCompact { compact_id } => {
            compact::apply_terminate_capital_compact(world, polity_id, compact_id)
        }
        SeatCommand::AmendCouncilCharter {
            charter,
            force_override,
        } => council::apply_amend_council_charter(world, polity_id, charter.clone(), *force_override),
        SeatCommand::AppointCouncilSeat {
            seat_kind,
            seat_id,
            holder_kind,
            holder_id,
        } => council::apply_appoint_council_seat(
            world,
            polity_id,
            seat_kind,
            seat_id,
            holder_kind,
            holder_id.as_deref(),
        ),
        SeatCommand::SetContingencyRule {
            rule_index,
            commodity_id,
            threshold_shortage_bp,
            max_monthly_spend_cr,
            enabled,
        } => council::apply_set_contingency_rule(
            world,
            polity_id,
            *rule_index,
            commodity_id.clone(),
            *threshold_shortage_bp,
            *max_monthly_spend_cr,
            *enabled,
        ),
        SeatCommand::SetCulturalVision { target_profile } => {
            institutions::apply_set_cultural_vision(world, polity_id, target_profile.clone())
        }
        SeatCommand::SetSocialResearchPlan {
            discipline_budgets,
            active_method_id,
        } => studies::apply_set_social_research_plan(
            world,
            polity_id,
            discipline_budgets.clone(),
            active_method_id.clone(),
        ),
        SeatCommand::LaunchCompetingStudy {
            topic_id,
            school_ids,
            budget_cr,
            months,
            idempotency_key,
        } => studies::apply_launch_competing_study(
            world,
            polity_id,
            topic_id,
            school_ids.clone(),
            *budget_cr,
            *months,
            idempotency_key.clone(),
        ),
        SeatCommand::CancelSocialStudy { study_id } => {
            studies::apply_cancel_social_study(world, polity_id, study_id)
        }
        SeatCommand::SaveInstitutionBlueprint {
            domain,
            name_zh,
            axes,
            method_dag,
            idempotency_key,
        } => {
            let dom = institutions::InstitutionDomain::parse(domain).ok_or_else(|| {
                CoreError::InvalidAction(format!("未知制度业务域 domain={domain}"))
            })?;
            institutions::apply_save_institution_blueprint(
                world,
                polity_id,
                dom,
                name_zh.clone(),
                axes.clone(),
                method_dag.clone(),
                idempotency_key.clone(),
            )
        }
        SeatCommand::StartInstitutionPilot {
            blueprint_version_id,
            planet_id,
            months,
            authorized_exposure_cap_cr,
            idempotency_key,
        } => institutions::apply_start_institution_pilot(
            world,
            polity_id,
            blueprint_version_id,
            planet_id,
            *months,
            *authorized_exposure_cap_cr,
            idempotency_key.clone(),
        ),
        SeatCommand::CancelInstitutionPilot { pilot_id } => {
            institutions::apply_cancel_institution_pilot(world, polity_id, pilot_id)
        }
        SeatCommand::SubmitInstitutionForEnactment {
            blueprint_version_id,
            scope_kind,
            scope_planet_id,
            rules_rev,
            idempotency_key,
        } => {
            let scope = PolicyScope::parse(scope_kind, scope_planet_id.clone()).ok_or_else(|| {
                CoreError::InvalidAction(format!("无效制度作用范围 scope_kind={scope_kind}"))
            })?;
            institutions::apply_submit_institution_for_enactment(
                world,
                polity_id,
                blueprint_version_id,
                scope,
                *rules_rev,
                idempotency_key.clone(),
            )
        }
        SeatCommand::RetireInstitution { institution_id } => {
            institutions::apply_retire_institution(world, polity_id, institution_id)
        }
        SeatCommand::CancelInstitutionRollout { runtime_id } => {
            institutions::apply_cancel_institution_rollout(world, polity_id, runtime_id)
        }
        SeatCommand::ProclaimAscension { route_id } => {
            ascension_crisis::apply_proclaim_ascension(world, polity_id, route_id)
        }
        _ => Err(CoreError::InvalidAction("非社会科学指令".into())),
    }
}
