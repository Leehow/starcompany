import { esc } from './primitives.js';
import { morphHtml } from '../../dom_morph.js';

export const art = (asset, title, note) => `<section class="plate ${asset}">
<img decoding="sync" src="assets/v2/${asset}.jpg" alt=""><div><h2>${esc(title)}</h2><p>${esc(note)}</p></div></section>`;
export const facts = (rows) =>
  `<div class="facts">${rows.map(([key, value]) => `<span>${esc(key)}<b>${esc(value ?? '—')}</b></span>`).join('')}</div>`;
export const option = (id, label, current) =>
  `<option value="${esc(id)}" ${id === current ? 'selected' : ''}>${esc(label)}</option>`;
export const choices = (rows, current) => rows.map(([id, label]) => option(id, label, current)).join('');
export const button = (label, cmd) =>
  `<button type="button" data-command="${esc(JSON.stringify(cmd))}">${esc(label)}</button>`;
export const number = (label, key, value = '', min = 0, max = '', { required = true, placeholder = '' } = {}) =>
  `<label>${esc(label)}<input type="number" name="${key}" value="${esc(value)}" min="${min}" max="${max}" ${required ? 'required' : ''} placeholder="${esc(placeholder)}"></label>`;
export const fold = (title, body) =>
  `<details class="v2-fold" data-fold-key="${esc(title)}"><summary>${esc(title)}</summary>${body}</details>`;
export function fields(form) {
  const data = {};
  for (const el of form.elements) {
    if (!el.name || el.disabled) continue;
    if (el.multiple) data[el.name] = Array.from(el.selectedOptions, (o) => o.value);
    else
      data[el.name] =
        el.type === 'checkbox' ? el.checked : el.type === 'number' ? el.valueAsNumber : el.value;
  }
  return data;
}
export function post(auth, body) {
  return {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...body, room_id: auth.roomId, token: auth.token }),
  };
}

// Preserve edits to dependent fields even when the next field takes focus.
export function deskHost(el, signal, initialDrafts = null) {
  let route,
    composing = false;
  const draft = new Map(Array.isArray(initialDrafts) ? initialDrafts : []);
  const key = (input) =>
    JSON.stringify([
      route,
      input.closest('form')?.dataset.formId,
      input.name,
      input.type === 'checkbox' ? input.value : null,
    ]);
  function capture(e) {
    if (e.target.name && e.target.closest('form[data-form-id]'))
      draft.set(
        key(e.target),
        e.target.type === 'checkbox' ? e.target.checked : fields(e.target.form)[e.target.name],
      );
  }
  el.addEventListener('input', capture, { signal });
  el.addEventListener('change', capture, { signal });
  el.addEventListener('compositionstart', () => (composing = true), { signal });
  el.addEventListener(
    'compositionend',
    (e) => {
      composing = false;
      capture(e);
    },
    { signal },
  );
  let delayed;
  const resume = () =>
    queueMicrotask(() => {
      if (!signal.aborted && !composing) delayed?.();
    });
  el.addEventListener('focusout', resume, { signal });
  el.addEventListener('compositionend', resume, { signal });
  function paint(id, html) {
    if (
      id === route &&
      (composing ||
        (el.contains(document.activeElement) &&
          document.activeElement.matches('input,select:not([data-component]),textarea')))
    ) {
      delayed = () => paint(id, html);
      return;
    }
    delayed = null;
    route = id;
    if (!morphHtml(el, `<div data-morph-key="${esc(id)}">${html}</div>`)) return;
    for (const input of el.querySelectorAll('form[data-form-id] [name]')) {
      const value = draft.get(key(input));
      if (value === undefined) continue;
      if (input.type === 'checkbox') input.checked = value;
      else if (input.multiple) for (const o of input.options) o.selected = value.includes(o.value);
      else input.value = value;
    }
  }
  paint.snapshot = () => Array.from(draft.entries());
  return paint;
}

export function fireControl(fleetId, target) {
  return `<form class="line" data-submit="set_fleet_target_region_doctrine" data-form-id="aim-${esc(fleetId)}">
   <input type="hidden" name="fleet_id" value="${esc(fleetId)}">
   <label>火控目标<select name="target_region">${choices(
     [
       ['balanced', '均衡齐射'],
       ['thruster_nozzles', '推进喷管'],
       ['point_defense_airlocks', '近防气闸'],
       ['weapon_mounts', '武器挂架'],
       ['thermal_power_trunk', '热控与供能'],
       ['command_bridge_sensors', '舰桥与传感器'],
     ],
     target,
   )}</select></label><button>下达瞄准条令</button></form>`;
}
