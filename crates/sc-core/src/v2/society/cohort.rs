//! Phase 0 — Mutually-Exclusive Demographic, Age-Ring & Occupational Self-Selection Ledger.
//!
//! Hard Engineering Invariants (`06_final_design.md` §3.4 — Closes B1, M3, PA-M1):
//! 1. Mutually-exclusive occupancy: `(occupation, skill, age_band, archetype)` partitions NEVER overlap.
//!    Hiring 80 curious youth into `AcademyResearch` immediately removes them from `GeneralCivilian`.
//! 2. Exact age-year ring buffer (`Child[12]`, `Youth[8]`, `YoungAdult[15]`, `MidAdult[20]`, `Elder`):
//!    A newborn ALWAYS spends 12 full years in `Child` before graduating to `Youth` (zero band leakage!).
//! 3. Cumulative vocational shift cap: occupational re-education shifts cohort culture strictly within
//!    `age_plasticity × max_cumulative_vocational_shift_bp` (never compounding 15%/month!).
//! 4. Exact natural-person conservation:
//!    `Σ(occ, age, arch) pop[planet, skill] == StrataLedger.planet_civilians[planet][skill]`
//!    and `OriginCohort Drift == 0` after every monthly tick and atomic occupation transfer!
//! 5. 100% pure-integer (`i64`/`i128`), deterministic `BTreeMap`, `DailyLuaCalls == 0`.

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::society::behavior::{div_trunc_zero, BP_SCALE};
use crate::v2::society::state::{CivilStratum, StratumVector};
use crate::v2::types::{ColonizationStage, PlanetId, WorldV2};

pub const AGE_BAND_COUNT: usize = 5;
pub const MAX_RING_YEARS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeBand {
    Child = 0,      // 0–11 years (12 slots)
    Youth = 1,      // 12–19 years (8 slots)
    YoungAdult = 2, // 20–34 years (15 slots)
    MidAdult = 3,   // 35–54 years (20 slots)
    Elder = 4,      // 55+ years (open)
}

impl AgeBand {
    pub const ALL: [Self; AGE_BAND_COUNT] = [
        Self::Child,
        Self::Youth,
        Self::YoungAdult,
        Self::MidAdult,
        Self::Elder,
    ];

    #[inline]
    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn from_idx(i: usize) -> Self {
        match i {
            0 => Self::Child,
            1 => Self::Youth,
            2 => Self::YoungAdult,
            3 => Self::MidAdult,
            _ => Self::Elder,
        }
    }
}

/// Mutually-exclusive civilian/reserve occupancy partitions on a planet (closes B1!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OccupationKind {
    GeneralCivilian = 0,
    AcademyResearch = 1,
    DomesticIndustry = 2,
    Bureaucracy = 3,
    MilitaryReserve = 4,
}

impl OccupationKind {
    pub const ALL: [Self; 5] = [
        Self::GeneralCivilian,
        Self::AcademyResearch,
        Self::DomesticIndustry,
        Self::Bureaucracy,
        Self::MilitaryReserve,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CohortKey {
    pub occupation: OccupationKind,
    pub skill: CivilStratum,
    pub age: AgeBand,
    pub archetype: u8,
}

/// Exact annual age-cohort ring buffer for one planet so newborns NEVER leak into Youth early (closes M3).
/// Each band `b ∈ 0..4` stores `band_len[b]` annual buckets (`<= 20` slots); `ring_heads[b]` points
/// to the oldest bucket that graduates to band `b + 1` once every 12 months.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgeYearRing {
    /// Annual cohort counts per band (`Child`: 0..12, `Youth`: 0..8, `YoungAdult`: 0..15, `MidAdult`: 0..20).
    pub band_years_pop: [[i64; MAX_RING_YEARS]; 4],
    pub band_lengths: [u8; 4],
    pub ring_heads: [u8; 4],
    pub elder_pop: i64,
    pub months_since_last_roll: u8,
}

impl Default for AgeYearRing {
    fn default() -> Self {
        Self {
            band_years_pop: [[0; MAX_RING_YEARS]; 4],
            band_lengths: [12, 8, 15, 20],
            ring_heads: [0; 4],
            elder_pop: 0,
            months_since_last_roll: 0,
        }
    }
}

impl AgeYearRing {
    pub fn band_total(&self, band: AgeBand) -> i64 {
        match band {
            AgeBand::Elder => self.elder_pop,
            _ => {
                let b = band.idx();
                let len = (self.band_lengths[b] as usize).min(MAX_RING_YEARS);
                self.band_years_pop[b][..len].iter().copied().sum()
            }
        }
    }

    pub fn total(&self) -> i64 {
        AgeBand::ALL.iter().map(|&b| self.band_total(b)).sum()
    }

    /// Initialize annual ring uniformly from target band totals (exact sum preservation!).
    pub fn seed_from_band_totals(&mut self, band_totals: [i64; AGE_BAND_COUNT], band_lengths: [u8; 4]) {
        self.band_lengths = [
            band_lengths[0].clamp(1, MAX_RING_YEARS as u8),
            band_lengths[1].clamp(1, MAX_RING_YEARS as u8),
            band_lengths[2].clamp(1, MAX_RING_YEARS as u8),
            band_lengths[3].clamp(1, MAX_RING_YEARS as u8),
        ];
        self.ring_heads = [0; 4];
        self.months_since_last_roll = 0;
        for b in 0..4 {
            self.band_years_pop[b] = [0; MAX_RING_YEARS];
            let len = self.band_lengths[b] as usize;
            let tot = band_totals[b].max(0);
            let q = tot / (len as i64);
            let rem = (tot % (len as i64)) as usize;
            for i in 0..len {
                self.band_years_pop[b][i] = q + i64::from(i < rem);
            }
        }
        self.elder_pop = band_totals[4].max(0);
    }

    /// Add newborns strictly into the newest slot of `Child` (takes full `band_lengths[0]` years to graduate!).
    pub fn add_births(&mut self, births: i64) {
        if births <= 0 {
            return;
        }
        let len = self.band_lengths[0].max(1) as usize;
        // Newest slot is immediately behind `ring_heads[0]` (mod len), so it graduates LAST (after `len` rolls)!
        let newest = (self.ring_heads[0] as usize + len - 1) % len;
        self.band_years_pop[0][newest] = self.band_years_pop[0][newest].saturating_add(births);
    }

    /// Adjust one band's total by `delta` (proportional across its annual slots, exact zero-drift).
    pub fn adjust_band_total(&mut self, band: AgeBand, delta: i64) {
        if delta == 0 {
            return;
        }
        if band == AgeBand::Elder {
            self.elder_pop = (self.elder_pop + delta).max(0);
            return;
        }
        let b = band.idx();
        let len = (self.band_lengths[b] as usize).clamp(1, MAX_RING_YEARS);
        if delta > 0 {
            // Distribute evenly starting at newest slot
            let q = delta / (len as i64);
            let rem = (delta % (len as i64)) as usize;
            for i in 0..len {
                let slot = (self.ring_heads[b] as usize + len - 1 - i) % len;
                self.band_years_pop[b][slot] += q + i64::from(i < rem);
            }
        } else {
            // Deduct proportionally from non-empty slots (never negative)
            let mut need = -delta;
            let cur: i64 = self.band_years_pop[b][..len].iter().copied().sum();
            if cur <= 0 {
                return;
            }
            if need >= cur {
                for slot in &mut self.band_years_pop[b][..len] {
                    *slot = 0;
                }
                return;
            }
            let mut taken = 0i64;
            for i in 0..len {
                let share = ((i128::from(self.band_years_pop[b][i]) * i128::from(need)) / i128::from(cur)) as i64;
                let d = share.min(self.band_years_pop[b][i]);
                self.band_years_pop[b][i] -= d;
                taken += d;
            }
            need -= taken;
            // Remainder from largest slots deterministically
            while need > 0 {
                let Some((best_i, _)) = self.band_years_pop[b][..len]
                    .iter()
                    .enumerate()
                    .filter(|(_, &v)| v > 0)
                    .max_by(|a, b_el| a.1.cmp(b_el.1).then_with(|| b_el.0.cmp(&a.0)))
                else {
                    break;
                };
                let step = need.min(self.band_years_pop[b][best_i]);
                self.band_years_pop[b][best_i] -= step;
                need -= step;
            }
        }
    }

    /// Advance one month; every 12th month rotate all 4 rings forward by 1 exact year,
    /// returning `[grad_child_to_youth, grad_youth_to_young, grad_young_to_mid, grad_mid_to_elder]`.
    pub fn step_month(&mut self) -> [i64; 4] {
        self.months_since_last_roll = self.months_since_last_roll.saturating_add(1);
        if self.months_since_last_roll < 12 {
            return [0; 4];
        }
        self.months_since_last_roll = 0;
        let mut grads = [0i64; 4];
        // Pop oldest slot from each band (top-down so each incoming graduation sits in the newly vacated newest slot)
        let mut carry = [0i64; 4];
        for b in 0..4 {
            let len = (self.band_lengths[b] as usize).clamp(1, MAX_RING_YEARS);
            let head = (self.ring_heads[b] as usize) % len;
            carry[b] = self.band_years_pop[b][head];
            self.band_years_pop[b][head] = 0;
            self.ring_heads[b] = ((head + 1) % len) as u8;
            grads[b] = carry[b];
        }
        // Incoming into Youth, YoungAdult, MidAdult newest slots; MidAdult graduates into Elder
        for b in 0..3 {
            let next_b = b + 1;
            let len = (self.band_lengths[next_b] as usize).clamp(1, MAX_RING_YEARS);
            let newest = (self.ring_heads[next_b] as usize + len - 1) % len;
            self.band_years_pop[next_b][newest] =
                self.band_years_pop[next_b][newest].saturating_add(carry[b]);
        }
        self.elder_pop = self.elder_pop.saturating_add(carry[3]);
        grads
    }
}

/// Per-planet mutually-exclusive conserved demographic, occupation & archetype ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanetCohortLedger {
    pub initialized: bool,
    pub archetype_k: u8,
    /// Mutually-exclusive non-empty partition counts: `sum(skill == s) == StrataLedger.planet_civilians[pl][s]`.
    #[serde(with = "crate::v2::types::map_as_vec")]
    pub partitions: BTreeMap<CohortKey, i64>,
    /// Exact annual age-year ring buffer guaranteeing zero early band leakage.
    pub age_ring: AgeYearRing,
    /// Cumulative vocational cultural shift per occupation (strictly capped by `max_cumulative_vocational_shift_bp`!).
    pub occ_cumulative_shift_bp: BTreeMap<OccupationKind, [i16; 3]>,
}

impl PlanetCohortLedger {
    /// Single-pass marginal summary `[skill_totals; 4]` and `[age_totals; 5]` (eliminates 9x BTreeMap scans!).
    pub fn summarize_totals(&self) -> ([i64; 4], [i64; AGE_BAND_COUNT]) {
        let mut skills = [0i64; 4];
        let mut ages = [0i64; AGE_BAND_COUNT];
        for (k, &v) in &self.partitions {
            let s_idx = match k.skill {
                CivilStratum::Unskilled => 0,
                CivilStratum::Literate => 1,
                CivilStratum::Skilled => 2,
                CivilStratum::Researcher => 3,
            };
            skills[s_idx] += v;
            ages[k.age.idx()] += v;
        }
        (skills, ages)
    }

    pub fn total_persons(&self) -> i64 {
        self.partitions.values().copied().sum()
    }

    pub fn skill_total(&self, skill: CivilStratum) -> i64 {
        self.partitions
            .iter()
            .filter(|(k, _)| k.skill == skill)
            .map(|(_, &v)| v)
            .sum()
    }

    pub fn occupation_total(&self, occ: OccupationKind) -> i64 {
        self.partitions
            .iter()
            .filter(|(k, _)| k.occupation == occ)
            .map(|(_, &v)| v)
            .sum()
    }

    pub fn age_total(&self, age: AgeBand) -> i64 {
        self.partitions
            .iter()
            .filter(|(k, _)| k.age == age)
            .map(|(_, &v)| v)
            .sum()
    }

    /// Atomically move up to `requested_heads` matching `(from_occ, skill, age_filter, preferred_archetypes)`
    /// into `to_occ`. Strictly rejects double-counting: moved heads are deducted from `from_occ`
    /// in the same transaction! Returns exact actual moved headcount.
    pub fn atomic_transfer_occupation(
        &mut self,
        from_occ: OccupationKind,
        to_occ: OccupationKind,
        skill_filter: Option<CivilStratum>,
        age_filter: &[AgeBand],
        archetype_weights_bp: &[i64],
        requested_heads: i64,
    ) -> i64 {
        if requested_heads <= 0 || from_occ == to_occ {
            return 0;
        }
        let mut eligible: Vec<(CohortKey, i64, i128)> = Vec::new();
        let mut avail_total = 0i64;
        let mut weight_sum: i128 = 0;

        for (&k, &count) in &self.partitions {
            if count <= 0 || k.occupation != from_occ {
                continue;
            }
            if skill_filter.is_some_and(|sf| k.skill != sf) {
                continue;
            }
            if !age_filter.is_empty() && !age_filter.contains(&k.age) {
                continue;
            }
            let w_bp = archetype_weights_bp
                .get(k.archetype as usize)
                .copied()
                .unwrap_or(1_000)
                .max(1);
            let w = i128::from(count) * i128::from(w_bp);
            avail_total += count;
            weight_sum += w;
            eligible.push((k, count, w));
        }

        let target = requested_heads.min(avail_total);
        if target <= 0 || weight_sum <= 0 {
            return 0;
        }

        // Largest-remainder capped by each bucket's exact available count
        let mut takes: Vec<(CohortKey, i64, i128)> = Vec::with_capacity(eligible.len());
        let mut taken_sum = 0i64;
        for (k, cap, w) in &eligible {
            let num = *w * i128::from(target);
            let q = ((num / weight_sum) as i64).min(*cap);
            let rem = if q < *cap { num % weight_sum } else { 0 };
            taken_sum += q;
            takes.push((*k, q, rem));
        }

        let mut leftover = target - taken_sum;
        if leftover > 0 {
            let mut order: Vec<usize> = (0..takes.len()).collect();
            order.sort_by(|&a, &b| {
                takes[b]
                    .2
                    .cmp(&takes[a].2)
                    .then_with(|| takes[a].0.cmp(&takes[b].0))
            });
            for idx in order {
                if leftover <= 0 {
                    break;
                }
                let cap = eligible[idx].1;
                let room = cap - takes[idx].1;
                if room > 0 {
                    let add = leftover.min(room);
                    takes[idx].1 += add;
                    leftover -= add;
                }
            }
        }

        let mut moved_total = 0i64;
        for (src_key, amt, _) in takes {
            if amt <= 0 {
                continue;
            }
            if let Some(v) = self.partitions.get_mut(&src_key) {
                let real = amt.min(*v);
                *v -= real;
                if *v == 0 {
                    self.partitions.remove(&src_key);
                }
                let mut dst_key = src_key;
                dst_key.occupation = to_occ;
                *self.partitions.entry(dst_key).or_insert(0) += real;
                moved_total += real;
            }
        }
        moved_total
    }

    /// Apply bounded vocational cultural drift for `occ`, strictly capped by
    /// `age_plasticity × max_cumulative_vocational_shift_bp` (never compounding unboundedly!).
    pub fn apply_bounded_vocational_shift(
        &mut self,
        occ: OccupationKind,
        target_delta_bp: [i32; 3],
        young_plasticity_bp: i64,
        max_cum_shift_bp: i64,
        monthly_step_cap_bp: i64,
    ) {
        let cap = div_trunc_zero(
            i128::from(young_plasticity_bp.clamp(0, 10_000)) * i128::from(max_cum_shift_bp.max(0)),
            BP_SCALE,
        )
        .clamp(0, max_cum_shift_bp as i128) as i64;
        let entry = self.occ_cumulative_shift_bp.entry(occ).or_insert([0; 3]);
        for ax in 0..3 {
            let cur = i64::from(entry[ax]);
            let step = i64::from(target_delta_bp[ax]).clamp(-monthly_step_cap_bp, monthly_step_cap_bp);
            let next = (cur + step).clamp(-cap, cap);
            entry[ax] = next as i16;
        }
    }
}

/// Cached baked cohort layout parameters from `BakedLutBank` (fallback to Layer-1 JSON).
#[derive(Debug, Clone)]
pub struct BakedCohortParams {
    pub active_k: u8,
    pub band_years: [u8; 4],
    pub initial_share_bp: [i64; AGE_BAND_COUNT],
    pub death_weight_bp: [i64; AGE_BAND_COUNT],
    pub plasticity_bp: [i64; AGE_BAND_COUNT],
    pub max_cum_vocational_shift_bp: i64,
    pub monthly_training_step_cap_bp: i64,
    pub corners_bp: Vec<[i64; 3]>,
}

thread_local! {
    static BAKED_COHORT_CACHE: RefCell<(String, u64, Option<BakedCohortParams>)> =
        const { RefCell::new((String::new(), 0, None)) };
}

impl BakedCohortParams {
    pub fn from_world(world: &WorldV2) -> Self {
        let bh = &world.data().bundle_hash;
        let ep = world.script_epoch;
        if let Some(hit) = BAKED_COHORT_CACHE.with(|c| {
            let b = c.borrow();
            if b.0 == *bh && b.1 == ep {
                b.2.clone()
            } else {
                None
            }
        }) {
            return hit;
        }
        let read_arr_i64 = |k: &str, ptr: &str, fb: &[i64]| -> Vec<i64> {
            world
                .try_luts()
                .and_then(|l| l.rule_at(&format!("/society_cohorts/{k}")))
                .or_else(|| world.data().section(ptr))
                .and_then(serde_json::Value::as_array)
                .map(|a| a.iter().filter_map(serde_json::Value::as_i64).collect())
                .filter(|v: &Vec<i64>| v.len() == fb.len())
                .unwrap_or_else(|| fb.to_vec())
        };
        let active_k = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_cohorts/active_k"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_else(|| {
                world.data().u16_at("/society/behavioral_truth_and_cohorts/archetypes/active_k", 8) as u64
            })
            .clamp(4, 16) as u8;
        let by = read_arr_i64(
            "band_years",
            "/society/behavioral_truth_and_cohorts/age_bands/band_years",
            &[12, 8, 15, 20, 0],
        );
        let init_s = read_arr_i64(
            "initial_share_bp",
            "/society/behavioral_truth_and_cohorts/age_bands/initial_share_bp",
            &[1_800, 1_400, 2_600, 2_600, 1_600],
        );
        let dw = read_arr_i64(
            "death_weight_bp",
            "/society/behavioral_truth_and_cohorts/age_bands/death_weight_bp",
            &[400, 300, 900, 2_200, 6_200],
        );
        let pl = read_arr_i64(
            "plasticity_bp",
            "/society/behavioral_truth_and_cohorts/age_bands/plasticity_bp",
            &[9_000, 6_500, 3_000, 1_200, 300],
        );
        let max_shift = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_cohorts/max_cumulative_vocational_shift_bp"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world.data().i64_at(
                    "/society/behavioral_truth_and_cohorts/age_bands/max_cumulative_vocational_shift_bp",
                    1_500,
                )
            });
        let step_cap = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_cohorts/monthly_training_step_cap_bp"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world.data().i64_at(
                    "/society/behavioral_truth_and_cohorts/age_bands/monthly_training_step_cap_bp",
                    120,
                )
            });

        let corners_key = match active_k {
            4 => "k4_corners_bp",
            16 => "k16_corners_bp",
            _ => "k8_corners_bp",
        };
        let corners_bp = world
            .try_luts()
            .and_then(|l| l.rule_at(&format!("/society_cohorts/{corners_key}")))
            .or_else(|| {
                world
                    .data()
                    .section(&format!("/society/behavioral_truth_and_cohorts/archetypes/{corners_key}"))
            })
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|row| {
                        let a = row.as_array()?;
                        Some([
                            a.first()?.as_i64()?,
                            a.get(1)?.as_i64()?,
                            a.get(2)?.as_i64()?,
                        ])
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                vec![
                    [2000, 2000, 2000],
                    [2000, 2000, 8000],
                    [2000, 8000, 2000],
                    [2000, 8000, 8000],
                    [8000, 2000, 2000],
                    [8000, 2000, 8000],
                    [8000, 8000, 2000],
                    [8000, 8000, 8000],
                ]
            });

        let built = Self {
            active_k: corners_bp.len() as u8,
            band_years: [by[0] as u8, by[1] as u8, by[2] as u8, by[3] as u8],
            initial_share_bp: [init_s[0], init_s[1], init_s[2], init_s[3], init_s[4]],
            death_weight_bp: [dw[0], dw[1], dw[2], dw[3], dw[4]],
            plasticity_bp: [pl[0], pl[1], pl[2], pl[3], pl[4]],
            max_cum_vocational_shift_bp: max_shift,
            monthly_training_step_cap_bp: step_cap,
            corners_bp,
        };
        BAKED_COHORT_CACHE.with(|c| {
            *c.borrow_mut() = (bh.clone(), ep, Some(built.clone()));
        });
        built
    }
}

/// Seed a planet's `PlanetCohortLedger` from its authoritative `StratumVector` with exact conservation.
pub fn seed_planet_cohort_ledger(
    strata: StratumVector,
    params: &BakedCohortParams,
    archetype_weights: &[i64],
) -> PlanetCohortLedger {
    let k_cnt = params.active_k.max(1) as usize;
    let mut ledger = PlanetCohortLedger {
        initialized: true,
        archetype_k: k_cnt as u8,
        ..Default::default()
    };
    let mut band_totals = [0i64; AGE_BAND_COUNT];

    for skill in CivilStratum::ALL {
        let s_tot = strata.get(skill).max(0);
        if s_tot == 0 {
            continue;
        }
        // Children are predominantly Unskilled; skilled/researcher adults distribute across Youth..Elder
        let age_w: [i64; AGE_BAND_COUNT] = match skill {
            CivilStratum::Unskilled => params.initial_share_bp,
            CivilStratum::Literate => [400, 1_800, 3_200, 3_000, 1_600],
            CivilStratum::Skilled => [0, 800, 3_800, 3_800, 1_600],
            CivilStratum::Researcher => [0, 400, 4_000, 3_800, 1_800],
        };
        let occ = match skill {
            CivilStratum::Researcher => OccupationKind::AcademyResearch,
            _ => OccupationKind::GeneralCivilian,
        };
        let age_alloc = alloc_fixed_5(s_tot, age_w);
        for b in 0..AGE_BAND_COUNT {
            let b_cnt = age_alloc[b];
            if b_cnt <= 0 {
                continue;
            }
            band_totals[b] += b_cnt;
            let arch_alloc = alloc_slice(b_cnt, archetype_weights, k_cnt);
            for (arch_idx, &cnt) in arch_alloc.iter().enumerate() {
                if cnt > 0 {
                    let key = CohortKey {
                        occupation: occ,
                        skill,
                        age: AgeBand::from_idx(b),
                        archetype: arch_idx as u8,
                    };
                    *ledger.partitions.entry(key).or_insert(0) += cnt;
                }
            }
        }
    }

    ledger.age_ring.seed_from_band_totals(band_totals, params.band_years);
    ledger
}

/// Exact reconciliation ensuring `Σ(occ, age, arch) partitions[skill] == strata[skill]` AND `age_ring.total() == strata.total()`.
/// New net growth enters `Child` (for Unskilled) or `YoungAdult` (for higher skills); net shrinkage deducts
/// weighted by mortality/band size without ever producing negative buckets.
pub fn reconcile_planet_cohort_with_strata(
    ledger: &mut PlanetCohortLedger,
    strata: StratumVector,
    params: &BakedCohortParams,
) {
    let k_cnt = ledger.archetype_k.max(params.active_k).max(1) as usize;
    if !ledger.initialized {
        let uniform = vec![1_000i64; k_cnt];
        *ledger = seed_planet_cohort_ledger(strata, params, &uniform);
        return;
    }

    // Fast single-pass check: avoid redundant BTreeMap traversals when skills & age rings already match!
    let (mut cur_skills, cur_ages) = ledger.summarize_totals();
    let targets = [strata.unskilled.max(0), strata.literate.max(0), strata.skilled.max(0), strata.researcher.max(0)];
    if cur_skills == targets {
        let mut ring_ok = true;
        for b in AgeBand::ALL {
            if cur_ages[b.idx()] != ledger.age_ring.band_total(b) {
                ring_ok = false;
                break;
            }
        }
        if ring_ok {
            return;
        }
    }

    for (s_idx, skill) in CivilStratum::ALL.into_iter().enumerate() {
        let target = targets[s_idx];
        let current = cur_skills[s_idx];
        let delta = target - current;
        if delta == 0 {
            continue;
        }
        cur_skills[s_idx] = target;
        if delta > 0 {
            // Births/additions in Unskilled enter `Child` (respecting 12-year ring buffer!);
            // promotions/inflows in skilled strata enter `YoungAdult`!
            let add_age = if skill == CivilStratum::Unskilled {
                AgeBand::Child
            } else {
                AgeBand::YoungAdult
            };
            let add_occ = if skill == CivilStratum::Researcher {
                OccupationKind::AcademyResearch
            } else {
                OccupationKind::GeneralCivilian
            };
            // Inherit parent adult archetype weights for births/new entrants!
            let mut weights = vec![1i64; k_cnt];
            for (k, &v) in &ledger.partitions {
                if matches!(k.age, AgeBand::YoungAdult | AgeBand::MidAdult) && (k.archetype as usize) < k_cnt {
                    weights[k.archetype as usize] += v;
                }
            }
            let arch_add = alloc_slice(delta, &weights, k_cnt);
            for (a, &cnt) in arch_add.iter().enumerate() {
                if cnt > 0 {
                    let key = CohortKey {
                        occupation: add_occ,
                        skill,
                        age: add_age,
                        archetype: a as u8,
                    };
                    *ledger.partitions.entry(key).or_insert(0) += cnt;
                }
            }
            if add_age == AgeBand::Child {
                ledger.age_ring.add_births(delta);
            } else {
                ledger.age_ring.adjust_band_total(add_age, delta);
            }
        } else if delta < 0 {
            // Deduct weighted by age mortality weights (largest buckets absorb any remainder)
            let mut need = -delta;
            let mut keys: Vec<(CohortKey, i64, i128)> = ledger
                .partitions
                .iter()
                .filter(|(k, &v)| k.skill == skill && v > 0)
                .map(|(&k, &v)| {
                    let w = i128::from(v) * i128::from(params.death_weight_bp[k.age.idx()].max(1));
                    (k, v, w)
                })
                .collect();
            let sum_w: i128 = keys.iter().map(|x| x.2).sum();
            let mut band_deduct = [0i64; AGE_BAND_COUNT];
            if sum_w > 0 {
                let mut taken = 0i64;
                let mut per_key: Vec<(CohortKey, i64, i64)> = Vec::with_capacity(keys.len());
                for (k, cap, w) in &keys {
                    let q = ((w * i128::from(need)) / sum_w).min(i128::from(*cap)) as i64;
                    taken += q;
                    per_key.push((*k, q, *cap));
                }
                let mut rem = need - taken;
                // Deterministic remainder pass from largest remaining capacity
                per_key.sort_by(|a, b| (b.2 - b.1).cmp(&(a.2 - a.1)).then_with(|| a.0.cmp(&b.0)));
                for row in &mut per_key {
                    if rem <= 0 {
                        break;
                    }
                    let room = row.2 - row.1;
                    if room > 0 {
                        let d = rem.min(room);
                        row.1 += d;
                        rem -= d;
                    }
                }
                for (k, d, _) in per_key {
                    if d <= 0 {
                        continue;
                    }
                    if let Some(v) = ledger.partitions.get_mut(&k) {
                        let real = d.min(*v);
                        *v -= real;
                        if *v == 0 {
                            ledger.partitions.remove(&k);
                        }
                        band_deduct[k.age.idx()] += real;
                        need -= real;
                    }
                }
            }
            // Fallback drain if any remainder survived
            if need > 0 {
                keys.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                for (k, _, _) in keys {
                    if need <= 0 {
                        break;
                    }
                    if let Some(v) = ledger.partitions.get_mut(&k) {
                        let real = need.min(*v);
                        *v -= real;
                        if *v == 0 {
                            ledger.partitions.remove(&k);
                        }
                        band_deduct[k.age.idx()] += real;
                        need -= real;
                    }
                }
            }
            for b in 0..AGE_BAND_COUNT {
                if band_deduct[b] > 0 {
                    ledger.age_ring.adjust_band_total(AgeBand::from_idx(b), -band_deduct[b]);
                }
            }
        }
    }

    // Keep age_ring band totals exact-synced with partition band sums (single pass!)
    let (_, final_ages) = ledger.summarize_totals();
    for b in AgeBand::ALL {
        let part_sum = final_ages[b.idx()];
        let ring_sum = ledger.age_ring.band_total(b);
        if part_sum != ring_sum {
            ledger.age_ring.adjust_band_total(b, part_sum - ring_sum);
        }
    }
}

/// Step one month of exact annual age-ring aging on a single planet (zero early band leakage!).
pub fn step_planet_cohort_month(ledger: &mut PlanetCohortLedger) {
    if !ledger.initialized {
        return;
    }
    let grads = ledger.age_ring.step_month();
    // Only on each 12th month do full-year cohorts graduate `b -> b + 1`!
    for b in (0..4).rev() {
        let g = grads[b];
        if g <= 0 {
            continue;
        }
        let from_band = AgeBand::from_idx(b);
        let to_band = AgeBand::from_idx(b + 1);
        let buckets: Vec<(CohortKey, i64)> = ledger
            .partitions
            .iter()
            .filter(|(k, &v)| k.age == from_band && v > 0)
            .map(|(&k, &v)| (k, v))
            .collect();
        let avail: i64 = buckets.iter().map(|(_, v)| *v).sum();
        let move_tot = g.min(avail);
        if move_tot <= 0 || avail <= 0 {
            continue;
        }
        let mut moves: Vec<(CohortKey, i64, i128, i64)> = Vec::with_capacity(buckets.len());
        let mut sum_q = 0i64;
        for (k, v) in buckets {
            let num = i128::from(v) * i128::from(move_tot);
            let q = (num / i128::from(avail)) as i64;
            let r = num % i128::from(avail);
            sum_q += q;
            moves.push((k, q, r, v));
        }
        let mut rem = move_tot - sum_q;
        moves.sort_by(|a, b_el| b_el.2.cmp(&a.2).then_with(|| a.0.cmp(&b_el.0)));
        for row in &mut moves {
            if rem <= 0 {
                break;
            }
            if row.1 < row.3 {
                row.1 += 1;
                rem -= 1;
            }
        }
        for (src_key, amt, _, _) in moves {
            if amt <= 0 {
                continue;
            }
            if let Some(v) = ledger.partitions.get_mut(&src_key) {
                let real = amt.min(*v);
                *v -= real;
                if *v == 0 {
                    ledger.partitions.remove(&src_key);
                }
                let mut dst_key = src_key;
                dst_key.age = to_band;
                *ledger.partitions.entry(dst_key).or_insert(0) += real;
            }
        }
    }
}

/// Ensure all operational planets have initialized, reconciled `PlanetCohortLedger`s.
pub fn ensure_cohorts_initialized_and_reconciled(world: &mut WorldV2) {
    let mut cached_params: Option<BakedCohortParams> = None;
    let op_planets: Vec<(PlanetId, StratumVector)> = world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.stage == ColonizationStage::Operational
                && pl
                    .owner_polity
                    .as_deref()
                    .is_some_and(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        })
        .map(|pl| {
            let sv = world
                .society
                .strata
                .planet_civilians
                .get(&pl.id)
                .copied()
                .unwrap_or_default();
            (pl.id.clone(), sv)
        })
        .collect();

    for (pid, sv) in op_planets {
        if let Some(existing) = world.society.planet_cohorts.get(&pid) {
            if existing.initialized {
                let (sk, ag) = existing.summarize_totals();
                if sk == [sv.unskilled.max(0), sv.literate.max(0), sv.skilled.max(0), sv.researcher.max(0)]
                    && AgeBand::ALL.iter().all(|&b| ag[b.idx()] == existing.age_ring.band_total(b))
                {
                    continue;
                }
            }
        }
        let params = cached_params.get_or_insert_with(|| BakedCohortParams::from_world(world));
        let entry = world.society.planet_cohorts.entry(pid).or_default();
        reconcile_planet_cohort_with_strata(entry, sv, params);
    }
}

/// Monthly pure-integer Rust cohort aging & exact strata reconciliation across all operational planets.
/// Parallelized over strictly disjoint per-planet shards via unified `daily_pool::daily_par_for_each_mut`
/// (zero Lua overhead, zero `swtch_pri`, `1T == NT` bit-exact, exact `StrataLedger` conservation!).
pub fn step_all_cohorts_month(world: &mut WorldV2) {
    let params = BakedCohortParams::from_world(world);
    let op_planets: Vec<(PlanetId, StratumVector)> = world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            pl.stage == ColonizationStage::Operational
                && pl
                    .owner_polity
                    .as_deref()
                    .is_some_and(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        })
        .map(|pl| {
            let sv = world
                .society
                .strata
                .planet_civilians
                .get(&pl.id)
                .copied()
                .unwrap_or_default();
            (pl.id.clone(), sv)
        })
        .collect();

    if op_planets.is_empty() {
        return;
    }
    let mut sv_by_pl: BTreeMap<PlanetId, StratumVector> = BTreeMap::new();
    for (pid, sv) in op_planets {
        world.society.planet_cohorts.entry(pid.clone()).or_default();
        sv_by_pl.insert(pid, sv);
    }

    let mut work: Vec<(&mut PlanetCohortLedger, StratumVector)> = world
        .society
        .planet_cohorts
        .iter_mut()
        .filter_map(|(pid, ledger)| sv_by_pl.get(pid).copied().map(|sv| (ledger, sv)))
        .collect();

    crate::v2::daily_pool::daily_par_for_each_mut(&mut work, |(entry, sv)| {
        if entry.initialized {
            step_planet_cohort_month(entry);
        }
        reconcile_planet_cohort_with_strata(entry, *sv, &params);
    });
}

/// Audit exact marginal conservation across every operational planet (used in tests & invariants).
pub fn verify_all_cohort_invariants(world: &WorldV2) -> Result<(), String> {
    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(owner) = pl.owner_polity.as_deref() else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(owner) {
            continue;
        }
        let Some(ledger) = world.society.planet_cohorts.get(&pl.id) else {
            return Err(format!("missing PlanetCohortLedger for operational planet {}", pl.id));
        };
        let sv = world
            .society
            .strata
            .planet_civilians
            .get(&pl.id)
            .copied()
            .unwrap_or_default();
        for skill in CivilStratum::ALL {
            let got = ledger.skill_total(skill);
            let want = sv.get(skill);
            if got != want {
                return Err(format!(
                    "planet {} skill {:?} drift: cohort={} vs strata={}",
                    pl.id, skill, got, want
                ));
            }
        }
        if ledger.age_ring.total() != sv.total() {
            return Err(format!(
                "planet {} age_ring total {} != strata total {}",
                pl.id,
                ledger.age_ring.total(),
                sv.total()
            ));
        }
    }
    Ok(())
}

fn alloc_fixed_5(total: i64, weights: [i64; AGE_BAND_COUNT]) -> [i64; AGE_BAND_COUNT] {
    let mut out = [0i64; AGE_BAND_COUNT];
    let sum_w: i128 = weights.iter().map(|&w| i128::from(w.max(0))).sum();
    if total <= 0 || sum_w <= 0 {
        return out;
    }
    let mut rems = [0i128; AGE_BAND_COUNT];
    let mut sum_q = 0i64;
    for i in 0..AGE_BAND_COUNT {
        let num = i128::from(weights[i].max(0)) * i128::from(total);
        out[i] = (num / sum_w) as i64;
        rems[i] = num % sum_w;
        sum_q += out[i];
    }
    let mut left = (total - sum_q).max(0) as usize;
    let mut order = [0usize, 1, 2, 3, 4];
    order.sort_by(|&a, &b| rems[b].cmp(&rems[a]).then_with(|| a.cmp(&b)));
    for &idx in order.iter().take(left) {
        out[idx] += 1;
        left = left.saturating_sub(1);
    }
    out
}

fn alloc_slice(total: i64, weights: &[i64], k: usize) -> Vec<i64> {
    let mut out = vec![0i64; k];
    if total <= 0 || k == 0 {
        return out;
    }
    let mut sum_w: i128 = 0;
    for i in 0..k {
        sum_w += i128::from(weights.get(i).copied().unwrap_or(1).max(0));
    }
    if sum_w <= 0 {
        out[0] = total;
        return out;
    }
    let mut rems = vec![0i128; k];
    let mut sum_q = 0i64;
    for i in 0..k {
        let w = i128::from(weights.get(i).copied().unwrap_or(1).max(0));
        let num = w * i128::from(total);
        out[i] = (num / sum_w) as i64;
        rems[i] = num % sum_w;
        sum_q += out[i];
    }
    let left = (total - sum_q).max(0) as usize;
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&a, &b| rems[b].cmp(&rems[a]).then_with(|| a.cmp(&b)));
    for &idx in order.iter().take(left) {
        out[idx] += 1;
    }
    out
}
