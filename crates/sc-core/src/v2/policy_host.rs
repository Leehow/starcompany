//! Layer-2 Policy Host trait & official base LUT cache (`06_final_design.md §2.1, §2.3`).
//!
//! - `V2LuaPolicyHost`: single resident `SeatHost` Lua 5.4.7 VM (`32 MiB` cap)
//!   + immutable `Arc<CompiledV2Data>` + immutable `Arc<BakedLutBank>` (L2 cache `< 650 KB`).
//! - `NullPolicyHost`: zero-Lua benchmark harness reusing pre-baked LUTs for daily-tick isolation tests.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;

thread_local! {
    static THREAD_DAILY_LUA_COUNTER: std::cell::RefCell<Option<Arc<AtomicU64>>> =
        const { std::cell::RefCell::new(None) };
}

static TRACE_DAILY_LUA_ENABLED: OnceLock<bool> = OnceLock::new();

#[inline]
fn trace_daily_lua_enabled() -> bool {
    *TRACE_DAILY_LUA_ENABLED.get_or_init(|| std::env::var_os("SC_TRACE_DAILY_LUA").is_some())
}

/// Scoped token propagating an active daily-simulation Lua-call counter into child Rayon closures
/// without ever cross-talking across concurrent `WorldV2` instances or parallel `cargo test` threads.
#[derive(Clone, Default)]
pub(crate) struct DailyPhaseToken(Option<Arc<AtomicU64>>);

impl DailyPhaseToken {
    #[inline]
    pub(crate) fn capture() -> Self {
        Self(THREAD_DAILY_LUA_COUNTER.with(|c| c.borrow().clone()))
    }

    #[inline]
    pub(crate) fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        let needs_swap = self.0.is_some()
            || THREAD_DAILY_LUA_COUNTER.with(|c| c.borrow().is_some());
        if !needs_swap {
            return f();
        }
        let prev = THREAD_DAILY_LUA_COUNTER
            .with(|c| std::mem::replace(&mut *c.borrow_mut(), self.0.clone()));
        struct RestoreGuard(Option<Arc<AtomicU64>>);
        impl Drop for RestoreGuard {
            fn drop(&mut self) {
                let prev = self.0.take();
                THREAD_DAILY_LUA_COUNTER.with(|c| {
                    *c.borrow_mut() = prev;
                });
            }
        }
        let _guard = RestoreGuard(prev);
        f()
    }

    /// Suspend the active daily-phase Lua counter on the calling thread while it drives a
    /// Rayon `par_iter`/`join` (so Rayon work-stealing of concurrent rooms' or tests' monthly
    /// tasks on this thread is never misattributed to this world's `daily_lua_calls`), while
    /// every spawned daily task re-arms the counter via `self.run(...)`.
    #[inline]
    pub(crate) fn suspend_during<R>(&self, f: impl FnOnce() -> R) -> R {
        if self.0.is_none() {
            return f();
        }
        let prev = THREAD_DAILY_LUA_COUNTER.with(|c| c.borrow_mut().take());
        struct RestoreGuard(Option<Arc<AtomicU64>>);
        impl Drop for RestoreGuard {
            fn drop(&mut self) {
                let prev = self.0.take();
                THREAD_DAILY_LUA_COUNTER.with(|c| {
                    *c.borrow_mut() = prev;
                });
            }
        }
        let _guard = RestoreGuard(prev);
        f()
    }
}

/// Returns `true` whenever the current thread (or a Rayon worker spawned via `DailyPhaseToken`)
/// is executing inside `step_day_v2_inner` daily phases (Steps 1–5, before the monthly boundary).
#[inline]
pub fn is_in_daily_sim_phase() -> bool {
    THREAD_DAILY_LUA_COUNTER.with(|c| c.borrow().is_some())
}

/// Record any live Lua VM entry (`SeatHost`, thread-local `BUNDLE_LUA_RUNTIMES`, or transient `TruthHost`)
/// occurring while inside `run_in_daily_sim_phase` — covering BOTH the step thread and child Rayon workers!
#[inline]
pub(crate) fn record_live_lua_vm_call(label: &str) {
    let hit_local = THREAD_DAILY_LUA_COUNTER.with(|c| {
        if let Some(counter) = c.borrow().as_ref() {
            counter.fetch_add(1, Ordering::Relaxed);
            true
        } else {
            false
        }
    });
    if hit_local && trace_daily_lua_enabled() {
        eprintln!("[DAILY-LUA-CROSSING] {label}");
    }
}

struct DailyPhaseScopeGuard {
    prev_local: Option<Arc<AtomicU64>>,
    counter: Arc<AtomicU64>,
}

impl Drop for DailyPhaseScopeGuard {
    fn drop(&mut self) {
        let prev = self.prev_local.take();
        THREAD_DAILY_LUA_COUNTER.with(|c| {
            *c.borrow_mut() = prev;
        });
    }
}

/// Execute `f` inside an instrumented daily-simulation scope and return `(result, live_lua_vm_calls)`.
pub(crate) fn run_in_daily_sim_phase<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let counter = Arc::new(AtomicU64::new(0));
    let prev_local = THREAD_DAILY_LUA_COUNTER.with(|c| c.borrow_mut().replace(Arc::clone(&counter)));
    let scope_guard = DailyPhaseScopeGuard {
        prev_local,
        counter: Arc::clone(&counter),
    };
    let res = f();
    let count = scope_guard.counter.load(Ordering::Relaxed);
    drop(scope_guard);
    (res, count)
}

pub use sc_v2_lua::cosmos::{
    ChosenScienceProbe, CorpScienceAiCandidate, CorpScienceAiInput, CorpScienceAiPlan,
    CosmicLawTruth, CosmosSampleRequest, CouplingEdgeTruth, DeterministicTruthOutcome,
    DomainLawTruth, MaterialTruthOffset, ObservationOutcome,
};
pub use sc_v2_lua::host::{
    MonthlyNarrativeInput, SwarmDirectorDecision, SwarmDirectorInput, V2LuaRuntime,
    WildDirectorDecision, WildDirectorFactionFact, WildDirectorInput,
};

/// Authoritative monthly-boundary & command/preview policy host abstraction (`0` calls during daily hot ticks!).
pub trait PolicyHost {
    fn data(&self) -> Arc<CompiledV2Data>;
    fn luts(&self) -> Arc<BakedLutBank>;

    /// Evaluate monthly narrative events at month boundary (after `flush_month_report`).
    fn evaluate_monthly_narrative(
        &mut self,
        input: &MonthlyNarrativeInput,
    ) -> Result<Vec<String>, CoreError>;

    /// Evaluate Void Bio-Swarm recurring crisis director (`scripts/v2/directors/swarm_director.lua`, Slot 9b).
    fn evaluate_swarm_director(
        &mut self,
        input: &SwarmDirectorInput,
    ) -> Result<SwarmDirectorDecision, CoreError>;

    /// Evaluate Four Wild Factions rotating minor-crisis director (`scripts/v2/directors/wild_director.lua`, Slot 11b).
    fn evaluate_wild_director(
        &mut self,
        input: &WildDirectorInput,
    ) -> Result<Vec<WildDirectorDecision>, CoreError>;

    /// Evaluate monthly MegaCorp cognitive science probe & frontier selection (`scripts/v2/ai/corp_science_ai.lua`).
    fn evaluate_corp_science_ai(
        &mut self,
        input: &CorpScienceAiInput,
    ) -> Result<CorpScienceAiPlan, CoreError>;

    /// Evaluate any pure-integer JSON-typed domain policy script on the resident `SeatHost` VM.
    fn eval_json_policy(
        &mut self,
        _script_path: &str,
        _fn_name: &str,
        _ctx_json: &serde_json::Value,
    ) -> Result<Option<serde_json::Value>, CoreError> {
        Ok(None)
    }

    /// Whether pure-read `eval_json_policy` calls against `self.data()` may be evaluated
    /// concurrently across Rayon worker threads via `eval_data_lua_policy`.
    fn supports_parallel_data_lua(&self) -> bool {
        false
    }

    /// Run optional month-end GC sweep on the single resident VM (`< 0.2 ms`).
    fn gc_collect(&mut self) {}
}

/// Zero-Lua benchmark host (returns empty monthly decisions; reuses pre-baked LUTs for daily comparison).
pub struct NullPolicyHost {
    data: Arc<CompiledV2Data>,
    luts: Arc<BakedLutBank>,
}

impl NullPolicyHost {
    pub fn official_base() -> Self {
        let data = CompiledV2Data::official_base();
        let luts = official_base_luts();
        Self { data, luts }
    }

    pub fn new(data: Arc<CompiledV2Data>, luts: Arc<BakedLutBank>) -> Self {
        Self { data, luts }
    }
}

impl PolicyHost for NullPolicyHost {
    fn data(&self) -> Arc<CompiledV2Data> {
        self.data.clone()
    }

    fn luts(&self) -> Arc<BakedLutBank> {
        self.luts.clone()
    }

    fn evaluate_monthly_narrative(
        &mut self,
        _input: &MonthlyNarrativeInput,
    ) -> Result<Vec<String>, CoreError> {
        Ok(Vec::new())
    }

    fn evaluate_swarm_director(
        &mut self,
        _input: &SwarmDirectorInput,
    ) -> Result<SwarmDirectorDecision, CoreError> {
        Ok(SwarmDirectorDecision::None)
    }

    fn evaluate_wild_director(
        &mut self,
        _input: &WildDirectorInput,
    ) -> Result<Vec<WildDirectorDecision>, CoreError> {
        Ok(Vec::new())
    }

    fn evaluate_corp_science_ai(
        &mut self,
        _input: &CorpScienceAiInput,
    ) -> Result<CorpScienceAiPlan, CoreError> {
        Ok(CorpScienceAiPlan::default())
    }
}

/// Production Lua 5.4.7 policy host backed by a single resident `SeatHost` VM (`32 MiB` cap).
pub struct V2LuaPolicyHost {
    runtime: V2LuaRuntime,
}

impl V2LuaPolicyHost {
    pub fn compile_and_bake(data: Arc<CompiledV2Data>) -> Result<Self, CoreError> {
        let runtime = V2LuaRuntime::compile_and_bake(data)
            .map_err(|e| CoreError::InvalidAction(format!("Lua runtime bootstrap failed: {e}")))?;
        Ok(Self { runtime })
    }

    pub fn from_compiled_with_luts(
        data: Arc<CompiledV2Data>,
        luts: Arc<BakedLutBank>,
    ) -> Result<Self, CoreError> {
        let runtime = V2LuaRuntime::from_compiled_with_luts(data, luts)
            .map_err(|e| CoreError::InvalidAction(format!("Lua runtime bootstrap failed: {e}")))?;
        Ok(Self { runtime })
    }

    pub fn official_base() -> Result<Self, CoreError> {
        Self::from_compiled_with_luts(CompiledV2Data::official_base(), official_base_luts())
    }
}

impl PolicyHost for V2LuaPolicyHost {
    fn data(&self) -> Arc<CompiledV2Data> {
        self.runtime.data()
    }

    fn luts(&self) -> Arc<BakedLutBank> {
        self.runtime.luts()
    }

    fn evaluate_monthly_narrative(
        &mut self,
        input: &MonthlyNarrativeInput,
    ) -> Result<Vec<String>, CoreError> {
        record_live_lua_vm_call("SeatHost::evaluate_monthly_narrative");
        self.runtime
            .evaluate_monthly_narrative(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua monthly narrative error: {e}")))
    }

    fn evaluate_swarm_director(
        &mut self,
        input: &SwarmDirectorInput,
    ) -> Result<SwarmDirectorDecision, CoreError> {
        record_live_lua_vm_call("SeatHost::evaluate_swarm_director");
        self.runtime
            .evaluate_swarm_director(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua swarm_director error: {e}")))
    }

    fn evaluate_wild_director(
        &mut self,
        input: &WildDirectorInput,
    ) -> Result<Vec<WildDirectorDecision>, CoreError> {
        record_live_lua_vm_call("SeatHost::evaluate_wild_director");
        self.runtime
            .evaluate_wild_director(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua wild_director error: {e}")))
    }

    fn evaluate_corp_science_ai(
        &mut self,
        input: &CorpScienceAiInput,
    ) -> Result<CorpScienceAiPlan, CoreError> {
        record_live_lua_vm_call("SeatHost::evaluate_corp_science_ai");
        self.runtime
            .evaluate_corp_science_ai(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua corp_science_ai error: {e}")))
    }

    fn eval_json_policy(
        &mut self,
        script_path: &str,
        fn_name: &str,
        ctx_json: &serde_json::Value,
    ) -> Result<Option<serde_json::Value>, CoreError> {
        record_live_lua_vm_call(&format!("{script_path}:{fn_name}"));
        self.runtime
            .eval_json_policy_value(script_path, fn_name, ctx_json)
            .map(Some)
            .map_err(|e| CoreError::InvalidAction(format!("Lua policy {script_path}:{fn_name} error: {e}")))
    }

    fn supports_parallel_data_lua(&self) -> bool {
        true
    }

    fn gc_collect(&mut self) {
        self.runtime.gc_collect();
    }
}

/// One per-thread entry per derived rule type. The weak references keep the
/// identities unique without retaining obsolete worlds or their bundles.
pub(super) struct DerivedRules<T> {
    data: std::sync::Weak<CompiledV2Data>,
    luts: std::sync::Weak<BakedLutBank>,
    rules: Arc<T>,
}

impl<T> DerivedRules<T> {
    pub(super) fn load(
        cached: &std::cell::RefCell<Option<Self>>,
        world: &crate::v2::types::WorldV2,
        build: impl FnOnce(&CompiledV2Data, Option<&BakedLutBank>) -> T,
    ) -> Arc<T> {
        let (Some(data), Some(luts)) = (&world.runtime_data, &world.runtime_luts) else {
            return Arc::new(build(world.data(), world.try_luts()));
        };
        if let Some(old) = cached.borrow().as_ref() {
            if old.data.as_ptr() == Arc::as_ptr(data) && old.luts.as_ptr() == Arc::as_ptr(luts) {
                return old.rules.clone();
            }
        }
        let rules = Arc::new(build(data, Some(luts)));
        cached.replace(Some(Self {
            data: Arc::downgrade(data),
            luts: Arc::downgrade(luts),
            rules: rules.clone(),
        }));
        rules
    }
}

static OFFICIAL_BASE_LUTS: OnceLock<Arc<BakedLutBank>> = OnceLock::new();

thread_local! {
    /// Deterministic per-thread `V2LuaRuntime` cache keyed by immutable content-addressed `bundle_hash`.
    static BUNDLE_LUA_RUNTIMES: std::cell::RefCell<std::collections::BTreeMap<String, V2LuaRuntime>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

#[cfg(test)]
thread_local! {
    static POLICY_CALLS: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn trace_policy_calls(run: impl FnOnce()) -> Vec<String> {
    POLICY_CALLS.with(|c| *c.borrow_mut() = Some(Vec::new()));
    run();
    POLICY_CALLS.with(|c| c.take().unwrap())
}

/// Evaluate a deterministic pure-integer Lua rule/formula script against the EXACT `CompiledV2Data`
/// bundle bound to `data` (honoring all active mods & live `lua-reload` edits!).
/// Strictly NEVER call this inside daily hot loops (use `world.luts()` baked LUTs/baked_rules for daily loops!).
pub fn eval_data_lua_policy(
    data: &Arc<CompiledV2Data>,
    script_path: &str,
    fn_name: &str,
    ctx_json: &serde_json::Value,
) -> Result<serde_json::Value, CoreError> {
    record_live_lua_vm_call(&format!("{script_path}:{fn_name}"));
    #[cfg(test)]
    POLICY_CALLS.with(|c| {
        if let Some(trace) = c.borrow_mut().as_mut() {
            trace.push(format!("{script_path}:{fn_name}"));
        }
    });
    let key = data.bundle_hash.as_str();
    BUNDLE_LUA_RUNTIMES.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.contains_key(key) {
            if cache.len() >= 4 {
                if let Some(oldest) = cache.keys().next().cloned() {
                    cache.remove(&oldest);
                }
            }
            let rt = if key == CompiledV2Data::official_base().bundle_hash.as_str() {
                V2LuaRuntime::from_compiled_with_luts(Arc::clone(data), official_base_luts())
            } else {
                V2LuaRuntime::compile_and_bake(Arc::clone(data))
            }
            .map_err(|e| {
                CoreError::InvalidAction(format!(
                    "Lua bundle runtime init failed ({script_path}:{fn_name}): {e}"
                ))
            })?;
            cache.insert(key.to_owned(), rt);
        }
        let rt = cache.get(key).expect("runtime inserted above");
        rt.eval_json_policy_value(script_path, fn_name, ctx_json)
            .map_err(|e| {
                CoreError::InvalidAction(format!("Lua policy {script_path}:{fn_name} error: {e}"))
            })
    })
}

/// Convenience wrapper evaluating a Lua rule/formula script bound to `world.data_arc()`.
pub fn eval_world_lua_policy(
    world: &crate::v2::types::WorldV2,
    script_path: &str,
    fn_name: &str,
    ctx_json: &serde_json::Value,
) -> Result<serde_json::Value, CoreError> {
    eval_data_lua_policy(&world.data_arc(), script_path, fn_name, ctx_json)
}

/// Non-initializing check returning `Some(Arc<BakedLutBank>)` only if `OFFICIAL_BASE_LUTS`
/// has already been baked in this process (never triggers a lazy `TruthHost` bake!).
#[inline]
pub fn try_official_base_luts() -> Option<Arc<BakedLutBank>> {
    OFFICIAL_BASE_LUTS.get().cloned()
}

/// Process-wide cached official base `Arc<BakedLutBank>` baked ONCE from `scripts/v2/formulas/daily_curves.lua`
/// and `scripts/v2/formulas/baked_rules.lua`.
pub fn official_base_luts() -> Arc<BakedLutBank> {
    OFFICIAL_BASE_LUTS
        .get_or_init(|| {
            record_live_lua_vm_call("TruthHost::bake_official_base_luts");
            let data = CompiledV2Data::official_base();
            let (bank, _) = sc_v2_lua::host::bake_luts_on_transient_truth_host(&data)
                .expect("official_base daily_curves.lua & baked_rules.lua must bake cleanly");
            bank
        })
        .clone()
}

/// Generate a per-game hidden `CosmicLawTruth` on a transient isolated `TruthHost` VM.
/// Bound strictly to immutable `cosmos_genesis_id` (NEVER changed on `lua-reload`).
pub fn generate_cosmic_truth_transient(
    data: &CompiledV2Data,
    cosmos_genesis_id: &str,
    map_seed: &str,
    rng_secret: &str,
) -> Result<CosmicLawTruth, CoreError> {
    record_live_lua_vm_call("TruthHost::generate_cosmic_truth_transient");
    sc_v2_lua::cosmos::generate_cosmic_truth_transient(
        data,
        cosmos_genesis_id,
        map_seed,
        rng_secret,
    )
    .map_err(|e| CoreError::InvalidAction(format!("TruthHost cosmos generation failed: {e}")))
}

/// Execute ONE sanitized empirical observation sample on a transient isolated `TruthHost` VM.
pub fn sample_cosmic_observation_transient(
    data: &CompiledV2Data,
    truth: &CosmicLawTruth,
    req: &CosmosSampleRequest,
) -> Result<ObservationOutcome, CoreError> {
    record_live_lua_vm_call("TruthHost::sample_cosmic_observation_transient");
    sc_v2_lua::cosmos::sample_cosmic_observation_transient(data, truth, req)
        .map_err(|e| CoreError::InvalidAction(format!("TruthHost cosmos sample failed: {e}")))
}

/// Execute a batch of sanitized empirical observation samples on ONE transient isolated `TruthHost` VM.
pub fn sample_cosmic_observations_batch_transient(
    data: &CompiledV2Data,
    truth: &CosmicLawTruth,
    reqs: &[CosmosSampleRequest],
) -> Result<Vec<ObservationOutcome>, CoreError> {
    if reqs.is_empty() {
        return Ok(Vec::new());
    }
    record_live_lua_vm_call("TruthHost::sample_cosmic_observations_batch_transient");
    let batch = sc_v2_lua::cosmos::TransientTruthBatch::for_eval_only(data).map_err(|e| {
        CoreError::InvalidAction(format!("TruthHost batch bootstrap failed: {e}"))
    })?;
    batch
        .sample_cosmic_observations_batch(truth, reqs)
        .map_err(|e| CoreError::InvalidAction(format!("TruthHost batch sample failed: {e}")))
}

#[cfg(test)]
mod daily_counter_tests {
    use super::*;
    use rayon::prelude::*;

    #[test]
    fn daily_sim_phase_counter_catches_direct_and_rayon_worker_lua_calls() {
        let data = CompiledV2Data::official_base();
        let _ = official_base_luts();
        assert!(try_official_base_luts().is_some());
        let ((), calls) = run_in_daily_sim_phase(|| {
            assert!(is_in_daily_sim_phase());
            let _ = eval_data_lua_policy(
                &data,
                "ui/tutorials_and_keyframes.lua",
                "classify_tutorial_command",
                &serde_json::json!({ "seat_role": "lord", "cmd_kind": "move_fleet" }),
            )
            .unwrap();
            // Simulate a stolen monthly task (`DailyPhaseToken::default()` has `None`) running on
            // a worker currently inside another room's `run_in_daily_sim_phase`: counting must be
            // suspended during the nested monthly closure and cleanly restored afterwards.
            DailyPhaseToken::default().run(|| {
                assert!(!is_in_daily_sim_phase());
                let _ = eval_data_lua_policy(
                    &data,
                    "ui/tutorials_and_keyframes.lua",
                    "classify_tutorial_command",
                    &serde_json::json!({ "seat_role": "lord", "cmd_kind": "move_fleet" }),
                )
                .unwrap();
            });
            assert!(is_in_daily_sim_phase());
            let daily_tok = DailyPhaseToken::capture();
            let items = [1u8, 2u8];
            items.par_iter().for_each(|_| {
                daily_tok.run(|| {
                    assert!(is_in_daily_sim_phase());
                    let _ = eval_data_lua_policy(
                        &data,
                        "ui/tutorials_and_keyframes.lua",
                        "classify_tutorial_command",
                        &serde_json::json!({ "seat_role": "corp", "cmd_kind": "save_blueprint" }),
                    )
                    .unwrap();
                });
            });
        });
        assert!(!is_in_daily_sim_phase());
        assert_eq!(calls, 3, "Must count 1 direct + 2 Rayon worker Lua VM crossings");
    }
}
