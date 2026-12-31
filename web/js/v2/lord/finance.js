import { esc, why } from '../ui/primitives.js';
import { bar } from '../ui/viz.js';
import { number, choices, fold } from '../ui/desk.js';
import { commodity } from '../shared/market_prices.js';
import { population } from '../shared/finance_hall.js';
export const financeTabs = [
  ['fiscal', '国库与税关'],
  ['population', '人口民生'],
  ['bank', '银行'],
  ['exchange', '证券'],
  ['charter', '宪章'],
  ['prices', '行情'],
];
export function lordFinance(v, sub) {
  if (sub === 'population') return population(v);
  const f = v.fiscal;
  const cash = [
    ['税收', f.last_monthly_tax_revenue],
    ['关税', f.last_monthly_tariff_revenue],
    ['支出', f.last_monthly_expense],
  ];
  return `<h2>皇家国库　${esc(f.treasury)} Cr ${why({ kind: 'metric', id: 'cash_flow' }, '月度收支')}</h2>
 <div class="pair"><article><h3>上月收支 · Cr</h3>${
   v.month && cash.every(([, n]) => n != null)
     ? cash
         .map(
           ([label, n]) =>
             `<div class="cash-leg"><span>${label}　${esc(n)}</span>${bar(
               n,
               cash.map(([, n]) => n),
             )}</div>`,
         )
         .join('')
     : '待首次月结'
 }</article>
 <article><h3>帝国常税</h3>
 <form class="line" data-submit="set_poll_tax_tier"><select name="tier">${choices(
   [
     ['very_low', '极低'],
     ['low', '低'],
     ['medium', '中'],
     ['high', '高'],
     ['very_high', '极高'],
   ],
   f.poll_tax_tier,
 )}</select><button>调整人头税</button></form>
 <form class="line" data-tutorial-target="fiscal_and_concession" data-submit="set_city_consumption_tax">${number('消费税 / bp', 'tax_bp', f.city_consumption_tax_bp)}<button>调整消费税</button></form>
 <form class="line" data-submit="set_corp_tax_rate">${number('巨企税 / bp', 'new_tax_bp', v.charter.corp_tax_bp)}<button>调整巨企税</button></form></article></div>
 <h3>行业税率 · 基点</h3><div class="sector-taxes">${v.galaxy.sector_catalog.map((r) => `<form data-submit="set_sector_tax"><input type="hidden" name="sector" value="${esc(r.sector)}">${number(r.name, 'tax_bp', f.sector_tax_bp[r.sector] ?? r.default_tax_bp)}<button>核定</button></form>`).join('')}</div>
 ${fold(
   '海关税则 · 基点',
   f.tariffs
     .map(
       (
         t,
       ) => `<form class="line" data-form-id="${esc(t.resource_id)}" data-submit="set_commodity_tariff_fine">${commodity(t.resource_id)}<input type="hidden" name="resource_id" value="${esc(t.resource_id)}">
 ${['import', 'export'].map((side, i) => number(i ? '出口' : '进口', side + '_bp', t[side + '_bp'], -10000) + `<label><input type="checkbox" name="${side}_embargo" ${t[side + '_embargo'] ? 'checked' : ''}>禁运</label>`).join('')}<button>颁布税则</button></form>`,
     )
     .join(''),
 )}`;
}
