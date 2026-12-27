//! StarCompany V2 Deterministic Parallel AI: Daily Tactical Reactor & Monthly Strategic Planner.
//!
//! Architecture:
//! - Strictly 0 Lua calls inside daily ticks (`react_daily`) and pure integer arithmetic (ZERO `f64`, ZERO `HashMap`).
//! - Multi-core parallel evaluation via `rayon::prelude::*` (`par_iter()` / `rayon::join`) over read-only `&WorldV2`,
//!   followed by deterministic sorted merge -> 100% bit-exact regardless of CPU core count or thread schedule.
//! - Strategic utility weights (`V2AiWeights`) are hot-reloadable from `scripts/ai/v2_ai.lua`.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::milli::Milli;
use crate::v2::military::{compute_frozen_blueprint_specs, is_warship};
use crate::v2::types::{
    AccountId, BlueprintV2, ColonizationStage, ControllerKind, CorpState, DeliveryLotStatus,
    DiplomaticState, HouseStance, HullClass, InstalledPartCondition, LocationId, OwnerId,
    PlanetGovernance, PolityState, ProcurementStatus, RfqSpec, RfqStatus, Seat, SeatCommand,
    WorldV2,
};

// --- [p3-blindbox-century] Precomputed O(1) All-Pairs Static Hyperlane BFS Table ---
/// Precomputed all-pairs shortest-path table over `world.galaxy.systems` (built once per daily/monthly
/// AI pass in `< 15us` for 48–96 systems), producing 100% bit-identical lexicographical tie-breaks
/// to `military::find_system_route(world, from, to, None)` with ZERO per-query heap allocations.
struct StaticGalaxyRoutes(std::sync::Arc<super::ai_sovereign_game::SovereignRouteTable>);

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

/// Hot-reloadable strategic AI weights (overrideable from `scripts/ai/v2_ai.lua`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct V2AiWeights {
    /// Corp RFQ markup in bp above estimated BOM/cost (e.g. 12200 = 1.22x).
    pub corp_rfq_markup_bp: u32,
    /// Max fraction of Corp cash spent per month on raw-material restocking (bp).
    pub corp_restock_cash_bp: u32,
    /// Minimum cash reserve before Corp expands a shipyard bay (raw Milli).
    pub corp_expand_cash_milli: i64,
    /// Target warships per owned system in bp (e.g. 15000 = 1.50 warships/system).
    pub lord_ships_per_system_bp: u32,
    /// Treasury floor reserved before claiming/colonizing/enfeoffing (raw Milli).
    pub lord_treasury_floor_milli: i64,
    /// Minimum hop distance from capital to consider enfeoffing a planet to a noble house.
    pub lord_enfeoff_min_hops: u32,
    /// Minimum hop distance from capital to appoint a bureaucratic governor.
    pub lord_gov_min_hops: u32,
    /// Player Lord AI aggression weight in bp (10000 = baseline).
    pub lord_aggression_bp: u32,
    /// Minimum relative fleet strength ratio (bp) required before AI declares war (e.g. 13500 = 1.35x).
    pub war_strength_ratio_bp: u32,
    /// Rival AI Empire aggression weight in bp.
    pub rival_aggression_bp: u32,
    /// Rival AI Empire expansion preference in bp.
    pub rival_expansion_bp: u32,
    /// Raise import tariff to Protect when `dom_price * 10000 < intl_price * tariff_protect_ratio_bp`.
    pub tariff_protect_ratio_bp: u32,
    /// Fraction of monthly draft cap an AI polity utilizes when short on crew (bp).
    pub ai_draft_utilization_bp: u32,
    /// Cash reserve floor (Milli) below which AI Corp pauses R&D payroll.
    #[serde(default = "default_corp_rd_pause_cash_milli")]
    pub corp_rd_pause_cash_milli: i64,
    /// Cash reserve threshold (Milli) above which AI Corp funds full specialized R&D intensity.
    #[serde(default = "default_corp_rd_full_cash_milli")]
    pub corp_rd_full_cash_milli: i64,
    /// Sovereign valuation bias (bp) favoring bureaucratic appointed governors on core/mid-ring worlds (`hops <= 3`).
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

/// Choose the cheaper purchasing market (`"domestic"` vs `"international"`) and landed unit price
/// for `corp`'s host polity, accounting for Vic3 import tariffs and shipping.
#[allow(dead_code)]
fn cheapest_buy_market(world: &WorldV2, polity_id: &str, resource_id: &str) -> (&'static str, Milli) {
    let base = world
        .markets
        .international
        .base_prices
        .get(resource_id)
        .copied()
        .unwrap_or(Milli::from_int(3));
    let dom = world
        .markets
        .domestic
        .get(polity_id)
        .and_then(|b| b.prices.get(resource_id).copied())
        .unwrap_or(base);
    let intl = world
        .markets
        .international
        .prices
        .get(resource_id)
        .copied()
        .unwrap_or(base);
    let (imp_bp, imp_embargo) = world
        .polities
        .get(polity_id)
        .and_then(|p| p.fiscal.tariffs.get(resource_id))
        .map(|t| (t.import_bp as i64, t.import_embargo))
        .unwrap_or((1_000, false));
    if imp_embargo || crate::v2::vic3_economy::open_market_partners(world, polity_id).is_empty() {
        return ("domestic", dom);
    }
    let _ = (intl, imp_bp);
    let (intl_landed, _, _) =
        crate::v2::vic3_economy::effective_import_quote(world, polity_id, resource_id);
    if dom <= intl_landed {
        ("domestic", dom)
    } else {
        ("international", intl_landed)
    }
}

/// Estimate total operational warship combat power of a polity (pure integer).
#[allow(dead_code)]
fn polity_warship_power(world: &WorldV2, polity_id: &str) -> i64 {
    let owner = OwnerId::Polity(polity_id.to_string());
    let mut power: i64 = 0;
    for ship in world.assets.ships.values() {
        if ship.owner == owner && is_warship(ship.specs.hull_class) && ship.hp_milli > 0 {
            let crew_factor_bp = if ship.crew_assigned < ship.specs.crew_min {
                2_000
            } else if ship.specs.crew_nominal > 0 {
                ((ship.crew_assigned.min(ship.specs.crew_nominal) as i64) * 10_000)
                    / (ship.specs.crew_nominal as i64)
            } else {
                10_000
            };
            let base = ship.specs.firepower_milli + ship.specs.max_hp_milli / 5;
            power += ((base as i128 * crew_factor_bp as i128) / 10_000) as i64;
        }
    }
    power
}

/// Check whether two polities share at least one direct hyperlane border or lie within `max_hops`.
#[allow(dead_code)]
fn polities_within_hops(
    world: &WorldV2,
    routes: &StaticGalaxyRoutes,
    a: &str,
    b: &str,
    max_hops: usize,
) -> bool {
    let (Some(pa), Some(pb)) = (world.polities.get(a), world.polities.get(b)) else {
        return false;
    };
    if let Some(h) = routes.hops(&pa.capital_system_id, &pb.capital_system_id) {
        if h <= max_hops {
            return true;
        }
    }
    // Check direct border adjacency between owned systems.
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() == Some(a) {
            for nbr in &sys.neighbors {
                if world
                    .galaxy
                    .systems
                    .get(nbr)
                    .is_some_and(|ns| ns.owner_polity.as_deref() == Some(b))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Pure-integer daily RFQ bid markup & minimum-margin evaluator (0 daily Lua calls!).
/// Mirrors `scripts/v2/ai/sovereign_and_corp_ai.lua::evaluate_rfq_bid_margin` over
/// `world.data().prm_and_pricing.rfq_pricing`, modulated by `weights.corp_rfq_markup_bp`
/// relative to the compiled Layer-1 baseline (`12_200 bp`).
/// Returns `(desired_price_mult_bp, min_no_loss_mult_bp)`.
pub(crate) fn compute_daily_rfq_bid_multipliers_bp(
    cfg: &sc_v2_data::types::RfqPricingData,
    weights: &V2AiWeights,
    is_monopoly_hull: bool,
    at_war: bool,
    low_cash: bool,
) -> (u32, u32) {
    let baseline_weight_markup_bp = i64::from(
        sc_v2_data::types::CompiledV2Data::official_base()
            .ai_weights
            .corp_rfq_markup_bp,
    );
    let weight_delta_bp = i64::from(weights.corp_rfq_markup_bp) - baseline_weight_markup_bp;
    let mut margin_bp = cfg.base_margin_bp.saturating_add(weight_delta_bp);
    if is_monopoly_hull {
        margin_bp = margin_bp.saturating_add(cfg.monopoly_bonus_bp);
    }
    if at_war {
        margin_bp = margin_bp.saturating_add(cfg.wartime_bonus_bp);
    }
    if low_cash {
        margin_bp = margin_bp.saturating_add(cfg.low_cash_discount_bp);
    }
    let min_m = cfg.min_margin_bp.max(0);
    let max_m = cfg.max_margin_bp.max(min_m);
    let clamped_margin = margin_bp.clamp(min_m, max_m);
    let desired_mult_bp = (10_000i64.saturating_add(clamped_margin)).clamp(10_000, 50_000) as u32;
    let min_no_loss_mult_bp =
        (10_000i64.saturating_add(min_m)).clamp(10_000, i64::from(desired_mult_bp)) as u32;
    (desired_mult_bp, min_no_loss_mult_bp)
}

/// Evaluate daily tactical commands for a single AI corporation (pure read-only over `&WorldV2`).
fn react_corp_daily(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let _corp_owner = OwnerId::Corp(corp.id.clone());

    // 1. Auto-quote on open 72h RFQs for our host polity!
    // --- [p5c-corp-regret-ai] Prefer compliant PRM+ counter-doctrine LEGO designs on open RFQs ---
    let mut prm_daily_cache: Option<super::ai_corp_game::PrmPlusRegretState> = None;
    let mut saved_bp_for_hull: BTreeSet<HullClass> = BTreeSet::new();
    for tender in world.contracts.tenders.values() {
        if tender.status != RfqStatus::Open
            || (tender.buyer_polity != corp.host_polity_id && !world.ledger.demos.values().any(|d|
                d.home==corp.host_polity_id && d.hull==tender.spec.hull_class && d.visible(world,&tender.buyer_polity)))
            || world.clock.day > tender.matching_deadline_day
        {
            continue;
        }
        let prm_daily = prm_daily_cache.get_or_insert_with(|| {
            super::ai_corp_game::evaluate_corp_prm_plus_from_world(world, corp).1
        });
        // Find lowest-cost matching blueprint deterministically (BTreeMap order), accounting for
        // real drydock berth backlog (active jobs + queued contract lots + pending CorpQuoted tenders)
        // and live JIT material cost so AI Corp neither over-commits berths into default nor quotes at a loss.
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
            continue;
        }
        let wf = super::corp_industry::compute_corp_workforce_efficiency_bp(world, corp);
        let yard_daily =
            super::corp_industry::yard_effective_daily_labor(corp, scale, wf).max(1) as u64;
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
                    .map(|b| ((b.specs.labor_hours as u64).div_ceil(yard_daily) + 16).max(24))
                    .unwrap_or(30);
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
                    && t2.spec.hull_class.yard_scale() == scale
            })
            .map(|t2| {
                let per_d = t2
                    .corp_quote_blueprint_id
                    .as_ref()
                    .and_then(|bid| corp.blueprints.get(bid))
                    .map(|b| ((b.specs.labor_hours as u64).div_ceil(yard_daily) + 16).max(24))
                    .unwrap_or(30);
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
        if shared_bps.len() > 4 {
            shared_bps.sort_by(|a, b| {
                a.specs
                    .estimated_cost
                    .cmp(&b.specs.estimated_cost)
                    .then_with(|| b.created_day.cmp(&a.created_day))
                    .then_with(|| a.id.cmp(&b.id))
            });
            shared_bps.truncate(4);
        }
        candidate_bps.extend(shared_bps);

        let matching_bp = candidate_bps
            .into_iter()
            .filter_map(|bp| {
                let quote = super::corp_industry::quote_with_advance(
                    world,
                    &corp.id,
                    &bp.id,
                    None,
                    Some("contract"),
                    super::types::JitProcurementChannel::DomesticOnly,
                    tender.spec.price_cap_per_ship,
                );
                if need_build_qty > 0 && quote.can_stage && has_staged_contract_backlog {
                    return None;
                }
                // The award funds the whole order. Allow time for existing berth backlog plus
                // per-hull material delivery waves when domestic inventory must be staged.
                let lead = if quote.can_stage {
                    super::types::DAYS_PER_MONTH_V2
                } else {
                    0
                };
                let req_days = if need_build_qty == 0 {
                    2
                } else {
                    prior_berth_days
                        + (quote.estimated_build_days as u64 + lead) * need_build_qty
                        + 2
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
                super::ai_corp_game::rank_blueprint_for_rfq_score(
                    a,
                    *a_due,
                    prm_daily.chosen_doctrine,
                )
                .cmp(&super::ai_corp_game::rank_blueprint_for_rfq_score(
                    b,
                    *b_due,
                    prm_daily.chosen_doctrine,
                ))
            });

        if let Some((bp, live_due)) = matching_bp {
            let rfq_cfg = &world.data().prm_and_pricing.rfq_pricing;
            let is_monopoly_hull = !tender.spec.hull_class.is_small_screen();
            let buyer_at_war = world.polities.get(&tender.buyer_polity).is_some_and(|p| {
                p.diplomacy
                    .values()
                    .any(|d| matches!(d, DiplomaticState::War { .. }))
            });
            let low_cash_floor = weights
                .corp_rd_full_cash_milli
                .max(world.data().prm_and_pricing.corp_safety_floor.min_rd_reserve_milli);
            let low_cash = corp_cash.raw() < low_cash_floor;
            let (desired_mult_bp, min_no_loss_mult_bp) = compute_daily_rfq_bid_multipliers_bp(
                rfq_cfg,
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
            let competitive = tender.npc_anchor.unit_price.mul_bp(9_800);
            let desired = cost_floor.max(competitive);
            let unit_price = desired.min(tender.spec.price_cap_per_ship);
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
        } else if !saved_bp_for_hull.contains(&tender.spec.hull_class)
            && !corp
                .blueprints
                .values()
                .any(|bp| bp.specs.valid && blueprint_matches_rfq(bp, &tender.spec))
        {
            // --- [p3-blindbox-century] Only synthesize a blueprint when catalog genuinely lacks ANY compliant design (prevents duplicate blueprint spam!) ---
            let max_auto = if corp.unlocked_tags.contains("automation_t3") { 3u8 } else { 2u8 };
            let max_arm = if corp.unlocked_tags.contains("armor_t3") { 3u8 } else { 2u8 };
            let max_thr = if corp.unlocked_tags.contains("thruster_t3") { 3u8 } else { 2u8 };
            let mut chosen: Option<(u8, u8, u8, u8, &'static str)> = None;
            'tier_search: for auto in 0..=max_auto {
                for arm in 1..=max_arm {
                    for wpn in 1..=3u8 {
                        for thr in 1..=max_thr {
                            let specs = compute_frozen_blueprint_specs(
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
    }

    // 2. Start builds for awarded procurement lots using YardScale capacity & direct JIT ordering (ZERO MarketTrade buy hoarding!).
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
    // The yard schedules all signed contracts, regardless of who controls the seat.
    let budget_cash = corp_cash;
    // 2b. Accept Survey Agency ship build offer if we have a free Small assembly berth!
    if let Some(offer) = world
        .survey_agencies
        .get(&corp.host_polity_id)
        .and_then(|a| a.active_ship_offer.as_ref())
    {
        let scale = offer.hull_class.yard_scale();
        let free_berths = free_by_scale.get(&scale).copied().unwrap_or(0);
        if world.clock.day <= offer.expires_day
            && free_berths > 0
            && budget_cash >= Milli::from_int(300)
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

    // --- [prototype-pitch-ai] Daily Corp negotiation reply ---
    cmds.extend(super::ship_pitch::plan_corp_pitch_daily_commands(world, corp));
    // --- [p5c-corp-regret-ai] Slipway anti-deadlock LayupMooring/Foreclosure & Sea-Trial settlement ---
    cmds.extend(super::ai_corp_game::react_corp_game_daily(world, corp));

    cmds
}

/// Evaluate daily tactical commands for a single AI polity (pure read-only over `&WorldV2`).
#[cfg(test)]
fn react_polity_daily(world: &WorldV2, polity: &PolityState) -> Vec<(Seat, SeatCommand)> {
    let routes = StaticGalaxyRoutes::build(world);
    let geo_eval =
        super::ai_sovereign_game::evaluate_geopolitical_system_with_routes(world, &routes.0);
    react_polity_daily_with_routes(world, polity, &routes, &routes.0, &geo_eval)
}

fn react_polity_daily_with_routes(
    world: &WorldV2,
    polity: &PolityState,
    routes: &StaticGalaxyRoutes,
    sov_routes: &super::ai_sovereign_game::SovereignRouteTable,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated || super::ai_sovereign_game::is_crisis_polity(world, &polity.id) {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };

    // A demonstration is not a binding quote. Neither bidder may bypass the
    // advertised ceiling, the mission range or the cash required for escrow.
    let treasury_bal = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let reinf_hops = reinforcement_hops(world, polity, routes);
    let homeland_urgent = super::policy::homeland_threatened(world, &polity.id)
        || reinf_hops.is_some();
    if homeland_urgent {
        let pol_report = super::policy::report(world, &polity.id);
        let cur_plan = pol_report
            .state
            .pending
            .as_ref()
            .unwrap_or(&pol_report.state.active);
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
    let defense_credit_avail = if homeland_urgent && super::policy::defense_credit(world, &polity.id) {
        super::banking::defense_limit(world, &polity.id)
    } else {
        Milli::ZERO
    };
    let mut budget = (treasury_bal
        - super::public_finance::reserve(world, polity)
        - Milli(V2AiWeights::default().lord_treasury_floor_milli)).raw() as i128;
    let mut defense_budget = if homeland_urgent && defense_credit_avail > Milli::ZERO {
        (treasury_bal + defense_credit_avail).raw() as i128
    } else {
        budget
    };
    let mut claimed_ready_ships: BTreeSet<String> = BTreeSet::new();
    for t in world.contracts.tenders.values() {
        if t.buyer_polity != polity.id || t.spec.deadline_day <= world.clock.day {
            continue;
        }
        if !(t.status == RfqStatus::CorpQuoted
            || (t.status == RfqStatus::Open && world.clock.day > t.matching_deadline_day))
        {
            continue;
        }
        // --- [p3-blindbox-century] Unconditionally skip stale un-awarded zombie tenders whose 72h matching window lapsed >14 days ago ---
        if world.clock.day > t.matching_deadline_day.saturating_add(14) {
            continue;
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
            price.raw() > 0 && price <= t.spec.price_cap_per_ship && price.raw() as i128 * qty <= eff_budget
        };
        let remaining = (t.spec.deadline_day-world.clock.day).min(u32::MAX as u64) as u32;
        let hops = (t.spec.min_delta_v_milli.max(0) / (2 * super::military::HOP_DELTA_V_COST_MILLI))
            .min(u32::MAX as i64) as u32;
        let elapsed = world.clock.day.saturating_sub(t.created_day).min(u32::MAX as u64) as u32;
        let npc = &t.npc_anchor;
        let npc_days = npc.delivery_days_per_ship.saturating_mul(t.spec.quantity);
        let alternative = if super::contracts::eligible_yard(world,t) && affordable(npc.unit_price) && npc_days <= remaining
            && npc.specs.delta_v_milli >= t.spec.min_delta_v_milli {
            mission_value(world, polity, &npc.specs, npc.unit_price, hops, npc_days.saturating_add(elapsed), routes)
        } else { 0 };
        let quoting_corp_id = t
            .corp_quote_blueprint_id
            .as_ref()
            .and_then(|bpid| {
                super::ai_sovereign_game::host_corp_for_polity(world, &polity.id)
                    .filter(|c| c.blueprints.contains_key(bpid))
                    .map(|c| c.id.as_str())
                    .or_else(|| {
                        world
                            .corps
                            .get(&world.player_corp_id)
                            .filter(|c| c.blueprints.contains_key(bpid))
                            .map(|c| c.id.as_str())
                    })
                    .or_else(|| {
                        world
                            .corps
                            .values()
                            .find(|c| c.blueprints.contains_key(bpid))
                            .map(|c| c.id.as_str())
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
        let offer = t.corp_quote_unit_price.filter(|&price| affordable(price))
            .zip(t.corp_quote_blueprint_id.as_ref()
                .and_then(|id| world.corps.get(quoting_corp_id)?.blueprints.get(id)))
            .filter(|(_,bp)| blueprint_matches_rfq(bp,&t.spec))
            .and_then(|(price,bp)| {
                if build_qty == 0 {
                    // Entire contract can be delivered immediately from finished compliant stock!
                    let score = mission_value(world, polity, &bp.specs, price, hops, elapsed.saturating_add(1), routes);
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
                        let wf = super::corp_industry::compute_corp_workforce_efficiency_bp(world, c);
                        let daily = super::corp_industry::yard_effective_daily_labor(c, scale, wf).max(1);
                        let mut busy_rem: Vec<u32> = c
                            .shipyard_jobs
                            .iter()
                            .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
                            .map(|j| {
                                let labor_rem = j.total_labor.saturating_sub(j.completed_labor).div_ceil(daily);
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
                // --- [p3-blindbox-century] Cheap deadline lower-bound check BEFORE expensive `quote_with_advance` ---
                if berth_wait_days >= remaining {
                    return None;
                }
                let q = super::corp_industry::quote_with_advance(
                    world,
                    quoting_corp_id,
                    &bp.id,
                    None,
                    Some("contract"),
                    super::types::JitProcurementChannel::DomesticOnly,
                    Milli(price.raw().saturating_mul(t.spec.quantity as i64)),
                );
                if !(q.valid || q.can_stage) || q.hq_blockaded {
                    return None;
                }
                let waves = build_qty.div_ceil(berths);
                let build_days = berth_wait_days.saturating_add(q.estimated_build_days.saturating_mul(waves));
                let mut staging_days = 0u32;
                if super::vic3_economy::open_market_partners(world, &polity.id).is_empty() {
                    if let Some(book) = world.markets.domestic.get(&polity.id) {
                        // Account for materials already queued by earlier shipyard jobs AND queued
                        // active contract lots so the Admiralty does not overbook domestic smelters.
                        let mut existing_due: BTreeMap<String, i128> = BTreeMap::new();
                        if let Some(corp) = world.corps.get(quoting_corp_id) {
                            for j in &corp.shipyard_jobs {
                                for (r, q) in &j.materials_due {
                                    *existing_due.entry(r.clone()).or_insert(0) += q.raw() as i128;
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
                                            for (r, q) in &bp_ref.specs.material_bom {
                                                *existing_due.entry(r.clone()).or_insert(0) +=
                                                    q.raw() as i128 * q_lots;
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
                            // Evaluate against real multi-shift domestic production capacity (not idle past output!).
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
                            let stock = super::mobilization::available(world, &polity.id, &line.resource_id);
                            let prior_due = existing_due.get(&line.resource_id).copied().unwrap_or(0);
                            let total_req = line.required_qty.raw() as i128 * build_qty as i128 + prior_due;
                            let have_now = line.concession_credit_qty.raw() as i128 + stock.raw() as i128;
                            if total_req > have_now + monthly_sup.raw() as i128 * avail_cycles {
                                return None;
                            }
                            if total_req > have_now {
                                let short = total_req - have_now;
                                let m = if monthly_sup.raw() > 0 {
                                    ((short + monthly_sup.raw() as i128 - 1) / monthly_sup.raw() as i128) as u32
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
                let score = mission_value(world, polity, &bp.specs, price, hops, days.saturating_add(elapsed), routes);
                Some((price, score))
            });
        // Use a preference in ranking only. No fictitious tax refund in the ledger.
        let strategic = matches!(t.spec.hull_class,HullClass::Cruiser | HullClass::Battleship);
        let domestic = polity.id == world.player_polity_id;
        // --- [p4b-regional-yards] Apply regional vs imperial proficiency & imperial_yard_preference_bp ---
        let req_scale = t.spec.hull_class.yard_scale();
        let is_regional_competitor = npc.npc_id.starts_with("regional_yard:");
        let eff_alternative = if let Some(yid) = npc.npc_id.strip_prefix("regional_yard:") {
            let reg_prof = world
                .contracts
                .regional_shipyards
                .yards
                .get(yid)
                .map(|y| y.proficiency_bp(req_scale) as i128)
                .unwrap_or(10_000);
            (alternative * reg_prof) / 10_000
        } else {
            alternative
        };
        let imp_prof = if is_regional_competitor {
            super::regional_shipyards::imperial_corp_proficiency_bp(world, &polity.id, req_scale)
                as i128
        } else {
            10_000
        };
        let bonus = if reinf_hops.is_some() {
            0
        } else if is_regional_competitor {
            i128::from(super::regional_shipyards::polity_imperial_yard_preference_bp(
                world,
                &polity.id,
            ))
        } else {
            i128::from(world.charter.corp_tax_bp) / if strategic { 1 } else { 2 }
        };
        let par_blocks_overpriced_corp = super::rebellion_regime::polity_regime(world, &polity.id)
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
                                10_000 + i64::from(st.parliament.imperial_yard_preference_cap_bp),
                            )
                        })
                });
        let (price, to_corp) = match offer {
            Some((price, score))
                if !par_blocks_overpriced_corp
                    && score > 0
                    && ((score * imp_prof) / 10_000) * (10000 + if domestic { bonus } else { 0 })
                        >= eff_alternative * (10000 + if domestic { 0 } else { bonus }) =>
            {
                (price, true)
            }
            _ if eff_alternative > 0 => (npc.unit_price, false),
            _ => continue,
        };
        if to_corp {
            for sid in ready_hulls {
                claimed_ready_ships.insert(sid);
            }
        }
        budget -= price.raw() as i128 * qty;
        defense_budget -= price.raw() as i128 * qty;
        cmds.push((seat.clone(), SeatCommand::AwardRfq { contract_id: t.id.clone(), to_corp }));
    }

    // 2. Appoint governors to vacant operational planets.
    if !world.governance.candidates.is_empty() {
        let mut sorted_cands: Vec<&crate::v2::types::GovCandidate> =
            world.governance.candidates.iter().collect();
        sorted_cands.sort_by(|a, b| b.ability_bp.cmp(&a.ability_bp).then_with(|| a.id.cmp(&b.id)));
        let mut cand_idx = 0usize;
        for (pid, rec) in &world.governance.planets {
            if cand_idx >= sorted_cands.len() {
                break;
            }
            let owned = world.galaxy.planets.get(pid).is_some_and(|p| {
                p.owner_polity.as_deref() == Some(polity.id.as_str())
                    && p.stage == ColonizationStage::Operational
            });
            let salary = sorted_cands[cand_idx].expected_salary;
            let national_surplus = polity.last_monthly_tax_revenue - polity.last_monthly_expense;
            let coverage = salary.raw() as i128 * 12;
            if owned && matches!(rec.governance, PlanetGovernance::Vacancy { .. })
                && (rec.last_tax_remitted >= salary || (national_surplus >= salary && budget >= coverage)) {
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

    // 3. Assign naval reserve crew to undercrewed ships strictly from local system + capital reserves
    //    (matching `military::assign_ship_crew` so distant-colony reserves never emit rejected daily commands!).
    let mut avail_by_planet: BTreeMap<String, i64> = polity
        .pop_pools
        .iter()
        .filter(|(_, p)| p.naval_reserve_persons > 0)
        .map(|(pid, p)| (pid.clone(), p.naval_reserve_persons))
        .collect();
    if !avail_by_planet.is_empty() {
        let owner = OwnerId::Polity(polity.id.clone());
        let mut undercrewed: Vec<(u8, &crate::v2::types::ShipInstance)> = world
            .assets
            .ships
            .values()
            .filter(|s| s.owner == owner && s.crew_assigned < s.specs.crew_nominal)
            .map(|s| {
                let prio = if is_warship(s.specs.hull_class) && s.crew_assigned < s.specs.crew_min {
                    0u8
                } else if is_warship(s.specs.hull_class) {
                    1u8
                } else {
                    2u8
                };
                (prio, s)
            })
            .collect();
        undercrewed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));

        for (_, ship) in undercrewed {
            if avail_by_planet.is_empty() {
                break;
            }
            let ship_sys: Option<&str> = match &ship.location {
                LocationId::System(sid) | LocationId::Depot(sid) => Some(sid.as_str()),
                LocationId::InTransit { from, .. } => Some(from.as_str()),
                LocationId::TradeGate => None,
            };
            let local_pid: Option<&String> = ship_sys.and_then(|sid| {
                world.galaxy.systems.get(sid).and_then(|sys| {
                    sys.planet_ids.iter().find(|pid| {
                        world.galaxy.planets.get(*pid).is_some_and(|p| {
                            p.owner_polity.as_deref() == Some(polity.id.as_str())
                                && p.stage == ColonizationStage::Operational
                        })
                    })
                })
            });

            let mut candidate_pids: Vec<String> = Vec::with_capacity(2);
            if let Some(lp) = local_pid {
                if avail_by_planet.contains_key(lp) {
                    candidate_pids.push(lp.clone());
                }
            }
            if !candidate_pids.contains(&polity.capital_planet_id)
                && avail_by_planet.contains_key(&polity.capital_planet_id)
            {
                candidate_pids.push(polity.capital_planet_id.clone());
            }
            let reachable_avail: i64 = candidate_pids
                .iter()
                .filter_map(|pid| avail_by_planet.get(pid).copied())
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
                    if let Some(pool_avail) = avail_by_planet.get_mut(&pid) {
                        let take = (*pool_avail).min(rem);
                        *pool_avail -= take;
                        rem -= take;
                        if *pool_avail <= 0 {
                            avail_by_planet.remove(&pid);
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

    // 4. Dispatch idle fleets during war or rebellion (and recall crippled/low-fuel fleets to capital).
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

    let in_battle_sys: BTreeSet<String> = world.battles.iter().map(|b| b.system_id.clone()).collect();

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
    let enemy_fleet_systems: BTreeSet<String> = active_war_enemies
        .iter()
        .filter_map(|eid| world.polities.get(eid))
        .flat_map(|ep| ep.fleets.values())
        .filter(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
        .map(|f| f.system_id.clone())
        .collect();

    // Prioritized targets: (tier, system_id), lower tier wins before hop distance.
    // Priority 1: defend/liberate populated home worlds & intercept enemy fleets inside homeland
    // (avoiding sterile 1-hop ping-pong over uninhabited frontier rocks while enemy threatens core worlds).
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
        let populated = sys.id == polity.capital_system_id || system_has_operational_planet(&sys.id);
        let enemy_present = enemy_fleet_systems.contains(&sys.id) || in_battle_sys.contains(&sys.id);
        let occupied = sys.occupied_by.is_some();
        if populated && (occupied || enemy_present || sys.blockaded_days > 0) {
            urgent_defend_targets.push((0, sys.id.clone()));
        } else if enemy_present {
            urgent_defend_targets.push((1, sys.id.clone()));
        } else if occupied {
            border_reclaim_targets.push((2, sys.id.clone()));
        }
    }

    let swarm_invasion_active = world.governance.void_swarm.enabled
        && world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
    let swarm_fleet_systems: BTreeSet<String> = if swarm_invasion_active {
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
                    .map(|f| f.system_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    } else {
        BTreeSet::new()
    };

    // Priority 2: counter-offensive / invasion targeting enemy populated worlds, Void Swarm occupied
    // allied worlds (tier 0), active Void Swarm hive nodes (tier 1), and other enemy/swarm systems (tier 2)
    // once homeland core worlds & active enemy incursions are cleared!
    let mut offense_targets: Vec<(u8, String)> = Vec::new();
    if urgent_defend_targets.is_empty() && (!active_war_enemies.is_empty() || swarm_invasion_active) {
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
                    || swarm_fleet_systems.contains(&sys.id);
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
        world.galaxy.systems.get(sid).is_some_and(|s| {
            s.occupied_by.is_none()
                && s.blockaded_days == 0
                && s.owner_polity.as_deref().is_some_and(|owner_pid| {
                    owner_pid == polity.id
                        || (!crate::v2::wild_factions::is_non_civilized_polity(owner_pid)
                            && polity
                                .diplomacy
                                .get(owner_pid)
                                .is_some_and(|d| matches!(d, DiplomaticState::TradePact)))
                })
        })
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

    // Detect enemy fleets approaching within <= 3 hops of owned territory so we hold at least
    // one homeland defense fleet ready to intercept rather than launching a mutual base-race
    // (except when a single-fleet front-line coalition empire must strike an adjacent Void Swarm hive).
    let near_threat_guard_sys: Option<String> = if urgent_defend_targets.is_empty()
        && !enemy_fleet_systems.is_empty()
        && !(sole_enemy_is_swarm && operational_royal_fleets <= 1)
    {
        world
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.owner_polity.as_deref() == Some(polity.id.as_str())
                    && s.occupied_by.is_none()
            })
            .filter_map(|s| {
                let min_ehops = enemy_fleet_systems
                    .iter()
                    .filter_map(|es| routes.hops(&s.id, es))
                    .min()?;
                if min_ehops <= 3 {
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
        // Prefer populated enemy/swarm-occupied worlds (tier 0) and active swarm hives (tier 1) over empty rocks (tier 2).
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

    for fleet in polity.fleets.values() {
        if fleet.owner_house.is_some()
            || fleet.ship_ids.is_empty()
            || in_battle_sys.contains(&fleet.system_id)
            || crate::v2::ground_warfare::fleet_is_locked_to_invasion_task(
                world,
                &polity.id,
                &fleet.id,
            )
        {
            continue;
        }
        // Dissatisfied provincial governor local defense guards stay in their home province during non-Swarm wars.
        if !swarm_invasion_active && fleet.name.ends_with("·总督辖区防卫舰队") {
            let high_local_grievance = world
                .galaxy
                .systems
                .get(&fleet.system_id)
                .is_some_and(|s| {
                    s.owner_polity.as_deref() == Some(polity.id.as_str())
                        && s.planet_ids.iter().any(|pid| {
                            world
                                .governance
                                .regime_book
                                .planet_grievance_bp
                                .get(pid)
                                .copied()
                                .unwrap_or(0)
                                >= 4_000
                        })
                });
            if high_local_grievance {
                continue;
            }
        }
        // Verify crew readiness & fuel/delta-v envelopes across ready ships in the fleet
        // (`move_fleet` automatically detaches any 0-crew newly-delivered hulls into port anchorage).
        let mut ready_ship_count = 0usize;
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
                continue;
            }
            ready_ship_count += 1;
            min_rem_dv = min_rem_dv.min(ship.remaining_dv_milli.max(0));
            min_max_dv = min_max_dv.min(ship.specs.delta_v_milli.max(0));
            min_fuel_bp = min_fuel_bp.min(ship.fuel_ratio_bp);
            if ship.hp_milli * 100 < ship.specs.max_hp_milli.max(1) * 35 {
                critical_hp = true;
            }
            if ship.fuel_ratio_bp == 0 {
                any_zero_fuel = true;
                low_fuel_or_hp = true;
            } else if ship.fuel_ratio_bp < 3_000 || ship.hp_milli * 100 < ship.specs.max_hp_milli * 45 {
                low_fuel_or_hp = true;
            }
        }
        if ready_ship_count == 0 {
            continue;
        }
        if min_rem_dv == i64::MAX {
            min_rem_dv = 0;
            min_max_dv = 0;
        }

        let hop_dv = super::military::HOP_DELTA_V_COST_MILLI.max(1);

        // Allow redirecting in-transit fleets ONLY when low on fuel/HP (not already heading to port
        // and unable to finish a remaining offense/hive push) or when an urgent homeland emergency arises!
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

        // If stationary inside an active unpurged Void Swarm hive/occupied target with >0 fuel, stay to clear it!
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
            // Prefer nearest friendly/TradePact unblockaded port (or capital) so low-fuel fleets resupply before stranding.
            let recall_dest = world
                .galaxy
                .systems
                .values()
                .filter(|s| is_friendly_port(&s.id))
                .filter_map(|s| {
                    routes
                        .hops(&fleet.system_id, &s.id)
                        .map(|h| (h + 1, s.id.clone()))
                })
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
            // Stay docked in friendly/allied port to finish refueling/repairs.
            continue;
        }

        // Hold/position at least one homeland guard fleet when an enemy fleet is within <= 3 hops!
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
                    // Homeland defense / liberation target: ensure current remaining dv covers one-way hops
                    // (or stage via intermediate friendly port along the route if needed).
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

                // Offensive target in enemy/swarm space: check round-trip delta-v reach beyond the last
                // friendly/TradePact unblockaded port so fleets stage hop-by-hop across allied ports
                // without launching 11-hop 0bp-fuel suicide marches!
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
                let min_launch_fuel_bp = if swarm_invasion_active { 5_500 } else { 7_000 };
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
                    // Enemy target is beyond round-trip fuel reach: stage forward hop-by-hop to the border port
                    // at full supply rather than stranding in deep neutral/enemy space at 0bp fuel!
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

    // --- [p5b-sovereign-game-ai] 1A Parliament daily whip, tactical 5-region aiming/boarding & counter-threat Admiralty pitch review ---
    let mut daily_whip_budget = Milli(budget.clamp(0, i64::MAX as i128) as i64);
    cmds.extend(super::ai_sovereign_game::plan_parliament_prime_minister_whip(
        world,
        polity,
        &mut daily_whip_budget,
    ));
    if geo_eval.swarm_active {
        let already_routed_fleets: BTreeSet<String> = cmds
            .iter()
            .filter_map(|(_, c)| match c {
                SeatCommand::MoveFleet { fleet_id, .. } => Some(fleet_id.clone()),
                _ => None,
            })
            .collect();
        cmds.extend(
            super::ai_sovereign_game::plan_crisis_expeditionary_fleet_routing(
                world,
                polity,
                geo_eval,
                sov_routes,
            )
            .into_iter()
            .filter(|(_, c)| match c {
                SeatCommand::MoveFleet { fleet_id, .. } => {
                    !already_routed_fleets.contains(fleet_id)
                }
                _ => true,
            }),
        );
    }
    cmds.extend(
        super::ai_sovereign_game::plan_tactical_fleet_aim_and_boarding_commands(
            world,
            polity,
            geo_eval,
            sov_routes,
            false,
        ),
    );
    cmds.extend(
        super::ai_sovereign_game::plan_admiralty_counter_threat_pitches_daily(
            world,
            polity,
            geo_eval,
        ),
    );

    cmds
}

/// Pure-Rust daily tactical reactor (0 Lua calls!).
///
/// Minimum AI polity count for parallelizing multi-agent monthly AI evaluation across CPU cores.
const PAR_MONTHLY_AI_THRESHOLD: usize = 6;
/// Daily tactical AI does far lighter per-polity work, so parallelize only on massive maps (`>= 32`)
/// to avoid per-day OS thread wake-up/park jitter on 7-to-18-civ worlds while preserving multi-core scale.
const PAR_DAILY_AI_THRESHOLD: usize = 32;

/// Evaluates AI Corps and AI Polities cleanly: sequential for small polity counts (zero Rayon
/// barrier overhead), or parallel via `rayon::join` + `par_iter()` when scaling to large worlds,
/// always merging outputs in strictly deterministic sorted order.
pub fn react_daily(world: &WorldV2) -> Vec<(Seat, SeatCommand)> {
    let weights = V2AiWeights::from_data(&world.data().ai_weights);
    let routes = StaticGalaxyRoutes::build(world);
    let geo_eval =
        super::ai_sovereign_game::evaluate_geopolitical_system_with_routes(world, &routes.0);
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

    let (mut corp_buckets, mut polity_buckets): (
        Vec<(String, Vec<(Seat, SeatCommand)>)>,
        Vec<(String, Vec<(Seat, SeatCommand)>)>,
    ) = if ai_polities.len() >= PAR_DAILY_AI_THRESHOLD {
        rayon::join(
            || {
                ai_corps
                    .par_iter()
                    .map(|c| (c.id.clone(), react_corp_daily(world, c, &weights)))
                    .collect()
            },
            || {
                ai_polities
                    .par_iter()
                    .map(|p| {
                        (
                            p.id.clone(),
                            react_polity_daily_with_routes(
                                world,
                                p,
                                &routes,
                                &routes.0,
                                &geo_eval,
                            ),
                        )
                    })
                    .collect()
            },
        )
    } else {
        (
            ai_corps
                .iter()
                .map(|c| (c.id.clone(), react_corp_daily(world, c, &weights)))
                .collect(),
            ai_polities
                .iter()
                .map(|p| {
                    (
                        p.id.clone(),
                        react_polity_daily_with_routes(world, p, &routes, &routes.0, &geo_eval),
                    )
                })
                .collect(),
        )
    };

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
    out.extend(super::boarding_combat::plan_daily_boarding_relief_fleet_moves(world));
    out
}

/// Evaluate monthly strategic decisions for one AI corporation (pure read-only over `&WorldV2`).
fn plan_corp_month(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let _corp_owner = OwnerId::Corp(corp.id.clone());

    // 1. Ensure baseline Corvette & Cruiser blueprints exist.
    let has_corvette = corp
        .blueprints
        .values()
        .any(|b| b.hull_class == HullClass::Corvette);
    if !has_corvette {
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
    let has_cruiser = corp
        .blueprints
        .values()
        .any(|b| b.hull_class == HullClass::Cruiser);
    if !has_cruiser {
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

    // 1b. AI Physics/Materials Science & Component Prototype-Test-Patent Loop!
    // STRICT NON-INTERFERENCE INVARIANT: AI reads ONLY public fitted estimates (`estimated_law_sweet_spot_bp`),
    // NEVER hidden `true_*` constants!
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
    let rd_pause_cash = Milli(weights.corp_rd_pause_cash_milli.max(0));
    let rd_full_cash =
        Milli(weights.corp_rd_full_cash_milli.max(weights.corp_rd_pause_cash_milli.max(0)));
    // Once unified 6-domain R&D activates (`month >= 3`), `settle_corp_multi_frontier_rd_month`
    // advances Physics Laws & Materials Characterization directly; zero out the legacy duplicate
    // `ConfigureScienceBudgets` payroll so AI MegaCorps never double-spend on R&D.
    let unified_rd_active = world.clock.month_index() >= 3;
    let desired_sci = if unified_rd_active || corp.dividend_payable.raw() > 0 || corp_cash < rd_full_cash {
        Milli::ZERO
    } else if all_custom_certified {
        if corp_cash >= Milli::from_int(9_000) {
            Milli::from_int(15)
        } else {
            Milli::ZERO
        }
    } else {
        (corp_cash.mul_bp(100)).clamp(Milli::from_int(30), Milli::from_int(90))
    };
    let need_zero_reset = desired_sci == Milli::ZERO
        && (corp.science.basic_monthly_budget > Milli::ZERO
            || corp.science.materials_monthly_budget > Milli::ZERO);
    if need_zero_reset
        || (corp.science.basic_monthly_budget - desired_sci).raw().abs() >= 30_000
    {
        cmds.push((
            seat.clone(),
            SeatCommand::ConfigureScienceBudgets {
                basic_monthly_budget: desired_sci,
                materials_monthly_budget: desired_sci,
                physics_weights_bp: [2_800, 2_600, 2_200, 2_400],
                materials_weights_bp: [2_600, 2_600, 2_600, 2_200],
            },
        ));
    }

    if corp.dividend_payable.raw() == 0 && corp_cash >= rd_pause_cash.max(Milli::from_int(1_200)) {

        let any_testing = corp
            .science
            .components
            .values()
            .any(|d| matches!(d.stage, crate::v2::types::ComponentDevStage::BenchTesting { .. }));
        if !any_testing {
            if let Some(draft) = corp
                .science
                .components
                .values()
                .find(|d| !d.is_baseline_gen0 && d.stage == crate::v2::types::ComponentDevStage::Draft)
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::RunComponentBenchTest {
                        design_id: draft.id.clone(),
                    },
                ));
            } else if let Some(iter_d) = corp.science.components.values().find(|d| {
                !d.is_baseline_gen0
                    && d.stage == crate::v2::types::ComponentDevStage::NeedsIteration
            }) {
                let law_dom = iter_d.category.governing_law();
                let est_tune = corp
                    .science
                    .physics_laws
                    .get(&law_dom)
                    .map(crate::v2::corp_science::estimated_law_sweet_spot_bp)
                    .unwrap_or(6_500) as u16;
                let safe_int = corp
                    .science
                    .materials
                    .get(&iter_d.material_family)
                    .map(|m| {
                        crate::v2::corp_science::estimated_safe_intensity_bp(
                            m,
                            &iter_d.process_id,
                            false,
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
            } else {
                let custom_cnt = corp
                    .science
                    .components
                    .values()
                    .filter(|d| !d.is_baseline_gen0)
                    .count();
                if custom_cnt < 4 {
                    let (cname, cat, sub, mat) = match custom_cnt {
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
                        .map(crate::v2::corp_science::estimated_law_sweet_spot_bp)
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
            }
        }

        // File patent on any newly Certified custom component not yet patented!
        if let Some(cert) = corp.science.components.values().find(|d| {
            !d.is_baseline_gen0
                && d.stage == crate::v2::types::ComponentDevStage::Certified
                && d.patent_id.is_none()
                && d.measured_specs
                    .as_ref()
                    .unwrap_or(&d.predicted_specs)
                    .innovation_score_bp
                    >= 10_600
        }) {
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

    // 2. Allocate idle R&D teams to incomplete R&D projects (pausing when cash < rd_pause_cash after Month 3 to preserve JIT working capital).
    let cur_m = world.clock.month_index();
    let used_teams: u32 = corp
        .rd_projects
        .iter()
        .filter(|p| !p.completed)
        .map(|p| p.assigned_teams)
        .sum();
    if cur_m >= 3 && corp_cash < rd_pause_cash && used_teams > 0 {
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
    let mut free_teams = corp.rd_team_capacity.saturating_sub(used_teams);
    if free_teams > 0
        && corp.dividend_payable.raw() == 0
        && (cur_m < 3 || corp_cash >= rd_full_cash)
    {
        let mut pending: Vec<&crate::v2::types::CorpRdProject> =
            corp.rd_projects.iter().filter(|p| !p.completed).collect();
        pending.sort_by(|a, b| {
            (a.work_required - a.progress)
                .cmp(&(b.work_required - b.progress))
                .then_with(|| a.id.cmp(&b.id))
        });
        for proj in pending {
            if free_teams == 0 {
                break;
            }
            let target_teams = (proj.assigned_teams + free_teams).min(3);
            if target_teams > proj.assigned_teams {
                let delta = target_teams - proj.assigned_teams;
                free_teams -= delta;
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

    // --- [p5c-corp-regret-ai] Phase 5C Production-Line Scheduling, Comparative-Advantage 2-Frontier R&D,
    //     Patent Exchange / 15%-45% Symbiotic Vendor Equity, and PRM+ Non-Transitive LEGO Ship Architect ---
    let small_berths = corp
        .assembly_yards
        .get(&crate::v2::types::YardScale::Small)
        .map(|y| y.berths)
        .unwrap_or(0);
    let mut reserved_cash = Milli::ZERO;
    cmds.extend(super::ai_corp_game::plan_corp_production_and_capacity_month(
        world,
        corp,
        weights,
        &mut reserved_cash,
    ));
    let cur_month = world.clock.month_index();
    if cur_month >= 3 {
        cmds.extend(super::ai_corp_game::plan_corp_rd_patents_and_vendors_month(
            world,
            corp,
            &mut reserved_cash,
        ));
    }
    let game_ship_cmds =
        super::ai_corp_game::plan_corp_prm_plus_ship_design_and_sales_month(world, corp);
    let already_pitched = game_ship_cmds
        .iter()
        .any(|(_, c)| matches!(c, SeatCommand::PitchBlueprintToPolity { .. }));
    cmds.extend(game_ship_cmds);

    // 3b. Autonomous Drydock Naval Overhaul & Battle-Destroyed Part Replacement (`ServiceNavalOverhaul`)
    {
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
                            destroyed_cnt += (p.quantity.max(1)) as i64;
                        }
                    }
                }
            }
            if !(hp_damaged || reg_damaged || part_needs_overhaul) {
                continue;
            }

            let pol_bal = world.ledger.balance(&AccountId::Polity(ship_pid.clone()));
            if pol_bal < Milli::from_int(150) {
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
        for (_, _, _, _, sid) in overhaul_candidates.into_iter().take(2) {
            cmds.push((
                seat.clone(),
                SeatCommand::ServiceNavalOverhaul { ship_id: sid },
            ));
        }
    }

    // 4. Bid on open ConcessionAuctions if no dividend arrears and ample cash.
    if corp.dividend_payable.raw() == 0 {
        for auc in world.contracts.auctions.values() {
            if auc.corp_bid.is_some() || auc.polity_id != corp.host_polity_id {
                continue;
            }
            let upfront_bid = auc.min_upfront.mul_bp(10_500);
            let total_needed = upfront_bid + auc.performance_bond + Milli::from_int(600);
            if corp_cash.saturating_sub(reserved_cash) >= total_needed {
                let dep_cap = world
                    .galaxy
                    .deposits
                    .get(&auc.deposit_id)
                    .map(|d| d.base_capacity)
                    .unwrap_or(Milli::from_int(20));
                let committed = dep_cap.mul_bp(8_500).max(Milli::from_int(5));
                reserved_cash += upfront_bid + auc.performance_bond;
                cmds.push((
                    seat.clone(),
                    SeatCommand::BidConcession {
                        auction_id: auc.id.clone(),
                        upfront_bid,
                        committed_output: committed,
                    },
                ));
                break; // Bid at most 1 concession per month
            }
        }
    }

    // 4b. Accept Survey Agency ship order offer if a Small assembly berth is free AND offer covers live JIT cost.
    let mut small_busy = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.yard_scale == Some(crate::v2::types::YardScale::Small))
        .count() as u32;
    if small_busy < small_berths && corp_cash.saturating_sub(reserved_cash) >= Milli::from_int(300) {
        if let Some(offer) = world
            .survey_agencies
            .get(&corp.host_polity_id)
            .and_then(|a| a.active_ship_offer.as_ref())
        {
            if world.clock.day <= offer.expires_day
                && offer.hull_class.yard_scale() == crate::v2::types::YardScale::Small
            {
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
                    let sp = compute_frozen_blueprint_specs(
                        offer.hull_class,
                        1,
                        1,
                        1,
                        0,
                        "proc_standard",
                    );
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
                let accept_survey =
                    est_due > Milli::ZERO && offer.reward_trade >= est_due.mul_bp(10_500);
                cmds.push((
                    seat.clone(),
                    SeatCommand::RespondSurveyShipOrder {
                        offer_id: offer.id.clone(),
                        accept: accept_survey,
                        blueprint_id: None,
                    },
                ));
                if accept_survey {
                    small_busy += 1;
                }
            }
        }
    }

    // 5. JIT Commercial Small-Ship Export when Small Slipway has an idle berth, ample working capital,
    //    and a positive resale margin (`buyers::ask >= 1.12x grand_total_cash_due`)!
    let hull = HullClass::Corvette;
    if !super::buyers::unsold(world, &corp.id, hull)
        && !corp.shipyard_jobs.iter().any(|j| j.deployment_mode == "export" &&
            corp.blueprints.get(&j.blueprint_id).is_some_and(|b|b.hull_class == hull))
        && small_busy < small_berths && corp_cash.saturating_sub(reserved_cash) >= Milli::from_int(2_200) {
        if let Some(bp) = corp
            .blueprints
            .values()
            .find(|b| b.hull_class == hull && b.specs.valid)
        {
            let (opt_channel, q) = super::ai_corp_game::choose_optimal_jit_channel(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("export"),
            );
            let ask = super::buyers::ask(world, &corp.id, &bp.specs);
            let profitable_export =
                q.grand_total_cash_due > Milli::ZERO && ask >= q.grand_total_cash_due.mul_bp(11_200);
            let ceiling = q.grand_total_cash_due.mul_bp(10_500);
            if profitable_export
                && (q.valid || q.can_stage)
                && corp_cash.saturating_sub(reserved_cash) >= ceiling + Milli::from_int(1_800)
            {
                reserved_cash += ceiling;
                cmds.push((
                    seat.clone(),
                    SeatCommand::StartShipBuild {
                        blueprint_id: bp.id.clone(),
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
    }

    // 6. Accept legal commercial Noble House deals ONLY when `reward_trade` covers live JIT build cost!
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
                let sp = compute_frozen_blueprint_specs(
                    deal.hull_class,
                    1,
                    1,
                    1,
                    0,
                    "proc_standard",
                );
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
            let profitable = est_due > Milli::ZERO && deal.reward_trade >= est_due.mul_bp(10_800);
            let accept = legal && profitable;
            cmds.push((
                seat.clone(),
                SeatCommand::RespondHouseDeal {
                    deal_id: deal.id.clone(),
                    accept,
                    blueprint_id: None,
                },
            ));
        }

        // 7. Respond to pending bilateral CharterProposal initiated by Lord.
        if let Some(ref prop) = world.charter.pending_proposal {
            if matches!(prop.proposer, Seat::Lord { .. }) {
                let accept = prop.corp_tax_bp <= 3_000
                    && prop.profit_share_bp <= 2_500
                    && prop.reserved_labor_bp >= 1_500;
                cmds.push((seat.clone(), SeatCommand::RespondCharterProposal { accept }));
            }
        }
    }

    // --- [prototype-pitch-ai] Monthly proactive next-gen blueprint pitch ---
    if !already_pitched {
        cmds.extend(super::ship_pitch::plan_corp_pitch_monthly_commands(world, corp));
    }

    cmds
}

// Prioritise threatened home systems over an offensive objective. A declaration
// alone is not evidence of an emergency at home.
fn reinforcement_hops(w: &WorldV2, p: &PolityState, routes: &StaticGalaxyRoutes) -> Option<u32> {
    w.galaxy.systems.values()
        .filter(|s| s.owner_polity.as_deref() == Some(&p.id)
            && (s.blockaded_days > 0 || s.occupied_by.is_some()
                || w.battles.iter().any(|b| b.system_id == s.id)))
        .filter_map(|s| routes.hops(&p.capital_system_id, &s.id).map(|h| h as u32))
        .min()
}

fn mission_hops(w: &WorldV2, p: &PolityState, routes: &StaticGalaxyRoutes) -> Option<u32> {
    if let Some(hops) = reinforcement_hops(w, p, routes) {
        return Some(hops);
    }
    let war = p.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. }));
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
                    occ != p.id
                        && matches!(p.diplomacy.get(occ), Some(DiplomaticState::War { .. }))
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
    // Peacetime fleets refuel at any friendly operational planet (military.rs:2450),
    // so patrol leg radius is measured from the nearest friendly operational base.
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

// Both tender planning and award use the same live threat assessment. The
// route is fixed by the RFQ's return-fuel requirement. One deployment cycle
// includes one monthly resupply interval per outbound and return leg.
fn mission_window(w: &WorldV2, p: &PolityState, hops: u32, routes: &StaticGalaxyRoutes) -> u32 {
    let base = w.rules_cfg.procurement_horizon_days;
    if reinforcement_hops(w, p, routes).is_some() {
        return base.div_ceil(2);
    }
    if p.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. })) {
        let resupply = hops.saturating_mul(2 * crate::v2::types::DAYS_PER_MONTH_V2 as u32);
        return base.saturating_add(resupply);
    }
    base
}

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
        military::{hop_travel_days, HOP_DELTA_V_COST_MILLI},
        vic3_economy::{domestic_price, mul_milli},
    };
    let travel = hop_travel_days(s.accel_milli).saturating_mul(hops);
    if s.delta_v_milli < 2 * hops as i64 * HOP_DELTA_V_COST_MILLI || price.raw() <= 0 || !s.valid {
        return 0;
    }
    let base_window = mission_window(w, p, hops, routes);
    // Slow-tempo Medium (multi-year) and Capital (decade-scale) warships serve across decades;
    // keep Small hulls strictly governed by `mission_window` so wartime emergency urgency stays sharp.
    let window = match s.hull_class.yard_scale() {
        super::types::YardScale::Small => base_window,
        super::types::YardScale::Medium => base_window.max(3_600),
        super::types::YardScale::Capital => base_window.max(10_800),
    };
    let active = window.saturating_sub(build_days).saturating_sub(travel.saturating_mul(2));
    if active == 0 {
        return 0;
    }
    let supply = s.supply_per_day_milli.max(0);
    let upkeep =
        |key: &str, q: i64| mul_milli(domestic_price(w, &p.id, key), Milli(q)).raw() as i128;
    let per_day = upkeep("energy", (supply / 2).max(100))
        + upkeep("food", ((s.crew_nominal as i64 * 12) + 999) / 1_000)
        + upkeep(
            "alloys",
            supply * (10000 - s.reliability_bp.min(10000)) as i64 / 40000,
        );
    let total = price.raw() as i128 + per_day * (active + travel * 2) as i128;
    // Score sustained fire, heavy-armor penetration breakthrough, and survivability per credit.
    // Larger hulls naturally score higher per credit via real physical breakthroughs (no magic hull constant).
    let effective_hp = (s.max_hp_milli.max(0) + s.armor_milli.max(0) * 2) as u128;
    let pen_factor = (s.penetration_milli.max(10_000) as u128).isqrt() as i128;
    let power = s.firepower_milli.max(0) as i128
        * effective_hp.isqrt() as i128
        * pen_factor
        / 250
        * s.reliability_bp as i128;
    power * active as i128 / total.max(1)
}

fn best_procurement_mode(
    w: &WorldV2,
    p: &PolityState,
    cash: Milli,
    gap: usize,
    screens_only: bool,
    battleline_only: bool,
    routes: &StaticGalaxyRoutes,
) -> Option<RfqSpec> {
    use super::military::HOP_DELTA_V_COST_MILLI;
    if gap == 0 || cash.raw() <= 0 { return None; }
    let hops = mission_hops(w, p, routes)?;
    let need = 2 * hops as i64 * HOP_DELTA_V_COST_MILLI;
    let host_corp = super::ai_sovereign_game::host_corp_for_polity(w, &p.id);
    let home = host_corp.is_some();
    let isolated_home = home && super::vic3_economy::open_market_partners(w, &p.id).is_empty();
    let mut best = None;
    let mut highest = 0;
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
    let urgent = reinforcement_hops(w, p, routes).is_some();
    let compute_home_buffer = |qty: u32, bom: &BTreeMap<String, Milli>| -> u64 {
        let mut buffer = if home {
            if urgent {
                // Relaxed urgent wartime staging grace: allow 1 month per hull (up to 2 months)
                // so wartime smelter clearing & berth waves do not cause artificial defaults.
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
                let prior_due = existing_due.get(res).copied().unwrap_or(0);
                let total_req = req.raw() as i128 * qty as i128 + prior_due;
                let have = super::mobilization::available(w, &p.id, res).raw() as i128;
                if total_req > have {
                    let cap = super::corporate_market::domestic_monthly_capacity(w, &p.id, res)
                        .raw() as i128;
                    if cap > 0 {
                        let m = ((total_req - have + cap - 1) / cap) as u64
                            + if urgent { 1 } else { 0 };
                        stage_months = stage_months.max(m.min(4));
                    }
                }
            }
            buffer = buffer.max(stage_months * super::types::DAYS_PER_MONTH_V2);
        }
        buffer
    };
    for &hull in candidates {
        // --- [p3-blindbox-century] Pure emergent fiscal + OriginCohort demographic sustainability check ---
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
            continue;
        }
        let baseline = compute_frozen_blueprint_specs(hull, 1, 1, 1, 0, "proc_standard");
        let mut spec = RfqSpec {
            hull_class: hull,
            quantity: 1,
            min_armor_milli: baseline.armor_milli * 9 / 10,
            min_firepower_milli: baseline.firepower_milli * 9 / 10,
            min_delta_v_milli: need,
            max_crew_nominal: baseline.crew_nominal,
            deadline_day: 0,
            price_cap_per_ship: Milli::ZERO,
        };
        // When diplomatically isolated, do not tender hulls that the sole domestic
        // shipyard physically lacks drydock berths or a compliant blueprint to fulfill.
        if isolated_home {
            let Some(corp) = host_corp else {
                continue;
            };
            let berths = corp
                .assembly_yards
                .get(&hull.yard_scale())
                .map(|y| y.berths)
                .unwrap_or(0);
            if berths == 0 {
                continue;
            }
            let has_compliant_bp = corp
                .blueprints
                .values()
                .any(|b| b.specs.valid && blueprint_matches_rfq(b, &spec));
            if !has_compliant_bp {
                continue;
            }
        }
        let quote = super::contracts::build_npc_anchor_quote(w, &p.id, &spec);
        if quote.unit_price > cash || quote.unit_price.raw() <= 0 {
            continue;
        }
        let days = quote.delivery_days_per_ship;
        let travel_round = 4 + 2 * hops * super::military::hop_travel_days(quote.specs.accel_milli);
        let eff_window = if battleline_only && !urgent {
            let strategic_horizon = match hull.yard_scale() {
                crate::v2::types::YardScale::Capital => days.saturating_add(1_800),
                crate::v2::types::YardScale::Medium => days.saturating_add(900),
                crate::v2::types::YardScale::Small => days.saturating_add(360),
            };
            mission_window(w, p, hops, routes).max(strategic_horizon.saturating_add(travel_round))
        } else {
            let min_hull_horizon = match hull.yard_scale() {
                crate::v2::types::YardScale::Small => days.saturating_add(180).saturating_add(travel_round),
                crate::v2::types::YardScale::Medium => days.saturating_add(540).saturating_add(travel_round),
                crate::v2::types::YardScale::Capital => days.saturating_add(1_080).saturating_add(travel_round),
            };
            mission_window(w, p, hops, routes).max(min_hull_horizon)
        };
        let available_days = eff_window.saturating_sub(travel_round);
        let affordable = cash.raw() / quote.unit_price.raw();
        spec.quantity =
            gap.min(if battleline_only { 1 } else { 3 })
                .min(affordable as usize)
                .min((available_days.saturating_sub(1) / days.max(1)) as usize) as u32;
        if spec.quantity == 0 {
            continue;
        }
        let score = if battleline_only && !urgent {
            // Strategic multi-decade capital/cruiser line evaluation over slow-tempo service horizon
            let travel = super::military::hop_travel_days(quote.specs.accel_milli).saturating_mul(hops);
            let active = eff_window
                .saturating_sub(days * spec.quantity + 4)
                .saturating_sub(travel * 2)
                .max(180);
            let effective_hp = (quote.specs.max_hp_milli.max(0) + quote.specs.armor_milli.max(0)) as u128;
            let power = quote.specs.firepower_milli.max(0) as i128
                * effective_hp.isqrt() as i128
                * quote.specs.reliability_bp as i128;
            (power * active as i128) / (quote.unit_price.raw().max(1) as i128)
        } else {
            let active_eval = eff_window.saturating_sub(days * spec.quantity + 4).max(180);
            let mv = mission_value(w, p, &quote.specs, quote.unit_price, hops, days * spec.quantity + 4, routes);
            if mv > 0 {
                mv
            } else {
                let effective_hp = (quote.specs.max_hp_milli.max(0) + quote.specs.armor_milli.max(0)) as u128;
                let power = quote.specs.firepower_milli.max(0) as i128
                    * effective_hp.isqrt() as i128
                    * quote.specs.reliability_bp as i128;
                (power * active_eval as i128) / (quote.unit_price.raw().max(1) as i128)
            }
        };
        if score <= highest {
            continue;
        }
        let local_limit = quote.unit_price.mul_bp(10_000 + i64::from(w.charter.corp_tax_bp) / 2);
        spec.price_cap_per_ship = if home && !urgent {
            local_limit.min(Milli(cash.raw() / i64::from(spec.quantity)))
        } else { quote.unit_price };
        let buffer = compute_home_buffer(spec.quantity, &quote.specs.material_bom);
        spec.deadline_day = w.clock.day + (days * spec.quantity + 4) as u64 + buffer;
        highest = score;
        best = Some(spec);
    }
    // Only public, demonstrated designs compete with the public yard benchmark.
    for d in w.ledger.demos.values().filter(|d|d.visible(w,&p.id) && (d.tested||d.demonstrated)
        && is_warship(d.hull) && (!screens_only || d.hull.is_small_screen())
        && d.price<=cash && d.delta_v_milli>=need) {
        let mut s=compute_frozen_blueprint_specs(d.hull,1,1,1,0,"proc_standard");
        s.accel_milli=d.accel_milli;s.delta_v_milli=d.delta_v_milli;s.firepower_milli=d.firepower_milli;
        s.armor_milli=d.armor_milli;s.max_hp_milli=d.hp_milli;s.supply_per_day_milli=d.supply_milli;
        s.crew_nominal=d.crew;s.reliability_bp=d.reliability_bp;
        let score=mission_value(w,p,&s,d.price,hops,d.lead_days+4,routes);
        if score<=highest {continue}
        highest=score;
        let demo_bom = host_corp
            .or_else(|| w.corps.get(&w.player_corp_id))
            .and_then(|c| c.blueprints.get(&d.blueprint_id))
            .map(|bp| &bp.specs.material_bom)
            .unwrap_or(&s.material_bom);
        let buffer = compute_home_buffer(1, demo_bom);
        best=Some(RfqSpec{hull_class:d.hull,quantity:1,min_armor_milli:d.armor_milli,
          min_firepower_milli:d.firepower_milli,min_delta_v_milli:need,max_crew_nominal:d.crew,
          deadline_day:w.clock.day+d.lead_days as u64+4+buffer,price_cap_per_ship:d.price});
    }
    best
}

fn best_procurement_filtered(
    w: &WorldV2,
    p: &PolityState,
    cash: Milli,
    gap: usize,
    screens_only: bool,
    routes: &StaticGalaxyRoutes,
) -> Option<RfqSpec> {
    best_procurement_mode(w, p, cash, gap, screens_only, false, routes)
}

fn best_procurement(
    w: &WorldV2,
    p: &PolityState,
    cash: Milli,
    gap: usize,
    routes: &StaticGalaxyRoutes,
) -> Option<RfqSpec> {
    best_procurement_mode(w, p, cash, gap, false, false, routes)
}

/// Evaluate monthly strategic decisions for one AI polity (AI Player Lord OR Rival AI Empire).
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

fn plan_polity_month_with_routes(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
    routes: &StaticGalaxyRoutes,
    sov_routes: &super::ai_sovereign_game::SovereignRouteTable,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated || super::ai_sovereign_game::is_crisis_polity(world, &polity.id) {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let floor = Milli(weights.lord_treasury_floor_milli) + super::public_finance::reserve(world,polity);
    let mut spendable = (treasury - floor).max(Milli::ZERO);
    let is_rival = !polity.is_player_lord;
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));

    // 1. Resolve host MegaCorp receivership (or preempt imminent distress) symmetrically for EVERY AI polity.
    if let Some(host_cid) = world.host_corp_id_for_polity(&polity.id) {
        if let Some(c) = world.corps.get(&host_cid) {
            if c.receivership_active {
                let seat_c = Seat::Corp { corp_id: host_cid.clone() };
                let arrears = super::banking::view(world, &seat_c).map_or(Milli::ZERO, |v| v.overdue);
                let need = (c.wages_payable + Milli::from_int(1_200)).max(Milli::from_int(1_500)) + arrears;
                let pub_res = super::public_finance::reserve(world, polity);
                if treasury >= need + pub_res && (c.wages_payable.raw() > 0 || arrears.raw() > 0) {
                    spendable = spendable.saturating_sub(need);
                    cmds.push((seat.clone(), SeatCommand::ResolveReceivership { branch: 1 }));
                } else {
                    if spendable >= Milli::from_int(500) && c.wages_payable > Milli::ZERO {
                        let part = spendable.min(c.wages_payable);
                        spendable = spendable.saturating_sub(part);
                        cmds.push((seat.clone(), SeatCommand::SubsidizePlayerCorp { amount: part }));
                    }
                    cmds.push((seat.clone(), SeatCommand::ResolveReceivership { branch: 3 }));
                }
            } else if c.distress_months >= 2 && spendable >= Milli::from_int(1_400) {
                let grant = (c.wages_payable + Milli::from_int(850)).min(Milli::from_int(1_200));
                spendable = spendable.saturating_sub(grant);
                cmds.push((seat.clone(), SeatCommand::SubsidizePlayerCorp { amount: grant }));
            }
        }
    }

    // 2. Crew drafting when reserve + training is below unfilled ship slots + readiness buffer.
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
    let desired_buffer: i64 = if at_war { 40_000 } else { 20_000 };
    let crew_shortfall = (unfilled_crew + desired_buffer).saturating_sub(reserve_and_training);
    if crew_shortfall >= 1_000 && spendable >= Milli::from_int(200) {
        let reserved_bp: i64 = if polity.is_player_lord {
            world.charter.reserved_labor_bp as i64
        } else {
            2_000
        };
        let protected_bp = (2_500 + reserved_bp).clamp(2_500, 9_500);

        let mut best_draft: Option<(String, i64)> = None;
        for (pid, pool) in &polity.pop_pools {
            let operational = world.galaxy.planets.get(pid).is_some_and(|p| {
                p.owner_polity.as_deref() == Some(polity.id.as_str())
                    && p.stage == ColonizationStage::Operational
            });
            if !operational {
                continue;
            }
            // Skip planets under revolt or non-loyal noble fief.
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
            let floor = ((total as i128 * protected_bp as i128 + 9_999) / 10_000) as i64;
            let avail_civ = pool.civilian_persons.saturating_sub(floor);
            let allowed = rem_cap.min(avail_civ);
            let raw_want = ((allowed as i128 * weights.ai_draft_utilization_bp as i128) / 10_000)
                .min(crew_shortfall as i128) as i64;
            let want = (raw_want / 1_000) * 1_000;
            if want >= 1_000 {
                if best_draft.as_ref().is_none_or(|(_, prev)| want > *prev) {
                    best_draft = Some((pid.clone(), want));
                }
            }
        }
        if let Some((pid, persons)) = best_draft {
            let affordable = ((spendable.raw() as i128 * 1_000)
                / super::military::TRAINING_COST_PER_1K_PERSONS_MILLI as i128)
                as i64;
            let persons = ((persons.min(affordable)) / 1_000) * 1_000;
            if persons >= 1_000 {
                spendable -= super::military::training_cost_milli(persons);
                cmds.push((
                    seat.clone(),
                    SeatCommand::DraftAndTrainCrew {
                        planet_id: pid,
                        persons,
                    },
                ));
            }
        }
    }

    // 3. Naval Procurement (PublishRfq) to build balanced screens + capitals.
    let owned_systems: Vec<String> = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()))
        .map(|s| s.id.clone())
        .collect();
    let owned_sys_count = owned_systems.len().max(1);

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
                    || (super::contracts::eligible_yard(world,t) && t.npc_anchor.unit_price <= t.spec.price_cap_per_ship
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
                .filter(|l| matches!(l.status, DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction))
                .count()
        })
        .sum();

    let mut target_ships =
        ((owned_sys_count as u64 * weights.lord_ships_per_system_bp as u64) / 10_000).max(3)
            as usize;
    if at_war {
        target_ships = (target_ships * 3) / 2;
    }
    let current_plus_pending = small_warships + cap_warships + pending_tender_ships + pending_proc_ships;

    // Price a complete batch for the fiscal plan. Actual awards still require
    // full cash escrow and must fit the mission's route and delivery window.
    let gap = target_ships.saturating_sub(current_plus_pending);
    // Forecast one budget cycle from receipts less administration and fleet
    // costs. Forecasts inform the choice of batch, never the escrow balance.
    let savings = super::public_finance::monthly_savings(world, polity);
    let months = world.rules_cfg.procurement_horizon_days.div_ceil(super::types::DAYS_PER_MONTH_V2 as u32);
    // A bad month must not shrink the planning target to whatever single
    // hull can be bought today. Keep a full formation in the forecast at
    // today's viable unit price, even with zero current savings.
    let reinf_hops = reinforcement_hops(world, polity, routes);
    let need_screens = small_warships < (cap_warships.saturating_mul(3)).max(4);
    let need_battleline = !at_war
        && reinf_hops.is_none()
        && small_warships >= (cap_warships.saturating_mul(3)).max(6);
    let pick_plan = |cash_lim: Milli, g: usize| {
        if need_screens {
            best_procurement_filtered(world, polity, cash_lim, g, true, routes)
                .or_else(|| best_procurement(world, polity, cash_lim, g, routes))
        } else if need_battleline {
            best_procurement_mode(world, polity, cash_lim, g, false, true, routes)
                .or_else(|| best_procurement(world, polity, cash_lim, g, routes))
        } else {
            best_procurement(world, polity, cash_lim, g, routes)
        }
    };
    let formation = pick_plan(spendable, gap)
        .map_or(Milli::ZERO, |s| Milli(s.price_cap_per_ship.raw() * gap.min(3) as i64));
    let forecast = formation.max(spendable + Milli(savings.raw().saturating_mul(months as i64)));
    let preferred = pick_plan(forecast, gap)
        .or_else(|| pick_plan(Milli(i64::MAX), 1.min(gap)));
    let target_order = preferred.as_ref()
        .map_or(Milli::ZERO, |s| Milli(s.price_cap_per_ship.raw() * s.quantity as i64));
    if let Some(plan) = super::public_finance::payroll_plan(world,polity,floor,target_order) {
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
            (treasury - super::public_finance::reserve(world, polity)).max(Milli::ZERO) + def_credit
        } else {
            spendable
        };
        if let Some(spec) = pick_plan(proc_budget, gap) {
            let total = Milli(spec.price_cap_per_ship.raw() * spec.quantity as i64);
            // A smaller funded tranche of the preferred class, or a full alternative
            // batch, proceeds without stalling for a multi-year forecast.
            let ready = preferred.as_ref().is_some_and(|plan| proc_budget >= plan.price_cap_per_ship)
                || spec.quantity as usize == gap.min(3);
            if urgent || ready {
                spendable = (spendable - total).max(Milli::ZERO);
                let mission = if urgent { "紧急增援" }
                    else if at_war { "长期部署" } else { "本土巡防" };
                cmds.push((seat.clone(),SeatCommand::PublishRfq{
                    title:format!("{} {mission} {:?} · 往返航程与服役成本评估",polity.name,spec.hull_class),spec
                }));
            }
        }
    }

    // 4a. Deep-space survey up to 2 adjacent unsurveyed systems per month so AI expands through fog legitimately.
    let survey_fee = Milli::from_int(crate::v2::survey::SURVEY_STANDARD_FEE);
    if spendable >= survey_fee {
        let active_survey_systems: BTreeSet<String> = world
            .survey_agencies
            .get(&polity.id)
            .map(|ag| ag.orders.iter().map(|o| o.system_id.clone()).collect())
            .unwrap_or_default();
        let max_add = 4usize.saturating_sub(active_survey_systems.len()).min(2);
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

    // 4b. Claim an adjacent SURVEYED neutral system once existing claimed habitable worlds are being digested
    //     (organic frontier pacing so 100-star galaxies settle across ~20-30 years instead of 5 years).
    let owned_sys_count = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()))
        .count();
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
    let claim_cadence_ok = owned_sys_count < 4
        || (in_progress_colonies_pre == 0
            && unsettled_owned_habitable <= 1
            && (world.clock.month_index() as usize + polity.id.bytes().map(usize::from).sum::<usize>())
                % 3
                == 0);
    let claimed_sys_this_month: Option<String> =
        if spendable >= Milli::from_int(200) && claim_cadence_ok {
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
            let mut score: i64 = 100;
            if sys.is_contested_frontier {
                score += 180;
            }
            if sys.is_chokepoint {
                score += 90;
            }
            let has_hab = sys
                .planet_ids
                .iter()
                .any(|pid| world.galaxy.planets.get(pid).is_some_and(|p| p.habitable));
            if has_hab {
                score += 140;
            }
            if is_rival {
                score = (score * weights.rival_expansion_bp as i64) / 10_000;
            }
            let better = match &best_claim {
                None => true,
                Some((best_s, best_id)) => score > *best_s || (score == *best_s && sys.id < *best_id),
            };
            if better {
                best_claim = Some((score, sys.id.clone()));
            }
        }
        let mut claimed_sys_this_month: Option<String> = None;
        if let Some((_, sid)) = best_claim {
            spendable = spendable.saturating_sub(Milli::from_int(150));
            claimed_sys_this_month = Some(sid.clone());
            cmds.push((seat.clone(), SeatCommand::ClaimSystem { system_id: sid }));
        }
        claimed_sys_this_month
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

    // 5. Frontier Settlement (Phase 5B Governance-Mode Revenue Comparison: direct_rule vs appointed_gov vs feudal_fief):
    let in_progress_colonies = world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.owner_polity.as_ref() == Some(&polity.id)
                && matches!(pl.stage, ColonizationStage::Colony { .. })
        })
        .count();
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

    let mut settled_planet_this_month = false;
    if in_progress_colonies < 2 && !has_vacant_operational {
        if let Some(choice) = super::ai_sovereign_game::choose_optimal_frontier_settlement_with_bias(
            world,
            polity,
            sov_routes,
            spendable,
            weights.gov_vs_fief_bias_bp,
        ) {
            let sys_claimed_now = claimed_sys_this_month.as_deref() == Some(choice.system_id.as_str());
            let sys_already_owned = world
                .galaxy
                .systems
                .get(&choice.system_id)
                .is_some_and(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()));
            let neutral_expand_ok = sys_already_owned || (in_progress_colonies == 0 && claim_cadence_ok);
            if !sys_claimed_now && neutral_expand_ok && (sys_already_owned || claimed_sys_this_month.is_none()) {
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
                } else if !sys_already_owned || (frontier < 4 && in_progress_colonies == 0) {
                    let hops = sov_routes
                        .hops(&polity.capital_system_id, &choice.system_id)
                        .map_or(1, |h| h as u32);
                    let claim_c = if sys_already_owned {
                        Milli::ZERO
                    } else {
                        Milli::from_int(150)
                    };
                    let outlay = claim_c
                        + Milli::from_int(super::types::PLANET_RECLAMATION_COST_TRADE)
                        + super::planetary::initial_colony_freight_cost(hops);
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

    let net_monthly_flow = super::public_finance::monthly_savings(world, polity);
    let available_governor = world.governance.candidates.iter().any(|c| {
        polity.last_monthly_tax_revenue > c.expected_salary && net_monthly_flow > c.expected_salary
    });
    let governance_digested = frontier < 4
        || (domain_stats.over_domain == 0 && !has_vacant_operational && in_progress_colonies < 2);
    if !settled_planet_this_month
        && spendable >= Milli::from_int(350)
        && governance_digested
        && (frontier < 4 || available_governor)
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
            let cost = Milli::from_int(350) + super::planetary::initial_colony_freight_cost(hops);
            let extra_buffer = if frontier >= 4 {
                Milli::from_int(600)
            } else {
                Milli::ZERO
            };
            if spendable >= cost + extra_buffer {
                spendable -= cost;
                cmds.push((seat.clone(), SeatCommand::ColonizePlanet { planet_id: pid }));
            }
        }
    }

    // 6. Delegate frontier administration before committing recurring salaries.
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
            let need_delegate = domain_stats.over_domain > 0 || rec.cached_hops >= weights.lord_enfeoff_min_hops;
            let deficit_direct = rec.last_admin_cost > rec.last_tax_remitted;
            let salary_cap = if spendable >= Milli::from_int(200) {
                rec.last_tax_gross.max(Milli::from_int(110))
            } else {
                rec.last_tax_gross.max(Milli::from_int(75))
            };
            let prefer_gov_here = owned_houses_count >= 1
                && rec.cached_hops <= 3
                && weights.gov_vs_fief_bias_bp > 0
                && spendable >= Milli::from_int(200)
                && world
                    .governance
                    .candidates
                    .iter()
                    .any(|c| !local_used_cands.contains(&c.id) && c.expected_salary <= salary_cap);
            let grant = rec.last_admin_cost.max(Milli::from_int(1)).min(Milli::from_int(200))
                .min(spendable.max(Milli::ZERO));
            if is_feudal
                && !enfeoffed_this_month
                && !prefer_gov_here
                && need_delegate
                && pl.population >= 200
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
            } else if (domain_stats.over_domain > 0 || rec.cached_hops >= weights.lord_enfeoff_min_hops)
                && !world.governance.candidates.is_empty()
            {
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
                            local_retention_bp: Some(2_500),
                        },
                    ));
                }
            }
        }
    }

    // --- [p5b-sovereign-game-ai] Stackelberg Divide-and-Rule, 1A Parliament Whip, Olson Stationary-Bandit Extraction & Walt/B2/Swarm Geopolitics ---
    cmds.extend(
        super::ai_sovereign_game::plan_stackelberg_internal_governance(
            world,
            polity,
            geo_eval,
            &mut spendable,
        ),
    );
    cmds.extend(
        super::ai_sovereign_game::plan_parliament_prime_minister_whip(
            world,
            polity,
            &mut spendable,
        ),
    );
    cmds.extend(
        super::ai_sovereign_game::plan_stationary_bandit_extraction_commands(
            world,
            polity,
            geo_eval,
            target_order,
            floor,
            weights.tariff_protect_ratio_bp,
        ),
    );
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
                world,
                polity,
                geo_eval,
                sov_routes,
            ),
        );
    }
    // --- [peacetime-dual-use-ops] Dynamic peacetime dual-use fleet preset & wartime recall ---
    if let Some(pt_cmd) = super::peacetime_ops::plan_ai_lord_peacetime_ops_command(world, &polity.id) {
        cmds.push(pt_cmd);
    }
    // --- [ground-boarding-multi-branch] Biome-adapted ground regiments, GenePaladin & embarkation ---
    cmds.extend(super::ground_warfare::plan_ai_lord_ground_warfare_commands(world, &polity.id));
    // --- [wild-deep-space-factions] Entropy corruption purges & Relic Forge exchanges ---
    cmds.extend(super::wild_factions::plan_ai_wild_faction_commands(world, &polity.id));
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct SovereignLuaStrategy {
    tax_stance: String,
    diplo_stance: String,
    prefer_modernize: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CorpLuaStrategy {
    target_focus_count: usize,
    should_expand_yards: bool,
    prefer_vendor_licensing: bool,
}

/// Strictly public/own-polity `ScopedFacts` evaluation via `ai/sovereign_and_corp_ai.lua::evaluate_sovereign_strategy`
/// (ZERO rival private blueprints, ZERO `rng_secret`, ZERO hidden cosmic truth!).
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

    let pol_report = super::policy::report(world, &polity.id);
    let mut fatigue_sum: i64 = 0;
    let mut fatigue_cnt: i64 = 0;
    for (pl_id, pr) in &pol_report.state.planets {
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
        .eval_json_policy(
            "ai/sovereign_and_corp_ai.lua",
            "evaluate_sovereign_strategy",
            &ctx,
        )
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
    })
}

/// Strictly public/own-corp `ScopedFacts` evaluation via `ai/sovereign_and_corp_ai.lua::evaluate_corp_strategy`
/// (ZERO rival hidden blueprints or hidden cosmic truth!).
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
    let active_backlog_jobs = corp.shipyard_jobs.len() as i64;

    let ctx = serde_json::json!({
        "cash_milli": cash_milli,
        "private_capital_index_bp": private_capital_index_bp,
        "corp_forced_broad_rd": corp_forced_broad_rd,
        "top_own_gen": top_own_gen,
        "month": month,
        "active_backlog_jobs": active_backlog_jobs,
    });
    let val = host
        .eval_json_policy(
            "ai/sovereign_and_corp_ai.lua",
            "evaluate_corp_strategy",
            &ctx,
        )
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
    })
}

/// Apply Sovereign Lua macro strategy modulation cleanly BEFORE Rust command arbitration.
fn apply_sovereign_lua_strategy(
    world: &WorldV2,
    polity: &PolityState,
    weights: &V2AiWeights,
    geo_eval: &super::ai_sovereign_game::GeopoliticalSystemEvaluation,
    strat: &SovereignLuaStrategy,
    cmds: &mut Vec<(Seat, SeatCommand)>,
) {
    use crate::v2::types::{FirmSector, PollTaxTier};

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };

    match strat.tax_stance.as_str() {
        "stimulate_private_capital" => {
            // Cancel any upward tax hikes or tax_reform bills during peacetime private-capital stimulus!
            cmds.retain(|(_, c)| {
                !matches!(
                    c,
                    SeatCommand::SetPollTaxTier { .. }
                        | SeatCommand::SetCityConsumptionTax { planet_id: None, .. }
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
                PollTaxTier::Low if priv_cap_bp < 8_500 => PollTaxTier::VeryLow,
                other => other,
            };
            if target_poll != polity.fiscal.poll_tax_tier {
                cmds.push((seat.clone(), SeatCommand::SetPollTaxTier { tier: target_poll }));
            }

            let cur_city_bp = polity.fiscal.city_consumption_tax_bp;
            let target_city_bp = cur_city_bp.saturating_sub(300).max(400).min(cur_city_bp);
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
                .unwrap_or_else(|| FirmSector::LuxuryAtelier.default_tax_bp());
            let target_lux_bp = cur_lux_bp.saturating_sub(400).max(1_000).min(cur_lux_bp);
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
            let target_city_bp = cur_city_bp.saturating_sub(200).max(400).min(cur_city_bp);
            if target_city_bp < cur_city_bp {
                cmds.retain(|(_, c)| {
                    !matches!(c, SeatCommand::SetCityConsumptionTax { planet_id: None, .. })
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
                    crate::v2::vic3_economy::poll_tax_rate_bp(&world.rules_cfg, *tier) >= cur_poll_bp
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

    // Modulate geopolitical posture cleanly without violating existing Rust arbitration or crisis defense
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
            let min_expand_treasury = Milli(weights.lord_treasury_floor_milli)
                + super::public_finance::reserve(world, polity)
                + Milli::from_int(1_200);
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
                    let score = 100
                        + if sys.is_contested_frontier { 180 } else { 0 }
                        + if sys.is_chokepoint { 90 } else { 0 }
                        + if has_hab { 140 } else { 0 };
                    if best_claim
                        .as_ref()
                        .is_none_or(|(bs, bid)| score > *bs || (score == *bs && sys.id < *bid))
                    {
                        best_claim = Some((score, sys.id.clone()));
                    }
                }
                if let Some((_, sid)) = best_claim {
                    cmds.push((seat.clone(), SeatCommand::ClaimSystem { system_id: sid }));
                }
            }
        }
        _ => {}
    }

    if strat.prefer_modernize {
        let mut active_refit_classes: BTreeSet<HullClass> = BTreeSet::new();
        let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
        let safe_reserve =
            Milli(weights.lord_treasury_floor_milli) + super::public_finance::reserve(world, polity);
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
                .mul_bp(12_000)
                .max(prop.schedule.modernization_refit_unit_price.mul_bp(30_000));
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

/// Apply Corp Lua macro strategy modulation (specialization breadth, yard expansion & vendor licensing) cleanly.
fn apply_corp_lua_strategy(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
    strat: &CorpLuaStrategy,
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
                    let ranked =
                        super::ai_corp_game::score_corp_comparative_advantage_frontiers(world, corp);
                    for (f, sc) in ranked {
                        if frontiers.len() >= target_cnt {
                            break;
                        }
                        if sc <= -50_000 {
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
        let chosen_scale = crate::v2::types::YardScale::ALL
            .into_iter()
            .filter(|&scale| {
                let cur_berths = corp.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
                let expand_cost = Milli::from_int(scale.expand_capex_trade());
                cur_berths < scale.max_berths()
                    && corp_cash.raw() >= weights.corp_expand_cash_milli
                    && corp_cash >= expand_cost + Milli::from_int(2_000)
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
        // Under healthy private-capital ecosystems, preserve independent vendor agility (no 100% hostile buyouts)
        // and actively license higher-generation complementary component vendors!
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
                    book.effective_corp_frontier_profile(&corp.id, v.primary_frontier, &thresholds);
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
                let (upfront, _) = v.license_fee_quote(
                    &corp.id,
                    crate::v2::patent_ecosystem::VendorLicenseMode::PerHull,
                );
                if corp_cash < upfront + Milli::from_int(1_400) {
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
    Vec<(String, Vec<(Seat, SeatCommand)>)>,
    Vec<(String, Vec<(Seat, SeatCommand)>)>,
);

fn plan_month_ai_buckets(world: &WorldV2, weights: &V2AiWeights) -> MonthlyAiBuckets {
    let routes = StaticGalaxyRoutes::build(world);
    let geo_eval =
        super::ai_sovereign_game::evaluate_geopolitical_system_with_routes(world, &routes.0);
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

    let (mut corp_buckets, mut polity_buckets): (
        Vec<(String, Vec<(Seat, SeatCommand)>)>,
        Vec<(String, Vec<(Seat, SeatCommand)>)>,
    ) = if ai_polities.len() >= PAR_MONTHLY_AI_THRESHOLD {
        rayon::join(
            || {
                ai_corps
                    .par_iter()
                    .map(|c| (c.id.clone(), plan_corp_month(world, c, weights)))
                    .collect()
            },
            || {
                ai_polities
                    .par_iter()
                    .map(|p| {
                        (
                            p.id.clone(),
                            plan_polity_month_with_routes(
                                world,
                                p,
                                weights,
                                &routes,
                                &routes.0,
                                &geo_eval,
                            ),
                        )
                    })
                    .collect()
            },
        )
    } else {
        (
            ai_corps
                .iter()
                .map(|c| (c.id.clone(), plan_corp_month(world, c, weights)))
                .collect(),
            ai_polities
                .iter()
                .map(|p| {
                    (
                        p.id.clone(),
                        plan_polity_month_with_routes(
                            world,
                            p,
                            weights,
                            &routes,
                            &routes.0,
                            &geo_eval,
                        ),
                    )
                })
                .collect(),
        )
    };

    corp_buckets.sort_by(|a, b| a.0.cmp(&b.0));
    polity_buckets.sort_by(|a, b| a.0.cmp(&b.0));
    (geo_eval, corp_buckets, polity_buckets)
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
/// Evaluates all AI polities and AI corps concurrently via `rayon::join` + `par_iter()` over
/// read-only `&WorldV2`, then merges in deterministic sorted order (100% bit-exact!).
pub fn plan_month_ai(world: &WorldV2, weights: &V2AiWeights) -> Vec<(Seat, SeatCommand)> {
    let (_, corp_buckets, polity_buckets) = plan_month_ai_buckets(world, weights);
    arbitrate_month_ai_buckets(corp_buckets, polity_buckets)
}

/// Host-assisted monthly strategic planner (`ai/sovereign_and_corp_ai.lua`).
///
/// Evaluates `evaluate_sovereign_strategy` and `evaluate_corp_strategy` on the resident `PolicyHost`
/// using strictly public/own `ScopedFacts` (ZERO rival hidden blueprints or hidden cosmic truth!)
/// to modulate peacetime private-capital tax stimulation and strategic posture before running
/// the authoritative Rust command arbitration layer.
pub fn plan_month_ai_with_host(
    world: &WorldV2,
    weights: &V2AiWeights,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Vec<(Seat, SeatCommand)> {
    let (geo_eval, mut corp_buckets, mut polity_buckets) = plan_month_ai_buckets(world, weights);

    for (cid, cmds) in &mut corp_buckets {
        if let Some(corp) = world.corps.get(cid) {
            if let Some(strat) = evaluate_corp_strategy_with_host(world, corp, host) {
                apply_corp_lua_strategy(world, corp, weights, &strat, cmds);
            }
        }
    }

    for (pid, cmds) in &mut polity_buckets {
        if let Some(polity) = world.polities.get(pid) {
            if let Some(strat) =
                evaluate_sovereign_strategy_with_host(world, polity, &geo_eval, host)
            {
                apply_sovereign_lua_strategy(world, polity, weights, &geo_eval, &strat, cmds);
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
                // --- [lego-ship-architect] ---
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
                mining_assignments: std::collections::BTreeMap::new(),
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
        w.polities.get_mut(home).unwrap().diplomacy.insert(
            "enemy".into(), DiplomaticState::War { war_score_bp: 0 });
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
        assert_eq!(mission_value(&w, &w.polities[home], s, price, 1, base / 2, &routes), 0);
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
        let choose = |w: &WorldV2| best_procurement(w, &w.polities["emp_0"], Milli::from_int(10), 1, &routes);
        assert!(choose(&w).is_none());
        crate::v2::catalog::publish(&mut w, "corp_0", "bp_corv", "lord", Milli::from_int(10), 30).unwrap();
        assert_eq!(choose(&w).unwrap().price_cap_per_ship, Milli::from_int(10));
        let d = w.ledger.demos.get_mut("bp_corv").unwrap();
        d.delta_v_milli = crate::v2::military::HOP_DELTA_V_COST_MILLI;
        assert!(choose(&w).is_none());
    }

    #[test]
    fn lord_procurement_ignores_import_duty() {
        let mut w=make_ai_world();
        let routes = StaticGalaxyRoutes::build(&w);
        let plan=|w:&WorldV2| best_procurement(w,&w.polities["emp_0"],Milli::from_int(50000),2,&routes).unwrap();
        w.rules_cfg.tariff_import_bp=[0;3];
        let a=plan(&w);
        w.rules_cfg.tariff_import_bp=[9000;3];
        assert_eq!(serde_json::to_value(a).unwrap(),serde_json::to_value(plan(&w)).unwrap());
    }

    #[test]
    fn unmatched_advertisement_cannot_force_an_overpriced_npc_award() {
        let mut w = make_ai_world();
        let awards = |w: &WorldV2| react_polity_daily(w, &w.polities["emp_0"])
            .iter().any(|(_,cmd)|matches!(cmd,SeatCommand::AwardRfq{..}));
        let t = w.contracts.tenders.get_mut("rfq_1").unwrap();
        t.created_day = w.clock.day - 4;
        t.matching_deadline_day = w.clock.day - 1;
        t.spec.deadline_day = w.clock.day + 90;
        t.spec.price_cap_per_ship = Milli::from_int(1000);
        t.npc_anchor.unit_price = Milli::from_int(1001);
        assert!(!awards(&w));
        w.contracts.tenders.get_mut("rfq_1").unwrap().npc_anchor.unit_price = Milli::from_int(1000);
        // A benchmark alone cannot sell a hull before contact.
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
        w.ledger.transfer(treasury, AccountId::Households("emp_0".into()),
            balance - Milli::from_int(1100), "previous commitments", None).unwrap();
        let commands = react_polity_daily(&w,&w.polities["emp_0"]);
        assert!(!commands.iter().any(|(_, cmd)| matches!(cmd,
            SeatCommand::AppointGovernor { .. } | SeatCommand::AwardRfq { .. })));
    }

    #[test]
    fn daily_and_monthly_parallel_ai_emit_valid_deterministic_commands() {
        let mut w = make_ai_world();
        // Set tender matching deadline to cover day 360.
        w.contracts.tenders.get_mut("rfq_1").unwrap().matching_deadline_day = w.clock.day + 3;

        // Missing stock is compatible with an advance order only when there
        // is time both for the delivery wave and for assembly.
        let bids = |w: &WorldV2| react_daily(w).iter().any(|(_, c)|
            matches!(c, SeatCommand::SubmitRfqQuote { .. }));
        w.contracts.tenders.get_mut("rfq_1").unwrap().spec.deadline_day =
            w.clock.day + crate::v2::types::DAYS_PER_MONTH_V2;
        assert!(!bids(&w));
        w.contracts.tenders.get_mut("rfq_1").unwrap().spec.deadline_day = w.clock.day + 420;
        assert!(bids(&w));
        for res in w.corps["corp_0"].blueprints["bp_corv"].specs.material_bom.keys() {
            use crate::v2::types::{ItemKey,LocationId};
            w.assets.add_stock(OwnerId::Market("emp_0".into()), LocationId::System("sys_0".into()),
                ItemKey::resource(res), None, Milli::from_int(10000)).unwrap();
        }
        let daily1 = react_daily(&w);
        let daily2 = react_daily(&w);
        assert_eq!(
            serde_json::to_string(&daily1).unwrap(),
            serde_json::to_string(&daily2).unwrap()
        );
        // Must auto-quote RFQ and appoint governor to vacant planet!
        assert!(daily1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::SubmitRfqQuote { .. })));
        assert!(daily1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::AppointGovernor { .. })));
        for (seat, cmd) in &daily1 {
            assert!(cmd.allowed_for(seat));
        }

        let weights = V2AiWeights::default();
        let monthly1 = plan_month_ai(&w, &weights);
        let monthly2 = plan_month_ai(&w, &weights);
        assert_eq!(
            serde_json::to_string(&monthly1).unwrap(),
            serde_json::to_string(&monthly2).unwrap()
        );
        // Must claim adjacent neutral system and save missing cruiser blueprint!
        assert!(monthly1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::ClaimSystem { .. })));
        assert!(monthly1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::SaveBlueprint { hull_class: HullClass::Cruiser, .. })));
        for (seat, cmd) in &monthly1 {
            assert!(cmd.allowed_for(seat));
        }
    }

    #[test]
    fn day1_emergency_enables_defense_credit_and_prevents_11_hop_zero_fuel_march() {
        let mut w = make_ai_world();
        // Extend map into an 11-hop chain: sys_0 (emp_0) - sys_1 (emp_0 border) - sys_2..sys_10 (neutral) - sys_11 (emp_1 cap)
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

        // Give emp_0 a crewed Corvette fleet at sys_0 (11 hops from sys_11, max dv ~12 one-way hops -> cannot round-trip 10 neutral hops!).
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

        // Rival declares war from 11 hops away (homeland not yet raided): fleet must stage to border port sys_1
        // and MUST NOT launch an 11-hop 0bp-fuel suicide march to sys_11!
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

        // Day-1 surprise raid hits owned border sys_1 (`blockaded_days = 1` / `homeland_threatened`):
        // AI must immediately schedule `mode: "war", defense_credit: true` on that day without waiting for month end!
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

        // emp_1 attacks emp_0, then emp_0 clears homeland, occupies enemy non-capital sys_1 with strong fleet & high support!
        crate::v2::military::set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();
        w.clock.day += 15; // past 7-day surprise window so homeland is safe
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

        // Inject extreme war fatigue (>= 8,500 bp): AI must offer peace and never re-emit SetWarGoal!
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
        // Give emp_0 direct_used == direct_limit (pl_0 under DirectRule) plus 4 already-owned frontier planets,
        // and monthly tax < 800 Cr floor (420 Cr/mo vs 800 Cr stock floor, which previously froze colonization!).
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
        // Make sys_1 owned with uncolonized habitable pl_1, and add a second uncolonized habitable pl_6 in sys_0.
        w.galaxy.systems.get_mut("sys_1").unwrap().owner_polity = Some("emp_0".into());
        w.galaxy.planets.get_mut("pl_1").unwrap().stage = ColonizationStage::Claimed;
        let mut pl6 = w.galaxy.planets["pl_1"].clone();
        pl6.id = "pl_6".into();
        pl6.system_id = "sys_0".into();
        w.galaxy.systems.get_mut("sys_0").unwrap().planet_ids.push("pl_6".into());
        w.galaxy.planets.insert("pl_6".into(), pl6);

        // Fund an unlanded capital family in `exchange.families` and give Polity ample treasury above 3-ship RFQ + floor.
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
        assert!(res.ok, "SettleSystem(feudal_fief) must execute cleanly: {}", res.message);

        // With no remaining unlanded capital families, next month must still colonize pl_1 via ColonizePlanet
        // even though monthly tax (420 Cr) < treasury floor (800 Cr)!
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
        // Peacetime polity with healthy treasury (>= 2,600 Cr) and low private capital (< 10,500 bp)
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

        // NullPolicyHost must be 100% bit-identical to pure-Rust plan_month_ai
        let mut null_host = crate::v2::policy_host::NullPolicyHost::official_base();
        let baseline = plan_month_ai(&w, &weights);
        let with_null = plan_month_ai_with_host(&w, &weights, &mut null_host);
        assert_eq!(
            serde_json::to_string(&baseline).unwrap(),
            serde_json::to_string(&with_null).unwrap()
        );

        // V2LuaPolicyHost must modulate peacetime tax stance to stimulate private capital
        let mut lua_host = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        let with_lua = plan_month_ai_with_host(&w, &weights, &mut lua_host);
        assert!(
            with_lua.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetPollTaxTier {
                    tier: crate::v2::types::PollTaxTier::Low | crate::v2::types::PollTaxTier::VeryLow
                }
            )),
            "Lua sovereign strategy must cut poll tax when peacetime private capital is low and treasury is healthy: {with_lua:?}"
        );
        assert!(
            with_lua.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetCityConsumptionTax { tax_bp, planet_id: None } if *tax_bp < 1_200
            )),
            "Lua sovereign strategy must cut city consumption tax under stimulate_private_capital: {with_lua:?}"
        );
    }

    #[test]
    fn daily_rfq_bid_multipliers_reflect_layer1_rfq_pricing_and_markup_weight_with_zero_lua() {
        let mut cfg = sc_v2_data::types::CompiledV2Data::official_base()
            .prm_and_pricing
            .rfq_pricing
            .clone();
        let mut weights = V2AiWeights::default();

        // Peacetime small hull with healthy cash reproduces exact (11_800, 10_800) baseline.
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&cfg, &weights, false, false, false),
            (11_800, 10_800)
        );
        // Monopoly hull + wartime boost margin to 1_800 + 1_200 + 900 = 3_900 -> 13_900.
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&cfg, &weights, true, true, false),
            (13_900, 10_800)
        );
        // Low cash applies -600 bp discount -> 11_200.
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&cfg, &weights, false, false, true),
            (11_200, 10_800)
        );
        // Overriding `corp_rfq_markup_bp` (+500 bp) and `rfq_pricing.min_margin_bp` shifts daily quotes directly.
        weights.corp_rfq_markup_bp += 500;
        cfg.min_margin_bp = 1_000;
        assert_eq!(
            compute_daily_rfq_bid_multipliers_bp(&cfg, &weights, false, false, false),
            (12_300, 11_000)
        );
    }
}
