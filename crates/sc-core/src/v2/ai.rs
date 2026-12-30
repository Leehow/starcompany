//! StarCompany V2 Deterministic Parallel AI: Daily Tactical Reactor & Monthly Strategic Planner.
//!
//! Architecture:
//! - **Zero-Lua Daily Hot Loop (`DailyLuaCalls == 0`)**: `react_daily` (`react_corp_daily` &
//!   `react_polity_daily_with_routes`) reads pre-baked rules from `world.luts().baked_rules`
//!   (`scripts/v2/formulas/baked_ai.lua`: `/daily_corp/*`, `/daily_polity/*`, `/tactical_fleet/*`)
//!   and `world.data().ai_weights` — zero `CompiledV2Data::official_base()` bypasses and zero daily Lua calls.
//! - **100% Lua + JSON Monthly Strategic Planner**: `plan_month_ai` routes through
//!   `plan_month_ai_with_host` (`WorldDataLuaHost` over `world.data_arc()`), delegating corporate
//!   monthly operations, RFQ bid margins, naval `mission_value` & `select_best_procurement`,
//!   sovereign monthly operations, sea-trial settlement (`evaluate_sea_trial_settlement_choice`),
//!   and macro strategy modulation to `scripts/v2/ai/sovereign_and_corp_ai.lua`.
//! - **Deterministic Multi-Core Rust**: Parallelized via `crate::v2::daily_pool`
//!   over read-only `&WorldV2` (each worker thread uses a thread-local `V2LuaRuntime` keyed by
//!   `bundle_hash`), followed by deterministic sorted merge and `arbitrate_month_ai_buckets`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military::{is_warship};
use crate::v2::types::{
    AccountId, BlueprintV2, ColonizationStage, ControllerKind, CorpState, DeliveryLotStatus,
    DiplomaticState, HouseStance, HullClass, InstalledPartCondition, LocationId, OwnerId,
    PlanetGovernance, PolityId, PolityState, ProcurementStatus, RfqSpec, RfqStatus, Seat,
    SeatCommand, WorldV2,
};

const SOV_CORP_AI_SCRIPT: &str = "ai/sovereign_and_corp_ai.lua";

#[inline]
fn baked_cfg_i64(obj: Option<&serde_json::Value>, key: &str, fallback: i64) -> i64 {
    obj.and_then(|m| m.get(key))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback)
}

/// Precomputed all-pairs shortest-path table over `world.galaxy.systems`.
struct StaticGalaxyRoutes(Arc<super::ai_sovereign_game::SovereignRouteTable>);

impl StaticGalaxyRoutes {
    fn build(world: &WorldV2) -> Self {
        Self(super::ai_sovereign_game::SovereignRouteTable::build_cached(
            world,
        ))
    }

    #[inline]
    fn hops(&self, from: &str, to: &str) -> Option<usize> {
        self.0.hops(from, to)
    }

    #[inline]
    fn path<'a>(&'a self, from: &str, to: &str) -> Option<Vec<&'a str>> {
        self.0.path(from, to)
    }
}

/// Lightweight `PolicyHost` adapter bound to `world.data_arc()` + `world.runtime_luts` so
/// `plan_month_ai` routes directly through `plan_month_ai_with_host` and evaluates the live
/// `CompiledV2Data` Lua bundle (never bypassing Lua!).
struct WorldDataLuaHost {
    data: Arc<sc_v2_data::types::CompiledV2Data>,
    luts: Arc<sc_v2_data::ops::lut::BakedLutBank>,
}

impl WorldDataLuaHost {
    fn from_world(world: &WorldV2) -> Self {
        let data = world.data_arc();
        let luts = world
            .runtime_luts
            .clone()
            .unwrap_or_else(crate::v2::policy_host::official_base_luts);
        Self { data, luts }
    }
}

impl crate::v2::policy_host::PolicyHost for WorldDataLuaHost {
    fn data(&self) -> Arc<sc_v2_data::types::CompiledV2Data> {
        self.data.clone()
    }

    fn luts(&self) -> Arc<sc_v2_data::ops::lut::BakedLutBank> {
        self.luts.clone()
    }

    fn supports_parallel_data_lua(&self) -> bool {
        true
    }

    fn evaluate_monthly_narrative(
        &mut self,
        _input: &crate::v2::policy_host::MonthlyNarrativeInput,
    ) -> Result<Vec<String>, CoreError> {
        Ok(Vec::new())
    }

    fn evaluate_swarm_director(
        &mut self,
        _input: &crate::v2::policy_host::SwarmDirectorInput,
    ) -> Result<crate::v2::policy_host::SwarmDirectorDecision, CoreError> {
        Ok(crate::v2::policy_host::SwarmDirectorDecision::None)
    }

    fn evaluate_wild_director(
        &mut self,
        _input: &crate::v2::policy_host::WildDirectorInput,
    ) -> Result<Vec<crate::v2::policy_host::WildDirectorDecision>, CoreError> {
        Ok(Vec::new())
    }

    fn evaluate_corp_science_ai(
        &mut self,
        _input: &crate::v2::policy_host::CorpScienceAiInput,
    ) -> Result<crate::v2::policy_host::CorpScienceAiPlan, CoreError> {
        Ok(crate::v2::policy_host::CorpScienceAiPlan::default())
    }

    fn eval_json_policy(
        &mut self,
        script_path: &str,
        fn_name: &str,
        ctx_json: &serde_json::Value,
    ) -> Result<Option<serde_json::Value>, CoreError> {
        crate::v2::policy_host::eval_data_lua_policy(&self.data, script_path, fn_name, ctx_json)
            .map(Some)
    }
}

/// Hot-reloadable strategic AI weights (loaded from `data/v2/ai/weights.json` / `scripts/ai/v2_ai.lua`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct V2AiWeights {
    pub corp_rfq_markup_bp: u32,
    pub corp_restock_cash_bp: u32,
    pub corp_expand_cash_milli: i64,
    pub lord_ships_per_system_bp: u32,
    pub lord_treasury_floor_milli: i64,
    pub lord_enfeoff_min_hops: u32,
    pub lord_gov_min_hops: u32,
    pub lord_aggression_bp: u32,
    pub war_strength_ratio_bp: u32,
    pub rival_aggression_bp: u32,
    pub rival_expansion_bp: u32,
    pub tariff_protect_ratio_bp: u32,
    pub ai_draft_utilization_bp: u32,
    #[serde(default = "default_corp_rd_pause_cash_milli")]
    pub corp_rd_pause_cash_milli: i64,
    #[serde(default = "default_corp_rd_full_cash_milli")]
    pub corp_rd_full_cash_milli: i64,
    #[serde(default = "default_gov_vs_fief_bias_bp")]
    pub gov_vs_fief_bias_bp: i64,
}

fn default_corp_rd_pause_cash_milli() -> i64 {
    550_000
}
fn default_corp_rd_full_cash_milli() -> i64 {
    1_400_000
}
fn default_gov_vs_fief_bias_bp() -> i64 {
    1_800
}

impl V2AiWeights {
    /// Construct `V2AiWeights` strictly from compiled Layer-1 JSON truth `AiWeightsData`.
    pub fn from_data(d: &sc_v2_data::types::AiWeightsData) -> Self {
        Self {
            corp_rfq_markup_bp: d.corp_rfq_markup_bp,
            corp_restock_cash_bp: d.corp_restock_cash_bp,
            corp_expand_cash_milli: d.corp_expand_cash_milli,
            lord_ships_per_system_bp: d.lord_ships_per_system_bp,
            lord_treasury_floor_milli: d.lord_treasury_floor_milli,
            lord_enfeoff_min_hops: d.lord_enfeoff_min_hops,
            lord_gov_min_hops: d.lord_gov_min_hops,
            lord_aggression_bp: d.lord_aggression_bp,
            war_strength_ratio_bp: d.war_strength_ratio_bp,
            rival_aggression_bp: d.rival_aggression_bp,
            rival_expansion_bp: d.rival_expansion_bp,
            tariff_protect_ratio_bp: d.tariff_protect_ratio_bp,
            ai_draft_utilization_bp: d.ai_draft_utilization_bp,
            corp_rd_pause_cash_milli: d.corp_rd_pause_cash_milli,
            corp_rd_full_cash_milli: d.corp_rd_full_cash_milli,
            gov_vs_fief_bias_bp: d.gov_vs_fief_bias_bp,
        }
    }
}

impl Default for V2AiWeights {
    fn default() -> Self {
        let base = sc_v2_data::types::CompiledV2Data::official_base();
        Self::from_data(&base.ai_weights)
    }
}

/// Check if a blueprint satisfies an RFQ's hard engineering requirements.
fn blueprint_matches_rfq(bp: &BlueprintV2, spec: &RfqSpec) -> bool {
    bp.hull_class == spec.hull_class
        && bp.specs.armor_milli >= spec.min_armor_milli
        && bp.specs.firepower_milli >= spec.min_firepower_milli
        && bp.specs.delta_v_milli >= spec.min_delta_v_milli
        && (spec.max_crew_nominal == 0 || bp.specs.crew_nominal <= spec.max_crew_nominal)
}

/// Pure-integer daily RFQ bid markup & minimum-margin evaluator (`DailyLuaCalls == 0`!).
/// Consumes pre-baked combo margins from `scripts/v2/formulas/baked_ai.lua` (`world.luts()`) and
/// `world.data().ai_weights` — NEVER calls `CompiledV2Data::official_base()`!
pub(crate) fn compute_daily_rfq_bid_multipliers_bp(
    world: &WorldV2,
    weights: &V2AiWeights,
    is_monopoly_hull: bool,
    at_war: bool,
    low_cash: bool,
) -> (u32, u32) {
    const COMBO_KEYS: [&str; 8] = [
        "m0_w0_c0", "m0_w0_c1", "m0_w1_c0", "m0_w1_c1", "m1_w0_c0", "m1_w0_c1", "m1_w1_c0",
        "m1_w1_c1",
    ];
    let luts = world.luts();
    let dc_cfg = luts.rule_at("/daily_corp");
    let data = world.data();
    let cfg = &data.prm_and_pricing.rfq_pricing;

    let baseline_weight_markup_bp = baked_cfg_i64(
        dc_cfg,
        "baseline_weight_markup_bp",
        data.i64_at(
            "/ai/weights/baseline_corp_rfq_markup_bp",
            i64::from(data.ai_weights.corp_rfq_markup_bp),
        ),
    );
    let weight_delta_bp = i64::from(weights.corp_rfq_markup_bp) - baseline_weight_markup_bp;

    let mut fallback_combo = cfg.base_margin_bp;
    if is_monopoly_hull {
        fallback_combo = fallback_combo.saturating_add(cfg.monopoly_bonus_bp);
    }
    if at_war {
        fallback_combo = fallback_combo.saturating_add(cfg.wartime_bonus_bp);
    }
    if low_cash {
        fallback_combo = fallback_combo.saturating_add(cfg.low_cash_discount_bp);
    }

    let combo_idx = (usize::from(is_monopoly_hull) << 2)
        | (usize::from(at_war) << 1)
        | usize::from(low_cash);
    let raw_combo_margin = dc_cfg
        .and_then(|m| m.get("rfq_combo_raw_margins_bp"))
        .and_then(|m| m.get(COMBO_KEYS[combo_idx]))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback_combo);
    let margin_bp = raw_combo_margin.saturating_add(weight_delta_bp);

    let min_m = baked_cfg_i64(dc_cfg, "min_margin_bp", cfg.min_margin_bp).max(0);
    let max_m = baked_cfg_i64(dc_cfg, "max_margin_bp", cfg.max_margin_bp).max(min_m);
    let clamped_margin = margin_bp.clamp(min_m, max_m);
    let desired_mult_bp = (10_000i64.saturating_add(clamped_margin)).clamp(10_000, 50_000) as u32;
    let baked_no_loss = baked_cfg_i64(dc_cfg, "min_no_loss_mult_bp", 10_000 + min_m);
    let min_no_loss_mult_bp = baked_no_loss.clamp(10_000, i64::from(desired_mult_bp)) as u32;
    (desired_mult_bp, min_no_loss_mult_bp)
}

fn select_feasible_rfq_blueprint<'a>(
    world: &WorldV2,
    corp: &'a CorpState,
    tender: &crate::v2::types::RfqTender,
    target_doctrine: super::ai_corp_game::AiShipDoctrine,
    daily_baked: bool,
    pre_plan_ctx: Option<&super::mobilization::OwnedDomesticPlanCtx>,
) -> Option<(&'a BlueprintV2, Milli)> {
    let luts = world.luts();
    let dc_cfg = luts.rule_at("/daily_corp");
    let per_lot_overhead = baked_cfg_i64(dc_cfg, "per_lot_overhead_days", 16).max(0) as u64;
    let min_per_lot = baked_cfg_i64(dc_cfg, "min_per_lot_days", 24).max(1) as u64;
    let fallback_lot = baked_cfg_i64(dc_cfg, "fallback_lot_days", 30).max(1) as u64;
    let shared_cap = baked_cfg_i64(dc_cfg, "shared_bp_cap", 4).max(1) as usize;

    let scale = tender.spec.hull_class.yard_scale();
    let berths = corp
        .assembly_yards
        .get(&scale)
        .map(|y| y.berths)
        .unwrap_or(0) as u64;
    let ready_hulls = super::buyers::corp_ready_stock_for_rfq(
        world,
        &corp.id,
        &tender.buyer_polity,
        &tender.spec,
    )
    .len() as u64;
    let need_build_qty = (tender.spec.quantity as u64).saturating_sub(ready_hulls);
    if need_build_qty > 0 && berths == 0 {
        return None;
    }

    let wf = super::corp_industry::compute_corp_workforce_efficiency_bp(world, corp);
    let yard_daily = crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(world.data(), world.try_luts(), corp, scale, wf).max(1) as u64;
    let active_job_days_sum: u64 = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
        .map(|j| {
            let labor_rem =
                (j.total_labor.saturating_sub(j.completed_labor) as u64).div_ceil(yard_daily);
            let mat_wait = if j.materials_due.is_empty() {
                0
            } else {
                super::types::DAYS_PER_MONTH_V2
            };
            labor_rem + mat_wait
        })
        .sum();
    let queued_lot_days_sum: u64 = world
        .contracts
        .procurements
        .values()
        .filter(|pc| {
            pc.seller_is_player_corp
                && pc.seller_id == corp.id
                && pc.status == super::types::ProcurementStatus::Active
                && pc.hull_class.yard_scale() == scale
        })
        .map(|pc| {
            let per_lot_days = pc
                .blueprint_id
                .as_ref()
                .and_then(|bid| corp.blueprints.get(bid))
                .map(|b| {
                    ((b.specs.labor_hours as u64).div_ceil(yard_daily) + per_lot_overhead)
                        .max(min_per_lot)
                })
                .unwrap_or(fallback_lot);
            let unstarted = pc
                .lots
                .iter()
                .filter(|l| {
                    l.status == super::types::DeliveryLotStatus::Queued
                        && l.build_job_id.is_none()
                        && l.delivered_ship_id.is_none()
                })
                .count() as u64;
            unstarted * per_lot_days
        })
        .sum();
    let pending_quoted_days_sum: u64 = world
        .contracts
        .tenders
        .values()
        .filter(|t2| {
            t2.id != tender.id
                && t2.status == RfqStatus::CorpQuoted
                && t2.corp_quote_seller_id.as_deref() == Some(corp.id.as_str())
                && t2.spec.hull_class.yard_scale() == scale
        })
        .map(|t2| {
            let per_d = t2
                .corp_quote_blueprint_id
                .as_ref()
                .and_then(|bid| corp.blueprints.get(bid))
                .map(|b| {
                    ((b.specs.labor_hours as u64).div_ceil(yard_daily) + per_lot_overhead)
                        .max(min_per_lot)
                })
                .unwrap_or(fallback_lot);
            (t2.spec.quantity as u64) * per_d
        })
        .sum();
    let prior_berth_days = if berths > 0 {
        (active_job_days_sum + queued_lot_days_sum + pending_quoted_days_sum).div_ceil(berths)
    } else {
        0
    };
    let has_staged_contract_backlog = corp
        .shipyard_jobs
        .iter()
        .any(|j| j.contract_id.is_some() && !j.materials_due.is_empty());

    let mut candidate_bps: Vec<&BlueprintV2> = Vec::new();
    let mut shared_bps: Vec<&BlueprintV2> = Vec::new();
    for bp in corp.blueprints.values() {
        if !blueprint_matches_rfq(bp, &tender.spec) {
            continue;
        }
        if bp.id.starts_with("bp_reg_shared_") {
            shared_bps.push(bp);
        } else {
            candidate_bps.push(bp);
        }
    }
    if shared_bps.len() > shared_cap {
        shared_bps.sort_by(|a, b| {
            a.specs
                .estimated_cost
                .cmp(&b.specs.estimated_cost)
                .then_with(|| b.created_day.cmp(&a.created_day))
                .then_with(|| a.id.cmp(&b.id))
        });
        shared_bps.truncate(shared_cap);
    }
    candidate_bps.extend(shared_bps);

    let owned_plan_ctx;
    let plan_ctx_ref = match pre_plan_ctx {
        Some(ctx) => ctx,
        None => {
            owned_plan_ctx = super::mobilization::OwnedDomesticPlanCtx::build(
                world,
                &corp.host_polity_id,
                &corp.hq_system_id,
            );
            &owned_plan_ctx
        }
    };

    candidate_bps
        .into_iter()
        .filter_map(|bp| {
            // Domestic-first sourcing (0 tariff, 0 freighter wait, preserves home tax loop);
            // seamlessly fall back to met-neighbor imports (`AutoCheapest`) only when domestic
            // cannot fulfill or stage the hull!
            let mut quote = super::corp_industry::quote_with_advance_with_ctx(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("contract"),
                super::types::JitProcurementChannel::DomesticOnly,
                tender.spec.price_cap_per_ship,
                true,
                Some(plan_ctx_ref),
            );
            if !(quote.valid || quote.can_stage) && !plan_ctx_ref.open_partners_with_hops.is_empty()
            {
                let intl_q = super::corp_industry::quote_with_advance_with_ctx(
                    world,
                    &corp.id,
                    &bp.id,
                    None,
                    Some("contract"),
                    super::types::JitProcurementChannel::AutoCheapest,
                    tender.spec.price_cap_per_ship,
                    true,
                    Some(plan_ctx_ref),
                );
                if intl_q.valid || intl_q.can_stage {
                    quote = intl_q;
                }
            }
            if need_build_qty > 0 && quote.can_stage && has_staged_contract_backlog {
                return None;
            }
            let lead = if quote.can_stage {
                super::types::DAYS_PER_MONTH_V2
            } else {
                0
            };
            let req_days = if need_build_qty == 0 {
                2
            } else {
                prior_berth_days + (quote.estimated_build_days as u64 + lead) * need_build_qty + 2
            };
            if (quote.valid || quote.can_stage)
                && !quote.hq_blockaded
                && quote.grand_total_cash_due <= tender.spec.price_cap_per_ship
                && tender.spec.deadline_day.saturating_sub(world.clock.day) >= req_days
            {
                Some((bp, quote.grand_total_cash_due))
            } else {
                None
            }
        })
        .min_by(|(a, a_due), (b, b_due)| {
            if daily_baked {
                super::ai_corp_game::rank_blueprint_for_rfq_score_baked(
                    luts,
                    a,
                    *a_due,
                    target_doctrine,
                )
                .cmp(&super::ai_corp_game::rank_blueprint_for_rfq_score_baked(
                    luts,
                    b,
                    *b_due,
                    target_doctrine,
                ))
            } else {
                super::ai_corp_game::rank_blueprint_for_rfq_score_with_data(&world.data_arc(), a, *a_due, target_doctrine).cmp(
                    &super::ai_corp_game::rank_blueprint_for_rfq_score_with_data(&world.data_arc(), b, *b_due, target_doctrine),
                )
            }
        })
}

/// Pre-filtered read-only daily shared index built ONCE in `react_daily_plan` so all polities and
/// corps avoid 14× redundant scans over historical tenders, historical pitches, ships, and battles.
struct DailyAiSharedContext<'a> {
    corp_quotable_tenders: Vec<&'a crate::v2::types::RfqTender>,
    polity_awardable_tenders: BTreeMap<&'a str, Vec<&'a crate::v2::types::RfqTender>>,
    polity_open_partners: BTreeMap<&'a str, BTreeSet<String>>,
    corp_active_pitches: BTreeMap<&'a str, Vec<&'a crate::v2::ship_pitch::BlueprintPitchProposal>>,
    polity_active_pitches: BTreeMap<&'a str, Vec<&'a crate::v2::ship_pitch::BlueprintPitchProposal>>,
    sorted_gov_cands: Vec<&'a crate::v2::types::GovCandidate>,
    vacant_planets_by_polity: BTreeMap<&'a str, Vec<(&'a str, Milli)>>,
    polity_reserves: BTreeMap<PolityId, Milli>,
    in_battle_sys: BTreeSet<&'a str>,
    swarm_fleet_systems: BTreeSet<&'a str>,
    tactical_ships: Option<super::ai_sovereign_game::DailyTacticalShipIndex<'a>>,
}

/// Evaluate daily tactical commands for a single AI corporation (`DailyLuaCalls == 0`).
fn react_corp_daily<'a>(
    world: &'a WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
    shared: Option<&DailyAiSharedContext<'a>>,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let luts = world.luts();
    let dc_cfg = luts.rule_at("/daily_corp");

    // 1. Auto-quote on open & competitively quotable domestic/met-foreign RFQs (`DailyLuaCalls == 0`).
    let mut prm_daily_cache: Option<super::ai_corp_game::PrmPlusRegretState> = None;
    let mut saved_bp_for_hull: BTreeSet<HullClass> = BTreeSet::new();
    let min_rd_reserve = baked_cfg_i64(
        dc_cfg,
        "min_rd_reserve_milli",
        world.data().prm_and_pricing.corp_safety_floor.min_rd_reserve_milli,
    );
    let undercut_bp = baked_cfg_i64(dc_cfg, "npc_anchor_undercut_bp", 9_800);
    let foreign_undercut_bp = baked_cfg_i64(dc_cfg, "foreign_rfq_undercut_step_bp", 9_800);
    let home_pref_bp = baked_cfg_i64(dc_cfg, "home_corp_rfq_preference_bp", 800).clamp(0, 5_000);
    let mut open_partners_cache: Option<BTreeSet<String>> = None;
    let mut corp_plan_ctx_cache: Option<super::mobilization::OwnedDomesticPlanCtx> = None;

    let mut handle_tender = |tender: &crate::v2::types::RfqTender| {
        if corp.receivership_active
            || !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted)
            || tender.spec.deadline_day <= world.clock.day
        {
            return;
        }
        if tender.status == RfqStatus::CorpQuoted
            && tender.corp_quote_seller_id.as_deref() == Some(corp.id.as_str())
        {
            return;
        }
        let is_foreign = tender.buyer_polity != corp.host_polity_id;
        if is_foreign {
            let is_partner = if let Some(ctx) = shared {
                ctx.polity_open_partners
                    .get(corp.host_polity_id.as_str())
                    .is_some_and(|set| set.contains(&tender.buyer_polity))
            } else {
                open_partners_cache
                    .get_or_insert_with(|| {
                        super::vic3_economy::open_market_partners(world, &corp.host_polity_id)
                            .into_iter()
                            .collect()
                    })
                    .contains(&tender.buyer_polity)
            };
            if !is_partner {
                return;
            }
        }
        // Fast O(1) guard before expensive JIT quote: skip if we have zero berths for this hull scale
        // and no ready stock on hand.
        let req_scale = tender.spec.hull_class.yard_scale();
        if corp
            .assembly_yards
            .get(&req_scale)
            .map(|y| y.berths)
            .unwrap_or(0)
            == 0
            && world.ledger.offers.is_empty()
        {
            return;
        }
        let prm_daily = prm_daily_cache.get_or_insert_with(|| {
            super::ai_corp_game::evaluate_corp_prm_plus_from_world_daily(world, corp).1
        });

        let plan_ctx = corp_plan_ctx_cache.get_or_insert_with(|| {
            super::mobilization::OwnedDomesticPlanCtx::build(
                world,
                &corp.host_polity_id,
                &corp.hq_system_id,
            )
        });
        let matching_bp = select_feasible_rfq_blueprint(
            world,
            corp,
            tender,
            prm_daily.chosen_doctrine,
            true,
            Some(plan_ctx),
        );

        if let Some((bp, live_due)) = matching_bp {
            let is_monopoly_hull = !tender.spec.hull_class.is_small_screen();
            let buyer_at_war = world.polities.get(&tender.buyer_polity).is_some_and(|p| {
                p.diplomacy
                    .values()
                    .any(|d| matches!(d, DiplomaticState::War { .. }))
            });
            let low_cash_floor = weights.corp_rd_full_cash_milli.max(min_rd_reserve);
            let low_cash = corp.receivership_active || corp_cash.raw() < low_cash_floor;
            let (desired_mult_bp, min_no_loss_mult_bp) = compute_daily_rfq_bid_multipliers_bp(
                world,
                weights,
                is_monopoly_hull,
                buyer_at_war,
                low_cash,
            );
            let cost_floor = bp
                .specs
                .estimated_cost
                .max(live_due)
                .mul_bp(i64::from(desired_mult_bp));
            let min_no_loss = live_due.mul_bp(i64::from(min_no_loss_mult_bp));
            let competitive = tender.npc_anchor.unit_price.mul_bp(undercut_bp);
            let desired = cost_floor.max(competitive);
            let mut unit_price = desired.min(tender.spec.price_cap_per_ship);
            if let Some(prev_price) = tender.corp_quote_unit_price {
                let prev_is_home = tender
                    .corp_quote_seller_id
                    .as_deref()
                    .and_then(|sid| world.corps.get(sid))
                    .is_some_and(|c| c.host_polity_id == tender.buyer_polity);
                let max_winning = if is_foreign && prev_is_home {
                    let denom = 10_000i128 + home_pref_bp as i128;
                    let raw = (((prev_price.raw() as i128) * 10_000 - 1) / denom)
                        .saturating_sub(1_000)
                        .max(0) as i64;
                    Milli(raw)
                } else if !is_foreign && !prev_is_home {
                    prev_price.mul_bp(10_000 + home_pref_bp)
                } else {
                    prev_price
                        .mul_bp(foreign_undercut_bp)
                        .min(Milli(prev_price.raw().saturating_sub(1_000)))
                };
                if max_winning < min_no_loss || max_winning.raw() <= 0 {
                    return;
                }
                unit_price = unit_price.min(max_winning);
            }
            if unit_price.raw() > 0 && unit_price >= min_no_loss {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SubmitRfqQuote {
                        contract_id: tender.id.clone(),
                        blueprint_id: bp.id.clone(),
                        unit_price,
                    },
                ));
            }
        } else if !is_foreign
            && !saved_bp_for_hull.contains(&tender.spec.hull_class)
            && !corp
                .blueprints
                .values()
                .any(|bp| bp.specs.valid && blueprint_matches_rfq(bp, &tender.spec))
        {
            let max_auto = if corp.unlocked_tags.contains("automation_t3") {
                3u8
            } else {
                2u8
            };
            let max_arm = if corp.unlocked_tags.contains("armor_t3") {
                3u8
            } else {
                2u8
            };
            let max_thr = if corp.unlocked_tags.contains("thruster_t3") {
                3u8
            } else {
                2u8
            };
            let mut chosen: Option<(u8, u8, u8, u8, &'static str)> = None;
            'tier_search: for auto in 0..=max_auto {
                for arm in 1..=max_arm {
                    for wpn in 1..=3u8 {
                        for thr in 1..=max_thr {
                            let specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(
                                world.data(),
                                tender.spec.hull_class,
                                thr,
                                arm,
                                wpn,
                                auto,
                                "proc_standard",
                            );
                            if specs.armor_milli >= tender.spec.min_armor_milli
                                && specs.firepower_milli >= tender.spec.min_firepower_milli
                                && specs.delta_v_milli >= tender.spec.min_delta_v_milli
                                && (tender.spec.max_crew_nominal == 0
                                    || specs.crew_nominal <= tender.spec.max_crew_nominal)
                            {
                                chosen = Some((thr, arm, wpn, auto, "proc_standard"));
                                break 'tier_search;
                            }
                        }
                    }
                }
            }
            if let Some(chosen) = chosen {
                saved_bp_for_hull.insert(tender.spec.hull_class);
                cmds.push((
                    seat.clone(),
                    SeatCommand::SaveBlueprint {
                        name: format!(
                            "{:?}-T{}{}{}-A{}",
                            tender.spec.hull_class, chosen.0, chosen.1, chosen.2, chosen.3
                        ),
                        hull_class: tender.spec.hull_class,
                        thruster_tier: chosen.0,
                        armor_tier: chosen.1,
                        weapon_tier: chosen.2,
                        automation_tier: chosen.3,
                        process_id: chosen.4.to_string(),
                        slots: None,
                    },
                ));
            }
        }
    };
    if let Some(ctx) = shared {
        for tender in &ctx.corp_quotable_tenders {
            handle_tender(tender);
        }
    } else {
        for tender in world.contracts.tenders.values() {
            handle_tender(tender);
        }
    }

    // 2. Accept Survey Agency ship build offer if we have a free Small assembly berth.
    let mut free_by_scale: BTreeMap<crate::v2::types::YardScale, u32> = BTreeMap::new();
    for scale in crate::v2::types::YardScale::ALL {
        let berths = corp
            .assembly_yards
            .get(&scale)
            .map(|y| y.berths)
            .unwrap_or(0);
        let busy = corp
            .shipyard_jobs
            .iter()
            .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
            .count() as u32;
        free_by_scale.insert(scale, berths.saturating_sub(busy));
    }
    let survey_min_cash = Milli(baked_cfg_i64(
        dc_cfg,
        "survey_offer_min_cash_milli",
        300_000,
    ));
    if let Some(offer) = world
        .survey_agencies
        .get(&corp.host_polity_id)
        .and_then(|a| a.active_ship_offer.as_ref())
    {
        let scale = offer.hull_class.yard_scale();
        let free_berths = free_by_scale.get(&scale).copied().unwrap_or(0);
        let agency_bal = world
            .ledger
            .balance(&AccountId::SurveyAgency(corp.host_polity_id.clone()));
        if world.clock.day <= offer.expires_day
            && offer.expires_day.saturating_sub(world.clock.day) % 10 == 0
            && free_berths > 0
            && corp_cash >= survey_min_cash
            && offer.reward_trade > Milli::ZERO
            && agency_bal >= offer.reward_trade
        {
            cmds.push((
                seat.clone(),
                SeatCommand::RespondSurveyShipOrder {
                    offer_id: offer.id.clone(),
                    accept: true,
                    blueprint_id: None,
                },
            ));
            *free_by_scale.entry(scale).or_insert(0) = free_berths.saturating_sub(1);
        }
    }

    // 3. Respond to active governor kickback demands (only for player corp).
    if corp.id == world.player_corp_id {
        for kb in &world.governance.active_kickbacks {
            let reply = if world.charter.audit_right {
                "report"
            } else {
                "refuse"
            };
            cmds.push((
                seat.clone(),
                SeatCommand::ReplyKickback {
                    demand_id: kb.id.clone(),
                    reply: reply.to_string(),
                },
            ));
        }
    }

    cmds.extend(super::ship_pitch::plan_corp_pitch_daily_commands(world, corp));
    let corp_pitches = shared.map(|ctx| {
        ctx.corp_active_pitches
            .get(corp.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    });
    cmds.extend(super::ai_corp_game::react_corp_game_daily_with_pitches(
        world,
        corp,
        corp_pitches,
    ));

    cmds
}

/// Evaluate daily tactical commands for a single AI polity (`DailyLuaCalls == 0`).
#[cfg(test)]
fn react_polity_daily(world: &WorldV2, polity: &PolityState) -> Vec<(Seat, SeatCommand)> {
    let routes = StaticGalaxyRoutes::build(world);
    let geo_eval =
        super::ai_sovereign_game::evaluate_geopolitical_system_with_routes_baked(world, &routes.0);
    react_polity_daily_with_routes(world, polity, &routes, &routes.0, &geo_eval, None, None)
}

fn mission_window_daily(
    w: &WorldV2,
    p: &PolityState,
    hops: u32,
    routes: &StaticGalaxyRoutes,
) -> u32 {
    let base = w.rules_cfg.procurement_horizon_days;
    if reinforcement_hops(w, p, routes).is_some() {
        return base.div_ceil(2);
    }
    if p.diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }))
    {
        let resupply = hops.saturating_mul(2 * crate::v2::types::DAYS_PER_MONTH_V2 as u32);
        return base.saturating_add(resupply);
    }
    base
}

/// Zero-Lua daily `mission_value` evaluator (`DailyLuaCalls == 0`) backed by `/daily_polity/mission_*`
/// rules from `scripts/v2/formulas/baked_ai.lua`.
fn mission_value_daily(
    w: &WorldV2,
    p: &PolityState,
    s: &super::types::FrozenShipSpecs,
    price: Milli,
    hops: u32,
    build_days: u32,
    routes: &StaticGalaxyRoutes,
) -> i128 {
    use super::{
        military::{HOP_DELTA_V_COST_MILLI},
        vic3_economy::{domestic_price, mul_milli},
    };
    let travel = crate::v2::military::hop_travel_days_for_data(w.data(), s.accel_milli).saturating_mul(hops);
    if s.delta_v_milli < 2 * hops as i64 * HOP_DELTA_V_COST_MILLI || price.raw() <= 0 || !s.valid {
        return 0;
    }
    let dp_cfg = w.luts().rule_at("/daily_polity");
    let base_window = mission_window_daily(w, p, hops, routes);
    let med_min = baked_cfg_i64(dp_cfg, "mission_medium_min_window_days", 3_600).max(1) as u32;
    let cap_min = baked_cfg_i64(dp_cfg, "mission_capital_min_window_days", 10_800).max(1) as u32;
    let window = match s.hull_class.yard_scale() {
        super::types::YardScale::Small => base_window,
        super::types::YardScale::Medium => base_window.max(med_min),
        super::types::YardScale::Capital => base_window.max(cap_min),
    };
    let active = window
        .saturating_sub(build_days)
        .saturating_sub(travel.saturating_mul(2));
    if active == 0 {
        return 0;
    }
    let e_div = baked_cfg_i64(dp_cfg, "mission_energy_supply_div", 2).max(1);
    let e_min = baked_cfg_i64(dp_cfg, "mission_energy_min_milli", 100);
    let f_per_1k = baked_cfg_i64(dp_cfg, "mission_food_per_1k_crew_milli", 12);
    let a_denom = baked_cfg_i64(dp_cfg, "mission_alloy_rel_denom", 40_000).max(1);
    let armor_mult = baked_cfg_i64(dp_cfg, "mission_armor_hp_mult", 2);
    let min_pen = baked_cfg_i64(dp_cfg, "mission_min_pen_milli", 10_000);
    let pwr_div = baked_cfg_i64(dp_cfg, "mission_power_div", 250).max(1) as i128;

    let supply = s.supply_per_day_milli.max(0);
    let upkeep =
        |key: &str, q: i64| mul_milli(domestic_price(w, &p.id, key), Milli(q)).raw() as i128;
    let per_day = upkeep("energy", (supply / e_div).max(e_min))
        + upkeep("food", ((s.crew_nominal as i64 * f_per_1k) + 999) / 1_000)
        + upkeep(
            "alloys",
            supply * (10_000 - s.reliability_bp.min(10_000)) as i64 / a_denom,
        );
    let total = price.raw() as i128 + per_day * (active + travel * 2) as i128;
    let effective_hp = (s.max_hp_milli.max(0) + s.armor_milli.max(0) * armor_mult).max(0) as u64;
    let pen_factor = (s.penetration_milli.max(min_pen).max(0) as u64).isqrt() as i128;
    let power = s.firepower_milli.max(0) as i128
        * effective_hp.isqrt() as i128
        * pen_factor
        / pwr_div
        * s.reliability_bp as i128;
    power * active as i128 / total.max(1)
}

#[derive(Debug, Clone, Copy)]
struct DailyPolityBakedCfg {
    treasury_floor_milli: i64,
    zombie_grace_days: u64,
    strategic_tax_div: i128,
    non_strategic_tax_div: i128,
    gov_cov_months: i128,
    near_guard_max_hops: usize,
    prov_guard_griev_bp: i64,
    crit_hp_pct: i64,
    low_hp_pct: i64,
    low_fuel_bp: u32,
    swarm_launch_fuel_bp: u32,
    normal_launch_fuel_bp: u32,
}

impl DailyPolityBakedCfg {
    fn from_world(world: &WorldV2) -> Self {
        thread_local! {
            static DP_CFG_CACHE: std::cell::RefCell<
                Option<(String, usize, DailyPolityBakedCfg)>,
            > = const { std::cell::RefCell::new(None) };
        }
        let data = world.data();
        let luts = world.luts();
        let luts_ptr = luts as *const sc_v2_data::ops::lut::BakedLutBank as usize;
        if let Some(hit) = DP_CFG_CACHE.with(|c| {
            let b = c.borrow();
            if let Some((ref bh, lp, cfg)) = *b {
                if bh == &data.bundle_hash && lp == luts_ptr {
                    return Some(cfg);
                }
            }
            None
        }) {
            return hit;
        }
        let dp_cfg = luts.rule_at("/daily_polity");
        let tf_cfg = luts.rule_at("/tactical_fleet");
        let cfg = Self {
            treasury_floor_milli: baked_cfg_i64(
                dp_cfg,
                "lord_treasury_floor_milli",
                data.ai_weights.lord_treasury_floor_milli,
            ),
            zombie_grace_days: baked_cfg_i64(dp_cfg, "zombie_tender_grace_days", 14).max(1) as u64,
            strategic_tax_div: baked_cfg_i64(dp_cfg, "strategic_tax_div", 1).max(1) as i128,
            non_strategic_tax_div: baked_cfg_i64(dp_cfg, "non_strategic_tax_div", 2).max(1) as i128,
            gov_cov_months: baked_cfg_i64(dp_cfg, "gov_coverage_months", 12).max(1) as i128,
            near_guard_max_hops: baked_cfg_i64(tf_cfg, "near_guard_max_hops", 3).max(1) as usize,
            prov_guard_griev_bp: baked_cfg_i64(tf_cfg, "provincial_guard_grievance_bp", 4_000),
            crit_hp_pct: baked_cfg_i64(tf_cfg, "critical_hp_pct", 35),
            low_hp_pct: baked_cfg_i64(tf_cfg, "low_hp_pct", 45),
            low_fuel_bp: baked_cfg_i64(tf_cfg, "low_fuel_bp", 3_000).max(0) as u32,
            swarm_launch_fuel_bp: baked_cfg_i64(tf_cfg, "swarm_launch_fuel_bp", 5_500).max(0)
                as u32,
            normal_launch_fuel_bp: baked_cfg_i64(tf_cfg, "normal_launch_fuel_bp", 7_000).max(0)
                as u32,
        };
        DP_CFG_CACHE.with(|c| {
            *c.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, cfg));
        });
        cfg
    }
}

fn react_polity_daily_with_routes<'a>(
    world: &'a WorldV2,
    polity: &PolityState,
    routes: &StaticGalaxyRoutes,
    sov_routes: &super::ai_sovereign_game::SovereignRouteTable,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    precomputed_sla: Option<Milli>,
    shared: Option<&DailyAiSharedContext<'a>>,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated || super::ai_sovereign_game::is_crisis_polity(world, &polity.id) {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let dp_baked = DailyPolityBakedCfg::from_world(world);

    let treasury_bal = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let reinf_hops = reinforcement_hops(world, polity, routes);
    let homeland_urgent =
        super::policy::homeland_threatened(world, &polity.id) || reinf_hops.is_some();
    if homeland_urgent {
        let cur_plan = super::policy::active_or_pending_plan(world, &polity.id);
        if !cur_plan.defense_credit || cur_plan.mode != "war" {
            cmds.push((
                seat.clone(),
                SeatCommand::SetEconomicPolicy {
                    mode: "war".into(),
                    rates: None,
                    security: cur_plan.security,
                    defense_credit: true,
                },
            ));
        }
    }
    let defense_credit_avail =
        if homeland_urgent && super::policy::defense_credit(world, &polity.id) {
            super::banking::defense_limit(world, &polity.id)
        } else {
            Milli::ZERO
        };

    let treasury_floor_milli = dp_baked.treasury_floor_milli;
    let zombie_grace_days = dp_baked.zombie_grace_days;
    let strategic_tax_div = dp_baked.strategic_tax_div;
    let non_strategic_tax_div = dp_baked.non_strategic_tax_div;

    let pub_reserve = match shared.and_then(|ctx| ctx.polity_reserves.get(&polity.id).copied()) {
        Some(res) => res,
        None => match precomputed_sla {
            Some(sla) => super::public_finance::reserve_with_sla(world, polity, sla),
            None => super::public_finance::reserve(world, polity),
        },
    };
    let mut budget = (treasury_bal - pub_reserve - Milli(treasury_floor_milli)).raw() as i128;
    let mut defense_budget = if homeland_urgent && defense_credit_avail > Milli::ZERO {
        (treasury_bal + defense_credit_avail).raw() as i128
    } else {
        budget
    };
    let mut claimed_ready_ships: BTreeSet<String> = BTreeSet::new();

    let mut handle_polity_tender = |t: &crate::v2::types::RfqTender| {
        if t.buyer_polity != polity.id || t.spec.deadline_day <= world.clock.day {
            return;
        }
        if !(t.status == RfqStatus::CorpQuoted
            || (t.status == RfqStatus::Open && world.clock.day > t.matching_deadline_day))
        {
            return;
        }
        if world.clock.day > t.matching_deadline_day.saturating_add(zombie_grace_days) {
            return;
        }
        let qty = t.spec.quantity as i128;
        let use_defense_budget = homeland_urgent
            && is_warship(t.spec.hull_class)
            && defense_credit_avail > Milli::ZERO;
        let eff_budget = if use_defense_budget {
            defense_budget.max(budget)
        } else {
            budget
        };
        let affordable = |price: Milli| {
            price.raw() > 0
                && price <= t.spec.price_cap_per_ship
                && price.raw() as i128 * qty <= eff_budget
        };
        let remaining = (t.spec.deadline_day - world.clock.day).min(u32::MAX as u64) as u32;
        let hops = (t.spec.min_delta_v_milli.max(0)
            / (2 * super::military::HOP_DELTA_V_COST_MILLI))
            .min(u32::MAX as i64) as u32;
        let elapsed = world
            .clock
            .day
            .saturating_sub(t.created_day)
            .min(u32::MAX as u64) as u32;
        let npc = &t.npc_anchor;
        let npc_days = npc.delivery_days_per_ship.saturating_mul(t.spec.quantity);
        let alternative = if super::contracts::eligible_yard(world, t)
            && affordable(npc.unit_price)
            && npc_days <= remaining
            && npc.specs.delta_v_milli >= t.spec.min_delta_v_milli
        {
            mission_value_daily(
                world,
                polity,
                &npc.specs,
                npc.unit_price,
                hops,
                npc_days.saturating_add(elapsed),
                routes,
            )
        } else {
            0
        };
        let quoting_corp_id = t
            .corp_quote_seller_id
            .as_deref()
            .or_else(|| {
                t.corp_quote_blueprint_id.as_deref().and_then(|bpid| {
                    super::ai_sovereign_game::host_corp_for_polity(world, &polity.id)
                        .filter(|c| c.blueprints.contains_key(bpid))
                        .map(|c| c.id.as_str())
                        .or_else(|| {
                            world
                                .corps
                                .values()
                                .find(|c| c.blueprints.contains_key(bpid))
                                .map(|c| c.id.as_str())
                        })
                })
            })
            .unwrap_or(world.player_corp_id.as_str());
        let ready_hulls: Vec<String> = super::buyers::corp_ready_stock_for_rfq(
            world,
            quoting_corp_id,
            &polity.id,
            &t.spec,
        )
        .into_iter()
        .filter(|sid| !claimed_ready_ships.contains(sid))
        .take(t.spec.quantity as usize)
        .collect();
        let build_qty = t.spec.quantity.saturating_sub(ready_hulls.len() as u32);
        let quoting_corp_receivership = world
            .corps
            .get(quoting_corp_id)
            .is_some_and(|c| c.receivership_active);
        let offer = (!quoting_corp_receivership)
            .then_some(())
            .and_then(|_| t.corp_quote_unit_price)
            .filter(|&price| affordable(price))
            .zip(
                t.corp_quote_blueprint_id
                    .as_ref()
                    .and_then(|id| world.corps.get(quoting_corp_id)?.blueprints.get(id)),
            )
            .filter(|(_, bp)| blueprint_matches_rfq(bp, &t.spec))
            .and_then(|(price, bp)| {
                if build_qty == 0 {
                    let score = mission_value_daily(
                        world,
                        polity,
                        &bp.specs,
                        price,
                        hops,
                        elapsed.saturating_add(1),
                        routes,
                    );
                    return Some((price, score));
                }
                let berths = world
                    .corps
                    .get(quoting_corp_id)
                    .and_then(|c| c.assembly_yards.get(&bp.hull_class.yard_scale()))
                    .map(|y| y.berths)
                    .unwrap_or(0);
                if berths == 0 {
                    return None;
                }
                let berth_wait_days = world
                    .corps
                    .get(quoting_corp_id)
                    .map(|c| {
                        let scale = bp.hull_class.yard_scale();
                        let wf =
                            super::corp_industry::compute_corp_workforce_efficiency_bp(world, c);
                        let daily =
                            crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(world.data(), world.try_luts(), c, scale, wf).max(1);
                        let mut busy_rem: Vec<u32> = c
                            .shipyard_jobs
                            .iter()
                            .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
                            .map(|j| {
                                let labor_rem =
                                    j.total_labor.saturating_sub(j.completed_labor).div_ceil(daily);
                                let mat_wait = if j.materials_due.is_empty() {
                                    0
                                } else {
                                    super::types::DAYS_PER_MONTH_V2 as u32
                                };
                                labor_rem.saturating_add(mat_wait)
                            })
                            .collect();
                        if (busy_rem.len() as u32) < berths {
                            0
                        } else {
                            busy_rem.sort_unstable();
                            busy_rem.first().copied().unwrap_or(0)
                        }
                    })
                    .unwrap_or(0);
                if berth_wait_days >= remaining {
                    return None;
                }
                let mut q = super::corp_industry::quote_with_advance_with_ctx(
                    world,
                    quoting_corp_id,
                    &bp.id,
                    None,
                    Some("contract"),
                    super::types::JitProcurementChannel::DomesticOnly,
                    Milli(price.raw().saturating_mul(t.spec.quantity as i64)),
                    true,
                    None,
                );
                if !(q.valid || q.can_stage) {
                    let intl_q = super::corp_industry::quote_with_advance_with_ctx(
                        world,
                        quoting_corp_id,
                        &bp.id,
                        None,
                        Some("contract"),
                        super::types::JitProcurementChannel::AutoCheapest,
                        Milli(price.raw().saturating_mul(t.spec.quantity as i64)),
                        true,
                        None,
                    );
                    if intl_q.valid || intl_q.can_stage {
                        q = intl_q;
                    }
                }
                if !(q.valid || q.can_stage) || q.hq_blockaded {
                    return None;
                }
                let waves = build_qty.div_ceil(berths);
                let build_days =
                    berth_wait_days.saturating_add(q.estimated_build_days.saturating_mul(waves));
                let mut staging_days = 0u32;
                if super::vic3_economy::open_market_partners(world, &polity.id).is_empty() {
                    if let Some(book) = world.markets.domestic.get(&polity.id) {
                        let mut existing_due: BTreeMap<String, i128> = BTreeMap::new();
                        if let Some(corp) = world.corps.get(quoting_corp_id) {
                            for j in &corp.shipyard_jobs {
                                for (r, qm) in &j.materials_due {
                                    *existing_due.entry(r.clone()).or_insert(0) +=
                                        qm.raw() as i128;
                                }
                            }
                            for pc in world.contracts.procurements.values() {
                                if pc.seller_is_player_corp
                                    && pc.seller_id == corp.id
                                    && pc.status == ProcurementStatus::Active
                                {
                                    let q_lots = pc
                                        .lots
                                        .iter()
                                        .filter(|l| {
                                            l.status == DeliveryLotStatus::Queued
                                                && l.build_job_id.is_none()
                                        })
                                        .count() as i128;
                                    if q_lots > 0 {
                                        if let Some(bp_ref) = pc
                                            .blueprint_id
                                            .as_ref()
                                            .and_then(|id| corp.blueprints.get(id))
                                        {
                                            for (r, qm) in &bp_ref.specs.material_bom {
                                                *existing_due.entry(r.clone()).or_insert(0) +=
                                                    qm.raw() as i128 * q_lots;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let avail_cycles = remaining.saturating_sub(build_days) as i128
                            / super::types::DAYS_PER_MONTH_V2 as i128;
                        let mut max_stage_months = 0u32;
                        for line in &q.material_lines {
                            let past_sup = book
                                .last_monthly_supply
                                .get(&line.resource_id)
                                .copied()
                                .unwrap_or_default();
                            let cap_sup = super::corporate_market::domestic_monthly_capacity(
                                world,
                                &polity.id,
                                &line.resource_id,
                            );
                            let monthly_sup = past_sup.max(cap_sup);
                            let stock =
                                super::mobilization::available(world, &polity.id, &line.resource_id);
                            let prior_due = existing_due.get(&line.resource_id).copied().unwrap_or(0);
                            let total_req =
                                line.required_qty.raw() as i128 * build_qty as i128 + prior_due;
                            let have_now =
                                line.concession_credit_qty.raw() as i128 + stock.raw() as i128;
                            if total_req > have_now + monthly_sup.raw() as i128 * avail_cycles {
                                return None;
                            }
                            if total_req > have_now {
                                let short = total_req - have_now;
                                let m = if monthly_sup.raw() > 0 {
                                    ((short + monthly_sup.raw() as i128 - 1)
                                        / monthly_sup.raw() as i128) as u32
                                } else {
                                    u32::MAX
                                };
                                max_stage_months = max_stage_months.max(m);
                            }
                        }
                        if max_stage_months > 0 {
                            staging_days = max_stage_months
                                .saturating_mul(super::types::DAYS_PER_MONTH_V2 as u32);
                        } else if q.can_stage {
                            staging_days = super::types::DAYS_PER_MONTH_V2 as u32;
                        }
                    }
                } else if q.can_stage {
                    staging_days = super::types::DAYS_PER_MONTH_V2 as u32;
                }
                let days = build_days.saturating_add(staging_days);
                if days > remaining {
                    return None;
                }
                let score = mission_value_daily(
                    world,
                    polity,
                    &bp.specs,
                    price,
                    hops,
                    days.saturating_add(elapsed),
                    routes,
                );
                Some((price, score))
            });

        let strategic = matches!(t.spec.hull_class, HullClass::Cruiser | HullClass::Battleship);
        let is_home_corp = world
            .corps
            .get(quoting_corp_id)
            .is_some_and(|c| c.host_polity_id == polity.id);
        let host_corp_active = super::ai_sovereign_game::host_corp_for_polity(world, &polity.id)
            .is_some_and(|c| !c.receivership_active);
        // Give the buyer's own solvent home MegaCorp its full 72h matching window before awarding to a foreign bidder.
        if !is_home_corp && host_corp_active && world.clock.day <= t.matching_deadline_day {
            return;
        }
        let req_scale = t.spec.hull_class.yard_scale();
        let is_regional_competitor = npc.npc_id.starts_with("regional_yard:");
        let eff_alternative = if let Some(yid) = npc.npc_id.strip_prefix("regional_yard:") {
            let reg_prof = world
                .contracts
                .regional_shipyards
                .yards
                .get(yid)
                .map(|y| y.proficiency_bp_with_luts(world.luts(), req_scale) as i128)
                .unwrap_or(10_000);
            (alternative * reg_prof) / 10_000
        } else {
            alternative
        };
        let imp_prof = if is_regional_competitor && is_home_corp {
            super::regional_shipyards::imperial_corp_proficiency_bp(world, &polity.id, req_scale)
                as i128
        } else {
            10_000
        };
        let home_pref_cfg_bp = baked_cfg_i64(
            world.luts().rule_at("/daily_polity"),
            "home_corp_rfq_preference_bp",
            world.data().i64_at(
                "/economy/finance_contracts_supply/rfq_and_requisition/home_corp_rfq_preference_bp",
                1_200,
            ),
        )
        .max(0) as i128;
        let home_bonus = if reinf_hops.is_some() {
            0
        } else if is_regional_competitor {
            i128::from(super::regional_shipyards::polity_imperial_yard_preference_bp(
                world,
                &polity.id,
            ))
        } else {
            let tax_recapture = i128::from(world.charter.corp_tax_bp)
                / if strategic {
                    strategic_tax_div
                } else {
                    non_strategic_tax_div
                };
            home_pref_cfg_bp.max(tax_recapture)
        };
        let par_blocks_overpriced_corp =
            super::rebellion_regime::polity_regime(world, &polity.id)
                == super::rebellion_regime::RegimeKind::ParliamentaryRepublic
                && eff_alternative > 0
                && !super::ai_sovereign_game::has_unconsumed_parliament_mandate(
                    world,
                    &polity.id,
                    "shipyard_regulation",
                    None,
                    None,
                )
                && world
                    .governance
                    .regime_book
                    .polities
                    .get(&polity.id)
                    .is_some_and(|st| {
                        st.parliament.open_procurement_mandate
                            && offer.is_some_and(|(cp, _)| {
                                cp > npc.unit_price.mul_bp_floor(
                                    10_000
                                        + i64::from(st.parliament.imperial_yard_preference_cap_bp),
                                )
                            })
                    });
        // Every polity naturally favors its own domestic MegaCorp (`is_home_corp`), while foreign
        // met MegaCorps compete fairly on landed mission value without any player-ID bias!
        let corp_pref_mult = if is_home_corp {
            10_000 + home_bonus
        } else {
            10_000
        };
        let (price, to_corp) = match offer {
            Some((price, score))
                if !par_blocks_overpriced_corp
                    && score > 0
                    && ((score * imp_prof) / 10_000) * corp_pref_mult
                        >= eff_alternative * 10_000 =>
            {
                (price, true)
            }
            _ if eff_alternative > 0 => (npc.unit_price, false),
            _ => return,
        };
        if to_corp {
            for sid in ready_hulls {
                claimed_ready_ships.insert(sid);
            }
        }
        budget -= price.raw() as i128 * qty;
        defense_budget -= price.raw() as i128 * qty;
        cmds.push((
            seat.clone(),
            SeatCommand::AwardRfq {
                contract_id: t.id.clone(),
                to_corp,
            },
        ));
    };
    if let Some(ctx) = shared {
        if let Some(tenders) = ctx.polity_awardable_tenders.get(polity.id.as_str()) {
            for t in tenders {
                handle_polity_tender(t);
            }
        }
    } else {
        for t in world.contracts.tenders.values() {
            handle_polity_tender(t);
        }
    }

    // 2. Appoint governors to vacant operational planets.
    let gov_cov_months = dp_baked.gov_cov_months;
    if !world.governance.candidates.is_empty() {
        let fallback_cands: Vec<&crate::v2::types::GovCandidate>;
        let sorted_cands: &[&crate::v2::types::GovCandidate] = match shared {
            Some(ctx) => ctx.sorted_gov_cands.as_slice(),
            None => {
                let mut v: Vec<&crate::v2::types::GovCandidate> =
                    world.governance.candidates.iter().collect();
                v.sort_by(|a, b| b.ability_bp.cmp(&a.ability_bp).then_with(|| a.id.cmp(&b.id)));
                fallback_cands = v;
                fallback_cands.as_slice()
            }
        };
        let national_surplus = polity.last_monthly_tax_revenue - polity.last_monthly_expense;
        let mut cand_idx = 0usize;
        if let Some(ctx) = shared {
            if let Some(vacants) = ctx.vacant_planets_by_polity.get(polity.id.as_str()) {
                for &(pid, last_tax_remitted) in vacants {
                    if cand_idx >= sorted_cands.len() {
                        break;
                    }
                    let salary = sorted_cands[cand_idx].expected_salary;
                    let coverage = salary.raw() as i128 * gov_cov_months;
                    if last_tax_remitted >= salary
                        || (national_surplus >= salary && budget >= coverage)
                    {
                        budget -= coverage;
                        cmds.push((
                            seat.clone(),
                            SeatCommand::AppointGovernor {
                                planet_id: pid.to_string(),
                                candidate_id: sorted_cands[cand_idx].id.clone(),
                                local_retention_bp: None,
                            },
                        ));
                        cand_idx += 1;
                    }
                }
            }
        } else {
            for (pid, rec) in &world.governance.planets {
                if cand_idx >= sorted_cands.len() {
                    break;
                }
                if !matches!(rec.governance, PlanetGovernance::Vacancy { .. }) {
                    continue;
                }
                let owned = world.galaxy.planets.get(pid).is_some_and(|p| {
                    p.owner_polity.as_deref() == Some(polity.id.as_str())
                        && p.stage == ColonizationStage::Operational
                });
                let salary = sorted_cands[cand_idx].expected_salary;
                let coverage = salary.raw() as i128 * gov_cov_months;
                if owned
                    && (rec.last_tax_remitted >= salary
                        || (national_surplus >= salary && budget >= coverage))
                {
                    budget -= coverage;
                    cmds.push((
                        seat.clone(),
                        SeatCommand::AppointGovernor {
                            planet_id: pid.clone(),
                            candidate_id: sorted_cands[cand_idx].id.clone(),
                            local_retention_bp: None,
                        },
                    ));
                    cand_idx += 1;
                }
            }
        }
    }

    // 3. Assign naval reserve crew to undercrewed ships strictly from local system + capital reserves.
    let pre_undercrewed = shared
        .and_then(|ctx| ctx.tactical_ships.as_ref())
        .map(|tidx| {
            tidx.undercrewed_by_polity
                .get(polity.id.as_str())
                .map(Vec::as_slice)
                .unwrap_or(&[])
        });
    let skip_crewing = pre_undercrewed.is_some_and(|s| s.is_empty());
    if !skip_crewing {
        let mut avail_by_planet: BTreeMap<&str, i64> = polity
            .pop_pools
            .iter()
            .filter(|(_, p)| p.naval_reserve_persons > 0)
            .map(|(pid, p)| (pid.as_str(), p.naval_reserve_persons))
            .collect();
        if !avail_by_planet.is_empty() {
            let fallback_undercrewed: Vec<(u8, &crate::v2::types::ShipInstance)>;
            let undercrewed: &[(u8, &crate::v2::types::ShipInstance)] = match pre_undercrewed {
                Some(slice) => slice,
                None => {
                    let owner = OwnerId::Polity(polity.id.clone());
                    let mut v: Vec<(u8, &crate::v2::types::ShipInstance)> = world
                        .assets
                        .ships
                        .values()
                        .filter(|s| s.owner == owner && s.crew_assigned < s.specs.crew_nominal)
                        .map(|s| {
                            let prio = if is_warship(s.specs.hull_class)
                                && s.crew_assigned < s.specs.crew_min
                            {
                                0u8
                            } else if is_warship(s.specs.hull_class) {
                                1u8
                            } else {
                                2u8
                            };
                            (prio, s)
                        })
                        .collect();
                    v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
                    fallback_undercrewed = v;
                    fallback_undercrewed.as_slice()
                }
            };

            for &(_, ship) in undercrewed {
                if avail_by_planet.is_empty() {
                    break;
                }
                let ship_sys: Option<&str> = match &ship.location {
                    LocationId::System(sid) | LocationId::Depot(sid) => Some(sid.as_str()),
                    LocationId::InTransit { from, .. } => Some(from.as_str()),
                    LocationId::TradeGate => None,
                };
                let local_pid: Option<&str> = ship_sys.and_then(|sid| {
                    world.galaxy.systems.get(sid).and_then(|sys| {
                        sys.planet_ids.iter().find_map(|pid| {
                            world.galaxy.planets.get(pid).and_then(|p| {
                                (p.owner_polity.as_deref() == Some(polity.id.as_str())
                                    && p.stage == ColonizationStage::Operational)
                                    .then_some(pid.as_str())
                            })
                        })
                    })
                });
                // Mirror `assign_ship_crew` physical locality rule: skip ships in foreign/hostile/blockaded
                // systems with no local owned port, and skip ships currently under active boarding combat.
                if world.assets.active_boardings.contains_key(&ship.id)
                    || crate::v2::ship_pitch::is_ship_in_full_drydock_refit(world, &ship.id)
                {
                    continue;
                }
                if local_pid.is_none() {
                    let hostile_or_blocked = ship_sys.is_some_and(|sid| {
                        world.galaxy.systems.get(sid).is_some_and(|sys| {
                            sys.blockaded_days > 0
                                || sys
                                    .occupied_by
                                    .as_deref()
                                    .is_some_and(|occ| occ != polity.id.as_str())
                                || sys
                                    .orbital_control_by
                                    .as_deref()
                                    .is_some_and(|orb| orb != polity.id.as_str())
                                || sys
                                    .owner_polity
                                    .as_deref()
                                    .is_some_and(|own| own != polity.id.as_str())
                        })
                    });
                    if hostile_or_blocked {
                        continue;
                    }
                }

                let mut candidate_pids: Vec<&str> = Vec::with_capacity(2);
                if let Some(lp) = local_pid {
                    if avail_by_planet.contains_key(lp) {
                        candidate_pids.push(lp);
                    }
                }
                let cap_pid = polity.capital_planet_id.as_str();
                if !candidate_pids.contains(&cap_pid) && avail_by_planet.contains_key(cap_pid) {
                    candidate_pids.push(cap_pid);
                }
                let reachable_avail: i64 = candidate_pids
                    .iter()
                    .filter_map(|&pid| avail_by_planet.get(pid).copied())
                    .sum();
                if reachable_avail <= 0 {
                    continue;
                }
                let need = (ship.specs.crew_nominal - ship.crew_assigned) as i64;
                let add = need.min(reachable_avail);
                if add > 0 {
                    let mut rem = add;
                    for pid in candidate_pids {
                        if rem == 0 {
                            break;
                        }
                        if let Some(pool_avail) = avail_by_planet.get_mut(pid) {
                            let take = (*pool_avail).min(rem);
                            *pool_avail -= take;
                            rem -= take;
                            if *pool_avail <= 0 {
                                avail_by_planet.remove(pid);
                            }
                        }
                    }
                    cmds.push((
                        seat.clone(),
                        SeatCommand::AssignShipCrew {
                            ship_id: ship.id.clone(),
                            crew_count: ship.crew_assigned + (add as u32),
                        },
                    ));
                }
            }
        }
    }

    // 4. Dispatch idle fleets during war or rebellion using `/tactical_fleet/*` rules from `baked_ai.lua`.
    let near_guard_max_hops = dp_baked.near_guard_max_hops;
    let prov_guard_griev_bp = dp_baked.prov_guard_griev_bp;
    let crit_hp_pct = dp_baked.crit_hp_pct;
    let low_hp_pct = dp_baked.low_hp_pct;
    let low_fuel_bp = dp_baked.low_fuel_bp;
    let swarm_launch_fuel_bp = dp_baked.swarm_launch_fuel_bp;
    let normal_launch_fuel_bp = dp_baked.normal_launch_fuel_bp;

    let active_war_enemies: BTreeSet<String> = polity
        .diplomacy
        .iter()
        .filter_map(|(other, dip)| {
            if matches!(dip, DiplomaticState::War { .. }) {
                Some(other.clone())
            } else {
                None
            }
        })
        .collect();

    let mut rebel_systems: BTreeSet<String> = BTreeSet::new();
    for h in world.governance.houses.values() {
        if h.polity_id == polity.id && h.stance == HouseStance::Revolting {
            if let Some(pl) = world.galaxy.planets.get(&h.planet_id) {
                rebel_systems.insert(pl.system_id.clone());
            }
        }
    }

    let fallback_in_battle: BTreeSet<&str>;
    let in_battle_sys: &BTreeSet<&str> = match shared {
        Some(ctx) => &ctx.in_battle_sys,
        None => {
            fallback_in_battle = world.battles.iter().map(|b| b.system_id.as_str()).collect();
            &fallback_in_battle
        }
    };

    let system_has_operational_planet = |sid: &str| -> bool {
        world.galaxy.systems.get(sid).is_some_and(|s| {
            s.planet_ids.iter().any(|pid| {
                world
                    .galaxy
                    .planets
                    .get(pid)
                    .is_some_and(|pl| pl.stage == ColonizationStage::Operational)
            })
        })
    };
    let enemy_fleet_systems: BTreeSet<&str> = active_war_enemies
        .iter()
        .filter_map(|eid| world.polities.get(eid))
        .flat_map(|ep| ep.fleets.values())
        .filter(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
        .map(|f| f.system_id.as_str())
        .collect();

    let mut urgent_defend_targets: Vec<(u8, String)> = Vec::new();
    let mut border_reclaim_targets: Vec<(u8, String)> = Vec::new();
    for sys in world.galaxy.systems.values() {
        let is_own = sys.owner_polity.as_deref() == Some(polity.id.as_str());
        if rebel_systems.contains(&sys.id) {
            urgent_defend_targets.push((0, sys.id.clone()));
            continue;
        }
        if !is_own {
            continue;
        }
        let populated =
            sys.id == polity.capital_system_id || system_has_operational_planet(&sys.id);
        let enemy_present = enemy_fleet_systems.contains(sys.id.as_str())
            || in_battle_sys.contains(sys.id.as_str());
        // Naval fleets can only liberate orbital/starbase/Swarm control; when orbit & starbase are
        // already cleared and only a non-Swarm surface occupier remains, ground-warfare AI owns
        // the marine landing so battlefleets never shuttle endlessly between port and empty orbit!
        let orbit_occupied = sys
            .orbital_control_by
            .as_deref()
            .is_some_and(|c| c != polity.id.as_str())
            || sys.occupied_by.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
            || (sys.occupied_by.is_some() && sys.starbase_hp == 0);
        if populated && (orbit_occupied || enemy_present || sys.blockaded_days > 0) {
            urgent_defend_targets.push((0, sys.id.clone()));
        } else if enemy_present {
            urgent_defend_targets.push((1, sys.id.clone()));
        } else if orbit_occupied {
            border_reclaim_targets.push((2, sys.id.clone()));
        }
    }

    let swarm_invasion_active = world.governance.void_swarm.enabled
        && world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
    let fallback_swarm_fleets: BTreeSet<&str>;
    let swarm_fleet_systems: &BTreeSet<&str> = match shared {
        Some(ctx) => &ctx.swarm_fleet_systems,
        None => {
            fallback_swarm_fleets = if swarm_invasion_active {
                world
                    .polities
                    .get(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                    .map(|sw| {
                        sw.fleets
                            .values()
                            .filter(|f| {
                                !f.ship_ids.is_empty()
                                    && f.ship_ids.iter().any(|sid| {
                                        world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0)
                                    })
                            })
                            .map(|f| f.system_id.as_str())
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                BTreeSet::new()
            };
            &fallback_swarm_fleets
        }
    };

    let mut offense_targets: Vec<(u8, String)> = Vec::new();
    if urgent_defend_targets.is_empty() && (!active_war_enemies.is_empty() || swarm_invasion_active)
    {
        let mut offense_tier_by_sys: BTreeMap<String, u8> = BTreeMap::new();
        for sys in world.galaxy.systems.values() {
            if let Some(ref own) = sys.owner_polity {
                if active_war_enemies.contains(own)
                    && !crate::v2::wild_factions::is_non_civilized_polity(own)
                    && sys.occupied_by.as_deref() != Some(polity.id.as_str())
                {
                    let is_cap = world
                        .polities
                        .get(own)
                        .is_some_and(|ep| ep.capital_system_id == sys.id);
                    let populated = is_cap || system_has_operational_planet(&sys.id);
                    let tier = if populated { 0 } else { 2 };
                    offense_tier_by_sys
                        .entry(sys.id.clone())
                        .and_modify(|t| *t = (*t).min(tier))
                        .or_insert(tier);
                }
            }

            if swarm_invasion_active && sys.owner_polity.as_deref() != Some(polity.id.as_str()) {
                let is_swarm_occupied_other = sys.occupied_by.as_deref()
                    == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
                let is_active_hive = world.governance.void_swarm.hive_system_ids.contains(&sys.id);
                let is_swarm_held_or_fleet = sys.owner_polity.as_deref()
                    == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                    || swarm_fleet_systems.contains(sys.id.as_str());
                if is_swarm_occupied_other || is_active_hive || is_swarm_held_or_fleet {
                    let human_cap = sys.owner_polity.as_deref().is_some_and(|op| {
                        !crate::v2::wild_factions::is_non_civilized_polity(op)
                            && world
                                .polities
                                .get(op)
                                .is_some_and(|ep| ep.capital_system_id == sys.id)
                    });
                    let populated = human_cap || system_has_operational_planet(&sys.id);
                    let tier = if is_swarm_occupied_other && populated {
                        0
                    } else if is_active_hive {
                        1
                    } else {
                        2
                    };
                    offense_tier_by_sys
                        .entry(sys.id.clone())
                        .and_modify(|t| *t = (*t).min(tier))
                        .or_insert(tier);
                }
            }
        }
        for (sid, tier) in offense_tier_by_sys {
            offense_targets.push((tier, sid));
        }
    }
    let urgent_target_set: BTreeSet<String> =
        urgent_defend_targets.iter().map(|(_, s)| s.clone()).collect();
    let offense_target_set: BTreeSet<String> =
        offense_targets.iter().map(|(_, s)| s.clone()).collect();

    let is_friendly_port = |sid: &str| -> bool {
        world.galaxy.systems.get(sid).is_some_and(|s| s.blockaded_days == 0)
            && crate::v2::military::is_friendly_refuel_port(world, &polity.id, sid)
    };

    let operational_royal_fleets = polity
        .fleets
        .values()
        .filter(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
        .count();
    let sole_enemy_is_swarm = swarm_invasion_active
        && active_war_enemies
            .iter()
            .all(|eid| crate::v2::wild_factions::is_non_civilized_polity(eid));

    let near_threat_guard_sys: Option<String> = if urgent_defend_targets.is_empty()
        && !enemy_fleet_systems.is_empty()
        && !(sole_enemy_is_swarm && operational_royal_fleets <= 1)
    {
        world
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.owner_polity.as_deref() == Some(polity.id.as_str()) && s.occupied_by.is_none()
            })
            .filter_map(|s| {
                let min_ehops = enemy_fleet_systems
                    .iter()
                    .filter_map(|&es| routes.hops(&s.id, es))
                    .min()?;
                if min_ehops <= near_guard_max_hops {
                    let pop_prio = if s.id == polity.capital_system_id
                        || system_has_operational_planet(&s.id)
                    {
                        0u8
                    } else {
                        1u8
                    };
                    Some((min_ehops, pop_prio, s.id.clone()))
                } else {
                    None
                }
            })
            .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)))
            .map(|(_, _, sid)| sid)
    } else {
        None
    };

    let war_targets: Vec<(u8, String)> = if !urgent_defend_targets.is_empty() {
        urgent_defend_targets
    } else if !offense_targets.is_empty() {
        let mut combined = offense_targets;
        for (_, sid) in border_reclaim_targets {
            combined.push((1, sid));
        }
        combined
    } else {
        border_reclaim_targets
    };

    let mut guard_assigned = near_threat_guard_sys.as_ref().is_some_and(|gs| {
        polity.fleets.values().any(|f| {
            f.owner_house.is_none()
                && !f.ship_ids.is_empty()
                && ((f.route.is_empty() && &f.system_id == gs) || f.route.last() == Some(gs))
        })
    });

    // Emergent Strike-Force Consolidation: AI concentrates offensive operations into 1..=3 elite
    // Expeditionary Strike Armadas rather than spamming scattered 1-ship harassment splinters!
    let max_strike_fleets = world
        .data()
        .i64_at("/combat/vanguard_wargear/tier_physics/max_expeditionary_fleets", 3)
        .clamp(1, 5) as usize;
    let mut ranked_sov_fleets: Vec<(i128, String, String)> = polity
        .fleets
        .values()
        .filter(|f| {
            f.owner_house.is_none()
                && !f.ship_ids.is_empty()
                && !f.name.ends_with("·总督辖区防卫舰队")
                && f.ship_ids.iter().any(|sid| {
                    world
                        .assets
                        .ships
                        .get(sid)
                        .is_some_and(|s| is_warship(s.specs.hull_class))
                })
        })
        .map(|f| {
            let pwr: i128 = f
                .ship_ids
                .iter()
                .filter_map(|sid| world.assets.ships.get(sid))
                .map(|s| i128::from(s.specs.firepower_milli.max(1)))
                .sum();
            (pwr, f.id.clone(), f.system_id.clone())
        })
        .collect();
    ranked_sov_fleets.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let strike_armada_ids: BTreeSet<String> = ranked_sov_fleets
        .iter()
        .take(max_strike_fleets)
        .map(|(_, fid, _)| fid.clone())
        .collect();
    let primary_rally_sys: Option<String> = ranked_sov_fleets.first().map(|(_, _, sys)| sys.clone());

    for fleet in polity.fleets.values() {
        if fleet.owner_house.is_some()
            || fleet.ship_ids.is_empty()
            || in_battle_sys.contains(fleet.system_id.as_str())
            || crate::v2::ground_warfare::fleet_is_locked_to_invasion_task(
                world,
                &polity.id,
                &fleet.id,
            )
        {
            continue;
        }
        // Small detached 4th+ sovereign splinter fleets rally to the #1 Armada to merge instead of whack-a-mole raiding!
        if !swarm_invasion_active
            && !fleet.name.ends_with("·总督辖区防卫舰队")
            && !strike_armada_ids.is_empty()
            && !strike_armada_ids.contains(&fleet.id)
        {
            if let Some(ref rally_sys) = primary_rally_sys {
                if fleet.route.is_empty()
                    && fleet.travel_days_left == 0
                    && &fleet.system_id != rally_sys
                    && is_friendly_port(rally_sys)
                {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::MoveFleet {
                            fleet_id: fleet.id.clone(),
                            destination: rally_sys.clone(),
                        },
                    ));
                }
            }
            continue;
        }
        if !swarm_invasion_active && fleet.name.ends_with("·总督辖区防卫舰队") {
            let high_local_grievance =
                world.galaxy.systems.get(&fleet.system_id).is_some_and(|s| {
                    s.owner_polity.as_deref() == Some(polity.id.as_str())
                        && s.planet_ids.iter().any(|pid| {
                            i64::from(
                                world
                                    .governance
                                    .regime_book
                                    .planet_grievance_bp
                                    .get(pid)
                                    .copied()
                                    .unwrap_or(0),
                            ) >= prov_guard_griev_bp
                        })
                });
            if high_local_grievance {
                continue;
            }
        }

        let mut ready_ship_count = 0usize;
        let mut limpable_undercrewed_count = 0usize;
        let mut any_zero_fuel = false;
        let mut low_fuel_or_hp = false;
        let mut critical_hp = false;
        let mut min_rem_dv = i64::MAX;
        let mut min_max_dv = i64::MAX;
        let mut min_fuel_bp = 10_000u32;
        for sid in &fleet.ship_ids {
            let Some(ship) = world.assets.ships.get(sid) else {
                continue;
            };
            if is_warship(ship.specs.hull_class) && ship.crew_assigned < ship.specs.crew_min {
                if (ship.crew_assigned > 0 || ship.specs.automation_bp >= 1_000)
                    && !crate::v2::regional_combat::is_ship_immobilized_fast(world, sid)
                {
                    limpable_undercrewed_count += 1;
                }
                continue;
            }
            ready_ship_count += 1;
            min_rem_dv = min_rem_dv.min(ship.remaining_dv_milli.max(0));
            min_max_dv = min_max_dv.min(ship.specs.delta_v_milli.max(0));
            min_fuel_bp = min_fuel_bp.min(ship.fuel_ratio_bp);
            if ship.hp_milli * 100 < ship.specs.max_hp_milli.max(1) * crit_hp_pct {
                critical_hp = true;
            }
            if ship.fuel_ratio_bp == 0 {
                any_zero_fuel = true;
                low_fuel_or_hp = true;
            } else if ship.fuel_ratio_bp < low_fuel_bp
                || ship.hp_milli * 100 < ship.specs.max_hp_milli * low_hp_pct
            {
                low_fuel_or_hp = true;
            }
        }
        if ready_ship_count == 0 {
            if limpable_undercrewed_count > 0 && !is_friendly_port(&fleet.system_id) {
                let already_heading_home = fleet
                    .route
                    .last()
                    .is_some_and(|dest| is_friendly_port(dest));
                if !already_heading_home {
                    let recall_dest = world
                        .galaxy
                        .systems
                        .values()
                        .filter(|s| is_friendly_port(&s.id))
                        .filter_map(|s| {
                            routes.hops(&fleet.system_id, &s.id).map(|h| (h + 1, s.id.clone()))
                        })
                        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
                        .map(|(_, id)| id)
                        .unwrap_or_else(|| polity.capital_system_id.clone());
                    if recall_dest != fleet.system_id
                        && is_friendly_port(&recall_dest)
                        && fleet.route.last() != Some(&recall_dest)
                    {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::MoveFleet {
                                fleet_id: fleet.id.clone(),
                                destination: recall_dest,
                            },
                        ));
                    }
                }
            }
            continue;
        }
        if min_rem_dv == i64::MAX {
            min_rem_dv = 0;
            min_max_dv = 0;
        }

        let hop_dv = super::military::HOP_DELTA_V_COST_MILLI.max(1);

        if !fleet.route.is_empty() {
            let cur_dest = fleet.route.last().map(String::as_str).unwrap_or("");
            let heading_to_offense_or_hive = offense_target_set.contains(cur_dest)
                || (swarm_invasion_active
                    && (world.governance.void_swarm.hive_system_ids.contains(cur_dest)
                        || swarm_fleet_systems.contains(cur_dest)));
            let can_finish_offense_push = heading_to_offense_or_hive
                && !any_zero_fuel
                && !critical_hp
                && min_rem_dv >= ((fleet.route.len() as i64) + 1) * hop_dv;
            let need_abort_fuel =
                low_fuel_or_hp && !is_friendly_port(cur_dest) && !can_finish_offense_push;
            let need_urgent_recall =
                !urgent_target_set.is_empty() && !urgent_target_set.contains(cur_dest);
            if !need_abort_fuel && !need_urgent_recall {
                continue;
            }
        }

        if fleet.route.is_empty()
            && !any_zero_fuel
            && !critical_hp
            && swarm_invasion_active
            && (world
                .governance
                .void_swarm
                .hive_system_ids
                .contains(&fleet.system_id)
                || world.galaxy.systems.get(&fleet.system_id).is_some_and(|s| {
                    s.occupied_by.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                }))
        {
            continue;
        }

        if low_fuel_or_hp && !is_friendly_port(&fleet.system_id) {
            let recall_dest = world
                .galaxy
                .systems
                .values()
                .filter(|s| is_friendly_port(&s.id))
                .filter_map(|s| routes.hops(&fleet.system_id, &s.id).map(|h| (h + 1, s.id.clone())))
                .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
                .map(|(_, id)| id)
                .unwrap_or_else(|| polity.capital_system_id.clone());
            if recall_dest != fleet.system_id && fleet.route.last() != Some(&recall_dest) {
                cmds.push((
                    seat.clone(),
                    SeatCommand::MoveFleet {
                        fleet_id: fleet.id.clone(),
                        destination: recall_dest,
                    },
                ));
            }
            continue;
        }
        if any_zero_fuel || low_fuel_or_hp {
            continue;
        }

        if !guard_assigned {
            if let Some(ref guard_sys) = near_threat_guard_sys {
                guard_assigned = true;
                if &fleet.system_id != guard_sys && fleet.route.last() != Some(guard_sys) {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::MoveFleet {
                            fleet_id: fleet.id.clone(),
                            destination: guard_sys.clone(),
                        },
                    ));
                }
                continue;
            }
        }

        if !war_targets.is_empty() {
            let mut best_direct: Option<(u8, usize, String)> = None;
            let mut best_staging: Option<(u8, usize, String)> = None;

            for (tier, t) in &war_targets {
                if t == &fleet.system_id {
                    continue;
                }
                let Some(path) = routes.path(&fleet.system_id, t) else {
                    continue;
                };
                let total_hops = path.len().saturating_sub(1);
                if !offense_target_set.contains(t) {
                    let one_way_dv = (total_hops as i64) * hop_dv;
                    if min_rem_dv >= one_way_dv {
                        let cand = (*tier, path.len(), t.clone());
                        if best_direct.as_ref().is_none_or(|b| cand < *b) {
                            best_direct = Some(cand);
                        }
                    } else if let Some(fi) = (1..path.len())
                        .rev()
                        .find(|&i| is_friendly_port(path[i]) && (i as i64) * hop_dv <= min_rem_dv)
                    {
                        let cand = (*tier, path.len(), path[fi].to_string());
                        if best_staging.as_ref().is_none_or(|b| cand < *b) {
                            best_staging = Some(cand);
                        }
                    }
                    continue;
                }

                let last_friendly_idx = (0..path.len()).rev().find(|&i| is_friendly_port(path[i]));
                let beyond_friendly_hops = match last_friendly_idx {
                    Some(fi) => total_hops.saturating_sub(fi),
                    None => {
                        let ret_hops = world
                            .galaxy
                            .systems
                            .values()
                            .filter(|s| is_friendly_port(&s.id))
                            .filter_map(|s| routes.hops(t, &s.id))
                            .min()
                            .unwrap_or(total_hops);
                        total_hops.saturating_add(ret_hops) / 2 + 1
                    }
                };
                let round_trip_from_port_dv = if swarm_invasion_active {
                    ((beyond_friendly_hops as i64) + 1).max(2) * hop_dv
                } else {
                    (2 * (beyond_friendly_hops as i64)).max(2) * hop_dv
                };
                let min_launch_fuel_bp = if swarm_invasion_active {
                    swarm_launch_fuel_bp
                } else {
                    normal_launch_fuel_bp
                };
                if round_trip_from_port_dv <= min_max_dv {
                    let needed_now_dv = if swarm_invasion_active {
                        ((total_hops as i64) + 1) * hop_dv
                    } else {
                        ((total_hops + beyond_friendly_hops) as i64) * hop_dv
                    };
                    if min_rem_dv >= needed_now_dv && min_fuel_bp >= min_launch_fuel_bp {
                        let cand = (*tier, path.len(), t.clone());
                        if best_direct.as_ref().is_none_or(|b| cand < *b) {
                            best_direct = Some(cand);
                        }
                    } else if let Some(fi) = last_friendly_idx {
                        if let Some(stage_i) = (1..=fi).rev().find(|&i| {
                            is_friendly_port(path[i]) && (i as i64) * hop_dv <= min_rem_dv
                        }) {
                            let cand = (*tier, path.len(), path[stage_i].to_string());
                            if best_staging.as_ref().is_none_or(|b| cand < *b) {
                                best_staging = Some(cand);
                            }
                        }
                    }
                } else if let Some(fi) = last_friendly_idx {
                    if let Some(stage_i) = (1..=fi).rev().find(|&i| {
                        is_friendly_port(path[i]) && (i as i64) * hop_dv <= min_rem_dv
                    }) {
                        let cand = (*tier + 2, path.len(), path[stage_i].to_string());
                        if best_staging.as_ref().is_none_or(|b| cand < *b) {
                            best_staging = Some(cand);
                        }
                    }
                }
            }

            if let Some((_, _, dest)) = best_direct.or(best_staging) {
                if dest != fleet.system_id && fleet.route.last() != Some(&dest) {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::MoveFleet {
                            fleet_id: fleet.id.clone(),
                            destination: dest,
                        },
                    ));
                }
            }
        }
    }

    // Zero-Lua daily sovereign reactions (`baked_ai.lua`, `DailyLuaCalls == 0`)
    let mut daily_whip_budget = Milli(budget.clamp(0, i64::MAX as i128) as i64);
    cmds.extend(
        super::ai_sovereign_game::plan_parliament_prime_minister_whip_daily(
            world,
            polity,
            &mut daily_whip_budget,
        ),
    );
    if geo_eval.swarm_active {
        let already_routed_fleets: BTreeSet<String> = cmds
            .iter()
            .filter_map(|(_, c)| match c {
                SeatCommand::MoveFleet { fleet_id, .. } => Some(fleet_id.clone()),
                _ => None,
            })
            .collect();
        cmds.extend(
            super::ai_sovereign_game::plan_crisis_expeditionary_fleet_routing_daily(
                world,
                polity,
                geo_eval,
                sov_routes,
            )
            .into_iter()
            .filter(|(_, c)| match c {
                SeatCommand::MoveFleet { fleet_id, .. } => !already_routed_fleets.contains(fleet_id),
                _ => true,
            }),
        );
    }
    cmds.extend(
        super::ai_sovereign_game::plan_tactical_fleet_aim_and_boarding_commands_indexed(
            world,
            polity,
            geo_eval,
            sov_routes,
            false,
            shared.and_then(|ctx| ctx.tactical_ships.as_ref()),
        ),
    );
    let polity_pitches = shared.map(|ctx| {
        ctx.polity_active_pitches
            .get(polity.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    });
    cmds.extend(
        super::ai_sovereign_game::plan_admiralty_counter_threat_pitches_daily_with_context(
            world,
            polity,
            geo_eval,
            precomputed_sla,
            polity_pitches,
        ),
    );

    cmds
}

const PAR_MONTHLY_AI_THRESHOLD: usize = 2;
const PAR_DAILY_AI_THRESHOLD: usize = 2;

/// Pure-Rust daily tactical reactor (`DailyLuaCalls == 0`!).
pub fn react_daily(world: &WorldV2) -> Vec<(Seat, SeatCommand)> {
    react_daily_plan(world, false).0
}

/// Fused daily tactical AI + daily ground invasion AI (`DailyLuaCalls == 0`!).
/// Executes polities, corps, boarding relief, and read-only ground invasion planning concurrently
/// inside ONE single zero-`swtch_pri` `daily_pool::daily_par_map` wave, then commits ground-invasion
/// task/stance updates deterministically on the main thread in exact canonical order.
pub fn react_daily_with_ground(world: &mut WorldV2) -> Vec<(Seat, SeatCommand)> {
    let (mut out, ground_plan) = react_daily_plan(world, true);
    if let Some(plan) = ground_plan {
        out.extend(super::ground_warfare::commit_ai_daily_ground_invasion_plan(
            world, plan,
        ));
    }
    out
}

fn react_daily_plan(
    world: &WorldV2,
    include_ground: bool,
) -> (
    Vec<(Seat, SeatCommand)>,
    Option<super::ground_warfare::DailyGroundInvasionPlan>,
) {
    let weights = V2AiWeights::from_data(&world.data().ai_weights);
    let ai_corps: Vec<&CorpState> = world
        .corps
        .values()
        .filter(|c| matches!(c.controller, ControllerKind::Ai { .. }))
        .collect();
    let ai_polities: Vec<&PolityState> = world
        .polities
        .values()
        .filter(|p| {
            !p.defeated
                && !super::ai_sovereign_game::is_crisis_polity(world, &p.id)
                && !crate::v2::wild_factions::is_wild_faction_polity(&p.id)
                && matches!(p.controller, ControllerKind::Ai { .. })
        })
        .collect();

    // Sort polities and corps heaviest-first (LPT) so dynamic 1-item `daily_pool::daily_par_map`
    // grabs the heaviest empires immediately with zero static chunk clumping or tail stragglers.
    let mut polities_by_weight = ai_polities;
    polities_by_weight.sort_by(|a, b| {
        let wa = a.fleets.len() + a.pop_pools.len();
        let wb = b.fleets.len() + b.pop_pools.len();
        wb.cmp(&wa).then_with(|| a.id.cmp(&b.id))
    });
    let mut corps_by_weight = ai_corps;
    corps_by_weight.sort_by(|a, b| {
        let wa = a.shipyard_jobs.len() + a.blueprints.len();
        let wb = b.shipyard_jobs.len() + b.blueprints.len();
        wb.cmp(&wa).then_with(|| a.id.cmp(&b.id))
    });

    let has_ground_candidates =
        include_ground && super::ground_warfare::has_any_daily_ground_invasion_candidates(world);
    let has_active_boardings = !world.assets.active_boardings.is_empty();
    let total_work_units = polities_by_weight.len()
        + corps_by_weight.len()
        + usize::from(has_ground_candidates)
        + usize::from(has_active_boardings);
    if total_work_units == 0 {
        return (Vec::new(), None);
    }

    enum DailyAiUnit<'a> {
        Polity(&'a PolityState),
        Corp(&'a CorpState),
    }
    enum DailyAiOut {
        Polity(String, Vec<(Seat, SeatCommand)>),
        Corp(String, Vec<(Seat, SeatCommand)>),
    }

    let daily_tok = crate::v2::policy_host::DailyPhaseToken::capture();

    // Stage 1: Build shared daily read-only indexes ONCE (tenders, active pitches, routes,
    // fused single-pass geopolitical + tactical ship index, SLA upkeeps, battle & swarm sets).
    let zombie_grace_days = baked_cfg_i64(
        world.luts().rule_at("/daily_polity"),
        "zombie_tender_grace_days",
        14,
    )
    .max(1) as u64;
    let mut corp_quotable_tenders: Vec<&crate::v2::types::RfqTender> = Vec::new();
    let mut polity_awardable_tenders: BTreeMap<&str, Vec<&crate::v2::types::RfqTender>> =
        BTreeMap::new();
    let need_corps = !corps_by_weight.is_empty();
    let need_polities = !polities_by_weight.is_empty();
    if need_corps || need_polities {
        let today = world.clock.day;
        let max_award_grace = zombie_grace_days;
        for t in world.contracts.tenders.values() {
            match t.status {
                RfqStatus::Open => {
                    if need_corps
                        && t.spec.deadline_day > today
                        && today <= t.matching_deadline_day.saturating_add(max_award_grace)
                    {
                        corp_quotable_tenders.push(t);
                    }
                    if need_polities
                        && t.spec.deadline_day > today
                        && today > t.matching_deadline_day
                        && today <= t.matching_deadline_day.saturating_add(max_award_grace)
                    {
                        polity_awardable_tenders
                            .entry(t.buyer_polity.as_str())
                            .or_default()
                            .push(t);
                    }
                }
                RfqStatus::CorpQuoted => {
                    if need_corps
                        && t.spec.deadline_day > today
                        && today <= t.matching_deadline_day.saturating_add(max_award_grace)
                        && (today <= t.created_day.saturating_add(2)
                            || (today.saturating_sub(t.created_day)) % 5 == 0)
                    {
                        corp_quotable_tenders.push(t);
                    }
                    if need_polities
                        && t.spec.deadline_day > today
                        && today <= t.matching_deadline_day.saturating_add(max_award_grace)
                    {
                        polity_awardable_tenders
                            .entry(t.buyer_polity.as_str())
                            .or_default()
                            .push(t);
                    }
                }
                _ => {}
            }
        }
    }

    let mut corp_active_pitches: BTreeMap<&str, Vec<&crate::v2::ship_pitch::BlueprintPitchProposal>> =
        BTreeMap::new();
    let mut polity_active_pitches: BTreeMap<&str, Vec<&crate::v2::ship_pitch::BlueprintPitchProposal>> =
        BTreeMap::new();
    if (need_corps || need_polities) && !world.contracts.pitch_book.proposals.is_empty() {
        for prop in world.contracts.pitch_book.proposals.values() {
            match &prop.stage {
                crate::v2::ship_pitch::PitchStage::RectificationOffered { .. } => {
                    if need_corps {
                        corp_active_pitches
                            .entry(prop.corp_id.as_str())
                            .or_default()
                            .push(prop);
                    }
                    if need_polities {
                        polity_active_pitches
                            .entry(prop.target_polity_id.as_str())
                            .or_default()
                            .push(prop);
                    }
                }
                crate::v2::ship_pitch::PitchStage::SeaTrialCompleted { .. } => {
                    if need_corps {
                        corp_active_pitches
                            .entry(prop.corp_id.as_str())
                            .or_default()
                            .push(prop);
                    }
                    if need_polities {
                        polity_active_pitches
                            .entry(prop.target_polity_id.as_str())
                            .or_default()
                            .push(prop);
                    }
                }
                crate::v2::ship_pitch::PitchStage::RedlineFailed { .. } => {
                    if need_corps && !prop.merchant_converted {
                        corp_active_pitches
                            .entry(prop.corp_id.as_str())
                            .or_default()
                            .push(prop);
                    }
                }
                _ => {}
            }
        }
    }

    // Stage 1: Overlap independent read-only daily precomputes concurrently via `daily_pool`:
    //   - `GeoAndTactical`: `StaticGalaxyRoutes` + fused geopolitical & tactical ship index
    //   - `SlaAndReserves`: daily SLA upkeeps & reserves across all polities
    //   - `GroundInvasions`: daily ground invasion planner (heavy monolith; overlaps 100% with GeoAndTactical!)
    //   - `BoardingRelief`: daily boarding relief moves
    // Eliminates BOTH the Stage-1 serial SLA bottleneck AND the Stage-2 GroundInvasions tail straggler
    // while keeping 100% bit-exact output across 1T..NT!
    enum DailyStage1Task {
        GeoAndTactical { need_warship_sys: bool },
        SlaAndReserves,
        GroundInvasions,
        BoardingRelief,
    }
    enum DailyStage1Out<'a> {
        GeoAndTactical(
            StaticGalaxyRoutes,
            super::ai_sovereign_game::GeopoliticalSystemEvaluation,
            super::ai_sovereign_game::DailyTacticalShipIndex<'a>,
        ),
        SlaAndReserves(BTreeMap<PolityId, Milli>, BTreeMap<PolityId, Milli>),
        GroundInvasions(super::ground_warfare::DailyGroundInvasionPlan),
        BoardingRelief(Vec<(Seat, SeatCommand)>),
    }

    let mut stage1_tasks: Vec<DailyStage1Task> = Vec::with_capacity(4);
    if need_polities {
        let need_warship_sys = polities_by_weight.iter().any(|p| {
            p.diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }))
        }) || (world.governance.void_swarm.enabled
            && !matches!(
                world.governance.void_swarm.stage,
                crate::v2::void_swarm::VoidSwarmStage::Dormant
                    | crate::v2::void_swarm::VoidSwarmStage::Purged
            ))
            || world.polities.iter().any(|(pid, p)| {
                !p.defeated && super::ai_sovereign_game::is_crisis_polity(world, pid)
            });
        stage1_tasks.push(DailyStage1Task::GeoAndTactical { need_warship_sys });
    }
    if has_ground_candidates {
        stage1_tasks.push(DailyStage1Task::GroundInvasions);
    }
    if need_polities {
        stage1_tasks.push(DailyStage1Task::SlaAndReserves);
    }
    if has_active_boardings {
        stage1_tasks.push(DailyStage1Task::BoardingRelief);
    }

    let eval_stage1 = |task: &DailyStage1Task| -> DailyStage1Out<'_> {
        match *task {
            DailyStage1Task::GeoAndTactical { need_warship_sys } => {
                let r = StaticGalaxyRoutes::build(world);
                let (g, tidx) =
                    super::ai_sovereign_game::evaluate_geopolitical_and_tactical_daily_baked(
                        world,
                        &r.0,
                        need_warship_sys,
                    );
                DailyStage1Out::GeoAndTactical(r, g, tidx)
            }
            DailyStage1Task::SlaAndReserves => {
                let (s, res) =
                    super::public_finance::compute_all_polity_daily_sla_and_reserves(world);
                DailyStage1Out::SlaAndReserves(s, res)
            }
            DailyStage1Task::GroundInvasions => DailyStage1Out::GroundInvasions(
                super::ground_warfare::plan_ai_daily_ground_invasions(world),
            ),
            DailyStage1Task::BoardingRelief => DailyStage1Out::BoardingRelief(
                super::boarding_combat::plan_daily_boarding_relief_fleet_moves(world),
            ),
        }
    };

    let stage1_outs: Vec<DailyStage1Out<'_>> =
        if stage1_tasks.len() >= 2 && crate::v2::daily_pool::current_num_threads() >= 2 {
            daily_tok.suspend_during(|| {
                crate::v2::daily_pool::daily_par_map(&stage1_tasks, |t| {
                    daily_tok.run(|| eval_stage1(t))
                })
            })
        } else {
            stage1_tasks.iter().map(eval_stage1).collect()
        };

    let mut routes_geo_opt: Option<(
        StaticGalaxyRoutes,
        super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    )> = None;
    let mut sla_map: BTreeMap<PolityId, Milli> = BTreeMap::new();
    let mut polity_reserves: BTreeMap<PolityId, Milli> = BTreeMap::new();
    let mut tactical_ships: Option<super::ai_sovereign_game::DailyTacticalShipIndex<'_>> = None;
    let mut boarding_relief_cmds: Vec<(Seat, SeatCommand)> = Vec::new();
    let mut ground_plan: Option<super::ground_warfare::DailyGroundInvasionPlan> = None;

    for out_item in stage1_outs {
        match out_item {
            DailyStage1Out::GeoAndTactical(r, g, tidx) => {
                routes_geo_opt = Some((r, g));
                tactical_ships = Some(tidx);
            }
            DailyStage1Out::SlaAndReserves(s, res) => {
                sla_map = s;
                polity_reserves = res;
            }
            DailyStage1Out::GroundInvasions(plan) => {
                ground_plan = Some(plan);
            }
            DailyStage1Out::BoardingRelief(cmds) => {
                boarding_relief_cmds = cmds;
            }
        }
    }

    let sorted_gov_cands: Vec<&crate::v2::types::GovCandidate> =
        if need_polities && !world.governance.candidates.is_empty() {
            let mut v: Vec<&crate::v2::types::GovCandidate> =
                world.governance.candidates.iter().collect();
            v.sort_by(|a, b| b.ability_bp.cmp(&a.ability_bp).then_with(|| a.id.cmp(&b.id)));
            v
        } else {
            Vec::new()
        };
    let mut vacant_planets_by_polity: BTreeMap<&str, Vec<(&str, Milli)>> = BTreeMap::new();
    if need_polities && !sorted_gov_cands.is_empty() {
        for (pid, rec) in &world.governance.planets {
            if !matches!(rec.governance, PlanetGovernance::Vacancy { .. }) {
                continue;
            }
            if let Some(pl) = world.galaxy.planets.get(pid) {
                if pl.stage == ColonizationStage::Operational {
                    if let Some(own) = pl.owner_polity.as_deref() {
                        vacant_planets_by_polity
                            .entry(own)
                            .or_default()
                            .push((pid.as_str(), rec.last_tax_remitted));
                    }
                }
            }
        }
    }
    let in_battle_sys: BTreeSet<&str> = if need_polities {
        world.battles.iter().map(|b| b.system_id.as_str()).collect()
    } else {
        BTreeSet::new()
    };
    let swarm_fleet_systems: BTreeSet<&str> = if need_polities
        && world.governance.void_swarm.enabled
        && world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
    {
        world
            .polities
            .get(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
            .map(|sw| {
                sw.fleets
                    .values()
                    .filter(|f| {
                        !f.ship_ids.is_empty()
                            && f.ship_ids.iter().any(|sid| {
                                world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0)
                            })
                    })
                    .map(|f| f.system_id.as_str())
                    .collect()
            })
            .unwrap_or_default()
    } else {
        BTreeSet::new()
    };

    let mut polity_open_partners: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    if need_corps && !corp_quotable_tenders.is_empty() {
        for c in &corps_by_weight {
            polity_open_partners
                .entry(c.host_polity_id.as_str())
                .or_insert_with(|| {
                    super::vic3_economy::open_market_partners(world, &c.host_polity_id)
                        .into_iter()
                        .collect()
                });
        }
    }

    let shared = DailyAiSharedContext {
        corp_quotable_tenders,
        polity_awardable_tenders,
        polity_open_partners,
        corp_active_pitches,
        polity_active_pitches,
        sorted_gov_cands,
        vacant_planets_by_polity,
        polity_reserves,
        in_battle_sys,
        swarm_fleet_systems,
        tactical_ships,
    };

    // Stage 2: Single flat LPT work list dispatched via zero-`swtch_pri` `daily_pool::daily_par_map`
    // (heaviest polities first, then corps; GroundInvasions & BoardingRelief already completed in Stage 1!).
    let mut units: Vec<DailyAiUnit<'_>> =
        Vec::with_capacity(polities_by_weight.len() + corps_by_weight.len());
    for &p in &polities_by_weight {
        units.push(DailyAiUnit::Polity(p));
    }
    for &c in &corps_by_weight {
        units.push(DailyAiUnit::Corp(c));
    }

    let eval_unit = |unit: &DailyAiUnit<'_>| -> DailyAiOut {
        match *unit {
            DailyAiUnit::Polity(p) => {
                let (routes, geo_eval) = routes_geo_opt
                    .as_ref()
                    .expect("routes/geo built when polities_by_weight is non-empty");
                let sla = sla_map.get(&p.id).copied().unwrap_or(Milli::ZERO);
                DailyAiOut::Polity(
                    p.id.clone(),
                    react_polity_daily_with_routes(
                        world,
                        p,
                        routes,
                        &routes.0,
                        geo_eval,
                        Some(sla),
                        Some(&shared),
                    ),
                )
            }
            DailyAiUnit::Corp(c) => {
                DailyAiOut::Corp(c.id.clone(), react_corp_daily(world, c, &weights, Some(&shared)))
            }
        }
    };

    let outs: Vec<DailyAiOut> = if units.len() >= PAR_DAILY_AI_THRESHOLD {
        daily_tok.suspend_during(|| {
            crate::v2::daily_pool::daily_par_map(&units, |u| daily_tok.run(|| eval_unit(u)))
        })
    } else {
        units.iter().map(eval_unit).collect()
    };

    let mut polity_buckets: Vec<(String, Vec<(Seat, SeatCommand)>)> =
        Vec::with_capacity(polities_by_weight.len());
    let mut corp_buckets: Vec<(String, Vec<(Seat, SeatCommand)>)> =
        Vec::with_capacity(corps_by_weight.len());
    for item in outs {
        match item {
            DailyAiOut::Polity(id, cmds) => polity_buckets.push((id, cmds)),
            DailyAiOut::Corp(id, cmds) => corp_buckets.push((id, cmds)),
        }
    }

    corp_buckets.sort_by(|a, b| a.0.cmp(&b.0));
    polity_buckets.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    let mut used_candidates: BTreeSet<String> = BTreeSet::new();
    for (_, cmds) in corp_buckets {
        out.extend(cmds);
    }
    for (_, cmds) in polity_buckets {
        for (seat, cmd) in cmds {
            if let SeatCommand::AppointGovernor {
                ref candidate_id, ..
            } = cmd
            {
                if !used_candidates.insert(candidate_id.clone()) {
                    continue;
                }
            }
            out.push((seat, cmd));
        }
    }
    out.extend(boarding_relief_cmds);
    (out, ground_plan)
}

/// Split corporate monthly planner into `(cmds_head, cmds_tail)` around `plan_corp_prm_plus_ship_design_and_sales_month`
/// so `plan_month_ai_buckets` can execute `CorpOpsAndRfq`, `CorpPrmDesign`, and `CorpPitch` concurrently across
/// Rayon P-cores and reassemble the 100% bit-exact original command order.
fn plan_corp_ops_and_rfq_split(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
    precomputed_prm: Option<&(
        super::ai_corp_game::ObservedThreatVector,
        super::ai_corp_game::PrmPlusRegretState,
    )>,
) -> (Vec<(Seat, SeatCommand)>, Vec<(Seat, SeatCommand)>) {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));

    // 1. Ensure baseline Corvette & Cruiser blueprints exist.
    if !corp.blueprints.values().any(|b| b.hull_class == HullClass::Corvette) {
        cmds.push((
            seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "标准护卫舰 Mk-I".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 1,
                process_id: "proc_standard".into(),
                slots: None,
            },
        ));
    }
    if !corp.blueprints.values().any(|b| b.hull_class == HullClass::Cruiser) {
        cmds.push((
            seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "标准巡洋舰 Mk-I".into(),
                hull_class: HullClass::Cruiser,
                thruster_tier: 1,
                armor_tier: 2,
                weapon_tier: 1,
                automation_tier: 1,
                process_id: "proc_standard".into(),
                slots: None,
            },
        ));
    }

    // 2. Phase 5C monthly planners (Capex/Production Lines, Comparative-Advantage R&D).
    let mut pre_reserved_cash = Milli::ZERO;
    let prod_cmds = super::ai_corp_game::plan_corp_production_and_capacity_month(
        world,
        corp,
        weights,
        &mut pre_reserved_cash,
    );
    let cur_month = world.clock.month_index();
    let unified_rd_start_month = world
        .data()
        .i64_at("/ai/weights/sci_unified_rd_start_month", 3)
        .max(0) as u32;
    let rd_cmds = if cur_month >= unified_rd_start_month {
        super::ai_corp_game::plan_corp_rd_patents_and_vendors_month_with_prm(
            world,
            corp,
            &mut pre_reserved_cash,
            precomputed_prm,
        )
    } else {
        Vec::new()
    };

    // 3. Extract observable facts for `sovereign_and_corp_ai.lua::plan_corp_monthly_operations`.
    let custom_components: Vec<&crate::v2::types::ComponentDesignV2> = corp
        .science
        .components
        .values()
        .filter(|d| !d.is_baseline_gen0)
        .collect();
    let all_custom_certified = custom_components.len() >= 4
        && custom_components
            .iter()
            .all(|d| d.stage == crate::v2::types::ComponentDevStage::Certified);
    let any_bench_testing = corp
        .science
        .components
        .values()
        .any(|d| matches!(d.stage, crate::v2::types::ComponentDevStage::BenchTesting { .. }));
    let first_draft_id = corp
        .science
        .components
        .values()
        .find(|d| !d.is_baseline_gen0 && d.stage == crate::v2::types::ComponentDevStage::Draft)
        .map(|d| d.id.clone())
        .unwrap_or_default();
    let first_iter_opt = corp.science.components.values().find(|d| {
        !d.is_baseline_gen0 && d.stage == crate::v2::types::ComponentDevStage::NeedsIteration
    });
    let first_iter_id = first_iter_opt.map(|d| d.id.clone()).unwrap_or_default();
    let unpatented_cert = corp.science.components.values().find(|d| {
        !d.is_baseline_gen0
            && d.stage == crate::v2::types::ComponentDevStage::Certified
            && d.patent_id.is_none()
    });
    let unpatented_innov_bp = unpatented_cert
        .map(|d| {
            i64::from(
                d.measured_specs
                    .as_ref()
                    .unwrap_or(&d.predicted_specs)
                    .innovation_score_bp,
            )
        })
        .unwrap_or(0);

    let used_teams: u32 = corp
        .rd_projects
        .iter()
        .filter(|p| !p.completed)
        .map(|p| p.assigned_teams)
        .sum();
    let free_teams = corp.rd_team_capacity.saturating_sub(used_teams);

    let first_auction_opt = world
        .contracts
        .auctions
        .values()
        .find(|auc| auc.corp_bid.is_none() && auc.polity_id == corp.host_polity_id);
    let first_auction_json = first_auction_opt.map(|auc| {
        let dep_cap = world
            .galaxy
            .deposits
            .get(&auc.deposit_id)
            .map(|d| d.base_capacity)
            .unwrap_or(Milli::from_int(20));
        serde_json::json!({
            "id": auc.id,
            "min_upfront_milli": auc.min_upfront.raw(),
            "performance_bond_milli": auc.performance_bond.raw(),
            "deposit_capacity_milli": dep_cap.raw(),
        })
    });

    let small_berths = corp
        .assembly_yards
        .get(&crate::v2::types::YardScale::Small)
        .map(|y| y.berths)
        .unwrap_or(0);
    let small_busy = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.yard_scale == Some(crate::v2::types::YardScale::Small))
        .count() as u32;

    let survey_offer_opt = world
        .survey_agencies
        .get(&corp.host_polity_id)
        .and_then(|a| a.active_ship_offer.as_ref())
        .filter(|offer| {
            world.clock.day <= offer.expires_day
                && offer.hull_class.yard_scale() == crate::v2::types::YardScale::Small
        });
    let survey_offer_json = survey_offer_opt.map(|offer| {
        let est_due = if let Some(bp) = corp
            .blueprints
            .values()
            .filter(|b| b.hull_class == offer.hull_class && b.specs.valid)
            .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
        {
            let qa = super::corp_industry::quote_with_advance(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("survey_ship"),
                super::types::JitProcurementChannel::AutoCheapest,
                offer.reward_trade,
            );
            let qd = super::corp_industry::quote_with_advance(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("survey_ship"),
                super::types::JitProcurementChannel::DomesticOnly,
                offer.reward_trade,
            );
            qa.grand_total_cash_due.max(qd.grand_total_cash_due)
        } else {
            let sp = crate::v2::military::compute_frozen_blueprint_specs_for_data(world.data(), offer.hull_class, 1, 1, 1, 0, "proc_standard");
            let (_, mat_tot, _) = super::vic3_economy::jit_quote_materials_batch(
                world,
                &corp.id,
                &sp.material_bom,
                super::types::JitProcurementChannel::AutoCheapest,
                None,
            )
            .unwrap_or_default();
            mat_tot.max(sp.estimated_cost)
        };
        serde_json::json!({
            "id": offer.id,
            "est_due_milli": est_due.raw(),
            "reward_milli": offer.reward_trade.raw(),
        })
    });

    let export_hull = HullClass::Corvette;
    let can_consider_export = !super::buyers::unsold(world, &corp.id, export_hull)
        && !corp.shipyard_jobs.iter().any(|j| {
            j.deployment_mode == "export"
                && corp
                    .blueprints
                    .get(&j.blueprint_id)
                    .is_some_and(|b| b.hull_class == export_hull)
        });
    let export_bp_opt = if can_consider_export && small_busy < small_berths {
        corp.blueprints
            .values()
            .find(|b| b.hull_class == export_hull && b.specs.valid)
    } else {
        None
    };
    let mut export_channel_choice = None;
    let export_quote_json = export_bp_opt.map(|bp| {
        let (opt_channel, q) = super::ai_corp_game::choose_optimal_jit_channel(
            world,
            &corp.id,
            &bp.id,
            None,
            Some("export"),
        );
        let ask = super::buyers::ask(world, &corp.id, &bp.specs);
        export_channel_choice = Some((bp.id.clone(), opt_channel));
        serde_json::json!({
            "due_milli": q.grand_total_cash_due.raw(),
            "ask_milli": ask.raw(),
            "feasible": q.valid || q.can_stage,
        })
    });

    let mut house_deals_json = Vec::new();
    let mut pending_lord_charter_json = serde_json::Value::Null;
    if corp.id == world.player_corp_id {
        for deal in &world.governance.active_house_deals {
            let legal = !deal.is_arms_contraband || world.charter.arms_export;
            let est_due = if let Some(bp) = corp
                .blueprints
                .values()
                .filter(|b| b.hull_class == deal.hull_class && b.specs.valid)
                .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
            {
                let qa = super::corp_industry::quote_with_advance(
                    world,
                    &corp.id,
                    &bp.id,
                    None,
                    Some("house_deal"),
                    super::types::JitProcurementChannel::AutoCheapest,
                    deal.reward_trade,
                );
                let qd = super::corp_industry::quote_with_advance(
                    world,
                    &corp.id,
                    &bp.id,
                    None,
                    Some("house_deal"),
                    super::types::JitProcurementChannel::DomesticOnly,
                    deal.reward_trade,
                );
                qa.grand_total_cash_due.max(qd.grand_total_cash_due)
            } else {
                let sp =
                    crate::v2::military::compute_frozen_blueprint_specs_for_data(world.data(), deal.hull_class, 1, 1, 1, 0, "proc_standard");
                let (_, mat_tot, _) = super::vic3_economy::jit_quote_materials_batch(
                    world,
                    &corp.id,
                    &sp.material_bom,
                    super::types::JitProcurementChannel::AutoCheapest,
                    None,
                )
                .unwrap_or_default();
                mat_tot.max(sp.estimated_cost)
            };
            house_deals_json.push(serde_json::json!({
                "id": deal.id,
                "legal": legal,
                "est_due_milli": est_due.raw(),
                "reward_milli": deal.reward_trade.raw(),
            }));
        }
        if let Some(ref prop) = world.charter.pending_proposal {
            if matches!(prop.proposer, Seat::Lord { .. }) {
                pending_lord_charter_json = serde_json::json!({
                    "corp_tax_bp": prop.corp_tax_bp,
                    "profit_share_bp": prop.profit_share_bp,
                    "reserved_labor_bp": prop.reserved_labor_bp,
                });
            }
        }
    }

    let ops_ctx = serde_json::json!({
        "corp_cash_milli": corp_cash.raw(),
        "corp_rd_pause_cash_milli": weights.corp_rd_pause_cash_milli,
        "corp_rd_full_cash_milli": weights.corp_rd_full_cash_milli,
        "cur_month": cur_month,
        "dividend_payable_milli": corp.dividend_payable.raw(),
        "all_custom_certified": all_custom_certified,
        "cur_basic_sci_milli": corp.science.basic_monthly_budget.raw(),
        "cur_mat_sci_milli": corp.science.materials_monthly_budget.raw(),
        "any_bench_testing": any_bench_testing,
        "first_draft_id": first_draft_id,
        "first_iter_id": first_iter_id,
        "custom_component_count": custom_components.len(),
        "unpatented_certified_innovation_bp": unpatented_innov_bp,
        "used_rd_teams": used_teams,
        "free_rd_teams": free_teams,
        "reserved_cash_milli": pre_reserved_cash.raw(),
        "first_auction": first_auction_json,
        "small_busy": small_busy,
        "small_berths": small_berths,
        "survey_offer": survey_offer_json,
        "can_consider_export": can_consider_export,
        "export_quote": export_quote_json,
        "house_deals": house_deals_json,
        "pending_lord_charter": pending_lord_charter_json,
    });

    let ops_plan = crate::v2::policy_host::eval_world_lua_policy(
        world,
        SOV_CORP_AI_SCRIPT,
        "plan_corp_monthly_operations",
        &ops_ctx,
    )
    .unwrap_or_default();

    // 3a. Science budgets & component prototype loop
    if ops_plan.get("emit_sci_budget").and_then(|v| v.as_bool()) == Some(true) {
        let desired_sci = Milli(
            ops_plan
                .get("desired_sci_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        );
        let parse_w4 = |key: &str, fb: [u16; 4]| -> [u16; 4] {
            if let Some(arr) = ops_plan.get(key).and_then(|v| v.as_array()) {
                if arr.len() == 4 {
                    return [
                        arr[0].as_u64().unwrap_or(u64::from(fb[0])) as u16,
                        arr[1].as_u64().unwrap_or(u64::from(fb[1])) as u16,
                        arr[2].as_u64().unwrap_or(u64::from(fb[2])) as u16,
                        arr[3].as_u64().unwrap_or(u64::from(fb[3])) as u16,
                    ];
                }
            }
            fb
        };
        cmds.push((
            seat.clone(),
            SeatCommand::ConfigureScienceBudgets {
                basic_monthly_budget: desired_sci,
                materials_monthly_budget: desired_sci,
                physics_weights_bp: parse_w4("physics_weights_bp", [2_800, 2_600, 2_200, 2_400]),
                materials_weights_bp: parse_w4(
                    "materials_weights_bp",
                    [2_600, 2_600, 2_600, 2_200],
                ),
            },
        ));
    }

    match ops_plan
        .get("proto_action")
        .and_then(|v| v.as_str())
        .unwrap_or("none")
    {
        "bench_test" if !first_draft_id.is_empty() => {
            cmds.push((
                seat.clone(),
                SeatCommand::RunComponentBenchTest {
                    design_id: first_draft_id,
                },
            ));
        }
        "iterate" => {
            if let Some(iter_d) = first_iter_opt {
                let law_dom = iter_d.category.governing_law();
                let est_tune = corp
                    .science
                    .physics_laws
                    .get(&law_dom)
                    .map(|law| {
                        crate::v2::corp_science::estimated_law_sweet_spot_bp_with_data(
                            &world.data_arc(),
                            law,
                        )
                    })
                    .unwrap_or(6_500) as u16;
                let safe_int = corp
                    .science
                    .materials
                    .get(&iter_d.material_family)
                    .map(|m| {
                        crate::v2::corp_science::estimated_safe_intensity_bp_with_data(
                            &world.data_arc(),
                            m,
                            &iter_d.process_id,
                        )
                    })
                    .unwrap_or(5_800)
                    .clamp(4_500, 8_800) as u16;
                cmds.push((
                    seat.clone(),
                    SeatCommand::IterateComponentPrototype {
                        design_id: iter_d.id.clone(),
                        intensity_bp: safe_int,
                        tuning_bp: est_tune,
                        material_family: None,
                        process_id: None,
                    },
                ));
            }
        }
        "design_new" => {
            let idx = ops_plan
                .get("proto_archetype_index")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let (cname, cat, sub, mat) = match idx {
                0 => (
                    "磁镜等离子推进器 Mk-II",
                    crate::v2::types::ComponentCategory::Thruster,
                    "plasma_pinch",
                    crate::v2::types::MaterialFamily::Superalloy,
                ),
                1 => (
                    "紧凑磁约束聚变堆 Mk-II",
                    crate::v2::types::ComponentCategory::Reactor,
                    "compact_fusion",
                    crate::v2::types::MaterialFamily::Superconductor,
                ),
                2 => (
                    "高超音速轨道穿甲炮 Mk-II",
                    crate::v2::types::ComponentCategory::Weapon,
                    "railgun",
                    crate::v2::types::MaterialFamily::Superalloy,
                ),
                _ => (
                    "量子神经减员舰桥 Mk-II",
                    crate::v2::types::ComponentCategory::Control,
                    "neural_auto_bridge",
                    crate::v2::types::MaterialFamily::Superconductor,
                ),
            };
            let est_tune = corp
                .science
                .physics_laws
                .get(&cat.governing_law())
                .map(|law| {
                    crate::v2::corp_science::estimated_law_sweet_spot_bp_with_data(
                        &world.data_arc(),
                        law,
                    )
                })
                .unwrap_or(6_200) as u16;
            cmds.push((
                seat.clone(),
                SeatCommand::DesignComponentPrototype {
                    name: cname.into(),
                    category: cat,
                    subtype: sub.into(),
                    material_family: mat,
                    process_id: "proc_standard".into(),
                    intensity_bp: 5_800,
                    tuning_bp: est_tune,
                },
            ));
        }
        _ => {}
    }

    if ops_plan.get("should_register_patent").and_then(|v| v.as_bool()) == Some(true) {
        if let Some(cert) = unpatented_cert {
            cmds.push((
                seat.clone(),
                SeatCommand::RegisterPatent {
                    target_kind: "component".into(),
                    target_id: cert.id.clone(),
                    policy: crate::v2::types::PatentPolicy::OpenLicense,
                },
            ));
        }
    }

    // 3b. Legacy R&D teams
    if ops_plan.get("pause_legacy_rd").and_then(|v| v.as_bool()) == Some(true) {
        for proj in &corp.rd_projects {
            if !proj.completed && proj.assigned_teams > 0 {
                cmds.push((
                    seat.clone(),
                    SeatCommand::AssignRdTeams {
                        project_id: proj.id.clone(),
                        teams: 0,
                    },
                ));
            }
        }
    }
    if ops_plan.get("assign_legacy_rd").and_then(|v| v.as_bool()) == Some(true) {
        let max_teams = ops_plan
            .get("max_teams_per_project")
            .and_then(|v| v.as_u64())
            .unwrap_or(3) as u32;
        let mut rem_free = free_teams;
        let mut pending: Vec<&crate::v2::types::CorpRdProject> =
            corp.rd_projects.iter().filter(|p| !p.completed).collect();
        pending.sort_by(|a, b| {
            (a.work_required - a.progress)
                .cmp(&(b.work_required - b.progress))
                .then_with(|| a.id.cmp(&b.id))
        });
        for proj in pending {
            if rem_free == 0 {
                break;
            }
            let target_teams = (proj.assigned_teams + rem_free).min(max_teams);
            if target_teams > proj.assigned_teams {
                rem_free -= target_teams - proj.assigned_teams;
                cmds.push((
                    seat.clone(),
                    SeatCommand::AssignRdTeams {
                        project_id: proj.id.clone(),
                        teams: target_teams,
                    },
                ));
            }
        }
    }

    // Append Phase 5C monthly commands in canonical order, then split into `(cmds_head, cmds_tail)`
    cmds.extend(prod_cmds);
    cmds.extend(rd_cmds);
    let cmds_head = cmds;
    let mut cmds = Vec::new();

    // 3c. Autonomous Drydock Naval Overhaul (`ServiceNavalOverhaul`) using Lua budget/count gates
    {
        let overhaul_max = ops_plan
            .get("overhaul_max_per_month")
            .and_then(|v| v.as_u64())
            .unwrap_or(2) as usize;
        let min_pol_cash = Milli(
            ops_plan
                .get("overhaul_min_polity_cash_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(150_000),
        );
        let mut overhaul_candidates: Vec<(u8, i64, u8, i64, String)> = Vec::new();
        for sh in world.assets.ships.values() {
            if !is_warship(sh.specs.hull_class) || sh.hp_milli <= 0 {
                continue;
            }
            let OwnerId::Polity(ref ship_pid) = sh.owner else {
                continue;
            };
            let is_domestic = ship_pid == &corp.host_polity_id;
            let is_ally_eligible = !is_domestic
                && world.charter.arms_export
                && world.polities.get(ship_pid).is_some_and(|p| !p.defeated)
                && world
                    .polities
                    .get(&corp.host_polity_id)
                    .and_then(|p| p.diplomacy.get(ship_pid))
                    .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
            if !is_domestic && !is_ally_eligible {
                continue;
            }
            let sys_id = match &sh.location {
                LocationId::System(s) | LocationId::Depot(s) => s.as_str(),
                _ => continue,
            };
            let sys_unblockaded = world
                .galaxy
                .systems
                .get(sys_id)
                .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none())
                && !world.battles.iter().any(|b| b.system_id == sys_id);
            if !sys_unblockaded {
                continue;
            }

            let hp_damaged = sh.hp_milli < sh.specs.max_hp_milli;
            let reg_damaged = world
                .assets
                .ship_damage_profiles
                .get(&sh.id)
                .is_some_and(|d| d.has_any_regional_damage());
            let mut destroyed_cnt: i64 = 0;
            let mut part_needs_overhaul = false;
            if let Some(m) = world.assets.ship_maintenance.get(&sh.id) {
                for p in &m.active_parts {
                    if matches!(
                        p.condition,
                        InstalledPartCondition::Destroyed
                            | InstalledPartCondition::Damaged
                            | InstalledPartCondition::Malfunctioning
                    ) {
                        part_needs_overhaul = true;
                        if p.condition == InstalledPartCondition::Destroyed {
                            destroyed_cnt += i64::from(p.quantity.max(1));
                        }
                    }
                }
            }
            if !(hp_damaged || reg_damaged || part_needs_overhaul) {
                continue;
            }
            if world.ledger.balance(&AccountId::Polity(ship_pid.clone())) < min_pol_cash {
                continue;
            }

            let max_hp = sh.specs.max_hp_milli.max(1) as i128;
            let hp_ratio_bp = (((sh.hp_milli as i128) * 10_000) / max_hp) as i64;
            let no_destroyed_flag = if destroyed_cnt > 0 { 0u8 } else { 1u8 };
            let ally_flag = if is_domestic { 0u8 } else { 1u8 };
            overhaul_candidates.push((
                no_destroyed_flag,
                -destroyed_cnt,
                ally_flag,
                hp_ratio_bp,
                sh.id.clone(),
            ));
        }
        overhaul_candidates.sort();
        for (_, _, _, _, sid) in overhaul_candidates
            .into_iter()
            .filter(|(_, _, _, _, s)| {
                !world
                    .governance
                    .timed_ops
                    .naval_overhauls
                    .iter()
                    .any(|j| j.ship_id == *s)
            })
            .take(overhaul_max)
        {
            cmds.push((seat.clone(), SeatCommand::ServiceNavalOverhaul { ship_id: sid }));
        }
    }

    // 3d. Concession bidding, Survey Agency reply, Export build, House deals & Charter reply from Lua
    if let Some(bc) = ops_plan.get("bid_concession").filter(|v| v.is_object()) {
        if let (Some(aid), Some(up), Some(co)) = (
            bc.get("auction_id").and_then(|v| v.as_str()),
            bc.get("upfront_bid_milli").and_then(|v| v.as_i64()),
            bc.get("committed_output_milli").and_then(|v| v.as_i64()),
        ) {
            cmds.push((
                seat.clone(),
                SeatCommand::BidConcession {
                    auction_id: aid.to_string(),
                    upfront_bid: Milli(up),
                    committed_output: Milli(co),
                },
            ));
        }
    }

    if ops_plan.get("respond_survey").and_then(|v| v.as_bool()) == Some(true) {
        if let Some(offer) = survey_offer_opt {
            let accept = ops_plan
                .get("accept_survey")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            cmds.push((
                seat.clone(),
                SeatCommand::RespondSurveyShipOrder {
                    offer_id: offer.id.clone(),
                    accept,
                    blueprint_id: None,
                },
            ));
        }
    }

    if ops_plan.get("start_export_build").and_then(|v| v.as_bool()) == Some(true) {
        if let Some((bp_id, opt_channel)) = export_channel_choice {
            let ceiling = Milli(
                ops_plan
                    .get("export_ceiling_milli")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
            );
            cmds.push((
                seat.clone(),
                SeatCommand::StartShipBuild {
                    blueprint_id: bp_id,
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: Some("export".into()),
                    hull_custom_name: None,
                    procurement_channel: Some(opt_channel),
                    max_quote_total: Some(ceiling),
                    expected_quote_hash: None,
                },
            ));
        }
    }

    if let Some(replies) = ops_plan.get("house_replies").and_then(|v| v.as_array()) {
        for r in replies {
            if let (Some(did), Some(acc)) = (
                r.get("deal_id").and_then(|v| v.as_str()),
                r.get("accept").and_then(|v| v.as_bool()),
            ) {
                cmds.push((
                    seat.clone(),
                    SeatCommand::RespondHouseDeal {
                        deal_id: did.to_string(),
                        accept: acc,
                        blueprint_id: None,
                    },
                ));
            }
        }
    }

    if ops_plan.get("respond_charter").and_then(|v| v.as_bool()) == Some(true) {
        let accept = ops_plan
            .get("accept_charter")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        cmds.push((seat.clone(), SeatCommand::RespondCharterProposal { accept }));
    }

    // 4. Monthly RFQ quoting via live Layer-2 Lua (`sovereign_and_corp_ai.lua::evaluate_rfq_bid_margin`)
    //    for any eligible domestic or met-foreign Open / CorpQuoted tenders!
    let mut prm_monthly_cache: Option<super::ai_corp_game::PrmPlusRegretState> = None;
    let min_rd_reserve = world.data().prm_and_pricing.corp_safety_floor.min_rd_reserve_milli;
    let undercut_bp = world.data().i64_at("/ai/weights/rfq_npc_anchor_undercut_bp", 9_800);
    let foreign_undercut_bp = world.data().i64_at(
        "/economy/finance_contracts_supply/rfq_and_requisition/foreign_rfq_undercut_step_bp",
        9_800,
    );
    let home_pref_bp = world
        .data()
        .i64_at(
            "/economy/finance_contracts_supply/rfq_and_requisition/home_corp_rfq_preference_bp",
            800,
        )
        .clamp(0, 5_000);
    let mut monthly_plan_ctx_cache: Option<super::mobilization::OwnedDomesticPlanCtx> = None;
    let open_partners_set: BTreeSet<String> =
        super::vic3_economy::open_market_partners(world, &corp.host_polity_id)
            .into_iter()
            .collect();
    for tender in world.contracts.tenders.values() {
        if corp.receivership_active
            || !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted)
            || tender.spec.deadline_day <= world.clock.day
            || (tender.status == RfqStatus::CorpQuoted
                && (tender.corp_quote_seller_id.as_deref() == Some(corp.id.as_str())
                    || world.clock.day > tender.created_day.saturating_add(3)))
            || (tender.buyer_polity != corp.host_polity_id
                && !open_partners_set.contains(&tender.buyer_polity))
        {
            continue;
        }
        let req_scale = tender.spec.hull_class.yard_scale();
        if corp
            .assembly_yards
            .get(&req_scale)
            .map(|y| y.berths)
            .unwrap_or(0)
            == 0
            && world.ledger.offers.is_empty()
        {
            continue;
        }
        let chosen_doctrine = if let Some((_, pre_prm)) = precomputed_prm {
            pre_prm.chosen_doctrine
        } else {
            prm_monthly_cache
                .get_or_insert_with(|| {
                    super::ai_corp_game::evaluate_corp_prm_plus_from_world(world, corp).1
                })
                .chosen_doctrine
        };
        let m_plan_ctx = monthly_plan_ctx_cache.get_or_insert_with(|| {
            super::mobilization::OwnedDomesticPlanCtx::build(
                world,
                &corp.host_polity_id,
                &corp.hq_system_id,
            )
        });
        if let Some((bp, live_due)) = select_feasible_rfq_blueprint(
            world,
            corp,
            tender,
            chosen_doctrine,
            false,
            Some(m_plan_ctx),
        ) {
            let is_monopoly_hull = !tender.spec.hull_class.is_small_screen();
            let buyer_at_war = world.polities.get(&tender.buyer_polity).is_some_and(|p| {
                p.diplomacy
                    .values()
                    .any(|d| matches!(d, DiplomaticState::War { .. }))
            });
            let low_cash = corp.receivership_active
                || corp_cash.raw() < weights.corp_rd_full_cash_milli.max(min_rd_reserve);
            let rfq_ctx = serde_json::json!({
                "corp_rfq_markup_bp": weights.corp_rfq_markup_bp,
                "is_monopoly_hull": is_monopoly_hull,
                "at_war": buyer_at_war,
                "low_cash": low_cash,
            });
            let (desired_mult_bp, min_no_loss_mult_bp) = crate::v2::policy_host::eval_world_lua_policy(
                world,
                SOV_CORP_AI_SCRIPT,
                "evaluate_rfq_bid_margin",
                &rfq_ctx,
            )
            .ok()
            .and_then(|v| {
                Some((
                    v.get("price_mult_bp")?.as_i64()? as u32,
                    v.get("min_no_loss_mult_bp")?.as_i64()? as u32,
                ))
            })
            .unwrap_or_else(|| {
                compute_daily_rfq_bid_multipliers_bp(
                    world,
                    weights,
                    is_monopoly_hull,
                    buyer_at_war,
                    low_cash,
                )
            });

            let cost_floor = bp
                .specs
                .estimated_cost
                .max(live_due)
                .mul_bp(i64::from(desired_mult_bp));
            let min_no_loss = live_due.mul_bp(i64::from(min_no_loss_mult_bp));
            let competitive = tender.npc_anchor.unit_price.mul_bp(undercut_bp);
            let mut unit_price = cost_floor.max(competitive).min(tender.spec.price_cap_per_ship);
            if let Some(prev_price) = tender.corp_quote_unit_price {
                let is_foreign = tender.buyer_polity != corp.host_polity_id;
                let prev_is_home = tender
                    .corp_quote_seller_id
                    .as_deref()
                    .and_then(|sid| world.corps.get(sid))
                    .is_some_and(|c| c.host_polity_id == tender.buyer_polity);
                let max_winning = if is_foreign && prev_is_home {
                    let denom = 10_000i128 + home_pref_bp as i128;
                    let raw = (((prev_price.raw() as i128) * 10_000 - 1) / denom)
                        .saturating_sub(1_000)
                        .max(0) as i64;
                    Milli(raw)
                } else if !is_foreign && !prev_is_home {
                    prev_price.mul_bp(10_000 + home_pref_bp)
                } else {
                    prev_price
                        .mul_bp(foreign_undercut_bp)
                        .min(Milli(prev_price.raw().saturating_sub(1_000)))
                };
                if max_winning < min_no_loss || max_winning.raw() <= 0 {
                    continue;
                }
                unit_price = unit_price.min(max_winning);
            }
            if unit_price.raw() > 0 && unit_price >= min_no_loss {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SubmitRfqQuote {
                        contract_id: tender.id.clone(),
                        blueprint_id: bp.id.clone(),
                        unit_price,
                    },
                ));
            }
        }
    }

    (cmds_head, cmds)
}

/// Evaluate monthly strategic decisions for one AI corporation via Layer-2 Lua
/// (`sovereign_and_corp_ai.lua::plan_corp_monthly_operations` & `evaluate_rfq_bid_margin`).
#[cfg(test)]
#[allow(dead_code)]
fn plan_corp_month(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
) -> Vec<(Seat, SeatCommand)> {
    let precomputed_prm = super::ai_corp_game::evaluate_corp_prm_plus_from_world(world, corp);
    let (mut head, tail) =
        plan_corp_ops_and_rfq_split(world, corp, weights, Some(&precomputed_prm));
    let game_ship_cmds = super::ai_corp_game::plan_corp_prm_plus_ship_design_and_sales_month_with_prm(
        world,
        corp,
        Some(&precomputed_prm),
    );
    let already_pitched = game_ship_cmds
        .iter()
        .any(|(_, c)| matches!(c, SeatCommand::PitchBlueprintToPolity { .. }));
    head.extend(game_ship_cmds);
    head.extend(tail);
    if !already_pitched {
        head.extend(super::ship_pitch::plan_corp_pitch_monthly_commands(
            world, corp,
        ));
    }
    head
}

fn reinforcement_hops(w: &WorldV2, p: &PolityState, routes: &StaticGalaxyRoutes) -> Option<u32> {
    w.galaxy
        .systems
        .values()
        .filter(|s| {
            s.owner_polity.as_deref() == Some(&p.id)
                && (s.blockaded_days > 0
                    || s.occupied_by.is_some()
                    || w.battles.iter().any(|b| b.system_id == s.id))
        })
        .filter_map(|s| routes.hops(&p.capital_system_id, &s.id).map(|h| h as u32))
        .min()
}

fn mission_hops(w: &WorldV2, p: &PolityState, routes: &StaticGalaxyRoutes) -> Option<u32> {
    if let Some(hops) = reinforcement_hops(w, p, routes) {
        return Some(hops);
    }
    let war = p
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    if war {
        let swarm_war = w.governance.void_swarm.enabled
            && w.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
            && matches!(
                p.diplomacy.get(crate::v2::void_swarm::VOID_SWARM_POLITY_ID),
                Some(DiplomaticState::War { .. })
            );
        let friendly_ports: Vec<&str> = w
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.occupied_by.is_none()
                    && s.blockaded_days == 0
                    && s.owner_polity.as_deref().is_some_and(|op| {
                        op == p.id
                            || (!crate::v2::wild_factions::is_non_civilized_polity(op)
                                && matches!(p.diplomacy.get(op), Some(DiplomaticState::TradePact)))
                    })
            })
            .map(|s| s.id.as_str())
            .collect();
        return w
            .galaxy
            .systems
            .values()
            .filter(|s| {
                let owner_enemy = s.owner_polity.as_deref().is_some_and(|id| {
                    matches!(p.diplomacy.get(id), Some(DiplomaticState::War { .. }))
                        && s.occupied_by.as_deref() != Some(&p.id)
                });
                let occ_enemy = s.occupied_by.as_deref().is_some_and(|occ| {
                    occ != p.id && matches!(p.diplomacy.get(occ), Some(DiplomaticState::War { .. }))
                });
                let swarm_hive =
                    swarm_war && w.governance.void_swarm.hive_system_ids.contains(&s.id);
                owner_enemy || occ_enemy || swarm_hive
            })
            .filter_map(|s| {
                if friendly_ports.is_empty() {
                    routes.hops(&p.capital_system_id, &s.id).map(|h| h as u32)
                } else {
                    friendly_ports
                        .iter()
                        .filter_map(|fp| routes.hops(fp, &s.id).map(|h| h as u32))
                        .min()
                }
            })
            .min()
            .map(|h| h.max(1));
    }

    let bases: Vec<&str> = w
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.owner_polity.as_deref() == Some(p.id.as_str())
                && pl.stage == ColonizationStage::Operational
        })
        .map(|pl| pl.system_id.as_str())
        .collect();
    let max_patrol = w
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(&p.id))
        .filter_map(|s| {
            if bases.is_empty() {
                routes.hops(&p.capital_system_id, &s.id).map(|h| h as u32)
            } else {
                bases
                    .iter()
                    .filter_map(|b| routes.hops(b, &s.id).map(|h| h as u32))
                    .min()
            }
        })
        .max()
        .unwrap_or(0)
        .clamp(1, 4);
    Some(max_patrol)
}

fn yard_scale_slug(sc: super::types::YardScale) -> &'static str {
    match sc {
        super::types::YardScale::Small => "small",
        super::types::YardScale::Medium => "medium",
        super::types::YardScale::Capital => "capital",
    }
}

/// Monthly/direct deployment window evaluated via `sovereign_and_corp_ai.lua::evaluate_mission_value`.
#[cfg(test)]
fn mission_window(w: &WorldV2, p: &PolityState, hops: u32, routes: &StaticGalaxyRoutes) -> u32 {
    let ctx = serde_json::json!({
        "only_window": true,
        "base_horizon_days": w.rules_cfg.procurement_horizon_days,
        "has_reinforcement_emergency": reinforcement_hops(w, p, routes).is_some(),
        "at_war": p.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. })),
        "hops": hops,
    });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        w,
        SOV_CORP_AI_SCRIPT,
        "evaluate_mission_value",
        &ctx,
    ) {
        if let Some(wd) = val.get("window_days").and_then(|v| v.as_u64()) {
            return wd as u32;
        }
    }
    mission_window_daily(w, p, hops, routes)
}

/// Monthly/direct hull mission utility evaluated via `sovereign_and_corp_ai.lua::evaluate_mission_value`.
#[cfg(test)]
fn mission_value(
    w: &WorldV2,
    p: &PolityState,
    s: &super::types::FrozenShipSpecs,
    price: Milli,
    hops: u32,
    build_days: u32,
    routes: &StaticGalaxyRoutes,
) -> i128 {
    use super::{
        military::HOP_DELTA_V_COST_MILLI,
        vic3_economy::domestic_price,
    };
    let travel = super::military::hop_travel_days_for_data(w.data(), s.accel_milli).saturating_mul(hops);
    let need_dv = 2 * hops as i64 * HOP_DELTA_V_COST_MILLI;
    let ctx = serde_json::json!({
        "base_horizon_days": w.rules_cfg.procurement_horizon_days,
        "has_reinforcement_emergency": reinforcement_hops(w, p, routes).is_some(),
        "at_war": p.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. })),
        "hops": hops,
        "valid": s.valid,
        "price_milli": price.raw(),
        "delta_v_milli": s.delta_v_milli,
        "min_required_dv_milli": need_dv,
        "yard_scale": yard_scale_slug(s.hull_class.yard_scale()),
        "one_way_travel_days": travel,
        "build_days": build_days,
        "supply_per_day_milli": s.supply_per_day_milli,
        "crew_nominal": s.crew_nominal,
        "reliability_bp": s.reliability_bp,
        "max_hp_milli": s.max_hp_milli,
        "armor_milli": s.armor_milli,
        "penetration_milli": s.penetration_milli,
        "firepower_milli": s.firepower_milli,
        "energy_price_milli": domestic_price(w, &p.id, "energy").raw(),
        "food_price_milli": domestic_price(w, &p.id, "food").raw(),
        "alloys_price_milli": domestic_price(w, &p.id, "alloys").raw(),
    });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        w,
        SOV_CORP_AI_SCRIPT,
        "evaluate_mission_value",
        &ctx,
    ) {
        if let Some(v) = val.get("value").and_then(|x| x.as_i64()) {
            return i128::from(v.max(0));
        }
    }
    mission_value_daily(w, p, s, price, hops, build_days, routes)
}

/// Per-polity monthly procurement evaluation cache (eliminates 4–8× redundant `build_npc_anchor_quote`,
/// `open_market_partners`, `evaluate_emergent_naval_sustainability`, and `mission_hops` calls in
/// `plan_polity_fiscal_and_gov_split`!).
struct PolityProcurementCache<'a> {
    hops: Option<u32>,
    need: i64,
    host_corp: Option<&'a CorpState>,
    home: bool,
    isolated_home: bool,
    urgent: bool,
    at_war: bool,
    energy_price_milli: i64,
    food_price_milli: i64,
    alloys_price_milli: i64,
    existing_due: BTreeMap<String, i128>,
    hull_quotes: BTreeMap<HullClass, Option<(RfqSpec, super::types::NpcShipyardQuote, u32)>>,
}

impl<'a> PolityProcurementCache<'a> {
    fn new(w: &'a WorldV2, p: &'a PolityState, routes: &StaticGalaxyRoutes) -> Self {
        use super::military::HOP_DELTA_V_COST_MILLI;
        use super::vic3_economy::domestic_price;
        let hops = mission_hops(w, p, routes);
        let need = hops.map_or(0, |h| 2 * h as i64 * HOP_DELTA_V_COST_MILLI);
        let host_corp = super::ai_sovereign_game::host_corp_for_polity(w, &p.id);
        let home = host_corp.is_some();
        let isolated_home = home && super::vic3_economy::open_market_partners(w, &p.id).is_empty();
        let urgent = reinforcement_hops(w, p, routes).is_some();
        let at_war = p
            .diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::War { .. }));

        let mut existing_due: BTreeMap<String, i128> = BTreeMap::new();
        if isolated_home {
            if let Some(corp) = host_corp {
                for j in &corp.shipyard_jobs {
                    for (r, q) in &j.materials_due {
                        *existing_due.entry(r.clone()).or_insert(0) += q.raw() as i128;
                    }
                }
                for pc in w.contracts.procurements.values() {
                    if pc.seller_is_player_corp
                        && pc.seller_id == corp.id
                        && pc.status == ProcurementStatus::Active
                    {
                        let q_lots = pc
                            .lots
                            .iter()
                            .filter(|l| {
                                l.status == DeliveryLotStatus::Queued && l.build_job_id.is_none()
                            })
                            .count() as i128;
                        if q_lots > 0 {
                            if let Some(bp_ref) = pc
                                .blueprint_id
                                .as_ref()
                                .and_then(|id| corp.blueprints.get(id))
                            {
                                for (r, q) in &bp_ref.specs.material_bom {
                                    *existing_due.entry(r.clone()).or_insert(0) +=
                                        q.raw() as i128 * q_lots;
                                }
                            }
                        }
                    }
                }
            }
        }

        Self {
            hops,
            need,
            host_corp,
            home,
            isolated_home,
            urgent,
            at_war,
            energy_price_milli: domestic_price(w, &p.id, "energy").raw(),
            food_price_milli: domestic_price(w, &p.id, "food").raw(),
            alloys_price_milli: domestic_price(w, &p.id, "alloys").raw(),
            existing_due,
            hull_quotes: BTreeMap::new(),
        }
    }

    fn hull_quote(
        &mut self,
        w: &WorldV2,
        p: &PolityState,
        hull: HullClass,
        spec_floor_bp: i64,
    ) -> Option<&(RfqSpec, super::types::NpcShipyardQuote, u32)> {
        let hops = self.hops?;
        if !self.hull_quotes.contains_key(&hull) {
            let entry = 'build: {
                if matches!(
                    hull.yard_scale(),
                    crate::v2::types::YardScale::Medium | crate::v2::types::YardScale::Capital
                ) && !super::ship_pitch::evaluate_emergent_naval_sustainability(
                    w,
                    p,
                    hull.yard_scale(),
                    false,
                )
                .can_sustain_additional_hull
                {
                    break 'build None;
                }
                let baseline = crate::v2::military::compute_frozen_blueprint_specs_for_data(
                    w.data(),
                    hull,
                    1,
                    1,
                    1,
                    0,
                    "proc_standard",
                );
                let spec = RfqSpec {
                    hull_class: hull,
                    quantity: 1,
                    min_armor_milli: (baseline.armor_milli * spec_floor_bp) / 10_000,
                    min_firepower_milli: (baseline.firepower_milli * spec_floor_bp) / 10_000,
                    min_delta_v_milli: self.need,
                    max_crew_nominal: baseline.crew_nominal,
                    deadline_day: 0,
                    price_cap_per_ship: Milli::ZERO,
                };
                if self.isolated_home {
                    let Some(corp) = self.host_corp else {
                        break 'build None;
                    };
                    let berths = corp
                        .assembly_yards
                        .get(&hull.yard_scale())
                        .map(|y| y.berths)
                        .unwrap_or(0);
                    if berths == 0 {
                        break 'build None;
                    }
                    if !corp
                        .blueprints
                        .values()
                        .any(|b| b.specs.valid && blueprint_matches_rfq(b, &spec))
                    {
                        break 'build None;
                    }
                }
                let quote = super::contracts::build_npc_anchor_quote(w, &p.id, &spec);
                let one_way_travel_days = crate::v2::military::hop_travel_days_for_data(
                    w.data(),
                    quote.specs.accel_milli,
                )
                .saturating_mul(hops);
                Some((spec, quote, one_way_travel_days))
            };
            self.hull_quotes.insert(hull, entry);
        }
        self.hull_quotes.get(&hull).and_then(Option::as_ref)
    }
}

/// Select optimal naval procurement batch & spec via `sovereign_and_corp_ai.lua::select_best_procurement`.
fn best_procurement_mode_cached(
    w: &WorldV2,
    p: &PolityState,
    cash: Milli,
    gap: usize,
    screens_only: bool,
    battleline_only: bool,
    cache: &mut PolityProcurementCache<'_>,
) -> Option<RfqSpec> {
    if gap == 0 || cash.raw() <= 0 {
        return None;
    }
    let hops = cache.hops?;
    let need = cache.need;
    let host_corp = cache.host_corp;
    let home = cache.home;
    let isolated_home = cache.isolated_home;
    let urgent = cache.urgent;
    let at_war = cache.at_war;

    let candidates: &[HullClass] = if screens_only {
        &[HullClass::Corvette, HullClass::Destroyer]
    } else if battleline_only {
        &[HullClass::Cruiser, HullClass::Battleship]
    } else {
        &[
            HullClass::Corvette,
            HullClass::Destroyer,
            HullClass::Cruiser,
            HullClass::Battleship,
        ]
    };

    let spec_floor_bp = w
        .data()
        .i64_at(
            "/ai/sovereign_geopolitics/tactical_and_admiralty/proc_spec_floor_bp",
            9_000,
        )
        .clamp(1_000, 10_000);

    let mut hull_boms: BTreeMap<HullClass, BTreeMap<String, Milli>> = BTreeMap::new();
    let mut hull_cands_json = Vec::new();
    for &hull in candidates {
        let Some((spec, quote, one_way_travel_days)) = cache.hull_quote(w, p, hull, spec_floor_bp)
        else {
            continue;
        };
        if quote.unit_price > cash || quote.unit_price.raw() <= 0 {
            continue;
        }
        hull_boms.insert(hull, quote.specs.material_bom.clone());
        hull_cands_json.push(serde_json::json!({
            "hull_class": serde_json::to_value(hull).unwrap_or(serde_json::json!("corvette")),
            "yard_scale": yard_scale_slug(hull.yard_scale()),
            "unit_price_milli": quote.unit_price.raw(),
            "delivery_days_per_ship": quote.delivery_days_per_ship,
            "one_way_travel_days": *one_way_travel_days,
            "valid": quote.specs.valid,
            "delta_v_milli": quote.specs.delta_v_milli,
            "supply_per_day_milli": quote.specs.supply_per_day_milli,
            "crew_nominal": quote.specs.crew_nominal,
            "reliability_bp": quote.specs.reliability_bp,
            "max_hp_milli": quote.specs.max_hp_milli,
            "armor_milli": quote.specs.armor_milli,
            "penetration_milli": quote.specs.penetration_milli,
            "firepower_milli": quote.specs.firepower_milli,
            "min_armor_milli": spec.min_armor_milli,
            "min_firepower_milli": spec.min_firepower_milli,
            "max_crew_nominal": spec.max_crew_nominal,
        }));
    }

    let mut demo_boms: BTreeMap<String, BTreeMap<String, Milli>> = BTreeMap::new();
    let mut demo_cands_json = Vec::new();
    for d in w.ledger.demos.values().filter(|d| {
        d.visible(w, &p.id)
            && (d.tested || d.demonstrated)
            && is_warship(d.hull)
            && (!screens_only || d.hull.is_small_screen())
            && d.price <= cash
            && d.delta_v_milli >= need
    }) {
        let mut s = crate::v2::military::compute_frozen_blueprint_specs_for_data(
            w.data(),
            d.hull,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        s.accel_milli = d.accel_milli;
        s.delta_v_milli = d.delta_v_milli;
        s.firepower_milli = d.firepower_milli;
        s.armor_milli = d.armor_milli;
        s.max_hp_milli = d.hp_milli;
        s.supply_per_day_milli = d.supply_milli;
        s.crew_nominal = d.crew;
        s.reliability_bp = d.reliability_bp;

        let demo_bom = host_corp
            .or_else(|| w.corps.get(&w.player_corp_id))
            .and_then(|c| c.blueprints.get(&d.blueprint_id))
            .map(|bp| bp.specs.material_bom.clone())
            .unwrap_or_else(|| s.material_bom.clone());
        demo_boms.insert(d.blueprint_id.clone(), demo_bom);

        demo_cands_json.push(serde_json::json!({
            "blueprint_id": d.blueprint_id,
            "hull_class": serde_json::to_value(d.hull).unwrap_or(serde_json::json!("corvette")),
            "yard_scale": yard_scale_slug(d.hull.yard_scale()),
            "price_milli": d.price.raw(),
            "delta_v_milli": d.delta_v_milli,
            "one_way_travel_days": crate::v2::military::hop_travel_days_for_data(w.data(), s.accel_milli).saturating_mul(hops),
            "lead_days": d.lead_days,
            "supply_per_day_milli": s.supply_per_day_milli,
            "crew_nominal": s.crew_nominal,
            "reliability_bp": s.reliability_bp,
            "max_hp_milli": s.max_hp_milli,
            "armor_milli": s.armor_milli,
            "penetration_milli": s.penetration_milli,
            "firepower_milli": s.firepower_milli,
        }));
    }

    if hull_cands_json.is_empty() && demo_cands_json.is_empty() {
        return None;
    }

    let ctx = serde_json::json!({
        "cash_milli": cash.raw(),
        "gap": gap,
        "battleline_only": battleline_only,
        "urgent": urgent,
        "at_war": at_war,
        "hops": hops,
        "need_dv_milli": need,
        "base_horizon_days": w.rules_cfg.procurement_horizon_days,
        "has_home_corp": home,
        "corp_tax_bp": w.charter.corp_tax_bp,
        "energy_price_milli": cache.energy_price_milli,
        "food_price_milli": cache.food_price_milli,
        "alloys_price_milli": cache.alloys_price_milli,
        "hull_candidates": hull_cands_json,
        "demo_candidates": demo_cands_json,
    });

    let res = crate::v2::policy_host::eval_world_lua_policy(
        w,
        SOV_CORP_AI_SCRIPT,
        "select_best_procurement",
        &ctx,
    )
    .ok()?;
    if res.get("found").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }

    let hull_class: HullClass =
        serde_json::from_value(res.get("hull_class")?.clone()).ok()?;
    let quantity = res.get("quantity")?.as_u64()? as u32;
    let min_armor_milli = res.get("min_armor_milli")?.as_i64()?;
    let min_firepower_milli = res.get("min_firepower_milli")?.as_i64()?;
    let min_delta_v_milli = res.get("min_delta_v_milli")?.as_i64()?;
    let max_crew_nominal = res.get("max_crew_nominal")?.as_u64()? as u32;
    let lead_days = res.get("lead_days")?.as_u64()?;
    let price_cap_per_ship = Milli(res.get("price_cap_milli")?.as_i64()?);

    let compute_home_buffer = |qty: u32, bom: &BTreeMap<String, Milli>| -> u64 {
        let mut buffer = if home {
            if urgent {
                super::types::DAYS_PER_MONTH_V2 * u64::from(qty).min(2)
            } else {
                super::types::DAYS_PER_MONTH_V2 * u64::from(qty)
            }
        } else {
            0
        };
        if isolated_home {
            let mut stage_months = 1u64;
            for (res, &req) in bom {
                let prior_due = cache.existing_due.get(res).copied().unwrap_or(0);
                let total_req = req.raw() as i128 * qty as i128 + prior_due;
                let have = super::mobilization::available(w, &p.id, res).raw() as i128;
                if total_req > have {
                    let cap = super::corporate_market::domestic_monthly_capacity(w, &p.id, res)
                        .raw() as i128;
                    if cap > 0 {
                        let m =
                            ((total_req - have + cap - 1) / cap) as u64 + if urgent { 1 } else { 0 };
                        stage_months = stage_months.max(m.min(4));
                    }
                }
            }
            buffer = buffer.max(stage_months * super::types::DAYS_PER_MONTH_V2);
        }
        buffer
    };

    let buffer = if res.get("is_demo").and_then(|v| v.as_bool()) == Some(true) {
        let bp_id = res.get("blueprint_id").and_then(|v| v.as_str()).unwrap_or("");
        demo_boms
            .get(bp_id)
            .map(|bom| compute_home_buffer(1, bom))
            .unwrap_or(0)
    } else {
        hull_boms
            .get(&hull_class)
            .map(|bom| compute_home_buffer(quantity, bom))
            .unwrap_or(0)
    };

    Some(RfqSpec {
        hull_class,
        quantity,
        min_armor_milli,
        min_firepower_milli,
        min_delta_v_milli,
        max_crew_nominal,
        deadline_day: w.clock.day + lead_days + buffer,
        price_cap_per_ship,
    })
}

#[cfg(test)]
fn best_procurement_mode(
    w: &WorldV2,
    p: &PolityState,
    cash: Milli,
    gap: usize,
    screens_only: bool,
    battleline_only: bool,
    routes: &StaticGalaxyRoutes,
) -> Option<RfqSpec> {
    if gap == 0 || cash.raw() <= 0 {
        return None;
    }
    let mut cache = PolityProcurementCache::new(w, p, routes);
    best_procurement_mode_cached(w, p, cash, gap, screens_only, battleline_only, &mut cache)
}

#[cfg(test)]
fn best_procurement(
    w: &WorldV2,
    p: &PolityState,
    cash: Milli,
    gap: usize,
    routes: &StaticGalaxyRoutes,
) -> Option<RfqSpec> {
    best_procurement_mode(w, p, cash, gap, false, false, routes)
}

/// Evaluate monthly strategic decisions for one AI polity via Layer-2 Lua
/// (`sovereign_and_corp_ai.lua::plan_sovereign_monthly_operations` & `evaluate_sea_trial_settlement_choice`,
/// plus `geopolitical_game_ai.lua`).
#[cfg(test)]
fn plan_polity_month(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
) -> Vec<(Seat, SeatCommand)> {
    let routes = StaticGalaxyRoutes::build(world);
    let geo_eval =
        super::ai_sovereign_game::evaluate_geopolitical_system_with_routes(world, &routes.0);
    plan_polity_month_with_routes(world, polity, weights, &routes, &routes.0, &geo_eval)
}

#[cfg(test)]
fn plan_polity_month_with_routes(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
    routes: &StaticGalaxyRoutes,
    sov_routes: &super::ai_sovereign_game::SovereignRouteTable,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
) -> Vec<(Seat, SeatCommand)> {
    let (mut cmds_1_to_6, cmds_8a) = plan_polity_fiscal_and_gov_split(
        world, polity, weights, routes, sov_routes, geo_eval, None,
    );
    cmds_1_to_6.extend(super::ai_sovereign_game::plan_sea_trial_settlements_monthly_lua(
        world, polity, geo_eval,
    ));
    cmds_1_to_6.extend(cmds_8a);
    cmds_1_to_6.extend(plan_polity_geo_and_warfare_month(
        world, polity, weights, sov_routes, geo_eval,
    ));
    cmds_1_to_6
}

fn plan_polity_geo_and_warfare_month(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
    sov_routes: &super::ai_sovereign_game::SovereignRouteTable,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated || super::ai_sovereign_game::is_crisis_polity(world, &polity.id) {
        return cmds;
    }
    let is_rival = !polity.is_player_lord;
    let aggr_bp = if is_rival {
        weights.rival_aggression_bp
    } else {
        weights.lord_aggression_bp
    }
    .max(1_000);
    cmds.extend(
        super::ai_sovereign_game::plan_geopolitical_diplomacy_and_charter(
            world,
            polity,
            geo_eval,
            sov_routes,
            aggr_bp,
            weights.war_strength_ratio_bp,
        ),
    );
    if geo_eval.swarm_active {
        cmds.extend(
            super::ai_sovereign_game::plan_crisis_expeditionary_fleet_routing(
                world, polity, geo_eval, sov_routes,
            ),
        );
    }
    if let Some(pt_cmd) = super::peacetime_ops::plan_ai_lord_peacetime_ops_command(world, &polity.id)
    {
        cmds.push(pt_cmd);
    }
    cmds.extend(super::ground_warfare::plan_ai_lord_ground_warfare_commands(
        world, &polity.id,
    ));
    cmds.extend(super::wild_factions::plan_ai_wild_faction_commands(
        world, &polity.id,
    ));
    cmds.extend(
        super::ai_sovereign_game::plan_tactical_fleet_aim_and_boarding_commands(
            world,
            polity,
            geo_eval,
            sov_routes,
            false,
        ),
    );
    cmds
}

fn plan_polity_fiscal_and_gov_split(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
    routes: &StaticGalaxyRoutes,
    sov_routes: &super::ai_sovereign_game::SovereignRouteTable,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    precomputed_sla: Option<Milli>,
) -> (Vec<(Seat, SeatCommand)>, Vec<(Seat, SeatCommand)>) {
    let mut cmds = Vec::new();
    if polity.defeated || super::ai_sovereign_game::is_crisis_polity(world, &polity.id) {
        return (cmds, Vec::new());
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let sla_upkeep =
        precomputed_sla.unwrap_or_else(|| super::public_finance::compute_sla_upkeep(world, polity));
    let pub_res = super::public_finance::reserve_with_sla(world, polity, sla_upkeep);
    let floor = Milli(weights.lord_treasury_floor_milli) + pub_res;
    let mut spendable = (treasury - floor).max(Milli::ZERO);
    let is_rival = !polity.is_player_lord;
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));

    // Gather facts for `sovereign_and_corp_ai.lua::plan_sovereign_monthly_operations`
    let host_corp_json = world
        .host_corp_id_for_polity(&polity.id)
        .and_then(|cid| world.corps.get(&cid))
        .map(|c| {
            let seat_c = Seat::Corp {
                corp_id: c.id.clone(),
            };
            let arrears = super::banking::view(world, &seat_c).map_or(Milli::ZERO, |v| v.overdue);
            let corp_cash = world.ledger.balance(&AccountId::Corp(c.id.clone()));
            let recovery_floor = super::planetary::estimate_corp_recovery_cash_floor(world, c);
            serde_json::json!({
                "receivership_active": c.receivership_active,
                "distress_months": c.distress_months,
                "wages_payable_milli": c.wages_payable.raw(),
                "arrears_milli": arrears.raw(),
                "cash_milli": corp_cash.raw(),
                "recovery_cash_floor_milli": recovery_floor.raw(),
                "active_jobs": c.shipyard_jobs.len(),
            })
        });

    let owner = OwnerId::Polity(polity.id.clone());
    let unfilled_crew: i64 = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == owner && is_warship(s.specs.hull_class))
        .map(|s| s.specs.crew_nominal.saturating_sub(s.crew_assigned) as i64)
        .sum();
    let reserve_and_training: i64 = polity
        .pop_pools
        .values()
        .map(|p| p.naval_reserve_persons + p.training_persons)
        .sum();

    let reserved_bp: i64 = if polity.is_player_lord {
        world.charter.reserved_labor_bp as i64
    } else {
        2_000
    };
    let protected_bp = (2_500 + reserved_bp).clamp(2_500, 9_500);
    let mut draft_planets_json = Vec::new();
    for (pid, pool) in &polity.pop_pools {
        let operational = world.galaxy.planets.get(pid).is_some_and(|p| {
            p.owner_polity.as_deref() == Some(polity.id.as_str())
                && p.stage == ColonizationStage::Operational
        });
        if !operational {
            continue;
        }
        if let Some(rec) = world.governance.planets.get(pid) {
            if matches!(rec.governance, PlanetGovernance::Revolt { .. }) {
                continue;
            }
            if let PlanetGovernance::FeudalFief { ref house_id, .. } = rec.governance {
                if world
                    .governance
                    .houses
                    .get(house_id)
                    .is_some_and(|h| h.stance != HouseStance::Loyal)
                {
                    continue;
                }
            }
        }
        let total = pool.total_persons();
        let cap =
            ((total as i128 * world.rules_cfg.max_monthly_draft_bp as i128) / 10_000) as i64;
        let rem_cap = cap.saturating_sub(pool.monthly_drafted_persons);
        let floor_civ = ((total as i128 * protected_bp as i128 + 9_999) / 10_000) as i64;
        let avail_civ = pool.civilian_persons.saturating_sub(floor_civ);
        let allowed = rem_cap.min(avail_civ).max(0);
        draft_planets_json.push(serde_json::json!({
            "planet_id": pid,
            "allowed_persons": allowed,
        }));
    }

    let actual_owned_sys_count = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()))
        .count();
    let owned_sys_count = actual_owned_sys_count.max(1);

    let mut small_warships = 0usize;
    let mut cap_warships = 0usize;
    for s in world.assets.ships.values() {
        if s.owner == owner && is_warship(s.specs.hull_class) {
            if s.specs.hull_class.is_small_screen() {
                small_warships += 1;
            } else {
                cap_warships += 1;
            }
        }
    }
    let pending_tender_ships: usize = world
        .contracts
        .tenders
        .values()
        .filter(|t| {
            t.buyer_polity == polity.id
                && t.spec.deadline_day > world.clock.day
                && matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted)
                && (world.clock.day <= t.matching_deadline_day
                    || (t.corp_quote_unit_price.is_some_and(|q| q <= t.spec.price_cap_per_ship)
                        && world.clock.day <= t.matching_deadline_day.saturating_add(3))
                    || (super::contracts::eligible_yard(world, t)
                        && t.npc_anchor.unit_price <= t.spec.price_cap_per_ship
                        && t.npc_anchor.specs.delta_v_milli >= t.spec.min_delta_v_milli
                        && t.npc_anchor.delivery_days_per_ship as u64 * t.spec.quantity as u64
                            <= t.spec.deadline_day - world.clock.day))
        })
        .map(|t| t.spec.quantity as usize)
        .sum();
    let pending_proc_ships: usize = world
        .contracts
        .procurements
        .values()
        .filter(|p| p.buyer_polity == polity.id && p.status == ProcurementStatus::Active)
        .map(|p| {
            p.lots
                .iter()
                .filter(|l| {
                    matches!(
                        l.status,
                        DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction
                    )
                })
                .count()
        })
        .sum();

    let reinf_hops = reinforcement_hops(world, polity, routes);
    let unsettled_owned_habitable = world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.habitable
                && pl.owner_polity.is_none()
                && matches!(
                    pl.stage,
                    ColonizationStage::Claimed | ColonizationStage::Unexplored
                )
                && world
                    .galaxy
                    .systems
                    .get(&pl.system_id)
                    .is_some_and(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()))
        })
        .count();
    let in_progress_colonies_pre = world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.owner_polity.as_ref() == Some(&polity.id)
                && matches!(pl.stage, ColonizationStage::Colony { .. })
        })
        .count();

    let mut claim_candidates_json = Vec::new();
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.is_some() || !sys.surveyed_by.contains(&polity.id) {
            continue;
        }
        let adjacent = sys.neighbors.iter().any(|nbr| {
            world.galaxy.systems.get(nbr).is_some_and(|ns| {
                ns.owner_polity.as_deref() == Some(polity.id.as_str()) && ns.occupied_by.is_none()
            })
        });
        if !adjacent {
            continue;
        }
        let has_hab = sys
            .planet_ids
            .iter()
            .any(|pid| world.galaxy.planets.get(pid).is_some_and(|p| p.habitable));
        claim_candidates_json.push(serde_json::json!({
            "system_id": sys.id,
            "is_contested_frontier": sys.is_contested_frontier,
            "is_chokepoint": sys.is_chokepoint,
            "has_habitable": has_hab,
        }));
    }

    let polity_byte_sum: usize = polity.id.bytes().map(usize::from).sum();
    let sov_ctx = serde_json::json!({
        "treasury_milli": treasury.raw(),
        "spendable_milli": spendable.raw(),
        "public_reserve_milli": pub_res.raw(),
        "at_war": at_war,
        "is_rival": is_rival,
        "host_corp": host_corp_json,
        "unfilled_crew": unfilled_crew,
        "reserve_and_training": reserve_and_training,
        "ai_draft_utilization_bp": weights.ai_draft_utilization_bp,
        "draft_planets": draft_planets_json,
        "training_cost_per_1k_milli": super::military::TRAINING_COST_PER_1K_PERSONS_MILLI,
        "owned_sys_count": owned_sys_count,
        "actual_owned_sys_count": actual_owned_sys_count,
        "lord_ships_per_system_bp": weights.lord_ships_per_system_bp,
        "small_warships": small_warships,
        "cap_warships": cap_warships,
        "pending_ships": pending_tender_ships + pending_proc_ships,
        "has_reinforcement_emergency": reinf_hops.is_some(),
        "in_progress_colonies": in_progress_colonies_pre,
        "unsettled_owned_habitable": unsettled_owned_habitable,
        "cur_month": world.clock.month_index(),
        "polity_byte_sum": polity_byte_sum,
        "rival_expansion_bp": weights.rival_expansion_bp,
        "claim_candidates": claim_candidates_json,
    });

    let sov_plan = crate::v2::policy_host::eval_world_lua_policy(
        world,
        SOV_CORP_AI_SCRIPT,
        "plan_sovereign_monthly_operations",
        &sov_ctx,
    )
    .unwrap_or_default();

    // 1. Host MegaCorp receivership / distress relief
    let sub_milli = sov_plan
        .get("subsidy_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    match sov_plan
        .get("receivership_action")
        .and_then(|v| v.as_str())
        .unwrap_or("none")
    {
        "branch_1" => {
            cmds.push((seat.clone(), SeatCommand::ResolveReceivership { branch: 1 }));
        }
        "branch_3" => {
            if sub_milli > 0 {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SubsidizePlayerCorp {
                        amount: Milli(sub_milli),
                    },
                ));
            }
            cmds.push((seat.clone(), SeatCommand::ResolveReceivership { branch: 3 }));
        }
        "subsidize_only" if sub_milli > 0 => {
            cmds.push((
                seat.clone(),
                SeatCommand::SubsidizePlayerCorp {
                    amount: Milli(sub_milli),
                },
            ));
        }
        _ => {}
    }

    // 2. Crew drafting
    if let (Some(dp_id), Some(persons)) = (
        sov_plan
            .get("draft_planet_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty()),
        sov_plan
            .get("draft_persons")
            .and_then(|v| v.as_i64())
            .filter(|&p| p >= 1_000),
    ) {
        cmds.push((
            seat.clone(),
            SeatCommand::DraftAndTrainCrew {
                planet_id: dp_id.to_string(),
                persons,
            },
        ));
    }
    if let Some(sp_after) = sov_plan
        .get("spendable_after_draft_milli")
        .and_then(|v| v.as_i64())
    {
        spendable = Milli(sp_after.max(0));
    }

    // 3. Naval Procurement (`PublishRfq`)
    let gap = sov_plan
        .get("fleet_gap")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let need_screens = sov_plan
        .get("need_screens")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let need_battleline = sov_plan
        .get("need_battleline")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let savings = super::public_finance::monthly_savings_with_sla(world, polity, sla_upkeep);
    let months = world
        .rules_cfg
        .procurement_horizon_days
        .div_ceil(super::types::DAYS_PER_MONTH_V2 as u32);
    let mut proc_cache = (gap > 0).then(|| PolityProcurementCache::new(world, polity, routes));
    let mut pick_plan = |cash_lim: Milli, g: usize| -> Option<RfqSpec> {
        let cache = proc_cache.as_mut()?;
        if need_screens {
            best_procurement_mode_cached(world, polity, cash_lim, g, true, false, cache)
                .or_else(|| {
                    best_procurement_mode_cached(world, polity, cash_lim, g, false, false, cache)
                })
        } else if need_battleline {
            best_procurement_mode_cached(world, polity, cash_lim, g, false, true, cache)
                .or_else(|| {
                    best_procurement_mode_cached(world, polity, cash_lim, g, false, false, cache)
                })
        } else {
            best_procurement_mode_cached(world, polity, cash_lim, g, false, false, cache)
        }
    };
    let spendable_plan = pick_plan(spendable, gap);
    let formation = spendable_plan.as_ref().map_or(Milli::ZERO, |s| {
        Milli(s.price_cap_per_ship.raw() * gap.min(3) as i64)
    });
    let forecast = formation.max(spendable + Milli(savings.raw().saturating_mul(months as i64)));
    let preferred = if forecast == spendable {
        spendable_plan.clone()
    } else {
        pick_plan(forecast, gap)
    }
    .or_else(|| pick_plan(Milli(i64::MAX), 1.min(gap)));
    let target_order = preferred
        .as_ref()
        .map_or(Milli::ZERO, |s| Milli(s.price_cap_per_ship.raw() * s.quantity as i64));
    if let Some(plan) =
        super::public_finance::payroll_plan_with_sla(world, polity, floor, target_order, sla_upkeep)
    {
        cmds.push((seat.clone(), plan));
    }
    if gap > 0 && pending_tender_ships == 0 {
        let urgent = reinf_hops.is_some();
        let def_credit = if urgent && super::policy::defense_credit(world, &polity.id) {
            super::banking::defense_limit(world, &polity.id)
        } else {
            Milli::ZERO
        };
        let proc_budget = if urgent && def_credit > Milli::ZERO {
            (treasury - pub_res).max(Milli::ZERO) + def_credit
        } else {
            spendable
        };
        let chosen_spec = if proc_budget == spendable {
            spendable_plan
        } else {
            pick_plan(proc_budget, gap)
        };
        if let Some(spec) = chosen_spec {
            let total = Milli(spec.price_cap_per_ship.raw() * spec.quantity as i64);
            let ready = preferred
                .as_ref()
                .is_some_and(|plan| proc_budget >= plan.price_cap_per_ship)
                || spec.quantity as usize == gap.min(3);
            if urgent || ready {
                spendable = (spendable - total).max(Milli::ZERO);
                let mission = if urgent {
                    "紧急增援"
                } else if at_war {
                    "长期部署"
                } else {
                    "本土巡防"
                };
                cmds.push((
                    seat.clone(),
                    SeatCommand::PublishRfq {
                        title: format!(
                            "{} {mission} {:?} · 往返航程与服役成本评估",
                            polity.name, spec.hull_class
                        ),
                        spec,
                    },
                ));
            }
        }
    }

    // 4a. Deep-space survey
    let max_active_surveys = sov_plan
        .get("max_active_surveys")
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as usize;
    let max_new_surveys = sov_plan
        .get("max_new_surveys_per_month")
        .and_then(|v| v.as_u64())
        .unwrap_or(2) as usize;
    let survey_fee_cr = world.data().i64_at(
        "/world/survey_and_galaxy/survey/tiers/standard/base_fee_cr",
        crate::v2::survey::SURVEY_STANDARD_FEE,
    );
    let survey_fee = Milli::from_int(survey_fee_cr);
    if spendable >= survey_fee {
        let active_survey_systems: BTreeSet<String> = world
            .survey_agencies
            .get(&polity.id)
            .map(|ag| ag.orders.iter().map(|o| o.system_id.clone()).collect())
            .unwrap_or_default();
        let max_add = max_active_surveys
            .saturating_sub(active_survey_systems.len())
            .min(max_new_surveys);
        if max_add > 0 {
            let mut survey_targets: Vec<String> = Vec::new();
            for sys in world.galaxy.systems.values() {
                if sys.surveyed_by.contains(&polity.id)
                    || sys.owner_polity.as_deref() == Some(polity.id.as_str())
                    || active_survey_systems.contains(&sys.id)
                {
                    continue;
                }
                let adj_known = sys.neighbors.iter().any(|nbr| {
                    world.galaxy.systems.get(nbr).is_some_and(|ns| {
                        ns.owner_polity.as_deref() == Some(polity.id.as_str())
                            || ns.surveyed_by.contains(&polity.id)
                    })
                });
                if adj_known {
                    survey_targets.push(sys.id.clone());
                }
            }
            survey_targets.sort();
            for sid in survey_targets.into_iter().take(max_add) {
                if spendable < survey_fee {
                    break;
                }
                spendable = spendable.saturating_sub(survey_fee);
                cmds.push((
                    seat.clone(),
                    SeatCommand::SurveySystem {
                        system_id: sid,
                        budget_tier: Some("standard".into()),
                        extra_funding: None,
                    },
                ));
            }
        }
    }

    // 4b. Claim adjacent surveyed neutral system
    let claim_cadence_ok = sov_plan
        .get("claim_cadence_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let claim_min_spend = Milli(
        sov_plan
            .get("claim_min_spendable_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(200_000),
    );
    let claim_cost = Milli(
        sov_plan
            .get("claim_cost_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(150_000),
    );
    let claimed_sys_this_month: Option<String> = if spendable >= claim_min_spend && claim_cadence_ok
    {
        if let Some(sid) = sov_plan
            .get("best_claim_sys_id")
            .and_then(|v| v.as_str())
            .filter(|s| {
                !s.is_empty()
                    && !world
                        .governance
                        .timed_ops
                        .system_claims
                        .iter()
                        .any(|c| c.polity_id == polity.id && c.system_id == *s)
            })
        {
            spendable = spendable.saturating_sub(claim_cost);
            let s = sid.to_string();
            cmds.push((seat.clone(), SeatCommand::ClaimSystem { system_id: s.clone() }));
            Some(s)
        } else {
            None
        }
    } else {
        None
    };

    let domain_stats = crate::v2::planetary::compute_polity_domain_stats(world, &polity.id);
    let owned_houses_count = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity.id)
        .count();

    // 5. Frontier Settlement (`choose_optimal_frontier_settlement_with_bias` in `geopolitical_game_ai.lua`)
    let in_progress_colonies = in_progress_colonies_pre;
    let frontier = world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.owner_polity.as_ref() == Some(&polity.id) && pl.id != polity.capital_planet_id
        })
        .count();
    let has_vacant_operational = world.governance.planets.iter().any(|(pid, rec)| {
        matches!(rec.governance, PlanetGovernance::Vacancy { .. })
            && world.galaxy.planets.get(pid).is_some_and(|p| {
                p.owner_polity.as_ref() == Some(&polity.id)
                    && p.stage == ColonizationStage::Operational
            })
    });

    let col_extra_cap = sov_plan
        .get("colonize_extra_frontier_cap")
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as usize;
    let mut settled_planet_this_month = false;
    if in_progress_colonies < 2 && !has_vacant_operational {
        if let Some(choice) = super::ai_sovereign_game::choose_optimal_frontier_settlement_with_bias(
            world,
            polity,
            sov_routes,
            spendable,
            weights.gov_vs_fief_bias_bp,
        ) {
            let sys_claimed_now =
                claimed_sys_this_month.as_deref() == Some(choice.system_id.as_str());
            let sys_already_owned = world
                .galaxy
                .systems
                .get(&choice.system_id)
                .is_some_and(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()));
            let neutral_expand_ok =
                sys_already_owned || (in_progress_colonies == 0 && claim_cadence_ok);
            if !sys_claimed_now
                && neutral_expand_ok
                && (sys_already_owned || claimed_sys_this_month.is_none())
            {
                if choice.mode == "feudal_fief" {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::SettleSystem {
                            system_id: choice.system_id,
                            mode: choice.mode,
                            planet_id: Some(choice.planet_id),
                            candidate_id: None,
                            local_retention_bp: None,
                            house_id: choice.house_id,
                            house_name: None,
                            due_bp: choice.due_bp,
                        },
                    ));
                    settled_planet_this_month = true;
                } else if !sys_already_owned
                    || (frontier < col_extra_cap && in_progress_colonies == 0)
                {
                    let hops = sov_routes
                        .hops(&polity.capital_system_id, &choice.system_id)
                        .map_or(1, |h| h as u32);
                    let claim_c = if sys_already_owned {
                        Milli::ZERO
                    } else {
                        claim_cost
                    };
                    let outlay = claim_c
                        + Milli::from_int(super::types::PLANET_RECLAMATION_COST_TRADE)
                        + crate::v2::planetary::initial_colony_freight_cost_with_data(&world.data_arc(), hops);
                    if spendable >= outlay {
                        spendable -= outlay;
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SettleSystem {
                                system_id: choice.system_id,
                                mode: choice.mode,
                                planet_id: Some(choice.planet_id),
                                candidate_id: choice.candidate_id,
                                local_retention_bp: choice.local_retention_bp,
                                house_id: None,
                                house_name: None,
                                due_bp: None,
                            },
                        ));
                        settled_planet_this_month = true;
                    }
                }
            }
        }
    }

    let col_base_cost = Milli(
        sov_plan
            .get("colonize_base_cost_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(350_000),
    );
    let col_extra_buf = Milli(
        sov_plan
            .get("colonize_extra_buffer_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(600_000),
    );
    let net_monthly_flow = savings;
    let available_governor = world.governance.candidates.iter().any(|c| {
        polity.last_monthly_tax_revenue > c.expected_salary && net_monthly_flow > c.expected_salary
    });
    let governance_digested = frontier < col_extra_cap
        || (domain_stats.over_domain == 0 && !has_vacant_operational && in_progress_colonies < 2);
    if !settled_planet_this_month
        && spendable >= col_base_cost
        && governance_digested
        && (frontier < col_extra_cap || available_governor)
    {
        let target_planet = world
            .galaxy
            .planets
            .values()
            .find(|pl| {
                pl.habitable
                    && pl.owner_polity.is_none()
                    && matches!(
                        pl.stage,
                        ColonizationStage::Claimed | ColonizationStage::Unexplored
                    )
                    && world.galaxy.systems.get(&pl.system_id).is_some_and(|s| {
                        s.owner_polity.as_deref() == Some(polity.id.as_str())
                            && s.occupied_by.is_none()
                    })
            })
            .map(|pl| pl.id.clone());
        if let Some(pid) = target_planet {
            let hops = routes
                .hops(&polity.capital_system_id, &world.galaxy.planets[&pid].system_id)
                .map_or(1, |h| h as u32);
            let cost = col_base_cost + crate::v2::planetary::initial_colony_freight_cost_with_data(&world.data_arc(), hops);
            let extra_buffer = if frontier >= col_extra_cap {
                col_extra_buf
            } else {
                Milli::ZERO
            };
            if spendable >= cost + extra_buffer {
                spendable -= cost;
                cmds.push((seat.clone(), SeatCommand::ColonizePlanet { planet_id: pid }));
            }
        }
    }

    // 6. Delegate frontier administration
    let del_rich_spend = Milli(
        sov_plan
            .get("delegate_rich_spend_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(200_000),
    );
    let del_rich_sal = Milli(
        sov_plan
            .get("delegate_rich_salary_floor_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(110_000),
    );
    let del_lean_sal = Milli(
        sov_plan
            .get("delegate_lean_salary_floor_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(75_000),
    );
    let del_max_grant = Milli(
        sov_plan
            .get("delegate_max_seed_grant_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(200_000),
    );
    let del_min_pop = sov_plan
        .get("delegate_min_pop")
        .and_then(|v| v.as_i64())
        .unwrap_or(200);
    let del_ret_bp = sov_plan
        .get("delegate_gov_retention_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(2_500) as u16;

    let is_feudal = super::rebellion_regime::polity_regime(world, &polity.id)
        == super::rebellion_regime::RegimeKind::FeudalEmpire;
    let mut enfeoffed_this_month = false;
    let mut local_used_cands: BTreeSet<String> = cmds
        .iter()
        .filter_map(|(_, c)| match c {
            SeatCommand::SettleSystem {
                candidate_id: Some(cid),
                ..
            } => Some(cid.clone()),
            _ => None,
        })
        .collect();
    let mut pol_seed: usize = 0x811c_9dc5;
    for &b in polity.id.as_bytes() {
        pol_seed ^= usize::from(b);
        pol_seed = pol_seed.wrapping_mul(0x0100_0193);
    }
    for (pid, rec) in &world.governance.planets {
        if *pid == polity.capital_planet_id {
            continue;
        }
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity.id.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        if matches!(rec.governance, PlanetGovernance::DirectRule) {
            let need_delegate =
                domain_stats.over_domain > 0 || rec.cached_hops >= weights.lord_enfeoff_min_hops;
            let deficit_direct = rec.last_admin_cost > rec.last_tax_remitted;
            let salary_cap = if spendable >= del_rich_spend {
                rec.last_tax_gross.max(del_rich_sal)
            } else {
                rec.last_tax_gross.max(del_lean_sal)
            };
            let prefer_gov_here = owned_houses_count >= 1
                && rec.cached_hops <= 3
                && weights.gov_vs_fief_bias_bp > 0
                && spendable >= del_rich_spend
                && world
                    .governance
                    .candidates
                    .iter()
                    .any(|c| !local_used_cands.contains(&c.id) && c.expected_salary <= salary_cap);
            let grant = rec
                .last_admin_cost
                .max(Milli::from_int(1))
                .min(del_max_grant)
                .min(spendable.max(Milli::ZERO));
            if is_feudal
                && !enfeoffed_this_month
                && !prefer_gov_here
                && need_delegate
                && pl.population >= del_min_pop
                && (owned_houses_count < 2 || (deficit_direct && owned_houses_count < 4))
                && (grant > Milli::ZERO || deficit_direct)
            {
                enfeoffed_this_month = true;
                spendable -= grant;
                cmds.push((
                    seat.clone(),
                    SeatCommand::EnfeoffNoble {
                        planet_id: pid.clone(),
                        house_name: format!("{}领主府", pl.name),
                        due_bp: crate::v2::governance::DEFAULT_NEW_FIEF_DUE_BP,
                        seed_grant: grant,
                    },
                ));
            } else if need_delegate && !world.governance.candidates.is_empty() {
                let mut eligible: Vec<&crate::v2::types::GovCandidate> = world
                    .governance
                    .candidates
                    .iter()
                    .filter(|c| !local_used_cands.contains(&c.id) && c.expected_salary <= salary_cap)
                    .collect();
                eligible.sort_by(|a, b| {
                    b.ability_bp
                        .cmp(&a.ability_bp)
                        .then_with(|| a.id.cmp(&b.id))
                });
                if !eligible.is_empty() {
                    let pick_idx = pol_seed % eligible.len();
                    let best_cand = eligible[pick_idx];
                    local_used_cands.insert(best_cand.id.clone());
                    cmds.push((
                        seat.clone(),
                        SeatCommand::AppointGovernor {
                            planet_id: pid.clone(),
                            candidate_id: best_cand.id.clone(),
                            local_retention_bp: Some(del_ret_bp),
                        },
                    ));
                }
            }
        }
    }

    // Step 8a (depends on `spendable` / `target_order` / `floor`); Step 7 (`plan_sea_trial_settlements_monthly_lua`)
    // and Step 8b (`plan_polity_geo_and_warfare_month`) execute concurrently as independent Rayon tasks.
    let mut cmds_8a = Vec::new();
    cmds_8a.extend(
        super::ai_sovereign_game::plan_stackelberg_internal_governance(
            world,
            polity,
            geo_eval,
            &mut spendable,
        ),
    );
    cmds_8a.extend(super::ai_sovereign_game::plan_parliament_prime_minister_whip(
        world,
        polity,
        &mut spendable,
    ));
    cmds_8a.extend(
        super::ai_sovereign_game::plan_stationary_bandit_extraction_commands(
            world,
            polity,
            geo_eval,
            target_order,
            floor,
            weights.tariff_protect_ratio_bp,
        ),
    );

    (cmds, cmds_8a)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SovereignLuaStrategy {
    tax_stance: String,
    diplo_stance: String,
    prefer_modernize: bool,
    stim_very_low_priv_cap_bp: i64,
    stim_city_cut_bp: u16,
    relief_city_cut_bp: u16,
    min_city_tax_bp: u16,
    stim_lux_cut_bp: u16,
    min_lux_tax_bp: u16,
    expand_buffer_milli: i64,
    modernize_series_cap_bp: i64,
    modernize_refit_cap_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CorpLuaStrategy {
    target_focus_count: usize,
    should_expand_yards: bool,
    prefer_vendor_licensing: bool,
    expand_buffer_milli: i64,
    lic_buffer_milli: i64,
}

fn evaluate_sovereign_strategy_with_host(
    world: &WorldV2,
    polity: &PolityState,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Option<SovereignLuaStrategy> {
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let treasury_milli = world
        .ledger
        .balance(&AccountId::Polity(polity.id.clone()))
        .raw();
    let private_capital_index_bp = world
        .contracts
        .patent_ecosystem
        .polity_innovation_climate
        .get(&polity.id)
        .map(|c| i64::from(c.private_capital_index_bp))
        .unwrap_or(10_000);
    let top_hegemon_share_bp = geo_eval.max_power_share_bp;
    let own_power_share_bp = geo_eval
        .power_by_polity
        .get(&polity.id)
        .map(|p| p.power_share_bp)
        .unwrap_or(0);

    let mut fatigue_sum: i64 = 0;
    let mut fatigue_cnt: i64 = 0;
    if let Some(pol_state) = super::policy::state_ref(world, &polity.id) {
        for (pl_id, pr) in &pol_state.planets {
            if world
                .galaxy
                .planets
                .get(pl_id)
                .is_some_and(|p| p.owner_polity.as_deref() == Some(polity.id.as_str()))
            {
                fatigue_sum = fatigue_sum.saturating_add(pr.fatigue_bp);
                fatigue_cnt += 1;
            }
        }
    }
    let avg_war_fatigue_bp = if fatigue_cnt > 0 {
        fatigue_sum / fatigue_cnt
    } else {
        0
    };

    let owner = OwnerId::Polity(polity.id.clone());
    let mut age_sum: i64 = 0;
    let mut ship_cnt: i64 = 0;
    for sh in world.assets.ships.values() {
        if sh.owner == owner && is_warship(sh.specs.hull_class) && sh.hp_milli > 0 {
            age_sum = age_sum.saturating_add(i64::from(sh.age_months));
            ship_cnt += 1;
        }
    }
    let avg_fleet_age_months = if ship_cnt > 0 { age_sum / ship_cnt } else { 0 };

    let ctx = serde_json::json!({
        "at_war": at_war,
        "swarm_active": geo_eval.swarm_active,
        "treasury_milli": treasury_milli,
        "private_capital_index_bp": private_capital_index_bp,
        "top_hegemon_share_bp": top_hegemon_share_bp,
        "own_power_share_bp": own_power_share_bp,
        "avg_war_fatigue_bp": avg_war_fatigue_bp,
        "avg_fleet_age_months": avg_fleet_age_months,
    });
    let val = host
        .eval_json_policy(SOV_CORP_AI_SCRIPT, "evaluate_sovereign_strategy", &ctx)
        .ok()??;
    Some(SovereignLuaStrategy {
        tax_stance: val
            .get("tax_stance")
            .and_then(|v| v.as_str())
            .unwrap_or("hold")
            .to_string(),
        diplo_stance: val
            .get("diplo_stance")
            .and_then(|v| v.as_str())
            .unwrap_or("opportunistic_balance")
            .to_string(),
        prefer_modernize: val
            .get("prefer_modernize")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        stim_very_low_priv_cap_bp: val
            .get("stim_very_low_priv_cap_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(8_500),
        stim_city_cut_bp: val
            .get("stim_city_cut_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(300) as u16,
        relief_city_cut_bp: val
            .get("relief_city_cut_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(200) as u16,
        min_city_tax_bp: val
            .get("min_city_tax_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(400) as u16,
        stim_lux_cut_bp: val
            .get("stim_lux_cut_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(400) as u16,
        min_lux_tax_bp: val
            .get("min_lux_tax_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(1_000) as u16,
        expand_buffer_milli: val
            .get("expand_buffer_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(1_200_000),
        modernize_series_cap_bp: val
            .get("modernize_series_cap_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(12_000),
        modernize_refit_cap_bp: val
            .get("modernize_refit_cap_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(30_000),
    })
}

fn evaluate_corp_strategy_with_host(
    world: &WorldV2,
    corp: &CorpState,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Option<CorpLuaStrategy> {
    let cash_milli = world
        .ledger
        .balance(&AccountId::Corp(corp.id.clone()))
        .raw();
    let climate = world
        .contracts
        .patent_ecosystem
        .polity_innovation_climate
        .get(&corp.host_polity_id);
    let private_capital_index_bp = climate
        .map(|c| i64::from(c.private_capital_index_bp))
        .unwrap_or(10_000);
    let corp_forced_broad_rd = climate.is_some_and(|c| c.corp_forced_broad_rd);
    let top_own_gen = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get(&corp.id)
        .and_then(|p| p.frontiers.values().map(|f| i64::from(f.own_gen)).max())
        .unwrap_or(1);
    let month = i64::from(world.clock.month_index());
    let active_backlog_jobs = corp
        .shipyard_jobs
        .iter()
        .filter(|j| !j.is_in_layup_mooring())
        .count() as i64;
    let total_berths: i64 = if corp.assembly_yards.is_empty() {
        i64::from(corp.shipyard_bays.max(1))
    } else {
        corp.assembly_yards
            .values()
            .map(|y| i64::from(y.berths))
            .sum::<i64>()
            .max(1)
    };

    let ctx = serde_json::json!({
        "cash_milli": cash_milli,
        "private_capital_index_bp": private_capital_index_bp,
        "corp_forced_broad_rd": corp_forced_broad_rd,
        "top_own_gen": top_own_gen,
        "month": month,
        "active_backlog_jobs": active_backlog_jobs,
        "total_berths": total_berths,
    });
    let val = host
        .eval_json_policy(SOV_CORP_AI_SCRIPT, "evaluate_corp_strategy", &ctx)
        .ok()??;
    Some(CorpLuaStrategy {
        target_focus_count: val
            .get("target_focus_count")
            .and_then(|v| v.as_i64())
            .unwrap_or(2)
            .clamp(1, 4) as usize,
        should_expand_yards: val
            .get("should_expand_yards")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        prefer_vendor_licensing: val
            .get("prefer_vendor_licensing")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        expand_buffer_milli: val
            .get("expand_buffer_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(2_000_000),
        lic_buffer_milli: val
            .get("lic_buffer_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(1_400_000),
    })
}

fn apply_sovereign_lua_strategy(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    strat: &SovereignLuaStrategy,
    precomputed_sla: Option<Milli>,
    cmds: &mut Vec<(Seat, SeatCommand)>,
) {
    use crate::v2::types::{FirmSector, PollTaxTier};

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };

    match strat.tax_stance.as_str() {
        "stimulate_private_capital" => {
            cmds.retain(|(_, c)| {
                !matches!(
                    c,
                    SeatCommand::SetPollTaxTier { .. }
                        | SeatCommand::SetCityConsumptionTax {
                            planet_id: None,
                            ..
                        }
                        | SeatCommand::SetSectorTax {
                            sector: FirmSector::LuxuryAtelier,
                            planet_id: None,
                            ..
                        }
                ) && !matches!(
                    c,
                    SeatCommand::ProposeParliamentBill { bill_kind, .. } if bill_kind == "tax_reform"
                )
            });

            let priv_cap_bp = world
                .contracts
                .patent_ecosystem
                .polity_innovation_climate
                .get(&polity.id)
                .map(|c| i64::from(c.private_capital_index_bp))
                .unwrap_or(10_000);
            let target_poll = match polity.fiscal.poll_tax_tier {
                PollTaxTier::VeryHigh | PollTaxTier::High | PollTaxTier::Medium => PollTaxTier::Low,
                PollTaxTier::Low if priv_cap_bp < strat.stim_very_low_priv_cap_bp => {
                    PollTaxTier::VeryLow
                }
                other => other,
            };
            if target_poll != polity.fiscal.poll_tax_tier {
                cmds.push((seat.clone(), SeatCommand::SetPollTaxTier { tier: target_poll }));
            }

            let cur_city_bp = polity.fiscal.city_consumption_tax_bp;
            let target_city_bp = cur_city_bp
                .saturating_sub(strat.stim_city_cut_bp)
                .max(strat.min_city_tax_bp)
                .min(cur_city_bp);
            if target_city_bp < cur_city_bp {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetCityConsumptionTax {
                        tax_bp: target_city_bp,
                        planet_id: None,
                    },
                ));
            }

            let cur_lux_bp = polity
                .fiscal
                .sector_tax_bp
                .get(&FirmSector::LuxuryAtelier)
                .copied()
                .unwrap_or_else(|| FirmSector::LuxuryAtelier.default_tax_bp_with_data(world.data()));
            let target_lux_bp = cur_lux_bp
                .saturating_sub(strat.stim_lux_cut_bp)
                .max(strat.min_lux_tax_bp)
                .min(cur_lux_bp);
            if target_lux_bp < cur_lux_bp {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetSectorTax {
                        sector: FirmSector::LuxuryAtelier,
                        tax_bp: target_lux_bp,
                        planet_id: None,
                    },
                ));
            }
        }
        "relief_cut" => {
            cmds.retain(|(_, c)| {
                !matches!(c, SeatCommand::SetPollTaxTier { .. })
                    && !matches!(
                        c,
                        SeatCommand::ProposeParliamentBill { bill_kind, .. } if bill_kind == "tax_reform"
                    )
            });
            let target_poll = match polity.fiscal.poll_tax_tier {
                PollTaxTier::VeryHigh => PollTaxTier::Medium,
                PollTaxTier::High | PollTaxTier::Medium => PollTaxTier::Low,
                other => other,
            };
            if target_poll != polity.fiscal.poll_tax_tier {
                cmds.push((seat.clone(), SeatCommand::SetPollTaxTier { tier: target_poll }));
            }
            let cur_city_bp = polity.fiscal.city_consumption_tax_bp;
            let target_city_bp = cur_city_bp
                .saturating_sub(strat.relief_city_cut_bp)
                .max(strat.min_city_tax_bp)
                .min(cur_city_bp);
            if target_city_bp < cur_city_bp {
                cmds.retain(|(_, c)| {
                    !matches!(
                        c,
                        SeatCommand::SetCityConsumptionTax {
                            planet_id: None,
                            ..
                        }
                    )
                });
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetCityConsumptionTax {
                        tax_bp: target_city_bp,
                        planet_id: None,
                    },
                ));
            }
        }
        "wartime_raise" => {
            let cur_poll_bp = crate::v2::vic3_economy::poll_tax_rate_bp(
                &world.rules_cfg,
                polity.fiscal.poll_tax_tier,
            );
            cmds.retain(|(_, c)| match c {
                SeatCommand::SetPollTaxTier { tier } => {
                    crate::v2::vic3_economy::poll_tax_rate_bp(&world.rules_cfg, *tier)
                        >= cur_poll_bp
                }
                _ => true,
            });
            if super::rebellion_regime::polity_regime(world, &polity.id)
                == super::rebellion_regime::RegimeKind::FeudalEmpire
                && !cmds
                    .iter()
                    .any(|(_, c)| matches!(c, SeatCommand::SetPollTaxTier { .. }))
            {
                let raised = match polity.fiscal.poll_tax_tier {
                    PollTaxTier::VeryLow => PollTaxTier::Low,
                    PollTaxTier::Low => PollTaxTier::Medium,
                    other => other,
                };
                if raised != polity.fiscal.poll_tax_tier {
                    cmds.push((seat.clone(), SeatCommand::SetPollTaxTier { tier: raised }));
                }
            }
        }
        _ => {}
    }

    match strat.diplo_stance.as_str() {
        "pan_galactic_coalition" => {
            cmds.retain(|(_, c)| match c {
                SeatCommand::SetDiplomacy {
                    target_polity,
                    action,
                } if action == "declare_war" => {
                    super::ai_sovereign_game::is_crisis_polity(world, target_polity)
                        || crate::v2::wild_factions::is_wild_faction_polity(target_polity)
                }
                _ => true,
            });
        }
        "contain_hegemon" => {
            if let Some(ref heg_id) = geo_eval.hegemon_polity_id {
                if heg_id != &polity.id {
                    cmds.retain(|(_, c)| match c {
                        SeatCommand::SetDiplomacy {
                            target_polity,
                            action,
                        } if action == "declare_war" => {
                            target_polity == heg_id
                                || super::ai_sovereign_game::is_crisis_polity(world, target_polity)
                                || crate::v2::wild_factions::is_wild_faction_polity(target_polity)
                        }
                        _ => true,
                    });
                }
            }
        }
        "expand_frontier" => {
            let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
            let pub_res = match precomputed_sla {
                Some(sla) => super::public_finance::reserve_with_sla(world, polity, sla),
                None => super::public_finance::reserve(world, polity),
            };
            let min_expand_treasury =
                Milli(weights.lord_treasury_floor_milli) + pub_res + Milli(strat.expand_buffer_milli);
            let in_progress_colonies = world.galaxy.planets.values().any(|pl| {
                pl.owner_polity.as_deref() == Some(polity.id.as_str())
                    && matches!(pl.stage, ColonizationStage::Colony { .. })
            });
            let already_expanding = cmds.iter().any(|(_, c)| {
                matches!(
                    c,
                    SeatCommand::ClaimSystem { .. } | SeatCommand::SettleSystem { .. }
                )
            });
            if !already_expanding && !in_progress_colonies && treasury >= min_expand_treasury {
                let d = world.data();
                let base_sc = d.i64_at("/ai/weights/claim_base_score", 100);
                let cont_b = d.i64_at("/ai/weights/claim_contested_bonus", 180);
                let choke_b = d.i64_at("/ai/weights/claim_chokepoint_bonus", 90);
                let hab_b = d.i64_at("/ai/weights/claim_habitable_bonus", 140);
                let mut best_claim: Option<(i64, String)> = None;
                for sys in world.galaxy.systems.values() {
                    if sys.owner_polity.is_some() || !sys.surveyed_by.contains(&polity.id) {
                        continue;
                    }
                    let adjacent = sys.neighbors.iter().any(|nbr| {
                        world.galaxy.systems.get(nbr).is_some_and(|ns| {
                            ns.owner_polity.as_deref() == Some(polity.id.as_str())
                                && ns.occupied_by.is_none()
                        })
                    });
                    if !adjacent {
                        continue;
                    }
                    let has_hab = sys
                        .planet_ids
                        .iter()
                        .any(|pid| world.galaxy.planets.get(pid).is_some_and(|p| p.habitable));
                    let score = base_sc
                        + if sys.is_contested_frontier { cont_b } else { 0 }
                        + if sys.is_chokepoint { choke_b } else { 0 }
                        + if has_hab { hab_b } else { 0 };
                    if best_claim
                        .as_ref()
                        .is_none_or(|(bs, bid)| score > *bs || (score == *bs && sys.id < *bid))
                    {
                        best_claim = Some((score, sys.id.clone()));
                    }
                }
                if let Some((_, sid)) = best_claim {
                    if !world
                        .governance
                        .timed_ops
                        .system_claims
                        .iter()
                        .any(|c| c.polity_id == polity.id && c.system_id == sid)
                    {
                        cmds.push((seat.clone(), SeatCommand::ClaimSystem { system_id: sid }));
                    }
                }
            }
        }
        _ => {}
    }

    if strat.prefer_modernize {
        let mut active_refit_classes: BTreeSet<HullClass> = BTreeSet::new();
        let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
        let pub_res = match precomputed_sla {
            Some(sla) => super::public_finance::reserve_with_sla(world, polity, sla),
            None => super::public_finance::reserve(world, polity),
        };
        let safe_reserve = Milli(weights.lord_treasury_floor_milli) + pub_res;
        let mut rem_spendable = (treasury - safe_reserve).max(Milli::ZERO);

        for prop in world.contracts.pitch_book.proposals.values() {
            if prop.target_polity_id != polity.id
                || prop.pitch_kind != super::ship_pitch::PitchKind::FleetModernizationRefit
            {
                continue;
            }
            if prop.stage.is_active_open() {
                active_refit_classes.insert(prop.hull_class);
            }
            if !matches!(prop.stage, super::ship_pitch::PitchStage::Pitched)
                || !prop.predicted_specs.valid
                || prop.current_ask_price <= Milli::ZERO
            {
                continue;
            }
            let scale = prop.hull_class.yard_scale();
            let berth_ready = world.corps.get(&prop.corp_id).is_some_and(|c| {
                let berths = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
                let busy = c
                    .shipyard_jobs
                    .iter()
                    .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                    .count() as u32;
                busy < berths
            });
            if !berth_ready || rem_spendable < prop.current_ask_price {
                continue;
            }
            let ref_cap = prop
                .schedule
                .monopoly_series_unit_price
                .mul_bp(strat.modernize_series_cap_bp)
                .max(
                    prop.schedule
                        .modernization_refit_unit_price
                        .mul_bp(strat.modernize_refit_cap_bp),
                );
            let (new_dec, new_price) = if ref_cap == Milli::ZERO || prop.current_ask_price <= ref_cap
            {
                ("approve_prototype", prop.current_ask_price)
            } else {
                ("counter_offer", ref_cap)
            };

            let mut updated_existing = false;
            for (_, cmd) in cmds.iter_mut() {
                if let SeatCommand::ReviewBlueprintPitch {
                    pitch_id,
                    decision,
                    counter_price,
                    overrun_share_bp,
                    reason,
                } = cmd
                {
                    if pitch_id == &prop.id {
                        updated_existing = true;
                        if decision == "reject" {
                            *decision = new_dec.to_string();
                            *counter_price = Some(new_price);
                            *overrun_share_bp = Some(prop.cost_overrun_share_bp);
                            *reason = Some("和平期老龄舰队现代化优先立项".to_string());
                            rem_spendable = rem_spendable.saturating_sub(new_price);
                        }
                        break;
                    }
                }
            }
            if !updated_existing {
                rem_spendable = rem_spendable.saturating_sub(new_price);
                cmds.push((
                    seat.clone(),
                    SeatCommand::ReviewBlueprintPitch {
                        pitch_id: prop.id.clone(),
                        decision: new_dec.to_string(),
                        counter_price: Some(new_price),
                        overrun_share_bp: Some(prop.cost_overrun_share_bp),
                        reason: Some("和平期老龄舰队现代化优先立项".to_string()),
                    },
                ));
            }
        }

        if !active_refit_classes.is_empty() {
            cmds.retain(|(_, c)| match c {
                SeatCommand::PublishRfq { spec, .. } => {
                    !active_refit_classes.contains(&spec.hull_class)
                }
                _ => true,
            });
        }
    }
}

fn apply_corp_lua_strategy(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
    strat: &CorpLuaStrategy,
    precomputed_prm: Option<&(
        super::ai_corp_game::ObservedThreatVector,
        super::ai_corp_game::PrmPlusRegretState,
    )>,
    cmds: &mut Vec<(Seat, SeatCommand)>,
) {
    let target_cnt = strat.target_focus_count.clamp(1, 4);
    let mut active_rd_slugs: BTreeSet<String> = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get(&corp.id)
        .map(|p| {
            p.active_frontiers
                .iter()
                .map(|f| f.as_str().to_string())
                .collect()
        })
        .unwrap_or_default();

    for (_, cmd) in cmds.iter_mut() {
        if let SeatCommand::SetActiveRdFrontiers { frontiers, .. } = cmd {
            if !frontiers.is_empty() && frontiers.len() != target_cnt {
                if frontiers.len() > target_cnt {
                    frontiers.truncate(target_cnt);
                } else {
                    let ranked = super::ai_corp_game::score_corp_comparative_advantage_frontiers_with_prm(
                        world,
                        corp,
                        precomputed_prm,
                    );
                    for (f, sc) in ranked {
                        if frontiers.len() >= target_cnt {
                            break;
                        }
                        if sc <= world.data().i64_at("/ai/prm_and_pricing/prm_regret_config/invalid_specs_utility_bp", i64::MIN) {
                            continue;
                        }
                        let slug = f.as_str().to_string();
                        if !frontiers.contains(&slug) {
                            frontiers.push(slug);
                        }
                    }
                }
            }
            active_rd_slugs = frontiers.iter().cloned().collect();
        }
    }

    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    if strat.should_expand_yards
        && !corp.receivership_active
        && corp.dividend_payable == Milli::ZERO
        && !cmds
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::ExpandAssemblyYard { .. }))
    {
        let exp_buf = Milli(strat.expand_buffer_milli);
        let chosen_scale = crate::v2::types::YardScale::ALL
            .into_iter()
            .filter(|&scale| {
                let cur_berths = corp.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
                let busy_in_scale = corp
                    .shipyard_jobs
                    .iter()
                    .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                    .count();
                let expand_cost = Milli::from_int(scale.expand_capex_trade_with_data(world.data()));
                super::work_orders::pending_berths(world,corp,scale)==0 && cur_berths < scale.max_berths_with_data(world.data())
                    && (busy_in_scale as u32) >= cur_berths.max(1)
                    && corp_cash.raw() >= weights.corp_expand_cash_milli
                    && corp_cash >= expand_cost + exp_buf
            })
            .max_by_key(|&scale| {
                let busy = corp
                    .shipyard_jobs
                    .iter()
                    .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
                    .count();
                let scale_priority: u8 = match scale {
                    crate::v2::types::YardScale::Small => 3,
                    crate::v2::types::YardScale::Medium => 2,
                    crate::v2::types::YardScale::Capital => 1,
                };
                (busy, scale_priority)
            });
        if let Some(scale) = chosen_scale {
            cmds.push((
                Seat::Corp {
                    corp_id: corp.id.clone(),
                },
                SeatCommand::ExpandAssemblyYard { scale },
            ));
        }
    }

    if strat.prefer_vendor_licensing {
        cmds.retain(|(_, c)| {
            !matches!(
                c,
                SeatCommand::AcquireVendorEquity {
                    target_share_bp,
                    ..
                } if *target_share_bp >= 10_000
            )
        });

        let already_licensing = cmds
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::LicenseVendorPatent { .. }));
        if !already_licensing && !corp.receivership_active && corp.dividend_payable == Milli::ZERO {
            let book = &world.contracts.patent_ecosystem;
            let thresholds = crate::v2::patent_ecosystem::resolve_world_rd_gen_thresholds_bp(world);
            let now_month = world.clock.month_index();
            let lic_buf = Milli(strat.lic_buffer_milli);
            let mut best_vendor: Option<(u8, i64, String)> = None;

            for v in book.vendors.values() {
                if active_rd_slugs.contains(v.primary_frontier.as_str()) {
                    continue;
                }
                let already_licensed = book.corp_vendor_licenses.iter().any(|lic| {
                    lic.corp_id == corp.id
                        && lic.vendor_id == v.id
                        && lic.active
                        && lic.remaining_hulls.map_or(true, |r| r > 0)
                });
                if already_licensed {
                    continue;
                }
                let (cur_eff_gen, _, _, _) =
                    book.profile_with_data(world.data(), &corp.id, v.primary_frontier, &thresholds);
                if v.tech_gen <= cur_eff_gen {
                    continue;
                }
                let is_foreign = v.home_polity_id != corp.host_polity_id;
                let at_war = is_foreign
                    && world
                        .polities
                        .get(&corp.host_polity_id)
                        .and_then(|hp| hp.diplomacy.get(&v.home_polity_id))
                        .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
                let corp_owns =
                    v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(corp.id.as_str());
                if !corp_owns && ((v.embargo_foreign && is_foreign) || at_war) {
                    continue;
                }
                let excl_blocked = v.exclusive_licensee_corp.as_deref().is_some_and(|holder| {
                    holder != corp.id && now_month < v.exclusive_until_month
                });
                if excl_blocked {
                    continue;
                }
                let (upfront, _) = v.license_quote_with_data(&world.data_arc(),
                    &corp.id,
                    crate::v2::patent_ecosystem::VendorLicenseMode::PerHull,
                );
                if corp_cash < upfront + lic_buf {
                    continue;
                }
                let gain = v.tech_gen.saturating_sub(cur_eff_gen);
                let cand = (gain, v.figure_of_merit_bp, v.id.clone());
                if best_vendor
                    .as_ref()
                    .is_none_or(|b| (cand.0, cand.1) > (b.0, b.1))
                {
                    best_vendor = Some(cand);
                }
            }

            if let Some((_, _, vendor_id)) = best_vendor {
                cmds.push((
                    Seat::Corp {
                        corp_id: corp.id.clone(),
                    },
                    SeatCommand::LicenseVendorPatent {
                        vendor_id,
                        license_mode: "per_hull".to_string(),
                    },
                ));
            }
        }
    }
}

type MonthlyAiBuckets = (
    super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    BTreeMap<
        String,
        (
            super::ai_corp_game::ObservedThreatVector,
            super::ai_corp_game::PrmPlusRegretState,
        ),
    >,
    BTreeMap<PolityId, Milli>,
    Vec<(String, Vec<(Seat, SeatCommand)>)>,
    Vec<(String, Vec<(Seat, SeatCommand)>)>,
);

fn plan_month_ai_buckets(
    world: &WorldV2,
    weights: &V2AiWeights,
    inline_lua_strategy: bool,
) -> MonthlyAiBuckets {
    let ai_corps: Vec<&CorpState> = world
        .corps
        .values()
        .filter(|c| matches!(c.controller, ControllerKind::Ai { .. }))
        .collect();
    let ai_polities: Vec<&PolityState> = world
        .polities
        .values()
        .filter(|p| {
            !p.defeated
                && !super::ai_sovereign_game::is_crisis_polity(world, &p.id)
                && !crate::v2::wild_factions::is_wild_faction_polity(&p.id)
                && matches!(p.controller, ControllerKind::Ai { .. })
        })
        .collect();

    let mut polities_by_weight = ai_polities.clone();
    polities_by_weight.sort_by(|a, b| {
        let wa = a.fleets.len() + a.pop_pools.len();
        let wb = b.fleets.len() + b.pop_pools.len();
        wb.cmp(&wa).then_with(|| a.id.cmp(&b.id))
    });
    let mut corps_by_weight = ai_corps.clone();
    corps_by_weight.sort_by(|a, b| {
        let wa = a.shipyard_jobs.len() + a.blueprints.len();
        let wb = b.shipyard_jobs.len() + b.blueprints.len();
        wb.cmp(&wa).then_with(|| a.id.cmp(&b.id))
    });

    // Stage 0: Precompute `(routes, geo_eval)`, each AI corp's `(ObservedThreatVector, PrmPlusRegretState)`
    // ONCE, and the single all-polity SLA upkeep map concurrently across Rayon P-cores so corp sub-planners
    // (`CorpPrmDesign`, `CorpOpsAndRfq`, `apply_corp_lua_strategy`) never re-scan ships or re-run Lua PRM+.
    enum MonthlyPrecompTask<'a> {
        RoutesAndGeo,
        CorpPrm(&'a CorpState),
        PolitySla,
    }
    enum MonthlyPrecompOut {
        RoutesAndGeo(
            StaticGalaxyRoutes,
            super::ai_sovereign_game::GeopoliticalSystemEvaluation,
        ),
        CorpPrm(
            String,
            super::ai_corp_game::ObservedThreatVector,
            super::ai_corp_game::PrmPlusRegretState,
        ),
        PolitySla(BTreeMap<PolityId, Milli>),
    }

    let mut precomp_tasks: Vec<MonthlyPrecompTask<'_>> =
        Vec::with_capacity(1 + corps_by_weight.len() + usize::from(!ai_polities.is_empty()));
    precomp_tasks.push(MonthlyPrecompTask::RoutesAndGeo);
    for c in &corps_by_weight {
        precomp_tasks.push(MonthlyPrecompTask::CorpPrm(c));
    }
    if !ai_polities.is_empty() {
        precomp_tasks.push(MonthlyPrecompTask::PolitySla);
    }

    let eval_precomp = |task: &MonthlyPrecompTask<'_>| -> MonthlyPrecompOut {
        match *task {
            MonthlyPrecompTask::RoutesAndGeo => {
                let r = StaticGalaxyRoutes::build(world);
                let g = super::ai_sovereign_game::evaluate_geopolitical_system_with_routes(
                    world, &r.0,
                );
                MonthlyPrecompOut::RoutesAndGeo(r, g)
            }
            MonthlyPrecompTask::CorpPrm(c) => {
                let (threat, prm) =
                    super::ai_corp_game::evaluate_corp_prm_plus_from_world(world, c);
                MonthlyPrecompOut::CorpPrm(c.id.clone(), threat, prm)
            }
            MonthlyPrecompTask::PolitySla => {
                MonthlyPrecompOut::PolitySla(super::public_finance::compute_all_polity_sla_upkeeps(
                    world,
                ))
            }
        }
    };

    let precomp_outs: Vec<MonthlyPrecompOut> = if precomp_tasks.len() >= PAR_MONTHLY_AI_THRESHOLD {
        crate::v2::daily_pool::daily_par_map(&precomp_tasks, eval_precomp)
    } else {
        precomp_tasks.iter().map(eval_precomp).collect()
    };

    let mut routes_geo_opt = None;
    let mut corp_prm_precomp: BTreeMap<
        String,
        (
            super::ai_corp_game::ObservedThreatVector,
            super::ai_corp_game::PrmPlusRegretState,
        ),
    > = BTreeMap::new();
    let mut polity_sla_map: BTreeMap<PolityId, Milli> = BTreeMap::new();
    for out_item in precomp_outs {
        match out_item {
            MonthlyPrecompOut::RoutesAndGeo(r, g) => {
                routes_geo_opt = Some((r, g));
            }
            MonthlyPrecompOut::CorpPrm(cid, threat, prm) => {
                corp_prm_precomp.insert(cid, (threat, prm));
            }
            MonthlyPrecompOut::PolitySla(map) => {
                polity_sla_map = map;
            }
        }
    }
    let (routes, geo_eval) = routes_geo_opt.expect("RoutesAndGeo task always scheduled");

    enum MonthlyAiTask<'a> {
        CorpPrmDesign(&'a CorpState),
        PolityFiscalAndGov(&'a PolityState),
        CorpOpsAndRfq(&'a CorpState),
        PolityGeoAndWarfare(&'a PolityState),
        CorpPitch(&'a CorpState),
        PolitySeaTrial(&'a PolityState),
        PolityLuaStrat(&'a PolityState),
        CorpLuaStrat(&'a CorpState),
        PolityPeacetime(&'a PolityState),
    }
    enum MonthlyAiOut {
        CorpPrmDesign(String, Vec<(Seat, SeatCommand)>),
        CorpOpsAndRfq(String, Vec<(Seat, SeatCommand)>, Vec<(Seat, SeatCommand)>),
        CorpPitch(String, Vec<(Seat, SeatCommand)>),
        PolityFiscalAndGov(String, Vec<(Seat, SeatCommand)>, Vec<(Seat, SeatCommand)>),
        PolitySeaTrial(String, Vec<(Seat, SeatCommand)>),
        PolityGeoAndWarfare(String, Vec<(Seat, SeatCommand)>),
        PolityLuaStrat(String, Option<SovereignLuaStrategy>),
        CorpLuaStrat(String, Option<CorpLuaStrategy>),
        PolityPeacetime(String, Option<super::peacetime_ops::PeacetimeDoctrinePreset>),
    }

    let cap = if inline_lua_strategy {
        ai_polities.len() * 5 + ai_corps.len() * 4
    } else {
        ai_polities.len() * 3 + ai_corps.len() * 3
    };
    let mut tasks: Vec<MonthlyAiTask<'_>> = Vec::with_capacity(cap);
    // Schedule heaviest tasks first (longest-processing-time-first heuristic) so 6 P-cores stay balanced to the end!
    for c in &corps_by_weight {
        tasks.push(MonthlyAiTask::CorpPrmDesign(c));
    }
    for p in &polities_by_weight {
        tasks.push(MonthlyAiTask::PolityFiscalAndGov(p));
    }
    for c in &corps_by_weight {
        tasks.push(MonthlyAiTask::CorpOpsAndRfq(c));
    }
    for p in &polities_by_weight {
        tasks.push(MonthlyAiTask::PolityGeoAndWarfare(p));
    }
    for c in &corps_by_weight {
        tasks.push(MonthlyAiTask::CorpPitch(c));
    }
    for p in &polities_by_weight {
        tasks.push(MonthlyAiTask::PolitySeaTrial(p));
    }
    if inline_lua_strategy {
        for p in &polities_by_weight {
            tasks.push(MonthlyAiTask::PolityLuaStrat(p));
        }
        for c in &corps_by_weight {
            tasks.push(MonthlyAiTask::CorpLuaStrat(c));
        }
        for p in &polities_by_weight {
            tasks.push(MonthlyAiTask::PolityPeacetime(p));
        }
    }

    let eval_task = |task: &MonthlyAiTask<'_>| -> MonthlyAiOut {
        match *task {
            MonthlyAiTask::CorpPrmDesign(c) => MonthlyAiOut::CorpPrmDesign(
                c.id.clone(),
                super::ai_corp_game::plan_corp_prm_plus_ship_design_and_sales_month_with_prm(
                    world,
                    c,
                    corp_prm_precomp.get(&c.id),
                ),
            ),
            MonthlyAiTask::CorpOpsAndRfq(c) => {
                let (head, tail) =
                    plan_corp_ops_and_rfq_split(world, c, weights, corp_prm_precomp.get(&c.id));
                MonthlyAiOut::CorpOpsAndRfq(c.id.clone(), head, tail)
            }
            MonthlyAiTask::CorpPitch(c) => MonthlyAiOut::CorpPitch(
                c.id.clone(),
                super::ship_pitch::plan_corp_pitch_monthly_commands(world, c),
            ),
            MonthlyAiTask::PolityFiscalAndGov(p) => {
                let sla = polity_sla_map.get(&p.id).copied().unwrap_or(Milli::ZERO);
                let (steps_1_6, step_8a) = plan_polity_fiscal_and_gov_split(
                    world,
                    p,
                    weights,
                    &routes,
                    &routes.0,
                    &geo_eval,
                    Some(sla),
                );
                MonthlyAiOut::PolityFiscalAndGov(p.id.clone(), steps_1_6, step_8a)
            }
            MonthlyAiTask::PolitySeaTrial(p) => MonthlyAiOut::PolitySeaTrial(
                p.id.clone(),
                super::ai_sovereign_game::plan_sea_trial_settlements_monthly_lua(
                    world, p, &geo_eval,
                ),
            ),
            MonthlyAiTask::PolityGeoAndWarfare(p) => MonthlyAiOut::PolityGeoAndWarfare(
                p.id.clone(),
                plan_polity_geo_and_warfare_month(world, p, weights, &routes.0, &geo_eval),
            ),
            MonthlyAiTask::PolityLuaStrat(p) => {
                let mut local_host = WorldDataLuaHost::from_world(world);
                MonthlyAiOut::PolityLuaStrat(
                    p.id.clone(),
                    evaluate_sovereign_strategy_with_host(world, p, &geo_eval, &mut local_host),
                )
            }
            MonthlyAiTask::CorpLuaStrat(c) => {
                let mut local_host = WorldDataLuaHost::from_world(world);
                MonthlyAiOut::CorpLuaStrat(
                    c.id.clone(),
                    evaluate_corp_strategy_with_host(world, c, &mut local_host),
                )
            }
            MonthlyAiTask::PolityPeacetime(p) => {
                let mut local_host = WorldDataLuaHost::from_world(world);
                MonthlyAiOut::PolityPeacetime(
                    p.id.clone(),
                    super::peacetime_ops::recommend_peacetime_preset_with_host(
                        world,
                        &p.id,
                        &mut local_host,
                    )
                    .map(|(lua_preset, _)| lua_preset),
                )
            }
        }
    };

    let task_outputs: Vec<MonthlyAiOut> = if tasks.len() >= PAR_MONTHLY_AI_THRESHOLD {
        crate::v2::daily_pool::daily_par_map(&tasks, eval_task)
    } else {
        tasks.iter().map(eval_task).collect()
    };

    let mut corp_ops_map: BTreeMap<String, (Vec<(Seat, SeatCommand)>, Vec<(Seat, SeatCommand)>)> =
        BTreeMap::new();
    let mut corp_prm_map: BTreeMap<String, Vec<(Seat, SeatCommand)>> = BTreeMap::new();
    let mut corp_pitch_map: BTreeMap<String, Vec<(Seat, SeatCommand)>> = BTreeMap::new();
    let mut polity_fiscal_map: BTreeMap<
        String,
        (Vec<(Seat, SeatCommand)>, Vec<(Seat, SeatCommand)>),
    > = BTreeMap::new();
    let mut polity_seatrial_map: BTreeMap<String, Vec<(Seat, SeatCommand)>> = BTreeMap::new();
    let mut polity_geowar_map: BTreeMap<String, Vec<(Seat, SeatCommand)>> = BTreeMap::new();
    let mut polity_strat_map: BTreeMap<String, SovereignLuaStrategy> = BTreeMap::new();
    let mut corp_strat_map: BTreeMap<String, CorpLuaStrategy> = BTreeMap::new();
    let mut polity_peacetime_map: BTreeMap<String, super::peacetime_ops::PeacetimeDoctrinePreset> =
        BTreeMap::new();

    for out_item in task_outputs {
        match out_item {
            MonthlyAiOut::CorpOpsAndRfq(id, head, tail) => {
                corp_ops_map.insert(id, (head, tail));
            }
            MonthlyAiOut::CorpPrmDesign(id, cmds) => {
                corp_prm_map.insert(id, cmds);
            }
            MonthlyAiOut::CorpPitch(id, cmds) => {
                corp_pitch_map.insert(id, cmds);
            }
            MonthlyAiOut::PolityFiscalAndGov(id, s1_6, s8a) => {
                polity_fiscal_map.insert(id, (s1_6, s8a));
            }
            MonthlyAiOut::PolitySeaTrial(id, cmds) => {
                polity_seatrial_map.insert(id, cmds);
            }
            MonthlyAiOut::PolityGeoAndWarfare(id, cmds) => {
                polity_geowar_map.insert(id, cmds);
            }
            MonthlyAiOut::PolityLuaStrat(id, Some(strat)) => {
                polity_strat_map.insert(id, strat);
            }
            MonthlyAiOut::CorpLuaStrat(id, Some(strat)) => {
                corp_strat_map.insert(id, strat);
            }
            MonthlyAiOut::PolityPeacetime(id, Some(preset)) => {
                polity_peacetime_map.insert(id, preset);
            }
            MonthlyAiOut::PolityLuaStrat(_, None)
            | MonthlyAiOut::CorpLuaStrat(_, None)
            | MonthlyAiOut::PolityPeacetime(_, None) => {}
        }
    }

    let mut corp_buckets: Vec<(String, Vec<(Seat, SeatCommand)>)> =
        Vec::with_capacity(ai_corps.len());
    for c in &ai_corps {
        let (mut cmds, tail) = corp_ops_map.remove(&c.id).unwrap_or_default();
        let game_ship_cmds = corp_prm_map.remove(&c.id).unwrap_or_default();
        let already_pitched = game_ship_cmds
            .iter()
            .any(|(_, cmd)| matches!(cmd, SeatCommand::PitchBlueprintToPolity { .. }));
        cmds.extend(game_ship_cmds);
        cmds.extend(tail);
        if !already_pitched {
            if let Some(pitch_cmds) = corp_pitch_map.remove(&c.id) {
                cmds.extend(pitch_cmds);
            }
        }
        if inline_lua_strategy {
            if let Some(strat) = corp_strat_map.get(&c.id) {
                apply_corp_lua_strategy(
                    world,
                    c,
                    weights,
                    strat,
                    corp_prm_precomp.get(&c.id),
                    &mut cmds,
                );
            }
        }
        corp_buckets.push((c.id.clone(), cmds));
    }

    let mut polity_buckets: Vec<(String, Vec<(Seat, SeatCommand)>)> =
        Vec::with_capacity(ai_polities.len());
    for p in &ai_polities {
        let (mut cmds, s8a) = polity_fiscal_map.remove(&p.id).unwrap_or_default();
        if let Some(st) = polity_seatrial_map.remove(&p.id) {
            cmds.extend(st);
        }
        cmds.extend(s8a);
        if let Some(gw) = polity_geowar_map.remove(&p.id) {
            cmds.extend(gw);
        }
        if inline_lua_strategy {
            if let Some(strat) = polity_strat_map.get(&p.id) {
                let sla = polity_sla_map.get(&p.id).copied().unwrap_or(Milli::ZERO);
                apply_sovereign_lua_strategy(
                    world,
                    p,
                    weights,
                    &geo_eval,
                    strat,
                    Some(sla),
                    &mut cmds,
                );
            }
            if let Some(&lua_preset) = polity_peacetime_map.get(&p.id) {
                cmds.retain(|(_, c)| {
                    !matches!(c, SeatCommand::ApplyFleetPeacetimePreset { .. })
                });
                if let Some(pt_cmd) =
                    super::peacetime_ops::plan_ai_lord_peacetime_ops_command_for_preset(
                        world, &p.id, lua_preset,
                    )
                {
                    cmds.push(pt_cmd);
                }
            }
        }
        polity_buckets.push((p.id.clone(), cmds));
    }

    corp_buckets.sort_by(|a, b| a.0.cmp(&b.0));
    polity_buckets.sort_by(|a, b| a.0.cmp(&b.0));
    (
        geo_eval,
        corp_prm_precomp,
        polity_sla_map,
        corp_buckets,
        polity_buckets,
    )
}

fn arbitrate_month_ai_buckets(
    corp_buckets: Vec<(String, Vec<(Seat, SeatCommand)>)>,
    polity_buckets: Vec<(String, Vec<(Seat, SeatCommand)>)>,
) -> Vec<(Seat, SeatCommand)> {
    let mut out = Vec::new();
    let mut used_candidates: BTreeSet<String> = BTreeSet::new();
    let mut proposed_charter_this_month = false;
    for (_, cmds) in corp_buckets {
        out.extend(cmds);
    }
    for (_, cmds) in polity_buckets {
        for (seat, cmd) in cmds {
            match &cmd {
                SeatCommand::AppointGovernor { candidate_id, .. }
                | SeatCommand::SettleSystem {
                    candidate_id: Some(candidate_id),
                    ..
                } => {
                    if !used_candidates.insert(candidate_id.clone()) {
                        continue;
                    }
                }
                SeatCommand::ProposeCharter { .. } => {
                    if proposed_charter_this_month {
                        continue;
                    }
                    proposed_charter_this_month = true;
                }
                _ => {}
            }
            out.push((seat, cmd));
        }
    }
    out
}

/// Monthly strategic planner for AI Lord, AI Corp, and ALL Rival AI Empires.
///
/// Executes per-seat planning AND `sovereign_and_corp_ai.lua` / `peacetime_ops` Lua evaluation
/// concurrently across Rayon workers via each worker thread's resident `WorldDataLuaHost`.
pub fn plan_month_ai(world: &WorldV2, weights: &V2AiWeights) -> Vec<(Seat, SeatCommand)> {
    let (_geo_eval, _corp_prm, _polity_sla, corp_buckets, polity_buckets) =
        plan_month_ai_buckets(world, weights, true);
    arbitrate_month_ai_buckets(corp_buckets, polity_buckets)
}

/// Host-assisted monthly strategic planner (`ai/sovereign_and_corp_ai.lua`).
pub fn plan_month_ai_with_host(
    world: &WorldV2,
    weights: &V2AiWeights,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Vec<(Seat, SeatCommand)> {
    let inline_lua =
        host.supports_parallel_data_lua() && host.data().bundle_hash == world.data_arc().bundle_hash;
    let (geo_eval, corp_prm_precomp, polity_sla_map, mut corp_buckets, mut polity_buckets) =
        plan_month_ai_buckets(world, weights, inline_lua);
    if inline_lua {
        return arbitrate_month_ai_buckets(corp_buckets, polity_buckets);
    }

    for (cid, cmds) in &mut corp_buckets {
        if let Some(corp) = world.corps.get(cid) {
            if let Some(strat) = evaluate_corp_strategy_with_host(world, corp, host) {
                apply_corp_lua_strategy(
                    world,
                    corp,
                    weights,
                    &strat,
                    corp_prm_precomp.get(cid),
                    cmds,
                );
            }
        }
    }

    for (pid, cmds) in &mut polity_buckets {
        if let Some(polity) = world.polities.get(pid) {
            if let Some(strat) =
                evaluate_sovereign_strategy_with_host(world, polity, &geo_eval, host)
            {
                let sla = polity_sla_map.get(pid).copied().unwrap_or(Milli::ZERO);
                apply_sovereign_lua_strategy(
                    world,
                    polity,
                    weights,
                    &geo_eval,
                    &strat,
                    Some(sla),
                    cmds,
                );
            }
            if let Some((lua_preset, _)) =
                super::peacetime_ops::recommend_peacetime_preset_with_host(world, pid, host)
            {
                cmds.retain(|(_, c)| !matches!(c, SeatCommand::ApplyFleetPeacetimePreset { .. }));
                if let Some(pt_cmd) =
                    super::peacetime_ops::plan_ai_lord_peacetime_ops_command_for_preset(
                        world, pid, lua_preset,
                    )
                {
                    cmds.push(pt_cmd);
                }
            }
        }
    }

    arbitrate_month_ai_buckets(corp_buckets, polity_buckets)
}

#[cfg(test)]
mod tests {
    use crate::v2::military::compute_frozen_blueprint_specs;
    use std::collections::BTreeMap;

    use super::*;
    use crate::v2::ledger::{AssetRegistry, Ledger};
    use crate::v2::types::{
        ContractBook, DualMarketState, ExternalTxKind, GalaxyState, GovCandidate, GovernanceBook,
        IdAllocator, ImperialCharter, MapGenReport, MarketBook, NpcShipyardQuote, PlanetGovRecord,
        PlanetNode, PlanetPopPool, RfqTender, SimClock, SystemNode, V2RulesConfig,
        Vic3FiscalPolicy, DAYS_PER_MONTH_V2, V2_SCHEMA_VERSION,
    };

    fn make_ai_world() -> WorldV2 {
        let mut systems = BTreeMap::new();
        let mut planets = BTreeMap::new();
        systems.insert(
            "sys_0".into(),
            SystemNode {
                id: "sys_0".into(),
                name: "天枢".into(),
                x: 1000,
                y: 1000,
                star_class: "G".into(),
                neighbors: vec!["sys_1".into()],
                owner_polity: Some("emp_0".into()),
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 1_000_000,
                starbase_max_hp: 1_000_000,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: 20,
                blockaded_days: 0,
                planet_ids: vec!["pl_0".into()],
                surveyed_by: BTreeSet::new(),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        systems.insert(
            "sys_1".into(),
            SystemNode {
                id: "sys_1".into(),
                name: "新边疆".into(),
                x: 2000,
                y: 1000,
                star_class: "K".into(),
                neighbors: vec!["sys_0".into()],
                owner_polity: None,
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 1_000_000,
                starbase_max_hp: 1_000_000,
                is_chokepoint: true,
                is_contested_frontier: true,
                engagement_width: 16,
                blockaded_days: 0,
                planet_ids: vec!["pl_1".into()],
                surveyed_by: BTreeSet::from(["emp_0".to_string()]),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        planets.insert(
            "pl_0".into(),
            PlanetNode {
                id: "pl_0".into(),
                system_id: "sys_0".into(),
                name: "天枢主星".into(),
                planet_class: "continental".into(),
                habitable: true,
                stage: ColonizationStage::Operational,
                owner_polity: Some("emp_0".into()),
                population: 2_000,
                infra_score_bp: 10_000,
                stability_bp: 8_000,
                happiness_bp: 7_500,
                crime_bp: 200,
                deposits: Vec::new(),
                endowment: Default::default(),
                surface: None,
                dev: Default::default(),
                tax: Default::default(),
            },
        );
        planets.insert(
            "pl_1".into(),
            PlanetNode {
                id: "pl_1".into(),
                system_id: "sys_1".into(),
                name: "边疆宜居星".into(),
                planet_class: "ocean".into(),
                habitable: true,
                stage: ColonizationStage::Unexplored,
                owner_polity: None,
                population: 0,
                infra_score_bp: 10_000,
                stability_bp: 7_500,
                happiness_bp: 7_500,
                crime_bp: 200,
                deposits: Vec::new(),
                endowment: Default::default(),
                surface: None,
                dev: Default::default(),
                tax: Default::default(),
            },
        );

        let mut ledger = Ledger::new();
        ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("emp_0".into()),
                Milli::from_int(5_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        ledger
            .transfer(
                AccountId::External,
                AccountId::Corp("corp_0".into()),
                Milli::from_int(4_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();

        let mut polities = BTreeMap::new();
        let mut pools = BTreeMap::new();
        pools.insert(
            "pl_0".into(),
            PlanetPopPool {
                civilian_persons: 20_000,
                naval_reserve_persons: 200,
                ..Default::default()
            },
        );
        polities.insert(
            "emp_0".into(),
            PolityState {
                id: "emp_0".into(),
                name: "天枢帝国".into(),
                color: "#d4a84f".into(),
                is_player_lord: true,
                controller: ControllerKind::Ai {
                    profile: "balanced".into(),
                },
                capital_system_id: "sys_0".into(),
                capital_planet_id: "pl_0".into(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(8_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: pools,
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::from_int(600),
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::from_int(250),
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        let specs = compute_frozen_blueprint_specs(HullClass::Corvette, 1, 1, 1, 0, "proc_standard");
        let mut blueprints = BTreeMap::new();
        blueprints.insert(
            "bp_corv".into(),
            BlueprintV2 {
                id: "bp_corv".into(),
                owner_corp: "corp_0".into(),
                name: "天隼护卫舰".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 0,
                process_id: "proc_standard".into(),
                slots: Vec::new(),
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: 0,
                patent_id: None,
                specs: specs.clone(),
                built_count: 0,
                created_day: 0,
                block_layout: None,
                block_eval: None,
            },
        );

        let mut corps = BTreeMap::new();
        corps.insert(
            "corp_0".into(),
            CorpState {
                id: "corp_0".into(),
                name: "星铸重工".into(),
                host_polity_id: "emp_0".into(),
                hq_system_id: "sys_0".into(),
                controller: ControllerKind::Ai {
                    profile: "balanced".into(),
                },
                shipyard_bays: 2,
                labor_per_day_per_bay: 40,
                rd_team_capacity: 2,
                rd_projects: Vec::new(),
                unlocked_tags: BTreeSet::new(),
                blueprints,
                factory_jobs: Vec::new(),
                shipyard_jobs: Vec::new(),
                monthly_revenue_acc: Milli::ZERO,
                monthly_state_rev_acc: Milli::ZERO,
                monthly_cogs_acc: Milli::ZERO,
                monthly_rd_acc: Milli::ZERO,
                rd_carryforward: Milli::ZERO,
                infra_build_queue: Vec::new(),
                capex_depreciation: Vec::new(),
                dividend_payable: Milli::ZERO,
                wages_payable: Milli::ZERO,
                distress_months: 0,
                receivership_active: false,
                matching_suspended_until_month: 0,
                filings: Vec::new(),
                total_deliveries: 0,
                cumulative_profit: Milli::ZERO,
                science: Default::default(),
                workshops: crate::v2::corp_industry::init_corp_workshops(),
                workshop_tasks: Vec::new(),
                assembly_yards: crate::v2::corp_industry::init_assembly_yards(),
                unlocked_tooling: BTreeSet::new(),
                overtime_shift: false,
                doctrine: Default::default(),
                branches: Vec::new(),
                convoys: Vec::new(),
                auto_haul_concessions: true,
                mining_assignments: BTreeMap::new(),
                smuggling_level: Default::default(),
                smuggling_heat_bp: 0,
                corp_bonds_issued: Milli::ZERO,
                last_workforce_eff_bp: 10_000,
                tutorial: Default::default(),
            },
        );

        let mut contracts = ContractBook::default();
        contracts.tenders.insert(
            "rfq_1".into(),
            RfqTender {
                id: "rfq_1".into(),
                buyer_polity: "emp_0".into(),
                title: "边防护卫舰招标".into(),
                spec: RfqSpec {
                    hull_class: HullClass::Corvette,
                    quantity: 2,
                    min_armor_milli: specs.armor_milli / 2,
                    min_firepower_milli: specs.firepower_milli / 2,
                    min_delta_v_milli: specs.delta_v_milli / 2,
                    max_crew_nominal: specs.crew_nominal,
                    deadline_day: 90,
                    price_cap_per_ship: specs.estimated_cost.mul_bp(14_000),
                },
                created_day: 0,
                matching_deadline_day: 3,
                corp_quote_unit_price: None,
                corp_quote_blueprint_id: None,
                corp_quote_seller_id: None,
                npc_anchor: NpcShipyardQuote {
                    npc_id: "npc_1".into(),
                    npc_name: "通用船厂".into(),
                    unit_price: specs.estimated_cost.mul_bp(13_000),
                    delivery_days_per_ship: 20,
                    specs,
                },
                is_requisition: false,
                status: RfqStatus::Open,
            },
        );

        let mut governance = GovernanceBook::default();
        governance.planets.insert(
            "pl_0".into(),
            PlanetGovRecord {
                planet_id: "pl_0".into(),
                governance: PlanetGovernance::Vacancy { since_month: 0 },
                cached_hops: 0,
                effective_hops: 0,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );
        governance.candidates.push(GovCandidate {
            id: "cand_1".into(),
            name: "严明远".into(),
            ability_bp: 8_400,
            greed_bp: 1_000,
            trait_hint: "清廉".into(),
            expected_salary: Milli::from_int(25),
        });

        let mut dom_book = MarketBook::default();
        let mut intl_book = MarketBook::default();
        for (res, p) in [("minerals", 2), ("energy", 2), ("alloys", 5)] {
            dom_book.prices.insert(res.into(), Milli::from_int(p));
            intl_book.prices.insert(res.into(), Milli::from_int(p));
            intl_book.base_prices.insert(res.into(), Milli::from_int(p));
        }
        let mut markets = DualMarketState::default();
        markets.domestic.insert("emp_0".into(), dom_book);
        markets.international = intl_book;

        WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: "ai_test".into(),
            map_seed: "seed".into(),
            rng_secret: "secret".into(),
            ids: IdAllocator::new(),
            clock: SimClock {
                day: 12 * DAYS_PER_MONTH_V2,
                start_year: 2200,
            },
            player_polity_id: "emp_0".into(),
            player_corp_id: "corp_0".into(),
            galaxy: GalaxyState {
                systems,
                planets,
                deposits: BTreeMap::new(),
                report: MapGenReport {
                    gen_version: 1,
                    map_seed: "seed".into(),
                    map_hash: "h".into(),
                    system_count: 2,
                    empire_count: 1,
                    attempts: 1,
                    used_fallback: false,
                    intersections: 0,
                    connected: true,
                    gini_bp: 0,
                    max_per_res_spread_bp: 0,
                    chokepoint_count: 1,
                    min_capital_hops: 0,
                    spiral_arms: 4,
                    spiral_base_angle_milli: 0,
                    spiral_twist_milli: 2000,
                },
            },
            ledger,
            assets: AssetRegistry::default(),
            polities,
            corps,
            charter: ImperialCharter::default(),
            governance,
            contracts,
            markets,
            battles: Vec::new(),
            battle_reports: Vec::new(),
            logs: Vec::new(),
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq: 0,
            internal_sim_seq: 0,
            cosmos_genesis_id: "test_ai".into(),
            cosmic_truth: None,
            law_epoch: 1,
            bundle_hash: String::new(),
            script_epoch: 1,
            last_monthly_event_id: None,
            pending_monthly_narrative_briefs: Vec::new(),
            game_over_reason: None,
            daily_lua_calls: 0,
            total_months_settled: 12,
            lord_tutorial: Default::default(),
            survey_agencies: BTreeMap::new(),
            society: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        }
    }

    #[test]
    fn deployment_horizon_responds_to_distance_and_local_emergencies() {
        let mut w = make_ai_world();
        let routes = StaticGalaxyRoutes::build(&w);
        let home = "emp_0";
        let base = w.rules_cfg.procurement_horizon_days;
        assert_eq!(mission_window(&w, &w.polities[home], 1, &routes), base);
        w.polities
            .get_mut(home)
            .unwrap()
            .diplomacy
            .insert("enemy".into(), DiplomaticState::War { war_score_bp: 0 });
        w.galaxy.systems.get_mut("sys_1").unwrap().owner_polity = Some("enemy".into());
        assert_eq!(mission_hops(&w, &w.polities[home], &routes), Some(1));
        let near = mission_window(&w, &w.polities[home], 1, &routes);
        assert!(near > base && mission_window(&w, &w.polities[home], 5, &routes) > near);
        let s = &w.contracts.tenders["rfq_1"].npc_anchor.specs;
        let price = Milli::from_int(1000);
        assert!(mission_value(&w, &w.polities[home], s, price, 1, base / 2, &routes) > 0);
        w.galaxy.systems.get_mut("sys_0").unwrap().blockaded_days = 1;
        assert_eq!(mission_hops(&w, &w.polities[home], &routes), Some(0));
        assert!(mission_window(&w, &w.polities[home], 0, &routes) < base);
        assert_eq!(
            mission_value(&w, &w.polities[home], s, price, 1, base / 2, &routes),
            0
        );
        assert!(mission_value(&w, &w.polities[home], s, price, 1, 10, &routes) > 0);
        w.galaxy.systems.get_mut("sys_0").unwrap().blockaded_days = 0;
        assert_eq!(mission_window(&w, &w.polities[home], 1, &routes), near);
    }

    #[test]
    fn mission_checks_round_trip_speed_and_price_for_the_same_hull() {
        let w = make_ai_world();
        let routes = StaticGalaxyRoutes::build(&w);
        let p = &w.polities["emp_0"];
        let mut ship = w.contracts.tenders["rfq_1"].npc_anchor.specs.clone();
        let score = |s: &crate::v2::types::FrozenShipSpecs, price| {
            mission_value(&w, p, s, Milli::from_int(price), 3, 30, &routes)
        };
        ship.accel_milli = 1000;
        ship.delta_v_milli = 6 * crate::v2::military::HOP_DELTA_V_COST_MILLI - 1;
        assert_eq!(score(&ship, 1000), 0);
        ship.delta_v_milli += 1;
        let slow = score(&ship, 1000);
        assert!(slow > 0);
        ship.accel_milli = 12000;
        assert!(score(&ship, 1000) > slow);
        assert!(score(&ship, 1000) > score(&ship, 2000));
        assert!(best_procurement(&w, p, Milli(1), 1, &routes).is_none());
        assert!(best_procurement(&w, p, Milli::from_int(100000), 0, &routes).is_none());
    }

    #[test]
    fn procurement_ranks_visible_tested_designs_and_respects_the_budget() {
        let mut w = make_ai_world();
        let routes = StaticGalaxyRoutes::build(&w);
        let choose =
            |w: &WorldV2| best_procurement(w, &w.polities["emp_0"], Milli::from_int(10), 1, &routes);
        assert!(choose(&w).is_none());
        crate::v2::catalog::publish(&mut w, "corp_0", "bp_corv", "lord", Milli::from_int(10), 30)
            .unwrap();
        assert_eq!(choose(&w).unwrap().price_cap_per_ship, Milli::from_int(10));
        let d = w.ledger.demos.get_mut("bp_corv").unwrap();
        d.delta_v_milli = crate::v2::military::HOP_DELTA_V_COST_MILLI;
        assert!(choose(&w).is_none());
    }

    #[test]
    fn lord_procurement_ignores_import_duty() {
        let mut w = make_ai_world();
        let routes = StaticGalaxyRoutes::build(&w);
        let plan = |w: &WorldV2| {
            best_procurement(w, &w.polities["emp_0"], Milli::from_int(50000), 2, &routes).unwrap()
        };
        w.rules_cfg.tariff_import_bp = [0; 3];
        let a = plan(&w);
        w.rules_cfg.tariff_import_bp = [9000; 3];
        assert_eq!(
            serde_json::to_value(a).unwrap(),
            serde_json::to_value(plan(&w)).unwrap()
        );
    }

    #[test]
    fn unmatched_advertisement_cannot_force_an_overpriced_npc_award() {
        let mut w = make_ai_world();
        let awards = |w: &WorldV2| {
            react_polity_daily(w, &w.polities["emp_0"])
                .iter()
                .any(|(_, cmd)| matches!(cmd, SeatCommand::AwardRfq { .. }))
        };
        let t = w.contracts.tenders.get_mut("rfq_1").unwrap();
        t.created_day = w.clock.day - 4;
        t.matching_deadline_day = w.clock.day - 1;
        t.spec.deadline_day = w.clock.day + 90;
        t.spec.price_cap_per_ship = Milli::from_int(1000);
        t.npc_anchor.unit_price = Milli::from_int(1001);
        assert!(!awards(&w));
        w.contracts.tenders.get_mut("rfq_1").unwrap().npc_anchor.unit_price = Milli::from_int(1000);
        assert!(!awards(&w));
    }

    #[test]
    fn ai_keeps_operating_reserve_and_rejects_unfunded_governor() {
        let mut w = make_ai_world();
        let t = w.contracts.tenders.get_mut("rfq_1").unwrap();
        t.created_day = w.clock.day - 4;
        t.matching_deadline_day = w.clock.day - 1;
        t.spec.deadline_day = w.clock.day + 90;
        t.spec.price_cap_per_ship = Milli::from_int(1000);
        t.npc_anchor.unit_price = Milli::from_int(1000);
        let polity = w.polities.get_mut("emp_0").unwrap();
        polity.last_monthly_expense = polity.last_monthly_tax_revenue;
        let treasury = AccountId::Polity("emp_0".into());
        let balance = w.ledger.balance(&treasury);
        w.ledger
            .transfer(
                treasury,
                AccountId::Households("emp_0".into()),
                balance - Milli::from_int(1100),
                "previous commitments",
                None,
            )
            .unwrap();
        let commands = react_polity_daily(&w, &w.polities["emp_0"]);
        assert!(!commands.iter().any(|(_, cmd)| matches!(
            cmd,
            SeatCommand::AppointGovernor { .. } | SeatCommand::AwardRfq { .. }
        )));
    }

    #[test]
    fn daily_and_monthly_parallel_ai_emit_valid_deterministic_commands() {
        let mut w = make_ai_world();
        w.contracts.tenders.get_mut("rfq_1").unwrap().matching_deadline_day = w.clock.day + 3;

        let bids = |w: &WorldV2| {
            react_daily(w)
                .iter()
                .any(|(_, c)| matches!(c, SeatCommand::SubmitRfqQuote { .. }))
        };
        w.contracts.tenders.get_mut("rfq_1").unwrap().spec.deadline_day =
            w.clock.day + crate::v2::types::DAYS_PER_MONTH_V2;
        assert!(!bids(&w));
        w.contracts.tenders.get_mut("rfq_1").unwrap().spec.deadline_day = w.clock.day + 420;
        assert!(bids(&w));
        for res in w.corps["corp_0"].blueprints["bp_corv"]
            .specs
            .material_bom
            .keys()
        {
            use crate::v2::types::{ItemKey, LocationId};
            w.assets
                .add_stock(
                    OwnerId::Market("emp_0".into()),
                    LocationId::System("sys_0".into()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(10000),
                )
                .unwrap();
        }
        let daily1 = react_daily(&w);
        let daily2 = react_daily(&w);
        assert_eq!(
            serde_json::to_string(&daily1).unwrap(),
            serde_json::to_string(&daily2).unwrap()
        );
        assert!(daily1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::SubmitRfqQuote { .. })));
        assert!(daily1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::AppointGovernor { .. })));
        for (seat, cmd) in &daily1 {
            assert!(cmd.allowed_for(seat));
        }
        assert_eq!(w.daily_lua_calls, 0);

        let weights = V2AiWeights::default();
        let monthly1 = plan_month_ai(&w, &weights);
        let monthly2 = plan_month_ai(&w, &weights);
        assert_eq!(
            serde_json::to_string(&monthly1).unwrap(),
            serde_json::to_string(&monthly2).unwrap()
        );
        assert!(monthly1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::ClaimSystem { .. })));
        assert!(monthly1.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SaveBlueprint {
                hull_class: HullClass::Cruiser,
                ..
            }
        )));
        for (seat, cmd) in &monthly1 {
            assert!(cmd.allowed_for(seat));
        }
    }

    #[test]
    fn day1_emergency_enables_defense_credit_and_prevents_11_hop_zero_fuel_march() {
        let mut w = make_ai_world();
        w.galaxy.systems.get_mut("sys_1").unwrap().owner_polity = Some("emp_0".into());
        w.galaxy.systems.get_mut("sys_1").unwrap().neighbors = vec!["sys_0".into(), "sys_2".into()];
        for i in 2..=11usize {
            let mut nbrs = vec![format!("sys_{}", i - 1)];
            if i < 11 {
                nbrs.push(format!("sys_{}", i + 1));
            }
            w.galaxy.systems.insert(
                format!("sys_{i}"),
                SystemNode {
                    id: format!("sys_{i}"),
                    name: format!("星系{i}"),
                    x: (1000 + i * 500) as i32,
                    y: 1000,
                    star_class: "G".into(),
                    neighbors: nbrs,
                    owner_polity: if i == 11 { Some("emp_1".into()) } else { None },
                    occupied_by: None,
                    orbital_control_by: None,
                    starbase_hp: 1_000_000,
                    starbase_max_hp: 1_000_000,
                    is_chokepoint: false,
                    is_contested_frontier: false,
                    engagement_width: 16,
                    blockaded_days: 0,
                    planet_ids: if i == 11 { vec!["pl_11".into()] } else { Vec::new() },
                    surveyed_by: BTreeSet::new(),
                    partial_survey_stage_by: BTreeMap::new(),
                },
            );
        }
        let mut rival_cap = w.galaxy.planets["pl_0"].clone();
        rival_cap.id = "pl_11".into();
        rival_cap.system_id = "sys_11".into();
        rival_cap.owner_polity = Some("emp_1".into());
        w.galaxy.planets.insert("pl_11".into(), rival_cap);

        let mut rival = w.polities["emp_0"].clone();
        rival.id = "emp_1".into();
        rival.name = "远境帝国".into();
        rival.is_player_lord = false;
        rival.capital_system_id = "sys_11".into();
        rival.capital_planet_id = "pl_11".into();
        w.polities.insert("emp_1".into(), rival);

        let specs = w.corps["corp_0"].blueprints["bp_corv"].specs.clone();
        w.assets
            .register_ship(crate::v2::types::ShipInstance {
                id: "sh_home_1".into(),
                name: "天枢一号".into(),
                owner: OwnerId::Polity("emp_0".into()),
                blueprint_id: "bp_corv".into(),
                specs: specs.clone(),
                hp_milli: specs.max_hp_milli,
                crew_assigned: specs.crew_nominal,
                training_bp: 10_000,
                remaining_dv_milli: specs.delta_v_milli,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: crate::v2::types::LocationId::System("sys_0".into()),
                fleet_id: Some("flt_home".into()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();
        w.polities.get_mut("emp_0").unwrap().fleets.insert(
            "flt_home".into(),
            crate::v2::types::FleetV2 {
                id: "flt_home".into(),
                name: "主力舰队".into(),
                owner_polity: "emp_0".into(),
                owner_house: None,
                system_id: "sys_0".into(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: vec!["sh_home_1".to_string()],
                doctrine: crate::v2::types::FleetDoctrine::BattleLine,
                retreat_threshold_bp: 2_500,
            },
        );

        crate::v2::military::set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();
        let cmds_distant = react_polity_daily(&w, &w.polities["emp_0"]);
        assert!(
            !cmds_distant.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::MoveFleet { destination, .. } if destination == "sys_11"
            )),
            "Fleet must NOT launch an 11-hop out-of-range suicide march to enemy capital: {cmds_distant:?}"
        );
        assert!(
            cmds_distant.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::MoveFleet { destination, .. } if destination == "sys_1"
            )),
            "Fleet should stage forward to reachable friendly border port sys_1: {cmds_distant:?}"
        );

        w.galaxy.systems.get_mut("sys_1").unwrap().blockaded_days = 1;
        let cmds_raid = react_polity_daily(&w, &w.polities["emp_0"]);
        assert!(
            cmds_raid.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetEconomicPolicy {
                    mode,
                    defense_credit: true,
                    ..
                } if mode == "war"
            )),
            "Day-1 homeland threat must immediately schedule war economic policy + defense_credit: {cmds_raid:?}"
        );
    }

    #[test]
    fn defender_counter_offensive_switches_war_goal_and_high_fatigue_offers_peace() {
        let mut w = make_ai_world();
        w.galaxy.systems.get_mut("sys_1").unwrap().owner_polity = Some("emp_1".into());
        w.galaxy.systems.get_mut("sys_1").unwrap().neighbors = vec!["sys_0".into(), "sys_2".into()];
        w.galaxy.systems.insert(
            "sys_2".into(),
            SystemNode {
                id: "sys_2".into(),
                name: "敌都".into(),
                x: 3000,
                y: 1000,
                star_class: "G".into(),
                neighbors: vec!["sys_1".into()],
                owner_polity: Some("emp_1".into()),
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 1_000_000,
                starbase_max_hp: 1_000_000,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: 16,
                blockaded_days: 0,
                planet_ids: vec!["pl_1".into()],
                surveyed_by: BTreeSet::from(["emp_0".to_string()]),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        w.galaxy.systems.get_mut("sys_1").unwrap().planet_ids.clear();
        w.galaxy.planets.get_mut("pl_1").unwrap().system_id = "sys_2".into();
        w.galaxy.planets.get_mut("pl_1").unwrap().owner_polity = Some("emp_1".into());
        w.galaxy.planets.get_mut("pl_1").unwrap().stage = ColonizationStage::Operational;

        let mut rival = w.polities["emp_0"].clone();
        rival.id = "emp_1".into();
        rival.is_player_lord = false;
        rival.capital_system_id = "sys_2".into();
        rival.capital_planet_id = "pl_1".into();
        w.polities.insert("emp_1".into(), rival);

        crate::v2::military::set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();
        w.clock.day += 15;
        w.galaxy.systems.get_mut("sys_1").unwrap().occupied_by = Some("emp_0".into());

        let cruiser_specs =
            compute_frozen_blueprint_specs(HullClass::Cruiser, 2, 2, 2, 0, "proc_standard");
        w.assets
            .register_ship(crate::v2::types::ShipInstance {
                id: "sh_cr_1".into(),
                name: "天枢巡洋舰".into(),
                owner: OwnerId::Polity("emp_0".into()),
                blueprint_id: "bp_corv".into(),
                specs: cruiser_specs.clone(),
                hp_milli: cruiser_specs.max_hp_milli,
                crew_assigned: cruiser_specs.crew_nominal,
                training_bp: 10_000,
                remaining_dv_milli: cruiser_specs.delta_v_milli,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: crate::v2::types::LocationId::System("sys_1".into()),
                fleet_id: Some("flt_counter".into()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();
        w.polities.get_mut("emp_0").unwrap().fleets.insert(
            "flt_counter".into(),
            crate::v2::types::FleetV2 {
                id: "flt_counter".into(),
                name: "反攻舰队".into(),
                owner_polity: "emp_0".into(),
                owner_house: None,
                system_id: "sys_1".into(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: vec!["sh_cr_1".to_string()],
                doctrine: crate::v2::types::FleetDoctrine::BattleLine,
                retreat_threshold_bp: 2_500,
            },
        );
        w.ledger
            .mobilization
            .entry("emp_0".into())
            .or_default()
            .policy
            .sentiment
            .current = Some(6_500);

        let weights = V2AiWeights::default();
        let cmds = plan_polity_month(&w, &w.polities["emp_0"], &weights);
        assert!(
            cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetWarGoal {
                    target_polity,
                    goal: crate::v2::types::WarGoal::Annex,
                } if target_polity == "emp_1"
            )),
            "Victorious counter-offensive defender must upgrade war goal to Annex: {cmds:?}"
        );
        crate::v2::military::set_war_goal(
            &mut w,
            "emp_0",
            "emp_1",
            crate::v2::types::WarGoal::Annex,
        )
        .unwrap();

        w.ledger
            .mobilization
            .entry("emp_0".into())
            .or_default()
            .policy
            .planets
            .entry("pl_0".into())
            .or_default()
            .fatigue_bp = 8_700;
        let cmds2 = plan_polity_month(&w, &w.polities["emp_0"], &weights);
        assert!(
            !cmds2
                .iter()
                .any(|(_, c)| matches!(c, SeatCommand::SetWarGoal { .. })),
            "Must not re-emit SetWarGoal after switching once"
        );
        assert!(
            cmds2.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetDiplomacy { target_polity, action }
                    if target_polity == "emp_1" && action == "offer_peace"
            )),
            "Extreme war fatigue (>=8500bp) with secure homeland must offer peace: {cmds2:?}"
        );
    }

    #[test]
    fn colonization_unstalls_past_four_planets_and_settles_funded_capital_fiefs() {
        let mut w = make_ai_world();
        w.governance.planets.get_mut("pl_0").unwrap().governance = PlanetGovernance::DirectRule;
        w.polities.get_mut("emp_0").unwrap().last_monthly_tax_revenue = Milli::from_int(420);
        w.polities.get_mut("emp_0").unwrap().last_monthly_expense = Milli::from_int(120);
        for k in 2..=5 {
            let mut fp = w.galaxy.planets["pl_0"].clone();
            fp.id = format!("pl_owned_{k}");
            fp.owner_polity = Some("emp_0".into());
            fp.stage = ColonizationStage::Operational;
            let mut gov_rec = w.governance.planets["pl_0"].clone();
            gov_rec.planet_id = fp.id.clone();
            gov_rec.governance = PlanetGovernance::AppointedGov {
                gov_id: format!("gov_test_{k}"),
                salary: Milli::from_int(30),
                local_retention_bp: 5_000,
            };
            w.governance.planets.insert(fp.id.clone(), gov_rec);
            w.galaxy.planets.insert(fp.id.clone(), fp);
        }
        w.galaxy.systems.get_mut("sys_1").unwrap().owner_polity = Some("emp_0".into());
        w.galaxy.planets.get_mut("pl_1").unwrap().stage = ColonizationStage::Claimed;
        let mut pl6 = w.galaxy.planets["pl_1"].clone();
        pl6.id = "pl_6".into();
        pl6.system_id = "sys_0".into();
        w.galaxy
            .systems
            .get_mut("sys_0")
            .unwrap()
            .planet_ids
            .push("pl_6".into());
        w.galaxy.planets.insert("pl_6".into(), pl6);

        w.ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("emp_0".into()),
                Milli::from_int(2_000),
                "seed_treasury",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        w.ledger
            .exchange
            .families
            .insert("family_test_1".into(), "星澜世家".into());
        w.ledger
            .transfer(
                AccountId::External,
                AccountId::NobleHouse("family_test_1".into()),
                Milli::from_int(1_200),
                "seed_family",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();

        let weights = V2AiWeights::default();
        let cmds = plan_polity_month(&w, &w.polities["emp_0"], &weights);
        let fief_cmd = cmds
            .iter()
            .find(|(_, c)| {
                matches!(
                    c,
                    SeatCommand::SettleSystem { mode, house_id: Some(hid), .. }
                        if mode == "feudal_fief" && hid == "family_test_1"
                )
            })
            .cloned();
        assert!(
            fief_cmd.is_some(),
            "Full direct domain + funded unlanded capital family must emit SettleSystem(feudal_fief): {cmds:?}"
        );
        let (seat, cmd) = fief_cmd.unwrap();
        let room_id = w.room_id.clone();
        let res = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id,
                server_seq: 1,
                seat,
                nonce: 1,
                target_day: None,
                cmd,
            },
        );
        assert!(
            res.ok,
            "SettleSystem(feudal_fief) must execute cleanly: {}",
            res.message
        );

        let cmds2 = plan_polity_month(&w, &w.polities["emp_0"], &weights);
        assert!(
            cmds2.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::ColonizePlanet { planet_id } if planet_id == "pl_1"
            )),
            "Flow-vs-flow governor check must allow ColonizePlanet past 4 frontier worlds: {cmds2:?}"
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn plan_month_ai_with_host_stimulates_private_capital_tax_cuts_and_matches_null_host() {
        let mut w = make_ai_world();
        w.ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("emp_0".into()),
                Milli::from_int(3_500),
                "seed_healthy_treasury",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        w.polities.get_mut("emp_0").unwrap().fiscal.poll_tax_tier =
            crate::v2::types::PollTaxTier::High;
        w.polities
            .get_mut("emp_0")
            .unwrap()
            .fiscal
            .city_consumption_tax_bp = 1_200;
        w.contracts
            .patent_ecosystem
            .polity_innovation_climate
            .insert(
                "emp_0".into(),
                crate::v2::patent_ecosystem::PolityPrivateInnovationClimate {
                    polity_id: "emp_0".into(),
                    effective_tax_bp: 2_600,
                    social_development_bp: 9_000,
                    basic_science_foundation_bp: 5_000,
                    private_capital_index_bp: 7_400,
                    private_rd_efficiency_bp: 8_500,
                    neglect_margin_bonus_bp: 2_200,
                    monopoly_neglected_frontiers: Vec::new(),
                    last_month_venture_inflow: Milli::ZERO,
                    cumulative_venture_inflow: Milli::ZERO,
                    corp_forced_broad_rd: true,
                },
            );

        let weights = V2AiWeights::default();

        // `plan_month_ai` routes through `WorldDataLuaHost` (`world.data_arc()`), so it MUST
        // match `V2LuaPolicyHost` bit-for-bit (never bypassing Lua!).
        let mut lua_host = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        let baseline = plan_month_ai(&w, &weights);
        let with_lua = plan_month_ai_with_host(&w, &weights, &mut lua_host);
        assert_eq!(
            serde_json::to_string(&baseline).unwrap(),
            serde_json::to_string(&with_lua).unwrap(),
            "plan_month_ai must route through WorldDataLuaHost and match V2LuaPolicyHost bit-for-bit!"
        );

        let mut null_host = crate::v2::policy_host::NullPolicyHost::official_base();
        let with_null = plan_month_ai_with_host(&w, &weights, &mut null_host);
        assert_ne!(
            serde_json::to_string(&with_lua).unwrap(),
            serde_json::to_string(&with_null).unwrap()
        );

        assert!(
            baseline.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetPollTaxTier {
                    tier: crate::v2::types::PollTaxTier::Low
                        | crate::v2::types::PollTaxTier::VeryLow
                }
            )),
            "Lua sovereign strategy must cut poll tax when peacetime private capital is low and treasury is healthy: {baseline:?}"
        );
        assert!(
            baseline.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetCityConsumptionTax { tax_bp, planet_id: None } if *tax_bp < 1_200
            )),
            "Lua sovereign strategy must cut city consumption tax under stimulate_private_capital: {baseline:?}"
        );
    }

    #[test]
    fn daily_rfq_bid_multipliers_reflect_layer1_rfq_pricing_and_markup_weight_with_zero_lua() {
        let mut w = make_ai_world();
        let mut weights = V2AiWeights::from_data(&w.data().ai_weights);

        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&w, &weights, false, false, false),
            (11_800, 10_800)
        );
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&w, &weights, true, true, false),
            (13_900, 10_800)
        );
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&w, &weights, false, false, true),
            (11_200, 10_800)
        );
        weights.corp_rfq_markup_bp += 500;
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&w, &weights, false, false, false),
            (12_300, 10_800)
        );
        assert_eq!(w.daily_lua_calls, 0);

        #[cfg(feature = "lua-runtime")]
        {
            use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};

            let base_data = w.data_arc();
            let mut custom = (*base_data).clone();
            custom.bundle_hash = format!("{}-baked-rfq-override", custom.bundle_hash);
            custom.prm_and_pricing.rfq_pricing.min_margin_bp = 1_100;
            *custom
                .merged_json_root
                .pointer_mut("/ai/prm_and_pricing/rfq_pricing/min_margin_bp")
                .unwrap() = serde_json::json!(1_100);
            custom.ai_weights.corp_rfq_markup_bp = 13_000;
            *custom
                .merged_json_root
                .pointer_mut("/ai/weights/baseline_corp_rfq_markup_bp")
                .unwrap() = serde_json::json!(13_000);

            let custom_arc = Arc::new(custom);
            let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
            w.bundle_hash = custom_arc.bundle_hash.clone();
            w.bind_runtime(custom_arc, host.luts());

            let custom_weights = V2AiWeights::from_data(&w.data().ai_weights);
            assert_eq!(
                compute_daily_rfq_bid_multipliers_bp(&w, &custom_weights, false, false, false),
                (11_800, 11_100)
            );
            assert_eq!(w.daily_lua_calls, 0);
        }
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn sovereign_and_corp_ai_lua_hot_reload_wires_rfq_margin_and_sea_trial_settlement_live() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use crate::v2::ship_pitch::{
            compute_program_build_schedule, BlueprintPitchProposal, PitchKind, PitchStage,
            SeaTrialOutcome,
        };

        let mut w = make_ai_world();
        w.contracts.tenders.get_mut("rfq_1").unwrap().matching_deadline_day = w.clock.day + 3;
        w.contracts.tenders.get_mut("rfq_1").unwrap().spec.deadline_day = w.clock.day + 420;
        for res in w.corps["corp_0"].blueprints["bp_corv"]
            .specs
            .material_bom
            .keys()
        {
            use crate::v2::types::{ItemKey, LocationId};
            w.assets
                .add_stock(
                    OwnerId::Market("emp_0".into()),
                    LocationId::System("sys_0".into()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(10_000),
                )
                .unwrap();
        }

        // Seed a completed sea-trial proposal targeting `emp_0` with `MinorShortfall` (`revision_count == 0`)
        let bp = w.corps["corp_0"].blueprints["bp_corv"].clone();
        let sched = compute_program_build_schedule(
            &w,
            "corp_0",
            "emp_0",
            &bp,
            PitchKind::NewHullProgram,
        );
        w.contracts.pitch_book.proposals.insert(
            "pitch_sea_1".into(),
            BlueprintPitchProposal {
                id: "pitch_sea_1".into(),
                corp_id: "corp_0".into(),
                target_polity_id: "emp_0".into(),
                blueprint_id: bp.id.clone(),
                blueprint_name: bp.name.clone(),
                hull_class: bp.hull_class,
                pitch_kind: PitchKind::NewHullProgram,
                tech_family_key: "corvette_gen1".into(),
                frozen_blueprint: bp.clone(),
                predicted_specs: bp.specs.clone(),
                uncertainty_bp: 800,
                initial_ask_price: sched.monopoly_series_unit_price,
                current_ask_price: sched.monopoly_series_unit_price,
                agreed_prototype_price: Some(sched.monopoly_series_unit_price),
                cost_overrun_share_bp: 5_000,
                negotiation_round: 1,
                stage: PitchStage::SeaTrialCompleted {
                    measured_specs: bp.specs.clone(),
                    real_cost_delta_bp: 400,
                    outcome: SeaTrialOutcome::MinorShortfall,
                },
                schedule: sched.clone(),
                prototype_contract_id: None,
                prototype_job_id: None,
                prototype_ship_id: Some("shp_proto_1".into()),
                progress_tranche_released: true,
                sea_trial_report: None,
                merchant_converted: false,
                bare_hull_core_stage: false,
                pending_revision_directive: None,
                revision_count: 0,
                follow_on_truncated: false,
                bare_hull_sold_to_buyer: None,
                admiralty_notes: Vec::new(),
                created_day: w.clock.day - 30,
                updated_day: w.clock.day,
            },
        );

        let weights = V2AiWeights::default();
        let cmds_before = plan_month_ai(&w, &weights);
        let rfq_price_before = cmds_before
            .iter()
            .find_map(|(_, c)| match c {
                SeatCommand::SubmitRfqQuote {
                    contract_id,
                    unit_price,
                    ..
                } if contract_id == "rfq_1" => Some(*unit_price),
                _ => None,
            })
            .expect("Monthly corp AI must quote open rfq_1 via evaluate_rfq_bid_margin");
        assert!(
            cmds_before.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::RevisePitchDesign {
                    pitch_id,
                    directive,
                    ..
                } if pitch_id == "pitch_sea_1" && directive == "boost_armor_reliability"
            )),
            "Baseline evaluate_sea_trial_settlement_choice must emit RevisePitchDesign on MinorShortfall: {cmds_before:?}"
        );

        // Hot-reload `sovereign_and_corp_ai.lua` WITHOUT recompiling Rust:
        // 1) Increase `evaluate_rfq_bid_margin` price_mult_bp to 13,800 (above NPC undercut 12,740, below cap 14,000);
        // 2) Change `evaluate_sea_trial_settlement_choice` to return `"accept_recalibrated"`!
        let base_data = w.data_arc();
        let mut custom = (*base_data).clone();
        custom.bundle_hash = format!("{}-sov-corp-hot-reload", custom.bundle_hash);
        let orig_lua = custom
            .lua_sources
            .get(SOV_CORP_AI_SCRIPT)
            .expect("sovereign_and_corp_ai.lua must be mounted")
            .clone();
        let orig_lua = orig_lua.trim_end().strip_suffix("return M").unwrap();
        let patched_lua = format!(
            "{orig_lua}\n\
            function M.evaluate_rfq_bid_margin(ctx)\n\
              return {{ margin_bp = 3800, price_mult_bp = 13800, min_no_loss_mult_bp = 10800 }}\n\
            end\n\
            function M.evaluate_sea_trial_settlement_choice(ctx)\n\
              return {{ action = \"accept_recalibrated\", revision_directive = \"\" }}\n\
            end\nreturn M\n"
        );
        custom
            .lua_sources
            .insert(SOV_CORP_AI_SCRIPT.to_string(), patched_lua);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let cmds_after = plan_month_ai(&w, &weights);
        let rfq_price_after = cmds_after
            .iter()
            .find_map(|(_, c)| match c {
                SeatCommand::SubmitRfqQuote {
                    contract_id,
                    unit_price,
                    ..
                } if contract_id == "rfq_1" => Some(*unit_price),
                _ => None,
            })
            .expect("Hot-reloaded monthly corp AI must still quote open rfq_1");
        assert!(
            rfq_price_after > rfq_price_before,
            "Hot-reloaded evaluate_rfq_bid_margin must raise monthly RFQ quote ({rfq_price_before:?} -> {rfq_price_after:?})"
        );
        assert!(
            cmds_after.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SettleSeaTrialCalibration {
                    pitch_id,
                    action,
                } if pitch_id == "pitch_sea_1" && action == "accept_adjusted_budget"
            )),
            "Hot-reloaded evaluate_sea_trial_settlement_choice must switch Lord to SettleSeaTrialCalibration: {cmds_after:?}"
        );
    }
}
