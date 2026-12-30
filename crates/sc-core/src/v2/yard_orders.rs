//! Clear prepaid input deliveries before opening new keels. Manual and
//! automatic builds use the same binding price and construction checks.
use super::{
    quote_ship_build_jit_daily, quote_ship_build_jit_daily_with_plan_ctx, start_ship_build_v2_daily,
};
use crate::v2::{locked_supply, types::*, vic3_economy as market};
use crate::{hooks::CoreError, milli::Milli};
use std::collections::{BTreeMap, BTreeSet};

const DOMESTIC: JitProcurementChannel = JitProcurementChannel::DomesticOnly;

#[inline]
pub(super) fn material_order_is_active(po: &MaterialPurchaseOrder) -> bool {
    locked_supply::material_order_is_active(po)
}

#[derive(Clone, Copy)]
struct YardCashReserveCfg {
    free_opex_months: i64,
    committed_opex_months: i64,
    include_wages_payable: bool,
    include_science_budgets: bool,
}

impl YardCashReserveCfg {
    fn from_bundle(
        d: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let get = |lut_ptr: &str, data_ptr: &str, fb: i64| -> i64 {
            if let Some(v) = luts
                .and_then(|l| l.rule_at(lut_ptr))
                .and_then(serde_json::Value::as_i64)
            {
                return v;
            }
            d.i64_at(data_ptr, fb)
        };
        Self {
            free_opex_months: get(
                "/industry_daily/free_cash_fixed_opex_months",
                "/shipbuilding/workshops_and_yards/cash_reserves/free_cash_fixed_opex_months",
                2,
            )
            .max(0),
            committed_opex_months: get(
                "/industry_daily/committed_cash_fixed_opex_months",
                "/shipbuilding/workshops_and_yards/cash_reserves/committed_cash_fixed_opex_months",
                1,
            )
            .max(0),
            include_wages_payable: get(
                "/industry_daily/include_wages_payable",
                "/shipbuilding/workshops_and_yards/cash_reserves/include_wages_payable",
                1,
            ) > 0,
            include_science_budgets: get(
                "/industry_daily/include_science_budgets",
                "/shipbuilding/workshops_and_yards/cash_reserves/include_science_budgets",
                1,
            ) > 0,
        }
    }

    #[inline]
    fn from_world(w: &WorldV2) -> Self {
        use crate::v2::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<YardCashReserveCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }
}

#[inline]
fn yard_scale_idx(sc: YardScale) -> usize {
    match sc {
        YardScale::Small => 0,
        YardScale::Medium => 1,
        YardScale::Capital => 2,
    }
}

fn compute_protected_cash_with_cfg(w: &WorldV2, c: &CorpState, opex_months: i64, cfg: YardCashReserveCfg) -> Milli {
    let fixed = crate::v2::vic3_economy::fixed_operating_costs_for_world(w, c, false).2;
    let mut protected = Milli(fixed.raw().saturating_mul(opex_months));
    if cfg.include_wages_payable {
        protected += c.wages_payable;
    }
    if cfg.include_science_budgets {
        protected += c.science.basic_monthly_budget + c.science.materials_monthly_budget;
    }
    (w.ledger.balance(&AccountId::Corp(c.id.clone())) - protected).max(Milli::ZERO)
}

fn free_cash(w: &WorldV2, c: &CorpState) -> Milli {
    let cfg = YardCashReserveCfg::from_world(w);
    compute_protected_cash_with_cfg(w, c, cfg.free_opex_months, cfg)
}

/// Working cash available for already-prepaid military contracts: keeps configured months of
/// active fixed operating costs + science budgets (which settle before payroll on Day 30)
/// + any accrued wages payable so payroll is never endangered, without double-counting opex.
fn committed_cash(w: &WorldV2, c: &CorpState) -> Milli {
    let cfg = YardCashReserveCfg::from_world(w);
    compute_protected_cash_with_cfg(w, c, cfg.committed_opex_months, cfg)
}

fn replacement_cash_budget(w: &WorldV2, c: &CorpState, job: &ShipyardJobV2) -> Milli {
    let is_committed = job.contract_id.is_some()
        || job.deployment_mode == "carrier_prepaid"
        || job.house_deal_id.is_some();
    if is_committed {
        committed_cash(w, c)
    } else {
        free_cash(w, c)
    }
}

struct Order {
    id: String,
    count: i64,
    months: i64,
    quote: ShipBuildQuoteV2,
}

fn backlog(
    w: &WorldV2,
    c: &CorpState,
    free_berths_filter: Option<&[u32; 3]>,
    active_corp_procurements: Option<&[String]>,
) -> Vec<Order> {
    // Allow Chapter-11 debtor-in-possession execution of already-prepaid procurement contracts
    // so a distressed shipyard can fulfill buyer-funded orders and earn its way back to solvency!
    let mut contracts: Vec<&ProcurementContract> = match active_corp_procurements {
        Some(ids) => ids
            .iter()
            .filter_map(|id| w.contracts.procurements.get(id))
            .filter(|p| {
                p.seller_is_player_corp
                    && p.seller_id == c.id
                    && p.status == ProcurementStatus::Active
                    && p.deadline_day >= w.clock.day
            })
            .collect(),
        None => w
            .contracts
            .procurements
            .values()
            .filter(|p| {
                p.seller_is_player_corp
                    && p.seller_id == c.id
                    && p.status == ProcurementStatus::Active
                    && p.deadline_day >= w.clock.day
            })
            .collect(),
    };
    contracts.sort_by_key(|p| p.deadline_day);
    contracts
        .into_iter()
        .filter_map(|p| {
            let scale = p.hull_class.yard_scale();
            if let Some(fb_arr) = free_berths_filter {
                if fb_arr[yard_scale_idx(scale)] == 0 {
                    return None;
                }
            }
            let lots: Vec<_> = p
                .lots
                .iter()
                .filter(|l| {
                    l.status == DeliveryLotStatus::Queued
                        && l.build_job_id.is_none()
                        && l.delivered_ship_id.is_none()
                        && l.advance_released
                })
                .map(|l| l.lot_id.clone())
                .collect();
            let count = lots.len() as i64;
            let bp = c.blueprints.get(p.blueprint_id.as_ref()?)?;
            let berths = c.assembly_yards.get(&scale)?.berths as i64;
            if count == 0 || bp.hull_class != p.hull_class || !bp.specs.valid || berths == 0 {
                return None;
            }
            let quote = quote_ship_build_jit_daily(w, &c.id, &bp.id, Some(&p.id), None, DOMESTIC);
            if quote.hq_blockaded || quote.material_lines.is_empty() {
                return None;
            }
            Some(Order {
                id: p.id.clone(),
                count,
                months: (p.deadline_day - w.clock.day)
                    .div_ceil(DAYS_PER_MONTH_V2)
                    .max(1) as i64,
                quote,
            })
        })
        .collect()
}

/// Monthly outstanding volume and its cash-backed value. The same unrestricted
/// inventory and working capital cannot back two different awards.
pub(in crate::v2) fn contract_demand(
    w: &WorldV2,
    polity: &str,
) -> BTreeMap<String, (Milli, Milli)> {
    let mut totals = BTreeMap::new();
    let mut pool = w
        .ledger
        .balance(&AccountId::DomesticCorpPool(polity.into()));
    let mut polity_waiting_jobs: BTreeSet<&str> = BTreeSet::new();
    for c in w.corps.values().filter(|c| c.host_polity_id == polity) {
        for job in &c.shipyard_jobs {
            if !job.materials_due.is_empty() {
                polity_waiting_jobs.insert(job.id.as_str());
            }
        }
    }
    let mut in_transit_by_job_res: BTreeMap<(&str, &str), Milli> = BTreeMap::new();
    if !polity_waiting_jobs.is_empty() {
        for po in w.ledger.material_orders.values() {
            if po.in_transit_qty != Milli::ZERO
                && polity_waiting_jobs.contains(po.job_id.as_str())
            {
                *in_transit_by_job_res
                    .entry((po.job_id.as_str(), po.resource_id.as_str()))
                    .or_default() += po.in_transit_qty;
            }
        }
    }
    for c in w.corps.values().filter(|c| c.host_polity_id == polity) {
        let mut cash = committed_cash(w, c);
        // Waiting jobs have already paid for their outstanding physical
        // requirements. Never charge their value against free cash again,
        // and exclude quantities already in transit or locked unused.
        for job in &c.shipyard_jobs {
            let bill = locked_supply::account(&job.id);
            if job.spot_replacement {
                let mut repl_cash = replacement_cash_budget(w, c, job);
                for (res, &qty) in &job.materials_due {
                    let locked_unused = job.locked_unused_stock.get(res).copied().unwrap_or_default();
                    let in_transit = in_transit_by_job_res
                        .get(&(job.id.as_str(), res.as_str()))
                        .copied()
                        .unwrap_or(Milli::ZERO);
                    let eff_qty = (qty - locked_unused - in_transit).max(Milli::ZERO);
                    if eff_qty <= Milli::ZERO {
                        continue;
                    }
                    let value =
                        market::mul_milli(eff_qty, market::domestic_price(w, polity, res)).min(repl_cash);
                    repl_cash -= value;
                    let row = totals
                        .entry(res.clone())
                        .or_insert((Milli::ZERO, Milli::ZERO));
                    row.0 += eff_qty;
                    row.1 += value;
                }
                continue;
            }
            if !w.ledger.balances.contains_key(&bill) {
                continue;
            }
            let mut funded = w.ledger.balance(&bill);
            for (res, &qty) in &job.materials_due {
                let locked_unused = job.locked_unused_stock.get(res).copied().unwrap_or_default();
                let in_transit = in_transit_by_job_res
                    .get(&(job.id.as_str(), res.as_str()))
                    .copied()
                    .unwrap_or(Milli::ZERO);
                let eff_qty = (qty - locked_unused - in_transit).max(Milli::ZERO);
                if eff_qty <= Milli::ZERO {
                    continue;
                }
                let cost = market::mul_milli(eff_qty, market::domestic_price(w, polity, res));
                let prepaid = cost.min(funded);
                funded -= prepaid;
                let support = (cost - prepaid).min(pool);
                pool -= support;
                let entry = totals
                    .entry(res.clone())
                    .or_insert((Milli::ZERO, Milli::ZERO));
                entry.0 += eff_qty;
                entry.1 += prepaid + support;
            }
        }
        let mut available = BTreeMap::new();
        let owner = OwnerId::Corp(c.id.clone());
        let hq = LocationId::System(c.hq_system_id.clone());
        for order in backlog(w, c, None, None) {
            cash = (cash - order.quote.components_oem_surcharge).max(Milli::ZERO);
            for line in order.quote.material_lines {
                let res = line.resource_id;
                let key = ItemKey::resource(&res);
                let lien = w.assets.stock(&owner, &hq, &key, Some(&order.id));
                let free = available
                    .entry(res.clone())
                    .or_insert_with(|| w.assets.stock(&owner, &hq, &key, None));
                let due = (Milli(line.required_qty.raw().saturating_mul(order.count)) - lien)
                    .max(Milli::ZERO);
                let credit = due.min(*free);
                *free -= credit;
                let qty = Milli((due - credit).raw() / order.months);
                if qty <= Milli::ZERO {
                    continue;
                }
                let value =
                    market::mul_milli(qty, market::domestic_price(w, polity, &res)).min(cash);
                cash -= value;
                let entry = totals.entry(res).or_insert((Milli::ZERO, Milli::ZERO));
                entry.0 += qty;
                entry.1 += value;
            }
        }
    }
    totals
}

/// Phase-3 monthly clearing hook: fulfill prepaid shipyard material purchase orders
/// (overdue priority first!) right after Phase 2 firms produce, BEFORE LuxuryAtelier / CapEx
/// sweep `composites`/`alloys` stock to zero. Records fills directly into Phase 3 VWAP & firm sales.
pub(in crate::v2) fn stage_prepaid_phase3(
    w: &mut WorldV2,
    polity_id: &str,
    mut record: impl FnMut(&str, Milli, &crate::v2::corporate_market::FillSummary),
) -> Result<(), CoreError> {
    let mut supply_cache = locked_supply::DailySupplyCache::build_for_day(w);
    let corp_ids: Vec<String> = w
        .corps
        .values()
        .filter(|c| c.host_polity_id == polity_id)
        .map(|c| c.id.clone())
        .collect();
    for cid in &corp_ids {
        let waiting_jobs: Vec<String> = w.corps[cid]
            .shipyard_jobs
            .iter()
            .filter(|j| !j.materials_due.is_empty())
            .map(|j| j.id.clone())
            .collect();
        for job_id in waiting_jobs {
            locked_supply::ensure_purchase_orders_for_job_with_cache(
                w,
                cid,
                &job_id,
                Some(&mut supply_cache),
            );
        }
    }
    let mut notes = Vec::new();
    locked_supply::deliver_priority_queue_with_cache(
        w,
        polity_id,
        None,
        true,
        Some(&mut supply_cache),
        &mut record,
        &mut notes,
    )?;
    for cid in &corp_ids {
        locked_supply::auto_replace_missing_materials_with_cache(
            w,
            cid,
            replacement_cash_budget,
            true,
            Some(&mut supply_cache),
            &mut record,
            &mut notes,
        )?;
        let job_ids: Vec<String> = w.corps[cid]
            .shipyard_jobs
            .iter()
            .map(|j| j.id.clone())
            .collect();
        for job_id in job_ids {
            locked_supply::maybe_close_job_bill_with_cache(
                w,
                cid,
                &job_id,
                Some(&supply_cache),
            )?;
        }
    }
    Ok(())
}

#[allow(dead_code)]
pub(super) fn stage(w: &mut WorldV2, cid: &str, notes: &mut Vec<String>) -> Result<(), CoreError> {
    stage_with_active_pos(w, cid, None, None, notes)
}

#[allow(dead_code)]
pub(super) fn stage_with_active_pos(
    w: &mut WorldV2,
    cid: &str,
    active_po_corps: Option<&BTreeSet<String>>,
    active_corp_procurements: Option<&[String]>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    stage_inner(w, cid, active_po_corps, None, active_corp_procurements, notes)
}

pub(super) fn stage_with_supply_cache(
    w: &mut WorldV2,
    cid: &str,
    supply_cache: &mut locked_supply::DailySupplyCache,
    active_corp_procurements: Option<&[String]>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    stage_inner(
        w,
        cid,
        None,
        Some(supply_cache),
        active_corp_procurements,
        notes,
    )
}

fn stage_inner(
    w: &mut WorldV2,
    cid: &str,
    active_po_corps: Option<&BTreeSet<String>>,
    mut supply_cache: Option<&mut locked_supply::DailySupplyCache>,
    active_corp_procurements: Option<&[String]>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    // 1. Ensure every waiting job (including legacy saves) has separated MaterialPurchaseOrders.
    let waiting_jobs: Vec<String> = w.corps[cid]
        .shipyard_jobs
        .iter()
        .filter(|j| !j.materials_due.is_empty())
        .map(|j| j.id.clone())
        .collect();
    let has_active_po_work = !waiting_jobs.is_empty()
        || if let Some(cache) = supply_cache.as_deref() {
            cache.has_active_pos_for_corp(cid)
        } else {
            match active_po_corps {
                Some(set) => set.contains(cid),
                None => w
                    .ledger
                    .material_orders
                    .values()
                    .any(|po| po.corp_id == cid && material_order_is_active(po)),
            }
        };

    if has_active_po_work {
        let host_polity = w.corps[cid].host_polity_id.clone();
        for job_id in &waiting_jobs {
            locked_supply::ensure_purchase_orders_for_job_with_cache(
                w,
                cid,
                job_id,
                supply_cache.as_deref_mut(),
            );
        }

        // 2. Step independent in-transit batches (handles arrivals and temporary blockade delays).
        locked_supply::step_in_transit_batches_with_cache(
            w,
            Some(cid),
            supply_cache.as_deref_mut(),
            notes,
        )?;

        // 3. Settle any unpaid refund receivables when real prepaid accounts hold surplus cash.
        locked_supply::settle_receivables_with_cache(w, cid, supply_cache.as_deref(), notes)?;

        // 4. Overdue-first deterministic priority queue delivery per (supplier, resource).
        let mut noop_record = |_: &str, _: Milli, _: &crate::v2::corporate_market::FillSummary| {};
        locked_supply::deliver_priority_queue_with_cache(
            w,
            &host_polity,
            Some(cid),
            false,
            supply_cache.as_deref_mut(),
            &mut noop_record,
            notes,
        )?;

        // 5. Partial cancellation & original-unit-price refund (or receivable) for halted/severed/expired POs.
        locked_supply::evaluate_po_cancellations_with_cache(
            w,
            cid,
            supply_cache.as_deref_mut(),
            notes,
        )?;

        // 6. Idempotent domestic + cross-border auto-replacement strictly for uncovered gaps.
        locked_supply::auto_replace_missing_materials_with_cache(
            w,
            cid,
            replacement_cash_budget,
            false,
            supply_cache.as_deref_mut(),
            &mut noop_record,
            notes,
        )?;

        // 7. Close prepaid bill accounts cleanly once no active original POs or receivables remain,
        // and emit completion notices for newly stocked jobs.
        for job_id in &waiting_jobs {
            locked_supply::maybe_close_job_bill_with_cache(
                w,
                cid,
                job_id,
                supply_cache.as_deref(),
            )?;
            if w.corps[cid]
                .shipyard_jobs
                .iter()
                .any(|j| j.id == *job_id && j.materials_due.is_empty())
            {
                notes.push(format!("工单 {job_id} 的材料已全部到齐"));
            }
        }
    }

    if let Some([]) = active_corp_procurements {
        return Ok(());
    }

    // Deliver any already-completed, compliant ready-stock hulls owned by `cid` directly
    // into queued lots of active Corp procurement contracts before laying fresh keels!
    let extract_active_contract = |p: &ProcurementContract| {
        if !(p.seller_is_player_corp
            && p.seller_id == cid
            && p.status == ProcurementStatus::Active)
        {
            return None;
        }
        let queued_lots: Vec<String> = p
            .lots
            .iter()
            .filter(|l| {
                l.status == DeliveryLotStatus::Queued
                    && l.build_job_id.is_none()
                    && l.delivered_ship_id.is_none()
                    && l.advance_released
            })
            .map(|l| l.lot_id.clone())
            .collect();
        if queued_lots.is_empty() {
            None
        } else {
            Some((p.id.clone(), p.buyer_polity.clone(), p.hull_class, queued_lots))
        }
    };
    let active_contracts: Vec<(String, String, HullClass, Vec<String>)> =
        match active_corp_procurements {
            Some(ids) => ids
                .iter()
                .filter_map(|id| w.contracts.procurements.get(id))
                .filter_map(extract_active_contract)
                .collect(),
            None => w
                .contracts
                .procurements
                .values()
                .filter_map(extract_active_contract)
                .collect(),
        };
    if active_contracts.is_empty() {
        return Ok(());
    }
    let mut offer_hulls: BTreeSet<HullClass> = BTreeSet::new();
    if !w.ledger.offers.is_empty() {
        let corp_owner = OwnerId::Corp(cid.to_string());
        for sid in w.ledger.offers.keys() {
            if let Some(sh) = w.assets.ships.get(sid) {
                if sh.owner == corp_owner && sh.hp_milli > 0 && sh.fleet_id.is_none() {
                    offer_hulls.insert(sh.specs.hull_class);
                }
            }
        }
    }
    if !offer_hulls.is_empty() {
        for (ctr_id, buyer_polity, hull_class, queued_lots) in &active_contracts {
            if !offer_hulls.contains(hull_class) {
                continue;
            }
            let tender_spec = w.contracts.tenders.get(ctr_id).map(|t| t.spec.clone());
            for lot_id in queued_lots {
                let ready_ship_id = if let Some(ref spec) = tender_spec {
                    crate::v2::buyers::corp_ready_stock_for_rfq(w, cid, buyer_polity, spec)
                        .into_iter()
                        .next()
                } else {
                    let cap_sys = w
                        .polities
                        .get(buyer_polity)
                        .map(|p| p.capital_system_id.clone())
                        .unwrap_or_default();
                    let corp_owner = OwnerId::Corp(cid.to_string());
                    w.ledger
                        .offers
                        .keys()
                        .find(|sid| {
                            w.assets.ships.get(*sid).is_some_and(|sh| {
                                sh.owner == corp_owner
                                    && sh.hp_milli > 0
                                    && sh.fleet_id.is_none()
                                    && sh.specs.hull_class == *hull_class
                                    && crate::v2::buyers::reachable(w, cid, sh, buyer_polity, &cap_sys)
                            })
                        })
                        .cloned()
                };
                let Some(ship_id) = ready_ship_id else {
                    break;
                };
                crate::v2::contracts::complete_lot_delivery(w, ctr_id, lot_id, ship_id.clone())?;
                w.ledger.offers.remove(&ship_id);
                if let Some(cache) = supply_cache.as_deref_mut() {
                    cache.invalidate_freight_capacity();
                }
                let ship_name = w
                    .assets
                    .ships
                    .get(&ship_id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| ship_id.clone());
                let buyer_cap_sys = w
                    .polities
                    .get(buyer_polity)
                    .map(|p| p.capital_system_id.clone())
                    .unwrap_or_default();
                let retreat_bp = w.data().u16_at(
                    "/economy/finance_contracts_supply/rfq_and_requisition/capital_fleet_retreat_threshold_bp",
                    3_500,
                );
                if let Some(s) = w.assets.ships.get_mut(&ship_id) {
                    s.location = LocationId::System(buyer_cap_sys.clone());
                }
                let existing_fid = w.polities.get(buyer_polity).and_then(|pol| {
                    pol.fleets
                        .values()
                        .find(|f| f.owner_house.is_none() && f.system_id == buyer_cap_sys)
                        .or_else(|| pol.fleets.values().find(|f| f.owner_house.is_none()))
                        .map(|f| f.id.clone())
                });
                let target_fid = match existing_fid {
                    Some(fid) => fid,
                    None => {
                        let fid = w.ids.alloc("flt");
                        if let Some(pol) = w.polities.get_mut(buyer_polity) {
                            pol.fleets.insert(
                                fid.clone(),
                                crate::v2::types::FleetV2 {
                                    id: fid.clone(),
                                    name: "帝国首都舰队".into(),
                                    owner_polity: buyer_polity.to_string(),
                                    owner_house: None,
                                    system_id: buyer_cap_sys,
                                    route: vec![],
                                    travel_days_left: 0,
                                    ship_ids: vec![],
                                    doctrine: crate::v2::types::FleetDoctrine::BattleLine,
                                    retreat_threshold_bp: u32::from(retreat_bp),
                                },
                            );
                        }
                        fid
                    }
                };
                if let Some(pol) = w.polities.get_mut(buyer_polity) {
                    if let Some(flt) = pol.fleets.get_mut(&target_fid) {
                        let was_empty = flt.ship_ids.is_empty();
                        flt.ship_ids.push(ship_id.clone());
                        if let Some(s) = w.assets.ships.get_mut(&ship_id) {
                            s.fleet_id = Some(target_fid);
                        }
                        if was_empty {
                            if let Some(cache) = supply_cache.as_deref_mut() {
                                cache.invalidate_routes();
                            }
                        }
                    }
                }
                notes.push(format!(
                    "现舰「{ship_name}」直接验收交付军购合同 {ctr_id}（批次 {lot_id}），订单已付清"
                ));
            }
        }
    }

    // Fast pre-check: only run multi-planet JIT quotes for queued contract orders whose YardScale has >=1 free berth!
    let mut free_berths_by_scale = [0u32; 3];
    let mut any_free_berth = false;
    {
        let c = &w.corps[cid];
        for sc in YardScale::ALL {
            let berths = c.assembly_yards.get(&sc).map(|y| y.berths).unwrap_or(0);
            let busy = c
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(sc) == sc)
                .count() as u32;
            let fb = berths.saturating_sub(busy);
            if fb > 0 {
                any_free_berth = true;
            }
            free_berths_by_scale[yard_scale_idx(sc)] = fb;
        }
    }
    if !any_free_berth {
        return Ok(());
    }
    let is_open_contract_scale = |p: &ProcurementContract| {
        p.seller_is_player_corp
            && p.seller_id == cid
            && p.status == ProcurementStatus::Active
            && p.deadline_day >= w.clock.day
            && free_berths_by_scale[yard_scale_idx(p.hull_class.yard_scale())] > 0
            && p.lots.iter().any(|l| {
                l.status == DeliveryLotStatus::Queued
                    && l.build_job_id.is_none()
                    && l.delivered_ship_id.is_none()
                    && l.advance_released
            })
    };
    let any_open_contract_scale = match active_corp_procurements {
        Some(ids) => ids
            .iter()
            .filter_map(|id| w.contracts.procurements.get(id))
            .any(is_open_contract_scale),
        None => w
            .contracts
            .procurements
            .values()
            .any(is_open_contract_scale),
    };
    if !any_open_contract_scale {
        return Ok(());
    }

    // Collect eligible open contracts sorted by deadline WITHOUT eagerly calling JIT quotes up front;
    // quote lazily per order ONLY while `free_berths_by_scale[sc_idx] > 0` (100% bit-exact, zero wasted quotes!).
    struct StageCandidate {
        id: String,
        blueprint: String,
        scale: YardScale,
        lots: Vec<String>,
    }
    let mut candidates: Vec<(u64, StageCandidate)> = {
        let c = &w.corps[cid];
        let iter_contracts: Vec<&ProcurementContract> = match active_corp_procurements {
            Some(ids) => ids
                .iter()
                .filter_map(|id| w.contracts.procurements.get(id))
                .filter(|p| {
                    p.seller_is_player_corp
                        && p.seller_id == c.id
                        && p.status == ProcurementStatus::Active
                        && p.deadline_day >= w.clock.day
                })
                .collect(),
            None => w
                .contracts
                .procurements
                .values()
                .filter(|p| {
                    p.seller_is_player_corp
                        && p.seller_id == c.id
                        && p.status == ProcurementStatus::Active
                        && p.deadline_day >= w.clock.day
                })
                .collect(),
        };
        iter_contracts
            .into_iter()
            .filter_map(|p| {
                let scale = p.hull_class.yard_scale();
                if free_berths_by_scale[yard_scale_idx(scale)] == 0 {
                    return None;
                }
                let lots: Vec<_> = p
                    .lots
                    .iter()
                    .filter(|l| {
                        l.status == DeliveryLotStatus::Queued
                            && l.build_job_id.is_none()
                            && l.delivered_ship_id.is_none()
                            && l.advance_released
                    })
                    .map(|l| l.lot_id.clone())
                    .collect();
                if lots.is_empty() {
                    return None;
                }
                let bp = c.blueprints.get(p.blueprint_id.as_ref()?)?;
                let berths = c.assembly_yards.get(&scale)?.berths;
                if bp.hull_class != p.hull_class || !bp.specs.valid || berths == 0 {
                    return None;
                }
                Some((
                    p.deadline_day,
                    StageCandidate {
                        id: p.id.clone(),
                        blueprint: bp.id.clone(),
                        scale,
                        lots,
                    },
                ))
            })
            .collect()
    };
    candidates.sort_by_key(|(deadline, _)| *deadline);

    let buyer = AccountId::Corp(cid.into());
    let (host_pid_owned, hq_sys_owned) = {
        let c = &w.corps[cid];
        (c.host_polity_id.clone(), c.hq_system_id.clone())
    };
    let mut shared_plan_ctx: Option<crate::v2::mobilization::OwnedDomesticPlanCtx> = None;
    for (_, order) in candidates {
        let sc_idx = yard_scale_idx(order.scale);
        if free_berths_by_scale[sc_idx] == 0 {
            continue;
        }
        let ctx_ref = shared_plan_ctx.get_or_insert_with(|| {
            crate::v2::mobilization::OwnedDomesticPlanCtx::build(w, &host_pid_owned, &hq_sys_owned)
        });
        let mut first_quote = Some(quote_ship_build_jit_daily_with_plan_ctx(
            w,
            cid,
            &order.blueprint,
            Some(&order.id),
            None,
            DOMESTIC,
            Some(ctx_ref),
        ));
        if first_quote
            .as_ref()
            .is_some_and(|q| q.hq_blockaded || q.material_lines.is_empty())
        {
            continue;
        }
        for lot in &order.lots {
            if free_berths_by_scale[sc_idx] == 0 {
                break;
            }
            let quote = match first_quote.take() {
                Some(q) => q,
                None => {
                    let ctx_ref = shared_plan_ctx.get_or_insert_with(|| {
                        crate::v2::mobilization::OwnedDomesticPlanCtx::build(
                            w,
                            &host_pid_owned,
                            &hq_sys_owned,
                        )
                    });
                    quote_ship_build_jit_daily_with_plan_ctx(
                        w,
                        cid,
                        &order.blueprint,
                        Some(&order.id),
                        None,
                        DOMESTIC,
                        Some(ctx_ref),
                    )
                }
            };
            let limit = committed_cash(w, &w.corps[cid]);
            if !(quote.valid || quote.can_stage) || quote.grand_total_cash_due > limit {
                break;
            }
            let before = w.ledger.balance(&buyer);
            let expected_hash = quote.quote_hash.clone();
            let receipt = start_ship_build_v2_daily(
                w,
                cid,
                &order.blueprint,
                Some(&order.id),
                Some(lot),
                None,
                None,
                None,
                Some(DOMESTIC),
                Some(limit),
                Some(&expected_hash),
                Some(quote),
            )?;
            shared_plan_ctx = None;
            free_berths_by_scale[sc_idx] = free_berths_by_scale[sc_idx].saturating_sub(1);
            first_quote = None;
            let paid = before - w.ledger.balance(&buyer);
            if paid > Milli::ZERO {
                let counter = w.ledger.yard_batches.entry(cid.into()).or_default();
                counter.0 += 1;
                counter.1 += paid;
            }
            notes.push(receipt);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> WorldV2 {
        let mut w = crate::v2::engine::new_world_v2(
            "yard".into(),
            &GalaxySpec {
                map_seed: "yard".into(),
                empire_count: 2,
                ..Default::default()
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = w.player_corp_id.clone();
        let host = w.player_polity_id.clone();
        let bp = "bp_corvette_mk1";
        let s = w
            .corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .get_mut(bp)
            .unwrap();
        s.specs.material_bom = BTreeMap::from([("energy".into(), Milli::from_int(1))]);
        w.assets
            .add_stock(
                OwnerId::Market(host.clone()),
                LocationId::System(w.polities[&host].capital_system_id.clone()),
                ItemKey::resource("energy"),
                None,
                Milli::from_int(10),
            )
            .unwrap();
        w.contracts.procurements.insert(
            "order".into(),
            ProcurementContract {
                id: "order".into(),
                buyer_polity: host,
                seller_id: cid,
                seller_is_player_corp: true,
                blueprint_id: Some(bp.into()),
                hull_class: HullClass::Corvette,
                total_price: Milli::from_int(4000),
                tax_bp_at_award: 0,
                deadline_day: w.clock.day + DAYS_PER_MONTH_V2 * 2,
                is_requisition: false,
                status: ProcurementStatus::Active,
                settlement_mode: Default::default(),
                milestone_schedule: None,
                spec_revision: 0,
                law_epoch: 0,
                lots: (0..3)
                    .map(|n| DeliveryLot {
                        lot_id: format!("lot{n}"),
                        contract_id: "order".into(),
                        unit_price: Milli::from_int(1000),
                        advance_released: true,
                        progress_released: true,
                        retention_released: true,
                        build_job_id: None,
                        delivered_ship_id: None,
                        status: if n == 0 {
                            DeliveryLotStatus::InProduction
                        } else {
                            DeliveryLotStatus::Queued
                        },
                    })
                    .collect(),
            },
        );
        w
    }
    #[test]
    fn staged_contract_deducts_running_keels_and_never_pays_twice() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let host = w.player_polity_id.clone();
        let acc = AccountId::Corp(cid.clone());
        let cash = w.ledger.balance(&acc);
        let before = w.ledger.cumulative_external_flow;
        assert_eq!(contract_demand(&w, &host)["energy"].0, Milli::from_int(1));
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let (count, paid) = w.ledger.yard_batches[&cid];
        assert_eq!(count, 2);
        assert_eq!(w.ledger.balance(&acc), cash - paid);
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 2);
        assert!(w.contracts.procurements["order"]
            .lots
            .iter()
            .all(|l| l.status == DeliveryLotStatus::InProduction));
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert!(contract_demand(&w, &host).is_empty());
        assert!(w.corps[&cid]
            .shipyard_jobs
            .iter()
            .all(|j| j.materials_due.is_empty()));
        assert_eq!(w.ledger.yard_batches[&cid], (count, paid));
        assert_eq!(w.ledger.balance(&acc), cash - paid);
        assert_eq!(w.ledger.cumulative_external_flow, before);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn single_queued_keel_starts_once() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        w.contracts
            .procurements
            .get_mut("order")
            .unwrap()
            .lots
            .drain(..2);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let cash = w.ledger.balance(&AccountId::Corp(cid.clone()));
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 1);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 1);
        assert_eq!(w.ledger.balance(&AccountId::Corp(cid)), cash);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn prepaid_missing_inputs_remain_in_demand_until_delivery() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        w.contracts
            .procurements
            .get_mut("order")
            .unwrap()
            .lots
            .drain(..2);
        let market = OwnerId::Market(id.clone());
        let loc = LocationId::System(w.polities[&id].capital_system_id.clone());
        let energy = ItemKey::resource("energy");
        let withheld = w.assets.stock(&market, &loc, &energy, None);
        w.assets
            .remove_stock(&market, &loc, &energy, None, withheld)
            .unwrap();
        for pl in w.galaxy.planets.values_mut() {
            if let Some(f) = pl.dev.firms.get_mut(&FirmSector::EnergyGrid) {
                f.output_inventory.remove("energy");
            }
        }
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let acc = AccountId::Corp(cid.clone());
        let cash = w.ledger.balance(&acc);
        let bill = locked_supply::account(&w.corps[&cid].shipyard_jobs[0].id);
        assert!(w.ledger.balance(&bill) > Milli::ZERO);
        assert_eq!(contract_demand(&w, &id)["energy"].0, Milli::from_int(1));
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(w.ledger.balance(&acc), cash);
        w.assets
            .add_stock(market, loc, energy, None, withheld)
            .unwrap();
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert!(contract_demand(&w, &id).is_empty());
        assert!(!w.ledger.balances.contains_key(&bill));
        assert_eq!(w.ledger.balance(&acc), cash);
        w.ledger.verify_invariants().unwrap();
    }
    #[test]
    fn advance_procurement_preserves_reserves() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        w.corps.get_mut(&cid).unwrap().wages_payable =
            w.ledger.balance(&AccountId::Corp(cid.clone()));
        let before = w.ledger.tx_count;
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(before, w.ledger.tx_count);
        assert!(!w.ledger.yard_batches.contains_key(&cid));
    }
    #[test]
    fn partial_refund_survives_reload_and_spot_fills_only_the_gap() {
        let mut w = world();
        let id = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let cash = AccountId::Corp(cid.clone());
        w.contracts
            .procurements
            .get_mut("order")
            .unwrap()
            .lots
            .drain(..2);
        let market = OwnerId::Market(id.clone());
        let loc = LocationId::System(w.polities[&id].capital_system_id.clone());
        let energy = ItemKey::resource("energy");
        let withheld = w.assets.stock(&market, &loc, &energy, None) - Milli(500);
        w.assets
            .remove_stock(&market, &loc, &energy, None, withheld)
            .unwrap();
        for pl in w.galaxy.planets.values_mut() {
            if let Some(f) = pl.dev.firms.get_mut(&FirmSector::EnergyGrid) {
                f.output_inventory.remove("energy");
            }
        }
        let before = w.ledger.balance(&cash);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let paid = w.ledger.balance(&cash);
        w.clock.day += DAYS_PER_MONTH_V2;
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let job = &w.corps[&cid].shipyard_jobs[0];
        assert_eq!(job.materials_due["energy"], Milli(500));
        assert!(!job.spot_replacement);
        let refund = Milli(job.materials_prepaid["energy"].raw() / 2);
        assert!(refund > Milli::ZERO);
        assert_eq!(paid, w.ledger.balance(&cash));
        w.clock.day += DAYS_PER_MONTH_V2;
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(paid + refund, w.ledger.balance(&cash));
        let job = &mut w.corps.get_mut(&cid).unwrap().shipyard_jobs[0];
        *job = serde_json::from_slice(&serde_json::to_vec(&*job).unwrap()).unwrap();
        assert!(job.spot_replacement);
        stage(&mut w, &cid, &mut vec![]).unwrap();
        assert_eq!(paid + refund, w.ledger.balance(&cash));
        w.assets
            .add_stock(market.clone(), loc.clone(), energy.clone(), None, withheld)
            .unwrap();
        stage(&mut w, &cid, &mut vec![]).unwrap();
        let job = &w.corps[&cid].shipyard_jobs[0];
        assert!(job.materials_due.is_empty());
        assert_eq!(
            w.assets.stock(&market, &loc, &energy, None),
            withheld - Milli(500)
        );
        assert_eq!(before - w.ledger.balance(&cash), job.bom_cost_paid);
        w.ledger.verify_invariants().unwrap();
    }
}
