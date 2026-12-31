import { spark, gauge } from './viz.js';

// HUD precision for large balances, up to three fractional digits for individual entries.
export function credits(milli) {
  if (milli == null) return '待月结';
  const value = Math.abs(milli);
  const [scale, suffix] = value >= 1e11 ? [1e11, '亿'] : value >= 1e7 ? [1e7, '万'] : [1000, ''];
  const amount = suffix ? (Math.trunc(value / (scale / 100)) / 100).toFixed(2) : value / scale;
  return `${milli < 0 ? '-' : ''}${amount}${suffix} Cr`;
}

export const esc = (v) =>
  String(v ?? '').replace(
    /[&<>"']/g,
    (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch],
  );
export const tabs = (entries, current, key) =>
  entries
    .map(
      ([id, label]) =>
        `<button data-${key}="${esc(id)}" aria-pressed="${id === current}">${esc(label)}</button>`,
    )
    .join('');
export const why = (ref, label) =>
  `<button class="why" data-explain="${esc(ref.kind)}" data-id="${esc(ref.id)}" aria-label="解释${esc(label)}">?</button>`;
export function chip(k, history) {
  const info = [k.label, k.value_text, k.id === 'cash' ? '安全垫' : '', k.delta_text].join(' ');
  return `<div class="kpi ${esc(k.tone)}" data-morph-key="${esc(k.id)}">
    <button data-kpi="${esc(k.id)}" data-tip="${esc(info)}"><small>${k.tone === 'neutral' ? '' : '▲ '}${esc(k.label)}</small>
    <b>${esc(k.value_text)}</b><span>${k.id === 'cash' ? '垫 ' : ''}${esc(k.delta_text)}</span>${gauge(k.gauge)}${spark(history?.kpis?.[k.id])}</button>
    ${why(k.explain_ref, k.label)}</div>`;
}
