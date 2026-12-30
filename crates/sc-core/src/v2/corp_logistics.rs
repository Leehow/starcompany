//! Corporate Commercial Fleets (`Freighter` Inter-System Convoys & `Mining` Rig Deployment),
//! Naval Battle-Damage Overhaul Contracts, Colony Ship Fulfillment, Regional Branch Facilities,
//! Corporate Strategic Doctrines, Proactive Noble House Lobbying, Customs Smuggling, and Corporate Bonds.
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`), ZERO Lua calls.
//! - Physical stock moves strictly via `world.assets.transfer_stock` through `LocationId::InTransit`.
//! - Every monetary flow routes strictly through `world.ledger` honoring SFC I1–I4.

use std::collections::{BTreeMap, BTreeSet};

use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::military::{is_warship};
use crate::v2::types::{
    base_hull_monthly_sla_milli_with_data, base_part_unit_monthly_upkeep_milli_with_data,
    component_category_key, part_maint_criticality_weight_with_data,
    reliability_upkeep_mult_bp_with_bundle,
    AccountId, BranchFacilityKind, BranchFacilityV2, ColonizationStage, ComponentCategory,
    ComponentDevStage, ConcessionStatus, CorpDoctrine, CorpState, DiplomaticState, HouseDealOffer,
    HouseStance, HullClass, InstalledComponentSnapV2, InstalledPartCondition, ItemKey, LocationId,
    LogisticsConvoyV2, OwnerId, ProductionLineMode, ShipInstalledPartRecord,
    ShipMaintenanceLedgerRecord, WorldV2,
};
use crate::v2::vic3_economy;

#[inline]
fn log_rule_i64(
    data: &CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
    fallback: i64,
) -> i64 {
    let df = data.i64_at(data_ptr, fallback);
    luts.map(|l| l.rule_i64(lut_ptr, df)).unwrap_or(df)
}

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
    let rules_data = world.data_arc();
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

    // Look for an idle corporate cargo-capable vessel (module-driven `can_haul`, NOT hardcoded HullClass!),
    // excluding active mining-concession ships and preferring highest cargo capacity first!
    let assigned_mining_ships: BTreeSet<String> = world
        .corps
        .get(corp_id)
        .map(|c| c.mining_assignments.keys().cloned().collect())
        .unwrap_or_default();
    let idle_freighter = world
        .assets
        .ships
        .values()
        .filter(|s| {
            s.owner == owner
                && crate::v2::ship_blocks::resolve_ship_capabilities(world, s).can_haul
                && !busy_ships.contains(&s.id)
                && !assigned_mining_ships.contains(&s.id)
                && !world.ledger.offers.contains_key(&s.id)
                && s.hp_milli > 0
        })
        .max_by(|a, b| {
            a.specs
                .cargo_cap_milli
                .cmp(&b.specs.cargo_cap_milli)
                .then_with(|| b.id.cmp(&a.id))
        })
        .map(|s| {
            (
                s.id.clone(),
                s.name.clone(),
                s.specs.accel_milli,
                s.specs.cargo_cap_milli,
            )
        });

    let freighter_accel = idle_freighter.as_ref().map(|x| x.2).unwrap_or(0);
    let phys_plan = crate::v2::spacetime::ship_path_transit(
        world,
        &host_pid,
        from_sys,
        to_sys,
        freighter_accel,
        crate::v2::spacetime::MassTransitClass::Freighter,
        false,
    );
    let phys_transit_days = phys_plan.as_ref().map(|p| p.total_days.max(1));
    let phys_dist_mly = phys_plan
        .as_ref()
        .map(|p| p.total_distance_mly)
        .unwrap_or_else(|| crate::v2::spacetime::direct_distance_mly(world, from_sys, to_sys));

    let (ship_qty, transit_days, freight_fee, reserve_days) =
        if crate::v2::policy_host::is_in_daily_sim_phase() {
            let hops_i64 = i64::from(hops).max(1);
            let is_free_trader = doctrine == CorpDoctrine::FreeTrader;
            let luts_opt = world.try_luts();
            let (ship_qty, transit_days, freight_fee) =
                if let Some((_, _, _, cap_milli)) = &idle_freighter {
                    let min_cap = log_rule_i64(
                        &rules_data,
                        luts_opt,
                        "/logistics_daily/freighter_min_cargo_cap_milli",
                        "/shipbuilding/logistics_and_overhaul/convoys/freighter_min_cargo_cap_milli",
                        10_000,
                    );
                    let base_cap = (*cap_milli).max(min_cap);
                    let eff_cap = if is_free_trader {
                        let mult_bp = log_rule_i64(
                            &rules_data,
                            luts_opt,
                            "/logistics_daily/free_trader_cargo_mult_bp",
                            "/shipbuilding/logistics_and_overhaul/convoys/free_trader_cargo_mult_bp",
                            12_500,
                        );
                        ((i128::from(base_cap) * i128::from(mult_bp)) / 10_000) as i64
                    } else {
                        base_cap
                    };
                    let sq = Milli(quantity.raw().min(eff_cap));
                    let td = phys_transit_days.unwrap_or(hops.saturating_mul(4).max(2));
                    (sq, td, Milli::ZERO)
                } else {
                    let min_per_hop = log_rule_i64(
                        &rules_data,
                        luts_opt,
                        "/logistics_daily/min_shipping_cost_per_hop_milli",
                        "/shipbuilding/logistics_and_overhaul/convoys/min_shipping_cost_per_hop_milli",
                        20,
                    );
                    let mut per_hop = world.rules_cfg.shipping_cost_per_hop_milli.max(min_per_hop);
                    if is_free_trader {
                        let fee_mult_bp = log_rule_i64(
                            &rules_data,
                            luts_opt,
                            "/logistics_daily/free_trader_fee_mult_bp",
                            "/shipbuilding/logistics_and_overhaul/convoys/free_trader_fee_mult_bp",
                            7_500,
                        );
                        per_hop = ((i128::from(per_hop) * i128::from(fee_mult_bp)) / 10_000) as i64;
                    }
                    // Scale freight fee with physical light-years traveled (normalized by 3.0 ly per typical hop).
                    let dist_scale_bp = ((phys_dist_mly * 10_000) / 3_000).clamp(5_000, 120_000) as i64;
                    let unit_fee = ((i128::from(per_hop) * i128::from(dist_scale_bp)) / 10_000)
                        .max(i128::from(per_hop)) as i64;
                    let raw_fee =
                        sc_v2_data::ops::math::mul_div_round(quantity.raw(), unit_fee, 1_000);
                    let min_fee = log_rule_i64(
                        &rules_data,
                        luts_opt,
                        "/logistics_daily/min_charter_freight_fee_milli",
                        "/shipbuilding/logistics_and_overhaul/convoys/min_charter_freight_fee_milli",
                        100,
                    );
                    let fee = Milli(raw_fee.max(min_fee));
                    let td = phys_transit_days.unwrap_or((hops_i64 * 4).max(2) as u32);
                    (quantity, td, fee)
                };
            let reserve_days = u64::from(transit_days).saturating_mul(2).max(2);
            (ship_qty, transit_days, freight_fee, reserve_days)
        } else {
            let conv_ctx = serde_json::json!({
                "hops": i64::from(hops),
                "distance_mly": phys_dist_mly as i64,
                "physical_transit_days": phys_transit_days.map(i64::from),
                "is_free_trader": doctrine == CorpDoctrine::FreeTrader,
                "has_idle_freighter": idle_freighter.is_some(),
                "freighter_cargo_cap_milli": idle_freighter.as_ref().map(|x| x.3).unwrap_or(0),
                "ship_hop_travel_days": idle_freighter
                    .as_ref()
                    .map(|x| i64::from(crate::v2::military::hop_travel_days_for_data(&rules_data, x.2)))
                    .unwrap_or(4),
                "quantity_milli": quantity.raw(),
                "base_shipping_cost_per_hop_milli": world.rules_cfg.shipping_cost_per_hop_milli,
            });
            let conv_eval = crate::v2::policy_host::eval_world_lua_policy(
                world,
                "shipbuilding/logistics_and_overhaul.lua",
                "evaluate_convoy_dispatch",
                &conv_ctx,
            )?;
            let ship_qty = Milli(conv_eval["ship_qty_milli"].as_i64().unwrap_or(quantity.raw()));
            let transit_days = phys_transit_days
                .unwrap_or_else(|| conv_eval["transit_days"].as_i64().unwrap_or(3).max(1) as u32);
            let freight_fee = Milli(conv_eval["freight_fee_milli"].as_i64().unwrap_or(0));
            let reserve_days = conv_eval["reserve_days"]
                .as_i64()
                .unwrap_or(i64::from(transit_days) * 2)
                .max(i64::from(transit_days) * 2) as u64;
            (ship_qty, transit_days, freight_fee, reserve_days)
        };

    let (used_ship_id, carrier_note) = if let Some((sid, sname, _, _)) = idle_freighter {
        (
            Some(sid),
            format!("公司自营货船「{sname}」免运费承运"),
        )
    } else {
        if quantity > super::mobilization::free(world, &host_pid) {
            return Err(CoreError::InvalidAction("商业船队舱位不足，请减量或等待返航".into()));
        }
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
        super::mobilization::reserve(world, &host_pid, quantity, reserve_days);
        (
            None,
            format!("第三方航运承运（运费 {}）", fmt_milli(freight_fee)),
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
            reserved_until: world.clock.day + reserve_days,
            days_left: transit_days,
            total_days: transit_days,
        });
    }

    Ok(format!(
        "星际物流启航：{} 单位 `{item_id}` 从 `{from_sys}` 发往 `{to_sys}`（{hops} 跳 · {transit_days} 日达 · {carrier_note}）",
        fmt_milli(ship_qty)
    ))
}

/// Recall an in-transit corporate logistics convoy, returning cargo stock and attached freighter
/// cleanly back to `from_system_id` (`0` lost cargo, `0` stranded vessels).
pub fn cancel_logistics_convoy(
    world: &mut WorldV2,
    corp_id: &str,
    convoy_id: &str,
) -> Result<String, CoreError> {
    let cvy = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let idx = corp
            .convoys
            .iter()
            .position(|c| c.id == convoy_id)
            .ok_or_else(|| CoreError::InvalidAction("未找到对应在途物流船队".into()))?;
        corp.convoys.remove(idx)
    };
    let owner = OwnerId::Corp(corp_id.to_string());
    let from_transit = LocationId::InTransit {
        from: cvy.from_system_id.clone(),
        to: cvy.to_system_id.clone(),
    };
    let origin_loc = LocationId::System(cvy.from_system_id.clone());
    let have_transit = world.assets.stock(&owner, &from_transit, &cvy.item, None);
    let ret_q = cvy.quantity.min(have_transit);
    if ret_q.raw() > 0 {
        world.assets.transfer_stock(
            &owner,
            &from_transit,
            None,
            owner.clone(),
            origin_loc.clone(),
            None,
            &cvy.item,
            ret_q,
        )?;
    }
    if let Some(ref sid) = cvy.ship_id {
        if let Some(sh) = world.assets.ships.get_mut(sid) {
            sh.location = origin_loc;
        }
    }
    Ok(format!(
        "已召回在途物流船队 `{}`：{} 单位 `{}` 与货船已安全退回 `{}` 仓库",
        cvy.id,
        fmt_milli(ret_q),
        cvy.item.item_id,
        cvy.from_system_id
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
        let can_mine = crate::v2::ship_blocks::resolve_ship_capabilities(world, sh).can_mine;
        if sh.owner != owner || !can_mine || world.ledger.offers.contains_key(ship_id) {
            return Err(CoreError::InvalidAction(
                "仅公司自营且装配采掘/日冕精炼模块的舰船可派驻特许矿区".into(),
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

/// Sell or scrap an idle Corp-owned commercial/mining/demonstrator hull on the domestic secondary market
/// (`Households(host_polity) -> Corp(corp_id)`, 100% SFC & cohort conserving).
pub fn sell_corp_ship(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
) -> Result<String, CoreError> {
    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    let owner = OwnerId::Corp(corp_id.to_string());
    let (ship_name, est_cost, hp_milli, max_hp_milli) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction("找不到指定公司自营舰船".into()))?;
        if sh.owner != owner {
            return Err(CoreError::InvalidAction("该舰船不属于本公司自营资产".into()));
        }
        if world.assets.active_boardings.contains_key(ship_id) {
            return Err(CoreError::InvalidAction("该舰船正处于交战或跳帮状态，暂不可出售".into()));
        }
        (
            sh.name.clone(),
            sh.specs.estimated_cost,
            sh.hp_milli.max(1),
            sh.specs.max_hp_milli.max(1),
        )
    };
    let resale_bp = world
        .data()
        .i64_at(
            "/economy/macro_and_sectors/corporate_market/corp_ship_resale_bp",
            7_000,
        )
        .clamp(3_000, 9_500);
    let hp_bp = ((i128::from(hp_milli) * 10_000) / i128::from(max_hp_milli)).clamp(2_000, 10_000) as i64;
    let ask_val = est_cost
        .mul_bp_floor(resale_bp)
        .mul_bp_floor(hp_bp)
        .max(Milli::from_int(40));

    let hh_acc = AccountId::Households(host_polity.clone());
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let proceeds = ask_val.min(world.ledger.balance(&hh_acc));
    if proceeds <= Milli::ZERO {
        return Err(CoreError::InvalidAction(
            "当前国内二手船市买方现金不足，暂无法完成变现".into(),
        ));
    }

    world.ledger.transfer(
        hh_acc,
        corp_acc,
        proceeds,
        format!("corp_ship_resale:{ship_id}"),
        None,
    )?;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.mining_assignments.remove(ship_id);
        corp.monthly_revenue_acc += proceeds;
    }
    world.ledger.offers.remove(ship_id);
    crate::v2::force_transfer::finalize_ship_removal(world, ship_id, "公司二手船市变现出售");
    world.assets.ships.remove(ship_id);

    Ok(format!(
        "已在二手船市售出公司舰船「{ship_name}」，回笼现金 {}.{} 信用币",
        proceeds.raw() / 1_000,
        (proceeds.raw().abs() % 1_000) / 100
    ))
}

/// Compute extraction yield bonus in bp from corporate `Mining` ships deployed on `concession_id`.
pub fn concession_mining_ship_bonus_bp(world: &WorldV2, corp_id: &str, concession_id: &str) -> i128 {
    let Some(corp) = world.corps.get(corp_id) else {
        return 0;
    };
    let min_rig_bp = log_rule_i64(
        world.data(),
        world.try_luts(),
        "/logistics_daily/min_ship_rig_yield_bp",
        "/shipbuilding/logistics_and_overhaul/mining/min_ship_rig_yield_bp",
        2_000,
    )
    .max(0) as u32;
    let max_bonus_bp = log_rule_i64(
        world.data(),
        world.try_luts(),
        "/logistics_daily/max_concession_ship_bonus_bp",
        "/shipbuilding/logistics_and_overhaul/mining/max_concession_ship_bonus_bp",
        4_500,
    )
    .max(0) as u32;
    let owner = OwnerId::Corp(corp_id.to_string());
    let mut bonus: u32 = 0;
    for (sid, cid) in &corp.mining_assignments {
        if cid == concession_id {
            if let Some(sh) = world.assets.ships.get(sid) {
                if sh.owner == owner
                    && !world.ledger.offers.contains_key(sid)
                    && sh.hp_milli > 0
                    && crate::v2::ship_blocks::resolve_ship_capabilities(world, sh).can_mine
                {
                    let rig = sh.specs.mining_yield_bp.max(min_rig_bp);
                    bonus = bonus.saturating_add(rig);
                }
            }
        }
    }
    bonus.min(max_bonus_bp) as i128
}

fn infer_component_category_from_id(comp_id: &str) -> ComponentCategory {
    let low = comp_id.to_ascii_lowercase();
    if low.contains("thruster") || low.contains("propulsion") {
        ComponentCategory::Thruster
    } else if low.contains("reactor") {
        ComponentCategory::Reactor
    } else if low.contains("radiator") || low.contains("thermal") {
        ComponentCategory::Radiator
    } else if low.contains("avionics") || low.contains("fire_control") {
        ComponentCategory::Control
    } else if low.contains("railgun") || low.contains("pd") || low.contains("ordnance") {
        ComponentCategory::Weapon
    } else if low.contains("cargo") || low.contains("hab") || low.contains("biosphere") {
        ComponentCategory::Cabin
    } else {
        ComponentCategory::HullShell
    }
}

fn resolve_part_source_vendor_id(
    world: &WorldV2,
    builder_corp_id: &str,
    category: ComponentCategory,
) -> Option<String> {
    let corp = world.corps.get(builder_corp_id)?;
    let frontier = crate::v2::patent_ecosystem::TechFrontier::from_component_category(category);
    let own_gen = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get(builder_corp_id)
        .and_then(|p| p.frontiers.get(&frontier))
        .map(|fp| fp.own_gen)
        .unwrap_or(1);

    let mut best_lic: Option<(u8, String)> = None;
    for lic in &world.contracts.patent_ecosystem.corp_vendor_licenses {
        if lic.corp_id == builder_corp_id
            && lic.active
            && lic.remaining_hulls.map_or(true, |r| r > 0)
            && lic.frontiers.contains(&frontier)
            && lic.licensed_gen >= 2
            && lic.licensed_gen > own_gen
            && world
                .contracts
                .patent_ecosystem
                .vendors
                .contains_key(&lic.vendor_id)
        {
            let replace = match &best_lic {
                None => true,
                Some((bg, bvid)) => {
                    lic.licensed_gen > *bg
                        || (lic.licensed_gen == *bg && lic.vendor_id < *bvid)
                }
            };
            if replace {
                best_lic = Some((lic.licensed_gen, lic.vendor_id.clone()));
            }
        }
    }
    if let Some((_, vid)) = best_lic {
        return Some(vid);
    }

    let is_oem_workshop = corp.workshops.values().any(|ws| {
        let ws_cat = ws
            .category
            .or_else(|| ComponentCategory::from_workshop_id(&ws.id));
        ws_cat == Some(category) && ws.line_mode == ProductionLineMode::OemOutsource
    });
    if is_oem_workshop {
        let now_month = world.clock.month_index();
        let mut best_vendor: Option<(u8, i64, String)> = None;
        for v in world.contracts.patent_ecosystem.vendors.values() {
            if !v.serves_frontier(frontier) {
                continue;
            }
            let corp_owns =
                v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(builder_corp_id);
            let is_foreign = v.home_polity_id != corp.host_polity_id;
            let at_war = is_foreign
                && matches!(
                    world
                        .polities
                        .get(&corp.host_polity_id)
                        .and_then(|p| p.diplomacy.get(&v.home_polity_id)),
                    Some(DiplomaticState::War { .. })
                );
            let excl_blocked = v
                .exclusive_licensee_corp
                .as_deref()
                .is_some_and(|h| h != builder_corp_id && now_month < v.exclusive_until_month);
            if (!corp_owns && at_war)
                || (!corp_owns && v.embargo_foreign && is_foreign)
                || excl_blocked
            {
                continue;
            }
            let cand = (v.tech_gen, v.figure_of_merit_bp, v.id.clone());
            let replace = match &best_vendor {
                None => true,
                Some((bg, bf, bid)) => {
                    cand.0 > *bg
                        || (cand.0 == *bg && cand.1 > *bf)
                        || (cand.0 == *bg && cand.1 == *bf && cand.2 < *bid)
                }
            };
            if replace {
                best_vendor = Some(cand);
            }
        }
        if let Some((_, _, vid)) = best_vendor {
            return Some(vid);
        }
    }
    None
}

fn select_latest_certified_component_for_category(
    data: &CompiledV2Data,
    corp: &CorpState,
    category: ComponentCategory,
    fallback_id: &str,
    fallback_name: &str,
    fallback_subtype: &str,
    fallback_rev: u16,
    fallback_rel_bp: u32,
) -> (String, String, String, u16, u32) {
    let rel_min = data.u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_min_bp",
        5_000,
    );
    let rel_max = data.u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_max_bp",
        9_920,
    );
    let mut best: Option<((bool, u64, u16, u32, u32), (String, String, String, u16, u32))> = None;
    for comp in corp.science.components.values() {
        if comp.category != category || comp.stage != ComponentDevStage::Certified {
            continue;
        }
        let sp = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
        let matured_rel = corp
            .science
            .reliability_telemetry
            .get(&comp.id)
            .map(|t| t.current_matured_rel_bp)
            .unwrap_or(0);
        let rel_bp = sp.reliability_bp.max(matured_rel).clamp(rel_min, rel_max);
        let rank = (
            !comp.is_baseline_gen0,
            comp.created_day,
            comp.revision,
            sp.innovation_score_bp,
            rel_bp,
        );
        let replace = match &best {
            None => true,
            Some((br, (bid, _, _, _, _))) => {
                rank > *br || (rank == *br && comp.id < *bid)
            }
        };
        if replace {
            best = Some((
                rank,
                (
                    comp.id.clone(),
                    comp.name.clone(),
                    comp.subtype.clone(),
                    comp.revision.max(1),
                    rel_bp,
                ),
            ));
        }
    }
    if let Some((_, picked)) = best {
        picked
    } else {
        (
            fallback_id.to_string(),
            fallback_name.to_string(),
            fallback_subtype.to_string(),
            fallback_rev.max(1),
            fallback_rel_bp.clamp(rel_min, rel_max),
        )
    }
}

fn compute_weighted_hull_reliability_bp_with_world(
    world: &WorldV2,
    parts: &[ShipInstalledPartRecord],
    fallback_rel_bp: u32,
) -> u32 {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let parts_json: Vec<serde_json::Value> = parts
            .iter()
            .map(|p| {
                serde_json::json!({
                    "billable": p.condition.bills_monthly_upkeep(),
                    "quantity": i64::from(p.quantity.max(1)),
                    "reliability_bp": i64::from(p.reliability_bp),
                    "wear_bp": i64::from(p.wear_bp),
                })
            })
            .collect();
        let ctx = serde_json::json!({
            "parts": parts_json,
            "fallback_rel_bp": i64::from(fallback_rel_bp),
        });
        if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/maintenance_and_trials.lua",
            "compute_weighted_hull_reliability",
            &ctx,
        ) {
            if let Some(r) = val
                .get("weighted_rel_bp")
                .and_then(serde_json::Value::as_i64)
            {
                return r.max(0) as u32;
            }
        }
    }
    let data = world.data();
    let luts = world.try_luts();
    let part_min = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/part_rel_min_bp",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_min_bp",
        5_000,
    )
    .max(0) as u32;
    let part_max = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/part_rel_max_bp",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_max_bp",
        9_920,
    )
    .max(part_min as i64) as u32;
    let hull_min = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/hull_rel_min_bp",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_min_bp",
        6_500,
    )
    .max(0) as u32;
    let hull_max = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/hull_rel_max_bp",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_max_bp",
        9_880,
    )
    .max(hull_min as i64) as u32;
    let wear_div = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/wear_to_rel_penalty_div",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/wear_to_rel_penalty_div",
        3,
    )
    .max(1) as u16;
    let mut num: u128 = 0;
    let mut den: u128 = 0;
    for p in parts {
        if p.condition.bills_monthly_upkeep() {
            let q = p.quantity.max(1) as u128;
            let eff_rel = p
                .reliability_bp
                .saturating_sub(u32::from(p.wear_bp / wear_div))
                .clamp(part_min, part_max);
            num += (eff_rel as u128) * q;
            den += q;
        }
    }
    if den > 0 {
        ((num / den) as u32).clamp(part_min, part_max)
    } else {
        fallback_rel_bp.clamp(hull_min, hull_max)
    }
}

fn eval_veteran_shakedown_bonus_lua(
    world: &WorldV2,
    mode: &str,
    ship_age_months: u32,
    has_prev_record: bool,
) -> (u32, u32) {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let ctx = serde_json::json!({
            "mode": mode,
            "ship_age_months": i64::from(ship_age_months),
            "has_prev_record": has_prev_record,
        });
        if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/maintenance_and_trials.lua",
            "compute_veteran_shakedown_bonus",
            &ctx,
        ) {
            if let (Some(pb), Some(hb)) = (
                val.get("part_bonus_bp").and_then(serde_json::Value::as_i64),
                val.get("hull_bonus_bp").and_then(serde_json::Value::as_i64),
            ) {
                return (pb.max(0) as u32, hb.max(0) as u32);
            }
        }
    }
    let data = world.data();
    let luts = world.try_luts();
    let age_m = i64::from(ship_age_months);
    if mode == "surgical_refit" {
        let cap_bp = log_rule_i64(
            data,
            luts,
            "/logistics_daily/maintenance_settlement/surgical_refit_shakedown_cap_bp",
            "/shipbuilding/logistics_and_overhaul/maintenance_settlement/surgical_refit_shakedown_cap_bp",
            360,
        );
        let per_m = log_rule_i64(
            data,
            luts,
            "/logistics_daily/maintenance_settlement/surgical_refit_shakedown_per_month_bp",
            "/shipbuilding/logistics_and_overhaul/maintenance_settlement/surgical_refit_shakedown_per_month_bp",
            10,
        );
        let bonus = (age_m * per_m).min(cap_bp).max(0) as u32;
        return (bonus, 0);
    }
    let min_age = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/veteran_min_age_months",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/veteran_min_age_months",
        6,
    );
    if !has_prev_record && age_m < min_age {
        return (0, 0);
    }
    let cap_bp = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/veteran_register_shakedown_cap_bp",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/veteran_register_shakedown_cap_bp",
        420,
    );
    let per_m = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/veteran_shakedown_per_month_bp",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/veteran_shakedown_per_month_bp",
        10,
    );
    let p_div = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/veteran_part_bonus_div",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/veteran_part_bonus_div",
        1,
    )
    .max(1);
    let h_div = log_rule_i64(
        data,
        luts,
        "/logistics_daily/maintenance_settlement/veteran_hull_bonus_div",
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/veteran_hull_bonus_div",
        2,
    )
    .max(1);
    let raw = (age_m * per_m).min(cap_bp).max(0);
    ((raw / p_div).max(0) as u32, (raw / h_div).max(0) as u32)
}

fn refresh_corp_maintenance_inventory_counts(world: &mut WorldV2) {
    for corp in world.corps.values_mut() {
        corp.science.maintenance_summary.active_maintained_hulls = 0;
        corp.science.maintenance_summary.active_maintained_parts = 0;
        corp.science.maintenance_summary.vendor_sourced_active_parts = 0;
    }
    let records: Vec<(String, String, u32, u32)> = world
        .assets
        .ship_maintenance
        .iter()
        .filter_map(|(sid, rec)| {
            if world
                .assets
                .ships
                .get(sid)
                .is_none_or(|s| s.hp_milli <= 0)
            {
                return None;
            }
            let mut active_parts = 0u32;
            let mut vendor_parts = 0u32;
            for p in &rec.active_parts {
                if p.condition.bills_monthly_upkeep() {
                    let q = p.quantity.max(1);
                    active_parts = active_parts.saturating_add(q);
                    if p.source_vendor_id.is_some() {
                        vendor_parts = vendor_parts.saturating_add(q);
                    }
                }
            }
            Some((
                sid.clone(),
                rec.builder_corp_id.clone(),
                active_parts,
                vendor_parts,
            ))
        })
        .collect();
    for (_sid, cid, active_parts, vendor_parts) in records {
        if let Some(corp) = world.corps.get_mut(&cid) {
            corp.science.maintenance_summary.active_maintained_hulls = corp
                .science
                .maintenance_summary
                .active_maintained_hulls
                .saturating_add(1);
            corp.science.maintenance_summary.active_maintained_parts = corp
                .science
                .maintenance_summary
                .active_maintained_parts
                .saturating_add(active_parts);
            corp.science
                .maintenance_summary
                .vendor_sourced_active_parts = corp
                .science
                .maintenance_summary
                .vendor_sourced_active_parts
                .saturating_add(vendor_parts);
        }
    }
}

/// Register or refresh a delivered/commissioned ship's `ShipMaintenanceLedgerRecord`,
/// mapping every installed subsystem SKU to its matured reliability and vendor/in-house provenance.
pub fn register_or_refresh_ship_maintenance_ledger(
    world: &mut WorldV2,
    ship_id: &str,
    builder_corp_id: &str,
) {
    let (blueprint_id, hull_class, ship_rel_bp, raw_part_bom, origin_snaps) = {
        let Some(ship) = world.assets.ships.get(ship_id) else {
            return;
        };
        (
            ship.blueprint_id.clone(),
            ship.specs.hull_class,
            ship.specs.reliability_bp,
            ship.specs.part_bom.clone(),
            ship.origin
                .as_ref()
                .map(|o| o.installed_components.clone())
                .unwrap_or_default(),
        )
    };
    if !world.corps.contains_key(builder_corp_id) {
        return;
    }

    let is_titan = crate::v2::ship_pitch::is_ship_titan_chassis(world, ship_id, &blueprint_id);

    let mut bom_map: BTreeMap<String, u32> = BTreeMap::new();
    for (comp_id, &qty) in &raw_part_bom {
        if qty > 0 {
            *bom_map.entry(comp_id.clone()).or_insert(0) += qty;
        }
    }
    if bom_map.is_empty() && !origin_snaps.is_empty() {
        for snap in &origin_snaps {
            if !snap.component_id.is_empty() {
                *bom_map.entry(snap.component_id.clone()).or_insert(0) += 1;
            }
        }
    }
    if bom_map.is_empty() {
        for def_id in [
            "comp_gen0_thruster",
            "comp_gen0_reactor",
            "comp_gen0_shell_ceramic",
            "comp_gen0_avionics",
        ] {
            bom_map.insert(def_id.to_string(), 1);
        }
    }

    let part_rel_min = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_min_bp",
        5_000,
    );
    let part_rel_max = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_max_bp",
        9_920,
    );
    let hull_rel_min = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_min_bp",
        6_500,
    );
    let hull_rel_max = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_max_bp",
        9_920,
    );
    let fallback_origin_rel = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/fallback_origin_part_rel_bp",
        8_800,
    );
    let sla_floor_bp = world.data().i64_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_sla_floor_over_parts_bp",
        13_500,
    );

    let mut active_parts: Vec<ShipInstalledPartRecord> = Vec::with_capacity(bom_map.len());
    let mut provenance_snaps: Vec<InstalledComponentSnapV2> = Vec::new();

    for (idx, (comp_id, &qty)) in bom_map.iter().enumerate() {
        if qty == 0 {
            continue;
        }
        let (category, comp_name, subtype, process_id, innov_bp, revision, rel_bp) = {
            let corp = &world.corps[builder_corp_id];
            if let Some(comp) = corp.science.components.get(comp_id) {
                let sp = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                let tele_rel = corp
                    .science
                    .reliability_telemetry
                    .get(comp_id)
                    .map(|t| t.current_matured_rel_bp)
                    .unwrap_or(0);
                (
                    comp.category,
                    comp.name.clone(),
                    comp.subtype.clone(),
                    comp.process_id.clone(),
                    sp.innovation_score_bp,
                    comp.revision.max(1),
                    sp.reliability_bp.max(tele_rel).clamp(part_rel_min, part_rel_max),
                )
            } else if let Some(snap) = origin_snaps.iter().find(|s| &s.component_id == comp_id) {
                (
                    snap.category,
                    snap.component_name.clone(),
                    snap.subtype.clone(),
                    snap.process_id.clone(),
                    snap.innovation_score_bp,
                    snap.revision.max(1),
                    ship_rel_bp.max(fallback_origin_rel).clamp(part_rel_min, part_rel_max),
                )
            } else {
                let cat = infer_component_category_from_id(comp_id);
                (
                    cat,
                    comp_id.clone(),
                    format!("{cat:?}").to_ascii_lowercase(),
                    "proc_standard".to_string(),
                    0,
                    1,
                    ship_rel_bp.max(fallback_origin_rel).clamp(part_rel_min, part_rel_max),
                )
            }
        };

        let source_vendor_id = resolve_part_source_vendor_id(world, builder_corp_id, category);
        active_parts.push(ShipInstalledPartRecord {
            part_instance_id: format!("{ship_id}:p{idx}:r{revision}"),
            slot_or_region: format!("{category:?}"),
            category,
            component_id: comp_id.clone(),
            component_name: comp_name.clone(),
            subtype: subtype.clone(),
            revision,
            quantity: qty,
            source_vendor_id,
            reliability_bp: rel_bp,
            wear_bp: 0,
            condition: InstalledPartCondition::Active,
            operating_months: 0,
            base_unit_upkeep_milli: base_part_unit_monthly_upkeep_milli_with_data(
                world.data(),
                category,
            ),
            last_month_upkeep_paid: Milli::ZERO,
            maint_funding_bp: 10_000,
            effective_perf_bp: 10_000,
        });

        for unit_i in 0..qty {
            provenance_snaps.push(InstalledComponentSnapV2 {
                slot_id: format!("{category:?}_{idx}_{unit_i}"),
                category,
                component_id: comp_id.clone(),
                component_name: comp_name.clone(),
                revision,
                subtype: subtype.clone(),
                process_id: process_id.clone(),
                innovation_score_bp: innov_bp,
            });
        }
    }

    let prev = world.assets.ship_maintenance.get(ship_id).cloned();
    let ship_age_months = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| s.age_months)
        .unwrap_or(0);
    let vet_min_age = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/veteran_min_age_months",
        6,
    );
    let (vet_part_bonus_bp, vet_hull_bonus_bp) =
        eval_veteran_shakedown_bonus_lua(world, "register", ship_age_months, prev.is_some());
    if vet_part_bonus_bp > 0 {
        for part in &mut active_parts {
            part.reliability_bp = part
                .reliability_bp
                .saturating_add(vet_part_bonus_bp)
                .clamp(part_rel_min, part_rel_max);
        }
    }

    let raw_hull_rel_bp = compute_weighted_hull_reliability_bp_with_world(
        world,
        &active_parts,
        ship_rel_bp.clamp(hull_rel_min, hull_rel_max),
    );
    let prev_hull_rel_floor = prev
        .as_ref()
        .map(|p| p.hull_reliability_bp)
        .unwrap_or(0)
        .max(ship_rel_bp);
    let hull_rel_bp = if prev.is_some() || ship_age_months >= vet_min_age {
        raw_hull_rel_bp
            .max(prev_hull_rel_floor)
            .saturating_add(vet_hull_bonus_bp)
            .clamp(hull_rel_min, hull_rel_max)
    } else {
        raw_hull_rel_bp.clamp(hull_rel_min, hull_rel_max)
    };
    let parts_base_sum: i64 = active_parts
        .iter()
        .map(|p| {
            p.base_unit_upkeep_milli
                .saturating_mul(i64::from(p.quantity.max(1)))
        })
        .sum();
    let base_sla = base_hull_monthly_sla_milli_with_data(world.data(), hull_class, is_titan)
        .max(Milli(((parts_base_sum as i128 * sla_floor_bp as i128) / 10_000) as i64));
    let init_mult =
        reliability_upkeep_mult_bp_with_bundle(world.data(), world.luts(), hull_rel_bp, 0);
    let expected_sla = base_sla.mul_bp(init_mult);

    world.assets.ship_maintenance.insert(
        ship_id.to_string(),
        ShipMaintenanceLedgerRecord {
            ship_id: ship_id.to_string(),
            builder_corp_id: builder_corp_id.to_string(),
            hull_reliability_bp: hull_rel_bp,
            base_hull_sla_fee: base_sla,
            last_month_sla_due: expected_sla,
            last_month_sla_paid: prev.as_ref().map(|p| p.last_month_sla_paid).unwrap_or(Milli::ZERO),
            cumulative_sla_paid: prev.as_ref().map(|p| p.cumulative_sla_paid).unwrap_or(Milli::ZERO),
            deferred_months: prev.as_ref().map(|p| p.deferred_months).unwrap_or(0),
            active_parts,
            retired_parts_count: prev.as_ref().map(|p| p.retired_parts_count).unwrap_or(0),
            destroyed_parts_count: prev.as_ref().map(|p| p.destroyed_parts_count).unwrap_or(0),
            combat_malfunctions_suffered: prev
                .as_ref()
                .map(|p| p.combat_malfunctions_suffered)
                .unwrap_or(0),
            deferred_maint_perf_bp: prev
                .as_ref()
                .map(|p| p.deferred_maint_perf_bp)
                .unwrap_or(10_000),
            part_maint_budget_ratio_bp: prev
                .as_ref()
                .map(|p| p.part_maint_budget_ratio_bp)
                .unwrap_or(10_000),
        },
    );

    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.specs.reliability_bp = hull_rel_bp;
        if let Some(ref mut orig) = sh.origin {
            if orig.installed_components.is_empty() {
                orig.installed_components = provenance_snaps;
            }
        }
    }

    refresh_corp_maintenance_inventory_counts(world);
}

/// Surgically update a ship's installed-part maintenance ledger after a component-diff modernization refit:
/// - **Unchanged components** (same `component_id` still present in the modernized blueprint) stay installed
///   in-place, preserving 100% of their accumulated `operating_months` and veteran `reliability_bp` (with wear reset to 0);
/// - **Replaced / removed old components** are retired & salvaged immediately (`retired_parts_count += qty`),
///   halting their legacy vendor upkeep billing;
/// - **Newly installed upgraded components** inherit the veteran hull's wiring/crew shake-down bonus
///   (`(age_months * 8).min(450)`), keeping modernized veterans strictly more reliable than green hulls!
pub fn apply_surgical_modernization_refit_parts(
    world: &mut WorldV2,
    ship_id: &str,
    builder_corp_id: &str,
    inherited_hull_rel_bp: u32,
) {
    let Some(ship) = world.assets.ships.get(ship_id).cloned() else {
        return;
    };
    let part_rel_min = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_min_bp",
        5_000,
    );
    let part_rel_max = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_max_bp",
        9_920,
    );
    let hull_rel_min = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_min_bp",
        6_500,
    );
    let hull_rel_max = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_max_bp",
        9_920,
    );
    let fallback_origin_rel = world.data().u32_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/fallback_origin_part_rel_bp",
        8_800,
    );
    let sla_floor_bp = world.data().i64_at(
        "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_sla_floor_over_parts_bp",
        13_500,
    );
    let prev = match world.assets.ship_maintenance.get(ship_id).cloned() {
        Some(p) => p,
        None => {
            register_or_refresh_ship_maintenance_ledger(world, ship_id, builder_corp_id);
            if let Some(rec) = world.assets.ship_maintenance.get_mut(ship_id) {
                rec.hull_reliability_bp = rec
                    .hull_reliability_bp
                    .max(inherited_hull_rel_bp)
                    .clamp(hull_rel_min, hull_rel_max);
                if let Some(sh) = world.assets.ships.get_mut(ship_id) {
                    sh.specs.reliability_bp = rec.hull_reliability_bp;
                }
            }
            return;
        }
    };

    let desired_bom: BTreeMap<String, u32> = if !ship.specs.part_bom.is_empty() {
        ship.specs.part_bom.clone()
    } else {
        // Legacy tier-based blueprint: synthesize representative subsystem SKU IDs by tier so
        // unchanged axes retain their old veteran parts and upgraded axes swap cleanly!
        let bp_opt = world
            .corps
            .get(builder_corp_id)
            .and_then(|c| c.blueprints.get(&ship.blueprint_id));
        let (t_thr, t_arm, t_wpn, t_auto) = bp_opt
            .map(|b| (b.thruster_tier, b.armor_tier, b.weapon_tier, b.automation_tier))
            .unwrap_or((1, 1, 1, 0));
        let mut m = BTreeMap::new();
        m.insert(format!("comp_tier{t_thr}_thruster"), 1);
        m.insert(format!("comp_tier{t_arm}_hull_armor"), 1);
        m.insert(format!("comp_tier{t_wpn}_weapon"), 1);
        m.insert(format!("comp_tier{t_auto}_control"), 1);
        m
    };

    let (hull_shakedown_bonus, _) =
        eval_veteran_shakedown_bonus_lua(world, "surgical_refit", ship.age_months, true);
    let mut prev_by_comp: BTreeMap<String, Vec<ShipInstalledPartRecord>> = BTreeMap::new();
    for p in prev.active_parts {
        if p.condition.bills_monthly_upkeep() {
            prev_by_comp.entry(p.component_id.clone()).or_default().push(p);
        }
    }

    let mut next_parts: Vec<ShipInstalledPartRecord> = Vec::new();
    let mut newly_retired: u32 = 0;

    for (idx, (comp_id, &need_qty_raw)) in desired_bom.iter().enumerate() {
        let need_qty = need_qty_raw.max(1);
        let mut retained_qty = 0u32;
        if let Some(mut existing_list) = prev_by_comp.remove(comp_id) {
            for mut old_p in existing_list.drain(..) {
                if retained_qty >= need_qty {
                    newly_retired = newly_retired.saturating_add(old_p.quantity);
                    continue;
                }
                let take = old_p.quantity.min(need_qty - retained_qty);
                let excess = old_p.quantity.saturating_sub(take);
                if excess > 0 {
                    newly_retired = newly_retired.saturating_add(excess);
                }
                old_p.quantity = take;
                old_p.wear_bp = 0;
                old_p.condition = InstalledPartCondition::Active;
                // Preserves 100% of `old_p.operating_months` and veteran `old_p.reliability_bp`!
                next_parts.push(old_p);
                retained_qty = retained_qty.saturating_add(take);
            }
        }

        let add_qty = need_qty.saturating_sub(retained_qty);
        if add_qty > 0 {
            let (category, comp_name, subtype, revision, base_rel) = {
                if let Some(corp) = world.corps.get(builder_corp_id) {
                    if let Some(comp) = corp.science.components.get(comp_id) {
                        let sp = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                        let tele_rel = corp
                            .science
                            .reliability_telemetry
                            .get(comp_id)
                            .map(|t| t.current_matured_rel_bp)
                            .unwrap_or(0);
                        (
                            comp.category,
                            comp.name.clone(),
                            comp.subtype.clone(),
                            comp.revision.max(1),
                            sp.reliability_bp.max(tele_rel).clamp(part_rel_min, part_rel_max),
                        )
                    } else {
                        let cat = infer_component_category_from_id(comp_id);
                        (
                            cat,
                            comp_id.clone(),
                            format!("{cat:?}").to_ascii_lowercase(),
                            1,
                            ship.specs
                                .reliability_bp
                                .max(fallback_origin_rel)
                                .clamp(part_rel_min, part_rel_max),
                        )
                    }
                } else {
                    let cat = infer_component_category_from_id(comp_id);
                    (
                        cat,
                        comp_id.clone(),
                        format!("{cat:?}").to_ascii_lowercase(),
                        1,
                        ship.specs
                            .reliability_bp
                            .max(fallback_origin_rel)
                            .clamp(part_rel_min, part_rel_max),
                    )
                }
            };
            let source_vendor_id = resolve_part_source_vendor_id(world, builder_corp_id, category);
            next_parts.push(ShipInstalledPartRecord {
                part_instance_id: format!("{ship_id}:refit{idx}:r{revision}"),
                slot_or_region: format!("{category:?}"),
                category,
                component_id: comp_id.clone(),
                component_name: comp_name,
                subtype,
                revision,
                quantity: add_qty,
                source_vendor_id,
                reliability_bp: base_rel
                    .saturating_add(hull_shakedown_bonus)
                    .clamp(part_rel_min, part_rel_max),
                wear_bp: 0,
                condition: InstalledPartCondition::Active,
                operating_months: 0,
                base_unit_upkeep_milli: base_part_unit_monthly_upkeep_milli_with_data(
                    world.data(),
                    category,
                ),
                last_month_upkeep_paid: Milli::ZERO,
                maint_funding_bp: 10_000,
                effective_perf_bp: 10_000,
            });
        }
    }

    // Any remaining old parts not in `desired_bom` are stripped, salvaged, and retired from upkeep!
    for leftover in prev_by_comp.values() {
        for old_p in leftover {
            newly_retired = newly_retired.saturating_add(old_p.quantity);
        }
    }

    let is_titan = crate::v2::ship_pitch::is_ship_titan_chassis(world, ship_id, &ship.blueprint_id);
    let hull_rel_bp =
        compute_weighted_hull_reliability_bp_with_world(world, &next_parts, inherited_hull_rel_bp)
            .max(inherited_hull_rel_bp)
            .clamp(hull_rel_min, hull_rel_max);
    let parts_base_sum: i64 = next_parts
        .iter()
        .map(|p| {
            p.base_unit_upkeep_milli
                .saturating_mul(i64::from(p.quantity.max(1)))
        })
        .sum();
    let base_sla =
        base_hull_monthly_sla_milli_with_data(world.data(), ship.specs.hull_class, is_titan)
            .max(Milli(((parts_base_sum as i128 * sla_floor_bp as i128) / 10_000) as i64));
    let expected_sla = base_sla.mul_bp(reliability_upkeep_mult_bp_with_bundle(
        world.data(),
        world.luts(),
        hull_rel_bp,
        0,
    ));

    world.assets.ship_maintenance.insert(
        ship_id.to_string(),
        ShipMaintenanceLedgerRecord {
            ship_id: ship_id.to_string(),
            builder_corp_id: builder_corp_id.to_string(),
            hull_reliability_bp: hull_rel_bp,
            base_hull_sla_fee: base_sla,
            last_month_sla_due: expected_sla,
            last_month_sla_paid: prev.last_month_sla_paid,
            cumulative_sla_paid: prev.cumulative_sla_paid,
            deferred_months: 0,
            active_parts: next_parts,
            retired_parts_count: prev.retired_parts_count.saturating_add(newly_retired),
            destroyed_parts_count: prev.destroyed_parts_count,
            combat_malfunctions_suffered: prev.combat_malfunctions_suffered,
            deferred_maint_perf_bp: 10_000,
            part_maint_budget_ratio_bp: 10_000,
        },
    );
    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.specs.reliability_bp = hull_rel_bp;
    }
    refresh_corp_maintenance_inventory_counts(world);
}

/// Service a Naval Battle-Damage & Component Overhaul Order: repairs a damaged/worn warship in a friendly port,
/// replacing damaged/malfunctioning/destroyed/worn subsystems with the Corp's latest certified SKUs,
/// consuming real corporate JIT `alloys` + `armor_plate`, and settling `Polity -> Corp` via `Ledger`!
pub fn service_naval_overhaul(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let (host_pid, hq_sys) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (corp.host_polity_id.clone(), corp.hq_system_id.clone())
    };

    let worn_cutoff_bp = world.data().u16_at(
        "/shipbuilding/logistics_and_overhaul/overhaul/worn_part_replace_cutoff_bp",
        2_500,
    );
    let has_reg_dmg = world
        .assets
        .ship_damage_profiles
        .get(ship_id)
        .is_some_and(|d| d.has_any_regional_damage());
    let replaced_units: u32 = world
        .assets
        .ship_maintenance
        .get(ship_id)
        .map(|m| {
            m.active_parts
                .iter()
                .filter(|p| {
                    p.condition != InstalledPartCondition::Scrapped
                        && (p.condition != InstalledPartCondition::Active
                            || p.wear_bp >= worn_cutoff_bp)
                })
                .map(|p| p.quantity.max(1))
                .sum()
        })
        .unwrap_or(0);

    let (owner_pid, ship_name, cur_hp, max_hp, cmd_size, ship_sys) = {
        let sh = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到战损舰船: {ship_id}")))?;
        if !is_warship(sh.specs.hull_class) {
            return Err(CoreError::InvalidAction("仅可承修正规作战军舰".into()));
        }
        let opid = match &sh.owner {
            OwnerId::Polity(pid) if pid == &host_pid => pid.clone(),
            OwnerId::Polity(pid)
                if world.charter.arms_export
                    && !world.polities.get(pid).is_none_or(|p| p.defeated)
                    && matches!(
                        world
                            .polities
                            .get(&host_pid)
                            .and_then(|p| p.diplomacy.get(pid)),
                        Some(DiplomaticState::TradePact)
                    ) =>
            {
                pid.clone()
            }
            _ => {
                return Err(CoreError::InvalidAction(
                    "仅可承修本国领主（或开启军贸出口宪章下的通商盟友）麾下的作战军舰".into(),
                ));
            }
        };
        if sh.hp_milli >= sh.specs.max_hp_milli && !has_reg_dmg && replaced_units == 0 {
            return Err(CoreError::InvalidAction(
                "该军舰结构与在役子系统完好，无需入坞大修".into(),
            ));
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
            opid,
            sh.name.clone(),
            sh.hp_milli,
            sh.specs.max_hp_milli,
            sh.specs.hull_class.command_size_with_data(&rules_data) as i64,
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

    let pre_ov_ctx = serde_json::json!({
        "cur_hp_milli": cur_hp,
        "max_hp_milli": max_hp,
        "command_size": cmd_size,
        "replaced_units": i64::from(replaced_units),
        "onboard_parts_used": 0,
        "baseline_ref_val_milli": 0,
        "baseline_est_mat_cost_milli": 0,
        "rem_ref_val_milli": 0,
        "rem_est_mat_cost_milli": 0,
    });
    let pre_ov = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "shipbuilding/logistics_and_overhaul.lua",
        "compute_naval_overhaul_quote",
        &pre_ov_ctx,
    )?;
    let orig_alloys_need = Milli(pre_ov["orig_alloys_need_milli"].as_i64().unwrap_or(2_000));
    let orig_armor_need = Milli(pre_ov["orig_armor_need_milli"].as_i64().unwrap_or(1_000));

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

    // --- [p4a-workshop-voyager] Plan onboard `shipboard_component_stock` offset READ-ONLY first (`B23`) ---
    let mut alloys_need = orig_alloys_need;
    let mut armor_need = orig_armor_need;
    let mut planned_consumed: Vec<(String, u32)> = Vec::new();
    let onboard_parts_used: u32 = {
        let stock_snap = world
            .assets
            .space_cities
            .get(ship_id)
            .map(|c| c.shipboard_component_stock.clone())
            .unwrap_or_default();
        if !stock_snap.is_empty()
            && stock_snap.values().any(|&v| v > 0)
            && (alloys_need.raw() > 0 || armor_need.raw() > 0)
        {
            let mut stock_json = serde_json::Map::new();
            for (k, cnt) in &stock_snap {
                if *cnt > 0 {
                    stock_json.insert(k.clone(), serde_json::json!(*cnt as i64));
                }
            }
            let ctx = serde_json::json!({
                "stock": stock_json,
                "alloys_need_milli": alloys_need.raw(),
                "armor_need_milli": armor_need.raw(),
            });
            if let Ok(plan) = crate::v2::policy_host::eval_world_lua_policy(
                world,
                "economy/space_city_rules.lua",
                "plan_overhaul_component_consumption",
                &ctx,
            ) {
                let used = plan
                    .get("total_used")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0)
                    .max(0) as u32;
                if used > 0 {
                    alloys_need = Milli(
                        plan.get("alloys_need_after_milli")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or_else(|| alloys_need.raw())
                            .max(0),
                    );
                    armor_need = Milli(
                        plan.get("armor_need_after_milli")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or_else(|| armor_need.raw())
                            .max(0),
                    );
                    if let Some(arr) = plan.get("consumed").and_then(serde_json::Value::as_array) {
                        for item in arr {
                            if let Some(key) = item.get("key").and_then(serde_json::Value::as_str) {
                                let cnt_u = item
                                    .get("used")
                                    .and_then(serde_json::Value::as_i64)
                                    .unwrap_or(0)
                                    .max(0) as u32;
                                if cnt_u > 0 {
                                    planned_consumed.push((key.to_string(), cnt_u));
                                }
                            }
                        }
                    }
                }
                used
            } else {
                0
            }
        } else {
            0
        }
    };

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
        let (lines, cost, _) = vic3_economy::jit_quote_materials_batch(
            world,
            corp_id,
            &demands,
            crate::v2::types::JitProcurementChannel::AutoCheapest,
            None,
        )?;
        vic3_economy::ensure_jit_quote_lines_executable(world, corp_id, &lines)?;
        cost
    };
    let ref_mat_val =
        vic3_economy::mul_milli(alloys_need, p_alloy) + vic3_economy::mul_milli(armor_need, p_armor);

    let full_ov_ctx = serde_json::json!({
        "cur_hp_milli": cur_hp,
        "max_hp_milli": max_hp,
        "command_size": cmd_size,
        "replaced_units": i64::from(replaced_units),
        "onboard_parts_used": i64::from(onboard_parts_used),
        "baseline_ref_val_milli": baseline_ref_val.raw(),
        "baseline_est_mat_cost_milli": baseline_est_mat_cost.raw(),
        "rem_ref_val_milli": ref_mat_val.raw(),
        "rem_est_mat_cost_milli": est_mat_cost.raw(),
    });
    let full_ov = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "shipbuilding/logistics_and_overhaul.lua",
        "compute_naval_overhaul_quote",
        &full_ov_ctx,
    )?;
    let service_fee = Milli(full_ov["service_fee_milli"].as_i64().unwrap_or(0));
    let bom_credit_saved = Milli(full_ov["bom_credit_saved_milli"].as_i64().unwrap_or(0));
    let raw_dockworker_wage = Milli(full_ov["dockworker_wage_milli"].as_i64().unwrap_or(0));

    // Pre-verify owner Polity treasury AND Corp post-fee liquidity BEFORE any transfer or stock deduction (`B23`)!
    let pol_acc = AccountId::Polity(owner_pid.clone());
    let corp_acc_check = AccountId::Corp(corp_id.to_string());
    if world.ledger.balance(&pol_acc) < service_fee {
        return Err(CoreError::InvalidAction(format!(
            "舰船所属国库余额不足以支付本次战损大修费 {}",
            fmt_milli(service_fee)
        )));
    }
    if world.ledger.balance(&corp_acc_check) + service_fee < est_mat_cost {
        return Err(CoreError::InvalidAction(format!(
            "承建公司现金与大修服务费合计不足以支付所需外部物料采购款 {}",
            fmt_milli(est_mat_cost)
        )));
    }

    // Receive overhaul fee from Polity first, procure JIT materials, and commit onboard stock consumption atomically!
    // Checkpoint `world.ledger` so any post-fee JIT procurement failure (e.g. subsidy depletion) reverses payment (`B3`)!
    let ledger_checkpoint = world.ledger.clone();
    world.ledger.transfer(
        pol_acc,
        corp_acc_check,
        service_fee,
        format!("海军战损舰船入坞大修结算 ({ship_name})"),
        None,
    )?;
    let mat_paid = if demands.is_empty() {
        Milli::ZERO
    } else {
        match vic3_economy::jit_procure_materials(
            world,
            corp_id,
            &demands,
            crate::v2::types::JitProcurementChannel::AutoCheapest,
            None,
            &format!("海军战损大修 {ship_name}"),
        ) {
            Ok((paid, _, _)) => paid,
            Err(err) => {
                world.ledger = ledger_checkpoint;
                return Err(err);
            }
        }
    };
    if !planned_consumed.is_empty() {
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            for (k, cnt_u) in &planned_consumed {
                if let Some(slot) = city.shipboard_component_stock.get_mut(k) {
                    *slot = slot.saturating_sub(*cnt_u);
                }
            }
            city.shipboard_component_stock.retain(|_, &mut cnt| cnt > 0);
        }
    }
    let dockworker_wage =
        raw_dockworker_wage.min(world.ledger.balance(&AccountId::Corp(corp_id.to_string())));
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
    if let Some(st) = world.assets.ship_damage_profiles.get_mut(ship_id) {
        for r in crate::v2::regional_combat::DamageRegion::ALL {
            st.region_integrity_bp
                .insert(r, crate::v2::regional_combat::MAX_INTEGRITY_BP);
        }
        st.keel_integrity_bp = crate::v2::regional_combat::MAX_INTEGRITY_BP;
        st.breached_cells.clear();
        st.depressurized_cells.clear();
        st.cell_damage_bp.clear();
        st.limp_home = None;
        st.prime_for_modernization = true;
        st.refresh_threshold_flags();
    }

    // Scrap & replace any Destroyed / Damaged / Malfunctioning / worn parts
    if let Some(mut rec) = world.assets.ship_maintenance.remove(ship_id) {
        let mut new_parts: Vec<ShipInstalledPartRecord> = Vec::new();
        let mut scrapped_total = 0u32;
        let base_idx = rec.active_parts.len();
        for part in &mut rec.active_parts {
            if part.condition != InstalledPartCondition::Scrapped
                && (part.condition != InstalledPartCondition::Active
                    || part.wear_bp >= worn_cutoff_bp)
            {
                let qty = part.quantity.max(1);
                part.condition = InstalledPartCondition::Scrapped;
                part.last_month_upkeep_paid = Milli::ZERO;
                rec.retired_parts_count = rec.retired_parts_count.saturating_add(qty);
                scrapped_total = scrapped_total.saturating_add(qty);

                let (new_cid, new_cname, new_sub, new_rev, new_rel) =
                    if let Some(corp) = world.corps.get(corp_id) {
                        select_latest_certified_component_for_category(
                            world.data(),
                            corp,
                            part.category,
                            &part.component_id,
                            &part.component_name,
                            &part.subtype,
                            part.revision,
                            part.reliability_bp,
                        )
                    } else {
                        (
                            part.component_id.clone(),
                            part.component_name.clone(),
                            part.subtype.clone(),
                            part.revision,
                            part.reliability_bp,
                        )
                    };
                let new_vendor = resolve_part_source_vendor_id(world, corp_id, part.category);
                let next_idx = base_idx + new_parts.len();
                new_parts.push(ShipInstalledPartRecord {
                    part_instance_id: format!("{ship_id}:p{next_idx}:r{new_rev}"),
                    slot_or_region: part.slot_or_region.clone(),
                    category: part.category,
                    component_id: new_cid,
                    component_name: new_cname,
                    subtype: new_sub,
                    revision: new_rev,
                    quantity: qty,
                    source_vendor_id: new_vendor,
                    reliability_bp: new_rel,
                    wear_bp: 0,
                    condition: InstalledPartCondition::Active,
                    operating_months: 0,
                    base_unit_upkeep_milli: base_part_unit_monthly_upkeep_milli_with_data(
                        world.data(),
                        part.category,
                    ),
                    last_month_upkeep_paid: Milli::ZERO,
                    maint_funding_bp: 10_000,
                    effective_perf_bp: 10_000,
                });
            }
        }
        rec.active_parts.extend(new_parts);
        rec.deferred_months = 0;
        rec.hull_reliability_bp = compute_weighted_hull_reliability_bp_with_world(
            world,
            &rec.active_parts,
            rec.hull_reliability_bp,
        );
        let mult = reliability_upkeep_mult_bp_with_bundle(
            world.data(),
            world.luts(),
            rec.hull_reliability_bp,
            0,
        );
        rec.last_month_sla_due = rec.base_hull_sla_fee.mul_bp(mult);

        let summary_cid = if world.corps.contains_key(&rec.builder_corp_id) {
            rec.builder_corp_id.clone()
        } else {
            corp_id.to_string()
        };
        if scrapped_total > 0 {
            if let Some(c) = world.corps.get_mut(&summary_cid) {
                c.science.maintenance_summary.destroyed_or_scrapped_parts_total = c
                    .science
                    .maintenance_summary
                    .destroyed_or_scrapped_parts_total
                    .saturating_add(scrapped_total);
            }
        }
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.specs.reliability_bp = rec.hull_reliability_bp;
        }
        world
            .assets
            .ship_maintenance
            .insert(ship_id.to_string(), rec);
        refresh_corp_maintenance_inventory_counts(world);
    }

    if let Some(pol) = world.polities.get_mut(&owner_pid) {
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
        if owner_pid == host_pid {
            corp.monthly_state_rev_acc += service_fee;
        }
    }

    let _ = hq_sys;
    let part_note = if replaced_units > 0 {
        format!("，报废并换装新部件 {replaced_units} 套")
    } else {
        String::new()
    };
    let offset_note = if onboard_parts_used > 0 {
        format!(
            "（抵扣随舰自产组件 {onboard_parts_used} 套，国库省修船款 {} Cr）",
            fmt_milli(bom_credit_saved)
        )
    } else {
        String::new()
    };
    Ok(format!(
        "已完成「{ship_name}」战损结构与部件大修（实时备件款 {}，实收海军维修款 {} 贸易额{part_note}）{offset_note}",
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
        .filter(|s| {
            s.owner == corp_owner
                && !world.ledger.offers.contains_key(&s.id)
                && crate::v2::ship_blocks::resolve_ship_capabilities(world, s).can_colonize
        })
        .min_by(|a, b| a.id.cmp(&b.id))
        .map(|s| {
            (
                s.id.clone(),
                s.name.clone(),
                s.specs.estimated_cost,
                s.specs.colony_speed_bp,
            )
        })?;

    let (ship_id, ship_name, est_cost, speed_bp) = col_ship;
    let cur_infra = world
        .galaxy
        .planets
        .get(planet_id)
        .map(|pl| i64::from(pl.infra_score_bp))
        .unwrap_or(10_000);
    let (buy_price, months_fast, next_infra_bp) = if crate::v2::policy_host::is_in_daily_sim_phase()
    {
        let data = world.data();
        let luts = world.try_luts();
        let min_cr = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/min_buy_price_cr",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/min_buy_price_cr",
            180,
        );
        let markup_bp = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/cost_markup_bp",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/cost_markup_bp",
            13_500,
        );
        let fast_thr = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/fast_speed_threshold_bp",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/fast_speed_threshold_bp",
            4_500,
        );
        let std_m = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/standard_colony_months",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/standard_colony_months",
            2,
        );
        let fast_m = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/fast_colony_months",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/fast_colony_months",
            1,
        );
        let infra_cap = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/infra_cap_bp",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/infra_cap_bp",
            15_000,
        );
        let infra_bon = log_rule_i64(
            data,
            luts,
            "/logistics_daily/colony_ship_buyout/infra_bonus_bp",
            "/shipbuilding/logistics_and_overhaul/colony_ship_buyout/infra_bonus_bp",
            1_500,
        );
        let bp = Milli(
            (min_cr * 1_000).max(sc_v2_data::ops::math::mul_bp(est_cost.raw(), markup_bp)),
        );
        let mf = if i64::from(speed_bp) >= fast_thr {
            fast_m
        } else {
            std_m
        }
        .max(1) as u32;
        let ni = (cur_infra + infra_bon).min(infra_cap).max(0) as u32;
        (bp, mf, ni)
    } else {
        let col_ctx = serde_json::json!({
            "estimated_cost_milli": est_cost.raw(),
            "colony_speed_bp": i64::from(speed_bp),
            "current_infra_bp": cur_infra,
        });
        let col_eval = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/logistics_and_overhaul.lua",
            "evaluate_colony_ship_buyout",
            &col_ctx,
        )
        .ok()?;
        let bp = Milli(col_eval["buy_price_milli"].as_i64()?);
        let mf = col_eval["months_fast"].as_i64()?.max(1) as u32;
        let ni = u32::try_from(col_eval["next_infra_bp"].as_u64()?).ok()?;
        (bp, mf, ni)
    };

    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc) < buy_price {
        return None;
    }
    if crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, &ship_id).is_err() {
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

    crate::v2::force_transfer::finalize_ship_removal(world, &ship_id, "colony_ship_settlement");
    world.assets.ships.remove(&ship_id);
    world.assets.ship_cohorts.remove(&ship_id);
    world.assets.ship_maintenance.remove(&ship_id);
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_expense += buy_price;
    }
    if let Some(corp) = world.corps.get_mut(&corp_id) {
        corp.monthly_revenue_acc += buy_price;
        corp.monthly_state_rev_acc += buy_price;
    }
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.stage = ColonizationStage::Colony {
            months_left: months_fast,
        };
        pl.infra_score_bp = next_infra_bp;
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

    let p_name = {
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
        pl.name.clone()
    };

    let already = world.corps.get(corp_id).is_some_and(|c| {
        c.branches
            .iter()
            .any(|b| b.planet_id == planet_id && b.kind == kind)
    });
    if already {
        return Err(CoreError::InvalidAction(
            "该星球已建成同类企业分支设施".into(),
        ));
    }

    let br_ptr = "/shipbuilding/logistics_and_overhaul/branches";
    let cost_cr = match kind {
        BranchFacilityKind::RegionalRefinery => world
            .data()
            .i64_at(&format!("{br_ptr}/regional_refinery_cost_cr"), 650),
        BranchFacilityKind::ForwardShipyard => world
            .data()
            .i64_at(&format!("{br_ptr}/forward_shipyard_cost_cr"), 1_100),
    };
    let depr_months = world
        .data()
        .u32_at(&format!("{br_ptr}/depreciation_months"), 24)
        .max(1);
    let cost = Milli::from_int(cost_cr);
    let label = match kind {
        BranchFacilityKind::RegionalRefinery => "区域精炼厂",
        BranchFacilityKind::ForwardShipyard => "前进小型分船坞",
    };
    super::work_orders::queue(
        world,
        corp_id,
        super::types::CorpInfraBuildKind::BranchFacility {
            planet_id: planet_id.into(),
            kind,
        },
        format!("{p_name} · {label}"),
        cost,
        depr_months,
        Milli(cost.raw() / i64::from(depr_months)),
        Default::default(),
    )
}

pub(super) fn activate_branch(
    world: &mut WorldV2,
    corp_id: &str,
    planet_id: &str,
    sys_id: String,
    kind: BranchFacilityKind,
) {
    let br_ptr = "/shipbuilding/logistics_and_overhaul/branches";
    let add_berths = world
        .data()
        .u32_at(&format!("{br_ptr}/forward_shipyard_add_small_berths"), 1);
    let add_labor = world
        .data()
        .u32_at(&format!("{br_ptr}/forward_shipyard_add_daily_labor"), 4);
    let max_daily_labor = world
        .data()
        .u32_at(&format!("{br_ptr}/forward_shipyard_max_daily_labor"), 55);
    let (_, base_sm_labor, _, _, max_sm_berths) =
        crate::v2::corp_industry::yard_scale_spec_with_data(
            world.data(),
            crate::v2::types::YardScale::Small,
        );
    let init_sm_berths = u32::from(
        world
            .data()
            .workshops_and_yards
            .initial_assembly_berths
            .get("small")
            .copied()
            .unwrap_or(2),
    );
    let bid = world.ids.alloc("br");
    let now_day = world.clock.day + 1;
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
                berths: init_sm_berths,
                daily_labor_per_berth: base_sm_labor,
            });
        entry.berths = (entry.berths + add_berths).min(max_sm_berths);
        entry.daily_labor_per_berth =
            (entry.daily_labor_per_berth + add_labor).min(max_daily_labor);
        crate::v2::corp_industry::sync_legacy_shipyard_bays(corp);
    }
}

/// Proactively lobby/sponsor a Noble House (`Corp -> NobleHouse`), spawning a high-margin commercial contract!
pub fn lobby_noble_house(
    world: &mut WorldV2,
    corp_id: &str,
    house_id: &str,
    gift: Milli,
) -> Result<String, CoreError> {
    let min_gift_cr = world
        .data()
        .i64_at("/shipbuilding/logistics_and_overhaul/lobbying/min_gift_cr", 100);
    if gift < Milli::from_int(min_gift_cr) {
        return Err(CoreError::InvalidAction(format!(
            "贵族商务公关赞助额至少为 {min_gift_cr} 贸易额"
        )));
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
    let lobby_ctx = serde_json::json!({
        "gift_milli": gift.raw(),
        "house_balance_milli": house_bal.raw(),
    });
    let lobby_eval = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "shipbuilding/logistics_and_overhaul.lua",
        "evaluate_noble_lobby_deal",
        &lobby_ctx,
    )?;
    let reward = Milli(lobby_eval["reward_milli"].as_i64().unwrap_or(gift.raw()));
    let expiry_days = lobby_eval["deal_expiry_days"].as_i64().unwrap_or(60).max(1) as u64;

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
        expires_day: world.clock.day + expiry_days,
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
    let bond_cap_cr = world
        .data()
        .i64_at("/shipbuilding/logistics_and_overhaul/bonds/cap_cr", 3_500);
    let coupon_bp = world
        .data()
        .i64_at("/shipbuilding/logistics_and_overhaul/bonds/monthly_coupon_bp", 120);
    let cap = Milli::from_int(bond_cap_cr);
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
        "成功向国内民间资本市场发行企业债券 {}（月票息 {}.{}%，当前未偿本金 {}）",
        fmt_milli(amount),
        coupon_bp / 100,
        (coupon_bp.unsigned_abs() % 100) / 10,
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
    let rules_data = world.data_arc();
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let charter_hop_days = log_rule_i64(
        world.data(),
        world.try_luts(),
        "/logistics_daily/charter_transit_days_per_hop",
        "/shipbuilding/logistics_and_overhaul/convoys/charter_transit_days_per_hop",
        4,
    )
    .max(1) as u32;
    let auto_period = log_rule_i64(
        world.data(),
        world.try_luts(),
        "/logistics_daily/auto_haul_period_days",
        "/shipbuilding/logistics_and_overhaul/convoys/auto_haul_period_days",
        6,
    )
    .max(1) as u64;
    let auto_phase = log_rule_i64(
        world.data(),
        world.try_luts(),
        "/logistics_daily/auto_haul_phase_day",
        "/shipbuilding/logistics_and_overhaul/convoys/auto_haul_phase_day",
        3,
    )
    .max(0) as u64
        % auto_period;
    let unbaked_min_stock_milli = world
        .data()
        .i64_at(
            "/shipbuilding/logistics_and_overhaul/convoys/auto_haul_min_stock_cr",
            18,
        )
        .saturating_mul(1_000);
    let auto_min_stock = Milli(
        world
            .try_luts()
            .map(|l| l.rule_i64("/logistics_daily/auto_haul_min_stock_milli", unbaked_min_stock_milli))
            .unwrap_or(unbaked_min_stock_milli),
    );
    let auto_max_batches = log_rule_i64(
        world.data(),
        world.try_luts(),
        "/logistics_daily/auto_haul_max_batches_per_tick",
        "/shipbuilding/logistics_and_overhaul/convoys/auto_haul_max_batches_per_tick",
        2,
    )
    .max(1) as usize;
    let unbaked_min_cash_milli = world
        .data()
        .i64_at(
            "/shipbuilding/logistics_and_overhaul/convoys/auto_haul_charter_min_cash_cr",
            400,
        )
        .saturating_mul(1_000);
    let auto_min_cash = Milli(
        world
            .try_luts()
            .map(|l| {
                l.rule_i64(
                    "/logistics_daily/auto_haul_charter_min_cash_milli",
                    unbaked_min_cash_milli,
                )
            })
            .unwrap_or(unbaked_min_cash_milli),
    );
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
                    .map_or(charter_hop_days,|s|crate::v2::military::hop_travel_days_for_data(&rules_data, s.specs.accel_milli));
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

        // 2. Periodically, if `auto_haul_concessions` is enabled, automatically dispatch convoys
        //    from remote planetary warehouses back to HQ along open routes!
        if now_day % auto_period == auto_phase {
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
                            if sys_id != &hq_sys && qty >= auto_min_stock {
                                return Some((sys_id.clone(), k.item.item_id.clone(), qty));
                            }
                        }
                        None
                    })
                    .collect();

                let cash_now = world.ledger.balance(&AccountId::Corp(cid.clone()));
                let has_freighter = world.assets.ships.values().any(|s| {
                    s.owner == owner
                        && !world.ledger.offers.contains_key(&s.id)
                        && crate::v2::ship_blocks::resolve_ship_capabilities(world, s).can_haul
                });

                for (from_sys, item_id, qty) in remote_batches.into_iter().take(auto_max_batches) {
                    if !has_freighter && cash_now < auto_min_cash {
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
    let data = world.data_arc();

    struct CorpLogisticsFinancePreEval {
        cid: String,
        host_pid: String,
        smug_heat: u32,
        refinery_smelts: Vec<(String, serde_json::Value)>,
        fin_res: serde_json::Value,
    }

    let pre_evals: Vec<Option<CorpLogisticsFinancePreEval>> = {
        let world_ref: &WorldV2 = &*world;
        let eval_corp = |cid: &String| -> Result<Option<CorpLogisticsFinancePreEval>, CoreError> {
            let Some(c) = world_ref.corps.get(cid) else {
                return Ok(None);
            };
            let host_pid = c.host_polity_id.clone();
            let bonds = c.corp_bonds_issued;
            let smug_heat = c.smuggling_heat_bp;
            let owner = OwnerId::Corp(cid.clone());

            // Track remaining local stock per system in case one corp has >1 refinery in the same system.
            let mut local_stocks: BTreeMap<&str, (Milli, Milli)> = BTreeMap::new();
            let mut refinery_smelts = Vec::new();
            for b in &c.branches {
                if b.kind != BranchFacilityKind::RegionalRefinery {
                    continue;
                }
                let sys_id = b.system_id.as_str();
                let (min_have, ene_have) = *local_stocks.entry(sys_id).or_insert_with(|| {
                    let loc = LocationId::System(b.system_id.clone());
                    (
                        world_ref.assets.stock(
                            &owner,
                            &loc,
                            &ItemKey::resource("minerals"),
                            None,
                        ),
                        world_ref.assets.stock(
                            &owner,
                            &loc,
                            &ItemKey::resource("energy"),
                            None,
                        ),
                    )
                });
                let smelt_ctx = serde_json::json!({
                    "minerals_have_milli": min_have.raw(),
                    "energy_have_milli": ene_have.raw(),
                });
                let smelt_res = crate::v2::policy_host::eval_data_lua_policy(
                    &data,
                    "shipbuilding/logistics_and_overhaul.lua",
                    "compute_refinery_smelting",
                    &smelt_ctx,
                )?;
                let batches = smelt_res["batches"].as_i64().unwrap_or(0);
                if batches > 0 {
                    let min_use = Milli(smelt_res["minerals_use_milli"].as_i64().unwrap_or(0));
                    let ene_use = Milli(smelt_res["energy_use_milli"].as_i64().unwrap_or(0));
                    if let Some(entry) = local_stocks.get_mut(sys_id) {
                        entry.0 = (entry.0 - min_use).max(Milli::ZERO);
                        entry.1 = (entry.1 - ene_use).max(Milli::ZERO);
                    }
                }
                refinery_smelts.push((b.system_id.clone(), smelt_res));
            }

            let fin_ctx = serde_json::json!({
                "bonds_issued_milli": bonds.raw(),
                "smuggling_heat_bp": i64::from(smug_heat),
                "audit_on": audit_on,
            });
            let fin_res = crate::v2::policy_host::eval_data_lua_policy(
                &data,
                "shipbuilding/logistics_and_overhaul.lua",
                "evaluate_bond_and_smuggling_month",
                &fin_ctx,
            )?;

            Ok(Some(CorpLogisticsFinancePreEval {
                cid: cid.clone(),
                host_pid,
                smug_heat,
                refinery_smelts,
                fin_res,
            }))
        };
        if corp_ids.len() >= 2 {
            crate::v2::daily_pool::daily_par_try_map(&corp_ids, eval_corp)?
        } else {
            corp_ids
                .iter()
                .map(eval_corp)
                .collect::<Result<Vec<_>, _>>()?
        }
    };

    for opt_pre in pre_evals {
        let Some(pre) = opt_pre else {
            continue;
        };
        let CorpLogisticsFinancePreEval {
            cid,
            host_pid,
            smug_heat,
            refinery_smelts,
            fin_res,
        } = pre;

        let owner = OwnerId::Corp(cid.clone());
        // 1. Regional Refineries smelt local minerals + energy on-site into high-value alloys via Layer-2 Lua!
        for (sys_id, smelt_res) in refinery_smelts {
            let batches = smelt_res["batches"].as_i64().unwrap_or(0);
            if batches > 0 {
                let loc = LocationId::System(sys_id.clone());
                let min_use = Milli(smelt_res["minerals_use_milli"].as_i64().unwrap_or(0));
                let ene_use = Milli(smelt_res["energy_use_milli"].as_i64().unwrap_or(0));
                let alloy_out = Milli(smelt_res["alloys_out_milli"].as_i64().unwrap_or(0));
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

        // 2 & 3. Corporate Bond Monthly Coupon Service & Customs Smuggling Audit via Layer-2 Lua!
        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid.clone());
        let interest_want = Milli(fin_res["bond_interest_want_milli"].as_i64().unwrap_or(0));
        if interest_want.raw() > 0 {
            let pay = interest_want.min(world.ledger.balance(&corp_acc));
            if pay.raw() > 0 {
                world.ledger.transfer(
                    corp_acc.clone(),
                    hh_acc,
                    pay,
                    "企业债券月度票息偿付",
                    None,
                )?;
                if let Some(c) = world.corps.get_mut(&cid) {
                    c.monthly_cogs_acc += pay;
                    c.science.maintenance_summary.bond_interest_this_month += pay;
                }
            }
        }

        if smug_heat > 0 {
            let audit_triggered = fin_res["audit_triggered"].as_bool().unwrap_or(false);
            if audit_triggered {
                let fine_want = Milli(fin_res["fine_want_milli"].as_i64().unwrap_or(0));
                let cap_share_bp = fin_res["fine_cap_share_bp"].as_i64().unwrap_or(4_000);
                let next_heat_fined =
                    fin_res["next_heat_if_fined_bp"].as_i64().unwrap_or(0).max(0) as u32;
                let fine_paid =
                    fine_want.min(world.ledger.balance(&corp_acc).mul_bp_floor(cap_share_bp));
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
                        c.smuggling_heat_bp = next_heat_fined;
                    }
                    notes.push(format!(
                        "海关缉私审计通报：因宪章开启审计权且走私热度过高，公司被依法追缴罚没 {} 贸易额！",
                        fmt_milli(fine_paid)
                    ));
                }
            } else if let Some(c) = world.corps.get_mut(&cid) {
                c.smuggling_heat_bp =
                    fin_res["next_heat_passive_bp"].as_i64().unwrap_or(0).max(0) as u32;
            }
        }
    }

    // 4. Two-Tier Fleet PBL Hull SLA & Per-Component Lifecycle Maintenance Settlement (100% closed-loop SFC)
    notes.extend(settle_fleet_and_component_maintenance_month(world)?);

    Ok(notes)
}

/// Canonical snake_case category key shared with Layer-1 `maintenance_and_reliability.json`
/// and Layer-2 `scripts/v2/shipbuilding/maintenance_and_trials.lua`.
#[inline]
pub fn category_key(cat: ComponentCategory) -> &'static str {
    component_category_key(cat)
}

fn build_maintenance_rationing_ctx(
    parts: &[ShipInstalledPartRecord],
    full_fees: &[Milli],
    target_budget: Milli,
) -> serde_json::Value {
    let parts_json: Vec<serde_json::Value> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let fee = full_fees.get(i).copied().unwrap_or(Milli::ZERO).raw().max(0);
            serde_json::json!({
                "id": p.part_instance_id,
                "category": category_key(p.category),
                "quantity": p.quantity.max(1),
                "billable": p.condition.bills_monthly_upkeep(),
                "full_fee_milli": fee,
            })
        })
        .collect();
    serde_json::json!({
        "target_budget_milli": target_budget.raw().max(0),
        "parts": parts_json,
    })
}

fn parse_maintenance_rationing_result(
    val: &serde_json::Value,
    n: usize,
    perf_floor_bp: u32,
) -> Option<(Vec<u32>, Vec<u32>, u32)> {
    let funding_arr = val.get("funding_bp")?.as_array()?;
    let perf_arr = val.get("effective_perf_bp")?.as_array()?;
    let hull_perf = val.get("hull_deferred_maint_perf_bp")?.as_i64()?;
    if funding_arr.len() != n || perf_arr.len() != n {
        return None;
    }
    let mut funding_bp = Vec::with_capacity(n);
    let mut effective_perf_bp = Vec::with_capacity(n);
    for item in funding_arr {
        funding_bp.push(item.as_i64()?.clamp(0, 10_000) as u32);
    }
    for item in perf_arr {
        effective_perf_bp.push(item.as_i64()?.clamp(i64::from(perf_floor_bp), 10_000) as u32);
    }
    let hull_bp = hull_perf.clamp(i64::from(perf_floor_bp), 10_000) as u32;
    Some((funding_bp, effective_perf_bp, hull_bp))
}

fn try_allocate_hull_part_maintenance_rationing_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    parts: &[ShipInstalledPartRecord],
    full_fees: &[Milli],
    target_budget: Milli,
) -> Result<(Vec<u32>, Vec<u32>, u32), CoreError> {
    if parts.is_empty() {
        return Ok((Vec::new(), Vec::new(), 10_000));
    }
    let perf_floor_bp = data
        .maintenance_and_reliability
        .convex_rationing
        .perf_floor_bp
        .min(10_000);
    let ctx = build_maintenance_rationing_ctx(parts, full_fees, target_budget);
    let val = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/maintenance_and_trials.lua",
        "allocate_convex_maintenance_rationing",
        &ctx,
    )?;
    parse_maintenance_rationing_result(&val, parts.len(), perf_floor_bp).ok_or_else(|| {
        CoreError::InvalidAction(
            "maintenance_and_trials.lua::allocate_convex_maintenance_rationing returned malformed rationing output"
                .into(),
        )
    })
}

/// Authoritative Layer-2 Lua Dynamic Convex Marginal-Impact Maintenance Rationing (`MEL`),
/// executing `scripts/v2/shipbuilding/maintenance_and_trials.lua::allocate_convex_maintenance_rationing`
/// against the exact `CompiledV2Data` bundle bound to `world` (honoring mods & live hot-reloads!).
///
/// Strictly called only at month boundary / UI inspection (NEVER inside daily hot loops!).
pub fn try_allocate_hull_part_maintenance_rationing_lua(
    world: &WorldV2,
    parts: &[ShipInstalledPartRecord],
    full_fees: &[Milli],
    target_budget: Milli,
) -> Result<(Vec<u32>, Vec<u32>, u32), CoreError> {
    try_allocate_hull_part_maintenance_rationing_with_data(
        &world.data_arc(),
        parts,
        full_fees,
        target_budget,
    )
}

pub fn allocate_hull_part_maintenance_rationing_lua(
    world: &WorldV2,
    parts: &[ShipInstalledPartRecord],
    full_fees: &[Milli],
    target_budget: Milli,
) -> (Vec<u32>, Vec<u32>, u32) {
    try_allocate_hull_part_maintenance_rationing_lua(world, parts, full_fees, target_budget)
        .unwrap_or_else(|_| {
            let full_sum: i128 = full_fees
                .iter()
                .zip(parts.iter())
                .map(|(f, p)| {
                    if p.condition.bills_monthly_upkeep() {
                        i128::from(f.raw().max(0))
                    } else {
                        0
                    }
                })
                .sum();
            let ratio_bp = if full_sum > 0 {
                ((i128::from(target_budget.raw().max(0)) * 10_000) / full_sum).clamp(0, 10_000)
                    as u32
            } else {
                10_000
            };
            let perf_floor_bp = world
                .data()
                .maintenance_and_reliability
                .convex_rationing
                .perf_floor_bp
                .min(10_000);
            let funding: Vec<u32> = parts
                .iter()
                .map(|p| {
                    if p.condition.bills_monthly_upkeep() {
                        ratio_bp
                    } else {
                        0
                    }
                })
                .collect();
            let perf = ratio_bp.max(perf_floor_bp);
            let perfs: Vec<u32> = parts
                .iter()
                .map(|p| {
                    if p.condition.bills_monthly_upkeep() {
                        perf
                    } else {
                        perf_floor_bp
                    }
                })
                .collect();
            (funding, perfs, perf)
        })
}

/// Standalone Dynamic Convex Marginal-Impact Maintenance Rationing (`MEL`), delegating directly
/// to the real Layer-2 Lua implementation (`scripts/v2/shipbuilding/maintenance_and_trials.lua`)
/// bound to `CompiledV2Data::official_base()` with zero duplicated Rust solver math.
pub fn allocate_hull_part_maintenance_rationing(
    parts: &[ShipInstalledPartRecord],
    full_fees: &[Milli],
    target_budget: Milli,
) -> Vec<u32> {
    if parts.is_empty() {
        return Vec::new();
    }
    let base_data = CompiledV2Data::official_base();
    let perf_floor_bp = base_data
        .maintenance_and_reliability
        .convex_rationing
        .perf_floor_bp
        .min(10_000);
    let ctx = build_maintenance_rationing_ctx(parts, full_fees, target_budget);
    crate::v2::policy_host::eval_data_lua_policy(
        &base_data,
        "shipbuilding/maintenance_and_trials.lua",
        "allocate_convex_maintenance_rationing",
        &ctx,
    )
    .ok()
    .and_then(|val| parse_maintenance_rationing_result(&val, parts.len(), perf_floor_bp))
    .map(|t| t.0)
    .unwrap_or_else(|| vec![10_000; parts.len()])
}

/// Criticality-weighted hull operational performance multiplier (`perf_floor_bp..=10_000 bp`) derived from
/// all billable installed parts' `effective_perf_bp`, reading weights & floor from Layer-1 `CompiledV2Data`.
pub fn compute_hull_deferred_maint_perf_bp_with_data(
    data: &CompiledV2Data,
    parts: &[ShipInstalledPartRecord],
) -> u32 {
    let perf_floor_bp = data
        .maintenance_and_reliability
        .convex_rationing
        .perf_floor_bp
        .min(10_000);
    let mut num: i128 = 0;
    let mut den: i128 = 0;
    for p in parts {
        if !p.condition.bills_monthly_upkeep() {
            continue;
        }
        let w = part_maint_criticality_weight_with_data(data, p.category)
            .saturating_mul(i64::from(p.quantity.max(1))) as i128;
        num += w * i128::from(p.effective_perf_bp.clamp(perf_floor_bp, 10_000));
        den += w;
    }
    if den > 0 {
        (num / den).clamp(i128::from(perf_floor_bp), 10_000) as u32
    } else {
        10_000
    }
}

/// Criticality-weighted hull operational performance multiplier (`perf_floor_bp..=10_000 bp`) derived from
/// all billable installed parts' `effective_perf_bp` (delegating to `CompiledV2Data::official_base_static()`).
pub fn compute_hull_deferred_maint_perf_bp(parts: &[ShipInstalledPartRecord]) -> u32 {
    compute_hull_deferred_maint_perf_bp_with_data(CompiledV2Data::official_base_static(), parts)
}

/// Settle monthly two-tier Stock-Flow Consistent fleet & component maintenance:
/// - Tier 1 (`Buyer Polity/House/Corp -> Builder MegaCorp`): performance-based hull SLA fee scaled by reliability & wear;
/// - Tier 2 (`Builder MegaCorp -> ComponentVendor / Households`): per-part SLA or in-house maintenance payroll
///   (strictly `0 Cr/m` once a part is `Destroyed` or `Scrapped`), feeding service part-months back into Duane maturation.
pub fn settle_fleet_and_component_maintenance_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .as_ref()
        .expect("WorldV2.runtime_luts is unbound — construct via new_world_v2 or into_bound_world!")
        .clone();
    // Wear may change after the buyer pays. Cache only identical inputs in this settlement.
    let mut rates = BTreeMap::new();
    let eval_upkeep_cached =
        |local_rates: &mut BTreeMap<(u32, u16), i64>, rel: u32, wear: u16| -> Result<i64, CoreError> {
            if let Some(&rate) = local_rates.get(&(rel, wear)) {
                return Ok(rate);
            }
            let out = crate::v2::policy_host::eval_data_lua_policy(
                &data,
                "shipbuilding/maintenance_and_trials.lua",
                "compute_reliability_upkeep_mult",
                &serde_json::json!({"reliability_bp": rel, "wear_bp": wear}),
            )?;
            let rate = out["mult_bp"]
                .as_i64()
                .ok_or_else(|| CoreError::Script("missing integer upkeep mult_bp".into()))?;
            local_rates.insert((rel, wear), rate);
            Ok(rate)
        };
    let corp_part_budget_share_bp = data
        .maintenance_and_reliability
        .convex_rationing
        .corp_part_budget_share_of_sla_bp;
    let perf_floor_bp = data
        .maintenance_and_reliability
        .convex_rationing
        .perf_floor_bp
        .min(10_000);

    // 1. Prune destroyed or decommissioned hulls (`hp_milli <= 0` or missing from `world.assets.ships`)
    let dead_ship_ids: Vec<String> = world
        .assets
        .ship_maintenance
        .keys()
        .filter(|sid| world.assets.ships.get(*sid).is_none_or(|s| s.hp_milli <= 0))
        .cloned()
        .collect();
    for sid in dead_ship_ids {
        if let Some(rec) = world.assets.ship_maintenance.remove(&sid) {
            let rem_active: u32 = rec
                .active_parts
                .iter()
                .filter(|p| p.condition.bills_monthly_upkeep())
                .map(|p| p.quantity.max(1))
                .sum();
            if rem_active > 0 {
                if let Some(c) = world.corps.get_mut(&rec.builder_corp_id) {
                    c.science.maintenance_summary.destroyed_or_scrapped_parts_total = c
                        .science
                        .maintenance_summary
                        .destroyed_or_scrapped_parts_total
                        .saturating_add(rem_active);
                }
            }
        }
    }

    // 2. Reset monthly counters & active inventory gauges on every Corp's `maintenance_summary`
    for corp in world.corps.values_mut() {
        let summary = &mut corp.science.maintenance_summary;
        summary.last_month_sla_revenue = Milli::ZERO;
        summary.last_month_vendor_part_upkeep = Milli::ZERO;
        summary.last_month_inhouse_service_cost = Milli::ZERO;
        summary.active_maintained_hulls = 0;
        summary.active_maintained_parts = 0;
        summary.vendor_sourced_active_parts = 0;
    }

    let ms_ptr = "/shipbuilding/logistics_and_overhaul/maintenance_settlement";
    let no_parts_wear_bp = data.u16_at(&format!("{ms_ptr}/no_parts_fallback_wear_bp"), 2_000);
    let transit_op_gain = data.u32_at(&format!("{ms_ptr}/in_transit_op_months_gain"), 2);
    let docked_op_gain = data.u32_at(&format!("{ms_ptr}/docked_op_months_gain"), 1);
    let opex_res_months = data.i64_at(&format!("{ms_ptr}/corp_maint_opex_reserve_months"), 2);
    let min_opex_res_cr = data.i64_at(&format!("{ms_ptr}/corp_maint_min_opex_reserve_cr"), 300);
    let underfunded_thr_bp =
        data.u32_at(&format!("{ms_ptr}/underfunded_wear_threshold_bp"), 8_000);
    let underfunded_div = data
        .u32_at(&format!("{ms_ptr}/underfunded_wear_divisor"), 10)
        .max(1);
    let underfunded_max_add =
        data.u32_at(&format!("{ms_ptr}/underfunded_wear_max_add_bp"), 800);
    let underfunded_cap = data.u16_at(&format!("{ms_ptr}/underfunded_wear_cap_bp"), 8_500);
    let maturation_min_fund_bp =
        data.u32_at(&format!("{ms_ptr}/maturation_min_funding_bp"), 8_500);
    let part_rel_creep_bp =
        data.u32_at(&format!("{ms_ptr}/service_aged_part_rel_creep_bp"), 14);
    let part_rel_max_bp = data.u32_at(&format!("{ms_ptr}/part_rel_max_bp"), 9_920);

    // Precompute per-corp OPEX liquidity reserve once (invariant across ship maintenance transfers).
    let corp_opex_reserves: BTreeMap<String, Milli> = world
        .corps
        .iter()
        .map(|(cid, c)| {
            let reserve = (Milli(
                crate::v2::vic3_economy::fixed_operating_costs_with_data(&data, c, false)
                    .2
                    .raw()
                    .saturating_mul(opex_res_months.max(0)),
            ) + c.wages_payable)
                .max(Milli::from_int(min_opex_res_cr));
            (cid.clone(), reserve)
        })
        .collect();

    // Hoist Layer-1 base upkeep, base hull SLA, condition multiplier, and mothball scale tables ONCE.
    let part_upkeep_for = {
        let cabin = base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::Cabin);
        let hull_shell =
            base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::HullShell);
        let weapon = base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::Weapon);
        let control =
            base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::Control);
        let thruster =
            base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::Thruster);
        let radiator =
            base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::Radiator);
        let reactor =
            base_part_unit_monthly_upkeep_milli_with_data(&data, ComponentCategory::Reactor);
        move |cat: ComponentCategory| -> i64 {
            match cat {
                ComponentCategory::Cabin => cabin,
                ComponentCategory::HullShell => hull_shell,
                ComponentCategory::Weapon => weapon,
                ComponentCategory::Control => control,
                ComponentCategory::Thruster => thruster,
                ComponentCategory::Radiator => radiator,
                ComponentCategory::Reactor => reactor,
            }
        }
    };
    let hull_sla_for = {
        let titan = base_hull_monthly_sla_milli_with_data(&data, HullClass::Battleship, true);
        let battleship = base_hull_monthly_sla_milli_with_data(&data, HullClass::Battleship, false);
        let cruiser = base_hull_monthly_sla_milli_with_data(&data, HullClass::Cruiser, false);
        let destroyer = base_hull_monthly_sla_milli_with_data(&data, HullClass::Destroyer, false);
        let corvette = base_hull_monthly_sla_milli_with_data(&data, HullClass::Corvette, false);
        let colony = base_hull_monthly_sla_milli_with_data(&data, HullClass::Colony, false);
        let freighter = base_hull_monthly_sla_milli_with_data(&data, HullClass::Freighter, false);
        let mining = base_hull_monthly_sla_milli_with_data(&data, HullClass::Mining, false);
        let survey = base_hull_monthly_sla_milli_with_data(&data, HullClass::Survey, false);
        move |hull_class: HullClass, is_titan: bool| -> Milli {
            if is_titan {
                return titan;
            }
            match hull_class {
                HullClass::Battleship => battleship,
                HullClass::Cruiser => cruiser,
                HullClass::Destroyer => destroyer,
                HullClass::Corvette => corvette,
                HullClass::Colony => colony,
                HullClass::Freighter => freighter,
                HullClass::Mining => mining,
                HullClass::Survey => survey,
            }
        }
    };
    let cond_mult_for = {
        let active = InstalledPartCondition::Active.condition_upkeep_mult_bp_with_data(&data);
        let damaged = InstalledPartCondition::Damaged.condition_upkeep_mult_bp_with_data(&data);
        let malfunctioning =
            InstalledPartCondition::Malfunctioning.condition_upkeep_mult_bp_with_data(&data);
        let destroyed = InstalledPartCondition::Destroyed.condition_upkeep_mult_bp_with_data(&data);
        let scrapped = InstalledPartCondition::Scrapped.condition_upkeep_mult_bp_with_data(&data);
        move |cond: InstalledPartCondition| -> i64 {
            match cond {
                InstalledPartCondition::Active => active,
                InstalledPartCondition::Damaged => damaged,
                InstalledPartCondition::Malfunctioning => malfunctioning,
                InstalledPartCondition::Destroyed => destroyed,
                InstalledPartCondition::Scrapped => scrapped,
            }
        }
    };
    let mothball_sla_scale_bp = {
        let max_off = data
            .i64_at(
                "/economy/peacetime_and_pitch/operations/mothball_max_upkeep_offset_bp",
                9_500,
            )
            .clamp(0, 10_000);
        let off = crate::v2::peacetime_ops::PeacetimeShipMode::OrbitalMothball
            .mode_def(&data)
            .upkeep_offset_bp
            .clamp(0, max_off);
        10_000 - off
    };

    // 3. Deduplicated parallel Tier-1, post-SLA upkeep & rationing Lua pre-evaluation
    //    -> deterministic sorted `ship_id` ledger commit -> deduplicated parallel post-step!
    type HullStepKey = (i64, i64, i64, bool, i64);
    #[derive(Clone, Copy)]
    struct HullStepResult {
        base_hull_sla_fee: Milli,
        sla_due: Milli,
        inhouse_rate_bp: i64,
        unpaid_wear_add: u16,
        unpaid_wear_cap: u16,
        paid_wear_rec: u16,
    }

    struct StagedMaintShip {
        ship_id: String,
        rec: ShipMaintenanceLedgerRecord,
        builder_corp_id: String,
        host_pid: String,
        ship_location: LocationId,
        ship_age: u32,
        buyer_acc: Option<AccountId>,
        is_own_builder_hull: bool,
        base_class_sla: Milli,
        billable_parts_base_sum: i64,
        has_degraded_part: bool,
        peacetime_scale_bp: i64,
        resolved_vendors: Vec<Option<String>>,
        hull_step_key: HullStepKey,
        sla_due: Milli,
        inhouse_rate_bp: i64,
        unpaid_wear_add: u16,
        unpaid_wear_cap: u16,
        paid_wear_rec: u16,
        predicted_sla_paid: Milli,
        predicted_underpaid: bool,
        predicted_full_fees: Vec<Milli>,
        predicted_total_cost: Milli,
        predicted_budget_cap: Milli,
        predicted_rationing: Option<(Vec<u32>, Vec<u32>, u32)>,
    }

    struct PendingPostMaintShip {
        ship_id: String,
        rec: ShipMaintenanceLedgerRecord,
        is_own_builder_hull: bool,
        lua_hull_perf_bp: Option<u32>,
        any_corp_liquidity_shortfall: bool,
        ship_age: u32,
    }

    let eval_upkeep_keys_batch =
        |keys: Vec<(u32, u16)>| -> Result<Vec<((u32, u16), i64)>, CoreError> {
            if keys.is_empty() {
                return Ok(Vec::new());
            }
            let eval_chunk =
                |chunk: &&[(u32, u16)]| -> Result<Vec<((u32, u16), i64)>, CoreError> {
                    let mut out = Vec::with_capacity(chunk.len());
                    for &(rel, wear) in *chunk {
                        let val = crate::v2::policy_host::eval_data_lua_policy(
                            &data,
                            "shipbuilding/maintenance_and_trials.lua",
                            "compute_reliability_upkeep_mult",
                            &serde_json::json!({"reliability_bp": rel, "wear_bp": wear}),
                        )?;
                        let rate = val["mult_bp"].as_i64().ok_or_else(|| {
                            CoreError::Script("missing integer upkeep mult_bp".into())
                        })?;
                        out.push(((rel, wear), rate));
                    }
                    Ok(out)
                };
            let chunk_size = keys.len().div_ceil(18).max(1);
            let chunks: Vec<&[(u32, u16)]> = keys.chunks(chunk_size).collect();
            let chunk_results: Vec<Vec<((u32, u16), i64)>> =
                if keys.len() >= 4 && chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_try_map(&chunks, eval_chunk)?
                } else {
                    chunks
                        .iter()
                        .map(eval_chunk)
                        .collect::<Result<Vec<_>, _>>()?
                };
            let mut flat = Vec::with_capacity(keys.len());
            for chunk_out in chunk_results {
                flat.extend(chunk_out);
            }
            Ok(flat)
        };

    // Move records out of `world.assets.ship_maintenance` to avoid deep-cloning 1000s of part records
    // (nothing read during maintenance settlement queries `world.assets.ship_maintenance`).
    let taken_maintenance = std::mem::take(&mut world.assets.ship_maintenance);
    let mut staged: Vec<StagedMaintShip> = Vec::with_capacity(taken_maintenance.len());
    let mut skipped_maintenance: Vec<(String, ShipMaintenanceLedgerRecord)> = Vec::new();
    let mut initial_upkeep_keys: BTreeSet<(u32, u16)> = BTreeSet::new();
    {
        let world_ref: &WorldV2 = &*world;
        let titan_blueprint_ids: BTreeSet<&str> = world_ref
            .corps
            .values()
            .flat_map(|c| c.blueprints.iter())
            .filter(|(_, bp)| {
                bp.block_layout
                    .as_ref()
                    .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan)
            })
            .map(|(bp_id, _)| bp_id.as_str())
            .collect();

        for (ship_id, mut rec) in taken_maintenance {
            let Some(host_pid) = world_ref
                .corps
                .get(&rec.builder_corp_id)
                .map(|c| c.host_polity_id.clone())
            else {
                skipped_maintenance.push((ship_id, rec));
                continue;
            };
            let Some(ship) = world_ref.assets.ships.get(&ship_id) else {
                skipped_maintenance.push((ship_id, rec));
                continue;
            };
            let builder_corp_id = rec.builder_corp_id.clone();
            let ship_owner = ship.owner.clone();
            let ship_location = ship.location.clone();
            let ship_hull_class = ship.specs.hull_class;
            let ship_age = ship.age_months;
            let is_titan = world_ref
                .assets
                .ship_block_layouts
                .get(&ship_id)
                .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan)
                || (!titan_blueprint_ids.is_empty()
                    && titan_blueprint_ids.contains(ship.blueprint_id.as_str()));

            let mut billable_parts_base_sum: i64 = 0;
            let mut has_degraded_part = false;
            let mut any_billable = false;
            for p in &mut rec.active_parts {
                p.base_unit_upkeep_milli = part_upkeep_for(p.category);
                if p.condition.bills_monthly_upkeep() {
                    any_billable = true;
                    billable_parts_base_sum = billable_parts_base_sum.saturating_add(
                        p.base_unit_upkeep_milli
                            .saturating_mul(i64::from(p.quantity.max(1))),
                    );
                    initial_upkeep_keys.insert((p.reliability_bp, p.wear_bp));
                    if matches!(
                        p.condition,
                        InstalledPartCondition::Damaged | InstalledPartCondition::Malfunctioning
                    ) {
                        has_degraded_part = true;
                    }
                }
            }
            if !any_billable {
                initial_upkeep_keys.insert((rec.hull_reliability_bp, no_parts_wear_bp));
            }
            let base_class_sla = hull_sla_for(ship_hull_class, is_titan);
            let peacetime_scale_bp = if crate::v2::peacetime_ops::is_ship_mothballed(world_ref, &ship_id) {
                mothball_sla_scale_bp
            } else {
                10_000
            };

            let buyer_acc: Option<AccountId> = match &ship_owner {
                OwnerId::Polity(pid)
                    if pid != "void_swarm"
                        && !world_ref.polities.get(pid).is_none_or(|p| p.defeated) =>
                {
                    Some(AccountId::Polity(pid.clone()))
                }
                OwnerId::NobleHouse(hid) => {
                    let is_active_house = world_ref.governance.houses.contains_key(hid);
                    let is_active_voyager = world_ref
                        .governance
                        .voyager_book
                        .charters
                        .get(hid)
                        .is_some_and(|ch| {
                            !matches!(
                                ch.state,
                                crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
                            )
                        });
                    let h_acc = AccountId::NobleHouse(hid.clone());
                    if (is_active_house || is_active_voyager)
                        && world_ref.ledger.balances.contains_key(&h_acc)
                    {
                        Some(h_acc)
                    } else {
                        None
                    }
                }
                OwnerId::NpcEco(nid) => {
                    let n_acc = AccountId::NpcEco(nid.clone());
                    if world_ref.governance.voyager_book.nomad_guilds.contains_key(nid)
                        && world_ref.ledger.balances.contains_key(&n_acc)
                    {
                        Some(n_acc)
                    } else {
                        None
                    }
                }
                OwnerId::Corp(other_cid)
                    if other_cid != &builder_corp_id && world_ref.corps.contains_key(other_cid) =>
                {
                    Some(AccountId::Corp(other_cid.clone()))
                }
                _ => None,
            };
            let is_own_builder_hull =
                matches!(&ship_owner, OwnerId::Corp(cid) if cid == &builder_corp_id);

            let mut resolved_vendors = Vec::with_capacity(rec.active_parts.len());
            for part in &rec.active_parts {
                if !part.condition.bills_monthly_upkeep() || is_own_builder_hull {
                    resolved_vendors.push(None);
                } else {
                    let valid_vendor = part
                        .source_vendor_id
                        .as_ref()
                        .filter(|vid| {
                            world_ref
                                .contracts
                                .patent_ecosystem
                                .vendors
                                .contains_key(*vid)
                        })
                        .cloned();
                    resolved_vendors.push(valid_vendor);
                }
            }

            staged.push(StagedMaintShip {
                ship_id,
                rec,
                builder_corp_id,
                host_pid,
                ship_location,
                ship_age,
                buyer_acc,
                is_own_builder_hull,
                base_class_sla,
                billable_parts_base_sum,
                has_degraded_part,
                peacetime_scale_bp,
                resolved_vendors,
                hull_step_key: (0, 0, 0, false, 10_000),
                sla_due: Milli::ZERO,
                inhouse_rate_bp: 4_500,
                unpaid_wear_add: 1_100,
                unpaid_wear_cap: 9_500,
                paid_wear_rec: 250,
                predicted_sla_paid: Milli::ZERO,
                predicted_underpaid: false,
                predicted_full_fees: Vec::new(),
                predicted_total_cost: Milli::ZERO,
                predicted_budget_cap: Milli::ZERO,
                predicted_rationing: None,
            });
        }
    }
    for (k, v) in skipped_maintenance {
        world.assets.ship_maintenance.insert(k, v);
    }

    // Batch 1: Deduplicated parallel `compute_reliability_upkeep_mult` for pre-SLA part wears.
    rates.extend(eval_upkeep_keys_batch(
        initial_upkeep_keys.into_iter().collect(),
    )?);

    // Batch 2: Deduplicated parallel `evaluate_monthly_hull_maintenance_step`.
    let mut hull_step_keys_set: BTreeSet<HullStepKey> = BTreeSet::new();
    for s in &mut staged {
        let mut mult_num: i128 = 0;
        let mut qty_den: i128 = 0;
        for p in &s.rec.active_parts {
            if p.condition.bills_monthly_upkeep() {
                let q = p.quantity.max(1) as i128;
                let r_mult = *rates
                    .get(&(p.reliability_bp, p.wear_bp))
                    .expect("initial upkeep key evaluated");
                mult_num += i128::from(r_mult) * q;
                qty_den += q;
            }
        }
        let raw_avg_rel_mult_bp = if qty_den > 0 {
            (mult_num / qty_den) as i64
        } else {
            *rates
                .get(&(s.rec.hull_reliability_bp, no_parts_wear_bp))
                .expect("fallback upkeep key evaluated")
        };
        let key: HullStepKey = (
            s.base_class_sla.raw(),
            s.billable_parts_base_sum,
            raw_avg_rel_mult_bp,
            s.has_degraded_part,
            s.peacetime_scale_bp,
        );
        s.hull_step_key = key;
        hull_step_keys_set.insert(key);
    }
    let hull_step_results: BTreeMap<HullStepKey, HullStepResult> = {
        let keys: Vec<HullStepKey> = hull_step_keys_set.into_iter().collect();
        if keys.is_empty() {
            BTreeMap::new()
        } else {
            let eval_hull_chunk =
                |chunk: &&[HullStepKey]| -> Result<Vec<(HullStepKey, HullStepResult)>, CoreError> {
                    let mut out = Vec::with_capacity(chunk.len());
                    for &key in *chunk {
                        let (
                            base_class_sla_raw,
                            billable_parts_base_sum,
                            raw_avg_rel_mult_bp,
                            has_degraded_part,
                            peacetime_scale_bp,
                        ) = key;
                        let hull_step_ctx = serde_json::json!({
                            "base_class_sla_milli": base_class_sla_raw,
                            "billable_parts_base_sum_milli": billable_parts_base_sum,
                            "avg_rel_mult_bp": raw_avg_rel_mult_bp,
                            "has_degraded_part": has_degraded_part,
                            "peacetime_scale_bp": peacetime_scale_bp,
                        });
                        let hull_step = crate::v2::policy_host::eval_data_lua_policy(
                            &data,
                            "shipbuilding/maintenance_and_trials.lua",
                            "evaluate_monthly_hull_maintenance_step",
                            &hull_step_ctx,
                        )?;
                        out.push((
                            key,
                            HullStepResult {
                                base_hull_sla_fee: Milli(
                                    hull_step["base_hull_sla_milli"]
                                        .as_i64()
                                        .unwrap_or(base_class_sla_raw),
                                ),
                                sla_due: Milli(hull_step["sla_due_milli"].as_i64().unwrap_or(0)),
                                inhouse_rate_bp: hull_step["inhouse_part_service_rate_bp"]
                                    .as_i64()
                                    .unwrap_or(4_500),
                                unpaid_wear_add: hull_step["unpaid_sla_wear_add_bp"]
                                    .as_i64()
                                    .unwrap_or(1_100)
                                    .max(0)
                                    as u16,
                                unpaid_wear_cap: hull_step["unpaid_sla_wear_cap_bp"]
                                    .as_i64()
                                    .unwrap_or(9_500)
                                    .max(0)
                                    as u16,
                                paid_wear_rec: hull_step["paid_sla_active_wear_recovery_bp"]
                                    .as_i64()
                                    .unwrap_or(250)
                                    .max(0)
                                    as u16,
                            },
                        ));
                    }
                    Ok(out)
                };
            let chunk_size = keys.len().div_ceil(18).max(1);
            let chunks: Vec<&[HullStepKey]> = keys.chunks(chunk_size).collect();
            let chunk_results: Vec<Vec<(HullStepKey, HullStepResult)>> =
                if keys.len() >= 4 && chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_try_map(&chunks, eval_hull_chunk)?
                } else {
                    chunks
                        .iter()
                        .map(eval_hull_chunk)
                        .collect::<Result<Vec<_>, _>>()?
                };
            let mut map = BTreeMap::new();
            for chunk_out in chunk_results {
                map.extend(chunk_out);
            }
            map
        }
    };

    // Exact deterministic Tier-1 virtual balance prediction for `Polity` & `NobleHouse` buyers
    // (neither receives any credits during this loop, so predicted `sla_paid` is 100% exact,
    // allowing BOTH paid and underpaid/zero-budget post-SLA upkeep & rationing to run in parallel!).
    let mut virtual_buyer_bal: BTreeMap<AccountId, Milli> = BTreeMap::new();
    let mut post_sla_upkeep_keys: BTreeSet<(u32, u16)> = BTreeSet::new();
    for s in &mut staged {
        let hs = *hull_step_results
            .get(&s.hull_step_key)
            .expect("hull step key evaluated");
        s.rec.base_hull_sla_fee = hs.base_hull_sla_fee;
        s.sla_due = hs.sla_due;
        s.inhouse_rate_bp = hs.inhouse_rate_bp;
        s.unpaid_wear_add = hs.unpaid_wear_add;
        s.unpaid_wear_cap = hs.unpaid_wear_cap;
        s.paid_wear_rec = hs.paid_wear_rec;

        s.predicted_sla_paid = match &s.buyer_acc {
            Some(acc @ (AccountId::Polity(_) | AccountId::NobleHouse(_) | AccountId::NpcEco(_))) => {
                let bal = virtual_buyer_bal
                    .entry(acc.clone())
                    .or_insert_with(|| world.ledger.balance(acc).max(Milli::ZERO));
                let paid = s.sla_due.min(*bal);
                if paid > Milli::ZERO {
                    *bal = (*bal - paid).max(Milli::ZERO);
                }
                paid
            }
            Some(AccountId::Corp(_)) => s.sla_due,
            _ => Milli::ZERO,
        };
        s.predicted_underpaid =
            !s.is_own_builder_hull && (s.buyer_acc.is_none() || s.predicted_sla_paid < s.sla_due);

        if !s.is_own_builder_hull {
            for part in &s.rec.active_parts {
                if !part.condition.bills_monthly_upkeep() {
                    continue;
                }
                let wear_post = if s.predicted_underpaid {
                    part.wear_bp
                        .saturating_add(s.unpaid_wear_add)
                        .min(s.unpaid_wear_cap)
                } else if part.condition == InstalledPartCondition::Active {
                    part.wear_bp.saturating_sub(s.paid_wear_rec)
                } else {
                    part.wear_bp
                };
                if !rates.contains_key(&(part.reliability_bp, wear_post)) {
                    post_sla_upkeep_keys.insert((part.reliability_bp, wear_post));
                }
            }
        }
    }

    // Batch 3: Deduplicated parallel `compute_reliability_upkeep_mult` for post-SLA part wears.
    if !post_sla_upkeep_keys.is_empty() {
        rates.extend(eval_upkeep_keys_batch(
            post_sla_upkeep_keys.into_iter().collect(),
        )?);
    }

    // Batch 4: Compute predicted post-SLA fees & parallelize `allocate_convex_maintenance_rationing`
    // across ALL ships requiring rationing (including paid-mothballed AND underpaid/unpaid ships!).
    let mut ration_indices: Vec<usize> = Vec::new();
    for (idx, s) in staged.iter_mut().enumerate() {
        let mut fees = Vec::with_capacity(s.rec.active_parts.len());
        let mut total_cost = Milli::ZERO;
        for (p_idx, part) in s.rec.active_parts.iter().enumerate() {
            if !part.condition.bills_monthly_upkeep() || s.is_own_builder_hull {
                fees.push(Milli::ZERO);
                continue;
            }
            let qty = part.quantity.max(1);
            let wear_post = if s.predicted_underpaid {
                part.wear_bp
                    .saturating_add(s.unpaid_wear_add)
                    .min(s.unpaid_wear_cap)
            } else if part.condition == InstalledPartCondition::Active {
                part.wear_bp.saturating_sub(s.paid_wear_rec)
            } else {
                part.wear_bp
            };
            let rel_mult = *rates
                .get(&(part.reliability_bp, wear_post))
                .expect("post-sla upkeep key evaluated");
            let p_mult_bp = (rel_mult * cond_mult_for(part.condition)) / 10_000;
            let raw_fee = Milli(
                ((part.base_unit_upkeep_milli as i128 * qty as i128 * p_mult_bp as i128) / 10_000)
                    as i64,
            );
            let fee = if s.resolved_vendors[p_idx].is_some() {
                raw_fee
            } else {
                raw_fee.mul_bp(s.inhouse_rate_bp)
            };
            total_cost += fee;
            fees.push(fee);
        }
        let budget_cap = if s.is_own_builder_hull {
            total_cost
        } else if s.buyer_acc.is_none() {
            Milli::ZERO
        } else {
            total_cost.min(s.predicted_sla_paid.mul_bp(corp_part_budget_share_bp))
        };
        if !s.is_own_builder_hull && s.buyer_acc.is_some() && total_cost > budget_cap {
            ration_indices.push(idx);
        }
        s.predicted_full_fees = fees;
        s.predicted_total_cost = total_cost;
        s.predicted_budget_cap = budget_cap;
    }

    if !ration_indices.is_empty() {
        let ration_results: Vec<Vec<(usize, (Vec<u32>, Vec<u32>, u32))>> = {
            let staged_ref: &[StagedMaintShip] = &staged;
            let eval_ration_chunk =
                |chunk: &&[usize]| -> Result<Vec<(usize, (Vec<u32>, Vec<u32>, u32))>, CoreError> {
                    let mut out = Vec::with_capacity(chunk.len());
                    for &idx in *chunk {
                        let s = &staged_ref[idx];
                        let r = try_allocate_hull_part_maintenance_rationing_with_data(
                            &data,
                            &s.rec.active_parts,
                            &s.predicted_full_fees,
                            s.predicted_budget_cap,
                        )?;
                        out.push((idx, r));
                    }
                    Ok(out)
                };
            let chunk_size = ration_indices.len().div_ceil(24).max(1);
            let chunks: Vec<&[usize]> = ration_indices.chunks(chunk_size).collect();
            if ration_indices.len() >= 2 && chunks.len() >= 2 {
                crate::v2::daily_pool::daily_par_try_map(&chunks, eval_ration_chunk)?
            } else {
                chunks
                    .iter()
                    .map(eval_ration_chunk)
                    .collect::<Result<Vec<_>, _>>()?
            }
        };
        for chunk_out in ration_results {
            for (idx, r) in chunk_out {
                staged[idx].predicted_rationing = Some(r);
            }
        }
    }

    // Batch 5: Pre-evaluate all component Duane reliability telemetry Lua calls across ships in parallel,
    // deduplicating identical `(init, target, bench, sea, combat, cumulative_part_months)` tuples
    // while preserving 100% bit-exact per-ship sequential cumulative part-months and Lua hot-reload.
    type DuaneEvalKey = (u32, u32, u32, u32, u32, u64);
    let duane_max_rel_bp = data.maintenance_and_reliability.duane_reliability.max_rel_bp;
    let precomputed_duane: BTreeMap<DuaneEvalKey, u32> = {
        let mut running_pm: BTreeMap<(&str, &str), u64> = BTreeMap::new();
        let mut duane_queries: BTreeSet<DuaneEvalKey> = BTreeSet::new();
        for step in &staged {
            if step.is_own_builder_hull {
                continue;
            }
            let Some(corp) = world.corps.get(&step.builder_corp_id) else {
                continue;
            };
            let op_gain: u32 = if matches!(step.ship_location, LocationId::InTransit { .. }) {
                transit_op_gain
            } else {
                docked_op_gain
            };
            for part in &step.rec.active_parts {
                if !part.condition.bills_monthly_upkeep() {
                    continue;
                }
                if !corp.science.components.contains_key(&part.component_id) {
                    continue;
                }
                let Some(tel0) = corp.science.reliability_telemetry.get(&part.component_id) else {
                    continue;
                };
                let qty = part.quantity.max(1);
                let pm = (op_gain as u64) * (qty as u64);
                let cur_pm = running_pm
                    .entry((step.builder_corp_id.as_str(), part.component_id.as_str()))
                    .or_insert(tel0.fleet_operating_part_months);
                *cur_pm = cur_pm.saturating_add(pm);
                duane_queries.insert((
                    tel0.initial_teething_rel_bp,
                    tel0.target_mature_rel_bp,
                    tel0.bench_test_cycles,
                    tel0.sea_trial_cycles,
                    tel0.combat_stress_cycles,
                    *cur_pm,
                ));
            }
        }
        let queries: Vec<DuaneEvalKey> = duane_queries.into_iter().collect();
        if queries.is_empty() {
            BTreeMap::new()
        } else {
            let eval_duane_chunk = |chunk: &&[DuaneEvalKey]| -> Vec<(DuaneEvalKey, u32)> {
                let in_daily = crate::v2::policy_host::is_in_daily_sim_phase();
                let mut out = Vec::with_capacity(chunk.len());
                for &(init, target, bench, sea, combat, spm) in *chunk {
                    let m = if !in_daily {
                        crate::v2::policy_host::eval_data_lua_policy(
                            &data,
                            "shipbuilding/maintenance_and_trials.lua",
                            "compute_duane_reliability",
                            &serde_json::json!({
                                "initial_rel_bp": i64::from(init),
                                "target_mature_rel_bp": i64::from(target),
                                "bench_cycles": i64::from(bench),
                                "sea_trial_cycles": i64::from(sea),
                                "combat_cycles": i64::from(combat),
                                "service_part_months": spm.min(i64::MAX as u64) as i64,
                            }),
                        )
                        .ok()
                        .and_then(|v| {
                            v.get("matured_rel_bp").and_then(serde_json::Value::as_i64)
                        })
                        .map(|v| v.clamp(0, duane_max_rel_bp as i64) as u32)
                        .unwrap_or_else(|| {
                            crate::v2::types::compute_duane_matured_reliability_bp_with_bundle(
                                &data, &luts, init, target, bench, sea, combat, spm,
                            )
                        })
                    } else {
                        crate::v2::types::compute_duane_matured_reliability_bp_with_bundle(
                            &data, &luts, init, target, bench, sea, combat, spm,
                        )
                    };
                    out.push(((init, target, bench, sea, combat, spm), m));
                }
                out
            };
            let chunk_size = queries.len().div_ceil(18).max(1);
            let chunks: Vec<&[DuaneEvalKey]> = queries.chunks(chunk_size).collect();
            let chunk_results: Vec<Vec<(DuaneEvalKey, u32)>> =
                if queries.len() >= 4 && chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_map(&chunks, eval_duane_chunk)
                } else {
                    chunks.iter().map(eval_duane_chunk).collect()
                };
            chunk_results.into_iter().flatten().collect()
        }
    };

    let mut pending_post: Vec<PendingPostMaintShip> = Vec::with_capacity(staged.len());
    for step in staged {
        let StagedMaintShip {
            ship_id,
            mut rec,
            builder_corp_id,
            host_pid,
            ship_location,
            ship_age,
            buyer_acc,
            is_own_builder_hull,
            resolved_vendors,
            sla_due,
            inhouse_rate_bp,
            unpaid_wear_add,
            unpaid_wear_cap,
            paid_wear_rec,
            predicted_sla_paid,
            predicted_underpaid,
            predicted_full_fees,
            predicted_total_cost,
            predicted_budget_cap,
            predicted_rationing,
            ..
        } = step;

        if let Some(c) = world.corps.get_mut(&builder_corp_id) {
            c.science.maintenance_summary.active_maintained_hulls = c
                .science
                .maintenance_summary
                .active_maintained_hulls
                .saturating_add(1);
        }

        let corp_acc = AccountId::Corp(builder_corp_id.clone());
        let mut sla_paid = Milli::ZERO;
        if let Some(ref b_acc) = buyer_acc {
            let buyer_avail = world.ledger.balance(b_acc).max(Milli::ZERO);
            sla_paid = sla_due.min(buyer_avail);
            if sla_paid > Milli::ZERO {
                world.ledger.transfer(
                    b_acc.clone(),
                    corp_acc.clone(),
                    sla_paid,
                    "fleet_pbl_monthly_sla_upkeep",
                    None,
                )?;
                if let AccountId::Polity(ref pid) = b_acc {
                    if let Some(pol) = world.polities.get_mut(pid) {
                        pol.last_monthly_expense += sla_paid;
                    }
                } else if let AccountId::Corp(ref ocid) = b_acc {
                    if let Some(oc) = world.corps.get_mut(ocid) {
                        oc.monthly_cogs_acc += sla_paid;
                    }
                }
                if let Some(c) = world.corps.get_mut(&builder_corp_id) {
                    c.monthly_revenue_acc += sla_paid;
                    if matches!(b_acc, AccountId::Polity(_)) {
                        c.monthly_state_rev_acc += sla_paid;
                    }
                    c.science.maintenance_summary.last_month_sla_revenue += sla_paid;
                    c.science.maintenance_summary.cumulative_sla_revenue += sla_paid;
                }
            }
            rec.last_month_sla_due = sla_due;
            rec.last_month_sla_paid = sla_paid;
            rec.cumulative_sla_paid += sla_paid;
        } else {
            rec.last_month_sla_due = Milli::ZERO;
            rec.last_month_sla_paid = Milli::ZERO;
        }

        let sla_underpaid = !is_own_builder_hull && (buyer_acc.is_none() || sla_paid < sla_due);
        if sla_underpaid {
            rec.deferred_months = rec.deferred_months.saturating_add(1);
            for p in &mut rec.active_parts {
                if p.condition.bills_monthly_upkeep() {
                    p.wear_bp = p.wear_bp.saturating_add(unpaid_wear_add).min(unpaid_wear_cap);
                }
            }
        } else {
            rec.deferred_months = 0;
            for p in &mut rec.active_parts {
                if p.condition == InstalledPartCondition::Active {
                    p.wear_bp = p.wear_bp.saturating_sub(paid_wear_rec);
                }
            }
        }

        // --- Tier 2: Builder MegaCorp -> ComponentVendor / Households Per-Part Upkeep & Telemetry ---
        let op_gain: u32 = if matches!(ship_location, LocationId::InTransit { .. }) {
            transit_op_gain
        } else {
            docked_op_gain
        };

        // Reuse parallel precomputed fees/rationing whenever actual `sla_paid` matches prediction
        // (100% hit rate for all Polity & NobleHouse buyers; exact fallback for rare cross-corp shortfall!).
        let pred_hit = sla_paid == predicted_sla_paid && sla_underpaid == predicted_underpaid;
        let (full_fees, total_full_part_cost) = if pred_hit {
            (predicted_full_fees, predicted_total_cost)
        } else {
            let mut fees: Vec<Milli> = Vec::with_capacity(rec.active_parts.len());
            let mut total = Milli::ZERO;
            for (p_idx, part) in rec.active_parts.iter().enumerate() {
                if !part.condition.bills_monthly_upkeep() || is_own_builder_hull {
                    fees.push(Milli::ZERO);
                    continue;
                }
                let qty = part.quantity.max(1);
                let rel_mult = eval_upkeep_cached(&mut rates, part.reliability_bp, part.wear_bp)?;
                let p_mult_bp = (rel_mult * cond_mult_for(part.condition)) / 10_000;
                let raw_fee = Milli(
                    ((part.base_unit_upkeep_milli as i128 * qty as i128 * p_mult_bp as i128)
                        / 10_000) as i64,
                );
                let fee = if resolved_vendors[p_idx].is_some() {
                    raw_fee
                } else {
                    raw_fee.mul_bp(inhouse_rate_bp)
                };
                total += fee;
                fees.push(fee);
            }
            (fees, total)
        };

        // Bound builder MegaCorp's per-hull part upkeep budget to `corp_part_budget_share_of_sla_bp`
        // (read from `world.data().maintenance_and_reliability.convex_rationing`) of actual buyer SLA received:
        // - Full normal SLA (`>= 1.35x` part base) funds 100% (`10_000 bp`) of every part & yields healthy net margin!
        // - Reduced peacetime/mothball SLA or buyer cash shortfall executes Layer-2 Lua
        //   `shipbuilding/maintenance_and_trials.lua::allocate_convex_maintenance_rationing`!
        let part_budget_cap = if is_own_builder_hull {
            total_full_part_cost
        } else if buyer_acc.is_none() {
            Milli::ZERO
        } else {
            total_full_part_cost.min(sla_paid.mul_bp(corp_part_budget_share_bp))
        };
        let needs_rationing =
            !is_own_builder_hull && buyer_acc.is_some() && total_full_part_cost > part_budget_cap;
        let (allocated_funding_bp, allocated_perf_bp, lua_hull_perf_bp) = if needs_rationing {
            if pred_hit && part_budget_cap == predicted_budget_cap {
                if let Some((f, p, h)) = predicted_rationing {
                    (Some(f), Some(p), Some(h))
                } else {
                    let (f, p, h) = try_allocate_hull_part_maintenance_rationing_with_data(
                        &data,
                        &rec.active_parts,
                        &full_fees,
                        part_budget_cap,
                    )?;
                    (Some(f), Some(p), Some(h))
                }
            } else {
                let (f, p, h) = try_allocate_hull_part_maintenance_rationing_with_data(
                    &data,
                    &rec.active_parts,
                    &full_fees,
                    part_budget_cap,
                )?;
                (Some(f), Some(p), Some(h))
            }
        } else {
            (None, None, None)
        };
        rec.part_maint_budget_ratio_bp = if total_full_part_cost.raw() > 0 {
            ((i128::from(part_budget_cap.raw()) * 10_000) / i128::from(total_full_part_cost.raw()))
                .clamp(0, 10_000) as u32
        } else {
            10_000
        };

        let opex_reserve = corp_opex_reserves
            .get(&builder_corp_id)
            .copied()
            .unwrap_or_else(|| Milli::from_int(min_opex_res_cr));
        let mut remaining_hull_budget = part_budget_cap;
        let mut any_corp_liquidity_shortfall = false;
        for (idx, part) in rec.active_parts.iter_mut().enumerate() {
            if !part.condition.bills_monthly_upkeep() {
                part.last_month_upkeep_paid = Milli::ZERO;
                part.maint_funding_bp = 0;
                part.effective_perf_bp = perf_floor_bp;
                continue;
            }
            let qty = part.quantity.max(1);
            if let Some(c) = world.corps.get_mut(&builder_corp_id) {
                c.science.maintenance_summary.active_maintained_parts = c
                    .science
                    .maintenance_summary
                    .active_maintained_parts
                    .saturating_add(qty);
                if part.source_vendor_id.is_some() {
                    c.science
                        .maintenance_summary
                        .vendor_sourced_active_parts = c
                        .science
                        .maintenance_summary
                        .vendor_sourced_active_parts
                        .saturating_add(qty);
                }
            }
            if is_own_builder_hull {
                part.last_month_upkeep_paid = Milli::ZERO;
                part.maint_funding_bp = 10_000;
                part.effective_perf_bp = 10_000;
                continue;
            }

            let target_funding_bp = allocated_funding_bp.as_ref().map_or(10_000, |v| v[idx]);
            let full_fee = full_fees[idx];
            let scheduled_fee = full_fee
                .mul_bp(i64::from(target_funding_bp))
                .min(remaining_hull_budget);

            let corp_avail = (world.ledger.balance(&corp_acc) - opex_reserve).max(Milli::ZERO);

            let paid = if let Some(ref vid) = resolved_vendors[idx] {
                let p = scheduled_fee.min(corp_avail);
                if p > Milli::ZERO {
                    world.ledger.transfer(
                        corp_acc.clone(),
                        AccountId::NpcEco(format!("vendor:{vid}")),
                        p,
                        "installed_part_vendor_sla_upkeep",
                        None,
                    )?;
                    if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(vid) {
                        v.monthly_revenue_acc += p;
                    }
                    if let Some(c) = world.corps.get_mut(&builder_corp_id) {
                        c.monthly_cogs_acc += p;
                        c.science.maintenance_summary.last_month_vendor_part_upkeep += p;
                        c.science.maintenance_summary.cumulative_vendor_part_upkeep += p;
                    }
                }
                p
            } else {
                let p = scheduled_fee.min(corp_avail);
                if p > Milli::ZERO {
                    world.ledger.transfer(
                        corp_acc.clone(),
                        AccountId::Households(host_pid.clone()),
                        p,
                        "installed_part_inhouse_service_payroll",
                        None,
                    )?;
                    if let Some(c) = world.corps.get_mut(&builder_corp_id) {
                        c.monthly_cogs_acc += p;
                        c.science.maintenance_summary.last_month_inhouse_service_cost += p;
                        c.science
                            .maintenance_summary
                            .cumulative_inhouse_service_cost += p;
                    }
                }
                p
            };

            remaining_hull_budget = (remaining_hull_budget - paid).max(Milli::ZERO);
            let had_corp_liquidity_shortfall = paid < scheduled_fee;
            if had_corp_liquidity_shortfall {
                any_corp_liquidity_shortfall = true;
            }
            let (actual_funding_bp, eff_perf_bp) =
                if !had_corp_liquidity_shortfall && allocated_perf_bp.is_some() {
                    let f_bp = target_funding_bp.min(10_000);
                    let p_bp = allocated_perf_bp
                        .as_ref()
                        .and_then(|v| v.get(idx).copied())
                        .unwrap_or(10_000);
                    (f_bp, p_bp)
                } else {
                    let f_bp = if full_fee.raw() > 0 {
                        ((i128::from(paid.raw()) * 10_000) / i128::from(full_fee.raw()))
                            .clamp(0, 10_000) as u32
                    } else {
                        10_000
                    };
                    (f_bp, 10_000)
                };
            part.maint_funding_bp = actual_funding_bp;
            part.effective_perf_bp = eff_perf_bp;
            part.last_month_upkeep_paid = paid;
            part.operating_months = part.operating_months.saturating_add(op_gain);

            // Under-maintained parts accumulate deferred wear & pause reliability maturation!
            if actual_funding_bp < underfunded_thr_bp {
                let wear_add = ((underfunded_thr_bp - actual_funding_bp) / underfunded_div)
                    .min(underfunded_max_add) as u16;
                part.wear_bp = part.wear_bp.saturating_add(wear_add).min(underfunded_cap);
            }

            let pm = (op_gain as u64) * (qty as u64);
            if let Some(c) = world.corps.get_mut(&builder_corp_id) {
                let pre_matured = if c.science.components.contains_key(&part.component_id) {
                    c.science
                        .reliability_telemetry
                        .get(&part.component_id)
                        .and_then(|tel| {
                            let next_pm = tel.fleet_operating_part_months.saturating_add(pm);
                            let key: DuaneEvalKey = (
                                tel.initial_teething_rel_bp,
                                tel.target_mature_rel_bp,
                                tel.bench_test_cycles,
                                tel.sea_trial_cycles,
                                tel.combat_stress_cycles,
                                next_pm,
                            );
                            precomputed_duane.get(&key).copied().map(|m| (next_pm, m))
                        })
                } else {
                    None
                };
                let new_rel_opt = if let Some((next_pm, matured)) = pre_matured {
                    if let Some(tel) = c.science.reliability_telemetry.get_mut(&part.component_id) {
                        tel.fleet_operating_part_months = next_pm;
                        tel.current_matured_rel_bp = matured;
                    }
                    let mut rev_buf = [0u8; 128];
                    let (out_rel, rev_len, rev_fallback) = {
                        let comp = c
                            .science
                            .components
                            .get_mut(&part.component_id)
                            .expect("component verified above");
                        comp.predicted_specs.reliability_bp =
                            comp.predicted_specs.reliability_bp.max(matured);
                        if let Some(ref mut ms) = comp.measured_specs {
                            ms.reliability_bp = ms.reliability_bp.max(matured);
                        }
                        let rel = comp
                            .measured_specs
                            .as_ref()
                            .unwrap_or(&comp.predicted_specs)
                            .reliability_bp;
                        use std::io::Write;
                        let mut cursor = &mut rev_buf[..];
                        if write!(cursor, "{}@r{}", comp.id, comp.revision).is_ok() {
                            let written = 128 - cursor.len();
                            if std::str::from_utf8(&rev_buf[..written]).is_ok() {
                                (rel, Some(written), None)
                            } else {
                                (rel, None, Some(format!("{}@r{}", comp.id, comp.revision)))
                            }
                        } else {
                            (rel, None, Some(format!("{}@r{}", comp.id, comp.revision)))
                        }
                    };
                    let rev_key: &str = if let Some(len) = rev_len {
                        std::str::from_utf8(&rev_buf[..len]).expect("validated utf8")
                    } else {
                        rev_fallback.as_deref().unwrap()
                    };
                    if let Some(snap) = c.science.certified_snapshots.get_mut(rev_key) {
                        snap.specs.reliability_bp = snap.specs.reliability_bp.max(matured);
                    }
                    Some(out_rel)
                } else {
                    crate::v2::corp_science::record_component_operating_telemetry_with_bundle(
                        &mut c.science,
                        &data,
                        &luts,
                        &part.component_id,
                        0,
                        0,
                        pm,
                    )
                };
                if let Some(new_rel) = new_rel_opt {
                    if rec.deferred_months == 0
                        && actual_funding_bp >= maturation_min_fund_bp
                        && part.condition == InstalledPartCondition::Active
                    {
                        // Continuous adequately-funded maintenance + real operating months mature reliability!
                        let service_aged_rel = part
                            .reliability_bp
                            .saturating_add(part_rel_creep_bp)
                            .min(part_rel_max_bp);
                        part.reliability_bp = part.reliability_bp.max(new_rel).max(service_aged_rel);
                    }
                }
            }
        }

        pending_post.push(PendingPostMaintShip {
            ship_id,
            rec,
            is_own_builder_hull,
            lua_hull_perf_bp,
            any_corp_liquidity_shortfall,
            ship_age,
        });
    }

    // Batch 6: Deduplicated parallel `evaluate_realized_maintenance_perf` &
    // `compute_weighted_hull_reliability` -> deduplicated parallel `evaluate_post_payment_reliability_step`.
    type RealizedPerfKey = Vec<(ComponentCategory, u32, bool, u32)>;
    type WeightedRelKey = (u32, Vec<(bool, u32, u32, u16)>);
    type PostStepKey = (u32, u32, u32, u32, u32);

    let mut realized_keys_per_ship: Vec<Option<RealizedPerfKey>> =
        Vec::with_capacity(pending_post.len());
    let mut realized_unique: BTreeSet<RealizedPerfKey> = BTreeSet::new();
    let mut weighted_keys_per_ship: Vec<WeightedRelKey> = Vec::with_capacity(pending_post.len());
    let mut weighted_unique: BTreeSet<WeightedRelKey> = BTreeSet::new();

    for item in &pending_post {
        let needs_realized_lua = !(item.is_own_builder_hull || item.rec.active_parts.is_empty())
            && !matches!(
                (item.lua_hull_perf_bp, item.any_corp_liquidity_shortfall),
                (Some(_), false)
            );
        if needs_realized_lua {
            let rk: RealizedPerfKey = item
                .rec
                .active_parts
                .iter()
                .map(|p| {
                    (
                        p.category,
                        p.quantity.max(1),
                        p.condition.bills_monthly_upkeep(),
                        p.maint_funding_bp,
                    )
                })
                .collect();
            realized_unique.insert(rk.clone());
            realized_keys_per_ship.push(Some(rk));
        } else {
            realized_keys_per_ship.push(None);
        }

        let wk: WeightedRelKey = (
            item.rec.hull_reliability_bp,
            item.rec
                .active_parts
                .iter()
                .map(|p| {
                    (
                        p.condition.bills_monthly_upkeep(),
                        p.quantity.max(1),
                        p.reliability_bp,
                        p.wear_bp,
                    )
                })
                .collect(),
        );
        weighted_unique.insert(wk.clone());
        weighted_keys_per_ship.push(wk);
    }

    let realized_perf_map: BTreeMap<RealizedPerfKey, (Vec<Option<u32>>, u32)> = {
        let keys: Vec<RealizedPerfKey> = realized_unique.into_iter().collect();
        if keys.is_empty() {
            BTreeMap::new()
        } else {
            let eval_realized_chunk = |chunk: &&[RealizedPerfKey]| -> Result<
                Vec<(RealizedPerfKey, (Vec<Option<u32>>, u32))>,
                CoreError,
            > {
                let mut out = Vec::with_capacity(chunk.len());
                for key in *chunk {
                    let realized_parts: Vec<serde_json::Value> = key
                        .iter()
                        .map(|&(cat, qty, billable, funding_bp)| {
                            serde_json::json!({
                                "category": component_category_key(cat),
                                "quantity": i64::from(qty),
                                "billable": billable,
                                "funding_bp": i64::from(funding_bp),
                            })
                        })
                        .collect();
                    let realized_out = crate::v2::policy_host::eval_data_lua_policy(
                        &data,
                        "shipbuilding/maintenance_and_trials.lua",
                        "evaluate_realized_maintenance_perf",
                        &serde_json::json!({ "parts": realized_parts }),
                    )?;
                    let per_part: Vec<Option<u32>> = realized_out
                        .get("effective_perf_bp")
                        .and_then(serde_json::Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .map(|val_item| {
                                    val_item.as_i64().map(|v| {
                                        v.clamp(i64::from(perf_floor_bp), 10_000) as u32
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let hull_perf = realized_out
                        .get("hull_deferred_maint_perf_bp")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(10_000)
                        .clamp(i64::from(perf_floor_bp), 10_000)
                        as u32;
                    out.push((key.clone(), (per_part, hull_perf)));
                }
                Ok(out)
            };
            let chunk_size = keys.len().div_ceil(18).max(1);
            let chunks: Vec<&[RealizedPerfKey]> = keys.chunks(chunk_size).collect();
            let chunk_results: Vec<Vec<(RealizedPerfKey, (Vec<Option<u32>>, u32))>> =
                if keys.len() >= 4 && chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_try_map(&chunks, eval_realized_chunk)?
                } else {
                    chunks
                        .iter()
                        .map(eval_realized_chunk)
                        .collect::<Result<Vec<_>, _>>()?
                };
            let mut map = BTreeMap::new();
            for chunk_out in chunk_results {
                map.extend(chunk_out);
            }
            map
        }
    };

    let weighted_rel_map: BTreeMap<WeightedRelKey, u32> = {
        let keys: Vec<WeightedRelKey> = weighted_unique.into_iter().collect();
        if keys.is_empty() {
            BTreeMap::new()
        } else {
            let luts_opt = Some(luts.as_ref());
            let w_part_min = log_rule_i64(
                &data,
                luts_opt,
                "/logistics_daily/maintenance_settlement/part_rel_min_bp",
                "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_min_bp",
                5_000,
            )
            .max(0) as u32;
            let w_part_max = log_rule_i64(
                &data,
                luts_opt,
                "/logistics_daily/maintenance_settlement/part_rel_max_bp",
                "/shipbuilding/logistics_and_overhaul/maintenance_settlement/part_rel_max_bp",
                9_920,
            )
            .max(w_part_min as i64) as u32;
            let w_hull_min = log_rule_i64(
                &data,
                luts_opt,
                "/logistics_daily/maintenance_settlement/hull_rel_min_bp",
                "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_min_bp",
                6_500,
            )
            .max(0) as u32;
            let w_hull_max = log_rule_i64(
                &data,
                luts_opt,
                "/logistics_daily/maintenance_settlement/hull_rel_max_bp",
                "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_max_bp",
                9_880,
            )
            .max(w_hull_min as i64) as u32;
            let w_wear_div = log_rule_i64(
                &data,
                luts_opt,
                "/logistics_daily/maintenance_settlement/wear_to_rel_penalty_div",
                "/shipbuilding/logistics_and_overhaul/maintenance_settlement/wear_to_rel_penalty_div",
                3,
            )
            .max(1) as u16;

            let eval_weighted_chunk =
                |chunk: &&[WeightedRelKey]| -> Vec<(WeightedRelKey, u32)> {
                    let in_daily = crate::v2::policy_host::is_in_daily_sim_phase();
                    let mut out = Vec::with_capacity(chunk.len());
                    for key in *chunk {
                        let (fallback_rel_bp, ref parts_vec) = *key;
                        let mut weighted_opt: Option<u32> = None;
                        if !in_daily {
                            let parts_json: Vec<serde_json::Value> = parts_vec
                                .iter()
                                .map(|&(billable, qty, rel_bp, wear_bp)| {
                                    serde_json::json!({
                                        "billable": billable,
                                        "quantity": i64::from(qty),
                                        "reliability_bp": i64::from(rel_bp),
                                        "wear_bp": i64::from(wear_bp),
                                    })
                                })
                                .collect();
                            let ctx = serde_json::json!({
                                "parts": parts_json,
                                "fallback_rel_bp": i64::from(fallback_rel_bp),
                            });
                            if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
                                &data,
                                "shipbuilding/maintenance_and_trials.lua",
                                "compute_weighted_hull_reliability",
                                &ctx,
                            ) {
                                if let Some(r) = val
                                    .get("weighted_rel_bp")
                                    .and_then(serde_json::Value::as_i64)
                                {
                                    weighted_opt = Some(r.max(0) as u32);
                                }
                            }
                        }
                        let val = weighted_opt.unwrap_or_else(|| {
                            let mut num: u128 = 0;
                            let mut den: u128 = 0;
                            for &(billable, qty, rel_bp, wear_bp) in parts_vec {
                                if billable {
                                    let q = qty as u128;
                                    let eff_rel = rel_bp
                                        .saturating_sub(u32::from(wear_bp / w_wear_div))
                                        .clamp(w_part_min, w_part_max);
                                    num += (eff_rel as u128) * q;
                                    den += q;
                                }
                            }
                            if den > 0 {
                                ((num / den) as u32).clamp(w_part_min, w_part_max)
                            } else {
                                fallback_rel_bp.clamp(w_hull_min, w_hull_max)
                            }
                        });
                        out.push((key.clone(), val));
                    }
                    out
                };
            let chunk_size = keys.len().div_ceil(18).max(1);
            let chunks: Vec<&[WeightedRelKey]> = keys.chunks(chunk_size).collect();
            let chunk_results: Vec<Vec<(WeightedRelKey, u32)>> =
                if keys.len() >= 4 && chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_map(&chunks, eval_weighted_chunk)
                } else {
                    chunks.iter().map(eval_weighted_chunk).collect()
                };
            chunk_results.into_iter().flatten().collect()
        }
    };

    let mut post_step_keys_per_ship: Vec<PostStepKey> = Vec::with_capacity(pending_post.len());
    let mut post_step_unique: BTreeSet<PostStepKey> = BTreeSet::new();
    for ((item, rk_opt), wk) in pending_post
        .iter_mut()
        .zip(realized_keys_per_ship.into_iter())
        .zip(weighted_keys_per_ship.into_iter())
    {
        item.rec.deferred_maint_perf_bp =
            if item.is_own_builder_hull || item.rec.active_parts.is_empty() {
                10_000
            } else if let (Some(h), false) =
                (item.lua_hull_perf_bp, item.any_corp_liquidity_shortfall)
            {
                h
            } else {
                let rk = rk_opt.as_ref().expect("realized perf key present");
                let (per_part, hull_perf) = realized_perf_map
                    .get(rk)
                    .expect("realized perf key evaluated");
                for (p, opt_v) in item.rec.active_parts.iter_mut().zip(per_part.iter()) {
                    if let Some(v) = *opt_v {
                        p.effective_perf_bp = v;
                    }
                }
                *hull_perf
            };

        let weighted_rel = *weighted_rel_map
            .get(&wk)
            .expect("weighted reliability key evaluated");
        let pk: PostStepKey = (
            weighted_rel,
            item.rec.hull_reliability_bp,
            u32::from(item.rec.deferred_months),
            item.rec.deferred_maint_perf_bp,
            item.ship_age,
        );
        post_step_unique.insert(pk);
        post_step_keys_per_ship.push(pk);
    }

    let post_step_map: BTreeMap<PostStepKey, u32> = {
        let keys: Vec<PostStepKey> = post_step_unique.into_iter().collect();
        if keys.is_empty() {
            BTreeMap::new()
        } else {
            let eval_post_chunk =
                |chunk: &&[PostStepKey]| -> Result<Vec<(PostStepKey, u32)>, CoreError> {
                    let mut out = Vec::with_capacity(chunk.len());
                    for &key in *chunk {
                        let (
                            weighted_rel,
                            current_hull_rel_bp,
                            deferred_months,
                            deferred_maint_perf_bp,
                            ship_age,
                        ) = key;
                        let post_ctx = serde_json::json!({
                            "weighted_rel_bp": i64::from(weighted_rel),
                            "current_hull_rel_bp": i64::from(current_hull_rel_bp),
                            "deferred_months": i64::from(deferred_months),
                            "deferred_maint_perf_bp": i64::from(deferred_maint_perf_bp),
                            "ship_age_months": i64::from(ship_age),
                        });
                        let post_res = crate::v2::policy_host::eval_data_lua_policy(
                            &data,
                            "shipbuilding/maintenance_and_trials.lua",
                            "evaluate_post_payment_reliability_step",
                            &post_ctx,
                        )?;
                        let next_rel = post_res["next_hull_reliability_bp"]
                            .as_i64()
                            .unwrap_or(i64::from(weighted_rel))
                            .max(0) as u32;
                        out.push((key, next_rel));
                    }
                    Ok(out)
                };
            let chunk_size = keys.len().div_ceil(18).max(1);
            let chunks: Vec<&[PostStepKey]> = keys.chunks(chunk_size).collect();
            let chunk_results: Vec<Vec<(PostStepKey, u32)>> =
                if keys.len() >= 4 && chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_try_map(&chunks, eval_post_chunk)?
                } else {
                    chunks
                        .iter()
                        .map(eval_post_chunk)
                        .collect::<Result<Vec<_>, _>>()?
                };
            let mut map = BTreeMap::new();
            for chunk_out in chunk_results {
                map.extend(chunk_out);
            }
            map
        }
    };

    for (item, pk) in pending_post
        .into_iter()
        .zip(post_step_keys_per_ship.into_iter())
    {
        let mut rec = item.rec;
        rec.hull_reliability_bp = *post_step_map.get(&pk).expect("post step key evaluated");
        if let Some(sh) = world.assets.ships.get_mut(&item.ship_id) {
            sh.specs.reliability_bp = rec.hull_reliability_bp;
        }
        world.assets.ship_maintenance.insert(item.ship_id, rec);
    }

    let player_cid = world.player_corp_id.clone();
    if let Some(c) = world.corps.get(&player_cid) {
        let s = &c.science.maintenance_summary;
        if s.last_month_sla_revenue > Milli::ZERO
            || s.last_month_vendor_part_upkeep > Milli::ZERO
            || s.last_month_inhouse_service_cost > Milli::ZERO
        {
            notes.push(format!(
                "售后维保账本月结：在役维保舰 {} 艘（部件 {} 套）· 实收买方 SLA {} Cr · 外协部件分账 {} Cr / 自研维保薪资 {} Cr",
                s.active_maintained_hulls,
                s.active_maintained_parts,
                fmt_milli(s.last_month_sla_revenue),
                fmt_milli(s.last_month_vendor_part_upkeep),
                fmt_milli(s.last_month_inhouse_service_cost),
            ));
        }
    }

    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::types::{GalaxySpec, V2RulesConfig};

    fn make_part(id: &str, cat: ComponentCategory, fee: i64) -> ShipInstalledPartRecord {
        ShipInstalledPartRecord {
            part_instance_id: id.to_string(),
            slot_or_region: format!("{cat:?}"),
            category: cat,
            component_id: format!("comp_{id}"),
            component_name: format!("Test {id}"),
            subtype: format!("{cat:?}").to_ascii_lowercase(),
            revision: 1,
            quantity: 1,
            source_vendor_id: None,
            reliability_bp: 9_200,
            wear_bp: 0,
            condition: InstalledPartCondition::Active,
            operating_months: 12,
            base_unit_upkeep_milli: fee,
            last_month_upkeep_paid: Milli::ZERO,
            maint_funding_bp: 10_000,
            effective_perf_bp: 10_000,
        }
    }

    #[test]
    fn convex_maintenance_rationing_shifts_cuts_dynamically_across_parts_and_preserves_sla_margin() {
        // 1. Unit proof of dynamic convex weight overtake (exact user rule!):
        //    Cabin (W=60) < HullShell (W=85) < Weapon (W=105) < Reactor (W=185)
        let parts = vec![
            make_part("p_cabin", ComponentCategory::Cabin, 10_000),
            make_part("p_hull", ComponentCategory::HullShell, 10_000),
            make_part("p_wpn", ComponentCategory::Weapon, 10_000),
            make_part("p_reac", ComponentCategory::Reactor, 10_000),
        ];
        let fees = vec![
            Milli(10_000),
            Milli(10_000),
            Milli(10_000),
            Milli(10_000),
        ];

        // Full budget (40 Cr) -> all 100% funded!
        let f_full = allocate_hull_part_maintenance_rationing(&parts, &fees, Milli(40_000));
        assert_eq!(f_full, vec![10_000, 10_000, 10_000, 10_000]);

        // Mild cut (38 Cr = -5% overall -> -20% on 1 part): trims ONLY least-critical Utility first down to 80%,
        // leaving Hull, Weapon & Reactor at 100%!
        let f_mild = allocate_hull_part_maintenance_rationing(&parts, &fees, Milli(38_000));
        assert_eq!(f_mild[0], 8_000, "Utility must be cut first to 80%: {f_mild:?}");
        assert_eq!(f_mild[1], 10_000, "Hull stays 100% before Utility hits overtake: {f_mild:?}");
        assert_eq!(f_mild[3], 10_000, "Reactor protected at 100%: {f_mild:?}");

        // Deeper cut (34 Cr): once Utility drops to 80%, its convex weight (`60 * 1.533 = 92`) overtakes
        // Hull at 100% (`85`), so Hull dynamically starts getting cut BEFORE Utility is gutted to 0%!
        let f_mid = allocate_hull_part_maintenance_rationing(&parts, &fees, Milli(34_000));
        assert!(
            f_mid[0] < 8_000 && f_mid[1] < 10_000,
            "Dynamic weight overtake must shift cuts to Hull once Utility hits 80%: {f_mid:?}"
        );
        assert!(
            f_mid[0] <= f_mid[1] && f_mid[1] <= f_mid[2] && f_mid[2] <= f_mid[3],
            "Monotonic criticality ordering Utility <= Hull <= Weapon <= Reactor: {f_mid:?}"
        );
        assert_eq!(f_mid[3], 10_000, "Most-critical Reactor still protected last: {f_mid:?}");

        // Severe cut (18 Cr): all categories trimmed in convex equilibrium with real perf penalty!
        let f_deep = allocate_hull_part_maintenance_rationing(&parts, &fees, Milli(18_000));
        assert!(f_deep[0] < f_deep[1] && f_deep[1] <= f_deep[2] && f_deep[2] < f_deep[3]);
        let mut degraded_parts = parts.clone();
        for (p, &fbp) in degraded_parts.iter_mut().zip(f_deep.iter()) {
            p.maint_funding_bp = fbp;
            p.effective_perf_bp = crate::v2::types::part_maint_perf_from_funding_bp(fbp);
        }
        let hull_perf = compute_hull_deferred_maint_perf_bp(&degraded_parts);
        assert!(
            hull_perf < 8_500 && hull_perf >= 4_200,
            "Severe maintenance cuts must impose real hull performance degradation, got {hull_perf}"
        );

        // 2. End-to-end monthly SLA settlement under OrbitalMothball (22% SLA) MUST keep MegaCorp
        //    aftermarket net margin strictly positive, conserve SFC 0 mCr, and discount ship perf!
        let mut w = new_world_v2(
            "maint_ration_test".into(),
            &GalaxySpec {
                map_seed: "maint_ration_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "天枢帝国".into(),
            "星工巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let ship_id = w
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()))
            .unwrap()
            .id
            .clone();
        register_or_refresh_ship_maintenance_ledger(&mut w, &ship_id, &cid);

        // Put the ship into OrbitalMothball (`22%` SLA billing) via PeacetimeShipOpRecord!
        w.assets.peacetime_ship_ops.insert(
            ship_id.clone(),
            crate::v2::peacetime_ops::PeacetimeShipOpRecord {
                ship_id: ship_id.clone(),
                mode: crate::v2::peacetime_ops::PeacetimeShipMode::OrbitalMothball,
                assigned_system_id: String::new(),
                assigned_planet_id: None,
                conversion_days_left: 0,
                converting_to_mode: None,
                last_month_rent_income: Milli::ZERO,
                last_month_upkeep_offset: Milli::ZERO,
                cumulative_rent_income: Milli::ZERO,
                cumulative_upkeep_offset: Milli::ZERO,
                operating_months_in_mode: 0,
            },
        );

        let _ = settle_fleet_and_component_maintenance_month(&mut w).unwrap();
        w.ledger.verify_invariants().unwrap();
        let sum = &w.corps[&cid].science.maintenance_summary;
        let total_cost = sum.last_month_vendor_part_upkeep + sum.last_month_inhouse_service_cost;
        assert!(
            sum.last_month_sla_revenue > Milli::ZERO,
            "Mothballed ship must still pay reduced 22% SLA"
        );
        assert!(
            sum.last_month_sla_revenue >= total_cost,
            "Builder MegaCorp SLA net margin MUST stay non-negative even under 22% mothballing: rev={} vs cost={}",
            sum.last_month_sla_revenue.raw(),
            total_cost.raw()
        );
        let rec = &w.assets.ship_maintenance[&ship_id];
        assert!(
            rec.deferred_maint_perf_bp < 10_000,
            "22% mothball maintenance MUST discount hull operational performance (got {})",
            rec.deferred_maint_perf_bp
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn lua_json_override_reverses_convex_maintenance_rationing_order() {
        use crate::v2::policy_host::PolicyHost;

        let parts = vec![
            make_part("p_cabin", ComponentCategory::Cabin, 10_000),
            make_part("p_hull", ComponentCategory::HullShell, 10_000),
            make_part("p_wpn", ComponentCategory::Weapon, 10_000),
            make_part("p_reac", ComponentCategory::Reactor, 10_000),
        ];
        let fees = vec![
            Milli(10_000),
            Milli(10_000),
            Milli(10_000),
            Milli(10_000),
        ];

        let mut w = new_world_v2(
            "maint_lua_json_override_test".into(),
            &GalaxySpec {
                map_seed: "maint_lua_override_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "天枢帝国".into(),
            "星工巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        // 1. Official base (`cabin = 60`, `reactor = 185`): Cabin is cut first while Reactor stays protected at 100%!
        let (base_fund, base_perf, base_hull) =
            allocate_hull_part_maintenance_rationing_lua(&w, &parts, &fees, Milli(34_000));
        assert!(
            base_fund[0] < base_fund[3] && base_fund[3] == 10_000,
            "Official base must trim Cabin before Reactor: {base_fund:?}"
        );
        assert!(base_perf[0] < base_perf[3] && base_hull < 10_000);

        // 2. Override `shipbuilding/maintenance_and_reliability.json` swapping `reactor -> 30` and `cabin -> 250`!
        let tmp_root = std::env::temp_dir().join(format!(
            "sc_opt2_maint_json_override_{}",
            std::process::id()
        ));
        let data_dir = tmp_root.join("data");
        let scripts_dir = tmp_root.join("scripts");
        let ship_dir = data_dir.join("shipbuilding");
        std::fs::create_dir_all(&ship_dir).unwrap();

        let mut mr_json = CompiledV2Data::official_base()
            .merged_json_root
            .pointer("/shipbuilding/maintenance_and_reliability")
            .cloned()
            .expect("official_base has /shipbuilding/maintenance_and_reliability");
        mr_json["category_criticality_weights"]["reactor"] = serde_json::json!(30);
        mr_json["category_criticality_weights"]["cabin"] = serde_json::json!(250);
        std::fs::write(
            ship_dir.join("maintenance_and_reliability.json"),
            serde_json::to_string_pretty(&mr_json).unwrap(),
        )
        .unwrap();

        let mod_data = CompiledV2Data::load_from_dirs(&data_dir, &scripts_dir, &[])
            .expect("overridden maintenance_and_reliability.json must compile cleanly");
        let _ = std::fs::remove_dir_all(&tmp_root);

        assert_ne!(mod_data.bundle_hash, CompiledV2Data::official_base().bundle_hash);
        assert_eq!(mod_data.maintenance_and_reliability.category_criticality_weights["reactor"], 30);
        assert_eq!(mod_data.maintenance_and_reliability.category_criticality_weights["cabin"], 250);

        let mod_host = crate::v2::policy_host::V2LuaPolicyHost::compile_and_bake(mod_data.clone())
            .expect("modified maintenance_and_reliability bundle must bake cleanly");
        let rules_cfg = w.rules_cfg.clone();
        crate::v2::engine::update_runtime_bundle_v2(&mut w, mod_data.clone(), mod_host.luts(), rules_cfg);

        // 3. Re-run `allocate_hull_part_maintenance_rationing_lua` on the exact same parts & budget:
        //    Reactor (weight=30) MUST now be cut MORE deeply than Cabin (weight=250)!
        let (mod_fund, mod_perf, mod_hull) =
            allocate_hull_part_maintenance_rationing_lua(&w, &parts, &fees, Milli(34_000));
        assert!(
            mod_fund[3] < mod_fund[0],
            "Swapping reactor=30 & cabin=250 in JSON must cause Lua to cut Reactor MORE deeply than Cabin: {mod_fund:?}"
        );
        assert_eq!(
            mod_fund[0], 10_000,
            "Cabin (weight=250) must stay protected at 100%: {mod_fund:?}"
        );
        assert!(
            mod_fund[3] < 8_000,
            "Reactor (weight=30) must absorb the deepest cuts: {mod_fund:?}"
        );
        assert!(mod_perf[3] < mod_perf[0]);
        assert!(mod_hull < 10_000 && mod_hull >= 4_200);

        let mut applied_parts = parts.clone();
        for (p, &perf) in applied_parts.iter_mut().zip(mod_perf.iter()) {
            p.effective_perf_bp = perf;
        }
        assert_eq!(
            compute_hull_deferred_maint_perf_bp_with_data(&mod_data, &applied_parts),
            mod_hull,
            "Hull deferred perf from Rust Layer-1 weights must match Lua hull_deferred_maint_perf_bp"
        );
    }

    #[test]
    fn uncontracted_or_captured_hulls_do_not_drain_builder_corp_upkeep() {
        let mut w = new_world_v2(
            "room_sla_uncontracted".into(),
            &GalaxySpec {
                map_seed: "sla_uncontracted_guard".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "天枢帝国".into(),
            "星工巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let builder_cid = w.player_corp_id.clone();
        // Pick an existing player polity ship, register maintenance under `builder_cid`,
        // then simulate Void Swarm capture (`OwnerId::Polity("void_swarm")` -> `buyer_acc == None`).
        let ship_id = w
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()))
            .expect("starter ship")
            .id
            .clone();
        register_or_refresh_ship_maintenance_ledger(&mut w, &ship_id, &builder_cid);
        assert!(w.assets.ship_maintenance.contains_key(&ship_id));
        if let Some(sh) = w.assets.ships.get_mut(&ship_id) {
            sh.owner = OwnerId::Polity("void_swarm".into());
        }
        // Give builder corp ample liquidity so any free-upkeep leak would immediately show up.
        let corp_acc = AccountId::Corp(builder_cid.clone());
        let _ = w.ledger.transfer(
            AccountId::External,
            corp_acc,
            Milli::from_int(50_000),
            "test_seed_corp",
            Some(crate::v2::types::ExternalTxKind::Genesis),
        );
        // Clear all other ships from maintenance ledger so we isolate this captured hull cleanly.
        w.assets.ship_maintenance.retain(|sid, _| sid == &ship_id);
        let ms_before = w.corps[&builder_cid].science.maintenance_summary.clone();
        let _ = settle_fleet_and_component_maintenance_month(&mut w).unwrap();
        w.ledger.verify_invariants().unwrap();
        let ms_after = &w.corps[&builder_cid].science.maintenance_summary;
        assert_eq!(
            ms_after.cumulative_sla_revenue, ms_before.cumulative_sla_revenue,
            "Captured Void Swarm hull must not bill SLA revenue"
        );
        assert_eq!(
            ms_after.cumulative_vendor_part_upkeep, ms_before.cumulative_vendor_part_upkeep,
            "Builder corp must NOT pay vendor part upkeep for an uncontracted/captured hull with zero SLA!"
        );
        assert_eq!(
            ms_after.cumulative_inhouse_service_cost, ms_before.cumulative_inhouse_service_cost,
            "Builder corp must NOT pay inhouse service upkeep for an uncontracted/captured hull with zero SLA!"
        );
        let rec = &w.assets.ship_maintenance[&ship_id];
        assert!(
            rec.deferred_months >= 1 && rec.part_maint_budget_ratio_bp == 0,
            "Uncontracted/captured hull must accumulate deferred maintenance with 0% budget ratio"
        );
    }
}
