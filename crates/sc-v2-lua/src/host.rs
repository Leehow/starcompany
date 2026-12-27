//! Resident `SeatHost` Lua VM + Transient `TruthHost` Batch LUT Baker (`06_final_design.md §2`).
//!
//! Architecture invariants:
//! - ONE resident `SeatHost` VM per room (32 MiB cap, month-end `gc_collect()`).
//! - `TruthHost` is instantiated transiently ONLY for batch LUT baking (`< 3 ms`) and cosmic physics,
//!   then dropped immediately (zero duplicate resident VM RAM!).
//! - 0-Tick dry-run validation runs strictly on a throwaway validation VM.
//! - Pre-verified bytecode chunks are cached immutably so every call runs cleanly and deterministically.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use mlua::{Function, Lua, Table, Value};
use serde::{Deserialize, Serialize};

use sc_v2_data::ops::lut::{BakedLut1D, BakedLutBank, ExprNode, FormulaExprDag};
use sc_v2_data::types::CompiledV2Data;

use crate::sandbox::{
    compile_and_verify_chunk, create_hardened_v2_lua, eval_verified_chunk, from_lua_value,
    GasController, DEFAULT_HOOK_GAS_INSTRUCTIONS, DEFAULT_VM_MEMORY_LIMIT_BYTES,
};
use crate::LuaHostError;

/// Read-only monthly narrative event context passed into `scripts/v2/narrative/events.lua`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
struct LuaBakedCurveDef {
    name: String,
    root: u16,
    nodes: Vec<ExprNode>,
    #[serde(default)]
    breakpoints: Vec<i64>,
}

/// Resident deterministic Lua runtime for a single room (or benchmark instance).
pub struct V2LuaRuntime {
    data: Arc<CompiledV2Data>,
    luts: Arc<BakedLutBank>,
    seat_vm: Lua,
    seat_gas: GasController,
    verified_chunks: BTreeMap<String, Vec<u8>>,
}

impl V2LuaRuntime {
    /// Validate ALL Lua scripts via bytecode gate, batch-bake `BakedLutBank` on a transient
    /// `TruthHost` VM (`< 3 ms`), and boot a single resident `SeatHost` VM.
    pub fn compile_and_bake(data: Arc<CompiledV2Data>) -> Result<Self, LuaHostError> {
        let (luts, verified_chunks) = bake_luts_on_transient_truth_host(&data)?;
        let (seat_vm, seat_gas) =
            create_hardened_v2_lua(&data.merged_json_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
        Ok(Self {
            data,
            luts,
            seat_vm,
            seat_gas,
            verified_chunks,
        })
    }

    /// Run full bytecode validation, batch LUT baking, and 0-Tick smoke probes on a throwaway
    /// validation VM (NEVER touches any live room VM!).
    pub fn dry_run_validate(staged: Arc<CompiledV2Data>) -> Result<Arc<BakedLutBank>, LuaHostError> {
        let runtime = Self::compile_and_bake(staged)?;
        // Smoke-test `narrative/events.lua` against a standard deterministic fixture input.
        let fixture = MonthlyNarrativeInput {
            month: 24,
            month_roll: 500,
            system_count: 20,
            operational_planets: 3,
            governor_count: 1,
            noble_house_count: 1,
            corp_shipyard_bays: 2,
            last_monthly_event_id: None,
        };
        let _ = runtime.evaluate_monthly_narrative(&fixture)?;
        Ok(runtime.luts)
    }

    #[inline]
    pub fn data(&self) -> Arc<CompiledV2Data> {
        self.data.clone()
    }

    #[inline]
    pub fn luts(&self) -> Arc<BakedLutBank> {
        self.luts.clone()
    }

    /// Evaluate `scripts/v2/narrative/events.lua` at monthly boundary on the resident `SeatHost` VM.
    /// Returns triggered canonical event IDs (looked up against `CompiledV2Data::narrative_events`).
    pub fn evaluate_monthly_narrative(
        &self,
        input: &MonthlyNarrativeInput,
    ) -> Result<Vec<String>, LuaHostError> {
        let chunk = self
            .verified_chunks
            .get("narrative/events.lua")
            .ok_or_else(|| LuaHostError::MissingScript("narrative/events.lua".to_string()))?;
        let module: Table = eval_verified_chunk(
            &self.seat_vm,
            &self.seat_gas,
            "narrative/events.lua",
            chunk,
            DEFAULT_HOOK_GAS_INSTRUCTIONS,
        )?;
        let eval_fn: Function = module
            .get("evaluate_month")
            .map_err(|e| LuaHostError::Lua(format!("narrative/events.lua missing evaluate_month: {e}")))?;

        let ctx_tbl = self
            .seat_vm
            .create_table()
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("month", i64::from(input.month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("month_roll", i64::from(input.month_roll)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("system_count", i64::from(input.system_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("operational_planets", i64::from(input.operational_planets)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("governor_count", i64::from(input.governor_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("noble_house_count", i64::from(input.noble_house_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.set("corp_shipyard_bays", i64::from(input.corp_shipyard_bays)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        if let Some(ref last) = input.last_monthly_event_id {
            ctx_tbl.set("last_monthly_event_id", last.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        }

        self.seat_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let result: Table = eval_fn
            .call(ctx_tbl)
            .map_err(|e| LuaHostError::Lua(format!("narrative/events.lua evaluate_month failed: {e}")))?;
        let mut ids = Vec::new();
        for item in result.sequence_values::<String>() {
            let id = item.map_err(|e| LuaHostError::Lua(e.to_string()))?;
            if self.data.narrative_events.contains_key(&id) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    /// Run deterministic month-end GC sweep on the single resident `SeatHost` VM (`< 0.2 ms`).
    pub fn gc_collect(&self) {
        let _ = self.seat_vm.gc_collect();
    }
}

/// Transient `TruthHost` VM: verifies every Lua script in `data`, calls `formulas/daily_curves.lua`
/// ONCE to emit `FormulaExprDag` definitions, batch-bakes all LUTs natively in Rust, then drops the VM!
pub fn bake_luts_on_transient_truth_host(
    data: &CompiledV2Data,
) -> Result<(Arc<BakedLutBank>, BTreeMap<String, Vec<u8>>), LuaHostError> {
    let t0 = Instant::now();
    let (truth_vm, truth_gas) =
        create_hardened_v2_lua(&data.merged_json_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;

    // 1. Compile and bytecode-verify EVERY Lua script in the bundle (fail-closed!).
    let mut verified_chunks = BTreeMap::new();
    for (rel_path, src) in &data.lua_sources {
        let bc = compile_and_verify_chunk(&truth_vm, rel_path, src)?;
        verified_chunks.insert(rel_path.clone(), bc);
    }

    // 2. Call `formulas/daily_curves.lua` ONCE to collect `FormulaExprDag` definitions.
    let curves_bc = verified_chunks
        .get("formulas/daily_curves.lua")
        .ok_or_else(|| LuaHostError::MissingScript("formulas/daily_curves.lua".to_string()))?;
    let curves_mod: Table = eval_verified_chunk(
        &truth_vm,
        &truth_gas,
        "formulas/daily_curves.lua",
        curves_bc,
        DEFAULT_HOOK_GAS_INSTRUCTIONS,
    )?;
    let build_all: Function = curves_mod
        .get("build_all")
        .map_err(|e| LuaHostError::Lua(format!("formulas/daily_curves.lua missing build_all: {e}")))?;

    truth_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
    let raw_defs: Value = build_all
        .call(())
        .map_err(|e| LuaHostError::Lua(format!("formulas/daily_curves.lua build_all failed: {e}")))?;
    let defs: Vec<LuaBakedCurveDef> = from_lua_value(&truth_vm, raw_defs)?;

    // 3. Drop Lua VM execution context and batch-bake all LUTs purely in native Rust!
    drop(truth_vm);

    let mut baked_1d: BTreeMap<String, BakedLut1D> = BTreeMap::new();
    for def in defs {
        let spec = data.lut_registry.luts_1d.get(&def.name).ok_or_else(|| {
            LuaHostError::Data(sc_v2_data::DataCompileError::LutBake {
                name: def.name.clone(),
                message: "curve not declared in data/v2/formulas/luts.json".to_string(),
            })
        })?;
        let dag = FormulaExprDag {
            nodes: def.nodes,
            root: def.root,
        };
        let lut = BakedLut1D::bake_from_dag(
            &def.name,
            &dag,
            spec.x_min,
            spec.x_max,
            spec.y_min,
            spec.y_max,
            spec.max_residual_bp,
            &def.breakpoints,
        )?;
        baked_1d.insert(def.name, lut);
    }

    let combat_heavy_armor_deflect_1d = baked_1d
        .remove("combat_heavy_armor_deflect_1d")
        .ok_or_else(|| {
            LuaHostError::Data(sc_v2_data::DataCompileError::LutBake {
                name: "combat_heavy_armor_deflect_1d".to_string(),
                message: "required daily combat LUT missing from build_all()".to_string(),
            })
        })?;
    let market_price_target_1d = baked_1d
        .remove("market_price_target_1d")
        .ok_or_else(|| {
            LuaHostError::Data(sc_v2_data::DataCompileError::LutBake {
                name: "market_price_target_1d".to_string(),
                message: "required daily market LUT missing from build_all()".to_string(),
            })
        })?;

    let bake_us = t0.elapsed().as_micros() as u64;
    let bank = Arc::new(BakedLutBank {
        combat_heavy_armor_deflect_1d,
        market_price_target_1d,
        extra_1d: baked_1d,
        extra_2d: BTreeMap::new(),
        matrices: BTreeMap::new(),
        bake_us,
    });
    Ok((bank, verified_chunks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{compile_and_verify_chunk, create_hardened_v2_lua, eval_verified_chunk};

    #[test]
    fn official_base_bakes_luts_fast_and_matches_exact_formulas() {
        let base = CompiledV2Data::official_base();
        let rt = V2LuaRuntime::compile_and_bake(base).unwrap();
        let luts = rt.luts();
        assert!(luts.memory_bytes() < 650 * 1024);
        // Heavy armor deflect: <= 30_000 (3.0x) -> 10_000; 60_000 (6.0x) -> 5_000; 200_000 -> 1_500.
        assert_eq!(luts.combat_heavy_armor_deflect_1d.eval(0), 10_000);
        assert_eq!(luts.combat_heavy_armor_deflect_1d.eval(30_000), 10_000);
        assert!((luts.combat_heavy_armor_deflect_1d.eval(60_000) - 5_000).abs() <= 10);
        assert_eq!(luts.combat_heavy_armor_deflect_1d.eval(200_000), 1_500);
        // Market price target: clamped [5_000, 20_000].
        assert_eq!(luts.market_price_target_1d.eval(2_000), 5_000);
        assert!((luts.market_price_target_1d.eval(12_500) - 12_500).abs() <= 10);
        assert_eq!(luts.market_price_target_1d.eval(35_000), 20_000);
    }

    #[test]
    fn bytecode_gate_and_sandbox_block_all_malicious_scripts() {
        let base = CompiledV2Data::official_base();
        let (vm, gas) =
            create_hardened_v2_lua(&base.merged_json_root, DEFAULT_VM_MEMORY_LIMIT_BYTES).unwrap();

        // 1. Float constant folding `10 / 2` -> OP_LOADF / LUA_VNUMFLT rejected!
        assert!(compile_and_verify_chunk(&vm, "fold_div.lua", "return function() return 10 / 2 end").is_err());
        // 2. Float literal `1.5` -> LUA_VNUMFLT rejected!
        assert!(compile_and_verify_chunk(&vm, "lit_flt.lua", "return function() return 1.5 end").is_err());
        // 3. Runtime float division `a / b` -> OP_DIV rejected!
        assert!(compile_and_verify_chunk(&vm, "rt_div.lua", "return function(a, b) return a / b end").is_err());
        // 4. Float exponent `a ^ 2` -> OP_POWK rejected!
        assert!(compile_and_verify_chunk(&vm, "pow.lua", "return function(a) return a ^ 2 end").is_err());
        // 5. Mutable upvalue closure `local n = 0; n = n + 1` -> OP_SETUPVAL rejected!
        assert!(compile_and_verify_chunk(
            &vm,
            "upval.lua",
            "local n = 0; return function() n = n + 1; return n end"
        )
        .is_err());

        // 6. String arithmetic coercion `"1.5" + 1` fails at runtime (cleared string metatable)!
        let bc = compile_and_verify_chunk(&vm, "str_add.lua", "return '1.5' + 1").unwrap();
        assert!(eval_verified_chunk::<i64>(&vm, &gas, "str_add.lua", &bc, 50_000).is_err());

        // 7. Mutating frozen `DATA` fails at runtime!
        let bc = compile_and_verify_chunk(&vm, "mut_data.lua", "DATA.rules.core_rules.bond_months = 99").unwrap();
        assert!(eval_verified_chunk::<Value>(&vm, &gas, "mut_data.lua", &bc, 50_000).is_err());

        // 8. `pairs` is stripped (nil)!
        let bc = compile_and_verify_chunk(&vm, "use_pairs.lua", "for k in pairs({a=1}) do end").unwrap();
        assert!(eval_verified_chunk::<Value>(&vm, &gas, "use_pairs.lua", &bc, 50_000).is_err());

        // 9. `string.format("%f", 1)` is blocked!
        let bc = compile_and_verify_chunk(&vm, "fmt_f.lua", "return string.format('%f', 1)").unwrap();
        assert!(eval_verified_chunk::<String>(&vm, &gas, "fmt_f.lua", &bc, 50_000).is_err());

        // 10. Infinite loop is killed deterministically by per-hook Gas!
        let bc = compile_and_verify_chunk(&vm, "inf.lua", "local x = 0; while true do x = x + 1 end").unwrap();
        let err = eval_verified_chunk::<Value>(&vm, &gas, "inf.lua", &bc, 10_000).unwrap_err();
        assert!(err.to_string().contains("LUA_GAS_EXHAUSTED"));

        // 11. `tonumber("1.5")` returns nil while `tonumber("42")` returns 42!
        let bc = compile_and_verify_chunk(&vm, "tonum.lua", "return tonumber('1.5') == nil and tonumber('42') == 42").unwrap();
        assert!(eval_verified_chunk::<bool>(&vm, &gas, "tonum.lua", &bc, 50_000).unwrap());
    }

    #[test]
    fn monthly_narrative_event_runs_deterministically_from_frozen_data() {
        let base = CompiledV2Data::official_base();
        let rt = V2LuaRuntime::compile_and_bake(base).unwrap();
        let evs = rt
            .evaluate_monthly_narrative(&MonthlyNarrativeInput {
                month: 2,
                month_roll: 500,
                system_count: 15,
                operational_planets: 2,
                governor_count: 0,
                noble_house_count: 0,
                corp_shipyard_bays: 1,
                last_monthly_event_id: None,
            })
            .unwrap();
        assert_eq!(evs, vec!["evt_01_frontier_ore_strike".to_string()]);
        // Passing `last_monthly_event_id` prevents back-to-back repetition!
        let evs2 = rt
            .evaluate_monthly_narrative(&MonthlyNarrativeInput {
                month: 3,
                month_roll: 500,
                system_count: 15,
                operational_planets: 2,
                governor_count: 0,
                noble_house_count: 0,
                corp_shipyard_bays: 1,
                last_monthly_event_id: Some("evt_01_frontier_ore_strike".to_string()),
            })
            .unwrap();
        assert!(evs2.is_empty());
    }
}
