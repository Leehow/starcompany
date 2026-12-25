import { portraitMedallionSvg, resLabel } from './lord_art.js';
import { morphHtml } from './dom_morph.js';
import {
  DEMO_SCENARIOS, extractPlanetContext, fmtBp, fmtMoney, fmtYieldDeltaBp, getCapitalDistricts,
  houseCrestColor, houseCrestSvg, resolveDistrictDetail, seededPrng,
} from '../assets/planet/planet_model.js';
import { isWebGLAvailable, createPlanetGlobe } from '../assets/planet/planet_globe.js';

const esc = value => String(value ?? '').replace(/[&<>"']/g, c => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
}[c]));

function ensureStyle() {
  if (document.head.querySelector('link[data-pv-style]')) return;
  const link = document.createElement('link');
  link.rel = 'stylesheet';
  link.href = 'css/planet_view.css';
  link.dataset.pvStyle = '';
  document.head.append(link);
}

const closeButton = '<button type="button" data-pv-close aria-label="关闭星球视图">×</button>';
const demoBadge = '<span class="pv-badge" data-pv-demo-badge>分区演示</span>';
const stat = (label, value) => `<div><small>${label}</small><b>${value}</b></div>`;
const line = (label, value) => `<div class="pv-line"><span>${label}</span><b>${value}</b></div>`;
const swatch = (item, instanceId) => item.kind === 'noble'
  ? houseCrestSvg(item.houseId, { instanceId })
  : `<i class="pv-swatch ${item.pattern}" style="background-color:${item.color}" aria-hidden="true"></i>`;
const delta = n => `<span class="${n < 0 ? 'pv-loss' : n > 0 ? 'pv-gain' : ''}">${n > 0 ? '+' : ''}${fmtMoney(n)}</span>`;

function header(planet, planets, in3D) {
  const options = planets.map(p =>
    `<option value="${esc(p.id)}" ${p.id === planet.id ? 'selected' : ''}>${esc(p.name)}</option>`
  ).join('');
  return `<div class="pv-title"><h2 id="pv-heading">${esc(planet.name)}</h2>
    ${planet.isCapital ? '<span class="pv-badge">首都</span>' : ''}</div>
    <div class="pv-meta"><span>${esc(planet.planetClassLabel)}</span>
      <span title="${planet.populationUnitsFormatted} · 1 POP = 10 万人">人口 <b>${planet.populationFormatted}</b></span>
      <span>${esc(planet.governanceLabel)}</span></div>
    <select data-pv-planet-select aria-label="切换本国星球">${options}</select>
    ${in3D ? '<button type="button" data-pv-reset>复位视角</button>' : ''}
    ${closeButton}`;
}

function governance(planet) {
  const g = planet.governance;
  return `<section class="pv-governance">
    <div class="pv-row"><h3>整星治理</h3><span class="pv-pill">${esc(planet.stage.label)}</span></div>
    <div class="pv-stats">
      ${stat('稳定度', fmtBp(planet.stability_bp))}
      ${stat('幸福度', fmtBp(planet.happiness_bp))}
      ${stat('犯罪率', fmtBp(planet.crime_bp))}
    </div>
    ${line('治理方式', esc(planet.governanceLabel))}
    ${g.houseId ? line('受封家族', esc(g.house?.name ?? g.houseId)) : ''}
    ${g.govId ? line('总督', esc(g.governor?.name ?? g.govId)) : ''}
    ${line('应缴比例', fmtBp(g.due_bp))}
    ${line('上月实缴税款', fmtMoney(g.last_tax_remitted))}
    ${line('有效跳数', fmtMoney(g.effective_hops))}
    ${line('企业数量', fmtMoney(planet.firmCount))}
    ${line('月度 GDP', fmtMoney(planet.economy.monthly_gdp))}
  </section>`;
}

function yieldStat(label, bp, formatted = fmtYieldDeltaBp(bp)) {
  const tone = bp == null || bp === 10000 ? '' : bp > 10000 ? 'pv-gain' : 'pv-loss';
  return `<span class="${tone}">${label} ${formatted}</span>`;
}

function climateDossier(s) {
  if (!s) return '';
  return `<section data-pv-climate>
    <div class="pv-row"><h3>地貌气候</h3>
      <span class="pv-pill">${esc(s.landformLabel)}</span>
      <span class="pv-pill">${esc(s.climateLabel)}</span>
      ${s.hasRing ? '<span class="pv-badge">🪐 行星环</span>' : ''}</div>
    <div class="pv-stats">
      ${stat('地表均温', s.tempFormatted)}
      ${stat('海洋 / 云量', `${s.seaLevelLabel} · 云 ${s.cloudCoverLabel}`)}
      ${stat('构造板块', s.plateCount == null ? '—' : `${s.plateCount} 块`)}
    </div>
    <div class="pv-row pv-yields"><small>地形禀赋修正</small>
      ${yieldStat('农', s.agriYieldBp, s.agriDeltaLabel)}
      ${yieldStat('矿', s.mineralYieldBp, s.mineralDeltaLabel)}
      ${yieldStat('能', s.energyYieldBp, s.energyDeltaLabel)}
    </div>
  </section>`;
}

function regionStrip(r) {
  if (!r) return '';
  return `<div data-pv-region-terrain>地貌：${esc(r.terrainLabel)} · ${r.tempFormatted} · ${yieldStat('农', r.agriModBp)} · ${yieldStat('城', r.urbanModBp)} · ${yieldStat('矿', r.mineralModBp)}</div>`;
}

function districtDetail(detail, prefix) {
  const { districtId, districtName, house, incomeItems } = detail;
  if (!house) {
    return `<section data-pv-district-detail="${esc(districtId)}">
      <div class="pv-row"><h3>${esc(districtName)}</h3><span class="pv-pill">${swatch(detail)}${esc(detail.ownerLabel)}</span></div>
      ${regionStrip(detail.region)}
      <p>${esc(detail.description)}</p></section>`;
  }

  const ledger = incomeItems.map(({ label, value, isExpense }) => line(esc(label),
    isExpense && value > 0 ? `<span class="pv-loss">−${fmtMoney(value)}</span>` : delta(value)
  )).join('');
  const history = house.history.map(n => `<span>${delta(n)}</span>`).join('');
  const portrait = portraitMedallionSvg({
    id: house.id,
    houseId: house.id,
    generation: Number(house.generation || 1),
    headName: house.head_name || '',
    kind: 'noble',
    color: house.crest_color || houseCrestColor(house.id),
    rank: house.rank || '',
    size: 64,
    instanceId: `${prefix}_pv_${house.id}`,
  });
  return `<section data-pv-district-detail="${esc(districtId)}">
    <div class="pv-house">${portrait}
      <div style="flex:1;min-width:0"><small>${esc(districtName)}${detail.houseIsDemoSample ? ' · 样例家族' : ''}</small>
        <h3>${esc(house.name)}</h3>${esc(house.rank)} · 第 ${house.generation} 代</div>
      ${houseCrestSvg(house.id, { size: 44, instanceId: prefix + '-detail', className: 'pv-house-crest' })}</div>
    ${regionStrip(detail.region)}
    <div class="pv-stats">
      ${stat('家族净资产', fmtMoney(house.net_worth))}
      ${stat('可用现金', fmtMoney(house.cash))}
      ${stat('全家族月收入', delta(house.monthly_income))}
    </div>
    <div class="pv-ledger">${ledger}</div>
    <div class="pv-row pv-history-title"><h4>历月收入</h4><small>由早至晚</small></div>
    <div data-pv-house-history data-history-count="${house.history.length}">${history || '<small>等待首次月结</small>'}</div>
  </section>`;
}

function districts(overlay, selected, context, prefix) {
  if (!overlay) {
    return `<section data-pv-empty-districts>
      <h3>暂无地块数据</h3>
      <p>首都尚无地块权属记录。可在本地预览分区变化，演示不会写入存档。</p>
      <button type="button" data-pv-demo-toggle>开启分区演示</button>
    </section>`;
  }

  const scenarios = overlay.scenario && DEMO_SCENARIOS.map(s =>
    `<button type="button" data-pv-scenario="${s.id}" aria-pressed="${s.id === overlay.scenario.id}"
      title="${esc(s.label)}">${esc(s.label.split(' · ').at(-1))}</button>`
  ).join('');
  const legend = overlay.legend.map(group =>
    `<button type="button" data-pv-legend-item="${esc(group.key)}" data-pv-legend-kind="${group.kind}"
      data-pv-house-id="${esc(group.houseId)}" aria-pressed="${group.districtIds.includes(selected?.id)}">
      ${swatch(group, prefix + '-legend')}<span>${esc(group.label)}</span><span class="pv-legend-count">${group.districtCount}</span>
    </button>`
  ).join('');
  const controls = scenarios ? `<div class="pv-row pv-demo-head">${demoBadge}
      <button type="button" data-pv-demo-toggle>退出分区演示</button></div>
    <div class="pv-scenarios" role="group" aria-label="演示格局">${scenarios}</div>
    <p class="pv-summary">${esc(overlay.scenario.summary)}</p>` : '';
  return `${controls}<div class="pv-legend" role="group" aria-label="分区图例">${legend}</div>
    ${selected ? districtDetail(resolveDistrictDetail(selected, context), prefix) : '<p>选择星球分区或图例，查看归属与详情。</p>'}`;
}

// Illustration only. Districts are separate controls, never inferred from the terrain.
const palettes = {
  continental: ['#0e3b60', '#3594b2', '#589065', '#c5bd7b', '#8ee5ff'],
  ocean: ['#102a68', '#168fc6', '#29b6bc', '#96ebe1', '#97eaff'],
  arid: ['#793e31', '#d58149', '#a45132', '#ffd188', '#ffbc79'],
  default: ['#403955', '#817e9c', '#565570', '#c8bac7', '#c8d6ff'],
};

const climatePalettes = {
  temperate_humid: palettes.continental,
  tropical_lush: ['#073957', '#16a7ac', '#237057', '#9cc969', '#abffeb'],
  oceanic_mild: palettes.ocean,
  savanna_warm: ['#1d4657', '#55a19d', '#998241', '#eac578', '#ffd397'],
  arid_steppe: ['#263e4d', '#599699', '#9b6540', '#e3bd80', '#ffc180'],
  scorching_desert: ['#283c57', '#338895', '#b45a35', '#ffcf8b', '#ffb777'],
  boreal_cold: ['#0a314f', '#548faa', '#476b6c', '#b1c8a5', '#aeeaff'],
  polar_frigid: ['#14294d', '#508bad', '#6990ad', '#d2e8ef', '#defaff'],
  volcanic_torrid: ['#531628', '#e55723', '#4a2430', '#f47631', '#ff6834'],
  toxic_haze: ['#2b3641', '#71aa78', '#626342', '#d1c564', '#dcfd91'],
  barren_vacuum: palettes.default,
  gas_storm: ['#452f51', '#daae83', '#995345', '#ffda9c', '#e5c9ff'],
};

// Opposite arc sweeps put the far half behind the disc and the near half above it.
function ringHalf(sweep) {
  return `<g transform="rotate(-18 160 160)" fill="none" stroke="#f2d5a0">
    <path d="M-21 160 A181 45 0 0 ${sweep} 341 160" stroke-width="10" opacity=".38"/>
    <path d="M-30 160 A190 49 0 0 ${sweep} 350 160" stroke-width="2" opacity=".64"/>
  </g>`;
}

function planetSvg(planet, mapSeed, prefix) {
  const rand = seededPrng(`${mapSeed}:${planet.id}:${planet.planetClass}`);
  const s = planet.surface;
  const [deep, sea, land, sand, rim] = climatePalettes[s?.climate] ?? palettes[planet.biomeGroup] ?? palettes.default;
  const gas = s?.climate === 'gas_storm';
  const ring = s?.has_ring === true;
  const ice = (s?.ice_cap_bp ?? 0) / 10000;
  const clouds = (s?.cloud_cover_bp ?? 4500) / 10000;
  // On dry worlds draw inland seas over rock instead of leaving an ocean background.
  const water = (s?.sea_level_bp ?? 5000) / 10000;
  const dry = !gas && water < .5;
  const scale = s ? Math.sqrt(2 * Math.min(water, 1 - water)) : planet.biomeGroup === 'ocean' ? .33 : 1;
  const coasts = Array.from({ length: gas || !scale ? 0 : 18 }, () => {
    const cx = rand() * 320, cy = rand() * 320, size = (12 + rand() * 59) * scale;
    const phase = rand() * Math.PI * 2;
    const coast = Array.from({ length: 64 }, (_, i) => {
      const a = Math.PI * i / 32;
      const r = size * (0.65 + 0.28 * rand() + 0.22 * Math.sin(a * 3 + phase) + 0.16 * Math.cos(a * 7 - phase));
      return `${Math.round(cx + r * Math.cos(a))},${Math.round(cy + 0.72 * r * Math.sin(a))}`;
    });
    return `<polygon points="${coast.join(' ')}" fill="url(#${prefix}-${dry ? 'sea' : 'land'})" stroke="${sand}" stroke-width=".6"/>`;
  }).join('');
  const caps = ice > 0 ? [10, 310].map(y =>
    `<ellipse cx="160" cy="${y}" rx="165" ry="${150 * ice}" fill="#e1f5ff" opacity=".89"/>`
  ).join('') : '';
  const bands = Array.from({ length: Math.round(120 * clouds) }, () => {
    const x = Math.round(rand() * 350 - 110), y = Math.round(rand() * 340);
    const width = Math.round(30 + rand() * 180);
    const bend = Math.round((160 - y) * 0.16);
    return `<path d="M${x} ${y} q${width / 2} ${bend} ${width} 0 q-${width / 2} ${bend + Math.round(rand() * 10)} -${width} 0Z"/>`;
  }).join('');
  return `<svg class="pv-orb" role="img" aria-label="${esc(planet.name)}" viewBox="-36 -36 392 392">
    <defs>
      <clipPath id="${prefix}-disc"><circle cx="160" cy="160" r="150"/></clipPath>
      <radialGradient id="${prefix}-sea" cx=".32" cy=".28" r=".76"><stop stop-color="${sea}"/><stop offset="1" stop-color="${deep}"/></radialGradient>
      <linearGradient id="${prefix}-land" x2=".35" y2="1"><stop stop-color="${sand}"/><stop offset=".62" stop-color="${land}"/></linearGradient>
      <radialGradient id="${prefix}-night" cx=".29" cy=".27" r=".74">
        <stop stop-color="#fff9d8" stop-opacity=".2"/><stop offset=".44" stop-color="#000b1d" stop-opacity=".03"/>
        <stop offset=".81" stop-color="#02091b" stop-opacity=".82"/><stop offset="1" stop-color="#000614" stop-opacity=".98"/>
      </radialGradient>
      <radialGradient id="${prefix}-air">
        <stop offset=".71" stop-color="${rim}" stop-opacity="0"/><stop offset=".815" stop-color="${rim}" stop-opacity=".55"/>
        <stop offset=".84" stop-color="${rim}" stop-opacity=".12"/><stop offset="1" stop-color="${rim}" stop-opacity="0"/>
      </radialGradient>
    </defs>
    ${ring ? ringHalf(1) : ''}
    <circle cx="160" cy="160" r="150" fill="url(#${prefix}-${dry ? 'land' : 'sea'})"/>
    <g clip-path="url(#${prefix}-disc)"><g transform="rotate(-18 160 160)">${coasts}${caps}
      <g fill="${gas ? sand : '#fff'}" opacity=".28">${bands}</g></g></g>
    <circle cx="160" cy="160" r="150" fill="url(#${prefix}-night)"/>
    <circle cx="160" cy="160" r="184" fill="url(#${prefix}-air)"/>
    ${ring ? ringHalf(0) : ''}
  </svg>`;
}

function fallback(illustration, overlay, selectedId, prefix) {
  const tiles = overlay?.districts.map(d =>
    `<button type="button" data-pv-district-tile="${esc(d.id)}" aria-pressed="${d.id === selectedId}"
      title="${esc(d.displayOwner)}">${swatch(d, prefix + '-tile-' + d.id)}<span>${esc(d.name)}</span></button>`
  ).join('');
  return `${illustration}
    <small>当前环境未启用 WebGL · 二维概览模式</small>
    ${tiles ? `<div class="pv-tiles">${tiles}</div>` : ''}`;
}

function planetBadges(p) {
  return `${p.isCapital ? '<span class="pv-badge">首都</span>' : ''}
    <span class="pv-pill ${p.habitable ? '' : 'pv-rock'}">${p.habitable ? '宜居' : '非宜居'}</span>`;
}

function inlineHeader(planet, planets, in3D, options) {
  return `<div class="pv-row pv-inline-actions">
      <button type="button" data-pv-inline-back>← 返回星系</button>
      ${in3D ? '<button type="button" data-pv-reset>复位视角</button>' : ''}
      ${planet.isOwned && options.onExpandModal ? '<button type="button" data-pv-inline-expand>⤢ 放大</button>' : ''}
    </div>
    <div class="pv-switcher" role="group" aria-label="切换同星系行星">
      ${planets.map(p => `<button type="button" data-pv-inline-switch="${esc(p.id)}" aria-pressed="${p.id === planet.id}">
        <strong>${esc(p.name)}</strong>${planetBadges(p)}</button>`).join('')}
    </div>
    <div class="pv-title"><h2>${esc(planet.name)}</h2>${planetBadges(planet)}</div>
    <div class="pv-meta"><span>${esc(planet.planetClassLabel)}</span>
      <span title="${esc(planet.populationUnitsFormatted)}">人口 <b>${planet.populationFormatted}</b></span>
      <span>${esc(planet.governanceLabel)}</span></div>`;
}

function inlineDetails(planet, districtHtml, options) {
  const operational = planet.stage.kind === 'operational';
  const governed = planet.isOwned && (planet.isCapital || operational || planet.stage.kind === 'colony');
  const deposits = (planet.deposits ?? []).map(d =>
    line(`⛏ ${esc(resLabel(d.resource_id))}`, `${fmtMoney(d.base_capacity)} / 月`)
  ).join('');
  return `${districtHtml ? `<h3 class="pv-section-title">首都家族分区</h3>${districtHtml}` : ''}
    ${governed ? governance(planet) : `<section class="pv-governance">
      <div class="pv-row"><h3>${planet.habitable ? '🌍 宜居星球' : '🪨 非宜居星球'}</h3>
        <span class="pv-pill">${esc(planet.stage.label)}</span></div>
      ${line('所在星系', esc(planet.systemName))}
      ${line('星球归属', esc(planet.ownerPolityName || (planet.ownerPolityId ? '未知政权' : '尚未殖民')))}
      ${planet.population ? line('人口', planet.populationFormatted) : ''}
    </section>`}
    ${planet.isOwned && operational && options.onInspectTaxes
      ? '<button type="button" class="pv-action" data-pv-inline-taxes>🏛 税政企业 / 地方保护</button>' : ''}
    ${planet.canColonize && options.onColonize
      ? '<button type="button" class="pv-action" data-pv-inline-colonize>🏛 派遣殖民团建城</button>' : ''}
    ${climateDossier(planet.surfaceSummary)}
    ${deposits ? `<h4 class="pv-section-title">已探明矿脉</h4>${deposits}` : ''}`;
}

export function createPlanetView() {
  const { open, update, close } = createPlanetSurface();
  return { open, update, close };
}

export function createInlinePlanetPanel(hostEl, options = {}) {
  const { setPlanet, update, close, isOpen, getPlanetId, getDebug } = createPlanetSurface(hostEl, options);
  return { setPlanet, update, close, isOpen, getPlanetId, getDebug };
}

// The two surfaces share rendering and selection logic, but never a camera or a canvas.
function createPlanetSurface(hostEl = null, options = {}) {
  const inline = !!hostEl;
  const prefix = inline ? 'pv-inline' : 'pv';
  let systemOrder = null;
  let surface = null, parts = null, globe = null;
  let currentView = null, context = null, planet = null, overlay = null;
  let illustration = null, illustrationKey = null;
  let selectedPlanetId = null, selectedDistrictId = null, hoveredDistrictId = null;
  let demoMode = false, demoScenarioId = DEMO_SCENARIOS[0].id, fallbackActive = false;

  function clearDemo() {
    selectedDistrictId = hoveredDistrictId = null;
    overlay = null;
    demoMode = false;
    demoScenarioId = DEMO_SCENARIOS[0].id;
  }

  function close() {
    const d = surface;
    surface = null;
    globe?.dispose();
    globe = null;
    currentView = context = planet = parts = selectedPlanetId = illustration = illustrationKey = null;
    systemOrder = null;
    fallbackActive = false;
    clearDemo();
    if (d) {
      d.onclick = d.onchange = d.onclose = null;
      if (d.open) d.close();
      d.remove();
    }
  }

  const district = id => overlay?.districts.find(d => d.id === id);

  function drawHud() {
    const target = district(hoveredDistrictId) ?? district(selectedDistrictId);
    const hint = target ? `${target.name} · ${target.displayOwner}`
      : fallbackActive ? planet.systemName : '拖动旋转 · 滚轮或双指缩放';
    morphHtml(parts.hud, `${demoMode ? demoBadge : ''}
      <span class="pv-hint">${esc(hint)}</span><time data-pv-pill-date>${esc(context.date)}</time>`);
  }

  function drawDetails() {
    drawHud();
    const districtHtml = planet.isCapital && (!inline || planet.isOwned)
      ? districts(overlay, district(selectedDistrictId), context, prefix) : '';
    const content = inline ? inlineDetails(planet, districtHtml, options)
      : districtHtml + climateDossier(planet.surfaceSummary) + (overlay ? '' : governance(planet));
    morphHtml(parts.sidebar, content);
    if (fallbackActive) {
      const s = planet.surface;
      const key = JSON.stringify([context.mapSeed, planet.id, planet.name, planet.planetClass,
        s?.climate, s?.sea_level_bp, s?.ice_cap_bp, s?.cloud_cover_bp, s?.has_ring]);
      if (key !== illustrationKey) {
        illustration = planetSvg(planet, context.mapSeed, prefix);
        illustrationKey = key;
      }
      morphHtml(parts.fallback, fallback(illustration, overlay, selectedDistrictId, prefix));
    }
  }

  function selectDistrict(id) {
    if (!district(id)) return;
    selectedDistrictId = id;
    hoveredDistrictId = null;
    globe?.setSelection(id);
    drawDetails();
    const detail = parts.sidebar.querySelector('[data-pv-district-detail]');
    if (detail && detail.offsetTop > parts.sidebar.scrollTop + parts.sidebar.clientHeight - 120) {
      parts.sidebar.scrollTop = detail.offsetTop - (parts.sidebar.querySelector('.pv-demo-head')?.offsetHeight ?? 0);
    }
  }

  function initGlobe() {
    const owner = surface;
    const forceFallback = !!window.__STARCOMPANY_FORCE_PLANET_2D ||
      new URLSearchParams(window.location.search).get('planet_fallback') === '1';
    if (!forceFallback && isWebGLAvailable()) {
      globe = createPlanetGlobe(parts.canvas, {
        forceFallback,
        onSelectDistrict(id) {
          if (surface === owner && !fallbackActive) selectDistrict(id);
        },
        onHoverDistrict(id) {
          if (surface !== owner || !overlay || fallbackActive || hoveredDistrictId === id) return;
          hoveredDistrictId = id;
          drawHud();
        },
        onError() {
          // A renderer can report failure synchronously during construction or a texture update.
          queueMicrotask(() => {
            if (surface !== owner || fallbackActive) return;
            fallbackActive = true;
            globe?.dispose();
            globe = null;
            hoveredDistrictId = null;
            update(currentView);
          });
        },
      });
    }
    fallbackActive = !globe;
  }

  function isOpen() {
    return inline ? !!surface : !!surface?.open;
  }

  function update(view, startDemo = false) {
    if (!isOpen()) return;
    if (view?.seat === 'corp' || view?.seat?.kind === 'corp') return close();
    currentView = view;
    const previousSeed = context?.mapSeed;
    context = extractPlanetContext(view);
    const previous = planet;
    planet = inline ? context.allPlanetsById.get(selectedPlanetId)
      : context.planets.find(p => p.id === selectedPlanetId) ?? context.planets[0];
    if (!context.ready || !planet) {
      if (inline) return close();
      clearDemo();
      globe?.setDistricts([], { selectedId: null, showOverlay: false });
      parts.canvas.hidden = parts.fallback.hidden = true;
      morphHtml(parts.header, `<h2 id="pv-heading">星球视图</h2>${closeButton}`);
      morphHtml(parts.hud, '');
      morphHtml(parts.fallback, '');
      morphHtml(parts.sidebar, `<p role="status">${context.ready ? '暂无本国星球' : '正在等待帝国疆域数据...'}</p>`);
      return;
    }

    // claim_system sets the system owner while the planet itself remains unowned
    // until colonize_planet succeeds. Keep that distinction in the owned picker.
    if (inline && !planet.canColonize && planet.ownerPolityId == null &&
        planet.habitable && planet.stage.kind === 'claimed') {
      const system = view.galaxy.systems.find(s => s?.id === planet.systemId);
      if (system?.owner_polity != null && system.owner_polity === context.myPolity.id && !system.occupied_by) {
        planet = { ...planet, canColonize: true };
      }
    }
    const capital = planet.isCapital && (!inline || planet.isOwned);
    if (!capital || previous?.id !== planet.id || previousSeed !== context.mapSeed) clearDemo();
    if (capital && startDemo) demoMode = true;
    if (planet.hasRealDistrictData && demoMode) clearDemo();
    if (previous?.id !== planet.id) parts.sidebar.scrollTop = 0;
    selectedPlanetId = planet.id;
    const result = capital ? getCapitalDistricts({ planet, context, demoMode, demoScenarioId }) : null;
    overlay = result?.districts.length ? result : null;
    if (!district(selectedDistrictId)) selectedDistrictId = null;
    if (!district(hoveredDistrictId)) hoveredDistrictId = null;

    if (!globe && !fallbackActive) {
      parts.canvas.hidden = false;
      initGlobe();
    }
    parts.canvas.hidden = fallbackActive;
    parts.fallback.hidden = !fallbackActive;
    if (inline) {
      const siblings = Array.from(context.allPlanetsById.values()).filter(p => p.systemId === planet.systemId);
      if (systemOrder) siblings.sort((a, b) =>
        (systemOrder.get(a.id) ?? Infinity) - (systemOrder.get(b.id) ?? Infinity));
      morphHtml(parts.header, inlineHeader(planet, siblings, !!globe, options));
    } else {
      morphHtml(parts.header, header(planet, context.planets, !!globe));
      const select = parts.header.querySelector('select');
      if (select.value !== selectedPlanetId) select.value = selectedPlanetId;
    }
    drawDetails();
    globe?.setPlanet({
      mapSeed: context.mapSeed, planetId: planet.id,
      planetClass: planet.planetClass, isCapital: planet.isCapital,
      population: planet.population, surface: planet.surface,
    });
    globe?.setDistricts(overlay?.districts ?? [], { selectedId: selectedDistrictId, showOverlay: !!overlay });
  }

  function onClick(event) {
    const button = event.target.closest('button');
    if (!button) return;
    const data = button.dataset;
    if ('pvClose' in data) return close();
    if ('pvReset' in data) return globe?.resetView();
    if (inline) {
      if ('pvInlineBack' in data) {
        close();
        return options.onClose?.();
      }
      if (data.pvInlineSwitch) {
        selectedPlanetId = data.pvInlineSwitch;
        return update(currentView);
      }
      if ('pvInlineExpand' in data && planet.isOwned) return options.onExpandModal?.(planet.id, { demoMode });
      if ('pvInlineTaxes' in data && planet.isOwned && planet.stage.kind === 'operational') {
        return options.onInspectTaxes?.(planet.id);
      }
      if ('pvInlineColonize' in data && planet.canColonize) return options.onColonize?.(planet.id);
    }
    if (!planet?.isCapital) return;
    if ('pvDemoToggle' in data) {
      if (demoMode) clearDemo();
      else demoMode = true;
      parts.sidebar.scrollTop = 0;
      update(currentView);
    } else if (data.pvScenario && demoMode) {
      demoScenarioId = data.pvScenario;
      update(currentView);
    } else if (data.pvLegendItem) {
      const group = overlay?.legend.find(g => g.key === data.pvLegendItem);
      if (group) selectDistrict(group.districtIds[0]);
    } else if (data.pvDistrictTile) {
      selectDistrict(data.pvDistrictTile);
    }
  }

  function getDebug() {
    return {
      selectedPlanetId, selectedDistrictId, demoMode, demoScenarioId, fallbackActive,
      camera: globe?.getCameraState?.() ?? null, globeStats: globe?.getStats?.() ?? null,
    };
  }

  function mountSurface() {
    ensureStyle();
    const d = document.createElement(inline ? 'section' : 'dialog');
    surface = d;
    d.className = inline ? 'pv pv-inline' : 'pv';
    if (inline) {
      d.dataset.pvInline = '';
      d.setAttribute('aria-label', '星球视图');
    } else {
      d.dataset.planetView = '';
      d.setAttribute('aria-labelledby', 'pv-heading');
    }
    // Only the four leaf panels are morphed. The renderer owns the canvas mount.
    function mount(parent, name, tag = 'div') {
      const node = document.createElement(tag);
      node.className = `pv-${name}`;
      node.setAttribute(`data-pv-${name}`, '');
      parent.append(node);
      return node;
    }
    const top = mount(d, inline ? 'inline-header' : 'header', 'header');
    const main = inline ? d : mount(d, 'main');
    const stage = mount(main, 'stage');
    parts = {
      header: top,
      canvas: mount(stage, 'stage-canvas'),
      fallback: mount(stage, 'fallback'),
      hud: mount(stage, 'stage-hud'),
      sidebar: mount(main, 'sidebar', 'aside'),
    };
    parts.fallback.hidden = true;
    d.__planetViewDebug = getDebug;
    d.onclick = onClick;
    if (inline) {
      parts.canvas.dataset.pvInlineCanvas = '';
      hostEl.replaceChildren(d);
      return;
    }
    d.onchange = event => {
      if (!event.target.matches('[data-pv-planet-select]')) return;
      selectedPlanetId = event.target.value;
      update(currentView);
    };
    d.onclose = () => { if (surface === d) close(); };
    document.body.append(d);
    d.showModal();
  }

  function open(view, planetId = null, opts = {}) {
    if (surface && !surface.open) close();
    clearDemo();
    selectedPlanetId = planetId == null ? null : String(planetId);
    if (!surface) mountSurface();
    update(view, opts.demoMode === true);
  }

  function setPlanet(view, planetId, systemPlanets = null) {
    selectedPlanetId = String(planetId);
    systemOrder = systemPlanets && new Map(systemPlanets.map((p, i) => [String(p.id ?? p), i]));
    if (!surface) mountSurface();
    update(view);
  }

  return { open, setPlanet, update, close, isOpen, getPlanetId: () => selectedPlanetId, getDebug };
}
