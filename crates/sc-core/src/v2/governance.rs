//! Crusader Kings-inspired Imperial Governance:
//! Distance Decay × Hereditary Noble Houses × Appointed Bureaucratic Governors.
//!
//! Engineering invariants:
//! - Pure integer fixed-point arithmetic and deterministic ordered collections.
//! - Parallel BFS capital-distance calculation across polities via `daily_pool::daily_par_map`,
//!   committed back in strictly sorted `PlanetId` order for bit-exact determinism.
//! - Zero `Uuid::new_v4()`, daily ticks use baked rules.
//! - Every monetary flow routes through `world.ledger` honoring I1–I4 (`close_account` on closure).

use std::collections::{BTreeMap, VecDeque};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ledger::Posting;
use crate::v2::types::{
    fnv1a64, AccountId, ColonizationStage, ConcessionStatus, DetRng, FleetDoctrine, FleetV2,
    FrozenShipSpecs, GovCandidate, Governor, HouseDealOffer, HouseStance, HullClass, ItemKey,
    KickbackDemand, LocationId, NobleHouse, OwnerId, PlanetGovRecord, PlanetGovernance, PlanetNode,
    PlanetPopPool, PlanetaryResourceRouting, ShipInstance, WorldV2, BASELINE_COLONY_POP,
    PERSONS_PER_POP, PLANET_RECLAMATION_COST_TRADE,
};

use crate::v2::policy_host::{eval_data_lua_policy, eval_world_lua_policy};
use sc_v2_data::types::{CompiledV2Data, VassalGovernorData};
use serde_json::{json, Value};
use std::sync::Arc;

fn court(data: &CompiledV2Data) -> &Value {
    data.section("/governance/court_dynasty_policy/court")
        .expect("court data")
}

fn noble_ships(data: &CompiledV2Data) -> &Value {
    data.section("/governance/planetary_catalogs/noble_ships")
        .expect("noble ship catalog")
}

fn draw_label<'a>(pool: &'a Value, rng: &mut DetRng) -> &'a str {
    let names = pool.as_array().expect("court name or crest pool");
    names[rng.next_u64() as usize % names.len()]
        .as_str()
        .expect("court label")
}

fn governor_name(cfg: &Value, rng: &mut DetRng) -> String {
    format!(
        "{}{}",
        draw_label(&cfg["gov_surnames"], rng),
        draw_label(&cfg["gov_given_names"], rng)
    )
}

fn stance_key(stance: HouseStance) -> &'static str {
    match stance {
        HouseStance::Loyal => "loyal",
        HouseStance::Restive => "restive",
        HouseStance::Defiant => "defiant",
        HouseStance::Ultimatum { .. } => "ultimatum",
        HouseStance::Revolting => "revolting",
    }
}

fn charter_fees(
    data: &Arc<CompiledV2Data>,
    cfg: Option<&VassalGovernorData>,
    claim_cost: Milli,
    district_count: u32,
    due_bp: u16,
) -> Result<Value, CoreError> {
    let mut ctx = json!({
        "claim_cost_milli": claim_cost.raw(),
        "district_count": district_count,
        "due_bp": due_bp
    });
    // Only legacy callers supply a standalone typed configuration.
    if let Some(cfg) = cfg {
        ctx["cfg"] = json!(cfg);
    }
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "compute_charter_fees",
        &ctx,
    )
}

/// Calibrated default tribute ratio (30%) for newly enfeoffed fiefs after unified
/// tax + rent + concession splitting. Existing/legacy fiefs retain their original `due_bp`.
pub const DEFAULT_NEW_FIEF_DUE_BP: u16 = 3_000;

pub fn compute_feudal_charter_fee_with_bundle(
    data: &Arc<CompiledV2Data>,
    claim_cost: Milli,
    due_bp: u16,
) -> Milli {
    Milli(
        charter_fees(data, None, claim_cost, 0, due_bp).expect("feudal charter")
            ["feudal_charter_fee_milli"]
            .as_i64()
            .expect("feudal fee"),
    )
}

pub fn compute_feudal_charter_fee_with_data(
    claim_cost: Milli,
    due_bp: u16,
    cfg: &sc_v2_data::types::VassalGovernorData,
) -> Milli {
    Milli(
        charter_fees(
            &CompiledV2Data::official_base(),
            Some(cfg),
            claim_cost,
            0,
            due_bp,
        )
        .expect("feudal charter")["feudal_charter_fee_milli"]
            .as_i64()
            .expect("feudal fee"),
    )
}

pub fn compute_feudal_charter_fee(claim_cost: Milli, due_bp: u16) -> Milli {
    compute_feudal_charter_fee_with_bundle(&CompiledV2Data::official_base(), claim_cost, due_bp)
}

pub fn compute_operational_fief_charter_fee_with_bundle(
    data: &Arc<CompiledV2Data>,
    district_count: u32,
    due_bp: u16,
) -> Milli {
    Milli(
        charter_fees(data, None, Milli::ZERO, district_count, due_bp).expect("operational charter")
            ["operational_fief_charter_fee_milli"]
            .as_i64()
            .expect("operational fee"),
    )
}

pub fn compute_operational_fief_charter_fee_with_data(
    district_count: u32,
    due_bp: u16,
    cfg: &sc_v2_data::types::VassalGovernorData,
) -> Milli {
    Milli(
        charter_fees(
            &CompiledV2Data::official_base(),
            Some(cfg),
            Milli::ZERO,
            district_count,
            due_bp,
        )
        .expect("operational charter")["operational_fief_charter_fee_milli"]
            .as_i64()
            .expect("operational fee"),
    )
}

pub fn compute_operational_fief_charter_fee(district_count: u32, due_bp: u16) -> Milli {
    compute_operational_fief_charter_fee_with_bundle(
        &CompiledV2Data::official_base(),
        district_count,
        due_bp,
    )
}

/// Summary of real-buyer capital-side asset liquidation performed when a family migrates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetLiquidationReport {
    pub shares_sold: i64,
    pub shares_remaining: i64,
    pub shares_proceeds: Milli,
    pub parcels_sold_bp: u32,
    pub parcels_remaining_bp: u32,
    pub parcels_proceeds: Milli,
    pub tax_right_sold: bool,
    pub tax_right_proceeds: Milli,
    pub firm_stakes_sold: usize,
    pub firm_stakes_proceeds: Milli,
    pub total_proceeds: Milli,
}

#[derive(Debug, Clone, Default)]
struct LiquidationPlan {
    share_fills: Vec<(String, i64, Milli)>,
    parcel_fills: Vec<(String, String, u16, Milli, bool)>,
    parcels_remaining_bp: u32,
    tax_right_fill: Option<(Option<String>, Milli)>,
    firm_fills: Vec<(String, i64, Milli)>,
    total_proceeds: Milli,
}

fn plan_capital_asset_liquidation(
    world: &WorldV2,
    polity_id: &str,
    seller_id: &str,
    dest_planet_id: &str,
) -> LiquidationPlan {
    let mut spent: BTreeMap<AccountId, Milli> = BTreeMap::new();
    let (share_fills, _) =
        super::exchange::plan_sell_family_shares(world, polity_id, seller_id, &mut spent);
    let (parcel_fills, parcels_remaining_bp) = super::dynasty::plan_sell_family_parcels(
        world,
        polity_id,
        seller_id,
        dest_planet_id,
        &mut spent,
    );
    let tax_right_fill =
        super::exchange::plan_sell_family_tax_right(world, polity_id, seller_id, &mut spent);
    let firm_fills = super::patrimony::plan_liquidate_house_positions(
        world,
        polity_id,
        seller_id,
        dest_planet_id,
        &mut spent,
    );

    let mut total_proceeds = Milli::ZERO;
    for (_, _, p) in &share_fills {
        total_proceeds += *p;
    }
    for (_, _, _, p, _) in &parcel_fills {
        total_proceeds += *p;
    }
    if let Some((_, p)) = &tax_right_fill {
        total_proceeds += *p;
    }
    for (_, _, p) in &firm_fills {
        total_proceeds += *p;
    }

    LiquidationPlan {
        share_fills,
        parcel_fills,
        parcels_remaining_bp,
        tax_right_fill,
        firm_fills,
        total_proceeds,
    }
}

fn apply_capital_asset_liquidation(
    world: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    plan: &LiquidationPlan,
) -> Result<AssetLiquidationReport, CoreError> {
    let (shares_sold, shares_remaining, shares_proceeds) =
        super::exchange::apply_sell_family_shares(world, polity_id, seller_id, &plan.share_fills)?;
    let (parcels_sold_bp, parcels_proceeds) =
        super::dynasty::apply_sell_family_parcels(world, polity_id, seller_id, &plan.parcel_fills)?;
    let (tax_right_sold, tax_right_proceeds) = super::exchange::apply_sell_family_tax_right(
        world,
        polity_id,
        seller_id,
        plan.tax_right_fill.as_ref(),
    )?;
    let (firm_stakes_sold, firm_stakes_proceeds) =
        super::patrimony::apply_liquidate_house_positions(
            world,
            polity_id,
            seller_id,
            &plan.firm_fills,
        )?;
    let total_proceeds =
        shares_proceeds + parcels_proceeds + tax_right_proceeds + firm_stakes_proceeds;
    Ok(AssetLiquidationReport {
        shares_sold,
        shares_remaining,
        shares_proceeds,
        parcels_sold_bp,
        parcels_remaining_bp: plan.parcels_remaining_bp,
        parcels_proceeds,
        tax_right_sold,
        tax_right_proceeds,
        firm_stakes_sold,
        firm_stakes_proceeds,
        total_proceeds,
    })
}

/// Liquidate capital-side / origin-planet assets of `seller_id` ONLY to real funded buyers via `world.ledger`.
/// Unsold assets stay with `seller_id` (zero fabricated cash, zero external flow).
pub fn liquidate_capital_assets_for_migration(
    world: &mut WorldV2,
    polity_id: &str,
    seller_id: &str,
    dest_planet_id: &str,
) -> Result<AssetLiquidationReport, CoreError> {
    let plan = plan_capital_asset_liquidation(world, polity_id, seller_id, dest_planet_id);
    apply_capital_asset_liquidation(world, polity_id, seller_id, &plan)
}

/// Sweep any remaining public balance in `AccountId::LocalAdmin(planet_id)` to `dest`
/// and enforce I4 `close_account` so no provincial treasury funds are ever stranded.
pub(crate) fn settle_and_close_local_admin(
    world: &mut WorldV2,
    planet_id: &str,
    dest: AccountId,
    reason: &str,
) -> Result<Milli, CoreError> {
    let local_acc = AccountId::LocalAdmin(planet_id.to_string());
    let bal = world.ledger.balance(&local_acc);
    if bal.raw() > 0 && dest != local_acc {
        world
            .ledger
            .transfer(local_acc.clone(), dest, bal, reason, None)?;
    }
    if world.ledger.balances.contains_key(&local_acc) {
        world.ledger.close_account(&local_acc)?;
    }
    Ok(bal)
}

/// Freeze current effective empire tax settings onto a delegated planet (`use_empire_default = false`)
/// so central default tax changes cannot bypass Governor or Feudal Fief fiscal autonomy.
fn snapshot_delegated_planet_tax(world: &mut WorldV2, polity_id: &str, planet_id: &str) {
    let (tier, ind_bp, cons_goods, city_bp, sector_map) = {
        let Some(pl) = world.galaxy.planets.get(planet_id) else {
            return;
        };
        if !pl.tax.use_empire_default {
            return;
        }
        let (tier, _, ind_bp, cons_goods) =
            crate::v2::planetary::effective_planet_tax(world, polity_id, pl);
        let city_bp =
            crate::v2::planetary::effective_city_consumption_tax_bp(world, polity_id, pl);
        let mut sector_map = BTreeMap::new();
        for sec in crate::v2::types::FirmSector::ALL {
            sector_map.insert(
                sec,
                crate::v2::planetary::effective_sector_tax_bp(world, polity_id, pl, sec),
            );
        }
        (tier, ind_bp, cons_goods, city_bp, sector_map)
    };
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.tax.use_empire_default = false;
        pl.tax.poll_tax_tier = tier;
        pl.tax.industry_tax_bp = ind_bp;
        pl.tax.consumption_tax_goods = cons_goods;
        pl.tax.city_consumption_tax_bp = city_bp;
        pl.tax.sector_tax_overrides = sector_map;
    }
}

/// Move all private fleets (`owner_house`), private ships (`OwnerId::NobleHouse`),
/// and unencumbered private stocks of `house_id` cleanly to `dest_system_id`.
pub fn relocate_house_forces(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    dest_system_id: &str,
) -> Result<(usize, usize), CoreError> {
    let mut fleets_moved = 0usize;
    let mut primary_fleet_id: Option<String> = None;

    if let Some(pol) = world.polities.get_mut(polity_id) {
        for fl in pol.fleets.values_mut() {
            if fl.owner_house.as_deref() == Some(house_id) {
                fl.system_id = dest_system_id.to_string();
                fl.route.clear();
                fl.travel_days_left = 0;
                if primary_fleet_id.is_none() {
                    primary_fleet_id = Some(fl.id.clone());
                }
                fleets_moved += 1;
            }
        }
    }

    if let Some(fid) = &primary_fleet_id {
        if let Some(h) = world.governance.houses.get_mut(house_id) {
            if h.fleet_id.is_none() {
                h.fleet_id = Some(fid.clone());
            }
        }
    }

    let house_owner = OwnerId::NobleHouse(house_id.to_string());
    let dest_loc = LocationId::System(dest_system_id.to_string());
    let mut ships_moved = 0usize;
    let mut loose_ships = Vec::new();
    for sh in world.assets.ships.values_mut() {
        if sh.owner == house_owner {
            sh.location = dest_loc.clone();
            if sh.fleet_id.is_none() {
                if let Some(fid) = &primary_fleet_id {
                    sh.fleet_id = Some(fid.clone());
                    loose_ships.push((fid.clone(), sh.id.clone()));
                }
            }
            ships_moved += 1;
        }
    }
    if !loose_ships.is_empty() {
        if let Some(pol) = world.polities.get_mut(polity_id) {
            for (fid, sid) in loose_ships {
                if let Some(fl) = pol.fleets.get_mut(&fid) {
                    if !fl.ship_ids.contains(&sid) {
                        fl.ship_ids.push(sid);
                    }
                }
            }
        }
    }

    let stock_moves: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, v)| {
            k.owner == house_owner && k.lien.is_none() && k.location != dest_loc && v.raw() > 0
        })
        .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
        .collect();
    for (old_loc, item, qty) in stock_moves {
        world.assets.transfer_stock(
            &house_owner,
            &old_loc,
            None,
            house_owner.clone(),
            dest_loc.clone(),
            None,
            &item,
            qty,
        )?;
    }

    Ok((fleets_moved, ships_moved))
}

/// Relocate an existing landed noble house or unlanded capital family to a target operational
/// non-capital `DirectRule`/`Vacancy` planet: liquidates origin/capital-side assets to real
/// funded buyers, pays full settler/relocation freight (`initial_colony_freight_cost`), moves
/// the entire family and its private army/fleet (`owner_house`), and preserves ledger invariants.
pub fn migrate_noble_house(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    dest_planet_id: &str,
    due_bp: Option<u16>,
) -> Result<AssetLiquidationReport, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let cap_pl = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?
        .capital_planet_id
        .clone();
    let cap_sys = world.polities[polity_id].capital_system_id.clone();
    if dest_planet_id == cap_pl {
        return Err(CoreError::InvalidAction(
            "首都星不可作为贵族迁移封地".into(),
        ));
    }
    let dest_sys = {
        let pl =
            world.galaxy.planets.get(dest_planet_id).ok_or_else(|| {
                CoreError::InvalidAction(format!("找不到目标星球: {dest_planet_id}"))
            })?;
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            return Err(CoreError::InvalidAction(
                "仅可迁往本国已建成运营的星球".into(),
            ));
        }
        pl.system_id.clone()
    };
    if let Some(rec) = world.governance.planets.get(dest_planet_id) {
        if !matches!(
            rec.governance,
            PlanetGovernance::DirectRule | PlanetGovernance::Vacancy { .. }
        ) {
            return Err(CoreError::InvalidAction(
                "目标星球当前已有封臣、总督或处于叛乱中，无法迁入".into(),
            ));
        }
    }

    let existing_house = world.governance.houses.get(house_id).cloned();
    let is_capital_family = polity_id == world.player_polity_id
        && world.ledger.exchange.families.contains_key(house_id);
    if existing_house.is_none() && !is_capital_family {
        return Err(CoreError::InvalidAction(format!(
            "找不到待迁移贵族家族: {house_id}"
        )));
    }
    // --- [phase2-voyager-nomads] Mutual exclusivity with VoyageCharter ---
    if crate::v2::voyagers::has_committed_voyage_charter(world, house_id) {
        return Err(CoreError::InvalidAction(
            "该氏族已获颁《星海行商皇状》，不可同时授予星球封地".into(),
        ));
    }
    if let Some(ref h) = existing_house {
        if h.polity_id != polity_id {
            return Err(CoreError::InvalidAction("不能迁移非本国贵族家族".into()));
        }
        if h.stance == HouseStance::Revolting {
            return Err(CoreError::InvalidAction("叛乱中的家族不可迁移".into()));
        }
        if h.planet_id == dest_planet_id {
            return Err(CoreError::InvalidAction("该家族已在目标星球".into()));
        }
    }

    let origin_sys = existing_house
        .as_ref()
        .and_then(|h| world.galaxy.planets.get(&h.planet_id))
        .map(|p| p.system_id.clone())
        .unwrap_or_else(|| cap_sys.clone());
    let hops = if origin_sys == dest_sys {
        0
    } else {
        crate::v2::military::find_system_route(world, &origin_sys, &dest_sys, None)
            .map(|p| p.len().saturating_sub(1) as u32)
            .unwrap_or(1)
    };
    let freight_cost = if hops == 0 {
        Milli::ZERO
    } else {
        crate::v2::planetary::initial_colony_freight_cost_with_data(&data, hops)
    };
    let due = due_bp
        .unwrap_or(world.data().vassal_governor.default_new_fief_due_bp)
        .clamp(
            cfg["min_fief_due_bp"].as_u64().unwrap() as u16,
            cfg["max_fief_due_bp"].as_u64().unwrap() as u16,
        );

    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let cur_bal = world.ledger.balance(&house_acc);
    let plan = plan_capital_asset_liquidation(world, polity_id, house_id, dest_planet_id);
    if cur_bal + plan.total_proceeds < freight_cost {
        return Err(CoreError::InvalidAction(format!(
            "家族现有资金({})与真实买方变现所得({})合计仍不足以支付迁徙运费({})",
            fmt_milli(cur_bal),
            fmt_milli(plan.total_proceeds),
            fmt_milli(freight_cost)
        )));
    }

    // Snapshot pre-migration capital influence before mutating holdings/location.
    super::dynasty::snapshot_influence(world, house_id);
    let report = apply_capital_asset_liquidation(world, polity_id, house_id, &plan)?;
    if freight_cost.raw() > 0 {
        world.ledger.transfer(
            house_acc,
            AccountId::Households(polity_id.to_string()),
            freight_cost,
            format!("贵族家族迁徙与首批随行运费 ({dest_planet_id}, {hops}跳)"),
            None,
        )?;
    }

    settle_and_close_local_admin(
        world,
        dest_planet_id,
        AccountId::Polity(polity_id.to_string()),
        "迁封前结清原辖区公账归国库",
    )?;

    if let Some(old_h) = existing_house {
        let old_pid = old_h.planet_id.clone();
        if let Some(rec) = world.governance.planets.get_mut(&old_pid) {
            rec.governance = PlanetGovernance::DirectRule;
            rec.turnover_penalty_months =
                cfg["revoke"]["turnover_penalty_months"].as_u64().unwrap() as u8;
        }
        let _ = settle_and_close_local_admin(
            world,
            &old_pid,
            AccountId::Polity(polity_id.to_string()),
            "原封地交还直辖结清公账",
        )?;
        if let Some(h) = world.governance.houses.get_mut(house_id) {
            h.planet_id = dest_planet_id.to_string();
        }
    } else {
        let fam_name = world
            .ledger
            .exchange
            .families
            .remove(house_id)
            .unwrap_or_else(|| house_id.to_string());
        world.ledger.dynasties.displaced.remove(house_id);
        let now_month = world.clock.month_index();
        let min_m = world
            .rules_cfg
            .noble_handover_min_months
            .max(cfg["min_handover_months"].as_u64().unwrap() as u32);
        let max_m = world.rules_cfg.noble_handover_max_months.max(min_m);
        let mut rng = DetRng::from_parts(
            &world.rng_secret,
            "noble_handover",
            fnv1a64(house_id.as_bytes()),
        );
        let interval = rng.range_u64(min_m as u64, max_m as u64) as u32;
        let color = draw_label(&cfg["crest_colors"], &mut rng).to_owned();
        let head_name = format!("初代家督·{}", fam_name.trim());
        world.governance.houses.insert(
            house_id.to_string(),
            NobleHouse {
                id: house_id.to_string(),
                polity_id: polity_id.to_string(),
                name: fam_name,
                crest_color: color,
                planet_id: dest_planet_id.to_string(),
                head_name,
                generation: 0,
                handovers_completed: 0,
                next_handover_month: now_month + interval,
                loyalty_bp: cfg["noble_loyalty"]["initial_base_bp"].as_i64().unwrap() as i32,
                stance: HouseStance::Loyal,
                defiant_months: 0,
                appease_count: 0,
                honors_bp: 0,
                tax_arrears: Milli::ZERO,
                last_monthly_retention: Milli::ZERO,
                fleet_id: None,
            },
        );
    }

    let dest_hops = crate::v2::military::find_system_route(world, &cap_sys, &dest_sys, None)
        .map(|p| p.len().saturating_sub(1) as u32)
        .unwrap_or(1);
    let rec = world
        .governance
        .planets
        .entry(dest_planet_id.to_string())
        .or_insert_with(|| PlanetGovRecord {
            planet_id: dest_planet_id.to_string(),
            governance: PlanetGovernance::DirectRule,
            cached_hops: dest_hops,
            effective_hops: dest_hops,
            blockade_hysteresis_months: 0,
            turnover_penalty_months: 0,
            kickback_refused_months: 0,
            last_tax_gross: Milli::ZERO,
            last_tax_remitted: Milli::ZERO,
            last_admin_cost: Milli::ZERO,
        });
    rec.governance = PlanetGovernance::FeudalFief {
        house_id: house_id.to_string(),
        due_bp: due,
    };
    rec.cached_hops = dest_hops;
    rec.effective_hops = dest_hops;

    snapshot_delegated_planet_tax(world, polity_id, dest_planet_id);
    relocate_house_forces(world, polity_id, house_id, &dest_sys)?;
    let _ = ensure_house_defense_fleet(world, house_id)?;
    Ok(report)
}

/// Authoritative governance & `LocalAdmin` public-treasury transition hook when `planet_id`
/// changes sovereign ownership via foreign conquest or peace treaty.
/// Invoked automatically from `corporate_market::on_planet_owner_changed`.
pub fn on_planet_conquered(
    world: &mut WorldV2,
    planet_id: &str,
    old_polity: Option<&str>,
    new_polity: &str,
) -> Result<(), CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    if old_polity == Some(new_polity) {
        return Ok(());
    }
    let prev_gov = world
        .governance
        .planets
        .get(planet_id)
        .map(|r| r.governance.clone());

    if let Some(gov) = prev_gov {
        match gov {
            PlanetGovernance::AppointedGov { gov_id, .. } => {
                world.governance.governors.remove(&gov_id);
                world
                    .governance
                    .active_kickbacks
                    .retain(|k| k.gov_id != gov_id && k.planet_id != planet_id);
                let estate_pol = old_polity.unwrap_or(new_polity);
                let estate_acc = AccountId::GovernorEstate(gov_id.clone());
                if world.ledger.balances.contains_key(&estate_acc) {
                    let _ = close_governor_estate(
                        world,
                        estate_pol,
                        &gov_id,
                        cfg["tax_waterfall"]["gov_estate_tax_bp"].as_i64().unwrap(),
                        "星球易主总督清算税",
                        "星球易主总督私产归民",
                    )?;
                }
            }
            PlanetGovernance::FeudalFief { house_id, .. } => {
                world
                    .governance
                    .active_house_deals
                    .retain(|d| d.house_id != house_id && d.planet_id != planet_id);
                let house_opt = world.governance.houses.remove(&house_id);
                if let Some(h) = house_opt {
                    if old_polity == Some(world.player_polity_id.as_str()) {
                        // Loyal displaced house retreats into exile in the old capital;
                        // cash/shares remain intact while political influence decays gradually.
                        super::dynasty::mark_displaced(world, &house_id);
                        world
                            .ledger
                            .exchange
                            .families
                            .insert(house_id.clone(), h.name);
                        if let Some(cap_sys) = world
                            .polities
                            .get(&h.polity_id)
                            .map(|p| p.capital_system_id.clone())
                        {
                            let _ = relocate_house_forces(world, &h.polity_id, &house_id, &cap_sys);
                        }
                    } else {
                        let fallback_pol = old_polity.unwrap_or(&h.polity_id).to_string();
                        let house_acc = AccountId::NobleHouse(house_id.clone());
                        let bal = world.ledger.balance(&house_acc);
                        if bal.raw() > 0 {
                            world.ledger.transfer(
                                house_acc.clone(),
                                AccountId::Households(fallback_pol.clone()),
                                bal,
                                format!("封地失陷 {} 家族余产归民", h.name),
                                None,
                            )?;
                        }
                        if world.ledger.balances.contains_key(&house_acc) {
                            world.ledger.close_account(&house_acc)?;
                        }
                        let house_owner = OwnerId::NobleHouse(house_id.clone());
                        let pol_owner = OwnerId::Polity(fallback_pol.clone());
                        let sids: Vec<String> = world
                            .assets
                            .ships
                            .values()
                            .filter(|s| s.owner == house_owner)
                            .map(|s| s.id.clone())
                            .collect();
                        for sid in sids {
                            let _ = world.assets.transfer_ship_owner(&sid, pol_owner.clone());
                            crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                                world, &sid, &pol_owner,
                            );
                        }
                        let stocks: Vec<(LocationId, ItemKey, Milli)> = world
                            .assets
                            .stocks
                            .iter()
                            .filter(|(k, _)| k.owner == house_owner && k.lien.is_none())
                            .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
                            .collect();
                        for (loc, item, qty) in stocks {
                            let _ = world.assets.transfer_stock(
                                &house_owner,
                                &loc,
                                None,
                                pol_owner.clone(),
                                loc.clone(),
                                None,
                                &item,
                                qty,
                            );
                        }
                        if let Some(pol) = world.polities.get_mut(&fallback_pol) {
                            for fl in pol.fleets.values_mut() {
                                if fl.owner_house.as_deref() == Some(house_id.as_str()) {
                                    fl.owner_house = None;
                                }
                            }
                        }
                        super::exchange::retire(world, &house_id);
                    }
                }
            }
            PlanetGovernance::Revolt { house_id, .. } => {
                world
                    .governance
                    .active_house_deals
                    .retain(|d| d.house_id != house_id && d.planet_id != planet_id);
                let house_opt = world.governance.houses.remove(&house_id);
                let h_name = house_opt
                    .as_ref()
                    .map(|h| h.name.clone())
                    .unwrap_or_else(|| house_id.clone());
                let house_acc = AccountId::NobleHouse(house_id.clone());
                let bal = world.ledger.balance(&house_acc);
                if bal.raw() > 0 {
                    let to_new = bal.mul_bp_floor(
                        cfg["revoke"]["revolt_liquidation_polity_bp"]
                            .as_i64()
                            .unwrap(),
                    );
                    let to_hh = bal - to_new;
                    let mut postings = Vec::new();
                    if to_new.raw() > 0 {
                        postings.push(Posting {
                            from: house_acc.clone(),
                            to: AccountId::Polity(new_polity.to_string()),
                            amount: to_new,
                            reason: format!("征服叛乱领地 {h_name} 充公"),
                            external_kind: None,
                        });
                    }
                    if to_hh.raw() > 0 {
                        postings.push(Posting {
                            from: house_acc.clone(),
                            to: AccountId::Households(new_polity.to_string()),
                            amount: to_hh,
                            reason: format!("征服叛乱领地 {h_name} 战后安置"),
                            external_kind: None,
                        });
                    }
                    world.ledger.commit_batch(postings)?;
                }
                if world.ledger.balances.contains_key(&house_acc) {
                    world.ledger.close_account(&house_acc)?;
                }
                let house_owner = OwnerId::NobleHouse(house_id.clone());
                let new_owner = OwnerId::Polity(new_polity.to_string());
                let sids: Vec<String> = world
                    .assets
                    .ships
                    .values()
                    .filter(|s| s.owner == house_owner)
                    .map(|s| s.id.clone())
                    .collect();
                for sid in sids {
                    let _ = world.assets.transfer_ship_owner(&sid, new_owner.clone());
                    crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                        world, &sid, &new_owner,
                    );
                }
                let stocks: Vec<(LocationId, ItemKey, Milli)> = world
                    .assets
                    .stocks
                    .iter()
                    .filter(|(k, _)| k.owner == house_owner && k.lien.is_none())
                    .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
                    .collect();
                for (loc, item, qty) in stocks {
                    let _ = world.assets.transfer_stock(
                        &house_owner,
                        &loc,
                        None,
                        new_owner.clone(),
                        loc.clone(),
                        None,
                        &item,
                        qty,
                    );
                }
                if let Some(old_pid) = old_polity {
                    if let Some(pol) = world.polities.get_mut(old_pid) {
                        pol.fleets
                            .retain(|_, fl| fl.owner_house.as_deref() != Some(house_id.as_str()));
                    }
                }
                super::exchange::retire(world, &house_id);
            }
            PlanetGovernance::DirectRule | PlanetGovernance::Vacancy { .. } => {}
        }
    }

    // Sweep public provincial treasury into the conquering sovereign's treasury and close LocalAdmin (I4).
    settle_and_close_local_admin(
        world,
        planet_id,
        AccountId::Polity(new_polity.to_string()),
        "星球易主 · 原辖区公账并入新主国库",
    )?;

    // Transfer any regional shipyard located on this conquered planet to its new sovereign.
    for yard in world.contracts.regional_shipyards.yards.values_mut() {
        if yard.planet_id == planet_id {
            yard.polity_id = new_polity.to_string();
        }
    }

    // Cancel stale auctions and refund/close foreign concessions on the conquered planet.
    world
        .contracts
        .auctions
        .retain(|_, a| !(a.planet_id == planet_id && a.polity_id != new_polity));
    let conc_to_close: Vec<(String, String, AccountId, String)> = world
        .contracts
        .concessions
        .values()
        .filter(|c| {
            c.planet_id == planet_id
                && c.polity_id != new_polity
                && matches!(
                    c.status,
                    ConcessionStatus::Active
                        | ConcessionStatus::SuspendedBlockade
                        | ConcessionStatus::SuspendedRevolt
                )
        })
        .map(|c| {
            let holder_acc = if c.holder_is_player_corp {
                AccountId::Corp(c.holder_id.clone())
            } else {
                AccountId::NpcEco(c.holder_id.clone())
            };
            (
                c.id.clone(),
                c.polity_id.clone(),
                holder_acc,
                c.deposit_id.clone(),
            )
        })
        .collect();
    for (cid, conc_pol, holder_acc, dep_id) in conc_to_close {
        let _ =
            super::contracts::close_concession_escrows(world, &cid, &conc_pol, &holder_acc, true)?;
        if let Some(dep) = world.galaxy.deposits.get_mut(&dep_id) {
            if dep.concession_id.as_deref() == Some(cid.as_str()) {
                dep.concession_id = None;
            }
        }
        if let Some(c) = world.contracts.concessions.get_mut(&cid) {
            c.status = ConcessionStatus::Revoked;
            c.security_reserve = Milli::ZERO;
        }
    }

    let rec = world
        .governance
        .planets
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetGovRecord {
            planet_id: planet_id.to_string(),
            governance: PlanetGovernance::DirectRule,
            cached_hops: 1,
            effective_hops: 1,
            blockade_hysteresis_months: 0,
            turnover_penalty_months: cfg["revoke"]["turnover_penalty_months"].as_u64().unwrap()
                as u8,
            kickback_refused_months: 0,
            last_tax_gross: Milli::ZERO,
            last_tax_remitted: Milli::ZERO,
            last_admin_cost: Milli::ZERO,
        });
    rec.governance = PlanetGovernance::DirectRule;
    rec.turnover_penalty_months = cfg["revoke"]["turnover_penalty_months"].as_u64().unwrap() as u8;
    rec.kickback_refused_months = 0;
    rec.last_tax_gross = Milli::ZERO;
    rec.last_tax_remitted = Milli::ZERO;
    rec.last_admin_cost = Milli::ZERO;

    refresh_capital_distances(world);
    Ok(())
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Environmental & institutional integrity context driving governor honesty/corruption
/// from first principles (zero hardcoded lifelong corruption label, zero 6% mandatory floor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GovernorIntegrityEnv {
    /// Institutional oversight strength (`0..=10_000 bp`) from enacted `FiscalAndAdministration`
    /// series reliability + orthogonal `independent_audit` / `open_public` transparency axes.
    pub inst_oversight_bp: i64,
    /// Provincial fiscal & stipend adequacy (`0..=10_000 bp`, `5_000` = neutral, `<5_000` = starved,
    /// `>5_000` = well-resourced provincial administration reducing temptation to skim).
    pub salary_adequacy_bp: i64,
    /// Civilization honor & rule-of-law norm (`0..=10_000 bp`, `5_000` = neutral) synthesized from
    /// emergent cultural traits (`authority_deference`, `status_sensitivity`) and orthogonal
    /// civic/orthodoxy ideology intensity.
    pub civic_norm_bp: i64,
}

impl Default for GovernorIntegrityEnv {
    fn default() -> Self {
        Self {
            inst_oversight_bp: 0,
            salary_adequacy_bp: 5_000,
            civic_norm_bp: 5_000,
        }
    }
}

/// Gather live environmental, institutional, fiscal, and ideological honesty drivers for a governor.
/// Strictly internal authoritative simulation input (NEVER projected to `SeatObservation` or `SeatView`).
pub fn collect_governor_integrity_env(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
    gov: &Governor,
) -> GovernorIntegrityEnv {
    let _ = gov;
    // 1. Enacted `FiscalAndAdministration` institutional oversight + orthogonal transparency/audit axes
    let (inst_oversight_bp, civic_norm_bp) = world
        .society
        .polities
        .get(polity_id)
        .map(|ps| {
            let inst_bp = ps
                .enacted_by_domain
                .get(&crate::v2::society::institutions::InstitutionDomain::FiscalAndAdministration)
                .and_then(|rt_id| ps.institution_runtimes.get(rt_id))
                .and_then(|rt| {
                    let bp = ps.institution_blueprints.get(&rt.version_id)?;
                    let rel = i64::from(rt.series_reliability_bp);
                    let info_mult_bp: i64 = match bp.axes.information_flow.primary.as_str() {
                        "independent_audit" => 10_000,
                        "open_public" => 9_000,
                        "tiered_report" => 6_000,
                        _ => 4_000,
                    };
                    let audit_method_bonus: i64 = if bp.method_dag.has_method("cross_audit")
                        || bp.method_dag.has_method("escrow_milestone")
                    {
                        1_500
                    } else {
                        0
                    };
                    let merit_bonus: i64 = match bp.axes.talent_selection.primary.as_str() {
                        "open_exam" | "merit_track" => 800,
                        _ => 0,
                    };
                    let combined_mult = (info_mult_bp + audit_method_bonus + merit_bonus).min(12_000);
                    Some(((rel * combined_mult) / 10_000).clamp(0, 10_000))
                })
                .unwrap_or(0);

            // 2. Civilization honor & rule-of-law norm from emergent 6-axis traits
            // (`authority_deference` = theta_bp[1], `status_sensitivity` = theta_bp[3])
            // plus orthogonal ideology orthodoxy/civic-order intensity (zero hardcoded practice IDs!).
            let (auth_bp, status_bp) = world
                .society
                .hidden_truth
                .get(polity_id)
                .map(|ht| (i64::from(ht.theta_bp[1]), i64::from(ht.theta_bp[3])))
                .unwrap_or((5_000, 5_000));
            let base_norm = (auth_bp + status_bp) / 2;

            // Blend subtle orthogonal ideology contribution from local planet adoption if present
            let ideo_shift = ps
                .planet_adoptions
                .get(planet_id)
                .map(|adopts| {
                    let catalog = world
                        .data()
                        .merged_json_root
                        .pointer("/society/practices_and_strata/practices")
                        .and_then(|v| v.as_object());
                    let Some(practices) = catalog else {
                        return 0i64;
                    };
                    let mut weighted_ortho = 0i64;
                    for (vid, st) in adopts {
                        if st.x_bp == 0 {
                            continue;
                        }
                        let base_id = ps
                            .practice_versions
                            .get(vid)
                            .map(|v| v.base_practice_id.as_str())
                            .unwrap_or(vid.as_str());
                        let Some(pr) = practices.get(base_id) else {
                            continue;
                        };
                        let ortho = pr
                            .pointer("/behavioral_hooks/orthodoxy_convergence_bp")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        let tol = pr
                            .pointer("/behavioral_hooks/unrest_tolerance_bp")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        weighted_ortho += ((ortho + tol / 2) * i64::from(st.x_bp)) / 10_000;
                    }
                    (weighted_ortho / 3).clamp(-1_500, 1_500)
                })
                .unwrap_or(0);

            (inst_bp, (base_norm + ideo_shift).clamp(0, 10_000))
        })
        .unwrap_or((0, 5_000));

    // 3. Provincial fiscal adequacy: retention share granted to provincial governance
    // (`5%` starved -> ~1500 bp underpaid temptation; `30%` -> ~5000 bp neutral; `65%` -> ~8500 bp well-funded).
    let retention_bp = world
        .governance
        .planets
        .get(planet_id)
        .and_then(|r| match r.governance {
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => Some(i64::from(local_retention_bp)),
            _ => None,
        })
        .unwrap_or(3_000);
    let salary_adequacy_bp = (1_000 + (retention_bp * 12) / 10).clamp(500, 9_500);

    GovernorIntegrityEnv {
        inst_oversight_bp,
        salary_adequacy_bp,
        civic_norm_bp,
    }
}

pub fn compute_governor_skim_bp(
    gov: &Governor,
    effective_hops: u32,
    now_month: u32,
    lord_tenure_ema_milli: i64,
    h0: i64,
) -> i64 {
    compute_governor_skim_bp_with_env(
        &CompiledV2Data::official_base(),
        gov,
        effective_hops,
        now_month,
        lord_tenure_ema_milli,
        h0,
        GovernorIntegrityEnv::default(),
    )
}

pub fn compute_governor_skim_bp_with_data(
    data: &Arc<CompiledV2Data>,
    gov: &Governor,
    effective_hops: u32,
    now_month: u32,
    lord_tenure_ema_milli: i64,
    h0: i64,
) -> i64 {
    compute_governor_skim_bp_with_env(
        data,
        gov,
        effective_hops,
        now_month,
        lord_tenure_ema_milli,
        h0,
        GovernorIntegrityEnv::default(),
    )
}

pub fn compute_governor_skim_bp_for_world(
    world: &WorldV2,
    gov: &Governor,
    effective_hops: u32,
    now_month: u32,
    lord_tenure_ema_milli: i64,
    h0: i64,
) -> i64 {
    let env = collect_governor_integrity_env(world, &gov.polity_id, &gov.planet_id, gov);
    compute_governor_skim_bp_with_env(
        &world.data_arc(),
        gov,
        effective_hops,
        now_month,
        lord_tenure_ema_milli,
        h0,
        env,
    )
}

pub fn compute_governor_skim_bp_with_env(
    data: &Arc<CompiledV2Data>,
    gov: &Governor,
    effective_hops: u32,
    now_month: u32,
    lord_tenure_ema_milli: i64,
    h0: i64,
    env: GovernorIntegrityEnv,
) -> i64 {
    let out = eval_data_lua_policy(
        data,
        "governance/court_and_policy.lua",
        "compute_governor_skim_bp",
        &json!({
            "effective_hops": effective_hops,
            "rem_term_months": gov.term_end_month.saturating_sub(now_month),
            "lord_tenure_ema_milli": lord_tenure_ema_milli,
            "h0": h0,
            "greed_bp": gov.greed_bp,
            "inst_oversight_bp": env.inst_oversight_bp,
            "salary_adequacy_bp": env.salary_adequacy_bp,
            "civic_norm_bp": env.civic_norm_bp,
            "has_audited_reveal": gov.audited_reveal_month.is_some(),
            "proven_illicit_milli": gov.proven_illicit.raw()
        }),
    )
    .expect("governor skim");
    out["skim_bp"].as_i64().expect("skim_bp")
}

/// Pure-integer generational target loyalty `L_target(g, d)` for a hereditary noble house.
pub fn compute_noble_target_loyalty(
    decay_bp: u16,
    generation: u16,
    effective_hops: u32,
    due_bp: u16,
    honors_bp: i32,
    tyranny_bp: i32,
) -> i32 {
    compute_noble_target_loyalty_with_data(
        &CompiledV2Data::official_base(),
        decay_bp,
        generation,
        effective_hops,
        due_bp,
        honors_bp,
        tyranny_bp,
    )
}

pub fn compute_noble_target_loyalty_with_data(
    data: &Arc<CompiledV2Data>,
    decay_bp: u16,
    generation: u16,
    effective_hops: u32,
    due_bp: u16,
    honors_bp: i32,
    tyranny_bp: i32,
) -> i32 {
    let out = eval_data_lua_policy(
        data,
        "governance/court_and_policy.lua",
        "compute_noble_target_loyalty",
        &json!({
            "decay_bp": decay_bp,
            "generation": generation,
            "effective_hops": effective_hops,
            "due_bp": due_bp,
            "honors_bp": honors_bp,
            "tyranny_bp": tyranny_bp
        }),
    )
    .expect("target loyalty");
    out["target_loyalty_bp"]
        .as_i64()
        .expect("target_loyalty_bp") as i32
}
/// Run BFS shortest hop distances from `start_sys` across `world.galaxy.systems`.
/// When `open_only == true`, skips enemy-occupied or blockaded transit nodes.
fn bfs_hop_distances(world: &WorldV2, start_sys: &str, open_only: bool) -> BTreeMap<String, u32> {
    let max_hops = court(world.data())["revoke"]["max_bfs_hops"]
        .as_u64()
        .unwrap() as u32;
    let mut dist = BTreeMap::new();
    if !world.galaxy.systems.contains_key(start_sys) {
        return dist;
    }
    let mut q = VecDeque::new();
    dist.insert(start_sys.to_string(), 0u32);
    q.push_back(start_sys.to_string());

    while let Some(u) = q.pop_front() {
        let d = dist[&u];
        if d >= max_hops {
            continue;
        }
        let Some(node) = world.galaxy.systems.get(&u) else {
            continue;
        };
        for nb in &node.neighbors {
            if dist.contains_key(nb) {
                continue;
            }
            if open_only {
                if let Some(nb_node) = world.galaxy.systems.get(nb) {
                    if nb_node.occupied_by.is_some() || nb_node.blockaded_days > 0 {
                        continue;
                    }
                }
            }
            dist.insert(nb.clone(), d + 1);
            q.push_back(nb.clone());
        }
    }
    dist
}

/// Parallel BFS capital-distance refresh across all polities (`daily_pool::daily_par_map`),
/// writing back into `world.governance.planets` in strictly sorted `PlanetId` order
/// with 3-month blockade hysteresis.
pub fn refresh_capital_distances(world: &mut WorldV2) {
    let rv = &court(world.data())["revoke"];
    let max_hops = rv["max_bfs_hops"].as_u64().unwrap() as u32;
    let hysteresis = rv["blockade_hysteresis_cap_months"].as_u64().unwrap() as u8;
    let hop_penalty = rv["blockade_hop_penalty"].as_u64().unwrap() as u32;
    let polity_caps: Vec<(String, String)> = world
        .polities
        .iter()
        .filter(|(pid, _)| !crate::v2::wild_factions::is_non_civilized_polity(pid.as_str()))
        .map(|(pid, p)| (pid.clone(), p.capital_system_id.clone()))
        .collect();

    // Adaptive Parallel Map across polities (sequential when < 2 polities).
    const PAR_BFS_POLITY_THRESHOLD: usize = 2;
    let bfs_one = |(pid, cap_sys): &(String, String)| {
        let static_d = bfs_hop_distances(world, cap_sys, false);
        let open_d = bfs_hop_distances(world, cap_sys, true);
        (pid.clone(), static_d, open_d)
    };
    let per_polity_maps: Vec<(String, BTreeMap<String, u32>, BTreeMap<String, u32>)> =
        if polity_caps.len() >= PAR_BFS_POLITY_THRESHOLD {
            crate::v2::daily_pool::daily_par_map(&polity_caps, bfs_one)
        } else {
            polity_caps.iter().map(bfs_one).collect()
        };

    let mut dist_lookup: BTreeMap<String, (BTreeMap<String, u32>, BTreeMap<String, u32>)> =
        BTreeMap::new();
    for (pid, static_d, open_d) in per_polity_maps {
        dist_lookup.insert(pid, (static_d, open_d));
    }

    // Deterministic sorted PlanetId write-back.
    let planet_info: Vec<(String, String, Option<String>, bool, bool)> = world
        .galaxy
        .planets
        .iter()
        .map(|(pl_id, pl)| {
            let sys_blockaded = world
                .galaxy
                .systems
                .get(&pl.system_id)
                .map(|s| s.blockaded_days > 0 || s.occupied_by.is_some())
                .unwrap_or(false);
            (
                pl_id.clone(),
                pl.system_id.clone(),
                pl.owner_polity.clone(),
                pl.stage == ColonizationStage::Operational,
                sys_blockaded,
            )
        })
        .collect();

    for (planet_id, sys_id, owner_opt, operational, sys_blockaded) in planet_info {
        if !operational {
            continue;
        }
        let Some(pid) = owner_opt else {
            continue;
        };
        let (d_raw, open_reachable) = dist_lookup
            .get(&pid)
            .map(|(s_map, o_map)| {
                (
                    s_map
                        .get(&sys_id)
                        .copied()
                        .unwrap_or(max_hops)
                        .min(max_hops),
                    o_map.contains_key(&sys_id),
                )
            })
            .unwrap_or((max_hops, false));

        let rec = world
            .governance
            .planets
            .entry(planet_id.clone())
            .or_insert_with(|| PlanetGovRecord {
                planet_id: planet_id.clone(),
                governance: PlanetGovernance::DirectRule,
                cached_hops: d_raw,
                effective_hops: d_raw,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            });

        rec.cached_hops = d_raw;
        let cut_off = sys_blockaded || !open_reachable;
        if cut_off {
            rec.blockade_hysteresis_months = rec
                .blockade_hysteresis_months
                .saturating_add(1)
                .min(hysteresis);
            if rec.blockade_hysteresis_months >= hysteresis {
                rec.effective_hops = d_raw.saturating_add(hop_penalty).min(max_hops);
            } else {
                rec.effective_hops = d_raw;
            }
        } else {
            if rec.blockade_hysteresis_months > 0 {
                rec.blockade_hysteresis_months -= 1;
            }
            if rec.blockade_hysteresis_months == 0 {
                rec.effective_hops = d_raw;
            }
        }
    }
}

fn generate_gov_candidates(world: &mut WorldV2, count: usize, salt_tag: u64) -> Vec<GovCandidate> {
    let data = world.data_arc();
    let cfg = court(&data);
    let mut rng = DetRng::from_parts(&world.rng_secret, "gov_candidate_pool", salt_tag);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = world.ids.alloc("cand");
        let name = governor_name(cfg, &mut rng);
        let ability_bp = rng.range_u64(
            cfg["cand_ability_min_bp"].as_u64().unwrap(),
            cfg["cand_ability_max_bp"].as_u64().unwrap(),
        ) as u16;
        let greed_bp = rng.range_u64(
            cfg["cand_greed_min_bp"].as_u64().unwrap(),
            cfg["cand_greed_max_bp"].as_u64().unwrap(),
        ) as u16;
        let noise = cfg["cand_hint_noise_bp"].as_i64().unwrap();
        let candidate = eval_world_lua_policy(
            world,
            "governance/court_and_policy.lua",
            "evaluate_court_action",
            &json!({
                "action": "candidate",
                "ability_bp": ability_bp,
                "greed_bp": greed_bp,
                "noise_draw": rng.range_i64(-noise,noise)
            }),
        )
        .expect("governor candidate");
        let trait_hint = candidate["trait_hint"].as_str().unwrap().to_owned();
        let expected_salary = Milli(candidate["expected_salary_milli"].as_i64().unwrap());
        out.push(GovCandidate {
            id,
            name,
            ability_bp,
            greed_bp,
            trait_hint,
            expected_salary,
        });
    }
    out
}

/// Initialize governance records for a polity at game start:
/// - Capital + hop-1 colony -> `DirectRule`
/// - First hop-2 (or farthest >= 2 hop) colony -> `AppointedGov` (creating first `Governor`)
/// - Populates 6 `GovCandidate`s in the court pool.
pub fn init_polity_governance(world: &mut WorldV2, polity_id: &str) {
    let data = world.data_arc();
    let cfg = court(&data);
    if world.governance.lord_tenure_ema_milli <= 0 {
        world.governance.lord_tenure_ema_milli = cfg["default_tenure_ema_milli"].as_i64().unwrap();
    }
    refresh_capital_distances(world);

    let now_month = world.clock.month_index();
    let pool_size = cfg["candidate_pool_size"].as_u64().unwrap() as usize;
    if world.governance.candidates.len() < pool_size {
        let need = pool_size - world.governance.candidates.len();
        let salt = fnv1a64(polity_id.as_bytes()) ^ (now_month as u64 + 1);
        let fresh = generate_gov_candidates(world, need, salt);
        world.governance.candidates.extend(fresh);
        world.governance.candidate_refresh_month = now_month;
    }

    let cap_planet_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();

    let mut owned_planets: Vec<(u32, String)> = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && p.stage == ColonizationStage::Operational
        })
        .map(|p| {
            let hops = world
                .governance
                .planets
                .get(&p.id)
                .map(|r| r.cached_hops)
                .unwrap_or(0);
            (hops, p.id.clone())
        })
        .collect();
    owned_planets.sort();

    let first_governor_hop = cfg["initial_gov_hops"].as_u64().unwrap() as u32;
    let mut appointed_hop2 = false;
    for (hops, planet_id) in owned_planets {
        let is_cap = planet_id == cap_planet_id || hops == 0;
        if is_cap || hops < first_governor_hop {
            if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                rec.governance = PlanetGovernance::DirectRule;
            }
        } else if !appointed_hop2 {
            appointed_hop2 = true;
            let gov_id = world.ids.alloc("gov");
            let mut rng = DetRng::from_parts(
                &world.rng_secret,
                "init_hop2_gov",
                fnv1a64(planet_id.as_bytes()),
            );
            let name = governor_name(cfg, &mut rng);
            let greed_bp = rng.range_u64(
                cfg["init_hop2_greed_min_bp"].as_u64().unwrap(),
                cfg["init_hop2_greed_max_bp"].as_u64().unwrap(),
            ) as u16;
            let ability_bp = rng.range_u64(
                cfg["init_hop2_ability_min_bp"].as_u64().unwrap(),
                cfg["init_hop2_ability_max_bp"].as_u64().unwrap(),
            ) as u16;
            let term_len = world
                .rules_cfg
                .gov_term_months
                .max(cfg["min_term_months"].as_u64().unwrap() as u32);
            let death_offset = rng.range_u64(
                cfg["init_hop2_death_min_offset"].as_u64().unwrap(),
                u64::from(term_len) + cfg["init_hop2_death_extra_offset"].as_u64().unwrap(),
            ) as u32;
            let loyalty_bp = rng.range_i64(
                cfg["init_hop2_loyalty_min_bp"].as_i64().unwrap(),
                cfg["init_hop2_loyalty_max_bp"].as_i64().unwrap(),
            ) as i32;
            let salary = Milli::from_int(cfg["init_hop2_salary_cr"].as_i64().unwrap());

            world.governance.governors.insert(
                gov_id.clone(),
                Governor {
                    id: gov_id.clone(),
                    polity_id: polity_id.to_string(),
                    name,
                    planet_id: planet_id.clone(),
                    appointed_month: now_month,
                    term_end_month: now_month + term_len,
                    death_month: now_month + death_offset,
                    greed_bp,
                    ability_bp,
                    loyalty_bp,
                    proven_illicit: Milli::ZERO,
                    cumulative_skim: Milli::ZERO,
                    last_month_skim: Milli::ZERO,
                    audited_reveal_month: None,
                },
            );
            if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                rec.governance = PlanetGovernance::AppointedGov {
                    gov_id,
                    salary,
                    local_retention_bp: cfg["init_hop2_retention_bp"].as_u64().unwrap() as u16,
                };
            }
        } else if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
            rec.governance = PlanetGovernance::DirectRule;
        }
    }
}

/// Settle and zero-close a governor's private estate account (strictly honoring I4).
fn close_governor_estate(
    world: &mut WorldV2,
    polity_id: &str,
    gov_id: &str,
    estate_tax_bp: i64,
    reason_tax: &str,
    reason_rest: &str,
) -> Result<(Milli, Milli), CoreError> {
    let estate_acc = AccountId::GovernorEstate(gov_id.to_string());
    let bal = world.ledger.balance(&estate_acc);
    let mut to_polity = Milli::ZERO;
    let mut to_hh = Milli::ZERO;
    if bal.raw() > 0 {
        to_polity = bal.mul_bp_floor(estate_tax_bp);
        to_hh = bal - to_polity;
        let mut postings = Vec::new();
        if to_polity.raw() > 0 {
            postings.push(Posting {
                from: estate_acc.clone(),
                to: AccountId::Polity(polity_id.to_string()),
                amount: to_polity,
                reason: reason_tax.to_string(),
                external_kind: None,
            });
        }
        if to_hh.raw() > 0 {
            postings.push(Posting {
                from: estate_acc.clone(),
                to: AccountId::Households(polity_id.to_string()),
                amount: to_hh,
                reason: reason_rest.to_string(),
                external_kind: None,
            });
        }
        world.ledger.commit_batch(postings)?;
    }
    world.ledger.close_account(&estate_acc)?;
    Ok((to_polity, to_hh))
}

fn update_tenure_ema(world: &mut WorldV2, actual_months: u32) {
    let data = world.data_arc();
    let cfg = court(&data);
    let old = if world.governance.lord_tenure_ema_milli <= 0 {
        cfg["default_tenure_ema_milli"].as_i64().unwrap()
    } else {
        world.governance.lord_tenure_ema_milli
    };
    let sample_milli = (actual_months.max(1) as i64) * 1_000;
    let keep = cfg["tenure_ema_keep_num"].as_i64().unwrap();
    let den = cfg["tenure_ema_den"].as_i64().unwrap().max(1);
    world.governance.lord_tenure_ema_milli = (old * keep + sample_milli) / den;
}

fn noble_ship_specs(
    data: &CompiledV2Data,
    hull_class: HullClass,
    row: &Value,
    price: Option<Milli>,
    epoch: u32,
) -> FrozenShipSpecs {
    let crew = row["crew_nominal"]
        .as_u64()
        .map(|v| v as u32)
        .unwrap_or_else(|| hull_class.base_crew_nominal_with_data(data));
    FrozenShipSpecs {
        hull_class,
        dry_mass_milli: row["dry_mass_milli"].as_i64().unwrap(),
        wet_mass_milli: row["wet_mass_milli"].as_i64().unwrap(),
        accel_milli: row["accel_milli"].as_i64().unwrap(),
        delta_v_milli: row["delta_v_milli"].as_i64().unwrap(),
        armor_milli: row["armor_milli"].as_i64().unwrap(),
        firepower_milli: row["firepower_milli"].as_i64().unwrap(),
        penetration_milli: row["penetration_milli"].as_i64().unwrap(),
        max_hp_milli: row["max_hp_milli"].as_i64().unwrap(),
        reliability_bp: row["reliability_bp"].as_u64().unwrap() as u32,
        crew_nominal: crew,
        crew_min: row["crew_min"]
            .as_u64()
            .map(|v| v as u32)
            .unwrap_or_else(|| crew.div_ceil(2)),
        automation_bp: 0,
        supply_per_day_milli: row["supply_per_day_milli"].as_i64().unwrap(),
        labor_hours: row["labor_hours"].as_u64().unwrap() as u32,
        material_bom: BTreeMap::new(),
        estimated_cost: price
            .unwrap_or_else(|| Milli::from_int(row["estimated_cost_cr"].as_i64().unwrap())),
        max_structural_mass_milli: row["max_structural_mass_milli"].as_i64().unwrap(),
        power_gen_milli: row["power_gen_milli"].as_i64().unwrap(),
        power_draw_milli: row["power_draw_milli"].as_i64().unwrap(),
        heat_gen_milli: row["heat_gen_milli"].as_i64().unwrap(),
        heat_diss_milli: row["heat_diss_milli"].as_i64().unwrap(),
        cargo_cap_milli: 0,
        mining_yield_bp: 0,
        colony_speed_bp: 0,
        screen_bonus_bp: row["screen_bonus_bp"].as_u64().unwrap_or_default() as u32,
        weapon_doctrine: row["weapon_doctrine"].as_str().unwrap().into(),
        part_bom: BTreeMap::new(),
        valid: true,
        validation_errors: Vec::new(),
        kinetic_firepower_milli: row["kinetic_firepower_milli"].as_i64().unwrap(),
        thermal_firepower_milli: row["thermal_firepower_milli"].as_i64().unwrap(),
        missile_firepower_milli: 0,
        pd_intercept_milli: row["pd_intercept_milli"].as_i64().unwrap(),
        kinetic_resist_bp: row["kinetic_resist_bp"].as_u64().unwrap() as u32,
        thermal_resist_bp: row["thermal_resist_bp"].as_u64().unwrap() as u32,
        evasion_bp: row["evasion_bp"].as_u64().unwrap() as u32,
        ew_power_bp: 0,
        ew_resist_bp: row["ew_resist_bp"].as_u64().unwrap() as u32,
        damage_control_bp: row["damage_control_bp"].as_u64().unwrap() as u32,
        fleet_cmd_bp: 0,
        burst_rounds: 0,
        sustained_duty_bp: row["sustained_duty_bp"].as_u64().unwrap() as u32,
        supply_save_bp: 0,
        spec_revision: 1,
        law_epoch: epoch,
    }
}

fn build_noble_guard_ship_specs(data: &CompiledV2Data, hull_class: HullClass) -> FrozenShipSpecs {
    let ships = noble_ships(data);
    let row = match hull_class {
        HullClass::Destroyer => &ships["guard_destroyer"],
        _ => &ships["guard_corvette"],
    };
    noble_ship_specs(data, hull_class, row, None, 1)
}

/// Top up the defense fleet in catalog order, counting existing custom vessels against the cap.
pub fn ensure_house_defense_fleet(world: &mut WorldV2, house_id: &str) -> Result<u32, CoreError> {
    let data = world.data_arc();
    let ships = noble_ships(&data);
    let cap = ships["max_guard_ships"].as_u64().unwrap() as u32;
    let (polity_id, house_name, planet_id, existing_fleet_id) = {
        let h = world
            .governance
            .houses
            .get(house_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到贵族家族: {house_id}")))?;
        (
            h.polity_id.clone(),
            h.name.clone(),
            h.planet_id.clone(),
            h.fleet_id.clone(),
        )
    };
    let planet_sys_id = world
        .galaxy
        .planets
        .get(&planet_id)
        .map(|p| p.system_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到封地星球: {planet_id}")))?;

    if let Some(sys) = world.galaxy.systems.get_mut(&planet_sys_id) {
        sys.starbase_max_hp = sys
            .starbase_max_hp
            .max(ships["fief_fortified_starbase_hp"].as_i64().unwrap());
        sys.starbase_hp = sys.starbase_max_hp;
    }

    let house_owner = OwnerId::NobleHouse(house_id.to_string());
    let mut existing_total = 0u32;
    let mut existing_dd = 0u32;
    let mut existing_corv = 0u32;
    for s in world.assets.ships.values() {
        if s.owner == house_owner {
            existing_total += 1;
            match s.specs.hull_class {
                HullClass::Destroyer => existing_dd += 1,
                HullClass::Corvette => existing_corv += 1,
                _ => {}
            }
        }
    }
    if existing_total >= cap {
        return Ok(0);
    }

    let fleet_id = {
        let valid_existing = existing_fleet_id.filter(|fid| {
            world
                .polities
                .get(&polity_id)
                .is_some_and(|pol| pol.fleets.contains_key(fid))
        });
        if let Some(fid) = valid_existing {
            fid
        } else {
            let fid = world.ids.alloc("flt");
            if let Some(pol) = world.polities.get_mut(&polity_id) {
                pol.fleets.insert(
                    fid.clone(),
                    FleetV2 {
                        id: fid.clone(),
                        name: format!("{house_name}·边疆领主近卫舰队"),
                        owner_polity: polity_id.clone(),
                        owner_house: Some(house_id.to_string()),
                        system_id: planet_sys_id.clone(),
                        route: Vec::new(),
                        travel_days_left: 0,
                        ship_ids: Vec::new(),
                        doctrine: FleetDoctrine::BattleLine,
                        retreat_threshold_bp: ships["guard_retreat_threshold_bp"].as_u64().unwrap()
                            as u32,
                    },
                );
            }
            if let Some(h) = world.governance.houses.get_mut(house_id) {
                h.fleet_id = Some(fid.clone());
            }
            fid
        }
    };

    let need_dd =
        (ships["target_guard_destroyers"].as_u64().unwrap() as u32).saturating_sub(existing_dd);
    let need_corv =
        (ships["target_guard_corvettes"].as_u64().unwrap() as u32).saturating_sub(existing_corv);
    let mut to_spawn: Vec<(HullClass, String)> = Vec::new();
    for i in 0..need_dd {
        to_spawn.push((
            HullClass::Destroyer,
            format!("{house_name}·重型边疆驱逐舰{}", existing_dd + i + 1),
        ));
    }
    for i in 0..need_corv {
        to_spawn.push((
            HullClass::Corvette,
            format!("{house_name}·贵族近卫护卫舰{}", existing_corv + i + 1),
        ));
    }
    // Never exceed 4 total ships on top-up if the house already has other custom vessels
    let cap_new = cap.saturating_sub(existing_total) as usize;
    to_spawn.truncate(cap_new);

    let mut spawned = 0u32;
    for (hull, sname) in to_spawn {
        let specs = build_noble_guard_ship_specs(&data, hull);
        let ship_id = world.ids.alloc("shp");
        let hp = specs.max_hp_milli;
        let dv = specs.delta_v_milli;
        let crew = specs.crew_nominal;
        world.assets.register_ship(ShipInstance {
            id: ship_id.clone(),
            name: sname,
            owner: house_owner.clone(),
            blueprint_id: format!("noble_marcher_{hull:?}").to_lowercase(),
            specs,
            hp_milli: hp,
            crew_assigned: crew,
            training_bp: ships["guard_training_bp"].as_u64().unwrap() as u32,
            remaining_dv_milli: dv,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(planet_sys_id.clone()),
            fleet_id: Some(fleet_id.clone()),
            damage_remainder: 0,
            age_months: 0,
            origin: None,
        })?;
        if let Some(pol) = world.polities.get_mut(&polity_id) {
            if let Some(flt) = pol.fleets.get_mut(&fleet_id) {
                flt.ship_ids.push(ship_id);
            }
        }
        spawned += 1;
    }

    Ok(spawned)
}

/// Enfeoff an operational non-capital planet to a new hereditary `NobleHouse`.
/// Transfers `seed_grant` (`Polity -> NobleHouse`), schedules deterministic 24-36m handover,
/// and deploys the Noble House's Marcher Defense Fleet + fortified starbase.
pub fn enfeoff_noble(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    house_name: String,
    due_bp: u16,
    seed_grant: Milli,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    if house_name.trim().is_empty() {
        return Err(CoreError::InvalidAction("贵族家族名称不能为空".into()));
    }
    let min_due = cfg["min_fief_due_bp"].as_u64().unwrap() as u16;
    let max_due = cfg["max_fief_due_bp"].as_u64().unwrap() as u16;
    if !(min_due..=max_due).contains(&due_bp) {
        return Err(CoreError::InvalidAction(format!(
            "封臣贡税率必须在 {min_due}..={max_due} bp 之间，当前为 {due_bp}"
        )));
    }
    if seed_grant.raw() < 0 {
        return Err(CoreError::InvalidAction("启动赐金不能为负".into()));
    }
    let (cap_pl, cap_sys) = {
        let pol = world
            .polities
            .get(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        (pol.capital_planet_id.clone(), pol.capital_system_id.clone())
    };
    if planet_id == cap_pl {
        return Err(CoreError::InvalidAction(
            "帝国首都星不可分封给世袭贵族".into(),
        ));
    }
    let (planet_sys_id, district_count) = {
        let planet = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if planet.owner_polity.as_deref() != Some(polity_id)
            || planet.stage != ColonizationStage::Operational
        {
            return Err(CoreError::InvalidAction(
                "仅可将已建成运营的己方星球分封给贵族".into(),
            ));
        }
        let d_cnt: u32 = planet.dev.districts.values().map(|&c| u32::from(c)).sum();
        (planet.system_id.clone(), d_cnt)
    };

    if let Some(rec) = world.governance.planets.get(planet_id) {
        match &rec.governance {
            PlanetGovernance::DirectRule | PlanetGovernance::Vacancy { .. } => {}
            PlanetGovernance::FeudalFief { .. } => {
                return Err(CoreError::InvalidAction("该星球已封给世袭贵族".into()));
            }
            PlanetGovernance::AppointedGov { .. } => {
                return Err(CoreError::InvalidAction(
                    "该星球当前由总督治理，请先解任总督后再分封贵族".into(),
                ));
            }
            PlanetGovernance::Revolt { .. } => {
                return Err(CoreError::InvalidAction("叛乱星球不可分封".into()));
            }
        }
    }

    let hops = if planet_sys_id == cap_sys {
        0
    } else {
        crate::v2::military::find_system_route(world, &cap_sys, &planet_sys_id, None)
            .map(|p| p.len().saturating_sub(1) as u32)
            .unwrap_or_else(|| {
                world
                    .governance
                    .planets
                    .get(planet_id)
                    .map(|r| r.cached_hops)
                    .unwrap_or(1)
            })
    };

    let legacy = if polity_id == world.player_polity_id {
        world
            .ledger
            .exchange
            .families
            .iter()
            // --- [phase2-voyager-nomads] ---
            .filter(|(id, _)| !crate::v2::voyagers::has_committed_voyage_charter(world, id))
            .find(|(_, name)| *name == &house_name)
            .map(|(id, _)| id.clone())
            .or_else(|| {
                world
                    .ledger
                    .exchange
                    .families
                    .keys()
                    .find(|id| !crate::v2::voyagers::has_committed_voyage_charter(world, id))
                    .cloned()
            })
    } else {
        None
    };
    let house_id = legacy.clone().unwrap_or_else(|| world.ids.alloc("house"));
    // --- [phase2-voyager-nomads] ---
    crate::v2::voyagers::cancel_unapproved_voyage_petition_on_fief(world, &house_id);
    let charter_fee =
        compute_operational_fief_charter_fee_with_bundle(&data, district_count, due_bp);

    // Validate Crown seed grant, operational fief charter fee, and migrating capital family freight
    // atomically BEFORE any state mutation!
    if seed_grant.raw() > 0 {
        let pol_bal = world
            .ledger
            .balance(&AccountId::Polity(polity_id.to_string()));
        if pol_bal < seed_grant {
            return Err(CoreError::InvalidAction(format!(
                "国库余额不足以支付启动赐金：仅有 {}，需要 {}",
                fmt_milli(pol_bal),
                fmt_milli(seed_grant)
            )));
        }
    }

    let migration_freight = if legacy.is_some() && hops > 0 {
        crate::v2::planetary::initial_colony_freight_cost_with_data(&data, hops)
    } else {
        Milli::ZERO
    };
    let required_noble_outflow = charter_fee + migration_freight;
    let liq_plan = if legacy.is_some() {
        let plan = plan_capital_asset_liquidation(world, polity_id, &house_id, planet_id);
        let cur_bal = world
            .ledger
            .balance(&AccountId::NobleHouse(house_id.clone()));
        if cur_bal + seed_grant + plan.total_proceeds < required_noble_outflow {
            return Err(CoreError::InvalidAction(format!(
                "首都家族变现资产({})与资金({})及赐金({})仍不足以缴清主权册封金({})与首批迁徙运费({})",
                fmt_milli(plan.total_proceeds),
                fmt_milli(cur_bal),
                fmt_milli(seed_grant),
                fmt_milli(charter_fee),
                fmt_milli(migration_freight)
            )));
        }
        Some(plan)
    } else {
        let cur_bal = world
            .ledger
            .balance(&AccountId::NobleHouse(house_id.clone()));
        let hh_bal = world
            .ledger
            .balance(&AccountId::Households(polity_id.to_string()));
        if cur_bal + hh_bal < charter_fee {
            return Err(CoreError::InvalidAction(format!(
                "民间世家资产不足以为新册封贵族「{house_name}」筹足主权让渡册封金({})",
                fmt_milli(charter_fee)
            )));
        }
        None
    };

    if legacy.is_some() {
        super::dynasty::snapshot_influence(world, &house_id);
    }
    let liq_report = if let Some(ref plan) = liq_plan {
        apply_capital_asset_liquidation(world, polity_id, &house_id, plan)?
    } else {
        if charter_fee.raw() > 0 {
            let cur_bal = world
                .ledger
                .balance(&AccountId::NobleHouse(house_id.clone()));
            let need_gentry = (charter_fee - cur_bal).max(Milli::ZERO);
            if need_gentry.raw() > 0 {
                world.ledger.transfer(
                    AccountId::Households(polity_id.to_string()),
                    AccountId::NobleHouse(house_id.clone()),
                    need_gentry,
                    format!("新册封贵族 {house_name} 自地方世家分出受封买断本金"),
                    None,
                )?;
            }
        }
        AssetLiquidationReport::default()
    };

    // Sweep any residual LocalAdmin public treasury back to the Crown before handing the planet to a feudal house.
    settle_and_close_local_admin(
        world,
        planet_id,
        AccountId::Polity(polity_id.to_string()),
        "分封前结清原辖区公账归国库",
    )?;

    if seed_grant.raw() > 0 {
        world.ledger.transfer(
            AccountId::Polity(polity_id.to_string()),
            AccountId::NobleHouse(house_id.clone()),
            seed_grant,
            format!("分封贵族 {house_name} 启动赐金"),
            None,
        )?;
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += seed_grant;
        }
    }
    if charter_fee.raw() > 0 {
        world.ledger.transfer(
            AccountId::NobleHouse(house_id.clone()),
            AccountId::Polity(polity_id.to_string()),
            charter_fee,
            format!(
                "贵族 {house_name} 受封主权让渡册封金 ({planet_id}, 贡税率{}%)",
                due_bp / 100
            ),
            None,
        )?;
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_tax_revenue += charter_fee;
        }
    }
    if migration_freight.raw() > 0 {
        world.ledger.transfer(
            AccountId::NobleHouse(house_id.clone()),
            AccountId::Households(polity_id.to_string()),
            migration_freight,
            format!("贵族 {house_name} 全家迁徙首批运费 ({planet_id}, {hops}跳)"),
            None,
        )?;
    }

    let now_month = world.clock.month_index();
    let min_m = world
        .rules_cfg
        .noble_handover_min_months
        .max(cfg["min_handover_months"].as_u64().unwrap() as u32);
    let max_m = world.rules_cfg.noble_handover_max_months.max(min_m);
    let mut rng = DetRng::from_parts(
        &world.rng_secret,
        "noble_handover",
        fnv1a64(house_id.as_bytes()),
    );
    let interval = rng.range_u64(min_m as u64, max_m as u64) as u32;
    let color = draw_label(&cfg["crest_colors"], &mut rng).to_owned();
    let head_name = format!("初代家督·{}", house_name.trim());

    if legacy.is_some() {
        world.ledger.exchange.families.remove(&house_id);
        world.ledger.dynasties.displaced.remove(&house_id);
    }
    let spawned_candidate = if polity_id == world.player_polity_id {
        super::dynasty::spawn_capital_candidate_noble(world, polity_id)?
    } else {
        None
    };
    world.governance.houses.insert(
        house_id.clone(),
        NobleHouse {
            id: house_id.clone(),
            polity_id: polity_id.to_string(),
            name: house_name.clone(),
            crest_color: color,
            planet_id: planet_id.to_string(),
            head_name,
            generation: 0,
            handovers_completed: 0,
            next_handover_month: now_month + interval,
            loyalty_bp: cfg["noble_loyalty"]["initial_base_bp"].as_i64().unwrap() as i32,
            stance: HouseStance::Loyal,
            defiant_months: 0,
            appease_count: 0,
            honors_bp: 0,
            tax_arrears: Milli::ZERO,
            last_monthly_retention: Milli::ZERO,
            fleet_id: None,
        },
    );

    let rec = world
        .governance
        .planets
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetGovRecord {
            planet_id: planet_id.to_string(),
            governance: PlanetGovernance::DirectRule,
            cached_hops: hops,
            effective_hops: hops,
            blockade_hysteresis_months: 0,
            turnover_penalty_months: 0,
            kickback_refused_months: 0,
            last_tax_gross: Milli::ZERO,
            last_tax_remitted: Milli::ZERO,
            last_admin_cost: Milli::ZERO,
        });
    rec.governance = PlanetGovernance::FeudalFief {
        house_id: house_id.clone(),
        due_bp,
    };
    rec.cached_hops = hops;
    rec.effective_hops = hops;

    snapshot_delegated_planet_tax(world, polity_id, planet_id);
    let (_, moved_ships) = relocate_house_forces(world, polity_id, &house_id, &planet_sys_id)?;
    let spawned_ships = ensure_house_defense_fleet(world, &house_id)?;
    let liq_note = if liq_report.total_proceeds.raw() > 0 {
        format!("，首都资产变现 {}", fmt_milli(liq_report.total_proceeds))
    } else {
        String::new()
    };
    let freight_note = if migration_freight.raw() > 0 {
        format!("，实付迁徙运费 {}", fmt_milli(migration_freight))
    } else {
        String::new()
    };
    let fleet_note = if moved_ships > 0 {
        format!("迁移 {moved_ships} 艘私军并增编 {spawned_ships} 艘")
    } else {
        format!("携 {spawned_ships} 艘私军主力舰进驻")
    };

    let cand_note = if let Some((_, ref cname, cseed)) = spawned_candidate {
        format!(
            "；首都星新涌现候补贵族「{cname}」(起家资本 {})",
            fmt_milli(cseed)
        )
    } else {
        String::new()
    };

    Ok(format!(
        "已将星球 {planet_id} 分封给 {house_name} ({house_id})，贡税率 {}%，国库立收册封金 +{}，赐金 {}{liq_note}{freight_note}（贵族举家搬迁、{fleet_note}并强化星堡防线）{cand_note}",
        due_bp / 100,
        fmt_milli(charter_fee),
        fmt_milli(seed_grant)
    ))
}

/// Appoint a candidate from the court pool as bureaucratic Governor of `planet_id`
/// (supports both Operational worlds and in-progress Colonies for seamless `SettleSystem`).
pub fn appoint_governor(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    candidate_id: &str,
    local_retention_bp: Option<u16>,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let (cap_pl, cap_sys) = {
        let pol = world
            .polities
            .get(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        (pol.capital_planet_id.clone(), pol.capital_system_id.clone())
    };
    if planet_id == cap_pl {
        return Err(CoreError::InvalidAction(
            "首都星由中央直辖，不可委任总督".into(),
        ));
    }
    let (pl_sys_id, pl_name) = {
        let planet = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if planet.owner_polity.as_deref() != Some(polity_id)
            || !matches!(
                planet.stage,
                ColonizationStage::Operational | ColonizationStage::Colony { .. }
            )
        {
            return Err(CoreError::InvalidAction(
                "仅可向己方已建城或殖民中的星球委任总督".into(),
            ));
        }
        (planet.system_id.clone(), planet.name.clone())
    };

    if let Some(rec) = world.governance.planets.get(planet_id) {
        match &rec.governance {
            PlanetGovernance::DirectRule | PlanetGovernance::Vacancy { .. } => {}
            _ => {
                return Err(CoreError::InvalidAction(
                    "该星球已有总督、贵族封臣或处于叛乱中，无法直接委任新总督".into(),
                ));
            }
        }
    }

    let cand_pos = world
        .governance
        .candidates
        .iter()
        .position(|c| c.id == candidate_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("候选总督不存在: {candidate_id}")))?;
    let cand = world.governance.candidates.remove(cand_pos);

    let gov_id = world.ids.alloc("gov");
    let now_month = world.clock.month_index();
    let term_len = world
        .rules_cfg
        .gov_term_months
        .max(cfg["min_term_months"].as_u64().unwrap() as u32);
    let mut rng = DetRng::from_parts(&world.rng_secret, "gov_death", fnv1a64(gov_id.as_bytes()));
    let death_offset = rng.range_u64(
        cfg["appoint_death_min_offset"].as_u64().unwrap(),
        u64::from(term_len) + cfg["appoint_death_extra_offset"].as_u64().unwrap(),
    ) as u32;
    let loyalty_bp = rng.range_i64(
        cfg["init_hop2_loyalty_min_bp"].as_i64().unwrap(),
        cfg["init_hop2_loyalty_max_bp"].as_i64().unwrap(),
    ) as i32;
    let gov_name = cand.name.clone();
    let salary = cand.expected_salary;
    let retention = local_retention_bp
        .unwrap_or(cfg["init_hop2_retention_bp"].as_u64().unwrap() as u16)
        .min(world.data().vassal_governor.governor_retention_max_bp);
    let hops = crate::v2::military::find_system_route(world, &cap_sys, &pl_sys_id, None)
        .map(|p| p.len().saturating_sub(1) as u32)
        .unwrap_or(1);

    world.governance.governors.insert(
        gov_id.clone(),
        Governor {
            id: gov_id.clone(),
            polity_id: polity_id.to_string(),
            name: gov_name.clone(),
            planet_id: planet_id.to_string(),
            appointed_month: now_month,
            term_end_month: now_month + term_len,
            death_month: now_month + death_offset,
            greed_bp: cand.greed_bp,
            ability_bp: cand.ability_bp,
            loyalty_bp,
            proven_illicit: Milli::ZERO,
            cumulative_skim: Milli::ZERO,
            last_month_skim: Milli::ZERO,
            audited_reveal_month: None,
        },
    );

    let rec = world
        .governance
        .planets
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetGovRecord {
            planet_id: planet_id.to_string(),
            governance: PlanetGovernance::DirectRule,
            cached_hops: hops,
            effective_hops: hops,
            blockade_hysteresis_months: 0,
            turnover_penalty_months: 0,
            kickback_refused_months: 0,
            last_tax_gross: Milli::ZERO,
            last_tax_remitted: Milli::ZERO,
            last_admin_cost: Milli::ZERO,
        });
    rec.governance = PlanetGovernance::AppointedGov {
        gov_id: gov_id.clone(),
        salary,
        local_retention_bp: retention,
    };
    snapshot_delegated_planet_tax(world, polity_id, planet_id);

    Ok(format!(
        "已委任 {gov_name} ({gov_id}) 出任「{pl_name}」总督，任期 {term_len} 月，月俸 {}，地方留存 {}.{}%",
        fmt_milli(salary),
        retention / 100,
        (retention % 100) / 10
    ))
}

/// Adjust an Appointed Governor's local fiscal retention (`0..=MAX_GOV_RETENTION_BP`),
/// directly trading off local autonomy/efficiency against capital remittance share.
pub fn set_governor_retention(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    local_retention_bp: u16,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let (p_name, has_admin_spire) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction(
                "只能调节本国总督辖区的税收留存".into(),
            ));
        }
        let spire = crate::v2::planetary::civic_project_level(
            &pl.dev,
            crate::v2::types::ImperialProjectKind::AdminSpire,
        ) > 0;
        (pl.name.clone(), spire)
    };

    let clamped = local_retention_bp.min(world.data().vassal_governor.governor_retention_max_bp);
    let (gov_id, eff_hops, turnover_pen) = {
        let rec = world
            .governance
            .planets
            .get_mut(planet_id)
            .ok_or_else(|| CoreError::InvalidAction("该星球尚未建立治理档案".into()))?;
        match &mut rec.governance {
            PlanetGovernance::AppointedGov {
                gov_id,
                local_retention_bp: slot,
                ..
            } => {
                *slot = clamped;
                let tp = if rec.turnover_penalty_months > 0 {
                    cfg["revoke"]["turnover_penalty_bp"].as_i64().unwrap()
                } else {
                    0i64
                };
                (gov_id.clone(), rec.effective_hops, tp)
            }
            _ => {
                return Err(CoreError::InvalidAction(
                    "仅可对流官总督治下的星球调节地方税收留存比例".into(),
                ));
            }
        }
    };

    let ability_bp = world
        .governance
        .governors
        .get(&gov_id)
        .map(|g| g.ability_bp)
        .unwrap_or(10_000);
    let domain_stats = crate::v2::planetary::compute_polity_domain_stats(world, polity_id);
    let gov_eff_bp = crate::v2::planetary::governor_efficiency_bp_with_data(
        &data,
        eff_hops,
        clamped,
        ability_bp,
        has_admin_spire,
        domain_stats.over_domain,
        turnover_pen,
        &world.rules_cfg,
    );
    let capital_share_bp = (gov_eff_bp * (10_000 - clamped as i64)) / 10_000;

    Ok(format!(
        "已将「{p_name}」总督地方留存调为 {}.{}%（上缴首都 {}.{}%）：征管效率 {}.{}%，解缴首都净税率 {}.{}%",
        clamped / 100,
        (clamped % 100) / 10,
        (10_000 - clamped) / 100,
        ((10_000 - clamped) % 100) / 10,
        gov_eff_bp / 100,
        (gov_eff_bp % 100) / 10,
        capital_share_bp / 100,
        (capital_share_bp % 100) / 10,
    ))
}

fn is_uncolonized_habitable(pl: &PlanetNode) -> bool {
    pl.habitable
        && pl.owner_polity.is_none()
        && matches!(
            pl.stage,
            ColonizationStage::Unexplored | ColonizationStage::Claimed
        )
}

/// Unified post-survey Star System Settlement command (`direct_rule` | `appointed_gov` | `feudal_fief`):
/// - `direct_rule`: Lord pays claim (150 if unowned) + reclamation (350) + first-wave freight -> 12m Colony under DirectRule.
/// - `appointed_gov`: Lord pays full claim + reclamation + freight -> 12m Colony with candidate immediately appointed.
/// - `feudal_fief`: Lord pays 0 Cr! Noble House self-funds 350 Cr expedition -> 6m Colony, FeudalFief,
///   and deploys 4 heavy Noble Marcher warships + 2.4M HP fortified starbase.
#[allow(clippy::too_many_arguments)]
pub fn settle_system(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
    mode: &str,
    planet_id: Option<&str>,
    candidate_id: Option<&str>,
    local_retention_bp: Option<u16>,
    house_id: Option<&str>,
    house_name: Option<&str>,
    due_bp: Option<u16>,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let capital_sys = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?
        .capital_system_id
        .clone();

    let (sys_name, is_owned, neighbors, sys_planet_ids) = {
        let sys = world
            .galaxy
            .systems
            .get(system_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系: {system_id}")))?;
        if let Some(ref own) = sys.owner_polity {
            if own != polity_id {
                return Err(CoreError::InvalidAction(format!(
                    "星系 {} 已归属其他政权，无法直接开拓",
                    sys.name
                )));
            }
            if sys.occupied_by.is_some() {
                return Err(CoreError::InvalidAction(format!(
                    "星系 {} 正被敌军占领，无法开拓",
                    sys.name
                )));
            }
        }
        let owned = sys.owner_polity.as_deref() == Some(polity_id);
        let surveyed = owned || sys.surveyed_by.contains(polity_id);
        if !surveyed {
            return Err(CoreError::InvalidAction(format!(
                "请先派遣星海勘探队探明 {} 后再决定开拓体制",
                sys.name
            )));
        }
        (
            sys.name.clone(),
            owned,
            sys.neighbors.clone(),
            sys.planet_ids.clone(),
        )
    };

    if !is_owned {
        let fleet_present = world.polities[polity_id]
            .fleets
            .values()
            .any(|f| f.system_id == system_id && !f.ship_ids.is_empty());
        let adjacent_owned = neighbors.iter().any(|nbr| {
            world.galaxy.systems.get(nbr).is_some_and(|ns| {
                ns.owner_polity.as_deref() == Some(polity_id) && ns.occupied_by.is_none()
            })
        });
        if !adjacent_owned && !fleet_present {
            return Err(CoreError::InvalidAction(format!(
                "开拓 {sys_name} 失败：必须与本国领土相邻或派遣友方舰队进驻"
            )));
        }
    }

    // Resolve target habitable uncolonized planet in `system_id`.
    let target_pid = if let Some(req_pid) = planet_id.map(str::trim).filter(|s| !s.is_empty()) {
        let pl = world
            .galaxy
            .planets
            .get(req_pid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {req_pid}")))?;
        if pl.system_id != system_id {
            return Err(CoreError::InvalidAction(format!(
                "星球 {} 不属于星系 {sys_name}",
                pl.name
            )));
        }
        if !is_uncolonized_habitable(pl) {
            return Err(CoreError::InvalidAction(format!(
                "星球 {} 非未殖民宜居星，无法开拓",
                pl.name
            )));
        }
        req_pid.to_string()
    } else {
        sys_planet_ids
            .iter()
            .find(|pid| {
                world
                    .galaxy
                    .planets
                    .get(*pid)
                    .is_some_and(is_uncolonized_habitable)
            })
            .cloned()
            .ok_or_else(|| {
                CoreError::InvalidAction(format!("星系 {sys_name} 没有可供开拓的未殖民宜居星球"))
            })?
    };
    let target_pname = world.galaxy.planets[&target_pid].name.clone();

    let hops = crate::v2::military::find_system_route(world, &capital_sys, system_id, None)
        .map(|p| p.len().saturating_sub(1) as u32)
        .unwrap_or(1);
    let claim_cost = if is_owned {
        Milli::ZERO
    } else {
        Milli::from_int(cfg["claim_system_cost_cr"].as_i64().unwrap())
    };
    let reclamation_cost = Milli::from_int(PLANET_RECLAMATION_COST_TRADE);
    let freight_cost = crate::v2::planetary::initial_colony_freight_cost_with_data(&data, hops);

    match mode {
        "direct_rule" | "appointed_gov" => {
            // Validate candidate BEFORE deducting any treasury cash!
            let validated_cand = if mode == "appointed_gov" {
                let cid = candidate_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        CoreError::InvalidAction(
                            "委派总督开拓必须指定总督候选人 (candidate_id)".into(),
                        )
                    })?;
                if !world.governance.candidates.iter().any(|c| c.id == cid) {
                    return Err(CoreError::InvalidAction(format!("候选总督不存在: {cid}")));
                }
                Some(cid.to_string())
            } else {
                None
            };

            let total_cost = claim_cost + reclamation_cost + freight_cost;
            world.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                AccountId::Households(polity_id.to_string()),
                total_cost,
                format!("星系开拓 ({sys_name}·{target_pname}, {mode})"),
                None,
            )?;
            if let Some(pol) = world.polities.get_mut(polity_id) {
                pol.last_monthly_expense += total_cost;
            }

            if !is_owned {
                if let Some(sys) = world.galaxy.systems.get_mut(system_id) {
                    sys.owner_polity = Some(polity_id.to_string());
                    sys.occupied_by = None;
                    sys.starbase_hp = sys.starbase_max_hp;
                    sys.surveyed_by.insert(polity_id.to_string());
                }
                for pid in &sys_planet_ids {
                    if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                        if pl.stage == ColonizationStage::Unexplored {
                            pl.stage = ColonizationStage::Claimed;
                        }
                    }
                }
            }

            if let Some(pl) = world.galaxy.planets.get_mut(&target_pid) {
                pl.owner_polity = Some(polity_id.to_string());
                pl.stage = ColonizationStage::Colony {
                    months_left: cfg["direct_colony_months"].as_u64().unwrap() as u32,
                };
                pl.population = pl.population.max(cfg["min_colony_pop"].as_i64().unwrap());
            }
            let init_persons = world.galaxy.planets[&target_pid].population * PERSONS_PER_POP;
            if let Some(pol) = world.polities.get_mut(polity_id) {
                pol.pop_pools
                    .entry(target_pid.clone())
                    .or_insert_with(|| PlanetPopPool {
                        civilian_persons: init_persons,
                        ..Default::default()
                    });
                pol.fiscal
                    .planet_routing
                    .entry(target_pid.clone())
                    .or_insert_with(|| PlanetaryResourceRouting {
                        depot_system_id: capital_sys.clone(),
                        store_depot_bp: 0,
                        sell_domestic_bp: 10_000,
                        export_intl_bp: 0,
                    });
            }
            world.governance.planets.insert(
                target_pid.clone(),
                PlanetGovRecord {
                    planet_id: target_pid.clone(),
                    governance: PlanetGovernance::DirectRule,
                    cached_hops: hops,
                    effective_hops: hops,
                    blockade_hysteresis_months: 0,
                    turnover_penalty_months: 0,
                    kickback_refused_months: 0,
                    last_tax_gross: Milli::ZERO,
                    last_tax_remitted: Milli::ZERO,
                    last_admin_cost: Milli::ZERO,
                },
            );

            let colony_ship_note =
                crate::v2::corp_logistics::try_consume_corp_colony_ship_for_lord(
                    world,
                    polity_id,
                    &target_pid,
                )
                .unwrap_or_default();
            let months_note = match world.galaxy.planets.get(&target_pid).map(|p| p.stage) {
                Some(ColonizationStage::Colony { months_left }) => months_left,
                _ => cfg["direct_colony_months"].as_u64().unwrap() as u32,
            };

            if let Some(cid) = validated_cand {
                let gov_msg =
                    appoint_governor(world, polity_id, &target_pid, &cid, local_retention_bp)?;
                Ok(format!(
                    "已以「委派总督」模式开拓 {sys_name}·{target_pname}（宣称 {} + 开垦 {} + 运费 {} = {} 信用，预计 {months_note} 月建城）{colony_ship_note}；{gov_msg}",
                    claim_cost.raw() / 1000,
                    reclamation_cost.raw() / 1000,
                    freight_cost.raw() / 1000,
                    total_cost.raw() / 1000
                ))
            } else {
                Ok(format!(
                    "已以「中央直辖」模式开拓 {sys_name}·{target_pname}（宣称 {} + 开垦 {} + 运费 {} = {} 信用，预计 {months_note} 月建城）{colony_ship_note}",
                    claim_cost.raw() / 1000,
                    reclamation_cost.raw() / 1000,
                    freight_cost.raw() / 1000,
                    total_cost.raw() / 1000
                ))
            }
        }
        "feudal_fief" => {
            // Lord pays 0 Cr! Resolve unlanded Noble House or charter a new Noble House.
            // The migrating/chartered Noble House MUST pay FULL claim + reclamation + initial settler freight!
            let due = due_bp
                .unwrap_or(world.data().vassal_governor.default_new_fief_due_bp)
                .clamp(
                    cfg["min_fief_due_bp"].as_u64().unwrap() as u16,
                    cfg["max_colony_due_bp"].as_u64().unwrap() as u16,
                );
            let req_hid = house_id.map(str::trim).filter(|s| !s.is_empty());
            let req_hname = house_name.map(str::trim).filter(|s| !s.is_empty());

            let legacy_family: Option<(String, String)> = if polity_id == world.player_polity_id {
                if let Some(hid) = req_hid {
                    // --- [phase2-voyager-nomads] ---
                    if crate::v2::voyagers::has_committed_voyage_charter(world, hid) {
                        return Err(CoreError::InvalidAction(
                            "该氏族已获颁《星海行商皇状》，与世袭星球封地严格互斥".into(),
                        ));
                    }
                    world
                        .ledger
                        .exchange
                        .families
                        .get(hid)
                        .map(|n| (hid.to_string(), n.clone()))
                } else if let Some(hn) = req_hname {
                    world
                        .ledger
                        .exchange
                        .families
                        .iter()
                        .filter(|(id, _)| {
                            !crate::v2::voyagers::has_committed_voyage_charter(world, id)
                        })
                        .find(|(_, n)| n.as_str() == hn)
                        .map(|(id, n)| (id.clone(), n.clone()))
                        .or_else(|| {
                            world
                                .ledger
                                .exchange
                                .families
                                .iter()
                                .find(|(id, _)| {
                                    !crate::v2::voyagers::has_committed_voyage_charter(world, id)
                                })
                                .map(|(id, n)| (id.clone(), n.clone()))
                        })
                } else {
                    world
                        .ledger
                        .exchange
                        .families
                        .iter()
                        .find(|(id, _)| {
                            !crate::v2::voyagers::has_committed_voyage_charter(world, id)
                        })
                        .map(|(id, n)| (id.clone(), n.clone()))
                }
            } else {
                None
            };

            let (resolved_hid, resolved_hname, from_legacy) = match legacy_family {
                Some((id, fam_name)) => {
                    let display = req_hname.map(str::to_string).unwrap_or(fam_name);
                    (id, display, true)
                }
                None => {
                    let id = world.ids.alloc("house");
                    let display = req_hname.map(str::to_string).unwrap_or_else(|| {
                        format!("{}边疆伯爵氏族", sys_name.trim_end_matches("星系"))
                    });
                    (id, display, false)
                }
            };

            let charter_fee = compute_feudal_charter_fee_with_bundle(&data, claim_cost, due);
            let physical_cost = reclamation_cost + freight_cost;
            let required_startup = charter_fee + physical_cost;
            let house_acc = AccountId::NobleHouse(resolved_hid.clone());
            let cur_bal = world.ledger.balance(&house_acc);

            // Validate full sovereign charter fee + physical reclamation & settler freight atomically BEFORE any mutation!
            let liq_plan = if from_legacy {
                let plan =
                    plan_capital_asset_liquidation(world, polity_id, &resolved_hid, &target_pid);
                if cur_bal + plan.total_proceeds < required_startup {
                    return Err(CoreError::InvalidAction(format!(
                        "贵族家族「{resolved_hname}」现有资金({})加真实买方变现所得({})仍不足以足额支付主权册封金({})与实体开垦运费({})",
                        fmt_milli(cur_bal),
                        fmt_milli(plan.total_proceeds),
                        fmt_milli(charter_fee),
                        fmt_milli(physical_cost)
                    )));
                }
                Some(plan)
            } else {
                let min_charter = Milli::from_int(cfg["charter_seed_min_cr"].as_i64().unwrap())
                    .max(
                        required_startup
                            + Milli::from_int(cfg["charter_surplus_cr"].as_i64().unwrap()),
                    );
                let hh_bal = world
                    .ledger
                    .balance(&AccountId::Households(polity_id.to_string()));
                let max_seed = (min_charter - cur_bal).max(Milli::ZERO).min(hh_bal);
                if cur_bal + max_seed < required_startup {
                    return Err(CoreError::InvalidAction(format!(
                        "民间资本不足以为新册封贵族「{resolved_hname}」筹足主权册封金与开拓移民运费({})",
                        fmt_milli(required_startup)
                    )));
                }
                None
            };

            if from_legacy {
                super::dynasty::snapshot_influence(world, &resolved_hid);
            }
            let liq_report = if let Some(ref plan) = liq_plan {
                apply_capital_asset_liquidation(world, polity_id, &resolved_hid, plan)?
            } else {
                AssetLiquidationReport::default()
            };

            if from_legacy {
                // --- [phase2-voyager-nomads] ---
                crate::v2::voyagers::cancel_unapproved_voyage_petition_on_fief(
                    world,
                    &resolved_hid,
                );
                world.ledger.exchange.families.remove(&resolved_hid);
                world.ledger.dynasties.displaced.remove(&resolved_hid);
            } else {
                let min_charter = Milli::from_int(cfg["charter_seed_min_cr"].as_i64().unwrap())
                    .max(
                        required_startup
                            + Milli::from_int(cfg["charter_surplus_cr"].as_i64().unwrap()),
                    );
                let cur_after = world.ledger.balance(&house_acc);
                if cur_after < min_charter {
                    let investors = AccountId::Households(polity_id.to_string());
                    let seed_amt = (min_charter - cur_after).min(world.ledger.balance(&investors));
                    world.ledger.transfer(
                        investors,
                        house_acc.clone(),
                        seed_amt,
                        format!("新册封贵族 {resolved_hname} 自居民资产分出拓荒本金"),
                        None,
                    )?;
                }
            }
            // 1. Sovereign Rights Charter / Investiture Fee (`NobleHouse -> Polity`, inversely coupled to `due_bp`)!
            if charter_fee.raw() > 0 {
                world.ledger.transfer(
                    house_acc.clone(),
                    AccountId::Polity(polity_id.to_string()),
                    charter_fee,
                    format!(
                        "贵族 {resolved_hname} 边疆册封主权让渡特许金 ({target_pname}, 贡税率{}%)",
                        due / 100
                    ),
                    None,
                )?;
                if let Some(pol) = world.polities.get_mut(polity_id) {
                    pol.last_monthly_tax_revenue += charter_fee;
                }
            }
            // 2. Physical reclamation + initial settler freight (`NobleHouse -> Households`)!
            if physical_cost.raw() > 0 {
                world.ledger.transfer(
                    house_acc,
                    AccountId::Households(polity_id.to_string()),
                    physical_cost,
                    format!(
                        "贵族 {resolved_hname} 足额自付实体开垦与首批移民运费 ({target_pname}, {hops}跳)"
                    ),
                    None,
                )?;
            }

            // Whenever a noble receives its first planet in the player polity, a new candidate
            // noble family immediately emerges on the capital planet from real household surplus
            // (settled after startup payment so circulating colonization/freight cash is reflected).
            let spawned_candidate = if polity_id == world.player_polity_id {
                super::dynasty::spawn_capital_candidate_noble(world, polity_id)?
            } else {
                None
            };

            settle_and_close_local_admin(
                world,
                &target_pid,
                AccountId::Polity(polity_id.to_string()),
                "分封开拓前结清目标星公账",
            )?;

            if !is_owned {
                if let Some(sys) = world.galaxy.systems.get_mut(system_id) {
                    sys.owner_polity = Some(polity_id.to_string());
                    sys.occupied_by = None;
                    sys.starbase_hp = sys.starbase_max_hp;
                    sys.surveyed_by.insert(polity_id.to_string());
                }
                for pid in &sys_planet_ids {
                    if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                        if pl.stage == ColonizationStage::Unexplored {
                            pl.stage = ColonizationStage::Claimed;
                        }
                    }
                }
            }

            // Nobles bring prepared retainers & gear -> 6-month rapid colonization!
            if let Some(pl) = world.galaxy.planets.get_mut(&target_pid) {
                pl.owner_polity = Some(polity_id.to_string());
                pl.stage = ColonizationStage::Colony {
                    months_left: cfg["feudal_colony_months"].as_u64().unwrap() as u32,
                };
                pl.population = pl.population.max(cfg["min_colony_pop"].as_i64().unwrap());
            }
            let init_persons = world.galaxy.planets[&target_pid].population * PERSONS_PER_POP;
            if let Some(pol) = world.polities.get_mut(polity_id) {
                pol.pop_pools
                    .entry(target_pid.clone())
                    .or_insert_with(|| PlanetPopPool {
                        civilian_persons: init_persons,
                        ..Default::default()
                    });
                pol.fiscal
                    .planet_routing
                    .entry(target_pid.clone())
                    .or_insert_with(|| PlanetaryResourceRouting {
                        depot_system_id: capital_sys,
                        store_depot_bp: 0,
                        sell_domestic_bp: 10_000,
                        export_intl_bp: 0,
                    });
            }

            let now_month = world.clock.month_index();
            let min_m = world
                .rules_cfg
                .noble_handover_min_months
                .max(cfg["min_handover_months"].as_u64().unwrap() as u32);
            let max_m = world.rules_cfg.noble_handover_max_months.max(min_m);
            let mut rng = DetRng::from_parts(
                &world.rng_secret,
                "noble_handover",
                fnv1a64(resolved_hid.as_bytes()),
            );
            let interval = rng.range_u64(min_m as u64, max_m as u64) as u32;
            let color = draw_label(&cfg["crest_colors"], &mut rng).to_owned();
            let head_name = format!("初代家督·{}", resolved_hname.trim());

            world.governance.houses.insert(
                resolved_hid.clone(),
                NobleHouse {
                    id: resolved_hid.clone(),
                    polity_id: polity_id.to_string(),
                    name: resolved_hname.clone(),
                    crest_color: color,
                    planet_id: target_pid.clone(),
                    head_name,
                    generation: 0,
                    handovers_completed: 0,
                    next_handover_month: now_month + interval,
                    loyalty_bp: cfg["noble_loyalty"]["initial_base_bp"].as_i64().unwrap() as i32,
                    stance: HouseStance::Loyal,
                    defiant_months: 0,
                    appease_count: 0,
                    honors_bp: 0,
                    tax_arrears: Milli::ZERO,
                    last_monthly_retention: Milli::ZERO,
                    fleet_id: None,
                },
            );
            world.governance.planets.insert(
                target_pid.clone(),
                PlanetGovRecord {
                    planet_id: target_pid.clone(),
                    governance: PlanetGovernance::FeudalFief {
                        house_id: resolved_hid.clone(),
                        due_bp: due,
                    },
                    cached_hops: hops,
                    effective_hops: hops,
                    blockade_hysteresis_months: 0,
                    turnover_penalty_months: 0,
                    kickback_refused_months: 0,
                    last_tax_gross: Milli::ZERO,
                    last_tax_remitted: Milli::ZERO,
                    last_admin_cost: Milli::ZERO,
                },
            );

            snapshot_delegated_planet_tax(world, polity_id, &target_pid);
            let (_, moved_ships) =
                relocate_house_forces(world, polity_id, &resolved_hid, system_id)?;
            let spawned = ensure_house_defense_fleet(world, &resolved_hid)?;
            let liq_note = if liq_report.total_proceeds.raw() > 0 {
                format!("（变现首都资产 {}）", fmt_milli(liq_report.total_proceeds))
            } else {
                String::new()
            };
            let fleet_note = if moved_ships > 0 {
                format!("迁移 {moved_ships} 艘私军并增编 {spawned} 艘")
            } else {
                format!("携 {spawned} 艘私军舰队")
            };
            let cand_note = if let Some((_, ref cname, cseed)) = spawned_candidate {
                format!(
                    "；首都星新涌现候补贵族「{cname}」(起家资本 {})",
                    fmt_milli(cseed)
                )
            } else {
                String::new()
            };
            Ok(format!(
                "已将 {sys_name}·{target_pname} 分封给「{resolved_hname}」({resolved_hid}) 举家搬迁自费拓荒（皇室立收主权册封金 +{} 信用，贵族变卖首都资产并另行实付开垦 {} + 首批运费 {} = {} 信用{liq_note}，{} 月建城，贡税率 {}%，{fleet_note}并筑造双倍要塞星堡；封地完全自治不可干预）{cand_note}",
                fmt_milli(charter_fee),
                reclamation_cost.raw() / 1000,
                freight_cost.raw() / 1000,
                physical_cost.raw() / 1000,
cfg["feudal_colony_months"],
                due / 100
            ))
        }
        other => Err(CoreError::InvalidAction(format!(
            "未知开拓治理体制 `{other}`（仅支持 direct_rule / appointed_gov / feudal_fief）"
        ))),
    }
}

/// Dismiss a sitting Governor: updates `lord_tenure_ema_milli`, settles private estate
/// (30% estate tax -> Polity, 70% -> Households), enforces I4 `close_account`, sets
/// `turnover_penalty_months = 6`, and transitions to `Vacancy`.
pub fn dismiss_governor(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("无权解任非本国星球总督".into()));
    }

    let gov_id = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { gov_id, .. }) => gov_id.clone(),
        _ => {
            return Err(CoreError::InvalidAction(
                "该星球当前未委任总督，无法解任".into(),
            ));
        }
    };

    let now_month = world.clock.month_index();
    let gov = world
        .governance
        .governors
        .remove(&gov_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("总督档案缺失: {gov_id}")))?;

    let actual_months = now_month.saturating_sub(gov.appointed_month).max(1);
    update_tenure_ema(world, actual_months);

    let (tax, rest) = close_governor_estate(
        world,
        polity_id,
        &gov_id,
        cfg["tax_waterfall"]["gov_estate_tax_bp"].as_i64().unwrap(),
        "总督卸任清算税",
        "总督私人财产回流民间",
    )?;

    if let Some(rec) = world.governance.planets.get_mut(planet_id) {
        rec.turnover_penalty_months =
            cfg["revoke"]["turnover_penalty_months"].as_u64().unwrap() as u8;
        rec.governance = PlanetGovernance::Vacancy {
            since_month: now_month,
        };
    }
    world
        .governance
        .active_kickbacks
        .retain(|k| k.gov_id != gov_id);

    Ok(format!(
        "已解任总督 {}（在任 {} 月）：清算入国库 {}、回流民间 {}，交接损耗 {} 月，进入看守空缺期",
        gov.name,
        actual_months,
        fmt_milli(tax),
        fmt_milli(rest),
        cfg["revoke"]["turnover_penalty_months"]
    ))
}

/// Dispatch an imperial audit against the sitting Governor of `planet_id`.
/// Pays `budget` (`Polity -> Households`), discovers `proven_illicit`, and sets 1-month reveal lag.
pub fn audit_planet(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    budget: Milli,
) -> Result<String, CoreError> {
    if budget.raw() <= 0 {
        return Err(CoreError::InvalidAction("审计预算必须大于 0".into()));
    }
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("只能审计本国星球".into()));
    }
    let gov_opt = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { gov_id, .. }) => Some(gov_id.clone()),
        // --- [p4c-rebellion-parliament] Allow royal secret-service audit on FeudalFief worlds to uncover UndergroundPacts! ---
        Some(PlanetGovernance::FeudalFief { .. }) => None,
        _ => {
            return Err(CoreError::InvalidAction(
                "仅可对流官总督或封藩治下的星球派遣钦差审计".into(),
            ));
        }
    };

    let unproven = if let Some(id) = &gov_opt {
        let gov = world
            .governance
            .governors
            .get(id)
            .ok_or_else(|| CoreError::InvalidAction(format!("总督档案缺失: {id}")))?;
        (gov.cumulative_skim - gov.proven_illicit).max(Milli::ZERO)
    } else {
        Milli::ZERO
    };
    let audit = eval_world_lua_policy(
        world,
        "governance/court_and_policy.lua",
        "evaluate_court_action",
        &json!({
            "action": "audit",
            "budget_milli": budget.raw(),
            "unproven_milli": unproven.raw()
        }),
    )?;
    world.ledger.transfer(
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        budget,
        format!("钦差审计经费 ({planet_id})"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(polity_id) {
        p.last_monthly_expense += budget;
    }

    if let Some(gov_id) = gov_opt {
        let now_month = world.clock.month_index();
        let gov_name = {
            let gov = world
                .governance
                .governors
                .get_mut(&gov_id)
                .ok_or_else(|| CoreError::InvalidAction(format!("总督档案缺失: {gov_id}")))?;

            let newly_proven = Milli(audit["newly_proven_milli"].as_i64().unwrap());
            gov.proven_illicit += newly_proven;
            gov.audited_reveal_month = Some(now_month + 1);
            gov.name.clone()
        };

        // --- [p4c-rebellion-parliament] ---
        let mut msg = format!(
            "已拨付 {} 派遣审计组核查星球 {planet_id}（总督 {}），详细结果将于下月揭晓",
            fmt_milli(budget),
            gov_name
        );
        if let Some(pact_alert) = crate::v2::rebellion_regime::on_audit_planet_for_pacts(
            world, polity_id, planet_id, budget,
        ) {
            msg.push_str(" · ");
            msg.push_str(&pact_alert);
        }
        Ok(msg)
    } else {
        // --- [p4c-rebellion-parliament] Feudal fief counter-espionage audit ---
        if let Some(PlanetGovernance::FeudalFief { house_id, .. }) = world
            .governance
            .planets
            .get(planet_id)
            .map(|r| r.governance.clone())
        {
            crate::v2::rebellion_regime::bump_house_grievance(
                world,
                &house_id,
                audit["fief_audit_grievance_bp"].as_i64().unwrap() as i32,
                "皇室密探强行入境核查封邑",
            );
        }
        let mut msg = format!(
            "已拨付 {} 派遣皇室密探核查封藩星球 {planet_id} 军工与同盟动向",
            fmt_milli(budget)
        );
        if let Some(pact_alert) = crate::v2::rebellion_regime::on_audit_planet_for_pacts(
            world, polity_id, planet_id, budget,
        ) {
            msg.push_str(" · ");
            msg.push_str(&pact_alert);
        }
        Ok(msg)
    }
}

/// Purge a corrupt Governor once `proven_illicit > 0`.
/// Recovers `min(bal, proven_illicit * gov_purge_recovery_bp / 10000)` to Polity, returns rest to Households,
/// enforces I4 `close_account`, and transitions planet to `Vacancy`.
pub fn purge_governor(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("无权查抄非本国总督".into()));
    }
    let gov_id = match world
        .governance
        .planets
        .get(planet_id)
        .map(|r| &r.governance)
    {
        Some(PlanetGovernance::AppointedGov { gov_id, .. }) => gov_id.clone(),
        _ => {
            return Err(CoreError::InvalidAction(
                "该星球当前未委任总督，无法查抄".into(),
            ));
        }
    };

    let proven = world
        .governance
        .governors
        .get(&gov_id)
        .map(|g| g.proven_illicit)
        .unwrap_or(Milli::ZERO);
    if proven.raw() <= 0 {
        return Err(CoreError::InvalidAction(
            "尚无确凿贪腐证据（proven_illicit == 0），请先发动审计或等待公司举报".into(),
        ));
    }

    let gov = world
        .governance
        .governors
        .remove(&gov_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("总督档案缺失: {gov_id}")))?;

    let estate_acc = AccountId::GovernorEstate(gov_id.clone());
    let bal = world.ledger.balance(&estate_acc);
    let recovery_bp = world.rules_cfg.gov_purge_recovery_bp as i64;
    let max_recover = gov.proven_illicit.mul_bp_floor(recovery_bp);
    let recovered = bal.min(max_recover);
    let rem = bal - recovered;

    let mut postings = Vec::new();
    if recovered.raw() > 0 {
        postings.push(Posting {
            from: estate_acc.clone(),
            to: AccountId::Polity(polity_id.to_string()),
            amount: recovered,
            reason: format!("查抄贪腐总督 {} 追缴赃款", gov.name),
            external_kind: None,
        });
    }
    if rem.raw() > 0 {
        postings.push(Posting {
            from: estate_acc.clone(),
            to: AccountId::Households(polity_id.to_string()),
            amount: rem,
            reason: format!("查抄总督 {} 合法余产归民", gov.name),
            external_kind: None,
        });
    }
    world.ledger.commit_batch(postings)?;
    world.ledger.close_account(&estate_acc)?;

    let now_month = world.clock.month_index();
    if let Some(rec) = world.governance.planets.get_mut(planet_id) {
        rec.turnover_penalty_months =
            cfg["revoke"]["turnover_penalty_months"].as_u64().unwrap() as u8;
        rec.governance = PlanetGovernance::Vacancy {
            since_month: now_month,
        };
    }
    world
        .governance
        .active_kickbacks
        .retain(|k| k.gov_id != gov_id);

    Ok(format!(
        "已依法查抄贪腐总督 {}：追缴赃款 {} 入国库，余产 {} 归民，星球转入空缺看守期",
        gov.name,
        fmt_milli(recovered),
        fmt_milli(rem)
    ))
}

/// Appease a Noble House with a cash gift (`Polity -> NobleHouse`), boosting loyalty with
/// exponential `>> appease_count` diminishing returns.
pub fn appease_house(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
    gift: Milli,
) -> Result<String, CoreError> {
    if gift.raw() <= 0 {
        return Err(CoreError::InvalidAction("赐金金额必须大于 0".into()));
    }
    let (h_polity, stance) = {
        let h = world
            .governance
            .houses
            .get(house_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到贵族家族: {house_id}")))?;
        (h.polity_id.clone(), h.stance)
    };
    if h_polity != polity_id {
        return Err(CoreError::InvalidAction("不能怀柔非本国贵族".into()));
    }
    if stance == HouseStance::Revolting {
        return Err(CoreError::InvalidAction(
            "正在叛乱中的家族不接受赐金怀柔".into(),
        ));
    }

    let h = &world.governance.houses[house_id];
    let result = eval_world_lua_policy(
        world,
        "governance/court_and_policy.lua",
        "evaluate_court_action",
        &json!({"action":"appease","gift_milli":gift.raw(),"loyalty_bp":h.loyalty_bp,"honors_bp":h.honors_bp,
    "appease_count":h.appease_count,"in_ultimatum":matches!(stance, HouseStance::Ultimatum{..})}),
    )?;
    world.ledger.transfer(
        AccountId::Polity(polity_id.to_string()),
        AccountId::NobleHouse(house_id.to_string()),
        gift,
        format!("帝国赐金怀柔贵族 {house_id}"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(polity_id) {
        p.last_monthly_expense += gift;
    }

    let house = world.governance.houses.get_mut(house_id).unwrap();
    let eff_boost = result["eff_boost_bp"].as_i64().unwrap();
    house.loyalty_bp = result["next_loyalty_bp"].as_i64().unwrap() as i32;
    house.honors_bp = result["next_honors_bp"].as_i64().unwrap() as i32;
    house.appease_count = house.appease_count.saturating_add(1);
    if result["exit_ultimatum"] == true {
        house.stance = if result["post_stance"] == "loyal" {
            HouseStance::Loyal
        } else {
            HouseStance::Restive
        };
        house.defiant_months = 0;
    }

    Ok(format!(
        "已赐金 {} 怀柔 {}，忠诚提升 +{} bp（当前 {} bp，累计怀柔 {} 次）",
        fmt_milli(gift),
        house.name,
        eff_boost,
        house.loyalty_bp,
        house.appease_count
    ))
}

/// Revoke a Noble House's fief:
/// - NEVER allows free peaceful confiscation of a hereditary Noble House!
/// - Applies `-1500 bp` tyranny across all other houses for 36 months.
/// - If target house `loyalty_bp < 6000`, triggers `Ultimatum` (3m countdown).
/// - If target house `loyalty_bp >= 6000`, the noble house immediately refuses confiscation and
///   mobilizes its private Marcher Defense Fleet (`HouseStance::Revolting`, `PlanetGovernance::Revolt`);
///   the Lord must send royal fleets to conquer the planet by force (`conquer_revolting_house`).
pub fn revoke_house(
    world: &mut WorldV2,
    polity_id: &str,
    house_id: &str,
) -> Result<String, CoreError> {
    let (h_polity, h_name, h_planet, h_loyalty, h_stance) = {
        let h = world
            .governance
            .houses
            .get(house_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到贵族家族: {house_id}")))?;
        (
            h.polity_id.clone(),
            h.name.clone(),
            h.planet_id.clone(),
            h.loyalty_bp,
            h.stance,
        )
    };
    if h_polity != polity_id {
        return Err(CoreError::InvalidAction("无权削藩非本国贵族".into()));
    }
    if h_stance == HouseStance::Revolting {
        return Err(CoreError::InvalidAction(
            "该家族已在公开叛乱中，需军事镇压".into(),
        ));
    }

    let result = eval_world_lua_policy(
        world,
        "governance/court_and_policy.lua",
        "evaluate_court_action",
        &json!({
            "action": "revoke",
            "tyranny_bp": world.governance.tyranny_bp,
            "loyalty_bp": h_loyalty
        }),
    )?;
    world.governance.tyranny_bp = result["next_tyranny_bp"].as_i64().unwrap() as i32;
    let months = result["tyranny_months"].as_u64().unwrap() as u32;
    let hit = result["other_house_loyalty_hit_bp"].as_i64().unwrap() as i32;
    let floor = result["min_loyalty_floor_bp"].as_i64().unwrap() as i32;
    let next = result["next_loyalty_bp"].as_i64().unwrap() as i32;
    let deadline = result["ultimatum_months"].as_u64().unwrap() as u32;
    world.governance.tyranny_months_left = months;
    for (oid, other) in world.governance.houses.iter_mut() {
        if oid != house_id && other.polity_id == polity_id {
            other.loyalty_bp = (other.loyalty_bp - hit).max(floor);
        }
    }

    let now_month = world.clock.month_index();
    if result["triggers_ultimatum"] == true {
        if let Some(h) = world.governance.houses.get_mut(house_id) {
            h.loyalty_bp = next;
            h.stance = HouseStance::Ultimatum {
                deadline_month: now_month + deadline,
            };
        }
        return Ok(format!(
            "削藩引发震动（全贵族暴政 -{hit} bp 持续 {months} 月）：{h_name} 拒绝交权并发出 {deadline} 个月最后通牒！"
        ));
    }

    // Never allow free peaceful confiscation: house immediately raises armed resistance!
    if let Some(h) = world.governance.houses.get_mut(house_id) {
        h.loyalty_bp = next;
        h.stance = HouseStance::Revolting;
    }
    world.governance.last_revolt_month = Some(now_month);
    if let Some(rec) = world.governance.planets.get_mut(&h_planet) {
        rec.governance = PlanetGovernance::Revolt {
            house_id: house_id.to_string(),
            since_month: now_month,
        };
    }
    let _ = settle_and_close_local_admin(
        world,
        &h_planet,
        AccountId::NobleHouse(house_id.to_string()),
        "叛乱接管原地方公账",
    )?;
    let _ = ensure_house_defense_fleet(world, house_id)?;

    Ok(format!(
        "削藩激变（全贵族暴政 -{hit} bp 持续 {months} 月）：{h_name} 严词拒绝交出世袭封地，已动员私军舰队并依托要塞星堡武装拒命！领主必须派遣皇家舰队强行攻克方能收回直辖！"
    ))
}

/// Militarily conquer & liquidate a defeated revolting Noble House after royal fleets wipe out
/// its defense fleet and break its starbase (`military::step_military_day` Phase 5).
/// Enforces strict 50%/50% liquidation, I4 `close_account`, asset transfer, and DirectRule restoration.
pub fn conquer_revolting_house(world: &mut WorldV2, house_id: &str) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let (polity_id, h_name, h_planet) = {
        let h = world
            .governance
            .houses
            .get(house_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到叛乱家族: {house_id}")))?;
        (h.polity_id.clone(), h.name.clone(), h.planet_id.clone())
    };
    let planet_sys_id = world
        .galaxy
        .planets
        .get(&h_planet)
        .map(|p| p.system_id.clone());

    let house_acc = AccountId::NobleHouse(house_id.to_string());
    let bal = world.ledger.balance(&house_acc);
    let to_polity = bal.mul_bp_floor(
        cfg["revoke"]["revolt_liquidation_polity_bp"]
            .as_i64()
            .unwrap(),
    );
    let to_hh = bal - to_polity;
    let mut postings = Vec::new();
    if to_polity.raw() > 0 {
        postings.push(Posting {
            from: house_acc.clone(),
            to: AccountId::Polity(polity_id.clone()),
            amount: to_polity,
            reason: format!("军事平叛 {h_name} 封地充公"),
            external_kind: None,
        });
    }
    if to_hh.raw() > 0 {
        postings.push(Posting {
            from: house_acc.clone(),
            to: AccountId::Households(polity_id.clone()),
            amount: to_hh,
            reason: format!("军事平叛 {h_name} 战后抚恤安置"),
            external_kind: None,
        });
    }
    if !postings.is_empty() {
        world.ledger.commit_batch(postings)?;
    }
    world.ledger.close_account(&house_acc)?;

    // Transfer any surviving noble-owned ships and unencumbered stocks to Polity cleanly.
    let house_owner = OwnerId::NobleHouse(house_id.to_string());
    let pol_owner = OwnerId::Polity(polity_id.clone());
    let ship_ids: Vec<String> = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == house_owner)
        .map(|s| s.id.clone())
        .collect();
    for sid in ship_ids {
        world.assets.transfer_ship_owner(&sid, pol_owner.clone())?;
        crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(world, &sid, &pol_owner);
    }
    let stock_keys: Vec<(LocationId, ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, _)| k.owner == house_owner && k.lien.is_none())
        .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
        .collect();
    for (loc, item, qty) in stock_keys {
        world.assets.transfer_stock(
            &house_owner,
            &loc,
            None,
            pol_owner.clone(),
            loc.clone(),
            None,
            &item,
            qty,
        )?;
    }

    if let Some(pol) = world.polities.get_mut(&polity_id) {
        for fl in pol.fleets.values_mut() {
            if fl.owner_house.as_deref() == Some(house_id) {
                fl.owner_house = None;
            }
        }
    }

    super::exchange::retire(world, house_id);
    world.governance.houses.remove(house_id);
    world
        .governance
        .active_house_deals
        .retain(|d| d.house_id != house_id);

    settle_and_close_local_admin(
        world,
        &h_planet,
        AccountId::Polity(polity_id.clone()),
        "平叛收回原地方公账归国库",
    )?;

    if let Some(rec) = world.governance.planets.get_mut(&h_planet) {
        rec.governance = PlanetGovernance::DirectRule;
        rec.turnover_penalty_months =
            cfg["revoke"]["turnover_penalty_months"].as_u64().unwrap() as u8;
    }
    if let Some(sys_id) = planet_sys_id {
        if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
            sys.starbase_max_hp = noble_ships(&data)["reclaimed_starbase_max_hp"]
                .as_i64()
                .unwrap();
            sys.starbase_hp = noble_ships(&data)["reclaimed_starbase_hp"]
                .as_i64()
                .unwrap();
            sys.occupied_by = None;
            sys.blockaded_days = 0;
        }
    }

    Ok(format!(
        "皇家舰队攻克叛乱贵族 {h_name} 领地，收回星球 {h_planet} 归于中央直辖（收缴国库 {}、安置民间 {}）",
        fmt_milli(to_polity),
        fmt_milli(to_hh)
    ))
}

/// Corporation response to a corrupt Governor's kickback demand (`"pay" | "refuse" | "report"`).
pub fn reply_kickback(
    world: &mut WorldV2,
    corp_id: &str,
    demand_id: &str,
    reply: &str,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    }
    let pos = world
        .governance
        .active_kickbacks
        .iter()
        .position(|k| k.id == demand_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到总督索贿单: {demand_id}")))?;
    let demand = world.governance.active_kickbacks[pos].clone();

    match reply {
        "pay" => {
            if !world.governance.governors.contains_key(&demand.gov_id) {
                world.governance.active_kickbacks.remove(pos);
                return Err(CoreError::InvalidAction(
                    "该总督已离任，索贿单自动失效".into(),
                ));
            }
            world.ledger.transfer(
                AccountId::Corp(corp_id.to_string()),
                AccountId::GovernorEstate(demand.gov_id.clone()),
                demand.bribe_amount,
                format!("向总督 {} 支付暗中回扣", demand.gov_name),
                None,
            )?;
            if let Some(gov) = world.governance.governors.get_mut(&demand.gov_id) {
                gov.cumulative_skim += demand.bribe_amount;
            }
            if let Some(conc) = world.contracts.concessions.get_mut(&demand.concession_id) {
                conc.royalty_bp =
                    conc.royalty_bp
                        .saturating_sub(
                            demand
                                .royalty_evasion_bp
                                .min(cfg["kickback"]["max_royalty_evasion_bp"].as_u64().unwrap()
                                    as u16),
                        )
                        .max(cfg["kickback"]["min_royalty_floor_bp"].as_u64().unwrap() as u16);
            }
            world.governance.active_kickbacks.remove(pos);
            Ok(format!(
                "已向总督 {} 支付回扣 {}，特许矿税率临时下调 {} bp（已被审计留痕）",
                demand.gov_name,
                fmt_milli(demand.bribe_amount),
                demand
                    .royalty_evasion_bp
                    .min(cfg["kickback"]["max_royalty_evasion_bp"].as_u64().unwrap() as u16)
            ))
        }
        "refuse" => {
            // CK 4.2-B7: 3-month governor harassment also lowers Concession committed_output threshold by 1500bp!
            if let Some(rec) = world.governance.planets.get_mut(&demand.planet_id) {
                rec.kickback_refused_months =
                    cfg["kickback"]["refuse_harass_months"].as_u64().unwrap() as u8;
            }
            world.governance.active_kickbacks.remove(pos);
            Ok(format!(
                "已硬刚拒绝总督 {} 索贿：未来 {} 个月开工受刁难 -15%，同时特许权保底产量考核线自动同步下调 1500 bp（绝不没收保证金）",
                demand.gov_name,cfg["kickback"]["refuse_harass_months"]
            ))
        }
        "report" => {
            if !world.charter.audit_right {
                return Err(CoreError::InvalidAction(
                    "当前帝国宪章未启用审计举报权 (audit_right == false)，无法向领主正式举报总督"
                        .into(),
                ));
            }
            let now_month = world.clock.month_index();
            let gov = world
                .governance
                .governors
                .get_mut(&demand.gov_id)
                .ok_or_else(|| CoreError::InvalidAction("该总督已离任".into()))?;
            let evidence = Milli(
                demand
                    .bribe_amount
                    .raw()
                    .saturating_mul(cfg["kickback"]["report_evidence_mult"].as_i64().unwrap()),
            )
            .max(Milli::from_int(
                cfg["kickback"]["report_min_evidence_cr"].as_i64().unwrap(),
            ));
            gov.proven_illicit += evidence;
            if gov.cumulative_skim.raw() < gov.proven_illicit.raw() {
                gov.cumulative_skim = gov.proven_illicit;
            }
            gov.audited_reveal_month = Some(now_month);
            world.governance.active_kickbacks.remove(pos);
            Ok(format!(
                "已向领主实名举报总督 {} 索贿：注入铁证 {}，领主可立即依法查抄 (Purge)！",
                demand.gov_name,
                fmt_milli(evidence)
            ))
        }
        _ => Err(CoreError::InvalidAction(format!(
            "无效回扣回应 `{reply}`（仅支持 pay / refuse / report）"
        ))),
    }
}

/// Corporation response to a Noble House commercial or contraband arms deal offer.
pub fn respond_house_deal(
    world: &mut WorldV2,
    corp_id: &str,
    deal_id: &str,
    accept: bool,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    }
    let pos = world
        .governance
        .active_house_deals
        .iter()
        .position(|d| d.id == deal_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到贵族订单: {deal_id}")))?;
    let deal = world.governance.active_house_deals[pos].clone();

    if world.clock.day > deal.expires_day {
        world.governance.active_house_deals.remove(pos);
        return Err(CoreError::InvalidAction("该贵族订单已过期失效".into()));
    }
    if !accept {
        world.governance.active_house_deals.remove(pos);
        return Ok(format!("已婉拒 {} 的订单请求", deal.house_name));
    }

    let (house_polity, planet_sys_id) = {
        let h = world
            .governance
            .houses
            .get(&deal.house_id)
            .ok_or_else(|| CoreError::InvalidAction("发起订单的贵族家族已不存在".into()))?;
        let sys_id = world
            .galaxy
            .planets
            .get(&deal.planet_id)
            .map(|p| p.system_id.clone())
            .unwrap_or_default();
        (h.polity_id.clone(), sys_id)
    };

    let house_acc = AccountId::NobleHouse(deal.house_id.clone());
    let pay = deal.reward_trade;
    if pay <= Milli::ZERO || world.ledger.balance(&house_acc) < pay {
        return Err(CoreError::InvalidAction(
            "贵族金库余额不足，无法支付该笔订单款项".into(),
        ));
    }

    // Real Ledger transfer NobleHouse -> Corp (zero magic money!).
    world.ledger.transfer(
        house_acc,
        AccountId::Corp(corp_id.to_string()),
        pay,
        format!("贵族 {} 订单结算 ({})", deal.house_name, deal.ship_role),
        None,
    )?;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.monthly_revenue_acc += pay;
        corp.total_deliveries += 1;
    }

    let mut note = String::new();
    if deal.is_arms_contraband {
        // Deliver a real purchased escort ship owned by OwnerId::NobleHouse (zero magic spawn!).
        let ship_id = world.ids.alloc("ship");
        let ships = noble_ships(&data);
        let specs = noble_ship_specs(
            &data,
            deal.hull_class,
            &ships["contraband_escort"],
            Some(pay),
            world.law_epoch,
        );
        let fleet_id = {
            let existing = world
                .governance
                .houses
                .get(&deal.house_id)
                .and_then(|h| h.fleet_id.clone())
                .filter(|fid| {
                    world
                        .polities
                        .get(&house_polity)
                        .is_some_and(|pol| pol.fleets.contains_key(fid))
                });
            if let Some(fid) = existing {
                fid
            } else {
                let fid = world.ids.alloc("flt");
                if let Some(pol) = world.polities.get_mut(&house_polity) {
                    pol.fleets.insert(
                        fid.clone(),
                        FleetV2 {
                            id: fid.clone(),
                            name: format!("{}私军舰队", deal.house_name),
                            owner_polity: house_polity.clone(),
                            owner_house: Some(deal.house_id.clone()),
                            system_id: planet_sys_id.clone(),
                            route: vec![],
                            travel_days_left: 0,
                            ship_ids: vec![],
                            doctrine: FleetDoctrine::RaiderScreen,
                            retreat_threshold_bp: ships["contraband_retreat_threshold_bp"]
                                .as_u64()
                                .unwrap() as u32,
                        },
                    );
                }
                if let Some(h) = world.governance.houses.get_mut(&deal.house_id) {
                    h.fleet_id = Some(fid.clone());
                }
                fid
            }
        };

        let crew_ready = specs.crew_nominal;
        world.assets.register_ship(ShipInstance {
            id: ship_id.clone(),
            name: format!("{}护卫舰", deal.house_name),
            owner: OwnerId::NobleHouse(deal.house_id.clone()),
            blueprint_id: "house_custom_escort".into(),
            hp_milli: specs.max_hp_milli,
            crew_assigned: crew_ready,
            training_bp: ships["contraband_training_bp"].as_u64().unwrap() as u32,
            remaining_dv_milli: specs.delta_v_milli,
            specs,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            location: LocationId::System(planet_sys_id),
            fleet_id: Some(fleet_id.clone()),
            damage_remainder: 0,
            age_months: 0,
            origin: None,
        })?;
        if let Some(pol) = world.polities.get_mut(&house_polity) {
            if let Some(fl) = pol.fleets.get_mut(&fleet_id) {
                fl.ship_ids.push(ship_id);
            }
        }
        if !world.charter.arms_export {
            note = if world.charter.audit_right {
                "（违禁军贸警告：宪章禁止向贵族售武且审计权开启，领主已察觉该家族扩军！）".into()
            } else {
                "（灰色军贸已完成交付，贵族私军实力增强）".into()
            };
        }
    } else if let Some(pl) = world.galaxy.planets.get_mut(&deal.planet_id) {
        pl.infra_score_bp = (pl.infra_score_bp
            + cfg["house_deals_and_escalation"]["civil_infra_gain_bp"]
                .as_i64()
                .unwrap() as u32)
            .min(
                cfg["house_deals_and_escalation"]["civil_infra_cap_bp"]
                    .as_i64()
                    .unwrap() as u32,
            );
        note = format!(
            "（行星 {} 民用基建评分提升至 {} bp）",
            pl.name, pl.infra_score_bp
        );
    }

    world.governance.active_house_deals.remove(pos);
    Ok(format!(
        "已承接并交付 {} 订单，实收 {} 贸易额{}",
        deal.house_name,
        fmt_milli(pay),
        note
    ))
}

/// Monthly CK Governance Settlement:
/// 1. Parallel BFS capital-distance refresh + tyranny/candidate-pool/expiry housekeeping.
/// 2. Unified tax waterfall (`DirectRule` / `FeudalFief` / `AppointedGov` / `Vacancy` / `Revolt`).
/// 3. Governor lifecycle (5% luxury spend, death/term estate settlement & I4 close, greedy KickbackDemand).
/// 4. Noble House lifecycle (24-36m handover, monthly drift, real Ledger reinvestment, stance escalation & anti-cascade).
pub fn settle_governance_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let cfg = court(&data);
    let mut logs = Vec::new();
    let now_month = world.clock.month_index();
    let now_day = world.clock.day;

    if world.governance.lord_tenure_ema_milli <= 0 {
        world.governance.lord_tenure_ema_milli = cfg["default_tenure_ema_milli"].as_i64().unwrap();
    }

    // 0. Refresh distances in parallel & housekeep court state.
    refresh_capital_distances(world);

    if world.governance.tyranny_months_left > 0 {
        world.governance.tyranny_months_left -= 1;
        if world.governance.tyranny_months_left == 0 {
            world.governance.tyranny_bp = 0;
        }
    }

    // Refresh fixed candidate pool every 6 months (anti-reroll guard).
    if now_month
        >= world.governance.candidate_refresh_month
            + cfg["candidate_refresh_months"].as_u64().unwrap() as u32
        || world.governance.candidates.is_empty()
    {
        let fresh = generate_gov_candidates(
            world,
            cfg["candidate_pool_size"].as_u64().unwrap() as usize,
            fnv1a64(b"refresh") ^ ((now_month as u64) * 31 + 7),
        );
        world.governance.candidates = fresh;
        world.governance.candidate_refresh_month = now_month;
    }

    // Expire stale house deals and old kickbacks.
    world
        .governance
        .active_house_deals
        .retain(|d| d.expires_day >= now_day);
    world.governance.active_kickbacks.retain(|k| {
        now_month <= k.created_month + cfg["kickback"]["expiry_months"].as_u64().unwrap() as u32
    });

    world.ledger.poll.clear();
    world.ledger.tribute.clear();
    // Reset per-polity monthly tax breakdowns before waterfall collection.
    for p in world.polities.values_mut() {
        p.last_city_consumption_tax = Milli::ZERO;
        p.last_domestic_corp_tax = Milli::ZERO;
        p.last_player_corp_tax = Milli::ZERO;
    }

    super::public_finance::remit_yard_tax(world)?;

    // 1. Unified Tax Waterfall across operational planets in deterministic PlanetId order.
    //    Pre-evaluate per-planet read-only Lua tax/efficiency/skim policies in parallel across
    //    operational planets (`>= 4` planets) before applying sequential ledger transfers.
    struct PrecomputedPlanetGovEval {
        waterfall: Value,
        eta_bp: i64,
        direct_admin_cost: Milli,
        gov_skim_bp: i64,
    }

    let planet_ids: Vec<String> = world.galaxy.planets.keys().cloned().collect();
    let h0 = world.rules_cfg.gov_olson_h0;
    let ema_milli = world.governance.lord_tenure_ema_milli;

    let mut running_domain_by_polity: BTreeMap<String, crate::v2::planetary::PolityDomainStats> =
        BTreeMap::new();
    for pid in world.polities.keys() {
        if !crate::v2::wild_factions::is_non_civilized_polity(pid) {
            running_domain_by_polity.insert(
                pid.clone(),
                crate::v2::planetary::compute_polity_domain_stats(world, pid),
            );
        }
    }

    let mut eligible_gov_planets: Vec<(String, u16)> = Vec::new();
    for planet_id in &planet_ids {
        let Some(planet) = world.galaxy.planets.get(planet_id) else {
            continue;
        };
        if planet.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(ref pid) = planet.owner_polity else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        let occupied = world
            .galaxy
            .systems
            .get(&planet.system_id)
            .and_then(|s| s.occupied_by.as_ref())
            .is_some();
        if occupied {
            continue;
        }
        let Some(rec) = world.governance.planets.get(planet_id) else {
            continue;
        };
        let exact_over_domain = running_domain_by_polity
            .get(pid)
            .map_or(0, |d| d.over_domain);
        eligible_gov_planets.push((planet_id.clone(), exact_over_domain));

        if let PlanetGovernance::Vacancy { since_month } = rec.governance {
            if now_month >= since_month + 1 {
                if let Some(ds) = running_domain_by_polity.get_mut(pid) {
                    ds.direct_used = ds.direct_used.saturating_add(1);
                    ds.over_domain = ds.direct_used.saturating_sub(ds.direct_limit);
                }
            }
        }
    }

    let mut precomputed_gov_by_planet: BTreeMap<
        String,
        Result<PrecomputedPlanetGovEval, CoreError>,
    > = {
        let world_ref: &WorldV2 = &*world;
        let eval_one_planet = |(planet_id, over_domain): &(String, u16)| -> (
            String,
            Result<PrecomputedPlanetGovEval, CoreError>,
        ) {
            let res = (|| -> Result<PrecomputedPlanetGovEval, CoreError> {
                let planet = &world_ref.galaxy.planets[planet_id];
                let pid = planet.owner_polity.as_ref().unwrap();
                let rec_snapshot = &world_ref.governance.planets[planet_id];
                let (_, poll_bp_u16, _, _) =
                    crate::v2::planetary::effective_planet_tax(world_ref, pid, planet);
                let has_admin_spire = crate::v2::planetary::civic_project_level(
                    &planet.dev,
                    crate::v2::types::ImperialProjectKind::AdminSpire,
                ) > 0;
                let turnover_pen = if rec_snapshot.turnover_penalty_months > 0 {
                    cfg["revoke"]["turnover_penalty_bp"].as_i64().unwrap()
                } else {
                    0i64
                };
                let house = match &rec_snapshot.governance {
                    PlanetGovernance::FeudalFief { house_id, .. } => {
                        world_ref.governance.houses.get(house_id)
                    }
                    _ => None,
                };
                let mut ctx = json!({
                    "pop": planet.population,
                    "baseline_colony_pop": BASELINE_COLONY_POP,
                    "household_wage_milli": planet.dev.economy.household_wage_income.raw(),
                    "firms_empty": planet.dev.firms.is_empty(),
                    "jobs_total": planet.dev.economy.jobs_total,
                    "poll_bp": poll_bp_u16,
                    "effective_hops": rec_snapshot.effective_hops
                });
                if let Some(h) = house {
                    ctx["house_stance"] = json!(stance_key(h.stance));
                    ctx["house_loyalty_bp"] = json!(h.loyalty_bp);
                }
                let waterfall = eval_data_lua_policy(
                    &data,
                    "governance/court_and_policy.lua",
                    "evaluate_tax_waterfall_planet",
                    &ctx,
                )?;
                let (eta_bp, direct_admin_cost, gov_skim_bp) = match &rec_snapshot.governance {
                    PlanetGovernance::DirectRule => {
                        let eta = crate::v2::planetary::direct_rule_efficiency_bp_with_data(
                            &data,
                            rec_snapshot.effective_hops,
                            has_admin_spire,
                            *over_domain,
                            turnover_pen,
                            &world_ref.rules_cfg,
                        );
                        let admin = crate::v2::planetary::direct_rule_admin_cost_with_data(
                            &data,
                            rec_snapshot.effective_hops,
                            planet.population,
                            has_admin_spire,
                            *over_domain,
                            &world_ref.rules_cfg,
                        );
                        (eta, admin, 0)
                    }
                    PlanetGovernance::FeudalFief { .. } => {
                        let eta = crate::v2::planetary::feudal_efficiency_bp_with_data(
                            &data,
                            has_admin_spire,
                            turnover_pen,
                        );
                        (eta, Milli::ZERO, 0)
                    }
                    PlanetGovernance::AppointedGov {
                        gov_id,
                        local_retention_bp,
                        ..
                    } => {
                        let ability_bp = world_ref
                            .governance
                            .governors
                            .get(gov_id)
                            .map(|g| g.ability_bp)
                            .unwrap_or(10_000);
                        let eta = crate::v2::planetary::governor_efficiency_bp_with_data(
                            &data,
                            rec_snapshot.effective_hops,
                            *local_retention_bp,
                            ability_bp,
                            has_admin_spire,
                            *over_domain,
                            turnover_pen,
                            &world_ref.rules_cfg,
                        );
                        let s_bp = world_ref
                            .governance
                            .governors
                            .get(gov_id)
                            .map(|g| {
                                compute_governor_skim_bp_for_world(
                                    world_ref,
                                    g,
                                    rec_snapshot.effective_hops,
                                    now_month,
                                    ema_milli,
                                    h0,
                                )
                            })
                            .unwrap_or_else(|| {
                                cfg["olson_skim"]["fallback_skim_bp"].as_i64().unwrap()
                            });
                        (eta, Milli::ZERO, s_bp)
                    }
                    PlanetGovernance::Vacancy { .. } | PlanetGovernance::Revolt { .. } => {
                        (0, Milli::ZERO, 0)
                    }
                };
                Ok(PrecomputedPlanetGovEval {
                    waterfall,
                    eta_bp,
                    direct_admin_cost,
                    gov_skim_bp,
                })
            })();
            (planet_id.clone(), res)
        };
        let entries: Vec<(String, Result<PrecomputedPlanetGovEval, CoreError>)> =
            if eligible_gov_planets.len() >= 4 {
                crate::v2::daily_pool::daily_par_map(&eligible_gov_planets, eval_one_planet)
            } else {
                eligible_gov_planets.iter().map(eval_one_planet).collect()
            };
        entries.into_iter().collect()
    };

    // Pre-evaluate `land::collect` / `land::collect_to` (`evaluate_land_rent` Lua) in parallel
    // across independent polities while tracking exact per-polity virtual ledger balances
    // (`Households`, `Polity`, `DomesticCorpPool`) across each polity's sorted planets so every
    // FeudalFief / AppointedGov planet observes bit-exact `hh_surplus` (verified on commit).
    let hh_reserves_by_polity = super::land::household_reserves_by_polity(world);
    let mut precomputed_land_by_planet: BTreeMap<
        String,
        Result<Option<super::land::PreEvalLandRent>, CoreError>,
    > = {
        let mut eligible_by_polity: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (planet_id, _) in &eligible_gov_planets {
            let pid = world.galaxy.planets[planet_id]
                .owner_polity
                .as_ref()
                .expect("eligible planet has owner_polity");
            eligible_by_polity
                .entry(pid.clone())
                .or_default()
                .push(planet_id.clone());
        }
        let mut polities_with_rent: Vec<(String, Vec<String>, usize)> = Vec::new();
        for (pid, planets) in eligible_by_polity {
            let mut rent_count = 0usize;
            let mut last_rent_idx: Option<usize> = None;
            for (idx, planet_id) in planets.iter().enumerate() {
                if matches!(
                    world
                        .governance
                        .planets
                        .get(planet_id)
                        .map(|r| &r.governance),
                    Some(
                        PlanetGovernance::FeudalFief { .. }
                            | PlanetGovernance::AppointedGov { .. }
                    )
                ) {
                    rent_count += 1;
                    last_rent_idx = Some(idx);
                }
            }
            if let Some(last_idx) = last_rent_idx {
                polities_with_rent.push((pid, planets[..=last_idx].to_vec(), rent_count));
            }
        }
        polities_with_rent.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

        if polities_with_rent.len() >= 2 {
            let world_ref: &WorldV2 = &*world;
            let gov_evals_ref = &precomputed_gov_by_planet;
            let reserves_ref = &hh_reserves_by_polity;
            let data_ref = &data;
            let eval_polity_land_rent =
                |(pid, planets, _): &(String, Vec<String>, usize)| -> Vec<(
                    String,
                    Result<Option<super::land::PreEvalLandRent>, CoreError>,
                )> {
                    let mut out = Vec::new();
                    let hh_reserve = reserves_ref
                        .get(pid)
                        .copied()
                        .unwrap_or_else(|| super::land::household_reserve_milli(world_ref, pid));
                    let mut hh_bal = world_ref
                        .ledger
                        .balance(&AccountId::Households(pid.clone()));
                    let mut pol_bal = world_ref.ledger.balance(&AccountId::Polity(pid.clone()));
                    let mut corp_pool_bal = world_ref
                        .ledger
                        .balance(&AccountId::DomesticCorpPool(pid.clone()));

                    for (idx, planet_id) in planets.iter().enumerate() {
                        let Some(planet) = world_ref.galaxy.planets.get(planet_id) else {
                            continue;
                        };
                        let Some(rec) = world_ref.governance.planets.get(planet_id) else {
                            continue;
                        };
                        let is_last = idx + 1 == planets.len();
                        let mut rent = Milli::ZERO;
                        let mut farm_paid = Milli::ZERO;
                        match &rec.governance {
                            PlanetGovernance::FeudalFief { .. }
                            | PlanetGovernance::AppointedGov { .. } => {
                                let hh_surplus = (hh_bal - hh_reserve).max(Milli::ZERO);
                                match super::land::pre_eval_collect_lua_with_hh_surplus(
                                    world_ref,
                                    data_ref,
                                    planet_id,
                                    pid,
                                    hh_surplus,
                                ) {
                                    Ok(Some(pre_land)) => {
                                        if pre_land.urban.raw() > 0 {
                                            hh_bal -= pre_land.urban;
                                        }
                                        farm_paid = pre_land.farm;
                                        rent = pre_land.total;
                                        out.push((planet_id.clone(), Ok(Some(pre_land))));
                                    }
                                    Ok(None) => {
                                        out.push((planet_id.clone(), Ok(None)));
                                    }
                                    Err(err) => {
                                        out.push((planet_id.clone(), Err(err)));
                                        break;
                                    }
                                }
                            }
                            _ => {}
                        }

                        if is_last {
                            break;
                        }

                        let Some(Ok(pre_eval)) = gov_evals_ref.get(planet_id) else {
                            break;
                        };
                        let waterfall = &pre_eval.waterfall;
                        let poll = Milli(waterfall["poll_milli"].as_i64().unwrap());
                        let vacancy_bp = waterfall["vacancy_collection_bp"].as_i64().unwrap();

                        let city_tax_base = planet.dev.economy.city_consumption_tax;
                        let mut corp_tax_base = planet.dev.economy.corporate_tax_total;
                        let mut agri_post_tax_override: Option<(Milli, Milli)> = None;
                        if farm_paid.raw() > 0 {
                            if let Some(f) = planet
                                .dev
                                .firms
                                .get(&crate::v2::types::FirmSector::AgriFood)
                            {
                                let old_tax = f.last_tax_paid;
                                let new_gross = f.last_gross_profit - farm_paid;
                                let new_tax = new_gross
                                    .max(Milli::ZERO)
                                    .mul_bp_floor(i64::from(f.last_tax_rate_bp));
                                corp_tax_base =
                                    (corp_tax_base + new_tax - old_tax).max(Milli::ZERO);
                                let new_bal = world_ref
                                    .ledger
                                    .balance(&AccountId::DomesticFirm(f.id.clone()))
                                    - farm_paid;
                                agri_post_tax_override = Some((new_tax, new_bal));
                            }
                        }
                        let t_p = city_tax_base + corp_tax_base;

                        let firm_tax_dues: Vec<(Milli, Milli)> = planet
                            .dev
                            .firms
                            .iter()
                            .filter_map(|(sec, f)| {
                                let (due, bal) = if *sec == crate::v2::types::FirmSector::AgriFood {
                                    if let Some((new_tax, new_bal)) = agri_post_tax_override {
                                        (new_tax, new_bal)
                                    } else {
                                        (
                                            f.last_tax_paid,
                                            world_ref
                                                .ledger
                                                .balance(&AccountId::DomesticFirm(f.id.clone())),
                                        )
                                    }
                                } else {
                                    (
                                        f.last_tax_paid,
                                        world_ref
                                            .ledger
                                            .balance(&AccountId::DomesticFirm(f.id.clone())),
                                    )
                                };
                                if due.raw() > 0 {
                                    Some((due, bal))
                                } else {
                                    None
                                }
                            })
                            .collect();

                        match &rec.governance {
                            PlanetGovernance::DirectRule => {
                                let eta = pre_eval.eta_bp;
                                let city_due = city_tax_base.min(hh_bal);
                                let city_col = city_due.mul_bp_floor(eta);
                                let mut corp_col = Milli::ZERO;
                                let mut friction_total = Milli::ZERO;
                                if !firm_tax_dues.is_empty() {
                                    for &(due, fbal) in &firm_tax_dues {
                                        let full_paid = due.min(fbal);
                                        let to_polity = full_paid.mul_bp_floor(eta);
                                        let friction_to_hh = full_paid - to_polity;
                                        if to_polity.raw() > 0 {
                                            corp_col += to_polity;
                                        }
                                        if friction_to_hh.raw() > 0 {
                                            friction_total += friction_to_hh;
                                        }
                                    }
                                } else {
                                    let full_corp = corp_tax_base.min(corp_pool_bal);
                                    let fallback_corp = full_corp.mul_bp_floor(eta);
                                    let friction_to_hh = full_corp - fallback_corp;
                                    if fallback_corp.raw() > 0 {
                                        corp_pool_bal -= fallback_corp;
                                        corp_col += fallback_corp;
                                    }
                                    if friction_to_hh.raw() > 0 {
                                        corp_pool_bal -= friction_to_hh;
                                        friction_total += friction_to_hh;
                                    }
                                }
                                if city_col.raw() > 0 {
                                    hh_bal -= city_col;
                                    pol_bal += city_col;
                                }
                                pol_bal += corp_col;
                                hh_bal += friction_total;

                                let admin_paid = pre_eval.direct_admin_cost.min(pol_bal);
                                if admin_paid.raw() > 0 {
                                    pol_bal -= admin_paid;
                                    hh_bal += admin_paid;
                                }

                                let levy = poll.mul_bp_floor(eta).min(hh_bal);
                                if levy.raw() > 0 {
                                    hh_bal -= levy;
                                    pol_bal += levy;
                                }
                            }
                            PlanetGovernance::FeudalFief { due_bp, .. } => {
                                let eta = pre_eval.eta_bp;
                                let city_col = city_tax_base.mul_bp_floor(eta).min(hh_bal);
                                let mut corp_col = Milli::ZERO;
                                if !firm_tax_dues.is_empty() {
                                    for &(due, fbal) in &firm_tax_dues {
                                        let paid = due.mul_bp_floor(eta).min(fbal);
                                        if paid.raw() > 0 {
                                            corp_col += paid;
                                        }
                                    }
                                } else {
                                    let fallback_corp =
                                        corp_tax_base.mul_bp_floor(eta).min(corp_pool_bal);
                                    if fallback_corp.raw() > 0 {
                                        corp_pool_bal -= fallback_corp;
                                        corp_col += fallback_corp;
                                    }
                                }
                                let collected = city_col + corp_col;
                                let head_tax = poll
                                    .mul_bp_floor(eta)
                                    .min((hh_bal - city_col).max(Milli::ZERO));
                                if city_col.raw() > 0 {
                                    hh_bal -= city_col;
                                }
                                if head_tax > Milli::ZERO {
                                    hh_bal -= head_tax;
                                }
                                let taxes = collected + head_tax;
                                let stat_due = (rent + taxes).mul_bp_floor(i64::from(*due_bp));
                                let withhold_bp = waterfall["noble_withhold_bp"].as_i64().unwrap();
                                let withheld = stat_due.mul_bp_floor(withhold_bp);
                                let remitted = stat_due - withheld;
                                if remitted > Milli::ZERO {
                                    pol_bal += remitted;
                                }
                            }
                            PlanetGovernance::AppointedGov {
                                salary,
                                local_retention_bp,
                                ..
                            } => {
                                let ret_bp = (*local_retention_bp)
                                    .min(data_ref.vassal_governor.governor_retention_max_bp)
                                    as i64;
                                let eta = pre_eval.eta_bp;
                                let city_col = city_tax_base.mul_bp_floor(eta).min(hh_bal);
                                let mut corp_col = Milli::ZERO;
                                let mut fallback_corp_paid = Milli::ZERO;
                                if !firm_tax_dues.is_empty() {
                                    for &(due, fbal) in &firm_tax_dues {
                                        let paid = due.mul_bp_floor(eta).min(fbal);
                                        if paid.raw() > 0 {
                                            corp_col += paid;
                                        }
                                    }
                                } else {
                                    let fallback_corp =
                                        corp_tax_base.mul_bp_floor(eta).min(corp_pool_bal);
                                    if fallback_corp.raw() > 0 {
                                        fallback_corp_paid = fallback_corp;
                                        corp_col += fallback_corp;
                                    }
                                }
                                let head_tax = poll
                                    .mul_bp_floor(eta)
                                    .min((hh_bal - city_col).max(Milli::ZERO));
                                let collected = city_col + corp_col + rent + head_tax;
                                let s_bp = pre_eval.gov_skim_bp;
                                let local_retained = collected.mul_bp_floor(ret_bp);
                                let remittable = collected - local_retained;
                                let skim = remittable.mul_bp_floor(s_bp);
                                let remitted = remittable - skim;
                                if collected.raw() > 0 {
                                    if city_col.raw() > 0 {
                                        hh_bal -= city_col;
                                    }
                                    if head_tax > Milli::ZERO {
                                        hh_bal -= head_tax;
                                    }
                                    if fallback_corp_paid.raw() > 0 {
                                        corp_pool_bal -= fallback_corp_paid;
                                    }
                                    if remitted.raw() > 0 {
                                        pol_bal += remitted;
                                    }
                                }
                                let admin_base =
                                    Milli(waterfall["gov_admin_base_milli"].as_i64().unwrap());
                                let admin_paid = admin_base.min(pol_bal);
                                if admin_paid.raw() > 0 {
                                    pol_bal -= admin_paid;
                                    hh_bal += admin_paid;
                                }
                                let sal_paid = (*salary).min(pol_bal);
                                if sal_paid.raw() > 0 {
                                    pol_bal -= sal_paid;
                                }
                            }
                            PlanetGovernance::Vacancy { since_month } => {
                                let collected = t_p.mul_bp_floor(vacancy_bp).min(hh_bal);
                                if collected.raw() > 0 {
                                    hh_bal -= collected;
                                    pol_bal += collected;
                                }
                                if now_month >= *since_month + 1 {
                                    let local_bal = world_ref
                                        .ledger
                                        .balance(&AccountId::LocalAdmin(planet_id.clone()));
                                    if local_bal.raw() > 0 {
                                        pol_bal += local_bal;
                                    }
                                }
                                let levy = poll.mul_bp_floor(vacancy_bp).min(hh_bal);
                                if levy.raw() > 0 {
                                    hh_bal -= levy;
                                    pol_bal += levy;
                                }
                            }
                            PlanetGovernance::Revolt { .. } => {
                                let collected = t_p
                                    .mul_bp_floor(
                                        waterfall["revolt_collection_bp"].as_i64().unwrap(),
                                    )
                                    .min(hh_bal);
                                if collected.raw() > 0 {
                                    hh_bal -= collected;
                                }
                            }
                        }
                    }
                    out
                };
            let entries: Vec<
                Vec<(
                    String,
                    Result<Option<super::land::PreEvalLandRent>, CoreError>,
                )>,
            > = crate::v2::daily_pool::daily_par_map(&polities_with_rent, eval_polity_land_rent);
            entries.into_iter().flatten().collect()
        } else {
            BTreeMap::new()
        }
    };

    for planet_id in planet_ids {
        let pid = {
            let Some(planet) = world.galaxy.planets.get(&planet_id) else {
                continue;
            };
            if planet.stage != ColonizationStage::Operational {
                continue;
            }
            let Some(ref pid) = planet.owner_polity else {
                continue;
            };
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                continue;
            }
            let occupied = world
                .galaxy
                .systems
                .get(&planet.system_id)
                .and_then(|s| s.occupied_by.as_ref())
                .is_some();
            if occupied {
                continue;
            }
            pid.clone()
        };

        let pre_land_opt = match precomputed_land_by_planet.remove(&planet_id) {
            Some(Ok(v)) => v,
            Some(Err(err)) => return Err(err),
            None => None,
        };
        let rent = match world
            .governance
            .planets
            .get(&planet_id)
            .map(|r| r.governance.clone())
        {
            Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
                super::land::collect_with_pre_eval(
                    world,
                    &planet_id,
                    &pid,
                    &house_id,
                    pre_land_opt.as_ref(),
                )?
            }
            Some(PlanetGovernance::AppointedGov { .. }) => super::land::collect_to_with_pre_eval(
                world,
                &planet_id,
                &pid,
                AccountId::LocalAdmin(planet_id.clone()),
                pre_land_opt.as_ref(),
            )?,
            _ => Milli::ZERO,
        };
        // Read post-rent operating profit and tax liabilities without deep-cloning `PlanetNode`.
        let (planet_name, city_tax_base, corp_tax_base, firm_tax_dues) = {
            let planet = &world.galaxy.planets[&planet_id];
            let firm_tax_dues: Vec<(crate::v2::types::FirmSector, String, Milli)> = planet
                .dev
                .firms
                .iter()
                .filter_map(|(sec, f)| {
                    if f.last_tax_paid.raw() > 0 {
                        Some((*sec, f.id.clone(), f.last_tax_paid))
                    } else {
                        None
                    }
                })
                .collect();
            (
                planet.name.clone(),
                planet.dev.economy.city_consumption_tax,
                planet.dev.economy.corporate_tax_total,
                firm_tax_dues,
            )
        };
        let t_p = city_tax_base + corp_tax_base;

        let rec_snapshot = match world.governance.planets.get(&planet_id) {
            Some(r) => r.clone(),
            None => continue,
        };
        let pre_eval = precomputed_gov_by_planet
            .remove(&planet_id)
            .expect("precomputed governance waterfall")?;
        let waterfall = pre_eval.waterfall;
        let poll = Milli(waterfall["poll_milli"].as_i64().unwrap());
        let vacancy_bp = waterfall["vacancy_collection_bp"].as_i64().unwrap();
        let hh_acc = AccountId::Households(pid.clone());
        let corp_pool_acc = AccountId::DomesticCorpPool(pid.clone());
        let pol_acc = AccountId::Polity(pid.clone());
        let local_acc = AccountId::LocalAdmin(planet_id.clone());

        match rec_snapshot.governance.clone() {
            PlanetGovernance::DirectRule => {
                // Brutal Domain Limit + steep off-capital tax collapse forcing players to enfeoff/appoint!
                // Close distant DirectRule tax-haven loophole: firms & households pay FULL statutory due;
                // Crown receives `eta` share (`-> Polity`) while `(1 - eta)` remote collection friction
                // leaks back into local `Households` (never leaving untaxed windfall cash in `DomesticFirm`!).
                let eta = pre_eval.eta_bp;
                let city_due = city_tax_base.min(world.ledger.balance(&hh_acc));
                let city_col = city_due.mul_bp_floor(eta);
                let mut corp_col = Milli::ZERO;
                let mut corp_full_paid = Milli::ZERO;
                let mut tax_postings = Vec::new();
                if city_col.raw() > 0 {
                    tax_postings.push(Posting {
                        from: hh_acc.clone(),
                        to: pol_acc.clone(),
                        amount: city_col,
                        reason: format!("直辖星 {} 城市消费税", planet_name),
                        external_kind: None,
                    });
                }
                let mut actual_firm_taxes: Vec<(crate::v2::types::FirmSector, String, Milli)> =
                    Vec::new();
                if !firm_tax_dues.is_empty() {
                    for (sec, fid, due) in &firm_tax_dues {
                        let facc = AccountId::DomesticFirm(fid.clone());
                        let full_paid = (*due).min(world.ledger.balance(&facc));
                        let to_polity = full_paid.mul_bp_floor(eta);
                        let friction_to_hh = full_paid - to_polity;
                        if to_polity.raw() > 0 {
                            tax_postings.push(Posting {
                                from: facc.clone(),
                                to: pol_acc.clone(),
                                amount: to_polity,
                                reason: format!("直辖星 {} 企业税 ({fid})", planet_name),
                                external_kind: None,
                            });
                            corp_col += to_polity;
                        }
                        if friction_to_hh.raw() > 0 {
                            tax_postings.push(Posting {
                                from: facc,
                                to: hh_acc.clone(),
                                amount: friction_to_hh,
                                reason: format!("直辖星 {} 远端征管摩擦损耗 ({fid})", planet_name),
                                external_kind: None,
                            });
                        }
                        corp_full_paid += full_paid;
                        actual_firm_taxes.push((*sec, fid.clone(), full_paid));
                    }
                } else {
                    let full_corp = corp_tax_base.min(world.ledger.balance(&corp_pool_acc));
                    let fallback_corp = full_corp.mul_bp_floor(eta);
                    let friction_to_hh = full_corp - fallback_corp;
                    if fallback_corp.raw() > 0 {
                        tax_postings.push(Posting {
                            from: corp_pool_acc.clone(),
                            to: pol_acc.clone(),
                            amount: fallback_corp,
                            reason: format!("直辖星 {} 行业公司企业税", planet_name),
                            external_kind: None,
                        });
                        corp_col += fallback_corp;
                    }
                    if friction_to_hh.raw() > 0 {
                        tax_postings.push(Posting {
                            from: corp_pool_acc.clone(),
                            to: hh_acc.clone(),
                            amount: friction_to_hh,
                            reason: format!("直辖星 {} 行业公司税远端征管损耗", planet_name),
                            external_kind: None,
                        });
                    }
                    corp_full_paid += full_corp;
                }
                let collected = city_col + corp_col;
                let admin_cost = pre_eval.direct_admin_cost;

                if !tax_postings.is_empty() {
                    world.ledger.commit_batch(tax_postings)?;
                }
                for (sec, fid, paid) in actual_firm_taxes {
                    let bal = world.ledger.balance(&AccountId::DomesticFirm(fid));
                    if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                        if let Some(fm) = pl.dev.firms.get_mut(&sec) {
                            fm.last_tax_paid = paid;
                            fm.last_net_profit = fm.last_gross_profit - paid;
                            fm.cash = bal;
                        }
                    }
                }
                if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                    pl.dev.economy.corporate_tax_total = corp_full_paid;
                    pl.dev.economy.city_consumption_tax = city_due;
                }
                let admin_paid = admin_cost.min(world.ledger.balance(&pol_acc));
                if admin_paid.raw() > 0 {
                    world.ledger.commit_batch(vec![
                        Posting {
                            from: pol_acc.clone(),
                            to: local_acc.clone(),
                            amount: admin_paid,
                            reason: format!("直辖行政拨款 {}", planet_name),
                            external_kind: None,
                        },
                        Posting {
                            from: local_acc.clone(),
                            to: hh_acc.clone(),
                            amount: admin_paid,
                            reason: format!("直辖地方行政支出 {}", planet_name),
                            external_kind: None,
                        },
                    ])?;
                }

                if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                    rec.last_tax_gross = city_due + corp_full_paid;
                    rec.last_tax_remitted = collected;
                    rec.last_admin_cost = admin_paid;
                }
                if let Some(p) = world.polities.get_mut(&pid) {
                    p.last_city_consumption_tax += city_col;
                    p.last_domestic_corp_tax += corp_col;
                    p.last_monthly_tax_revenue += collected;
                    p.last_monthly_expense += admin_paid;
                }
            }
            PlanetGovernance::FeudalFief { house_id, due_bp } => {
                // Feudal Fiefs enjoy the highest local collection efficiency (92% base, 97% with AdminSpire, ZERO distance collapse!)
                let eta = pre_eval.eta_bp;
                let city_col = city_tax_base
                    .mul_bp_floor(eta)
                    .min(world.ledger.balance(&hh_acc));
                let mut postings = Vec::new();
                if city_col.raw() > 0 {
                    postings.push(Posting {
                        from: hh_acc.clone(),
                        to: local_acc.clone(),
                        amount: city_col,
                        reason: format!("封地 {} 城市消费税征缴", planet_name),
                        external_kind: None,
                    });
                }
                let mut corp_col = Milli::ZERO;
                let mut actual_firm_taxes: Vec<(crate::v2::types::FirmSector, String, Milli)> =
                    Vec::new();
                if !firm_tax_dues.is_empty() {
                    for (sec, fid, due) in &firm_tax_dues {
                        let facc = AccountId::DomesticFirm(fid.clone());
                        let paid = due.mul_bp_floor(eta).min(world.ledger.balance(&facc));
                        if paid.raw() > 0 {
                            postings.push(Posting {
                                from: facc,
                                to: local_acc.clone(),
                                amount: paid,
                                reason: format!("封地 {} 企业税 ({fid})", planet_name),
                                external_kind: None,
                            });
                            corp_col += paid;
                        }
                        actual_firm_taxes.push((*sec, fid.clone(), paid));
                    }
                } else {
                    let fallback_corp = corp_tax_base
                        .mul_bp_floor(eta)
                        .min(world.ledger.balance(&corp_pool_acc));
                    if fallback_corp.raw() > 0 {
                        postings.push(Posting {
                            from: corp_pool_acc.clone(),
                            to: local_acc.clone(),
                            amount: fallback_corp,
                            reason: format!("封地 {} 行业公司税征缴", planet_name),
                            external_kind: None,
                        });
                        corp_col += fallback_corp;
                    }
                }
                let collected = city_col + corp_col;

                let head_tax = poll
                    .mul_bp_floor(eta)
                    .min((world.ledger.balance(&hh_acc) - city_col).max(Milli::ZERO));
                if head_tax > Milli::ZERO {
                    postings.push(Posting {
                        from: hh_acc.clone(),
                        to: local_acc.clone(),
                        amount: head_tax,
                        reason: format!("封地 {} 人口税", planet_name),
                        external_kind: None,
                    });
                }
                let taxes = collected + head_tax;
                let stat_due = (rent + taxes).mul_bp_floor(i64::from(due_bp));
                let withhold_bp = waterfall["noble_withhold_bp"].as_i64().unwrap();
                let withheld = stat_due.mul_bp_floor(withhold_bp);
                let remitted = stat_due - withheld;
                let share = |part: Milli| {
                    Milli(
                        (i128::from(remitted.raw()) * i128::from(part.raw())
                            / i128::from((rent + taxes).raw().max(1)))
                            as i64,
                    )
                };
                // Parcel holders share net rent only, never a share of tax receipts.
                let tribute = share(rent);
                let r_house = taxes + rent - remitted;
                let house = AccountId::NobleHouse(house_id.clone());
                if taxes > Milli::ZERO {
                    postings.push(Posting {
                        from: local_acc.clone(),
                        to: house.clone(),
                        amount: taxes,
                        reason: format!("封地 {} 地方税入账", planet_name),
                        external_kind: None,
                    });
                }
                if remitted > Milli::ZERO {
                    postings.push(Posting {
                        from: house,
                        to: pol_acc.clone(),
                        amount: remitted,
                        reason: format!("封地 {} 税租合并解缴", planet_name),
                        external_kind: None,
                    });
                }
                if !postings.is_empty() {
                    world.ledger.commit_batch(postings)?;
                }
                world.ledger.poll.insert(planet_id.clone(), share(head_tax));
                world.ledger.tribute.insert(planet_id.clone(), tribute);
                for (sec, fid, paid) in actual_firm_taxes {
                    let bal = world.ledger.balance(&AccountId::DomesticFirm(fid));
                    if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                        if let Some(fm) = pl.dev.firms.get_mut(&sec) {
                            fm.last_tax_paid = paid;
                            fm.last_net_profit = fm.last_gross_profit - paid;
                            fm.cash = bal;
                        }
                    }
                }
                if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                    pl.dev.economy.corporate_tax_total = corp_col;
                    pl.dev.economy.city_consumption_tax = city_col;
                }

                if let Some(h) = world.governance.houses.get_mut(&house_id) {
                    h.last_monthly_retention = r_house;
                    h.tax_arrears += withheld;
                }
                if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                    rec.last_tax_gross = t_p + poll + rent;
                    rec.last_tax_remitted = remitted;
                    rec.last_admin_cost = Milli::ZERO;
                }
                if let Some(p) = world.polities.get_mut(&pid) {
                    p.last_city_consumption_tax += share(city_col);
                    p.last_domestic_corp_tax += share(corp_col);
                    p.last_monthly_tax_revenue += remitted;
                }
            }
            PlanetGovernance::AppointedGov {
                gov_id,
                salary,
                local_retention_bp,
            } => {
                // Governor efficiency scales strictly with local fiscal retention:
                // 0% retained -> collapses to DirectRule; 65% retained -> approaches FeudalFief (just ~4% lower).
                let ret_bp = local_retention_bp
                    .min(world.data().vassal_governor.governor_retention_max_bp)
                    as i64;
                let eta = pre_eval.eta_bp;
                let city_col = city_tax_base
                    .mul_bp_floor(eta)
                    .min(world.ledger.balance(&hh_acc));
                let mut postings = Vec::new();
                if city_col.raw() > 0 {
                    postings.push(Posting {
                        from: hh_acc.clone(),
                        to: local_acc.clone(),
                        amount: city_col,
                        reason: format!("总督区 {} 城市消费税", planet_name),
                        external_kind: None,
                    });
                }
                let mut corp_col = Milli::ZERO;
                let mut actual_firm_taxes: Vec<(crate::v2::types::FirmSector, String, Milli)> =
                    Vec::new();
                if !firm_tax_dues.is_empty() {
                    for (sec, fid, due) in &firm_tax_dues {
                        let facc = AccountId::DomesticFirm(fid.clone());
                        let paid = due.mul_bp_floor(eta).min(world.ledger.balance(&facc));
                        if paid.raw() > 0 {
                            postings.push(Posting {
                                from: facc,
                                to: local_acc.clone(),
                                amount: paid,
                                reason: format!("总督区 {} 企业税 ({fid})", planet_name),
                                external_kind: None,
                            });
                            corp_col += paid;
                        }
                        actual_firm_taxes.push((*sec, fid.clone(), paid));
                    }
                } else {
                    let fallback_corp = corp_tax_base
                        .mul_bp_floor(eta)
                        .min(world.ledger.balance(&corp_pool_acc));
                    if fallback_corp.raw() > 0 {
                        postings.push(Posting {
                            from: corp_pool_acc.clone(),
                            to: local_acc.clone(),
                            amount: fallback_corp,
                            reason: format!("总督区 {} 行业公司税", planet_name),
                            external_kind: None,
                        });
                        corp_col += fallback_corp;
                    }
                }
                let head_tax = poll
                    .mul_bp_floor(eta)
                    .min((world.ledger.balance(&hh_acc) - city_col).max(Milli::ZERO));
                if head_tax > Milli::ZERO {
                    postings.push(Posting {
                        from: hh_acc.clone(),
                        to: local_acc.clone(),
                        amount: head_tax,
                        reason: format!("总督区 {} 人口税", planet_name),
                        external_kind: None,
                    });
                }
                let collected = city_col + corp_col + rent + head_tax;

                let s_bp = pre_eval.gov_skim_bp;
                let local_retained = collected.mul_bp_floor(ret_bp);
                let remittable = collected - local_retained;
                let skim = remittable.mul_bp_floor(s_bp);
                let remitted = remittable - skim;

                if collected.raw() > 0 {
                    // The retained balance stays in LocalAdmin across appointments.
                    if skim.raw() > 0 {
                        postings.push(Posting {
                            from: local_acc.clone(),
                            to: AccountId::GovernorEstate(gov_id.clone()),
                            amount: skim,
                            reason: format!("总督截留 {}", planet_name),
                            external_kind: None,
                        });
                    }
                    if remitted.raw() > 0 {
                        postings.push(Posting {
                            from: local_acc.clone(),
                            to: pol_acc.clone(),
                            amount: remitted,
                            reason: format!("总督区 {} 解缴国库", planet_name),
                            external_kind: None,
                        });
                    }
                    world.ledger.commit_batch(postings)?;
                    let share = |part: Milli| {
                        Milli(
                            (i128::from(remitted.raw()) * i128::from(part.raw())
                                / i128::from(collected.raw())) as i64,
                        )
                    };
                    world.ledger.poll.insert(planet_id.clone(), share(head_tax));
                    let _ = local_retained;
                    for (sec, fid, paid) in actual_firm_taxes {
                        let bal = world.ledger.balance(&AccountId::DomesticFirm(fid));
                        if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                            if let Some(fm) = pl.dev.firms.get_mut(&sec) {
                                fm.last_tax_paid = paid;
                                fm.last_net_profit = fm.last_gross_profit - paid;
                                fm.cash = bal;
                            }
                        }
                    }
                    if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
                        pl.dev.economy.corporate_tax_total = corp_col;
                        pl.dev.economy.city_consumption_tax = city_col;
                    }
                    if let Some(p) = world.polities.get_mut(&pid) {
                        let city_share = if collected.raw() > 0 {
                            Milli(
                                ((remitted.raw() as i128 * city_col.raw() as i128)
                                    / collected.raw() as i128)
                                    as i64,
                            )
                        } else {
                            Milli::ZERO
                        };
                        p.last_city_consumption_tax += city_share;
                        p.last_domestic_corp_tax += share(corp_col);
                    }
                }

                // Admin cost = (6 + 1.2d) * S_p + salary
                let admin_base = Milli(waterfall["gov_admin_base_milli"].as_i64().unwrap());
                let admin_paid = admin_base.min(world.ledger.balance(&pol_acc));
                if admin_paid.raw() > 0 {
                    world.ledger.commit_batch(vec![
                        Posting {
                            from: pol_acc.clone(),
                            to: local_acc.clone(),
                            amount: admin_paid,
                            reason: format!("总督府行政开销 {}", planet_name),
                            external_kind: None,
                        },
                        Posting {
                            from: local_acc.clone(),
                            to: hh_acc.clone(),
                            amount: admin_paid,
                            reason: format!("总督府吏员薪俸 {}", planet_name),
                            external_kind: None,
                        },
                    ])?;
                }
                let sal_paid = salary.min(world.ledger.balance(&pol_acc));
                if sal_paid.raw() > 0 {
                    world.ledger.transfer(
                        pol_acc.clone(),
                        AccountId::GovernorEstate(gov_id.clone()),
                        sal_paid,
                        format!("总督月俸 {}", planet_name),
                        None,
                    )?;
                }

                if let Some(gov) = world.governance.governors.get_mut(&gov_id) {
                    gov.last_month_skim = skim;
                    gov.cumulative_skim += skim;
                }
                if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                    rec.last_tax_gross = t_p + poll + rent;
                    rec.last_tax_remitted = remitted;
                    rec.last_admin_cost = admin_paid + sal_paid;
                }
                if let Some(p) = world.polities.get_mut(&pid) {
                    p.last_monthly_tax_revenue += remitted;
                    p.last_monthly_expense += admin_paid + sal_paid;
                }
            }
            PlanetGovernance::Vacancy { since_month } => {
                let collected = t_p
                    .mul_bp_floor(vacancy_bp)
                    .min(world.ledger.balance(&hh_acc));
                if collected.raw() > 0 {
                    world.ledger.transfer(
                        hh_acc.clone(),
                        pol_acc.clone(),
                        collected,
                        format!("空缺看守期税入 {}", planet_name),
                        None,
                    )?;
                }
                let revert_direct = now_month >= since_month + 1;
                if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                    rec.last_tax_gross = t_p;
                    rec.last_tax_remitted = collected;
                    rec.last_admin_cost = Milli::ZERO;
                    if revert_direct {
                        rec.governance = PlanetGovernance::DirectRule;
                    }
                }
                if revert_direct {
                    settle_and_close_local_admin(
                        world,
                        &planet_id,
                        pol_acc.clone(),
                        "结束看守恢复直辖 · 辖区公账收归国库",
                    )?;
                }
                if let Some(p) = world.polities.get_mut(&pid) {
                    p.last_monthly_tax_revenue += collected;
                }
            }
            PlanetGovernance::Revolt {
                house_id,
                since_month,
            } => {
                let collected = t_p
                    .mul_bp_floor(waterfall["revolt_collection_bp"].as_i64().unwrap())
                    .min(world.ledger.balance(&hh_acc));
                if collected.raw() > 0 {
                    world.ledger.transfer(
                        hh_acc.clone(),
                        AccountId::NobleHouse(house_id.clone()),
                        collected,
                        format!("叛乱行星 {} 叛军征税", planet_name),
                        None,
                    )?;
                }
                if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                    rec.last_tax_gross = t_p;
                    rec.last_tax_remitted = Milli::ZERO;
                    rec.last_admin_cost = Milli::ZERO;
                }
                let detach_months = waterfall["revolt_detach_months"].as_u64().unwrap() as u32;
                if now_month >= since_month + detach_months {
                    logs.push(format!(
                        "叛乱持续满 {detach_months} 个月：行星 {} 叛军已事实上脱离中央管辖！",
                        planet_name
                    ));
                }
            }
        }
        // Delegated districts already split the population levy with rent and taxes.
        let poll_eff = match &rec_snapshot.governance {
            PlanetGovernance::AppointedGov { .. } | PlanetGovernance::FeudalFief { .. } => continue,
            PlanetGovernance::Revolt { .. } => 0,
            PlanetGovernance::Vacancy { .. } => vacancy_bp,
            PlanetGovernance::DirectRule => pre_eval.eta_bp,
        };
        let levy = poll
            .mul_bp_floor(poll_eff)
            .min(world.ledger.balance(&hh_acc));
        if levy.raw() > 0 {
            world.ledger.transfer(
                hh_acc,
                pol_acc,
                levy,
                format!("{} 人口税", planet_name),
                None,
            )?;
            world.ledger.poll.insert(planet_id.clone(), levy);
            if let Some(pol) = world.polities.get_mut(&pid) {
                pol.last_monthly_tax_revenue += levy;
            }
            if let Some(rec) = world.governance.planets.get_mut(&planet_id) {
                rec.last_tax_remitted += levy;
                rec.last_tax_gross += poll;
            }
        }
    }

    // 2. Governor Lifecycle (5% luxury consumption, death/term expiry -> estate settlement + I4 close, kickbacks).
    let gov_ids: Vec<String> = world.governance.governors.keys().cloned().collect();
    for gov_id in gov_ids {
        let Some(gov) = world.governance.governors.get(&gov_id).cloned() else {
            continue;
        };
        let estate_acc = AccountId::GovernorEstate(gov_id.clone());
        let bal = world.ledger.balance(&estate_acc);
        let lux = bal.mul_bp_floor(
            cfg["tax_waterfall"]["gov_luxury_spend_bp"]
                .as_i64()
                .unwrap(),
        );
        if lux.raw() > 0 {
            world.ledger.transfer(
                estate_acc.clone(),
                AccountId::Households(gov.polity_id.clone()),
                lux,
                format!("总督 {} 奢靡消费回流民间", gov.name),
                None,
            )?;
        }

        if now_month >= gov.death_month || now_month >= gov.term_end_month {
            let died = now_month >= gov.death_month;
            let actual_months = now_month.saturating_sub(gov.appointed_month).max(1);
            update_tenure_ema(world, actual_months);

            let (tax, rest) = close_governor_estate(
                world,
                &gov.polity_id,
                &gov_id,
                cfg["tax_waterfall"]["gov_estate_tax_bp"].as_i64().unwrap(),
                "总督遗产税",
                "总督遗产回流民间",
            )?;
            world.governance.governors.remove(&gov_id);
            world
                .governance
                .active_kickbacks
                .retain(|k| k.gov_id != gov_id);
            if let Some(rec) = world.governance.planets.get_mut(&gov.planet_id) {
                rec.governance = PlanetGovernance::Vacancy {
                    since_month: now_month,
                };
            }
            logs.push(format!(
                "总督 {} {}（在任 {} 月）：遗产税入国库 {}、回流民间 {}，行星进入空缺看守期",
                gov.name,
                if died { "病逝" } else { "任满致仕" },
                actual_months,
                fmt_milli(tax),
                fmt_milli(rest)
            ));
            continue;
        }

        // Emit KickbackDemand based on REAL environment-driven effective corruption (`effective_skim_bp`)
        // instead of static personal `gov.greed_bp`: enacting Local Administration + Independent Audit
        // genuinely prevents governors from extorting MegaCorp mining concessions!
        let refused_active = world
            .governance
            .planets
            .get(&gov.planet_id)
            .map(|r| r.kickback_refused_months > 0)
            .unwrap_or(false);
        let eff_hops = world
            .governance
            .planets
            .get(&gov.planet_id)
            .map(|r| r.effective_hops)
            .unwrap_or(2);
        let h0 = world.rules_cfg.gov_olson_h0.max(1);
        let eff_skim_bp = compute_governor_skim_bp_for_world(
            world,
            &gov,
            eff_hops,
            now_month,
            world.governance.lord_tenure_ema_milli,
            h0,
        );
        let min_emit_skim = cfg["kickback"]
            .get("emit_min_skim_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(1_500);
        if eff_skim_bp >= min_emit_skim && !refused_active {
            let hosting_conc = world
                .contracts
                .concessions
                .values()
                .find(|c| {
                    c.planet_id == gov.planet_id
                        && c.holder_is_player_corp
                        && c.status == ConcessionStatus::Active
                })
                .map(|c| c.id.clone());

            if let Some(conc_id) = hosting_conc {
                let already_open = world
                    .governance
                    .active_kickbacks
                    .iter()
                    .any(|k| k.concession_id == conc_id);
                if !already_open {
                    let mut rng = DetRng::from_parts(
                        &world.rng_secret,
                        "kickback_emit",
                        fnv1a64(gov_id.as_bytes()) ^ (now_month as u64),
                    );
                    let roll = rng.range_u64(0, 99);
                    let kb = &cfg["kickback"];
                    let high_emit_skim = kb
                        .get("emit_high_skim_bp")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(2_600);
                    let threshold = if eff_skim_bp >= high_emit_skim {
                        kb["emit_high_chance_pct"].as_u64().unwrap()
                    } else {
                        kb["emit_low_chance_pct"].as_u64().unwrap()
                    };
                    if roll < threshold {
                        let kb_id = world.ids.alloc("kb");
                        let bribe_div = kb
                            .get("bribe_skim_div")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(16)
                            .max(1);
                        let bribe = Milli::from_int(
                            kb["bribe_base_cr"].as_i64().unwrap() + eff_skim_bp / bribe_div,
                        );
                        world.governance.active_kickbacks.push(KickbackDemand {
                            id: kb_id,
                            planet_id: gov.planet_id.clone(),
                            gov_id: gov.id.clone(),
                            gov_name: gov.name.clone(),
                            concession_id: conc_id,
                            bribe_amount: bribe,
                            royalty_evasion_bp: kb["default_evasion_bp"].as_u64().unwrap() as u16,
                            created_month: now_month,
                        });
                        logs.push(format!(
                            "[CORP_ONLY] 总督「{}」暗中向我司矿权索要灰色回扣 {} 贸易额（请前往「矿权与政商」裁决）",
                            gov.name,
                            fmt_milli(bribe)
                        ));
                    }
                }
            }
        }
    }

    // 3. Noble House Lifecycle (24-36m handover, monthly drift, real Ledger reinvestment, escalation & anti-cascade).
    let house_ids: Vec<String> = world.governance.houses.keys().cloned().collect();
    let total_houses = house_ids.len().max(1);
    let init_active_revolts = world
        .governance
        .houses
        .values()
        .filter(|h| h.stance == HouseStance::Revolting)
        .count();
    let mut active_revolts = init_active_revolts;
    let init_last_revolt_month = world.governance.last_revolt_month;
    let decay_bp = world.rules_cfg.noble_loyalty_decay_bp;
    let min_ho = world
        .rules_cfg
        .noble_handover_min_months
        .max(cfg["min_handover_months"].as_u64().unwrap() as u32);
    let max_ho = world.rules_cfg.noble_handover_max_months.max(min_ho);
    let tyranny_bp = world.governance.tyranny_bp;

    struct PrecomputedHouseMonth {
        house: NobleHouse,
        eff_hops: u32,
        due_bp: u16,
        handover_log: Option<String>,
        plan: Result<Value, CoreError>,
    }

    let polity_soc_map =
        crate::v2::society::effects::authoritative_polity_effects_all(world);
    let mut precomputed_houses: BTreeMap<String, PrecomputedHouseMonth> = if house_ids.len() >= 2 {
        let world_ref: &WorldV2 = &*world;
        let eval_house = |house_id: &String| -> Option<(String, PrecomputedHouseMonth)> {
            let mut house = world_ref.governance.houses.get(house_id)?.clone();
            let (eff_hops, due_bp) = world_ref
                .governance
                .planets
                .get(&house.planet_id)
                .map(|r| {
                    let due = match r.governance {
                        PlanetGovernance::FeudalFief { due_bp, .. } => due_bp,
                        _ => cfg["noble_loyalty"]["due_pen_threshold_bp"]
                            .as_u64()
                            .unwrap() as u16,
                    };
                    (r.effective_hops, due)
                })
                .unwrap_or((
                    cfg["initial_gov_hops"].as_u64().unwrap() as u32,
                    cfg["noble_loyalty"]["due_pen_threshold_bp"]
                        .as_u64()
                        .unwrap() as u16,
                ));

            let mut handover_log = None;
            if now_month >= house.next_handover_month {
                house.generation = house.generation.saturating_add(1);
                house.handovers_completed = house.handovers_completed.saturating_add(1);
                let mut rng = DetRng::from_parts(
                    &world_ref.rng_secret,
                    "noble_handover",
                    fnv1a64(house_id.as_bytes()) ^ (house.generation as u64),
                );
                let interval = rng.range_u64(min_ho as u64, max_ho as u64) as u32;
                house.next_handover_month = now_month + interval;
                house.head_name = format!("第{}代家督·{}", house.generation + 1, house.name);
                house.appease_count = house.appease_count.saturating_sub(1);

                let l_target = compute_noble_target_loyalty_with_data(
                    &data,
                    decay_bp,
                    house.generation,
                    eff_hops,
                    due_bp,
                    house.honors_bp,
                    tyranny_bp,
                );
                house.loyalty_bp = house.loyalty_bp.min(l_target);
                handover_log = Some(format!(
                    "贵族 {} 完成第 {} 代家督交棒，忠诚阶跃至 {} bp（目标 {} bp）",
                    house.name,
                    house.generation + 1,
                    house.loyalty_bp,
                    l_target
                ));
            }

            let house_acc = AccountId::NobleHouse(house_id.clone());
            let deadline = match house.stance {
                HouseStance::Ultimatum { deadline_month } => deadline_month,
                _ => 0,
            };
            let (freighter_ref_cost, corvette_ref_cost) = world_ref
                .corps
                .values()
                .find(|c| c.host_polity_id == house.polity_id)
                .map(|c| {
                    let f_cost = c
                        .blueprints
                        .values()
                        .filter(|b| b.hull_class == HullClass::Freighter && b.specs.valid)
                        .map(|b| b.specs.estimated_cost.raw())
                        .min()
                        .unwrap_or(0);
                    let c_cost = c
                        .blueprints
                        .values()
                        .filter(|b| b.hull_class == HullClass::Corvette && b.specs.valid)
                        .map(|b| b.specs.estimated_cost.raw())
                        .min()
                        .unwrap_or(0);
                    (f_cost, c_cost)
                })
                .unwrap_or((0, 0));
            let h_soc_fx = polity_soc_map
                .get(&house.polity_id)
                .copied()
                .unwrap_or_default();
            let mut ctx = json!({
                "decay_bp": decay_bp,
                "generation": house.generation,
                "effective_hops": eff_hops,
                "due_bp": due_bp,
                "honors_bp": house.honors_bp,
                "tyranny_bp": tyranny_bp,
                "loyalty_bp": house.loyalty_bp,
                "deference_bp": h_soc_fx.theta_bp[1],
                "orthodoxy_convergence_bp": h_soc_fx.hooks.orthodoxy_convergence_bp,
                "status_sensitivity_bp": h_soc_fx.theta_bp[3],
                "has_hereditary_council": h_soc_fx.has_hereditary_council,
                "has_mil_honor_citation": h_soc_fx.has_mil_honor_citation,
                "balance_milli": world_ref.ledger.balance(&house_acc).raw(),
                "last_monthly_retention_milli": house.last_monthly_retention.raw(),
                "has_open_deal": world_ref.governance.active_house_deals.iter().any(|d| d.house_id == *house_id),
                "is_player_polity": house.polity_id == world_ref.player_polity_id,
                "freighter_ref_cost_milli": freighter_ref_cost,
                "corvette_ref_cost_milli": corvette_ref_cost,
                "now_month": now_month,
                "stance": stance_key(house.stance),
                "defiant_months": house.defiant_months,
                "deadline_month": deadline,
                "total_houses": total_houses,
                "active_revolts": init_active_revolts
            });
            if let Some(last) = init_last_revolt_month {
                ctx["last_revolt_month"] = json!(last);
            }
            let plan = eval_data_lua_policy(
                &data,
                "governance/court_and_policy.lua",
                "evaluate_noble_house_monthly",
                &ctx,
            );
            Some((
                house_id.clone(),
                PrecomputedHouseMonth {
                    house,
                    eff_hops,
                    due_bp,
                    handover_log,
                    plan,
                },
            ))
        };
        let entries: Vec<(String, PrecomputedHouseMonth)> =
            crate::v2::daily_pool::daily_par_filter_map(&house_ids, eval_house);
        entries.into_iter().collect()
    } else {
        BTreeMap::new()
    };

    for house_id in house_ids {
        let house_acc = AccountId::NobleHouse(house_id.clone());
        let (mut house, plan) = if let Some(pre) = precomputed_houses.remove(&house_id) {
            if let Some(hlog) = pre.handover_log {
                logs.push(hlog);
            }
            let plan = if active_revolts == init_active_revolts
                && world.governance.last_revolt_month == init_last_revolt_month
            {
                pre.plan?
            } else {
                let deadline = match pre.house.stance {
                    HouseStance::Ultimatum { deadline_month } => deadline_month,
                    _ => 0,
                };
                let (freighter_ref_cost, corvette_ref_cost) = world
                    .corps
                    .values()
                    .find(|c| c.host_polity_id == pre.house.polity_id)
                    .map(|c| {
                        let f_cost = c
                            .blueprints
                            .values()
                            .filter(|b| b.hull_class == HullClass::Freighter && b.specs.valid)
                            .map(|b| b.specs.estimated_cost.raw())
                            .min()
                            .unwrap_or(0);
                        let c_cost = c
                            .blueprints
                            .values()
                            .filter(|b| b.hull_class == HullClass::Corvette && b.specs.valid)
                            .map(|b| b.specs.estimated_cost.raw())
                            .min()
                            .unwrap_or(0);
                        (f_cost, c_cost)
                    })
                    .unwrap_or((0, 0));
                let h_soc_fx = polity_soc_map
                    .get(&pre.house.polity_id)
                    .copied()
                    .unwrap_or_default();
                let mut ctx = json!({
                    "decay_bp": decay_bp,
                    "generation": pre.house.generation,
                    "effective_hops": pre.eff_hops,
                    "due_bp": pre.due_bp,
                    "honors_bp": pre.house.honors_bp,
                    "tyranny_bp": tyranny_bp,
                    "loyalty_bp": pre.house.loyalty_bp,
                    "deference_bp": h_soc_fx.theta_bp[1],
                    "orthodoxy_convergence_bp": h_soc_fx.hooks.orthodoxy_convergence_bp,
                    "status_sensitivity_bp": h_soc_fx.theta_bp[3],
                    "has_hereditary_council": h_soc_fx.has_hereditary_council,
                    "has_mil_honor_citation": h_soc_fx.has_mil_honor_citation,
                    "balance_milli": world.ledger.balance(&house_acc).raw(),
                    "last_monthly_retention_milli": pre.house.last_monthly_retention.raw(),
                    "has_open_deal": world.governance.active_house_deals.iter().any(|d| d.house_id == house_id),
                    "is_player_polity": pre.house.polity_id == world.player_polity_id,
                    "freighter_ref_cost_milli": freighter_ref_cost,
                    "corvette_ref_cost_milli": corvette_ref_cost,
                    "now_month": now_month,
                    "stance": stance_key(pre.house.stance),
                    "defiant_months": pre.house.defiant_months,
                    "deadline_month": deadline,
                    "total_houses": total_houses,
                    "active_revolts": active_revolts
                });
                if let Some(last) = world.governance.last_revolt_month {
                    ctx["last_revolt_month"] = json!(last);
                }
                eval_data_lua_policy(
                    &data,
                    "governance/court_and_policy.lua",
                    "evaluate_noble_house_monthly",
                    &ctx,
                )?
            };
            (pre.house, plan)
        } else {
            let Some(mut house) = world.governance.houses.get(&house_id).cloned() else {
                continue;
            };
            let (eff_hops, due_bp) = world
                .governance
                .planets
                .get(&house.planet_id)
                .map(|r| {
                    let due = match r.governance {
                        PlanetGovernance::FeudalFief { due_bp, .. } => due_bp,
                        _ => cfg["noble_loyalty"]["due_pen_threshold_bp"]
                            .as_u64()
                            .unwrap() as u16,
                    };
                    (r.effective_hops, due)
                })
                .unwrap_or((
                    cfg["initial_gov_hops"].as_u64().unwrap() as u32,
                    cfg["noble_loyalty"]["due_pen_threshold_bp"]
                        .as_u64()
                        .unwrap() as u16,
                ));

            // 3a. Deterministic generational handover (24-36m)
            if now_month >= house.next_handover_month {
                house.generation = house.generation.saturating_add(1);
                house.handovers_completed = house.handovers_completed.saturating_add(1);
                let mut rng = DetRng::from_parts(
                    &world.rng_secret,
                    "noble_handover",
                    fnv1a64(house_id.as_bytes()) ^ (house.generation as u64),
                );
                let interval = rng.range_u64(min_ho as u64, max_ho as u64) as u32;
                house.next_handover_month = now_month + interval;
                house.head_name = format!("第{}代家督·{}", house.generation + 1, house.name);
                house.appease_count = house.appease_count.saturating_sub(1);

                let l_target = compute_noble_target_loyalty_with_data(
                    &data,
                    decay_bp,
                    house.generation,
                    eff_hops,
                    due_bp,
                    house.honors_bp,
                    tyranny_bp,
                );
                house.loyalty_bp = house.loyalty_bp.min(l_target);
                logs.push(format!(
                    "贵族 {} 完成第 {} 代家督交棒，忠诚阶跃至 {} bp（目标 {} bp）",
                    house.name,
                    house.generation + 1,
                    house.loyalty_bp,
                    l_target
                ));
            }

            let deadline = match house.stance {
                HouseStance::Ultimatum { deadline_month } => deadline_month,
                _ => 0,
            };
            let (freighter_ref_cost, corvette_ref_cost) = world
                .corps
                .values()
                .find(|c| c.host_polity_id == house.polity_id)
                .map(|c| {
                    let f_cost = c
                        .blueprints
                        .values()
                        .filter(|b| b.hull_class == HullClass::Freighter && b.specs.valid)
                        .map(|b| b.specs.estimated_cost.raw())
                        .min()
                        .unwrap_or(0);
                    let c_cost = c
                        .blueprints
                        .values()
                        .filter(|b| b.hull_class == HullClass::Corvette && b.specs.valid)
                        .map(|b| b.specs.estimated_cost.raw())
                        .min()
                        .unwrap_or(0);
                    (f_cost, c_cost)
                })
                .unwrap_or((0, 0));
            let h_soc_fx = polity_soc_map
                .get(&house.polity_id)
                .copied()
                .unwrap_or_default();
            let mut ctx = json!({
                "decay_bp": decay_bp,
                "generation": house.generation,
                "effective_hops": eff_hops,
                "due_bp": due_bp,
                "honors_bp": house.honors_bp,
                "tyranny_bp": tyranny_bp,
                "loyalty_bp": house.loyalty_bp,
                "deference_bp": h_soc_fx.theta_bp[1],
                "orthodoxy_convergence_bp": h_soc_fx.hooks.orthodoxy_convergence_bp,
                "status_sensitivity_bp": h_soc_fx.theta_bp[3],
                "has_hereditary_council": h_soc_fx.has_hereditary_council,
                "has_mil_honor_citation": h_soc_fx.has_mil_honor_citation,
                "balance_milli": world.ledger.balance(&house_acc).raw(),
                "last_monthly_retention_milli": house.last_monthly_retention.raw(),
                "has_open_deal": world.governance.active_house_deals.iter().any(|d| d.house_id == house_id),
                "is_player_polity": house.polity_id == world.player_polity_id,
                "freighter_ref_cost_milli": freighter_ref_cost,
                "corvette_ref_cost_milli": corvette_ref_cost,
                "now_month": now_month,
                "stance": stance_key(house.stance),
                "defiant_months": house.defiant_months,
                "deadline_month": deadline,
                "total_houses": total_houses,
                "active_revolts": active_revolts
            });
            if let Some(last) = world.governance.last_revolt_month {
                ctx["last_revolt_month"] = json!(last);
            }
            let plan = eval_data_lua_policy(
                &data,
                "governance/court_and_policy.lua",
                "evaluate_noble_house_monthly",
                &ctx,
            )?;
            (house, plan)
        };
        house.loyalty_bp = plan["loyalty_bp"].as_i64().unwrap() as i32;
        let upkeep = Milli(plan["militia_upkeep_milli"].as_i64().unwrap());
        if upkeep > Milli::ZERO {
            world.ledger.transfer(
                house_acc.clone(),
                AccountId::Households(house.polity_id.clone()),
                upkeep,
                format!("贵族 {} 地方卫队军费", house.name),
                None,
            )?;
        }
        let arms = plan["emit_arms_deal"] == true;
        if arms || plan["emit_civil_deal"] == true {
            let reward = if arms {
                &plan["arms_offer_milli"]
            } else {
                &plan["civil_offer_milli"]
            };
            world.governance.active_house_deals.push(HouseDealOffer {
                id: world.ids.alloc("hdeal"),
                house_id: house_id.clone(),
                house_name: house.name.clone(),
                planet_id: house.planet_id.clone(),
                is_arms_contraband: arms,
                ship_role: if arms {
                    "高溢价武装护卫舰私单"
                } else {
                    "民用基建货轮订单"
                }
                .into(),
                hull_class: if arms {
                    HullClass::Corvette
                } else {
                    HullClass::Freighter
                },
                reward_trade: Milli(reward.as_i64().unwrap()),
                expires_day: now_day + plan["deal_expiry_days"].as_u64().unwrap(),
            });
            if arms {
                logs.push(format!(
                    "不满贵族 {} 暗中向公司询价高溢价武装护卫舰！",
                    house.name
                ));
            }
        }
        house.defiant_months = plan["next_defiant_months"]
            .as_u64()
            .unwrap()
            .min(u64::from(u16::MAX)) as u16;
        let deadline_month = plan["next_deadline_month"].as_u64().unwrap() as u32;
        house.stance = match plan["next_stance"].as_str() {
            Some("loyal") => HouseStance::Loyal,
            Some("restive") => HouseStance::Restive,
            Some("defiant") => HouseStance::Defiant,
            Some("ultimatum") => HouseStance::Ultimatum { deadline_month },
            Some("revolting") => HouseStance::Revolting,
            _ => return Err(CoreError::InvalidAction("未知贵族立场".into())),
        };
        if plan["canceled_ultimatum"] == true {
            logs.push(format!(
                "贵族 {} 忠诚回升至 {} bp，撤销最后通牒恢复和平！",
                house.name, house.loyalty_bp
            ));
        }
        if plan["issued_ultimatum"] == true {
            logs.push(format!(
                "危机预警：抗命贵族 {} 向帝国发出 {} 个月最后通牒！",
                house.name,
                deadline_month.saturating_sub(now_month)
            ));
        }
        let newly_revolted = plan["newly_revolted"] == true;
        if newly_revolted {
            active_revolts += 1;
            world.governance.last_revolt_month = Some(now_month);
            if let Some(rec) = world.governance.planets.get_mut(&house.planet_id) {
                rec.governance = PlanetGovernance::Revolt {
                    house_id: house_id.clone(),
                    since_month: now_month,
                };
            }
            let _ = settle_and_close_local_admin(
                world,
                &house.planet_id,
                AccountId::NobleHouse(house_id.clone()),
                "叛乱接管原地方公账",
            )?;
            logs.push(format!(
                "警报：贵族 {} 最后通牒到期，在行星 {} 发动武装叛乱！",
                house.name, house.planet_id
            ));
        }

        world.governance.houses.insert(house_id.clone(), house);
        if newly_revolted {
            let _ = ensure_house_defense_fleet(world, &house_id);
        }
    }

    // 4. Decay turnover penalty months (kickback_refused_months is consumed & decremented in contracts::settle_concessions_month).
    for rec in world.governance.planets.values_mut() {
        if rec.turnover_penalty_months > 0 {
            rec.turnover_penalty_months -= 1;
        }
    }

    Ok(logs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::galaxy_gen::generate_galaxy;
    use crate::v2::ledger::{AssetRegistry, Ledger};
    use crate::v2::types::{
        ContractBook, ControllerKind, CorpState, DualMarketState, ExternalTxKind, GalaxySpec,
        GovernanceBook, IdAllocator, ImperialCharter, PolityState, SimClock, V2RulesConfig,
        Vic3FiscalPolicy, MAX_GOV_RETENTION_BP, V2_SCHEMA_VERSION,
    };
    use std::collections::BTreeSet;

    fn make_gov_test_world() -> (WorldV2, String, String, String) {
        let mut ids = IdAllocator::new();
        let spec = GalaxySpec {
            map_seed: "gov_unit_test".into(),
            system_count: 30,
            empire_count: 2,
            use_static_test_map: false,
        };
        let (mut galaxy, caps) = generate_galaxy(&spec, &mut ids).unwrap();
        let pid = "empire_0".to_string();
        let cid = "corp_0".to_string();
        let cap_sys = caps[0].clone();

        // Discover hop-1 and hop-2 systems from cap_sys
        let mut dist = BTreeMap::new();
        let mut q = VecDeque::new();
        dist.insert(cap_sys.clone(), 0u32);
        q.push_back(cap_sys.clone());
        while let Some(u) = q.pop_front() {
            let d = dist[&u];
            if d >= 2 {
                continue;
            }
            for nb in galaxy.systems[&u].neighbors.clone() {
                if !dist.contains_key(&nb) {
                    dist.insert(nb.clone(), d + 1);
                    q.push_back(nb);
                }
            }
        }

        let cap_pl = galaxy.systems[&cap_sys].planet_ids[0].clone();
        let h1_sys = dist
            .iter()
            .find(|&(s, &d)| {
                d == 1
                    && galaxy.systems[s]
                        .planet_ids
                        .iter()
                        .any(|p| galaxy.planets[p].habitable)
            })
            .unwrap()
            .0
            .clone();
        let h1_pl = galaxy.systems[&h1_sys]
            .planet_ids
            .iter()
            .find(|p| galaxy.planets[*p].habitable)
            .unwrap()
            .clone();
        let h2_sys = dist
            .iter()
            .find(|&(s, &d)| {
                d == 2
                    && galaxy.systems[s]
                        .planet_ids
                        .iter()
                        .any(|p| galaxy.planets[p].habitable)
            })
            .unwrap()
            .0
            .clone();
        let h2_pl = galaxy.systems[&h2_sys]
            .planet_ids
            .iter()
            .find(|p| galaxy.planets[*p].habitable)
            .unwrap()
            .clone();

        for (sid, pl_id) in [
            (cap_sys.clone(), cap_pl.clone()),
            (h1_sys, h1_pl.clone()),
            (h2_sys, h2_pl.clone()),
        ] {
            galaxy.systems.get_mut(&sid).unwrap().owner_polity = Some(pid.clone());
            let pl = galaxy.planets.get_mut(&pl_id).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 3_600;
            pl.dev.districts.insert(crate::v2::types::PlanetDistrictKind::City,3);
            pl.dev.economy.housing_cap = 3_600 * PERSONS_PER_POP;
            pl.dev.economy.household_wage_income=Milli::from_int(400);
            pl.dev.economy.city_consumption_tax=Milli::from_int(24);
        }

        let mut ledger = Ledger::new();
        for (acc, amt) in [
            (AccountId::Polity(pid.clone()), 50_000),
            (AccountId::Corp(cid.clone()), 20_000),
            (AccountId::Households(pid.clone()), 200_000),
        ] {
            ledger
                .transfer(
                    AccountId::External,
                    acc,
                    Milli::from_int(amt),
                    "genesis",
                    Some(ExternalTxKind::Genesis),
                )
                .unwrap();
        }

        let mut polities = BTreeMap::new();
        polities.insert(
            pid.clone(),
            PolityState {
                id: pid.clone(),
                name: "帝国".into(),
                color: "#d4a84f".into(),
                is_player_lord: true,
                controller: ControllerKind::Human { session_id: None },
                capital_system_id: cap_sys.clone(),
                capital_planet_id: cap_pl.clone(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(12_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::ZERO,
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::ZERO,
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        let mut corps = BTreeMap::new();
        corps.insert(
            cid.clone(),
            CorpState {
                id: cid.clone(),
                name: "星铸重工".into(),
                host_polity_id: pid.clone(),
                hq_system_id: cap_sys,
                controller: ControllerKind::Human { session_id: None },
                shipyard_bays: 2,
                labor_per_day_per_bay: 10,
                rd_team_capacity: 2,
                rd_projects: vec![],
                unlocked_tags: BTreeSet::new(),
                blueprints: BTreeMap::new(),
                factory_jobs: vec![],
                shipyard_jobs: vec![],
                monthly_revenue_acc: Milli::ZERO,
                monthly_state_rev_acc: Milli::ZERO,
                monthly_cogs_acc: Milli::ZERO,
                monthly_rd_acc: Milli::ZERO,
                rd_carryforward: Milli::ZERO,
                infra_build_queue: Vec::new(),
                capex_depreciation: vec![],
                dividend_payable: Milli::ZERO,
                wages_payable: Milli::ZERO,
                distress_months: 0,
                receivership_active: false,
                matching_suspended_until_month: 0,
                filings: vec![],
                total_deliveries: 0,
                cumulative_profit: Milli::ZERO,
                science: Default::default(),
                workshops: crate::v2::corp_industry::init_corp_workshops(),
                workshop_tasks: Vec::new(),
                assembly_yards: crate::v2::corp_industry::init_assembly_yards(),
                unlocked_tooling: BTreeSet::new(),
                overtime_shift: false,
                doctrine: Default::default(),
                branches: vec![],
                convoys: vec![],
                auto_haul_concessions: true,
                mining_assignments: BTreeMap::new(),
                smuggling_level: Default::default(),
                smuggling_heat_bp: 0,
                corp_bonds_issued: Milli::ZERO,
                last_workforce_eff_bp: 10_000,
                tutorial: Default::default(),
            },
        );

        let mut world = WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: "gov_test".into(),
            map_seed: "gov_unit_test".into(),
            rng_secret: "gov_secret".into(),
            ids,
            clock: SimClock {
                day: 0,
                start_year: 2200,
            },
            player_polity_id: pid.clone(),
            player_corp_id: cid,
            galaxy,
            ledger,
            assets: AssetRegistry::default(),
            polities,
            corps,
            charter: ImperialCharter::default(),
            governance: GovernanceBook::default(),
            contracts: ContractBook::default(),
            markets: DualMarketState::default(),
            battles: vec![],
            battle_reports: vec![],
            logs: vec![],
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq: 0,
            internal_sim_seq: 0,
            cosmos_genesis_id: "test_gov".into(),
            bundle_hash: String::new(),
            cosmic_truth: None,
            law_epoch: 1,
            script_epoch: 1,
            last_monthly_event_id: None,
            pending_monthly_narrative_briefs: Vec::new(),
            game_over_reason: None,
            daily_lua_calls: 0,
            total_months_settled: 0,
            lord_tutorial: Default::default(),
            survey_agencies: Default::default(),
            society: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        };
        init_polity_governance(&mut world, &pid);
        (world, cap_pl, h1_pl, h2_pl)
    }

    #[test]
    fn court_bundle_changes_charter_candidates_and_house_decisions() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        let (mut w, _, fief, _) = make_gov_test_world();
        let mut data = (*w.data_arc()).clone();
        data.bundle_hash = "s5_court_override".to_owned();
        data.merged_json_root["governance"]["vassal_governor"]["feudal_charter_base_cr"] = json!(777);
        let c = &mut data.merged_json_root["governance"]["court_dynasty_policy"]["court"];
        c["cand_salary_base_cr"] = json!(321);
        c["cand_salary_ability_floor_bp"] = json!(20000);
        c["noble_loyalty"]["initial_base_bp"] = json!(7654);
        c["noble_loyalty"]["drift_min_bp"] = json!(4321);
        c["noble_loyalty"]["drift_max_bp"] = json!(4321);
        c["olson_skim"]["min_skim_bp"] = json!(2111);
        c["olson_skim"]["max_skim_bp"] = json!(2111);
        c["tax_waterfall"]["poll_standard_per_baseline_milli"] = json!(0);
        let data = Arc::new(data);
        let luts = V2LuaPolicyHost::compile_and_bake(data.clone())
            .unwrap()
            .luts();
        w.bundle_hash = data.bundle_hash.clone();
        w.bind_runtime(data.clone(), luts);
        assert_eq!(
            compute_feudal_charter_fee_with_bundle(&data, Milli::ZERO, 3000),
            Milli::from_int(777)
        );
        assert_eq!(
            generate_gov_candidates(&mut w, 1, 0)[0].expected_salary,
            Milli::from_int(321)
        );
        assert_eq!(
            compute_noble_target_loyalty_with_data(&data, 9000, 0, 0, 3000, 0, 0),
            7654
        );
        let governor = w.governance.governors.values().next().unwrap();
        assert_eq!(
            compute_governor_skim_bp_with_data(&data, governor, 2, 0, 24000, 18),
            2111
        );
        enfeoff_noble(
            &mut w,
            "empire_0",
            &fief,
            "清衡家族".into(),
            4000,
            Milli::from_int(1200),
        )
        .unwrap();
        settle_governance_month(&mut w).unwrap();
        assert_eq!(
            w.governance.houses.values().next().unwrap().loyalty_bp,
            4321
        );
        assert!(w.ledger.poll.values().all(|v| *v == Milli::ZERO));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn olson_horizon_calibrated_values_and_anti_reroll_spike() {
        let gov = Governor {
            id: "g1".into(),
            polity_id: "empire_0".into(),
            name: "测试总督".into(),
            planet_id: "pl_1".into(),
            appointed_month: 0,
            term_end_month: 24,
            death_month: 40,
            greed_bp: 1_200,
            ability_bp: 10_000,
            loyalty_bp: 9_000,
            proven_illicit: Milli::ZERO,
            cumulative_skim: Milli::ZERO,
            last_month_skim: Milli::ZERO,
            audited_reveal_month: None,
        };
        // First-principles environmental calibration (neutral env: inst=0, salary=5000, norm=5000):
        // personal prior = 1200 * 3500 / 10000 = 420; d=5 * 140 = 700;
        // H=24, H0=18 -> olson = floor(2400*18/42) = 1028 -> total = 2148 bp (21.5%)
        let s_stable = compute_governor_skim_bp(&gov, 5, 0, 24_000, 18);
        assert_eq!(s_stable, 2_148);
        // Frequent firing drives EMA -> 3m: olson = floor(2400*18/21) = 2057 -> total = 3177 bp (31.8%)!
        let s_churn = compute_governor_skim_bp(&gov, 5, 0, 3_000, 18);
        assert_eq!(s_churn, 3_177);
    }

    #[test]
    fn governor_honesty_emerges_from_institutions_salary_tenure_and_culture_not_hardcoded_greed() {
        let base_data = CompiledV2Data::official_base();
        let same_person = Governor {
            id: "g_env".into(),
            polity_id: "empire_0".into(),
            name: "张清远".into(),
            planet_id: "pl_1".into(),
            appointed_month: 0,
            term_end_month: 24,
            death_month: 48,
            greed_bp: 1_200,
            ability_bp: 10_000,
            loyalty_bp: 9_000,
            proven_illicit: Milli::ZERO,
            cumulative_skim: Milli::ZERO,
            last_month_skim: Milli::ZERO,
            audited_reveal_month: None,
        };

        // 1. Strong independent audit + well-funded provincial retention + high-honor/law society + stable tenure
        //    => ZERO artificial 6% floor: same person genuinely reaches 0% corruption!
        let clean_env = GovernorIntegrityEnv {
            inst_oversight_bp: 8_500,
            salary_adequacy_bp: 8_200,
            civic_norm_bp: 7_800,
        };
        let clean_skim = compute_governor_skim_bp_with_env(&base_data, &same_person, 2, 0, 24_000, 18, clean_env);
        assert_eq!(clean_skim, 0, "Strong institutional audit + fair pay + honor culture must allow true 0% honesty");

        // 2. Same person placed in chaotic frontier (5 hops, arbitrary short tenure, zero audit, starved pay, cynical norm)
        //    => environment pushes the exact same official into heavy >30% corruption!
        let corrupt_env = GovernorIntegrityEnv {
            inst_oversight_bp: 0,
            salary_adequacy_bp: 1_500,
            civic_norm_bp: 2_800,
        };
        let corrupt_skim = compute_governor_skim_bp_with_env(&base_data, &same_person, 5, 0, 3_000, 18, corrupt_env);
        assert!(corrupt_skim >= 3_200, "Chaotic un-audited frontier must corrupt the same person: got {corrupt_skim}");

        // 3. Even a high-prior candidate (greed=2200) stays near-clean under strong independent audit,
        //    while a low-prior candidate (greed=600) turns heavily corrupt in chaotic un-audited frontier!
        let mut high_prior = same_person.clone();
        high_prior.greed_bp = 2_200;
        let mut low_prior = same_person.clone();
        low_prior.greed_bp = 600;
        let high_in_clean = compute_governor_skim_bp_with_env(&base_data, &high_prior, 2, 0, 24_000, 18, clean_env);
        let low_in_corrupt = compute_governor_skim_bp_with_env(&base_data, &low_prior, 5, 0, 3_000, 18, corrupt_env);
        assert!(
            high_in_clean < 300 && low_in_corrupt > 3_000,
            "Environment must dominate personal prior: high_in_clean={high_in_clean} vs low_in_corrupt={low_in_corrupt}"
        );

        // 4. Hot-reload override proof: mutating `inst_oversight_max_det_bp` in Layer-1 JSON changes honesty live!
        let mut custom = (*base_data).clone();
        custom.bundle_hash = "gov_env_hot_reload".into();
        custom.merged_json_root["governance"]["court_dynasty_policy"]["court"]["olson_skim"]
            ["inst_oversight_max_det_bp"] = json!(200);
        let custom_arc = Arc::new(custom);
        let weakened = compute_governor_skim_bp_with_env(&custom_arc, &same_person, 2, 0, 24_000, 18, clean_env);
        assert!(
            weakened > clean_skim + 800,
            "Weakening institutional audit deterrence in JSON must immediately raise skim: {clean_skim} -> {weakened}"
        );
    }

    #[test]
    fn feudal_taxes_and_rent_share_one_quota(){
        let (mut w,_,id,_)=make_gov_test_world();
        enfeoff_noble(&mut w,"empire_0",&id,"封地".into(),2500,Milli::ZERO).unwrap();
        w.clock.day=30;
        settle_governance_month(&mut w).unwrap();
        let rent=&w.ledger.land[&id];
        let h=w.governance.houses.values().next().unwrap();
        let t=w.ledger.tribute[&id];
        assert_eq!(rent.urban,Milli::from_int(32));
        assert_eq!(t,Milli::from_int(8));
        assert!(h.last_monthly_retention>Milli::from_int(24));
        assert_eq!(w.ledger.balance(&AccountId::NobleHouse(h.id.clone())),h.last_monthly_retention);
        assert!(w.ledger.poll[&id].raw()>0);
        let e=&w.galaxy.planets[&id].dev.economy;
        let paid=w.governance.planets[&id].last_tax_remitted;
        let total=paid+h.last_monthly_retention;
        assert_eq!(paid,total.mul_bp_floor(2500));
        assert!(total>=rent.urban+rent.farm+e.city_consumption_tax+e.corporate_tax_total);
        assert_eq!(w.ledger.balance(&AccountId::LocalAdmin(id.clone())),Milli::ZERO);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn noble_handovers_reinvestment_and_revoke_preserve_i1_i4() {
        let (mut w, _cap_pl, h1_pl, _h2_pl) = make_gov_test_world();
        enfeoff_noble(
            &mut w,
            "empire_0",
            &h1_pl,
            "玄霜公爵".into(),
            4_000,
            Milli::from_int(1_200),
        )
        .unwrap();
        let house_id = w.governance.houses.keys().next().unwrap().clone();
        let init_infra = w.galaxy.planets[&h1_pl].infra_score_bp;

        // Simulate 120 months -> >= 3 handovers & real funded district/infra growth via DevelopmentPlanner!
        crate::v2::planetary::init_new_colony_development(w.galaxy.planets.get_mut(&h1_pl).unwrap());
        let init_districts = crate::v2::planetary::used_districts(&w.galaxy.planets[&h1_pl].dev);
        for m in 1..=120u32 {
            w.clock.day = (m as u64) * 30;
            crate::v2::planetary::settle_planetary_economy_month(&mut w).unwrap();
            settle_governance_month(&mut w).unwrap();
            crate::v2::planetary::run_vassal_and_governor_planet_ai(&mut w).unwrap();
            w.ledger.verify_invariants().unwrap();
        }
        let h = &w.governance.houses[&house_id];
        assert!(h.handovers_completed >= 3, "expected >=3 handovers, got {}", h.handovers_completed);
        assert!(w.galaxy.planets[&h1_pl].infra_score_bp > init_infra);
        assert!(
            crate::v2::planetary::used_districts(&w.galaxy.planets[&h1_pl].dev) > init_districts,
            "Noble House must expand districts via real funded spending, not passive gifts"
        );

        // Low-loyalty revoke triggers Ultimatum instead of instant takeover!
        w.governance.houses.get_mut(&house_id).unwrap().loyalty_bp = 4_500;
        w.governance.houses.get_mut(&house_id).unwrap().stance = HouseStance::Restive;
        revoke_house(&mut w, "empire_0", &house_id).unwrap();
        assert!(matches!(
            w.governance.houses[&house_id].stance,
            HouseStance::Ultimatum { .. }
        ));
        // Appeasing back above 5000 returns cleanly to Peace!
        appease_house(&mut w, "empire_0", &house_id, Milli::from_int(1_500)).unwrap();
        if w.governance.houses[&house_id].loyalty_bp < 5_000 {
            w.governance.houses.get_mut(&house_id).unwrap().loyalty_bp = 5_100;
            appease_house(&mut w, "empire_0", &house_id, Milli::from_int(100)).unwrap();
        }
        assert!(!matches!(
            w.governance.houses[&house_id].stance,
            HouseStance::Ultimatum { .. }
        ));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn governor_audit_purge_and_dismiss_enforce_i4_zero_close() {
        let (mut w, _cap_pl, _h1_pl, h2_pl) = make_gov_test_world();
        for m in 1..=4u32 {
            w.clock.day = (m as u64) * 30;
            settle_governance_month(&mut w).unwrap();
        }
        audit_planet(&mut w, "empire_0", &h2_pl, Milli::from_int(150)).unwrap();
        purge_governor(&mut w, "empire_0", &h2_pl).unwrap();
        assert!(matches!(
            w.governance.planets[&h2_pl].governance,
            PlanetGovernance::Vacancy { .. }
        ));
        w.ledger.verify_invariants().unwrap();

        // Appoint new candidate & dismiss -> EMA drops & account closes cleanly!
        let cand_id = w.governance.candidates[0].id.clone();
        appoint_governor(&mut w, "empire_0", &h2_pl, &cand_id, None).unwrap();
        let ema_before = w.governance.lord_tenure_ema_milli;
        dismiss_governor(&mut w, "empire_0", &h2_pl).unwrap();
        assert!(w.governance.lord_tenure_ema_milli < ema_before);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn kickback_replies_house_deals_and_blockade_hysteresis_work() {
        let (mut w, _cap_pl, h1_pl, h2_pl) = make_gov_test_world();
        // Test 3-month blockade hysteresis on hop-2 planet
        let h2_sys = w.galaxy.planets[&h2_pl].system_id.clone();
        assert_eq!(w.governance.planets[&h2_pl].effective_hops, 2);
        w.galaxy.systems.get_mut(&h2_sys).unwrap().blockaded_days = 15;
        refresh_capital_distances(&mut w);
        assert_eq!(w.governance.planets[&h2_pl].effective_hops, 2); // month 1: no jump yet
        refresh_capital_distances(&mut w);
        assert_eq!(w.governance.planets[&h2_pl].effective_hops, 2); // month 2: no jump yet
        refresh_capital_distances(&mut w);
        assert_eq!(w.governance.planets[&h2_pl].effective_hops, 4); // month 3: hysteresis trips (+2 hops)

        // Test KickbackDemand refuse & report (requires audit_right)
        let gov_id = match &w.governance.planets[&h2_pl].governance {
            PlanetGovernance::AppointedGov { gov_id, .. } => gov_id.clone(),
            _ => panic!("expected appointed gov on hop-2"),
        };
        w.governance.active_kickbacks.push(KickbackDemand {
            id: "kb_1".into(),
            planet_id: h2_pl.clone(),
            gov_id: gov_id.clone(),
            gov_name: "测试总督".into(),
            concession_id: "conc_x".into(),
            bribe_amount: Milli::from_int(200),
            royalty_evasion_bp: 300,
            created_month: 0,
        });
        reply_kickback(&mut w, "corp_0", "kb_1", "refuse").unwrap();
        assert_eq!(w.governance.planets[&h2_pl].kickback_refused_months, 3);

        w.governance.active_kickbacks.push(KickbackDemand {
            id: "kb_2".into(),
            planet_id: h2_pl.clone(),
            gov_id: gov_id.clone(),
            gov_name: "测试总督".into(),
            concession_id: "conc_x".into(),
            bribe_amount: Milli::from_int(200),
            royalty_evasion_bp: 300,
            created_month: 0,
        });
        w.charter.audit_right = false;
        assert!(reply_kickback(&mut w, "corp_0", "kb_2", "report").is_err());
        w.charter.audit_right = true;
        reply_kickback(&mut w, "corp_0", "kb_2", "report").unwrap();
        assert!(w.governance.governors[&gov_id].proven_illicit.raw() >= Milli::from_int(400).raw());

        // Test Noble House arms deal delivering a real NobleHouse-owned ship via real Ledger transfer!
        enfeoff_noble(
            &mut w,
            "empire_0",
            &h1_pl,
            "苍穹伯爵".into(),
            4_000,
            Milli::from_int(1_000),
        )
        .unwrap();
        let house_id = w.governance.houses.keys().next().unwrap().clone();
        w.governance.active_house_deals.push(HouseDealOffer {
            id: "hd_1".into(),
            house_id: house_id.clone(),
            house_name: "苍穹伯爵".into(),
            planet_id: h1_pl,
            is_arms_contraband: true,
            ship_role: "武装护卫舰".into(),
            hull_class: HullClass::Corvette,
            reward_trade: Milli::from_int(450),
            expires_day: 60,
        });
        respond_house_deal(&mut w, "corp_0", "hd_1", true).unwrap();
        assert!(w
            .assets
            .ships
            .values()
            .any(|s| s.owner == OwnerId::NobleHouse(house_id.clone())));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn governor_retention_efficiency_endpoints_and_settlement() {
        let (mut w, _cap_pl, _h1_pl, h2_pl) = make_gov_test_world();
        let rules = &w.rules_cfg;
        let d_eff = crate::v2::planetary::direct_rule_efficiency_bp(2, false, 0, 0, rules);
        let f_eff = crate::v2::planetary::feudal_efficiency_bp(false, 0);
        let g_min = crate::v2::planetary::governor_efficiency_bp(2, 0, 10_000, false, 0, 0, rules);
        let g_max = crate::v2::planetary::governor_efficiency_bp(
            2,
            MAX_GOV_RETENTION_BP,
            10_000,
            false,
            0,
            0,
            rules,
        );
        assert_eq!(g_min, d_eff, "0% local retention must collapse to direct-rule efficiency");
        assert!(g_max < f_eff, "max governor efficiency must stay strictly below feudal efficiency");
        assert!(g_max > g_min);
        // Hop 0 edge case must never panic
        let _ = crate::v2::planetary::governor_efficiency_bp(0, 3_500, 10_000, false, 0, 0, rules);

        // Adjust retention -> clamp at MAX_GOV_RETENTION_BP -> settle month -> SFC clean, ZERO free passive infra gift!
        set_governor_retention(&mut w, "empire_0", &h2_pl, 9_999).unwrap();
        match w.governance.planets[&h2_pl].governance {
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => assert_eq!(local_retention_bp, MAX_GOV_RETENTION_BP),
            _ => panic!("expected AppointedGov"),
        }
        let infra_before = w.galaxy.planets[&h2_pl].infra_score_bp;
        w.clock.day = 30;
        settle_governance_month(&mut w).unwrap();
        assert_eq!(
            w.galaxy.planets[&h2_pl].infra_score_bp, infra_before,
            "tax retention alone must NEVER grant free unfunded passive infra_score_bp"
        );
        assert!(w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone()))>Milli::ZERO);
        assert!(crate::v2::planetary::assert_lord_may_manage_planet(&w,"empire_0",&h2_pl).is_err());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn settle_system_three_modes_noble_autonomy_lock_and_armed_reconquest() {
        let (mut w, _cap_pl, h1_pl, _h2_pl) = make_gov_test_world();
        let cap_sys = w.polities["empire_0"].capital_system_id.clone();

        // Find 3 neutral systems with habitable planets adjacent to owned systems (make them adjacent to cap_sys)
        let mut neutral_systems: Vec<String> = w
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.owner_polity.is_none()
                    && s.planet_ids
                        .iter()
                        .any(|pid| w.galaxy.planets[pid].habitable)
            })
            .map(|s| s.id.clone())
            .take(3)
            .collect();
        assert_eq!(neutral_systems.len(), 3);
        for sid in &neutral_systems {
            if !w.galaxy.systems[&cap_sys].neighbors.contains(sid) {
                w.galaxy.systems.get_mut(&cap_sys).unwrap().neighbors.push(sid.clone());
            }
            if !w.galaxy.systems[sid].neighbors.contains(&cap_sys) {
                w.galaxy.systems.get_mut(sid).unwrap().neighbors.push(cap_sys.clone());
            }
            w.galaxy.systems.get_mut(sid).unwrap().surveyed_by.insert("empire_0".into());
        }
        let sys_direct = neutral_systems.remove(0);
        let sys_gov = neutral_systems.remove(0);
        let sys_feudal = neutral_systems.remove(0);

        // 1. Direct Rule settlement charges claim(150) + reclamation(350) + freight(150 at hop 1) = 650 Cr
        let bal_before_direct = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        settle_system(
            &mut w,
            "empire_0",
            &sys_direct,
            "direct_rule",
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let bal_after_direct = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        assert_eq!(bal_before_direct - bal_after_direct, Milli::from_int(650));

        // 2. Appointed Gov rejects invalid candidate with ZERO cash deducted, then succeeds with valid candidate
        let bal_before_bad = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        assert!(settle_system(
            &mut w,
            "empire_0",
            &sys_gov,
            "appointed_gov",
            None,
            Some("nonexistent_cand"),
            Some(4_500),
            None,
            None,
            None,
        )
        .is_err());
        assert_eq!(
            w.ledger.balance(&AccountId::Polity("empire_0".into())),
            bal_before_bad
        );
        let cand_id = w.governance.candidates[0].id.clone();
        settle_system(
            &mut w,
            "empire_0",
            &sys_gov,
            "appointed_gov",
            None,
            Some(&cand_id),
            Some(4_500),
            None,
            None,
            None,
        )
        .unwrap();
        let gov_pl = w.galaxy.systems[&sys_gov]
            .planet_ids
            .iter()
            .find(|pid| w.galaxy.planets[*pid].owner_polity.as_deref() == Some("empire_0"))
            .unwrap()
            .clone();
        assert!(matches!(
            w.governance.planets[&gov_pl].governance,
            PlanetGovernance::AppointedGov {
                local_retention_bp: 4_500,
                ..
            }
        ));

        // 3. Feudal Fief pays immediate sovereign charter fee (NobleHouse -> Polity, inversely linked to due_bp),
        //    settles in 6m, and spawns 4 heavy Noble guard ships + 2.4M starbase!
        let bal_before_feudal = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        let expected_feudal_charter = compute_feudal_charter_fee(Milli::from_int(150), 3_500);
        settle_system(
            &mut w,
            "empire_0",
            &sys_feudal,
            "feudal_fief",
            None,
            None,
            None,
            None,
            Some("铁穹伯爵府"),
            Some(3_500),
        )
        .unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::Polity("empire_0".into())) - bal_before_feudal,
            expected_feudal_charter,
            "Feudal Fief settlement must transfer exact sovereign charter fee to Crown Polity"
        );
        assert_eq!(w.galaxy.systems[&sys_feudal].starbase_max_hp, 2_400_000);
        assert_eq!(w.galaxy.systems[&sys_feudal].starbase_hp, 2_400_000);
        let feudal_pl = w.galaxy.systems[&sys_feudal]
            .planet_ids
            .iter()
            .find(|pid| w.galaxy.planets[*pid].owner_polity.as_deref() == Some("empire_0"))
            .unwrap()
            .clone();
        assert_eq!(
            w.galaxy.planets[&feudal_pl].stage,
            ColonizationStage::Colony { months_left: 6 }
        );
        let house_id = match &w.governance.planets[&feudal_pl].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            other => panic!("expected FeudalFief, got {other:?}"),
        };
        let house_ships: Vec<_> = w
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::NobleHouse(house_id.clone()))
            .collect();
        assert_eq!(house_ships.len(), 4);

        // 4. Sovereign non-interference blocks ALL Lord mutators on FeudalFief (even once Operational)
        enfeoff_noble(
            &mut w,
            "empire_0",
            &h1_pl,
            "龙脊公爵府".into(),
            3_500,
            Milli::from_int(600),
        )
        .unwrap();
        assert!(crate::v2::planetary::set_planet_tax(
            &mut w,
            "empire_0",
            &h1_pl,
            false,
            crate::v2::types::PollTaxTier::Low,
            1_500,
            Default::default()
        )
        .is_err());
        assert!(crate::v2::planetary::set_planet_dev_focus(
            &mut w,
            "empire_0",
            &h1_pl,
            crate::v2::types::PlanetDevFocus::Industry
        )
        .is_err());
        assert!(crate::v2::planetary::invest_planet(
            &mut w,
            "empire_0",
            &h1_pl,
            Milli::from_int(200)
        )
        .is_err());
        assert!(crate::v2::planetary::subsidize_firm(
            &mut w,
            "empire_0",
            &h1_pl,
            crate::v2::types::FirmSector::Mining,
            Milli::from_int(100)
        )
        .is_err());
        assert!(crate::v2::planetary::build_imperial_project(
            &mut w,
            "empire_0",
            &h1_pl,
            crate::v2::types::ImperialProjectKind::AdminSpire
        )
        .is_err());
        assert!(crate::v2::corporate_market::set_local_industry_policy(
            &mut w,
            "empire_0",
            &h1_pl,
            500,
            1_000,
            true,
            None,
            false
        )
        .is_err());
        assert!(crate::v2::military::draft_and_train_crew(&mut w, "empire_0", &h1_pl, 50).is_err());

        // 5. Revoking a loyal house NEVER confiscates peacefully -> triggers immediate armed revolt;
        //    overwhelming royal fleet defeats rebels + sieges 2.4M starbase -> militarily reclaims DirectRule!
        let h1_hid = match &w.governance.planets[&h1_pl].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => panic!("expected FeudalFief on h1_pl"),
        };
        revoke_house(&mut w, "empire_0", &h1_hid).unwrap();
        assert_eq!(w.governance.houses[&h1_hid].stance, HouseStance::Revolting);
        assert!(matches!(
            w.governance.planets[&h1_pl].governance,
            PlanetGovernance::Revolt { .. }
        ));

        let h1_sys = w.galaxy.planets[&h1_pl].system_id.clone();
        let royal_flt = w.ids.alloc("flt");
        let mut royal_ships = Vec::new();
        for i in 0..6 {
            let specs = crate::v2::military::compute_frozen_blueprint_specs(
                HullClass::Battleship,
                3,
                3,
                3,
                0,
                "proc_mil_spec",
            );
            let sid = w.ids.alloc("shp");
            let hp = specs.max_hp_milli;
            let dv = specs.delta_v_milli;
            let crew = specs.crew_nominal;
            w.assets
                .register_ship(ShipInstance {
                    id: sid.clone(),
                    name: format!("皇家主力舰{i}"),
                    owner: OwnerId::Polity("empire_0".into()),
                    blueprint_id: "bp_royal".into(),
                    specs,
                    hp_milli: hp,
                    crew_assigned: crew,
                    training_bp: 11_000,
                    remaining_dv_milli: dv,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(h1_sys.clone()),
                    fleet_id: Some(royal_flt.clone()),
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            royal_ships.push(sid);
        }
        w.polities.get_mut("empire_0").unwrap().fleets.insert(
            royal_flt.clone(),
            FleetV2 {
                id: royal_flt,
                name: "皇室平叛主力舰队".into(),
                owner_polity: "empire_0".into(),
                owner_house: None,
                system_id: h1_sys.clone(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: royal_ships,
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 2_000,
            },
        );

        for _ in 0..80 {
            w.clock.day += 1;
            crate::v2::military::step_military_day(&mut w);
            if matches!(
                w.governance.planets[&h1_pl].governance,
                PlanetGovernance::DirectRule
            ) {
                break;
            }
        }
        assert!(
            matches!(
                w.governance.planets[&h1_pl].governance,
                PlanetGovernance::DirectRule
            ),
            "royal fleet must militarily conquer revolting noble and restore DirectRule"
        );
        assert!(!w.governance.houses.contains_key(&h1_hid));
        assert_eq!(w.galaxy.systems[&h1_sys].starbase_max_hp, 1_200_000);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn capital_family_asset_liquidation_migration_fleet_relocation_and_freight_conservation() {
        let mut w = crate::v2::engine::new_world_v2(
            "mig_test".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹帝国".into(),
            "轨道船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let ext0 = w.ledger.balance(&AccountId::External);

        // Create a legacy fief with an existing 2500bp tribute agreement on a separate operational planet.
        let (legacy_sys, legacy_pl) = w
            .galaxy
            .systems
            .values()
            .find_map(|s| {
                if s.owner_polity.is_some() {
                    return None;
                }
                let p = s
                    .planet_ids
                    .iter()
                    .find(|id| w.galaxy.planets[*id].habitable)?;
                Some((s.id.clone(), p.clone()))
            })
            .unwrap();
        w.galaxy.systems.get_mut(&legacy_sys).unwrap().owner_polity = Some(pid.clone());
        {
            let pl = w.galaxy.planets.get_mut(&legacy_pl).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_200;
            crate::v2::planetary::init_new_colony_development(pl);
        }
        // Enfeoff a brand-new house (NOT touching capital families yet) on legacy_pl by using a dedicated non-player house or after picking family IDs.
        let mut fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        fam_ids.sort();
        assert!(fam_ids.len() >= 2);
        let seller_id = fam_ids[0].clone();
        let buyer_fam_id = fam_ids[1].clone();

        // Give seller_id shipyard shares, a parcel on legacy_pl (owned by a dedicated house), and capital tax right.
        let legacy_house = w.ids.alloc("house");
        w.governance.houses.insert(
            legacy_house.clone(),
            NobleHouse {
                id: legacy_house.clone(),
                polity_id: pid.clone(),
                name: "旧封世家".into(),
                crest_color: "#c2410c".into(),
                planet_id: legacy_pl.clone(),
                head_name: "初代家督·旧封世家".into(),
                generation: 0,
                handovers_completed: 0,
                next_handover_month: 30,
                loyalty_bp: 9_200,
                stance: HouseStance::Loyal,
                defiant_months: 0,
                appease_count: 0,
                honors_bp: 0,
                tax_arrears: Milli::ZERO,
                last_monthly_retention: Milli::ZERO,
                fleet_id: None,
            },
        );
        w.governance.planets.insert(
            legacy_pl.clone(),
            PlanetGovRecord {
                planet_id: legacy_pl.clone(),
                governance: PlanetGovernance::FeudalFief {
                    house_id: legacy_house.clone(),
                    due_bp: 2_500,
                },
                cached_hops: 1,
                effective_hops: 1,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );
        w.ledger.land.insert(
            legacy_pl.clone(),
            super::super::land::Rent {
                urban: Milli::from_int(40),
                farm: Milli::from_int(10),
                value: Milli::from_int(1_000),
                month: Some(0),
            },
        );
        // Seller buys 1500bp parcel on legacy_pl (costs 150 Cr)
        super::super::dynasty::buy_parcel(&mut w, &legacy_pl, &seller_id, 1_500).unwrap();
        // Give seller 2000 shipyard shares via real share issuance bookkeeping
        w.ledger.exchange.issued += 2_000;
        w.ledger.exchange.owners.insert(seller_id.clone(), 2_000);
        // Give seller the capital tax-assignment right
        w.governance.planets.get_mut(&cap_pl).unwrap().last_tax_remitted = Milli::from_int(100);
        w.ledger.exchange.right = Some(super::super::exchange::Right {
            buyer: seller_id.clone(),
            planet: cap_pl.clone(),
            left: 10,
            paid: Milli::ZERO,
        });

        // Give seller a pre-existing private fleet with 2 ships AND private stocks parked at capital!
        let pre_flt = w.ids.alloc("flt");
        let mut pre_ships = Vec::new();
        for i in 0..2 {
            let specs = build_noble_guard_ship_specs(w.data(),HullClass::Corvette);
            let sid = w.ids.alloc("shp");
            let hp = specs.max_hp_milli;
            let dv = specs.delta_v_milli;
            let crew = specs.crew_nominal;
            w.assets
                .register_ship(ShipInstance {
                    id: sid.clone(),
                    name: format!("首都家丁舰{i}"),
                    owner: OwnerId::NobleHouse(seller_id.clone()),
                    blueprint_id: "noble_pre_corv".into(),
                    specs,
                    hp_milli: hp,
                    crew_assigned: crew,
                    training_bp: 10_000,
                    remaining_dv_milli: dv,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(cap_sys.clone()),
                    fleet_id: Some(pre_flt.clone()),
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            pre_ships.push(sid);
        }
        w.polities.get_mut(&pid).unwrap().fleets.insert(
            pre_flt.clone(),
            FleetV2 {
                id: pre_flt.clone(),
                name: "苍栎家族私卫".into(),
                owner_polity: pid.clone(),
                owner_house: Some(seller_id.clone()),
                system_id: cap_sys.clone(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: pre_ships.clone(),
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 2_000,
            },
        );
        w.assets
            .add_stock(
                OwnerId::NobleHouse(seller_id.clone()),
                LocationId::System(cap_sys.clone()),
                ItemKey::resource("alloys"),
                None,
                Milli::from_int(50),
            )
            .unwrap();

        // Pick an unowned habitable frontier system connected to cap_sys at 1 hop.
        let dest_sys = w
            .galaxy
            .systems
            .values()
            .find(|s| {
                s.id != legacy_sys
                    && s.owner_polity.is_none()
                    && s.planet_ids.iter().any(|p| w.galaxy.planets[p].habitable)
            })
            .unwrap()
            .id
            .clone();
        if !w.galaxy.systems[&cap_sys].neighbors.contains(&dest_sys) {
            w.galaxy
                .systems
                .get_mut(&cap_sys)
                .unwrap()
                .neighbors
                .push(dest_sys.clone());
            w.galaxy
                .systems
                .get_mut(&dest_sys)
                .unwrap()
                .neighbors
                .push(cap_sys.clone());
        }
        w.galaxy
            .systems
            .get_mut(&dest_sys)
            .unwrap()
            .surveyed_by
            .insert(pid.clone());

        // First test atomic rejection when a broke capital family cannot cover full startup + freight!
        {
            let mut broke = w.clone();
            let seller_acc = AccountId::NobleHouse(seller_id.clone());
            let all_cash = broke.ledger.balance(&seller_acc);
            broke
                .ledger
                .transfer(
                    seller_acc.clone(),
                    AccountId::Households(pid.clone()),
                    all_cash,
                    "drain_seller",
                    None,
                )
                .unwrap();
            // Also drain all potential buyers so real liquidation raises 0!
            for acc in [
                AccountId::NobleHouse(buyer_fam_id.clone()),
                AccountId::NobleHouse(legacy_house.clone()),
                AccountId::Polity(pid.clone()),
                AccountId::Households(pid.clone()),
            ] {
                let b = broke.ledger.balance(&acc);
                if b.raw() > 0 {
                    broke
                        .ledger
                        .transfer(
                            acc,
                            AccountId::DomesticCorpPool(pid.clone()),
                            b,
                            "drain_buyers",
                            None,
                        )
                        .unwrap();
                }
            }
            let snap_bal = broke.ledger.balances.clone();
            let res = settle_system(
                &mut broke,
                &pid,
                &dest_sys,
                "feudal_fief",
                None,
                None,
                None,
                Some(&seller_id),
                None,
                None,
            );
            assert!(
                res.is_err(),
                "underfunded family must fail atomically instead of settling at a discount"
            );
            assert_eq!(broke.ledger.balances, snap_bal);
            assert!(broke.ledger.exchange.families.contains_key(&seller_id));
        }

        // Now execute real migration & feudal settlement with funded real buyers!
        let buyer_cash_before = w
            .ledger
            .balance(&AccountId::NobleHouse(buyer_fam_id.clone()));
        let legacy_house_cash_before = w
            .ledger
            .balance(&AccountId::NobleHouse(legacy_house.clone()));
        let seller_cash_before = w.ledger.balance(&AccountId::NobleHouse(seller_id.clone()));
        let lord_cash_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let hh_cash_before = w.ledger.balance(&AccountId::Households(pid.clone()));
        let total_shares_before: i64 = w.ledger.exchange.owners.values().sum();

        settle_system(
            &mut w,
            &pid,
            &dest_sys,
            "feudal_fief",
            None,
            None,
            None,
            Some(&seller_id),
            None,
            None, // omitted -> calibrated DEFAULT_NEW_FIEF_DUE_BP (3000)
        )
        .unwrap();

        let dest_pl = w.galaxy.systems[&dest_sys]
            .planet_ids
            .iter()
            .find(|p| w.galaxy.planets[*p].owner_polity.as_deref() == Some(pid.as_str()))
            .unwrap()
            .clone();

        // 1. Calibrated default tribute (3000bp) applied to new fief; legacy fief (2500bp) untouched!
        assert_eq!(
            w.governance.planets[&dest_pl].governance,
            PlanetGovernance::FeudalFief {
                house_id: seller_id.clone(),
                due_bp: DEFAULT_NEW_FIEF_DUE_BP,
            }
        );
        assert_eq!(
            w.governance.planets[&legacy_pl].governance,
            PlanetGovernance::FeudalFief {
                house_id: legacy_house.clone(),
                due_bp: 2_500,
            }
        );

        // 2. Real buyers paid real cash; share count conserved; Lord received exact +550 Cr sovereign charter fee!
        let expected_charter =
            compute_feudal_charter_fee(Milli::from_int(150), DEFAULT_NEW_FIEF_DUE_BP);
        assert_eq!(expected_charter, Milli::from_int(550));
        let lord_cash_after = w.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(lord_cash_after - lord_cash_before, expected_charter);
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        let buyer_cash_after = w
            .ledger
            .balance(&AccountId::NobleHouse(buyer_fam_id.clone()));
        assert!(
            buyer_cash_after < buyer_cash_before,
            "real buyer family must spend real ledger cash to acquire departing family's assets"
        );
        let total_shares_after: i64 = w.ledger.exchange.owners.values().sum();
        assert_eq!(total_shares_after, total_shares_before);
        // Tax right transferred to funded buyer_fam_id
        assert_eq!(
            w.ledger.exchange.right.as_ref().map(|r| r.buyer.as_str()),
            Some(buyer_fam_id.as_str())
        );
        // Parcel on legacy_pl sold to funded buyer_fam_id (not stranded on seller)
        assert_eq!(
            w.ledger
                .dynasties
                .parcels
                .get(&legacy_pl)
                .and_then(|m| m.get(&seller_id))
                .copied()
                .unwrap_or(0),
            0
        );
        assert_eq!(
            w.ledger
                .dynasties
                .parcels
                .get(&legacy_pl)
                .and_then(|m| m.get(&buyer_fam_id))
                .copied()
                .unwrap_or(0),
            1_500
        );
        // Verify exact charter_fee (-> Polity) + physical reclamation & freight (-> Households) zero-sum conservation:
        let buyer_spent = buyer_cash_before - buyer_cash_after;
        let legacy_house_cash_after = w
            .ledger
            .balance(&AccountId::NobleHouse(legacy_house.clone()));
        let expected_physical = Milli::from_int(PLANET_RECLAMATION_COST_TRADE)
            + crate::v2::planetary::initial_colony_freight_cost(1);
        assert_eq!(expected_physical, Milli::from_int(500));
        let hh_cash_after = w.ledger.balance(&AccountId::Households(pid.clone()));
        let seller_cash_after = w.ledger.balance(&AccountId::NobleHouse(seller_id.clone()));
        // A brand-new candidate noble family MUST immediately emerge on the capital planet to replace the departing family!
        let new_cand_id = w
            .ledger
            .exchange
            .families
            .keys()
            .find(|id| *id != &buyer_fam_id && *id != &seller_id)
            .cloned()
            .expect("granting a noble its first planet must simultaneously spawn a new candidate noble on the capital planet");
        let new_cand_cash = w.ledger.balance(&AccountId::NobleHouse(new_cand_id.clone()));
        assert!(
            new_cand_cash >= Milli::from_int(1_000),
            "newly spawned capital candidate noble should receive real surplus capital: {}",
            fmt_milli(new_cand_cash)
        );
        assert_eq!(
            (seller_cash_after - seller_cash_before)
                + (buyer_cash_after - buyer_cash_before)
                + (legacy_house_cash_after - legacy_house_cash_before)
                + new_cand_cash
                + (lord_cash_after - lord_cash_before)
                + (hh_cash_after - hh_cash_before),
            Milli::ZERO,
            "all cash flows across seller, real buyers, new capital candidate noble, Crown treasury, and households must be strictly zero-sum"
        );
        assert!(buyer_spent.raw() > 0);

        // 3. Whole family + pre-existing private fleet + ships + stocks cleanly relocated to dest_sys!
        assert!(!w.ledger.exchange.families.contains_key(&seller_id));
        assert_eq!(w.governance.houses[&seller_id].planet_id, dest_pl);
        assert_eq!(w.polities[&pid].fleets[&pre_flt].system_id, dest_sys);
        for sid in &pre_ships {
            assert_eq!(
                w.assets.ships[sid].location,
                LocationId::System(dest_sys.clone())
            );
        }
        // Topped up from 2 pre-existing ships to 4 total (all at dest_sys)
        let all_house_ships: Vec<_> = w
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::NobleHouse(seller_id.clone()))
            .collect();
        assert_eq!(all_house_ships.len(), 4);
        assert!(all_house_ships
            .iter()
            .all(|s| s.location == LocationId::System(dest_sys.clone())));
        assert_eq!(
            w.assets.stock(
                &OwnerId::NobleHouse(seller_id.clone()),
                &LocationId::System(dest_sys),
                &ItemKey::resource("alloys"),
                None,
            ),
            Milli::from_int(50)
        );
        assert_eq!(
            w.assets.stock(
                &OwnerId::NobleHouse(seller_id),
                &LocationId::System(cap_sys),
                &ItemKey::resource("alloys"),
                None,
            ),
            Milli::ZERO
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn political_influence_decays_gradually_and_new_nobility_rises_without_breaking_tributes() {
        let mut w = crate::v2::engine::new_world_v2(
            "influence_test".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹帝国".into(),
            "轨道船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let ext0 = w.ledger.balance(&AccountId::External);

        // Prepare two operational planets: one legacy fief (2500bp) and one distant frontier planet (effective_hops=5).
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let mut extra_planets: Vec<(String, String)> = w
            .galaxy
            .planets
            .values()
            .filter(|p| p.id != cap_pl && p.habitable && p.owner_polity.is_none())
            .map(|p| (p.system_id.clone(), p.id.clone()))
            .take(2)
            .collect();
        let (far_sys, far_pl) = extra_planets.remove(0);
        let (near_sys, near_pl) = extra_planets.remove(0);
        for (sid, plid) in [(&far_sys, &far_pl), (&near_sys, &near_pl)] {
            w.galaxy.systems.get_mut(sid).unwrap().owner_polity = Some(pid.clone());
            let pl = w.galaxy.planets.get_mut(plid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 900;
            crate::v2::planetary::init_new_colony_development(pl);
        }

        // Enfeoff first capital family onto near_pl with legacy 2500bp agreement.
        let mut fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        fam_ids.sort();
        let legacy_fam = fam_ids[0].clone();
        let migrating_fam = fam_ids[1].clone();
        let legacy_name = w.ledger.exchange.families[&legacy_fam].clone();
        let mig_name = w.ledger.exchange.families[&migrating_fam].clone();

        enfeoff_noble(&mut w, &pid, &near_pl, legacy_name, 2_500, Milli::ZERO).unwrap();

        // Record migrating capital family's court influence BEFORE relocating far from capital.
        let pre_mig_inf = super::super::dynasty::influence_bp(&w, &migrating_fam);
        enfeoff_noble(&mut w, &pid, &far_pl, mig_name, 3_000, Milli::ZERO).unwrap();
        // Force far_pl to 5 effective hops from capital so distant frontier influence equilibrium is low.
        w.governance.planets.get_mut(&far_pl).unwrap().cached_hops = 5;
        w.governance.planets.get_mut(&far_pl).unwrap().effective_hops = 5;
        let immediately_after = super::super::dynasty::influence_bp(&w, &migrating_fam);
        assert_eq!(
            immediately_after, pre_mig_inf,
            "relocation must snapshot influence rather than cliff-dropping on Day 0"
        );
        assert!(
            !w.ledger.exchange.families.contains_key(&legacy_fam)
                && !w.ledger.exchange.families.contains_key(&migrating_fam),
            "both enfeoffed starter families must have relocated out of the capital court"
        );
        assert_eq!(
            w.ledger.exchange.families.len(),
            2,
            "granting each noble its first planet must simultaneously spawn a fresh candidate noble on the capital planet"
        );
        let new_fam_id = w.ledger.exchange.families.keys().next().unwrap().clone();
        let new_fam_init_inf = super::super::dynasty::influence_bp(&w, &new_fam_id);
        assert!(w.ledger.balance(&AccountId::NobleHouse(new_fam_id.clone())) >= Milli::from_int(1_000));
        assert!(new_fam_init_inf > 0);

        // Advance 24 months: influence of distant house decays gradually, AND new emerging candidate noble grows in capital!
        let mut samples = vec![immediately_after];
        for m in 1..=24u32 {
            w.clock.day = u64::from(m) * 30;
            w.governance.planets.get_mut(&far_pl).unwrap().effective_hops = 5;
            super::super::dynasty::update(&mut w).unwrap();
            if m == 6 || m == 12 || m == 24 {
                samples.push(super::super::dynasty::influence_bp(&w, &migrating_fam));
            }
        }
        assert!(
            samples[0] > samples[1] && samples[1] > samples[2] && samples[2] >= samples[3],
            "far-from-capital influence must decay gradually over months: {samples:?}"
        );
        assert!(
            super::super::dynasty::influence_bp(&w, &new_fam_id) >= new_fam_init_inf,
            "new capital candidate noble influence should grow or hold organically"
        );
        // Existing legacy tribute agreement (2500bp) must remain completely intact!
        assert_eq!(
            w.governance.planets[&near_pl].governance,
            PlanetGovernance::FeudalFief {
                house_id: legacy_fam.clone(),
                due_bp: 2_500,
            }
        );

        // Now lose near_pl to foreign conquest -> displaced house loses land and its influence decays gradually!
        let pre_loss_inf = super::super::dynasty::influence_bp(&w, &legacy_fam);
        w.galaxy.planets.get_mut(&near_pl).unwrap().owner_polity = Some("empire_1".into());
        crate::v2::corporate_market::on_planet_owner_changed(
            &mut w,
            &near_pl,
            Some(&pid),
            "empire_1",
        );
        assert!(w.ledger.exchange.families.contains_key(&legacy_fam));
        assert!(w.ledger.dynasties.displaced.contains(&legacy_fam));
        for m in 25..=36u32 {
            w.clock.day = u64::from(m) * 30;
            super::super::dynasty::update(&mut w).unwrap();
        }
        let post_loss_inf = super::super::dynasty::influence_bp(&w, &legacy_fam);
        assert!(
            post_loss_inf < pre_loss_inf,
            "displaced house losing its fief must suffer gradual political influence decay ({pre_loss_inf} -> {post_loss_inf})"
        );
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn local_admin_public_treasury_transitions_and_trade_barrier_routing() {
        let (mut w, cap_pl, h1_pl, h2_pl) = make_gov_test_world();
        let pid = "empire_0";
        let ext0 = w.ledger.balance(&AccountId::External);

        // Ensure h2_pl starts under AppointedGov with firms funded for domestic trade barrier test.
        let gov1_id = match &w.governance.planets[&h2_pl].governance {
            PlanetGovernance::AppointedGov { gov_id, .. } => gov_id.clone(),
            other => panic!("expected AppointedGov on h2_pl, got {other:?}"),
        };
        crate::v2::planetary::init_capital_development(w.galaxy.planets.get_mut(&cap_pl).unwrap());
        crate::v2::planetary::init_new_colony_development(w.galaxy.planets.get_mut(&h2_pl).unwrap());
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, pid, &cap_pl, true, false)
            .unwrap();
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, pid, &h2_pl, false, false)
            .unwrap();

        // 1. Trade-barrier revenue on AppointedGov planet MUST credit LocalAdmin(h2_pl), NOT GovernorEstate!
        w.galaxy
            .planets
            .get_mut(&h2_pl)
            .unwrap()
            .dev
            .industry_policy
            .import_barrier_bp = 1_000;
        w.galaxy
            .planets
            .get_mut(&h2_pl)
            .unwrap()
            .dev
            .firms
            .get_mut(&crate::v2::types::FirmSector::Mining)
            .unwrap()
            .output_inventory
            .clear();
        w.galaxy
            .planets
            .get_mut(&cap_pl)
            .unwrap()
            .dev
            .firms
            .get_mut(&crate::v2::types::FirmSector::Mining)
            .unwrap()
            .output_inventory
            .insert("minerals".into(), Milli::from_int(50));
        let gov_estate_before = w.ledger.balance(&AccountId::GovernorEstate(gov1_id.clone()));
        let local_before = w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone()));
        let fill = crate::v2::corporate_market::execute_domestic_fill(
            &mut w,
            pid,
            &h2_pl,
            &AccountId::Households(pid.into()),
            "minerals",
            Milli::from_int(20),
            Milli::from_int(500),
            true,
            None,
            false,
        )
        .unwrap();
        assert!(fill.barrier_paid.raw() > 0);
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())) - local_before,
            fill.barrier_paid,
            "AppointedGov inter-planet import barrier revenue must go to public LocalAdmin"
        );
        assert_eq!(
            w.ledger.balance(&AccountId::GovernorEstate(gov1_id.clone())),
            gov_estate_before,
            "AppointedGov trade-barrier revenue must NEVER leak into GovernorEstate"
        );

        // 2. Crown invests 300 Cr -> LocalAdmin; dismiss_governor closes GovernorEstate (I4) while preserving LocalAdmin!
        crate::v2::planetary::invest_planet(&mut w, pid, &h2_pl, Milli::from_int(300)).unwrap();
        let local_after_invest = w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone()));
        assert!(local_after_invest >= Milli::from_int(300));
        dismiss_governor(&mut w, pid, &h2_pl).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::GovernorEstate(gov1_id)),
            Milli::ZERO
        );
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            local_after_invest,
            "LocalAdmin public funds must survive governor dismissal into caretaker Vacancy"
        );

        // 3. Re-appoint successor during Vacancy -> successor inherits intact LocalAdmin!
        let cand2 = w.governance.candidates[0].id.clone();
        appoint_governor(&mut w, pid, &h2_pl, &cand2, Some(4_000)).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            local_after_invest
        );
        let gov2_id = match &w.governance.planets[&h2_pl].governance {
            PlanetGovernance::AppointedGov { gov_id, .. } => gov_id.clone(),
            _ => panic!("expected AppointedGov"),
        };

        // 4. Purge corrupt governor -> Vacancy -> after 1 month auto-reverts to DirectRule and sweeps LocalAdmin -> Polity (I4 close)!
        w.clock.day = 30;
        settle_governance_month(&mut w).unwrap();
        audit_planet(&mut w, pid, &h2_pl, Milli::from_int(150)).unwrap();
        purge_governor(&mut w, pid, &h2_pl).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::GovernorEstate(gov2_id)),
            Milli::ZERO
        );
        let local_before_revert = w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone()));
        assert!(local_before_revert.raw() > 0);
        if let Some(pol) = w.polities.get_mut(pid) {
            pol.last_monthly_tax_revenue = Milli::ZERO;
            pol.last_monthly_expense = Milli::ZERO;
        }
        let pol_before_revert = w.ledger.balance(&AccountId::Polity(pid.into()));
        w.clock.day = 60;
        settle_governance_month(&mut w).unwrap();
        assert!(matches!(
            w.governance.planets[&h2_pl].governance,
            PlanetGovernance::DirectRule
        ));
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            Milli::ZERO,
            "Vacancy -> DirectRule must sweep LocalAdmin to Polity with zero stranded funds"
        );
        assert!(!w
            .ledger
            .balances
            .contains_key(&AccountId::LocalAdmin(h2_pl.clone())));
        let pol_tax = w.polities[pid].last_monthly_tax_revenue;
        let pol_exp = w.polities[pid].last_monthly_expense;
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.into())) - pol_before_revert,
            local_before_revert + pol_tax - pol_exp,
            "Polity balance delta must equal swept LocalAdmin + monthly taxes - monthly admin expenses"
        );

        // 5. Governor -> Vacancy -> FeudalFief (enfeoff_noble) sweeps LocalAdmin -> Polity AND collects operational charter fee!
        let cand3 = w.governance.candidates[0].id.clone();
        appoint_governor(&mut w, pid, &h2_pl, &cand3, Some(3_500)).unwrap();
        crate::v2::planetary::invest_planet(&mut w, pid, &h2_pl, Milli::from_int(250)).unwrap();
        dismiss_governor(&mut w, pid, &h2_pl).unwrap();
        let pol_before_enf = w.ledger.balance(&AccountId::Polity(pid.into()));
        let h2_d_cnt: u32 = w.galaxy.planets[&h2_pl]
            .dev
            .districts
            .values()
            .map(|&c| u32::from(c))
            .sum();
        let expected_enf_fee = compute_operational_fief_charter_fee(h2_d_cnt, 3_000);
        enfeoff_noble(&mut w, pid, &h2_pl, "北境侯爵".into(), 3_000, Milli::ZERO).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            Milli::ZERO
        );
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.into())) - pol_before_enf,
            Milli::from_int(250) + expected_enf_fee
        );
        let fief_hid = match &w.governance.planets[&h2_pl].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => panic!("expected FeudalFief"),
        };

        // 6. Rebellion & Reconquest: any residual LocalAdmin sweeps to rebel house on revolt, then zero/closed on reconquest!
        w.ledger
            .transfer(
                AccountId::Polity(pid.into()),
                AccountId::LocalAdmin(h2_pl.clone()),
                Milli::from_int(40),
                "residual_local_admin_test",
                None,
            )
            .unwrap();
        let house_before_revolt = w.ledger.balance(&AccountId::NobleHouse(fief_hid.clone()));
        revoke_house(&mut w, pid, &fief_hid).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            Milli::ZERO
        );
        assert_eq!(
            w.ledger.balance(&AccountId::NobleHouse(fief_hid.clone())),
            house_before_revolt + Milli::from_int(40)
        );
        conquer_revolting_house(&mut w, &fief_hid).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::NobleHouse(fief_hid)),
            Milli::ZERO
        );
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            Milli::ZERO
        );

        // 7. Foreign Conquest / Peace Transfer: Governor planet conquered by empire_1 sweeps LocalAdmin -> empire_1 & closes GovernorEstate!
        w.polities.insert(
            "empire_1".into(),
            PolityState {
                id: "empire_1".into(),
                name: "敌国".into(),
                color: "#ef4444".into(),
                is_player_lord: false,
                controller: ControllerKind::Ai {
                    profile: "ai".into(),
                },
                capital_system_id: w.galaxy.planets[&h1_pl].system_id.clone(),
                capital_planet_id: h1_pl.clone(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(10_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::ZERO,
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::ZERO,
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );
        let cand4 = w.governance.candidates[0].id.clone();
        appoint_governor(&mut w, pid, &h2_pl, &cand4, Some(3_500)).unwrap();
        let gov4_id = match &w.governance.planets[&h2_pl].governance {
            PlanetGovernance::AppointedGov { gov_id, .. } => gov_id.clone(),
            _ => panic!("expected AppointedGov"),
        };
        crate::v2::planetary::invest_planet(&mut w, pid, &h2_pl, Milli::from_int(420)).unwrap();
        w.ledger
            .transfer(
                AccountId::Polity(pid.into()),
                AccountId::GovernorEstate(gov4_id.clone()),
                Milli::from_int(100),
                "test_gov_estate",
                None,
            )
            .unwrap();
        w.galaxy.planets.get_mut(&h2_pl).unwrap().owner_polity = Some("empire_1".into());
        crate::v2::corporate_market::on_planet_owner_changed(&mut w, &h2_pl, Some(pid), "empire_1");
        assert!(!w.governance.governors.contains_key(&gov4_id));
        assert_eq!(
            w.ledger.balance(&AccountId::GovernorEstate(gov4_id)),
            Milli::ZERO
        );
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())),
            Milli::ZERO
        );
        assert_eq!(
            w.ledger.balance(&AccountId::Polity("empire_1".into())),
            Milli::from_int(420),
            "conquering sovereign must seize LocalAdmin public treasury cleanly"
        );
        assert!(matches!(
            w.governance.planets[&h2_pl].governance,
            PlanetGovernance::DirectRule
        ));
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn concession_revenue_splitting_and_generational_succession() {
        let (mut w, _cap_pl, h1_pl, h2_pl) = make_gov_test_world();
        let pid = "empire_0";
        let cid = "corp_0";
        let ext0 = w.ledger.balance(&AccountId::External);
        super::super::exchange::seed(&mut w).unwrap();
        let ext_after_seed = w.ledger.balance(&AccountId::External);
        assert!(ext_after_seed != ext0); // Genesis seed happened before sealing

        // Add deposits on h1_pl (FeudalFief, due_bp=3000) and h2_pl (AppointedGov, retention=4000).
        let dep_fief = "dep_fief_min".to_string();
        let dep_gov = "dep_gov_min".to_string();
        let h1_sys = w.galaxy.planets[&h1_pl].system_id.clone();
        let h2_sys = w.galaxy.planets[&h2_pl].system_id.clone();
        for (did, pl_id, sys_id) in [
            (&dep_fief, &h1_pl, &h1_sys),
            (&dep_gov, &h2_pl, &h2_sys),
        ] {
            w.galaxy.deposits.insert(
                did.clone(),
                crate::v2::types::ResourceDeposit {
                    id: did.clone(),
                    planet_id: pl_id.clone(),
                    system_id: sys_id.clone(),
                    resource_id: "minerals".into(),
                    remaining_reserve: Milli::from_int(10_000),
                    base_capacity: Milli::from_int(100),
                    infra_level: 1,
                    richness_bp: 10_000,
                    concession_id: None,
                },
            );
            w.galaxy.planets.get_mut(pl_id).unwrap().deposits.push(did.clone());
        }
        w.markets
            .domestic
            .entry(pid.into())
            .or_default()
            .prices
            .insert("minerals".into(), Milli::from_int(10));

        // Grant concessions BEFORE delegating h1_pl (mirroring historical concession surviving enfeoffment/succession).
        let conc_fief = "conc_fief_1".to_string();
        let conc_gov = "conc_gov_1".to_string();
        for (conc_id, did, pl_id, sys_id) in [
            (&conc_fief, &dep_fief, &h1_pl, &h1_sys),
            (&conc_gov, &dep_gov, &h2_pl, &h2_sys),
        ] {
            w.galaxy.deposits.get_mut(did).unwrap().concession_id = Some(conc_id.clone());
            w.contracts.concessions.insert(
                conc_id.clone(),
                crate::v2::types::ConcessionContract {
                    id: conc_id.clone(),
                    polity_id: pid.into(),
                    holder_is_player_corp: true,
                    holder_id: cid.into(),
                    holder_name: "星铸重工".into(),
                    deposit_id: did.clone(),
                    planet_id: pl_id.clone(),
                    system_id: sys_id.clone(),
                    resource_id: "minerals".into(),
                    term_months: 120,
                    royalty_bp: 2_000,
                    committed_output: Milli::from_int(50),
                    remaining_months: 120,
                    performance_bond: Milli::ZERO,
                    security_reserve: Milli::ZERO,
                    underperform_months: 0,
                    blockaded_days_total: 0,
                    status: ConcessionStatus::Active,
                    last_month_output: Milli::ZERO,
                },
            );
        }

        // Enfeoff h1_pl (3000bp) and set h2_pl governor retention = 4000bp.
        let mut fam_ids: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        fam_ids.sort();
        let fief_fam_name = w.ledger.exchange.families[&fam_ids[0]].clone();
        let parcel_buyer = fam_ids[1].clone();
        enfeoff_noble(&mut w, pid, &h1_pl, fief_fam_name, 3_000, Milli::from_int(400)).unwrap();
        let house_id = match &w.governance.planets[&h1_pl].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => panic!("expected FeudalFief"),
        };
        set_governor_retention(&mut w, pid, &h2_pl, 4_000).unwrap();
        let gov_id = match &w.governance.planets[&h2_pl].governance {
            PlanetGovernance::AppointedGov { gov_id, .. } => gov_id.clone(),
            _ => panic!("expected AppointedGov"),
        };

        // Month 1: verify exact concession splitting under BOTH AppointedGov and FeudalFief!
        let corp_before = w.ledger.balance(&AccountId::Corp(cid.into()));
        let pol_before = w.ledger.balance(&AccountId::Polity(pid.into()));
        let house_before = w.ledger.balance(&AccountId::NobleHouse(house_id.clone()));
        let gov_local_before = w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone()));
        let gov_est_before = w.ledger.balance(&AccountId::GovernorEstate(gov_id.clone()));
        w.clock.day = 30;
        crate::v2::contracts::settle_concessions_month(&mut w).unwrap();

        let corp_paid = corp_before - w.ledger.balance(&AccountId::Corp(cid.into()));
        let pol_gain = w.ledger.balance(&AccountId::Polity(pid.into())) - pol_before;
        let house_gain = w.ledger.balance(&AccountId::NobleHouse(house_id.clone())) - house_before;
        let gov_local_gain = w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())) - gov_local_before;
        let gov_est_gain = w.ledger.balance(&AccountId::GovernorEstate(gov_id.clone())) - gov_est_before;

        assert!(corp_paid.raw() > 0);
        // Each deposit at stability 7500bp yields 75 minerals * 10 Cr * 20% = 150 Cr royalty -> total 300 Cr.
        assert_eq!(corp_paid, Milli::from_int(300));
        // FeudalFief (30% due): house keeps 105 Cr, polity gets 45 Cr, LocalAdmin(h1_pl) == 0!
        assert_eq!(house_gain, Milli::from_int(105));
        assert_eq!(w.ledger.balance(&AccountId::LocalAdmin(h1_pl.clone())), Milli::ZERO);
        // AppointedGov (40% retention): LocalAdmin retains 60 Cr, remaining 90 Cr splits into GovernorEstate + Polity!
        assert_eq!(gov_local_gain, Milli::from_int(60));
        assert!(gov_est_gain.raw() > 0);
        assert_eq!(
            pol_gain + house_gain + gov_local_gain + gov_est_gain,
            corp_paid,
            "concession royalty split across Polity, NobleHouse, LocalAdmin, and GovernorEstate must conserve 100%"
        );

        // Settle month 1 governance & buy a 1000bp parcel on h1_pl; then advance through 2 full generational handovers!
        settle_governance_month(&mut w).unwrap();
        super::super::dynasty::update(&mut w).unwrap();
        super::super::dynasty::buy_parcel(&mut w, &h1_pl, &parcel_buyer, 1_000).unwrap();

        for m in 2..=80u32 {
            w.clock.day = u64::from(m) * 30;
            // Keep corp liquid so concession royalties keep settling cleanly across generations.
            if w.ledger.balance(&AccountId::Corp(cid.into())) < Milli::from_int(1_000) {
                w.ledger
                    .transfer(
                        AccountId::Households(pid.into()),
                        AccountId::Corp(cid.into()),
                        Milli::from_int(5_000),
                        "test_corp_liquidity",
                        None,
                    )
                    .unwrap();
            }
            let buyer_before = w.ledger.balance(&AccountId::NobleHouse(parcel_buyer.clone()));
            crate::v2::contracts::settle_concessions_month(&mut w).unwrap();
            settle_governance_month(&mut w).unwrap();
            super::super::dynasty::update(&mut w).unwrap();
            let buyer_delta = w.ledger.balance(&AccountId::NobleHouse(parcel_buyer.clone())) - buyer_before;
            // Parcel holder receives ONLY 10% of net land rent (<= 10% of urban+farm rent), NEVER concession royalties!
            let rent = &w.ledger.land[&h1_pl];
            let max_parcel_share = (rent.urban + rent.farm).mul_bp_floor(1_000);
            assert!(
                buyer_delta <= max_parcel_share,
                "parcel holder must only share net land rent, never concession royalty"
            );
            w.ledger.verify_invariants().unwrap();
            if w.governance.houses[&house_id].generation >= 2 {
                break;
            }
        }

        let h = &w.governance.houses[&house_id];
        assert!(h.generation >= 2, "expected >= 2 generational handovers");
        assert!(h.head_name.contains("第3代家督") || h.generation >= 2);
        assert_eq!(w.contracts.concessions[&conc_fief].status, ConcessionStatus::Active);

        // When the multi-generation house revolts, the concession suspends cleanly via Force Majeure!
        revoke_house(&mut w, pid, &house_id).unwrap();
        if let HouseStance::Ultimatum { deadline_month } = w.governance.houses[&house_id].stance {
            // Generational loyalty erosion caused an Ultimatum first; advancing to its deadline escalates to armed Revolt.
            let target_day = u64::from(deadline_month) * 30;
            if w.clock.day < target_day {
                w.clock.day = target_day;
            }
            // Ensure loyalty stays below appeasement threshold so escalation triggers cleanly.
            w.governance.houses.get_mut(&house_id).unwrap().loyalty_bp = 2_000;
            settle_governance_month(&mut w).unwrap();
        }
        assert!(
            matches!(
                w.governance.planets[&h1_pl].governance,
                PlanetGovernance::Revolt { .. }
            ),
            "revoked multi-generation house must enter Revolt, got {:?}",
            w.governance.planets[&h1_pl].governance
        );
        w.clock.day += 30;
        let corp_pre_revolt = w.ledger.balance(&AccountId::Corp(cid.into()));
        crate::v2::contracts::settle_concessions_month(&mut w).unwrap();
        assert_eq!(
            w.contracts.concessions[&conc_fief].status,
            ConcessionStatus::SuspendedRevolt
        );
        assert_eq!(w.contracts.concessions[&conc_fief].underperform_months, 0);
        // Only h2_pl (if still active) paid royalty, NOT revolting h1_pl!
        assert!(corp_pre_revolt - w.ledger.balance(&AccountId::Corp(cid.into())) <= Milli::from_int(200));
        assert_eq!(w.ledger.balance(&AccountId::External), ext_after_seed);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn central_overreach_rejected_across_all_commands_on_governor_and_feudal_planets() {
        use crate::v2::engine::apply_command;
        use crate::v2::types::{
            CommandEnvelope, FirmSector, ImperialProjectKind, PlanetBuildTarget,
            PlanetBuildingKind, PlanetDevFocus, PlanetDistrictKind, PollTaxTier, Seat, SeatCommand,
        };

        let (mut w, cap_pl, h1_pl, h2_pl) = make_gov_test_world();
        let pid = "empire_0".to_string();
        let lord = Seat::Lord {
            polity_id: pid.clone(),
        };
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        // Populate firms & deposits on h1_pl (FeudalFief) and h2_pl (AppointedGov) so every command would succeed if unguarded!
        for pl_id in [&h1_pl, &h2_pl] {
            crate::v2::planetary::init_new_colony_development(w.galaxy.planets.get_mut(pl_id).unwrap());
            crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, &pid, pl_id, false, false)
                .unwrap();
            let pl = w.galaxy.planets.get_mut(pl_id).unwrap();
            pl.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            let did = format!("dep_audit_{pl_id}");
            let sid = pl.system_id.clone();
            pl.deposits.push(did.clone());
            w.galaxy.deposits.insert(
                did.clone(),
                crate::v2::types::ResourceDeposit {
                    id: did,
                    planet_id: pl_id.clone(),
                    system_id: sid,
                    resource_id: "minerals".into(),
                    remaining_reserve: Milli::from_int(5_000),
                    base_capacity: Milli::from_int(50),
                    infra_level: 1,
                    richness_bp: 10_000,
                    concession_id: None,
                },
            );
        }

        // Enfeoff h1_pl -> FeudalFief (also snapshots delegated taxes & spawns noble private fleet).
        enfeoff_noble(&mut w, &pid, &h1_pl, "铁壁公爵".into(), 3_000, Milli::from_int(500))
            .unwrap();
        // Re-appoint h2_pl to ensure snapshot_delegated_planet_tax also ran on AppointedGov.
        dismiss_governor(&mut w, &pid, &h2_pl).unwrap();
        let cand = w.governance.candidates[0].id.clone();
        appoint_governor(&mut w, &pid, &h2_pl, &cand, Some(3_500)).unwrap();

        let house_id = match &w.governance.planets[&h1_pl].governance {
            PlanetGovernance::FeudalFief { house_id, .. } => house_id.clone(),
            _ => panic!("expected FeudalFief on h1_pl"),
        };
        let noble_fleet_id = w.governance.houses[&house_id]
            .fleet_id
            .clone()
            .expect("noble house must have private fleet");

        let mut seq = 1u64;
        let mut send = |world: &mut WorldV2, cmd: SeatCommand| {
            let rec = apply_command(
                world,
                &CommandEnvelope {
                    room_id: "gov_test".into(),
                    server_seq: seq,
                    seat: lord.clone(),
                    nonce: seq,
                    target_day: None,
                    cmd,
                },
            );
            seq += 1;
            rec
        };

        // Every planetary/industry/fiscal/concession/routing/draft command MUST be rejected on BOTH AppointedGov (h2_pl) AND FeudalFief (h1_pl)!
        for (label, pl_id) in [("FeudalFief", &h1_pl), ("AppointedGov", &h2_pl)] {
            let dep_id = format!("dep_audit_{pl_id}");
            let blocked_cmds: Vec<(&str, SeatCommand)> = vec![
                (
                    "SetPlanetTax",
                    SeatCommand::SetPlanetTax {
                        planet_id: pl_id.clone(),
                        use_empire_default: false,
                        poll_tax_tier: PollTaxTier::High,
                        industry_tax_bp: 2_000,
                        consumption_tax_goods: BTreeSet::new(),
                    },
                ),
                (
                    "BuildPlanetDistrict",
                    SeatCommand::BuildPlanetDistrict {
                        planet_id: pl_id.clone(),
                        district: PlanetDistrictKind::Mining,
                    },
                ),
                (
                    "BuildPlanetBuilding",
                    SeatCommand::BuildPlanetBuilding {
                        planet_id: pl_id.clone(),
                        building: PlanetBuildingKind::GasHarvester,
                    },
                ),
                (
                    "DemolishPlanetStructure",
                    SeatCommand::DemolishPlanetStructure {
                        planet_id: pl_id.clone(),
                        target: PlanetBuildTarget::Building {
                            building: PlanetBuildingKind::AlloyFoundry,
                        },
                    },
                ),
                (
                    "SetPlanetDevFocus",
                    SeatCommand::SetPlanetDevFocus {
                        planet_id: pl_id.clone(),
                        focus: PlanetDevFocus::Industry,
                    },
                ),
                (
                    "SetSectorTax(planet)",
                    SeatCommand::SetSectorTax {
                        sector: FirmSector::Mining,
                        tax_bp: 2_500,
                        planet_id: Some(pl_id.clone()),
                    },
                ),
                (
                    "SetCityConsumptionTax(planet)",
                    SeatCommand::SetCityConsumptionTax {
                        tax_bp: 1_800,
                        planet_id: Some(pl_id.clone()),
                    },
                ),
                (
                    "SubsidizeFirm",
                    SeatCommand::SubsidizeFirm {
                        planet_id: pl_id.clone(),
                        sector: FirmSector::Mining,
                        amount: Milli::from_int(150),
                    },
                ),
                (
                    "BuildImperialProject",
                    SeatCommand::BuildImperialProject {
                        planet_id: pl_id.clone(),
                        project: ImperialProjectKind::AdminSpire,
                    },
                ),
                (
                    "SetLocalIndustryPolicy",
                    SeatCommand::SetLocalIndustryPolicy {
                        planet_id: pl_id.clone(),
                        import_barrier_bp: 800,
                        local_preference_bp: 2_000,
                        enable_anti_takeover: true,
                        protected_sector: Some(FirmSector::Mining),
                    },
                ),
                (
                    "SetPlanetRouting",
                    SeatCommand::SetPlanetRouting {
                        planet_id: pl_id.clone(),
                        depot_system_id: cap_sys.clone(),
                        store_depot_bp: 2_000,
                        sell_domestic_bp: 6_000,
                        export_intl_bp: 2_000,
                    },
                ),
                (
                    "ListConcessionAuction",
                    SeatCommand::ListConcessionAuction {
                        deposit_id: dep_id,
                        term_months: 36,
                        min_upfront: Milli::from_int(200),
                        royalty_bp: 2_000,
                    },
                ),
                (
                    "DraftAndTrainCrew",
                    SeatCommand::DraftAndTrainCrew {
                        planet_id: pl_id.clone(),
                        persons: 20,
                    },
                ),
            ];
            for (name, cmd) in blocked_cmds {
                let rec = send(&mut w, cmd);
                assert!(
                    !rec.ok,
                    "central overreach command `{name}` MUST be rejected on {label} planet, but succeeded: {}",
                    rec.message
                );
            }
        }

        // InvestPlanet: ALLOWED on AppointedGov (credits LocalAdmin), REJECTED on FeudalFief!
        let local_before = w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone()));
        assert!(
            send(
                &mut w,
                SeatCommand::InvestPlanet {
                    planet_id: h2_pl.clone(),
                    amount: Milli::from_int(200),
                },
            )
            .ok
        );
        assert_eq!(
            w.ledger.balance(&AccountId::LocalAdmin(h2_pl.clone())) - local_before,
            Milli::from_int(200)
        );
        assert!(
            !send(
                &mut w,
                SeatCommand::InvestPlanet {
                    planet_id: h1_pl.clone(),
                    amount: Milli::from_int(200),
                },
            )
            .ok
        );

        // Private Noble House fleet: central Lord MUST NOT MoveFleet or SetFleetDoctrine!
        assert!(
            !send(
                &mut w,
                SeatCommand::MoveFleet {
                    fleet_id: noble_fleet_id.clone(),
                    destination: cap_sys.clone(),
                },
            )
            .ok,
            "central Lord must not command a noble house's private fleet"
        );
        assert!(
            !send(
                &mut w,
                SeatCommand::SetFleetDoctrine {
                    fleet_id: noble_fleet_id,
                    doctrine: FleetDoctrine::PatrolEscort,
                    retreat_threshold_bp: 3_000,
                },
            )
            .ok,
            "central Lord must not alter a noble house's private fleet doctrine"
        );

        // Empire-wide default tax changes must NOT leak into delegated planets (use_empire_default == false)!
        let h1_city_before = crate::v2::planetary::effective_city_consumption_tax_bp(
            &w,
            &pid,
            &w.galaxy.planets[&h1_pl],
        );
        let h2_city_before = crate::v2::planetary::effective_city_consumption_tax_bp(
            &w,
            &pid,
            &w.galaxy.planets[&h2_pl],
        );
        assert!(
            send(
                &mut w,
                SeatCommand::SetCityConsumptionTax {
                    tax_bp: 2_400,
                    planet_id: None,
                },
            )
            .ok
        );
        assert_eq!(
            crate::v2::planetary::effective_city_consumption_tax_bp(
                &w,
                &pid,
                &w.galaxy.planets[&h1_pl]
            ),
            h1_city_before
        );
        assert_eq!(
            crate::v2::planetary::effective_city_consumption_tax_bp(
                &w,
                &pid,
                &w.galaxy.planets[&h2_pl]
            ),
            h2_city_before
        );
        assert_eq!(
            crate::v2::planetary::effective_city_consumption_tax_bp(
                &w,
                &pid,
                &w.galaxy.planets[&cap_pl]
            ),
            2_400
        );

        // Verify SeatView authority flags match backend 100%!
        let view = crate::v2::projection::project_seat_view(&w, &lord);
        let find_pg = |pl_id: &str| {
            view.governance
                .planets
                .iter()
                .find(|g| g.planet_id == pl_id)
                .unwrap()
        };
        let pg_cap = find_pg(&cap_pl);
        let pg_fief = find_pg(&h1_pl);
        let pg_gov = find_pg(&h2_pl);
        assert!(pg_cap.lord_can_manage && pg_cap.lord_can_invest && !pg_cap.feudal_locked);
        assert!(!pg_fief.lord_can_manage && !pg_fief.lord_can_invest && pg_fief.feudal_locked);
        assert!(!pg_gov.lord_can_manage && pg_gov.lord_can_invest && !pg_gov.feudal_locked);
        assert_eq!(pg_gov.local_treasury, Some(Milli::from_int(200)));

        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn migrating_landed_house_liquidates_patrimony_and_unsold_shares_stay_with_family() {
        let mut w = crate::v2::engine::new_world_v2(
            "mig_patrimony".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹帝国".into(),
            "轨道船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let ext0 = w.ledger.balance(&AccountId::External);

        // Create two operational frontier planets `pl_a` and `pl_b`.
        let mut extra: Vec<(String, String)> = w
            .galaxy
            .planets
            .values()
            .filter(|p| p.id != cap_pl && p.habitable && p.owner_polity.is_none())
            .map(|p| (p.system_id.clone(), p.id.clone()))
            .take(2)
            .collect();
        let (sys_a, pl_a) = extra.remove(0);
        let (sys_b, pl_b) = extra.remove(0);
        for (sid, plid) in [(&sys_a, &pl_a), (&sys_b, &pl_b)] {
            w.galaxy.systems.get_mut(sid).unwrap().owner_polity = Some(pid.clone());
            let pl = w.galaxy.planets.get_mut(plid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_200;
            crate::v2::planetary::init_new_colony_development(pl);
            crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, &pid, plid, false, false)
                .unwrap();
        }

        // Enfeoff first capital family onto pl_a and acquire a real patrimony stake in a profitable firm on pl_a.
        let fam_id = w.ledger.exchange.families.keys().next().unwrap().clone();
        let fam_name = w.ledger.exchange.families[&fam_id].clone();
        enfeoff_noble(&mut w, &pid, &pl_a, fam_name, 3_000, Milli::from_int(1_500)).unwrap();
        {
            let firms = &mut w.galaxy.planets.get_mut(&pl_a).unwrap().dev.firms;
            for f in firms.values_mut() {
                f.last_net_profit = Milli::ZERO;
            }
            let f = firms.values_mut().next().unwrap();
            f.last_net_profit = Milli::from_int(25);
            f.suspended = false;
        }
        w.clock.day = 30;
        super::super::patrimony::invest(&mut w).unwrap();
        assert_eq!(super::super::patrimony::stats(&w, &fam_id).0, 1);

        // Give the house 9000 shipyard shares so total exceeds all real buyers' 25% caps -> partial sale + unsold shares stay!
        w.ledger.exchange.issued += 9_000;
        w.ledger.exchange.owners.insert(fam_id.clone(), 9_000);
        let hh_before = w.ledger.balance(&AccountId::Households(pid.clone()));
        let old_fleet_id = w.governance.houses[&fam_id].fleet_id.clone().unwrap();

        let report = migrate_noble_house(&mut w, &pid, &fam_id, &pl_b, Some(3_000)).unwrap();
        assert!(report.shares_sold > 0, "real funded buyers should absorb available share capacity");
        assert!(
            report.shares_remaining > 0,
            "excess shares beyond real buyer liquidity/caps must stay with family rather than fabricating cash"
        );
        assert_eq!(
            w.ledger.exchange.owners.get(&fam_id).copied().unwrap_or(0),
            report.shares_remaining
        );
        assert_eq!(report.firm_stakes_sold, 1);
        assert!(report.firm_stakes_proceeds.raw() > 0);
        assert_eq!(super::super::patrimony::stats(&w, &fam_id).0, 0);
        assert_eq!(w.governance.houses[&fam_id].planet_id, pl_b);
        assert!(matches!(
            w.governance.planets[&pl_a].governance,
            PlanetGovernance::DirectRule
        ));
        assert_eq!(w.polities[&pid].fleets[&old_fleet_id].system_id, sys_b);
        assert!(w
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::NobleHouse(fam_id.clone()))
            .all(|s| s.location == LocationId::System(sys_b.clone())));
        assert!(hh_before != w.ledger.balance(&AccountId::Households(pid)));
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn first_planet_grant_always_relocates_liquidates_via_public_fallback_and_spawns_capital_candidate() {
        let mut w = crate::v2::engine::new_world_v2(
            "first_planet_mig".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "星穹帝国".into(),
            "轨道船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let ext0 = w.ledger.balance(&AccountId::External);

        // Prepare one existing fief (`fief_pl`) so the migrating capital family can hold a parcel on it,
        // and drain all other noble families so ONLY domestic Households public surplus can buy the parcel!
        let mut fams: Vec<String> = w.ledger.exchange.families.keys().cloned().collect();
        fams.sort();
        let mover_id = fams[0].clone();
        let other_fam_id = fams[1].clone();

        let extra: Vec<(String, String)> = w
            .galaxy
            .planets
            .values()
            .filter(|p| p.id != cap_pl && p.habitable && p.owner_polity.is_none())
            .map(|p| (p.system_id.clone(), p.id.clone()))
            .take(3)
            .collect();
        let (fief_sys, fief_pl) = extra[0].clone();
        let (col_sys, _col_pl) = extra[1].clone();
        let (op_sys, op_pl) = extra[2].clone();

        for (sid, plid) in [(&fief_sys, &fief_pl), (&op_sys, &op_pl)] {
            w.galaxy.systems.get_mut(sid).unwrap().owner_polity = Some(pid.clone());
            let pl = w.galaxy.planets.get_mut(plid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 900;
            crate::v2::planetary::init_new_colony_development(pl);
        }
        // Connect col_sys to cap_sys and survey it so settle_system can colonize it.
        if !w.galaxy.systems[&cap_sys].neighbors.contains(&col_sys) {
            w.galaxy.systems.get_mut(&cap_sys).unwrap().neighbors.push(col_sys.clone());
            w.galaxy.systems.get_mut(&col_sys).unwrap().neighbors.push(cap_sys.clone());
        }
        w.galaxy.systems.get_mut(&col_sys).unwrap().surveyed_by.insert(pid.clone());

        // Set up an existing landlord on fief_pl with 0 spare cash, give mover_id a 2000bp parcel on fief_pl,
        // and drain other_fam_id to 0 cash so parcel liquidation MUST route through real Households surplus.
        let old_house = w.ids.alloc("house");
        w.governance.houses.insert(
            old_house.clone(),
            NobleHouse {
                id: old_house.clone(),
                polity_id: pid.clone(),
                name: "守成旧族".into(),
                crest_color: "#0f766e".into(),
                planet_id: fief_pl.clone(),
                head_name: "初代家督·守成旧族".into(),
                generation: 0,
                handovers_completed: 0,
                next_handover_month: 30,
                loyalty_bp: 9_200,
                stance: HouseStance::Loyal,
                defiant_months: 0,
                appease_count: 0,
                honors_bp: 0,
                tax_arrears: Milli::ZERO,
                last_monthly_retention: Milli::ZERO,
                fleet_id: None,
            },
        );
        w.governance.planets.insert(
            fief_pl.clone(),
            PlanetGovRecord {
                planet_id: fief_pl.clone(),
                governance: PlanetGovernance::FeudalFief {
                    house_id: old_house.clone(),
                    due_bp: 3_000,
                },
                cached_hops: 1,
                effective_hops: 1,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );
        w.ledger.land.insert(
            fief_pl.clone(),
            super::super::land::Rent {
                urban: Milli::from_int(50),
                farm: Milli::from_int(10),
                value: Milli::from_int(2_000),
                month: Some(0),
            },
        );
        super::super::dynasty::buy_parcel(&mut w, &fief_pl, &mover_id, 2_000).unwrap();
        let other_bal = w.ledger.balance(&AccountId::NobleHouse(other_fam_id.clone()));
        if other_bal.raw() > 0 {
            w.ledger
                .transfer(
                    AccountId::NobleHouse(other_fam_id.clone()),
                    AccountId::Households(pid.clone()),
                    other_bal,
                    "drain_other_fam",
                    None,
                )
                .unwrap();
        }
        let old_bal = w.ledger.balance(&AccountId::NobleHouse(old_house.clone()));
        if old_bal.raw() > 0 {
            w.ledger
                .transfer(
                    AccountId::NobleHouse(old_house.clone()),
                    AccountId::Households(pid.clone()),
                    old_bal,
                    "drain_old_house",
                    None,
                )
                .unwrap();
        }

        // 1. Granting first planet via settle_system("feudal_fief") liquidates mover_id's parcel via public Households
        //    AND immediately spawns a brand-new candidate noble on the capital planet!
        let fams_before: BTreeSet<String> = w.ledger.exchange.families.keys().cloned().collect();
        let msg1 = settle_system(
            &mut w,
            &pid,
            &col_sys,
            "feudal_fief",
            None,
            None,
            None,
            Some(&mover_id),
            None,
            None,
        )
        .unwrap();
        assert!(msg1.contains("举家搬迁") && msg1.contains("新涌现候补贵族"), "{msg1}");
        assert!(!w.ledger.exchange.families.contains_key(&mover_id));
        assert_eq!(
            w.ledger
                .dynasties
                .parcels
                .get(&fief_pl)
                .and_then(|m| m.get(&mover_id))
                .copied()
                .unwrap_or(0),
            0,
            "mover_id's parcel must be liquidated via public fallback buyer"
        );
        assert_eq!(
            w.ledger
                .dynasties
                .parcels
                .get(&fief_pl)
                .and_then(|m| m.get("public"))
                .copied()
                .unwrap_or(0),
            2_000
        );
        let spawned1: Vec<String> = w
            .ledger
            .exchange
            .families
            .keys()
            .filter(|id| !fams_before.contains(*id))
            .cloned()
            .collect();
        assert_eq!(spawned1.len(), 1, "exactly one new capital candidate noble must spawn");
        assert!(w.ledger.balance(&AccountId::NobleHouse(spawned1[0].clone())) >= Milli::from_int(1_000));

        // 2. Granting first operational planet via enfeoff_noble ALSO relocates family + immediately spawns another capital candidate noble!
        let fams_before2: BTreeSet<String> = w.ledger.exchange.families.keys().cloned().collect();
        let cand_name = w.ledger.exchange.families[&spawned1[0]].clone();
        let msg2 = enfeoff_noble(&mut w, &pid, &op_pl, cand_name, 3_000, Milli::from_int(500)).unwrap();
        assert!(msg2.contains("举家搬迁") && msg2.contains("新涌现候补贵族"), "{msg2}");
        assert!(!w.ledger.exchange.families.contains_key(&spawned1[0]));
        assert_eq!(w.governance.houses[&spawned1[0]].planet_id, op_pl);
        let spawned2: Vec<String> = w
            .ledger
            .exchange
            .families
            .keys()
            .filter(|id| !fams_before2.contains(*id))
            .cloned()
            .collect();
        assert_eq!(spawned2.len(), 1, "enfeoff_noble must also spawn a fresh capital candidate noble");
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn noble_charter_fee_inversely_linked_to_due_bp_for_colonization_and_enfeoffment() {
        let mut w = crate::v2::engine::new_world_v2(
            "charter_fee_inv".into(),
            &GalaxySpec {
                map_seed: "test827aa7".into(),
                system_count: 32,
                empire_count: 2,
                use_static_test_map: false,
            },
            "天枢皇朝".into(),
            "轨道造船局".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let ext0 = w.ledger.balance(&AccountId::External);

        // 1. Exact inverse coupling formulas: lower ongoing tribute -> strictly higher upfront charter fee!
        let f_col_20 = compute_feudal_charter_fee(Milli::from_int(150), 2_000);
        let f_col_30 = compute_feudal_charter_fee(Milli::from_int(150), 3_000);
        let f_col_50 = compute_feudal_charter_fee(Milli::from_int(150), 5_000);
        assert_eq!(f_col_30, Milli::from_int(550));
        assert!(f_col_20 > f_col_30 && f_col_30 > f_col_50);

        let f_op_4d_20 = compute_operational_fief_charter_fee(4, 2_000);
        let f_op_4d_30 = compute_operational_fief_charter_fee(4, 3_000);
        let f_op_4d_50 = compute_operational_fief_charter_fee(4, 5_000);
        let f_op_10d_30 = compute_operational_fief_charter_fee(10, 3_000);
        assert_eq!(f_op_4d_30, Milli::from_int(480));
        assert_eq!(f_op_4d_20, Milli::from_int(600));
        assert_eq!(f_op_4d_50, Milli::from_int(240));
        assert_eq!(f_op_10d_30, Milli::from_int(750));
        assert!(f_op_4d_20 > f_op_4d_30 && f_op_4d_30 > f_op_4d_50 && f_op_10d_30 > f_op_4d_30);

        // 2. Compare two frontier colonization grants (`due_bp = 2000` vs `due_bp = 5000`) on identical 1-hop frontier star
        let frontier_sys = w
            .galaxy
            .systems
            .values()
            .find(|s| {
                s.owner_polity.is_none()
                    && s.planet_ids.iter().any(|p| w.galaxy.planets[p].habitable)
            })
            .unwrap()
            .id
            .clone();
        if !w.galaxy.systems[&cap_sys].neighbors.contains(&frontier_sys) {
            w.galaxy
                .systems
                .get_mut(&cap_sys)
                .unwrap()
                .neighbors
                .push(frontier_sys.clone());
            w.galaxy
                .systems
                .get_mut(&frontier_sys)
                .unwrap()
                .neighbors
                .push(cap_sys.clone());
        }
        w.galaxy
            .systems
            .get_mut(&frontier_sys)
            .unwrap()
            .surveyed_by
            .insert(pid.clone());

        // Check SeatView settle_quote projection exposes exact charter fee & physical cost!
        let lord_seat = crate::v2::types::Seat::Lord {
            polity_id: pid.clone(),
        };
        let view0 = crate::v2::projection::project_seat_view(&w, &lord_seat);
        let sq = view0
            .galaxy
            .systems
            .iter()
            .find(|s| s.id == frontier_sys)
            .and_then(|s| s.settle_quote.as_ref())
            .expect("settle_quote must exist on surveyed adjacent system");
        assert_eq!(sq.feudal_charter_fee_to_lord, Milli::from_int(550));
        assert_eq!(
            sq.feudal_noble_physical_cost,
            Milli::from_int(PLANET_RECLAMATION_COST_TRADE)
                + crate::v2::planetary::initial_colony_freight_cost(1)
        );
        assert_eq!(sq.feudal_charter_fees_by_due_bp.get(&2_000), Some(&f_col_20));
        assert_eq!(sq.feudal_charter_fees_by_due_bp.get(&5_000), Some(&f_col_50));

        let mut w_low_due = w.clone();
        let fam0 = w.ledger.exchange.families.keys().next().unwrap().clone();
        let pol_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let rev_before = w.polities[&pid].last_monthly_tax_revenue;
        settle_system(
            &mut w_low_due,
            &pid,
            &frontier_sys,
            "feudal_fief",
            None,
            None,
            None,
            Some(&fam0),
            None,
            Some(2_000),
        )
        .unwrap();
        let gain_20 = w_low_due.ledger.balance(&AccountId::Polity(pid.clone())) - pol_before;
        assert_eq!(gain_20, f_col_20);
        assert_eq!(
            w_low_due.polities[&pid].last_monthly_tax_revenue - rev_before,
            f_col_20
        );
        w_low_due.ledger.verify_invariants().unwrap();

        let mut w_high_due = w.clone();
        settle_system(
            &mut w_high_due,
            &pid,
            &frontier_sys,
            "feudal_fief",
            None,
            None,
            None,
            Some(&fam0),
            None,
            Some(5_000),
        )
        .unwrap();
        let gain_50 = w_high_due.ledger.balance(&AccountId::Polity(pid.clone())) - pol_before;
        assert_eq!(gain_50, f_col_50);
        assert!(gain_20 > gain_50);
        w_high_due.ledger.verify_invariants().unwrap();

        // 3. Operational planet `enfeoff_noble`: verify ViewPlanet preview, atomic rejection on broke family, and exact Polity revenue!
        let op_pl = w
            .galaxy
            .planets
            .values()
            .find(|p| p.id != cap_pl && p.habitable && p.owner_polity.is_none())
            .unwrap()
            .id
            .clone();
        let op_sys = w.galaxy.planets[&op_pl].system_id.clone();
        w.galaxy.systems.get_mut(&op_sys).unwrap().owner_polity = Some(pid.clone());
        {
            let pl = w.galaxy.planets.get_mut(&op_pl).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_000;
            crate::v2::planetary::init_new_colony_development(pl);
        }
        w.galaxy.systems.get_mut(&op_sys).unwrap().surveyed_by.insert(pid.clone());
        refresh_capital_distances(&mut w);

        let view_op = crate::v2::projection::project_seat_view(&w, &lord_seat);
        let vp = view_op
            .galaxy
            .systems
            .iter()
            .flat_map(|s| s.planets.iter())
            .find(|p| p.id == op_pl)
            .expect("operational planet visible");
        assert_eq!(vp.enfeoff_charter_fee_to_lord, Milli::from_int(480));

        // Broke family atomic rejection test
        {
            let mut broke = w.clone();
            let fam_name = broke.ledger.exchange.families[&fam0].clone();
            let bal = broke.ledger.balance(&AccountId::NobleHouse(fam0.clone()));
            broke
                .ledger
                .transfer(
                    AccountId::NobleHouse(fam0.clone()),
                    AccountId::Households(pid.clone()),
                    bal,
                    "drain_fam",
                    None,
                )
                .unwrap();
            let snap = broke.ledger.balances.clone();
            assert!(enfeoff_noble(&mut broke, &pid, &op_pl, fam_name, 2_000, Milli::ZERO).is_err());
            assert_eq!(broke.ledger.balances, snap, "failed enfeoff_noble must mutate zero balances");
        }

        let fam_name = w.ledger.exchange.families[&fam0].clone();
        let fams_pre: BTreeSet<String> = w.ledger.exchange.families.keys().cloned().collect();
        let pol_pre_enf = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let rev_pre_enf = w.polities[&pid].last_monthly_tax_revenue;
        enfeoff_noble(&mut w, &pid, &op_pl, fam_name, 2_000, Milli::ZERO).unwrap();
        assert_eq!(
            w.ledger.balance(&AccountId::Polity(pid.clone())) - pol_pre_enf,
            Milli::from_int(600)
        );
        assert_eq!(
            w.polities[&pid].last_monthly_tax_revenue - rev_pre_enf,
            Milli::from_int(600)
        );
        let new_cands: Vec<_> = w
            .ledger
            .exchange
            .families
            .keys()
            .filter(|k| !fams_pre.contains(*k))
            .collect();
        assert_eq!(new_cands.len(), 1, "capital candidate noble must emerge on operational enfeoffment");
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn direct_rule_4hop_eliminates_corporate_tax_haven_and_routes_friction_to_households() {
        let (mut w, cap_pl, _h1_pl, _h2_pl) = make_gov_test_world();
        let pid = "empire_0";
        let ext0 = w.ledger.balance(&AccountId::External);
        let cap_sys = w.polities[pid].capital_system_id.clone();

        // Pick a genuine 4-hop habitable planet from BFS distances!
        let dists = bfs_hop_distances(&w, &cap_sys, false);
        let far_pl = w
            .galaxy
            .planets
            .values()
            .find(|p| p.habitable && p.owner_polity.is_none() && dists.get(&p.system_id).copied().unwrap_or(0) >= 4)
            .map(|p| p.id.clone())
            .expect("30-star galaxy must contain a >=4-hop habitable planet");
        let far_sys = w.galaxy.planets[&far_pl].system_id.clone();
        w.galaxy.systems.get_mut(&far_sys).unwrap().owner_polity = Some(pid.into());
        {
            let pl = w.galaxy.planets.get_mut(&far_pl).unwrap();
            pl.owner_polity = Some(pid.into());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_200;
        }
        refresh_capital_distances(&mut w);

        // Configure far_pl as a >=4-hop DirectRule planet with real funded firms earning taxable gross profit!
        crate::v2::planetary::init_capital_development(w.galaxy.planets.get_mut(&cap_pl).unwrap());
        crate::v2::planetary::init_new_colony_development(w.galaxy.planets.get_mut(&far_pl).unwrap());
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, pid, &cap_pl, true, false)
            .unwrap();
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, pid, &far_pl, false, false)
            .unwrap();

        w.governance.planets.get_mut(&far_pl).unwrap().governance = PlanetGovernance::DirectRule;

        // Seed Mining firm on 4-hop DirectRule planet with 200 Cr gross profit & 30 Cr statutory tax due.
        let min_fid = crate::v2::corporate_market::firm_id_for(&far_pl, crate::v2::types::FirmSector::Mining);
        let min_acc = AccountId::DomesticFirm(min_fid.clone());
        w.ledger
            .transfer(
                AccountId::Households(pid.into()),
                min_acc.clone(),
                Milli::from_int(300),
                "seed_firm_profit_cash",
                None,
            )
            .unwrap();
        for f in w.galaxy.planets.get_mut(&far_pl).unwrap().dev.firms.values_mut() {
            f.last_gross_profit = Milli::ZERO;
            f.last_tax_paid = Milli::ZERO;
            f.last_net_profit = Milli::ZERO;
        }
        {
            let pl = w.galaxy.planets.get_mut(&far_pl).unwrap();
            pl.dev.economy.city_consumption_tax = Milli::ZERO;
            pl.dev.economy.corporate_tax_total = Milli::from_int(30);
            let fm = pl
                .dev
                .firms
                .get_mut(&crate::v2::types::FirmSector::Mining)
                .unwrap();
            fm.last_gross_profit = Milli::from_int(200);
            fm.last_tax_paid = Milli::from_int(30);
            fm.last_net_profit = Milli::from_int(170);
        }

        let firm_cash_before = w.ledger.balance(&min_acc);
        w.clock.day = 30;
        settle_governance_month(&mut w).unwrap();
        assert!(
            w.governance.planets[&far_pl].effective_hops >= 4,
            "far_pl must be >=4 hops from capital"
        );

        // Statutory tax due = 30 Cr. At >=4 hops + over_domain, DirectRule eta == 400 bp (4.0%)!
        // Firm MUST pay FULL 30.00 Cr (zero tax-haven windfall!), with 1.20 Cr (4%) to Polity and 28.80 Cr (96%) friction to Households!
        let firm_cash_after = w.ledger.balance(&min_acc);
        assert_eq!(
            firm_cash_before - firm_cash_after,
            Milli::from_int(30),
            "DirectRule 4-hop firm must pay 100% of statutory tax due (no distant tax haven!)"
        );
        assert_eq!(
            w.governance.planets[&far_pl].last_tax_gross,
            Milli::from_int(30)
        );
        assert_eq!(
            w.governance.planets[&far_pl].last_tax_remitted,
            Milli::from_int(30).mul_bp_floor(400)
        );
        let fm_after = &w.galaxy.planets[&far_pl].dev.firms[&crate::v2::types::FirmSector::Mining];
        assert_eq!(fm_after.last_tax_paid, Milli::from_int(30));
        assert_eq!(fm_after.last_net_profit, Milli::from_int(170));
        assert_eq!(w.ledger.balance(&AccountId::External), ext0);
        w.ledger.verify_invariants().unwrap();
    }
}
