//! Ascension Phase-Transition Signals & Causal Wild Crisis Intents (`ascension_crisis.rs`).
//!
//! Strictly 3-Layer Separated:
//! - Layer-1 JSON (`data/v2/society/compact_and_ascension.json -> ascension_rules / ascension_routes`):
//!   route list, coverage thresholds, material intensity weights, and blowback accumulation/decay params.
//! - Layer-2 Lua (`scripts/v2/society/ascension.lua -> evaluate_polity_ascension_month`):
//!   all 4 routes' material intensity formulas (using REAL food stocks, real Gene Paladin regiments,
//!   real machinery K, real literacy & media affordability), sustained hysteresis, and blowback dynamics.
//! - Layer-3 Rust (this module): pure raw-metric gathering + deterministic state/intent commit!

use std::collections::BTreeMap;

use serde_json::json;

use crate::v2::daily_pool;
use crate::v2::patent_ecosystem::TechFrontier;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::state::{
    AscensionCrisisStage, AscensionRouteState, CrisisIntent, PhaseTransitionHook,
};
use crate::CoreError;
use crate::v2::types::{ColonizationStage, OwnerId, WorldV2};

fn parse_stage(s: &str) -> AscensionCrisisStage {
    match s {
        "rumor" => AscensionCrisisStage::Rumor,
        "outbreak_intent_queued" => AscensionCrisisStage::OutbreakIntentQueued,
        "outbreak_active" => AscensionCrisisStage::OutbreakActive,
        "contained" => AscensionCrisisStage::Contained,
        _ => AscensionCrisisStage::Dormant,
    }
}

fn stage_as_str(st: AscensionCrisisStage) -> &'static str {
    match st {
        AscensionCrisisStage::Dormant => "dormant",
        AscensionCrisisStage::Rumor => "rumor",
        AscensionCrisisStage::OutbreakIntentQueued => "outbreak_intent_queued",
        AscensionCrisisStage::OutbreakActive => "outbreak_active",
        AscensionCrisisStage::Contained => "contained",
    }
}

fn layer_as_str(layer: crate::v2::society::state::SocialLayer) -> &'static str {
    match layer {
        crate::v2::society::state::SocialLayer::OntologyFaith => "ontology_faith",
        crate::v2::society::state::SocialLayer::CultureEpistemology => "culture_epistemology",
        crate::v2::society::state::SocialLayer::PoliticalIdeology => "political_ideology",
        crate::v2::society::state::SocialLayer::InstitutionalDecree => "institutional_decree",
    }
}

pub fn evaluate_ascension_signals_and_intents(world: &mut WorldV2) -> Vec<String> {
    let mach_k_by_pl = crate::v2::society::strata::sum_machinery_k_by_planet_owned(world);
    evaluate_ascension_signals_and_intents_with_mach(world, &mach_k_by_pl)
}

pub fn evaluate_ascension_signals_and_intents_with_mach(
    world: &mut WorldV2,
    mach_k_by_pl: &BTreeMap<String, i64>,
) -> Vec<String> {
    let mut notes = Vec::new();
    let month = world.clock.month_index();

    let lut_i64 = |ptr: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let media_base = lut_i64("/society_daily/media_afford_base_bp", 3_500);
    let media_w = lut_i64("/society_daily/media_afford_share_weight_bp", 8_000);
    let media_floor = lut_i64("/society_daily/media_floor_afford_bp", 2_500);
    let def_media_share = lut_i64("/society_daily/default_planet_media_share_bp", 2_000);

    let data = world.data_arc();
    let polity_ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .cloned()
        .collect();

    // Pre-index operational planets & embarked Gene Paladins ONCE across the galaxy (O(planets + ships) instead of O(polities * (planets + ships)))!
    let mut op_planets_by_polity: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational {
            if let Some(own) = pl.owner_polity.as_deref() {
                op_planets_by_polity.entry(own).or_default().push(pl.id.as_str());
            }
        }
    }
    let mut embarked_paladins_by_polity: BTreeMap<&str, i64> = BTreeMap::new();
    for (ship_id, slices) in &world.governance.ground_warfare.ship_ground_slices {
        if let Some(s) = world.assets.ships.get(ship_id) {
            if s.hp_milli > 0 {
                if let OwnerId::Polity(ref own_pid) = s.owner {
                    for sl in slices {
                        if sl.canonical_unit_id() == "gene_paladin" {
                            *embarked_paladins_by_polity
                                .entry(own_pid.as_str())
                                .or_insert(0) += sl.heads;
                        }
                    }
                }
            }
        }
    }

    let trade_pact_lag = data
        .i64_at(
            "/society/compact_and_ascension/ascension_rules/trade_pact_tech_lag_gens",
            1,
        )
        .clamp(0, 6) as u8;

    // Pre-index each MegaCorp's effective frontier generations ONCE across the galaxy
    // so domestic corps, domestic specialty vendors, open public-pool patents, and TradePact
    // partner MegaCorps diffuse frontier capability structurally (zero `"corp_{pid}"` hardcoding!).
    let mut corp_frontier_gens: Vec<(String, BTreeMap<TechFrontier, u8>)> =
        Vec::with_capacity(world.corps.len());
    for c in world.corps.values() {
        let mut gens = BTreeMap::new();
        for frontier in TechFrontier::ALL {
            let g = world
                .contracts
                .patent_ecosystem
                .effective_corp_frontier_gen_with_data(&c.id, frontier, &data);
            gens.insert(frontier, g);
        }
        corp_frontier_gens.push((c.host_polity_id.clone(), gens));
    }

    // Gather per-polity read-only payloads sorted strictly by PolityId
    let mut tasks: Vec<(String, String, serde_json::Value)> = Vec::with_capacity(polity_ids.len());
    for pid in polity_ids {
        let Some(pol) = world.polities.get(&pid) else {
            continue;
        };
        let cap_sys = pol.capital_system_id.clone();

        let owned_planets: &[&str] = op_planets_by_polity
            .get(pid.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let p_cnt = owned_planets.len().max(1) as i64;

        let mut total_mach_k_raw = 0i64;
        let mut total_ai_cores_milli = 0i64;
        let mut total_lit_bp = 0i64;
        let mut total_media_aff_bp = 0i64;
        let mut total_food_stock_milli = 0i64;
        let mut total_paladin_heads = embarked_paladins_by_polity
            .get(pid.as_str())
            .copied()
            .unwrap_or(0);

        for &pl_id in owned_planets {
            let mach_raw: i64 = mach_k_by_pl.get(pl_id).copied().unwrap_or(0);
            total_mach_k_raw = total_mach_k_raw.saturating_add(mach_raw);
            total_ai_cores_milli = total_ai_cores_milli.saturating_add(
                crate::v2::society::strata::planet_real_resource_stock_milli(
                    world, &pid, pl_id, "ai_cores",
                ),
            );
            if let Some(sv) = world.society.strata.planet_civilians.get(pl_id) {
                total_lit_bp += i64::from(sv.literate_plus_bp());
            }
            let m_share = world
                .society
                .polities
                .get(&pid)
                .and_then(|ps| ps.planet_media_share_bp.get(pl_id).copied())
                .map(i64::from)
                .unwrap_or(def_media_share);
            total_media_aff_bp += (media_base + (m_share * media_w) / 10_000).clamp(media_floor, 10_000);
            total_food_stock_milli = total_food_stock_milli.saturating_add(
                crate::v2::society::strata::planet_real_resource_stock_milli(
                    world, &pid, pl_id, "food",
                ),
            );
            if let Some(pf) = world.governance.ground_warfare.planet_forces.get(pl_id) {
                for sl in &pf.garrison_slices {
                    if sl.canonical_unit_id() == "gene_paladin" {
                        total_paladin_heads += sl.heads;
                    }
                }
            }
        }
        let paladin_regiments = total_paladin_heads / 100;

        let mut corp_gens: BTreeMap<String, u8> = BTreeMap::new();
        for frontier in TechFrontier::ALL {
            // 1. Public-pool galactic patents accessible to every polity.
            let mut gen = world
                .contracts
                .patent_ecosystem
                .public_pool_gen
                .get(&frontier)
                .copied()
                .unwrap_or(1)
                .max(1);
            // 2. Domestic hosted MegaCorps (full gen) + TradePact partner MegaCorps (with configured diffusion lag).
            for (host_pid, c_gens) in &corp_frontier_gens {
                let cg = c_gens.get(&frontier).copied().unwrap_or(1);
                if host_pid == &pid {
                    gen = gen.max(cg);
                } else if matches!(
                    pol.diplomacy.get(host_pid),
                    Some(crate::v2::types::DiplomaticState::TradePact)
                ) {
                    gen = gen.max(cg.saturating_sub(trade_pact_lag).max(1));
                }
            }
            // 3. Domestic specialized component vendors operating inside this polity.
            for v in world.contracts.patent_ecosystem.vendors.values() {
                if v.home_polity_id == pid
                    && (v.primary_frontier == frontier || v.secondary_frontier == Some(frontier))
                {
                    gen = gen.max(v.tech_gen);
                }
            }
            corp_gens.insert(frontier.slug().to_string(), gen);
        }

        let mut practice_stats: Vec<serde_json::Value> = Vec::new();
        let mut current_states: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
        if let Some(ps) = world.society.polities.get(&pid) {
            for (vid, ver) in &ps.practice_versions {
                let mut sum_x = 0u64;
                let mut max_r = 0u16;
                for &pl_id in owned_planets {
                    if let Some(e) = ps.planet_adoptions.get(pl_id).and_then(|m| m.get(vid)) {
                        sum_x += u64::from(e.x_bp);
                        max_r = max_r.max(e.r_bp);
                    }
                }
                let mean_x = (sum_x / p_cnt as u64) as u32;
                let capital_x = ps
                    .planet_adoptions
                    .get(&pol.capital_planet_id)
                    .and_then(|m| m.get(vid))
                    .map(|e| e.x_bp)
                    .unwrap_or(0);
                practice_stats.push(json!({
                    "base_practice_id": ver.base_practice_id,
                    "layer": layer_as_str(ver.layer),
                    "mean_x_bp": mean_x,
                    "capital_x_bp": capital_x,
                    "max_r_bp": max_r,
                }));
            }
            for (rid, st) in &ps.ascension_routes {
                current_states.insert(
                    rid.clone(),
                    json!({
                        "sustained_months": st.sustained_months,
                        "eligible": st.eligible,
                        "blowback_pressure_bp": st.blowback_pressure_bp,
                        "crisis_stage": stage_as_str(st.crisis_stage),
                        "last_crisis_month": st.last_crisis_month.map(i64::from).unwrap_or(-1),
                    }),
                );
            }
        }

        // Label-free matured institutional trait signals (closes B5 item #5!)
        let mut inst_enacted_cnt = 0i64;
        let mut inst_silicon_bp = 0i64;
        let mut inst_noosphere_bp = 0i64;
        let mut inst_bio_bp = 0i64;
        let mut inst_cosmo_bp = 0i64;
        if let Some(ps) = world.society.polities.get(&pid) {
            for rt_id in ps.enacted_by_domain.values() {
                if let Some(rt) = ps.institution_runtimes.get(rt_id) {
                    if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                        inst_enacted_cnt += 1;
                        let rel = i64::from(rt.series_reliability_bp);
                        if bp.method_dag.has_method("cross_audit") || bp.method_dag.has_method("escrow_milestone") {
                            inst_silicon_bp += rel;
                        }
                        if bp.method_dag.has_method("peer_review_autonomy") || bp.method_dag.has_method("honor_citation") {
                            inst_noosphere_bp += rel;
                        }
                        if bp.method_dag.has_method("verify_delivery") || bp.method_dag.has_method("task_command_delegation") {
                            inst_bio_bp += rel;
                        }
                        if bp.method_dag.has_method("property_registry") || bp.method_dag.has_method("blind_merit_screen") {
                            inst_cosmo_bp += rel;
                        }
                    }
                }
            }
        }

        tasks.push((
            pid,
            cap_sys,
            json!({
                "month": month,
                "avg_mach_k_raw": total_mach_k_raw / p_cnt,
                "avg_ai_cores_milli": total_ai_cores_milli / p_cnt,
                "avg_lit_bp": total_lit_bp / p_cnt,
                "avg_media_afford_bp": total_media_aff_bp / p_cnt,
                "avg_food_stock_milli": total_food_stock_milli / p_cnt,
                "paladin_regiments": paladin_regiments,
                "corp_gens_by_frontier": corp_gens,
                "practice_stats": practice_stats,
                "current_states": current_states,
                "institutional_signals": {
                    "enacted_domains": inst_enacted_cnt,
                    "silicon_forge": inst_silicon_bp,
                    "noosphere_awakening": inst_noosphere_bp,
                    "bio_ascendancy": inst_bio_bp,
                    "cosmopolitan_ark": inst_cosmo_bp,
                },
            }),
        ));
    }

    // LPT sort by practice_stats size descending so heaviest polities start immediately;
    // sort results back by `pid` ascending for 100% deterministic commit!
    tasks.sort_by(|a, b| {
        let wa = a.2["practice_stats"].as_array().map_or(0, Vec::len);
        let wb = b.2["practice_stats"].as_array().map_or(0, Vec::len);
        wb.cmp(&wa).then_with(|| a.0.cmp(&b.0))
    });

    let mut eval_results: Vec<(String, String, Option<serde_json::Value>)> = if tasks.len() >= 2 {
        daily_pool::daily_par_map(&tasks, |(pid, cap_sys, payload)| {
            let out = eval_data_lua_policy(
                &data,
                "society/ascension.lua",
                "evaluate_polity_ascension_month",
                payload,
            )
            .ok();
            (pid.clone(), cap_sys.clone(), out)
        })
    } else {
        tasks
            .iter()
            .map(|(pid, cap_sys, payload)| {
                let out = eval_data_lua_policy(
                    &data,
                    "society/ascension.lua",
                    "evaluate_polity_ascension_month",
                    payload,
                )
                .ok();
                (pid.clone(), cap_sys.clone(), out)
            })
            .collect()
    };
    eval_results.sort_by(|a, b| a.0.cmp(&b.0));

    for (pid, cap_sys, lua_opt) in eval_results {
        let Some(lua_out) = lua_opt else {
            continue;
        };

        let Some(routes_arr) = lua_out["routes"].as_array() else {
            continue;
        };
        for row in routes_arr {
            let Some(route_id) = row["route_id"].as_str() else {
                continue;
            };
            let label_zh = row["label_zh"].as_str().unwrap_or(route_id).to_string();
            let blockers: Vec<String> = row["blockers_zh"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let last_cm_raw = row["last_crisis_month"].as_i64().unwrap_or(-1);
            let last_cm = if last_cm_raw >= 0 {
                Some(last_cm_raw as u32)
            } else {
                None
            };

            if let Some(ps) = world.society.polities.get_mut(&pid) {
                let st = ps
                    .ascension_routes
                    .entry(route_id.to_string())
                    .or_insert_with(|| AscensionRouteState {
                        route_id: route_id.to_string(),
                        label_zh: label_zh.clone(),
                        ..Default::default()
                    });
                st.label_zh = label_zh.clone();
                st.covered_layers = row["covered_layers"].as_u64().unwrap_or(0) as u8;
                st.tag_coverage_bp = row["tag_coverage_bp"].as_u64().unwrap_or(0) as u32;
                st.material_coverage_bp = row["material_coverage_bp"].as_u64().unwrap_or(0) as u16;
                st.blockers_zh = blockers;
                st.sustained_months = row["sustained_months"].as_u64().unwrap_or(0) as u16;
                st.eligible = row["eligible"].as_bool().unwrap_or(false);
                st.blowback_pressure_bp = row["blowback_pressure_bp"].as_u64().unwrap_or(0) as u16;
                st.crisis_stage = parse_stage(row["crisis_stage"].as_str().unwrap_or("dormant"));
                st.last_crisis_month = last_cm;
            }

            if row["emit_hook"].as_bool().unwrap_or(false) {
                let sust_req = row["sustained_months_required"].as_u64().unwrap_or(12);
                let summary_zh = format!(
                    "【文明相变就绪】{pid} 在「{label_zh}」轨道跨越三层共振并持续达标 {sust_req} 月！"
                );
                notes.push(summary_zh.clone());
                world.society.phase_transition_hooks.push(PhaseTransitionHook {
                    polity_id: pid.clone(),
                    route_id: route_id.to_string(),
                    triggered_month: month,
                    summary_zh,
                });
            }

            if row["emit_intent"].as_bool().unwrap_or(false) {
                let wild_faction = row["wild_faction"].as_str().unwrap_or("").to_string();
                let trigger_bp = row["blowback_trigger_bp"].as_u64().unwrap_or(7_500) as u16;
                if !wild_faction.is_empty() {
                    notes.push(format!(
                        "【飞升危机反噬信号】{pid} 在「{label_zh}」轨道失控，已向统一危机导演提交 {wild_faction} 增压意图！"
                    ));
                    world.society.pending_crisis_intents.push(CrisisIntent {
                        intent_id: format!("asc_intent_{pid}_{route_id}_{month}"),
                        route_id: route_id.to_string(),
                        wild_faction_id: wild_faction,
                        source_polity_id: pid.clone(),
                        target_system_id: cap_sys.clone(),
                        pressure_bp: trigger_bp,
                        created_month: month,
                        consumed: false,
                    });
                }
            }
        }
    }

    notes
}

/// Authoritative Lord command to formally proclaim an eligible Civilization Ascension route.
/// Applies real emergent phase-transition state (proclaimed flag + blowback impulse toward the
/// corresponding wild crisis + route-specific institutional/demographic/productive shifts read
/// from Layer-1 JSON `compact_and_ascension.json -> ascension_rules`).
pub fn apply_proclaim_ascension(
    world: &mut WorldV2,
    polity_id: &str,
    route_id: &str,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let route_def = data
        .section(&format!("/society/compact_and_ascension/ascension_routes/{route_id}"))
        .ok_or_else(|| CoreError::InvalidAction(format!("未知飞升星途：{route_id}")))?;
    let label_zh = route_def["label_zh"]
        .as_str()
        .unwrap_or(route_id)
        .to_string();
    let wild_faction = route_def["wild_faction"].as_str().unwrap_or("").to_string();
    let impulse_bp = data
        .i64_at(
            "/society/compact_and_ascension/ascension_rules/proclamation_blowback_impulse_bp",
            1_800,
        )
        .clamp(0, 5_000) as u16;
    let trigger_bp = route_def["blowback_trigger_bp"].as_u64().unwrap_or(7_500) as u16;
    let month = world.clock.month_index();
    let pol_name = world
        .polities
        .get(polity_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| polity_id.to_string());
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.clone())
        .unwrap_or_default();

    let (new_blowback, trigger_crisis) = {
        let ps = world
            .society
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        let Some(st) = ps.ascension_routes.get_mut(route_id) else {
            return Err(CoreError::InvalidAction(format!(
                "「{label_zh}」尚未生成月度相变评估，请先推进至少 1 个月。"
            )));
        };
        if st.proclaimed {
            return Err(CoreError::InvalidAction(format!(
                "本国已正式开启「{label_zh}」文明飞升，无需重复宣告。"
            )));
        }
        if !st.eligible {
            let reason = if st.blockers_zh.is_empty() {
                "尚未满足跨层共振、物质承载与持续月数条件".to_string()
            } else {
                st.blockers_zh.join("；")
            };
            return Err(CoreError::InvalidAction(format!(
                "「{label_zh}」尚未就绪：{reason}"
            )));
        }
        st.proclaimed = true;
        st.proclaimed_month = Some(month);
        st.blowback_pressure_bp = st.blowback_pressure_bp.saturating_add(impulse_bp).min(10_000);
        if route_id == "silicon_forge" {
            ps.runtime.silicon_coprocessor_online = true;
        }
        let trig = !wild_faction.is_empty() && st.blowback_pressure_bp >= trigger_bp;
        if trig {
            st.crisis_stage = AscensionCrisisStage::OutbreakIntentQueued;
            st.last_crisis_month = Some(month);
        }
        (st.blowback_pressure_bp, trig)
    };

    if trigger_crisis && !wild_faction.is_empty() {
        world.society.pending_crisis_intents.push(CrisisIntent {
            intent_id: format!("asc_proclaim_{polity_id}_{route_id}_{month}"),
            route_id: route_id.to_string(),
            wild_faction_id: wild_faction,
            source_polity_id: polity_id.to_string(),
            target_system_id: cap_sys,
            pressure_bp: new_blowback,
            created_month: month,
            consumed: false,
        });
    }

    let summary_zh = format!(
        "【文明飞升宣告】{pol_name} 正式跨入「{label_zh}」文明相变纪元（当前反噬压 {}.{}%）！",
        new_blowback / 100,
        (new_blowback % 100) / 10
    );
    world.society.phase_transition_hooks.push(PhaseTransitionHook {
        polity_id: polity_id.to_string(),
        route_id: route_id.to_string(),
        triggered_month: month,
        summary_zh: summary_zh.clone(),
    });
    Ok(summary_zh)
}
