"""Only one order for five years after settlement, then resume exports.
Use --idle-tail to probe prolonged shutdown through year ten instead.
"""
import argparse
import json
import sys
import tempfile
from pathlib import Path
from decimal import Decimal as D

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from company_loop import simulate


def fleet(cli, command, work, seed, finance, idle_tail):
    session = json.loads((work / "session").read_text())
    def state(role="corp"):
        return json.loads(cli("--token", session[role+"_token"], "--json", "state"),
                          parse_float=D)["view"]

    def check(v):
        c = v["corp"]
        b = v["fiscal"]["bank"]
        assert not (v["game_over_reason"] or c["receivership_active"] or c["wages_payable"]
                    or b["overdue"] or c["dividend_payable"]), v["day"]
        assert b["equity"] > 0
        return c

    def budget(each):
        command("configure_science_budgets", f"basic_monthly_budget={each}",
                f"materials_monthly_budget={each}", "physics_weights_bp=[2500,2500,2500,2500]",
                "materials_weights_bp=[2500,2500,2500,2500]")

    for _ in range(24):
        v = state()
        t = next((q for q in v["contracts"]["tenders"] if q["status"] == "open"
                  and q["quantity"] == 4 and q["hull_class"] == "cruiser"), None)
        if t:
            break
        cli("step", "30")
    else:
        raise RuntimeError("No funded fleet tender within two years")
    c = check(v)
    opening = c["cash"]
    assert c["total_deliveries"] == 0
    before = state("lord")["fiscal"]
    base_credit = v["fiscal"]["bank"]["available"]
    cid = t["id"]
    print("tender", v["day"], cid, opening, before["treasury"], base_credit, t["npc_anchor_unit_price"])
    command("submit_rfq_quote", "contract_id="+cid, "blueprint_id=bp_cruiser_mk1",
            "unit_price="+str(t["price_cap_per_ship"]))
    cli("step", "1")
    v = state()
    def contract(view):
        return next(p for p in view["contracts"]["procurements"] if p["id"] == cid)
    p = contract(v)
    assert p["seller_is_player_corp"] and len(p["lots"]) == 4
    post = state("lord")["fiscal"]
    credit = v["fiscal"]["bank"]
    price = p["total_price"]
    advance = check(v)["cash"] - opening
    print("award", price, advance, post["treasury"], credit["available"], credit["annual_bp"])
    assert advance == price * D("0.35") and price == 4 * t["price_cap_per_ship"]
    assert post["treasury"] >= 10000 and not post["bank"]["principal"]
    assert before["treasury"] - post["treasury"] >= price
    assert credit["available"] > base_credit and credit["annual_bp"] == 600
    if finance:
        command("bank_action", "action=borrow", "amount=6000", "days=180")
        assert state()["fiscal"]["bank"]["principal"] == 6000
    prior = state()["corp"]["cash"]
    for _ in range(3):
        command("expand_assembly_yard", "scale=medium")
    command("upgrade_workshop", "workshop_id=propulsion_shop")
    expanded = state()["corp"]
    capex = prior - expanded["cash"]
    assert capex >= 5000 and next(y for y in expanded["assembly_yards"] if y["scale"] == "medium")["berths"] == 4
    for lot in p["lots"]:
        command("start_ship_build", "blueprint_id=bp_cruiser_mk1", "contract_id="+cid,
                "lot_id="+lot["lot_id"], "deployment_mode=contract")
    print("capex", capex, "after builds", state()["corp"]["cash"])
    treasury_min = post["treasury"]
    total_rd = total_fixed = D(0)
    settled = None
    surplus = shock = five_year = None
    for day in range(v["day"]//30*30+30, 3601, 30):
        exporting = settled is not None and day > settled + 1800 and not idle_tail
        if exporting:
            for _ in range(2 - len(v["corp"]["shipyard_jobs"])):
                command("start_ship_build", "blueprint_id=bp_corvette_mk1",
                        "deployment_mode=export")
        cli("step", str(day - v["day"]))
        v = state()
        c = check(v)
        assert v["day"] == day
        lord = state("lord")
        h = lord["fiscal"]
        treasury_min = min(treasury_min, h["treasury"])
        assert h["treasury"] >= h["last_monthly_expense"] and not h["bank"]["overdue"]
        b = v["fiscal"]["bank"]
        if not finance or day >= t["deadline_day"]:
            assert not b["principal"]
        if settled is None:
            p = contract(v)
            if p["status"] == "completed":
                assert day <= p["deadline_day"] and all(l["retention_released"] for l in p["lots"])
                assert b["annual_bp"] == 800
                settled = day
                net = c["cash"] - opening - b["payoff"]
                print("settled", day, net, b["available"])
                budget(130)
            else:
                assert day < p["deadline_day"]
            continue
        m = (day - settled)//30
        f = c["recent_filings"][-1]
        if not exporting:
            assert c["total_deliveries"] == 4 and f["revenue"] == 0
        assert f["rd_expense"] == (260 if m <= 36 else 3120 if m == 37 else 120)
        assert f["maintenance"] > 0
        assert f["maintenance"] + f["scientist_cost"] == f["wages_and_opex"]
        cash = c["cash"] - opening - b["payoff"]
        if m <= 36:
            total_rd += f["rd_expense"]
            total_fixed += f["wages_and_opex"]
            assert cash >= 10000
        if m == 36:
            surplus = cash
            assert total_rd >= 9320
            budget(1560)
        if m == 37:
            shock = cash
            assert shock >= 5000
            budget(60)
        if m == 60:
            five_year = cash
            assert cash >= 0
        print(day, cash, f["rd_expense"], f["wages_and_opex"], h["treasury"], b["principal"])
    assert five_year is not None and day == 3600
    if not idle_tail:
        assert c["total_deliveries"] > 4 and cash > 0
    print("PASS", json.dumps(dict(seed=seed, finance=finance, price=price, opening=opening,
        treasury_before=before["treasury"], treasury_after=post["treasury"], treasury_min=treasury_min,
        orders=h["cycle"]["batches"], taxes=h["cycle"]["taxes_since_first"],
        spent=h["cycle"]["spent_since_first"], treasury_end=h["treasury"], credit_before=base_credit, credit_after=credit["available"],
        advance=advance, expansion=capex, settled=settled, net_after_capex=net, rd36=total_rd,
        fixed36=total_fixed, surplus36=surplus, after_shock=shock, surplus60=five_year, surplus_end=cash, delivered=c["total_deliveries"]), default=str))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default="target/release")
    parser.add_argument("--seed", default="test827aa7")
    parser.add_argument("--finance", action="store_true")
    parser.add_argument("--idle-tail", action="store_true")
    args = parser.parse_args()
    args.mode = "fleet"
    with tempfile.TemporaryDirectory() as folder:
        simulate(args, Path(folder), lambda *a: fleet(*a, args.seed, args.finance, args.idle_tail))
