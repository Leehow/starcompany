//! National service providers and contract shipyards. Their cash represents
//! outstanding work, settled once, with no access to External or the bank.
use super::types::*;
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Cycle {
    pub services: Milli,
    pub service_tax: Milli,
    pub supplier_tax: Milli,
    pub household_receipts: Milli,
    #[serde(default)]
    pub freight: Milli,
    pub batches: u32,
    pub taxes_since_first: Milli,
    pub spent_since_first: Milli,
}

impl Cycle {
    pub fn available(&self) -> Milli {
        self.taxes_since_first - self.spent_since_first
    }
}

/// Existing independent yard also operates the interstellar freight exchange.
/// Its original 4,000 is unchanged. Imports, freight and purchases share one purse.
pub fn merchant() -> AccountId {
    AccountId::NpcEco("npc_shipyard_iron".into())
}

pub fn settle(w: &mut WorldV2) -> Result<(), CoreError> {
    // Set a common rate before iterating so the first empire cannot bear the
    // entire freight bill. Distribute excess working cash to local operators.
    let cash = w.ledger.balance(&merchant());
    let target = Milli::from_int(12_000);
    let rate_bp = ((target - cash).max(Milli::ZERO).raw() * 3500 / target.raw()).min(3500);
    let excess = (cash - target).max(Milli::ZERO).mul_bp_floor(2500);
    let total_pop: i64 = w
        .galaxy
        .planets
        .values()
        .filter(|pl| pl.owner_polity.is_some())
        .map(|pl| pl.population.max(0))
        .sum();
    for (id, p) in &mut w.polities {
        let pop: i64 = w
            .galaxy
            .planets
            .values()
            .filter(|pl| pl.owner_polity.as_ref() == Some(id))
            .map(|pl| pl.population.max(0))
            .sum();
        let ledger = &mut w.ledger;
        let hh = AccountId::Households(id.clone());
        let gov = AccountId::Polity(id.clone());
        let services = AccountId::NpcEco(format!("city_services:{id}"));
        let yard = AccountId::NpcEco(format!("npc_shipyard_general:{id}"));
        // Essential goods have already cleared. Keep a savings floor and
        // cap discretionary demand by both residents and opening liquidity.
        let savings = Milli::from_int(4_000 + pop / 4);
        let budget = (ledger.balance(&hh) - savings)
            .max(Milli::ZERO)
            .mul_bp_floor(i64::from(w.rules_cfg.service_budget_bp.min(10000)))
            .min(Milli::from_int(pop * 5));
        let local = Milli(
            (i128::from(excess.raw()) * i128::from(pop) / i128::from(total_pop.max(1))) as i64,
        );
        ledger.transfer(
            merchant(),
            hh.clone(),
            local,
            "星区商社本地装卸及配送结算",
            None,
        )?;
        let mut returned = local;
        let mut freight = Milli::ZERO;
        let mut profits_tax = Milli::ZERO;
        // Prior service bookings clear in one month. Yard work consumes
        // half the unprocessed receipts per month. No tax on escrow.
        for (firm, sector, rate, margin) in [
            (services.clone(), FirmSector::LightConsumer, 10000, 1800),
            (yard, FirmSector::HiTech, 5000, 3000),
        ] {
            let balance = ledger.balance(&firm);
            let sales = if balance.raw() < 2 {
                balance
            } else {
                balance.mul_bp_floor(rate)
            };
            let profit = sales.mul_bp_floor(margin);
            let bp = p
                .fiscal
                .sector_tax_bp
                .get(&sector)
                .copied()
                .unwrap_or_else(|| sector.default_tax_bp());
            let tax = profit.mul_bp_floor(i64::from(bp.min(10000)));
            let shipping = (sales - profit).mul_bp_floor(rate_bp);
            ledger.transfer(
                firm.clone(),
                merchant(),
                shipping,
                "跨星区物流及外包服务",
                None,
            )?;
            freight += shipping;
            ledger.transfer(
                firm.clone(),
                hh.clone(),
                sales - profit - shipping,
                "本地服务及船厂承包户结算",
                None,
            )?;
            ledger.transfer(firm.clone(), gov.clone(), tax, "本地服务及船厂利润税", None)?;
            ledger.transfer(firm, hh.clone(), profit - tax, "本地居民持股分红", None)?;
            returned += sales - tax - shipping;
            profits_tax += tax;
        }
        let bp = i64::from(p.fiscal.city_consumption_tax_bp);
        // Private families split out of the household pool still buy services.
        // Use cash only, not parcel valuations or the founder's personal funds.
        let mut family_net = Milli::ZERO;
        let mut family_tax = Milli::ZERO;
        if id == &w.player_polity_id {
            for fid in ledger.exchange.families.keys().cloned().collect::<Vec<_>>() {
                let buyer = AccountId::NobleHouse(fid);
                let spend = (ledger.balance(&buyer) - Milli::from_int(700))
                    .max(Milli::ZERO)
                    .mul_bp_floor(300);
                let bought =
                    Milli((i128::from(spend.raw()) * 10000 / i128::from(10000 + bp)) as i64);
                let paid = bought.mul_bp_floor(bp);
                ledger.transfer(
                    buyer.clone(),
                    services.clone(),
                    bought,
                    "家族购买本地服务",
                    None,
                )?;
                ledger.transfer(buyer, gov.clone(), paid, "家族服务消费税", None)?;
                family_net += bought;
                family_tax += paid;
            }
        }
        let net = Milli((i128::from(budget.raw()) * 10000 / i128::from(10000 + bp)) as i64);
        let tax = net.mul_bp_floor(bp);
        ledger.transfer(hh.clone(), services, net, "居民购买城市生活服务", None)?;
        ledger.transfer(hh, gov, tax, "城市服务消费税", None)?;
        let tax = tax + family_tax;
        p.last_city_consumption_tax += tax;
        p.last_domestic_corp_tax += profits_tax;
        p.last_monthly_tax_revenue += tax + profits_tax;
        let c = ledger.cycles.entry(id.clone()).or_default();
        c.freight = freight;
        c.services = net + family_net;
        c.service_tax = tax;
        c.supplier_tax = profits_tax;
        c.household_receipts = returned;
        if c.batches > 0 {
            c.taxes_since_first += p.last_city_consumption_tax + p.last_domestic_corp_tax;
        }
    }
    Ok(())
}
