//! Social Academy Empirical Loop (`Survey -> RegisterPracticeVersion -> StartPilot -> CancelPilot`)
//! and Compile-Time Isolated `preview_society(&SeatObservation, ...)` Zero-Mental-Math Diagnostics.
//!
//! Hard Invariants (`06_final_design.md §2.2 / §3.4`):
//! - `preview_society` physically accepts `&SeatObservation` ONLY — NEVER `&WorldV2`!
//! - Identical `SeatObservation` with mutated hidden truth (`greed_bp`, `death_month`, undetected
//!   `UndergroundPact`, `cosmic_truth`) produces byte-exact identical `SocietyPreview`!
//! - Daily tick uses `BTreeMap<u64, Vec<String>>` expiry-bucket index (`O(1)` quiet days, `O(k)` expiry days,
//!   `DailyLuaCalls == 0`).
//! - Pilots bind immutable `(version_id, bundle_hash, baseline_snapshot)`; amending creates a brand-new
//!   version that NEVER inherits old pilot reports.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::{council, domain_bits, ecology};
use crate::v2::society::state::{
    ActivePilot, CivilStratum, DiagnosticActionBtn, DiagnosticCard, PilotDesignMode,
    PilotEvidenceGrade, PilotReport, PlanetPublicObs, SeatObservation, SocietyPreview,
    SurveyRecord, SurveyTarget,
};
use crate::v2::types::{
    AccountId, ColonizationStage, DiplomaticState, PlanetGovernance, SeatCommand, WorldV2,
    DAYS_PER_MONTH_V2,
};

/// Build strictly allowlisted public `SeatObservation` (ZERO `vtruth`, ZERO `greed_bp`,
/// ZERO `death_month`, ZERO undetected `UndergroundPact`, ZERO `cosmic_truth`!).
pub fn build_seat_observation(world: &WorldV2, polity_id: &str) -> SeatObservation {
    let Some(pol) = world.polities.get(polity_id) else {
        return SeatObservation {
            polity_id: polity_id.to_string(),
            day: world.clock.day,
            month: world.clock.month_index(),
            ..Default::default()
        };
    };

    let at_war = pol
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let foreign_trade_partners: BTreeSet<String> = pol
        .diplomacy
        .iter()
        .filter(|(_, d)| matches!(d, DiplomaticState::TradePact))
        .map(|(k, _)| k.clone())
        .collect();

    let ps = world.society.polities.get(polity_id);
    let mut planets: BTreeMap<String, PlanetPublicObs> = BTreeMap::new();
    let mut hop_sum = 0i64;
    let mut op_count = 0u32;

    let lut_i64 = |ptr: &str, fb: i64| -> i64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let default_media_share = lut_i64("/society_daily/default_planet_media_share_bp", 2_000) as u16;
    let media_base = lut_i64("/society_daily/media_afford_base_bp", 3_500);
    let media_weight = lut_i64("/society_daily/media_afford_share_weight_bp", 8_000);
    let media_floor = lut_i64("/society_daily/media_floor_afford_bp", 2_500);
    let mach_k_div = lut_i64("/society_daily/machinery_intensity_k_divisor", 25).max(1);
    let arms_ref = lut_i64("/society_daily/armaments_cover_ref_milli_per_planet", 12_000).max(1);
    let food_ref = lut_i64("/society_daily/food_surplus_ref_milli_per_planet", 25_000).max(1);
    let skilled_target_bp = lut_i64("/society_daily/skilled_target_share_bp", 2_000);
    let visible_top_min_bp = lut_i64("/society_daily/visible_top_practice_min_bp", 200) as u16;
    let threat_war_bp = lut_i64("/society_daily/border_threat_war_bp", 6_500) as u16;
    let threat_peace_bp = lut_i64("/society_daily/border_threat_peace_bp", 1_500) as u16;
    let mach_k_by_pl = crate::v2::society::strata::sum_machinery_k_by_planet(world);

    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational
            || pl.owner_polity.as_deref() != Some(polity_id)
        {
            continue;
        }
        op_count += 1;
        let hops = world
            .governance
            .planets
            .get(&pl.id)
            .map(|g| i64::from(g.effective_hops))
            .unwrap_or(0);
        hop_sum += hops * 1_000;

        let is_capital = pl.id == pol.capital_planet_id;
        let (is_fief, fief_house_id) = match world.governance.planets.get(&pl.id).map(|g| &g.governance)
        {
            Some(PlanetGovernance::FeudalFief { house_id, .. }) => (true, Some(house_id.clone())),
            _ => (false, None),
        };
        let in_compact = ps
            .and_then(|s| s.active_compact.as_ref())
            .is_some_and(|c| c.active && c.signatory_planets.contains(&pl.id));
        let strata = world
            .society
            .strata
            .planet_civilians
            .get(&pl.id)
            .copied()
            .unwrap_or_default();
        let media_share = ps
            .and_then(|s| s.planet_media_share_bp.get(&pl.id).copied())
            .unwrap_or(default_media_share);
        let media_afford_bp = (media_base + (i64::from(media_share) * media_weight) / 10_000)
            .clamp(media_floor, 10_000) as u16;
        let mach_k_raw: i64 = mach_k_by_pl.get(pl.id.as_str()).copied().unwrap_or(0);
        let machinery_intensity_bp = (mach_k_raw / mach_k_div).clamp(0, 10_000) as u16;
        let arms_stock = crate::v2::society::strata::planet_real_resource_stock_milli(
            world,
            polity_id,
            &pl.id,
            "armaments",
        );
        let food_stock = crate::v2::society::strata::planet_real_resource_stock_milli(
            world,
            polity_id,
            &pl.id,
            "food",
        );
        let armaments_cover_bp =
            ((i128::from(arms_stock) * 10_000) / i128::from(arms_ref)).clamp(0, 10_000) as u16;
        let food_surplus_bp =
            ((i128::from(food_stock) * 10_000) / i128::from(food_ref)).clamp(0, 10_000) as u16;

        let telemetry = ps.and_then(|s| s.runtime.telemetry_by_planet.get(&pl.id));
        let (reported_unrest_bp, telemetry_lag_months) = telemetry
            .map(|t| (t.reported_unrest_bp, t.lag_months))
            .unwrap_or((0, 0));

        let mut top_practices: BTreeMap<String, u16> = BTreeMap::new();
        if let Some(adopts) = ps.and_then(|s| s.planet_adoptions.get(&pl.id)) {
            for (vid, entry) in adopts {
                if entry.x_bp >= visible_top_min_bp {
                    top_practices.insert(vid.clone(), entry.x_bp);
                }
            }
        }

        let skilled_target = ((i128::from(strata.total()) * i128::from(skilled_target_bp)) / 10_000) as i64;
        let skilled_shortage_persons = (skilled_target - (strata.skilled + strata.researcher)).max(0);

        planets.insert(
            pl.id.clone(),
            PlanetPublicObs {
                planet_id: pl.id.clone(),
                is_capital,
                is_fief,
                fief_house_id,
                in_compact,
                strata,
                media_afford_bp,
                machinery_intensity_bp,
                armaments_cover_bp,
                food_surplus_bp,
                skilled_shortage_persons,
                reported_unrest_bp,
                telemetry_lag_months,
                top_practices,
            },
        );
    }

    let noble_public_retention: BTreeMap<String, Milli> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id)
        .map(|h| (h.id.clone(), h.last_monthly_retention))
        .collect();

    SeatObservation {
        polity_id: polity_id.to_string(),
        day: world.clock.day,
        month: world.clock.month_index(),
        treasury: world.ledger.balance(&AccountId::Polity(polity_id.to_string())),
        at_war,
        operational_planets: op_count,
        avg_hops_milli: if op_count > 0 {
            hop_sum / i64::from(op_count)
        } else {
            0
        },
        border_threat_bp: if at_war { threat_war_bp } else { threat_peace_bp },
        planets,
        known_versions: ps.map(|s| s.practice_versions.clone()).unwrap_or_default(),
        completed_surveys: ps
            .map(|s| s.surveys.iter().filter(|sv| sv.completed).cloned().collect())
            .unwrap_or_default(),
        channel_rules: council::channel_rules(world, polity_id),
        living_deity: ps.is_some_and(|s| s.wings.living_deity_proclaimed),
        contract_adoption_bp: council::contract_adoption_bp(world, polity_id),
        council_charter: ps.map(|s| s.charter.clone()).unwrap_or_default(),
        noble_public_retention,
        foreign_trade_partners,
        unlocked_methods: ps
            .map(|s| s.research_plan.unlocked_methods.clone())
            .unwrap_or_default(),
        version_link_exposures: ps
            .map(|s| s.version_link_exposures.clone())
            .unwrap_or_default(),
        institution_blueprints: ps
            .map(|s| s.institution_blueprints.clone())
            .unwrap_or_default(),
    }
}

/// Compile-time `vtruth`-isolated zero-mental-math preview (`06_final_design.md §2.2 / §3.4`).
/// Physically accepts ONLY `&SeatObservation` + `&CompiledV2Data` — NEVER `&WorldV2`!
pub fn preview_society(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    obs: &SeatObservation,
    cmd: &SeatCommand,
    horizon_months: u16,
) -> Result<SocietyPreview, CoreError> {
    let _ = horizon_months;
    match cmd {
        SeatCommand::AmendCouncilCharter { charter, force_override } => {
            if let Err(reason) = charter.validate() {
                return Ok(SocietyPreview {
                    charter_valid: Some(false),
                    card: DiagnosticCard {
                        headline_zh: "宪章待修订".into(),
                        red_zh: reason,
                        ..Default::default()
                    },
                    ..Default::default()
                });
            }
            let blocked = !force_override && obs.council_charter
                .domain_requires_assembly_approval(domain_bits::CHARTER_AMEND);
            let risk = council::amendment_resistance(
                data, &obs.council_charter, charter, *force_override,
                obs.noble_public_retention.len(), obs.contract_adoption_bp,
            )?;
            let pressure = risk["opposition_bp"].as_u64().unwrap_or_default() as u16;
            let crisis = risk["triggers_crisis"].as_bool().unwrap_or_default();
            let rules = obs.channel_rules;
            let ministers = council::minister_channels(charter, rules, |_| {});
            let title = charter.emergent_title_zh(obs.living_deity, rules.silicon_online);
            Ok(SocietyPreview {
                ok: !blocked,
                charter_valid: Some(true),
                emergent_regime_zh: Some(title.clone()),
                projected_crown_channels: Some(rules.crown),
                projected_minister_channels: Some(ministers),
                projected_total_channels: Some(rules.crown + ministers),
                projected_chambers_count: Some(charter.chambers.len()),
                opposition_bp: Some(pressure),
                triggers_crisis: Some(crisis),
                card: DiagnosticCard {
                    headline_zh: title,
                    green_zh: format!("皇权 {} · 实权大臣 {}", rules.crown, ministers),
                    red_zh: if blocked {
                        "现行宪章要求议会批准，强行改制将引发反制".into()
                    } else if crisis {
                        "正统危机 · 政变风险".into()
                    } else { String::new() },
                    amber_zh: format!("反制强度 {}%", pressure / 100),
                    ..Default::default()
                },
                ..Default::default()
            })
        }
        SeatCommand::StartSocialPilot {
            version_id,
            treatment_planet_id,
            months,
            budget_cr,
            ..
        } => {
            let Some(pl_obs) = obs.planets.get(treatment_planet_id) else {
                return Err(CoreError::InvalidAction(format!(
                    "公开观察中未找到本国运营星球 {treatment_planet_id}"
                )));
            };
            let ver = obs.known_versions.get(version_id);
            let base_id = ver
                .map(|v| v.base_practice_id.as_str())
                .unwrap_or(version_id.as_str());
            let label_zh = ver
                .map(|v| v.label_zh.clone())
                .unwrap_or_else(|| {
                    data.str_at(
                        &format!("/society/practices_and_strata/practices/{base_id}/label_zh"),
                        base_id,
                    )
                    .to_string()
                });
            let amends = ver.map(|v| v.amendments.as_slice()).unwrap_or(&[]);

            let min_m = data
                .i64_at("/society/practices_and_strata/ecology_rules/pilot_min_months", 2)
                .clamp(1, 12) as u8;
            let max_m = data
                .i64_at("/society/practices_and_strata/ecology_rules/pilot_max_months", 6)
                .clamp(i64::from(min_m), 24) as u8;
            let short_bp = if pl_obs.strata.total() > 0 {
                ((i128::from(pl_obs.skilled_shortage_persons) * 10_000)
                    / i128::from(pl_obs.strata.total()))
                .clamp(0, 10_000) as i64
            } else {
                0
            };
            let drv = eval_data_lua_policy(
                data,
                "society/ecology.lua",
                "evaluate_practice_drivers",
                &json!({
                    "base_practice_id": base_id,
                    "is_capital": pl_obs.is_capital,
                    "is_fief": pl_obs.is_fief,
                    "planet_in_compact": pl_obs.in_compact,
                    "unskilled_bp": pl_obs.strata.unskilled_bp(),
                    "literate_plus_bp": pl_obs.strata.literate_plus_bp(),
                    "skilled_plus_bp": pl_obs.strata.skilled_plus_bp(),
                    "pp_loss_bp": pl_obs.reported_unrest_bp,
                    "media_afford_bp": pl_obs.media_afford_bp,
                    "machinery_intensity_bp": pl_obs.machinery_intensity_bp,
                    "armaments_cover_bp": pl_obs.armaments_cover_bp,
                    "food_surplus_bp": pl_obs.food_surplus_bp,
                    "skilled_shortage_bp": short_bp,
                    "war_trauma_bp": if obs.at_war { obs.border_threat_bp / 2 } else { 0 },
                    "steer_posture": "catalyze",
                    "has_night_shift_patch": amends.iter().any(|a| a == "employer_night_shift_stipend"),
                    "has_capital_only_patch": amends.iter().any(|a| a == "capital_core_exclusive"),
                    "has_noble_exempt_patch": amends.iter().any(|a| a == "noble_estate_exemption"),
                    "has_crown_tech_patch": amends.iter().any(|a| a == "crown_technical_curriculum"),
                    "has_syncretic_patch": amends.iter().any(|a| a == "orthodox_syncretic_gloss"),
                }),
            )?;
            let resist_bp = drv["r_star_bp"].as_u64().unwrap_or(1_500);
            let resistor = match drv["primary_resistor"].as_str().unwrap_or_default() {
                "marginal_firms" => "小商户",
                "fief_mine_owners" => "封地矿主",
                "wage_loss_workers" => "减薪劳工",
                "compact_nobles_protecting_wages" | "fief_nobles" | "excluded_fief_lords" |
                "hereditary_nobles" => "封地贵族",
                "displaced_unskilled_labor" => "失业劳工",
                "orthodox_traditionalists" | "orthodox_clergy" | "orthodoxy_convergence" => "正统派",
                "secular_skeptics" => "世俗派",
                "periphery_workers" | "periphery_workers_and_burghers" => "边疆居民",
                "nobles_and_firm_owners" => "贵族与业主",
                "autocratic_court" => "宫廷",
                "constitutional_citizens" => "立宪派",
                "hardware_shortage" => "设备短缺",
                "peacetime_fatigue" => "厌战民众",
                "scope_excluded" => "未受惠群体",
                _ => "当地居民",
            };

            let card_json = eval_data_lua_policy(
                data,
                "society/academy.lua",
                "build_pilot_preview_card",
                &json!({
                    "practice_label_zh": label_zh,
                    "media_cover_bp": pl_obs.media_afford_bp,
                    "expected_resist_bp": resist_bp,
                    "primary_resistor": resistor,
                    "skilled_shortage_persons": pl_obs.skilled_shortage_persons,
                    "months": (*months).clamp(min_m, max_m),
                    "at_war": obs.at_war,
                    "operational_planets": obs.operational_planets,
                }),
            )?;

            let suggest_media_bp = card_json["suggest_media_share_bp"].as_u64().unwrap_or(4_500);
            let mut actions = vec![DiagnosticActionBtn {
                label_zh: "提升本星典籍印务配额".into(),
                command_type: "set_civic_line_directive".into(),
                args_hint_json: json!({
                    "planet_id": treatment_planet_id,
                    "cultural_media_share_bp": suggest_media_bp
                })
                .to_string(),
            }];
            if card_json["suggest_graft"].as_bool().unwrap_or(false) {
                actions.push(DiagnosticActionBtn {
                    label_zh: "附加雇主赞助条款".into(),
                    command_type: "register_practice_version".into(),
                    args_hint_json: json!({
                        "base_practice_id": base_id,
                        "amendments": ["employer_night_shift_stipend"]
                    })
                    .to_string(),
                });
            }

            Ok(SocietyPreview {
                ok: true,
                card: DiagnosticCard {
                    headline_zh: card_json["headline_zh"].as_str().unwrap_or("").to_string(),
                    green_zh: card_json["green_zh"].as_str().unwrap_or("").to_string(),
                    red_zh: card_json["red_zh"].as_str().unwrap_or("").to_string(),
                    amber_zh: card_json["amber_zh"].as_str().unwrap_or("").to_string(),
                    white_zh: card_json["white_zh"].as_str().unwrap_or("").to_string(),
                    evidence_grade: card_json["evidence_grade"].as_str().unwrap_or("within_planet_split").to_string(),
                    actions,
                },
                compact_acceptance_band_zh: None,
                estimated_cost: Milli::from_int((*budget_cr).max(0)),
                warnings_zh: if pl_obs.telemetry_lag_months > 0 {
                    vec![format!(
                        "该星公开奏报滞后 {} 个月，实际底层抵制可能高于报表估计",
                        pl_obs.telemetry_lag_months
                    )]
                } else {
                    Vec::new()
                },
                ..Default::default()
            })
        }
        SeatCommand::OfferCapitalCompact {
            preferred_pool_cap_bp,
            invites,
            ..
        } => {
            let sweet_total: i64 = invites.iter().map(|i| i.sweetener_cr.max(0)).sum();
            let card_json = eval_data_lua_policy(
                data,
                "society/academy.lua",
                "build_compact_preview_card",
                &json!({
                    "preferred_pool_cap_bp": *preferred_pool_cap_bp,
                    "invite_count": invites.len(),
                    "sweetener_total_cr": sweet_total,
                }),
            )?;
            Ok(SocietyPreview {
                ok: true,
                card: DiagnosticCard {
                    headline_zh: card_json["headline_zh"].as_str().unwrap_or("").to_string(),
                    green_zh: card_json["green_zh"].as_str().unwrap_or("").to_string(),
                    red_zh: card_json["red_zh"].as_str().unwrap_or("").to_string(),
                    amber_zh: card_json["amber_zh"].as_str().unwrap_or("").to_string(),
                    white_zh: card_json["white_zh"].as_str().unwrap_or("").to_string(),
                    evidence_grade: card_json["evidence_grade"].as_str().unwrap_or("scenario_band").to_string(),
                    actions: Vec::new(),
                },
                compact_acceptance_band_zh: card_json["acceptance_band_zh"].as_str().map(str::to_string),
                estimated_cost: Milli::from_int(sweet_total),
                ..Default::default()
            })
        }
        SeatCommand::SaveInstitutionBlueprint {
            domain,
            axes,
            method_dag,
            ..
        } => {
            let Some(dom) = crate::v2::society::institutions::InstitutionDomain::parse(domain) else {
                return Ok(SocietyPreview {
                    ok: false,
                    card: DiagnosticCard {
                        headline_zh: "未知制度业务域".into(),
                        red_zh: format!("无效的业务域：{domain}"),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            };
            let ver_id = crate::v2::society::institutions::canonical_institution_hash(dom, axes, method_dag);
            let existing_exp = obs.version_link_exposures.get(&ver_id);
            let compiled = crate::v2::society::institutions::compile_institution_from_obs(
                data,
                None,
                obs,
                dom,
                axes,
                method_dag,
                &obs.unlocked_methods,
                existing_exp,
            )?;
            let est_cost = Milli::from_int(compiled.estimated_monthly_cost_cr);
            Ok(SocietyPreview {
                ok: compiled.ok,
                card: compiled.card.clone(),
                estimated_cost: est_cost,
                institution_preview: Some(compiled),
                ..Default::default()
            })
        }
        SeatCommand::StartInstitutionPilot {
            blueprint_version_id,
            months,
            authorized_exposure_cap_cr,
            ..
        } => {
            let Some(bp) = obs.institution_blueprints.get(blueprint_version_id) else {
                return Ok(SocietyPreview {
                    ok: false,
                    card: DiagnosticCard {
                        headline_zh: "蓝图尚未保存".into(),
                        red_zh: "请先保存制度蓝图再预演或启动试点。".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            };
            let existing_exp = obs.version_link_exposures.get(&bp.version_id);
            let mut compiled = crate::v2::society::institutions::compile_institution_from_obs(
                data,
                None,
                obs,
                bp.domain,
                &bp.axes,
                &bp.method_dag,
                &obs.unlocked_methods,
                existing_exp,
            )?;
            let total_est = compiled.estimated_monthly_cost_cr * i64::from((*months).max(6));
            let cap_ok = !compiled.has_unbounded_liability && total_est <= *authorized_exposure_cap_cr;
            if compiled.has_unbounded_liability {
                compiled.ok = false;
                compiled.card.red_zh = "连带问责敞口无法封顶，禁止进入带止损上限的试点。".into();
            } else if !cap_ok {
                compiled.ok = false;
                compiled.card.red_zh = format!(
                    "全期预计承诺 {total_est} Cr 超出授权敞口上限 {authorized_exposure_cap_cr} Cr。"
                );
            }
            Ok(SocietyPreview {
                ok: compiled.ok,
                card: compiled.card.clone(),
                estimated_cost: Milli::from_int(total_est),
                institution_preview: Some(compiled),
                ..Default::default()
            })
        }
        SeatCommand::LaunchCompetingStudy {
            topic_id,
            school_ids,
            budget_cr,
            months,
            ..
        } => {
            let topic_lbl = data
                .section(&format!("/society/institutional_engineering/study_topics/{topic_id}/label_zh"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(topic_id);
            let arm_cnt = school_ids.len().max(1);
            Ok(SocietyPreview {
                ok: *budget_cr >= 60 && *months >= 12 && *months <= 60,
                card: DiagnosticCard {
                    headline_zh: format!("多学派实证立项预演 · {topic_lbl}"),
                    green_zh: format!("将并行对比 {arm_cnt} 个学派方案，在同星分层人群中开展独立分组实证。"),
                    red_zh: if *budget_cr < 60 { "预算低于最低立项要求（60 Cr）。".into() } else { String::new() },
                    amber_zh: format!("周期 {months} 个月，经费越多、周期越长，结论置信区间越收窄。"),
                    white_zh: "结果将仅反映公开可观测行为响应与适用条件，绝不剧透底层隐藏规律。".into(),
                    evidence_grade: "within_planet_stratified".into(),
                    actions: Vec::new(),
                },
                estimated_cost: Milli::from_int((*budget_cr).max(0)),
                ..Default::default()
            })
        }
        _ => Ok(SocietyPreview {
            ok: true,
            card: DiagnosticCard {
                headline_zh: "社会治理指令预演".into(),
                green_zh: "指令参数合法，可在权威执行中提交".into(),
                red_zh: "无额外预演阻断项".into(),
                amber_zh: "请确认当前国库与国务并发通道余量".into(),
                white_zh: "基于公开观察数据生成（零隐藏真值读取）".into(),
                evidence_grade: "public_check".into(),
                actions: Vec::new(),
            },
            compact_acceptance_band_zh: None,
            estimated_cost: Milli::ZERO,
            ..Default::default()
        }),
    }
}

/// Launch a Social Field Survey (`SurveyTarget` strictly mutually exclusive!).
pub fn apply_launch_survey(
    world: &mut WorldV2,
    polity_id: &str,
    target_kind: &str,
    target_id: &str,
    focus_strata: &[String],
    budget_cr: i64,
) -> Result<String, CoreError> {
    let target = match target_kind.trim().to_ascii_lowercase().as_str() {
        "domestic_planet" | "planet" => {
            let owned = world.galaxy.planets.get(target_id).is_some_and(|p| {
                p.stage == ColonizationStage::Operational
                    && p.owner_polity.as_deref() == Some(polity_id)
            });
            if !owned {
                return Err(CoreError::InvalidAction(format!(
                    "调研目标星球 {target_id} 不属于本国运营领土"
                )));
            }
            SurveyTarget::DomesticPlanet {
                planet_id: target_id.to_string(),
            }
        }
        "foreign_trade_partner" | "foreign" => {
            let is_partner = world
                .polities
                .get(polity_id)
                .and_then(|p| p.diplomacy.get(target_id))
                .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
            if !is_partner {
                return Err(CoreError::InvalidAction(format!(
                    "跨国采风仅允许针对已签署通商/同盟条约的邻国（{target_id} 未通商）"
                )));
            }
            SurveyTarget::ForeignTradePartner {
                polity_id: target_id.to_string(),
            }
        }
        _ => {
            return Err(CoreError::InvalidAction(format!(
                "target_kind 必须为 domestic_planet 或 foreign_trade_partner（收到 {target_kind}）"
            )))
        }
    };

    let min_b = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/survey_budget_min_cr"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(20);
    let max_b = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/survey_budget_max_cr"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(2_000)
        .max(min_b);
    let budget = Milli::from_int(budget_cr.clamp(min_b, max_b));
    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < budget {
        return Err(CoreError::InvalidAction("国库资金不足以支付社会调研经费".into()));
    }
    let duration_days = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/survey_base_duration_days"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(20);
    let started_day = world.clock.day;
    let completes_day = started_day.saturating_add(duration_days);
    if !world.society.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction("本国尚未设立社会科学院".into()));
    }
    let sid = world.society.alloc_id("survey");
    crate::v2::work_orders::hold(world,&sid,pol_acc,AccountId::Households(polity_id.into()),
        budget,duration_days,format!("社会科学院田野调研经费 {target_id}"))?;
    let parsed_strata: Vec<CivilStratum> = focus_strata
        .iter()
        .filter_map(|s| CivilStratum::parse(s))
        .collect();

    let rec = SurveyRecord {
        survey_id: sid.clone(),
        target,
        focus_strata: if parsed_strata.is_empty() {
            vec![CivilStratum::Unskilled, CivilStratum::Skilled]
        } else {
            parsed_strata
        },
        budget,
        started_day,
        completes_day,
        completed: false,
        discovered_sparks: Vec::new(),
        summary_zh: {
            let target_label = world
                .galaxy
                .planets
                .get(target_id)
                .map(|p| p.name.as_str())
                .or_else(|| world.polities.get(target_id).map(|p| p.name.as_str()))
                .unwrap_or(target_id);
            format!("社会调查团已启程前往「{target_label}」（预计 {duration_days} 日后回报）")
        },
    };

    let target_label = world
        .galaxy
        .planets
        .get(target_id)
        .map(|p| p.name.clone())
        .or_else(|| world.polities.get(target_id).map(|p| p.name.clone()))
        .unwrap_or_else(|| target_id.to_string());
    world.society.schedule_expiry(
        completes_day,
        format!("survey:{polity_id}:{sid}"),
    );
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        ps.surveys.push(rec);
    }
    Ok(format!("已派出社会田野调研团前往「{target_label}」（经费 {budget_cr} Cr）"))
}

pub(crate) fn cancel_survey(w: &mut WorldV2, pid: &str, id: &str) -> Result<String, CoreError> {
    let end = w
        .society
        .polities
        .get(pid)
        .and_then(|p| p.surveys.iter().find(|s| s.survey_id == id && !s.completed))
        .map(|s| s.completes_day)
        .ok_or_else(|| CoreError::InvalidAction("未找到进行中的社会调研".into()))?;
    let refund =
        crate::v2::work_orders::settle(&mut w.ledger, id, end.saturating_sub(w.clock.day))?;
    w.society
        .polities
        .get_mut(pid)
        .unwrap()
        .surveys
        .retain(|s| s.survey_id != id);
    w.society.remove_expiry(end, &format!("survey:{pid}:{id}"));
    Ok(format!(
        "社会调研已取消，退回 {} Cr",
        crate::v2::ledger::fmt_amount(refund, 3)
    ))
}

/// Start an immutable Social Pilot Experiment bound to `(version_id, bundle_hash, baseline_snapshot)`.
pub fn apply_start_pilot(
    world: &mut WorldV2,
    polity_id: &str,
    version_id: &str,
    treatment_planet_id: &str,
    mode_str: &str,
    control_planet_id: Option<String>,
    budget_cr: i64,
    months: u8,
) -> Result<String, CoreError> {
    let owned = world.galaxy.planets.get(treatment_planet_id).is_some_and(|p| {
        p.stage == ColonizationStage::Operational
            && p.owner_polity.as_deref() == Some(polity_id)
    });
    if !owned {
        return Err(CoreError::InvalidAction(format!(
            "试点星球 {treatment_planet_id} 不属于本国运营领土"
        )));
    }
    // Ensure version exists (auto-register base practice if official)
    if !world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| ps.practice_versions.contains_key(version_id))
    {
        let _ = ecology::register_practice_version(world, polity_id, version_id, &[])?;
    }

    let min_m = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/pilot_min_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(2) as u8;
    let max_m = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/pilot_max_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(6)
        .max(u64::from(min_m)) as u8;
    let min_b = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/pilot_budget_min_cr"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(40);
    let max_b = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/pilot_budget_max_cr"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(5_000)
        .max(min_b);
    let setup_bp = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/pilot_setup_grant_bp"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(5_000)
        .clamp(0, 10_000);
    let clamped_months = months.clamp(min_m, max_m);
    let budget = Milli::from_int(budget_cr.clamp(min_b, max_b));
    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < budget {
        return Err(CoreError::InvalidAction("国库资金不足以启动社会试点实验".into()));
    }
    let setup_grant = budget.mul_bp_floor(setup_bp);
    if setup_grant > Milli::ZERO {
        world.ledger.transfer(
            pol_acc,
            AccountId::Households(polity_id.to_string()),
            setup_grant,
            format!("社会试点实验首期启动经费 {treatment_planet_id} ({version_id})"),
            None,
        )?;
    }

    let mode = match mode_str.trim().to_ascii_lowercase().as_str() {
        "cross_planet_matched" | "did" => PilotDesignMode::CrossPlanetMatched {
            control_planet_id: control_planet_id.clone(),
        },
        "single_planet_descriptive" | "descriptive" => PilotDesignMode::SinglePlanetDescriptive,
        _ => PilotDesignMode::WithinPlanetCohortSplit,
    };

    let base_sv = world
        .society
        .strata
        .planet_civilians
        .get(treatment_planet_id)
        .copied()
        .unwrap_or_default();
    let ctrl_sv = control_planet_id
        .as_deref()
        .and_then(|cid| world.society.strata.planet_civilians.get(cid).copied())
        .unwrap_or_default();
    let base_adopt = world
        .society
        .polities
        .get(polity_id)
        .and_then(|ps| ps.planet_adoptions.get(treatment_planet_id))
        .and_then(|m| m.get(version_id))
        .map(|e| e.x_bp)
        .unwrap_or(0);
    let ctrl_adopt = control_planet_id
        .as_deref()
        .and_then(|cid| {
            world
                .society
                .polities
                .get(polity_id)
                .and_then(|ps| ps.planet_adoptions.get(cid))
                .and_then(|m| m.get(version_id))
                .map(|e| e.x_bp)
        })
        .unwrap_or(0);
    let base_unrest = world
        .ledger
        .mobilization
        .get(polity_id)
        .and_then(|b| b.policy.planets.get(treatment_planet_id))
        .map(|p| p.fatigue_bp)
        .unwrap_or(0);

    let started_day = world.clock.day;
    let completes_day = started_day.saturating_add(u64::from(clamped_months) * DAYS_PER_MONTH_V2);
    let pilot_id = world.society.alloc_id("pilot");
    let bundle_hash = world.bundle_hash.clone();

    let pilot = ActivePilot {
        pilot_id: pilot_id.clone(),
        version_id: version_id.to_string(),
        bundle_hash,
        treatment_planet_id: treatment_planet_id.to_string(),
        control_planet_id,
        mode,
        escrowed_budget: budget,
        spent_budget: setup_grant,
        started_day,
        completes_day,
        months_total: clamped_months,
        baseline_skilled: base_sv.skilled + base_sv.researcher,
        baseline_control_skilled: ctrl_sv.skilled + ctrl_sv.researcher,
        baseline_adoption_bp: base_adopt,
        baseline_control_adoption_bp: ctrl_adopt,
        baseline_unrest_bp: base_unrest,
        confounded_reason: None,
    };

    world
        .society
        .schedule_expiry(completes_day, format!("pilot:{polity_id}:{pilot_id}"));
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        ps.active_pilots.push(pilot);
    }
    Ok(format!(
        "社会试点已启动 · 为期 {clamped_months} 个月"
    ))
}

pub fn apply_cancel_pilot(
    world: &mut WorldV2,
    polity_id: &str,
    pilot_id: &str,
) -> Result<String, CoreError> {
    let removed = world.society.polities.get_mut(polity_id).and_then(|ps| {
        let pos = ps.active_pilots.iter().position(|p| p.pilot_id == pilot_id)?;
        Some(ps.active_pilots.remove(pos))
    });
    let Some(pilot) = removed else {
        return Err(CoreError::InvalidAction("该试点已结束".into()));
    };
    world
        .society
        .remove_expiry(pilot.completes_day, &format!("pilot:{polity_id}:{pilot_id}"));
    let saved = (pilot.escrowed_budget - pilot.spent_budget).max(Milli::ZERO);
    let saved_whole = saved.raw() / 1_000;
    let saved_cent = (saved.raw().abs() % 1_000) / 10;
    Ok(format!(
        "已中止社会试点，未拨付预算 {saved_whole}.{saved_cent:02} Cr 保留在国库。"
    ))
}

/// Daily tick expiry-bucket processor (`DailyLuaCalls == 0`, `O(1)` quiet days, `O(k)` expiry days).
pub fn step_day_expiry_buckets(world: &mut WorldV2) -> Vec<String> {
    let day = world.clock.day;
    let Some(keys) = world.society.daily_expiry_buckets.remove(&day) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    for key in keys {
        let mut parts = key.splitn(3, ':');
        let kind = parts.next().unwrap_or("");
        let pol_id = parts.next().unwrap_or("");
        let item_id = parts.next().unwrap_or("");
        if kind == "survey" {
            let pol_name = world
                .polities
                .get(pol_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pol_id.to_string());
            let is_player_pol = pol_id == world.player_polity_id;
            crate::v2::work_orders::settle(&mut world.ledger,item_id,0).expect("funded social survey");
            let mut target_id_opt = None;
            if let Some(ps) = world.society.polities.get_mut(pol_id) {
                if let Some(sv) = ps.surveys.iter_mut().find(|s| s.survey_id == item_id) {
                    sv.completed = true;
                    target_id_opt = Some(match &sv.target {
                        SurveyTarget::DomesticPlanet { planet_id } => planet_id.clone(),
                        SurveyTarget::ForeignTradePartner { polity_id } => polity_id.clone(),
                    });
                }
            }
            let target_label = target_id_opt
                .as_deref()
                .and_then(|tid| {
                    world
                        .galaxy
                        .planets
                        .get(tid)
                        .map(|p| p.name.clone())
                        .or_else(|| world.polities.get(tid).map(|p| p.name.clone()))
                })
                .unwrap_or_else(|| "目标星域".to_string());
            if let Some(ps) = world.society.polities.get_mut(pol_id) {
                if let Some(sv) = ps.surveys.iter_mut().find(|s| s.survey_id == item_id) {
                    sv.summary_zh = format!("「{target_label}」田野调研报告已送达社会科学院");
                }
            }
            if is_player_pol {
                notes.push(format!(
                    "[LORD_ONLY] 【社会调研回报】{pol_name} 完成对「{target_label}」的田野调查，报告已送达社会科学院。"
                ));
            }
        } else if kind == "pilot" {
            if pol_id == world.player_polity_id {
                let pol_name = world
                    .polities
                    .get(pol_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| pol_id.to_string());
                notes.push(format!(
                    "[LORD_ONLY] 【社会试点届满】{pol_name} 一项社会试点已到期，将于月末出具四色实证评估报告。"
                ));
            }
        } else if kind == "inst_pilot" {
            let mut retired_name: Option<(String, u16)> = None;
            if let Some(ps) = world.society.polities.get_mut(pol_id) {
                if let Some(rt) = ps.institution_runtimes.get_mut(item_id) {
                    if rt.lifecycle == crate::v2::society::institutions::InstitutionLifecycle::Piloting {
                        rt.lifecycle = crate::v2::society::institutions::InstitutionLifecycle::Retired;
                        rt.unsettled_max_liability_cr = 0;
                        let bp_name = ps
                            .institution_blueprints
                            .get(&rt.version_id)
                            .map(|b| b.name_zh.clone())
                            .unwrap_or_else(|| "制度试点".to_string());
                        retired_name = Some((bp_name, rt.series_reliability_bp));
                    }
                }
            }
            if let Some((bp_name, rel_bp)) = retired_name {
                if pol_id == world.player_polity_id {
                    notes.push(format!(
                        "[LORD_ONLY] 【制度试点届满】制度试点「{bp_name}」已期满结项（串联可靠度 {}.{}%），已释放剩余敞口额度。",
                        rel_bp / 100,
                        (rel_bp % 100) / 10
                    ));
                }
            }
        }
    }
    notes
}

/// Evaluate expired/completed pilots AFTER monthly ownership/war/regime mutations so reports
/// never attribute to stale owners!
pub fn evaluate_active_pilots_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let day = world.clock.day;
    let month = world.clock.month_index();
    let retention = world
        .data()
        .i64_at(
            "/society/practices_and_strata/ecology_rules/archived_report_retention_months",
            24,
        )
        .max(6) as u32;

    let polity_ids: Vec<String> = world.society.polities.keys().cloned().collect();
    for pid in polity_ids {
        let due_pilots: Vec<ActivePilot> = world
            .society
            .polities
            .get_mut(&pid)
            .map(|ps| {
                let mut due = Vec::new();
                let mut keep = Vec::new();
                for p in ps.active_pilots.drain(..) {
                    if p.completes_day <= day {
                        due.push(p);
                    } else {
                        keep.push(p);
                    }
                }
                ps.active_pilots = keep;
                due
            })
            .unwrap_or_default();

        for pilot in due_pilots {
            // Verify planet still owned by `pid` (if conquered, mark Confounded!)
            let still_owned = world
                .galaxy
                .planets
                .get(&pilot.treatment_planet_id)
                .is_some_and(|pl| pl.owner_polity.as_deref() == Some(pid.as_str()));

            // Settle final completion grant if still owned
            let rem_grant = (pilot.escrowed_budget - pilot.spent_budget).max(Milli::ZERO);
            if still_owned && rem_grant > Milli::ZERO {
                let pol_acc = AccountId::Polity(pid.clone());
                let pay = rem_grant.min(world.ledger.balance(&pol_acc));
                if pay > Milli::ZERO {
                    world.ledger.transfer(
                        pol_acc,
                        AccountId::Households(pid.clone()),
                        pay,
                        format!("社会试点实验结项拨款 {}", pilot.pilot_id),
                        None,
                    )?;
                }
            }

            let cur_sv = world
                .society
                .strata
                .planet_civilians
                .get(&pilot.treatment_planet_id)
                .copied()
                .unwrap_or_default();
            let cur_skilled = cur_sv.skilled + cur_sv.researcher;
            let ctrl_skilled = pilot
                .control_planet_id
                .as_deref()
                .and_then(|cid| world.society.strata.planet_civilians.get(cid))
                .map(|sv| sv.skilled + sv.researcher)
                .unwrap_or(0);

            let t_delta = cur_skilled - pilot.baseline_skilled;
            let c_delta = if pilot.control_planet_id.is_some() {
                ctrl_skilled - pilot.baseline_control_skilled
            } else {
                0
            };
            let did_skilled_delta = t_delta - c_delta;

            let (cur_adopt, cur_resist, resistor) = world
                .society
                .polities
                .get(&pid)
                .and_then(|ps| ps.planet_adoptions.get(&pilot.treatment_planet_id))
                .and_then(|m| m.get(&pilot.version_id))
                .map(|e| (e.x_bp, e.r_bp, e.primary_resistor.clone()))
                .unwrap_or((0, 0, "none".into()));
            let did_adopt = i32::from(cur_adopt) - i32::from(pilot.baseline_adoption_bp);

            let at_war = world
                .polities
                .get(&pid)
                .is_some_and(|p| p.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. })));
            let evidence_grade = if !still_owned || pilot.confounded_reason.is_some() {
                PilotEvidenceGrade::Confounded
            } else if at_war {
                PilotEvidenceGrade::DescriptiveOnly
            } else {
                match pilot.mode {
                    PilotDesignMode::WithinPlanetCohortSplit => {
                        PilotEvidenceGrade::WithinPlanetSplit
                    }
                    PilotDesignMode::CrossPlanetMatched { .. } => PilotEvidenceGrade::CrossPlanetDiD,
                    PilotDesignMode::SinglePlanetDescriptive => PilotEvidenceGrade::DescriptiveOnly,
                }
            };

            let resist_warn_bp = world
                .try_luts()
                .and_then(|l| l.rule_at("/society_daily/pilot_report_resist_warn_bp"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(2_500) as u16;
            let card = DiagnosticCard {
                headline_zh: format!(
                    "试点结项报告 · {} ({})",
                    pilot.version_id, pilot.treatment_planet_id
                ),
                green_zh: format!(
                    "实测净技工/学者变化 {:+} 人，实践采用率净变 {:+} bp",
                    did_skilled_delta, did_adopt
                ),
                red_zh: if cur_resist >= resist_warn_bp {
                    format!("实测显著阶层抵制 {} bp（主因：{resistor}）", cur_resist)
                } else {
                    format!("实测抵制温和（{} bp）", cur_resist)
                },
                amber_zh: if !still_owned {
                    "试点期间星球易主，样本已失效".into()
                } else {
                    "已完成实物与阶层实测，可决定全国催化、打补丁或封存".into()
                },
                white_zh: format!("证据等级：{evidence_grade:?}（归因于当月所有权变更之后）"),
                evidence_grade: format!("{evidence_grade:?}"),
                actions: Vec::new(),
            };

            let report = PilotReport {
                pilot_id: pilot.pilot_id.clone(),
                version_id: pilot.version_id.clone(),
                treatment_planet_id: pilot.treatment_planet_id.clone(),
                completed_month: month,
                evidence_grade,
                did_skilled_delta,
                did_adoption_delta_bp: did_adopt,
                observed_resist_bp: cur_resist,
                card,
            };

            if let Some(ps) = world.society.polities.get_mut(&pid) {
                ps.pilot_reports.push(report);
                // Rolling 24-month archive window preventing 400-year report bloat!
                ps.pilot_reports
                    .retain(|r| month.saturating_sub(r.completed_month) <= retention);
            }
            notes.push(format!(
                "【社会试点结项】{pid} 完成 {} 实测（技工净变 {:+}，抵制 {} bp）",
                pilot.version_id, did_skilled_delta, cur_resist
            ));
        }
    }

    Ok(notes)
}
