/**
 * StarCompany V2.3 · Live Animated 3-Scale Assembly Yards & 7-Component-Workshop Scene
 * ------------------------------------------------------------------------------------
 * Retained SVG industrial architecture (clean zero-spark layout for crisp legibility).
 * Updates progress bars & 7-workshop JIT queues in-place on daily ticks without losing
 * input focus or distracting overlays.
 */

import { HULL_META, WORKSHOP_META, YARD_SCALE_MAP } from './corp_art.js';

const SVG_NS = 'http://www.w3.org/2000/svg';
const STAGE_LABELS = ['⓪ 车间备件', '① 龙骨合拢', '② 动力热控', '③ 试航验收'];

const MODE_SHORT = {
  dedicated_flow_line: '流水线',
  flexible_job_shop: '柔性坊',
  oem_outsource: '外包OEM',
};

function svgEl(tag, attrs = {}, parent = null) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v != null) el.setAttribute(k, String(v));
  }
  if (parent) parent.appendChild(el);
  return el;
}

const HULL_PATHS = {
  corvette: 'M -74,-13 L -36,-22 L 34,-18 L 78,-6 L 86,0 L 78,6 L 34,18 L -36,22 L -74,13 L -64,0 Z',
  destroyer: 'M -82,-15 L -36,-25 L 40,-20 L 84,-7 L 92,0 L 84,7 L 40,20 L -36,25 L -82,15 L -70,0 Z',
  cruiser: 'M -90,-18 L -40,-28 L 44,-24 L 90,-8 L 98,0 L 90,8 L 44,24 L -40,28 L -90,18 L -76,0 Z',
  battleship: 'M -96,-22 L -42,-32 L 50,-28 L 94,-10 L 104,0 L 94,10 L 50,28 L -42,32 L -96,22 L -82,0 Z',
  mining: 'M -70,-16 L -20,-22 L 52,-20 L 74,-11 L 74,11 L 52,20 L -20,22 L -70,16 L -60,0 Z',
  freighter: 'M -82,-18 L -30,-24 L 60,-23 L 84,-11 L 84,11 L 60,23 L -30,24 L -82,18 L -70,0 Z',
  colony: 'M -84,-17 L -32,-27 L 54,-25 L 88,-7 L 96,0 L 88,7 L 54,25 L -32,27 L -84,17 L -72,0 Z',
  survey: 'M -64,-10 L -28,-17 L 34,-14 L 74,-5 L 86,0 L 74,5 L 34,14 L -28,17 L -64,10 L -54,0 Z',
};

export function mountCorpDrydockScene(hostEl, { onUpgradeWorkshop, onInspectJob } = {}) {
  hostEl.replaceChildren();

  const wrap = document.createElement('div');
  wrap.className = 'v2-drydock-scene-wrap';

  const svg = svgEl('svg', {
    viewBox: '0 0 1120 392',
    class: 'v2-drydock-svg',
    role: 'img',
    'aria-label': '三级总装船坞与七大组件车间实时作业遥测图',
  });

  wrap.append(svg);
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
  svgEl('rect', { width: 8, height: 16, fill: '#d97706', opacity: 0.72 }, hazardPat);

  const upperClip = svgEl('clipPath', { id: 'v2DockClip' }, defs);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 228 }, upperClip);

  const bgG = svgEl('g', {}, svg);
  svgEl('rect', { x: 0, y: 0, width: 1120, height: 392, fill: 'url(#v2CorpSky)' }, bgG);
  svgEl('image', {
    href: 'assets/drydock_vista_bg.jpg', decoding:'sync',
    x: 0,
    y: -36,
    width: 1120,
    height: 290,
    preserveAspectRatio: 'xMidYMid slice',
    opacity: 0.45,
    'clip-path': 'url(#v2DockClip)',
  }, bgG);

  // Upper gantry truss
  svgEl('rect', { x: 14, y: 10, width: 1092, height: 12, rx: 2, fill: '#172536', stroke: '#334155', 'stroke-width': 1 }, bgG);
  for (let tx = 28; tx < 1084; tx += 36) {
    svgEl('line', { x1: tx, y1: 10, x2: tx + 18, y2: 22, stroke: '#334155', 'stroke-width': 1.1 }, bgG);
    svgEl('line', { x1: tx + 18, y1: 10, x2: tx + 36, y2: 22, stroke: '#334155', 'stroke-width': 1.1 }, bgG);
  }

  // Deck hazard divider & lower 7-workshop floor
  svgEl('rect', { x: 0, y: 228, width: 1120, height: 8, fill: 'url(#v2Hazard)' }, bgG);
  svgEl('rect', { x: 0, y: 236, width: 1120, height: 156, fill: '#07101b' }, bgG);

  // JIT Automated Component Rail connecting 7 Workshops -> 3 Scaled Final Assembly Yards
  const convG = svgEl('g', {}, svg);
  svgEl('rect', { x: 16, y: 244, width: 1028, height: 15, rx: 3, fill: '#101e2e', stroke: '#293d52', 'stroke-width': 1 }, convG);
  const convTrack = svgEl('line', {
    x1: 22, y1: 251.5, x2: 1038, y2: 251.5,
    stroke: '#38bdf8', 'stroke-opacity': 0.55, 'stroke-width': 2.4, 'stroke-dasharray': '12 10',
  }, convG);

  // Right freight lift
  svgEl('rect', { x: 1052, y: 28, width: 52, height: 232, rx: 4, fill: '#0d1a28', stroke: '#334155', 'stroke-width': 1.1 }, convG);
  svgEl('line', { x1: 1078, y1: 34, x2: 1078, y2: 254, stroke: '#334155', 'stroke-dasharray': '5 5', 'stroke-width': 1.5 }, convG);
  svgEl('rect', { x: 1059, y: 196, width: 38, height: 18, rx: 3, fill: '#1e293b', stroke: '#f59e0b', 'stroke-width': 1.4 }, convG);

  const baysHost = svgEl('g', {}, svg);
  const workshopsHost = svgEl('g', {}, svg);

  let destroyed = false;

  svg.addEventListener('click', (ev) => {
    const job = ev.target.closest('[data-scene-job]');
    if (job) return onInspectJob?.(job.dataset.sceneJob);
    const upg = ev.target.closest('[data-scene-upgrade-ws]');
    if (upg) onUpgradeWorkshop?.(upg.getAttribute('data-scene-upgrade-ws'));
  });

  svg.addEventListener('keydown', ev => {
    if (ev.key === 'Enter' && ev.target.dataset.sceneJob) onInspectJob?.(ev.target.dataset.sceneJob);
  });

  function update(ctx) {
    if (destroyed || !ctx) return;
    const yards = ctx.assemblyYards || [];
    const jobs = ctx.shipyardJobs || [];
    const bpMap = new Map((ctx.blueprints || []).map((b) => [b.id, b]));
    const wsTasks = ctx.workshopTasks || [];

    // Build visual berth slots grouped across Small / Medium / Capital yards (up to 4 shown cleanly)
    const berthSlots = [];
    for (const scale of ['small', 'medium', 'capital']) {
      const y = yards.find((item) => item.scale === scale);
      const count = Number(y?.berths || 0);
      const scaleJobs = jobs.filter(j => j.yard_scale === scale && !j.milestone_schedule?.in_layup_mooring);
      for (let k = 0; k < Math.max(count, scaleJobs.length); k++) {
        berthSlots.push({
          scale,
          index: k + 1,
          built: k < count,
          daily: y.daily_labor_per_berth,
          job: scaleJobs[k] || null,
        });
      }
    }
    // Always display at least 3 slots (including Capital unbuilt placeholder if Capital=0)
    if (!berthSlots.some((s) => s.scale === 'capital')) {
      berthSlots.push({ scale: 'capital', index: 1, built: false, daily: null, job: null });
    }
    const visibleSlots = berthSlots;
    const slotCount = Math.max(2, visibleSlots.length);
    const bayW = Math.floor(1024 / slotCount);

    baysHost.replaceChildren();

    visibleSlots.forEach((slot, i) => {
      const bx = 16 + i * (bayW + 4);
      const bw = bayW - 4;
      const cx = bx + bw / 2;
      const cy = 118;
      const job = slot.job;
      const sm = YARD_SCALE_MAP.get(slot.scale) || { short: slot.scale, accent: '#38bdf8' };

      const g = svgEl('g', {}, baysHost);
      if (job) {
        g.dataset.sceneJob = job.id;
        g.setAttribute('role', 'button');
        g.setAttribute('aria-label', job.hull_custom_name || job.blueprint_id);
        g.setAttribute('tabindex', '0');
      }
      svgEl('rect', {
        x: bx, y: 28, width: bw, height: 192, rx: 7,
        fill: !slot.built
          ? 'rgba(8, 12, 20, 0.45)'
          : job
            ? 'rgba(8, 22, 38, 0.82)'
            : 'rgba(8, 16, 28, 0.56)',
        stroke: !slot.built
          ? 'rgba(100, 116, 139, 0.3)'
          : job
            ? sm.accent
            : 'rgba(71, 85, 105, 0.42)',
        'stroke-dasharray': !slot.built ? '5 4' : null,
        'stroke-width': 1.35,
      }, g);

      const headTxt = svgEl('text', {
        x: bx + 11, y: 46, fill: !slot.built ? '#64748b' : sm.accent,
        'font-family': 'ui-monospace,monospace', 'font-size': 10.5, 'font-weight': 700,
      }, g);

      if (!slot.built) {
        headTxt.textContent = `${sm.short} · 未建泊位`;
        const lockT = svgEl('text', {
          x: cx, y: cy + 4, 'text-anchor': 'middle', fill: '#64748b',
          'font-family': 'ui-monospace,monospace', 'font-size': 11,
        }, g);
        lockT.textContent = '扩建巨构总装坞后承建战列舰';
        return;
      }

      if (job) {
        const bp = bpMap.get(job.blueprint_id);
        const hull = bp?.hull_class || 'corvette';
        const pct = Math.min(100, Math.round((Number(job.completed_labor || 0) / Math.max(1, Number(job.total_labor || 1))) * 100));
        const stg = Math.min(3, Math.max(0, Number(job.stage_index ?? 0)));
        const title = job.hull_custom_name || bp?.name || job.blueprint_id;
        headTxt.textContent = `${sm.short}#${slot.index} · ${String(title).slice(0, 12)}`;

        const badgeTxt = svgEl('text', {
          x: bx + bw - 10, y: 46, 'text-anchor': 'end',
          fill: stg === 0 ? '#fbbf24' : '#34d399',
          'font-family': 'ui-monospace,monospace', 'font-size': 10,
        }, g);
        badgeTxt.textContent = `${job.is_prototype_trial ? '★试航 ' : ''}${STAGE_LABELS[stg]}`;

        const scaleDraw = slotCount >= 4 ? 0.78 : slotCount === 3 ? 0.96 : 1.14;
        const shipG = svgEl('g', { transform: `translate(${cx}, ${cy}) scale(${scaleDraw})` }, g);
        svgEl('line', { x1: -92, y1: 0, x2: 92, y2: 0, stroke: sm.accent, 'stroke-opacity': 0.32, 'stroke-dasharray': '4 3' }, shipG);
        svgEl('path', {
          d: HULL_PATHS[hull] || HULL_PATHS.corvette,
          fill: stg >= 1 ? 'rgba(14, 48, 78, 0.86)' : 'rgba(14, 48, 78, 0.24)',
          stroke: stg === 0 ? '#fbbf24' : sm.accent,
          'stroke-width': stg >= 2 ? 2.1 : 1.4,
          'stroke-dasharray': stg === 0 ? '6 4' : null,
        }, shipG);

        if (stg >= 1) {
          const weldX = bx + 24 + ((bw - 48) * pct) / 100;
          svgEl('line', { x1: weldX, y1: 28, x2: weldX, y2: cy - 16, stroke: '#f59e0b', 'stroke-width': 2 }, g);
          svgEl('circle', { cx: weldX, cy: cy - 14, r: 3.3, fill: '#fde047' }, g);
        }

        svgEl('rect', { x: bx + 11, y: 194, width: bw - 22, height: 7, rx: 3.5, fill: '#0f172a' }, g);
        svgEl('rect', {
          x: bx + 11, y: 194, width: ((bw - 22) * pct) / 100, height: 7, rx: 3.5,
          fill: stg === 0 ? '#f59e0b' : sm.accent,
        }, g);
        const foot = svgEl('text', {
          x: bx + 11, y: 186, fill: '#cbd5e1', 'font-family': 'ui-monospace,monospace', 'font-size': 9.8,
        }, g);
        foot.textContent = `${HULL_META[hull]?.short || hull} · ${job.completed_labor}/${job.total_labor}h`;
      } else {
        headTxt.textContent = `${sm.short}#${slot.index} · 待命`;
        const idleTxt = svgEl('text', {
          x: cx, y: cy + 4, 'text-anchor': 'middle', fill: '#475569',
          'font-family': 'ui-monospace,monospace', 'font-size': 10.8,
        }, g);
        idleTxt.textContent = `空闲泊位 (${slot.daily} h/日)`;
      }
    });

    // Lower deck: All 7 Dedicated 1:1 Component Workshops!
    workshopsHost.replaceChildren();
    const wsMap = new Map((ctx.workshops || []).map((w) => [w.id, w]));
    const anyActive = jobs.length > 0 || wsTasks.length > 0;
    convTrack.setAttribute('class', anyActive ? 'v2-conveyor-active' : '');

    const wsW = 148;
    const gap = 8;
    WORKSHOP_META.forEach((slot, idx) => {
      const wx = 16 + idx * (wsW + gap);
      const wy = 266;
      const ws = wsMap.get(slot.id);
      if (!ws) return;
      const myTasks = wsTasks.filter((t) => t.workshop_id === slot.id);
      const front = myTasks[0] || null;
      const modeLbl = MODE_SHORT[ws.line_mode] || '柔性坊';

      const g = svgEl('g', {}, workshopsHost);
      svgEl('rect', {
        x: wx, y: wy, width: wsW, height: 114, rx: 7,
        fill: front ? 'rgba(12, 27, 44, 0.94)' : 'rgba(10, 18, 30, 0.84)',
        stroke: front ? slot.accent : 'rgba(71, 85, 105, 0.42)',
        'stroke-width': front ? 1.5 : 1.1,
      }, g);

      const t1 = svgEl('text', {
        x: wx + 8, y: wy + 18, fill: '#f1f5f9', 'font-size': 10.8, 'font-weight': 700,
      }, g);
      t1.textContent = `${slot.short} Lv.${ws.level}`;

      const modeT = svgEl('text', {
        x: wx + 8, y: wy + 34, fill: ws.retool_days_left > 0 ? '#fbbf24' : slot.accent,
        'font-family': 'ui-monospace,monospace', 'font-size': 9.4,
      }, g);
      modeT.textContent = ws.retool_days_left > 0 ? `换模剩 ${ws.retool_days_left}d` : `${modeLbl} · ${ws.base_daily_labor} 基础工时/日`;

      if (onUpgradeWorkshop) {
        const upgG = svgEl('g', { 'data-scene-upgrade-ws': slot.id, cursor:'pointer' }, g);
        svgEl('rect', {
          x: wx + wsW - 42, y: wy + 6, width: 35, height: 16, rx: 4,
          fill: 'rgba(56,189,248,0.16)', stroke: slot.accent, 'stroke-width': 0.9,
        }, upgG);
        const upgT = svgEl('text', {
          x: wx + wsW - 24.5, y: wy + 17, 'text-anchor': 'middle', fill: '#e0f2fe',
          'font-family': 'ui-monospace,monospace', 'font-size': 8.5,
        }, upgG);
        upgT.textContent = `升级`;
      }

      if (front) {
        const pct = Math.min(100, Math.round((Number(front.completed_labor) / Math.max(1, Number(front.total_labor))) * 100));
        const jobTxt = svgEl('text', {
          x: wx + 8, y: wy + 58, fill: '#e2e8f0', 'font-family': 'ui-monospace,monospace', 'font-size': 9.5,
        }, g);
        jobTxt.textContent = `${String(front.component_name || front.component_id).slice(0, 9)} ×${front.quantity}`;

        svgEl('rect', { x: wx + 8, y: wy + 68, width: wsW - 16, height: 6, rx: 3, fill: '#0f172a' }, g);
        svgEl('rect', {
          x: wx + 8, y: wy + 68, width: ((wsW - 16) * pct) / 100, height: 6, rx: 3,
          fill: slot.accent,
        }, g);

        const qTxt = svgEl('text', {
          x: wx + 8, y: wy + 94, fill: '#94a3b8', 'font-family': 'ui-monospace,monospace', 'font-size': 9.2,
        }, g);
        qTxt.textContent = `队列 ${myTasks.length} 单 · ${front.completed_labor}/${front.total_labor}`;
      } else {
        const idle = svgEl('text', {
          x: wx + 8, y: wy + 68, fill: '#64748b', 'font-size': 10,
        }, g);
        idle.textContent = ws.line_mode === 'oem_outsource' ? '外包协作直采' : '按单 JIT 待命';
      }
    });
  }

  return {
    update,
    destroy() {
      destroyed = true;
      hostEl.replaceChildren();
    },
  };
}
