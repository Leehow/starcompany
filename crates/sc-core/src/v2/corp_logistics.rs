//! Corporate Commercial Fleets (`Freighter` Inter-System Convoys & `Mining` Rig Deployment),
//! Naval Battle-Damage Overhaul Contracts, Colony Ship Fulfillment, Regional Branch Facilities,
//! Corporate Strategic Doctrines, Proactive Noble House Lobbying, Customs Smuggling, and Corporate Bonds.
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`), ZERO Lua calls.
//! - Physical stock moves strictly via `world.assets.transfer_stock` through `LocationId::InTransit`.
//! - Every monetary flow routes strictly through `world.ledger` honoring SFC I1–I4.

use std::collections::BTreeSet;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military::{hop_travel_days, is_warship};
use crate::v2::types::{
    AccountId, BranchFacilityKind, BranchFacilityV2, ColonizationStage, ConcessionStatus,
    CorpDoctrine, HouseDealOffer, HouseStance, HullClass, ItemKey, LocationId, LogisticsConvoyV2,
    OwnerId, WorldV2,
};
use crate::v2::vic3_economy;

const CORP_BOND_CAP_TRADE: i64 = 3_500;
const CORP_BOND_COUPON_BP: i64 = 120; // 1.2% / month

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Dispatch a physical inter-system commodity convoy from `from_sys` to `to_sys` along friendly un-blockaded hyperlanes:
/// - Uses an idle corporate `Freighter` ship if available (**0 third-party freight cost**, faster transit based on ship accel!).
/// - Falls back to chartered third-party transport paying real per-hop freight (`Corp -> carrier`).
/// - Fails honestly if `from_sys` is blockaded/occupied or no friendly un-blockaded hyperlane path exists!
pub fn dispatch_warehouse_haul(
    world: &mut WorldV2,
    corp_id: &str,
    from_sys: &str,
    to_sys: &str,
    item_id: &str,
    quantity: Milli,
) -> Result<String, CoreError> {
    if quantity.raw() <= 0 {
        return Err(CoreError::InvalidAction("物流调拨数量必须大于 0".into()));
    }
    if from_sys == to_sys {
        return Err(CoreError::InvalidAction("调出星系与目标星系不能相同".into()));
    }

    let (host_pid, doctrine, busy_ships) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let busy: BTreeSet<String> = corp
            .convoys
            .iter()
            .filter_map(|c| c.ship_id.clone())
            .collect();
        (corp.host_polity_id.clone(), corp.doctrine, busy)
    };

    let from_blocked = world
        .galaxy
        .systems
        .get(from_sys)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());
    if from_blocked {
        return Err(CoreError::InvalidAction(format!(
            "源星系 `{from_sys}` 正被敌舰或叛军封锁，货运船队无法离港！"
        )));
    }

    let hops = super::corporate_market::system_hop_distance(world,&host_pid,from_sys,to_sys).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "从 `{from_sys}` 到 `{to_sys}` 无畅通友方航道（中途存在未缔结通商国境或敌军封锁咽喉）"
        ))
    })?;


    let owner = OwnerId::Corp(corp_id.to_string());
    let from_loc = LocationId::System(from_sys.to_string());
    let ikey = ItemKey::resource(item_id);
    let have = world.assets.stock(&owner, &from_loc, &ikey, None);
    if have < quantity {
        return Err(CoreError::InvalidAction(format!(
            "星系 `{from_sys}` 本地仓库 `{item_id}` 库存不足：仅有 {}，欲运 {}",
            fmt_milli(have),
            fmt_milli(quantity)
        )));
    }

    // Look for an idle corporate Freighter (`OwnerId::Corp(corp_id)`).
    let idle_freighter = world
        .assets
        .ships
        .values()
        .filter(|s| {
            s.owner == owner
                && s.specs.hull_class == HullClass::Freighter
                && !busy_ships.contains(&s.id)
                && !world.ledger.offers.contains_key(&s.id)
                && s.hp_milli > 0
        })
        .min_by(|a, b| a.id.cmp(&b.id))
        .map(|s| {
            let base_cap = (s.specs.cargo_cap_milli.max(120_000)) as i64;
            let cap_milli = if doctrine == CorpDoctrine::FreeTrader {
                (base_cap * 135) / 100
            } else {
                base_cap
            };
            (s.id.clone(), s.name.clone(), s.specs.accel_milli, Milli(cap_milli))
        });

    let (used_ship_id, carrier_note, transit_days, ship_qty) =
        if let Some((sid, sname, accel, max_cap)) = idle_freighter {
            let actual_qty = quantity.min(max_cap);
            let days = (hops * hop_travel_days(accel)).max(2);
            (
                Some(sid),
                format!("公司自营货船「{sname}」免运费承运"),
                days,
                actual_qty,
            )
        } else {
            if quantity > super::mobilization::free(world,&host_pid) {
                return Err(CoreError::InvalidAction("商业船队舱位不足，请减量或等待返航".into()));
            }
            // Chartered third-party logistics carrier: pay per-hop shipping fee `Corp -> carrier`
            let mut per_hop = world.rules_cfg.shipping_cost_per_hop_milli.max(60);
            if doctrine == CorpDoctrine::FreeTrader {
                per_hop = (per_hop * 75) / 100;
            }
            let unit_fee = Milli(per_hop * (hops as i64));
            let freight_fee = vic3_economy::mul_milli(quantity, unit_fee).max(Milli(100));
            world.ledger.transfer(
                AccountId::Corp(corp_id.to_string()),
                super::haulers::account(&host_pid),
                freight_fee,
                format!("第三方商业船队运费 ({from_sys}->{to_sys} {item_id})"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_cogs_acc += freight_fee;
            }
            super::mobilization::reserve(world,&host_pid,quantity,hops as u64*8);
            (
                None,
                format!("第三方航运承运（运费 {}）", fmt_milli(freight_fee)),
                (hops * 4).max(3),
                quantity,
            )
        };

    let transit_loc = LocationId::InTransit {
        from: from_sys.to_string(),
        to: to_sys.to_string(),
    };
    world.assets.transfer_stock(
        &owner,
        &from_loc,
        None,
        owner.clone(),
        transit_loc.clone(),
        None,
        &ikey,
        ship_qty,
    )?;
    if let Some(ref sid) = used_ship_id {
        if let Some(sh) = world.assets.ships.get_mut(sid) {
            sh.location = transit_loc;
        }
    }

    let convoy_id = world.ids.alloc("cvy");
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.convoys.push(LogisticsConvoyV2 {
            id: convoy_id,
            ship_id: used_ship_id,
            from_system_id: from_sys.to_string(),
            to_system_id: to_sys.to_string(),
            item: ikey,
            quantity: ship_qty,
            reserved_until: world.clock.day + hops as u64 * 8,
            days_left: transit_days,
            total_days: transit_days,
        });
    }

    Ok(format!(
        "星际物流启航：{} 单位 `{item_id}` 从 `{from_sys}` 发往 `{to_sys}`（{hops} 跳 · {transit_days} 日达 · {carrier_note}）",
        fmt_milli(ship_qty)
    ))
}

/// Assign or unassign a corporate `Mining` vessel to an active corporate `ConcessionContract`
/// to boost monthly ore/energy extraction efficiency (+20%..+45%).
pub fn assign_mining_vessel(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
    concession_id: Option<&str>,
) -> Result<String, CoreError> {
    let owner = OwnerId::Corp(corp_id.to_string());
    let ship_name = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司舰船: {ship_id}")))?;
        if sh.owner != owner || sh.specs.hull_class != HullClass::Mining || world.ledger.offers.contains_key(ship_id) {
            return Err(CoreError::InvalidAction(
                "仅公司自营的「深空采矿船 (Mining)」可派驻特许矿区".into(),
            ));
        }
        sh.name.clone()
    };

    if let Some(cid) = concession_id {
        let conc_sys = {
            let conc = world
                .contracts
                .concessions
                .get(cid)
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到特许经营权: {cid}")))?;
            if !conc.holder_is_player_corp || conc.holder_id != corp_id {
                return Err(CoreError::InvalidAction("只能派驻到本公司持有的特许矿区".into()));
            }
            if conc.status != ConcessionStatus::Active {
                return Err(CoreError::InvalidAction("目标矿权当前未处于正常开采状态".into()));
            }
            conc.system_id.clone()
        };
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.location = LocationId::System(conc_sys.clone());
        }
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.mining_assignments
                .insert(ship_id.to_string(), cid.to_string());
        }
        Ok(format!(
            "采矿作业船「{ship_name}」已派驻特许矿区 `{cid}` (星系 `{conc_sys}`)，月度实采产能提升！"
        ))
    } else {
        let hq_sys = world
            .corps
            .get(corp_id)
            .map(|c| c.hq_system_id.clone())
            .unwrap_or_default();
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.mining_assignments.remove(ship_id);
        }
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.location = LocationId::System(hq_sys);
        }
        Ok(format!("采矿作业船「{ship_name}」已撤回公司总部星港待命"))
    }
}

/// Compute extraction yield bonus in bp (`0..=4500`) from corporate `Mining` ships deployed on `concession_id`.
pub fn concession_mining_ship_bonus_bp(world: &WorldV2, corp_id: &str, concession_id: &str) -> i128 {
    let Some(corp) = world.corps.get(corp_id) else {
        return 0;
    };
    let owner = OwnerId::Corp(corp_id.to_string());
    let mut bonus: u32 = 0;
    for (sid, cid) in &corp.mining_assignments {
        if cid == concession_id {
            if let Some(sh) = world.assets.ships.get(sid) {
                if sh.owner == owner && !world.ledger.offers.contains_key(sid) && sh.hp_milli > 0 && sh.specs.hull_class == HullClass::Mining
                {
                    let rig = sh.specs.mining_yield_bp.max(2_000);
                    bonus = bonus.saturating_add(rig);
                }
            }
        }
    }
    bonus.min(4_500) as i128
}

/// Service a Naval Battle-Damage Overhaul Order: repairs a damaged Lord warship in a friendly port,
/// consuming real corporate HQ `alloys` + `armor_plate` and settling `Polity -> Corp` via `Ledger`!
pub fn service_naval_overhaul(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
) -> Result<String, CoreError> {
    let (host_pid, hq_sys) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (corp.host_polity_id.clone(), corp.hq_system_id.clone())
    };

    let (ship_name, cur_hp, max_hp, cmd_size, ship_sys) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到战损舰船: {ship_id}")))?;
        if sh.owner != OwnerId::Polity(host_pid.clone()) || !is_warship(sh.specs.hull_class) {
            return Err(CoreError::InvalidAction("仅可承修本国领主麾下的作战军舰".into()));
        }
        if sh.hp_milli >= sh.specs.max_hp_milli {
            return Err(CoreError::InvalidAction("该军舰结构完好，无需入坞大修".into()));
        }
        let sys_id = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s.clone(),
            _ => {
                return Err(CoreError::InvalidAction(
                    "军舰正在航行途中，须停泊友方星港方可大修".into(),
                ))
            }
        };
        (
            sh.name.clone(),
            sh.hp_milli,
            sh.specs.max_hp_milli,
            sh.specs.hull_class.command_size() as i64,
            sys_id,
        )
    };

    let sys_blocked = world
        .galaxy
        .systems
        .get(&ship_sys)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());
    if sys_blocked {
        return Err(CoreError::InvalidAction(
            "舰船所在星系正处于交战封锁中，无法执行船坞大修".into(),
        ));
    }

    let dmg_ratio_bp =
        (((max_hp - cur_hp).max(1) as i128 * 10_000) / (max_hp.max(1) as i128)).clamp(500, 9_500)
            as i64;
    let orig_alloys_need =
        Milli::from_int(cmd_size * 8).mul_bp(dmg_ratio_bp).max(Milli::from_int(2));
    let orig_armor_need =
        Milli::from_int(cmd_size * 5).mul_bp(dmg_ratio_bp).max(Milli::from_int(1));

    let p_alloy = vic3_economy::domestic_price(world, &host_pid, "alloys");
    let p_armor = vic3_economy::domestic_price(world, &host_pid, "armor_plate");
    let mut baseline_demands = std::collections::BTreeMap::new();
    baseline_demands.insert("alloys".to_string(), orig_alloys_need);
    baseline_demands.insert("armor_plate".to_string(), orig_armor_need);
    let (_, baseline_est_mat_cost, _) = vic3_economy::jit_quote_materials_batch(
        world,
        corp_id,
        &baseline_demands,
        crate::v2::types::JitProcurementChannel::AutoCheapest,
        None,
    )?;
    let baseline_ref_val = vic3_economy::mul_milli(orig_alloys_need, p_alloy)
        + vic3_economy::mul_milli(orig_armor_need, p_armor);
    let berth_labor_fee = Milli::from_int(cmd_size * 35);
    let baseline_service_fee =
        baseline_ref_val.max(baseline_est_mat_cost).mul_bp(13_800) + berth_labor_fee;

    // --- [p4a-workshop-voyager] Offset Naval Overhaul BOM with onboard `shipboard_component_stock` first ---
    let mut alloys_need = orig_alloys_need;
    let mut armor_need = orig_armor_need;
    let onboard_parts_used = crate::v2::space_city::consume_shipboard_components_for_naval_overhaul(
        world,
        ship_id,
        &mut alloys_need,
        &mut armor_need,
    );

    // A5: Full JIT material ordering for remaining Naval Overhaul demands (ZERO warehouse hoarding required!)
    let mut demands = std::collections::BTreeMap::new();
    if alloys_need > Milli::ZERO {
        demands.insert("alloys".to_string(), alloys_need);
    }
    if armor_need > Milli::ZERO {
        demands.insert("armor_plate".to_string(), armor_need);
    }
    let est_mat_cost = if demands.is_empty() {
        Milli::ZERO
    } else {
        vic3_economy::jit_quote_materials_batch(
            world,
            corp_id,
            &demands,
            crate::v2::types::JitProcurementChannel::AutoCheapest,
            None,
        )?
        .1
    };
    let ref_mat_val =
        vic3_economy::mul_milli(alloys_need, p_alloy) + vic3_economy::mul_milli(armor_need, p_armor);
    let service_fee = ref_mat_val.max(est_mat_cost).mul_bp(13_800) + berth_labor_fee;
    let bom_credit_saved = (baseline_service_fee - service_fee).max(Milli::ZERO);

    // Pre-verify Polity treasury can pay the overhaul fee BEFORE procuring JIT materials!
    let pol_acc = AccountId::Polity(host_pid.clone());
    if world.ledger.balance(&pol_acc) < service_fee {
        return Err(CoreError::InvalidAction(format!(
            "帝国国库余额不足以支付本次战损大修费 {}",
            fmt_milli(service_fee)
        )));
    }

    // Receive overhaul fee from Polity first (so working capital covers JIT parts), then procure JIT!
    world.ledger.transfer(
        pol_acc,
        AccountId::Corp(corp_id.to_string()),
        service_fee,
        format!("海军战损舰船入坞大修结算 ({ship_name})"),
        None,
    )?;
    let mat_paid = if demands.is_empty() {
        Milli::ZERO
    } else {
        vic3_economy::jit_procure_materials(
            world,
            corp_id,
            &demands,
            crate::v2::types::JitProcurementChannel::AutoCheapest,
            None,
            &format!("海军战损大修 {ship_name}"),
        )?
        .0
    };
    let dockworker_wage = berth_labor_fee
        .mul_bp(4_500)
        .min(world.ledger.balance(&AccountId::Corp(corp_id.to_string())));
    if onboard_parts_used > 0 && dockworker_wage > Milli::ZERO {
        world.ledger.transfer(
            AccountId::Corp(corp_id.to_string()),
            AccountId::Households(host_pid.clone()),
            dockworker_wage,
            format!("海军巨舰自带随舰组件入坞安装工时薪资 ({ship_name})"),
            None,
        )?;
    }
    if bom_credit_saved > Milli::ZERO {
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.cumulative_refit_bom_saved += bom_credit_saved;
        }
    }

    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.hp_milli = max_hp;
        sh.fuel_ratio_bp = 10_000;
        sh.supply_ratio_bp = 10_000;
    }
    if let Some(pol) = world.polities.get_mut(&host_pid) {
        pol.last_monthly_expense += service_fee;
    }
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.monthly_cogs_acc += mat_paid
            + if onboard_parts_used > 0 {
                dockworker_wage
            } else {
                Milli::ZERO
            };
        corp.monthly_revenue_acc += service_fee;
        corp.monthly_state_rev_acc += service_fee;
    }

    let _ = hq_sys;
    let offset_note = if onboard_parts_used > 0 {
        format!(
            "（抵扣随舰自产组件 {onboard_parts_used} 套，国库省修船款 {} Cr）",
            fmt_milli(bom_credit_saved)
        )
    } else {
        String::new()
    };
    Ok(format!(
        "已完成「{ship_name}」战损结构大修（实时备件款 {}，实收海军维修款 {} 贸易额）{offset_note}",
        fmt_milli(mat_paid),
        fmt_milli(service_fee)
    ))
}

/// Optional seamless Colony Ship procurement when Lord colonizes a new habitable planet:
/// if the player Corporation has a finished `HullClass::Colony` vessel in its fleet/showroom
/// and Polity has sufficient treasury, Polity buys it via `Ledger` -> cutting colony build time
/// from 12 months to 6 months and boosting initial planetary `infra_score_bp` by `+1500 bp`!
pub fn try_consume_corp_colony_ship_for_lord(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Option<String> {
    if polity_id != world.player_polity_id {
        return None;
    }
    let corp_id = world.player_corp_id.clone();
    let corp_owner = OwnerId::Corp(corp_id.clone());

    let col_ship = world
        .assets
        .ships
        .values()
        .filter(|s| s.owner == corp_owner && !world.ledger.offers.contains_key(&s.id) && s.specs.hull_class == HullClass::Colony)
        .min_by(|a, b| a.id.cmp(&b.id))
        .map(|s| {
            (
                s.id.clone(),
                s.name.clone(),
                s.specs.estimated_cost.mul_bp(12_500).max(Milli::from_int(450)),
                s.specs.colony_speed_bp,
            )
        })?;

    let (ship_id, ship_name, buy_price, speed_bp) = col_ship;
    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < buy_price {
        return None;
    }

    if world
        .ledger
        .transfer(
            pol_acc,
            AccountId::Corp(corp_id.clone()),
            buy_price,
            format!("皇家拓荒署采购公司现成殖民船 ({ship_name})"),
            None,
        )
        .is_err()
    {
        return None;
    }

    world.assets.ships.remove(&ship_id);
    world.assets.ship_cohorts.remove(&ship_id);
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_expense += buy_price;
    }
    if let Some(corp) = world.corps.get_mut(&corp_id) {
        corp.monthly_revenue_acc += buy_price;
        corp.monthly_state_rev_acc += buy_price;
    }
    let months_fast = if speed_bp >= 5_000 { 5u32 } else { 6u32 };
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.stage = ColonizationStage::Colony {
            months_left: months_fast,
        };
        pl.infra_score_bp = (pl.infra_score_bp + 1_500).min(20_000);
    }

    Some(format!(
        "（调用公司现役殖民船「{ship_name}」，采购款 {} 入公司账，建城周期缩短至 {} 个月且初始基建 +15%！）",
        fmt_milli(buy_price),
        months_fast
    ))
}

/// Construct a corporate regional branch facility (`RegionalRefinery` or `ForwardShipyard`) on an operational planet.
pub fn build_branch_facility(
    world: &mut WorldV2,
    corp_id: &str,
    planet_id: &str,
    kind: BranchFacilityKind,
) -> Result<String, CoreError> {
    let host_pid = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
        .host_polity_id
        .clone();

    let (p_name, sys_id) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(host_pid.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            return Err(CoreError::InvalidAction(
                "仅可在本国已建城运营的星球投建企业分支设施".into(),
            ));
        }
        (pl.name.clone(), pl.system_id.clone())
    };

    let already = world
        .corps
        .get(corp_id)
        .is_some_and(|c| c.branches.iter().any(|b| b.planet_id == planet_id && b.kind == kind));
    if already {
        return Err(CoreError::InvalidAction("该星球已建成同类企业分支设施".into()));
    }

    let cost = match kind {
        BranchFacilityKind::RegionalRefinery => Milli::from_int(650),
        BranchFacilityKind::ForwardShipyard => Milli::from_int(1_100),
    };
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        cost,
        format!("投建企业外环分部 ({p_name} · {kind:?})"),
        None,
    )?;

    let bid = world.ids.alloc("br");
    let now_day = world.clock.day;
    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.branches.push(BranchFacilityV2 {
        id: bid,
        planet_id: planet_id.to_string(),
        system_id: sys_id,
        kind,
        level: 1,
        built_day: now_day,
    });
    if kind == BranchFacilityKind::ForwardShipyard {
        let entry = corp
            .assembly_yards
            .entry(crate::v2::types::YardScale::Small)
            .or_insert(crate::v2::types::AssemblyYardState {
                scale: crate::v2::types::YardScale::Small,
                berths: 2,
                daily_labor_per_berth: crate::v2::types::YardScale::Small.base_daily_labor_per_berth(),
            });
        entry.berths = (entry.berths + 1).min(crate::v2::types::YardScale::Small.max_berths());
        entry.daily_labor_per_berth = (entry.daily_labor_per_berth + 4).min(55);
        crate::v2::corp_industry::sync_legacy_shipyard_bays(corp);
    }
    corp.capex_depreciation.push((24, Milli(cost.raw() / 24)));

    Ok(match kind {
        BranchFacilityKind::RegionalRefinery => format!(
            "已在「{p_name}」建成区域矿石精炼分厂：每月自动将当地原矿就地冶炼为高价值星舰合金，大幅削减跨星系货运吨位！"
        ),
        BranchFacilityKind::ForwardShipyard => format!(
            "已在「{p_name}」建成前进轨道分船坞：公司总泊位扩充至 {} 座，单坞日工时提升至 {}h！",
            corp.shipyard_bays, corp.labor_per_day_per_bay
        ),
    })
}

/// Proactively lobby/sponsor a Noble House (`Corp -> NobleHouse`), spawning a high-margin commercial contract!
pub fn lobby_noble_house(
    world: &mut WorldV2,
    corp_id: &str,
    house_id: &str,
    gift: Milli,
) -> Result<String, CoreError> {
    if gift < Milli::from_int(100) {
        return Err(CoreError::InvalidAction(
            "贵族商务公关赞助额至少为 100 贸易额".into(),
        ));
    }
    let (h_name, h_planet, h_stance) = {
        let h = world
            .governance
            .houses
            .get(house_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到贵族家族: {house_id}")))?;
        (h.name.clone(), h.planet_id.clone(), h.stance)
    };
    if h_stance == HouseStance::Revolting {
        return Err(CoreError::InvalidAction(
            "该家族正在公开武装叛乱，无法开展常规商务游说".into(),
        ));
    }

    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::NobleHouse(house_id.to_string()),
        gift,
        format!("企业商务公关赞助 ({h_name})"),
        None,
    )?;
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += gift;
    }

    let house_bal = world
        .ledger
        .balance(&AccountId::NobleHouse(house_id.to_string()));
    let want_reward = gift.mul_bp(36_000).max(Milli::from_int(420));
    let reward = want_reward.min(house_bal.mul_bp_floor(7_500)).max(gift);

    let is_arms = matches!(h_stance, HouseStance::Defiant | HouseStance::Ultimatum { .. });
    let (hull, role) = if is_arms {
        (HullClass::Corvette, "封地私军护航舰定制单".to_string())
    } else {
        (HullClass::Freighter, "封地远洋商船与基建包".to_string())
    };
    let deal_id = world.ids.alloc("hdeal");
    world.governance.active_house_deals.push(HouseDealOffer {
        id: deal_id,
        house_id: house_id.to_string(),
        house_name: h_name.clone(),
        planet_id: h_planet,
        is_arms_contraband: is_arms,
        ship_role: role.clone(),
        hull_class: hull,
        reward_trade: reward,
        expires_day: world.clock.day + 60,
    });

    Ok(format!(
        "公关奏效！「{h_name}」随即向公司签发了定向{}（合同报价 {}，请前往「军购与商单」承接排产）",
        role,
        fmt_milli(reward)
    ))
}

/// Issue Corporate Industrial Bonds from domestic `Households -> Corp` (strictly closed zero-sum!).
pub fn issue_corp_bond(
    world: &mut WorldV2,
    corp_id: &str,
    amount: Milli,
) -> Result<String, CoreError> {
    super::banking::guard_bond(world,&AccountId::Corp(corp_id.to_string()))?;
    if amount.raw() <= 0 {
        return Err(CoreError::InvalidAction("企业发债金额必须为正".into()));
    }
    let (host_pid, cur_bonds) = {
        let c = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (c.host_polity_id.clone(), c.corp_bonds_issued)
    };
    let cap = Milli::from_int(CORP_BOND_CAP_TRADE);
    if cur_bonds + amount > cap {
        return Err(CoreError::InvalidAction(format!(
            "超出企业信用发债上限（总额度 {}，已发 {}）",
            fmt_milli(cap),
            fmt_milli(cur_bonds)
        )));
    }
    let hh_acc = AccountId::Households(host_pid.clone());
    if super::banking::surplus(world,&host_pid) < amount {
        return Err(CoreError::InvalidAction(
            "国内民间储蓄资金池流动性不足以认购本期企业债".into(),
        ));
    }

    world.ledger.transfer(
        hh_acc,
        AccountId::Corp(corp_id.to_string()),
        amount,
        "发行星港重工扩产企业债券",
        None,
    )?;
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.corp_bonds_issued += amount;
    }

    Ok(format!(
        "成功向国内民间资本市场发行企业债券 {}（月票息 1.2%，当前未偿本金 {}）",
        fmt_milli(amount),
        fmt_milli(cur_bonds + amount)
    ))
}

/// Early repayment of Corporate Industrial Bonds (`Corp -> Households`).
pub fn repay_corp_bond(
    world: &mut WorldV2,
    corp_id: &str,
    amount: Milli,
) -> Result<String, CoreError> {
    if amount.raw() <= 0 {
        return Err(CoreError::InvalidAction("偿还金额必须为正".into()));
    }
    let (host_pid, cur_bonds) = {
        let c = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (c.host_polity_id.clone(), c.corp_bonds_issued)
    };
    if cur_bonds.raw() <= 0 {
        return Err(CoreError::InvalidAction("当前无未偿企业债券本金".into()));
    }
    let pay = amount.min(cur_bonds);
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        pay,
        "提前赎回偿付企业债券本金",
        None,
    )?;
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.corp_bonds_issued = (c.corp_bonds_issued - pay).max(Milli::ZERO);
    }
    Ok(format!(
        "已赎回企业债本金 {}（剩余未偿本金 {}）",
        fmt_milli(pay),
        fmt_milli((cur_bonds - pay).max(Milli::ZERO))
    ))
}

/// Pure-Rust daily tick for `InTransit` logistics convoys & periodic auto-haul dispatch (0 Lua!).
pub fn step_corp_logistics_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        // 1. Advance active `InTransit` convoys and unload arrived stock into `to_system_id`!
        let mut arrived: Vec<LogisticsConvoyV2> = Vec::new();
        let (host, convoys) = {
            let c=world.corps.get_mut(&cid).unwrap();
            (c.host_polity_id.clone(),std::mem::take(&mut c.convoys))
        };
        let mut in_flight=Vec::new();
        for mut cvy in convoys {
            let route=super::corporate_market::system_hop_distance(world,&host,&cvy.from_system_id,&cvy.to_system_id);
            let delay;
            if let Some(h)=route {
                let speed=cvy.ship_id.as_ref().and_then(|s|world.assets.ships.get(s))
                    .map_or(4,|s|hop_travel_days(s.specs.accel_milli));
                delay=(h*speed).saturating_sub(cvy.total_days);
                cvy.total_days+=delay;
                cvy.days_left+=delay;
                cvy.days_left=cvy.days_left.saturating_sub(1);
            } else { delay=1; }
            if delay>0 && cvy.ship_id.is_none() {
                super::mobilization::extend_trip(world,&host,cvy.quantity,cvy.reserved_until,delay as u64);
                cvy.reserved_until=cvy.reserved_until.max(now_day)+delay as u64;
            }
            if cvy.days_left==0 {arrived.push(cvy)} else {in_flight.push(cvy)}
        }
        world.corps.get_mut(&cid).unwrap().convoys=in_flight;

        let owner = OwnerId::Corp(cid.clone());
        for cvy in arrived {
            let from_transit = LocationId::InTransit {
                from: cvy.from_system_id.clone(),
                to: cvy.to_system_id.clone(),
            };
            let dest_loc = LocationId::System(cvy.to_system_id.clone());
            let have_transit = world.assets.stock(&owner, &from_transit, &cvy.item, None);
            let deliver_q = cvy.quantity.min(have_transit);
            if deliver_q.raw() > 0 {
                world.assets.transfer_stock(
                    &owner,
                    &from_transit,
                    None,
                    owner.clone(),
                    dest_loc.clone(),
                    None,
                    &cvy.item,
                    deliver_q,
                )?;
            }
            if let Some(ref sid) = cvy.ship_id {
                if let Some(sh) = world.assets.ships.get_mut(sid) {
                    sh.location = dest_loc;
                }
            }
            notes.push(format!(
                "物流船队抵港：{} 单位 `{}` 由 `{}` 安全运抵 `{}` 仓库",
                fmt_milli(deliver_q),
                cvy.item.item_id,
                cvy.from_system_id,
                cvy.to_system_id
            ));
        }

        // 2. Every 6 days, if `auto_haul_concessions` is enabled, automatically dispatch convoys
        //    from remote planetary warehouses back to HQ along open routes!
        if now_day % 6 == 3 {
            let (auto_on, hq_sys) = world
                .corps
                .get(&cid)
                .map(|c| (c.auto_haul_concessions, c.hq_system_id.clone()))
                .unwrap_or((false, String::new()));
            if auto_on && !hq_sys.is_empty() {
                let remote_batches: Vec<(String, String, Milli)> = world
                    .assets
                    .stocks
                    .iter()
                    .filter_map(|(k, &qty)| {
                        if k.owner != owner || k.lien.is_none() == false || k.item.process_id.is_some()
                        {
                            return None;
                        }
                        if let LocationId::System(ref sys_id) = k.location {
                            if sys_id != &hq_sys && qty >= Milli::from_int(18) {
                                return Some((sys_id.clone(), k.item.item_id.clone(), qty));
                            }
                        }
                        None
                    })
                    .collect();

                let cash_now = world.ledger.balance(&AccountId::Corp(cid.clone()));
                let has_freighter = world
                    .assets
                    .ships
                    .values()
                    .any(|s| s.owner == owner && !world.ledger.offers.contains_key(&s.id) && s.specs.hull_class == HullClass::Freighter);

                for (from_sys, item_id, qty) in remote_batches.into_iter().take(2) {
                    if !has_freighter && cash_now < Milli::from_int(400) {
                        break;
                    }
                    let _ = dispatch_warehouse_haul(&mut *world, &cid, &from_sys, &hq_sys, &item_id, qty);
                }
            }
        }
    }

    Ok(notes)
}

/// Monthly settlement for Regional Refineries, Corporate Industrial Bond coupon interest,
/// and Customs Audit checks on Tariff Smuggling!
pub fn settle_corp_logistics_and_finance_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let audit_on = world.charter.audit_right;
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        let (host_pid, refinery_systems, bonds, smug_heat) = {
            let Some(c) = world.corps.get(&cid) else {
                continue;
            };
            let refs: Vec<String> = c
                .branches
                .iter()
                .filter(|b| b.kind == BranchFacilityKind::RegionalRefinery)
                .map(|b| b.system_id.clone())
                .collect();
            (
                c.host_polity_id.clone(),
                refs,
                c.corp_bonds_issued,
                c.smuggling_heat_bp,
            )
        };

        let owner = OwnerId::Corp(cid.clone());
        // 1. Regional Refineries smelt local minerals + energy on-site into high-value alloys!
        for sys_id in refinery_systems {
            let loc = LocationId::System(sys_id.clone());
            let min_have = world
                .assets
                .stock(&owner, &loc, &ItemKey::resource("minerals"), None);
            let ene_have = world
                .assets
                .stock(&owner, &loc, &ItemKey::resource("energy"), None);
            // Up to 20 alloys/month per regional refinery (2 minerals + 1 energy -> 1.2 alloys!)
            let batches = ((min_have.raw() / 2_000).min(ene_have.raw() / 1_000)).clamp(0, 20);
            if batches > 0 {
                let min_use = Milli::from_int(batches * 2);
                let ene_use = Milli::from_int(batches);
                let alloy_out = Milli(batches * 1_200);
                world.assets.remove_stock(
                    &owner,
                    &loc,
                    &ItemKey::resource("minerals"),
                    None,
                    min_use,
                )?;
                world.assets.remove_stock(
                    &owner,
                    &loc,
                    &ItemKey::resource("energy"),
                    None,
                    ene_use,
                )?;
                world
                    .assets
                    .add_stock(owner.clone(), loc, ItemKey::resource("alloys"), None, alloy_out)?;
                notes.push(format!(
                    "区域精炼分厂 (`{sys_id}`) 就地冶炼产出 {} 星舰合金，节省近半长途矿砂运力",
                    fmt_milli(alloy_out)
                ));
            }
        }

        // 2. Corporate Bond Monthly Coupon Service (1.2%/month Corp -> Households)
        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid.clone());
        if bonds.raw() > 0 {
            let interest = bonds.mul_bp(CORP_BOND_COUPON_BP).max(Milli(100));
            let pay = interest.min(world.ledger.balance(&corp_acc));
            if pay.raw() > 0 {
                world.ledger.transfer(
                    corp_acc.clone(),
                    hh_acc,
                    pay,
                    "企业债券月度票息偿付 (1.2%)",
                    None,
                )?;
                if let Some(c) = world.corps.get_mut(&cid) {
                    c.monthly_cogs_acc += pay;
                }
            }
        }

        // 3. Customs Smuggling Heat Decay & Imperial Audit Enforcement
        if smug_heat > 0 {
            if audit_on && smug_heat >= 3_600 {
                let fine_want = Milli::from_int(180 + ((smug_heat as i64) / 25));
                let fine_paid = fine_want.min(world.ledger.balance(&corp_acc).mul_bp_floor(4_000));
                if fine_paid.raw() > 0 {
                    world.ledger.transfer(
                        corp_acc,
                        AccountId::Polity(host_pid.clone()),
                        fine_paid,
                        "帝国海关审计查获走私逃税罚没",
                        None,
                    )?;
                    if let Some(pol) = world.polities.get_mut(&host_pid) {
                        pol.last_monthly_tax_revenue += fine_paid;
                    }
                    if let Some(c) = world.corps.get_mut(&cid) {
                        c.monthly_cogs_acc += fine_paid;
                        c.smuggling_heat_bp = c.smuggling_heat_bp.saturating_sub(3_200);
                    }
                    notes.push(format!(
                        "海关缉私审计通报：因宪章开启审计权且走私热度过高，公司被依法追缴罚没 {} 贸易额！",
                        fmt_milli(fine_paid)
                    ));
                }
            } else if let Some(c) = world.corps.get_mut(&cid) {
                c.smuggling_heat_bp = c.smuggling_heat_bp.saturating_sub(650);
            }
        }
    }

    Ok(notes)
}
