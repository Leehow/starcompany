// With a locally available jsdom (test-only). From repository root:
// CARGO_TARGET_DIR="$(pwd)/target" cargo build --release -p sc-core --example phase_b_qa_views
// node tools/qa/v2_phase_b_dom.mjs
import assert from 'node:assert/strict';
import { keyedTable } from '../../web/js/v2/ui/keyed_table.js';
import { app,win,views,layouts,quote,refit,run,tick,frame,sent,snap,$,click,canvases,errors } from './v2_dom_env.mjs';
let rev;
function dirty(v, key) {
  if (key === 'lua_revision') return frame({ type: 'lua_reloaded', revision: 42 });
  if (key === 'day') v.day++;
  if (key === 'month') v.month++;
  frame({ type: 'patch', base_rev: rev, to_rev: ++rev, day: v.day, sections: { [key]: v[key] } });
}
const accepted = [];
function submit(type, seat, values = {}) {
  const form = $('[data-submit="' + type + '"]');
  assert.ok(form, type);
  for (const [name, value] of Object.entries(values)) form.elements.namedItem(name).value = value;
  assert.ok(form.checkValidity(), type);
  form.requestSubmit();
  if (errors.length) throw errors[0];
  return command(type, seat);
}
function command(type, seat) {
  const m = sent.at(-1);
  assert.equal(m.cmd.type, type);
  const receipt = run([seat], JSON.stringify(m.cmd));
  assert.ok(receipt.ok, type + ' ' + receipt.message);
  frame({ type: 'cmd_ack', receipt: { ...receipt, nonce: m.nonce } });
  accepted.push(type);
  return m.cmd;
}
try {
  for (const v of views) {
    const role = v.seat.kind;
    await app.joinRoom(v.room_id, role, 'test');
    snap(v);
    rev = 1;
    click('.command [data-speed="5"]');
    click('.command [data-action=pause]');
    assert.deepEqual(sent.at(-1), { type: 'clock_vote', speed: 5, paused: false });
    const canvas = $('.world canvas'),
      count = canvases.size;
    const domains = [...document.querySelectorAll('.rail button')];
    assert.equal(domains.length, 6);
    for (const b of domains) {
      b.click();
      for (const t of [...document.querySelectorAll('.brow [data-subtab]')]) {
        t.click();
        if (errors.length) throw errors[0];
        const visible = [...document.querySelectorAll('.industrial section,.industrial .work-page')].filter(
          (e) => !e.closest('[hidden]'),
        );
        for (const el of visible) assert.doesNotMatch(el.textContent, /undefined|NaN|\[object Object\]/);
      }
    }
    assert.equal(document.querySelectorAll('.market tbody tr').length, 14);
    for (let i = 0; i < 100; i++) {
      domains[i % 6].click();
      assert.equal($('.world canvas'), canvas);
      assert.equal(canvases.size, count);
      if (errors.length) throw errors[0];
    }
    console.log(role, '100 switches, 0 rebuilt map canvases');
    if (role === 'lord') {
      click('[data-domain=warroom]');
      click('[data-subtab=fleet]');
      submit('set_ship_peacetime_mode', role, { mode: 'port_lease_and_drill' });
      click('[data-subtab=procurement]');
      const rfq = submit('publish_rfq', role, {
        title: '护卫舰采购',
        min_armor_milli: 1000,
        min_firepower_milli: 1000,
        min_delta_v_milli: 1500,
        price_cap_per_ship: 2500,
      });
      assert.equal(rfq.spec.max_crew_nominal, 0);
      assert.equal(rfq.spec.deadline_day, v.day + 360);
      click('[data-subtab=refit]');
      click('[data-preset=boarding_carrier]');
      await tick();
      assert.equal($('[data-fit="0"]').options[0].value, 'bulk_cargo_racks');
      click('[data-save]');
      command('refit_ship_interior_fit_out', role);
      click('[data-domain=finance]');
      click('[data-subtab=fiscal]');
      assert.equal(document.querySelectorAll('[data-submit=set_sector_tax]').length, 11);
      submit('set_sector_tax', role, { tax_bp: 1600 });
    } else {
      click('[data-domain=engineering]');
      click('[data-subtab=focus]');
      click('[name=frontiers]');
      submit('set_active_rd_frontiers', role);
      click('[data-path="1"]');
      const picker = $('[data-component]');
      picker.focus();
      picker.selectedIndex=1;
      picker.dispatchEvent(new Event('change',{bubbles:true}));
      assert.equal($('[data-submit=design_component_prototype]').dataset.formId,picker.value);
      assert.equal(document.activeElement,picker);
      click('[data-subtab=patents_vendors]');
      submit('acquire_vendor_equity', role);
      click('[data-domain=production]');
      click('[data-subtab=component_workshops]');
      const select = $('[name=assigned_component_ids]');
      assert.equal(select.multiple, false);
      select.options[1].selected = true;
      submit('configure_production_line', role, {
        line_mode: 'dedicated_flow_line',
        specialized_process: 'proc_standard',
      });
      click('[data-domain=ship_studio]');
      assert.ok($('.bridge.collapsed'));
      click('[data-engine=multi_deck]');
      await tick();
      const name = $('.studio-actions input');
      name.value = '甲板草稿';
      for (const [i, l] of layouts.entries()) {
        click('[data-size=' + l.deck.layout.chassis + ']');
        await tick();
        assert.equal(document.querySelectorAll('.deck-board > g').length, 4);
        assert.equal(document.querySelectorAll('[data-z]').length, i + 1);
        assert.equal(
          document.querySelectorAll('.ship-toolbar [data-cell]').length,
          l.deck.geometry.enclosed_core_count,
        );
        assert.equal(
          document.querySelectorAll('.deck-board [data-cell],.deck-board .ghost').length,
          [6, 18, 36, 60][i],
        );
      }
      click('.ship-toolbar [data-cell]');
      assert($('.deck-board .selected'));
      click('[data-size=small]');
      await tick();
      click('[data-save]');
      command('design_multi_deck_blueprint', role);
      click('[data-engine=macro_block]');
      await tick();
      assert.notEqual(name.value, '甲板草稿');
      name.value = '宏格草稿';
      for (const [i, l] of layouts.entries()) {
        click('[data-size=' + l.mac.layout.chassis + ']');
        await tick();
        assert.equal(document.querySelectorAll('.macro [data-cell]').length, [6, 9, 12, 16][i]);
      }
      click('[data-size=small]');
      await tick();
      click('[data-save]');
      command('design_macro_block_blueprint', role);
      click('[data-engine=refit]');
      click('[data-preset=boarding_carrier]');
      await tick();
      click('[data-engine=multi_deck]');
      assert.equal(name.value, '甲板草稿');
      click('[data-engine=macro_block]');
      assert.equal(name.value, '宏格草稿');
      for (const width of [1280, 1599, 1600, 1920, 2560]) {
        win.innerWidth = width;
        win.dispatchEvent(new Event('resize'));
        assert.equal($('.studio-grid').dataset.columns, width < 1600 ? '2' : '3');
      }
      click('[data-side=telemetry]');
      assert.equal($('.studio-grid').dataset.side, 'telemetry');
      for (const engine of ['multi_deck', 'macro_block']) {
        click('[data-engine=' + engine + ']');
        click('.studio [data-jit]');
        assert.ok(!$('.jit').hidden && $('.jit [name=blueprint_id]').value);
        click('.jit .exit');
      }
      click('[data-engine=catalog]');
      click('[data-record-id="' + quote.blueprint_id + '"]');
      assert($('[data-save]').hidden);
      const archive = $('.ship-canvas ol');
      click('.studio [data-jit]');
      dirty(v, 'day');
      await tick();
      assert(!$('[data-confirm-jit-build]').disabled);
      const channel = $('.jit [name=channel]');
      channel.value = 'domestic_only';
      channel.dispatchEvent(new Event('change', { bubbles: true }));
      assert($('[data-confirm-jit-build]').disabled);
      await tick();
      dirty(v, 'day');
      assert(!$('[data-confirm-jit-build]').disabled);
      click('.jit .exit');
      for (const key of ['month', 'markets', 'corp', 'lua_revision']) {
        click('.studio [data-jit]');
        await tick();
        assert(!$('[data-confirm-jit-build]').disabled);
        if (key === 'corp') v.corp.cash++;
        dirty(v, key);
        assert($('[data-confirm-jit-build]').disabled);
        assert.match($('.jit').textContent, /刷新报价/);
        click('.jit .exit');
        assert.equal($('.ship-canvas ol'), archive);
      }
      click('.studio [data-jit]');
      await tick();
      click('[data-confirm-jit-build]');
      const build = sent.at(-1);
      assert.equal(build.cmd.expected_quote_hash, quote.quote_hash);
      const receipt = run([role], JSON.stringify(build.cmd));
      assert.ok(receipt.ok, receipt.message);
      accepted.push(build.cmd.type);
      const stale = run([role], JSON.stringify({ ...build.cmd, expected_quote_hash: 'superseded' }));
      assert.equal(stale.ok, false);
      assert.match(stale.message, /QuoteStale/);
      frame({ type: 'cmd_ack', receipt: { ...stale, nonce: build.nonce } });
      assert.match($('.jit').textContent, /拒绝旧报价/);
      assert($('[data-confirm-jit-build]').disabled);
      assert.equal(sent.at(-1), build);
      click('.jit form button');
      await tick();
      assert(!$('[data-confirm-jit-build]').disabled);
      assert.equal(sent.at(-1), build, 'refresh must not replay a rejected build');
      click('.jit .exit');
      click('[data-pitch]');
      assert.equal($('[data-submit=pitch_blueprint_to_polity] select').value, quote.blueprint_id);
      submit('pitch_blueprint_to_polity', role, {
        blueprint_id: v.corp.blueprints.find((b) => b.hull_class === 'corvette').id,
        ask_prototype_price: 1500,
      });
      for (const i of [3, 5]) {
        click('[data-path="' + i + '"]');
        click(i === 3 ? '.work-page [data-jit]' : '.production [data-jit]');
        assert.equal($('.jit').hidden, false);
        await tick();
        click('.jit .exit');
      }
      click('[data-domain=finance]');
      click('[data-subtab=exchange]');
      for (const key of ['fiscal', 'day']) {
        click('[data-offer]');
        assert($('[data-confirm]'));
        dirty(v, key);
        assert(!$('[data-confirm]'));
        assert.match($('.finance').textContent, /过期/);
      }
      click('[data-offer]');
      click('[data-confirm]');
      command('accept_offer', role);
      v.corp.total_deliveries++;
      dirty(v, 'corp');
      assert(!$('.delivery').hidden);
      click('.delivery .exit');
      assert($('.delivery').hidden);
      click('[data-action=chronicle]');
      assert($('.chronicle img[src$="corp_delivery.jpg"]'));
      click('.chronicle .exit');
      for (let i = 1; i < 35; i++) {
        v.corp.total_deliveries++;
        dirty(v, 'corp');
      }
      click('.delivery [data-path]');
      assert.equal(document.querySelectorAll('.production .corp_delivery').length, 1);
      assert.equal(document.querySelectorAll('.delivery-log tbody tr').length, 34);
      assert($('.delivery').hidden);
      dirty(v, 'corp');
      assert($('.delivery').hidden, 'unchanged delivery counters must not reopen the notice');

      // A century of receipts must not allocate a DOM subtree for each PO.
      const po = { resource_id: 'ai_cores', received_qty: 2, pending_qty: 0, in_transit_qty: 0, order_day: 1 };
      v.corp.shipyard_jobs = [{
        id: 'yard-job', blueprint_id: quote.blueprint_id, yard_scale: v.corp.assembly_yards[0].scale,
        completed_labor: 1, total_labor: 20, material_gaps: [],
        material_orders: [...Array(1000).fill(po), { ...po, in_transit_qty: 4, latest_eta_day: 20 }],
      }];
      dirty(v, 'corp');
      click('[data-subtab=assembly_slipways]');
      assert.match($('.incoming').textContent, /智芯.*在途 4/);
      assert.match($('.receipts summary').textContent, /已齐备材料（1000 项）/);
      assert.equal($('.receipts div').textContent, '');
      assert(document.querySelectorAll('*').length < 1500);
      click('.receipts summary');
      await new Promise((resolve) => setTimeout(resolve, 20));
      assert.match($('.receipts div').textContent, /智芯.*收 2/);
      assert(document.querySelectorAll('*').length < 1500);

      v.corp.blueprints = [];
      dirty(v, 'corp');
      click('[data-domain=ship_studio]');
      click('[data-engine=multi_deck]');
      click('.studio [data-jit]');
      assert.match($('.jit').textContent, /请先点击定型新蓝图/);
      assert($('[data-confirm-jit-build]').disabled);
      click('.jit .exit');
      console.log('4 engines, 8 sizes, 6 expiry keys, QuoteStale, delivery history');
    }
    frame({ type: 'snapshot', rev: rev + 1, view: v, events: ['已回滚至最近验证快照'] });
    assert.notEqual($('.world canvas'), canvas);
  }
  console.log('Commands accepted by Rust', accepted.length, accepted.join(', '));
  assert.deepEqual(errors, []);
  const wrap = document.createElement('div');
  document.body.append(wrap);
  wrap.innerHTML = '<table><tbody></tbody></table>';
  const body = wrap.querySelector('tbody'),
    draw = keyedTable(body, new AbortController().signal);
  const rows = [{ id: 'a' }, { id: 'b' }],
    render = (x) => `<td>${x.id}<input></td>`;
  draw(rows, render);
  const first = body.firstChild,
    input = first.querySelector('input');
  wrap.scrollTop = 87;
  input.focus();
  input.dispatchEvent(new Event('compositionstart', { bubbles: true }));
  input.value = '星穹';
  draw(rows.toReversed(), render);
  input.dispatchEvent(new Event('compositionend', { bubbles: true }));
  assert.equal(input, document.activeElement);
  assert.equal(body.firstChild, first);
  assert.equal(input.value, '星穹');
  input.blur();
  await tick();
  assert.equal(body.lastChild, first);
  assert.equal(wrap.scrollTop, 87);
  assert.equal(input.value, '星穹');
  console.log('stable IME, focus, deferred sort and scroll offset');
} finally {
  app.destroy();
  win.close();
}
