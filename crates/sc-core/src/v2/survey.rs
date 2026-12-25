//! StarCompany V2 Independent Deep-Space Survey / Exploration Agency & Survey Ship Procurement.
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `u128` / `i128` / `bp`), ZERO `f64`, ZERO Lua.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - All monetary flows strictly via `world.ledger` honoring SFC I1–I4
//!   (`Polity -> SurveyAgency`, `SurveyAgency -> Corp`, `SurveyAgency -> DomesticCorpPool`).
//! - All IDs via `world.ids.alloc(...)` (ZERO `Uuid::new_v4()`).

use std::collections::{BTreeMap, BTreeSet};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::corp_industry;
use crate::v2::types::{
    AccountId, BlueprintV2, EmpireWonderKind, EscrowSubAccount, FrozenShipSpecs, HullClass,
    JitProcurementChannel, SurveyAgencyState, SurveyOrder, SurveyShip, SurveyShipOrderOffer,
    WorldV2, SURVEY_SHIP_MIN_PRICE_TRADE,
};

/// Base daily survey progress rate in bp (`700 bp/day` ≈ 14–15 days at 1.0x ship * 1.0x crew * 1.0x budget).
pub const BASE_SURVEY_DAILY_RATE_BP: u32 = 700;
pub const SURVEY_STANDARD_FEE: i64 = 40;
pub const SURVEY_EXPEDITED_FEE: i64 = 100;
pub const SURVEY_ROYAL_RUSH_FEE: i64 = 200;

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

fn resource_zh_name(res_id: &str) -> &str {
    match res_id {
        "minerals" => "基础矿物",
        "energy" => "能源电池",
        "food" => "战略粮食",
        "alloys" => "星舰合金",
        "consumer_goods" => "消费品",
        "luxury_goods" => "奢侈品",
        "composites" => "复合材料",
        "superconductors" => "超导元件",
        "armor_plate" => "装甲板",
        "rare_gas" => "稀有气体",
        _ => res_id,
    }
}

fn default_agency_name(world: &WorldV2, polity_id: &str) -> String {
    if let Some(pol) = world.polities.get(polity_id) {
        let short: String = pol.name.chars().take(2).collect();
        if !short.is_empty() {
            return format!("{short}星海勘探公司");
        }
    }
    "星海深空勘探公司".to_string()
}

fn apply_astral_beacon_discount(world: &WorldV2, polity_id: &str, base_fee: Milli) -> Milli {
    if crate::v2::planetary::has_completed_wonder(world, polity_id, EmpireWonderKind::AstralBeacon)
    {
        base_fee.mul_bp(6_000).max(Milli::from_int(10))
    } else {
        base_fee
    }
}

fn compute_rate_bp(ship_cap: u32, crew_skill_bp: u32, funding_mult_bp: u32) -> u32 {
    let ship_bp = ship_cap.max(5_000) as u128;
    let skill_bp = crew_skill_bp.max(5_000) as u128;
    let fund_bp = funding_mult_bp.max(10_000) as u128;
    let rate = (BASE_SURVEY_DAILY_RATE_BP as u128 * ship_bp / 10_000 * skill_bp / 10_000 * fund_bp
        / 10_000) as u32;
    rate.clamp(250, 5_000)
}

fn best_ship_cap_bp(agency: &SurveyAgencyState) -> u32 {
    agency
        .ships
        .iter()
        .map(|s| s.capability_bp)
        .max()
        .unwrap_or(10_000)
        .max(5_000)
}

fn best_available_ship_and_skill(agency: Option<&SurveyAgencyState>) -> (u32, u32) {
    let Some(a) = agency else {
        return (10_000, 10_000);
    };
    let cap = a
        .ships
        .iter()
        .filter(|s| s.assigned_system_id.is_none())
        .map(|s| s.capability_bp)
        .max()
        .or_else(|| a.ships.iter().map(|s| s.capability_bp).max())
        .unwrap_or(10_000)
        .max(5_000);
    let skill = if a.crew_skill_bp == 0 {
        10_000
    } else {
        a.crew_skill_bp.max(5_000)
    };
    (cap, skill)
}

fn assign_idle_ships_to_orders(agency: &mut SurveyAgencyState) {
    for order in &mut agency.orders {
        if order.assigned_ship_id.is_some() {
            continue;
        }
        let free_idx = agency
            .ships
            .iter()
            .enumerate()
            .filter(|(_, s)| s.assigned_system_id.is_none())
            .max_by(|(_, a), (_, b)| {
                a.capability_bp
                    .cmp(&b.capability_bp)
                    .then_with(|| b.id.cmp(&a.id))
            })
            .map(|(i, _)| i);
        if let Some(idx) = free_idx {
            agency.ships[idx].assigned_system_id = Some(order.system_id.clone());
            order.assigned_ship_id = Some(agency.ships[idx].id.clone());
        } else {
            break;
        }
    }
}

fn build_discovery_summary(world: &WorldV2, polity_id: &str, system_id: &str) -> String {
    let Some(sys) = world.galaxy.systems.get(system_id) else {
        return format!("🔭 探明星系 {system_id}");
    };
    let sys_name = &sys.name;
    let mut hab_count = 0u32;
    let mut res_totals: BTreeMap<String, Milli> = BTreeMap::new();
    for pid in &sys.planet_ids {
        if let Some(pl) = world.galaxy.planets.get(pid) {
            if pl.habitable {
                hab_count += 1;
            }
            for did in &pl.deposits {
                if let Some(dep) = world.galaxy.deposits.get(did) {
                    *res_totals
                        .entry(dep.resource_id.clone())
                        .or_insert(Milli::ZERO) += dep.base_capacity;
                }
            }
        }
    }
    let res_text = if res_totals.is_empty() {
        "无大型矿脉".to_string()
    } else {
        res_totals
            .iter()
            .map(|(k, v)| format!("{}{}/月", resource_zh_name(k), v.raw() / 1_000))
            .collect::<Vec<_>>()
            .join("、")
    };
    let contact_note = sys
        .owner_polity
        .as_deref()
        .filter(|o| *o != polity_id)
        .and_then(|o| world.polities.get(o))
        .map(|p| format!(" · 首次接触外星政权「{}」！", p.name))
        .unwrap_or_default();

    format!("🔭 探明 {sys_name}：{hab_count} 颗宜居星，资源 {res_text}{contact_note}")
}

/// Ensure a polity has an initialized `SurveyAgencyState` with at least one starter survey vessel.
pub fn ensure_survey_agency(world: &mut WorldV2, polity_id: &str) {
    let needs_init = match world.survey_agencies.get(polity_id) {
        None => true,
        Some(a) => a.ships.is_empty(),
    };
    if !needs_init {
        return;
    }

    let name = default_agency_name(world, polity_id);
    let initial_ship = SurveyShip {
        id: format!("sv_{polity_id}_0"),
        name: "初航号深空测绘艇".into(),
        capability_bp: 10_000,
        origin: "initial".into(),
        assigned_system_id: None,
    };

    match world.survey_agencies.get_mut(polity_id) {
        Some(agency) => {
            if agency.polity_id.is_empty() {
                agency.polity_id = polity_id.to_string();
            }
            if agency.name.is_empty() {
                agency.name = name;
            }
            if agency.crew_skill_bp == 0 {
                agency.crew_skill_bp = 10_000;
            }
            if agency.ships.is_empty() {
                agency.ships.push(initial_ship);
            }
        }
        None => {
            world.survey_agencies.insert(
                polity_id.to_string(),
                SurveyAgencyState {
                    polity_id: polity_id.to_string(),
                    name,
                    crew_skill_bp: 10_000,
                    ships: vec![initial_ship],
                    orders: Vec::new(),
                    completed_surveys: 0,
                    active_ship_offer: None,
                    pending_shipyard_orders: 0,
                },
            );
        }
    }
}

/// Compute pure-integer daily survey progress rate in bp (`250..=5_000`) for a `SurveyOrder`.
pub fn compute_order_daily_rate_bp(agency: &SurveyAgencyState, order: &SurveyOrder) -> u32 {
    let ship_cap = order
        .assigned_ship_id
        .as_deref()
        .and_then(|sid| agency.ships.iter().find(|s| s.id == sid))
        .map(|s| s.capability_bp)
        .unwrap_or_else(|| best_ship_cap_bp(agency));
    compute_rate_bp(ship_cap, agency.crew_skill_bp, order.funding_mult_bp)
}

/// Compute the 3 authoritative survey budget tier quotes `(tier, label, fee, funding_mult_bp, est_days)`.
pub fn compute_survey_tier_quotes(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(String, String, Milli, u32, u32)> {
    let (ship_cap, skill_bp) = best_available_ship_and_skill(world.survey_agencies.get(polity_id));
    let tiers = [
        ("standard", "标准测绘", SURVEY_STANDARD_FEE, 10_000u32),
        ("expedited", "加急勘探", SURVEY_EXPEDITED_FEE, 16_000u32),
        ("royal_rush", "皇家特快", SURVEY_ROYAL_RUSH_FEE, 24_000u32),
    ];
    tiers
        .into_iter()
        .map(|(tier, label, base_cr, mult_bp)| {
            let fee = apply_astral_beacon_discount(world, polity_id, Milli::from_int(base_cr));
            let daily_rate = compute_rate_bp(ship_cap, skill_bp, mult_bp);
            let est_days = 10_000u32.div_ceil(daily_rate.max(1));
            (tier.to_string(), label.to_string(), fee, mult_bp, est_days)
        })
        .collect()
}

/// Compute survey vessel capability in bp (`10_500..=18_000`) derived strictly from real ship specs.
pub fn compute_blueprint_survey_capability_bp(specs: &FrozenShipSpecs) -> u32 {
    let dv_bonus = ((specs.delta_v_milli - 3_500).max(0) / 2).min(3_000);
    let accel_bonus = ((specs.accel_milli - 1_200).max(0) / 2).min(1_500);
    let ew_bonus = ((specs.ew_power_bp as i64) / 2).min(1_500);
    let rel_bonus = ((specs.reliability_bp as i64 - 8_000).max(0) / 2).min(1_500);
    (10_500 + dv_bonus + accel_bonus + ew_bonus + rel_bonus).clamp(10_500, 18_000) as u32
}

/// Emit a survey ship order offer to the host MegaCorp (or purchase a commercial vessel for AI polities)
/// once the agency has sufficient accumulated fees and active workload.
pub fn maybe_emit_survey_ship_offer(
    world: &mut WorldV2,
    polity_id: &str,
) -> Result<Option<String>, CoreError> {
    if world.polities.get(polity_id).is_none_or(|p| p.defeated) {
        return Ok(None);
    }
    let Some((ships_len, orders_len, completed, has_offer, pending, agency_name)) =
        world.survey_agencies.get(polity_id).map(|a| {
            (
                a.ships.len(),
                a.orders.len(),
                a.completed_surveys,
                a.active_ship_offer.is_some(),
                a.pending_shipyard_orders,
                a.name.clone(),
            )
        })
    else {
        return Ok(None);
    };

    let min_price = Milli::from_int(SURVEY_SHIP_MIN_PRICE_TRADE);
    let bal = world
        .ledger
        .balance(&AccountId::SurveyAgency(polity_id.to_string()));
    let workload_ready = orders_len >= ships_len || (completed as usize) >= ships_len;

    if ships_len >= 4 || has_offer || pending > 0 || !workload_ready || bal < min_price {
        return Ok(None);
    }

    let has_host_corp = world
        .corps
        .get(&world.player_corp_id)
        .is_some_and(|c| c.host_polity_id == polity_id);

    if has_host_corp {
        let reward_trade = bal.min(Milli::from_int(480)).max(min_price);
        let offer_id = world.ids.alloc("svord");
        let expires_day = world.clock.day + 90;
        let offer = SurveyShipOrderOffer {
            id: offer_id,
            polity_id: polity_id.to_string(),
            agency_name: agency_name.clone(),
            hull_class: HullClass::Survey,
            min_capability_bp: 11_000,
            reward_trade,
            expires_day,
        };
        if let Some(agency) = world.survey_agencies.get_mut(polity_id) {
            agency.active_ship_offer = Some(offer);
        }
        return Ok(Some(format!(
            "🛸 「{agency_name}」资金充裕，向星港特许公司发出新探测船采购意向（预算 {} 信用币，90 日内有效）",
            fmt_milli(reward_trade)
        )));
    } else if ships_len < 3 {
        world.ledger.transfer(
            AccountId::SurveyAgency(polity_id.to_string()),
            AccountId::DomesticCorpPool(polity_id.to_string()),
            min_price,
            format!("{agency_name} 商业购置新型深空测绘艇"),
            None,
        )?;
        let sv_id = world.ids.alloc("svship");
        let num = ships_len + 1;
        if let Some(agency) = world.survey_agencies.get_mut(polity_id) {
            agency.ships.push(SurveyShip {
                id: sv_id,
                name: format!("远望-{num}号商用测绘艇"),
                capability_bp: 11_500,
                origin: "commercial".into(),
                assigned_system_id: None,
            });
        }
    }

    Ok(None)
}

/// Commission the polity's Survey Agency to chart an adjacent (or fleet-occupied) unsurveyed system.
///
/// Strictly transfers fees `Polity -> SurveyAgency` via `world.ledger.transfer`, schedules the
/// expedition order, dispatches an idle survey vessel immediately if available, and checks whether
/// the agency now qualifies to place a ship procurement order.
pub fn order_survey_expedition(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
    budget_tier: Option<&str>,
    extra_funding: Option<Milli>,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }

    let (sys_name, already_surveyed, neighbors) = {
        let sys = world
            .galaxy
            .systems
            .get(system_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系: {system_id}")))?;
        (
            sys.name.clone(),
            sys.surveyed_by.contains(polity_id) || sys.owner_polity.as_deref() == Some(polity_id),
            sys.neighbors.clone(),
        )
    };
    if already_surveyed {
        return Err(CoreError::InvalidAction(format!(
            "{sys_name} 已完成深空勘探，无需重复测绘"
        )));
    }

    if world
        .survey_agencies
        .get(polity_id)
        .is_some_and(|a| a.orders.iter().any(|o| o.system_id == system_id))
    {
        return Err(CoreError::InvalidAction(
            "该星系已列入勘探排程，探测船正在赶赴测绘中".into(),
        ));
    }

    let adjacent_known = neighbors.iter().any(|nbr| {
        world.galaxy.systems.get(nbr).is_some_and(|ns| {
            ns.owner_polity.as_deref() == Some(polity_id) || ns.surveyed_by.contains(polity_id)
        })
    });
    let fleet_present = world.polities[polity_id]
        .fleets
        .values()
        .any(|f| f.system_id == system_id && !f.ship_ids.is_empty());
    if !adjacent_known && !fleet_present {
        return Err(CoreError::InvalidAction(
            "深空勘探失败：目标星系超出探测航道范围，请先勘探相邻星系或派遣舰队前进".into(),
        ));
    }

    let (tier_key, tier_label, base_cr, base_mult_bp) = match budget_tier.unwrap_or("standard") {
        "standard" | "" => ("standard", "标准测绘", SURVEY_STANDARD_FEE, 10_000u32),
        "expedited" => ("expedited", "加急勘探", SURVEY_EXPEDITED_FEE, 16_000u32),
        "royal_rush" => ("royal_rush", "皇家特快", SURVEY_ROYAL_RUSH_FEE, 24_000u32),
        other => {
            return Err(CoreError::InvalidAction(format!(
                "未知勘探档位 `{other}`（可选：standard / expedited / royal_rush）"
            )));
        }
    };

    let extra_milli = match extra_funding {
        Some(m) if m.raw() < 0 => {
            return Err(CoreError::InvalidAction("额外追加勘探经费不能为负".into()));
        }
        Some(m) => m.min(Milli::from_int(500)),
        None => Milli::ZERO,
    };
    let extra_boost_bp = (((extra_milli.raw() as i128) * 16) / 1_000).min(8_000) as u32;
    let funding_mult_bp = base_mult_bp.saturating_add(extra_boost_bp).min(32_000);

    let base_fee = apply_astral_beacon_discount(world, polity_id, Milli::from_int(base_cr));
    let total_fee = base_fee + extra_milli;

    // Validate & settle fee atomically BEFORE mutating agency orders.
    world.ledger.transfer(
        AccountId::Polity(polity_id.to_string()),
        AccountId::SurveyAgency(polity_id.to_string()),
        total_fee,
        format!("深空勘探委托 ({sys_name} · {tier_label})"),
        None,
    )?;

    ensure_survey_agency(world, polity_id);
    let order_id = world.ids.alloc("svexp");
    let now_day = world.clock.day;

    let (agency_name, assigned_ship_name, est_days) = {
        let agency = world.survey_agencies.get_mut(polity_id).unwrap();
        let free_idx = agency
            .ships
            .iter()
            .enumerate()
            .filter(|(_, s)| s.assigned_system_id.is_none())
            .max_by(|(_, a), (_, b)| {
                a.capability_bp
                    .cmp(&b.capability_bp)
                    .then_with(|| b.id.cmp(&a.id))
            })
            .map(|(i, _)| i);

        let (assigned_ship_id, ship_name_opt) = if let Some(idx) = free_idx {
            agency.ships[idx].assigned_system_id = Some(system_id.to_string());
            (
                Some(agency.ships[idx].id.clone()),
                Some(agency.ships[idx].name.clone()),
            )
        } else {
            (None, None)
        };

        let order = SurveyOrder {
            id: order_id,
            system_id: system_id.to_string(),
            tier: tier_key.to_string(),
            fee_paid: total_fee,
            funding_mult_bp,
            progress_bp: 0,
            assigned_ship_id,
            ordered_day: now_day,
        };
        let daily_rate = compute_order_daily_rate_bp(agency, &order);
        let est_days = 10_000u32.div_ceil(daily_rate.max(1));
        agency.orders.push(order);
        (agency.name.clone(), ship_name_opt, est_days)
    };

    let offer_suffix = match maybe_emit_survey_ship_offer(world, polity_id)? {
        Some(_) => "；勘探公司已积蓄充足经费，向星港特许公司发出新探测船采购意向",
        None => "",
    };

    match assigned_ship_name {
        Some(ship_name) => Ok(format!(
            "🔭 已委托「{agency_name}」对「{sys_name}」执行{tier_label}（经费 {} 信用币，派遣「{ship_name}」启程，预计约 {est_days} 天探明）{offer_suffix}",
            fmt_milli(total_fee)
        )),
        None => Ok(format!(
            "🔭 已委托「{agency_name}」对「{sys_name}」执行{tier_label}（经费 {} 信用币，探测船均已派出，已列入待命队列，出勤后预计约 {est_days} 天探明）{offer_suffix}",
            fmt_milli(total_fee)
        )),
    }
}

/// Deterministic daily tick across all polities' Survey Agencies (sorted `BTreeMap` order).
pub fn tick_survey_agencies_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let player_pid = world.player_polity_id.clone();
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();

    for pid in polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(&pid)
            || world.polities.get(&pid).is_none_or(|p| p.defeated)
        {
            continue;
        }
        let is_player = pid == player_pid;
        if is_player {
            ensure_survey_agency(world, &pid);
        }
        if !world.survey_agencies.contains_key(&pid) {
            continue;
        }
        ensure_survey_agency(world, &pid);

        // 1. Prune orders whose target system became surveyed/owned externally (e.g., fleet/claim).
        let already_known: BTreeSet<String> = world
            .survey_agencies
            .get(&pid)
            .map(|ag| {
                ag.orders
                    .iter()
                    .filter(|o| {
                        world.galaxy.systems.get(&o.system_id).is_none_or(|s| {
                            s.surveyed_by.contains(&pid)
                                || s.owner_polity.as_deref() == Some(pid.as_str())
                        })
                    })
                    .map(|o| o.system_id.clone())
                    .collect()
            })
            .unwrap_or_default();

        // 2. Assign idle vessels, advance active orders, finalize completions, expire stale offers.
        let completed_systems: Vec<(String, u32)> = {
            let agency = world.survey_agencies.get_mut(&pid).unwrap();

            if !already_known.is_empty() {
                agency
                    .orders
                    .retain(|o| !already_known.contains(&o.system_id));
                for ship in &mut agency.ships {
                    if ship
                        .assigned_system_id
                        .as_ref()
                        .is_some_and(|sid| already_known.contains(sid))
                    {
                        ship.assigned_system_id = None;
                    }
                }
            }

            let active_ship_ids: BTreeSet<String> = agency
                .orders
                .iter()
                .filter_map(|o| o.assigned_ship_id.clone())
                .collect();
            for ship in &mut agency.ships {
                if ship.assigned_system_id.is_some() && !active_ship_ids.contains(&ship.id) {
                    ship.assigned_system_id = None;
                }
            }

            assign_idle_ships_to_orders(agency);

            let rates: Vec<u32> = agency
                .orders
                .iter()
                .map(|o| {
                    if o.assigned_ship_id.is_some() {
                        compute_order_daily_rate_bp(agency, o)
                    } else {
                        0
                    }
                })
                .collect();

            let mut done_sys: Vec<(String, u32)> = Vec::new();
            let mut freed_ships: BTreeSet<String> = BTreeSet::new();
            let mut remaining_orders = Vec::with_capacity(agency.orders.len());

            for (mut order, rate) in agency.orders.drain(..).zip(rates.into_iter()) {
                if rate > 0 {
                    order.progress_bp = order.progress_bp.saturating_add(rate).min(10_000);
                }
                if order.progress_bp >= 10_000 {
                    if let Some(sid) = order.assigned_ship_id.take() {
                        freed_ships.insert(sid);
                    }
                    agency.completed_surveys = agency.completed_surveys.saturating_add(1);
                    agency.crew_skill_bp = (agency.crew_skill_bp + 250).min(22_000);
                    done_sys.push((order.system_id, agency.crew_skill_bp));
                } else {
                    remaining_orders.push(order);
                }
            }
            agency.orders = remaining_orders;

            for ship in &mut agency.ships {
                if freed_ships.contains(&ship.id) {
                    ship.assigned_system_id = None;
                }
            }

            // Dispatch newly freed vessels to waiting orders (starts progressing tomorrow).
            if !freed_ships.is_empty() && !agency.orders.is_empty() {
                assign_idle_ships_to_orders(agency);
            }

            if let Some(ref offer) = agency.active_ship_offer {
                if now_day > offer.expires_day {
                    agency.active_ship_offer = None;
                }
            }

            done_sys
        };

        // 3. Lift Fog of War and record discovery notices.
        for (sys_id, new_skill_bp) in completed_systems {
            if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
                sys.surveyed_by.insert(pid.clone());
            }
            if is_player {
                let summary = build_discovery_summary(world, &pid, &sys_id);
                let skill_whole = new_skill_bp / 100;
                let skill_tenth = (new_skill_bp % 100) / 10;
                notes.push(format!(
                    "{summary}（勘探队熟练度升至 {skill_whole}.{skill_tenth}%）"
                ));
            }
        }

        // 4. Trigger new survey ship offer / commercial purchase if agency has cash & workload.
        if let Some(offer_note) = maybe_emit_survey_ship_offer(world, &pid)? {
            if is_player {
                notes.push(offer_note);
            }
        }
    }

    Ok(notes)
}

/// Accept or decline a Survey Agency's new survey ship order offer.
///
/// Commit payment and the immediate shipyard build as a single transaction.
pub fn respond_survey_ship_order(
    world: &mut WorldV2,
    corp_id: &str,
    offer_id: &str,
    accept: bool,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    let host_polity_id = if let Some(c) = world.corps.get(corp_id) {
        c.host_polity_id.clone()
    } else {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    };

    let found = world.survey_agencies.iter().find_map(|(pid, ag)| {
        ag.active_ship_offer
            .as_ref()
            .filter(|o| o.id == offer_id)
            .map(|o| (pid.clone(), o.clone()))
    });
    let Some((polity_id, offer)) = found else {
        return Err(CoreError::InvalidAction(format!(
            "找不到勘探船采购单: {offer_id}"
        )));
    };
    if polity_id != host_polity_id {
        return Err(CoreError::InvalidAction(
            "只能承接本国星海勘探公司的探测船采购单".into(),
        ));
    }

    if world.clock.day > offer.expires_day {
        if let Some(ag) = world.survey_agencies.get_mut(&polity_id) {
            ag.active_ship_offer = None;
        }
        return Err(CoreError::InvalidAction("该勘探船采购单已过有效期".into()));
    }
    if !accept {
        if let Some(ag) = world.survey_agencies.get_mut(&polity_id) {
            ag.active_ship_offer = None;
        }
        return Ok(format!("已婉拒「{}」的探测船采购单", offer.agency_name));
    }

    let agency_acc = AccountId::SurveyAgency(polity_id.clone());
    if offer.reward_trade <= Milli::ZERO || world.ledger.balance(&agency_acc) < offer.reward_trade {
        return Err(CoreError::InvalidAction(
            "勘探公司余额不足以全额支付探测船订单".into(),
        ));
    }
    // JIT startup can touch suppliers, inventories, employees, IDs and the
    // shipyard. A failed build must roll all of them back, including the offer.
    let mut staged = world.clone();
    let result = start_survey_build(&mut staged, corp_id, polity_id, offer, blueprint_id)?;
    *world = staged;
    Ok(result)
}

fn start_survey_build(
    world: &mut WorldV2,
    corp_id: &str,
    polity_id: String,
    offer: SurveyShipOrderOffer,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    let rng_secret = world.rng_secret.clone();
    corp_industry::migrate_corp_v23(world.corps.get_mut(corp_id).unwrap(), &rng_secret);

    // Select a valid blueprint matching `offer.hull_class` (or Corvette/Freighter/Mining), or synthesize one.
    let clean_bp_req = blueprint_id.map(str::trim).filter(|s| !s.is_empty());
    let (chosen_bp_id, chosen_hull) = if let Some(req_bid) = clean_bp_req {
        let bp = world
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.get(req_bid))
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {req_bid}")))?;
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」物理校验未通过，不可用于承造探测船",
                bp.name
            )));
        }
        if bp.hull_class != offer.hull_class
            && !crate::v2::ship_blocks::blueprint_capabilities(bp).can_survey
            && !matches!(
                bp.hull_class,
                HullClass::Survey | HullClass::Corvette | HullClass::Freighter | HullClass::Mining
            )
        {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」缺少深空勘探模块或高 Δv 机动能力，不适用于探测船采购单",
                bp.name
            )));
        }
        (bp.id.clone(), bp.hull_class)
    } else {
        let existing = world.corps.get(corp_id).and_then(|c| {
            c.blueprints
                .values()
                .filter(|b| {
                    b.specs.valid
                        && (b.hull_class == offer.hull_class
                            || crate::v2::ship_blocks::blueprint_capabilities(b).can_survey)
                })
                .min_by(|a, b| {
                    a.specs
                        .estimated_cost
                        .cmp(&b.specs.estimated_cost)
                        .then_with(|| a.id.cmp(&b.id))
                })
                .or_else(|| {
                    c.blueprints
                        .values()
                        .filter(|b| {
                            matches!(
                                b.hull_class,
                                HullClass::Survey
                                    | HullClass::Corvette
                                    | HullClass::Freighter
                                    | HullClass::Mining
                            ) && b.specs.valid
                        })
                        .min_by(|a, b| {
                            a.specs
                                .estimated_cost
                                .cmp(&b.specs.estimated_cost)
                                .then_with(|| a.id.cmp(&b.id))
                        })
                })
                .map(|b| (b.id.clone(), b.hull_class))
        });

        if let Some(found_bp) = existing {
            found_bp
        } else {
            let slots = corp_industry::synthesize_slots_for_role(
                world.corps.get(corp_id),
                HullClass::Survey,
                "survey_scout",
            );
            let specs = corp_industry::evaluate_modular_blueprint_specs(
                world.corps.get(corp_id),
                HullClass::Survey,
                &slots,
                "proc_budget_cast",
            );
            let bid = world.ids.alloc("bp");
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.blueprints.insert(
                    bid.clone(),
                    BlueprintV2 {
                        id: bid.clone(),
                        owner_corp: corp_id.to_string(),
                        name: "微光级深空探测艇".to_string(),
                        hull_class: HullClass::Survey,
                        thruster_tier: 1,
                        armor_tier: 1,
                        weapon_tier: 0,
                        automation_tier: 0,
                        process_id: "proc_budget_cast".to_string(),
                        slots,
                        parent_blueprint_id: None,
                        block_number: 1,
                        prototype_tested: true,
                        maturity_bp: 1_000,
                        patent_id: None,
                        specs,
                        built_count: 0,
                        created_day: world.clock.day,
                        // --- [lego-ship-architect] ---
                        block_layout: None,
                        block_eval: None,
                    },
                );
            }
            (bid, HullClass::Survey)
        }
    };

    // An accepted order must have a berth available immediately.
    let scale = chosen_hull.yard_scale();
    let (berths, busy) = world
        .corps
        .get(corp_id)
        .map(|c| {
            let b = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
            let u = c
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                .count() as u32;
            (b, u)
        })
        .unwrap_or((0, 0));
    if busy >= berths {
        return Err(CoreError::InvalidAction(format!(
            "承接探测船采购单需占用「{}」泊位，当前已满 ({busy}/{berths})",
            scale.label_zh()
        )));
    }

    let key = format!("sdeal|{}|{}", offer.id, polity_id);
    world.ledger.transfer(
        AccountId::SurveyAgency(polity_id.clone()),
        AccountId::Corp(corp_id.into()),
        offer.reward_trade,
        format!("{} 探测船成交全款", offer.agency_name),
        None,
    )?;
    corp_industry::start_ship_build_v2(
        world,
        corp_id,
        &chosen_bp_id,
        None,
        None,
        Some(&key),
        Some("survey_ship"),
        None,
        Some(JitProcurementChannel::AutoCheapest),
        None,
        None,
    )?;
    world.corps.get_mut(corp_id).unwrap().monthly_revenue_acc += offer.reward_trade;
    let agency = world.survey_agencies.get_mut(&polity_id).unwrap();
    agency.active_ship_offer = None;
    agency.pending_shipyard_orders = agency.pending_shipyard_orders.saturating_add(1);
    Ok(format!(
        "已签约「{}」探测船采购单并入坞排产，全款 {} 已到账",
        offer.agency_name,
        fmt_milli(offer.reward_trade)
    ))
}

fn settle_legacy_order(world: &mut WorldV2, corp_id: &str, key: &str) -> Result<(), CoreError> {
    let escrow = AccountId::Escrow {
        contract_id: key.into(),
        sub: EscrowSubAccount::Retention,
    };
    let balance = world.ledger.balance(&escrow);
    if balance > Milli::ZERO {
        world.ledger.transfer(
            escrow.clone(),
            AccountId::Corp(corp_id.into()),
            balance,
            format!("旧探测船订单 {key} 补付剩余托管款"),
            None,
        )?;
        world.corps.get_mut(corp_id).unwrap().monthly_revenue_acc += balance;
    }
    world.ledger.close_account(&escrow)
}

/// Match legacy escrow to its actual builder by the persisted order key.
/// A completed migration leaves no balance to pay on reload or delivery.
pub fn settle_legacy_survey_orders(world: &mut WorldV2) -> Result<(), CoreError> {
    let orders = world
        .corps
        .iter()
        .flat_map(|(cid, c)| {
            c.shipyard_jobs.iter().filter_map(move |job| {
                job.house_deal_id
                    .as_ref()
                    .filter(|key| key.starts_with("sdeal|"))
                    .map(|key| (cid.clone(), key.clone()))
            })
        })
        .collect::<Vec<_>>();
    for (cid, key) in orders {
        settle_legacy_order(world, &cid, &key)?;
    }
    Ok(())
}

/// Convert the finished hull to an agency ship without charging the buyer again.
pub fn complete_survey_ship_delivery(
    world: &mut WorldV2,
    corp_id: &str,
    escrow_key: &str,
    ship_name: &str,
    bp: &BlueprintV2,
    ship_id: &str,
) -> Result<String, CoreError> {
    let parts: Vec<&str> = escrow_key.split('|').collect();
    let polity_id = parts
        .get(2)
        .copied()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| world.corps.get(corp_id).map(|c| c.host_polity_id.clone()))
        .unwrap_or_else(|| world.player_polity_id.clone());

    if !escrow_key.starts_with("sdeal|")
        || !world.corps.contains_key(corp_id)
        || !world
            .assets
            .ships
            .get(ship_id)
            .is_some_and(|s| s.owner == crate::v2::types::OwnerId::Corp(corp_id.into()))
    {
        return Err(CoreError::InvalidAction(
            "探测船不存在、已交付或不属于该船厂".into(),
        ));
    }
    settle_legacy_order(world, corp_id, escrow_key)?;
    world.corps.get_mut(corp_id).unwrap().total_deliveries += 1;

    let capability_bp = compute_blueprint_survey_capability_bp(&bp.specs);
    world.assets.ships.remove(ship_id);
    world.assets.ship_cohorts.remove(ship_id);

    ensure_survey_agency(world, &polity_id);
    let sv_id = world.ids.alloc("svship");
    let agency_name = {
        let agency = world.survey_agencies.get_mut(&polity_id).unwrap();
        agency.ships.push(SurveyShip {
            id: sv_id,
            name: format!("{ship_name} (测绘型)"),
            capability_bp,
            origin: "shipyard_built".into(),
            assigned_system_id: None,
        });
        agency.pending_shipyard_orders = agency.pending_shipyard_orders.saturating_sub(1);
        agency.name.clone()
    };

    Ok(format!(
        "总装厂完工交付新型深空测绘艇「{ship_name} (测绘型)」予「{agency_name}」（测绘性能 {}%）",
        capability_bp / 100
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, Seat, SeatCommand, V2RulesConfig};

    fn make_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "survey_loop_seed".into(),
            system_count: 32,
            empire_count: 3,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_survey".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn exec(world: &mut WorldV2, seat: Seat, cmd: SeatCommand) -> crate::v2::types::CommandReceipt {
        let seq = world.last_applied_seq + 1;
        apply_command(
            world,
            &CommandEnvelope {
                room_id: world.room_id.clone(),
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: Some(world.clock.day),
                cmd,
            },
        )
    }

    #[test]
    fn survey_offer_requires_full_funds_and_reverts_failed_jit() {
        let mut w = make_world();
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let buyer = AccountId::SurveyAgency(pid.clone());
        let seller = AccountId::Corp(cid.clone());
        let starting = w.ledger.balance(&buyer);
        let price = starting + Milli::from_int(320);
        w.survey_agencies.get_mut(&pid).unwrap().active_ship_offer = Some(SurveyShipOrderOffer {
            id: "survey-test".into(),
            polity_id: pid.clone(),
            agency_name: "勘探公司".into(),
            hull_class: HullClass::Survey,
            min_capability_bp: 11000,
            reward_trade: price,
            expires_day: w.clock.day + 90,
        });
        let attempt = |w: &mut WorldV2| {
            respond_survey_ship_order(w, &cid, "survey-test", true, Some("bp_survey_mk1"))
        };
        let cash = w.ledger.balance(&seller);
        let revenue = w.corps[&cid].monthly_revenue_acc;
        assert!(attempt(&mut w).is_err());
        assert_eq!(w.ledger.balance(&buyer), starting);
        assert_eq!(w.ledger.balance(&seller), cash);
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                buyer.clone(),
                price - starting,
                "勘探经费",
                None,
            )
            .unwrap();
        // Force a JIT failure after the agency has offered and funded the full price.
        w.corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .get_mut("bp_survey_mk1")
            .unwrap()
            .specs
            .material_bom
            .insert("alloys".into(), Milli::from_int(1_000_000));
        let tx = w.ledger.tx_count;
        assert!(attempt(&mut w).is_err());
        assert_eq!(w.ledger.tx_count, tx);
        assert_eq!(w.ledger.balance(&buyer), price);
        assert_eq!(w.ledger.balance(&seller), cash);
        assert_eq!(w.corps[&cid].monthly_revenue_acc, revenue);
        assert!(w.survey_agencies[&pid].active_ship_offer.is_some());
        assert_eq!(w.survey_agencies[&pid].pending_shipyard_orders, 0);
        assert!(w.corps[&cid].shipyard_jobs.is_empty());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn survey_speed_scales_with_funding_and_skill_and_orders_shipyard_expansion() {
        let mut world = make_world();
        let pid = world.player_polity_id.clone();
        let cid = world.player_corp_id.clone();
        let lord = Seat::Lord {
            polity_id: pid.clone(),
        };
        let corp = Seat::Corp {
            corp_id: cid.clone(),
        };
        let weights = V2AiWeights::default();

        // Agency boots with 1 initial ship and 10_000 bp initial crew skill
        let init_agency = &world.survey_agencies[&pid];
        assert_eq!(init_agency.ships.len(), 1);
        assert_eq!(init_agency.crew_skill_bp, 10_000);

        // Corp boots with a low-cost starter Survey Scout blueprint (`bp_survey_mk1`)
        // that is physics-valid, strictly cheaper than min Survey Agency offer (320 Cr), and >= 110% capability!
        let starter_survey_bp = world.corps[&cid]
            .blueprints
            .get("bp_survey_mk1")
            .expect("starter corp must have bp_survey_mk1 cheap survey boat blueprint");
        assert_eq!(starter_survey_bp.hull_class, HullClass::Survey);
        assert!(
            starter_survey_bp.specs.valid,
            "bp_survey_mk1 must pass all physics checks: {:?}",
            starter_survey_bp.specs.validation_errors
        );
        assert!(
            starter_survey_bp.specs.estimated_cost < Milli::from_int(SURVEY_SHIP_MIN_PRICE_TRADE),
            "bp_survey_mk1 estimated_cost ({:?}) must be below min offer ({SURVEY_SHIP_MIN_PRICE_TRADE} Cr) so Corp turns a profit!",
            starter_survey_bp.specs.estimated_cost
        );
        let starter_cap = compute_blueprint_survey_capability_bp(&starter_survey_bp.specs);
        assert!(
            starter_cap >= 11_000,
            "bp_survey_mk1 capability ({starter_cap} bp) must meet min_capability_bp (11000)"
        );

        let cap_sys = world.polities[&pid].capital_system_id.clone();
        let frontier_neighbors: Vec<String> = world.galaxy.systems[&cap_sys]
            .neighbors
            .iter()
            .filter(|nid| !world.galaxy.systems[*nid].surveyed_by.contains(&pid))
            .cloned()
            .collect();
        assert!(
            frontier_neighbors.len() >= 2,
            "capital should have at least 2 unsurveyed frontier neighbors"
        );
        let sys_a = frontier_neighbors[0].clone();
        let sys_b = frontier_neighbors[1].clone();

        // Compare daily rates: royal_rush + extra_funding MUST be strictly faster than standard!
        let mut standard_world = world.clone();
        let r_std = exec(
            &mut standard_world,
            lord.clone(),
            SeatCommand::SurveySystem {
                system_id: sys_a.clone(),
                budget_tier: Some("standard".into()),
                extra_funding: None,
            },
        );
        assert!(r_std.ok, "{}", r_std.message);
        let std_rate = compute_order_daily_rate_bp(
            &standard_world.survey_agencies[&pid],
            &standard_world.survey_agencies[&pid].orders[0],
        );

        let r_rush = exec(
            &mut world,
            lord.clone(),
            SeatCommand::SurveySystem {
                system_id: sys_a.clone(),
                budget_tier: Some("royal_rush".into()),
                extra_funding: Some(Milli::from_int(140)),
            },
        );
        assert!(r_rush.ok, "{}", r_rush.message);
        let rush_rate = compute_order_daily_rate_bp(
            &world.survey_agencies[&pid],
            &world.survey_agencies[&pid].orders[0],
        );
        assert!(
            rush_rate > std_rate * 2,
            "royal_rush + extra_funding ({rush_rate} bp/d) must strongly outpace standard ({std_rate} bp/d)"
        );

        // Also queue sys_b with expedited budget (100 Cr): total SurveyAgency cash >= 320 Cr -> emits ship order!
        let r_b = exec(
            &mut world,
            lord.clone(),
            SeatCommand::SurveySystem {
                system_id: sys_b.clone(),
                budget_tier: Some("expedited".into()),
                extra_funding: None,
            },
        );
        assert!(r_b.ok, "{}", r_b.message);

        let agency_cash = world.ledger.balance(&AccountId::SurveyAgency(pid.clone()));
        assert!(
            agency_cash >= Milli::from_int(SURVEY_SHIP_MIN_PRICE_TRADE),
            "agency should hold >= {SURVEY_SHIP_MIN_PRICE_TRADE} Cr, got {agency_cash:?}"
        );
        let offer_id = world.survey_agencies[&pid]
            .active_ship_offer
            .as_ref()
            .expect("Survey Agency must emit a SurveyShipOrderOffer to MegaCorp once funded & busy")
            .id
            .clone();

        let price = world.survey_agencies[&pid]
            .active_ship_offer
            .as_ref()
            .unwrap()
            .reward_trade;
        let revenue = world.corps[&cid].monthly_revenue_acc;
        let key = format!("sdeal|{offer_id}|{pid}");
        let escrow = AccountId::Escrow {
            contract_id: key,
            sub: EscrowSubAccount::Retention,
        };
        // MegaCorp accepts the Survey Company's ship order!
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let r_accept = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RespondSurveyShipOrder {
                offer_id: offer_id.clone(),
                accept: true,
                blueprint_id: None,
            },
        );
        assert!(r_accept.ok, "{}", r_accept.message);
        assert_eq!(world.survey_agencies[&pid].pending_shipyard_orders, 1);
        assert_eq!(
            world.ledger.balance(&AccountId::SurveyAgency(pid.clone())),
            agency_cash - price
        );
        assert_eq!(world.corps[&cid].monthly_revenue_acc, revenue + price);
        assert!(!world.ledger.balances.contains_key(&escrow));
        world.ledger.verify_invariants().unwrap();

        // Reconstruct an old pending order and verify the exact outstanding
        // balance is booked once, without touching the buyer or the build.
        let mut legacy = world.clone();
        let seller = AccountId::Corp(cid.clone());
        let paid = legacy.ledger.balance(&seller);
        let retained = price.mul_bp_floor(7500);
        legacy
            .ledger
            .transfer(seller.clone(), escrow.clone(), retained, "旧存档托管", None)
            .unwrap();
        legacy.corps.get_mut(&cid).unwrap().monthly_revenue_acc -= retained;
        settle_legacy_survey_orders(&mut legacy).unwrap();
        let tx = legacy.ledger.tx_count;
        settle_legacy_survey_orders(&mut legacy).unwrap();
        assert_eq!(legacy.ledger.tx_count, tx);
        assert_eq!(legacy.ledger.balance(&seller), paid);
        assert_eq!(legacy.corps[&cid].monthly_revenue_acc, revenue + price);
        assert!(!legacy.ledger.balances.contains_key(&escrow));
        assert_eq!(legacy.survey_agencies[&pid].pending_shipyard_orders, 1);
        legacy.ledger.verify_invariants().unwrap();

        // Step days until both surveys finish and the shipyard delivers the 2nd survey ship!
        for _ in 0..40 {
            step_day_v2(&mut world, &weights).unwrap();
        }

        assert!(
            world.galaxy.systems[&sys_a].surveyed_by.contains(&pid),
            "sys_a must be surveyed after stepping days"
        );
        assert!(
            world.galaxy.systems[&sys_b].surveyed_by.contains(&pid),
            "sys_b must be surveyed after stepping days"
        );
        let final_agency = &world.survey_agencies[&pid];
        assert!(
            final_agency.completed_surveys >= 2,
            "completed_surveys should increment (got {})",
            final_agency.completed_surveys
        );
        assert!(
            final_agency.crew_skill_bp > 10_000,
            "crew_skill_bp must grow with field experience (got {})",
            final_agency.crew_skill_bp
        );
        assert!(
            final_agency.ships.len() >= 2,
            "MegaCorp shipyard must deliver 2nd SurveyShip (got {})",
            final_agency.ships.len()
        );
        assert_eq!(final_agency.pending_shipyard_orders, 0);
        let built_ship = final_agency
            .ships
            .iter()
            .find(|s| s.origin == "shipyard_built")
            .expect("delivered vessel must be tagged origin='shipyard_built'");
        assert!(
            built_ship.capability_bp >= 10_500,
            "shipyard-built survey ship capability should be >= 105% (got {})",
            built_ship.capability_bp
        );
        world.ledger.verify_invariants().unwrap();
    }
}
