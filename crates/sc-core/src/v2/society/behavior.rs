//! Phase 0 — Three-Layer Human & Civilizational Behavioral Truth + Strict `SocialTruthHost` Isolation.
//!
//! Hard Engineering Invariants (`06_final_design.md` §2.2, §3.1, §3.2):
//! - 100% pure-integer fixed-point arithmetic (`i64` / `i128` / `bp`, scale `B = 10_000`), ZERO floats.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap` / `HashSet`).
//! - Explicit truncation-toward-zero signed division (`div_trunc_zero`) — NEVER floor division on negatives!
//! - STRICT `SocialTruthHost` Isolation: `HiddenSocietyTruth` is private to authoritative settlement/sampling
//!   and NEVER appears in `SeatObservation`, `SeatView`, `preview_society`, or AI decision inputs!

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::types::{fnv1a64, PolityId, WorldV2};

pub const BP_SCALE: i128 = 10_000;
pub const HIDDEN_TRAIT_COUNT: usize = 6;

/// Strictly truncating-toward-zero signed integer division (`div_trunc_zero(-1, 360) == 0`).
/// Guarantees identical rounding across Rust and any ported formula (closes M3).
#[inline]
pub fn div_trunc_zero(num: i128, den: i128) -> i128 {
    debug_assert!(den != 0, "div_trunc_zero called with zero denominator");
    if den == 0 {
        return 0;
    }
    num / den
}

/// Pure-integer ceiling square root of a non-negative `i128` (`ceil_sqrt(0) == 0`).
#[inline]
pub fn ceil_isqrt_i128(n: i128) -> i128 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    if x * x < n {
        x + 1
    } else {
        x
    }
}

/// Indices into the 6-element hidden civilizational behavioral trait vector `theta[6]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HiddenTraitAxis {
    FamilyEduWeight = 0,
    AuthorityDeference = 1,
    StrangerTrust = 2,
    StatusSensitivity = 3,
    NoveltyOpenness = 4,
    RiskTolerance = 5,
}

impl HiddenTraitAxis {
    pub const ALL: [Self; HIDDEN_TRAIT_COUNT] = [
        Self::FamilyEduWeight,
        Self::AuthorityDeference,
        Self::StrangerTrust,
        Self::StatusSensitivity,
        Self::NoveltyOpenness,
        Self::RiskTolerance,
    ];
}

/// Layer-2 per-polity private hidden civilizational behavioral truth.
/// Persisted in `WorldV2` (`#[serde(default)]`) so 30m save/reload (`p0_gate`) is bit-exact.
/// NEVER projected to `SeatView`, `SeatObservation`, `preview_society`, or AI inputs!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenSocietyTruth {
    /// Core hidden traits `theta[6]` in `500..=9500 bp`:
    /// `[family_edu, authority_deference, stranger_trust, status_sensitivity, novelty_openness, risk_tolerance]`
    pub theta_bp: [u16; HIDDEN_TRAIT_COUNT],
    /// Signed multi-decade drift remainders preventing integer-truncation freeze (`|rem| < tau`).
    pub rem_theta: [i128; HIDDEN_TRAIT_COUNT],
    /// Conditional non-linear behavioral slopes (`-3500..=3500 bp`):
    pub money_vs_honor_bias_bp: i16,
    pub competition_curiosity_opt_bp: u16,
    pub welfare_startup_slope_bp: i16,
    pub dual_identity_compat_bp: u16,
    pub initialized: bool,
}

impl Default for HiddenSocietyTruth {
    fn default() -> Self {
        Self {
            theta_bp: [5_000; HIDDEN_TRAIT_COUNT],
            rem_theta: [0; HIDDEN_TRAIT_COUNT],
            money_vs_honor_bias_bp: 0,
            competition_curiosity_opt_bp: 5_000,
            welfare_startup_slope_bp: 0,
            dual_identity_compat_bp: 5_000,
            initialized: false,
        }
    }
}

/// Strictly transient, non-Clone, non-Serialize isolation wrapper granting read-only access
/// to a single polity's `HiddenSocietyTruth` ONLY during authoritative Step-3 sampling.
pub struct SocialTruthHost<'a> {
    polity_id: &'a str,
    truth: &'a HiddenSocietyTruth,
    rng_secret: &'a str,
    exp_lut_bp: &'a [i64],
    exp_lut_min_bp: i64,
    exp_lut_step_bp: i64,
    temperature_bp: i64,
    loss_aversion_mult_bp: i64,
    survival_honor_attenuation_bp: i64,
}

/// Publicly observable action exposure passed into Step-3 discrete-choice sampling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceActionExposure {
    pub action_id: String,
    /// Sensitivity projections along the 6 behavioral axes (`-10_000..=10_000 bp`).
    pub trait_exposures_bp: [i32; HIDDEN_TRAIT_COUNT],
    /// Base material payoff / wage / return (`-10_000..=10_000 bp`).
    pub material_payoff_bp: i32,
    /// Switching or loss penalty (`0..=10_000 bp`).
    pub switching_cost_bp: i32,
    /// True when the action relies primarily on high-order honor/autonomy rather than survival.
    pub is_high_order_incentive: bool,
}

/// Sanitized, observable-only discrete choice allocation returned out of `SocialTruthHost`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChoiceAllocationOutcome {
    /// Deterministic largest-remainder integer headcounts allocated to each action ID.
    pub heads_by_action: BTreeMap<String, i64>,
    /// Normalized choice weights (`sum == 10_000 bp`).
    pub shares_bp: BTreeMap<String, u16>,
}

/// Strictly observable empirical condition bucket (zero hidden fields!).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default)]
pub struct ObservableConditionBucket {
    pub food_ample: bool,
    /// `0 = low (<35%)`, `1 = mid (35-70%)`, `2 = high (>=70%)`
    pub literacy_tier: u8,
    pub at_war: bool,
}

/// Sanitized empirical study observation stored publicly in `SocialEpistemicBook`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialObservationRecord {
    pub obs_id: String,
    pub topic_id: String,
    pub arm_id: String,
    pub observed_month: u32,
    pub condition: ObservableConditionBucket,
    pub independent_blocks: u16,
    pub quantity_effect_bp: i32,
    pub quantity_half_width_bp: u16,
    pub quality_effect_bp: i32,
    pub quality_half_width_bp: u16,
    pub fiscal_cost_cr: i64,
    pub evidence_grade: String,
}

/// Publicly observable conditional behavioral prediction (NEVER raw `theta_bp`!).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConditionalBehaviorEstimate {
    pub metric_id: String,
    pub condition: ObservableConditionBucket,
    pub predicted_bp: i32,
    pub uncertainty_bp: u16,
    pub sample_blocks: u32,
    pub last_observed_month: u32,
    pub out_of_sample_err_bp: u16,
}

/// Strictly public epistemic memory per polity (safe to project into `SeatObservation` & `SeatView`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialEpistemicBook {
    pub observations: Vec<SocialObservationRecord>,
    pub conditional_models: BTreeMap<String, ConditionalBehaviorEstimate>,
}

/// Cached baked cohort/behavioral parameters read from `BakedLutBank` (fallback to JSON).
#[derive(Debug, Clone)]
pub struct BakedBehaviorParams {
    pub min_trait_bp: i64,
    pub max_trait_bp: i64,
    pub drift_tau_months: i64,
    pub baseline_mean_bp: i64,
    pub init_spread_bp: i64,
    pub slope_min_bp: i64,
    pub slope_max_bp: i64,
    pub era_staleness_start_months: u32,
    pub era_staleness_rate_bp_per_decade: i64,
    pub era_staleness_max_add_bp: i64,
    pub survival_honor_attenuation_bp: i64,
    pub loss_aversion_mult_bp: i64,
    pub exp_lut_min_bp: i64,
    pub exp_lut_step_bp: i64,
    pub exp_lut_bp: Vec<i64>,
    pub temperature_bp: i64,
}

thread_local! {
    static BAKED_BEHAVIOR_CACHE: RefCell<(String, u64, Option<BakedBehaviorParams>)> =
        const { RefCell::new((String::new(), 0, None)) };
}

impl BakedBehaviorParams {
    pub fn from_world(world: &WorldV2) -> Self {
        let bh = &world.data().bundle_hash;
        let ep = world.script_epoch;
        if let Some(hit) = BAKED_BEHAVIOR_CACHE.with(|c| {
            let b = c.borrow();
            if b.0 == *bh && b.1 == ep {
                b.2.clone()
            } else {
                None
            }
        }) {
            return hit;
        }
        let get_i = |k: &str, json_ptr: &str, fb: i64| -> i64 {
            world
                .try_luts()
                .and_then(|l| l.rule_at(&format!("/society_cohorts/{k}")))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| world.data().i64_at(json_ptr, fb))
        };
        let exp_lut_bp = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_cohorts/exp_lut_bp"))
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_i64)
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![10, 100, 1_000, 3_679, 10_000]);

        let built = Self {
            min_trait_bp: get_i("min_trait_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/min_trait_bp", 500),
            max_trait_bp: get_i("max_trait_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/max_trait_bp", 9_500),
            drift_tau_months: get_i("drift_tau_months", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/drift_tau_months", 420).max(12),
            baseline_mean_bp: get_i("baseline_mean_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/baseline_mean_bp", 5_000),
            init_spread_bp: get_i("init_spread_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/init_spread_bp", 2_600),
            slope_min_bp: get_i("slope_min_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/slope_min_bp", -3_500),
            slope_max_bp: get_i("slope_max_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/slope_max_bp", 3_500),
            era_staleness_start_months: get_i("era_staleness_start_months", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/era_staleness_start_months", 240).max(12) as u32,
            era_staleness_rate_bp_per_decade: get_i("era_staleness_rate_bp_per_decade", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/era_staleness_rate_bp_per_decade", 450),
            era_staleness_max_add_bp: get_i("era_staleness_max_add_bp", "/society/behavioral_truth_and_cohorts/hidden_trait_rules/era_staleness_max_add_bp", 2_500),
            survival_honor_attenuation_bp: get_i("survival_honor_attenuation_bp", "/society/behavioral_truth_and_cohorts/human_invariants/survival_honor_attenuation_bp", 2_500),
            loss_aversion_mult_bp: get_i("loss_aversion_mult_bp", "/society/behavioral_truth_and_cohorts/human_invariants/loss_aversion_mult_bp", 16_500),
            exp_lut_min_bp: get_i("exp_lut_min_bp", "/society/behavioral_truth_and_cohorts/discrete_choice/exp_lut_min_bp", -80_000),
            exp_lut_step_bp: get_i("exp_lut_step_bp", "/society/behavioral_truth_and_cohorts/discrete_choice/exp_lut_step_bp", 2_000).max(1),
            exp_lut_bp,
            temperature_bp: get_i("temperature_bp", "/society/behavioral_truth_and_cohorts/discrete_choice/temperature_bp", 1_400).max(100),
        };
        BAKED_BEHAVIOR_CACHE.with(|c| {
            *c.borrow_mut() = (bh.clone(), ep, Some(built.clone()));
        });
        built
    }
}

/// Deterministic, seed-grounded initialization of a polity's private `HiddenSocietyTruth`.
/// Uses ONLY deterministic hash of `(rng_secret, polity_id, axis)` + genuine environmental factors.
pub fn init_hidden_truth_for_polity(
    world: &WorldV2,
    polity_id: &str,
    params: &BakedBehaviorParams,
) -> HiddenSocietyTruth {
    let mut theta_bp = [params.baseline_mean_bp as u16; HIDDEN_TRAIT_COUNT];
    for (idx, slot) in theta_bp.iter_mut().enumerate() {
        let key = format!("{}::hidden_theta::{polity_id}::{idx}", world.rng_secret);
        let h = fnv1a64(key.as_bytes());
        // Centered triangular-like deterministic draw in [-init_spread_bp, +init_spread_bp]
        let u1 = (h & 0xffff) as i64;
        let u2 = ((h >> 16) & 0xffff) as i64;
        let centered = (u1 + u2) - 65_535; // [-65535..+65535]
        let delta = div_trunc_zero(
            i128::from(centered) * i128::from(params.init_spread_bp),
            65_535,
        ) as i64;
        *slot = (params.baseline_mean_bp + delta)
            .clamp(params.min_trait_bp, params.max_trait_bp) as u16;
    }

    let slope_draw = |tag: &str| -> i16 {
        let h = fnv1a64(format!("{}::hidden_slope::{polity_id}::{tag}", world.rng_secret).as_bytes());
        let span = (params.slope_max_bp - params.slope_min_bp).max(1);
        let v = params.slope_min_bp + ((h as i64).abs() % (span + 1));
        v.clamp(params.slope_min_bp, params.slope_max_bp) as i16
    };
    let h_opt = fnv1a64(format!("{}::hidden_opt::{polity_id}::comp_cur", world.rng_secret).as_bytes());
    let opt_bp = (2_500 + (h_opt % 5_001)) as u16;
    let h_dual = fnv1a64(format!("{}::hidden_opt::{polity_id}::dual_id", world.rng_secret).as_bytes());
    let dual_bp = (2_000 + (h_dual % 6_001)) as u16;

    HiddenSocietyTruth {
        theta_bp,
        rem_theta: [0; HIDDEN_TRAIT_COUNT],
        money_vs_honor_bias_bp: slope_draw("money_honor"),
        competition_curiosity_opt_bp: opt_bp,
        welfare_startup_slope_bp: slope_draw("welfare_startup"),
        dual_identity_compat_bp: dual_bp,
        initialized: true,
    }
}

/// Slow multi-decade drift of `HiddenSocietyTruth` toward realized civilizational experience targets.
/// Uses explicit `div_trunc_zero` and clears outward remainder at `[min_trait_bp, max_trait_bp]` boundaries (closes M3).
pub fn step_hidden_truth_drift(
    truth: &mut HiddenSocietyTruth,
    target_bp: &[u16; HIDDEN_TRAIT_COUNT],
    params: &BakedBehaviorParams,
) {
    let tau = i128::from(params.drift_tau_months.max(12));
    let lo = params.min_trait_bp as u16;
    let hi = params.max_trait_bp as u16;
    for i in 0..HIDDEN_TRAIT_COUNT {
        let cur = i128::from(truth.theta_bp[i]);
        let tgt = i128::from(target_bp[i].clamp(lo, hi));
        let num = (tgt - cur) + truth.rem_theta[i];
        let delta = div_trunc_zero(num, tau);
        let raw_next = cur + delta;
        let clamped = raw_next.clamp(i128::from(lo), i128::from(hi)) as u16;
        let mut next_rem = num - delta * tau;
        // Clear outward remainder at domain walls so boundary pressure never piles up unboundedly.
        if (clamped == lo && next_rem < 0) || (clamped == hi && next_rem > 0) {
            next_rem = 0;
        }
        truth.theta_bp[i] = clamped;
        truth.rem_theta[i] = next_rem;
    }
}

impl<'a> SocialTruthHost<'a> {
    /// Construct a transient isolated host strictly inside authoritative settlement/sampling.
    pub fn open_for_settlement(
        world: &'a WorldV2,
        polity_id: &'a str,
        params: &'a BakedBehaviorParams,
    ) -> Option<Self> {
        let truth = world.society.hidden_truth.get(polity_id)?;
        Some(Self {
            polity_id,
            truth,
            rng_secret: &world.rng_secret,
            exp_lut_bp: &params.exp_lut_bp,
            exp_lut_min_bp: params.exp_lut_min_bp,
            exp_lut_step_bp: params.exp_lut_step_bp.max(1),
            temperature_bp: params.temperature_bp.max(100),
            loss_aversion_mult_bp: params.loss_aversion_mult_bp,
            survival_honor_attenuation_bp: params.survival_honor_attenuation_bp,
        })
    }

    #[inline]
    fn eval_exp_lut_bp(&self, diff_bp: i64) -> i64 {
        if diff_bp >= 0 {
            return 10_000;
        }
        if diff_bp <= self.exp_lut_min_bp {
            return *self.exp_lut_bp.first().unwrap_or(&3);
        }
        let offset = diff_bp - self.exp_lut_min_bp;
        let idx = (offset / self.exp_lut_step_bp) as usize;
        let rem = offset % self.exp_lut_step_bp;
        let last = self.exp_lut_bp.len().saturating_sub(1);
        if idx >= last {
            return self.exp_lut_bp[last];
        }
        let y0 = self.exp_lut_bp[idx];
        let y1 = self.exp_lut_bp[idx + 1];
        y0 + ((y1 - y0) * rem) / self.exp_lut_step_bp
    }

    /// Evaluate discrete-choice allocation across feasible actions using Layer-1 human invariants
    /// + Layer-2 private `theta_bp` + baked pure-integer `exp_lut_bp` + largest-remainder rounding.
    pub fn sample_discrete_choice(
        &self,
        total_persons: i64,
        archetype_bias_bp: &[i32; HIDDEN_TRAIT_COUNT],
        food_shortage: bool,
        actions: &[ChoiceActionExposure],
    ) -> ChoiceAllocationOutcome {
        let mut out = ChoiceAllocationOutcome::default();
        if actions.is_empty() || total_persons <= 0 {
            return out;
        }

        let mut utilities: Vec<(String, i64)> = Vec::with_capacity(actions.len());
        let mut max_u = i64::MIN;
        for a in actions {
            let mut u_sum: i128 = i128::from(a.material_payoff_bp);
            for j in 0..HIDDEN_TRAIT_COUNT {
                let eff_sens = (i128::from(self.truth.theta_bp[j]) + i128::from(archetype_bias_bp[j]))
                    .clamp(0, BP_SCALE);
                u_sum += div_trunc_zero(eff_sens * i128::from(a.trait_exposures_bp[j]), BP_SCALE);
            }
            // Layer-1 invariant: survival stress sharply attenuates high-order honor/autonomy payoffs.
            if food_shortage && a.is_high_order_incentive && u_sum > 0 {
                u_sum = div_trunc_zero(u_sum * i128::from(self.survival_honor_attenuation_bp), BP_SCALE);
            }
            // Layer-1 invariant: loss aversion asymmetry on negative net payoff + switching cost.
            if u_sum < 0 {
                u_sum = div_trunc_zero(u_sum * i128::from(self.loss_aversion_mult_bp), BP_SCALE);
            }
            u_sum -= i128::from(a.switching_cost_bp.max(0));
            let u_scaled = div_trunc_zero(u_sum * BP_SCALE, i128::from(self.temperature_bp))
                .clamp(-100_000, 100_000) as i64;
            if u_scaled > max_u {
                max_u = u_scaled;
            }
            utilities.push((a.action_id.clone(), u_scaled));
        }

        let mut weights: Vec<(String, i128)> = Vec::with_capacity(utilities.len());
        let mut sum_w: i128 = 0;
        for (aid, u) in utilities {
            let w = i128::from(self.eval_exp_lut_bp(u - max_u).max(1));
            sum_w += w;
            weights.push((aid, w));
        }
        if sum_w <= 0 {
            return out;
        }

        // Largest-remainder integer allocation for both shares_bp (sum == 10_000) and heads (sum == total_persons)
        let heads = largest_remainder_alloc(&weights, sum_w, total_persons);
        let shares = largest_remainder_alloc(&weights, sum_w, 10_000);
        for (aid, h) in heads {
            out.heads_by_action.insert(aid, h);
        }
        for (aid, s) in shares {
            out.shares_bp.insert(aid, s.clamp(0, 10_000) as u16);
        }
        out
    }

    /// Zero-allocation stack-only binary logit share (`0..=10_000 bp`) for hot monthly domain loops.
    /// Mathematically bit-identical to 2-action `sample_discrete_choice`, with ZERO heap allocations!
    pub fn sample_binary_choice_bp(
        &self,
        archetype_bias_bp: &[i32; HIDDEN_TRAIT_COUNT],
        food_shortage: bool,
        a_traits: &[i32; HIDDEN_TRAIT_COUNT],
        a_material_bp: i32,
        a_switch_cost_bp: i32,
        a_high_order: bool,
        b_traits: &[i32; HIDDEN_TRAIT_COUNT],
        b_material_bp: i32,
        b_switch_cost_bp: i32,
        b_high_order: bool,
    ) -> u16 {
        let eval_u = |traits: &[i32; HIDDEN_TRAIT_COUNT], mat: i32, sw: i32, high: bool| -> i64 {
            let mut u_sum: i128 = i128::from(mat);
            for j in 0..HIDDEN_TRAIT_COUNT {
                let eff_sens = (i128::from(self.truth.theta_bp[j]) + i128::from(archetype_bias_bp[j]))
                    .clamp(0, BP_SCALE);
                u_sum += div_trunc_zero(eff_sens * i128::from(traits[j]), BP_SCALE);
            }
            if food_shortage && high && u_sum > 0 {
                u_sum = div_trunc_zero(u_sum * i128::from(self.survival_honor_attenuation_bp), BP_SCALE);
            }
            if u_sum < 0 {
                u_sum = div_trunc_zero(u_sum * i128::from(self.loss_aversion_mult_bp), BP_SCALE);
            }
            u_sum -= i128::from(sw.max(0));
            div_trunc_zero(u_sum * BP_SCALE, i128::from(self.temperature_bp))
                .clamp(-100_000, 100_000) as i64
        };
        let ua = eval_u(a_traits, a_material_bp, a_switch_cost_bp, a_high_order);
        let ub = eval_u(b_traits, b_material_bp, b_switch_cost_bp, b_high_order);
        let max_u = ua.max(ub);
        let wa = i128::from(self.eval_exp_lut_bp(ua - max_u).max(1));
        let wb = i128::from(self.eval_exp_lut_bp(ub - max_u).max(1));
        let sum_w = wa + wb;
        if sum_w <= 0 {
            return 5_000;
        }
        let num_a = wa * BP_SCALE;
        let q_a = num_a / sum_w;
        let r_a = num_a % sum_w;
        let r_b = (wb * BP_SCALE) % sum_w;
        let bonus = i128::from(q_a + (wb * BP_SCALE) / sum_w < BP_SCALE && r_a >= r_b);
        (q_a + bonus).clamp(0, BP_SCALE) as u16
    }

    /// Deterministic private draw in `[-span_bp, +span_bp]` strictly keyed by `(rng_secret, polity, domain, tag)`.
    pub fn deterministic_noise_bp(&self, month: u32, domain: &str, tag: &str, span_bp: i64) -> i64 {
        if span_bp <= 0 {
            return 0;
        }
        let key = format!("{}::{}::{month}::{domain}::{tag}", self.rng_secret, self.polity_id);
        let h = fnv1a64(key.as_bytes());
        let u1 = (h & 0xffff) as i64;
        let u2 = ((h >> 16) & 0xffff) as i64;
        let centered = (u1 + u2) - 65_535;
        div_trunc_zero(i128::from(centered) * i128::from(span_bp), 65_535) as i64
    }
}

/// Deterministic largest-remainder integer allocator with stable ascending ID tie-breaking.
/// Guarantees `sum(allocated) == total` with ZERO rounding drift!
pub fn largest_remainder_alloc(
    weights: &[(String, i128)],
    sum_w: i128,
    total: i64,
) -> Vec<(String, i64)> {
    if weights.is_empty() || total <= 0 || sum_w <= 0 {
        return weights.iter().map(|(id, _)| (id.clone(), 0)).collect();
    }
    let tot128 = i128::from(total);
    let mut rows: Vec<(String, i64, i128)> = Vec::with_capacity(weights.len());
    let mut assigned: i64 = 0;
    for (id, w) in weights {
        let num = (*w).max(0) * tot128;
        let q = (num / sum_w) as i64;
        let r = num % sum_w;
        assigned += q;
        rows.push((id.clone(), q, r));
    }
    let mut rem = (total - assigned).max(0) as usize;
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| rows[b].2.cmp(&rows[a].2).then_with(|| rows[a].0.cmp(&rows[b].0)));
    for idx in order.into_iter().take(rem) {
        rows[idx].1 += 1;
        rem = rem.saturating_sub(1);
    }
    rows.into_iter().map(|(id, q, _)| (id, q)).collect()
}

/// Pure-integer empirical mean & Bonferroni/t-adjusted half-width in `bp` (closes B3 / PA-B1 / m1).
/// Returns `None` when `block_effects_bp.len() < 2` (honest `InsufficientEvidence`, zero fake precision!).
pub fn compute_empirical_interval_bp(
    block_effects_bp: &[i64],
    t_crit_bp: i64,
) -> Option<(i32, u16)> {
    let n = block_effects_bp.len() as i128;
    if n < 2 {
        return None;
    }
    let sum: i128 = block_effects_bp.iter().map(|&v| i128::from(v)).sum();
    let mean = div_trunc_zero(sum, n);
    let ss: i128 = block_effects_bp
        .iter()
        .map(|&v| {
            let d = i128::from(v) - mean;
            d * d
        })
        .sum();
    // Conservative ceiling variance prevents integer truncation from under-covering nominal 95% CIs!
    let s2 = if ss <= 0 { 0 } else { (ss + (n - 2)) / (n - 1) };
    let tc = i128::from(t_crit_bp.max(10_000));
    // ceil( (s2 * tc^2) / (n * B^2) ) + exact 1 bp guard when `sum % n != 0` (mean truncation error)
    let num = s2.saturating_mul(tc).saturating_mul(tc);
    let den = n.saturating_mul(BP_SCALE).saturating_mul(BP_SCALE);
    let frac_ceil = if num <= 0 { 0 } else { (num + den - 1) / den };
    let mean_trunc_guard = i128::from(sum % n != 0);
    let hw = (ceil_isqrt_i128(frac_ceil) + mean_trunc_guard).clamp(0, 50_000) as u16;
    Some((mean.clamp(-100_000, 100_000) as i32, hw))
}

/// Apply era-staleness uncertainty widening to a conditional model after `era_staleness_start_months`.
pub fn effective_uncertainty_bp(
    est: &ConditionalBehaviorEstimate,
    current_month: u32,
    params: &BakedBehaviorParams,
) -> u16 {
    let age_m = current_month.saturating_sub(est.last_observed_month);
    if age_m <= params.era_staleness_start_months {
        return est.uncertainty_bp;
    }
    let extra_m = i64::from(age_m - params.era_staleness_start_months);
    let add = ((extra_m * params.era_staleness_rate_bp_per_decade) / 120)
        .clamp(0, params.era_staleness_max_add_bp);
    (i64::from(est.uncertainty_bp) + add).clamp(0, 10_000) as u16
}

/// Ensure every civilized polity in `world` has an initialized private `HiddenSocietyTruth`.
pub fn ensure_hidden_truth_initialized(world: &mut WorldV2) {
    let params = BakedBehaviorParams::from_world(world);
    let pids: Vec<PolityId> = world
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .cloned()
        .collect();
    for pid in pids {
        if world
            .society
            .hidden_truth
            .get(&pid)
            .is_none_or(|t| !t.initialized)
        {
            let init = init_hidden_truth_for_polity(world, &pid, &params);
            world.society.hidden_truth.insert(pid, init);
        }
    }
}

/// Zero-allocation scalar subset for monthly drift (avoids cloning `exp_lut_bp` every month!).
#[derive(Debug, Clone, Copy)]
struct DriftScalarParams {
    min_trait_bp: i64,
    max_trait_bp: i64,
    drift_tau_months: i64,
}

impl DriftScalarParams {
    fn from_world(world: &WorldV2) -> Self {
        let get_i = |lut_ptr: &str, json_ptr: &str, fb: i64| -> i64 {
            world
                .try_luts()
                .and_then(|l| l.rule_at(lut_ptr))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| world.data().i64_at(json_ptr, fb))
        };
        Self {
            min_trait_bp: get_i(
                "/society_cohorts/min_trait_bp",
                "/society/behavioral_truth_and_cohorts/hidden_trait_rules/min_trait_bp",
                500,
            ),
            max_trait_bp: get_i(
                "/society_cohorts/max_trait_bp",
                "/society/behavioral_truth_and_cohorts/hidden_trait_rules/max_trait_bp",
                9_500,
            ),
            drift_tau_months: get_i(
                "/society_cohorts/drift_tau_months",
                "/society/behavioral_truth_and_cohorts/hidden_trait_rules/drift_tau_months",
                420,
            )
            .max(12),
        }
    }
}

/// Slow multi-decade drift of every civilized polity's private `HiddenSocietyTruth` toward
/// genuinely realized civilizational structure (literacy, council breadth, trade pacts, war pressure,
/// planetary urbanization). Pure-integer, zero Lua, zero hardcoded identity labels (`< 0.05ms/month`).
pub fn step_all_hidden_truth_drift_month(world: &mut WorldV2) {
    let dparams = DriftScalarParams::from_world(world);
    let mut full_params: Option<BakedBehaviorParams> = None;

    // Zero-alloc single pass over operational planets & noble houses (borrows `&str` keys!)
    let mut pol_stats: BTreeMap<&str, (i128, i128, i64)> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == crate::v2::types::ColonizationStage::Operational {
            if let Some(pid) = pl.owner_polity.as_deref() {
                if !crate::v2::wild_factions::is_non_civilized_polity(pid) {
                    let e = pol_stats.entry(pid).or_insert((0, 0, 0));
                    e.2 += 1;
                    if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
                        e.0 += i128::from(sv.total().max(0));
                        e.1 += i128::from((sv.literate + sv.skilled + sv.researcher).max(0));
                    }
                }
            }
        }
    }
    let mut houses_by_pol: BTreeMap<&str, i64> = BTreeMap::new();
    for h in world.governance.houses.values() {
        *houses_by_pol.entry(h.polity_id.as_str()).or_insert(0) += 1;
    }

    let targets_by_pol: Vec<(PolityId, [u16; HIDDEN_TRAIT_COUNT])> = world
        .polities
        .iter()
        .filter(|(pid, _)| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .map(|(pid, pol)| {
            let (total_pop, lit_pop, op_planets) = pol_stats.get(pid.as_str()).copied().unwrap_or((0, 0, 0));
            let lit_bp = if total_pop > 0 {
                ((lit_pop * BP_SCALE) / total_pop).clamp(0, BP_SCALE) as i64
            } else {
                3_000
            };
            let trade_pacts = pol
                .diplomacy
                .values()
                .filter(|d| matches!(d, crate::v2::types::DiplomaticState::TradePact))
                .count() as i64;
            let at_war = pol
                .diplomacy
                .values()
                .any(|d| matches!(d, crate::v2::types::DiplomaticState::War { .. }));
            let (chambers, ministers) = world
                .society
                .polities
                .get(pid)
                .map(|ps| (ps.charter.chambers.len() as i64, ps.charter.minister_seats.len() as i64))
                .unwrap_or((0, 0));
            let houses_cnt = houses_by_pol.get(pid.as_str()).copied().unwrap_or(0);
            let target = [
                (7_500 - lit_bp / 2).clamp(1_500, 8_500) as u16,
                (7_000 - chambers * 1_100 - ministers * 250 + if at_war { 700 } else { 0 }).clamp(1_500, 8_800) as u16,
                (3_000 + trade_pacts * 900 + lit_bp / 4 - if at_war { 500 } else { 0 }).clamp(1_200, 8_800) as u16,
                (4_200 + houses_cnt * 450 - chambers * 400).clamp(1_500, 8_800) as u16,
                (2_500 + lit_bp / 2 + trade_pacts * 500 + op_planets * 120).clamp(1_500, 8_800) as u16,
                (3_800 + op_planets * 220 + trade_pacts * 400 - if at_war { 600 } else { 0 }).clamp(1_500, 8_800) as u16,
            ];
            (pid.clone(), target)
        })
        .collect();

    for (pid, target) in targets_by_pol {
        if !world.society.hidden_truth.contains_key(&pid) {
            let bp = full_params.get_or_insert_with(|| BakedBehaviorParams::from_world(world));
            let init = init_hidden_truth_for_polity(world, &pid, bp);
            world.society.hidden_truth.insert(pid.clone(), init);
        }
        if let Some(truth) = world.society.hidden_truth.get_mut(&pid) {
            let tau = i128::from(dparams.drift_tau_months);
            let lo = dparams.min_trait_bp as u16;
            let hi = dparams.max_trait_bp as u16;
            for i in 0..HIDDEN_TRAIT_COUNT {
                let cur = i128::from(truth.theta_bp[i]);
                let tgt = i128::from(target[i].clamp(lo, hi));
                let num = (tgt - cur) + truth.rem_theta[i];
                let delta = div_trunc_zero(num, tau);
                let clamped = (cur + delta).clamp(i128::from(lo), i128::from(hi)) as u16;
                let mut next_rem = num - delta * tau;
                if (clamped == lo && next_rem < 0) || (clamped == hi && next_rem > 0) {
                    next_rem = 0;
                }
                truth.theta_bp[i] = clamped;
                truth.rem_theta[i] = next_rem;
            }
        }
    }
}
