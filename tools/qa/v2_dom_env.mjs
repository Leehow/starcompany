import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { initV2App } from '../../web/js/v2_client.js';
const { JSDOM } = createRequire(import.meta.url)('jsdom');
const fixture = './target/release/examples/phase_b_qa_views';
const run = (args, input) =>
  JSON.parse(execFileSync(fixture, args, { encoding: 'utf8', input, maxBuffer: 8000000 }));
const { views, layouts, quote, refit } = run([]);
const { window: win } = new JSDOM('<body class="sc-v2-root"><div id="app"></div></body>', {
  url: 'http://localhost/',
  pretendToBeVisual: true,
});
const errors = [];
win.addEventListener('error', (e) => {
  errors.push(e.error);
});
for (const k of [
  'window',
  'document',
  'DOMParser',
  'location',
  'localStorage',
  'AbortController',
  'Node',
  'HTMLSelectElement',
  'Event',
  'HTMLElement',
  'HTMLInputElement',
  'HTMLTextAreaElement',
  'SVGElement',
  'Element',
  'Image',
  'FormData',
  'getComputedStyle',
  'requestAnimationFrame',
  'cancelAnimationFrame',
])
  globalThis[k] = win[k];
globalThis.CSS = { escape: (s) => s };
const noop = () => {};
win.scrollTo = noop;
win.matchMedia = () => ({ matches: false });
win.HTMLElement.prototype.scrollIntoView = noop;
globalThis.Path2D = class {
  constructor() {
    return new Proxy({}, { get: () => noop });
  }
};
const ctx = new Proxy(
  {
    measureText: (t) => ({ width: t.length * 7 }),
    createRadialGradient: () => ({ addColorStop: noop }),
    createLinearGradient: () => ({ addColorStop: noop }),
  },
  { get: (t, k) => t[k] || noop },
);
const canvases = new Set();
win.HTMLCanvasElement.prototype.getContext = function (kind) {
  if (this.matches('.world canvas')) canvases.add(this);
  return kind === '2d' ? ctx : null;
};
const tick = () => new Promise((r) => setImmediate(r));
const sent = [];
let socket;
globalThis.WebSocket = class {
  static OPEN = 1;
  readyState = 1;
  constructor() {
    socket = this;
  }
  close() {}
  send(raw) {
    sent.push(JSON.parse(raw));
  }
};
globalThis.fetch = async (url, opt) => {
  const body = JSON.parse(opt?.body || '{}');
  const record = layouts.find((l) => l.deck.layout.chassis === body.chassis);
  const data = url.endsWith('order.quote')
    ? quote
    : url.endsWith('ship_refit.preview')
      ? refit
      : url.endsWith('ship_layout.preview')
        ? record.mac
        : url.endsWith('ship_deck.preview')
          ? record.deck
          : { rooms: [] };
  return { ok: true, json: async () => structuredClone(data) };
};
const $ = (q) => document.querySelector(q);
const click = (q) => {
  const el = $(q);
  assert(el, 'missing ' + q);
  assert(!el.disabled, 'disabled ' + q);
  el.click();
  if (errors.length) throw errors[0];
};
const app = initV2App($('#app'));
// The persistent kernel installs its hot reload listener before importing the shell.
for (let i = 0; !$('.port') && i < 500; i++) await new Promise((resolve) => setTimeout(resolve, 10));
assert.ok($('.port'), document.body.textContent.slice(0, 400));
const frame = (m) => socket.onmessage({ data: JSON.stringify(m) });
const snap = (v) =>
  frame({
    type: 'snapshot',
    rev: 1,
    view: v,
    day: v.day,
    date: v.date,
    clock: { paused: true, effective_speed: 1 },
  });
export { app, win, views, layouts, quote, refit, run, tick, frame, sent, snap, $, click, canvases, errors };
