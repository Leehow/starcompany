//! Layer-2 Policy Host trait & official base LUT cache (`06_final_design.md §2.1, §2.3`).
//!
//! - `V2LuaPolicyHost` (`#[cfg(feature = "lua-runtime")]`): single resident `SeatHost` Lua 5.4.7 VM
//!   + immutable `Arc<CompiledV2Data>` + immutable `Arc<BakedLutBank>` (L2 cache `< 650 KB`).
//! - `NullPolicyHost`: zero-Lua baseline for the P0 three-way perf benchmark (Pure Rust vs Null vs Lua).

use std::sync::{Arc, OnceLock};

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;

#[cfg(feature = "lua-runtime")]
pub use sc_v2_lua::cosmos::{
    ChosenScienceProbe, CorpScienceAiCandidate, CorpScienceAiInput, CorpScienceAiPlan,
    CosmicLawTruth, CosmosSampleRequest, CouplingEdgeTruth, DeterministicTruthOutcome,
    DomainLawTruth, MaterialTruthOffset, ObservationOutcome,
};
#[cfg(feature = "lua-runtime")]
pub use sc_v2_lua::host::{
    MonthlyNarrativeInput, SwarmDirectorDecision, SwarmDirectorInput, V2LuaRuntime,
    WildDirectorDecision, WildDirectorFactionFact, WildDirectorInput,
};

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, Default)]
pub struct MonthlyNarrativeInput {
    pub month: u32,
    pub month_roll: u32,
    pub system_count: u32,
    pub operational_planets: u32,
    pub governor_count: u32,
    pub noble_house_count: u32,
    pub corp_shipyard_bays: u32,
    pub last_monthly_event_id: Option<String>,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, Default)]
pub struct SwarmDirectorInput {
    pub enabled: bool,
    pub month: u32,
    pub stage: String,
    pub trigger_month: u32,
    pub next_trigger_month: u32,
    pub cycle_count: u32,
    pub intensity_bp: u32,
    pub active_strain_id: String,
    pub active_warship_power: i64,
    pub composite_power: i64,
    pub avg_tech_fom_bp: i64,
    pub unscaled_wave_power: i64,
    pub wave_divider: i64,
    pub recurrence_roll_bp: i64,
    pub strain_roll_bp: i64,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwarmDirectorDecision {
    None,
    ScheduleNextCycle {
        next_trigger_month: u32,
        strain_id: String,
        intensity_bp: u32,
    },
    TriggerTremors {
        strain_id: String,
    },
    TriggerRecurringTremors {
        strain_id: String,
    },
    LaunchBreach {
        strain_id: String,
        scale_bp: i64,
        archived_gene_baseline_bp: u32,
    },
    LaunchRecurringBreach {
        strain_id: String,
        scale_bp: i64,
        archived_gene_baseline_bp: u32,
    },
    UpdateScale {
        scale_bp: i64,
    },
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, Default)]
pub struct WildDirectorFactionFact {
    pub id: String,
    pub purged: bool,
    pub ready_to_launch: bool,
    pub half_slot_cost: u8,
    pub resurgence_due_month: u32,
    pub resurgence_roll_bp: i64,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, Default)]
pub struct WildDirectorInput {
    pub enabled: bool,
    pub awakened: bool,
    pub month: u32,
    pub composite_power: i64,
    pub avg_tech_fom_bp: i64,
    pub swarm_active_or_tremors: bool,
    pub max_half_slots: u8,
    pub used_half_slots: u8,
    pub rotation_queue: Vec<String>,
    pub factions: std::collections::BTreeMap<String, WildDirectorFactionFact>,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WildDirectorDecision {
    UpdatePowerScale { wild_power_scale_bp: i64 },
    ScheduleResurgence { faction_id: String, due_month: u32 },
    ExecuteResurgence { faction_id: String, wild_power_scale_bp: i64 },
    AuthorizeRotationCrusade { faction_id: String, wild_power_scale_bp: i64 },
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MaterialTruthOffset {
    pub material_id: String,
    pub delta_x1_bp: i64,
    pub delta_x2_bp: i64,
    pub mass_saving_bp: i64,
    pub thermal_limit_bp: i64,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CouplingEdgeTruth {
    pub src_domain_id: String,
    pub dst_domain_id: String,
    pub src_idx: u8,
    pub dst_idx: u8,
    pub weight_bp: i64,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DomainLawTruth {
    pub domain_id: String,
    pub topo_idx: u8,
    pub surface_family: String,
    pub low_slope_bp: i64,
    pub mid_peak_x1_bp: i64,
    pub mid_peak_x2_bp: i64,
    pub mid_gain_bp: i64,
    pub mid_width_x1_bp: i64,
    pub mid_width_x2_bp: i64,
    pub base_heat_bp: i64,
    pub high_amp_bp: i64,
    pub high_x1_bp: i64,
    pub high_x2_bp: i64,
    pub high_width_x1_bp: i64,
    pub high_width_x2_bp: i64,
    pub cliff_x1_bp: i64,
    pub cliff_severity_bp: i64,
    pub phase_x1_bp: i64,
    pub phase_x2_bp: i64,
    pub phase_width_x2_bp: i64,
    pub phase_heat_drop_bp: i64,
    pub scale_polarity: i64,
    pub material_offsets: std::collections::BTreeMap<String, MaterialTruthOffset>,
    pub certified_peak_yield_bp: i64,
    pub certified_peak_fom_bp: i64,
    pub certified_peak_instability_bp: i64,
    pub certified_peak_material_id: String,
    pub certified_peak_x1_bp: i64,
    pub certified_peak_x2_bp: i64,
    pub certified_peak_scale_bp: i64,
    pub reroll_attempts: u8,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CosmicLawTruth {
    pub cosmos_genesis_id: String,
    pub map_seed: String,
    pub domain_order: Vec<String>,
    pub domains: std::collections::BTreeMap<String, DomainLawTruth>,
    pub couplings: Vec<CouplingEdgeTruth>,
    pub gen6_domain_count: u8,
    pub reachable_gen5_path_count: u8,
    pub import_free_gen5_path_count: u8,
    pub used_safe_fallback: bool,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CosmosSampleRequest {
    pub domain_id: String,
    pub x1_bp: i64,
    pub x2_bp: i64,
    pub scale_bp: i64,
    pub material_id: String,
    #[serde(default)]
    pub u1_bp: i64,
    #[serde(default)]
    pub u2_bp: i64,
    #[serde(default)]
    pub noise_roll_bp: i64,
    #[serde(default)]
    pub noise_tier: u8,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObservationOutcome {
    pub measured_y_bp: i64,
    pub measured_heat_bp: i64,
    pub measured_instability_bp: i64,
    pub noise_tier: u8,
    pub failure_code: u8,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CorpScienceAiCandidate {
    pub id: String,
    pub domain_id: String,
    pub x1_bp: i64,
    pub x2_bp: i64,
    pub material_id: String,
    pub scale_bp: i64,
    pub pred_y_bp: i64,
    pub uncertainty_bp: i64,
    pub p_fail_est_bp: i64,
    pub p_fail_lower_bp: i64,
    #[serde(default)]
    pub is_confirmation: bool,
    #[serde(default)]
    pub is_anomaly_followup: bool,
    pub current_fom_bp: i64,
    pub ceiling_bp: i64,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CorpScienceAiInput {
    pub corp_id: u32,
    pub cash_milli: i64,
    pub cash_floor_milli: i64,
    pub probe_cost_milli: i64,
    pub month: u32,
    pub monthly_loss_budget: u32,
    pub monthly_losses_used: u32,
    #[serde(default)]
    pub focus_domains: Vec<String>,
    #[serde(default)]
    pub feedstock_cheap_domains: Vec<String>,
    #[serde(default)]
    pub patent_crowding_bp_by_domain: std::collections::BTreeMap<String, i64>,
    #[serde(default)]
    pub candidate_probes: Vec<CorpScienceAiCandidate>,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChosenScienceProbe {
    pub id: String,
    pub domain_id: String,
    pub x1_bp: i64,
    pub x2_bp: i64,
    pub material_id: String,
    pub scale_bp: i64,
    pub score: i64,
    pub survival_bp: i64,
    pub cliff_gate_bp: i64,
    pub eff_yield_bp: i64,
    pub explore_bonus_bp: i64,
}

#[cfg(not(feature = "lua-runtime"))]
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CorpScienceAiPlan {
    #[serde(default)]
    pub probes: Vec<ChosenScienceProbe>,
    #[serde(default)]
    pub recommended_focus_frontiers: Vec<String>,
}

/// Authoritative monthly-boundary policy host abstraction (`0` calls during daily hot ticks!).
pub trait PolicyHost {
    fn data(&self) -> Arc<CompiledV2Data>;
    fn luts(&self) -> Arc<BakedLutBank>;

    /// Evaluate monthly narrative events at month boundary (after `flush_month_report`).
    /// Returns triggered canonical event IDs validated against `CompiledV2Data::narrative_events`.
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

    /// Evaluate any pure-integer JSON-typed P3 domain policy script on the resident `SeatHost` VM.
    fn eval_json_policy(
        &mut self,
        _script_path: &str,
        _fn_name: &str,
        _ctx_json: &serde_json::Value,
    ) -> Result<Option<serde_json::Value>, CoreError> {
        Ok(None)
    }

    /// Run optional month-end GC sweep on the single resident VM (`< 0.2 ms`).
    fn gc_collect(&mut self) {}
}

/// Zero-Lua baseline host (returns empty events; reuses official pre-baked LUTs for fair daily comparison).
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
#[cfg(feature = "lua-runtime")]
pub struct V2LuaPolicyHost {
    runtime: V2LuaRuntime,
}

#[cfg(feature = "lua-runtime")]
impl V2LuaPolicyHost {
    pub fn compile_and_bake(data: Arc<CompiledV2Data>) -> Result<Self, CoreError> {
        let runtime = V2LuaRuntime::compile_and_bake(data)
            .map_err(|e| CoreError::InvalidAction(format!("Lua runtime bootstrap failed: {e}")))?;
        Ok(Self { runtime })
    }

    pub fn official_base() -> Result<Self, CoreError> {
        Self::compile_and_bake(CompiledV2Data::official_base())
    }
}

#[cfg(feature = "lua-runtime")]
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
        self.runtime
            .evaluate_monthly_narrative(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua monthly narrative error: {e}")))
    }

    fn evaluate_swarm_director(
        &mut self,
        input: &SwarmDirectorInput,
    ) -> Result<SwarmDirectorDecision, CoreError> {
        self.runtime
            .evaluate_swarm_director(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua swarm_director error: {e}")))
    }

    fn evaluate_wild_director(
        &mut self,
        input: &WildDirectorInput,
    ) -> Result<Vec<WildDirectorDecision>, CoreError> {
        self.runtime
            .evaluate_wild_director(input)
            .map_err(|e| CoreError::InvalidAction(format!("Lua wild_director error: {e}")))
    }

    fn evaluate_corp_science_ai(
        &mut self,
        input: &CorpScienceAiInput,
    ) -> Result<CorpScienceAiPlan, CoreError> {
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
        self.runtime
            .eval_json_policy_value(script_path, fn_name, ctx_json)
            .map(Some)
            .map_err(|e| CoreError::InvalidAction(format!("Lua policy {script_path}:{fn_name} error: {e}")))
    }

    fn gc_collect(&mut self) {
        self.runtime.gc_collect();
    }
}

static OFFICIAL_BASE_LUTS: OnceLock<Arc<BakedLutBank>> = OnceLock::new();

#[cfg(feature = "lua-runtime")]
thread_local! {
    /// Deterministic per-thread `V2LuaRuntime` cache keyed by immutable content-addressed `bundle_hash`.
    /// Lets any monthly rule, command handler, or preview endpoint execute the EXACT active mod/hot-reloaded
    /// Lua 5.4.7 scripts bound to `world.data()` with zero duplicated Rust formula fallbacks!
    static BUNDLE_LUA_RUNTIMES: std::cell::RefCell<std::collections::BTreeMap<String, V2LuaRuntime>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// Evaluate a deterministic pure-integer Lua rule/formula script against the EXACT `CompiledV2Data`
/// bundle bound to `data` (honoring all active mods & live `lua-reload` edits!).
/// Strictly NEVER call this inside daily hot loops (use `world.luts()` baked LUTs for daily loops!).
#[cfg(feature = "lua-runtime")]
pub fn eval_data_lua_policy(
    data: &Arc<CompiledV2Data>,
    script_path: &str,
    fn_name: &str,
    ctx_json: &serde_json::Value,
) -> Result<serde_json::Value, CoreError> {
    let key = data.bundle_hash.clone();
    BUNDLE_LUA_RUNTIMES.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.contains_key(&key) {
            if cache.len() >= 4 {
                if let Some(oldest) = cache.keys().next().cloned() {
                    cache.remove(&oldest);
                }
            }
            let rt = V2LuaRuntime::compile_and_bake(Arc::clone(data)).map_err(|e| {
                CoreError::InvalidAction(format!(
                    "Lua bundle runtime init failed ({script_path}:{fn_name}): {e}"
                ))
            })?;
            cache.insert(key.clone(), rt);
        }
        let rt = cache.get(&key).expect("runtime inserted above");
        rt.eval_json_policy_value(script_path, fn_name, ctx_json)
            .map_err(|e| {
                CoreError::InvalidAction(format!("Lua policy {script_path}:{fn_name} error: {e}"))
            })
    })
}

#[cfg(not(feature = "lua-runtime"))]
pub fn eval_data_lua_policy(
    _data: &Arc<CompiledV2Data>,
    script_path: &str,
    fn_name: &str,
    _ctx_json: &serde_json::Value,
) -> Result<serde_json::Value, CoreError> {
    Err(CoreError::InvalidAction(format!(
        "lua-runtime disabled; cannot evaluate {script_path}:{fn_name}"
    )))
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

/// Process-wide cached official base `Arc<BakedLutBank>` baked ONCE from `scripts/v2/formulas/daily_curves.lua`.
pub fn official_base_luts() -> Arc<BakedLutBank> {
    OFFICIAL_BASE_LUTS
        .get_or_init(|| {
            let data = CompiledV2Data::official_base();
            #[cfg(feature = "lua-runtime")]
            {
                let (bank, _) = sc_v2_lua::host::bake_luts_on_transient_truth_host(&data)
                    .expect("official_base daily_curves.lua must bake cleanly");
                bank
            }
            #[cfg(not(feature = "lua-runtime"))]
            {
                use sc_v2_data::ops::lut::{BakedLut1D, ExprNode, FormulaExprDag};
                use std::collections::BTreeMap;
                let deflect_dag = FormulaExprDag {
                    nodes: vec![
                        ExprNode::InputX,
                        ExprNode::Const { value: 30_000 },
                        ExprNode::Const { value: 10_000 },
                        ExprNode::Const { value: 1_500 },
                        ExprNode::Const { value: 300_000_000 },
                        ExprNode::Const { value: 1 },
                        ExprNode::Max { a: 0, b: 5 },
                        ExprNode::DivRound { a: 4, b: 6 },
                        ExprNode::Clamp { x: 7, lo: 3, hi: 2 },
                        ExprNode::SelectLe { lhs: 0, rhs: 1, then_v: 2, else_v: 8 },
                    ],
                    root: 9,
                };
                let market_dag = FormulaExprDag {
                    nodes: vec![
                        ExprNode::InputX,
                        ExprNode::Const { value: 5_000 },
                        ExprNode::Const { value: 20_000 },
                        ExprNode::Clamp { x: 0, lo: 1, hi: 2 },
                    ],
                    root: 3,
                };
                let combat_heavy_armor_deflect_1d = BakedLut1D::bake_from_dag(
                    "combat_heavy_armor_deflect_1d",
                    &deflect_dag,
                    0,
                    200_000,
                    1_500,
                    10_000,
                    25,
                    &[30_000],
                )
                .unwrap();
                let market_price_target_1d = BakedLut1D::bake_from_dag(
                    "market_price_target_1d",
                    &market_dag,
                    0,
                    40_000,
                    5_000,
                    20_000,
                    25,
                    &[5_000, 20_000],
                )
                .unwrap();
                Arc::new(BakedLutBank {
                    combat_heavy_armor_deflect_1d,
                    market_price_target_1d,
                    extra_1d: BTreeMap::new(),
                    extra_2d: BTreeMap::new(),
                    matrices: BTreeMap::new(),
                    bake_us: 0,
                })
            }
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
    #[cfg(feature = "lua-runtime")]
    {
        sc_v2_lua::cosmos::generate_cosmic_truth_transient(
            data,
            cosmos_genesis_id,
            map_seed,
            rng_secret,
        )
        .map_err(|e| CoreError::InvalidAction(format!("TruthHost cosmos generation failed: {e}")))
    }
    #[cfg(not(feature = "lua-runtime"))]
    {
        let _ = (data, rng_secret);
        Ok(CosmicLawTruth {
            cosmos_genesis_id: cosmos_genesis_id.to_string(),
            map_seed: map_seed.to_string(),
            domain_order: Vec::new(),
            domains: std::collections::BTreeMap::new(),
            couplings: Vec::new(),
            gen6_domain_count: 0,
            reachable_gen5_path_count: 0,
            import_free_gen5_path_count: 0,
            used_safe_fallback: true,
        })
    }
}

/// Execute ONE sanitized empirical observation sample on a transient isolated `TruthHost` VM.
/// Returns ONLY `ObservationOutcome` — ZERO hidden truth fields!
pub fn sample_cosmic_observation_transient(
    data: &CompiledV2Data,
    truth: &CosmicLawTruth,
    req: &CosmosSampleRequest,
) -> Result<ObservationOutcome, CoreError> {
    #[cfg(feature = "lua-runtime")]
    {
        sc_v2_lua::cosmos::sample_cosmic_observation_transient(data, truth, req)
            .map_err(|e| CoreError::InvalidAction(format!("TruthHost cosmos sample failed: {e}")))
    }
    #[cfg(not(feature = "lua-runtime"))]
    {
        let _ = (data, truth);
        Ok(ObservationOutcome {
            measured_y_bp: 10_000,
            measured_heat_bp: 10_000,
            measured_instability_bp: 200,
            noise_tier: req.noise_tier,
            failure_code: 0,
        })
    }
}

/// Execute a batch of sanitized empirical observation samples on ONE transient isolated `TruthHost` VM
/// (strictly zero shared state with `SeatHost`, dropped immediately after returning).
pub fn sample_cosmic_observations_batch_transient(
    data: &CompiledV2Data,
    truth: &CosmicLawTruth,
    reqs: &[CosmosSampleRequest],
) -> Result<Vec<ObservationOutcome>, CoreError> {
    if reqs.is_empty() {
        return Ok(Vec::new());
    }
    #[cfg(feature = "lua-runtime")]
    {
        let batch = sc_v2_lua::cosmos::TransientTruthBatch::for_eval_only(data).map_err(|e| {
            CoreError::InvalidAction(format!("TruthHost batch bootstrap failed: {e}"))
        })?;
        batch
            .sample_cosmic_observations_batch(truth, reqs)
            .map_err(|e| CoreError::InvalidAction(format!("TruthHost batch sample failed: {e}")))
    }
    #[cfg(not(feature = "lua-runtime"))]
    {
        let _ = (data, truth);
        Ok(reqs
            .iter()
            .map(|r| ObservationOutcome {
                measured_y_bp: 10_000,
                measured_heat_bp: 10_000,
                measured_instability_bp: 200,
                noise_tier: r.noise_tier,
                failure_code: 0,
            })
            .collect())
    }
}
