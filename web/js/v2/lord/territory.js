import { createInlinePlanetPanel } from '../../planet_view.js';
import { morphHtml } from '../../dom_morph.js';
import { esc, tabs, why } from '../ui/primitives.js';
import { keyedTable } from '../ui/keyed_table.js';

const lenses = [
  ['orbit', '轨道'],
  ['surface', '3D 地貌'],
  ['district', '区划基建'],
  ['economy', '行业企业'],
  ['rule', '治理与矿权'],
];
const columns = [
  ['name', '行星'],
  ['population', '可工作人口 / POP'],
  ['cached_hops', '首都跳数'],
  ['direct_rule_eff_bp', '直辖税效 / bp'],
  ['used_districts', '区划'],
];
const regimes = {
  direct_rule: '直辖',
  appointed_gov: '总督',
  feudal: '封地',
  feudal_fief: '封地',
  vacancy: '空缺',
  none: '未建城',
};
export const layers = [
  ['polity', '势力'],
  ['governance', '治理'],
  ['distance', '跳数税衰'],
  ['war', '战区封锁'],
  ['resources', '资源商路'],
];
export const planetRoute = (id, lens = 'orbit') => ({
  domain: 'territory',
  subtab: 'map',
  focus: { kind: 'planet', id },
  lens,
});
// The dossier follows the active system or the selected planet lens.
export function territory(root, signal, navigate, send, renderDossier) {
  const list = root.querySelector('.planet-list'),
    surface = root.querySelector('.surface');
  const summary = root.querySelector('.planet-summary');
  let key = 'name',
    ascending = true,
    items = [];
  const rows = keyedTable(list.querySelector('tbody'), signal);
  const panel = createInlinePlanetPanel(surface, {
    onClose: () => navigate(planetRoute(panel.getPlanetId() || root.dataset.planet)),
    onSwitch: (id) => navigate(planetRoute(id, 'surface')),
    onInspectTaxes: (id) => navigate(planetRoute(id, 'economy')),
    onColonize: (id) => send({ type: 'colonize_planet', planet_id: id }),
  });
  signal.addEventListener('abort', () => panel.close());
  function drawRows() {
    const order = (a, b) =>
      typeof a === 'string' ? a.localeCompare(b, 'zh-CN') : a === b ? 0 : a > b ? 1 : -1;
    const sorted = items.slice().sort((a, b) => (ascending ? order(a[key], b[key]) : order(b[key], a[key])));
    morphHtml(
      list.querySelector('thead'),
      `<tr>${columns.map(([k, label]) => `<th><button data-sort="${k}">${label} ${k === key ? (ascending ? '↑' : '↓') : '↕'}</button></th>`).join('')}<th>治理</th></tr>`,
    );
    rows(
      sorted,
      (p) => `<td><button data-planet-link="${esc(p.id)}">${esc(p.name)}</button></td>
      ${columns
        .slice(1)
        .map(([field]) => `<td>${esc(p[field] ?? '—')}</td>`)
        .join('')}
      <td><button data-planet-link="${esc(p.id)}" data-to="rule">${esc(regimes[p.governance_mode] || p.governance_mode)} →</button></td>`,
    );
  }
  list.addEventListener(
    'click',
    (e) => {
      const field = e.target.closest('[data-sort]')?.dataset.sort;
      if (field) {
        ascending = key !== field || !ascending;
        key = field;
        drawRows();
      }
    },
    { signal },
  );
  return function draw(v, s, p, system) {
    const active = s.domain === 'territory';
    list.hidden = !active || s.subtabByDomain.territory !== 'planets';
    surface.hidden = !active || !p || s.lens !== 'surface';
    summary.hidden = !active || !p || !['district', 'rule', 'economy'].includes(s.lens);
    if (surface.hidden && panel.isOpen()) panel.close();
    if (!list.hidden) {
      items = v.galaxy.systems
        .flatMap((sys) => sys.planets)
        .filter((pl) => pl.owner_polity === v.seat.polity_id);
      drawRows();
    }
    if (active && list.hidden && surface.hidden) {
      renderDossier(v, s, system, !p || s.lens === 'orbit' ? 'map' : 'planets');
    }
    if (!active || !p) return '';
    root.dataset.planet = p.id;
    if (!surface.hidden) {
      if (panel.getPlanetId() !== p.id) panel.setPlanet(v, p.id, system.planets);
      else panel.update(v);
    }
    const owned = p.owner_polity === v.seat.polity_id;
    const gov = v.governance.planets.find((r) => r.planet_id === p.id);
    if (!summary.hidden) {
      const metrics =
        s.lens === 'economy'
          ? `${v.galaxy.sector_catalog.length} 行业 · ${p.firms.length} 家企业`
          : s.lens === 'district'
            ? `区划 ${p.used_districts} / ${p.max_districts}　建筑 ${p.used_building_slots} / ${p.max_building_slots}`
            : `${esc(regimes[p.governance_mode] || p.governance_mode)}　上月解缴 ${esc(gov?.last_tax_remitted ?? '—')} Cr`;
      const efficiency = p.stage === 'operational'
        ? `<div>直辖税效 ${p.direct_rule_eff_bp} bp ${why({ kind: 'tax_efficiency', id: p.id }, '直辖税效')}</div>`
        : '';
      const back = `<button data-planet-link="${esc(p.id)}">返回轨道</button>`;
      const file = `<small>行星档案　/　${esc(p.id)}</small>`;
      morphHtml(
        summary,
        s.lens === 'rule'
          ? `<section class="plate lord_investiture">
              <img decoding="sync" src="assets/v2/lord_investiture.jpg" alt="">
              <div>${file}<h2>分封与委派 · ${esc(p.name)}</h2><p>${metrics}</p>${efficiency}</div>
              ${back}</section>`
          : `<div>${file}<h2>${esc(p.name)}</h2></div><div>${metrics}</div>${efficiency}${back}`,
      );
    }
    return tabs(owned ? lenses : lenses.slice(0, 2), s.lens, 'lens');
  };
}
