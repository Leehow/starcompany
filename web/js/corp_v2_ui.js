/**
 * StarCompany V2 · Chartered MegaCorp Industrial Tycoon UI
 * ---------------------------------------------------------------------
 * Genre Aesthetic: Precision Interstellar Engineering & Industrial Tycoon
 *   (Anno 1800 × IXION × Factorio — obsidian steel, blueprint grids,
 *    neon cyan & industrial amber instrumentation, tabular monospace readouts)
 *
 * Strict Architecture Invariant:
 *   ZERO gameplay/physics/cost/tariff math in frontend JS.
 *   All blueprint specs & BOM previews come straight from Rust `POST /api/v2/blueprint.preview`,
 *   and all tariff-inclusive prices & auction suggestions come straight from Rust `SeatView`.
 *
 * Exports:
 *   createCorpV2Ui(rootEl, { sendCmd, getView, onOpenOtherRole })
 *     -> { render(view, clock), setTab(tabId), getActiveTab(), destroy() }
 */

import { resLabel } from './lord_art.js';
import { morphHtml } from './dom_morph.js';
import { renderMarketPricesHtml } from './market_prices_panel.js';

const CORP_TABS = [
  { id: 'shipyard', label: '轨道船坞', title: '轨道造船泊位与四层工业产线', icon: 'shipyard' },
  { id: 'blueprints', label: '蓝图设计院', title: '本地异步蓝图设计沙盒（后端 Rust 实时验算）', icon: 'blueprints' },
  { id: 'orders', label: '军购与商单', title: '72h 国家军购招标与贵族商业/灰市订单', icon: 'orders' },
  { id: 'supply', label: '国内市场与并购', title: '国内闭环实体采购、跨星企业股权并购直供与星际条约贸易', icon: 'supply' },
  { id: 'prices', label: '物价行情', title: '国内与国际 10 种全产业链物资实时价格、涨跌幅、供需与跨文明比价', icon: 'prices' },
  { id: 'concessions', label: '矿权与政商', title: '星球开采权竞标与总督回扣博弈', icon: 'concessions' },
  { id: 'finance', label: '研发与财务', title: '项目制 R&D、帝国宪章与税务财报', icon: 'finance' },
];

/** Display metadata only (ZERO physics/cost/BOM constants in JS). */
const HULL_META = {
  corvette: { label: '护卫舰 Corvette', short: '护卫舰', role: '高速护屏翼' },
  destroyer: { label: '驱逐舰 Destroyer', short: '驱逐舰', role: '重型护屏驱逐' },
  cruiser: { label: '巡洋舰 Cruiser', short: '巡洋舰', role: '中坚战列主力' },
  battleship: { label: '战列舰 Battleship', short: '战列舰', role: '星区旗舰主炮' },
  mining: { label: '采矿船 Mining', short: '采矿船', role: '深空矿带采集' },
  freighter: { label: '货船 Freighter', short: '货船', role: '星际物流运输' },
  colony: { label: '殖民船 Colony', short: '殖民船', role: '边疆建城投送' },
};

const PROCESS_META = [
  { id: 'proc_budget_cast', label: '模压廉价', tag: '低成本铸造', accent: '#f59e0b' },
  { id: 'proc_standard', label: '标准工业', tag: '均衡稳态', accent: '#38bdf8' },
  { id: 'proc_precision_light', label: '精锻轻量', tag: '轻质高 Δv', accent: '#22d3ee' },
  { id: 'proc_mil_spec', label: '军规精工', tag: '高可靠精工', accent: '#34d399' },
];

const TIER_LOCK_TAGS = {
  thruster_tier: 'thruster_t3',
  armor_tier: 'armor_t3',
  automation_tier: 'automation_t3',
};

const COMMODITY_META = [
  { id: 'minerals', name: '基础矿物', factory: false },
  { id: 'energy', name: '能源电池', factory: false },
  { id: 'food', name: '战略粮食', factory: false },
  { id: 'rare_gas', name: '稀有星云气', factory: false },
  { id: 'alloys', name: '星舰合金', factory: true },
  { id: 'consumer_goods', name: '民用消费品', factory: true },
  { id: 'luxury_goods', name: '贵族奢侈品', factory: false },
  { id: 'composites', name: '复合材料', factory: true },
  { id: 'superconductors', name: '超导元件', factory: true },
  { id: 'armor_plate', name: '舰用装甲板', factory: true },
];

const STAGE_NAMES = ['1.龙骨铺设', '2.船体合拢', '3.舾装动力', '4.海试验收'];

const LOT_STATUS_ZH = {
  queued: '待开工',
  in_production: '船坞在建',
  delivered: '已交付',
  accepted: '已验收',
  defaulted: '违约',
};

const DISCIPLINE_ZH = {
  physics: '物理学',
  engineering: '工程学',
  society: '社会学',
};

function hullLabel(hullClass) {
  return HULL_META[hullClass]?.label || String(hullClass || '');
}

function corpDockIconSvg(kind) {
  const paths = {
    shipyard: '<path d="M3 20h18"/><path d="M5 20V8l7-4 7 4v12"/><path d="M9 20v-6h6v6"/><path d="M9 10h6"/>',
    blueprints: '<path d="M4 17 17 4l3 3L7 20H4v-3Z"/><path d="m14 7 3 3"/><path d="M3 7h4M3 11h2M13 20h7"/>',
    orders: '<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M9 8h6M9 12h6M9 16h4"/>',
    supply: '<circle cx="6" cy="12" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M8.3 10.9 15.7 7.1M8.3 13.1 15.7 16.9"/>',
    prices: '<path d="M3 19h18"/><path d="m4 15 5-5 4 3 7-7"/><path d="M16 6h4v4"/>',
    concessions: '<polygon points="12 3 20 8 17 20 7 20 4 8"/><path d="M4 8h16M12 3l-3 5 3 12 3-12Z"/>',
    finance: '<path d="M9 3h6M10 3v5.2L5.5 17a2.5 2.5 0 0 0 2.2 3.7h8.6a2.5 2.5 0 0 0 2.2-3.7L14 8.2V3"/><path d="M8.5 14h7"/>',
  };
  return `<svg viewBox="0 0 24 24" width="21" height="21" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.shipyard}</svg>`;
}

/** Precision CAD SVG blueprint silhouette for all 7 V2 hull classes */
function hullBlueprintSvg(hullClass, draft = {}, compact = false) {
  const proc = PROCESS_META.find((p) => p.id === draft.process_id) || PROCESS_META[1];
  const accent = proc.accent || '#38bdf8';
  const shapes = {
    corvette: 'M 42,58 L 94,42 L 195,47 L 268,68 L 278,75 L 268,82 L 195,103 L 94,108 L 42,92 L 54,75 Z',
    destroyer: 'M 36,52 L 96,35 L 208,42 L 284,64 L 296,75 L 284,86 L 208,108 L 96,115 L 36,98 L 48,75 Z',
    cruiser: 'M 28,44 L 88,28 L 210,34 L 292,58 L 308,75 L 292,92 L 210,116 L 88,122 L 28,106 L 44,75 Z',
    battleship: 'M 20,38 L 86,20 L 222,26 L 302,54 L 316,75 L 302,96 L 222,124 L 86,130 L 20,112 L 38,75 Z',
    mining: 'M 44,48 L 122,40 L 228,44 L 262,56 L 262,94 L 228,106 L 122,110 L 44,102 L 56,75 Z',
    freighter: 'M 34,46 L 106,38 L 244,40 L 280,58 L 280,92 L 244,110 L 106,112 L 34,104 L 46,75 Z',
    colony: 'M 32,50 L 98,30 L 226,32 L 288,60 L 296,75 L 288,90 L 226,118 L 98,120 L 32,100 L 46,75 Z',
  };
  const path = shapes[hullClass] || shapes.corvette;
  const thr = num(draft.thruster_tier, 1);
  const arm = num(draft.armor_tier, 1);
  const wpn = num(draft.weapon_tier, 1);
  const auto = num(draft.automation_tier, 0);

  return `<svg viewBox="0 0 336 150" style="width:100%;max-height:${compact ? '86px' : '155px'};display:block" aria-hidden="true">
    <line x1="8" y1="75" x2="328" y2="75" stroke="rgba(56,189,248,0.22)" stroke-dasharray="5 4"/>
    <path d="${path}" fill="rgba(14,35,56,0.78)" stroke="${accent}" stroke-width="${1.6 + arm * 0.45}"/>
    <path d="M 66,64 H 236 M 66,86 H 236" stroke="rgba(148,197,235,0.26)" stroke-width="1"/>
    ${[96, 136, 176, 216].map((x) => `<line x1="${x}" y1="48" x2="${x}" y2="102" stroke="rgba(56,189,248,0.18)"/>`).join('')}
    <polygon points="36,64 ${14 - thr * 4},75 36,86" fill="${accent}" opacity="${0.35 + thr * 0.18}"/>
    <circle cx="156" cy="75" r="${7 + auto * 2.2}" fill="rgba(56,189,248,${0.18 + auto * 0.16})" stroke="#7dd3fc" stroke-width="1.3"/>
    <circle cx="156" cy="75" r="3" fill="${auto >= 2 ? '#34d399' : '#38bdf8'}"/>
    ${wpn > 0 ? `<rect x="218" y="54" width="${14 + wpn * 5}" height="5" rx="2" fill="#f59e0b"/><rect x="218" y="91" width="${14 + wpn * 5}" height="5" rx="2" fill="#f59e0b"/>` : ''}
    ${compact ? '' : `
      <text x="14" y="18" fill="#7dd3fc" font-family="ui-monospace,monospace" font-size="10">CAD://HULL.${String(hullClass || 'corvette').toUpperCase()} · ${proc.label}</text>
      <text x="14" y="140" fill="#94a3b8" font-family="ui-monospace,monospace" font-size="9.5">THR T${thr} | ARM T${arm} | WPN T${wpn} | AUTO T${auto}</text>
    `}
  </svg>`;
}

function toList(x) {
  if (!x) return [];
  if (x instanceof Map) return Array.from(x.values());
  if (Array.isArray(x)) return x;
  if (typeof x === 'object') return Object.values(x);
  return [];
}

function toMap(x, idKey = 'id') {
  const m = new Map();
  if (!x) return m;
  if (Array.isArray(x)) {
    for (const v of x) if (v && v[idKey] != null) m.set(String(v[idKey]), v);
  } else if (typeof x === 'object') {
    for (const [k, v] of Object.entries(x)) {
      if (v && typeof v === 'object') m.set(String(v[idKey] ?? k), v);
    }
  }
  return m;
}

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function fmt(v, digits = 0) {
  const n = num(v, 0);
  if (Math.abs(n) >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (Math.abs(n) >= 10_000) return `${(n / 1_000).toFixed(1)}k`;
  return n.toFixed(digits);
}

function fmtBp(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function formatLocation(loc, systemsMap) {
  if (!loc) return '公司总部仓库';
  if (typeof loc === 'string') {
    if (loc.startsWith('system:')) {
      const id = loc.slice(7);
      return `星系仓库 · ${systemsMap.get(id)?.name || id}`;
    }
    if (loc.startsWith('depot:')) {
      const id = loc.slice(6);
      return `战略库节点 · ${systemsMap.get(id)?.name || id}`;
    }
    if (loc.startsWith('in_transit:')) {
      const body = loc.slice(11);
      const [from, to] = body.split('->');
      return `航道运输 (${systemsMap.get(from)?.name || from} → ${systemsMap.get(to)?.name || to})`;
    }
    if (loc === 'trade_gate') return '跨星区贸易门';
    return systemsMap.get(loc)?.name || loc;
  }
  if (loc.kind === 'system' || loc.system) {
    const id = loc.system || loc.id || loc.value || '';
    return `星系仓库 · ${systemsMap.get(id)?.name || id}`;
  }
  if (loc.kind === 'depot' || loc.depot) {
    const id = loc.depot || loc.id || '';
    return `战略库节点 · ${systemsMap.get(id)?.name || id}`;
  }
  if (loc.kind === 'in_transit' || loc.in_transit) {
    const t = loc.in_transit || loc;
    return `航道运输 (${systemsMap.get(t.from)?.name || t.from} → ${systemsMap.get(t.to)?.name || t.to})`;
  }
  if (loc.kind === 'trade_gate') return '跨星区贸易门';
  return String(loc);
}

function parseConcessionStatus(st) {
  const map = {
    active: { label: '正常采掘运营', cls: 'v2-pill-good' },
    suspended_blockade: { label: '⛔ 封锁停产·租期顺延', cls: 'v2-pill-warn' },
    suspended_revolt: { label: '⚔ 叛乱停产·免违约', cls: 'v2-pill-danger' },
    depleted: { label: '矿脉枯竭·退保证金', cls: 'v2-pill' },
    expired: { label: '租期届满', cls: 'v2-pill' },
    revoked: { label: '已收回特许', cls: 'v2-pill-danger' },
  };
  return map[st] || { label: String(st || '运营中'), cls: 'v2-pill' };
}

function bpMeetsTender(bp, t) {
  const minArm = num(t.min_armor_milli ?? t.spec?.min_armor_milli);
  const minFire = num(t.min_firepower_milli ?? t.spec?.min_firepower_milli);
  const minDv = num(t.min_delta_v_milli ?? t.spec?.min_delta_v_milli);
  const maxCrew = num(t.max_crew_nominal ?? t.spec?.max_crew_nominal, 0);
  const arm = num(bp.armor_milli ?? bp.specs?.armor_milli);
  const fire = num(bp.firepower_milli ?? bp.specs?.firepower_milli);
  const dv = num(bp.delta_v_milli ?? bp.specs?.delta_v_milli);
  const crew = num(bp.crew_nominal ?? bp.specs?.crew_nominal);
  return arm >= minArm && fire >= minFire && dv >= minDv && (maxCrew === 0 || crew <= maxCrew);
}

function normalizeCorpView(view) {
  const galaxy = view?.galaxy || {};
  const systemsMap = toMap(galaxy.systems || view?.systems, 'id');
  const planetsMap = toMap(galaxy.planets || view?.planets, 'id');
  const depositsMap = toMap(galaxy.deposits || view?.deposits, 'id');

  for (const sys of systemsMap.values()) {
    if (Array.isArray(sys.planets)) {
      for (const p of sys.planets) {
        if (!p?.id) continue;
        planetsMap.set(String(p.id), p);
        for (const dep of p.deposits || []) {
          if (dep?.id) depositsMap.set(String(dep.id), dep);
        }
      }
    }
  }

  const politiesMap = toMap(view?.polities, 'id');
  const corp =
    view?.corp ||
    view?.my_corp ||
    (view?.player_corp_id ? view?.corps?.[view.player_corp_id] : null) ||
    toList(view?.corps)[0] ||
    {};

  const hostPolityId = corp.host_polity_id || view?.player_polity_id || '';
  const hostPolity = view?.host_polity || view?.polity || politiesMap.get(hostPolityId) || {};
  const fiscal = view?.fiscal || hostPolity?.fiscal || {};

  const tariffs = {};
  if (Array.isArray(fiscal.tariffs)) {
    for (const row of fiscal.tariffs) {
      if (row?.resource_id) tariffs[row.resource_id] = row;
    }
  } else if (fiscal.tariffs && typeof fiscal.tariffs === 'object') {
    Object.assign(tariffs, fiscal.tariffs);
  } else if (view?.tariffs && typeof view.tariffs === 'object') {
    Object.assign(tariffs, view.tariffs);
  }

  const markets = view?.markets || {};
  const marketRowsMap = toMap(markets.rows, 'resource_id');
  const domMarket = markets.domestic?.[hostPolityId] || markets.domestic_mine || view?.domestic_market || {};
  const intlMarket = markets.international || view?.international_market || {};

  const contracts = view?.contracts || {};
  const tenders = toList(contracts.tenders);
  const procurements = toList(contracts.procurements);
  const auctions = toList(contracts.auctions);
  const concessions = toList(contracts.concessions);

  const gov = view?.governance || {};
  const kickbacks = toList(gov.active_kickbacks || view?.active_kickbacks);
  const houseDeals = toList(gov.active_house_deals || view?.active_house_deals);

  const cash =
    corp.cash ??
    view?.cash ??
    view?.corp_cash ??
    view?.my_cash ??
    view?.balances?.corp ??
    0;

  const unlockedTags = new Set(Array.isArray(corp.unlocked_tags) ? corp.unlocked_tags : []);

  const rawInv = corp.stocks || view?.inventory || view?.corp_inventory || view?.assets?.stocks || [];
  const warehouses = new Map();
  const freeRawTotals = new Map();
  if (Array.isArray(rawInv)) {
    for (const entry of rawInv) {
      if (!entry) continue;
      const locLabel = formatLocation(entry.location_label || entry.location || entry.location_id, systemsMap);
      const itemId = entry.item_id || entry.item?.item_id || entry.resource_id || 'unknown';
      const qty = num(entry.quantity ?? entry.amount, 0);
      const lien = entry.lien_contract_id || entry.lien || null;
      const list = warehouses.get(locLabel) || [];
      list.push({
        item: itemId,
        process: entry.process_id || entry.item?.process_id || null,
        qty,
        lien,
      });
      warehouses.set(locLabel, list);
      if (!lien && !entry.process_id) {
        freeRawTotals.set(itemId, (freeRawTotals.get(itemId) || 0) + qty);
      }
    }
  } else if (rawInv && typeof rawInv === 'object') {
    for (const [k, v] of Object.entries(rawInv)) {
      if (typeof v === 'number') {
        const list = warehouses.get('总部主仓库') || [];
        list.push({ item: k, process: null, qty: v, lien: null });
        warehouses.set('总部主仓库', list);
        freeRawTotals.set(k, (freeRawTotals.get(k) || 0) + v);
      } else if (v && typeof v === 'object') {
        const locLabel = formatLocation(k, systemsMap);
        const list = warehouses.get(locLabel) || [];
        for (const [itemId, qty] of Object.entries(v)) {
          const qn = num(qty, 0);
          list.push({ item: itemId, process: null, qty: qn, lien: null });
          freeRawTotals.set(itemId, (freeRawTotals.get(itemId) || 0) + qn);
        }
        warehouses.set(locLabel, list);
      }
    }
  }

  return {
    raw: view || {},
    day: num(view?.day ?? view?.clock?.day, 0),
    corp,
    cash: num(cash, 0),
    unlockedTags,
    hostPolityId,
    hostPolity,
    charter: view?.charter || {},
    tariffs,
    marketRowsMap,
    interstellarMarketOpen: Boolean(markets.interstellar_market_open),
    openMarketPartners: Array.isArray(markets.open_market_partners) ? markets.open_market_partners : [],
    domesticFirms: Array.isArray(markets.domestic_firms) ? markets.domestic_firms : [],
    markets,
    domMarket,
    intlMarket,
    systemsMap,
    planetsMap,
    depositsMap,
    blueprints: toList(corp.blueprints),
    shipyardJobs: toList(corp.shipyard_jobs),
    factoryJobs: toList(corp.factory_jobs),
    rdProjects: toList(corp.rd_projects),
    filings: toList(corp.recent_filings || corp.filings),
    tenders,
    procurements,
    auctions,
    concessions,
    kickbacks,
    houseDeals,
    warehouses,
    freeRawTotals,
    postings: toList(view?.recent_postings || view?.ledger?.recent_postings),
    shippingCost: num(fiscal.shipping_cost_per_hop_milli ?? view?.rules_cfg?.shipping_cost_per_hop_milli, 120) / 1000,
  };
}

export function createCorpV2Ui(rootEl, { sendCmd, getView, onOpenOtherRole } = {}) {
  let activeTab = 'shipyard';
  let lastView = null;
  let pendingRender = false;
  let destroyed = false;

  // Persistent local asynchronous Blueprint Drafting Sandbox state (specs strictly fetched from Rust!)
  const bpDraft = {
    name: '天枢 MK-I 高自动化护卫舰',
    hull_class: 'corvette',
    thruster_tier: 1,
    armor_tier: 1,
    weapon_tier: 1,
    automation_tier: 1,
    process_id: 'proc_standard',
  };

  let bpPreviewSpecs = null;
  let bpPreviewKey = '';
  let bpPreviewError = '';
  let previewSeq = 0;

  let factoryItem = 'alloys';
  let factoryQty = 20;
  let selectedPartnerId = '';
  let firmSectorFilter = 'all';
  let pricesCategoryFilter = 'all';
  const tradeQtys = new Map();
  let charterDraft = null;

  rootEl.innerHTML = `
    <div class="v2-shell">
      <nav class="v2-dock" data-corp-dock aria-label="垄断公司主指挥坞"></nav>
      <section class="v2-stage" data-corp-stage></section>
    </div>
  `;

  const dockEl = rootEl.querySelector('[data-corp-dock]');
  const stageEl = rootEl.querySelector('[data-corp-stage]');

  function bpDraftKey() {
    return [
      bpDraft.hull_class,
      bpDraft.thruster_tier,
      bpDraft.armor_tier,
      bpDraft.weapon_tier,
      bpDraft.automation_tier,
      bpDraft.process_id,
    ].join('|');
  }

  /** Fetch authoritative pure-integer FrozenShipSpecs from Rust `POST /api/v2/blueprint.preview`. */
  async function requestBlueprintPreview() {
    const key = bpDraftKey();
    if (key === bpPreviewKey && bpPreviewSpecs) return;
    const mySeq = ++previewSeq;
    bpPreviewError = '';
    try {
      const res = await fetch('/api/v2/blueprint.preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify({
          hull_class: bpDraft.hull_class,
          thruster_tier: bpDraft.thruster_tier,
          armor_tier: bpDraft.armor_tier,
          weapon_tier: bpDraft.weapon_tier,
          automation_tier: bpDraft.automation_tier,
          process_id: bpDraft.process_id,
        }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      if (destroyed || mySeq !== previewSeq) return;
      bpPreviewSpecs = data;
      bpPreviewKey = key;
      if (activeTab === 'blueprints') renderCurrentTab(true);
    } catch (err) {
      if (destroyed || mySeq !== previewSeq) return;
      bpPreviewError = err?.message || '后端验算暂不可用';
      if (activeTab === 'blueprints') renderCurrentTab(true);
    }
  }

  function isUserEditing() {
    const ae = document.activeElement;
    if (!ae || !stageEl.contains(ae)) return false;
    return ae.tagName === 'INPUT' || ae.tagName === 'SELECT' || ae.tagName === 'TEXTAREA';
  }

  function renderDock(ctx) {
    const openOrders =
      ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted').length +
      ctx.houseDeals.length;
    const urgentConcessions = ctx.kickbacks.length + ctx.auctions.length;
    const supplyAlert = num(ctx.corp.wages_payable) > 0 || num(ctx.corp.dividend_payable) > 0 ? 1 : 0;
    const financeAlert =
      (ctx.corp.receivership_active ? 1 : 0) +
      (num(ctx.corp.dividend_payable) > 0 ? 1 : 0) +
      (num(ctx.corp.wages_payable) > 0 ? 1 : 0) +
      (ctx.charter?.pending_proposal?.proposer?.kind === 'lord' ? 1 : 0);

    const badges = {
      orders: openOrders,
      supply: supplyAlert,
      concessions: urgentConcessions,
      finance: financeAlert,
    };

    morphHtml(dockEl, CORP_TABS.map((t) => `
      <button type="button" class="v2-dock-btn ${activeTab === t.id ? 'is-active' : ''}" data-tab="${t.id}" title="${escapeHtml(t.title)}">
        ${corpDockIconSvg(t.icon)}
        <span>${t.label}</span>
        ${badges[t.id] > 0 ? `<span class="v2-dock-badge">${badges[t.id]}</span>` : ''}
      </button>
    `).join(''));
  }

  // ==================== TAB 1: ORBITAL SHIPYARD ====================
  function renderShipyardTab(ctx) {
    const bays = Math.max(1, num(ctx.corp.shipyard_bays, 2));
    const jobs = ctx.shipyardJobs;
    const laborPerBay = num(ctx.corp.labor_per_day_per_bay, 40);

    const queuedLots = [];
    for (const c of ctx.procurements) {
      if (!c.seller_is_player_corp || c.status !== 'active') continue;
      for (const lot of c.lots || []) {
        if (lot.status === 'queued') {
          queuedLots.push({ contract: c, lot });
        }
      }
    }

    const slots = [];
    for (let i = 0; i < bays; i++) {
      const job = jobs[i] || null;
      if (job) {
        const bp = ctx.blueprints.find((b) => b.id === job.blueprint_id);
        const pct = Math.min(100, Math.round((num(job.completed_labor) / Math.max(1, num(job.total_labor, 1))) * 100));
        const stageIdx = Math.min(3, Math.max(0, num(job.stage_index, Math.floor(pct / 25))));
        slots.push(`
          <div class="v2-bay-card">
            <div class="v2-between">
              <strong class="v2-mono" style="color:#7dd3fc">BAY-0${i + 1} · ${escapeHtml(bp?.name || job.blueprint_id)}</strong>
              <span class="v2-pill ${job.contract_id ? 'v2-pill-cyan' : job.house_deal_id ? 'v2-pill-purple' : 'v2-pill-good'}">
                ${job.contract_id ? `军购单 ${escapeHtml(job.contract_id)}` : job.house_deal_id ? '贵族订单' : '商业自造'}
              </span>
            </div>
            ${hullBlueprintSvg(bp?.hull_class || 'corvette', bp || {}, true)}
            <div class="v2-stage-steps">
              ${STAGE_NAMES.map((name, idx) => `<div class="v2-stage-step ${idx < stageIdx ? 'is-done' : idx === stageIdx ? 'is-now' : ''}">${name}</div>`).join('')}
            </div>
            <div>
              <div class="v2-between" style="font-size:11.5px;margin-bottom:3px">
                <span class="v2-mono">工时进度 ${num(job.completed_labor)} / ${num(job.total_labor)} h</span>
                <strong class="v2-mono v2-cyan">${pct}%</strong>
              </div>
              <div class="v2-bar"><div class="v2-bar-fill" style="width:${pct}%"></div></div>
            </div>
            <div class="v2-between v2-muted" style="font-size:11px">
              <span>已付 BOM：<b class="v2-mono">${fmt(job.bom_cost_paid, 1)}</b></span>
              <span>船坞星系：${escapeHtml(ctx.systemsMap.get(job.system_id)?.name || job.system_id || '总部')}</span>
            </div>
          </div>
        `);
      } else {
        slots.push(`
          <div class="v2-bay-card is-idle">
            <div class="v2-between">
              <strong class="v2-mono v2-muted">BAY-0${i + 1} · STANDBY</strong>
              <span class="v2-pill">空闲泊位</span>
            </div>
            <div style="padding:24px 0;text-align:center;color:var(--v2-muted);font-size:12px">
              泊位待命 · 日产能 <b class="v2-mono">${laborPerBay} h/日</b><br>可在下方一键排产军购批次或商业船体
            </div>
          </div>
        `);
      }
    }

    morphHtml(stageEl, `
      <div class="v2-photo-stage" data-morph-key="corp-shipyard">
        <img class="v2-photo-stage-bg" src="assets/drydock_vista_bg.jpg" alt="轨道造船坞全景" decoding="sync">
        <div class="v2-photo-stage-scrim"></div>
        <div class="v2-photo-stage-body v2-between">
          <div>
            <div class="v2-mono" style="font-size:11px;color:#38bdf8;letter-spacing:.12em">ORBITAL SHIPYARD TELEMETRY // HQ ${escapeHtml(ctx.systemsMap.get(ctx.corp.hq_system_id)?.name || ctx.corp.hq_system_id || 'SECTOR-01')}</div>
            <h2 class="v2-mono" style="margin:4px 0;font-size:21px;color:#f0f9ff">🏭 轨道造船坞与四层精密工业链</h2>
            <p style="margin:0;color:#cbd5e1;font-size:12.5px">多批次并行排产（解除同合同单艘限制）· 扩建泊位资本化按 24 月折旧 · 严守实体仓库物料与军购留置权。</p>
          </div>
          <div class="v2-row">
            <div class="v2-stat-box"><span>泊位占用</span><strong class="v2-cyan">${jobs.length} / ${bays}</strong></div>
            <div class="v2-stat-box"><span>单坞日工时</span><strong>${laborPerBay} h/d</strong></div>
            <div class="v2-stat-box"><span>累计交付</span><strong class="v2-good">${num(ctx.corp.total_deliveries, 0)} 艘</strong></div>
            <button type="button" class="v2-btn v2-btn-amber" data-cmd="expand_shipyard_bay">＋ 扩建船坞泊位 (1200 Capex)</button>
          </div>
        </div>
      </div>

      <div class="v2-card">
        <div class="v2-card-title"><span>ACTIVE DRYDOCK BAYS · 实时造船泊位 (${jobs.length}/${bays})</span></div>
        <div class="v2-grid-2">${slots.join('')}</div>
      </div>

      <div class="v2-grid-2">
        <div class="v2-card">
          <div class="v2-card-title"><span>⚡ 快捷排产台（在手军单批次 &amp; 商业船体）</span></div>
          ${queuedLots.length > 0 ? `
            <div class="v2-col" style="margin-bottom:12px">
              <div class="v2-mono v2-cyan" style="font-size:11px">待开工国家军购批次 (${queuedLots.length})</div>
              ${queuedLots.map(({ contract, lot }) => `
                <div class="v2-between" style="padding:8px 10px;border-radius:6px;background:rgba(56,189,248,0.08);border:1px solid rgba(56,189,248,0.28)">
                  <div>
                    <strong class="v2-mono">${escapeHtml(lot.lot_id)}</strong> · ${escapeHtml(hullLabel(contract.hull_class))}
                    <div class="v2-muted" style="font-size:11px">单价 ${fmt(lot.unit_price)} · 蓝图 ${escapeHtml(contract.blueprint_id || '需匹配')}</div>
                  </div>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary"
                    data-launch-build="${escapeHtml(contract.blueprint_id || ctx.blueprints[0]?.id || '')}"
                    data-contract="${escapeHtml(contract.id)}"
                    data-lot="${escapeHtml(lot.lot_id)}">排产开工</button>
                </div>
              `).join('')}
            </div>
          ` : ''}

          <div class="v2-mono v2-muted" style="font-size:11px;margin-bottom:6px">商业现货排产（已定型企业蓝图 ${ctx.blueprints.length} 款）</div>
          ${ctx.blueprints.length === 0 ? '<div class="v2-empty">尚未定型蓝图，请前往「蓝图设计院」设计并发布首款舰船蓝图。</div>' : `
            <div class="v2-col">
              ${ctx.blueprints.map((bp) => `
                <div class="v2-between" style="padding:7px 10px;border-radius:6px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
                  <div>
                    <strong>${escapeHtml(bp.name)}</strong>
                    <span class="v2-pill" style="margin-left:5px">${escapeHtml(HULL_META[bp.hull_class]?.short || bp.hull_class)}</span>
                    <div class="v2-mono v2-muted" style="font-size:11px">成本 ~${fmt(bp.estimated_cost ?? bp.specs?.estimated_cost)} · 舰员 ${bp.crew_nominal ?? bp.specs?.crew_nominal} · Δv ${fmt(num(bp.delta_v_milli ?? bp.specs?.delta_v_milli), 0)} m/s</div>
                  </div>
                  <button type="button" class="v2-btn v2-btn-sm" data-launch-build="${escapeHtml(bp.id)}">自造 1 艘</button>
                </div>
              `).join('')}
            </div>
          `}
        </div>

        <div class="v2-card">
          <div class="v2-card-title"><span>⚙ L1 / L2 精密工业加工产线</span><span class="v2-mono">${ctx.factoryJobs.length} 条在制</span></div>
          <form class="v2-row" data-form-factory style="margin-bottom:12px">
            <select class="v2-select" name="item_id" style="flex:1">
              ${COMMODITY_META.filter((c) => c.factory).map((c) => `<option value="${c.id}" ${factoryItem === c.id ? 'selected' : ''}>${c.name}</option>`).join('')}
            </select>
            <input class="v2-input v2-mono" name="quantity" type="number" min="1" max="50" step="1" value="${Math.min(50, factoryQty)}" style="width:82px" title="单次加工上限 50 单位">
            <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">下达加工单</button>
          </form>
          ${ctx.factoryJobs.length === 0 ? '<div class="v2-empty">加工产线空闲。可将基础矿物与能源精炼为星舰合金、复合材料、超导元件与舰用装甲板（单批 1–50）。</div>' : `
            <div class="v2-col">
              ${ctx.factoryJobs.map((j) => {
                const pct = Math.min(100, Math.round((num(j.completed_labor) / Math.max(1, num(j.total_labor, 1))) * 100));
                return `
                  <div style="padding:8px 10px;border-radius:6px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border)">
                    <div class="v2-between" style="font-size:12px;margin-bottom:4px">
                      <strong>${escapeHtml(resLabel(j.item_id))} × ${j.quantity}</strong>
                      <span class="v2-mono v2-cyan">${pct}% (${j.completed_labor}/${j.total_labor}h)</span>
                    </div>
                    <div class="v2-bar"><div class="v2-bar-fill is-good" style="width:${pct}%"></div></div>
                  </div>
                `;
              }).join('')}
            </div>
          `}
        </div>
      </div>
    `);
  }

  // ==================== TAB 2: ASYNC BLUEPRINT SANDBOX (PURE RUST PREVIEW) ====================
  function renderBlueprintsTab(ctx) {
    // Clamp locked T3 tiers automatically if tech not yet unlocked
    for (const [field, tag] of Object.entries(TIER_LOCK_TAGS)) {
      if (bpDraft[field] === 3 && !ctx.unlockedTags.has(tag)) {
        bpDraft[field] = 2;
      }
    }

    const wantKey = bpDraftKey();
    if (wantKey !== bpPreviewKey || !bpPreviewSpecs) {
      requestBlueprintPreview();
    }
    const specs = wantKey === bpPreviewKey ? bpPreviewSpecs : null;
    const matchingRfqs = ctx.tenders.filter(
      (t) => (t.status === 'open' || t.status === 'corp_quoted') && (t.hull_class || t.spec?.hull_class) === bpDraft.hull_class,
    );

    const tierConfigs = [
      { key: 'thruster_tier', label: '推进器等级 (Δv & 机动)', hint: '提升比冲与续航 Δv（T3 需研发解锁）', levels: [1, 2, 3], lockTag: 'thruster_t3' },
      { key: 'armor_tier', label: '复合装甲等级 (护甲 & 耐久)', hint: '显著增强耐久但增加干重（T3 需研发解锁）', levels: [1, 2, 3], lockTag: 'armor_t3' },
      { key: 'weapon_tier', label: '武备火力等级 (输出 & 穿甲)', hint: '拉升单舰火力与穿甲系数', levels: [1, 2, 3], lockTag: null },
      { key: 'automation_tier', label: '自动化航电 (减员核心!)', hint: '每级 -15% 舰员，消耗超导元件（T3 需研发解锁）', levels: [0, 1, 2, 3], lockTag: 'automation_t3' },
    ];

    morphHtml(stageEl, `
      <div class="v2-photo-stage" data-morph-key="corp-blueprints" style="min-height:130px">
        <img class="v2-photo-stage-bg" src="assets/blueprint_hangar_bg.jpg" alt="蓝图设计院" decoding="sync">
        <div class="v2-photo-stage-scrim"></div>
        <div class="v2-photo-stage-body v2-between">
          <div>
            <span class="v2-pill v2-pill-good">⚡ RUST AUTHORITATIVE CAD · 后端纯整数实时验算（零前端估算）</span>
            <h2 class="v2-mono" style="margin:6px 0 2px;font-size:20px;color:#e0f2fe">📐 蓝图设计院 · 物理定点冻结与自动化减员</h2>
            <p style="margin:0;color:#cbd5e1;font-size:12.5px">右侧全部工程参数、BOM 与造价均由后端 Rust 内核实时计算返回，与定型冻结指标 100% 比特级一致。</p>
          </div>
        </div>
      </div>

      <div class="v2-split-main">
        <form class="v2-card" data-form-blueprint>
          <div class="v2-card-title"><span>1. 船体、组件等级与工艺配方配置</span></div>
          <div class="v2-field" style="margin-bottom:12px">
            <label>蓝图代号</label>
            <input class="v2-input v2-mono" name="name" data-bp-field="name" value="${escapeHtml(bpDraft.name)}" required>
          </div>

          <div class="v2-field" style="margin-bottom:12px">
            <label>舰体级别 (Hull Class)</label>
            <div class="v2-grid-4" style="grid-template-columns:repeat(auto-fit,minmax(125px,1fr))">
              ${Object.entries(HULL_META).map(([id, h]) => `
                <button type="button" class="v2-btn ${bpDraft.hull_class === id ? 'v2-btn-primary' : ''}" style="flex-direction:column;align-items:flex-start;padding:8px 10px" data-bp-hull="${id}">
                  <span>${h.short}</span>
                  <small style="font-weight:400;opacity:.75;font-size:10.5px">${h.role}</small>
                </button>
              `).join('')}
            </div>
          </div>

          <div class="v2-grid-2" style="margin-bottom:12px">
            ${tierConfigs.map((item) => `
              <div style="padding:10px;border-radius:7px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border)">
                <div class="v2-between" style="margin-bottom:6px">
                  <strong style="font-size:12px">${item.label}</strong>
                  <span class="v2-mono v2-cyan">Tier ${bpDraft[item.key]}</span>
                </div>
                <div class="v2-seg" style="width:100%">
                  ${item.levels.map((lv) => {
                    const locked = lv === 3 && item.lockTag && !ctx.unlockedTags.has(item.lockTag);
                    return `<button type="button" class="${bpDraft[item.key] === lv ? 'is-active' : ''}" data-bp-tier="${item.key}" data-tier-val="${lv}" ${locked ? 'disabled title="需先在「研发与财务」完成对应课题解锁"' : ''}>${locked ? '🔒T3' : `T${lv}`}</button>`;
                  }).join('')}
                </div>
                <small class="v2-muted" style="display:block;margin-top:4px;font-size:11px">${item.hint}</small>
              </div>
            `).join('')}
          </div>

          <div class="v2-field" style="margin-bottom:14px">
            <label>精密制造工艺配方 (Process Recipe)</label>
            <div class="v2-grid-4">
              ${PROCESS_META.map((pr) => `
                <button type="button" class="v2-btn ${bpDraft.process_id === pr.id ? 'v2-btn-primary' : ''}" style="flex-direction:column;padding:8px" data-bp-proc="${pr.id}">
                  <span>${pr.label}</span>
                  <small class="v2-mono" style="font-size:10px;opacity:.8">${pr.tag}</small>
                </button>
              `).join('')}
            </div>
          </div>

          <div class="v2-between">
            <span class="v2-muted" style="font-size:12px">所有参数提交后端后立即与当前 Rust 预览值一致地冻结存档。</span>
            <button type="submit" class="v2-btn v2-btn-primary v2-btn-lg">💾 定型发布蓝图 (SaveBlueprint)</button>
          </div>
        </form>

        <!-- Right: Pure-Rust Authoritative CAD Telemetry -->
        <div class="v2-col">
          <div class="v2-blueprint-preview-box" data-rust-bp-preview>
            ${hullBlueprintSvg(bpDraft.hull_class, bpDraft, false)}
            ${specs ? `
              <div class="v2-stat-grid">
                <div class="v2-stat-box"><span>干重 / 湿重</span><strong data-spec-mass>${fmt(num(specs.dry_mass_milli) / 1000, 0)} / ${fmt(num(specs.wet_mass_milli) / 1000, 0)} t</strong></div>
                <div class="v2-stat-box"><span>齐氏 Δv / 加速度</span><strong class="v2-cyan" data-spec-dv>${num(specs.delta_v_milli)} m/s</strong></div>
                <div class="v2-stat-box"><span>装甲 / 耐久</span><strong data-spec-armor>${fmt(num(specs.armor_milli) / 1000, 1)} / ${fmt(num(specs.max_hp_milli) / 1000, 0)}</strong></div>
                <div class="v2-stat-box"><span>火力 / 穿甲</span><strong class="v2-warn" data-spec-fire>${fmt(num(specs.firepower_milli) / 1000, 1)} / ${fmt(num(specs.penetration_milli) / 1000, 1)}</strong></div>
                <div class="v2-stat-box"><span>工程可靠度</span><strong class="v2-good">${fmtBp(specs.reliability_bp)}</strong></div>
                <div class="v2-stat-box"><span>满编 / 最低舰员</span><strong class="v2-cyan" data-spec-crew>${specs.crew_nominal} / ${specs.crew_min} 人</strong></div>
                <div class="v2-stat-box"><span>自动化减员</span><strong class="v2-good">-${fmtBp(specs.automation_bp)}</strong></div>
                <div class="v2-stat-box"><span>参考造价 / 工时</span><strong class="v2-warn" data-spec-cost>${fmt(specs.estimated_cost, 1)} · ${specs.labor_hours}h</strong></div>
              </div>
              <div style="font-size:11.5px;padding-top:6px;border-top:1px solid rgba(56,189,248,0.2)">
                <span class="v2-muted">Rust 权威 BOM：</span>
                <span class="v2-mono">${Object.entries(specs.material_bom || {}).map(([k, v]) => `${resLabel(k)} ${fmt(v, 1)}`).join(' · ')} · 日补给 ${fmt(num(specs.supply_per_day_milli) / 1000, 2)}</span>
              </div>
            ` : `
              <div class="v2-empty" style="padding:20px 10px">${bpPreviewError ? `⚠ 后端验算失败：${escapeHtml(bpPreviewError)}` : '⏳ 正在向 Rust 内核请求权威工程验算...'}</div>
            `}
          </div>

          ${matchingRfqs.length > 0 && specs ? `
            <div class="v2-card">
              <div class="v2-card-title"><span>✓ 同级领主招标达标校验（纯 Rust 规格比对）</span></div>
              ${matchingRfqs.map((r) => {
                const minArm = num(r.min_armor_milli ?? r.spec?.min_armor_milli);
                const minFire = num(r.min_firepower_milli ?? r.spec?.min_firepower_milli);
                const minDv = num(r.min_delta_v_milli ?? r.spec?.min_delta_v_milli);
                const maxCrew = num(r.max_crew_nominal ?? r.spec?.max_crew_nominal, 0);
                const okArm = num(specs.armor_milli) >= minArm;
                const okFire = num(specs.firepower_milli) >= minFire;
                const okDv = num(specs.delta_v_milli) >= minDv;
                const okCrew = maxCrew === 0 || num(specs.crew_nominal) <= maxCrew;
                return `
                  <div style="font-size:12px;padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.26);margin-bottom:6px">
                    <strong>${escapeHtml(r.title)}</strong>
                    <div class="v2-row" style="margin-top:4px;font-size:11px">
                      <span class="v2-pill ${okArm ? 'v2-pill-good' : 'v2-pill-danger'}">${okArm ? '✓' : '✗'} 装甲≥${fmt(minArm / 1000, 1)}</span>
                      <span class="v2-pill ${okFire ? 'v2-pill-good' : 'v2-pill-danger'}">${okFire ? '✓' : '✗'} 火力≥${fmt(minFire / 1000, 1)}</span>
                      <span class="v2-pill ${okDv ? 'v2-pill-good' : 'v2-pill-danger'}">${okDv ? '✓' : '✗'} Δv≥${minDv}</span>
                      <span class="v2-pill ${okCrew ? 'v2-pill-good' : 'v2-pill-danger'}">${okCrew ? '✓' : '✗'} 舰员≤${maxCrew || '不限'}</span>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          ` : ''}
        </div>
      </div>

      <!-- Saved Blueprint Library -->
      <div class="v2-card">
        <div class="v2-card-title"><span>📚 已定型冻结蓝图库 (${ctx.blueprints.length} 款)</span></div>
        ${ctx.blueprints.length === 0 ? '<div class="v2-empty">尚未定型任何蓝图。请在上方点击「定型发布蓝图」。</div>' : `
          <div class="v2-grid-3">
            ${ctx.blueprints.map((bp) => `
              <div class="v2-bay-card">
                <div class="v2-between">
                  <strong style="color:#e0f2fe">${escapeHtml(bp.name)}</strong>
                  <span class="v2-pill v2-pill-cyan">${escapeHtml(HULL_META[bp.hull_class]?.short || bp.hull_class)}</span>
                </div>
                ${hullBlueprintSvg(bp.hull_class, bp, true)}
                <div class="v2-mono" style="font-size:11.5px;color:#cbd5e1">
                  装甲 ${fmt(num(bp.armor_milli ?? bp.specs?.armor_milli) / 1000, 1)} · 火力 ${fmt(num(bp.firepower_milli ?? bp.specs?.firepower_milli) / 1000, 1)} · Δv ${num(bp.delta_v_milli ?? bp.specs?.delta_v_milli)} m/s<br>
                  满编 ${bp.crew_nominal ?? bp.specs?.crew_nominal} 人 · 可靠 ${fmtBp(bp.reliability_bp ?? bp.specs?.reliability_bp)} · 已建 ${num(bp.built_count)} 艘
                </div>
                <div class="v2-between" style="padding-top:6px;border-top:1px solid var(--v2-border)">
                  <span class="v2-mono v2-warn">参考造价 ${fmt(bp.estimated_cost ?? bp.specs?.estimated_cost, 1)} · ${bp.labor_hours ?? bp.specs?.labor_hours}h</span>
                  <button type="button" class="v2-btn v2-btn-sm" data-launch-build="${escapeHtml(bp.id)}">直接排产</button>
                </div>
              </div>
            `).join('')}
          </div>
        `}
      </div>
    `);
  }

  // ==================== TAB 3: ORDERS, RFQs & HOUSE DEALS ====================
  function renderOrdersTab(ctx) {
    const openRfqs = ctx.tenders.filter(
      (t) =>
        (t.status === 'open' || t.status === 'corp_quoted') &&
        (!ctx.hostPolityId || !t.buyer_polity || t.buyer_polity === ctx.hostPolityId),
    );
    const activeProcs = ctx.procurements.filter((p) => p.seller_is_player_corp);
    const armsAllowed = Boolean(ctx.charter?.arms_export);

    morphHtml(stageEl, `
      <div class="v2-section-banner" data-morph-key="corp-orders">
        <div>
          <h2>📋 军购投标中心与世袭贵族商单</h2>
          <p>领主发标后本公司享有 72 小时优先匹配权（对标可成交 NPC 船厂基准价）；同步对接忠诚贵族的基建/民船长单与抗命贵族的高利灰市军贸！</p>
        </div>
        <div class="v2-row">
          <span class="v2-pill ${armsAllowed ? 'v2-pill-good' : 'v2-pill-danger'}">宪章贵族军售：${armsAllowed ? '允许' : '严禁 (违者面临审计罚没)'}</span>
        </div>
      </div>

      <!-- Open 72h RFQs -->
      <div class="v2-card">
        <div class="v2-card-title"><span>🎯 领主 72h 公开军购招标 (${openRfqs.length} 项)</span></div>
        ${openRfqs.length === 0 ? '<div class="v2-empty">领主当前未发布待报价的军购招标。</div>' : `
          <div class="v2-col">
            ${openRfqs.map((t) => {
              const hullClass = t.hull_class || t.spec?.hull_class;
              const qty = t.quantity ?? t.spec?.quantity;
              const priceCap = t.price_cap_per_ship ?? t.spec?.price_cap_per_ship;
              const minArm = num(t.min_armor_milli ?? t.spec?.min_armor_milli);
              const minFire = num(t.min_firepower_milli ?? t.spec?.min_firepower_milli);
              const minDv = num(t.min_delta_v_milli ?? t.spec?.min_delta_v_milli);
              const maxCrew = t.max_crew_nominal ?? t.spec?.max_crew_nominal;
              const npcName = t.npc_anchor_name || t.npc_anchor?.npc_name || '通用厂';
              const npcPrice = num(t.npc_anchor_unit_price ?? t.npc_anchor?.unit_price, 2000);
              // Sort compliant blueprints first and auto-select the first compliant one
              const matchingBps = ctx.blueprints
                .filter((b) => b.hull_class === hullClass)
                .map((b) => ({ bp: b, ok: bpMeetsTender(b, t) }))
                .sort((a, b) => Number(b.ok) - Number(a.ok));
              const selectedBpId = t.corp_quote_blueprint_id || matchingBps.find((x) => x.ok)?.bp.id || matchingBps[0]?.bp.id || '';
              const defaultBid = Math.round(Math.min(num(priceCap, npcPrice), npcPrice * 0.96));
              const matchLeft = Math.max(0, num(t.matching_deadline_day) - ctx.day);
              return `
                <form class="v2-bay-card" data-form-quote="${escapeHtml(t.id)}">
                  <div class="v2-between">
                    <div>
                      <strong style="font-size:14.5px;color:#7dd3fc">${escapeHtml(t.title)}</strong>
                      <span class="v2-pill v2-pill-cyan" style="margin-left:6px">${escapeHtml(hullLabel(hullClass))} × ${qty}</span>
                      <span class="v2-pill" style="margin-left:4px">限价 ${fmt(priceCap)}/艘</span>
                    </div>
                    <span class="v2-pill ${matchLeft > 0 ? 'v2-pill-warn' : 'v2-pill-danger'}">匹配窗口剩 ${matchLeft} 日</span>
                  </div>
                  <div class="v2-row v2-mono" style="font-size:11.5px;color:#cbd5e1">
                    <span>指标：装甲≥${fmt(minArm / 1000, 1)} · 火力≥${fmt(minFire / 1000, 1)} · Δv≥${minDv} m/s · 舰员≤${maxCrew || '不限'}</span>
                    <span style="color:#fbbf24">NPC 竞争基准 (${escapeHtml(npcName)})：${fmt(npcPrice, 1)}/艘</span>
                  </div>
                  <div class="v2-row" style="margin-top:4px">
                    <select class="v2-select" name="blueprint_id" style="flex:1" ${matchingBps.length === 0 ? 'disabled' : ''}>
                      ${matchingBps.length === 0 ? `<option value="">暂无 ${escapeHtml(hullLabel(hullClass))} 蓝图 — 请先去蓝图设计院定型</option>` : matchingBps.map(({ bp, ok }) => `<option value="${escapeHtml(bp.id)}" ${bp.id === selectedBpId ? 'selected' : ''}>${ok ? '✓ ' : '[不达标] '}${escapeHtml(bp.name)} (成本~${fmt(bp.estimated_cost ?? bp.specs?.estimated_cost, 1)} · 舰员${bp.crew_nominal ?? bp.specs?.crew_nominal})</option>`).join('')}
                    </select>
                    <input class="v2-input v2-mono" name="unit_price" type="number" min="50" step="any" value="${t.corp_quote_unit_price ?? defaultBid}" style="width:110px" title="单舰报价">
                    <button type="submit" class="v2-btn v2-btn-primary" ${matchingBps.length === 0 ? 'disabled' : ''}>${t.corp_quote_unit_price != null ? '更新报价' : '提交报价'}</button>
                  </div>
                </form>
              `;
            }).join('')}
          </div>
        `}
      </div>

      <!-- Active Multi-Lot Contracts -->
      <div class="v2-card">
        <div class="v2-card-title"><span>📦 在履约多批次军购合同（20% 备料 / 30% 进度 / 50% 尾款托管）</span></div>
        ${activeProcs.length === 0 ? '<div class="v2-empty">尚未承接国家军购合同。</div>' : `
          <div class="v2-col">
            ${activeProcs.map((c) => `
              <div class="v2-bay-card">
                <div class="v2-between">
                  <div>
                    <strong class="v2-mono">${escapeHtml(c.id)}</strong> · ${escapeHtml(hullLabel(c.hull_class))} × ${c.lots?.length || 0}
                    ${c.is_requisition ? '<span class="v2-pill v2-pill-danger" style="margin-left:5px">战时征用 (+8%加工费)</span>' : ''}
                    <span class="v2-pill v2-pill-good" style="margin-left:5px">锁定签约税率 ${fmtBp(c.tax_bp_at_award)}</span>
                  </div>
                  <span class="v2-mono">总额 ${fmt(c.total_price)} · 交期第 ${c.deadline_day} 日</span>
                </div>
                <div class="v2-col" style="gap:6px">
                  ${(c.lots || []).map((lot) => `
                    <div class="v2-between" style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.3);font-size:12px">
                      <div class="v2-row">
                        <strong class="v2-mono">${escapeHtml(lot.lot_id)}</strong>
                        <span class="v2-pill ${lot.status === 'delivered' || lot.status === 'accepted' ? 'v2-pill-good' : lot.status === 'in_production' ? 'v2-pill-cyan' : 'v2-pill'}">${escapeHtml(LOT_STATUS_ZH[lot.status] || lot.status)}</span>
                        <span class="v2-pill ${lot.advance_released ? 'v2-pill-good' : ''}">20%备料</span>
                        <span class="v2-pill ${lot.progress_released ? 'v2-pill-good' : ''}">30%进度</span>
                        <span class="v2-pill ${lot.retention_released ? 'v2-pill-good' : ''}">50%尾款</span>
                      </div>
                      ${lot.status === 'queued' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-launch-build="${escapeHtml(c.blueprint_id || ctx.blueprints[0]?.id || '')}" data-contract="${escapeHtml(c.id)}" data-lot="${escapeHtml(lot.lot_id)}">一键排产</button>` : `<span class="v2-mono v2-muted">${fmt(lot.unit_price)}</span>`}
                    </div>
                  `).join('')}
                </div>
              </div>
            `).join('')}
          </div>
        `}
      </div>

      <!-- CK Noble House Commercial & Gray-Market Arms Deals -->
      <div class="v2-card">
        <div class="v2-card-title"><span>👑 世袭贵族商业与灰色军贸直单 (${ctx.houseDeals.length} 份)</span></div>
        ${ctx.houseDeals.length === 0 ? '<div class="v2-empty">当前暂无世袭贵族向公司询价。忠诚贵族会采购民船/基建船，抗命贵族则会高溢价私求武装舰船。</div>' : `
          <div class="v2-grid-2">
            ${ctx.houseDeals.map((d) => {
              const illegal = d.is_arms_contraband && !armsAllowed;
              return `
                <div class="v2-bay-card" style="${illegal ? 'border-color:rgba(239,68,68,0.68)' : ''}">
                  <div class="v2-between">
                    <strong>${escapeHtml(d.house_name)}</strong>
                    <span class="v2-pill ${d.is_arms_contraband ? 'v2-pill-danger' : 'v2-pill-purple'}">${d.is_arms_contraband ? '⚔ 武装护航私单' : '🚢 民用商业长单'}</span>
                  </div>
                  <div class="v2-mono" style="font-size:12px">
                    需求：<b>${escapeHtml(hullLabel(d.hull_class))}</b> (${escapeHtml(d.ship_role)}) · 报价 <b class="v2-good">${fmt(d.reward_trade, 1)}</b> · 有效期至第 ${d.expires_day} 日
                  </div>
                  ${illegal ? `
                    <div class="v2-contraband-banner">
                      🚨 <b>宪章违禁军火警报</b>：当前《帝国宪章》禁止对贵族军售！接单虽可赚取暴利黑金，但若被领主审计查获将按宪章罚没，且可能武装叛军危及我方矿区！
                    </div>
                  ` : ''}
                  <div class="v2-row" style="justify-content:flex-end">
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-house-deal="${escapeHtml(d.id)}" data-accept="false">婉拒</button>
                    <button type="button" class="v2-btn v2-btn-sm ${illegal ? 'v2-btn-amber' : 'v2-btn-primary'}" data-house-deal="${escapeHtml(d.id)}" data-accept="true">${illegal ? '冒风险接黑单' : '签约承接'}</button>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>
    `);
  }

  // ==================== TAB 4: DOMESTIC CLOSED-LOOP MARKET, INTERSTELLAR GATE & CORPORATE M&A ====================
  function renderSupplyTab(ctx) {
    const wagesPayable = num(ctx.corp.wages_payable, 0);
    const divPayable = num(ctx.corp.dividend_payable, 0);
    const surplusRawCount = ['minerals', 'energy', 'food'].reduce(
      (acc, id) => acc + Math.max(0, Math.floor((ctx.freeRawTotals.get(id) || 0) - 40)),
      0,
    );
    const showLiquidityBanner = wagesPayable > 0 || divPayable > 0 || ctx.cash < 300;
    const intlOpen = ctx.interstellarMarketOpen;
    const partners = ctx.openMarketPartners || [];
    if (intlOpen && (!selectedPartnerId || !partners.some((p) => p.polity_id === selectedPartnerId))) {
      selectedPartnerId = partners[0]?.polity_id || '';
    }
    const activePartner = partners.find((p) => p.polity_id === selectedPartnerId) || partners[0] || null;
    const intlMarketArg = activePartner ? `partner:${activePartner.polity_id}` : 'international';
    const domFirms = ctx.domesticFirms || [];
    const filteredFirms = firmSectorFilter === 'all'
      ? domFirms
      : domFirms.filter((f) => f.sector === firmSectorFilter);

    const SECTOR_TABS = [
      { id: 'all', lbl: `全部 (${domFirms.length})` },
      { id: 'mining', lbl: '⛏ 矿业' },
      { id: 'energy_grid', lbl: '⚡ 电网' },
      { id: 'agri_food', lbl: '🌾 农产' },
      { id: 'rare_gas', lbl: '💨 采气' },
      { id: 'heavy_alloy', lbl: '🔥 重工' },
      { id: 'hi_tech', lbl: '🔬 高科' },
      { id: 'light_consumer', lbl: '🛍 轻工' },
      { id: 'luxury_atelier', lbl: '💎 奢华' },
    ];

    morphHtml(stageEl, `
      <div class="v2-section-banner" data-morph-key="corp-supply">
        <div>
          <h2>📊 国内产业闭环市场、星际贸易门 &amp; 企业并购直供台</h2>
          <p>所有现货均直接向帝国境内各星独立公司实体采购（真实库存扣减与竞争报价）；可参股或控股上游矿企/合金厂赚取月度股息并签订 40% 优先直供协议！</p>
        </div>
        <div class="v2-row">
          <span class="v2-pill ${intlOpen ? 'v2-pill-good' : 'v2-pill-warn'}">${intlOpen ? `🌐 星际互开市场 (${partners.length}国)` : '🔒 星际市场未开'}</span>
          <span class="v2-pill v2-pill-cyan v2-mono">现金 ${fmt(ctx.cash, 1)} Cr</span>
          ${surplusRawCount > 0 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-liquidate-surplus>⚡ 变现富余原料 (${surplusRawCount})</button>` : ''}
        </div>
      </div>

      ${!intlOpen ? `
        <div class="v2-dilemma-card" style="padding:11px 14px;border-color:rgba(245,158,11,0.55)">
          <div class="v2-between" style="flex-wrap:wrap;gap:8px">
            <div>
              <strong style="color:#fde68a">🔒 星际市场尚未开启 — 当前仅限国内产业闭环采购！</strong>
              <div class="v2-muted" style="font-size:12px;margin-top:2px">等待太空领主在星图探明其他文明并在「列强外交」签署「互开市场条约」后，即可解锁对应伙伴文明的进出口贸易。</div>
            </div>
            <span class="v2-pill v2-pill-cyan">国内 0 关税市场全天候开放</span>
          </div>
        </div>
      ` : `
        <div class="v2-card" style="padding:10px 14px;border-color:rgba(56,189,248,0.45)">
          <div class="v2-between" style="flex-wrap:wrap;gap:8px">
            <strong style="color:#7dd3fc">🌐 选择互开市场贸易伙伴文明：</strong>
            <div class="v2-seg">
              ${partners.map((pt) => `<button type="button" class="${pt.polity_id === activePartner?.polity_id ? 'is-active' : ''}" data-select-partner="${escapeHtml(pt.polity_id)}">🤝 ${escapeHtml(pt.polity_name)}</button>`).join('')}
            </div>
          </div>
        </div>
      `}

      ${showLiquidityBanner ? `
        <div class="v2-contraband-banner v2-between" style="padding:11px 14px">
          <div>
            ${wagesPayable > 0 ? `<strong>⚠ 欠薪危机：应付工资挂账 ${fmt(wagesPayable, 1)}！</strong> ` : ''}
            ${divPayable > 0 ? `<strong>⚠ 应付分红挂账 ${fmt(divPayable, 1)}！</strong> ` : ''}
            ${wagesPayable === 0 && divPayable === 0 ? `<strong>⚠ 企业流动现金偏低 (${fmt(ctx.cash, 1)})</strong> ` : ''}
            <span>可立即变现仓库富余原料回笼现金，避免月末欠薪停摆。</span>
          </div>
          ${surplusRawCount > 0 ? '<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-liquidate-surplus>⚡ 立即变现富余原料</button>' : ''}
        </div>
      ` : ''}

      <div class="v2-card">
        <div class="v2-card-title"><span>DOMESTIC CLOSED-LOOP vs BILATERAL OPEN-MARKET TERMINAL</span></div>
        <div class="v2-table-wrap">
          <table class="v2-table">
            <thead>
              <tr>
                <th>战略物资</th>
                <th>国内价 (0税)</th>
                <th>${activePartner ? `${escapeHtml(activePartner.polity_name)} 基准` : '星际市场'}</th>
                <th>进口税 → 到岸买价</th>
                <th>出口税 → 离岸净收</th>
                <th>采购/销售数量与即时成交</th>
              </tr>
            </thead>
            <tbody>
              ${COMMODITY_META.map((c) => {
                const mRow = ctx.marketRowsMap.get(c.id);
                const pDom = num(mRow?.domestic_price, 0);
                const pPartner = activePartner ? num(activePartner.prices?.[c.id], num(mRow?.international_price, 0)) : null;
                const tCfg = ctx.tariffs?.[c.id] || { import_bp: 0, export_bp: 0 };
                const impBp = num(tCfg.import_bp, 0);
                const expBp = num(tCfg.export_bp, 0);
                const impEmbargo = !!(mRow?.import_embargo || tCfg.import_embargo);
                const expEmbargo = !!(mRow?.export_embargo || tCfg.export_embargo);
                const intlBuy = intlOpen && activePartner
                  ? num(activePartner.landed_import?.[c.id], num(mRow?.corp_landed_import_price, 0))
                  : null;
                const intlSell = intlOpen && activePartner
                  ? num(activePartner.net_export?.[c.id], num(mRow?.corp_net_export_price, 0))
                  : null;
                const buyIntlCheaper = intlOpen && !impEmbargo && intlBuy != null && intlBuy < pDom;
                const sellIntlBetter = intlOpen && !expEmbargo && intlSell != null && intlSell > pDom;
                const q = tradeQtys.get(c.id) ?? 50;

                return `
                  <tr>
                    <td><strong>${c.name}</strong><div class="v2-mono v2-muted" style="font-size:10.5px">${c.id}</div></td>
                    <td class="v2-mono"><strong style="font-size:13.5px">${fmt(pDom, 2)}</strong></td>
                    <td class="v2-mono v2-muted">${intlOpen && pPartner != null ? fmt(pPartner, 2) : '🔒 未开启'}</td>
                    <td class="v2-mono">
                      ${!intlOpen ? '<span class="v2-muted">须签互开市场</span>' : impEmbargo ? '<span class="v2-pill v2-pill-danger">🚫 禁进口</span>' : `
                        <span class="v2-muted">${impBp >= 0 ? '+' : ''}${fmtBp(impBp)} → </span>
                        <strong class="${buyIntlCheaper ? 'v2-good' : 'v2-warn'}">${intlBuy != null ? fmt(intlBuy, 2) : '—'}</strong>
                        ${buyIntlCheaper ? '<span class="v2-pill v2-pill-good" style="margin-left:4px">进口更省</span>' : ''}
                      `}
                    </td>
                    <td class="v2-mono">
                      ${!intlOpen ? '<span class="v2-muted">须签互开市场</span>' : expEmbargo ? '<span class="v2-pill v2-pill-danger">🚫 禁出口</span>' : `
                        <span class="v2-muted">${expBp >= 0 ? '-' : '+'}${fmtBp(Math.abs(expBp))} → </span>
                        <strong class="${sellIntlBetter ? 'v2-cyan' : 'v2-muted'}">${intlSell != null ? fmt(intlSell, 2) : '—'}</strong>
                      `}
                    </td>
                    <td>
                      <div class="v2-row" style="flex-wrap:nowrap">
                        <input type="number" class="v2-input v2-mono" data-trade-qty="${c.id}" value="${q}" min="1" step="1" style="width:66px">
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-trade-res="${c.id}" data-market="domestic" data-side="buy">国内买</button>
                        <button type="button" class="v2-btn v2-btn-sm" data-trade-res="${c.id}" data-market="${escapeHtml(intlMarketArg)}" data-side="buy" ${!intlOpen || impEmbargo ? 'disabled title="星际市场尚未开启或被禁运"' : ''}>进口买</button>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-trade-res="${c.id}" data-market="domestic" data-side="sell">国内卖</button>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-trade-res="${c.id}" data-market="${escapeHtml(intlMarketArg)}" data-side="sell" ${!intlOpen || expEmbargo ? 'disabled title="星际市场尚未开启或被禁运"' : ''}>出口卖</button>
                      </div>
                    </td>
                  </tr>
                `;
              }).join('')}
            </tbody>
          </table>
        </div>
      </div>

      <!-- NEW: Domestic Competing Firms Directory — Equity Investment, M&A Control & 40% Direct Supply -->
      <div class="v2-card">
        <div class="v2-between" style="margin-bottom:10px;flex-wrap:wrap;gap:8px">
          <div>
            <strong class="v2-mono" style="color:#7dd3fc;font-size:14px">🏢 国内各星独立企业竞争榜 · 股权参股、并购控股与优先直供</strong>
            <div class="v2-muted" style="font-size:11.5px;margin-top:2px">参股赚取月度现金股息；持股 ≥25% 可开启 40% 优先直供协议（按公允价直入总部仓库）；持股 >50% 实现控股并受帝国 60% 反垄断与地方反收购令约束。</div>
          </div>
          <div class="v2-seg" style="flex-wrap:wrap">
            ${SECTOR_TABS.map((st) => `<button type="button" class="${firmSectorFilter === st.id ? 'is-active' : ''}" data-firm-sec-filter="${st.id}">${st.lbl}</button>`).join('')}
          </div>
        </div>
        ${filteredFirms.length === 0 ? '<div class="v2-empty">当前筛选下暂无在营国内企业。</div>' : `
          <div class="v2-grid-2">
            ${filteredFirms.map((fm) => {
              const myStake = num(fm.player_corp_bp, 0);
              const parentStake = num(fm.parent_firm_bp, 0);
              const localStake = Math.max(0, 10000 - myStake - parentStake);
              const shielded = Boolean(fm.anti_takeover_active);
              const directOn = Boolean(fm.supply_contract_player_corp);
              const invEntries = Object.entries(fm.output_inventory || {}).filter(([, v]) => num(v) > 0.5);
              return `
                <div class="v2-bay-card">
                  <div class="v2-between" style="gap:6px">
                    <div>
                      <strong style="color:#e0f2fe;font-size:13.5px">${escapeHtml(fm.name)}</strong>
                      <span class="v2-pill" style="margin-left:5px">${escapeHtml(fm.planet_name)}</span>
                      <span class="v2-pill v2-pill-cyan" style="margin-left:3px">${escapeHtml(fm.sector_zh)}</span>
                    </div>
                    <div class="v2-row" style="gap:4px">
                      ${shielded ? '<span class="v2-pill v2-pill-danger" title="目标星球开启了反恶意收购保护令">🛡 反收购令</span>' : ''}
                      <span class="v2-pill ${num(fm.net_profit) >= 0 ? 'v2-pill-good' : 'v2-pill-warn'}">${escapeHtml(fm.status)}</span>
                    </div>
                  </div>

                  <div class="v2-stat-grid" style="grid-template-columns:repeat(4,minmax(0,1fr))">
                    <div class="v2-stat-box"><span>出厂报价/成本</span><strong class="v2-cyan">${fmt(fm.ask_price, 2)} / ${fmt(fm.unit_cost, 2)}</strong></div>
                    <div class="v2-stat-box"><span>市占 / 效率</span><strong>${fmtBp(fm.sales_share_bp)} · ${Math.round(num(fm.efficiency_bp, 10000) / 100)}%</strong></div>
                    <div class="v2-stat-box"><span>月净利 / 估值</span><strong class="${num(fm.net_profit) >= 0 ? 'v2-good' : 'v2-danger'}">${num(fm.net_profit) >= 0 ? '+' : ''}${fmt(fm.net_profit, 0)} · ${fmt(fm.valuation, 0)}</strong></div>
                    <div class="v2-stat-box"><span>我司持股</span><strong class="${myStake >= 2500 ? 'v2-good' : 'v2-muted'}">${Math.round(myStake / 100)}%</strong></div>
                  </div>

                  <div class="v2-stacked-bar" style="height:7px" title="股权结构：蓝=我司 紫=跨星集团 灰=本地民股">
                    <div class="v2-stacked-seg" style="width:${myStake / 100}%;background:#38bdf8"></div>
                    <div class="v2-stacked-seg" style="width:${parentStake / 100}%;background:#a855f7"></div>
                    <div class="v2-stacked-seg" style="width:${localStake / 100}%;background:#475569"></div>
                  </div>

                  <div class="v2-between" style="font-size:11px;gap:6px;flex-wrap:wrap">
                    <span class="v2-mono v2-muted">现货：${invEntries.length ? invEntries.map(([k, v]) => `${resLabel(k)} ${fmt(v, 0)}`).join(' · ') : '待月结补货'}</span>
                    <div class="v2-row" style="gap:5px">
                      ${myStake < 10000 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-invest-firm="${escapeHtml(fm.firm_id)}" data-stake="2500" data-lift="false">📈 参股 +25%</button>` : ''}
                      ${myStake <= 5000 ? `<button type="button" class="v2-btn v2-btn-sm ${shielded ? 'v2-btn-amber' : ''}" data-invest-firm="${escapeHtml(fm.firm_id)}" data-stake="${Math.max(2500, 5100 - myStake)}" data-lift="${shielded ? 'true' : 'false'}">${shielded ? '⚖ 溢价和解控股' : '👑 控股 51%'}</button>` : ''}
                      ${myStake >= 2500 ? `<button type="button" class="v2-btn v2-btn-sm ${directOn ? 'v2-btn-good' : 'v2-btn-ghost'}" data-toggle-supply="${escapeHtml(fm.firm_id)}" data-enabled="${directOn ? 'false' : 'true'}">${directOn ? '✓ 40%直供中' : '🔗 开启40%直供'}</button>` : ''}
                    </div>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>

      <!-- Location-Indexed Warehouse Breakdown -->
      <div class="v2-card">
        <div class="v2-card-title"><span>🏭 企业实体仓库地点分布 (AssetRegistry · 含军购留置权标注)</span></div>
        ${ctx.warehouses.size === 0 ? '<div class="v2-empty">当前仓库库存为零，可在上方国内市场采购、签订企业直供协议或通过矿权自采入库。</div>' : `
          <div class="v2-grid-3">
            ${Array.from(ctx.warehouses.entries()).map(([loc, items]) => `
              <div class="v2-bay-card">
                <strong class="v2-mono v2-cyan">📍 ${escapeHtml(loc)}</strong>
                <div class="v2-col" style="gap:4px">
                  ${items.map((it) => `
                    <div class="v2-between" style="font-size:12px">
                      <span>${escapeHtml(resLabel(it.item))}${it.process ? ` <small class="v2-muted">(${escapeHtml(it.process)})</small>` : ''}${it.lien ? ` <span class="v2-pill v2-pill-warn">留置:${escapeHtml(it.lien)}</span>` : ''}</span>
                      <strong class="v2-mono">${fmt(it.qty, 1)}</strong>
                    </div>
                  `).join('')}
                </div>
              </div>
            `).join('')}
          </div>
        `}
      </div>
    `);
  }

  // ==================== TAB 5: CONCESSIONS & KICKBACK DILEMMAS ====================
  function renderConcessionsTab(ctx) {
    const myConcessions = ctx.concessions.filter((c) => c.holder_is_player_corp);

    morphHtml(stageEl, `
      <div class="v2-section-banner" data-morph-key="corp-concessions">
        <div>
          <h2>⛏ 星球矿脉特许权与政商灰幕博弈</h2>
          <p>竞标领主挂牌的富矿开采权自采直供船坞；面对流官总督的灰色回扣索贿，审慎抉择行贿合谋、硬刚拒贿（系统同步下调考核线免罚没）或向领主铁证举报！</p>
        </div>
      </div>

      ${ctx.kickbacks.length > 0 ? `
        <div class="v2-col">
          ${ctx.kickbacks.map((kd) => {
            const pName = ctx.planetsMap.get(kd.planet_id)?.name || kd.planet_id;
            return `
              <div class="v2-dilemma-card">
                <div class="v2-between">
                  <strong style="font-size:15px;color:#fcd34d">⚠ 政商抉择：总督「${escapeHtml(kd.gov_name)}」索要灰色回扣</strong>
                  <span class="v2-pill v2-pill-warn">星球 ${escapeHtml(pName)} · 矿权 ${escapeHtml(kd.concession_id)}</span>
                </div>
                <p style="margin:0;font-size:12.5px;color:#f1f5f9">
                  当地总督暗中要求支付 <b class="v2-mono v2-warn">${fmt(kd.bribe_amount, 1)}</b> 贿金，声称可替公司在地方账目中隐匿 <b class="v2-mono v2-good">${fmtBp(kd.royalty_evasion_bp)}</b> 的上缴矿税。请选择企业应对策略：
                </p>
                <div class="v2-grid-3">
                  <button type="button" class="v2-btn v2-btn-amber" data-kickback="${escapeHtml(kd.id)}" data-reply="pay">
                    💰 行贿合谋 (Pay)<br><small style="font-weight:400">逃避矿税，但领主审计查获重罚</small>
                  </button>
                  <button type="button" class="v2-btn" data-kickback="${escapeHtml(kd.id)}" data-reply="refuse">
                    🛡 硬刚拒贿 (Refuse · 免罚没)<br><small style="font-weight:400">开工率-15%，考核线同步-15%绝不罚没</small>
                  </button>
                  <button type="button" class="v2-btn v2-btn-good" data-kickback="${escapeHtml(kd.id)}" data-reply="report">
                    📣 向领主举报 (Report)<br><small style="font-weight:400">向领主注入高额铁证助其合法抄家</small>
                  </button>
                </div>
              </div>
            `;
          }).join('')}
        </div>
      ` : ''}

      <!-- Active Planetary Extraction Auctions -->
      <div class="v2-card">
        <div class="v2-card-title"><span>🏛 领主挂牌矿权密封拍卖 (${ctx.auctions.length} 处)</span><span class="v2-muted" style="font-size:11.5px">评分标 = 首付 + 矿税现值 (单资源国内份额上限60%)</span></div>
        ${ctx.auctions.length === 0 ? '<div class="v2-empty">领主当前尚未挂牌新的星球开采权拍卖。可与领主协商将远疆富矿发包为特许经营权。</div>' : `
          <div class="v2-grid-2">
            ${ctx.auctions.map((a) => {
              const pName = ctx.planetsMap.get(a.planet_id)?.name || a.planet_id;
              const prevBid = a.my_sealed_bid || a.corp_bid;
              const defaultCommit = Math.max(10, Math.round(num(prevBid?.[1], a.suggested_committed_output ?? 80)));
              const defaultUpfront = Math.round(num(prevBid?.[0], Math.max(num(a.min_upfront, 50), num(a.min_upfront, 500) * 1.1)));
              return `
                <form class="v2-bay-card" data-form-bid="${escapeHtml(a.id)}">
                  <div class="v2-between">
                    <strong>⛏ ${escapeHtml(pName)} · ${escapeHtml(resLabel(a.resource_id))}</strong>
                    <span class="v2-pill v2-pill-cyan">租期 ${a.term_months}月 · 矿税 ${fmtBp(a.royalty_bp)}</span>
                  </div>
                  <div class="v2-mono v2-muted" style="font-size:11.5px">
                    矿脉基础产能 <b class="v2-cyan">${fmt(a.deposit_capacity, 1)}/月</b> · 起拍首付 ≥ ${fmt(a.min_upfront)} · 保证金 ${fmt(a.performance_bond)} · 截标第 ${a.closes_month} 月
                  </div>
                  ${prevBid ? `<div class="v2-pill v2-pill-good">已提交密封标：首付 ${fmt(prevBid[0])} · 承诺月产 ${fmt(prevBid[1])}</div>` : ''}
                  <div class="v2-row">
                    <div class="v2-field" style="flex:1"><label>首付出价</label><input class="v2-input v2-mono" name="upfront_bid" type="number" min="${Math.round(num(a.min_upfront, 50))}" step="any" value="${defaultUpfront}"></div>
                    <div class="v2-field" style="flex:1"><label>承诺月产 (Rust建议 ${fmt(a.suggested_committed_output, 0)})</label><input class="v2-input v2-mono" name="committed_output" type="number" min="10" step="any" value="${defaultCommit}"></div>
                    <button type="submit" class="v2-btn v2-btn-primary" style="align-self:flex-end">提交密封标</button>
                  </div>
                </form>
              `;
            }).join('')}
          </div>
        `}
      </div>

      <!-- Active Owned Concessions -->
      <div class="v2-card">
        <div class="v2-card-title"><span>⚙ 我司持有矿权与矿区基建 (${myConcessions.length} 处)</span></div>
        ${myConcessions.length === 0 ? '<div class="v2-empty">尚未中标任何星球开采特许权。</div>' : `
          <div class="v2-grid-2">
            ${myConcessions.map((c) => {
              const st = parseConcessionStatus(c.status);
              const dep = ctx.depositsMap.get(c.deposit_id);
              const infra = num(dep?.infra_level, 1);
              const pName = ctx.planetsMap.get(c.planet_id)?.name || c.planet_id;
              const ratioPct = Math.round((num(c.last_month_output) / Math.max(1, num(c.committed_output, 1))) * 100);
              return `
                <div class="v2-bay-card">
                  <div class="v2-between">
                    <strong>⛏ ${escapeHtml(pName)} · ${escapeHtml(resLabel(c.resource_id))}</strong>
                    <span class="v2-pill ${st.cls}">${st.label}</span>
                  </div>
                  <div class="v2-stat-grid">
                    <div class="v2-stat-box"><span>矿区基建</span><strong class="v2-cyan">Lv.${infra} / 3</strong></div>
                    <div class="v2-stat-box"><span>剩余租期</span><strong>${c.remaining_months} 月</strong></div>
                    <div class="v2-stat-box"><span>持续矿税</span><strong>${fmtBp(c.royalty_bp)}</strong></div>
                    <div class="v2-stat-box"><span>安保备付金</span><strong class="v2-good">${fmt(c.security_reserve)}</strong></div>
                  </div>
                  <div>
                    <div class="v2-between" style="font-size:11.5px;margin-bottom:3px">
                      <span>上月实产 / 承诺考核线</span>
                      <strong class="v2-mono ${ratioPct >= 80 ? 'v2-good' : 'v2-danger'}">${fmt(c.last_month_output, 1)} / ${fmt(c.committed_output, 1)} (${ratioPct}%)</strong>
                    </div>
                    <div class="v2-bar"><div class="v2-bar-fill ${ratioPct >= 80 ? 'is-good' : 'is-danger'}" style="width:${Math.min(100, ratioPct)}%"></div></div>
                  </div>
                  <div class="v2-between" style="padding-top:6px;border-top:1px solid var(--v2-border)">
                    <span class="v2-muted" style="font-size:11px">累计封锁停产 ${num(c.blockaded_days_total)} 日 (自动顺延租期)</span>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-upgrade-concession="${escapeHtml(c.id)}" ${infra >= 3 ? 'disabled' : ''}>${infra >= 3 ? '已满级 Lv.3' : `升级基建至 Lv.${infra + 1}`}</button>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>
    `);
  }

  // ==================== TAB 6: R&D, CHARTER & CORPORATE FINANCE ====================
  function renderFinanceTab(ctx) {
    const ch = ctx.charter || {};
    if (!charterDraft) {
      charterDraft = {
        corp_tax_bp: num(ch.corp_tax_bp, 2000),
        profit_share_bp: num(ch.profit_share_bp, 1500),
        audit_right: ch.audit_right ?? true,
        reserved_labor_bp: num(ch.reserved_labor_bp, 2000),
        arms_export: ch.arms_export ?? false,
      };
    }
    const proposal = ch.pending_proposal;
    const isIncoming = proposal && proposal.proposer?.kind === 'lord';
    const assignedTotal = ctx.rdProjects.reduce((s, p) => s + num(p.assigned_teams), 0);
    const teamCap = Math.max(1, num(ctx.corp.rd_team_capacity, 3));
    const divPayable = num(ctx.corp.dividend_payable, 0);
    const wagesPayable = num(ctx.corp.wages_payable, 0);

    morphHtml(stageEl, `
      <div class="v2-section-banner" data-morph-key="corp-finance">
        <div>
          <h2>🔬 研发实验室、帝国宪章与公司财务审计台</h2>
          <p>研发费用当月抵税封顶 30% 毛利（超额结转 12 月）；最低替代税 AMT = 2% 国单收入；应付分红未清偿前自动冻结新矿权竞标。</p>
        </div>
        ${typeof onOpenOtherRole === 'function' ? '<button type="button" class="v2-btn v2-btn-sm" data-open-other>👑 在新标签页查看领主视角</button>' : ''}
      </div>

      ${(divPayable > 0 || wagesPayable > 0 || ctx.corp.receivership_active) ? `
        <div class="v2-contraband-banner" style="padding:12px 14px">
          ${ctx.corp.receivership_active ? '<b>🚨 破产托管激活</b>：公司已进入托管程序，等待领主裁决救助/变现方案！ ' : ''}
          ${divPayable > 0 ? `<b>⚠ 应付国有利润分成欠款 ${fmt(divPayable, 1)}</b>（清偿前冻结新矿权竞标与新开高额研发）。 ` : ''}
          ${wagesPayable > 0 ? `<b>⚠ 应付欠薪 ${fmt(wagesPayable, 1)}</b>（严守 I3 账本非负，请前往「含税供应链」变现库存）。` : ''}
        </div>
      ` : ''}

      <div class="v2-grid-4">
        <div class="v2-stat-box"><span>公司账面现金</span><strong class="v2-cyan">${fmt(ctx.cash, 1)}</strong></div>
        <div class="v2-stat-box"><span>应付分红 DividendPayable</span><strong class="${divPayable > 0 ? 'v2-danger' : 'v2-good'}">${fmt(divPayable, 1)}</strong></div>
        <div class="v2-stat-box"><span>应付欠薪 WagesPayable</span><strong class="${wagesPayable > 0 ? 'v2-danger' : 'v2-good'}">${fmt(wagesPayable, 1)}</strong></div>
        <div class="v2-stat-box"><span>研发抵税结转池</span><strong class="v2-warn">${fmt(ctx.corp.rd_carryforward, 1)}</strong></div>
      </div>

      <!-- Project-Based R&D Lab -->
      <div class="v2-card">
        <div class="v2-card-title">
          <span>🔬 项目制研发课题分配</span>
          <span class="v2-pill v2-pill-cyan v2-mono">已派研发团队 ${assignedTotal} / ${teamCap}</span>
        </div>
        ${ctx.rdProjects.length === 0 ? '<div class="v2-empty">暂无可选研发课题。</div>' : `
          <div class="v2-grid-2">
            ${ctx.rdProjects.map((pr) => {
              const pct = pr.completed ? 100 : Math.min(100, Math.round((num(pr.progress) / Math.max(1, num(pr.work_required, 1))) * 100));
              const teams = num(pr.assigned_teams, 0);
              return `
                <div class="v2-bay-card">
                  <div class="v2-between">
                    <div>
                      <strong>${escapeHtml(pr.name)}</strong>
                      <span class="v2-pill" style="margin-left:5px">${escapeHtml(DISCIPLINE_ZH[pr.discipline] || pr.discipline)}</span>
                    </div>
                    <span class="v2-pill ${pr.completed ? 'v2-pill-good' : 'v2-pill-cyan'}">${pr.completed ? '✓ 已解锁' : `${pct}%`}</span>
                  </div>
                  <div class="v2-bar"><div class="v2-bar-fill ${pr.completed ? 'is-good' : ''}" style="width:${pct}%"></div></div>
                  <div class="v2-between" style="font-size:12px">
                    <span class="v2-muted">月耗 ${fmt(pr.monthly_cost)} · 解锁 <b class="v2-mono">${escapeHtml(pr.unlock_tag)}</b></span>
                    ${pr.completed ? '<span class="v2-good">研发完成</span>' : `
                      <div class="v2-row">
                        <button type="button" class="v2-btn v2-btn-sm" data-rd-id="${escapeHtml(pr.id)}" data-rd-teams="${Math.max(0, teams - 1)}" ${teams <= 0 ? 'disabled' : ''}>−</button>
                        <strong class="v2-mono" style="min-width:44px;text-align:center">${teams} 队</strong>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-rd-id="${escapeHtml(pr.id)}" data-rd-teams="${teams + 1}" ${assignedTotal >= teamCap ? 'disabled' : ''}>＋</button>
                      </div>
                    `}
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>

      ${isIncoming ? `
        <div class="v2-dilemma-card">
          <div class="v2-between">
            <strong style="color:#7dd3fc">📜 收到太空领主发来的《帝国宪章修订案》</strong>
            <div class="v2-row">
              <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-charter-resp="true">签署生效</button>
              <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-charter-resp="false">拒绝提案</button>
            </div>
          </div>
          <div class="v2-row" style="font-size:12px">
            <span class="v2-pill">企业税 ${fmtBp(proposal.corp_tax_bp)}</span>
            <span class="v2-pill">利润分成 ${fmtBp(proposal.profit_share_bp)}</span>
            <span class="v2-pill">审计权 ${proposal.audit_right ? '开启' : '关闭'}</span>
            <span class="v2-pill">豁免工位 ${fmtBp(proposal.reserved_labor_bp)}</span>
            <span class="v2-pill">对贵族军售 ${proposal.arms_export ? '允许' : '禁止'}</span>
          </div>
        </div>
      ` : ''}

      <div class="v2-grid-2">
        <div class="v2-card">
          <div class="v2-card-title"><span>📜 当前帝国宪章条款</span>${ch.pending_tax_bp ? `<span class="v2-pill v2-pill-warn">税改预警 → ${fmtBp(ch.pending_tax_bp[0])}</span>` : ''}</div>
          <div class="v2-stat-grid">
            <div class="v2-stat-box"><span>企业税率</span><strong>${fmtBp(ch.corp_tax_bp)}</strong></div>
            <div class="v2-stat-box"><span>利润分成</span><strong>${fmtBp(ch.profit_share_bp)}</strong></div>
            <div class="v2-stat-box"><span>领主审计权</span><strong>${ch.audit_right ? '开启' : '关闭'}</strong></div>
            <div class="v2-stat-box"><span>豁免工位</span><strong class="v2-good">${fmtBp(ch.reserved_labor_bp)}</strong></div>
            <div class="v2-stat-box"><span>对贵族军售</span><strong class="${ch.arms_export ? 'v2-good' : 'v2-warn'}">${ch.arms_export ? '合法' : '禁止'}</strong></div>
          </div>
        </div>

        <form class="v2-card" data-form-propose-charter>
          <div class="v2-card-title"><span>✍ 向领主提出宪章对等修订案</span></div>
          <div class="v2-form-grid">
            <div class="v2-field"><label>企业税 (%)</label><input class="v2-input v2-mono" name="corp_tax_pct" type="number" min="5" max="45" step="1" value="${Math.round(charterDraft.corp_tax_bp / 100)}"></div>
            <div class="v2-field"><label>利润分成 (%)</label><input class="v2-input v2-mono" name="profit_share_pct" type="number" min="10" max="45" step="1" value="${Math.round(charterDraft.profit_share_bp / 100)}"></div>
            <div class="v2-field"><label>豁免工位 (%)</label><input class="v2-input v2-mono" name="reserved_labor_pct" type="number" min="5" max="40" step="1" value="${Math.round(charterDraft.reserved_labor_bp / 100)}"></div>
            <div class="v2-field" style="justify-content:flex-end">
              <label class="v2-row"><input type="checkbox" name="audit_right" ${charterDraft.audit_right ? 'checked' : ''}> 开放成本审计权</label>
              <label class="v2-row"><input type="checkbox" name="arms_export" ${charterDraft.arms_export ? 'checked' : ''}> 申请对贵族军售许可</label>
            </div>
          </div>
          <div style="margin-top:10px;text-align:right">
            <button type="submit" class="v2-btn v2-btn-primary">呈递宪章修订提案</button>
          </div>
        </form>
      </div>

      <!-- Corporate Monthly Financial Filings -->
      <div class="v2-card">
        <div class="v2-card-title"><span>📑 月度财务报表与税务穿透账本（30% R&amp;D 抵扣上限 · 2% AMT 最低税）</span></div>
        ${ctx.filings.length === 0 ? '<div class="v2-empty">首个月结日后将在此生成完整的企业损益、AMT 税款与利润分成报表。</div>' : `
          <div class="v2-table-wrap">
            <table class="v2-table v2-mono">
              <thead>
                <tr>
                  <th>月份</th>
                  <th>营收 Revenue</th>
                  <th>成本 COGS</th>
                  <th>工资运维</th>
                  <th>研发支出</th>
                  <th>毛利 Gross</th>
                  <th>实缴税 (含AMT)</th>
                  <th>利润分成</th>
                  <th>应付分红</th>
                  <th>期末现金</th>
                </tr>
              </thead>
              <tbody>
                ${[...ctx.filings].reverse().slice(0, 12).map((f) => `
                  <tr>
                    <td>M${f.month}</td>
                    <td class="v2-good">${fmt(f.revenue, 1)}</td>
                    <td>${fmt(f.cogs, 1)}</td>
                    <td>${fmt(f.wages_and_opex, 1)}</td>
                    <td>${fmt(f.rd_expense, 1)}</td>
                    <td class="${num(f.gross_profit) >= 0 ? 'v2-good' : 'v2-danger'}">${fmt(f.gross_profit, 1)}</td>
                    <td class="v2-warn">${fmt(f.tax_paid, 1)}</td>
                    <td class="v2-cyan">${fmt(f.profit_share_paid, 1)}</td>
                    <td class="${num(f.dividend_payable) > 0 ? 'v2-danger' : ''}">${fmt(f.dividend_payable, 1)}</td>
                    <td><strong>${fmt(f.cash_closing, 1)}</strong></td>
                  </tr>
                `).join('')}
              </tbody>
            </table>
          </div>
        `}
      </div>
    `);
  }

  function renderCurrentTab(force = false) {
    if (destroyed) return;
    const view = lastView || getView?.();
    if (!view) {
      stageEl.innerHTML = `<div class="v2-card"><div class="v2-empty">正在同步轨道公司工业遥测快照...</div></div>`;
      return;
    }
    const ctx = normalizeCorpView(view);
    renderDock(ctx);

    if (!force && isUserEditing()) {
      pendingRender = true;
      return;
    }
    pendingRender = false;
    if (activeTab === 'shipyard') renderShipyardTab(ctx);
    else if (activeTab === 'blueprints') renderBlueprintsTab(ctx);
    else if (activeTab === 'orders') renderOrdersTab(ctx);
    else if (activeTab === 'supply') renderSupplyTab(ctx);
    else if (activeTab === 'prices') {
      morphHtml(stageEl, renderMarketPricesHtml({
        role: 'corp',
        markets: ctx.markets,
        catFilter: pricesCategoryFilter,
      }));
    }
    else if (activeTab === 'concessions') renderConcessionsTab(ctx);
    else if (activeTab === 'finance') renderFinanceTab(ctx);
  }

  // ==================== EVENT DELEGATION ====================
  dockEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-tab]');
    if (!btn) return;
    activeTab = btn.dataset.tab;
    if (activeTab === 'blueprints') requestBlueprintPreview();
    renderCurrentTab(true);
  });

  stageEl.addEventListener('focusout', () => {
    if (pendingRender && !isUserEditing()) {
      setTimeout(() => {
        if (pendingRender && !isUserEditing()) renderCurrentTab(true);
      }, 60);
    }
  });

  stageEl.addEventListener('input', (ev) => {
    const t = ev.target;
    if (t.dataset.bpField === 'name') {
      bpDraft.name = t.value;
    } else if (t.dataset.tradeQty) {
      tradeQtys.set(t.dataset.tradeQty, Math.max(1, num(t.value, 50)));
    }
  });

  stageEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button');
    if (!btn) return;

    if (btn.dataset.pricesCat) {
      pricesCategoryFilter = btn.dataset.pricesCat;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.pricesGoto) {
      activeTab = btn.dataset.pricesGoto;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.openOther !== undefined) { onOpenOtherRole?.(); return; }
    if (btn.dataset.cmd === 'expand_shipyard_bay') {
      sendCmd?.({ type: 'expand_shipyard_bay' });
      return;
    }
    if (btn.dataset.launchBuild) {
      sendCmd?.({
        type: 'start_ship_build',
        blueprint_id: btn.dataset.launchBuild,
        contract_id: btn.dataset.contract || null,
        lot_id: btn.dataset.lot || null,
        house_deal_id: btn.dataset.houseDeal || null,
      });
      return;
    }
    if (btn.dataset.bpHull) {
      bpDraft.hull_class = btn.dataset.bpHull;
      requestBlueprintPreview();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.bpTier) {
      bpDraft[btn.dataset.bpTier] = Number(btn.dataset.tierVal);
      requestBlueprintPreview();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.bpProc) {
      bpDraft.process_id = btn.dataset.bpProc;
      requestBlueprintPreview();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.houseDeal) {
      sendCmd?.({
        type: 'respond_house_deal',
        deal_id: btn.dataset.houseDeal,
        accept: btn.dataset.accept === 'true',
      });
      return;
    }
    if (btn.dataset.liquidateSurplus !== undefined) {
      const ctx = normalizeCorpView(lastView || getView?.());
      for (const resId of ['minerals', 'energy', 'food']) {
        const surplus = Math.floor((ctx.freeRawTotals.get(resId) || 0) - 40);
        if (surplus <= 0) continue;
        const mRow = ctx.marketRowsMap.get(resId);
        const bestMarket =
          ctx.interstellarMarketOpen && mRow && num(mRow.corp_net_export_price) > num(mRow.domestic_price)
            ? 'international'
            : 'domestic';
        sendCmd?.({
          type: 'market_trade',
          market: bestMarket,
          side: 'sell',
          resource_id: resId,
          quantity: Math.min(200, surplus),
        });
      }
      return;
    }
    if (btn.dataset.selectPartner) {
      selectedPartnerId = btn.dataset.selectPartner;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.firmSecFilter) {
      firmSectorFilter = btn.dataset.firmSecFilter;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.investFirm) {
      sendCmd?.({
        type: 'invest_in_domestic_firm',
        firm_id: btn.dataset.investFirm,
        buy_stake_bp: Math.round(num(btn.dataset.stake, 2500)),
        offer_lift_veto: btn.dataset.lift === 'true',
      });
      return;
    }
    if (btn.dataset.toggleSupply) {
      sendCmd?.({
        type: 'toggle_firm_supply_contract',
        firm_id: btn.dataset.toggleSupply,
        enabled: btn.dataset.enabled === 'true',
      });
      return;
    }
    if (btn.dataset.tradeRes) {
      const resId = btn.dataset.tradeRes;
      const inp = stageEl.querySelector(`[data-trade-qty="${CSS.escape(resId)}"]`);
      const qty = Math.max(1, num(inp?.value, tradeQtys.get(resId) ?? 50));
      tradeQtys.set(resId, qty);
      sendCmd?.({
        type: 'market_trade',
        market: btn.dataset.market,
        side: btn.dataset.side,
        resource_id: resId,
        quantity: qty,
      });
      return;
    }
    if (btn.dataset.kickback) {
      sendCmd?.({
        type: 'reply_kickback',
        demand_id: btn.dataset.kickback,
        reply: btn.dataset.reply,
      });
      return;
    }
    if (btn.dataset.upgradeConcession) {
      sendCmd?.({ type: 'upgrade_concession_infra', concession_id: btn.dataset.upgradeConcession });
      return;
    }
    if (btn.dataset.rdId) {
      sendCmd?.({
        type: 'assign_rd_teams',
        project_id: btn.dataset.rdId,
        teams: Math.max(0, Number(btn.dataset.rdTeams)),
      });
      return;
    }
    if (btn.dataset.charterResp) {
      sendCmd?.({ type: 'respond_charter_proposal', accept: btn.dataset.charterResp === 'true' });
    }
  });

  stageEl.addEventListener('submit', (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const fd = new FormData(form);

    if (form.matches('[data-form-factory]')) {
      factoryItem = String(fd.get('item_id') || 'alloys');
      factoryQty = Math.max(1, Math.min(50, Math.round(num(fd.get('quantity'), 20))));
      sendCmd?.({ type: 'queue_factory', item_id: factoryItem, quantity: factoryQty });
      return;
    }
    if (form.matches('[data-form-blueprint]')) {
      bpDraft.name = String(fd.get('name') || bpDraft.name).trim() || '自定义蓝图';
      sendCmd?.({
        type: 'save_blueprint',
        name: bpDraft.name,
        hull_class: bpDraft.hull_class,
        thruster_tier: bpDraft.thruster_tier,
        armor_tier: bpDraft.armor_tier,
        weapon_tier: bpDraft.weapon_tier,
        automation_tier: bpDraft.automation_tier,
        process_id: bpDraft.process_id,
      });
      return;
    }
    if (form.dataset.formQuote) {
      const bpId = String(fd.get('blueprint_id') || '');
      const price = Math.max(50, num(fd.get('unit_price'), 1500));
      if (bpId) {
        sendCmd?.({
          type: 'submit_rfq_quote',
          contract_id: form.dataset.formQuote,
          blueprint_id: bpId,
          unit_price: price,
        });
      }
      return;
    }
    if (form.dataset.formBid) {
      sendCmd?.({
        type: 'bid_concession',
        auction_id: form.dataset.formBid,
        upfront_bid: Math.max(50, num(fd.get('upfront_bid'), 500)),
        committed_output: Math.max(10, num(fd.get('committed_output'), 80)),
      });
      return;
    }
    if (form.matches('[data-form-propose-charter]')) {
      charterDraft = {
        corp_tax_bp: Math.round(num(fd.get('corp_tax_pct'), 20)) * 100,
        profit_share_bp: Math.round(num(fd.get('profit_share_pct'), 15)) * 100,
        audit_right: fd.get('audit_right') === 'on',
        reserved_labor_bp: Math.round(num(fd.get('reserved_labor_pct'), 20)) * 100,
        arms_export: fd.get('arms_export') === 'on',
      };
      sendCmd?.({ type: 'propose_charter', ...charterDraft });
    }
  });

  return {
    render(view) {
      lastView = view;
      renderCurrentTab(false);
    },
    setTab(tabId) {
      if (CORP_TABS.some((t) => t.id === tabId)) {
        activeTab = tabId;
        if (activeTab === 'blueprints') requestBlueprintPreview();
        renderCurrentTab(true);
      }
    },
    getActiveTab() {
      return activeTab;
    },
    destroy() {
      destroyed = true;
      rootEl.innerHTML = '';
    },
  };
}
