//! Transient `TruthHost` Procedural Cosmos Generation, Sanitized Sampling, and
//! Resident `SeatHost` Corp Science AI Contracts (`06_final_design.md §2, §3, §4.3`).
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point structs (`i64`, `u8`, `u32`), ZERO `f32`/`f64`, ZERO `HashMap`/`HashSet`.
//! - `TruthHost` runs strictly on a transient VM isolated from `SeatHost` (zero shared tables/closures/RNG).
//! - `sample_cosmic_observation*` returns ONLY sanitized `ObservationOutcome` (zero hidden truth leakage).
//! - Low-energy (`x1_bp <= 6_000`) observations have mathematically 0-bit dependence on high-energy truth fields.

use std::collections::BTreeMap;

use mlua::{Function, Lua, Table, Value};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use sc_v2_data::types::CompiledV2Data;

use crate::sandbox::{
    compile_and_verify_chunk, create_hardened_v2_lua, eval_verified_chunk, from_lua_value,
    GasController, DEFAULT_HOOK_GAS_INSTRUCTIONS, DEFAULT_VM_MEMORY_LIMIT_BYTES,
};
use crate::LuaHostError;

pub const COSMOS_GENERATE_SCRIPT: &str = "cosmos/generate.lua";
pub const COSMOS_EVAL_SCRIPT: &str = "cosmos/eval.lua";
pub const CORP_SCIENCE_AI_SCRIPT: &str = "ai/corp_science_ai.lua";

/// Bounded deterministic gas budget for one-shot procedural cosmos synthesis (up to 16 rerolls).
pub const COSMOS_GEN_GAS_INSTRUCTIONS: u64 = 2_500_000;

/// Per-material coordinate warp & thermal/mass envelope inside one physical domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialTruthOffset {
    pub material_id: String,
    pub delta_x1_bp: i64,
    pub delta_x2_bp: i64,
    pub mass_saving_bp: i64,
    pub thermal_limit_bp: i64,
}

/// Directed acyclic cross-domain coupling edge (`src_idx < dst_idx`, max 2 incoming per domain).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouplingEdgeTruth {
    pub src_domain_id: String,
    pub dst_domain_id: String,
    pub src_idx: u8,
    pub dst_idx: u8,
    /// Synergy `+1800..=+3600 bp` or antagonism `-2800..=-1200 bp`.
    pub weight_bp: i64,
}

/// Hidden procedural physics truth for one of the 6 canonical domains.
///
/// Phase-zone isolation invariant:
/// - `x1_bp <= 6_000` depends ONLY on `low_slope_bp`, `mid_*`, and `base_heat_bp`.
/// - `high_*`, `cliff_*`, `phase_*`, `scale_polarity`, `surface_family`, and `couplings`
///   have identically zero effect for all `x1_bp <= 6_000`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub material_offsets: BTreeMap<String, MaterialTruthOffset>,
    pub certified_peak_yield_bp: i64,
    pub certified_peak_fom_bp: i64,
    pub certified_peak_instability_bp: i64,
    pub certified_peak_material_id: String,
    pub certified_peak_x1_bp: i64,
    pub certified_peak_x2_bp: i64,
    pub certified_peak_scale_bp: i64,
    pub reroll_attempts: u8,
}

/// Complete hidden procedural cosmos truth generated once per game from immutable `cosmos_genesis_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CosmicLawTruth {
    pub cosmos_genesis_id: String,
    pub map_seed: String,
    pub domain_order: Vec<String>,
    pub domains: BTreeMap<String, DomainLawTruth>,
    pub couplings: Vec<CouplingEdgeTruth>,
    pub gen6_domain_count: u8,
    pub reachable_gen5_path_count: u8,
    pub import_free_gen5_path_count: u8,
    pub used_safe_fallback: bool,
}

/// Sample probe request passed into `scripts/v2/cosmos/eval.lua`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// Strictly sanitized empirical observation returned by `TruthHost` — ZERO hidden truth fields!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationOutcome {
    pub measured_y_bp: i64,
    pub measured_heat_bp: i64,
    pub measured_instability_bp: i64,
    pub noise_tier: u8,
    pub failure_code: u8,
}

/// Zero-noise deterministic truth output strictly for `TruthHost` certification & generator verification
/// (NEVER returned to `SeatView`!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeterministicTruthOutcome {
    pub measured_y_bp: i64,
    pub measured_heat_bp: i64,
    pub measured_instability_bp: i64,
    pub noise_tier: u8,
    pub failure_code: u8,
    pub fom_bp: i64,
}

/// Single candidate experiment probe scored by `scripts/v2/ai/corp_science_ai.lua`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// Monthly read-only cognitive input passed to `scripts/v2/ai/corp_science_ai.lua` on `SeatHost`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    pub patent_crowding_bp_by_domain: BTreeMap<String, i64>,
    #[serde(default)]
    pub candidate_probes: Vec<CorpScienceAiCandidate>,
}

/// Selected science probe emitted by `scripts/v2/ai/corp_science_ai.lua`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// Monthly research probe & frontier recommendation returned by `scripts/v2/ai/corp_science_ai.lua`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpScienceAiPlan {
    #[serde(default)]
    pub probes: Vec<ChosenScienceProbe>,
    #[serde(default)]
    pub recommended_focus_frontiers: Vec<String>,
}

/// Convert `CosmicLawTruth` into a pure-integer Lua table (zero float conversion risk).
pub(crate) fn cosmic_truth_to_lua_table(
    lua: &Lua,
    truth: &CosmicLawTruth,
) -> Result<Table, LuaHostError> {
    let root = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    root.set("cosmos_genesis_id", truth.cosmos_genesis_id.as_str())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    root.set("map_seed", truth.map_seed.as_str())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let order_tbl = lua
        .create_table_with_capacity(truth.domain_order.len(), 0)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (i, d) in truth.domain_order.iter().enumerate() {
        order_tbl
            .raw_set((i + 1) as i64, d.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    root.set("domain_order", order_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let doms_tbl = lua
        .create_table_with_capacity(0, truth.domains.len())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (did, d) in &truth.domains {
        let dt = lua
            .create_table()
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("domain_id", d.domain_id.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("topo_idx", i64::from(d.topo_idx))
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("surface_family", d.surface_family.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("low_slope_bp", d.low_slope_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("mid_peak_x1_bp", d.mid_peak_x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("mid_peak_x2_bp", d.mid_peak_x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("mid_gain_bp", d.mid_gain_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("mid_width_x1_bp", d.mid_width_x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("mid_width_x2_bp", d.mid_width_x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("base_heat_bp", d.base_heat_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("high_amp_bp", d.high_amp_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("high_x1_bp", d.high_x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("high_x2_bp", d.high_x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("high_width_x1_bp", d.high_width_x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("high_width_x2_bp", d.high_width_x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("cliff_x1_bp", d.cliff_x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("cliff_severity_bp", d.cliff_severity_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("phase_x1_bp", d.phase_x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("phase_x2_bp", d.phase_x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("phase_width_x2_bp", d.phase_width_x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("phase_heat_drop_bp", d.phase_heat_drop_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        dt.set("scale_polarity", d.scale_polarity)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;

        let mats_tbl = lua
            .create_table_with_capacity(0, d.material_offsets.len())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        for (mid, m) in &d.material_offsets {
            let mt = lua
                .create_table()
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            mt.set("material_id", m.material_id.as_str())
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            mt.set("delta_x1_bp", m.delta_x1_bp)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            mt.set("delta_x2_bp", m.delta_x2_bp)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            mt.set("mass_saving_bp", m.mass_saving_bp)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            mt.set("thermal_limit_bp", m.thermal_limit_bp)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            mats_tbl
                .set(mid.as_str(), mt)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        }
        dt.set("material_offsets", mats_tbl)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;

        doms_tbl
            .set(did.as_str(), dt)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    root.set("domains", doms_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let edges_tbl = lua
        .create_table_with_capacity(truth.couplings.len(), 0)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (i, e) in truth.couplings.iter().enumerate() {
        let et = lua
            .create_table()
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
        et.set("src_domain_id", e.src_domain_id.as_str())
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
        et.set("dst_domain_id", e.dst_domain_id.as_str())
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
        et.set("src_idx", i64::from(e.src_idx))
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
        et.set("dst_idx", i64::from(e.dst_idx))
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
        et.set("weight_bp", e.weight_bp)
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
        edges_tbl
            .raw_set((i + 1) as i64, et)
            .map_err(|err| LuaHostError::Lua(err.to_string()))?;
    }
    root.set("couplings", edges_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    Ok(root)
}

pub(crate) fn sample_req_to_lua_table(
    lua: &Lua,
    req: &CosmosSampleRequest,
) -> Result<Table, LuaHostError> {
    let t = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("domain_id", req.domain_id.as_str())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("x1_bp", req.x1_bp)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("x2_bp", req.x2_bp)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("scale_bp", req.scale_bp)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("material_id", req.material_id.as_str())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("u1_bp", req.u1_bp)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("u2_bp", req.u2_bp)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("noise_roll_bp", req.noise_roll_bp)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("noise_tier", i64::from(req.noise_tier))
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    Ok(t)
}

pub(crate) fn science_ai_input_to_lua_table(
    lua: &Lua,
    input: &CorpScienceAiInput,
) -> Result<Table, LuaHostError> {
    let t = lua
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("corp_id", i64::from(input.corp_id))
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("cash_milli", input.cash_milli)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("cash_floor_milli", input.cash_floor_milli)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("probe_cost_milli", input.probe_cost_milli)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("month", i64::from(input.month))
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("monthly_loss_budget", i64::from(input.monthly_loss_budget))
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    t.set("monthly_losses_used", i64::from(input.monthly_losses_used))
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let focus_tbl = lua
        .create_table_with_capacity(input.focus_domains.len(), 0)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (i, d) in input.focus_domains.iter().enumerate() {
        focus_tbl
            .raw_set((i + 1) as i64, d.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    t.set("focus_domains", focus_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let cheap_tbl = lua
        .create_table_with_capacity(input.feedstock_cheap_domains.len(), 0)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (i, d) in input.feedstock_cheap_domains.iter().enumerate() {
        cheap_tbl
            .raw_set((i + 1) as i64, d.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    t.set("feedstock_cheap_domains", cheap_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let crowd_tbl = lua
        .create_table_with_capacity(0, input.patent_crowding_bp_by_domain.len())
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (d, v) in &input.patent_crowding_bp_by_domain {
        crowd_tbl
            .set(d.as_str(), *v)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    t.set("patent_crowding_bp_by_domain", crowd_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    let cands_tbl = lua
        .create_table_with_capacity(input.candidate_probes.len(), 0)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    for (i, c) in input.candidate_probes.iter().enumerate() {
        let ct = lua
            .create_table()
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("id", c.id.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("domain_id", c.domain_id.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("x1_bp", c.x1_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("x2_bp", c.x2_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("material_id", c.material_id.as_str())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("scale_bp", c.scale_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("pred_y_bp", c.pred_y_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("uncertainty_bp", c.uncertainty_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("p_fail_est_bp", c.p_fail_est_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("p_fail_lower_bp", c.p_fail_lower_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("is_confirmation", c.is_confirmation)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("is_anomaly_followup", c.is_anomaly_followup)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("current_fom_bp", c.current_fom_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ct.set("ceiling_bp", c.ceiling_bp)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        cands_tbl
            .raw_set((i + 1) as i64, ct)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    }
    t.set("candidate_probes", cands_tbl)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    Ok(t)
}

/// Extract ONLY the `physics` subtree (`~3 KB`) for transient `TruthHost` VMs so we avoid deep-freezing
/// unrelated ground-unit/crisis/narrative JSON tables (`~200 KB`) on every probe batch.
fn physics_only_json_root(data_root: &JsonValue) -> JsonValue {
    let mut map = serde_json::Map::new();
    if let Some(physics) = data_root.get("physics") {
        map.insert("physics".to_string(), physics.clone());
    }
    JsonValue::Object(map)
}

/// Reusable short-lived `TruthHost` batch VM for multi-probe turns or multi-seed fuzz tests.
/// Strictly isolated from `SeatHost` (zero shared tables/closures/RNG) and dropped immediately after the batch.
pub struct TransientTruthBatch {
    vm: Lua,
    gas: GasController,
    gen_fn: Option<Function>,
    eval_sample_fn: Function,
    eval_det_fn: Function,
}

impl TransientTruthBatch {
    /// Construct a transient `TruthHost` batch VM from a `CompiledV2Data` bundle (includes `generate.lua` + `eval.lua`).
    pub fn from_compiled_data(data: &CompiledV2Data) -> Result<Self, LuaHostError> {
        let gen_src = data
            .lua_sources
            .get(COSMOS_GENERATE_SCRIPT)
            .ok_or_else(|| LuaHostError::MissingScript(COSMOS_GENERATE_SCRIPT.to_string()))?;
        let eval_src = data
            .lua_sources
            .get(COSMOS_EVAL_SCRIPT)
            .ok_or_else(|| LuaHostError::MissingScript(COSMOS_EVAL_SCRIPT.to_string()))?;
        let phys_root = physics_only_json_root(&data.merged_json_root);
        Self::from_sources(&phys_root, gen_src, eval_src)
    }

    /// Construct a lightweight eval-only transient `TruthHost` VM (skips `generate.lua` and freezes ONLY `DATA.physics`).
    pub fn for_eval_only(data: &CompiledV2Data) -> Result<Self, LuaHostError> {
        let eval_src = data
            .lua_sources
            .get(COSMOS_EVAL_SCRIPT)
            .ok_or_else(|| LuaHostError::MissingScript(COSMOS_EVAL_SCRIPT.to_string()))?;
        let phys_root = physics_only_json_root(&data.merged_json_root);
        let (vm, gas) = create_hardened_v2_lua(&phys_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
        let eval_bc = compile_and_verify_chunk(&vm, COSMOS_EVAL_SCRIPT, eval_src)?;
        let eval_mod: Table = eval_verified_chunk(
            &vm,
            &gas,
            COSMOS_EVAL_SCRIPT,
            &eval_bc,
            DEFAULT_HOOK_GAS_INSTRUCTIONS,
        )?;
        let eval_sample_fn: Function = eval_mod.get("evaluate_sample").map_err(|e| {
            LuaHostError::Lua(format!("{COSMOS_EVAL_SCRIPT} missing evaluate_sample: {e}"))
        })?;
        let eval_det_fn: Function = eval_mod
            .get("evaluate_deterministic_truth")
            .map_err(|e| {
                LuaHostError::Lua(format!(
                    "{COSMOS_EVAL_SCRIPT} missing evaluate_deterministic_truth: {e}"
                ))
            })?;
        Ok(Self {
            vm,
            gas,
            gen_fn: None,
            eval_sample_fn,
            eval_det_fn,
        })
    }

    /// Construct a transient `TruthHost` batch VM from raw JSON `DATA` root and Lua script sources
    /// (verifies both scripts through the Lua 5.4 bytecode gate before executing!).
    pub fn from_sources(
        data_root: &JsonValue,
        generate_src: &str,
        eval_src: &str,
    ) -> Result<Self, LuaHostError> {
        let (vm, gas) = create_hardened_v2_lua(data_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
        let gen_bc = compile_and_verify_chunk(&vm, COSMOS_GENERATE_SCRIPT, generate_src)?;
        let eval_bc = compile_and_verify_chunk(&vm, COSMOS_EVAL_SCRIPT, eval_src)?;

        let gen_mod: Table = eval_verified_chunk(
            &vm,
            &gas,
            COSMOS_GENERATE_SCRIPT,
            &gen_bc,
            DEFAULT_HOOK_GAS_INSTRUCTIONS,
        )?;
        let eval_mod: Table = eval_verified_chunk(
            &vm,
            &gas,
            COSMOS_EVAL_SCRIPT,
            &eval_bc,
            DEFAULT_HOOK_GAS_INSTRUCTIONS,
        )?;

        let gen_fn: Function = gen_mod.get("generate_cosmos").map_err(|e| {
            LuaHostError::Lua(format!("{COSMOS_GENERATE_SCRIPT} missing generate_cosmos: {e}"))
        })?;
        let eval_sample_fn: Function = eval_mod.get("evaluate_sample").map_err(|e| {
            LuaHostError::Lua(format!("{COSMOS_EVAL_SCRIPT} missing evaluate_sample: {e}"))
        })?;
        let eval_det_fn: Function = eval_mod
            .get("evaluate_deterministic_truth")
            .map_err(|e| {
                LuaHostError::Lua(format!(
                    "{COSMOS_EVAL_SCRIPT} missing evaluate_deterministic_truth: {e}"
                ))
            })?;

        Ok(Self {
            vm,
            gas,
            gen_fn: Some(gen_fn),
            eval_sample_fn,
            eval_det_fn,
        })
    }

    /// Synthesize one hidden `CosmicLawTruth` bound strictly to `(rng_secret, map_seed, cosmos_genesis_id)`.
    pub fn generate_cosmic_truth(
        &self,
        cosmos_genesis_id: &str,
        map_seed: &str,
        rng_secret: &str,
    ) -> Result<CosmicLawTruth, LuaHostError> {
        let gen_fn = self.gen_fn.as_ref().ok_or_else(|| {
            LuaHostError::Lua(
                "TransientTruthBatch::generate_cosmic_truth called on eval-only batch".to_string(),
            )
        })?;
        let ctx_tbl = self
            .vm
            .create_table()
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl
            .set("rng_secret", rng_secret)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl
            .set("map_seed", map_seed)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl
            .set("cosmos_genesis_id", cosmos_genesis_id)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;

        self.gas.reset(COSMOS_GEN_GAS_INSTRUCTIONS);
        let raw: Value = gen_fn.call(ctx_tbl).map_err(|e| {
            LuaHostError::Lua(format!("{COSMOS_GENERATE_SCRIPT} generate_cosmos failed: {e}"))
        })?;
        let out: CosmicLawTruth = from_lua_value(&self.vm, raw)?;
        let _ = self.vm.gc_collect();
        Ok(out)
    }

    /// Sample one strictly sanitized `ObservationOutcome` (zero hidden parameters, zero directional hints).
    pub fn sample_cosmic_observation(
        &self,
        truth: &CosmicLawTruth,
        req: &CosmosSampleRequest,
    ) -> Result<ObservationOutcome, LuaHostError> {
        let truth_tbl = cosmic_truth_to_lua_table(&self.vm, truth)?;
        let req_tbl = sample_req_to_lua_table(&self.vm, req)?;
        self.gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let raw: Value = self.eval_sample_fn.call((truth_tbl, req_tbl)).map_err(|e| {
            LuaHostError::Lua(format!("{COSMOS_EVAL_SCRIPT} evaluate_sample failed: {e}"))
        })?;
        from_lua_value(&self.vm, raw)
    }

    /// Sample an entire batch of sanitized `ObservationOutcome`s converting `truth` to a Lua table ONCE.
    pub fn sample_cosmic_observations_batch(
        &self,
        truth: &CosmicLawTruth,
        reqs: &[CosmosSampleRequest],
    ) -> Result<Vec<ObservationOutcome>, LuaHostError> {
        if reqs.is_empty() {
            return Ok(Vec::new());
        }
        let truth_tbl = cosmic_truth_to_lua_table(&self.vm, truth)?;
        let mut out = Vec::with_capacity(reqs.len());
        for req in reqs {
            let req_tbl = sample_req_to_lua_table(&self.vm, req)?;
            self.gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
            let raw: Value = self
                .eval_sample_fn
                .call((truth_tbl.clone(), req_tbl))
                .map_err(|e| {
                    LuaHostError::Lua(format!("{COSMOS_EVAL_SCRIPT} evaluate_sample failed: {e}"))
                })?;
            out.push(from_lua_value(&self.vm, raw)?);
        }
        Ok(out)
    }

    /// Evaluate zero-noise deterministic truth strictly for `TruthHost` certification & reachability audits.
    pub fn evaluate_deterministic_truth(
        &self,
        truth: &CosmicLawTruth,
        req: &CosmosSampleRequest,
    ) -> Result<DeterministicTruthOutcome, LuaHostError> {
        let truth_tbl = cosmic_truth_to_lua_table(&self.vm, truth)?;
        let req_tbl = sample_req_to_lua_table(&self.vm, req)?;
        self.gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let raw: Value = self.eval_det_fn.call((truth_tbl, req_tbl)).map_err(|e| {
            LuaHostError::Lua(format!(
                "{COSMOS_EVAL_SCRIPT} evaluate_deterministic_truth failed: {e}"
            ))
        })?;
        from_lua_value(&self.vm, raw)
    }
}

/// Spin up a transient hardened `TruthHost` VM, generate `CosmicLawTruth`, and drop the VM immediately!
pub fn generate_cosmic_truth_transient(
    data: &CompiledV2Data,
    cosmos_genesis_id: &str,
    map_seed: &str,
    rng_secret: &str,
) -> Result<CosmicLawTruth, LuaHostError> {
    let gen_src = data
        .lua_sources
        .get(COSMOS_GENERATE_SCRIPT)
        .ok_or_else(|| LuaHostError::MissingScript(COSMOS_GENERATE_SCRIPT.to_string()))?;
    let phys_root = physics_only_json_root(&data.merged_json_root);
    let (vm, gas) =
        create_hardened_v2_lua(&phys_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
    let gen_bc = compile_and_verify_chunk(&vm, COSMOS_GENERATE_SCRIPT, gen_src)?;
    let gen_mod: Table = eval_verified_chunk(
        &vm,
        &gas,
        COSMOS_GENERATE_SCRIPT,
        &gen_bc,
        DEFAULT_HOOK_GAS_INSTRUCTIONS,
    )?;
    let gen_fn: Function = gen_mod.get("generate_cosmos").map_err(|e| {
        LuaHostError::Lua(format!("{COSMOS_GENERATE_SCRIPT} missing generate_cosmos: {e}"))
    })?;

    let ctx_tbl = vm
        .create_table()
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx_tbl
        .set("rng_secret", rng_secret)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx_tbl
        .set("map_seed", map_seed)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;
    ctx_tbl
        .set("cosmos_genesis_id", cosmos_genesis_id)
        .map_err(|e| LuaHostError::Lua(e.to_string()))?;

    gas.reset(COSMOS_GEN_GAS_INSTRUCTIONS);
    let raw: Value = gen_fn.call(ctx_tbl).map_err(|e| {
        LuaHostError::Lua(format!("{COSMOS_GENERATE_SCRIPT} generate_cosmos failed: {e}"))
    })?;
    let truth: CosmicLawTruth = from_lua_value(&vm, raw)?;
    drop(vm);
    Ok(truth)
}

/// Spin up a transient hardened `TruthHost` VM, sample one sanitized `ObservationOutcome`, and drop the VM immediately!
pub fn sample_cosmic_observation_transient(
    data: &CompiledV2Data,
    truth: &CosmicLawTruth,
    req: &CosmosSampleRequest,
) -> Result<ObservationOutcome, LuaHostError> {
    let eval_src = data
        .lua_sources
        .get(COSMOS_EVAL_SCRIPT)
        .ok_or_else(|| LuaHostError::MissingScript(COSMOS_EVAL_SCRIPT.to_string()))?;
    let phys_root = physics_only_json_root(&data.merged_json_root);
    let (vm, gas) =
        create_hardened_v2_lua(&phys_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
    let eval_bc = compile_and_verify_chunk(&vm, COSMOS_EVAL_SCRIPT, eval_src)?;
    let eval_mod: Table = eval_verified_chunk(
        &vm,
        &gas,
        COSMOS_EVAL_SCRIPT,
        &eval_bc,
        DEFAULT_HOOK_GAS_INSTRUCTIONS,
    )?;
    let eval_fn: Function = eval_mod.get("evaluate_sample").map_err(|e| {
        LuaHostError::Lua(format!("{COSMOS_EVAL_SCRIPT} missing evaluate_sample: {e}"))
    })?;

    let truth_tbl = cosmic_truth_to_lua_table(&vm, truth)?;
    let req_tbl = sample_req_to_lua_table(&vm, req)?;
    gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
    let raw: Value = eval_fn.call((truth_tbl, req_tbl)).map_err(|e| {
        LuaHostError::Lua(format!("{COSMOS_EVAL_SCRIPT} evaluate_sample failed: {e}"))
    })?;
    let outcome: ObservationOutcome = from_lua_value(&vm, raw)?;
    drop(vm);
    Ok(outcome)
}

/// Spin up a transient hardened `TruthHost` VM, evaluate zero-noise deterministic truth for certification, and drop immediately!
pub fn evaluate_deterministic_truth_transient(
    data: &CompiledV2Data,
    truth: &CosmicLawTruth,
    req: &CosmosSampleRequest,
) -> Result<DeterministicTruthOutcome, LuaHostError> {
    let eval_src = data
        .lua_sources
        .get(COSMOS_EVAL_SCRIPT)
        .ok_or_else(|| LuaHostError::MissingScript(COSMOS_EVAL_SCRIPT.to_string()))?;
    let phys_root = physics_only_json_root(&data.merged_json_root);
    let (vm, gas) =
        create_hardened_v2_lua(&phys_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
    let eval_bc = compile_and_verify_chunk(&vm, COSMOS_EVAL_SCRIPT, eval_src)?;
    let eval_mod: Table = eval_verified_chunk(
        &vm,
        &gas,
        COSMOS_EVAL_SCRIPT,
        &eval_bc,
        DEFAULT_HOOK_GAS_INSTRUCTIONS,
    )?;
    let eval_fn: Function = eval_mod
        .get("evaluate_deterministic_truth")
        .map_err(|e| {
            LuaHostError::Lua(format!(
                "{COSMOS_EVAL_SCRIPT} missing evaluate_deterministic_truth: {e}"
            ))
        })?;

    let truth_tbl = cosmic_truth_to_lua_table(&vm, truth)?;
    let req_tbl = sample_req_to_lua_table(&vm, req)?;
    gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
    let raw: Value = eval_fn.call((truth_tbl, req_tbl)).map_err(|e| {
        LuaHostError::Lua(format!(
            "{COSMOS_EVAL_SCRIPT} evaluate_deterministic_truth failed: {e}"
        ))
    })?;
    let out: DeterministicTruthOutcome = from_lua_value(&vm, raw)?;
    drop(vm);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const SRC_COSMOS_GENERATE: &str = include_str!("../../../scripts/v2/cosmos/generate.lua");
    const SRC_COSMOS_EVAL: &str = include_str!("../../../scripts/v2/cosmos/eval.lua");
    const SRC_CORP_SCIENCE_AI: &str = include_str!("../../../scripts/v2/ai/corp_science_ai.lua");

    const CANONICAL_DOMAINS: [&str; 7] = [
        "keel_gravity_materials",
        "thermal_superconductors",
        "magnetic_torch_propulsion",
        "fire_control_supercomputing",
        "heavy_naval_ordnance",
        "closed_loop_biosphere",
        "spacetime_fold_and_comms",
    ];

    const CANONICAL_MATERIALS: [&str; 4] = [
        "superalloy",
        "superconductor",
        "nanocomposite",
        "metamaterial_armor",
    ];

    #[test]
    fn cosmos_1000_seed_robustness_fuzz() {
        let base = CompiledV2Data::official_base();
        let batch = TransientTruthBatch::from_sources(
            &base.merged_json_root,
            SRC_COSMOS_GENERATE,
            SRC_COSMOS_EVAL,
        )
        .expect("cosmos generate.lua and eval.lua must pass bytecode gate and load");

        let mut fallback_count: u32 = 0;
        let mut low_anchor_min_y: i64 = i64::MAX;
        let mut low_anchor_max_y: i64 = i64::MIN;
        let mut low_fixed_min_y: i64 = i64::MAX;
        let mut low_fixed_max_y: i64 = i64::MIN;

        for seed_idx in 0..1_000u32 {
            let genesis = format!("genesis_fuzz_{seed_idx}");
            let map_seed = format!("map_{}", seed_idx * 37 + 11);
            let rng_secret = format!("secret_{}", seed_idx * 97 + 5);

            let truth = batch
                .generate_cosmic_truth(&genesis, &map_seed, &rng_secret)
                .unwrap_or_else(|e| panic!("seed {seed_idx} failed generation: {e}"));

            if truth.used_safe_fallback {
                fallback_count += 1;
            }

            // 1. Fixed canonical domain topological order & complete material tables (7 domains incl. SpaceFoldAndComms).
            assert_eq!(
                truth.domain_order.len(),
                CANONICAL_DOMAINS.len(),
                "seed {seed_idx} must have {} domains",
                CANONICAL_DOMAINS.len()
            );
            for (i, &dom_id) in CANONICAL_DOMAINS.iter().enumerate() {
                assert_eq!(truth.domain_order[i], dom_id);
                let dom = truth
                    .domains
                    .get(dom_id)
                    .unwrap_or_else(|| panic!("seed {seed_idx} missing domain {dom_id}"));
                assert_eq!(dom.topo_idx as usize, i + 1);
                assert!(
                    (-1..=1).contains(&dom.scale_polarity),
                    "seed {seed_idx} invalid scale_polarity {}",
                    dom.scale_polarity
                );
                for &mat_id in &CANONICAL_MATERIALS {
                    assert!(
                        dom.material_offsets.contains_key(mat_id),
                        "seed {seed_idx} domain {dom_id} missing material {mat_id}"
                    );
                }
                // Zero non-Titan overflow envelope.
                assert!(
                    dom.certified_peak_yield_bp <= 16_800,
                    "seed {seed_idx} domain {dom_id} yield overflow {}",
                    dom.certified_peak_yield_bp
                );
                assert!(
                    dom.certified_peak_fom_bp <= 13_450,
                    "seed {seed_idx} domain {dom_id} FoM overflow {}",
                    dom.certified_peak_fom_bp
                );
            }

            // 2. Surface family richness: every seed uses all 4 orthogonal surface families.
            let families: BTreeSet<&str> = truth
                .domains
                .values()
                .map(|d| d.surface_family.as_str())
                .collect();
            assert_eq!(
                families.len(),
                4,
                "seed {seed_idx} must span all 4 orthogonal surface families, got {families:?}"
            );

            // 3. Sparse acyclic NxN coupling DAG invariants + zero reactor<->thermal antagonism!
            let mut in_deg = [0u8; 8];
            let mut syn_cnt = 0u8;
            let mut antag_cnt = 0u8;
            for edge in &truth.couplings {
                assert!(
                    edge.src_idx >= 1
                        && edge.src_idx < edge.dst_idx
                        && (edge.dst_idx as usize) <= CANONICAL_DOMAINS.len(),
                    "seed {seed_idx} non-topological edge {} -> {}",
                    edge.src_idx,
                    edge.dst_idx
                );
                in_deg[edge.dst_idx as usize] += 1;
                assert!(
                    in_deg[edge.dst_idx as usize] <= 2,
                    "seed {seed_idx} domain {} exceeded 2 incoming edges",
                    edge.dst_domain_id
                );
                if edge.weight_bp > 0 {
                    assert!(
                        (1_800..=3_600).contains(&edge.weight_bp),
                        "seed {seed_idx} synergy weight out of bounds: {}",
                        edge.weight_bp
                    );
                    syn_cnt += 1;
                } else {
                    assert!(
                        (-2_800..=-1_200).contains(&edge.weight_bp),
                        "seed {seed_idx} antagonism weight out of bounds: {}",
                        edge.weight_bp
                    );
                    let forbidden_pair = (edge.src_domain_id == "thermal_superconductors"
                        && edge.dst_domain_id == "magnetic_torch_propulsion")
                        || (edge.src_domain_id == "keel_gravity_materials"
                            && edge.dst_domain_id == "thermal_superconductors");
                    assert!(
                        !forbidden_pair,
                        "seed {seed_idx} forbidden reactor/keel<->thermal antagonism edge: {edge:?}"
                    );
                    antag_cnt += 1;
                }
            }
            assert!(
                (2..=3).contains(&syn_cnt),
                "seed {seed_idx} expected 2..=3 synergies, got {syn_cnt}"
            );
            assert_eq!(
                antag_cnt, 2,
                "seed {seed_idx} expected exactly 2 antagonisms, got {antag_cnt}"
            );

            // 4. >= 2 domains certified Gen.6 (FoM >= 13_150, yield >= 14_200, instab <= 1_800)
            //    and >= 2 Gen.5+ paths including >= 1 import-free path!
            assert!(
                truth.gen6_domain_count >= 2,
                "seed {seed_idx} only reached {} Gen.6 domains",
                truth.gen6_domain_count
            );
            assert!(
                truth.reachable_gen5_path_count >= 2,
                "seed {seed_idx} only reached {} Gen.5+ paths",
                truth.reachable_gen5_path_count
            );
            assert!(
                truth.import_free_gen5_path_count >= 1,
                "seed {seed_idx} had 0 import-free Gen.5+ paths"
            );

            // 5. Cross-check generate.lua certified peaks bit-exactly against eval.lua AND check low-energy anchor band!
            if seed_idx < 100 || seed_idx % 10 == 0 {
                let mut verified_gen6 = 0u8;
                for &dom_id in &CANONICAL_DOMAINS {
                    let dom = &truth.domains[dom_id];
                    let mut u1 = 0;
                    let mut u2 = 0;
                    let mut slot = 0;
                    for edge in &truth.couplings {
                        if edge.dst_domain_id == dom_id {
                            slot += 1;
                            let u = if edge.weight_bp < 0 { 3_500 } else { 6_000 };
                            if slot == 1 {
                                u1 = u;
                            } else if slot == 2 {
                                u2 = u;
                            }
                        }
                    }
                    let det = batch
                        .evaluate_deterministic_truth(
                            &truth,
                            &CosmosSampleRequest {
                                domain_id: dom_id.to_string(),
                                x1_bp: dom.certified_peak_x1_bp,
                                x2_bp: dom.certified_peak_x2_bp,
                                scale_bp: dom.certified_peak_scale_bp,
                                material_id: dom.certified_peak_material_id.clone(),
                                u1_bp: u1,
                                u2_bp: u2,
                                noise_roll_bp: 0,
                                noise_tier: 0,
                            },
                        )
                        .unwrap();
                    assert_eq!(
                        det.measured_y_bp, dom.certified_peak_yield_bp,
                        "seed {seed_idx} domain {dom_id} eval.lua vs generate.lua yield drift"
                    );
                    assert_eq!(
                        det.fom_bp, dom.certified_peak_fom_bp,
                        "seed {seed_idx} domain {dom_id} eval.lua vs generate.lua FoM drift"
                    );
                    if det.fom_bp >= 13_150
                        && det.measured_y_bp >= 14_200
                        && det.measured_instability_bp <= 1_800
                        && det.failure_code == 0
                    {
                        verified_gen6 += 1;
                    }
                }
                assert!(
                    verified_gen6 >= 2,
                    "seed {seed_idx} eval.lua confirmed only {verified_gen6} Gen.6 domains"
                );
            }

            // 6. Low-energy [1800, 3000] anchor stability & cross-seed spread (<= +-3%).
            for &x1 in &[1_800i64, 2_400, 3_000] {
                let low_out = batch
                    .evaluate_deterministic_truth(
                        &truth,
                        &CosmosSampleRequest {
                            domain_id: "magnetic_torch_propulsion".to_string(),
                            x1_bp: x1,
                            x2_bp: 5_000,
                            scale_bp: 10_000,
                            material_id: "superalloy".to_string(),
                            u1_bp: 0,
                            u2_bp: 0,
                            noise_roll_bp: 0,
                            noise_tier: 0,
                        },
                    )
                    .unwrap();
                assert!(
                    (9_750..=10_250).contains(&low_out.measured_y_bp),
                    "seed {seed_idx} low-energy x1={x1} escaped Gen-0 band: {}",
                    low_out.measured_y_bp
                );
                low_anchor_min_y = low_anchor_min_y.min(low_out.measured_y_bp);
                low_anchor_max_y = low_anchor_max_y.max(low_out.measured_y_bp);
                if x1 == 2_800 || x1 == 3_000 {
                    low_fixed_min_y = low_fixed_min_y.min(low_out.measured_y_bp);
                    low_fixed_max_y = low_fixed_max_y.max(low_out.measured_y_bp);
                }
            }
        }

        // Safe fallback rate MUST be <= 0.5% (<= 5 / 1000).
        assert!(
            fallback_count <= 5,
            "safe fallback rate exceeded 0.5%: {fallback_count}/1000"
        );
        // Total Gen-0 band & cross-seed spread strictly within +-3% (600 bp peak-to-peak).
        assert!(
            low_anchor_max_y - low_anchor_min_y <= 600,
            "low-energy [1800, 3000] spread too wide: {low_anchor_min_y}..{low_anchor_max_y}"
        );
        assert!(
            low_fixed_max_y - low_fixed_min_y <= 300,
            "fixed x1=3000 cross-seed spread exceeded 3%: {low_fixed_min_y}..{low_fixed_max_y}"
        );

        // Determinism check: identical inputs produce bit-exact identical CosmicLawTruth.
        let t1 = batch
            .generate_cosmic_truth("genesis_det_1", "map_det_1", "secret_det_1")
            .unwrap();
        let t2 = batch
            .generate_cosmic_truth("genesis_det_1", "map_det_1", "secret_det_1")
            .unwrap();
        assert_eq!(t1, t2);
    }

    #[test]
    fn zero_bit_low_energy_side_channel_proof() {
        let base = CompiledV2Data::official_base();
        let batch = TransientTruthBatch::from_sources(
            &base.merged_json_root,
            SRC_COSMOS_GENERATE,
            SRC_COSMOS_EVAL,
        )
        .unwrap();

        let orig = batch
            .generate_cosmic_truth("genesis_leak_audit", "map_42", "secret_42")
            .unwrap();
        let mut mutated = orig.clone();

        // Violently mutate ALL high-energy parameters, scale_polarity, surface_family, and couplings!
        for (idx, dom) in mutated.domains.values_mut().enumerate() {
            dom.high_amp_bp = 6_100;
            dom.high_x1_bp = 7_111 + (idx as i64) * 111;
            dom.high_x2_bp = 2_222 + (idx as i64) * 333;
            dom.cliff_x1_bp = 6_777;
            dom.phase_x1_bp = 6_555;
            dom.scale_polarity = match dom.scale_polarity {
                -1 => 1,
                0 => -1,
                _ => 0,
            };
            dom.surface_family = match dom.surface_family.as_str() {
                "monotone_saturation" => "power_cliff".to_string(),
                "power_cliff" => "phase_step".to_string(),
                "phase_step" => "twin_resonance".to_string(),
                _ => "monotone_saturation".to_string(),
            };
        }
        for edge in &mut mutated.couplings {
            edge.weight_bp = -edge.weight_bp;
        }

        // Verify bit-exact IDENTICAL ObservationOutcome across 50 test points in x1 <= 6_000!
        for i in 0..50usize {
            let x1 = 1_000 + (i as i64) * 102; // spans 1000..=5998 (plus final point exact 6000)
            let x1_clamped = if i == 49 { 6_000 } else { x1.min(6_000) };
            let req = CosmosSampleRequest {
                domain_id: CANONICAL_DOMAINS[i % CANONICAL_DOMAINS.len()].to_string(),
                x1_bp: x1_clamped,
                x2_bp: 1_500 + ((i as i64 * 1_733) % 7_500),
                scale_bp: 5_000 + ((i as i64 % 5) * 5_000),
                material_id: CANONICAL_MATERIALS[i % CANONICAL_MATERIALS.len()].to_string(),
                u1_bp: ((i as i64 * 911) % 10_000),
                u2_bp: ((i as i64 * 1_307) % 10_000),
                noise_roll_bp: -10_000 + ((i as i64 * 409) % 20_001),
                noise_tier: (i % 4) as u8,
            };
            let out_orig = batch.sample_cosmic_observation(&orig, &req).unwrap();
            let out_mut = batch.sample_cosmic_observation(&mutated, &req).unwrap();
            assert_eq!(
                out_orig, out_mut,
                "0-bit low-energy side-channel violated at point #{i} (x1={x1_clamped})"
            );
        }

        // Sanity check: in the high-energy zone (x1 = 8_500), the mutations MUST change outputs!
        let mut high_diff_count = 0usize;
        for &dom_id in &CANONICAL_DOMAINS {
            let hi_req = CosmosSampleRequest {
                domain_id: dom_id.to_string(),
                x1_bp: 8_500,
                x2_bp: 5_000,
                scale_bp: 20_000,
                material_id: "superalloy".to_string(),
                u1_bp: 6_000,
                u2_bp: 6_000,
                noise_roll_bp: 0,
                noise_tier: 0,
            };
            if batch.sample_cosmic_observation(&orig, &hi_req).unwrap()
                != batch.sample_cosmic_observation(&mutated, &hi_req).unwrap()
            {
                high_diff_count += 1;
            }
        }
        assert!(
            high_diff_count >= 4,
            "mutated high-energy truth must diverge in high-energy regime, only {high_diff_count}/6 differed"
        );
    }

    #[test]
    fn corp_science_ai_survival_ucb_cliff_gate_and_cash_floor() {
        let base = CompiledV2Data::official_base();
        let (vm, gas) =
            create_hardened_v2_lua(&base.merged_json_root, DEFAULT_VM_MEMORY_LIMIT_BYTES).unwrap();
        let ai_bc = compile_and_verify_chunk(&vm, CORP_SCIENCE_AI_SCRIPT, SRC_CORP_SCIENCE_AI)
            .expect("corp_science_ai.lua must pass Lua 5.4 bytecode gate");
        let ai_mod: Table = eval_verified_chunk(
            &vm,
            &gas,
            CORP_SCIENCE_AI_SCRIPT,
            &ai_bc,
            DEFAULT_HOOK_GAS_INSTRUCTIONS,
        )
        .unwrap();
        let decide_fn: Function = ai_mod.get("decide_month").unwrap();

        let run_ai = |input: &CorpScienceAiInput| -> CorpScienceAiPlan {
            let tbl = science_ai_input_to_lua_table(&vm, input).unwrap();
            gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
            let raw: Value = decide_fn.call(tbl).unwrap();
            from_lua_value(&vm, raw).unwrap()
        };

        // 1. Cliff Gate Test: high-uncertainty cliff probe with p_fail_lower_bp = 8_000 (cliff_gate == 0)
        //    MUST be rejected in favor of the safe exploration probe even with budget for 2 probes!
        let cliff_vs_safe = CorpScienceAiInput {
            corp_id: 1,
            cash_milli: 500_000,
            cash_floor_milli: 100_000,
            probe_cost_milli: 50_000,
            month: 24,
            monthly_loss_budget: 2,
            monthly_losses_used: 0,
            focus_domains: vec!["magnetic_torch_propulsion".to_string()],
            feedstock_cheap_domains: vec!["keel_gravity_materials".to_string()],
            patent_crowding_bp_by_domain: BTreeMap::from([
                ("heavy_naval_ordnance".to_string(), 6_000),
            ]),
            candidate_probes: vec![
                CorpScienceAiCandidate {
                    id: "suicide_cliff".to_string(),
                    domain_id: "magnetic_torch_propulsion".to_string(),
                    x1_bp: 9_200,
                    x2_bp: 5_000,
                    material_id: "superalloy".to_string(),
                    scale_bp: 10_000,
                    pred_y_bp: 15_500,
                    uncertainty_bp: 9_000,
                    p_fail_est_bp: 8_500,
                    p_fail_lower_bp: 8_000, // cliff_gate_bp == max(0, 10000 - 32000//3) == 0!
                    is_confirmation: false,
                    is_anomaly_followup: true,
                    current_fom_bp: 11_200,
                    ceiling_bp: 13_400,
                },
                CorpScienceAiCandidate {
                    id: "safe_explore".to_string(),
                    domain_id: "keel_gravity_materials".to_string(),
                    x1_bp: 7_400,
                    x2_bp: 4_800,
                    material_id: "nanocomposite".to_string(),
                    scale_bp: 10_000,
                    pred_y_bp: 11_800,
                    uncertainty_bp: 2_600,
                    p_fail_est_bp: 1_000,
                    p_fail_lower_bp: 500,
                    is_confirmation: false,
                    is_anomaly_followup: false,
                    current_fom_bp: 11_000,
                    ceiling_bp: 13_400,
                },
            ],
        };
        let plan1 = run_ai(&cliff_vs_safe);
        assert_eq!(plan1.probes.len(), 1, "cliff probe must be rejected");
        assert_eq!(plan1.probes[0].id, "safe_explore");
        assert!(plan1.probes[0].cliff_gate_bp > 9_000);
        assert_eq!(plan1.recommended_focus_frontiers.len(), 2);
        assert_eq!(plan1.recommended_focus_frontiers[0], "keel_gravity_materials");

        // 2. Cash Floor Enforcement Test:
        //    cash = 155_000, floor = 100_000, probe_cost = 40_000 -> can afford at most 1 probe!
        let cash_tight = CorpScienceAiInput {
            corp_id: 2,
            cash_milli: 155_000,
            cash_floor_milli: 100_000,
            probe_cost_milli: 40_000,
            month: 36,
            monthly_loss_budget: 2,
            monthly_losses_used: 0,
            focus_domains: vec!["thermal_superconductors".to_string()],
            feedstock_cheap_domains: vec![],
            patent_crowding_bp_by_domain: BTreeMap::new(),
            candidate_probes: vec![
                CorpScienceAiCandidate {
                    id: "probe_a".to_string(),
                    domain_id: "thermal_superconductors".to_string(),
                    x1_bp: 7_100,
                    x2_bp: 5_000,
                    material_id: "superconductor".to_string(),
                    scale_bp: 10_000,
                    pred_y_bp: 12_000,
                    uncertainty_bp: 1_500,
                    p_fail_est_bp: 800,
                    p_fail_lower_bp: 400,
                    is_confirmation: false,
                    is_anomaly_followup: false,
                    current_fom_bp: 11_000,
                    ceiling_bp: 13_400,
                },
                CorpScienceAiCandidate {
                    id: "probe_b_confirm".to_string(),
                    domain_id: "thermal_superconductors".to_string(),
                    x1_bp: 7_800,
                    x2_bp: 5_200,
                    material_id: "superalloy".to_string(),
                    scale_bp: 10_000,
                    pred_y_bp: 12_000,
                    uncertainty_bp: 1_500,
                    p_fail_est_bp: 800,
                    p_fail_lower_bp: 400,
                    is_confirmation: true, // +2400 confirmation bonus wins!
                    is_anomaly_followup: false,
                    current_fom_bp: 11_000,
                    ceiling_bp: 13_400,
                },
            ],
        };
        let plan2 = run_ai(&cash_tight);
        assert_eq!(plan2.probes.len(), 1, "must stop at cash_floor_milli");
        assert_eq!(
            plan2.probes[0].id, "probe_b_confirm",
            "confirmation bonus (+2400) must prioritize confirmation probe"
        );

        // 3. Below cash floor -> 0 probes!
        let mut cash_broke = cash_tight.clone();
        cash_broke.cash_milli = 139_999; // 139_999 - 40_000 < 100_000
        let plan3 = run_ai(&cash_broke);
        assert!(plan3.probes.is_empty(), "must refuse probe violating cash floor");

        // 4. Exhausted monthly loss budget -> 0 probes!
        let mut loss_exhausted = cliff_vs_safe;
        loss_exhausted.monthly_losses_used = 2;
        let plan4 = run_ai(&loss_exhausted);
        assert!(
            plan4.probes.is_empty(),
            "must refuse probes once monthly_losses_used >= monthly_loss_budget"
        );
    }
}
