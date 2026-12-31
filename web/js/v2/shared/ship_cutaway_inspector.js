import { morphHtml } from '../../dom_morph.js';
import { esc, why } from '../ui/primitives.js';
import { facts, choices, fold } from '../ui/desk.js';
import { previewLane } from './ship_preview.js';
export function ships(v) {
  return [...v.corp.corp_ships, ...v.military.ships].filter(
    (sh) => sh.interior_refit || sh.cutaway_summary || sh.regional_damage,
  );
}
export function refitEditor(env, source, draw) {
  const id = source?.id;
  const ship = () => ships(env.getView()).find((sh) => sh.id === id);
  const lane = previewLane(env, 'ship_refit.preview', id, draw);
  let cell_fitouts = {};
  function refresh() {
    if (id) lane.run({ ship_id: id, cell_fitouts });
  }
  return {
    refresh,
    action(d) {
      if (d.preset != null) {
        const p = ship()?.interior_refit?.presets.find((p) => p.preset_id === d.preset);
        if (p) {
          cell_fitouts = { ...p.cell_fitouts };
          refresh();
        }
      }
    },
    change(t) {
      if (!t.matches('[data-fit]')) return;
      const b = ship()?.interior_refit?.blocks.find((b) => b.anchor_cell === Number(t.dataset.fit));
      if (!b) return;
      if (t.value === b.current_fitout) delete cell_fitouts[b.anchor_cell];
      else cell_fitouts[b.anchor_cell] = t.value;
      refresh();
    },
    render(v, canvas) {
      const sh = ship();
      if (!sh) {
        morphHtml(canvas, '该舰已不在本席档案内。');
        return {};
      }
      const ref = sh.interior_refit,
        summary = sh.cutaway_summary,
        town = sh.space_city,
        combat = sh.boarding_campaign;

      const pv = lane.result?.ship_id === id ? lane.result : null;
      morphHtml(
        canvas,
        `<h3>${esc(summary?.dynamic_class_name || sh.name)}</h3>
    <div class="cutaway">${(summary?.cells || [])
      .map(
        (
          c,
        ) => `<article class="${c.is_breach_entry ? 'danger' : ''}"><small>${esc(c.coord_label_zh)}</small><br>${c.visible_now ? esc(c.fitout_label_zh || c.shell_label_zh) : '情报未明'}
    ${c.is_depressurized ? ' · 失压' : ''}${c.is_breach_entry ? ' · 破口' : ''}
    ${combat && c.visible_now ? `<progress max="100" value="${c.progress_pct}"></progress>攻 ${c.att_dots} · 守 ${c.def_dots}` : ''}</article>`,
      )
      .join('')}</div>
    ${
      combat
        ? facts([
            ['跳帮持续 / 日', combat.days_elapsed],
            ['攻方陆战队', combat.active_attacker_marines],
            ['守方陆战队', combat.active_defender_marines],
          ])
        : ''
    }
    ${
      town
        ? fold(
            town.city_tier_label_zh,
            facts([
              ['随舰人口', town.total_persons],
              ['补给 / 日', town.supply_days_left],
              ['商街收入', town.promenade_monthly_income],
              ['车间', town.workshop_target_component_zh],
            ]) + esc(town.status_note_zh),
          )
        : ''
    }`,
      );
      return {
        tools: `<strong>${esc(sh.name)}</strong> ${v.seat.kind === 'lord' ? why({ kind: 'ship', id }, '舰船战备') : ''} ${esc(ref?.refit_mode_label_zh)}`,
        library: ref
          ? `<p>${esc(ref.block_reason_zh || ref.payer_label_zh)}</p>${ref.presets.map((p) => `<button data-preset="${esc(p.preset_id)}" title="${esc(p.delta_summary_zh)}">${esc(p.label_zh)} · ${esc(p.total_price_cr)} Cr</button>`).join('')}
     ${ref.blocks
       .map(
         (b) => `<label>${b.anchor_cell} · ${esc(b.shell_label_zh)}
     <select data-fit="${b.anchor_cell}" ${b.locked_core ? 'disabled' : ''}>${choices(b.compatible_fitouts, cell_fitouts[b.anchor_cell] ?? b.current_fitout)}</select></label>`,
       )
       .join('')}`
          : '仅可检视',
        telemetry: `<h3>改装核算</h3>${
          pv
            ? facts([
                ['总价 / Cr', pv.total_payer_price_cr],
                ['材料', pv.est_material_cost_cr],
                ['工费', pv.labor_fee_cr],
                ['随舰抵扣', pv.onboard_parts_saved_cr],
                ['火力', pv.firepower_before + ' → ' + pv.firepower_after],
                ['货舱', pv.cargo_cap_before + ' → ' + pv.cargo_cap_after],
                ['陆战', pv.marine_cap_before + ' → ' + pv.marine_cap_after],
              ]) + esc(pv.validation_errors?.join(' · '))
            : esc(lane.error || (lane.pending ? '验算中…' : '先选择装修方案'))
        }
    <h3>战损</h3>${(sh.regional_damage?.regions || []).map((r) => `<p>${esc(r.label_zh)} · ${esc(r.status_zh)}<progress max="10000" value="${r.integrity_bp}"></progress>${esc(r.effect_zh)}</p>`).join('')}`,
        ready: ref?.can_refit_now && pv?.valid && pv.can_afford && Object.keys(cell_fitouts).length,
      };
    },
    command() {
      if (
        ship()?.interior_refit?.can_refit_now &&
        lane.result?.ship_id === id &&
        lane.result.valid &&
        lane.result.can_afford &&
        Object.keys(cell_fitouts).length
      )
        return { type: 'refit_ship_interior_fit_out', ship_id: id, cell_fitouts };
    },
  };
}
