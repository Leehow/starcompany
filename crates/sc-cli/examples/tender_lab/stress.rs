//! Controlled stress scenarios. All shock funds move between domestic accounts.
use super::*;
use sc_core::v2::exchange;

// Keep treasury cash unavailable through the first real tax settlement.
// The ship contract branches off on day 10 so its timing and buyer liquidity
// match the unfinanced comparison without requiring a second government loan.
fn market_cure(mut w: WorldV2, hold: &AccountId, lord: &Seat, yard: &Seat) -> R<serde_json::Value> {
    let id = w.player_polity_id.clone();
    let treasury = AccountId::Polity(id.clone());
    let corp = AccountId::Corp(w.player_corp_id.clone());
    let debt_open = banking::view(&w, lord).ok_or("missing bank")?.overdue;
    let credit = banking::view(&w, yard).unwrap().available;
    let opening = w.ledger.balance(&corp);
    let issue = exchange::view(&w, yard)
        .ok_or("missing exchange")?
        .choices
        .into_iter()
        .find(|x| x.action == "issue")
        .ok_or("no issue bid")?;
    exchange::trade(&mut w, yard, &issue.quote)?;
    let raised = w.ledger.balance(&corp) - opening;
    let mut order = w.clone();
    let frozen = order.ledger.balance(hold);
    order
        .ledger
        .transfer(hold.clone(), treasury.clone(), frozen, "采购分支解冻", None)?;
    order.ledger.close_account(hold)?;
    let delivered = in_world(order, seed_for(true), 0, true)?;
    advance(&mut w, 20)?;
    let debt = banking::view(&w, lord).unwrap().overdue;
    let assign = exchange::view(&w, lord)
        .ok_or("missing fiscal offers")?
        .choices
        .into_iter()
        .find(|x| x.action == "assign")
        .ok_or("no tax bid after month end")?;
    let before = w.ledger.balance(&treasury);
    exchange::trade(&mut w, lord, &assign.quote)?;
    let proceeds = w.ledger.balance(&treasury) - before;
    let released = (debt - w.ledger.balance(&treasury)).max(Milli::ZERO);
    if released.raw() > 0 {
        w.ledger.transfer(
            hold.clone(),
            treasury.clone(),
            released,
            "仅解冻补足欠款的差额",
            None,
        )?;
    }
    banking::operate(&mut w, lord, "repay", Milli::ZERO, 0)?;
    let after = banking::view(&w, lord).unwrap().overdue;
    let restored = banking::view(&w, yard).unwrap().available;
    let rest = w.ledger.balance(hold);
    w.ledger
        .transfer(hold.clone(), treasury, rest, "清偿后解冻余款", None)?;
    w.ledger.close_account(hold)?;
    w.ledger.verify_invariants()?;
    advance(&mut w, 30)?;
    let right = w
        .ledger
        .exchange
        .right
        .as_ref()
        .ok_or("missing tax right")?;
    Ok(
        json!({"yard_credit_before":credit,"issued":issue.shares,"company_receipts":raised,"founder_after":issue.retained,"project_with_purchase_funds_released":delivered,
        "arrears_day10":debt_open,"arrears_day30":debt,"treasury_before_sale":before,"rights_sale_proceeds":proceeds,"additional_escrow_release":released,
        "arrears_after":after,"yard_credit_after":restored,"tax_right":right}),
    )
}

pub fn sovereign(default: bool, principal: i64) -> R<serde_json::Value> {
    let mut w = world()?;
    let id = w.player_polity_id.clone();
    let a = AccountId::Polity(id.clone());
    let b = AccountId::Bank(id.clone());
    let hh = AccountId::Households(id.clone());
    let lord = Seat::Lord {
        polity_id: id.clone(),
    };
    let yard = Seat::Corp {
        corp_id: w.player_corp_id.clone(),
    };
    let hold = AccountId::Escrow {
        contract_id: w.ids.alloc("shock"),
        sub: EscrowSubAccount::SecurityReserve,
    };
    let external = w.ledger.balance(&AccountId::External);
    let savings = banking::household_deposit(&w, &id);
    let wallet = w.ledger.balance(&hh);
    banking::operate(&mut w, &lord, "borrow", Milli::from_int(principal), 10)?;
    // Same opening loan and locked treasury. Only release timing differs.
    let locked = w.ledger.balance(&a);
    w.ledger
        .transfer(a.clone(), hold.clone(), locked, "压力测试冻结国库", None)?;
    advance(&mut w, 9)?;
    if !default {
        w.ledger
            .transfer(hold.clone(), a.clone(), locked, "到期前解冻", None)?;
    }
    // Isolate the maturity event from unrelated daily payments on day ten.
    w.clock.day += 1;
    banking::settle(&mut w)?;
    let market = if default && principal == 3520 {
        market_cure(w.clone(), &hold, &lord, &yard)?
    } else {
        serde_json::Value::Null
    };
    let mut rescued = serde_json::Value::Null;
    if default && principal == 3520 {
        // Alternative: sell 2000 of frozen receivables for 1500 and use remaining liquid funds to cure.
        let mut r = w.clone();
        let pool = AccountId::DomesticCorpPool(id.clone());
        let face = Milli::from_int(2000);
        let proceeds = Milli::from_int(1500);
        let debt = banking::view(&r, &lord).unwrap().overdue;
        r.ledger.transfer(
            pool.clone(),
            a.clone(),
            proceeds,
            "民间收购财政应收款",
            None,
        )?;
        r.ledger.transfer(
            hold.clone(),
            a.clone(),
            debt - proceeds,
            "先行解冻部分财政资金",
            None,
        )?;
        banking::operate(&mut r, &lord, "repay", Milli::ZERO, 0)?;
        r.ledger
            .transfer(hold.clone(), pool, face, "到期兑付转让债权", None)?;
        let rem = r.ledger.balance(&hold);
        r.ledger
            .transfer(hold.clone(), a.clone(), rem, "解冻余款", None)?;
        r.ledger.close_account(&hold)?;
        r.ledger.verify_invariants()?;
        let project = in_world(r.clone(), seed_for(true), 0, true)?;
        rescued = json!({"payment":debt,"discount":face-proceeds,"treasury":r.ledger.balance(&a),"yard_credit":banking::view(&r,&yard).unwrap().available,"cash_to_households":r.ledger.balance(&hh)-wallet,"remaining_deposit":banking::household_deposit(&r,&id),"project":project});
    }
    if default {
        w.ledger
            .transfer(hold.clone(), a.clone(), locked, "结算后解冻", None)?;
    }
    w.ledger.close_account(&hold)?;
    w.ledger.verify_invariants()?;
    let mut late_cure = serde_json::Value::Null;
    if default {
        let mut c = w.clone();
        banking::operate(&mut c, &lord, "repay", Milli::ZERO, 0)?;
        c.ledger.verify_invariants()?;
        late_cure = json!({"treasury":c.ledger.balance(&a),"yard_credit":banking::view(&c,&yard).unwrap().available});
    }
    let v = banking::view(&w, &yard).unwrap();
    let remaining = banking::household_deposit(&w, &id);
    let before = w.ledger.balance(&a);
    let paid = w.ledger.balance(&hh) - wallet;
    let bank_cash = w.ledger.balance(&b);
    let counterfactual = in_world(w.clone(), seed_for(true), 0, false)?;
    let order = in_world(w.clone(), seed_for(true), 0, true)?;
    let ext_delta = w.ledger.balance(&AccountId::External) - external;
    let debt_at_default = banking::view(&w, &lord).unwrap().overdue;
    advance(&mut w, 80)?;
    Ok(
        json!({"market_cure":market,"debt_at_default":debt_at_default,"wait_for_release":late_cure,"rescue":rescued,"outstanding":banking::view(&w,&lord).unwrap().overdue,"default":default,"principal":principal,"treasury":before,"bank_cash":bank_cash,"equity":v.equity,"household_claim_open":savings,"household_cash_change":paid,"household_claim_after":remaining,"yard_credit":v.available,"external_delta":ext_delta,"expansion_required":order,"existing_capacity_only":counterfactual,"no_order_day90_deposits":banking::household_deposit(&w,&id)}),
    )
}
pub fn coverage(inflow: i64) -> R<serde_json::Value> {
    let mut w = world()?;
    let id = w.player_polity_id.clone();
    let cid = w.player_corp_id.clone();
    let seat = Seat::Corp {
        corp_id: cid.clone(),
    };
    let a = AccountId::Corp(cid.clone());
    let bank = AccountId::Bank(id.clone());
    let payer = AccountId::Polity(id.clone());
    banking::operate(&mut w, &seat, "borrow", Milli::from_int(2250), 360)?;
    let locked = w.ledger.balance(&a) - Milli::from_int(9);
    w.ledger.transfer(
        a.clone(),
        AccountId::DomesticCorpPool(id.clone()),
        locked,
        "测试设备投资与既有承诺",
        None,
    )?;
    let mut rows = vec![];
    // Isolate debt service, with controlled net receipts in lieu of world production.
    for month in 1..=6 {
        w.clock.day = month * 30;
        w.ledger.transfer(
            payer.clone(),
            a.clone(),
            Milli::from_int(inflow),
            "经营净流入",
            None,
        )?;
        let before = w.ledger.balance(&bank);
        let coupon = banking::view(&w, &seat).unwrap().payoff - Milli::from_int(2250);
        banking::settle(&mut w)?;
        w.ledger.verify_invariants()?;
        let receiver = w.corps[&cid].receivership_active;
        rows.push(json!({"month":month,"operating_inflow":inflow,"cash":w.ledger.balance(&a),"interest_due":coupon,"paid":w.ledger.balance(&bank)-before,"receivership":receiver}));
        if receiver {
            let prior = w.ledger.balance(&payer);
            let debt = banking::view(&w, &seat).unwrap().overdue;
            let share = w.charter.profit_share_bp;
            contracts::resolve_receivership(&mut w, &id, 1)?;
            w.ledger.verify_invariants()?;
            rows.push(json!({"overdue_before":debt,"overdue_after":banking::view(&w,&seat).unwrap().overdue,"state_outlay":prior-w.ledger.balance(&payer),"working_cash":w.ledger.balance(&a),"state_share_before":share,"state_share_after":w.charter.profit_share_bp,"receivership":w.corps[&cid].receivership_active}));
            break;
        }
    }
    Ok(json!(rows))
}
pub fn report() -> R<serde_json::Value> {
    Ok(
        json!({"timely":sovereign(false,3520)?,"partial":sovereign(true,1500)?,"insolvent":sovereign(true,3520)?,"weak":coverage(12)?,"covered":coverage(18)?}),
    )
}
