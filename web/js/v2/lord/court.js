import { morphHtml } from '../../dom_morph.js';
import { createNobleRoll } from '../../noble_roll.js';
import { portraitMedallionSvg } from '../../lord_art.js';
import { renderOuterPolicyHtml } from '../../lord_society_ui.js';
import {
  renderLordParliamentAndPactsHtml,
  handleParliamentRebellionUiClick,
  handleParliamentRebellionUiSubmit,
} from '../../parliament_rebellion_ui.js';
import {
  renderLordRegionalShipyardsHtml,
  handleRegionalShipyardsUiClick,
} from '../../regional_shipyards_ui.js';
import { renderLordVoyagerChartersHtml, handleVoyagerUiClick } from '../../voyager_charter_ui.js';
import { esc, why } from '../ui/primitives.js';
import { button, facts, fold, number, deskHost, fields, choices } from '../ui/desk.js';
import { keyedTable } from '../ui/keyed_table.js';

export const courtTabs = [
  ['inner', '内廷与议会'],
  ['outer', '封臣、贵族名册与审计'],
  ['rebellion', '叛乱监控与地方船厂'],
];
const stance = { loyal: '忠诚', restive: '不安', defiant: '抗命', ultimatum: '最后通牒', revolting: '起兵' };
function royalCommissions(v) {
  const ships = v.military.ships.filter(
    (x) => x.owner_polity === v.seat.polity_id && x.capabilities?.can_voyage_flagship,
  );
  if (!ships.length) return '';
  return v.governance.voyager_book.open_commissions
    .map((c) =>
      fold(
        c.title_zh + ' · 现船转售 · ' + c.offered_price + ' Cr',
        `<form class="line" data-commission="${esc(c.commission_id)}">
    <select required name="existing_ship_id"><option value="">选择皇家舰船</option>${choices(ships.map((x) => [x.id, x.name]))}</select>
    <button>确认移交舰船</button><small>剩余 ${c.days_left} 日</small></form>`,
      ),
    )
    .join('');
}
function governors(v, names) {
  return v.governance.governors
    .filter((g) => g.polity_id === v.seat.polity_id)
    .map((g) => {
      const id = g.planet_id;
      const rec = v.governance.planets.find((p) => p.planet_id === id);
      return `<article data-morph-key="gov-${esc(g.id)}">
      <div class="line">${portraitMedallionSvg({ id: g.id, kind: 'governor', size: 54, instanceId: 'audit_' + g.id })}
      <h3>${esc(g.name)} · ${esc(names.get(id))}</h3><small>任期至第 ${g.term_end_month} 月</small></div>
      ${facts([
        ['能力 / bp', g.ability_bp],
        ['忠诚 / bp', g.loyalty_bp],
        ['地方产出', g.planet_gdp],
        ['首都实得 / bp', rec?.gov_capital_take_bp],
      ])}
      ${
        rec?.local_retention_bp == null
          ? ''
          : `<label class="line">总督留存
      <input type="range" data-retain="${esc(id)}" min="0" max="6500" step="500" value="${rec.local_retention_bp}">
      <output>${rec.local_retention_bp}</output> bp</label>`
      }
      ${facts([
        ['已查实', g.proven_illicit],
        ['上月截留', g.audited_last_month_skim],
        ['累计截留', g.audited_cumulative_skim],
        ['审计家产', g.audited_estate_balance],
      ])}
      <p>${esc(g.ai_note)}</p><div class="line">
      ${button('派员审计 · 150 Cr', { type: 'audit_planet', planet_id: id, budget: 150 })}
      ${button('抄家', { type: 'purge_governor', planet_id: id })}
      ${button('罢免', { type: 'dismiss_governor', planet_id: id })}</div></article>`;
    })
    .join('');
}

export function court(el, env, ctx) {
  const { signal, s, go } = env;
  const send = ctx.sendCmd;
  morphHtml(
    el,
    `<div class="court-head"></div><div data-chamber></div><section class="nobles" hidden></section>
    <div class="roll-table"><h3>属星解缴 · 分封与委派</h3><table><thead><tr>
    <th>辖区</th><th>跳数</th><th>税收</th><th>解缴</th><th>行政费</th><th>政务</th>
    </tr></thead><tbody></tbody></table></div><div class="court-body"></div>`,
  );
  const $ = (sel) => el.querySelector(sel);
  const rows = keyedTable($('tbody'), signal);
  const render = deskHost($('.court-body'), signal);
  const roll = createNobleRoll($('.nobles'), () => {
    $('.nobles').hidden = true;
    $('[data-roll]')?.setAttribute('aria-expanded', 'false');
    $('[data-roll]')?.focus();
  });
  signal.addEventListener('abort', roll.close);
  el.addEventListener(
    'input',
    ({ target: t }) => {
      if (t.matches('[data-retain]')) t.nextElementSibling.value = t.value;
    },
    { signal },
  );
  el.addEventListener(
    'change',
    ({ target: t }) => {
      if (t.dataset.retain)
        send({
          type: 'set_governor_retention',
          planet_id: t.dataset.retain,
          local_retention_bp: t.valueAsNumber,
        });
    },
    { signal },
  );
  el.addEventListener(
    'submit',
    (e) => {
      e.preventDefault();
      if (handleParliamentRebellionUiSubmit(e.target, send)) return;
      if (e.target.dataset.commission)
        return send({
          type: 'accept_voyager_or_nomad_commission',
          commission_id: e.target.dataset.commission,
          blueprint_id: null,
          ...fields(e.target),
        });
      if (e.target.dataset.gift)
        send({ type: 'appease_house', house_id: e.target.dataset.gift, ...fields(e.target) });
    },
    { signal },
  );
  el.addEventListener(
    'click',
    (e) => {
      const b = e.target.closest('button');
      if (!b) return;
      if (b.dataset.roll != null) {
        $('.nobles').hidden = !$('.nobles').hidden;
        if (!$('.nobles').hidden) roll.open(ctx.getView());
        b.setAttribute('aria-expanded', String(!$('.nobles').hidden));
      } else if (handleVoyagerUiClick(b, el, send) || handleRegionalShipyardsUiClick(b, el, send)) return;
      else handleParliamentRebellionUiClick(b, el, send);
    },
    { signal },
  );
  let previous;
  return (v, sub) => {
    const g = v.governance,
      r = v.regime_and_parliament;
    const outer = sub === 'outer' || sub === 'nobles';
    const house = s.focus?.kind === 'house' ? s.focus.id : '';
    const route = [sub, house, s.lens].join('/');
    $('.roll-table').hidden = !outer;
    if (previous !== route) $('.nobles').hidden = !outer;
    const seats = why({ kind: 'court', id: v.seat.polity_id }, '议席与政局');
    morphHtml(
      $('.court-head'),
      `<div class="line"><h2>${esc(r.dynasty_name)} · ${esc(r.regime_label_zh)}</h2>
      <span>议席 ${r.total_parliament_seats}　多数 ${r.majority_parliament_seats}</span>${seats}
      ${outer ? `<button data-roll data-tutorial-target="court_graduation" aria-expanded="${!$('.nobles').hidden}">贵族名册</button>` : ''}
      ${r.legitimacy_crisis ? '<b class="danger">⚠ 正统性危机</b>' : ''}</div>`,
    );
    if (s.lens === 'wings' && previous !== route) ctx.uiState.subTab = 'wings';
    if (outer) {
      if (!$('.nobles').hidden) roll.open(v, previous !== route ? house : null);
      const names = new Map(
        v.galaxy.systems.flatMap((sys) =>
          sys.planets.filter((p) => p.owner_polity === v.seat.polity_id).map((p) => [p.id, p.name]),
        ),
      );
      rows(
        g.planets.filter((p) => names.has(p.planet_id)).map((p) => ({ ...p, id: p.planet_id })),
        (p) => `<td>${esc(names.get(p.id))}</td><td>${p.effective_hops}</td>
        <td>${p.last_tax_gross ?? '—'}</td><td>${p.last_tax_remitted ?? '—'}</td><td>${p.last_admin_cost ?? '—'}</td>
        <td><button data-planet-link="${esc(p.id)}" data-to="rule">治理 →</button></td>`,
      );
      const houses = g.houses
        .filter((h) => h.polity_id === v.seat.polity_id)
        .map(
          (h) => `<article data-morph-key="${esc(h.id)}">
        <h3>${esc(h.name)} · ${esc(names.get(h.planet_id))} · ${esc(stance[h.stance_label])}</h3>
        ${facts([
          ['忠诚 / bp', h.loyalty_bp],
          ['荣誉 / bp', h.honors_bp],
          ['欠税', h.tax_arrears],
          ['留存', h.last_monthly_retention],
          ['家库', h.treasury],
          ['封地产出', h.fief_gdp],
        ])}
        <p>${esc(h.ai_note)} ${h.ultimatum_deadline_month == null ? '' : '最后期限 · 第 ' + h.ultimatum_deadline_month + ' 月'}</p>
        <form class="line" data-form-id="${esc(h.id)}" data-gift="${esc(h.id)}">${number('赐金', 'gift', 300, 50)}<button>安抚</button>
        <button type="button" data-planet-link="${esc(h.planet_id)}" data-to="rule">巡视</button></form>
        ${fold('削藩 · 将引发武装抵抗', button('下令削藩', { type: 'revoke_house', house_id: h.id }))}</article>`,
        )
        .join('');
      render(
        route,
        `${facts([
          ['暴政 / bp', g.tyranny_bp],
          ['剩余月数', g.tyranny_months_left],
          ['执政预期 / 千分月', g.lord_tenure_ema_milli],
        ])}
        <div class="work-cards">${houses}${governors(v, names)}</div>
        ${fold('吏部候选人', g.candidates.map((c) => `<p>${esc(c.name)} · ${esc(c.trait_hint)} · 能力 ${c.ability_bp} bp · 俸禄 ${c.expected_salary} Cr</p>`).join(''))}
        <div class="sc-studio">${renderOuterPolicyHtml(v, ctx.uiState)}</div>${renderLordVoyagerChartersHtml(v)}${royalCommissions(v)}`,
      );
    } else if (sub === 'rebellion') {
      render(route, renderLordParliamentAndPactsHtml(v, 'rebellion') + renderLordRegionalShipyardsHtml(v));
    } else {
      render(route, renderLordParliamentAndPactsHtml(v, 'inner'));
    }
    previous = route;
  };
}
