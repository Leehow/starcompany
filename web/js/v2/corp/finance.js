import { credits, esc, why } from '../ui/primitives.js';
import { spark, gauge } from '../ui/viz.js';
import { art, choices, number, facts, button, fold } from '../ui/desk.js';
export const financeTabs = [
  ['filings', '损益'],
  ['bank', '银行'],
  ['exchange', '证券'],
  ['charter', '宪章'],
  ['supply', '实业与舰城'],
  ['prices', '行情'],
];
export function city(sh) {
  const sc = sh.space_city;
  if (!sc) return '';
  const id = esc(sh.id);
  return fold(
    sh.name + ' · ' + sc.city_tier_label_zh,
    facts([
      ['人口', sc.total_persons],
      ['商街租金', sc.promenade_monthly_income],
      ['补给天数', sc.supply_days_left],
      ['随舰制件', sc.monthly_components_fabricated],
    ]) +
      `<form class="line" data-form-id="city-${id}" data-submit="configure_ship_space_city"><input type="hidden" name="ship_id" value="${id}">
 <select name="resupply_policy">${choices(
   [
     ['standard', '标准'],
     ['expedition_max', '远征'],
     ['minimal', '轻载'],
     ['hold_purchase', '暂停外购'],
     ['emergency_cargo_draw', '应急调用'],
   ],
   sc.resupply_policy,
 )}</select>
 ${number('舱租 / bp', 'promenade_rent_bp', sc.promenade_rent_bp, 0, 5000)}
 <select name="onboard_factory_mode">${choices(
   [
     ['auto', '按需'],
     ['overdrive', '加速'],
     ['conservation', '节约'],
     ['standby', '待命'],
   ],
   sc.onboard_factory_mode,
 )}</select><button>签发舰城章程</button></form>
 ${
   sc.component_workshop_cells
     ? `<form class="line" data-submit="configure_shipboard_workshop"><input type="hidden" name="ship_id" value="${id}"><select name="target_component_kind">${choices(
         [
           ['auto', '均衡排产'],
           ['propulsion_kit', '推进组件'],
         ],
         sc.workshop_target_component,
       )}</select>
 <label><input type="checkbox" name="enabled" ${sc.workshop_enabled ? 'checked' : ''}>开工</label><button>配置随舰车间</button></form>`
     : ''
 }`,
  );
}
export function corpFinance(v, sub) {
  const c = v.corp;
  if (sub === 'supply')
    return `<h2>自营舰城</h2>${c.corp_ships.map(city).join('') || '<p>尚无自营舰船。</p>'}<h2>国内实业</h2>
 ${v.markets.domestic_firms
   .map((f) =>
     fold(
       f.planet_name + ' · ' + f.name + '　' + f.status,
       facts([
         ['估值', f.valuation],
         ['净利', f.net_profit],
         ['当前持股 / bp', f.player_corp_bp],
         ['股息', f.dividend_paid],
       ]) +
         `<form data-form-id="${esc(f.firm_id)}" class="line" data-submit="invest_in_domestic_firm"><input type="hidden" name="firm_id" value="${esc(f.firm_id)}">${number('认购 / bp', 'buy_stake_bp', '', 1000, 10000)}
 <label><input type="checkbox" name="offer_lift_veto">协商解除保护</label><button>递交收购要约</button>${button(f.supply_contract_player_corp ? '解除供货' : '签订供货', { type: 'toggle_firm_supply_contract', firm_id: f.firm_id, enabled: !f.supply_contract_player_corp })}</form>`,
     ),
   )
   .join('')}`;
  const h = v.history_series.filings,
    k = v.hud_pulse.kpis.find((k) => k.id === 'cash');
  return (
    art('corp_exchange', '董事会月报', c.name + '　/　' + v.date) +
    `<div class="pair"><article><h3>现金安全垫 ${why({ kind: 'metric', id: 'c_safe' }, '现金安全垫')}</h3>
 <h2>${esc(k?.value_text)}　<small>准备金 ${esc(k?.delta_text)}</small></h2>${gauge(k?.gauge)}
 ${facts([
   ['应付分红', c.dividend_payable],
   ['应付工资', c.wages_payable],
   ['逾期', c.bank_overdue],
   ['托管', c.receivership_active ? '重整中' : '自主经营'],
 ])}</article>
 <article><h3>八期轨迹 · 月结</h3>${[
   ['revenue', '营业收入'],
   ['gross_profit', '毛利'],
   ['sla', '维保净利'],
 ]
   .map(
     ([key, label]) =>
       `<p class="line">${label} ${spark(h?.[key])} ${credits(h?.[key]?.points?.at(-1)?.[1])}</p>`,
   )
   .join('')}
 <form data-submit="set_corp_doctrine" class="line"><select name="doctrine">${choices(
   [
     ['vertical_titan', '纵向整合'],
     ['skunk_works', '尖端研制'],
     ['defense_prime', '国防主承包'],
     ['patent_syndicate', '专利联盟'],
     ['free_trader', '自由贸易'],
   ],
   c.doctrine,
 )}</select><button>确立经营信条</button></form></article></div>
 <h3>损益明细 · Cr</h3><table><thead><tr>${['月', '收入', '料工成本', '薪资营运', '研发', '税款', '皇室分成', '毛利', '期末现金'].map((t) => `<th>${t}</th>`).join('')}</tr></thead><tbody>
 ${c.recent_filings
   .slice(-8)
   .map(
     (f) =>
       `<tr>${[f.month, f.revenue, f.cogs, f.wages_and_opex, f.rd_expense, f.tax_paid, f.profit_share_paid, f.gross_profit, f.cash_closing].map((n) => `<td>${esc(n ?? '—')}</td>`).join('')}</tr>`,
   )
   .join('')}</tbody></table>`
  );
}
