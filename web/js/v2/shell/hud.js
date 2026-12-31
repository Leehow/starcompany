import { morphHtml } from '../../dom_morph.js';
import { chip, esc } from '../ui/primitives.js';
const speeds = ['—', '1×', '2×', '5×', '20×', '100×'];
export function renderHud(root, { view: v, clock: c, clockIntent, scope: { seat: r } }) {
  const paused = clockIntent?.desiredPaused ?? c[r + '_want_paused'] ?? c.paused;
  const speed = clockIntent?.desiredSpeed ?? c[r + '_want_speed'];
  const lord = r === 'lord';
  const name = lord ? v.polities.find((p) => p.id === v.seat.polity_id)?.name : v.corp.name;
  const vote = (seat) =>
    c[seat + '_is_ai']
      ? '托管'
      : !c[seat + '_connected']
        ? '离线'
        : c[seat + '_want_paused']
          ? '暂停'
          : speeds[c[seat + '_want_speed']];
  const step = `<button data-step="1" ${c.paused ? '' : 'disabled'}>+1日</button><button data-step="30" ${c.paused ? '' : 'disabled'}>+1月</button>`;
  const hmr = typeof window !== 'undefined' ? window.__SC_HMR__?.status?.() : null;
  const hmrMenu = hmr?.enabled
    ? `<button data-action="hmr_toggle">${hmr.paused ? '恢复界面热重载' : '暂停界面热重载'}</button><button data-action="hmr_reload">立即热重载界面</button>`
    : '';
  morphHtml(
    root.querySelector('.command'),
    `<div class="identity"><i>${lord ? '♛' : '⬡'}</i><div><small>● ${lord ? '太空领主' : '特许巨企'}</small><b>${esc(name)}</b></div></div>
    ${v.hud_pulse.kpis.map((k) => chip(k, v.history_series)).join('')}
    <div class="clock"><div data-tip="领主 ${vote('lord')} · 巨企 ${vote('corp')}"><b>${esc(v.date)}</b><small>领 ${vote('lord')} · 企 ${vote('corp')}</small></div>
    <button data-action="pause">${paused ? '▶' : c.paused ? '待命' : 'Ⅱ'} ${speeds[paused && speed ? speed : c.effective_speed]}</button>
    ${speeds
      .slice(1)
      .map(
        (n, i) =>
          `<button data-speed="${i + 1}" aria-pressed="${speed === i + 1}">${n}</button>`,
      )
      .join('')}</div>
    <div class="steps">${step}</div><button data-action="other" data-tip="在新标签页打开另一席位">切席</button>
    <details class="commands" data-fold-key="menu"><summary>菜单 ▾</summary><nav>
    <div class="compact-steps">${step}</div><button data-action="ai">${c[r + '_is_ai'] ? '接管本席' : '托管本席'}</button>
    <button data-action="orders">专项指令</button><button data-action="copy">复制邀请链接</button><button data-action="reload">重载规则</button>
    ${hmrMenu}
    <button data-action="rollback">回滚月度快照</button><a href="/legacy.html">单人旧版</a>
    <button data-action="lobby">返回大厅</button></nav></details>`,
  );
  const urgent = v.hud_pulse.alerts.filter(
    (a) => a.severity === 'P0' && a.intervention_required && a.handled_state === 'open',
  );
  const ribbon = root.querySelector('.ribbon');
  ribbon.hidden = !urgent.length;
  morphHtml(
    ribbon,
    urgent.map((a) => `<button data-alert="${esc(a.id)}">◆ 紧急　${esc(a.title)} →</button>`).join(''),
  );
}
