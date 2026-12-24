//! SFC Closed Double-Entry Ledger & Location-Aware AssetRegistry.
//!
//! Hard invariants enforced on every commit:
//! - I1 (Zero-sum): `sum(all accounts including External) == 0` in `i128`.
//! - I2 (External whitelist): any posting touching `AccountId::External` MUST declare an `ExternalTxKind`
//!   in `{Genesis, TradeGate, WarBond, BondService}` and updates `net_external_flow` so
//!   `sum(internal accounts) == -balance(External) == cumulative_net_external_flow`.
//! - I3 (Non-negative internal balances & location-aware assets): all non-External balances >= 0.
//! - I4 (Zero balance before account closure): `close_account()` fails unless balance == 0.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::types::{
    AccountId, ContractId, ExternalTxKind, ItemKey, LocationId, OwnerId, ShipId, ShipInstance,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Posting {
    pub from: AccountId,
    pub to: AccountId,
    pub amount: Milli,
    pub reason: String,
    pub external_kind: Option<ExternalTxKind>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExternalFlowReport {
    pub month: u32,
    pub genesis_in: Milli,
    pub trade_gate_net: Milli,
    pub war_bond_in: Milli,
    pub bond_service_out: Milli,
    pub net_external_flow: Milli,
    pub internal_money_supply: Milli,
    pub zero_sum_residual: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Ledger {
    /// Genesis is the only funding window for a live simulation.
    #[serde(default)]
    pub sealed_supply: Option<Milli>,
    #[serde(default)]
    pub tax_adjustment: Milli,
    #[serde(default)]
    pub family_services: Milli,
    #[serde(default)]
    pub holdings:super::patrimony::Holdings,
    #[serde(default)]
    pub dynasties:super::dynasty::Registry,
    #[serde(default)]
    pub land: BTreeMap<String,super::land::Rent>,
    #[serde(default)]
    pub poll: BTreeMap<String,Milli>,
    #[serde(default)]
    pub tribute: BTreeMap<String,Milli>,
    #[serde(default)]
    pub exchange: super::exchange::Book,
    #[serde(default)]
    pub banks: BTreeMap<String, super::banking::Bank>,
    #[serde(with = "crate::v2::types::map_as_vec")]
    pub balances: BTreeMap<AccountId, Milli>,
    pub cumulative_external_flow: Milli,
    pub tx_count: u64,
    pub month_genesis: Milli,
    pub month_trade_gate_net: Milli,
    pub month_war_bond_in: Milli,
    pub month_bond_service_out: Milli,
    pub recent_postings: Vec<Posting>,
    pub external_reports: Vec<ExternalFlowReport>,
}

impl Ledger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn balance(&self, acc: &AccountId) -> Milli {
        self.balances.get(acc).copied().unwrap_or(Milli::ZERO)
    }

    /// Atomic validated double-entry transfer between two accounts.
    pub fn transfer(
        &mut self,
        from: AccountId,
        to: AccountId,
        amount: Milli,
        reason: impl Into<String>,
        external_kind: Option<ExternalTxKind>,
    ) -> Result<(), CoreError> {
        if amount.raw() == 0 {
            return Ok(());
        }
        if amount.raw() < 0 {
            return Err(CoreError::InvalidAction("账本转账金额不能为负".into()));
        }
        if from == to {
            return Ok(());
        }

        let touches_external = matches!(from, AccountId::External) || matches!(to, AccountId::External);
        if touches_external && self.sealed_supply.is_some() {
            return Err(CoreError::InvalidAction("开局分配已结束，必须指定有余额的交易对方".into()));
        }
        if touches_external && external_kind.is_none() {
            return Err(CoreError::InvalidAction(
                "涉及 External 对冲户的交易必须声明白名单 ExternalTxKind".into(),
            ));
        }
        if !touches_external && external_kind.is_some() {
            return Err(CoreError::InvalidAction(
                "内部账户间转账不得标记 ExternalTxKind".into(),
            ));
        }

        // Enforce I3: non-External source must have sufficient balance.
        if !matches!(from, AccountId::External) {
            let have = self.balance(&from);
            if have.raw() < amount.raw() {
                return Err(CoreError::InvalidAction(format!(
                    "账户余额不足: {:?} 仅有 {:.2}，需 {:.2}",
                    from,
                    have.to_f64(),
                    amount.to_f64()
                )));
            }
        }

        // Apply atomically using i128 checked arithmetic.
        let from_next = (self.balance(&from).raw() as i128)
            .checked_sub(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本扣款溢出".into()))?;
        let to_next = (self.balance(&to).raw() as i128)
            .checked_add(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本入账溢出".into()))?;

        self.balances.insert(from.clone(), Milli(from_next));
        self.balances.insert(to.clone(), Milli(to_next));

        // Update SFC external flow counters (External -> Internal increases internal M; Internal -> External decreases M).
        if let Some(kind) = external_kind {
            let signed_delta = if matches!(from, AccountId::External) {
                amount
            } else {
                -amount
            };
            self.cumulative_external_flow += signed_delta;
            match kind {
                ExternalTxKind::Genesis => self.month_genesis += signed_delta,
                ExternalTxKind::TradeGate => self.month_trade_gate_net += signed_delta,
                ExternalTxKind::WarBond => self.month_war_bond_in += signed_delta,
                ExternalTxKind::BondService => self.month_bond_service_out += -signed_delta,
            }
        }

        self.tx_count += 1;
        self.recent_postings.push(Posting {
            from,
            to,
            amount,
            reason: reason.into(),
            external_kind,
        });
        if self.recent_postings.len() > 200 {
            let drain = self.recent_postings.len() - 200;
            self.recent_postings.drain(0..drain);
        }
        Ok(())
    }

    /// Execute a multi-posting atomic batch: validates all balances upfront before committing any leg.
    pub fn commit_batch(&mut self, postings: Vec<Posting>) -> Result<(), CoreError> {
        let mut scratch = self.clone();
        for p in postings {
            scratch.transfer(p.from, p.to, p.amount, p.reason, p.external_kind)?;
        }
        *self = scratch;
        Ok(())
    }

    /// Enforce I4: an account may only be closed once its balance is strictly zero.
    pub fn close_account(&mut self, acc: &AccountId) -> Result<(), CoreError> {
        let bal = self.balance(acc);
        if bal.raw() != 0 {
            return Err(CoreError::InvalidAction(format!(
                "违反 I4：关闭账户 {:?} 前余额必须归零，当前剩余 {:.2}",
                acc,
                bal.to_f64()
            )));
        }
        self.balances.remove(acc);
        Ok(())
    }

    /// Verify I1 (zero-sum), I2 (`M_internal == cumulative_external_flow`), and I3 (non-negative internals).
    pub fn verify_invariants(&self) -> Result<(), CoreError> {
        let mut sum_all: i128 = 0;
        let mut sum_internal: i128 = 0;
        for (acc, &bal) in &self.balances {
            sum_all += bal.raw() as i128;
            if !matches!(acc, AccountId::External) {
                if bal.raw() < 0 {
                    return Err(CoreError::InvalidAction(format!(
                        "违反 I3：内部账户 {:?} 出现负余额 {}",
                        acc, bal.raw()
                    )));
                }
                sum_internal += bal.raw() as i128;
            }
        }
        if self.sealed_supply.is_some_and(|s| i128::from(s.raw()) != sum_internal) {
            return Err(CoreError::InvalidAction("星系货币存量变化".into()));
        }
        if sum_all != 0 {
            return Err(CoreError::InvalidAction(format!(
                "违反 I1：全局复式账本零和残差 = {sum_all}"
            )));
        }
        if sum_internal != self.cumulative_external_flow.raw() as i128 {
            return Err(CoreError::InvalidAction(format!(
                "违反 I2：内部货币总量 {sum_internal} != 累计白名单外部净流入 {}",
                self.cumulative_external_flow.raw()
            )));
        }
        Ok(())
    }

    pub fn flush_month_report(&mut self, month: u32) -> Result<ExternalFlowReport, CoreError> {
        self.verify_invariants()?;
        let sum_internal: i64 = self
            .balances
            .iter()
            .filter(|(a, _)| !matches!(a, AccountId::External))
            .map(|(_, b)| b.raw())
            .sum();
        let report = ExternalFlowReport {
            month,
            genesis_in: self.month_genesis,
            trade_gate_net: self.month_trade_gate_net,
            war_bond_in: self.month_war_bond_in,
            bond_service_out: self.month_bond_service_out,
            net_external_flow: self.month_genesis
                + self.month_trade_gate_net
                + self.month_war_bond_in
                - self.month_bond_service_out,
            internal_money_supply: Milli(sum_internal),
            zero_sum_residual: 0,
        };
        self.month_genesis = Milli::ZERO;
        self.month_trade_gate_net = Milli::ZERO;
        self.month_war_bond_in = Milli::ZERO;
        self.month_bond_service_out = Milli::ZERO;
        self.external_reports.push(report.clone());
        if self.external_reports.len() > 60 {
            let drain = self.external_reports.len() - 60;
            self.external_reports.drain(0..drain);
        }
        Ok(report)
    }
}

// ============================= Location-Aware AssetRegistry =============================

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct StockKey {
    pub owner: OwnerId,
    pub location: LocationId,
    pub item: ItemKey,
    /// Optional contract lien (prevents diverting advance-funded procurement materials).
    pub lien: Option<ContractId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AssetRegistry {
    #[serde(with = "crate::v2::types::map_as_vec")]
    pub stocks: BTreeMap<StockKey, Milli>,
    pub ships: BTreeMap<ShipId, ShipInstance>,
}

impl AssetRegistry {
    pub fn stock(&self, owner: &OwnerId, loc: &LocationId, item: &ItemKey, lien: Option<&ContractId>) -> Milli {
        let key = StockKey {
            owner: owner.clone(),
            location: loc.clone(),
            item: item.clone(),
            lien: lien.cloned(),
        };
        self.stocks.get(&key).copied().unwrap_or(Milli::ZERO)
    }

    pub fn total_owner_stock(&self, owner: &OwnerId, item_id: &str) -> Milli {
        let mut total = Milli::ZERO;
        for (k, &v) in &self.stocks {
            if &k.owner == owner && k.item.item_id == item_id && k.lien.is_none() {
                total += v;
            }
        }
        total
    }

    pub fn add_stock(
        &mut self,
        owner: OwnerId,
        location: LocationId,
        item: ItemKey,
        lien: Option<ContractId>,
        qty: Milli,
    ) -> Result<(), CoreError> {
        if qty.raw() < 0 {
            return Err(CoreError::InvalidAction("库存增量不能为负".into()));
        }
        if qty.raw() == 0 {
            return Ok(());
        }
        let key = StockKey { owner, location, item, lien };
        let entry = self.stocks.entry(key).or_insert(Milli::ZERO);
        *entry += qty;
        Ok(())
    }

    pub fn remove_stock(
        &mut self,
        owner: &OwnerId,
        location: &LocationId,
        item: &ItemKey,
        lien: Option<&ContractId>,
        qty: Milli,
    ) -> Result<(), CoreError> {
        if qty.raw() < 0 {
            return Err(CoreError::InvalidAction("库存扣减量不能为负".into()));
        }
        if qty.raw() == 0 {
            return Ok(());
        }
        let key = StockKey {
            owner: owner.clone(),
            location: location.clone(),
            item: item.clone(),
            lien: lien.cloned(),
        };
        let cur = self.stocks.get(&key).copied().unwrap_or(Milli::ZERO);
        if cur.raw() < qty.raw() {
            return Err(CoreError::InvalidAction(format!(
                "库存不足: {} 在 {:?} 仅有 {:.2}，需 {:.2}",
                item.item_id,
                location,
                cur.to_f64(),
                qty.to_f64()
            )));
        }
        let next = cur - qty;
        if next.raw() == 0 {
            self.stocks.remove(&key);
        } else {
            self.stocks.insert(key, next);
        }
        Ok(())
    }

    /// Consume `qty` across any unencumbered locations owned by `owner` (preferring `preferred_loc` first).
    pub fn consume_any_location(
        &mut self,
        owner: &OwnerId,
        preferred_loc: &LocationId,
        item: &ItemKey,
        qty: Milli,
    ) -> Result<(), CoreError> {
        if qty.raw() <= 0 {
            return Ok(());
        }
        let available = self.total_owner_stock(owner, &item.item_id);
        if available.raw() < qty.raw() {
            return Err(CoreError::InvalidAction(format!(
                "总库存不足: {} 仅有 {:.2}，需 {:.2}",
                item.item_id,
                available.to_f64(),
                qty.to_f64()
            )));
        }
        let mut remaining = qty;
        let pref_have = self.stock(owner, preferred_loc, item, None);
        if pref_have.raw() > 0 {
            let take = pref_have.min(remaining);
            self.remove_stock(owner, preferred_loc, item, None, take)?;
            remaining -= take;
        }
        if remaining.raw() > 0 {
            let keys: Vec<StockKey> = self
                .stocks
                .keys()
                .filter(|k| &k.owner == owner && &k.item == item && k.lien.is_none())
                .cloned()
                .collect();
            for k in keys {
                if remaining.raw() == 0 {
                    break;
                }
                let have = self.stocks.get(&k).copied().unwrap_or(Milli::ZERO);
                let take = have.min(remaining);
                self.remove_stock(&k.owner, &k.location, &k.item, None, take)?;
                remaining -= take;
            }
        }
        Ok(())
    }

    pub fn transfer_stock(
        &mut self,
        from_owner: &OwnerId,
        from_loc: &LocationId,
        from_lien: Option<&ContractId>,
        to_owner: OwnerId,
        to_loc: LocationId,
        to_lien: Option<ContractId>,
        item: &ItemKey,
        qty: Milli,
    ) -> Result<(), CoreError> {
        self.remove_stock(from_owner, from_loc, item, from_lien, qty)?;
        self.add_stock(to_owner, to_loc, item.clone(), to_lien, qty)
    }

    /// Release all liened materials of `contract_id` to `recipient` upon default liquidation.
    pub fn liquidate_lien(
        &mut self,
        contract_id: &ContractId,
        new_owner: OwnerId,
        target_loc: LocationId,
    ) -> u32 {
        let keys: Vec<(StockKey, Milli)> = self
            .stocks
            .iter()
            .filter(|(k, _)| k.lien.as_ref() == Some(contract_id))
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        let count = keys.len() as u32;
        for (k, qty) in keys {
            self.stocks.remove(&k);
            let _ = self.add_stock(new_owner.clone(), target_loc.clone(), k.item, None, qty);
        }
        count
    }

    pub fn register_ship(&mut self, ship: ShipInstance) -> Result<(), CoreError> {
        if self.ships.contains_key(&ship.id) {
            return Err(CoreError::InvalidAction(format!("舰船 ID 重复: {}", ship.id)));
        }
        self.ships.insert(ship.id.clone(), ship);
        Ok(())
    }

    pub fn transfer_ship_owner(&mut self, ship_id: &str, new_owner: OwnerId) -> Result<(), CoreError> {
        let s = self
            .ships
            .get_mut(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        s.owner = new_owner;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::types::{DetRng, EscrowSubAccount};

    #[test]
    fn ledger_100k_random_transactions_preserve_sfc_invariants() {
        let mut ledger = Ledger::new();
        let accounts = [
            AccountId::Polity("empire_0".into()),
            AccountId::Corp("corp_0".into()),
            AccountId::NpcEco("npc_1".into()),
            AccountId::Households("empire_0".into()),
            AccountId::NobleHouse("house_1".into()),
            AccountId::GovernorEstate("gov_1".into()),
            AccountId::Escrow {
                contract_id: "ctr_1".into(),
                sub: EscrowSubAccount::Advance,
            },
        ];
        // Genesis injection
        for acc in &accounts[0..5] {
            ledger
                .transfer(
                    AccountId::External,
                    acc.clone(),
                    Milli::from_int(10_000),
                    "genesis",
                    Some(ExternalTxKind::Genesis),
                )
                .unwrap();
        }
        ledger.verify_invariants().unwrap();

        // Reject unwhitelisted External transfer!
        assert!(ledger
            .transfer(AccountId::External, accounts[0].clone(), Milli::from_int(50), "bad", None)
            .is_err());

        let mut rng = DetRng::from_parts("ledger_stress", "tx", 1);
        for _ in 0..100_000 {
            let from_idx = (rng.next_u64() as usize) % accounts.len();
            let to_idx = (rng.next_u64() as usize) % accounts.len();
            let amt = Milli(rng.range_i64(1, 50_000));
            let _ = ledger.transfer(
                accounts[from_idx].clone(),
                accounts[to_idx].clone(),
                amt,
                "stress",
                None,
            );
        }
        ledger.verify_invariants().unwrap();

        // Drain GovernorEstate to 0 and verify I4 close rule.
        let bal = ledger.balance(&accounts[5]);
        if bal.raw() > 0 {
            assert!(ledger.close_account(&accounts[5]).is_err());
            ledger
                .transfer(accounts[5].clone(), accounts[3].clone(), bal, "closeout", None)
                .unwrap();
        }
        ledger.close_account(&accounts[5]).unwrap();
        ledger.verify_invariants().unwrap();
    }
}

/// Integer thousandths. Only the portion above each threshold pays the next rate.
pub fn bracket_tax(profit: Milli) -> Milli {
    let p = i128::from(profit.raw().max(0));
    Milli(((5*p + 10*(p-100_000).max(0) + 10*(p-500_000).max(0))/100) as i64)
}

/// Close the player realm's direct firms and unlanded families after ordinary
/// settlement. Honor explicit sector policies. Never draw more cash than available.
pub fn settle_direct_policy(w: &mut super::types::WorldV2) -> Result<(), CoreError> {
    use super::types::{ColonizationStage,PlanetGovernance};
    let pid=&w.player_polity_id;
    let treasury=AccountId::Polity(pid.clone());
    let households=AccountId::Households(pid.clone());
    let mut firms=BTreeMap::new();
    for (id,p) in &w.galaxy.planets {
        if p.owner_polity.as_ref()!=Some(pid) || p.stage!=ColonizationStage::Operational
            || !matches!(w.governance.planets.get(id).map(|r|&r.governance),Some(PlanetGovernance::DirectRule)) {continue}
        for (sec,f) in &p.dev.firms {
            if (!p.tax.use_empire_default && p.tax.sector_tax_overrides.contains_key(sec))
                || super::planetary::effective_sector_tax_bp(w,pid,p,*sec)!=sec.default_tax_bp() {continue}
            firms.insert(f.id.clone(),(id.clone(),*sec));
        }
    }
    let mut delta=Milli::ZERO;
    for (fid,(id,sec)) in firms {
        let acc=AccountId::DomesticFirm(fid);
        let pl=w.galaxy.planets.get_mut(&id).unwrap();
        let f=pl.dev.firms.get_mut(&sec).unwrap();
        let cash=w.ledger.balance(&acc);
        let diff=bracket_tax(f.last_gross_profit)-f.last_tax_paid;
        let (from,to,change)=if diff.raw()>=0 {
            (acc.clone(),treasury.clone(),diff.min(cash))
        } else {
            (treasury.clone(),acc.clone(),-((-diff).min(w.ledger.balance(&treasury))))
        };
        w.ledger.transfer(from,to,Milli(change.raw().abs()),"直辖企业累进税差额",None)?;
        f.last_tax_paid+=change;
        f.last_net_profit=f.last_gross_profit-f.last_tax_paid;
        f.cash=w.ledger.balance(&acc);
        pl.dev.economy.corporate_tax_total+=change;
        delta+=change;
    }
    if let Some(pol)=w.polities.get_mut(pid){
        pol.last_domestic_corp_tax+=delta;
        pol.last_monthly_tax_revenue+=delta;
    }
    let mut services=Milli::ZERO;
    for id in w.ledger.exchange.families.keys().cloned().collect::<Vec<_>>() {
        let account=AccountId::NobleHouse(id);
        let amount=Milli((w.ledger.balance(&account).raw()-500_000).max(0)/100);
        w.ledger.transfer(account,households.clone(),amount,"家族雇佣与服务",None)?;
        services+=amount;
    }
    w.ledger.tax_adjustment=delta;
    w.ledger.family_services=services;
    Ok(())
}
