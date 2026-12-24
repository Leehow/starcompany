"""Run from workspace or StarCompany root. Fresh, ephemeral room with a hidden browser."""
import json, os, pathlib, socket, subprocess, tempfile, time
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
        cli('room','create','--role','corp','--seed','true_closure_24m_seed','--name','BatchSmoke')
        assert 'start_ship_build' in cli('schema','--cmd','start_ship_build')
        creds=json.loads(session.read_text())
        bp='bp_cruiser_mk1'
        def quote():
            return json.loads(cli('--json','order-quote','--blueprint',bp),parse_float=Decimal)
        q=quote()
        print(q['can_stage'],q['batch_due'],q['grand_total_cash_due'])
        assert q['can_stage'] and q['batch_due'] == q['grand_total_cash_due'] > 0
        assert '原料价格与用量' in cli('order-quote','--blueprint',bp)
        from playwright.sync_api import sync_playwright
        with sync_playwright() as pw:
            browser=pw.chromium.launch(headless=True,executable_path=os.getenv('SC_CHROMIUM'),args=['--no-sandbox','--disable-dev-shm-usage'])
            page=browser.new_page(viewport={'width':1600,'height':1000})
            page.set_default_timeout(16000)
            page.on('pageerror',lambda e: print('PAGE ERROR',str(e)[:200]))
            key='starcompany.v2.token.'+creds['room_id']+'.corp'
            page.add_init_script('localStorage.setItem('+json.dumps(key)+','+json.dumps(creds['corp_token'])+')')
            page.goto(base+'/?v2room='+creds['room_id']+'&role=corp',wait_until='domcontentloaded')
            button=page.locator('[data-open-quote="bp_cruiser_mk1"]').first
            try:
                button.click(force=True)
                panel=page.locator('[data-jit-quote-panel]')
                panel.locator('[data-blueprint-details]').wait_for()
                assert '原料单价与用量' in panel.inner_text()
                assert f"{q['grand_total_cash_due']:.3f}" in panel.inner_text()
                assert not page.locator('[data-quote-channel], [data-confirm-jit-build]').count()
                direct=page.locator(f'[data-build-ship="{bp}"][data-deploy]').first
                assert direct.is_enabled()
                v=state()['corp']
                build=('cmd','start_ship_build','blueprint_id='+bp,'deployment_mode=export')
                out=cli(*build)
                print(out[:140])
                assert '已全款锁价' in out
                after=state()['corp']
                assert v['cash']-after['cash']==q['grand_total_cash_due']
                jobs=[j for j in after['shipyard_jobs'] if j['blueprint_id']==bp]
                assert len(jobs)==1
                job=jobs[0]
                due=job['materials_due']
                assert any(value>0 for value in due.values())
                assert all(0 <= value <= job['materials_ordered'][res] for res,value in due.items())
                assert not job['completed_labor']
                report=cli('state','--section','workshops')
                assert '已全款锁价' in report and '缺口=' in report
                waiting=page.locator(f'[data-waiting-job="{job["id"]}"]')
                waiting.wait_for()
                assert '还缺' in waiting.inner_text()
                assert not page.locator(f'[data-cancel-build="{job["id"]}"]').count()
                assert direct.is_disabled()
                cli(*build,ok=False)
                repeated=state()['corp']
                assert repeated['cash']==after['cash']
                assert repeated['shipyard_jobs']==after['shipyard_jobs']
                print('CLI to browser live PASS')
            except:
                print(page.locator('body').inner_text()[:1300])
                raise
            finally:
                browser.close()
    with start():
        resumed=state()['corp']
        assert resumed['cash']==after['cash']
        assert resumed['shipyard_jobs']==after['shipyard_jobs']
        print('restart PASS')
        # No retry or purchase command. Deliveries can only shrink the backlog.
        for day in range(10,361,10):
            cli('step','10','--pause')
            current=state()['corp']
            found=next((j for j in current['shipyard_jobs'] if j['id']==job['id']),None)
            if found is None:
                assert any(b['id']==bp and b['built_count']>0 for b in current['blueprints'])
                break
            assert all(0 <= value <= due.get(res,0) for res,value in found['materials_due'].items())
            due=found['materials_due']
            if any(due.values()):
                assert not found['completed_labor']
            elif found['completed_labor']>0:
                break
        else:
            raise AssertionError(f"Automatic build did not progress within one year; due={due}")
        print(f'automatic production PASS after {day} days')
if __name__=='__main__':
    with tempfile.TemporaryDirectory() as td:
        tmp=pathlib.Path(td)
        session=tmp/'session.json'
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        base=f'http://127.0.0.1:{port}'
        main()
