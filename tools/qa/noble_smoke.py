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
    from playwright.sync_api import sync_playwright, expect
    with start(),sync_playwright() as pw:
        cli('room','create','--role','lord','--seed','test827aa7','--name','NobleSmoke','--corp-ai')
        creds=json.loads(session.read_text())
        cli('step','90','--pause')
        initial=hall(state())['nobles']
        assert len(initial)>=2
        print('Families',len(initial))
        browser=pw.chromium.launch(headless=True,executable_path=os.getenv('SC_CHROMIUM'),args=['--no-sandbox','--disable-dev-shm-usage'])
        page=browser.new_page(viewport={'width':1536,'height':1000})
        page.set_default_timeout(15000)
        errors=[]
        page.on('pageerror',lambda e: errors.append(str(e)[:120]))
        key='starcompany.v2.token.'+creds['room_id']+'.lord'
        page.add_init_script('localStorage.setItem('+json.dumps(key)+','+json.dumps(creds['lord_token'])+')')
        page.goto(base+'/?v2room='+creds['room_id']+'&role=lord',wait_until='domcontentloaded')
        page.locator('[data-hud-action="nobles"]').click()
        roll=page.locator('[data-noble-roll]')
        roll.wait_for()
        btn=roll.locator('[data-house]')
        expect(btn).to_have_count(len(initial))
        first=initial[0]
        assert first['name'] in roll.locator('h3').inner_text()
        page.evaluate("document.fonts.ready")
        roll.screenshot(path='noble_desktop.png')
        btn.nth(1).click()
        sel=initial[1]
        expect(roll.locator('h3')).to_have_text(sel['name'])
        page.evaluate('window.__nobles=true')
        cli('step','30','--pause')
        row=next(v for v in hall(state())['nobles'] if v['id']==sel['id'])
        expect(roll.locator('[data-house-detail]')).to_have_attribute('data-house-detail',sel['id'])
        expect(roll.locator('.nr-history > span')).to_have_count(len(row['history']))
        assert page.evaluate('window.__nobles===true')
        print('Selection and live updates OK',sel['name'],len(row['history']))
        page.set_viewport_size({'width':390,'height':844})
        roll.locator('[aria-pressed=true]').scroll_into_view_if_needed()
        assert roll.evaluate('(d)=>d.scrollWidth<=d.clientWidth+1')
        roll.screenshot(path='noble_mobile.png')
        page.keyboard.press('Escape')
        expect(roll).to_have_count(0)
        assert not errors,errors
        browser.close()
        print('PASS')

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as td:
        tmp=pathlib.Path(td)
        session=tmp/'session.json'
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        base=f'http://127.0.0.1:{port}'
        main()
