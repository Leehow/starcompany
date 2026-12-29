---
trigger: always_on
description: "Mandatory performance & multi-core rules: use unified zero-swtch_pri daily_pool (never rayon::par_iter in sim paths), avoid hot allocations/Value::pointer, keep DailyLuaCalls==0, never fake CPU with busy-spin, and immediately profile any regression or sys/real >= 0.20."
---

# Mandatory Performance, Multi-Core & Bottleneck Investigation Rules

## 1. Unified Zero-`swtch_pri` Thread Pool (`daily_pool`)

- **One Simulation Pool Everywhere**: Parallelize all independent daily and monthly simulation workloads (polities, corporations, nobles, governors, planets, regional shipyards, fleets, ships, active battles/boardings, space-city connected components, and monthly thread-local Lua batches) through `crate::v2::daily_pool::{daily_par_map, daily_par_try_map, daily_par_filter_map, daily_par_for_each, daily_par_for_each_mut, daily_par_try_for_each_mut}`.
- **No Rayon Inside Simulation Ticks**: Do not use `rayon::par_iter()`, `into_par_iter()`, `par_iter_mut()`, or `rayon::join()` inside `step_day_v2` or any daily/monthly simulation module. On macOS, Rayon's `WorkerThread::wait_until_cold` invokes `32 × yield_now()` (`swtch_pri`) at every short barrier, creating severe kernel spin storms and dual-pool P-core contention.
- **Coarse-Grained Read-Gather → Deterministic Sorted-ID Commit**: Workers compute read-only plans against `&WorldV2` + baked LUTs (daily) or thread-local `V2LuaRuntime` via `eval_data_lua_policy` (monthly), or mutate strictly disjoint shards (`daily_par_for_each_mut`), then commit on the main thread in strict ascending entity-ID order (`1T == NT` bit-exact, lowest-index error wins).
- **Honest Compute Only**: Never insert user-space busy-spin loops or dummy work to artificially inflate `user / real`. `daily_pool` sleeps idle helpers strictly on `Condvar::wait`.

## 2. Hot-Path Zero-Allocation & Caching Discipline

- **Daily Tick Zero-Lua Invariant**: Keep `DailyLuaCalls == 0` across every ordinary day (enforced under `SC_TRACE_DAILY_LUA=1`).
- **Zero `serde_json::Value::pointer` in Hot Loops**: Never call `Value::pointer(&format!(...))` inside daily or per-entity monthly loops. Cache parsed structs per `(Weak<CompiledV2Data>, Weak<BakedLutBank>)` via `policy_host::DerivedRules` or per `data.bundle_hash` in a thread-local cache, or use zero-allocation `sc_v2_data::types::fast_json_pointer` / direct `.get(...)` chaining.
- **Zero Unnecessary Deep Clones & Repeated Scans**: Borrow `&ShipInstance`, `&WorldV2`, `&Ledger`, and `Arc<CompiledV2Data>` instead of cloning per day; memoize expensive pure deterministic computations (such as Q30 `estimated_best_operating_point_with_cfg`) with exact-verified bounded caches; batch monthly Lua calls per polity/chunk rather than per ship/planet/item; avoid `O(N²)` scans or growing historical tables in daily loops so Y400 per-day latency does not degrade versus Y100.
- **Granularity Guard**: Parallelize heavy per-entity phases (`>= 50 µs` total work) at real game cardinalities (`>= 2..7` entities); keep ultra-tiny `< 20 µs` daily scan loops sequential so Condvar wakeup never outweighs compute.

## 3. Hybrid-Core Thread Budget & Mandatory Profiling Trigger

- **Measurement Command**: Always benchmark with `/usr/bin/time -p` recording `real`, `user`, `sys`, `user / real`, `sys / real`, and `SC_PROFILE_PHASES=1`. On Apple Silicon (`8P + 2E`, e.g., M1 Max with IDE active), default to **`RAYON_NUM_THREADS=5`** (or `5–6` on an idle host) so all simulation threads stay pinned to P-cores without spilling onto E-cores.
- **Immediate Investigation Trigger ("跑不满、变慢或内核飘高必须立刻查清解决")**: STOP and profile immediately whenever any of the following occurs:
  1. `sys / real >= 0.20` (kernel synchronization / `swtch_pri` storm),
  2. Benchmark wall-clock regresses `> 10%` versus the accepted baseline (`82.8s` for 100y / `336.4s` for 400y at `5T`),
  3. Monthly heavy phases (`plan_ai`, `planetary`, `corp_mkt`, `vic3`, `reg_rebel`) lose multi-core scaling or workers sit idle in `ps -M -o pid,%cpu,state -p <pid>`, or
  4. Late-century ordinary-day latency (`Y300–Y400`) drifts upward noticeably above `Y050–Y100`.
- **Required Diagnostic Workflow**: Run `SC_PROFILE_PHASES=1` (`StepDayPhaseTimings`) plus OS stack sampling (`sample <pid> 5 1` on macOS / `perf` on Linux) during both peacetime and combat-heavy years, identify exact microsecond/symbol hotspots, fix root causes, and re-verify `1T == 5T` bit-exact parity.
