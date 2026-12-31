import { esc } from '../ui/primitives.js';
import { spark } from '../ui/viz.js';
import { keyedTable } from '../ui/keyed_table.js';
import { morphHtml } from '../../dom_morph.js';
import { resourceIconSvg, getResourceSpec } from '../../resource_icons.js';
export const commodityName = (id) => id === 'ai_cores' ? '智芯' : getResourceSpec(id).short || id;
export const commodity = (id) => resourceIconSvg(id, 16) + ' ' + esc(commodityName(id));
const groups = { raw: '原材料', industrial: '工业品', consumer: '民生与奢侈品' };
export function marketPrices(el, signal) {
  morphHtml(
    el,
    '<h2>星区行情</h2><table><thead><tr><th>分类</th><th>品种</th><th>本地 / Cr</th><th>月变 / bp</th><th>近十二期</th><th>供给</th><th>需求</th><th>星际 / Cr</th><th>进口到岸</th><th>出口净价</th></tr></thead><tbody></tbody></table>',
  );
  const update = keyedTable(el.querySelector('tbody'), signal);
  return (v) => {
    const rows = v.markets.rows
      .map((m) => ({ ...m, id: m.resource_id }))
      .sort((a, b) => a.category.localeCompare(b.category) || a.id.localeCompare(b.id));
    update(
      rows,
      (
        m,
      ) => `<td>${esc(groups[m.category] || '物资')}</td><td>${commodity(m.id)}</td><td>${m.domestic_price}</td><td>${m.domestic_change_bp}</td>
     <td>${spark(v.history_series?.commodities?.[m.id])}</td><td>${m.domestic_supply}</td><td>${m.domestic_demand}</td>
     <td>${v.markets.interstellar_market_open ? m.international_price : '未开市'}</td><td>${m.import_embargo ? '禁运' : (m.corp_landed_import_price ?? '—')}</td><td>${m.export_embargo ? '禁运' : (m.corp_net_export_price ?? '—')}</td>`,
    );
  };
}
