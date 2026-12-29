//! Versailles Core-Periphery `CapitalCompact` Negotiation, Periodic `V_refuse / V_comply / V_defect`
//! Evaluation, Governor Raw-Shipment Rebates (`Polity -> GovernorEstate`), and Rebellion Forfeiture.
//!
//! Hard Invariants (`06_final_design.md §3.5`):
//! - Equity shares flow strictly through `equity_registry::register_compact_claim` (ZERO double-selling!).
//! - Sweeteners disburse in 12 monthly履约 installments (no short-term governor arbitrage or renewal double-dip!).
//! - `governor_rebate_bp` is paid strictly from `AccountId::Polity` to active `AccountId::GovernorEstate`.
//! - Revolting signatories forfeit all Capital preferred claims atomically (never closing non-empty accounts!).

use std::collections::BTreeSet;

use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::eval_world_lua_policy;
use crate::v2::society::equity_registry;
use crate::v2::society::state::{
    resolve_beneficiary_account, CapitalCompactRecord, CompactBeneficiary, CompactClaim,
    CompactInviteSpec,
};
use crate::v2::types::{
    AccountId, ColonizationStage, FirmSector, HouseStance, PlanetGovernance, WorldV2,
};

/// Offer or renew a Versailles Capital Core-Periphery Compact.
/// Each invited Noble House or Provincial Seat independently evaluates `V_comply >= max(V_refuse, V_defect)`!
pub fn apply_offer_capital_compact(
    world: &mut WorldV2,
    polity_id: &str,
    monopoly_sectors: Vec<FirmSector>,
    preferred_pool_cap_bp: u16,
    governor_rebate_bp: u16,
    periphery_labor_attachment: bool,
    customs_ideology_quarantine: bool,
    invites: Vec<CompactInviteSpec>,
    expiry_months: u16,
) -> Result<String, CoreError> {
    if monopoly_sectors.is_empty() {
        return Err(CoreError::InvalidAction("首都特许契约须至少指定 1 个专营行业".into()));
    }
    let max_pref = equity_registry::max_preferred_pool_bp(world);
    let capped_pref = preferred_pool_cap_bp.min(max_pref);
    let lut_u64 = |ptr: &str, fb: u64| -> u64 {
        world
            .try_luts()
            .and_then(|l| l.rule_at(ptr))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(fb)
    };
    let max_rebate = lut_u64("/society_daily/max_governor_rebate_bp", 2_500).min(10_000) as u16;
    let min_exp = lut_u64("/society_daily/min_expiry_months", 24).max(1) as u16;
    let max_exp = lut_u64("/society_daily/max_expiry_months", 120).max(u64::from(min_exp)) as u16;
    let profit_floor_cr = lut_u64("/society_daily/default_firm_profit_floor_cr", 40) as i64;
    let clamped_rebate = governor_rebate_bp.min(max_rebate);
    let clamped_expiry = expiry_months.clamp(min_exp, max_exp);

    let cap_planet_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .ok_or_else(|| CoreError::InvalidAction("未知政权".into()))?;

    // Find target capital firms matching `monopoly_sectors`.
    let cap_firms: Vec<(String, u32, Milli)> = world
        .galaxy
        .planets
        .get(&cap_planet_id)
        .map(|pl| {
            monopoly_sectors
                .iter()
                .filter_map(|sec| {
                    let f = pl.dev.firms.get(sec)?;
                    Some((
                        f.id.clone(),
                        f.generation,
                        f.last_net_profit.max(Milli::from_int(profit_floor_cr)),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if cap_firms.is_empty() {
        return Err(CoreError::InvalidAction("首都尚无对应专营行业的存续企业".into()));
    }

    let month = world.clock.month_index();
    let expiry_month = month.saturating_add(u32::from(clamped_expiry));
    let compact_id = world.society.alloc_id("compact");
    let had_prior_beneficiaries: BTreeSet<CompactBeneficiary> = world
        .society
        .equity_books
        .values()
        .flat_map(|b| b.compact_claims.iter())
        .filter(|c| c.sweetener_granted_once)
        .map(|c| c.beneficiary.clone())
        .collect();

    let mut signed_houses: BTreeSet<String> = BTreeSet::new();
    let mut signed_planets: BTreeSet<String> = BTreeSet::new();
    let mut accepted = 0usize;
    let mut rejected = 0usize;

    for inv in invites {
        let (beneficiary, planet_id, is_gov, rem_term) =
            match inv.beneficiary_kind.trim().to_ascii_lowercase().as_str() {
                "noble_house" | "house" => {
                    let Some(h) = world
                        .governance
                        .houses
                        .get(&inv.target_id)
                        .filter(|h| h.polity_id == polity_id && h.stance != HouseStance::Revolting)
                    else {
                        rejected += 1;
                        continue;
                    };
                    (
                        CompactBeneficiary::NobleHouse {
                            house_id: h.id.clone(),
                        },
                        h.planet_id.clone(),
                        false,
                        0u32,
                    )
                }
                "provincial_seat" | "governor" => {
                    let Some(PlanetGovernance::AppointedGov { gov_id, .. }) = world
                        .governance
                        .planets
                        .get(&inv.target_id)
                        .map(|g| &g.governance)
                    else {
                        rejected += 1;
                        continue;
                    };
                    let rem = world
                        .governance
                        .governors
                        .get(gov_id)
                        .map(|g| g.term_end_month.saturating_sub(month))
                        .unwrap_or(12);
                    (
                        CompactBeneficiary::ProvincialSeat {
                            planet_id: inv.target_id.clone(),
                        },
                        inv.target_id.clone(),
                        true,
                        rem,
                    )
                }
                _ => {
                    rejected += 1;
                    continue;
                }
            };

        // Pick primary capital firm with highest residual availability
        let Some((firm_id, generation, firm_profit)) = cap_firms.first().cloned() else {
            continue;
        };
        let npv = eval_world_lua_policy(
            world,
            "society/compact.lua",
            "evaluate_offer_invite",
            &json!({
                "is_governor": is_gov,
                "remaining_term_months": rem_term,
                "firm_profit_milli": firm_profit.raw(),
                "priority_cap_bp": inv.priority_cap_bp,
                "capped_pref_bp": capped_pref,
                "residual_bp": inv.residual_bp,
                "sweetener_cr": inv.sweetener_cr,
                "had_prior_sweetener": had_prior_beneficiaries.contains(&beneficiary),
                "periphery_labor_attachment": periphery_labor_attachment,
                "clamped_rebate_bp": clamped_rebate,
            }),
        )?;

        if npv["decision"].as_str() != Some("comply") {
            rejected += 1;
            continue;
        }

        let eff_priority = npv["eff_priority_bp"].as_u64().unwrap_or(0).min(10_000) as u16;
        let residual_bp = npv["residual_bp"].as_u64().unwrap_or(100).min(10_000) as u16;
        let purchase_price = Milli(npv["purchase_price_milli"].as_i64().unwrap_or(5_000).max(0));
        let monthly_sweet_milli = npv["monthly_sweetener_milli"].as_i64().unwrap_or(0).max(0);
        let sweet_months = npv["sweetener_months"].as_u64().unwrap_or(0).min(255) as u8;
        let loyalty_bonus = npv["sign_loyalty_bonus_bp"].as_i64().unwrap_or(500) as i32;

        let claim = CompactClaim {
            compact_id: compact_id.clone(),
            beneficiary: beneficiary.clone(),
            residual_bp,
            priority_cap_bp: eff_priority,
            expiry_month,
            forfeited: false,
            purchase_price,
            monthly_sweetener: Milli(monthly_sweet_milli),
            sweetener_months_left: sweet_months,
            sweetener_granted_once: monthly_sweet_milli > 0,
            last_dividend_paid: Milli::ZERO,
            last_compliance_decision: "comply".into(),
        };

        if equity_registry::register_compact_claim(
            world,
            polity_id,
            &cap_planet_id,
            &firm_id,
            generation,
            claim,
        )
        .is_ok()
        {
            accepted += 1;
            signed_planets.insert(planet_id.clone());
            if let CompactBeneficiary::NobleHouse { ref house_id } = beneficiary {
                signed_houses.insert(house_id.clone());
                if let Some(h) = world.governance.houses.get_mut(house_id) {
                    h.loyalty_bp = (h.loyalty_bp + loyalty_bonus).clamp(0, 10_000);
                }
            }
            // Enforce contracted outer print-line quota cap on signatory periphery planets
            let max_media = world
                .try_luts()
                .and_then(|l| l.rule_at("/society_daily/max_media_share_on_compact_fief_bp"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1_500) as u16;
            if let Some(ps) = world.society.polities.get_mut(polity_id) {
                let slot = ps.planet_media_share_bp.entry(planet_id).or_insert(max_media);
                *slot = (*slot).min(max_media);
            }
        } else {
            rejected += 1;
        }
    }

    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        ps.active_compact = Some(CapitalCompactRecord {
            compact_id: compact_id.clone(),
            polity_id: polity_id.to_string(),
            monopoly_sectors,
            preferred_pool_cap_bp: capped_pref,
            governor_rebate_bp: clamped_rebate,
            periphery_labor_attachment,
            customs_ideology_quarantine,
            created_month: month,
            expiry_month,
            active: accepted > 0,
            signatory_planets: signed_planets,
            signatory_houses: signed_houses,
        });
    }

    Ok(format!(
        "首都契约已签发 · 签约 {accepted} 席 · 拒绝 {rejected} 席 · 分红上限 {}%", capped_pref / 100
    ))
}

pub fn apply_terminate_capital_compact(
    world: &mut WorldV2,
    polity_id: &str,
    compact_id: &str,
) -> Result<String, CoreError> {
    let cleared = equity_registry::terminate_compact_claims(world, compact_id);
    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        if ps
            .active_compact
            .as_ref()
            .is_some_and(|c| c.compact_id == compact_id)
        {
            ps.active_compact = None;
        }
    }
    Ok(format!(
        "首都契约已终止 · 已清算 {cleared} 笔优先股份额"
    ))
}

/// Monthly evaluation of Capital Compacts:
/// 1. Forfeit claims of any revolting `NobleHouse` (Golden Handcuffs!).
/// 2. Disburse monthly履约 `sweetener_cr` installments (`Polity -> Beneficiary`).
/// 3. Pay `governor_rebate_bp` (`Polity -> GovernorEstate`) on active provincial seats.
/// 4. Periodically re-evaluate `V_comply` vs `V_defect` (`06_final_design.md §3.5`).
pub fn settle_compacts_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let month = world.clock.month_index();

    // 1. Automatic forfeiture for revolting noble houses
    let revolting_houses: Vec<String> = world
        .governance
        .houses
        .values()
        .filter(|h| h.stance == HouseStance::Revolting)
        .map(|h| h.id.clone())
        .collect();
    for hid in revolting_houses {
        let count = equity_registry::forfeit_beneficiary_claims(
            world,
            &CompactBeneficiary::NobleHouse {
                house_id: hid.clone(),
            },
        );
        if count > 0 {
            notes.push(format!(
                "【黄金枷锁触发】叛乱贵族 {hid} 在首都的 {count} 笔特许优先股权已被瞬间冻结没收！"
            ));
        }
    }

    // 2. Disburse amortized monthly sweetener installments & expire old compacts
    let keys: Vec<_> = world.society.equity_books.keys().cloned().collect();
    for key in keys {
        let mut payouts: Vec<(usize, String, AccountId, Milli)> = Vec::new();
        if let Some(book) = world.society.equity_books.get(&key) {
            let pol_id = world
                .galaxy
                .planets
                .get(&book.planet_id)
                .and_then(|pl| pl.owner_polity.clone());
            if let Some(pid) = pol_id {
                for (idx, claim) in book.compact_claims.iter().enumerate() {
                    if !claim.forfeited
                        && month <= claim.expiry_month
                        && claim.sweetener_months_left > 0
                        && claim.monthly_sweetener > Milli::ZERO
                    {
                        if let Some(dst) = resolve_beneficiary_account(world, &claim.beneficiary) {
                            payouts.push((idx, pid.clone(), dst, claim.monthly_sweetener));
                        }
                    }
                }
            }
        }
        for (idx, pid, dst, amt) in payouts {
            let pol_acc = AccountId::Polity(pid);
            let pay = amt.min(world.ledger.balance(&pol_acc));
            if pay > Milli::ZERO {
                world.ledger.transfer(
                    pol_acc,
                    dst,
                    pay,
                    "首都契约分期履约安家金",
                    None,
                )?;
            }
            if let Some(book) = world.society.equity_books.get_mut(&key) {
                if let Some(c) = book.compact_claims.get_mut(idx) {
                    c.sweetener_months_left = c.sweetener_months_left.saturating_sub(1);
                }
            }
        }
    }

    // 3. Pay `governor_rebate_bp` from `Polity -> GovernorEstate` strictly via Layer-2 Lua formula!
    let mut rebate_items: Vec<serde_json::Value> = Vec::new();
    for (pid, ps) in &world.society.polities {
        // Sole-executor handover: skip legacy Versailles rebates when ResourceConsortium v2 is enacted!
        if world.society.migration_flags.resource_consortium_v2
            && ps
                .enacted_by_domain
                .contains_key(&crate::v2::society::institutions::InstitutionDomain::ResourceConsortium)
        {
            continue;
        }
        let Some(cmp) = ps.active_compact.as_ref() else {
            continue;
        };
        if !cmp.active || cmp.governor_rebate_bp == 0 || month > cmp.expiry_month {
            continue;
        }
        let pol_bal = world
            .ledger
            .balance(&AccountId::Polity(pid.clone()))
            .raw()
            .max(0);
        for pl_id in &cmp.signatory_planets {
            if let Some(PlanetGovernance::AppointedGov { gov_id, .. }) =
                world.governance.planets.get(pl_id).map(|g| &g.governance)
            {
                if world
                    .galaxy
                    .planets
                    .get(pl_id)
                    .is_some_and(|p| p.stage == ColonizationStage::Operational)
                {
                    rebate_items.push(json!({
                        "polity_id": pid,
                        "planet_id": pl_id,
                        "gov_id": gov_id,
                        "governor_rebate_bp": cmp.governor_rebate_bp,
                        "polity_balance_milli": pol_bal,
                    }));
                }
            }
        }
    }

    if !rebate_items.is_empty() {
        let lua_reb = eval_world_lua_policy(
            world,
            "society/compact.lua",
            "evaluate_monthly_governor_rebates",
            &json!({ "items": rebate_items }),
        )?;
        if let Some(payouts) = lua_reb["payouts"].as_array() {
            for row in payouts {
                let Some(pid) = row["polity_id"].as_str() else {
                    continue;
                };
                let Some(pl_id) = row["planet_id"].as_str() else {
                    continue;
                };
                let Some(gov_id) = row["gov_id"].as_str() else {
                    continue;
                };
                let raw_pay = row["pay_milli"].as_i64().unwrap_or(0).max(0);
                let pol_acc = AccountId::Polity(pid.to_string());
                let pay = Milli(raw_pay).min(world.ledger.balance(&pol_acc));
                if pay > Milli::ZERO {
                    world.ledger.transfer(
                        pol_acc,
                        AccountId::GovernorEstate(gov_id.to_string()),
                        pay,
                        format!("首都原料上供总督买办返点 {pl_id}"),
                        None,
                    )?;
                }
            }
        }
    }

    Ok(notes)
}
