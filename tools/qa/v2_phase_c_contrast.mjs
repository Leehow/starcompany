// QA only. Read the shipping stylesheets, including layer order and alpha stops.
// jsdom cannot rasterize artwork or natively resolve nested layers and var().
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
import { chip } from '../../web/js/v2/ui/primitives.js';
import { button } from '../../web/js/v2/ui/desk.js';
const require = createRequire(import.meta.url);
const { JSDOM } = require('jsdom'),
  { bundle } = require('lightningcss'),
  postcss = require('postcss');
const result = bundle({ filename: 'web/css/entry_v2.css', targets: { chrome: 105 << 16 } });
assert.deepEqual(result.warnings, []);
const sheet = postcss.parse(result.code.toString());
const layers = sheet.nodes.filter((r) => r.name === 'layer' && r.nodes);
const rgb = (raw) => {
  if (raw.startsWith('#'))
    return raw
      .slice(1)
      .match(/../g)
      .map((x) => parseInt(x, 16));
  assert.match(raw, /^rgb/);
  return raw
    .match(/[\d.]+/g)
    .map(Number)
    .slice(0, 3);
};
function over(top, bottom) {
  const a = (top[3] ?? 255) / 255;
  return bottom.map((x, i) => a * top[i] + (1 - a) * x);
}
function luminance(c) {
  return c.slice(0, 3).reduce((l, ch, i) => {
    const n = ch / 255;
    return l + [0.2126, 0.7152, 0.0722][i] * (n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4);
  }, 0);
}
function ratio(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (x + 0.05) / (y + 0.05);
}
for (const role of ['lord', 'corp']) {
  const { window } = new JSDOM(`<html data-role="${role}"><head></head><body class="sc-v2-root">
    <div class="bridge"><div class="command">${chip({ id: 'x', tone: 'neutral', label: '国库', value_text: '123', explain_ref: { kind: 'kpi', id: 'x' } }, null)}</div>
    <div class="desk"><article>${button('确认', { type: 'test' })}<small>数据</small>
    <div class="studio"><button data-save>定型</button></div><div class="facts"><span><b>指标</b></span></div>
    <div class="v2-bar"><div></div></div><div class="v2-pill">标记</div>
    <span class="danger">⚠</span><span class="good">✓</span><span class="warn">▲</span></article></div>
    </div></body></html>`);
  const doc = window.document;
  const tokens = {};
  for (const layer of layers.filter((r) => ['tokens', 'themes'].includes(r.params))) {
    for (const rule of layer.nodes)
      if (rule.selector && doc.body.matches(rule.selector))
        for (const { prop, value } of rule.nodes) tokens[prop] = value;
  }
  const resolve = (css) =>
    css.replace(/var\((--[\w-]+)\)/g, (raw, name) => (tokens[name] ? resolve(tokens[name]) : raw));
  const style = doc.createElement('style');
  style.textContent = resolve(
    layers.flatMap((l) => l.nodes.filter((r) => r.type === 'rule').map((r) => r.toString())).join('\n'),
  );
  doc.head.append(style);
  const get = (q) => window.getComputedStyle(doc.querySelector(q));
  const ink = (q) => rgb(get(q).color);
  const bg = (q) => rgb(get(q).backgroundColor);
  const surfaces = ['base', 'panel', 'raised', 'high'].map((n) => rgb(tokens['--' + n]));
  const texture = [...tokens['--texture'].matchAll(/#[\da-f]{8}/gi)].map((m) => rgb(m[0]));
  assert.ok(texture.length);
  surfaces.push(texture.reduce((base, t) => over(t, base), surfaces[0]));
  const body = ink('body'),
    muted = ink('article small'),
    accent = ink('.facts b');
  const border = rgb(get('article > button').borderTopColor);
  assert.deepEqual(border, rgb(tokens['--edge']));
  assert.deepEqual(body, rgb(tokens['--text']));
  assert.deepEqual(muted, rgb(tokens['--muted']));
  assert.deepEqual(accent, rgb(tokens['--accent']));
  assert.deepEqual(bg('article > button'), surfaces[2]);
  assert.deepEqual(bg('.v2-pill'), surfaces[3]);
  assert.deepEqual(bg('.studio [data-save]'), accent);
  const worst = (inks) => Math.min(...surfaces.flatMap((s) => inks.map((i) => ratio(i, s))));
  const scores = {
    body: worst([body, muted, accent, ink('.danger'), ink('.good'), ink('.warn')]),
    primary: ratio(ink('[data-save]'), bg('[data-save]')),
    border: worst([border]),
    data: worst([bg('.v2-bar > div'), accent, ...['--red', '--green', '--amber'].map((x) => rgb(tokens[x]))]),
  };
  console.log(role, Object.fromEntries(Object.entries(scores).map(([k, v]) => [k, v.toFixed(2)])));
  assert.ok(scores.body >= 4.5 && scores.primary >= 4.5 && scores.border >= 3 && scores.data >= 3);
  window.close();
}
