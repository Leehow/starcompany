//! Sovereign operating reserves and settlement of completed subcontract lots.
use super::{banking, mobilization, types::*, vic3_economy::domestic_price};
use crate::{hooks::CoreError, milli::Milli};
use std::collections::{BTreeMap, BTreeSet};

#[inline]
fn pf_rule_i64_ptrs(
    w: &WorldV2,
    contracts_ptr: &str,
    banking_alias: Option<&str>,
    data_ptr: &str,
    fallback: i64,
) -> i64 {
    if let Some(luts) = w.try_luts() {
        if let Some(v) = luts
            .rule_at(contracts_ptr)
            .and_then(serde_json::Value::as_i64)
        {
            return v;
        }
        if let Some(alias) = banking_alias {
            if let Some(v) = luts.rule_at(alias).and_then(serde_json::Value::as_i64) {
                return v;
            }
        }
    }
    w.data().i64_at(data_ptr, fallback)
}

pub(super) fn settle_yard(
    w: &mut WorldV2,
    contract: &ProcurementContract,
    specs: &FrozenShipSpecs,
    proceeds: Milli,
    supplier: Option<(OwnerId, Milli)>,
    prepaid: Option<Milli>,
) -> Result<(), CoreError> {
    let rules_data = w.data_arc();
    let id = &super::contracts::producer(contract).to_owned();
    let yard = AccountId::NpcEco(contract.seller_id.clone());
    let households = AccountId::Households(id.clone());
    let avail_yard = w.ledger.balance(&yard);
    let sector = FirmSector::HeavyAlloy;
    let rate = w
        .polities
        .get(id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp_with_data(&rules_data));

    let (has_supplier, sup_cid_opt, sup_price) = match supplier {
        Some((OwnerId::Corp(cid), price)) => (true, Some(cid), price),
        _ => (false, None, Milli::ZERO),
    };
    let (has_prepaid, prepaid_val) = match prepaid {
        Some(materials) => (true, materials),
        None => (false, Milli::ZERO),
    };

    // Zero-Lua daily-safe settlement matching `finance_and_contracts.lua::evaluate_npc_yard_settlement`.
    let wage_rate = pf_rule_i64_ptrs(
        w,
        "/contracts_daily/public_finance/npc_yard_labor_wage_milli",
        None,
        "/economy/finance_contracts_supply/public_finance/npc_yard_labor_wage_milli",
        60,
    );
    let avail = avail_yard.raw().max(0);
    let proc_raw = proceeds.raw().max(0);
    let labor_bill = i64::from(specs.labor_hours).saturating_mul(wage_rate);

    let (pay_sup_raw, wages_raw, local_parts_raw, rem_proceeds, cost) = if has_supplier {
        let ps = sup_price.raw().max(0).min(avail);
        let rem = ps.max(proc_raw.min(avail));
        (ps, 0, 0, rem, ps)
    } else if has_prepaid {
        let mat_paid = prepaid_val.raw().max(0).min(proc_raw);
        let rem = avail.min((proc_raw - mat_paid).max(0));
        let wg = rem.min(labor_bill);
        (0, wg, 0, rem, wg)
    } else {
        let rem = proc_raw.min(avail);
        let cst = rem.min(specs.estimated_cost.raw().max(0));
        let wg = cst.min(labor_bill);
        let lp = (cst - wg).max(0);
        (0, wg, lp, rem, cst)
    };

    let profit = (rem_proceeds - cost).max(0);
    let tax_raw = ((profit as i128 * i128::from(rate)) / 10_000) as i64;
    let div_raw = (profit - tax_raw).max(0);

    let pay_supplier = Milli(pay_sup_raw);
    let wages = Milli(wages_raw);
    let local_parts = Milli(local_parts_raw);
    let tax = Milli(tax_raw);
    let dividend = Milli(div_raw);

    if let Some(cid) = sup_cid_opt {
        if pay_supplier > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::Corp(cid.clone()),
                pay_supplier,
                "总包船厂采购现舰",
                None,
            )?;
        }
        if let Some(c) = w.corps.get_mut(&cid) {
            c.monthly_revenue_acc += pay_supplier;
            c.total_deliveries += 1;
        }
    } else if has_prepaid {
        if wages > Milli::ZERO {
            w.ledger
                .transfer(yard.clone(), households.clone(), wages, "长单总装与检验", None)?;
            mobilization::withhold(w, id, wages)?;
        }
    } else {
        if local_parts > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::DomesticCorpPool(id.clone()),
                local_parts,
                "总包船厂本地配套采购",
                None,
            )?;
        }
        if wages > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                households.clone(),
                wages,
                "总包船厂装配人工",
                None,
            )?;
            mobilization::withhold(w, id, wages)?;
        }
    }

    if tax > Milli::ZERO {
        w.ledger.transfer(
            yard.clone(),
            AccountId::NpcEco(format!("yard_profit_tax:{id}")),
            tax,
            "总包船厂已交付批次利润税",
            None,
        )?;
    }
    if dividend > Milli::ZERO {
        w.ledger
            .transfer(yard, households, dividend, "总包船厂税后分红", None)?;
    }
    Ok(())
}

// The engine clears the monthly report before settlement. Keep tax payable
// separately from advances so same-month deliveries are counted exactly once.
pub(super) fn remit_yard_tax(w: &mut WorldV2) -> Result<(), CoreError> {
    for (id, p) in &mut w.polities {
        let payable = AccountId::NpcEco(format!("yard_profit_tax:{id}"));
        let tax = w.ledger.balance(&payable);
        if tax.raw() > 0 {
            w.ledger.transfer(
                payable,
                AccountId::Polity(id.clone()),
                tax,
                "总包船厂按月汇缴利润税",
                None,
            )?;
            p.last_monthly_tax_revenue += tax;
            p.last_domestic_corp_tax += tax;
        }
    }
    Ok(())
}

#[inline]
fn component_category_idx(cat: ComponentCategory) -> usize {
    match cat {
        ComponentCategory::Thruster => 0,
        ComponentCategory::Reactor => 1,
        ComponentCategory::HullShell => 2,
        ComponentCategory::Cabin => 3,
        ComponentCategory::Control => 4,
        ComponentCategory::Radiator => 5,
        ComponentCategory::Weapon => 6,
    }
}

#[inline]
fn hull_class_idx(hc: HullClass) -> usize {
    match hc {
        HullClass::Corvette => 0,
        HullClass::Destroyer => 1,
        HullClass::Cruiser => 2,
        HullClass::Battleship => 3,
        HullClass::Mining => 4,
        HullClass::Freighter => 5,
        HullClass::Colony => 6,
        HullClass::Survey => 7,
    }
}

#[derive(Clone, Copy)]
struct SlaUpkeepBaseValues {
    parts_floor_bp: i64,
    part_unit_upkeep: [i64; 7],
    hull_base_sla: [Milli; 8],
    titan_base_sla: Milli,
    eff_rel_min_bp: i64,
    eff_rel_max_bp: i64,
}

impl SlaUpkeepBaseValues {
    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: &sc_v2_data::ops::lut::BakedLutBank,
    ) -> Self {
        thread_local! {
            static SLA_BASE_CACHE: std::cell::RefCell<
                Option<(String, usize, SlaUpkeepBaseValues)>,
            > = const { std::cell::RefCell::new(None) };
        }
        let luts_ptr = luts as *const sc_v2_data::ops::lut::BakedLutBank as usize;
        if let Some(hit) = SLA_BASE_CACHE.with(|c| {
            let b = c.borrow();
            if let Some((ref bh, lp, cfg)) = *b {
                if bh == &data.bundle_hash && lp == luts_ptr {
                    return Some(cfg);
                }
            }
            None
        }) {
            return hit;
        }
        let parts_floor_bp = luts.rule_i64(
            "/banking_daily/pf_parts_sla_floor_bp",
            data.i64_at(
                "/economy/finance_contracts_supply/public_finance/parts_sla_floor_bp",
                13_500,
            ),
        );
        let part_unit_upkeep = [
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::Thruster),
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::Reactor),
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::HullShell),
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::Cabin),
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::Control),
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::Radiator),
            base_part_unit_monthly_upkeep_milli_with_data(data, ComponentCategory::Weapon),
        ];
        let hull_base_sla = [
            base_hull_monthly_sla_milli_with_data(data, HullClass::Corvette, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Destroyer, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Cruiser, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Battleship, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Mining, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Freighter, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Colony, false),
            base_hull_monthly_sla_milli_with_data(data, HullClass::Survey, false),
        ];
        let titan_base_sla =
            base_hull_monthly_sla_milli_with_data(data, HullClass::Battleship, true);
        let cfg = &data.maintenance_and_reliability.reliability_upkeep;
        let built = Self {
            parts_floor_bp,
            part_unit_upkeep,
            hull_base_sla,
            titan_base_sla,
            eff_rel_min_bp: cfg.eff_rel_min_bp,
            eff_rel_max_bp: cfg.eff_rel_max_bp,
        };
        SLA_BASE_CACHE.with(|c| {
            *c.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, built));
        });
        built
    }
}

struct SlaUpkeepTables<'a> {
    base: SlaUpkeepBaseValues,
    rel_upkeep_lut: Option<&'a sc_v2_data::ops::lut::BakedLut1D>,
}

impl<'a> SlaUpkeepTables<'a> {
    fn new(
        data: &'a sc_v2_data::types::CompiledV2Data,
        luts: &'a sc_v2_data::ops::lut::BakedLutBank,
    ) -> Self {
        Self {
            base: SlaUpkeepBaseValues::from_bundle(data, luts),
            rel_upkeep_lut: luts.extra_1d.get("reliability_upkeep_mult_1d"),
        }
    }

    #[inline]
    fn ship_sla(
        &self,
        ship: &ShipInstance,
        m: &ShipMaintenanceLedgerRecord,
        is_titan: bool,
    ) -> Milli {
        let mut billable_parts_base_sum: i64 = 0;
        for part in &m.active_parts {
            if part.condition.bills_monthly_upkeep() {
                billable_parts_base_sum += self.base.part_unit_upkeep
                    [component_category_idx(part.category)]
                .saturating_mul(i64::from(part.quantity.max(1)));
            }
        }
        let hull_base = if is_titan {
            self.base.titan_base_sla
        } else {
            self.base.hull_base_sla[hull_class_idx(ship.specs.hull_class)]
        };
        let parts_floor = Milli(
            ((billable_parts_base_sum as i128 * self.base.parts_floor_bp as i128) / 10_000) as i64,
        );
        let data_base_sla = hull_base.max(parts_floor);
        let eff_rel =
            (m.hull_reliability_bp as i64).clamp(self.base.eff_rel_min_bp, self.base.eff_rel_max_bp);
        let rel_mult_bp = self
            .rel_upkeep_lut
            .expect("validated reliability_upkeep_mult_1d curve")
            .eval(eff_rel) as i64;
        let projected_sla = data_base_sla.mul_bp(rel_mult_bp);
        m.last_month_sla_due.max(data_base_sla).max(projected_sla)
    }
}

fn collect_titan_blueprint_ids(w: &WorldV2) -> BTreeSet<&str> {
    let mut ids = BTreeSet::new();
    for c in w.corps.values() {
        for (bp_id, bp) in &c.blueprints {
            if bp
                .block_layout
                .as_ref()
                .is_some_and(|l| l.chassis == super::ship_blocks::BlockChassisTier::Titan)
            {
                ids.insert(bp_id.as_str());
            }
        }
    }
    ids
}

pub(super) fn compute_sla_upkeep(w: &WorldV2, p: &PolityState) -> Milli {
    if w.assets.ship_maintenance.is_empty() {
        return Milli::ZERO;
    }
    let data = w.data();
    let luts = w.luts();
    let tables = SlaUpkeepTables::new(data, luts);
    let has_ship_layouts = !w.assets.ship_block_layouts.is_empty();
    let titan_bp_ids = collect_titan_blueprint_ids(w);

    let mut total = Milli::ZERO;
    for (sid, m) in &w.assets.ship_maintenance {
        let Some(ship) = w.assets.ships.get(sid) else {
            continue;
        };
        if ship.hp_milli <= 0 {
            continue;
        }
        let OwnerId::Polity(ref pid) = ship.owner else {
            continue;
        };
        if pid != &p.id {
            continue;
        }
        let is_titan = (has_ship_layouts
            && w.assets
                .ship_block_layouts
                .get(sid)
                .is_some_and(|l| l.chassis == super::ship_blocks::BlockChassisTier::Titan))
            || (!titan_bp_ids.is_empty() && titan_bp_ids.contains(ship.blueprint_id.as_str()));
        total += tables.ship_sla(ship, m, is_titan);
    }
    total
}

pub(super) fn compute_all_polity_sla_upkeeps(w: &WorldV2) -> BTreeMap<PolityId, Milli> {
    let mut totals: BTreeMap<PolityId, Milli> = BTreeMap::new();
    if w.assets.ship_maintenance.is_empty() {
        return totals;
    }
    let data = w.data();
    let luts = w.luts();
    let tables = SlaUpkeepTables::new(data, luts);
    let has_ship_layouts = !w.assets.ship_block_layouts.is_empty();
    let titan_bp_ids = collect_titan_blueprint_ids(w);

    for (sid, m) in &w.assets.ship_maintenance {
        let Some(ship) = w.assets.ships.get(sid) else {
            continue;
        };
        if ship.hp_milli <= 0 {
            continue;
        }
        let OwnerId::Polity(ref pid) = ship.owner else {
            continue;
        };
        let is_titan = (has_ship_layouts
            && w.assets
                .ship_block_layouts
                .get(sid)
                .is_some_and(|l| l.chassis == super::ship_blocks::BlockChassisTier::Titan))
            || (!titan_bp_ids.is_empty() && titan_bp_ids.contains(ship.blueprint_id.as_str()));
        let ship_sla = tables.ship_sla(ship, m, is_titan);
        *totals.entry(pid.clone()).or_insert(Milli::ZERO) += ship_sla;
    }
    totals
}

fn fleet_ships_json(w: &WorldV2, p: &PolityState) -> Vec<serde_json::Value> {
    let owner = OwnerId::Polity(p.id.clone());
    w.assets
        .ships
        .values()
        .filter(|s| s.owner == owner && s.fleet_id.is_some())
        .map(|ship| {
            serde_json::json!({
                "supply_per_day_milli": ship.specs.supply_per_day_milli,
                "crew_nominal": ship.specs.crew_nominal,
                "reliability_bp": ship.specs.reliability_bp,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct PublicFinanceUpkeepCfg {
    e_div: i64,
    e_min: i64,
    f_per_1k: i64,
    a_add: i64,
    a_div: i64,
    month_days: i64,
}

impl PublicFinanceUpkeepCfg {
    fn from_world(w: &WorldV2) -> Self {
        thread_local! {
            static PF_CFG_CACHE: std::cell::RefCell<
                Option<(String, Option<usize>, PublicFinanceUpkeepCfg)>,
            > = const { std::cell::RefCell::new(None) };
        }
        let data = w.data();
        let luts_ptr = w
            .try_luts()
            .map(|l| l as *const sc_v2_data::ops::lut::BakedLutBank as usize);
        if let Some(hit) = PF_CFG_CACHE.with(|c| {
            let b = c.borrow();
            if let Some((ref bh, lp, cfg)) = *b {
                if bh == &data.bundle_hash && lp == luts_ptr {
                    return Some(cfg);
                }
            }
            None
        }) {
            return hit;
        }
        let cfg = Self {
            e_div: pf_rule_i64_ptrs(
                w,
                "/contracts_daily/public_finance/ship_daily_energy_supply_div",
                Some("/banking_daily/pf_ship_daily_energy_supply_div"),
                "/economy/finance_contracts_supply/public_finance/ship_daily_energy_supply_div",
                12,
            )
            .max(1),
            e_min: pf_rule_i64_ptrs(
                w,
                "/contracts_daily/public_finance/ship_daily_min_energy_milli",
                Some("/banking_daily/pf_ship_daily_min_energy_milli"),
                "/economy/finance_contracts_supply/public_finance/ship_daily_min_energy_milli",
                50,
            ),
            f_per_1k: pf_rule_i64_ptrs(
                w,
                "/contracts_daily/public_finance/ship_daily_food_per_1k_crew_milli",
                Some("/banking_daily/pf_ship_daily_food_per_1k_crew_milli"),
                "/economy/finance_contracts_supply/public_finance/ship_daily_food_per_1k_crew_milli",
                8,
            ),
            a_add: pf_rule_i64_ptrs(
                w,
                "/contracts_daily/public_finance/ship_daily_alloys_round_add",
                Some("/banking_daily/pf_ship_daily_alloys_round_add"),
                "/economy/finance_contracts_supply/public_finance/ship_daily_alloys_round_add",
                40_000,
            ),
            a_div: pf_rule_i64_ptrs(
                w,
                "/contracts_daily/public_finance/ship_daily_alloys_div",
                Some("/banking_daily/pf_ship_daily_alloys_div"),
                "/economy/finance_contracts_supply/public_finance/ship_daily_alloys_div",
                80_000,
            )
            .max(1),
            month_days: pf_rule_i64_ptrs(
                w,
                "/contracts_daily/public_finance/month_days",
                Some("/banking_daily/pf_month_days"),
                "/economy/finance_contracts_supply/public_finance/month_days",
                30,
            )
            .max(1),
        };
        PF_CFG_CACHE.with(|c| {
            *c.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, cfg));
        });
        cfg
    }
}

/// Fused single-pass lockstep computation of BOTH `sla_upkeep` and `reserve` for every polity
/// (1 lockstep walk over `ships` + `ship_maintenance`, ZERO `ships.get(sid)` lookups!).
pub(super) fn compute_all_polity_daily_sla_and_reserves(
    w: &WorldV2,
) -> (BTreeMap<PolityId, Milli>, BTreeMap<PolityId, Milli>) {
    use super::vic3_economy::mul_milli;
    let cfg = PublicFinanceUpkeepCfg::from_world(w);
    let has_maint = !w.assets.ship_maintenance.is_empty();
    let tables = has_maint.then(|| SlaUpkeepTables::new(w.data(), w.luts()));
    let has_ship_layouts = has_maint && !w.assets.ship_block_layouts.is_empty();
    let titan_bp_ids = if has_maint {
        collect_titan_blueprint_ids(w)
    } else {
        BTreeSet::new()
    };

    let mut sla_map: BTreeMap<PolityId, Milli> = BTreeMap::new();
    let mut upkeep_qty: BTreeMap<&str, (Milli, Milli, Milli)> = BTreeMap::new();
    let mut maint_iter = w.assets.ship_maintenance.iter().peekable();

    for (sid, ship) in &w.assets.ships {
        let mut maint_rec: Option<&ShipMaintenanceLedgerRecord> = None;
        if has_maint {
            while let Some(&(msid, m)) = maint_iter.peek() {
                match msid.cmp(sid) {
                    std::cmp::Ordering::Less => {
                        maint_iter.next();
                    }
                    std::cmp::Ordering::Equal => {
                        maint_rec = Some(m);
                        maint_iter.next();
                        break;
                    }
                    std::cmp::Ordering::Greater => break,
                }
            }
        }
        let OwnerId::Polity(ref pid) = ship.owner else {
            continue;
        };
        if let (Some(m), Some(ref tbl)) = (maint_rec, &tables) {
            if ship.hp_milli > 0 {
                let is_titan = (has_ship_layouts
                    && w.assets
                        .ship_block_layouts
                        .get(sid)
                        .is_some_and(|l| l.chassis == super::ship_blocks::BlockChassisTier::Titan))
                    || (!titan_bp_ids.is_empty()
                        && titan_bp_ids.contains(ship.blueprint_id.as_str()));
                let ship_sla = tbl.ship_sla(ship, m, is_titan);
                *sla_map.entry(pid.clone()).or_insert(Milli::ZERO) += ship_sla;
            }
        }
        if ship.fleet_id.is_some() {
            let sup = ship.specs.supply_per_day_milli;
            let crew = i64::from(ship.specs.crew_nominal);
            let rel = i64::from(ship.specs.reliability_bp.min(10_000));
            let e = Milli((sup / cfg.e_div).max(cfg.e_min));
            let f = Milli((crew * cfg.f_per_1k + 999) / 1_000);
            let a = Milli((sup * (10_000 - rel) + cfg.a_add) / cfg.a_div);
            let slot = upkeep_qty
                .entry(pid.as_str())
                .or_insert((Milli::ZERO, Milli::ZERO, Milli::ZERO));
            slot.0 += f;
            slot.1 += e;
            slot.2 += a;
        }
    }

    let mut reserves: BTreeMap<PolityId, Milli> = BTreeMap::new();
    for pid in w.polities.keys() {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        let (food, energy, alloys) = upkeep_qty
            .get(pid.as_str())
            .copied()
            .unwrap_or((Milli::ZERO, Milli::ZERO, Milli::ZERO));
        let daily = mul_milli(food, domestic_price(w, pid, "food"))
            + mul_milli(energy, domestic_price(w, pid, "energy"))
            + mul_milli(alloys, domestic_price(w, pid, "alloys"));
        let sla = sla_map.get(pid).copied().unwrap_or(Milli::ZERO);
        let monthly_up = Milli(daily.raw().saturating_mul(cfg.month_days)) + sla;
        let payable = mobilization::bond_payable_soon(w, pid);
        reserves.insert(pid.clone(), payable + monthly_up);
    }
    (sla_map, reserves)
}

/// Zero-Lua daily-safe fleet upkeep projection consuming shared `/contracts_daily/public_finance/*`
/// and `/banking_daily/pf_*` rules (`DailyLuaCalls == 0` inside `ai::react_daily`, identical to
/// `finance_and_contracts.lua::evaluate_polity_upkeep_and_payroll`).
fn monthly_upkeep_with_sla(w: &WorldV2, p: &PolityState, sla_upkeep: Milli) -> Milli {
    use super::vic3_economy::mul_milli;
    let cfg = PublicFinanceUpkeepCfg::from_world(w);

    let mut food = Milli::ZERO;
    let mut energy = Milli::ZERO;
    let mut alloys = Milli::ZERO;
    for ship in w.assets.ships.values() {
        if ship.fleet_id.is_none() {
            continue;
        }
        let OwnerId::Polity(ref pid) = ship.owner else {
            continue;
        };
        if pid != &p.id {
            continue;
        }
        let sup = ship.specs.supply_per_day_milli;
        let crew = i64::from(ship.specs.crew_nominal);
        let rel = i64::from(ship.specs.reliability_bp.min(10_000));
        energy += Milli((sup / cfg.e_div).max(cfg.e_min));
        food += Milli((crew * cfg.f_per_1k + 999) / 1_000);
        alloys += Milli((sup * (10_000 - rel) + cfg.a_add) / cfg.a_div);
    }
    let daily = mul_milli(food, domestic_price(w, &p.id, "food"))
        + mul_milli(energy, domestic_price(w, &p.id, "energy"))
        + mul_milli(alloys, domestic_price(w, &p.id, "alloys"));
    Milli(daily.raw().saturating_mul(cfg.month_days)) + sla_upkeep
}

pub(super) fn recurring_expense_with_sla(w: &WorldV2, p: &PolityState, sla_upkeep: Milli) -> Milli {
    let admin = w
        .governance
        .planets
        .values()
        .filter(|r| {
            w.galaxy
                .planets
                .get(&r.planet_id)
                .is_some_and(|pl| pl.owner_polity.as_ref() == Some(&p.id))
        })
        .fold(Milli::ZERO, |total, r| total + r.last_admin_cost);
    let security_paid = w
        .ledger
        .mobilization
        .get(&p.id)
        .map_or(Milli::ZERO, |b| {
            b.policy
                .planets
                .values()
                .fold(Milli::ZERO, |a, v| a + v.paid)
        });
    // Include active 5-discipline social academy budget + active social institution upkeep
    // so Lord's recurring monthly expense forecast truthfully reflects actual monthly burn!
    let (academy_budget, inst_upkeep) = w
        .society
        .polities
        .get(&p.id)
        .map(|ps| {
            let acad_cr: i64 = ps
                .research_plan
                .discipline_budgets_cr
                .values()
                .copied()
                .filter(|&v| v > 0)
                .sum();
            let mut inst_cr = 0i64;
            for rt_id in ps.enacted_by_domain.values() {
                if let Some(rt) = ps.institution_runtimes.get(rt_id) {
                    if rt.lifecycle
                        == crate::v2::society::institutions::InstitutionLifecycle::Enacted
                    {
                        if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                            let base_cost = crate::v2::society::institutions::aggregate_axes_from_data(
                                w.data(),
                                &bp.axes,
                            )
                            .map(|a| (8 + a.cost_bp / 280 + (bp.method_dag.nodes.len() as i64) * 5).max(5))
                            .unwrap_or(5);
                            inst_cr += base_cost;
                        }
                    }
                }
            }
            (Milli::from_int(acad_cr), Milli::from_int(inst_cr))
        })
        .unwrap_or((Milli::ZERO, Milli::ZERO));
    admin
        + monthly_upkeep_with_sla(w, p, sla_upkeep)
        + p.fiscal.rd_monthly_subsidy
        + mobilization::debt_service(w, &p.id)
        + security_paid
        + academy_budget
        + inst_upkeep
}

pub(super) fn recurring_expense(w: &WorldV2, p: &PolityState) -> Milli {
    recurring_expense_with_sla(w, p, compute_sla_upkeep(w, p))
}

pub(super) fn monthly_savings_with_sla(w: &WorldV2, p: &PolityState, sla_upkeep: Milli) -> Milli {
    (p.last_monthly_tax_revenue - recurring_expense_with_sla(w, p, sla_upkeep)).max(Milli::ZERO)
}

#[allow(dead_code)]
pub(super) fn monthly_savings(w: &WorldV2, p: &PolityState) -> Milli {
    monthly_savings_with_sla(w, p, compute_sla_upkeep(w, p))
}

pub(super) fn reserve_with_sla(w: &WorldV2, p: &PolityState, sla_upkeep: Milli) -> Milli {
    mobilization::bond_payable_soon(w, &p.id) + monthly_upkeep_with_sla(w, p, sla_upkeep)
}

pub(super) fn reserve(w: &WorldV2, p: &PolityState) -> Milli {
    reserve_with_sla(w, p, compute_sla_upkeep(w, p))
}

// Spread replenishment of the treasury over a quarter. A low household
// liquidity margin reduces the levy, even during a military emergency.
pub(super) fn payroll_plan_with_sla(
    w: &WorldV2,
    p: &PolityState,
    floor: Milli,
    next_order: Milli,
    sla_upkeep: Milli,
) -> Option<SeatCommand> {
    let (cur_tax_bp, cur_monthly_offer, last_tax) = mobilization::payroll_fields(w, &p.id);
    let gross = w
        .galaxy
        .planets
        .values()
        .filter(|pl| pl.owner_polity.as_ref() == Some(&p.id))
        .flat_map(|pl| pl.dev.firms.values())
        .map(|f| f.last_wage_cost.raw())
        .sum::<i64>();
    if gross <= 0 {
        return None;
    }
    let ships = fleet_ships_json(w, p);
    let cash = w.ledger.balance(&AccountId::Polity(p.id.clone()));
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_polity_upkeep_and_payroll",
        &serde_json::json!({
            "ships": ships,
            "food_price_milli": domestic_price(w, &p.id, "food").raw(),
            "energy_price_milli": domestic_price(w, &p.id, "energy").raw(),
            "alloys_price_milli": domestic_price(w, &p.id, "alloys").raw(),
            "sla_upkeep_milli": sla_upkeep.raw(),
            "gross_wages_milli": gross,
            "polity_cash_milli": cash.raw(),
            "floor_milli": floor.raw(),
            "next_order_milli": next_order.raw(),
            "last_monthly_tax_milli": p.last_monthly_tax_revenue.raw(),
            "last_payroll_tax_milli": last_tax.raw(),
            "household_surplus_milli": banking::surplus(w, &p.id).raw(),
            "max_tax_bp": FirmSector::HeavyAlloy.default_tax_bp_with_data(w.data()),
        }),
    )
    .ok()?;
    if lua_out["has_payroll_plan"].as_bool() != Some(true) {
        return None;
    }
    let tax_bp = lua_out["payroll_tax_bp"].as_u64()? as u16;
    (cur_tax_bp != tax_bp).then_some(SeatCommand::SetPayrollPlan {
        tax_bp,
        monthly_offer: cur_monthly_offer,
    })
}

#[allow(dead_code)]
pub(super) fn payroll_plan(
    w: &WorldV2,
    p: &PolityState,
    floor: Milli,
    next_order: Milli,
) -> Option<SeatCommand> {
    payroll_plan_with_sla(w, p, floor, next_order, compute_sla_upkeep(w, p))
}
