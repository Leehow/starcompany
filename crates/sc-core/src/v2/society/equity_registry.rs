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
