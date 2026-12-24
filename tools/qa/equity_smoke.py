"""Run from workspace or StarCompany root. Fresh, ephemeral room with a hidden browser."""
import json, os, pathlib, shutil, socket, subprocess, sys, tempfile, time
from decimal import Decimal
from contextlib import contextmanager
root = pathlib.Path.cwd()
if (root/'game/Cargo.toml').exists(): root /= 'game'
bins = pathlib.Path(os.getenv('SC_BINS',str(root/'target/debug'))).resolve()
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
def main():
    with start():
        cli('room','create','--role','corp','--seed','test827aa7','--name','MarketSmoke')
        assert 'accept_offer' in cli('schema','--cmd','accept_offer')
        print('Schema accept_offer OK')
        creds=json.loads(session.read_text())
        before=state()
        assert before['day']==0
        b=hall(before)
        offer=choice(before,'issue')
        print('Opening',b['total'],b['control'],'issue',offer['company'],'new shares',offer['shares'])
        if '--ws' in sys.argv:
            from websockets.sync.client import connect
            ws=connect(base.replace('http://','ws://')+'/ws/rooms/'+creds['room_id'],origin=base,max_size=20000000,proxy=None)
            ws.send(json.dumps(dict(type="hello",token=creds["corp_token"],last_rev=0)))
            for _ in range(100):
                frame=json.loads(ws.recv(timeout=10))
                if frame.get('type')=='snapshot':
                    assert frame['view']['fiscal']['exchange']['control']==b['control']
                    break
            else: raise AssertionError('Missing snapshot')
        elif '--cli-only' not in sys.argv:
            from playwright.sync_api import sync_playwright
            pw=sync_playwright().start()
            browser=pw.chromium.launch(headless=True,executable_path=os.getenv('SC_CHROMIUM'),args=['--no-sandbox','--disable-dev-shm-usage'])
            page=browser.new_page(viewport={'width':1600,'height':1000})
            page.set_default_timeout(12000)
            page.on('pageerror',lambda e: print('PAGE ERROR',str(e)[:200]))
            key='starcompany.v2.token.'+creds['room_id']+'.corp'
            page.add_init_script('localStorage.setItem('+json.dumps(key)+','+json.dumps(creds['corp_token'])+')')
            page.goto(base+'/?v2room='+creds['room_id']+'&role=corp',wait_until='domcontentloaded')
            page.locator('[data-hud-action="exchange"]').click()
            panel=page.locator('[data-exchange-hall]')
            panel.wait_for()
            print('OPEN PANEL',panel.inner_text()[:350])
            page.evaluate('window.__marketSmoke = true')
        accept(offer['quote'])
        after=state(); h=hall(after)
        assert h['total']==b['total']+offer['shares'] and after['corp']['cash']==before['corp']['cash']+offer['company']
        assert h['owner_cash']==b['owner_cash']
        check_positions(h)
        assert not cli('cmd','accept_offer','quote='+offer['quote'],ok=False).startswith('OK')
        assert hall(state())==h
        print('Issue OK',h['control'],after['corp']['cash'],h['positions'],'stale rejection OK')
        sale=choice(after,'sell')
        if '--ws' in sys.argv:
            for _ in range(100):
                msg=json.loads(ws.recv(timeout=10))
                patch=msg.get('sections') or msg.get('view') or {}
                if patch.get('fiscal',{}).get('exchange',{}).get('control')==h['control']:
                    print('Websocket',msg['type'],'confirmed new position',h['control'])
                    break
            else: raise AssertionError('Missing update')
            ws.send(json.dumps(dict(type="cmd",nonce=3453,target_day=None,cmd=dict(type="accept_offer",quote=sale['quote']))))
            for _ in range(100):
                msg=json.loads(ws.recv(timeout=10))
                if msg['type']=='cmd_ack':break
            ws.close()
        elif '--cli-only' not in sys.argv:
            from playwright.sync_api import expect
            expect(panel.locator('[data-positions]')).to_contain_text(h['control'])
            assert page.evaluate('window.__marketSmoke===true')
            print('CLI to WebSocket UI no reload OK')
            panel.locator('[data-offer=sell]').click()
            panel.locator('[data-confirm-offer]').click()
            for i in range(40):
                if hall(state())['owner_cash']!=h['owner_cash']:break
                page.wait_for_timeout(100)
            page.close()
            browser.close();pw.stop()
            print('UI to CLI sale sent')
        else:accept(sale['quote'])
        sold=state();s=hall(sold)
        assert s['owner_cash']==h['owner_cash']+sale['personal'] and sold['corp']['cash']==after['corp']['cash'] and s['total']==h['total']
        check_positions(s)
        print('Sale OK',s['control'],'founder',s['owner_cash'],'yard',sold['corp']['cash'])
        accept(choice(sold,'inject')['quote'])
        injected=state()
        assert hall(injected)['owner_cash']==0 and injected['corp']['cash']==sold['corp']['cash']+s['owner_cash']
        assert hall(injected)['positions']==s['positions']
        print('Reinvest OK',injected['corp']['cash'])
        cli('use','lord')
        cli('step','30','--pause')
        lord=state()
        assert hall(lord)['owner_cash'] is None
        print('Lord choices',hall(lord)['choices'])
        right=choice(lord,'assign')
        accept(right['quote'])
        sold=state()
        assert sold['fiscal']['treasury']==lord['fiscal']['treasury']+right['treasury']
        assert hall(sold)['right']['left']==60
        cli('step','30','--pause')
        after=state(); r=hall(after)['right']
        assert r['left']==59 and r['paid']>0
        print('Tax right paid',r['paid'],'months left',r['left'])
        cli('use','corp')
        old=hall(state())
    with start():
        resumed=hall(state())
        assert old==resumed
        print('SQLite restart OK')
    print('PASS')
if __name__=='__main__':
    with tempfile.TemporaryDirectory() as td:
        tmp=pathlib.Path(td)
        session=tmp/'session.json'
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        base=f'http://127.0.0.1:{port}'
        main()
