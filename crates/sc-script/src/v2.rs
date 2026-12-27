//! V2 data & Lua loading facade delegating to `sc-v2-data` (Layer 1 JSON) and `sc-v2-lua` (Layer 2 Lua 5.4.7 Sandbox).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::types::V2RulesConfig;
use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use sc_v2_lua::host::V2LuaRuntime;

use crate::ScriptHostError;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_json_rules_weights_and_bakes_luts_deterministically() {
        let scripts_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
        let (data, luts, rules, weights) = load_v2_compiled_bundle(&scripts_dir).unwrap();
        assert_eq!(rules.procurement_horizon_days, 360);
        assert_eq!(weights.corp_rfq_markup_bp, 12_200);
        assert_eq!(data.narrative_events.len(), 5);
        assert!(luts.memory_bytes() < 650 * 1024);
    }
}
