import { morphHtml } from '../../dom_morph.js';
import { esc, why } from '../ui/primitives.js';
export function cancelWork(op) {
  const type = op.cancel_command;
  const field =
    {
      cancel_system_claim: 'system_id',
      cancel_colonization: 'planet_id',
      cancel_science_probe: 'probe_id',
      cancel_imperial_dispatch: 'dispatch_id',
      cancel_institution_rollout: 'runtime_id',
      cancel_procurement_contract: 'contract_id',
    }[type] || 'job_id';
  return { type, [field]: ['system_id', 'planet_id'].includes(field) ? op.target_id : op.job_id };
}
export function renderOutliner(root, v, s, detail) {
  const fallen = v.seat.kind === 'lord' &&
    v.polities.find((p) => p.id === v.seat.polity_id)?.owned_system_count === 0;
  const alerts = v.hud_pulse.alerts
    .filter((a) => a.intervention_required && a.handled_state === 'open')
    .sort((a, b) => a.severity.localeCompare(b.severity));
  const urgent = alerts.filter((a) => a.severity === 'P0');
  morphHtml(
    root.querySelector('.fold'),
    `<button data-action="collapse" aria-label="切换检查器">${s.rightCollapsed ? '«' : '»'}</button>
    ${s.rightCollapsed ? urgent.map((a) => `<button class="danger" data-alert="${esc(a.id)}" data-tip="${esc(a.title)}">◆</button>`).join('') : '<b>待决事项</b>'}`,
  );
  morphHtml(
    root.querySelector('.queue'),
    `${fallen ? '<p class="warn" role="status">帝国疆土已沦陷 · 当前为观战视角</p>' : ''}
    ${alerts
      .map(
        (a) => `<div class="issue ${a.severity === 'P0' ? 'danger' : 'warn'}">
    <button data-alert="${esc(a.id)}">${a.severity === 'P0' ? '◆' : '▲'} ${a.severity}　${esc(a.title)}</button>${why(a.explain_ref, a.title)}</div>`,
      )
      .join('')}
    ${fallen || alerts.length ? '' : '<p class="muted">✓ 暂无待决事项</p>'}<h3>在途工单 · ${v.timed_ops.length}</h3>
    ${v.timed_ops
      .map(
        (op) => `<article data-morph-key="${esc(op.job_id)}"><b>${esc(op.label_zh)}</b>
    <progress max="${op.total_days}" value="${op.completed_days}"></progress>
    <small>余 ${op.days_left} 日　可退 ${esc(op.refundable)} Cr</small>
    ${op.cancel_command ? `<button data-cancel="${esc(op.job_id)}">取消</button>` : ''}</article>`,
      )
      .join('')}`,
  );
  morphHtml(root.querySelector('.context'), detail);
}
