import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createCommands } from '../../web/js/v2/runtime/commands.js';
import { SeatStore } from '../../web/js/v2/runtime/store.js';
import { previewLane } from '../../web/js/v2/shared/ship_preview.js';
import { engines, studioColumns } from '../../web/js/v2/shared/ship_studio_shell.js';
import { gauge, spark } from '../../web/js/v2/ui/viz.js';
import { workspace } from '../../web/js/v2/shell/workspace.js';

function setup() {
  const store = new SeatStore(),
    scope = store.reset('A', 'corp'),
    sent = [];
  store.consume(scope, { type: 'snapshot', rev: 1, view: { room_id: 'A', seat: { kind: 'corp' }, day: 1 } });
  const commands = createCommands(
    store,
    (m) => {
      sent.push(m);
      return true;
    },
    () => {},
  );
  const controller = new AbortController();
  return { commands, store, sent, signal: controller.signal, auth: { scope, roomId: 'A' } };
}
test('Every native V2 module imports without a DOM, static styles or business modals', async () => {
  const root = new URL('../../web/js/v2/', import.meta.url);
  const files = fs.readdirSync(root, { recursive: true }).filter((f) => f.endsWith('.js'));
  for (const path of files) {
    const url = new URL(path, root);
    await import(url.href);
    const src = fs.readFileSync(url, 'utf8');
    assert.doesNotMatch(src, /\bstyle\s*=\s*["'](?!-\-|width:\$\{)|\.showModal\s*\(/, path);
    assert.doesNotMatch(src, /<img\b(?![^>]*decoding="sync")/, path);
    if (path.includes('shared/ship_'))
      assert.ok(src.split('\n').length < (path.endsWith('_shell.js') ? 300 : 600), path);
  }
  console.log('ESM modules', files.length);
});
test('Old drafts and old room epochs never commit, even when fetch ignores abort', async (t) => {
  const replies = [];
  t.mock.method(globalThis, 'fetch', async (path, options) => ({
    ok: true,
    json: () => new Promise((done) => replies.push({ done, signal: options.signal })),
  }));
  const accepted = [];
  for (const endpoint of ['ship_deck.preview', 'ship_layout.preview', 'ship_refit.preview']) {
    const e = setup(),
      lane = previewLane(e, endpoint, '42', () => {});
    const run = () => lane.run({}, (v) => accepted.push(v.rev));
    const prior = run(),
      current = run();
    await new Promise((r) => setImmediate(r));
    assert.ok(replies[0].signal.aborted);
    replies[1].done({ rev: 2 });
    await current;
    replies[0].done({ rev: 1 });
    await prior;
    assert.equal(lane.result.rev, 2);
    const oldRoom = run();
    await new Promise((r) => setImmediate(r));
    e.store.reset('B', 'corp');
    replies[2].done({ rev: 3 });
    await oldRoom;
    assert.equal(lane.result, null);
    e.commands.dispose();
    replies.length = 0;
  }
  assert.deepEqual(accepted, [2, 2, 2]);
});
test('Pricing tickets are consumed by the correct sections even without a scheduled paint', () => {
  for (const [channel, keys] of [
    ['order.quote', ['month', 'markets', 'corp', 'lua_revision']],
    ['offer', ['day', 'fiscal']],
  ]) {
    for (const key of keys) {
      const { store, commands } = setup();
      const ticket = commands.begin(channel);
      store.consume(
        store.scope,
        key === 'lua_revision'
          ? { type: 'lua_reloaded' }
          : { type: 'patch', base_rev: 1, to_rev: 2, day: key === 'day' ? 2 : 1, sections: { [key]: 2 } },
      );
      commands.invalidate();
      assert.equal(commands.fresh(ticket), false);
      assert.equal(ticket.controller.signal.aborted, true);
    }
  }
});
test('No blind resend after a lost build ACK', () => {
  const { commands, sent, store } = setup();
  commands.submit({ type: 'start_ship_build', expected_quote_hash: 'fixture' });
  commands.dispose();
  store.reset('A', 'corp');
  commands.ack({ nonce: sent[0].nonce, ok: true });
  assert.equal(commands.state, 'unknown');
  assert.equal(sent.length, 1);
});
test('Four independent engines, 1600 breakpoint, folded studio, no imaginary charts', () => {
  assert.deepEqual(Object.keys(engines), ['multi_deck', 'macro_block', 'refit', 'legacy']);
  assert.equal(new Set(Object.values(engines)).size, 4);
  assert.deepEqual([1280, 1599, 1600, 1920, 2560].map(studioColumns), [2, 2, 3, 3, 3]);
  for (const role of ['lord', 'corp']) {
    const { s, navigate } = workspace(role);
    navigate({ domain: role === 'lord' ? 'warroom' : 'ship_studio', subtab: 'refit' });
    assert.ok(s.rightCollapsed);
    navigate({ domain: 'finance' });
    assert.ok(!s.rightCollapsed);
  }
  for (const availability of [undefined, 'pending', 'denied']) {
    assert.equal(
      spark({
        availability,
        points: [
          [1, 10],
          [2, 20],
        ],
      }),
      '',
    );
    assert.equal(gauge({ availability }), '');
  }
});

test('ordinary clock patches and material check dates keep JIT live until a quote input changes', () => {
  const { store, commands } = setup();
  function patch(day, cash = 1000) {
    const job = { id: 'j', material_gaps: [{ resource_id: 'alloys', gap_qty: 1, last_checked_day: day }] };
    store.consume(store.scope, { type: 'patch', base_rev: store.rev, to_rev: store.rev + 1,
      day, sections: { day, month: 0, corp: { cash, shipyard_jobs: [job] } } });
    commands.invalidate();
  }
  patch(1);
  const ticket = commands.begin('order.quote');
  patch(2);
  patch(3);
  assert.ok(commands.fresh(ticket));
  patch(4, 500);
  assert.ok(ticket.controller.signal.aborted);
  commands.dispose();
});
