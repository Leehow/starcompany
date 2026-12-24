import json,csv,glob,pathlib
from decimal import Decimal as D
P=pathlib.Path
def write(name,rows):
 with open(name,'w',encoding='utf-8-sig',newline='') as file:
  w=csv.DictWriter(file,fieldnames=list(rows[0]));w.writeheader();w.writerows(rows)
allrows=[];summary=[];yearly=[]
for file in sorted(glob.glob('*.jl')):
 mode,seed=P(file).stem.split('_',1)
 rows=[];seen=set()
 for i,line in enumerate(open(file)):
  try:v=json.loads(line)
  except ValueError:break
  c=v['corp'];f=v['fiscal'];b=f['bank'];h=f['exchange'];l=next(p for p in v['polities'] if p['is_player_lord'])
  assert v['day']==i*30
  logs={x for x in v['recent_logs'] if '触发破产托管重整' in x}
  seen.update(logs)
  houses=h['nobles'];landed=[n for n in houses if n['planet']]
  filings=c['recent_filings'];filing=next((q for q in filings if q['month']==i),{})
  rows.append(dict(case=mode,seed=seed,month=i,day=v['day'],cash=D(c['cash']),delivered=c['total_deliveries'],wages=D(c['wages_payable']),trust=c['receivership_active'],events=len(seen),profit=D(c['cumulative_profit']),revenue=filing.get('revenue'),rd=filing.get('rd_expense'),debt=D(b['principal']),overdue=D(b['overdue']),credit=b['available'],bankcap=b['equity'],founder=h['control'],treasury=f['treasury'],tax=f['last_monthly_tax_revenue'],expense=f['last_monthly_expense'],households=f['households_balance'],insolvent=l['insolvent_months'],planets=l['operational_planet_count'],families=len(houses) if f['treasury']!=None else None,fiefs=len(landed) if f['treasury']!=None else None,rent=sum(D(n['urban'])+D(n['farm']) for n in landed) if landed else None,tribute=sum(D(n['tribute']) for n in landed) if landed else None,business=sum(D(n['business']) for n in landed) if landed else None,gameover=v['game_over_reason']))
 if not rows:continue
 allrows.extend(rows);a=rows[0];z=rows[-1]
 def num(k):return sum(bool(r[k]) for r in rows)
 def poor(r):return r['expense']!=None and D(r['expense'])>0 and D(r['treasury'])<D(r['expense'])
 def flow(r):return r['cash']-r['debt']-r['overdue']-r['wages']
 delta=flow(z)-flow(a)-(D('1600.3') if mode=='finance' else 0)
 print(file,z['month'],z['cash'],z['delivered'],z['events'],num('wages'),z['treasury'],sum(poor(r) for r in rows),z['families'],z['fiefs'],z['rent'],z['tribute'],z['business'],num('insolvent'))
 for i in range(12,len(rows),12):
  r=rows[i];old=rows[i-12]
  yearly.append(dict(case=mode,seed=seed,year=i//12,ships=r['delivered']-old['delivered'],cash=r['cash'],delta=r['cash']-old['cash'],events=r['events']-old['events'],treasury=r['treasury'],families=r['families'],fiefs=r['fiefs']))
 if len(rows)!=121:continue
 years=[r for r in yearly if r['case']==mode and r['seed']==seed]
 healthy=not (num('gameover') or num('trust') or z['events'] or num('wages') or num('overdue')) and delta>=0 and all(r['ships']>0 for r in years)
 summary.append(dict(case=mode,seed=seed,months=z['month'],ships=z['delivered'],cash=z['cash'],adjusted_delta=delta,events=z['events'],arrears_months=num('wages'),overdue_months=num('overdue'),last36_delta=flow(z)-flow(rows[-37]),shipyard_pass=healthy and flow(z)>=flow(rows[-37]),treasury=z['treasury'],thin_months=sum(poor(r) for r in rows) if z['treasury']!=None else None,insolvent_months=num('insolvent'),families=z['families'],fief_months=num('fiefs'),rent_months=num('rent'),tribute_months=num('tribute'),business_months=num('business')))
write('monthly.csv',allrows);write('yearly.csv',yearly);write('summary.csv',summary)
