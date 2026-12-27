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
pub use sc_v2_lua::host::{MonthlyNarrativeInput, V2LuaRuntime};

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

    fn gc_collect(&mut self) {
        self.runtime.gc_collect();
    }
}

static OFFICIAL_BASE_LUTS: OnceLock<Arc<BakedLutBank>> = OnceLock::new();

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
