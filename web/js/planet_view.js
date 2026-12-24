import { morphHtml } from './dom_morph.js';
import {
  DEMO_SCENARIOS, extractPlanetContext, fmtBp, fmtMoney, getCapitalDistricts,
  houseCrestSvg, resolveDistrictDetail, seededPrng,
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
const swatch = item => `<i class="pv-swatch ${item.pattern}" style="background-color:${item.color}" aria-hidden="true"></i>`;
const delta = n => `<span class="${n < 0 ? 'pv-loss' : n > 0 ? 'pv-gain' : ''}">${n > 0 ? '+' : ''}${fmtMoney(n)}</span>`;

function header(planet, planets, in3D) {
  const options = planets.map(p =>
    `<option value="${esc(p.id)}" ${p.id === planet.id ? 'selected' : ''}>${esc(p.name)}</option>`
  ).join('');
  return `<div class="pv-title"><h2 id="pv-heading">${esc(planet.name)}</h2>
    ${planet.isCapital ? '<span class="pv-badge">首都</span>' : ''}</div>
    <div class="pv-meta"><span>${esc(planet.planetClassLabel)}</span>
      <span title="${planet.populationUnitsFormatted} · 1 POP = 10 人">人口 <b>${planet.populationFormatted}</b></span>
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

function districtDetail(detail) {
  const { districtId, districtName, house, incomeItems } = detail;
  if (!house) {
    return `<section data-pv-district-detail="${esc(districtId)}">
      <div class="pv-row"><h3>${esc(districtName)}</h3><span class="pv-pill">${swatch(detail)}${esc(detail.ownerLabel)}</span></div>
      <p>${esc(detail.description)}</p></section>`;
  }

  const ledger = incomeItems.map(({ label, value, isExpense }) => line(esc(label),
    isExpense && value > 0 ? `<span class="pv-loss">−${fmtMoney(value)}</span>` : delta(value)
  )).join('');
  const history = house.history.map(n => `<span>${delta(n)}</span>`).join('');
  return `<section data-pv-district-detail="${esc(districtId)}">
    <div class="pv-house">${houseCrestSvg(house.id)}
      <div><small>${esc(districtName)}${detail.houseIsDemoSample ? ' · 样例家族' : ''}</small>
        <h3>${esc(house.name)}</h3>${esc(house.rank)} · 第 ${house.generation} 代</div></div>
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

function sidebar(planet, overlay, selected, context) {
  if (!planet.isCapital) return governance(planet);
  if (!overlay) {
    return `<section data-pv-empty-districts>
      <h3>暂无地块数据</h3>
      <p>首都尚无地块权属记录。可在本地预览分区变化，演示不会写入存档。</p>
      <button type="button" data-pv-demo-toggle>开启分区演示</button>
    </section>${governance(planet)}`;
  }

  const scenarios = DEMO_SCENARIOS.map(s =>
    `<button type="button" data-pv-scenario="${s.id}" aria-pressed="${s.id === overlay.scenario.id}"
      title="${esc(s.label)}">${esc(s.label.split(' · ').at(-1))}</button>`
  ).join('');
  const legend = overlay.legend.map(group =>
    `<button type="button" data-pv-legend-item="${esc(group.key)}" data-pv-legend-kind="${group.kind}"
      data-pv-house-id="${esc(group.houseId)}" aria-pressed="${group.districtIds.includes(selected?.id)}">
      ${swatch(group)}<span>${esc(group.label)}</span><span class="pv-legend-count">${group.districtCount}</span>
    </button>`
  ).join('');
  return `<div class="pv-row pv-demo-head">${demoBadge}
      <button type="button" data-pv-demo-toggle>退出分区演示</button></div>
    <div class="pv-scenarios" role="group" aria-label="演示格局">${scenarios}</div>
    <p class="pv-summary">${esc(overlay.scenario.summary)}</p>
    <div class="pv-legend" role="group" aria-label="分区图例">${legend}</div>
    ${selected ? districtDetail(resolveDistrictDetail(selected, context)) : '<p>选择星球分区或图例，查看归属与详情。</p>'}`;
}

// Illustration only. Districts are separate controls, never inferred from the terrain.
const palettes = {
  continental: ['#0e3b60', '#3594b2', '#589065', '#c5bd7b', '#8ee5ff'],
  ocean: ['#102a68', '#168fc6', '#29b6bc', '#96ebe1', '#97eaff'],
  arid: ['#793e31', '#d58149', '#a45132', '#ffd188', '#ffbc79'],
  default: ['#403955', '#817e9c', '#565570', '#c8bac7', '#c8d6ff'],
};

function planetSvg(planet, mapSeed) {
  const rand = seededPrng(`${mapSeed}:${planet.id}:${planet.planetClass}`);
  const [deep, sea, land, sand, rim] = palettes[planet.biomeGroup];
  const scale = planet.biomeGroup === 'ocean' ? 0.33 : 1;
  const continents = Array.from({ length: 18 }, () => {
    const cx = rand() * 320, cy = rand() * 320, size = (12 + rand() * 59) * scale;
    const phase = rand() * Math.PI * 2;
    const coast = Array.from({ length: 64 }, (_, i) => {
      const a = Math.PI * i / 32;
      const r = size * (0.65 + 0.28 * rand() + 0.22 * Math.sin(a * 3 + phase) + 0.16 * Math.cos(a * 7 - phase));
      return `${Math.round(cx + r * Math.cos(a))},${Math.round(cy + 0.72 * r * Math.sin(a))}`;
    });
    return `<polygon points="${coast.join(' ')}" fill="url(#pv-land)" stroke="${sand}" stroke-width=".6"/>`;
  }).join('');
  const bands = Array.from({ length: 54 }, () => {
    const x = Math.round(rand() * 350 - 110), y = Math.round(rand() * 340);
    const width = Math.round(30 + rand() * 180);
    const bend = Math.round((160 - y) * 0.16);
    return `<path d="M${x} ${y} q${width / 2} ${bend} ${width} 0 q-${width / 2} ${bend + Math.round(rand() * 10)} -${width} 0Z"/>`;
  }).join('');
  return `<svg class="pv-orb" role="img" aria-label="${esc(planet.name)}" viewBox="-36 -36 392 392">
    <defs>
      <clipPath id="pv-disc"><circle cx="160" cy="160" r="150"/></clipPath>
      <radialGradient id="pv-sea" cx=".32" cy=".28" r=".76"><stop stop-color="${sea}"/><stop offset="1" stop-color="${deep}"/></radialGradient>
      <linearGradient id="pv-land" x2=".35" y2="1"><stop stop-color="${sand}"/><stop offset=".62" stop-color="${land}"/></linearGradient>
      <radialGradient id="pv-night" cx=".29" cy=".27" r=".74">
        <stop stop-color="#fff9d8" stop-opacity=".2"/><stop offset=".44" stop-color="#000b1d" stop-opacity=".03"/>
        <stop offset=".81" stop-color="#02091b" stop-opacity=".82"/><stop offset="1" stop-color="#000614" stop-opacity=".98"/>
      </radialGradient>
      <radialGradient id="pv-air">
        <stop offset=".71" stop-color="${rim}" stop-opacity="0"/><stop offset=".815" stop-color="${rim}" stop-opacity=".55"/>
        <stop offset=".84" stop-color="${rim}" stop-opacity=".12"/><stop offset="1" stop-color="${rim}" stop-opacity="0"/>
      </radialGradient>
    </defs>
    <circle cx="160" cy="160" r="150" fill="url(#pv-sea)"/>
    <g clip-path="url(#pv-disc)"><g transform="rotate(-18 160 160)">${continents}
      <g fill="#fff" opacity=".28">${bands}</g></g></g>
    <circle cx="160" cy="160" r="150" fill="url(#pv-night)"/>
    <circle cx="160" cy="160" r="184" fill="url(#pv-air)"/>
  </svg>`;
}

function fallback(illustration, overlay, selectedId) {
  const tiles = overlay?.districts.map(d =>
    `<button type="button" data-pv-district-tile="${esc(d.id)}" aria-pressed="${d.id === selectedId}"
      title="${esc(d.displayOwner)}">${swatch(d)}<span>${esc(d.name)}</span></button>`
  ).join('');
  return `${illustration}
    <small>当前环境未启用 WebGL · 二维概览模式</small>
    ${tiles ? `<div class="pv-tiles">${tiles}</div>` : ''}`;
}

export function createPlanetView() {
  let dialog = null, parts = null, globe = null;
  let currentView = null, context = null, planet = null, overlay = null;
  let illustration = null;
  let selectedPlanetId = null, selectedDistrictId = null, hoveredDistrictId = null;
  let demoMode = false, demoScenarioId = DEMO_SCENARIOS[0].id, fallbackActive = false;

  function clearDemo() {
    selectedDistrictId = hoveredDistrictId = null;
    overlay = null;
    demoMode = false;
    demoScenarioId = DEMO_SCENARIOS[0].id;
  }

  function close() {
    const d = dialog;
    dialog = null;
    globe?.dispose();
    globe = null;
    currentView = context = planet = parts = selectedPlanetId = illustration = null;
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
    morphHtml(parts.sidebar, sidebar(planet, overlay, district(selectedDistrictId), context));
    if (fallbackActive) {
      illustration ??= planetSvg(planet, context.mapSeed);
      morphHtml(parts.fallback, fallback(illustration, overlay, selectedDistrictId));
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
      parts.sidebar.scrollTop = detail.offsetTop - parts.sidebar.querySelector('.pv-demo-head').offsetHeight;
    }
  }

  function initGlobe() {
    const owner = dialog;
    const forceFallback = !!window.__STARCOMPANY_FORCE_PLANET_2D ||
      new URLSearchParams(window.location.search).get('planet_fallback') === '1';
    if (!forceFallback && isWebGLAvailable()) {
      globe = createPlanetGlobe(parts.canvas, {
        forceFallback,
        onSelectDistrict(id) {
          if (dialog === owner && !fallbackActive) selectDistrict(id);
        },
        onHoverDistrict(id) {
          if (dialog !== owner || !overlay || fallbackActive || hoveredDistrictId === id) return;
          hoveredDistrictId = id;
          drawHud();
        },
        onError() {
          // A renderer can report failure synchronously during construction or a texture update.
          queueMicrotask(() => {
            if (dialog !== owner || fallbackActive) return;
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

  function update(view) {
    if (!dialog?.open) return;
    if (view?.seat === 'corp' || view?.seat?.kind === 'corp') return close();
    currentView = view;
    const previousSeed = context?.mapSeed;
    context = extractPlanetContext(view);
    const previous = planet;
    planet = context.planets.find(p => p.id === selectedPlanetId) ?? context.planets[0];
    if (!context.ready || !planet) {
      clearDemo();
      globe?.setDistricts([], { selectedId: null, showOverlay: false });
      parts.canvas.hidden = parts.fallback.hidden = true;
      morphHtml(parts.header, `<h2 id="pv-heading">星球视图</h2>${closeButton}`);
      morphHtml(parts.hud, '');
      morphHtml(parts.fallback, '');
      morphHtml(parts.sidebar, `<p role="status">${context.ready ? '暂无本国星球' : '正在等待帝国疆域数据...'}</p>`);
      return;
    }

    if (!planet.isCapital || previous?.id !== planet.id) clearDemo();
    if (previous?.id !== planet.id) parts.sidebar.scrollTop = 0;
    selectedPlanetId = planet.id;
    overlay = demoMode ? getCapitalDistricts({ planet, context, demoMode, demoScenarioId }) : null;
    if (!district(selectedDistrictId)) selectedDistrictId = null;
    if (!district(hoveredDistrictId)) hoveredDistrictId = null;

    if (previous?.id !== planet.id || previous?.planetClass !== planet.planetClass ||
        previous?.name !== planet.name || previousSeed !== context.mapSeed) illustration = null;
    if (!globe && !fallbackActive) {
      parts.canvas.hidden = false;
      initGlobe();
    }
    parts.canvas.hidden = fallbackActive;
    parts.fallback.hidden = !fallbackActive;
    morphHtml(parts.header, header(planet, context.planets, !!globe));
    const select = parts.header.querySelector('select');
    if (select.value !== selectedPlanetId) select.value = selectedPlanetId;
    drawDetails();
    globe?.setPlanet({
      mapSeed: context.mapSeed, planetId: planet.id,
      planetClass: planet.planetClass, isCapital: planet.isCapital,
    });
    globe?.setDistricts(overlay?.districts ?? [], { selectedId: selectedDistrictId, showOverlay: !!overlay });
  }

  function onClick(event) {
    const button = event.target.closest('button');
    if (!button) return;
    const data = button.dataset;
    if ('pvClose' in data) return close();
    if ('pvReset' in data) return globe?.resetView();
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

  function open(view, planetId = null) {
    if (dialog && !dialog.open) close();
    if (planetId != null) selectedPlanetId = String(planetId);
    if (dialog) return update(view);
    ensureStyle();
    const d = document.createElement('dialog');
    dialog = d;
    d.className = 'pv';
    d.dataset.planetView = '';
    d.setAttribute('aria-labelledby', 'pv-heading');
    // Only the four leaf panels are morphed. The renderer owns the canvas mount.
    function mount(parent, name, tag = 'div') {
      const node = document.createElement(tag);
      node.className = `pv-${name}`;
      node.setAttribute(`data-pv-${name}`, '');
      parent.append(node);
      return node;
    }
    const top = mount(d, 'header', 'header');
    const main = mount(d, 'main');
    const stage = mount(main, 'stage');
    parts = {
      header: top,
      canvas: mount(stage, 'stage-canvas'),
      fallback: mount(stage, 'fallback'),
      hud: mount(stage, 'stage-hud'),
      sidebar: mount(main, 'sidebar', 'aside'),
    };
    parts.fallback.hidden = true;
    d.__planetViewDebug = () => ({
      selectedPlanetId, selectedDistrictId, demoMode, demoScenarioId, fallbackActive,
      camera: globe?.getCameraState?.() ?? null, globeStats: globe?.getStats?.() ?? null,
    });
    d.onclick = onClick;
    d.onchange = event => {
      if (!event.target.matches('[data-pv-planet-select]')) return;
      selectedPlanetId = event.target.value;
      update(currentView);
    };
    d.onclose = () => { if (dialog === d) close(); };
    document.body.append(d);
    d.showModal();
    update(view);
  }

  return { open, update, close };
}
