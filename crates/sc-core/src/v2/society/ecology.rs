//! Living 4-Layer High-Capacity Ideology Ecosystem & Pure-Integer Diffusion Dynamics.
//!
//! Hard Mathematical Invariants (`06_final_design.md §3.3`):
//! - Single-division `i128` truncating-toward-zero operator (`trunc_div_i128`) + cross-month signed
//!   remainders (`rem_x`, `rem_r`), eliminating BOTH deep-L1 integer-truncation freeze (`p = 0`)
//!   AND Lua `//` (floor) vs Rust `/` (trunc) cross-language divergence!
//! - Mutually-exclusive group capacity conservation (`sum(x') <= 10_000 bp`): exits settle FIRST,
//!   then all inflows share `free_cap = 10_000 - sum(x_after_exit)` via largest-remainder tie-break.
//! - Dormant pruning ONLY when `x==0 && spark==0 && rem_x==0 && budget==0` for `>= dormant_prune_months`.
//! - Parallel read-gather via `daily_pool::daily_par_map` -> strictly sorted `BTreeMap` commit (`1T == NT`).

use std::collections::BTreeMap;

use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::daily_pool;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::state::{
    AdoptionEntry, PolicyScope, PracticeVersion, SocialLayer, SteerOrder, SteerPosture,
};
use crate::v2::types::{ColonizationStage, PlanetGovernance, WorldV2};

pub const BP_SCALE: i128 = 10_000;
pub const BP_SCALE_U16: u16 = 10_000;

/// Single authoritative truncating-toward-zero checked `i128` integer division returning `(quot, rem)`
/// where `num == quot * den + rem` and `rem` has the same sign as `num` (`|rem| < |den|`).
#[inline]
pub fn trunc_div_rem_i128(num: i128, den: i128) -> (i128, i128) {
    debug_assert!(den > 0, "divisor must be positive");
    let q = num / den;
    let r = num % den;
    (q, r)
}

/// Pure-integer single-division evolution step for ONE independent practice adoption entry.
/// Guarantees zero inner-stage truncation freeze even for `s = 1, tau = 240`.
pub fn step_adoption_single_i128(
    entry: &mut AdoptionEntry,
    s_bp: u16,
    d_bp: u16,
    u_bp: u16,
    f_bp: u16,
    r_star_bp: u16,
    q_bp: u16,
    tau_months: u32,
    tau_r_months: u32,
) -> (i32, i32) {
    let tau = i128::from(tau_months.max(1));
    let tau_r = i128::from(tau_r_months.max(1));

    // 1. Update resistance r -> r* with signed remainder
    let den_r = BP_SCALE * tau_r;
    let num_r = (i128::from(r_star_bp) - i128::from(entry.r_bp)) * BP_SCALE + entry.rem_r;
    let (dr, rem_r_next) = trunc_div_rem_i128(num_r, den_r);
    let r_next = (i128::from(entry.r_bp) + dr).clamp(0, BP_SCALE) as u16;
    entry.r_bp = r_next;
    entry.rem_r = if r_next == 0 || r_next == BP_SCALE_U16 {
        0
    } else {
        rem_r_next
    };
    entry.f_bp = f_bp.min(BP_SCALE_U16);

    // 2. Single-division adoption update (ZERO intermediate truncation!)
    //    P_raw = max(s, D) * u * f * (B - r)  [scale B^4]
    //    num_x = (B - x) * P_raw - x * q * B^3 + rem_x
    //    den_x = B^4 * tau
    let drive = i128::from(s_bp.max(d_bp));
    let p_raw = drive
        * i128::from(u_bp)
        * i128::from(entry.f_bp)
        * (BP_SCALE - i128::from(entry.r_bp));
    let b3 = BP_SCALE * BP_SCALE * BP_SCALE;
    let b4 = b3 * BP_SCALE;
    let den_x = b4 * tau;

    let x_i128 = i128::from(entry.x_bp);
    let num_x = (BP_SCALE - x_i128) * p_raw - x_i128 * i128::from(q_bp) * b3 + entry.rem_x;
    let (dx, rem_x_next) = trunc_div_rem_i128(num_x, den_x);
    let x_next = (x_i128 + dx).clamp(0, BP_SCALE) as u16;
    let actual_dx = i32::from(x_next) - i32::from(entry.x_bp);
    entry.x_bp = x_next;
    entry.rem_x = if x_next == 0 && num_x <= 0 {
        0
    } else if x_next == BP_SCALE_U16 && num_x >= 0 {
        0
    } else {
        rem_x_next
    };

    (actual_dx, dr as i32)
}

/// Enforce strict `sum(x_bp) <= 10_000` across any mutually-exclusive practice group:
/// Exits settle FIRST; desired inflows compete proportionally for `free_cap = 10_000 - sum(x_mid)`
/// with deterministic largest-remainder + lexicographical `version_id` tie-break!
pub fn enforce_exclusive_group_cap(
    entries: &mut BTreeMap<String, AdoptionEntry>,
    group_members: &[String],
    prev_x: &BTreeMap<String, u16>,
) {
    if group_members.len() <= 1 {
        return;
    }
    // Step 1: Separate exits (already applied downward) from desired positive inflows.
    let mut x_mid: BTreeMap<String, u16> = BTreeMap::new();
    let mut inflows: Vec<(String, u16)> = Vec::new();
    let mut sum_mid: u32 = 0;
    let mut sum_inflow: u32 = 0;

    for vid in group_members {
        let cur = entries.get(vid).map(|e| e.x_bp).unwrap_or(0);
        let old = prev_x.get(vid).copied().unwrap_or(0);
        if cur > old {
            x_mid.insert(vid.clone(), old);
            sum_mid += u32::from(old);
            let want = cur - old;
            inflows.push((vid.clone(), want));
            sum_inflow += u32::from(want);
        } else {
            x_mid.insert(vid.clone(), cur);
            sum_mid += u32::from(cur);
        }
    }

    // If even `sum_mid > 10_000` (e.g. legacy corrupted save), scale `x_mid` down deterministically first.
    if sum_mid > u32::from(BP_SCALE_U16) {
        let mut scaled = 0u32;
        for vid in group_members {
            let m = x_mid.get(vid).copied().unwrap_or(0);
            let s = ((u64::from(m) * u64::from(BP_SCALE_U16)) / u64::from(sum_mid)) as u16;
            x_mid.insert(vid.clone(), s);
            scaled += u32::from(s);
        }
        sum_mid = scaled;
    }

    let free_cap = u32::from(BP_SCALE_U16).saturating_sub(sum_mid);
    if sum_inflow <= free_cap {
        return;
    }

    // Step 2: Allocate `free_cap` across inflows via largest-remainder + lexicographical `vid` tie-break.
    inflows.sort_by(|a, b| a.0.cmp(&b.0));
    let mut alloc: BTreeMap<String, u16> = BTreeMap::new();
    let mut rems: Vec<(String, u64)> = Vec::with_capacity(inflows.len());
    let mut used = 0u32;

    for (vid, want) in &inflows {
        let num = u64::from(*want) * u64::from(free_cap);
        let q = (num / u64::from(sum_inflow)) as u16;
        let r = num % u64::from(sum_inflow);
        alloc.insert(vid.clone(), q);
        used += u32::from(q);
        rems.push((vid.clone(), r));
    }

    let mut leftover = free_cap.saturating_sub(used);
    rems.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (vid, _) in rems {
        if leftover == 0 {
            break;
        }
        if let Some(a) = alloc.get_mut(&vid) {
            *a = a.saturating_add(1);
            leftover -= 1;
        }
    }

    for vid in group_members {
        let base = x_mid.get(vid).copied().unwrap_or(0);
        let add = alloc.get(vid).copied().unwrap_or(0);
        if let Some(entry) = entries.get_mut(vid) {
            entry.x_bp = base.saturating_add(add).min(BP_SCALE_U16);
        }
    }
}

/// Register an immutable, canonical-hash-deduplicated `PracticeVersion` on `polity_id`.
pub fn register_practice_version(
    world: &mut WorldV2,
    polity_id: &str,
    base_practice_id: &str,
    amendments: &[String],
) -> Result<PracticeVersion, CoreError> {
    let p_ptr = format!("/society/practices_and_strata/practices/{base_practice_id}");
    let Some(p_val) = world.data().section(&p_ptr) else {
        return Err(CoreError::InvalidAction(format!(
            "未知社会实践定义 base_practice_id={base_practice_id}"
        )));
    };
    let layer_str = p_val
        .get("layer")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("culture_epistemology");
    let layer = SocialLayer::parse(layer_str).unwrap_or(SocialLayer::CultureEpistemology);
    let base_label = p_val
        .get("label_zh")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(base_practice_id)
        .to_string();
    let exclusive_group = p_val
        .get("exclusive_group")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut clean_amends: Vec<String> = Vec::new();
    let mut amend_labels: Vec<String> = Vec::new();
    for a in amendments {
        let k = a.trim().to_ascii_lowercase();
        if k.is_empty() {
            continue;
        }
        let a_ptr = format!("/society/practices_and_strata/amendment_catalog/{k}");
        let Some(a_val) = world.data().section(&a_ptr) else {
            return Err(CoreError::InvalidAction(format!(
                "未知嫁接修订条款 amendment={k}"
            )));
        };
        if !clean_amends.contains(&k) {
            clean_amends.push(k);
            if let Some(lbl) = a_val.get("label_zh").and_then(serde_json::Value::as_str) {
                amend_labels.push(lbl.to_string());
            }
        }
    }
    clean_amends.sort();

    let version_id = PracticeVersion::canonical_id(base_practice_id, &clean_amends);
    let label_zh = if amend_labels.is_empty() {
        base_label
    } else {
        format!("{base_label}〔{}〕", amend_labels.join("·"))
    };

    let month = world.clock.month_index();
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    let entry = ps
        .practice_versions
        .entry(version_id.clone())
        .or_insert_with(|| PracticeVersion {
            version_id,
            base_practice_id: base_practice_id.to_string(),
            layer,
            label_zh,
            amendments: clean_amends,
            exclusive_group,
            created_month: month,
        })
        .clone();
    Ok(entry)
}

pub fn apply_set_social_steering(
    world: &mut WorldV2,
    polity_id: &str,
    version_id: &str,
    posture: SteerPosture,
    scope: PolicyScope,
    monthly_budget_cap_cr: i64,
) -> Result<String, CoreError> {
    let month = world.clock.month_index();
    // Auto-register base practice if version_id is an official base ID not yet registered
    let exists = world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| ps.practice_versions.contains_key(version_id));
    if !exists {
        let _ = register_practice_version(world, polity_id, version_id, &[])?;
    }
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;

    let name = &ps.practice_versions[version_id].label_zh;
    if posture == SteerPosture::Suspend {
        ps.steer_orders.remove(version_id);
        return Ok(format!("已撤销对「{name}」的引导"));
    }

    ps.steer_orders.insert(
        version_id.to_string(),
        SteerOrder {
            version_id: version_id.to_string(),
            posture,
            scope,
            monthly_budget_cap: Milli::from_int(monthly_budget_cap_cr.max(0)),
            enacted_month: month,
        },
    );
    Ok(format!(
        "「{name}」{} · 每月上限 {} Cr",
        match posture {
            SteerPosture::EnactDecree => "政令生效",
            SteerPosture::Suppress => "开始压制",
            SteerPosture::Catalyze => "开始推广",
            _ => "停止干预",
        },
        monthly_budget_cap_cr.max(0)
    ))
}

#[derive(Clone)]
struct VersionEvalTask {
    version_id: String,
    base_practice_id: String,
    layer: SocialLayer,
    exclusive_group: String,
    x_bp: u16,
    r_bp: u16,
    rem_x: i128,
    rem_r: i128,
    dormant_months: u8,
    steer_code: u8,
    patch_mask: u8,
    dom_mean_bp: u16,
}

#[derive(Clone)]
struct PlanetEvalTask {
    polity_id: String,
    planet_id: String,
    flags_mask: u8,
    unskilled_bp: u16,
    literate_plus_bp: u16,
    skilled_plus_bp: u16,
    pp_loss_bp: i64,
    media_share_bp: u16,
    mach_k_raw: i64,
    armaments_stock_milli: i64,
    food_stock_milli: i64,
    superconductors_stock_milli: i64,
    last_monthly_casualties: i64,
    versions: Vec<VersionEvalTask>,
}

struct PlanetEvalResult {
    polity_id: String,
    planet_id: String,
    updated: BTreeMap<String, AdoptionEntry>,
}

/// Parallel read-gather -> sorted main-thread commit monthly evolution across all operational planets
/// (`daily_pool::daily_par_map`, `1T == NT` bit-exact!).
pub fn step_monthly_ecology_par(world: &mut WorldV2) -> Result<(), CoreError> {
    let mach_k_by_pl = crate::v2::society::strata::sum_machinery_k_by_planet_owned(world);
    step_monthly_ecology_par_with_mach(world, &mach_k_by_pl)
}

pub fn step_monthly_ecology_par_with_mach(
    world: &mut WorldV2,
    mach_k_by_pl: &BTreeMap<String, i64>,
) -> Result<(), CoreError> {
    let data = world.data_arc();
    let tau_l1 = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/tau_l1_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(240) as u32;
    let tau_l2 = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/tau_l2_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(60) as u32;
    let tau_l3 = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/tau_l3_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(18) as u32;
    let tau_l4 = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/tau_l4_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(3) as u32;
    let tau_r = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/resistance_tau_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(12) as u32;
    let prune_months = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/dormant_prune_months"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(6) as u8;

    // Precompute per-polity mean adoption by version_id for fast normalized diffusion D_i.
    let mut polity_mean_x: BTreeMap<String, BTreeMap<String, u16>> = BTreeMap::new();
    for (pid, ps) in &world.society.polities {
        let mut sums: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for adopts in ps.planet_adoptions.values() {
            for (vid, entry) in adopts {
                let s = sums.entry(vid.clone()).or_insert((0, 0));
                s.0 += u64::from(entry.x_bp);
                s.1 += 1;
            }
        }
        let means: BTreeMap<String, u16> = sums
            .into_iter()
            .map(|(vid, (acc, cnt))| (vid, (acc / cnt.max(1)).min(10_000) as u16))
            .collect();
        polity_mean_x.insert(pid.clone(), means);
    }

    // Build read-only evaluation tasks sorted strictly by `(PolityId, PlanetId)`.
    let default_media_share = world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/default_planet_media_share_bp"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(2_000) as u16;
    let mut planets_by_polity: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational {
            if let Some(owner) = pl.owner_polity.as_deref() {
                if !crate::v2::wild_factions::is_non_civilized_polity(owner) {
                    planets_by_polity.entry(owner).or_default().push(pl.id.clone());
                }
            }
        }
    }

    let mut tasks: Vec<PlanetEvalTask> = Vec::new();
    for (pid, ps) in &world.society.polities {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        let Some(pol) = world.polities.get(pid) else {
            continue;
        };
        let Some(mut planet_ids) = planets_by_polity.remove(pid.as_str()) else {
            continue;
        };
        let quarantine = ps
            .active_compact
            .as_ref()
            .is_some_and(|c| c.active && c.customs_ideology_quarantine);
        let at_war = pol
            .diplomacy
            .values()
            .any(|d| matches!(d, crate::v2::types::DiplomaticState::War { .. }))
            || world.governance.void_swarm.stage
                == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
        let is_constitutional_or_republic =
            crate::v2::rebellion_regime::polity_regime(world, pid)
                == crate::v2::rebellion_regime::RegimeKind::ParliamentaryRepublic
                || !ps.charter.chambers.is_empty();

        planet_ids.sort();

        for pl_id in planet_ids {
            let is_capital = pl_id == pol.capital_planet_id;
            let is_fief = matches!(
                world.governance.planets.get(&pl_id).map(|g| &g.governance),
                Some(PlanetGovernance::FeudalFief { .. })
            );
            let in_compact = ps
                .active_compact
                .as_ref()
                .is_some_and(|c| c.active && c.signatory_planets.contains(&pl_id));

            let sv = world
                .society
                .strata
                .planet_civilians
                .get(&pl_id)
                .copied()
                .unwrap_or_default();
            let pp_loss_bp = world
                .ledger
                .mobilization
                .get(pid)
                .and_then(|b| b.policy.planets.get(&pl_id))
                .map(|pr| pr.purchasing_power_loss_bp)
                .unwrap_or(0);
            let last_monthly_casualties = world
                .ledger
                .mobilization
                .get(pid)
                .and_then(|b| b.policy.planets.get(&pl_id))
                .map(|pr| pr.last_monthly_casualties)
                .unwrap_or(0);

            let media_share_bp = ps
                .planet_media_share_bp
                .get(&pl_id)
                .copied()
                .unwrap_or(default_media_share);
            let mach_k_raw: i64 = mach_k_by_pl.get(pl_id.as_str()).copied().unwrap_or(0);
            let armaments_stock_milli =
                crate::v2::society::strata::planet_real_resource_stock_milli(
                    world,
                    pid,
                    &pl_id,
                    "armaments",
                );
            let food_stock_milli = crate::v2::society::strata::planet_real_resource_stock_milli(
                world, pid, &pl_id, "food",
            );
            let superconductors_stock_milli =
                crate::v2::society::strata::planet_real_resource_stock_milli(
                    world,
                    pid,
                    &pl_id,
                    "superconductors",
                );

            let cur_adopts = ps.planet_adoptions.get(&pl_id);
            let mut versions_vec = Vec::with_capacity(ps.practice_versions.len());
            for (vid, ver) in &ps.practice_versions {
                let (x_bp, r_bp, rem_x, rem_r, dormant_months) = cur_adopts
                    .and_then(|m| m.get(vid))
                    .map(|e| (e.x_bp, e.r_bp, e.rem_x, e.rem_r, e.dormant_months))
                    .unwrap_or((0, 0, 0, 0, 0));
                let steer_code: u8 = ps
                    .steer_orders
                    .get(vid)
                    .filter(|o| o.scope.applies_to_planet(&pl_id, &pol.capital_planet_id, is_fief))
                    .map(|o| match o.posture {
                        SteerPosture::Neutral => 0,
                        SteerPosture::Catalyze => 1,
                        SteerPosture::EnactDecree => 2,
                        SteerPosture::Suppress => 3,
                        SteerPosture::Suspend => 4,
                    })
                    .unwrap_or(0);
                let mut patch_mask: u8 = 0;
                for a in &ver.amendments {
                    match a.as_str() {
                        "employer_night_shift_stipend" => patch_mask |= 1,
                        "capital_core_exclusive" => patch_mask |= 2,
                        "noble_estate_exemption" => patch_mask |= 4,
                        "crown_technical_curriculum" => patch_mask |= 8,
                        "orthodox_syncretic_gloss" => patch_mask |= 16,
                        _ => {}
                    }
                }
                let dom_mean_bp = polity_mean_x
                    .get(pid)
                    .and_then(|m| m.get(vid))
                    .copied()
                    .unwrap_or(0);
                versions_vec.push(VersionEvalTask {
                    version_id: ver.version_id.clone(),
                    base_practice_id: ver.base_practice_id.clone(),
                    layer: ver.layer,
                    exclusive_group: ver.exclusive_group.clone(),
                    x_bp,
                    r_bp,
                    rem_x,
                    rem_r,
                    dormant_months,
                    steer_code,
                    patch_mask,
                    dom_mean_bp,
                });
            }

            let mut flags_mask: u8 = 0;
            if is_capital { flags_mask |= 1; }
            if is_fief { flags_mask |= 2; }
            if is_constitutional_or_republic { flags_mask |= 4; }
            if in_compact { flags_mask |= 8; }
            if quarantine { flags_mask |= 16; }
            if at_war { flags_mask |= 32; }
            if ps.wings.living_deity_proclaimed { flags_mask |= 64; }

            tasks.push(PlanetEvalTask {
                polity_id: pid.clone(),
                planet_id: pl_id,
                flags_mask,
                unskilled_bp: sv.unskilled_bp(),
                literate_plus_bp: sv.literate_plus_bp(),
                skilled_plus_bp: sv.skilled_plus_bp(),
                pp_loss_bp,
                media_share_bp,
                mach_k_raw,
                armaments_stock_milli,
                food_stock_milli,
                superconductors_stock_milli,
                last_monthly_casualties,
                versions: versions_vec,
            });
        }
    }

    if tasks.is_empty() {
        return Ok(());
    }

    struct EcologyChunkTask {
        planets: Vec<PlanetEvalTask>,
        total_versions: usize,
    }

    // LPT-balance operational planets across 5 chunks weighted by `versions.len()` (eliminates
    // straggler thread imbalance while preserving 100% bit-exact 1T == NT parity!).
    const ECOLOGY_TARGET_CHUNKS: usize = 5;
    tasks.sort_by(|a, b| {
        b.versions
            .len()
            .cmp(&a.versions.len())
            .then_with(|| a.polity_id.cmp(&b.polity_id))
            .then_with(|| a.planet_id.cmp(&b.planet_id))
    });
    let num_chunks = tasks.len().min(ECOLOGY_TARGET_CHUNKS);
    let mut chunk_tasks: Vec<EcologyChunkTask> = (0..num_chunks)
        .map(|_| EcologyChunkTask {
            planets: Vec::with_capacity((tasks.len() / num_chunks) + 2),
            total_versions: 0,
        })
        .collect();
    for t in tasks {
        let mut best_idx = 0usize;
        let mut best_load = usize::MAX;
        for (ci, c) in chunk_tasks.iter().enumerate() {
            if c.total_versions < best_load {
                best_load = c.total_versions;
                best_idx = ci;
            }
        }
        chunk_tasks[best_idx].total_versions += t.versions.len();
        chunk_tasks[best_idx].planets.push(t);
    }

    let results: Vec<Result<Vec<PlanetEvalResult>, CoreError>> =
        daily_pool::daily_par_map(&chunk_tasks, |ptask| {
            let planets_payload: Vec<serde_json::Value> = ptask
                .planets
                .iter()
                .map(|task| {
                    let mut vflat: Vec<serde_json::Value> = Vec::with_capacity(task.versions.len() * 5);
                    for v in &task.versions {
                        vflat.push(serde_json::Value::String(v.base_practice_id.clone()));
                        vflat.push(serde_json::Value::from(v.x_bp));
                        vflat.push(serde_json::Value::from(v.dom_mean_bp));
                        vflat.push(serde_json::Value::from(v.steer_code));
                        vflat.push(serde_json::Value::from(v.patch_mask));
                    }
                    serde_json::Value::Array(vec![
                        serde_json::Value::from(task.flags_mask),
                        serde_json::Value::from(task.unskilled_bp),
                        serde_json::Value::from(task.literate_plus_bp),
                        serde_json::Value::from(task.skilled_plus_bp),
                        serde_json::Value::from(task.pp_loss_bp),
                        serde_json::Value::from(task.media_share_bp),
                        serde_json::Value::from(task.mach_k_raw),
                        serde_json::Value::from(task.armaments_stock_milli),
                        serde_json::Value::from(task.food_stock_milli),
                        serde_json::Value::from(task.superconductors_stock_milli),
                        serde_json::Value::from(task.last_monthly_casualties),
                        serde_json::Value::Array(vflat),
                    ])
                })
                .collect();

            // Single compact-array batched Lua call per chunk: zero per-version JSON maps or Lua tables!
            let polity_out = eval_data_lua_policy(
                &data,
                "society/ecology.lua",
                "evaluate_polity_ecology",
                &json!({ "compact": true, "planets": planets_payload }),
            )?;
            let pl_outs = polity_out["planets"].as_array();

            let mut out_vec = Vec::with_capacity(ptask.planets.len());
            for (p_idx, task) in ptask.planets.iter().enumerate() {
                let mut updated: BTreeMap<String, AdoptionEntry> = BTreeMap::new();
                let mut prev_x: BTreeMap<String, u16> = BTreeMap::new();
                let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();

                let flat_arr = pl_outs
                    .and_then(|arr| arr.get(p_idx))
                    .and_then(serde_json::Value::as_array);
                for (idx, v) in task.versions.iter().enumerate() {
                    let base = idx * 7;
                    let s_bp = flat_arr.and_then(|a| a.get(base)).and_then(serde_json::Value::as_u64).unwrap_or(0).min(10_000) as u16;
                    let d_bp = flat_arr.and_then(|a| a.get(base + 1)).and_then(serde_json::Value::as_u64).unwrap_or(0).min(10_000) as u16;
                    let u_bp = flat_arr.and_then(|a| a.get(base + 2)).and_then(serde_json::Value::as_u64).unwrap_or(0).min(10_000) as u16;
                    let f_bp = flat_arr.and_then(|a| a.get(base + 3)).and_then(serde_json::Value::as_u64).unwrap_or(10_000).min(10_000) as u16;
                    let r_star_bp = flat_arr.and_then(|a| a.get(base + 4)).and_then(serde_json::Value::as_u64).unwrap_or(0).min(10_000) as u16;
                    let q_bp = flat_arr.and_then(|a| a.get(base + 5)).and_then(serde_json::Value::as_u64).unwrap_or(0).min(10_000) as u16;
                    let primary_resistor = flat_arr
                        .and_then(|a| a.get(base + 6))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("none")
                        .to_string();

                    prev_x.insert(v.version_id.clone(), v.x_bp);
                    if !v.exclusive_group.is_empty() {
                        groups
                            .entry(v.exclusive_group.clone())
                            .or_default()
                            .push(v.version_id.clone());
                    }

                    let mut entry = AdoptionEntry {
                        x_bp: v.x_bp,
                        r_bp: v.r_bp,
                        f_bp,
                        rem_x: v.rem_x,
                        rem_r: v.rem_r,
                        spark_bp: s_bp.min(1_000),
                        dormant_months: v.dormant_months,
                        primary_resistor,
                    };

                    let tau = match v.layer {
                        SocialLayer::OntologyFaith => tau_l1,
                        SocialLayer::CultureEpistemology => tau_l2,
                        SocialLayer::PoliticalIdeology => tau_l3,
                        SocialLayer::InstitutionalDecree => tau_l4,
                    };

                    let _ = step_adoption_single_i128(
                        &mut entry,
                        s_bp,
                        d_bp,
                        u_bp,
                        f_bp,
                        r_star_bp,
                        q_bp,
                        tau,
                        tau_r,
                    );

                    // Dormant pruning ONLY when completely zeroed across all terms for >= prune_months!
                    let is_dormant = entry.x_bp == 0
                        && entry.spark_bp == 0
                        && entry.rem_x == 0
                        && v.steer_code == 0;
                    if is_dormant {
                        entry.dormant_months = entry.dormant_months.saturating_add(1);
                    } else {
                        entry.dormant_months = 0;
                    }
                    if entry.dormant_months < prune_months {
                        updated.insert(v.version_id.clone(), entry);
                    }
                }

                for members in groups.values() {
                    enforce_exclusive_group_cap(&mut updated, members, &prev_x);
                }

                out_vec.push(PlanetEvalResult {
                    polity_id: task.polity_id.clone(),
                    planet_id: task.planet_id.clone(),
                    updated,
                });
            }

            Ok(out_vec)
        });

    // Deterministic sorted main-thread commit (strictly ascending `(polity_id, planet_id)`)
    let mut flat_results: Vec<PlanetEvalResult> = Vec::new();
    for res in results {
        flat_results.extend(res?);
    }
    flat_results.sort_by(|a, b| {
        a.polity_id
            .cmp(&b.polity_id)
            .then_with(|| a.planet_id.cmp(&b.planet_id))
    });
    for r in flat_results {
        if let Some(ps) = world.society.polities.get_mut(&r.polity_id) {
            ps.planet_adoptions.insert(r.planet_id, r.updated);
        }
    }

    Ok(())
}
