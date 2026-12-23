//! Boundary trait between the Rust simulation kernel and the hot-reloadable Lua scripting layer.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::state::{AiDecision, EventCard, EventOption, LegalAction, WorldState};

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("{0}")]
    InvalidAction(String),
    #[error("存在待决事件，请先处理事件后再推进时间")]
    EventPending,
    #[error("脚本执行失败: {0}")]
    Script(String),
}

/// Modifiers computed by Lua rules for the current state (economy, R&D, market, society).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptModifiers {
    #[serde(default)]
    pub job_output_mult: BTreeMap<String, f64>,
    #[serde(default)]
    pub rd_speed_mult: f64,
    #[serde(default)]
    pub rd_team_efficiency: Vec<f64>,
    #[serde(default)]
    pub planet_happiness_add: f64,
    #[serde(default)]
    pub planet_crime_add: f64,
    #[serde(default)]
    pub survey_chance_bonus: f64,
    #[serde(default)]
    pub market_buy_spread: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurveyTriggerCtx {
    pub target_id: String,
    pub system_id: String,
    pub system_name: String,
    pub asteroid_index: u32,
    pub anomaly_hit: bool,
    pub anomaly_roll: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventCardDraft {
    pub id: String,
    pub title: String,
    pub text: String,
    pub source: String,
    pub target: Option<String>,
    pub options: Vec<EventOption>,
}

/// Declarative effect commands returned by Lua event resolvers and validated/applied by Rust.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum EffectCommand {
    AddResource { resource: String, amount: f64 },
    AddStoredResearch { discipline: String, amount: f64 },
    SetFlag { flag: String },
    ClearFlag { flag: String },
    AddVar { key: String, delta: f64 },
    AddSurveyDeposit { target_id: String, deposit: String },
    AddSurveyModifier { target_id: String, modifier: String },
    PublishEvent { draft: EventCardDraft },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventResolution {
    pub outcome: String,
    #[serde(default)]
    pub commands: Vec<EffectCommand>,
}

/// Coarse-grained monthly instruction for one NPC ship company returned by Lua.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NpcMonthInstruction {
    pub npc_id: String,
    #[serde(default)]
    pub accept_contract_id: Option<String>,
    #[serde(default = "default_build_months")]
    pub build_months: u32,
    #[serde(default)]
    pub material_cost: f64,
    #[serde(default)]
    pub material_demand: BTreeMap<String, f64>,
    #[serde(default)]
    pub rd_spend: f64,
    #[serde(default)]
    pub unlock_and_patent_process: Option<String>,
    #[serde(default)]
    pub license_process: Option<String>,
    #[serde(default)]
    pub expand_shipyard: bool,
    #[serde(default)]
    pub note: String,
}

fn default_build_months() -> u32 {
    2
}

/// Coarse-grained world-pack market adjustment computed once per month in Lua.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldMarketAdjustment {
    #[serde(default = "default_one_f64")]
    pub reward_mult: f64,
    #[serde(default)]
    pub price_pressure: BTreeMap<String, f64>,
}

fn default_one_f64() -> f64 {
    1.0
}

impl Default for WorldMarketAdjustment {
    fn default() -> Self {
        Self {
            reward_mult: 1.0,
            price_pressure: BTreeMap::new(),
        }
    }
}

pub trait ScriptHooks {
    fn compute_modifiers(&self, state: &WorldState) -> Result<ScriptModifiers, CoreError>;

    fn on_month_tick(
        &self,
        state: &WorldState,
        month_roll: u32,
        survey_ctx: Option<&SurveyTriggerCtx>,
    ) -> Result<Vec<EventCardDraft>, CoreError>;

    fn resolve_event_choice(
        &self,
        state: &WorldState,
        card: &EventCard,
        option_id: &str,
    ) -> Result<EventResolution, CoreError>;

    fn choose_ai_action(
        &self,
        state: &WorldState,
        candidates: &[LegalAction],
        profile: &str,
    ) -> Result<AiDecision, CoreError>;

    /// Coarse-grained monthly batch tick for all NPC ship companies.
    fn simulate_npc_month(
        &self,
        state: &WorldState,
        rules: &sc_data::GameRules,
    ) -> Result<Vec<NpcMonthInstruction>, CoreError>;

    /// Coarse-grained monthly world-pack market & contract climate evaluation.
    fn evaluate_world_market(
        &self,
        state: &WorldState,
        rules: &sc_data::GameRules,
    ) -> Result<WorldMarketAdjustment, CoreError>;
}

/// Pure-Rust fallback hooks used in isolated `sc-core` unit tests when no Lua VM is mounted.
#[derive(Debug, Default)]
pub struct DefaultHooks;

impl ScriptHooks for DefaultHooks {
    fn compute_modifiers(&self, state: &WorldState) -> Result<ScriptModifiers, CoreError> {
        let mut mods = ScriptModifiers::default();
        for (k, &v) in &state.rd.unlocked_modifiers {
            if let Some(job) = k
                .strip_prefix("job_")
                .and_then(|s| s.strip_suffix("_output_mult"))
            {
                *mods.job_output_mult.entry(job.to_string()).or_insert(0.0) += v;
            } else if k == "rd_speed_mult" {
                mods.rd_speed_mult += v;
            } else if k == "planet_happiness_add" {
                mods.planet_happiness_add += v;
            } else if k == "planet_crime_add" {
                mods.planet_crime_add += v;
            } else if k == "survey_chance_bonus" {
                mods.survey_chance_bonus += v;
            }
        }
        Ok(mods)
    }

    fn on_month_tick(
        &self,
        _state: &WorldState,
        _month_roll: u32,
        _survey_ctx: Option<&SurveyTriggerCtx>,
    ) -> Result<Vec<EventCardDraft>, CoreError> {
        Ok(Vec::new())
    }

    fn resolve_event_choice(
        &self,
        _state: &WorldState,
        card: &EventCard,
        option_id: &str,
    ) -> Result<EventResolution, CoreError> {
        let opt = card
            .options
            .iter()
            .find(|o| o.id == option_id)
            .ok_or_else(|| CoreError::InvalidAction("找不到对应事件选项".into()))?;
        Ok(EventResolution {
            outcome: opt.label.clone(),
            commands: Vec::new(),
        })
    }

    fn choose_ai_action(
        &self,
        _state: &WorldState,
        _candidates: &[LegalAction],
        profile: &str,
    ) -> Result<AiDecision, CoreError> {
        Ok(AiDecision {
            profile: profile.to_string(),
            action: crate::state::Action::Wait,
            label: "维持现状并推进".into(),
            reason: "默认规则下维持现有排程与生产。".into(),
            top_candidates: Vec::new(),
        })
    }

    fn simulate_npc_month(
        &self,
        _state: &WorldState,
        _rules: &sc_data::GameRules,
    ) -> Result<Vec<NpcMonthInstruction>, CoreError> {
        Ok(Vec::new())
    }

    fn evaluate_world_market(
        &self,
        _state: &WorldState,
        _rules: &sc_data::GameRules,
    ) -> Result<WorldMarketAdjustment, CoreError> {
        Ok(WorldMarketAdjustment::default())
    }
}
