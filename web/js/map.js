/**
 * Interactive pseudo-3D star map (drag to orbit, wheel/buttons to zoom, click to drill down).
 */

const SVG_NS = 'http://www.w3.org/2000/svg';

function el(tag, text) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  return node;
}

function btn(text, onClick) {
  const node = el('button', text);
  node.type = 'button';
  node.onclick = onClick;
  return node;
}

export function mountStarMap(container, rules, initialState) {
  container.replaceChildren();
  const root = el('section');
  root.className = 'game-map';
  const crumbs = el('nav');
  crumbs.setAttribute('aria-label', '星图路径');
  const stage = el('div');
  stage.className = 'gm-stage';
  stage.tabIndex = 0;
  const lines = document.createElementNS(SVG_NS, 'svg');
  lines.setAttribute('aria-hidden', 'true');
  const scaleOut = el('output');
  const tools = el('div');
  tools.className = 'gm-tools';
  const detail = el('p');
  const hint = el('small', '拖动空白处旋转 · 滚轮缩放 · 点击星系钻取总部星球与驻留舰队');

  let state = initialState;
  let systemId = null;
  let leafId = null;
  let nodes = [];
  let edges = [];
  let frame = 0;
  let drag = null;
  let disposed = false;
  let yaw = 0.2;
  let pitch = -0.18;
  let zoom = 1.0;

  function reset() {
    yaw = 0.2;
    pitch = -0.18;
    zoom = 1.0;
  }

  function zoomBy(factor) {
    zoom = Math.max(0.55, Math.min(2.4, zoom * factor));
    draw();
  }

  tools.append(
    btn('缩小', () => zoomBy(1 / 1.2)),
    scaleOut,
    btn('放大', () => zoomBy(1.2)),
    btn('复位', () => {
      reset();
      draw();
    })
  );
  root.append(crumbs, stage, tools, detail, hint);
  container.append(root);

  function draw() {
    if (disposed || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const w = stage.clientWidth || 640;
      const h = stage.clientHeight || 380;
      const radius = Math.max(1, Math.min(w * 0.34, h * 0.33)) * zoom;
      const projected = nodes.map(({ point: [x, y, z], dom }) => {
        const side = x * Math.cos(yaw) + z * Math.sin(yaw);
        const depth = z * Math.cos(yaw) - x * Math.sin(yaw);
        const front = y * Math.sin(pitch) + depth * Math.cos(pitch);
        const persp = 3.8 / (3.8 - front);
        const px = w / 2 + radius * side * persp;
        const py = h / 2 + radius * (y * Math.cos(pitch) - depth * Math.sin(pitch)) * persp;
        dom.style.left = `${px}px`;
        dom.style.top = `${py}px`;
        dom.style.zIndex = String(Math.round(100 + front * 45));
        dom.style.setProperty('--gm-scale', String(Math.max(0.76, Math.min(1.28, persp))));
        return [px, py];
      });
      for (const { a, b, line } of edges) {
        const [x1, y1] = projected[a];
        const [x2, y2] = projected[b];
        line.setAttribute('x1', x1);
        line.setAttribute('y1', y1);
        line.setAttribute('x2', x2);
        line.setAttribute('y2', y2);
      }
      scaleOut.textContent = `${Math.round(zoom * 100)}%`;
    });
  }

  function orbit(i, count) {
    const angle = -2.1 + (i * 2 * Math.PI) / Math.max(1, count);
    return [Math.cos(angle), Math.sin(angle) * 0.88, Math.sin(angle * 2 + 0.5) * 0.45];
  }

  function navigate(sys, leaf) {
    systemId = sys;
    leafId = leaf;
    reset();
    refresh();
  }

  function refresh() {
    const systems = rules.systems || [];
    const sysMap = Object.fromEntries(systems.map((s) => [s.id, s]));
    const fleets = state?.industry?.fleets || [];
    const currentSys = sysMap[systemId] || null;
    if (!currentSys) {
      systemId = null;
      leafId = null;
    }

    const residents = fleets.filter((f) => f.system === systemId);
    const objects = residents.map((f) => ({ id: `fleet:${f.id}`, name: f.name, kind: '舰队', fleet: f }));
    if (systemId === 'home' && state?.homeworld) {
      objects.unshift({ id: 'planet', name: state.homeworld.name, kind: '总部星球' });
    }
    const leaf = objects.find((o) => o.id === leafId) || null;
    if (!leaf) leafId = null;

    crumbs.replaceChildren();
    const path = [[state?.company_name || '公司星图', () => navigate(null, null)]];
    if (currentSys) path.push([currentSys.name, () => navigate(systemId, null)]);
    if (leaf) path.push([leaf.name, null]);
    path.forEach(([label, act], idx) => {
      if (idx) crumbs.append(el('span', ' › '));
      if (!act || idx === path.length - 1) crumbs.append(el('strong', label));
      else crumbs.append(btn(label, act));
    });

    nodes = [];
    edges = [];
    lines.replaceChildren();
    stage.replaceChildren(lines);

    const add = (name, kind, point, onClick) => {
      const dom = onClick ? btn('', onClick) : el('div');
      dom.className = 'gm-node';
      dom.dataset.kind = kind;
      dom.append(el('i'), el('b', name), el('small', kind));
      stage.append(dom);
      nodes.push({ dom, point });
    };
    const link = (a, b) => {
      const line = document.createElementNS(SVG_NS, 'line');
      lines.append(line);
      edges.push({ a, b, line });
    };

    if (!currentSys) {
      systems.forEach((sys, i) => {
        const count = fleets.filter((f) => f.system === sys.id).length;
        const kind = sys.id === 'home' ? '总部星系' : count ? `星系 · ${count}舰队` : '星系';
        add(sys.name, kind, orbit(i, systems.length), () => navigate(sys.id, null));
      });
      const seen = new Set();
      systems.forEach((sys, i) => {
        for (const nb of sys.neighbors) {
          const j = systems.findIndex((s) => s.id === nb);
          const key = [Math.min(i, j), Math.max(i, j)].join('/');
          if (j >= 0 && i !== j && !seen.has(key)) {
            seen.add(key);
            link(i, j);
          }
        }
      });
      detail.textContent = `${systems.length} 个星系 · ${edges.length} 条超空间航道 · ${fleets.length} 支编队`;
    } else if (!leaf) {
      add(currentSys.name, '星系', [0, 0, 0], null);
      objects.forEach((obj, i) => {
        add(obj.name, obj.kind, orbit(i, objects.length), () => navigate(systemId, obj.id));
        link(0, i + 1);
      });
      const surveyed = Object.values(state?.survey?.targets || {}).filter((t) => t.system === systemId).length;
      detail.textContent = `${currentSys.name} · 驻留舰队 ${residents.length} 支 · 已调查小行星 ${surveyed}/${currentSys.asteroids}`;
    } else {
      add(leaf.name, leaf.kind, [0, 0, 0], null);
      if (leaf.fleet) {
        const routeNames = (leaf.fleet.route || []).map((id) => sysMap[id]?.name || id);
        detail.textContent = `驻地：${currentSys.name} · 编制：${leaf.fleet.ships} 艘 · ${
          routeNames.length ? '航线：' + routeNames.join(' → ') : '待命'
        }`;
      } else {
        const bCount = Object.values(state.homeworld.buildings || {}).reduce((a, b) => a + b, 0);
        detail.textContent = `总部星球：${leaf.name}（${state.homeworld.planet_class}）· 人口 ${state.homeworld.population} · 已建建筑 ${bCount} 座`;
      }
    }
    draw();
  }

  const ac = new AbortController();
  const on = (type, fn, opts = {}) => stage.addEventListener(type, fn, { ...opts, signal: ac.signal });
  on(
    'wheel',
    (e) => {
      e.preventDefault();
      zoomBy(Math.exp(-Math.sign(e.deltaY) * 0.12));
    },
    { passive: false }
  );
  on('pointerdown', (e) => {
    if (drag || e.button !== 0 || e.target.closest('button')) return;
    stage.setPointerCapture(e.pointerId);
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY };
  });
  on('pointermove', (e) => {
    if (drag?.id !== e.pointerId) return;
    yaw += (e.clientX - drag.x) * 0.009;
    pitch += (e.clientY - drag.y) * 0.009;
    drag.x = e.clientX;
    drag.y = e.clientY;
    draw();
  });
  on('lostpointercapture', (e) => {
    if (drag?.id === e.pointerId) drag = null;
  });

  const ro = new ResizeObserver(draw);
  ro.observe(stage);
  refresh();

  return {
    update(next) {
      if (disposed) return;
      if (state?.save_id !== next?.save_id) {
        systemId = null;
        leafId = null;
        reset();
      }
      state = next;
      refresh();
    },
    destroy() {
      disposed = true;
      ac.abort();
      ro.disconnect();
      cancelAnimationFrame(frame);
      root.remove();
    },
  };
}
