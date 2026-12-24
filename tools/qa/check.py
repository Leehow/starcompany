import csv, pathlib, re,sys
from decimal import Decimal as D
P=pathlib.Path
def read(n):return list(csv.DictReader(open(n+'.csv',encoding='utf-8-sig')))
summary=read('summary');monthly=read('monthly')
seeds=['test827aa7','orbitB','orbitC']
pairs=[(m,s) for m in ('ai','lord') for s in seeds]+[(m,seeds[0]) for m in ('idle','finance','active','grant','fief')]
fails=[]
for m,s in pairs:
 rows=[r for r in monthly if (r['case'],r['seed'])==(m,s)]
 assert [int(r['day']) for r in rows]==list(range(0,3601,30)),(m,s,'incomplete')
 r=next(q for q in summary if (q['case'],q['seed'])==(m,s))
 def gate(name,ok):
  print(m,s,name,'PASS' if ok else 'FAIL')
  if not ok:fails.append((m,s,name))
 gate('simulation',not any(q['gameover'] for q in rows))
 if m in ['ai','active','finance']:gate('shipyard',r['shipyard_pass']=='True')
 if m=='lord':
  gate('liquidity',int(r['thin_months'])<=12 and not int(r['insolvent_months']))
  twin=[q for q in monthly if q['case']=='ai' and q['seed']==s]
  gate('seat consistency',all(x['cash']==y['cash'] and x['delivered']==y['delivered'] for x,y in zip(rows,twin)))
 if m=='idle':
  gate('distress detected',int(r['events'])>0)
  gate('no repeated rescue loop',int(r['events'])<=1)
 if m=='finance':gate('loan',D(rows[1]['debt'])==1000 and D(rows[6]['debt'])==0 and not int(r['overdue_months']))
 if m in ['grant','fief']:gate('rent & tribute',int(r['tribute_months'])>0 and int(r['rent_months'])>0)
for s in seeds:
 t=P('single_'+s+'.log').read_text()
 opening=D(re.search(r'opening ([.0-9]+)',t)[1])
 series=[l.split() for l in t.splitlines() if re.match(r'^\d+ [0-9.]+ [0-9.]+ [0-9.]+ [0-9.]+$',l)]
 assert [int(r[0]) for r in series]==list(range(1,37))
 m='single'
 gate('maintenance, scientists and research funded', 'funded 36 fixed_costs' in t)
 gate('36 months',all(D(r[1])>=opening and D(r[3])>0 and D(r[4])==0 for r in series))
print('FAILURES',len(fails))
sys.exit(int(bool(fails)))
