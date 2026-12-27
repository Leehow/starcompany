//! Compatibility facade delegating V2 data & Lua loading cleanly to the authoritative
//! three-layer crates `sc-v2-data` (Layer 1 JSON) and `sc-v2-lua` (Layer 2 Lua 5.4.7 Sandbox).
//!
//! Retired the legacy 550-line manual `v2_rules.lua` / `v2_ai.lua` parser glue (`06_final_design.md §1`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mlua::Lua;
use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::types::V2RulesConfig;
use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use sc_v2_lua::host::{MonthlyNarrativeInput, V2LuaRuntime};
use serde::{Deserialize, Serialize};

use crate::ScriptHostError;

/// Monthly read-only context for `scripts/v2/narrative/events.lua`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct V2EventEvalCtx {
    pub month: u32,
    pub month_roll: u32,
    pub system_count: u32,
    pub operational_planets: u32,
    pub governor_count: u32,
    pub noble_house_count: u32,
    pub corp_shipyard_bays: u32,
}

/// Dual-perspective monthly narrative event emitted from `data/v2/events/narrative_events.json`
/// + `scripts/v2/narrative/events.lua`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2NarrativeEvent {
    pub id: String,
    pub title: String,
    pub category: String,
    pub lord_brief: String,
    pub corp_brief: String,
    pub effect_tag: String,
    pub market_resource: String,
    pub supply_bonus_bp: i32,
}

/// Resolve `(data/v2, scripts/v2, mod_dirs)` cleanly given the server's configured `scripts_dir`.
pub fn resolve_v2_bundle_dirs(scripts_dir: &Path) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let root = scripts_dir.parent().unwrap_or_else(|| Path::new("."));
    let data_dir = root.join("data").join("v2");
    let v2_scripts_dir = if scripts_dir.ends_with("v2") {
        scripts_dir.to_path_buf()
    } else {
        scripts_dir.join("v2")
    };
    let mut mod_dirs = Vec::new();
    if let Ok(raw) = std::env::var("SC_MOD_DIRS") {
        for part in raw.split(':').filter(|s| !s.trim().is_empty()) {
            mod_dirs.push(PathBuf::from(part.trim()));
        }
    }
    (data_dir, v2_scripts_dir, mod_dirs)
}

/// Compile and validate the complete Layer-1 JSON + Layer-2 Lua bundle and batch-bake daily LUTs.
pub fn load_v2_compiled_bundle(
    scripts_dir: &Path,
) -> Result<(Arc<CompiledV2Data>, Arc<BakedLutBank>, V2RulesConfig, V2AiWeights), ScriptHostError> {
    let (data_dir, v2_scripts_dir, mod_dirs) = resolve_v2_bundle_dirs(scripts_dir);
    let data = CompiledV2Data::load_from_dirs(&data_dir, &v2_scripts_dir, &mod_dirs)
        .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    let luts = V2LuaRuntime::dry_run_validate(data.clone())
        .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    let rules = V2RulesConfig::from_rules_data(&data.rules, 1);
    let weights = V2AiWeights::from_data(&data.ai_weights);
    Ok((data, luts, rules, weights))
}

/// Convenience helper returning `(V2RulesConfig, V2AiWeights)` from Layer-1 JSON truth (`data/v2/`).
pub fn load_v2_rules_from_dir(
    scripts_dir: &Path,
) -> Result<(V2RulesConfig, V2AiWeights), ScriptHostError> {
    let (_, _, rules, weights) = load_v2_compiled_bundle(scripts_dir)?;
    Ok((rules, weights))
}

/// Create a hardened sandboxed V2 Lua 5.4.7 VM loaded with official frozen `DATA`.
pub fn create_sandboxed_v2_lua() -> Result<Lua, ScriptHostError> {
    let base = CompiledV2Data::official_base();
    let (lua, _gas) = sc_v2_lua::sandbox::create_hardened_v2_lua(
        &base.merged_json_root,
        sc_v2_lua::sandbox::DEFAULT_VM_MEMORY_LIMIT_BYTES,
    )
    .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    Ok(lua)
}

/// Evaluate monthly narrative events via `sc-v2-lua` runtime (purely reads frozen `DATA` + `events.lua`).
pub fn evaluate_v2_month_events(
    _lua: &Lua,
    scripts_dir: &Path,
    ctx: &V2EventEvalCtx,
) -> Result<Vec<V2NarrativeEvent>, ScriptHostError> {
    let (data, _, _, _) = load_v2_compiled_bundle(scripts_dir)?;
    let rt = V2LuaRuntime::compile_and_bake(data.clone())
        .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    let ids = rt
        .evaluate_monthly_narrative(&MonthlyNarrativeInput {
            month: ctx.month,
            month_roll: ctx.month_roll,
            system_count: ctx.system_count,
            operational_planets: ctx.operational_planets,
            governor_count: ctx.governor_count,
            noble_house_count: ctx.noble_house_count,
            corp_shipyard_bays: ctx.corp_shipyard_bays,
            last_monthly_event_id: None,
        })
        .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
    Ok(ids
        .into_iter()
        .filter_map(|id| data.narrative_events.get(&id))
        .map(|d| V2NarrativeEvent {
            id: d.id.clone(),
            title: d.title.clone(),
            category: d.category.clone(),
            lord_brief: d.lord_brief.clone(),
            corp_brief: d.corp_brief.clone(),
            effect_tag: d.effect_tag.clone(),
            market_resource: d.market_resource.clone(),
            supply_bonus_bp: d.supply_bonus_bp,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_json_rules_weights_and_evaluates_lua_events_deterministically() {
        let scripts_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
        let (data, luts, rules, weights) = load_v2_compiled_bundle(&scripts_dir).unwrap();
        assert_eq!(rules.procurement_horizon_days, 360);
        assert_eq!(weights.corp_rfq_markup_bp, 12_200);
        assert_eq!(data.narrative_events.len(), 5);
        assert!(luts.memory_bytes() < 650 * 1024);

        let lua = create_sandboxed_v2_lua().unwrap();
        let evs = evaluate_v2_month_events(
            &lua,
            &scripts_dir,
            &V2EventEvalCtx {
                month: 2,
                month_roll: 500,
                system_count: 15,
                operational_planets: 2,
                governor_count: 0,
                noble_house_count: 0,
                corp_shipyard_bays: 1,
            },
        )
        .unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].id, "evt_01_frontier_ore_strike");
    }
}
