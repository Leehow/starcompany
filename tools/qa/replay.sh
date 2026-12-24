#!/usr/bin/env bash
set -eu
export SC_BINS="${SC_BINS:-$PWD/target-prod/release}"
CARGO_TARGET_DIR="$PWD/target-prod" cargo build --release --locked -p sc-cli -p sc-server
for seed in test827aa7 orbitB orbitC; do
 for mode in ai lord; do python3 tools/qa/longrun.py "$mode" "$seed" > "${mode}_${seed}.jl" 2>"${mode}_${seed}.err"; done
 python3 -u tools/company_loop.py --bin "$SC_BINS" --mode batch --months 36 --seed "$seed" >"single_$seed.log" 2>&1 || echo "check single_$seed.log"
done
for mode in active finance idle fief grant; do python3 tools/qa/longrun.py "$mode" test827aa7 > "${mode}_test827aa7.jl" 2>"${mode}_test827aa7.err"; done
python3 tools/qa/evaluate.py
python3 tools/qa/check.py
for seed in test827aa7 orbitB orbitC; do
 python3 -u tools/qa/fleet_order.py --bin "$SC_BINS" --seed "$seed" >"fleet_$seed.log"
done
python3 -u tools/qa/fleet_order.py --bin "$SC_BINS" --seed test827aa7 --finance >fleet_credit.log
