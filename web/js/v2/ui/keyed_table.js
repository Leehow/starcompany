import { morphHtml } from '../../dom_morph.js';
export function keyedTable(body, signal) {
  const rows = new Map();
  let composing = false,
    deferred;
  function retry() {
    if (deferred && !composing && !body.contains(document.activeElement)) deferred();
  }
  body.addEventListener('compositionstart', () => (composing = true), { signal });
  body.addEventListener(
    'compositionend',
    () => {
      composing = false;
      retry();
    },
    { signal },
  );
  body.addEventListener('focusout', () => queueMicrotask(retry), { signal });
  return (items, render) => {
    const draw = () => {
      deferred = null;
      const ids = new Set(items.map((item) => item.id));
      for (const [id, tr] of rows)
        if (!ids.has(id)) {
          tr.remove();
          rows.delete(id);
        }
      let anchor = body.firstChild;
      for (const item of items) {
        const tr = rows.get(item.id) ?? document.createElement('tr');
        rows.set(item.id, tr);
        if (tr !== anchor) body.insertBefore(tr, anchor);
        anchor = tr.nextSibling;
        morphHtml(tr, render(item));
      }
    };
    // A focused action (e.g. diplomatic pin) must reflect its pressed state
    // immediately. Only patch in place while its row and neighbours stay put.
    const active = document.activeElement;
    const stableAction =
      active?.matches('button') &&
      body.contains(active) &&
      body.children.length === items.length &&
      items.every((item, i) => rows.get(item.id) === body.children[i]);
    if (composing || (body.contains(active) && !stableAction)) deferred = draw;
    else draw();
  };
}
