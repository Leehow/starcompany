import { morphHtml } from '../../dom_morph.js';
import { renderLordIdeologyTabHtml } from '../../lord_society_ui.js';
import { esc, why } from '../ui/primitives.js';
import { keyedTable } from '../ui/keyed_table.js';
import { art } from '../ui/desk.js';

export const doctrineTabs = [
  ['ideology', '四层主体思想与政令'],
  ['academy', '社科院调研与试点'],
  ['horizon', '皇家商议厅与文明飞升'],
];
export function doctrine(el, { signal }, ctx) {
  morphHtml(
    el,
    `<div class="archive"></div><div class="doctrine-stage"></div><div data-chamber></div>
    <details class="v2-fold" data-fold-key="radar"><summary>文明愿景与行为观测</summary>
    <table><thead><tr><th>响应轴</th><th>愿景 / bp</th><th>实测 / bp</th><th>观测条件</th></tr></thead><tbody></tbody></table></details>`,
  );
  const $ = (q) => el.querySelector(q);
  const rows = keyedTable($('tbody'), signal);
  const u = ctx.uiState;
  return (v, sub) => {
    const s = v.society;
    morphHtml($('.archive'), art('lord_doctrine', s.emergent_regime_zh, s.sovereign_grand_title_zh));
    const axes = s.engineering?.observable_behavior_radar || [];
    $('details[data-fold-key=radar]').hidden = !axes.length;
    rows(
      axes.map((a) => ({ ...a, id: a.axis_id })),
      (a) => `<td>${esc(a.label_zh)} ${why({ kind: 'doctrine', id: a.id }, a.label_zh)}</td>
      <td>${a.ideal_bp}</td><td>${a.measured_bp ?? '未测'}</td><td>${esc(a.condition_summary_zh)}</td>`,
    );
    morphHtml($('.doctrine-stage'), renderLordIdeologyTabHtml(v, u, ctx, sub));
  };
}
