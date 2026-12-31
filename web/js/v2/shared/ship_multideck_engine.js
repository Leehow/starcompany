import { esc, tabs } from '../ui/primitives.js';
import { facts, choices } from '../ui/desk.js';
import { previewLane } from './ship_preview.js';
const costFormat = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1 });
function costLabel(milli) {
  if (!Number.isSafeInteger(milli)) return '—';
  const digits = String(milli).padStart(4, '0');
  return costFormat.format(digits.slice(0, -3) + '.' + digits.slice(-3)) + ' Cr';
}
const ns = 'http://www.w3.org/2000/svg';
const sizes = [
  ['small', '小型'],
  ['medium', '中型'],
  ['capital', '主力'],
  ['titan', '泰坦'],
];
const directions = {
  port: '左舷',
  starboard: '右舷',
  dorsal: '背面',
  ventral: '腹面',
  fore: '舰首',
  aft: '舰尾',
};
function compartment(item, spin) {
  if (item.domain === 'space_bay_fitout')
    return { kind: 'space_bay', shell: item.shell_req, fitout: item.id, spin_grav_ring: spin };
  if (['engine_room', 'aux_engine_room'].includes(item.id))
    return { kind: 'engine_room', is_auxiliary_backup: item.id === 'aux_engine_room' };
  return { kind: item.id };
}
// Only server-supplied geometry is mapped to the viewport. Do not morph the SVG.
function deckCanvas(host, geometry, z, selected, layout, catalog, evaluation) {
  const key = JSON.stringify([geometry, z]);
  if (!host.firstChild || host.firstChild.deckKey !== key) {
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', `0 0 ${geometry.viewbox_w} ${geometry.viewbox_h}`);
    svg.setAttribute('class', 'deck-board');
    svg.deckKey = key;
    for (const layer of ['skeleton', 'modules', 'selection', 'preview']) {
      const g = document.createElementNS(ns, 'g');
      g.dataset.layer = layer;
      svg.append(g);
    }
    host.replaceChildren(svg);
  }
  const [base, modules, focus, preview] = host.firstChild.children;
  const cells = geometry.cells.filter((c) => c.z === z);
  const rect = (c, cls) =>
    `<rect class="${cls}" x="${c.svg_x}" y="${c.svg_y}" width="${c.svg_w}" height="${c.svg_h}" rx="7"/>`;
  const update = (g, html) => {
    if (g.markup === html) return;
    const doc = new DOMParser().parseFromString(`<svg xmlns="${ns}">${html}</svg>`, 'image/svg+xml');
    g.replaceChildren(...Array.from(doc.documentElement.children, (n) => document.importNode(n, true)));
    g.markup = html;
  };
  const backdrop = geometry.decks.find((deck) => deck.z === z)?.backdrop_asset || geometry.backdrop_asset;
  if (!base.hasChildNodes())
    update(
      base,
      (backdrop
        ? `<image decoding="sync" href="${esc(backdrop)}" width="${geometry.viewbox_w}" height="${geometry.viewbox_h}" opacity=".58"/>`
        : '') +
        geometry.cells
          .filter((c) => c.z !== z)
          .map(
            (c) =>
              `<g class="ghost" transform="translate(${(c.z - z) * 9} ${(c.z - z) * -9})">${rect(c, 'outline')}</g>`,
          )
          .join('') +
        cells
          .map(
            (c) =>
              `<g role="button" tabindex="0" data-cell="${c.cell_id}" aria-label="${esc(c.label_zh)}"><title>${esc(c.label_zh)}</title>${rect(c, c.is_enclosed_core ? 'core' : 'bay')}</g>`,
          )
          .join(''),
    );
  update(
    modules,
    cells
      .map((c) => {
        const part = layout.blocks.find((b) => b.anchor_cell === c.cell_id)?.compartment;
        const id = part?.fitout || (part?.is_auxiliary_backup ? 'aux_engine_room' : part?.kind);
        const item = catalog.find((k) => k.id === id);
        const x = c.svg_x + c.svg_w / 2,
          y = c.svg_y + c.svg_h / 2;
        const mounts = [...layout.surface_mounts, ...layout.external_mounts].filter(
          ([f]) => f.cell === c.cell_id,
        );
        const icon = item?.icon_asset
          ? `<image decoding="sync" href="${esc(item.icon_asset)}" x="${x - 27}" y="${y - 48}" width="54" height="54"/>`
          : '';
        return `${icon}<text x="${x}" y="${y + 24}">${esc(item?.short_zh || item?.label_zh?.slice(0, 5) || '空舱')}</text>
    <text class="cell-index" x="${x}" y="${y + 45}">${c.is_enclosed_core ? '◆ 深核' : '舱'} ${c.cell_id}${mounts.length ? ' · 舷装 ' + mounts.length : ''}</text>`;
      })
      .join(''),
  );
  update(
    focus,
    cells
      .filter((c) => c.cell_id === selected)
      .map((c) => rect(c, 'selected'))
      .join(''),
  );
  update(
    preview,
    (evaluation?.cell_physics || [])
      .filter((p) => p.cell_id === selected)
      .map((p) => {
        const c = cells.find((c) => c.cell_id === p.cell_id);
        return c
          ? `<circle cx="${c.svg_x + 10}" cy="${c.svg_y + 10}" r="4" class="${evaluation.valid ? 'good' : 'warn'}"/>`
          : '';
      })
      .join(''),
  );
}
export function multiDeckEditor(env, source, draw) {
  const lane = previewLane(env, 'ship_deck.preview', source?.id || 'new', draw);
  let layout = structuredClone(source?.deck_layout),
    chassis = layout?.chassis || 'capital',
    geometry,
    catalog,
    z,
    cell,
    dir,
    spin = false;
  function pick(c) {
    if (!c) return;
    z = c.z;
    cell = c.cell_id;
    dir = c.exposed_dirs[0];
  }
  function refresh(extra = {}) {
    lane.run(
      { chassis, ...(layout ? { deck_layout: layout } : { preset: 'dreadnought' }), ...extra },
      (data) => {
        ({ geometry, catalog, layout } = data);
        pick(geometry.cells.find((c) => c.cell_id === cell) || geometry.cells[0]);
      },
    );
  }
  return {
    start() {
      if (!geometry && !lane.pending) refresh();
    },
    refresh,
    action(d) {
      if (d.size) {
        chassis = d.size;
        layout = geometry = null;
        refresh();
        return;
      }
      if (d.z != null) pick(geometry.cells.find((c) => c.z === Number(d.z)));
      if (d.cell != null) pick(geometry.cells.find((c) => c.cell_id === Number(d.cell)));
      if (d.repair != null) return refresh({ apply_repair_index: Number(d.repair) });
      if (d.strip != null && dir) {
        layout.external_mounts = layout.external_mounts.filter(([f]) => f.cell !== cell || f.dir !== dir);
        return refresh();
      }
      if (d.module != null) {
        const item = catalog[Number(d.module)];
        if (['external', 'surface'].includes(item.domain)) {
          if (!dir) return;
          const slot = item.domain + '_mounts';
          layout[slot] = layout[slot].filter(([f]) => f.cell !== cell || f.dir !== dir);
          if (item.id !== 'bare_reinforced_hull') layout[slot].push([{ cell, dir }, item.id]);
        } else {
          const block = layout.blocks.find((b) => b.anchor_cell === cell);
          const comp = compartment(item, spin);
          if (block) block.compartment = comp;
          else
            layout.blocks.push({
              block_id: layout.blocks.length,
              anchor_cell: cell,
              span_rows: 1,
              span_cols: 1,
              compartment: comp,
            });
        }
        return refresh();
      }
      draw();
    },
    change(t) {
      if (t.name === 'face') dir = t.value;
      if (t.name === 'spin') spin = t.checked;
      draw();
    },
    render(v, canvas) {
      const ev = lane.result?.evaluation;
      const ui = { tools: tabs(sizes, chassis, 'size'), telemetry: esc(lane.error || '验算中…') };
      if (!geometry) {
        canvas.replaceChildren();
        return ui;
      }
      const c = geometry.cells.find((c) => c.cell_id === cell);
      ui.tools += `<div>${tabs(
        geometry.decks.map((d) => [String(d.z), d.label_zh || '甲板 ' + d.z]),
        String(z),
        'z',
      )}
      ${geometry.cells
        .filter((c) => c.is_enclosed_core)
        .map((c) => `<button data-cell="${c.cell_id}">◆ 深核 ${c.cell_id}</button>`)
        .join('')}</div>`;
      deckCanvas(canvas, geometry, z, cell, layout, catalog, ev);
      const installed = [...layout.surface_mounts, ...layout.external_mounts].filter(
        ([f]) => f.cell === cell && f.dir === dir,
      );
      const phys = ev?.cell_physics?.find((p) => p.cell_id === cell);
      ui.library = `<h3>${esc(c.label_zh)}</h3>
      <label><input type="checkbox" name="spin" ${spin ? 'checked' : ''}>旋转重力环</label>
      ${
        dir
          ? `<select aria-label="朝向" name="face">${choices(
              c.exposed_dirs.map((k) => [k, directions[k] || k]),
              dir,
            )}</select>`
          : '<p>深核封闭 · 仅设内舱</p>'
      }
      ${installed.map(([, id]) => `<p>${esc(catalog.find((k) => k.id === id)?.label_zh)}</p>`).join('')}
      ${dir ? `<button data-strip>卸除本面外挂</button>` : ''}
      ${Object.entries({
        fixed_core: '固定工程舱',
        space_bay_fitout: '内舱装修',
        surface: '装甲与护盾',
        external: '外挂武备',
      })
        .map(([domain, label]) =>
          !dir && ['surface', 'external'].includes(domain)
            ? ''
            : `<h3>${label}</h3>${catalog.map((m, i) => (m.domain === domain ? `<button data-module="${i}" title="${esc(m.summary_zh)}">${m.icon_asset ? `<img decoding="sync" alt="" width="28" height="28" src="${esc(m.icon_asset)}">` : ''}${esc(m.label_zh)}</button>` : '')).join('')}`,
        )
        .join('')}`;
      if (ev)
        ui.telemetry = `<h3>${esc(ev.dynamic_class_name)}</h3>${facts([
          ['造价', costLabel(ev.estimated_cost_milli)],
          ['电力余量', ev.network_eval?.power_margin_milli],
          ['散热余量', ev.network_eval?.heat_margin_milli],
          ['截面峰值 / bp', ev.max_section_util_bp],
          ['火力', ev.surface_summary?.total_firepower_milli],
          ['装甲', ev.surface_summary?.total_armor_milli],
          ['值勤', ev.watch_crew_nominal],
          ['跳跃 / 日', ev.hop_days],
        ])}
    ${
      phys
        ? `<h3>${esc(c.label_zh)} · ${esc(phys.zone_note_zh)}</h3>${facts([
            ['舱室效能 / bp', phys.zone_efficiency_bp],
            ['巡航重力 / mg', phys.cruise_app_milli_g],
            ['战斗重力 / mg', phys.combat_app_milli_g],
          ])}`
        : ''
    }
    <p class="warn">${esc(ev.violations?.join(' · '))}</p>${lane.result.repairs.map((r, i) => `<button data-repair="${i}" title="${esc(r.summary_zh)}">${esc(r.label_zh)}</button>`).join('')}`;
      ui.ready = ev?.valid;
      return ui;
    },
    command(name) {
      if (name && lane.result?.evaluation.valid)
        return { type: 'design_multi_deck_blueprint', blueprint_id: null, name, deck_layout: layout };
    },
  };
}
