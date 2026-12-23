//! Sandboxed, hot-reloadable Lua 5.4 scripting host (`mlua` vendored).
//!
//! Lua owns high-frequency iteration logic (economy modifiers, project R&D tuning,
//! events/anomalies, and traditional utility-based AI scoring) while Rust owns
//! authoritative state, validation, and fixed-point persistence.

pub mod v2;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use mlua::{Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, VmState};
use sc_core::{
    AiDecision, CoreError, EventCard, EventCardDraft, EventResolution, LegalAction,
    NpcMonthInstruction, ScriptHooks, ScriptModifiers, SurveyTriggerCtx, WorldMarketAdjustment,
    WorldState,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_INSTRUCTIONS_PER_CALL: u64 = 4_000_000;
const HOOK_STEP: u32 = 20_000;

#[derive(Debug, Error)]
pub enum ScriptHostError {
    #[error("脚本目录不存在: {0}")]
    MissingDir(String),
    #[error("读取脚本 {path} 失败: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("Lua 运行时错误: {0}")]
    Lua(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptStatus {
    pub scripts_dir: String,
    pub revision: u64,
    pub loaded_files: Vec<String>,
}

struct LuaRuntime {
    lua: Lua,
    budget: Arc<AtomicU64>,
    loaded_files: Vec<String>,
}

impl LuaRuntime {
    fn load(scripts_dir: &Path) -> Result<Self, ScriptHostError> {
        if !scripts_dir.is_dir() {
            return Err(ScriptHostError::MissingDir(
                scripts_dir.display().to_string(),
            ));
        }

        // Sandbox: only pure-computation stdlibs (no os, io, debug, package.loadlib).
        let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
        let lua = Lua::new_with(libs, LuaOptions::default())
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;

        // Remove dynamic file loading helpers if present.
        let globals = lua.globals();
        for banned in ["dofile", "loadfile"] {
            let _ = globals.set(banned, Value::Nil);
        }

        // Instruction budget guard against accidental infinite loops in hot-reloaded Lua.
        let budget = Arc::new(AtomicU64::new(0));
        let hook_budget = Arc::clone(&budget);
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(HOOK_STEP),
            move |_lua, _debug| {
                let used = hook_budget.fetch_add(u64::from(HOOK_STEP), Ordering::Relaxed)
                    + u64::from(HOOK_STEP);
                if used > MAX_INSTRUCTIONS_PER_CALL {
                    Err(mlua::Error::RuntimeError(
                        "Lua 脚本单次调用超出指令预算上限（可能存在死循环）".into(),
                    ))
                } else {
                    Ok(VmState::Continue)
                }
            },
        );

        // Provide a sandboxed `require` restricted strictly to `scripts_dir`.
        let root_canon = fs::canonicalize(scripts_dir).map_err(|source| ScriptHostError::Io {
            path: scripts_dir.display().to_string(),
            source,
        })?;
        let loaded_cache = lua
            .create_table()
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
        let cache_key = lua
            .create_registry_value(loaded_cache)
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;

        let require_fn = lua
            .create_function(move |lua, modname: String| {
                if modname.is_empty()
                    || modname.contains("..")
                    || modname.starts_with('/')
                    || modname.starts_with('\\')
                    || !modname
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'))
                {
                    return Err(mlua::Error::RuntimeError(format!(
                        "非法的 Lua 模块路径: {modname}"
                    )));
                }
                let normalized = modname.replace('.', "/");
                let cache: Table = lua.registry_value(&cache_key)?;
                if let Ok(existing) = cache.get::<Value>(normalized.as_str()) {
                    if !matches!(existing, Value::Nil) {
                        return Ok(existing);
                    }
                }
                let candidate = root_canon.join(format!("{normalized}.lua"));
                let canon = fs::canonicalize(&candidate).map_err(|_| {
                    mlua::Error::RuntimeError(format!("找不到 Lua 模块: {modname}"))
                })?;
                if !canon.starts_with(&root_canon) {
                    return Err(mlua::Error::RuntimeError(format!(
                        "禁止越界加载模块: {modname}"
                    )));
                }
                let code = fs::read_to_string(&canon).map_err(|e| {
                    mlua::Error::RuntimeError(format!("读取模块 {modname} 失败: {e}"))
                })?;
                let result: Value = lua
                    .load(&code)
                    .set_name(format!("@{normalized}.lua"))
                    .eval()?;
                let stored = if matches!(result, Value::Nil) {
                    Value::Boolean(true)
                } else {
                    result
                };
                cache.set(normalized.as_str(), stored.clone())?;
                Ok(stored)
            })
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;
        globals
            .set("require", require_fn)
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;

        // Load entrypoint `scripts/main.lua`.
        let main_path = scripts_dir.join("main.lua");
        let main_code = fs::read_to_string(&main_path).map_err(|source| ScriptHostError::Io {
            path: main_path.display().to_string(),
            source,
        })?;
        budget.store(0, Ordering::Relaxed);
        let module: Table = lua
            .load(&main_code)
            .set_name("@main.lua")
            .eval()
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;

        // Verify all required hook functions exist.
        for hook_name in [
            "compute_modifiers",
            "on_month_tick",
            "resolve_event_choice",
            "choose_ai_action",
            "simulate_npc_month",
            "evaluate_world_market",
        ] {
            let _: Function = module.get(hook_name).map_err(|_| {
                ScriptHostError::Lua(format!("scripts/main.lua 缺少必需导出函数 `{hook_name}`"))
            })?;
        }
        globals
            .set("__SC_MAIN", module)
            .map_err(|e| ScriptHostError::Lua(e.to_string()))?;

        // Collect list of all `.lua` files under scripts_dir for observability.
        let mut loaded_files = Vec::new();
        collect_lua_files(scripts_dir, scripts_dir, &mut loaded_files);
        loaded_files.sort();

        Ok(Self {
            lua,
            budget,
            loaded_files,
        })
    }

    fn call_hook<A, R>(&self, fn_name: &str, args: A) -> Result<R, CoreError>
    where
        A: Serialize,
        R: for<'de> Deserialize<'de>,
    {
        self.budget.store(0, Ordering::Relaxed);
        let main: Table = self
            .lua
            .globals()
            .get("__SC_MAIN")
            .map_err(|e| CoreError::Script(e.to_string()))?;
        let func: Function = main
            .get(fn_name)
            .map_err(|e| CoreError::Script(format!("缺少钩子 {fn_name}: {e}")))?;
        let json_val = serde_json::to_value(&args)
            .map_err(|e| CoreError::Script(format!("序列化参数失败: {e}")))?;
        let lua_arg = json_to_lua(&self.lua, &json_val)
            .map_err(|e| CoreError::Script(format!("转换参数给 Lua 失败: {e}")))?;
        let raw_result: Value = func
            .call(lua_arg)
            .map_err(|e| CoreError::Script(format!("Lua `{fn_name}` 执行失败: {e}")))?;
        self.lua
            .from_value(raw_result)
            .map_err(|e| CoreError::Script(format!("Lua `{fn_name}` 返回结构校验失败: {e}")))
    }
}

/// Convert JSON into native Lua values where `null` becomes real Lua `nil`
/// (avoiding mlua's truthy light-userdata null sentinel in gameplay scripts).
fn json_to_lua(lua: &Lua, val: &serde_json::Value) -> mlua::Result<Value> {
    match val {
        serde_json::Value::Null => Ok(Value::Nil),
        serde_json::Value::Bool(b) => Ok(Value::Boolean(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Integer(i))
            } else {
                Ok(Value::Number(n.as_f64().unwrap_or(0.0)))
            }
        }
        serde_json::Value::String(s) => Ok(Value::String(lua.create_string(s)?)),
        serde_json::Value::Array(items) => {
            let tbl = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, item) in items.iter().enumerate() {
                tbl.raw_set(i + 1, json_to_lua(lua, item)?)?;
            }
            Ok(Value::Table(tbl))
        }
        serde_json::Value::Object(map) => {
            let tbl = lua.create_table_with_capacity(0, map.len())?;
            for (k, v) in map {
                if !v.is_null() {
                    tbl.raw_set(k.as_str(), json_to_lua(lua, v)?)?;
                }
            }
            Ok(Value::Table(tbl))
        }
    }
}

fn collect_lua_files(base: &Path, current: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lua_files(base, &path, out);
        } else if path.extension().is_some_and(|e| e == "lua") {
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

pub struct LuaEngine {
    scripts_dir: PathBuf,
    revision: u64,
    runtime: LuaRuntime,
}

impl LuaEngine {
    pub fn load(scripts_dir: impl AsRef<Path>) -> Result<Self, ScriptHostError> {
        let scripts_dir = scripts_dir.as_ref().to_path_buf();
        let runtime = LuaRuntime::load(&scripts_dir)?;
        Ok(Self {
            scripts_dir,
            revision: 1,
            runtime,
        })
    }

    /// Atomically rebuild the Lua VM from disk; keeps the previous VM intact if compilation fails.
    pub fn reload(&mut self) -> Result<ScriptStatus, ScriptHostError> {
        let next = LuaRuntime::load(&self.scripts_dir)?;
        self.runtime = next;
        self.revision += 1;
        Ok(self.status())
    }

    pub fn status(&self) -> ScriptStatus {
        ScriptStatus {
            scripts_dir: self.scripts_dir.display().to_string(),
            revision: self.revision,
            loaded_files: self.runtime.loaded_files.clone(),
        }
    }
}

impl ScriptHooks for LuaEngine {
    fn compute_modifiers(&self, state: &WorldState) -> Result<ScriptModifiers, CoreError> {
        self.runtime
            .call_hook("compute_modifiers", serde_json::json!({ "state": state }))
    }

    fn on_month_tick(
        &self,
        state: &WorldState,
        month_roll: u32,
        survey_ctx: Option<&SurveyTriggerCtx>,
    ) -> Result<Vec<EventCardDraft>, CoreError> {
        self.runtime.call_hook(
            "on_month_tick",
            serde_json::json!({
                "state": state,
                "month_roll": month_roll,
                "survey": survey_ctx,
            }),
        )
    }

    fn resolve_event_choice(
        &self,
        state: &WorldState,
        card: &EventCard,
        option_id: &str,
    ) -> Result<EventResolution, CoreError> {
        self.runtime.call_hook(
            "resolve_event_choice",
            serde_json::json!({
                "state": state,
                "card": card,
                "option_id": option_id,
            }),
        )
    }

    fn choose_ai_action(
        &self,
        state: &WorldState,
        candidates: &[LegalAction],
        profile: &str,
    ) -> Result<AiDecision, CoreError> {
        self.runtime.call_hook(
            "choose_ai_action",
            serde_json::json!({
                "state": state,
                "candidates": candidates,
                "profile": profile,
            }),
        )
    }

    fn simulate_npc_month(
        &self,
        state: &WorldState,
        rules: &sc_data::GameRules,
    ) -> Result<Vec<NpcMonthInstruction>, CoreError> {
        let pack = rules.world_pack(&state.ship_company.world_pack_id);
        self.runtime.call_hook(
            "simulate_npc_month",
            serde_json::json!({
                "date": state.date,
                "months_elapsed": state.months_elapsed,
                "world_pack": pack,
                "npc_companies": state.ship_company.npc_companies,
                "contracts_available": state.ship_company.contracts_available,
                "patents": state.ship_company.patents,
                "market_prices": state.ship_company.market_prices,
            }),
        )
    }

    fn evaluate_world_market(
        &self,
        state: &WorldState,
        rules: &sc_data::GameRules,
    ) -> Result<WorldMarketAdjustment, CoreError> {
        let pack = rules.world_pack(&state.ship_company.world_pack_id);
        let macro_summary = sc_core::summarize_macro_economy(&state.ship_company.macro_economy);
        self.runtime.call_hook(
            "evaluate_world_market",
            serde_json::json!({
                "date": state.date,
                "months_elapsed": state.months_elapsed,
                "world_pack": pack,
                "market_prices": state.ship_company.market_prices,
                "open_contracts": state.ship_company.contracts_available.len(),
                "active_builds": state.ship_company.shipyard_builds.len(),
                "macro_summary": macro_summary,
            }),
        )
    }
}
