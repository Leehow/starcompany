import test from 'node:test';
import assert from 'node:assert/strict';
import { SeatStore } from '../../web/js/v2/runtime/store.js';
import { createCommands } from '../../web/js/v2/runtime/commands.js';
import { createScheduler } from '../../web/js/v2/runtime/scheduler.js';
import { workspace, isEditableTarget } from '../../web/js/v2/shell/workspace.js';
import { fromTab } from '../../web/js/v2/shell/tutorial_bridge.js';
import { cancelWork } from '../../web/js/v2/shell/outliner.js';

function setup(room = 'A') {
  const store = new SeatStore();
  const scope = store.reset(room, 'lord');
  const view = { room_id: room, seat: { kind: 'lord' }, day: 0, date: 'start', history_series: {} };
  store.consume(scope, { type: 'snapshot', rev: 1, view, clock: { paused: false, effective_speed: 5 } });
  return store;
}

test('10,000 ordered patches match reference, including events between renders', () => {
  const store = setup();
  const historyVersion = store.version('history_series');
  let expected = structuredClone(store.view);
  const events = [],
    wire = [],
    receipts = [];
  const commands = createCommands(
    store,
    (frame) => {
      wire.push(frame);
      return true;
    },
    assert.fail,
  );
  for (let day = 1; day <= 10000; day++) {
    const key = ['hud_pulse', 'fiscal', 'corp', 'governance'][day % 4];
    const sections = { [key]: { id: 'same', projection: day } };
    const m = {
      type: 'patch',
      base_rev: day,
      to_rev: day + 1,
      sections,
      dirty_sections: [key, 'clock'],
      day,
      date: String(day),
      view_hash: 'h' + day,
      events: [day],
      clock: store.clock,
    };
    expected = { ...expected, ...sections, day, date: m.date, view_hash: m.view_hash };
    assert.ok(store.consume(store.scope, m, (e) => events.push(e)));
    commands.submit({ type: 'test' }, (r) => receipts.push(r.nonce));
    commands.ack({ nonce: wire.at(-1).nonce, ok: true });
  }
  assert.deepEqual(store.view, expected);
  assert.deepEqual(
    receipts,
    wire.map((m) => m.nonce),
  );
  assert.deepEqual(
    events,
    Array.from({ length: 10000 }, (_, i) => i + 1),
  );
  assert.equal(store.version('history_series'), historyVersion);
  assert.equal(
    store.consume(store.scope, { type: 'patch', base_rev: 9, to_rev: 10, sections: { corp: null } }),
    false,
  );
  assert.deepEqual(store.view, expected);
  commands.dispose();
});

test('in-flight preview with the same entity in a new room cannot overwrite or resubmit', async (t) => {
  const store = setup(),
    old = store.scope,
    wire = [],
    warnings = [];
  const cmds = createCommands(
    store,
    (m) => {
      wire.push(m);
      return true;
    },
    (e) => warnings.push(e),
  );
  assert.equal(cmds.state, 'idle');
  cmds.submit({ type: 'test' }, assert.fail);
  assert.equal(cmds.state, 'pending');
  let deliver;
  t.mock.method(globalThis, 'fetch', async () => ({
    ok: true,
    json: () => new Promise((resolve) => (deliver = resolve)),
  }));
  const res = await cmds.request('/api/v2/ship_refit.preview', {}, 'ship/42');
  const delayed = res.json();
  const quote = cmds.begin('order.quote');
  assert.ok(cmds.fresh(quote));
  store.bump('corp');
  cmds.invalidate();
  assert.ok(quote.controller.signal.aborted);
  const a = cmds.begin('ship_deck.preview'),
    b = cmds.begin('ship_deck.preview');
  assert.ok(!cmds.fresh(a) && cmds.fresh(b) && b.draftRev > a.draftRev);
  cmds.dispose();
  store.reset('B', 'lord');
  deliver({ id: '42' });
  await assert.rejects(delayed, { name: 'AbortError' });
  assert.equal(cmds.state, 'unknown');
  assert.equal(warnings.length, 1);
  assert.equal(wire.length, 1);
  assert.equal(store.consume(old, { type: 'snapshot', view: { room_id: 'A' } }), false);
  assert.equal(store.view, null);
});

test('independent consumers flush the trailing update while rAF is suspended', async (t) => {
  const store = setup();
  const saved = ['document', 'requestAnimationFrame', 'cancelAnimationFrame'];
  for (const key of saved) assert.equal(globalThis[key], undefined);
  globalThis.document = new EventTarget();
  globalThis.requestAnimationFrame = () => 1;
  globalThis.cancelAnimationFrame = () => {};
  const scheduler = createScheduler(store);
  t.after(() => {
    scheduler.dispose();
    for (const k of saved) delete globalThis[k];
  });
  const seen = [],
    other = [];
  let visible = false;
  scheduler.register(['hud_pulse'], () => seen.push(store.version('hud_pulse')));
  scheduler.register(
    ['fiscal'],
    () => other.push(store.version('fiscal')),
    1,
    () => visible,
  );
  scheduler.resume();
  store.bump('hud_pulse');
  scheduler.notifyChanged();
  store.bump('hud_pulse');
  store.bump('fiscal');
  store.clock.paused = true;
  await new Promise((resolve) => setTimeout(resolve, 145));
  assert.deepEqual(seen, [0, 2]);
  assert.deepEqual(other, []);
  visible = true;
  document.dispatchEvent(new Event('visibilitychange'));
  assert.deepEqual(other, [1]);
  assert.deepEqual(seen, [0, 2]);
});

test('typed object history, tutorial aliases and fair cancellation routing', () => {
  const { s, navigate, travel } = workspace('lord');
  const planet = { domain: 'territory', subtab: 'map', focus: { kind: 'planet', id: '1' }, lens: 'rule' };
  navigate(planet);
  navigate({ domain: 'warroom', subtab: 'fleet', focus: { kind: 'ship', id: '1' } });
  travel(-1);
  assert.equal(s.lens, 'rule');
  assert.deepEqual(s.focus, planet.focus);
  travel(1);
  assert.equal(s.subtabByDomain.warroom, 'fleet');
  assert.equal(fromTab('corp', 'rd_design', 'blueprints').domain, 'ship_studio');
  assert.equal(fromTab('lord', 'society').domain, 'doctrine');
  assert.ok(isEditableTarget({ closest: (s) => s.includes('contenteditable') }));
  assert.deepEqual(cancelWork({ cancel_command: 'cancel_system_claim', target_id: 'system', job_id: 'job' }), {
    type: 'cancel_system_claim',
    system_id: 'system',
  });
});

test('speed and pause compose pending seat votes, then yield to the authoritative clock', () => {
  const store = setup();
  const wire = [];
  const send = (m) => !!wire.push(m);
  const echo = (speed, paused) => store.consume(store.scope, {
    type: 'clock_state', clock: { paused: true, lord_want_speed: speed, lord_want_paused: paused },
  });
  echo(1, true);
  store.vote(send, 5);
  store.vote(send);
  echo(5, true);
  assert.equal(store.clockIntent.desiredPaused, false);
  store.vote(send, 3);
  echo(5, false);
  store.vote(send);
  assert.deepEqual(wire.map(({speed, paused}) => [speed, paused]), [[5,true],[5,false],[3,false],[3,true]]);
  echo(3, true);
  assert.equal(store.clockIntent, null);
  echo(1, true);
  store.vote(send);
  assert.equal(wire.at(-1).speed, 1);
  store.reset('roomB', 'corp');
  assert.equal(store.clockIntent, null);
  assert.equal(store.vote(() => false, 2), false);
  assert.equal(store.clockIntent, null);
});
