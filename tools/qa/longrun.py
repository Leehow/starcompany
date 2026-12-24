"""Run from workspace or StarCompany root. Fresh, ephemeral room with a hidden browser."""
import json, os, pathlib, shutil, socket, subprocess, sys, tempfile, time
from decimal import Decimal
from contextlib import contextmanager
root = pathlib.Path.cwd()
if (root/'game/Cargo.toml').exists(): root /= 'game'
bins = pathlib.Path(os.getenv('SC_BINS',str(root/'target-prod/release'))).resolve()
env = {k:v for k,v in os.environ.items() if k not in ['SC_ROOM','SC_ROLE','SC_TOKEN','SC_SERVER']}
def cli(*args,ok=True):
    r = subprocess.run([bins/'sc-cli','--server',base,'--session',session,*args], cwd=root,env=env,capture_output=True,text=True,timeout=30)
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
  granted=False
  for m in range(121):
   assert v['day']==30*m
   print(json.dumps({k:v[k] for k in ['day','corp','fiscal','game_over_reason','view_hash','polities','recent_logs']},default=str,ensure_ascii=False),flush=True)
   if m==120 or v['game_over_reason']:break
   if mode in ('fief','grant') and not granted:
    pol=next(x for x in v['polities'] if x['is_player_lord'])
    for sys1 in v['galaxy']['systems']:
     for pl in sys1['planets']:
      if not granted and pl['owner_polity']==pol['id'] and pl['id']!=pol['capital_planet_id'] and pl['population']>0:
       if mode=='grant':
        gov=next((q for q in v['governance']['planets'] if q['planet_id']==pl['id']),None)
        if not gov or not gov['gov_id']:continue
        print(m,cli('cmd','dismiss_governor','planet_id='+pl['id'],ok=False)[:150],file=sys.stderr,flush=True)
       msg=cli('cmd','enfeoff_noble','planet_id='+pl['id'],'house_name=长庚家族','due_bp=2500','seed_grant=0',ok=False)
       print(m,msg[:150],file=sys.stderr,flush=True)
       granted=msg.startswith('OK')
   if mode in ('active','finance'):
    def act(*args):
     msg=cli('cmd',*args,ok=False)
     print(m,*args,msg[:110],file=sys.stderr,flush=True)
     return msg.startswith('OK')
    if m==0:
     if mode=='finance':
      assert act('accept_offer','quote='+choice(v,'issue')['quote'])
      assert act('bank_action','action=borrow','amount=1000','days=180')
     assert act('configure_production_line','workshop_id=propulsion_shop','line_mode=dedicated_flow_line','specialized_process=proc_standard','assigned_component_ids=["comp_gen0_thruster"]')
    for t in v['contracts']['tenders']:
     if t['status']=='open' and t['hull_class']=='corvette':
      act('submit_rfq_quote','contract_id='+t['id'],'blueprint_id=bp_corvette_mk1','unit_price='+str(t['price_cap_per_ship']))
    cli('step','4','--pause')
    mid=state(); busy=len(mid['corp']['shipyard_jobs'])
    for p in mid['contracts']['procurements']:
     if p['seller_is_player_corp'] and p['status']=='active':
      for lot in p['lots']:
       if lot['status']=='queued' and busy<2:
        busy+=act('start_ship_build','blueprint_id='+p['blueprint_id'],'contract_id='+p['id'],'lot_id='+lot['lot_id'],'deployment_mode=contract')
    for j in range(2-busy):act('start_ship_build','blueprint_id=bp_corvette_mk1','deployment_mode=export')
    cli('step','26','--pause')
   else:cli('step','30','--pause')
   v=state()
