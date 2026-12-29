/**
 * StarCompany Shared Domestic & International Commodity Prices Board (Pure View Layer)
 *
 * ZERO gameplay or price math in JS: renders strictly the authoritative Rust `ViewMarkets`
 * projection (domestic prices, MoM deltas, 12-month sparkline series, firm ex-factory quotes,
 * supply/demand balances, tariffs, embargoes, and bilateral open-market partner quotes).
 * Shared identically by both Space Lord (`lord_ui.js`) and MegaCorp (`corp_v2_ui.js`).
 */

const COMMODITY_INFO = {
  minerals: { name: '基础矿物', icon: '⛏', cat: 'raw', catZh: '原材料' },
  energy: { name: '能源电池', icon: '⚡', cat: 'raw', catZh: '原材料' },
  food: { name: '战略粮食', icon: '🌾', cat: 'raw', catZh: '原材料' },
  rare_gas: { name: '稀有星云气', icon: '💨', cat: 'raw', catZh: '原材料' },
  alloys: { name: '星舰合金', icon: '🔩', cat: 'industrial', catZh: '工业品' },
  composites: { name: '复合材料', icon: '🧩', cat: 'industrial', catZh: '工业品' },
  superconductors: { name: '超导元件', icon: '⚛', cat: 'industrial', catZh: '工业品' },
  armor_plate: { name: '舰用装甲板', icon: '🛡', cat: 'industrial', catZh: '工业品' },
  machinery: { name: '重型机械装备', icon: '⚙', cat: 'industrial', catZh: '工业品' },
  armaments: { name: '军工制式武备', icon: '🎯', cat: 'industrial', catZh: '工业品' },
  ai_cores: { name: '智脑算力核', icon: '🧠', cat: 'industrial', catZh: '工业品' },
  consumer_goods: { name: '民用消费品', icon: '🛍', cat: 'consumer', catZh: '民生奢侈' },
  luxury_goods: { name: '贵族奢侈品', icon: '💎', cat: 'consumer', catZh: '民生奢侈' },
  cultural_media: { name: '典籍与星媒', icon: '📜', cat: 'consumer', catZh: '民生奢侈' },
};

const COMMODITY_ORDER = [
  'minerals',
  'energy',
  'food',
  'rare_gas',
  'alloys',
  'composites',
  'superconductors',
  'armor_plate',
  'machinery',
  'armaments',
  'ai_cores',
  'consumer_goods',
  'luxury_goods',
  'cultural_media',
];

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function num(v, d = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : d;
}

function fmt(v, digits = 2) {
  return num(v, 0).toFixed(digits);
}

function fmtSignedBp(bp) {
  const pct = num(bp, 0) / 100;
  if (Math.abs(pct) < 0.05) return '0.0%';
  return `${pct > 0 ? '+' : ''}${pct.toFixed(1)}%`;
}

function fmtTariffBp(bp) {
  const pct = Math.round(num(bp, 0) / 100);
  return `${pct >= 0 ? '+' : ''}${pct}%`;
}

/** Pure visual SVG sparkline plotted directly from Rust `history` array (no financial math). */
function sparklineSvg(history, accentColor) {
  const pts = Array.isArray(history) ? history.map((v) => num(v, 0)).filter((v) => v > 0) : [];
  if (pts.length === 0) {
    return `<svg class="v2-spark" viewBox="0 0 78 24" width="78" height="24" aria-hidden="true"><line x1="2" y1="12" x2="76" y2="12" stroke="rgba(148,163,184,0.28)" stroke-dasharray="2 2"/></svg>`;
  }
  const w = 78;
  const h = 24;
  const padX = 4;
  const padY = 4;
  if (pts.length === 1) {
    return `
      <svg class="v2-spark" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" aria-hidden="true">
        <line x1="${padX}" y1="${h / 2}" x2="${w - padX}" y2="${h / 2}" stroke="${accentColor}" stroke-width="1.5" stroke-opacity="0.65"/>
        <circle cx="${w - padX}" cy="${h / 2}" r="2.3" fill="${accentColor}"/>
      </svg>
    `;
  }
  const minV = Math.min(...pts);
  const maxV = Math.max(...pts);
  const span = maxV - minV;
  const coords = pts.map((v, idx) => {
    const x = padX + ((w - padX * 2) * idx) / (pts.length - 1);
    const y = span > 1e-6 ? h - padY - ((v - minV) / span) * (h - padY * 2) : h / 2;
    return [x, y];
  });
  const poly = coords.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ');
  const [lastX, lastY] = coords[coords.length - 1];
  return `
    <svg class="v2-spark" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" aria-hidden="true">
      <polyline fill="none" stroke="${accentColor}" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" points="${poly}"/>
      <circle cx="${lastX.toFixed(1)}" cy="${lastY.toFixed(1)}" r="2.3" fill="${accentColor}"/>
    </svg>
  `;
}

/**
 * Render the shared Domestic & International Commodity Prices tab HTML.
 *
 * @param {object} opts
 * @param {'lord'|'corp'} opts.role
 * @param {object} opts.markets - `view.markets` from Rust `SeatView`
 * @param {string} opts.catFilter - `'all' | 'raw' | 'industrial' | 'consumer'`
 */
export function renderMarketPricesHtml({ role = 'lord', markets = {}, catFilter = 'all' } = {}) {
  const isLord = role === 'lord';
  const rowsRaw = Array.isArray(markets?.rows) ? markets.rows : [];
  const rowsMap = new Map(rowsRaw.map((r) => [r.resource_id, r]));
  const orderedRows = COMMODITY_ORDER.map((id) => rowsMap.get(id)).filter(Boolean);
  for (const r of rowsRaw) {
    if (!COMMODITY_ORDER.includes(r.resource_id)) orderedRows.push(r);
  }

  const intlOpen = Boolean(markets?.interstellar_market_open);
  const partners = Array.isArray(markets?.open_market_partners) ? markets.open_market_partners : [];
  const idxHist = Array.isArray(markets?.price_history_index_bp) ? markets.price_history_index_bp : [];
  const latestIdxBp = idxHist.length > 0 ? num(idxHist[idxHist.length - 1], 10000) : 10000;
  const gateHits = num(markets?.trade_gate_interventions, 0);

  const deficitCount = orderedRows.filter((r) => num(r.domestic_net, 0) < -0.5).length;
  const surplusCount = orderedRows.length - deficitCount;

  const filtered = catFilter === 'all'
    ? orderedRows
    : orderedRows.filter((r) => (r.category || COMMODITY_INFO[r.resource_id]?.cat) === catFilter);

  const catCounts = {
    all: orderedRows.length,
    raw: orderedRows.filter((r) => (r.category || COMMODITY_INFO[r.resource_id]?.cat) === 'raw').length,
    industrial: orderedRows.filter((r) => (r.category || COMMODITY_INFO[r.resource_id]?.cat) === 'industrial').length,
    consumer: orderedRows.filter((r) => (r.category || COMMODITY_INFO[r.resource_id]?.cat) === 'consumer').length,
  };

  const CAT_TABS = [
    { id: 'all', label: `全部 (${catCounts.all})` },
    { id: 'raw', label: `原材料 (${catCounts.raw})` },
    { id: 'industrial', label: `工业品 (${catCounts.industrial})` },
    { id: 'consumer', label: `民生奢侈 (${catCounts.consumer})` },
  ];

  const domAccent = isLord ? '#edcb83' : '#38bdf8';
  const intlAccent = '#c084fc';

  return `
    <div class="v2-price-board" data-price-role="${isLord ? 'lord' : 'corp'}">
      <div class="v2-price-hero">
        <div class="v2-price-hero-head">
          <div>
            <div class="v2-price-kicker">${isLord ? 'IMPERIAL COMMODITY EXCHANGE · 帝国物价总署' : 'GALACTIC COMMODITY TICKER · 轨道集团行情终端'}</div>
            <h2 class="v2-price-title">📊 国内 / 国际物资实时行情板</h2>
            <div class="v2-price-sub">
              ${isLord
                ? `同步追踪国内 ${orderedRows.length} 种全产业链物资成交价、环比涨跌、各星最低出厂价与已互开市场文明行情，辅助制定行业税率与进出口关税。`
                : '实时比对国内现货基准价、各星独立企业最低出厂报价与已互开市场伙伴的含关税到岸/离岸价，精准把握采购与套利窗口。'}
            </div>
          </div>
          <div class="v2-price-hero-actions">
            ${isLord ? `
              <button type="button" class="v2-btn v2-btn-sm v2-btn-gold" data-prices-goto="treasury">⚖ 财政物价调税 →</button>
              <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-prices-goto="diplomacy">🌐 列强外交签互开 →</button>
            ` : `
              <button type="button" class="v2-btn v2-btn-sm v2-btn-cyan" data-prices-goto="supply">🛒 前往国内市场与并购下单 →</button>
            `}
          </div>
        </div>

        <div class="v2-price-kpi-strip">
          <div class="v2-price-kpi">
            <span>星际市场状态</span>
            <strong style="color:${intlOpen ? '#34d399' : '#f59e0b'}">
              ${intlOpen ? `🌐 已双边开放 (${partners.length} 文明)` : '🔒 尚未开启 · 仅国内闭环'}
            </strong>
          </div>
          <div class="v2-price-kpi">
            <span>国内供需平衡</span>
            <strong>
              <span class="v2-good">${surplusCount} 盈余</span>
              <span class="v2-muted"> / </span>
              <span class="${deficitCount > 0 ? 'v2-bad' : 'v2-muted'}">${deficitCount} 紧缺</span>
            </strong>
          </div>
          <div class="v2-price-kpi">
            <span>星区综合价格指数</span>
            <strong class="v2-mono">${(latestIdxBp / 100).toFixed(1)}%</strong>
          </div>
          <div class="v2-price-kpi">
            <span>稳价机制调节次数</span>
            <strong class="v2-mono">${gateHits} 次</strong>
          </div>
        </div>
      </div>

      <div class="v2-card" style="margin-top:12px">
        <div class="v2-card-title" style="flex-wrap:wrap;gap:8px">
          <span>📈 ${orderedRows.length} 种全产业链物资 · 国内价 vs 国际伙伴价</span>
          <div class="v2-row" style="gap:5px;flex-wrap:wrap">
            ${CAT_TABS.map((c) => `
              <button type="button" class="v2-btn v2-btn-sm ${catFilter === c.id ? (isLord ? 'v2-btn-gold' : 'v2-btn-cyan') : 'v2-btn-ghost'}" data-prices-cat="${c.id}">${c.label}</button>
            `).join('')}
          </div>
        </div>

        <div class="v2-price-table-wrap">
          <table class="v2-table v2-price-table">
            <thead>
              <tr>
                <th>物资与基准价</th>
                <th>国内价 / 环比 / 走势</th>
                <th>国内供需与最低厂价</th>
                <th>国际伙伴价 / 价差</th>
                <th>关税 · 到岸买 / 离岸卖</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              ${filtered.map((r) => {
                const meta = COMMODITY_INFO[r.resource_id] || {
                  name: r.resource_id,
                  icon: '📦',
                  cat: r.category || 'raw',
                  catZh: r.category || '',
                };
                const domChgBp = num(r.domestic_change_bp, 0);
                const domVsBaseBp = num(r.domestic_vs_base_bp, 0);
                const domChgClass = domChgBp > 5 ? 'is-up' : domChgBp < -5 ? 'is-down' : 'is-flat';
                const netVal = num(r.domestic_net, 0);
                const netClass = netVal < -0.5 ? 'v2-bad' : netVal > 0.5 ? 'v2-good' : 'v2-muted';
                const firmStock = num(r.domestic_firm_stock, 0);
                const hasMinAsk = r.cheapest_firm_ask !== null && r.cheapest_firm_ask !== undefined;
                const impBp = num(r.import_tariff_bp, 0);
                const expBp = num(r.export_tariff_bp, 0);
                const impEmb = Boolean(r.import_embargo);
                const expEmb = Boolean(r.export_embargo);
                const spreadBp = r.dom_vs_intl_spread_bp;
                const intlChgBp = num(r.international_change_bp, 0);
                const intlChgClass = intlChgBp > 5 ? 'is-up' : intlChgBp < -5 ? 'is-down' : 'is-flat';

                const spreadBadge = spreadBp === null || spreadBp === undefined
                  ? ''
                  : `<span class="v2-price-delta ${spreadBp > 50 ? 'is-up' : spreadBp < -50 ? 'is-down' : 'is-flat'}">${spreadBp > 50 ? '国内贵' : spreadBp < -50 ? '国内低' : '持平'} ${fmtSignedBp(spreadBp)}</span>`;

                return `
                  <tr>
                    <td>
                      <div class="v2-price-name">
                        <span class="v2-price-ico">${meta.icon}</span>
                        <div>
                          <strong>${escapeHtml(meta.name)}</strong>
                          <div class="v2-muted" style="font-size:10px">${escapeHtml(meta.catZh)} · 基准 <span class="v2-mono">${fmt(r.base_price, 2)}</span></div>
                        </div>
                      </div>
                    </td>
                    <td>
                      <div class="v2-price-cell-flex">
                        <div>
                          <div class="v2-row" style="gap:5px;align-items:baseline">
                            <strong class="v2-mono v2-price-main">${fmt(r.domestic_price, 2)}</strong>
                            <span class="v2-price-delta ${domChgClass}">${fmtSignedBp(domChgBp)}</span>
                          </div>
                          <div class="v2-muted" style="font-size:10px">较基准 <span class="v2-mono">${fmtSignedBp(domVsBaseBp)}</span></div>
                        </div>
                        ${sparklineSvg(r.domestic_history, domAccent)}
                      </div>
                    </td>
                    <td>
                      <div class="v2-mono" style="font-size:11px">
                        供 ${fmt(r.domestic_supply, 0)} / 需 ${fmt(r.domestic_demand, 0)}
                        <span class="${netClass}" style="margin-left:4px">(${netVal >= 0 ? '+' : ''}${fmt(netVal, 0)})</span>
                      </div>
                      <div class="v2-muted" style="font-size:10px;margin-top:2px">
                        实库 <strong class="v2-mono" style="color:var(--v2-ink)">${fmt(firmStock, 0)}</strong>
                        ${hasMinAsk ? ` · 最低厂价 <strong class="v2-mono" style="color:${domAccent}">${fmt(r.cheapest_firm_ask, 2)}</strong> (${escapeHtml(r.cheapest_firm_name || '')})` : ''}
                      </div>
                    </td>
                    <td>
                      ${intlOpen ? `
                        <div class="v2-price-cell-flex">
                          <div>
                            <div class="v2-row" style="gap:5px;align-items:baseline">
                              <strong class="v2-mono v2-price-main" style="color:${intlAccent}">${fmt(r.international_price, 2)}</strong>
                              <span class="v2-price-delta ${intlChgClass}">${fmtSignedBp(intlChgBp)}</span>
                            </div>
                            <div style="margin-top:2px">${spreadBadge}</div>
                          </div>
                          ${sparklineSvg(r.international_history, intlAccent)}
                        </div>
                      ` : `
                        <div class="v2-price-locked">🔒 未开启</div>
                        <div class="v2-muted" style="font-size:10px">须签「互开市场条约」</div>
                      `}
                    </td>
                    <td>
                      ${intlOpen ? `
                        <div class="v2-mono" style="font-size:11px">
                          进 ${impEmb ? '<span class="v2-bad">🚫 禁运</span>' : `<strong style="color:#f59e0b">${fmt(r.corp_landed_import_price, 2)}</strong> <span class="v2-muted">(${fmtTariffBp(impBp)})</span>`}
                        </div>
                        <div class="v2-mono" style="font-size:11px;margin-top:2px">
                          出 ${expEmb ? '<span class="v2-bad">🚫 禁运</span>' : `<strong style="color:#34d399">${fmt(r.corp_net_export_price, 2)}</strong> <span class="v2-muted">(${fmtTariffBp(expBp)})</span>`}
                        </div>
                      ` : `
                        <div class="v2-mono v2-muted" style="font-size:11px">
                          预设进 ${impEmb ? '<span class="v2-bad">禁运</span>' : fmtTariffBp(impBp)}
                        </div>
                        <div class="v2-mono v2-muted" style="font-size:11px;margin-top:2px">
                          预设出 ${expEmb ? '<span class="v2-bad">禁运</span>' : fmtTariffBp(expBp)}
                        </div>
                      `}
                    </td>
                    <td>
                      ${isLord ? `
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-prices-goto="treasury" data-prices-cat-jump="${escapeHtml(meta.cat)}">调关税</button>
                      ` : `
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-cyan" data-prices-goto="supply">去下单</button>
                      `}
                    </td>
                  </tr>
                `;
              }).join('')}
            </tbody>
          </table>
        </div>
      </div>

      ${intlOpen && partners.length > 0 ? `
        <div class="v2-card" style="margin-top:12px">
          <div class="v2-card-title">
            <span>🌐 已签「互开市场条约」跨文明伙伴实时比价矩阵 (${partners.length} 个文明)</span>
            <span class="v2-muted" style="font-size:11px">单元格依次显示：伙伴当地价 · 含关税到岸买 / 离岸净卖</span>
          </div>
          <div class="v2-price-table-wrap">
            <table class="v2-table v2-price-table">
              <thead>
                <tr>
                  <th>物资</th>
                  <th>本国国内价</th>
                  ${partners.map((p) => `
                    <th>
                      <span class="v2-price-partner-dot" style="background:${escapeHtml(p.color || '#38bdf8')}"></span>
                      ${escapeHtml(p.polity_name)}
                    </th>
                  `).join('')}
                </tr>
              </thead>
              <tbody>
                ${filtered.map((r) => {
                  const meta = COMMODITY_INFO[r.resource_id] || { name: r.resource_id, icon: '📦' };
                  return `
                    <tr>
                      <td><strong>${meta.icon} ${escapeHtml(meta.name)}</strong></td>
                      <td class="v2-mono" style="color:${domAccent}"><strong>${fmt(r.domestic_price, 2)}</strong></td>
                      ${partners.map((p) => {
                        const lp = p.prices?.[r.resource_id];
                        const imp = p.landed_import?.[r.resource_id];
                        const exp = p.net_export?.[r.resource_id];
                        return `
                          <td class="v2-mono" style="font-size:11px">
                            <strong>${fmt(lp, 2)}</strong>
                            <div class="v2-muted" style="font-size:10px">进 ${fmt(imp, 2)} / 出 ${fmt(exp, 2)}</div>
                          </td>
                        `;
                      }).join('')}
                    </tr>
                  `;
                }).join('')}
              </tbody>
            </table>
          </div>
        </div>
      ` : `
        <div class="v2-card v2-price-gate-note" style="margin-top:12px">
          <div class="v2-row-between" style="flex-wrap:wrap;gap:10px">
            <div>
              <strong>🔒 跨文明国际比价尚未解锁</strong>
              <div class="v2-muted" style="font-size:12px;margin-top:3px">
                当前帝国处于纯国内产业闭环。太空领主在「星图疆域」探明其他星际文明，并在「列强外交」与对方签署「互开市场条约」后，此处将按文明实时展开各国物价、含税到岸买价与离岸净收价对照表。
              </div>
            </div>
            ${isLord ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-gold" data-prices-goto="diplomacy">前往列强外交 →</button>` : ''}
          </div>
        </div>
      `}
    </div>
  `;
}
