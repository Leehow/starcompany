/**
 * StarCompany Warhammer 40K-Inspired Stellaris-Style Galactic Star Map
 * - Pure zero-dependency SVG galactic map (pan, cursor-zoom, smooth camera focus)
 * - Gothic brass astrolabe & Astronomican coordinate arcs + dramatic Western Warp Storm Rift
 * - Exact Sutherland-Hodgman clipped Voronoi territories for 7 polities across 20 star systems
 * - 7 custom vector 40K-inspired emblems (Rogue Trader Aquila-Gear, Mechanicus Cog,
 *   Navigator Wings, Imperial Navy Shield, Aeldari Rune, Eight-Pointed Chaos Star, Ork Jaw)
 * - Clear callouts for Player Company HQ & Orbital Shipyard, all faction/empire capitals,
 *   3 live NPC competing shipyards, active player fleets & Chaos/Ork frontlines
 */

const SVG_NS = 'http://www.w3.org/2000/svg';
const MAP_W = 1200;
const MAP_H = 760;
const TERRITORY_RADIUS = 136;

const STAR_CLASS_META = {
  G: { label: 'G 型黄矮星', core: '#fef9c3', mid: '#fde047', glow: '#f59e0b', r: 8.5 },
  A: { label: 'A 型蓝白主序星', core: '#ffffff', mid: '#e0f2fe', glow: '#38bdf8', r: 9.0 },
  B: { label: 'B 型高能蓝巨星', core: '#ffffff', mid: '#bae6fd', glow: '#0ea5e9', r: 10.5 },
  K: { label: 'K 型橙矮星', core: '#ffedd5', mid: '#fdba74', glow: '#ea580c', r: 8.2 },
  M: { label: 'M 型红矮星', core: '#fee2e2', mid: '#fca5a5', glow: '#dc2626', r: 7.8 },
  neutron: { label: '高能中子星 / 脉冲星', core: '#ffffff', mid: '#a5f3fc', glow: '#06b6d4', r: 7.5 },
  binary: { label: '双星引力系统', core: '#fef08a', mid: '#7dd3fc', glow: '#38bdf8', r: 8.5 },
};

const NPC_ICONS = {
  npc_iron_anvil: '🏭',
  npc_aegis_works: '🛡',
  npc_quasar_rd: '🔬',
};

const KIND_LABELS = {
  player_hq: '己方行商特许铸造区',
  client_faction: '帝国星区派系（发单客户）',
  galactic_empire: '异形 / 混沌割据势力',
};

function el(tag, text, cls) {
  const n = document.createElement(tag);
  if (text != null) n.textContent = text;
  if (cls) n.className = cls;
  return n;
}

function svgEl(tag, attrs = {}, parent = null) {
  const n = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v != null) n.setAttribute(k, String(v));
  }
  if (parent) parent.appendChild(n);
  return n;
}

function fmt2(v) {
  if (v == null || Number.isNaN(Number(v))) return '0.00';
  return Number(v).toFixed(2);
}

/**
 * Draw custom Warhammer 40K-inspired gothic geometric vector emblem centered at (cx, cy).
 */
function appendPolityEmblem(parent, emblemId, cx, cy, size, fill, stroke) {
  const g = svgEl('g', { transform: `translate(${cx}, ${cy}) scale(${size / 42})` }, parent);

  // Gothic octagonal heraldic shield frame
  svgEl('polygon', {
    points: '-8,-20 8,-20 20,-8 20,8 8,20 -8,20 -20,8 -20,-8',
    fill: 'rgba(8, 12, 20, 0.82)',
    stroke,
    'stroke-width': 1.6,
  }, g);

  if (emblemId === 'aquila_gear') {
    // Player Rogue Trader Orbital Shipyard: Imperial twin wings + Mechanicus gear + star
    svgEl('path', {
      d: 'M -15,-3 L -6,-7 L -6,3 L -14,7 L -11,1 Z M 15,-3 L 6,-7 L 6,3 L 14,7 L 11,1 Z',
      fill: stroke,
    }, g);
    svgEl('circle', { cx: 0, cy: 0, r: 7.5, fill: 'none', stroke: fill, 'stroke-width': 2.2, 'stroke-dasharray': '3.4 2.5' }, g);
    svgEl('path', { d: 'M 0,-6 L 2,-2 L 6,0 L 2,2 L 0,6 L -2,2 L -6,0 L -2,-2 Z', fill: '#fef3c7' }, g);
  } else if (emblemId === 'cog_skull') {
    // Mechanicus Mining Guild: classic heavy cogwheel + central geometric skull/core
    svgEl('circle', { cx: 0, cy: 0, r: 12, fill: 'none', stroke, 'stroke-width': 3.4, 'stroke-dasharray': '4.4 5.0' }, g);
    svgEl('circle', { cx: 0, cy: 0, r: 8.5, fill: 'rgba(194,65,12,0.28)', stroke: fill, 'stroke-width': 1.4 }, g);
    svgEl('circle', { cx: 0, cy: -1.5, r: 4.5, fill: stroke }, g);
    svgEl('rect', { x: -2.8, y: 2.2, width: 5.6, height: 3.4, rx: 1, fill: stroke }, g);
    svgEl('circle', { cx: -1.8, cy: -1.6, r: 1.1, fill: '#0b0f18' }, g);
    svgEl('circle', { cx: 1.8, cy: -1.6, r: 1.1, fill: '#0b0f18' }, g);
  } else if (emblemId === 'navigator_wings') {
    // Navigator House / Transit Consortium: Navigator Third Eye + sweeping star wings
    svgEl('path', { d: 'M -15,-2 Q -9,-9 -3,-4 Q -8,3 -14,5 Z M 15,-2 Q 9,-9 3,-4 Q 8,3 14,5 Z', fill: stroke }, g);
    svgEl('path', { d: 'M -7,0 Q 0,-7 7,0 Q 0,7 -7,0 Z', fill: 'rgba(3,105,161,0.45)', stroke: '#e0f2fe', 'stroke-width': 1.4 }, g);
    svgEl('circle', { cx: 0, cy: 0, r: 2.4, fill: '#38bdf8' }, g);
    svgEl('line', { x1: 0, y1: -12, x2: 0, y2: -7, stroke: '#bae6fd', 'stroke-width': 1.4 }, g);
    svgEl('line', { x1: 0, y1: 7, x2: 0, y2: 12, stroke: '#bae6fd', 'stroke-width': 1.4 }, g);
  } else if (emblemId === 'imperial_shield') {
    // Imperial Sector Navy: Gothic naval kite shield + sword + double chevron
    svgEl('path', { d: 'M 0,-13 L 11,-8 L 9,5 L 0,13 L -9,5 L -11,-8 Z', fill: 'rgba(67,56,202,0.38)', stroke, 'stroke-width': 1.8 }, g);
    svgEl('line', { x1: 0, y1: -10, x2: 0, y2: 9, stroke: '#e0e7ff', 'stroke-width': 1.9, 'stroke-linecap': 'round' }, g);
    svgEl('line', { x1: -5, y1: -4, x2: 5, y2: -4, stroke: '#e0e7ff', 'stroke-width': 1.9, 'stroke-linecap': 'round' }, g);
    svgEl('path', { d: 'M -5,4 L 0,0 L 5,4', fill: 'none', stroke, 'stroke-width': 1.8 }, g);
  } else if (emblemId === 'eldar_rune') {
    // Aeldari Craftworld: slender mystical crescent + diamond spirit rune
    svgEl('path', { d: 'M 0,-13 L 5,0 L 0,13 L -5,0 Z', fill: 'none', stroke, 'stroke-width': 1.8 }, g);
    svgEl('path', { d: 'M -10,-6 C -6,6 6,6 10,-6', fill: 'none', stroke: fill, 'stroke-width': 2.1, 'stroke-linecap': 'round' }, g);
    svgEl('circle', { cx: 0, cy: -1.5, r: 2.5, fill: '#a7f3d0' }, g);
  } else if (emblemId === 'chaos_star') {
    // Iconic Eight-Pointed Star of Chaos!
    svgEl('circle', { cx: 0, cy: 0, r: 5.5, fill: 'none', stroke, 'stroke-width': 1.8 }, g);
    for (let i = 0; i < 8; i++) {
      const ang = (i * Math.PI) / 4;
      const len = i % 2 === 0 ? 14 : 11.5;
      const x1 = Math.cos(ang) * 5.2;
      const y1 = Math.sin(ang) * 5.2;
      const x2 = Math.cos(ang) * len;
      const y2 = Math.sin(ang) * len;
      svgEl('line', { x1: x1.toFixed(1), y1: y1.toFixed(1), x2: x2.toFixed(1), y2: y2.toFixed(1), stroke, 'stroke-width': 1.8 }, g);
      // Small arrow barb at tip
      const bx1 = x2 - Math.cos(ang - 0.55) * 3.4;
      const by1 = y2 - Math.sin(ang - 0.55) * 3.4;
      const bx2 = x2 - Math.cos(ang + 0.55) * 3.4;
      const by2 = y2 - Math.sin(ang + 0.55) * 3.4;
      svgEl('polyline', {
        points: `${bx1.toFixed(1)},${by1.toFixed(1)} ${x2.toFixed(1)},${y2.toFixed(1)} ${bx2.toFixed(1)},${by2.toFixed(1)}`,
        fill: 'none',
        stroke,
        'stroke-width': 1.3,
      }, g);
    }
  } else {
    // Ork WAAAGH! Iron Jaw + Crossed Choppas
    svgEl('line', { x1: -11, y1: -10, x2: 11, y2: 10, stroke: fill, 'stroke-width': 2.4, 'stroke-linecap': 'round' }, g);
    svgEl('line', { x1: 11, y1: -10, x2: -11, y2: 10, stroke: fill, 'stroke-width': 2.4, 'stroke-linecap': 'round' }, g);
    svgEl('path', {
      d: 'M -10,-2 L -10,8 L -5,4 L 0,9 L 5,4 L 10,8 L 10,-2 L 6,1 L 0,-3 L -6,1 Z',
      fill: stroke,
      stroke: '#1a2e05',
      'stroke-width': 0.9,
    }, g);
  }
  return g;
}

function createMiniEmblemSvg(polity) {
  const svg = svgEl('svg', { viewBox: '-22 -22 44 44', width: 24, height: 24 });
  appendPolityEmblem(svg, polity.emblem, 0, 0, 38, polity.color, polity.border_color);
  return svg;
}

function clipPolygonHalfPlane(poly, mx, my, nx, ny) {
  if (!poly.length) return [];
  const out = [];
  const evalFn = (p) => (p.x - mx) * nx + (p.y - my) * ny;
  for (let i = 0; i < poly.length; i++) {
    const a = poly[i];
    const b = poly[(i + 1) % poly.length];
    const da = evalFn(a);
    const db = evalFn(b);
    const aIn = da <= 1e-6;
    const bIn = db <= 1e-6;
    if (aIn && bIn) {
      out.push(b);
    } else if (aIn && !bIn) {
      const t = da / (da - db);
      out.push({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
    } else if (!aIn && bIn) {
      const t = da / (da - db);
      out.push({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
      out.push(b);
    }
  }
  return out;
}

function computeTerritories(systems, radius = TERRITORY_RADIUS) {
  const cells = [];
  const N = 32;

  for (const s of systems) {
    let poly = [];
    for (let i = 0; i < N; i++) {
      const ang = (i / N) * Math.PI * 2;
      poly.push({
        x: Math.max(18, Math.min(MAP_W - 18, s.x + Math.cos(ang) * radius)),
        y: Math.max(18, Math.min(MAP_H - 18, s.y + Math.sin(ang) * radius)),
      });
    }
    for (const o of systems) {
      if (o.id === s.id) continue;
      const mx = (s.x + o.x) * 0.5;
      const my = (s.y + o.y) * 0.5;
      poly = clipPolygonHalfPlane(poly, mx, my, o.x - s.x, o.y - s.y);
      if (poly.length < 3) break;
    }
    cells.push({ system: s, poly });
  }

  const byPolity = new Map();
  for (const { system: s, poly } of cells) {
    if (poly.length < 3) continue;
    const pid = s.owner_id || 'player_core';
    if (!byPolity.has(pid)) {
      byPolity.set(pid, { polys: [], outerSegments: [], innerGlowSegments: [], systems: [] });
    }
    const bucket = byPolity.get(pid);
    bucket.polys.push(poly);
    bucket.systems.push(s);

    for (let i = 0; i < poly.length; i++) {
      const a = poly[i];
      const b = poly[(i + 1) % poly.length];
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const len = Math.hypot(dx, dy);
      if (len < 1.2) continue;

      const mx = (a.x + b.x) * 0.5;
      const my = (a.y + b.y) * 0.5;
      let nx = dy / len;
      let ny = -dx / len;
      if (nx * (mx - s.x) + ny * (my - s.y) < 0) {
        nx = -nx;
        ny = -ny;
      }

      const px = mx + nx * 3.2;
      const py = my + ny * 3.2;
      let nearest = null;
      let bestD2 = Infinity;
      for (const cand of systems) {
        const d2 = (cand.x - px) ** 2 + (cand.y - py) ** 2;
        if (d2 < bestD2) {
          bestD2 = d2;
          nearest = cand;
        }
      }
      const outside =
        px <= 19 ||
        px >= MAP_W - 19 ||
        py <= 19 ||
        py >= MAP_H - 19 ||
        Math.sqrt(bestD2) > radius + 1.8 ||
        nearest?.owner_id !== pid;

      if (outside) {
        const inset = 2.1;
        const glowInset = 5.6;
        bucket.outerSegments.push([
          { x: a.x - nx * inset, y: a.y - ny * inset },
          { x: b.x - nx * inset, y: b.y - ny * inset },
        ]);
        bucket.innerGlowSegments.push([
          { x: a.x - nx * glowInset, y: a.y - ny * glowInset },
          { x: b.x - nx * glowInset, y: b.y - ny * glowInset },
        ]);
      }
    }
  }
  return byPolity;
}

function computePolityLabelAnchor(polityId, ownedSystems, allSystems) {
  const presets = {
    player_core: { x: 604, y: 458 },
    mining_guild: { x: 296, y: 205 },
    ork_waaagh: { x: 186, y: 80 },
    aeldari_craftworld: { x: 878, y: 230 },
    transit_consortium: { x: 966, y: 472 },
    sector_navy: { x: 560, y: 556 },
    chaos_warband: { x: 202, y: 500 },
  };
  if (presets[polityId]) return presets[polityId];

  const cx = ownedSystems.reduce((sum, s) => sum + s.x, 0) / Math.max(1, ownedSystems.length);
  const cy = ownedSystems.reduce((sum, s) => sum + s.y, 0) / Math.max(1, ownedSystems.length);
  let x = cx;
  let y = cy;
  for (const s of allSystems) {
    const dx = x - s.x;
    const dy = y - s.y;
    const dist = Math.hypot(dx, dy);
    if (dist < 42) {
      const push = (44 - dist) / Math.max(1, dist);
      x += (dx || 12) * push;
      y += (dy || 18) * push;
    }
  }
  return { x, y };
}

const DEFAULT_CAM = { x: -24, y: -56, w: MAP_W + 48, h: MAP_H + 104 };

export function mountStarMap(container, rules, initialState, callbacks = {}) {
  container.replaceChildren();

  let state = initialState;
  let selectedSystemId = 'home';
  let intelMode = 'overview';
  let disposed = false;

  const filters = {
    borders: true,
    hyperlanes: true,
    warprift: true,
    shipyards: true,
    ecosystem: true,
    emblems: true,
  };

  let cam = { ...DEFAULT_CAM };
  let drag = null;

  const systems = rules.systems || [];
  const polities = rules.star_polities || [];
  const sysById = Object.fromEntries(systems.map((s) => [s.id, s]));
  const polityById = Object.fromEntries(polities.map((p) => [p.id, p]));
  const territories = computeTerritories(systems, TERRITORY_RADIUS);

  const layout = el('div', null, 'starmap-layout');
  const viewport = el('div', null, 'starmap-viewport');
  const intel = el('aside', null, 'starmap-intel');
  layout.append(viewport, intel);
  container.append(layout);

  const svg = svgEl('svg', {
    viewBox: `0 0 ${MAP_W} ${MAP_H}`,
    class: 'starmap-svg',
    role: 'img',
    'aria-label': '战锤星区战略星图',
  });
  viewport.append(svg);

  const tooltip = el('div', null, 'starmap-tooltip');
  tooltip.hidden = true;
  viewport.append(tooltip);

  // Floating HUD: Top-Left Layer Filters
  const hudTL = el('div', null, 'starmap-hud-tl');
  const filterDefs = [
    ['borders', '疆域'],
    ['hyperlanes', '航道'],
    ['warprift', '风暴裂隙'],
    ['shipyards', '总部/船厂'],
    ['ecosystem', '生态公司'],
    ['emblems', '军徽名称'],
  ];
  for (const [key, label] of filterDefs) {
    const b = el('button', label, 'map-filter-chip is-on');
    b.type = 'button';
    b.onclick = () => {
      filters[key] = !filters[key];
      b.classList.toggle('is-on', filters[key]);
      applyLayerVisibility();
    };
    hudTL.append(b);
  }
  viewport.append(hudTL);

  // Floating HUD: Top-Right Camera Controls
  const hudTR = el('div', null, 'starmap-hud-tr');
  const zoomOut = el('button', '－');
  zoomOut.type = 'button';
  zoomOut.title = '缩小';
  const zoomOutLabel = el('output', '100%');
  const zoomIn = el('button', '＋');
  zoomIn.type = 'button';
  zoomIn.title = '放大';
  const focusHqBtn = el('button', '🎯 定位总部');
  focusHqBtn.type = 'button';
  const resetBtn = el('button', '复位');
  resetBtn.type = 'button';
  hudTR.append(zoomOut, zoomOutLabel, zoomIn, focusHqBtn, resetBtn);
  viewport.append(hudTR);

  const hudBL = el('div', null, 'starmap-hud-bl');
  viewport.append(hudBL);

  // SVG Defs: Grimdark Nebulae, Warp Rift Gradient & Star Spectral Coronas
  const defs = svgEl('defs', {}, svg);

  const nebulae = [
    ['smNebMining', '30%', '28%', '30%', 'rgba(194, 65, 12, 0.16)'],
    ['smNebOrk', '14%', '16%', '22%', 'rgba(101, 163, 13, 0.14)'],
    ['smNebTransit', '82%', '62%', '32%', 'rgba(3, 105, 161, 0.15)'],
    ['smNebAurelia', '74%', '20%', '26%', 'rgba(16, 185, 129, 0.12)'],
    ['smNebChaos', '14%', '72%', '32%', 'rgba(190, 18, 60, 0.22)'],
    ['smNebCore', '49%', '51%', '25%', 'rgba(217, 119, 6, 0.14)'],
  ];
  for (const [id, cx, cy, r, color] of nebulae) {
    const rg = svgEl('radialGradient', { id, cx, cy, r }, defs);
    svgEl('stop', { offset: '0%', 'stop-color': color }, rg);
    svgEl('stop', { offset: '100%', 'stop-color': 'rgba(5, 8, 15, 0)' }, rg);
  }

  // Crimson-Violet Warp Storm Rift gradient
  const riftGrad = svgEl('linearGradient', { id: 'smWarpRiftGrad', x1: '0%', y1: '100%', x2: '100%', y2: '0%' }, defs);
  svgEl('stop', { offset: '0%', 'stop-color': '#9f1239', 'stop-opacity': 0.72 }, riftGrad);
  svgEl('stop', { offset: '45%', 'stop-color': '#7e22ce', 'stop-opacity': 0.58 }, riftGrad);
  svgEl('stop', { offset: '80%', 'stop-color': '#be123c', 'stop-opacity': 0.52 }, riftGrad);
  svgEl('stop', { offset: '100%', 'stop-color': '#4c1d95', 'stop-opacity': 0.12 }, riftGrad);

  for (const [cls, meta] of Object.entries(STAR_CLASS_META)) {
    const rg = svgEl('radialGradient', { id: `smStar_${cls}`, cx: '50%', cy: '50%', r: '50%' }, defs);
    svgEl('stop', { offset: '0%', 'stop-color': meta.core, 'stop-opacity': 1 }, rg);
    svgEl('stop', { offset: '36%', 'stop-color': meta.mid, 'stop-opacity': 0.9 }, rg);
    svgEl('stop', { offset: '70%', 'stop-color': meta.glow, 'stop-opacity': 0.35 }, rg);
    svgEl('stop', { offset: '100%', 'stop-color': meta.glow, 'stop-opacity': 0 }, rg);
  }

  // Static Grimdark Gothic Galactic Backdrop
  const bgG = svgEl('g', { class: 'sm-backdrop' }, svg);
  svgEl('rect', { x: -400, y: -300, width: MAP_W + 800, height: MAP_H + 600, fill: '#060911' }, bgG);
  for (const [id] of nebulae) {
    svgEl('rect', { x: 0, y: 0, width: MAP_W, height: MAP_H, fill: `url(#${id})` }, bgG);
  }

  // Gothic Brass Astrolabe & Astronomican Sector Coordinate Grid
  const astroG = svgEl('g', { opacity: 0.22, stroke: '#b48a3e', fill: 'none' }, bgG);
  for (const rad of [140, 280, 420, 560]) {
    svgEl('circle', {
      cx: 560,
      cy: 388,
      r: rad,
      'stroke-width': rad === 280 || rad === 560 ? 1.15 : 0.75,
      'stroke-dasharray': rad === 280 ? 'none' : '5 7',
    }, astroG);
  }
  const romans = ['I', 'II', 'III', 'IV', 'V', 'VI', 'VII', 'VIII'];
  for (let i = 0; i < 8; i++) {
    const a = ((i * 45 - 90) * Math.PI) / 180;
    svgEl('line', {
      x1: 560 + Math.cos(a) * 140,
      y1: 388 + Math.sin(a) * 140,
      x2: 560 + Math.cos(a) * 640,
      y2: 388 + Math.sin(a) * 640,
      'stroke-width': 0.7,
    }, astroG);
    const rx = 560 + Math.cos(a + 0.39) * 300;
    const ry = 388 + Math.sin(a + 0.39) * 300;
    const rt = svgEl('text', {
      x: rx.toFixed(1),
      y: ry.toFixed(1),
      'text-anchor': 'middle',
      fill: '#d4a957',
      'font-size': 10,
      'font-weight': 700,
      'letter-spacing': '0.1em',
    }, astroG);
    rt.textContent = romans[i];
  }

  // Subtle Gothic Imperium Cartographic Watermark Header in Top-Right Sky
  const chartHeader = svgEl('text', {
    x: MAP_W - 22,
    y: MAP_H - 18,
    'text-anchor': 'end',
    fill: '#b48a3e',
    opacity: 0.42,
    'font-size': 10,
    'font-weight': 700,
    'letter-spacing': '0.18em',
  }, bgG);
  chartHeader.textContent = 'SEGMENTUM OBSCURUS · SECTOR CALIXIS-IV · ASTRONOMICAN NAV-CHART';

  // Deterministic deep starfield background (165 distant stars)
  const starsBgG = svgEl('g', { class: 'sm-starfield' }, bgG);
  let rng = 40000101;
  const rand = () => {
    rng = (rng * 1664525 + 1013904223) >>> 0;
    return rng / 4294967296;
  };
  for (let i = 0; i < 165; i++) {
    const sx = rand() * MAP_W;
    const sy = rand() * MAP_H;
    const sr = 0.55 + rand() * 1.35;
    const op = 0.16 + rand() * 0.54;
    const tint = i % 6 === 0 ? '#fde68a' : i % 9 === 0 ? '#fda4af' : '#cbd5e1';
    svgEl('circle', { cx: sx.toFixed(1), cy: sy.toFixed(1), r: sr.toFixed(2), fill: tint, opacity: op.toFixed(2) }, starsBgG);
  }

  // Ordered dynamic layers
  const territoriesLayer = svgEl('g', { class: 'sm-layer-territories' }, svg);
  const warpRiftLayer = svgEl('g', { class: 'sm-layer-warprift' }, svg);
  const hyperlanesLayer = svgEl('g', { class: 'sm-layer-hyperlanes' }, svg);
  const emblemsLayer = svgEl('g', { class: 'sm-layer-emblems' }, svg);
  const routesLayer = svgEl('g', { class: 'sm-layer-routes' }, svg);
  const systemsLayer = svgEl('g', { class: 'sm-layer-systems' }, svg);
  const ecosystemLayer = svgEl('g', { class: 'sm-layer-ecosystem' }, svg);
  const shipyardsLayer = svgEl('g', { class: 'sm-layer-shipyards' }, svg);

  // Build dramatic Western Warp Storm Rift (恐惧裂隙 · 亚空间风暴带)
  function renderWarpRift() {
    warpRiftLayer.replaceChildren();
    // Wide diffuse warp storm veil sweeping along Chaos / Western Frontier
    svgEl('path', {
      d: 'M -10,720 C 75,650 58,520 96,425 C 132,336 225,372 260,350 C 200,320 94,300 48,225 C 22,182 32,102 -10,55',
      fill: 'none',
      stroke: 'url(#smWarpRiftGrad)',
      'stroke-width': 64,
      'stroke-linecap': 'round',
      opacity: 0.34,
    }, warpRiftLayer);
    // Sharp inner crackling crimson-magenta warp filament
    svgEl('path', {
      d: 'M -5,708 C 68,635 55,515 92,424 C 126,342 214,368 248,348 C 194,322 92,298 44,220 C 20,178 28,105 -8,62',
      fill: 'none',
      stroke: '#e879f9',
      'stroke-width': 2.2,
      'stroke-dasharray': '14 8 5 10',
      opacity: 0.62,
      class: 'sm-frontline-pulse',
    }, warpRiftLayer);
    svgEl('path', {
      d: 'M 14,734 C 95,656 76,540 112,448 C 142,374 220,388 265,365',
      fill: 'none',
      stroke: '#fb7185',
      'stroke-width': 1.5,
      'stroke-dasharray': '8 12',
      opacity: 0.55,
    }, warpRiftLayer);

    // Subtle Warp Rift geographic label along the western abyss
    const riftLblG = svgEl('g', { transform: 'translate(78, 344) rotate(-68)' }, warpRiftLayer);
    const riftTxt = svgEl('text', {
      x: 0,
      y: 0,
      'text-anchor': 'middle',
      fill: '#f0abfc',
      'font-size': 10.5,
      'font-weight': 800,
      'letter-spacing': '0.2em',
      opacity: 0.85,
      style: 'text-shadow: 0 0 10px rgba(192,38,211,0.9)',
    }, riftLblG);
    riftTxt.textContent = '⚡ 亚空间风暴裂隙 · WARP RIFT';
  }
  renderWarpRift();

  function updateViewBox() {
    svg.setAttribute('viewBox', `${cam.x.toFixed(1)} ${cam.y.toFixed(1)} ${cam.w.toFixed(1)} ${cam.h.toFixed(1)}`);
    const zoomPct = Math.round((MAP_W / cam.w) * 100);
    zoomOutLabel.textContent = `${zoomPct}%`;
  }

  function clampCam() {
    cam.w = Math.max(MAP_W / 2.5, Math.min(MAP_W / 0.65, cam.w));
    cam.h = (cam.w * MAP_H) / MAP_W;
    const padX = MAP_W * 0.28;
    const padY = MAP_H * 0.28;
    cam.x = Math.max(-padX, Math.min(MAP_W + padX - cam.w, cam.x));
    cam.y = Math.max(-padY, Math.min(MAP_H + padY - cam.h, cam.y));
  }

  function zoomAt(factor, clientX = null, clientY = null) {
    const rect = viewport.getBoundingClientRect();
    const rx = clientX != null && rect.width > 0 ? (clientX - rect.left) / rect.width : 0.5;
    const ry = clientY != null && rect.height > 0 ? (clientY - rect.top) / rect.height : 0.5;
    const worldX = cam.x + rx * cam.w;
    const worldY = cam.y + ry * cam.h;
    cam.w /= factor;
    clampCam();
    cam.x = worldX - rx * cam.w;
    cam.y = worldY - ry * cam.h;
    clampCam();
    updateViewBox();
  }

  function focusSystem(sysId, targetZoom = 1.35) {
    const s = sysById[sysId];
    if (!s) return;
    selectedSystemId = sysId;
    intelMode = 'system';
    cam.w = MAP_W / targetZoom;
    cam.h = MAP_H / targetZoom;
    cam.x = s.x - cam.w * 0.5;
    cam.y = s.y - cam.h * 0.5;
    clampCam();
    updateViewBox();
    renderDynamicLayers();
    renderIntelPanel();
  }

  function resetCamera() {
    cam = { ...DEFAULT_CAM };
    updateViewBox();
  }

  zoomIn.onclick = () => zoomAt(1.22);
  zoomOut.onclick = () => zoomAt(1 / 1.22);
  focusHqBtn.onclick = () => focusSystem('home', 1.4);
  resetBtn.onclick = () => resetCamera();

  function applyLayerVisibility() {
    territoriesLayer.style.display = filters.borders ? '' : 'none';
    hyperlanesLayer.style.display = filters.hyperlanes ? '' : 'none';
    warpRiftLayer.style.display = filters.warprift ? '' : 'none';
    emblemsLayer.style.display = filters.emblems ? '' : 'none';
    ecosystemLayer.style.display = filters.ecosystem ? '' : 'none';
    shipyardsLayer.style.display = filters.shipyards ? '' : 'none';
  }

  function showTooltip(clientX, clientY, title, lines) {
    const rect = viewport.getBoundingClientRect();
    tooltip.replaceChildren(el('strong', title), ...lines.map((l) => el('small', l)));
    tooltip.hidden = false;
    const left = Math.min(rect.width - 275, Math.max(10, clientX - rect.left + 14));
    const top = Math.min(rect.height - 115, Math.max(10, clientY - rect.top - 10));
    tooltip.style.left = `${left}px`;
    tooltip.style.top = `${top}px`;
  }

  function hideTooltip() {
    tooltip.hidden = true;
  }

  function polityDisplayName(polity) {
    if (!polity) return '未归属星域';
    if (polity.id === 'player_core' && state?.company_name) {
      return state.company_name;
    }
    return polity.name;
  }

  function renderTerritoriesAndEmblems() {
    territoriesLayer.replaceChildren();
    emblemsLayer.replaceChildren();

    for (const polity of polities) {
      const bucket = territories.get(polity.id);
      if (!bucket) continue;

      // 1) Unified translucent territory fill
      const fillGroup = svgEl('g', { opacity: polity.id === 'player_core' ? 0.22 : 0.16 }, territoriesLayer);
      for (const poly of bucket.polys) {
        const pts = poly.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');
        svgEl('polygon', {
          points: pts,
          fill: polity.color,
          stroke: polity.color,
          'stroke-width': 1.2,
          'stroke-linejoin': 'round',
        }, fillGroup);
      }

      // 2) Inner soft glow band along external boundary
      if (bucket.innerGlowSegments.length) {
        const dGlow = bucket.innerGlowSegments
          .map(([a, b]) => `M${a.x.toFixed(1)},${a.y.toFixed(1)}L${b.x.toFixed(1)},${b.y.toFixed(1)}`)
          .join(' ');
        svgEl('path', {
          d: dGlow,
          fill: 'none',
          stroke: polity.color,
          'stroke-width': 8.5,
          'stroke-linecap': 'round',
          opacity: 0.24,
        }, territoriesLayer);
      }

      // 3) Crisp outer double-empire border line
      if (bucket.outerSegments.length) {
        const dBorder = bucket.outerSegments
          .map(([a, b]) => `M${a.x.toFixed(1)},${a.y.toFixed(1)}L${b.x.toFixed(1)},${b.y.toFixed(1)}`)
          .join(' ');
        svgEl('path', {
          d: dBorder,
          fill: 'none',
          stroke: polity.border_color,
          'stroke-width': polity.id === 'player_core' ? 2.6 : 2.1,
          'stroke-linecap': 'round',
          opacity: 0.92,
        }, territoriesLayer);
      }

      // 4) Territory Watermark (Gothic Emblem + Spaced Polity Title)
      const anchor = computePolityLabelAnchor(polity.id, bucket.systems, systems);
      const wm = svgEl('g', { class: 'sm-polity-watermark', opacity: 0.9 }, emblemsLayer);
      appendPolityEmblem(wm, polity.emblem, anchor.x, anchor.y - 16, 30, polity.color, polity.border_color);

      const title = svgEl('text', {
        x: anchor.x,
        y: anchor.y + 13,
        'text-anchor': 'middle',
        fill: polity.border_color,
        'font-size': polity.id === 'player_core' ? 13.8 : 13,
        'font-weight': 800,
        'letter-spacing': '0.1em',
        style: 'text-shadow: 0 2px 8px rgba(0,0,0,0.95)',
      }, wm);
      title.textContent = polity.id === 'player_core' ? polityDisplayName(polity) : polity.short_name;

      const sub = svgEl('text', {
        x: anchor.x,
        y: anchor.y + 27,
        'text-anchor': 'middle',
        fill: '#94a3b8',
        'font-size': 9.5,
        'letter-spacing': '0.05em',
      }, wm);
      if (polity.id === 'player_core') {
        sub.textContent = '行商浪人特许铸造区';
      } else if (polity.faction_id) {
        const rep = state?.ship_company?.factions?.[polity.faction_id]?.reputation;
        sub.textContent = `帝国派系 · 关系 ${rep != null ? (rep >= 0 ? `+${rep}` : rep) : '中立'}`;
      } else {
        sub.textContent = polity.ethos.split('·')[0].trim();
      }

      wm.addEventListener('click', (e) => {
        e.stopPropagation();
        focusSystem(polity.capital_system, 1.35);
      });
    }
  }

  function renderHyperlanes() {
    hyperlanesLayer.replaceChildren();
    const seen = new Set();
    const isIronBastion = state?.ship_company?.world_pack_id === 'iron_bastion';

    for (const s of systems) {
      for (const nbId of s.neighbors || []) {
        const key = [s.id, nbId].sort().join('--');
        if (seen.has(key)) continue;
        seen.add(key);
        const o = sysById[nbId];
        if (!o) continue;

        const sameOwner = s.owner_id === o.owner_id;
        const polity = polityById[s.owner_id];
        const isChaosFront =
          (s.id === 'rim' && o.id === 'ashen_march') ||
          (s.id === 'ashen_march' && o.id === 'rim') ||
          (s.id === 'cinder_rift' && o.id === 'iron_crucible') ||
          (s.id === 'iron_crucible' && o.id === 'cinder_rift');
        const isOrkFront =
          (s.id === 'pyrite_reach' && o.id === 'scrap_maw') ||
          (s.id === 'scrap_maw' && o.id === 'pyrite_reach') ||
          (s.id === 'cinder_rift' && o.id === 'rok_grinder') ||
          (s.id === 'rok_grinder' && o.id === 'cinder_rift');

        const stroke = isChaosFront
          ? isIronBastion
            ? '#fb7185'
            : '#f43f5e'
          : isOrkFront
            ? '#a3e635'
            : sameOwner
              ? polity?.border_color || '#64748b'
              : '#7ea6c4';

        svgEl('line', {
          x1: s.x,
          y1: s.y,
          x2: o.x,
          y2: o.y,
          stroke,
          'stroke-width': isChaosFront && isIronBastion ? 2.5 : sameOwner ? 1.8 : 1.5,
          'stroke-opacity': isChaosFront && isIronBastion ? 0.9 : isOrkFront ? 0.58 : sameOwner ? 0.46 : 0.36,
          'stroke-dasharray': sameOwner ? null : isChaosFront || isOrkFront ? '6 4' : '4 4',
          class: isChaosFront && isIronBastion ? 'sm-frontline-pulse' : null,
        }, hyperlanesLayer);

        // Tactical border frontline marker: Chaos vs Imperial Navy
        if ((s.id === 'rim' && o.id === 'ashen_march') || (s.id === 'ashen_march' && o.id === 'rim')) {
          const mx = (s.x + o.x) * 0.5;
          const my = (s.y + o.y) * 0.5 - 18;
          const badgeG = svgEl('g', { class: isIronBastion ? 'sm-frontline-pulse' : '' }, hyperlanesLayer);
          svgEl('rect', {
            x: mx - 48,
            y: my - 10,
            width: 96,
            height: 18,
            rx: 9,
            fill: isIronBastion ? 'rgba(136, 19, 55, 0.92)' : 'rgba(15, 23, 42, 0.86)',
            stroke: isIronBastion ? '#fb7185' : '#64748b',
            'stroke-width': 1,
          }, badgeG);
          const txt = svgEl('text', {
            x: mx,
            y: my + 2.5,
            'text-anchor': 'middle',
            fill: isIronBastion ? '#fecdd3' : '#cbd5e1',
            'font-size': 9.2,
            'font-weight': 700,
          }, badgeG);
          txt.textContent = isIronBastion ? '⚔ 混沌叩关前线' : '⚔ 恐惧边境防线';
        }

        // Tactical raider corridor marker: Ork WAAAGH! vs Mechanicus Mining Guild
        if ((s.id === 'pyrite_reach' && o.id === 'scrap_maw') || (s.id === 'scrap_maw' && o.id === 'pyrite_reach')) {
          const mx = (s.x + o.x) * 0.5;
          const my = (s.y + o.y) * 0.5;
          const badgeG = svgEl('g', {}, hyperlanesLayer);
          svgEl('rect', {
            x: mx - 42,
            y: my - 10,
            width: 84,
            height: 17,
            rx: 8.5,
            fill: 'rgba(26, 46, 5, 0.88)',
            stroke: '#84cc16',
            'stroke-width': 0.9,
          }, badgeG);
          const txt = svgEl('text', {
            x: mx,
            y: my + 1.5,
            'text-anchor': 'middle',
            fill: '#d9f99d',
            'font-size': 8.8,
            'font-weight': 700,
          }, badgeG);
          txt.textContent = '☠ 绿皮劫掠走廊';
        }
      }
    }
  }

  function renderDynamicLayers() {
    const sc = state?.ship_company || {};
    const fleets = state?.industry?.fleets || [];
    const npcById = Object.fromEntries((sc.npc_companies || []).map((n) => [n.id, n]));
    const activeBuilds = (sc.shipyard_builds || []).length;

    const eraBadge = document.getElementById('starMapEraBadge');
    if (eraBadge) {
      const pack = rules.world_packs?.find((w) => w.id === sc.world_pack_id);
      eraBadge.textContent =
        sc.world_pack_id === 'iron_bastion'
          ? `⚔ ${pack?.name || '铁幕军备纪元'} · 混沌裂隙暴动 · 全线战备警戒`
          : `✦ ${pack?.name || '边境商路纪元'} · 星炬稳定 · 远洋商路繁荣`;
      eraBadge.className = sc.world_pack_id === 'iron_bastion' ? 'badge danger' : 'badge amber';
    }

    renderTerritoriesAndEmblems();
    renderHyperlanes();

    // Active Fleet Transit Routes + Destination Beacons
    routesLayer.replaceChildren();
    for (const f of fleets) {
      if (!f.route?.length) continue;
      const pts = [f.system, ...f.route].map((id) => sysById[id]).filter(Boolean);
      for (let i = 0; i < pts.length - 1; i++) {
        svgEl('line', {
          x1: pts[i].x,
          y1: pts[i].y,
          x2: pts[i + 1].x,
          y2: pts[i + 1].y,
          stroke: '#38bdf8',
          'stroke-width': 2.8,
          'stroke-dasharray': '7 5',
          class: 'sm-fleet-route',
        }, routesLayer);
      }
      const dest = pts[pts.length - 1];
      if (dest) {
        svgEl('circle', {
          cx: dest.x,
          cy: dest.y,
          r: 22,
          fill: 'none',
          stroke: '#38bdf8',
          'stroke-width': 2,
          'stroke-dasharray': '4 3',
          class: 'sm-fleet-route',
        }, routesLayer);
        const tag = svgEl('text', {
          x: dest.x,
          y: dest.y - 26,
          'text-anchor': 'middle',
          fill: '#7dd3fc',
          'font-size': 9.8,
          'font-weight': 700,
        }, routesLayer);
        tag.textContent = `🚀 ${f.name} · 剩${f.route.length}跳`;
      }
    }

    // Star System Nodes + Player HQ + Capitals + 3 NPC Shipyards + Dynamic Ecosystem Companies
    systemsLayer.replaceChildren();
    ecosystemLayer.replaceChildren();
    shipyardsLayer.replaceChildren();

    const ecoCompanies = sc.ecosystem?.companies || [];
    const ecoBySys = new Map();
    for (const c of ecoCompanies) {
      if (!ecoBySys.has(c.system_id)) ecoBySys.set(c.system_id, []);
      ecoBySys.get(c.system_id).push(c);
    }
    const ECO_TYPE_SHORT = {
      mining_corp: '⛏采矿',
      energy_corp: '⚡能源',
      materials_processor: '🧪材料',
      parts_manufacturer: '⚙部件',
      design_studio: '📐设计',
      assembly_contractor: '🏗总装',
      shipyard: '🚢船厂',
      transport_line: '🛰航运',
    };

    for (const s of systems) {
      const polity = polityById[s.owner_id];
      const meta = STAR_CLASS_META[s.star_class] || STAR_CLASS_META.G;
      const isHome = s.id === 'home';
      const isSelected = s.id === selectedSystemId;
      const sysFleets = fleets.filter((f) => f.system === s.id);
      const npc = s.npc_company_id ? npcById[s.npc_company_id] : null;
      const sysEco = ecoBySys.get(s.id) || [];
      const openFactionContracts =
        s.is_capital && polity?.faction_id
          ? (sc.contracts_available || []).filter((c) => c.faction_id === polity.faction_id).length
          : 0;

      const g = svgEl('g', {
        class: `sm-star-group${isSelected ? ' is-selected' : ''}`,
        transform: `translate(${s.x}, ${s.y})`,
      }, systemsLayer);

      svgEl('circle', {
        cx: 0,
        cy: 0,
        r: isHome ? 26 : 19,
        fill: 'none',
        stroke: '#38bdf8',
        'stroke-width': 1.5,
        'stroke-dasharray': '4 3',
        class: 'sm-star-hover-ring',
      }, g);

      if (isSelected) {
        svgEl('circle', {
          cx: 0,
          cy: 0,
          r: isHome ? 27 : 20,
          fill: 'none',
          stroke: '#fde047',
          'stroke-width': 2,
          'stroke-dasharray': '6 4',
        }, g);
      }

      if (isHome) {
        svgEl('circle', {
          cx: 0,
          cy: 0,
          r: 18,
          fill: 'none',
          stroke: '#fbbf24',
          'stroke-width': 2,
          class: 'sm-hq-pulse',
        }, g);
        svgEl('circle', {
          cx: 0,
          cy: 0,
          r: 21,
          fill: 'none',
          stroke: '#38bdf8',
          'stroke-width': 1.6,
          'stroke-dasharray': '10 6 4 6',
          class: 'sm-hq-ring',
        }, g);
      } else if (s.is_capital) {
        svgEl('circle', {
          cx: 0,
          cy: 0,
          r: 15,
          fill: 'none',
          stroke: polity?.border_color || '#fbbf24',
          'stroke-width': 1.5,
          opacity: 0.88,
        }, g);
      }

      svgEl('circle', {
        cx: 0,
        cy: 0,
        r: meta.r * 2.55,
        fill: `url(#smStar_${STAR_CLASS_META[s.star_class] ? s.star_class : 'G'})`,
      }, g);

      if (s.star_class === 'neutron') {
        svgEl('line', { x1: -15, y1: -11, x2: 15, y2: 11, stroke: '#67e8f9', 'stroke-width': 1.6, opacity: 0.85 }, g);
        svgEl('circle', { cx: 0, cy: 0, r: 5.2, fill: '#ffffff' }, g);
      } else if (s.star_class === 'binary') {
        svgEl('circle', { cx: -4.2, cy: -2, r: 5.5, fill: '#fde047' }, g);
        svgEl('circle', { cx: 5.2, cy: 3, r: 4.0, fill: '#7dd3fc' }, g);
      } else {
        svgEl('circle', { cx: 0, cy: 0, r: meta.r * 0.72, fill: meta.core }, g);
      }

      const labelText = s.is_capital ? `★ ${s.name}` : s.name;
      const pillW = Math.max(68, labelText.length * 10.3 + 14);
      svgEl('rect', {
        x: -pillW / 2,
        y: isHome ? 22 : 14,
        width: pillW,
        height: 18,
        rx: 4,
        fill: isHome ? 'rgba(24, 17, 6, 0.94)' : 'rgba(6, 11, 20, 0.86)',
        stroke: isSelected ? '#fde047' : isHome ? '#f59e0b' : polity?.border_color || '#334155',
        'stroke-width': isHome || isSelected ? 1.35 : 0.85,
      }, g);

      const nameEl = svgEl('text', {
        x: 0,
        y: isHome ? 34.5 : 26.5,
        'text-anchor': 'middle',
        fill: isHome ? '#fde68a' : s.is_capital ? '#f8fafc' : '#cbd5e1',
        'font-size': isHome || s.is_capital ? 10.6 : 9.8,
        'font-weight': isHome || s.is_capital ? 700 : 600,
      }, g);
      nameEl.textContent = labelText;

      if (sysFleets.length) {
        const fg = svgEl('g', { transform: `translate(${isHome ? 20 : 14}, ${isHome ? -18 : -13})` }, g);
        svgEl('polygon', { points: '0,-6 7,4 0,2 -7,4', fill: '#38bdf8', stroke: '#082f49', 'stroke-width': 1 }, fg);
        if (sysFleets.length > 1) {
          const fc = svgEl('text', { x: 9, y: 3, fill: '#bae6fd', 'font-size': 9.5, 'font-weight': 700 }, fg);
          fc.textContent = `×${sysFleets.length}`;
        }
      }

      if (openFactionContracts > 0) {
        const cg = svgEl('g', { transform: 'translate(-17, -15)' }, g);
        svgEl('rect', { x: -16, y: -7, width: 32, height: 14, rx: 7, fill: 'rgba(16, 185, 129, 0.92)', stroke: '#052e16', 'stroke-width': 0.8 }, cg);
        const ct = svgEl('text', { x: 0, y: 3, 'text-anchor': 'middle', fill: '#052e16', 'font-size': 8.8, 'font-weight': 800 }, cg);
        ct.textContent = `${openFactionContracts}单`;
      }

      // Dynamic Ecosystem Company Count Pill on Star Map
      if (sysEco.length > 0) {
        const eg = svgEl('g', {
          transform: `translate(${s.x + 24}, ${s.y - 16})`,
          style: 'cursor:pointer',
        }, ecosystemLayer);
        const ecoTag = sysEco.length === 1 ? (ECO_TYPE_SHORT[sysEco[0].company_type] || '🏢×1') : `🏢×${sysEco.length}`;
        const ew = Math.max(38, ecoTag.length * 9.5 + 12);
        svgEl('rect', {
          x: -ew / 2,
          y: -8,
          width: ew,
          height: 16,
          rx: 8,
          fill: 'rgba(6, 78, 59, 0.92)',
          stroke: '#34d399',
          'stroke-width': 1,
        }, eg);
        const et = svgEl('text', {
          x: 0,
          y: 3.2,
          'text-anchor': 'middle',
          fill: '#d1fae5',
          'font-size': 8.8,
          'font-weight': 800,
        }, eg);
        et.textContent = ecoTag;
        eg.addEventListener('click', (e) => {
          e.stopPropagation();
          selectedSystemId = s.id;
          intelMode = 'system';
          renderDynamicLayers();
          renderIntelPanel();
        });
      }

      g.addEventListener('pointerenter', (e) => {
        const lines = [
          `所属势力：${polityDisplayName(polity)}${s.is_capital ? '（核心主星）' : ''}`,
          `恒星光谱：${meta.label} · ${s.strategic_role || '常规星系'}`,
        ];
        if (isHome) {
          lines.push(`🏭 我方母星「${state?.homeworld?.name || '总部'}」与双泊位轨道船坞（在建 ${activeBuilds} 艘）`);
        }
        if (npc) {
          lines.push(`${NPC_ICONS[npc.id] || '🏭'} NPC 竞争船厂：${npc.name}（净资产 ${fmt2(npc.net_worth)} · 交付 ${npc.total_deliveries} 艘）`);
        }
        if (sysEco.length) {
          lines.push(`🏢 驻扎供应链公司（${sysEco.length} 家）：${sysEco.map((c) => `${c.name}[${ECO_TYPE_SHORT[c.company_type] || c.company_type}]`).join('、')}`);
        }
        if (sysFleets.length) {
          lines.push(`🚀 驻留己方编队：${sysFleets.map((f) => f.name).join('、')}`);
        }
        showTooltip(e.clientX, e.clientY, `${s.name}（${s.id}）`, lines);
      });
      g.addEventListener('pointermove', (e) => {
        if (!tooltip.hidden) {
          const rect = viewport.getBoundingClientRect();
          tooltip.style.left = `${Math.min(rect.width - 275, Math.max(10, e.clientX - rect.left + 14))}px`;
          tooltip.style.top = `${Math.min(rect.height - 115, Math.max(10, e.clientY - rect.top - 10))}px`;
        }
      });
      g.addEventListener('pointerleave', hideTooltip);
      g.addEventListener('click', (e) => {
        e.stopPropagation();
        selectedSystemId = s.id;
        intelMode = 'system';
        renderDynamicLayers();
        renderIntelPanel();
      });

      // Dedicated High-Visibility Callout for Player HQ & Orbital Shipyard
      if (isHome) {
        const hqG = svgEl('g', {
          transform: `translate(${s.x}, ${s.y - 34})`,
          style: 'cursor:pointer',
        }, shipyardsLayer);
        const hqText = `🏭 己方总部 · 轨道船坞${activeBuilds ? `（在建${activeBuilds}）` : ''}`;
        const hqW = Math.max(138, hqText.length * 10 + 18);
        svgEl('rect', {
          x: -hqW / 2,
          y: -12,
          width: hqW,
          height: 21,
          rx: 10.5,
          fill: 'rgba(245, 158, 11, 0.95)',
          stroke: '#fef3c7',
          'stroke-width': 1.25,
        }, hqG);
        const hqLbl = svgEl('text', {
          x: 0,
          y: 2,
          'text-anchor': 'middle',
          fill: '#10161e',
          'font-size': 10.2,
          'font-weight': 800,
        }, hqG);
        hqLbl.textContent = hqText;
        hqG.addEventListener('click', (e) => {
          e.stopPropagation();
          selectedSystemId = 'home';
          intelMode = 'system';
          renderDynamicLayers();
          renderIntelPanel();
        });
      }

      // Dedicated Callouts for the 3 NPC Competing Shipyards
      if (npc) {
        const npcG = svgEl('g', {
          transform: `translate(${s.x}, ${s.y + 42})`,
          style: 'cursor:pointer',
        }, shipyardsLayer);
        const tagText = `${NPC_ICONS[npc.id] || '🏭'} ${npc.name}`;
        const tagW = Math.max(114, tagText.length * 10.2 + 16);
        svgEl('rect', {
          x: -tagW / 2,
          y: -9,
          width: tagW,
          height: 19,
          rx: 9.5,
          fill: 'rgba(10, 20, 32, 0.94)',
          stroke: '#38bdf8',
          'stroke-width': 1.15,
        }, npcG);
        const t = svgEl('text', {
          x: 0,
          y: 4,
          'text-anchor': 'middle',
          fill: '#e0f2fe',
          'font-size': 9.8,
          'font-weight': 700,
        }, npcG);
        t.textContent = tagText;
        npcG.addEventListener('click', (e) => {
          e.stopPropagation();
          selectedSystemId = s.id;
          intelMode = 'system';
          renderDynamicLayers();
          renderIntelPanel();
        });
      }
    }

    // Bottom-Left Interactive Legend
    hudBL.replaceChildren();
    for (const p of polities) {
      const item = el('button', null, 'map-legend-item');
      item.type = 'button';
      const sw = el('span', null, 'map-legend-swatch');
      sw.style.background = p.color;
      sw.style.borderColor = p.border_color;
      item.append(sw, el('span', p.id === 'player_core' ? `${state?.company_name || p.short_name} (总部)` : p.short_name));
      item.onclick = () => focusSystem(p.capital_system, 1.35);
      hudBL.append(item);
    }

    applyLayerVisibility();
  }

  function findRoute(fromId, toId) {
    if (!fromId || !toId || fromId === toId) return [];
    const queue = [[fromId]];
    const visited = new Set([fromId]);
    while (queue.length) {
      const path = queue.shift();
      const cur = path[path.length - 1];
      const neighbors = sysById[cur]?.neighbors || [];
      for (const nb of neighbors) {
        if (visited.has(nb)) continue;
        const next = [...path, nb];
        if (nb === toId) return next.slice(1);
        visited.add(nb);
        queue.push(next);
      }
    }
    return null;
  }

  function buildFleetDestinationSelect(fleet, excludeId = null) {
    const sel = document.createElement('select');
    const candidates = systems
      .filter((sys) => sys.id !== fleet.system && sys.id !== excludeId)
      .map((sys) => ({ sys, route: findRoute(fleet.system, sys.id) }))
      .filter((x) => Array.isArray(x.route) && x.route.length > 0)
      .sort((a, b) => a.route.length - b.route.length || a.sys.name.localeCompare(b.sys.name, 'zh-CN'));

    for (const item of candidates) {
      const opt = new Option(`${item.sys.name}（${item.route.length} 跳）`, item.sys.id);
      sel.add(opt);
    }
    const curTarget = fleet.route?.length ? fleet.route[fleet.route.length - 1] : null;
    if (curTarget && candidates.some((x) => x.sys.id === curTarget)) {
      sel.value = curTarget;
    }
    return sel;
  }

  function renderIntelPanel() {
    intel.replaceChildren();
    const sc = state?.ship_company || {};
    const fleets = state?.industry?.fleets || [];
    const npcById = Object.fromEntries((sc.npc_companies || []).map((n) => [n.id, n]));
    const ecoCompanies = sc.ecosystem?.companies || [];
    const ECO_TYPE_FULL = {
      mining_corp: '⛏️ 采矿公司',
      energy_corp: '⚡ 能源采集',
      materials_processor: '🧪 材料加工',
      parts_manufacturer: '⚙️ 部件制造',
      design_studio: '📐 设计工作室',
      assembly_contractor: '🏗️ 总装代工',
      shipyard: '🚢 区域船厂',
      transport_line: '🛰️ 星际航运',
    };

    const tabs = el('div', null, 'starmap-intel-tabs');
    const bOverview = el('button', '星区势力与生态', intelMode === 'overview' ? 'is-active' : '');
    bOverview.type = 'button';
    bOverview.onclick = () => {
      intelMode = 'overview';
      renderIntelPanel();
    };
    const bSystem = el('button', '当前星系情报', intelMode === 'system' ? 'is-active' : '');
    bSystem.type = 'button';
    bSystem.onclick = () => {
      intelMode = 'system';
      renderIntelPanel();
    };
    tabs.append(bOverview, bSystem);
    intel.append(tabs);

    if (intelMode === 'overview') {
      // Top-level Quick Fleet Dispatch Panel (always accessible right from Star Map overview)
      const fleetOverviewCard = el('div', null, 'sm-intel-card sm-fleet-card');
      fleetOverviewCard.append(
        el('h3', `🚀 己方舰队亚空间调度（${fleets.length} 支编队）`),
        el('small', '选择目标星系即可直接起航或中途改道；编队每月 1 日沿青色虚线推进 1 跳。')
      );
      if (!fleets.length) {
        fleetOverviewCard.append(el('small', '当前无现役编队，可在「基建与舰队」建造护卫舰编队。'));
      } else {
        for (const f of fleets) {
          const item = el('div', null, 'sm-fleet-item');
          const curSys = sysById[f.system];
          const inTransit = Boolean(f.route?.length);
          const routeText = inTransit
            ? `航行中：${f.route.map((id) => sysById[id]?.name || id).join(' → ')}（剩 ${f.route.length} 跳）`
            : `驻留待命中`;
          const head = el('div', null, 'row');
          head.append(
            el('strong', `${f.name}（${f.ships} 艘）`),
            (() => {
              const locBtn = el('button', `📍 ${curSys?.name || f.system}`, 'sm-neighbor-btn');
              locBtn.type = 'button';
              locBtn.onclick = () => focusSystem(f.system, 1.35);
              return locBtn;
            })()
          );
          item.append(head, el('small', routeText, inTransit ? 'pos' : ''));
          if (callbacks.onDispatchFleet) {
            const row = el('div', null, 'sm-fleet-dispatch-row');
            const sel = buildFleetDestinationSelect(f);
            const goBtn = el('button', inTransit ? '🔄 改道起航' : '🚀 派遣出航', 'cyan');
            goBtn.type = 'button';
            goBtn.disabled = !sel.options.length;
            goBtn.onclick = () => {
              const destId = sel.value;
              const destName = sysById[destId]?.name || destId;
              callbacks.onDispatchFleet(f.id, destId, destName, inTransit ? 'reroute' : 'dispatch');
            };
            row.append(sel, goBtn);
            if (inTransit) {
              const stopBtn = el('button', '⏹ 待命');
              stopBtn.type = 'button';
              stopBtn.title = '取消航线并留在当前星系';
              stopBtn.onclick = () =>
                callbacks.onDispatchFleet(f.id, f.system, curSys?.name || f.system, 'cancel');
              row.append(stopBtn);
            }
            item.append(row);
          }
          fleetOverviewCard.append(item);
        }
      }
      intel.append(fleetOverviewCard);

      const polCard = el('div', null, 'sm-intel-card');
      polCard.append(el('h3', `战锤星区势力版图（${polities.length} 势力 · ${systems.length} 星系）`));
      for (const p of polities) {
        const cap = sysById[p.capital_system];
        const row = el('div', null, `sm-polity-row${selectedSystemId === p.capital_system ? ' is-selected' : ''}`);
        const emb = el('div', null, 'sm-emblem-mini');
        emb.append(createMiniEmblemSvg(p));
        const body = el('div', null, 'sm-polity-body');
        const rep = p.faction_id ? sc.factions?.[p.faction_id]?.reputation : null;
        const repStr = rep != null ? ` · 关系 ${rep >= 0 ? `+${rep}` : rep}` : '';
        body.append(
          el('strong', `${polityDisplayName(p)}${p.id === 'player_core' ? ' ★' : ''}`),
          el('small', `核心主星：${cap?.name || p.capital_system}${repStr}`),
          el('small', `${KIND_LABELS[p.kind] || p.ethos}`)
        );
        row.append(emb, body);
        row.onclick = () => focusSystem(p.capital_system, 1.35);
        polCard.append(row);
      }
      intel.append(polCard);

      const npcCard = el('div', null, 'sm-intel-card');
      npcCard.append(el('h3', '星区竞争船厂坐标（3 家 NPC）'));
      for (const s of systems.filter((x) => x.npc_company_id)) {
        const npc = npcById[s.npc_company_id];
        if (!npc) continue;
        const owner = polityById[s.owner_id];
        const row = el('div', null, `sm-polity-row${selectedSystemId === s.id ? ' is-selected' : ''}`);
        const badge = el('div', NPC_ICONS[npc.id] || '🏭', 'sm-emblem-mini');
        const body = el('div', null, 'sm-polity-body');
        body.append(
          el('strong', `${npc.name}（${s.name}）`),
          el('small', `所在疆域：${owner?.short_name || s.owner_id} · 策略 ${npc.strategy}`),
          el('small', `净资产 ${fmt2(npc.net_worth)} · 累计交付 ${npc.total_deliveries} 艘 · 专利 ${npc.patents_owned}`)
        );
        row.append(badge, body);
        row.onclick = () => focusSystem(s.id, 1.45);
        npcCard.append(row);
      }
      intel.append(npcCard);

      // Dynamic Full-Chain Ecosystem Overview Card
      const ecoCard = el('div', null, 'sm-intel-card');
      const upCnt = ecoCompanies.filter((c) => c.tier === 0).length;
      const midCnt = ecoCompanies.filter((c) => c.tier === 1).length;
      const downCnt = ecoCompanies.filter((c) => c.tier === 2).length;
      ecoCard.append(
        el('h3', `🏢 星区全产业链生态（${ecoCompanies.length} 家活跃公司）`),
        el('small', `上游矿能 ${upCnt} 家 · 中游材料/部件/设计 ${midCnt} 家 · 下游总装/船厂/航运 ${downCnt} 家`)
      );
      for (const c of ecoCompanies.slice(0, 8)) {
        const sObj = sysById[c.system_id];
        const row = el('div', null, `sm-polity-row${selectedSystemId === c.system_id ? ' is-selected' : ''}`);
        const body = el('div', null, 'sm-polity-body');
        body.append(
          el('strong', `${c.name}（${sObj?.name || c.system_id}）`),
          el('small', `${ECO_TYPE_FULL[c.company_type] || c.company_type} · ${c.specialty_label}`)
        );
        row.append(body);
        row.onclick = () => focusSystem(c.system_id, 1.45);
        ecoCard.append(row);
      }
      const goEco = el('button', '🏢 打开产业生态与供应链交易', 'cyan');
      goEco.type = 'button';
      goEco.style.marginTop = '8px';
      goEco.style.width = '100%';
      goEco.onclick = () => callbacks.onSelectTab?.('ecosystem');
      ecoCard.append(goEco);
      intel.append(ecoCard);
      return;
    }

    // Selected Star System Inspector
    const s = sysById[selectedSystemId] || sysById.home || systems[0];
    if (!s) return;
    const polity = polityById[s.owner_id];
    const meta = STAR_CLASS_META[s.star_class] || STAR_CLASS_META.G;
    const npc = s.npc_company_id ? npcById[s.npc_company_id] : null;
    const sysEco = ecoCompanies.filter((c) => c.system_id === s.id);
    const sysFleets = fleets.filter((f) => f.system === s.id);
    const surveyed = Object.values(state?.survey?.targets || {}).filter((t) => t.system === s.id).length;

    const headCard = el('div', null, 'sm-intel-card');
    const headRow = el('div', null, 'sm-polity-row');
    headRow.style.marginBottom = '8px';
    headRow.style.cursor = 'default';
    if (polity) {
      const emb = el('div', null, 'sm-emblem-mini');
      emb.append(createMiniEmblemSvg(polity));
      headRow.append(emb);
    }
    const hBody = el('div', null, 'sm-polity-body');
    hBody.append(
      el('strong', `${s.is_capital ? '★ ' : ''}${s.name}（${s.id}）`),
      el('small', `所属势力：${polityDisplayName(polity)}`),
      el('small', `恒星光谱：${meta.label} · 小行星勘探 ${surveyed}/${s.asteroids}`)
    );
    headRow.append(hBody);
    headCard.append(headRow);

    if (s.strategic_role) {
      headCard.append(el('span', s.strategic_role, s.id === 'home' ? 'badge amber' : 'badge'));
    }
    if (s.description) {
      const p = el('p', s.description);
      p.style.marginTop = '8px';
      p.style.fontSize = '12.5px';
      headCard.append(p);
    }

    const nbHead = el('small', '亚空间直连航道（点击跳转）：');
    nbHead.style.display = 'block';
    nbHead.style.marginTop = '8px';
    headCard.append(nbHead);
    const nbRow = el('div', null, 'sm-tag-row');
    for (const nbId of s.neighbors || []) {
      const nb = sysById[nbId];
      if (!nb) continue;
      const b = el('button', `⟶ ${nb.name}`, 'sm-neighbor-btn');
      b.type = 'button';
      b.onclick = () => focusSystem(nb.id, Math.max(1.25, MAP_W / cam.w));
      nbRow.append(b);
    }
    headCard.append(nbRow);
    intel.append(headCard);

    // Prominent Fleet Deployment & Hyperlane Dispatch Card (always visible at top of selected system!)
    const flCard = el('div', null, 'sm-intel-card sm-fleet-card');
    flCard.append(el('h3', `🚀 舰队部署与亚空间调度（本星系驻留 ${sysFleets.length} 支）`));
    if (sysFleets.length) {
      for (const f of sysFleets) {
        const item = el('div', null, 'sm-fleet-item');
        const inTransit = Boolean(f.route?.length);
        const routeStr = inTransit
          ? `航向：${f.route.map((id) => sysById[id]?.name || id).join(' → ')}（剩 ${f.route.length} 跳）`
          : '驻留待命中';
        item.append(
          el('strong', `${f.name}（${f.ships} 艘）`),
          document.createElement('br'),
          el('small', routeStr, inTransit ? 'pos' : '')
        );
        if (callbacks.onDispatchFleet) {
          const outRow = el('div', null, 'sm-fleet-dispatch-row');
          const destSel = buildFleetDestinationSelect(f);
          const launchBtn = el('button', inTransit ? '🔄 改道起航' : '🚀 从此派遣', 'primary');
          launchBtn.type = 'button';
          launchBtn.disabled = !destSel.options.length;
          launchBtn.onclick = () => {
            const destId = destSel.value;
            const destName = sysById[destId]?.name || destId;
            callbacks.onDispatchFleet(f.id, destId, destName, inTransit ? 'reroute' : 'dispatch');
          };
          outRow.append(destSel, launchBtn);
          if (inTransit) {
            const haltBtn = el('button', '⏹ 取消航线');
            haltBtn.type = 'button';
            haltBtn.onclick = () => callbacks.onDispatchFleet(f.id, s.id, s.name, 'cancel');
            outRow.append(haltBtn);
          }
          item.append(outRow);
        }
        flCard.append(item);
      }
    } else {
      flCard.append(el('small', '当前星系无己方常驻编队，可从下方直接调度其他星系的编队前来。'));
    }

    const otherFleets = fleets.filter((f) => f.system !== s.id);
    if (otherFleets.length && callbacks.onDispatchFleet) {
      const inWrap = el('div', null, 'sm-fleet-item');
      inWrap.append(el('small', `调派编队前往「${s.name}」：`));
      const dispatchRow = el('div', null, 'sm-fleet-dispatch-row');
      const sel = document.createElement('select');
      for (const f of otherFleets) {
        const rt = findRoute(f.system, s.id);
        const hops = rt ? `${rt.length} 跳` : '不可达';
        const statusTag = f.route?.length ? ' · 航行中可改道' : '';
        sel.add(
          new Option(
            `${f.name}（现驻 ${sysById[f.system]?.name || f.system} · ${hops}${statusTag}）`,
            f.id
          )
        );
      }
      const goBtn = el('button', '🚀 派遣至此', 'primary');
      goBtn.type = 'button';
      const syncBtnLabel = () => {
        const chosen = otherFleets.find((x) => x.id === sel.value);
        const rt = chosen ? findRoute(chosen.system, s.id) : null;
        goBtn.disabled = !rt || !rt.length;
        goBtn.textContent = chosen?.route?.length ? '🔄 改道至此' : '🚀 派遣至此';
      };
      sel.onchange = syncBtnLabel;
      syncBtnLabel();
      goBtn.onclick = () => {
        const chosen = otherFleets.find((x) => x.id === sel.value);
        const mode = chosen?.route?.length ? 'reroute' : 'dispatch';
        callbacks.onDispatchFleet(sel.value, s.id, s.name, mode);
      };
      dispatchRow.append(sel, goBtn);
      inWrap.append(dispatchRow);
      flCard.append(inWrap);
    }
    intel.append(flCard);

    if (s.id === 'home') {
      const hqCard = el('div', null, 'sm-intel-card');
      hqCard.append(
        el('h3', `🏭 己方总部与轨道船坞：${state?.company_name || ''}`),
        el('small', `母星：${state?.homeworld?.name || '总部'}（${state?.homeworld?.planet_class || ''}）· 人口 ${state?.homeworld?.population || 0}`),
        document.createElement('br'),
        el('small', `船坞产能：${sc.shipyard_labor_capacity || 0}h/月 · 在建 ${(sc.shipyard_builds || []).length} 艘 · 产线队列 ${(sc.factory_queue || []).length} 项`),
        document.createElement('br'),
        el('small', `累计交付：${(sc.deliveries || []).length} 艘 · 贸易信用 ${fmt2(state?.resources?.trade || 0)}`)
      );
      const goFac = el('button', '🏭 进入轨道厂房与船坞', 'primary');
      goFac.type = 'button';
      goFac.style.marginTop = '8px';
      goFac.style.width = '100%';
      goFac.onclick = () => callbacks.onSelectTab?.('factory');
      hqCard.append(goFac);
      intel.append(hqCard);
    }

    if (s.is_capital && polity?.faction_id) {
      const fac = sc.factions?.[polity.faction_id];
      const polFiscal = (sc.macro_economy?.polities || []).find((p) => p.polity_id === polity.id);
      const openCnt = (sc.contracts_available || []).filter((c) => c.faction_id === polity.faction_id).length;
      const actCnt = (sc.contracts_active || []).filter((c) => c.faction_id === polity.faction_id).length;
      const fCard = el('div', null, 'sm-intel-card');
      fCard.append(
        el('h3', `📜 帝国客户派系与独立财政：${polity.name}`),
        el('small', `当前关系：${fac ? (fac.reputation >= 0 ? `+${fac.reputation}` : fac.reputation) : 0} · 累计交付 ${fac?.completed_contracts || 0} 艘`),
        document.createElement('br'),
        el('small', `当前公开招标 ${openCnt} 份 · 在手活跃订单 ${actCnt} 份`)
      );
      if (polFiscal) {
        fCard.append(
          document.createElement('br'),
          el(
            'small',
            `独立金库：${fmt2(polFiscal.treasury)} 信用 · 储备 ${Number(polFiscal.reserve_months).toFixed(1)} 月 · 购买力 ${fmt2(polFiscal.purchasing_power_mult)}x · 挤出 ${Number(polFiscal.crowding_out_pct).toFixed(0)}%`
          )
        );
      }
      const goCtr = el('button', '📋 前往订单板承接订单', 'cyan');
      goCtr.type = 'button';
      goCtr.style.marginTop = '8px';
      goCtr.style.width = '100%';
      goCtr.onclick = () => callbacks.onSelectTab?.('contracts');
      fCard.append(goCtr);
      intel.append(fCard);
    }

    const sysMegaprojects = (sc.macro_economy?.megaprojects || []).filter((m) => m.system_id === s.id);
    const sysBuyOrders = (sc.macro_economy?.system_buy_orders || []).filter((o) => o.system_id === s.id);
    if (sysMegaprojects.length || sysBuyOrders.length) {
      const mCard = el('div', null, 'sm-intel-card');
      mCard.append(el('h3', `💰 本星系重大工程与现货买单`));
      for (const mp of sysMegaprojects) {
        const pct = Math.min(100, Math.round((mp.months_completed / Math.max(1, mp.duration_months)) * 100));
        mCard.append(
          el('strong', `🏗️ ${mp.name}（${pct}%）`),
          document.createElement('br'),
          el('small', `工期 ${mp.months_completed}/${mp.duration_months} 月 · 主办 ${mp.sponsor_name}`),
          document.createElement('br')
        );
      }
      for (const o of sysBuyOrders) {
        mCard.append(
          el('small', `📦 现货急购：${o.item_label} ×${o.quantity} @ ${fmt2(o.unit_price)} 信用（${o.polity_name}）`),
          document.createElement('br')
        );
      }
      const goMacro = el('button', '💰 前往星区财政与直供交付', 'primary');
      goMacro.type = 'button';
      goMacro.style.marginTop = '8px';
      goMacro.style.width = '100%';
      goMacro.onclick = () => callbacks.onSelectTab?.('macro');
      mCard.append(goMacro);
      intel.append(mCard);
    }

    if (npc) {
      const nCard = el('div', null, 'sm-intel-card');
      const roles = `矿${npc.deliveries_by_role?.mining || 0} / 货${npc.deliveries_by_role?.transport || 0} / 战${npc.deliveries_by_role?.warship || 0}`;
      nCard.append(
        el('h3', `${NPC_ICONS[npc.id] || '🏭'} 竞争船厂：${npc.name}`),
        el('small', `${npc.tagline || ''}`),
        document.createElement('br'),
        el('small', `净资产 ${fmt2(npc.net_worth)} · 现金 ${fmt2(npc.cash)} · 船坞产能 ${npc.shipyard_capacity}`),
        document.createElement('br'),
        el('small', `累计交付 ${npc.total_deliveries} 艘（${roles}）· 持有专利 ${npc.patents_owned}`),
        document.createElement('br'),
        el('small', `最新动态：${npc.last_action_note || '待命'}`)
      );
      intel.append(nCard);
    }

    if (sysEco.length) {
      const eCard = el('div', null, 'sm-intel-card');
      eCard.append(el('h3', `🏢 本星系驻扎产业链公司（${sysEco.length} 家）`));
      for (const c of sysEco) {
        const box = el('div', null, 'sm-polity-row');
        box.style.cursor = 'default';
        const body = el('div', null, 'sm-polity-body');
        body.append(
          el('strong', `${c.name} · ${ECO_TYPE_FULL[c.company_type] || c.company_type}`),
          el('small', `主营：${c.specialty_label}`),
          el('small', `报价 ${fmt2(c.unit_price)} · 本月余量 ${c.available_stock}/${c.capacity} · 利润率 ${Number(c.margin_pct || 0).toFixed(1)}%`)
        );
        box.append(body);
        eCard.append(box);
      }
      const goEco = el('button', '🏢 前往产业供应链下单 / 合作', 'primary');
      goEco.type = 'button';
      goEco.style.marginTop = '8px';
      goEco.style.width = '100%';
      goEco.onclick = () => callbacks.onSelectTab?.('ecosystem');
      eCard.append(goEco);
      intel.append(eCard);
    }
  }

  const ac = new AbortController();
  const on = (type, fn, opts = {}) => viewport.addEventListener(type, fn, { ...opts, signal: ac.signal });

  on(
    'wheel',
    (e) => {
      e.preventDefault();
      zoomAt(Math.exp(-Math.sign(e.deltaY) * 0.14), e.clientX, e.clientY);
    },
    { passive: false }
  );

  on('pointerdown', (e) => {
    if (drag || e.button !== 0 || e.target.closest('button, .starmap-hud-tl, .starmap-hud-tr, .starmap-hud-bl')) return;
    viewport.setPointerCapture(e.pointerId);
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, startCamX: cam.x, startCamY: cam.y };
  });

  on('pointermove', (e) => {
    if (drag?.id !== e.pointerId) return;
    const rect = viewport.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const dx = ((e.clientX - drag.x) / rect.width) * cam.w;
    const dy = ((e.clientY - drag.y) / rect.height) * cam.h;
    cam.x = drag.startCamX - dx;
    cam.y = drag.startCamY - dy;
    clampCam();
    updateViewBox();
  });

  on('lostpointercapture', (e) => {
    if (drag?.id === e.pointerId) drag = null;
  });

  updateViewBox();
  renderDynamicLayers();
  renderIntelPanel();

  return {
    focusSystem,
    update(next) {
      if (disposed) return;
      if (state?.save_id !== next?.save_id) {
        selectedSystemId = 'home';
        intelMode = 'overview';
        resetCamera();
      }
      state = next;
      renderDynamicLayers();
      renderIntelPanel();
    },
    destroy() {
      disposed = true;
      ac.abort();
      layout.remove();
    },
  };
}
