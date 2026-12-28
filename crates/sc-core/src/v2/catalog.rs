//! Voluntary disclosure only. No process, parts list, costs or unpublished designs.
use super::{
    types::*,
    vic3_economy::open_market_partners,
};
use crate::{hooks::CoreError, milli::Milli};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Demo {
    pub blueprint_id: String,
    pub name: String,
    pub company: String,
    pub home: String,
    pub audience: String,
    pub price: Milli,
    pub lead_days: u32,
    #[serde(default)]
    pub house_recipients: Vec<String>,
    pub tested: bool,
    pub demonstrated: bool,
    pub maturity_bp: u32,
    pub hull: HullClass,
    pub round_trip_hops: i64,
    pub days_per_hop: u32,
    pub firepower_milli: i64,
    pub armor_milli: i64,
    pub crew: u32,
    pub hp_milli: i64,
    pub reliability_bp: u32,
    pub supply_milli: i64,
    pub delta_v_milli: i64,
    pub accel_milli: i64,
}

impl Demo {
    pub fn visible(&self, w: &WorldV2, buyer: &str) -> bool {
        if buyer == self.home {
            return matches!(self.audience.as_str(), "lord" | "all");
        }
        matches!(self.audience.as_str(), "foreign" | "all")
            && open_market_partners(w, &self.home)
                .iter()
                .any(|p| p == buyer)
    }
}

pub fn publish(
    w: &mut WorldV2,
    cid: &str,
    bid: &str,
    audience: &str,
    price: Milli,
    lead_days: u32,
) -> Result<String, CoreError> {
    let rules_data = w.data_arc();
    let max_lead_days = w
        .data()
        .u32_at("/rules/genesis_and_engine/demonstrator/max_lead_days", 3600);
    let c = w
        .corps
        .get(cid)
        .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
    let bp = c
        .blueprints
        .get(bid)
        .ok_or_else(|| CoreError::InvalidAction("请使用本公司的蓝图".into()))?;
    if audience == "withdraw" {
        w.ledger.demos.remove(bid);
        return Ok("已撤回展示".into());
    }
    if !bp.specs.valid
        || price.raw() <= 0
        || !(1..=max_lead_days).contains(&lead_days)
        || !matches!(audience, "lord" | "houses" | "foreign" | "all")
    {
        return Err(CoreError::InvalidAction(
            "蓝图、受众、参考价或交期无效".into(),
        ));
    }
    if audience == "foreign" && open_market_partners(w, &c.host_polity_id).is_empty() {
        return Err(CoreError::InvalidAction("尚无通航的贸易伙伴".into()));
    }
    let mut house_recipients = Vec::new();
    if matches!(audience, "houses" | "all") {
        house_recipients = w
            .governance
            .houses
            .values()
            .filter(|h| h.polity_id == c.host_polity_id)
            .map(|h| h.id.clone())
            .collect();
        if audience == "houses" && house_recipients.is_empty() {
            return Err(CoreError::InvalidAction("暂无可接收展示的贵族家族".into()));
        }
    }
    let s = &bp.specs;
    let hop_dv_cost = rules_data
        .i64_at(
            "/combat/naval_and_regional/movement_and_logistics/hop_delta_v_cost_milli",
            550,
        )
        .max(1);
    let card = Demo {
        house_recipients,
        blueprint_id: bid.into(),
        name: bp.name.clone(),
        company: c.name.clone(),
        home: c.host_polity_id.clone(),
        audience: audience.into(),
        price,
        lead_days,
        tested: bp.prototype_tested,
        demonstrated: w
            .ledger
            .demo_trials
            .get(bid)
            .is_some_and(|day| *day <= w.clock.day),
        maturity_bp: bp.maturity_bp,
        hull: s.hull_class,
        round_trip_hops: s.delta_v_milli / (2 * hop_dv_cost),
        days_per_hop: crate::v2::military::hop_travel_days_for_data(&rules_data, s.accel_milli),
        firepower_milli: s.firepower_milli,
        armor_milli: s.armor_milli,
        crew: s.crew_nominal,
        hp_milli: s.max_hp_milli,
        reliability_bp: s.reliability_bp,
        supply_milli: s.supply_per_day_milli,
        delta_v_milli: s.delta_v_milli,
        accel_milli: s.accel_milli,
    };
    w.ledger.demos.insert(bid.into(), card);
    Ok("已发布型号与参考报价，正式采购仍需投标".into())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoQuote {
    pub days: u64,
    pub cost: Milli,
    pub blocked: Option<String>,
}

fn trial_plan(
    w: &WorldV2,
    cid: &str,
    bid: &str,
) -> Result<(std::collections::BTreeMap<String, Milli>, u64), CoreError> {
    let bp = w
        .corps
        .get(cid)
        .and_then(|c| c.blueprints.get(bid))
        .ok_or_else(|| CoreError::InvalidAction("找不到本公司型号".into()))?;
    if !bp.specs.valid || bp.prototype_tested || w.ledger.demo_trials.contains_key(bid) {
        return Err(CoreError::InvalidAction("设计无效或已有验证记录".into()));
    }
    let bom_json: std::collections::BTreeMap<String, i64> = bp
        .specs
        .material_bom
        .iter()
        .filter(|(_, q)| q.raw() > 0)
        .map(|(k, q)| (k.clone(), q.raw()))
        .collect();
    if bom_json.is_empty() {
        return Err(CoreError::InvalidAction("缺少试制物料".into()));
    }
    let lua_res = super::policy_host::eval_world_lua_policy(
        w,
        "narrative/engine_rules.lua",
        "compute_demonstrator_plan",
        &json!({
            "material_bom_milli": bom_json,
            "labor_hours": bp.specs.labor_hours,
        }),
    )?;
    let mut parts = std::collections::BTreeMap::new();
    if let Some(obj) = lua_res.get("parts_milli").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            if let Some(q) = v.as_i64() {
                if q > 0 {
                    parts.insert(k.clone(), Milli(q));
                }
            }
        }
    }
    if parts.is_empty() {
        return Err(CoreError::InvalidAction("缺少试制物料".into()));
    }
    let days = lua_res
        .get("days")
        .and_then(|v| v.as_i64())
        .unwrap_or(1)
        .max(1) as u64;
    Ok((parts, days))
}

/// Read-only offer; purchasing rechecks the same plan against live cash and freight.
pub fn preview(w: &WorldV2, cid: &str, bid: &str) -> Option<DemoQuote> {
    let (parts, days) = trial_plan(w, cid, bid).ok()?;
    let (lines, cost, _) = super::vic3_economy::jit_quote_materials_batch(
        w,
        cid,
        &parts,
        JitProcurementChannel::AutoCheapest,
        None,
    )
    .ok()?;
    let blocked = lines
        .iter()
        .find(|line| line.channel == "blocked")
        .map(|line| line.note.clone())
        .or_else(|| {
            (cost > w.ledger.balance(&AccountId::Corp(cid.into()))).then(|| "试制资金不足".into())
        });
    Some(DemoQuote {
        days,
        cost,
        blocked,
    })
}

/// A reduced systems demonstrator consumes actual parts, but has no crew,
/// weapons, operational hull, patent, delivery lot, or production experience.
pub fn build(w: &mut WorldV2, cid: &str, bid: &str) -> Result<String, CoreError> {
    let (parts, days) = trial_plan(w, cid, bid)?;
    let (cost, _, _) = super::vic3_economy::jit_procure_materials(
        w,
        cid,
        &parts,
        JitProcurementChannel::AutoCheapest,
        None,
        "非服役验证舰",
    )?;
    w.corps.get_mut(cid).unwrap().monthly_rd_acc += cost;
    let ready = w.clock.day + days;
    w.ledger.demo_trials.insert(bid.into(), ready);
    Ok(format!("验证舰将在第 {ready} 日完成，仅供展示"))
}

pub fn refresh(w: &mut WorldV2) {
    for card in w.ledger.demos.values_mut() {
        card.demonstrated = w
            .ledger
            .demo_trials
            .get(&card.blueprint_id)
            .is_some_and(|d| *d <= w.clock.day);
        if let Some(b) = w
            .corps
            .values()
            .find_map(|c| c.blueprints.get(&card.blueprint_id))
        {
            card.tested = b.prototype_tested;
            card.maturity_bp = b.maturity_bp;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::{
        ai::V2AiWeights,
        buyers, contracts,
        engine::{apply_command, new_world_v2, step_day_v2},
        haulers,
    };

    use crate::v2::projection::project_seat_view;

    fn fixture() -> (WorldV2, String, String) {
        let mut w = new_world_v2(
            "catalog".into(),
            &GalaxySpec {
                map_seed: "demo-acceptance".into(),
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
        let mut design = w.corps[&cid].blueprints["bp_corvette_mk1"].clone();
        design.id = "trial_hull".into();
        design.prototype_tested = false;
        design.maturity_bp = 0;
        let bid = design.id.clone();
        w.corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .insert(bid.clone(), design);
        (w, cid, bid)
    }

    #[test]
    fn preview_is_read_only_and_matches_the_trial_charge_and_completion_day() {
        let (mut w, cid, bid) = fixture();
        let account = AccountId::Corp(cid.clone());
        let cash = w.ledger.balance(&account);
        let postings = w.ledger.tx_count;
        let quote = preview(&w, &cid, &bid).unwrap();
        assert_eq!(quote.blocked, None);
        assert_eq!(preview(&w, &cid, &bid), Some(quote.clone()));
        assert_eq!(w.ledger.tx_count, postings);
        assert_eq!(w.ledger.balance(&account), cash);
        assert!(!w.ledger.demo_trials.contains_key(&bid));
        build(&mut w, &cid, &bid).unwrap();
        assert_eq!(cash - w.ledger.balance(&account), quote.cost);
        assert_eq!(w.ledger.demo_trials[&bid], w.clock.day + quote.days);
        assert!(preview(&w, &cid, &bid).is_none());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn demonstrator_costs_real_materials_without_creating_a_ship_or_production_experience() {
        let (mut w, cid, bid) = fixture();
        let cash = AccountId::Corp(cid.clone());
        let before = w.ledger.balance(&cash);
        let ships = w.assets.ships.len();
        let jobs = w.corps[&cid].shipyard_jobs.len();
        let rd = w.corps[&cid].monthly_rd_acc;
        let lots = w.contracts.procurements.len();
        publish(&mut w, &cid, &bid, "lord", Milli::from_int(1700), 45).unwrap();
        assert!(!w.ledger.demos[&bid].demonstrated);
        build(&mut w, &cid, &bid).unwrap();
        let ready = w.ledger.demo_trials[&bid];
        assert!(ready > w.clock.day);
        let spent = before - w.ledger.balance(&cash);
        assert!(spent > Milli::ZERO);
        assert_eq!(w.corps[&cid].monthly_rd_acc - rd, spent);
        assert!(build(&mut w, &cid, &bid).is_err());
        assert_eq!(before - w.ledger.balance(&cash), spent);
        w.clock.day = ready - 1;
        refresh(&mut w);
        assert!(!w.ledger.demos[&bid].demonstrated);
        w.clock.day = ready;
        refresh(&mut w);
        let card = &w.ledger.demos[&bid];
        assert!(card.demonstrated && !card.tested);
        let bp = &w.corps[&cid].blueprints[&bid];
        assert!(!bp.prototype_tested);
        assert_eq!((bp.built_count, bp.maturity_bp), (0, 0));
        assert_eq!(w.assets.ships.len(), ships);
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), jobs);
        assert_eq!(w.contracts.procurements.len(), lots);
        publish(&mut w, &cid, &bid, "withdraw", Milli::ZERO, 0).unwrap();
        assert!(!w.ledger.demos.contains_key(&bid));
        publish(&mut w, &cid, &bid, "lord", Milli::from_int(1900), 42).unwrap();
        assert!(w.ledger.demos[&bid].demonstrated);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn showcase_limits_audience_and_keeps_private_blueprint_data_off_the_card() {
        let (mut w, cid, bid) = fixture();
        let home = w.player_polity_id.clone();
        let other = w.polities.keys().find(|id| **id != home).unwrap().clone();
        let lord = Seat::Lord {
            polity_id: home.clone(),
        };
        let price = Milli::from_int(1700);
        assert!(project_seat_view(&w, &lord).fiscal.demos.is_empty());
        publish(&mut w, &cid, &bid, "lord", price, 45).unwrap();
        let card = &w.ledger.demos[&bid];
        assert!(card.visible(&w, &home));
        let mut private = card.clone();
        private.audience = "houses".into();
        assert!(!private.visible(&w, &home));
        assert!(!card.visible(&w, &other));
        let projected = project_seat_view(&w, &lord).fiscal;
        assert_eq!(projected.demos.len(), 1);
        assert_eq!(projected.demos[0].price, price);
        let public = serde_json::to_value(&projected.demos[0]).unwrap();
        for key in [
            "specs",
            "process_id",
            "slots",
            "part_bom",
            "material_bom",
            "estimated_cost",
            "labor_hours",
        ] {
            assert!(public.get(key).is_none(), "unexpected disclosure: {key}");
        }
        publish(&mut w, &cid, &bid, "withdraw", Milli::ZERO, 0).unwrap();
        assert!(project_seat_view(&w, &lord).fiscal.demos.is_empty());
    }

    fn world() -> WorldV2 {
        let mut s = GalaxySpec::default();
        s.system_count = 30;
        s.empire_count = 2;
        s.map_seed = "catalog".into();
        let mut w = new_world_v2(
            "r".into(),
            &s,
            "A".into(),
            "C".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        for other in w.polities.keys().cloned().collect::<Vec<_>>() {
            if other != w.player_polity_id {
                let home = w.player_polity_id.clone();
                w.polities
                    .get_mut(&home)
                    .unwrap()
                    .diplomacy
                    .insert(other.clone(), DiplomaticState::TradePact);
                w.polities
                    .get_mut(&other)
                    .unwrap()
                    .diplomacy
                    .insert(home, DiplomaticState::TradePact);
            }
        }
        w
    }

    fn cmd(w: &mut WorldV2, seq: u64, seat: Seat, cmd: SeatCommand) -> CommandReceipt {
        apply_command(
            w,
            &CommandEnvelope {
                room_id: w.room_id.clone(),
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: None,
                cmd,
            },
        )
    }

    #[test]
    fn showcase_and_demonstrator_keep_processes_and_fleets_closed() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let corp = Seat::Corp {
            corp_id: cid.clone(),
        };
        let mut untried = w.corps[&cid].blueprints["bp_corvette_mk1"].clone();
        untried.id = "bp_demo".into();
        untried.prototype_tested = false;
        untried.maturity_bp = 0;
        w.corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .insert("bp_demo".into(), untried);

        assert!(
            cmd(
                &mut w,
                1,
                corp.clone(),
                SeatCommand::ShowcaseBlueprint {
                    blueprint_id: "bp_demo".into(),
                    audience: "all".into(),
                    price: Milli::from_int(777),
                    lead_days: 40,
                }
            )
            .ok
        );
        let before_ships = w.assets.ships.len();
        let quote = preview(&w, &cid, "bp_demo").unwrap();
        assert!(quote.days > 0 && quote.cost > Milli::ZERO);
        let before_cash = w.ledger.balance(&AccountId::Corp(cid.clone()));
        assert!(
            cmd(
                &mut w,
                2,
                corp,
                SeatCommand::BuildDemonstrator {
                    blueprint_id: "bp_demo".into()
                }
            )
            .ok
        );
        assert!(w.ledger.balance(&AccountId::Corp(cid.clone())) < before_cash);
        assert_eq!(w.assets.ships.len(), before_ships);
        assert_eq!(w.corps[&cid].blueprints["bp_demo"].maturity_bp, 0);
        assert!(w.corps[&cid].science.patents.is_empty());
        for _ in 0..=quote.days {
            step_day_v2(&mut w, &V2AiWeights::default()).unwrap();
        }
        assert!(w.ledger.demos["bp_demo"].demonstrated);
        assert!(!w.ledger.demos["bp_demo"].tested);
        assert_eq!(w.assets.ships.len(), before_ships);

        // Showcase alone never starts procurement, house purchases, or carrier orders.
        let pid = w.player_polity_id.clone();
        assert!(w.contracts.procurements.is_empty());
        let mut purchases = Vec::new();
        buyers::clear(&mut w, &mut purchases).unwrap();
        assert!(purchases.is_empty());
        haulers::settle(&mut w, &pid).unwrap();
        assert_eq!(w.assets.ships.len(), before_ships);
        contracts::settle_npc_procurement_deliveries(&mut w).unwrap();
        w.ledger.verify_invariants().unwrap();
    }
}
