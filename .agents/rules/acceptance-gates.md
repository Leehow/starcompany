---
trigger: always_on
description: "Mandatory acceptance gates and quantitative pass/fail standards for StarCompany: static invariants, full workspace tests, p0_gate, 100-year & 400-year multi-core benchmarks, conservation, live sync, and repo hygiene."
---

# StarCompany Acceptance Standards & Release Gates

A task is **not done** until every applicable gate below passes on the exact final code. Report any failed, skipped, or regressed metric honestly — never gloss over a miss.

## Gate 1 — Static Architecture, Determinism & Build Cleanliness (Always Required)

All checks must pass with **0 errors and 0 compiler warnings**:

| Check | Command / Verification | Pass Criterion |
|---|---|---|
| Deterministic containers | `rg -n "\b(HashMap\|HashSet)\b" crates/sc-core/src/v2/ \| rg -v "//"` | `0` matches |
| Pure-integer sim logic | No `f32`/`f64` in `crates/sc-core/src/v2/` (except `galaxy_gen.rs`, `territory_geom.rs`, display/log formatting) | `0` violations |
| Unified sim pool | No non-test `par_iter` / `into_par_iter` / `rayon::join` in `crates/sc-core/src/v2/` (except `projection.rs` dual-seat view) | `0` violations |
| Zero dead Lua scripts | Every `scripts/v2/**/*.lua` (excl. `types.lua` & auto-loaded `formulas/baked_*.lua`) is referenced by production Rust | `0` unreferenced scripts |
| Release binaries | `CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-server -p sc-cli` | Exit `0`, `0` warnings |
| All frontend JS | `node --check web/js/*.js` (all V2 modules) | Exit `0` |
| Mod & bundle validator | `./target/release/sc-cli mod-check` | `MOD-CHECK OK` |

## Gate 2 — Workspace Tests & Hot-Reload Determinism (Always Required)

| Check | Command | Pass Criterion |
|---|---|---|
| Full test suite | `CARGO_TARGET_DIR="$(pwd)/target" cargo test --release --workspace` | `100%` pass (`0` failures) |
| Uncontended `p0_gate` | `RAYON_NUM_THREADS=5 cargo test --release -p sc-core p0_gate_60_month_continuous_vs_30_month_reload_fresh_vm_is_bit_identical -- --nocapture` | Pass, `V2LuaHost ord_p95 <= 1500us`, `DailyLuaCalls == 0`, exact reload hash match |
| Hot-reload override proof | Unit test for every new/migrated gameplay formula | Mutating JSON/Lua changes live result without Rust recompile |

## Gate 3 — 100-Year (`36,000`-Day) Multi-Core Benchmark & Parity Gate

Required for any change touching simulation rules, AI, economy, combat, R&D, shipbuilding, crises, society, or performance. Run uncontended on M1 Max with:

```bash
CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-core --example two_century_7civ_swarm_bench
/usr/bin/time -p env SC_TRACE_DAILY_LUA=1 SC_PROFILE_PHASES=1 RAYON_NUM_THREADS=5 ./target/release/examples/two_century_7civ_swarm_bench 100 45
```

| Metric | Hard Pass Standard | Verified Baseline (`88ebc36`, 5T) |
|---|---|---|
| Completion | Runs full `36,000` days without panic or early halt | Pass |
| Multi-core parity | `10y` (and `100y` on concurrency edits) `RAYON_NUM_THREADS=1` vs `5` bit-exact identical | `1T == 5T == 6T` bit-exact |
| Wall-clock (`real`) | `<= 95s` (`> 10%` regression vs baseline triggers mandatory profiling) | `82.83s` (`1T = 143.97s`, `1.75×`) |
| Kernel overhead (`sys / real`) | `< 0.20` (target `<= 0.12`) | `0.082` (`sys = 6.78s`) |
| Ordinary-day latency | `P50 <= 1.25ms`, `P95 <= 2.20ms` | `P50 = 1.000ms`, `P95 = 1.852ms` |
| Monthly-boundary latency | `P50 <= 42.0ms` | `P50 = 34.73ms` |
| Conservation & Lua boundary | `Money Drift = 0 mCr`, `Human OriginCohort Drift = 0`, `StarweaveSouls = 18000/18000 (ok=true)`, `DailyLuaCalls = 0` | All `0` / exact |
| Gameplay health | Pre-swarm wars active; during-swarm human war-months `= 0` & swarm `Purged`; post-swarm multipolar competition & positive MegaCorp SLA net margin; non-Titan `fp <= 35M / hp <= 95M`, Titan `fp <= 110M / hp <= 450M` | Pass |

## Gate 4 — 400-Year (`144,000`-Day) Long-Horizon Multi-Cycle Gate

Required for major gameplay systems, crisis/AI/economy/society balance changes, and milestone releases:

```bash
/usr/bin/time -p env SC_TRACE_DAILY_LUA=1 SC_PROFILE_PHASES=1 RAYON_NUM_THREADS=5 ./target/release/examples/two_century_7civ_swarm_bench 400 75
```

| Metric | Hard Pass Standard | Verified Baseline (`88ebc36`, 5T) |
|---|---|---|
| Completion & conservation | Full `144,000` days; `0 mCr` money drift, `0` cohort drift, `18000/18000` Starweave souls, `DailyLuaCalls = 0` | Pass (all exact) |
| Wall-clock (`real`) | `<= 390s` (`6m 30s`) | `336.38s` (`5m 36s`) |
| Latency stability (no quadratic bloat) | Ordinary-day `P95 <= 2.50ms`, Monthly `P50 <= 42.0ms`, `sys / real < 0.20` | `P50 = 1.085ms`, `P95 = 1.737ms`, `sys/real = 0.071` |
| Multi-cycle crisis closure | `SwarmCycles >= 2`, `PurgedCycles >= 2`, standing civilized fleets alive (`FinalCivPower > 0`), all 4 wild factions rotating | `3` cycles / `3` purges, `345` brood kills, `FinalCivPower = 5.04M` |
| Economic & scale solvency | Positive cumulative SLA maintenance margin (`CumSlaRevenue >= CumVendorPartUpkeep + CumInhouseServiceCost`), differentiated `G3–G6` MegaCorp R&D, zero ship-spec compound explosion | `543k Cr` vs `507k Cr`, `G3–G6` |

## Gate 5 — Live E2E Sync, Build Space & Git Hygiene

- **Live Sync (required on command / server / UI changes)**: Verify against a running `sc-server` that `sc-cli schema` and `sc-cli cmd` succeed and an open browser on the same room updates in real time with zero page refresh.
- **Incremental Cargo Cache**: Always share `CARGO_TARGET_DIR` (never run `cargo clean` without toolchain corruption or explicit user request).
- **Safe Remote Push**: Push primary branch to `origin main` and mirror branch to `https://github.com/Littleyd/stellaris-headless.git` ref `starcompany` — **never push to `Littleyd/stellaris-headless:main`**, and never stage unrelated untracked directories.
