/**
 * StarCompany Phase 1 · Active Blueprint Pitch, Max-3-Round Admiralty Negotiation,
 * Prototype Sea-Trial Calibration & Fleet Modernization Flywheel UI Module.
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, physics, coupling-bias, or pricing math in JS.
 *     Every metric, uncertainty band, calibration delta, slipway-day profit, and AI note
 *     is projected verbatim from Rust `SeatView.contracts.pitch_book`.
 *   - Pure declarative HTML rendered through parent chamber's `morphHtml` (`data-morph-key`).
 *   - Strictly in-universe StarCompany setting copy.
 */

function escapeHtml(val) {
  return String(val ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function fmt(v, digits = 1) {
  return num(v, 0).toFixed(digits);
}

function fmtBp(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function fmtSignedBp(bp) {
  const n = num(bp, 0) / 100;
  return `${n >= 0 ? '+' : ''}${n.toFixed(1)}%`;
}

const HULL_LABEL_ZH = {
  corvette: '护航护卫舰',
  destroyer: '防空驱逐舰',
  cruiser: '主力巡洋舰',
  battleship: '天穹战列旗舰',
  titan: '星海移动都会泰坦',
  freighter: '远洋重载商船',
  mining: '深空采矿船',
  colony: '殖民工程船',
  survey: '深空勘探艇',
};

const STAGE_BADGE_CLS = {
  pitched: 'v2-pill-cyan',
  counter_offered: 'v2-pill-warn',
  revision_requested: 'v2-pill-warn',
  prototype_approved: 'v2-pill-cyan',
  outfitting_lead_ship: 'v2-pill-good',
  sea_trial_completed: 'v2-pill-gold',
  certified_block_i: 'v2-pill-good',
  rectification_offered: 'v2-pill-warn',
  redline_failed: 'v2-pill-danger',
  rejected: 'v2-pill-danger',
};

function renderTestbedFleetStripHtml(testbeds, corpShips, components) {
  const tbList = Array.isArray(testbeds) ? testbeds : [];
  const tbIds = new Set(tbList.map((t) => t.ship_id));
  const candidates = (Array.isArray(corpShips) ? corpShips : []).filter(
    (s) => !tbIds.has(s.id) && !s.fleet_id && num(s.hp_milli, 1) > 0
  );
  const compOpts = (Array.isArray(components) ? components : [])
    .slice(0, 24)
    .map((c) => `<option value="${escapeHtml(c.id)}">${escapeHtml(c.name || c.id)}</option>`)
    .join('');

  return `
    <div style="margin-top:8px;margin-bottom:10px;padding:9px 11px;border-radius:8px;background:rgba(30,41,59,0.58);border:1px solid rgba(125,211,252,0.28)" data-morph-key="corp-testbed-strip">
      <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
        <strong style="font-size:12.5px;color:#7dd3fc">🧪 常备可复用「综合试验舰」编制 (${tbList.length} 艘 · 挂装新部件加速可靠性熟化并压低未来蓝图海试不确定度)</strong>
      </div>
      ${tbList.length > 0 ? `
        <div class="v2-col" style="gap:5px;margin-bottom:6px">
          ${tbList.map((tb) => `
            <div class="v2-between v2-mono" data-morph-key="testbed-${escapeHtml(tb.ship_id)}" style="font-size:11.5px;padding:5px 8px;border-radius:6px;background:rgba(0,0,0,0.28);flex-wrap:wrap;gap:6px">
              <span>
                <b>${escapeHtml(tb.ship_name)}</b> (${escapeHtml(hullZh(tb.hull_class))}${tb.was_secondhand ? ' · 二手改装' : ''})
                · 挂装 <b style="color:#fde68a">${escapeHtml(tb.mounted_component_name || tb.mounted_component_id || '自动轮测')}</b>
                · 累计实海 <b>${num(tb.cumulative_test_months)} 月</b> (可靠性 +${fmtBp(tb.cumulative_reliability_gain_bp)})
              </span>
              <span class="v2-row" style="gap:5px">
                ${compOpts ? `<select class="v2-select" data-testbed-mount-comp="${escapeHtml(tb.ship_id)}" style="font-size:11px;padding:2px 6px">${compOpts}</select>
                <button type="button" class="v2-btn v2-btn-sm" data-testbed-action="mount" data-ship-id="${escapeHtml(tb.ship_id)}">换装部件</button>` : ''}
                <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-testbed-action="retire" data-ship-id="${escapeHtml(tb.ship_id)}">解除试验编</button>
              </span>
            </div>
          `).join('')}
        </div>
      ` : '<div class="v2-muted" style="font-size:11.5px;margin-bottom:6px">当前暂无常备综合试验舰：可将自有空闲船或二手旧船低成本改装为永久试验母舰，循环服役数十年！</div>'}
      ${candidates.length > 0 ? `
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;align-items:center">
          <select class="v2-select" data-testbed-convert-ship style="font-size:11.5px;max-width:260px">
            ${candidates.map((s) => `<option value="${escapeHtml(s.id)}">${escapeHtml(s.name)} (${escapeHtml(hullZh(s.hull_class))})</option>`).join('')}
          </select>
          <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-testbed-action="convert">🧪 改装为常备综合试验舰</button>
        </div>
      ` : ''}
    </div>
  `;
}

function renderActiveOutfittingsHtml(outfits) {
  if (!Array.isArray(outfits) || outfits.length === 0) return '';
  return `
    <div style="margin-top:8px;padding:9px 11px;border-radius:8px;background:rgba(14,116,144,0.22);border:1px solid rgba(56,189,248,0.38)">
      <strong style="color:#7dd3fc;font-size:12.5px">⚓ 毛坯核心首舰原地舾装转正队列 (${outfits.length} 艘 · 补装装甲/满编武器/舱室直接转正入列 · 零龙骨浪费)</strong>
      <div class="v2-col" style="gap:5px;margin-top:6px">
        ${outfits.map((oj) => `
          <div class="v2-between v2-mono" data-morph-key="pitch-outfit-${escapeHtml(oj.id)}" style="font-size:11.5px;padding:5px 8px;border-radius:6px;background:rgba(0,0,0,0.28);flex-wrap:wrap;gap:6px">
            <span><b>${escapeHtml(oj.blueprint_name)}</b> (${escapeHtml(hullZh(oj.hull_class))} · ${escapeHtml(oj.ship_id)})${oj.revision_directive ? ` · 改图 <b>${escapeHtml(oj.revision_directive)}</b>` : ''}</span>
            <span>舾装进度 <b style="color:#6ee7b7">${num(oj.progress_pct)}%</b> (${num(oj.completed_labor)}/${num(oj.total_labor)}h)</span>
          </div>
        `).join('')}
      </div>
    </div>
  `;
}

function hullZh(hc) {
  return HULL_LABEL_ZH[String(hc || '').toLowerCase()] || String(hc || '-');
}

function renderCalibrationDiffHtml(p) {
  if (p.measured_firepower_milli == null) {
    return `
      <div class="v2-row v2-mono" style="font-size:11.5px;color:#cbd5e1;gap:12px;flex-wrap:wrap">
        <span>理论预测：火力 <b>${fmt(num(p.predicted_firepower_milli) / 1000, 1)}</b></span>
        <span>航程 Δv <b>${fmt(num(p.predicted_dv_milli) / 1000, 0)}</b></span>
        <span>装甲 <b>${fmt(num(p.predicted_armor_milli) / 1000, 1)}</b></span>
        <span>舰员 <b>${num(p.predicted_crew_nominal)}</b></span>
        <span class="v2-pill">置信区间 ±${fmtBp(p.uncertainty_bp)}</span>
      </div>
    `;
  }

  const outCls = p.sea_trial_outcome === 'on_target_or_exceeded'
    ? 'v2-pill-good'
    : p.sea_trial_outcome === 'minor_shortfall'
      ? 'v2-pill-warn'
      : 'v2-pill-danger';

  return `
    <div style="padding:8px 10px;border-radius:8px;background:rgba(15,23,42,0.62);border:1px solid rgba(125,211,252,0.22);margin-top:6px">
      <div class="v2-between" style="margin-bottom:6px;flex-wrap:wrap;gap:6px">
        <strong style="font-size:12px;color:#fde68a">⚓ 原型舰深空海试实测校准报告</strong>
        <span class="v2-pill ${outCls}">${escapeHtml(p.sea_trial_outcome_label || p.sea_trial_outcome)}</span>
      </div>
      <div class="v2-row v2-mono" style="font-size:11.5px;gap:12px;flex-wrap:wrap">
        <span>火力：${fmt(num(p.predicted_firepower_milli) / 1000, 1)} → <b>${fmt(num(p.measured_firepower_milli) / 1000, 1)}</b> (${fmtSignedBp(p.firepower_delta_bp)})</span>
        <span>Δv：${fmt(num(p.predicted_dv_milli) / 1000, 0)} → <b>${fmt(num(p.measured_dv_milli) / 1000, 0)}</b> (${fmtSignedBp(p.dv_delta_bp)})</span>
        <span>装甲：${fmt(num(p.predicted_armor_milli) / 1000, 1)} → <b>${fmt(num(p.measured_armor_milli) / 1000, 1)}</b> (${fmtSignedBp(p.armor_delta_bp)})</span>
        <span>真实造价偏差：<b>${fmtSignedBp(p.real_cost_delta_bp)}</b></span>
      </div>
      ${p.credibility_before_bp != null && p.credibility_after_bp != null ? `
        <div class="v2-mono v2-muted" style="font-size:11px;margin-top:4px">
          船厂历史信誉校准：${fmtBp(p.credibility_before_bp)} → <b style="color:#7dd3fc">${fmtBp(p.credibility_after_bp)}</b>
          ${p.adjusted_ceiling_price != null ? ` · 实测核定上限 <b>${fmt(p.adjusted_ceiling_price, 1)} Cr</b>` : ''}
          ${num(p.rect_cost) > 0 ? ` · Block IA 整改预算 <b>${fmt(p.rect_cost, 1)} Cr</b>` : ''}
        </div>
      ` : ''}
    </div>
  `;
}

function renderSlipwayEconomicsStripHtml(econs) {
  if (!Array.isArray(econs) || econs.length === 0) return '';
  return `
    <div class="v2-grid-3" style="margin-top:8px;margin-bottom:10px">
      ${econs.map((ec) => {
        const ratio = (num(ec.margin_ratio_vs_small_bp, 10000) / 10000).toFixed(2);
        const isHigh = num(ec.margin_ratio_vs_small_bp) >= 25000;
        return `
          <div class="v2-stage-glass" data-morph-key="slipway-econ-${escapeHtml(ec.yard_scale)}" style="padding:9px 11px;border:1px solid ${isHigh ? 'rgba(52,211,153,0.38)' : 'rgba(148,163,184,0.22)'}">
            <div class="v2-between">
              <span class="v2-muted" style="font-size:11px">${escapeHtml(ec.label_zh)}</span>
              <span class="v2-pill ${isHigh ? 'v2-pill-good' : ''}">${ratio}× 船台日毛利</span>
            </div>
            <div class="v2-mono" style="font-size:14px;margin-top:3px;color:${isHigh ? '#6ee7b7' : '#e2e8f0'}">
              新建净利 <b>${fmt(ec.net_profit_per_slipway_day, 1)} Cr/船台日</b>
            </div>
            <div class="v2-mono v2-muted" style="font-size:11px;margin-top:2px">
              跨代改装：<b>${fmt(ec.refit_net_profit_per_slipway_day, 1)} Cr/日</b> · 长周期基准 ${num(ec.slow_tempo_program_days)}d (改装 ${num(ec.modernization_refit_days)}d)
            </div>
          </div>
        `;
      }).join('')}
    </div>
  `;
}

function renderActiveRefitsHtml(refits) {
  if (!Array.isArray(refits) || refits.length === 0) return '';
  return `
    <div style="margin-top:10px;padding:10px 12px;border-radius:8px;background:rgba(6,78,59,0.22);border:1px solid rgba(52,211,153,0.35)">
      <div class="v2-between" style="margin-bottom:6px">
        <strong style="color:#6ee7b7;font-size:12.5px">🔧 在坞扣留改装队列 (${refits.length} 艘 · 差量换件叠加定价 · 自动旧件折价回收 · 继承老船可靠性)</strong>
      </div>
      <div class="v2-col" style="gap:6px">
        ${refits.map((r) => {
          const recallDays = num(r.recall_transit_days_remaining, 0);
          const isRolling = r.execution_style === 'rolling_zone_exterior';
          const styleBadge = isRolling
            ? '<span class="v2-pill v2-pill-good" style="font-size:10px">非龙骨局部轮流改装（不停租·不停训）</span>'
            : '<span class="v2-pill v2-pill-warn" style="font-size:10px">全舰干坞大拆改装</span>';
          const phaseTxt = recallDays > 0
            ? `<b style="color:#fbbf24">召回返坞航行余 ${recallDays} 日</b>`
            : `${isRolling ? '局部轮改' : '扣留施工'} <b style="color:#7dd3fc">${num(r.progress_pct)}%</b> (${num(r.completed_labor)}/${num(r.total_labor)}h)`;
          const salvage = num(r.old_parts_salvage_credit, 0);
          const diffParts = Array.isArray(r.changed_parts_summary) && r.changed_parts_summary.length > 0
            ? r.changed_parts_summary.slice(0, 4).join(' · ')
            : '';
          return `
            <div class="v2-col v2-mono" data-morph-key="pitch-refit-${escapeHtml(r.id)}" style="gap:3px;font-size:11.5px;padding:6px 8px;border-radius:6px;background:rgba(0,0,0,0.28)">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                <span class="v2-row" style="gap:6px;flex-wrap:wrap"><b>${escapeHtml(r.ship_name)}</b> (${escapeHtml(hullZh(r.hull_class))}) → 换装 <b>${escapeHtml(r.target_blueprint_name)}</b> ${styleBadge}</span>
                <span>净合同 ${fmt(r.contract_price, 1)} Cr${salvage > 0 ? ` (旧件抵扣 -${fmt(salvage, 1)})` : ''} · ${phaseTxt} · 继承可靠性 <b class="v2-good">${fmtBp(num(r.inherited_reliability_bp, 9200))}</b></span>
              </div>
              ${diffParts ? `<div class="v2-muted" style="font-size:10.5px">变更明细：${escapeHtml(diffParts)}</div>` : ''}
            </div>
          `;
        }).join('')}
      </div>
    </div>
  `;
}

/**
 * Render Chartered MegaCorp Active Blueprint Pitch, Negotiation & Sea-Trial Calibration Panel.
 */
export function renderCorpPitchNegotiationHtml(view) {
  const pb = view?.contracts?.pitch_book || {};
  const credBp = num(pb.corp_credibility_bp, 7500);
  const proposals = Array.isArray(pb.proposals) ? pb.proposals : [];
  const refits = Array.isArray(pb.active_refit_jobs) ? pb.active_refit_jobs : [];
  const testbeds = Array.isArray(pb.testbed_ships) ? pb.testbed_ships : [];
  const outfits = Array.isArray(pb.active_outfitting_jobs) ? pb.active_outfitting_jobs : [];
  const econs = Array.isArray(pb.slipway_economics) ? pb.slipway_economics : [];
  const corpShips = Array.isArray(view?.corp?.ships) ? view.corp.ships : [];
  const corpComps = Array.isArray(view?.corp?.science?.components) ? view.corp.science.components : [];
  const bps = Array.isArray(view?.corp?.blueprints) ? view.corp.blueprints.filter((b) => b.valid !== false) : [];
  const hostPid = view?.corp?.host_polity_id || 'empire_0';
  const armsExport = Boolean(view?.charter?.arms_export);
  const polities = Array.isArray(view?.polities) ? view.polities : [];
  const eligiblePolities = polities.filter((p) => p.id === hostPid || (armsExport && p.diplomacy === 'trade_pact'));
  const targetOptions = eligiblePolities.length > 0 ? eligiblePolities : [{ id: hostPid, name: '本国皇家海军部' }];

  const openProposals = proposals.filter((p) => !['certified_block_i', 'rejected'].includes(p.stage_kind) && !(p.stage_kind === 'redline_failed' && p.merchant_converted));
  const archivedProposals = proposals.filter((p) => !openProposals.includes(p));
  const defaultBp = bps.find((b) => b.hull_class === 'cruiser' || b.hull_class === 'battleship') || bps[0];
  const defaultAsk = Math.max(600, Math.round(num(defaultBp?.estimated_cost, 1800) * 1.9));

  return `
    <div class="v2-card" data-morph-key="corp-pitch-negotiation-panel" style="border-color:rgba(251,191,36,0.45)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:6px">
        <div>
          <strong style="font-size:15px;color:#fde68a">🧭 理论蓝图主动推销 · 海军部三轮议价 · 原型舰海试校准与跨代改装飞轮</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            研发新一代构型后主动向领主推销 1 艘原型机；海试实测揭晓耦合参数并收窄技术族不确定度 50%，定型 Block I 解锁高毛利列装与全舰队跨代改装大单。
          </div>
        </div>
        <span class="v2-pill ${credBp >= 7500 ? 'v2-pill-good' : credBp >= 5000 ? 'v2-pill-warn' : 'v2-pill-danger'} v2-mono">
          船厂历史信誉 ${fmtBp(credBp)}
        </span>
      </div>

      ${renderSlipwayEconomicsStripHtml(econs)}

      ${renderTestbedFleetStripHtml(testbeds, corpShips, corpComps)}

      <form class="v2-bay-card" data-form-pitch-blueprint style="margin-bottom:10px;background:rgba(15,23,42,0.55)">
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:flex-end">
          <div class="v2-field" style="flex:2;min-width:190px">
            <label>推销理论蓝图</label>
            <select class="v2-select" name="blueprint_id" ${bps.length === 0 ? 'disabled' : ''}>
              ${bps.map((b) => `<option value="${escapeHtml(b.id)}" ${b.id === defaultBp?.id ? 'selected' : ''}>${escapeHtml(b.name)} (${escapeHtml(hullZh(b.hull_class))} · Block ${num(b.block_number, 1)}${b.estimated_cost != null ? ` · 预估工料~${fmt(b.estimated_cost, 0)}` : ''})</option>`).join('')}
            </select>
          </div>
          <div class="v2-field" style="min-width:140px">
            <label>目标政权海军部</label>
            <select class="v2-select" name="target_polity_id">
              ${targetOptions.map((p) => `<option value="${escapeHtml(p.id)}">${escapeHtml(p.name || p.id)}</option>`).join('')}
            </select>
          </div>
          <div class="v2-field" style="min-width:155px">
            <label>立项路线</label>
            <select class="v2-select" name="pitch_kind">
              <option value="fleet_modernization_refit">现役舰队跨代改装立项</option>
              <option value="new_hull_program">新舰型原型首舰立项</option>
            </select>
          </div>
          <div class="v2-field" style="width:120px">
            <label>原型报价 (Cr)</label>
            <input class="v2-input v2-mono" name="ask_prototype_price" type="number" min="100" step="50" value="${defaultAsk}" required>
          </div>
          <button type="submit" class="v2-btn v2-btn-primary" ${bps.length === 0 ? 'disabled' : ''}>📨 递交海军部评审</button>
        </div>
      </form>

      ${openProposals.length === 0 ? '<div class="v2-empty">当前无在审或在建的原型推销提案。研发跨代新蓝图（有效代差 ≥ +15%）后即可上方递交立项！</div>' : `
        <div class="v2-col" style="gap:8px">
          ${openProposals.map((p) => {
            const cls = STAGE_BADGE_CLS[p.stage_kind] || '';
            const lastNote = Array.isArray(p.admiralty_notes) && p.admiralty_notes.length > 0
              ? p.admiralty_notes[p.admiralty_notes.length - 1]
              : '';
            const midOffer = Math.round((num(p.current_ask_price) + num(p.lord_counter_price || p.current_ask_price)) / 2);
            return `
              <div class="v2-bay-card" data-morph-key="corp-pitch-${escapeHtml(p.id)}">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                  <div>
                    <strong style="color:#7dd3fc">${escapeHtml(p.blueprint_name)}</strong>
                    <span class="v2-pill" style="margin-left:6px">${escapeHtml(hullZh(p.hull_class))} · ${escapeHtml(p.pitch_kind_label)}</span>
                    <span class="v2-pill ${cls}" style="margin-left:4px">${escapeHtml(p.stage_label)} (议价 ${num(p.negotiation_round)}/3 轮)</span>
                  </div>
                  <span class="v2-mono" style="font-size:12px">
                    要价 <b>${fmt(p.current_ask_price, 1)}</b> Cr
                    ${p.agreed_prototype_price != null ? ` · 签约托管 <b style="color:#6ee7b7">${fmt(p.agreed_prototype_price, 1)} Cr</b>` : ''}
                    · 超支皇室共担 ${fmtBp(p.cost_overrun_share_bp)}
                  </span>
                </div>

                ${renderCalibrationDiffHtml(p)}

                ${p.stage_kind === 'prototype_approved' ? `
                  <div class="v2-between v2-mono" style="margin-top:6px;font-size:11.5px;color:#93c5fd">
                    <span>🏗 原型首舰船台编号 ${escapeHtml(p.prototype_job_id || '-')} · 分期托管合同 ${escapeHtml(p.prototype_contract_id || '-')}</span>
                    <span>总装进度 <b>${num(p.prototype_progress_pct, 0)}%</b>（完工即触发深空海试揭晓）</span>
                  </div>
                ` : ''}

                ${lastNote ? `<div class="v2-muted" style="font-size:11.5px;margin-top:5px">💬 ${escapeHtml(lastNote)}</div>` : ''}

                ${p.stage_kind === 'counter_offered' ? `
                  <div class="v2-row" style="margin-top:8px;gap:8px;flex-wrap:wrap;align-items:center">
                    <span class="v2-mono" style="font-size:12px;color:#fde68a">海军部第 ${num(p.negotiation_round)}/3 轮还价：<b>${fmt(p.lord_counter_price, 1)} Cr</b></span>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-pitch-reply="${escapeHtml(p.id)}" data-accept="true">✓ 接受还价并入坞立项</button>
                    ${num(p.negotiation_round) < 3 ? `
                      <input class="v2-input v2-mono" data-pitch-rev-ask="${escapeHtml(p.id)}" type="number" min="100" step="50" value="${midOffer}" style="width:105px">
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-reply="${escapeHtml(p.id)}" data-accept="false" data-with-ask="true">↺ 提交反报价</button>
                    ` : '<span class="v2-pill v2-pill-warn">第3轮终局报价：拒绝即终止</span>'}
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-pitch-reply="${escapeHtml(p.id)}" data-accept="false">✕ 放弃本案</button>
                  </div>
                ` : ''}

                ${p.stage_kind === 'outfitting_lead_ship' ? `
                  <div class="v2-between v2-mono" style="margin-top:6px;font-size:11.5px;color:#6ee7b7">
                    <span>⚓ 毛坯船壳 ${escapeHtml(p.prototype_ship_id || '-')} 原地补舾装转正中（零龙骨浪费）</span>
                    <span>舾装进度 <b>${num(p.outfitting_progress_pct, 0)}%</b></span>
                  </div>
                ` : ''}

                ${p.stage_kind === 'revision_requested' ? `
                  <div class="v2-row" style="margin-top:8px;gap:8px;flex-wrap:wrap;align-items:center">
                    <span class="v2-mono" style="font-size:12px;color:#fde68a">客户定向改图指令 (第 ${num(p.revision_count)}/3 轮)：<b>${escapeHtml(p.pending_revision_directive || 'boost_armor_reliability')}</b></span>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-pitch-revise="${escapeHtml(p.id)}" data-directive="${escapeHtml(p.pending_revision_directive || 'boost_armor_reliability')}">📐 执行非龙骨改图并${p.prototype_ship_id ? '在原毛坯壳原地舾装' : '重新递交评审'}</button>
                    ${p.prototype_ship_id ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-pitch-settle="${escapeHtml(p.id)}" data-action="sell_bare_hull_to_voyager">🚢 退单止损 · 毛坯改商船转卖行商</button>` : ''}
                  </div>
                ` : ''}

                ${['sea_trial_completed', 'rectification_offered', 'redline_failed'].includes(p.stage_kind) ? `
                  <div class="v2-row" style="margin-top:8px;gap:8px;flex-wrap:wrap">
                    ${p.sea_trial_outcome === 'on_target_or_exceeded' ? `
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-pitch-settle="${escapeHtml(p.id)}" data-action="outfit_bare_hull_to_lead_ship">⚓ 毛坯原地补舾装转正为正式首舰</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="certify_and_order_series">✓ 快速定型认证 Block I</button>
                    ` : ''}
                    ${p.sea_trial_outcome === 'minor_shortfall' ? `
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-pitch-settle="${escapeHtml(p.id)}" data-action="outfit_bare_hull_to_lead_ship">⚓ 按实测折价原地舾装转正首舰</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="accept_adjusted_budget">📉 快速调价 (${fmt(p.adjusted_ceiling_price, 1)} Cr) 定型</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="fund_block_1a_rectification">🔧 联合注资 Block IA 返坞整改</button>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-pitch-settle="${escapeHtml(p.id)}" data-action="sell_bare_hull_to_voyager">🚢 退单毛坯转卖行商回血</button>
                    ` : ''}
                    ${p.sea_trial_outcome === 'safety_redline_failed' && !p.merchant_converted ? `
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="fund_block_1a_rectification">🔧 返坞执行 Block IA 安全整改</button>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-pitch-settle="${escapeHtml(p.id)}" data-action="sell_bare_hull_to_voyager">🚢 保留毛坯龙骨 · 改远洋商船卖给行商回血</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="convert_failed_hull_to_merchant">📦 转售铁工重商船</button>
                    ` : ''}
                  </div>
                ` : ''}
              </div>
            `;
          }).join('')}
        </div>
      `}

      ${renderActiveOutfittingsHtml(outfits)}

      ${renderActiveRefitsHtml(refits)}

      ${archivedProposals.length > 0 ? `
        <details class="v2-fold" style="margin-top:10px">
          <summary><span>📚 已定型 Block I / 历史结案推销档案 (${archivedProposals.length} 项)</span><span class="v2-fold-chevron"></span></summary>
          <div class="v2-fold-body v2-col" style="gap:6px">
            ${archivedProposals.map((p) => `
              <div class="v2-between" data-morph-key="corp-pitch-arch-${escapeHtml(p.id)}" style="font-size:12px;padding:6px 8px;border-radius:6px;background:rgba(0,0,0,0.25)">
                <span>
                  <b>${escapeHtml(p.blueprint_name)}</b> (${escapeHtml(hullZh(p.hull_class))})
                  <span class="v2-pill ${STAGE_BADGE_CLS[p.stage_kind] || ''}" style="margin-left:6px">${escapeHtml(p.stage_label)}</span>
                </span>
                <span class="v2-mono v2-muted">
                  ${p.follow_on_budget != null ? `后续/改装预算 ${fmt(p.follow_on_budget, 1)} Cr (改装 ${num(p.modernization_refit_slots)} 艘)` : escapeHtml(p.reject_reason || (p.merchant_converted ? '已保留船壳改建重商船' : '-'))}
                </span>
              </div>
            `).join('')}
          </div>
        </details>
      ` : ''}
    </div>
  `;
}

/**
 * Render Space Lord Admiralty Blueprint Pitch Review, Counter-Offer & Sea-Trial Verdict Panel.
 */
export function renderLordPitchNegotiationHtml(view) {
  const pb = view?.contracts?.pitch_book || {};
  const credBp = num(pb.corp_credibility_bp, 7500);
  const proposals = Array.isArray(pb.proposals) ? pb.proposals : [];
  const refits = Array.isArray(pb.active_refit_jobs) ? pb.active_refit_jobs : [];
  const outfits = Array.isArray(pb.active_outfitting_jobs) ? pb.active_outfitting_jobs : [];
  const econs = Array.isArray(pb.slipway_economics) ? pb.slipway_economics : [];

  const activeProposals = proposals.filter((p) => !['certified_block_i', 'rejected'].includes(p.stage_kind) && !(p.stage_kind === 'redline_failed' && p.merchant_converted));
  const archivedProposals = proposals.filter((p) => !activeProposals.includes(p));

  return `
    <details class="v2-fold" data-morph-key="lord-pitch-negotiation-panel" ${activeProposals.length > 0 ? 'open' : ''} style="border-color:rgba(251,191,36,0.45)">
      <summary>
        <div class="v2-row" style="gap:8px;flex-wrap:wrap">
          <strong>⚓ 帝国海军部 · 船厂新一代原型舰推销审批 (${activeProposals.length} 项待办)</strong>
          <span class="v2-pill v2-pill-gold v2-mono">特许船厂信誉 ${fmtBp(credBp)}</span>
        </div>
        <span class="v2-fold-chevron"></span>
      </summary>
      <div class="v2-fold-body">

      ${activeProposals.length === 0 ? `
        <div class="v2-muted" style="font-size:12px;padding:4px 2px">
          船厂当前暂无待御批的新一代原型舰推销案。待船厂研发出跨代新舰并递交推销后，可在此议价、审批 1 艘原型试航合同并开启主力舰改装。
        </div>
      ` : `
        <div class="v2-col" style="gap:9px">
          ${activeProposals.map((p) => {
            const cls = STAGE_BADGE_CLS[p.stage_kind] || '';
            const suggestedCounter = Math.max(200, Math.round(num(p.current_ask_price, 1500) * 0.88));
            const lastNote = Array.isArray(p.admiralty_notes) && p.admiralty_notes.length > 0
              ? p.admiralty_notes[p.admiralty_notes.length - 1]
              : '';
            return `
              <div class="v2-card" data-morph-key="lord-pitch-${escapeHtml(p.id)}" style="padding:12px 14px">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                  <div>
                    <strong class="v2-gold">${escapeHtml(p.blueprint_name)}</strong>
                    <span class="v2-pill" style="margin-left:6px">${escapeHtml(hullZh(p.hull_class))} · ${escapeHtml(p.pitch_kind_label)}</span>
                    <span class="v2-pill ${cls}" style="margin-left:4px">${escapeHtml(p.stage_label)} (议价 ${num(p.negotiation_round)}/3 轮)</span>
                  </div>
                  <span class="v2-mono" style="font-size:12px">
                    船厂报价 <b>${fmt(p.current_ask_price, 1)} Cr</b>
                    ${p.agreed_prototype_price != null ? ` · 御批托管 <b class="v2-gold">${fmt(p.agreed_prototype_price, 1)} Cr</b>` : ''}
                  </span>
                </div>

                ${renderCalibrationDiffHtml(p)}

                ${lastNote ? `<div class="v2-muted" style="font-size:11.5px;margin-top:5px">📜 ${escapeHtml(lastNote)}</div>` : ''}

                ${p.stage_kind === 'pitched' ? `
                  <div class="v2-row" style="margin-top:9px;gap:8px;flex-wrap:wrap;align-items:center">
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-lord-pitch-review="${escapeHtml(p.id)}" data-decision="approve_prototype">👑 御批 1 艘原型机托管立项</button>
                    ${num(p.negotiation_round) < 3 ? `
                      <input class="v2-input v2-mono" data-lord-counter-price="${escapeHtml(p.id)}" type="number" min="100" step="50" value="${suggestedCounter}" style="width:100px" title="还价金额 (Cr)">
                      <input class="v2-input v2-mono" data-lord-overrun-pct="${escapeHtml(p.id)}" type="number" min="0" max="100" step="5" value="50" style="width:72px" title="皇室超支共担比例 (%)">
                      <button type="button" class="v2-btn v2-btn-sm" data-lord-pitch-review="${escapeHtml(p.id)}" data-decision="counter_offer">⚖ 发起第 ${num(p.negotiation_round) + 1}/3 轮还价</button>
                    ` : ''}
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-lord-pitch-review="${escapeHtml(p.id)}" data-decision="reject">✕ 驳回立项</button>
                  </div>
                  ${num(p.revision_count) < 3 ? `
                    <div class="v2-row" style="margin-top:6px;gap:6px;flex-wrap:wrap;align-items:center">
                      <select class="v2-select" data-lord-rev-dir="${escapeHtml(p.id)}" style="font-size:11.5px;max-width:210px">
                        <option value="lower_cost">要求降本减配 (-14% 成本)</option>
                        <option value="boost_speed_dv">要求提速增程 (+14% Δv / +10% 推重)</option>
                        <option value="boost_thermal_anti_swarm">要求抗虫热能近防改型 (+18% 近防)</option>
                        <option value="boost_armor_reliability">要求增甲提可靠性 (+14% 装甲)</option>
                      </select>
                      <button type="button" class="v2-btn v2-btn-sm" data-lord-pitch-revise="${escapeHtml(p.id)}">📐 退回定向修改设计 (不废案)</button>
                    </div>
                  ` : ''}
                ` : ''}

                ${p.stage_kind === 'outfitting_lead_ship' ? `
                  <div class="v2-mono v2-muted" style="margin-top:6px;font-size:11.5px;color:#6ee7b7">
                    ⚓ 毛坯核心船体正原地补舾装转正为帝国首舰 · 进度 <b>${num(p.outfitting_progress_pct, 0)}%</b>
                  </div>
                ` : ''}

                ${p.stage_kind === 'prototype_approved' ? `
                  <div class="v2-mono v2-muted" style="margin-top:6px;font-size:11.5px">
                    🏗 毛坯核心测试舰在建进度 <b>${num(p.prototype_progress_pct, 0)}%</b> · 托管合同 ${escapeHtml(p.prototype_contract_id || '-')}（35%首付 + 35%合拢 + 30%海试尾款）
                  </div>
                ` : ''}

                ${['sea_trial_completed', 'rectification_offered', 'redline_failed'].includes(p.stage_kind) ? `
                  <div class="v2-row" style="margin-top:9px;gap:8px;flex-wrap:wrap">
                    ${p.sea_trial_outcome === 'on_target_or_exceeded' ? `
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-pitch-settle="${escapeHtml(p.id)}" data-action="outfit_bare_hull_to_lead_ship">⚓ 御准毛坯原地补舾装转正首舰</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="certify_and_order_series">✓ 快速定型并批产/改装</button>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-pitch-settle="${escapeHtml(p.id)}" data-action="accept_lead_truncate_series">✂ 仅折价收首舰 · 砍掉后续单</button>
                    ` : ''}
                    ${p.sea_trial_outcome === 'minor_shortfall' ? `
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-pitch-settle="${escapeHtml(p.id)}" data-action="outfit_bare_hull_to_lead_ship">⚓ 按实测折价原地舾装转正首舰</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="accept_lead_truncate_series">✂ 仅折价收首舰 · 砍单止损</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="fund_block_1a_rectification">🔧 拨款启动 Block IA 返坞整改</button>
                    ` : ''}
                    ${p.sea_trial_outcome === 'safety_redline_failed' && !p.merchant_converted ? `
                      <button type="button" class="v2-btn v2-btn-sm" data-pitch-settle="${escapeHtml(p.id)}" data-action="fund_block_1a_rectification">🔧 拨款返坞执行 Block IA 整改</button>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-pitch-settle="${escapeHtml(p.id)}" data-action="sell_bare_hull_to_voyager">🚢 退回尾款 · 准许毛坯改商船转卖行商</button>
                    ` : ''}
                  </div>
                  ${num(p.revision_count) < 3 && !p.merchant_converted ? `
                    <div class="v2-row" style="margin-top:6px;gap:6px;flex-wrap:wrap;align-items:center">
                      <select class="v2-select" data-lord-rev-dir="${escapeHtml(p.id)}" style="font-size:11.5px;max-width:210px">
                        <option value="lower_cost">原壳改图：降本减配</option>
                        <option value="boost_speed_dv">原壳改图：提速增程</option>
                        <option value="boost_thermal_anti_swarm">原壳改图：抗虫热能近防</option>
                        <option value="boost_armor_reliability">原壳改图：增甲提可靠性</option>
                      </select>
                      <button type="button" class="v2-btn v2-btn-sm" data-lord-pitch-revise="${escapeHtml(p.id)}">📐 令船厂在原毛坯壳上改图再舾装</button>
                    </div>
                  ` : ''}
                ` : ''}
              </div>
            `;
          }).join('')}
        </div>
      `}

      ${renderActiveOutfittingsHtml(outfits)}

      ${renderActiveRefitsHtml(refits)}

      ${archivedProposals.length > 0 ? `
        <details class="v2-fold" style="margin-top:10px">
          <summary><span>📜 海军部历史定型 Block I 与评审归档 (${archivedProposals.length} 项)</span><span class="v2-fold-chevron"></span></summary>
          <div class="v2-fold-body v2-col" style="gap:6px">
            ${archivedProposals.map((p) => `
              <div class="v2-between" data-morph-key="lord-pitch-arch-${escapeHtml(p.id)}" style="font-size:12px">
                <span><b>${escapeHtml(p.blueprint_name)}</b> (${escapeHtml(hullZh(p.hull_class))}) · ${escapeHtml(p.stage_label)}</span>
                <span class="v2-mono v2-muted">${p.follow_on_budget != null ? `列装/改装投入 ${fmt(p.follow_on_budget, 1)} Cr (改装 ${num(p.modernization_refit_slots)} 艘)` : escapeHtml(p.reject_reason || '-')}</span>
              </div>
            `).join('')}
          </div>
        </details>
      ` : ''}
      </div>
    </details>
  `;
}

/**
 * Delegated click handler shared by `corp_v2_ui.js` and `lord_ui.js`.
 * Returns `true` when the click belonged to a pitch/calibration control.
 */
export function handlePitchUiClick(btn, containerEl, sendCmd) {
  if (!btn) return false;

  if (btn.dataset.pitchReply) {
    const pitchId = btn.dataset.pitchReply;
    const accept = btn.dataset.accept === 'true';
    let revisedAsk = null;
    if (!accept && btn.dataset.withAsk === 'true') {
      const inp = containerEl?.querySelector(`[data-pitch-rev-ask="${CSS.escape(pitchId)}"]`);
      revisedAsk = Math.max(100, num(inp?.value, 1000));
    }
    sendCmd?.({
      type: 'reply_pitch_counter_offer',
      pitch_id: pitchId,
      accept,
      revised_ask_price: revisedAsk,
    });
    return true;
  }

  if (btn.dataset.lordPitchReview) {
    const pitchId = btn.dataset.lordPitchReview;
    const decision = btn.dataset.decision;
    let counterPrice = null;
    let overrunBp = null;
    if (decision === 'counter_offer') {
      const priceEl = containerEl?.querySelector(`[data-lord-counter-price="${CSS.escape(pitchId)}"]`);
      const shareEl = containerEl?.querySelector(`[data-lord-overrun-pct="${CSS.escape(pitchId)}"]`);
      counterPrice = Math.max(100, num(priceEl?.value, 1200));
      overrunBp = Math.max(0, Math.min(10000, Math.round(num(shareEl?.value, 50) * 100)));
    }
    sendCmd?.({
      type: 'review_blueprint_pitch',
      pitch_id: pitchId,
      decision,
      counter_price: counterPrice,
      overrun_share_bp: overrunBp,
      reason: null,
    });
    return true;
  }

  if (btn.dataset.pitchSettle) {
    sendCmd?.({
      type: 'settle_sea_trial_calibration',
      pitch_id: btn.dataset.pitchSettle,
      action: btn.dataset.action,
    });
    return true;
  }

  if (btn.dataset.lordPitchRevise) {
    const pitchId = btn.dataset.lordPitchRevise;
    const sel = containerEl?.querySelector(`[data-lord-rev-dir="${CSS.escape(pitchId)}"]`);
    const directive = String(sel?.value || 'boost_armor_reliability');
    sendCmd?.({
      type: 'revise_pitch_design',
      pitch_id: pitchId,
      directive,
      revised_ask_price: null,
      note: null,
    });
    return true;
  }

  if (btn.dataset.pitchRevise) {
    sendCmd?.({
      type: 'revise_pitch_design',
      pitch_id: btn.dataset.pitchRevise,
      directive: String(btn.dataset.directive || 'boost_armor_reliability'),
      revised_ask_price: null,
      note: null,
    });
    return true;
  }

  if (btn.dataset.testbedAction) {
    const action = btn.dataset.testbedAction;
    let shipId = btn.dataset.shipId || '';
    let componentId = null;
    if (action === 'convert') {
      const sel = containerEl?.querySelector('[data-testbed-convert-ship]');
      shipId = String(sel?.value || '').trim();
    } else if (action === 'mount' && shipId) {
      const sel = containerEl?.querySelector(`[data-testbed-mount-comp="${CSS.escape(shipId)}"]`);
      componentId = sel?.value ? String(sel.value).trim() : null;
    }
    if (shipId) {
      sendCmd?.({
        type: 'configure_testbed_ship',
        ship_id: shipId,
        action,
        component_id: componentId,
      });
    }
    return true;
  }

  return false;
}

/**
 * Delegated form submit handler for `corp_v2_ui.js`.
 * Returns `true` when the form belonged to `pitch_negotiation_ui.js`.
 */
export function handlePitchUiSubmit(form, sendCmd) {
  if (!form || !form.matches('[data-form-pitch-blueprint]')) return false;
  const fd = new FormData(form);
  const bpId = String(fd.get('blueprint_id') || '').trim();
  const targetPid = String(fd.get('target_polity_id') || '').trim();
  const pitchKind = String(fd.get('pitch_kind') || 'new_hull_program').trim();
  const askPrice = Math.max(100, num(fd.get('ask_prototype_price'), 1500));
  if (bpId && targetPid) {
    sendCmd?.({
      type: 'pitch_blueprint_to_polity',
      blueprint_id: bpId,
      target_polity_id: targetPid,
      ask_prototype_price: askPrice,
      pitch_kind: pitchKind,
    });
  }
  return true;
}
