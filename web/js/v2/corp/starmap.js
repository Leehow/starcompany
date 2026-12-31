import { renderBlindBoxStarMapAlertsHtml } from '../../blind_box_ui.js';
import { renderWildFactionsHtml } from '../../ground_wild_ui.js';
import { esc } from '../ui/primitives.js';
import { button, choices, number, fold, fireControl } from '../ui/desk.js';
import { commodity } from '../shared/market_prices.js';

export const mapTabs = [
  ['routes', '商路图'],
  ['mines', '矿权与矿区'],
  ['shipping', '自营商船'],
];
export function starmap(v, sub, sys) {
  const { corp: c, contracts: k } = v;
  const systems = v.galaxy.systems.map((s) => [s.id, s.name]);
  const system = (id) => systems.find(([key]) => key === id)?.[1] || '未识别星系';
  const routes = c.convoys
    .map(
      (r) =>
        `<p>${esc(system(r.from_system_id))} → ${esc(system(r.to_system_id))} · ${esc(r.quantity)}　余 ${r.days_left} 日 ${button('召回', { type: 'cancel_logistics_convoy', convoy_id: r.id })}</p>`,
    )
    .join('');
  if (sub === 'routes')
    return `${renderBlindBoxStarMapAlertsHtml(v)}${renderWildFactionsHtml(v,"corp")}<h3>矿脉分布</h3>${sys?.planets.map((p) => `<p>${esc(p.name)}</p>${p.deposits.map((d) => `<p>${commodity(d.resource_id)} · 余 ${esc(d.remaining_reserve)}</p>`).join('')}`).join('') || '尚未探明矿脉'}
 <p><button data-subtab="mines">查看矿权拍卖</button></p><h3>航运</h3>${routes || '当前没有在途商船'}<p><button data-subtab="shipping">调度商船</button></p>`;
  const mines = k.concessions.filter((m) => m.holder_is_player_corp);
  if (sub === 'mines')
    return `<h2 data-tutorial-target="patent_or_mine">矿权拍卖</h2>${
      k.auctions
        .map(
          (
            a,
          ) => `<article>${commodity(a.resource_id)} · <button data-system="${esc(a.system_id)}">${esc(system(a.system_id))}</button>
 <p>年限 ${a.term_months} 月 · 权利金 ${a.royalty_bp} bp · 履约保证金 ${a.performance_bond} Cr</p>
 <form data-form-id="${esc(a.id)}" class="line" data-submit="bid_concession"><input type="hidden" name="auction_id" value="${esc(a.id)}">${number('首付', 'upfront_bid', a.min_upfront)}${number('承诺产量', 'committed_output', a.suggested_committed_output)}<button>密封投标</button></form></article>`,
        )
        .join('') || '<p>暂无开放拍卖。</p>'
    }
 <h2>自采矿区</h2>${mines.map((m) => fold(system(m.system_id) + ' · ' + m.holder_name, commodity(m.resource_id) + `　上月产出 ${m.last_month_output} · 剩余 ${m.remaining_months} 月 ${button('升级矿场', { type: 'upgrade_concession_infra', concession_id: m.id })}`)).join('') || '<p>尚未取得矿权。</p>'}`;
  return `<h2>航运调度</h2>${routes}
 ${fold('自营安保船队',fireControl(c.id))}
 ${button(c.auto_haul_concessions ? '停用自动回运' : '自动回运矿物', { type: 'set_auto_haul_concessions', enabled: !c.auto_haul_concessions })}
 <form data-submit="dispatch_warehouse_haul" data-form-id="haul" class="line"><label>出发<select name="from_system_id">${choices(systems, sys?.id)}</select></label>
 <label>目的地<select name="to_system_id">${choices(systems, c.hq_system_id)}</select></label>
 <select name="item_id">${choices(v.markets.rows.map((m) => [m.resource_id, resourceName(m.resource_id)]))}</select>
 ${number('数量', 'quantity', '', 1)}<button>派遣货船</button></form>
 ${c.corp_ships.map((sh) => fold(sh.name, esc(sh.location_label) + mines.map((m) => button('派往' + system(m.system_id), { type: 'assign_mining_vessel', ship_id: sh.id, concession_id: m.id })).join(''))).join('')}`;
}
import { getResourceSpec } from '../../resource_icons.js';
const resourceName = (id) => getResourceSpec(id).short;
