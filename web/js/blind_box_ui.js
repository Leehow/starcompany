/**
 * StarCompany Phase 3 · Deep-Space Mystery Blind-Box Alerts & Relic Sample Vault UI.
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, encounter weight, structural stress, or R&D math in JS.
 *     Every fuzzy sensor pre-warning, detour propellant cost, topology report,
 *     and relic R&D bonus is projected verbatim from Rust SeatView.blind_box.
 *   - Pure declarative HTML rendered through parent chamber morphHtml (data-morph-key).
 *   - Strictly authentic StarCompany in-universe terminology only.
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

function fmtBpPct(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

const FRONTIER_OPTIONS = [
  { id: 'KeelGravityMaterials', label: '超巨型引力承力材料' },
  { id: 'MagneticTorchPropulsion', label: '长喷管磁约束聚变火炬' },
  { id: 'ThermalSuperconductors', label: '极低温超导配电与相变排热' },
  { id: 'FireControlSupercomputing', label: '分布式抗扰火控超算' },
  { id: 'HeavyNavalOrdnance', label: '脊柱电磁重炮与近防阵列' },
  { id: 'ClosedLoopBiosphere', label: '百万人口闭环生态穹顶' },
  { id: 'SpaceFoldAndComms', label: '空间折越与亚空间通讯' },
];

const LOOT_RES_ZH = {
  rare_gas: '星云稀有气',
  luxury_goods: '皇家奢侈品',
  superconductors: '高温超导材',
  alloys: '星舰特种合金',
  composites: '纳米复合材',
};

function readBlindBoxBook(view) {
  return view?.blind_box || view?.contracts?.blind_box_book || {};
}

export function countBlindBoxAlerts(view) {
  const bb = readBlindBoxBook(view);
  const pending = Array.isArray(bb.pending_anomalies) ? bb.pending_anomalies.length : 0;
  const unredeemed = num(bb.unredeemed_sample_count, 0);
  return pending + unredeemed;
}

function renderFrontierSelectHtml(sampleId, recommendedFrontier) {
  const opts = FRONTIER_OPTIONS.map((fr) => {
    const isRec = fr.id === recommendedFrontier;
    const tag = isRec ? `${fr.label} (★1.35x 共振推荐)` : fr.label;
    return `<option value="${escapeHtml(fr.id)}" ${isRec ? 'selected' : ''}>${escapeHtml(tag)}</option>`;
  }).join('');
  return `<select class="v2-select" data-bbx-frontier-sel="${escapeHtml(sampleId)}" style="font-size:11.5px;padding:3px 6px">${opts}</select>`;
}

function renderLootPillsHtml(report) {
  const pills = [];
  if (num(report.bounty_cash_awarded) > 0) {
    pills.push(`<span class="v2-pill v2-pill-gold v2-mono">缉私赏金 +${fmt(report.bounty_cash_awarded, 1)} Cr</span>`);
  }
  const lootMap = report.physical_loot_awarded || {};
  for (const [resId, qty] of Object.entries(lootMap)) {
    if (num(qty) > 0) {
      const rname = LOOT_RES_ZH[resId] || resId;
      pills.push(`<span class="v2-pill v2-pill-good v2-mono">${escapeHtml(rname)} +${fmt(qty, 1)}</span>`);
    }
  }
  if (report.relic_sample_dropped) {
    pills.push(`<span class="v2-pill v2-pill-cyan v2-mono">珍稀科研样本 ${escapeHtml(report.relic_sample_dropped)}</span>`);
  }
  return pills.join(' ');
}

/**
 * Render Star Map Deep-Space Blind-Box Pre-Warning & Relic Vault Card (Lord & Corp Star Map Drawers).
 */
export function renderBlindBoxStarMapAlertsHtml(view) {
  const bb = readBlindBoxBook(view);
  const pending = Array.isArray(bb.pending_anomalies) ? bb.pending_anomalies : [];
  const samples = Array.isArray(bb.relic_samples) ? bb.relic_samples : [];
  const unredeemedSamples = samples.filter((s) => !s.redeemed);
  const reports = Array.isArray(bb.recent_reports) ? bb.recent_reports : [];

  if (pending.length === 0 && unredeemedSamples.length === 0 && reports.length === 0) {
    return '';
  }

  return `
    <div class="v2-card" data-morph-key="blind-box-starmap-panel" style="border-color:${pending.length > 0 ? 'rgba(245,158,11,0.58)' : 'rgba(56,189,248,0.36)'}">
      <div class="v2-between" style="gap:6px;flex-wrap:wrap;margin-bottom:6px">
        <div>
          <strong style="font-size:13.5px;color:${pending.length > 0 ? '#fcd34d' : '#7dd3fc'}">
            🔭 深空神秘盲盒预警与异星科研样本库
          </strong>
          <div class="v2-muted" style="font-size:11px;margin-top:2px">
            深空航段不刷固定明牌目标，由航线偏远度、热辐射与自引力特征暗算触发，直接按舰体真实积木拓扑与承力龙骨结算。
          </div>
        </div>
        <div class="v2-row" style="gap:4px;flex-wrap:wrap">
          ${pending.length > 0 ? `<span class="v2-pill v2-pill-warn v2-mono">待决预警 ${pending.length}</span>` : ''}
          ${unredeemedSamples.length > 0 ? `<span class="v2-pill v2-pill-cyan v2-mono">待破译样本 ${unredeemedSamples.length}</span>` : ''}
        </div>
      </div>

      ${pending.map((a) => `
        <div class="v2-bay-card" data-morph-key="bbx-alert-${escapeHtml(a.id)}" style="padding:9px 10px;margin-top:7px;border-color:rgba(245,158,11,0.45);background:rgba(120,53,15,0.16)">
          <div class="v2-between" style="gap:6px;flex-wrap:wrap">
            <strong style="color:#fde68a;font-size:12.5px">⚠ 【深空奇遇】${escapeHtml(a.fuzzy_signature_title_zh)}</strong>
            <span class="v2-pill v2-pill-warn v2-mono">D${num(a.expires_day)} 前抉择</span>
          </div>
          <div class="v2-muted" style="font-size:11.5px;margin-top:3px">
            舰船：<b>${escapeHtml(a.primary_ship_name)}</b> · 航段：${escapeHtml(a.from_system_name)} → ${escapeHtml(a.to_system_name)} (偏远度 ${fmtBpPct(a.route_remoteness_bp)} · 传感 ${fmtBpPct(a.sensor_rating_bp)})
          </div>
          <div style="font-size:11.5px;color:#e2e8f0;margin-top:4px;line-height:1.45">
            ${escapeHtml(a.fuzzy_sensor_hint_zh)}
          </div>
          <div class="v2-muted v2-mono" style="font-size:10.5px;margin-top:3px">
            传感置信度：${escapeHtml(a.confidence_band_zh)}
          </div>
          <div class="v2-row" style="gap:5px;flex-wrap:wrap;margin-top:7px">
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-bbx-resolve="${escapeHtml(a.id)}" data-bbx-tactic="investigate_and_engage">
              ⚔ 抵近勘测与迎击 (夺样本/缉私)
            </button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-bbx-resolve="${escapeHtml(a.id)}" data-bbx-tactic="evasive_detour" ${a.can_afford_detour_fuel ? '' : 'disabled'} title="${a.can_afford_detour_fuel ? '额外消耗推进工质并延长航期以零损伤安全绕行' : '剩余推进工质不足以执行大角度变轨绕行'}">
              🧭 全推力变轨绕行 (-${fmtBpPct(a.detour_extra_fuel_bp)}工质 / +${num(a.detour_extra_days)}日)
            </button>
            <button type="button" class="v2-btn v2-btn-sm" data-bbx-resolve="${escapeHtml(a.id)}" data-bbx-tactic="seal_bulkheads_and_brace">
              🛡 全舰封舱抗冲击通过
            </button>
          </div>
        </div>
      `).join('')}

      ${unredeemedSamples.length > 0 ? `
        <div style="margin-top:8px;padding-top:7px;border-top:1px dashed rgba(125,211,252,0.24)">
          <div class="v2-mono" style="font-size:11px;color:#7dd3fc;margin-bottom:5px">
            🧬 盲盒限定异星珍稀科研样本库 (${unredeemedSamples.length} 份可注入专精前沿突破)
          </div>
          ${unredeemedSamples.map((sp) => `
            <div class="v2-bay-card" data-morph-key="bbx-relic-${escapeHtml(sp.id)}" style="padding:8px 9px;margin-top:5px">
              <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                <strong style="font-size:12px;color:#bae6fd">✦ ${escapeHtml(sp.label_zh)}</strong>
                <span class="v2-pill v2-pill-cyan v2-mono">+${fmt(sp.rd_work_bonus, 0)} 科研功${sp.bio_lab_catalyzed ? ' · 生物实验室催化' : ''}</span>
              </div>
              <div class="v2-muted" style="font-size:11px;margin-top:2px">
                采集舰：${escapeHtml(sp.source_ship_name)} · 推荐共振方向：${escapeHtml(sp.recommended_frontier_label_zh)}
              </div>
              <div class="v2-row" style="gap:5px;flex-wrap:wrap;margin-top:6px">
                ${renderFrontierSelectHtml(sp.id, sp.recommended_frontier)}
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-bbx-redeem="${escapeHtml(sp.id)}">
                  🔬 破译兑换跨代突破
                </button>
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      ${reports.length > 0 ? `
        <details class="v2-fold" data-morph-key="bbx-history-fold" style="margin-top:8px">
          <summary style="font-size:11.5px">
            <span>📜 近期深空奇遇与积木拓扑抗冲击记录 (${reports.length} 条)</span>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body" style="padding-top:6px">
            ${reports.slice(0, 5).map((r) => `
              <div style="padding:6px 0;border-bottom:1px dashed rgba(148,163,184,0.15);font-size:11.5px">
                <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                  <strong>D${num(r.day)} · ${escapeHtml(r.primary_ship_name)} · 【${escapeHtml(r.archetype_title_zh)}】</strong>
                  <span class="v2-pill v2-mono">龙骨峰值应力 ${fmtBpPct(r.post_impact_edge_util_bp)}</span>
                </div>
                <div class="v2-muted" style="margin-top:2px">
                  战术：${escapeHtml(r.tactic_label_zh)} · 船体损耗 ${Math.round(num(r.hull_damage_milli) / 1000)} HP · 人员减员 ${num(r.casualties_persons)} 人
                </div>
                ${Array.isArray(r.topology_highlights_zh) && r.topology_highlights_zh.length > 0 ? `
                  <div style="color:#cbd5e1;margin-top:2px">• ${escapeHtml(r.topology_highlights_zh[0])}</div>
                ` : ''}
                <div class="v2-row" style="gap:4px;flex-wrap:wrap;margin-top:3px">
                  ${renderLootPillsHtml(r)}
                </div>
              </div>
            `).join('')}
          </div>
        </details>
      ` : ''}
    </div>
  `;
}

/**
 * Delegated click handler for ResolveBlindBoxAnomaly & RedeemBlindBoxSampleForRd buttons.
 */
export function handleBlindBoxUiClick(btn, containerEl, sendCmd) {
  if (!btn) return false;
  const resolveId = btn.dataset.bbxResolve;
  if (resolveId) {
    const tactic = btn.dataset.bbxTactic || 'seal_bulkheads_and_brace';
    sendCmd?.({
      type: 'resolve_blind_box_anomaly',
      anomaly_id: resolveId,
      tactic,
    });
    return true;
  }
  const redeemId = btn.dataset.bbxRedeem;
  if (redeemId) {
    const sel = containerEl?.querySelector(`[data-bbx-frontier-sel="${CSS.escape(redeemId)}"]`);
    const targetFrontier = sel?.value || 'KeelGravityMaterials';
    sendCmd?.({
      type: 'redeem_blind_box_sample_for_rd',
      sample_id: redeemId,
      target_frontier: targetFrontier,
    });
    return true;
  }
  return false;
}
