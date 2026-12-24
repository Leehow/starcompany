//! Phase 3 Multi-Decade / Century Space-City Balance & Performance Verification Runner
//! (`docs/design/SHIPYARD_COMPANY_AND_SPACE_CITY_MASTER_SPEC.md` §5.3, §6.2, §7.2).
//!
//! Usage:
//!   CARGO_TARGET_DIR=/Users/haoli/leehow/code2/star/target CARGO_BUILD_JOBS=2 \
//!     cargo run --release -p sc-core --example century_space_city_bench -- 50
//!
//! Quantitatively measures & verifies across a multi-empire simulation (with strictly ZERO
//! hardcoded `if capital_count >= 5` caps):
//! 1. Active `Medium`, `Capital`, and `Titan` counts per ordinary polity vs richest hegemon empire;
//! 2. Shipyard slipway utilization, prototype pitches, Block I certifications, modernization refits,
//!    and deep-space `BlindBoxEncounter` triggers / detours / relic breakthroughs;
//! 3. Realized net profit per slipway-day (`Capital` & `Medium` vs `Small`, target `>= 2.0x`);
//! 4. Single-thread daily tick `P50`, `P95`, `P99` wall-clock latency (`P95 <= 10ms` in `--release`);
//! 5. Strict SFC money conservation (`External` post-genesis drift = `0`) and 100% natural-person
//!    `OriginCohort` conservation (`0` person drift).

use std::collections::BTreeMap;
use std::time::Instant;

use sc_core::milli::Milli;
use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::engine::{new_world_v2, step_day_v2};
use sc_core::v2::military::is_warship;
use sc_core::v2::planetary::init_capital_development;
use sc_core::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
use sc_core::v2::ship_pitch::{
    compute_slipway_economics_comparison, is_ship_titan_chassis, PitchStage,
};
use sc_core::v2::types::{
    AccountId, ColonizationStage, DiplomaticState, GalaxySpec, GovernanceBook, ItemKey,
    LocationId, OwnerId, PlanetBuildingKind, PlanetGovRecord, PlanetGovernance, PlanetPopPool,
    V2RulesConfig, WorldV2, YardScale, DAYS_PER_MONTH_V2, PERSONS_PER_POP,
};

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn fmt_us_as_ms(us: u64) -> String {
    let whole = us / 1_000;
    let frac = us % 1_000;
    format!("{whole}.{frac:03}")
}

/// Seed 1 metropolitan Hegemon Empire (`empire_3`) at genesis BEFORE `seal()` (using `ExternalTxKind::Genesis`
/// and balanced `PlanetPopPool`s) alongside 3 ordinary 1-star polities (`empire_0`, `empire_1`, `empire_2`),
/// plus open `arms_export` & a bilateral `TradePact` with the monopoly shipyard host so the century
/// simulation tests BOTH ordinary polity natural equilibrium (`Capital <= 5, Medium <= 20`) AND
/// rich hegemon affordability in one closed, zero-drift universe!
fn build_century_benchmark_world(seed: &str) -> (WorldV2, String) {
    let spec = GalaxySpec {
        map_seed: seed.to_string(),
        system_count: 48,
        empire_count: 4,
        use_static_test_map: false,
    };
    let mut world = new_world_v2(
        "century_space_city_bench".to_string(),
        &spec,
        "星穹神圣帝国".to_string(),
        "天工巨构总装集团".to_string(),
        true,
        true,
        V2RulesConfig::default(),
    )
    .expect("new_world_v2 boot must succeed");

    let hegemon_id = "empire_3".to_string();

    let heg_cap_sys = world.polities[&hegemon_id].capital_system_id.clone();
    let heg_cap_pl = world.polities[&hegemon_id].capital_planet_id.clone();

    // Upgrade Hegemon capital to a dense imperial metropolis (`220,000` pops = `2.20M` persons)
    // and ensure both shipyard host capital & Hegemon capital operate HiTechFab + GasHarvester chains
    // so multi-decade superconductor/composite supply is produced organically by real firms.
    let host_id_early = world.player_polity_id.clone();
    let host_cap_pl = world.polities[&host_id_early].capital_planet_id.clone();
    for (pid, cpl) in [(&host_id_early, &host_cap_pl), (&hegemon_id, &heg_cap_pl)] {
        if let Some(pl) = world.galaxy.planets.get_mut(cpl) {
            for b in [
                PlanetBuildingKind::HiTechFab,
                PlanetBuildingKind::GasHarvester,
                PlanetBuildingKind::AlloyFoundry,
            ] {
                if !pl.dev.buildings.contains(&b) {
                    pl.dev.buildings.push(b);
                }
            }
            init_capital_development(pl);
        }
        sc_core::v2::corporate_market::ensure_planet_firms_funded(
            &mut world, pid, cpl, false, false,
        )
        .unwrap();
    }
    if let Some(pl) = world.galaxy.planets.get_mut(&heg_cap_pl) {
        pl.population = 220_000;
    }
    if let Some(pol) = world.polities.get_mut(&hegemon_id) {
        if let Some(pool) = pol.pop_pools.get_mut(&heg_cap_pl) {
            let cur_tot = pool.total_persons();
            let target_tot = 220_000 * PERSONS_PER_POP;
            if target_tot > cur_tot {
                pool.civilian_persons += target_tot - cur_tot;
            }
        }
    }

    // Settle up to 2 adjacent unclaimed habitable systems as core Hegemon provinces at Day 0
    let adj_systems: Vec<String> = world.galaxy.systems[&heg_cap_sys]
        .neighbors
        .iter()
        .filter(|nbr| {
            world
                .galaxy
                .systems
                .get(*nbr)
                .is_some_and(|s| s.owner_polity.is_none())
        })
        .take(2)
        .cloned()
        .collect();

    for sid in adj_systems {
        let hab_pl = world
            .galaxy
            .systems
            .get(&sid)
            .and_then(|s| {
                s.planet_ids
                    .iter()
                    .find(|pid| world.galaxy.planets.get(*pid).is_some_and(|p| p.habitable))
                    .cloned()
            });
        if let Some(sn) = world.galaxy.systems.get_mut(&sid) {
            sn.owner_polity = Some(hegemon_id.clone());
            sn.surveyed_by.insert(hegemon_id.clone());
        }
        if let Some(pl_id) = hab_pl {
            if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                pl.stage = ColonizationStage::Operational;
                pl.owner_polity = Some(hegemon_id.clone());
                pl.population = 45_000; // 450,000 persons
                init_capital_development(pl);
            }
            if let Some(pol) = world.polities.get_mut(&hegemon_id) {
                pol.pop_pools.insert(
                    pl_id.clone(),
                    PlanetPopPool {
                        civilian_persons: 45_000 * PERSONS_PER_POP - 1_200,
                        naval_reserve_persons: 1_200,
                        ..Default::default()
                    },
                );
            }
            world.governance.planets.insert(
                pl_id.clone(),
                PlanetGovRecord {
                    planet_id: pl_id,
                    governance: PlanetGovernance::DirectRule,
                    cached_hops: 1,
                    effective_hops: 1,
                    blockade_hysteresis_months: 0,
                    turnover_penalty_months: 0,
                    kickback_refused_months: 0,
                    last_tax_gross: Milli::ZERO,
                    last_tax_remitted: Milli::ZERO,
                    last_admin_cost: Milli::ZERO,
                },
            );
        }
    }

    for pid in world.polities.keys().cloned().collect::<Vec<_>>() {
        let csys = world.polities[&pid].capital_system_id.clone();
        for (res, amt) in [
            ("minerals", 2_800),
            ("energy", 2_800),
            ("food", 2_400),
            ("alloys", 2_800),
            ("composites", 2_400),
            ("superconductors", 2_200),
            ("armor_plate", 2_600),
            ("consumer_goods", 1_600),
        ] {
            world
                .assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(csys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(amt),
                )
                .unwrap();
        }
    }

    // Seed Hegemon metropolitan household & firm working liquidity strictly from internal NPC salvage reserve
    // (ZERO post-genesis External flow — `cumulative_external_flow` stays 100% unchanged!)
    world
        .ledger
        .transfer(
            AccountId::NpcEco("void_salvage_pool".to_string()),
            AccountId::Households(hegemon_id.clone()),
            Milli::from_int(24_000),
            "hegemon_metropolitan_household_working_capital",
            None,
        )
        .unwrap();

    // Authorize chartered arms export & establish initial TradePact so player_corp_id can pitch
    // across both ordinary host empire_0 and Hegemon empire_3!
    world.charter.arms_export = true;
    let host_id = world.player_polity_id.clone();
    world
        .polities
        .get_mut(&host_id)
        .unwrap()
        .diplomacy
        .insert(hegemon_id.clone(), DiplomaticState::TradePact);
    world
        .polities
        .get_mut(&hegemon_id)
        .unwrap()
        .diplomacy
        .insert(host_id, DiplomaticState::TradePact);

    let _ = GovernanceBook::default();
    world.ledger.verify_invariants().unwrap();
    verify_all_ship_cohorts_conserved(&world).unwrap();
    (world, hegemon_id)
}

#[derive(Default, Clone, Copy)]
struct FleetClassCounts {
    small: u32,
    medium: u32,
    capital: u32,
    titan: u32,
}

fn count_polity_warships(world: &WorldV2, polity_id: &str) -> FleetClassCounts {
    let owner = OwnerId::Polity(polity_id.to_string());
    let mut c = FleetClassCounts::default();
    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            if is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id) {
                c.titan += 1;
            } else {
                match sh.specs.hull_class.yard_scale() {
                    YardScale::Small => c.small += 1,
                    YardScale::Medium => c.medium += 1,
                    YardScale::Capital => c.capital += 1,
                }
            }
        }
    }
    c
}

fn percentile_us(sorted_us: &[u64], num: usize, den: usize) -> u64 {
    if sorted_us.is_empty() {
        return 0;
    }
    let idx = ((sorted_us.len() - 1) * num) / den;
    sorted_us[idx]
}

fn main() {
    let years: u32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(50)
        .clamp(1, 300);
    let audit = std::env::args().any(|a| a == "--audit");

    let days_per_year: u64 = DAYS_PER_MONTH_V2 * 12; // 360 days/year
    let total_days: u64 = (years as u64) * days_per_year;

    let (mut world, hegemon_id) = build_century_benchmark_world("century_space_city_seed_v3");
    let ai_weights = V2AiWeights::default();
    let genesis_external_flow = world.ledger.cumulative_external_flow;
    let corp_id = world.player_corp_id.clone();

    let mut tick_latencies_us: Vec<u64> = Vec::with_capacity(total_days as usize);
    let mut berth_busy_days: BTreeMap<YardScale, u64> = BTreeMap::new();
    let mut berth_capacity_days: BTreeMap<YardScale, u64> = BTreeMap::new();
    let mut total_refits_completed: u64 = 0;
    let mut prev_active_refit_ids: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();

    println!(
        "year,ord_max_med,ord_max_cap,ord_avg_med_x10,ord_avg_cap_x10,heg_med,heg_cap,heg_titan,pitches_total,block1_certs,refits_done,blindbox_trig,blindbox_relics,corp_cash_cr,ext_drift_mcr,p50_ms,p95_ms,p99_ms"
    );

    let ordinary_ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| *pid != &hegemon_id)
        .cloned()
        .collect();

    for step_idx in 1..=total_days {
        // Sample daily slipway utilization across Small / Medium / Capital assembly yards
        if let Some(corp) = world.corps.get(&corp_id) {
            for scale in [YardScale::Small, YardScale::Medium, YardScale::Capital] {
                let cap = corp
                    .assembly_yards
                    .get(&scale)
                    .map_or(0, |y| y.berths as u64);
                let busy_new = corp
                    .shipyard_jobs
                    .iter()
                    .filter(|j| j.yard_scale == Some(scale))
                    .count() as u64;
                let busy_refit = world
                    .contracts
                    .pitch_book
                    .refit_jobs
                    .values()
                    .filter(|r| r.corp_id == corp_id && r.yard_scale == scale)
                    .count() as u64;
                *berth_capacity_days.entry(scale).or_insert(0) += cap;
                *berth_busy_days.entry(scale).or_insert(0) += (busy_new + busy_refit).min(cap.max(busy_new + busy_refit));
            }
        }

        let cur_refit_ids: std::collections::BTreeSet<String> = world
            .contracts
            .pitch_book
            .refit_jobs
            .keys()
            .cloned()
            .collect();
        for old_id in &prev_active_refit_ids {
            if !cur_refit_ids.contains(old_id) {
                total_refits_completed += 1;
            }
        }
        prev_active_refit_ids = cur_refit_ids;

        let t0 = Instant::now();
        step_day_v2(&mut world, &ai_weights).expect("step_day_v2 must succeed");
        let elapsed_us = t0.elapsed().as_micros() as u64;
        tick_latencies_us.push(elapsed_us);
        if audit && elapsed_us > 12_000 && step_idx % 90 == 1 {
            eprintln!(
                "[SLOW_TICK] day={} (dom={}) elapsed={}ms ships={} blueprints={} shipyard_jobs={} tenders={} procs={} battles={} space_cities={}",
                world.clock.day,
                world.clock.day % 30,
                fmt_us_as_ms(elapsed_us),
                world.assets.ships.len(),
                world.corps[&corp_id].blueprints.len(),
                world.corps[&corp_id].shipyard_jobs.len(),
                world.contracts.tenders.len(),
                world.contracts.procurements.len(),
                world.battles.len(),
                world.assets.space_cities.len(),
            );
        }

        if step_idx % days_per_year == 0 {
            let yr = step_idx / days_per_year;
            if audit && (yr == 5 || yr == 17) {
                let mut buckets: BTreeMap<String, i64> = BTreeMap::new();
                for (acc, bal) in &world.ledger.balances {
                    if bal.raw() == 0 || matches!(acc, AccountId::External) {
                        continue;
                    }
                    let k = match acc {
                        AccountId::Polity(p) => format!("Polity:{p}"),
                        AccountId::Households(p) => format!("Households:{p}"),
                        AccountId::Bank(p) => format!("Bank:{p}"),
                        AccountId::DomesticCorpPool(p) => format!("DomPool:{p}"),
                        AccountId::SurveyAgency(_) => "SurveyAgencies".into(),
                        AccountId::Corp(c) => format!("Corp:{c}"),
                        AccountId::Founder(_) => "Founder".into(),
                        AccountId::DomesticFirm(_) => "DomesticFirms".into(),
                        AccountId::LocalAdmin(_) => "LocalAdmin".into(),
                        AccountId::NobleHouse(_) => "NobleHouses".into(),
                        AccountId::GovernorEstate(_) => "GovernorEstates".into(),
                        AccountId::NpcEco(n) => {
                            let pfx = n.split(':').next().unwrap_or(n);
                            format!("NpcEco:{pfx}")
                        }
                        AccountId::Escrow { .. } => "Escrow".into(),
                        AccountId::External => unreachable!(),
                    };
                    *buckets.entry(k).or_insert(0) += bal.raw() / 1_000;
                }
                eprintln!("=== LEDGER BUCKETS YEAR {yr} ===");
                for (k, v) in &buckets {
                    if *v > 0 {
                        eprintln!("  {k:<26} : {v:>8} Cr");
                    }
                }
            }
            // Verify strict money & natural-person conservation at every annual checkpoint!
            world
                .ledger
                .verify_invariants()
                .expect("SFC ledger invariants must pass every year");
            verify_all_ship_cohorts_conserved(&world)
                .expect("OriginCohort natural-person conservation must pass every year");
            let ext_drift =
                world.ledger.cumulative_external_flow.raw() - genesis_external_flow.raw();
            assert_eq!(
                ext_drift, 0,
                "Post-genesis External money drift MUST be strictly 0 at year {yr}!"
            );

            let mut ord_max_med = 0u32;
            let mut ord_max_cap = 0u32;
            let mut ord_sum_med = 0u32;
            let mut ord_sum_cap = 0u32;
            let mut ord_alive = 0u32;
            for pid in &ordinary_ids {
                if world.polities.get(pid).is_some_and(|p| !p.defeated) {
                    let fc = count_polity_warships(&world, pid);
                    ord_max_med = ord_max_med.max(fc.medium);
                    ord_max_cap = ord_max_cap.max(fc.capital + fc.titan);
                    ord_sum_med += fc.medium;
                    ord_sum_cap += fc.capital + fc.titan;
                    ord_alive += 1;
                }
            }
            let ord_avg_med_x10 = (ord_sum_med * 10) / ord_alive.max(1);
            let ord_avg_cap_x10 = (ord_sum_cap * 10) / ord_alive.max(1);
            let heg_fc = count_polity_warships(&world, &hegemon_id);

            let pitches_total = world.contracts.pitch_book.proposals.len();
            let block1_certs = world
                .contracts
                .pitch_book
                .proposals
                .values()
                .filter(|p| matches!(p.stage, PitchStage::CertifiedBlockI { .. }))
                .count();
            let bb = &world.contracts.blind_box_book;
            let corp_cash = world.ledger.balance(&AccountId::Corp(corp_id.clone()));

            let mut yr_slice =
                tick_latencies_us[(tick_latencies_us.len() - days_per_year as usize)..].to_vec();
            yr_slice.sort_unstable();
            let p50 = percentile_us(&yr_slice, 50, 100);
            let p95 = percentile_us(&yr_slice, 95, 100);
            let p99 = percentile_us(&yr_slice, 99, 100);

            println!(
                "{yr},{ord_max_med},{ord_max_cap},{ord_avg_med_x10},{ord_avg_cap_x10},{},{},{},{pitches_total},{block1_certs},{total_refits_completed},{},{},{},{ext_drift},{},{},{}",
                heg_fc.medium,
                heg_fc.capital,
                heg_fc.titan,
                bb.total_encounters_triggered,
                bb.total_relics_harvested,
                corp_cash.raw() / 1_000,
                fmt_us_as_ms(p50),
                fmt_us_as_ms(p95),
                fmt_us_as_ms(p99),
            );
        }
    }

    // Final invariant audit
    world.ledger.verify_invariants().unwrap();
    verify_all_ship_cohorts_conserved(&world).unwrap();
    let final_ext_drift =
        world.ledger.cumulative_external_flow.raw() - genesis_external_flow.raw();

    let mut all_sorted = tick_latencies_us.clone();
    all_sorted.sort_unstable();
    let all_p50 = percentile_us(&all_sorted, 50, 100);
    let all_p95 = percentile_us(&all_sorted, 95, 100);
    let all_p99 = percentile_us(&all_sorted, 99, 100);
    let all_max = *all_sorted.last().unwrap_or(&0);
    let total_us: u128 = all_sorted.iter().map(|&x| x as u128).sum();
    let mean_us = (total_us / (all_sorted.len().max(1) as u128)) as u64;

    let econ = compute_slipway_economics_comparison(&world, &corp_id, &world.player_polity_id);
    let small_ec = econ.iter().find(|e| e.yard_scale == YardScale::Small).unwrap();
    let med_ec = econ.iter().find(|e| e.yard_scale == YardScale::Medium).unwrap();
    let cap_ec = econ.iter().find(|e| e.yard_scale == YardScale::Capital).unwrap();

    eprintln!("\n==================== CENTURY SPACE-CITY BENCHMARK SUMMARY ({years} YEARS / {total_days} DAYS) ====================");
    eprintln!("1. Force-Structure Equilibrium (ZERO Hardcoded Ship Caps):");
    for pid in world.polities.keys() {
        let pol = &world.polities[pid];
        let fc = count_polity_warships(&world, pid);
        let persons: i64 = pol.pop_pools.values().map(|p| p.total_persons()).sum();
        let role_tag = if pid == &hegemon_id {
            "HEGEMON "
        } else {
            "ORDINARY"
        };
        eprintln!(
            "   [{role_tag}] {:<10} ({:<14}) | defeated={:<5} | pop={:>9} persons | rev={:>8} Cr/m | Small={:>2} Medium={:>2} Capital={:>2} Titan={:>1}",
            pid,
            pol.name,
            pol.defeated,
            persons,
            fmt_milli(pol.last_monthly_tax_revenue + pol.last_monthly_tariff_revenue),
            fc.small,
            fc.medium,
            fc.capital,
            fc.titan,
        );
    }

    let pitches_total = world.contracts.pitch_book.proposals.len();
    let block1_certs = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .filter(|p| matches!(p.stage, PitchStage::CertifiedBlockI { .. }))
        .count();
    eprintln!("\n2. Shipyard Flywheel & Slipway Utilization:");
    for scale in [YardScale::Small, YardScale::Medium, YardScale::Capital] {
        let busy = berth_busy_days.get(&scale).copied().unwrap_or(0);
        let cap = berth_capacity_days.get(&scale).copied().unwrap_or(0);
        let util_bp = if cap > 0 { (busy * 10_000) / cap } else { 0 };
        eprintln!(
            "   Slipway {:<8} | busy_berth_days={:>6} / {:>6} ({:>3}.{}% utilization)",
            format!("{scale:?}"),
            busy,
            cap,
            util_bp / 100,
            (util_bp % 100) / 10
        );
    }
    eprintln!(
        "   Prototype Pitches={} | Block I Certifications={} | Modernization Refits Completed={} | Total Corp Deliveries={}",
        pitches_total,
        block1_certs,
        total_refits_completed,
        world.corps[&corp_id].total_deliveries,
    );
    let bb = &world.contracts.blind_box_book;
    eprintln!(
        "   Deep-Space BlindBox: Triggered={} | Detours={} | Relics Harvested={} | Relics Redeemed={}",
        bb.total_encounters_triggered,
        bb.total_detours_taken,
        bb.total_relics_harvested,
        bb.total_relics_redeemed,
    );

    eprintln!("\n3. Realized Net Profit per Slipway-Day (Monopoly Margin Verification):");
    eprintln!(
        "   Small   (Corvette)   : {:>7} Cr/slipway-day (1.00x baseline)",
        fmt_milli(small_ec.net_profit_per_slipway_day)
    );
    eprintln!(
        "   Medium  (Cruiser)    : {:>7} Cr/slipway-day ({}.{:02}x Small | Refit: {} Cr/slipway-day)",
        fmt_milli(med_ec.net_profit_per_slipway_day),
        med_ec.margin_ratio_vs_small_bp / 10_000,
        (med_ec.margin_ratio_vs_small_bp % 10_000) / 100,
        fmt_milli(med_ec.refit_net_profit_per_slipway_day),
    );
    eprintln!(
        "   Capital (Battleship) : {:>7} Cr/slipway-day ({}.{:02}x Small | Refit: {} Cr/slipway-day)",
        fmt_milli(cap_ec.net_profit_per_slipway_day),
        cap_ec.margin_ratio_vs_small_bp / 10_000,
        (cap_ec.margin_ratio_vs_small_bp % 10_000) / 100,
        fmt_milli(cap_ec.refit_net_profit_per_slipway_day),
    );

    eprintln!("\n4. Daily Tick Wall-Clock Latency & Conservation Invariants:");
    eprintln!(
        "   Latency : Mean={} ms | P50={} ms | P95={} ms | P99={} ms | Max={} ms (Target: P95 <= 10.000 ms)",
        fmt_us_as_ms(mean_us),
        fmt_us_as_ms(all_p50),
        fmt_us_as_ms(all_p95),
        fmt_us_as_ms(all_p99),
        fmt_us_as_ms(all_max),
    );
    eprintln!(
        "   SFC Ledger Drift : {} mCr (Post-Genesis External Flow = 0) | OriginCohort Person Drift : 0 persons",
        final_ext_drift
    );
    eprintln!("==============================================================================================================");
}
