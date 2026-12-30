//! A work order owns one escrow. Only its original payer can recover the unworked share.
//! Pre-escrow saves may finish normally, but must never manufacture a refund.
use super::{
    ledger::{Ledger, Posting},
    types::*,
    vic3_economy,
};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use CorpInfraBuildKind as Kind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct WorkFund {
    pub payer: AccountId,
    pub payee: AccountId,
    pub total: u64,
    pub day: u64,
    pub amount: Milli,
    refund_bp: i64,
    pub freight: Milli,
    pub previous_stage: Option<ComponentDevStage>,
    #[serde(default)]
    pub drafted: Option<super::society::state::StratumVector>,
    /// Physical inputs withdrawn for this order, including own stock. For a hull,
    /// subtract outstanding quantities before returning anything to inventory.
    pub inputs: BTreeMap<String, Milli>,
}

pub(super) fn account(id: &str) -> AccountId {
    AccountId::Escrow {
        contract_id: format!("work/{id}"),
        sub: EscrowSubAccount::Advance,
    }
}

pub(super) fn hold(
    w: &mut WorldV2,
    id: &str,
    payer: AccountId,
    payee: AccountId,
    amount: Milli,
    total: u64,
    reason: String,
) -> Result<(), CoreError> {
    if total == 0 || w.ledger.work_funds.contains_key(id) {
        return Err(CoreError::InvalidAction("工期无效或工单重复".into()));
    }
    let refund_bp = w.data().i64_at(
        "/shipbuilding/workshops_and_yards/construction/unbuilt_refund_bp",
        -1,
    );
    if !(0..=10_000).contains(&refund_bp) {
        return Err(CoreError::InvalidAction("缺少有效的未完工退款比例".into()));
    }
    w.ledger
        .transfer(payer.clone(), account(id), amount, reason, None)?;
    w.ledger.work_funds.insert(
        id.into(),
        WorkFund {
            payer,
            payee,
            total,
            day: w.clock.day,
            amount,
            refund_bp,
            freight: Milli::ZERO,
            previous_stage: None,
            drafted: None,
            inputs: BTreeMap::new(),
        },
    );
    Ok(())
}
impl WorkFund {
    pub fn refund(&self, left: u64) -> Milli {
        if left >= self.total {
            return self.amount;
        }
        Milli(
            (i128::from(self.amount.raw()) * i128::from(left) * i128::from(self.refund_bp)
                / (i128::from(self.total) * 10_000)) as i64,
        )
    }
}
pub(super) fn refundable(ledger: &Ledger, id: &str, left: u64) -> Milli {
    ledger
        .work_funds
        .get(id)
        .map(|f| f.refund(left))
        .unwrap_or(Milli::ZERO)
}
pub(super) fn settle(ledger: &mut Ledger, id: &str, left: u64) -> Result<Milli, CoreError> {
    let Some(f) = ledger.work_funds.get(id) else {
        if left == 0 {
            return Ok(Milli::ZERO);
        }
        return Err(CoreError::InvalidAction("该工单无可退托管款".into()));
    };
    let refund = f.refund(left);
    let spent = f.amount - refund;
    let mut postings = Vec::new();
    for (to, amount) in [(&f.payer, refund), (&f.payee, spent)] {
        if amount > Milli::ZERO {
            postings.push(Posting {
                from: account(id),
                to: to.clone(),
                amount,
                reason: format!("工单结算 {id}"),
                external_kind: None,
            });
        }
    }
    ledger.commit_batch(postings)?;
    ledger.close_account(&account(id))?;
    ledger.work_funds.remove(id);
    Ok(refund)
}

pub(super) fn pending_berths(w: &WorldV2, c: &CorpState, scale: YardScale) -> u32 {
    c.infra_build_queue
        .iter()
        .map(|j| match j.kind {
            Kind::AssemblyYardExpand { scale: s } if s == scale => 1,
            Kind::BranchFacility {
                kind: BranchFacilityKind::ForwardShipyard,
                ..
            } if scale == YardScale::Small => forward_berths(w),
            _ => 0,
        })
        .sum()
}
fn forward_berths(w: &WorldV2) -> u32 {
    w.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/branches/forward_shipyard_add_small_berths",
        1,
    )
}
pub(super) fn queue(
    w: &mut WorldV2,
    cid: &str,
    kind: Kind,
    label_zh: String,
    amount: Milli,
    depr_months: u32,
    monthly_depreciation: Milli,
    inputs: BTreeMap<String, Milli>,
) -> Result<String, CoreError> {
    let c = &w.corps[cid];
    if c.infra_build_queue.iter().any(|j| match (&kind, &j.kind) {
        (
            Kind::WorkshopUpgrade { workshop_id: a, .. },
            Kind::WorkshopUpgrade { workshop_id: b, .. },
        ) => a == b,
        _ => j.kind == kind,
    }) {
        return Err(CoreError::InvalidAction(format!("{label_zh} 已在施工")));
    }
    let mut planet_id = None;
    let mut system_id = Some(c.hq_system_id.clone());
    let mut berth = None;
    let key = match &kind {
        Kind::BranchFacility {
            planet_id: p,
            kind: k,
        } => {
            planet_id = Some(p.clone());
            system_id = Some(w.galaxy.planets[p].system_id.clone());
            match k {
                BranchFacilityKind::RegionalRefinery => "regional_refinery".into(),
                BranchFacilityKind::ForwardShipyard => {
                    berth = Some((YardScale::Small, forward_berths(w)));
                    "forward_shipyard".into()
                }
            }
        }
        Kind::AssemblyYardExpand { scale } => {
            berth = Some((*scale, 1));
            format!("berth/{}", scale.key())
        }
        Kind::WorkshopUpgrade { target_level, .. } => format!("workshop/{target_level}"),
        Kind::ToolingInstall { .. } => "tooling".into(),
        Kind::ConcessionInfraUpgrade { concession_id } => {
            let dep = &w.galaxy.deposits[&w.contracts.concessions[concession_id].deposit_id];
            planet_id = Some(dep.planet_id.clone());
            system_id = Some(dep.system_id.clone());
            "concession".into()
        }
    };
    if let Some((s, n)) = berth {
        let active = c.assembly_yards.get(&s).map_or(0, |y| y.berths);
        if active
            .saturating_add(pending_berths(w, c, s))
            .saturating_add(n)
            > s.max_berths_with_data(w.data())
        {
            return Err(CoreError::InvalidAction(
                "已建和在建泊位合计达到上限".into(),
            ));
        }
    }
    let total_days = w.data().u32_at(
        &format!("/shipbuilding/workshops_and_yards/construction/days/{key}"),
        0,
    );
    let payee = AccountId::Households(c.host_polity_id.clone());
    let id = w.ids.alloc("ibld");
    hold(
        w,
        &id,
        AccountId::Corp(cid.into()),
        payee,
        amount,
        total_days.into(),
        label_zh.clone(),
    )?;
    if !inputs.is_empty() {
        if let Err(err) =
            vic3_economy::reserve_inputs(w, cid, &id, &inputs, JitProcurementChannel::AutoCheapest)
        {
            settle(&mut w.ledger, &id, total_days.into())?;
            return Err(err);
        }
    }
    w.ledger.work_funds.get_mut(&id).unwrap().inputs = inputs;
    w.corps
        .get_mut(cid)
        .unwrap()
        .infra_build_queue
        .push(CorpInfraBuildJob {
            id: id.clone(),
            kind,
            label_zh: label_zh.clone(),
            planet_id,
            system_id,
            started_day: w.clock.day,
            total_days,
            completed_days: 0,
            escrowed_cash: amount,
            materials_cost_settled: Milli::ZERO,
            depr_months,
            monthly_depreciation,
        });
    Ok(format!(
        "{label_zh} 已排入施工队列（{id} · {total_days} 天）"
    ))
}

pub(super) fn cancel_infra(w: &mut WorldV2, cid: &str, id: &str) -> Result<String, CoreError> {
    let i = w
        .corps
        .get(cid)
        .and_then(|c| c.infra_build_queue.iter().position(|j| j.id == id))
        .ok_or_else(|| CoreError::InvalidAction("未找到本公司施工任务".into()))?;
    let job = &w.corps[cid].infra_build_queue[i];
    let left = job.total_days - job.completed_days;
    let materials = vic3_economy::return_inputs(w, cid, id, &BTreeMap::new())?;
    let refund = settle(&mut w.ledger, id, left.into())? + materials;
    let job = w.corps.get_mut(cid).unwrap().infra_build_queue.remove(i);
    Ok(format!(
        "已取消{}，退回 {} Cr",
        job.label_zh,
        super::ledger::fmt_amount(refund, 3)
    ))
}

pub(super) fn step_infra(w: &mut WorldV2, notes: &mut Vec<String>) -> Result<(), CoreError> {
    let mut done = Vec::new();
    for c in w.corps.values_mut() {
        if c.infra_build_queue.is_empty() {
            continue;
        }
        let mut i = 0;
        while i < c.infra_build_queue.len() {
            let j = &mut c.infra_build_queue[i];
            if j.completed_days == 0 {
                j.materials_cost_settled = vic3_economy::commit_inputs(&mut w.ledger, &j.id)?;
            }
            j.completed_days += 1;
            if j.completed_days >= j.total_days {
                done.push((c.id.clone(), c.infra_build_queue.remove(i)));
            } else {
                i += 1;
            }
        }
    }
    for (cid, j) in done {
        settle(&mut w.ledger, &j.id, 0)?;
        match j.kind {
            Kind::BranchFacility { planet_id, kind } => super::corp_logistics::activate_branch(
                w,
                &cid,
                &planet_id,
                j.system_id.unwrap(),
                kind,
            ),
            Kind::WorkshopUpgrade {
                workshop_id,
                target_level,
            } => {
                w.corps
                    .get_mut(&cid)
                    .unwrap()
                    .workshops
                    .get_mut(&workshop_id)
                    .unwrap()
                    .level = target_level;
            }
            Kind::AssemblyYardExpand { scale } => {
                let daily_labor_per_berth = scale.base_daily_labor_per_berth_with_data(w.data());
                let c = w.corps.get_mut(&cid).unwrap();
                c.assembly_yards
                    .entry(scale)
                    .or_insert(AssemblyYardState {
                        scale,
                        berths: 0,
                        daily_labor_per_berth,
                    })
                    .berths += 1;
                super::corp_industry::sync_legacy_shipyard_bays(c);
            }
            Kind::ToolingInstall { tooling_id } => {
                let c = w.corps.get_mut(&cid).unwrap();
                c.unlocked_tooling.insert(tooling_id);
                c.monthly_cogs_acc += j.materials_cost_settled;
            }
            Kind::ConcessionInfraUpgrade { concession_id } => {
                if let Some(d) = w
                    .contracts
                    .concessions
                    .get(&concession_id)
                    .and_then(|c| w.galaxy.deposits.get_mut(&c.deposit_id))
                {
                    d.infra_level = d.infra_level.saturating_add(1);
                }
            }
        }
        w.corps
            .get_mut(&cid)
            .unwrap()
            .capex_depreciation
            .push((j.depr_months, j.monthly_depreciation));
        if cid == w.player_corp_id {
            notes.push(format!("[CORP_ONLY] {} 施工完成，已投产", j.label_zh));
        }
    }
    Ok(())
}

pub(super) fn cancel_training(
    w: &mut WorldV2,
    pid: &str,
    planet: &str,
    id: &str,
) -> Result<String, CoreError> {
    let f = w
        .ledger
        .work_funds
        .get(id)
        .filter(|f| f.payer == AccountId::Polity(pid.into()))
        .ok_or_else(|| CoreError::InvalidAction("未找到本国征训拨款".into()))?;
    let pool = w
        .polities
        .get_mut(pid)
        .and_then(|p| p.pop_pools.get_mut(planet))
        .ok_or_else(|| CoreError::InvalidAction("未找到征训兵员池".into()))?;
    let refund = if let Some(i) = pool.training_cohorts.iter().position(|j| j.id == id) {
        let j = &pool.training_cohorts[i];
        if pool.training_persons < j.persons {
            return Err(CoreError::InvalidAction("训练人数不足".into()));
        }
        let drafted = f.drafted;
        let same_month = f.day / DAYS_PER_MONTH_V2 == w.clock.day / DAYS_PER_MONTH_V2;
        let refund = settle(&mut w.ledger, id, j.days_left.into())?;
        let j = pool.training_cohorts.remove(i);
        pool.training_persons -= j.persons;
        pool.civilian_persons += j.persons;
        if same_month {
            pool.monthly_drafted_persons = (pool.monthly_drafted_persons - j.persons).max(0);
        }
        use super::society::state::CivilStratum;
        let strata = &mut w.society.strata;
        let military = strata
            .planet_military_pools
            .entry(planet.into())
            .or_default();
        if let Some(batch) = drafted.filter(|b| {
            CivilStratum::ALL
                .iter()
                .all(|&s| b.get(s) <= military.get(s))
        }) {
            for s in CivilStratum::ALL {
                *military.get_mut(s) -= batch.get(s);
            }
            strata
                .planet_civilians
                .entry(planet.into())
                .or_default()
                .add_assign(batch);
        } else {
            super::society::strata::demobilize_military_to_civilian(w, planet, j.persons);
        }
        refund
    } else {
        let forces = w
            .governance
            .ground_warfare
            .planet_forces
            .get_mut(planet)
            .ok_or_else(|| CoreError::InvalidAction("未找到整训队列".into()))?;
        let i = forces
            .training_queue
            .iter()
            .position(|j| j.id == id && j.polity_id == pid)
            .ok_or_else(|| CoreError::InvalidAction("未找到整训任务".into()))?;
        let j = &forces.training_queue[i];
        if pool.ground_training_persons < j.reserved_persons {
            return Err(CoreError::InvalidAction("整训人数不足".into()));
        }
        let same_month = f.day / DAYS_PER_MONTH_V2 == w.clock.day / DAYS_PER_MONTH_V2;
        let equipment = f.inputs.clone();
        let refund = settle(&mut w.ledger, id, j.days_left.into())?;
        let j = forces.training_queue.remove(i);
        pool.ground_training_persons -= j.reserved_persons;
        pool.naval_reserve_persons += j.reserved_persons;
        if same_month {
            w.polities.get_mut(pid).unwrap().last_monthly_expense -= refund;
        }
        let sys = &w.galaxy.planets[planet].system_id;
        for (res, qty) in equipment {
            w.assets.add_stock(
                OwnerId::Market(pid.into()),
                LocationId::System(sys.clone()),
                ItemKey::resource(&res),
                None,
                qty,
            )?;
            if res == "armaments" {
                *w.society
                    .armaments_audit_consumed_milli
                    .entry(pid.into())
                    .or_default() -= qty.raw();
            }
        }
        refund
    };
    Ok(format!(
        "训练已取消，人员已归建，退回 {} Cr",
        super::ledger::fmt_amount(refund, 3)
    ))
}

#[cfg(test)]
pub(super) fn finish_test_builds(w: &mut WorldV2) {
    let jobs = &w.corps[&w.player_corp_id].infra_build_queue;
    assert!(jobs.iter().all(|j| j.completed_days == 0));
    let days = jobs.iter().map(|j| j.total_days).max().unwrap();
    for _ in 0..days {
        step_infra(w, &mut Vec::new()).unwrap();
    }
    assert!(w.corps[&w.player_corp_id].infra_build_queue.is_empty());
    w.ledger.verify_invariants().unwrap();
}

#[cfg(test)]
#[path = "work_order_tests.rs"]
mod tests;
