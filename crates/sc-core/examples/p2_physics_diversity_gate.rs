//! P2 Verification Gate: Two-Way Causal Proof + 32-Seed × 150-Year Diversity & Anti-Hegemony Suite
//! (`docs/design/lua-formula-engine-and-procedural-physics/tri-party/06_final_design.md §6 P2`).
//!
//! Usage:
//!   cargo run --release -p sc-core --example p2_physics_diversity_gate -- [seeds=32] [years=150]

use std::collections::BTreeMap;
use std::time::Instant;

use rayon::prelude::*;

use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::ai_corp_game::score_corp_comparative_advantage_frontiers;
use sc_core::v2::corp_science::{
    cosmic_domain_for_frontier, schedule_science_probe, CANONICAL_COSMIC_DOMAINS,
};
use sc_core::v2::engine::{new_world_v2, step_day_v2_with_host};
use sc_core::v2::policy_host::{
    generate_cosmic_truth_transient, NullPolicyHost, V2LuaPolicyHost,
};
use sc_core::v2::types::{GalaxySpec, MaterialFamily, V2RulesConfig, DAYS_PER_MONTH_V2};

#[derive(Debug, Clone)]
struct SeedRunSummary {
    seed_idx: usize,
    rd_spend_by_domain: [i64; 6],
    weapon_mix_by_kind: [i64; 4], // kinetic, thermal, missile, pd_ew
    tonnage_by_scale: [i64; 3],   // small, medium, capital
    hhi_rd_bp: i64,
    hhi_weapon_bp: i64,
    max_weapon_share_bp: i64,
    max_tonnage_share_bp: i64,
    mean_top_fom_bp: i64,
    total_probes: u64,
    failed_probes: u64,
    total_deliveries: u64,
    sfc_drift_mcr: i64,
}

fn normalize_shares_bp<const N: usize>(vals: &[i64; N]) -> [i64; N] {
    let sum: i64 = vals.iter().copied().filter(|&v| v > 0).sum();
    if sum <= 0 {
        let eq = 10_000 / (N as i64);
        return [eq; N];
    }
    let mut out = [0i64; N];
    for i in 0..N {
        out[i] = ((vals[i].max(0) as i128 * 10_000) / (sum as i128)) as i64;
    }
    out
}

fn hhi_bp<const N: usize>(vals: &[i64; N]) -> i64 {
    let shares = normalize_shares_bp(vals);
    let mut acc: i128 = 0;
    for s in shares {
        acc += (s as i128 * s as i128) / 10_000;
    }
    acc as i64
}

fn l1_dist_bp<const N: usize>(a: &[i64; N], b: &[i64; N]) -> i64 {
    let sa = normalize_shares_bp(a);
    let sb = normalize_shares_bp(b);
    let mut sum: i64 = 0;
    for i in 0..N {
        sum += (sa[i] - sb[i]).abs();
    }
    sum / 2 // Total variation distance in [0..=10_000 bp]
}

#[derive(Clone, Copy)]
enum SimMode {
    ProceduralCosmosAi,
    FixedCosmosBaseline,
    NoExplorationBaseline,
    RandomProbeBaseline,
}

fn run_single_seed(
    seed_idx: usize,
    years: u32,
    mode: SimMode,
    map_seed_override: Option<&str>,
    genesis_override: Option<&str>,
) -> SeedRunSummary {
    let map_seed = map_seed_override
        .map(str::to_string)
        .unwrap_or_else(|| format!("p2_div_map_{seed_idx}"));
    let spec = GalaxySpec {
        map_seed: map_seed.clone(),
        system_count: 90,
        empire_count: 7,
        use_static_test_map: false,
    };
    let rules = V2RulesConfig::default();
    let mut world = new_world_v2(
        format!("p2_gate_{seed_idx}"),
        &spec,
        "帝国皇室".into(),
        "天工巨企".into(),
        false,
        false,
        rules,
    )
    .expect("new_world_v2 should succeed");
    world.governance.void_swarm.enabled = false;
    world.governance.wild_factions.enabled = false;

    // Make ALL 7 polities & corps AI-controlled for symmetric autonomous simulation!
    for p in world.polities.values_mut() {
        p.controller = sc_core::v2::types::ControllerKind::Ai {
            profile: "balanced".into(),
        };
    }
    for c in world.corps.values_mut() {
        c.controller = sc_core::v2::types::ControllerKind::Ai {
            profile: "corp_rival".into(),
        };
    }

    // Override cosmic_truth per experiment mode
    match mode {
        SimMode::FixedCosmosBaseline => {
            let fixed = generate_cosmic_truth_transient(
                world.data(),
                "genesis_fixed_baseline_cosmos_v1",
                "fixed_map_v1",
                "fixed_secret_v1",
            )
            .unwrap();
            world.cosmic_truth = Some(fixed);
        }
        _ => {
            if let Some(gen_id) = genesis_override {
                let custom = generate_cosmic_truth_transient(
                    world.data(),
                    gen_id,
                    &map_seed,
                    &format!("secret_{gen_id}"),
                )
                .unwrap();
                world.cosmic_truth = Some(custom);
            }
        }
    }

    let t_seed = Instant::now();
    let weights = V2AiWeights::default();
    let total_days = (years as u64) * 12 * DAYS_PER_MONTH_V2;
    let init_ext = world.ledger.cumulative_external_flow;

    let mut lua_host = V2LuaPolicyHost::official_base().expect("V2LuaPolicyHost init");
    let mut null_host = NullPolicyHost::official_base();

    for day in 0..total_days {
        match mode {
            SimMode::NoExplorationBaseline => {
                step_day_v2_with_host(&mut world, &weights, &mut null_host, None).unwrap();
            }
            SimMode::RandomProbeBaseline => {
                step_day_v2_with_host(&mut world, &weights, &mut null_host, None).unwrap();
                // Uniform blind random probing ignoring UCB/survival/cliff-gate!
                if day > 0 && day % DAYS_PER_MONTH_V2 == 0 {
                    let month = world.clock.month_index();
                    let cids: Vec<String> = world.corps.keys().cloned().collect();
                    for (ci, cid) in cids.iter().enumerate() {
                        let dom = CANONICAL_COSMIC_DOMAINS
                            [(seed_idx + month as usize + ci * 3) % 6];
                        let x1 = 4_500 + (((seed_idx * 97 + month as usize * 53 + ci * 131) % 52) as u16) * 100;
                        let x2 = 2_000 + (((seed_idx * 31 + month as usize * 71 + ci * 43) % 65) as u16) * 100;
                        let mat = MaterialFamily::ALL[(month as usize + ci) % 4];
                        let _ = schedule_science_probe(
                            &mut world,
                            cid,
                            dom,
                            x1,
                            x2,
                            mat,
                            10_000,
                            &format!("rand_{month}_{cid}"),
                        );
                    }
                }
            }
            SimMode::ProceduralCosmosAi | SimMode::FixedCosmosBaseline => {
                step_day_v2_with_host(&mut world, &weights, &mut lua_host, None).unwrap();
            }
        }
    }

    // Collect real R&D cumulative spend across the 6 cosmic domains!
    let mut rd_spend_by_domain = [0i64; 6];
    let mut top_fom_sum: i64 = 0;
    let mut corp_cnt: i64 = 0;
    for plan in world.contracts.patent_ecosystem.corp_rd_plans.values() {
        corp_cnt += 1;
        let mut best_fom = 10_000i64;
        for (idx, &dom_id) in CANONICAL_COSMIC_DOMAINS.iter().enumerate() {
            if let Some(f) = sc_core::v2::corp_science::frontier_for_cosmic_domain(dom_id) {
                if let Some(fp) = plan.frontiers.get(&f) {
                    rd_spend_by_domain[idx] += fp.cumulative_rd_invested.raw().max(0);
                    best_fom = best_fom.max(fp.figure_of_merit_bp);
                }
            }
        }
        top_fom_sum += best_fom;
    }

    // Collect real delivered warship weapon mix & hull tonnage across all active ships + blueprints!
    let mut weapon_mix = [0i64; 4]; // kinetic, thermal, missile, pd_ew
    let mut tonnage = [0i64; 3];    // small, medium, capital
    let mut total_probes = 0u64;
    let mut failed_probes = 0u64;
    let mut total_deliveries = 0u64;

    for c in world.corps.values() {
        total_deliveries += c.total_deliveries as u64;
        for ds in c.science.domain_states.values() {
            total_probes += ds.pool.total_inserted;
            failed_probes += ds
                .pool
                .all_observations()
                .into_iter()
                .filter(|o| o.failure_code != 0)
                .count() as u64;
        }
    }

    for sh in world.assets.ships.values() {
        if sh.hp_milli <= 0 {
            continue;
        }
        let sp = &sh.specs;
        weapon_mix[0] += sp.kinetic_firepower_milli.max(0);
        weapon_mix[1] += sp.thermal_firepower_milli.max(0);
        weapon_mix[2] += sp.missile_firepower_milli.max(0);
        weapon_mix[3] += sp.pd_intercept_milli.max(0) + (sp.ew_power_bp as i64) * 15;
        let mass = sp.dry_mass_milli.max(1);
        match sp.hull_class.yard_scale() {
            sc_core::v2::types::YardScale::Small => tonnage[0] += mass,
            sc_core::v2::types::YardScale::Medium => tonnage[1] += mass,
            sc_core::v2::types::YardScale::Capital => tonnage[2] += mass,
        }
    }

    let w_shares = normalize_shares_bp(&weapon_mix);
    let t_shares = normalize_shares_bp(&tonnage);
    let out = SeedRunSummary {
        seed_idx,
        rd_spend_by_domain,
        weapon_mix_by_kind: weapon_mix,
        tonnage_by_scale: tonnage,
        hhi_rd_bp: hhi_bp(&rd_spend_by_domain),
        hhi_weapon_bp: hhi_bp(&weapon_mix),
        max_weapon_share_bp: w_shares.into_iter().max().unwrap_or(0),
        max_tonnage_share_bp: t_shares.into_iter().max().unwrap_or(0),
        mean_top_fom_bp: top_fom_sum / corp_cnt.max(1),
        total_probes,
        failed_probes,
        total_deliveries,
        sfc_drift_mcr: (world.ledger.cumulative_external_flow - init_ext).raw(),
    };
    eprintln!(
        "  [seed {:02} ({years}y) done in {:.1}s] HHI_rd={:.3} HHI_w={:.3} maxW={:.1}% [K{:.0}/T{:.0}/M{:.0}/P{:.0}] maxT={:.1}% [S{:.0}/M{:.0}/C{:.0}] topFoM={}bp deliv={} probes={}",
        seed_idx,
        t_seed.elapsed().as_secs_f64(),
        out.hhi_rd_bp as f64 / 10_000.0,
        out.hhi_weapon_bp as f64 / 10_000.0,
        out.max_weapon_share_bp as f64 / 100.0,
        w_shares[0] as f64 / 100.0,
        w_shares[1] as f64 / 100.0,
        w_shares[2] as f64 / 100.0,
        w_shares[3] as f64 / 100.0,
        out.max_tonnage_share_bp as f64 / 100.0,
        t_shares[0] as f64 / 100.0,
        t_shares[1] as f64 / 100.0,
        t_shares[2] as f64 / 100.0,
        out.mean_top_fom_bp,
        out.total_deliveries,
        out.total_probes,
    );
    out
}

fn run_causal_b_observation_history_test() -> (Vec<String>, Vec<String>, bool) {
    let spec = GalaxySpec {
        map_seed: "causal_b_fixed_map_99".into(),
        system_count: 24,
        empire_count: 3,
        use_static_test_map: false,
    };
    let mut w1 = new_world_v2(
        "causal_b_1".into(),
        &spec,
        "帝国皇室".into(),
        "天工巨企".into(),
        false,
        false,
        V2RulesConfig::default(),
    )
    .unwrap();
    let cid = w1.player_corp_id.clone();
    let mut w2 = w1.clone(); // Identical map AND identical cosmic_truth!

    // Inject divergent early empirical observation histories into `w1` vs `w2` on the EXACT SAME cosmos!
    // History 1: strong positive discoveries in `thermal_superconductors` + `fire_control_supercomputing`
    // History 2: strong positive discoveries in `heavy_naval_ordnance` + `keel_gravity_materials`
    let inject = |w: &mut sc_core::v2::types::WorldV2, doms: &[&str], high_y: i64| {
        let corp = w.corps.get_mut(&cid).unwrap();
        for &dom_id in doms {
            let ds = corp.science.domain_states.get_mut(dom_id).unwrap();
            for k in 0..5i64 {
                ds.pool.insert(
                    sc_v2_data::ops::fitting::Observation {
                        x1_bp: 5_000 + k * 700,
                        x2_bp: 5_000,
                        scale_bp: 10_000,
                        material_idx: 0,
                        u1_bp: 0,
                        u2_bp: 0,
                        y_bp: high_y + k * 320,
                        heat_bp: 9_800,
                        instability_bp: 600,
                        failure_code: 0,
                        noise_tier: 1,
                        weight_bp: 10_000,
                        source_kind: 0,
                        day: k as u64 + 1,
                    },
                    false,
                );
            }
            ds.fitted = sc_v2_data::ops::fitting::refit_domain_model(&ds.pool, None);
        }
    };
    inject(&mut w1, &["thermal_superconductors", "fire_control_supercomputing"], 13_400);
    inject(&mut w2, &["heavy_naval_ordnance", "keel_gravity_materials"], 13_400);

    let r1: Vec<String> = score_corp_comparative_advantage_frontiers(&w1, &w1.corps[&cid])
        .into_iter()
        .take(2)
        .map(|(f, _)| cosmic_domain_for_frontier(f).to_string())
        .collect();
    let r2: Vec<String> = score_corp_comparative_advantage_frontiers(&w2, &w2.corps[&cid])
        .into_iter()
        .take(2)
        .map(|(f, _)| cosmic_domain_for_frontier(f).to_string())
        .collect();
    let diverged = r1 != r2;
    (r1, r2, diverged)
}

fn mean_pairwise_l1_rd(runs: &[SeedRunSummary]) -> i64 {
    if runs.len() < 2 {
        return 0;
    }
    let mut sum: i128 = 0;
    let mut pairs: i128 = 0;
    for i in 0..runs.len() {
        for j in (i + 1)..runs.len() {
            sum += l1_dist_bp(&runs[i].rd_spend_by_domain, &runs[j].rd_spend_by_domain) as i128;
            pairs += 1;
        }
    }
    (sum / pairs.max(1)) as i64
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let num_seeds: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(32);
    let years: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(150);

    let t0 = Instant::now();
    println!("=== P2 Procedural Physics & Cognitive AI Diversity Gate ({num_seeds} seeds x {years} years) ===");

    // 1. Causal B: Fixed map + fixed cosmos, swapped early observation history -> corp investment diverges!
    let (cb1, cb2, cb_ok) = run_causal_b_observation_history_test();
    println!(
        "[Causal B · Fixed Cosmos / Swapped Obs History] Hist1 top2={cb1:?} | Hist2 top2={cb2:?} | diverged={cb_ok}"
    );
    assert!(cb_ok, "Causal B failed: swapped early observations did not diverge R&D frontier choice!");

    // 2. Causal A: Fixed map, swapped cosmos -> R&D investment & fleet loadout diverge!
    let ca_years = years.min(60);
    let ca_runs: Vec<SeedRunSummary> = [
        ("genesis_causal_a_alpha", 101usize),
        ("genesis_causal_a_beta", 102usize),
        ("genesis_causal_a_gamma", 103usize),
        ("genesis_causal_a_delta", 104usize),
    ]
    .par_iter()
    .map(|&(gen_id, idx)| {
        run_single_seed(
            idx,
            ca_years,
            SimMode::ProceduralCosmosAi,
            Some("causal_a_fixed_map_777"),
            Some(gen_id),
        )
    })
    .collect();
    let ca_l1 = mean_pairwise_l1_rd(&ca_runs);
    println!(
        "[Causal A · Fixed Map / 4 Swapped Cosmos x {ca_years}y] mean_pairwise_L1_rd={} bp ({:.2}%) | top_foms={:?}",
        ca_l1,
        ca_l1 as f64 / 100.0,
        ca_runs.iter().map(|r| r.mean_top_fom_bp).collect::<Vec<_>>()
    );

    // 3. Main 32-Seed x 150-Year Procedural Cosmos + Cognitive AI Suite (Rayon parallel!)
    let t_main = Instant::now();
    let runs: Vec<SeedRunSummary> = (0..num_seeds)
        .into_par_iter()
        .map(|s| run_single_seed(s, years, SimMode::ProceduralCosmosAi, None, None))
        .collect();
    let main_secs = t_main.elapsed().as_secs_f64();

    let hhi_rd_pass = runs.iter().filter(|r| r.hhi_rd_bp <= 3_500).count();
    let hhi_w_pass = runs.iter().filter(|r| r.hhi_weapon_bp <= 3_500).count();
    let no_w_hegemony = runs.iter().filter(|r| r.max_weapon_share_bp <= 5_500).count();
    let no_t_hegemony = runs.iter().filter(|r| r.max_tonnage_share_bp <= 5_500).count();
    let mean_hhi_rd = runs.iter().map(|r| r.hhi_rd_bp).sum::<i64>() / (runs.len().max(1) as i64);
    let mean_hhi_w = runs.iter().map(|r| r.hhi_weapon_bp).sum::<i64>() / (runs.len().max(1) as i64);
    let mean_max_w = runs.iter().map(|r| r.max_weapon_share_bp).sum::<i64>() / (runs.len().max(1) as i64);
    let mean_max_t = runs.iter().map(|r| r.max_tonnage_share_bp).sum::<i64>() / (runs.len().max(1) as i64);
    let mean_fom = runs.iter().map(|r| r.mean_top_fom_bp).sum::<i64>() / (runs.len().max(1) as i64);
    let total_probes: u64 = runs.iter().map(|r| r.total_probes).sum();
    let failed_probes: u64 = runs.iter().map(|r| r.failed_probes).sum();
    let total_deliveries: u64 = runs.iter().map(|r| r.total_deliveries).sum();
    let max_drift = runs.iter().map(|r| r.sfc_drift_mcr.abs()).max().unwrap_or(0);
    let cross_seed_l1 = mean_pairwise_l1_rd(&runs);
    let mut w_l1_sum = 0i128;
    let mut t_l1_sum = 0i128;
    let mut pairs = 0i128;
    for i in 0..runs.len() {
        for j in (i + 1)..runs.len() {
            w_l1_sum += l1_dist_bp(&runs[i].weapon_mix_by_kind, &runs[j].weapon_mix_by_kind) as i128;
            t_l1_sum += l1_dist_bp(&runs[i].tonnage_by_scale, &runs[j].tonnage_by_scale) as i128;
            pairs += 1;
        }
    }
    let cross_weapon_l1 = (w_l1_sum / pairs.max(1)) as i64;
    let cross_tonnage_l1 = (t_l1_sum / pairs.max(1)) as i64;
    let _ = runs.first().map(|r| r.seed_idx);

    println!(
        "[Main {num_seeds}x{years}y Procedural+AI ({main_secs:.1}s)] HHI_rd<=0.35: {hhi_rd_pass}/{num_seeds} (mean={:.3}) | HHI_weapon<=0.35: {hhi_w_pass}/{num_seeds} (mean={:.3}) | max_weapon<=55%: {no_w_hegemony}/{num_seeds} (mean={:.1}%) | max_tonnage<=55%: {no_t_hegemony}/{num_seeds} (mean={:.1}%) | cross_L1(rd={:.3}, wpn={:.3}, ton={:.3}) | mean_top_FoM={}bp | deliveries={} | probes={} (fail={:.1}%) | max_SFC_drift={} mCr",
        mean_hhi_rd as f64 / 10_000.0,
        mean_hhi_w as f64 / 10_000.0,
        mean_max_w as f64 / 100.0,
        mean_max_t as f64 / 100.0,
        cross_seed_l1 as f64 / 10_000.0,
        cross_weapon_l1 as f64 / 10_000.0,
        cross_tonnage_l1 as f64 / 10_000.0,
        mean_fom,
        total_deliveries,
        total_probes,
        if total_probes > 0 { failed_probes as f64 * 100.0 / total_probes as f64 } else { 0.0 },
        max_drift,
    );

    // 4. Three Baselines Comparison on 8 matched seeds x min(years, 80)y
    let base_seeds = num_seeds.min(8);
    let base_years = years.min(80);
    let mut base_report: BTreeMap<&str, (i64, i64, i64, f64)> = BTreeMap::new();
    for (label, mode) in [
        ("Procedural+AI", SimMode::ProceduralCosmosAi),
        ("FixedCosmos", SimMode::FixedCosmosBaseline),
        ("NoExploration", SimMode::NoExplorationBaseline),
        ("RandomProbes", SimMode::RandomProbeBaseline),
    ] {
        let b_runs: Vec<SeedRunSummary> = (0..base_seeds)
            .into_par_iter()
            .map(|s| run_single_seed(s, base_years, mode, None, None))
            .collect();
        let b_hhi = b_runs.iter().map(|r| r.hhi_rd_bp).sum::<i64>() / (b_runs.len().max(1) as i64);
        let b_fom = b_runs.iter().map(|r| r.mean_top_fom_bp).sum::<i64>() / (b_runs.len().max(1) as i64);
        let b_l1 = mean_pairwise_l1_rd(&b_runs);
        let tp: u64 = b_runs.iter().map(|r| r.total_probes).sum();
        let fp: u64 = b_runs.iter().map(|r| r.failed_probes).sum();
        let fail_pct = if tp > 0 { fp as f64 * 100.0 / tp as f64 } else { 0.0 };
        base_report.insert(label, (b_hhi, b_l1, b_fom, fail_pct));
        println!(
            "  [Baseline {label:<14} {base_seeds}x{base_years}y] mean_HHI_rd={:.3} | cross_L1={:.3} | mean_top_FoM={}bp | probe_fail={:.1}%",
            b_hhi as f64 / 10_000.0,
            b_l1 as f64 / 10_000.0,
            b_fom,
            fail_pct,
        );
    }

    let _ = base_report;
    assert_eq!(max_drift, 0, "External SFC drift must be strictly 0 mCr across all seeds!");
    println!("=== Completed P2 Diversity Gate in {:.1}s ===", t0.elapsed().as_secs_f64());
}
