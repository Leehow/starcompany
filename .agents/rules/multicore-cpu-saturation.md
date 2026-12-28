---
trigger: always_on
description: "Mandatory multi-core CPU saturation check: measure real core utilization on benchmarks/workloads, and whenever CPU cores are under-utilized, sys kernel spin spikes, or wall-clock regresses, immediately profile and parallelize serial bottlenecks."
---

# Mandatory Multi-Core CPU Saturation & Bottleneck Investigation Rule

Never accept single-core / low-CPU execution on multi-entity simulation workloads when multiple independent polities, corporations, nobles, governors, planets, regional shipyards, fleets, or ships exist.

1. **Always Measure Real Multi-Core Utilization on Benchmarks**:
   - Run benchmarks under `/usr/bin/time -p` (recording `real`, `user`, `sys`, `user / real`, and `sys / real`) and/or inspect live per-thread CPU usage (`ps -M -o pid,%cpu,state -p <pid>`).
   - **Hybrid-Core Thread Budget (`P-cores only`)**: On Apple Silicon (`8P + 2E`, e.g. M1 Max) when interactive IDE/daemon processes share 1–2 P-cores, set `RAYON_NUM_THREADS=6` (`P_cores - 2`, or `6–8` on an idle headless host) so Rayon workers never spill onto slower E-cores and drag P-core workers into `swtch_pri` barrier spin (`sys / real` MUST stay `< 0.20`).

2. **Mandatory Investigation Trigger ("跑不满 CPU 必须查清根因并解决")**:
   - Whenever `user / real` shows low multi-core utilization (main thread near 100% while Rayon workers sit mostly idle), `sys / real >= 0.20` (kernel `swtch_pri` / `ulock_wake` storm), or wall-clock speed regresses (`> 15%`):
   - **STOP and diagnose immediately**—never hand-wave or ship a single-core bottleneck:
     1. Run `SC_PROFILE_PHASES=1` (`StepDayPhaseTimings`) and OS call-stack sampling (`sample <pid> 5 1` on macOS / `perf` on Linux) across **both early years and combat-heavy mid-game (`Years 13–25+`)** to pinpoint exact per-phase microseconds and top call-stack hotspots.
     2. Check for accidental single-thread heap/tree deep clones or per-call string allocations (e.g., cloning `BakedLutBank`, `CompiledV2Data`, `WorldV2`, `Ledger`, or calling `serde_json::Value::pointer` / `String::clone` inside daily entity loops instead of `&T`, `Arc::clone`, `DerivedRules`, and `fast_json_pointer`).
     3. Audit `PAR_*_THRESHOLD` / `.len() >= N` guards and `.with_max_len(1)` grain sizes:
        - Heavy per-entity phases (`>= 50 µs` total work, e.g., per-polity economy/market/logistics, active multi-system battles/boardings, monthly thread-local Lua policy/AI batches) MUST parallelize at real game cardinalities (`>= 2..7` entities) with `.with_max_len(1)` so skewed entities cannot straggle one thread.
        - Ultra-tiny sub-20 µs daily scan loops MUST stay sequential or use amortized thresholds (`>= 128..256` items) so Rayon wakeup latency does not exceed useful work.
     4. Parallelize serial daily and monthly bottlenecks across independent entities using **Coarse-Grained Parallel Read-Gather (`&WorldV2` + baked LUTs in daily ticks, or thread-local `V2LuaRuntime` via `PolicyHost::supports_parallel_data_lua` in monthly ticks) → Deterministic Sorted ID Commit** on the main thread.

3. **Bit-Exact Multi-Core Parity Gate**:
   - Every parallel optimization MUST preserve `100%` bit-exact simulation state parity between `RAYON_NUM_THREADS=1` and multi-thread (`RAYON_NUM_THREADS=6` / `8`) plus `DailyLuaCalls == 0` and zero SFC / `OriginCohort` drift.
