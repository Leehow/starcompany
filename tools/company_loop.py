"""Headless regression. Run from the repository root after building sc-server and sc-cli."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def batch(cli, command, state, months):
    """One fleet order, then zero new orders and no exports."""
    for _ in range(12):
        v = state()
        tender = next((t for t in v["contracts"]["tenders"]
                       if t["status"] == "open" and t["quantity"] == 1
                       and t["hull_class"] == "cruiser"), None)
        print("Search", v["day"], [(t["hull_class"], t["status"]) for t in v["contracts"]["tenders"]])
        if tender:
            break
        cli("step", "30")
    else:
        raise RuntimeError("No cruiser tender in year one")
    cid = tender["id"]
    start = v["corp"]["cash"]
    print("Tender", cid, "day", v["day"], "opening", start, "cap", tender["price_cap_per_ship"])
    command("submit_rfq_quote", "contract_id=" + cid, "blueprint_id=bp_cruiser_mk1",
            "unit_price=" + str(tender["price_cap_per_ship"]))
    cli("step", "1")
    for _ in range(16):
        v = state()
        c = v["corp"]
        p = next((r for r in v["contracts"]["procurements"] if r["id"] == cid), None)
        if not p or not p["seller_is_player_corp"]:
            raise RuntimeError("Not awarded to company")
        print(v["day"], p["status"], c["cash"], c["total_deliveries"])
        if p["status"] == "completed":
            break
        free = 1 - len(c["shipyard_jobs"])
        for lot in p["lots"]:
            if lot["status"] == "queued" and free:
                command("start_ship_build", "blueprint_id=bp_cruiser_mk1",
                        "contract_id=" + cid, "lot_id=" + lot["lot_id"],
                        "deployment_mode=contract")
                free -= 1
        cli("step", str(min(13, 30 - v["day"] % 30)))
    else:
        raise RuntimeError("Fleet order did not complete")
    if v["day"] % 30:
        cli("step", str(30 - v["day"] % 30))
    c = state()["corp"]
    print("paid", p["total_price"], "settled", c["cash"], "net", round(c["cash"] - start, 3))
    print(c["recent_filings"][-4:])
    settled = c["cash"]
    fixed = research = 0
    for m in range(1, months + 1):
        cli("step", "30")
        view = state()
        c = view["corp"]
        bank = view["fiscal"]["bank"]
        filing = c["recent_filings"][-1]
        depreciation = round(filing["revenue"] - filing["cogs"]
                             - filing["wages_and_opex"] - filing["gross_profit"], 3)

        billed = filing["maintenance"] + filing["scientist_cost"]
        assert abs(billed - filing["wages_and_opex"]) < .0005
        fixed += round(billed * 1000)
        research += round(filing["rd_expense"] * 1000)
        if (bank["principal"] or bank["overdue"] or view["game_over_reason"]
                or filing["wages_and_opex"] <= 0 or depreciation != 0
                or min(c["cash"], settled - (fixed + research) / 1000) < start - 0.0005):
            raise RuntimeError(f"Unfunded standby month {m}")
        print(m, c["cash"], filing["wages_and_opex"], filing["rd_expense"], filing["revenue"], flush=True)
        if (c["wages_payable"] or c["receivership_active"] or c["total_deliveries"] != 1
                or filing["rd_expense"] <= 0 or filing["revenue"] != 0):
            raise RuntimeError("Invalid standby month")
    print("funded", months, "fixed_costs", fixed / 1000, "research", research / 1000,
          "surplus", round(c["cash"] - start, 3))
    if c["cash"] < start:
        raise RuntimeError("Net order proceeds did not fund the requested standby period")


def simulate(args, work, scenario=None):
    binary = Path(args.bin).resolve()
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = str(sock.getsockname()[1])
    env = {k: v for k, v in os.environ.items() if not k.startswith("SC_")}
    env.update(SC_SERVER="http://127.0.0.1:" + port, SC_CLI_SESSION=str(work / "session"))

    def cli(*words):
        return subprocess.check_output([binary / "sc-cli", *words], env=env,
                                       text=True, timeout=90)

    def command(*words):
        reply = cli("cmd", *words)
        if not reply.startswith("OK"):
            raise RuntimeError(reply)

    def state():
        return json.loads(cli("--json", "state"))["view"]

    server = subprocess.Popen([binary / "sc-server", "--port", port,
                               "--db", work / "run.db"], stdout=subprocess.DEVNULL)
    try:
        for _ in range(150):
            if server.poll() is not None:
                raise RuntimeError("Server failed to start")
            try:
                with socket.create_connection(("127.0.0.1", int(port)), 1):
                    break
            except OSError:
                time.sleep(0.1)
        else:
            raise TimeoutError("Server startup")
        cli("room", "create", "--role", "corp", "--lord-ai", "--seed", args.seed,
            *(["--corp-ai"] if args.mode == "ai" else []))
        opening = state()["corp"]["cash"]
        if args.mode == "batch":
            for bp in ("bp_mining_mk1", "bp_freighter_mk1", "bp_colony_mk1"):
                quote = cli("order-quote", "--blueprint", bp)
                print(bp, quote.splitlines()[1])
                if "valid=true" not in quote:
                    raise RuntimeError("Invalid civilian blueprint " + bp)
        if args.mode != "ai":
            command("configure_production_line", "workshop_id=propulsion_shop",
                    "line_mode=dedicated_flow_line", "specialized_process=proc_standard",
                    'assigned_component_ids=["comp_gen0_thruster"]')
        if args.mode == "batch":
            return batch(cli, command, state, args.months)
        if scenario is not None:
            return scenario(cli, command, work)
        distressed = False
        military = 0
        print("month,cash,delivered,fixed_due,receivership,military_delivered")
        for month in range(1, args.months + 1):
            if args.mode == "active":
                for t in state()["contracts"]["tenders"]:
                    if t["status"] == "open" and t["hull_class"] == "corvette":
                        command("submit_rfq_quote", "contract_id=" + t["id"],
                                "blueprint_id=bp_corvette_mk1",
                                "unit_price=" + str(t["price_cap_per_ship"]))
                cli("step", "4")
                view = state()
                free = 2 - len(view["corp"]["shipyard_jobs"])
                for order in view["contracts"]["procurements"]:
                    if order["seller_is_player_corp"] and order["status"] == "active":
                        for lot in order["lots"]:
                            if free > 0 and lot["status"] == "queued":
                                command("start_ship_build", "blueprint_id=" + order["blueprint_id"],
                                        "contract_id=" + order["id"], "lot_id=" + lot["lot_id"],
                                        "deployment_mode=contract")
                                free -= 1
                for _ in range(free):
                    command("start_ship_build", "blueprint_id=bp_corvette_mk1",
                            "deployment_mode=export")
                cli("step", "26")
            else:
                cli("step", "30")
            view = state()
            if view["day"] != month * 30 or view["game_over_reason"]:
                raise RuntimeError("Unexpected simulation stop")
            c = view["corp"]
            military = max(military, sum(lot["status"] == "delivered"
                           for p in view["contracts"]["procurements"] if p["seller_is_player_corp"]
                           for lot in p["lots"]))
            distressed |= bool(c["wages_payable"] or c["receivership_active"])
            print(month, c["cash"], c["total_deliveries"], c["wages_payable"],
                  c["receivership_active"], military, sep=",", flush=True)
        if args.mode == "active" and args.months >= 12:
            if distressed or c["cash"] < opening or c["total_deliveries"] < args.months:
                raise RuntimeError("Active company failed operating cash regression")
            if args.seed == "test827aa7" and not military:
                raise RuntimeError("Baseline seed missed the military delivery")
    finally:
        server.terminate()
        server.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default="target/release")
    parser.add_argument("--seed", default="test827aa7")
    parser.add_argument("--mode", choices=["active", "ai", "idle", "batch"], default="batch")
    parser.add_argument("--months", type=int, default=12)
    with tempfile.TemporaryDirectory() as folder:
        simulate(parser.parse_args(), Path(folder))
