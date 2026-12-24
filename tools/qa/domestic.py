"""Run from workspace or StarCompany root. Fresh, ephemeral room with a hidden browser."""
import json, os, pathlib, shutil, socket, subprocess, sys, tempfile, time
from decimal import Decimal
from contextlib import contextmanager
root = pathlib.Path.cwd()
if (root/'game/Cargo.toml').exists(): root /= 'game'
bins = pathlib.Path(os.getenv('SC_BINS',str(root/'target/debug'))).resolve()
env = {k:v for k,v in os.environ.items() if k not in ['SC_ROOM','SC_ROLE','SC_TOKEN','SC_SERVER']}
def cli(*args,ok=True):
    r = subprocess.run([bins/'sc-cli','--server',base,'--session',session,*args], cwd=root,env=env,capture_output=True,text=True,timeout=120)
    if ok and r.returncode:
        raise RuntimeError((r.stdout+r.stderr)[:300])
    return r.stdout.strip()
def state():
    return json.loads(cli('--json','state'),parse_float=Decimal)['view']
def hall(v):
    return v['fiscal']['exchange']
def choice(v,act):
    return next(c for c in hall(v)['choices'] if c['action']==act)
def accept(q):
    out=cli('cmd','accept_offer','quote='+q)
    assert out.startswith('OK'),out
    print(out)
def check_positions(h):
    assert sum(n for label,n in h['positions'])==h['total']
@contextmanager
def start():
    p = subprocess.Popen([bins/'sc-server','--host','127.0.0.1','--port',str(port),'--db',str(tmp/'smoke.sqlite')],cwd=root,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    try:
        for i in range(100):
            if p.poll() is not None: raise RuntimeError('Server exited')
            if cli('health',ok=False).startswith('OK'):break
            time.sleep(.1)
        assert cli('health').startswith('OK')
        yield
    finally:
        p.terminate()
        p.wait(10)
mode,seed=sys.argv[1:3]
with tempfile.TemporaryDirectory() as td:
 tmp=pathlib.Path(td);session=tmp/'session.json'
 with socket.socket() as sock:
  sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
 base=f'http://127.0.0.1:{port}'
 with start():
  cli('room','create','--role','lord' if mode in ('lord','fief','grant') else 'corp','--seed',seed,'--name','LongRun','--lord-ai',*(['--corp-ai'] if mode in ('ai','lord','fief','grant') else []))
  v=state()
  assert mode in ('idle','domestic','broad','export')
  def act(*args):
   r=cli('cmd',*args,ok=False)
   print(m,*args,r[:140],file=sys.stderr,flush=True)
   return r.startswith('OK')
  seen=set();bids=set();contracts=exports=rejects=0
  for m in range(121):
   assert v['day']==30*m and not v['game_over_reason']
   c=v['corp'];b=v['fiscal']['bank']
   seen.update(x for x in v['recent_logs'] if '触发破产托管重整' in x)
   print(json.dumps(dict(month=m,cash=c['cash'],wages=c['wages_payable'],trust=c['receivership_active'],events=len(seen),delivered=c['total_deliveries'],domestic_starts=contracts,exports=exports,overdue=b['overdue'],bids=len(bids),rejected=rejects,logs=[x for x in v['recent_logs'] if '托管分支' in x or '托管重整' in x][:2]),ensure_ascii=False,default=str),flush=True)
   if m==120:break
   if mode=='idle':
    cli('step','30','--pause')
   else:
    if m==0: assert act('configure_production_line','workshop_id=propulsion_shop','line_mode=dedicated_flow_line','specialized_process=proc_standard','assigned_component_ids=["comp_gen0_thruster"]')
    blueprints={b['hull_class']:b['id'] for b in c['blueprints']}
    for t in v['contracts']['tenders']:
     hull=t['hull_class']
     if t['status']=='open' and hull in blueprints and (mode=='broad' or hull=='corvette'):
      bids.add(t['id'])
      if not act('submit_rfq_quote','contract_id='+t['id'],'blueprint_id='+blueprints[hull],'unit_price='+str(t['price_cap_per_ship'])):rejects+=1
    if not v['contracts']['tenders'] and not v['contracts']['procurements'] and mode!='export':
     cli('step','30','--pause')
    else:
     cli('step','4','--pause')
     mid=state(); busy=len(mid['corp']['shipyard_jobs'])
     for p in mid['contracts']['procurements']:
      if p['seller_is_player_corp'] and p['status']=='active':
       for lot in p['lots']:
        if lot['status']=='queued' and busy<2:
         ok=act('start_ship_build','blueprint_id='+p['blueprint_id'],'contract_id='+p['id'],'lot_id='+lot['lot_id'],'deployment_mode=contract')
         busy+=ok;contracts+=ok
     if mode=='export':
      for j in range(2-busy):exports+=act('start_ship_build','blueprint_id=bp_corvette_mk1','deployment_mode=export')
     cli('step','26','--pause')
   v=state()
