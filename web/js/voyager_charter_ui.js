/**
 * StarCompany Phase 2 · Chartered Voyager Houses & Neutral Armed NomadGuild UI Module.
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, fee, COGS, tribute, or valuation math in JS.
 *     Every metric, inverse charter fee schedule, IAS-2 cargo lot, and commission tranche
 *     is projected verbatim from Rust `SeatView.governance.voyager_book`.
 *   - Pure declarative HTML rendered through parent chamber `morphHtml` (`data-morph-key`).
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

const DUE_BP_LABELS = {
  1500: '15.0% 净利贡率',
  2000: '20.0% 净利贡率',
  2500: '25.0% 净利贡率',
  3000: '30.0% 净利贡率',
  3500: '35.0% 净利贡率',
  4500: '45.0% 净利贡率',
  5500: '55.0% 净利贡率',
};

const STAGE_PILL_CLS = {
  eligible: '',
  petitioned: 'v2-pill-gold',
  approved: 'v2-pill-cyan',
  liquidating: 'v2-pill-warn',
  shipbuilding: 'v2-pill-cyan',
  embarking: 'v2-pill-gold',
  operating: 'v2-pill-good',
  distressed: 'v2-pill-danger',
  dissolved: 'v2-pill-danger',
};

const RES_LABEL_ZH = {
  rare_gas: '星云稀有气',
  luxury_goods: '皇家奢侈品',
  superconductors: '高温超导材',
  alloys: '星舰特种合金',
  composites: '纳米复合材',
  armor_plate: '重型装甲板',
  consumer_goods: '民生消费品',
  crystal: '高能晶簇',
};

function renderDueBpOptionsHtml(schedule, defaultBp) {
  const entries = Object.entries(schedule || {});
  if (entries.length === 0) {
    return `<option value="2500">25.0% 净利贡率 · 标准皇状</option>`;
  }
  return entries
    .map(([bpStr, feeVal]) => {
      const bp = Number(bpStr);
      const lbl = DUE_BP_LABELS[bp] || `${bp} bp`;
      const sel = bp === num(defaultBp, 2500) ? 'selected' : '';
      return `<option value="${escapeHtml(bpStr)}" ${sel}>${escapeHtml(lbl)} → 立收星海皇状特许金 ${fmt(feeVal, 1)} Cr</option>`;
    })
    .join('');
}

function renderCargoLotsStripHtml(lots) {
  if (!Array.isArray(lots) || lots.length === 0) {
    return '<span class="v2-muted">空仓寻访低价特产中</span>';
  }
  return lots
    .map((l) => {
      const rname = RES_LABEL_ZH[l.resource_id] || l.resource_id;
      return `<span class="v2-pill v2-mono">${escapeHtml(rname)} ${fmt(l.qty, 1)} (均价 ${fmt(l.avg_unit_cost, 2)} · 账面 ${fmt(l.total_cost_basis, 1)})</span>`;
    })
    .join(' ');
}

function renderVoyagerRdAndUpgradeStripHtml(ch, role, licensedIdsSet) {
  const gen = Math.max(1, num(ch.voyager_tech_gen, 1));
  const rdPts = num(ch.voyager_rd_points, 0);
  const rdReq = Math.max(1, num(ch.voyager_rd_threshold, 100));
  const rdPct = Math.max(0, Math.min(100, Math.round((rdPts / rdReq) * 100)));
  const blocksUp = num(ch.self_upgraded_blocks, 0);
  const blkNum = Math.max(1, num(ch.flagship_block_number, 1));
  const cellCnt = num(ch.flagship_cell_count, 0);
  const isTitan = ch.flagship_chassis === 'titan' || cellCnt >= 16;
  const patents = Array.isArray(ch.published_patent_ids) ? ch.published_patent_ids : [];
  const customBps = Array.isArray(ch.custom_variant_blueprints) ? ch.custom_variant_blueprints : [];
  const pendingComps = Object.entries(ch.pending_upgrade_components || {});

  if (!ch.flagship_name && gen <= 1 && rdPts === 0 && blocksUp === 0 && patents.length === 0) {
    return '';
  }

  return `
    <div style="margin-top:6px;padding:6px 8px;border-radius:6px;background:rgba(15,23,42,0.55);border:1px solid rgba(192,132,252,0.28)">
      <div class="v2-between" style="flex-wrap:wrap;gap:6px;font-size:11px">
        <div class="v2-row v2-mono" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-cyan">🧬 世家实证代际 Gen.${gen}</span>
          <span class="v2-pill ${blocksUp > 0 ? 'v2-pill-good' : ''}">Block ${blkNum} (自研进坞迭代 +${blocksUp})</span>
          ${cellCnt > 0 ? `<span class="v2-pill">${cellCnt}格${isTitan ? '泰坦方舟' : '大型巨轮'} (3A船壳格数恒定)</span>` : ''}
          ${ch.active_titan_commission_id ? `<span class="v2-pill v2-pill-gold">🏗 已发布16格泰坦整舰大单 ${escapeHtml(ch.active_titan_commission_id)}</span>` : ''}
        </div>
        <span class="v2-mono" style="color:#d8b4fe">深空研发积累 <b>${rdPts}</b> / ${rdReq} (${rdPct}%)</span>
      </div>
      <div class="v2-bar" style="height:5px;margin-top:4px">
        <div class="v2-bar-fill" style="width:${rdPct}%;background:#c084fc"></div>
      </div>
      ${ch.pending_upgrade_title_zh ? `
        <div class="v2-mono" style="font-size:10.8px;color:#e9d5ff;margin-top:4px">
          🔬 待进坞改装方案：<b>${escapeHtml(ch.pending_upgrade_title_zh)}</b>
          ${pendingComps.length > 0 ? ` · 随舰自造备件需求 ${pendingComps.map(([k, q]) => `${escapeHtml(k)}×${num(q, 0)}`).join(' + ')}` : ''}
        </div>
      ` : ''}
      ${customBps.length > 0 ? `
        <div class="v2-muted v2-mono" style="font-size:10.5px;margin-top:3px">
          自研特化型号：${customBps.slice(-3).map((b) => escapeHtml(b)).join(' · ')}
        </div>
      ` : ''}
      ${patents.length > 0 ? `
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-top:5px;align-items:center">
          <span class="v2-mono" style="font-size:10.8px;color:#fde68a">📜 世家挂牌深空专利：</span>
          ${patents.map((pid) => {
            const alreadyLicensed = licensedIdsSet && (licensedIdsSet.has(pid) || licensedIdsSet.has(`voyager:${ch.house_id}`));
            if (role === 'corp') {
              return alreadyLicensed
                ? `<span class="v2-pill v2-pill-good v2-mono">${escapeHtml(pid)} · 本厂已签约</span>`
                : `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-license-voyager-patent="${escapeHtml(pid)}">📜 签约引进世家深空专利 (${escapeHtml(pid)})</button>`;
            }
            return `<span class="v2-pill v2-pill-gold v2-mono">${escapeHtml(pid)}</span>`;
          }).join('')}
        </div>
      ` : ''}
    </div>
  `;
}

/**
 * Render Space Lord Court Panel: Chartered Voyager Houses (`特许远洋行商世家 / 星海行商皇状`) & Nomad Guild Traffic.
 */
export function renderLordVoyagerChartersHtml(view) {
  const vb = view?.governance?.voyager_book || {};
  const charters = Array.isArray(vb.charters) ? vb.charters : [];
  const candidates = Array.isArray(vb.eligible_candidates) ? vb.eligible_candidates : [];
  const nomads = Array.isArray(vb.nomad_guilds) ? vb.nomad_guilds : [];
  const schedule = vb.charter_fee_schedule || {};
  const petitions = charters.filter((c) => c.stage_kind === 'petitioned');
  const activeCharters = charters.filter((c) => c.stage_kind !== 'petitioned' && c.stage_kind !== 'eligible');
  const readyCandidates = candidates.filter((c) => c.ready_to_grant);

  return `
    <div class="v2-card" data-morph-key="lord-voyager-charter-panel" style="border-color:rgba(56,189,248,0.38)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
        <div>
          <strong style="font-size:15px;color:#7dd3fc">⚓ 特许远洋行商世家 ·《星海行商皇状》与星海自由游商船团</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            与世袭星球封地严格互斥：未受封显贵向皇室实缴反向挂钩的「星海皇状特许金」，渐进变卖首都资产向特许船厂定制远洋特许巨轮，自负盈亏跨星系套利并按带亏损结转净利上缴皇室贡税。
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill ${vb.capital_ark_unlocked ? 'v2-pill-good' : 'v2-pill-warn'} v2-mono">
            重坞泊位 空闲 ${num(vb.capital_berths_free)}/${num(vb.capital_berths_total)} · 巨轮估价 ~${fmt(vb.estimated_capital_ark_price, 0)} Cr
          </span>
          ${petitions.length > 0 ? `<span class="v2-pill v2-pill-gold">待御批请愿 ${petitions.length} 份</span>` : ''}
        </div>
      </div>

      ${petitions.length > 0 ? `
        <div class="v2-col" style="gap:8px;margin-bottom:10px">
          ${petitions.map((p) => `
            <div class="v2-bay-card" data-morph-key="lord-voyager-pet-${escapeHtml(p.house_id)}" style="border-color:rgba(251,191,36,0.55);background:rgba(30,41,59,0.65)">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                <div>
                  <strong style="font-size:14px;color:#fde68a">📜 ${escapeHtml(p.house_name)}</strong>
                  <span class="v2-pill v2-pill-gold" style="margin-left:6px">${escapeHtml(p.stage_label)}</span>
                </div>
                <span class="v2-mono" style="font-size:12px">
                  氏族现金 <b>${fmt(p.cash, 1)} Cr</b>
                </span>
              </div>
              <div class="v2-muted" style="font-size:11.5px;margin-top:4px">${escapeHtml(p.last_status_note)}</div>
              <div class="v2-row" style="gap:8px;margin-top:8px;flex-wrap:wrap">
                <select class="v2-select" data-voyager-due-select="${escapeHtml(p.house_id)}" style="flex:1;min-width:240px">
                  ${renderDueBpOptionsHtml(schedule, p.voyage_due_bp || 2500)}
                </select>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-review-voyage-charter="${escapeHtml(p.house_id)}" data-approve="false">驳回留京</button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-review-voyage-charter="${escapeHtml(p.house_id)}" data-approve="true">👑 颁授星海行商皇状并收特许金</button>
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      ${readyCandidates.length > 0 ? `
        <div class="v2-col" style="gap:6px;margin-bottom:10px">
          ${readyCandidates.map((c) => `
            <div class="v2-bay-card" data-morph-key="lord-voyager-cand-${escapeHtml(c.house_id)}">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                <div>
                  <strong>${escapeHtml(c.house_name)}</strong>
                  <span class="v2-pill v2-pill-cyan" style="margin-left:6px">财力达标可主动赐状</span>
                </div>
                <span class="v2-mono" style="font-size:11.5px">
                  现金 ${fmt(c.cash, 0)} + 可变现 ${fmt(c.liquidatable_proceeds, 0)} = <b class="v2-good">${fmt(c.total_liquidatable, 0)} Cr</b>
                </span>
              </div>
              <div class="v2-row" style="gap:8px;margin-top:6px;flex-wrap:wrap">
                <select class="v2-select" data-voyager-due-select="${escapeHtml(c.house_id)}" style="flex:1;min-width:240px">
                  ${renderDueBpOptionsHtml(schedule, 2500)}
                </select>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-review-voyage-charter="${escapeHtml(c.house_id)}" data-approve="true">⚓ 特旨颁授星海行商皇状</button>
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      ${activeCharters.length === 0 && petitions.length === 0 ? `
        <div class="v2-empty">当前尚无启航的特许远洋行商世家。待首都未受封氏族积累足够净值且特许船厂解锁大型船壳后，将自动呈递《星海行商皇状》请愿。</div>
      ` : activeCharters.length > 0 ? `
        <div class="v2-col" style="gap:8px">
          ${activeCharters.map((ch) => {
            const cls = STAGE_PILL_CLS[ch.stage_kind] || '';
            const dueLbl = ch.voyage_due_bp != null ? (DUE_BP_LABELS[ch.voyage_due_bp] || `${ch.voyage_due_bp} bp`) : '-';
            return `
              <div class="v2-bay-card" data-morph-key="lord-voyager-active-${escapeHtml(ch.house_id)}">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                  <div>
                    <strong style="color:#f6e3b4">${escapeHtml(ch.house_name)}</strong>
                    <span class="v2-pill ${cls}" style="margin-left:6px">${escapeHtml(ch.stage_label)}</span>
                    <span class="v2-pill" style="margin-left:4px">${escapeHtml(dueLbl)}</span>
                  </div>
                  <span class="v2-mono" style="font-size:11.5px">
                    已缴特许金 <b class="v2-gold">${fmt(ch.charter_fee_paid, 1)}</b>
                    · 累计贡税 <b class="v2-good">${fmt(ch.cumulative_tribute_paid, 1)} Cr</b>
                    ${ch.cash != null ? ` · 现金 <b>${fmt(ch.cash, 1)}</b>` : ''}
                  </span>
                </div>
                ${ch.flagship_name ? `
                  <div class="v2-between v2-mono" style="font-size:11.5px;margin-top:5px;color:#cbd5e1;flex-wrap:wrap;gap:8px">
                    <span>🚢 旗舰：<b>${escapeHtml(ch.flagship_name)}</b> · 随舰 <b>${num(ch.embarked_persons)}</b> 人 · 装修升级 ${num(ch.fitout_upgrades_count)} 次</span>
                    <span>航线：${escapeHtml(ch.current_system_name || '-')} → <b>${escapeHtml(ch.dest_system_name || '-')}</b> (${num(ch.travel_days_left)}d)</span>
                  </div>
                ` : ch.build_job_or_ship_id ? `
                  <div class="v2-mono" style="font-size:11.5px;margin-top:5px;color:#93c5fd">
                    🏗 造舰单号：<b>${escapeHtml(ch.build_job_or_ship_id)}</b> · 合同价 ${fmt(ch.contracted_price, 1)} Cr
                    ${ch.build_progress_pct != null ? ` · 船台进度 <b>${num(ch.build_progress_pct)}%</b>` : ' · 待特许船厂排产接单'}
                  </div>
                ` : ''}
                ${(ch.stage_kind === 'operating' || ch.stage_kind === 'distressed') ? `
                  <div class="v2-between" style="font-size:11px;margin-top:5px;flex-wrap:wrap;gap:6px">
                    <div>${renderCargoLotsStripHtml(ch.cargo_lots)}</div>
                    <span class="v2-mono v2-muted">
                      上月净利 <b>${fmt(ch.last_month_net_profit, 1)}</b> · 抵亏结转 <b>${fmt(ch.loss_carry, 1)}</b> · 实缴贡税 <b class="v2-good">${fmt(ch.last_month_tribute_paid, 1)}</b>
                      ${num(ch.tax_arrears) > 0 ? ` · <span class="v2-danger">欠贡 ${fmt(ch.tax_arrears, 1)}</span>` : ''}
                    </span>
                  </div>
                ` : ''}
                ${renderVoyagerRdAndUpgradeStripHtml(ch, 'lord', null)}
                <div class="v2-muted" style="font-size:11px;margin-top:4px">${escapeHtml(ch.last_status_note)}</div>
              </div>
            `;
          }).join('')}
        </div>
      ` : ''}

      <details class="v2-fold" data-fold-key="lord_nomad_guilds" style="margin-top:10px">
        <summary>
          <div class="v2-row">
            <strong>🌌 过境星海自由游商船团动态</strong>
            <span class="v2-pill v2-pill-cyan">${nomads.length} 支中立武装大船团</span>
          </div>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          <div class="v2-grid-2">
            ${nomads.map((g) => `
              <div class="v2-bay-card" data-morph-key="lord-nomad-${escapeHtml(g.guild_id)}">
                <div class="v2-between">
                  <strong>${escapeHtml(g.name)}</strong>
                  <span class="v2-pill v2-mono">${num(g.ship_count)} 艘巨轮 · ${num(g.embarked_persons)} 人</span>
                </div>
                <div class="v2-mono v2-muted" style="font-size:11px;margin-top:3px">
                  旗舰 ${escapeHtml(g.flagship_name)} · ${escapeHtml(g.current_system_name)} → ${escapeHtml(g.dest_system_name)} (${num(g.travel_days_left)}d)
                </div>
                <div class="v2-mono" style="font-size:11px;margin-top:3px">
                  船团资本 <b>${fmt(g.cash, 0)} Cr</b> · 累计向各国缴关税/港务税 <b class="v2-good">${fmt(g.cumulative_tariffs_and_dues_paid, 1)} Cr</b>
                </div>
              </div>
            `).join('')}
          </div>
        </div>
      </details>
    </div>
  `;
}

/**
 * Render Chartered MegaCorp Orders Panel: Voyager House & Neutral NomadGuild Capital Ark Commissions.
 */
export function renderCorpVoyagerCommissionsHtml(view) {
  const vb = view?.governance?.voyager_book || {};
  const commissions = Array.isArray(vb.open_commissions) ? vb.open_commissions : [];
  const nomads = Array.isArray(vb.nomad_guilds) ? vb.nomad_guilds : [];
  const charters = Array.isArray(vb.charters) ? vb.charters : [];
  const bps = Array.isArray(view?.corp?.blueprints)
    ? view.corp.blueprints.filter((b) => b.valid !== false && b.hull_class === 'battleship')
    : [];
  const licensedIdsSet = new Set(
    (Array.isArray(view?.patent_ecosystem?.corp_vendor_licenses)
      ? view.patent_ecosystem.corp_vendor_licenses
      : []
    )
      .filter((l) => l && l.active)
      .map((l) => String(l.vendor_id)),
  );
  const activeVoyagers = charters.filter(
    (c) => c.stage_kind !== 'eligible' && c.stage_kind !== 'petitioned',
  );
  const freeBerths = num(vb.capital_berths_free, 0);
  const totalBerths = num(vb.capital_berths_total, 0);

  return `
    <div class="v2-card" data-morph-key="corp-voyager-commissions-panel" style="border-color:rgba(56,189,248,0.42)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
        <div>
          <strong style="font-size:15px;color:#7dd3fc">🚢 远洋特许巨轮 & 星海自由游商船团高毛利定制大单 (${commissions.length} 份)</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            特许远洋行商世家变产后与星海自由游商船团攒满 8,500 Cr 后将在此发布高溢价「远洋特许巨轮」大单（签约立收 75% 首付备料入坞，完工交舰自动释放 25% 托管尾款）。
          </div>
        </div>
        <span class="v2-pill ${freeBerths > 0 ? 'v2-pill-good' : 'v2-pill-warn'} v2-mono">
          大型主力船坞空闲泊位 ${freeBerths}/${totalBerths}
        </span>
      </div>

      ${commissions.length === 0 ? `
        <div class="v2-empty">当前暂无待接的远洋特许巨轮或游商方舟悬赏单。下方可实时追踪各游商船团资本积累进度与行商世家动态！</div>
      ` : `
        <div class="v2-col" style="gap:8px;margin-bottom:10px">
          ${commissions.map((c) => {
            const isNomad = c.client_kind === 'nomad_guild';
            return `
              <div class="v2-bay-card" data-morph-key="corp-vcomm-${escapeHtml(c.commission_id)}" style="border-color:rgba(52,211,153,0.48)">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                  <div>
                    <strong style="color:#fde68a">${escapeHtml(c.title_zh)}</strong>
                    <span class="v2-pill ${isNomad ? 'v2-pill-cyan' : 'v2-pill-gold'}" style="margin-left:6px">
                      ${isNomad ? '🌌 星海自由游商团' : '👑 特许远洋行商世家'}
                    </span>
                  </div>
                  <span class="v2-mono" style="font-size:12.5px">
                    总报价 <b class="v2-good">${fmt(c.offered_price, 1)} Cr</b>
                    <span class="v2-muted" style="font-size:11px">(首付 ${fmt(c.advance_tranche, 1)} + 尾款托管 ${fmt(c.delivery_retention, 1)} · 剩 ${num(c.days_left)}d)</span>
                  </span>
                </div>
                <div class="v2-row" style="gap:8px;margin-top:8px;flex-wrap:wrap">
                  <select class="v2-select" data-vcomm-bp="${escapeHtml(c.commission_id)}" style="flex:1;min-width:220px">
                    <option value="">自动合成积木式「远洋特许武装商船方舟」</option>
                    ${bps.map((b) => `<option value="${escapeHtml(b.id)}">${escapeHtml(b.name)} (Block ${num(b.block_number, 1)}${b.estimated_cost != null ? ` · 工料~${fmt(b.estimated_cost, 0)}` : ''})</option>`).join('')}
                  </select>
                  <button
                    type="button"
                    class="v2-btn v2-btn-sm v2-btn-primary"
                    data-accept-voyager-comm="${escapeHtml(c.commission_id)}"
                    ${freeBerths === 0 ? 'title="请先在车间与总装厂扩建大型主力总装船坞泊位"' : ''}
                  >
                    ⚓ 签约收首付并入重坞排产
                  </button>
                </div>
                ${(() => {
                  const readyShips = (Array.isArray(view?.corp?.corp_ships) ? view.corp.corp_ships : [])
                    .filter((s) => s && s.capabilities?.can_voyage_flagship);
                  if (readyShips.length === 0) return '';
                  return `
                    <div class="v2-row" style="margin-top:6px;gap:6px;flex-wrap:wrap">
                      <select class="v2-select" data-vcomm-existing-ship="${escapeHtml(c.commission_id)}" style="flex:1;min-width:220px">
                        ${readyShips.map((s) => `<option value="${escapeHtml(s.id)}">现船：${escapeHtml(s.name)} (${escapeHtml(s.block_eval?.dynamic_class_name || s.hull_class)} · 锁骨架改行商旗舰)</option>`).join('')}
                      </select>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-sell-existing-voyager-comm="${escapeHtml(c.commission_id)}">
                        🚢 现船转售并原骨架改装修启航
                      </button>
                    </div>
                  `;
                })()}
              </div>
            `;
          }).join('')}
        </div>
      `}

      <details class="v2-fold" data-fold-key="corp_nomad_vip_tracker">
        <summary>
          <div class="v2-row">
            <strong>🌌 大客户雷达：星海自由游商船团与远洋行商世家</strong>
            <span class="v2-pill v2-pill-cyan">游商 ${nomads.length} 支 · 世家 ${charters.length} 家</span>
          </div>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          ${activeVoyagers.length > 0 ? `
            <div class="v2-col" style="gap:8px;margin-bottom:10px">
              ${activeVoyagers.map((ch) => `
                <div class="v2-bay-card" data-morph-key="corp-voyager-vip-${escapeHtml(ch.house_id)}">
                  <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                    <div>
                      <strong style="color:#fde68a">👑 ${escapeHtml(ch.house_name)}</strong>
                      <span class="v2-pill ${STAGE_PILL_CLS[ch.stage_kind] || ''}" style="margin-left:6px">${escapeHtml(ch.stage_label)}</span>
                    </div>
                    <span class="v2-mono" style="font-size:11.5px">
                      ${ch.flagship_name ? `旗舰 <b>${escapeHtml(ch.flagship_name)}</b> · ` : ''}累计资本开支 <b class="v2-good">${fmt(ch.cumulative_capex_spent, 1)} Cr</b>
                    </span>
                  </div>
                  ${renderVoyagerRdAndUpgradeStripHtml(ch, 'corp', licensedIdsSet)}
                  <div class="v2-muted" style="font-size:11px;margin-top:4px">${escapeHtml(ch.last_status_note)}</div>
                </div>
              `).join('')}
            </div>
          ` : ''}
          <div class="v2-grid-2">
            ${nomads.map((g) => `
              <div class="v2-bay-card" data-morph-key="corp-nomad-vip-${escapeHtml(g.guild_id)}">
                <div class="v2-between">
                  <strong>${escapeHtml(g.name)}</strong>
                  <span class="v2-pill ${num(g.threshold_progress_pct) >= 100 ? 'v2-pill-good' : 'v2-pill-cyan'} v2-mono">
                    订舰蓄资 ${num(g.threshold_progress_pct)}% (${fmt(g.cash, 0)}/${fmt(g.commission_threshold, 0)} Cr)
                  </span>
                </div>
                <div class="v2-mono v2-muted" style="font-size:11px;margin-top:4px">
                  现役巨轮 ${num(g.ship_count)} 艘 (已交付定制 ${num(g.commissions_completed)} 艘) · ${escapeHtml(g.current_system_name)} → ${escapeHtml(g.dest_system_name)}
                </div>
                <div class="v2-muted" style="font-size:11px;margin-top:2px">${escapeHtml(g.last_status_note)}</div>
              </div>
            `).join('')}
          </div>
        </div>
      </details>
    </div>
  `;
}

/**
 * Delegated click handler shared by `lord_ui.js` and `corp_v2_ui.js`.
 */
export function handleVoyagerUiClick(btn, stageEl, sendCmd) {
  if (!btn) return false;

  if (btn.dataset.reviewVoyageCharter) {
    const houseId = btn.dataset.reviewVoyageCharter;
    const approve = btn.dataset.approve === 'true';
    const sel = stageEl?.querySelector(`[data-voyager-due-select="${CSS.escape(houseId)}"]`);
    const dueBp = sel ? Number(sel.value) || 2500 : 2500;
    sendCmd?.({
      type: 'review_voyage_charter',
      house_id: houseId,
      approve,
      voyage_due_bp: dueBp,
    });
    return true;
  }

  if (btn.dataset.acceptVoyagerComm) {
    const commId = btn.dataset.acceptVoyagerComm;
    const sel = stageEl?.querySelector(`[data-vcomm-bp="${CSS.escape(commId)}"]`);
    const bpVal = sel && sel.value ? String(sel.value) : null;
    sendCmd?.({
      type: 'accept_voyager_or_nomad_commission',
      commission_id: commId,
      blueprint_id: bpVal,
      existing_ship_id: null,
    });
    return true;
  }

  if (btn.dataset.sellExistingVoyagerComm) {
    const commId = btn.dataset.sellExistingVoyagerComm;
    const sel = stageEl?.querySelector(`[data-vcomm-existing-ship="${CSS.escape(commId)}"]`);
    const shipVal = sel && sel.value ? String(sel.value) : null;
    if (shipVal) {
      sendCmd?.({
        type: 'accept_voyager_or_nomad_commission',
        commission_id: commId,
        blueprint_id: null,
        existing_ship_id: shipVal,
      });
    }
    return true;
  }

  if (btn.dataset.licenseVoyagerPatent) {
    const patentId = btn.dataset.licenseVoyagerPatent;
    sendCmd?.({
      type: 'license_vendor_patent',
      vendor_id: patentId,
      license_mode: 'per_hull',
    });
    return true;
  }

  return false;
}
