import { morphHtml } from '../../dom_morph.js';
import { esc } from '../ui/primitives.js';
export const workflow = [
  ['部件', 'engineering', 'laws_bench', 'componentId'],
  ['试车', 'engineering', 'laws_bench', 'componentId'],
  ['蓝图', 'ship_studio', 'blueprints', 'blueprintId'],
  ['路演 / 报价', 'contracts', 'orders', 'blueprintId'],
  ['备料', 'production', 'component_workshops', 'orderId'],
  ['排产', 'production', 'assembly_slipways', 'orderId'],
  ['交付', 'production', 'delivery', 'opId'],
  ['维保', 'contracts', 'service', 'shipId'],
];
export function bottomBar(el, s, role, v) {
  const paths =
    role === 'corp'
      ? workflow
          .map(
            ([name, , , field], i) =>
              `<button data-path="${i}" title="${esc(s.workContext[field])}" aria-pressed="${workflow[i][1] === s.domain && workflow[i][2] === s.subtabByDomain[s.domain] && (i > 1 || (i === 0) === (s.lens === 'component'))}">${name}</button>`,
          )
          .join('<small>›</small>')
      : `<button data-action="capital">⌖ 首都</button><button data-domain="territory" data-sub="planets">行星总表</button><small>${esc(s.focus?.id)}</small>`;
  morphHtml(
    el,
    `<button data-action="prev" ${s.historyIdx <= 0 ? 'disabled' : ''}>←</button>
    <button data-action="next" ${s.historyIdx >= s.history.length - 1 ? 'disabled' : ''}>→</button>${paths}
    <span></span><b class="danger">${esc(v.game_over_reason)}</b>
    <button data-action="tutorial">教学</button><button data-action="chronicle">编年</button>`,
  );
}
