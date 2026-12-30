/**
 * StarCompany V2 · Interactive Procedural Star Map (HTML5 Canvas, HiDPI)
 * ---------------------------------------------------------------------
 * Architecture Invariant:
 *   ALL territorial Voronoi geometry, fog-of-war redaction, explored resource
 *   aggregation, BFS capital hops, and direct-rule tax-efficiency percentages
 *   are computed strictly in Rust (`territory_geom.rs` + `projection.rs`).
 *   This module is a pure 2D Canvas painter & pointer controller.
 *
 * Exports:
 *   createGalaxyV2Map(canvasEl, { role, onSelectSystem, tooltipEl })
 *     -> { update(view), setOverlay(mode), setShowResources(bool),
 *          focusSystem(id), focusKnownFrontier(), fitToScreen(),
 *          zoomBy(factor), setSelected(id), getOverlay(), destroy() }
 */

import { govModeLabel, governorSealSvg, resLabel, starClassLabel } from './lord_art.js';
import { drawHeraldryToCanvas, houseCrestSvg } from '../assets/planet/planet_heraldry.js';
import {
  drawImperialMetricIcon,
  drawResourceIcon,
  getImperialMetricSpec,
  getResourceSpec,
  imperialMetricIconSvg,
  resourceIconSvg,
  sortResourcesForDisplay,
} from './resource_icons.js';

const WORLD_W = 12000;
const WORLD_H = 8000;
const GALAXY_CX = WORLD_W * 0.5;
const GALAXY_CY = WORLD_H * 0.5;
const GALAXY_RX = 5150;
const GALAXY_RY = 3250;

const STAR_VISUALS = {
  G: { core: '#fef9c3', glow: '#f59e0b', r: 8.5 },
  K: { core: '#ffedd5', glow: '#ea580c', r: 8.0 },
  A: { core: '#ffffff', glow: '#38bdf8', r: 9.0 },
  B: { core: '#e0f2fe', glow: '#0ea5e9', r: 10.0 },
  M: { core: '#fee2e2', glow: '#dc2626', r: 7.5 },
  neutron: { core: '#ffffff', glow: '#22d3ee', r: 7.2 },
  binary: { core: '#fef08a', glow: '#38bdf8', r: 8.8 },
  unknown: { core: '#94a3b8', glow: '#475569', r: 6.5 },
};

const GOV_COLORS = {
  direct_rule: { fill: '#d4a84f', label: '中央直辖' },
  feudal_fief: { fill: '#a855f7', label: '世袭贵族' },
  appointed_gov: { fill: '#38bdf8', label: '流官总督' },
  vacancy: { fill: '#f59e0b', label: '官缺看守' },
  revolt: { fill: '#ef4444', label: '封臣叛乱' },
};

const HOP_COLORS = [
  '#f4d382', // d=0 capital
  '#34d399', // d=1
  '#38bdf8', // d=2
  '#f59e0b', // d=3
  '#fb7185', // d=4
  '#ef4444', // d>=5
];

function toList(mapOrArr) {
  if (!mapOrArr) return [];
  if (Array.isArray(mapOrArr)) return mapOrArr;
  if (typeof mapOrArr === 'object') return Object.values(mapOrArr);
  return [];
}

function toMap(mapOrArr, idKey = 'id') {
  const out = new Map();
  if (!mapOrArr) return out;
  if (Array.isArray(mapOrArr)) {
    for (const item of mapOrArr) {
      if (item && item[idKey] != null) out.set(String(item[idKey]), item);
    }
  } else if (typeof mapOrArr === 'object') {
    for (const [k, v] of Object.entries(mapOrArr)) {
      if (v && typeof v === 'object') {
        const id = v[idKey] != null ? String(v[idKey]) : String(k);
        out.set(id, v);
      }
    }
  }
  return out;
}

function hashSeed(str) {
  let h = 2166136261 >>> 0;
  const s = String(str || 'starcompany_v2');
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h || 1337;
}

function spiralArmWorldPoint(arms, baseAngle, twist, armIdx, t, perpFrac = 0) {
  const step = (Math.PI * 2) / Math.max(2, arms);
  const rFrac = 0.20 + 0.78 * Math.pow(Math.max(0, t), 0.86);
  const logPhase = Math.log(1 + 3.2 * Math.max(0, t)) / Math.log(4.2);
  const theta = baseAngle + armIdx * step + twist * logPhase;
  const nx = -Math.sin(theta);
  const ny = Math.cos(theta);
  return [
    GALAXY_CX + (rFrac * Math.cos(theta) + perpFrac * nx) * GALAXY_RX,
    GALAXY_CY + (rFrac * Math.sin(theta) + perpFrac * ny) * GALAXY_RY,
  ];
}

function makeStarDust(seedStr, arms = 4, baseAngle = 0, twist = 2.0) {
  let x = hashSeed(seedStr);
  const rand = () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return (x >>> 0) / 4294967296;
  };
  const stars = [];
  // Distant deep-space field stars
  for (let i = 0; i < 190; i++) {
    stars.push({
      x: rand() * WORLD_W,
      y: rand() * WORLD_H,
      r: 0.55 + rand() * 1.15,
      a: 0.12 + rand() * 0.30,
      warm: rand() > 0.55,
    });
  }
  // Milky-Way spiral arm stardust motes concentrated along Rust's exact spiral arms
  const armCount = Math.max(2, Number(arms) || 4);
  for (let i = 0; i < 420; i++) {
    const a = i % armCount;
    const t = Math.pow(rand(), 0.82);
    const spread = (0.045 + 0.085 * t) * (rand() + rand() - 1.0);
    const [wx, wy] = spiralArmWorldPoint(armCount, baseAngle, twist, a, t, spread);
    stars.push({
      x: wx,
      y: wy,
      r: 0.6 + rand() * 1.45,
      a: (0.18 + rand() * 0.42) * (1.05 - 0.35 * t),
      warm: t < 0.32 ? rand() > 0.25 : rand() > 0.58,
    });
  }
  // Luminous galactic bulge halo dust
  for (let i = 0; i < 90; i++) {
    const ang = rand() * Math.PI * 2;
    const rf = 0.05 + Math.pow(rand(), 1.2) * 0.20;
    stars.push({
      x: GALAXY_CX + Math.cos(ang) * rf * GALAXY_RX,
      y: GALAXY_CY + Math.sin(ang) * rf * GALAXY_RY,
      r: 0.7 + rand() * 1.3,
      a: 0.24 + rand() * 0.45,
      warm: true,
    });
  }
  return stars;
}

function hexToRgba(hex, alpha) {
  if (!hex || typeof hex !== 'string') return `rgba(148,163,184,${alpha})`;
  const clean = hex.replace('#', '').trim();
  if (clean.length === 3) {
    const r = parseInt(clean[0] + clean[0], 16);
    const g = parseInt(clean[1] + clean[1], 16);
    const b = parseInt(clean[2] + clean[2], 16);
    return `rgba(${r},${g},${b},${alpha})`;
  }
  if (clean.length === 6) {
    const r = parseInt(clean.slice(0, 2), 16);
    const g = parseInt(clean.slice(2, 4), 16);
    const b = parseInt(clean.slice(4, 6), 16);
    return `rgba(${r},${g},${b},${alpha})`;
  }
  return hex;
}

const _houseCrestCanvasCache = new Map();

/** Render and cache a 3x-oversampled heraldic shield sprite for fast 60fps Canvas stamping. */
function getHouseCrestCanvas(houseId, highlighted = false) {
  if (typeof document === 'undefined') return null;
  const key = `${houseId}|${highlighted ? 1 : 0}`;
  let off = _houseCrestCanvasCache.get(key);
  if (off) return off;
  if (_houseCrestCanvasCache.size > 160) _houseCrestCanvasCache.clear();
  off = document.createElement('canvas');
  off.width = 56;
  off.height = 64;
  const octx = off.getContext('2d');
  if (octx) {
    drawHeraldryToCanvas(octx, houseId, off.width, off.height, { hovered: highlighted });
  }
  _houseCrestCanvasCache.set(key, off);
  return off;
}

/** Paint the crisp beveled octagonal Imperial Governor Seal centered at (cx, cy). */
function drawGovernorSeal(ctx, cx, cy, size = 16.5, { danger = false, pulse = 0 } = {}) {
  const half = size * 0.5;
  const cut = half * 0.44;
  const traceOct = (r, c) => {
    ctx.beginPath();
    ctx.moveTo(cx - r + c, cy - r);
    ctx.lineTo(cx + r - c, cy - r);
    ctx.lineTo(cx + r, cy - r + c);
    ctx.lineTo(cx + r, cy + r - c);
    ctx.lineTo(cx + r - c, cy + r);
    ctx.lineTo(cx - r + c, cy + r);
    ctx.lineTo(cx - r, cy + r - c);
    ctx.lineTo(cx - r, cy - r + c);
    ctx.closePath();
  };

  ctx.save();
  // Soft dark halo so the seal reads crisply over bright borders or stars
  ctx.fillStyle = 'rgba(4, 7, 16, 0.78)';
  ctx.beginPath();
  ctx.arc(cx, cy, half + 2.4, 0, Math.PI * 2);
  ctx.fill();

  if (danger) {
    ctx.strokeStyle = `rgba(239, 68, 68, ${0.5 + 0.45 * pulse})`;
    ctx.lineWidth = 1.9;
    ctx.beginPath();
    ctx.arc(cx, cy, half + 3.2 + pulse * 1.4, 0, Math.PI * 2);
    ctx.stroke();
  }

  traceOct(half, cut);
  ctx.fillStyle = danger ? '#3a1219' : '#0f2d4a';
  ctx.fill();
  ctx.lineWidth = 1.5;
  ctx.strokeStyle = danger ? '#ef4444' : '#38bdf8';
  ctx.stroke();

  traceOct(half - 1.8, cut * 0.85);
  ctx.lineWidth = 0.8;
  ctx.strokeStyle = danger ? 'rgba(252, 165, 165, 0.82)' : 'rgba(240, 207, 133, 0.85)';
  ctx.stroke();

  // Crisp 5-point Imperial Administrative Star
  const outerR = half * 0.56;
  const innerR = outerR * 0.44;
  ctx.beginPath();
  for (let i = 0; i < 10; i++) {
    const rad = i % 2 === 0 ? outerR : innerR;
    const ang = -Math.PI / 2 + (i * Math.PI) / 5;
    const px = cx + rad * Math.cos(ang);
    const py = cy + rad * Math.sin(ang);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.closePath();
  ctx.fillStyle = danger ? '#fecaca' : '#e0f2fe';
  ctx.fill();
  ctx.restore();
}

function fmtCompactChipValue(val, isMoney = false) {
  const n = Number(val || 0);
  if (!Number.isFinite(n)) return '0';
  if (!isMoney && n >= 100_000_000) return `${Number((n / 100_000_000).toFixed(2))}亿`;
  if (!isMoney && n >= 10_000) return `${Number((n / 10_000).toFixed(1))}万`;
  if (n >= 1_000_000) return `${Number((n / 1_000_000).toFixed(1))}M`;
  if (n >= 10_000) return `${Math.round(n / 1000)}k`;
  if (n >= 1000) return `${Number((n / 1000).toFixed(1))}k`;
  if (isMoney && n > 0 && n < 10) return Number(n.toFixed(1)).toString();
  return String(Math.round(n));
}

function traceRoundRect(ctx, x, y, w, h, r) {
  const rad = Math.min(r, w * 0.5, h * 0.5);
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.lineTo(x + w - rad, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + rad);
  ctx.lineTo(x + w, y + h - rad);
  ctx.quadraticCurveTo(x + w, y + h, x + w - rad, y + h);
  ctx.lineTo(x + rad, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - rad);
  ctx.lineTo(x, y + rad);
  ctx.quadraticCurveTo(x, y, x + rad, y);
  ctx.closePath();
}

function parseGovMode(gov) {
  if (!gov) return null;
  if (typeof gov === 'string') return gov;
  if (typeof gov === 'object' && gov.mode) return gov.mode;
  return null;
}

function isExplored(sys) {
  const v = sys?.visibility;
  return !v || v === 'visible' || v === 'surveyed';
}

function isUnexplored(sys) {
  return sys?.visibility === 'unexplored';
}

function surveyTierLabel(tier) {
  if (tier === 'royal_rush') return '皇家重金特快';
  if (tier === 'expedited') return '加急勘探';
  return '标准勘探';
}

function extractNormalized(view) {
  const galaxy = view?.galaxy || {};
  const systemsMap = toMap(galaxy.systems || view?.systems, 'id');
  const planetsMap = toMap(galaxy.planets || view?.planets, 'id');
  const depositsMap = toMap(galaxy.deposits || view?.deposits, 'id');

  for (const sys of systemsMap.values()) {
    if (Array.isArray(sys.planets)) {
      if (!Array.isArray(sys.planet_ids)) {
        sys.planet_ids = sys.planets.map((p) => p.id);
      }
      for (const p of sys.planets) {
        if (p?.id) {
          planetsMap.set(String(p.id), p);
          for (const dep of p.deposits || []) {
            if (dep?.id) depositsMap.set(String(dep.id), dep);
          }
        }
      }
    }
  }

  const politiesMap = toMap(view?.polities, 'id');
  const govPlanetsMap = toMap(view?.governance?.planets, 'planet_id');
  const govHousesMap = toMap(view?.governance?.houses, 'id');
  const govGovernorsMap = toMap(view?.governance?.governors, 'id');

  let playerPolityId =
    view?.player_polity_id ||
    (view?.seat?.kind === 'lord' ? view.seat.polity_id : null) ||
    view?.corp?.host_polity_id ||
    view?.polity?.id ||
    view?.my_polity?.id ||
    null;
  if (!playerPolityId) {
    for (const [pid, p] of politiesMap.entries()) {
      if (p.is_player_lord) {
        playerPolityId = pid;
        break;
      }
    }
  }
  const myPolity =
    view?.my_polity ||
    view?.polity ||
    (playerPolityId ? politiesMap.get(playerPolityId) : null) ||
    null;

  const fleets = [];
  const seenFleetIds = new Set();
  const pushFleet = (f) => {
    if (!f || !f.id || seenFleetIds.has(f.id)) return;
    seenFleetIds.add(f.id);
    fleets.push(f);
  };
  for (const f of toList(view?.military?.fleets)) pushFleet(f);
  for (const f of toList(view?.fleets)) pushFleet(f);
  for (const f of toList(myPolity?.fleets)) pushFleet(f);
  for (const p of politiesMap.values()) {
    for (const f of toList(p?.fleets)) pushFleet(f);
  }

  const battles = toList(view?.military?.active_battles || view?.battles);
  const territories = Array.isArray(galaxy.territories) ? galaxy.territories : [];

  const capitalSysId =
    myPolity?.capital_system_id ||
    view?.corp?.hq_system_id ||
    view?.my_corp?.hq_system_id ||
    null;

  // Deduplicate hyperlanes — ONLY draw hyperlanes where at least one endpoint is explored (visible/surveyed)
  // and neither endpoint is hidden in deep unexplored fog!
  const edges = [];
  const seenEdges = new Set();
  for (const sys of systemsMap.values()) {
    if (isUnexplored(sys)) continue;
    for (const nbId of sys.neighbors || []) {
      const nb = systemsMap.get(nbId);
      if (!nb || isUnexplored(nb)) continue;
      if (!isExplored(sys) && !isExplored(nb)) continue;
      const key = sys.id < nbId ? `${sys.id}|${nbId}` : `${nbId}|${sys.id}`;
      if (seenEdges.has(key)) continue;
      seenEdges.add(key);
      edges.push([sys, nb]);
    }
  }

  const fallbackColors = ['#d4a84f', '#38bdf8', '#f43f5e', '#a855f7', '#34d399', '#fb923c', '#818cf8'];
  const polityColors = new Map();
  let idx = 0;
  for (const [pid, p] of politiesMap.entries()) {
    polityColors.set(pid, p.color || fallbackColors[idx % fallbackColors.length]);
    idx++;
  }
  if (myPolity && !polityColors.has(myPolity.id)) {
    polityColors.set(myPolity.id, myPolity.color || '#d4a84f');
  }

  const voidSwarmNodes = Array.isArray(view?.void_swarm?.nodes) ? view.void_swarm.nodes : [];
  const voidSwarmActive = Boolean(
    view?.void_swarm?.enabled &&
      (view?.void_swarm?.stage === 'subspace_tremors' ||
        view?.void_swarm?.stage === 'brood_invasion'),
  );
  const blindBoxAnomalies = Array.isArray(view?.blind_box?.active_anomalies)
    ? view.blind_box.active_anomalies
    : [];
  const regionalYardSystems = new Map();
  for (const yd of toList(view?.regional_shipyards?.yards)) {
    if (yd?.system_id && !yd.is_shutdown_by_crown) {
      regionalYardSystems.set(yd.system_id, (regionalYardSystems.get(yd.system_id) || 0) + 1);
    }
  }

  return {
    seed: view?.map_seed || galaxy?.report?.map_seed || 'starcompany_v2',
    surveyCost: Number(galaxy.survey_cost ?? 25),
    spiralArms: Number(galaxy.spiral_arms || 4),
    spiralBaseAngle: Number(galaxy.spiral_base_angle_milli || 0) / 1000,
    spiralTwist: Number(galaxy.spiral_twist_milli || 2000) / 1000,
    systemsMap,
    planetsMap,
    depositsMap,
    politiesMap,
    govPlanetsMap,
    govHousesMap,
    govGovernorsMap,
    myPolity,
    playerPolityId,
    capitalSysId,
    fleets,
    battles,
    edges,
    territories,
    polityColors,
    voidSwarmNodes,
    voidSwarmActive,
    blindBoxAnomalies,
    regionalYardSystems,
  };
}

export function createGalaxyV2Map(canvasEl, opts = {}) {
  const role = opts.role || 'lord';
  const onSelectSystem = typeof opts.onSelectSystem === 'function' ? opts.onSelectSystem : () => {};

  const ctx = canvasEl.getContext('2d');
  let tooltipEl = opts.tooltipEl || null;
  let ownedTooltip = false;
  if (!tooltipEl && canvasEl.parentElement) {
    tooltipEl = document.createElement('div');
    tooltipEl.className = 'v2-map-tooltip';
    canvasEl.parentElement.appendChild(tooltipEl);
    ownedTooltip = true;
  }

  let data = null;
  let starDust = makeStarDust('starcompany_v2');
  let lastSeed = '';
  let overlay = 'polity';
  let chipMode = role === 'lord' ? 'imperial' : 'resources'; // 'imperial' | 'resources' | 'none'
  let selectedId = null;
  let hoveredId = null;
  let hasFitted = false;
  let animPhase = 0;
  let rafId = 0;
  let destroyed = false;

  const cam = { scale: 0.08, tx: 40, ty: 40 };
  let viewW = 800;
  let viewH = 560;
  let dpr = 1;

  let dragging = false;
  let dragMoved = false;
  let dragStartX = 0;
  let dragStartY = 0;
  let camStartTx = 0;
  let camStartTy = 0;

  function worldToScreen(wx, wy) {
    return [wx * cam.scale + cam.tx, wy * cam.scale + cam.ty];
  }

  function resizeCanvas() {
    if (destroyed) return;
    const rect = canvasEl.getBoundingClientRect();
    viewW = Math.max(240, rect.width || canvasEl.clientWidth || 800);
    viewH = Math.max(240, rect.height || canvasEl.clientHeight || 540);
    dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    canvasEl.width = Math.round(viewW * dpr);
    canvasEl.height = Math.round(viewH * dpr);
    if (!hasFitted && data && data.systemsMap.size > 0) {
      focusKnownFrontier();
    } else {
      draw();
    }
  }

  /** Smart initial framing: zooms comfortably onto explored + frontier sensor stars when Fog of War is active. */
  function focusKnownFrontier() {
    if (!data || data.systemsMap.size === 0) {
      fitToScreen();
      return;
    }
    const known = Array.from(data.systemsMap.values()).filter((s) => !isUnexplored(s));
    if (known.length === 0 || known.length >= data.systemsMap.size * 0.75) {
      fitToScreen();
      return;
    }
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const s of known) {
      if (s.x < minX) minX = s.x;
      if (s.x > maxX) maxX = s.x;
      if (s.y < minY) minY = s.y;
      if (s.y > maxY) maxY = s.y;
    }
    const padX = Math.max(1750, (maxX - minX) * 0.42);
    const padY = Math.max(1300, (maxY - minY) * 0.42);
    const spanX = Math.max(3800, maxX - minX + padX * 2);
    const spanY = Math.max(2750, maxY - minY + padY * 2);
    cam.scale = Math.max(0.058, Math.min(0.14, Math.min(viewW / spanX, viewH / spanY)));
    const cx = (minX + maxX) / 2;
    const cy = (minY + maxY) / 2;
    cam.tx = viewW / 2 - cx * cam.scale;
    cam.ty = viewH / 2 - cy * cam.scale;
    hasFitted = true;
    draw();
  }

  function fitToScreen() {
    if (!data || data.systemsMap.size === 0) {
      cam.scale = Math.min(viewW / WORLD_W, viewH / WORLD_H) * 0.9;
      cam.tx = (viewW - WORLD_W * cam.scale) / 2;
      cam.ty = (viewH - WORLD_H * cam.scale) / 2;
      draw();
      return;
    }
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const s of data.systemsMap.values()) {
      if (s.x < minX) minX = s.x;
      if (s.x > maxX) maxX = s.x;
      if (s.y < minY) minY = s.y;
      if (s.y > maxY) maxY = s.y;
    }
    const padX = Math.max(1050, (maxX - minX) * 0.15);
    const padY = Math.max(850, (maxY - minY) * 0.17);
    const spanX = Math.max(1200, maxX - minX + padX * 2);
    const spanY = Math.max(1000, maxY - minY + padY * 2);
    cam.scale = Math.min(viewW / spanX, viewH / spanY);
    const cx = (minX + maxX) / 2;
    const cy = (minY + maxY) / 2;
    cam.tx = viewW / 2 - cx * cam.scale;
    cam.ty = viewH / 2 - cy * cam.scale;
    hasFitted = true;
    draw();
  }

  function zoomAt(factor, sx, sy) {
    const prevScale = cam.scale;
    const nextScale = Math.max(0.035, Math.min(0.45, prevScale * factor));
    const ratio = nextScale / prevScale;
    cam.tx = sx - (sx - cam.tx) * ratio;
    cam.ty = sy - (sy - cam.ty) * ratio;
    cam.scale = nextScale;
    draw();
  }

  function focusSystem(systemId) {
    if (!data) return;
    const s = data.systemsMap.get(systemId);
    if (!s || isUnexplored(s)) return;
    selectedId = s.id;
    cam.scale = Math.max(cam.scale, 0.12);
    cam.tx = viewW / 2 - s.x * cam.scale;
    cam.ty = viewH / 2 - s.y * cam.scale;
    draw();
  }

  function getSystemGovModes(sys) {
    if (!data || !sys || !isExplored(sys)) return [];
    const modes = [];
    for (const pid of sys.planet_ids || []) {
      const rec = data.govPlanetsMap.get(pid);
      const mode = rec ? (rec.mode || parseGovMode(rec.governance)) : data.planetsMap.get(pid)?.governance_mode;
      if (mode && mode !== 'none' && !modes.includes(mode)) modes.push(mode);
    }
    return modes;
  }

  /**
   * Collect star-map governance badges for enfeoffed Noble Houses and Appointed Governors.
   * Direct-rule (`direct_rule`) planets deliberately emit NO marker to keep core worlds clean.
   */
  function getSystemGovMarkers(sys) {
    if (!data || !sys || !isExplored(sys)) return [];
    const markers = [];
    const seen = new Set();
    for (const pid of sys.planet_ids || []) {
      const rec = data.govPlanetsMap.get(pid);
      const pl = data.planetsMap.get(pid);
      const mode = rec ? (rec.mode || parseGovMode(rec.governance)) : pl?.governance_mode;
      if (mode === 'feudal_fief' || mode === 'revolt') {
        let houseId = rec?.house_id || null;
        if (!houseId) {
          for (const h of data.govHousesMap.values()) {
            if (h.planet_id === pid) {
              houseId = h.id;
              break;
            }
          }
        }
        const key = `house:${houseId || pid}`;
        if (seen.has(key)) continue;
        seen.add(key);
        const house = houseId ? data.govHousesMap.get(houseId) : null;
        const stance = String(house?.stance_label || '').toLowerCase();
        markers.push({
          kind: 'house',
          houseId: houseId || pid,
          house,
          revolting: mode === 'revolt' || stance === 'revolting',
          defiant: stance === 'defiant' || stance === 'ultimatum',
        });
      } else if (mode === 'appointed_gov') {
        let govId = rec?.gov_id || null;
        if (!govId) {
          for (const g of data.govGovernorsMap.values()) {
            if (g.planet_id === pid) {
              govId = g.id;
              break;
            }
          }
        }
        const key = `gov:${govId || pid}`;
        if (seen.has(key)) continue;
        seen.add(key);
        const gov = govId ? data.govGovernorsMap.get(govId) : null;
        markers.push({
          kind: 'governor',
          govId: govId || pid,
          gov,
          danger: Number(gov?.proven_illicit || 0) >= 150,
        });
      }
    }
    return markers;
  }

  function hitTest(sx, sy) {
    if (!data) return null;
    let best = null;
    let bestDistSq = 25 * 25;
    for (const sys of data.systemsMap.values()) {
      // Unexplored stars inside deep fog are unclickable (zero fog leakage!)
      if (isUnexplored(sys)) continue;
      const [px, py] = worldToScreen(sys.x, sys.y);
      const dx = px - sx;
      const dy = py - sy;
      const d2 = dx * dx + dy * dy;
      if (d2 < bestDistSq) {
        bestDistSq = d2;
        best = sys;
      }
    }
    return best;
  }

  function updateTooltip(sys, sx, sy) {
    if (!tooltipEl) return;
    if (!sys || !data || isUnexplored(sys)) {
      tooltipEl.style.display = 'none';
      return;
    }

    if (sys.visibility === 'sensor') {
      const owner = sys.owner_polity ? data.politiesMap.get(sys.owner_polity) : null;
      const so = sys.survey_order || null;
      if (so) {
        const pct = Math.max(0, Math.min(100, Math.round(Number(so.progress_bp || 0) / 100)));
        const queued = Boolean(so.queued);
        tooltipEl.innerHTML = `
          <div class="v2-between" style="margin-bottom:5px">
            <strong style="font-size:13.5px;color:${queued ? '#fcd34d' : '#7dd3fc'}">🔭 ${escapeHtml(sys.name || '未探明星域')}</strong>
            <span class="v2-pill ${queued ? 'v2-pill-warn' : 'v2-pill-cyan'}">${queued ? '⏳ 勘探排队中' : '勘探进行中'}</span>
          </div>
          <div class="v2-bar" style="margin:4px 0 7px">
            <div class="v2-bar-fill" style="width:${pct}%;background:${queued ? 'linear-gradient(90deg,#d97706,#fbbf24)' : 'linear-gradient(90deg,#38bdf8,#f4d382)'}"></div>
          </div>
          <div style="font-size:11.5px;color:#cbd5e1;display:flex;flex-direction:column;gap:3px">
            <div>勘探进度：<strong class="v2-mono" style="color:${queued ? '#fcd34d' : '#7dd3fc'}">${pct}%</strong> · 阶段 <strong>${Number(so.discovery_stage || 0)}/3</strong>${Number(so.transit_days_left || 0) > 0 ? ` · 航渡剩 <strong class="v2-mono">${so.transit_days_left} 日</strong>` : ''} · 档位：<strong>${escapeHtml(surveyTierLabel(so.tier))}</strong></div>
            <div>执勤船只：<strong>${escapeHtml(so.assigned_ship_name || (queued ? '等待空闲探测船' : '星海探测艇'))}</strong></div>
            <div>预计剩余：<strong class="v2-mono" style="color:#fde68a">${queued ? '排队调度中' : so.eta_days != null ? `${so.eta_days} 日` : '测算中'}</strong></div>
            <div>恒星光谱：${escapeHtml(starClassLabel(sys.star_class))}${sys.capital_hops != null ? ` · 距首都 <strong>${sys.capital_hops} 跳</strong>` : ''}</div>
            ${owner ? `<div>边界侦测：<strong>${escapeHtml(owner.name)}</strong></div>` : ''}
          </div>
        `;
      } else {
        tooltipEl.innerHTML = `
          <div class="v2-between" style="margin-bottom:5px">
            <strong style="font-size:13.5px;color:#93c5fd">🔭 ${escapeHtml(sys.name || '未探明星域')}</strong>
            <span class="v2-pill v2-pill-cyan">待勘探</span>
          </div>
          <div style="font-size:11.5px;color:#cbd5e1;display:flex;flex-direction:column;gap:3px">
            <div>恒星光谱：${escapeHtml(starClassLabel(sys.star_class))}</div>
            ${owner ? `<div>边界侦测：<strong>${escapeHtml(owner.name)}</strong></div>` : ''}
            ${sys.capital_hops != null ? `<div>距首都：<strong>${sys.capital_hops} 跳</strong></div>` : ''}
            <div style="color:#fde68a;margin-top:3px">点击星系委托星海勘探公司探索</div>
          </div>
        `;
      }
    } else {
      const owner = sys.owner_polity ? data.politiesMap.get(sys.owner_polity) : null;
      const occ = sys.occupied_by ? data.politiesMap.get(sys.occupied_by) : null;
      const orb = !occ && sys.orbital_control_by && sys.orbital_control_by !== sys.owner_polity
        ? data.politiesMap.get(sys.orbital_control_by)
        : null;
      const hop = sys.capital_hops;
      const effPct = sys.direct_rule_eff_bp != null ? Math.round(sys.direct_rule_eff_bp / 100) : null;
      const planets = (sys.planet_ids || []).map((pid) => data.planetsMap.get(pid)).filter(Boolean);
      const govModes = getSystemGovModes(sys);
      const govMarkers = getSystemGovMarkers(sys);
      const sysFleets = data.fleets.filter((f) => f.system_id === sys.id);
      const resList = sortResourcesForDisplay(sys.resource_summary);

      const govBadgesHtml = govMarkers.length
        ? `<div class="v2-row" style="margin-top:4px;gap:5px">${govMarkers.map((m) => {
            if (m.kind === 'house') {
              const title = m.house?.name || '世袭封地';
              const head = m.house?.head_name ? ` · ${m.house.head_name}` : '';
              return `<span class="v2-pill v2-res-pill" style="border-color:${m.revolting ? 'rgba(239,68,68,0.8)' : 'rgba(212,168,79,0.65)'};color:${m.revolting ? '#fecaca' : '#f6dc9b'}">${houseCrestSvg(m.houseId, { size: 13, instanceId: `tip-${m.houseId}` })}<span>${escapeHtml(title + head)}${m.revolting ? ' (叛乱)' : ''}</span></span>`;
            }
            const gName = m.gov?.name ? `总督 ${m.gov.name}` : '流官总督';
            return `<span class="v2-pill v2-res-pill" style="border-color:${m.danger ? 'rgba(239,68,68,0.8)' : 'rgba(56,189,248,0.65)'};color:${m.danger ? '#fecaca' : '#bae6fd'}">${governorSealSvg(13, { danger: m.danger })}<span>${escapeHtml(gName)}</span></span>`;
          }).join('')}</div>`
        : '';

      const tags = [];
      if (sys.uncolonized_habitable_count > 0) {
        tags.push(`<span class="v2-pill v2-pill-good">🌍 可殖民 ×${sys.uncolonized_habitable_count}</span>`);
      }
      if (sys.is_chokepoint) tags.push('<span class="v2-pill v2-pill-gold">◆ 战略咽喉</span>');
      if (sys.is_contested_frontier) tags.push('<span class="v2-pill v2-pill-purple">✦ 富矿争夺带</span>');
      if (sys.has_subspace_relay) tags.push('<span class="v2-pill v2-pill-cyan">📡 折越中继</span>');
      if (sys.blockaded_days > 0) tags.push(`<span class="v2-pill v2-pill-danger">⛔ 封锁 ${sys.blockaded_days}日</span>`);

      const resHtml = resList.length
        ? `<div class="v2-row" style="margin-top:5px;gap:4px">${resList.map((r) => {
            const st = getResourceSpec(r.resource_id);
            return `<span class="v2-pill v2-res-pill v2-mono" style="border-color:${hexToRgba(st.color, 0.58)};color:${st.textColor}">${resourceIconSvg(r.resource_id, 12)}<span>${escapeHtml(resLabel(r.resource_id))} ${Math.round(Number(r.total_capacity || 0))}/月</span></span>`;
          }).join('')}</div>`
        : '';

      const impPills = [];
      if (sys.monthly_tax != null) {
        const st = getImperialMetricSpec('tax');
        impPills.push(`<span class="v2-pill v2-res-pill v2-mono" style="border-color:${hexToRgba(st.color, 0.62)};color:${st.textColor}">${imperialMetricIconSvg('tax', 12)}<span>税收 ${Number(sys.monthly_tax).toFixed(1)}/月</span></span>`);
      }
      if (Number(sys.total_population_persons || 0) > 0) {
        const st = getImperialMetricSpec('pop');
        impPills.push(`<span class="v2-pill v2-res-pill v2-mono" style="border-color:${hexToRgba(st.color, 0.62)};color:${st.textColor}">${imperialMetricIconSvg('pop', 12)}<span>人口 ${fmtCompactChipValue(sys.total_population_persons)}</span></span>`);
      }
      if (sys.military_persons != null) {
        const st = getImperialMetricSpec('troops');
        impPills.push(`<span class="v2-pill v2-res-pill v2-mono" style="border-color:${hexToRgba(st.color, 0.62)};color:${st.textColor}">${imperialMetricIconSvg('troops', 12)}<span>军队 ${fmtCompactChipValue(sys.military_persons)}</span></span>`);
      }
      const shipCnt = Number(sys.stationed_ship_count ?? sysFleets.reduce((s, f) => s + (f.ship_ids?.length || 0), 0));
      if (shipCnt > 0 || (role === 'lord' && sys.owner_polity === data.playerPolityId)) {
        const st = getImperialMetricSpec('ships');
        impPills.push(`<span class="v2-pill v2-res-pill v2-mono" style="border-color:${hexToRgba(st.color, 0.62)};color:${st.textColor}">${imperialMetricIconSvg('ships', 12)}<span>舰船 ${shipCnt} 艘</span></span>`);
      }
      const impHtml = impPills.length
        ? `<div class="v2-row" style="margin-top:5px;gap:4px">${impPills.join('')}</div>`
        : '';

      tooltipEl.innerHTML = `
        <div class="v2-between" style="margin-bottom:5px">
          <strong style="font-size:13.5px;color:${role === 'lord' ? '#f6dc9b' : '#7dd3fc'}">${escapeHtml(sys.name || sys.id)}</strong>
          <span class="v2-mono v2-muted" style="font-size:11px">${escapeHtml(starClassLabel(sys.star_class))}</span>
        </div>
        <div style="font-size:11.5px;color:#cbd5e1;display:flex;flex-direction:column;gap:3px">
          <div>归属：<strong>${escapeHtml(owner?.name || (sys.owner_polity ? sys.owner_polity : '中立无主'))}</strong>${occ ? ` <span class="v2-danger">(🚩 被 ${escapeHtml(occ.name || sys.occupied_by)} 占领)</span>` : orb ? ` <span style="color:#fbbf24">(🛰 ${escapeHtml(orb.name || sys.orbital_control_by)} 制空·待登星)</span>` : ''}</div>
          ${hop != null ? `<div>距首都：<strong>${sys.distance_from_capital_mly != null ? `${(Number(sys.distance_from_capital_mly) / 1000).toFixed(1)} 光年` : `${hop} 跳`}</strong> (${hop} 跳${effPct != null ? ` · 直辖效率 ${effPct}%` : ''})</div>` : ''}
          ${sys.comm_delay_days != null ? `<div>星际通讯：<strong>${sys.comm_delay_days} 日</strong>（${escapeHtml(sys.comm_channel_zh || '信使')} · 真空光速 ${sys.light_speed_days ?? 0} 日）${sys.fold_transit_days != null ? ` · 舰队折越约 <strong>${sys.fold_transit_days} 日</strong>` : ''}</div>` : ''}
          ${govModes.length ? `<div>治理：<strong>${govModes.map(govModeLabel).join(' / ')}</strong></div>` : ''}
          <div>行星：${planets.length} 颗 (宜居 ${sys.habitable_planet_count ?? 0} 颗)${sys.owner_polity ? ` · 星堡 <span class="v2-mono">${Math.round((sys.starbase_hp ?? 0) / 1000)}/${Math.round((sys.starbase_max_hp ?? 0) / 1000)}</span>` : ''}</div>
          ${sysFleets.length ? `<div>在场舰队：<strong>${sysFleets.length} 支</strong> (${shipCnt} 艘)</div>` : ''}
        </div>
        ${govBadgesHtml}
        ${role === 'lord' ? `${impHtml}${resHtml}` : `${resHtml}${impHtml}`}
        ${tags.length ? `<div class="v2-row" style="margin-top:6px;gap:4px">${tags.join('')}</div>` : ''}
      `;
    }

    tooltipEl.style.display = 'block';
    const pad = 14;
    const tipW = tooltipEl.offsetWidth || 260;
    const tipH = tooltipEl.offsetHeight || 220;
    const left = sx + pad + tipW > viewW ? Math.max(8, sx - tipW - pad) : sx + pad;
    const top = sy + pad + tipH > viewH ? Math.max(8, sy - tipH - pad) : sy + pad;
    tooltipEl.style.left = `${left}px`;
    tooltipEl.style.top = `${top}px`;
  }

  function drawBackdrop() {
    const grad = ctx.createRadialGradient(
      viewW * 0.48,
      viewH * 0.42,
      20,
      viewW * 0.5,
      viewH * 0.5,
      Math.max(viewW, viewH) * 0.78,
    );
    if (role === 'lord') {
      grad.addColorStop(0, '#140d20');
      grad.addColorStop(0.55, '#090611');
      grad.addColorStop(1, '#040207');
    } else {
      grad.addColorStop(0, '#0a1624');
      grad.addColorStop(0.55, '#060c15');
      grad.addColorStop(1, '#03060b');
    }
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, viewW, viewH);

    ctx.save();
    if (role === 'lord') {
      const [cx, cy] = worldToScreen(WORLD_W / 2, WORLD_H / 2);
      ctx.strokeStyle = 'rgba(212, 168, 79, 0.065)';
      ctx.lineWidth = 1;
      for (const r of [1600, 3200, 4800, 6400]) {
        ctx.beginPath();
        ctx.arc(cx, cy, r * cam.scale, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.beginPath();
      ctx.moveTo(0, cy);
      ctx.lineTo(viewW, cy);
      ctx.moveTo(cx, 0);
      ctx.lineTo(cx, viewH);
      ctx.stroke();
    } else {
      const step = 1000 * cam.scale;
      if (step > 20) {
        ctx.strokeStyle = 'rgba(56, 189, 248, 0.055)';
        ctx.lineWidth = 1;
        const startX = ((cam.tx % step) + step) % step;
        const startY = ((cam.ty % step) + step) % step;
        ctx.beginPath();
        for (let x = startX; x < viewW; x += step) {
          ctx.moveTo(x, 0);
          ctx.lineTo(x, viewH);
        }
        for (let y = startY; y < viewH; y += step) {
          ctx.moveTo(0, y);
          ctx.lineTo(viewW, y);
        }
        ctx.stroke();
      }
    }

    // Swirling Milky-Way Spiral Galaxy Disc & Galactic Core Bulge (driven by Rust spiral_arms metadata)
    if (data && data.spiralArms >= 2) {
      const arms = data.spiralArms;
      const baseAngle = data.spiralBaseAngle;
      const twist = data.spiralTwist;
      const [gcx, gcy] = worldToScreen(GALAXY_CX, GALAXY_CY);

      // Wide elliptical galactic disc glow
      ctx.save();
      ctx.translate(gcx, gcy);
      ctx.scale(1, GALAXY_RY / GALAXY_RX);
      const discR = GALAXY_RX * 1.12 * cam.scale;
      const discGrad = ctx.createRadialGradient(0, 0, discR * 0.04, 0, 0, discR);
      if (role === 'lord') {
        discGrad.addColorStop(0, 'rgba(246, 214, 146, 0.24)');
        discGrad.addColorStop(0.17, 'rgba(184, 134, 68, 0.14)');
        discGrad.addColorStop(0.45, 'rgba(92, 62, 138, 0.09)');
        discGrad.addColorStop(0.82, 'rgba(34, 42, 86, 0.045)');
        discGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      } else {
        discGrad.addColorStop(0, 'rgba(186, 230, 253, 0.22)');
        discGrad.addColorStop(0.18, 'rgba(56, 189, 248, 0.12)');
        discGrad.addColorStop(0.48, 'rgba(30, 64, 125, 0.08)');
        discGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      }
      ctx.fillStyle = discGrad;
      ctx.beginPath();
      ctx.arc(0, 0, discR, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();

      // Layered logarithmic spiral arm nebula ribbons
      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      for (let a = 0; a < arms; a++) {
        const pts = [];
        const segs = 34;
        for (let k = 0; k <= segs; k++) {
          const t = k / segs;
          const [wx, wy] = spiralArmWorldPoint(arms, baseAngle, twist, a, t, 0);
          pts.push(worldToScreen(wx, wy));
        }
        const layers = role === 'lord'
          ? [
              [820 * cam.scale, 'rgba(84, 58, 134, 0.075)'],
              [430 * cam.scale, 'rgba(156, 114, 188, 0.075)'],
              [195 * cam.scale, 'rgba(232, 192, 118, 0.078)'],
            ]
          : [
              [820 * cam.scale, 'rgba(30, 68, 132, 0.08)'],
              [430 * cam.scale, 'rgba(56, 152, 218, 0.075)'],
              [195 * cam.scale, 'rgba(147, 218, 252, 0.07)'],
            ];
        for (const [lw, strokeCol] of layers) {
          ctx.beginPath();
          ctx.moveTo(pts[0][0], pts[0][1]);
          for (let k = 1; k < pts.length; k++) {
            ctx.lineTo(pts[k][0], pts[k][1]);
          }
          ctx.strokeStyle = strokeCol;
          ctx.lineWidth = Math.max(8, lw);
          ctx.stroke();
        }
      }

      // Luminous Galactic Core Bulge + dark supermassive void eye in the dead center
      const coreR = Math.max(22, 920 * cam.scale);
      const coreGrad = ctx.createRadialGradient(gcx, gcy, coreR * 0.06, gcx, gcy, coreR);
      if (role === 'lord') {
        coreGrad.addColorStop(0, 'rgba(255, 248, 224, 0.56)');
        coreGrad.addColorStop(0.28, 'rgba(237, 194, 110, 0.34)');
        coreGrad.addColorStop(0.62, 'rgba(156, 98, 148, 0.14)');
        coreGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      } else {
        coreGrad.addColorStop(0, 'rgba(240, 249, 255, 0.50)');
        coreGrad.addColorStop(0.30, 'rgba(96, 195, 248, 0.28)');
        coreGrad.addColorStop(0.66, 'rgba(42, 86, 158, 0.12)');
        coreGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      }
      ctx.fillStyle = coreGrad;
      ctx.beginPath();
      ctx.arc(gcx, gcy, coreR, 0, Math.PI * 2);
      ctx.fill();

      // Subtle dark galactic center singularity eye + brass/cyan halo ring
      const voidR = Math.max(6, 190 * cam.scale);
      ctx.fillStyle = 'rgba(6, 4, 12, 0.84)';
      ctx.beginPath();
      ctx.arc(gcx, gcy, voidR, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = role === 'lord' ? 'rgba(246, 218, 152, 0.45)' : 'rgba(125, 211, 252, 0.42)';
      ctx.lineWidth = 1.2;
      ctx.stroke();
      ctx.restore();
    }

    for (const st of starDust) {
      const [sx, sy] = worldToScreen(st.x, st.y);
      if (sx < -4 || sx > viewW + 4 || sy < -4 || sy > viewH + 4) continue;
      ctx.fillStyle = st.warm
        ? `rgba(253, 230, 178, ${st.a * 0.72})`
        : `rgba(186, 230, 253, ${st.a * 0.72})`;
      ctx.beginPath();
      ctx.arc(sx, sy, st.r, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  /** Atmospheric Fog-of-War Veil: illuminates explored space and shrouds uncharted deep space in cosmic mist. */
  function drawFogOfWarGlow() {
    if (!data) return;
    ctx.save();
    // Subtle luminous cartography aura around explored stars
    for (const sys of data.systemsMap.values()) {
      if (!isExplored(sys)) continue;
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      const rad = Math.max(70, 1250 * cam.scale);
      if (sx + rad < 0 || sx - rad > viewW || sy + rad < 0 || sy - rad > viewH) continue;
      const g = ctx.createRadialGradient(sx, sy, 4, sx, sy, rad);
      if (sys.visibility === 'visible') {
        g.addColorStop(0, role === 'lord' ? 'rgba(212, 168, 79, 0.085)' : 'rgba(56, 189, 248, 0.08)');
        g.addColorStop(0.65, 'rgba(30, 22, 46, 0.04)');
        g.addColorStop(1, 'rgba(0, 0, 0, 0)');
      } else {
        g.addColorStop(0, 'rgba(148, 163, 184, 0.055)');
        g.addColorStop(1, 'rgba(0, 0, 0, 0)');
      }
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(sx, sy, rad, 0, Math.PI * 2);
      ctx.fill();
    }

    // Soft swirling fog clouds around unexplored uncharted coordinates so the unknown feels tangible
    for (const sys of data.systemsMap.values()) {
      if (!isUnexplored(sys)) continue;
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      const fogR = Math.max(38, 760 * cam.scale);
      if (sx + fogR < 0 || sx - fogR > viewW || sy + fogR < 0 || sy - fogR > viewH) continue;
      const fg = ctx.createRadialGradient(sx, sy, 2, sx, sy, fogR);
      fg.addColorStop(0, 'rgba(15, 18, 32, 0.56)');
      fg.addColorStop(0.55, 'rgba(8, 10, 20, 0.32)');
      fg.addColorStop(1, 'rgba(4, 5, 10, 0)');
      ctx.fillStyle = fg;
      ctx.beginPath();
      ctx.arc(sx, sy, fogR, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  function addCellToPath(path, cellPoly) {
    if (!Array.isArray(cellPoly) || cellPoly.length < 3) return;
    const [x0, y0] = worldToScreen(cellPoly[0][0], cellPoly[0][1]);
    path.moveTo(x0, y0);
    for (let i = 1; i < cellPoly.length; i++) {
      const [xi, yi] = worldToScreen(cellPoly[i][0], cellPoly[i][1]);
      path.lineTo(xi, yi);
    }
    path.closePath();
  }

  function drawSovereignTerritories() {
    if (!data) return;
    const pulse = 0.5 + 0.5 * Math.sin(animPhase * 0.09);

    const empireFillPaths = new Map();
    for (const sys of data.systemsMap.values()) {
      if (!sys.owner_polity || !Array.isArray(sys.cell_poly) || sys.cell_poly.length < 3) continue;
      let path = empireFillPaths.get(sys.owner_polity);
      if (!path) {
        path = new Path2D();
        empireFillPaths.set(sys.owner_polity, path);
      }
      addCellToPath(path, sys.cell_poly);
    }

    if (overlay !== 'polity') {
      ctx.save();
      for (const sys of data.systemsMap.values()) {
        if (!isExplored(sys)) continue;
        if (!Array.isArray(sys.cell_poly) || sys.cell_poly.length < 3) continue;
        let fillTint = null;
        let fillAlpha = 0.22;
        if (overlay === 'governance') {
          const modes = getSystemGovModes(sys);
          if (modes.length > 0) {
            fillTint = GOV_COLORS[modes[0]]?.fill || '#94a3b8';
            fillAlpha = modes[0] === 'revolt' ? 0.34 : 0.25;
          } else if (sys.owner_polity) {
            fillTint = '#475569';
            fillAlpha = 0.14;
          }
        } else if (overlay === 'distance') {
          if (sys.capital_hops != null) {
            fillTint = HOP_COLORS[Math.min(sys.capital_hops, HOP_COLORS.length - 1)];
            fillAlpha = sys.capital_hops === 0 ? 0.34 : 0.21;
          }
        } else if (overlay === 'war') {
          if (sys.blockaded_days > 0) {
            fillTint = '#ef4444';
            fillAlpha = 0.28 + 0.08 * pulse;
          } else if (sys.is_contested_frontier) {
            fillTint = '#c084fc';
            fillAlpha = 0.20;
          } else if (sys.is_chokepoint) {
            fillTint = '#f59e0b';
            fillAlpha = 0.15;
          }
        }
        if (!fillTint) continue;
        const p = new Path2D();
        addCellToPath(p, sys.cell_poly);
        ctx.fillStyle = hexToRgba(fillTint, fillAlpha);
        ctx.fill(p);
      }
      ctx.restore();
    }

    for (const terr of data.territories) {
      const col = data.polityColors.get(terr.polity_id) || terr.color || '#d4a84f';
      const fillPath = empireFillPaths.get(terr.polity_id);
      const isPlayer = terr.polity_id === data.playerPolityId;

      const normalBorder = new Path2D();
      const rivalBorder = new Path2D();
      const warBorder = new Path2D();
      for (const e of terr.frontier_edges || []) {
        const [ax, ay] = worldToScreen(e.x1, e.y1);
        const [bx, by] = worldToScreen(e.x2, e.y2);
        normalBorder.moveTo(ax, ay);
        normalBorder.lineTo(bx, by);
        if (e.is_war_border) {
          warBorder.moveTo(ax, ay);
          warBorder.lineTo(bx, by);
        } else if (e.is_rival_border) {
          rivalBorder.moveTo(ax, ay);
          rivalBorder.lineTo(bx, by);
        }
      }

      if (fillPath) {
        ctx.save();
        const baseAlpha = overlay === 'polity' ? (isPlayer ? 0.24 : 0.20) : 0.08;
        ctx.fillStyle = hexToRgba(col, baseAlpha);
        ctx.fill(fillPath, 'nonzero');

        ctx.clip(fillPath, 'nonzero');
        ctx.lineCap = 'round';
        ctx.lineJoin = 'round';
        const glowMul = overlay === 'polity' ? 1.0 : 0.55;
        for (const [w, a] of [
          [16, 0.10 * glowMul],
          [8, 0.18 * glowMul],
          [3.5, 0.32 * glowMul],
        ]) {
          ctx.strokeStyle = hexToRgba(col, a);
          ctx.lineWidth = w;
          ctx.stroke(normalBorder);
        }
        ctx.restore();
      }

      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.strokeStyle = hexToRgba(col, overlay === 'polity' ? (isPlayer ? 0.96 : 0.88) : 0.55);
      ctx.lineWidth = overlay === 'polity' ? (isPlayer ? 2.2 : 1.8) : 1.3;
      ctx.stroke(normalBorder);

      ctx.strokeStyle = 'rgba(255, 245, 220, 0.45)';
      ctx.lineWidth = 1.0;
      ctx.stroke(rivalBorder);

      ctx.strokeStyle = `rgba(248, 113, 113, ${0.72 + 0.25 * pulse})`;
      ctx.lineWidth = 2.6;
      ctx.setLineDash([7, 5]);
      ctx.stroke(warBorder);
      ctx.setLineDash([]);
      ctx.restore();
    }

    ctx.save();
    for (const sys of data.systemsMap.values()) {
      if (!sys.occupied_by || sys.occupied_by === sys.owner_polity) continue;
      if (!Array.isArray(sys.cell_poly) || sys.cell_poly.length < 3) continue;
      const occCol = data.polityColors.get(sys.occupied_by) || '#ef4444';
      const cellPath = new Path2D();
      addCellToPath(cellPath, sys.cell_poly);

      let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
      for (const pt of sys.cell_poly) {
        const [px, py] = worldToScreen(pt[0], pt[1]);
        if (px < minX) minX = px;
        if (px > maxX) maxX = px;
        if (py < minY) minY = py;
        if (py > maxY) maxY = py;
      }

      ctx.save();
      ctx.clip(cellPath);
      ctx.strokeStyle = hexToRgba(occCol, 0.58);
      ctx.lineWidth = 2.2;
      const step = 10;
      const span = (maxY - minY) + (maxX - minX);
      ctx.beginPath();
      for (let d = -span; d <= span; d += step) {
        ctx.moveTo(minX + d, minY);
        ctx.lineTo(minX + d - (maxY - minY), maxY);
      }
      ctx.stroke();
      ctx.restore();
    }
    ctx.restore();
  }

  function drawHyperlanes() {
    if (!data) return;
    ctx.save();
    for (const [a, b] of data.edges) {
      const [ax, ay] = worldToScreen(a.x, a.y);
      const [bx, by] = worldToScreen(b.x, b.y);
      const frontierEdge = !isExplored(a) || !isExplored(b);
      const sameOwner = a.owner_polity && a.owner_polity === b.owner_polity;
      const isBorderChoke = a.is_chokepoint || b.is_chokepoint;
      const isBlockaded = a.blockaded_days > 0 || b.blockaded_days > 0;

      if (frontierEdge) {
        ctx.strokeStyle = 'rgba(147, 197, 253, 0.34)';
        ctx.lineWidth = 1.25;
        ctx.setLineDash([4, 5]);
      } else if (overlay === 'war' && isBlockaded) {
        ctx.strokeStyle = 'rgba(239, 68, 68, 0.78)';
        ctx.lineWidth = 2.1;
        ctx.setLineDash([6, 4]);
      } else if (overlay === 'war' && isBorderChoke) {
        ctx.strokeStyle = 'rgba(245, 158, 11, 0.58)';
        ctx.lineWidth = 1.75;
        ctx.setLineDash([]);
      } else if (sameOwner && overlay === 'polity') {
        const col = data.polityColors.get(a.owner_polity) || '#d4a84f';
        ctx.strokeStyle = hexToRgba(col, 0.52);
        ctx.lineWidth = 1.6;
        ctx.setLineDash([]);
      } else {
        ctx.strokeStyle = role === 'lord' ? 'rgba(212, 168, 79, 0.28)' : 'rgba(125, 211, 252, 0.26)';
        ctx.lineWidth = 1.2;
        ctx.setLineDash([]);
      }
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.lineTo(bx, by);
      ctx.stroke();
    }
    ctx.setLineDash([]);
    ctx.restore();
  }

  function drawSystemsAndCollectObstacles() {
    if (!data) return { obstacles: [] };
    const pulse = 0.5 + 0.5 * Math.sin(animPhase * 0.08);
    const obstacles = [];
    ctx.save();

    for (const sys of data.systemsMap.values()) {
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      if (sx < -60 || sx > viewW + 60 || sy < -60 || sy > viewH + 60) continue;

      // 1) Deep Unexplored Fog Star: faint unclickable dust pinpoint only (zero info leakage!)
      if (isUnexplored(sys)) {
        ctx.fillStyle = 'rgba(148, 163, 184, 0.16)';
        ctx.beginPath();
        ctx.arc(sx, sy, 2.3, 0, Math.PI * 2);
        ctx.fill();
        continue;
      }

      // 2) Frontier Sensor Star (1 hop away from explored space, unsurveyed -> clickable `?` beacon!)
      if (sys.visibility === 'sensor') {
        const r = Math.max(6.5, Math.min(11, 8.2 * Math.sqrt(cam.scale * 11)));
        const so = sys.survey_order || null;
        const ringR = r + 5.2;
        const padObs = so ? ringR + 7 : r + 8;
        obstacles.push({ x1: sx - padObs, y1: sy - padObs, x2: sx + padObs, y2: sy + padObs });

        if (so) {
          const frac = Math.max(0, Math.min(1, Number(so.progress_bp || 0) / 10000));
          const queued = Boolean(so.queued);

          // Base circular progress track
          ctx.strokeStyle = queued ? 'rgba(245, 158, 11, 0.28)' : 'rgba(56, 189, 248, 0.24)';
          ctx.lineWidth = 2.4;
          ctx.beginPath();
          ctx.arc(sx, sy, ringR, 0, Math.PI * 2);
          ctx.stroke();

          // Animated cyan-gold circular progress arc
          if (!queued || frac > 0) {
            const arcGrad = ctx.createLinearGradient(sx - ringR, sy - ringR, sx + ringR, sy + ringR);
            arcGrad.addColorStop(0, '#38bdf8');
            arcGrad.addColorStop(0.55, '#7dd3fc');
            arcGrad.addColorStop(1, '#f4d382');
            ctx.strokeStyle = arcGrad;
            ctx.lineWidth = 2.9;
            ctx.lineCap = 'round';
            ctx.beginPath();
            ctx.arc(sx, sy, ringR, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * Math.max(0.05, frac));
            ctx.stroke();
            ctx.lineCap = 'butt';
          }

          if (!queued) {
            // Orbiting radar sweep arc + pulsing survey probe dot
            const orbR = ringR + 4.2;
            const orbAng = animPhase * 0.055;
            ctx.strokeStyle = `rgba(56, 189, 248, ${0.26 + 0.24 * pulse})`;
            ctx.lineWidth = 1.6;
            ctx.beginPath();
            ctx.arc(sx, sy, orbR, orbAng - 0.75, orbAng);
            ctx.stroke();

            const px = sx + Math.cos(orbAng) * orbR;
            const py = sy + Math.sin(orbAng) * orbR;
            ctx.fillStyle = `rgba(56, 189, 248, ${0.32 + 0.36 * pulse})`;
            ctx.beginPath();
            ctx.arc(px, py, 4.3 + pulse * 1.6, 0, Math.PI * 2);
            ctx.fill();
            ctx.fillStyle = '#fef08a';
            ctx.beginPath();
            ctx.arc(px, py, 2.2, 0, Math.PI * 2);
            ctx.fill();
          } else {
            // Amber dashed clock ring + miniature clock marker when queued
            const clkR = ringR + 3.8;
            ctx.strokeStyle = `rgba(245, 158, 11, ${0.52 + 0.36 * pulse})`;
            ctx.lineWidth = 1.7;
            ctx.setLineDash([4, 3]);
            ctx.beginPath();
            ctx.arc(sx, sy, clkR, 0, Math.PI * 2);
            ctx.stroke();
            ctx.setLineDash([]);

            const cx = sx + clkR * 0.72;
            const cy = sy - clkR * 0.72;
            ctx.fillStyle = '#1e1307';
            ctx.strokeStyle = '#fbbf24';
            ctx.lineWidth = 1.2;
            ctx.beginPath();
            ctx.arc(cx, cy, 4.4, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
            ctx.beginPath();
            ctx.moveTo(cx, cy);
            ctx.lineTo(cx, cy - 2.3);
            ctx.moveTo(cx, cy);
            ctx.lineTo(cx + 2.0, cy + 0.9);
            ctx.stroke();
          }
        } else {
          ctx.strokeStyle = `rgba(125, 211, 252, ${0.42 + 0.35 * pulse})`;
          ctx.lineWidth = 1.6;
          ctx.setLineDash([3, 3]);
          ctx.beginPath();
          ctx.arc(sx, sy, r + 4.5, 0, Math.PI * 2);
          ctx.stroke();
          ctx.setLineDash([]);
        }

        ctx.fillStyle = 'rgba(15, 23, 42, 0.88)';
        ctx.beginPath();
        ctx.arc(sx, sy, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = sys.id === selectedId ? '#f6dc9b' : so ? (so.queued ? '#fbbf24' : '#7dd3fc') : 'rgba(147, 197, 253, 0.72)';
        ctx.lineWidth = sys.id === selectedId ? 2.2 : 1.4;
        ctx.stroke();

        ctx.fillStyle = so ? (so.queued ? '#fde68a' : '#e0f2fe') : '#bae6fd';
        ctx.font = `700 ${Math.round(r * 1.25)}px ui-monospace, monospace`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText('?', sx, sy + 0.5);

        if (sys.id === selectedId || sys.id === hoveredId) {
          ctx.strokeStyle = sys.id === selectedId ? '#f6dc9b' : 'rgba(255,255,255,0.65)';
          ctx.lineWidth = 1.8;
          ctx.beginPath();
          ctx.arc(sx, sy, (so ? ringR + 7 : r + 9), 0, Math.PI * 2);
          ctx.stroke();
        }
        continue;
      }

      // 3) Explored (`visible` or `surveyed`) Star System
      const vis = STAR_VISUALS[sys.star_class] || STAR_VISUALS.G;
      const r = Math.max(5.0, Math.min(12.0, vis.r * Math.sqrt(cam.scale * 11)));
      const ownerColor = sys.owner_polity ? data.polityColors.get(sys.owner_polity) || '#d4a84f' : '#64748b';
      const isCapital = sys.id === data.capitalSysId || Array.from(data.politiesMap.values()).some((p) => p.capital_system_id && p.capital_system_id === sys.id);
      const govModes = getSystemGovModes(sys);
      const govMarkers = getSystemGovMarkers(sys);
      const dimmedHistorical = sys.visibility === 'surveyed';

      obstacles.push({ x1: sx - r - 9, y1: sy - r - 9, x2: sx + r + 9, y2: sy + r + 9 });

      if (sys.is_chokepoint && (overlay === 'war' || overlay === 'polity')) {
        const d = r + 6.5;
        ctx.strokeStyle = overlay === 'war' ? '#fbbf24' : 'rgba(251, 191, 36, 0.52)';
        ctx.lineWidth = overlay === 'war' ? 1.9 : 1.15;
        ctx.beginPath();
        ctx.moveTo(sx, sy - d);
        ctx.lineTo(sx + d, sy);
        ctx.lineTo(sx, sy + d);
        ctx.lineTo(sx - d, sy);
        ctx.closePath();
        ctx.stroke();
      }
      if (sys.is_contested_frontier && overlay === 'war') {
        ctx.strokeStyle = 'rgba(192, 132, 252, 0.85)';
        ctx.lineWidth = 1.5;
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.arc(sx, sy, r + 10.5, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      if (sys.blockaded_days > 0) {
        ctx.strokeStyle = `rgba(239, 68, 68, ${0.45 + 0.45 * pulse})`;
        ctx.lineWidth = 2.4;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 8 + pulse * 5, 0, Math.PI * 2);
        ctx.stroke();
      }

      if (overlay === 'governance' && govModes.length > 0) {
        const step = (Math.PI * 2) / govModes.length;
        govModes.forEach((m, i) => {
          const gcol = GOV_COLORS[m]?.fill || '#94a3b8';
          ctx.strokeStyle = gcol;
          ctx.lineWidth = m === 'revolt' ? 3 : 2.3;
          ctx.beginPath();
          ctx.arc(sx, sy, r + 5.2 + (m === 'revolt' ? pulse * 3 : 0), i * step, (i + 1) * step - 0.08);
          ctx.stroke();
        });
      }

      if (overlay === 'distance' && sys.capital_hops != null) {
        ctx.strokeStyle = HOP_COLORS[Math.min(sys.capital_hops, HOP_COLORS.length - 1)];
        ctx.lineWidth = 2.1;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 5, 0, Math.PI * 2);
        ctx.stroke();
      }

      if (sys.owner_polity) {
        ctx.strokeStyle = ownerColor;
        ctx.lineWidth = isCapital ? 2.4 : 1.5;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 3.0, 0, Math.PI * 2);
        ctx.stroke();
      }
      if (sys.occupied_by) {
        const occCol = data.polityColors.get(sys.occupied_by) || '#ef4444';
        ctx.strokeStyle = occCol;
        ctx.lineWidth = 2.5;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.arc(sx, sy, r + 7, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
      } else if (sys.orbital_control_by && sys.orbital_control_by !== sys.owner_polity) {
        const orbCol = data.polityColors.get(sys.orbital_control_by) || '#fbbf24';
        ctx.strokeStyle = orbCol;
        ctx.lineWidth = 2.0;
        ctx.setLineDash([2, 4]);
        ctx.beginPath();
        ctx.arc(sx, sy, r + 7.5, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
      }

      ctx.globalAlpha = dimmedHistorical ? 0.78 : 1.0;
      const glow = ctx.createRadialGradient(sx, sy, 0.5, sx, sy, r * 2.15);
      glow.addColorStop(0, vis.core);
      glow.addColorStop(0.42, vis.glow);
      glow.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = glow;
      ctx.beginPath();
      ctx.arc(sx, sy, r * 2.15, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = vis.core;
      ctx.beginPath();
      ctx.arc(sx, sy, r * 0.65, 0, Math.PI * 2);
      ctx.fill();
      ctx.globalAlpha = 1.0;

      // Emerald Habitable Planet Orbit Indicator on uncolonized surveyed systems!
      if (sys.uncolonized_habitable_count > 0) {
        const hx = govMarkers.length > 0 ? sx - r - 3 : sx - r - 6;
        const hy = govMarkers.length > 0 ? sy - r - 8 : sy - r - 4;
        ctx.fillStyle = '#10b981';
        ctx.strokeStyle = '#d1fae5';
        ctx.lineWidth = 1.1;
        ctx.beginPath();
        ctx.arc(hx, hy, 4.2, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
      }

      // Feudal House Crest / Appointed Governor Seal markers on left flank (Direct Rule stays unmarked)
      if (govMarkers.length > 0) {
        const isFocusStar = sys.id === selectedId || sys.id === hoveredId;
        govMarkers.forEach((m, idx) => {
          const mx = sx - r - 12 - idx * 17;
          const my = sy - 1;
          obstacles.push({ x1: mx - 10, y1: my - 11, x2: mx + 10, y2: my + 11 });
          if (m.kind === 'house') {
            if (m.revolting) {
              ctx.strokeStyle = `rgba(239, 68, 68, ${0.52 + 0.45 * pulse})`;
              ctx.lineWidth = 2.0;
              ctx.beginPath();
              ctx.arc(mx, my, 10.5 + pulse * 1.8, 0, Math.PI * 2);
              ctx.stroke();
            } else if (m.defiant) {
              ctx.strokeStyle = 'rgba(245, 158, 11, 0.72)';
              ctx.lineWidth = 1.4;
              ctx.beginPath();
              ctx.arc(mx, my, 10.2, 0, Math.PI * 2);
              ctx.stroke();
            }
            const sprite = getHouseCrestCanvas(m.houseId, isFocusStar || m.defiant);
            const drawW = 19;
            const drawH = 21.7;
            if (sprite) {
              ctx.drawImage(sprite, mx - drawW / 2, my - drawH / 2, drawW, drawH);
            }
          } else if (m.kind === 'governor') {
            drawGovernorSeal(ctx, mx, my, 16.5, { danger: m.danger, pulse });
          }
        });
      }

      if (isCapital) {
        ctx.fillStyle = '#fef08a';
        ctx.font = 'bold 11px sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'alphabetic';
        ctx.fillText('★', sx, sy - r - 6);
      }

      if (sys.id === selectedId || sys.id === hoveredId) {
        const isSel = sys.id === selectedId;
        ctx.strokeStyle = isSel ? (role === 'lord' ? '#f6dc9b' : '#38bdf8') : 'rgba(255,255,255,0.62)';
        ctx.lineWidth = isSel ? 2.2 : 1.3;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 10, 0, Math.PI * 2);
        ctx.stroke();
      }
    }
    ctx.restore();
    return { obstacles };
  }

  function drawFleetsAndBattles(obstacles) {
    if (!data) return;
    const pulse = 0.5 + 0.5 * Math.sin(animPhase * 0.14);
    ctx.save();

    const bySys = new Map();
    for (const f of data.fleets) {
      if (!f.system_id || !data.systemsMap.has(f.system_id)) continue;
      const arr = bySys.get(f.system_id) || [];
      arr.push(f);
      bySys.set(f.system_id, arr);
    }

    for (const [sysId, list] of bySys.entries()) {
      const sys = data.systemsMap.get(sysId);
      if (isUnexplored(sys)) continue;
      const [sx, sy] = worldToScreen(sys.x, sys.y);

      list.forEach((fleet, idx) => {
        const col = data.polityColors.get(fleet.owner_polity) || '#38bdf8';

        if (Array.isArray(fleet.route) && fleet.route.length > 0) {
          ctx.strokeStyle = hexToRgba(col, 0.78);
          ctx.lineWidth = 1.9;
          ctx.setLineDash([5, 4]);
          ctx.beginPath();
          ctx.moveTo(sx, sy);
          for (const hopId of fleet.route) {
            const target = data.systemsMap.get(hopId);
            if (!target) continue;
            const [tx, ty] = worldToScreen(target.x, target.y);
            ctx.lineTo(tx, ty);
          }
          ctx.stroke();
          ctx.setLineDash([]);
        }

        const fx = sx + 15 + idx * 16;
        const fy = sy - 13;
        obstacles.push({ x1: fx - 9, y1: fy - 9, x2: fx + 20, y2: fy + 9 });

        ctx.fillStyle = '#090d16';
        ctx.strokeStyle = col;
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(fx, fy - 7);
        ctx.lineTo(fx + 7, fy + 5);
        ctx.lineTo(fx, fy + 2);
        ctx.lineTo(fx - 7, fy + 5);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        const shipCount = fleet.ship_ids?.length ?? fleet.ship_count ?? 0;
        if (shipCount > 0) {
          ctx.font = '700 9.5px ui-monospace, monospace';
          ctx.fillStyle = '#ffffff';
          ctx.textAlign = 'left';
          ctx.textBaseline = 'middle';
          ctx.fillText(String(shipCount), fx + 8, fy);
        }
      });
    }

    for (const battle of data.battles) {
      const sys = data.systemsMap.get(battle.system_id);
      if (!sys || isUnexplored(sys)) continue;
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      ctx.strokeStyle = `rgba(248, 113, 113, ${0.55 + 0.45 * pulse})`;
      ctx.lineWidth = 2.6;
      ctx.beginPath();
      ctx.arc(sx, sy, 16 + pulse * 10, 0, Math.PI * 2);
      ctx.stroke();

      ctx.fillStyle = '#fef2f2';
      ctx.font = 'bold 13px sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('⚔', sx, sy - 20);
    }

    ctx.restore();
  }

  /**
   * Unified Priority Label Placer:
   *  - Heartland Empire Banners (only for fog-visible contacted empires)
   *  - Explored System Names + Rust-Computed Resource Chips (`矿28 能29 粮24`)
   *  - Frontier `? 待勘探` badges
   *  - Strict AABB collision rejection (zero overlap!)
   */
  function drawUnifiedLabels(obstacles) {
    if (!data) return;
    const placed = [];

    function overlapArea(a, b) {
      const ox = Math.max(0, Math.min(a.x2, b.x2) - Math.max(a.x1, b.x1));
      const oy = Math.max(0, Math.min(a.y2, b.y2) - Math.max(a.y1, b.y1));
      return ox * oy;
    }

    function collidesAny(box, list) {
      for (const ob of list) {
        if (overlapArea(box, ob) > 0) return true;
      }
      return false;
    }

    ctx.save();

    // Priority 1: Sovereign Empire Name Banners
    if (overlay === 'polity' || overlay === 'war') {
      const fontSize = Math.max(12, Math.min(17, Math.round(140 * cam.scale)));
      ctx.font = `700 ${fontSize}px ${role === 'lord' ? '"Cinzel", "Noto Serif SC", Georgia, serif' : 'ui-monospace, monospace'}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';

      // Reserve star name + resource chip zones so empire banners never overlap star labels or chips
      const bannerObstacles = [...obstacles];
      for (const sys of data.systemsMap.values()) {
        if (isUnexplored(sys)) continue;
        const [sx, sy] = worldToScreen(sys.x, sys.y);
        const vis = STAR_VISUALS[sys.star_class] || STAR_VISUALS.G;
        const r = Math.max(5.0, Math.min(12.0, vis.r * Math.sqrt(cam.scale * 11)));
        const showChipRow = chipMode !== 'none';
        const halfW = isExplored(sys) && showChipRow ? 74 : sys.survey_order ? 50 : 38;
        const botH = isExplored(sys) && showChipRow ? 38 : sys.survey_order ? 34 : 18;
        bannerObstacles.push({ x1: sx - halfW, y1: sy - r - 4, x2: sx + halfW, y2: sy + r + botH });
      }

      const offsets = [
        [0, -44], [0, 56], [0, -72], [0, 82],
        [-88, -28], [88, -28], [-88, 36], [88, 36],
        [0, -104], [0, 108], [-112, 0], [112, 0],
      ];

      for (const terr of data.territories) {
        const polity = data.politiesMap.get(terr.polity_id);
        const name = polity?.name || terr.polity_id;
        const [bx, by] = worldToScreen(terr.label_x, terr.label_y);
        const tw = ctx.measureText(name).width;
        const padX = 10;
        const padY = Math.round(fontSize * 0.62);

        let bestX = bx;
        let bestY = by - 44;
        let bestScore = Infinity;

        for (const [dx, dy] of offsets) {
          const cx = Math.max(tw / 2 + 12, Math.min(viewW - tw / 2 - 12, bx + dx));
          const cy = Math.max(padY + 50, Math.min(viewH - padY - 38, by + dy));
          const box = { x1: cx - tw / 2 - padX, y1: cy - padY, x2: cx + tw / 2 + padX, y2: cy + padY };
          let score = (dx * dx + dy * dy) * 0.012;
          for (const ob of bannerObstacles) score += overlapArea(box, ob) * 60;
          for (const pl of placed) score += overlapArea(box, pl) * 180;
          if (score < bestScore) {
            bestScore = score;
            bestX = cx;
            bestY = cy;
          }
        }

        const box = { x1: bestX - tw / 2 - padX, y1: bestY - padY, x2: bestX + tw / 2 + padX, y2: bestY + padY };
        placed.push(box);

        const col = data.polityColors.get(terr.polity_id) || terr.color || '#edcb83';
        ctx.fillStyle = 'rgba(10, 7, 16, 0.86)';
        ctx.fillRect(box.x1, box.y1, box.x2 - box.x1, box.y2 - box.y1);
        ctx.strokeStyle = hexToRgba(col, 0.72);
        ctx.lineWidth = 1.25;
        ctx.strokeRect(box.x1 + 0.5, box.y1 + 0.5, box.x2 - box.x1 - 1, box.y2 - box.y1 - 1);
        ctx.fillStyle = hexToRgba(col, 0.99);
        ctx.fillText(name, bestX, bestY);
      }
    }

    // Priority 2: Explored System Names + Resource Chips + Sensor Frontier Labels
    const sortedSystems = Array.from(data.systemsMap.values())
      .filter((s) => !isUnexplored(s))
      .sort((a, b) => {
        const score = (s) => {
          if (s.id === selectedId || s.id === hoveredId) return 0;
          if (s.id === data.capitalSysId) return 1;
          if (s.survey_order) return 2;
          if (s.owner_polity === data.playerPolityId) return 2;
          if (isExplored(s) && s.uncolonized_habitable_count > 0) return 3;
          if (isExplored(s)) return 4;
          return 5; // sensor frontier
        };
        return score(a) - score(b);
      });

    for (const sys of sortedSystems) {
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      if (sx < -40 || sx > viewW + 40 || sy < -30 || sy > viewH + 30) continue;

      const isFocus = sys.id === selectedId || sys.id === hoveredId || sys.id === data.capitalSysId;
      const isSurveying = Boolean(sys.survey_order);
      if (!isFocus && !isSurveying && cam.scale < 0.048) continue;

      const vis = STAR_VISUALS[sys.star_class] || STAR_VISUALS.G;
      const r = Math.max(5.0, Math.min(12.0, vis.r * Math.sqrt(cam.scale * 11)));
      const isSensor = sys.visibility === 'sensor';
      const name = isSensor ? (sys.owner_polity ? sys.name : '待勘探') : (sys.name || sys.id);

      // Build compact icon+number chips directly from authoritative Rust SeatView fields (ZERO JS calculation!)
      const resChips = [];
      if (chipMode === 'imperial' && isExplored(sys)) {
        if (sys.monthly_tax != null) {
          const st = getImperialMetricSpec('tax');
          resChips.push({
            drawKind: 'imperial',
            key: 'tax',
            valueText: fmtCompactChipValue(sys.monthly_tax, true),
            color: st.color,
            textColor: st.textColor,
            rich: false,
          });
        }
        const popPersons = Number(sys.total_population_persons || 0);
        if (popPersons > 0) {
          const st = getImperialMetricSpec('pop');
          resChips.push({
            drawKind: 'imperial',
            key: 'pop',
            valueText: fmtCompactChipValue(popPersons, false),
            color: st.color,
            textColor: st.textColor,
            rich: false,
          });
        }
        const milPersons = sys.military_persons != null ? Number(sys.military_persons) : 0;
        if (milPersons > 0) {
          const st = getImperialMetricSpec('troops');
          resChips.push({
            drawKind: 'imperial',
            key: 'troops',
            valueText: fmtCompactChipValue(milPersons, false),
            color: st.color,
            textColor: st.textColor,
            rich: false,
          });
        }
        const shipCount = Number(sys.stationed_ship_count || 0);
        if (shipCount > 0) {
          const st = getImperialMetricSpec('ships');
          resChips.push({
            drawKind: 'imperial',
            key: 'ships',
            valueText: fmtCompactChipValue(shipCount, false),
            color: st.color,
            textColor: st.textColor,
            rich: false,
          });
        }
      } else if (chipMode === 'resources' && isExplored(sys) && Array.isArray(sys.resource_summary)) {
        for (const rm of sortResourcesForDisplay(sys.resource_summary).slice(0, 4)) {
          const st = getResourceSpec(rm.resource_id);
          resChips.push({
            drawKind: 'resource',
            key: rm.resource_id,
            valueText: String(Math.round(Number(rm.total_capacity || 0))),
            color: st.color,
            textColor: st.textColor,
            rich: Number(rm.max_richness_bp || 10000) >= 12000,
          });
        }
      }

      let subBadge = null;
      let subColor = '#cbd5e1';
      if (isSensor && sys.survey_order) {
        const so = sys.survey_order;
        const pct = Math.max(0, Math.min(100, Math.round(Number(so.progress_bp || 0) / 100)));
        if (so.queued) {
          subBadge = '🔭 排队中';
          subColor = '#fbbf24';
        } else {
          subBadge = so.eta_days != null ? `🔭 ${pct}% · ${so.eta_days}日` : `🔭 ${pct}%`;
          subColor = '#7dd3fc';
        }
      } else if (overlay === 'distance' && sys.capital_hops != null) {
        const effPct = sys.direct_rule_eff_bp != null ? Math.round(sys.direct_rule_eff_bp / 100) : 100;
        const lyTxt = sys.distance_from_capital_mly != null ? `${(Number(sys.distance_from_capital_mly) / 1000).toFixed(1)}ly` : `d${sys.capital_hops}`;
        const commTxt = sys.comm_delay_days != null ? `·讯${sys.comm_delay_days}日` : '';
        subBadge = `${lyTxt}${commTxt} · ${effPct}%`;
        subColor = HOP_COLORS[Math.min(sys.capital_hops, HOP_COLORS.length - 1)];
      } else if (overlay === 'governance' && isExplored(sys)) {
        const modes = getSystemGovModes(sys);
        if (modes.length > 0) {
          subBadge = govModeLabel(modes[0]);
          subColor = GOV_COLORS[modes[0]]?.fill || '#cbd5e1';
        }
      }

      ctx.font = '600 11px "Inter", "PingFang SC", sans-serif';
      const nameW = ctx.measureText(name).width;
      const lineH = 13;

      ctx.font = '700 9.5px ui-monospace, monospace';
      const subW = subBadge ? ctx.measureText(subBadge).width + 10 : 0;

      // Measure resource icon+value strip width
      const chipIconSize = 10.5;
      const chipH = 14.5;
      const chipGap = 3;
      const chipPadL = 3.5;
      const chipIconGap = 2.5;
      const chipPadR = 4;
      ctx.font = '700 9.8px ui-monospace, monospace';
      let resStripW = 0;
      const chipWidths = [];
      if (resChips.length > 0) {
        for (const ch of resChips) {
          const numW = ctx.measureText(ch.valueText).width;
          const w = chipPadL + chipIconSize + chipIconGap + numW + chipPadR;
          chipWidths.push(w);
          resStripW += w + chipGap;
        }
        resStripW -= chipGap;
      }

      const hasResRow = resChips.length > 0 && (overlay === 'polity' || overlay === 'war' || isFocus);
      const badgeH = (subBadge ? 13 : 0) + (hasResRow ? chipH + 2 : 0);
      const totalW = Math.max(nameW + 6, subW, hasResRow ? resStripW + 4 : 0);
      const totalH = lineH + badgeH;

      const labelY = sy + (isSensor && sys.survey_order ? r + 11 : r + 6);
      const box = {
        x1: sx - totalW / 2 - 2,
        y1: labelY - 1,
        x2: sx + totalW / 2 + 2,
        y2: labelY + totalH + 1,
      };

      let drawResRow = hasResRow;
      if (!isFocus && !isSurveying && collidesAny(box, placed)) {
        const compactBox = { x1: sx - nameW / 2 - 2, y1: labelY - 1, x2: sx + nameW / 2 + 2, y2: labelY + lineH };
        if (collidesAny(compactBox, placed)) continue;
        subBadge = null;
        drawResRow = false;
        placed.push(compactBox);
      } else {
        placed.push(box);
      }

      ctx.font = '600 11px "Inter", "PingFang SC", sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillStyle = 'rgba(6, 5, 11, 0.85)';
      ctx.fillText(name, sx + 1, labelY + 1);
      ctx.fillStyle = isSensor ? '#93c5fd' : isFocus ? '#ffffff' : 'rgba(235, 240, 248, 0.92)';
      ctx.fillText(name, sx, labelY);

      let cursorY = labelY + lineH + 1;
      if (subBadge) {
        ctx.font = '700 9.5px ui-monospace, monospace';
        const bw = ctx.measureText(subBadge).width + 8;
        ctx.fillStyle = 'rgba(8, 7, 15, 0.88)';
        ctx.fillRect(sx - bw / 2, cursorY, bw, 12);
        ctx.strokeStyle = hexToRgba(subColor, 0.65);
        ctx.lineWidth = 0.8;
        ctx.strokeRect(sx - bw / 2 + 0.4, cursorY + 0.4, bw - 0.8, 11.2);
        ctx.fillStyle = subColor;
        ctx.fillText(subBadge, sx, cursorY + 1.5);
        cursorY += 13;
      }

      if (drawResRow && resChips.length > 0) {
        ctx.font = '700 9.8px ui-monospace, monospace';
        let rx = sx - resStripW / 2;
        for (let i = 0; i < resChips.length; i++) {
          const ch = resChips[i];
          const cw = chipWidths[i];
          traceRoundRect(ctx, rx, cursorY, cw, chipH, 3.5);
          ctx.fillStyle = 'rgba(7, 9, 18, 0.88)';
          ctx.fill();
          if (ch.rich) {
            ctx.fillStyle = hexToRgba(ch.color, 0.14);
            ctx.fill();
          }
          traceRoundRect(ctx, rx + 0.4, cursorY + 0.4, cw - 0.8, chipH - 0.8, 3.2);
          ctx.strokeStyle = hexToRgba(ch.color, ch.rich ? 0.88 : 0.48);
          ctx.lineWidth = ch.rich ? 1.1 : 0.8;
          ctx.stroke();

          if (ch.drawKind === 'imperial') {
            drawImperialMetricIcon(ctx, ch.key, rx + chipPadL, cursorY + (chipH - chipIconSize) / 2, chipIconSize);
          } else {
            drawResourceIcon(ctx, ch.key, rx + chipPadL, cursorY + (chipH - chipIconSize) / 2, chipIconSize);
          }

          ctx.fillStyle = ch.textColor;
          ctx.textAlign = 'left';
          ctx.textBaseline = 'middle';
          ctx.fillText(ch.valueText, rx + chipPadL + chipIconSize + chipIconGap, cursorY + chipH / 2 + 0.5);
          rx += cw + chipGap;
        }
      }
    }

    ctx.restore();
  }

  function drawPhaseOverlays() {
    if (!data) return;
    const pulse = 0.5 + 0.5 * Math.sin(animPhase * 0.14);
    ctx.save();

    // 1. Active RegionalShipyard orbital dock badges (teal hexagonal ring)
    if (data.regionalYardSystems && data.regionalYardSystems.size > 0) {
      for (const [sysId, cnt] of data.regionalYardSystems.entries()) {
        const sys = data.systemsMap.get(sysId);
        if (!sys || isUnexplored(sys)) continue;
        const [sx, sy] = worldToScreen(sys.x, sys.y);
        if (sx < -40 || sx > viewW + 40 || sy < -40 || sy > viewH + 40) continue;
        const r = Math.max(9, Math.min(18, 125 * cam.scale));
        ctx.strokeStyle = 'rgba(45, 212, 191, 0.78)';
        ctx.lineWidth = 1.4;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.arc(sx, sy, r + 4, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
        if (cnt > 1 && cam.scale >= 0.06) {
          ctx.fillStyle = '#5eead4';
          ctx.font = '700 9.5px "JetBrains Mono", monospace';
          ctx.textAlign = 'left';
          ctx.fillText(`⚓×${cnt}`, sx + r + 5, sy - r + 2);
        }
      }
    }

    // 2. Active BlindBox deep-space anomaly pulses (amber radar diamond)
    if (Array.isArray(data.blindBoxAnomalies) && data.blindBoxAnomalies.length > 0) {
      for (const an of data.blindBoxAnomalies) {
        const sys = data.systemsMap.get(an.system_id || an.to_system_id || an.from_system_id);
        if (!sys) continue;
        const [sx, sy] = worldToScreen(sys.x, sys.y);
        if (sx < -40 || sx > viewW + 40 || sy < -40 || sy > viewH + 40) continue;
        const rad = 11 + pulse * 6;
        ctx.strokeStyle = `rgba(251, 191, 36, ${(0.45 + 0.45 * pulse).toFixed(2)})`;
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(sx, sy - rad);
        ctx.lineTo(sx + rad, sy);
        ctx.lineTo(sx, sy + rad);
        ctx.lineTo(sx - rad, sy);
        ctx.closePath();
        ctx.stroke();
      }
    }

    // 3. Deep-Space Void Bio-Swarm hives & tremor breaches (pulsing crimson rings)
    if (data.voidSwarmActive && Array.isArray(data.voidSwarmNodes)) {
      for (const node of data.voidSwarmNodes) {
        const sys = data.systemsMap.get(node.system_id);
        if (!sys) continue;
        const [sx, sy] = worldToScreen(sys.x, sys.y);
        if (sx < -60 || sx > viewW + 60 || sy < -60 || sy > viewH + 60) continue;
        const isHive = Boolean(node.is_active_hive);
        const outerR = (isHive ? 18 : 14) + pulse * (isHive ? 12 : 8);
        ctx.strokeStyle = isHive
          ? `rgba(225, 29, 72, ${(0.55 + 0.4 * pulse).toFixed(2)})`
          : `rgba(245, 158, 11, ${(0.45 + 0.4 * pulse).toFixed(2)})`;
        ctx.lineWidth = isHive ? 2.4 : 1.7;
        ctx.beginPath();
        ctx.arc(sx, sy, outerR, 0, Math.PI * 2);
        ctx.stroke();
        ctx.fillStyle = isHive ? 'rgba(190, 18, 60, 0.22)' : 'rgba(217, 119, 6, 0.16)';
        ctx.beginPath();
        ctx.arc(sx, sy, outerR * 0.72, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = isHive ? '#fda4af' : '#fde68a';
        ctx.font = '700 11px "Inter", sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(isHive ? '☣' : '📡', sx, sy - outerR - 3);
      }
    }

    ctx.restore();
  }

  function draw() {
    if (destroyed) return;
    ctx.save();
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawBackdrop();
    if (!data || data.systemsMap.size === 0) {
      ctx.fillStyle = 'rgba(200, 212, 228, 0.72)';
      ctx.font = '600 14px "Inter", "PingFang SC", sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText('正在同步程序化星图疆域...', viewW / 2, viewH / 2);
      ctx.restore();
      return;
    }
    drawFogOfWarGlow();
    drawSovereignTerritories();
    drawHyperlanes();
    const { obstacles } = drawSystemsAndCollectObstacles();
    drawFleetsAndBattles(obstacles);
    drawPhaseOverlays();
    drawUnifiedLabels(obstacles);
    ctx.restore();
  }

  function hasActiveAnimation() {
    if (!data) return false;
    if (data.battles.length > 0) return true;
    if (data.voidSwarmActive || (data.blindBoxAnomalies && data.blindBoxAnomalies.length > 0)) {
      return true;
    }
    for (const sys of data.systemsMap.values()) {
      if (sys.blockaded_days > 0 || sys.visibility === 'sensor' || sys.survey_order) return true;
    }
    for (const terr of data.territories) {
      if ((terr.frontier_edges || []).some((e) => e.is_war_border)) return true;
    }
    for (const rec of data.govPlanetsMap.values()) {
      if (parseGovMode(rec.governance) === 'revolt') return true;
    }
    return false;
  }

  function ensureAnimLoop() {
    if (destroyed) return;
    if (hasActiveAnimation() && !rafId) {
      const step = () => {
        if (destroyed || !hasActiveAnimation()) {
          rafId = 0;
          return;
        }
        animPhase += 1;
        draw();
        rafId = requestAnimationFrame(step);
      };
      rafId = requestAnimationFrame(step);
    }
  }

  function getCanvasPos(ev) {
    const rect = canvasEl.getBoundingClientRect();
    return [ev.clientX - rect.left, ev.clientY - rect.top];
  }

  function onPointerDown(ev) {
    if (ev.button !== 0) return;
    dragging = true;
    dragMoved = false;
    const [sx, sy] = getCanvasPos(ev);
    dragStartX = sx;
    dragStartY = sy;
    camStartTx = cam.tx;
    camStartTy = cam.ty;
    canvasEl.setPointerCapture?.(ev.pointerId);
  }

  function onPointerMove(ev) {
    const [sx, sy] = getCanvasPos(ev);
    if (dragging) {
      const dx = sx - dragStartX;
      const dy = sy - dragStartY;
      if (Math.abs(dx) > 4 || Math.abs(dy) > 4) dragMoved = true;
      cam.tx = camStartTx + dx;
      cam.ty = camStartTy + dy;
      if (tooltipEl) tooltipEl.style.display = 'none';
      draw();
      return;
    }
    const hit = hitTest(sx, sy);
    const nextHover = hit ? hit.id : null;
    if (nextHover !== hoveredId) {
      hoveredId = nextHover;
      canvasEl.style.cursor = hit ? 'pointer' : 'grab';
      draw();
    }
    updateTooltip(hit, sx, sy);
  }

  function onPointerUp(ev) {
    if (!dragging) return;
    dragging = false;
    canvasEl.releasePointerCapture?.(ev.pointerId);
    if (!dragMoved) {
      const [sx, sy] = getCanvasPos(ev);
      const hit = hitTest(sx, sy);
      if (hit) {
        selectedId = hit.id;
        draw();
        onSelectSystem(hit);
      }
    }
  }

  function onPointerLeave() {
    dragging = false;
    hoveredId = null;
    if (tooltipEl) tooltipEl.style.display = 'none';
    draw();
  }

  function onWheel(ev) {
    ev.preventDefault();
    const [sx, sy] = getCanvasPos(ev);
    const factor = ev.deltaY < 0 ? 1.15 : 1 / 1.15;
    zoomAt(factor, sx, sy);
  }

  function onDblClick(ev) {
    const [sx, sy] = getCanvasPos(ev);
    const hit = hitTest(sx, sy);
    if (hit) {
      focusSystem(hit.id);
      onSelectSystem(hit);
    } else {
      fitToScreen();
    }
  }

  canvasEl.addEventListener('pointerdown', onPointerDown);
  canvasEl.addEventListener('pointermove', onPointerMove);
  canvasEl.addEventListener('pointerup', onPointerUp);
  canvasEl.addEventListener('pointerleave', onPointerLeave);
  canvasEl.addEventListener('wheel', onWheel, { passive: false });
  canvasEl.addEventListener('dblclick', onDblClick);

  const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => resizeCanvas()) : null;
  if (ro) ro.observe(canvasEl);
  resizeCanvas();

  return {
    update(view) {
      if (destroyed) return;
      data = extractNormalized(view);
      if (data.seed !== lastSeed) {
        lastSeed = data.seed;
        starDust = makeStarDust(data.seed, data.spiralArms, data.spiralBaseAngle, data.spiralTwist);
      }
      if (!hasFitted && data.systemsMap.size > 0) {
        focusKnownFrontier();
      } else {
        draw();
      }
      ensureAnimLoop();
    },
    setOverlay(mode) {
      if (['polity', 'governance', 'distance', 'war'].includes(mode)) {
        overlay = mode;
        draw();
      }
    },
    setChipMode(mode) {
      if (['imperial', 'resources', 'none'].includes(mode)) {
        chipMode = mode;
        draw();
      }
    },
    setShowResources(flag) {
      chipMode = flag ? (role === 'lord' ? 'imperial' : 'resources') : 'none';
      draw();
    },
    getOverlay() {
      return overlay;
    },
    setSelected(id) {
      selectedId = id;
      draw();
    },
    focusSystem,
    focusKnownFrontier,
    fitToScreen,
    zoomBy(factor) {
      zoomAt(factor, viewW / 2, viewH / 2);
    },
    destroy() {
      destroyed = true;
      if (rafId) cancelAnimationFrame(rafId);
      ro?.disconnect();
      canvasEl.removeEventListener('pointerdown', onPointerDown);
      canvasEl.removeEventListener('pointermove', onPointerMove);
      canvasEl.removeEventListener('pointerup', onPointerUp);
      canvasEl.removeEventListener('pointerleave', onPointerLeave);
      canvasEl.removeEventListener('wheel', onWheel);
      canvasEl.removeEventListener('dblclick', onDblClick);
      if (ownedTooltip && tooltipEl?.parentElement) {
        tooltipEl.parentElement.removeChild(tooltipEl);
      }
    },
  };
}

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
