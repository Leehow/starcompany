import { morphHtml } from '../../dom_morph.js';
import { credits, esc } from './primitives.js';
import { bar, gauge, spark } from './viz.js';

const reading = (value, unit, display) =>
  unit === 'mCr' ? credits(value) : esc(display ?? `${value} ${unit}`);

export function explainPanel(el, commands, auth, navigate, signal, onClose) {
  let anchor,
    ref,
    data,
    loading = false,
    revision = 0,
    queued = false;
  const cache = new Map();
  function close() {
    commands.cancel('explain');
    revision++;
    data = ref = null;
    loading = queued = false;
    el.hidden = true;
    anchor?.focus({ preventScroll: true });
    anchor = null;
    onClose();
  }
  function show(x) {
    data = x;
    const groups = new Map();
    for (const f of x.factors) {
      if (!groups.has(f.unit)) groups.set(f.unit, []);
      groups.get(f.unit).push(f.value_num);
    }
    const factors = x.factors.map(
      (f) => `<div class="factor ${esc(f.tone)}">
      <span>${esc(f.label)}</span><b>${reading(f.value_num, f.unit, f.display)}</b>${bar(f.value_num, groups.get(f.unit))}</div>`,
    );
    morphHtml(
      el,
      `<button class="exit" data-dismiss aria-label="关闭解释">×</button><h2>${esc(ref.label)}</h2>
      ${
        x.availability !== 'ok'
          ? '<p>待月结</p>'
          : `<strong>${reading(x.value_num, x.unit)}</strong>
      ${x.composition_kind === 'bench_curve' ? spark({ availability: x.availability, points: x.factors.map((f, i) => [i, f.value_num]) }) : gauge(x)}${(x.markers || []).map((m) => `<small>${esc(m.label)} · ${reading(m.value, x.unit)}</small>`).join('')}
      ${factors.join('')}`
      }
      ${x.fix_route ? '<button data-fix>定位办理处 →</button>' : ''}`,
    );
  }
  async function refresh() {
    if (!ref) return;
    if (anchor && (!anchor.isConnected || anchor.closest('[hidden]'))) return close();
    if (loading) {
      queued = true;
      return;
    }
    const rev = revision;
    const { kind, id } = ref;
    const key = JSON.stringify([commands.stamp('explain'), kind, id]);
    if (cache.has(key)) return show(cache.get(key));
    loading = true;
    try {
      const response = await commands.request('/api/v2/explain', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ room_id: auth.roomId, token: auth.token, kind, id }),
      });
      const x = await response.json();
      if (rev !== revision) return;
      if (!response.ok) throw Error(x.error?.message);
      if (cache.size >= 12) cache.delete(cache.keys().next().value);
      cache.set(key, x);
      show(x);
    } catch (e) {
      if (rev === revision && e.name !== 'AbortError')
        morphHtml(el, '<button data-dismiss>关闭</button> 当前情报已失效');
    } finally {
      if (rev === revision) {
        loading = false;
        if (queued) {
          queued = false;
          refresh();
        }
      }
    }
  }
  el.addEventListener(
    'click',
    (e) => {
      if (e.target.closest('[data-dismiss]')) close();
      if (e.target.closest('[data-fix]')) {
        const r = data?.fix_route;
        close();
        if (r) navigate(r);
      }
    },
    { signal },
  );
  return {
    refresh,
    close,
    capture() {
      return ref ? { ...ref } : null;
    },
    restore(savedRef, rootEl) {
      if (!savedRef?.kind || !savedRef?.id) return false;
      const match = Array.from(rootEl?.querySelectorAll('[data-explain][data-id]') || []).find(
        (b) => b.dataset.explain === savedRef.kind && b.dataset.id === savedRef.id,
      );
      if (match) {
        this.open(match);
        return true;
      }
      anchor = null;
      ref = { kind: savedRef.kind, id: savedRef.id, label: savedRef.label || savedRef.id };
      el.hidden = false;
      morphHtml(el, '<button data-dismiss>关闭</button> 调阅中…');
      refresh();
      return true;
    },
    open(btn) {
      anchor = btn;
      ref = { kind: btn.dataset.explain, id: btn.dataset.id, label: btn.getAttribute('aria-label').slice(2) };
      el.hidden = false;
      morphHtml(el, '<button data-dismiss>关闭</button> 调阅中…');
      el.focus();
      refresh();
    },
  };
}
