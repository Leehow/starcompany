import { renderCorpVoyagerCommissionsHtml } from '../../voyager_charter_ui.js';
import { renderCorpRegionalCompetitorsHtml } from '../../regional_shipyards_ui.js';
import { esc, why } from '../ui/primitives.js';
import { art, button, choices, number, facts, fold } from '../ui/desk.js';
import { ships } from '../shared/ship_cutaway_inspector.js';
import { keyedTable } from '../ui/keyed_table.js';
import { morphHtml } from '../../dom_morph.js';
export const contractTabs = [
  ['orders', '军购与路演'],
  ['voyages', '远洋与地方船厂'],
  ['service', '在役维保'],
];
const bpOptions = (v, id) =>
  choices(
    v.corp.blueprints.map((b) => [b.id, b.name]),
    id,
  );
const hidden = (name, value) => `<input type="hidden" name="${name}" value="${esc(value)}">`;
export function pitchBook(v) {
  const lord = v.seat.kind === 'lord';
  return v.contracts.pitch_book.proposals
    .map((p) => {
      const pid = hidden('pitch_id', p.id);
      let actions = '';
      if (lord && p.stage_kind === 'pitched') {
        const review = (decision) => ({ type: 'review_blueprint_pitch', pitch_id: p.id, decision });
        actions = button('批准原型', review('approve_prototype')) + button('驳回', review('reject'));
        if (p.negotiation_round < 3)
          actions += `<form data-form-id="counter-${esc(p.id)}" data-submit="review_blueprint_pitch" class="line">${pid}${hidden('decision', 'counter_offer')}
   ${number('还价 / Cr', 'counter_price', '', 100)}${number('超支共担 / bp', 'overrun_share_bp', p.cost_overrun_share_bp, 0, 10000)}<button>还价</button></form>`;
      }
      if (!lord && p.stage_kind === 'counter_offered') {
        const reply = (accept) => ({
          type: 'reply_pitch_counter_offer',
          pitch_id: p.id,
          accept,
          revised_ask_price: null,
        });
        actions = button('接受还价', reply(true)) + button('终止谈判', reply(false));
        if (p.negotiation_round < 3)
          actions += `<form data-form-id="reply-${esc(p.id)}" data-submit="reply_pitch_counter_offer" class="line">${pid}${number('新报价', 'revised_ask_price', '', 100)}<button>反报价</button></form>`;
      }
      if (lord && ['pitched', 'sea_trial_completed', 'rectification_offered'].includes(p.stage_kind))
        actions += button('要求加强装甲与可靠性', {
          type: 'revise_pitch_design',
          pitch_id: p.id,
          directive: 'boost_armor_reliability',
        });
      if (!lord && p.stage_kind === 'revision_requested')
        actions += button('按要求修订再审', {
          type: 'revise_pitch_design',
          pitch_id: p.id,
          directive: p.pending_revision_directive,
        });
      if (['sea_trial_completed', 'rectification_offered', 'redline_failed'].includes(p.stage_kind)) {
        const opts = {
          on_target_or_exceeded: [
            ['outfit_bare_hull_to_lead_ship', '原地舾装'],
            ['certify_and_order_series', '定型量产'],
          ],
          minor_shortfall: [
            ['accept_adjusted_budget', '接受调价'],
            ['fund_block_1a_rectification', '共同整改'],
          ],
          safety_redline_failed: [
            ['fund_block_1a_rectification', '返坞整改'],
            ['sell_bare_hull_to_voyager', '转售行商'],
          ],
        };
        actions += (opts[p.sea_trial_outcome] || [])
          .map(([action, label]) =>
            button(label, { type: 'settle_sea_trial_calibration', pitch_id: p.id, action }),
          )
          .join('');
      }
      return `<article><h3>${esc(p.blueprint_name)} · ${esc(p.stage_label)}　议价 ${p.negotiation_round} / 3</h3>
   ${facts([
     ['现报价', p.current_ask_price],
     ['还价', p.lord_counter_price],
     ['原型占坞 / 日', p.schedule.prototype_drydock_days],
     ['量产 / 日', p.schedule.slow_tempo_new_build_days],
     ['改装 / 日', p.schedule.modernization_refit_days],
     ['改装单价', p.schedule.modernization_refit_unit_price],
     ['海试', p.sea_trial_outcome_label],
     ['实测火力', p.measured_firepower_milli],
   ])}
   ${p.prototype_progress_pct != null ? `<progress max="100" value="${p.prototype_progress_pct}"></progress>` : ''}
   <p>${esc(p.lord_counter_note || p.reject_reason)}</p>${actions}</article>`;
    })
    .join('');
}
export function tenders(v, id) {
  const lord = v.seat.kind === 'lord';
  return (
    v.contracts.tenders
      .filter((t) => ['open', 'corp_quoted'].includes(t.status))
      .map(
        (t) => `<article><h3>${esc(t.title)} · ${esc(t.buyer_polity_name)}</h3>
 <p>${t.quantity} 艘 · 限价 ${t.price_cap_per_ship} Cr · 截止日 ${t.deadline_day} · 装甲 ≥ ${t.min_armor_milli} · 火力 ≥ ${t.min_firepower_milli} · 航程 ≥ ${t.min_delta_v_milli} · 编制 ${t.max_crew_nominal ? '≤ ' + t.max_crew_nominal : '不限'}</p>
 <p>船厂报价 ${t.corp_quote_unit_price == null ? '待报' : esc(t.corp_quote_unit_price) + ' Cr'} · 外商参考 ${esc(t.npc_anchor_unit_price)} Cr　<small>${esc(t.npc_anchor_name)}</small></p>
 ${
   lord
     ? button('撤标', { type: 'cancel_rfq', contract_id: t.id }) +
       [true, false]
         .map((to_corp) =>
           button(to_corp ? '授予巨企' : '授予竞标厂', { type: 'award_rfq', contract_id: t.id, to_corp }),
         )
         .join('')
     : `<form class="line" data-form-id="rfq-${esc(t.id)}" data-submit="submit_rfq_quote">${hidden('contract_id', t.id)}<select required name="blueprint_id">${bpOptions(v, id)}</select>
 ${number('单价 / Cr', 'unit_price', '', 50, '', { placeholder: '每艘报价，至少 50' })}<button>递交标书</button><button type="button" data-rfq="${esc(t.id)}">返回设计院</button>
 ${t.corp_quote_seller_id === v.corp.id ? button('撤回报价', { type: 'withdraw_rfq_quote', contract_id: t.id }) : ''}</form>`
 }</article>`,
      )
      .join('') || '<p>没有待决招标。</p>'
  );
}
export function contracts(v, sub, ctx) {
  const bp = ctx.blueprintId;
  if (sub === 'voyages')
    return `${renderCorpVoyagerCommissionsHtml(v)}
 <h2>勘探订单</h2>${
   v.contracts.survey_ship_orders
     .map(
       (
         a,
       ) => `<form class="line" data-submit="respond_survey_ship_order">${esc(a.agency_name)} · ${a.reward_trade} Cr
 ${hidden('offer_id', a.id)}<select name="blueprint_id">${bpOptions(v, bp)}</select><button>承接建造</button>${button('谢绝', { type: 'respond_survey_ship_order', offer_id: a.id, accept: false, blueprint_id: null })}</form>`,
     )
     .join('') || '<p>暂无新单。</p>'
 }
${renderCorpRegionalCompetitorsHtml(v)}`;
  if (sub === 'service')
    return `<h2>在役舰队 · 维保净利 ${why({ kind: 'metric', id: 'sla_margin' }, '维保净利')}</h2>
 ${fold('各级船坞改装报价', v.contracts.pitch_book.slipway_economics.map((y) => `<p>${esc(y.label_zh)} · 新舰 ${y.unit_contract_price} Cr / ${y.active_slipway_days} 日 · 改装 ${y.refit_unit_price} Cr / ${y.modernization_refit_days} 日</p>`).join(''))}
 <p>实收扣除在装件维护费 · 放行性能为维保裁减后的有效比例。</p>
 ${v.contracts.pitch_book.active_refit_jobs
   .map(
     (
       j,
     ) => `<article><h3>${esc(j.ship_name)} → ${esc(j.target_blueprint_name)} · ${esc(j.execution_style_zh)}</h3>
  <p>${esc(j.changed_parts_summary.join(' · '))}</p>合同 ${j.contract_price} Cr · 回收抵扣 ${j.old_parts_salvage_credit} Cr · 研发摊销 ${j.rd_amortization_cost} Cr
  <progress max="100" value="${j.progress_pct}"></progress><button data-refit="${esc(j.ship_id)}">进入改装台</button></article>`,
   )
   .join('')}
 ${v.corp.damaged_naval_ships.map((sh) => `<p>${esc(sh.name)} · 合金 ${sh.est_alloys_need} · 装甲 ${sh.est_armor_need} ${button('承接大修', { type: 'service_naval_overhaul', ship_id: sh.id })}</p>`).join('')}`;
  return (
    art('corp_contracts', '军购招标与路演', '原型海试　/　舰队现代化') +
    `<div class="line"><h3>领主路演 ${why({ kind: 'metric', id: 'opportunities' }, '商机')}</h3><button data-jit>船坞核价</button></div>
 <form class="line" data-submit="pitch_blueprint_to_polity" data-form-id="pitch-${esc(bp)}">
 <select required name="blueprint_id">${bpOptions(v, bp)}</select>
 <select name="target_polity_id">${choices(
   v.polities.map((p) => [p.id, p.name]),
   v.corp.host_polity_id,
 )}</select>
 <select name="pitch_kind">${choices([
   ['new_hull_program', '新舰原型'],
   ['fleet_modernization_refit', '现役改装'],
 ])}</select>
 ${number('原型报价 / Cr', 'ask_prototype_price', '', 100)}<button>向领主路演</button></form>
 ${pitchBook(v)}<h3>海军部招标</h3>${tenders(v, bp)}
 <h3>交船批次</h3>${v.contracts.procurements
   .filter((p) => p.seller_is_player_corp)
   .map((p) =>
     p.lots
       .map(
         (l) => `<p>${esc(l.lot_id)} · ${l.unit_price} Cr
 ${l.status === 'queued' ? `<button data-jit="${esc(p.blueprint_id)}" data-contract="${esc(p.id)}" data-lot="${esc(l.lot_id)}">核价备料</button>` : l.delivered_ship_id ? '已交付' : l.build_job_id ? `<button data-job="${esc(l.build_job_id)}">检查生产</button>` : '待结算'}</p>`,
       )
       .join(''),
   )
   .join('')}`
  );
}
export function serviceTable(el, signal) {
  morphHtml(
    el,
    '<table><thead><tr><th>舰名</th><th>应付</th><th>实收</th><th>单舰净利</th><th>放行性能 / bp</th><th>换装</th></tr></thead><tbody></tbody></table>',
  );
  const update = keyedTable(el.querySelector('tbody'), signal);
  return (v, show, release) => {
    el.hidden = !show;
    if (release) update([], () => '');
    if (show)
      update(ships(v), (sh) => {
        const m = sh.maintenance;
        return `<td>${esc(sh.name)}${m?.parts?.length ? fold('零件', m.parts.map((p) => `<p>${esc(p.component_name)} · ${esc(p.condition_zh)} · 维保 ${p.last_month_upkeep_paid} Cr · 性能 ${p.effective_perf_bp} bp</p>`).join('')) : ''}</td>
     ${[m?.last_month_sla_due, m?.last_month_sla_paid, m?.service_margin, m?.deferred_maint_perf_bp].map((x) => `<td>${esc(x ?? '—')}</td>`).join('')}<td><button data-refit="${esc(sh.id)}">进港改装</button></td>`;
      });
  };
}
