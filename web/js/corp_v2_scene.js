/**
 * StarCompany V2.2 · Live Animated Multi-Bay Orbital Drydock & 4-Workshop Scene
 * -----------------------------------------------------------------------------
 * Retained SVG industrial architecture + HTML5 Canvas real-time welding sparks
 * & plasma particles. Updates progress bars in-place on daily ticks without
 * resetting animations or losing input focus.
 */

import { HULL_META, resLabel } from './corp_art.js';

const SVG_NS = 'http://www.w3.org/2000/svg';
const STAGE_LABELS = ['① 备料排产', '② 龙骨合拢', '③ 动力热控', '④ 试航耦合'];

function svgEl(tag, attrs = {}, parent = null) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v != null) el.setAttribute(k, String(v));
  }
  if (parent) parent.appendChild(el);
  return el;
}

const HULL_PATHS = {
  corvette: 'M -78,-14 L -38,-24 L 36,-20 L 82,-6 L 90,0 L 82,6 L 36,20 L -38,24 L -78,14 L -68,0 Z',
  destroyer: 'M -86,-16 L -38,-27 L 42,-22 L 88,-7 L 96,0 L 88,7 L 42,22 L -38,27 L -86,16 L -75,0 Z',
  cruiser: 'M -94,-20 L -42,-31 L 46,-26 L 94,-9 L 104,0 L 94,9 L 46,26 L -42,31 L -94,20 L -80,0 Z',
  battleship: 'M -100,-24 L -44,-35 L 52,-30 L 98,-11 L 108,0 L 98,11 L 52,30 L -44,35 L -100,24 L -86,0 Z',
  mining: 'M -74,-18 L -22,-24 L 54,-22 L 78,-12 L 78,12 L 54,22 L -22,24 L -74,18 L -64,0 Z',
  freighter: 'M -86,-20 L -32,-26 L 64,-25 L 88,-12 L 88,12 L 64,25 L -32,26 L -86,20 L -74,0 Z',
  colony: 'M -88,-18 L -34,-30 L 56,-28 L 92,-8 L 100,0 L 92,8 L 56,28 L -34,30 L -88,18 L -76,0 Z',
};

const WORKSHOP_SLOTS = [
  { id: 'foundry', title: '重冶金与装甲轧制', short: '冶金轧制炉', accent: '#f59e0b' },
  { id: 'synthetics', title: '复合材料与民品坊', short: '复合合成坊', accent: '#22d3ee' },
  { id: 'cleanroom', title: '超导微电子洁净室', short: '超导洁净室', accent: '#38bdf8' },
  { id: 'subsystem_line', title: 'L2 核心部件总装线', short: 'L2部件总成', accent: '#34d399' },
];

export function mountCorpDrydockScene(hostEl, { onUpgradeWorkshop } = {}) {
  hostEl.replaceChildren();

  const wrap = document.createElement('div');
  wrap.className = 'v2-drydock-scene-wrap';

  const svg = svgEl('svg', {
    viewBox: '0 0 1120 388',
    class: 'v2-drydock-svg',
    role: 'img',
    'aria-label': '轨道干船坞与四大并行车间实时遥测实景',
  });

  const fxCanvas = document.createElement('canvas');
  fxCanvas.className = 'v2-drydock-fx-canvas';
  fxCanvas.width = 1120;
  fxCanvas.height = 388;

  wrap.append(svg, fxCanvas);
  hostEl.append(wrap);

  const defs = svgEl('defs', {}, svg);
  const skyGrad = svgEl('linearGradient', { id: 'v2CorpSky', x1: '0', y1: '0', x2: '0', y2: '1' }, defs);
  svgEl('stop', { offset: '0%', 'stop-color': '#050a12' }, skyGrad);
  svgEl('stop', { offset: '60%', 'stop-color': '#0a1626' }, skyGrad);
  svgEl('stop', { offset: '100%', 'stop-color': '#0f1e30' }, skyGrad);

  const hazardPat = svgEl('pattern', {
    id: 'v2Hazard', width: 16, height: 16, patternUnits: 'userSpaceOnUse', patternTransform: 'rotate(45)',
  }, defs);
  svgEl('rect', { width: 16, height: 16, fill: '#1e293b' }, hazardPat);
  svgEl('rect', { width: 8, height: 16, fill: '#d97706', opacity: 0.75 }, hazardPat);

  const upperClip = svgEl('clipPath', { id: 'v2DockClip' }, defs);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 228 }, upperClip);

  const bgG = svgEl('g', {}, svg);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 388, fill: 'url(#v2CorpSky)' }, bgG);
  svgEl('image', {
    href: 'assets/drydock_vista_bg.jpg',
    x: 0,
    y: -36,
    width: 1120,
    height: 290,
    preserveAspectRatio: 'xMidYMid slice',
    opacity: 0.5,
    'clip-path': 'url(#v2DockClip)',
  }, bgG);

  // Upper structural gantry truss
  svgEl('rect', { x: 14, y: 10, width: 1092, height: 12, rx: 2, fill: '#172536', stroke: '#334155', 'stroke-width': 1 }, bgG);
  for (let tx = 28; tx < 1084; tx += 36) {
    svgEl('line', { x1: tx, y1: 10, x2: tx + 18, y2: 22, stroke: '#334155', 'stroke-width': 1.1 }, bgG);
    svgEl('line', { x1: tx + 18, y1: 10, x2: tx + 36, y2: 22, stroke: '#334155', 'stroke-width': 1.1 }, bgG);
  }

  // Deck hazard divider & lower workshop floor
  svgEl('rect', { x: 0, y: 228, width: 1120, height: 8, fill: 'url(#v2Hazard)' }, bgG);
  svgEl('rect', { x: 0, y: 236, width: 1120, height: 152, fill: '#08111c' }, bgG);

  // Conveyor belt connecting workshops -> drydock freight lift
  const convG = svgEl('g', {}, svg);
  svgEl('rect', { x: 20, y: 244, width: 1018, height: 16, rx: 3, fill: '#101e2e', stroke: '#293d52', 'stroke-width': 1 }, convG);
  const convTrack = svgEl('line', {
    x1: 26, y1: 252, x2: 1032, y2: 252,
    stroke: '#38bdf8', 'stroke-opacity': 0.5, 'stroke-width': 2.5, 'stroke-dasharray': '12 10',
  }, convG);

  // Right freight lift
  svgEl('rect', { x: 1048, y: 28, width: 52, height: 232, rx: 4, fill: '#0d1a28', stroke: '#334155', 'stroke-width': 1.1 }, convG);
  svgEl('line', { x1: 1074, y1: 34, x2: 1074, y2: 254, stroke: '#334155', 'stroke-dasharray': '5 5', 'stroke-width': 1.5 }, convG);
  const liftCar = svgEl('rect', { x: 1055, y: 196, width: 38, height: 18, rx: 3, fill: '#1e293b', stroke: '#f59e0b', 'stroke-width': 1.4 }, convG);

  const baysHost = svgEl('g', {}, svg);
  const workshopsHost = svgEl('g', {}, svg);

  let destroyed = false;
  let activeWelderCoords = [];
  let sparks = [];
  let rafId = 0;
  let lastTs = performance.now();
  let liftPhase = 0;

  function spawnSpark(x, y, color = '#fbbf24') {
    const ang = (Math.random() - 0.5) * Math.PI * 1.4 + Math.PI * 0.5;
    const spd = 28 + Math.random() * 82;
    sparks.push({
      x,
      y,
      vx: Math.cos(ang) * spd,
      vy: Math.sin(ang) * spd - 28,
      life: 0.3 + Math.random() * 0.38,
      maxLife: 0.68,
      color,
      size: 1.3 + Math.random() * 1.8,
    });
  }

  function tickParticles(now) {
    if (destroyed) return;
    const dt = Math.min(0.05, Math.max(0.005, (now - lastTs) / 1000));
    lastTs = now;

    if (activeWelderCoords.length > 0) {
      liftPhase = (liftPhase + dt * 0.65) % 1;
      const ly = 210 - Math.sin(liftPhase * Math.PI) * 150;
      liftCar.setAttribute('y', ly.toFixed(1));
      for (const pt of activeWelderCoords) {
        if (Math.random() < 0.52) spawnSpark(pt.x, pt.y, pt.color);
      }
    }

    const ctx2d = fxCanvas.getContext('2d');
    ctx2d.clearRect(0, 0, 1120, 388);
    const next = [];
    for (const s of sparks) {
      s.life -= dt;
      if (s.life <= 0) continue;
      s.x += s.vx * dt;
      s.y += s.vy * dt;
      s.vy += 155 * dt;
      const alpha = Math.max(0, s.life / s.maxLife);
      ctx2d.globalAlpha = alpha;
      ctx2d.fillStyle = s.color;
      ctx2d.beginPath();
      ctx2d.arc(s.x, s.y, s.size, 0, Math.PI * 2);
      ctx2d.fill();
      next.push(s);
    }
    ctx2d.globalAlpha = 1;
    sparks = next;
    rafId = requestAnimationFrame(tickParticles);
  }
  rafId = requestAnimationFrame(tickParticles);

  svg.addEventListener('click', (ev) => {
    const upg = ev.target.closest('[data-scene-upgrade-ws]');
    if (upg) {
      onUpgradeWorkshop?.(upg.getAttribute('data-scene-upgrade-ws'));
    }
  });

  function update(ctx) {
    if (destroyed || !ctx) return;
    const totalBays = Math.max(1, Number(ctx.corp?.shipyard_bays || 2));
    const shownBays = Math.min(4, Math.max(2, totalBays));
    const bayW = Math.floor(1012 / shownBays);
    const jobs = ctx.shipyardJobs || [];
    const bpMap = new Map((ctx.blueprints || []).map((b) => [b.id, b]));

    baysHost.replaceChildren();
    activeWelderCoords = [];

    for (let i = 0; i < shownBays; i++) {
      const bx = 20 + i * (bayW + 6);
      const bw = bayW - 4;
      const cx = bx + bw / 2;
      const cy = 116;
      const job = jobs[i] || null;

      const g = svgEl('g', {}, baysHost);
      svgEl('rect', {
        x: bx, y: 28, width: bw, height: 192, rx: 7,
        fill: job ? 'rgba(8, 22, 38, 0.78)' : 'rgba(8, 16, 28, 0.52)',
        stroke: job ? 'rgba(56, 189, 248, 0.5)' : 'rgba(71, 85, 105, 0.38)',
        'stroke-width': 1.3,
      }, g);

      const headTxt = svgEl('text', {
        x: bx + 12, y: 46, fill: job ? '#7dd3fc' : '#64748b',
        'font-family': 'ui-monospace,monospace', 'font-size': 11, 'font-weight': 700,
      }, g);

      if (job) {
        const bp = bpMap.get(job.blueprint_id);
        const hull = bp?.hull_class || 'corvette';
        const pct = Math.min(100, Math.round((Number(job.completed_labor || 0) / Math.max(1, Number(job.total_labor || 1))) * 100));
        const stg = Math.min(3, Math.max(0, Number(job.stage_index ?? Math.floor(pct / 25))));
        headTxt.textContent = `BAY-0${i + 1} · ${(bp?.name || job.blueprint_id).slice(0, 14)}`;

        const badgeTxt = svgEl('text', {
          x: bx + bw - 12, y: 46, 'text-anchor': 'end',
          fill: job.is_prototype_trial ? '#fbbf24' : '#34d399',
          'font-family': 'ui-monospace,monospace', 'font-size': 10.5,
        }, g);
        badgeTxt.textContent = `${job.is_prototype_trial ? '★试航原型 ' : ''}${STAGE_LABELS[stg]}`;

        // Hull progressive silhouette (keel frame -> full armored hull)
        const scale = shownBays >= 4 ? 0.85 : shownBays === 3 ? 1.0 : 1.18;
        const shipG = svgEl('g', { transform: `translate(${cx}, ${cy}) scale(${scale})` }, g);
        svgEl('line', { x1: -96, y1: 0, x2: 96, y2: 0, stroke: '#38bdf8', 'stroke-opacity': 0.35, 'stroke-dasharray': '4 3' }, shipG);
        svgEl('path', {
          d: HULL_PATHS[hull] || HULL_PATHS.corvette,
          fill: stg >= 1 ? 'rgba(14, 48, 78, 0.86)' : 'rgba(14, 48, 78, 0.25)',
          stroke: job.is_prototype_trial ? '#fbbf24' : '#38bdf8',
          'stroke-width': stg >= 2 ? 2.1 : 1.4,
          'stroke-dasharray': stg === 0 ? '6 4' : null,
        }, shipG);
        if (stg >= 2) {
          svgEl('polygon', { points: '-82,-8 -102,0 -82,8', fill: '#38bdf8', opacity: 0.7 }, shipG);
        }

        // Gantry crane & welding arm positioned along completion %
        const weldX = bx + 28 + ((bw - 56) * pct) / 100;
        svgEl('line', { x1: weldX, y1: 28, x2: weldX, y2: cy - 16, stroke: '#f59e0b', 'stroke-width': 2 }, g);
        svgEl('circle', { cx: weldX, cy: cy - 14, r: 3.5, fill: '#fde047' }, g);
        activeWelderCoords.push({ x: weldX, y: cy - 12, color: job.is_prototype_trial ? '#38bdf8' : '#fbbf24' });

        // Bottom progress bar inside bay
        svgEl('rect', { x: bx + 12, y: 194, width: bw - 24, height: 7, rx: 3.5, fill: '#0f172a' }, g);
        svgEl('rect', {
          x: bx + 12, y: 194, width: Math.max(4, ((bw - 24) * pct) / 100), height: 7, rx: 3.5,
          fill: job.is_prototype_trial ? '#f59e0b' : '#38bdf8',
        }, g);
        const foot = svgEl('text', {
          x: bx + 12, y: 187, fill: '#cbd5e1', 'font-family': 'ui-monospace,monospace', 'font-size': 10,
        }, g);
        foot.textContent = `${HULL_META[hull]?.short || hull} · ${job.completed_labor}/${job.total_labor}h (${pct}%)${job.l2_parts_prestocked > 0 ? ` · L2预制×${job.l2_parts_prestocked}` : ''}`;
      } else {
        headTxt.textContent = `BAY-0${i + 1} · STANDBY 待命`;
        const idleTxt = svgEl('text', {
          x: cx, y: cy + 4, 'text-anchor': 'middle', fill: '#475569',
          'font-family': 'ui-monospace,monospace', 'font-size': 11.5,
        }, g);
        idleTxt.textContent = `空闲轨道泊位 (${ctx.corp?.labor_per_day_per_bay || 40} h/日)`;
      }
    }

    // Render 4 Parallel Specialized Workshops on lower deck
    workshopsHost.replaceChildren();
    const wsMap = new Map((ctx.corp?.workshops || []).map((w) => [w.id, w]));
    const fJobs = ctx.factoryJobs || [];
    const anyActive = jobs.length > 0 || fJobs.length > 0;
    convTrack.setAttribute('class', anyActive ? 'v2-conveyor-active' : '');

    const wsW = 248;
    WORKSHOP_SLOTS.forEach((slot, idx) => {
      const wx = 20 + idx * (wsW + 10);
      const wy = 268;
      const ws = wsMap.get(slot.id) || { level: 1, base_daily_labor: 15 };
      const myJobs = fJobs.filter((j) => (j.workshop_id || 'foundry') === slot.id);
      const front = myJobs[0] || null;

      const g = svgEl('g', {}, workshopsHost);
      svgEl('rect', {
        x: wx, y: wy, width: wsW, height: 108, rx: 7,
        fill: front ? 'rgba(12, 27, 44, 0.94)' : 'rgba(10, 18, 30, 0.82)',
        stroke: front ? slot.accent : 'rgba(71, 85, 105, 0.42)',
        'stroke-width': 1.3,
      }, g);

      const t1 = svgEl('text', {
        x: wx + 11, y: wy + 20, fill: '#e2e8f0', 'font-size': 11.5, 'font-weight': 700,
      }, g);
      t1.textContent = `${slot.short} · Lv.${ws.level}`;

      if (ws.level < 3) {
        const upgG = svgEl('g', { 'data-scene-upgrade-ws': slot.id, style: 'cursor:pointer' }, g);
        svgEl('rect', {
          x: wx + wsW - 68, y: wy + 7, width: 58, height: 18, rx: 4,
          fill: 'rgba(56,189,248,0.16)', stroke: slot.accent, 'stroke-width': 0.9,
        }, upgG);
        const upgT = svgEl('text', {
          x: wx + wsW - 39, y: wy + 19, 'text-anchor': 'middle', fill: '#e0f2fe',
          'font-family': 'ui-monospace,monospace', 'font-size': 9.5,
        }, upgG);
        upgT.textContent = `扩建Lv.${ws.level + 1}`;
      }

      if (front) {
        const pct = Math.min(100, Math.round((Number(front.completed_labor) / Math.max(1, Number(front.total_labor))) * 100));
        const itemLbl = resLabel(front.item_id);
        const jobTxt = svgEl('text', {
          x: wx + 11, y: wy + 48, fill: slot.accent, 'font-family': 'ui-monospace,monospace', 'font-size': 11,
        }, g);
        jobTxt.textContent = `在制: ${itemLbl.slice(0, 11)} ×${front.quantity} (${myJobs.length}批)`;

        svgEl('rect', { x: wx + 11, y: wy + 62, width: wsW - 22, height: 7, rx: 3.5, fill: '#0f172a' }, g);
        svgEl('rect', {
          x: wx + 11, y: wy + 62, width: Math.max(4, ((wsW - 22) * pct) / 100), height: 7, rx: 3.5,
          fill: slot.accent,
        }, g);
        const subTxt = svgEl('text', {
          x: wx + 11, y: wy + 90, fill: '#94a3b8', 'font-family': 'ui-monospace,monospace', 'font-size': 10,
        }, g);
        subTxt.textContent = `工时 ${front.completed_labor}/${front.total_labor}h (${pct}%)`;
        activeWelderCoords.push({ x: wx + wsW - 22, y: wy + 45, color: slot.accent });
      } else {
        const idle = svgEl('text', {
          x: wx + 11, y: wy + 58, fill: '#64748b', 'font-size': 11,
        }, g);
        idle.textContent = `产线待命 · 基准产能 ${ws.base_daily_labor * ws.level}h/日`;
      }
    });
  }

  return {
    update,
    destroy() {
      destroyed = true;
      if (rafId) cancelAnimationFrame(rafId);
      hostEl.replaceChildren();
    },
  };
}
