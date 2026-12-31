import { morphHtml } from '../../dom_morph.js';
import { art, button, number } from '../ui/desk.js';
import { esc, why } from '../ui/primitives.js';

function bank(b) {
  if (!b) return '<p>暂无银行业务</p>';
  const lines = [
    ['可借额度', b.available],
    ['年利率 / bp', b.annual_bp],
    ['存款', b.deposit],
    ['本金', b.principal],
    ['今日结清', b.payoff],
    ['逾期', b.overdue],
    ['到期日', b.due_day],
  ];
  return `<h2>国家银行</h2><div class="facts">${lines.map(([label, n]) => `<span>${label}<b>${esc(n ?? '—')}</b></span>`).join('')}</div>
    <form data-bank data-submit="bank_action" class="line"><select name="action"><option value="borrow">申请借款</option><option value="repay">还清</option><option value="deposit">存入生息</option><option value="withdraw">提取存款</option></select>
    <label>金额 / Cr <input name="amount" type="number" min="0" value="500" required></label>
    <label>期限 / 日 <input name="days" type="number" min="1" max="1080" value="180" required></label><button>确认办理</button></form>`;
}
function exchange(h, quote) {
  if (!h) return '<p>证券大厅尚未开放</p>';
  const active = h.choices.find((o) => o.quote === quote);
  const table = (title, headers, rows) =>
    `<details data-fold-key="${title}" class="v2-fold"><summary>${title}</summary><table><thead><tr>${headers
      .split(' ')
      .map((s) => `<th>${s}</th>`)
      .join(
        '',
      )}</tr></thead><tbody>${(rows || []).map((row) => `<tr>${row.map((cell) => `<td>${esc(cell ?? '—')}</td>`).join('')}</tr>`).join('')}</tbody></table></details>`;
  return `<p>创始人持股 ${esc(h.control)} · 总股本 ${h.total} 股　个人现金 ${h.owner_cash == null || h.owner_cash === '—' ? '—' : esc(h.owner_cash) + ' Cr'}</p>
  ${h.right ? `<p>首都税收权剩余 ${h.right.left} 月 · 已支付 ${h.right.paid}</p>` : ''}
  <div class="facts">${
    h.choices
      .map(
        (o) => `<article><h3>${esc(o.title)}</h3>
    ${o.action === 'assign' ? '国库到账 ' + o.treasury : o.action === 'sell' ? '个人到账 ' + o.personal : '公司到账 ' + o.company} Cr
    <p>${esc(o.explanation)}</p>留存 ${esc(o.retained)} · 预计让渡 ${o.forgone}
    <button data-offer="${esc(o.quote)}">选择方案</button></article>`,
      )
      .join('') || esc(h.reason || '等待月结')
  }</div>
    ${active ? `<button data-confirm="${esc(quote)}">确认成交 · ${esc(active.title)}</button>` : ''}
    ${h.yard ? table('船厂估值', '厂名 现金及设备 负债 年收益估算 股息', [h.yard]) : ''}
    ${table('股东名册', '姓名 股数', h.positions)}${table('地方地租与上缴', '星球 贵族 地价 城租 农租 地租上缴 人口税上缴', h.districts)}
    ${table('贵族家产与投资', '家族 封地 现金 持股', h.families)}${table('国内企业行情', '企业 现金及设备 利润 分红 估值', h.firms)}`;
}
const demographics = {
  annualized_natural_bp: '自然年化增速 / bp',
  base_entry_ppm: '基础适龄入池 / ppm',
  weighted_skill_bp: '加权技能 / bp',
  rearing_drag_ppm: '教育抚养成本 / ppm',
  housing_occupancy_bp: '住房占用 / bp',
  housing_effect_ppm: '住房影响 / ppm',
  food_effect_ppm: '粮食影响 / ppm',
  happiness_effect_ppm: '幸福度影响 / ppm',
  city_tax_effect_ppm: '消费税影响 / ppm',
  war_fatigue_bp: '战争疲惫 / bp',
  war_fatigue_drag_ppm: '疲惫影响 / ppm',
  maturing_inflow_ppm: '届龄入池率 / ppm',
  effective_birth_entry_ppm: '出生入池率 / ppm',
  lag_months: '滞后月数',
  last_maturing_persons: '届龄入池',
  working_career_months: '工龄 / 月',
  retirement_outflow_ppm: '退龄 / ppm',
  excess_mortality_ppm: '超额减员 / ppm',
  last_exits_persons: '退龄与减员',
  last_migration_persons: '净移民',
  net_change_persons: '上月净变动',
};
export function planetDemographics(p) {
  return `<details class="v2-fold" data-fold-key="population-${esc(p.id)}">
    <summary>${esc(p.name)} · 可工作人口 ${p.population} POP · 年化 ${p.economy.demographics.annualized_natural_bp} bp</summary>
    <div class="facts"><span>住房上限<b>${p.economy.housing_cap}</b></span>
    ${Object.entries(demographics)
      .map(([k, label]) => `<span>${label}<b>${esc(p.economy.demographics[k] ?? '—')}</b></span>`)
      .join('')}</div></details>`;
}
export function population(v) {
  const own = v.galaxy.systems
    .flatMap((s) => s.planets)
    .filter((p) => p.owner_polity === v.seat.polity_id && p.stage === 'operational');
  return `<h2>可工作人口 ${why({ kind: 'kpi', id: 'population_growth' }, '人口增速')}</h2>${own.map(planetDemographics).join('')}`;
}

function charter(v) {
  const p = v.charter.pending_proposal,
    c = p || v.charter;
  return `<h2>帝国特许宪章</h2><p>${p ? '待议条款' : '现行条款'}</p><form class="line" data-form-id="charter-${esc(p?.id)}" data-submit="propose_charter">
 <fieldset class="line" ${p ? 'disabled' : ''}>${number('企业税 / bp', 'corp_tax_bp', c.corp_tax_bp)}${number('利润分成 / bp', 'profit_share_bp', c.profit_share_bp)}
 ${number('保留工时 / bp', 'reserved_labor_bp', c.reserved_labor_bp)}
 <label><input name="audit_right" type="checkbox" ${c.audit_right ? 'checked' : ''}>皇家审计</label>
 <label><input name="arms_export" type="checkbox" ${c.arms_export ? 'checked' : ''}>允许军售</label>
 ${p ? '' : '<button>提请修订</button>'}</fieldset>
 ${p && p.proposer.kind !== v.seat.kind ? [true, false].map((accept) => button(accept ? '批准' : '驳回', { type: 'respond_charter_proposal', accept })).join('') : ''}</form>`;
}
export function financeHall(el, { commands, signal, getView }) {
  let ticket, quote, mode, stale;
  function expire() {
    if (!quote) return;
    stale = true;
    quote = null;
    ticket = null;
    if (mode === 'exchange' && !signal.aborted) draw(mode);
  }
  el.addEventListener(
    'click',
    (e) => {
      const b = e.target.closest('button');
      if (b?.dataset.offer) {
        quote = null;
        ticket = commands.begin('offer');
        stale = false;
        quote = b.dataset.offer;
        ticket.controller.signal.addEventListener('abort', expire, { once: true });
      } else if (b?.dataset.confirm) {
        if (!commands.fresh(ticket) || b.dataset.confirm !== quote) return expire();
        commands.submit({ type: 'accept_offer', quote });
        quote = null;
        ticket = null;
      } else return;
      draw(mode);
    },
    { signal },
  );
  function draw(sub) {
    mode = sub;
    if (sub !== 'exchange') {
      ticket = quote = null;
      stale = false;
    }
    el.hidden = !['bank', 'exchange', 'charter'].includes(sub);
    if (el.hidden) return;
    if (quote && !commands.fresh(ticket)) return expire();
    const v = getView();
    if (sub !== 'exchange' && el.dataset.hall === sub && el.contains(document.activeElement)) return;
    el.dataset.hall = sub;
    morphHtml(
      el,
      sub === 'bank'
        ? bank(v.fiscal.bank)
        : sub === 'charter'
          ? charter(v)
          : art('corp_exchange', '证券大厅', '股权与税收权 · 清算所') +
            exchange(v.fiscal.exchange, quote) +
            (stale ? '<p role="status" class="warn">报价已过期，请重新选择方案。</p>' : ''),
    );
  }
  return draw;
}
