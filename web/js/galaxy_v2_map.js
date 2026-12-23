/**
 * StarCompany V2 · Interactive Procedural Star Map (HTML5 Canvas, HiDPI)
 * ---------------------------------------------------------------------
 * Exports:
 *   createGalaxyV2Map(canvasEl, { role, onSelectSystem, tooltipEl })
 *     -> { update(view), setOverlay(mode), focusSystem(id), fitToScreen(),
 *          zoomBy(factor), setSelected(id), getOverlay(), destroy() }
 *
 * Overlays:
 *   - "polity"     : Empire colored territories (soft Voronoi-like radial glow + borders + capitals)
 *   - "governance" : DirectRule gold / FeudalFief purple / AppointedGov cyan / Vacancy amber / Revolt red
 *   - "distance"   : BFS hop rings from player capital with Direct-Rule tax-decay efficiency %
 *   - "war"        : Chokepoint diamonds, contested frontier treasures, blockade red pulses,
 *                    fleet tokens with route vectors & active battle clash markers
 */

const WORLD_W = 12000;
const WORLD_H = 8000;

const STAR_VISUALS = {
  G: { core: '#fef9c3', glow: '#f59e0b', r: 8.5, label: 'G 型黄矮星' },
  K: { core: '#ffedd5', glow: '#ea580c', r: 8.0, label: 'K 型橙矮星' },
  A: { core: '#ffffff', glow: '#38bdf8', r: 9.0, label: 'A 型蓝白主序星' },
  B: { core: '#e0f2fe', glow: '#0ea5e9', r: 10.0, label: 'B 型高能蓝巨星' },
  M: { core: '#fee2e2', glow: '#dc2626', r: 7.5, label: 'M 型红矮星' },
  neutron: { core: '#ffffff', glow: '#22d3ee', r: 7.2, label: '脉冲中子星' },
  binary: { core: '#fef08a', glow: '#38bdf8', r: 8.8, label: '双星系统' },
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

function makeStarDust(seedStr, count = 240) {
  let x = hashSeed(seedStr);
  const rand = () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return (x >>> 0) / 4294967296;
  };
  const stars = [];
  for (let i = 0; i < count; i++) {
    stars.push({
      x: rand() * WORLD_W,
      y: rand() * WORLD_H,
      r: 0.6 + rand() * 1.4,
      a: 0.14 + rand() * 0.42,
      warm: rand() > 0.55,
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

function directRuleEffPct(d) {
  const bp = Math.max(2500, 10000 - 900 * d - 100 * d * d);
  return Math.round(bp / 100);
}

function parseGovMode(gov) {
  if (!gov) return null;
  if (typeof gov === 'string') return gov;
  if (typeof gov === 'object' && gov.mode) return gov.mode;
  return null;
}

function computeCapitalHops(systemsMap, capitalSysId) {
  const hops = new Map();
  if (!capitalSysId || !systemsMap.has(capitalSysId)) return hops;
  const q = [capitalSysId];
  hops.set(capitalSysId, 0);
  let head = 0;
  while (head < q.length) {
    const cur = q[head++];
    const d = hops.get(cur);
    const node = systemsMap.get(cur);
    if (!node) continue;
    for (const nb of node.neighbors || []) {
      if (!hops.has(nb) && systemsMap.has(nb)) {
        hops.set(nb, d + 1);
        q.push(nb);
      }
    }
  }
  return hops;
}

function extractNormalized(view) {
  const galaxy = view?.galaxy || {};
  const systemsMap = toMap(galaxy.systems || view?.systems, 'id');
  const planetsMap = toMap(galaxy.planets || view?.planets, 'id');
  const depositsMap = toMap(galaxy.deposits || view?.deposits, 'id');

  // SeatView nests `planets` inside each `ViewSystem` and `deposits` inside each `ViewPlanet`.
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

  // Identify player polity id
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

  // Gather fleets from SeatView (`view.military.fleets`) + fallback sources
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

  const capitalSysId =
    myPolity?.capital_system_id ||
    view?.corp?.hq_system_id ||
    view?.my_corp?.hq_system_id ||
    null;

  const hopsMap = computeCapitalHops(systemsMap, capitalSysId);

  // Deduplicate hyperlanes
  const edges = [];
  const seenEdges = new Set();
  for (const sys of systemsMap.values()) {
    for (const nbId of sys.neighbors || []) {
      const nb = systemsMap.get(nbId);
      if (!nb) continue;
      const key = sys.id < nbId ? `${sys.id}|${nbId}` : `${nbId}|${sys.id}`;
      if (seenEdges.has(key)) continue;
      seenEdges.add(key);
      edges.push([sys, nb]);
    }
  }

  // Polity color fallback palette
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

  return {
    seed: view?.map_seed || galaxy?.report?.map_seed || 'starcompany_v2',
    systemsMap,
    planetsMap,
    depositsMap,
    politiesMap,
    govPlanetsMap,
    govHousesMap,
    myPolity,
    playerPolityId,
    capitalSysId,
    hopsMap,
    fleets,
    battles,
    edges,
    polityColors,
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
  let selectedId = null;
  let hoveredId = null;
  let hasFitted = false;
  let animPhase = 0;
  let rafId = 0;
  let destroyed = false;

  // Camera transform: screenX = worldX * scale + tx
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

  function screenToWorld(sx, sy) {
    return [(sx - cam.tx) / cam.scale, (sy - cam.ty) / cam.scale];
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
      fitToScreen();
    } else {
      draw();
    }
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
    const padX = Math.max(900, (maxX - minX) * 0.14);
    const padY = Math.max(700, (maxY - minY) * 0.16);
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
    if (!s) return;
    selectedId = s.id;
    cam.scale = Math.max(cam.scale, 0.12);
    cam.tx = viewW / 2 - s.x * cam.scale;
    cam.ty = viewH / 2 - s.y * cam.scale;
    draw();
  }

  function getSystemGovMode(sys) {
    if (!data || !sys) return null;
    for (const pid of sys.planet_ids || []) {
      const rec = data.govPlanetsMap.get(pid);
      if (rec) {
        const mode = rec.mode || parseGovMode(rec.governance);
        if (mode) return { mode, rec };
      }
      const pl = data.planetsMap.get(pid);
      if (pl?.governance_mode) {
        return { mode: pl.governance_mode, rec: null };
      }
    }
    return null;
  }

  function hitTest(sx, sy) {
    if (!data) return null;
    let best = null;
    let bestDistSq = 24 * 24;
    for (const sys of data.systemsMap.values()) {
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
    if (!sys || !data) {
      tooltipEl.style.display = 'none';
      return;
    }
    const owner = sys.owner_polity ? data.politiesMap.get(sys.owner_polity) : null;
    const occ = sys.occupied_by ? data.politiesMap.get(sys.occupied_by) : null;
    const hop = data.hopsMap.get(sys.id);
    const planets = (sys.planet_ids || []).map((pid) => data.planetsMap.get(pid)).filter(Boolean);
    const govInfo = getSystemGovMode(sys);
    const sysFleets = data.fleets.filter((f) => f.system_id === sys.id);

    const tags = [];
    if (sys.is_chokepoint) tags.push('<span class="v2-pill v2-pill-gold">◆ 战略咽喉</span>');
    if (sys.is_contested_frontier) tags.push('<span class="v2-pill v2-pill-purple">✦ 富矿争夺带</span>');
    if (sys.blockaded_days > 0) tags.push(`<span class="v2-pill v2-pill-danger">⛔ 封锁 ${sys.blockaded_days}日</span>`);

    tooltipEl.innerHTML = `
      <div class="v2-between" style="margin-bottom:5px">
        <strong style="font-size:13.5px;color:${role === 'lord' ? '#f6dc9b' : '#7dd3fc'}">${escapeHtml(sys.name || sys.id)}</strong>
        <span class="v2-mono v2-muted" style="font-size:11px">${escapeHtml(sys.star_class || 'G')}型</span>
      </div>
      <div style="font-size:11.5px;color:#cbd5e1;display:flex;flex-direction:column;gap:3px">
        <div>归属：<strong>${escapeHtml(owner?.name || (sys.owner_polity ? sys.owner_polity : '中立无主'))}</strong>${occ ? ` <span class="v2-danger">(被 ${escapeHtml(occ.name || sys.occupied_by)} 占领)</span>` : ''}</div>
        ${hop != null ? `<div>距首都：<strong>${hop} 跳</strong> · 直辖效率 ${directRuleEffPct(hop)}%</div>` : ''}
        ${govInfo ? `<div>治理：<strong>${GOV_COLORS[govInfo.mode]?.label || govInfo.mode}</strong></div>` : ''}
        <div>行星：${planets.length} 颗 · 星堡耐久：<span class="v2-mono">${sys.starbase_hp ?? 0}/${sys.starbase_max_hp ?? 0}</span></div>
        ${sysFleets.length ? `<div>在场舰队：<strong>${sysFleets.length} 支</strong> (${sysFleets.reduce((s, f) => s + (f.ship_ids?.length || 0), 0)} 艘)</div>` : ''}
      </div>
      ${tags.length ? `<div class="v2-row" style="margin-top:6px;gap:4px">${tags.join('')}</div>` : ''}
    `;

    tooltipEl.style.display = 'block';
    const pad = 14;
    const left = sx + pad + 240 > viewW ? Math.max(8, sx - 250) : sx + pad;
    const top = sy + pad + 150 > viewH ? Math.max(8, sy - 140) : sy + pad;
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
      grad.addColorStop(0, '#181026');
      grad.addColorStop(0.55, '#0e0917');
      grad.addColorStop(1, '#07040c');
    } else {
      grad.addColorStop(0, '#0c1928');
      grad.addColorStop(0.55, '#070f19');
      grad.addColorStop(1, '#04080e');
    }
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, viewW, viewH);

    // Subtle astrolabe rings (Lord) or tactical engineering grid (Corp)
    ctx.save();
    if (role === 'lord') {
      const [cx, cy] = worldToScreen(WORLD_W / 2, WORLD_H / 2);
      ctx.strokeStyle = 'rgba(212, 168, 79, 0.08)';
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
        ctx.strokeStyle = 'rgba(56, 189, 248, 0.06)';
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

    // Background starfield dust
    for (const st of starDust) {
      const [sx, sy] = worldToScreen(st.x, st.y);
      if (sx < -4 || sx > viewW + 4 || sy < -4 || sy > viewH + 4) continue;
      ctx.fillStyle = st.warm
        ? `rgba(253, 230, 178, ${st.a})`
        : `rgba(186, 230, 253, ${st.a})`;
      ctx.beginPath();
      ctx.arc(sx, sy, st.r, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  function drawTerritoryGlows() {
    if (!data) return;
    ctx.save();
    for (const sys of data.systemsMap.values()) {
      let tint = null;
      let alpha = 0.22;
      if (overlay === 'polity') {
        if (sys.owner_polity) {
          tint = data.polityColors.get(sys.owner_polity) || '#d4a84f';
          alpha = 0.24;
        }
      } else if (overlay === 'governance') {
        const gov = getSystemGovMode(sys);
        if (gov) {
          tint = GOV_COLORS[gov.mode]?.fill || '#94a3b8';
          alpha = gov.mode === 'revolt' ? 0.34 : 0.26;
        } else if (sys.owner_polity) {
          tint = '#475569';
          alpha = 0.14;
        }
      } else if (overlay === 'distance') {
        const d = data.hopsMap.get(sys.id);
        if (d != null) {
          tint = HOP_COLORS[Math.min(d, HOP_COLORS.length - 1)];
          alpha = d === 0 ? 0.34 : 0.20;
        }
      } else if (overlay === 'war') {
        if (sys.blockaded_days > 0) {
          tint = '#ef4444';
          alpha = 0.30;
        } else if (sys.is_contested_frontier) {
          tint = '#c084fc';
          alpha = 0.24;
        } else if (sys.is_chokepoint) {
          tint = '#f59e0b';
          alpha = 0.22;
        } else if (sys.owner_polity) {
          tint = data.polityColors.get(sys.owner_polity) || '#64748b';
          alpha = 0.12;
        }
      }
      if (!tint) continue;
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      const radius = Math.max(26, 980 * cam.scale);
      const g = ctx.createRadialGradient(sx, sy, radius * 0.08, sx, sy, radius);
      g.addColorStop(0, hexToRgba(tint, alpha));
      g.addColorStop(0.55, hexToRgba(tint, alpha * 0.45));
      g.addColorStop(1, hexToRgba(tint, 0));
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(sx, sy, radius, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  function drawHyperlanes() {
    if (!data) return;
    ctx.save();
    for (const [a, b] of data.edges) {
      const [ax, ay] = worldToScreen(a.x, a.y);
      const [bx, by] = worldToScreen(b.x, b.y);
      const sameOwner = a.owner_polity && a.owner_polity === b.owner_polity;
      const isBorderChoke = a.is_chokepoint || b.is_chokepoint;
      const isBlockaded = a.blockaded_days > 0 || b.blockaded_days > 0;

      if (overlay === 'war' && isBlockaded) {
        ctx.strokeStyle = 'rgba(239, 68, 68, 0.72)';
        ctx.lineWidth = 2.0;
        ctx.setLineDash([6, 4]);
      } else if (overlay === 'war' && isBorderChoke) {
        ctx.strokeStyle = 'rgba(245, 158, 11, 0.56)';
        ctx.lineWidth = 1.75;
        ctx.setLineDash([]);
      } else if (sameOwner && overlay === 'polity') {
        const col = data.polityColors.get(a.owner_polity) || '#d4a84f';
        ctx.strokeStyle = hexToRgba(col, 0.42);
        ctx.lineWidth = 1.6;
        ctx.setLineDash([]);
      } else {
        ctx.strokeStyle = role === 'lord' ? 'rgba(212, 168, 79, 0.20)' : 'rgba(125, 211, 252, 0.22)';
        ctx.lineWidth = 1.15;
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

  function drawPolityLabels() {
    if (!data || overlay !== 'polity') return;
    const accum = new Map();
    const obstacles = [];
    for (const sys of data.systemsMap.values()) {
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      // Star node circle obstacle box
      obstacles.push({ x1: sx - 18, y1: sy - 18, x2: sx + 18, y2: sy + 18 });
      // Star name label obstacle box (drawn below star node)
      const nameW = Math.max(46, (sys.name?.length || 4) * 11);
      obstacles.push({ x1: sx - nameW / 2 - 4, y1: sy + 8, x2: sx + nameW / 2 + 4, y2: sy + 28 });
      if (!sys.owner_polity) continue;
      const cur = accum.get(sys.owner_polity) || { sx: 0, sy: 0, n: 0 };
      cur.sx += sys.x;
      cur.sy += sys.y;
      cur.n += 1;
      accum.set(sys.owner_polity, cur);
    }
    ctx.save();
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const fontSize = Math.max(12, Math.min(18, Math.round(140 * cam.scale)));
    ctx.font = `700 ${fontSize}px ${role === 'lord' ? 'Georgia, serif' : 'ui-monospace, monospace'}`;

    // 16 radial/cardinal screen-pixel candidate offsets for true AABB collision avoidance
    const candidates = [
      [0, -42], [0, 48], [0, -68], [0, 74],
      [-74, -36], [74, -36], [-74, 42], [74, 42],
      [-105, 0], [105, 0], [0, -96], [0, 102],
      [-95, -68], [95, -68], [-95, 74], [95, 74],
    ];
    const placedBoxes = [];

    function overlapArea(a, b) {
      const ox = Math.max(0, Math.min(a.x2, b.x2) - Math.max(a.x1, b.x1));
      const oy = Math.max(0, Math.min(a.y2, b.y2) - Math.max(a.y1, b.y1));
      return ox * oy;
    }

    for (const [pid, acc] of accum.entries()) {
      const polity = data.politiesMap.get(pid);
      const name = polity?.name || pid;
      const [baseX, baseY] = worldToScreen(acc.sx / acc.n, acc.sy / acc.n);
      const tw = ctx.measureText(name).width;
      const padX = 8;
      const padY = Math.round(fontSize * 0.65);

      let bestX = baseX;
      let bestY = baseY - 42;
      let bestScore = Infinity;

      for (const [dx, dy] of candidates) {
        const cx = Math.max(tw / 2 + 12, Math.min(viewW - tw / 2 - 12, baseX + dx));
        const cy = Math.max(padY + 12, Math.min(viewH - padY - 12, baseY + dy));
        const box = { x1: cx - tw / 2 - padX, y1: cy - padY, x2: cx + tw / 2 + padX, y2: cy + padY };
        let penalty = (dx * dx + dy * dy) * 0.015;
        for (const ob of obstacles) {
          penalty += overlapArea(box, ob) * 40;
        }
        for (const pb of placedBoxes) {
          penalty += overlapArea(box, pb) * 120;
        }
        if (penalty < bestScore) {
          bestScore = penalty;
          bestX = cx;
          bestY = cy;
        }
      }

      const finalBox = {
        x1: bestX - tw / 2 - padX,
        y1: bestY - padY,
        x2: bestX + tw / 2 + padX,
        y2: bestY + padY,
      };
      placedBoxes.push(finalBox);

      const col = data.polityColors.get(pid) || '#f2cf7e';
      ctx.fillStyle = 'rgba(8, 6, 15, 0.84)';
      ctx.fillRect(finalBox.x1, finalBox.y1, finalBox.x2 - finalBox.x1, finalBox.y2 - finalBox.y1);
      ctx.strokeStyle = hexToRgba(col, 0.55);
      ctx.lineWidth = 1;
      ctx.strokeRect(finalBox.x1 + 0.5, finalBox.y1 + 0.5, finalBox.x2 - finalBox.x1 - 1, finalBox.y2 - finalBox.y1 - 1);
      ctx.fillStyle = hexToRgba(col, 0.98);
      ctx.fillText(name, bestX, bestY);
    }
    ctx.restore();
  }

  function drawSystems() {
    if (!data) return;
    const pulse = 0.5 + 0.5 * Math.sin(animPhase * 0.08);
    ctx.save();
    for (const sys of data.systemsMap.values()) {
      const [sx, sy] = worldToScreen(sys.x, sys.y);
      if (sx < -60 || sx > viewW + 60 || sy < -60 || sy > viewH + 60) continue;

      const vis = STAR_VISUALS[sys.star_class] || STAR_VISUALS.G;
      const r = Math.max(4.5, Math.min(12, vis.r * Math.sqrt(cam.scale * 11)));
      const ownerColor = sys.owner_polity ? data.polityColors.get(sys.owner_polity) || '#d4a84f' : '#64748b';
      const isCapital = sys.id === data.capitalSysId || Array.from(data.politiesMap.values()).some((p) => p.capital_system_id === sys.id);
      const gov = getSystemGovMode(sys);

      // War / Chokepoint / Frontier / Blockade decorators
      if (sys.is_chokepoint && (overlay === 'war' || overlay === 'polity')) {
        const d = r + 7;
        ctx.strokeStyle = overlay === 'war' ? '#fbbf24' : 'rgba(251, 191, 36, 0.55)';
        ctx.lineWidth = overlay === 'war' ? 2 : 1.2;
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
        ctx.arc(sx, sy, r + 11, 0, Math.PI * 2);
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

      // Governance overlay ring
      if (overlay === 'governance' && gov) {
        const gcol = GOV_COLORS[gov.mode]?.fill || '#94a3b8';
        ctx.strokeStyle = gcol;
        ctx.lineWidth = gov.mode === 'revolt' ? 3 : 2.2;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 5 + (gov.mode === 'revolt' ? pulse * 4 : 0), 0, Math.PI * 2);
        ctx.stroke();
      }

      // Distance overlay ring
      if (overlay === 'distance') {
        const hop = data.hopsMap.get(sys.id);
        if (hop != null) {
          ctx.strokeStyle = HOP_COLORS[Math.min(hop, HOP_COLORS.length - 1)];
          ctx.lineWidth = 2.2;
          ctx.beginPath();
          ctx.arc(sx, sy, r + 5, 0, Math.PI * 2);
          ctx.stroke();
        }
      }

      // Ownership / Occupation ring
      if (sys.owner_polity) {
        ctx.strokeStyle = ownerColor;
        ctx.lineWidth = isCapital ? 2.4 : 1.5;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 3.2, 0, Math.PI * 2);
        ctx.stroke();
      }
      if (sys.occupied_by) {
        const occCol = data.polityColors.get(sys.occupied_by) || '#ef4444';
        ctx.strokeStyle = occCol;
        ctx.lineWidth = 2.6;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.arc(sx, sy, r + 7, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
      }

      // Star glow + core
      const glow = ctx.createRadialGradient(sx, sy, 0.5, sx, sy, r * 2.2);
      glow.addColorStop(0, vis.core);
      glow.addColorStop(0.42, vis.glow);
      glow.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = glow;
      ctx.beginPath();
      ctx.arc(sx, sy, r * 2.2, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = vis.core;
      ctx.beginPath();
      ctx.arc(sx, sy, r * 0.65, 0, Math.PI * 2);
      ctx.fill();

      // Capital golden star crown
      if (isCapital) {
        ctx.fillStyle = '#fef08a';
        ctx.font = 'bold 11px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText('★', sx, sy - r - 7);
      }

      // Selected / Hovered reticle
      if (sys.id === selectedId || sys.id === hoveredId) {
        const isSel = sys.id === selectedId;
        ctx.strokeStyle = isSel ? (role === 'lord' ? '#f6dc9b' : '#38bdf8') : 'rgba(255,255,255,0.6)';
        ctx.lineWidth = isSel ? 2.2 : 1.3;
        ctx.beginPath();
        ctx.arc(sx, sy, r + 10, 0, Math.PI * 2);
        ctx.stroke();
      }

      // System Name / Distance tag
      if (cam.scale > 0.055 || isCapital || sys.id === selectedId || sys.id === hoveredId) {
        ctx.font = '600 11px "Inter", "PingFang SC", sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        const label =
          overlay === 'distance' && data.hopsMap.has(sys.id)
            ? `${sys.name} [d=${data.hopsMap.get(sys.id)} · ${directRuleEffPct(data.hopsMap.get(sys.id))}%]`
            : sys.name || sys.id;
        ctx.fillStyle = 'rgba(5, 6, 12, 0.78)';
        ctx.fillText(label, sx + 1, sy + r + 7);
        ctx.fillStyle = sys.id === selectedId ? '#ffffff' : 'rgba(232, 240, 250, 0.88)';
        ctx.fillText(label, sx, sy + r + 6);
      }
    }
    ctx.restore();
  }

  function drawFleetsAndBattles() {
    if (!data) return;
    const pulse = 0.5 + 0.5 * Math.sin(animPhase * 0.14);
    ctx.save();

    // Group fleets by system so overlapping fleets offset cleanly
    const bySys = new Map();
    for (const f of data.fleets) {
      if (!f.system_id || !data.systemsMap.has(f.system_id)) continue;
      const arr = bySys.get(f.system_id) || [];
      arr.push(f);
      bySys.set(f.system_id, arr);
    }

    for (const [sysId, list] of bySys.entries()) {
      const sys = data.systemsMap.get(sysId);
      const [sx, sy] = worldToScreen(sys.x, sys.y);

      list.forEach((fleet, idx) => {
        const col = data.polityColors.get(fleet.owner_polity) || '#38bdf8';

        // Draw planned route polyline
        if (Array.isArray(fleet.route) && fleet.route.length > 0) {
          ctx.strokeStyle = hexToRgba(col, 0.75);
          ctx.lineWidth = 1.8;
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

        // Fleet directional chevron badge
        const fx = sx + 15 + idx * 14;
        const fy = sy - 13;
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

        const shipCount = fleet.ship_ids?.length ?? 0;
        if (shipCount > 0) {
          ctx.font = '700 9.5px ui-monospace, monospace';
          ctx.fillStyle = '#ffffff';
          ctx.textAlign = 'left';
          ctx.textBaseline = 'middle';
          ctx.fillText(String(shipCount), fx + 8, fy);
        }
      });
    }

    // Active Battle clash shockwaves
    for (const battle of data.battles) {
      const sys = data.systemsMap.get(battle.system_id);
      if (!sys) continue;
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

  function draw() {
    if (destroyed) return;
    ctx.save();
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    drawBackdrop();
    if (!data || data.systemsMap.size === 0) {
      ctx.fillStyle = 'rgba(200, 212, 228, 0.72)';
      ctx.font = '600 14px "Inter", "PingFang SC", sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText('正在同步程序化星图拓扑...', viewW / 2, viewH / 2);
      ctx.restore();
      return;
    }
    drawTerritoryGlows();
    drawHyperlanes();
    drawSystems();
    drawFleetsAndBattles();
    drawPolityLabels();
    ctx.restore();
  }

  function hasActiveAnimation() {
    if (!data) return false;
    if (data.battles.length > 0) return true;
    for (const sys of data.systemsMap.values()) {
      if (sys.blockaded_days > 0) return true;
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

  // Pointer & Wheel Handlers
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
        starDust = makeStarDust(data.seed);
      }
      if (!hasFitted && data.systemsMap.size > 0) {
        fitToScreen();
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
    getOverlay() {
      return overlay;
    },
    setSelected(id) {
      selectedId = id;
      draw();
    },
    focusSystem,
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
