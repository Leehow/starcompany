//! Lock JIT invoices at the quoted price. While paused, suppliers still own their
//! reserved batches. Once dispatched, cancellation returns goods, never both goods and cash.
use super::*;
use crate::v2::{
    ledger::Ledger,
    types::{EscrowSubAccount, FirmSector},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(in crate::v2) struct ReservedInputs {
    pub host: String,
    pub paid: Milli,
    pub subsidy: Milli,
    pub payments: Vec<Posting>,
    pub own: Vec<(String, Milli, Milli)>,
    pub markets: Vec<(String, String, String, Milli)>,
    pub firms: Vec<(String, FirmSector, String, Milli, Milli, Milli)>,
    pub trips: Vec<(u64, Milli)>,
    pub tariff: Milli,
    pub heat: u32,
    pub demand: Vec<(bool, String, Milli)>,
}
fn material_account(id: &str) -> AccountId {
    AccountId::Escrow {
        contract_id: format!("jit/{id}"),
        sub: EscrowSubAccount::Advance,
    }
}
impl ReservedInputs {
    pub(super) fn lock(
        w: &mut WorldV2,
        id: &str,
        cid: &str,
        host: &str,
        paid: Milli,
        mut payments: Vec<Posting>,
    ) -> Result<Self, CoreError> {
        let escrow = material_account(id);
        let mut subsidy = Milli::ZERO;
        payments.retain(|p| {
            if p.to == AccountId::Corp(cid.into()) {
                subsidy += p.amount;
                false
            } else {
                true
            }
        });
        for p in &mut payments {
            p.from = escrow.clone();
        }
        if payments
            .iter()
            .map(|p| i128::from(p.amount.raw()))
            .sum::<i128>()
            != i128::from((paid + subsidy).raw())
        {
            return Err(CoreError::InvalidAction("材料锁价与分账金额不符".into()));
        }
        let deposits = [
            (AccountId::Corp(cid.into()), paid),
            (AccountId::Polity(host.into()), subsidy),
        ];
        w.ledger.commit_batch(
            deposits
                .into_iter()
                .filter(|(_, a)| a.raw() > 0)
                .map(|(from, amount)| Posting {
                    from,
                    to: escrow.clone(),
                    amount,
                    reason: format!("锁定工单材料 {id}"),
                    external_kind: None,
                })
                .collect(),
        )?;
        Ok(Self {
            host: host.into(),
            paid,
            subsidy,
            payments,
            own: vec![],
            markets: vec![],
            firms: vec![],
            trips: vec![],
            tariff: Milli::ZERO,
            heat: 0,
            demand: vec![],
        })
    }
}
pub(in crate::v2) fn reserve_inputs(
    w: &mut WorldV2,
    cid: &str,
    id: &str,
    inputs: &BTreeMap<String, Milli>,
    channel: JitProcurementChannel,
) -> Result<(Milli, Milli), CoreError> {
    let (paid, _, _, basis) = settle_jit(
        w,
        cid,
        inputs,
        channel,
        None,
        "工单备料",
        JitUse::Reserve(id.into()),
    )?;
    Ok((paid, basis))
}
pub(in crate::v2) fn commit_inputs(ledger: &mut Ledger, id: &str) -> Result<Milli, CoreError> {
    let Some(r) = ledger.reserved_inputs.remove(id) else {
        return Ok(Milli::ZERO);
    };
    ledger.commit_batch(r.payments)?;
    ledger.close_account(&material_account(id))?;
    Ok(r.paid)
}

pub(in crate::v2) fn return_inputs(
    w: &mut WorldV2,
    cid: &str,
    id: &str,
    due: &BTreeMap<String, Milli>,
) -> Result<Milli, CoreError> {
    let owner = OwnerId::Corp(cid.into());
    let loc = LocationId::System(w.corps[cid].hq_system_id.clone());
    if let Some(r) = w.ledger.reserved_inputs.remove(id) {
        let acc = material_account(id);
        w.ledger.transfer(
            acc.clone(),
            AccountId::Corp(cid.into()),
            r.paid,
            "撤销备料",
            None,
        )?;
        w.ledger.transfer(
            acc.clone(),
            AccountId::Polity(r.host.clone()),
            r.subsidy,
            "撤销进口补贴",
            None,
        )?;
        w.ledger.close_account(&acc)?;
        for (res, qty, basis) in r.own {
            w.assets.add_costed_stock(
                owner.clone(),
                loc.clone(),
                ItemKey::resource(&res),
                None,
                qty,
                basis,
            )?;
        }
        for (pid, sys, res, qty) in r.markets {
            w.assets.add_stock(
                OwnerId::Market(pid),
                LocationId::System(sys),
                ItemKey::resource(&res),
                None,
                qty,
            )?;
        }
        for (planet, sector, res, qty, value, cogs) in r.firms {
            let f = w
                .galaxy
                .planets
                .get_mut(&planet)
                .unwrap()
                .dev
                .firms
                .get_mut(&sector)
                .unwrap();
            *f.output_inventory.entry(res).or_default() += qty;
            let sale = w
                .ledger
                .mobilization
                .get_mut(&r.host)
                .unwrap()
                .pending_sales
                .get_mut(&f.id)
                .unwrap();
            sale.0 -= qty;
            sale.1 -= value;
            sale.2 -= cogs;
        }
        for (domestic, res, qty) in r.demand {
            let book = if domestic {
                w.markets.domestic.get_mut(&r.host)
            } else {
                Some(&mut w.markets.international)
            };
            if let Some(b) = book {
                *b.monthly_demand.entry(res).or_default() -= qty;
            }
        }
        for (day, qty) in r.trips {
            super::super::mobilization::release_reservation(w, &r.host, day, qty);
        }
        if let Some(p) = w.polities.get_mut(&r.host) {
            p.current_month_tariff_acc -= r.tariff;
            p.last_monthly_tariff_revenue = p.current_month_tariff_acc;
            p.last_monthly_expense -= (-r.tariff).max(Milli::ZERO);
        }
        let c = w.corps.get_mut(cid).unwrap();
        c.smuggling_heat_bp = c.smuggling_heat_bp.saturating_sub(r.heat);
        return Ok(r.paid);
    }
    if let Some(f) = w.ledger.work_funds.get(id) {
        for (res, qty) in &f.inputs {
            let delivered = *qty - due.get(res).copied().unwrap_or_default();
            if delivered > Milli::ZERO {
                w.assets.add_stock(
                    owner.clone(),
                    loc.clone(),
                    ItemKey::resource(res),
                    None,
                    delivered,
                )?;
            }
        }
    }
    Ok(Milli::ZERO)
}
