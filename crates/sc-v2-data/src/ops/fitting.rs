//! Pure-integer empirical physics fitting, `Q30` `i128` `LDLᵀ` solver, bounded 112-slot raw
//! observation pool, tiered model selection (`M0..M4`), sparse anomaly clustering, and 1-shot
//! independent confirmation (`06_final_design.md §4.1–§4.2`).
//!
//! Hard architectural invariants:
//! - STRICTLY ZERO `f32`/`f64`, ZERO `HashMap`/`HashSet`.
//! - NEVER passes bucket centroids into regression (`coverage_hist` is display-only).
//! - NEVER inverts `A` and NEVER clamps negative variance to 0 (forward-sub sum-of-squares leverage).
//! - ZERO hidden truth fields anywhere in `FittedDomainModel` or its projections.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ops::lut::BakedLutBank;
use crate::ops::math::{
    div_round_i128, isqrt_i64, isqrt_u128, log2_q24, lorentzian_1d_bp, lorentzian_2d_bp, mul_bp,
    Q24_ONE,
};
use crate::types::CompiledV2Data;
use std::sync::OnceLock;

pub const Q30_SHIFT: u32 = 30;
pub const Q30_ONE: i128 = 1i128 << Q30_SHIFT;
pub const BP_ONE: i64 = 10_000;
pub const FEATURE_CENTER_BP: i64 = 5_000;
pub const W_NORM_BP: i64 = 10_000;
pub const MIN_RIDGE_LAMBDA_BP: i64 = 500;

pub const STRATIFIED_CAP: usize = 64;
pub const CALIBRATION_RING_CAP: usize = 32;
pub const LANDMARKS_CAP: usize = 16;
pub const POOL_TOTAL_CAP: usize = STRATIFIED_CAP + CALIBRATION_RING_CAP + LANDMARKS_CAP;

pub const MAD_FLOOR_BP: i64 = 150;
pub const ANOMALY_RADIUS_BP: i64 = 600;
pub const ANOMALY_SIGMA_NUM: i64 = 28; // +2.8 * max(MAD_raw, 150 bp)
pub const ANOMALY_SIGMA_DEN: i64 = 10;
pub const MAX_ANOMALY_CLUSTERS: usize = 3;
pub const M3_WIDTHS_BP: [i64; 2] = [500, 1_100];

pub const FAILURE_OK: u8 = 0;
pub const FAILURE_THERMAL_CLIFF: u8 = 1;
pub const FAILURE_STRESS_FRACTURE: u8 = 2;
pub const FAILURE_RESONANCE_TRIP: u8 = 3;

pub const SOURCE_BENCH: u8 = 0;
pub const SOURCE_SEA_TRIAL: u8 = 1;
pub const SOURCE_WRECKAGE: u8 = 2;
pub const SOURCE_RELIC: u8 = 3;

/// Pure-integer empirical regression, anomaly clustering, failure risk, uncertainty, and
/// slice/probe hyperparameters loaded from `data/v2/physics/subtypes_and_fitting.json`
/// (`fitting`) or `BakedLutBank.baked_rules["fitting_cfg"]` (`baked_finance_science.lua`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FittingConfig {
    pub bp_one: i64,
    pub feature_center_bp: i64,
    pub w_norm_bp: i64,
    pub min_ridge_lambda_bp: i64,
    pub min_pivot_bp: i64,
    pub stratified_cap: usize,
    pub calibration_ring_cap: usize,
    pub landmarks_cap: usize,
    pub pool_total_cap: usize,
    pub mad_floor_bp: i64,
    pub anomaly_radius_bp: i64,
    pub anomaly_sigma_num: i64,
    pub anomaly_sigma_den: i64,
    pub anomaly_min_members: usize,
    pub max_anomaly_clusters: usize,
    pub m3_widths_bp: Vec<i64>,
    pub m2_min_span_bp: i64,
    pub m2_edge_margin_bp: i64,
    pub m2_max_knots: usize,
    pub m2_min_active_span_bp: i64,
    pub cold_start_min_ok: usize,
    pub m4_min_coupling_span_bp: i64,
    pub confirmation_near_radius_bp: i64,
    pub failure_scale_div: i64,
    pub failure_mat_mismatch_pen_bp: i64,
    pub failure_lorentz_width_bp: i64,
    pub failure_cliff_dx2_bp: i64,
    pub failure_obs_weight_min_bp: i64,
    pub failure_obs_weight_max_bp: i64,
    pub failure_instab_precursor_floor_bp: i64,
    pub failure_instab_precursor_cap_bp: i64,
    pub failure_prior_n_bp: i64,
    pub failure_prior_f_bp: i64,
    pub failure_sd_mult_pct: i64,
    pub failure_min_half_width_bp: i64,
    pub neighborhood_cov_radius_bp: i64,
    pub cliff_break_high_fail_bp: i64,
    pub cliff_break_near_fail_bp: i64,
    pub cliff_break_near_radius_bp: i64,
    pub unobserved_uncertainty_bp: i64,
    pub mad_sigma_scale_bp: i64,
    pub max_var_mult_bp: i64,
    pub pred_band_mult_pct: i64,
    pub extrap_max_dist_bp: i64,
    pub extrap_slope_pct: i64,
    pub extrap_base_add_bp: i64,
    pub max_uncertainty_bp: i64,
    pub slice_x1_start_bp: i64,
    pub slice_x1_end_bp: i64,
    pub slice_x1_step_bp: i64,
    pub probe_grid_x1_start_bp: i64,
    pub probe_grid_x1_end_bp: i64,
    pub probe_grid_x1_step_bp: i64,
    pub probe_grid_x2_start_bp: i64,
    pub probe_grid_x2_end_bp: i64,
    pub probe_grid_x2_step_bp: i64,
    pub conservative_default_x1_bp: i64,
    pub conservative_max_fail_bp: i64,
    pub conservative_unc_div: i64,
    pub balanced_default_x1_bp: i64,
    pub balanced_confirm_max_fail_lower_bp: i64,
    pub balanced_unc_div: i64,
    pub gate_fail_num: i64,
    pub gate_fail_den: i64,
    pub frontier_default_x1_bp: i64,
    pub frontier_novel_radius_bp: i64,
    pub frontier_novel_bonus_bp: i64,
    pub frontier_unc_mult: i64,
    pub best_op_default_x1_bp: i64,
    pub best_op_unc_div: i64,
    pub best_op_extrap_pen_bp: i64,
}

static OFFICIAL_BASE_FITTING_CFG: OnceLock<FittingConfig> = OnceLock::new();

impl FittingConfig {
    pub fn from_json_value(v: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(v.clone()).ok()
    }

    pub fn from_data(data: &CompiledV2Data) -> Self {
        data.section("/physics/subtypes_and_fitting/fitting")
            .and_then(Self::from_json_value)
            .expect("data/v2/physics/subtypes_and_fitting.json must contain valid `fitting` section")
    }

    pub fn from_bundle(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        if let Some(cfg) = luts
            .and_then(|l| l.rule_at("/fitting_cfg"))
            .and_then(Self::from_json_value)
        {
            return cfg;
        }
        Self::from_data(data)
    }

    pub fn official_base() -> &'static Self {
        OFFICIAL_BASE_FITTING_CFG.get_or_init(|| Self::from_data(CompiledV2Data::official_base_static()))
    }
}

/// Immutable raw empirical observation recorded by bench test, sea trial, wreckage, or relic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    /// Operating intensity coordinate (`0..=10_000 bp`).
    pub x1_bp: i64,
    /// Tuning / harmonic coordinate (`0..=10_000 bp`).
    pub x2_bp: i64,
    /// Chassis scale factor (`1_000..=30_000 bp`).
    pub scale_bp: i64,
    /// Material family index (`0..=3`).
    pub material_idx: u8,
    /// Coupled upstream domain 1 level in `bp`.
    pub u1_bp: i64,
    /// Coupled upstream domain 2 level in `bp`.
    pub u2_bp: i64,
    /// Measured yield in `bp`.
    pub y_bp: i64,
    /// Measured heat load modifier in `bp`.
    pub heat_bp: i64,
    /// Measured instability telemetry in `bp`.
    pub instability_bp: i64,
    /// `0 = ok`, `1 = thermal_cliff`, `2 = stress_fracture`, `3 = resonance_trip`.
    pub failure_code: u8,
    /// Observation noise tier (lower is cleaner).
    pub noise_tier: u8,
    /// Sample weight in `bp` (`10_000 == 1.0x`).
    pub weight_bp: u32,
    /// `0 = bench`, `1 = sea_trial`, `2 = wreckage`, `3 = relic`.
    pub source_kind: u8,
    /// Simulation day when recorded.
    pub day: u64,
}

/// Strictly bounded 112-slot immutable raw observation pool (`64 + 32 + 16`).
///
/// The three storage slots are strictly disjoint (zero duplicate counting, zero centroid merging).
/// `coverage_hist` is a lightweight 4×4 display grid ONLY and is NEVER passed into regression.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObservationPool {
    /// Deterministic spatial/source stratified retention (`cap = 64`).
    pub stratified: Vec<Observation>,
    /// Strictly unmerged FIFO ring buffer for CLT-free `MAD_raw` (`cap = 32`).
    pub calibration_ring: Vec<Observation>,
    /// Protected confirmed extrema, cliff boundaries, and multi-scale sea trials (`cap = 16`).
    pub landmarks: Vec<Observation>,
    /// Lightweight 4×4 spatial coverage grid count ONLY for UI/AI coverage display.
    pub coverage_hist: [u16; 16],
    /// Monotonic count of total raw observations ever inserted.
    pub total_inserted: u64,
}

#[inline]
fn coverage_cell(x1_bp: i64, x2_bp: i64) -> usize {
    let bx = (x1_bp.clamp(0, 9_999) / 2_500) as usize;
    let by = (x2_bp.clamp(0, 9_999) / 2_500) as usize;
    (by * 4 + bx).min(15)
}

#[inline]
fn dist_sq_2d(ax1: i64, ax2: i64, bx1: i64, bx2: i64) -> i128 {
    let dx1 = (ax1 - bx1) as i128;
    let dx2 = (ax2 - bx2) as i128;
    dx1 * dx1 + dx2 * dx2
}

impl ObservationPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert an immutable raw observation into the bounded 112-slot pool.
    pub fn insert(&mut self, obs: Observation, is_landmark: bool) {
        self.insert_with_cfg(obs, is_landmark, FittingConfig::official_base());
    }

    /// Insert an immutable raw observation using explicit `FittingConfig` pool capacities.
    pub fn insert_with_cfg(&mut self, obs: Observation, is_landmark: bool, cfg: &FittingConfig) {
        let cell = coverage_cell(obs.x1_bp, obs.x2_bp);
        self.coverage_hist[cell] = self.coverage_hist[cell].saturating_add(1);
        self.total_inserted = self.total_inserted.saturating_add(1);

        if is_landmark {
            if let Some(evicted) = insert_landmark_bounded(&mut self.landmarks, obs, cfg) {
                insert_stratified_bounded(&mut self.stratified, evicted, cfg);
            }
            return;
        }

        self.calibration_ring.push(obs);
        if self.calibration_ring.len() > cfg.calibration_ring_cap {
            let evicted = self.calibration_ring.remove(0);
            let promote_landmark = self.landmarks.len() < cfg.landmarks_cap
                && (evicted.failure_code != FAILURE_OK
                    || evicted.source_kind == SOURCE_SEA_TRIAL
                    || evicted.source_kind == SOURCE_RELIC);
            if promote_landmark {
                self.landmarks.push(evicted);
            } else {
                insert_stratified_bounded(&mut self.stratified, evicted, cfg);
            }
        }
    }

    /// Return references to all stored raw immutable observations (`<= 112`, zero duplicates).
    pub fn all_observations(&self) -> Vec<&Observation> {
        let mut out =
            Vec::with_capacity(self.stratified.len() + self.calibration_ring.len() + self.landmarks.len());
        out.extend(self.stratified.iter());
        out.extend(self.calibration_ring.iter());
        out.extend(self.landmarks.iter());
        out
    }

    /// CLT-free raw Median Absolute Deviation (`MAD_raw`) over unmerged `calibration_ring` observations.
    /// Falls back to `all_observations()` ONLY if `calibration_ring` is empty.
    pub fn mad_raw_bp<F>(&self, pred_fn: F) -> i64
    where
        F: Fn(&Observation) -> i64,
    {
        let mut residuals: Vec<i64> = self
            .calibration_ring
            .iter()
            .filter(|o| o.failure_code == FAILURE_OK && o.weight_bp > 0)
            .map(|o| o.y_bp - pred_fn(o))
            .collect();

        if residuals.is_empty() {
            residuals = self
                .calibration_ring
                .iter()
                .filter(|o| o.weight_bp > 0)
                .map(|o| o.y_bp - pred_fn(o))
                .collect();
        }
        if residuals.is_empty() {
            residuals = self
                .all_observations()
                .into_iter()
                .filter(|o| o.failure_code == FAILURE_OK && o.weight_bp > 0)
                .map(|o| o.y_bp - pred_fn(o))
                .collect();
        }
        if residuals.is_empty() {
            return 0;
        }
        // Median absolute raw residual around `pred_fn`: 50% outlier breakdown point, CLT-free,
        // and immune to bimodal tie collapse (e.g. >50% of discrete ±c points sharing one sign).
        let mut abs_res: Vec<i64> = residuals.into_iter().map(i64::abs).collect();
        abs_res.sort_unstable();
        median_sorted(&abs_res)
    }

    /// Count of independent weighted raw observations retained in the pool.
    pub fn independent_count(&self) -> usize {
        self.all_observations()
            .into_iter()
            .filter(|o| o.weight_bp > 0)
            .count()
    }

    /// Count of distinct chassis scale values represented among retained observations.
    pub fn distinct_scale_count(&self) -> usize {
        let mut scales = BTreeSet::new();
        for o in self.all_observations() {
            if o.weight_bp > 0 {
                scales.insert(o.scale_bp);
            }
        }
        scales.len()
    }

    /// True if at least one observation lies within Euclidean radius `radius_bp` of `(x1_bp, x2_bp)`.
    pub fn has_neighborhood_coverage(&self, x1_bp: i64, x2_bp: i64, radius_bp: i64) -> bool {
        let r = radius_bp.max(0) as i128;
        let r2 = r * r;
        self.all_observations()
            .into_iter()
            .any(|o| o.weight_bp > 0 && dist_sq_2d(o.x1_bp, o.x2_bp, x1_bp, x2_bp) <= r2)
    }

    /// True if at least one non-failed observation lies within `radius_bp` of `(x1_bp, x2_bp)`.
    pub fn has_ok_neighborhood_coverage(&self, x1_bp: i64, x2_bp: i64, radius_bp: i64) -> bool {
        let r = radius_bp.max(0) as i128;
        let r2 = r * r;
        self.all_observations().into_iter().any(|o| {
            o.failure_code == FAILURE_OK
                && o.weight_bp > 0
                && dist_sq_2d(o.x1_bp, o.x2_bp, x1_bp, x2_bp) <= r2
        })
    }
}

fn median_sorted(sorted: &[i64]) -> i64 {
    let n = sorted.len();
    if n == 0 {
        return 0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        let a = sorted[n / 2 - 1] as i128;
        let b = sorted[n / 2] as i128;
        div_round_i128(a + b, 2) as i64
    }
}

fn insert_landmark_bounded(
    landmarks: &mut Vec<Observation>,
    obs: Observation,
    cfg: &FittingConfig,
) -> Option<Observation> {
    landmarks.push(obs);
    if landmarks.len() <= cfg.landmarks_cap {
        return None;
    }

    // Protect global min/max yield, unique failure codes, and unique scales; evict most redundant interior landmark.
    let min_y = landmarks.iter().map(|o| o.y_bp).min().unwrap_or(0);
    let max_y = landmarks.iter().map(|o| o.y_bp).max().unwrap_or(0);
    let mut scale_counts: BTreeMap<i64, usize> = BTreeMap::new();
    let mut fail_counts: BTreeMap<u8, usize> = BTreeMap::new();
    for o in landmarks.iter() {
        *scale_counts.entry(o.scale_bp).or_insert(0) += 1;
        *fail_counts.entry(o.failure_code).or_insert(0) += 1;
    }

    let mut evict_idx = 0usize;
    let mut best_evict_key = (u8::MAX, i128::MAX, u64::MAX, usize::MAX);
    for (i, oi) in landmarks.iter().enumerate() {
        let is_extremum = (oi.y_bp == min_y || oi.y_bp == max_y) && oi.failure_code == FAILURE_OK;
        let unique_scale = scale_counts.get(&oi.scale_bp).copied().unwrap_or(0) <= 1;
        let unique_fail = fail_counts.get(&oi.failure_code).copied().unwrap_or(0) <= 1;
        let protection_tier: u8 = if is_extremum {
            3
        } else if unique_scale || unique_fail {
            2
        } else if oi.source_kind == SOURCE_SEA_TRIAL || oi.failure_code != FAILURE_OK {
            1
        } else {
            0
        };
        let mut nearest_d2 = i128::MAX;
        for (j, oj) in landmarks.iter().enumerate() {
            if i == j {
                continue;
            }
            let ds = ((oi.scale_bp - oj.scale_bp) / cfg.failure_scale_div.max(1)) as i128;
            let d2 = dist_sq_2d(oi.x1_bp, oi.x2_bp, oj.x1_bp, oj.x2_bp) + ds * ds;
            if d2 < nearest_d2 {
                nearest_d2 = d2;
            }
        }
        // Lower key = preferred eviction (lowest protection, closest neighbor, oldest day).
        let key = (protection_tier, nearest_d2, oi.day, i);
        if key < best_evict_key {
            best_evict_key = key;
            evict_idx = i;
        }
    }
    Some(landmarks.remove(evict_idx))
}

fn insert_stratified_bounded(
    stratified: &mut Vec<Observation>,
    obs: Observation,
    cfg: &FittingConfig,
) {
    stratified.push(obs);
    if stratified.len() <= cfg.stratified_cap {
        return;
    }

    let mut cell_counts = [0usize; 16];
    let mut scale_counts: BTreeMap<i64, usize> = BTreeMap::new();
    let mut source_counts = [0usize; 4];
    for o in stratified.iter() {
        cell_counts[coverage_cell(o.x1_bp, o.x2_bp)] += 1;
        *scale_counts.entry(o.scale_bp).or_insert(0) += 1;
        source_counts[(o.source_kind as usize).min(3)] += 1;
    }

    let mut evict_idx = 0usize;
    // Higher cell occupancy (negated), lower protection, smaller nearest-neighbor distance, older day.
    let mut best_key = (u8::MAX, isize::MAX, i128::MAX, u64::MAX, usize::MAX);
    for (i, oi) in stratified.iter().enumerate() {
        let cell = coverage_cell(oi.x1_bp, oi.x2_bp);
        let c_cnt = cell_counts[cell];
        let unique_cell = c_cnt <= 1;
        let unique_scale = scale_counts.get(&oi.scale_bp).copied().unwrap_or(0) <= 1;
        let unique_source = source_counts[(oi.source_kind as usize).min(3)] <= 1;
        let prot: u8 = if unique_cell || unique_scale {
            2
        } else if unique_source || oi.failure_code != FAILURE_OK {
            1
        } else {
            0
        };
        let mut nearest_d2 = i128::MAX;
        for (j, oj) in stratified.iter().enumerate() {
            if i == j {
                continue;
            }
            if coverage_cell(oj.x1_bp, oj.x2_bp) == cell {
                let d2 = dist_sq_2d(oi.x1_bp, oi.x2_bp, oj.x1_bp, oj.x2_bp);
                if d2 < nearest_d2 {
                    nearest_d2 = d2;
                }
            }
        }
        let key = (prot, -(c_cnt as isize), nearest_d2, oi.day, i);
        if key < best_key {
            best_key = key;
            evict_idx = i;
        }
    }
    stratified.remove(evict_idx);
}

// =============================================================================
// Q30 (1i128 << 30) Pure-Integer LDLᵀ Factorization, Solve & Non-Negative Leverage
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FitError {
    IllConditioned,
    InsufficientData,
    DimensionMismatch,
}

/// High-precision `Q30` (`1 << 30`) `LDLᵀ` factorization (`A = L * diag(D) * Lᵀ`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LdltFactor {
    pub dim: usize,
    pub l_q30: Vec<Vec<i128>>,
    pub d_q30: Vec<i128>,
}

/// Overflow-safe `Q30` fixed-point multiply `round(a * b / 2^30)`.
#[inline]
pub fn mul_q30_checked(a: i128, b: i128) -> Result<i128, FitError> {
    if let Some(prod) = a.checked_mul(b) {
        return Ok(div_round_i128(prod, Q30_ONE));
    }
    // Split `a = a_hi * 2^30 + a_lo` so large magnitudes never overflow `i128`.
    let a_hi = a / Q30_ONE;
    let a_lo = a % Q30_ONE;
    let hi_term = a_hi.checked_mul(b).ok_or(FitError::IllConditioned)?;
    let lo_term = if let Some(p) = a_lo.checked_mul(b) {
        div_round_i128(p, Q30_ONE)
    } else {
        let b_hi = b / Q30_ONE;
        let b_lo = b % Q30_ONE;
        a_lo.checked_mul(b_hi)
            .ok_or(FitError::IllConditioned)?
            .checked_add(div_round_i128(
                a_lo.checked_mul(b_lo).ok_or(FitError::IllConditioned)?,
                Q30_ONE,
            ))
            .ok_or(FitError::IllConditioned)?
    };
    hi_term.checked_add(lo_term).ok_or(FitError::IllConditioned)
}

/// Overflow-safe `Q30` fixed-point divide `round(num * 2^30 / den)` (`den > 0`).
#[inline]
pub fn div_q30_checked(num: i128, den: i128) -> Result<i128, FitError> {
    if den <= 0 {
        return Err(FitError::IllConditioned);
    }
    if let Some(scaled) = num.checked_mul(Q30_ONE) {
        return Ok(div_round_i128(scaled, den));
    }
    // Split `num = q * den + r` so `num * Q30_ONE / den = q * Q30_ONE + (r * Q30_ONE) / den`.
    let q = num / den;
    let r = num % den;
    let q_scaled = q.checked_mul(Q30_ONE).ok_or(FitError::IllConditioned)?;
    let rem_scaled = if let Some(p) = r.checked_mul(Q30_ONE) {
        div_round_i128(p, den)
    } else {
        let den_sh = den >> Q30_SHIFT;
        if den_sh == 0 {
            return Err(FitError::IllConditioned);
        }
        div_round_i128(r, den_sh)
    };
    q_scaled.checked_add(rem_scaled).ok_or(FitError::IllConditioned)
}

/// Factorize symmetric positive-definite matrix `a_q30` (`n × n`, scaled by `Q30_ONE`)
/// into `L * diag(D) * Lᵀ` with strict pivot lower bound `D[j] >= d_min_q30`.
///
/// Any pivot `<= 0` or `< d_min_q30` immediately returns `Err(FitError::IllConditioned)`
/// so callers deterministically step down rather than clamping negative variance!
pub fn ldlt_factorize_q30(a_q30: &[Vec<i128>], d_min_q30: i128) -> Result<LdltFactor, FitError> {
    let n = a_q30.len();
    if n == 0 {
        return Err(FitError::InsufficientData);
    }
    for row in a_q30 {
        if row.len() != n {
            return Err(FitError::DimensionMismatch);
        }
    }

    let mut l_q30 = vec![vec![0i128; n]; n];
    let mut d_q30 = vec![0i128; n];
    let mut v = vec![0i128; n];
    let min_pivot = d_min_q30.max(1);

    for j in 0..n {
        for k in 0..j {
            v[k] = mul_q30_checked(l_q30[j][k], d_q30[k])?;
        }
        let mut d_j = a_q30[j][j];
        for k in 0..j {
            let term = mul_q30_checked(l_q30[j][k], v[k])?;
            d_j = d_j.checked_sub(term).ok_or(FitError::IllConditioned)?;
        }
        if d_j < min_pivot {
            return Err(FitError::IllConditioned);
        }
        d_q30[j] = d_j;
        l_q30[j][j] = Q30_ONE;

        for i in (j + 1)..n {
            let mut s_ij = a_q30[i][j];
            for k in 0..j {
                let term = mul_q30_checked(l_q30[i][k], v[k])?;
                s_ij = s_ij.checked_sub(term).ok_or(FitError::IllConditioned)?;
            }
            l_q30[i][j] = div_q30_checked(s_ij, d_j)?;
        }
    }

    Ok(LdltFactor {
        dim: n,
        l_q30,
        d_q30,
    })
}

/// Solve `A x = b` in `Q30` given `LdltFactor` (`A = L D Lᵀ`).
pub fn ldlt_solve_q30(factor: &LdltFactor, b_q30: &[i128]) -> Vec<i128> {
    let n = factor.dim;
    if n == 0 || b_q30.len() != n {
        return vec![0; n];
    }

    // 1. Forward substitution: L y = b
    let mut y = vec![0i128; n];
    for i in 0..n {
        let mut acc = b_q30[i];
        for k in 0..i {
            let term = mul_q30_checked(factor.l_q30[i][k], y[k]).unwrap_or(0);
            acc = acc.saturating_sub(term);
        }
        y[i] = acc;
    }

    // 2. Diagonal scaling: D z = y
    let mut z = vec![0i128; n];
    for i in 0..n {
        z[i] = div_q30_checked(y[i], factor.d_q30[i]).unwrap_or(0);
    }

    // 3. Back substitution: Lᵀ x = z
    let mut x = vec![0i128; n];
    for i in (0..n).rev() {
        let mut acc = z[i];
        for k in (i + 1)..n {
            let term = mul_q30_checked(factor.l_q30[k][i], x[k]).unwrap_or(0);
            acc = acc.saturating_sub(term);
        }
        x[i] = acc;
    }

    x
}

/// Compute leverage `phiᵀ A⁻¹ phi` strictly via forward substitution `L z = phi` followed by
/// non-negative sum of squares `sum_j (z_j² / D_j) >= 0` in `Q30`.
///
/// NEVER inverts `A` and NEVER clamps negative variance to 0!
pub fn ldlt_leverage_q30(factor: &LdltFactor, phi_q30: &[i128]) -> i128 {
    let n = factor.dim;
    if n == 0 || phi_q30.len() != n {
        return 0;
    }

    // Forward substitution: L z = phi
    let mut z = vec![0i128; n];
    for i in 0..n {
        let mut acc = phi_q30[i];
        for k in 0..i {
            let term = mul_q30_checked(factor.l_q30[i][k], z[k]).unwrap_or(0);
            acc = acc.saturating_sub(term);
        }
        z[i] = acc;
    }

    // Non-negative sum: sum_j (z_j^2 / D_j) in Q30 (both z_j and D_j are in Q30 -> z_j^2 / D_j is in Q30!).
    let mut sum_u128: u128 = 0;
    for j in 0..n {
        let d_j = factor.d_q30[j];
        if d_j <= 0 {
            continue;
        }
        let za = z[j].unsigned_abs();
        let da = d_j as u128;
        let term = if let Some(z2) = za.checked_mul(za) {
            (z2.saturating_add(da / 2)) / da
        } else {
            let q = za / da;
            let r = za % da;
            let hi = q.saturating_mul(za);
            let lo = if let Some(rz) = r.checked_mul(za) {
                (rz.saturating_add(da / 2)) / da
            } else {
                // Extreme fallback: scale both operands by 2^30.
                let r_s = r >> Q30_SHIFT;
                let z_s = za >> Q30_SHIFT;
                let d_s = (da >> Q30_SHIFT).max(1);
                r_s.saturating_mul(z_s) / d_s
            };
            hi.saturating_add(lo)
        };
        sum_u128 = sum_u128.saturating_add(term);
    }
    sum_u128.min(i128::MAX as u128) as i128
}

// =============================================================================
// Compact i64-Serializable Stored Factor (JSON-Value & SQLite safe!)
// =============================================================================

/// Compact `Q30` `LDLᵀ` factor stored in `i64` for normalized regression matrices (`W_norm = 10_000`),
/// avoiding `serde_json::Value` `i128` limitations while preserving full `Q30` precision.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StoredLdltFactor {
    pub dim: usize,
    pub l_q30: Vec<Vec<i64>>,
    pub d_q30: Vec<i64>,
}

impl StoredLdltFactor {
    fn from_factor(f: &LdltFactor) -> Result<Self, FitError> {
        let mut l_q30 = Vec::with_capacity(f.dim);
        for row in &f.l_q30 {
            let mut r = Vec::with_capacity(f.dim);
            for &v in row {
                let c = i64::try_from(v).map_err(|_| FitError::IllConditioned)?;
                r.push(c);
            }
            l_q30.push(r);
        }
        let mut d_q30 = Vec::with_capacity(f.dim);
        for &v in &f.d_q30 {
            let c = i64::try_from(v).map_err(|_| FitError::IllConditioned)?;
            d_q30.push(c);
        }
        Ok(Self {
            dim: f.dim,
            l_q30,
            d_q30,
        })
    }

    fn to_factor(&self) -> LdltFactor {
        LdltFactor {
            dim: self.dim,
            l_q30: self
                .l_q30
                .iter()
                .map(|r| r.iter().map(|&v| v as i128).collect())
                .collect(),
            d_q30: self.d_q30.iter().map(|&v| v as i128).collect(),
        }
    }
}

// =============================================================================
// Tiered Model Fitting (M0..M4), Anomaly Clustering & 1-Shot Confirmation
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelTier {
    M0,
    M1,
    M2,
    M3,
    M4,
}

/// Registered localized anomaly cluster detected in unmerged `calibration_ring`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnomalyCluster {
    pub center_x1_bp: i64,
    pub center_x2_bp: i64,
    pub peak_residual_bp: i64,
    pub member_count: u16,
    pub registered_day: u64,
    pub confirmed: bool,
}

/// Fitted empirical basis parameters for one candidate or dominant model (ZERO hidden truth!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FittedModelParams {
    pub tier: ModelTier,
    pub y_center_bp: i64,
    /// Coefficients in `bp * Q30` (fits comfortably in `i64` for all bounded yields).
    pub beta_q30: Vec<i64>,
    pub factor: StoredLdltFactor,
    /// `M2` hinge knot on `x1_bp` (0 when unused).
    pub hinge_knot_bp: i64,
    /// `M3` localized 2D Lorentzian center & width (0 when unused).
    pub m3_center_x1_bp: i64,
    pub m3_center_x2_bp: i64,
    pub m3_width_bp: i64,
    /// Active covariate flags for `M4`.
    pub m4_has_scale: bool,
    pub m4_has_u1: bool,
    pub m4_has_u2: bool,
    /// Effective degrees of freedom (including nonlinear search DoF).
    pub p_eff: u16,
    /// Weighted RMSE on training observations in `bp`.
    pub rmse_bp: i64,
    /// Penalized selection score `rmse_bp + p_eff * penalty_bp`.
    pub score_bp: i64,
}

impl Default for FittedModelParams {
    fn default() -> Self {
        Self {
            tier: ModelTier::M0,
            y_center_bp: BP_ONE,
            beta_q30: vec![0],
            factor: StoredLdltFactor {
                dim: 1,
                l_q30: vec![vec![Q30_ONE as i64]],
                d_q30: vec![Q30_ONE as i64],
            },
            hinge_knot_bp: 0,
            m3_center_x1_bp: 0,
            m3_center_x2_bp: 0,
            m3_width_bp: 0,
            m4_has_scale: false,
            m4_has_u1: false,
            m4_has_u2: false,
            p_eff: 1,
            rmse_bp: 0,
            score_bp: 0,
        }
    }
}

/// Higher-tier candidate awaiting 1-shot independent confirmation before becoming dominant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingModelCandidate {
    pub params: FittedModelParams,
    pub registered_total_inserted: u64,
    pub registered_day: u64,
    pub confirmation_target: (i64, i64),
}

/// Independent pure-integer local failure probability estimate (`0..=10_000 bp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailurePrediction {
    pub p_fail_est_bp: i64,
    pub p_fail_lower_bp: i64,
    pub p_fail_upper_bp: i64,
}

/// Single-point empirical prediction returned to UI, CLI, and AI planners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionPoint {
    pub y_bp: i64,
    pub uncertainty_bp: i64,
    pub p_fail_est_bp: i64,
    pub p_fail_lower_bp: i64,
    pub is_extrapolation: bool,
    pub cliff_break: bool,
}

/// Explicit fixed slice operating context for 1D curve projection (`06_final_design.md §4.3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceContext {
    pub x2_bp: i64,
    pub material_idx: u8,
    pub scale_bp: i64,
    pub u1_bp: i64,
    pub u2_bp: i64,
}

impl Default for SliceContext {
    fn default() -> Self {
        Self {
            x2_bp: FEATURE_CENTER_BP,
            material_idx: 0,
            scale_bp: BP_ONE,
            u1_bp: 0,
            u2_bp: 0,
        }
    }
}

/// One point on a 17-point (`2000..=10000` step `500`) slice curve projection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceCurvePoint {
    pub x1_bp: i64,
    pub y_bp: i64,
    pub lower_bound_bp: i64,
    pub upper_bound_bp: i64,
    pub uncertainty_bp: i64,
    pub p_fail_est_bp: i64,
    pub p_fail_lower_bp: i64,
    /// `"fitted"` | `"cliff_break"` | `"unknown"` (UI/CLI MUST break polylines across non-fitted points!).
    pub point_kind: String,
}

/// Three-tier recommended scientific probe derived strictly from the empirical model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecommendedProbe {
    /// `"conservative"` | `"balanced"` | `"frontier"`.
    pub tier: String,
    pub x1_bp: i64,
    pub x2_bp: i64,
    pub expected_yield_bp: i64,
    pub uncertainty_bp: i64,
    pub p_fail_est_bp: i64,
    pub rationale: String,
}

/// Complete slice curve projection shared identically by `SeatView` and `sc-cli`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceCurveProjection {
    pub slice: SliceContext,
    pub active_tier: ModelTier,
    pub points: Vec<SliceCurvePoint>,
    pub recommended_probes: Vec<RecommendedProbe>,
}

/// Complete empirical fitted model for one corporation × physics domain (ZERO hidden truth!).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FittedDomainModel {
    pub dominant: FittedModelParams,
    pub mad_raw_bp: i64,
    pub residual_rms_bp: i64,
    pub n_observations: u32,
    pub n_ok_observations: u32,
    pub n_eff_bp: i64,
    pub anomaly_clusters: Vec<AnomalyCluster>,
    pub pending_candidate: Option<PendingModelCandidate>,
    pub confirmed_upgrades: u32,
    pub fallback_count: u32,
}

// =============================================================================
// Basis Construction Helpers (Pure-Integer Q30)
// =============================================================================

#[inline]
fn norm_coord_q30(val_bp: i64, center_bp: i64, half_span_bp: i64) -> i128 {
    let clamped = (val_bp - center_bp).clamp(-half_span_bp * 2, half_span_bp * 2) as i128;
    div_round_i128(clamped * Q30_ONE, half_span_bp.max(1) as i128)
}

#[derive(Debug, Clone, Copy)]
enum BasisSpec {
    M0,
    M1,
    M2 {
        knot_x1_bp: i64,
    },
    M3 {
        center_x1_bp: i64,
        center_x2_bp: i64,
        width_bp: i64,
    },
    M4 {
        has_scale: bool,
        has_u1: bool,
        has_u2: bool,
    },
}

impl BasisSpec {
    fn from_params(p: &FittedModelParams) -> Self {
        match p.tier {
            ModelTier::M0 => Self::M0,
            ModelTier::M1 => Self::M1,
            ModelTier::M2 => Self::M2 {
                knot_x1_bp: p.hinge_knot_bp,
            },
            ModelTier::M3 => Self::M3 {
                center_x1_bp: p.m3_center_x1_bp,
                center_x2_bp: p.m3_center_x2_bp,
                width_bp: p.m3_width_bp.max(100),
            },
            ModelTier::M4 => Self::M4 {
                has_scale: p.m4_has_scale,
                has_u1: p.m4_has_u1,
                has_u2: p.m4_has_u2,
            },
        }
    }

    fn tier(self) -> ModelTier {
        match self {
            Self::M0 => ModelTier::M0,
            Self::M1 => ModelTier::M1,
            Self::M2 { .. } => ModelTier::M2,
            Self::M3 { .. } => ModelTier::M3,
            Self::M4 { .. } => ModelTier::M4,
        }
    }

    fn p_eff(self) -> u16 {
        match self {
            Self::M0 => 1,
            Self::M1 => 6,
            Self::M2 { .. } => 8, // 7 linear params + 1 nonlinear knot search DoF
            Self::M3 { .. } => 10, // 7 linear params + 3 nonlinear (c1, c2, w) search DoF
            Self::M4 {
                has_scale,
                has_u1,
                has_u2,
            } => {
                6 + if has_scale { 2 } else { 0 }
                    + if has_u1 { 1 } else { 0 }
                    + if has_u2 { 1 } else { 0 }
            }
        }
    }

    fn eval_phi_q30(
        self,
        x1_bp: i64,
        x2_bp: i64,
        scale_bp: i64,
        u1_bp: i64,
        u2_bp: i64,
        cfg: &FittingConfig,
    ) -> Vec<i128> {
        if matches!(self, Self::M0) {
            return vec![Q30_ONE];
        }
        // Centered at feature_center_bp into [-1, +1] in Q30; Chebyshev T2(t) = 2*t^2 - 1 spans exact quadratic space
        // with balanced variance and dramatically lower Gram collinearity.
        let fc = cfg.feature_center_bp.max(1);
        let bp1 = cfg.bp_one.max(1);
        let t1 = norm_coord_q30(x1_bp, fc, fc);
        let t2 = norm_coord_q30(x2_bp, fc, fc);
        let t1_sq = mul_q30_checked(t1, t1).unwrap_or(0);
        let t2_sq = mul_q30_checked(t2, t2).unwrap_or(0);
        let cheb1 = (t1_sq * 2) - Q30_ONE;
        let cheb2 = (t2_sq * 2) - Q30_ONE;
        let t12 = mul_q30_checked(t1, t2).unwrap_or(0);

        let mut phi = Vec::with_capacity(10);
        phi.push(Q30_ONE);
        phi.push(t1);
        phi.push(t2);
        phi.push(cheb1);
        phi.push(cheb2);
        phi.push(t12);

        match self {
            Self::M0 | Self::M1 => {}
            Self::M2 { knot_x1_bp } => {
                let hinge = (x1_bp - knot_x1_bp).max(0) as i128;
                let active_span = (bp1 - knot_x1_bp).max(cfg.m2_min_active_span_bp.max(1)) as i128;
                // Scale active hinge span to [0, 2] in Q30 so high-energy knots keep balanced variance under ridge.
                let h_q30 = div_round_i128(hinge * Q30_ONE * 2, active_span);
                phi.push(h_q30);
            }
            Self::M3 {
                center_x1_bp,
                center_x2_bp,
                width_bp,
            } => {
                let lor_bp = lorentzian_2d_bp(
                    x1_bp,
                    center_x1_bp,
                    width_bp,
                    x2_bp,
                    center_x2_bp,
                    width_bp,
                );
                // Scale localized peak basis to [0, 2] in Q30 so narrow resonance peaks avoid excessive ridge shrinkage.
                let lor_q30 = div_round_i128(lor_bp as i128 * Q30_ONE * 2, bp1 as i128);
                phi.push(lor_q30);
            }
            Self::M4 {
                has_scale,
                has_u1,
                has_u2,
            } => {
                if has_scale {
                    let ds = norm_coord_q30(scale_bp, bp1, bp1);
                    let ds_t1 = mul_q30_checked(ds, t1).unwrap_or(0);
                    phi.push(ds);
                    phi.push(ds_t1);
                }
                if has_u1 {
                    phi.push(norm_coord_q30(u1_bp, fc, fc));
                }
                if has_u2 {
                    phi.push(norm_coord_q30(u2_bp, fc, fc));
                }
            }
        }
        phi
    }
}

fn eval_params_point(
    params: &FittedModelParams,
    x1_bp: i64,
    x2_bp: i64,
    scale_bp: i64,
    u1_bp: i64,
    u2_bp: i64,
    cfg: &FittingConfig,
) -> i64 {
    let spec = BasisSpec::from_params(params);
    let phi = spec.eval_phi_q30(x1_bp, x2_bp, scale_bp, u1_bp, u2_bp, cfg);
    let mut acc_q30: i128 = 0;
    for (b, p) in params.beta_q30.iter().zip(phi.iter()) {
        acc_q30 = acc_q30.saturating_add(mul_q30_checked(*b as i128, *p).unwrap_or(0));
    }
    let delta_bp = div_round_i128(acc_q30, Q30_ONE);
    (params.y_center_bp as i128 + delta_bp).clamp(0, 60_000) as i64
}

fn eval_params_obs(params: &FittedModelParams, obs: &Observation, cfg: &FittingConfig) -> i64 {
    eval_params_point(params, obs.x1_bp, obs.x2_bp, obs.scale_bp, obs.u1_bp, obs.u2_bp, cfg)
}

fn compute_weights(ok_obs: &[&Observation], cfg: &FittingConfig) -> (Vec<i128>, i64, i64) {
    let mut sum_w: i128 = 0;
    let mut sum_w_sq: i128 = 0;
    let mut sum_wy: i128 = 0;
    for o in ok_obs {
        let w = (o.weight_bp.max(1)) as i128;
        sum_w += w;
        sum_w_sq += w * w;
        sum_wy += w * (o.y_bp as i128);
    }
    if sum_w <= 0 {
        return (Vec::new(), cfg.bp_one, cfg.bp_one);
    }
    let y_center_bp = div_round_i128(sum_wy, sum_w) as i64;
    let bp1 = cfg.bp_one.max(1) as i128;
    let pool_cap = cfg.pool_total_cap.max(1) as i128;
    let n_eff_bp = div_round_i128(sum_w * sum_w * bp1, sum_w_sq.max(1))
        .clamp(bp1, pool_cap * bp1) as i64;
    // Normalize total weight strictly to W_norm (1.0 in Q30).
    let w_norm_q30: Vec<i128> = ok_obs
        .iter()
        .map(|o| div_round_i128((o.weight_bp.max(1) as i128) * Q30_ONE, sum_w))
        .collect();
    (w_norm_q30, y_center_bp, n_eff_bp)
}

/// Scale-invariant pure-integer Gaussian BIC score in `bp` (`10_000 == 1.0 bit`):
/// `N * log2(max(MSE, MAD_FLOOR^2) / 10_000) + p_eff * log2(N)`.
#[inline]
fn bic_score_bp(mse_bp2: u128, n_ok: usize, p_eff: u16, cfg: &FittingConfig) -> i64 {
    let n = n_ok.max(1) as i64;
    let mad_fl = cfg.mad_floor_bp.max(1) as u128;
    let mse_floor = mad_fl * mad_fl;
    let mse_clamped = mse_bp2.max(mse_floor).min(i64::MAX as u128) as i64;
    let bp1 = cfg.bp_one.max(1);
    let log2_mse_bp = div_round_i128(log2_q24(mse_clamped) as i128 * (bp1 as i128), Q24_ONE as i128);
    let log2_n_bp = div_round_i128(
        log2_q24(n.max(2) * bp1) as i128 * (bp1 as i128),
        Q24_ONE as i128,
    );
    let loss_bp = (n as i128).saturating_mul(log2_mse_bp);
    let pen_bp = (p_eff as i128).saturating_mul(log2_n_bp);
    loss_bp
        .saturating_add(pen_bp)
        .clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn fit_basis(
    ok_obs: &[&Observation],
    w_norm_q30: &[i128],
    y_center_bp: i64,
    spec: BasisSpec,
    lambda_bp: i64,
    cfg: &FittingConfig,
) -> Result<FittedModelParams, FitError> {
    if ok_obs.is_empty() {
        return Err(FitError::InsufficientData);
    }
    let first_phi = spec.eval_phi_q30(
        ok_obs[0].x1_bp,
        ok_obs[0].x2_bp,
        ok_obs[0].scale_bp,
        ok_obs[0].u1_bp,
        ok_obs[0].u2_bp,
        cfg,
    );
    let dim = first_phi.len();
    let mut a_q30 = vec![vec![0i128; dim]; dim];
    let mut b_q30 = vec![0i128; dim];

    let mut phis: Vec<Vec<i128>> = Vec::with_capacity(ok_obs.len());
    for (idx, o) in ok_obs.iter().enumerate() {
        let phi = if idx == 0 {
            first_phi.clone()
        } else {
            spec.eval_phi_q30(o.x1_bp, o.x2_bp, o.scale_bp, o.u1_bp, o.u2_bp, cfg)
        };
        let w = w_norm_q30[idx];
        let ry = (o.y_bp - y_center_bp) as i128;
        for r in 0..dim {
            let wp_r = mul_q30_checked(w, phi[r])?;
            b_q30[r] = b_q30[r]
                .checked_add(wp_r.checked_mul(ry).ok_or(FitError::IllConditioned)?)
                .ok_or(FitError::IllConditioned)?;
            for c in 0..=r {
                let term = mul_q30_checked(wp_r, phi[c])?;
                a_q30[r][c] = a_q30[r][c]
                    .checked_add(term)
                    .ok_or(FitError::IllConditioned)?;
            }
        }
        phis.push(phi);
    }

    // Symmetrize upper triangle and apply relative ridge regularization lambda_bp (out of W_norm).
    let w_norm = cfg.w_norm_bp.max(1) as i128;
    let eff_lambda_bp = lambda_bp.max(cfg.min_ridge_lambda_bp);
    let lambda_q30 = div_round_i128(eff_lambda_bp as i128 * Q30_ONE, w_norm);
    let d_min_q30 = div_round_i128(cfg.min_pivot_bp.max(1) as i128 * Q30_ONE, w_norm);
    for r in 0..dim {
        a_q30[r][r] = a_q30[r][r]
            .checked_add(lambda_q30)
            .ok_or(FitError::IllConditioned)?;
        for c in 0..r {
            a_q30[c][r] = a_q30[r][c];
        }
    }

    let factor = ldlt_factorize_q30(&a_q30, d_min_q30)?;
    let beta_i128 = ldlt_solve_q30(&factor, &b_q30);
    let stored_factor = StoredLdltFactor::from_factor(&factor)?;
    let mut beta_q30 = Vec::with_capacity(dim);
    for v in beta_i128 {
        beta_q30.push(i64::try_from(v).map_err(|_| FitError::IllConditioned)?);
    }

    let (hinge_knot_bp, m3_center_x1_bp, m3_center_x2_bp, m3_width_bp, m4_has_scale, m4_has_u1, m4_has_u2) =
        match spec {
            BasisSpec::M0 | BasisSpec::M1 => (0, 0, 0, 0, false, false, false),
            BasisSpec::M2 { knot_x1_bp } => (knot_x1_bp, 0, 0, 0, false, false, false),
            BasisSpec::M3 {
                center_x1_bp,
                center_x2_bp,
                width_bp,
            } => (0, center_x1_bp, center_x2_bp, width_bp, false, false, false),
            BasisSpec::M4 {
                has_scale,
                has_u1,
                has_u2,
            } => (0, 0, 0, 0, has_scale, has_u1, has_u2),
        };

    let mut params = FittedModelParams {
        tier: spec.tier(),
        y_center_bp,
        beta_q30,
        factor: stored_factor,
        hinge_knot_bp,
        m3_center_x1_bp,
        m3_center_x2_bp,
        m3_width_bp,
        m4_has_scale,
        m4_has_u1,
        m4_has_u2,
        p_eff: spec.p_eff(),
        rmse_bp: 0,
        score_bp: 0,
    };

    // Weighted RMSE in bp (using normalized weights summing to 1.0 in Q30).
    let mut w_mse_q30: u128 = 0;
    for (idx, o) in ok_obs.iter().enumerate() {
        let mut pred_delta_q30: i128 = 0;
        for (b, p) in params.beta_q30.iter().zip(phis[idx].iter()) {
            pred_delta_q30 = pred_delta_q30.saturating_add(mul_q30_checked(*b as i128, *p).unwrap_or(0));
        }
        let pred_y = y_center_bp + div_round_i128(pred_delta_q30, Q30_ONE) as i64;
        let err = (o.y_bp - pred_y).unsigned_abs() as u128;
        let w = w_norm_q30[idx].max(0) as u128;
        w_mse_q30 = w_mse_q30.saturating_add(w.saturating_mul(err.saturating_mul(err)));
    }
    let mse_bp2 = w_mse_q30 / (Q30_ONE as u128);
    let rmse_bp = isqrt_u128(mse_bp2).min(i64::MAX as u128) as i64;
    params.rmse_bp = rmse_bp;
    params.score_bp = bic_score_bp(mse_bp2, ok_obs.len(), params.p_eff, cfg);

    Ok(params)
}

fn quantile_midpoint_knots(ok_obs: &[&Observation], cfg: &FittingConfig) -> Vec<i64> {
    if ok_obs.len() < cfg.cold_start_min_ok {
        return Vec::new();
    }
    let mut xs: Vec<i64> = ok_obs.iter().map(|o| o.x1_bp).collect();
    xs.sort_unstable();
    let min_x = xs[0];
    let max_x = xs[xs.len() - 1];
    if max_x - min_x < cfg.m2_min_span_bp {
        return Vec::new();
    }
    let n = xs.len();
    let mut knots = BTreeSet::new();
    let max_k = cfg.m2_max_knots.max(1);
    let denom = max_k + 1;
    // Quantile observed x1 midpoints -> at most `m2_max_knots` knots strictly inside (min_x, max_x).
    for q in 1..=max_k {
        let pos = (q * (n - 1)) / denom;
        let next = (pos + 1).min(n - 1);
        let mid = (xs[pos] + xs[next]) / 2;
        if mid > min_x + cfg.m2_edge_margin_bp && mid < max_x - cfg.m2_edge_margin_bp {
            knots.insert(mid);
        }
    }
    knots.into_iter().take(max_k).collect()
}

fn detect_anomaly_clusters(
    pool: &ObservationPool,
    baseline: &FittedModelParams,
    mad_raw_bp: i64,
    prev_clusters: &[AnomalyCluster],
    cfg: &FittingConfig,
) -> Vec<AnomalyCluster> {
    let thresh_bp =
        (cfg.anomaly_sigma_num * mad_raw_bp.max(cfg.mad_floor_bp)) / cfg.anomaly_sigma_den.max(1);
    let r2 = (cfg.anomaly_radius_bp as i128) * (cfg.anomaly_radius_bp as i128);

    // Collect calibration_ring observations exceeding +sigma * max(MAD_raw, mad_floor_bp).
    let mut outliers: Vec<(&Observation, i64)> = pool
        .calibration_ring
        .iter()
        .filter(|o| o.failure_code == FAILURE_OK && o.weight_bp > 0)
        .filter_map(|o| {
            let res = o.y_bp - eval_params_obs(baseline, o, cfg);
            if res > thresh_bp || res < -thresh_bp {
                Some((o, res))
            } else {
                None
            }
        })
        .collect();

    // Deterministic descending |residual| order.
    outliers.sort_by(|a, b| {
        b.1.abs()
            .cmp(&a.1.abs())
            .then_with(|| a.0.x1_bp.cmp(&b.0.x1_bp))
            .then_with(|| a.0.x2_bp.cmp(&b.0.x2_bp))
            .then_with(|| a.0.day.cmp(&b.0.day))
    });

    let mut used = vec![false; outliers.len()];
    let mut clusters: Vec<AnomalyCluster> = Vec::new();
    let min_members = cfg.anomaly_min_members.max(2);
    for i in 0..outliers.len() {
        if used[i] {
            continue;
        }
        let (seed_o, seed_res) = outliers[i];
        let seed_pos = seed_res > 0;
        let mut members = vec![i];
        for j in (i + 1)..outliers.len() {
            if used[j] {
                continue;
            }
            let (cand_o, cand_res) = outliers[j];
            if (cand_res > 0) == seed_pos
                && dist_sq_2d(seed_o.x1_bp, seed_o.x2_bp, cand_o.x1_bp, cand_o.x2_bp) <= r2
            {
                members.push(j);
            }
        }
        if members.len() >= min_members {
            let mut sum_x1: i128 = 0;
            let mut sum_x2: i128 = 0;
            let mut peak_res = seed_res;
            let mut max_day = seed_o.day;
            for &idx in &members {
                used[idx] = true;
                let (mo, mr) = outliers[idx];
                sum_x1 += mo.x1_bp as i128;
                sum_x2 += mo.x2_bp as i128;
                if mr.abs() > peak_res.abs() {
                    peak_res = mr;
                }
                if mo.day > max_day {
                    max_day = mo.day;
                }
            }
            let cnt = members.len() as i128;
            let cx1 = div_round_i128(sum_x1, cnt) as i64;
            let cx2 = div_round_i128(sum_x2, cnt) as i64;
            let prev_match = prev_clusters.iter().find(|pc| {
                dist_sq_2d(pc.center_x1_bp, pc.center_x2_bp, cx1, cx2) <= r2
            });
            clusters.push(AnomalyCluster {
                center_x1_bp: cx1,
                center_x2_bp: cx2,
                peak_residual_bp: peak_res,
                member_count: members.len().min(u16::MAX as usize) as u16,
                registered_day: prev_match.map_or(max_day, |pc| pc.registered_day),
                confirmed: prev_match.is_some_and(|pc| pc.confirmed),
            });
        }
    }

    // Preserve previously registered confirmed or still-active clusters if within cap.
    for pc in prev_clusters {
        let already = clusters.iter().any(|c| {
            dist_sq_2d(c.center_x1_bp, c.center_x2_bp, pc.center_x1_bp, pc.center_x2_bp) <= r2
        });
        if !already {
            let support = pool
                .all_observations()
                .into_iter()
                .filter(|o| {
                    o.failure_code == FAILURE_OK
                        && o.weight_bp > 0
                        && dist_sq_2d(o.x1_bp, o.x2_bp, pc.center_x1_bp, pc.center_x2_bp) <= r2
                        && (o.y_bp - eval_params_obs(baseline, o, cfg)).abs() > thresh_bp
                })
                .count();
            if pc.confirmed || support >= min_members {
                clusters.push(pc.clone());
            }
        }
    }

    clusters.sort_by(|a, b| {
        b.confirmed
            .cmp(&a.confirmed)
            .then_with(|| b.peak_residual_bp.abs().cmp(&a.peak_residual_bp.abs()))
            .then_with(|| a.center_x1_bp.cmp(&b.center_x1_bp))
    });
    clusters.truncate(cfg.max_anomaly_clusters);
    clusters
}

fn choose_confirmation_target(
    cand: &FittedModelParams,
    dominant: &FittedModelParams,
    ok_obs: &[&Observation],
    cfg: &FittingConfig,
) -> (i64, i64) {
    match cand.tier {
        ModelTier::M3 => (
            cand.m3_center_x1_bp.clamp(cfg.probe_grid_x1_start_bp, cfg.probe_grid_x1_end_bp),
            cand.m3_center_x2_bp.clamp(1_000, 9_000),
        ),
        ModelTier::M2 => {
            let mean_x2 = if ok_obs.is_empty() {
                cfg.feature_center_bp
            } else {
                let s: i128 = ok_obs.iter().map(|o| o.x2_bp as i128).sum();
                div_round_i128(s, ok_obs.len() as i128) as i64
            };
            let mut best = (
                (cand.hinge_knot_bp + 800).clamp(cfg.probe_grid_x1_start_bp, cfg.probe_grid_x1_end_bp),
                mean_x2.clamp(1_000, 9_000),
            );
            let mut best_diff = -1i64;
            let mut x1 = cfg.probe_grid_x1_start_bp;
            let step = cfg.probe_grid_x1_step_bp.max(100);
            while x1 <= cfg.probe_grid_x1_end_bp {
                let d = (eval_params_point(cand, x1, mean_x2, cfg.bp_one, 0, 0, cfg)
                    - eval_params_point(dominant, x1, mean_x2, cfg.bp_one, 0, 0, cfg))
                .abs();
                if d > best_diff {
                    best_diff = d;
                    best = (x1, mean_x2.clamp(1_000, 9_000));
                }
                x1 += step;
            }
            best
        }
        _ => {
            // Find grid point maximizing |pred_cand - pred_dom| at max observed scale/coupling.
            let max_scale = ok_obs.iter().map(|o| o.scale_bp).max().unwrap_or(cfg.bp_one);
            let max_u1 = ok_obs.iter().map(|o| o.u1_bp).max().unwrap_or(0);
            let max_u2 = ok_obs.iter().map(|o| o.u2_bp).max().unwrap_or(0);
            let mut best = (6_000i64, cfg.feature_center_bp);
            let mut best_diff = -1i64;
            let mut x1 = cfg.probe_grid_x1_start_bp;
            let step1 = cfg.probe_grid_x1_step_bp.max(100);
            let step2 = cfg.probe_grid_x2_step_bp.max(100);
            while x1 <= cfg.probe_grid_x1_end_bp {
                let mut x2 = cfg.probe_grid_x2_start_bp;
                while x2 <= cfg.probe_grid_x2_end_bp {
                    let d = (eval_params_point(cand, x1, x2, max_scale, max_u1, max_u2, cfg)
                        - eval_params_point(dominant, x1, x2, max_scale, max_u1, max_u2, cfg))
                    .abs();
                    if d > best_diff {
                        best_diff = d;
                        best = (x1, x2);
                    }
                    x2 += step2;
                }
                x1 += step1;
            }
            best
        }
    }
}

/// Independent pure-integer local failure probability estimator (`0..=10_000 bp`).
pub fn predict_failure_bp(
    pool: &ObservationPool,
    x1_bp: i64,
    x2_bp: i64,
    scale_bp: i64,
    material_idx: u8,
) -> FailurePrediction {
    predict_failure_bp_with_cfg(
        pool,
        x1_bp,
        x2_bp,
        scale_bp,
        material_idx,
        FittingConfig::official_base(),
    )
}

/// Independent pure-integer local failure probability estimator with explicit `FittingConfig`.
pub fn predict_failure_bp_with_cfg(
    pool: &ObservationPool,
    x1_bp: i64,
    x2_bp: i64,
    scale_bp: i64,
    material_idx: u8,
    cfg: &FittingConfig,
) -> FailurePrediction {
    let all = pool.all_observations();
    let mut n_loc_bp: i128 = 0;
    let mut f_loc_bp: i128 = 0;
    let bp1 = cfg.bp_one.max(1) as i128;

    for o in all {
        if o.weight_bp == 0 {
            continue;
        }
        let dx1 = (o.x1_bp - x1_bp).abs();
        let dx2 = (o.x2_bp - x2_bp).abs();
        let ds = (o.scale_bp - scale_bp).abs() / cfg.failure_scale_div.max(1);
        let mat_pen = if o.material_idx == material_idx {
            0
        } else {
            cfg.failure_mat_mismatch_pen_bp
        };
        let d2 = (dx1 as i128) * (dx1 as i128)
            + (dx2 as i128) * (dx2 as i128)
            + (ds as i128) * (ds as i128)
            + (mat_pen as i128) * (mat_pen as i128);
        let dist = isqrt_u128(d2 as u128).min(i64::MAX as u128) as i64;
        let mut k_bp = lorentzian_1d_bp(dist, 0, cfg.failure_lorentz_width_bp.max(1)) as i128;

        // Going even higher in intensity past an already-observed cliff failure does not magically become safe.
        if o.failure_code != FAILURE_OK && x1_bp >= o.x1_bp && dx2 <= cfg.failure_cliff_dx2_bp {
            let cliff_k =
                lorentzian_1d_bp(dx2 + mat_pen, 0, cfg.failure_lorentz_width_bp.max(1)) as i128 / 2;
            if cliff_k > k_bp {
                k_bp = cliff_k;
            }
        }
        if k_bp == 0 {
            continue;
        }
        let obs_w = (o.weight_bp as i128).clamp(
            cfg.failure_obs_weight_min_bp as i128,
            cfg.failure_obs_weight_max_bp as i128,
        );
        let eff_k = div_round_i128(k_bp * obs_w, bp1);
        n_loc_bp += eff_k;
        if o.failure_code != FAILURE_OK {
            f_loc_bp += eff_k;
        } else if o.instability_bp > cfg.failure_instab_precursor_floor_bp {
            let precursor_bp = (o.instability_bp - cfg.failure_instab_precursor_floor_bp)
                .min(cfg.failure_instab_precursor_cap_bp) as i128;
            f_loc_bp += div_round_i128(eff_k * precursor_bp, bp1);
        }
    }

    let prior_n_bp: i128 = cfg.failure_prior_n_bp.max(1) as i128;
    let prior_f_bp: i128 = cfg.failure_prior_f_bp as i128;
    let n_tot_bp = (prior_n_bp + n_loc_bp).max(bp1);
    let p_est = div_round_i128((prior_f_bp + f_loc_bp) * bp1, n_tot_bp).clamp(0, bp1) as i64;

    let var_bp = div_round_i128((p_est as i128) * ((cfg.bp_one - p_est) as i128) * bp1, n_tot_bp)
        .max(0);
    let sd_bp = isqrt_u128(var_bp as u128).min(cfg.bp_one.max(1) as u128) as i64;
    let half_w = ((sd_bp * cfg.failure_sd_mult_pct) / 100).max(cfg.failure_min_half_width_bp);

    FailurePrediction {
        p_fail_est_bp: p_est,
        p_fail_lower_bp: (p_est - half_w).max(0),
        p_fail_upper_bp: (p_est + half_w).min(cfg.bp_one),
    }
}

/// Refit the tiered empirical physics model (`M0..M4`) strictly from `pool` (ZERO hidden truth!).
pub fn refit_domain_model(
    pool: &ObservationPool,
    prev: Option<&FittedDomainModel>,
) -> FittedDomainModel {
    refit_domain_model_with_cfg(pool, prev, FittingConfig::official_base())
}

/// Refit the tiered empirical physics model (`M0..M4`) using explicit `FittingConfig`.
pub fn refit_domain_model_with_cfg(
    pool: &ObservationPool,
    prev: Option<&FittedDomainModel>,
    cfg: &FittingConfig,
) -> FittedDomainModel {
    let all = pool.all_observations();
    let ok_obs: Vec<&Observation> = all
        .iter()
        .copied()
        .filter(|o| o.failure_code == FAILURE_OK && o.weight_bp > 0)
        .collect();
    let n_observations = all.iter().filter(|o| o.weight_bp > 0).count() as u32;
    let n_ok = ok_obs.len();
    let mut fallback_count = prev.map_or(0, |p| p.fallback_count);
    let mut confirmed_upgrades = prev.map_or(0, |p| p.confirmed_upgrades);
    let max_day = all.iter().map(|o| o.day).max().unwrap_or(0);

    if n_ok == 0 {
        return FittedDomainModel {
            dominant: FittedModelParams::default(),
            mad_raw_bp: cfg.mad_floor_bp,
            residual_rms_bp: cfg.mad_floor_bp,
            n_observations,
            n_ok_observations: 0,
            n_eff_bp: 0,
            anomaly_clusters: Vec::new(),
            pending_candidate: None,
            confirmed_upgrades,
            fallback_count,
        };
    }

    let (w_norm_q30, y_center_bp, n_eff_bp) = compute_weights(&ok_obs, cfg);

    // Step 1: Fit M0 (always available).
    let m0_scored = match fit_basis(
        &ok_obs,
        &w_norm_q30,
        y_center_bp,
        BasisSpec::M0,
        cfg.min_ridge_lambda_bp,
        cfg,
    ) {
        Ok(p) => p,
        Err(_) => {
            fallback_count = fallback_count.saturating_add(1);
            FittedModelParams {
                y_center_bp,
                ..FittedModelParams::default()
            }
        }
    };

    // Cold-start lock: N_indep < cold_start_min_ok strictly stays on M0.
    if n_ok < cfg.cold_start_min_ok {
        let mad_raw_bp = pool.mad_raw_bp(|o| eval_params_obs(&m0_scored, o, cfg));
        return FittedDomainModel {
            residual_rms_bp: m0_scored.rmse_bp,
            dominant: m0_scored,
            mad_raw_bp,
            n_observations,
            n_ok_observations: n_ok as u32,
            n_eff_bp,
            anomaly_clusters: Vec::new(),
            pending_candidate: None,
            confirmed_upgrades,
            fallback_count,
        };
    }

    // Fit M1 (centered quadratic).
    let m1 = match fit_basis(
        &ok_obs,
        &w_norm_q30,
        y_center_bp,
        BasisSpec::M1,
        cfg.min_ridge_lambda_bp,
        cfg,
    ) {
        Ok(p) => Some(p),
        Err(_) => {
            fallback_count = fallback_count.saturating_add(1);
            None
        }
    };

    // Fit M2 (M1 + quantile observed x1 midpoint hinge scan).
    let mut best_m2: Option<FittedModelParams> = None;
    for knot in quantile_midpoint_knots(&ok_obs, cfg) {
        match fit_basis(
            &ok_obs,
            &w_norm_q30,
            y_center_bp,
            BasisSpec::M2 { knot_x1_bp: knot },
            cfg.min_ridge_lambda_bp,
            cfg,
        ) {
            Ok(cand) => {
                if best_m2.as_ref().is_none_or(|b| cand.score_bp < b.score_bp) {
                    best_m2 = Some(cand);
                }
            }
            Err(_) => {
                fallback_count = fallback_count.saturating_add(1);
            }
        }
    }

    // Detect localized anomaly clusters strictly from calibration_ring against baseline M1/M0.
    let baseline_for_anomaly = m1.as_ref().unwrap_or(&m0_scored);
    let mad_raw_bp = pool.mad_raw_bp(|o| eval_params_obs(baseline_for_anomaly, o, cfg));
    let prev_clusters = prev.map_or(&[][..], |p| p.anomaly_clusters.as_slice());
    let mut anomaly_clusters =
        detect_anomaly_clusters(pool, baseline_for_anomaly, mad_raw_bp, prev_clusters, cfg);

    // Fit M3 ONLY if >= 1 anomaly cluster is registered.
    let mut best_m3: Option<FittedModelParams> = None;
    for cl in anomaly_clusters.iter().take(cfg.max_anomaly_clusters) {
        for &w in &cfg.m3_widths_bp {
            match fit_basis(
                &ok_obs,
                &w_norm_q30,
                y_center_bp,
                BasisSpec::M3 {
                    center_x1_bp: cl.center_x1_bp,
                    center_x2_bp: cl.center_x2_bp,
                    width_bp: w,
                },
                cfg.min_ridge_lambda_bp,
                cfg,
            ) {
                Ok(cand) => {
                    if best_m3.as_ref().is_none_or(|b| cand.score_bp < b.score_bp) {
                        best_m3 = Some(cand);
                    }
                }
                Err(_) => {
                    fallback_count = fallback_count.saturating_add(1);
                }
            }
        }
    }

    // Fit M4 ONLY when distinct_scale_count >= 2 or coupling variation exists.
    let min_scale = ok_obs.iter().map(|o| o.scale_bp).min().unwrap_or(cfg.bp_one);
    let max_scale = ok_obs.iter().map(|o| o.scale_bp).max().unwrap_or(cfg.bp_one);
    let min_u1 = ok_obs.iter().map(|o| o.u1_bp).min().unwrap_or(0);
    let max_u1 = ok_obs.iter().map(|o| o.u1_bp).max().unwrap_or(0);
    let min_u2 = ok_obs.iter().map(|o| o.u2_bp).min().unwrap_or(0);
    let max_u2 = ok_obs.iter().map(|o| o.u2_bp).max().unwrap_or(0);
    let has_scale = pool.distinct_scale_count() >= 2 && max_scale > min_scale;
    let has_u1 = max_u1 - min_u1 >= cfg.m4_min_coupling_span_bp;
    let has_u2 = max_u2 - min_u2 >= cfg.m4_min_coupling_span_bp;

    let best_m4: Option<FittedModelParams> = if has_scale || has_u1 || has_u2 {
        match fit_basis(
            &ok_obs,
            &w_norm_q30,
            y_center_bp,
            BasisSpec::M4 {
                has_scale,
                has_u1,
                has_u2,
            },
            cfg.min_ridge_lambda_bp,
            cfg,
        ) {
            Ok(p) => Some(p),
            Err(_) => {
                fallback_count = fallback_count.saturating_add(1);
                None
            }
        }
    } else {
        None
    };

    let candidate_for_tier = |tier: ModelTier| -> Option<&FittedModelParams> {
        match tier {
            ModelTier::M0 => Some(&m0_scored),
            ModelTier::M1 => m1.as_ref(),
            ModelTier::M2 => best_m2.as_ref(),
            ModelTier::M3 => best_m3.as_ref(),
            ModelTier::M4 => best_m4.as_ref(),
        }
    };

    let mut all_cands: Vec<&FittedModelParams> = vec![&m0_scored];
    if let Some(ref p) = m1 {
        all_cands.push(p);
    }
    if let Some(ref p) = best_m2 {
        all_cands.push(p);
    }
    if let Some(ref p) = best_m3 {
        all_cands.push(p);
    }
    if let Some(ref p) = best_m4 {
        all_cands.push(p);
    }

    let best_overall = all_cands
        .iter()
        .copied()
        .min_by_key(|c| (c.score_bp, c.tier))
        .unwrap_or(&m0_scored);

    // Step 2: Check 1-shot independent confirmation for any previously pending higher-tier candidate.
    let prev_dom_tier = prev.map_or(ModelTier::M0, |p| p.dominant.tier);
    let mut confirmed_tier: Option<ModelTier> = None;
    let mut kept_pending: Option<PendingModelCandidate> = None;

    if let Some(prev_model) = prev {
        if let Some(ref pend) = prev_model.pending_candidate {
            let new_count = pool.total_inserted.saturating_sub(pend.registered_total_inserted);
            if new_count > 0 {
                let tail_take = (new_count as usize).min(pool.calibration_ring.len());
                let mut new_obs: Vec<&Observation> = pool.calibration_ring
                    [pool.calibration_ring.len() - tail_take..]
                    .iter()
                    .filter(|o| o.failure_code == FAILURE_OK && o.weight_bp > 0)
                    .collect();
                for lo in pool.landmarks.iter().rev() {
                    if lo.day >= pend.registered_day
                        && lo.failure_code == FAILURE_OK
                        && lo.weight_bp > 0
                        && new_obs.len() < (new_count as usize)
                    {
                        new_obs.push(lo);
                    }
                }
                if !new_obs.is_empty() {
                    let err_cand: i128 = new_obs
                        .iter()
                        .map(|o| (o.y_bp - eval_params_obs(&pend.params, o, cfg)).abs() as i128)
                        .sum();
                    let err_old: i128 = new_obs
                        .iter()
                        .map(|o| {
                            (o.y_bp - eval_params_obs(&prev_model.dominant, o, cfg)).abs() as i128
                        })
                        .sum();
                    if err_cand < err_old {
                        confirmed_tier = Some(pend.params.tier);
                        confirmed_upgrades = confirmed_upgrades.saturating_add(1);
                        if pend.params.tier == ModelTier::M3 {
                            let r2 =
                                (cfg.anomaly_radius_bp as i128) * (cfg.anomaly_radius_bp as i128);
                            for cl in &mut anomaly_clusters {
                                if dist_sq_2d(
                                    cl.center_x1_bp,
                                    cl.center_x2_bp,
                                    pend.params.m3_center_x1_bp,
                                    pend.params.m3_center_x2_bp,
                                ) <= r2
                                {
                                    cl.confirmed = true;
                                }
                            }
                        }
                    } else {
                        let near_r = cfg.confirmation_near_radius_bp as i128;
                        let near_r2 = near_r * near_r;
                        let shot_near_target = new_obs.iter().any(|o| {
                            dist_sq_2d(
                                o.x1_bp,
                                o.x2_bp,
                                pend.confirmation_target.0,
                                pend.confirmation_target.1,
                            ) <= near_r2
                        });
                        if !shot_near_target {
                            kept_pending = Some(pend.clone());
                        }
                    }
                } else {
                    kept_pending = Some(pend.clone());
                }
            } else {
                kept_pending = Some(pend.clone());
            }
        }
    }

    let unlocked_ceiling = if let Some(ct) = confirmed_tier {
        ct.max(prev_dom_tier).max(ModelTier::M1)
    } else {
        prev_dom_tier.max(ModelTier::M1)
    };

    let dominant = all_cands
        .iter()
        .copied()
        .filter(|c| c.tier <= unlocked_ceiling)
        .min_by_key(|c| (c.score_bp, c.tier))
        .cloned()
        .unwrap_or_else(|| {
            candidate_for_tier(ModelTier::M1)
                .cloned()
                .unwrap_or_else(|| m0_scored.clone())
        });

    let pending_candidate =
        if best_overall.tier > dominant.tier && best_overall.score_bp < dominant.score_bp {
            if let Some(prev_pend) = kept_pending.filter(|kp| kp.params.tier == best_overall.tier) {
                Some(PendingModelCandidate {
                    params: best_overall.clone(),
                    registered_total_inserted: prev_pend.registered_total_inserted,
                    registered_day: prev_pend.registered_day,
                    confirmation_target: prev_pend.confirmation_target,
                })
            } else {
                let target = choose_confirmation_target(best_overall, &dominant, &ok_obs, cfg);
                Some(PendingModelCandidate {
                    params: best_overall.clone(),
                    registered_total_inserted: pool.total_inserted,
                    registered_day: max_day,
                    confirmation_target: target,
                })
            }
        } else {
            None
        };

    let final_mad = pool.mad_raw_bp(|o| eval_params_obs(&dominant, o, cfg));
    FittedDomainModel {
        residual_rms_bp: dominant.rmse_bp,
        dominant,
        mad_raw_bp: final_mad,
        n_observations,
        n_ok_observations: n_ok as u32,
        n_eff_bp,
        anomaly_clusters,
        pending_candidate,
        confirmed_upgrades,
        fallback_count,
    }
}

impl FittedDomainModel {
    /// Predict yield, honest empirical uncertainty band, local failure risk, and extrapolation/cliff flags.
    pub fn predict_point(
        &self,
        pool: &ObservationPool,
        x1_bp: i64,
        x2_bp: i64,
        scale_bp: i64,
        material_idx: u8,
        u1_bp: i64,
        u2_bp: i64,
    ) -> PredictionPoint {
        self.predict_point_with_cfg(
            pool,
            x1_bp,
            x2_bp,
            scale_bp,
            material_idx,
            u1_bp,
            u2_bp,
            FittingConfig::official_base(),
        )
    }

    /// Predict yield and uncertainty band using explicit `FittingConfig`.
    #[allow(clippy::too_many_arguments)]
    pub fn predict_point_with_cfg(
        &self,
        pool: &ObservationPool,
        x1_bp: i64,
        x2_bp: i64,
        scale_bp: i64,
        material_idx: u8,
        u1_bp: i64,
        u2_bp: i64,
        cfg: &FittingConfig,
    ) -> PredictionPoint {
        let fail = predict_failure_bp_with_cfg(pool, x1_bp, x2_bp, scale_bp, material_idx, cfg);
        let has_cov = pool.has_neighborhood_coverage(x1_bp, x2_bp, cfg.neighborhood_cov_radius_bp);
        let near_fail_r = cfg.cliff_break_near_radius_bp as i128;
        let cliff_break = fail.p_fail_est_bp >= cfg.cliff_break_high_fail_bp
            || (fail.p_fail_est_bp >= cfg.cliff_break_near_fail_bp
                && pool.all_observations().into_iter().any(|o| {
                    o.failure_code != FAILURE_OK
                        && dist_sq_2d(o.x1_bp, o.x2_bp, x1_bp, x2_bp) <= near_fail_r * near_fail_r
                }));

        if self.n_ok_observations == 0 {
            return PredictionPoint {
                y_bp: cfg.bp_one,
                uncertainty_bp: cfg.unobserved_uncertainty_bp,
                p_fail_est_bp: fail.p_fail_est_bp,
                p_fail_lower_bp: fail.p_fail_lower_bp,
                is_extrapolation: true,
                cliff_break,
            };
        }

        let y_bp = eval_params_point(&self.dominant, x1_bp, x2_bp, scale_bp, u1_bp, u2_bp, cfg);
        let spec = BasisSpec::from_params(&self.dominant);
        let phi_q30 = spec.eval_phi_q30(x1_bp, x2_bp, scale_bp, u1_bp, u2_bp, cfg);
        let factor = self.dominant.factor.to_factor();
        let lev_q30 = ldlt_leverage_q30(&factor, &phi_q30);
        let bp1 = cfg.bp_one.max(1);
        let lev_bp = div_round_i128(lev_q30.saturating_mul(bp1 as i128), Q30_ONE).max(0);

        let mad_sigma = (self.mad_raw_bp.max(cfg.mad_floor_bp) * cfg.mad_sigma_scale_bp) / bp1;
        let sigma_bp = mad_sigma.max(self.residual_rms_bp).max(cfg.mad_floor_bp);

        let n_eff_clamped = self.n_eff_bp.max(bp1) as i128;
        let var_mult_bp = (bp1 as i128)
            .saturating_add(div_round_i128(lev_bp.saturating_mul(bp1 as i128), n_eff_clamped))
            .min(cfg.max_var_mult_bp as i128) as i64;
        let se_scale_bp = isqrt_i64(var_mult_bp.saturating_mul(bp1));
        let mut unc_bp = mul_bp(sigma_bp, se_scale_bp);
        unc_bp = ((unc_bp as i128 * cfg.pred_band_mult_pct as i128) / 100) as i64;

        let is_extrapolation = !has_cov;
        if is_extrapolation {
            let mut min_dist = cfg.extrap_max_dist_bp;
            for o in pool.all_observations() {
                if o.weight_bp > 0 {
                    let d = isqrt_u128(dist_sq_2d(o.x1_bp, o.x2_bp, x1_bp, x2_bp) as u128)
                        .min(cfg.extrap_max_dist_bp.max(1) as u128) as i64;
                    if d < min_dist {
                        min_dist = d;
                    }
                }
            }
            let extrap_add = ((min_dist - cfg.neighborhood_cov_radius_bp).max(0)
                * cfg.extrap_slope_pct)
                / 100
                + cfg.extrap_base_add_bp;
            unc_bp = unc_bp.saturating_add(extrap_add);
        }

        PredictionPoint {
            y_bp,
            uncertainty_bp: unc_bp.clamp(cfg.mad_floor_bp, cfg.max_uncertainty_bp),
            p_fail_est_bp: fail.p_fail_est_bp,
            p_fail_lower_bp: fail.p_fail_lower_bp,
            is_extrapolation,
            cliff_break,
        }
    }

    /// Project a 17-point (`x1 = 2000..=10000` step `500`) explicit-slice curve with `"fitted"`,
    /// `"cliff_break"`, and `"unknown"` tags plus 3-tier recommended probes (conservative/balanced/frontier).
    pub fn project_slice_curve(
        &self,
        pool: &ObservationPool,
        slice: SliceContext,
    ) -> SliceCurveProjection {
        self.project_slice_curve_with_cfg(pool, slice, FittingConfig::official_base())
    }

    /// Project explicit-slice curve & 3-tier recommended probes using explicit `FittingConfig`.
    pub fn project_slice_curve_with_cfg(
        &self,
        pool: &ObservationPool,
        slice: SliceContext,
        cfg: &FittingConfig,
    ) -> SliceCurveProjection {
        let mut points = Vec::with_capacity(17);
        let mut x1 = cfg.slice_x1_start_bp;
        let slice_step = cfg.slice_x1_step_bp.max(100);
        while x1 <= cfg.slice_x1_end_bp {
            let p = self.predict_point_with_cfg(
                pool,
                x1,
                slice.x2_bp,
                slice.scale_bp,
                slice.material_idx,
                slice.u1_bp,
                slice.u2_bp,
                cfg,
            );
            let point_kind = if p.cliff_break {
                "cliff_break"
            } else if p.is_extrapolation {
                "unknown"
            } else {
                "fitted"
            };
            points.push(SliceCurvePoint {
                x1_bp: x1,
                y_bp: p.y_bp,
                lower_bound_bp: (p.y_bp - p.uncertainty_bp).max(0),
                upper_bound_bp: p.y_bp + p.uncertainty_bp,
                uncertainty_bp: p.uncertainty_bp,
                p_fail_est_bp: p.p_fail_est_bp,
                p_fail_lower_bp: p.p_fail_lower_bp,
                point_kind: point_kind.to_string(),
            });
            x1 += slice_step;
        }

        let mut candidates: Vec<(i64, i64)> = Vec::new();
        let mut gx1 = cfg.probe_grid_x1_start_bp;
        let step1 = cfg.probe_grid_x1_step_bp.max(100);
        let step2 = cfg.probe_grid_x2_step_bp.max(100);
        while gx1 <= cfg.probe_grid_x1_end_bp {
            let mut gx2 = cfg.probe_grid_x2_start_bp;
            while gx2 <= cfg.probe_grid_x2_end_bp {
                candidates.push((gx1, gx2));
                gx2 += step2;
            }
            gx1 += step1;
        }
        if let Some(ref pend) = self.pending_candidate {
            candidates.push(pend.confirmation_target);
        }
        for cl in &self.anomaly_clusters {
            candidates.push((
                cl.center_x1_bp
                    .clamp(cfg.probe_grid_x1_start_bp, cfg.probe_grid_x1_end_bp),
                cl.center_x2_bp.clamp(1_000, 9_000),
            ));
        }

        let eval_cand = |cx1: i64, cx2: i64| -> PredictionPoint {
            self.predict_point_with_cfg(
                pool,
                cx1,
                cx2,
                slice.scale_bp,
                slice.material_idx,
                slice.u1_bp,
                slice.u2_bp,
                cfg,
            )
        };

        let bp1 = cfg.bp_one;
        let mut best_cons = (
            cfg.conservative_default_x1_bp,
            slice.x2_bp,
            eval_cand(cfg.conservative_default_x1_bp, slice.x2_bp),
            i64::MIN,
        );
        for &(cx1, cx2) in &candidates {
            let p = eval_cand(cx1, cx2);
            if p.p_fail_est_bp > cfg.conservative_max_fail_bp {
                continue;
            }
            let surv_bp = (bp1 - p.p_fail_est_bp).max(0);
            let score = mul_bp(
                p.y_bp - p.uncertainty_bp / cfg.conservative_unc_div.max(1),
                surv_bp,
            );
            if score > best_cons.3 {
                best_cons = (cx1, cx2, p, score);
            }
        }

        let best_bal = if let Some(ref pend) = self.pending_candidate {
            let (tx1, tx2) = pend.confirmation_target;
            let p = eval_cand(tx1, tx2);
            if p.p_fail_lower_bp < cfg.balanced_confirm_max_fail_lower_bp {
                (tx1, tx2, p, "确认待验证高阶反常假说靶点".to_string())
            } else {
                let mut b = (
                    cfg.balanced_default_x1_bp,
                    slice.x2_bp,
                    eval_cand(cfg.balanced_default_x1_bp, slice.x2_bp),
                    i64::MIN,
                );
                for &(cx1, cx2) in &candidates {
                    let cp = eval_cand(cx1, cx2);
                    let surv = (bp1 - cp.p_fail_est_bp).max(0);
                    let gate =
                        (bp1 - (cfg.gate_fail_num * cp.p_fail_lower_bp) / cfg.gate_fail_den.max(1))
                            .max(0);
                    let sc = mul_bp(cp.y_bp, surv)
                        + mul_bp(cp.uncertainty_bp / cfg.balanced_unc_div.max(1), gate);
                    if sc > b.3 {
                        b = (cx1, cx2, cp, sc);
                    }
                }
                (b.0, b.1, b.2, "存活折算期望收益与探索平衡点".to_string())
            }
        } else {
            let mut b = (
                cfg.balanced_default_x1_bp,
                slice.x2_bp,
                eval_cand(cfg.balanced_default_x1_bp, slice.x2_bp),
                i64::MIN,
            );
            for &(cx1, cx2) in &candidates {
                let cp = eval_cand(cx1, cx2);
                let surv = (bp1 - cp.p_fail_est_bp).max(0);
                let gate =
                    (bp1 - (cfg.gate_fail_num * cp.p_fail_lower_bp) / cfg.gate_fail_den.max(1))
                        .max(0);
                let sc = mul_bp(cp.y_bp, surv)
                    + mul_bp(cp.uncertainty_bp / cfg.balanced_unc_div.max(1), gate);
                if sc > b.3 {
                    b = (cx1, cx2, cp, sc);
                }
            }
            (b.0, b.1, b.2, "存活折算期望收益与探索平衡点".to_string())
        };

        let mut best_front = (
            cfg.frontier_default_x1_bp,
            slice.x2_bp,
            eval_cand(cfg.frontier_default_x1_bp, slice.x2_bp),
            i64::MIN,
        );
        for &(cx1, cx2) in &candidates {
            if (cx1, cx2) == (best_cons.0, best_cons.1) || (cx1, cx2) == (best_bal.0, best_bal.1) {
                continue;
            }
            let cp = eval_cand(cx1, cx2);
            let surv = (bp1 - cp.p_fail_est_bp).max(0);
            let gate =
                (bp1 - (cfg.gate_fail_num * cp.p_fail_lower_bp) / cfg.gate_fail_den.max(1)).max(0);
            let novel_bonus = if pool.has_neighborhood_coverage(
                cx1,
                cx2,
                cfg.frontier_novel_radius_bp,
            ) {
                0
            } else {
                mul_bp(cfg.frontier_novel_bonus_bp, gate)
            };
            let sc = mul_bp(cp.y_bp, surv)
                + mul_bp(cp.uncertainty_bp * cfg.frontier_unc_mult, gate)
                + novel_bonus;
            if sc > best_front.3 {
                best_front = (cx1, cx2, cp, sc);
            }
        }

        let recommended_probes = vec![
            RecommendedProbe {
                tier: "conservative".to_string(),
                x1_bp: best_cons.0,
                x2_bp: best_cons.1,
                expected_yield_bp: best_cons.2.y_bp,
                uncertainty_bp: best_cons.2.uncertainty_bp,
                p_fail_est_bp: best_cons.2.p_fail_est_bp,
                rationale: "低失稳风险高把握保守试车点".to_string(),
            },
            RecommendedProbe {
                tier: "balanced".to_string(),
                x1_bp: best_bal.0,
                x2_bp: best_bal.1,
                expected_yield_bp: best_bal.2.y_bp,
                uncertainty_bp: best_bal.2.uncertainty_bp,
                p_fail_est_bp: best_bal.2.p_fail_est_bp,
                rationale: best_bal.3,
            },
            RecommendedProbe {
                tier: "frontier".to_string(),
                x1_bp: best_front.0,
                x2_bp: best_front.1,
                expected_yield_bp: best_front.2.y_bp,
                uncertainty_bp: best_front.2.uncertainty_bp,
                p_fail_est_bp: best_front.2.p_fail_est_bp,
                rationale: "高信息增益未知前沿探针（受失稳下界门控）".to_string(),
            },
        ];

        SliceCurveProjection {
            slice,
            active_tier: self.dominant.tier,
            points,
            recommended_probes,
        }
    }

    /// Estimate the best operating point `(best_x1_bp, best_x2_bp, predicted_y_bp)` strictly from
    /// the fitted empirical model (ZERO hidden truth!).
    pub fn estimated_best_operating_point(
        &self,
        pool: &ObservationPool,
        scale_bp: i64,
        material_idx: u8,
        u1_bp: i64,
        u2_bp: i64,
    ) -> (i64, i64, i64) {
        self.estimated_best_operating_point_with_cfg(
            pool,
            scale_bp,
            material_idx,
            u1_bp,
            u2_bp,
            FittingConfig::official_base(),
        )
    }

    /// Estimate the best operating point using explicit `FittingConfig`.
    pub fn estimated_best_operating_point_with_cfg(
        &self,
        pool: &ObservationPool,
        scale_bp: i64,
        material_idx: u8,
        u1_bp: i64,
        u2_bp: i64,
        cfg: &FittingConfig,
    ) -> (i64, i64, i64) {
        if self.n_ok_observations == 0 {
            return (cfg.best_op_default_x1_bp, cfg.feature_center_bp, cfg.bp_one);
        }

        let mut candidates: Vec<(i64, i64)> = Vec::new();
        let mut x1 = cfg.probe_grid_x1_start_bp;
        while x1 <= cfg.probe_grid_x1_end_bp {
            let mut x2 = 1_000i64;
            while x2 <= 9_000 {
                candidates.push((x1, x2));
                x2 += 500;
            }
            x1 += 250;
        }
        for o in pool.all_observations() {
            if o.failure_code == FAILURE_OK && o.weight_bp > 0 {
                candidates.push((o.x1_bp.clamp(1_800, 10_000), o.x2_bp.clamp(0, 10_000)));
            }
        }
        for cl in &self.anomaly_clusters {
            if cl.confirmed {
                candidates.push((
                    cl.center_x1_bp.clamp(1_800, 10_000),
                    cl.center_x2_bp.clamp(0, 10_000),
                ));
            }
        }

        let mut best = (cfg.best_op_default_x1_bp, cfg.feature_center_bp, cfg.bp_one);
        let mut best_score = i64::MIN;
        for (cx1, cx2) in candidates {
            let p =
                self.predict_point_with_cfg(pool, cx1, cx2, scale_bp, material_idx, u1_bp, u2_bp, cfg);
            if p.cliff_break {
                continue;
            }
            let surv = (cfg.bp_one - p.p_fail_est_bp).max(0);
            let extrap_pen = if p.is_extrapolation {
                cfg.best_op_extrap_pen_bp
            } else {
                0
            };
            let score =
                mul_bp(p.y_bp - p.uncertainty_bp / cfg.best_op_unc_div.max(1), surv) - extrap_pen;
            if score > best_score {
                best_score = score;
                best = (cx1, cx2, p.y_bp);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_obs(x1: i64, x2: i64, y: i64, day: u64) -> Observation {
        Observation {
            x1_bp: x1,
            x2_bp: x2,
            scale_bp: 10_000,
            material_idx: 0,
            u1_bp: 0,
            u2_bp: 0,
            y_bp: y,
            heat_bp: 10_000,
            instability_bp: 1_500,
            failure_code: FAILURE_OK,
            noise_tier: 0,
            weight_bp: 10_000,
            source_kind: SOURCE_BENCH,
            day,
        }
    }

    #[test]
    fn astra_2x2_counterexample_matrix_q30_precision_and_nonnegative_leverage() {
        // Astra's exact counterexample from 05_review_astra.md B3:
        // v = (4901, 5000), A = v*v^T + 500*I = [[24020301, 24505000], [24505000, 25000500]]
        // Exact D_1 = 24_510_150_500 / 24_020_301 = 1020.39314578... (10_000-bp fixed point gave -22!)
        let a_q30 = vec![
            vec![24_020_301i128 * Q30_ONE, 24_505_000i128 * Q30_ONE],
            vec![24_505_000i128 * Q30_ONE, 25_000_500i128 * Q30_ONE],
        ];
        let d_min_q30 = 100i128 * Q30_ONE;
        let factor = ldlt_factorize_q30(&a_q30, d_min_q30).expect("Q30 LDLT must factor Astra's matrix");

        assert_eq!(factor.d_q30[0], 24_020_301i128 * Q30_ONE);
        // Exact D_1 * Q30_ONE = round(24510150500 * 2^30 / 24020301) = 1_095_638_762_990.
        let exact_d1_q30 = div_round_i128(24_510_150_500i128 * Q30_ONE, 24_020_301i128);
        let d1_err_q30 = (factor.d_q30[1] - exact_d1_q30).abs();
        // Error must be < 0.05 in real units (< 0.005% relative error vs exact 1020.393!).
        assert!(
            d1_err_q30 * 20 < Q30_ONE,
            "D1 Q30 error too large: got {}, exact {}, diff {}",
            factor.d_q30[1],
            exact_d1_q30,
            d1_err_q30
        );

        // Solve A x = b where true x = (3, -2):
        // b0 = 3*24020301 - 2*24505000 = 23_050_903
        // b1 = 3*24505000 - 2*25000500 = 23_514_000
        let b_q30 = vec![23_050_903i128 * Q30_ONE, 23_514_000i128 * Q30_ONE];
        let x_q30 = ldlt_solve_q30(&factor, &b_q30);
        assert!((x_q30[0] - 3 * Q30_ONE).abs() < Q30_ONE / 1_000);
        assert!((x_q30[1] - (-2 * Q30_ONE)).abs() < Q30_ONE / 1_000);

        // Leverage phi^T A^-1 phi for phi = (1, -1): exact = 98_030_801 / 24_510_150_500 * Q30_ONE = 4_294_538.
        let phi_q30 = vec![Q30_ONE, -Q30_ONE];
        let lev_q30 = ldlt_leverage_q30(&factor, &phi_q30);
        let exact_lev_q30 = div_round_i128(98_030_801i128 * Q30_ONE, 24_510_150_500i128);
        assert!(lev_q30 > 0);
        assert!(
            (lev_q30 - exact_lev_q30).abs() <= 200,
            "leverage mismatch: got {}, exact {}",
            lev_q30,
            exact_lev_q30
        );

        // Singular matrix MUST cleanly return Err(FitError::IllConditioned) (never clamp negative variance!).
        let singular = vec![
            vec![24_020_301i128 * Q30_ONE, 24_505_000i128 * Q30_ONE],
            vec![24_505_000i128 * Q30_ONE, 25_000_000i128 * Q30_ONE],
        ];
        // Note: 4901^2 = 24_019_801, 4901*5000 = 24_505_000, 5000^2 = 25_000_000 -> D1 ≈ 500 > 100.
        // True rank-1 singular matrix v*v^T:
        let rank1 = vec![
            vec![24_019_801i128 * Q30_ONE, 24_505_000i128 * Q30_ONE],
            vec![24_505_000i128 * Q30_ONE, 25_000_000i128 * Q30_ONE],
        ];
        assert_eq!(
            ldlt_factorize_q30(&rank1, d_min_q30),
            Err(FitError::IllConditioned)
        );
        // Near-singular below pivot floor also cleanly fails:
        assert_eq!(
            ldlt_factorize_q30(&singular, 2_000i128 * Q30_ONE),
            Err(FitError::IllConditioned)
        );
    }

    #[test]
    fn observation_pool_enforces_112_cap_and_clt_free_mad_raw() {
        let mut pool = ObservationPool::new();
        for i in 0..200u64 {
            let x1 = 2_000 + ((i * 397) % 7_500) as i64;
            let x2 = 1_500 + ((i * 613) % 7_000) as i64;
            let noise = if i % 2 == 0 { 220 } else { -220 };
            let mut o = mk_obs(x1, x2, 10_000 + noise, i + 1);
            o.scale_bp = if i % 5 == 0 { 20_000 } else { 10_000 };
            let is_lm = i % 10 == 0;
            pool.insert(o, is_lm);
        }

        assert_eq!(pool.total_inserted, 200);
        assert!(pool.stratified.len() <= STRATIFIED_CAP);
        assert!(pool.calibration_ring.len() <= CALIBRATION_RING_CAP);
        assert!(pool.landmarks.len() <= LANDMARKS_CAP);
        assert_eq!(pool.stratified.len(), STRATIFIED_CAP);
        assert_eq!(pool.calibration_ring.len(), CALIBRATION_RING_CAP);
        assert_eq!(pool.landmarks.len(), LANDMARKS_CAP);
        assert_eq!(pool.all_observations().len(), POOL_TOTAL_CAP);
        assert_eq!(pool.distinct_scale_count(), 2);

        // CLT-free MAD_raw on alternating ±220 raw observations MUST stay exactly 220 (no sqrt(N) shrinkage!).
        let mad = pool.mad_raw_bp(|_| 10_000);
        assert_eq!(mad, 220);

        let hist_sum: u64 = pool.coverage_hist.iter().map(|&c| c as u64).sum();
        assert_eq!(hist_sum, 200);
    }

    #[test]
    fn tiered_progression_m0_m1_m2_m3_m4_and_oneshot_confirmation() {
        // 1. M0 (< 4 obs) -> M1 (>= 4 obs on smooth quadratic)
        let quad = |x1: i64, x2: i64| -> i64 {
            let t1 = (x1 - 5_000) / 100;
            let t2 = (x2 - 5_000) / 100;
            11_200 + t1 * 38 - (t2 * t2) / 3
        };
        let mut pool = ObservationPool::new();
        for (i, &(x1, x2)) in [(2_200, 5_000), (2_800, 4_800), (3_400, 5_200)].iter().enumerate() {
            pool.insert(mk_obs(x1, x2, quad(x1, x2), i as u64 + 1), false);
        }
        let m0 = refit_domain_model(&pool, None);
        assert_eq!(m0.dominant.tier, ModelTier::M0);

        let pts_m1 = [
            (4_200, 4_000),
            (4_800, 6_000),
            (5_400, 5_000),
            (6_000, 3_500),
            (6_600, 6_500),
            (7_200, 5_000),
            (3_000, 3_000),
            (5_000, 7_000),
        ];
        for (idx, &(x1, x2)) in pts_m1.iter().enumerate() {
            pool.insert(mk_obs(x1, x2, quad(x1, x2), 10 + idx as u64), false);
        }
        let m1 = refit_domain_model(&pool, Some(&m0));
        assert_eq!(m1.dominant.tier, ModelTier::M1);
        assert!(m1.anomaly_clusters.is_empty());

        // 2. M1 -> M2 (sharp hinge ramp above x1 = 6000) with 1-shot confirmation
        let mut pool_m2 = ObservationPool::new();
        let hinge_fn = |x1: i64, x2: i64| -> i64 {
            let base = 10_000 + (x1 - 2_000) / 5 - ((x2 - 5_000).abs()) / 8;
            let extra = if x1 > 6_000 { (x1 - 6_000) * 14 / 10 } else { 0 };
            base + extra
        };
        for idx in 0..16 {
            let x1 = 2_000 + idx * 500;
            let x2 = 4_000 + ((idx % 3) * 1_000);
            pool_m2.insert(mk_obs(x1, x2, hinge_fn(x1, x2), idx as u64 + 1), false);
        }
        let m2_pending = refit_domain_model(&pool_m2, None);
        assert_eq!(m2_pending.dominant.tier, ModelTier::M1);
        let pend_m2 = m2_pending
            .pending_candidate
            .as_ref()
            .expect("M2 hinge should be proposed as pending candidate");
        assert_eq!(pend_m2.params.tier, ModelTier::M2);

        // Execute 1-shot independent confirmation at target!
        let (tx1, tx2) = pend_m2.confirmation_target;
        pool_m2.insert(mk_obs(tx1, tx2, hinge_fn(tx1, tx2), 50), false);
        let m2_confirmed = refit_domain_model(&pool_m2, Some(&m2_pending));
        assert_eq!(m2_confirmed.dominant.tier, ModelTier::M2);
        assert!(m2_confirmed.pending_candidate.is_none());
        assert_eq!(m2_confirmed.confirmed_upgrades, 1);

        // 3. M1 -> M3 (localized twin resonance peak detected by >=2 calibration_ring outliers within 600 bp)
        let twin_fn = |x1: i64, x2: i64| -> i64 {
            let base = quad(x1, x2);
            let peak = (lorentzian_2d_bp(x1, 8_200, 550, x2, 7_000, 550) * 3_800) / 10_000;
            base + peak
        };
        let mut pool_m3 = ObservationPool::new();
        let bg_pts = [
            (2_200, 5_000),
            (2_800, 4_200),
            (3_400, 5_800),
            (4_000, 3_500),
            (4_600, 6_500),
            (5_200, 5_000),
            (5_800, 4_000),
            (6_400, 6_000),
            (7_000, 3_500),
            (7_600, 4_500),
            (8_800, 3_500),
            (9_200, 5_000),
            (6_200, 7_500),
            (4_400, 5_000),
        ];
        for (i, &(x1, x2)) in bg_pts.iter().enumerate() {
            pool_m3.insert(mk_obs(x1, x2, twin_fn(x1, x2), i as u64 + 1), false);
        }
        let m3_base = refit_domain_model(&pool_m3, None);
        assert_eq!(m3_base.dominant.tier, ModelTier::M1);

        // Two independent calibration_ring probes near hidden peak (distance 224 bp <= 600 bp).
        pool_m3.insert(mk_obs(8_100, 6_950, twin_fn(8_100, 6_950), 30), false);
        pool_m3.insert(mk_obs(8_300, 7_050, twin_fn(8_300, 7_050), 31), false);
        let m3_pending = refit_domain_model(&pool_m3, Some(&m3_base));
        assert!(!m3_pending.anomaly_clusters.is_empty(), "AnomalyCluster must be registered");
        assert_eq!(m3_pending.dominant.tier, ModelTier::M1);
        let pend_m3 = m3_pending
            .pending_candidate
            .as_ref()
            .expect("M3 must be proposed as pending candidate");
        assert_eq!(pend_m3.params.tier, ModelTier::M3);

        // 1-shot confirmation at confirmation_target promotes to M3!
        let (c1, c2) = pend_m3.confirmation_target;
        pool_m3.insert(mk_obs(c1, c2, twin_fn(c1, c2), 40), false);
        let m3_confirmed = refit_domain_model(&pool_m3, Some(&m3_pending));
        assert_eq!(m3_confirmed.dominant.tier, ModelTier::M3);
        assert!(m3_confirmed.anomaly_clusters[0].confirmed);

        // 4. M4 (multi-scale cross-terms) + 1-shot confirmation
        let scale_fn = |x1: i64, x2: i64, scale_bp: i64| -> i64 {
            let base = quad(x1, x2);
            let s_bonus = ((scale_bp - 10_000) * 2_400) / 10_000;
            base + s_bonus
        };
        let mut pool_m4 = ObservationPool::new();
        for (i, &(x1, x2)) in bg_pts.iter().enumerate() {
            let scale = if i % 2 == 0 { 10_000 } else { 22_000 };
            let mut o = mk_obs(x1, x2, scale_fn(x1, x2, scale), i as u64 + 1);
            o.scale_bp = scale;
            pool_m4.insert(o, false);
        }
        let m4_pending = refit_domain_model(&pool_m4, None);
        assert!(m4_pending.dominant.tier <= ModelTier::M1);
        let pend_m4 = m4_pending
            .pending_candidate
            .as_ref()
            .expect("M4 multi-scale candidate should be proposed");
        assert_eq!(pend_m4.params.tier, ModelTier::M4);

        let (m4_x1, m4_x2) = pend_m4.confirmation_target;
        let mut confirm_obs = mk_obs(m4_x1, m4_x2, scale_fn(m4_x1, m4_x2, 22_000), 60);
        confirm_obs.scale_bp = 22_000;
        pool_m4.insert(confirm_obs, false);
        let m4_confirmed = refit_domain_model(&pool_m4, Some(&m4_pending));
        assert_eq!(m4_confirmed.dominant.tier, ModelTier::M4);

        // Verify JSON Value serialization works cleanly (no i128 serde_json::Value errors!)
        let val = serde_json::to_value(&m3_confirmed).expect("FittedDomainModel must serialize to JSON Value");
        let roundtrip: FittedDomainModel = serde_json::from_value(val).expect("roundtrip FittedDomainModel");
        assert_eq!(roundtrip, m3_confirmed);

        // 5. Verify false-alarm rejection: if the 1-shot confirmation lands back on baseline M1, do NOT promote!
        let mut pool_fa = ObservationPool::new();
        for (i, &(x1, x2)) in bg_pts.iter().enumerate() {
            pool_fa.insert(mk_obs(x1, x2, quad(x1, x2), i as u64 + 1), false);
        }
        let fa_base = refit_domain_model(&pool_fa, None);
        // Inject two lucky noise spikes near (8200, 7000)
        pool_fa.insert(mk_obs(8_100, 6_950, quad(8_100, 6_950) + 3_200, 30), false);
        pool_fa.insert(mk_obs(8_300, 7_050, quad(8_300, 7_050) + 3_200, 31), false);
        let fa_pending = refit_domain_model(&pool_fa, Some(&fa_base));
        assert_eq!(fa_pending.dominant.tier, ModelTier::M1);
        let fa_pend = fa_pending
            .pending_candidate
            .as_ref()
            .expect("two spikes should propose pending M3");
        // Confirmation shot reveals true underlying quad (no peak!) -> MUST reject upgrade!
        let (fx1, fx2) = fa_pend.confirmation_target;
        pool_fa.insert(mk_obs(fx1, fx2, quad(fx1, fx2), 40), false);
        let fa_after = refit_domain_model(&pool_fa, Some(&fa_pending));
        assert_eq!(fa_after.dominant.tier, ModelTier::M1, "failed 1-shot confirmation must NOT promote M3");
    }

    #[test]
    fn slice_curve_breaks_cliffs_marks_unknown_and_recommends_3_probe_tiers() {
        let mut pool = ObservationPool::new();
        // Observed safe low-energy zone [2000..=3500]
        for (i, &x1) in [2_000, 2_500, 3_000, 3_500, 2_250, 2_750].iter().enumerate() {
            pool.insert(mk_obs(x1, 5_000, 10_000 + (x1 - 2_000) / 3, i as u64 + 1), false);
        }
        // Observed repeated thermal cliff failures around x1 = 8_500!
        for i in 0..6u64 {
            let mut fail_obs = mk_obs(8_500, 5_000, 4_000, 20 + i);
            fail_obs.failure_code = FAILURE_THERMAL_CLIFF;
            fail_obs.instability_bp = 9_600;
            pool.insert(fail_obs, i == 0);
        }

        let model = refit_domain_model(&pool, None);
        let slice = SliceContext::default();
        let proj = model.project_slice_curve(&pool, slice);
        assert_eq!(proj.points.len(), 17);
        assert_eq!(proj.points[0].x1_bp, 2_000);
        assert_eq!(proj.points[16].x1_bp, 10_000);
        assert_eq!(proj.points[0].point_kind, "fitted");
        // Mid-zone x1 = 6_000 has no observations within 1500 bp -> strictly marked "unknown"
        let pt_6000 = proj.points.iter().find(|p| p.x1_bp == 6_000).unwrap();
        assert_eq!(pt_6000.point_kind, "unknown");
        // Cliff zone x1 = 8_500 -> strictly marked "cliff_break" with high p_fail_lower_bp!
        let pt_8500 = proj.points.iter().find(|p| p.x1_bp == 8_500).unwrap();
        assert_eq!(pt_8500.point_kind, "cliff_break");
        assert!(pt_8500.p_fail_est_bp >= 7_000);

        assert_eq!(proj.recommended_probes.len(), 3);
        assert_eq!(proj.recommended_probes[0].tier, "conservative");
        assert_eq!(proj.recommended_probes[1].tier, "balanced");
        assert_eq!(proj.recommended_probes[2].tier, "frontier");

        let (bx1, _bx2, by) = model.estimated_best_operating_point(&pool, 10_000, 0, 0, 0);
        assert!(bx1 < 8_000, "best operating point must avoid cliff zone: got {}", bx1);
        assert!(by >= 9_000);
    }
}
