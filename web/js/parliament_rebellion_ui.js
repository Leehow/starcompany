/**
 * StarCompany Phase 4C · Peace Petitions, Closed-Loop Underground Pacts & 1A Parliamentary Republic UI.
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, vote, grievance, or pricing math in JS.
 *     Every seat tally, grievance basis-point value, 4-pillar closed-loop status, and preference cap
 *     is projected verbatim from Rust `SeatView.regime_and_parliament`.
 *   - Pure declarative HTML rendered through parent chamber `morphHtml` (`data-morph-key`).
 *   - Collapsible `<details class="v2-fold">` for secondary tables to keep vertical scroll compact.
 *   - Authentic StarCompany in-universe terminology only.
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

function renderClosedLoopPillarPill(ok, labelZh, detailZh) {
  const cls = ok ? 'v2-pill v2-pill-good' : 'v2-pill v2-pill-warn';
  const mark = ok ? '✓' : '✗';
  return `<span class="${cls}" title="${escapeHtml(detailZh)}">${mark} ${escapeHtml(labelZh)} (${escapeHtml(detailZh)})</span>`;
}

/**
 * Compact constitutional & naval-procurement regime banner for Chartered Shipyard Corp views.
 * Consumes only public constitutional fields from `view.regime_and_parliament` (zero court intelligence leak).
 */
export function renderCorpRegimeBannerHtml(view) {
  const rp = view?.regime_and_parliament;
  if (!rp || !rp.polity_id) {
    return '';
  }
  const isRepublic = rp.regime === 'parliamentary_republic';
  const bills = Array.isArray(rp.active_bills) ? rp.active_bills : [];
  const openBills = bills.filter((b) => b.status === 'open_for_vote');
  const borderCol = isRepublic ? 'rgba(56,189,248,0.45)' : 'rgba(212,168,79,0.38)';

  return `
    <div class="v2-card" data-morph-key="corp-regime-banner" style="border-color:${borderCol};padding:10px 12px">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px">
        <div class="v2-row" style="gap:8px;flex-wrap:wrap">
          <span class="v2-pill ${isRepublic ? 'v2-pill-cyan' : 'v2-pill-gold'}">
            ${isRepublic ? '🏛 议会共和制' : '👑 封建帝制'} · ${escapeHtml(rp.dynasty_name || rp.polity_name)}
          </span>
          <span class="v2-muted" style="font-size:12px">
            执政首脑：<strong style="color:#e2e8f0">${escapeHtml(rp.ruler_title_zh)}</strong>
          </span>
          ${rp.legitimacy_crisis ? '<span class="v2-pill v2-pill-danger">⚠ 朝野正统性危机</span>' : ''}
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill ${rp.open_procurement_mandate ? 'v2-pill-cyan' : 'v2-pill-gold'} v2-mono">
            ${rp.open_procurement_mandate ? '⚖ 公开公平军购法案生效' : '⚜ 皇室特许优先授标'} · 嫡系溢价上限 ${fmtBp(rp.imperial_yard_preference_cap_bp)}
          </span>
          ${isRepublic ? `<span class="v2-pill v2-mono">联省议会 ${num(rp.total_parliament_seats)} 席${openBills.length > 0 ? ` · 审议中法案 ${openBills.length} 项` : ''}</span>` : ''}
        </div>
      </div>
      ${rp.last_transition_summary_zh ? `
        <div class="v2-muted" style="font-size:11.5px;margin-top:6px">${escapeHtml(rp.last_transition_summary_zh)}</div>
      ` : ''}
    </div>
  `;
}

/**
 * Render Space Lord / Prime Minister Constitutional Regime, Peace Petitions, Detected Closed-Loop
 * Underground Pacts, and Parliamentary Republic Bill & Whip Floor.
 */
export function renderLordParliamentAndPactsHtml(view) {
  const rp = view?.regime_and_parliament;
  if (!rp || !rp.polity_id) {
    return '';
  }

  const isRepublic = rp.regime === 'parliamentary_republic';
  const petitions = Array.isArray(rp.peace_petitions) ? rp.peace_petitions : [];
  const pendingPetitions = petitions.filter((p) => p.status === 'pending');
  const pacts = Array.isArray(rp.visible_underground_pacts) ? rp.visible_underground_pacts : [];
  const grievances = Array.isArray(rp.grievances) ? rp.grievances : [];
  const hotGrievances = grievances.filter((g) => num(g.grievance_bp) >= 2500);
  const bills = Array.isArray(rp.active_bills) ? rp.active_bills : [];
  const planetSeats = Array.isArray(rp.planet_seats) ? rp.planet_seats : [];
  const blocs = Array.isArray(rp.industrial_blocs) ? rp.industrial_blocs : [];
  const mandates = Array.isArray(rp.active_mandate_tags) ? rp.active_mandate_tags : [];
  const rivalPolities = (Array.isArray(view?.polities) ? view.polities : []).filter(
    (p) => p.id !== rp.polity_id && !p.defeated
  );

  return `
    <div class="v2-card" data-morph-key="lord-regime-parliament-panel" style="border-color:${isRepublic ? 'rgba(56,189,248,0.48)' : 'rgba(212,168,79,0.42)'}">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
        <div>
          <strong style="font-size:15.5px;color:${isRepublic ? '#7dd3fc' : '#f6e3b4'}">
            ${isRepublic ? '🏛 联省议会内阁厅 · 议会共和制（1A 无缝执政）' : '⚜ 帝国宪制与密奏监察司 · 封建帝制'}
          </strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            当前执政名号：<strong style="color:#f8fafc">${escapeHtml(rp.dynasty_name)} · ${escapeHtml(rp.ruler_title_zh)}</strong>
            · 海军军购嫡系偏好上限 <span class="v2-mono">${fmtBp(rp.imperial_yard_preference_cap_bp)}</span>
            ${rp.open_procurement_mandate ? '（公开公平竞标法案生效）' : '（皇室特许庇护生效）'}
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill ${isRepublic ? 'v2-pill-cyan' : 'v2-pill-gold'}">${escapeHtml(rp.regime_label_zh)}</span>
          ${rp.legitimacy_crisis ? '<span class="v2-pill v2-pill-danger">⚠ 朝野正统性危机</span>' : '<span class="v2-pill v2-pill-good">正统稳固</span>'}
          ${pendingPetitions.length > 0 ? `<span class="v2-pill v2-pill-danger">📜 待批《停战请愿书》 ${pendingPetitions.length}</span>` : ''}
          ${pacts.length > 0 ? `<span class="v2-pill v2-pill-danger">🕵 已破获地下同盟 ${pacts.length}</span>` : ''}
        </div>
      </div>

      ${rp.last_transition_summary_zh ? `
        <div style="padding:7px 10px;margin-bottom:8px;border-radius:7px;background:rgba(56,189,248,0.09);border:1px solid rgba(56,189,248,0.28);font-size:12px">
          ${escapeHtml(rp.last_transition_summary_zh)}
        </div>
      ` : ''}

      ${pendingPetitions.length > 0 ? `
        <div class="v2-col" style="gap:8px;margin-bottom:10px">
          ${pendingPetitions.map((pt) => {
            const sigNames = [...(pt.signatory_house_names || []), ...(pt.signatory_planet_names || [])].slice(0, 6);
            return `
              <div style="padding:10px 12px;border-radius:8px;background:rgba(239,68,68,0.10);border:1px solid rgba(239,68,68,0.42)">
                <div class="v2-between" style="flex-wrap:wrap;gap:8px">
                  <div>
                    <strong style="color:#fca5a5">📜 联名《停战请愿书》 (${escapeHtml(pt.petition_id)}) · 对「${escapeHtml(pt.war_target_name)}」战事</strong>
                    <div class="v2-muted" style="font-size:11.5px;margin-top:3px">
                      全国支持度快照 <span class="v2-mono">${fmtBp(pt.support_bp_snapshot)}</span>
                      · 地方峰值厌战 <span class="v2-mono">${fmtBp(pt.max_planet_fatigue_bp)}</span>
                      · 限第 <span class="v2-mono">${num(pt.expires_day)}</span> 日前批复（联署：${escapeHtml(sigNames.join('、') || '多省封臣总督')}）
                    </div>
                  </div>
                  <div class="v2-row" style="gap:6px">
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-p4c-petition-id="${escapeHtml(pt.petition_id)}" data-p4c-petition-accept="true">
                      🕊 准奏停战 (-12% 不满)
                    </button>
                    <button type="button" class="v2-btn v2-btn-sm" style="border-color:rgba(239,68,68,0.55);color:#fca5a5" data-p4c-petition-id="${escapeHtml(pt.petition_id)}" data-p4c-petition-accept="false">
                      ⚔ 强行驳回 (+24% 怨愤/危机)
                    </button>
                  </div>
                </div>
              </div>
            `;
          }).join('')}
        </div>
      ` : ''}

      ${pacts.length > 0 ? `
        <div class="v2-col" style="gap:8px;margin-bottom:10px">
          ${pacts.map((pc) => {
            const cl = pc.closed_loop_checklist || {};
            const missing = Array.isArray(cl.missing_pillars_zh) ? cl.missing_pillars_zh : [];
            return `
              <div style="padding:10px 12px;border-radius:8px;background:rgba(245,158,11,0.09);border:1px solid rgba(245,158,11,0.40)">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
                  <div>
                    <strong style="color:#fcd34d">🕵 密探破获地下同盟 · ${escapeHtml(pc.pact_id)}</strong>
                    <span class="v2-pill v2-pill-danger" style="margin-left:6px">${escapeHtml(pc.goal_label_zh)}</span>
                    <span class="v2-pill v2-pill-gold">${escapeHtml(pc.stage_label_zh)}</span>
                  </div>
                  <span class="v2-muted" style="font-size:11.5px">
                    盟主：${escapeHtml(pc.leader_label_zh)} (${escapeHtml(pc.leader_id)}) · 串联行星：${escapeHtml((pc.member_planet_names || []).join('、'))}
                  </span>
                </div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                  ${renderClosedLoopPillarPill(Boolean(cl.has_raw_subsistence), '① 基础生计原材', `矿${num(cl.mining_units)}/能${num(cl.energy_units)}/粮${num(cl.agri_units)}`)}
                  ${renderClosedLoopPillarPill(Boolean(cl.has_refined_industry), '② 合金与精密精炼', `合金${num(cl.alloy_units)}/高科${num(cl.precision_units)}`)}
                  ${renderClosedLoopPillarPill(Boolean(cl.has_shipbuilding_capacity), '③ 地方在运船坞', `${num(cl.active_shipyards)} 座`)}
                  ${renderClosedLoopPillarPill(Boolean(cl.has_armed_forces), '④ 已训兵员与战舰', `兵员${num(cl.trained_personnel)}/舰${num(cl.combat_ships)}`)}
                </div>
                ${missing.length > 0 ? `
                  <div class="v2-muted" style="font-size:11px;margin-top:5px">尚未闭环缺口：${escapeHtml(missing.join('；'))}（未满四维闭环前绝不盲目举事）</div>
                ` : `
                  <div style="font-size:11.5px;color:#fca5a5;margin-top:5px">⚠ 四维战时生产闭环已齐备，随时可能举兵发难！</div>
                `}
              </div>
            `;
          }).join('')}
        </div>
      ` : ''}

      ${isRepublic ? `
        <div style="padding:10px 12px;border-radius:8px;background:rgba(15,23,42,0.55);border:1px solid rgba(56,189,248,0.30);margin-bottom:8px">
          <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
            <div class="v2-row" style="gap:8px;flex-wrap:wrap">
              <strong style="color:#7dd3fc">🗳 联省议会法案提案与党鞭拉票大厅</strong>
              <span class="v2-pill v2-pill-cyan v2-mono">总议席 ${num(rp.total_parliament_seats)} · 法定过半 ${num(rp.majority_parliament_seats)}</span>
              ${mandates.map((m) => `<span class="v2-pill v2-pill-good v2-mono">已生效授权: ${escapeHtml(m)}</span>`).join('')}
            </div>
          </div>

          <form class="v2-row" data-p4c-propose-bill-form="1" style="gap:6px;flex-wrap:wrap;margin-bottom:8px">
            <select class="v2-select" name="bill_kind" style="min-width:170px">
              <option value="declare_war">⚔ 《交战授权法案》 (declare_war)</option>
              <option value="tax_reform">💰 《联邦财政加税授权法案》 (tax_reform)</option>
              <option value="emergency_defense_budget">🛡 《紧急国防战债扩容法案》 (emergency_defense_budget)</option>
              <option value="shipyard_regulation">⚓ 《战略军工定向授标豁免法案》 (shipyard_regulation)</option>
            </select>
            <select class="v2-select" name="target_id" style="min-width:130px" title="宣战目标政权（仅交战授权法案需要）">
              <option value="">目标政权（宣战必填）</option>
              ${rivalPolities.map((p) => `<option value="${escapeHtml(p.id)}">${escapeHtml(p.name)} (${escapeHtml(p.id)})</option>`).join('')}
            </select>
            <input class="v2-input v2-mono" name="param_bp" type="number" min="250" max="5000" step="50" value="2500" style="width:92px" title="授权税率或偏好上限(bp)">
            <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">📜 提交议会表决</button>
          </form>

          ${bills.length > 0 ? `
            <div class="v2-col" style="gap:7px">
              ${bills.map((b) => {
                const isOpen = b.status === 'open_for_vote';
                const pillCls = b.status === 'passed' ? 'v2-pill-good' : isOpen ? 'v2-pill-gold' : 'v2-pill-danger';
                return `
                  <div style="padding:8px 10px;border-radius:7px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
                    <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                      <div>
                        <strong>${escapeHtml(b.title_zh)}</strong>
                        <span class="v2-mono v2-muted" style="font-size:11px;margin-left:5px">(${escapeHtml(b.bill_id)})</span>
                        <span class="v2-pill ${pillCls}" style="margin-left:6px">${escapeHtml(b.status_label_zh)}</span>
                      </div>
                      <div class="v2-row v2-mono" style="gap:6px;font-size:12px">
                        <span class="v2-pill v2-pill-good">赞成 ${num(b.yea_seats)}</span>
                        <span class="v2-pill v2-pill-danger">反对 ${num(b.nay_seats)}</span>
                        <span class="v2-pill v2-pill-gold">摇摆 ${num(b.undecided_seats)}</span>
                        <span class="v2-muted">过半需 ${num(b.majority_seats)}/${num(b.total_seats)} · 已拨基建 ${fmt(b.grants_disbursed, 0)} Cr</span>
                      </div>
                    </div>
                    ${isOpen ? `
                      <form class="v2-row" data-p4c-whip-bill-form="${escapeHtml(b.bill_id)}" style="gap:6px;flex-wrap:wrap;margin-top:7px">
                        <select class="v2-select" name="tactic" style="min-width:155px">
                          <option value="infra_grant">🏗 地方基建专项拨款</option>
                          <option value="fiscal_concession">🏛 省库财政留存让利</option>
                          <option value="defense_pork">🛡 省防军工配套补贴</option>
                        </select>
                        <input class="v2-input v2-mono" name="grant_amount" type="number" min="50" max="50000" step="50" value="600" style="width:95px" title="实拨地方省库信用币">
                        <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">🤝 拨款游说摇摆议员</button>
                      </form>
                    ` : ''}
                  </div>
                `;
              }).join('')}
            </div>
          ` : ''}
        </div>
      ` : ''}

      <details class="v2-fold" data-fold-key="p4c_grievance_and_seats">
        <summary>
          <div class="v2-row" style="gap:8px;flex-wrap:wrap">
            <strong>📊 封臣/总督不满度台账与${isRepublic ? '议席党团分布' : '审计侦破提示'}</strong>
            <span class="v2-pill ${hotGrievances.length > 0 ? 'v2-pill-warn' : 'v2-pill-good'}">高不满主体 ${hotGrievances.length}/${grievances.length}</span>
            ${isRepublic ? `<span class="v2-pill v2-pill-cyan">行星代表团 ${planetSeats.length} · 产业党团 ${blocs.length}</span>` : ''}
          </div>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          ${grievances.length > 0 ? `
            <div class="v2-grid-2" style="margin-bottom:${isRepublic ? '10px' : '0'}">
              ${grievances.map((g) => {
                const high = num(g.grievance_bp) >= 5200;
                const warn = num(g.grievance_bp) >= 2500;
                const cls = high ? 'v2-pill-danger' : warn ? 'v2-pill-gold' : 'v2-pill-good';
                const drivers = Array.isArray(g.drivers_zh) && g.drivers_zh.length > 0
                  ? g.drivers_zh.join(' · ')
                  : '税赋与特权平稳';
                return `
                  <div class="v2-between" style="padding:7px 10px;border-radius:7px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border);gap:8px">
                    <div>
                      <strong>${escapeHtml(g.subject_name)}</strong>
                      <span class="v2-muted" style="font-size:11.5px"> · ${escapeHtml(g.planet_name)} (${escapeHtml(g.planet_id)})</span>
                      ${g.shipyard_shutdown ? '<span class="v2-pill v2-pill-danger" style="margin-left:4px">船厂已查封</span>' : ''}
                      <div class="v2-muted" style="font-size:11px;margin-top:2px">${escapeHtml(drivers)}</div>
                    </div>
                    <div class="v2-row" style="gap:6px">
                      <span class="v2-pill ${cls} v2-mono">不满 ${fmtBp(g.grievance_bp)}</span>
                      <button type="button" class="v2-btn v2-btn-sm" data-p4c-audit-planet="${escapeHtml(g.planet_id)}" title="派遣钦差/密探核查该星是否暗结地下同盟 (160 Cr)">
                        🕵 密查同盟
                      </button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          ` : '<div class="v2-muted" style="font-size:12px">当前暂无封臣或总督不满记录（直辖母星无分离倾向）。</div>'}

          ${isRepublic ? `
            <div class="v2-row" style="gap:6px;flex-wrap:wrap">
              ${planetSeats.map((ps) => `
                <span class="v2-pill v2-mono">${escapeHtml(ps.planet_name)}: ${num(ps.seats)} 席 (厌战 ${fmtBp(ps.fatigue_bp)})</span>
              `).join('')}
              ${blocs.map((bl) => `
                <span class="v2-pill v2-pill-cyan v2-mono">${escapeHtml(bl.name_zh)}: ${num(bl.seats)} 席</span>
              `).join('')}
            </div>
          ` : ''}
        </div>
      </details>
    </div>
  `;
}

/**
 * Delegated click handler for PeacePetition responses and 1-click counter-espionage planet audits.
 */
export function handleParliamentRebellionUiClick(btn, _rootEl, sendCmd) {
  if (!btn || !sendCmd) {
    return false;
  }

  const petBtn = btn.closest?.('[data-p4c-petition-id]');
  if (petBtn) {
    const petitionId = petBtn.dataset.p4cPetitionId;
    const accept = petBtn.dataset.p4cPetitionAccept === 'true';
    sendCmd({
      type: 'respond_peace_petition',
      petition_id: petitionId,
      accept,
    });
    return true;
  }

  const auditBtn = btn.closest?.('[data-p4c-audit-planet]');
  if (auditBtn) {
    const planetId = auditBtn.dataset.p4cAuditPlanet;
    sendCmd({
      type: 'audit_planet',
      planet_id: planetId,
      budget: 160,
    });
    return true;
  }

  return false;
}

/**
 * Delegated form submit handler for Parliamentary Bill proposals and Whip infrastructure grants.
 */
export function handleParliamentRebellionUiSubmit(form, sendCmd) {
  if (!form || !sendCmd) {
    return false;
  }

  if (form.dataset?.p4cProposeBillForm) {
    const fd = new FormData(form);
    const billKind = String(fd.get('bill_kind') || 'declare_war').trim();
    const rawTarget = String(fd.get('target_id') || '').trim();
    const rawParam = num(fd.get('param_bp'), 0);
    sendCmd({
      type: 'propose_parliament_bill',
      bill_kind: billKind,
      target_id: rawTarget ? rawTarget : null,
      param_bp: rawParam > 0 ? Math.round(rawParam) : null,
    });
    return true;
  }

  if (form.dataset?.p4cWhipBillForm) {
    const fd = new FormData(form);
    const billId = String(form.dataset.p4cWhipBillForm).trim();
    const tactic = String(fd.get('tactic') || 'infra_grant').trim();
    const grantAmount = Math.max(10, num(fd.get('grant_amount'), 600));
    sendCmd({
      type: 'whip_parliament_vote',
      bill_id: billId,
      tactic,
      grant_amount: grantAmount,
    });
    return true;
  }

  return false;
}
