"""Build once with cargo build -p sc-core --example policy_lab.
Run python3 tools/policy_lab.py --months 120 [--baseline].
Edit decide() and rerun without Cargo. Amounts are integer thousandths.
The example adjusts direct firms' actual tax after settlement. It does not
rewrite historical fiscal reports or the AI decisions already made that day.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/debug/examples" / ("policy_lab.exe" if sys.platform == "win32" else "policy_lab")


def decide(state):
    """Illustrative brackets of 5/15/25 percent and monthly domestic services."""
    taxes = {}
    for key, firm in state["firms"].items():
        profit = max(0, firm["profit"])
        due = (5 * profit + 10 * max(0, profit - 100_000)
               + 10 * max(0, profit - 500_000)) // 100
        taxes[key] = min(due, firm["paid"] + firm["cash"])
    services = {key: max(0, cash - 500_000) // 100
                for key, cash in state["families"].items()}
    return taxes, services


def run(seed, months, policy=decide, binary=BIN):
    with subprocess.Popen([str(binary), seed], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding="utf8") as proc:
        def read():
            line = proc.stdout.readline()
            if not line:
                raise RuntimeError(f"Rust simulation stopped (exit {proc.wait()})")
            return json.loads(line)

        for month in range(1, months + 1):
            if month > 1:
                print("next", file=proc.stdin, flush=True)
            state = read()
            taxes, services = policy(state)
            decision = dict(month=month, tax=taxes, services=services)
            print(json.dumps(decision), file=proc.stdin, flush=True)
            result = read()
            expected = sum(amount - state["firms"][key]["paid"]
                           for key, amount in taxes.items())
            if (result["month"] != month or state["month"] != month
                    or result["supply"] != state["supply"]
                    or result["delta"] != expected
                    or result["treasury"] != state["treasury"] + expected
                    or result["services"] != sum(services.values())):
                raise RuntimeError(f"settlement mismatch at month {month}")
            audit = state["audit"]
            audit["countries"]["empire_0"]["treasury"] = result["treasury"]
            yield dict(**result, audit=audit, firms=len(state["firms"]), families=len(state["families"]),
                       core_supply_change=state["supply"] - state["initial"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", default="lab")
    parser.add_argument("--months", type=int, default=12)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--binary", type=Path, default=BIN)
    args = parser.parse_args()
    if args.months < 1:
        parser.error("months must be positive")
    policy = (lambda state: ({}, {})) if args.baseline else decide
    for row in run(args.seed, args.months, policy, args.binary):
        print(json.dumps(row), flush=True)
