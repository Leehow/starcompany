//! Unified application service and JSON RPC dispatcher shared by both
//! `sc-server` (Web HTTP) and `src-tauri` (Tauri 2 desktop IPC).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sc_core::{
    apply_action, check_contract_acceptance, enumerate_legal_actions,
    new_game_with_world_pack, preview_ai, refresh, Action, AiDecision, CoreError, ShipBlueprint,
    AI_PROFILES, STRATEGY_PROFILES,
};
use sc_data::{DataError, GameRules};
use sc_script::{LuaEngine, ScriptHostError};
use sc_storage::{Storage, StorageError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Data(#[from] DataError),
    #[error("{0}")]
    Script(#[from] ScriptHostError),
    #[error("{0}")]
    Storage(#[from] StorageError),
    #[error("{0}")]
    Core(#[from] CoreError),
    #[error("请求参数错误: {0}")]
    BadRequest(String),
    #[error("未知 RPC 方法: {0}")]
    UnknownMethod(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::BadRequest(_) => "bad_request",
            AppError::UnknownMethod(_) => "unknown_method",
            AppError::Storage(StorageError::NotFound(_)) => "not_found",
            AppError::Core(CoreError::EventPending) => "event_pending",
            AppError::Core(CoreError::InvalidAction(_)) => "invalid_action",
            AppError::Core(CoreError::Script(_)) | AppError::Script(_) => "script_error",
            AppError::Data(_) => "data_error",
            AppError::Storage(_) => "storage_error",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            AppError::BadRequest(_) | AppError::Core(CoreError::InvalidAction(_)) => 400,
            AppError::UnknownMethod(_) | AppError::Storage(StorageError::NotFound(_)) => 404,
            AppError::Core(CoreError::EventPending) => 409,
            _ => 500,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub data_dir: PathBuf,
    pub scripts_dir: PathBuf,
    pub db_path: PathBuf,
}

impl AppConfig {
    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            data_dir: root.join("data"),
            scripts_dir: root.join("scripts"),
            db_path: root.join("local/starcompany.sqlite"),
        }
    }
}

pub struct AppService {
    rules: GameRules,
    lua: Mutex<LuaEngine>,
    storage: Mutex<Storage>,
}

#[derive(Debug, Deserialize)]
struct SaveIdArg {
    save_id: String,
}

#[derive(Debug, Deserialize)]
struct NewSaveArg {
    preset_id: String,
    #[serde(default)]
    world_pack_id: Option<String>,
    #[serde(default)]
    company_name: Option<String>,
    #[serde(default)]
    tutorial_mode: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ShipEvaluateArg {
    save_id: Option<String>,
    blueprint: ShipBlueprint,
}

#[derive(Debug, Deserialize)]
struct BenchmarkArg {
    #[serde(default = "default_world_pack")]
    world_pack_id: String,
    #[serde(default = "default_benchmark_months")]
    months: u32,
}

fn default_world_pack() -> String {
    "frontier_trade".into()
}

fn default_benchmark_months() -> u32 {
    120
}

#[derive(Debug, Deserialize)]
struct ActArg {
    save_id: String,
    action: Action,
}

#[derive(Debug, Deserialize)]
struct LedgerQueryArg {
    save_id: String,
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    offset: u32,
}

#[derive(Debug, Deserialize)]
struct AiPreviewArg {
    save_id: String,
    profile: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AiRunArg {
    save_id: String,
    #[serde(default = "default_one")]
    months: u32,
    profile: Option<String>,
    #[serde(default)]
    auto_resolve_events: bool,
}

#[derive(Debug, Deserialize)]
struct AiDecisionsArg {
    save_id: String,
    #[serde(default = "default_limit")]
    limit: u32,
}

fn default_limit() -> u32 {
    24
}

fn default_one() -> u32 {
    1
}

#[derive(Debug, Serialize)]
struct AiRunStepLog {
    date: String,
    decision: AiDecision,
}

impl AppService {
    pub fn new(config: AppConfig) -> Result<Self, AppError> {
        let rules = GameRules::load_from_dir(&config.data_dir)?;
        let lua = LuaEngine::load(&config.scripts_dir)?;
        let storage = Storage::open(&config.db_path)?;
        Ok(Self {
            rules,
            lua: Mutex::new(lua),
            storage: Mutex::new(storage),
        })
    }

    pub fn new_in_memory(
        data_dir: impl AsRef<Path>,
        scripts_dir: impl AsRef<Path>,
    ) -> Result<Self, AppError> {
        let rules = GameRules::load_from_dir(data_dir)?;
        let lua = LuaEngine::load(scripts_dir)?;
        let storage = Storage::open_in_memory()?;
        Ok(Self {
            rules,
            lua: Mutex::new(lua),
            storage: Mutex::new(storage),
        })
    }

    pub fn rules(&self) -> &GameRules {
        &self.rules
    }

    /// Unified RPC entry point invoked identically from Axum HTTP routes and Tauri 2 IPC.
    pub fn dispatch(&self, method: &str, params: Value) -> Result<Value, AppError> {
        match method {
            "system.info" => {
                let lua = self.lua.lock().unwrap();
                Ok(json!({
                    "app": "StarCompany",
                    "version": env!("CARGO_PKG_VERSION"),
                    "stellaris_baseline": self.rules.defines.stellaris_baseline,
                    "scripts": lua.status(),
                    "strategy_profiles": STRATEGY_PROFILES,
                    "ai_profiles": AI_PROFILES,
                }))
            }
            "system.reload_scripts" => {
                let mut lua = self.lua.lock().unwrap();
                let status = lua.reload()?;
                Ok(json!({
                    "reloaded": true,
                    "scripts": status,
                }))
            }
            "rules.catalog" => Ok(serde_json::to_value(&self.rules).unwrap()),
            "saves.list" => {
                let storage = self.storage.lock().unwrap();
                Ok(json!({ "saves": storage.list_saves()? }))
            }
            "saves.new" => {
                let arg: NewSaveArg = parse_params(params)?;
                let pack_id = arg.world_pack_id.as_deref().unwrap_or("frontier_trade");
                let lua = self.lua.lock().unwrap();
                let mut state =
                    new_game_with_world_pack(&self.rules, &*lua, &arg.preset_id, pack_id)?;
                if let Some(raw_name) = arg.company_name {
                    let trimmed = raw_name.trim();
                    if !trimmed.is_empty() {
                        state.company_name = trimmed.chars().take(40).collect();
                    }
                }
                if arg.tutorial_mode.unwrap_or(false) {
                    state.tutorial.active = true;
                    state.tutorial.step = 0;
                    state.tutorial.completed = false;
                    state.tutorial.skipped = false;
                }
                let mut storage = self.storage.lock().unwrap();
                storage.create_save(&state)?;
                Ok(json!({ "state": state }))
            }
            "ship.evaluate" => {
                let arg: ShipEvaluateArg = parse_params(params)?;
                let loaded_state = if let Some(ref sid) = arg.save_id {
                    let storage = self.storage.lock().unwrap();
                    Some(storage.load_save(sid)?)
                } else {
                    None
                };
                let bonuses = loaded_state
                    .as_ref()
                    .map(|s| sc_core::company_engineering_bonuses(s, &self.rules))
                    .unwrap_or_default();
                let report = sc_core::evaluate_blueprint_with_bonuses(
                    &self.rules,
                    &arg.blueprint,
                    loaded_state.as_ref().map(|s| s.rd.completed.as_slice()),
                    loaded_state.as_ref().map(|s| &s.ship_company.market_prices),
                    &bonuses,
                );
                let stock_breakdown = loaded_state
                    .as_ref()
                    .map(|s| sc_core::preview_build_cost(s, &self.rules, &arg.blueprint, &report));
                let mut contract_checks = serde_json::Map::new();
                if let Some(ref st) = loaded_state {
                    for c in st
                        .ship_company
                        .contracts_available
                        .iter()
                        .chain(st.ship_company.contracts_active.iter())
                    {
                        let check = check_contract_acceptance(&report, &c.requirements);
                        contract_checks.insert(c.id.clone(), serde_json::to_value(check).unwrap());
                    }
                }
                Ok(json!({
                    "report": report,
                    "stock_breakdown": stock_breakdown,
                    "bonuses": bonuses,
                    "contract_checks": contract_checks,
                }))
            }
            "sim.headless_benchmark" => {
                let arg: BenchmarkArg = parse_params(params)?;
                if arg.months == 0 || arg.months > 240 {
                    return Err(AppError::BadRequest("无头跑测月数须在 1~240 之间".into()));
                }
                let lua = self.lua.lock().unwrap();
                let preset_id = self.rules.presets[0].id.clone();
                let mut state = new_game_with_world_pack(
                    &self.rules,
                    &*lua,
                    &preset_id,
                    &arg.world_pack_id,
                )?;
                for _ in 0..arg.months {
                    if !state.events.pending.is_empty() {
                        let card = state.events.pending[0].clone();
                        let opt = card.options[0].id.clone();
                        state = apply_action(
                            &state,
                            &self.rules,
                            &*lua,
                            &Action::ResolveEvent {
                                instance_id: card.instance_id,
                                option_id: opt,
                            },
                        )?
                        .state;
                    }
                    state = apply_action(
                        &state,
                        &self.rules,
                        &*lua,
                        &Action::Advance { months: 1 },
                    )?
                    .state;
                }
                let prices = &state.ship_company.market_history;
                let min_idx = prices
                    .iter()
                    .map(|s| s.avg_price_index)
                    .fold(f64::INFINITY, f64::min);
                let max_idx = prices
                    .iter()
                    .map(|s| s.avg_price_index)
                    .fold(f64::NEG_INFINITY, f64::max);
                Ok(json!({
                    "world_pack_id": state.ship_company.world_pack_id,
                    "months_simulated": state.months_elapsed,
                    "final_date": state.date,
                    "price_index_range": { "min": min_idx, "max": max_idx },
                    "final_market_prices": state.ship_company.market_prices,
                    "npc_companies": state.ship_company.npc_companies,
                    "ecosystem_summary": sc_core::summarize_ecosystem(&state.ship_company.ecosystem),
                    "ecosystem_companies": state.ship_company.ecosystem.companies,
                    "macro_summary": sc_core::summarize_macro_economy(&state.ship_company.macro_economy),
                    "polity_treasuries": state.ship_company.macro_economy.polities,
                    "patents": state.ship_company.patents,
                    "market_history": prices,
                    "market_history_tail": prices.iter().rev().take(12).cloned().collect::<Vec<_>>(),
                }))
            }
            "saves.load" => {
                let arg: SaveIdArg = parse_params(params)?;
                let lua = self.lua.lock().unwrap();
                let storage = self.storage.lock().unwrap();
                let mut state = storage.load_save(&arg.save_id)?;
                refresh(&mut state, &self.rules, &*lua)?;
                Ok(json!({ "state": state }))
            }
            "saves.checkpoint" => {
                let arg: SaveIdArg = parse_params(params)?;
                let mut storage = self.storage.lock().unwrap();
                let snapshot = storage.create_checkpoint(&arg.save_id)?;
                Ok(json!({ "snapshot": snapshot }))
            }
            "saves.delete" => {
                let arg: SaveIdArg = parse_params(params)?;
                let mut storage = self.storage.lock().unwrap();
                storage.delete_save(&arg.save_id)?;
                Ok(json!({ "deleted": arg.save_id }))
            }
            "game.act" => {
                let arg: ActArg = parse_params(params)?;
                let lua = self.lua.lock().unwrap();
                let mut storage = self.storage.lock().unwrap();
                let current = storage.load_save(&arg.save_id)?;
                let outcome = apply_action(&current, &self.rules, &*lua, &arg.action)?;
                let committed = storage.commit_transition(
                    &arg.save_id,
                    outcome.state,
                    &outcome.settled_ledgers,
                    &outcome.resolved_events,
                    &[],
                )?;
                Ok(json!({
                    "state": committed,
                    "settled_months": outcome.settled_ledgers.len(),
                }))
            }
            "game.legal_actions" => {
                let arg: SaveIdArg = parse_params(params)?;
                let lua = self.lua.lock().unwrap();
                let storage = self.storage.lock().unwrap();
                let mut state = storage.load_save(&arg.save_id)?;
                refresh(&mut state, &self.rules, &*lua)?;
                let actions = enumerate_legal_actions(&state, &self.rules);
                Ok(json!({ "actions": actions }))
            }
            "game.ledgers" => {
                let arg: LedgerQueryArg = parse_params(params)?;
                let storage = self.storage.lock().unwrap();
                let ledgers = storage.list_ledgers(&arg.save_id, arg.limit, arg.offset)?;
                Ok(json!({ "ledgers": ledgers }))
            }
            "ai.preview" => {
                let arg: AiPreviewArg = parse_params(params)?;
                let lua = self.lua.lock().unwrap();
                let storage = self.storage.lock().unwrap();
                let mut state = storage.load_save(&arg.save_id)?;
                refresh(&mut state, &self.rules, &*lua)?;
                let decision = preview_ai(&state, &self.rules, &*lua, arg.profile.as_deref())?;
                Ok(json!({ "decision": decision }))
            }
            "ai.run" => {
                let arg: AiRunArg = parse_params(params)?;
                if arg.months == 0 || arg.months > 120 {
                    return Err(AppError::BadRequest("AI 托管月数须为 1~120".into()));
                }
                let lua = self.lua.lock().unwrap();
                let mut storage = self.storage.lock().unwrap();
                let mut state = storage.load_save(&arg.save_id)?;
                refresh(&mut state, &self.rules, &*lua)?;
                if let Some(ref p) = arg.profile {
                    let out = apply_action(
                        &state,
                        &self.rules,
                        &*lua,
                        &Action::SetAiProfile { profile: p.clone() },
                    )?;
                    state = out.state;
                }

                let mut all_ledgers = Vec::new();
                let mut all_events = Vec::new();
                let mut all_ai = Vec::new();
                let mut logs = Vec::new();
                let mut stopped_reason: Option<String> = None;

                for _ in 0..arg.months {
                    if !state.events.pending.is_empty() {
                        if arg.auto_resolve_events {
                            let decision = preview_ai(&state, &self.rules, &*lua, None)?;
                            let step_date = state.date.clone();
                            let out = apply_action(&state, &self.rules, &*lua, &decision.action)?;
                            state = out.state;
                            all_events.extend(out.resolved_events);
                            all_ai.push((step_date.clone(), decision.clone()));
                            logs.push(AiRunStepLog {
                                date: step_date,
                                decision: decision.clone(),
                            });
                            state.last_ai_decision = Some(decision);
                        } else {
                            stopped_reason = Some("遇到待决事件，已自动暂停交还玩家处理。".into());
                            break;
                        }
                    }

                    let step_date = state.date.clone();
                    let decision = preview_ai(&state, &self.rules, &*lua, None)?;
                    if !matches!(decision.action, Action::Wait) {
                        let out = apply_action(&state, &self.rules, &*lua, &decision.action)?;
                        state = out.state;
                        all_events.extend(out.resolved_events);
                    }
                    all_ai.push((step_date.clone(), decision.clone()));
                    logs.push(AiRunStepLog {
                        date: step_date,
                        decision: decision.clone(),
                    });
                    state.last_ai_decision = Some(decision);

                    let adv = apply_action(&state, &self.rules, &*lua, &Action::Advance { months: 1 })?;
                    state = adv.state;
                    all_ledgers.extend(adv.settled_ledgers);
                    all_events.extend(adv.resolved_events);

                    if !state.events.pending.is_empty() && !arg.auto_resolve_events {
                        stopped_reason = Some("本月触发待决事件，AI 托管已自动暂停。".into());
                        break;
                    }
                }

                let committed = storage.commit_transition(
                    &arg.save_id,
                    state,
                    &all_ledgers,
                    &all_events,
                    &all_ai,
                )?;
                Ok(json!({
                    "state": committed,
                    "months_simulated": all_ledgers.len(),
                    "stopped_reason": stopped_reason,
                    "steps": logs,
                }))
            }
            "ai.decisions" => {
                let arg: AiDecisionsArg = parse_params(params)?;
                let storage = self.storage.lock().unwrap();
                let decisions = storage.list_ai_decisions(&arg.save_id, arg.limit)?;
                Ok(json!({ "decisions": decisions }))
            }
            other => Err(AppError::UnknownMethod(other.to_string())),
        }
    }
}

fn parse_params<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, AppError> {
    serde_json::from_value(value).map_err(|e| AppError::BadRequest(e.to_string()))
}
