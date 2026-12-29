use super::*;
use crate::v2::{corporate_market, work_orders};

pub(in crate::v2) fn wonder_order(pid: &str, k: EmpireWonderKind) -> String {
    format!("wonder/{pid}/{}", empire_wonder_key(k))
}

/// Pay real carriers and local contractors out of the earned share only.
/// Domestic purchases use the original budget cap, scaled to actual work.
pub(in crate::v2) fn settle_construction(
    w: &mut WorldV2,
    id: &str,
    planet: &str,
    project: Option<ImperialProjectKind>,
    wonder: Option<EmpireWonderKind>,
    left: u8,
) -> Result<Milli, CoreError> {
    let Some(f) = w.ledger.work_funds.get(id) else {
        if left == 0 {
            return Ok(Milli::ZERO);
        }
        return Err(CoreError::InvalidAction(
            "旧工单已付清，无可退托管款".into(),
        ));
    };
    let AccountId::Households(pid) = f.payee.clone() else {
        return Err(CoreError::InvalidAction("工程收款方错误".into()));
    };
    let refund = f.refund(left.into());
    if matches!(f.payer, AccountId::Polity(_))
        && f.day / crate::v2::types::DAYS_PER_MONTH_V2
            == w.clock.day / crate::v2::types::DAYS_PER_MONTH_V2
    {
        if let Some(p) = w.polities.get_mut(&pid) {
            p.last_monthly_expense -= refund;
        }
    }
    let spent = f.amount - refund;
    let freight = Milli(
        (i128::from(spent.raw()) * i128::from(f.freight.raw()) / i128::from(f.amount.raw().max(1)))
            as i64,
    );
    let mut rem = spent - freight;
    let acc = work_orders::account(id);
    w.ledger
        .transfer(acc.clone(), f.payer.clone(), refund, "返还未完工程款", None)?;
    w.ledger.transfer(
        acc.clone(),
        crate::v2::haulers::account(&pid),
        freight,
        "工程调拨运费",
        None,
    )?;
    if rem > Milli::ZERO && (project.is_some() || wonder.is_some()) {
        let (materials, sectors) = if let Some(k) = project {
            (
                imperial_project_spec_with_data(k, w.data()).contractor_materials,
                &[FirmSector::HeavyAlloy, FirmSector::HiTech][..],
            )
        } else {
            (
                empire_wonder_spec_with_data(wonder.unwrap(), w.data()).contractor_materials,
                &[
                    FirmSector::HeavyAlloy,
                    FirmSector::HiTech,
                    FirmSector::LuxuryAtelier,
                ][..],
            )
        };
        let total = w.ledger.work_funds[id].total;
        for (res, qty) in materials {
            if rem <= Milli::ZERO {
                break;
            }
            let needed = Milli(
                (i128::from(Milli::from_int(qty).raw()) * i128::from(total - u64::from(left))
                    / i128::from(total)) as i64,
            );
            if needed > Milli::ZERO {
                rem -= corporate_market::execute_domestic_fill(
                    w, &pid, planet, &acc, res, needed, rem, true, None, true,
                )?
                .total_spent;
            }
        }
        let share = Milli(rem.raw() / sectors.len() as i64);
        for (i, &sec) in sectors.iter().enumerate() {
            let amount = if i + 1 == sectors.len() { rem } else { share };
            let to = AccountId::DomesticFirm(corporate_market::firm_id_for(planet, sec));
            w.ledger
                .transfer(acc.clone(), to.clone(), amount, "公共工程承建费", None)?;
            rem -= amount;
            if let Some(firm) = w
                .galaxy
                .planets
                .get_mut(planet)
                .and_then(|p| p.dev.firms.get_mut(&sec))
            {
                firm.cash = w.ledger.balance(&to);
            }
        }
    }
    w.ledger.transfer(
        acc.clone(),
        AccountId::Households(pid),
        rem,
        "行星施工结算",
        None,
    )?;
    w.ledger.close_account(&acc)?;
    w.ledger.work_funds.remove(id);
    Ok(refund)
}

pub(in crate::v2) fn cancel_construction(
    w: &mut WorldV2,
    pid: &str,
    planet: &str,
    id: &str,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(w, pid, planet)?;
    let pl = w
        .galaxy
        .planets
        .get(planet)
        .filter(|p| p.owner_polity.as_deref() == Some(pid))
        .ok_or_else(|| CoreError::InvalidAction("非本国行星".into()))?;
    if !w
        .ledger
        .work_funds
        .get(id)
        .is_some_and(|f| f.payer == AccountId::Polity(pid.into()))
    {
        return Err(CoreError::InvalidAction("仅可取消国库托管工程".into()));
    }
    let (left, civic) = pl
        .dev
        .queue
        .iter()
        .find(|j| j.id == id)
        .map(|j| (j.months_left, None))
        .or_else(|| {
            pl.dev
                .civic_queue
                .iter()
                .find(|j| j.id == id)
                .map(|j| (j.months_left, Some((j.project, j.target_level))))
        })
        .ok_or_else(|| CoreError::InvalidAction("该工程已结束或不存在".into()))?;
    let refund = settle_construction(w, id, planet, civic.map(|x| x.0), None, left)?;
    let dev = &mut w.galaxy.planets.get_mut(planet).unwrap().dev;
    dev.queue.retain(|j| j.id != id);
    dev.civic_queue.retain(|j| j.id != id);
    if let Some((project, level)) = civic {
        for j in &mut dev.civic_queue {
            if j.project == project && j.target_level > level {
                j.target_level -= 1;
            }
        }
    }
    Ok(format!(
        "已取消施工，退回 {} Cr",
        crate::v2::ledger::fmt_amount(refund, 3)
    ))
}

pub(in crate::v2) fn cancel_wonder(
    w: &mut WorldV2,
    pid: &str,
    k: EmpireWonderKind,
) -> Result<String, CoreError> {
    let p = &w.polities[pid];
    let j = p
        .wonders
        .get(&k)
        .filter(|x| !x.completed)
        .ok_or_else(|| CoreError::InvalidAction("奇观未在施工".into()))?;
    let refund = settle_construction(
        w,
        &wonder_order(pid, k),
        &p.capital_planet_id.clone(),
        None,
        Some(k),
        j.months_left,
    )?;
    w.polities.get_mut(pid).unwrap().wonders.remove(&k);
    Ok(format!(
        "已取消{}，退回 {} Cr",
        k.zh_name(),
        crate::v2::ledger::fmt_amount(refund, 3)
    ))
}
