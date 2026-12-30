//! Phase 1 — Five Social Science Disciplines, Reusable `MethodSpec` Unlock/Quality Growth
//! & Pre-Registered Competing-School Stratified Empirical Studies (`06_final_design.md` §2.1, §3.2).
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer (`i64`/`i128`/`Milli`/`bp`), deterministic `BTreeMap` ONLY.
//! - Transient `SocialTruthHost` opened ONLY during Step-3 block sampling and dropped BEFORE
//!   summary/storage — ZERO raw `theta_bp` ever reaches `ActiveCompetingStudy`, `CompletedCompetingStudy`,
//!   `SocialEpistemicBook`, or `SeatView`!
//! - Pure-integer empirical variance + Bonferroni/t-table confidence intervals (`compute_empirical_interval_bp`).
//!   Returns `InsufficientEvidence` if `< 2` blocks!

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::behavior::{
    compute_empirical_interval_bp, div_trunc_zero, BakedBehaviorParams, ChoiceActionExposure,
    ConditionalBehaviorEstimate, ObservableConditionBucket, SocialObservationRecord,
    SocialTruthHost, BP_SCALE, HIDDEN_TRAIT_COUNT,
};
use crate::v2::society::institutions::{InstitutionDomain, SocialDiscipline};
use crate::v2::types::{AccountId, ColonizationStage, PolityId, WorldV2, DAYS_PER_MONTH_V2};

/// Per-polity 5-discipline budget allocation, accumulated XP, and unlocked/maturing `MethodSpec`s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialResearchPlan {
    pub discipline_budgets_cr: BTreeMap<SocialDiscipline, i64>,
    pub discipline_xp: BTreeMap<SocialDiscipline, i64>,
    pub active_method_id: Option<String>,
    /// `method_id -> quality_bp` (`0..=10_000`) for all unlocked executable methods.
    pub unlocked_methods: BTreeMap<String, u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudyArmOutcome {
    pub school_id: String,
    pub label_zh: String,
    pub hypothesis_zh: String,
    pub cost_tier_zh: String,
    pub quantity_effect_bp: i32,
    pub quantity_half_width_bp: u16,
    pub quality_effect_bp: i32,
    pub quality_half_width_bp: u16,
    pub fiscal_cost_cr: i64,
    pub independent_blocks: u16,
    pub evidence_grade: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActiveCompetingStudy {
    pub study_id: String,
    pub topic_id: String,
    pub topic_label_zh: String,
    pub domain: InstitutionDomain,
    pub estimand_kind: String,
    pub school_ids: Vec<String>,
    pub budget_cr: i64,
    pub started_day: u64,
    pub completes_day: u64,
    pub months_total: u8,
    pub condition_at_start: ObservableConditionBucket,
    #[serde(default)]
    pub interim_reported: bool,
    #[serde(default)]
    pub interim_summary_zh: String,
}

impl Default for ActiveCompetingStudy {
    fn default() -> Self {
        Self {
            study_id: String::new(),
            topic_id: String::new(),
            topic_label_zh: String::new(),
            domain: InstitutionDomain::ResearchAndTalent,
            estimand_kind: "within_planet_stratified".to_string(),
            school_ids: Vec::new(),
            budget_cr: 0,
            started_day: 0,
            completes_day: 0,
            months_total: 24,
            condition_at_start: ObservableConditionBucket::default(),
            interim_reported: false,
            interim_summary_zh: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompletedCompetingStudy {
    pub study_id: String,
    pub topic_id: String,
    pub topic_label_zh: String,
    pub domain: String,
    pub estimand_kind: String,
    pub completed_month: u32,
    pub condition: ObservableConditionBucket,
    pub arms: Vec<StudyArmOutcome>,
    pub winner_school_id: String,
    pub summary_zh: String,
}

/// Ensure every polity starts with sensible baseline 5-discipline budget keys (0 default until Lord sets or AI funds).
pub fn ensure_research_plan_initialized(world: &mut WorldV2, polity_id: &str) {
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        for d in SocialDiscipline::ALL {
            ps.research_plan.discipline_budgets_cr.entry(d).or_insert(0);
            ps.research_plan.discipline_xp.entry(d).or_insert(0);
        }
    }
}

pub fn apply_set_social_research_plan(
    world: &mut WorldV2,
    polity_id: &str,
    discipline_budgets: BTreeMap<String, i64>,
    active_method_id: Option<String>,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    if let Some(ref mid) = active_method_id {
        if !mid.trim().is_empty()
            && data
                .section(&format!("/society/institutional_engineering/methods/{}", mid.trim()))
                .is_none()
        {
            return Err(CoreError::InvalidAction(format!("未知社会组织方法 {mid}")));
        }
    }
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    for (k, raw_v) in discipline_budgets {
        let Some(disc) = SocialDiscipline::parse(&k) else {
            return Err(CoreError::InvalidAction(format!("未知社会科学学科 {k}")));
        };
        let max_b = data.i64_at(
            &format!("/society/institutional_engineering/disciplines/{}/max_monthly_budget_cr", disc.key()),
            200,
        );
        ps.research_plan
            .discipline_budgets_cr
            .insert(disc, raw_v.clamp(0, max_b));
    }
    ps.research_plan.active_method_id = active_method_id
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let total: i64 = ps.research_plan.discipline_budgets_cr.values().copied().sum();
    Ok(format!("已更新社会科研院五大学科月度预算（合计 {total} Cr/月）。"))
}

pub fn current_observable_condition_bucket(world: &WorldV2, polity_id: &str) -> ObservableConditionBucket {
    let mut tot_pop = 0i128;
    let mut lit_pop = 0i128;
    let mut food_sum = 0i64;
    let mut op_cnt = 0i64;
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational && pl.owner_polity.as_deref() == Some(polity_id) {
            op_cnt += 1;
            if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
                tot_pop += i128::from(sv.total().max(0));
                lit_pop += i128::from((sv.literate + sv.skilled + sv.researcher).max(0));
            }
            food_sum += crate::v2::society::strata::planet_real_resource_stock_milli(
                world, polity_id, &pl.id, "food",
            );
        }
    }
    let lit_bp = if tot_pop > 0 { ((lit_pop * BP_SCALE) / tot_pop) as i64 } else { 3_000 };
    let lit_tier = if lit_bp < 3_500 {
        0
    } else if lit_bp < 7_000 {
        1
    } else {
        2
    };
    let at_war = world.polities.get(polity_id).is_some_and(|pol| {
        pol.diplomacy
            .values()
            .any(|d| matches!(d, crate::v2::types::DiplomaticState::War { .. }))
    });
    ObservableConditionBucket {
        food_ample: op_cnt == 0 || (food_sum / op_cnt.max(1)) >= 3_500,
        literacy_tier: lit_tier,
        at_war,
    }
}

pub fn apply_launch_competing_study(
    world: &mut WorldV2,
    polity_id: &str,
    topic_id: &str,
    school_ids: Vec<String>,
    budget_cr: i64,
    months: u8,
    idempotency_key: String,
) -> Result<String, CoreError> {
    if !idempotency_key.is_empty()
        && world
            .society
            .polities
            .get(polity_id)
            .is_some_and(|ps| ps.seen_idempotency_keys.contains(&idempotency_key))
    {
        return Ok("该对照实验请求已处理（幂等重放跳过）。".to_string());
    }

    let data = world.data_arc();
    let Some(topic_val) = data.section(&format!("/society/institutional_engineering/study_topics/{topic_id}")) else {
        return Err(CoreError::InvalidAction(format!("未知实证研究课题 {topic_id}")));
    };
    let min_m = data.i64_at("/society/institutional_engineering/reliability_rules/min_study_months", 12) as u8;
    let max_m = data.i64_at("/society/institutional_engineering/reliability_rules/max_study_months", 60) as u8;
    if months < min_m || months > max_m {
        return Err(CoreError::InvalidAction(format!(
            "对照实验周期须在 {min_m}–{max_m} 个月之间。"
        )));
    }
    let min_b = topic_val.get("min_budget_cr").and_then(serde_json::Value::as_i64).unwrap_or(60);
    let max_b = topic_val.get("max_budget_cr").and_then(serde_json::Value::as_i64).unwrap_or(1_200);
    if budget_cr < min_b || budget_cr > max_b {
        return Err(CoreError::InvalidAction(format!(
            "实验经费须在 {min_b}–{max_b} Cr 之间。"
        )));
    }
    let all_schools: Vec<String> = topic_val
        .get("schools")
        .and_then(serde_json::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.get("school_id").and_then(serde_json::Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let chosen: Vec<String> = if school_ids.is_empty() {
        all_schools.clone()
    } else {
        let mut v = Vec::new();
        for sid in school_ids {
            if all_schools.contains(&sid) && !v.contains(&sid) {
                v.push(sid);
            }
        }
        v
    };
    if chosen.is_empty() {
        return Err(CoreError::InvalidAction("至少需要选择 1 个学派方案进行对照实验。".into()));
    }

    let pol_acc = AccountId::Polity(polity_id.to_string());
    let cost = Milli::from_int(budget_cr);
    if world.ledger.balance(&pol_acc) < cost {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足，启动多学派对照实验需要 {budget_cr} Cr。"
        )));
    }
    world.ledger.transfer(
        pol_acc,
        AccountId::Households(polity_id.to_string()),
        cost,
        "society_competing_study_budget",
        None,
    )?;

    let study_id = world.society.alloc_id("study");
    let start_day = world.clock.day;
    let end_day = start_day + u64::from(months) * DAYS_PER_MONTH_V2;
    let topic_label_zh = topic_val
        .get("label_zh")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(topic_id)
        .to_string();
    let domain = InstitutionDomain::parse(
        topic_val.get("domain").and_then(serde_json::Value::as_str).unwrap_or("research_and_talent"),
    )
    .unwrap_or(InstitutionDomain::ResearchAndTalent);
    let estimand_kind = topic_val
        .get("estimand_kind")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("within_planet_stratified")
        .to_string();
    let cond = current_observable_condition_bucket(world, polity_id);

    let active = ActiveCompetingStudy {
        study_id: study_id.clone(),
        topic_id: topic_id.to_string(),
        topic_label_zh: topic_label_zh.clone(),
        domain,
        estimand_kind,
        school_ids: chosen.clone(),
        budget_cr,
        started_day: start_day,
        completes_day: end_day,
        months_total: months,
        condition_at_start: cond,
        interim_reported: false,
        interim_summary_zh: String::new(),
    };

    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        if !idempotency_key.is_empty() {
            ps.seen_idempotency_keys.insert(idempotency_key);
        }
        ps.active_studies.push(active);
    }
    world
        .society
        .schedule_expiry(end_day, format!("study:{polity_id}:{study_id}"));
    Ok(format!(
        "已在社会科研院立项【{topic_label_zh}】（{} 个学派并行对照，经费 {budget_cr} Cr，周期 {months} 个月）。",
        chosen.len()
    ))
}

pub fn apply_cancel_social_study(
    world: &mut WorldV2,
    polity_id: &str,
    study_id: &str,
) -> Result<String, CoreError> {
    let removed = {
        let ps = world
            .society
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        let Some(pos) = ps.active_studies.iter().position(|s| s.study_id == study_id) else {
            return Err(CoreError::InvalidAction("找不到指定进行中的对照实验。".into()));
        };
        ps.active_studies.remove(pos)
    };
    world
        .society
        .remove_expiry(removed.completes_day, &format!("study:{polity_id}:{study_id}"));
    let total_days = removed.completes_day.saturating_sub(removed.started_day).max(1);
    let rem_days = removed.completes_day.saturating_sub(world.clock.day);
    let refund_cr = ((i128::from(removed.budget_cr) * i128::from(rem_days)) / i128::from(total_days)) as i64;
    let refund_milli = Milli::from_int(refund_cr.max(0));
    let hh_acc = AccountId::Households(polity_id.to_string());
    let actual_refund = refund_milli.min(world.ledger.balance(&hh_acc).max(Milli::ZERO));
    if actual_refund.raw() > 0 {
        let _ = world.ledger.transfer(
            hh_acc,
            AccountId::Polity(polity_id.to_string()),
            actual_refund,
            "society_competing_study_cancel_refund",
            None,
        );
    }
    Ok(format!(
        "已撤回对照实验【{}】，按剩余周期退回经费 {} Cr。",
        removed.topic_label_zh,
        actual_refund.raw() / 1_000
    ))
}

/// Lookup Bonferroni/t-table critical factor `t_{n-1, K}` (scaled by `10_000`) strictly from Layer-1 JSON.
fn lookup_t_crit_bp(world: &WorldV2, n_blocks: usize, k_arms: usize) -> i64 {
    let key = if k_arms <= 1 {
        "t_crit_k1_bp"
    } else if k_arms <= 2 {
        "t_crit_k2_bp"
    } else {
        "t_crit_k4_bp"
    };
    let arr = world
        .try_luts()
        .and_then(|l| l.rule_at(&format!("/society_cohorts/{key}")))
        .or_else(|| world.data().section(&format!("/society/behavioral_truth_and_cohorts/statistics/{key}")))
        .and_then(serde_json::Value::as_array);
    let df = n_blocks.saturating_sub(1);
    if let Some(a) = arr {
        let idx = df.min(a.len().saturating_sub(1));
        a.get(idx).and_then(serde_json::Value::as_i64).unwrap_or(24_469)
    } else {
        24_469
    }
}

type MethodsCatalog = Vec<(String, String, Vec<SocialDiscipline>, i64, u16, u16)>;

thread_local! {
    static METHODS_CATALOG_CACHE: RefCell<(String, Option<Arc<MethodsCatalog>>)> =
        const { RefCell::new((String::new(), None)) };
}

fn cached_methods_catalog(data: &sc_v2_data::types::CompiledV2Data) -> Arc<MethodsCatalog> {
    if let Some(hit) = METHODS_CATALOG_CACHE.with(|c| {
        let b = c.borrow();
        if b.0 == data.bundle_hash {
            b.1.clone()
        } else {
            None
        }
    }) {
        return hit;
    }
    let built: MethodsCatalog = data
        .section("/society/institutional_engineering/methods")
        .and_then(serde_json::Value::as_object)
        .map(|obj| {
            obj.iter()
                .map(|(mid, v)| {
                    let lbl = v.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or(mid).to_string();
                    let discs: Vec<SocialDiscipline> = v
                        .get("disciplines")
                        .and_then(serde_json::Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|d| d.as_str().and_then(SocialDiscipline::parse))
                                .collect()
                        })
                        .unwrap_or_default();
                    let unlock_xp = v.get("unlock_xp").and_then(serde_json::Value::as_i64).unwrap_or(100);
                    let base_q = v.get("base_quality_bp").and_then(serde_json::Value::as_u64).unwrap_or(8_200) as u16;
                    let max_q = v.get("max_quality_bp").and_then(serde_json::Value::as_u64).unwrap_or(9_800) as u16;
                    (mid.clone(), lbl, discs, unlock_xp, base_q, max_q)
                })
                .collect()
        })
        .unwrap_or_default();
    let arc = Arc::new(built);
    METHODS_CATALOG_CACHE.with(|c| {
        *c.borrow_mut() = (data.bundle_hash.clone(), Some(arc.clone()));
    });
    arc
}

/// Monthly settlement of 5-discipline XP/MethodSpec unlocking AND completing Competing-School Studies.
/// Fast path: polities with 0 budget & 0 completing studies execute in `O(1)` (`< 0.05ms/month`).
pub fn settle_social_studies_and_disciplines_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let data = world.data_arc();
    let month = world.clock.month_index();

    // 1. Five-Discipline Budget Settlement & MethodSpec Unlock/Quality Growth
    let pol_ids: Vec<PolityId> = world
        .society
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .cloned()
        .collect();

    let any_budget_planned = pol_ids.iter().any(|pid| {
        world
            .society
            .polities
            .get(pid)
            .is_some_and(|ps| ps.research_plan.discipline_budgets_cr.values().any(|&v| v > 0))
    });

    let methods_catalog: Option<Arc<MethodsCatalog>> = if any_budget_planned {
        Some(cached_methods_catalog(&data))
    } else {
        None
    };

    let mut due_studies: Vec<(PolityId, ActiveCompetingStudy)> = Vec::new();
    for pid in &pol_ids {
        // Deduct affordable 5-discipline budget (`Polity -> Households`)
        let planned_cr: i64 = world
            .society
            .polities
            .get(pid)
            .map(|ps| ps.research_plan.discipline_budgets_cr.values().copied().sum())
            .unwrap_or(0);
        if planned_cr > 0 {
            let pol_acc = AccountId::Polity(pid.clone());
            let bal_cr = (world.ledger.balance(&pol_acc).raw() / 1_000).max(0);
            // Real fiscal solvency guard: never drain emergency wartime/operating cash below reserve
            let affordable_cr = if bal_cr < 120 {
                0
            } else {
                planned_cr.min((bal_cr - 100) / 8)
            };
            if affordable_cr > 0 {
                let _ = world.ledger.transfer(
                    pol_acc,
                    AccountId::Households(pid.clone()),
                    Milli::from_int(affordable_cr),
                    "society_disciplines_monthly_research",
                    None,
                );
                if let Some(ps) = world.society.polities.get_mut(pid) {
                    let budgets = ps.research_plan.discipline_budgets_cr.clone();
                    for (disc, b_cr) in budgets {
                        if b_cr <= 0 {
                            continue;
                        }
                        let real_b = div_trunc_zero(
                            i128::from(b_cr) * i128::from(affordable_cr),
                            i128::from(planned_cr.max(1)),
                        ) as i64;
                        let xp_slot = ps.research_plan.discipline_xp.entry(disc).or_insert(0);
                        *xp_slot = xp_slot.saturating_add(real_b.max(1));
                    }
                    // Check method unlocks & continuous quality refinement from discipline XP
                    for (mid, lbl, discs, unlock_xp, base_q, max_q) in methods_catalog.as_deref().map(Vec::as_slice).unwrap_or(&[]) {
                        let parent_xp: i64 = discs
                            .iter()
                            .map(|d| ps.research_plan.discipline_xp.get(d).copied().unwrap_or(0))
                            .sum();
                        let focused = ps.research_plan.active_method_id.as_deref() == Some(mid.as_str());
                        let eff_xp = if focused { parent_xp + parent_xp / 4 } else { parent_xp };
                        if eff_xp >= *unlock_xp {
                            let extra = eff_xp - *unlock_xp;
                            let span = i64::from(max_q.saturating_sub(*base_q));
                            let q_add = div_trunc_zero(
                                i128::from(span) * i128::from(extra),
                                i128::from(extra + 400),
                            ) as u16;
                            let new_q = (*base_q).saturating_add(q_add).min(*max_q);
                            let was_new = !ps.research_plan.unlocked_methods.contains_key(mid);
                            ps.research_plan.unlocked_methods.insert(mid.clone(), new_q);
                            if was_new {
                                notes.push(format!(
                                    "社会科研院成功发明新组织方法【{lbl}】（初始成熟质量 {}%），现已可在制度蓝图台挂载！",
                                    new_q / 100
                                ));
                            }
                        }
                    }
                }
            }
        }

        // Collect completed competing studies AND emit progressive midpoint interim findings!
        if let Some(ps) = world.society.polities.get_mut(pid) {
            let mut keep = Vec::new();
            for mut st in std::mem::take(&mut ps.active_studies) {
                if world.clock.day >= st.completes_day {
                    due_studies.push((pid.clone(), st));
                } else {
                    let span = st.completes_day.saturating_sub(st.started_day).max(1);
                    let elapsed = world.clock.day.saturating_sub(st.started_day);
                    if !st.interim_reported && elapsed * 2 >= span {
                        st.interim_reported = true;
                        st.interim_summary_zh = format!(
                            "中期抽样完成（进度 {}%）：各学派样本已进入行星真实队列对照，待终期收敛置信区间。",
                            (elapsed * 100 / span).min(95)
                        );
                        notes.push(format!(
                            "🔬 社科实证中期快报【{}】：{}",
                            st.topic_label_zh, st.interim_summary_zh
                        ));
                    }
                    keep.push(st);
                }
            }
            ps.active_studies = keep;
        }
    }

    if due_studies.is_empty() {
        return Ok(notes);
    }

    // 2. Settle Completed Competing Studies via Transient `SocialTruthHost` + Empirical t-Interval!
    let bparams = BakedBehaviorParams::from_world(world);
    let m_blocks = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_inst/stratified_blocks_m"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(8)
        .clamp(4, 16) as usize;

    for (pid, study) in due_studies {
        world
            .society
            .remove_expiry(study.completes_day, &format!("study:{pid}:{}", study.study_id));
        let Some(topic_val) = data.section(&format!("/society/institutional_engineering/study_topics/{}", study.topic_id)) else {
            continue;
        };
        let schools_arr = topic_val
            .get("schools")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let cond_now = current_observable_condition_bucket(world, &pid);
        let food_shortage = !cond_now.food_ample;
        let k_arms = study.school_ids.len().max(1);
        let t_crit = lookup_t_crit_bp(world, m_blocks, k_arms);
        // More study budget & duration shrinks per-block sampling noise realistically (never to zero!)
        let noise_span_bp = (1_100 - (study.budget_cr.min(600) * 600) / 600 - i64::from(study.months_total) * 5)
            .clamp(220, 1_100);

        // Step 3: Open transient `SocialTruthHost` ONLY for stratified block sampling!
        let mut arm_outcomes: Vec<StudyArmOutcome> = Vec::with_capacity(k_arms);
        {
            let truth_opt = SocialTruthHost::open_for_settlement(world, &pid, &bparams);
            for sid in &study.school_ids {
                let Some(s_val) = schools_arr
                    .iter()
                    .find(|v| v.get("school_id").and_then(serde_json::Value::as_str) == Some(sid.as_str()))
                else {
                    continue;
                };
                let label_zh = s_val.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or(sid).to_string();
                let hyp_zh = s_val.get("hypothesis_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                let cost_tier_zh = s_val.get("cost_tier_zh").and_then(serde_json::Value::as_str).unwrap_or("中").to_string();
                let fiscal_mult_bp = s_val.get("fiscal_cost_mult_bp").and_then(serde_json::Value::as_i64).unwrap_or(10_000);
                let mat_payoff = s_val.get("material_payoff_bp").and_then(serde_json::Value::as_i64).unwrap_or(1_000) as i32;
                let cur_filter = s_val.get("curiosity_filter_bp").and_then(serde_json::Value::as_i64).unwrap_or(0);
                let auto_eff = s_val.get("autonomy_effect_bp").and_then(serde_json::Value::as_i64).unwrap_or(0);
                let is_high_order = s_val.get("is_high_order").and_then(serde_json::Value::as_i64).unwrap_or(0) > 0;
                let mut exps = [0i32; HIDDEN_TRAIT_COUNT];
                if let Some(arr) = s_val.get("trait_exposures_bp").and_then(serde_json::Value::as_array) {
                    for i in 0..HIDDEN_TRAIT_COUNT {
                        exps[i] = arr.get(i).and_then(serde_json::Value::as_i64).unwrap_or(0) as i32;
                    }
                }
                let treat_action = ChoiceActionExposure {
                    action_id: "treat".to_string(),
                    trait_exposures_bp: exps,
                    material_payoff_bp: mat_payoff,
                    switching_cost_bp: 800,
                    is_high_order_incentive: is_high_order,
                };
                let ctrl_action = ChoiceActionExposure {
                    action_id: "control".to_string(),
                    trait_exposures_bp: [0; HIDDEN_TRAIT_COUNT],
                    material_payoff_bp: 1_100,
                    switching_cost_bp: 0,
                    is_high_order_incentive: false,
                };
                let actions = [treat_action, ctrl_action];

                let mut qty_blocks: Vec<i64> = Vec::with_capacity(m_blocks);
                let mut qual_blocks: Vec<i64> = Vec::with_capacity(m_blocks);

                if let Some(ref host) = truth_opt {
                    // Derive real world-data block covariates from the polity's actual operational planets,
                    // literacy strata, governance modes, and firm utilization (zero synthetic magic arrays!).
                    let real_planet_biases: Vec<[i32; HIDDEN_TRAIT_COUNT]> = world
                        .galaxy
                        .planets
                        .values()
                        .filter(|pl| {
                            pl.owner_polity.as_deref() == Some(pid.as_str())
                                && pl.stage == ColonizationStage::Operational
                        })
                        .map(|pl| {
                            let is_fief = matches!(
                                world.governance.planets.get(&pl.id).map(|r| &r.governance),
                                Some(crate::v2::types::PlanetGovernance::FeudalFief { .. })
                            );
                            let lit_bp = world
                                .society
                                .strata
                                .planet_civilians
                                .get(&pl.id)
                                .map(|st| i32::from(st.literate_plus_bp()))
                                .unwrap_or(3_500);
                            let stab_shift = (pl.stability_bp as i32 - 6_500) / 4;
                            let firm_util = if pl.dev.firms.is_empty() {
                                7_500i32
                            } else {
                                (pl.dev.firms.values().map(|f| f.last_utilization_bp as i64).sum::<i64>()
                                    / (pl.dev.firms.len() as i64)) as i32
                            };
                            [
                                (lit_bp - 4_000) / 4,
                                if is_fief { 900 } else { -350 } + stab_shift / 2,
                                (firm_util - 7_500) / 3,
                                if is_fief { 700 } else { 0 },
                                (lit_bp - 3_500) / 3,
                                (firm_util - 7_000) / 4,
                            ]
                        })
                        .collect();
                    for b_idx in 0..m_blocks {
                        let base_pl = real_planet_biases
                            .get(b_idx % real_planet_biases.len().max(1))
                            .copied()
                            .unwrap_or([0; HIDDEN_TRAIT_COUNT]);
                        let strata_sub = ((b_idx as i32 % 4) - 1) * 350;
                        let b_bias = [
                            (base_pl[0] + strata_sub).clamp(-1_800, 1_800),
                            (base_pl[1] - strata_sub / 2).clamp(-1_800, 1_800),
                            (base_pl[2] + strata_sub / 2).clamp(-1_800, 1_800),
                            base_pl[3].clamp(-1_800, 1_800),
                            (base_pl[4] + strata_sub).clamp(-1_800, 1_800),
                            base_pl[5].clamp(-1_800, 1_800),
                        ];
                        let choice = host.sample_discrete_choice(10_000, &b_bias, food_shortage, &actions);
                        let treat_share = i64::from(choice.shares_bp.get("treat").copied().unwrap_or(2_000));
                        // Headcount growth (`bp`): driven by total applicant attraction (`treat_share`)
                        let qty_noise = host.deterministic_noise_bp(month, &study.study_id, &format!("{sid}:q:{b_idx}"), noise_span_bp);
                        let raw_qty = ((treat_share - 2_200) * 60 / 100 + qty_noise).clamp(-2_000, 7_500);

                        // Effective innovation / quality growth (`bp`):
                        // High material payoff without curiosity filtering attracts extrinsic applicants (adverse selection!)
                        // while strong curiosity filtering + autonomy amplifies true innovation!
                        let extrinsic_dilution = if cur_filter < 0 && i64::from(mat_payoff) >= 2_500 {
                            (raw_qty * 22) / 100
                        } else {
                            (raw_qty * (42 + cur_filter / 100).clamp(15, 95)) / 100
                        };
                        let qual_noise = host.deterministic_noise_bp(month, &study.study_id, &format!("{sid}:k:{b_idx}"), noise_span_bp);
                        let raw_qual = (extrinsic_dilution + (cur_filter * 35) / 100 + (auto_eff * 55) / 100 + qual_noise)
                            .clamp(-2_000, 7_500);

                        qty_blocks.push(raw_qty);
                        qual_blocks.push(raw_qual);
                    }
                }

                let (qty_mean, qty_hw, ev_grade) = match compute_empirical_interval_bp(&qty_blocks, t_crit) {
                    Some((m, hw)) => (m, hw, study.estimand_kind.clone()),
                    None => (0, 0, "insufficient_evidence".to_string()),
                };
                let (qual_mean, qual_hw) = compute_empirical_interval_bp(&qual_blocks, t_crit).unwrap_or((0, 0));
                let est_arm_cost_cr = div_trunc_zero(
                    i128::from(study.budget_cr) * i128::from(fiscal_mult_bp),
                    i128::from(k_arms as i64) * BP_SCALE,
                ) as i64;

                arm_outcomes.push(StudyArmOutcome {
                    school_id: sid.clone(),
                    label_zh,
                    hypothesis_zh: hyp_zh,
                    cost_tier_zh,
                    quantity_effect_bp: qty_mean,
                    quantity_half_width_bp: qty_hw,
                    quality_effect_bp: qual_mean,
                    quality_half_width_bp: qual_hw,
                    fiscal_cost_cr: est_arm_cost_cr.max(10),
                    independent_blocks: qty_blocks.len() as u16,
                    evidence_grade: ev_grade,
                });
            }
        } // `SocialTruthHost` DROPPED HERE!

        // Synthesize human-readable comparison strictly from public `arm_outcomes` in Lua!
        let lua_summary = eval_data_lua_policy(
            &data,
            "society/studies_and_institutions.lua",
            "summarize_competing_study",
            &json!({ "arms": arm_outcomes }),
        )?;
        let winner_school_id = lua_summary["winner_school_id"].as_str().unwrap_or("").to_string();
        let summary_zh = lua_summary["summary_zh"].as_str().unwrap_or("").to_string();

        // Record strictly public observations & conditional behavior estimates in `epistemic_books`!
        let book = world.society.epistemic_books.entry(pid.clone()).or_default();
        for arm in &arm_outcomes {
            let obs_id = format!("{}:{}", study.study_id, arm.school_id);
            book.observations.push(SocialObservationRecord {
                obs_id,
                topic_id: study.topic_id.clone(),
                arm_id: arm.school_id.clone(),
                observed_month: month,
                condition: cond_now.clone(),
                independent_blocks: arm.independent_blocks,
                quantity_effect_bp: arm.quantity_effect_bp,
                quantity_half_width_bp: arm.quantity_half_width_bp,
                quality_effect_bp: arm.quality_effect_bp,
                quality_half_width_bp: arm.quality_half_width_bp,
                fiscal_cost_cr: arm.fiscal_cost_cr,
                evidence_grade: arm.evidence_grade.clone(),
            });
            let model_key = format!("{}::{}", study.topic_id, arm.school_id);
            let prev_err = book
                .conditional_models
                .get(&model_key)
                .map(|prev| (prev.predicted_bp - arm.quality_effect_bp).unsigned_abs().min(10_000) as u16)
                .unwrap_or(0);
            book.conditional_models.insert(
                model_key.clone(),
                ConditionalBehaviorEstimate {
                    metric_id: model_key,
                    condition: cond_now.clone(),
                    predicted_bp: arm.quality_effect_bp,
                    uncertainty_bp: arm.quality_half_width_bp,
                    sample_blocks: u32::from(arm.independent_blocks),
                    last_observed_month: month,
                    out_of_sample_err_bp: prev_err,
                },
            );
        }
        // Keep bounded rolling archive (prevents Y400 bloat!)
        if book.observations.len() > 64 {
            let drop_n = book.observations.len() - 64;
            book.observations.drain(0..drop_n);
        }

        if let Some(ps) = world.society.polities.get_mut(&pid) {
            ps.completed_studies.push(CompletedCompetingStudy {
                study_id: study.study_id,
                topic_id: study.topic_id,
                topic_label_zh: study.topic_label_zh.clone(),
                domain: study.domain.key().to_string(),
                estimand_kind: study.estimand_kind,
                completed_month: month,
                condition: cond_now,
                arms: arm_outcomes,
                winner_school_id,
                summary_zh: summary_zh.clone(),
            });
            if ps.completed_studies.len() > 24 {
                let drop_n = ps.completed_studies.len() - 24;
                ps.completed_studies.drain(0..drop_n);
            }
        }
        notes.push(format!("社会科研院结项【{}】：{summary_zh}", study.topic_label_zh));
    }

    Ok(notes)
}
