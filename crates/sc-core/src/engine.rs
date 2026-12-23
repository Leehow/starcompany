//! Core game engine transitions, action validation, legal action enumeration,
//! event effect execution, and scheduled task conflict checking.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sc_data::GameRules;
use serde_json::json;
use uuid::Uuid;

use crate::economy;
use crate::hooks::{CoreError, EffectCommand, EventCardDraft, ScriptHooks, SurveyTriggerCtx};
use crate::milli::Milli;
use crate::rng::DeterministicRng;
use crate::ship_company;
use crate::ship_design::{check_contract_acceptance, evaluate_blueprint};
use crate::state::{
    Action, ActiveRdProject, AiDecision, BuildOrder, EconomyLedger, EventCard, EventHistoryEntry,
    EventsState, FleetState, HomeworldState, IndustryState, LegalAction, MarketQuote, PendingOrder,
    RdState, SaveKind, ScheduledTask, SocietyProgramState, StepSummary, SurveyState,
    SurveyTargetRecord, TutorialState, WorldState, DAYS_PER_MONTH,
};

pub const STRATEGY_PROFILES: &[&str] = &["balanced", "economy", "science", "defense", "expansion"];
pub const AI_PROFILES: &[&str] = &["balanced", "industrial", "rd_rush", "security_first"];

#[derive(Debug, Clone)]
pub struct ActionOutcome {
    pub state: WorldState,
    pub settled_ledgers: Vec<EconomyLedger>,
    pub resolved_events: Vec<EventHistoryEntry>,
}

pub fn new_game(
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    preset_id: &str,
) -> Result<WorldState, CoreError> {
    let default_pack = rules
        .world_packs
        .first()
        .map(|w| w.id.as_str())
        .unwrap_or("frontier_trade");
    new_game_with_world_pack(rules, hooks, preset_id, default_pack)
}

pub fn new_game_with_world_pack(
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    preset_id: &str,
    world_pack_id: &str,
) -> Result<WorldState, CoreError> {
    let preset = rules
        .preset(preset_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司预设: {preset_id}")))?;
    let planet_def = rules
        .planets
        .classes
        .iter()
        .find(|p| p.id == preset.planet_class);

    let mut resources = BTreeMap::new();
    let mut capacity = BTreeMap::new();
    let mut market = BTreeMap::new();
    for res in &rules.resources {
        let bonus = preset
            .starting_resources_bonus
            .get(&res.id)
            .copied()
            .unwrap_or(0.0);
        resources.insert(res.id.clone(), Milli::from_f64(res.opening_stock + bonus));
        capacity.insert(res.id.clone(), Milli::from_f64(res.capacity));
        if res.tradable {
            market.insert(
                res.id.clone(),
                MarketQuote {
                    buy: Milli::from_int(res.base_market_price + 1),
                    sell: Milli::from_int(res.base_market_price),
                },
            );
        }
    }

    let save_id = Uuid::new_v4().simple().to_string();
    let seed = Uuid::new_v4().simple().to_string();
    let start_date = WorldState::format_date_from_days(rules.defines.start_year, 0);
    let ship_company = ship_company::initial_state(rules, world_pack_id, &start_date, &seed)?;

    let mut state = WorldState {
        save_id,
        save_kind: SaveKind::Active,
        preset_id: preset.id.clone(),
        stellaris_preset_ref: preset.stellaris_preset_ref.clone(),
        company_name: preset.company_name.clone(),
        date: start_date,
        days_elapsed: 0,
        months_elapsed: 0,
        auto_pause_reason: None,
        seed,
        resources,
        capacity,
        market,
        pending_orders: Vec::new(),
        homeworld: HomeworldState {
            name: preset.homeworld_name.clone(),
            planet_class: preset.planet_class.clone(),
            stellaris_planet_class: planet_def.and_then(|p| p.stellaris_id.clone()),
            population: rules.defines.economy.initial_population,
            base_slots: rules.planets.default_homeworld_base_slots.clone(),
            buildings: BTreeMap::new(),
            priority_job: None,
            society_program: None,
        },
        rd: RdState {
            base_team_capacity: preset.initial_team_capacity,
            team_capacity: preset.initial_team_capacity,
            completed: Vec::new(),
            active: Vec::new(),
            stored_points: BTreeMap::from([
                ("physics".to_string(), Milli::ZERO),
                ("society".to_string(), Milli::ZERO),
                ("engineering".to_string(), Milli::ZERO),
            ]),
            unlocked_modifiers: BTreeMap::new(),
        },
        industry: IndustryState {
            queue: Vec::new(),
            fleets: vec![FleetState {
                id: "fleet_1".into(),
                name: "第1护航编队".into(),
                ship_type: "corvette".into(),
                ships: 1,
                system: "home".into(),
                route: Vec::new(),
            }],
            next_order_id: 1,
        },
        survey: SurveyState {
            enabled: false,
            failures: 0,
            last_month: None,
            targets: BTreeMap::new(),
        },
        events: EventsState {
            pending: Vec::new(),
            history: Vec::new(),
            flags: BTreeSet::new(),
            vars: BTreeMap::new(),
            instance_sequence: 0,
        },
        ship_company,
        tutorial: TutorialState::default(),
        strategy: "balanced".into(),
        ai_profile: preset.default_ai_profile.clone(),
        tasks: Vec::new(),
        forecast: None,
        last_ledger: None,
        recent_reports: Vec::new(),
        last_ai_decision: None,
        cached_monthly_mods: None,
    };

    refresh(&mut state, rules, hooks)?;
    Ok(state)
}

pub fn refresh(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
) -> Result<(), CoreError> {
    recompute_rd_capacity_and_modifiers(state, rules);
    let mods = hooks.compute_modifiers(state)?;
    state.cached_monthly_mods = Some(mods.clone());
    refresh_with_mods(state, rules, &mods);
    Ok(())
}

/// Pure-Rust forecast refresh using cached monthly Lua modifiers (strictly 0 Lua calls mid-month).
pub fn refresh_cached(state: &mut WorldState, rules: &GameRules) {
    recompute_rd_capacity_and_modifiers(state, rules);
    let mods = state.cached_monthly_mods.clone().unwrap_or_default();
    refresh_with_mods(state, rules, &mods);
}

fn refresh_with_mods(
    state: &mut WorldState,
    rules: &GameRules,
    mods: &crate::hooks::ScriptModifiers,
) {
    // Allow Lua to customize market buy spread.
    if let Some(spread) = mods.market_buy_spread {
        for res in &rules.resources {
            if res.tradable {
                let sell = Milli::from_int(res.base_market_price);
                let buy = Milli::from_f64((res.base_market_price as f64) + spread.max(0.0));
                state.market.insert(res.id.clone(), MarketQuote { buy, sell });
            }
        }
    }

    let forecast = economy::forecast(state, rules, mods);
    state.forecast = Some(forecast);
    refresh_task_previews(state, rules);
}

fn recompute_rd_capacity_and_modifiers(state: &mut WorldState, rules: &GameRules) {
    let mut aggregated = BTreeMap::new();
    for proj_id in &state.rd.completed {
        if let Some(def) = rules.rd_project(proj_id) {
            for (k, &v) in &def.modifiers {
                *aggregated.entry(k.clone()).or_insert(0.0) += v;
            }
        }
    }
    let building_team_bonus: u32 = rules
        .buildings
        .iter()
        .map(|b| {
            let cnt = state.homeworld.buildings.get(&b.id).copied().unwrap_or(0);
            cnt * b.rd_team_slot_bonus
        })
        .sum();
    let rd_team_bonus = aggregated
        .get("rd_team_capacity_add")
        .copied()
        .unwrap_or(0.0)
        .max(0.0) as u32;
    state.rd.team_capacity = state.rd.base_team_capacity + building_team_bonus + rd_team_bonus;
    state.rd.unlocked_modifiers = aggregated;
}

pub fn find_route(rules: &GameRules, origin: &str, destination: &str) -> Option<Vec<String>> {
    if origin == destination {
        return Some(Vec::new());
    }
    let mut frontier = VecDeque::new();
    let mut visited = BTreeSet::new();
    frontier.push_back((origin.to_string(), Vec::new()));
    visited.insert(origin.to_string());

    while let Some((curr, route)) = frontier.pop_front() {
        if curr == destination {
            return Some(route);
        }
        if let Some(sys) = rules.system(&curr) {
            for n in &sys.neighbors {
                if visited.insert(n.clone()) {
                    let mut next_route = route.clone();
                    next_route.push(n.clone());
                    frontier.push_back((n.clone(), next_route));
                }
            }
        }
    }
    None
}

fn publish_event(state: &mut WorldState, draft: EventCardDraft) {
    state.events.instance_sequence += 1;
    let seq = state.events.instance_sequence;
    let instance_id = Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("sc-event:{}:{}:{}:{}", state.seed, seq, state.date, draft.id).as_bytes(),
    )
    .simple()
    .to_string();

    if let Some(ref target_id) = draft.target {
        if let Some(rec) = state.survey.targets.get_mut(target_id) {
            rec.status = "pending".into();
            rec.event_id = Some(draft.id.clone());
            rec.outcome = "待决异常事件".into();
        }
    }

    state.events.pending.push(EventCard {
        instance_id,
        id: draft.id,
        title: draft.title,
        text: draft.text,
        source: draft.source,
        target: draft.target,
        date: state.date.clone(),
        options: draft.options,
    });
}

fn apply_effect_command(state: &mut WorldState, cmd: EffectCommand) -> Result<(), CoreError> {
    match cmd {
        EffectCommand::AddResource { resource, amount } => {
            if !state.resources.contains_key(&resource) {
                return Err(CoreError::Script(format!("事件引用未知资源: {resource}")));
            }
            let cap = state
                .capacity
                .get(&resource)
                .copied()
                .unwrap_or(Milli::from_int(50_000));
            let cur = state
                .resources
                .get(&resource)
                .copied()
                .unwrap_or(Milli::ZERO);
            let next = (cur + Milli::from_f64(amount)).max(Milli::ZERO).min(cap);
            state.resources.insert(resource, next);
        }
        EffectCommand::AddStoredResearch { discipline, amount } => {
            if !matches!(discipline.as_str(), "physics" | "society" | "engineering") {
                return Err(CoreError::Script(format!("未知研发学科: {discipline}")));
            }
            let entry = state
                .rd
                .stored_points
                .entry(discipline)
                .or_insert(Milli::ZERO);
            *entry = (*entry + Milli::from_f64(amount)).max(Milli::ZERO);
        }
        EffectCommand::SetFlag { flag } => {
            state.events.flags.insert(flag);
        }
        EffectCommand::ClearFlag { flag } => {
            state.events.flags.remove(&flag);
        }
        EffectCommand::AddVar { key, delta } => {
            *state.events.vars.entry(key).or_insert(0.0) += delta;
        }
        EffectCommand::AddSurveyDeposit { target_id, deposit } => {
            if let Some(rec) = state.survey.targets.get_mut(&target_id) {
                rec.deposits.push(deposit);
            }
        }
        EffectCommand::AddSurveyModifier {
            target_id,
            modifier,
        } => {
            if let Some(rec) = state.survey.targets.get_mut(&target_id) {
                rec.modifiers.push(modifier);
            }
        }
        EffectCommand::PublishEvent { draft } => {
            publish_event(state, draft);
        }
    }
    Ok(())
}

fn record_order(state: &mut WorldState, action: &str, summary: String, before: &BTreeMap<String, Milli>) {
    let mut delta = BTreeMap::new();
    for (k, &after) in &state.resources {
        let prev = before.get(k).copied().unwrap_or(Milli::ZERO);
        if after != prev {
            delta.insert(k.clone(), after - prev);
        }
    }
    if !delta.is_empty() {
        state.pending_orders.push(PendingOrder {
            action: action.to_string(),
            summary,
            delta,
        });
    }
}

fn apply_atomic(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    action: &Action,
    resolved_events: &mut Vec<EventHistoryEntry>,
) -> Result<(), CoreError> {
    let before = state.resources.clone();
    match action {
        Action::Wait => {}
        Action::Trade {
            side,
            resource,
            amount,
        } => {
            if !matches!(side.as_str(), "buy" | "sell") || *amount <= 0 {
                return Err(CoreError::InvalidAction(
                    "交易方向须为 buy/sell，数量须为正整数".into(),
                ));
            }
            let quote = state
                .market
                .get(resource)
                .cloned()
                .ok_or_else(|| CoreError::InvalidAction(format!("不可交易资源: {resource}")))?;
            let unit_price = if side == "buy" { quote.buy } else { quote.sell };
            let total_trade = Milli(unit_price.raw() * amount);
            let qty = Milli::from_int(*amount);

            let (debit_key, credit_key, cost, gain) = if side == "buy" {
                ("trade", resource.as_str(), total_trade, qty)
            } else {
                (resource.as_str(), "trade", qty, total_trade)
            };

            let debit_stock = state
                .resources
                .get(debit_key)
                .copied()
                .unwrap_or(Milli::ZERO);
            if debit_stock < cost {
                return Err(CoreError::InvalidAction("库存不足，无法完成市场交易".into()));
            }
            let credit_stock = state
                .resources
                .get(credit_key)
                .copied()
                .unwrap_or(Milli::ZERO);
            let credit_cap = state
                .capacity
                .get(credit_key)
                .copied()
                .unwrap_or(Milli::from_int(50_000));
            if credit_stock + gain > credit_cap {
                return Err(CoreError::InvalidAction("交易将超出仓储上限".into()));
            }
            state.resources.insert(debit_key.to_string(), debit_stock - cost);
            state
                .resources
                .insert(credit_key.to_string(), credit_stock + gain);
            let res_name = rules
                .resource(resource)
                .map(|r| r.name.as_str())
                .unwrap_or(resource);
            record_order(
                state,
                "trade",
                format!(
                    "{} {} {}",
                    if side == "buy" { "买入" } else { "卖出" },
                    amount,
                    res_name
                ),
                &before,
            );
        }
        Action::Build { item_id } => {
            if let Some(b) = rules.building(item_id) {
                for pre in &b.prerequisites {
                    if !state.rd.completed.contains(pre) {
                        let pname = rules
                            .rd_project(pre)
                            .map(|p| p.name.as_str())
                            .unwrap_or(pre);
                        return Err(CoreError::InvalidAction(format!(
                            "需要先完成研发课题「{pname}」"
                        )));
                    }
                }
                if b.planet_limit > 0 {
                    let built = state.homeworld.buildings.get(&b.id).copied().unwrap_or(0);
                    let queued = state
                        .industry
                        .queue
                        .iter()
                        .filter(|o| o.item_id == b.id)
                        .count() as u32;
                    if built + queued >= b.planet_limit {
                        return Err(CoreError::InvalidAction(format!(
                            "总部星球最多建设 {} 座「{}」（含在建）",
                            b.planet_limit, b.name
                        )));
                    }
                }
                for (res, &amt) in &b.cost {
                    let need = Milli::from_f64(amt);
                    let have = state.resources.get(res).copied().unwrap_or(Milli::ZERO);
                    if have < need {
                        return Err(CoreError::InvalidAction("建造资源不足".into()));
                    }
                }
                for (res, &amt) in &b.cost {
                    let entry = state.resources.entry(res.clone()).or_insert(Milli::ZERO);
                    *entry -= Milli::from_f64(amt);
                }
                let id = state.industry.next_order_id;
                state.industry.next_order_id += 1;
                state.industry.queue.push(BuildOrder {
                    id,
                    item_id: b.id.clone(),
                    kind: "building".into(),
                    remaining_months: b.build_months,
                });
                record_order(state, "build", format!("建造 {}", b.name), &before);
            } else if let Some(s) = rules.ship(item_id) {
                for pre in &s.prerequisites {
                    if !state.rd.completed.contains(pre) {
                        let pname = rules
                            .rd_project(pre)
                            .map(|p| p.name.as_str())
                            .unwrap_or(pre);
                        return Err(CoreError::InvalidAction(format!(
                            "需要先完成研发课题「{pname}」"
                        )));
                    }
                }
                for (res, &amt) in &s.cost {
                    let need = Milli::from_f64(amt);
                    let have = state.resources.get(res).copied().unwrap_or(Milli::ZERO);
                    if have < need {
                        return Err(CoreError::InvalidAction("造船资源不足".into()));
                    }
                }
                for (res, &amt) in &s.cost {
                    let entry = state.resources.entry(res.clone()).or_insert(Milli::ZERO);
                    *entry -= Milli::from_f64(amt);
                }
                let id = state.industry.next_order_id;
                state.industry.next_order_id += 1;
                state.industry.queue.push(BuildOrder {
                    id,
                    item_id: s.id.clone(),
                    kind: "ship".into(),
                    remaining_months: s.build_months,
                });
                record_order(state, "build", format!("建造 {}", s.name), &before);
            } else {
                return Err(CoreError::InvalidAction(format!(
                    "未知建造或舰船项目: {item_id}"
                )));
            }
        }
        Action::MoveFleet {
            fleet_id,
            destination,
        } => {
            if rules.system(destination).is_none() {
                return Err(CoreError::InvalidAction(format!("未知星系: {destination}")));
            }
            let fleet = state
                .industry
                .fleets
                .iter_mut()
                .find(|f| f.id == *fleet_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰队: {fleet_id}")))?;
            if fleet.system == *destination {
                if !fleet.route.is_empty() {
                    fleet.route.clear();
                } else {
                    return Err(CoreError::InvalidAction("舰队已驻留于目标星系".into()));
                }
            } else {
                let route = find_route(rules, &fleet.system, destination)
                    .ok_or_else(|| CoreError::InvalidAction("星系间无可用超空间航线".into()))?;
                fleet.route = route;
            }
        }
        Action::PrioritizeJob { job_id } => {
            if !rules.jobs.iter().any(|j| j.id == *job_id) {
                return Err(CoreError::InvalidAction(format!("未知岗位: {job_id}")));
            }
            state.homeworld.priority_job = Some(job_id.clone());
        }
        Action::GovernHomeworld { months } => {
            if *months == 0 || *months > 1200 {
                return Err(CoreError::InvalidAction("福利治理期限须为 1~1200 个月".into()));
            }
            if state
                .homeworld
                .society_program
                .as_ref()
                .is_some_and(|p| p.status == "active")
            {
                return Err(CoreError::InvalidAction("总部星球已有进行中的福利治理项目".into()));
            }
            let base = state
                .forecast
                .as_ref()
                .map(|f| (f.planet_society.happiness, f.planet_society.crime))
                .unwrap_or((rules.defines.society.base_happiness, 24.0));
            state.homeworld.society_program = Some(SocietyProgramState {
                status: "active".into(),
                started_on: state.date.clone(),
                months: *months,
                elapsed: 0,
                remaining: *months,
                funded_months: 0,
                total_paid: Milli::ZERO,
                baseline_happiness: base.0,
                baseline_crime: base.1,
                last_installment: None,
            });
        }
        Action::SetSurvey { enabled } => {
            state.survey.enabled = *enabled;
        }
        Action::StartRdProject { project_id, teams } => {
            let def = rules
                .rd_project(project_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("未知研发课题: {project_id}")))?;
            if state.rd.completed.contains(project_id) {
                return Err(CoreError::InvalidAction("该研发课题已经结项".into()));
            }
            if state.rd.active.iter().any(|p| p.project_id == *project_id) {
                return Err(CoreError::InvalidAction("该研发课题已在攻关中".into()));
            }
            for pre in &def.prerequisites {
                if !state.rd.completed.contains(pre) {
                    let pname = rules
                        .rd_project(pre)
                        .map(|p| p.name.as_str())
                        .unwrap_or(pre);
                    return Err(CoreError::InvalidAction(format!(
                        "需要先结项前置课题「{pname}」"
                    )));
                }
            }
            if *teams == 0 || *teams > def.max_teams {
                return Err(CoreError::InvalidAction(format!(
                    "课题「{}」允许分配 1~{} 支研发团队",
                    def.name, def.max_teams
                )));
            }
            if *teams > state.free_rd_teams() {
                return Err(CoreError::InvalidAction(format!(
                    "空闲研发团队不足（当前空闲 {} 支，需要 {} 支）",
                    state.free_rd_teams(),
                    teams
                )));
            }
            state.rd.active.push(ActiveRdProject {
                project_id: def.id.clone(),
                assigned_teams: *teams,
                progress: Milli::ZERO,
                work_required: Milli::from_f64(def.work_required),
                started_on: state.date.clone(),
                months_spent: 0,
                total_budget_spent: BTreeMap::new(),
                funded_last_month: true,
            });
        }
        Action::AssignRdTeams { project_id, teams } => {
            let def = rules
                .rd_project(project_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("未知研发课题: {project_id}")))?;
            if *teams == 0 || *teams > def.max_teams {
                return Err(CoreError::InvalidAction(format!(
                    "课题「{}」允许分配 1~{} 支研发团队",
                    def.name, def.max_teams
                )));
            }
            let current_teams = state
                .rd
                .active
                .iter()
                .find(|p| p.project_id == *project_id)
                .map(|p| p.assigned_teams)
                .ok_or_else(|| CoreError::InvalidAction("该研发课题当前未立项".into()))?;
            let available = state.free_rd_teams() + current_teams;
            if *teams > available {
                return Err(CoreError::InvalidAction(format!(
                    "可用研发团队上限为 {available} 支"
                )));
            }
            if let Some(proj) = state.rd.active.iter_mut().find(|p| p.project_id == *project_id) {
                proj.assigned_teams = *teams;
            }
        }
        Action::CancelRdProject { project_id } => {
            let idx = state
                .rd
                .active
                .iter()
                .position(|p| p.project_id == *project_id)
                .ok_or_else(|| CoreError::InvalidAction("找不到进行中的研发课题".into()))?;
            state.rd.active.remove(idx);
        }
        Action::ResolveEvent {
            instance_id,
            option_id,
        } => {
            let idx = state
                .events
                .pending
                .iter()
                .position(|c| c.instance_id == *instance_id)
                .ok_or_else(|| CoreError::InvalidAction("找不到对应的待决事件实例".into()))?;
            let card = state.events.pending[idx].clone();
            let opt = card
                .options
                .iter()
                .find(|o| o.id == *option_id)
                .ok_or_else(|| CoreError::InvalidAction("此事件不存在所选选项".into()))?
                .clone();

            let resolution = hooks.resolve_event_choice(state, &card, option_id)?;
            state.events.pending.remove(idx);
            for cmd in resolution.commands {
                apply_effect_command(state, cmd)?;
            }
            if let Some(ref target_id) = card.target {
                if let Some(rec) = state.survey.targets.get_mut(target_id) {
                    rec.status = "resolved".into();
                    rec.outcome = resolution.outcome.clone();
                }
            }
            let entry = EventHistoryEntry {
                instance_id: card.instance_id,
                id: card.id,
                title: card.title,
                date: state.date.clone(),
                option_id: opt.id,
                option_label: opt.label,
                outcome: resolution.outcome,
                target: card.target,
            };
            state.events.history.push(entry.clone());
            resolved_events.push(entry);
            record_order(state, "event", "事件处置".into(), &before);
        }
        Action::SetStrategy { profile } => {
            if !STRATEGY_PROFILES.contains(&profile.as_str()) {
                return Err(CoreError::InvalidAction("无效的战略倾向".into()));
            }
            state.strategy = profile.clone();
        }
        Action::SetAiProfile { profile } => {
            if !AI_PROFILES.contains(&profile.as_str()) {
                return Err(CoreError::InvalidAction("无效的传统 AI 策略档案".into()));
            }
            state.ai_profile = profile.clone();
        }
        Action::ScheduleTask { offset, action } => {
            if *offset > 1200 {
                return Err(CoreError::InvalidAction("排程偏移须在 0~1200 个月内".into()));
            }
            if matches!(
                action.as_ref(),
                Action::Advance { .. }
                    | Action::ScheduleTask { .. }
                    | Action::CancelTask { .. }
                    | Action::ResolveEvent { .. }
            ) {
                return Err(CoreError::InvalidAction("该动作不支持排入任务序列".into()));
            }
            let due_date =
                WorldState::format_date(rules.defines.start_year, state.months_elapsed + offset);
            state.tasks.push(ScheduledTask {
                id: Uuid::new_v4().simple().to_string(),
                scheduled_on: state.date.clone(),
                date: due_date,
                status: "pending".into(),
                weight: task_weight(&state.strategy, action),
                preview: "待核验".into(),
                outcome: String::new(),
                action: (**action).clone(),
            });
        }
        Action::CancelTask { task_id } => {
            let task = state
                .tasks
                .iter_mut()
                .find(|t| t.id == *task_id && t.status == "pending")
                .ok_or_else(|| CoreError::InvalidAction("只能撤销待执行的排程任务".into()))?;
            task.status = "cancelled".into();
            task.outcome = "已撤销".into();
        }
        Action::SwitchWorldPack { world_pack_id } => {
            ship_company::switch_world_pack(state, rules, world_pack_id)?;
        }
        Action::ProduceIndustrialGood { good_id, quantity } => {
            ship_company::produce_industrial_good(state, rules, good_id, *quantity)?;
            record_order(state, "manufacture", format!("加工工业品 {good_id} × {quantity}"), &before);
        }
        Action::ProduceShipPart {
            part_id,
            process_id,
            quantity,
        } => {
            ship_company::produce_ship_part(state, rules, part_id, process_id, *quantity)?;
            record_order(
                state,
                "manufacture",
                format!("制造部件 {part_id}({process_id}) × {quantity}"),
                &before,
            );
        }
        Action::SaveBlueprint { blueprint } => {
            ship_company::save_blueprint(state, rules, blueprint.clone())?;
        }
        Action::AcceptContract { contract_id } => {
            ship_company::accept_contract(state, contract_id)?;
        }
        Action::StartShipyardBuild {
            blueprint_id,
            contract_id,
            auto_procure,
        } => {
            ship_company::start_shipyard_build(
                state,
                rules,
                blueprint_id,
                contract_id.as_deref(),
                *auto_procure,
            )?;
            let summary = state
                .ship_company
                .shipyard_builds
                .last()
                .map(|j| {
                    format!(
                        "船坞排产「{}」（总料值 {:.2}，现金补采 {:.2}）",
                        j.blueprint_name,
                        j.cost_breakdown.total_bom_value,
                        j.cost_breakdown.cash_to_spend
                    )
                })
                .unwrap_or_else(|| format!("船坞排产 {blueprint_id}"));
            record_order(state, "shipyard", summary, &before);
        }
        Action::RegisterPatent { process_id } => {
            ship_company::register_patent(state, rules, process_id)?;
            record_order(state, "patent", format!("登记工艺专利 {process_id}"), &before);
        }
        Action::UnlockWorkshopImprovement { improvement_id } => {
            ship_company::unlock_workshop_improvement(state, rules, improvement_id)?;
            record_order(
                state,
                "workshop_improvement",
                format!("落地厂房实用专利 {improvement_id}"),
                &before,
            );
        }
        Action::LicensePatent { patent_id } => {
            ship_company::license_patent(state, rules, patent_id)?;
            record_order(
                state,
                "patent_license",
                format!("签约引进工艺专利 {patent_id}"),
                &before,
            );
        }
        Action::PromotePatent { patent_id } => {
            ship_company::promote_patent(state, patent_id)?;
            record_order(
                state,
                "patent_promote",
                format!("商业推广专利授权 {patent_id}"),
                &before,
            );
        }
        Action::SetCorporateStrategy {
            focus_mode,
            sourcing_policies,
        } => {
            crate::ecosystem::set_corporate_strategy(state, focus_mode, sourcing_policies.clone())?;
            ship_company::refresh_capacities_pub(state);
        }
        Action::BuyFromEcosystemCompany {
            company_id,
            quantity,
        } => {
            let summary =
                crate::ecosystem::buy_from_ecosystem_company(state, rules, company_id, *quantity)?;
            record_order(state, "b2b_buy", summary, &before);
        }
        Action::SellToEcosystem {
            item_kind,
            item_id,
            quantity,
        } => {
            let summary =
                crate::ecosystem::sell_to_ecosystem(state, rules, item_kind, item_id, *quantity)?;
            record_order(state, "b2b_sell", summary, &before);
        }
        Action::LicenseBlueprintOut {
            blueprint_id,
            buyer_company_id,
        } => {
            let summary = crate::ecosystem::license_blueprint_out(
                state,
                rules,
                blueprint_id,
                buyer_company_id,
            )?;
            record_order(state, "blueprint_license", summary, &before);
        }
        Action::BuyStudioBlueprint { company_id } => {
            let summary = crate::ecosystem::buy_studio_blueprint(state, rules, company_id)?;
            record_order(state, "b2b_blueprint", summary, &before);
        }
        Action::OutsourceBuildAssembly {
            build_id,
            company_id,
            labor_hours,
        } => {
            let summary = crate::ecosystem::outsource_build_assembly(
                state,
                build_id,
                company_id,
                *labor_hours,
            )?;
            record_order(state, "b2b_outsource", summary, &before);
        }
        Action::FulfillSystemBuyOrder { order_id } => {
            let summary = crate::consumption::fulfill_system_buy_order(state, rules, order_id)?;
            record_order(state, "system_buy_order", summary, &before);
        }
        Action::UpdateTutorial {
            active,
            step,
            completed,
            skipped,
            claim_reward,
        } => {
            if let Some(a) = active {
                state.tutorial.active = *a;
            }
            if let Some(s) = step {
                state.tutorial.step = (*s).min(5);
            }
            if let Some(c) = completed {
                state.tutorial.completed = *c;
                if *c {
                    state.tutorial.active = false;
                }
            }
            if let Some(sk) = skipped {
                state.tutorial.skipped = *sk;
                if *sk {
                    state.tutorial.active = false;
                }
            }
            if *claim_reward && !state.tutorial.reward_claimed {
                let bonus_trade = Milli::from_int(120);
                let cap = state
                    .capacity
                    .get("trade")
                    .copied()
                    .unwrap_or(Milli::from_int(50_000));
                let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
                let next_trade = (cur + bonus_trade).min(cap);
                let added = next_trade - cur;
                state.resources.insert("trade".into(), next_trade);
                *state
                    .rd
                    .stored_points
                    .entry("engineering".into())
                    .or_insert(Milli::ZERO) += Milli::from_int(30);
                state.events.flags.insert("首舰启航认证".into());
                state.tutorial.reward_claimed = true;
                state.tutorial.completed = true;
                state.tutorial.active = false;
                state.tutorial.step = 5;
                state.ship_company.financial_log.push(crate::ship_company::CompanyTxRecord {
                    date: state.date.clone(),
                    kind: "tutorial_bonus".into(),
                    title: "新手教学毕业认证「首舰启航」".into(),
                    cash_delta: added.to_f64(),
                    detail: format!(
                        "星区行商公会启航补贴 +{:.2} 贸易信用 · +30 工程学研发点 · 徽章「首舰启航认证」",
                        added.to_f64()
                    ),
                });
                if state.ship_company.financial_log.len() > 80 {
                    let excess = state.ship_company.financial_log.len() - 80;
                    state.ship_company.financial_log.drain(0..excess);
                }
                record_order(state, "tutorial_bonus", "新手教学毕业奖励".into(), &before);
            }
        }
        Action::Advance { .. } | Action::AdvanceDays { .. } => {
            return Err(CoreError::InvalidAction("Advance / AdvanceDays 应由主循环调度".into()));
        }
    }
    Ok(())
}

fn task_category(action: &Action) -> &'static str {
    match action {
        Action::StartRdProject { .. }
        | Action::AssignRdTeams { .. }
        | Action::CancelRdProject { .. }
        | Action::SetSurvey { .. } => "science",
        Action::MoveFleet { .. } => "defense",
        Action::Build { item_id } if item_id == "corvette" || item_id == "survey_vessel" => {
            "defense"
        }
        Action::Build { item_id } if item_id.contains("research") || item_id.contains("rd_") => {
            "science"
        }
        _ => "economy",
    }
}

fn task_weight(strategy: &str, action: &Action) -> i32 {
    if task_category(action) == strategy {
        2
    } else {
        1
    }
}

fn refresh_task_previews(state: &mut WorldState, rules: &GameRules) {
    let strategy = state.strategy.clone();
    let current_date = state.date.clone();
    let mut trial = state.clone();
    let hooks = crate::hooks::DefaultHooks;
    let mut dummy_events = Vec::new();

    // Update weights first.
    for t in &mut state.tasks {
        if t.status == "pending" {
            t.weight = task_weight(&strategy, &t.action);
        }
    }

    // Collect indices due this month sorted by weight desc.
    let mut due_indices: Vec<usize> = state
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.status == "pending" && t.date == current_date)
        .map(|(i, _)| i)
        .collect();
    due_indices.sort_by(|&a, &b| state.tasks[b].weight.cmp(&state.tasks[a].weight));

    for idx in due_indices {
        let act = state.tasks[idx].action.clone();
        match apply_atomic(&mut trial, rules, &hooks, &act, &mut dummy_events) {
            Ok(()) => state.tasks[idx].preview = "预计可执行".into(),
            Err(e) => state.tasks[idx].preview = e.to_string(),
        }
    }

    for t in &mut state.tasks {
        if t.status == "pending" && t.date > current_date {
            t.preview = "到期核算库存与条件".into();
        }
    }
}

fn execute_due_tasks(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    notes: &mut Vec<String>,
    resolved_events: &mut Vec<EventHistoryEntry>,
) {
    let current_date = state.date.clone();
    let mut due_indices: Vec<usize> = state
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.status == "pending" && t.date == current_date)
        .map(|(i, _)| i)
        .collect();
    due_indices.sort_by(|&a, &b| state.tasks[b].weight.cmp(&state.tasks[a].weight));

    for idx in due_indices {
        let act = state.tasks[idx].action.clone();
        match apply_atomic(state, rules, hooks, &act, resolved_events) {
            Ok(()) => {
                state.tasks[idx].status = "done".into();
                state.tasks[idx].outcome = "已执行".into();
                notes.push(format!("{} · 执行排程任务成功", current_date));
            }
            Err(e) => {
                state.tasks[idx].status = "failed".into();
                state.tasks[idx].outcome = e.to_string();
                notes.push(format!("{} · 排程任务失败: {}", current_date, e));
            }
        }
    }
}

fn advance_monthly_macro(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    notes: &mut Vec<String>,
) -> Result<EconomyLedger, CoreError> {
    // Economy + R&D + Society monthly settlement on the 1st of each month.
    recompute_rd_capacity_and_modifiers(state, rules);
    let mods = hooks.compute_modifiers(state)?;
    let mut ledger = economy::forecast(state, rules, &mods);
    ledger.date = Some(state.date.clone());

    state.resources = ledger.closing.clone();
    state.pending_orders.clear();
    state.homeworld.population += ledger.growth;

    // Persist society welfare progress.
    if let (Some(prog), Some(inst)) = (
        state.homeworld.society_program.as_mut(),
        ledger.society_program.clone(),
    ) {
        prog.elapsed += 1;
        prog.remaining = prog.remaining.saturating_sub(1);
        if inst.funded {
            prog.funded_months += 1;
        }
        prog.total_paid += inst.paid;
        prog.last_installment = Some(inst);
        if prog.remaining == 0 {
            prog.status = "completed".into();
            notes.push(format!(
                "{} · 总部福利治理项目到期（累计投入消费品 {}）",
                state.date,
                prog.total_paid.to_f64()
            ));
        }
    }

    // Persist project-based R&D progress and handle completions.
    let mut completed_now = Vec::new();
    let mut used_stored_by_disc: BTreeMap<String, Milli> = BTreeMap::new();
    for line in &ledger.rd_progress {
        if let Some(proj) = state
            .rd
            .active
            .iter_mut()
            .find(|p| p.project_id == line.project_id)
        {
            proj.progress = line.progress_after;
            proj.months_spent += 1;
            proj.funded_last_month = line.budget_funded;
            // Track stored points consumption (capped by discipline monthly output).
            if let Some(def) = rules.rd_project(&proj.project_id) {
                let base_out = ledger
                    .research_points
                    .get(&def.discipline)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                let bank = state
                    .rd
                    .stored_points
                    .get(&def.discipline)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                if bank.raw() > 0 {
                    let spent = bank.min(base_out);
                    used_stored_by_disc
                        .entry(def.discipline.clone())
                        .and_modify(|v| *v = (*v).max(spent))
                        .or_insert(spent);
                }
            }
            if line.completed {
                completed_now.push((line.project_id.clone(), line.project_name.clone()));
            }
        }
    }
    for (disc, spent) in used_stored_by_disc {
        if let Some(bank) = state.rd.stored_points.get_mut(&disc) {
            *bank = bank.saturating_sub(spent);
        }
    }
    for (pid, pname) in completed_now {
        state.rd.active.retain(|p| p.project_id != pid);
        if !state.rd.completed.contains(&pid) {
            state.rd.completed.push(pid);
        }
        notes.push(format!("{} · 研发结项「{}」", state.date, pname));
    }

    // 4. Advance fleet movement & build queue.
    for fleet in &mut state.industry.fleets {
        if !fleet.route.is_empty() {
            let next_sys = fleet.route.remove(0);
            fleet.system = next_sys.clone();
            let sname = rules
                .system(&next_sys)
                .map(|s| s.name.as_str())
                .unwrap_or(&next_sys);
            notes.push(format!(
                "{} · {} {} {}",
                state.date,
                fleet.name,
                if fleet.route.is_empty() {
                    "抵达"
                } else {
                    "途经"
                },
                sname
            ));
        }
    }

    if let Some(order) = state.industry.queue.first_mut() {
        order.remaining_months = order.remaining_months.saturating_sub(1);
    }
    if state
        .industry
        .queue
        .first()
        .is_some_and(|o| o.remaining_months == 0)
    {
        let finished = state.industry.queue.remove(0);
        if finished.kind == "ship" {
            let num = state.industry.fleets.len() + 1;
            let ship_name = rules
                .ship(&finished.item_id)
                .map(|s| s.name.as_str())
                .unwrap_or("舰船");
            state.industry.fleets.push(FleetState {
                id: format!("fleet_{num}"),
                name: format!("第{num}{ship_name}编队"),
                ship_type: finished.item_id.clone(),
                ships: 1,
                system: "home".into(),
                route: Vec::new(),
            });
            notes.push(format!("{} · 舰船竣工「{}」", state.date, ship_name));
        } else {
            *state
                .homeworld
                .buildings
                .entry(finished.item_id.clone())
                .or_insert(0) += 1;
            let bname = rules
                .building(&finished.item_id)
                .map(|b| b.name.as_str())
                .unwrap_or(&finished.item_id);
            notes.push(format!("{} · 建筑竣工「{}」", state.date, bname));
        }
    }

    recompute_rd_capacity_and_modifiers(state, rules);

    // 5. Asteroid survey progression + deterministic anomaly roll.
    let mut survey_ctx = None;
    if state.survey.enabled && state.events.pending.is_empty() {
        let total_slots: usize = rules.systems.iter().map(|s| s.asteroids as usize).sum();
        let done_count = state.survey.targets.len();
        if done_count < total_slots {
            // Find next un-surveyed system/asteroid deterministically.
            let mut cursor = done_count;
            let mut chosen = None;
            for sys in &rules.systems {
                let count = sys.asteroids as usize;
                if cursor < count {
                    chosen = Some((sys.id.clone(), sys.name.clone(), (cursor as u32) + 1));
                    break;
                }
                cursor -= count;
            }
            if let Some((sys_id, sys_name, idx)) = chosen {
                let target_id = format!("{sys_id}:{idx}");
                state.survey.targets.insert(
                    target_id.clone(),
                    SurveyTargetRecord {
                        target_id: target_id.clone(),
                        system: sys_id.clone(),
                        asteroid_index: idx,
                        survey_date: state.date.clone(),
                        status: "no_anomaly".into(),
                        event_id: None,
                        deposits: Vec::new(),
                        modifiers: Vec::new(),
                        outcome: "未发现异常。".into(),
                    },
                );
                state.survey.last_month = Some(state.months_elapsed);

                let survey_ship_bonus: f64 = state
                    .industry
                    .fleets
                    .iter()
                    .filter_map(|f| rules.ship(&f.ship_type).map(|s| s.survey_bonus * f64::from(f.ships)))
                    .sum();
                let bonus_400 = ((mods.survey_chance_bonus + survey_ship_bonus)
                    * f64::from(rules.defines.survey.scale_400))
                    .round() as u32;
                let threshold = rules.defines.survey.base_chance_400
                    + rules.defines.survey.failure_increment_400 * state.survey.failures
                    + bonus_400;

                let mut rng = DeterministicRng::from_label(&state.seed, &target_id);
                let roll = rng.randrange(rules.defines.survey.scale_400);
                let anomaly_hit = roll < threshold;
                let anomaly_roll = rng.randrange(1000);
                if anomaly_hit {
                    state.survey.failures = 0;
                    notes.push(format!(
                        "{} · 调查 {} 第 {} 号小行星发现异常信号",
                        state.date, sys_name, idx
                    ));
                } else {
                    state.survey.failures += 1;
                }
                survey_ctx = Some(SurveyTriggerCtx {
                    target_id,
                    system_id: sys_id,
                    system_name: sys_name,
                    asteroid_index: idx,
                    anomaly_hit,
                    anomaly_roll,
                });
            }
        }
    }

    // 5.5. Ship company Monthly 1st macro settlement (patent royalties, coarse Lua NPCs, market clearing).
    let sc_settlement = ship_company::advance_month_macro(state, rules, hooks, notes)?;
    if !sc_settlement.cashflows.is_empty() {
        let mut affected = BTreeSet::new();
        for cf in sc_settlement.cashflows {
            affected.insert(cf.resource.clone());
            if cf.amount.raw() > 0 {
                *ledger
                    .produced
                    .entry(cf.resource.clone())
                    .or_insert(Milli::ZERO) += cf.amount;
            } else if cf.amount.raw() < 0 {
                *ledger
                    .consumed
                    .entry(cf.resource.clone())
                    .or_insert(Milli::ZERO) += -cf.amount;
            }
            ledger.cashflows.push(cf);
        }
        for res in affected {
            let actual_close = state.resources.get(&res).copied().unwrap_or(Milli::ZERO);
            let open = ledger.opening.get(&res).copied().unwrap_or(Milli::ZERO);
            let prod = ledger.produced.get(&res).copied().unwrap_or(Milli::ZERO);
            let cons = ledger.consumed.get(&res).copied().unwrap_or(Milli::ZERO);
            let raw_end = open + prod - cons;
            let over = if raw_end > actual_close {
                raw_end - actual_close
            } else {
                Milli::ZERO
            };
            ledger.overflow.insert(res.clone(), over);
            ledger.closing.insert(res.clone(), actual_close);
            ledger.net.insert(res, actual_close - open);
        }
    }

    // 6. Lua monthly events & survey anomalies.
    let mut month_rng = DeterministicRng::from_label(&state.seed, &format!("month:{}", state.months_elapsed));
    let month_roll = month_rng.randrange(1000);
    let drafts = hooks.on_month_tick(state, month_roll, survey_ctx.as_ref())?;
    for draft in drafts {
        notes.push(format!("{} · 触发事件「{}」", state.date, draft.title));
        publish_event(state, draft);
    }

    state.last_ledger = Some(ledger.clone());
    Ok(ledger)
}

struct DayTickInfo {
    settled_month: bool,
    ship_delivered: bool,
}

fn advance_single_day(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    notes: &mut Vec<String>,
    resolved_events: &mut Vec<EventHistoryEntry>,
    settled_ledgers: &mut Vec<EconomyLedger>,
) -> Result<DayTickInfo, CoreError> {
    // Normalize older saves created before `days_elapsed` existed.
    if state.days_elapsed == 0 && state.months_elapsed > 0 {
        state.days_elapsed = state.months_elapsed * DAYS_PER_MONTH;
    }

    // Execute scheduled tasks due on the 1st before stepping into the month.
    if state.days_elapsed % DAYS_PER_MONTH == 0 {
        execute_due_tasks(state, rules, hooks, notes, resolved_events);
    }

    // Advance calendar by 1 day (fixed 30 days / month, 360 days / year).
    state.days_elapsed += 1;
    state.date = WorldState::format_date_from_days(rules.defines.start_year, state.days_elapsed);

    // Daily pure-Rust tick: factory queues, 4-stage shipyard builds, contract countdowns.
    let daily = ship_company::advance_day(state, rules, notes);

    // Monthly 1st macro settlement (every 30 days).
    let mut settled_month = false;
    if state.days_elapsed % DAYS_PER_MONTH == 0 {
        state.months_elapsed = state.days_elapsed / DAYS_PER_MONTH;
        let ledger = advance_monthly_macro(state, rules, hooks, notes)?;
        settled_ledgers.push(ledger);
        settled_month = true;
    }

    Ok(DayTickInfo {
        settled_month,
        ship_delivered: daily.ship_delivered,
    })
}

pub fn apply_action(
    state: &WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    action: &Action,
) -> Result<ActionOutcome, CoreError> {
    let mut next = state.clone();
    next.auto_pause_reason = None;
    let mut settled_ledgers = Vec::new();
    let mut resolved_events = Vec::new();

    let mut need_refresh = true;
    match action {
        Action::Advance { months } => {
            if *months == 0 || *months > 1200 {
                return Err(CoreError::InvalidAction("推进月数须为 1~1200".into()));
            }
            if !next.events.pending.is_empty() {
                return Err(CoreError::EventPending);
            }
            let start_date = next.date.clone();
            let before = next.resources.clone();
            let mut notes = Vec::new();
            let mut months_settled = 0_u32;
            let total_days = (*months).saturating_mul(DAYS_PER_MONTH);
            for _ in 0..total_days {
                let info = advance_single_day(
                    &mut next,
                    rules,
                    hooks,
                    &mut notes,
                    &mut resolved_events,
                    &mut settled_ledgers,
                )?;
                if info.settled_month {
                    months_settled += 1;
                }
                if !next.events.pending.is_empty() {
                    next.auto_pause_reason = Some("event".into());
                    break;
                }
            }
            let mut delta = BTreeMap::new();
            for (k, &after) in &next.resources {
                let prev = before.get(k).copied().unwrap_or(Milli::ZERO);
                delta.insert(k.clone(), after - prev);
            }
            next.recent_reports.push(StepSummary {
                start_date,
                end_date: next.date.clone(),
                months: months_settled,
                resource_delta: delta,
                notes,
                interrupted_by_event: !next.events.pending.is_empty(),
            });
            if next.recent_reports.len() > 24 {
                let excess = next.recent_reports.len() - 24;
                next.recent_reports.drain(0..excess);
            }
        }
        Action::AdvanceDays {
            days,
            stop_on_delivery,
        } => {
            if *days == 0 || *days > 36_000 {
                return Err(CoreError::InvalidAction("推进天数须为 1~36000".into()));
            }
            if !next.events.pending.is_empty() {
                return Err(CoreError::EventPending);
            }
            let start_date = next.date.clone();
            let before = next.resources.clone();
            let mut notes = Vec::new();
            let mut months_settled = 0_u32;
            let mut any_delivered = false;

            for _ in 0..*days {
                let info = advance_single_day(
                    &mut next,
                    rules,
                    hooks,
                    &mut notes,
                    &mut resolved_events,
                    &mut settled_ledgers,
                )?;
                if info.settled_month {
                    months_settled += 1;
                }
                if info.ship_delivered {
                    any_delivered = true;
                }
                if !next.events.pending.is_empty() {
                    next.auto_pause_reason = Some("event".into());
                    break;
                }
                if *stop_on_delivery && info.ship_delivered {
                    next.auto_pause_reason = Some("ship_delivered".into());
                    break;
                }
            }

            let resources_changed = next.resources != before;
            // Pure mid-month daily progress ticks require ZERO Lua calls:
            // only invoke Lua `refresh()` if a month settled or cached mods are absent;
            // mid-month deliveries / resource shifts refresh forecast from cached monthly modifiers.
            let need_cached_only = months_settled == 0
                && next.cached_monthly_mods.is_some()
                && (any_delivered || resources_changed || !next.events.pending.is_empty() || next.forecast.is_none());
            need_refresh = months_settled > 0 || next.cached_monthly_mods.is_none();
            if need_cached_only {
                refresh_cached(&mut next, rules);
            }

            // Record StepSummary only when notable milestones occurred so 1-day ticks stay tidy.
            if months_settled > 0 || any_delivered || !next.events.pending.is_empty() || !notes.is_empty() {
                let mut delta = BTreeMap::new();
                for (k, &after) in &next.resources {
                    let prev = before.get(k).copied().unwrap_or(Milli::ZERO);
                    delta.insert(k.clone(), after - prev);
                }
                next.recent_reports.push(StepSummary {
                    start_date,
                    end_date: next.date.clone(),
                    months: months_settled,
                    resource_delta: delta,
                    notes,
                    interrupted_by_event: !next.events.pending.is_empty(),
                });
                if next.recent_reports.len() > 24 {
                    let excess = next.recent_reports.len() - 24;
                    next.recent_reports.drain(0..excess);
                }
            }
        }
        other => {
            apply_atomic(&mut next, rules, hooks, other, &mut resolved_events)?;
        }
    }

    if need_refresh {
        refresh(&mut next, rules, hooks)?;
    }
    Ok(ActionOutcome {
        state: next,
        settled_ledgers,
        resolved_events,
    })
}

/// Enumerate all currently legal actions for both UI affordances and traditional Lua AI scoring.
pub fn enumerate_legal_actions(state: &WorldState, rules: &GameRules) -> Vec<LegalAction> {
    let mut list = Vec::new();

    // If events are pending, only resolving pending events is considered by AI.
    if !state.events.pending.is_empty() {
        for card in &state.events.pending {
            for opt in &card.options {
                list.push(LegalAction {
                    action: Action::ResolveEvent {
                        instance_id: card.instance_id.clone(),
                        option_id: opt.id.clone(),
                    },
                    category: "event".into(),
                    label: format!("事件「{}」选择：{}", card.title, opt.label),
                    meta: json!({
                        "event_id": card.id,
                        "option_id": opt.id,
                    }),
                });
            }
        }
        return list;
    }

    list.push(LegalAction {
        action: Action::Wait,
        category: "wait".into(),
        label: "维持现状并推进下月".into(),
        meta: json!({}),
    });

    // R&D project starts & team re-assignments when teams are available.
    let free_teams = state.free_rd_teams();
    if free_teams > 0 {
        for proj in &rules.rd_projects {
            if state.rd.completed.contains(&proj.id) {
                continue;
            }
            if let Some(active) = state.rd.active.iter().find(|p| p.project_id == proj.id) {
                if active.assigned_teams < proj.max_teams {
                    let next_teams = active.assigned_teams + 1;
                    list.push(LegalAction {
                        action: Action::AssignRdTeams {
                            project_id: proj.id.clone(),
                            teams: next_teams,
                        },
                        category: "rd_boost".into(),
                        label: format!("研发增派：{}（{} 支团队）", proj.name, next_teams),
                        meta: json!({
                            "project_id": proj.id,
                            "domain": proj.domain,
                            "discipline": proj.discipline,
                            "tier": proj.tier,
                            "teams": next_teams,
                            "monthly_budget": proj.monthly_budget,
                        }),
                    });
                }
                continue;
            }
            if proj
                .prerequisites
                .iter()
                .all(|pre| state.rd.completed.contains(pre))
            {
                list.push(LegalAction {
                    action: Action::StartRdProject {
                        project_id: proj.id.clone(),
                        teams: 1,
                    },
                    category: "rd_start".into(),
                    label: format!("立项研发：{}（1 支团队）", proj.name),
                    meta: json!({
                        "project_id": proj.id,
                        "domain": proj.domain,
                        "discipline": proj.discipline,
                        "tier": proj.tier,
                        "work_required": proj.work_required,
                        "monthly_budget": proj.monthly_budget,
                        "unlocks_buildings": proj.unlocks_buildings,
                        "unlocks_ships": proj.unlocks_ships,
                    }),
                });
            }
        }
    }

    // Legal buildings (only propose if build queue is short so AI doesn't over-queue).
    if state.industry.queue.len() < 2 {
        for b in &rules.buildings {
            let prereq_ok = b
                .prerequisites
                .iter()
                .all(|pre| state.rd.completed.contains(pre));
            if !prereq_ok {
                continue;
            }
            if b.planet_limit > 0 {
                let built = state.homeworld.buildings.get(&b.id).copied().unwrap_or(0);
                let queued = state
                    .industry
                    .queue
                    .iter()
                    .filter(|o| o.item_id == b.id)
                    .count() as u32;
                if built + queued >= b.planet_limit {
                    continue;
                }
            }
            let affordable = b.cost.iter().all(|(res, &amt)| {
                state.resources.get(res).copied().unwrap_or(Milli::ZERO) >= Milli::from_f64(amt)
            });
            if affordable {
                list.push(LegalAction {
                    action: Action::Build {
                        item_id: b.id.clone(),
                    },
                    category: "build_building".into(),
                    label: format!("建造：{}", b.name),
                    meta: json!({
                        "item_id": b.id,
                        "cost": b.cost,
                        "job_slots": b.job_slots,
                        "rd_team_slot_bonus": b.rd_team_slot_bonus,
                        "built_count": state.homeworld.buildings.get(&b.id).copied().unwrap_or(0),
                    }),
                });
            }
        }

        for s in &rules.ships {
            let prereq_ok = s
                .prerequisites
                .iter()
                .all(|pre| state.rd.completed.contains(pre));
            let affordable = s.cost.iter().all(|(res, &amt)| {
                state.resources.get(res).copied().unwrap_or(Milli::ZERO) >= Milli::from_f64(amt)
            });
            if prereq_ok && affordable {
                list.push(LegalAction {
                    action: Action::Build {
                        item_id: s.id.clone(),
                    },
                    category: "build_ship".into(),
                    label: format!("建造舰船：{}", s.name),
                    meta: json!({
                        "item_id": s.id,
                        "role": s.role,
                        "cost": s.cost,
                        "fleet_count": state.industry.fleets.len(),
                    }),
                });
            }
        }
    }

    // Prioritize unfilled jobs.
    if let Some(ref fc) = state.forecast {
        for (job_id, report) in &fc.jobs {
            if state.homeworld.priority_job.as_deref() != Some(job_id.as_str())
                && report.slots > report.staffed
            {
                list.push(LegalAction {
                    action: Action::PrioritizeJob {
                        job_id: job_id.clone(),
                    },
                    category: "prioritize_job".into(),
                    label: format!("优先配员：{}", report.name),
                    meta: json!({
                        "job_id": job_id,
                        "slots": report.slots,
                        "staffed": report.staffed,
                    }),
                });
            }
        }
    }

    // Market trades in practical batch sizes (25 / 50).
    for (res_id, quote) in &state.market {
        let trade_stock = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
        let res_stock = state.resources.get(res_id).copied().unwrap_or(Milli::ZERO);
        let res_cap = state
            .capacity
            .get(res_id)
            .copied()
            .unwrap_or(Milli::from_int(15_000));
        let trade_cap = state
            .capacity
            .get("trade")
            .copied()
            .unwrap_or(Milli::from_int(50_000));
        let res_name = rules
            .resource(res_id)
            .map(|r| r.name.as_str())
            .unwrap_or(res_id);

        let buy_amt = 25_i64;
        let buy_cost = Milli(quote.buy.raw() * buy_amt);
        if trade_stock >= buy_cost && res_stock + Milli::from_int(buy_amt) <= res_cap {
            list.push(LegalAction {
                action: Action::Trade {
                    side: "buy".into(),
                    resource: res_id.clone(),
                    amount: buy_amt,
                },
                category: "trade_buy".into(),
                label: format!("市场买入 {} {}", buy_amt, res_name),
                meta: json!({
                    "resource": res_id,
                    "amount": buy_amt,
                    "unit_price": quote.buy,
                }),
            });
        }

        let sell_amt = 50_i64;
        let sell_gain = Milli(quote.sell.raw() * sell_amt);
        if res_stock >= Milli::from_int(sell_amt) && trade_stock + sell_gain <= trade_cap {
            list.push(LegalAction {
                action: Action::Trade {
                    side: "sell".into(),
                    resource: res_id.clone(),
                    amount: sell_amt,
                },
                category: "trade_sell".into(),
                label: format!("市场卖出 {} {}", sell_amt, res_name),
                meta: json!({
                    "resource": res_id,
                    "amount": sell_amt,
                    "unit_price": quote.sell,
                }),
            });
        }
    }

    // Homeworld welfare governance option.
    if !state
        .homeworld
        .society_program
        .as_ref()
        .is_some_and(|p| p.status == "active")
    {
        list.push(LegalAction {
            action: Action::GovernHomeworld { months: 6 },
            category: "govern".into(),
            label: "启动 6 个月总部福利治理".into(),
            meta: json!({ "months": 6 }),
        });
    }

    // Toggle survey team on if targets remain.
    let total_asteroids: usize = rules.systems.iter().map(|s| s.asteroids as usize).sum();
    if !state.survey.enabled && state.survey.targets.len() < total_asteroids {
        list.push(LegalAction {
            action: Action::SetSurvey { enabled: true },
            category: "survey".into(),
            label: "启动深空小行星调查队".into(),
            meta: json!({ "remaining": total_asteroids - state.survey.targets.len() }),
        });
    }

    // Ship-company legal actions: accept contracts solvable by current blueprints, start shipyard builds, file patents.
    let bp_reports: Vec<_> = state
        .ship_company
        .blueprints
        .iter()
        .map(|bp| {
            let rep = evaluate_blueprint(
                rules,
                bp,
                Some(&state.rd.completed),
                Some(&state.ship_company.market_prices),
            );
            (bp, rep)
        })
        .collect();

    if state.ship_company.contracts_active.len() < 2 {
        for ctr in &state.ship_company.contracts_available {
            let compatible = bp_reports
                .iter()
                .any(|(_, rep)| check_contract_acceptance(rep, &ctr.requirements).passed);
            if compatible {
                list.push(LegalAction {
                    action: Action::AcceptContract {
                        contract_id: ctr.id.clone(),
                    },
                    category: "accept_contract".into(),
                    label: format!("承接造船订单：{}（报酬 {:.0}）", ctr.title, ctr.reward_trade),
                    meta: json!({
                        "contract_id": ctr.id,
                        "role": ctr.role,
                        "reward_trade": ctr.reward_trade,
                        "deadline": ctr.months_remaining,
                    }),
                });
            }
        }
    }

    if state.ship_company.shipyard_builds.len() < 2 {
        for ctr in &state.ship_company.contracts_active {
            if state
                .ship_company
                .shipyard_builds
                .iter()
                .any(|b| b.contract_id.as_deref() == Some(ctr.id.as_str()))
            {
                continue;
            }
            if let Some((bp, rep)) = bp_reports
                .iter()
                .filter(|(_, rep)| check_contract_acceptance(rep, &ctr.requirements).passed)
                .min_by(|(_, a), (_, b)| {
                    a.estimated_material_cost
                        .partial_cmp(&b.estimated_material_cost)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            {
                let trade_have = state
                    .resources
                    .get("trade")
                    .map(|m| m.to_f64())
                    .unwrap_or(0.0);
                if trade_have >= rep.estimated_material_cost * 0.6 {
                    list.push(LegalAction {
                        action: Action::StartShipyardBuild {
                            blueprint_id: bp.id.clone(),
                            contract_id: Some(ctr.id.clone()),
                            auto_procure: true,
                        },
                        category: "start_shipyard_build".into(),
                        label: format!("船坞排产：{} → {}", bp.name, ctr.title),
                        meta: json!({
                            "blueprint_id": bp.id,
                            "contract_id": ctr.id,
                            "reward_trade": ctr.reward_trade,
                            "estimated_cost": rep.estimated_material_cost,
                        }),
                    });
                }
            }
        }
    }

    let trade_have = state
        .resources
        .get("trade")
        .map(|m| m.to_f64())
        .unwrap_or(0.0);
    if trade_have >= 120.0 {
        for proc in &rules.manufacturing.processes {
            let unlocked = proc
                .prerequisite_rd
                .as_ref()
                .is_none_or(|pre| state.rd.completed.contains(pre));
            let already_patented = state
                .ship_company
                .patents
                .iter()
                .any(|p| p.process_id == proc.id);
            if proc.patentable && unlocked && !already_patented {
                list.push(LegalAction {
                    action: Action::RegisterPatent {
                        process_id: proc.id.clone(),
                    },
                    category: "register_patent".into(),
                    label: format!("登记工艺专利：{}", proc.name),
                    meta: json!({
                        "process_id": proc.id,
                        "royalty_per_month": proc.royalty_per_month,
                    }),
                });
            }
        }
    }

    list
}

/// Evaluate traditional Lua AI without mutating state.
pub fn preview_ai(
    state: &WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    profile_override: Option<&str>,
) -> Result<AiDecision, CoreError> {
    let profile = profile_override.unwrap_or(&state.ai_profile);
    if !AI_PROFILES.contains(&profile) {
        return Err(CoreError::InvalidAction(format!("无效的 AI 策略档案: {profile}")));
    }
    let candidates = enumerate_legal_actions(state, rules);
    hooks.choose_ai_action(state, &candidates, profile)
}
