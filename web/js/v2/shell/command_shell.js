import { morphHtml } from '../../dom_morph.js';
import { planetDossier } from '../../lord_ui.js';
import { statecraft, politicalTabs } from '../lord/statecraft.js';

import { captureWargearState, restoreWargearState, resetWargear } from '../../vanguard_wargear_ui.js';
import { workspace, shortcuts } from './workspace.js';
import { renderHud } from './hud.js';
import { worldHost } from './world_host.js';
import { renderOutliner, cancelWork } from './outliner.js';
import { workflow, bottomBar } from './bottom_bar.js';
import { fromTab, tutorialBridge } from './tutorial_bridge.js';
import { tooltip } from '../ui/tooltip.js';
import { explainPanel } from '../ui/explain_panel.js';
import { esc, tabs } from '../ui/primitives.js';
import { lordDomains } from '../lord/domains.js';
import { corpDomains } from '../corp/domains.js';
import { orders } from './orders.js';
import { industrial } from './industrial.js';
import { layers, planetRoute, territory } from '../lord/territory.js';
import { createScheduler } from '../runtime/scheduler.js';

const factions = [
  ['void_swarm', '噬星虫潮'],
  ['ironfang_holds', '铁牙孢子战帮'],
  ['starweave_court', '织星古舟遗裔'],
  ['silicant_concord', '硅枢铸炉修会'],
  ['inversewake_covenant', '裂隙熵蚀战团'],
];
export function chronicleLines(feed, polities) {
  const names = new Map(factions);
  for (const p of polities) if (p.name && p.name !== p.id && !names.has(p.id)) names.set(p.id, p.name);
  return feed.map((line) => {
    const text = line.replace(/[a-zA-Z0-9_]+/g, (id) => names.get(id) || id);
    return `<p>${esc(text)}</p>`;
  }).join('');
}

export function commandShell(mount, store, commands, auth, dispatch, feed, notify, initialState = null) {
  const role = store.scope.seat,
    lord = role === 'lord';
  const domains = lord ? lordDomains : corpDomains;
  const { s, navigate, travel, capture: captureWorkspace } = workspace(role, initialState?.workspace);
  if (initialState?.wargear) restoreWargearState(initialState.wargear);
  const lifetime = new AbortController(),
    { signal } = lifetime;
  const scheduler = createScheduler(store);
  const root = document.createElement('div');
  root.className = 'bridge';
  mount.replaceChildren(root);
  morphHtml(
    root,
    `<header><div class="command"></div></header>
    <section class="ribbon" hidden></section>
    <div class="board">
      <nav class="rail" aria-label="指挥域">${domains
        .map(
          ([id, label, icon]) =>
            `<button data-domain="${id}" data-tutorial-target="${id}"><i>${icon}</i>${label}</button>`,
        )
        .join('')}</nav>
      <main><div class="brow"></div><div class="stage">
        <div class="world"><canvas class="v2-map-canvas" data-tutorial-target="map" data-${role}-map-canvas></canvas><div class="layers"></div></div>
        <div class="surface" hidden></div>
        <div class="desk" hidden>
          <div class="planet-summary" hidden></div>
          <section class="planet-list" hidden><h2>行星总表</h2><table><thead></thead><tbody></tbody></table></section>
          <div class="industrial" hidden></div><div class="statecraft" hidden></div>
          <div class="domain-host"></div>
        </div>
      </div></main>
      <aside class="outliner"><div class="fold"></div><section class="queue"></section>
        <section class="inspector"><div class="context"></div><div class="dossier"></div></section></aside>
    </div>
    <footer></footer>
    <aside class="drawer orders" hidden tabindex="-1" aria-label="专项指令"></aside><aside class="delivery" aria-live="polite" hidden></aside><aside class="drawer jit" aria-label="船坞核价" tabindex="-1" hidden></aside><aside class="drawer chronicle" tabindex="-1" hidden></aside>
    <aside class="drawer explain" role="dialog" aria-modal="false" aria-label="因果解释" tabindex="-1" hidden></aside>
    <div id="sc-tip" role="tooltip" hidden></div>`,
  );
  const $ = (q) => root.querySelector(q);
  // Keep notifications in their own row between the board and coach, even on the map.
  const stack = mount.parentElement.querySelector('[data-v2-toasts]');
  if (stack) {
    root.append(stack);
    signal.addEventListener('abort', () => mount.after(stack), { once: true });
  }
  const hideTip = tooltip(root, signal);

  const host = document.createElement('div');
  host.className = 'planet-file';
  const atlas = worldHost($('canvas'), role, onSystem, s.viewport);
  const getView = () => store.view;
  const sendCmd = (cmd, done) => commands.submit(cmd, done);
  const onPlanet = (id, lens = 'surface') => go(planetRoute(id, lens));
  const dossier =
    lord &&
    planetDossier(host, {
      signal,
      sendCmd,
      getView,
      onPlanet,
      onSystem,
      onRoute(tab, section) {
        const r = fromTab(role, tab, section);
        if (r) go(r);
      },
    });
  const drawTerritory = lord ? territory(root, signal, go, sendCmd, dossier) : null;
  const politics =
    lord && statecraft($('.statecraft'), { signal, s, go, draw, onSystem, getView, auth, sendCmd });
  const work = industrial(root, {
    signal,
    s,
    commands,
    getView,
    auth,
    go,
    draw,
    closeDrawer,
    notify,
    initialState: initialState?.industrial || null,
  });
  const bridge = tutorialBridge(root, { role, signal, go, sendCmd, s, closeDrawer });
  const catalog = orders($('.orders'), { signal, getView, sendCmd, go, closeDrawer, role });
  const panel = explainPanel($('.explain'), commands, auth, go, signal, () => {
    s.drawer = null;
  });
  let mode = initialState?.mode || (lord ? 'polity' : 'resources'),
    currentPlanet,
    systemId = initialState?.systemId,
    locate = false,
    lastRoute = '';
  function onSystem(id) {
    s.rightCollapsed = false;
    go({
      domain: lord ? 'territory' : 'starmap',
      subtab: lord ? 'map' : 'routes',
      focus: { kind: 'system', id },
    });
  }
  function closeDrawer() {
    if (s.drawer === 'orders') catalog.close();
    if (s.drawer === 'jit_quote') work.close();
    panel.close();
    $('.chronicle').hidden = true;
    morphHtml($('.chronicle'), '');
    s.drawer = null;
  }
  function go(r) {
    if (signal.aborted) return;
    atlas.map.dismissHint();
    closeDrawer();
    navigate(r);
    locate = !!r.focus;
    draw();
  }
  function draw() {
    if (!store.view || signal.aborted) return false;
    const v = store.view,
      sub = s.subtabByDomain[s.domain];
    root.dataset.domain = s.domain;
    const planets = v.galaxy.systems.flatMap((sys) => sys.planets);
    const p = s.focus?.kind === 'planet' ? planets.find((x) => x.id === s.focus.id) : null;
    const sysId = p?.system_id || (s.focus?.kind === 'system' ? s.focus.id : null);
    const home = lord
      ? v.polities.find((x) => x.id === v.seat.polity_id)?.capital_system_id
      : v.corp.hq_system_id;
    const sys = v.galaxy.systems.find((x) => x.id === (sysId || systemId || home));
    if (
      (s.focus?.kind === 'planet' && !p) ||
      (s.focus?.kind === 'system' && !sys) ||
      (p && p.owner_polity !== v.seat.polity_id && !['orbit', 'surface'].includes(s.lens))
    ) {
      notify('对象已不可用，已返回列表。');
      navigate({ domain: lord ? 'territory' : 'starmap', subtab: lord ? 'planets' : 'routes' }, false);
      return draw();
    }
    currentPlanet = p;
    systemId = sys?.id;
    const spatial =
      (s.domain === 'territory' && sub === 'map' && (!p || s.lens === 'orbit')) ||
      (s.domain === 'starmap' && sub === 'routes');
    root.classList.toggle('collapsed', s.rightCollapsed);
    for (const b of root.querySelectorAll('.rail button'))
      b.setAttribute('aria-pressed', b.dataset.domain === s.domain);
    const ruleMap = s.domain === 'territory' && s.lens === 'rule';
    $('.stage').classList.toggle('ruling', ruleMap);
    $('.world').hidden = !spatial && !ruleMap;
    $('.desk').hidden = spatial || s.lens === 'surface';
    if (spatial || ruleMap || locate) atlas.update(v, ruleMap ? 'governance' : mode, systemId, locate);
    locate = false;
    const parent = spatial ? $('.dossier') : $('.domain-host');
    if (lord && host.parentElement !== parent) parent.append(host);
    host.hidden = !lord || s.domain !== 'territory' || s.lens === 'surface' || sub === 'planets';
    const lensTabs = drawTerritory?.(v, s, p, sys) || '';
    const title = domains.find(([id]) => id === s.domain)[1];
    const specialTabs = {
      territory: [
        ['map', '星图'],
        ['planets', '行星总表'],
      ],
      ...politicalTabs,
      ...work.tabs,
    };
    morphHtml(
      $('.brow'),
      `<strong>${title}</strong>${
        p
          ? `<button data-system="${esc(systemId)}">${esc(sys?.name)}</button> / ${esc(p.name)} ${lensTabs}`
          : tabs(specialTabs[s.domain] || [], sub, 'subtab')
      }${spatial ? '<span></span><button data-map="out">−</button><button data-map="in">＋</button><button data-map="fit">全图</button>' : ''}`,
    );
    $('.layers').hidden = !spatial;
    if (spatial) morphHtml($('.layers'), tabs(layers, mode, 'layer'));

    const route = [s.domain, sub, s.focus?.kind, s.focus?.id, s.lens].join('/');
    if (route !== lastRoute) {
      $('.desk').scrollTop = 0;
      $('.inspector').scrollTop = 0;
      lastRoute = route;
    }
    if (lord) politics(v, sub);
    work.render(v, sub, sys, route);
    if (!lord) {
      const ctx = s.workContext;
      const bp = v.corp.blueprints.find((x) => x.id === ctx.blueprintId);
      const job =
        v.corp.shipyard_jobs.find((x) => x.id === ctx.orderId) ||
        (ctx.opId && v.corp.shipyard_jobs.find((x) => x.lot_id === ctx.opId)) ||
        (!ctx.orderId && bp && v.corp.shipyard_jobs.find((x) => x.blueprint_id === bp.id));
      if (job) {
        ctx.orderId = job.id;
        ctx.blueprintId = job.blueprint_id;
        ctx.opId = job.lot_id;
      } else if (
        ctx.orderId &&
        ![...v.contracts.procurements, ...v.contracts.tenders].some((p) => p.id === ctx.orderId)
      )
        delete ctx.orderId;
      if (
        ctx.shipId &&
        !v.corp.corp_ships.some((sh) => sh.id === ctx.shipId) &&
        !v.military.ships.some((sh) => sh.id === ctx.shipId)
      )
        delete ctx.shipId;
    }
    const detail = p
      ? `<small>行星 / ${esc(p.id)}</small><h2>${esc(p.name)}</h2><p>区划 ${p.used_districts} / ${p.max_districts} · 建筑 ${p.used_building_slots} / ${p.max_building_slots}</p>
      ${p.owner_polity === v.seat.polity_id ? `<button data-planet-link="${esc(p.id)}" data-to="rule">治理与矿权 →</button>` : ''}`
      : `<small>星系档案</small><h2>${esc(sys?.name || '未知星域')}</h2>`;
    const objects =
      lord && sys
        ? sys.planets
            .map((pl) => `<button data-planet-link="${esc(pl.id)}">◎ ${esc(pl.name)}</button>`)
            .join('')
        : '';
    const job = lord ? null : v.corp.shipyard_jobs.find((j) => j.id === s.workContext.orderId);
    const label = (key, id) => {
      if (key === 'componentId') return v.corp.science?.components.find((c) => c.id === id)?.name;
      if (key === 'blueprintId') return v.corp.blueprints.find((c) => c.id === id)?.name;
      if (key === 'shipId')
        return [...v.military.ships, ...v.corp.corp_ships].find((sh) => sh.id === id)?.name;
      if (key === 'orderId') return v.contracts.tenders.find((t) => t.id === id)?.title;
    };
    const context = lord
      ? ''
      : Object.entries(s.workContext)
          .filter(([key, id]) => id && !(job && ['orderId', 'blueprintId'].includes(key)))
          .map(
            ([key, id]) =>
              `<p>${{ componentId: '部件', blueprintId: '蓝图', orderId: '订单', shipId: '舰船', opId: '批次' }[key]} · ${esc(label(key, id) || id)}</p>`,
          )
          .join('');
    const progress = job
      ? `<section class="order-progress"><h3>在建 · ${esc(label('blueprintId', job.blueprint_id) || '舰船')}</h3>
         ${job.hull_custom_name ? `<small>${esc(job.hull_custom_name)}</small>` : ''}
         <progress max="${job.total_labor}" value="${job.completed_labor}"></progress><small>工时 ${job.completed_labor} / ${job.total_labor}</small></section>`
      : '';
    renderOutliner(root, v, s, context + progress + detail + objects);
    bottomBar($('footer'), s, role, v);
    bridge.render(v);
    if (s.drawer === 'chronicle') drawChronicle();
  }
  function drawChronicle() {
    const el = $('.chronicle');
    el.hidden = false;
    morphHtml(
      el,
      `<button class="exit" data-action="escape">×</button><h2>星区编年</h2>${work.chronicle()}${chronicleLines(feed, store.view.polities)}`,
    );
  }
  function action(key, n) {
    if (key === 'collapse') {
      s.rightCollapsed = !s.rightCollapsed;
      draw();
    } else if (key === 'escape') {
      hideTip();
      atlas.map.dismissHint();
      if (s.drawer) return closeDrawer();
      if ($('.commands[open]')) return $('.commands').removeAttribute('open');
      if (currentPlanet) return onSystem(systemId);
      if (s.historyIdx > 0) action('prev');
    } else if (key === 'next' || key === 'prev') {
      closeDrawer();
      travel(key === 'prev' ? -1 : 1);
      locate = true;
      draw();
    } else if (key === 'capital')
      onSystem(store.view.polities.find((p) => p.id === store.view.seat.polity_id).capital_system_id);
    else if (key === 'orders') {
      closeDrawer();
      s.drawer = 'orders';
      catalog.open();
    } else if (key === 'chronicle') {
      closeDrawer();
      s.drawer = 'chronicle';
      drawChronicle();
      $('.chronicle').focus();
    } else dispatch(key, n);
  }
  $('.chronicle').addEventListener(
    'click',
    (e) => {
      if (e.target.closest('.exit')) closeDrawer();
    },
    { signal },
  );
  shortcuts(signal, action);
  root.addEventListener(
    'pointerdown',
    (e) => {
      if (!e.target.closest('.commands')) $('.commands[open]')?.removeAttribute('open');
    },
    { signal },
  );
  root.addEventListener(
    'click',
    (e) => {
      const b = e.target.closest('button');
      if (b?.dataset.deckSelectZ != null) s.viewport.deckLayer = Number(b.dataset.deckSelectZ);
      if (!b || b.closest('.planet-file,.nobles,.surface,.drawer,.coach')) return;
      const d = b.dataset,
        v = store.view;
      if (!v) return;
      hideTip();
      $('.commands[open]')?.removeAttribute('open');
      if (d.jumpTab && lord && !b.closest('.statecraft')) {
        const route = fromTab(role, d.jumpTab, d.jumpSocietyPage || d.jumpSection);
        if (route) go({ ...route, lens: d.jumpSocietySubtab });
      } else if (d.action) action(d.action);
      else if (d.speed) action('speed', Number(d.speed));
      else if (d.step) action('step', Number(d.step));
      else if (d.domain) go({ domain: d.domain, subtab: d.sub });
      else if (d.subtab) go({ domain: s.domain, subtab: d.subtab });
      else if (d.planetLink) onPlanet(d.planetLink, d.to || 'orbit');
      else if (d.system) onSystem(d.system);
      else if (d.lens) onPlanet(currentPlanet.id, d.lens);
      else if (d.layer) {
        mode = d.layer;
        draw();
      } else if (d.map)
        d.map === 'fit' ? atlas.map.fitToScreen() : atlas.map.zoomBy(d.map === 'in' ? 1.25 : 0.8);
      else if (d.explain) {
        closeDrawer();
        s.drawer = 'explain';
        panel.open(b);
      } else if (d.kpi) go(v.hud_pulse.kpis.find((k) => k.id === d.kpi).route_target);
      else if (d.alert) {
        const alert = v.hud_pulse.alerts.find((a) => a.id === d.alert);
        if (alert) go(alert.target);
      } else if (d.cancel) {
        const op = v.timed_ops.find((o) => o.job_id === d.cancel);
        if (op) sendCmd(cancelWork(op));
      } else if (d.path) {
        const [, domain, subtab, field] = workflow[d.path];
        const id = s.workContext[field];
        go({
          domain,
          subtab,
          focus: id ? { kind: field.slice(0, -2), id } : null,
          lens: d.path === '0' ? 'component' : null,
        });
        if (d.path === '0')
          $('.work-page [data-submit=design_component_prototype] input[name=name]')?.focus();
        if (d.path === '1') $('.work-page [data-component]')?.focus();
      }
    },
    { signal },
  );
  scheduler.register(['clock', 'hud_pulse', 'history_series', 'snapshot'], () => renderHud(root, store));
  scheduler.register(['frame'], draw);
  scheduler.register(
    [
      'hud_pulse',
      'markets',
      'patent_ecosystem',
      'day',
      'governance',
      'society',
      'regime_and_parliament',
      'polities',
      'galaxy',
      'fiscal',
      'corp',
      'contracts',
      'military',
      'lua_revision',
      'snapshot',
    ],
    () => panel.refresh(),
  );
  function captureState() {
    const scrolls = {};
    for (const sel of ['.desk', '.inspector', '.outliner', '.work-page', '.chronicle']) {
      const el = $(sel);
      if (el && (el.scrollTop || el.scrollLeft)) {
        scrolls[sel] = { top: el.scrollTop, left: el.scrollLeft };
      }
    }
    const openFolds = Array.from(root.querySelectorAll('details[data-fold-key][open]'))
      .map((d) => d.dataset.foldKey)
      .filter((k) => k && k !== 'menu');
    let activeInput = null;
    const active = document.activeElement;
    if (active && root.contains(active) && active.matches('input,textarea,select')) {
      const form = active.closest('form');
      activeInput = {
        formId: form?.dataset?.formId || null,
        submitType: form?.dataset?.submit || null,
        name: active.getAttribute('name') || null,
        ariaLabel: active.getAttribute('aria-label') || null,
        type: active.type || active.tagName.toLowerCase(),
        value: active.value,
        checked: active.type === 'checkbox' || active.type === 'radio' ? active.checked : undefined,
        selStart: typeof active.selectionStart === 'number' ? active.selectionStart : null,
        selEnd: typeof active.selectionEnd === 'number' ? active.selectionEnd : null,
      };
    }
    return {
      workspace: captureWorkspace(),
      mode,
      systemId,
      wargear: captureWargearState(),
      industrial: work.capture?.() || null,
      explainRef: panel.capture?.() || null,
      scrolls,
      openFolds,
      activeInput,
    };
  }

  function restorePostRender(saved) {
    if (!saved || signal.aborted) return;
    const escSel = (v) =>
      typeof CSS !== 'undefined' && CSS.escape ? CSS.escape(v) : String(v).replace(/["\\]/g, '\\$&');
    for (const k of saved.openFolds || []) {
      const d = root.querySelector(`details[data-fold-key="${escSel(k)}"]`);
      if (d) d.open = true;
    }
    if (saved.workspace?.drawer === 'explain' && saved.explainRef) {
      s.drawer = 'explain';
      panel.restore?.(saved.explainRef, root);
    }
    for (const [sel, pos] of Object.entries(saved.scrolls || {})) {
      const el = $(sel);
      if (el) {
        el.scrollTop = pos.top || 0;
        el.scrollLeft = pos.left || 0;
      }
    }
    const ai = saved.activeInput;
    if (ai) {
      let target = null;
      if (ai.formId && ai.name) {
        target = root.querySelector(`form[data-form-id="${escSel(ai.formId)}"] [name="${escSel(ai.name)}"]`);
      }
      if (!target && ai.submitType && ai.name) {
        target = root.querySelector(
          `form[data-submit="${escSel(ai.submitType)}"] [name="${escSel(ai.name)}"]`,
        );
      }
      if (!target && ai.ariaLabel) {
        target = root.querySelector(`[aria-label="${escSel(ai.ariaLabel)}"]`);
      }
      if (target && target.matches('input,textarea,select') && !target.disabled) {
        if (ai.type === 'checkbox' || ai.type === 'radio') target.checked = Boolean(ai.checked);
        else if (typeof ai.value === 'string') target.value = ai.value;
        target.focus({ preventScroll: true });
        if (ai.selStart != null && ai.selEnd != null && typeof target.setSelectionRange === 'function') {
          try {
            target.setSelectionRange(ai.selStart, ai.selEnd);
          } catch {}
        }
      }
    }
  }

  return {
    scheduler,
    observe: work.observe,
    captureState,
    restorePostRender,
    dispose() {
      lifetime.abort();
      scheduler.dispose();
      atlas.dispose();

      resetWargear();

      root.remove();
    },
  };
}
