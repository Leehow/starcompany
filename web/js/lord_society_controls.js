function escapeHtml(val) {
  return String(val ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

const esc = escapeHtml;
const key = id => `data-morph-key="${esc(id)}"`;
const art = url => `<img class="sc-art" decoding="sync" alt="" src="${esc(url)}">`;
const badge = (text, tone = '') => `<span class="sc-tag ${tone}">${esc(text)}</span>`;
const row = content => `<div class="sc-row">${content}</div>`;
const group = (label, body) => `<div class="sc-group"><b>${esc(label)}</b>${row(body)}</div>`;
function fold(id, label, body, open = false) {
  return `<details class="v2-fold" ${key(id)} data-fold-key="${esc(id)}" ${open ? 'open' : ''}>
    <summary>${esc(label)}<span class="v2-fold-chevron"></span></summary>
    <div class="v2-fold-body">${body}</div></details>`;
}

// Commands and identifiers are carried only as escaped attributes, never as labels.
function button(args, content, cls = '', pressed = null, disabled = false, title = '') {
  const action = JSON.stringify(args);
  return `<button type="button" ${key(action)} data-soc="${esc(action)}" class="sc-btn ${cls}"
    ${pressed == null ? '' : `aria-pressed="${pressed}"`} ${disabled ? 'disabled' : ''}
    ${title ? `title="${esc(title)}"` : ''}>${content}</button>`;
}

export { esc, key, art, badge, row, group, fold, button };
