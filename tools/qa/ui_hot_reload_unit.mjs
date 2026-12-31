import test from 'node:test';
import assert from 'node:assert/strict';
import { workspace } from '../../web/js/v2/shell/workspace.js';
import {
  captureWargearState,
  restoreWargearState,
  resetWargear,
  setSelectedVanguardWarriorId,
  setSelectedWargearSlot,
  setVanguardDraftSlot,
  getSelectedVanguardWarriorId,
  getVanguardDraftSlots,
} from '../../web/js/vanguard_wargear_ui.js';
import {
  withHmrQuery,
  summarizeChangedFiles,
  saveKernelRestoreState,
  consumeKernelRestoreState,
  startUiHotReload,
} from '../../web/js/v2/runtime/hot_reload.js';

test('workspace capture and restore preserves route, history, camera, and workContext', () => {
  const first = workspace('corp');
  first.navigate({ domain: 'engineering', subtab: 'laws_bench', focus: { kind: 'component', id: 'cmp_1' } });
  first.navigate({ domain: 'ship_studio', subtab: 'blueprints', focus: { kind: 'blueprint', id: 'bp_9' }, lens: 'deck' });
  first.s.viewport.mapCam = { scale: 0.42, tx: -315, ty: 188 };
  first.s.viewport.deckLayer = 2;
  first.s.workContext.blueprintId = 'bp_9';
  first.s.workContext.orderId = 'ord_7';
  first.s.drawer = 'chronicle';

  const snap = first.capture();
  // Mutating original after capture must not corrupt snapshot.
  first.s.viewport.mapCam.scale = 9.99;
  first.s.workContext.orderId = 'mutated';

  const restored = workspace('corp', snap);
  assert.equal(restored.s.domain, 'ship_studio');
  assert.equal(restored.s.subtabByDomain.ship_studio, 'blueprints');
  assert.equal(restored.s.subtabByDomain.engineering, 'laws_bench');
  assert.deepEqual(restored.s.focus, { kind: 'blueprint', id: 'bp_9' });
  assert.equal(restored.s.lens, 'deck');
  assert.equal(restored.s.drawer, 'chronicle');
  assert.deepEqual(restored.s.viewport, { mapCam: { scale: 0.42, tx: -315, ty: 188 }, deckLayer: 2 });
  assert.deepEqual(restored.s.workContext, { blueprintId: 'bp_9', orderId: 'ord_7' });

  restored.travel(-1);
  assert.equal(restored.s.domain, 'engineering');
  assert.deepEqual(restored.s.focus, { kind: 'component', id: 'cmp_1' });
});

test('wargear state survives resetWargear when captured and restored', () => {
  resetWargear();
  const warrior = { id: 'w_apex', slots: [{ slot: 'armor_shell', item_id: 'arm_1' }] };
  setSelectedVanguardWarriorId('w_apex');
  setSelectedWargearSlot('primary_weapon');
  getVanguardDraftSlots(warrior);
  setVanguardDraftSlot('w_apex', 'primary_weapon', 'wpn_plasma_lance');

  const snap = captureWargearState();
  resetWargear();
  assert.equal(getSelectedVanguardWarriorId(), null);

  restoreWargearState(snap);
  assert.equal(getSelectedVanguardWarriorId(), 'w_apex');
  assert.equal(getVanguardDraftSlots(warrior).primary_weapon, 'wpn_plasma_lance');
  resetWargear();
});

test('hot_reload query, file summary, and sessionStorage restore TTL helpers', () => {
  const prevWin = globalThis.window;
  const prevStorage = globalThis.sessionStorage;
  const bag = new Map();
  globalThis.window = { location: { href: 'http://127.0.0.1:8765/?v2room=r1&role=lord' } };
  globalThis.sessionStorage = {
    getItem: (k) => (bag.has(k) ? bag.get(k) : null),
    setItem: (k, v) => bag.set(k, String(v)),
    removeItem: (k) => bag.delete(k),
  };
  try {
    assert.equal(withHmrQuery('css/entry_v2.css', 5), '/css/entry_v2.css?hmr=5');
    assert.equal(withHmrQuery('/css/entry_v2.css?hmr=4&foo=1#top', 9), '/css/entry_v2.css?hmr=9&foo=1#top');
    assert.equal(summarizeChangedFiles(['css/v2/tokens.css']), 'tokens.css');
    assert.equal(
      summarizeChangedFiles(['css/v2/tokens.css', 'js/v2/shell/hud.js', 'js/v2/lord/warroom.js']),
      'tokens.css, hud.js 等 3 项',
    );

    saveKernelRestoreState('room_a', 'lord', { workspace: { domain: 'court' } });
    assert.equal(consumeKernelRestoreState('room_b', 'lord'), null);
    // Consuming wrong room still removed stale entry; re-save and verify exact match consumes once.
    saveKernelRestoreState('room_a', 'lord', { workspace: { domain: 'court' } });
    assert.deepEqual(consumeKernelRestoreState('room_a', 'lord'), { workspace: { domain: 'court' } });
    assert.equal(consumeKernelRestoreState('room_a', 'lord'), null);
  } finally {
    if (prevWin === undefined) delete globalThis.window;
    else globalThis.window = prevWin;
    if (prevStorage === undefined) delete globalThis.sessionStorage;
    else globalThis.sessionStorage = prevStorage;
  }
});

test('startUiHotReload defers JS swaps during drag/pause and handles errors gracefully', async (t) => {
  const prevWin = globalThis.window;
  const prevDoc = globalThis.document;
  const prevES = globalThis.EventSource;

  const winTarget = new EventTarget();
  winTarget.location = { href: 'http://127.0.0.1:8765/' };
  globalThis.window = winTarget;
  globalThis.document = {
    querySelectorAll: () => [],
  };

  let lastEs = null;
  class FakeEventSource extends EventTarget {
    constructor(url) {
      super();
      this.url = url;
      this.closed = false;
      lastEs = this;
    }
    close() {
      this.closed = true;
    }
  }
  globalThis.EventSource = FakeEventSource;
  t.mock.method(globalThis, 'fetch', async () => ({
    ok: true,
    json: async () => ({ enabled: true, boot_id: 'boot-1', gen: 0 }),
  }));

  const ac = new AbortController();
  const jsCalls = [];
  const toasts = [];
  let failNext = false;

  const ctrl = startUiHotReload({
    signal: ac.signal,
    async onJs(ev) {
      jsCalls.push(ev);
      if (failNext) {
        failNext = false;
        return { ok: false, error: 'syntax boom' };
      }
      return { ok: true };
    },
    onToast(msg, kind) {
      toasts.push({ msg, kind });
    },
  });

  t.after(() => {
    ac.abort();
    if (prevWin === undefined) delete globalThis.window;
    else globalThis.window = prevWin;
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
    if (prevES === undefined) delete globalThis.EventSource;
    else globalThis.EventSource = prevES;
  });

  // Wait for initial probe microtasks.
  await new Promise((r) => setTimeout(r, 20));
  assert.ok(lastEs, 'EventSource should connect when ui-status reports enabled');
  assert.equal(lastEs.url, '/api/dev/ui-events');
  assert.equal(ctrl.status().enabled, true);

  // 1. Mid-drag defers JS swap until pointerup.
  winTarget.dispatchEvent(new Event('pointerdown'));
  lastEs.dispatchEvent(
    Object.assign(new Event('reload'), {
      data: JSON.stringify({ gen: 1, kind: 'js', has_js: true, has_css: false, files: ['js/v2/shell/hud.js'] }),
    }),
  );
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(jsCalls.length, 0, 'JS swap must wait while pointer is down');
  assert.equal(ctrl.status().hasPending, true);

  winTarget.dispatchEvent(new Event('pointerup'));
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(jsCalls.length, 1);
  assert.equal(jsCalls[0].gen, 1);
  assert.equal(ctrl.status().hasPending, false);

  // 2. Paused mode coalesces multiple JS updates and flushes once on resume.
  ctrl.pause();
  lastEs.dispatchEvent(
    Object.assign(new Event('reload'), {
      data: JSON.stringify({ gen: 2, kind: 'js', has_js: true, has_css: false, files: ['js/v2/lord/warroom.js'] }),
    }),
  );
  lastEs.dispatchEvent(
    Object.assign(new Event('reload'), {
      data: JSON.stringify({ gen: 3, kind: 'js', has_js: true, has_css: true, files: ['css/v2/tokens.css', 'js/v2/shell/hud.js'] }),
    }),
  );
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(jsCalls.length, 1, 'paused HMR must not swap JS');

  failNext = true;
  ctrl.resume();
  await new Promise((r) => setTimeout(r, 20));
  assert.equal(jsCalls.length, 2);
  assert.equal(jsCalls[1].gen, 3);
  assert.equal(jsCalls[1].has_css, true);
  assert.equal(ctrl.status().lastError, 'syntax boom');
  assert.ok(toasts.some((x) => x.kind === 'err' && x.msg.includes('syntax boom')));
});
