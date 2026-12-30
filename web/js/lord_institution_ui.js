// Per-seat drafts and display geometry only. Outcomes and version identities come from the room.
import { LORD_ART } from './lord_art.js';
import { esc, key, art, badge, row, fold, button } from './lord_society_controls.js';

const pages = [
  ['portrait', '文明画像', LORD_ART.throne],
  ['academy', '社会科研院', 'assets/corp_science_lab.jpg'],
  ['blueprint', '制度蓝图台', LORD_ART.charter],
  ['horizon', '飞升星图', LORD_ART.cosmopolitan_ark],
];
const pick = (args, ...rest) => button(['engineering', ...args], ...rest);
const percent = n => Number((n / 100).toFixed(1)) + '%';
const signed = n => (n > 0 ? '+' : '') + percent(n);
const count = n => n.toLocaleString('zh-CN');
// LAN rooms may run over HTTP, where randomUUID is unavailable.
const requestId = () => crypto.getRandomValues(new Uint32Array(4)).join('-');
const toggle = (ids, id) => ids.includes(id) ? ids.filter(x => x !== id) : [...ids, id];
const panel = (id, title, body, extra = '') =>
  `<section class="ie-panel ${extra}" ${key(id)}><h2>${title}</h2>${body}</section>`;
const field = (kind, id, value, min, max, type = 'range') =>
  `<input type="${type}" ${key(kind + id)} data-soc-field="engineering" data-kind="${kind}" data-id="${esc(id)}"
    value="${esc(value)}" min="${min}" ${max == null ? '' : `max="${max}"`} required>`;
const topicFor = (e, id) => e.study_topics.find(t => t.topic_id === id);
const domainFor = (e, id) => e.domains_catalog.find(d => d.domain === id);
const methodFor = (e, id) => e.methods_catalog.find(m => m.id === id);
const studyFor = (u, t) => u.studies[t.topic_id] ??= {
  type: 'launch_competing_study', topic_id: t.topic_id, school_ids: t.schools.map(s => s.school_id),
  budget_cr: t.default_budget_cr, months: t.default_months,
};
const designFor = (u, d) => u.designs[d.domain] ??= {
  type: 'save_institution_blueprint', domain: d.domain, name_zh: d.short_zh + '方案',
  axes: { ...d.default_axes }, method_dag: { nodes: [], edges: [] },
};

export function syncEngineering(view, ctx, preview) {
  const e = view.society.engineering, state = ctx.uiState, u = state.engineering;
  if (!topicFor(e, u.topic)) u.topic = topicFor(e, 'research_talent_pipeline')?.topic_id ?? e.study_topics[0]?.topic_id;
  if (!domainFor(e, u.domain)) u.domain = e.domains_catalog[0]?.domain;
  const slot = u.page;
  if (slot !== 'academy' && slot !== 'blueprint') return;
  const cmd = slot === 'academy' ? studyFor(u, topicFor(e, u.topic)) : designFor(u, domainFor(e, u.domain));
  if (slot === 'academy' && (!cmd.school_ids.length || !Number.isSafeInteger(cmd.budget_cr) ||
      cmd.budget_cr < topicFor(e, u.topic).min_budget_cr || !Number.isInteger(cmd.months) || cmd.months < 12 || cmd.months > 60)) {
    state.previews[slot] = { error: '请至少选择一个学派，并核对经费与周期（12–60 个月）。' };
    u.signature = null;
    return;
  }
  const signature = JSON.stringify([cmd, e.rules_rev, view.month, e.methods_catalog.map(m => [m.unlocked, m.quality_bp])]);
  if (u.signature === signature) return;
  u.signature = signature;
  u.previewRevision = e.rules_rev;
  const prior = state.previews[slot]?.institution_preview;
  preview(ctx, slot, structuredClone(cmd));
  // Hold the last diagram while repricing the same domain. Pending commands stay disabled.
  if (slot === 'blueprint' && prior?.domain === cmd.domain) state.previews[slot].institution_preview = prior;
}

export function renderEngineering(view, state, culture, horizon) {
  const e = view.society.engineering, u = state.engineering, p = state.previews[u.page];
  const nav = pages.map(([id, title, src], i) => pick(['page', id],
    `${art(src)}<span>0${i + 1}</span><strong>${title}</strong>`, 'ie-tab', u.page === id)).join('');
  let body;
  switch (u.page) {
    case 'portrait': body = portrait(e, u) + fold('culture', '四层文化与政令 · 思潮、调研、试点与档案', culture()); break;
    case 'academy': body = academy(e, u, p, view.day); break;
    case 'blueprint': body = blueprint(view.society, u, p); break;
    case 'horizon': body = horizon(); break;
  }
  return `<nav class="ie-nav" aria-label="主体思想" ${key('engineering-nav')}>${nav}</nav>
    <div class="ie-body" ${key(u.page)}>${body}</div>`;
}

export function routeLinks(e, id) {
  if (!e) return '';
  const resource = id === 'cosmopolitan_ark';
  const t = topicFor(e, resource ? 'noble_ore_supply_compact' : 'research_talent_pipeline');
  return t ? row(pick(['research', t.topic_id], '委托研究') +
    pick(['domain', t.domain], esc(domainFor(e, t.domain)?.short_zh) + '蓝图 →', 'royal')) : '';
}

function radar(axes, u) {
  const point = (i, radius) => {
    const a = Math.PI * (2 * i / axes.length - .5);
    return [230 + radius * Math.cos(a), 158 + radius * Math.sin(a)];
  };
  const ideal = (a, i) => point(i, (u.vision[a.axis_id] ?? a.ideal_bp) * .011);
  const known = a => a.tested && a.measured_bp != null;
  const measured = (a, i) => point(i, a.measured_bp * .011);
  const outline = r => axes.map((_, i) => point(i, r)).join(' ');
  // Never close the measured contour across a missing axis.
  const segments = axes.map((a, i) => {
    const j = (i + 1) % axes.length;
    if (!known(a) || !known(axes[j])) return '';
    return `<path d="M230 158 L${measured(a, i)} L${measured(axes[j], j)}Z" fill="#3be6c42a"/>
      <path d="M${measured(a, i)} L${measured(axes[j], j)}" stroke="#60f4d7" stroke-width="3"/>`;
  }).join('');
  const fog = axes.map((a, i) => known(a) ? '' :
    `<path d="M230 158 L${point(i - .5, 96)} L${point(i, 110)} L${point(i + .5, 96)}Z" fill="url(#ie-fog)"/>`).join('');
  const labels = axes.map((a, i) => {
    const [x, y] = point(i, 136);
    const labelX = i % 3 === 0 ? x : x < 230 ? 66 : 394;
    const value = known(a) ? percent(a.measured_bp) + ' ± ' + percent(a.uncertainty_bp) : '未知';
    return `<path d="M230 158 L${point(i, 110)}" stroke="#7286a1" opacity=".6"/>
      <text x="${labelX}" y="${y - 4}" fill="#f2e8d8">${esc(a.label_zh)}</text>
      <text x="${labelX}" y="${y + 14}" fill="${known(a) ? '#80f1d5' : '#a9bbcf'}">${value}</text>`;
  }).join('');
  const dots = axes.map((a, i) => {
    if (!known(a)) return '';
    const [x, y] = measured(a, i);
    return `<g fill="#68fadc"><title>${esc(a.condition_summary_zh)}</title>
      <circle cx="${x}" cy="${y}" r="${5 + a.uncertainty_bp * .011}" opacity=".21"/>
      <circle cx="${x}" cy="${y}" r="4"/></g>`;
  }).join('');
  const handles = axes.map((a, i) => {
    const [x, y] = ideal(a, i);
    return `<button type="button" class="ie-target" ${key(a.axis_id)} style="left:${x / 4.6}%;top:${y / 3.16}%"
      data-soc="${esc(JSON.stringify(['engineering', 'target', a.axis_id]))}" aria-label="调整${esc(a.label_zh)}"
      aria-pressed="${a.axis_id === u.target}" title="${esc(a.label_zh)} · ${percent(u.vision[a.axis_id] ?? a.ideal_bp)}"></button>`;
  }).join('');
  return `<div class="ie-radar"><svg ${key('radar')} viewBox="0 0 460 316" text-anchor="middle" font-size="14">
    <defs><pattern id="ie-fog" width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="rotate(38)">
      <path d="M0 0V7" stroke="#92acc4" stroke-width="2" opacity=".44"/></pattern></defs>
    ${[22, 44, 66, 88, 110].map(r => `<polygon points="${outline(r)}" fill="none" stroke="#536881"/>`).join('')}
    ${fog}${labels}${segments}
    <polygon points="${axes.map(ideal).join(' ')}" fill="#f7c77816" stroke="#ffda83" stroke-width="2" stroke-dasharray="5 4"/>
    ${dots}</svg>${handles}</div>`;
}

function portrait(e, u) {
  const axes = e.observable_behavior_radar;
  u.target ??= axes[0].axis_id;
  const controls = axes.map(a => {
    const v = u.vision[a.axis_id] ?? a.ideal_bp;
    return `<label ${key(a.axis_id)} class="${u.target === a.axis_id ? 'chosen' : ''}">
      <span>${esc(a.label_zh)}</span><b>${percent(v)}</b>
      ${field('target', a.axis_id, v / 100, 0, 100)}</label>`;
  }).join('');
  const gaps = e.top_systemic_gaps.map(g =>
    `<article ${key(g.gap_id)} class="ie-gap ${g.severity === 'high' ? 'urgent' : ''}"><h3>${esc(g.title_zh)}</h3>
      <p>${esc(g.detail_zh)}</p>${row(pick(['research', g.recommended_topic_id], '委托研究', 'royal') +
        pick(['domain', g.recommended_domain], '设计制度 →'))}</article>`).join('');
  const selected = axes.find(a => a.axis_id === u.target);
  return `<div class="ie-portrait">
    ${panel('vision', '文明愿景', controls + pick(['vision'], '保存愿景', 'primary'), 'ie-vision')}
    ${panel('behavior', '行为实证画像', row(badge('┄ 理想目标', 'gold') + badge('● 实测与误差', 'mint') + badge('▨ 未知迷雾')) +
      radar(axes, u) + `<small>${esc(selected.label_zh)} · ${selected.stale ? '旧观测 · ' : ''}${esc(selected.condition_summary_zh)}</small>`, 'ie-observed')}
    ${panel('gaps', '帝国最大落差', gaps || badge('暂无突出落差', 'mint'))}
  </div>${cohorts(e.age_career_flow)}`;
}

function cohorts(bands) {
  const jobs = [
    ['general_civilian', '通用民众', '#82a4ce'], ['academy_research', '研究院', '#61e5cf'],
    ['domestic_industry', '本土产业', '#f7cb79'], ['bureaucracy', '官僚行政', '#c4a1fc'],
    ['military_reserve', '预备役', '#f2847c'],
  ];
  const legend = jobs.map(([, name, color]) => `<span><i style="background:${color}"></i>${name}</span>`).join('');
  const cards = bands.map(b => `<article ${key(b.band_id)}>
    <strong>${esc(b.label_zh)}</strong><b>${count(b.total_persons)} 人</b>
    <div class="ie-stack">${jobs.map(([id, name, color]) =>
      `<i title="${name} · ${count(b[id])} 人" style="background:${color};flex:${b[id]}"></i>`).join('')}</div>
    <small>可塑性 <b>${b.plasticity_pct}%</b></small></article>`).join('');
  return panel('ages', `代际与职业流向 <span class="ie-legend">${legend}</span>`, `<div class="ie-ages">${cards}</div>`);
}

function funding(e, u) {
  const presets = [0, 12, 30].map(n => pick(['preset', n], n ? `各 ${n} Cr` : '暂停拨款')).join('');
  const sliders = e.disciplines.map(d => {
    const v = u.budgets[d.id] ?? d.monthly_budget_cr;
    return `<label ${key(d.id)} title="${esc(d.focus_zh)}"><strong>${esc(d.label_zh)}</strong><b>${v} Cr</b>
      ${field('fund', d.id, v, 0, d.max_monthly_budget_cr)}
      <small>已拨 ${d.monthly_budget_cr} Cr/月 · ${count(d.xp)} XP</small></label>`;
  }).join('');
  return panel('funding', `学科月度拨款 ${row(presets + pick(['fund'], '保存学科拨款', 'primary'))}`,
    `<div class="ie-funds">${sliders}</div>`);
}

function methods(e, u) {
  return panel('methods', '组织方法库', `<div class="ie-methods">${e.methods_catalog.map(m => {
    const focus = m.is_active_focus;
    return `<article ${key(m.id)} data-method="${esc(m.id)}" class="${u.highlight === m.id ? 'chosen' : ''}">
      <div class="sc-between"><h3 title="${esc(m.label_zh)}">${esc(m.short_zh)}</h3>
      ${m.unlocked ? badge('质量 ' + percent(m.quality_bp), 'mint') : badge(`${m.current_xp} / ${m.unlock_xp} XP`)}</div>
      <progress max="${m.unlock_xp}" value="${m.current_xp}"></progress>
      <small>${esc(m.disciplines_zh.join(' · '))}</small>
      <p>${esc(m.effect_zh)}</p>
      ${pick(['focus', m.id], focus ? '取消攻关重点' : '设为攻关重点', focus ? 'royal' : '')}</article>`;
  }).join('')}</div>`);
}

function lab(e, u, preview, day) {
  const topic = topicFor(e, u.topic), draft = studyFor(u, topic);
  const topics = e.study_topics.map(t => pick(['topic', t.topic_id], esc(t.label_zh), '', t === topic)).join('');
  const schools = topic.schools.map(s => pick(['school', s.school_id],
    `<b>${esc(s.label_zh)}</b><small>${esc(s.hypothesis_zh)}</small>`, 'ie-school', draft.school_ids.includes(s.school_id))).join('');
  const active = e.active_studies.map(s => `<article class="ie-active" ${key(s.study_id)}>
    ${badge('研究中', 'mint')}<strong>${esc(s.topic_label_zh)}</strong>
    <progress value="${day - s.started_day}" max="${s.completes_day - s.started_day}"></progress>
    <small>${s.school_ids.length} 派 · ${s.budget_cr} Cr · 第 ${s.completes_day} 日结项</small>
    ${pick(['cancelStudy', s.study_id], '撤回并退款', 'danger')}</article>`).join('');
  return panel('lab', '多学派对照实验', `
    ${row(topics)}<div class="ie-schools">${schools}</div>
    <div class="ie-launch"><label>经费 ${field('study', 'budget_cr', draft.budget_cr, topic.min_budget_cr, null, 'number')} Cr</label>
    <label>周期 ${field('study', 'months', draft.months, 12, 60, 'number')} 月</label>
    <small aria-live="polite">${esc(preview.error || preview.card?.red_zh || preview.card?.green_zh || '立项推演中…')}</small>
    ${preview.error ? pick(['retry'], '重新推演') : ''}
    ${pick(['launch'], '启动对照实验', 'primary', null, !preview.ok || u.busy)}</div>
    <div>${active}</div>`, 'ie-lab');
}

const conditions = c => [c.food_ample ? '粮草充裕' : '粮草紧缺',
  ['低识字期', '中识字期', '高识字期'][c.literacy_tier], c.at_war ? '战时' : '和平期'].join(' · ');
const interval = (a, k) => signed(a[k + '_effect_bp']) + ' ± ' + percent(a[k + '_half_width_bp']);

function comparison(e, s) {
  const t = topicFor(e, s.topic_id);
  const metrics = [['quantity', t?.quantity_label_zh || '规模增长', '#f6cb78'], ['quality', t?.quality_label_zh || '质量增长', '#69edcd']];
  const span = Math.max(1, ...s.arms.flatMap(a => metrics.map(([k]) => Math.abs(a[k + '_effect_bp']) + a[k + '_half_width_bp'])));
  const chart = a => metrics.map(([k, label, color]) => {
    const x = 140 + 128 * a[k + '_effect_bp'] / span, w = 128 * a[k + '_half_width_bp'] / span;
    return `<div class="ie-effect"><small>${esc(label)}</small><b style="color:${color}">${interval(a, k)}</b>
      <svg ${key(k)} viewBox="0 0 280 26" aria-hidden="true">
      <path stroke="#516479" d="M6 13H274 M140 0V26"/>
      <path stroke="${color}" stroke-width="2" d="M${x-w} 6v14m0 -7h${2*w}m0 -7v14"/>
      <circle cx="${x}" cy="13" r="5" fill="${color}"/></svg></div>`;
  }).join('');
  return panel(s.study_id, esc(s.topic_label_zh), `<small>第 ${s.completed_month} 月 · ${conditions(s.condition)} · 中线为零，左右同尺度</small>
    <p>${esc(s.summary_zh)}</p><div class="ie-methods">${s.arms.map(a =>
    `<article ${key(a.school_id)}><strong>${esc(a.label_zh)}</strong>${chart(a)}
      ${badge(`财政成本 · ${a.cost_tier_zh} · ${a.fiscal_cost_cr} Cr`, 'gold')}
      ${pick(['adopt', s.topic_id, a.school_id], '采用该派方案 → 制度蓝图台', 'turquoise', null,
        !t?.schools.some(x => x.school_id === a.school_id))}</article>`).join('')}</div>`);
}

function academy(e, u, p, day) {
  const records = e.epistemic_archive.slice().reverse().map(o => {
    const t = topicFor(e, o.topic_id), school = t?.schools.find(s => s.school_id === o.arm_id);
    return `<article class="sc-record" ${key(o.obs_id)}><b>第 ${o.observed_month} 月 · ${esc(school?.label_zh || t?.label_zh || '历史课题')}</b>
      <small>仅适用于当时条件 · ${conditions(o.condition)}</small>
      ${row(badge((t?.quantity_label_zh || '规模') + ' ' + interval(o, 'quantity'), 'gold') +
        badge((t?.quality_label_zh || '质量') + ' ' + interval(o, 'quality'), 'mint') + badge(o.fiscal_cost_cr + ' Cr'))}</article>`;
  }).join('');
  return funding(e, u) + lab(e, u, p, day) + '<div class="ie-results">' +
    e.completed_studies.slice().reverse().map(s => comparison(e, s)).join('') + '</div>' +
    methods(e, u) + fold('observations', '历史实证档案与条件适用范围', records || '暂无已完成的实证研究。');
}

function domains(e, u) {
  return `<div class="ie-domains" ${key('domains')}>${e.domains_catalog.map(d => {
    const pilot = e.runtimes.some(r => r.domain === d.domain && r.lifecycle === 'piloting');
    const status = d.active_runtime_id ? '已颁布 ' + percent(d.series_reliability_bp) : pilot ? '试点中' : '待建制';
    return pick(['domain', d.domain], `<strong>${esc(d.short_zh)}</strong><small>${status}</small>`, '', d.domain === u.domain, false, d.summary_zh);
  }).join('')}</div>`;
}

function telemetry(e, domain) {
  let items;
  if (domain === 'research_and_talent') {
    const t = e.research_talent_telemetry || {};
    items = [['研究院在编', count(t.academy_research_pool || 0) + ' 人'], ['好奇心纯度', percent(t.curiosity_purity_bp || 5000)],
      ['巨企科研转化效率', percent(t.realized_research_talent_eff_bp || 10000)], ['失效诊断', t.active_failure_zh || '暂无告警']];
  } else if (domain === 'resource_consortium') {
    const t = e.resource_consortium_telemetry || {};
    items = [['参股封地', (t.participating_fiefs || 0) + ' 席'], ['上月实核原矿', count(Math.round((t.verified_ore_milli_last_month || 0) / 1000)) + ' 批'],
      ['累计入股比例', percent(t.cumulative_equity_transferred_bp || 0)], ['失效诊断', t.active_failure_zh || '暂无告警']];
  } else if (domain === 'corporate_governance') {
    const t = e.corporate_governance_telemetry || {};
    items = [['资本运行效率', percent(t.primary_kpi_bp || 10000)], ['串联可靠度', percent(t.series_reliability_bp || 0)],
      ['已运行月数', (t.months_operating || 0) + ' 月'], ['失效诊断', t.active_failure_zh || '暂无告警']];
  } else if (domain === 'military_organization') {
    const t = e.military_organization_telemetry || {};
    items = [['征募与指挥效率', percent(t.primary_kpi_bp || 10000)], ['上月净入役', count(t.secondary_metric_raw || 0) + ' 人'],
      ['串联可靠度', percent(t.series_reliability_bp || 0)], ['失效诊断', t.active_failure_zh || '暂无告警']];
  } else {
    const t = e.fiscal_administration_telemetry || {};
    items = [['行政财政保真度', percent(t.primary_kpi_bp || 10000)], ['覆盖星域', (t.secondary_metric_raw || 0) + ' 星'],
      ['串联可靠度', percent(t.series_reliability_bp || 0)], ['失效诊断', t.active_failure_zh || '暂无告警']];
  }
  return `<section class="ie-telemetry" ${key('tel-' + domain)}>${items.map(([k, v]) =>
    `<div ${key(k)}><small>${k}</small><b>${esc(v)}</b></div>`).join('')}</section>`;
}

function flow(links) {
  const chains = [];
  for (const l of links) {
    if (chains.at(-1)?.at(-1).actor_to_zh !== l.actor_from_zh) chains.push([]);
    chains.at(-1).push(l);
  }
  return chains.map(chain => {
    const actors = [chain[0].actor_from_zh, ...chain.map(l => l.actor_to_zh)];
    const x = i => 80 + 560 * i / chain.length;
    const nodes = actors.map((name, i) => `<g transform="translate(${x(i)} 36)">
      <circle r="25" fill="#0e1f31" stroke="#bb9956"/><path d="M0 -19L18 0 0 19 -18 0Z" stroke="#f9d791" fill="#372d27"/>
      <text y="6" fill="#ffe2a3" font-size="16">0${i + 1}</text>
      <text y="48" fill="#f5f0e7" font-weight="bold">${esc(name)}</text></g>`).join('');
    const arrows = chain.map((l, i) => {
      const center = (x(i) + x(i+1)) / 2;
      const color = l.is_bottleneck ? '#ff887b' : l.method_mounted ? '#64e3c8' : '#f6be68';
      return `<g fill="${color}" class="${l.is_bottleneck || !l.method_mounted ? 'ie-glow' : ''}">
        <text x="${center}" y="24" font-size="14">${esc(l.flow_label_zh)}</text>
        <path d="M${x(i)+29} 36H${x(i+1)-32}" stroke="${color}" stroke-width="2" ${l.method_mounted ? '' : 'stroke-dasharray="6 4"'}/>
        <path d="M${x(i+1)-27} 36l-12 -6v12Z"/>
        <rect x="${center-35}" y="44" width="70" height="24" rx="12" fill="#101a28" stroke="${color}"/>
        <text x="${center}" y="61">${percent(l.reliability_bp)}</text></g>`;
    }).join('');
    const chips = chain.map(l => {
      const name = esc(l.required_method_label_zh);
      const label = l.method_mounted ? '✓ ' + name : '⚠ 缺【' + name + '】';
      const hint = l.method_mounted ? ' · 卸下' : l.method_unlocked ? ' · 挂载' : ' · 攻关';
      return pick(['mount', l.required_method_id], label + `<small>${hint} →</small>`,
        l.is_bottleneck ? 'danger' : l.method_mounted ? 'turquoise' : 'royal', null, false, l.failure_label_zh);
    }).join('');
    return `<div class="ie-chain" ${key(chain[0].link_id)}>
      <svg ${key('actors')} viewBox="0 0 720 96" text-anchor="middle" font-size="16">${arrows}${nodes}</svg>
      <div class="ie-chips">${chips}</div></div>`;
  }).join('');
}

function axesStudio(e, d, draft) {
  const primary = d.primary_axes.slice(0, 4);
  const axis = a => `<article class="ie-axis" ${key(a.axis_id)}><b>${esc(a.label_zh)}</b>
    ${row(a.options.map(o => pick(['axis', a.axis_id, o.id], esc(o.label_zh), '',
      o.id === draft.axes[a.axis_id]?.primary)).join(''))}</article>`;
  const slots = primary.map(id => e.axes_catalog.find(a => a.axis_id === id)).filter(Boolean).map(axis).join('');
  const more = e.axes_catalog.filter(a => !primary.includes(a.axis_id)).map(axis).join('');
  const tray = e.methods_catalog.filter(m => m.unlocked).map(m =>
    pick(['mount', m.id], esc(m.short_zh), 'switch', draft.method_dag.nodes.includes(m.id))).join('');
  return panel('axes', '制度选择', slots + fold('axes-' + d.domain, '⚙ 展开全部九维精调', more) +
    row('<b>执行方法</b>' + (tray || pick(['page', 'academy'], '尚未解锁 · 前往科研院 →'))), 'ie-axes');
}

const pilotMonths = 6;
// Reserve precisely the quoted monthly commitment for this fixed-length pilot.
const pilotCap = quote => quote.estimated_monthly_cost_cr * pilotMonths;
const capital = s => s.planets.find(p => p.is_capital);
function decision(s, u, preview) {
  const q = preview.institution_preview;
  const saved = s.engineering.blueprints.some(b => b.version_id === q?.canonical_version_id);
  const status = preview.pending ? '推演中' : saved ? '已保存' : '草案';
  const disabled = !preview.ok || !q || u.busy;
  const risk = q?.links.find(l => l.is_bottleneck);
  return `<aside class="ie-panel ie-decision" ${key('decision')}>
    <h2>制度推演 ${badge(status, saved ? 'mint' : '')}</h2>
    <div class="ie-metrics" aria-live="polite" aria-busy="${!!preview.pending}">
      <div>理论潜力 <b>${q ? signed(q.theoretical_potential_low_bp) + ' ~ ' + signed(q.theoretical_potential_high_bp) : '—'}</b></div>
      <div>串联可靠度 <b>${q ? percent(q.series_reliability_bp) : '—'}</b></div>
    </div>
    <div class="ie-warning">${q ? `<b>最弱环节 · ${esc(risk?.label_zh || q.bottleneck_reason_zh)}</b>
      <p>${esc(q.has_unbounded_liability ? q.card.amber_zh : q.bottleneck_reason_zh)}</p>
      <small>各环节须依次成功，薄弱处会拖低整条链的可靠度。</small>` : esc(preview.error || '推演中…')}</div>
    <div class="ie-cost"><b>${status} · </b>${q ? `${q.estimated_monthly_cost_cr} Cr/月 · ${esc(capital(s)?.planet_name || '无首都')} · ${pilotMonths} 月
      ${q.has_unbounded_liability ? '无法封顶' : '封顶 ' + pilotCap(q) + ' Cr'}` : ''}</div>
    <div class="ie-actions">
      ${preview.error ? pick(['retry'], '重新推演') : pick(['save'], '保存蓝图', '', null, disabled || saved)}
      ${pick(['pilot'], '一键试行', 'primary', null, disabled || q?.has_unbounded_liability || !capital(s))}
      ${pick(['enact'], '正式颁布', 'royal', null, disabled, '全帝国施行，取代同一领域的现行制度')}
    </div></aside>`;
}

function blueprint(s, u, p) {
  const e = s.engineering, d = domainFor(e, u.domain), draft = designFor(u, d);
  const running = e.runtimes.filter(r => ['piloting', 'enacted'].includes(r.lifecycle)).map(r => {
    const pilot = r.lifecycle === 'piloting';
    const rolling = !pilot && Number(r.rollout_days_left || 0) > 0;
    const doneD = Math.max(0, Number(r.rollout_total_days || 0) - Number(r.rollout_days_left || 0));
    const totalD = Math.max(1, Number(r.rollout_total_days || 1));
    return `<article ${key(r.runtime_id)} class="ie-active">${badge(pilot ? '试点中' : rolling ? '跨星推行中' : '已颁布', rolling ? 'gold' : 'mint')}
      <strong>${esc(domainFor(e, r.domain)?.short_zh)}</strong>
      串联可靠度 ${percent(r.series_reliability_bp)}
      ${pilot ? '· 第 ' + r.completes_day + ' 日届满' : ''}
      ${rolling ? `· 已覆盖 ${r.rollout_planets_done || 1}/${r.rollout_planets_total || 1} 星 · 剩 ${r.rollout_days_left} 日 <progress value="${doneD}" max="${totalD}" style="width:90px;vertical-align:middle"></progress>` : ''}
      ${pick([pilot ? 'stop' : rolling ? 'cancelRollout' : 'retire', r.runtime_id], pilot ? '终止试点' : rolling ? '中止推行' : '废止制度', 'danger')}</article>`;
  }).join('');
  return `${domains(e, u)}${telemetry(e, d.domain)}
    <div class="ie-workbench" ${key('workbench')}>
      <div class="ie-editor" ${key(d.domain)}>
        ${panel('flows', esc(d.short_zh) + ' · 价值流向', flow(p.institution_preview?.links || d.flow_links), 'ie-flow')}
        ${axesStudio(e, d, draft)}
        ${panel('running', '试点与现行制度 ' + pick(['council'], '前往皇家议事厅'), running || '<small>暂无运行中的制度。</small>')}
      </div>${decision(s, u, p)}
    </div>`;
}

export function engineeringInput(input, ctx) {
  const { kind, id } = input.dataset, u = ctx.uiState.engineering;
  const value = input.valueAsNumber;
  if (kind === 'target') {
    u.target = id;
    u.vision = { ...u.vision, [id]: value * 100 };
  } else if (kind === 'fund') u.budgets = { ...u.budgets, [id]: value };
  else if (kind === 'study') u.studies[u.topic][id] = Number.isFinite(value) ? value : '';
  ctx.rerender();
}

// Capture one reviewed version, including its rules revision, across the save acknowledgement.
function commitDesign(action, ctx, s) {
  const state = ctx.uiState, u = state.engineering, p = state.previews.blueprint;
  const q = p.institution_preview;
  if (!q || !p.ok || u.busy) return;
  const blueprint_version_id = q.canonical_version_id;
  const saved = s.engineering.blueprints.some(b => b.version_id === blueprint_version_id);
  const next = action === 'pilot' ? {
    type: 'start_institution_pilot', blueprint_version_id, planet_id: capital(s).planet_id,
    months: pilotMonths, authorized_exposure_cap_cr: pilotCap(q),
  } : action === 'enact' ? {
    type: 'submit_institution_for_enactment', blueprint_version_id, scope_kind: 'empire_wide', rules_rev: u.previewRevision,
  } : null;
  const finish = () => {
    u.busy = false;
    if (!state.destroyed) ctx.rerender();
  };
  const proceed = () => {
    if (!next || !ctx.sendCmd({ ...next, idempotency_key: requestId() }, finish)) finish();
  };
  u.busy = true;
  if (saved) proceed();
  else if (!ctx.sendCmd({ ...p.cmd, idempotency_key: requestId() }, rec => {
    if (rec.ok && !state.destroyed) proceed();
    else finish();
  })) finish();
}

export function engineeringAction([action, a, b], stage, ctx) {
  const state = ctx.uiState, u = state.engineering, s = ctx.getView().society, e = s.engineering;
  const previous = u.page;
  const send = ctx.sendCmd;
  u.highlight = null;
  switch (action) {
    case 'page': u.page = a; break;
    case 'retry': u.signature = null; break;
    case 'target': u.target = a; break;
    case 'vision': {
      const changes = u.vision;
      const target_profile = Object.fromEntries(e.observable_behavior_radar.map(r => [r.axis_id, changes[r.axis_id] ?? r.ideal_bp]));
      send({ type: 'set_cultural_vision', target_profile }, r => {
        if (r.ok && u.vision === changes) u.vision = {};
      });
      break;
    }
    case 'research':
    case 'topic': u.topic = a; u.page = 'academy'; break;
    case 'preset':
      u.budgets = Object.fromEntries(e.disciplines.map(d => [d.id, Math.min(a, d.max_monthly_budget_cr)]));
      break;
    case 'fund': {
      const changes = u.budgets;
      const discipline_budgets = Object.fromEntries(e.disciplines.map(d => [d.id, changes[d.id] ?? d.monthly_budget_cr]));
      send({ type: 'set_social_research_plan', discipline_budgets, active_method_id: e.active_method_focus }, r => {
        if (r.ok && u.budgets === changes) u.budgets = {};
      });
      break;
    }
    case 'focus':
      send({ type: 'set_social_research_plan', discipline_budgets: {}, active_method_id: e.active_method_focus === a ? null : a });
      break;
    case 'school': {
      const study = u.studies[u.topic];
      study.school_ids = toggle(study.school_ids, a);
      break;
    }
    case 'launch':
      if (state.previews.academy.ok && !u.busy) {
        u.busy = send({ ...state.previews.academy.cmd, idempotency_key: requestId() }, () => {
          u.busy = false;
          if (!state.destroyed) ctx.rerender();
        });
      }
      break;
    case 'cancelStudy': send({ type: 'cancel_social_study', study_id: a }); break;
    case 'domain': u.domain = a; u.page = 'blueprint'; break;
    case 'adopt': {
      const topic = topicFor(e, a), school = topic.schools.find(x => x.school_id === b);
      u.domain = topic.domain;
      u.page = 'blueprint';
      delete u.designs[u.domain];
      const draft = designFor(u, domainFor(e, u.domain));
      for (const [id, primary] of Object.entries(school.recommended_axes)) draft.axes[id] = { primary };
      draft.method_dag.nodes = school.recommended_methods.filter(id => methodFor(e, id)?.unlocked);
      break;
    }
    case 'axis': u.designs[u.domain].axes[a] = { primary: b }; break;
    case 'mount': {
      const dag = u.designs[u.domain].method_dag;
      if (methodFor(e, a)?.unlocked || dag.nodes.includes(a)) dag.nodes = toggle(dag.nodes, a);
      else {
        u.highlight = a;
        u.page = 'academy';
      }
      break;
    }
    case 'save':
    case 'pilot':
    case 'enact': commitDesign(action, ctx, s); break;
    case 'stop': send({ type: 'cancel_institution_pilot', pilot_id: a }); break;
    case 'cancelRollout': send({ type: 'cancel_institution_rollout', runtime_id: a }); break;
    case 'retire': send({ type: 'retire_institution', institution_id: a }); break;
    case 'council': ctx.openCouncil(); return true;
    default: return false;
  }
  ctx.rerender();
  if (previous !== u.page) window.scrollTo(0, 0);
  if (u.highlight) {
    const control = stage.querySelector('.ie-methods .chosen button');
    control?.focus({ preventScroll: true });
    control?.scrollIntoView({ block: 'center' });
  }
  if (action === 'target') stage.querySelector('.ie-vision .chosen input')?.focus();
  return true;
}
