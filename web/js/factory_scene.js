/**
 * StarCompany Visual Orbital Shipyard & Factory Floor Scene
 * Combines a rich custom SVG industrial facility (2 orbital drydock bays with
 * 4-stage progressive ship construction, gantry cranes, robotic welders, animated
 * conveyor belt, and 4 interactive processing machines) with an HTML5 Canvas
 * real-time welding spark & energy particle overlay.
 */

import { appendShipArt } from './ship_renderer.js';

const SVG_NS = 'http://www.w3.org/2000/svg';

function svgEl(tag, attrs = {}, parent = null) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v != null) el.setAttribute(k, String(v));
  }
  if (parent) parent.appendChild(el);
  return el;
}

const STAGE_BADGES = ['① 备料排产', '② 龙骨总装', '③ 动力热控', '④ 试航验收'];

export function mountFactoryScene(host, callbacks = {}) {
  host.replaceChildren();

  const wrap = document.createElement('div');
  wrap.className = 'factory-scene-wrap';

  const svg = svgEl('svg', {
    viewBox: '0 0 1120 448',
    class: 'factory-scene-svg',
    role: 'img',
    'aria-label': '轨道造船坞与四层工业制造厂房实景',
  });

  const fxCanvas = document.createElement('canvas');
  fxCanvas.className = 'factory-fx-canvas';
  fxCanvas.width = 1120;
  fxCanvas.height = 448;

  const toastLayer = document.createElement('div');
  toastLayer.className = 'factory-toast-layer';

  wrap.append(svg, fxCanvas, toastLayer);
  host.append(wrap);

  // State tracking for animations & sparks
  let activeState = null;
  let activeRules = null;
  let clockRunning = false;
  let clockSpeed = 1;
  let burstTimers = {
    composites: 0,
    superconductors: 0,
    armor_plate: 0,
    parts: 0,
    bay0: 0,
    bay1: 0,
  };
  let sparks = [];
  let rafId = null;
  let lastTs = performance.now();

  // Retained DOM references so daily ticks update progress bars & text IN PLACE without resetting CSS animations!
  const bayNodes = [null, null];
  const machineNodes = {};

  // Build static architectural backdrop once
  const defs = svgEl('defs', {}, svg);

  // Space & orbital twilight gradient
  const skyGrad = svgEl('linearGradient', { id: 'fcSky', x1: '0', y1: '0', x2: '0', y2: '1' }, defs);
  svgEl('stop', { offset: '0%', 'stop-color': '#060c14' }, skyGrad);
  svgEl('stop', { offset: '55%', 'stop-color': '#0b1622' }, skyGrad);
  svgEl('stop', { offset: '100%', 'stop-color': '#101d29' }, skyGrad);

  // Planet rim glow
  const planetGrad = svgEl('radialGradient', { id: 'fcPlanet', cx: '82%', cy: '14%', r: '45%' }, defs);
  svgEl('stop', { offset: '0%', 'stop-color': 'rgba(56, 189, 248, 0.22)' }, planetGrad);
  svgEl('stop', { offset: '60%', 'stop-color': 'rgba(14, 116, 144, 0.08)' }, planetGrad);
  svgEl('stop', { offset: '100%', 'stop-color': 'rgba(6, 12, 20, 0)' }, planetGrad);

  // Hazard stripe pattern
  const hazardPat = svgEl('pattern', {
    id: 'fcHazard', width: 16, height: 16, patternUnits: 'userSpaceOnUse', patternTransform: 'rotate(45)',
  }, defs);
  svgEl('rect', { width: 16, height: 16, fill: '#1e293b' }, hazardPat);
  svgEl('rect', { width: 8, height: 16, fill: '#d97706', opacity: 0.78 }, hazardPat);

  // Furnace glow gradient
  const furnaceGrad = svgEl('linearGradient', { id: 'fcFurnace', x1: '0', y1: '0', x2: '0', y2: '1' }, defs);
  svgEl('stop', { offset: '0%', 'stop-color': '#f59e0b' }, furnaceGrad);
  svgEl('stop', { offset: '100%', 'stop-color': '#b45309' }, furnaceGrad);

  // Backdrop group (bespoke deep-space orbital vista composited behind interactive SVG drydocks)
  const bgClip = svgEl('clipPath', { id: 'fcUpperClip' }, defs);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 270, rx: 12 }, bgClip);

  const bgG = svgEl('g', { class: 'fc-backdrop' }, svg);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 448, rx: 12, fill: 'url(#fcSky)' }, bgG);
  svgEl('image', {
    href: 'assets/drydock_vista_bg.jpg',
    x: 0,
    y: -48,
    width: 1120,
    height: 360,
    preserveAspectRatio: 'xMidYMid slice',
    opacity: 0.64,
    'clip-path': 'url(#fcUpperClip)',
  }, bgG);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 270, rx: 12, fill: 'rgba(6, 12, 20, 0.22)' }, bgG);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 268, rx: 12, fill: 'url(#fcPlanet)' }, bgG);

  // Distant crisp stars
  const stars = [
    [42, 26, 1.3], [116, 48, 1.0], [218, 22, 1.5], [336, 36, 1.1], [472, 24, 1.4], [552, 52, 1.2],
    [624, 30, 1.6], [748, 42, 1.1], [860, 26, 1.4], [982, 56, 1.2], [1072, 34, 1.5], [168, 72, 0.9],
  ];
  for (const [sx, sy, r] of stars) {
    svgEl('circle', { cx: sx, cy: sy, r, fill: '#cbd5e1', opacity: 0.55 }, bgG);
  }

  // Upper deck gantry roof beam & structural pillars
  svgEl('rect', { x: 18, y: 14, width: 1084, height: 14, rx: 3, fill: '#1e293b', stroke: '#475569', 'stroke-width': 1.2 }, bgG);
  for (let tx = 36; tx < 1084; tx += 36) {
    svgEl('line', { x1: tx, y1: 14, x2: tx + 18, y2: 28, stroke: '#334155', 'stroke-width': 1.2 }, bgG);
    svgEl('line', { x1: tx + 18, y1: 14, x2: tx + 36, y2: 28, stroke: '#334155', 'stroke-width': 1.2 }, bgG);
  }
  // Vertical columns flanking Bay 1 & Bay 2
  for (const cx of [18, 554, 1088]) {
    svgEl('rect', { x: cx, y: 28, width: 14, height: 238, fill: '#172330', stroke: '#334155', 'stroke-width': 1 }, bgG);
  }

  // Deck separator platform + hazard stripe
  svgEl('rect', { x: 0, y: 266, width: 1120, height: 10, fill: 'url(#fcHazard)' }, bgG);
  svgEl('rect', { x: 0, y: 276, width: 1120, height: 172, fill: '#0e1720' }, bgG);

  // Conveyor belt deck track (middle connecting machines -> freight elevator -> drydocks)
  const conveyorG = svgEl('g', { class: 'fc-conveyor' }, svg);
  svgEl('rect', { x: 24, y: 286, width: 990, height: 22, rx: 4, fill: '#16222e', stroke: '#334155', 'stroke-width': 1.2 }, conveyorG);
  svgEl('line', {
    x1: 30, y1: 297, x2: 1008, y2: 297,
    stroke: '#475569', 'stroke-width': 3, 'stroke-dasharray': '12 10',
    class: 'conveyor-track-line',
  }, conveyorG);
  // Conveyor crates that glide across
  const cratesG = svgEl('g', { class: 'conveyor-crates' }, conveyorG);
  const crateColors = ['#f59e0b', '#38bdf8', '#94a3b8', '#34d399', '#fbbf24'];
  for (let i = 0; i < 5; i++) {
    const cg = svgEl('g', { class: `conveyor-crate crate-${i}` }, cratesG);
    svgEl('rect', { x: 0, y: 289, width: 22, height: 14, rx: 2, fill: '#1e293b', stroke: crateColors[i], 'stroke-width': 1.4 }, cg);
    svgEl('line', { x1: 5, y1: 296, x2: 17, y2: 296, stroke: crateColors[i], 'stroke-width': 1.2 }, cg);
  }

  // Right-side freight elevator shaft carrying parts up to the orbital drydocks
  svgEl('rect', { x: 1022, y: 40, width: 58, height: 268, rx: 4, fill: '#13202d', stroke: '#334155', 'stroke-width': 1.2 }, conveyorG);
  svgEl('line', { x1: 1051, y1: 46, x2: 1051, y2: 302, stroke: '#334155', 'stroke-width': 2, 'stroke-dasharray': '6 6' }, conveyorG);
  const liftCar = svgEl('g', { class: 'freight-lift-car' }, conveyorG);
  svgEl('rect', { x: 1030, y: 240, width: 42, height: 22, rx: 3, fill: '#1e293b', stroke: '#f59e0b', 'stroke-width': 1.5 }, liftCar);
  const liftLbl = svgEl('text', { x: 1051, y: 254, 'text-anchor': 'middle', fill: '#fbbf24', 'font-size': 8.5, 'font-weight': 700 }, liftCar);
  liftLbl.textContent = 'LIFT';

  // Persistent slot hosts so each bay/machine only rebuilds when its structural state changes
  const baysG = svgEl('g', { class: 'fc-bays' }, svg);
  const bayHosts = [svgEl('g', {}, baysG), svgEl('g', {}, baysG)];
  const machinesG = svgEl('g', { class: 'fc-machines' }, svg);
  const machineHosts = [0, 1, 2, 3].map(() => svgEl('g', {}, machinesG));

  function spawnSpark(x, y, color = '#fbbf24', count = 2) {
    for (let i = 0; i < count; i++) {
      const ang = (Math.random() - 0.5) * Math.PI * 1.4 + Math.PI * 0.5;
      const spd = 35 + Math.random() * 95;
      sparks.push({
        x,
        y,
        vx: Math.cos(ang) * spd,
        vy: Math.sin(ang) * spd - 35,
        life: 0.35 + Math.random() * 0.45,
        maxLife: 0.75,
        color,
        size: 1.5 + Math.random() * 2,
      });
    }
  }

  function showFloatingToast(xPct, yPct, text, tone = 'amber') {
    const pill = document.createElement('div');
    pill.className = `factory-float-toast tone-${tone}`;
    pill.style.left = `${xPct}%`;
    pill.style.top = `${yPct}%`;
    pill.textContent = text;
    toastLayer.appendChild(pill);
    setTimeout(() => pill.remove(), 1700);
  }

  function bayTextFields(job, dailyCap) {
    const exact = job.completed_labor_exact != null ? Number(job.completed_labor_exact) : Number(job.completed_labor || 0);
    const total = Math.max(1, Number(job.total_labor || 1));
    const ratio = Math.max(0, Math.min(1, exact / total));
    const pct = Math.round(ratio * 100);
    const remDays = Math.max(1, Math.ceil(Math.max(0, total - exact) / Math.max(0.5, dailyCap)));
    return {
      ratio,
      status: `${STAGE_BADGES[job.stage_index] || job.stage_name} · ${pct}%`,
      name: `${job.blueprint_name}（${exact.toFixed(1)}/${total}h · 剩约 ${remDays} 天）`,
    };
  }

  function syncDrydockBay(bayIdx, job, xOffset, dailyCap) {
    const sig = job ? `${job.id}:${job.stage_index}` : 'idle';
    const cached = bayNodes[bayIdx];
    if (cached && cached.sig === sig) {
      if (job) {
        const tf = bayTextFields(job, dailyCap);
        cached.stTxt.textContent = tf.status;
        cached.nameTxt.textContent = tf.name;
        cached.progFill.setAttribute('width', String(Math.max(4, Math.round(tf.ratio * 488))));
        cached.jobRef = job;
      }
      return;
    }

    const hostG = bayHosts[bayIdx];
    hostG.replaceChildren();
    const isWorking = Boolean(job);
    const bayG = svgEl('g', {
      class: `drydock-bay${isWorking ? ' is-working' : ' is-idle'}`,
      transform: `translate(${xOffset}, 34)`,
      style: 'cursor:pointer',
    }, hostG);

    // Bay interior recess
    svgEl('rect', {
      x: 0, y: 0, width: 512, height: 222, rx: 8,
      fill: isWorking ? 'rgba(13, 27, 42, 0.76)' : 'rgba(11, 20, 30, 0.55)',
      stroke: isWorking ? '#38bdf8' : '#263849',
      'stroke-width': isWorking ? 1.5 : 1,
    }, bayG);

    // Top bay rail & animated overhead gantry crane
    svgEl('line', { x1: 12, y1: 16, x2: 500, y2: 16, stroke: '#475569', 'stroke-width': 3 }, bayG);
    const craneG = svgEl('g', { class: isWorking ? 'gantry-crane is-moving' : 'gantry-crane' }, bayG);
    svgEl('rect', { x: 188, y: 8, width: 56, height: 14, rx: 2, fill: '#d97706', stroke: '#fde68a', 'stroke-width': 1 }, craneG);
    svgEl('line', { x1: 216, y1: 22, x2: 216, y2: isWorking ? 52 : 34, stroke: '#94a3b8', 'stroke-width': 2 }, craneG);
    svgEl('circle', { cx: 216, cy: isWorking ? 52 : 34, r: 4, fill: '#f59e0b' }, craneG);
    if (isWorking && (job.stage_index === 1 || job.stage_index === 2)) {
      svgEl('line', {
        x1: 216, y1: 56, x2: 224, y2: 86,
        stroke: '#fde047', 'stroke-width': 2, class: 'weld-laser',
      }, craneG);
    }

    // Lower deck magnetic docking clamps
    for (const clampX of [136, 256, 376]) {
      svgEl('path', {
        d: `M ${clampX - 14},210 L ${clampX - 8},184 L ${clampX + 8},184 L ${clampX + 14},210 Z`,
        fill: '#1e293b', stroke: isWorking ? '#64748b' : '#334155', 'stroke-width': 1.2,
      }, bayG);
      svgEl('circle', {
        cx: clampX, cy: 190, r: 2.5,
        fill: isWorking ? '#34d399' : '#64748b',
        class: isWorking ? 'beacon-blink' : '',
      }, bayG);
    }

    // Bay identifier plate
    svgEl('rect', { x: 10, y: 24, width: 72, height: 20, rx: 3, fill: '#132231', stroke: '#334155' }, bayG);
    const bayTag = svgEl('text', { x: 46, y: 38, 'text-anchor': 'middle', fill: '#94a3b8', 'font-size': 10.5, 'font-weight': 700, 'letter-spacing': '0.06em' }, bayG);
    bayTag.textContent = `BAY-0${bayIdx + 1}`;

    if (job) {
      const tf = bayTextFields(job, dailyCap);
      const statusW = 200;
      svgEl('rect', {
        x: 502 - statusW, y: 24, width: statusW, height: 22, rx: 4,
        fill: 'rgba(14, 116, 144, 0.25)', stroke: '#38bdf8', 'stroke-width': 1,
      }, bayG);
      const stTxt = svgEl('text', {
        x: 502 - statusW / 2, y: 39, 'text-anchor': 'middle', fill: '#bae6fd', 'font-size': 10.5, 'font-weight': 600,
      }, bayG);
      stTxt.textContent = tf.status;

      const nameTxt = svgEl('text', { x: 14, y: 206, fill: '#e2e8f0', 'font-size': 11, 'font-weight': 700 }, bayG);
      nameTxt.textContent = tf.name;

      // Live smooth daily progress strip at bottom of bay
      svgEl('rect', { x: 12, y: 213, width: 488, height: 4.5, rx: 2, fill: '#0b1520' }, bayG);
      const progFill = svgEl('rect', {
        x: 12, y: 213, width: Math.max(4, Math.round(tf.ratio * 488)), height: 4.5, rx: 2,
        fill: job.stage_index >= 3 ? '#34d399' : '#f59e0b',
        class: 'bay-prog-fill',
      }, bayG);

      // Render progressive spacecraft right inside the drydock!
      const shipWrap = svgEl('g', { transform: 'translate(48, 34) scale(0.64)' }, bayG);
      appendShipArt(shipWrap, {
        hullId: job.hull_id || 'hull_utility',
        slots: job.slots_snapshot || [],
        stage: job.stage_index,
        showPlumes: job.stage_index >= 3,
      });

      if (job.stage_index === 1 || job.stage_index === 2) {
        const armG = svgEl('g', { class: 'robot-welder-arm' }, bayG);
        svgEl('path', {
          d: 'M 432,208 L 410,164 L 368,146',
          fill: 'none', stroke: '#f59e0b', 'stroke-width': 4, 'stroke-linecap': 'round', 'stroke-linejoin': 'round',
        }, armG);
        svgEl('circle', { cx: 410, cy: 164, r: 4.5, fill: '#e2e8f0' }, armG);
        svgEl('circle', { cx: 368, cy: 146, r: 4, fill: '#fef08a', class: 'weld-flash' }, armG);
      }

      const rec = { sig, stTxt, nameTxt, progFill, jobRef: job };
      bayG.addEventListener('click', () => callbacks.onBayClick?.(rec.jobRef, bayIdx));
      bayNodes[bayIdx] = rec;
    } else {
      svgEl('rect', {
        x: 112, y: 74, width: 288, height: 84, rx: 6,
        fill: 'none', stroke: '#334155', 'stroke-dasharray': '6 5', 'stroke-width': 1.2,
      }, bayG);
      const idle1 = svgEl('text', { x: 256, y: 110, 'text-anchor': 'middle', fill: '#64748b', 'font-size': 13, 'font-weight': 600 }, bayG);
      idle1.textContent = `轨道船坞泊位 0${bayIdx + 1} · 待命空闲`;
      const idle2 = svgEl('text', { x: 256, y: 132, 'text-anchor': 'middle', fill: '#475569', 'font-size': 11 }, bayG);
      idle2.textContent = '点击接单入坞排产，或在设计院启动原型试航';

      bayG.addEventListener('click', () => callbacks.onIdleBayClick?.(bayIdx));
      bayNodes[bayIdx] = { sig };
    }
  }

  function syncMachineCard(idx, cfg, isActive, queueJob, queueLen) {
    const pct = queueJob
      ? Math.min(100, Math.round((Number(queueJob.completed_labor || 0) / Math.max(1, Number(queueJob.total_labor || 1))) * 100))
      : 0;
    const statusText = queueJob
      ? `加工 ×${queueJob.quantity} · ${pct}%${queueLen > 1 ? ` (+${queueLen - 1})` : ''}`
      : cfg.statusLine;
    const sig = `${cfg.id}:${isActive ? 1 : 0}:${queueJob ? 1 : 0}`;
    const cached = machineNodes[cfg.id];
    if (cached && cached.sig === sig) {
      cached.stockPill.textContent = cfg.stockText;
      cached.sub1.textContent = cfg.recipeLine;
      cached.sub2.textContent = statusText;
      cached.btnTxt.textContent = cfg.ctaLabel;
      if (cached.progFill) {
        cached.progFill.setAttribute('width', String(Math.max(4, Math.round((pct / 100) * 112))));
      }
      return;
    }

    const hostG = machineHosts[idx];
    hostG.replaceChildren();

    const x = 24 + idx * 252;
    const y = 320;
    const w = 238;
    const h = 114;

    const g = svgEl('g', {
      class: `factory-machine machine-${cfg.id}${isActive ? ' is-running' : ''}`,
      transform: `translate(${x}, ${y})`,
      style: 'cursor:pointer',
    }, hostG);

    svgEl('rect', {
      x: 0, y: 0, width: w, height: h, rx: 8,
      fill: '#13202d',
      stroke: isActive ? cfg.accent : '#2a3d4f',
      'stroke-width': isActive ? 1.8 : 1.1,
    }, g);

    // Status LED
    svgEl('circle', {
      cx: 16, cy: 18, r: 4,
      fill: queueJob ? '#fbbf24' : isActive ? '#34d399' : '#64748b',
      class: isActive ? 'beacon-blink' : '',
    }, g);

    const title = svgEl('text', { x: 28, y: 22, fill: '#e2e8f0', 'font-size': 12.5, 'font-weight': 700 }, g);
    title.textContent = cfg.name;

    const stockPill = svgEl('text', { x: w - 12, y: 22, 'text-anchor': 'end', fill: cfg.accent, 'font-size': 11.5, 'font-weight': 700 }, g);
    stockPill.textContent = cfg.stockText;

    // Machine-specific custom mechanical artwork in left half (x: 12..104, y: 34..98)
    const artG = svgEl('g', { class: 'machine-art' }, g);
    svgEl('rect', { x: 12, y: 34, width: 92, height: 64, rx: 5, fill: '#0b131c', stroke: '#253749' }, artG);

    if (cfg.id === 'composites') {
      svgEl('rect', { x: 24, y: 74, width: 68, height: 14, rx: 2, fill: '#334155', stroke: '#64748b' }, artG);
      svgEl('rect', { x: 34, y: 66, width: 48, height: 9, rx: 2, fill: 'url(#fcFurnace)', class: isActive ? 'furnace-glow' : '' }, artG);
      svgEl('rect', { x: 38, y: 40, width: 40, height: 18, rx: 2, fill: '#475569', stroke: '#f59e0b', class: isActive ? 'piston-pump' : '' }, artG);
      svgEl('rect', { x: 54, y: 34, width: 8, height: 10, fill: '#94a3b8' }, artG);
    } else if (cfg.id === 'superconductors') {
      svgEl('rect', { x: 24, y: 74, width: 68, height: 12, rx: 2, fill: '#1e293b', stroke: '#38bdf8' }, artG);
      svgEl('line', { x1: 22, y1: 44, x2: 94, y2: 44, stroke: '#475569', 'stroke-width': 2.5 }, artG);
      const headG = svgEl('g', { class: isActive ? 'laser-scan-head' : '' }, artG);
      svgEl('rect', { x: 50, y: 40, width: 14, height: 11, rx: 2, fill: '#0284c7', stroke: '#bae6fd' }, headG);
      if (isActive) {
        svgEl('line', { x1: 57, y1: 51, x2: 57, y2: 74, stroke: '#22d3ee', 'stroke-width': 2, class: 'weld-laser' }, headG);
      }
    } else if (cfg.id === 'armor_plate') {
      svgEl('rect', { x: 18, y: 61, width: 80, height: 10, rx: 1, fill: isActive ? '#ea580c' : '#475569', opacity: isActive ? 0.9 : 0.7 }, artG);
      for (const rx of [42, 74]) {
        const roller = svgEl('g', { class: isActive ? 'mill-roller' : '', style: `transform-origin:${rx}px 52px` }, artG);
        svgEl('circle', { cx: rx, cy: 52, r: 10, fill: '#334155', stroke: '#cbd5e1', 'stroke-width': 1.5 }, roller);
        svgEl('line', { x1: rx - 7, y1: 52, x2: rx + 7, y2: 52, stroke: '#fbbf24', 'stroke-width': 1.5 }, roller);
      }
      for (const rx of [42, 74]) {
        svgEl('circle', { cx: rx, cy: 80, r: 9, fill: '#334155', stroke: '#94a3b8', 'stroke-width': 1.4 }, artG);
      }
    } else {
      svgEl('rect', { x: 24, y: 80, width: 68, height: 10, rx: 2, fill: '#1e293b', stroke: '#34d399' }, artG);
      const arm = svgEl('g', { class: isActive ? 'assembler-arm' : '', style: 'transform-origin: 40px 80px' }, artG);
      svgEl('path', { d: 'M 40,80 L 48,50 L 76,56 L 76,72', fill: 'none', stroke: '#34d399', 'stroke-width': 3.5, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' }, arm);
      svgEl('circle', { cx: 48, cy: 50, r: 4, fill: '#e2e8f0' }, arm);
      svgEl('rect', { x: 68, y: 72, width: 16, height: 8, rx: 1, fill: '#38bdf8' }, artG);
    }

    // Machine info + live queue progress bar + direct click CTA in right half
    const sub1 = svgEl('text', { x: 114, y: 47, fill: '#94a3b8', 'font-size': 10 }, g);
    sub1.textContent = cfg.recipeLine;
    const sub2 = svgEl('text', {
      x: 114, y: 63,
      fill: queueJob ? '#fde68a' : '#cbd5e1',
      'font-size': 10.5,
      'font-weight': queueJob ? 700 : 400,
    }, g);
    sub2.textContent = statusText;

    let progFill = null;
    if (queueJob) {
      svgEl('rect', { x: 114, y: 69, width: 112, height: 5, rx: 2.5, fill: '#0b1520', stroke: '#253749', 'stroke-width': 0.7 }, g);
      progFill = svgEl('rect', {
        x: 114, y: 69, width: Math.max(4, Math.round((pct / 100) * 112)), height: 5, rx: 2.5,
        fill: cfg.accent,
        class: 'machine-prog-fill',
      }, g);
    }

    svgEl('rect', {
      x: 114, y: 80, width: 112, height: 22, rx: 4,
      fill: queueJob ? 'rgba(245, 158, 11, 0.22)' : isActive ? cfg.accent : 'rgba(56, 189, 248, 0.14)',
      stroke: cfg.accent, 'stroke-width': 1,
    }, g);
    const btnTxt = svgEl('text', {
      x: 170, y: 95, 'text-anchor': 'middle',
      fill: (!queueJob && isActive) ? '#09111a' : '#e2e8f0',
      'font-size': 10.5, 'font-weight': 700,
    }, g);
    btnTxt.textContent = cfg.ctaLabel;

    g.addEventListener('click', () => callbacks.onMachineClick?.(cfg.id));
    machineNodes[cfg.id] = { sig, stockPill, sub1, sub2, progFill, btnTxt };
  }

  function renderScene() {
    if (!activeState || !activeRules) return;
    const sc = activeState.ship_company;
    const builds = sc.shipyard_builds || [];
    const queue = sc.factory_queue || [];
    const anyBuildActive = builds.length > 0;
    const anyQueueActive = queue.length > 0;
    const now = performance.now();
    const anyBurst = Object.values(burstTimers).some((t) => t > now);

    // Pause heavy machinery CSS motion only when simulation is paused and no immediate burst is firing
    wrap.classList.toggle('is-sim-paused', !clockRunning && !anyBurst);
    wrap.dataset.simSpeed = String(clockSpeed);

    conveyorG.classList.toggle('is-active', anyBuildActive || anyQueueActive || anyBurst);

    const dailyCap = (sc.shipyard_labor_capacity || 40) / 30;
    syncDrydockBay(0, builds[0] || null, 38, dailyCap);
    syncDrydockBay(1, builds[1] || null, 574, dailyCap);

    const partsTotal = Object.values(sc.parts_inventory || {}).reduce((s, v) => s + Number(v || 0), 0);
    const dailyFac = ((sc.factory_labor_capacity || 90) / 30).toFixed(1);

    const machines = [
      {
        id: 'composites',
        name: '复合材料烧结炉',
        accent: '#f59e0b',
        stockText: `库存 ${Math.round(sc.industrial_goods?.composites || 0)}`,
        recipeLine: '矿4+能2 · 4h/件',
        statusLine: `市场价 ${(sc.market_prices?.composites ?? 6).toFixed(1)} · 空闲`,
        ctaLabel: '⚡ 投料排产 ×5',
      },
      {
        id: 'superconductors',
        name: '超导精密蚀刻机',
        accent: '#38bdf8',
        stockText: `库存 ${Math.round(sc.industrial_goods?.superconductors || 0)}`,
        recipeLine: '矿3+合2+能4 · 6h',
        statusLine: `市场价 ${(sc.market_prices?.superconductors ?? 10).toFixed(1)} · 空闲`,
        ctaLabel: '⚡ 投料排产 ×5',
      },
      {
        id: 'armor_plate',
        name: '重型装甲轧机',
        accent: '#fb923c',
        stockText: `库存 ${Math.round(sc.industrial_goods?.armor_plate || 0)}`,
        recipeLine: '合3+矿3+能2 · 5h',
        statusLine: `市场价 ${(sc.market_prices?.armor_plate ?? 9).toFixed(1)} · 空闲`,
        ctaLabel: '⚡ 投料排产 ×5',
      },
      {
        id: 'parts',
        name: '零件总装工作站',
        accent: '#34d399',
        stockText: `备件 ${partsTotal} 件`,
        recipeLine: `产线 ${dailyFac}h/日 (${sc.factory_labor_capacity}h/月)`,
        statusLine: `船坞 ${sc.shipyard_labor_capacity}h/月 · 队列 ${queue.length}`,
        ctaLabel: '⚙ 进入产线工坊',
      },
    ];

    machines.forEach((m, i) => {
      const mJobs = queue.filter((j) => j.machine_id === m.id);
      const running = mJobs.length > 0 || (burstTimers[m.id] || 0) > now;
      syncMachineCard(i, m, running, mJobs[0] || null, mJobs.length);
    });
  }

  function tickParticles(ts) {
    const dt = Math.min(0.05, (ts - lastTs) / 1000);
    lastTs = ts;

    const ctx = fxCanvas.getContext('2d');
    ctx.clearRect(0, 0, fxCanvas.width, fxCanvas.height);

    const builds = activeState?.ship_company?.shipyard_builds || [];
    const queue = activeState?.ship_company?.factory_queue || [];
    const speedBoost = clockRunning ? Math.min(2.0, 0.8 + clockSpeed * 0.35) : 0.25;

    // Emit live welding sparks from active drydock bays when sim is running (or mild ambient embers when paused)
    if (clockRunning || Object.values(burstTimers).some((t) => t > ts)) {
      builds.forEach((job, idx) => {
        if (idx > 1) return;
        const baseX = idx === 0 ? 38 : 574;
        if (job.stage_index === 1 || job.stage_index === 2) {
          if (Math.random() < 0.38 * speedBoost) {
            const wx = baseX + 210 + Math.sin(ts * 0.0022 + idx) * 85;
            spawnSpark(wx, 118, '#fbbf24', 2);
          }
          if (Math.random() < 0.22 * speedBoost) {
            spawnSpark(baseX + 368, 178, '#fde047', 1);
          }
        } else if (job.stage_index === 3 && Math.random() < 0.32 * speedBoost) {
          spawnSpark(baseX + 115, 134, '#38bdf8', 2);
        }
      });
    }

    // Machine sparks for actively queued jobs OR recent bursts
    const machineCoords = { composites: 84, superconductors: 336, armor_plate: 588, parts: 840 };
    const queuedSet = new Set(queue.map((j) => j.machine_id));
    for (const [mid, mx] of Object.entries(machineCoords)) {
      const bursting = (burstTimers[mid] || 0) > ts;
      const working = clockRunning && queuedSet.has(mid);
      if ((bursting && Math.random() < 0.55) || (working && Math.random() < 0.32 * speedBoost)) {
        const color = mid === 'superconductors' ? '#38bdf8' : mid === 'parts' ? '#34d399' : '#fbbf24';
        spawnSpark(mx, 378, color, bursting ? 2 : 1);
      }
    }

    // Update & draw sparks
    for (let i = sparks.length - 1; i >= 0; i--) {
      const p = sparks[i];
      p.life -= dt;
      if (p.life <= 0) {
        sparks.splice(i, 1);
        continue;
      }
      p.vy += 170 * dt;
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      const alpha = Math.max(0, p.life / p.maxLife);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = p.color;
      ctx.beginPath();
      ctx.arc(p.x, p.y, p.size, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    rafId = requestAnimationFrame(tickParticles);
  }

  rafId = requestAnimationFrame(tickParticles);

  return {
    update(state, rules, clockInfo = null) {
      activeState = state;
      activeRules = rules;
      if (clockInfo) {
        clockRunning = Boolean(clockInfo.running);
        clockSpeed = Number(clockInfo.speed || 1);
      }
      renderScene();
    },
    triggerBurst(targetId, toastText = '', toneOverride = null) {
      const now = performance.now();
      burstTimers[targetId] = now + 2200;
      const posMap = {
        composites: [12, 74, 'amber'],
        superconductors: [35, 74, 'cyan'],
        armor_plate: [57, 74, 'amber'],
        parts: [80, 74, 'emerald'],
        bay0: [25, 32, 'cyan'],
        bay1: [73, 32, 'cyan'],
      };
      const [xp, yp, defaultTone] = posMap[targetId] || [50, 50, 'cyan'];
      if (toastText) showFloatingToast(xp, yp, toastText, toneOverride || defaultTone);
      renderScene();
      setTimeout(() => renderScene(), 2300);
    },
    destroy() {
      if (rafId) cancelAnimationFrame(rafId);
      rafId = null;
    },
  };
}
