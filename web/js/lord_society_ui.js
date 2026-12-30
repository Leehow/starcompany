// All selections and unsent drafts are local to one mounted Lord seat.
// Persisted policy, channels, risk and diagnostics come from the room.
import { LORD_ART, RESOURCE_ZH } from './lord_art.js';
import { vanguardPortrait } from './vanguard_wargear_ui.js';
import { renderPortraitMedallionSvg } from './noble_portraits.js';
import { esc, key, art, badge, row, group, fold, button } from './lord_society_controls.js';
import { renderEngineering, engineeringAction, engineeringInput, syncEngineering, routeLinks } from './lord_institution_ui.js';

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function fmtBp(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function fmtPop(persons) {
  const n = num(persons, 0);
  const a = Math.abs(n);
  if (a >= 100_000_000) return `${(n / 100_000_000).toFixed(2)}亿`;
  if (a >= 10_000) return `${(n / 10_000).toFixed(1)}万`;
  if (a >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(Math.round(n));
}

const SECTOR_ZH = {
  mining: '矿业开采',
  energy_grid: '电网能源',
  agri_food: '星际农产',
  rare_gas: '星云采气',
  heavy_alloy: '重工冶金',
  hi_tech: '精密高科',
  light_consumer: '轻工民生',
  luxury_atelier: '奢华精品',
  machine_works: '机械制造',
  ordnance_works: '军工武备',
  ai_compute: '智脑算力',
};
export function renderCorpSovereignTitleBannerHtml(view) {
  const soc = view?.society;
  if (!soc || !soc.sovereign_grand_title_zh) return '';
  const mono = Array.isArray(soc.capital_monopoly_sectors) ? soc.capital_monopoly_sectors : [];
  return `
    <div class="v2-card" data-morph-key="corp-sovereign-society-banner" style="border-color:rgba(245,158,11,0.42);padding:10px 12px;margin-bottom:10px">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px">
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
          <span class="v2-pill v2-pill-gold">👑 御号通告</span>
          <strong style="color:#fef3c7;font-size:13px">${esc(soc.sovereign_grand_title_zh)}</strong>
          ${soc.living_deity_proclaimed ? '<span class="v2-pill v2-pill-danger">⚡ 活体真神宣称</span>' : ''}
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-cyan">政体：${esc(soc.emergent_regime_zh || '星际封建君主专制')}</span>
          ${mono.length > 0 ? `<span class="v2-pill v2-pill-warn">首都专营：${esc(mono.map(s => SECTOR_ZH[s] || s).join(' / '))}</span>` : ''}
        </div>
      </div>
      ${soc.active_compact_summary_zh && mono.length > 0 ? `<div class="v2-muted" style="font-size:11.5px;margin-top:5px">${esc(soc.active_compact_summary_zh)}</div>` : ''}
    </div>
  `;
}

const pct = v => `${num(v) / 100}%`;
const command = (cmd, label, cls) => button(['cmd', cmd], label, cls);
function picks(args, choices, selected) {
  return choices.map(([v, label]) => button([...args, v], esc(label), '', v === selected)).join('');
}
function amount(field, label, value, min, max) {
  return `<label class="sc-field">${label}<input type="number" required min="${min}" max="${max}" value="${esc(value)}" data-soc-field="${field}"></label>`;
}
const layers = [
  [
    'ontology_faith',
    '信仰本体',
    '世界观底色 · 慢演化',
    '#dcc1ff',
    'M12 2 22 12 12 22 2 12Z M3 12Q12 3 21 12Q12 21 3 12Z M12 9v6M9 12h6',
  ],
  [
    'culture_epistemology',
    '文化求知',
    '教育与风尚 · 中演化',
    '#7ce6db',
    'M12 8Q8 4 2 5V18Q8 17 12 21Q16 17 22 18V5Q16 4 12 8V21 M12 1V4M6 9l3 1M18 9l-3 1',
  ],
  [
    'political_ideology',
    '政治思潮',
    '权力合法性 · 较快',
    '#9cc6ff',
    'M12 2v18M6 21h12M3 7l9-3 9 3M5 7l-4 8h8ZM19 7l-4 8h8Z',
  ],
  [
    'institutional_decree',
    '治理政令',
    '直接国策 · 立竿见影',
    '#ffcf80',
    'M4 3h15q4 0 2 5h-4M5 3v14M17 18V5q0-2 2-2M2 17h12q0 5 5 4H6q-4 0-4-4ZM8 8h6M8 12h5',
  ],
];
const exclusions = {
  cosmology_root: '宇宙观',
  economic_order: '经济秩序',
  labor_mobility: '劳工流动',
  epistemic_access: '求知权',
  legitimacy_compact: '法统',
};
function crest(path) {
  return `<svg ${key(path)} class="sc-crest" viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">
    <circle cx="16" cy="16" r="15" opacity=".45"/><path transform="translate(4 4)" stroke-width="1.45" d="${path}"/></svg>`;
}

export function createSocietyUiState() {
  return {
    subTab: 'chamber',
    engineering: { page: 'portrait', designs: {}, studies: {}, vision: {}, budgets: {} },
    charterDraft: null,
    force: false,
    previews: {},
    selected: null,
    clauses: [],
    gallery: null,
    registering: false,
    fields: {
      survey: '',
      surveyCost: 80,
      scope: 'empire_wide',
      budget: 40,
      target: '',
      control: '',
      mode: 'within_planet_cohort_split',
      cost: 140,
      months: 4,
      sweetener: 120,
      expiry: 60,
    },
    safety: {},
    compact: {
      monopoly_sectors: ['hi_tech'],
      preferred_pool_cap_bp: 3000,
      governor_rebate_bp: 1200,
      residual: 1000,
      periphery_labor_attachment: true,
      customs_ideology_quarantine: true,
    },
  };
}

function capital(s) {
  return s.planets.find(p => p.is_capital) || s.planets[0];
}
function planetLabel(s, id) {
  return s.planets.find(p => p.planet_id === id)?.planet_name || '远星';
}
function planetPicks(s, field, value, exclude) {
  return picks(
    ['field', field],
    s.planets.filter(p => p.planet_id !== exclude).map(p => [p.planet_id, (p.is_capital ? '★ ' : '') + p.planet_name]),
    value,
  );
}
function idea(s, id) {
  const version = s.practice_versions[id];
  const base = s.practice_catalog.find(p => p.id === (version?.base_practice_id || id));
  if (!base) return null;
  return {
    ...base,
    id,
    base: base.id,
    amendments: version?.amendments || [],
    name: version?.label_zh || base.label_zh,
    order: s.steer_orders[id],
    adopted: s.planets.some(pl => pl.adoptions[id]?.x_bp > 0),
    adoption: capital(s)?.adoptions[id],
    pilot: s.active_pilots.some(p => p.version_id === id),
  };
}
function status(p) {
  const order = { enact_decree: '📜 政令中', catalyze: '🌱 推广中', suppress: '🛡 压制中' }[p.order?.posture];
  return badge(order || (p.pilot ? '🧪 试点中' : p.adopted ? '🌿 民间' : '草案'), order ? 'gold' : 'mint');
}
function adoption(p) {
  const x = p.adoption?.x_bp || 0,
    r = p.adoption?.r_bp || 0;
  return `<span class="sc-adopt" title="首都采纳 ${fmtBp(x)} · 抵制 ${fmtBp(r)}">
    <span>${fmtBp(x)}</span><span class="sc-track"><i style="width:${pct(x)}"></i><em style="left:${pct(r)}"></em></span>
    <span>${fmtBp(r)}</span></span>`;
}
function ideaCard(p, u, layer, gallery = false) {
  const exclusive = p.exclusive_group ? badge(`${exclusions[p.exclusive_group] || '同类'}互斥`) : '';
  return button(
    ['idea', p.id],
    `<span class="sc-card-name">${crest(layer[4])}${esc(p.name)}${gallery ? exclusive : status(p)}</span>
    ${gallery ? '' : adoption(p)}<span class="sc-chips">${p.effect_chips_zh
      .slice(0, 3)
      .map(c => badge(c))
      .join('')}</span>`,
    'sc-idea',
    u.selected === p.id,
    false,
    p.effect_chips_zh.join(' · '),
  );
}
function tiers(s, u, cards) {
  return layers
    .map((layer, i) => {
      const [id, title, subtitle, color, path] = layer;
      const expanded = u.gallery === id;
      return `<section class="sc-tier" ${key(id)} style="--accent:${color}">
      <header>${crest(path)}<div><b>${title}</b><small>${subtitle}</small></div><span>0${i + 1}</span></header>
      <div class="sc-slots">${cards
        .filter(p => p.layer === id)
        .map(p => ideaCard(p, u, layer))
        .join('')}
      ${button(['gallery', id], expanded ? '− 收起本层' : '＋ 探索本层思潮', 'sc-add', expanded)}</div>
      ${
        expanded
          ? `<div class="sc-gallery" ${key('gallery-' + id)}>${s.practice_catalog
              .filter(p => p.layer === id)
              .map(p => ideaCard(idea(s, p.id), u, layer, true))
              .join('')}</div>`
          : ''
      }
    </section>`;
    })
    .join('');
}
function verdict(result) {
  if (!result) return '';
  if (result.pending) return badge('推演中…');
  if (result.error) return badge(result.error, 'red');
  const card = result.card;
  return `<div class="sc-verdict" ${key('verdict')}>
    ${[
      ['green', '收益'],
      ['red', '阻力'],
      ['amber', '代价'],
      ['white', '建议'],
    ]
      .map(([color, label]) => `<div class="${color}"><b>● ${label}</b>${esc(card[color + '_zh'])}</div>`)
      .join('')}</div>
    ${(result.warnings_zh || []).map(w => badge(w, 'red')).join('')}`;
}
function pilotTarget(s, f) {
  return s.planets.find(p => p.planet_id === f.target)?.planet_id || capital(s)?.planet_id;
}
function controlPlanet(s, f, target) {
  return (
    s.planets.find(p => p.planet_id === f.control && p.planet_id !== target) ||
    s.planets.find(p => p.planet_id !== target)
  );
}
function dock(s, u, p) {
  const f = u.fields,
    target = pilotTarget(s, f),
    pilot = u.previews.pilot;
  const control = controlPlanet(s, f, target);
  const layer = layers.find(l => l[0] === p.layer) || layers[3];
  const changed = !sameClauses(p.amendments, u.clauses);
  return `<aside class="sc-panel sc-desk" ${key('desk')} style="--accent:${layer[3]}">
    <div class="sc-selected" ${key(p.id)}>${art(LORD_ART.charter)}
      ${row(crest(layer[4]) + badge(layer[1]) + status(p) + (p.order && p.pilot ? badge('试点中', 'mint') : ''))}<h2>${esc(p.name)}</h2>
      <div class="sc-between"><small>首都 · 采纳</small><small>抵制</small></div>${adoption(p)}
      <div title="${esc(p.effect_chips_zh.join(' · '))}">${row(
        p.effect_chips_zh
          .slice(0, 3)
          .map(c => badge(c))
          .join('') +
          p.ascension_tags
            .map(id => (s.ascension_routes[id] ? badge('✦ ' + s.ascension_routes[id].label_zh, 'gold') : ''))
            .join(''),
      )}</div>
    </div>
    <div class="sc-actions" ${key('decisions')}>
      ${button(['steer', 'enact_decree'], changed ? '📜 应用条款并颁布政令' : '📜 颁布政令', 'primary wide', null, u.registering)}
      ${button(['steer', 'catalyze'], '🌱 温和推广', '', null, u.registering)}
      ${button(['steer', 'suppress'], '🛡 压制', '', null, u.registering)}
      ${button(['pilot'], changed ? '🧩 应用条款并重测' : '🧪 一键评估与试点', 'wide turquoise', null, !target || u.registering || pilot?.pending)}
      ${p.order ? button(['steer', 'suspend'], '⏸ 撤销引导', 'wide') : ''}
    </div>
    <div class="sc-result" ${key('pilot-result')} aria-live="polite">${verdict(pilot)}
      ${
        pilot?.ok
          ? row(
              badge(planetLabel(s, pilot.cmd.treatment_planet_id)) +
                badge(pilot.estimated_cost + ' Cr · ' + pilot.cmd.months + ' 个月'),
            ) + button(['launch'], '🚀 正式启动试点', 'primary wide')
          : ''
      }</div>
    <div class="sc-between"><h3>🧩 附加条款</h3>${changed ? badge('待应用', 'gold') : ''}</div>
    <div class="sc-clauses" ${key('clauses')}>${s.amendment_catalog
      .map(a =>
        button(
          ['clause', a.id],
          esc(a.label_zh.split('（')[0]),
          '',
          u.clauses.includes(a.id),
          u.registering,
          a.summary_zh,
        ),
      )
      .join('')}</div>
    <div class="sc-result" ${key('clause-summary')}>${s.amendment_catalog
      .filter(a => u.clauses.includes(a.id))
      .map(a => `<small>${esc(a.summary_zh)}</small>`)
      .join('')}</div>
    ${fold(
      'scope',
      '⚙ 自定义范围、预算与试点',
      row(p.effect_chips_zh.map(c => badge(c)).join('')) +
        group(
          '政令范围',
          picks(
            ['field', 'scope'],
            [
              ['empire_wide', '全帝国'],
              ['capital_core', '仅首都'],
              ['periphery_fiefs', '边疆封地'],
            ],
            f.scope,
          ),
        ) +
        amount('budget', '月上限 Cr', f.budget, 0, 1000000) +
        group('试点星球', planetPicks(s, 'target', target)) +
        group(
          '试点方式',
          picks(
            ['field', 'mode'],
            [
              ['within_planet_cohort_split', '同星分区'],
              ['cross_planet_matched', '跨星对照'],
              ['single_planet_descriptive', '单星观察'],
            ],
            f.mode,
          ),
        ) +
        (f.mode === 'cross_planet_matched'
          ? group('对照星球', planetPicks(s, 'control', control?.planet_id, target) || badge('暂无对照星'))
          : '') +
        row(amount('cost', '试点 Cr', f.cost, 40, 5000) + amount('months', '月数', f.months, 2, 6)),
    )}
  </aside>`;
}

function horizon(s) {
  return `<section ${key('horizon')}><h2>✦ 飞升星图</h2><div class="sc-horizon">
    ${Object.values(s.ascension_routes)
      .map(r => {
        const targets = s.ascension_targets?.[r.route_id];
        const metrics = [
          ['跨层共振', r.tag_coverage_bp],
          ['物质承载', r.material_coverage_bp],
          ['持续月数', r.sustained_months],
        ];
        return `<article ${key(r.route_id)}>${art(LORD_ART[r.route_id] || LORD_ART.cartography)}
        <div class="sc-between"><h3>${esc(r.label_zh)}</h3>${badge(r.proclaimed ? '已开启飞升' : r.eligible ? '就绪' : '孕育中', r.proclaimed || r.eligible ? 'mint' : '')}</div>
        ${metrics
          .map(
            ([label, value], i) => `<label>${label}<progress value="${value}" max="${targets?.[i] || 1}"></progress>
          ${i === 2 ? `${value}/${targets?.[i] ?? '—'}` : pct(value)}</label>`,
          )
          .join('')}
        <div class="sc-between">${badge('⚠ 反噬 ' + pct(r.blowback_pressure_bp), 'gold')}${badge(`共振 ${r.covered_layers} 层`)}</div>
        ${r.proclaimed
          ? `<div class="sc-between">${badge(`✦ 已于第 ${r.proclaimed_month ?? 0} 月跨入飞升纪元`, 'mint')}</div>`
          : r.eligible
            ? `<div class="sc-row" style="margin-top:6px">${button(['cmd', { type: 'proclaim_ascension', route_id: r.route_id }], `✨ 正式开启「${esc(r.label_zh)}」`, 'primary')}</div>`
            : ''}
        ${routeLinks(s.engineering, r.route_id)}
        ${r.blockers_zh.length && !r.proclaimed ? fold('route-' + r.route_id, '未达条件', r.blockers_zh.map(t => esc(t.replace(/(\d+)\/(\d+) bp/g, (_, a, b) => pct(a) + '/' + pct(b)))).join('<br>')) : ''}
      </article>`;
      })
      .join('')}</div></section>`;
}
function archives(s) {
  const stratum = [
    ['unskilled', '普工'],
    ['literate', '识字'],
    ['skilled', '技工'],
    ['researcher', '学者'],
  ];
  const name = id => esc(idea(s, id)?.name || '旧思潮');
  const evidence = {
    within_planet_split: '同星分区',
    cross_planet_di_d: '跨星对照',
    descriptive_only: '单星观察',
    confounded: '受到干扰',
  };
  return (
    fold(
      'strata',
      '各星人口阶层与典籍印务分配',
      s.planets
        .map(
          p => `<div class="sc-record" ${key(p.planet_id)}>
    <div class="sc-between"><b>${esc(p.planet_name)}</b>${badge('印务 ' + pct(p.cultural_media_share_bp))}</div>
    <div class="sc-strata">${stratum.map(([id, label]) => `<i title="${label} ${fmtPop(p.strata[id])}" style="flex:${p.strata[id]}"></i>`).join('')}</div>
    <div class="sc-between">${row(stratum.map(([id, label]) => badge(label + ' ' + fmtPop(p.strata[id]))).join(''))}
      ${row([0, 2000, 4000, 6000].map(v => button(['cmd', { type: 'set_civic_line_directive', planet_id: p.planet_id, cultural_media_share_bp: v }], pct(v), '', v === p.cultural_media_share_bp)).join(''))}
    </div></div>`,
        )
        .join(''),
    ) +
    fold(
      'archive',
      '活跃试点、结项报告与调研档案',
      [
        ...s.active_pilots.map(
          p => `<div class="sc-record sc-between" ${key(p.pilot_id)}>🧪 ${name(p.version_id)} · ${esc(planetLabel(s, p.treatment_planet_id))} · 第 ${p.completes_day} 日届满
        ${command({ type: 'cancel_social_pilot', pilot_id: p.pilot_id }, '中止试点', 'danger')}</div>`,
        ),
        ...s.pilot_reports
          .slice()
          .reverse()
          .map(
            p => `<div class="sc-record" ${key(p.pilot_id)}>📖 ${name(p.version_id)} · ${esc(planetLabel(s, p.treatment_planet_id))}
        ${row(badge(evidence[p.evidence_grade] || '实测') + badge('技工净变 ' + p.did_skilled_delta) + badge('采纳净变 ' + pct(p.did_adoption_delta_bp)) + badge('抵制 ' + pct(p.observed_resist_bp)))}</div>`,
          ),
        ...s.surveys
          .slice()
          .reverse()
          .map(
            r => `<div class="sc-record" ${key(r.survey_id)}>🔍 ${esc(r.summary_zh)} ${badge(r.completed ? '已结案' : '调研中')}
        ${!r.completed ? command({ type: 'cancel_social_survey', survey_id: r.survey_id }, '✕ 取消调研', 'danger') : ''}
        ${r.discovered_sparks.map(id => name(id)).join(' · ')}</div>`,
          ),
      ].join('') || badge('暂无档案'),
    )
  );
}

export function renderLordIdeologyTabHtml(view, u, ctx) {
  const s = view.society;
  if (!s?.is_lord_view) return '';
  if (!s.engineering) return `<main class="sc-studio" ${key('ideology')}>${culture(s, u)}${horizon(s)}</main>`;
  syncEngineering(view, ctx, preview);
  return `<main class="sc-studio sc-engineering" ${key('ideology')}>
    ${renderEngineering(view, u, () => culture(s, u), () => horizon(s))}</main>`;
}

function culture(s, u) {
  if (!s.practice_catalog.length) return '';
  const ids = new Set([
    ...Object.keys(s.practice_versions),
    ...Object.keys(s.steer_orders),
    ...s.active_pilots.map(p => p.version_id),
    ...s.planets.flatMap(p => Object.keys(p.adoptions).filter(id => p.adoptions[id].x_bp)),
  ]);
  if (!u.selected || !idea(s, u.selected)) {
    const current = Object.values(s.steer_orders).find(o => o.posture === 'enact_decree' && idea(s, o.version_id));
    u.selected =
      current?.version_id ||
      s.practice_catalog.find(p => p.layer === layers[3][0] && ids.has(p.id))?.id ||
      s.practice_catalog.find(p => p.layer === layers[3][0])?.id ||
      s.practice_catalog[0].id;
    u.clauses = [...idea(s, u.selected).amendments];
    u.previews.pilot = null;
  }
  ids.add(u.selected);
  const cards = [...ids].map(id => idea(s, id)).filter(Boolean);
  const decrees = Object.values(s.steer_orders).filter(o => o.posture === 'enact_decree').length;
  const target = s.planets.find(p => p.planet_id === u.fields.survey) || capital(s);
  return `<header class="sc-hero" ${key('hero')}>${art(LORD_ART.cartography)}
      <h1>✦ 帝国主体思想设计器</h1>
      ${row(badge('生效政令 ' + decrees, 'gold') + badge('进行中试点 ' + s.active_pilots.length, 'mint') + badge('飞升倾向 · ' + (s.leading_route_zh || '未显现')))}
      ${row(button(['survey'], '🔍 派调研团', 'primary', null, !target) + badge((target?.planet_name || '暂无领地') + ' · ' + u.fields.surveyCost + ' Cr'))}
      ${fold('survey', '调研安排', planetPicks(s, 'survey', target?.planet_id) + amount('surveyCost', '经费 Cr', u.fields.surveyCost, 20, 2000))}
    </header>
    <div class="sc-layout" ${key('studio')}><div class="sc-tiers">${tiers(s, u, cards)}</div>${dock(s, u, idea(s, u.selected))}</div>
    ${archives(s)}`;
}
export const renderLordSocietyTabHtml = renderLordIdeologyTabHtml;

const executive = [
  ['crown', '👑 皇权直理'],
  ['cabinet', '💼 御前内阁'],
  ['assembly', '🏛 议会执政'],
];
const speakers = [
  ['crown', '君主主持'],
  ['procedural', '中立议长'],
  ['chancellor', '议会首辅'],
];
const sources = [
  ['hereditary', '世袭贵族'],
  ['court', '御前廷臣'],
  ['merit', '科举贤能'],
  ['majority', '议会多数'],
  ['machine', '硅基协理'],
];
const offices = [
  ['chancellor', '帝国宰相', 33, 'hereditary'],
  ['treasurer', '财政大臣', 2, 'court'],
  ['marshal', '兵部元帅', 68, 'hereditary'],
  ['academy', '文教尚书', 1, 'merit'],
  ['machine', '硅基协理', 127, 'machine'],
];
const chambers = [
  ['noble_houses', '贵族上院', '⚜', '#eac179'],
  ['literate_citizens', '识字公民下院', '✧', '#65ebca'],
  ['industrial_guilds', '产业行会院', '⚙', '#84bef8'],
  ['estates_tripartite', '三级等级院', '🏛', '#c6aaff'],
];
const domains = [
  [1, '地方内政'],
  [2, '税政预算'],
  [4, '宣战媾和'],
  [32, '封臣分封'],
  [16, '宪章修订'],
  [64, '船厂管制'],
];
const actors = { crown: '皇权', cabinet: '内阁', assembly: '议会', none: '无' };
const roles = { propose: '提案', approve: '批准', execute: '执行', veto: '否决' };
const goods = [
  ['food', '🌾 粮食'],
  ['energy', '⚡ 能源'],
  ['machinery', '⚙ 机械'],
  ['armaments', '🛡 武备'],
  ['cultural_media', '📜 典籍'],
];
const laureates = [
  ['grand_philosopher', '首席大哲学家', '理论求索'],
  ['laureate_of_letters', '桂冠大文学家', '思潮传播'],
  ['chief_savant', '皇家大科学家', '产业科研'],
  ['master_artisan', '绝世大艺术家', '宫廷声望'],
];
const halls = [
  ['chamber', '🏛 议事厅与宪章'],
  ['wings', '🎭 圣殿与桂冠殿堂'],
];
const presetLabels = ['👑 皇权独裁', '⚜ 大贵族内阁', '⚖ 君主立宪两院', '🏛 议会共和'];
const chamberInfo = c => chambers.find(([id]) => id === c.franchise);
const houses = view => (view.governance?.houses || []).filter(h => h.polity_id === view.society.polity_id);
const dots = n => `<span class="sc-dots" aria-hidden="true">${'●'.repeat(n)}</span>`;

function renderCouncilChamberSvg(s, u, ch) {
  const c = s.council,
    p = u.previews.charter;
  const seats = ch.minister_seats,
    wings = ch.chambers;
  const title = u.charterDraft ? p?.emergent_regime_zh || '待推演' : s.emergent_regime_zh;
  const channels = u.charterDraft ? (p?.projected_total_channels ?? '—') : c.total_channels;
  const rings = c.silicon_coprocessor_online;
  // Only page geometry lives here. The allocation and totals come from the room.
  const span = 580 / Math.max(wings.length, 1);
  const width = 558 / Math.max(seats.length, 1);
  return `<div class="sc-blueprint" ${key('blueprint')}>
    ${art(LORD_ART.council)}
    <svg viewBox="0 0 680 326" role="img" aria-label="${esc(title)} · ${channels} 条政务通道" ${key('hall-svg')}>
      <defs>
        <radialGradient id="sc-halo"><stop stop-color="#ffca65" stop-opacity=".58"/><stop offset="1" stop-color="#c5872f" stop-opacity="0"/></radialGradient>
        <pattern id="sc-grid" width="22" height="22" patternUnits="userSpaceOnUse"><path d="M22 0H0V22" fill="none" stroke="#ffdd96" opacity=".08"/></pattern>
      </defs>
      <rect width="680" height="326" fill="url(#sc-grid)"/>
      <g fill="none" stroke="#dfbd79" opacity=".65">
        <path d="M340 8V282M24 81H656M40 48Q340 294 640 48M24 60Q340 339 656 60" stroke-dasharray="3 6"/>
        <path d="M32 118Q340 388 648 118M32 126Q340 396 648 126M32 142Q340 412 648 142"/>
        <path d="M30 135Q340 405 650 135" stroke-width="7" stroke-dasharray="3 5"/>
        ${Array.from({ length: 13 }, (_, i) => `<path d="M340 88L${64 + i * 46} ${240 - (i - 6) ** 2 * 2}" opacity=".34"/>`).join('')}
      </g>
      <circle cx="340" cy="56" r="${s.living_deity_proclaimed ? 120 : 74}" fill="url(#sc-halo)"/>
      ${rings ? '<g stroke="#69ddff" fill="none"><ellipse cx="340" cy="52" rx="60" ry="28"/><ellipse cx="340" cy="52" rx="72" ry="37"/></g>' : ''}
      <g fill="${ch.executive_source === 'crown' ? '#ffe6a3' : '#cda869'}" stroke="#ffe7ac">
        <path d="M318 39l13 9 9-18 9 18 13-9-5 20h-34Z M322 63h36M316 67h48"/>
        <path d="M340 14l2 6 6 2-6 2-2 6-2-6-6-2 6-2Z"/>
      </g>
      <text x="340" y="91">${s.living_deity_proclaimed ? '活神玉座' : '帝国玉座'}</text>
      ${seats
        .map((a, i) => {
          const x = 61 + width * (i + 0.5),
            y = 154 - 46 * ((x - 340) / 279) ** 2;
          return `<g transform="translate(${x} ${y})" ${key(a.seat_id)}>
          <title>${esc(a.title_zh)} · ${esc(a.holder_name_zh || '虚席')}</title>
          <circle r="22" fill="#151020" stroke="${a.holder_id ? '#82ebce' : '#edc986'}" stroke-width="2"/>
          <text y="6">${esc(a.holder_name_zh?.[0] || '空')}</text>
          <text y="44" class="sc-small">${esc(seats.length > 5 ? a.title_zh.slice(-4) : a.title_zh)}</text></g>`;
        })
        .join('')}
      ${wings
        .map((w, i) => {
          const [, name, icon, color] = chamberInfo(w);
          const x = 50 + span * (i + 0.5),
            y = 260 - 36 * ((x - 340) / 270) ** 2;
          return `<g transform="translate(${x} ${y})" ${key(w.chamber_id)}>
          <path d="M${-span / 2 + 7} -15 Q0 3 ${span / 2 - 7} -15" stroke="${color}" fill="none" stroke-width="7" stroke-dasharray="6 3"/>
          <rect x="-68" y="-2" width="136" height="30" fill="#171321" rx="15" stroke="${color}"/>
          <text y="18" style="fill:${color}" class="sc-small">${icon} ${name}</text></g>`;
        })
        .join('')}
      <text x="340" y="314">政务通道 ${channels} · ${u.charterDraft ? '预览' : '当前'} · ${esc(title)}</text>
    </svg>
    ${seats.length ? '' : button(['open', 'cabinet'], '＋ 开启内阁席位', 'sc-callout cabinet')}
    ${wings.length ? '' : button(['open', 'assembly'], '＋ 开启议会', 'sc-callout assembly')}
    </div>`;
}
function presets(c) {
  return `<div class="sc-presets" ${key('presets')}>${c.presets
    .map(({ charter: ch, active, channels }, i) =>
      button(
        ['preset', i],
        `${art([LORD_ART.throne, LORD_ART.court, LORD_ART.charter, LORD_ART.council][i])}
      <b>${presetLabels[i]} ${active ? badge('现行', 'mint') : ''}</b>
      <span>通道 ${channels} · 大臣 ${ch.minister_seats.length} · 议院 ${ch.chambers.length}</span>
      <small>${ch.authority_rules.some(r => r.veto === 'crown') ? '皇权否决' : '无否决权'}</small>`,
        'sc-preset',
        active,
      ),
    )
    .join('')}</div>`;
}
function ruleFor(ch, bit) {
  return (
    ch.authority_rules.find(r => r.domain_bit === bit) || {
      domain_bit: bit,
      propose: 'crown',
      approve: 'crown',
      execute: 'crown',
      veto: 'none',
      veto_timeout_months: 1,
    }
  );
}
function matrix(ch) {
  const choices = Object.keys(actors).filter(
    a => (a !== 'cabinet' || ch.minister_seats.length) && (a !== 'assembly' || ch.chambers.length),
  );
  return fold(
    'routing',
    '分域权责明细',
    `<div class="sc-matrix">
    <b>职权</b>${Object.values(roles)
      .map(label => `<b>${label}</b>`)
      .join('')}
    ${domains
      .map(([bit, label]) => {
        const rule = ruleFor(ch, bit);
        return (
          `<b>${label}</b>` +
          Object.keys(roles)
            .map(
              role =>
                `<label ${key(bit + role)}><select aria-label="${label} · ${roles[role]}" data-soc-field="route" data-domain="${bit}" data-role="${role}">
          ${choices.map(a => `<option value="${a}" ${rule[role] === a ? 'selected' : ''}>${actors[a]}</option>`).join('')}</select></label>`,
            )
            .join('')
        );
      })
      .join('')}</div>`,
  );
}
function builder(ch) {
  return `<div class="sc-panel sc-builder" ${key('builder')}>
    ${group('最高行政中枢', picks(['executive'], executive, ch.executive_source))}
    ${group(
      '内阁大臣',
      offices
        .map(([id, name]) =>
          button(
            ['add', id],
            '+ ' + name,
            '',
            null,
            ch.minister_seats.some(a => a.seat_id === id),
          ),
        )
        .join(''),
    )}
    <div class="sc-offices">${ch.minister_seats
      .map(
        (a, i) =>
          `<article class="sc-record" ${key(a.seat_id)}>
        <div class="sc-between"><b>${esc(a.title_zh)}</b>${badge(a.holder_name_zh || '待任命')}
          ${row(button(['discretion', i], '实权', '', a.has_discretion, false, '独立任职可增一条政务通道') + button(['remove', i], '✕', 'danger', null, false, '撤去' + a.title_zh))}</div>
        ${row(picks(['source', i], sources, a.source))}</article>`,
      )
      .join('')}</div>
    ${group(
      '议会院别',
      chambers
        .map(([id, label, icon]) =>
          button(
            ['chamber', id],
            icon + ' ' + label,
            'sc-house',
            ch.chambers.some(w => w.franchise === id),
          ),
        )
        .join(''),
    )}
    ${group('议长与公招', picks(['speaker'], speakers, ch.speaker_role) + button(['mandate'], '公开军购招标义务', 'switch', ch.open_procurement_mandate))}
    ${matrix(ch)}
  </div>`;
}
function confirmBar(c, u) {
  if (!u.charterDraft) return '';
  const p = u.previews.charter;
  const conflict = !u.enacting && JSON.stringify(c.charter) !== u.baseCharter;
  const warn = conflict ? '现行宪章或任命已变更，请还原后重拟' : p?.error || p?.card?.red_zh;
  return `<div class="sc-confirm" ${key('confirm')} aria-live="polite">
    <div>${
      p?.pending
        ? '推演中…'
        : p?.emergent_regime_zh
          ? `<b>即将演化为 · ${esc(p.emergent_regime_zh)}</b> ${badge(`通道 ${c.total_channels} → ${p.projected_total_channels}`, 'mint')} ${badge(p.card.amber_zh, p.opposition_bp ? 'red' : '')}`
          : esc(c.emergent_regime_zh)
    }
      ${warn ? badge(warn, 'red') : ''}${p?.error ? button(['retry'], '重试') : ''}</div>
    ${row(
      `<label class="${p?.opposition_bp ? 'red' : ''}"><input type="checkbox" data-soc-field="force" ${u.force ? 'checked' : ''}> 强行改制</label>` +
        button(['restore'], '↺ 还原当前宪章') +
        button(['enact'], '📜 颁布新宪章', 'primary', null, !u.charterDraft || !p?.ok || conflict || u.enacting),
    )}
  </div>`;
}
function portraitCard(view, kind, id, title, seat, subtitle, wide = false) {
  const s = view.society,
    minister = kind === 'minister';
  const name = minister ? seat.holder_name_zh : seat?.kind === 'self_held_crown' ? '朕亲兼' : seat?.name_zh;
  const holder = seat?.holder_id || seat?.char_id || (name ? 'crown' : 'vacant');
  const house = houses(view).find(h => 'noble_house:' + h.id === holder);
  const portrait = name
    ? renderPortraitMedallionSvg({
        id: house?.id || (holder === 'crown' ? s.polity_id : holder.replace(/^notable:/, '')),
        headName: house?.head_name || (holder === 'crown' ? '君主' : name),
        houseId: house?.id || '',
        generation: house?.generation,
        color: house?.crest_color,
        size: 74,
        instanceId: kind + id,
      })
    : `<span class="sc-vacant">♙</span>`;
  const appoint = (who, label, person = null, cls = '') =>
    command(
      { type: 'appoint_council_seat', seat_kind: kind, seat_id: id, holder_kind: who, holder_id: person },
      esc(label),
      cls,
    );
  const people = s.wings.notable_pool.filter(n => !n.emigrated_to);
  return `<article class="sc-panel sc-portrait ${wide ? 'wide' : ''}" ${key(kind + id)}>
    <header>${portrait}<div><h3>${esc(title)}</h3>${esc(name || '虚席以待')} ${badge(subtitle, 'mint')}</div></header>
    ${row(
      appoint('self_crown', kind === 'ecclesiastical' ? '👑 政教合一' : '👑 朕亲兼', null, 'royal') +
        (kind === 'ecclesiastical' ? appoint('living_deity', '⚡ 宣称「朕即活体真神」', null, 'danger') : '') +
        (minister && seat.source === 'machine' ? appoint('machine_node', '接入副脑') : '') +
        (name ? appoint('vacant', '卸任') : '') +
        (minister
          ? houses(view)
              .map(h => appoint('noble_house', '⚜ ' + h.name, h.id))
              .join('')
          : '') +
        people.map(n => appoint('notable', n.name_zh, n.id)).join(''),
    )}
  </article>`;
}
function appointments(view) {
  const c = view.society.council;
  return `<section ${key('appointments')}><h2>御前内阁 · 现任大臣</h2><div class="sc-portraits">
    ${
      c.charter.minister_seats
        .map((a, i) =>
          portraitCard(
            view,
            'minister',
            a.seat_id,
            a.title_zh,
            a,
            c.credited_seats.includes(i) ? '+1 政务通道' : '无额外通道',
          ),
        )
        .join('') ||
      button(
        ['preset', 1],
        `${art(LORD_ART.court)}<b>⚜ 一键筹设御前内阁</b> <span>3 席 · ${c.credited_seats.length ? `通道 ${c.total_channels} → ${c.presets[1].channels}` : '任命实人后 +3 通道'}</span>`,
        'sc-preset wide',
      )
    }
    </div></section>`;
}

function safety(s, u) {
  const c = s.council;
  const cases = c.standing_cases;
  const alarm = cases.some(k => !k.auto_handled) || s.planets.some(p => p.telemetry?.sycophancy_masked);
  const cards = goods
    .map(([id, label]) => {
      const live = c.contingency_rules.find(r => r.enabled && r.commodity_id === id);
      const threshold = u.safety[id]?.threshold ?? live?.threshold_shortage_bp ?? 1500;
      const spend = u.safety[id]?.budget ?? (live ? live.max_monthly_spend : 120);
      const index = live?.rule_index ?? c.free_contingency_index;
      const cmd = {
        type: 'set_contingency_rule',
        rule_index: index,
        commodity_id: id,
        threshold_shortage_bp: threshold,
        max_monthly_spend_cr: spend,
        enabled: true,
      };
      return `<article class="sc-record" ${key(id)}>
      <h3>${label} ${live ? badge('已设', 'mint') : ''}</h3>
      <small>短缺 ≥ ${pct(threshold)} · ${spend} Cr/月</small>
      ${row(
        picks(
          ['safety', id, 'threshold'],
          [1000, 1500, 2500].map(v => [v, pct(v)]),
          threshold,
        ),
      )}
      ${row(
        picks(
          ['safety', id, 'budget'],
          [60, 120, 240].map(v => [v, v]),
          spend,
        ),
      )}
      ${row(
        button(['cmd', cmd], index == null ? '预案已满' : live ? '更新' : '自动托底', 'royal', null, index == null) +
          (live ? command({ ...cmd, enabled: false }, '停用') : ''),
      )}
    </article>`;
    })
    .join('');
  return (
    fold('safety', '物资自动托底 · 常设预案', `<div class="sc-safety">${cards}</div>`) +
    fold(
      alarm ? 'warning' : 'reports',
      '各星奏报与待处理短缺',
      cases
        .map(
          k =>
            `<div ${key(k.planet_id + k.resource_id)}>${esc(planetLabel(s, k.planet_id))} · ${esc(RESOURCE_ZH[k.resource_id] || '物资')} ${badge('短缺 ' + pct(k.shortage_bp), 'red')} ${badge(k.auto_handled ? '已处理' : '待处理')}</div>`,
        )
        .join('') +
        s.planets
          .map(p => {
            const t = p.telemetry;
            return `<div class="sc-between" ${key(p.planet_id)}>${esc(p.planet_name)}
          ${
            t
              ? row(
                  badge('民怨 ' + pct(t.reported_unrest_bp)) +
                    badge(t.lag_months ? '滞后 ' + t.lag_months + ' 月' : '即时报') +
                    (t.sycophancy_masked ? badge('疑似粉饰', 'red') : ''),
                )
              : badge('待奏报')
          }</div>`;
          })
          .join(''),
      alarm,
    )
  );
}
function compactCommand(view, u) {
  const { residual, ...terms } = u.compact;
  return {
    type: 'offer_capital_compact',
    ...terms,
    expiry_months: u.fields.expiry,
    invites: houses(view).map(h => ({
      beneficiary_kind: 'noble_house',
      target_id: h.id,
      residual_bp: residual,
      priority_cap_bp: residual,
      sweetener_cr: u.fields.sweetener,
    })),
  };
}
export function renderOuterPolicyHtml(view, u) {
  if (!view.society?.is_lord_view) return '';
  const s = view.society,
    live = s.active_compact,
    draft = u.compact,
    p = u.previews.compact;
  const invited = houses(view).length;
  const industries = [
    ['hi_tech', '🔬'],
    ['machine_works', '⚙'],
    ['ordnance_works', '🛡'],
    ['ai_compute', '🧠'],
    ['luxury_atelier', '💎'],
  ];
  const percentages = (field, values) =>
    picks(
      ['terms', field],
      values.map(v => [v, pct(v)]),
      draft[field],
    );
  return `<section class="sc-panel sc-compact" ${key('compact')}>
    <div class="sc-between"><h2>凡尔赛首都专营与封地分红政策</h2>${badge(s.active_compact_summary_zh, 'gold')}</div>
    <div class="sc-portraits">
      <article class="sc-preset">${art(LORD_ART.court)}<h3>♛ 首都专营</h3>${esc(s.capital_monopoly_sectors.map(id => SECTOR_ZH[id]).join(' · ') || '待授特许')}</article>
      <article class="sc-preset">${art(LORD_ART.cartography)}<h3>✦ 边疆原料供给</h3>${invited} 家受邀 · ${live?.signatory_planets.length || 0} 处签约</article>
    </div>
    <div class="sc-industries">${industries
      .map(([id, icon]) =>
        button(['industry', id], `<span>${icon}</span>${SECTOR_ZH[id]}`, '', draft.monopoly_sectors.includes(id)),
      )
      .join('')}</div>
    <div class="outer-shares">
    ${group('首都分红池', percentages('preferred_pool_cap_bp', [2000, 3000, 4500]))}
    ${group('总督返还', percentages('governor_rebate_bp', [0, 1200, 2000]))}
    ${group('贵族分成', percentages('residual', [800, 1000, 1500]))}
    </div>
    ${row(
      button(
        ['terms', 'periphery_labor_attachment', !draft.periphery_labor_attachment],
        '锁定边疆劳工',
        'switch',
        draft.periphery_labor_attachment,
      ) +
        button(
          ['terms', 'customs_ideology_quarantine', !draft.customs_ideology_quarantine],
          '海关思潮隔离',
          'switch',
          draft.customs_ideology_quarantine,
        ),
    )}
    ${fold('treaty', '安家金与期限', row(amount('sweetener', '每家 Cr', u.fields.sweetener, 0, 1000000) + amount('expiry', '期限（月）', u.fields.expiry, 24, 120)))}
    ${row(
      button(['compact'], '🧭 推演贵族签字意愿', '', null, !draft.monopoly_sectors.length || p?.pending) +
        button(['sign'], '📜 颁布契约', 'primary', null, !draft.monopoly_sectors.length) +
        (live?.active
          ? command({ type: 'terminate_capital_compact', compact_id: live.compact_id }, '终止契约', 'danger')
          : ''),
    )}
    ${p?.compact_acceptance_band_zh ? badge(invited ? p.compact_acceptance_band_zh : '暂无可邀封臣', 'gold') : ''}${verdict(p)}
  </section>`;
}
function championSeat(cs) {
  if (!cs) return '';
  const vacant = cs.status === 'vacant';
  const portrait = vacant ? '<span class="sc-crown-seal" aria-hidden="true">👑⚔</span>' : vanguardPortrait(cs.route_kind, 'apex');
  let detail;
  switch (cs.status) {
    case 'vacant':
      detail = `虚席以待 · 帝国唯一冠军席位 ${cs.eligible ? badge('二阶已解锁', 'mint') : esc(cs.gate_hint_zh)}`;
      break;
    case 'awakening':
      detail = `🔥 觉醒锻造中 · 余 ${esc(cs.days_left)} 日 ${cs.is_monarch_self ? badge('👑 皇帝亲身改造', 'gold') : ''}`;
      break;
    case 'appointed':
      detail = `${esc(cs.champion_name)} · ${esc(cs.title_zh)} ${badge(`战 ${cs.xp_battles} · 斩 ${cs.kills_total}`, 'gold')}`;
      break;
    case 'monarch_self':
      detail = `👑 皇帝御驾亲任 · ${esc(cs.champion_name)} ${cs.monarch_away_direct_rule_locked
        ? badge('⚠ 御驾离京 · 直辖领锁定', 'red') : badge('✓ 在京坐镇 · 直辖正常', 'mint')}`;
      break;
    case 'fallen':
      detail = `${esc(cs.champion_name)} ${badge('⚰ 重伤休眠待抢救', 'red')}`;
      break;
    default:
      return '';
  }
  return `<article class="sc-panel sc-portrait sc-champion wide" ${key('imperial-champion')}>
    <header>${portrait}<div><h3>国家冠军 · 帝国唯一席位</h3>${detail}</div></header>
    <button type="button" class="sc-btn royal" data-jump-tab="warroom" data-jump-section="army">⚔ 前往装甲整备殿${vacant ? '册封 / 皇帝改造' : cs.status === 'fallen' ? '抢救' : '检阅'}</button>
  </article>`;
}

function wingsHall(view) {
  const w = view.society.wings;
  const mood = {
    personality_cult_theater: '🎭 剧场效应',
    satire_and_brain_drain: '⚠ 学者外流',
    ascended_omniscience: '✦ 飞升全知',
  };
  return `<section class="sc-panel sc-wings" ${key('wings')}>
    <div class="sc-plaque">✦ ${esc(w.sovereign_grand_title_zh)} ✦</div>
    ${row(
      badge(mood[w.last_self_crown_mode] || '仪典如常', 'gold') +
        badge('亲兼 ' + w.self_held_title_count + ' 席') +
        badge('学者外流 ' + fmtPop(w.cumulative_brain_drain_persons)) +
        button(['laurels'], '👑 大独裁者 · 全桂冠归朕', 'royal'),
    )}
    <div class="sc-portraits">
      ${portraitCard(view, 'ecclesiastical', 'ecclesiastical_head', '⛪ 星域圣殿大祭司', w.ecclesiastical_seat, w.living_deity_proclaimed ? '活体真神' : '祭仪与信仰', true)}
      ${championSeat(w.champion_seat)}
      ${laureates.map(([id, label, hint]) => portraitCard(view, 'laureate', id, label, w.laureate_seats[id], hint)).join('')}
    </div></section>`;
}

export function renderLordCouncilTabHtml(view, u) {
  const s = view.society,
    c = s?.council;
  if (!s?.is_lord_view || !c) return '';
  const ch = u.charterDraft || c.charter;
  const bg = { chamber: LORD_ART.council, wings: LORD_ART.throne };
  return `<main class="sc-studio" ${key('council')}>
    <header class="sc-hero" ${key('hero')}>${art(bg[u.subTab])}
      <h1>皇家议事厅 ${badge(s.emergent_regime_zh, 'gold')}</h1>
      ${u.subTab === 'wings' ? '' : `<strong>${esc(s.sovereign_grand_title_zh)}</strong>`}
      ${row(
        badge('👑 皇权 ×' + c.crown_channels_total, 'gold') +
          dots(c.crown_channels_total) +
          badge('💼 实权大臣 ×' + c.minister_channels_total, 'mint') +
          dots(c.minister_channels_total) +
          badge('硅基协理 · ' + (c.silicon_coprocessor_online ? '在线' : '离线')),
      )}
      ${row(picks(['hall'], halls, u.subTab))}
    </header>
    ${
      u.subTab === 'wings'
          ? wingsHall(view)
          : `
      <section class="sc-constitution" ${key('constitution')}>
        ${presets(c)}
        <div class="sc-council-grid">${renderCouncilChamberSvg(s, u, ch)}${builder(ch)}</div>
        ${confirmBar(c, u)}
      </section>
      ${appointments(view)}${safety(s, u)}`
    }
  </main>`;
}

// A pending result belongs to one exact selection/draft. Superseded requests cannot
// enable a submit button or replace the next card's verdict, even after a tab switch.
async function preview(ctx, slot, cmd) {
  const u = ctx.uiState,
    auth = ctx.getRoomAuth();
  const request = { pending: true, cmd };
  u.previews[slot] = request;
  try {
    const response = await fetch('/api/v2/society.preview', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ room_id: auth.roomId || auth.room_id, token: auth.token, cmd, horizon_months: 6 }),
    });
    const result = await response.json();
    if (u.destroyed || u.previews[slot] !== request) return;
    u.previews[slot] = response.ok ? { ...result, cmd } : { error: '推演未完成，请重新评估' };
  } catch {
    if (u.destroyed || u.previews[slot] !== request) return;
    u.previews[slot] = { error: '暂时无法联络议事厅' };
  }
  ctx.rerender();
}
export function syncCouncilPreview(view, ctx) {
  const u = ctx.uiState,
    s = view.society;
  if (!u.charterDraft || !s?.council || u.enacting) return;
  const fingerprint = JSON.stringify([
    u.charterDraft,
    u.force,
    s.council.charter,
    s.council.silicon_coprocessor_online,
    s.living_deity_proclaimed,
    houses(view).length,
    view.month,
    view.rules_cfg?.lua_revision,
  ]);
  if (u.fingerprint === fingerprint) return;
  u.fingerprint = fingerprint;
  preview(ctx, 'charter', { type: 'amend_council_charter', charter: u.charterDraft, force_override: u.force });
}
function resetDraft(u) {
  u.charterDraft = null;
  u.force = false;
  u.fingerprint = null;
  u.previews.charter = null;
}
function draft(ctx) {
  const u = ctx.uiState;
  if (!u.charterDraft) {
    const ch = ctx.getView().society.council.charter;
    u.baseCharter = JSON.stringify(ch);
    u.charterDraft = structuredClone(ch);
  }
  return u.charterDraft;
}
function addOffice(ch, id) {
  const [, title_zh, domain_mask, source] = offices.find(([key]) => key === id);
  ch.minister_seats.push({
    seat_id: id,
    title_zh,
    domain_mask,
    source,
    has_discretion: true,
    holder_id: null,
    holder_name_zh: null,
  });
}
function addChamber(ch, id) {
  const [, name_zh] = chambers.find(([key]) => key === id);
  ch.chambers.push({ chamber_id: id, name_zh, franchise: id, domain_mask: 127 });
}
// Only populate empty defaults or replace references to a removed institution.
// Explicit choices in the other domains survive edits.
function alignOffices(ch, hadCabinet, hadParliament) {
  const cabinet = ch.minister_seats.length > 0,
    parliament = ch.chambers.length > 0;
  const removed = actor => (actor === 'assembly' && !parliament) || (actor === 'cabinet' && !cabinet);
  if (removed(ch.executive_source)) ch.executive_source = 'crown';
  if (!parliament) {
    ch.speaker_role = 'crown';
    for (const seat of ch.minister_seats) if (seat.source === 'majority') seat.source = 'merit';
  }
  for (const [bit] of domains) {
    const r = ruleFor(ch, bit);
    if (!ch.authority_rules.includes(r)) ch.authority_rules.push(r);
    if (!hadCabinet && cabinet && bit !== 16 && r.execute === 'crown') r.execute = 'cabinet';
    if (!hadParliament && parliament && [1, 2, 4].includes(bit) && r.approve === 'crown') r.approve = 'assembly';
  }
  for (const r of ch.authority_rules) {
    for (const role of Object.keys(roles)) if (removed(r[role])) r[role] = role === 'veto' ? 'none' : 'crown';
  }
}
function editCharter(ctx, [action, a, b]) {
  const u = ctx.uiState,
    ch = draft(ctx);
  const hadCabinet = !!ch.minister_seats.length,
    hadParliament = !!ch.chambers.length;
  switch (action) {
    case 'preset':
      u.baseCharter = JSON.stringify(ctx.getView().society.council.charter);
      u.charterDraft = structuredClone(ctx.getView().society.council.presets[a].charter);
      u.force = false;
      return;
    case 'open':
    case 'executive':
      if (a === 'cabinet' && !hadCabinet) addOffice(ch, 'chancellor');
      if (a === 'assembly' && !hadParliament) addChamber(ch, 'literate_citizens');
      if (action === 'executive' || a === 'cabinet') ch.executive_source = a;
      break;
    case 'add':
      addOffice(ch, a);
      break;
    case 'remove':
      ch.minister_seats.splice(a, 1);
      break;
    case 'source':
      ch.minister_seats[a].source = b;
      if (b === 'majority' && !hadParliament) addChamber(ch, 'literate_citizens');
      break;
    case 'discretion':
      ch.minister_seats[a].has_discretion = !ch.minister_seats[a].has_discretion;
      return;
    case 'chamber':
      if (ch.chambers.some(w => w.franchise === a)) ch.chambers = ch.chambers.filter(w => w.franchise !== a);
      else addChamber(ch, a);
      break;
    case 'speaker':
      ch.speaker_role = a;
      return;
    case 'mandate':
      ch.open_procurement_mandate = !ch.open_procurement_mandate;
      return;
  }
  alignOffices(ch, hadCabinet, hadParliament);
}
const toggle = (list, id) => (list.includes(id) ? list.filter(x => x !== id) : [...list, id]);
const sameClauses = (a, b) => a.length === b.length && a.every(x => b.includes(x));
function setField(u, field, value) {
  u.fields[field] = value;
  if (field === 'target') u.fields.control = '';
  if (['target', 'mode', 'control', 'cost', 'months'].includes(field)) u.previews.pilot = null;
  if (['expiry', 'sweetener'].includes(field)) u.previews.compact = null;
}
export function handleLordSocietyInput(input, ctx) {
  const field = input.dataset.socField,
    u = ctx.uiState;
  if (field === 'engineering') return engineeringInput(input, ctx);
  if (u.enacting && (field === 'force' || field === 'route')) return;
  if (field === 'force') {
    draft(ctx);
    u.force = input.checked;
  } else if (field === 'route') {
    const ch = draft(ctx),
      r = ruleFor(ch, Number(input.dataset.domain));
    if (!ch.authority_rules.includes(r)) ch.authority_rules.push(r);
    r[input.dataset.role] = input.value;
  } else {
    setField(u, field, input.value === '' ? '' : input.valueAsNumber);
  }
  ctx.rerender();
}

function withVersion(ctx, run) {
  const u = ctx.uiState,
    s = ctx.getView().society,
    p = idea(s, u.selected);
  const clauses = u.clauses;
  if (!clauses.length) {
    run(p.base);
    return;
  }
  const find = soc =>
    Object.values(soc.practice_versions).find(v => v.base_practice_id === p.base && sameClauses(v.amendments, clauses));
  const existing = find(s);
  if (existing) {
    run(existing.version_id);
    return;
  }
  u.registering = true;
  const sent = ctx.sendCmd(
    { type: 'register_practice_version', base_practice_id: p.base, amendments: clauses },
    rec => {
      u.registering = false;
      if (u.destroyed) return;
      if (rec.ok && u.selected === p.id && clauses === u.clauses) {
        const registered = find(ctx.getView().society);
        if (registered) run(registered.version_id);
        else u.previews.pilot = { error: '条款尚未同步，请稍后再试' };
      }
      ctx.rerender();
    },
  );
  if (!sent) u.registering = false;
}
function practiceAction(ctx, action, posture) {
  const u = ctx.uiState,
    s = ctx.getView().society,
    f = { ...u.fields };
  const target = pilotTarget(s, f);
  const cross = f.mode === 'cross_planet_matched';
  const control = cross ? controlPlanet(s, f, target)?.planet_id : null;
  if (action === 'pilot' && cross && !control) {
    u.previews.pilot = { error: '请另选对照星，或改用同星分区' };
    return;
  }
  const start = version_id => {
    u.selected = version_id;
    if (action === 'pilot') {
      preview(ctx, 'pilot', {
        type: 'start_social_pilot',
        version_id,
        treatment_planet_id: target,
        mode: f.mode,
        control_planet_id: control,
        budget_cr: f.cost,
        months: f.months,
      });
    } else {
      ctx.sendCmd({
        type: 'set_social_steering',
        version_id,
        posture,
        scope_kind: f.scope,
        scope_planet_id: null,
        monthly_budget_cap_cr: f.budget,
      });
    }
  };
  if (posture === 'suspend') start(u.selected);
  else withVersion(ctx, start);
}
export function handleLordSocietyUiClick(btn, stage, ctx) {
  if (!btn.dataset.soc) return false;
  const args = JSON.parse(btn.dataset.soc),
    [action, a, b, d] = args;
  const u = ctx.uiState,
    view = ctx.getView(),
    s = view.society;
  if (action === 'engineering') return engineeringAction(args.slice(1), stage, ctx);
  if (['pilot', 'steer', 'survey', 'sign', 'compact'].includes(action)) {
    const relevant = {
      survey: ['surveyCost'],
      pilot: ['cost', 'months'],
      steer: ['budget'],
      compact: ['sweetener', 'expiry'],
      sign: ['sweetener', 'expiry'],
    };
    const invalid = [...stage.querySelectorAll('[data-soc-field]:invalid')].find(input =>
      relevant[action].includes(input.dataset.socField),
    );
    if (invalid) {
      invalid.closest('details').open = true;
      invalid.reportValidity();
      return true;
    }
  }
  switch (action) {
    case 'cmd':
      ctx.sendCmd(a);
      if (a.type === 'set_contingency_rule') delete u.safety[a.commodity_id];
      break;
    case 'hall':
      u.subTab = a;
      break;
    case 'gallery':
      u.gallery = u.gallery === a ? null : a;
      break;
    case 'idea':
      u.selected = a;
      u.clauses = [...idea(s, a).amendments];
      u.previews.pilot = null;
      u.gallery = null;
      break;
    case 'clause':
      u.clauses = toggle(u.clauses, a);
      u.previews.pilot = null;
      break;
    case 'field':
      setField(u, a, b);
      break;
    case 'survey':
      ctx.sendCmd({
        type: 'launch_social_survey',
        target_kind: 'domestic_planet',
        target_id: s.planets.find(p => p.planet_id === u.fields.survey)?.planet_id || capital(s).planet_id,
        focus_strata: ['unskilled', 'skilled'],
        budget_cr: u.fields.surveyCost,
      });
      break;
    case 'pilot':
    case 'steer':
      practiceAction(ctx, action, a);
      break;
    case 'launch':
      if (u.previews.pilot?.ok && ctx.sendCmd(u.previews.pilot.cmd)) u.previews.pilot = null;
      break;
    case 'terms':
      u.compact[a] = b;
      u.previews.compact = null;
      break;
    case 'industry':
      u.compact.monopoly_sectors = toggle(u.compact.monopoly_sectors, a);
      u.previews.compact = null;
      break;
    case 'compact':
      preview(ctx, 'compact', compactCommand(view, u));
      break;
    case 'sign':
      if (ctx.sendCmd(compactCommand(view, u))) u.previews.compact = null;
      break;
    case 'safety':
      (u.safety[a] ||= {})[b] = d;
      break;
    case 'laurels':
      for (const [id] of laureates) {
        if (s.wings.laureate_seats[id]?.kind !== 'self_held_crown') {
          ctx.sendCmd({
            type: 'appoint_council_seat',
            seat_kind: 'laureate',
            seat_id: id,
            holder_kind: 'self_crown',
            holder_id: null,
          });
        }
      }
      break;
    case 'restore':
      if (!u.enacting) resetDraft(u);
      break;
    case 'retry':
      u.fingerprint = null;
      break;
    case 'enact': {
      const p = u.previews.charter;
      if (!p?.ok || u.enacting || JSON.stringify(s.council.charter) !== u.baseCharter) break;
      u.enacting = ctx.sendCmd(p.cmd, rec => {
        u.enacting = false;
        if (rec.ok && u.previews.charter === p) resetDraft(u);
        ctx.rerender();
      });
      break;
    }
    case 'preset':
    case 'open':
    case 'executive':
    case 'add':
    case 'remove':
    case 'source':
    case 'discretion':
    case 'chamber':
    case 'speaker':
    case 'mandate':
      if (!u.enacting) editCharter(ctx, args);
      break;
    default:
      return false;
  }
  ctx.rerender();
  if (action === 'idea' || action === 'pilot') {
    const desk = stage.querySelector('.sc-desk');
    if (
      desk &&
      (desk.getBoundingClientRect().top < 68 || desk.getBoundingClientRect().top > window.innerHeight - 250)
    ) {
      desk.scrollIntoView({ block: 'start' });
    }
  }
  if (action === 'preset' && btn.classList.contains('wide'))
    stage.querySelector('.sc-constitution')?.scrollIntoView({ block: 'start' });
  return true;
}
