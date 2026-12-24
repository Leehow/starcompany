"""Run from the repository root. SC_BINS optionally selects an existing build.
python3 tools/qa/domestic_check.py [--seed test827aa7] [--read DIR]
Output snapshots and command logs are kept separate from game sessions.
"""
from decimal import Decimal
from pathlib import Path
import argparse
import json
import subprocess
import sys
import tempfile


def check(directory):
    for mode in ('idle','domestic','broad','export'):
        rows = [json.loads(line) for line in (directory / (mode+'.jsonl')).read_text().splitlines()]
        if [r['month'] for r in rows] != list(range(121)):
            raise ValueError(f'{mode}: incomplete simulation')
        if mode != 'export' and any(r['exports'] for r in rows):
            raise ValueError(f'{mode}: unexpected export')
        for r in rows:
            if r['delivered'] > r['domestic_starts'] + r['exports']:
                raise ValueError(f'{mode}: unexpected ship delivery at {r["month"]}')
        if mode == 'idle':
            if not any(r['events'] for r in rows):
                raise ValueError('No distress trigger in idle control')
            for a, b in zip(rows, rows[1:]):
                if a['trust'] and Decimal(a['wages']) and not Decimal(b['wages']):
                    if not any('注资' in x or '实付工资' in x and '实付工资 0.00，' not in x for x in b['logs']):
                        raise ValueError(f'Unexplained wage reset at {b["month"]}')
        final = rows[-1]
        first = next((r['month'] for r in rows if r['events']), None)
        tail = Decimal(final['cash']) - Decimal(rows[-37]['cash'])
        print(mode, 'delivered', final['delivered'], 'cash', final['cash'],
              'last36', tail, 'wages', final['wages'], 'first_distress', first,
              'events', final['events'], 'exports', final['exports'])


if __name__ == '__main__':
    arg = argparse.ArgumentParser(description=__doc__)
    arg.add_argument('--read',type=Path)
    arg.add_argument('--seed',default='test827aa7')
    options = arg.parse_args()
    out = options.read or Path(tempfile.mkdtemp(prefix='sc-qa-'))
    print(out,flush=True)
    if not options.read:
        for mode in ('idle','domestic','broad','export'):
            with (out/(mode+'.jsonl')).open('w') as data, (out/(mode+'.log')).open('w') as log:
                subprocess.run([sys.executable, str(Path(__file__).with_name('domestic.py')), mode, options.seed],
                               stdout=data, stderr=log, check=True)
    check(out)
