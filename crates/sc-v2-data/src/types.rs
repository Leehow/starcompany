//! Compiled pure-integer V2 data truth, semantic integer validators, dense ID tables,
//! official embedded base loader (`include_str!`), mod directory compiler, and schema export.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hash::Sha256;
use crate::json_gate::parse_strict_integer_json;
use crate::merge::{LayeredDataMerger, ModManifest};
use crate::DataCompileError;

/// Stack-allocated 16-byte `Copy` bitset supporting up to 128 unit/entity archetypes (0 heap allocs!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct UnitBitSet(pub [u64; 2]);

impl UnitBitSet {
    pub const EMPTY: Self = Self([0, 0]);
    pub const MAX_UNITS: usize = 128;

    #[inline]
    pub fn insert(&mut self, idx: usize) {
        if idx < 64 {
            self.0[0] |= 1u64 << idx;
        } else if idx < 128 {
            self.0[1] |= 1u64 << (idx - 64);
        }
    }

    #[inline]
    pub fn contains(&self, idx: usize) -> bool {
        if idx < 64 {
            (self.0[0] & (1u64 << idx)) != 0
        } else if idx < 128 {
            (self.0[1] & (1u64 << (idx - 64))) != 0
        } else {
            false
        }
    }

    #[inline]
    pub fn count(&self) -> u32 {
        self.0[0].count_ones() + self.0[1].count_ones()
    }
}

/// Semantic integer validator helpers (`06_final_design.md §3.1`).
pub fn check_share_bp(file: &str, ptr: &str, val: i64) -> Result<(), DataCompileError> {
    if !(0..=10_000).contains(&val) {
        return Err(DataCompileError::Validation {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("ShareBp value {val} out of allowed range 0..=10000"),
        });
    }
    Ok(())
}

pub fn check_ratio_bp(file: &str, ptr: &str, val: i64) -> Result<(), DataCompileError> {
    if !(0..=100_000).contains(&val) {
        return Err(DataCompileError::Validation {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("RatioBp value {val} out of allowed range 0..=100000"),
        });
    }
    Ok(())
}

pub fn check_signed_rate_bp(file: &str, ptr: &str, val: i64) -> Result<(), DataCompileError> {
    if !(-5_000..=10_000).contains(&val) {
        return Err(DataCompileError::Validation {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("SignedRateBp value {val} out of allowed range -5000..=10000"),
        });
    }
    Ok(())
}

pub fn check_strictly_increasing(file: &str, ptr: &str, vals: &[i64]) -> Result<(), DataCompileError> {
    for w in vals.windows(2) {
        if w[1] <= w[0] {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: ptr.to_string(),
                message: format!("array must be strictly increasing, found {} then {}", w[0], w[1]),
            });
        }
    }
    Ok(())
}

/// Canonical rules configuration loaded 100% from `data/v2/rules/core_rules.json` (zero Rust fallbacks!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesData {
    pub procurement_horizon_days: u32,
    pub merchant_capacity: i64,
    pub yard_pay_share_bp: i64,
    pub bond_months: u32,
    pub bond_coupon_bp: i64,
    pub poll_tax_rates_bp: [u16; 5],
    pub poll_tax_happiness_bp: [i32; 5],
    pub tariff_import_bp: [i32; 3],
    pub tariff_export_bp: [i32; 3],
    pub rd_deduction_cap_bp: u16,
    pub amt_state_rev_bp: u16,
    pub noble_handover_min_months: u32,
    pub noble_handover_max_months: u32,
    pub noble_loyalty_decay_bp: u16,
    pub gov_term_months: u32,
    pub gov_olson_h0: i64,
    pub gov_purge_recovery_bp: u16,
    pub direct_domain_base_limit: u16,
    pub over_domain_tax_pen_bp: i32,
    pub over_domain_admin_mult_bp: i32,
    pub max_monthly_draft_bp: u16,
    pub trade_gate_floor_bp: u32,
    pub trade_gate_ceil_bp: u32,
    pub shipping_cost_per_hop_milli: i64,
    pub policy_fatigue_pp_weight_bp: i64,
    pub policy_fatigue_shortage_bp: i64,
    pub policy_fatigue_casualty_weight_bp: i64,
    pub policy_fatigue_war_amp_bp: i64,
    pub policy_fatigue_recovery_bp: i64,
    pub policy_unrest_threshold_bp: i64,
    pub policy_unrest_cooldown_months: u32,
    pub policy_birth_workforce_lag_months: u32,
    pub policy_fatigue_birth_penalty_bp: i64,
    pub war_support_daily_gain_cap_bp: i64,
    pub war_support_daily_decay_cap_bp: i64,
    pub war_support_casualty_drag_bp: i64,
    pub war_goal_switch_annex_shock_bp: i64,
    pub war_goal_switch_vassalize_shock_bp: i64,
    pub regional_yard_max_boost_bp: i64,
    pub pact_join_grievance_bp: u16,
    pub void_swarm_wave_cooldown_days: u32,
    pub void_swarm_scale_cap_bp: u32,
    pub rolling_milestone_capital_enabled: bool,
    pub rd_generalist_ceiling_bp: i64,
    pub rd_specialist_ceiling_bp: i64,
    pub rd_gen_metric_thresholds_bp: [i64; 5],
    pub ship_build_time_scale_bp: u32,
    pub require_ground_invasion_for_operational_planets: bool,
    pub crisis_mode: String,
    pub max_crisis_half_slots: u8,
    pub wild_expedition_start_month: u32,
}

impl RulesData {
    pub fn validate(&self, file: &str) -> Result<(), DataCompileError> {
        check_share_bp(file, "/rules/core_rules/yard_pay_share_bp", self.yard_pay_share_bp)?;
        check_share_bp(file, "/rules/core_rules/bond_coupon_bp", self.bond_coupon_bp)?;
        check_share_bp(file, "/rules/core_rules/rd_deduction_cap_bp", self.rd_deduction_cap_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/amt_state_rev_bp", self.amt_state_rev_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/noble_loyalty_decay_bp", self.noble_loyalty_decay_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/gov_purge_recovery_bp", self.gov_purge_recovery_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/max_monthly_draft_bp", self.max_monthly_draft_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/pact_join_grievance_bp", self.pact_join_grievance_bp as i64)?;
        if self.gov_olson_h0 < 1 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/rules/core_rules/gov_olson_h0".to_string(),
                message: "divisor gov_olson_h0 must be >= 1".to_string(),
            });
        }
        if self.noble_handover_min_months == 0 || self.noble_handover_max_months < self.noble_handover_min_months {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/rules/core_rules/noble_handover_max_months".to_string(),
                message: "noble_handover_max_months must be >= noble_handover_min_months >= 1".to_string(),
            });
        }
        for (i, &r) in self.poll_tax_rates_bp.iter().enumerate() {
            if r > 6_000 {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/rules/core_rules/poll_tax_rates_bp/{i}"),
                    message: format!("poll_tax_rates_bp[{i}]={r} exceeds 6000"),
                });
            }
        }
        for (i, &h) in self.poll_tax_happiness_bp.iter().enumerate() {
            check_signed_rate_bp(file, &format!("/rules/core_rules/poll_tax_happiness_bp/{i}"), h as i64)?;
        }
        for (i, &t) in self.tariff_import_bp.iter().enumerate() {
            check_signed_rate_bp(file, &format!("/rules/core_rules/tariff_import_bp/{i}"), t as i64)?;
        }
        for (i, &t) in self.tariff_export_bp.iter().enumerate() {
            check_signed_rate_bp(file, &format!("/rules/core_rules/tariff_export_bp/{i}"), t as i64)?;
        }
        check_strictly_increasing(
            file,
            "/rules/core_rules/rd_gen_metric_thresholds_bp",
            &self.rd_gen_metric_thresholds_bp,
        )?;
        check_ratio_bp(file, "/rules/core_rules/regional_yard_max_boost_bp", self.regional_yard_max_boost_bp)?;
        check_ratio_bp(file, "/rules/core_rules/ship_build_time_scale_bp", self.ship_build_time_scale_bp as i64)?;
        if self.trade_gate_ceil_bp <= self.trade_gate_floor_bp {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/rules/core_rules/trade_gate_ceil_bp".to_string(),
                message: "trade_gate_ceil_bp must exceed trade_gate_floor_bp".to_string(),
            });
        }
        match self.crisis_mode.as_str() {
            "staggered" | "concurrent" | "sandbox" => {}
            other => {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: "/rules/core_rules/crisis_mode".to_string(),
                    message: format!("unknown crisis_mode `{other}`"),
                });
            }
        }
        Ok(())
    }
}

/// Canonical AI weights loaded 100% from `data/v2/ai/weights.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiWeightsData {
    pub corp_rfq_markup_bp: u32,
    pub corp_restock_cash_bp: u32,
    pub corp_expand_cash_milli: i64,
    pub lord_ships_per_system_bp: u32,
    pub lord_treasury_floor_milli: i64,
    pub lord_enfeoff_min_hops: u32,
    pub lord_gov_min_hops: u32,
    pub lord_aggression_bp: u32,
    pub war_strength_ratio_bp: u32,
    pub rival_aggression_bp: u32,
    pub rival_expansion_bp: u32,
    pub tariff_protect_ratio_bp: u32,
    pub ai_draft_utilization_bp: u32,
    pub corp_rd_pause_cash_milli: i64,
    pub corp_rd_full_cash_milli: i64,
    pub gov_vs_fief_bias_bp: i64,
}

impl AiWeightsData {
    pub fn validate(&self, file: &str) -> Result<(), DataCompileError> {
        check_ratio_bp(file, "/ai/weights/corp_rfq_markup_bp", self.corp_rfq_markup_bp as i64)?;
        check_share_bp(file, "/ai/weights/corp_restock_cash_bp", self.corp_restock_cash_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/lord_ships_per_system_bp", self.lord_ships_per_system_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/lord_aggression_bp", self.lord_aggression_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/war_strength_ratio_bp", self.war_strength_ratio_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/rival_aggression_bp", self.rival_aggression_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/rival_expansion_bp", self.rival_expansion_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/tariff_protect_ratio_bp", self.tariff_protect_ratio_bp as i64)?;
        check_share_bp(file, "/ai/weights/ai_draft_utilization_bp", self.ai_draft_utilization_bp as i64)?;
        Ok(())
    }
}

/// Static dual-perspective monthly narrative event record from `data/v2/events/narrative_events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NarrativeEventDef {
    pub id: String,
    pub title: String,
    pub category: String,
    pub min_month: u32,
    pub roll_min: u32,
    pub roll_max: u32,
    #[serde(default)]
    pub min_operational_planets: u32,
    #[serde(default)]
    pub min_governor_count: u32,
    #[serde(default)]
    pub min_system_count: u32,
    #[serde(default)]
    pub min_noble_house_count: u32,
    #[serde(default)]
    pub min_corp_shipyard_bays: u32,
    pub lord_brief: String,
    pub corp_brief: String,
    pub effect_tag: String,
    pub market_resource: String,
    pub supply_bonus_bp: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lut1DSpec {
    pub x_min: i64,
    pub x_max: i64,
    pub y_min: i32,
    pub y_max: i32,
    pub max_residual_bp: i32,
    pub max_breakpoints: usize,
    #[serde(default)]
    pub params: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LutRegistrySpec {
    #[serde(default)]
    pub luts_1d: BTreeMap<String, Lut1DSpec>,
}

/// Canonical string-ID -> dense-index catalog tables locked during live hot-reload
/// (`old_data.dense_id_tables == staged_data.dense_id_tables`, closing `C-B5` / `C-M5`!).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CatalogDenseIdTables {
    pub narrative_event_ids: Vec<String>,
    pub lut_1d_ids: Vec<String>,
    pub ground_unit_ids: Vec<String>,
}

/// Serializable archive blob stored deduplicated by `bundle_hash` in SQLite `v2_bundle_blobs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2BundleArchiveBlob {
    pub bundle_hash: String,
    pub data_hash: String,
    pub script_hash: String,
    pub mod_stack: Vec<String>,
    pub merged_json_root: Value,
    pub lua_sources: BTreeMap<String, String>,
}

/// Fully compiled, validated, content-addressed V2 data + script bundle (`Arc<CompiledV2Data>`).
#[derive(Debug, Clone)]
pub struct CompiledV2Data {
    pub bundle_hash: String,
    pub data_hash: String,
    pub script_hash: String,
    pub mod_stack: Vec<String>,
    pub rules: RulesData,
    pub ai_weights: AiWeightsData,
    pub narrative_events: BTreeMap<String, NarrativeEventDef>,
    pub lut_registry: LutRegistrySpec,
    pub dense_id_tables: CatalogDenseIdTables,
    pub merged_json_root: Value,
    pub lua_sources: BTreeMap<String, String>,
}

const EMBED_CORE_RULES: &str = include_str!("../../../data/v2/rules/core_rules.json");
const EMBED_AI_WEIGHTS: &str = include_str!("../../../data/v2/ai/weights.json");
const EMBED_NARRATIVE_EVENTS: &str = include_str!("../../../data/v2/events/narrative_events.json");
const EMBED_LUTS: &str = include_str!("../../../data/v2/formulas/luts.json");

const EMBED_LUA_DAILY_CURVES: &str = include_str!("../../../scripts/v2/formulas/daily_curves.lua");
const EMBED_LUA_EVENTS: &str = include_str!("../../../scripts/v2/narrative/events.lua");

static OFFICIAL_BASE_CACHE: OnceLock<Arc<CompiledV2Data>> = OnceLock::new();

impl CompiledV2Data {
    /// Returns the compile-time embedded official base data+script bundle (cached in `OnceLock`).
    /// Eliminates ALL duplicated hardcoded Rust defaults!
    pub fn official_base() -> Arc<Self> {
        OFFICIAL_BASE_CACHE
            .get_or_init(|| {
                let mut merger = LayeredDataMerger::new();
                merger
                    .mount_base(
                        &["rules", "core_rules"],
                        "data/v2/rules/core_rules.json",
                        parse_strict_integer_json("data/v2/rules/core_rules.json", EMBED_CORE_RULES)
                            .expect("embedded core_rules.json must pass strict integer gate"),
                    )
                    .expect("mount core_rules");
                merger
                    .mount_base(
                        &["ai", "weights"],
                        "data/v2/ai/weights.json",
                        parse_strict_integer_json("data/v2/ai/weights.json", EMBED_AI_WEIGHTS)
                            .expect("embedded weights.json must pass strict integer gate"),
                    )
                    .expect("mount weights");
                merger
                    .mount_base(
                        &["events", "narrative_events"],
                        "data/v2/events/narrative_events.json",
                        parse_strict_integer_json(
                            "data/v2/events/narrative_events.json",
                            EMBED_NARRATIVE_EVENTS,
                        )
                        .expect("embedded narrative_events.json must pass strict integer gate"),
                    )
                    .expect("mount narrative_events");
                merger
                    .mount_base(
                        &["formulas"],
                        "data/v2/formulas/luts.json",
                        parse_strict_integer_json("data/v2/formulas/luts.json", EMBED_LUTS)
                            .expect("embedded luts.json must pass strict integer gate"),
                    )
                    .expect("mount luts");

                let mut lua_sources = BTreeMap::new();
                lua_sources.insert(
                    "formulas/daily_curves.lua".to_string(),
                    EMBED_LUA_DAILY_CURVES.to_string(),
                );
                lua_sources.insert(
                    "narrative/events.lua".to_string(),
                    EMBED_LUA_EVENTS.to_string(),
                );

                Arc::new(
                    Self::finalize_compiled(merger.root, lua_sources, vec!["base".to_string()])
                        .expect("embedded official_base must validate"),
                )
            })
            .clone()
    }

    /// Compile data + scripts from disk (`data/v2`, `scripts/v2`) plus optional mod directories.
    /// Falls back cleanly to embedded base files ONLY for missing base paths when `data_dir` does not exist.
    pub fn load_from_dirs(
        data_dir: &Path,
        scripts_dir: &Path,
        mod_dirs: &[PathBuf],
    ) -> Result<Arc<Self>, DataCompileError> {
        let mut merger = LayeredDataMerger::new();

        // Load base JSON files (prefer disk `data/v2/`, fallback to embedded official_base when running from temp cwd).
        let load_base_json = |rel: &str, embedded: &str| -> Result<Value, DataCompileError> {
            let p = data_dir.join(rel);
            if p.exists() {
                let raw = fs::read_to_string(&p).map_err(|e| DataCompileError::Io {
                    path: p.display().to_string(),
                    message: e.to_string(),
                })?;
                parse_strict_integer_json(&p.display().to_string(), &raw)
            } else {
                parse_strict_integer_json(rel, embedded)
            }
        };

        merger.mount_base(
            &["rules", "core_rules"],
            "rules/core_rules.json",
            load_base_json("rules/core_rules.json", EMBED_CORE_RULES)?,
        )?;
        merger.mount_base(
            &["ai", "weights"],
            "ai/weights.json",
            load_base_json("ai/weights.json", EMBED_AI_WEIGHTS)?,
        )?;
        merger.mount_base(
            &["events", "narrative_events"],
            "events/narrative_events.json",
            load_base_json("events/narrative_events.json", EMBED_NARRATIVE_EVENTS)?,
        )?;
        merger.mount_base(
            &["formulas"],
            "formulas/luts.json",
            load_base_json("formulas/luts.json", EMBED_LUTS)?,
        )?;

        // Load base Lua scripts.
        let mut lua_sources = BTreeMap::new();
        for (rel, embedded) in [
            ("formulas/daily_curves.lua", EMBED_LUA_DAILY_CURVES),
            ("narrative/events.lua", EMBED_LUA_EVENTS),
        ] {
            let p = scripts_dir.join(rel);
            let src = if p.exists() {
                fs::read_to_string(&p).map_err(|e| DataCompileError::Io {
                    path: p.display().to_string(),
                    message: e.to_string(),
                })?
            } else {
                embedded.to_string()
            };
            lua_sources.insert(rel.to_string(), src);
        }

        // Load and sort mods deterministically by (load_order, id).
        let mut parsed_mods: Vec<(ModManifest, PathBuf)> = Vec::new();
        for dir in mod_dirs {
            let mf_path = dir.join("manifest.json");
            let raw = fs::read_to_string(&mf_path).map_err(|e| DataCompileError::Io {
                path: mf_path.display().to_string(),
                message: e.to_string(),
            })?;
            let val = parse_strict_integer_json(&mf_path.display().to_string(), &raw)?;
            let manifest: ModManifest =
                serde_json::from_value(val).map_err(|e| DataCompileError::Validation {
                    file: mf_path.display().to_string(),
                    pointer: "/".to_string(),
                    message: format!("invalid manifest.json: {e}"),
                })?;
            parsed_mods.push((manifest, dir.clone()));
        }
        parsed_mods.sort_by(|a, b| a.0.load_order.cmp(&b.0.load_order).then_with(|| a.0.id.cmp(&b.0.id)));

        let mut mod_stack = vec!["base".to_string()];
        let mut loaded_ids: BTreeSet<String> = ["base".to_string()].into_iter().collect();

        for (mf, dir) in parsed_mods {
            for dep in &mf.dependencies {
                if !loaded_ids.contains(dep) {
                    return Err(DataCompileError::Validation {
                        file: dir.join("manifest.json").display().to_string(),
                        pointer: "/dependencies".to_string(),
                        message: format!("mod `{}` requires missing or later-loaded dependency `{dep}`", mf.id),
                    });
                }
            }
            let overrides: BTreeSet<String> = mf.overrides.iter().cloned().collect();

            // Apply `definitions/` (insert-only).
            let defs_dir = dir.join("definitions");
            if defs_dir.is_dir() {
                for (rel_path, full_path) in collect_sorted_files(&defs_dir, "json")? {
                    let raw = fs::read_to_string(&full_path).map_err(|e| DataCompileError::Io {
                        path: full_path.display().to_string(),
                        message: e.to_string(),
                    })?;
                    let doc = parse_strict_integer_json(&full_path.display().to_string(), &raw)?;
                    let stem_path = rel_path.trim_end_matches(".json");
                    let mount: Vec<&str> = stem_path.split('/').collect();
                    merger.apply_definition(&mf.id, &overrides, &mount, &full_path.display().to_string(), doc)?;
                }
            }

            // Apply `patches/` (`target` + `set`/`replace`/`remove`).
            let patches_dir = dir.join("patches");
            if patches_dir.is_dir() {
                for (_rel_path, full_path) in collect_sorted_files(&patches_dir, "json")? {
                    let raw = fs::read_to_string(&full_path).map_err(|e| DataCompileError::Io {
                        path: full_path.display().to_string(),
                        message: e.to_string(),
                    })?;
                    let doc = parse_strict_integer_json(&full_path.display().to_string(), &raw)?;
                    merger.apply_patch(&mf.id, &overrides, &full_path.display().to_string(), doc)?;
                }
            }

            // Overlay `scripts/` Lua sources.
            let mod_scripts = dir.join("scripts");
            if mod_scripts.is_dir() {
                for (rel_path, full_path) in collect_sorted_files(&mod_scripts, "lua")? {
                    let src = fs::read_to_string(&full_path).map_err(|e| DataCompileError::Io {
                        path: full_path.display().to_string(),
                        message: e.to_string(),
                    })?;
                    lua_sources.insert(rel_path, src);
                }
            }

            loaded_ids.insert(mf.id.clone());
            mod_stack.push(format!("{}@{}", mf.id, mf.version));
        }

        Ok(Arc::new(Self::finalize_compiled(
            merger.root,
            lua_sources,
            mod_stack,
        )?))
    }

    /// Reconstruct a `CompiledV2Data` deterministically from a persisted `V2BundleArchiveBlob`
    /// (for exact historical epoch replay in SQLite!).
    pub fn from_archive_blob(blob: &V2BundleArchiveBlob) -> Result<Arc<Self>, DataCompileError> {
        let compiled = Self::finalize_compiled(
            blob.merged_json_root.clone(),
            blob.lua_sources.clone(),
            blob.mod_stack.clone(),
        )?;
        if compiled.bundle_hash != blob.bundle_hash {
            return Err(DataCompileError::Validation {
                file: "v2_bundle_blobs".to_string(),
                pointer: "/bundle_hash".to_string(),
                message: format!(
                    "archived bundle hash mismatch: expected {}, computed {}",
                    blob.bundle_hash, compiled.bundle_hash
                ),
            });
        }
        Ok(Arc::new(compiled))
    }

    pub fn to_archive_blob(&self) -> V2BundleArchiveBlob {
        V2BundleArchiveBlob {
            bundle_hash: self.bundle_hash.clone(),
            data_hash: self.data_hash.clone(),
            script_hash: self.script_hash.clone(),
            mod_stack: self.mod_stack.clone(),
            merged_json_root: self.merged_json_root.clone(),
            lua_sources: self.lua_sources.clone(),
        }
    }

    /// Live hot-reload structural compatibility gate (`06_final_design.md §3.1`):
    /// Adding/removing/reordering catalog dense IDs requires a fresh room — NEVER silently shifts IDs!
    pub fn check_hot_reload_compatible(&self, staged: &Self) -> Result<(), DataCompileError> {
        if self.dense_id_tables != staged.dense_id_tables {
            return Err(DataCompileError::HotReloadIncompatible {
                message: "dense_id_tables changed (added/removed/reordered catalog IDs); live hot-reload refused — start a new room for structural mod changes".to_string(),
            });
        }
        Ok(())
    }

    fn finalize_compiled(
        merged_json_root: Value,
        lua_sources: BTreeMap<String, String>,
        mod_stack: Vec<String>,
    ) -> Result<Self, DataCompileError> {
        let rules: RulesData = serde_json::from_value(
            merged_json_root
                .pointer("/rules/core_rules")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "core_rules.json".to_string(),
                    pointer: "/rules/core_rules".to_string(),
                    message: "missing /rules/core_rules".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "core_rules.json".to_string(),
            pointer: "/rules/core_rules".to_string(),
            message: format!("invalid RulesData: {e}"),
        })?;
        rules.validate("core_rules.json")?;

        let ai_weights: AiWeightsData = serde_json::from_value(
            merged_json_root
                .pointer("/ai/weights")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "weights.json".to_string(),
                    pointer: "/ai/weights".to_string(),
                    message: "missing /ai/weights".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "weights.json".to_string(),
            pointer: "/ai/weights".to_string(),
            message: format!("invalid AiWeightsData: {e}"),
        })?;
        ai_weights.validate("weights.json")?;

        let narrative_events: BTreeMap<String, NarrativeEventDef> = serde_json::from_value(
            merged_json_root
                .pointer("/events/narrative_events")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "narrative_events.json".to_string(),
                    pointer: "/events/narrative_events".to_string(),
                    message: "missing /events/narrative_events".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "narrative_events.json".to_string(),
            pointer: "/events/narrative_events".to_string(),
            message: format!("invalid NarrativeEventDef map: {e}"),
        })?;
        for (k, ev) in &narrative_events {
            if &ev.id != k {
                return Err(DataCompileError::Validation {
                    file: "narrative_events.json".to_string(),
                    pointer: format!("/events/narrative_events/{k}/id"),
                    message: format!("event key `{k}` does not match id `{}`", ev.id),
                });
            }
            if ev.roll_max < ev.roll_min || ev.roll_max > 9_999 {
                return Err(DataCompileError::Validation {
                    file: "narrative_events.json".to_string(),
                    pointer: format!("/events/narrative_events/{k}/roll_max"),
                    message: format!("invalid roll window {}..={}", ev.roll_min, ev.roll_max),
                });
            }
        }

        let lut_registry: LutRegistrySpec = serde_json::from_value(
            merged_json_root
                .pointer("/formulas")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "luts.json".to_string(),
                    pointer: "/formulas".to_string(),
                    message: "missing /formulas".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "luts.json".to_string(),
            pointer: "/formulas".to_string(),
            message: format!("invalid LutRegistrySpec: {e}"),
        })?;
        for (name, spec) in &lut_registry.luts_1d {
            if spec.x_max <= spec.x_min || spec.y_max < spec.y_min || spec.max_residual_bp < 0 {
                return Err(DataCompileError::Validation {
                    file: "luts.json".to_string(),
                    pointer: format!("/formulas/luts_1d/{name}"),
                    message: "invalid LUT 1D domain/envelope".to_string(),
                });
            }
        }

        let dense_id_tables = CatalogDenseIdTables {
            narrative_event_ids: narrative_events.keys().cloned().collect(),
            lut_1d_ids: lut_registry.luts_1d.keys().cloned().collect(),
            ground_unit_ids: Vec::new(),
        };

        // Deterministic canonical hashes (serde_json::Map defaults to BTreeMap -> canonical key order!).
        let canonical_json_bytes = serde_json::to_vec(&merged_json_root).map_err(|e| {
            DataCompileError::Validation {
                file: "<merged>".to_string(),
                pointer: "/".to_string(),
                message: e.to_string(),
            }
        })?;
        let data_hash = crate::hash::sha256_hex(&canonical_json_bytes);

        let mut script_hasher = Sha256::new();
        for (k, v) in &lua_sources {
            script_hasher.update(k.as_bytes());
            script_hasher.update(b"\0");
            script_hasher.update(v.as_bytes());
            script_hasher.update(b"\0");
        }
        let script_hash = bytes_to_hex(&script_hasher.finalize());

        let mut bundle_hasher = Sha256::new();
        bundle_hasher.update(data_hash.as_bytes());
        bundle_hasher.update(b":");
        bundle_hasher.update(script_hash.as_bytes());
        let bundle_hash = bytes_to_hex(&bundle_hasher.finalize());

        Ok(Self {
            bundle_hash,
            data_hash,
            script_hash,
            mod_stack,
            rules,
            ai_weights,
            narrative_events,
            lut_registry,
            dense_id_tables,
            merged_json_root,
            lua_sources,
        })
    }

    /// Export lightweight JSON catalog/schema metadata for `/api/v2/catalog` and `sc-cli catalog`.
    pub fn catalog_summary_json(&self) -> Value {
        json!({
            "bundle_hash": self.bundle_hash,
            "data_hash": self.data_hash,
            "script_hash": self.script_hash,
            "mod_stack": self.mod_stack,
            "dense_id_tables": self.dense_id_tables,
            "lua_scripts": self.lua_sources.keys().collect::<Vec<_>>(),
            "rules": self.rules,
            "ai_weights": self.ai_weights,
            "narrative_events_count": self.narrative_events.len(),
            "luts_1d_count": self.lut_registry.luts_1d.len(),
        })
    }
}

fn bytes_to_hex(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn collect_sorted_files(root: &Path, ext: &str) -> Result<Vec<(String, PathBuf)>, DataCompileError> {
    let mut out = Vec::new();
    walk_dir(root, root, ext, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    ext: &str,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), DataCompileError> {
    let entries = fs::read_dir(dir).map_err(|e| DataCompileError::Io {
        path: dir.display().to_string(),
        message: e.to_string(),
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| DataCompileError::Io {
            path: dir.display().to_string(),
            message: e.to_string(),
        })?;
        let path = entry.path();
        if path.is_dir() {
            walk_dir(root, &path, ext, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_base_compiles_deterministically_with_nonempty_hashes() {
        let a = CompiledV2Data::official_base();
        let b = CompiledV2Data::official_base();
        assert_eq!(a.bundle_hash, b.bundle_hash);
        assert_eq!(a.bundle_hash.len(), 64);
        assert_eq!(a.rules.procurement_horizon_days, 360);
        assert_eq!(a.ai_weights.corp_rfq_markup_bp, 12_200);
        assert_eq!(a.narrative_events.len(), 5);
        assert_eq!(a.lut_registry.luts_1d.len(), 2);
        // Roundtrip archive blob preserves exact bundle_hash.
        let blob = a.to_archive_blob();
        let restored = CompiledV2Data::from_archive_blob(&blob).unwrap();
        assert_eq!(restored.bundle_hash, a.bundle_hash);
    }

    #[test]
    fn unit_bitset_handles_128_units_stack_copy() {
        let mut bs = UnitBitSet::EMPTY;
        bs.insert(0);
        bs.insert(63);
        bs.insert(64);
        bs.insert(127);
        assert_eq!(bs.count(), 4);
        assert!(bs.contains(0));
        assert!(bs.contains(63));
        assert!(bs.contains(64));
        assert!(bs.contains(127));
        assert!(!bs.contains(1));
        assert_eq!(std::mem::size_of::<UnitBitSet>(), 16);
    }
}
