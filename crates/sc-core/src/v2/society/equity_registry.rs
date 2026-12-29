//! Single Authoritative Residual Equity Registry (`(FirmId, Generation) -> ResidualEquityBook`).
//!
//! Eliminates double-selling between `patrimony.rs` and `CapitalCompact` (`06_final_design.md §3.5`):
//! - Hard Invariant: `local_patrimony_bp + sum(active compact residual_bp) + household_residual_bp == 10_000`.
//! - Total preferred dividend cap across all compact claims on one firm is hard-capped at `<= max_preferred_pool_bp` (`4500 bp` of residual profit `R`).
//! - Loss months pay `0` preferred dividend (no guarantee, no unbounded arrears).
//! - Equity purchase proceeds go strictly to `AccountId::Households(polity_id)` (NEVER double-counted as firm cash).
//! - Safe I4 liquidation: compact expiration/forfeiture NEVER closes a `NobleHouse` or `GovernorEstate`
//!   account that still holds cash or other assets.

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::society::state::{
    resolve_beneficiary_account, CompactBeneficiary, CompactClaim, FirmEquityKey,
    ResidualEquityBook,
};
use crate::v2::types::{AccountId, WorldV2};

pub fn max_preferred_pool_bp(world: &WorldV2) -> u16 {
    world
        .try_luts()
        .and_then(|l| l.rule_at("/society_daily/max_preferred_pool_bp"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_else(|| {
            world
                .data()
                .i64_at(
                    "/society/compact_and_ascension/compact_rules/max_preferred_pool_bp",
                    4_500,
                )
                .clamp(500, 5_000) as u64
        }) as u16
}

/// Synchronize existing `world.ledger.holdings` (`patrimony.rs`) positions into the unified
/// `equity_books` registry so local patrimony and CapitalCompact share ONE residual pool!
pub fn sync_patrimony_into_registry(world: &mut WorldV2, firm_id: &str, generation: u32, planet_id: &str, local_house: Option<&str>, local_bp: u16) {
    let key = FirmEquityKey {
        firm_id: firm_id.to_string(),
        generation,
    };
    let book = world
        .society
        .equity_books
        .entry(key)
        .or_insert_with(|| ResidualEquityBook {
            planet_id: planet_id.to_string(),
            local_patrimony_house: None,
            local_patrimony_bp: 0,
            compact_claims: Vec::new(),
            household_residual_bp: 10_000,
            last_dividend_month: None,
        });
    book.planet_id = planet_id.to_string();
    let compact_bp = book.active_compact_bp() as u16;
    let clamped_local = local_bp.min(10_000u16.saturating_sub(compact_bp));
    book.local_patrimony_house = if clamped_local > 0 {
        local_house.map(str::to_string)
    } else {
        None
    };
    book.local_patrimony_bp = clamped_local;
    book.household_residual_bp = 10_000u16
        .saturating_sub(clamped_local)
        .saturating_sub(compact_bp);
    debug_assert!(book.verify_invariant().is_ok());
}

/// Available household residual bp remaining on `(firm_id, generation)` for new purchases.
pub fn available_household_residual_bp(world: &WorldV2, firm_id: &str, generation: u32) -> u16 {
    let key = FirmEquityKey {
        firm_id: firm_id.to_string(),
        generation,
    };
    world
        .society
        .equity_books
        .get(&key)
        .map(|b| b.household_residual_bp)
        .unwrap_or(10_000)
}

/// Register a new Capital Compact claim atomically against `household_residual_bp` and transfer
/// equity purchase proceeds strictly from buyer -> `AccountId::Households(polity_id)`.
pub fn register_compact_claim(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    firm_id: &str,
    generation: u32,
    claim: CompactClaim,
) -> Result<(), CoreError> {
    let cap_pref = u32::from(max_preferred_pool_bp(world));
    let key = FirmEquityKey {
        firm_id: firm_id.to_string(),
        generation,
    };
    let existing = world
        .society
        .equity_books
        .get(&key)
        .cloned()
        .unwrap_or_else(|| ResidualEquityBook {
            planet_id: planet_id.to_string(),
            ..Default::default()
        });

    if claim.residual_bp == 0 || claim.residual_bp > existing.household_residual_bp {
        return Err(CoreError::InvalidAction(format!(
            "企业 {firm_id} 可受让剩余权益不足（请求 {} bp，剩余 {} bp）",
            claim.residual_bp, existing.household_residual_bp
        )));
    }
    if existing.active_priority_cap_bp() + u32::from(claim.priority_cap_bp) > cap_pref {
        return Err(CoreError::InvalidAction(format!(
            "企业 {firm_id} 优先分红上限超限（上限 {cap_pref} bp）"
        )));
    }

    // Pay equity purchase price strictly to `Households(polity_id)` — NEVER double-counted as firm cash!
    if claim.purchase_price > Milli::ZERO {
        let buyer_acc = resolve_beneficiary_account(world, &claim.beneficiary).ok_or_else(|| {
            CoreError::InvalidAction("首都契约受益人账户无效或已离任".into())
        })?;
        if world.ledger.balance(&buyer_acc) < claim.purchase_price {
            return Err(CoreError::InvalidAction("受益人现金不足以认购首都优先股权".into()));
        }
        world.ledger.transfer(
            buyer_acc,
            AccountId::Households(polity_id.to_string()),
            claim.purchase_price,
            format!("首都特许契约受让居民剩余股权 {firm_id}"),
            None,
        )?;
    }

    let book = world
        .society
        .equity_books
        .entry(key)
        .or_insert_with(|| ResidualEquityBook {
            planet_id: planet_id.to_string(),
            ..Default::default()
        });
    book.planet_id = planet_id.to_string();
    book.household_residual_bp = book.household_residual_bp.saturating_sub(claim.residual_bp);
    book.compact_claims.push(claim);
    if let Err(msg) = book.verify_invariant() {
        return Err(CoreError::InvalidAction(msg));
    }
    Ok(())
}

/// Forfeit all Capital Compact claims belonging to a revolting/defecting beneficiary.
/// Reverts shares cleanly back to `household_residual_bp` (ready for re-allocation) without touching unrelated accounts.
pub fn forfeit_beneficiary_claims(world: &mut WorldV2, beneficiary: &CompactBeneficiary) -> u32 {
    let mut forfeited_count = 0u32;
    for book in world.society.equity_books.values_mut() {
        for claim in &mut book.compact_claims {
            if !claim.forfeited && &claim.beneficiary == beneficiary {
                claim.forfeited = true;
                claim.sweetener_months_left = 0;
                book.household_residual_bp =
                    book.household_residual_bp.saturating_add(claim.residual_bp);
                forfeited_count += 1;
            }
        }
        debug_assert!(book.verify_invariant().is_ok());
    }
    forfeited_count
}

/// Expire / terminate all claims for `compact_id` cleanly (safe I4: never closes accounts with remaining assets!).
pub fn terminate_compact_claims(world: &mut WorldV2, compact_id: &str) -> u32 {
    let mut cleared = 0u32;
    for book in world.society.equity_books.values_mut() {
        for claim in &mut book.compact_claims {
            if !claim.forfeited && claim.compact_id == compact_id {
                claim.forfeited = true;
                claim.sweetener_months_left = 0;
                book.household_residual_bp =
                    book.household_residual_bp.saturating_add(claim.residual_bp);
                cleared += 1;
            }
        }
        book.compact_claims.retain(|c| !c.forfeited);
        debug_assert!(book.verify_invariant().is_ok());
    }
    cleared
}

/// Single authoritative residual-dividend payout called from `corporate_market::settle_post_tax_dividends_capex_and_ma`
/// AFTER `Corp` and parent-firm stakes have been paid.
///
/// Distribution order from residual distributable profit `R = residual_amount`:
/// 1. Compact preferred pool (capped strictly at `<= max_preferred_pool_bp` of `R`; proportional integer split if capped; `0` on loss months).
/// 2. Remaining amount returned to caller (which pays `patrimony::pay` & `Households` as before — zero double-counting!).
pub fn settle_compact_preferred_dividends(
    world: &mut WorldV2,
    firm_id: &str,
    generation: u32,
    residual_amount: Milli,
) -> Result<Milli, CoreError> {
    if residual_amount.raw() <= 0 {
        return Ok(residual_amount);
    }
    let key = FirmEquityKey {
        firm_id: firm_id.to_string(),
        generation,
    };
    let month = world.clock.month_index();
    let Some(book_snap) = world.society.equity_books.get(&key).cloned() else {
        return Ok(residual_amount);
    };
    if book_snap.last_dividend_month == Some(month) {
        return Ok(residual_amount);
    }

    let payer = AccountId::DomesticFirm(firm_id.to_string());
    let avail = world.ledger.balance(&payer).min(residual_amount);
    if avail.raw() <= 0 {
        return Ok(residual_amount);
    }

    // Collect valid active claims with resolved live beneficiary accounts.
    let mut active_entries: Vec<(usize, AccountId, u16)> = Vec::new();
    let mut sum_priority_bp = 0u64;
    for (idx, claim) in book_snap.compact_claims.iter().enumerate() {
        if claim.forfeited || month > claim.expiry_month || claim.priority_cap_bp == 0 {
            continue;
        }
        if let Some(acc) = resolve_beneficiary_account(world, &claim.beneficiary) {
            active_entries.push((idx, acc, claim.priority_cap_bp));
            sum_priority_bp += u64::from(claim.priority_cap_bp);
        }
    }
    if active_entries.is_empty() || sum_priority_bp == 0 {
        return Ok(residual_amount);
    }

    let cap_bp = u64::from(max_preferred_pool_bp(world));
    let eff_pool_bp = sum_priority_bp.min(cap_bp);
    let total_pool_milli =
        ((i128::from(avail.raw()) * i128::from(eff_pool_bp)) / 10_000) as i64;
    if total_pool_milli <= 0 {
        return Ok(residual_amount);
    }

    let mut paid_total = 0i64;
    let mut per_claim_paid: Vec<(usize, Milli)> = Vec::with_capacity(active_entries.len());
    for (idx, acc, cap) in active_entries {
        let share = ((i128::from(total_pool_milli) * i128::from(cap)) / i128::from(sum_priority_bp))
            as i64;
        let clamped = share.min(total_pool_milli.saturating_sub(paid_total));
        if clamped > 0 {
            world.ledger.transfer(
                payer.clone(),
                acc,
                Milli(clamped),
                format!("首都特许优先股分红 {firm_id}"),
                None,
            )?;
            paid_total += clamped;
            per_claim_paid.push((idx, Milli(clamped)));
        }
    }

    if let Some(book) = world.society.equity_books.get_mut(&key) {
        book.last_dividend_month = Some(month);
        for (idx, amt) in per_claim_paid {
            if let Some(c) = book.compact_claims.get_mut(idx) {
                c.last_dividend_paid = amt;
            }
        }
    }

    Ok(Milli((residual_amount.raw() - paid_total).max(0)))
}

// ============================= Phase 2: Atomic Ore-for-Equity, Buyout & Bankruptcy Waterfall =============================

/// Verified physical ore delivery receipt from an outer fief / producer (`06_final_design.md` §2.3, B2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryReceipt {
    pub consortium_id: String,
    pub batch_id: String,
    pub supplier: CompactBeneficiary,
    pub source_planet_id: String,
    pub target_firm_id: String,
    pub firm_generation: u32,
    pub nominal_ore_milli: i64,
    pub verified_ore_milli: i64,
    pub ghost_leakage_milli: i64,
    pub freight_cost_mcr: i64,
    pub equity_earned_bp: u16,
    pub priority_cap_bp: u16,
    pub expiry_month: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BankruptcyWaterfallOutcome {
    pub paid_wages_mcr: i64,
    pub paid_secured_debt_mcr: i64,
    pub paid_tax_mcr: i64,
    pub paid_preferred_mcr: i64,
    pub paid_common_mcr: i64,
    pub claims_extinguished: u32,
}

/// Atomic `DeliveryReceipt -> EquityPurchaseAuthorization -> CompactClaim` settlement on `equity_registry`:
/// - Strictly idempotent by `(consortium_id, batch_id)` (replay is a zero-side-effect no-op!).
/// - Enforces hard `sum(all_shares) <= 10_000 bp` & `<= max_preferred_pool_bp` & `<= max_total_consortium_equity_bp_per_firm`
///   coexisting cleanly with MegaCorp's 40% M&A stake on the same firm!
/// - Moves physical `minerals` stock if available in source market/firm without fabricating resources or money.
/// Returns `Ok(actual_equity_granted_bp)`.
pub fn execute_atomic_ore_for_equity_receipt(
    world: &mut WorldV2,
    polity_id: &str,
    cap_planet_id: &str,
    receipt: &DeliveryReceipt,
) -> Result<u16, CoreError> {
    let idem_key = format!("{}::{}", receipt.consortium_id, receipt.batch_id);
    if world.society.settled_consortium_batches.contains(&idem_key) {
        return Ok(0);
    }

    let key = FirmEquityKey {
        firm_id: receipt.target_firm_id.clone(),
        generation: receipt.firm_generation,
    };
    let max_pref_pool = u32::from(max_preferred_pool_bp(world));
    let max_consortium_firm_bp = world
        .data()
        .i64_at(
            "/society/institutional_engineering/consortium_rules/max_total_consortium_equity_bp_per_firm",
            3_500,
        )
        .clamp(500, 5_000) as u32;

    // Ensure book exists with valid residual invariant
    let (avail_hh_bp, cur_compact_bp, cur_priority_bp) = {
        let book = world
            .society
            .equity_books
            .entry(key.clone())
            .or_insert_with(|| ResidualEquityBook {
                planet_id: cap_planet_id.to_string(),
                ..Default::default()
            });
        book.planet_id = cap_planet_id.to_string();
        (
            u32::from(book.household_residual_bp),
            book.active_compact_bp(),
            book.active_priority_cap_bp(),
        )
    };

    let room_firm = max_consortium_firm_bp.saturating_sub(cur_compact_bp);
    let room_pref = max_pref_pool.saturating_sub(cur_priority_bp);
    let grant_res_bp = u32::from(receipt.equity_earned_bp)
        .min(avail_hh_bp)
        .min(room_firm) as u16;
    let grant_pri_bp = u32::from(receipt.priority_cap_bp)
        .min(u32::from(grant_res_bp))
        .min(room_pref) as u16;

    // Physical mineral transfer FIRST from outer planet mining firm output (and then outer system market stock)
    // into capital refinery / capital system market (100% conserved, zero fabrication!)
    let mut taken = 0i64;
    if receipt.verified_ore_milli > 0 {
        let mut firm_taken = 0i64;
        if let Some(src_pl) = world.galaxy.planets.get_mut(&receipt.source_planet_id) {
            for firm in src_pl.dev.firms.values_mut() {
                if let Some(q) = firm.output_inventory.get_mut("minerals") {
                    let take = q.raw().max(0).min(receipt.verified_ore_milli - firm_taken);
                    if take > 0 {
                        *q = Milli(q.raw() - take);
                        firm_taken += take;
                    }
                }
                if firm_taken >= receipt.verified_ore_milli {
                    break;
                }
            }
        }
        if firm_taken > 0 {
            if let Some(cap_pl) = world.galaxy.planets.get_mut(cap_planet_id) {
                if let Some(dst_firm) = cap_pl
                    .dev
                    .firms
                    .values_mut()
                    .find(|f| f.id == receipt.target_firm_id)
                {
                    let slot = dst_firm
                        .output_inventory
                        .entry("minerals".to_string())
                        .or_insert(Milli::ZERO);
                    *slot = Milli(slot.raw().saturating_add(firm_taken));
                }
            }
            taken += firm_taken;
        }
        // Remaining verified physical ore drawn from outer system market stock -> capital system market
        let rem_need = receipt.verified_ore_milli - taken;
        if rem_need > 0 {
            let src_sys = world
                .galaxy
                .planets
                .get(&receipt.source_planet_id)
                .map(|p| p.system_id.clone());
            let cap_sys = world
                .galaxy
                .planets
                .get(cap_planet_id)
                .map(|p| p.system_id.clone());
            if let (Some(ss), Some(cs)) = (src_sys, cap_sys) {
                if ss != cs {
                    let mkt = crate::v2::types::OwnerId::Market(polity_id.to_string());
                    let src_loc = crate::v2::types::LocationId::System(ss);
                    let dst_loc = crate::v2::types::LocationId::System(cs);
                    let ore_item = crate::v2::types::ItemKey::resource("minerals");
                    let avail = world.assets.stock(&mkt, &src_loc, &ore_item, None).raw().max(0);
                    let move_amt = rem_need.min(avail);
                    if move_amt > 0
                        && world
                            .assets
                            .remove_stock(&mkt, &src_loc, &ore_item, None, Milli(move_amt))
                            .is_ok()
                    {
                        let _ = world
                            .assets
                            .add_stock(mkt, dst_loc, ore_item, None, Milli(move_amt));
                        taken += move_amt;
                    }
                }
            }
        }
    }

    // Pay real proportional freight cost from Polity -> Households ONLY when ore actually moved or
    // equity is granted, while strictly preserving the sovereign's Layer-1 operating cash reserve!
    if receipt.freight_cost_mcr > 0 && (taken > 0 || grant_res_bp > 0) {
        let reserve_mcr = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_inst/min_treasury_reserve_cr"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world
                    .data()
                    .i64_at("/society/institutional_engineering/consortium_rules/min_treasury_reserve_cr", 200)
            })
            .max(0)
            * 1_000;
        let pol_acc = AccountId::Polity(polity_id.to_string());
        let excess_mcr = (world.ledger.balance(&pol_acc).raw() - reserve_mcr).max(0);
        let pay_mcr = receipt.freight_cost_mcr.min(excess_mcr / 10);
        if pay_mcr > 0 {
            world.ledger.transfer(
                pol_acc,
                AccountId::Households(polity_id.to_string()),
                Milli(pay_mcr),
                format!("跨星资源联合体原矿运费 {}", receipt.source_planet_id),
                None,
            )?;
        }
    }

    if grant_res_bp > 0 {
        let book = world
            .society
            .equity_books
            .entry(key)
            .or_insert_with(|| ResidualEquityBook {
                planet_id: cap_planet_id.to_string(),
                ..Default::default()
            });
        book.household_residual_bp = book.household_residual_bp.saturating_sub(grant_res_bp);
        if let Some(existing) = book.compact_claims.iter_mut().find(|c| {
            !c.forfeited
                && c.compact_id == receipt.consortium_id
                && c.beneficiary == receipt.supplier
        }) {
            existing.residual_bp = existing.residual_bp.saturating_add(grant_res_bp);
            existing.priority_cap_bp = existing.priority_cap_bp.saturating_add(grant_pri_bp);
            existing.expiry_month = existing.expiry_month.max(receipt.expiry_month);
            existing.last_compliance_decision = "ore_delivered".to_string();
        } else {
            book.compact_claims.push(CompactClaim {
                compact_id: receipt.consortium_id.clone(),
                beneficiary: receipt.supplier.clone(),
                residual_bp: grant_res_bp,
                priority_cap_bp: grant_pri_bp,
                expiry_month: receipt.expiry_month,
                forfeited: false,
                purchase_price: Milli::ZERO,
                monthly_sweetener: Milli::ZERO,
                sweetener_months_left: 0,
                sweetener_granted_once: false,
                last_dividend_paid: Milli::ZERO,
                last_compliance_decision: "ore_delivered".to_string(),
            });
        }
        if let Err(msg) = book.verify_invariant() {
            return Err(CoreError::InvalidAction(msg));
        }
    }

    world.society.settled_consortium_batches.insert(idem_key);
    // Keep idempotency set bounded on multi-century runs while keeping recent 4096 receipts exact
    if world.society.settled_consortium_batches.len() > 4096 {
        if let Some(oldest) = world.society.settled_consortium_batches.iter().next().cloned() {
            world.society.settled_consortium_batches.remove(&oldest);
        }
    }
    Ok(grant_res_bp)
}

/// Voluntary buyout of a beneficiary's consortium equity claim (`Polity -> Beneficiary`, returning shares cleanly to `household_residual_bp`).
pub fn buyout_consortium_claim(
    world: &mut WorldV2,
    polity_id: &str,
    firm_id: &str,
    generation: u32,
    beneficiary: &CompactBeneficiary,
    buyout_price: Milli,
) -> Result<u16, CoreError> {
    let key = FirmEquityKey {
        firm_id: firm_id.to_string(),
        generation,
    };
    let dst = resolve_beneficiary_account(world, beneficiary)
        .ok_or_else(|| CoreError::InvalidAction("被回购方账户无效".into()))?;
    let pol_acc = AccountId::Polity(polity_id.to_string());
    if buyout_price.raw() > 0 {
        if world.ledger.balance(&pol_acc) < buyout_price {
            return Err(CoreError::InvalidAction("国库余额不足以支付股权回购对价".into()));
        }
        world.ledger.transfer(
            pol_acc,
            dst,
            buyout_price,
            format!("跨星资源联合体股权回购 {firm_id}"),
            None,
        )?;
    }

    let mut returned_bp = 0u16;
    if let Some(book) = world.society.equity_books.get_mut(&key) {
        for c in &mut book.compact_claims {
            if !c.forfeited && &c.beneficiary == beneficiary {
                c.forfeited = true;
                returned_bp = returned_bp.saturating_add(c.residual_bp);
                book.household_residual_bp = book.household_residual_bp.saturating_add(c.residual_bp);
            }
        }
        book.compact_claims.retain(|c| !c.forfeited);
        book.verify_invariant().map_err(CoreError::InvalidAction)?;
    }
    Ok(returned_bp)
}

/// Strict Layer-1 JSON Bankruptcy / Liquidation Waterfall (`06_final_design.md` §2.3, B2):
/// `unpaid_wages -> secured_bank_debt -> current_tax -> compact_preferred_claims -> common_equity_residual`.
/// Preserves exact `Money Drift == 0 mCr` and safely extinguishes claims without closing non-empty beneficiary accounts!
pub fn settle_firm_bankruptcy_waterfall(
    world: &mut WorldV2,
    polity_id: &str,
    firm_id: &str,
    generation: u32,
    unpaid_wages_mcr: i64,
    secured_debt_mcr: i64,
    tax_due_mcr: i64,
) -> Result<BankruptcyWaterfallOutcome, CoreError> {
    let mut out = BankruptcyWaterfallOutcome::default();
    let firm_acc = AccountId::DomesticFirm(firm_id.to_string());
    let hh_acc = AccountId::Households(polity_id.to_string());
    let bank_acc = AccountId::Bank(polity_id.to_string());
    let pol_acc = AccountId::Polity(polity_id.to_string());

    let mut avail = world.ledger.balance(&firm_acc).raw().max(0);

    // 1. Unpaid wages -> Households
    let pay_wages = unpaid_wages_mcr.max(0).min(avail);
    if pay_wages > 0 {
        world.ledger.transfer(firm_acc.clone(), hh_acc.clone(), Milli(pay_wages), "破产清偿-欠薪", None)?;
        avail -= pay_wages;
        out.paid_wages_mcr = pay_wages;
    }

    // 2. Secured bank debt -> Bank
    let pay_debt = secured_debt_mcr.max(0).min(avail);
    if pay_debt > 0 {
        world.ledger.transfer(firm_acc.clone(), bank_acc, Milli(pay_debt), "破产清偿-担保债权", None)?;
        avail -= pay_debt;
        out.paid_secured_debt_mcr = pay_debt;
    }

    // 3. Current tax -> Polity
    let pay_tax = tax_due_mcr.max(0).min(avail);
    if pay_tax > 0 {
        world.ledger.transfer(firm_acc.clone(), pol_acc, Milli(pay_tax), "破产清偿-当期税款", None)?;
        avail -= pay_tax;
        out.paid_tax_mcr = pay_tax;
    }

    // 4. Compact preferred claims (pro-rata across live beneficiaries) & extinguish claims
    let key = FirmEquityKey {
        firm_id: firm_id.to_string(),
        generation,
    };
    let mut pref_targets: Vec<(AccountId, u16)> = Vec::new();
    let mut sum_bp = 0u64;
    if let Some(book) = world.society.equity_books.get(&key) {
        for c in &book.compact_claims {
            if !c.forfeited && c.residual_bp > 0 {
                if let Some(acc) = resolve_beneficiary_account(world, &c.beneficiary) {
                    pref_targets.push((acc, c.residual_bp));
                    sum_bp += u64::from(c.residual_bp);
                }
            }
        }
    }
    if avail > 0 && sum_bp > 0 {
        // Preferred claims recover strictly up to their proportional share of liquidation residual
        let pref_pool = ((i128::from(avail) * i128::from(sum_bp.min(10_000))) / 10_000) as i64;
        let mut paid_pref = 0i64;
        for (acc, bp) in pref_targets {
            let share = ((i128::from(pref_pool) * i128::from(bp)) / i128::from(sum_bp)) as i64;
            let amt = share.min(pref_pool.saturating_sub(paid_pref));
            if amt > 0 {
                world.ledger.transfer(firm_acc.clone(), acc, Milli(amt), "破产清偿-优先股权", None)?;
                paid_pref += amt;
            }
        }
        avail -= paid_pref;
        out.paid_preferred_mcr = paid_pref;
    }

    // 5. Common equity residual -> Households
    if avail > 0 {
        world.ledger.transfer(firm_acc, hh_acc, Milli(avail), "破产清偿-普通股剩余", None)?;
        out.paid_common_mcr = avail;
    }

    // Extinguish all claims on liquidated `(firm_id, generation)` & reset book invariant cleanly
    if let Some(book) = world.society.equity_books.get_mut(&key) {
        out.claims_extinguished = book.compact_claims.iter().filter(|c| !c.forfeited).count() as u32;
        book.compact_claims.clear();
        book.local_patrimony_bp = 0;
        book.local_patrimony_house = None;
        book.household_residual_bp = 10_000;
        book.verify_invariant().map_err(CoreError::InvalidAction)?;
    }

    Ok(out)
}
