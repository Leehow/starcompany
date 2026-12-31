import { morphHtml, resetMorphCache } from '../../dom_morph.js';
import { esc, tabs } from '../ui/primitives.js';
import { art, choices } from '../ui/desk.js';
import { multiDeckEditor } from './ship_multideck_engine.js';
import { macroLayoutEditor } from './ship_macroblock_engine.js';
import { refitEditor, ships } from './ship_cutaway_inspector.js';
import { legacyBlueprintViewer } from './ship_legacy_viewer.js';
export const engines = Object.freeze({
  multi_deck: multiDeckEditor,
  macro_block: macroLayoutEditor,
  refit: refitEditor,
  legacy: legacyBlueprintViewer,
});
export const studioColumns = (width) => (width >= 1600 ? 3 : 2);
export function shipStudioShell(el, env) {
  const { signal, s, getView, commands, go, notify } = env;
  const lord = env.auth.scope.seat === 'lord';
  morphHtml(
    el,
    `<div data-tutorial-target="modular_blueprint" class="studio-nav"></div>
 <div class="studio-intro"></div>
 <div class="studio-grid" hidden>
 <div class="studio-stage"><div class="ship-toolbar"></div><div class="ship-canvas"></div>
 <div class="line studio-actions"><input aria-label="蓝图名称" maxlength="64" placeholder="蓝图名称">
 <button data-save>定型新蓝图</button><button data-refresh>重新验算</button>
 <button data-pitch>向领主路演</button><button data-jit>船坞核价</button></div></div>
 <div class="tool-tabs" role="group" aria-label="设计工具"></div>
 <aside class="library"></aside><aside class="telemetry"></aside></div>`,
  );
  const $ = (q) => el.querySelector(q),
    grid = $('.studio-grid'),
    drafts = new Map();
  const initStudio = env.initialState?.shipStudio || null;
  let saved,
    active,
    side = initStudio?.side || 'library',
    current,
    visible = false,
    saving = false,
    route,
    pendingRestore = initStudio?.current
      ? { ...initStudio.current, inputName: initStudio.inputName || '' }
      : null;
  el.addEventListener(
    'keydown',
    (e) => {
      const cell = e.target.closest('svg [data-cell]');
      if (cell && ['Enter', ' '].includes(e.key)) {
        e.preventDefault();
        active?.action?.(cell.dataset);
      }
    },
    { signal },
  );
  const size = () => {
    grid.dataset.columns = studioColumns(window.innerWidth);
    grid.dataset.side = side;
  };
  window.addEventListener('resize', size, { signal });
  function draw() {
    if (!visible || signal.aborted) return;
    const v = getView(),
      c = v.corp;
    if (saved && saved.editor === active) {
      const matches = c.blueprints.filter(
        (b) => !saved.before.has(b.id) && b.name === saved.name && b.modelKind === current.modelKind,
      );
      if (matches.length === 1) {
        saved = null;
        return openBlueprint(matches[0].id);
      }
    }
    const refit = current?.modelKind === 'refit';
    if (current?.id && !(refit ? ships(v) : c.blueprints).some((b) => b.id === current.id)) {
      drafts.delete(JSON.stringify([current.modelKind, current.id]));
      notify('当前档案已撤回。');
      select(lord ? 'refit' : 'catalog');
      return;
    }
    const menu = lord
      ? ''
      : tabs(
          [
            ['multi_deck', '立体甲板'],
            ['macro_block', '宏格'],
            ['refit', '在役改装'],
            ['catalog', '选型'],
          ],
          current?.modelKind || 'catalog',
          'engine',
        );
    morphHtml(
      $('.studio-nav'),
      `${menu}
   <select aria-label="档案" data-record><option value="">${refit ? '选择在役舰' : '定型蓝图'}</option>
   ${choices(
     (refit ? ships(v) : c.blueprints).map((b) => [b.id, b.name]),
     current?.id,
   )}</select>`,
    );
    morphHtml(
      $('.tool-tabs'),
      tabs(
        [
          ['library', '部件库'],
          ['telemetry', '遥测'],
        ],
        side,
        'side',
      ),
    );
    grid.hidden = !active;
    $('.studio-intro').hidden = !!active;
    if (!active) {
      morphHtml(
        $('.studio-intro'),
        art('corp_design_studio', '舰船设计院', '选择船体结构，或调阅定型档案。') +
          `<div class="work-cards">${c.blueprints.map((b) => `<article><h3>${esc(b.name)}</h3><p>额定舰员 ${esc(b.crew_nominal)} 人</p><button data-record-id="${esc(b.id)}">调阅蓝图 →</button></article>`).join('')}</div>`,
      );
      return;
    }
    size();
    const ui = active.render(v, $('.ship-canvas'));
    for (const [sel, html] of [
      ['.ship-toolbar', ui.tools],
      ['.library', ui.library],
      ['.telemetry', ui.telemetry],
    ])
      morphHtml($(sel), html || '');
    const save = $('[data-save]');
    save.hidden = current.modelKind === 'legacy';
    save.disabled = !ui.ready || saving;
    save.textContent = refit ? '确认改装' : '定型新蓝图';
    $('.studio-actions input').hidden = save.hidden || refit;
    $('[data-refresh]').hidden = save.hidden;
    for (const btn of el.querySelectorAll('[data-jit],[data-pitch]')) {
      btn.hidden = lord || refit;
      btn.disabled = btn.hasAttribute('data-pitch') && !current.id;
      btn.title = current.id ? '使用该定型档案' : btn.disabled ? '请先点击定型新蓝图' : '按已有定型蓝图核价';
    }
    $('[data-jit]').dataset.jit = current.id || '';
  }
  function select(modelKind, id) {
    if (lord) modelKind = 'refit';
    const v = getView();
    let source;
    if (modelKind === 'refit') {
      const rows = ships(v);
      source = rows.find((sh) => sh.id === id) || (!id ? rows[0] : null);
      id = source?.id;
      if (!id && !lord) return notify('当前没有可检视的舰船。');
      s.workContext.shipId = id;
    } else if (id) {
      source = v.corp.blueprints.find((b) => b.id === id);
      modelKind = source?.modelKind || 'legacy';
    }
    saved = null;
    if (active) active.name = $('.studio-actions input').value;
    active = null;
    current = { modelKind, id };
    if (!lord && modelKind !== 'refit') {
      const ctx = s.workContext;
      if (id !== ctx.blueprintId && v.corp.shipyard_jobs.some((j) => j.id === ctx.orderId))
        ctx.orderId = ctx.opId = undefined;
      if (id || !v.corp.blueprints.some((b) => b.id === ctx.blueprintId)) ctx.blueprintId = id;
    }
    if (Object.hasOwn(engines, modelKind)) {
      const key = JSON.stringify([modelKind, id]);
      if (!drafts.has(key))
        drafts.set(
          key,
          engines[modelKind](env, source, () => {
            if (active === drafts.get(key)) draw();
          }),
        );
      active = drafts.get(key);
      $('.studio-actions input').value = active.name || source?.name || '新舰方案';
      $('.ship-canvas').replaceChildren();
      resetMorphCache($('.ship-canvas'));
      active.start?.();
    }
    draw();
  }
  function openBlueprint(id) {
    if (id) select(null, id);
  }
  el.addEventListener(
    'click',
    (e) => {
      const d = e.target.closest('button,[data-cell]')?.dataset;
      if (!d || !visible) return;
      if (d.side) {
        side = d.side;
        draw();
      } else if (d.engine) select(d.engine);
      else if (d.recordId) openBlueprint(d.recordId);
      else if (d.pitch != null && current.id)
        go({ domain: 'contracts', subtab: 'orders', focus: { kind: 'blueprint', id: current.id } });
      else if (d.refresh != null) active.refresh?.();
      else if (d.save != null && !saving) {
        const cmd = active.command?.($('.studio-actions input').value.trim());
        if (!cmd) return;
        saving = true;
        draw();
        const before = new Set(getView().corp.blueprints.map((b) => b.id));
        const editor = active;
        if (
          !commands.submit(cmd, (r) => {
            saving = false;
            if (r.ok && cmd.name && editor === active) {
              saved = { before, name: cmd.name, editor };
            }
            draw();
          })
        ) {
          saving = false;
          draw();
        }
      } else active?.action?.(d);
    },
    { signal },
  );
  el.addEventListener(
    'change',
    (e) => {
      if (e.target.matches('[data-record]')) {
        if (current.modelKind === 'refit') select('refit', e.target.value);
        else openBlueprint(e.target.value);
      } else active?.change?.(e.target);
    },
    { signal },
  );
  const renderStudio = (show, key) => {
    visible = show;
    el.hidden = !show;
    if (!show) {
      route = null;
      return;
    }
    if (key !== route) {
      route = key;
      if (pendingRestore) {
        const restored = pendingRestore;
        pendingRestore = null;
        select(restored.modelKind, restored.id);
        const nameInput = $('.studio-actions input');
        if (restored.inputName && nameInput) nameInput.value = restored.inputName;
      } else if (
        lord ||
        s.focus?.kind === 'ship' ||
        (s.subtabByDomain.ship_studio === 'refit' && !current)
      )
        select('refit', s.focus?.id || s.workContext.shipId);
      else if (s.focus?.kind === 'blueprint') openBlueprint(s.focus.id);
      else if (!current) select('catalog');
    }
    draw();
  };
  renderStudio.capture = () => ({
    current: current ? { ...current } : null,
    side,
    inputName: $('.studio-actions input')?.value || '',
  });
  return renderStudio;
}
