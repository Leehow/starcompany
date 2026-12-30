/**
 * StarCompany V2.3 · Chartered MegaCorp Hardcore Industrial & Scientific Command UI
 * ---------------------------------------------------------------------------------
 * Strict Architecture Invariant:
 *   ZERO gameplay, physics, BOM, or live pricing calculations in JS.
 *   All previews and quotes come strictly from Rust `/api/v2/component.preview`,
 *   `/api/v2/blueprint.preview`, and `/api/v2/order.quote`.
 */

import { createGalaxyV2Map } from './galaxy_v2_map.js';
import { governorSealSvg, nobleShieldLegendSvg } from './lord_art.js';
import { morphHtml, resetMorphCache } from './dom_morph.js';
import { mountCorpDrydockScene } from './corp_v2_scene.js';
import { createCorpTutorialOverlay } from './corp_tutorial.js';
import { renderMarketPricesHtml } from './market_prices_panel.js';
// --- [lego-ship-architect] ---
import { createCorpLegoDesigner } from './corp_lego_ui.js';
// --- [prototype-pitch-ai] ---
import {
  handlePitchUiClick,
  handlePitchUiSubmit,
  renderCorpPitchNegotiationHtml,
} from './pitch_negotiation_ui.js';
// --- [phase2-space-city] ---
import {
  handleSpaceCityUiClick,
  handleSpaceCityUiSubmit,
  renderCorpSpaceCityInspectorHtml,
} from './space_city_ui.js';
// --- [p3-boarding-cutaway] ---
import {
  handleShipCutawayUiChange,
  handleShipCutawayUiClick,
  handleShipCutawayUiSubmit,
  renderCorpShipCutawayTabsHtml,
} from './ship_cutaway_tabs_ui.js';
// --- [phase2-patent-ecosystem] ---
import {
  handlePatentUiClick,
  handlePatentUiSubmit,
  renderPatentExchangeHtml,
} from './patent_exchange_ui.js';
// --- [phase2-voyager-nomads] ---
import {
  handleVoyagerUiClick,
  renderCorpVoyagerCommissionsHtml,
} from './voyager_charter_ui.js';
// --- [p3-blindbox-century] ---
import {
  countBlindBoxAlerts,
  handleBlindBoxUiClick,
  renderBlindBoxStarMapAlertsHtml,
} from './blind_box_ui.js';
// --- [p4b-regional-yards] ---
import { renderCorpRegionalCompetitorsHtml } from './regional_shipyards_ui.js';
// --- [p4c-rebellion-parliament] ---
import { renderCorpRegimeBannerHtml } from './parliament_rebellion_ui.js';
// --- [lord-social-science] ---
import { renderCorpSovereignTitleBannerHtml } from './lord_society_ui.js';
// --- [vanguard-elite-wargear] ---
import { handleVanguardUiClick, renderCorpWargearWorkshopHtml } from './vanguard_wargear_ui.js';
// --- [p5a-swarm-multicorp] ---
import {
  handleVoidSwarmUiClick,
  renderVoidSwarmMapAlertHtml,
} from './void_swarm_ui.js';
// --- [ground-boarding-wild-factions] ---
import {
  handleGroundWildUiClick,
  renderWildFactionsHtml,
} from './ground_wild_ui.js';
import {
  getResourceSpec,
  renderMapResourceLegendHtml,
  resourceIconSvg,
} from './resource_icons.js';
import {
  CATEGORY_ZH,
  COMPONENT_SUBTYPES,
  CORP_ART,
  DOCTRINE_META,
  HULL_META,
  LINE_MODE_META,
  MATERIAL_META,
  PHYSICS_LAW_META,
  PROCESS_META,
  ROLE_PRESETS,
  SMUGGLING_META,
  WORKSHOP_META,
  WORKSHOP_META_MAP,
  YARD_SCALE_MAP,
  YARD_SCALE_META,
  corpHeroHtml,
  renderInteractiveHullCadSvg,
  renderCosmicDomainCurveSvg,
  renderPhysicsLawCurveSvg,
  resLabel,
} from './corp_art.js';

const CORP_TABS = [
  { id: 'starmap', label: '星区商路', title: '矿脉星图、自采矿区、矿权拍卖与在途商队', icon: 'starmap' },
  { id: 'rd_design', label: '研发蓝图', title: '前沿研发与专利中心、多甲板舰船蓝图设计院', icon: 'science' },
  { id: 'shipyard', label: '船厂产线', title: '三级总装船坞、七大组件车间与轨道工装', icon: 'shipyard' },
  { id: 'orders', label: '订单展厅', title: '领主军购招标、贵族造船单、勘探单与战损大修', icon: 'orders' },
  { id: 'supply', label: '产业并购', title: '国内独立企业股权并购、自营商船队与巨舰舰城', icon: 'supply' },
  { id: 'finance', label: '物价财报', title: '14 种全产业链物价行情、近 8 期穿透损益财报、贷款发债、经营信条与宪章谈判', icon: 'prices' },
];

const COMMODITY_META = [
  { id: 'minerals', name: '基础矿物', kind: '基础原矿' },
  { id: 'energy', name: '能源电池', kind: '能源物资' },
  { id: 'food', name: '战略粮食', kind: '民生物资' },
  { id: 'rare_gas', name: '稀有气体', kind: '特种原矿' },
  { id: 'alloys', name: '星舰合金', kind: '工业材料' },
  { id: 'armor_plate', name: '舰用复合装甲板', kind: '军工装甲' },
  { id: 'composites', name: '轻量化复合材料', kind: '工业材料' },
  { id: 'consumer_goods', name: '民用消费品', kind: '民用制品' },
  { id: 'luxury_goods', name: '贵族奢侈品', kind: '奢侈制品' },
  { id: 'superconductors', name: '高温超导元件', kind: '精密电子' },
  { id: 'machinery', name: '重型机械装备', kind: '工业母机' },
  { id: 'armaments', name: '军工制式武备', kind: '军工装备' },
  { id: 'ai_cores', name: '智脑算力核', kind: '算力核心' },
  { id: 'cultural_media', name: '典籍与星媒', kind: '文化传媒' },
];

const LOT_STATUS_ZH = {
  queued: '待开工',
  in_production: '船坞在建',
  delivered: '已交付',
  accepted: '已验收',
  defaulted: '超期违约',
};

const STAGE_ZH = {
  draft: { label: 'CAD 草稿 · 待上台架', cls: 'v2-pill-warn' },
  bench_testing: { label: '🔥 台架点火试车中', cls: 'v2-pill-cyan' },
  needs_iteration: { label: '⚠ 需调谐迭代改进', cls: 'v2-pill-danger' },
  certified: { label: '✓ 已定型投产 (Certified)', cls: 'v2-pill-good' },
};

const GOV_MODE_ZH = {
  direct_rule: '中央直辖',
  feudal_fief: '世袭贵族',
  appointed_gov: '流官总督',
  vacancy: '官缺看守',
  revolt: '封臣叛乱',
  none: '未建制',
};

const SOURCE_KIND_ZH = {
  inhouse_dedicated_line: { label: '专精流水线 (-30%工时/-10%料)', cls: 'v2-pill-cyan' },
  inhouse_flexible_line: { label: '柔性定制工坊 (+8%装夹/-10%工时)', cls: 'v2-pill-good' },
  artisan_prototype_batch: { label: '自研独门手工小批 (+18%)', cls: 'v2-pill-purple' },
  external_oem: { label: '外部 OEM 直采 (+26% · 0排队)', cls: 'v2-pill-warn' },
};

function awaitingMaterials(job) {
  return Object.values(job?.materials_due || {}).some((qty) => num(qty) > 0);
}

function waitingBlueprint(jobs, id) {
  return jobs.some((j) => !j.contract_id && !j.house_deal_id && j.blueprint_id === id && awaitingMaterials(j));
}

const PO_STATUS_ZH = {
  open: '履约中',
  overdue_priority: '延期优先',
  partially_cancelled: '部分退单',
  cancelled: '已撤销',
  fulfilled: '已齐料',
};

function materialStatus(job) {
  const pos = toList(job?.material_orders);
  const gaps = toList(job?.material_gaps);
  if (!awaitingMaterials(job) && !pos.length && !gaps.length) return '';
  const rows = Object.entries(job.materials_ordered || {}).map(([res, qty]) => `
    <div class="v2-between" style="gap:6px">
      <span>${escapeHtml(resLabel(res))}</span>
      <span class="v2-mono">预订 ${num(qty).toFixed(3)} · ${num(job.materials_due?.[res]) > 0
        ? `还缺 ${num(job.materials_due[res]).toFixed(3)}` : '已到齐'}</span>
    </div>`);
  const poRows = pos.map((po) => {
    const st = PO_STATUS_ZH[po.status] || String(po.status || '');
    const tags = [
      po.is_replacement ? '补购' : '',
      po.route_temporarily_blocked ? '航路暂阻·保留顺位' : '',
    ].filter(Boolean).join(' · ');
    const rcvb = num(po.receivable_balance) > 0 ? ` · 应收 ${num(po.receivable_balance).toFixed(1)}` : '';
    return `<div class="v2-between" style="gap:6px;opacity:.92">
      <span>${escapeHtml(resLabel(po.resource_id))} · ${escapeHtml(st)}${tags ? ` (${escapeHtml(tags)})` : ''}</span>
      <span class="v2-mono">收 ${num(po.received_qty).toFixed(2)} / 途 ${num(po.in_transit_qty).toFixed(2)} / 待 ${num(po.pending_qty).toFixed(2)} · 约d${po.original_due_day}→d${po.latest_eta_day}${rcvb}</span>
    </div>`;
  });
  const gapRows = gaps.map((g) => `
    <div style="color:var(--warn,#eab308)">
      缺口 ${escapeHtml(resLabel(g.resource_id))} ${num(g.gap_qty).toFixed(3)}（约 ${num(g.estimated_cost).toFixed(1)} 信用）：${escapeHtml(g.reason || '')}
    </div>`);
  return `<div class="v2-col" style="font-size:11px;gap:3px" data-waiting-job="${escapeHtml(job.id)}">
    ${rows.join('')}
    ${poRows.join('')}
    ${gapRows.join('')}
    <span class="v2-muted">${job.spot_replacement ? '未发余料已按原单价退回（不足记应收），按渠道与现金约束自动补购。' : '供应商分批送达，逾期未交余量进入优先供货队列；无法履约时撤销未发并自动补购。'}</span>
  </div>`;
}

const STAGE_BUILD_ZH = ['⓪ 车间加工组件中', '① 龙骨合拢', '② 动力热控总装', '③ 试航验收'];

function hullLabel(hc) {
  return HULL_META[hc]?.label || String(hc || '');
}

function corpDockIconSvg(kind) {
  const paths = {
    starmap: '<circle cx="6" cy="18" r="2.2"/><circle cx="18" cy="6" r="2.2"/><circle cx="17" cy="17" r="1.8"/><path d="M7.8 16.2 16.2 7.8M8.2 17.8l7-.6"/>',
    shipyard: '<path d="M3 20h18"/><path d="M5 20V8l7-4 7 4v12"/><path d="M9 20v-6h6v6"/><path d="M9 10h6"/>',
    science: '<circle cx="12" cy="12" r="2.2"/><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(30 12 12)"/><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(-30 12 12)"/>',
    blueprints: '<path d="M4 17 17 4l3 3L7 20H4v-3Z"/><path d="m14 7 3 3"/><path d="M3 7h4M3 11h2M13 20h7"/>',
    orders: '<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M9 8h6M9 12h6M9 16h4"/>',
    supply: '<rect x="2" y="7" width="13" height="10" rx="1.8"/><path d="M15 10h4l3 3v4h-7Z"/><circle cx="6.5" cy="18.5" r="1.7"/><circle cx="18.5" cy="18.5" r="1.7"/>',
    prices: '<path d="M3 19h18"/><path d="m4 15 5-5 4 3 7-7"/><path d="M16 6h4v4"/>',
    concessions: '<polygon points="12 3 20 8 17 20 7 20 4 8"/><path d="M4 8h16M12 3l-3 5 3 12 3-12Z"/>',
  };
  return `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.shipyard}</svg>`;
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

function fmtPop(v) {
  const n = num(v, 0);
  const a = Math.abs(n);
  if (a >= 100_000_000) return `${(n / 100_000_000).toFixed(2)}亿`;
  if (a >= 10_000) return `${Number((n / 10_000).toFixed(1))}万`;
  if (a >= 1_000) return `${Number((n / 1_000).toFixed(1))}k`;
  return String(Math.round(n));
}

function fmtBp(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function formatLocation(loc, systemsMap) {
  if (!loc) return '总部主仓库';
  const s = String(loc);
  if (s.startsWith('system:')) {
    const id = s.slice(7);
    return `星系仓 · ${systemsMap.get(id)?.name || id}`;
  }
  if (s.startsWith('depot:')) {
    const id = s.slice(6);
    return `战备库 · ${systemsMap.get(id)?.name || id}`;
  }
  if (s.startsWith('transit:') || s.startsWith('in_transit:')) {
    const body = s.replace(/^in_transit:|^transit:/, '');
    const [from, to] = body.split('->');
    return `航道在途 (${systemsMap.get(from)?.name || from} → ${systemsMap.get(to)?.name || to})`;
  }
  return systemsMap.get(s)?.name || s;
}

function parseConcessionStatus(st) {
  const map = {
    active: { label: '正常采掘运营', cls: 'v2-pill-good' },
    suspended_blockade: { label: '⛔ 封锁停产·租期顺延', cls: 'v2-pill-warn' },
    suspended_revolt: { label: '⚔ 叛乱停产·免违约', cls: 'v2-pill-danger' },
    depleted: { label: '矿脉枯竭·退保证金', cls: 'v2-pill' },
    expired: { label: '租期届满', cls: 'v2-pill' },
    revoked: { label: '违约收回', cls: 'v2-pill-danger' },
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

const DEMO_AUDIENCES = {
  lord: '本国领主', houses: '本国贵族（定向展示）', foreign: '通航贸易伙伴', all: '国内及通航伙伴',
};

function renderShowcase(ctx, bp) {
  const id = escapeHtml(bp.id);
  const fiscal = ctx.raw?.fiscal || {};
  const card = toList(fiscal.demos).find(d => d.blueprint_id === bp.id);
  const ready = fiscal.demo_trials?.[bp.id];
  const preview = fiscal.demo_quotes?.[bp.id];
  const status = bp.prototype_tested ? '完成试航' : ready == null ? '设计方案'
    : ready > ctx.day ? `第 ${num(ready)} 日完成验证` : '技术验证完成';
  return `
    <details class="v2-fold" data-morph-key="demo-${id}">
      <summary><span>样舰展示 · ${status}</span><span class="v2-pill">${card ? '已发布' : '未发布'}</span></summary>
      <div class="v2-fold-body">
        <div class="v2-muted">验证舰按市价购料，仅用于展示，不可服役或交付。正式订单仍需投标。</div>
        ${!bp.prototype_tested && ready == null ? `
          <form data-form-demonstrator="${id}">
            <div class="v2-muted">${preview ? fmt(preview.cost,3) + ' Cr · ' + num(preview.days) + ' 日' : '无法试制'} ${escapeHtml(preview?.blocked || '')}</div>
            <button type="submit" class="v2-btn v2-btn-sm" ${!preview || preview.blocked ? 'disabled' : ''}>建造验证舰</button>
          </form>` : ''}
        ${card ? `<div>${escapeHtml(DEMO_AUDIENCES[card.audience] || card.audience)}${card.house_recipients?.length ? " · " + card.house_recipients.length + " 个家族" : ""} · ${fmt(card.price,3)} Cr · ${num(card.lead_days)} 日 · 可往返 ${num(card.round_trip_hops)} 跳 · 每跳 ${num(card.days_per_hop)} 日</div>` : ''}
        <form class="v2-col" data-form-showcase="${id}" style="gap:6px">
          <label>展示对象
            <select class="v2-input" name="audience">
              ${Object.entries(DEMO_AUDIENCES).map(([k,v]) => `<option value="${k}" ${card?.audience === k ? 'selected' : ''}>${v}</option>`).join('')}
            </select>
          </label>
          <div class="v2-row" style="flex-wrap:wrap">
            <label>参考价 Cr <input class="v2-input" name="price" type="number" min="0.001" step="0.001" value="${card ? num(card.price) : ''}" style="width:94px" required></label>
            <label>交期（日） <input class="v2-input" name="lead_days" type="number" min="1" max="3600" value="${card ? num(card.lead_days) : ''}" style="width:72px" required></label>
          </div>
          <div class="v2-row">
            <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">${card ? '更新展示' : '发布展示'}</button>
            ${card ? '<button type="submit" class="v2-btn v2-btn-sm" value="withdraw" formnovalidate>撤回展示</button>' : ''}
          </div>
        </form>
      </div>
    </details>`;
}

function construction(ctx, matches) {
  const j = ctx.corp.infra_build_queue?.find(job => matches(job.kind));
  if (!j) return '';
  return `<div class="v2-work-progress" data-morph-key="${escapeHtml(j.id)}">
    <div class="v2-between"><strong>${escapeHtml(j.label_zh)}</strong>
      <span class="v2-mono v2-cyan">${j.completed_days}/${j.total_days}天</span></div>
    <progress max="${j.total_days}" value="${j.completed_days}" aria-label="施工进度"></progress>
    <div class="v2-between"><small class="v2-muted">剩 ${j.eta_days} 天 · 可退 ${fmt(j.refundable, 3)} Cr</small>
      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-infra="${escapeHtml(j.id)}">✕ 取消施工</button></div>
  </div>`;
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

  const corp = view?.corp || view?.my_corp || {};
  const hostPolityId = corp.host_polity_id || view?.player_polity_id || '';
  const fiscal = view?.fiscal || {};
  const tariffs = {};
  for (const row of toList(fiscal.tariffs)) {
    if (row?.resource_id) tariffs[row.resource_id] = row;
  }

  const markets = view?.markets || {};
  const marketRowsMap = toMap(markets.rows, 'resource_id');
  const contracts = view?.contracts || {};
  const gov = view?.governance || {};
  const science = corp.science || {
    basic_monthly_budget: 120,
    materials_monthly_budget: 120,
    unlocked_processes: ['proc_budget_cast', 'proc_standard'],
    physics_laws: [],
    materials: [],
    components: [],
    patents: [],
  };

  const componentsList = toList(science.components);
  const componentsMap = toMap(componentsList, 'id');
  const certifiedComponents = componentsList.filter(
    (c) => c.stage?.state === 'certified' || c.stage === 'certified',
  );

  const rawInv = toList(corp.stocks);
  const warehouses = new Map();
  const stocksBySystem = new Map();
  const hqRawTotals = new Map();

  for (const entry of rawInv) {
    if (!entry) continue;
    const rawLoc = String(entry.location_label || '');
    const sysId = rawLoc.startsWith('system:') ? rawLoc.slice(7) : '';
    const locLabel = formatLocation(rawLoc, systemsMap);
    const item = entry.item_id || 'unknown';
    const qty = num(entry.quantity, 0);
    const proc = entry.process_id || null;
    const lien = entry.lien_contract_id || null;

    const row = { item, process: proc, qty, lien, sysId };
    const list = warehouses.get(locLabel) || [];
    list.push(row);
    warehouses.set(locLabel, list);

    if (sysId) {
      const sl = stocksBySystem.get(sysId) || [];
      sl.push(row);
      stocksBySystem.set(sysId, sl);
      if (sysId === corp.hq_system_id && !lien && !proc) {
        hqRawTotals.set(item, (hqRawTotals.get(item) || 0) + qty);
      }
    }
  }

  return {
    raw: view || {},
    day: num(view?.day, 0),
    corp,
    cash: num(corp.cash, 0),
    hostPolityId,
    charter: view?.charter || {},
    tariffs,
    markets,
    marketRowsMap,
    interstellarMarketOpen: Boolean(markets.interstellar_market_open),
    openMarketPartners: Array.isArray(markets.open_market_partners) ? markets.open_market_partners : [],
    domesticFirms: Array.isArray(markets.domestic_firms) ? markets.domestic_firms : [],
    systemsMap,
    planetsMap,
    depositsMap,
    science,
    componentsList,
    componentsMap,
    certifiedComponents,
    patents: toList(science.patents),
    unlockedProcesses: new Set(science.unlocked_processes || ['proc_budget_cast', 'proc_standard']),
    hullLayouts: corp.hull_layouts || {},
    blueprints: toList(corp.blueprints),
    shipyardJobs: toList(corp.shipyard_jobs),
    workshops: toList(corp.workshops),
    workshopTasks: toList(corp.workshop_tasks),
    assemblyYards: toList(corp.assembly_yards),
    toolingCatalog: toList(corp.tooling_catalog),
    convoys: toList(corp.convoys),
    corpShips: toList(corp.corp_ships),
    damagedNavalShips: toList(corp.damaged_naval_ships),
    branches: toList(corp.branches),
    rdProjects: toList(corp.rd_projects),
    filings: toList(corp.recent_filings),
    tenders: toList(contracts.tenders),
    procurements: toList(contracts.procurements),
    auctions: toList(contracts.auctions),
    concessions: toList(contracts.concessions),
    surveyShipOrders: toList(contracts.survey_ship_orders),
    houses: toList(gov.houses).filter((h) => !hostPolityId || h.polity_id === hostPolityId),
    kickbacks: toList(gov.active_kickbacks),
    houseDeals: toList(gov.active_house_deals),
    warehouses,
    stocksBySystem,
    hqRawTotals,
    shippingCost: num(fiscal.shipping_cost_per_hop_milli, 120) / 1000,
  };
}

export function createCorpV2Ui(rootEl, { sendCmd, getView, getRoomAuth, onOpenOtherRole } = {}) {
  let activeTab = 'shipyard';
  let lastView = null;
  let pendingRender = false;
  let destroyed = false;

  // Retained Canvas/SVG controllers
  let drydockScene = null;
  let corpMap = null;
  let selectedMapSystemId = '';
  let mapOverlay = 'polity';

  // V2.3 Live JIT Order Quote State (strictly fetched from Rust `POST /api/v2/order.quote`)
  const quoteIntent = {
    open: false,
    blueprint_id: '',
    contract_id: null,
    lot_id: null,
    deployment_mode: 'export',
    hull_custom_name: '',
  };
  let liveQuote = null;
  let liveQuoteError = '';
  let liveQuoteLoading = false;
  let liveQuoteSeq = 0;
  let lastQuoteDay = -1;

  // Local workshop line-editor expanded state (so user can inspect/configure any of the 7 workshops cleanly)
  const wsDraftMode = new Map();
  const wsDraftProc = new Map();
  const wsDraftSkus = new Map();

  // Science & Component Prototype Workbench draft state
  const protoDraft = {
    name: '天枢磁约束推进器 Mk-II',
    subtypeIdx: 0,
    material_family: 'superalloy',
    process_id: 'proc_standard',
    intensity_bp: 5800,
    tuning_bp: 6200,
  };
  let compPreview = null;
  let compPreviewKey = '';
  let compPreviewSeq = 0;

  // Modular Slot-Based Ship Blueprint CAD draft state
  const bpDraft = {
    name: '星铸模块化护卫舰 Mk-II',
    hull_class: 'corvette',
    process_id: 'proc_standard',
    slots: null,
    selected_slot_id: 'shell_1',
    pending_preset: 'balanced',
  };
  let bpPreviewSpecs = null;
  let bpPreviewKey = '';
  let bpPreviewError = '';
  let bpPreviewSeq = 0;

  // Block II/III inline clone state
  let cloneTargetBpId = '';
  let cloneDraftName = '';

  let shipDeployMode = 'export';
  let firmSectorFilter = 'all';
  let pricesCategoryFilter = 'all';
  let selectedExportPartner = '';
  const sellQtys = new Map();
  const surveyOrderBpDrafts = new Map();
  let charterDraft = null;
  const subTabs = {
    shipyard: 'assembly_slipways',
    rd_design: 'patents_vendors',
    starmap: 'routes',
    finance: 'filings',
    supply: 'logistics_ma',
  };
  let pendingAutoPitch = null;
  let hideGuidanceStrip = false;

  function renderCorpGuidanceStripHtml(ctx) {
    if (hideGuidanceStrip || !ctx) return '';
    const items = [];
    const pe = ctx.raw?.patent_ecosystem || {};
    const activeFronts = Array.isArray(pe.active_frontiers) ? pe.active_frontiers.length : 0;
    const unbidRfqs = ctx.tenders.filter((t) => t.status === 'open').length;
    const totalBerths = Object.values(ctx.assemblyYards || {}).reduce((s, y) => s + num(y?.berths, 0), 0);
    const busyJobs = (ctx.shipyardJobs || []).filter((j) => !j.layup_mooring).length;

    if (activeFronts === 0 && activeTab !== 'rd_design') {
      items.push({ tab: 'rd_design', step: 'science_budget', text: '🔬 尚未选定主力研发方向 · 点此勾选七大工程 →' });
    }
    if (unbidRfqs > 0 && activeTab !== 'orders') {
      items.push({ tab: 'orders', step: '', text: `🎯 有 ${unbidRfqs} 份领主军购招标待报价 →` });
    }
    if (busyJobs === 0 && totalBerths > 0 && activeTab !== 'shipyard') {
      items.push({ tab: 'shipyard', step: 'drydock_launch', text: `🏗 船坞有 ${totalBerths} 个空闲泊位 · 去排产首艘星舰 →` });
    }
    if (items.length === 0) return '';
    return `
      <div class="v2-between" data-morph-key="corp-guidance-strip" style="padding:7px 12px;margin-bottom:10px;border-radius:9px;background:rgba(14,116,144,0.16);border:1px solid rgba(56,189,248,0.34);gap:8px;flex-wrap:wrap">
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;align-items:center">
          <span class="v2-pill v2-pill-cyan" style="font-size:10.5px">💡 行动建议</span>
          ${items.slice(0, 3).map((it) => `
            <button type="button" class="v2-btn v2-btn-sm" data-corp-guide-tab="${escapeHtml(it.tab)}" data-corp-guide-step="${escapeHtml(it.step)}">${escapeHtml(it.text)}</button>
          `).join('')}
        </div>
        <button type="button" class="v2-btn v2-btn-xs v2-btn-ghost" data-corp-dismiss-guide title="本次会话隐藏行动建议条">✕</button>
      </div>
    `;
  }

  function renderSubTabBarHtml(group, activeId, items, hintHtml = '') {
    return `
      <div class="v2-subtab-bar" data-morph-key="subtab-bar-${escapeHtml(group)}" role="tablist" aria-label="二级视图切换">
        <div class="v2-subtab-pills">
          ${items.map((it) => {
            const isAct = activeId === it.id;
            return `
              <button type="button" role="tab" aria-selected="${isAct ? 'true' : 'false'}"
                class="v2-subtab-pill ${isAct ? 'is-active' : ''}"
                data-corp-subtab="${escapeHtml(it.id)}"
                data-corp-subtab-group="${escapeHtml(group)}">
                <span>${escapeHtml(it.label)}</span>
                ${it.badge != null && it.badge !== '' ? `<span class="v2-subtab-badge">${escapeHtml(it.badge)}</span>` : ''}
              </button>
            `;
          }).join('')}
        </div>
        ${hintHtml ? `<div class="v2-muted" style="font-size:11.5px">${hintHtml}</div>` : ''}
      </div>
    `;
  }

  rootEl.innerHTML = `
    <div class="v2-shell">
      <nav class="v2-dock" data-corp-dock aria-label="垄断公司主指挥坞"></nav>
      <section class="v2-stage" data-corp-stage>
        <div data-corp-sections hidden></div>
        <div data-corp-map-mount hidden></div>
        <div data-corp-scene-mount hidden></div>
        <div data-corp-body></div>
      </section>
    </div>
  `;

  const dockEl = rootEl.querySelector('[data-corp-dock]');
  const stageEl = rootEl.querySelector('[data-corp-stage]');
  const sectionsEl = rootEl.querySelector('[data-corp-sections]');
  const sections = {
    starmap: [['routes', '🗺 星区商路图'], ['mines', '⛏ 矿权拍卖与矿区']],
    rd_design: [['patents_vendors', '🏛 研发与专利'], ['laws_bench', '🔬 探针与试车'], ['blueprints', '📐 舰船蓝图设计'], ['wargear_lab', '🛡 单兵战甲研造']],
    finance: [['filings', '📑 损益财报与资本'], ['prices', '📈 全产业链物价']],
  };
  const mapMountEl = rootEl.querySelector('[data-corp-map-mount]');
  const sceneMountEl = rootEl.querySelector('[data-corp-scene-mount]');
  const bodyMountEl = rootEl.querySelector('[data-corp-body]');

  const tutorial = createCorpTutorialOverlay(rootEl, {
    sendCmd,
    getActiveTab: () => activeTab,
    setTab: (t, stepId) => setTab(t, stepId),
  });

  // --- [lego-ship-architect] ---
  const legoDesigner = createCorpLegoDesigner({
    sendCmd,
    getRoomAuth,
    requestRender: () => {
      if (activeTab === 'rd_design' && subTabs.rd_design === 'blueprints' && !isUserEditing()) renderCurrentTab(true);
    },
    onSaveAndPitch: ({ name, layout, askPrototypePrice, askPrice, alreadySubmitted }) => {
      const snapCtx = normalizeCorpView(lastView || getView?.());
      const knownBpIds = new Set(snapCtx.blueprints.map((b) => b.id));
      const cleanName = String(name || '').trim() || '积木定制巨轮';
      pendingAutoPitch = {
        knownBpIds,
        expectedName: cleanName.slice(0, 36),
        targetPolityId: snapCtx.hostPolityId || 'empire_0',
        askPrototypePrice: Math.max(100, Math.round(num(askPrototypePrice ?? askPrice, 1500))),
        pitchKind: 'new_hull_program',
        createdAtMs: Date.now(),
      };
      if (!alreadySubmitted && layout) {
        sendCmd?.({
          type: 'design_macro_block_blueprint',
          name: cleanName,
          layout,
          blueprint_id: null,
        });
      }
      setTab('orders');
      window.scrollTo({ top: 0, behavior: 'smooth' });
    },
  });

  function isUserEditing() {
    const ae = document.activeElement;
    if (!ae || !bodyMountEl.contains(ae)) return false;
    return ae.tagName === 'INPUT' || ae.tagName === 'SELECT' || ae.tagName === 'TEXTAREA';
  }

  // ==================== RUST AUTHORITATIVE QUOTES & PREVIEWS ====================
  async function fetchLiveOrderQuote() {
    if (!quoteIntent.open || !quoteIntent.blueprint_id) return;
    const auth = getRoomAuth?.() || {};
    if (!auth.roomId || !auth.token) return;
    const seq = ++liveQuoteSeq;
    liveQuoteLoading = true;
    liveQuoteError = '';
    try {
      const res = await fetch('/api/v2/order.quote', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify({
          room_id: auth.roomId,
          token: auth.token,
          blueprint_id: quoteIntent.blueprint_id,
          contract_id: quoteIntent.contract_id || null,
          deployment_mode: quoteIntent.deployment_mode || 'export',
          channel: 'auto_cheapest',
        }),
      });
      const data = await res.json();
      if (destroyed || seq !== liveQuoteSeq) return;
      liveQuoteLoading = false;
      if (!res.ok) {
        liveQuote = null;
        liveQuoteError = data?.error?.message || `HTTP ${res.status}`;
      } else {
        liveQuote = data;
        liveQuoteError = '';
        lastQuoteDay = num(lastView?.day, -1);
      }
      if (activeTab === 'shipyard' && !isUserEditing()) renderCurrentTab(true);
    } catch (err) {
      if (destroyed || seq !== liveQuoteSeq) return;
      liveQuoteLoading = false;
      liveQuoteError = err?.message || '实时核价接口暂不可用';
      if (activeTab === 'shipyard') renderCurrentTab(true);
    }
  }

  function openQuotePanel({ blueprintId, contractId = null, lotId = null, deploy = 'export' }) {
    quoteIntent.open = true;
    quoteIntent.blueprint_id = blueprintId;
    quoteIntent.contract_id = contractId;
    quoteIntent.lot_id = lotId;
    quoteIntent.deployment_mode = contractId ? 'contract' : deploy;
    quoteIntent.hull_custom_name = '';
    liveQuote = null;
    liveQuoteError = '';
    subTabs.shipyard = 'assembly_slipways';
    if (activeTab !== 'shipyard') {
      resetMorphCache(bodyMountEl);
      activeTab = 'shipyard';
    }
    fetchLiveOrderQuote();
    renderCurrentTab(true);
    requestAnimationFrame(() => {
      stageEl.querySelector('[data-jit-quote-panel]')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    });
  }

  function currentProtoSub() {
    return COMPONENT_SUBTYPES[protoDraft.subtypeIdx] || COMPONENT_SUBTYPES[0];
  }

  function compDraftKey() {
    const sub = currentProtoSub();
    const auth = getRoomAuth?.() || {};
    return [
      auth.roomId || '',
      sub.category,
      sub.subtype,
      protoDraft.material_family,
      protoDraft.process_id,
      protoDraft.intensity_bp,
      protoDraft.tuning_bp,
    ].join('|');
  }

  async function requestComponentPreview() {
    const key = compDraftKey();
    if (key === compPreviewKey && compPreview) return;
    const seq = ++compPreviewSeq;
    const sub = currentProtoSub();
    const auth = getRoomAuth?.() || {};
    try {
      const res = await fetch('/api/v2/component.preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify({
          room_id: auth.roomId || null,
          token: auth.token || null,
          category: sub.category,
          subtype: sub.subtype,
          material_family: protoDraft.material_family,
          process_id: protoDraft.process_id,
          intensity_bp: protoDraft.intensity_bp,
          tuning_bp: protoDraft.tuning_bp,
        }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      if (destroyed || seq !== compPreviewSeq) return;
      compPreview = data;
      compPreviewKey = key;
      if (activeTab === 'rd_design' && subTabs.rd_design !== 'blueprints' && !isUserEditing()) renderCurrentTab(true);
    } catch {
      // Ignore transient preview errors
    }
  }

  function bpDraftKey() {
    const auth = getRoomAuth?.() || {};
    const slotsStr = Array.isArray(bpDraft.slots)
      ? bpDraft.slots.map((s) => `${s.slot_id}:${s.component_id}`).join(',')
      : `preset:${bpDraft.pending_preset}`;
    return `${auth.roomId || ''}|${bpDraft.hull_class}|${bpDraft.process_id}|${slotsStr}`;
  }

  async function requestBlueprintPreview() {
    const key = bpDraftKey();
    if (key === bpPreviewKey && bpPreviewSpecs) return;
    const seq = ++bpPreviewSeq;
    const auth = getRoomAuth?.() || {};
    bpPreviewError = '';
    try {
      const body = {
        room_id: auth.roomId || null,
        token: auth.token || null,
        hull_class: bpDraft.hull_class,
        process_id: bpDraft.process_id,
      };
      if (Array.isArray(bpDraft.slots) && bpDraft.slots.length > 0 && !bpDraft.pending_preset) {
        body.slots = bpDraft.slots;
      } else {
        body.auto_preset = bpDraft.pending_preset || 'balanced';
      }
      const res = await fetch('/api/v2/blueprint.preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify(body),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      if (destroyed || seq !== bpPreviewSeq) return;
      bpPreviewSpecs = data;
      if (Array.isArray(data.slots)) {
        bpDraft.slots = data.slots;
        bpDraft.pending_preset = null;
      }
      bpPreviewKey = bpDraftKey();
      if (activeTab === 'rd_design' && subTabs.rd_design === 'blueprints' && !isUserEditing()) renderCurrentTab(true);
    } catch (err) {
      if (destroyed || seq !== bpPreviewSeq) return;
      bpPreviewError = err?.message || '后端验算暂不可用';
      if (activeTab === 'rd_design' && subTabs.rd_design === 'blueprints') renderCurrentTab(true);
    }
  }

  function renderDock(ctx) {
    const openOrders =
      ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted').length +
      ctx.houseDeals.length +
      ctx.surveyShipOrders.length +
      ctx.damagedNavalShips.length;
    const protoAttention = ctx.componentsList.filter(
      (c) => !c.is_baseline_gen0 && (c.stage?.state === 'needs_iteration' || c.stage === 'needs_iteration'),
    ).length;
    const concAlerts =
      ctx.kickbacks.length +
      (ctx.corp.receivership_active ? 1 : 0) +
      (ctx.charter?.pending_proposal?.proposer?.kind === 'lord' ? 1 : 0);

    const badges = {
      starmap: countBlindBoxAlerts(ctx.raw) + ctx.auctions.length,
      shipyard: ctx.shipyardJobs.length + ctx.workshopTasks.length,
      rd_design: protoAttention,
      orders: openOrders,
      supply: ctx.convoys.length,
      finance: concAlerts,
    };

    morphHtml(dockEl, CORP_TABS.map((t) => `
      <button type="button" class="v2-dock-btn ${activeTab === t.id ? 'is-active' : ''}" data-tab="${t.id}" title="${escapeHtml(t.title)}">
        ${corpDockIconSvg(t.icon)}
        <span>${t.label}</span>
        ${badges[t.id] > 0 ? `<span class="v2-dock-badge">${badges[t.id]}</span>` : ''}
      </button>
    `).join(''));
  }

  function renderCorpTimedOpsStripHtml(rawView) {
    const ops = toList(rawView?.timed_ops);
    if (!ops.length) return '';
    return `
      <details class="v2-fold" open style="margin-bottom:10px;border:1px solid rgba(56,189,248,0.28);background:rgba(15,23,42,0.55);border-radius:8px;padding:6px 10px">
        <summary style="cursor:pointer;font-size:12px;color:#7dd3fc">
          ⏳ 在途实验室探针与船坞工单（${ops.length} 项 · 实时进度 / 可随时中止退费）
        </summary>
        <div class="v2-col" style="gap:6px;margin-top:7px">
          ${ops.map((op) => {
            const pct = Math.max(0, Math.min(100, Math.round((num(op.completed_days, 0) / Math.max(1, num(op.total_days, 1))) * 100)));
            const refCr = num(op.refundable, 0);
            return `
              <div style="display:flex;align-items:center;gap:8px;padding:5px 8px;border-radius:6px;background:rgba(0,0,0,0.3);border:1px solid rgba(148,163,184,0.18);font-size:11.5px">
                <span style="min-width:170px;font-weight:600;color:#e2e8f0">${escapeHtml(op.label_zh)}</span>
                <progress value="${num(op.completed_days, 0)}" max="${Math.max(1, num(op.total_days, 1))}" style="flex:1;height:10px"></progress>
                <span class="v2-mono v2-cyan" style="min-width:86px;text-align:right">${pct}% · 剩${num(op.days_left, 0)}日</span>
                ${refCr > 0 ? `<span class="v2-mono" style="color:#fde68a;font-size:11px">退~${fmt(refCr, 0)}Cr</span>` : ''}
                <button type="button" class="v2-btn v2-btn-sm v2-btn-danger"
                  data-cancel-timed-op="${escapeHtml(op.cancel_command)}"
                  data-job-id="${escapeHtml(op.job_id)}"
                  data-target-id="${escapeHtml(op.target_id)}">✕ 取消</button>
              </div>
            `;
          }).join('')}
        </div>
      </details>
    `;
  }

  function paintBody(html) {
    const strip = html ? renderCorpTimedOpsStripHtml(lastView || getView?.()) : '';
    morphHtml(bodyMountEl, strip + html);
  }

  // ==================== TAB 1: SECTOR TRADE ROUTE & ORE STAR MAP ====================
  function ensureMapMounted(ctx) {
    if (!corpMap) {
      mapMountEl.innerHTML = `
        <div class="v2-corp-map-layout">
          <div class="v2-corp-map-stage">
            <canvas class="v2-corp-map-canvas" data-corp-map-canvas></canvas>
            <div class="v2-corp-map-hud">
              <div class="v2-seg">
                <button type="button" data-map-ov="polity" class="is-active">疆域与矿区</button>
                <button type="button" data-map-ov="governance">封臣商机</button>
                <button type="button" data-map-ov="distance">首都跳数</button>
                <button type="button" data-map-ov="war">封锁与咽喉</button>
              </div>
              <button type="button" class="v2-btn v2-btn-sm" data-map-fit>⌖ 居中总览</button>
            </div>
            <div class="v2-map-legend" data-corp-map-legend><span class="v2-res-legend-item" style="color:#f6dc9b">${nobleShieldLegendSvg(12)}<span>分封世家</span></span><span class="v2-res-legend-item" style="color:#bae6fd">${governorSealSvg(12)}<span>流官总督</span></span><span style="opacity:.35">|</span>${renderMapResourceLegendHtml()}</div>
          </div>
          <div class="v2-col" data-corp-map-dossier></div>
        </div>
      `;
      const canvas = mapMountEl.querySelector('[data-corp-map-canvas]');
      corpMap = createGalaxyV2Map(canvas, {
        role: 'corp',
        onSelectSystem: (sys) => {
          selectedMapSystemId = (typeof sys === 'string' ? sys : sys?.id) || '';
          if (lastView) renderMapDossier(normalizeCorpView(lastView));
        },
      });
      mapMountEl.addEventListener('click', (ev) => {
        const ovBtn = ev.target.closest('[data-map-ov]');
        if (ovBtn) {
          mapOverlay = ovBtn.dataset.mapOv;
          corpMap?.setOverlay(mapOverlay);
          mapMountEl.querySelectorAll('[data-map-ov]').forEach((b) =>
            b.classList.toggle('is-active', b.dataset.mapOv === mapOverlay),
          );
          return;
        }
        if (ev.target.closest('[data-map-fit]')) corpMap?.fitToScreen();
      });
    }
    if (!selectedMapSystemId) {
      selectedMapSystemId = ctx.corp.hq_system_id || Array.from(ctx.systemsMap.keys())[0] || '';
      if (selectedMapSystemId) corpMap.setSelected(selectedMapSystemId);
    }
    corpMap.update(ctx.raw);
    renderMapDossier(ctx);
  }

  function renderMapDossier(ctx) {
    const dosEl = mapMountEl.querySelector('[data-corp-map-dossier]');
    if (!dosEl) return;
    const sys = ctx.systemsMap.get(selectedMapSystemId);
    if (!sys) {
      morphHtml(dosEl, `${renderVoidSwarmMapAlertHtml(ctx.raw)}${renderBlindBoxStarMapAlertsHtml(ctx.raw)}<div class="v2-card"><div class="v2-empty">点击左侧星图任意恒星系，勘查矿脉储量、自采矿仓库、封锁态势与分厂选址。</div></div>`);
      return;
    }

    const localStocks = ctx.stocksBySystem.get(sys.id) || [];
    const sysConcs = ctx.concessions.filter((c) => c.system_id === sys.id);
    const sysAuctions = ctx.auctions.filter((a) => a.system_id === sys.id);
    const sysConvoys = ctx.convoys.filter((cv) => cv.from_system_id === sys.id || cv.to_system_id === sys.id);
    const isHq = sys.id === ctx.corp.hq_system_id;
    const blockaded = num(sys.blockaded_days) > 0 || Boolean(sys.occupied_by);

    morphHtml(dosEl, `
      ${renderVoidSwarmMapAlertHtml(ctx.raw)}
      ${renderBlindBoxStarMapAlertsHtml(ctx.raw)}
      <div class="v2-card">
        <div class="v2-between">
          <div>
            <div class="v2-mono v2-cyan" style="font-size:10.5px">SECTOR LOGISTICS DOSSIER // ${escapeHtml(sys.id)}</div>
            <h3 style="margin:2px 0;font-size:16px">${escapeHtml(sys.name)} ${isHq ? '<span class="v2-pill v2-pill-cyan">企业总部总装星港</span>' : ''}</h3>
          </div>
          ${blockaded ? '<span class="v2-pill v2-pill-danger">⛔ 战火封锁断航</span>' : '<span class="v2-pill v2-pill-good">✓ 航道畅通</span>'}
        </div>

        <div class="v2-col" style="margin-top:10px;gap:8px">
          <div style="padding:8px;border-radius:6px;background:rgba(0,0,0,0.3)">
            <div class="v2-mono v2-muted" style="font-size:11px;margin-bottom:4px">📍 本星系自采矿权库存 (${localStocks.length} 批 · JIT 造船自动抵扣)</div>
            ${localStocks.length === 0 ? '<div class="v2-muted" style="font-size:11.5px">当地无企业自采矿库存</div>' : localStocks.map((st) => `
              <div class="v2-between" style="font-size:12px;margin-top:3px">
                <span>${escapeHtml(resLabel(st.item))}</span>
                <div class="v2-row" style="gap:6px">
                  <strong class="v2-mono">${fmt(st.qty, 1)}</strong>
                  ${!isHq && !st.process && !st.lien && !blockaded ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-haul-from="${escapeHtml(sys.id)}" data-haul-item="${escapeHtml(st.item)}" data-haul-qty="${Math.floor(st.qty)}">运回总部</button>` : ''}
                </div>
              </div>
            `).join('')}
          </div>

          ${(sys.planets || []).map((pl) => {
            const ownedByHost = pl.owner_polity === ctx.hostPolityId && pl.stage === 'operational';
            const hasRefinery = ctx.branches.some((b) => b.planet_id === pl.id && b.kind === 'regional_refinery');
            const hasFwdDock = ctx.branches.some((b) => b.planet_id === pl.id && b.kind === 'forward_shipyard');
            return `
              <div class="v2-bay-card" style="padding:9px 10px">
                <div class="v2-between">
                  <strong>🌍 ${escapeHtml(pl.name)}</strong>
                  <span class="v2-pill">${escapeHtml(GOV_MODE_ZH[pl.governance_mode] || pl.governance_mode || '未建制')}</span>
                </div>
                <div class="v2-muted" style="font-size:11px">可工作人口 ${fmtPop(num(pl.population) * 1_000_000)} · 稳定度 ${fmtBp(pl.stability_bp)} · 基建 ${fmtBp(pl.infra_score_bp)}</div>
                ${(pl.deposits || []).map((d) => {
                  const st = getResourceSpec(d.resource_id);
                  return `
                  <div class="v2-between" style="font-size:11.5px;padding-top:4px;border-top:1px dashed rgba(148,163,184,0.16)">
                    <span class="v2-res-legend-item" style="color:${st.textColor}">${resourceIconSvg(d.resource_id, 12)}<span>${escapeHtml(resLabel(d.resource_id))} (品位 ${(num(d.richness_bp) / 10000).toFixed(1)}x · Lv.${d.infra_level})</span></span>
                    <span class="v2-mono">${d.concession_id ? '<b class="v2-good">已特许</b>' : `月潜 ${fmt(d.base_capacity, 0)}`}</span>
                  </div>
                `;
                }).join('')}
                ${ownedByHost ? `
                  <div class="v2-row" style="margin-top:6px;gap:5px;flex-wrap:wrap">
                    ${construction(ctx, k => k.planet_id === pl.id && k.kind === "regional_refinery") || (hasRefinery ? '<span class="v2-pill v2-pill-good">✓ 已有区域精炼厂</span>' : `<button type="button" class="v2-btn v2-btn-sm" data-build-branch="${escapeHtml(pl.id)}" data-branch-kind="regional_refinery">＋建区域精炼厂 (650)</button>`)}
                    ${construction(ctx, k => k.planet_id === pl.id && k.kind === "forward_shipyard") || (hasFwdDock ? '<span class="v2-pill v2-pill-cyan">✓ 已有前进小型分船坞</span>' : `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-build-branch="${escapeHtml(pl.id)}" data-branch-kind="forward_shipyard">＋建前进小型分船坞 (1100)</button>`)}
                  </div>
                ` : ''}
              </div>
            `;
          }).join('')}

          ${sysAuctions.length > 0 ? `<button type="button" class="v2-btn v2-btn-primary" data-jump-tab="starmap" data-jump-section="mines">🏛 本星系有 ${sysAuctions.length} 处矿权挂牌拍卖 → 去竞标</button>` : ''}
          ${sysConcs.length > 0 ? `<div class="v2-pill v2-pill-good">本星系运营中特许矿权：${sysConcs.length} 处</div>` : ''}
          ${sysConvoys.length > 0 ? `<div class="v2-pill v2-pill-cyan">途经本星系在途船队：${sysConvoys.length} 支</div>` : ''}
        </div>
      </div>
    `);
  }

  // ==================== TAB 2: 3 SCALED ASSEMBLY YARDS, 7 COMPONENT WORKSHOPS & LIVE JIT QUOTE ====================
  function renderJitQuotePanel(ctx) {
    if (!quoteIntent.open) return '';
    const q = liveQuote;
    const bp = ctx.blueprints.find((b) => b.id === quoteIntent.blueprint_id);
    const scale = q?.yard_scale || bp?.yard_scale || HULL_META[bp?.hull_class]?.scale || 'small';
    const isBespoke = scale === 'medium' || scale === 'capital';
    const canFleet = ['freighter', 'mining', 'colony'].includes(bp?.hull_class || q?.hull_class || '');

    return `
      <div class="v2-jit-quote-sheet" data-jit-quote-panel>
        <div class="v2-between" style="flex-wrap:wrap;gap:8px">
          <div>
            <div class="v2-mono v2-cyan" style="font-size:10.5px">造船成本 · 原料实时单价</div>
            <strong style="font-size:15.5px;color:#f0f9ff">
              📋 ${escapeHtml(q?.blueprint_name || bp?.name || quoteIntent.blueprint_id)}
              ${quoteIntent.lot_id ? `<span class="v2-pill v2-pill-cyan" style="margin-left:6px">军购批次 ${escapeHtml(quoteIntent.lot_id)}</span>` : ''}
            </strong>
          </div>
          <div class="v2-row" style="gap:6px">
            <button type="button" class="v2-btn v2-btn-sm" data-refresh-quote>↻ 刷新实时价</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-close-quote>✕ 关闭</button>
          </div>
        </div>

        <div class="v2-row" style="flex-wrap:wrap;gap:10px;align-items:center">
          ${!quoteIntent.contract_id && canFleet ? `
            <div class="v2-seg">
              <button type="button" class="${quoteIntent.deployment_mode === 'export' ? 'is-active' : ''}" data-quote-deploy="export">完工挂牌</button>
              <button type="button" class="${quoteIntent.deployment_mode === 'corp_fleet' ? 'is-active' : ''}" data-quote-deploy="corp_fleet">编入自营船队</button>
            </div>
          ` : ''}
          <label class="v2-row" style="font-size:12px;flex:1;min-width:210px">
            <span class="v2-muted">${isBespoke ? '⚓ 定制专属舰名 (推荐)' : '可选舰名'}</span>
            <input type="text" class="v2-input v2-mono" data-quote-hull-name
              placeholder="${isBespoke ? '如：星穹无畏号 / 曙光 Block II' : '留空自动编号'}"
              value="${escapeHtml(quoteIntent.hull_custom_name)}" style="flex:1">
          </label>
        </div>

        ${liveQuoteLoading ? '<div class="v2-muted v2-mono" style="font-size:12px">⏳ 正在查询原料价格和车间排期…</div>' : ''}
        ${liveQuoteError ? `<div class="v2-contraband-banner">⚠ 实时核价失败：${escapeHtml(liveQuoteError)}</div>` : ''}

        ${q ? `
          ${Array.isArray(q.errors) && q.errors.length > 0 ? `
            <div class="v2-contraband-banner">
              <strong>🚨 ${q.can_stage ? '部分原料待供应商送达，可先安排造船' : '暂时无法建造'}</strong>
              <ul style="margin:4px 0 0 18px;padding:0;font-size:11.5px">
                ${q.errors.map((e) => `<li>${escapeHtml(e)}</li>`).join('')}
              </ul>
            </div>
          ` : ''}

          <!-- Lead-time & Pricing Summary Strip -->
          <div class="v2-grid-4" style="gap:8px">
            <div class="v2-stat-box">
              <span>对应总装厂与批次</span>
              <strong class="v2-cyan">${escapeHtml(YARD_SCALE_MAP.get(q.yard_scale)?.short || q.yard_scale)} · #${num(q.series_index) + 1}</strong>
              <small class="v2-muted">${q.yard_scale === 'small' ? `量产工时系数 ${fmtBp(q.series_learning_bp)}` : '中/巨舰定制 (无量产折扣)'}</small>
            </div>
            <div class="v2-stat-box">
              <span>齐料后预计工期</span>
              <strong class="v2-warn">${q.estimated_build_days} 日</strong>
              <small class="v2-muted">车间 ${q.workshop_wait_days}d + 总装 ${q.assembly_days}d${q.bottleneck_workshop_id ? ` · 瓶颈:${escapeHtml(WORKSHOP_META_MAP.get(q.bottleneck_workshop_id)?.short || q.bottleneck_workshop_id)}` : ''}</small>
            </div>
            <div class="v2-stat-box">
              <span>造船总成本</span>
              <strong class="${q.affordable ? 'v2-good' : 'v2-danger'}">${num(q.grand_total_cash_due).toFixed(3)}</strong>
              <small class="v2-muted">物料 ${fmt(q.materials_total, 1)} + 加工/OEM ${fmt(q.components_oem_surcharge, 1)}${num(q.concession_savings) > 0 ? ` · 库存抵 ${fmt(q.concession_savings, 1)}` : ''}</small>
            </div>
            <div class="v2-stat-box">
              <span>可用资金</span>
              <strong class="v2-mono">${fmt(q.corp_cash_available, 1)}</strong>
              <small class="v2-mono v2-muted">原料自动采购</small>
            </div>
          </div>

          <div class="v2-grid-2" style="gap:10px">
            <!-- Component Workshop Lines -->
            <div style="padding:9px 10px;border-radius:7px;background:rgba(0,0,0,0.34);border:1px solid var(--v2-border)">
              <div class="v2-mono v2-cyan" style="font-size:11px;margin-bottom:6px">🏭 七大组件车间按单排产明细 (${(q.component_lines || []).length} 类部件)</div>
              <div class="v2-col" style="gap:5px;font-size:11.5px">
                ${(q.component_lines || []).map((cl) => {
                  const sk = SOURCE_KIND_ZH[cl.source_kind] || { label: cl.source_kind, cls: 'v2-pill' };
                  const wsShort = WORKSHOP_META_MAP.get(cl.workshop_id)?.short || cl.workshop_id;
                  return `
                    <div class="v2-between" style="gap:6px;padding-bottom:4px;border-bottom:1px dashed rgba(148,163,184,0.14)">
                      <div>
                        <strong>${escapeHtml(cl.component_name)} ×${cl.quantity}</strong>
                        <span class="v2-muted" style="font-size:10.5px"> [${escapeHtml(wsShort)}]</span>
                        <div><span class="v2-pill ${sk.cls}" style="font-size:10px">${sk.label}</span></div>
                      </div>
                      <div class="v2-mono" style="text-align:right;font-size:11px">
                        <div>${num(cl.subtotal_surcharge) > 0 ? `+${fmt(cl.subtotal_surcharge, 1)}` : '<span class="v2-good">0 溢价</span>'}</div>
                        <small class="v2-muted">${cl.queue_wait_days > 0 ? `排队+加工 ${cl.queue_wait_days}d` : '直采无排队'}</small>
                      </div>
                    </div>
                  `;
                }).join('')}
              </div>
            </div>

            <!-- Live Material Pricing Lines -->
            <div style="padding:9px 10px;border-radius:7px;background:rgba(0,0,0,0.34);border:1px solid var(--v2-border)">
              <div class="v2-mono v2-warn" style="font-size:11px;margin-bottom:6px">💹 原料单价与用量 (关税净额 ${fmt(q.tariff_net_total, 1)})</div>
              <div class="v2-col" style="gap:5px;font-size:11.5px">
                ${(q.material_lines || []).map((ml) => `
                  <div class="v2-between" style="gap:6px;padding-bottom:4px;border-bottom:1px dashed rgba(148,163,184,0.14)">
                    <div>
                      <strong>${escapeHtml(resLabel(ml.resource_id))}</strong>
                      <span class="v2-mono v2-muted"> 需 ${fmt(ml.required_qty, 1)}${num(ml.concession_credit_qty) > 0 ? ` (库存抵 ${fmt(ml.concession_credit_qty, 1)})` : ''}</span>
                      <div class="v2-muted" style="font-size:10.5px">${ml.embargo_blocked ? '<span class="v2-danger">⛔ 硬禁运阻断</span>' : escapeHtml(ml.note || ml.channel)}</div>
                    </div>
                    <div class="v2-mono" style="text-align:right;font-size:11px">
                      <strong>${fmt(ml.subtotal, 1)}</strong>
                      <div class="v2-muted">@${num(ml.unit_price).toFixed(3)}</div>
                    </div>
                  </div>
                `).join('')}
              </div>
            </div>
          </div>

          <div class="v2-between" style="padding-top:6px;border-top:1px solid rgba(56,189,248,0.25);flex-wrap:wrap;gap:8px">
            <span class="v2-muted" style="font-size:11.5px">
              ${quoteIntent.contract_id ? '军购签约后自动备料排产。' : '选择建造后，船厂按当前价格一次付清材料及加工费。缺料时自动等货，齐料后开工。'}
            </span>
            ${!quoteIntent.contract_id ? `<button type="button" class="v2-btn v2-btn-primary v2-btn-lg" data-build-ship="${escapeHtml(quoteIntent.blueprint_id)}" data-blueprint-details
              ${liveQuoteLoading || !(q.valid || q.can_stage) || !q.affordable || waitingBlueprint(ctx.shipyardJobs, quoteIntent.blueprint_id) ? 'disabled' : ''}>
              ${waitingBlueprint(ctx.shipyardJobs, quoteIntent.blueprint_id) ? '已排产 · 等待到货' : '建造此舰'}
            </button>` : ''}
          </div>
        ` : ''}
      </div>
    `;
  }

  function renderShipyardTab(ctx) {
    if (!drydockScene) {
      drydockScene = mountCorpDrydockScene(sceneMountEl, {
        onUpgradeWorkshop: (wsId) => sendCmd?.({ type: 'upgrade_workshop', workshop_id: wsId }),
      });
    }
    drydockScene.update(ctx);

    // Refresh open JIT quote automatically when simulation day advances!
    if (quoteIntent.open && lastQuoteDay !== ctx.day && !liveQuoteLoading) {
      fetchLiveOrderQuote();
    }

    const jobs = ctx.shipyardJobs;
    const wfBp = num(ctx.corp.workforce_eff_bp, 10000);
    const overtime = Boolean(ctx.corp.overtime_shift);
    const yardMap = new Map(ctx.assemblyYards.map((y) => [y.scale, y]));
    const wsMap = new Map(ctx.workshops.map((w) => [w.id, w]));
    const bpMap = new Map(ctx.blueprints.map((b) => [b.id, b]));

    const queuedLots = [];
    for (const c of ctx.procurements) {
      if (!c.seller_is_player_corp || c.status !== 'active') continue;
      for (const lot of c.lots || []) {
        if (lot.status === 'queued') queuedLots.push({ contract: c, lot });
      }
    }

    const smallB = num(yardMap.get('small')?.berths, 2);
    const medB = num(yardMap.get('medium')?.berths, 1);
    const capB = num(yardMap.get('capital')?.berths, 0);
    const curSub = subTabs.shipyard || 'assembly_slipways';

    paintBody(`
      ${renderCorpGuidanceStripHtml(ctx)}
      <div class="v2-card" style="padding:10px 14px">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px">
          <div class="v2-row" style="gap:8px">
            <div class="v2-stat-box"><span>分级总装泊位 (小/中/巨)</span><strong class="v2-cyan">${smallB} / ${medB} / ${capB}</strong></div>
            <div class="v2-stat-box"><span>排产舰船 / 车间任务</span><strong class="v2-warn">${jobs.length} 艘 · ${ctx.workshopTasks.length} 批</strong></div>
            <div class="v2-stat-box"><span>星球工位充裕度</span><strong class="${wfBp < 8500 ? 'v2-danger' : 'v2-good'}">${fmtBp(wfBp)}</strong></div>
            <div class="v2-stat-box"><span>累计预订原料</span><strong>${ctx.corp.advance_purchases?.[0] ?? 0} 批 · ${fmt(ctx.corp.advance_purchases?.[1] ?? 0, 2)}</strong></div>
            <div class="v2-stat-box"><span>待售成舰</span><strong class="v2-warn">${ctx.corp.unsold_hulls ?? '—'} 艘${ctx.corp.freighter_inquiry ? ' · 运输单在建' : ''}</strong></div>
            <div class="v2-stat-box"><span>累计交付</span><strong class="v2-good">${num(ctx.corp.total_deliveries)} 艘</strong></div>
          </div>
          <div class="v2-row" style="gap:6px">
            <button type="button" class="v2-btn v2-btn-sm ${overtime ? 'v2-btn-amber' : ''}" data-toggle-shift="${!overtime}">
              ${overtime ? '🔥 双班赶工中 (+60%工时)' : '⏱ 切换双班赶工'}
            </button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-reopen-tut>🎓 总师教学</button>
          </div>
        </div>
      </div>

      ${renderSubTabBarHtml(
        'shipyard',
        curSub,
        [
          {
            id: 'assembly_slipways',
            label: '🏗 三级总装船台与泊位快改',
            badge: `${jobs.length}/${smallB + medB + capB} 泊位`,
          },
          {
            id: 'component_workshops',
            label: '⚙ 七大组件车间与产线模具',
            badge: `${ctx.workshopTasks.length} 排产 · 7 车间`,
          },
        ],
        '自动采购 · 锁价后分批到货 · 齐料开工',
      )}

      ${curSub === 'assembly_slipways' ? `
        <div class="v2-col" data-morph-key="shipyard-sub-slipways" style="gap:11px">
          ${renderJitQuotePanel(ctx)}

          <div class="v2-card" style="padding:12px 14px">
            <div class="v2-card-title">
              <span>🏗 三级最终总装厂（按船型规模匹配：小舰量产学习曲线 vs 中/巨舰一舰一型定制）</span>
              <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-jump-tab="rd_design" data-jump-section="blueprints">🔧 前往在港巨舰室内快改工坊 →</button>
            </div>
            <div class="v2-yard-grid">
              ${YARD_SCALE_META.map((ym) => {
                const yState = yardMap.get(ym.scale) || { berths: 0, daily_labor_per_berth: 36 };
                const scaleJobs = jobs.filter((j) => (j.yard_scale || 'small') === ym.scale);
                const canExpand = num(yState.berths) < ym.maxBerths;
                return `
                  <div class="v2-yard-card" style="border-color:${ym.accent}55">
                    <div class="v2-yard-art-wrap">
                      <img src="${escapeHtml(ym.art)}" alt="${escapeHtml(ym.title)}" decoding="sync">
                      <div class="v2-yard-art-scrim"></div>
                      <div class="v2-yard-art-overlay">
                        <div>
                          <strong style="color:#f8fafc;font-size:13.5px;display:block">${escapeHtml(ym.title)}</strong>
                          <small style="color:#cbd5e1;font-size:10.5px">${escapeHtml(ym.hulls)}</small>
                        </div>
                        <span class="v2-pill v2-mono" style="border-color:${ym.accent};color:${ym.accent}">${scaleJobs.length}/${yState.berths} 泊位</span>
                      </div>
                    </div>
                    <div class="v2-yard-body" style="padding:9px 11px;gap:6px">
                      <div class="v2-muted" style="font-size:10.8px;line-height:1.4">${escapeHtml(ym.seriesNote)}</div>
                      <div class="v2-between v2-mono" style="font-size:11px">
                        <span>单坞日合拢: <b>${yState.daily_labor_per_berth} h/日</b></span>
                        ${construction(ctx, k => k.scale === ym.scale) || (canExpand
                          ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-expand-yard="${ym.scale}">＋扩建泊位 (${ym.expandCost})</button>`
                          : '<span class="v2-pill v2-pill-good">泊位已满编</span>')}
                      </div>

                      ${scaleJobs.length === 0
                        ? `<div class="v2-muted" style="font-size:11px;padding:5px 8px;border-radius:6px;background:rgba(0,0,0,0.28)">${yState.berths === 0 ? '尚未建成泊位，扩建后即可承建此类舰艇。' : '当前空闲待命，在下方选择蓝图建造。'}</div>`
                        : scaleJobs.map((job) => {
                          const bp = bpMap.get(job.blueprint_id);
                          const pct = Math.min(100, Math.round((num(job.completed_labor) / Math.max(1, num(job.total_labor))) * 100));
                          const stg = Math.min(3, Math.max(0, num(job.stage_index)));
                          const waiting = awaitingMaterials(job);
                          const ms = job.milestone_schedule || null;
                          const inLayup = Boolean(ms?.in_layup_mooring);
                          const fundingHold = Boolean(ms?.funding_hold);
                          const holdDays = num(ms?.funding_hold_days, 0);
                          const canLayup = Boolean(ms) && fundingHold && !inLayup && holdDays >= 90;
                          const canResumeLayup = Boolean(ms) && inLayup;
                          const canForeclose = Boolean(ms) && inLayup && holdDays >= 1080;
                          const canCancel = job.can_cancel;
                          const label = job.hull_custom_name || bp?.name || job.blueprint_id;
                          const badgeTxt = inLayup
                            ? `轨道封存 (${holdDays}d)`
                            : fundingHold
                              ? `资金断供 (${holdDays}d)`
                              : (waiting ? '已全款锁价 · 待料' : STAGE_BUILD_ZH[stg]);
                          return `
                            <div style="padding:6px 8px;border-radius:6px;background:rgba(0,0,0,0.34);border:1px solid ${fundingHold || inLayup ? 'rgba(245,158,11,0.48)' : 'rgba(56,189,248,0.22)'}">
                              <div class="v2-between" style="font-size:11.5px">
                                <strong>${escapeHtml(label)}</strong>
                                <span class="v2-pill ${fundingHold || inLayup || stg === 0 ? 'v2-pill-warn' : 'v2-pill-cyan'}" style="font-size:10px">${badgeTxt}</span>
                              </div>
                              ${materialStatus(job)}
                              <div class="v2-bar" style="margin:4px 0"><div class="v2-bar-fill" style="width:${pct}%"></div></div>
                              <div class="v2-between v2-mono" style="font-size:10.5px;color:#94a3b8;gap:6px;flex-wrap:wrap">
                                <span>${job.completed_labor}/${job.total_labor}h (${pct}%)${job.frozen_origin?.hull_serial ? ` · ${escapeHtml(job.frozen_origin.hull_serial)}` : ''}</span>
                                <div class="v2-row" style="gap:4px">
                                  ${canLayup ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" style="padding:1px 6px;font-size:10px" data-layup-job="${escapeHtml(job.id)}" data-resume-layup="false" title="断供超90天可拖入轨道封存锚地腾出主船坞">⚓ 拖入轨道封存</button>` : ''}
                                  ${canResumeLayup ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" style="padding:1px 6px;font-size:10px" data-layup-job="${escapeHtml(job.id)}" data-resume-layup="true" title="买方续资后拖回船坞复工">🔧 拖回船坞复工</button>` : ''}
                                  ${canForeclose ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" style="padding:1px 6px;font-size:10px" data-foreclose-layup="${escapeHtml(job.id)}" title="断供超36个月依法结清托管并没收半成品船体转售">⚖ 依法法拍收船</button>` : ''}
                                  ${canCancel ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-build="${escapeHtml(job.id)}" title="退回未结料款和未完成工时费，已交付原料归库">✕ 取消造船</button>` : '<span class="v2-muted">签约订单 · 不可单方撤销</span>'}
                                </div>
                              </div>
                            </div>
                          `;
                        }).join('')}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

          <div class="v2-card" style="padding:12px 14px">
            <div class="v2-between" style="margin-bottom:8px;flex-wrap:wrap;gap:8px">
              <div class="v2-card-title" style="margin:0"><span>🚀 选择蓝图建造 (${ctx.blueprints.length} 款已定型)</span></div>
              <div class="v2-seg">
                <button type="button" class="${shipDeployMode === 'export' ? 'is-active' : ''}" data-deploy-mode="export">默认完工挂牌</button>
                <button type="button" class="${shipDeployMode === 'corp_fleet' ? 'is-active' : ''}" data-deploy-mode="corp_fleet">民船编入自营队</button>
              </div>
            </div>

            ${queuedLots.length > 0 ? `
              <div class="v2-col" style="margin-bottom:8px">
                <div class="v2-mono v2-cyan" style="font-size:11px">军购自动排产队列 (${queuedLots.length})</div>
                ${queuedLots.map(({ contract, lot }) => `
                  <div class="v2-between" style="padding:7px 10px;border-radius:6px;background:rgba(56,189,248,0.09);border:1px solid rgba(56,189,248,0.3)">
                    <div>
                      <strong class="v2-mono">${escapeHtml(lot.lot_id)}</strong> · ${escapeHtml(hullLabel(contract.hull_class))}
                      <div class="v2-muted" style="font-size:11px">合同单价 ${fmt(lot.unit_price)} · 交期第 ${contract.deadline_day} 日</div>
                    </div>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary"
                      data-open-quote="${escapeHtml(contract.blueprint_id || ctx.blueprints[0]?.id || '')}"
                      data-contract="${escapeHtml(contract.id)}"
                      data-lot="${escapeHtml(lot.lot_id)}">查看原料价格</button>
                  </div>
                `).join('')}
              </div>
            ` : ''}

            <div class="v2-grid-2 v2-corp-scroll-grid" style="gap:7px">
              ${[...ctx.blueprints].sort((a, b) => {
                const sa = a.yard_scale || HULL_META[a.hull_class]?.scale || 'small';
                const sb = b.yard_scale || HULL_META[b.hull_class]?.scale || 'small';
                const ba = num(yardMap.get(sa)?.berths, 0) > 0 ? 1 : 0;
                const bb = num(yardMap.get(sb)?.berths, 0) > 0 ? 1 : 0;
                if (ba !== bb) return bb - ba;
                return num(a.estimated_cost, 0) - num(b.estimated_cost, 0);
              }).map((bp) => {
                const scale = bp.yard_scale || HULL_META[bp.hull_class]?.scale || 'small';
                const sm = YARD_SCALE_MAP.get(scale) || { short: scale, accent: '#38bdf8' };
                const scaleBerths = num(yardMap.get(scale)?.berths, 0);
                const hasBerth = scaleBerths > 0;
                const isProto = !bp.prototype_tested && num(bp.built_count) === 0;
                const canFleet = ['freighter', 'mining', 'colony'].includes(bp.hull_class);
                const effMode = shipDeployMode === 'corp_fleet' && canFleet ? 'corp_fleet' : 'export';
                const waiting = waitingBlueprint(jobs, bp.id);
                return `
                  <div class="v2-between" style="padding:8px 10px;border-radius:7px;background:${hasBerth ? 'rgba(56,189,248,0.045)' : 'rgba(255,255,255,0.015)'};border:1px solid ${hasBerth ? 'rgba(56,189,248,0.28)' : 'var(--v2-border)'};opacity:${hasBerth ? '1' : '0.72'};gap:8px">
                    <div>
                      <strong>${escapeHtml(bp.name)}</strong>
                      <span class="v2-pill" style="margin-left:4px;border-color:${sm.accent};color:${sm.accent}">${escapeHtml(sm.short)}</span>
                      ${hasBerth
                        ? (isProto ? '<span class="v2-pill v2-pill-good" style="margin-left:4px">✓ 可立即开工</span>' : (scale === 'small' ? `<span class="v2-pill v2-pill-good" style="margin-left:4px">量产 ${fmtBp(bp.maturity_bp)}</span>` : '<span class="v2-pill v2-pill-purple" style="margin-left:4px">一舰一型</span>'))
                        : `<span class="v2-pill v2-pill-warn" style="margin-left:4px">🔒 需先扩建${escapeHtml(sm.short)}</span>`}
                      <div class="v2-mono v2-muted" style="font-size:11px;margin-top:2px">
                        ${escapeHtml(HULL_META[bp.hull_class]?.short || bp.hull_class)} · 参考 ~${fmt(bp.estimated_cost, 0)} Cr · 工期 ${bp.labor_hours}h · 舰员 ${bp.crew_nominal}
                      </div>
                    </div>
                    <div class="v2-row" style="gap:5px">
                      <button type="button" class="v2-btn v2-btn-sm" data-open-quote="${escapeHtml(bp.id)}" data-deploy="${effMode}">查成本</button>
                      <button type="button" class="v2-btn v2-btn-sm ${hasBerth ? 'v2-btn-primary' : ''}" data-build-ship="${escapeHtml(bp.id)}" data-deploy="${effMode}"
                        ${waiting || !hasBerth ? 'disabled' : ''} title="${hasBerth ? '立即按现价订料并排产开工' : `请先在上方扩建${sm.short}泊位`}">${waiting ? '已排产' : !hasBerth ? `缺${escapeHtml(sm.short)}` : '建造'}</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>
        </div>
      ` : `
        <div class="v2-col" data-morph-key="shipyard-sub-workshops" style="gap:11px">
          <div class="v2-card" style="padding:12px 14px">
            <div class="v2-card-title">
              <span>⚙ 七大专精组件车间与生产线设计（专精流水线 vs 柔性定制工坊 vs 外部 OEM）</span>
              <span class="v2-muted" style="font-size:11px">小船量产建议锁专精流水线 · 中/巨舰定制建议柔性工坊</span>
            </div>
            <div class="v2-workshop-grid">
              ${WORKSHOP_META.map((wm) => {
                const ws = wsMap.get(wm.id) || {
                  id: wm.id,
                  name: wm.title,
                  level: 1,
                  base_daily_labor: 18,
                  line_mode: 'flexible_job_shop',
                  specialized_process: 'proc_standard',
                  assigned_component_ids: [],
                  retool_days_left: 0,
                };
                const myTasks = ctx.workshopTasks.filter((t) => t.workshop_id === wm.id);
                const curMode = wsDraftMode.get(wm.id) ?? ws.line_mode ?? 'flexible_job_shop';
                const curProc = wsDraftProc.get(wm.id) ?? ws.specialized_process ?? 'proc_standard';
                const curSkus = wsDraftSkus.get(wm.id) ?? (ws.assigned_component_ids || []);
                const maxSkus = num(ws.level, 1) * 2;
                const catComps = ctx.certifiedComponents.filter((c) => c.category === wm.category);
                const modeMeta = LINE_MODE_META.find((m) => m.id === ws.line_mode) || LINE_MODE_META[1];
                const upgCost = ws.next_upgrade_cost_cr ?? (ws.level === 1 ? 480 : ws.level === 2 ? 820 : 1250);

                return `
                  <div class="v2-ws-card ${myTasks.length > 0 ? 'is-busy' : ''}">
                    <div class="v2-ws-art-wrap">
                      <img src="${escapeHtml(wm.art)}" alt="${escapeHtml(wm.title)}" decoding="sync">
                      <div class="v2-ws-art-scrim"></div>
                      <div class="v2-ws-art-overlay">
                        <div>
                          <strong style="color:#f8fafc;font-size:13px;display:block">${escapeHtml(wm.title)}</strong>
                          <small style="color:#cbd5e1;font-size:10px">${escapeHtml(wm.role)}</small>
                        </div>
                        <div class="v2-row" style="gap:4px">
                          <span class="v2-pill ${modeMeta.cls}" style="font-size:10px">${modeMeta.badge}</span>
                          <span class="v2-pill v2-mono" style="font-size:10px">Lv.${ws.level}</span>
                        </div>
                      </div>
                    </div>

                    <div class="v2-ws-body" style="padding:9px 11px;gap:6px">
                      <div class="v2-between v2-mono" style="font-size:11px">
                        <span>日产能 <b>${num(ws.base_daily_labor) * num(ws.level)}h/日</b> · 队列 <b class="${myTasks.length > 0 ? 'v2-cyan' : ''}">${myTasks.length} 单</b></span>
                        ${construction(ctx, k => k.workshop_id === wm.id) || (ws.retool_days_left > 0
                          ? `<span class="v2-pill v2-pill-warn" style="font-size:10px">换模中 剩${ws.retool_days_left}d</span>`
                          : (ws.level < 4
                            ? `<button type="button" class="v2-btn v2-btn-sm" data-upgrade-ws="${escapeHtml(wm.id)}">扩建Lv.${ws.level + 1} (${upgCost})</button>`
                            : '<span class="v2-pill v2-pill-good" style="font-size:10px">满级 Lv.4</span>'))}
                      </div>

                      ${myTasks.length > 0 ? `
                        <div style="padding:5px 8px;border-radius:6px;background:rgba(56,189,248,0.08);border:1px solid rgba(56,189,248,0.24);font-size:11px">
                          ${myTasks.slice(0, 2).map((tk) => {
                            const pct = Math.min(100, Math.round((num(tk.completed_labor) / Math.max(1, num(tk.total_labor))) * 100));
                            return `<div class="v2-between v2-mono"><span>⚙ ${escapeHtml(tk.component_name)} ×${tk.quantity}</span><span>${pct}%</span></div>`;
                          }).join('')}
                          ${myTasks.length > 2 ? `<div class="v2-muted" style="font-size:10px">另有 ${myTasks.length - 2} 批排队等待...</div>` : ''}
                        </div>
                      ` : ''}

                      <form class="v2-col" style="gap:5px" data-form-workshop-line="${escapeHtml(wm.id)}">
                        <div class="v2-row" style="gap:5px">
                          <select class="v2-select" name="line_mode" data-ws-mode-sel="${escapeHtml(wm.id)}" style="flex:1;font-size:11.5px;padding:4px 7px">
                            ${LINE_MODE_META.map((m) => `<option value="${m.id}" ${curMode === m.id ? 'selected' : ''}>${m.label}</option>`).join('')}
                          </select>
                          <select class="v2-select" name="specialized_process" data-ws-proc-sel="${escapeHtml(wm.id)}" style="flex:1;font-size:11.5px;padding:4px 7px">
                            ${PROCESS_META.map((p) => {
                              const ok = ctx.unlockedProcesses.has(p.id);
                              return `<option value="${p.id}" ${curProc === p.id ? 'selected' : ''} ${!ok ? 'disabled' : ''}>${ok ? '' : '🔒'}${p.label}</option>`;
                            }).join('')}
                          </select>
                        </div>

                        ${curMode === 'dedicated_flow_line' ? `
                          <div class="v2-sku-checklist">
                            <div class="v2-muted" style="font-size:10.5px">勾选流水线锁定部件 SKU（上限 ${maxSkus} 款，当前已选 ${curSkus.length}）：</div>
                            ${catComps.map((c) => {
                              const checked = curSkus.includes(c.id);
                              return `
                                <label class="v2-row" style="gap:5px;cursor:pointer">
                                  <input type="checkbox" data-ws-sku-chk="${escapeHtml(wm.id)}" value="${escapeHtml(c.id)}" ${checked ? 'checked' : ''}>
                                  <span>${c.is_baseline_gen0 ? '' : '★'}${escapeHtml(c.name)}</span>
                                </label>
                              `;
                            }).join('')}
                          </div>
                        ` : ''}

                        <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">
                          ${curMode === 'dedicated_flow_line' ? '⚙ 切换/换模专精流水线 (120 · 15d)' : '💾 应用车间产线方案'}
                        </button>
                      </form>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

          <div class="v2-card" style="padding:12px 14px">
            <div class="v2-card-title"><span>🔧 轨道工装实用专利改造（实时 JIT 采购改造材料）</span></div>
            <div class="v2-grid-3" style="gap:8px">
              ${ctx.toolingCatalog.map((t) => `
                <div class="v2-bay-card" style="justify-content:space-between;padding:9px 11px">
                  <div>
                    <strong style="font-size:12.5px;color:#e0f2fe">${escapeHtml(t.name)}</strong>
                    <div class="v2-muted" style="font-size:11px;margin-top:3px">${escapeHtml(t.summary)}</div>
                  </div>
                  <div style="text-align:right;margin-top:6px">
                    ${construction(ctx, k => k.tooling_id === t.id) || (t.unlocked ? '<span class="v2-pill v2-pill-good">✓ 已投产</span>' : `
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-unlock-tooling="${escapeHtml(t.id)}">
                        JIT 改造 (${t.cash_cost} + ${t.material_qty}${escapeHtml(resLabel(t.material_id))})
                      </button>
                    `)}
                  </div>
                </div>
              `).join('')}
            </div>
          </div>
        </div>
      `}
    `);
  }

  // ==================== TAB 3: PHYSICS LAWS, MATERIALS, 7-CATEGORY PROTOTYPE TEST STAND & PATENTS ====================
  function renderScienceTab(ctx) {
    requestComponentPreview();
    const sci = ctx.science;
    const laws = toList(sci.physics_laws);
    const mats = toList(sci.materials);
    const customComps = ctx.componentsList.filter((c) => !c.is_baseline_gen0);
    const subMeta = currentProtoSub();
    const curSub = subTabs.rd_design || 'patents_vendors';

    paintBody(`
      ${renderCorpGuidanceStripHtml(ctx)}
      ${corpHeroHtml({
        art: CORP_ART.science,
        kicker: 'CORPORATE R&D INSTITUTE · SIX ENGINEERING DOMAINS & TEST STAND',
        title: '🔬 物理与原型研究院',
        desc: '先在「研发与专利」勾选 1–2 个主力方向并投入月度经费，即可稳步突破舰船材料与系统代差；需要冲击极限性能时，再切到「探针与试车」做实测调校。',
      })}

      ${(() => {
        const ms = sci.maintenance_summary || {};
        if (num(ms.active_maintained_hulls, 0) === 0 && num(ms.cumulative_sla_revenue, 0) <= 0) {
          return '';
        }
        return `
          <div class="v2-card" data-morph-key="sci-maint-sla-bar" style="padding:10px 14px;margin-bottom:10px;background:rgba(15,23,42,0.68);border:1px solid rgba(56,189,248,0.28)">
            <div class="v2-between" style="flex-wrap:wrap;gap:10px">
              <div>
                <strong style="color:#7dd3fc;font-size:12.5px">⚓ 售后在保舰队维保收支与零件可靠性</strong>
                <div class="v2-muted" style="font-size:11px;margin-top:2px">交付舰艇按月支付维保费，试车、海试与服役时长越久，故障率与维保成本越低。</div>
              </div>
              <div class="v2-row v2-mono" style="gap:10px;flex-wrap:wrap;font-size:11.5px">
                <span class="v2-pill v2-pill-cyan">在保舰艇 ${num(ms.active_maintained_hulls, 0)} 艘</span>
                <span class="v2-pill">在役零件 ${num(ms.active_maintained_parts, 0)} 件</span>
                <span class="v2-good">月收 +${fmt(ms.last_month_sla_revenue, 1)} (累 ${fmt(ms.cumulative_sla_revenue, 0)})</span>
                <span class="v2-warn">外采部件 -${fmt(ms.last_month_vendor_part_upkeep, 1)}/月</span>
                <span class="v2-muted">自研驻场 -${fmt(ms.last_month_inhouse_service_cost, 1)}/月</span>
              </div>
            </div>
          </div>
        `;
      })()}

      ${curSub === 'laws_bench' ? `
        <div class="v2-col" data-morph-key="science-sub-laws-bench" style="gap:11px">
          ${(() => {
            const cdoms = toList(sci.cosmic_domains);
            if (!cdoms.length) return '';
            const probeCost = num(sci.probe_cost_cr, 35);
            const domColors = {
              keel_gravity_materials: '#f59e0b',
              thermal_superconductors: '#22d3ee',
              magnetic_torch_propulsion: '#38bdf8',
              fire_control_supercomputing: '#c084fc',
              heavy_naval_ordnance: '#f87171',
              closed_loop_biosphere: '#34d399',
            };
            const tierLabels = { conservative: '稳健采样', balanced: '均衡探索', frontier: '前沿突破' };
            return `
              <div class="v2-card" data-morph-key="sci-cosmic-domains-panel" style="padding:12px 14px;border:1px solid rgba(56,189,248,0.28)">
                <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
                  <div class="v2-card-title" style="margin:0">
                    <span>🌌 七大工程物理实证探针（付费做实测，逐步揭露未知性能甜点区 · ${probeCost} Cr/次）</span>
                  </div>
                  <span class="v2-muted" style="font-size:11px">稳健采样风险低 · 前沿突破收益高但可能触发过载故障</span>
                </div>
                <div class="v2-law-grid">
                  ${cdoms.map((dom) => {
                    const col = domColors[dom.domain_id] || '#38bdf8';
                    const slice = dom.slice || {};
                    const matSlug = String(dom.slice_material_id || 'superalloy');
                    const matZh = MATERIAL_META[matSlug]?.short || '超合金系';
                    const matScale = num(slice.scale_bp, 10000);
                    const probes = toList(dom.recommended_probes);
                    const pend = Array.isArray(dom.pending_confirmation_target) && dom.pending_confirmation_target.length === 2
                      ? dom.pending_confirmation_target
                      : null;
                    return `
                      <div class="v2-law-card" data-morph-key="cdom-${escapeHtml(dom.domain_id)}">
                        <div class="v2-between" style="gap:6px">
                          <strong style="font-size:12px;color:${col}">${escapeHtml(dom.label_zh)}</strong>
                          <span class="v2-pill v2-pill-cyan v2-mono">${escapeHtml(dom.active_tier || 'M0')} · 有效采样 ${num(dom.n_ok_observations, 0)}/${num(dom.n_observations, 0)}</span>
                        </div>
                        <div class="v2-muted" style="font-size:10.5px;margin:2px 0 4px">
                          测试材料：${escapeHtml(matZh)} · 拟合误差 ${(num(dom.mad_raw_bp, 0) / 100).toFixed(1)}%
                        </div>
                        ${renderCosmicDomainCurveSvg(dom, col)}
                        ${pend ? `<div class="v2-mono" style="font-size:10px;color:#c084fc;margin-top:3px">⚡ 发现高潜靶点，可再次采样确认突破</div>` : ''}
                        <div class="v2-row" style="gap:4px;flex-wrap:wrap;margin-top:6px">
                          ${probes.map((pr) => `
                            <button type="button" class="v2-btn v2-btn-xs"
                              data-schedule-probe="${escapeHtml(dom.domain_id)}"
                              data-probe-x1="${num(pr.x1_bp, 5000)}"
                              data-probe-x2="${num(pr.x2_bp, 5000)}"
                              data-probe-mat="${escapeHtml(matSlug)}"
                              data-probe-scale="${matScale}"
                              title="${escapeHtml(pr.rationale || '')} · 失稳风险 ${fmtBp(pr.p_fail_est_bp)}">
                              🔬 ${tierLabels[pr.tier] || pr.tier} · ${probeCost}Cr
                            </button>
                          `).join('')}
                        </div>
                      </div>
                    `;
                  }).join('')}
                </div>
              </div>
            `;
          })()}

          <form class="v2-card" style="padding:12px 14px" data-form-science-budget>
            <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
              <div class="v2-card-title" style="margin:0"><span>1. 基础定律与材料表征权重（启用统一工程领域研发时免收重复基础月费，试车实测同步反哺领域定代）</span></div>
              <div class="v2-row" style="gap:8px">
                <label class="v2-row" style="font-size:12px">备用基础经费 <input class="v2-input v2-mono" name="basic_budget" type="number" min="0" max="5000" step="20" value="${Math.round(num(sci.basic_monthly_budget, 120))}" style="width:82px"></label>
                <label class="v2-row" style="font-size:12px">备用材料经费 <input class="v2-input v2-mono" name="materials_budget" type="number" min="0" max="5000" step="20" value="${Math.round(num(sci.materials_monthly_budget, 120))}" style="width:82px"></label>
                <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">💾 更新科学经费与权重</button>
              </div>
            </div>

            <div class="v2-law-grid">
              ${laws.map((law, idx) => {
                const meta = PHYSICS_LAW_META[law.domain] || { color: '#38bdf8', governs: '' };
                return `
                  <div class="v2-law-card">
                    <div class="v2-between">
                      <strong style="font-size:12.5px;color:${meta.color}">${escapeHtml(law.label_zh)}</strong>
                      <span class="v2-pill v2-pill-cyan v2-mono">拟合 ${fmtBp(law.fit_precision_bp)}</span>
                    </div>
                    ${renderPhysicsLawCurveSvg(law, meta.color)}
                    <div class="v2-between v2-mono" style="font-size:10.5px;color:#94a3b8">
                      <span>预测甜点 ~${law.estimated_sweet_spot_bp} bp · ±${fmtBp(law.uncertainty_band_bp)} (${law.empirical_test_count}次)</span>
                      <label class="v2-row" style="font-size:11px">权重% <input class="v2-input v2-mono" name="pw_${idx}" type="number" min="5" max="85" value="${Math.round(num(law.allocated_weight_bp, 2500) / 100)}" style="width:50px;padding:2px 5px"></label>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>

            <div class="v2-grid-4" style="margin-top:9px;gap:8px">
              ${mats.map((m, idx) => {
                const meta = MATERIAL_META[m.family] || { color: '#34d399', unlocks: '' };
                return `
                  <div style="padding:8px 10px;border-radius:8px;background:rgba(0,0,0,0.32);border:1px solid rgba(148,163,184,0.2)">
                    <div class="v2-between">
                      <strong style="font-size:12px;color:${meta.color}">${escapeHtml(m.label_zh)}</strong>
                      <span class="v2-pill v2-pill-good">Mk.${m.grade_unlocked} · ${fmtBp(m.characterization_bp)}</span>
                    </div>
                    <div class="v2-bar" style="margin:5px 0"><div class="v2-bar-fill is-good" style="width:${Math.round(num(m.characterization_bp) / 100)}%"></div></div>
                    <div class="v2-between" style="font-size:10.5px">
                      <span class="v2-mono v2-muted">安全 ~${m.estimated_safe_intensity_bp}bp · ${escapeHtml(resLabel(m.feed_resource))}</span>
                      <label class="v2-row">权重% <input class="v2-input v2-mono" name="mw_${idx}" type="number" min="5" max="85" value="${Math.round(num(m.allocated_weight_bp, 2500) / 100)}" style="width:48px;padding:2px 5px"></label>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </form>

          <div class="v2-split-main">
            <form class="v2-card" style="padding:12px 14px" data-form-proto-design>
              <div class="v2-card-title"><span>2. 七大类部件原型机工作台（设计 → JIT 试件上台架 → 迭代 → 定型）</span></div>
              <div class="v2-form-grid">
                <div class="v2-field">
                  <label>新一代部件代号</label>
                  <input class="v2-input v2-mono" name="proto_name" data-proto-name value="${escapeHtml(protoDraft.name)}" required>
                </div>
                <div class="v2-field">
                  <label>子系统构型 (7 大类 30 种工程构型)</label>
                  <select class="v2-select" data-proto-subtype>
                    ${COMPONENT_SUBTYPES.map((s, i) => `<option value="${i}" ${protoDraft.subtypeIdx === i ? 'selected' : ''}>[${CATEGORY_ZH[s.category] || s.category}] ${s.label}</option>`).join('')}
                  </select>
                </div>
                <div class="v2-field">
                  <label>核心结构/功能材料系</label>
                  <select class="v2-select" data-proto-mat>
                    ${Object.entries(MATERIAL_META).map(([id, m]) => `<option value="${id}" ${protoDraft.material_family === id ? 'selected' : ''}>${m.name}</option>`).join('')}
                  </select>
                </div>
                <div class="v2-field">
                  <label>制造工艺（高阶工艺由材料表征解锁）</label>
                  <select class="v2-select" data-proto-proc>
                    ${PROCESS_META.map((p) => {
                      const ok = ctx.unlockedProcesses.has(p.id);
                      return `<option value="${p.id}" ${protoDraft.process_id === p.id ? 'selected' : ''} ${!ok ? 'disabled' : ''}>${ok ? '✓ ' : '🔒 '}${p.label} (${ok ? p.tag : p.req})</option>`;
                    }).join('')}
                  </select>
                </div>
              </div>

              <div class="v2-grid-2" style="margin:10px 0">
                <div style="padding:8px 10px;border-radius:7px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border)">
                  <div class="v2-between" style="font-size:12px">
                    <strong>运行能量/室压强度 (Intensity)</strong>
                    <span class="v2-mono v2-warn">${protoDraft.intensity_bp} bp</span>
                  </div>
                  <input type="range" min="2500" max="9800" step="100" value="${protoDraft.intensity_bp}" data-proto-intensity style="width:100%;margin:5px 0">
                  <small class="v2-muted">安全线 ~${compPreview?.estimated_safe_intensity_bp || 5800} bp，超限触发热蠕变与可靠度下降。</small>
                </div>

                <div style="padding:8px 10px;border-radius:7px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border)">
                  <div class="v2-between" style="font-size:12px">
                    <strong>几何/场谐振调谐参数 (Tuning)</strong>
                    <span class="v2-mono v2-cyan">${protoDraft.tuning_bp} bp</span>
                  </div>
                  <input type="range" min="2000" max="9500" step="100" value="${protoDraft.tuning_bp}" data-proto-tuning style="width:100%;margin:5px 0">
                  <small class="v2-muted">对准定律谐振甜点（~${compPreview?.estimated_sweet_spot_bp || 6000} bp）可激发额外效率。</small>
                </div>
              </div>

              ${compPreview ? `
                <div style="padding:8px 11px;border-radius:8px;background:rgba(14,35,56,0.55);border:1px solid rgba(56,189,248,0.32);margin-bottom:10px">
                  <div class="v2-between" style="font-size:12px;margin-bottom:5px">
                    <strong class="v2-cyan">⚡ Rust 经验拟合预测（误差带 ±${fmtBp(compPreview.uncertainty_band_bp)} · 失稳风险 ${fmtBp(compPreview.p_fail_est_bp)}）</strong>
                    <span class="v2-mono">预计创新指数 <b>${(num(compPreview.predicted_specs?.innovation_score_bp) / 10000).toFixed(2)}x</b> · ${compPreview.has_cert_coverage ? '<span class="v2-good">✓ ≤250bp已实测</span>' : '<span class="v2-warn">⚠ 未覆盖定型邻域</span>'}</span>
                  </div>
                  <div class="v2-row v2-mono" style="font-size:11.5px;color:#e2e8f0;gap:10px;flex-wrap:wrap">
                    <span>质量 ${fmt(num(compPreview.predicted_specs?.mass_milli) / 1000, 1)}t</span>
                    ${compPreview.predicted_specs?.thrust_milli > 0 ? `<span>推力 ${fmt(compPreview.predicted_specs.thrust_milli / 1000, 0)}kN · Isp ${fmt(compPreview.predicted_specs.isp_milli / 1000, 1)}</span>` : ''}
                    ${compPreview.predicted_specs?.power_gen_milli > 0 ? `<span class="v2-good">发电 +${fmt(compPreview.predicted_specs.power_gen_milli / 1000, 1)}MW</span>` : ''}
                    ${compPreview.predicted_specs?.heat_diss_milli > 0 ? `<span class="v2-cyan">散热 +${fmt(compPreview.predicted_specs.heat_diss_milli / 1000, 1)}MW</span>` : ''}
                    ${compPreview.predicted_specs?.firepower_milli > 0 ? `<span class="v2-warn">火力 ${fmt(compPreview.predicted_specs.firepower_milli / 1000, 1)} · 穿甲 ${fmt(compPreview.predicted_specs.penetration_milli / 1000, 1)}</span>` : ''}
                    ${compPreview.predicted_specs?.pd_intercept_milli > 0 ? `<span class="v2-cyan">反导拦截 ${fmt(compPreview.predicted_specs.pd_intercept_milli / 1000, 1)}</span>` : ''}
                    ${compPreview.predicted_specs?.kinetic_resist_bp > 0 ? `<span class="v2-good">抗动能 +${fmtBp(compPreview.predicted_specs.kinetic_resist_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.thermal_resist_bp > 0 ? `<span class="v2-cyan">抗激光热 +${fmtBp(compPreview.predicted_specs.thermal_resist_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.evasion_bp !== 0 ? `<span>闪避 ${compPreview.predicted_specs.evasion_bp > 0 ? '+' : ''}${fmtBp(compPreview.predicted_specs.evasion_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.ew_power_bp > 0 ? `<span class="v2-purple">电子战攻 +${fmtBp(compPreview.predicted_specs.ew_power_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.ew_resist_bp !== 0 ? `<span>抗干扰 ${compPreview.predicted_specs.ew_resist_bp > 0 ? '+' : ''}${fmtBp(compPreview.predicted_specs.ew_resist_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.damage_control_bp > 0 ? `<span class="v2-good">损管 +${fmtBp(compPreview.predicted_specs.damage_control_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.fleet_cmd_bp > 0 ? `<span class="v2-warn">旗舰光环 +${fmtBp(compPreview.predicted_specs.fleet_cmd_bp)}</span>` : ''}
                    ${compPreview.predicted_specs?.burst_capacity_bp > 0 ? `<span class="v2-warn">爆发容限</span>` : ''}
                    ${compPreview.predicted_specs?.crew_reduction_bp > 0 ? `<span class="v2-good">减员 -${fmtBp(compPreview.predicted_specs.crew_reduction_bp)}</span>` : ''}
                    <span>可靠 ${fmtBp(compPreview.predicted_specs?.reliability_bp)}</span>
                  </div>
                </div>
              ` : ''}

              <div class="v2-between">
                <span class="v2-muted" style="font-size:11.5px">安装分区：<b class="v2-mono">${escapeHtml(subMeta.zone)}</b> · 台架点火自动 JIT 现购试件（55 + 实时试料费）</span>
                <button type="submit" class="v2-btn v2-btn-primary">🧪 立项建造原型机</button>
              </div>
            </form>

            <div class="v2-card" style="padding:12px 14px">
              <div class="v2-card-title"><span>🔥 自研部件原型机与台架实测队列 (${customComps.length} 款)</span></div>
              ${customComps.length === 0 ? '<div class="v2-empty">尚未立项自定义部件原型机。在左侧七大类中任选部件构型立项，即可上台架点火试车并反哺物理定律！</div>' : `
                <div class="v2-col v2-corp-scroll-grid">
                  ${[...customComps].reverse().map((c) => {
                    const stKey = typeof c.stage === 'string' ? c.stage : c.stage?.state || 'draft';
                    const stMeta = STAGE_ZH[stKey] || STAGE_ZH.draft;
                    const specs = c.measured_specs || c.predicted_specs || {};
                    const rep = c.last_report;
                    const canPatent = stKey === 'certified' && !c.patent_id && num(specs.innovation_score_bp) >= 10600;
                    return `
                      <div class="v2-bay-card">
                        <div class="v2-between">
                          <div>
                            <strong style="color:#e0f2fe">${escapeHtml(c.name)}</strong>
                            <span class="v2-mono v2-muted" style="font-size:11px;margin-left:5px">Rev.${c.revision} · [${escapeHtml(CATEGORY_ZH[c.category] || c.category)}/${escapeHtml(c.allowed_zone)}]</span>
                          </div>
                          <span class="v2-pill ${stMeta.cls}">${stMeta.label}${stKey === 'bench_testing' && c.stage?.days_left ? ` (剩${c.stage.days_left}日)` : ''}</span>
                        </div>
                        <div class="v2-mono" style="font-size:11px;color:#cbd5e1">
                          强度 ${c.intensity_bp} bp · 调谐 ${c.tuning_bp} bp · 实测拟合 ${fmtBp(c.empirical_fit_bp)} · 创新 <b class="v2-cyan">${(num(specs.innovation_score_bp) / 10000).toFixed(2)}x</b> · 可靠 <b>${fmtBp(specs.reliability_bp)}</b> <span class="v2-muted">(初产 ${fmtBp(c.initial_teething_rel_bp || specs.reliability_bp)} → 成熟 ${fmtBp(c.target_mature_rel_bp || specs.reliability_bp)} · 维保倍率 <b class="${num(c.upkeep_mult_bp, 10000) <= 10500 ? 'v2-good' : 'v2-warn'}">${(num(c.upkeep_mult_bp, 10000) / 10000).toFixed(2)}x</b> · 台架${num(c.bench_test_cycles, 0)}/海试${num(c.sea_trial_cycles, 0)}/实战${num(c.combat_stress_cycles, 0)}/服役${num(c.fleet_operating_part_months, 0)}件月)</span>
                        </div>
                        ${rep ? `
                          <div style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.35);font-size:11.5px;border-left:3px solid ${rep.certified ? '#34d399' : '#f59e0b'}">
                            <div><b>台架遥测 (第${rep.day}日 · 定律+${rep.law_fit_gain_bp}bp / 材料+${rep.material_fit_gain_bp}bp)：</b>${escapeHtml(rep.tuning_hint)}</div>
                            ${rep.failure_mode ? `<div style="color:#fca5a5;margin-top:3px">⚠ ${escapeHtml(rep.failure_mode)}</div>` : '<div class="v2-good" style="margin-top:3px">✓ 已定型并冻结快照，可装入蓝图并锁定至对应组件车间流水线！</div>'}
                          </div>
                        ` : ''}
                        <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                          ${stKey === 'draft' || stKey === 'needs_iteration' ? `
                            <div class="v2-row" style="gap:5px;flex:1">
                              <input class="v2-input v2-mono" type="number" min="2500" max="9800" step="100" value="${c.intensity_bp}" data-iter-int="${escapeHtml(c.id)}" style="width:74px" title="调整运行强度 bp">
                              <input class="v2-input v2-mono" type="number" min="2000" max="9500" step="100" value="${c.tuning_bp}" data-iter-tune="${escapeHtml(c.id)}" style="width:74px" title="调整几何调谐 bp">
                              <button type="button" class="v2-btn v2-btn-sm" data-iterate-comp="${escapeHtml(c.id)}">保存改型 Rev.${c.revision + 1}</button>
                            </div>
                            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-bench-test="${escapeHtml(c.id)}">🔥 JIT 台架试车 (55+试料)</button>
                          ` : ''}
                          ${stKey === 'bench_testing' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-bench="${escapeHtml(c.id)}">✕ 取消试车</button>` : ''}
                          ${canPatent ? `
                            <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-file-patent="component" data-pat-target="${escapeHtml(c.id)}" data-pat-policy="open_license">📜 开放授权专利</button>
                            <button type="button" class="v2-btn v2-btn-sm" data-file-patent="component" data-pat-target="${escapeHtml(c.id)}" data-pat-policy="proprietary_monopoly">🔒 独占保密专利</button>
                          ` : ''}
                          ${c.patent_id ? `<span class="v2-pill v2-pill-good">已获专利 ${escapeHtml(c.patent_id)}</span>` : ''}
                        </div>
                      </div>
                    `;
                  }).join('')}
                </div>
              `}
            </div>
          </div>

          ${(ctx.rdProjects || []).length > 0 ? `
            <details class="v2-fold" data-fold-key="sci-rd-projects">
              <summary>
                <div class="v2-row"><strong>🧪 专项技术课题团队分配 (可用研发团队上限 ${num(ctx.corp.rd_team_capacity, 3)} 支)</strong><span class="v2-pill">${ctx.rdProjects.length} 项课题</span></div>
                <span class="v2-fold-chevron"></span>
              </summary>
              <div class="v2-fold-body">
                <div class="v2-grid-3">
                  ${ctx.rdProjects.map((pr) => {
                    const done = Boolean(pr.completed);
                    const teams = num(pr.assigned_teams, 0);
                    return `
                      <div class="v2-bay-card">
                        <div class="v2-between">
                          <strong>${escapeHtml(pr.name)}</strong>
                          <span class="v2-pill ${done ? 'v2-pill-good' : teams > 0 ? 'v2-pill-cyan' : ''}">${done ? '✓ 已完成' : `${teams} 支团队`}</span>
                        </div>
                        <div class="v2-mono v2-muted" style="font-size:11px">进度 ${fmt(pr.progress, 0)} / ${fmt(pr.work_required, 0)} · 月费 ${fmt(pr.monthly_cost, 0)}/队</div>
                        ${!done ? `
                          <div class="v2-row" style="gap:4px">
                            ${[0, 1, 2, 3].map((n) => `<button type="button" class="v2-btn v2-btn-sm ${teams === n ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-rd-id="${escapeHtml(pr.id)}" data-rd-teams="${n}">${n} 队</button>`).join('')}
                          </div>
                        ` : ''}
                      </div>
                    `;
                  }).join('')}
                </div>
              </div>
            </details>
          ` : ''}
        </div>
      ` : `
        <div class="v2-col" data-morph-key="science-sub-patents-vendors" style="gap:11px">
          ${renderPatentExchangeHtml(ctx.raw, ctx.patents)}

          <details class="v2-fold" data-morph-key="corp-owned-patents-fold" ${ctx.patents.length > 0 ? 'open' : ''}>
            <summary>
              <span>📜 我司已注册技术专利组合 (${ctx.patents.length} 项 · 技术扩散 +${fmtBp(sci.npc_tech_diffusion_bp)})</span>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body">
              <div class="v2-row" style="gap:6px;margin-bottom:8px;flex-wrap:wrap">
                ${['proc_precision_light', 'proc_mil_spec', 'proc_cryo_thermal']
                  .filter((pid) => ctx.unlockedProcesses.has(pid) && !ctx.patents.some((p) => p.target_id === pid))
                  .map((pid) => {
                    const pm = PROCESS_META.find((x) => x.id === pid);
                    return `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-file-patent="process" data-pat-target="${pid}" data-pat-policy="open_license">＋ 申请「${pm?.label || pid}」工艺专利 (120)</button>`;
                  }).join('')}
              </div>
              ${ctx.patents.length === 0 ? '<div class="v2-empty" style="padding:10px">尚未注册自研部件或工艺专利。部件试车定型、解锁高阶工艺或完成新船首航后即可申请专利收版税。</div>' : `
                <div class="v2-grid-3">
                  ${ctx.patents.map((p) => {
                    const isOpen = p.policy === 'open_license';
                    return `
                      <div class="v2-bay-card">
                        <div class="v2-between">
                          <strong>${escapeHtml(p.title)}</strong>
                          <span class="v2-pill ${isOpen ? 'v2-pill-good' : 'v2-pill-purple'}">${isOpen ? '开放授权收版税' : '核心保密垄断'}</span>
                        </div>
                        <div class="v2-mono" style="font-size:11.5px">
                          创新度 ${(num(p.innovation_score_bp) / 10000).toFixed(2)}x · 月版税 <b class="v2-good">+${fmt(p.monthly_royalty_est, 1)}</b> · 累计 <b>${fmt(p.total_royalties_earned, 1)}</b>
                        </div>
                        <div class="v2-row" style="justify-content:flex-end">
                          <button type="button" class="v2-btn v2-btn-sm" data-toggle-patent="${escapeHtml(p.id)}" data-next-policy="${isOpen ? 'proprietary_monopoly' : 'open_license'}">
                            切换为${isOpen ? '独占保密' : '开放授权'}
                          </button>
                        </div>
                      </div>
                    `;
                  }).join('')}
                </div>
              `}
            </div>
          </details>
        </div>
      `}
    `);
  }

  // ==================== TAB 4: MODULAR 7-ROLE ANTI-META BLUEPRINT CAD & BLOCK LINEAGE ====================
  function renderBlueprintsTab(ctx) {
    // --- [lego-ship-architect] ---
    const isLegoMode = legoDesigner.getMode() === 'lego';
    requestBlueprintPreview();
    if (isLegoMode) legoDesigner.ensurePreview();
    const specs = bpPreviewSpecs;
    const layout = specs?.hull_layout || ctx.hullLayouts?.[bpDraft.hull_class] || [];
    const activeSlot = layout.find((s) => s.slot_id === bpDraft.selected_slot_id) || layout[0] || null;
    if (activeSlot && bpDraft.selected_slot_id !== activeSlot.slot_id) {
      bpDraft.selected_slot_id = activeSlot.slot_id;
    }
    const curSlotMap = new Map((bpDraft.slots || []).map((s) => [s.slot_id, s.component_id]));
    const curCompId = activeSlot ? curSlotMap.get(activeSlot.slot_id) || '' : '';
    const compatibleComps = activeSlot
      ? ctx.certifiedComponents.filter((c) => c.allowed_zone === activeSlot.zone)
      : [];

    const matchingRfqs = ctx.tenders.filter(
      (t) => (t.status === 'open' || t.status === 'corp_quoted') && (t.hull_class || t.spec?.hull_class) === bpDraft.hull_class,
    );

    const pwrOk = specs ? num(specs.power_gen_milli) >= num(specs.power_draw_milli) : true;
    const thmOk = specs ? num(specs.heat_diss_milli) >= num(specs.heat_gen_milli) : true;
    const masOk = specs ? num(specs.wet_mass_milli) <= num(specs.max_structural_mass_milli) : true;
    const dutyBp = specs ? num(specs.sustained_duty_bp, 10000) : 10000;

    paintBody(`
      ${renderCorpGuidanceStripHtml(ctx)}
      ${corpHeroHtml({
        art: CORP_ART.blueprints,
        kicker: 'SHIP ARCHITECT STUDIO · MULTI-DECK MODULAR BLUEPRINTS',
        title: '📐 舰船蓝图设计院（承力船体 × 后期室内快改）',
        desc: '先搭承力船体骨架，再自由布置舱室与外挂武备；进港后还能随时翻新内部功能舱。系统会自动校验供电、散热与结构承重，并给出各买家参考估值。',
      })}

      ${isLegoMode ? legoDesigner.renderLegoDesignerHtml(ctx) : `${legoDesigner.renderModeToggleBar()}
      <div class="v2-split-main">
        <!-- Left: Hull Picker, 7 Mission Role Presets, Interactive Slot Cross-Section -->
        <form class="v2-card" data-form-blueprint>
          <div class="v2-card-title" style="margin-bottom:8px"><span>1. 舰体级别、七大任务构型预设与槽位精调</span></div>

          <div class="v2-role-pills" style="margin-bottom:10px">
            ${ROLE_PRESETS.map((rp) => `
              <button type="button" class="v2-btn v2-btn-sm" data-bp-preset="${rp.id}" title="${escapeHtml(rp.hint)}">${rp.label}</button>
            `).join('')}
          </div>

          <div class="v2-form-grid" style="margin-bottom:10px">
            <div class="v2-field">
              <label>蓝图型号名称</label>
              <input class="v2-input v2-mono" name="name" data-bp-field="name" value="${escapeHtml(bpDraft.name)}" required>
            </div>
            <div class="v2-field">
              <label>整舰龙骨工艺</label>
              <select class="v2-select" data-bp-proc-sel>
                ${PROCESS_META.map((p) => {
                  const ok = ctx.unlockedProcesses.has(p.id);
                  return `<option value="${p.id}" ${bpDraft.process_id === p.id ? 'selected' : ''} ${!ok ? 'disabled' : ''}>${ok ? '✓ ' : '🔒 '}${p.label} (${ok ? p.tag : p.req})</option>`;
                }).join('')}
              </select>
            </div>
          </div>

          <div class="v2-grid-4" style="grid-template-columns:repeat(auto-fit,minmax(104px,1fr));margin-bottom:12px">
            ${Object.entries(HULL_META).map(([id, h]) => {
              const sm = YARD_SCALE_MAP.get(h.scale);
              return `
                <button type="button" class="v2-btn ${bpDraft.hull_class === id ? 'v2-btn-primary' : ''}" style="flex-direction:column;align-items:flex-start;padding:7px 9px" data-bp-hull="${id}">
                  <span>${h.short}</span>
                  <small style="font-weight:400;opacity:.8;font-size:10px">${sm?.short || h.scale}</small>
                </button>
              `;
            }).join('')}
          </div>

          <div class="v2-cad-wrap" style="margin-bottom:12px">
            ${renderInteractiveHullCadSvg({
              hullClass: bpDraft.hull_class,
              hullLayout: layout,
              slots: bpDraft.slots || [],
              componentsMap: ctx.componentsMap,
              selectedSlotId: bpDraft.selected_slot_id,
              processId: bpDraft.process_id,
            })}
          </div>

          ${activeSlot ? `
            <div style="padding:10px 12px;border-radius:8px;background:rgba(0,0,0,0.32);border:1px solid rgba(56,189,248,0.28);margin-bottom:12px">
              <div class="v2-between" style="margin-bottom:6px">
                <strong style="font-size:12.5px;color:#7dd3fc">当前槽位：${escapeHtml(activeSlot.label)} (<span class="v2-mono">${escapeHtml(activeSlot.zone)}</span>)</strong>
                <span class="v2-muted" style="font-size:11px">兼容定型部件 ${compatibleComps.length} 款</span>
              </div>
              <select class="v2-select" data-slot-comp-picker="${escapeHtml(activeSlot.slot_id)}">
                ${compatibleComps.map((c) => {
                  const sp = c.measured_specs || c.predicted_specs || {};
                  return `<option value="${escapeHtml(c.id)}" ${c.id === curCompId ? 'selected' : ''}>${c.is_baseline_gen0 ? '[标准] ' : '★[自研] '}${escapeHtml(c.name)} (质量${fmt(num(sp.mass_milli) / 1000, 0)}t · 可靠${fmtBp(sp.reliability_bp)})</option>`;
                }).join('')}
              </select>
            </div>
          ` : ''}

          <div class="v2-between">
            <span class="v2-muted" style="font-size:11.5px">所有槽位与克制指标纯整数冻结；后续可随时派生 Block II/III 改型。</span>
            <button type="submit" class="v2-btn v2-btn-primary v2-btn-lg" ${specs && specs.valid === false ? 'disabled' : ''}>💾 定型发布蓝图</button>
          </div>
        </form>

        <!-- Right: Hard Physics Balance + Orthogonal Combat Trade-off Telemetry -->
        <div class="v2-col">
          <div class="v2-card" data-rust-bp-preview>
            <div class="v2-card-title"><span>⚡ Rust 纯整数工程平衡与多维对抗遥测</span></div>
            ${specs ? `
              ${specs.valid === false && Array.isArray(specs.validation_errors) ? `
                <div class="v2-contraband-banner" style="margin-bottom:10px">
                  <strong>🚨 物理工程硬约束拦截：</strong>
                  <ul style="margin:4px 0 0 18px;padding:0;font-size:11.5px">
                    ${specs.validation_errors.map((e) => `<li>${escapeHtml(e)}</li>`).join('')}
                  </ul>
                </div>
              ` : '<div class="v2-pill v2-pill-good" style="margin-bottom:10px">✓ 船壳/基础供电/基础热控/龙骨承重全部通过硬物理校验</div>'}

              <div class="v2-meter-row" style="margin-bottom:10px">
                <div class="v2-meter-card ${pwrOk ? 'is-ok' : 'is-bad'}">
                  <div class="v2-muted" style="font-size:10.5px">⚡ 发电 / 满载功耗</div>
                  <strong class="v2-mono ${pwrOk ? 'v2-good' : 'v2-warn'}">${fmt(num(specs.power_gen_milli) / 1000, 1)} / ${fmt(num(specs.power_draw_milli) / 1000, 1)} MW</strong>
                </div>
                <div class="v2-meter-card ${thmOk ? 'is-ok' : 'is-bad'}">
                  <div class="v2-muted" style="font-size:10.5px">🌡 散热 / 满载产热</div>
                  <strong class="v2-mono ${thmOk ? 'v2-cyan' : 'v2-warn'}">${fmt(num(specs.heat_diss_milli) / 1000, 1)} / ${fmt(num(specs.heat_gen_milli) / 1000, 1)} MW</strong>
                </div>
                <div class="v2-meter-card ${masOk ? 'is-ok' : 'is-bad'}">
                  <div class="v2-muted" style="font-size:10.5px">🏗 湿重 / 承重上限</div>
                  <strong class="v2-mono ${masOk ? '' : 'v2-danger'}">${fmt(num(specs.wet_mass_milli) / 1000, 0)} / ${fmt(num(specs.max_structural_mass_milli) / 1000, 0)} t</strong>
                </div>
              </div>

              <div class="v2-stat-grid">
                <div class="v2-stat-box"><span>航程 Δv / 加速度</span><strong class="v2-cyan" data-spec-dv>${num(specs.delta_v_milli)} m/s · ${fmt(num(specs.accel_milli) / 1000, 2)}g</strong></div>
                <div class="v2-stat-box"><span>持续火力占空 / 爆发回合</span><strong class="${dutyBp < 9000 ? 'v2-warn' : 'v2-good'}">${fmtBp(dutyBp)} · ${num(specs.burst_rounds)} 回合爆发</strong></div>
                <div class="v2-stat-box"><span>装甲 / 耐久 / 损管</span><strong data-spec-armor>${fmt(num(specs.armor_milli) / 1000, 1)} / ${fmt(num(specs.max_hp_milli) / 1000, 0)} · +${fmtBp(specs.damage_control_bp)}</strong></div>
                <div class="v2-stat-box"><span>分项火力 (动/激/导 · 近防)</span><strong class="v2-warn" data-spec-fire>${fmt(num(specs.kinetic_firepower_milli) / 1000, 1)} / ${fmt(num(specs.thermal_firepower_milli) / 1000, 1)} / ${fmt(num(specs.missile_firepower_milli) / 1000, 1)} · PD ${fmt(num(specs.pd_intercept_milli) / 1000, 1)}</strong></div>
                <div class="v2-stat-box"><span>抗动能 / 抗激光 / 闪避</span><strong class="v2-cyan">${fmtBp(specs.kinetic_resist_bp)} / ${fmtBp(specs.thermal_resist_bp)} / ${fmtBp(specs.evasion_bp)}</strong></div>
                <div class="v2-stat-box"><span>电子战攻/抗 · 旗舰光环</span><strong class="v2-purple">${fmtBp(specs.ew_power_bp)} / ${fmtBp(specs.ew_resist_bp)} · 光环+${fmtBp(specs.fleet_cmd_bp)}</strong></div>
                <div class="v2-stat-box"><span>舰员 (自动-${fmtBp(specs.automation_bp)})</span><strong class="v2-good" data-spec-crew>${specs.crew_nominal} / ${specs.crew_min} 人 · 省补${fmtBp(specs.supply_save_bp)}</strong></div>
                <div class="v2-stat-box"><span>可靠 / 工时 / 参考造价</span><strong class="v2-warn" data-spec-cost>${fmtBp(specs.reliability_bp)} · ${specs.labor_hours}h · ~${fmt(specs.estimated_cost, 0)}</strong></div>
              </div>

              <div style="font-size:11.5px;margin-top:8px;padding-top:8px;border-top:1px solid rgba(56,189,248,0.2)">
                <div><span class="v2-muted">装舰组件清单：</span><span class="v2-mono v2-cyan">${Object.entries(specs.part_bom || {}).map(([cid, cnt]) => `${ctx.componentsMap.get(cid)?.name || cid} ×${cnt}`).join(' · ') || '标准集成'}</span></div>
                <div style="margin-top:3px"><span class="v2-muted">折算按单直采物料：</span><span class="v2-mono">${Object.entries(specs.material_bom || {}).map(([k, v]) => `${resLabel(k)} ${fmt(v, 1)}`).join(' · ')}</span></div>
              </div>
            ` : `<div class="v2-empty">${bpPreviewError ? escapeHtml(bpPreviewError) : '⏳ 正在请求 Rust 内核多维物理验算...'}</div>`}
          </div>

          ${matchingRfqs.length > 0 && specs ? `
            <div class="v2-card">
              <div class="v2-card-title"><span>✓ 同舰体领主招标书指标即时对标</span></div>
              ${matchingRfqs.map((r) => {
                const okArm = num(specs.armor_milli) >= num(r.min_armor_milli);
                const okFire = num(specs.firepower_milli) >= num(r.min_firepower_milli);
                const okDv = num(specs.delta_v_milli) >= num(r.min_delta_v_milli);
                const okCrew = num(r.max_crew_nominal) === 0 || num(specs.crew_nominal) <= num(r.max_crew_nominal);
                return `
                  <div style="font-size:12px;padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.26);margin-bottom:6px">
                    <strong>${escapeHtml(r.title)}</strong>
                    <div class="v2-row" style="margin-top:4px;font-size:11px">
                      <span class="v2-pill ${okArm ? 'v2-pill-good' : 'v2-pill-danger'}">装甲≥${fmt(r.min_armor_milli / 1000, 1)}</span>
                      <span class="v2-pill ${okFire ? 'v2-pill-good' : 'v2-pill-danger'}">火力≥${fmt(r.min_firepower_milli / 1000, 1)}</span>
                      <span class="v2-pill ${okDv ? 'v2-pill-good' : 'v2-pill-danger'}">Δv≥${r.min_delta_v_milli}</span>
                      <span class="v2-pill ${okCrew ? 'v2-pill-good' : 'v2-pill-danger'}">舰员≤${r.max_crew_nominal || '不限'}</span>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          ` : ''}
        </div>
      </div>`}

      <details class="v2-fold" data-fold-key="saved-bp-library-fold" open>
        <summary>
          <div class="v2-row" style="gap:8px">
            <strong>📚 已冻结舰船蓝图谱系库 (${ctx.blueprints.length} 款 · 支持中/巨舰一键派生 Block II/III 改型)</strong>
          </div>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          <div class="v2-grid-3 v2-corp-scroll-grid">
            ${ctx.blueprints.map((bp) => {
              const scale = bp.yard_scale || HULL_META[bp.hull_class]?.scale || 'small';
              const sm = YARD_SCALE_MAP.get(scale) || { short: scale, accent: '#38bdf8' };
              const canPat = (bp.prototype_tested || num(bp.built_count) > 0) && !bp.patent_id;
              const isCloning = cloneTargetBpId === bp.id;
              const nextBlk = num(bp.block_number, 1) + 1;
              return `
                <div class="v2-bay-card">
                  <div class="v2-between">
                    <strong style="color:#e0f2fe">${escapeHtml(bp.name)}</strong>
                    <span class="v2-pill" style="border-color:${sm.accent};color:${sm.accent}">${escapeHtml(bp.block_eval?.dynamic_class_name || sm.short)} · Block ${num(bp.block_number, 1)}</span>
                  </div>
                  <div class="v2-mono" style="font-size:11px;color:#cbd5e1">
                    ${escapeHtml(HULL_META[bp.hull_class]?.short || bp.hull_class)}${bp.block_eval ? ` · 舰城承载 <b class="v2-good">${fmtPop(bp.block_eval.population_capacity_persons)}</b> · 峰值应力 ${fmtBp(bp.block_eval.structural?.max_edge_util_bp)}` : ''} · 装甲 ${fmt(num(bp.armor_milli) / 1000, 1)} · 火力 ${fmt(num(bp.firepower_milli) / 1000, 1)} · Δv ${bp.delta_v_milli}<br>
                    抗动/热 ${fmtBp(bp.kinetic_resist_bp)}/${fmtBp(bp.thermal_resist_bp)} · 闪避 ${fmtBp(bp.evasion_bp)} · 占空 ${fmtBp(bp.sustained_duty_bp ?? 10000)}<br>
                    已建 <b>${num(bp.built_count)}</b> 艘 · ${scale === 'small' ? (bp.prototype_tested ? `量产熟练度 <b class="v2-good">${fmtBp(bp.maturity_bp)}</b>` : '<b class="v2-warn">待首舰试航</b>') : '<b class="v2-purple">一舰一型·每艘独立基因</b>'}
                  </div>

                  ${renderShowcase(ctx, bp)}
                  ${isCloning ? `
                    <form class="v2-col" style="gap:6px;padding:7px;border-radius:6px;background:rgba(56,189,248,0.1);border:1px solid rgba(56,189,248,0.35)" data-form-clone-bp="${escapeHtml(bp.id)}">
                      <input class="v2-input v2-mono" name="new_name" value="${escapeHtml(cloneDraftName || `${bp.name} Block ${nextBlk}`)}" required>
                      <div class="v2-row" style="justify-content:flex-end;gap:5px">
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-cancel-clone>取消</button>
                        <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">确认派生 Block ${nextBlk}</button>
                      </div>
                    </form>
                  ` : `
                    <div class="v2-between" style="padding-top:6px;border-top:1px solid var(--v2-border);flex-wrap:wrap;gap:5px">
                      <span class="v2-mono v2-warn">~${fmt(bp.estimated_cost, 0)} · ${bp.labor_hours}h</span>
                      <div class="v2-row" style="gap:4px">
                        <button type="button" class="v2-btn v2-btn-sm" data-start-clone="${escapeHtml(bp.id)}" data-clone-suggest="${escapeHtml(`${bp.name} Block ${nextBlk}`)}">🧬 派生Block ${nextBlk}</button>
                        ${canPat ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-file-patent="ship_platform" data-pat-target="${escapeHtml(bp.id)}" data-pat-policy="open_license">申专利</button>` : ''}
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-open-quote="${escapeHtml(bp.id)}">查看造船成本</button>
                      </div>
                    </div>
                  `}
                </div>
              `;
            }).join('')}
          </div>
        </div>
      </details>
    `);
  }

  // ==================== TAB 5: STATE RFQs, TRUE HOUSE SHIPYARD DEALS & JIT NAVAL OVERHAULS ====================
  function renderOrdersTab(ctx) {
    const openRfqs = ctx.tenders.filter(
      (t) => t.status === 'open' || t.status === 'corp_quoted',
    );
    const activeProcs = ctx.procurements.filter((p) => p.seller_is_player_corp);
    const armsAllowed = Boolean(ctx.charter?.arms_export);

    const pitchProposals = toList(ctx.raw?.contracts?.pitch_book?.proposals);
    const voyCommissions = toList(ctx.raw?.governance?.voyager_book?.open_commissions || ctx.raw?.voyager_book?.open_commissions);

    paintBody(`
      ${renderCorpGuidanceStripHtml(ctx)}
      <div class="v2-section-banner">
        <div>
          <h2>📋 本国与跨国军购投标、贵族造船单与舰队大修</h2>
          <p>已相遇且未交战的各国军购招标均可参与跨国竞价；签约收齐货款，船厂自动按单订料排产。</p>
        </div>
        <span class="v2-pill ${armsAllowed ? 'v2-pill-good' : 'v2-pill-danger'}">宪章贵族军售：${armsAllowed ? '合法允许' : '严禁（私售将触发海关审计重罚）'}</span>
      </div>

      ${renderVoidSwarmMapAlertHtml(ctx.raw)}
      ${renderWildFactionsHtml(ctx.raw, 'corp')}
      ${renderCorpSovereignTitleBannerHtml(ctx.raw)}
      ${renderCorpRegimeBannerHtml(ctx.raw)}

      <!-- Open RFQs (Domestic + Met Foreign Civilizations!) -->
      <div class="v2-card">
        <div class="v2-card-title"><span>🎯 公开军购招标 (${openRfqs.length} 项 · 含本国与已建交星际帝国)</span></div>
        ${openRfqs.length === 0 ? '<div class="v2-empty">当前暂无可竞标的本国或跨国军购招标。你可先在「船厂产线」建造采矿船或商船积累现金，或在「研发蓝图 · 研发与专利」推进研发。</div>' : `
          <div class="v2-col">
            ${openRfqs.map((t) => {
              const hullClass = t.hull_class;
              const isForeignTender = Boolean(ctx.hostPolityId && t.buyer_polity && t.buyer_polity !== ctx.hostPolityId);
              const npcPrice = num(t.npc_anchor_unit_price, 2000);
              const matchingBps = ctx.blueprints
                .filter((b) => b.hull_class === hullClass)
                .map((b) => ({ bp: b, ok: bpMeetsTender(b, t) }))
                .sort((a, b) => Number(b.ok) - Number(a.ok));
              const selectedBpId = t.corp_quote_blueprint_id || matchingBps.find((x) => x.ok)?.bp.id || matchingBps[0]?.bp.id || '';
              const curLead = t.corp_quote_unit_price != null ? num(t.corp_quote_unit_price) : null;
              const isMyLead = t.corp_quote_seller_id === ctx.corp.id;
              const defaultBid = curLead != null && !isMyLead
                ? Math.max(50, Math.floor(curLead * 0.97))
                : Math.round(Math.min(num(t.price_cap_per_ship, npcPrice), npcPrice * 0.96));
              const matchLeft = Math.max(0, num(t.matching_deadline_day) - ctx.day);
              return `
                <form class="v2-bay-card" data-form-quote="${escapeHtml(t.id)}">
                  <div class="v2-between">
                    <div>
                      <span class="v2-pill ${isForeignTender ? 'v2-pill-cyan' : 'v2-pill-gold'}" style="margin-right:6px">${isForeignTender ? `🌐 跨国 · ${escapeHtml(t.buyer_polity_name || t.buyer_polity)}` : '🏛 本国招标'}</span>
                      <strong style="font-size:14.5px;color:#7dd3fc">${escapeHtml(t.title)}</strong>
                      <span class="v2-pill v2-pill-cyan" style="margin-left:6px">${escapeHtml(hullLabel(hullClass))} × ${t.quantity}</span>
                      <span class="v2-pill" style="margin-left:4px">限价 ${fmt(t.price_cap_per_ship)}/艘</span>
                    </div>
                    <span class="v2-pill ${matchLeft > 0 ? 'v2-pill-warn' : 'v2-pill-good'}">${matchLeft > 0 ? `优先窗口剩 ${matchLeft} 日` : '公开竞价中'}</span>
                  </div>
                  <div class="v2-row v2-mono" style="font-size:11.5px;color:#cbd5e1;flex-wrap:wrap;gap:8px">
                    <span>指标：装甲≥${fmt(num(t.min_armor_milli) / 1000, 1)} · 火力≥${fmt(num(t.min_firepower_milli) / 1000, 1)} · Δv≥${t.min_delta_v_milli} · 舰员≤${t.max_crew_nominal || '不限'}</span>
                    <span style="color:#fbbf24">基准 (${escapeHtml(t.npc_anchor_name)})：${fmt(npcPrice, 1)}/艘</span>
                    ${curLead != null ? `<span style="color:${isMyLead ? '#4ade80' : '#f97316'}">当前领跑：${isMyLead ? '本厂' : escapeHtml(t.corp_quote_seller_name || t.corp_quote_seller_id || '他厂')} ${fmt(curLead, 1)}/艘</span>` : ''}
                  </div>
                  <div class="v2-row" style="margin-top:4px">
                    <select class="v2-select" name="blueprint_id" style="flex:1" ${matchingBps.length === 0 ? 'disabled' : ''}>
                      ${matchingBps.length === 0 ? `<option value="">暂无 ${escapeHtml(hullLabel(hullClass))} 蓝图 — 请先去蓝图设计院定型</option>` : matchingBps.map(({ bp, ok }) => `<option value="${escapeHtml(bp.id)}" ${bp.id === selectedBpId ? 'selected' : ''}>${ok ? '✓ ' : '[不达标] '}${escapeHtml(bp.name)} (Block ${num(bp.block_number, 1)} · 成本~${fmt(bp.estimated_cost, 0)})</option>`).join('')}
                    </select>
                    <input class="v2-input v2-mono" name="unit_price" type="number" min="50" step="any" value="${isMyLead && curLead != null ? curLead : defaultBid}" style="width:110px">
                    <button type="submit" class="v2-btn v2-btn-primary" ${matchingBps.length === 0 ? 'disabled' : ''}>${isMyLead ? '更新报价' : curLead != null ? '压价竞标' : '提交报价'}</button>
                    ${t.status === 'corp_quoted' && isMyLead ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-withdraw-quote="${escapeHtml(t.id)}">✕ 撤回报价</button>` : ''}
                  </div>
                </form>
              `;
            }).join('')}
          </div>
        `}
      </div>

      <!-- Active Multi-Lot Contracts -->
      <div class="v2-card">
        <div class="v2-card-title"><span>📦 在履约多批次军购合同（签约收全款 · 逾期违约在建船体归属国家）</span></div>
        ${activeProcs.length === 0 ? '<div class="v2-empty">当前无在履约军购合同。</div>' : `
          <div class="v2-col">
            ${activeProcs.map((c) => `
              <div class="v2-bay-card">
                <div class="v2-between">
                  <div>
                    <strong class="v2-mono">${escapeHtml(c.id)}</strong> · ${escapeHtml(hullLabel(c.hull_class))} × ${c.lots?.length || 0}
                    <span class="v2-pill v2-pill-good" style="margin-left:5px">锁定税率 ${fmtBp(c.tax_bp_at_award)}</span>
                  </div>
                  <span class="v2-mono">总额 ${fmt(c.total_price)} · 交期第 ${c.deadline_day} 日</span>
                </div>
                <div class="v2-col" style="gap:6px">
                  ${(c.lots || []).map((lot) => `
                    <div class="v2-between" style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.3);font-size:12px">
                      <div class="v2-row">
                        <strong class="v2-mono">${escapeHtml(lot.lot_id)}</strong>
                        <span class="v2-pill ${lot.status === 'delivered' ? 'v2-pill-good' : lot.status === 'defaulted' ? 'v2-pill-danger' : 'v2-pill-cyan'}">${escapeHtml(LOT_STATUS_ZH[lot.status] || lot.status)}</span>
                        ${lot.advance_released && lot.progress_released && lot.retention_released ? '<span class="v2-pill v2-pill-good">已收全款</span>' : ''}
                        ${awaitingMaterials(ctx.shipyardJobs.find((j) => j.id === lot.build_job_id)) ? '<span class="v2-pill v2-pill-warn">待料</span>' : ''}
                      </div>
                      ${lot.status === 'queued' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-open-quote="${escapeHtml(c.blueprint_id || ctx.blueprints[0]?.id || '')}" data-contract="${escapeHtml(c.id)}" data-lot="${escapeHtml(lot.lot_id)}">查看成本</button>` : `<span class="v2-mono v2-muted">${fmt(lot.unit_price)}</span>`}
                    </div>
                  `).join('')}
                </div>
              </div>
            `).join('')}
          </div>
        `}
      </div>

      ${ctx.surveyShipOrders.length > 0 ? `
        <!-- Survey Agency Exploration Corvette Procurement Orders -->
        <div class="v2-card" style="border-color:rgba(56,189,248,0.45)">
          <div class="v2-card-title"><span>🔭 星海勘探公司 · 新探测船采购单 (${ctx.surveyShipOrders.length} 份 · 接单收全款)</span></div>
          <div class="v2-col">
            ${ctx.surveyShipOrders.map((o) => {
              const smallCandidates = ctx.blueprints
                .filter((b) => (b.yard_scale || HULL_META[b.hull_class]?.scale) === 'small' && b.valid !== false)
                .sort((a, b) => {
                  const aExact = a.hull_class === o.hull_class ? 0 : 1;
                  const bExact = b.hull_class === o.hull_class ? 0 : 1;
                  if (aExact !== bExact) return aExact - bExact;
                  return num(a.estimated_cost, 999999) - num(b.estimated_cost, 999999);
                });
              const validSmallBps = smallCandidates;
              const savedBpId = surveyOrderBpDrafts.get(o.id);
              const selectedBpId = validSmallBps.some((b) => b.id === savedBpId) ? savedBpId : (validSmallBps[0]?.id || '');
              const daysLeft = Math.max(0, num(o.expires_day, ctx.day) - ctx.day);
              const minCapText = `${(num(o.min_capability_bp, 10000) / 10000).toFixed(2)}x`;
              const hullText = o.hull_class === 'survey'
                ? 'Survey 廉价探测艇'
                : o.hull_class === 'corvette'
                  ? 'Corvette 小型探测艇'
                  : `${hullLabel(o.hull_class)} · 小型探测艇`;
              return `
                <div class="v2-bay-card" style="border-color:rgba(56,189,248,0.38)">
                  <div class="v2-between">
                    <div>
                      <strong style="color:#7dd3fc">🔭 ${escapeHtml(o.agency_name || '星海勘探公司')}</strong>
                      <span class="v2-pill v2-pill-cyan" style="margin-left:6px">${escapeHtml(hullText)}</span>
                    </div>
                    <span class="v2-pill ${daysLeft <= 10 ? 'v2-pill-danger' : 'v2-pill-warn'} v2-mono">截止第 ${num(o.expires_day, 0)} 日 (剩 ${daysLeft} 日)</span>
                  </div>
                  <div class="v2-mono" style="font-size:12px;color:#cbd5e1">
                    最低勘探性能：<b class="v2-cyan">${minCapText}</b> (${fmtBp(o.min_capability_bp)}) · 采购报价 <b class="v2-good">${fmt(o.reward_trade, 1)} Cr</b> · 接单时一次收齐，自动排产
                  </div>
                  <div class="v2-row" style="justify-content:space-between;margin-top:4px">
                    <select class="v2-select" data-survey-order-bp="${escapeHtml(o.id)}" style="flex:1">
                      ${validSmallBps.length === 0
                        ? '<option value="">自动匹配标准探测艇蓝图</option>'
                        : validSmallBps.map((b) => `<option value="${escapeHtml(b.id)}" ${b.id === selectedBpId ? 'selected' : ''}>${escapeHtml(b.name)} (${escapeHtml(HULL_META[b.hull_class]?.short || b.hull_class)} · 成本~${fmt(b.estimated_cost, 0)})</option>`).join('')}
                    </select>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-survey-ship-order="${escapeHtml(o.id)}" data-accept="false">婉拒</button>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-survey-ship-order="${escapeHtml(o.id)}" data-accept="true">✓ 接单建造 (接单收全款)</button>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        </div>
      ` : ''}

      <div class="v2-grid-2">
        <!-- Noble House True Shipyard Orders -->
        <div class="v2-card">
          <div class="v2-card-title"><span>👑 世袭贵族实体造船单 (${ctx.houseDeals.length} 份 · 接单收全款)</span></div>
          ${ctx.houseDeals.length === 0 ? '<div class="v2-empty">暂无贵族询价单。可前往「物价财报」主动商务游说贵族家族催生高溢价商单！</div>' : `
            <div class="v2-col">
              ${ctx.houseDeals.map((d) => {
                const illegal = d.is_arms_contraband && !armsAllowed;
                const bps = ctx.blueprints.filter((b) => b.hull_class === d.hull_class);
                return `
                  <div class="v2-bay-card" style="${illegal ? 'border-color:rgba(239,68,68,0.68)' : ''}">
                    <div class="v2-between">
                      <strong>${escapeHtml(d.house_name)}</strong>
                      <span class="v2-pill ${d.is_arms_contraband ? 'v2-pill-danger' : 'v2-pill-purple'}">${d.is_arms_contraband ? '⚔ 封地私军护航舰' : '🚢 封地民船基建单'}</span>
                    </div>
                    <div class="v2-mono" style="font-size:12px">
                      舰型：<b>${escapeHtml(hullLabel(d.hull_class))}</b> · 合同价 <b class="v2-good">${fmt(d.reward_trade, 1)}</b> · 占用 1 个泊位，自动备料
                    </div>
                    <div class="v2-row" style="justify-content:space-between;margin-top:4px">
                      <select class="v2-select" data-hdeal-bp="${escapeHtml(d.id)}" style="flex:1">
                        ${bps.length === 0 ? '<option value="">自动匹配标准蓝图</option>' : bps.map((b) => `<option value="${escapeHtml(b.id)}">${escapeHtml(b.name)} (~${fmt(b.estimated_cost, 0)})</option>`).join('')}
                      </select>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-house-deal="${escapeHtml(d.id)}" data-accept="false">婉拒</button>
                      <button type="button" class="v2-btn v2-btn-sm ${illegal ? 'v2-btn-amber' : 'v2-btn-primary'}" data-house-deal="${escapeHtml(d.id)}" data-accept="true">${illegal ? '冒险接黑单排产' : '接单收全款'}</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          `}
        </div>

        <!-- JIT Naval Battle-Damage Overhaul Work Orders -->
        <div class="v2-card">
          <div class="v2-card-title"><span>🛠 皇家海军战损入坞大修工单 (${ctx.damagedNavalShips.length} 艘待修 · JIT 自动订件)</span></div>
          ${ctx.damagedNavalShips.length === 0 ? '<div class="v2-empty">皇家舰队当前无在港受损军舰。交火受损回港的战舰将在此生成高利润 JIT 维修单！</div>' : `
            <div class="v2-col">
              ${ctx.damagedNavalShips.map((sh) => {
                const hpPct = Math.round((num(sh.hp_milli) / Math.max(1, num(sh.max_hp_milli))) * 100);
                return `
                  <div class="v2-bay-card">
                    <div class="v2-between" style="flex-wrap:wrap;gap:4px">
                      <strong>⚓ ${escapeHtml(sh.name)} (${escapeHtml(HULL_META[sh.hull_class]?.short || sh.hull_class)})</strong>
                      <div class="v2-row" style="gap:4px;flex-wrap:wrap">
                        <span class="v2-pill ${hpPct < 100 ? 'v2-pill-danger' : 'v2-pill-warn'}">结构残余 ${hpPct}%</span>
                        ${num(sh.damaged_parts_count, 0) > 0 ? `<span class="v2-pill v2-pill-warn">受损/故障件 ×${num(sh.damaged_parts_count, 0)}</span>` : ''}
                        ${num(sh.destroyed_parts_count, 0) > 0 ? `<span class="v2-pill v2-pill-danger">击毁停费待换新 ×${num(sh.destroyed_parts_count, 0)}</span>` : ''}
                      </div>
                    </div>
                    <div class="v2-mono v2-muted" style="font-size:11.5px">
                      驻泊：${escapeHtml(ctx.systemsMap.get(sh.system_id)?.name || sh.system_id)} · JIT 备件估算：合金 ${fmt(sh.est_alloys_need, 1)} + 装甲板 ${fmt(sh.est_armor_need, 1)}${num(sh.damaged_parts_count, 0) + num(sh.destroyed_parts_count, 0) > 0 ? ' + 报废部件换装最新认证型号' : ''}
                    </div>
                    <div style="text-align:right">
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-overhaul-ship="${escapeHtml(sh.id)}">🔧 JIT 承接大修与换件收款</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          `}
        </div>
      </div>

      <details class="v2-fold" data-morph-key="corp-pitch-fold" ${pitchProposals.length > 0 ? 'open' : ''} style="margin-top:10px">
        <summary>
          <span>🚀 进阶：新一代原型舰主动推销、海试定型与跨代改装 (${pitchProposals.length} 项在审)</span>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          ${renderCorpPitchNegotiationHtml(ctx.raw)}
        </div>
      </details>

      <details class="v2-fold" data-morph-key="corp-voyager-fold" ${voyCommissions.length > 0 ? 'open' : ''} style="margin-top:8px">
        <summary>
          <span>🌌 进阶：远洋特许巨轮与自由游商船团大单 (${voyCommissions.length} 份)</span>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          ${renderCorpVoyagerCommissionsHtml(ctx.raw)}
        </div>
      </details>

      <details class="v2-fold" data-morph-key="corp-regional-competitors-fold" style="margin-top:8px">
        <summary>
          <span>🏭 地方船厂竞争态势与技术分成账本（同行 ${num(ctx.raw?.regional_shipyards?.active_regional_yard_count)} 家）</span>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          ${renderCorpRegionalCompetitorsHtml(ctx.raw)}
        </div>
      </details>
    `);
  }

  // ==================== TAB 6: ZERO-HOARDING LIVE TICKER, SELF-MINED ORE & OWN FLEET ====================
  function renderSupplyTab(ctx) {
    const smug = ctx.corp.smuggling_level || 'none';
    const smugHeat = num(ctx.corp.smuggling_heat_bp, 0);
    const activeConcs = ctx.concessions.filter((c) => c.holder_is_player_corp && c.status === 'active');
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
      { id: 'machine_works', lbl: '⚙ 机械' },
      { id: 'ordnance_works', lbl: '🎯 军工' },
      { id: 'ai_compute', lbl: '🧠 智脑' },
    ];

    const fleetAndCapIds = new Set();
    for (const s of ctx.corpShips) {
      if (s?.id) fleetAndCapIds.add(s.id);
    }
    for (const s of toList(ctx.raw?.military?.ships)) {
      if (s?.id && (s.space_city || s.cutaway_summary || s.boarding_campaign)) {
        fleetAndCapIds.add(s.id);
      }
    }
    const curSub = subTabs.supply || 'logistics_ma';

    paintBody(`
      ${renderCorpGuidanceStripHtml(ctx)}
      ${corpHeroHtml({
        art: CORP_ART.logistics,
        kicker: 'CORPORATE LOGISTICS · EQUITY M&A & CUSTOMS',
        title: '🚚 商路变现、上游并购与在役巨舰剖面',
        desc: '调配海关报关姿态与自营商船队、并购上游实业获取优先直供配额，或切到第二页签检视在役巨舰内部剖面与太空城生态。',
      })}

      ${renderSubTabBarHtml(
        'supply',
        curSub,
        [
          {
            id: 'logistics_ma',
            label: '🚚 商路变现与产业并购',
            badge: `${ctx.convoys.length} 船队 · ${domFirms.length} 企`,
          },
          {
            id: 'fleet_cutaway',
            label: '🚢 巨舰五页签剖面与舰城生态',
            badge: `${fleetAndCapIds.size} 舰`,
          },
        ],
        `海关缉私热度 ${fmtBp(smugHeat)}`,
      )}

      ${curSub === 'logistics_ma' ? `
        <div class="v2-col" data-morph-key="supply-sub-logistics-ma" style="gap:11px">
          <div class="v2-card" style="padding:10px 14px">
            <div class="v2-between" style="flex-wrap:wrap;gap:8px">
              <div>
                <strong style="font-size:13px">🕵 国际贸易关务与走私姿态（硬禁运绝对不可绕过）</strong>
                <span class="v2-pill ${smugHeat >= 3500 ? 'v2-pill-danger' : 'v2-pill-warn'} v2-mono" style="margin-left:8px">缉私热度 ${fmtBp(smugHeat)}</span>
                <div class="v2-muted" style="font-size:11px;margin-top:2px">当《帝国宪章》开启审计权且走私热度 ≥36% 时，月结海关审计将查获逃税并处以罚没。</div>
              </div>
              <div class="v2-row" style="gap:8px">
                <div class="v2-seg">
                  ${SMUGGLING_META.map((m) => `<button type="button" class="${smug === m.id ? 'is-active' : ''}" data-set-smuggling="${m.id}" title="${escapeHtml(m.desc)}">${m.label}</button>`).join('')}
                </div>
                <button type="button" class="v2-btn v2-btn-sm ${ctx.corp.auto_haul_concessions ? 'v2-btn-good' : ''}" data-toggle-autohaul="${!ctx.corp.auto_haul_concessions}">
                  ${ctx.corp.auto_haul_concessions ? '✓ 外环自采矿自动回运: 开' : '○ 外环自采矿自动回运: 关'}
                </button>
              </div>
            </div>
          </div>

          <div class="v2-grid-2">
            <div class="v2-card" style="padding:11px 14px">
              <div class="v2-card-title">
                <span>🚢 企业自营商船队 (${ctx.corpShips.length} 艘 · 免运费拉矿 / 采矿船驻矿+20%)</span>
              </div>
              ${ctx.corpShips.length === 0 ? '<div class="v2-empty" style="padding:10px">当前尚无自营商船。可在「船厂产线」将货船/采矿船/殖民船开造并编入自营队。</div>' : `
                <div class="v2-col v2-corp-scroll-grid" style="max-height:190px">
                  ${ctx.corpShips.map((sh) => `
                    <div class="v2-between" style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border);gap:8px">
                      <div>
                        <strong>${escapeHtml(sh.name)}</strong>
                        <span class="v2-pill v2-pill-cyan" style="margin-left:5px">${escapeHtml(HULL_META[sh.hull_class]?.short || sh.hull_class)}</span>
                        ${sh.origin?.hull_serial ? `<span class="v2-pill v2-pill-purple v2-mono" style="margin-left:4px;font-size:10px">${escapeHtml(sh.origin.hull_serial)} · ${escapeHtml(sh.origin.block_label)}</span>` : ''}
                        <div class="v2-mono v2-muted" style="font-size:11px;margin-top:2px">
                          位置：${escapeHtml(ctx.systemsMap.get(String(sh.location_label || '').replace(/^system:/, ''))?.name || String(sh.location_label || '').replace(/^system:/, ''))}${sh.in_convoy ? ' · <b class="v2-cyan">航运执行中</b>' : ''}
                          ${sh.hull_class === 'mining' ? ` · 采掘加成 +${fmtBp(Math.max(2000, num(sh.mining_yield_bp)))}` : ''}
                        </div>
                      </div>
                      <div class="v2-row" style="gap:5px;flex-wrap:wrap">
                        ${sh.hull_class === 'mining' ? `
                          <select class="v2-select" data-assign-miner="${escapeHtml(sh.id)}" style="width:155px">
                            <option value="">停泊总部待命</option>
                            ${activeConcs.map((c) => `<option value="${escapeHtml(c.id)}" ${sh.assigned_concession_id === c.id ? 'selected' : ''}>派驻 ${escapeHtml(ctx.planetsMap.get(c.planet_id)?.name || c.id)} (${escapeHtml(resLabel(c.resource_id))})</option>`).join('')}
                          </select>
                        ` : ''}
                        ${!sh.in_convoy ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-sell-corp-ship="${escapeHtml(sh.id)}" title="在二手船市出售该自营船以回笼现金">💰 出售变现</button>` : ''}
                      </div>
                    </div>
                  `).join('')}
                </div>
              `}
            </div>

            <div class="v2-card" style="padding:11px 14px">
              <div class="v2-card-title"><span>📦 跨星系在途船队 (${ctx.convoys.length} 支) &amp; 特许矿区自采仓库</span></div>
              ${ctx.convoys.length > 0 ? `
                <div class="v2-col" style="margin-bottom:8px">
                  ${ctx.convoys.map((cv) => {
                    const pct = Math.round(((num(cv.total_days) - num(cv.days_left)) / Math.max(1, num(cv.total_days))) * 100);
                    return `
                      <div style="padding:6px 9px;border-radius:6px;background:rgba(56,189,248,0.08);border:1px solid rgba(56,189,248,0.28)">
                        <div class="v2-between" style="font-size:11.5px;margin-bottom:3px">
                          <span>🚚 <b>${escapeHtml(resLabel(cv.item?.item_id))} × ${fmt(cv.quantity, 1)}</b> (${escapeHtml(ctx.systemsMap.get(cv.from_system_id)?.name || cv.from_system_id)} → ${escapeHtml(ctx.systemsMap.get(cv.to_system_id)?.name || cv.to_system_id)})</span>
                          <div class="v2-row" style="gap:6px">
                            <span class="v2-mono v2-cyan">剩 ${cv.days_left} 日</span>
                            <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" style="padding:1px 6px;font-size:10.5px" data-cancel-convoy="${escapeHtml(cv.id)}">✕ 召回</button>
                          </div>
                        </div>
                        <div class="v2-bar"><div class="v2-bar-fill" style="width:${pct}%"></div></div>
                      </div>
                    `;
                  }).join('')}
                </div>
              ` : ''}

              ${ctx.warehouses.size === 0
                ? '<div class="v2-empty" style="padding:10px">暂无库存。自采矿产可用于造船抵扣或变现出售。</div>'
                : `<div class="v2-grid-2" style="gap:7px">
                    ${Array.from(ctx.warehouses.entries()).map(([loc, items]) => `
                      <div style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.3);border:1px solid var(--v2-border)">
                        <strong class="v2-mono v2-cyan" style="font-size:11.5px">📍 ${escapeHtml(loc)}</strong>
                        ${items.map((it) => `
                          <div class="v2-between" style="font-size:11.5px;margin-top:3px">
                            <span>${escapeHtml(resLabel(it.item))}${it.lien ? ` <small class="v2-warn">[留置]</small>` : ''}</span>
                            <div class="v2-row" style="gap:4px">
                              <b class="v2-mono">${fmt(it.qty, 1)}</b>
                              ${it.sysId && it.sysId !== ctx.corp.hq_system_id && !it.process && !it.lien ? `<button type="button" class="v2-btn v2-btn-sm" style="padding:1px 6px;font-size:10.5px" data-haul-from="${escapeHtml(it.sysId)}" data-haul-item="${escapeHtml(it.item)}" data-haul-qty="${Math.floor(it.qty)}">调回总部</button>` : ''}
                            </div>
                          </div>
                        `).join('')}
                      </div>
                    `).join('')}
                  </div>`}
            </div>
          </div>

          <details class="v2-fold" data-morph-key="corp-supply-jit-table-fold" ${Array.from(ctx.hqRawTotals.values()).some((q) => q >= 1) ? 'open' : ''}>
            <summary>
              <div class="v2-row" style="gap:8px;flex-wrap:wrap">
                <span>📊 总部自采矿变现与 ${COMMODITY_META.length} 类物资即期价（仅卖自采余量 · 造船自动订料）</span>
                <button type="button" class="v2-btn v2-btn-xs" data-corp-guide-tab="prices">查看完整物价行情 →</button>
              </div>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body">
            <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
              ${ctx.interstellarMarketOpen && ctx.openMarketPartners.length > 0 ? `
                <label class="v2-row" style="gap:5px;font-size:11.5px">
                  <span class="v2-muted">出口目标文明:</span>
                  <select class="v2-select" data-export-partner style="width:auto">
                    <option value="" ${!selectedExportPartner ? 'selected' : ''}>默认星际市场</option>
                    ${ctx.openMarketPartners.map((pt) => `<option value="${escapeHtml(pt.polity_id)}" ${selectedExportPartner === pt.polity_id ? 'selected' : ''}>🤝 ${escapeHtml(pt.polity_name)}</option>`).join('')}
                  </select>
                </label>
              ` : '<span class="v2-pill v2-pill-warn">🔒 星际市场未开（需领主签互开市场条约）</span>'}
            </div>
            <div class="v2-table-wrap">
              <table class="v2-table" style="font-size:12px">
                <thead>
                  <tr>
                    <th style="padding:5px 8px">战略物资</th>
                    <th style="padding:5px 8px">总部自采余量</th>
                    <th style="padding:5px 8px">国内即时价 (0税)</th>
                    <th style="padding:5px 8px">国际到岸价 (含税+运)</th>
                    <th style="padding:5px 8px">国际离岸净收</th>
                    <th style="padding:5px 8px">自采清仓变现 (仅卖)</th>
                  </tr>
                </thead>
                <tbody>
                  ${COMMODITY_META.map((c) => {
                    const mRow = ctx.marketRowsMap.get(c.id);
                    const pDom = num(mRow?.domestic_price, 0);
                    const intlBuy = num(mRow?.corp_landed_import_price, 0);
                    const intlSell = num(mRow?.corp_net_export_price, 0);
                    const tCfg = ctx.tariffs?.[c.id] || { import_bp: 0, export_bp: 0, import_embargo: false, export_embargo: false };
                    const impEmbargo = Boolean(mRow?.import_embargo || tCfg.import_embargo);
                    const expEmbargo = Boolean(mRow?.export_embargo || tCfg.export_embargo);
                    const buyIntlCheaper = !impEmbargo && intlBuy > 0 && intlBuy < pDom;
                    const sellIntlBetter = !expEmbargo && intlSell > pDom;
                    const hqHave = ctx.hqRawTotals.get(c.id) || 0;
                    const maxSell = Math.max(1, Math.floor(hqHave));
                    const savedQ = sellQtys.get(c.id);
                    const q = Math.max(1, Math.min(maxSell, savedQ != null ? savedQ : Math.min(40, maxSell)));
                    return `
                      <tr>
                        <td style="padding:5px 8px"><strong>${c.name}</strong> <small class="v2-muted">${c.kind}</small></td>
                        <td style="padding:5px 8px" class="v2-mono">${fmt(hqHave, 1)}</td>
                        <td style="padding:5px 8px" class="v2-mono"><strong>${fmt(pDom, 2)}</strong></td>
                        <td style="padding:5px 8px" class="v2-mono">
                          ${!ctx.interstellarMarketOpen
                            ? '<span class="v2-muted">🔒 未开启</span>'
                            : impEmbargo
                              ? '<span class="v2-pill v2-pill-danger">⛔ 硬进口禁运</span>'
                              : `<span class="v2-muted">${num(tCfg.import_bp) >= 0 ? '+' : ''}${fmtBp(tCfg.import_bp)} → </span><strong class="${buyIntlCheaper ? 'v2-good' : 'v2-warn'}">${fmt(intlBuy, 2)}</strong>`}
                        </td>
                        <td style="padding:5px 8px" class="v2-mono">
                          ${!ctx.interstellarMarketOpen
                            ? '<span class="v2-muted">🔒 未开启</span>'
                            : expEmbargo
                              ? '<span class="v2-pill v2-pill-danger">⛔ 硬出口禁令</span>'
                              : `<span class="v2-muted">-${fmtBp(tCfg.export_bp)} → </span><strong class="${sellIntlBetter ? 'v2-cyan' : 'v2-muted'}">${fmt(intlSell, 2)}</strong>`}
                        </td>
                        <td style="padding:5px 8px">
                          ${hqHave >= 1 ? `
                            <div class="v2-row" style="flex-wrap:nowrap">
                              <input type="number" class="v2-input v2-mono" data-sell-qty="${c.id}" value="${q}" min="1" max="${Math.floor(hqHave)}" step="1" style="width:60px;padding:3px 6px">
                              <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-sell-res="${c.id}" data-market="domestic">内卖</button>
                              <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-sell-res="${c.id}" data-market="${selectedExportPartner ? `partner:${escapeHtml(selectedExportPartner)}` : 'international'}" ${!ctx.interstellarMarketOpen || expEmbargo ? 'disabled title="星际市场未开或出口禁令中"' : ''}>出口</button>
                            </div>
                          ` : '<span class="v2-muted" style="font-size:11px">造船时自动订料</span>'}
                        </td>
                      </tr>
                    `;
                  }).join('')}
                </tbody>
              </table>
            </div>
            </div>
          </details>

          <div class="v2-card" style="padding:11px 14px">
            <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
              <div>
                <div class="v2-card-title" style="margin:0"><span>🏢 国内各星独立企业股权并购与 40% 优先直供 (${domFirms.length} 家)</span></div>
                <div class="v2-muted" style="font-size:11px">持股 ≥25% 可开启 40% 优先直供（自动抵扣造船 JIT 物料），受 60% 反垄断与地方反收购令约束。</div>
              </div>
              <div class="v2-seg" style="flex-wrap:wrap">
                ${SECTOR_TABS.map((st) => `<button type="button" class="${firmSectorFilter === st.id ? 'is-active' : ''}" data-firm-sec-filter="${st.id}">${st.lbl}</button>`).join('')}
              </div>
            </div>
            ${filteredFirms.length === 0 ? '<div class="v2-empty">当前筛选下暂无在营国内企业。</div>' : `
              <div class="v2-grid-2 v2-corp-scroll-grid">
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
                          <strong style="color:#e0f2fe;font-size:13px">${escapeHtml(fm.name)}</strong>
                          <span class="v2-pill" style="margin-left:5px">${escapeHtml(fm.planet_name)}</span>
                          <span class="v2-pill v2-pill-cyan" style="margin-left:3px">${escapeHtml(fm.sector_zh)}</span>
                        </div>
                        <div class="v2-row" style="gap:4px">
                          ${shielded ? '<span class="v2-pill v2-pill-danger" title="目标星球开启了反恶意收购保护令">🛡 反收购令</span>' : ''}
                          <span class="v2-pill ${num(fm.net_profit) >= 0 ? 'v2-pill-good' : 'v2-pill-warn'}">${escapeHtml(fm.status)}</span>
                        </div>
                      </div>
                      <div class="v2-stat-grid" style="grid-template-columns:repeat(4,minmax(0,1fr))">
                        <div class="v2-stat-box"><span>出厂价/成本</span><strong class="v2-cyan">${fmt(fm.ask_price, 2)} / ${fmt(fm.unit_cost, 2)}</strong></div>
                        <div class="v2-stat-box"><span>市占 / 效率+专精</span><strong>${fmtBp(fm.sales_share_bp)} · ${Math.round(num(fm.efficiency_bp, 10000) / 100)}%${num(fm.learning_bonus_bp, 0) > 0 ? ` <small class="v2-good">+${(num(fm.learning_bonus_bp, 0) / 100).toFixed(1)}%</small>` : ''}</strong></div>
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
                        <div class="v2-row" style="gap:5px;flex-wrap:wrap">
                          ${myStake < 10000 ? `<input type="number" class="v2-input v2-mono" data-invest-stake-pct="${escapeHtml(fm.firm_id)}" value="25" min="10" max="${Math.max(10, Math.round((10000 - myStake) / 100))}" step="5" style="width:52px" title="自定义参股/增持百分比 (%)"><button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-invest-firm="${escapeHtml(fm.firm_id)}" data-stake="2500" data-lift="false">📈 增持</button>` : ''}
                          ${myStake <= 5000 ? `<button type="button" class="v2-btn v2-btn-sm ${shielded ? 'v2-btn-amber' : ''}" data-invest-firm="${escapeHtml(fm.firm_id)}" data-stake="${Math.max(2500, 5100 - myStake)}" data-lift="${shielded ? 'true' : 'false'}" data-fixed-stake="true">${shielded ? '⚖ 溢价和解控股' : '👑 控股 51%'}</button>` : ''}
                          ${myStake >= 2500 ? `<button type="button" class="v2-btn v2-btn-sm ${directOn ? 'v2-btn-good' : 'v2-btn-ghost'}" data-toggle-supply="${escapeHtml(fm.firm_id)}" data-enabled="${directOn ? 'false' : 'true'}">${directOn ? '✓ 40%直供中' : '🔗 开启40%直供'}</button>` : ''}
                          ${myStake > 0 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-divest-firm="${escapeHtml(fm.firm_id)}" data-sell-stake="${Math.min(2500, myStake)}" title="按市场流动性折价减持回笼现金">📉 减持${Math.round(Math.min(2500, myStake) / 100)}%</button>` : ''}
                          ${myStake > 2500 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-divest-firm="${escapeHtml(fm.firm_id)}" data-sell-stake="${myStake}" title="清仓全部持股迅速回笼现金">💸 清仓</button>` : ''}
                        </div>
                      </div>
                    </div>
                  `;
                }).join('')}
              </div>
            `}
          </div>
        </div>
      ` : `
        <div class="v2-col" data-morph-key="supply-sub-fleet-cutaway" style="gap:11px">
          ${renderCorpSpaceCityInspectorHtml(ctx.raw)}
          ${renderCorpShipCutawayTabsHtml(ctx.raw)}
        </div>
      `}
    `);
  }

  function renderPricesTab(ctx) {
    paintBody(renderMarketPricesHtml({
      role: 'corp',
      markets: ctx.markets || {},
      catFilter: pricesCategoryFilter,
    }));
  }

  function renderMines(ctx) {
    const myConcs = ctx.concessions.filter((c) => c.holder_is_player_corp);
    paintBody(`
      <div class="v2-grid-2">
        <div class="v2-card">
          <div class="v2-card-title"><span>⛏ 领主挂牌矿权密封拍卖 (${ctx.auctions.length} 处)</span></div>
          ${ctx.auctions.length === 0 ? '<div class="v2-empty">当前暂无挂牌中的矿权拍卖。</div>' : `
            <div class="v2-col">
              ${ctx.auctions.map((a) => {
                const pName = ctx.planetsMap.get(a.planet_id)?.name || a.planet_id;
                const prevBid = a.my_sealed_bid;
                const defOut = Math.max(10, Math.round(num(prevBid?.[1], a.suggested_committed_output ?? 60)));
                const defUp = Math.round(num(prevBid?.[0], Math.max(50, num(a.min_upfront, 400) * 1.1)));
                return `
                  <form class="v2-bay-card" data-form-bid="${escapeHtml(a.id)}">
                    <div class="v2-between">
                      <strong>${escapeHtml(pName)} · ${escapeHtml(resLabel(a.resource_id))}</strong>
                      <span class="v2-pill v2-pill-cyan">${a.term_months}月 · 矿税 ${fmtBp(a.royalty_bp)}</span>
                    </div>
                    <div class="v2-mono v2-muted" style="font-size:11px">底价首付 ${fmt(a.min_upfront)} · 保证金 ${fmt(a.performance_bond)}</div>
                    ${prevBid ? `<div class="v2-pill v2-pill-good">已投密封标：首付 ${fmt(prevBid[0])} · 承诺月产 ${fmt(prevBid[1])}</div>` : ''}
                    <div class="v2-row">
                      <input class="v2-input v2-mono" name="upfront_bid" type="number" min="${Math.ceil(num(a.min_upfront, 50))}" value="${defUp}" style="width:100px" title="首付出价">
                      <input class="v2-input v2-mono" name="committed_output" type="number" min="5" value="${defOut}" style="width:90px" title="承诺月产">
                      <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">提交密封标</button>
                    </div>
                  </form>
                `;
              }).join('')}
            </div>
          `}
        </div>

        <div class="v2-card">
          <div class="v2-card-title"><span>🏭 在营特许矿区 (${myConcs.length} 处)</span></div>
          ${myConcs.map((c) => {
            const st = parseConcessionStatus(c.status);
            return `
              <div class="v2-between" style="padding:8px 10px;border-radius:6px;background:rgba(0,0,0,0.28);margin-bottom:6px;font-size:12px">
                <div>
                  <strong>${escapeHtml(ctx.planetsMap.get(c.planet_id)?.name || c.planet_id)} · ${escapeHtml(resLabel(c.resource_id))}</strong>
                  <span class="v2-pill ${st.cls}" style="margin-left:5px">${st.label}</span>
                  <div class="v2-mono v2-muted" style="font-size:11px">上月实采 ${fmt(c.last_month_output, 1)} / 承诺 ${fmt(c.committed_output, 1)} · 剩 ${c.remaining_months} 月</div>
                </div>
                ${construction(ctx, k => k.concession_id === c.id) || `<button type="button" class="v2-btn v2-btn-sm" data-upgrade-conc="${escapeHtml(c.id)}">升级矿井基建</button>`}
              </div>
            `;
          }).join('')}

          ${myConcs.length ? '' : '<div class="v2-empty">尚未取得特许矿权</div>'}
        </div>
      </div>
    `);
  }

  function renderFilings(ctx) {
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
    const bonds = num(ctx.corp.corp_bonds_issued, 0);
    const divPayable = num(ctx.corp.dividend_payable, 0);
    const wagesPayable = num(ctx.corp.wages_payable, 0);

    paintBody(`<div class="finance-body">
      ${corpHeroHtml({
        art: CORP_ART.boardroom,
        kicker: 'CORPORATE FINANCE · CAPITAL & FILINGS',
        title: '🏛 损益财报与资本',
        desc: '核阅税后损益、筹措扩产资金，决定公司信条和宪章条款。',
      })}

      ${(divPayable > 0 || wagesPayable > 0 || ctx.corp.receivership_active) ? `
        <div class="v2-contraband-banner" style="padding:11px 14px">
          ${ctx.corp.receivership_active ? '<b>🚨 破产托管激活</b>：等待领主裁决救助/重组方案！ ' : ''}
          ${divPayable > 0 ? `<b>⚠ 应付国有利润分成挂账 ${fmt(divPayable, 1)}</b>（清偿前冻结新矿权竞拍）。 ` : ''}
          ${wagesPayable > 0 ? `<b>⚠ 应付欠薪 ${fmt(wagesPayable, 1)}</b>。` : ''}
        </div>
      ` : ''}

        <div class="v2-card">
          <div class="v2-card-title"><span>📑 近 8 期企业损益与 AMT / 研发抵税财报（抵税结转池 ${fmt(ctx.corp.rd_carryforward, 1)}）</span></div>
          ${ctx.filings.length === 0 ? '<div class="v2-empty">首个月结日后生成企业穿透损益表。</div>' : `
            <div class="v2-table-wrap">
              <table class="v2-table v2-mono" style="font-size:11.5px">
                <thead><tr><th>月</th><th>营收</th><th>成本</th><th>科研</th><th>毛利</th><th>税(AMT)</th><th>分成</th><th>现金</th></tr></thead>
                <tbody>
                  ${[...ctx.filings].reverse().slice(0, 8).map((f) => `
                    <tr>
                      <td>M${f.month}</td>
                      <td class="v2-good">${fmt(f.revenue, 0)}</td>
                      <td>${fmt(f.cogs, 0)}</td>
                      <td>${fmt(f.rd_expense, 0)}</td>
                      <td class="${num(f.gross_profit) >= 0 ? 'v2-good' : 'v2-danger'}">${fmt(f.gross_profit, 0)}</td>
                      <td class="v2-warn">${fmt(f.tax_paid, 0)}</td>
                      <td class="v2-cyan">${fmt(f.profit_share_paid, 0)}</td>
                      <td><b>${fmt(f.cash_closing, 0)}</b></td>
                    </tr>
                  `).join('')}
                </tbody>
              </table>
            </div>
          `}
        </div>
      ${ctx.raw.fiscal?.bank ? `<div class="v2-card v2-between">
        <strong>🏦 国家银行 · 授信可用 ${fmt(ctx.raw.fiscal.bank.available, 1)} Cr · 在贷 ${fmt(ctx.raw.fiscal.bank.principal, 1)} Cr</strong>
        <button class="v2-btn v2-btn-primary" data-open-bank>贷款与还款</button>
      </div>` : ''}
      <div class="v2-split-main">
        <div class="v2-card">
          <div class="v2-card-title"><span>🧭 董事会五大核心经营信条 (Corporate Doctrine)</span></div>
          <div class="v2-grid-2" style="gap:8px">
            ${DOCTRINE_META.map((d) => {
              const active = ctx.corp.doctrine === d.id;
              return `
                <button type="button" class="v2-doctrine-card ${active ? 'is-active' : ''}" data-set-doctrine="${d.id}">
                  <strong>${active ? '✓ ' : ''}${d.label}</strong>
                  <small>${d.desc}</small>
                </button>
              `;
            }).join('')}
          </div>
        </div>

        <div class="v2-card">
          <div class="v2-card-title"><span>🏦 企业扩产债券台 (国内民间储蓄认购 · 月息 1.2% · 上限 3500)</span></div>
          <div class="v2-grid-2" style="margin-bottom:10px">
            <div class="v2-stat-box"><span>公司账面现金</span><strong class="v2-cyan">${fmt(ctx.cash, 1)}</strong></div>
            <div class="v2-stat-box"><span>未偿企业债本金</span><strong class="${bonds > 0 ? 'v2-warn' : 'v2-good'}">${fmt(bonds, 1)} / 3500</strong></div>
          </div>
          <div class="v2-row" style="gap:8px;flex-wrap:wrap">
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-issue-bond="500">＋ 发行 500 企业债</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-issue-bond="1000">＋ 发行 1000 企业债</button>
            ${bonds > 0 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-repay-bond="500">偿还 500 本金</button>` : ''}
          </div>
        </div>
      </div>

      ${ctx.kickbacks.length > 0 ? `
        <div class="v2-col">
          ${ctx.kickbacks.map((kd) => `
            <div class="v2-dilemma-card">
              <div class="v2-between">
                <strong style="color:#fcd34d">⚠ 流官总督「${escapeHtml(kd.gov_name)}」索要灰色矿税回扣</strong>
                <span class="v2-pill v2-pill-warn">星球 ${escapeHtml(ctx.planetsMap.get(kd.planet_id)?.name || kd.planet_id)}</span>
              </div>
              <p style="margin:0;font-size:12.5px">索贿 <b>${fmt(kd.bribe_amount, 1)}</b>，承诺暗降上缴矿税 <b>${fmtBp(kd.royalty_evasion_bp)}</b>：</p>
              <div class="v2-grid-3">
                <button type="button" class="v2-btn v2-btn-amber" data-kickback="${escapeHtml(kd.id)}" data-reply="pay">💰 行贿合谋 (逃税留把柄)</button>
                <button type="button" class="v2-btn" data-kickback="${escapeHtml(kd.id)}" data-reply="refuse">🛡 硬刚拒贿 (考核同步-15%免罚没)</button>
                <button type="button" class="v2-btn v2-btn-good" data-kickback="${escapeHtml(kd.id)}" data-reply="report">📣 铁证举报给领主</button>
              </div>
            </div>
          `).join('')}
        </div>
      ` : ''}

      <div class="v2-card">
        <div class="v2-card-title">贵族公关 · ${ctx.houses.length} 家</div>
          ${ctx.houses.length > 0 ? `
            <div style="margin-top:8px;padding-top:8px;border-top:1px solid var(--v2-border)">
              <div class="v2-mono v2-muted" style="font-size:11px;margin-bottom:6px">👑 主动商务公关受封贵族（赞助 150 信用即刻催生高毛利定向造船单）</div>
              <div class="v2-col" style="gap:6px">
                ${ctx.houses.map((h) => `
                  <div class="v2-between" style="font-size:12px">
                    <span><b>${escapeHtml(h.name)}</b> (第${h.generation}代 · 态势: ${escapeHtml(h.stance_label)})</span>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-lobby-house="${escapeHtml(h.id)}">💼 商务游说 (150)</button>
                  </div>
                `).join('')}
              </div>
            </div>
          ` : '<div class="v2-muted" style="font-size:11.5px;margin-top:6px">领主分封世袭贵族后，可在此主动游说贵族获取高溢价订单。</div>'}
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

      <div>
        <form class="v2-card" data-form-propose-charter>
          <div class="v2-card-title"><span>📜 帝国宪章条款与对等修订提案（现行税 ${fmtBp(ch.corp_tax_bp)} · 分成 ${fmtBp(ch.profit_share_bp)}）</span></div>
          <div class="v2-form-grid">
            <div class="v2-field"><label>企业税 (%)</label><input class="v2-input v2-mono" name="corp_tax_pct" type="number" min="5" max="45" value="${Math.round(charterDraft.corp_tax_bp / 100)}"></div>
            <div class="v2-field"><label>利润分成 (%)</label><input class="v2-input v2-mono" name="profit_share_pct" type="number" min="10" max="45" value="${Math.round(charterDraft.profit_share_bp / 100)}"></div>
            <div class="v2-field"><label>豁免工位 (%)</label><input class="v2-input v2-mono" name="reserved_labor_pct" type="number" min="5" max="40" value="${Math.round(charterDraft.reserved_labor_bp / 100)}"></div>
            <div class="v2-field" style="justify-content:flex-end">
              <label class="v2-row"><input type="checkbox" name="audit_right" ${charterDraft.audit_right ? 'checked' : ''}> 开放成本审计权</label>
              <label class="v2-row"><input type="checkbox" name="arms_export" ${charterDraft.arms_export ? 'checked' : ''}> 申请贵族军售许可</label>
            </div>
          </div>
          <div class="v2-between" style="margin-top:10px">
            ${typeof onOpenOtherRole === 'function' ? '<button type="button" class="v2-btn v2-btn-sm" data-open-other>👑 开启领主视角</button>' : '<span></span>'}
            <button type="submit" class="v2-btn v2-btn-primary">呈递宪章修订案</button>
          </div>
        </form>
      </div>
      </div>
    `);
  }

  function renderCurrentTab(force = false) {
    if (destroyed) return;
    const view = lastView || getView?.();
    if (!view) {
      paintBody(`<div class="v2-card"><div class="v2-empty">正在同步国家垄断公司 V2.3 精密工业遥测快照...</div></div>`);
      return;
    }
    const ctx = normalizeCorpView(view);
    renderDock(ctx);
    const items = sections[activeTab];
    const badges = {};
    if (activeTab === 'rd_design') {
      const patents = ctx.raw.patent_ecosystem || {};
      const licensed = ctx.patents.length + toList(patents.corp_vendor_licenses).length + toList(patents.listings).length;
      const vendors = toList(patents.vendors).filter(v => !v.blocked_reason);
      badges.patents_vendors = `${licensed} 专利 · ${vendors.length} 供应商`;
      badges.laws_bench = `${ctx.componentsList.filter(c => !c.is_baseline_gen0).length} 原型`;
    }
    sectionsEl.hidden = !items;
    morphHtml(sectionsEl, items ? renderSubTabBarHtml(activeTab, subTabs[activeTab],
      items.map(([id, label]) => ({ id, label, badge: badges[id] })),
      activeTab === 'rd_design' ? `技术扩散 +${fmtBp(ctx.science.npc_tech_diffusion_bp)}` : '') : '');
    mapMountEl.hidden = activeTab !== 'starmap' || subTabs.starmap !== 'routes';
    sceneMountEl.hidden = !(activeTab === 'shipyard' && (subTabs.shipyard || 'assembly_slipways') === 'assembly_slipways');

    if (!mapMountEl.hidden) {
      paintBody('');
      ensureMapMounted(ctx);
      tutorial.render(view);
      return;
    }

    if (activeTab === 'shipyard' && drydockScene) {
      drydockScene.update(ctx);
    }

    if (!force && isUserEditing()) {
      pendingRender = true;
      return;
    }
    pendingRender = false;

    if (activeTab === 'shipyard') renderShipyardTab(ctx);
    else if (activeTab === 'rd_design' && subTabs.rd_design === 'wargear_lab') paintBody(renderCorpWargearWorkshopHtml(ctx.raw));
    else if (activeTab === 'rd_design' && subTabs.rd_design !== 'blueprints') renderScienceTab(ctx);
    else if (activeTab === 'rd_design' && subTabs.rd_design === 'blueprints') renderBlueprintsTab(ctx);
    else if (activeTab === 'orders') renderOrdersTab(ctx);
    else if (activeTab === 'supply') renderSupplyTab(ctx);
    else if (activeTab === 'starmap') renderMines(ctx);
    else if (activeTab === 'finance' && subTabs.finance === 'prices') renderPricesTab(ctx);
    else if (activeTab === 'finance') renderFilings(ctx);
    tutorial.render(view);
  }

  function setTab(tabId, stepHint = '', section = '') {
    const alias = {
      science: ['rd_design', 'patents_vendors'], blueprints: ['rd_design', 'blueprints'],
      prices: ['finance', 'prices'], concessions: ['finance', 'filings'],
    }[tabId];
    if (alias) [tabId, section] = alias;
    if (sections[tabId]?.some(([id]) => id === section)) subTabs[tabId] = section;
    if (stepHint === 'modular_blueprint') subTabs.rd_design = 'blueprints';
    if (stepHint === 'patent_or_mine') { tabId = 'starmap'; subTabs.starmap = 'mines'; }
    if (!CORP_TABS.some((t) => t.id === tabId)) return;
    if (stepHint === 'workshop_supply') subTabs.shipyard = 'component_workshops';
    else if (stepHint === 'drydock_launch') subTabs.shipyard = 'assembly_slipways';
    else if (stepHint === 'science_budget') subTabs.rd_design = 'patents_vendors';
    else if (stepHint === 'prototype_bench') subTabs.rd_design = 'laws_bench';
    if (activeTab !== tabId) resetMorphCache(bodyMountEl);
    activeTab = tabId;
    window.scrollTo(0, 0);
    if (activeTab === 'shipyard' && quoteIntent.open) fetchLiveOrderQuote();
    renderCurrentTab(true);
  }

  // ==================== EVENT DELEGATION ====================
  dockEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-tab]');
    if (btn) setTab(btn.dataset.tab);
  });

  stageEl.addEventListener('focusout', () => {
    if (pendingRender && !isUserEditing()) {
      setTimeout(() => {
        if (pendingRender && !isUserEditing()) renderCurrentTab(true);
      }, 60);
    }
  });

  stageEl.addEventListener('input', (ev) => {
    // --- [lego-ship-architect] ---
    if (legoDesigner.handleInput(ev)) return;
    const t = ev.target;
    if (t.dataset.bpField === 'name') {
      bpDraft.name = t.value;
    } else if (t.dataset.protoName !== undefined) {
      protoDraft.name = t.value;
    } else if (t.dataset.quoteHullName !== undefined) {
      quoteIntent.hull_custom_name = t.value;
    } else if (t.dataset.protoIntensity !== undefined) {
      protoDraft.intensity_bp = Number(t.value);
      requestComponentPreview();
      renderCurrentTab(true);
    } else if (t.dataset.protoTuning !== undefined) {
      protoDraft.tuning_bp = Number(t.value);
      requestComponentPreview();
      renderCurrentTab(true);
    } else if (t.dataset.sellQty) {
      sellQtys.set(t.dataset.sellQty, Math.max(1, num(t.value, 10)));
    }
  });

  stageEl.addEventListener('change', (ev) => {
    // --- [lego-ship-architect] ---
    if (legoDesigner.handleChange(ev)) return;
    const t = ev.target;
    if (t.dataset.wsModeSel) {
      wsDraftMode.set(t.dataset.wsModeSel, t.value);
      renderCurrentTab(true);
    } else if (t.dataset.wsProcSel) {
      wsDraftProc.set(t.dataset.wsProcSel, t.value);
      renderCurrentTab(true);
    } else if (t.dataset.wsSkuChk) {
      const wsId = t.dataset.wsSkuChk;
      const ctx = normalizeCorpView(lastView || getView?.());
      const ws = ctx.workshops.find((w) => w.id === wsId);
      const maxSkus = num(ws?.level, 1) * 2;
      const prev = new Set(wsDraftSkus.get(wsId) ?? (ws?.assigned_component_ids || []));
      if (t.checked) {
        if (prev.size >= maxSkus) {
          t.checked = false;
          return;
        }
        prev.add(t.value);
      } else {
        prev.delete(t.value);
      }
      wsDraftSkus.set(wsId, Array.from(prev));
      renderCurrentTab(true);
    } else if (t.dataset.protoSubtype !== undefined) {
      protoDraft.subtypeIdx = Number(t.value);
      protoDraft.material_family = currentProtoSub().defaultMat;
      requestComponentPreview();
      renderCurrentTab(true);
    } else if (t.dataset.protoMat !== undefined) {
      protoDraft.material_family = t.value;
      requestComponentPreview();
      renderCurrentTab(true);
    } else if (t.dataset.protoProc !== undefined) {
      protoDraft.process_id = t.value;
      requestComponentPreview();
      renderCurrentTab(true);
    } else if (t.dataset.bpProcSel !== undefined) {
      bpDraft.process_id = t.value;
      requestBlueprintPreview();
      renderCurrentTab(true);
    } else if (t.dataset.slotCompPicker) {
      const slotId = t.dataset.slotCompPicker;
      const compId = t.value;
      if (Array.isArray(bpDraft.slots)) {
        const found = bpDraft.slots.find((s) => s.slot_id === slotId);
        if (found) found.component_id = compId;
        else bpDraft.slots.push({ slot_id: slotId, component_id: compId });
      }
      bpDraft.pending_preset = null;
      requestBlueprintPreview();
      renderCurrentTab(true);
    } else if (t.dataset.exportPartner !== undefined) {
      selectedExportPartner = t.value || '';
      renderCurrentTab(true);
    } else if (t.dataset.surveyOrderBp) {
      surveyOrderBpDrafts.set(t.dataset.surveyOrderBp, t.value || '');
    } else if (t.dataset.assignMiner) {
      sendCmd?.({
        type: 'assign_mining_vessel',
        ship_id: t.dataset.assignMiner,
        concession_id: t.value || null,
      });
    } else if (handleShipCutawayUiChange(t, getRoomAuth, () => renderCurrentTab(true))) {
      return;
    }
  });

  stageEl.addEventListener('click', (ev) => {
    const subBtn = ev.target.closest('[data-corp-subtab]');
    if (subBtn) {
      const grp = subBtn.dataset.corpSubtabGroup || activeTab;
      const nextSub = subBtn.dataset.corpSubtab;
      if (nextSub && subTabs[grp] !== nextSub) {
        subTabs[grp] = nextSub;
        renderCurrentTab(true);
      }
      return;
    }
    // --- [lego-ship-architect] ---
    if (legoDesigner.handleClick(ev)) return;
    const slotNode = ev.target.closest('[data-select-slot]');
    if (slotNode) {
      bpDraft.selected_slot_id = slotNode.getAttribute('data-select-slot');
      renderCurrentTab(true);
      return;
    }

    const btn = ev.target.closest('button');
    if (!btn) return;

    if (btn.dataset.corpDismissGuide !== undefined) {
      hideGuidanceStrip = true;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.corpGuideTab) {
      setTab(btn.dataset.corpGuideTab, btn.dataset.corpGuideStep || '');
      return;
    }
    if (btn.hasAttribute('data-open-bank')) {
      rootEl.parentElement.querySelector('[data-hud-action="bank"]')?.click();
      return;
    }
    if (btn.dataset.jumpTab) { setTab(btn.dataset.jumpTab, '', btn.dataset.jumpSection); return; }
    if (handleGroundWildUiClick(btn, stageEl, sendCmd)) return;
    if (btn.dataset.pricesGoto) {
      if (btn.dataset.pricesGoto === 'supply') subTabs.supply = 'logistics_ma';
      setTab(btn.dataset.pricesGoto);
      return;
    }
    if (btn.dataset.pricesCat) {
      pricesCategoryFilter = btn.dataset.pricesCat;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.firmSecFilter) {
      firmSectorFilter = btn.dataset.firmSecFilter;
      renderCurrentTab(true);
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
    if (btn.dataset.investFirm) {
      const pctInput = btn.dataset.fixedStake === 'true'
        ? null
        : stageEl.querySelector(`[data-invest-stake-pct="${CSS.escape(btn.dataset.investFirm)}"]`);
      const stakeBp = pctInput
        ? Math.max(1000, Math.min(10000, Math.round(num(pctInput.value, 25) * 100)))
        : Math.max(1000, Math.round(num(btn.dataset.stake, 2500)));
      sendCmd?.({
        type: 'invest_in_domestic_firm',
        firm_id: btn.dataset.investFirm,
        buy_stake_bp: stakeBp,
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
    if (btn.dataset.openOther !== undefined) { onOpenOtherRole?.(); return; }
    if (btn.dataset.reopenTut !== undefined) {
      tutorial.expand?.();
      sendCmd?.({ type: 'update_corp_tutorial', active: true, skipped: false });
      return;
    }
    if (btn.dataset.cancelInfra) return sendCmd?.({ type: 'cancel_corp_infra_build', job_id: btn.dataset.cancelInfra });
    if (btn.dataset.cancelBench) return sendCmd?.({ type: 'cancel_component_bench_test', component_id: btn.dataset.cancelBench });
    if (btn.dataset.withdrawQuote) return sendCmd?.({ type: 'withdraw_rfq_quote', contract_id: btn.dataset.withdrawQuote });
    if (btn.dataset.expandYard) {
      sendCmd?.({ type: 'expand_assembly_yard', scale: btn.dataset.expandYard });
      return;
    }
    if (btn.dataset.cancelBuild) {
      sendCmd?.({ type: 'cancel_ship_build', job_id: btn.dataset.cancelBuild });
      return;
    }
    if (btn.dataset.layupJob) {
      sendCmd?.({
        type: 'move_build_job_to_layup_mooring',
        job_id: btn.dataset.layupJob,
        resume_to_slipway: btn.dataset.resumeLayup === 'true',
      });
      return;
    }
    if (btn.dataset.forecloseLayup) {
      sendCmd?.({ type: 'foreclose_layup_hull', job_id: btn.dataset.forecloseLayup });
      return;
    }
    if (btn.dataset.toggleShift !== undefined) {
      sendCmd?.({ type: 'set_shift_policy', overtime: btn.dataset.toggleShift === 'true' });
      return;
    }
    if (btn.dataset.deployMode) {
      shipDeployMode = btn.dataset.deployMode;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.openQuote) {
      openQuotePanel({
        blueprintId: btn.dataset.openQuote,
        contractId: btn.dataset.contract || null,
        lotId: btn.dataset.lot || null,
        deploy: btn.dataset.deploy || shipDeployMode || 'export',
      });
      return;
    }
    if (btn.dataset.closeQuote !== undefined) {
      quoteIntent.open = false;
      liveQuote = null;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.refreshQuote !== undefined) {
      fetchLiveOrderQuote();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.quoteDeploy) {
      quoteIntent.deployment_mode = btn.dataset.quoteDeploy;
      fetchLiveOrderQuote();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.buildShip) {
      const details = btn.dataset.blueprintDetails !== undefined;
      const id = btn.dataset.buildShip;
      if (btn.disabled || waitingBlueprint(normalizeCorpView(lastView).shipyardJobs, id)) return;
      if (details && (!liveQuote || !(liveQuote.valid || liveQuote.can_stage) || !liveQuote.affordable)) return;
      sendCmd?.({
        type: 'start_ship_build',
        blueprint_id: id,
        deployment_mode: details ? quoteIntent.deployment_mode : btn.dataset.deploy,
        hull_custom_name: details ? quoteIntent.hull_custom_name.trim() || null : null,
        ...(details ? { max_quote_total: liveQuote.grand_total_cash_due, expected_quote_hash: liveQuote.quote_hash } : {}),
      });
      quoteIntent.open = false;
      liveQuote = null;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.upgradeWs) {
      sendCmd?.({ type: 'upgrade_workshop', workshop_id: btn.dataset.upgradeWs });
      return;
    }
    if (btn.dataset.unlockTooling) {
      sendCmd?.({ type: 'unlock_tooling_improvement', tooling_id: btn.dataset.unlockTooling });
      return;
    }
    if (btn.dataset.benchTest) {
      sendCmd?.({ type: 'run_component_bench_test', design_id: btn.dataset.benchTest });
      return;
    }
    if (btn.dataset.iterateComp) {
      const cid = btn.dataset.iterateComp;
      const intEl = stageEl.querySelector(`[data-iter-int="${CSS.escape(cid)}"]`);
      const tuneEl = stageEl.querySelector(`[data-iter-tune="${CSS.escape(cid)}"]`);
      sendCmd?.({
        type: 'iterate_component_prototype',
        design_id: cid,
        intensity_bp: Math.round(num(intEl?.value, 5800)),
        tuning_bp: Math.round(num(tuneEl?.value, 6200)),
      });
      return;
    }
    if (btn.dataset.filePatent) {
      sendCmd?.({
        type: 'register_patent',
        target_kind: btn.dataset.filePatent,
        target_id: btn.dataset.patTarget,
        policy: btn.dataset.patPolicy || 'open_license',
      });
      return;
    }
    if (btn.dataset.togglePatent) {
      sendCmd?.({
        type: 'set_patent_policy',
        patent_id: btn.dataset.togglePatent,
        policy: btn.dataset.nextPolicy,
      });
      return;
    }
    if (btn.dataset.bpHull) {
      bpDraft.hull_class = btn.dataset.bpHull;
      bpDraft.slots = null;
      bpDraft.pending_preset = 'balanced';
      bpDraft.selected_slot_id = 'shell_1';
      requestBlueprintPreview();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.bpPreset) {
      bpDraft.slots = null;
      bpDraft.pending_preset = btn.dataset.bpPreset;
      requestBlueprintPreview();
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.startClone) {
      cloneTargetBpId = btn.dataset.startClone;
      cloneDraftName = btn.dataset.cloneSuggest || '';
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.cancelClone !== undefined) {
      cloneTargetBpId = '';
      cloneDraftName = '';
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.surveyShipOrder) {
      const oid = btn.dataset.surveyShipOrder;
      const sel = stageEl.querySelector(`[data-survey-order-bp="${CSS.escape(oid)}"]`);
      const accept = btn.dataset.accept === 'true';
      sendCmd?.({
        type: 'respond_survey_ship_order',
        offer_id: oid,
        accept,
        blueprint_id: accept ? (sel?.value || surveyOrderBpDrafts.get(oid) || null) : null,
      });
      surveyOrderBpDrafts.delete(oid);
      return;
    }
    if (btn.dataset.houseDeal) {
      const did = btn.dataset.houseDeal;
      const sel = stageEl.querySelector(`[data-hdeal-bp="${CSS.escape(did)}"]`);
      sendCmd?.({
        type: 'respond_house_deal',
        deal_id: did,
        accept: btn.dataset.accept === 'true',
        blueprint_id: sel?.value || null,
      });
      return;
    }
    if (btn.dataset.overhaulShip) {
      sendCmd?.({ type: 'service_naval_overhaul', ship_id: btn.dataset.overhaulShip });
      return;
    }
    if (btn.dataset.setSmuggling) {
      sendCmd?.({ type: 'set_smuggling_posture', level: btn.dataset.setSmuggling });
      return;
    }
    if (btn.dataset.toggleAutohaul !== undefined) {
      sendCmd?.({ type: 'set_auto_haul_concessions', enabled: btn.dataset.toggleAutohaul === 'true' });
      return;
    }
    if (btn.dataset.haulFrom) {
      const ctx = normalizeCorpView(lastView || getView?.());
      sendCmd?.({
        type: 'dispatch_warehouse_haul',
        from_system_id: btn.dataset.haulFrom,
        to_system_id: ctx.corp.hq_system_id,
        item_id: btn.dataset.haulItem,
        quantity: Math.max(1, num(btn.dataset.haulQty, 20)),
      });
      return;
    }
    if (btn.dataset.buildBranch) {
      sendCmd?.({
        type: 'build_branch_facility',
        planet_id: btn.dataset.buildBranch,
        kind: btn.dataset.branchKind,
      });
      return;
    }
    if (btn.dataset.divestFirm) {
      sendCmd?.({
        type: 'divest_domestic_firm_equity',
        firm_id: btn.dataset.divestFirm,
        sell_stake_bp: Math.max(500, Math.min(10000, Math.round(num(btn.dataset.sellStake, 2500)))),
      });
      return;
    }
    if (btn.dataset.sellCorpShip) {
      sendCmd?.({
        type: 'sell_corp_ship',
        ship_id: btn.dataset.sellCorpShip,
      });
      return;
    }
    if (btn.dataset.sellRes) {
      const resId = btn.dataset.sellRes;
      const inp = stageEl.querySelector(`[data-sell-qty="${CSS.escape(resId)}"]`);
      const qty = Math.max(1, num(inp?.value, sellQtys.get(resId) ?? 10));
      sellQtys.set(resId, qty);
      sendCmd?.({
        type: 'market_trade',
        market: btn.dataset.market,
        side: 'sell',
        resource_id: resId,
        quantity: qty,
      });
      return;
    }
    if (btn.dataset.setDoctrine) {
      sendCmd?.({ type: 'set_corp_doctrine', doctrine: btn.dataset.setDoctrine });
      return;
    }
    if (btn.dataset.issueBond) {
      sendCmd?.({ type: 'issue_corp_bond', amount: Number(btn.dataset.issueBond) });
      return;
    }
    if (btn.dataset.repayBond) {
      sendCmd?.({ type: 'repay_corp_bond', amount: Number(btn.dataset.repayBond) });
      return;
    }
    if (btn.dataset.kickback) {
      sendCmd?.({ type: 'reply_kickback', demand_id: btn.dataset.kickback, reply: btn.dataset.reply });
      return;
    }
    if (btn.dataset.upgradeConc) {
      sendCmd?.({ type: 'upgrade_concession_infra', concession_id: btn.dataset.upgradeConc });
      return;
    }
    if (btn.dataset.lobbyHouse) {
      sendCmd?.({ type: 'lobby_noble_house', house_id: btn.dataset.lobbyHouse, gift: 150 });
      return;
    }
    if (btn.dataset.cancelTimedOp) {
      const cmd = btn.dataset.cancelTimedOp;
      const jobId = btn.dataset.jobId || '';
      if (cmd === 'cancel_science_probe') return sendCmd?.({ type: cmd, probe_id: jobId });
      if (cmd === 'cancel_imperial_dispatch') return sendCmd?.({ type: cmd, dispatch_id: jobId });
      return sendCmd?.({ type: cmd, job_id: jobId });
    }
    if (btn.dataset.cancelConvoy) {
      sendCmd?.({ type: 'cancel_logistics_convoy', convoy_id: btn.dataset.cancelConvoy });
      return;
    }
    if (btn.dataset.scheduleProbe) {
      const domId = btn.dataset.scheduleProbe;
      const x1 = Math.max(1000, Math.min(10000, Math.round(num(btn.dataset.probeX1, 5000))));
      const x2 = Math.max(0, Math.min(10000, Math.round(num(btn.dataset.probeX2, 5000))));
      const mat = String(btn.dataset.probeMat || 'superalloy');
      const scale = Math.max(2000, Math.min(35000, Math.round(num(btn.dataset.probeScale, 10000))));
      const dayNow = num((lastView || getView?.())?.clock?.day, 0);
      sendCmd?.({
        type: 'schedule_science_probe',
        domain_id: domId,
        intensity_bp: x1,
        tuning_bp: x2,
        material_family: mat,
        scale_bp: scale,
        idempotency_key: `ui_probe_${domId}_${x1}_${x2}_${dayNow}_${Date.now()}`,
      });
      return;
    }
    if (btn.dataset.charterResp) {
      sendCmd?.({ type: 'respond_charter_proposal', accept: btn.dataset.charterResp === 'true' });
      return;
    }
    // --- [prototype-pitch-ai] ---
    if (handlePitchUiClick(btn, stageEl, sendCmd)) {
      return;
    }
    // --- [phase2-space-city] ---
    if (handleSpaceCityUiClick(btn, stageEl, sendCmd, () => renderCurrentTab(true))) {
      return;
    }
    // --- [p3-boarding-cutaway] ---
    if (handleShipCutawayUiClick(btn, stageEl, sendCmd, () => renderCurrentTab(true))) {
      return;
    }
    // --- [vanguard-elite-wargear] ---
    if (handleVanguardUiClick(ev.target, stageEl, sendCmd, () => renderCurrentTab(true))) {
      return;
    }
    // --- [phase2-patent-ecosystem] ---
    if (handlePatentUiClick(btn, stageEl, sendCmd)) {
      return;
    }
    // --- [phase2-voyager-nomads] ---
    if (handleVoyagerUiClick(btn, stageEl, sendCmd)) {
      return;
    }
    // --- [p3-blindbox-century] ---
    if (handleBlindBoxUiClick(btn, stageEl, sendCmd)) {
      return;
    }
    // --- [p5a-swarm-multicorp] ---
    if (handleVoidSwarmUiClick(btn, stageEl, sendCmd, (sysId) => {
      selectedMapSystemId = sysId;
      if (mapMountEl.hidden) {
        subTabs.starmap = 'routes';
        activeTab = 'starmap';
        renderCurrentTab(true);
      } else if (lastView) {
        corpMap?.setSelected(sysId);
        renderMapDossier(normalizeCorpView(lastView));
      }
    })) {
      return;
    }
  });

  // --- [lego-ship-architect] ---
  stageEl.addEventListener('pointerdown', (ev) => {
    legoDesigner.handlePointerDown(ev);
  });
  stageEl.addEventListener('pointerover', (ev) => {
    legoDesigner.handlePointerOver(ev);
  });
  stageEl.addEventListener('pointermove', (ev) => {
    legoDesigner.handlePointerOver(ev);
  });
  stageEl.addEventListener('mousedown', (ev) => {
    legoDesigner.handlePointerDown(ev);
  });
  stageEl.addEventListener('mouseover', (ev) => {
    legoDesigner.handlePointerOver(ev);
  });
  stageEl.addEventListener('keydown', (ev) => {
    legoDesigner.handleKeyDown(ev, stageEl);
  });
  stageEl.addEventListener('dragstart', (ev) => {
    legoDesigner.handleDragStart(ev);
  });
  stageEl.addEventListener('dragover', (ev) => {
    if (ev.target.closest('[data-lego-cell]')) ev.preventDefault();
  });
  stageEl.addEventListener('drop', (ev) => {
    legoDesigner.handleDrop(ev);
  });

  stageEl.addEventListener('submit', (ev) => {
    // --- [lego-ship-architect] ---
    if (legoDesigner.handleSubmit(ev)) return;
    ev.preventDefault();
    const form = ev.target;
    const fd = new FormData(form);

    if (form.dataset.formDemonstrator) {
      sendCmd?.({ type: 'build_demonstrator', blueprint_id: form.dataset.formDemonstrator });
      return;
    }
    // --- [prototype-pitch-ai] ---
    if (handlePitchUiSubmit(form, sendCmd)) {
      return;
    }
    // --- [phase2-space-city] ---
    if (handleSpaceCityUiSubmit(form, sendCmd)) {
      return;
    }
    // --- [p3-boarding-cutaway] ---
    if (handleShipCutawayUiSubmit(form, sendCmd)) {
      return;
    }
    // --- [vanguard-elite-wargear] ---
    if (handleVanguardUiClick(ev.target, stageEl, sendCmd, () => renderCurrentTab(true))) {
      return;
    }
    // --- [phase2-patent-ecosystem] ---
    if (handlePatentUiSubmit(form, sendCmd)) {
      return;
    }
    if (form.dataset.formShowcase) {
      const withdraw = ev.submitter?.value === 'withdraw';
      sendCmd?.({
        type: 'showcase_blueprint', blueprint_id: form.dataset.formShowcase,
        audience: withdraw ? 'withdraw' : String(fd.get('audience')),
        price: withdraw ? 0 : Number(fd.get('price')),
        lead_days: withdraw ? 0 : Number(fd.get('lead_days')),
      });
      return;
    }

    if (form.dataset.formWorkshopLine) {
      const wsId = form.dataset.formWorkshopLine;
      const ctx = normalizeCorpView(lastView || getView?.());
      const ws = ctx.workshops.find((w) => w.id === wsId);
      const lineMode = String(fd.get('line_mode') || wsDraftMode.get(wsId) || ws?.line_mode || 'flexible_job_shop');
      const specProc = String(fd.get('specialized_process') || wsDraftProc.get(wsId) || ws?.specialized_process || 'proc_standard');
      const skus = lineMode === 'dedicated_flow_line'
        ? (wsDraftSkus.get(wsId) ?? (ws?.assigned_component_ids || []))
        : [];
      sendCmd?.({
        type: 'configure_production_line',
        workshop_id: wsId,
        line_mode: lineMode,
        specialized_process: specProc,
        assigned_component_ids: skus,
      });
      wsDraftMode.delete(wsId);
      wsDraftProc.delete(wsId);
      wsDraftSkus.delete(wsId);
      return;
    }
    if (form.dataset.formCloneBp) {
      const srcId = form.dataset.formCloneBp;
      const newName = String(fd.get('new_name') || '').trim();
      if (newName) {
        sendCmd?.({
          type: 'clone_blueprint_block',
          source_blueprint_id: srcId,
          new_name: newName,
          slot_overrides: [],
        });
      }
      cloneTargetBpId = '';
      cloneDraftName = '';
      renderCurrentTab(true);
      return;
    }
    if (form.matches('[data-form-science-budget]')) {
      const pw = [0, 1, 2, 3].map((i) => Math.max(100, Math.round(num(fd.get(`pw_${i}`), 25) * 100)));
      const mw = [0, 1, 2, 3].map((i) => Math.max(100, Math.round(num(fd.get(`mw_${i}`), 25) * 100)));
      sendCmd?.({
        type: 'configure_science_budgets',
        basic_monthly_budget: Math.max(0, num(fd.get('basic_budget'), 120)),
        materials_monthly_budget: Math.max(0, num(fd.get('materials_budget'), 120)),
        physics_weights_bp: pw,
        materials_weights_bp: mw,
      });
      return;
    }
    if (form.matches('[data-form-proto-design]')) {
      const sub = currentProtoSub();
      protoDraft.name = String(fd.get('proto_name') || protoDraft.name).trim() || '新部件原型';
      sendCmd?.({
        type: 'design_component_prototype',
        name: protoDraft.name,
        category: sub.category,
        subtype: sub.subtype,
        material_family: protoDraft.material_family,
        process_id: protoDraft.process_id,
        intensity_bp: protoDraft.intensity_bp,
        tuning_bp: protoDraft.tuning_bp,
      });
      return;
    }
    if (form.matches('[data-form-blueprint]')) {
      bpDraft.name = String(fd.get('name') || bpDraft.name).trim() || '模块化蓝图';
      sendCmd?.({
        type: 'save_blueprint',
        name: bpDraft.name,
        hull_class: bpDraft.hull_class,
        process_id: bpDraft.process_id,
        slots: Array.isArray(bpDraft.slots) && bpDraft.slots.length > 0 ? bpDraft.slots : null,
      });
      return;
    }
    if (form.dataset.formQuote) {
      const bpId = String(fd.get('blueprint_id') || '');
      if (bpId) {
        sendCmd?.({
          type: 'submit_rfq_quote',
          contract_id: form.dataset.formQuote,
          blueprint_id: bpId,
          unit_price: Math.max(50, num(fd.get('unit_price'), 1200)),
        });
      }
      return;
    }
    if (form.dataset.formBid) {
      sendCmd?.({
        type: 'bid_concession',
        auction_id: form.dataset.formBid,
        upfront_bid: Math.max(50, num(fd.get('upfront_bid'), 400)),
        committed_output: Math.max(5, num(fd.get('committed_output'), 60)),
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
      if (pendingAutoPitch) {
        if (Date.now() - pendingAutoPitch.createdAtMs > 12000) {
          pendingAutoPitch = null;
        } else {
          const bps = toList(view?.corp?.blueprints);
          const fresh = bps.filter((b) => b?.id && !pendingAutoPitch.knownBpIds.has(b.id));
          const matched = fresh.find((b) => b.name === pendingAutoPitch.expectedName) || fresh[fresh.length - 1];
          if (matched) {
            const intent = pendingAutoPitch;
            pendingAutoPitch = null;
            sendCmd?.({
              type: 'pitch_blueprint_to_polity',
              blueprint_id: matched.id,
              target_polity_id: intent.targetPolityId,
              ask_prototype_price: intent.askPrototypePrice,
              pitch_kind: intent.pitchKind,
            });
          }
        }
      }
      renderCurrentTab(false);
    },
    setTab,
    getActiveTab: () => activeTab,
    destroy() {
      destroyed = true;
      legoDesigner.destroy?.();
      tutorial.destroy();
      drydockScene?.destroy();
      corpMap?.destroy();
      rootEl.innerHTML = '';
    },
  };
}
