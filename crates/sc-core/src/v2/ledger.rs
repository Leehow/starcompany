//! SFC Closed Double-Entry Ledger & Location-Aware AssetRegistry.
//!
//! Hard invariants enforced on every commit:
//! - I1 (Zero-sum): `sum(all accounts including External) == 0` in `i128`.
//! - I2 (External whitelist): any posting touching `AccountId::External` MUST declare an `ExternalTxKind`
//!   in `{Genesis, TradeGate, WarBond, BondService}` and updates `net_external_flow` so
//!   `sum(internal accounts) == -balance(External) == cumulative_net_external_flow`.
//! - I3 (Non-negative internal balances & location-aware assets): all non-External balances >= 0.
//! - I4 (Zero balance before account closure): `close_account()` fails unless balance == 0.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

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

/// Transient non-serialized index of active / waiting-job `MaterialPurchaseOrder` IDs on `Ledger`.
/// Automatically rebuilds whenever `ids.is_none()` (first tick / after deserialization) or
/// `synced_len != material_orders.len()` (if external code mutated `material_orders` directly).
#[derive(Debug, Clone, Default)]
pub struct ActivePoIndexCache {
    pub ids: Option<BTreeSet<String>>,
    pub synced_len: usize,
}

impl PartialEq for ActivePoIndexCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ActivePoIndexCache {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub(super) work_funds: BTreeMap<String, super::work_orders::WorkFund>,
    #[serde(default)]
    pub(super) reserved_inputs: BTreeMap<String, super::vic3_economy::ReservedInputs>,
    /// Older saves held purchase funds in escrow until construction milestones.
    #[serde(default)]
    pub(super) orders_paid_upfront: bool,
    #[serde(default)]
    pub yard_batches: BTreeMap<String,(u64,Milli)>,
    #[serde(default)]
    pub material_orders: BTreeMap<String, crate::v2::types::MaterialPurchaseOrder>,
    #[serde(skip)]
    pub active_po_cache: ActivePoIndexCache,
    #[serde(default)]
    pub material_gaps: BTreeMap<String, crate::v2::types::MaterialGapNotice>,
    #[serde(default)]
    pub corp_loss_carryforward: BTreeMap<String, Milli>,
    #[serde(default)]
    pub industry: BTreeMap<String,super::industrial_orders::Book>,
    #[serde(default)]
    pub offers: BTreeMap<String, Milli>,
    // Genesis is the only funding boundary. Old saves bind on first command/day.
    #[serde(default)]
    sealed_money: Option<Milli>,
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
    pub demos: BTreeMap<String,super::catalog::Demo>,
    #[serde(default)]
    pub demo_trials: BTreeMap<String,u64>,
    #[serde(default)]
    pub mobilization: BTreeMap<String, super::mobilization::Book>,
    #[serde(default)]
    pub banks: BTreeMap<String, super::banking::Bank>,
    #[serde(default)]
    pub wars: BTreeMap<String, super::types::WarRecord>,
    #[serde(default)]
    pub vassals: BTreeMap<String, super::types::VassalAgreement>,
    #[serde(with = "crate::v2::types::map_as_vec")]
    pub balances: BTreeMap<AccountId, Milli>,
    pub cumulative_external_flow: Milli,
    pub tx_count: u64,
    pub month_genesis: Milli,
    pub month_trade_gate_net: Milli,
    pub month_war_bond_in: Milli,
    pub month_bond_service_out: Milli,
    pub recent_postings: VecDeque<Posting>,
    pub external_reports: Vec<ExternalFlowReport>,
}

/// Render amounts in diagnostics without converting the ledger balance to a float.
pub(super) fn fmt_amount(value: Milli, digits: u32) -> String {
    let scale = 10_u64.pow(digits);
    let divisor = 1_000 / scale;
    let units = (value.raw().unsigned_abs() + divisor / 2) / divisor;
    let sign = if value.raw() < 0 { "-" } else { "" };
    format!("{sign}{}.{:0width$}", units / scale, units % scale, width = digits as usize)
}

impl Ledger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a `MaterialPurchaseOrder` while keeping the transient `active_po_cache` synchronized.
    pub fn insert_material_order(
        &mut self,
        id: String,
        po: crate::v2::types::MaterialPurchaseOrder,
    ) -> Option<crate::v2::types::MaterialPurchaseOrder> {
        let prev = self.material_orders.insert(id.clone(), po);
        if let Some(ref mut set) = self.active_po_cache.ids {
            let expected_prev_len = self
                .material_orders
                .len()
                .saturating_sub(usize::from(prev.is_none()));
            if self.active_po_cache.synced_len == expected_prev_len {
                set.insert(id);
                self.active_po_cache.synced_len = self.material_orders.len();
            } else {
                // Cache was already out of sync from an external direct mutation; force full rebuild.
                self.active_po_cache.ids = None;
                self.active_po_cache.synced_len = 0;
            }
        }
        prev
    }

    pub(super) fn seal(&mut self) {
        self.sealed_money.get_or_insert(self.cumulative_external_flow);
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
        if touches_external && self.sealed_money.is_some() {
            return Err(CoreError::InvalidAction("开局结算完成，交易必须有内部付款方和收款方".into()));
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

        // Enforce I3: non-External source must have sufficient balance (single lookup per leg).
        let from_cur = self.balance(&from);
        if !matches!(from, AccountId::External) && from_cur.raw() < amount.raw() {
            let acc_label = match &from {
                AccountId::Polity(_) => "皇家国库",
                AccountId::Corp(_) => "公司账户",
                AccountId::Households(_) => "民间居民资金池",
                AccountId::NobleHouse(_) => "贵族家族金库",
                AccountId::DomesticFirm(_) | AccountId::DomesticCorpPool(_) => "国内企业账户",
                AccountId::LocalAdmin(_) | AccountId::GovernorEstate(_) => "地方行政金库",
                AccountId::Bank(_) => "星区国家银行",
                AccountId::Escrow { .. } => "托管账户",
                AccountId::External => "外部账户",
                _ => "相关账户",
            };
            return Err(CoreError::InvalidAction(format!(
                "{acc_label}余额不足：当前仅有 {}，需 {}",
                fmt_amount(from_cur, 2),
                fmt_amount(amount, 2)
            )));
        }

        // Apply atomically using i128 checked arithmetic.
        let from_next = (from_cur.raw() as i128)
            .checked_sub(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本扣款溢出".into()))?;
        let to_cur = self.balance(&to);
        let to_next = (to_cur.raw() as i128)
            .checked_add(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本入账溢出".into()))?;

        if let Some(slot) = self.balances.get_mut(&from) {
            *slot = Milli(from_next);
        } else {
            self.balances.insert(from.clone(), Milli(from_next));
        }
        if let Some(slot) = self.balances.get_mut(&to) {
            *slot = Milli(to_next);
        } else {
            self.balances.insert(to.clone(), Milli(to_next));
        }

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
        if self.recent_postings.len() >= 200 {
            self.recent_postings.pop_front();
        }
        self.recent_postings.push_back(Posting {
            from,
            to,
            amount,
            reason: reason.into(),
            external_kind,
        });
        Ok(())
    }

    /// Bulk-commit a pre-validated internal (non-External) balance overlay and posting log,
    /// 100% bit-exact equivalent to replaying `self.transfer(from, to, amt, reason, None)` for
    /// every entry in `postings`, without repeating `BTreeMap` lookups or allocating `String`
    /// reasons for postings dropped past the 200-entry `recent_postings` ring buffer.
    pub(in crate::v2) fn apply_prevalidated_overlay_and_postings(
        &mut self,
        bal_overlay: BTreeMap<AccountId, Milli>,
        postings: Vec<(AccountId, AccountId, Milli, &'static str)>,
    ) -> Result<(), CoreError> {
        const RECENT_POSTINGS_CAP: usize = 200;

        for (acc, bal) in &bal_overlay {
            if matches!(acc, AccountId::External) {
                return Err(CoreError::InvalidAction(
                    "预校验内部批量过账不得涉及 External 账户".into(),
                ));
            }
            if bal.raw() < 0 {
                return Err(CoreError::InvalidAction(format!(
                    "预校验内部批量过账余额不能为负: {:?} -> {}",
                    acc,
                    fmt_amount(*bal, 2)
                )));
            }
        }

        let mut old_sum: i128 = 0;
        let mut new_sum: i128 = 0;
        for (acc, bal) in &bal_overlay {
            old_sum += self.balance(acc).raw() as i128;
            new_sum += bal.raw() as i128;
        }
        if old_sum != new_sum {
            let details: Vec<String> = bal_overlay
                .iter()
                .map(|(acc, bal)| {
                    format!(
                        "{acc:?}:cur={}->ov={}",
                        self.balance(acc).raw(),
                        bal.raw()
                    )
                })
                .collect();
            return Err(CoreError::InvalidAction(format!(
                "预校验内部批量过账破坏零和守恒: old_sum={old_sum}, new_sum={new_sum}, diff={}, accounts=[{}]",
                new_sum - old_sum,
                details.join(", ")
            )));
        }

        #[cfg(debug_assertions)]
        {
            for (from, to, amt, _) in &postings {
                debug_assert!(
                    amt.raw() > 0
                        && from != to
                        && !matches!(from, AccountId::External)
                        && !matches!(to, AccountId::External),
                    "prevalidated postings must be positive internal transfers between distinct accounts"
                );
            }
        }

        for (acc, bal) in bal_overlay {
            self.balances.insert(acc, bal);
        }

        let n = postings.len();
        if n == 0 {
            return Ok(());
        }
        self.tx_count = self.tx_count.saturating_add(n as u64);

        if n >= RECENT_POSTINGS_CAP {
            self.recent_postings.clear();
            for (from, to, amount, reason) in postings.into_iter().skip(n - RECENT_POSTINGS_CAP) {
                self.recent_postings.push_back(Posting {
                    from,
                    to,
                    amount,
                    reason: String::from(reason),
                    external_kind: None,
                });
            }
        } else {
            while self.recent_postings.len() + n > RECENT_POSTINGS_CAP {
                self.recent_postings.pop_front();
            }
            for (from, to, amount, reason) in postings {
                self.recent_postings.push_back(Posting {
                    from,
                    to,
                    amount,
                    reason: String::from(reason),
                    external_kind: None,
                });
            }
        }
        Ok(())
    }

    /// Execute a multi-posting atomic batch: validates all balances upfront before committing any leg
    /// using a lightweight touched-account overlay (zero full-ledger clone).
    pub fn commit_batch(&mut self, postings: Vec<Posting>) -> Result<(), CoreError> {
        if postings.is_empty() {
            return Ok(());
        }
        let mut overlay: BTreeMap<AccountId, i64> = BTreeMap::new();
        for p in &postings {
            if p.amount.raw() == 0 {
                continue;
            }
            if p.amount.raw() < 0 {
                return Err(CoreError::InvalidAction("账本转账金额不能为负".into()));
            }
            if p.from == p.to {
                continue;
            }
            let touches_external =
                matches!(p.from, AccountId::External) || matches!(p.to, AccountId::External);
            if touches_external && self.sealed_money.is_some() {
                return Err(CoreError::InvalidAction(
                    "开局结算完成，交易必须有内部付款方和收款方".into(),
                ));
            }
            if touches_external && p.external_kind.is_none() {
                return Err(CoreError::InvalidAction(
                    "涉及 External 对冲户的交易必须声明白名单 ExternalTxKind".into(),
                ));
            }
            if !touches_external && p.external_kind.is_some() {
                return Err(CoreError::InvalidAction(
                    "内部账户间转账不得标记 ExternalTxKind".into(),
                ));
            }
            let from_have = overlay
                .get(&p.from)
                .copied()
                .unwrap_or_else(|| self.balance(&p.from).raw());
            if !matches!(p.from, AccountId::External) && from_have < p.amount.raw() {
                let acc_label = match &p.from {
                    AccountId::Polity(_) => "皇家国库",
                    AccountId::Corp(_) => "公司账户",
                    AccountId::Households(_) => "民间居民资金池",
                    AccountId::NobleHouse(_) => "贵族家族金库",
                    AccountId::DomesticFirm(_) | AccountId::DomesticCorpPool(_) => "国内企业账户",
                    AccountId::LocalAdmin(_) | AccountId::GovernorEstate(_) => "地方行政金库",
                    AccountId::Bank(_) => "星区国家银行",
                    AccountId::Escrow { .. } => "托管账户",
                    AccountId::External => "外部账户",
                    _ => "相关账户",
                };
                return Err(CoreError::InvalidAction(format!(
                    "{acc_label}余额不足：当前仅有 {}，需 {}",
                    fmt_amount(Milli(from_have), 2),
                    fmt_amount(p.amount, 2)
                )));
            }
            let from_next = (from_have as i128)
                .checked_sub(p.amount.raw() as i128)
                .and_then(|v| i64::try_from(v).ok())
                .ok_or_else(|| CoreError::InvalidAction("账本扣款溢出".into()))?;
            overlay.insert(p.from.clone(), from_next);

            let to_have = overlay
                .get(&p.to)
                .copied()
                .unwrap_or_else(|| self.balance(&p.to).raw());
            let to_next = (to_have as i128)
                .checked_add(p.amount.raw() as i128)
                .and_then(|v| i64::try_from(v).ok())
                .ok_or_else(|| CoreError::InvalidAction("账本入账溢出".into()))?;
            overlay.insert(p.to.clone(), to_next);
        }

        for p in postings {
            self.transfer(p.from, p.to, p.amount, p.reason, p.external_kind)?;
        }
        Ok(())
    }

    /// Enforce I4: an account may only be closed once its balance is strictly zero.
    pub fn close_account(&mut self, acc: &AccountId) -> Result<(), CoreError> {
        let bal = self.balance(acc);
        if bal.raw() != 0 {
            return Err(CoreError::InvalidAction(format!(
                "违反 I4：关闭账户 {:?} 前余额必须归零，当前剩余 {}",
                acc,
                fmt_amount(bal, 2)
            )));
        }
        self.balances.remove(acc);
        Ok(())
    }

    /// Verify I1 (zero-sum), I2 (`M_internal == cumulative_external_flow`), and I3 (non-negative internals).
    pub fn verify_invariants(&self) -> Result<(), CoreError> {
        for (id, fund) in &self.work_funds {
            if self.balance(&super::work_orders::account(id)) != fund.amount {
                return Err(CoreError::InvalidAction(format!("工单 {id} 托管余额与预付款不符")));
            }
        }
        if self.sealed_money.is_some_and(|initial| initial != self.cumulative_external_flow) {
            return Err(CoreError::InvalidAction("内部货币总额已偏离开局余额".into()));
        }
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
    // Historical acquisition cost by owner, location, commodity and pledge.
    // This is a valuation memo: cash and monthly purchases were booked on receipt.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    stock_costs: BTreeMap<StockKey, Milli>,
    pub ships: BTreeMap<ShipId, ShipInstance>,
    // --- [lego-ship-architect] ---
    #[serde(default)]
    pub ship_fitouts: BTreeMap<ShipId, BTreeMap<u8, crate::v2::ship_blocks::FitOutKind>>,
    #[serde(default)]
    pub ship_block_layouts: BTreeMap<ShipId, crate::v2::ship_blocks::MacroBlockLayout>,
    #[serde(default)]
    pub ship_block_evals: BTreeMap<ShipId, crate::v2::ship_blocks::MacroBlockEvaluation>,
    // --- [phase0-clock-ledger] ---
    #[serde(default)]
    pub ship_cohorts: BTreeMap<ShipId, Vec<crate::v2::ship_cohorts::ShipOriginCohort>>,
    // --- [phase2-space-city] ---
    #[serde(default)]
    pub space_cities: BTreeMap<ShipId, crate::v2::space_city::ShipSpaceCityState>,
    // --- [p3-boarding-cutaway] ---
    #[serde(default)]
    pub active_boardings: BTreeMap<ShipId, crate::v2::boarding_combat::ShipBoardingCampaign>,
    #[serde(default)]
    pub ship_chronicles: BTreeMap<ShipId, Vec<String>>,
    // --- [p3-damage-limphome] ---
    #[serde(default)]
    pub ship_damage_profiles: BTreeMap<ShipId, crate::v2::regional_combat::ShipRegionalDamageState>,
    #[serde(default)]
    pub fleet_aim_doctrines:
        BTreeMap<crate::v2::types::FleetId, crate::v2::regional_combat::TargetRegionDoctrine>,
    // --- [lifecycle-sla-maintenance] ---
    #[serde(default)]
    pub ship_maintenance:
        BTreeMap<ShipId, crate::v2::types::ShipMaintenanceLedgerRecord>,
    // --- [peacetime-dual-use-ops] ---
    #[serde(default)]
    pub peacetime_ship_ops:
        BTreeMap<ShipId, crate::v2::peacetime_ops::PeacetimeShipOpRecord>,
    // --- [multideck-ship-v2] ---
    #[serde(default)]
    pub blueprint_deck_layouts: BTreeMap<crate::v2::types::BlueprintId, crate::v2::ship::DeckLayout>,
    #[serde(default)]
    pub ship_deck_states: BTreeMap<ShipId, crate::v2::ship::ShipDeckRuntimeState>,
    #[serde(default)]
    pub ship_internal_defenses:
        BTreeMap<ShipId, crate::v2::ship::boarding_graph::ShipInternalDefenseState>,
}

impl AssetRegistry {
    #[inline]
    pub fn has_any_stock_for_owner(&self, owner: &OwnerId) -> bool {
        if self.stocks.is_empty() {
            return false;
        }
        self.stocks.keys().any(|k| &k.owner == owner)
    }

    pub fn stock(&self, owner: &OwnerId, loc: &LocationId, item: &ItemKey, lien: Option<&ContractId>) -> Milli {
        if self.stocks.is_empty() {
            return Milli::ZERO;
        }
        if self.stocks.len() <= 64 {
            for (k, &v) in &self.stocks {
                if &k.owner == owner
                    && &k.location == loc
                    && &k.item == item
                    && k.lien.as_ref() == lien
                {
                    return v;
                }
            }
            return Milli::ZERO;
        }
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
        self.add_costed_stock(owner, location, item, lien, qty, Milli::ZERO)
    }

    pub(super) fn add_costed_stock(
        &mut self,
        owner: OwnerId,
        location: LocationId,
        item: ItemKey,
        lien: Option<ContractId>,
        qty: Milli,
        cost: Milli,
    ) -> Result<(), CoreError> {
        if qty.raw() < 0 || cost < Milli::ZERO || (qty == Milli::ZERO && cost != Milli::ZERO) {
            return Err(CoreError::InvalidAction("库存增量或成本无效".into()));
        }
        if qty.raw() == 0 {
            return Ok(());
        }
        let key = StockKey { owner, location, item, lien };
        if cost > Milli::ZERO {
            *self.stock_costs.entry(key.clone()).or_default() += cost;
        }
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
        self.take_costed_stock(owner, location, item, lien, qty).map(|_| ())
    }

    pub(super) fn take_costed_stock(
        &mut self,
        owner: &OwnerId,
        location: &LocationId,
        item: &ItemKey,
        lien: Option<&ContractId>,
        qty: Milli,
    ) -> Result<Milli, CoreError> {
        if qty.raw() < 0 {
            return Err(CoreError::InvalidAction("库存扣减量不能为负".into()));
        }
        if qty.raw() == 0 {
            return Ok(Milli::ZERO);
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
                "库存不足: {} 在 {:?} 仅有 {}，需 {}",
                item.item_id,
                location,
                fmt_amount(cur, 2),
                fmt_amount(qty, 2)
            )));
        }
        // Moving average; the last withdrawal absorbs any rounding remainder.
        let basis = self.stock_costs.get(&key).copied().unwrap_or_default();
        let consumed = Milli((basis.raw() as i128 * qty.raw() as i128 / cur.raw() as i128) as i64);
        if consumed > Milli::ZERO {
            if consumed == basis {
                self.stock_costs.remove(&key);
            } else {
                self.stock_costs.insert(key.clone(), basis - consumed);
            }
        }
        let next = cur - qty;
        if next.raw() == 0 {
            self.stocks.remove(&key);
        } else {
            self.stocks.insert(key, next);
        }
        Ok(consumed)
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
                "总库存不足: {} 仅有 {}，需 {}",
                item.item_id,
                fmt_amount(available, 2),
                fmt_amount(qty, 2)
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
        let cost = self.take_costed_stock(from_owner, from_loc, item, from_lien, qty)?;
        self.add_costed_stock(to_owner, to_loc, item.clone(), to_lien, qty, cost)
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
            self.stock_costs.remove(&k);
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
    fn stock_basis_survives_save_and_tracks_pledges_and_other_withdrawals() {
        let mut a = AssetRegistry::default();
        let corp = OwnerId::Corp("yard".into());
        let hq = LocationId::System("hq".into());
        let item = ItemKey::resource("alloys");
        let id = "contract".to_owned();
        for cost in [Milli(100), Milli(201)] {
            a.add_costed_stock(corp.clone(), hq.clone(), item.clone(), None, Milli(1500), cost).unwrap();
        }
        a.add_costed_stock(corp.clone(), hq.clone(), item.clone(), Some(id.clone()), Milli(1000), Milli(9)).unwrap();
        let mut snapshot = serde_json::to_value(&a).unwrap();
        let mut a: AssetRegistry = serde_json::from_value(snapshot.clone()).unwrap();
        snapshot.as_object_mut().unwrap().remove("stock_costs");
        let legacy: AssetRegistry = serde_json::from_value(snapshot).unwrap();
        assert!(legacy.stock_costs.is_empty());
        a.consume_any_location(&corp, &hq, &item, Milli(1000)).unwrap();
        a.transfer_stock(&corp, &hq, None, corp.clone(), hq.clone(), Some(id.clone()), &item, Milli(1000)).unwrap();
        assert_eq!(a.take_costed_stock(&corp, &hq, &item, None, Milli(1000)).unwrap(), Milli(101));
        assert_eq!(a.take_costed_stock(&corp, &hq, &item, Some(&id), Milli(1000)).unwrap(), Milli(54));
        assert_eq!(a.liquidate_lien(&id, OwnerId::Polity("crown".into()), hq), 1);
        assert!(a.stock_costs.is_empty());
    }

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

        ledger.seal();
        for kind in [ExternalTxKind::Genesis, ExternalTxKind::TradeGate, ExternalTxKind::WarBond, ExternalTxKind::BondService] {
            for (from, to) in [(AccountId::External, accounts[0].clone()), (accounts[0].clone(), AccountId::External)] {
                assert!(ledger.transfer(from, to, Milli(1), "closed", Some(kind.clone())).is_err());
            }
        }
        assert_eq!(ledger.tx_count, 5);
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

    #[test]
    fn apply_prevalidated_overlay_and_postings_matches_sequential_transfer() {
        let buyer = AccountId::Polity("empire_0".into());
        let seller = AccountId::DomesticFirm("firm_0".into());
        let hauler = AccountId::NpcEco("carrier:empire_0".into());

        for (initial_posts, batch_posts) in [(0usize, 50usize), (180, 50), (150, 200), (195, 600)] {
            let mut seq = Ledger::new();
            seq.transfer(
                AccountId::External,
                buyer.clone(),
                Milli::from_int(1_000_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
            for _ in 0..initial_posts {
                seq.transfer(buyer.clone(), seller.clone(), Milli(10), "seed", None)
                    .unwrap();
            }
            let mut bulk = seq.clone();

            let mut overlay: BTreeMap<AccountId, Milli> = BTreeMap::new();
            let mut postings: Vec<(AccountId, AccountId, Milli, &'static str)> =
                Vec::with_capacity(batch_posts);
            for i in 0..batch_posts {
                let to = if i % 3 == 0 {
                    hauler.clone()
                } else {
                    seller.clone()
                };
                let amt = Milli(100 + (i as i64 % 17));
                let reason = if i % 3 == 0 {
                    "dom_freight_fast"
                } else {
                    "dom_fill_local"
                };
                let f_cur = overlay
                    .get(&buyer)
                    .copied()
                    .unwrap_or_else(|| bulk.balance(&buyer));
                let t_cur = overlay
                    .get(&to)
                    .copied()
                    .unwrap_or_else(|| bulk.balance(&to));
                overlay.insert(buyer.clone(), Milli(f_cur.raw() - amt.raw()));
                overlay.insert(to.clone(), Milli(t_cur.raw() + amt.raw()));
                postings.push((buyer.clone(), to.clone(), amt, reason));
                seq.transfer(buyer.clone(), to, amt, reason, None).unwrap();
            }

            bulk.apply_prevalidated_overlay_and_postings(overlay, postings)
                .unwrap();

            assert_eq!(bulk.balances, seq.balances);
            assert_eq!(bulk.tx_count, seq.tx_count);
            assert_eq!(bulk.recent_postings.len(), seq.recent_postings.len());
            for (bp, sp) in bulk.recent_postings.iter().zip(seq.recent_postings.iter()) {
                assert_eq!(bp.from, sp.from);
                assert_eq!(bp.to, sp.to);
                assert_eq!(bp.amount, sp.amount);
                assert_eq!(bp.reason, sp.reason);
                assert_eq!(bp.external_kind.is_some(), sp.external_kind.is_some());
            }
            bulk.verify_invariants().unwrap();
        }
    }
}
