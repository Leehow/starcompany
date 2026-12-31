import { morphHtml } from '../../dom_morph.js';
import { esc, tabs } from '../ui/primitives.js';
import { facts } from '../ui/desk.js';
import { previewLane } from './ship_preview.js';
export function macroLayoutEditor(env, source, draw) {
  let layout = structuredClone(source?.block_layout),
    chassis = layout?.chassis || 'medium',
    response,
    cell;
  const lane = previewLane(env, 'ship_layout.preview', source?.id || 'new', draw);
  function refresh(extra = {}) {
    lane.run({ chassis, ...(layout ? { layout } : { preset: 'armed_merchantman' }), ...extra }, (r) => {
      response = r;
      layout = r.layout;
      cell ??= r.cell_catalog[0].cell_id;
    });
  }
  function blockAt(id) {
    const point = response.cell_catalog.find((c) => c.cell_id === id);
    return layout.blocks.find((b) => {
      const a = response.cell_catalog.find((c) => c.cell_id === b.anchor_cell);
      return (
        a &&
        point &&
        a.z_layer === point.z_layer &&
        point.row >= a.row &&
        point.row < a.row + b.span_rows &&
        point.col >= a.col &&
        point.col < a.col + b.span_cols
      );
    });
  }
  return {
    start() {
      if (!response && !lane.pending) refresh();
    },
    refresh,
    action(d) {
      if (d.size) {
        chassis = d.size;
        cell = response = layout = null;
        return refresh();
      }
      if (d.cell != null) {
        cell = Number(d.cell);
        draw();
      }
      if (d.fix != null) return refresh({ apply_fix_index: Number(d.fix) });
      if (d.shell || d.fitout) {
        let b = blockAt(cell);
        if (d.shell) {
          const sh = response.shell_catalog.find((k) => k.kind === d.shell);
          if (!b) {
            b = { anchor_cell: cell, span_cols: 1, span_rows: 1 };
            layout.blocks.push(b);
          }
          b.shell = sh.kind;
          b.fitout = sh.default_fitout;
        } else if (b) b.fitout = d.fitout;
        refresh();
      }
    },
    render(v, canvas) {
      const tools = tabs(
        [
          ['small', '小型'],
          ['medium', '中型'],
          ['capital', '主力'],
          ['titan', '泰坦'],
        ],
        chassis,
        'size',
      );
      if (!response) {
        morphHtml(canvas, '');
        return { tools, telemetry: esc(lane.error || '验算中…') };
      }
      const { cell_catalog: cells, shell_catalog: shells, fitout_catalog: options } = response;
      const ev = lane.result?.evaluation,
        spec = ev?.synthesized_specs;
      morphHtml(
        canvas,
        `<div class="macro">${cells
          .map((c) => {
            const b = blockAt(c.cell_id);
            return `<button data-cell="${c.cell_id}" aria-pressed="${cell === c.cell_id}" style="--row:${c.row + 1};--col:${c.z_layer === 0 ? c.col + 1 : 4}">${esc(c.label_zh)}<br>${esc(options.find((o) => o.kind === b?.fitout)?.label_zh || shells.find((sh) => sh.kind === b?.shell)?.label_zh || '空格')}</button>`;
          })
          .join('')}</div>`,
      );
      return {
        tools,
        ready: spec?.valid,
        library: `<h3>毛坯结构</h3>${shells.map((sh) => `<button data-shell="${sh.kind}">${esc(sh.label_zh)}</button>`).join('')}
   <h3>可换内装</h3>${options
     .filter((o) => o.compatible_shells.includes(blockAt(cell)?.shell) && o.allowed_chassis.includes(chassis))
     .map((o) => `<button data-fitout="${o.kind}">${esc(o.label_zh)}</button>`)
     .join('')}`,
        telemetry: ev
          ? `<h3>${esc(ev.dynamic_class_name)}</h3>${facts([
              ['居住容量', ev.population_capacity_persons],
              ['火力', spec.firepower_milli],
              ['护甲', spec.armor_milli],
              ['载货', spec.cargo_cap_milli],
              ['值勤', spec.crew_nominal],
            ])}<p>${esc(spec.validation_errors?.join(' · '))}</p>${(ev.structural?.fix_suggestions || []).map((f, i) => `<button data-fix="${i}">${esc(f.label_zh || f.summary_zh || '应用结构修正')}</button>`).join('')}`
          : esc(lane.error || '验算中…'),
      };
    },
    command(name) {
      if (name && lane.result?.evaluation.synthesized_specs.valid)
        return { type: 'design_macro_block_blueprint', name, layout, blueprint_id: null };
    },
  };
}
