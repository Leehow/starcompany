import { morphHtml } from '../../dom_morph.js';
import { renderLordVoidSwarmCrisisHtml, handleVoidSwarmUiClick } from '../../void_swarm_ui.js';
import { renderWildFactionsHtml, handleGroundWildUiClick } from '../../ground_wild_ui.js';
import { keyedTable } from '../ui/keyed_table.js';
import { esc, why } from '../ui/primitives.js';
import { art, button, facts, fold } from '../ui/desk.js';

export const diplomacyTabs = [
  ['diplomacy', '多极列强矩阵'],
  ['swarm', '虫潮危机与残骸克制情报'],
  ['wild', '深空野生势力'],
];
const goals = { defeat_invader: '击退入侵', annex: '领土兼并', vassalize: '附庸化' };
function state(p) {
  const d = p.diplomacy_with_player;
  if (!p.is_contacted) return '未接触';
  if (p.defeated) return '已覆灭';
  if (d?.truce) return '停战至第 ' + d.truce.until_month + ' 月';
  if (d?.war) return '交战 · 战分 ' + d.war.war_score_bp + ' bp';
  return d === 'trade_pact' ? '通商协定' : '和平';
}
function dossier(p, primary) {
  const w = p.active_war,
    d = p.diplomacy_with_player;
  const treaty = (action, label) => button(label, { type: 'set_diplomacy', target_polity: p.id, action });
  const goal = (goal) => button('改设' + goals[goal], { type: 'set_war_goal', target_polity: p.id, goal });
  return `<article data-morph-key="${esc(p.id)}">
    <h2>${esc(p.name)} ${why({ kind: 'diplomacy', id: p.id }, '疆域与战况')}</h2>
    <p>${esc(state(p))} ${p.vassal_of ? ' · 宗主 ' + esc(p.vassal_of.overlord) + ' · 贡税 ' + p.vassal_of.tribute_bp + ' bp' : ''}</p>
    ${facts([
      ['星系', p.owned_system_count],
      ['运营行星', p.operational_planet_count],
      ['人口 / POP', p.total_population],
      ['战舰', p.warship_count],
    ])}
    ${
      w
        ? `<p>发起方 ${esc(w.initiator)} · 我方${esc(goals[w.my_goal])} / 对方${esc(goals[w.enemy_goal])}</p>
      <p>${w.defender_counter_offensive ? '反攻阶段' : w.defender_homeland_safe ? '本土安全' : '本土受袭'}　${esc(w.switch_block_reason)}</p>`
        : ''
    }
    ${
      primary && !p.defeated
        ? `<div class="line">
      ${d === 'peace' ? treaty('open_market', '签署互市条约') : d === 'trade_pact' ? treaty('close_market', '关闭市场') : ''}
      ${d?.war ? treaty('offer_peace', '议和') : fold('宣战照会', treaty('declare_war', '向' + p.name + '宣战'))}
      ${w?.can_switch_goal ? fold('一次性变更目标', goal('annex') + goal('vassalize')) : ''}</div>`
        : ''
    }
    </article>`;
}
function crisis(v) {
  const vs = v.void_swarm;
  const fleets = v.military.fleets.filter((f) => f.owner_polity === v.seat.polity_id);
  return `<h2>噬星虫潮 · ${esc(vs.act_label_zh || vs.stage_label_zh || '静默')}</h2>
  ${facts([
    ['残骸样本', vs.wreckage_samples_collected],
    ['弱点破译 / bp', vs.weakness_intel_bp],
    ['动能倍率 / bp', vs.effective_kinetic_mult_bp],
    ['热能倍率 / bp', vs.effective_thermal_mult_bp],
  ])}
  ${renderLordVoidSwarmCrisisHtml(v, fleets) || '<p>边境观测站尚未发出警报。</p>'}
  <h3>残骸解析 · 动能 / 热能 / 导弹</h3>${
    v.military.combat_intel
      .map(
        (i) => `<article data-morph-key="${esc(i.enemy_polity)}">
    <h3>${esc(i.enemy_name)} · ${esc(i.recommended_counter_zh)}</h3>
    ${facts([
      ['战斗', i.battles_analyzed],
      ['样本', i.wreckage_samples],
      ['解析 / bp', i.intel_depth_bp],
    ])}
    <p>武器占比 ${i.observed_kinetic_bp} / ${i.observed_thermal_bp} / ${i.observed_missile_bp} bp</p>
    <p>动抗 / 热抗 / 近防 ${i.observed_kin_resist_bp} / ${i.observed_thm_resist_bp} / ${i.observed_pd_ratio_bp} bp</p>
    <p>有效倍率 ${i.effective_kinetic_mult_bp} / ${i.effective_thermal_mult_bp} / ${i.effective_missile_mult_bp} bp</p></article>`,
      )
      .join('') || '<p>暂无可解析战报。</p>'
  }`;
}
export function diplomacy(el, { signal, go, s, draw, onSystem }, ctx) {
  morphHtml(
    el,
    '<div class="embassy"></div><div class="matrix"><table><tbody></tbody></table><div class="envoys"></div></div><div class="frontier"></div>',
  );
  const $ = (q) => el.querySelector(q);
  const rows = keyedTable($('tbody'), signal);
  let pin;
  el.addEventListener(
    'click',
    (e) => {
      const b = e.target.closest('button');
      if (!b) return;
      if (b.dataset.polity)
        go({ domain: 'diplomacy', subtab: 'diplomacy', focus: { kind: 'polity', id: b.dataset.polity } });
      else if (b.dataset.pin) {
        pin = pin === b.dataset.pin ? null : b.dataset.pin;
        draw();
      } else if (!handleVoidSwarmUiClick(b, el, ctx.sendCmd, onSystem))
        handleGroundWildUiClick(b, el, ctx.sendCmd);
    },
    { signal },
  );
  return (v, sub) => {
    const matrix = sub === 'diplomacy';
    $('.matrix').hidden = $('.embassy').hidden = !matrix;
    $('.frontier').hidden = matrix;
    if (!matrix) {
      morphHtml(
        $('.frontier'),
        sub === 'swarm'
          ? crisis(v)
          : renderWildFactionsHtml(v, 'lord') || '<h2>深空野生势力</h2><p>尚无异星舰群活动。</p>',
      );
      return;
    }
    const own = v.polities.find((p) => p.id === v.seat.polity_id);
    const rivals = v.polities.filter((p) => p !== own && !p.id.startsWith('wild_') && p.id !== 'void_swarm');
    const selected =
      rivals.find((p) => p.id === s.focus?.id) || rivals.find((p) => p.is_contacted) || rivals[0];
    const pinned = rivals.find((p) => p.id === pin && p.is_contacted);
    if (!pinned) pin = null;
    morphHtml(
      $('.embassy'),
      art(
        'lord_diplomacy',
        selected?.is_contacted ? selected.name : '星际使馆',
        `互市条约 ${v.markets.signed_trade_pact_count} · 首都失守 ${own.capital_occupied_months} 月 · 资不抵债 ${own.insolvent_months} 月`,
      ),
    );
    rows(
      rivals,
      (
        p,
      ) => `<td><button data-polity="${esc(p.id)}" aria-pressed="${selected === p}">${p.is_contacted ? esc(p.name) : '未知文明'}<small>${esc(state(p))}</small></button></td>
      <td>${p.is_contacted ? `<button data-pin="${esc(p.id)}" aria-pressed="${pinned === p}">${pinned === p ? '取消' : '对比'}</button>` : ''}</td>`,
    );
    morphHtml(
      $('.envoys'),
      (selected?.is_contacted
        ? dossier(selected, true)
        : '<p>派遣测绘队，建立首次接触。</p><button data-domain="territory" data-sub="map">前往星图</button>') +
        (pinned && pinned !== selected
          ? dossier(pinned, false)
          : pinned
            ? '<small>已固定该国，请从左侧选择另一国。</small>'
            : ''),
    );
  };
}
