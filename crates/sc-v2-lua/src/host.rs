//! Resident `SeatHost` Lua VM + Transient `TruthHost` Batch LUT Baker (`06_final_design.md §2`).
//!
//! Architecture invariants:
//! - ONE resident `SeatHost` VM per room (32 MiB cap, month-end `gc_collect()`).
//! - `TruthHost` is instantiated transiently ONLY for batch LUT baking (`< 3 ms`) and cosmic physics,
//!   then dropped immediately (zero duplicate resident VM RAM!).
//! - 0-Tick dry-run validation runs strictly on a throwaway validation VM.
//! - Pre-verified bytecode chunks are cached immutably so every call runs cleanly and deterministically.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use mlua::{Function, Lua, RegistryKey, Table, Value};
use serde::{Deserialize, Serialize};

use sc_v2_data::ops::lut::{BakedLut1D, BakedLut2D, BakedLutBank, ExprNode, FormulaExprDag};
use sc_v2_data::types::CompiledV2Data;

use crate::cosmos::{
    generate_cosmic_truth_transient, sample_cosmic_observation_transient,
    science_ai_input_to_lua_table, CorpScienceAiCandidate, CorpScienceAiInput, CorpScienceAiPlan,
    CosmicLawTruth, CosmosSampleRequest, ObservationOutcome, CORP_SCIENCE_AI_SCRIPT,
    COSMOS_EVAL_SCRIPT, COSMOS_GENERATE_SCRIPT,
};
use crate::sandbox::{
    compile_and_verify_chunk, create_hardened_v2_lua, eval_verified_chunk, from_lua_value,
    json_to_lua_value_cached, GasController, DEFAULT_HOOK_GAS_INSTRUCTIONS,
    DEFAULT_VM_MEMORY_LIMIT_BYTES,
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

/// Read-only monthly fact slice passed into `scripts/v2/directors/swarm_director.lua`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

/// Typed action emitted by `scripts/v2/directors/swarm_director.lua` and committed via Rust `ValidatedAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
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
        #[serde(default)]
        archived_gene_baseline_bp: u32,
    },
    LaunchRecurringBreach {
        strain_id: String,
        scale_bp: i64,
        #[serde(default)]
        archived_gene_baseline_bp: u32,
    },
    UpdateScale {
        scale_bp: i64,
    },
}

/// Per-faction read-only fact passed into `scripts/v2/directors/wild_director.lua`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WildDirectorFactionFact {
    pub id: String,
    pub purged: bool,
    pub ready_to_launch: bool,
    pub half_slot_cost: u8,
    pub resurgence_due_month: u32,
    pub resurgence_roll_bp: i64,
}

/// Aggregated Ascension blowback intent passed into `scripts/v2/directors/wild_director.lua`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildDirectorAscensionIntent {
    pub faction_id: String,
    pub route_id: String,
    pub source_polity_id: String,
    pub target_system_id: String,
    pub pressure_bp: u16,
}

/// Read-only monthly fact slice passed into `scripts/v2/directors/wild_director.lua`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    pub factions: BTreeMap<String, WildDirectorFactionFact>,
    #[serde(default)]
    pub ascension_intents: Vec<WildDirectorAscensionIntent>,
}

/// Typed action emitted by `scripts/v2/directors/wild_director.lua` and committed via Rust `ValidatedAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum WildDirectorDecision {
    UpdatePowerScale {
        wild_power_scale_bp: i64,
    },
    ScheduleResurgence {
        faction_id: String,
        due_month: u32,
    },
    ExecuteResurgence {
        faction_id: String,
        wild_power_scale_bp: i64,
    },
    AuthorizeRotationCrusade {
        faction_id: String,
        wild_power_scale_bp: i64,
    },
    AuthorizeAscensionOutbreak {
        faction_id: String,
        route_id: String,
        target_polity_id: String,
        target_system_id: String,
        wild_power_scale_bp: i64,
        localized: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
struct LuaBakedCurveDef {
    name: String,
    root: u16,
    nodes: Vec<ExprNode>,
    #[serde(default)]
    breakpoints: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
struct LuaBakedMatrixDef {
    name: String,
    rows: usize,
    cols: usize,
    values: Vec<i32>,
}

/// Resident deterministic Lua runtime for a single room (or benchmark instance).
pub struct V2LuaRuntime {
    data: Arc<CompiledV2Data>,
    luts: Arc<BakedLutBank>,
    /// Interned Lua object field-name keys (`<= 48` bytes, capped at `4096`) for `seat_vm`.
    /// CRITICAL DROP ORDER: `key_cache`, `cached_fns`, and `cached_modules` MUST be declared
    /// BEFORE `seat_vm` so every `mlua::String` and `RegistryKey` handle drops while `seat_vm` is alive.
    key_cache: RefCell<BTreeMap<String, mlua::String>>,
    /// Two-level `(script_path -> fn_name -> RegistryKey)` cache avoiding tuple `String` allocation on hit.
    cached_fns: RefCell<BTreeMap<String, BTreeMap<String, RegistryKey>>>,
    /// Pre-evaluated pure immutable module tables (safe by `OP_SETUPVAL == 0` bytecode gate)
    /// so monthly policy hooks invoke module functions in O(1) without reloading bytecode.
    cached_modules: BTreeMap<String, RegistryKey>,
    seat_vm: Lua,
    seat_gas: GasController,
    verified_chunks: BTreeMap<String, Vec<u8>>,
}

impl V2LuaRuntime {
    /// Validate ALL Lua scripts via bytecode gate, batch-bake `BakedLutBank` on a transient
    /// `TruthHost` VM (`< 3 ms`), and boot a single resident `SeatHost` VM.
    pub fn compile_and_bake(data: Arc<CompiledV2Data>) -> Result<Self, LuaHostError> {
        let (luts, verified_chunks) = bake_luts_on_transient_truth_host(&data)?;
        Self::boot_seat_host_with_verified(data, luts, verified_chunks)
    }

    /// Boot a resident `SeatHost` VM reusing an already-baked `Arc<BakedLutBank>` (zero double baking!).
    pub fn from_compiled_with_luts(
        data: Arc<CompiledV2Data>,
        luts: Arc<BakedLutBank>,
    ) -> Result<Self, LuaHostError> {
        let (verify_vm, _) =
            create_hardened_v2_lua(&data.merged_json_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
        let mut verified_chunks = BTreeMap::new();
        for (rel_path, src) in &data.lua_sources {
            let bc = compile_and_verify_chunk(&verify_vm, rel_path, src)?;
            verified_chunks.insert(rel_path.clone(), bc);
        }
        drop(verify_vm);
        Self::boot_seat_host_with_verified(data, luts, verified_chunks)
    }

    fn boot_seat_host_with_verified(
        data: Arc<CompiledV2Data>,
        luts: Arc<BakedLutBank>,
        verified_chunks: BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, LuaHostError> {
        let (seat_vm, seat_gas) =
            create_hardened_v2_lua(&data.merged_json_root, DEFAULT_VM_MEMORY_LIMIT_BYTES)?;
        let mut cached_modules = BTreeMap::new();
        for (rel_path, chunk) in &verified_chunks {
            if rel_path.starts_with("formulas/") || rel_path.starts_with("cosmos/") {
                continue;
            }
            let module: Table = eval_verified_chunk(
                &seat_vm,
                &seat_gas,
                rel_path,
                chunk,
                DEFAULT_HOOK_GAS_INSTRUCTIONS,
            )?;
            let key = seat_vm
                .create_registry_value(module)
                .map_err(|e| LuaHostError::Lua(format!("cache module {rel_path} failed: {e}")))?;
            cached_modules.insert(rel_path.clone(), key);
        }
        Ok(Self {
            data,
            luts,
            key_cache: RefCell::new(BTreeMap::new()),
            cached_fns: RefCell::new(BTreeMap::new()),
            cached_modules,
            seat_vm,
            seat_gas,
            verified_chunks,
        })
    }

    #[inline]
    fn get_cached_module(&self, script_path: &str) -> Result<Table, LuaHostError> {
        let key = self
            .cached_modules
            .get(script_path)
            .ok_or_else(|| LuaHostError::MissingScript(script_path.to_string()))?;
        self.seat_vm
            .registry_value::<Table>(key)
            .map_err(|e| LuaHostError::Lua(format!("load cached module {script_path}: {e}")))
    }

    #[inline]
    fn get_cached_function(
        &self,
        script_path: &str,
        fn_name: &str,
    ) -> Result<Function, LuaHostError> {
        let cached = self
            .cached_fns
            .borrow()
            .get(script_path)
            .and_then(|fns| fns.get(fn_name))
            .map(|key| {
                self.seat_vm.registry_value::<Function>(key).map_err(|e| {
                    LuaHostError::Lua(format!("load cached fn {script_path}:{fn_name}: {e}"))
                })
            });
        if let Some(res) = cached {
            return res;
        }
        let module: Table = self.get_cached_module(script_path)?;
        let func: Function = module
            .get(fn_name)
            .map_err(|e| LuaHostError::Lua(format!("{script_path} missing {fn_name}: {e}")))?;
        let key = self
            .seat_vm
            .create_registry_value(&func)
            .map_err(|e| {
                LuaHostError::Lua(format!("cache fn {script_path}:{fn_name} failed: {e}"))
            })?;
        self.cached_fns
            .borrow_mut()
            .entry(script_path.to_owned())
            .or_default()
            .insert(fn_name.to_owned(), key);
        Ok(func)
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
        // Smoke-test both Layer-2 crisis directors on the throwaway validation VM!
        let _ = runtime.evaluate_swarm_director(&SwarmDirectorInput {
            enabled: true,
            month: 600,
            stage: "purged".to_string(),
            trigger_month: 540,
            next_trigger_month: 0,
            cycle_count: 1,
            intensity_bp: 10_000,
            active_strain_id: "chitin_carapace".to_string(),
            active_warship_power: 18_000_000,
            composite_power: 30_000_000,
            avg_tech_fom_bp: 11_000,
            unscaled_wave_power: 10_000_000,
            wave_divider: 3,
            recurrence_roll_bp: 5_000,
            strain_roll_bp: 3,
        })?;
        let _ = runtime.evaluate_wild_director(&WildDirectorInput {
            enabled: true,
            awakened: true,
            month: 120,
            composite_power: 30_000_000,
            avg_tech_fom_bp: 10_500,
            swarm_active_or_tremors: false,
            max_half_slots: 4,
            used_half_slots: 0,
            rotation_queue: vec!["ironfang_holds".to_string()],
            factions: BTreeMap::new(),
            ascension_intents: Vec::new(),
        })?;
        // Smoke-test Layer-B procedural cosmos scripts on a transient `TruthHost` whenever bundled.
        if runtime.verified_chunks.contains_key(COSMOS_GENERATE_SCRIPT)
            && runtime.verified_chunks.contains_key(COSMOS_EVAL_SCRIPT)
        {
            let truth = generate_cosmic_truth_transient(
                &runtime.data,
                "dry_run_genesis",
                "dry_run_map",
                "dry_run_secret",
            )?;
            let _ = sample_cosmic_observation_transient(
                &runtime.data,
                &truth,
                &CosmosSampleRequest {
                    domain_id: "magnetic_torch_propulsion".to_string(),
                    x1_bp: 2_400,
                    x2_bp: 5_000,
                    scale_bp: 10_000,
                    material_id: "superalloy".to_string(),
                    u1_bp: 0,
                    u2_bp: 0,
                    noise_roll_bp: 0,
                    noise_tier: 0,
                },
            )?;
            let _ = sample_cosmic_observation_transient(
                &runtime.data,
                &truth,
                &CosmosSampleRequest {
                    domain_id: "magnetic_torch_propulsion".to_string(),
                    x1_bp: 8_200,
                    x2_bp: 5_000,
                    scale_bp: 10_000,
                    material_id: "superalloy".to_string(),
                    u1_bp: 5_000,
                    u2_bp: 0,
                    noise_roll_bp: 0,
                    noise_tier: 1,
                },
            )?;
        }
        // Smoke-test Layer-B MegaCorp science AI on the throwaway validation `SeatHost` whenever bundled.
        if runtime.verified_chunks.contains_key(CORP_SCIENCE_AI_SCRIPT) {
            let _ = runtime.evaluate_corp_science_ai(&CorpScienceAiInput {
                corp_id: 1,
                cash_milli: 250_000,
                cash_floor_milli: 100_000,
                probe_cost_milli: 50_000,
                month: 12,
                monthly_loss_budget: 2,
                monthly_losses_used: 0,
                focus_domains: vec!["magnetic_torch_propulsion".to_string()],
                feedstock_cheap_domains: vec!["keel_gravity_materials".to_string()],
                patent_crowding_bp_by_domain: BTreeMap::new(),
                candidate_probes: vec![CorpScienceAiCandidate {
                    id: "dry_run_probe".to_string(),
                    domain_id: "magnetic_torch_propulsion".to_string(),
                    x1_bp: 7_200,
                    x2_bp: 5_000,
                    material_id: "superalloy".to_string(),
                    scale_bp: 10_000,
                    pred_y_bp: 11_800,
                    uncertainty_bp: 2_000,
                    p_fail_est_bp: 1_000,
                    p_fail_lower_bp: 500,
                    is_confirmation: false,
                    is_anomaly_followup: false,
                    current_fom_bp: 10_800,
                    ceiling_bp: 13_400,
                }],
            })?;
        }
        // Smoke-test P3 domain policy scripts on the throwaway validation `SeatHost` whenever bundled!
        for (script, fn_name, sample) in [
            (
                "governance/vassal_governor.lua",
                "evaluate_planet_plan",
                serde_json::json!({"is_feudal": true, "retention_bp": 4500, "population": 1400, "infra_score_bp": 11800, "academy_level": 1, "at_war": false, "has_unrest": false}),
            ),
            (
                "economy/peacetime_policy.lua",
                "recommend_preset",
                serde_json::json!({"at_war": false, "swarm_or_wild_imminent": false, "eligible_ship_count": 3, "treasury_milli": 5000000, "monthly_net_cashflow_milli": 200000, "developing_colonies": 2, "high_corruption_provinces": 0, "border_tension_bp": 1000}),
            ),
            (
                "world/parliament_rebellion.lua",
                "evaluate_polity_politics",
                serde_json::json!({"is_republic": false, "at_war": true, "war_support_bp": 3200, "max_planet_fatigue_bp": 6000, "pact_member_count": 2, "pact_avg_grievance_bp": 6500, "pact_has_closed_supply_loop": true, "governor_member_count": 2, "noble_member_count": 0}),
            ),
            (
                "world/blind_box_and_voyagers.lua",
                "roll_encounter_weights",
                serde_json::json!({"route_remoteness_bp": 6500, "cargo_and_ship_value_cr": 4500, "thermal_signature_bp": 5500, "sensor_rating_bp": 6000}),
            ),
            (
                "world/blind_box_and_voyagers.lua",
                "choose_voyager_upgrade_focus",
                serde_json::json!({"recent_hazards": 1, "avg_trade_hops": 6, "cargo_util_bp": 7500, "sensor_rating_bp": 6000}),
            ),
            (
                "ai/sovereign_and_corp_ai.lua",
                "evaluate_sovereign_strategy",
                serde_json::json!({"at_war": false, "swarm_active": false, "treasury_milli": 4000000, "private_capital_index_bp": 9000, "top_hegemon_share_bp": 2200, "own_power_share_bp": 1600, "avg_war_fatigue_bp": 500, "avg_fleet_age_months": 60}),
            ),
            (
                "ai/sovereign_and_corp_ai.lua",
                "evaluate_corp_strategy",
                serde_json::json!({"cash_milli": 2200000, "private_capital_index_bp": 11500, "corp_forced_broad_rd": false, "top_own_gen": 3, "month": 30, "active_backlog_jobs": 2}),
            ),
            (
                "ai/sovereign_and_corp_ai.lua",
                "compute_prm_doctrine_payoffs",
                serde_json::json!({"heavy_armor_pd_share_bp": 4000, "boarding_assault_share_bp": 1000, "missile_wolfpack_share_bp": 1000, "hollow_megabay_capital_share_bp": 1000, "spinal_kinetic_share_bp": 1500, "thermal_sweeper_share_bp": 500, "bio_swarm_share_bp": 0, "peacetime_logistics_opportunity_bp": 1000, "own_tech_bonuses_bp": [100, 100, 100, 100, 100]}),
            ),
            (
                "ai/sovereign_and_corp_ai.lua",
                "evaluate_rfq_bid_margin",
                serde_json::json!({"is_monopoly_hull": true, "at_war": false, "low_cash": false}),
            ),
            (
                "combat/combat_rules.lua",
                "compute_human_intel_modifiers",
                serde_json::json!({"intel_depth_bp": 6000, "observed_kin_resist_bp": 2400, "observed_thm_resist_bp": 800, "observed_pd_ratio_bp": 1000}),
            ),
            (
                "combat/combat_rules.lua",
                "classify_counter_strategy",
                serde_json::json!({"is_void_swarm": false, "intel_depth_bp": 5000, "observed_missile_bp": 4000, "observed_thermal_bp": 1000, "observed_kinetic_bp": 2000, "observed_heavy_armor_bp": 1500}),
            ),
            (
                "combat/combat_rules.lua",
                "compute_bio_excision_gain",
                serde_json::json!({"is_battleship": true, "eff_before_bp": 2000, "galaxy_used_bp": 500, "polity_used_bp": 500}),
            ),
            (
                "combat/combat_rules.lua",
                "evaluate_starbase_and_siege_policy",
                serde_json::json!({"cap_swarm_occ": true, "swarm_present": false, "cap_devoured": false, "cap_occupied_any": true, "capital_occupied_months": 3}),
            ),
            (
                "shipbuilding/maintenance_and_trials.lua",
                "allocate_convex_maintenance_rationing",
                serde_json::json!({"target_budget_milli": 50000, "parts": [{"id": "p1", "category": "cabin", "quantity": 1, "billable": true, "full_fee_milli": 40000}, {"id": "p2", "category": "reactor", "quantity": 1, "billable": true, "full_fee_milli": 40000}]}),
            ),
            (
                "shipbuilding/maintenance_and_trials.lua",
                "compute_duane_reliability",
                serde_json::json!({"initial_rel_bp": 7000, "target_mature_rel_bp": 9600, "bench_cycles": 2, "sea_trial_cycles": 1, "combat_cycles": 0, "service_part_months": 48}),
            ),
            (
                "shipbuilding/ship_pricing_and_revision.lua",
                "apply_targeted_design_revision",
                serde_json::json!({"directive": "boost_thermal_anti_swarm", "estimated_cost_milli": 2000000, "armor_milli": 30000, "max_hp_milli": 180000, "delta_v_milli": 6000, "accel_milli": 1800, "pd_intercept_milli": 0, "firepower_milli": 140000, "penetration_milli": 60000, "ew_power_bp": 1200, "reliability_bp": 8800}),
            ),
            (
                "shipbuilding/ship_pricing_and_revision.lua",
                "compute_component_diff_refit_quote",
                serde_json::json!({"scaled_hull_labor": 12000, "changed_subsystem_share_bp": 2400, "changed_parts_count": 3, "daily_labor": 30, "new_parts_bom_cost_milli": 450000, "old_parts_salvage_credit_milli": 110000, "daily_berth_opex_milli": 1200, "monopoly_markup_bp": 13500, "tech_premium_bp": 1800, "active_frontiers": 2, "keel_changed": false}),
            ),
            (
                "shipbuilding/ship_pricing_and_revision.lua",
                "compute_bare_hull_outfitting_params",
                serde_json::json!({"full_labor": 12000, "has_revision": true, "agreed_price_milli": 3200000}),
            ),
            (
                "commands/custom_actions.lua",
                "execute_action",
                serde_json::json!({"action_id": "set_seat_custom_note", "seat_role": "lord", "polity_id": "pol_0", "params": {"tag": "smoke", "value": "ok"}}),
            ),
            (
                "shipbuilding/hull_topology_rules.lua",
                "validate_custom_deck_constraints",
                serde_json::json!({"chassis": "titan", "legacy_topology_v1": false, "service_trunk_count": 2, "bridge_adjacent_to_magazine": false}),
            ),
            (
                "ui/view_extensions.lua",
                "project_seat_ui",
                serde_json::json!({"seat_role": "lord", "treasury_milli": 5000000, "monthly_tax_milli": 200000, "monthly_expense_milli": 100000, "owned_systems": 3, "fleet_count": 2}),
            ),
            (
                "ui/tutorials_and_keyframes.lua",
                "evaluate_lord_tutorial",
                serde_json::json!({"player_surveyed": 2, "player_owned_sys": 1, "player_owned_or_col_planets": 1}),
            ),
            (
                "ui/tutorials_and_keyframes.lua",
                "should_trigger_keyframe_slowdown",
                serde_json::json!({"events": ["【跳帮警报】第 1 舰队遭遇接舷"]}),
            ),
        ] {
            if runtime.verified_chunks.contains_key(script) {
                let _ = runtime.eval_json_policy_value(script, fn_name, &sample)?;
            }
        }
        let module = "science/vendors_and_regional.lua";
        for (name, ctx, field) in [
            (
                "compute_probe_observed_fom_bp",
                serde_json::json!({"measured_y_bp": 12000}),
                "next_fom_bp",
            ),
            (
                "compute_achievable_ceiling_and_advance",
                serde_json::json!({"focus_share_bp": 5000, "monthly_budget_milli": 90000}),
                "raw_ceiling_bp",
            ),
            (
                "synthesize_frontier_unlock_profile",
                serde_json::json!({"gen":2,"fom_bp":11000}),
                "sku_tuning_bp",
            ),
            (
                "evaluate_private_innovation_climate_and_vc",
                serde_json::json!({}),
                "private_capital_index_bp",
            ),
            (
                "evaluate_civilian_demand_and_vendor_choice",
                serde_json::json!({}),
                "to_order",
            ),
            (
                "evaluate_vendor_quotes_pnl_and_antimonopoly",
                serde_json::json!({}),
                "per_hull_upfront_milli",
            ),
            (
                "evaluate_vendor_quotes_pnl_and_antimonopoly",
                serde_json::json!({"mode":"pnl"}),
                "net_profit_milli",
            ),
            (
                "clamp_and_synthesize_regional_specs",
                serde_json::json!({"mode":"clamp_t3","is_warship":true}),
                "max_hp_milli",
            ),
            (
                "evaluate_regional_rfq_and_competition",
                serde_json::json!({"mode":"score_raw"}),
                "raw_score_bp",
            ),
            (
                "evaluate_regional_operations_and_month",
                serde_json::json!({"mode":"monthly_rd","yard_balance_milli":1_000_000_000}),
                "next_progress_milli",
            ),
        ] {
            let out = runtime.eval_json_policy_value(module, name, &ctx)?;
            if name == "evaluate_regional_operations_and_month" && out["funded"] == false {
                continue;
            }
            if out[field].as_i64().is_none() {
                return Err(LuaHostError::Lua(format!(
                    "{module}:{name} missing integer {field}"
                )));
            }
        }
        // A delivery and its month-end rollup must use the same exhaustive stage table.
        let stages = runtime
            .luts
            .rule_at("/regional_daily/atrophy")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| LuaHostError::Lua("missing baked regional atrophy table".into()))?;
        let catch_all = |row: &serde_json::Value| {
            ["below", "idle", "lost"]
                .iter()
                .all(|key| row.get(*key).is_none())
        };
        if !stages.last().is_some_and(catch_all)
            || stages.iter().any(|row| {
                !matches!(
                    row["stage"].as_str(),
                    Some("healthy" | "rusting" | "atrophied" | "hollowed_out")
                ) || ["below", "idle", "lost"]
                    .iter()
                    .any(|key| row.get(*key).is_some_and(|v| v.as_i64().is_none()))
            })
        {
            return Err(LuaHostError::Lua("invalid regional atrophy table".into()));
        }
        let rat_out = runtime.eval_json_policy_value(
            "shipbuilding/maintenance_and_trials.lua",
            "allocate_convex_maintenance_rationing",
            &serde_json::json!({
                "target_budget_milli": 50000,
                "parts": [
                    {"id": "p1", "category": "cabin", "quantity": 1, "billable": true, "full_fee_milli": 40000},
                    {"id": "p2", "category": "reactor", "quantity": 1, "billable": true, "full_fee_milli": 40000}
                ]
            }),
        )?;
        let valid_int_arr = |v: Option<&serde_json::Value>, len: usize| -> bool {
            v.and_then(serde_json::Value::as_array)
                .is_some_and(|a| a.len() == len && a.iter().all(|x| x.as_i64().is_some()))
        };
        if !valid_int_arr(rat_out.get("funding_bp"), 2)
            || !valid_int_arr(rat_out.get("effective_perf_bp"), 2)
            || rat_out
                .get("hull_deferred_maint_perf_bp")
                .and_then(serde_json::Value::as_i64)
                .is_none()
        {
            return Err(LuaHostError::Lua(
                "shipbuilding/maintenance_and_trials.lua:allocate_convex_maintenance_rationing returned invalid schema"
                    .into(),
            ));
        }
        let duane_out = runtime.eval_json_policy_value(
            "shipbuilding/maintenance_and_trials.lua",
            "compute_duane_reliability",
            &serde_json::json!({
                "initial_rel_bp": 7000,
                "target_mature_rel_bp": 9600,
                "bench_cycles": 2,
                "sea_trial_cycles": 1,
                "combat_cycles": 0,
                "service_part_months": 48
            }),
        )?;
        if duane_out
            .get("matured_rel_bp")
            .and_then(serde_json::Value::as_i64)
            .is_none()
            || duane_out
                .get("maturity_bp")
                .and_then(serde_json::Value::as_i64)
                .is_none()
        {
            return Err(LuaHostError::Lua(
                "shipbuilding/maintenance_and_trials.lua:compute_duane_reliability returned invalid schema"
                    .into(),
            ));
        }
        for (script, name, input, field) in [
            (
                "shipbuilding/maintenance_and_trials.lua",
                "compute_reliability_upkeep_mult",
                serde_json::json!({"reliability_bp": 9000, "wear_bp": 200}),
                "/mult_bp",
            ),
            (
                "shipbuilding/admiralty_pitch.lua",
                "compute_ship_capability_score",
                serde_json::json!({"armor_milli": 10000}),
                "/score",
            ),
            (
                "economy/peacetime_policy.lua",
                "settle_peacetime_ships_month_batch",
                serde_json::json!({"ships": [{"mode":"combat_standby"}]}),
                "/results/0",
            ),
        ] {
            let result = runtime.eval_json_policy_value(script, name, &input)?;
            if result.pointer(field).is_none() {
                return Err(LuaHostError::Lua(format!(
                    "{script}:{name} missing {field}"
                )));
            }
        }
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
        let eval_fn: Function =
            self.get_cached_function("narrative/events.lua", "evaluate_month")?;

        let ctx_tbl = self
            .seat_vm
            .create_table_with_capacity(0, 8)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("month", i64::from(input.month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("month_roll", i64::from(input.month_roll)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("system_count", i64::from(input.system_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("operational_planets", i64::from(input.operational_planets)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("governor_count", i64::from(input.governor_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("noble_house_count", i64::from(input.noble_house_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("corp_shipyard_bays", i64::from(input.corp_shipyard_bays)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        if let Some(ref last) = input.last_monthly_event_id {
            ctx_tbl.raw_set("last_monthly_event_id", last.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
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

    /// Evaluate `scripts/v2/directors/swarm_director.lua` at Slot `9b` on the resident `SeatHost` VM.
    pub fn evaluate_swarm_director(
        &self,
        input: &SwarmDirectorInput,
    ) -> Result<SwarmDirectorDecision, LuaHostError> {
        let eval_fn: Function =
            self.get_cached_function("directors/swarm_director.lua", "evaluate_month")?;

        let ctx_tbl = self
            .seat_vm
            .create_table_with_capacity(0, 15)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("enabled", input.enabled).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("month", i64::from(input.month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("stage", input.stage.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("trigger_month", i64::from(input.trigger_month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("next_trigger_month", i64::from(input.next_trigger_month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("cycle_count", i64::from(input.cycle_count)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("intensity_bp", i64::from(input.intensity_bp)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("active_strain_id", input.active_strain_id.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("active_warship_power", input.active_warship_power).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("composite_power", input.composite_power).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("avg_tech_fom_bp", input.avg_tech_fom_bp).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("unscaled_wave_power", input.unscaled_wave_power).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("wave_divider", input.wave_divider).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("recurrence_roll_bp", input.recurrence_roll_bp).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("strain_roll_bp", input.strain_roll_bp).map_err(|e| LuaHostError::Lua(e.to_string()))?;

        self.seat_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let raw: Value = eval_fn.call(ctx_tbl).map_err(|e| {
            LuaHostError::Lua(format!("directors/swarm_director.lua evaluate_month failed: {e}"))
        })?;
        from_lua_value(&self.seat_vm, raw)
    }

    /// Evaluate `scripts/v2/directors/wild_director.lua` at Slot `11b` on the resident `SeatHost` VM.
    pub fn evaluate_wild_director(
        &self,
        input: &WildDirectorInput,
    ) -> Result<Vec<WildDirectorDecision>, LuaHostError> {
        let eval_fn: Function =
            self.get_cached_function("directors/wild_director.lua", "evaluate_month")?;

        let ctx_tbl = self
            .seat_vm
            .create_table_with_capacity(0, 10)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("enabled", input.enabled).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("awakened", input.awakened).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("month", i64::from(input.month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("composite_power", input.composite_power).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("avg_tech_fom_bp", input.avg_tech_fom_bp).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("swarm_active_or_tremors", input.swarm_active_or_tremors).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("max_half_slots", i64::from(input.max_half_slots)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        ctx_tbl.raw_set("used_half_slots", i64::from(input.used_half_slots)).map_err(|e| LuaHostError::Lua(e.to_string()))?;

        let rq_tbl = self
            .seat_vm
            .create_table_with_capacity(input.rotation_queue.len(), 0)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        for (i, fid) in input.rotation_queue.iter().enumerate() {
            rq_tbl.raw_set((i + 1) as i64, fid.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        }
        ctx_tbl.raw_set("rotation_queue", rq_tbl).map_err(|e| LuaHostError::Lua(e.to_string()))?;

        let fac_tbl = self
            .seat_vm
            .create_table_with_capacity(0, input.factions.len())
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        for (fid, f) in &input.factions {
            let row = self
                .seat_vm
                .create_table_with_capacity(0, 6)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("id", f.id.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("purged", f.purged).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("ready_to_launch", f.ready_to_launch).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("half_slot_cost", i64::from(f.half_slot_cost)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("resurgence_due_month", i64::from(f.resurgence_due_month)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("resurgence_roll_bp", f.resurgence_roll_bp).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            fac_tbl.raw_set(fid.as_str(), row).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        }
        ctx_tbl.raw_set("factions", fac_tbl).map_err(|e| LuaHostError::Lua(e.to_string()))?;

        let asc_tbl = self
            .seat_vm
            .create_table_with_capacity(input.ascension_intents.len(), 0)
            .map_err(|e| LuaHostError::Lua(e.to_string()))?;
        for (i, intent) in input.ascension_intents.iter().enumerate() {
            let row = self
                .seat_vm
                .create_table_with_capacity(0, 5)
                .map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("faction_id", intent.faction_id.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("route_id", intent.route_id.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("source_polity_id", intent.source_polity_id.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("target_system_id", intent.target_system_id.as_str()).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            row.raw_set("pressure_bp", i64::from(intent.pressure_bp)).map_err(|e| LuaHostError::Lua(e.to_string()))?;
            asc_tbl.raw_set((i + 1) as i64, row).map_err(|e| LuaHostError::Lua(e.to_string()))?;
        }
        ctx_tbl.raw_set("ascension_intents", asc_tbl).map_err(|e| LuaHostError::Lua(e.to_string()))?;

        self.seat_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let raw: Value = eval_fn.call(ctx_tbl).map_err(|e| {
            LuaHostError::Lua(format!("directors/wild_director.lua evaluate_month failed: {e}"))
        })?;
        from_lua_value(&self.seat_vm, raw)
    }

    /// Evaluate `scripts/v2/ai/corp_science_ai.lua` at monthly boundary on the single resident `SeatHost` VM.
    pub fn evaluate_corp_science_ai(
        &self,
        input: &CorpScienceAiInput,
    ) -> Result<CorpScienceAiPlan, LuaHostError> {
        let decide_fn: Function =
            self.get_cached_function(CORP_SCIENCE_AI_SCRIPT, "decide_month")?;

        let ctx_tbl = science_ai_input_to_lua_table(&self.seat_vm, input)?;
        self.seat_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let raw: Value = decide_fn.call(ctx_tbl).map_err(|e| {
            LuaHostError::Lua(format!("{CORP_SCIENCE_AI_SCRIPT} decide_month failed: {e}"))
        })?;
        from_lua_value(&self.seat_vm, raw)
    }

    /// Generate a procedural `CosmicLawTruth` on a strictly transient `TruthHost` VM
    /// (isolated from `SeatHost`, dropped immediately after generation).
    pub fn generate_cosmic_truth(
        &self,
        cosmos_genesis_id: &str,
        map_seed: &str,
        rng_secret: &str,
    ) -> Result<CosmicLawTruth, LuaHostError> {
        generate_cosmic_truth_transient(&self.data, cosmos_genesis_id, map_seed, rng_secret)
    }

    /// Sample a strictly sanitized `ObservationOutcome` on a transient `TruthHost` VM
    /// (isolated from `SeatHost`, dropped immediately after sampling).
    pub fn sample_cosmic_observation(
        &self,
        truth: &CosmicLawTruth,
        req: &CosmosSampleRequest,
    ) -> Result<ObservationOutcome, LuaHostError> {
        sample_cosmic_observation_transient(&self.data, truth, req)
    }

    /// Generic pure-integer JSON policy evaluator on the resident `SeatHost` VM (month-boundary / UI policies).
    pub fn eval_json_policy_value(
        &self,
        script_path: &str,
        fn_name: &str,
        ctx_json: &serde_json::Value,
    ) -> Result<serde_json::Value, LuaHostError> {
        let func: Function = self.get_cached_function(script_path, fn_name)?;
        let ctx_val = {
            let mut key_cache = self.key_cache.borrow_mut();
            json_to_lua_value_cached(&self.seat_vm, &mut key_cache, ctx_json)?
        };
        self.seat_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
        let raw: Value = func
            .call(ctx_val)
            .map_err(|e| LuaHostError::Lua(format!("{script_path} {fn_name} failed: {e}")))?;
        from_lua_value(&self.seat_vm, raw)
    }

    /// Run deterministic month-end GC sweep on the single resident `SeatHost` VM when heap usage
    /// reaches the high-water threshold (avoiding wasted full mark-sweep over frozen `DATA` tables).
    pub fn gc_collect(&self) {
        // Frozen DATA tables sit permanently in Lua memory (~1.5-3 MiB); avoid full mark-sweep
        // over static DATA every single month when transient heap usage is far below the 32 MiB cap.
        const GC_COLLECT_TRIGGER_BYTES: usize = 8 * 1024 * 1024;
        if self.seat_vm.used_memory() >= GC_COLLECT_TRIGGER_BYTES {
            let _ = self.seat_vm.gc_collect();
        }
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

    // 2. Call `formulas/daily_curves.lua` + any shard `formulas/curves_*.lua` to collect `FormulaExprDag` & matrix definitions.
    let mut curve_script_paths = vec!["formulas/daily_curves.lua".to_string()];
    for rel_path in verified_chunks.keys() {
        if rel_path.starts_with("formulas/curves_") && rel_path.ends_with(".lua") {
            curve_script_paths.push(rel_path.clone());
        }
    }
    let mut defs: Vec<LuaBakedCurveDef> = Vec::new();
    let mut defs_2d: Vec<LuaBakedCurveDef> = Vec::new();
    let mut matrix_defs: Vec<LuaBakedMatrixDef> = Vec::new();

    for cpath in &curve_script_paths {
        let curves_bc = verified_chunks
            .get(cpath)
            .ok_or_else(|| LuaHostError::MissingScript(cpath.clone()))?;
        let curves_mod: Table = eval_verified_chunk(
            &truth_vm,
            &truth_gas,
            cpath,
            curves_bc,
            DEFAULT_HOOK_GAS_INSTRUCTIONS,
        )?;
        if let Ok(build_all) = curves_mod.get::<Function>("build_all") {
            truth_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
            let raw_defs: Value = build_all
                .call(())
                .map_err(|e| LuaHostError::Lua(format!("{cpath} build_all failed: {e}")))?;
            let mut sub_defs: Vec<LuaBakedCurveDef> = from_lua_value(&truth_vm, raw_defs)?;
            defs.append(&mut sub_defs);
        } else if cpath == "formulas/daily_curves.lua" {
            return Err(LuaHostError::Lua(format!("{cpath} missing build_all")));
        }

        if let Ok(build_all_2d) = curves_mod.get::<Function>("build_all_2d") {
            truth_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
            let raw_2d: Value = build_all_2d
                .call(())
                .map_err(|e| LuaHostError::Lua(format!("{cpath} build_all_2d failed: {e}")))?;
            let mut sub_2d: Vec<LuaBakedCurveDef> = from_lua_value(&truth_vm, raw_2d)?;
            defs_2d.append(&mut sub_2d);
        }

        if let Ok(build_matrices) = curves_mod.get::<Function>("build_matrices") {
            truth_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
            let raw_mats: Value = build_matrices
                .call(())
                .map_err(|e| LuaHostError::Lua(format!("{cpath} build_matrices failed: {e}")))?;
            let mut sub_mats: Vec<LuaBakedMatrixDef> = from_lua_value(&truth_vm, raw_mats)?;
            matrix_defs.append(&mut sub_mats);
        }
    }

    let mut baked_rules_map = serde_json::Map::new();
    for (rel_path, rules_bc) in &verified_chunks {
        if rel_path.starts_with("formulas/baked_") && rel_path.ends_with(".lua") {
            let rules_mod: Table = eval_verified_chunk(
                &truth_vm,
                &truth_gas,
                rel_path,
                rules_bc,
                DEFAULT_HOOK_GAS_INSTRUCTIONS,
            )?;
            let build_fn: Function = rules_mod.get("build_baked_rules").map_err(|e| {
                LuaHostError::Lua(format!("{rel_path} missing build_baked_rules: {e}"))
            })?;
            truth_gas.reset(DEFAULT_HOOK_GAS_INSTRUCTIONS);
            let raw_rules: Value = build_fn.call(()).map_err(|e| {
                LuaHostError::Lua(format!("{rel_path} build_baked_rules failed: {e}"))
            })?;
            let raw_rules = crate::sandbox::materialize_baked_rules(&truth_vm, raw_rules)?;
            let val: serde_json::Value = from_lua_value(&truth_vm, raw_rules)?;
            if let serde_json::Value::Object(obj) = val {
                for (k, v) in obj {
                    baked_rules_map.insert(k, v);
                }
            }
        }
    }
    let baked_rules = serde_json::Value::Object(baked_rules_map);

    // 3. Drop Lua VM execution context and batch-bake all LUTs purely in native Rust!
    drop(truth_vm);

    let mut baked_matrices: BTreeMap<String, sc_v2_data::ops::lut::BakedMatrix2D> = BTreeMap::new();
    for mdef in matrix_defs {
        let mat = sc_v2_data::ops::lut::BakedMatrix2D::new(mdef.rows, mdef.cols, mdef.values)?;
        baked_matrices.insert(mdef.name, mat);
    }

    let mut baked_2d: BTreeMap<String, BakedLut2D> = BTreeMap::new();
    for def in defs_2d {
        let spec = data.lut_registry.luts_2d.get(&def.name).ok_or_else(|| {
            LuaHostError::Data(sc_v2_data::DataCompileError::LutBake {
                name: def.name.clone(),
                message: "2D curve not declared in data/v2/formulas/luts.json".to_string(),
            })
        })?;
        let dag = FormulaExprDag {
            nodes: def.nodes,
            root: def.root,
        };
        let lut = BakedLut2D::bake_from_dag(
            &def.name,
            &dag,
            spec.x_min,
            spec.x_max,
            spec.y_min,
            spec.y_max,
            spec.z_min,
            spec.z_max,
            spec.max_residual_bp,
            spec.max_subtiles,
        )?;
        baked_2d.insert(def.name, lut);
    }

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

    for req_lut in [
        "swarm_kinetic_autopsy_1d",
        "swarm_thermal_autopsy_1d",
        "swarm_missile_autopsy_1d",
        "swarm_incoming_mitigation_1d",
        "maint_convex_weight_mult_1d",
        "maint_perf_from_funding_1d",
        "reliability_upkeep_mult_1d",
        "duane_maturity_progress_1d",
        "combat_evasion_hit_1d",
        "combat_malfunction_prob_1d",
        "rd_focus_ceiling_bonus_1d",
    ] {
        if !baked_1d.contains_key(req_lut) {
            return Err(LuaHostError::Data(sc_v2_data::DataCompileError::LutBake {
                name: req_lut.to_string(),
                message: "required Layer-2 formula LUT missing from build_all()".to_string(),
            }));
        }
    }

    let bake_us = t0.elapsed().as_micros() as u64;
    let bank = Arc::new(BakedLutBank {
        combat_heavy_armor_deflect_1d,
        market_price_target_1d,
        extra_1d: baked_1d,
        extra_2d: baked_2d,
        matrices: baked_matrices,
        baked_rules,
        bake_us,
    });
    Ok((bank, verified_chunks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{
        compile_and_verify_chunk, create_hardened_v2_lua, eval_verified_chunk, json_to_lua_value,
    };

    #[test]
    fn official_base_bakes_luts_fast_and_matches_exact_formulas() {
        let base = CompiledV2Data::official_base();
        let luts_dry = V2LuaRuntime::dry_run_validate(base.clone()).unwrap();
        assert_eq!(luts_dry.extra_1d.len() + 2, base.lut_registry.luts_1d.len());
        for name in base.lut_registry.luts_1d.keys() {
            assert!(luts_dry.eval_1d(name, 0).is_some(), "unbaked curve {name}");
        }
        // Nested arrays are frozen DATA proxies, not empty Lua maps.
        assert_eq!(luts_dry.rule_at("/market_tables/sectors/mining/outputs_per_scale"),
            base.section("/economy/macro_and_sectors/sectors/mining/outputs_per_scale"));
        assert!(luts_dry.matrices.contains_key("prm_payoff_5x8"));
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
        // Verify newly baked Layer-2 formula LUTs match exact analytic points
        assert_eq!(luts.eval_1d("swarm_thermal_autopsy_1d", 0), Some(5_500));
        assert_eq!(luts.eval_1d("swarm_thermal_autopsy_1d", 3_500), Some(9_000));
        assert_eq!(luts.eval_1d("swarm_thermal_autopsy_1d", 10_000), Some(20_000));
        assert!((luts.eval_1d("maint_convex_weight_mult_1d", 2_000).unwrap() - 15_333).abs() <= 20);
        assert!((luts.eval_1d("maint_perf_from_funding_1d", 8_000).unwrap() - 9_416).abs() <= 15);
        assert_eq!(luts.eval_1d("maint_perf_from_funding_1d", 0), Some(4_200));
        assert!((luts.eval_1d("reliability_upkeep_mult_1d", 9_750).unwrap() - 8_239).abs() <= 20);
        assert_eq!(luts.eval_1d("duane_maturity_progress_1d", 0), Some(0));
        assert_eq!(luts.eval_1d("duane_maturity_progress_1d", 360), Some(10_000));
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

    #[test]
    fn cached_key_and_fn_marshalling_is_send_deterministic_and_gc_safe() {
        fn assert_send<T: Send>() {}
        assert_send::<V2LuaRuntime>();

        let base = CompiledV2Data::official_base();
        let rt = V2LuaRuntime::compile_and_bake(base).unwrap();
        let sample = serde_json::json!({
            "is_feudal": true,
            "retention_bp": 4500,
            "population": 1400,
            "infra_score_bp": 11800,
            "academy_level": 1,
            "at_war": false,
            "has_unrest": false
        });
        let first = rt
            .eval_json_policy_value("governance/vassal_governor.lua", "evaluate_planet_plan", &sample)
            .unwrap();
        assert!(rt.key_cache.borrow().contains_key("retention_bp"));
        assert!(rt
            .cached_fns
            .borrow()
            .get("governance/vassal_governor.lua")
            .and_then(|m| m.get("evaluate_planet_plan"))
            .is_some());

        // Cached keys and RegistryKey functions must survive both threshold-guarded month-end
        // `gc_collect()` and a forced full Lua GC sweep identically.
        rt.gc_collect();
        let _ = rt.seat_vm.gc_collect();
        let second = rt
            .eval_json_policy_value("governance/vassal_governor.lua", "evaluate_planet_plan", &sample)
            .unwrap();
        assert_eq!(first, second);

        // Long keys (> 48 bytes) bypass key_cache while still marshalling identically,
        // and float numbers remain strictly rejected.
        let long_key = "k".repeat(64);
        let mut obj = serde_json::Map::new();
        obj.insert(long_key.clone(), serde_json::json!(42));
        obj.insert("short_k".to_string(), serde_json::json!(7));
        let payload = serde_json::Value::Object(obj);
        let lv_cached = {
            let mut kc = rt.key_cache.borrow_mut();
            json_to_lua_value_cached(&rt.seat_vm, &mut kc, &payload).unwrap()
        };
        let lv_plain = json_to_lua_value(&rt.seat_vm, &payload).unwrap();
        let out_cached: serde_json::Value = from_lua_value(&rt.seat_vm, lv_cached).unwrap();
        let out_plain: serde_json::Value = from_lua_value(&rt.seat_vm, lv_plain).unwrap();
        assert_eq!(out_cached, out_plain);
        assert!(rt.key_cache.borrow().contains_key("short_k"));
        assert!(!rt.key_cache.borrow().contains_key(&long_key));

        let bad_float: serde_json::Value = serde_json::from_str(r#"{"bad": 1.5}"#).unwrap();
        let float_err = {
            let mut kc = rt.key_cache.borrow_mut();
            json_to_lua_value_cached(&rt.seat_vm, &mut kc, &bad_float)
        };
        assert!(float_err.is_err());
    }
}
