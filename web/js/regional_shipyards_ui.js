/**
 * StarCompany Phase 4B (`p4b-regional-yards`, Master Spec §9.2):
 * Competing Regional Shipyards (`RegionalShipyard`), Asymmetric Crown Shutdown,
 * Autonomous Governor & Noble Local Fleets, `2A` Empire Tech & Blueprint Sharing Pool
 * (`15` Months Exclusivity + `4.0%` Statutory Internal Royalty), and Imperial Shipyard Atrophy UI.
 *
 * Strict Architecture Invariants (`AGENTS.md`):
 *   - ZERO gameplay, RFQ bid scoring, proficiency, or royalty math in JS.
 *     Every metric, grievance, unlock countdown, and award recommendation is projected
 *     verbatim from Rust `SeatView.regional_shipyards`.
 *   - Pure declarative HTML rendered through parent chamber `morphHtml` (`data-morph-key`).
 *   - Strictly authentic StarCompany in-universe Chinese terminology only.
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

const SCALE_SHORT_ZH = {
  small: '小型滑道',
  medium: '中型干坞',
  capital: '主力巨坞',
};

const HULL_SHORT_ZH = {
  corvette: '护卫舰',
  destroyer: '驱逐舰',
  cruiser: '巡洋舰',
  battleship: '战列舰',
  freighter: '货船',
  mining: '采矿船',
  colony: '殖民船',
  survey: '探测船',
};

function readRegionalBook(view) {
  return view?.regional_shipyards || {};
}

function atrophyPillClass(stage) {
  if (stage === 'hollowed_out' || stage === 'atrophied') return 'v2-pill-danger';
  if (stage === 'rusting') return 'v2-pill-warn';
  return 'v2-pill-good';
}

function renderImperialHealthBannerHtml(rsb) {
  const h = rsb.imperial_health || {};
  const stage = h.atrophy_stage || 'healthy';
  const pillCls = atrophyPillClass(stage);
  const borderCol =
    stage === 'hollowed_out' || stage === 'atrophied'
      ? 'rgba(239,68,68,0.52)'
      : stage === 'rusting'
        ? 'rgba(245,158,11,0.48)'
        : 'rgba(52,211,153,0.34)';

  return `
    <div class="v2-bay-card" data-morph-key="p4b-imperial-health" style="padding:9px 11px;border-color:${borderCol}">
      <div class="v2-between" style="gap:8px;flex-wrap:wrap">
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <strong style="font-size:12.5px;color:#f6e3b4">⚓ 皇家军购分层与主船厂健康度</strong>
          <span class="v2-pill ${pillCls} v2-mono">${escapeHtml(h.atrophy_label_zh || '主干坞鼎盛熟练')}</span>
          <span class="v2-pill v2-pill-gold v2-mono">皇室嫡系偏好 +${fmtBpPct(rsb.imperial_yard_preference_bp)}</span>
        </div>
        <div class="v2-row v2-mono" style="gap:6px;flex-wrap:wrap;font-size:11px">
          <span class="v2-pill">小坞熟练 ${fmtBpPct(h.small_proficiency_bp)}</span>
          <span class="v2-pill">中坞熟练 ${fmtBpPct(h.medium_proficiency_bp)}</span>
          <span class="v2-pill v2-pill-cyan">巨坞熟练 ${fmtBpPct(h.capital_proficiency_bp)}</span>
          <span class="v2-muted">中标 主厂 ${num(h.contracts_won_by_imperial)} / 地方 ${num(h.contracts_won_by_regional)}</span>
        </div>
      </div>
      <div class="v2-muted" style="font-size:11px;margin-top:4px;line-height:1.4">
        ${escapeHtml(h.atrophy_warning_zh || '')}
      </div>
    </div>
  `;
}

function renderTechSharingFoldHtml(rsb, morphPrefix) {
  const ts = rsb.tech_sharing || {};
  const entries = Array.isArray(ts.entries) ? ts.entries : [];

  return `
    <details class="v2-fold" data-morph-key="${escapeHtml(morphPrefix)}-2a-fold" style="margin-top:8px">
      <summary style="font-size:12px">
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <strong>🔬 帝国 2A 技术与认证蓝图共享池</strong>
          <span class="v2-pill v2-pill-cyan v2-mono">全国技术基准 ${fmtBpPct(ts.empire_shared_tech_level_bp)}</span>
          <span class="v2-pill v2-mono">已共享 ${num(ts.unlocked_shared_entries)} / 独占期 ${num(ts.exclusive_window_entries)}</span>
          <span class="v2-pill v2-pill-gold v2-mono">法定分成 ${fmtBpPct(ts.statutory_royalty_bp || 400)}</span>
        </div>
        <span class="v2-fold-chevron"></span>
      </summary>
      <div class="v2-fold-body" style="padding-top:7px">
        <div class="v2-between v2-muted" style="font-size:11px;margin-bottom:6px;flex-wrap:wrap;gap:6px">
          <span>首发独占保护期 ${num(ts.exclusivity_window_days || 450)} 日（15 个月）· 地方月度科研汇聚 +${fmtBpPct(ts.monthly_regional_rd_output_bp)}</span>
          <span class="v2-mono">累计分成：入主船厂 ${fmt(ts.cumulative_royalties_to_imperial_corp, 1)} Cr · 入地方船厂 ${fmt(ts.cumulative_royalties_to_regional_yards, 1)} Cr</span>
        </div>
        ${entries.length === 0 ? `
          <div class="v2-muted" style="font-size:11.5px;padding:4px 0">
            尚无新定型技术或蓝图进入 2A 帝国共享流水线。主船厂定型新代蓝图或地方船厂完成突破后将自动登记。
          </div>
        ` : entries.slice(0, 10).map((e) => `
          <div class="v2-between" data-morph-key="${escapeHtml(morphPrefix)}-shrd-${escapeHtml(e.entry_id)}" style="padding:6px 0;border-bottom:1px dashed rgba(148,163,184,0.16);font-size:11.5px;gap:8px;flex-wrap:wrap">
            <div>
              <strong>${escapeHtml(e.title_zh)}</strong>
              <span class="v2-pill v2-mono" style="margin-left:5px">G${num(e.tech_gen)} · +${fmtBpPct(e.quality_bonus_bp)}</span>
              <div class="v2-muted" style="font-size:10.5px;margin-top:2px">
                研发方：${escapeHtml(e.creator_label_zh)} · ${escapeHtml(e.frontier_label_zh)}${e.diffused_corp_blueprint_id ? ` · 蓝图号 ${escapeHtml(e.diffused_corp_blueprint_id)}` : ''}
              </div>
            </div>
            <div class="v2-row v2-mono" style="gap:5px;flex-wrap:wrap">
              ${e.is_unlocked
                ? `<span class="v2-pill v2-pill-good">已全境共享</span>`
                : `<span class="v2-pill v2-pill-warn">独占保护 剩 ${num(e.days_until_shared)} 日 (D${num(e.shared_unlock_day)})</span>`}
              <span class="v2-pill">授权建造 ${num(e.times_licensed_builds)} 艘 · 分成 ${fmt(e.cumulative_royalties_paid, 1)} Cr</span>
            </div>
          </div>
        `).join('')}
      </div>
    </details>
  `;
}

function renderRfqCompetitionsHtml(rsb, morphPrefix) {
  const comps = Array.isArray(rsb.rfq_competitions) ? rsb.rfq_competitions : [];
  if (comps.length === 0) return '';
  return `
    <div style="margin-top:8px">
      <div class="v2-mono" style="font-size:11px;color:#fcd34d;margin-bottom:4px">
        ⚖ 在招军购竞标评分榜（含皇室嫡系偏好与船台熟练度）
      </div>
      ${comps.map((c) => `
        <div class="v2-bay-card" data-morph-key="${escapeHtml(morphPrefix)}-rfq-comp-${escapeHtml(c.tender_id)}" style="padding:7px 9px;margin-top:4px;font-size:11.5px">
          <div class="v2-between" style="gap:6px;flex-wrap:wrap">
            <strong>${escapeHtml(c.title)} · ${escapeHtml(HULL_SHORT_ZH[c.hull_class] || c.hull_class)} (${escapeHtml(SCALE_SHORT_ZH[c.required_scale] || c.required_scale)})</strong>
            <span class="v2-pill v2-pill-gold v2-mono">${escapeHtml(c.recommended_winner_label_zh)}</span>
          </div>
          <div class="v2-between v2-muted v2-mono" style="font-size:10.5px;margin-top:3px;flex-wrap:wrap;gap:6px">
            <span>主船厂：${c.imperial_unit_price != null ? `${fmt(c.imperial_unit_price, 0)} Cr` : '未报价'} · 熟练 ${fmtBpPct(c.imperial_proficiency_bp)} · 评标分 ${num(c.imperial_award_score_bp)}</span>
            <span>最优地方厂：${c.top_regional_yard_name_zh ? `${escapeHtml(c.top_regional_yard_name_zh)} (${fmt(c.top_regional_unit_price, 0)} Cr · 熟练 ${fmtBpPct(c.top_regional_proficiency_bp)} · 评标分 ${num(c.top_regional_award_score_bp)})` : '无适格船台'}</span>
          </div>
        </div>
      `).join('')}
    </div>
  `;
}

/**
 * Space Lord View: Competing Regional Shipyards, Asymmetric Crown Shutdown Controls,
 * Autonomous Provincial/Noble Fleets, and 2A Empire Tech Sharing Pool.
 */
export function renderLordRegionalShipyardsHtml(view) {
  const rsb = readRegionalBook(view);
  const yards = Array.isArray(rsb.yards) ? rsb.yards : [];
  const forces = Array.isArray(rsb.local_forces) ? rsb.local_forces : [];

  return `
    <div class="v2-card" data-morph-key="lord-regional-shipyards-panel" style="margin-top:12px">
      <div class="v2-between" style="gap:8px;flex-wrap:wrap;margin-bottom:8px">
        <div>
          <strong style="font-size:14px;color:#f6e3b4">🏗 诸侯与总督地方舰船公司 · 皇权查封与 2A 技术共享</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            工业达标的总督辖区与贵族封地将自发募兵组舰、创立地方船厂并参与军购与并行研发。皇权可强制查封流官总督船厂（抬升积怨），但世袭贵族船厂受封建特许状保护。
          </div>
        </div>
        <div class="v2-row v2-mono" style="gap:5px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-cyan">营业地方厂 ${num(rsb.active_regional_yard_count)} 家 (${num(rsb.total_regional_slipway_bays)} 泊位)</span>
          ${num(rsb.shutdown_regional_yard_count) > 0 ? `<span class="v2-pill v2-pill-warn">皇诏查封 ${num(rsb.shutdown_regional_yard_count)} 家</span>` : ''}
        </div>
      </div>

      ${renderImperialHealthBannerHtml(rsb)}
      ${renderRfqCompetitionsHtml(rsb, 'lord')}

      ${yards.length === 0 ? `
        <div class="v2-muted" style="font-size:12px;margin-top:8px;padding:6px 2px">
          当前尚无地方舰船公司成立。当总督辖区或贵族封地建成 ≥5 座城区（或建成星舰合金铸造厂 / 复合超导精密厂）且地方金库充裕时，将自动注资建坞。
        </div>
      ` : `
        <div class="v2-grid-2" style="margin-top:8px;gap:8px">
          ${yards.map((y) => `
            <div class="v2-bay-card" data-morph-key="lord-ryd-${escapeHtml(y.yard_id)}" style="padding:9px 10px;border-color:${y.is_shutdown_by_crown ? 'rgba(245,158,11,0.5)' : 'rgba(148,163,184,0.25)'}">
              <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                <div>
                  <strong style="font-size:12.5px;color:${y.is_shutdown_by_crown ? '#fcd34d' : '#e2e8f0'}">${escapeHtml(y.name_zh)}</strong>
                  <span class="v2-pill" style="margin-left:5px">${escapeHtml(y.sponsor_label_zh)}</span>
                </div>
                ${y.is_shutdown_by_crown
                  ? '<span class="v2-pill v2-pill-warn">皇诏查封停工</span>'
                  : `<span class="v2-pill v2-pill-good">${escapeHtml(SCALE_SHORT_ZH[y.max_yard_scale] || y.max_yard_scale_label_zh)} · ${num(y.slipway_bays)} 泊位</span>`}
              </div>
              <div class="v2-muted" style="font-size:11px;margin-top:3px">
                驻地：<b>${escapeHtml(y.planet_name)}</b> (${escapeHtml(y.planet_id)}) · 专精：${escapeHtml(y.specialization_label_zh)}
              </div>
              <div class="v2-row v2-mono" style="gap:5px;flex-wrap:wrap;margin-top:5px;font-size:10.5px">
                <span class="v2-pill">熟练 小 ${fmtBpPct(y.small_proficiency_bp)} / 中 ${fmtBpPct(y.medium_proficiency_bp)} / 巨 ${fmtBpPct(y.capital_proficiency_bp)}</span>
                <span class="v2-pill">在建 ${num(y.active_job_count)} · 交付 ${num(y.completed_deliveries)}</span>
                <span class="v2-pill v2-pill-cyan">研发突破 ${num(y.innovations_count)} 项</span>
              </div>
              <div class="v2-between" style="margin-top:7px;padding-top:6px;border-top:1px solid rgba(148,163,184,0.14);gap:6px;flex-wrap:wrap">
                <span class="v2-muted v2-mono" style="font-size:10.5px">
                  运营金 ${fmt(y.working_capital, 0)} Cr · 分成收/支 ${fmt(y.royalties_earned, 1)}/${fmt(y.royalties_paid, 1)}
                  ${num(y.shutdown_grievance_bp) > 0 ? ` · <b style="color:#f87171">查封积怨 ${fmtBpPct(y.shutdown_grievance_bp)}</b>` : ''}
                </span>
                ${y.can_lord_toggle_shutdown
                  ? y.is_shutdown_by_crown
                    ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-reg-yard-shutdown-planet="${escapeHtml(y.planet_id)}" data-reg-yard-shutdown="false">🔓 准许启封复工</button>`
                    : `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-reg-yard-shutdown-planet="${escapeHtml(y.planet_id)}" data-reg-yard-shutdown="true">🔒 颁诏强制关停</button>`
                  : `<span class="v2-muted" style="font-size:10.5px" title="${escapeHtml(y.shutdown_block_reason_zh || '')}">🛡 封建特许状保护</span>`}
              </div>
            </div>
          `).join('')}
        </div>
      `}

      ${forces.length > 0 ? `
        <details class="v2-fold" data-morph-key="lord-local-forces-fold" style="margin-top:8px">
          <summary style="font-size:12px">
            <div class="v2-row" style="gap:6px">
              <strong>🛡 总督辖区防卫舰队与贵族封臣舰队编制</strong>
              <span class="v2-pill v2-mono">${forces.length} 支地方武装</span>
            </div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body" style="padding-top:6px">
            ${forces.map((lf) => `
              <div class="v2-between" data-morph-key="lord-lf-${escapeHtml(lf.planet_id)}" style="padding:5px 0;border-bottom:1px dashed rgba(148,163,184,0.14);font-size:11.5px;gap:8px;flex-wrap:wrap">
                <div>
                  <strong>${escapeHtml(lf.fleet_name)}</strong>
                  <span class="v2-muted" style="margin-left:6px">(${escapeHtml(lf.planet_name)} · ${escapeHtml(lf.sponsor_label_zh)})</span>
                </div>
                <div class="v2-row v2-mono" style="gap:6px;flex-wrap:wrap;font-size:11px">
                  <span class="v2-pill">${num(lf.ship_count)} 艘在编</span>
                  <span class="v2-pill">在舰舰员 ${num(lf.embarked_crew_persons)} 人 · 陆战队 ${num(lf.embarked_marine_persons)} 人</span>
                  <span class="v2-muted">本地预备役 ${num(lf.local_trained_reserve_persons)} 人 · 在训 ${num(lf.local_training_persons)} 人</span>
                </div>
              </div>
            `).join('')}
          </div>
        </details>
      ` : ''}

      ${renderTechSharingFoldHtml(rsb, 'lord')}
    </div>
  `;
}

/**
 * Chartered MegaCorp View: Domestic Regional Shipyard Competitors, Tier Proficiency Stratification,
 * Imperial Shipyard Atrophy Warning, and 2A Shared Blueprint/Royalty Ledger.
 */
export function renderCorpRegionalCompetitorsHtml(view) {
  const rsb = readRegionalBook(view);
  const yards = Array.isArray(rsb.yards) ? rsb.yards : [];

  return `
    <div class="v2-card" data-morph-key="corp-regional-competitors-panel" style="margin-top:10px">
      <div class="v2-between" style="gap:8px;flex-wrap:wrap;margin-bottom:8px">
        <div>
          <strong style="font-size:13.5px;color:#7dd3fc">🏭 国内地方船厂竞争态势与 2A 法定技术分成账本</strong>
          <div class="v2-muted" style="font-size:11px;margin-top:2px">
            主船厂研发定型享 15 个月独占窗口，期满扩散后地方船厂造船自动向我司缴纳 4.0% 法定技术分成；反之我司采用地方专精共享蓝图亦须对等支付 4.0% 分成。
          </div>
        </div>
        <span class="v2-pill v2-pill-cyan v2-mono">地方同行 ${num(rsb.active_regional_yard_count)} 家 · ${num(rsb.total_regional_slipway_bays)} 泊位</span>
      </div>

      ${renderImperialHealthBannerHtml(rsb)}
      ${renderRfqCompetitionsHtml(rsb, 'corp')}

      ${yards.length > 0 ? `
        <div style="margin-top:8px">
          ${yards.map((y) => `
            <div class="v2-between" data-morph-key="corp-ryd-${escapeHtml(y.yard_id)}" style="padding:6px 0;border-bottom:1px dashed rgba(148,163,184,0.15);font-size:11.5px;gap:8px;flex-wrap:wrap">
              <div>
                <strong>${escapeHtml(y.name_zh)}</strong>
                <span class="v2-muted" style="margin-left:6px">${escapeHtml(y.planet_name)} · ${escapeHtml(y.specialization_label_zh)}</span>
              </div>
              <div class="v2-row v2-mono" style="gap:5px;flex-wrap:wrap;font-size:11px">
                ${y.is_shutdown_by_crown
                  ? '<span class="v2-pill v2-pill-warn">皇诏停摆</span>'
                  : `<span class="v2-pill">${escapeHtml(SCALE_SHORT_ZH[y.max_yard_scale] || y.max_yard_scale)} · ${num(y.slipway_bays)} 泊位</span>`}
                <span class="v2-pill">熟练 小 ${fmtBpPct(y.small_proficiency_bp)} / 中 ${fmtBpPct(y.medium_proficiency_bp)} / 巨 ${fmtBpPct(y.capital_proficiency_bp)}</span>
                <span class="v2-muted">已交付 ${num(y.completed_deliveries)} 艘</span>
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      ${renderTechSharingFoldHtml(rsb, 'corp')}
    </div>
  `;
}

/**
 * Delegated click handler for `SetGovernorShipyardShutdown` buttons.
 */
export function handleRegionalShipyardsUiClick(btn, _rootEl, sendCmd) {
  if (!btn) return false;
  const planetId = btn.dataset.regYardShutdownPlanet;
  if (planetId) {
    const shutdown = btn.dataset.regYardShutdown === 'true';
    sendCmd?.({
      type: 'set_governor_shipyard_shutdown',
      planet_id: planetId,
      shutdown,
    });
    return true;
  }
  return false;
}
