"""Optional JSONL reader for experiments. All economic rules now run in Rust.
For the standalone path run target/release/examples/policy_lab lab 120.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/release/examples" / ("policy_lab.exe" if sys.platform == "win32" else "policy_lab")


def run(seed="lab", months=120, binary=BIN):
    if months < 1:
        raise ValueError("months must be positive")
    with subprocess.Popen([str(binary), seed, str(months)], stdout=subprocess.PIPE,
                          text=True, encoding="utf8") as proc:
        for month in range(1, months + 1):
            line = proc.stdout.readline()
            if not line:
                raise RuntimeError(f"Rust simulation ended before month {month}")
            snapshot = json.loads(line)
            if snapshot["month"] != month or snapshot["core_supply_change"]:
                raise RuntimeError(f"monthly audit failed at {month}")
            yield snapshot
        if proc.wait():
            raise RuntimeError("Rust simulation failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", default="lab")
    parser.add_argument("--months", type=int, default=120)
    parser.add_argument("--binary", type=Path, default=BIN)
    args = parser.parse_args()
    for row in run(args.seed, args.months, args.binary):
        print(json.dumps(row), flush=True)
