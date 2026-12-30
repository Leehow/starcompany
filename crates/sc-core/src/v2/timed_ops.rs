//! Unified Slow-Paced Zero-Instant Timed Operations, Interstellar Dispatches & Fair Cancellation Engine.
//!
//! Hard Invariants:
//! - 100% pure-integer deterministic arithmetic (`i64` / `i128` / `Milli` / `bp`), ZERO floats.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap` / `HashSet`).
//! - Strict `DailyLuaCalls == 0`: every Lua fee/policy evaluation executes at command submission time;
//!   `step_timed_ops_day` performs ONLY pure-Rust countdowns and atomic commits.
//! - 100% SFC Money Conservation (`work_orders::hold` / `settle`) & `OriginCohort` Person Conservation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::boarding_combat::REVERSE_ENGINEERED_MARKER;
use crate::v2::patent_ecosystem::{
    ensure_patent_ecosystem_initialized, frontier_work_required_with_data,
    recompute_galactic_frontier_and_public_pool, sync_corp_frontier_unlocks, TechFrontier,
};
use crate::v2::ship_blocks::{BlockChassisTier, FitOutKind};
use crate::v2::spacetime::{comm_link_between, ship_path_transit, MassTransitClass};
use crate::v2::types::{
    AccountId, ColonizationStage, DetRng, HullClass, LocationId, MaterialFamily, OwnerId,
    PhysicsDomain, PlanetGovernance, PlanetId, PolityId, Seat, ShipId, SystemId, WorldV2,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingColonyRecord {
    pub planet_id: PlanetId,
    pub polity_id: PolityId,
    pub origin_planet_id: PlanetId,
    pub work_order_id: String,
    pub init_months: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSystemClaim {
    pub job_id: String,
    pub polity_id: PolityId,
    pub system_id: SystemId,
    pub system_name: String,
    pub transit_days: u32,
    pub build_days: u32,
    pub total_days: u32,
    pub days_left: u32,
    pub cost_escrowed: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingNavalOverhaul {
    pub job_id: String,
    pub corp_id: String,
    pub owner_polity_id: PolityId,
    pub ship_id: ShipId,
    pub ship_name: String,
    pub transit_days: u32,
    pub dock_days: u32,
    pub total_days: u32,
    pub days_left: u32,
    pub fee_escrowed: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingShipInteriorRefit {
    pub job_id: String,
    pub corp_id: String,
    pub ship_id: ShipId,
    pub ship_name: String,
    pub cell_fitouts: BTreeMap<u8, FitOutKind>,
    pub transit_days: u32,
    pub refit_days: u32,
    pub total_days: u32,
    pub days_left: u32,
    pub fee_escrowed: Milli,
}

/// Pure-Rust pre-evaluated dispatch payloads (`DailyLuaCalls == 0` on arrival!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImperialDispatchPayload {
    AuditPlanet {
        planet_id: PlanetId,
        budget: Milli,
        newly_proven_milli: i64,
        fief_grievance_bp: i32,
        pact_target_id: Option<String>,
        pact_chance_bp: u16,
    },
    InfiltrateShipIntel {
        target_ship_id: ShipId,
        target_name: String,
        deep_core_probe: bool,
        max_reveal_cells: u32,
        cooldown_days: u64,
        cd_family_key: String,
    },
    ReverseEngineerCapturedShip {
        ship_id: ShipId,
        ship_name: String,
        foreign_src: String,
        beneficiary_corp_id: String,
        primary_frontier: TechFrontier,
        secondary_frontier: TechFrontier,
        base_work_milli: i64,
        secondary_work_milli: i64,
        higher_gen_mult_bp: i64,
        precision_gain_bp: u32,
        precision_cap_bp: u32,
        project_work_milli: i64,
    },
    PurgeRiftCorruption {
        planet_id: PlanetId,
        planet_name: String,
        cleared_bp: u32,
        stab_gain_bp: i32,
        cooldown_days: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImperialDispatchOrder {
    pub dispatch_id: String,
    pub polity_id: PolityId,
    pub corp_id: Option<String>,
    pub label_zh: String,
    pub target_system_id: SystemId,
    pub transit_days: u32,
    pub work_days: u32,
    pub total_days: u32,
    pub days_left: u32,
    pub escrowed_milli: Milli,
    pub payload: ImperialDispatchPayload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TimedOpsBook {
    #[serde(default)]
    pub system_claims: Vec<PendingSystemClaim>,
    #[serde(default)]
    pub naval_overhauls: Vec<PendingNavalOverhaul>,
    #[serde(default)]
    pub ship_refits: Vec<PendingShipInteriorRefit>,
    #[serde(default)]
    pub dispatches: Vec<ImperialDispatchOrder>,
    #[serde(default)]
    pub colony_records: BTreeMap<PlanetId, PendingColonyRecord>,
}

fn ops_cfg_u32(world: &WorldV2, path: &str, fb: u32) -> u32 {
    world
        .try_luts()
        .and_then(|l| l.rule_at("/timed_ops_daily"))
        .and_then(|r| {
            let leaf = path.rsplit('/').next().unwrap_or(path);
            r.get(leaf)
        })
        .and_then(Value::as_u64)
        .or_else(|| {
            world
                .data()
                .section(&format!("/world/timed_operations/{path}"))
                .and_then(Value::as_u64)
        })
        .unwrap_or(u64::from(fb)) as u32
}

// ============================= 1. Timed Frontier System Claim =============================

pub fn queue_system_claim(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    if world
        .governance
        .timed_ops
        .system_claims
        .iter()
        .any(|c| c.polity_id == polity_id && c.system_id == system_id)
    {
        return Err(CoreError::InvalidAction(
            "该星系已有前哨宣称工程队正在施工".into(),
        ));
    }
    let (sys_name, neighbors, is_surveyed) = {
        let sys = world
            .galaxy
            .systems
            .get(system_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系: {system_id}")))?;
        if sys.owner_polity.is_some() {
            return Err(CoreError::InvalidAction(format!(
                "{} 已有主权归属，无法宣称",
                sys.name
            )));
        }
        (
            sys.name.clone(),
            sys.neighbors.clone(),
            sys.surveyed_by.contains(polity_id),
        )
    };
    let fleet_present = world.polities[polity_id]
        .fleets
        .values()
        .any(|f| f.system_id == system_id && !f.ship_ids.is_empty());
    if !is_surveyed && !fleet_present {
        return Err(CoreError::InvalidAction(format!(
            "请先派遣深空勘探队或舰队探明 {sys_name} 后再宣称主权"
        )));
    }
    let adjacent_owned = neighbors.iter().any(|nbr| {
        world.galaxy.systems.get(nbr).is_some_and(|ns| {
            ns.owner_polity.as_deref() == Some(polity_id) && ns.occupied_by.is_none()
        })
    });
    if !adjacent_owned && !fleet_present {
        return Err(CoreError::InvalidAction(format!(
            "宣称 {sys_name} 失败：必须与本国领土相邻或派遣友方舰队进驻"
        )));
    }

    let exp_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_frontier_expansion_cost",
        &json!({ "has_astral_beacon": false }),
    )?;
    let cost = Milli(
        exp_lua
            .get("claim_fee_milli")
            .and_then(Value::as_i64)
            .unwrap_or(150_000)
            .max(0),
    );
    let cap_sys = world.polities[polity_id].capital_system_id.clone();
    let transit_days = ship_path_transit(
        world,
        polity_id,
        &cap_sys,
        system_id,
        0,
        MassTransitClass::ColonyArk,
        false,
    )
    .map(|p| p.total_days)
    .unwrap_or(12);
    let build_days = ops_cfg_u32(world, "frontier_expansion/outpost_build_days", 30).max(5);
    let total_days = transit_days.saturating_add(build_days).max(1);

    let job_id = world.ids.alloc("clm");
    super::work_orders::hold(
        world,
        &job_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        cost,
        u64::from(total_days),
        format!("前哨星堡工程船出发与宣称建设 ({sys_name})"),
    )?;

    world
        .governance
        .timed_ops
        .system_claims
        .push(PendingSystemClaim {
            job_id: job_id.clone(),
            polity_id: polity_id.to_string(),
            system_id: system_id.to_string(),
            system_name: sys_name.clone(),
            transit_days,
            build_days,
            total_days,
            days_left: total_days,
            cost_escrowed: cost,
        });
    Ok(format!(
        "🚧 已派出前哨星堡工程队前往「{sys_name}」（工期 {total_days} 日 = 航渡 {transit_days} 日 + 建站 {build_days} 日 · 托管 {} Cr，可随时取消）",
        cost.raw() / 1_000
    ))
}

pub fn cancel_system_claim(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .timed_ops
        .system_claims
        .iter()
        .position(|c| c.polity_id == polity_id && c.system_id == system_id)
        .ok_or_else(|| CoreError::InvalidAction("未找到对应星系前哨宣称工单".into()))?;
    let job = world.governance.timed_ops.system_claims.remove(idx);
    let refund =
        super::work_orders::settle(&mut world.ledger, &job.job_id, u64::from(job.days_left))?;
    Ok(format!(
        "已取消「{}」主权宣称工程，退回剩余资金 {} Cr",
        job.system_name,
        refund.raw() / 1_000
    ))
}

// ============================= 2. Timed Naval Overhaul & Interior Refit =============================

pub fn queue_naval_overhaul(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
) -> Result<String, CoreError> {
    if world
        .governance
        .timed_ops
        .naval_overhauls
        .iter()
        .any(|j| j.ship_id == ship_id)
    {
        return Err(CoreError::InvalidAction("该战舰已在干船坞大修队列中".into()));
    }
    let (host_pid, hq_sys) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (corp.host_polity_id.clone(), corp.hq_system_id.clone())
    };
    let (ship_name, owner_pid, cmd_size, ship_sys) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到战损舰船: {ship_id}")))?;
        let opid = match &sh.owner {
            OwnerId::Polity(pid) => pid.clone(),
            _ => host_pid.clone(),
        };
        let sys = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.clone(),
            _ => {
                return Err(CoreError::InvalidAction(
                    "军舰正在航行途中，须停泊友方星港方可排入大修".into(),
                ))
            }
        };
        (
            sh.name.clone(),
            opid,
            sh.specs.hull_class.command_size_with_data(world.data()) as u32,
            sys,
        )
    };
    let transit_days = if hq_sys != ship_sys {
        ship_path_transit(
            world,
            &host_pid,
            &hq_sys,
            &ship_sys,
            0,
            MassTransitClass::Freighter,
            false,
        )
        .map(|p| p.total_days)
        .unwrap_or(6)
    } else {
        0
    };
    let base_d = ops_cfg_u32(world, "naval_overhaul/base_dock_days", 10);
    let per_cmd = ops_cfg_u32(world, "naval_overhaul/days_per_command_size", 4);
    let dock_days = (base_d + cmd_size.saturating_mul(per_cmd)).clamp(6, 90);
    let total_days = transit_days.saturating_add(dock_days).max(1);
    let fee_est = Milli::from_int(i64::from(cmd_size.max(1)) * 65);
    let job_id = world.ids.alloc("ovh");
    super::work_orders::hold(
        world,
        &job_id,
        AccountId::Polity(owner_pid.clone()),
        AccountId::Corp(corp_id.to_string()),
        fee_est,
        u64::from(total_days),
        format!("军舰入坞大修预付托管 ({ship_name})"),
    )?;
    world
        .governance
        .timed_ops
        .naval_overhauls
        .push(PendingNavalOverhaul {
            job_id: job_id.clone(),
            corp_id: corp_id.to_string(),
            owner_polity_id: owner_pid,
            ship_id: ship_id.to_string(),
            ship_name: ship_name.clone(),
            transit_days,
            dock_days,
            total_days,
            days_left: total_days,
            fee_escrowed: fee_est,
        });
    Ok(format!(
        "🔧 「{ship_name}」已排入干船坞大修工单（{job_id} · 工期 {total_days} 日，含备件航运 {transit_days} 日 · 托管 {} Cr，可随时取消）",
        fee_est.raw() / 1_000
    ))
}

pub fn cancel_naval_overhaul(world: &mut WorldV2, job_id: &str) -> Result<String, CoreError> {
    let idx = world
        .governance
        .timed_ops
        .naval_overhauls
        .iter()
        .position(|j| j.job_id == job_id)
        .ok_or_else(|| CoreError::InvalidAction("未找到对应军舰大修工单".into()))?;
    let job = world.governance.timed_ops.naval_overhauls.remove(idx);
    let refund =
        super::work_orders::settle(&mut world.ledger, &job.job_id, u64::from(job.days_left))?;
    Ok(format!(
        "已取消「{}」入坞大修工单，退回未施工款项 {} Cr",
        job.ship_name,
        refund.raw() / 1_000
    ))
}

pub fn queue_ship_interior_refit(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
    cell_fitouts: &BTreeMap<u8, FitOutKind>,
) -> Result<String, CoreError> {
    if world
        .governance
        .timed_ops
        .ship_refits
        .iter()
        .any(|j| j.ship_id == ship_id)
    {
        return Err(CoreError::InvalidAction(
            "该舰已有在途内饰重装工单，请等待完成或先取消".into(),
        ));
    }
    let seat = Seat::Corp {
        corp_id: corp_id.to_string(),
    };
    let pv = crate::v2::ship_blocks::preview_ship_interior_refit(
        world,
        &seat,
        ship_id,
        Some(cell_fitouts),
        None,
    );
    if !pv.ok {
        return Err(CoreError::InvalidAction(
            pv.error_zh
                .unwrap_or_else(|| "内饰重装方案物理校验未通过".into()),
        ));
    }
    let (host_pid, hq_sys) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (corp.host_polity_id.clone(), corp.hq_system_id.clone())
    };
    let (ship_name, ship_sys, payer) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        let sys = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.clone(),
            _ => {
                return Err(CoreError::InvalidAction(
                    "舰船航行途中，须停泊星港方可排入内饰改装".into(),
                ))
            }
        };
        let payer = match &sh.owner {
            OwnerId::Polity(pid) => AccountId::Polity(pid.clone()),
            OwnerId::Corp(cid) => AccountId::Corp(cid.clone()),
            OwnerId::NobleHouse(hid) => AccountId::NobleHouse(hid.clone()),
            _ => AccountId::Corp(corp_id.to_string()),
        };
        (sh.name.clone(), sys, payer)
    };
    let transit_days = if hq_sys != ship_sys {
        ship_path_transit(
            world,
            &host_pid,
            &hq_sys,
            &ship_sys,
            0,
            MassTransitClass::Freighter,
            false,
        )
        .map(|p| p.total_days)
        .unwrap_or(5)
    } else {
        0
    };
    let base_d = ops_cfg_u32(world, "ship_interior_refit/base_refit_days", 8);
    let per_blk = ops_cfg_u32(world, "ship_interior_refit/days_per_changed_block", 5);
    let refit_days = (base_d + (cell_fitouts.len() as u32).saturating_mul(per_blk)).clamp(5, 75);
    let total_days = transit_days.saturating_add(refit_days).max(1);
    let fee = Milli::from_int(pv.total_payer_price_cr.max(40));

    let job_id = world.ids.alloc("rft");
    let payee = if matches!(&payer, AccountId::Corp(c) if c == corp_id) {
        AccountId::Households(host_pid.clone())
    } else {
        AccountId::Corp(corp_id.to_string())
    };
    super::work_orders::hold(
        world,
        &job_id,
        payer,
        payee,
        fee,
        u64::from(total_days),
        format!("在港舰舱内饰重装工单 ({ship_name})"),
    )?;
    world
        .governance
        .timed_ops
        .ship_refits
        .push(PendingShipInteriorRefit {
            job_id: job_id.clone(),
            corp_id: corp_id.to_string(),
            ship_id: ship_id.to_string(),
            ship_name: ship_name.clone(),
            cell_fitouts: cell_fitouts.clone(),
            transit_days,
            refit_days,
            total_days,
            days_left: total_days,
            fee_escrowed: fee,
        });
    Ok(format!(
        "🛠 「{ship_name}」已排入舱室重装工单（{job_id} · 工期 {total_days} 日，含舱段航运 {transit_days} 日 · 托管 {} Cr，可随时取消）",
        fee.raw() / 1_000
    ))
}

pub fn cancel_ship_refit(world: &mut WorldV2, job_id: &str) -> Result<String, CoreError> {
    let idx = world
        .governance
        .timed_ops
        .ship_refits
        .iter()
        .position(|j| j.job_id == job_id)
        .ok_or_else(|| CoreError::InvalidAction("未找到对应舰船内饰重装工单".into()))?;
    let job = world.governance.timed_ops.ship_refits.remove(idx);
    let refund =
        super::work_orders::settle(&mut world.ledger, &job.job_id, u64::from(job.days_left))?;
    Ok(format!(
        "已取消「{}」内饰重装工单，退回未施工款项 {} Cr",
        job.ship_name,
        refund.raw() / 1_000
    ))
}

// ============================= 3. Pre-Evaluated Timed Imperial Dispatches (`DailyLuaCalls == 0`) =============================

fn compute_dispatch_transit(
    world: &WorldV2,
    polity_id: &str,
    target_system_id: &str,
    uses_ship_transit: bool,
) -> u32 {
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.clone())
        .unwrap_or_default();
    if cap_sys.is_empty() || target_system_id.is_empty() || cap_sys == target_system_id {
        return 0;
    }
    if uses_ship_transit {
        ship_path_transit(
            world,
            polity_id,
            &cap_sys,
            target_system_id,
            0,
            MassTransitClass::Courier,
            false,
        )
        .map(|p| p.total_days)
        .unwrap_or(6)
    } else {
        comm_link_between(world, polity_id, &cap_sys, target_system_id).days
    }
}

pub fn queue_audit_planet(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    budget: Milli,
) -> Result<String, CoreError> {
    if budget.raw() <= 0 {
        return Err(CoreError::InvalidAction("审计经费必须大于 0".into()));
    }
    let (pl_name, sys_id) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能审计本国星球".into()));
        }
        (pl.name.clone(), pl.system_id.clone())
    };
    let gov_opt = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { gov_id, .. }) => Some(gov_id.clone()),
        Some(PlanetGovernance::FeudalFief { .. }) => None,
        _ => {
            return Err(CoreError::InvalidAction(
                "仅可对流官总督或封藩治下的星球派遣钦差审计".into(),
            ))
        }
    };
    let unproven = if let Some(id) = &gov_opt {
        let gov = world
            .governance
            .governors
            .get(id)
            .ok_or_else(|| CoreError::InvalidAction(format!("总督档案缺失: {id}")))?;
        (gov.cumulative_skim - gov.proven_illicit).max(Milli::ZERO)
    } else {
        Milli::ZERO
    };
    let audit_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "governance/court_and_policy.lua",
        "evaluate_court_action",
        &json!({
            "action": "audit",
            "budget_milli": budget.raw(),
            "unproven_milli": unproven.raw()
        }),
    )?;
    let newly_proven_milli = audit_lua["newly_proven_milli"].as_i64().unwrap_or(0).max(0);
    let fief_grievance_bp = audit_lua["fief_audit_grievance_bp"].as_i64().unwrap_or(650) as i32;
    let pact_odds =
        crate::v2::rebellion_regime::eval_audit_pact_detection_odds(world, polity_id, planet_id, budget);
    let transit_days = compute_dispatch_transit(world, polity_id, &sys_id, true);
    let work_days = ops_cfg_u32(world, "imperial_dispatches/audit_on_site_days", 12).max(4);
    let total_days = transit_days.saturating_add(work_days).max(1);
    let dispatch_id = world.ids.alloc("dsp");

    super::work_orders::hold(
        world,
        &dispatch_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        budget,
        u64::from(total_days),
        format!("钦差星际审计托管 ({pl_name})"),
    )?;

    world
        .governance
        .timed_ops
        .dispatches
        .push(ImperialDispatchOrder {
            dispatch_id: dispatch_id.clone(),
            polity_id: polity_id.to_string(),
            corp_id: None,
            label_zh: format!("钦差查账 · {pl_name}"),
            target_system_id: sys_id,
            transit_days,
            work_days,
            total_days,
            days_left: total_days,
            escrowed_milli: budget,
            payload: ImperialDispatchPayload::AuditPlanet {
                planet_id: planet_id.to_string(),
                budget,
                newly_proven_milli,
                fief_grievance_bp,
                pact_target_id: pact_odds.as_ref().map(|(id, _)| id.clone()),
                pact_chance_bp: pact_odds.map(|(_, c)| c).unwrap_or(0),
            },
        });
    Ok(format!(
        "📨 已派遣钦差审计组前往「{pl_name}」（{dispatch_id} · 耗时 {total_days} 日 = 航渡 {transit_days} 日 + 核账 {work_days} 日 · 托管 {} Cr，可随时召回）",
        budget.raw() / 1_000
    ))
}

pub fn queue_infiltrate_ship_intel(
    world: &mut WorldV2,
    polity_id: &str,
    target_ship_id: &str,
    deep_core_probe: bool,
) -> Result<String, CoreError> {
    let (target_name, bp_id, owner_polity_opt, ship_sys) = {
        let sh = world
            .assets
            .ships
            .get(target_ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标舰船: {target_ship_id}")))?;
        let op = match &sh.owner {
            OwnerId::Polity(p) => Some(p.clone()),
            _ => None,
        };
        let sys = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.clone(),
            LocationId::InTransit { to, .. } => to.clone(),
            LocationId::TradeGate => world
                .polities
                .get(polity_id)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_default(),
        };
        (sh.name.clone(), sh.blueprint_id.clone(), op, sys)
    };
    if owner_polity_opt.as_deref() == Some(polity_id) {
        return Err(CoreError::InvalidAction("无需对本国自有舰船开展间谍渗透".into()));
    }
    let cd_family_key = format!(
        "{}:{}",
        owner_polity_opt.as_deref().unwrap_or("unknown"),
        bp_id
    );
    let cd_key = (polity_id.to_string(), cd_family_key.clone());
    let cd_until = world
        .governance
        .ship_intel
        .espionage_cooldown_until_day
        .get(&cd_key)
        .copied()
        .unwrap_or(0);
    if world.clock.day < cd_until {
        return Err(CoreError::InvalidAction(format!(
            "对该型舰蓝图家族的间谍网尚在潜伏冷却中（还剩 {} 日）",
            cd_until - world.clock.day
        )));
    }
    let esp_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_espionage_probe",
        &json!({ "deep_core_focus": deep_core_probe }),
    )?;
    let fee = Milli(
        esp_out
            .get("fee_milli")
            .and_then(Value::as_i64)
            .unwrap_or(if deep_core_probe { 520_000 } else { 280_000 })
            .max(0),
    );
    let max_reveal_cells = esp_out
        .get("max_reveal_cells")
        .and_then(Value::as_u64)
        .unwrap_or(if deep_core_probe { 4 } else { 3 })
        .max(1) as u32;
    let cooldown_days = esp_out
        .get("cooldown_days")
        .and_then(Value::as_u64)
        .unwrap_or(180);

    let transit_days = compute_dispatch_transit(world, polity_id, &ship_sys, false);
    let work_days = ops_cfg_u32(world, "imperial_dispatches/infiltrate_intel_on_site_days", 18).max(5);
    let total_days = transit_days.saturating_add(work_days).max(1);
    let dispatch_id = world.ids.alloc("dsp");

    super::work_orders::hold(
        world,
        &dispatch_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        fee,
        u64::from(total_days),
        format!("舰船内构间谍渗透经费 ({target_name})"),
    )?;
    world
        .governance
        .timed_ops
        .dispatches
        .push(ImperialDispatchOrder {
            dispatch_id: dispatch_id.clone(),
            polity_id: polity_id.to_string(),
            corp_id: None,
            label_zh: format!("谍报测绘 · {target_name}"),
            target_system_id: ship_sys,
            transit_days,
            work_days,
            total_days,
            days_left: total_days,
            escrowed_milli: fee,
            payload: ImperialDispatchPayload::InfiltrateShipIntel {
                target_ship_id: target_ship_id.to_string(),
                target_name: target_name.clone(),
                deep_core_probe,
                max_reveal_cells,
                cooldown_days,
                cd_family_key,
            },
        });
    Ok(format!(
        "🕵 已派出密探渗透测绘「{target_name}」（{dispatch_id} · 耗时 {total_days} 日 · 托管 {} Cr，可随时撤回）",
        fee.raw() / 1_000
    ))
}

pub fn queue_reverse_engineer_captured_ship(
    world: &mut WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Result<String, CoreError> {
    if world.governance.timed_ops.dispatches.iter().any(|d| {
        matches!(
            &d.payload,
            ImperialDispatchPayload::ReverseEngineerCapturedShip { ship_id: s, .. } if s == ship_id
        )
    }) {
        return Err(CoreError::InvalidAction("该战利舰已在逆向工程拆解测绘队列中".into()));
    }
    ensure_patent_ecosystem_initialized(world);
    let (ship_name, ship_owner, hull_class, ship_sys) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        let sys = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.clone(),
            _ => String::new(),
        };
        (sh.name.clone(), sh.owner.clone(), sh.specs.hull_class, sys)
    };
    let (host_polity_id, beneficiary_corp_id, corp_opt) = match seat {
        Seat::Lord { polity_id } => {
            if ship_owner != OwnerId::Polity(polity_id.clone()) {
                return Err(CoreError::InvalidAction(
                    "仅可对本国海军已俘获接管的战利舰执行逆向工程测绘".into(),
                ));
            }
            let cid = world
                .corps
                .values()
                .find(|c| c.host_polity_id == *polity_id)
                .map(|c| c.id.clone())
                .unwrap_or_else(|| world.player_corp_id.clone());
            (polity_id.clone(), cid, None)
        }
        Seat::Corp { corp_id } => {
            let corp_host = world
                .corps
                .get(corp_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
                .host_polity_id
                .clone();
            if ship_owner != OwnerId::Corp(corp_id.clone())
                && ship_owner != OwnerId::Polity(corp_host.clone())
            {
                return Err(CoreError::InvalidAction(
                    "无权对该舰执行逆向测绘".into(),
                ));
            }
            (corp_host, corp_id.clone(), Some(corp_id.clone()))
        }
        Seat::System => return Err(CoreError::InvalidAction("系统席位不执行逆向工程".into())),
    };
    if crate::v2::boarding_combat::is_already_reverse_engineered(world, ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "战利舰「{ship_name}」已完成过逆向测绘"
        )));
    }
    let Some(foreign_src) =
        crate::v2::boarding_combat::extract_captured_foreign_source(world, ship_id, &host_polity_id)
    else {
        return Err(CoreError::InvalidAction(format!(
            "「{ship_name}」并非跳帮俘获的外国战利舰，无可逆向解析的异国独门技术"
        )));
    };
    if !crate::v2::boarding_combat::is_ship_docked_at_friendly_starport(
        world,
        ship_id,
        &host_polity_id,
        Some(beneficiary_corp_id.as_str()),
    ) {
        return Err(CoreError::InvalidAction(format!(
            "战利舰「{ship_name}」必须先拖回本国安全星港方可开展逆向测绘"
        )));
    }
    let (chassis, primary_frontier, secondary_frontier) =
        crate::v2::boarding_combat::inspect_captured_ship_reverse_plan(world, ship_id)
            .ok_or_else(|| CoreError::InvalidAction("无法读取战利舰内部积木结构".into()))?;
    let chassis_str = match chassis {
        BlockChassisTier::Small => "small",
        BlockChassisTier::Medium => "medium",
        BlockChassisTier::Capital => "capital",
        BlockChassisTier::Titan => "titan",
    };
    let hull_scale_str = match hull_class {
        HullClass::Battleship => "battleship",
        HullClass::Cruiser | HullClass::Destroyer => "cruiser_destroyer",
        _ => "small",
    };
    let re_policy = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/boarding_and_ground.lua",
        "evaluate_reverse_engineering",
        &json!({ "chassis_tier": chassis_str, "hull_scale": hull_scale_str }),
    )?;
    let base_work_milli = re_policy
        .get("primary_work_milli")
        .and_then(Value::as_i64)
        .unwrap_or(110_000);
    let secondary_work_milli = re_policy
        .get("secondary_work_milli")
        .and_then(Value::as_i64)
        .unwrap_or((base_work_milli * 65) / 100);
    let higher_gen_mult_bp = re_policy
        .get("higher_gen_mult_bp")
        .and_then(Value::as_i64)
        .unwrap_or(12_500);
    let precision_gain_bp = re_policy
        .get("precision_gain_bp")
        .and_then(Value::as_u64)
        .unwrap_or(450) as u32;
    let precision_cap_bp = re_policy
        .get("precision_cap_bp")
        .and_then(Value::as_u64)
        .unwrap_or(9_800) as u32;
    let project_work_milli = re_policy
        .get("project_work_milli")
        .and_then(Value::as_i64)
        .unwrap_or(12_000);

    let work_days = match chassis {
        BlockChassisTier::Small => 14,
        BlockChassisTier::Medium => 20,
        BlockChassisTier::Capital => 28,
        BlockChassisTier::Titan => 36,
    };
    let transit_days = compute_dispatch_transit(world, &host_polity_id, &ship_sys, true);
    let total_days = transit_days.saturating_add(work_days).max(1);
    let dispatch_id = world.ids.alloc("dsp");

    world
        .governance
        .timed_ops
        .dispatches
        .push(ImperialDispatchOrder {
            dispatch_id: dispatch_id.clone(),
            polity_id: host_polity_id,
            corp_id: corp_opt,
            label_zh: format!("逆向测绘 · {ship_name}"),
            target_system_id: ship_sys,
            transit_days,
            work_days,
            total_days,
            days_left: total_days,
            escrowed_milli: Milli::ZERO,
            payload: ImperialDispatchPayload::ReverseEngineerCapturedShip {
                ship_id: ship_id.to_string(),
                ship_name: ship_name.clone(),
                foreign_src,
                beneficiary_corp_id,
                primary_frontier,
                secondary_frontier,
                base_work_milli,
                secondary_work_milli,
                higher_gen_mult_bp,
                precision_gain_bp,
                precision_cap_bp,
                project_work_milli,
            },
        });
    Ok(format!(
        "🔬 工程院已进驻战利舰「{ship_name}」启动非破坏性逆向测绘（{dispatch_id} · 工期 {total_days} 日，可随时撤回）"
    ))
}

pub fn queue_purge_rift_corruption(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<String, CoreError> {
    if world.governance.timed_ops.dispatches.iter().any(|d| {
        d.polity_id == polity_id
            && matches!(
                &d.payload,
                ImperialDispatchPayload::PurgeRiftCorruption { planet_id: p, .. } if p == planet_id
            )
    }) {
        return Err(CoreError::InvalidAction("该星球已在裂隙净化清扫队列中".into()));
    }
    let (pl_name, sys_id) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction(
                "只能净化本国管辖星球的裂隙熵蚀腐化".into(),
            ));
        }
        (pl.name.clone(), pl.system_id.clone())
    };
    let cur = world
        .governance
        .wild_factions
        .planetary_corruption_bp
        .get(planet_id)
        .copied()
        .unwrap_or(0);
    if cur == 0 {
        return Err(CoreError::InvalidAction(format!(
            "「{pl_name}」当前未侦测到裂隙熵蚀腐化（0%），无需清扫"
        )));
    }
    let purge_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/crisis_and_wild_rules.lua",
        "evaluate_wild_interaction",
        &json!({ "action": "purge_rift_corruption", "current_corruption_bp": cur }),
    )?;
    let fee = Milli(
        purge_lua
            .get("fee_milli")
            .and_then(Value::as_i64)
            .unwrap_or(220_000)
            .max(0),
    );
    let cleared_bp = purge_lua
        .get("cleared_bp")
        .and_then(Value::as_u64)
        .unwrap_or(cur.min(3_800) as u64) as u32;
    let stab_gain_bp = purge_lua
        .get("stability_gain_bp")
        .and_then(Value::as_i64)
        .unwrap_or(((cleared_bp as i64) * 18) / 100) as i32;
    let cooldown_days = purge_lua
        .get("cooldown_days")
        .and_then(Value::as_u64)
        .unwrap_or(180);

    let transit_days = compute_dispatch_transit(world, polity_id, &sys_id, true);
    let work_days = ops_cfg_u32(world, "imperial_dispatches/purge_rift_work_days", 20).max(5);
    let total_days = transit_days.saturating_add(work_days).max(1);
    let dispatch_id = world.ids.alloc("dsp");

    super::work_orders::hold(
        world,
        &dispatch_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        fee,
        u64::from(total_days),
        format!("裂隙熵蚀异端清扫专项托管 ({pl_name})"),
    )?;
    world
        .governance
        .timed_ops
        .dispatches
        .push(ImperialDispatchOrder {
            dispatch_id: dispatch_id.clone(),
            polity_id: polity_id.to_string(),
            corp_id: None,
            label_zh: format!("裂隙净化 · {pl_name}"),
            target_system_id: sys_id,
            transit_days,
            work_days,
            total_days,
            days_left: total_days,
            escrowed_milli: fee,
            payload: ImperialDispatchPayload::PurgeRiftCorruption {
                planet_id: planet_id.to_string(),
                planet_name: pl_name.clone(),
                cleared_bp,
                stab_gain_bp,
                cooldown_days,
            },
        });
    Ok(format!(
        "🛡 已派出净化专队前往「{pl_name}」（{dispatch_id} · 耗时 {total_days} 日 · 托管 {} Cr，可随时召回）",
        fee.raw() / 1_000
    ))
}

pub fn cancel_imperial_dispatch(
    world: &mut WorldV2,
    polity_id: &str,
    corp_id: Option<&str>,
    dispatch_id: &str,
) -> Result<String, CoreError> {
    let idx = world
        .governance
        .timed_ops
        .dispatches
        .iter()
        .position(|d| {
            d.dispatch_id == dispatch_id
                && (d.polity_id == polity_id
                    || corp_id.is_some_and(|c| d.corp_id.as_deref() == Some(c)))
        })
        .ok_or_else(|| CoreError::InvalidAction("未找到对应星际政务派遣工单".into()))?;
    let job = world.governance.timed_ops.dispatches.remove(idx);
    let refund = if job.escrowed_milli.raw() > 0 {
        super::work_orders::settle(&mut world.ledger, &job.dispatch_id, u64::from(job.days_left))?
    } else {
        Milli::ZERO
    };
    Ok(format!(
        "已撤回派遣「{}」{}",
        job.label_zh,
        if refund.raw() > 0 {
            format!("，退回 {} Cr", refund.raw() / 1_000)
        } else {
            String::new()
        }
    ))
}

// ============================= 4. Daily Tick (`DailyLuaCalls == 0`!) =============================

pub fn step_timed_ops_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let rules_data = world.data_arc();

    // 1. System Claims
    let mut done_claims = Vec::new();
    let mut i = 0;
    while i < world.governance.timed_ops.system_claims.len() {
        if world.governance.timed_ops.system_claims[i].days_left <= 1 {
            done_claims.push(world.governance.timed_ops.system_claims.remove(i));
        } else {
            world.governance.timed_ops.system_claims[i].days_left -= 1;
            i += 1;
        }
    }
    for job in done_claims {
        let already_owned = world
            .galaxy
            .systems
            .get(&job.system_id)
            .is_some_and(|s| s.owner_polity.is_some());
        if already_owned {
            let _ = super::work_orders::settle(
                &mut world.ledger,
                &job.job_id,
                u64::from(job.total_days),
            );
            notes.push(format!(
                "⚠ 星系「{}」在工程队完工前已被他人捷足先登，全额退还托管金",
                job.system_name
            ));
            continue;
        }
        let _ = super::work_orders::settle(&mut world.ledger, &job.job_id, 0);
        let planet_ids = if let Some(sys) = world.galaxy.systems.get_mut(&job.system_id) {
            sys.owner_polity = Some(job.polity_id.clone());
            sys.occupied_by = None;
            sys.starbase_hp = sys.starbase_max_hp;
            sys.surveyed_by.insert(job.polity_id.clone());
            sys.planet_ids.clone()
        } else {
            Vec::new()
        };
        for pid in planet_ids {
            if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
                if pl.stage == ColonizationStage::Unexplored {
                    pl.stage = ColonizationStage::Claimed;
                }
            }
        }
        crate::v2::governance::refresh_capital_distances(world);
        notes.push(format!(
            "🚩 星系「{}」前哨星堡落成，正式纳入主权疆域！",
            job.system_name
        ));
    }

    // 2. Naval Overhauls (pure-Rust completion, 0 daily Lua!)
    let mut done_overhauls = Vec::new();
    let mut j = 0;
    while j < world.governance.timed_ops.naval_overhauls.len() {
        if world.governance.timed_ops.naval_overhauls[j].days_left <= 1 {
            done_overhauls.push(world.governance.timed_ops.naval_overhauls.remove(j));
        } else {
            world.governance.timed_ops.naval_overhauls[j].days_left -= 1;
            j += 1;
        }
    }
    for job in done_overhauls {
        let alive = world
            .assets
            .ships
            .get(&job.ship_id)
            .is_some_and(|s| s.hp_milli > 0);
        if !alive {
            let _ = super::work_orders::settle(
                &mut world.ledger,
                &job.job_id,
                u64::from(job.total_days),
            );
            continue;
        }
        let _ = super::work_orders::settle(&mut world.ledger, &job.job_id, 0);
        if let Some(sh) = world.assets.ships.get_mut(&job.ship_id) {
            sh.hp_milli = sh.specs.max_hp_milli;
        }
        if let Some(dmg) = world.assets.ship_damage_profiles.get_mut(&job.ship_id) {
            *dmg = Default::default();
        }
        if let Some(maint) = world.assets.ship_maintenance.get_mut(&job.ship_id) {
            for p in &mut maint.active_parts {
                if p.condition != crate::v2::types::InstalledPartCondition::Scrapped {
                    p.condition = crate::v2::types::InstalledPartCondition::Active;
                    p.wear_bp = 0;
                }
            }
        }
        notes.push(format!(
            "⚓ 「{}」干船坞大修竣工，舰体与子系统全数恢复满态！",
            job.ship_name
        ));
    }

    // 3. Ship Interior Refits (pure-Rust completion, 0 daily Lua!)
    let mut done_refits = Vec::new();
    let mut k = 0;
    while k < world.governance.timed_ops.ship_refits.len() {
        if world.governance.timed_ops.ship_refits[k].days_left <= 1 {
            done_refits.push(world.governance.timed_ops.ship_refits.remove(k));
        } else {
            world.governance.timed_ops.ship_refits[k].days_left -= 1;
            k += 1;
        }
    }
    for job in done_refits {
        let _ = super::work_orders::settle(&mut world.ledger, &job.job_id, 0);
        if let Ok(msg) = crate::v2::ship_blocks::commit_ship_interior_fitout_no_fee(
            world,
            &job.corp_id,
            &job.ship_id,
            &job.cell_fitouts,
        ) {
            notes.push(format!("🛠 舱室重装竣工：{msg}"));
        }
    }

    // 4. Imperial Dispatches (100% pure-Rust commits, ZERO daily Lua!)
    let mut done_dispatches = Vec::new();
    let mut d = 0;
    while d < world.governance.timed_ops.dispatches.len() {
        if world.governance.timed_ops.dispatches[d].days_left <= 1 {
            done_dispatches.push(world.governance.timed_ops.dispatches.remove(d));
        } else {
            world.governance.timed_ops.dispatches[d].days_left -= 1;
            d += 1;
        }
    }
    for job in done_dispatches {
        if job.escrowed_milli.raw() > 0 {
            let _ = super::work_orders::settle(&mut world.ledger, &job.dispatch_id, 0);
        }
        match job.payload {
            ImperialDispatchPayload::AuditPlanet {
                planet_id,
                budget,
                newly_proven_milli,
                fief_grievance_bp,
                pact_target_id,
                pact_chance_bp,
            } => {
                if let Some(p) = world.polities.get_mut(&job.polity_id) {
                    p.last_monthly_expense += budget;
                }
                let gov_kind = world
                    .governance
                    .planets
                    .get(&planet_id)
                    .map(|r| r.governance.clone());
                let mut msg = match gov_kind {
                    Some(PlanetGovernance::AppointedGov { gov_id, .. }) => {
                        let now_month = world.clock.month_index();
                        if let Some(gov) = world.governance.governors.get_mut(&gov_id) {
                            gov.proven_illicit += Milli(newly_proven_milli);
                            gov.audited_reveal_month = Some(now_month + 1);
                            format!(
                                "📨 钦差完成对「{planet_id}」（总督 {}）的账目核查（核证 {} Cr）",
                                gov.name,
                                newly_proven_milli / 1_000
                            )
                        } else {
                            format!("📨 钦差完成对「{planet_id}」的核查")
                        }
                    }
                    Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
                        crate::v2::rebellion_regime::bump_house_grievance(
                            world,
                            &house_id,
                            fief_grievance_bp,
                            "皇室密探强行入境核查封邑",
                        );
                        format!("📨 皇室密探完成对封藩星球「{planet_id}」的核查")
                    }
                    _ => format!("📨 钦差审计组完成对「{planet_id}」的查勘"),
                };
                if let Some(pid_pact) = pact_target_id {
                    if let Some(alert) =
                        crate::v2::rebellion_regime::commit_audit_pact_detection_no_lua(
                            world,
                            &planet_id,
                            &pid_pact,
                            pact_chance_bp,
                        )
                    {
                        msg.push_str(" · ");
                        msg.push_str(&alert);
                    }
                }
                notes.push(msg);
            }
            ImperialDispatchPayload::InfiltrateShipIntel {
                target_ship_id,
                target_name,
                deep_core_probe,
                max_reveal_cells,
                cooldown_days,
                cd_family_key,
            } => {
                if let Some(graph) =
                    crate::v2::boarding_combat::resolve_ship_boarding_graph(world, &target_ship_id)
                {
                    let (known_mask, _) = crate::v2::ship_intel::visible_structure_masks(
                        world,
                        &job.polity_id,
                        &target_ship_id,
                        &graph,
                    );
                    let all_mask = if graph.cell_count >= 64 {
                        u64::MAX
                    } else {
                        (1u64 << graph.cell_count) - 1
                    };
                    let unknown_mask = all_mask & !known_mask;
                    let seq = world
                        .governance
                        .ship_intel
                        .espionage_seq_by_polity
                        .entry(job.polity_id.clone())
                        .and_modify(|s| *s = s.saturating_add(1))
                        .or_insert(1);
                    let seed_str = format!("spy:{}:{target_ship_id}:{}", job.polity_id, *seq);
                    let mut rng = DetRng::from_parts(&seed_str, "ship_intel", *seq);
                    let priority_mask = if deep_core_probe {
                        (graph.citadel_mask
                            | graph.engine_mask
                            | graph.energy_pool_mask
                            | graph.magazine_mask
                            | graph.barracks_mask)
                            & unknown_mask
                    } else {
                        unknown_mask
                    };
                    let mut primary_cells =
                        super::ship::BoardingGraph::mask_to_cells(priority_mask);
                    let mut secondary_cells =
                        super::ship::BoardingGraph::mask_to_cells(
                            unknown_mask & !priority_mask,
                        );
                    let mut revealed_mask = 0u64;
                    let mut revealed_count = 0u32;
                    while revealed_count < max_reveal_cells
                        && (!primary_cells.is_empty() || !secondary_cells.is_empty())
                    {
                        let pool = if !primary_cells.is_empty() {
                            &mut primary_cells
                        } else {
                            &mut secondary_cells
                        };
                        let pick_idx = (rng.next_u64() as usize) % pool.len();
                        let cid = pool.remove(pick_idx);
                        revealed_mask |=
                            super::ship::BoardingGraph::cell_bit(cid);
                        revealed_count += 1;
                    }
                    crate::v2::ship_intel::record_combat_cell_discovery(
                        world,
                        &job.polity_id,
                        &target_ship_id,
                        revealed_mask,
                    );
                    world
                        .governance
                        .ship_intel
                        .espionage_cooldown_until_day
                        .insert((job.polity_id.clone(), cd_family_key), world.clock.day + cooldown_days);
                    notes.push(format!(
                        "🕵 间谍渗透回报：已揭露「{target_name}」{revealed_count} 个关键内部舱室！"
                    ));
                }
            }
            ImperialDispatchPayload::ReverseEngineerCapturedShip {
                ship_id,
                ship_name,
                foreign_src,
                beneficiary_corp_id,
                primary_frontier,
                secondary_frontier,
                base_work_milli,
                secondary_work_milli,
                higher_gen_mult_bp,
                precision_gain_bp,
                precision_cap_bp,
                project_work_milli,
            } => {
                if !crate::v2::boarding_combat::is_already_reverse_engineered(world, &ship_id)
                    && world.assets.ships.contains_key(&ship_id)
                {
                    let mut breakthrough_notes = Vec::new();
                    let gal_gens = world
                        .contracts
                        .patent_ecosystem
                        .galactic_frontier_gen
                        .clone();
                    let plan = world
                        .contracts
                        .patent_ecosystem
                        .corp_rd_plans
                        .entry(beneficiary_corp_id.clone())
                        .or_default();
                    for (frontier, gain) in [
                        (primary_frontier, Milli(base_work_milli)),
                        (secondary_frontier, Milli(secondary_work_milli)),
                    ] {
                        let entry = plan
                            .frontiers
                            .entry(frontier)
                            .or_insert_with(|| {
                                crate::v2::patent_ecosystem::CorpFrontierProgress::new(frontier)
                            });
                        let foreign_ref_gen = gal_gens.get(&frontier).copied().unwrap_or(2).max(2);
                        let bonus_mult_bp = if foreign_ref_gen > entry.own_gen {
                            higher_gen_mult_bp
                        } else {
                            10_000
                        };
                        entry.progress += gain.mul_bp(bonus_mult_bp);
                        while entry.own_gen < 5 {
                            let req = frontier_work_required_with_data(entry.own_gen, &rules_data);
                            if entry.progress >= req {
                                entry.progress -= req;
                                entry.own_gen += 1;
                                entry.mil_spec_gen = entry.mil_spec_gen.max(entry.own_gen);
                                breakthrough_notes.push(format!(
                                    "{} 跃升至 Gen.{}",
                                    frontier.label_zh(),
                                    entry.own_gen
                                ));
                            } else {
                                break;
                            }
                        }
                    }
                    if let Some(corp) = world.corps.get_mut(&beneficiary_corp_id) {
                        for dom in [PhysicsDomain::Magnetoplasma, PhysicsDomain::Electrodynamics] {
                            if let Some(law) = corp.science.physics_laws.get_mut(&dom) {
                                law.fit_precision_bp =
                                    (law.fit_precision_bp + precision_gain_bp).min(precision_cap_bp);
                            }
                        }
                        for fam in [
                            MaterialFamily::Superalloy,
                            MaterialFamily::Nanocomposite,
                            MaterialFamily::MetamaterialArmor,
                        ] {
                            if let Some(mat) = corp.science.materials.get_mut(&fam) {
                                mat.characterization_bp = (mat.characterization_bp
                                    + precision_gain_bp)
                                    .min(precision_cap_bp);
                            }
                        }
                        for proj in &mut corp.rd_projects {
                            if !proj.completed {
                                proj.progress += Milli(project_work_milli);
                                if proj.progress >= proj.work_required {
                                    proj.completed = true;
                                    proj.assigned_teams = 0;
                                    corp.unlocked_tags.insert(proj.unlock_tag.clone());
                                }
                            }
                        }
                        crate::v2::corp_science::sync_science_unlocked_tags_with_data(
                            &rules_data,
                            corp,
                        );
                    }
                    sync_corp_frontier_unlocks(world, &beneficiary_corp_id);
                    let _ = recompute_galactic_frontier_and_public_pool(world);
                    let src_name = world
                        .polities
                        .get(&foreign_src)
                        .map(|p| p.name.clone())
                        .unwrap_or(foreign_src);
                    let msg = format!(
                        "{REVERSE_ENGINEERED_MARKER}船坞工程院完成对俘获自 {src_name} 的「{ship_name}」逆向测绘（{}）！",
                        if breakthrough_notes.is_empty() {
                            "科研工作量与物理拟合精度大幅提升".to_string()
                        } else {
                            breakthrough_notes.join("，")
                        }
                    );
                    world
                        .assets
                        .ship_chronicles
                        .entry(ship_id)
                        .or_default()
                        .push(format!("{} · {msg}", world.clock.format_date()));
                    notes.push(format!("🔬 {msg}"));
                }
            }
            ImperialDispatchPayload::PurgeRiftCorruption {
                planet_id,
                planet_name,
                cleared_bp,
                stab_gain_bp,
                cooldown_days,
            } => {
                let cur = world
                    .governance
                    .wild_factions
                    .planetary_corruption_bp
                    .get(&planet_id)
                    .copied()
                    .unwrap_or(0);
                let next = cur.saturating_sub(cleared_bp);
                if next == 0 {
                    world
                        .governance
                        .wild_factions
                        .planetary_corruption_bp
                        .remove(&planet_id);
                } else {
                    world
                        .governance
                        .wild_factions
                        .planetary_corruption_bp
                        .insert(planet_id.clone(), next);
                }
                world
                    .governance
                    .wild_factions
                    .corruption_cooldown_until_day
                    .insert(planet_id.clone(), world.clock.day + cooldown_days);
                if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                    pl.stability_bp = (pl.stability_bp + stab_gain_bp).clamp(0, 10_000);
                }
                notes.push(format!(
                    "🛡 「{planet_name}」裂隙熵蚀净化完成：腐化降至 {}.{}%，稳定度提升！",
                    next / 100,
                    (next % 100) / 10
                ));
            }
        }
    }

    Ok(notes)
}

// ============================= 5. SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTimedOpItem {
    pub job_id: String,
    pub category: String,
    pub label_zh: String,
    pub target_id: String,
    pub transit_days: u32,
    pub total_days: u32,
    pub days_left: u32,
    pub completed_days: u32,
    pub refundable: Milli,
    pub cancel_command: String,
}

pub fn project_timed_ops_for_seat(
    world: &WorldV2,
    polity_id: &str,
    corp_id: Option<&str>,
) -> Vec<ViewTimedOpItem> {
    let mut out = Vec::new();
    let ops = &world.governance.timed_ops;
    if corp_id.is_none() {
        for c in &ops.system_claims {
            if c.polity_id == polity_id {
                out.push(ViewTimedOpItem {
                    job_id: c.job_id.clone(),
                    category: "system_claim".into(),
                    label_zh: format!("前哨星堡宣称 · {}", c.system_name),
                    target_id: c.system_id.clone(),
                    transit_days: c.transit_days,
                    total_days: c.total_days,
                    days_left: c.days_left,
                    completed_days: c.total_days.saturating_sub(c.days_left),
                    refundable: super::work_orders::refundable(
                        &world.ledger,
                        &c.job_id,
                        u64::from(c.days_left),
                    ),
                    cancel_command: "cancel_system_claim".into(),
                });
            }
        }
        for d in &ops.dispatches {
            if d.polity_id == polity_id && d.corp_id.is_none() {
                out.push(ViewTimedOpItem {
                    job_id: d.dispatch_id.clone(),
                    category: "imperial_dispatch".into(),
                    label_zh: d.label_zh.clone(),
                    target_id: d.target_system_id.clone(),
                    transit_days: d.transit_days,
                    total_days: d.total_days,
                    days_left: d.days_left,
                    completed_days: d.total_days.saturating_sub(d.days_left),
                    refundable: super::work_orders::refundable(
                        &world.ledger,
                        &d.dispatch_id,
                        u64::from(d.days_left),
                    ),
                    cancel_command: "cancel_imperial_dispatch".into(),
                });
            }
        }
        // Surface active institution rollouts
        if let Some(ps) = world.society.polities.get(polity_id) {
            for rt in ps.institution_runtimes.values() {
                if rt.lifecycle == crate::v2::society::institutions::InstitutionLifecycle::Enacted
                    && rt.rollout_days_left > 0
                {
                    let bp_name = ps
                        .institution_blueprints
                        .get(&rt.version_id)
                        .map(|b| b.name_zh.as_str())
                        .unwrap_or("制度推行");
                    out.push(ViewTimedOpItem {
                        job_id: rt.runtime_id.clone(),
                        category: "institution_rollout".into(),
                        label_zh: format!(
                            "跨星制度推行 · {bp_name} ({}/{} 星)",
                            rt.rollout_planets_done, rt.rollout_planets_total
                        ),
                        target_id: rt.runtime_id.clone(),
                        transit_days: 0,
                        total_days: rt.rollout_total_days,
                        days_left: rt.rollout_days_left,
                        completed_days: rt.rollout_total_days.saturating_sub(rt.rollout_days_left),
                        refundable: Milli::ZERO,
                        cancel_command: "cancel_institution_rollout".into(),
                    });
                }
            }
        }
        // Surface active colony builds for Lord cancel
        for pl in world.galaxy.planets.values() {
            if pl.owner_polity.as_deref() == Some(polity_id) {
                if let ColonizationStage::Colony { months_left } = pl.stage {
                    let rec = ops.colony_records.get(&pl.id);
                    let init_m = rec.map(|r| r.init_months).unwrap_or(12).max(months_left);
                    let ref_amt = rec
                        .map(|r| {
                            super::work_orders::refundable(
                                &world.ledger,
                                &r.work_order_id,
                                u64::from(months_left),
                            )
                        })
                        .unwrap_or(Milli::ZERO);
                    out.push(ViewTimedOpItem {
                        job_id: pl.id.clone(),
                        category: "colonization".into(),
                        label_zh: format!("行星殖民建设 · {} (剩 {} 月)", pl.name, months_left),
                        target_id: pl.id.clone(),
                        transit_days: 0,
                        total_days: init_m.saturating_mul(30),
                        days_left: months_left.saturating_mul(30),
                        completed_days: init_m.saturating_sub(months_left).saturating_mul(30),
                        refundable: ref_amt,
                        cancel_command: "cancel_colonization".into(),
                    });
                }
            }
        }
    } else if let Some(cid) = corp_id {
        for d in &ops.dispatches {
            if d.corp_id.as_deref() == Some(cid) {
                out.push(ViewTimedOpItem {
                    job_id: d.dispatch_id.clone(),
                    category: "imperial_dispatch".into(),
                    label_zh: d.label_zh.clone(),
                    target_id: d.target_system_id.clone(),
                    transit_days: d.transit_days,
                    total_days: d.total_days,
                    days_left: d.days_left,
                    completed_days: d.total_days.saturating_sub(d.days_left),
                    refundable: super::work_orders::refundable(
                        &world.ledger,
                        &d.dispatch_id,
                        u64::from(d.days_left),
                    ),
                    cancel_command: "cancel_imperial_dispatch".into(),
                });
            }
        }
        // Surface active iterative science probes for Corp!
        if let Some(corp) = world.corps.get(cid) {
            for pr in &corp.science.active_probes {
                out.push(ViewTimedOpItem {
                    job_id: pr.probe_id.clone(),
                    category: "science_probe".into(),
                    label_zh: format!(
                        "物理探针 · {} (阶段 {}/3)",
                        pr.domain_id, pr.stage_completed
                    ),
                    target_id: pr.domain_id.clone(),
                    transit_days: 0,
                    total_days: pr.total_days,
                    days_left: pr.days_left,
                    completed_days: pr.total_days.saturating_sub(pr.days_left),
                    refundable: super::work_orders::refundable(
                        &world.ledger,
                        &pr.probe_id,
                        u64::from(pr.days_left),
                    ),
                    cancel_command: "cancel_science_probe".into(),
                });
            }
        }
    }
    for ov in &ops.naval_overhauls {
        let visible = match corp_id {
            Some(cid) => ov.corp_id == cid,
            None => ov.owner_polity_id == polity_id,
        };
        if visible {
            out.push(ViewTimedOpItem {
                job_id: ov.job_id.clone(),
                category: "naval_overhaul".into(),
                label_zh: format!("干船坞大修 · {}", ov.ship_name),
                target_id: ov.ship_id.clone(),
                transit_days: ov.transit_days,
                total_days: ov.total_days,
                days_left: ov.days_left,
                completed_days: ov.total_days.saturating_sub(ov.days_left),
                refundable: super::work_orders::refundable(
                    &world.ledger,
                    &ov.job_id,
                    u64::from(ov.days_left),
                ),
                cancel_command: "cancel_naval_overhaul".into(),
            });
        }
    }
    for rf in &ops.ship_refits {
        let visible = match corp_id {
            Some(cid) => rf.corp_id == cid,
            None => world
                .corps
                .get(&rf.corp_id)
                .is_some_and(|c| c.host_polity_id == polity_id),
        };
        if visible {
            out.push(ViewTimedOpItem {
                job_id: rf.job_id.clone(),
                category: "ship_refit".into(),
                label_zh: format!("在港舱室重装 · {}", rf.ship_name),
                target_id: rf.ship_id.clone(),
                transit_days: rf.transit_days,
                total_days: rf.total_days,
                days_left: rf.days_left,
                completed_days: rf.total_days.saturating_sub(rf.days_left),
                refundable: super::work_orders::refundable(
                    &world.ledger,
                    &rf.job_id,
                    u64::from(rf.days_left),
                ),
                cancel_command: "cancel_ship_refit".into(),
            });
        }
    }
    out
}
