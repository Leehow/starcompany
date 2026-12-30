/**
 * StarCompany Phase 2 · Interstellar Patent Exchange & 3-Tier Supply Chain Dashboard
 * (`docs/design/SHIPYARD_COMPANY_AND_SPACE_CITY_MASTER_SPEC.md` §3.1, §3.2, §7.1 #4)
 *
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, physics, org-cost escalation, or valuation math in JS.
 *     Every multiplier, cost quote, dividend share, civilian demand metric, and keel unlock
 *     is projected verbatim from Rust `SeatView.patent_ecosystem`.
 *   - Pure declarative HTML rendered through parent chamber's `morphHtml` (`data-morph-key`).
 *   - Strictly in-universe StarCompany setting copy.
 *   - Zero HTML comments inside JS template literals.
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
  return `${(num(bp, 0) / 100).toFixed(0)}%`;
}

const FRONTIER_COLOR = {
  KeelGravityMaterials: '#38bdf8',
  MagneticTorchPropulsion: '#f59e0b',
  ThermalSuperconductors: '#22d3ee',
  FireControlSupercomputing: '#a855f7',
  HeavyNavalOrdnance: '#f87171',
  ClosedLoopBiosphere: '#34d399',
  SpaceFoldAndComms: '#818cf8',
};

function fmtFom(bp) {
  return `${(num(bp, 10000) / 10000).toFixed(2)}×`;
}

function renderFrontierSelectorHtml(pe) {
  const frontiers = Array.isArray(pe.frontiers) ? pe.frontiers : [];
  const ladder = Array.isArray(pe.multiplier_ladder) ? pe.multiplier_ladder : [];
  const stalled = Array.isArray(pe.stalled_frontiers_zh) ? pe.stalled_frontiers_zh : [];
  const keels = Array.isArray(pe.unlocked_keel_materials_zh) ? pe.unlocked_keel_materials_zh : [];
  const activeCount = num(pe.active_count, 0);
  const isHighFocus = activeCount > 0 && activeCount <= 2;
  const pic = pe.private_innovation_climate || {};
  const privCapBp = num(pic.private_capital_index_bp, 10000);
  const privEffX = (num(pic.private_rd_efficiency_bp, 11500) / 10000).toFixed(2);
  const neglectedZh = Array.isArray(pic.monopoly_neglected_frontiers_zh)
    ? pic.monopoly_neglected_frontiers_zh
    : [];
  const forcedBroad = Boolean(pic.corp_forced_broad_rd);

  return `
    <form class="v2-card" data-form-patent-frontiers data-morph-key="patent-eco-frontiers">
      <div class="v2-between" style="flex-wrap:wrap;gap:10px;margin-bottom:10px">
        <div>
          <div class="v2-card-title" style="margin:0">
            <span>🏛️ 七大工程领域统一研发控制台（含空间折越与亚空间通讯 · 客观物理指标定代 · 无人为多领域断崖）</span>
          </div>
          <div class="v2-muted" style="font-size:11.5px;margin-top:3px">
            当前已达标解锁承力龙骨：
            ${keels.map((k) => `<span class="v2-pill v2-pill-cyan" style="margin-right:4px">${escapeHtml(k)}</span>`).join(' · ')}
          </div>
        </div>
        <div class="v2-row" style="gap:10px;flex-wrap:wrap">
          <span class="v2-pill ${isHighFocus ? 'v2-pill-good' : 'v2-pill-cyan'} v2-mono">
            已投研 ${activeCount} 线 · 0 管理罚款 (按专注度定上限)
          </span>
          <label class="v2-row" style="font-size:12px">
            单领域月经费
            <input class="v2-input v2-mono" name="monthly_budget_per_frontier" type="number" min="20" max="5000" step="20" value="${Math.round(num(pe.monthly_budget_per_frontier, 120))}" style="width:88px">
          </label>
          <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">⚡ 应用研发专注配置</button>
        </div>
      </div>

      <div style="padding:8px 11px;border-radius:7px;background:${forcedBroad ? 'rgba(120,53,15,0.36)' : 'rgba(6,78,59,0.28)'};border:1px solid ${forcedBroad ? 'rgba(251,191,36,0.45)' : 'rgba(52,211,153,0.38)'};font-size:11.5px;margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px">
          <span>
            🌱 <b>社会发展与民间资本创新生态</b>：
            母国综合税负 <b class="v2-mono">${fmtBp(pic.effective_tax_bp)}</b> ·
            星球发展度 <b class="v2-mono">${fmtBp(pic.social_development_bp)}</b> ·
            基础科研底座 <b class="v2-mono">${fmtBp(pic.basic_science_foundation_bp)}</b> ·
            民间资本活力 <b class="v2-mono">${fmtBp(privCapBp)}</b>
          </span>
          <span class="v2-mono">
            民间研发效率 <b class="${privCapBp >= 9000 ? 'v2-good' : ''}">${privEffX}×</b>（对比垄断自研 1.00×） ·
            本月风投注资 <b class="v2-cyan">+${fmt(pic.last_month_venture_inflow, 1)} Cr</b>
          </span>
        </div>
        <div class="v2-muted" style="font-size:11px;margin-top:4px">
          ${forcedBroad
            ? `⚠ 母国高税或发展不足导致民间资本枯竭，外围部件商停滞：垄断船企被迫扩大自研战线兜底，组织专注度与上限受稀释。`
            : `本厂专精腾出的高利润空白赛道（${escapeHtml(neglectedZh.slice(0, 4).join('、') || '无')}，溢价 +${fmtBp(pic.neglect_margin_bonus_bp)}）正持续吸引民间风投资本与独立厂商以更高效率接棒研发！`}
        </div>
      </div>

      ${stalled.length > 0 ? `
        <div style="padding:8px 11px;border-radius:7px;background:rgba(127,29,29,0.42);border:1px solid rgba(248,113,113,0.45);color:#fecaca;font-size:12px;margin-bottom:10px">
          ⚠ 月度科研预算触及企业安全营运现金底线：本月 [${escapeHtml(stalled.join('、'))}] 暂缓拨款。建议调低单线预算或聚焦核心王牌领域，其余子系统向跨国部件商签约专利授权！
        </div>
      ` : ''}

      <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(245px,1fr));gap:8px;margin-bottom:10px">
        ${frontiers.map((fr) => {
          const color = FRONTIER_COLOR[fr.id] || '#38bdf8';
          return `
            <label data-morph-key="fr-${escapeHtml(fr.id)}" style="display:flex;flex-direction:column;gap:5px;padding:10px;border-radius:8px;cursor:pointer;background:${fr.active ? 'rgba(14,42,68,0.62)' : 'rgba(0,0,0,0.30)'};border:1px solid ${fr.active ? color : 'rgba(148,163,184,0.22)'}">
              <div class="v2-between" style="gap:6px">
                <span class="v2-row" style="gap:6px">
                  <input type="checkbox" name="frontier_id" value="${escapeHtml(fr.id)}" ${fr.active ? 'checked' : ''}>
                  <strong style="font-size:12.5px;color:${color}">${escapeHtml(fr.label_zh)}</strong>
                </span>
                <span class="v2-pill ${fr.corp_effective_gen > fr.corp_own_gen ? 'v2-pill-cyan' : 'v2-pill-good'} v2-mono">
                  有效 Gen.${fr.corp_effective_gen} (自研 Gen.${fr.corp_own_gen})
                </span>
              </div>
              <div class="v2-between v2-mono" style="font-size:10.5px;color:#e2e8f0">
                <span>指标 ${fmtFom(fr.figure_of_merit_bp)} → 下代线 ${fmtFom(fr.next_gen_threshold_bp)}</span>
                <span>专注 ${fmtBp(fr.focus_share_bp)} · 上限 Gen.${num(fr.achievable_ceiling_gen, 1)}(${fmtFom(fr.achievable_ceiling_bp)})</span>
              </div>
              <div class="v2-bar"><div class="v2-bar-fill is-good" style="width:${num(fr.progress_pct, 0)}%"></div></div>
              <div class="v2-between v2-mono" style="font-size:10.5px;color:#cbd5e1">
                <span>流派：${escapeHtml(fr.effective_route_zh || fr.route_zh || '-')}</span>
                <span>实证 ${num(fr.empirical_samples, 0)} 样</span>
              </div>
              <div class="v2-between v2-muted" style="font-size:10.5px">
                <span>银河前沿 Gen.${fr.galactic_frontier_gen} · 公共池 Gen.${fr.public_pool_gen}</span>
                <span>保底：${escapeHtml(fr.domestic_fallback_name_zh)}</span>
              </div>
            </label>
          `;
        }).join('')}
      </div>

      <div class="v2-between" style="padding:8px 10px;border-radius:7px;background:rgba(15,23,42,0.65);border:1px solid rgba(148,163,184,0.2);flex-wrap:wrap;gap:8px;font-size:11.5px">
        <div class="v2-row v2-mono" style="gap:10px;flex-wrap:wrap">
          <span>月度统一科研预算：<b class="v2-good">${fmt(pe.total_monthly_required_cost, 0)} Cr/月</b></span>
          <span class="v2-muted">（直投 ${fmt(pe.base_cost_sum, 0)} + 洁净室维持 ${fmt(pe.frontier_maintenance_cost, 0)} · 同步驱动定律与材料收敛）</span>
          <span>上月实付：<b>${fmt(pe.last_month_paid_rd_cost, 0)} Cr</b></span>
        </div>
        <div class="v2-row" style="gap:5px;flex-wrap:wrap">
          ${ladder.map((t) => `
            <span class="v2-pill ${t.is_current ? (t.is_golden_zone ? 'v2-pill-good' : 'v2-pill-cyan') : ''} v2-mono" style="font-size:10.5px">
              ${t.active_count}线 (${fmtBp(t.focus_share_bp)}专注 → 封顶Gen.${num(t.achievable_ceiling_gen, 3)}/${fmtFom(t.achievable_ceiling_bp)})
            </span>
          `).join('')}
        </div>
      </div>
    </form>
  `;
}

function renderBidirectionalExchangeHtml(pe, corpPatents) {
  const frontiers = Array.isArray(pe.frontiers) ? pe.frontiers : [];
  const listableFrontiers = frontiers.filter(
    (f) => num(f.corp_own_gen, 1) >= 2 && num(f.corp_own_gen, 1) > num(f.public_pool_gen, 1),
  );
  const allListings = Array.isArray(pe.listings) ? pe.listings : [];
  const listings = allListings.filter((l) => !l.owner_house_id);
  const voyagerListings = allListings.filter((l) => Boolean(l.owner_house_id));
  const vendorLicenses = Array.isArray(pe.corp_vendor_licenses) ? pe.corp_vendor_licenses : [];
  const activeLicensedVendorIds = new Set(
    vendorLicenses.filter((vl) => vl && vl.active).map((vl) => String(vl.vendor_id)),
  );

  return `
    <div class="v2-card" data-morph-key="patent-eco-exchange">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:10px">
        <div class="v2-card-title" style="margin:0">
          <span>⚖️ 星际双向专利交易所（卖王牌专利赚全银河民船版税 · 买跨国巨头授权免铺多线）</span>
        </div>
        <div class="v2-row v2-mono" style="gap:10px;font-size:11.5px">
          <span class="v2-good">上月专利版税收入 +${fmt(pe.last_month_patent_royalties_to_corp, 1)} Cr（累计 ${fmt(pe.cumulative_patent_royalties_to_corp, 1)}）</span>
          <span class="v2-cyan">上月参股分红 +${fmt(pe.last_month_vendor_dividends_to_corp, 1)} Cr（累计 ${fmt(pe.cumulative_vendor_dividends_to_corp, 1)}）</span>
          ${num(pe.last_month_anti_monopoly_levy, 0) > 0 ? `<span style="color:#fca5a5">皇室反垄断税 -${fmt(pe.last_month_anti_monopoly_levy, 1)} Cr/月</span>` : ''}
        </div>
      </div>

      <form data-form-publish-patent-listing style="padding:10px;border-radius:8px;background:rgba(0,0,0,0.28);border:1px solid rgba(148,163,184,0.2);margin-bottom:12px">
        <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:flex-end">
          <div class="v2-field" style="min-width:210px;flex:2">
            <label>挂牌技术来源（自研突破 ≥ Gen.2 或已注册部件/工艺专利）</label>
            <select class="v2-select" name="frontier_or_patent_id" required>
              ${listableFrontiers.map((f) => `<option value="${escapeHtml(f.id)}">[前沿突破] ${escapeHtml(f.label_zh)} Gen.${f.corp_own_gen}</option>`).join('')}
              ${(corpPatents || []).map((p) => `<option value="${escapeHtml(p.id)}">[已注册专利] ${escapeHtml(p.title)} (${escapeHtml(p.id)})</option>`).join('')}
              ${listableFrontiers.length === 0 && (!corpPatents || corpPatents.length === 0) ? '<option value="" disabled selected>暂无可挂牌突破（先将 1–2 项前沿推进至 Gen.2+ 或注册自研专利）</option>' : ''}
            </select>
          </div>
          <div class="v2-field" style="min-width:155px;flex:1">
            <label>授权契约模式</label>
            <select class="v2-select" name="license_mode">
              <option value="per_hull">按船计件版税（首付 + 单船费）</option>
              <option value="regional_exclusive">区域独占许可</option>
              <option value="buyout">一次性买断转让</option>
            </select>
          </div>
          <div class="v2-field" style="width:110px">
            <label>首付许可金</label>
            <input class="v2-input v2-mono" name="upfront_fee" type="number" min="0" max="4500" step="20" value="140">
          </div>
          <div class="v2-field" style="width:110px">
            <label>单船计件版税</label>
            <input class="v2-input v2-mono" name="per_hull_royalty" type="number" min="0" max="600" step="5" value="35">
          </div>
          <button type="submit" class="v2-btn v2-btn-amber" ${listableFrontiers.length === 0 && (!corpPatents || corpPatents.length === 0) ? 'disabled' : ''}>
            📜 挂牌出售技术许可
          </button>
        </div>
        <div class="v2-muted" style="font-size:11px;margin-top:6px">
          防敲诈铁律：任何落后银河最高前沿两代及以上（≥2 代）的旧技术将自动转入星际低价公共参照池，不再收取垄断版税。
        </div>
      </form>

      <div class="v2-grid-2">
        <div>
          <div style="font-size:12px;font-weight:600;margin-bottom:6px;color:#fcd34d">📤 本厂已挂牌输出专利 (${listings.length} 项)</div>
          ${listings.length === 0 ? '<div class="v2-empty" style="padding:12px">尚未在星际专利交易所挂牌输出专利。突破王牌方向后挂牌，全银河民间民船厂与部件商造船都会自动向本厂打入版税！</div>' : `
            <div class="v2-col">
              ${listings.map((l) => `
                <div class="v2-bay-card" data-morph-key="plst-${escapeHtml(l.id)}">
                  <div class="v2-between">
                    <strong>${escapeHtml(l.title)}</strong>
                    <span class="v2-pill ${l.in_public_pool ? '' : l.active ? 'v2-pill-good' : 'v2-pill-amber'}">
                      ${l.in_public_pool ? '已入公共参照池' : l.bought_out_by ? `已由 ${escapeHtml(l.bought_out_by)} 买断` : `${escapeHtml(l.mode_zh)} · 生效中`}
                    </span>
                  </div>
                  <div class="v2-mono" style="font-size:11px;color:#cbd5e1">
                    ${escapeHtml(l.frontier_zh)} Gen.${l.tech_gen} · 首付 ${fmt(l.upfront_fee, 0)} + 单船 ${fmt(l.per_hull_royalty, 0)}/艘 · 签约方 ${l.licensee_count} 家
                  </div>
                  <div class="v2-mono" style="font-size:11px">
                    累计计件 <b class="v2-cyan">${l.hulls_royalty_collected} 艘</b> · 上月版税 <b class="v2-good">+${fmt(l.last_month_royalties, 1)}</b> · 累计创收 <b>${fmt(num(l.total_upfront_earned) + num(l.total_royalties_earned), 1)} Cr</b>
                  </div>
                </div>
              `).join('')}
            </div>
          `}
        </div>

        <div>
          <div style="font-size:12px;font-weight:600;margin-bottom:6px;color:#38bdf8">📥 本厂已引进外部巨头专利 (${vendorLicenses.length} 项)</div>
          ${vendorLicenses.length === 0 ? '<div class="v2-empty" style="padding:12px">尚未引进外部部件巨头专利。在下方十大跨国部件商名录中一键签约，即可免研发直接解锁碳纳米龙骨与高代子系统！</div>' : `
            <div class="v2-col">
              ${vendorLicenses.map((vl) => `
                <div class="v2-bay-card" data-morph-key="vlic-${escapeHtml(vl.id)}">
                  <div class="v2-between">
                    <strong>${escapeHtml(vl.vendor_name)} · Gen.${vl.licensed_gen}</strong>
                    <span class="v2-pill ${vl.active ? 'v2-pill-cyan' : ''}">${escapeHtml(vl.mode_zh)}${vl.remaining_hulls != null ? ` (剩 ${vl.remaining_hulls} 艘)` : ''}</span>
                  </div>
                  <div class="v2-mono" style="font-size:11px;color:#cbd5e1">
                    授权领域：${escapeHtml((vl.frontiers_zh || []).join('、'))}
                  </div>
                  <div class="v2-mono" style="font-size:11px">
                    已付首付 ${fmt(vl.upfront_paid, 0)} · 单船版税 ${fmt(vl.per_hull_royalty, 0)}/艘 · 累计付版税 ${fmt(vl.total_royalties_paid, 0)}
                  </div>
                </div>
              `).join('')}
            </div>
          `}
          ${voyagerListings.length > 0 ? `
            <div style="margin-top:10px">
              <div style="font-size:12px;font-weight:600;margin-bottom:6px;color:#e9d5ff">👑 特许远洋行商世家深空实证专利挂牌 (${voyagerListings.length} 项)</div>
              <div class="v2-col">
                ${voyagerListings.map((vl) => {
                  const isLicensed =
                    activeLicensedVendorIds.has(String(vl.id)) ||
                    (vl.owner_house_id && activeLicensedVendorIds.has(`voyager:${vl.owner_house_id}`));
                  return `
                    <div class="v2-bay-card" data-morph-key="vplst-${escapeHtml(vl.id)}" style="border-color:rgba(192,132,252,0.38)">
                      <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                        <strong>${escapeHtml(vl.title)}</strong>
                        ${isLicensed ? `<span class="v2-pill v2-pill-good">本厂已签约</span>` : vl.active && !vl.in_public_pool ? `
                          <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-patent-license-vendor="${escapeHtml(vl.id)}" data-license-mode="per_hull">
                            📜 签约引进 (${fmt(vl.upfront_fee, 0)}+${fmt(vl.per_hull_royalty, 0)}/艘)
                          </button>
                        ` : `<span class="v2-pill">${vl.in_public_pool ? '已入公共参照池' : '已停牌'}</span>`}
                      </div>
                      <div class="v2-mono" style="font-size:11px;color:#cbd5e1">
                        出品方：${escapeHtml(vl.owner_display_name || vl.owner_house_id || '-')} · ${escapeHtml(vl.frontier_zh)} Gen.${vl.tech_gen}
                      </div>
                    </div>
                  `;
                }).join('')}
              </div>
            </div>
          ` : ''}
        </div>
      </div>
    </div>
  `;
}

function renderVendorsAndEquityHtml(pe) {
  const vendors = Array.isArray(pe.vendors) ? pe.vendors : [];

  return `
    <div class="v2-card" data-morph-key="patent-eco-vendors">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:10px">
        <div>
          <div class="v2-card-title" style="margin:0">
            <span>🏭 十大跨国专业部件巨头与三级供应链资本博弈（每领域 ≥2 条独立物理流派 + 本国保底工艺）</span>
          </div>
          <div class="v2-muted" style="font-size:11.5px;margin-top:3px">
            参股共生（10%–49%）：享分红与授权 75 折且 100% 保留全球民船订单喂研发飞轮；全资吞并（100%）：可封锁敌国但触发独立船厂避险转单（-45% 量产经验流速）、集团阻尼及每月 ${fmt(pe.anti_monopoly_levy_per_vendor, 0)} Cr 皇室反垄断税！
          </div>
        </div>
      </div>

      <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:10px">
        ${vendors.map((v) => {
          const eqBp = num(v.corp_equity_bp, 0);
          const isFull = eqBp >= 10000;
          const isMin = eqBp >= 1000 && eqBp <= 4900;
          const color = FRONTIER_COLOR[v.primary_frontier] || '#38bdf8';
          return `
            <div class="v2-bay-card" data-morph-key="vendor-${escapeHtml(v.id)}" style="border-color:${isFull ? 'rgba(245,158,11,0.55)' : isMin ? 'rgba(52,211,153,0.45)' : 'rgba(148,163,184,0.22)'}">
              <div class="v2-between" style="gap:6px">
                <div>
                  <strong style="color:#f8fafc;font-size:13px">${escapeHtml(v.name)}</strong>
                  <span class="v2-muted v2-mono" style="font-size:10.5px;margin-left:5px">[${escapeHtml(v.home_polity_name)}]</span>
                </div>
                <span class="v2-pill ${isFull ? 'v2-pill-amber' : isMin ? 'v2-pill-good' : 'v2-pill-cyan'} v2-mono">
                  Gen.${v.tech_gen} · ${isFull ? '100% 全资控股' : isMin ? `参股 ${fmtBp(eqBp)}` : '独立跨国巨头'}
                </span>
              </div>

              <div style="font-size:11.5px;color:${color}">
                主营：<b>${escapeHtml(v.primary_frontier_zh)}</b> · <span>${escapeHtml(v.primary_lineage_zh)}</span>
                ${v.secondary_frontier_zh ? `<div style="color:#cbd5e1;font-size:11px;margin-top:2px">兼营副线：${escapeHtml(v.secondary_frontier_zh)} · ${escapeHtml(v.secondary_lineage_zh || '')}</div>` : ''}
              </div>

              <div class="v2-bar" style="margin:4px 0"><div class="v2-bar-fill is-cyan" style="width:${num(v.rd_progress_pct, 0)}%"></div></div>

              <div class="v2-mono" style="font-size:10.8px;color:#cbd5e1;line-height:1.45">
                现金 ${fmt(v.cash_balance, 0)} · 估值 ${fmt(v.enterprise_valuation, 0)} · 净利投研比 ${fmtBp(v.rd_reinvest_bp)} · 民用学习率 <b class="${num(v.volume_learning_mult_bp, 10000) < 10000 ? 'v2-warn' : 'v2-good'}">${fmtBp(v.volume_learning_mult_bp)}</b><br>
                上月民船单 <b>${v.last_month_civilian_orders}</b> 批 (累计 ${v.cumulative_civilian_orders}) · 净利 ${fmt(v.last_month_net_profit, 0)} · 投研 ${fmt(v.last_month_rd_spend, 0)}
                ${eqBp > 0 ? ` · 本厂分红 <b class="v2-good">+${fmt(v.last_month_corp_dividend, 1)}</b>` : ''}
              </div>

              ${v.blocked_reason ? `
                <div style="padding:5px 8px;border-radius:6px;background:rgba(127,29,29,0.38);color:#fecaca;font-size:11px">
                  🔒 ${escapeHtml(v.blocked_reason)}
                </div>
              ` : `
                <div class="v2-row" style="gap:5px;flex-wrap:wrap;margin-top:3px">
                  <button type="button" class="v2-btn v2-btn-sm" data-patent-license-vendor="${escapeHtml(v.id)}" data-license-mode="single_hull">
                    单船许可 (${fmt(v.quote_single_hull_fee, 0)})
                  </button>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-patent-license-vendor="${escapeHtml(v.id)}" data-license-mode="per_hull">
                    计件授权 (${fmt(v.quote_per_hull_upfront, 0)}+${fmt(v.quote_per_hull_royalty, 0)}/艘)
                  </button>
                  <button type="button" class="v2-btn v2-btn-sm" data-patent-license-vendor="${escapeHtml(v.id)}" data-license-mode="exclusive">
                    独占 (${fmt(v.quote_exclusive_fee, 0)})
                  </button>
                </div>
              `}

              <div class="v2-between" style="gap:5px;flex-wrap:wrap;margin-top:4px;padding-top:6px;border-top:1px solid rgba(148,163,184,0.14)">
                <div class="v2-row" style="gap:4px;flex-wrap:wrap">
                  ${eqBp < 1500 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-patent-acquire-vendor="${escapeHtml(v.id)}" data-target-bp="1500">参股15% (${fmt(v.quote_buy_15pct_cost, 0)})</button>` : ''}
                  ${eqBp < 3000 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-patent-acquire-vendor="${escapeHtml(v.id)}" data-target-bp="3000">参股30% (${fmt(v.quote_buy_30pct_cost, 0)})</button>` : ''}
                  ${eqBp < 4900 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-patent-acquire-vendor="${escapeHtml(v.id)}" data-target-bp="4900">参股49% (${fmt(v.quote_buy_49pct_cost, 0)})</button>` : ''}
                  ${!isFull ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-patent-acquire-vendor="${escapeHtml(v.id)}" data-target-bp="10000" title="警告：100% 吞并将触发独立民船厂避险转单 (-45% 量产经验) 与皇室反垄断税">100%吞并 (${fmt(v.quote_buy_100pct_cost, 0)})</button>` : ''}
                </div>
                ${isFull ? `
                  <button type="button" class="v2-btn v2-btn-sm ${v.embargo_foreign ? 'v2-btn-amber' : ''}" data-patent-toggle-embargo="${escapeHtml(v.id)}" data-next-embargo="${v.embargo_foreign ? 'false' : 'true'}">
                    ${v.embargo_foreign ? '🚫 已对外国禁运 (点击解除)' : '🌐 允许外销 (点击对外国禁运)'}
                  </button>
                ` : ''}
              </div>
            </div>
          `;
        }).join('')}
      </div>
    </div>
  `;
}

function renderCivilianDemandFoldHtml(pe) {
  const rows = Array.isArray(pe.civilian_demand) ? pe.civilian_demand : [];
  const totalBuilt = rows.reduce((acc, r) => acc + num(r.cumulative_hulls_built, 0), 0);

  return `
    <details class="v2-fold" data-morph-key="patent-eco-civ-demand">
      <summary>
        <div class="v2-row">
          <strong>🚢 三级产业底层飞轮：全星系民间民船需求登记簿 (CivilianDemandRegistry)</strong>
          <span class="v2-pill v2-pill-cyan">累计交付民间小船 ${totalBuilt} 艘</span>
        </div>
        <span class="v2-fold-chevron"></span>
      </summary>
      <div class="v2-fold-body">
        <div class="v2-muted" style="font-size:11.5px;margin-bottom:8px">
          各政权内生航运、采矿、日冕采能与商业勘探需求自动扣减在建运力防过剩崩盘；民间船厂向专业部件巨头持续采购零件反哺通用研发，遭遇垄断禁运时自动切换替代物理流派或启用本国保底工艺。
        </div>
        <div style="overflow-x:auto">
          <table class="v2-table v2-mono" style="width:100%;font-size:11.5px">
            <thead>
              <tr>
                <th>政权</th>
                <th>内生总需求 (运/矿/能/探)</th>
                <th>现役民船</th>
                <th>在建扣减</th>
                <th>净缺口</th>
                <th>上月新开工</th>
                <th>替代流派转单</th>
                <th>本国保底工艺</th>
                <th>上月民间支出</th>
              </tr>
            </thead>
            <tbody>
              ${rows.map((r) => `
                <tr data-morph-key="civ-${escapeHtml(r.polity_id)}">
                  <td><strong>${escapeHtml(r.polity_name)}</strong></td>
                  <td>${r.target_total_hulls} (${r.target_hauling_hulls}/${r.target_mining_hulls}/${r.target_solar_hulls}/${r.target_survey_hulls})</td>
                  <td>${r.active_civilian_hulls}</td>
                  <td>${r.in_build_civilian_hulls}</td>
                  <td class="v2-cyan">${r.net_open_demand}</td>
                  <td class="v2-good">${r.last_month_hulls_ordered} (累计 ${r.cumulative_hulls_built})</td>
                  <td class="${num(r.last_month_alt_lineage_diverted_hulls) > 0 ? 'v2-warn' : ''}">${r.last_month_alt_lineage_diverted_hulls} (累计 ${r.cumulative_alt_lineage_hulls})</td>
                  <td>${r.last_month_domestic_fallback_hulls} (累计 ${r.cumulative_domestic_fallback_hulls})</td>
                  <td>${fmt(r.last_month_private_spend, 0)} Cr</td>
                </tr>
              `).join('')}
            </tbody>
          </table>
        </div>
      </div>
    </details>
  `;
}

export function renderPatentExchangeHtml(rawView, corpPatents = []) {
  const pe = rawView?.patent_ecosystem;
  if (!pe || !Array.isArray(pe.vendors)) {
    return '';
  }
  return `
    <div class="v2-col" data-morph-key="patent-ecosystem-root" style="gap:12px;margin-top:12px">
      ${renderFrontierSelectorHtml(pe)}
      ${renderBidirectionalExchangeHtml(pe, corpPatents)}
      ${renderVendorsAndEquityHtml(pe)}
      ${renderCivilianDemandFoldHtml(pe)}
    </div>
  `;
}

export function handlePatentUiClick(btn, _stageEl, sendCmd) {
  if (btn.dataset.patentLicenseVendor) {
    sendCmd?.({
      type: 'license_vendor_patent',
      vendor_id: btn.dataset.patentLicenseVendor,
      license_mode: btn.dataset.licenseMode || 'per_hull',
    });
    return true;
  }
  if (btn.dataset.patentAcquireVendor) {
    sendCmd?.({
      type: 'acquire_vendor_equity',
      vendor_id: btn.dataset.patentAcquireVendor,
      target_share_bp: Math.round(num(btn.dataset.targetBp, 3000)),
    });
    return true;
  }
  if (btn.dataset.patentToggleEmbargo) {
    sendCmd?.({
      type: 'toggle_vendor_export_embargo',
      vendor_id: btn.dataset.patentToggleEmbargo,
      embargo_foreign: btn.dataset.nextEmbargo === 'true',
    });
    return true;
  }
  return false;
}

export function handlePatentUiSubmit(form, sendCmd) {
  if (form.matches('[data-form-patent-frontiers]')) {
    const fd = new FormData(form);
    const frontiers = fd.getAll('frontier_id').map((x) => String(x)).filter(Boolean);
    const budget = Math.max(20, num(fd.get('monthly_budget_per_frontier'), 120));
    sendCmd?.({
      type: 'set_active_rd_frontiers',
      frontiers,
      monthly_budget_per_frontier: budget,
    });
    return true;
  }
  if (form.matches('[data-form-publish-patent-listing]')) {
    const fd = new FormData(form);
    const target = String(fd.get('frontier_or_patent_id') || '').trim();
    if (!target) return true;
    sendCmd?.({
      type: 'publish_patent_listing',
      frontier_or_patent_id: target,
      license_mode: String(fd.get('license_mode') || 'per_hull'),
      upfront_fee: Math.max(0, num(fd.get('upfront_fee'), 140)),
      per_hull_royalty: Math.max(0, num(fd.get('per_hull_royalty'), 35)),
    });
    return true;
  }
  return false;
}
