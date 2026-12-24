"""Cross-check the full ten-year cash_audit CSVs, in integer milli-credits."""
from collections import Counter
from csv import DictReader
from pathlib import Path
from sys import argv

root = Path(argv[1] if len(argv) > 1 else 'docs/closed-economy')


def rows(seed, kind):
    with (root / f'{seed}-{kind}.csv').open(encoding='utf-8') as file:
        return list(DictReader(file))


def check(seed):
    debits, credits = Counter(), Counter()
    for row in rows(seed, 'flows'):
        payer, payee, amount = row['payer'], row['recipient'], int(row['amount'])
        assert payer != payee and 'External' not in (payer, payee) and amount > 0
        debits[payer] += amount
        credits[payee] += amount

    seen = set()
    idle = []
    total = initial = 0
    for row in rows(seed, 'accounts'):
        a = row['account']
        assert a not in seen
        seen.add(a)
        first, last = int(row['opening']), int(row['closing'])
        assert credits[a] == int(row['incoming']) and debits[a] == int(row['outgoing'])
        assert first + credits[a] - debits[a] == last, a
        if a == 'External':
            assert first == last
            continue
        assert min(first, last) >= 0
        initial += first
        total += last
        if last and credits[a] and not debits[a]:
            idle.append((last, a))
    assert set(credits) | set(debits) <= seen
    assert initial == total
    awards = check_timeline(seed, total)
    runoff = rows(seed, 'runoff')
    if runoff:
        assert int(runoff[0]['day']) == 3600
        previous = 3599
        for r in runoff:
            assert int(r['day']) == previous + 1
            previous += 1
            assert int(r['escrow']) + int(r['paid_to_seller']) == int(r['price'])
            assert int(r['escrow']) >= 0
        assert runoff[-1]['status'] == 'Completed' and int(runoff[-1]['escrow']) == 0
    print(seed, 'accounts', len(seen)-1, 'turnover', sum(debits.values()) / 1000,
          'supply', total / 1000, 'award days', awards, 'incoming only', sorted(idle, reverse=True))
    return total


def check_timeline(seed, total):
    history = rows(seed, 'timeline')
    assert [int(r['day']) for r in history if int(r['day']) % 360 == 0] == list(range(360, 3601, 360))
    assert all(int(r['internal']) == total for r in history)
    count = 0
    awards = []
    for r in history:
        if int(r['orders']) > count:
            count += 1
            assert count == int(r['orders'])
            assert int(r['taxes']) >= int(r['spent'])
            awards.append(int(r['day']))
    return awards


if __name__ == '__main__':
    supply = check('test827aa7')
    for name in ['orbitB', 'orbitC']:
        assert check(name) == supply
    print('locked', check_timeline('locked', supply))
