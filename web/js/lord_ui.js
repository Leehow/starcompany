/**
 * StarCompany V2 · Space Lord Imperial Command UI (V2.2 Immersive Redesign)
 * ---------------------------------------------------------------------
 * Genre Aesthetic: CK3 × Victoria 3 × Stellaris Grand Strategy Imperial Court
 * Architecture Invariant:
 *   ALL gameplay, physics, hop-distance, tax-decay, crew-efficiency, depot-stock,
 *   and tariff calculations run strictly in Rust (`sc-core/src/v2/`).
 *   This module is a pure declarative imperial presentation layer & command dispatcher.
 *
 * Exports:
 *   createLordUi(rootEl, { sendCmd, getView, onOpenOtherRole })
 *     -> { render(view, clock), setTab(tabId), getActiveTab(), destroy() }
 */

import { createGalaxyV2Map } from './galaxy_v2_map.js';
import { createLordTutorialOverlay } from './lord_tutorial.js';
import { morphHtml, resetMorphCache } from './dom_morph.js';
import {
  LORD_ART,
  doomDialSvg,
  empireBannerSvg,
  govModeLabel,
  imperialCornerFiligreeSvg,
  planetClassLabel,
  planetOrbSvg,
  portraitMedallionSvg,
  resLabel,
  starClassLabel,
  warshipHullSvg,
} from './lord_art.js';

const LORD_TABS = [
  { id: 'map', label: '星图疆域', title: '御前星图与疆域总览', icon: 'map' },
  { id: 'planets', label: '星球种田', title: '硬核星球开发、单星独立税制与封臣/总督AI', icon: 'planets' },
  { id: 'court', label: '宫廷封臣', title: '贵族世袭封臣与流官审计', icon: 'court' },
  { id: 'treasury', label: '财政海关', title: '帝国默认税制与10种商品精细独立关税', icon: 'treasury' },
  { id: 'warroom', label: '军务战区', title: '兵员守恒、舰队护屏配员与实时战报', icon: 'warroom' },
  { id: 'charter', label: '宪章招标', title: '帝国宪章、战舰招标与托管裁决', icon: 'charter' },
  { id: 'diplomacy', label: '列强外交', title: '同构列强外交与共同国运监视', icon: 'diplomacy' },
];

const POLL_TIERS = [
  { id: 'very_low', label: '极低', rate: '6%', happy: '+8%' },
  { id: 'low', label: '低', rate: '10%', happy: '+3%' },
  { id: 'medium', label: '中', rate: '15%', happy: '0%' },
  { id: 'high', label: '高', rate: '22%', happy: '-6%' },
  { id: 'very_high', label: '极高', rate: '30%', happy: '-14%' },
];

const TARIFF_POLICIES = [
  { id: 'encourage', label: '鼓励', imp: '-10%', exp: '-5%' },
  { id: 'balanced', label: '均衡', imp: '+10%', exp: '+10%' },
  { id: 'protect', label: '保护', imp: '+30%', exp: '+30%' },
];

const COMMODITY_META = [
  { id: 'minerals', name: '基础矿物', short: '矿物', cat: 'raw', icon: '⛏' },
  { id: 'energy', name: '能源电池', short: '能源', cat: 'raw', icon: '⚡' },
  { id: 'food', name: '战略粮食', short: '粮食', cat: 'raw', icon: '🌾' },
  { id: 'rare_gas', name: '稀有星云气', short: '稀有气', cat: 'raw', icon: '💨' },
  { id: 'alloys', name: '星舰合金', short: '合金', cat: 'industrial', icon: '🔩' },
  { id: 'composites', name: '复合材料', short: '复合', cat: 'industrial', icon: '🧩' },
  { id: 'superconductors', name: '超导元件', short: '超导', cat: 'industrial', icon: '⚛' },
  { id: 'armor_plate', name: '舰用装甲板', short: '装甲', cat: 'industrial', icon: '🛡' },
  { id: 'consumer_goods', name: '民用消费品', short: '消费品', cat: 'consumer', icon: '🛍' },
  { id: 'luxury_goods', name: '贵族奢侈品', short: '奢侈品', cat: 'consumer', icon: '💎' },
];

function resShort(id) {
  return COMMODITY_META.find((c) => c.id === id)?.short || resLabel(id);
}

function fundedByLabel(v) {
  const s = String(v || '');
  if (s === 'crown') return '皇室';
  if (s.startsWith('house_') || s === 'noble_house') return '贵族世家';
  if (s.startsWith('gov_') || s === 'governor') return '总督府';
  return s || '本地';
}

const DISTRICT_ICONS = {
  city: '🏙',
  mining: '⛏',
  energy: '⚡',
  agri: '🌾',
};

const BUILDING_ICONS = {
  alloy_foundry: '🔥',
  consumer_plant: '🛍',
  luxury_atelier: '💎',
  hi_tech_fab: '🔬',
  gas_harvester: '💨',
  admin_spire: '🏛',
  research_academy: '🎓',
  planetary_fortress: '🛡',
};

const DEV_FOCUS_LABELS = {
  balanced: '⚖ 均衡发展',
  extraction: '⛏ 矿能采掘',
  industry: '🔥 军工铸造',
  civic: '🎓 科研民生',
  fortress: '🛡 要塞备战',
};

const HULL_META = {
  corvette: { label: '护卫舰 (Corvette)', cmd: 1, screen: true, cap: false },
  destroyer: { label: '驱逐舰 (Destroyer)', cmd: 2, screen: true, cap: false },
  cruiser: { label: '巡洋舰 (Cruiser)', cmd: 4, screen: false, cap: true },
  battleship: { label: '战列舰 (Battleship)', cmd: 8, screen: false, cap: true },
  mining: { label: '采矿船 (Mining)', cmd: 1, screen: false, cap: false },
  freighter: { label: '货船 (Freighter)', cmd: 1, screen: false, cap: false },
  colony: { label: '殖民船 (Colony)', cmd: 1, screen: false, cap: false },
};

const DOCTRINE_LABELS = {
  battle_line: '战列线决战',
  raider_screen: '游击护屏翼',
  patrol_escort: '航道护航巡逻',
};

function lordDockIconSvg(kind) {
  const paths = {
    map: '<circle cx="12" cy="12" r="2.2"/><circle cx="5" cy="7" r="1.5"/><circle cx="19" cy="8" r="1.5"/><circle cx="17" cy="18" r="1.6"/><circle cx="6" cy="17" r="1.4"/><path d="M6.4 7.8 10.1 10.6M13.9 10.9 17.6 8.8M13.6 13.7 15.9 16.7M10.2 13.4 7.2 16"/>',
    planets: '<circle cx="12" cy="12" r="6.5"/><ellipse cx="12" cy="12" rx="10.5" ry="3.4" transform="rotate(-18 12 12)"/><path d="M9 14v-3h2v3M13 14v-5h2v5"/>',
    court: '<path d="M3 18h18l-1.5-9-4.5 3.5L12 5l-3 7.5L4.5 9 3 18Z"/><path d="M5 21h14"/>',
    treasury: '<path d="M12 3v18"/><path d="M5 7h14"/><path d="m7 7-3 6h6l-3-6Zm10 0-3 6h6l-3-6Z"/><path d="M8 21h8"/>',
    warroom: '<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.4 7.5 9.5 4.4-1.1 7.5-4.9 7.5-9.5V6L12 3Z"/><path d="m9 9 6 6M15 9l-6 6"/>',
    charter: '<path d="M6 3h10a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"/><path d="M8 8h8M8 12h8M8 16h4"/><circle cx="15.5" cy="16.5" r="2"/>',
    diplomacy: '<circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18"/>',
  };
  return `<svg viewBox="0 0 24 24" width="21" height="21" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.map}</svg>`;
}

/** Custom inline SVG heraldic crest per Noble House */
function heraldicShieldSvg(house, size = 40) {
  const color = house?.crest_color || '#7c3aed';
  const seed = String(house?.id || house?.name || 'house');
  let h = 0;
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0;
  const motif = h % 4;
  let charge = '';
  if (motif === 0) {
    charge = '<path d="M24 14 L27 20 L37 18 L31 27 L35 34 L24 30 L13 34 L17 27 L11 18 L21 20 Z" fill="#f6dc9b" stroke="#2c1905" stroke-width="0.9"/>';
  } else if (motif === 1) {
    charge = '<path d="M17 16 h4 v4 h6 v-4 h4 v9 l-2 2 v10 h-10 v-10 l-2-2 Z" fill="#f6dc9b" stroke="#2c1905" stroke-width="0.9"/><circle cx="24" cy="28" r="2.3" fill="#2c1905"/>';
  } else if (motif === 2) {
    charge = '<polygon points="24,13 27,21 35,21 29,26 31,34 24,29 17,34 19,26 13,21 21,21" fill="#f6dc9b" stroke="#2c1905" stroke-width="0.9"/>';
  } else {
    charge = '<path d="M15 15 L33 35 M33 15 L15 35" stroke="#f6dc9b" stroke-width="3" stroke-linecap="round"/><polygon points="24,15 31,25 24,35 17,25" fill="rgba(246,220,155,0.28)" stroke="#f6dc9b" stroke-width="1.4"/>';
  }
  return `<svg class="v2-heraldry-shield" style="width:${size}px;height:${Math.round(size * 1.12)}px" viewBox="0 0 48 54" aria-hidden="true">
    <defs>
      <linearGradient id="hs_${h % 9973}_${size}" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0%" stop-color="${escapeHtml(color)}" stop-opacity="0.95"/>
        <stop offset="100%" stop-color="#140c1f" stop-opacity="0.98"/>
      </linearGradient>
    </defs>
    <path d="M6 6 H42 V27 C42 39 33 47 24 51 C15 47 6 39 6 27 Z" fill="url(#hs_${h % 9973}_${size})" stroke="#d4a84f" stroke-width="2.4"/>
    <path d="M10 10 H38 V26 C38 36 31 43 24 46.5 C17 43 10 36 10 26 Z" fill="none" stroke="rgba(246,220,155,0.42)" stroke-width="1"/>
    ${charge}
  </svg>`;
}

/**
 * Full-bleed atmospheric Imperial Chamber Stage (Visual-First, Zero Text Walls).
 * Concept art shines prominently; rules/formulas tuck inside an optional `ⓘ` toggle.
 */
function imperialChamberStageHtml({ tabId, art, kicker, title, note = '', kpisHtml = '', bottomHtml = '', noteOpen = false }) {
  return `
    <div class="v2-chamber-stage" data-morph-key="stage-${escapeHtml(tabId)}" style="background-image:url('${escapeHtml(art)}');background-size:cover;background-position:center 35%">
      <img class="v2-chamber-art" src="${escapeHtml(art)}" alt="${escapeHtml(title)}" decoding="sync">
      <div class="v2-chamber-scrim"></div>
      ${imperialCornerFiligreeSvg()}
      <div class="v2-chamber-top">
        <div class="v2-chamber-title-block">
          <div class="v2-chamber-kicker">${escapeHtml(kicker)}</div>
          <h2>${escapeHtml(title)}</h2>
        </div>
        <div class="v2-chamber-kpis">
          ${kpisHtml}
          ${note ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-toggle-help="${escapeHtml(tabId)}" title="展开/收起制度说明">${noteOpen ? '✕ 收起说明' : 'ⓘ 制度'}</button>` : ''}
        </div>
      </div>
      ${note && noteOpen ? `<div class="v2-chamber-note">${escapeHtml(note)}</div>` : ''}
      ${bottomHtml ? `<div class="v2-chamber-bottom">${bottomHtml}</div>` : ''}
    </div>
  `;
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
    for (const v of x) {
      if (v && v[idKey] != null) m.set(String(v[idKey]), v);
    }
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

function parseStage(stage) {
  if (!stage) return { kind: 'unexplored', label: '未勘探', monthsLeft: 0 };
  if (typeof stage === 'string') {
    const labels = {
      unexplored: '未勘探',
      claimed: '已宣称 · 待殖民',
      operational: '已建城运作',
    };
    return { kind: stage, label: labels[stage] || stage, monthsLeft: 0 };
  }
  if (stage.colony) {
    const ml = num(stage.colony.months_left, 0);
    return { kind: 'colony', label: `殖民建设中 (剩 ${ml} 月)`, monthsLeft: ml };
  }
  return { kind: 'unknown', label: JSON.stringify(stage), monthsLeft: 0 };
}

function parseGov(recOrGov) {
  if (!recOrGov) return { mode: 'direct_rule', label: '中央直辖' };
  const mode =
    typeof recOrGov === 'string'
      ? recOrGov
      : recOrGov.mode || recOrGov.governance?.mode || (typeof recOrGov.governance === 'string' ? recOrGov.governance : 'direct_rule');
  return { mode, label: govModeLabel(mode), raw: recOrGov };
}

function parseStance(houseOrStance) {
  const stance = houseOrStance?.stance_label ?? houseOrStance?.stance ?? houseOrStance;
  const deadline = houseOrStance?.ultimatum_deadline_month ?? stance?.ultimatum?.deadline_month ?? null;
  if (!stance) return { key: 'loyal', label: '忠诚效命', cls: 'v2-pill-good' };
  if (typeof stance === 'string') {
    if (stance === 'loyal') return { key: 'loyal', label: '忠诚效命', cls: 'v2-pill-good' };
    if (stance === 'restive') return { key: 'restive', label: '骚动抗税', cls: 'v2-pill-warn' };
    if (stance === 'defiant') return { key: 'defiant', label: '公然抗命', cls: 'v2-pill-danger' };
    if (stance === 'revolting') return { key: 'revolting', label: '武装叛乱', cls: 'v2-wax-seal' };
    if (stance === 'ultimatum') {
      return {
        key: 'ultimatum',
        label: deadline != null ? `最后通牒 (限第${deadline}月)` : '最后通牒',
        cls: 'v2-wax-seal',
      };
    }
  }
  if (typeof stance === 'object' && stance.ultimatum) {
    return {
      key: 'ultimatum',
      label: `最后通牒 (限第${stance.ultimatum.deadline_month}月)`,
      cls: 'v2-wax-seal',
    };
  }
  return { key: String(stance), label: String(stance), cls: 'v2-pill' };
}

function parseDiplomacy(st) {
  if (!st || st === 'peace') return { key: 'peace', label: '和平邦交', cls: 'v2-pill', warScoreBp: 0 };
  if (st === 'trade_pact') return { key: 'trade_pact', label: '通商协定', cls: 'v2-pill-good', warScoreBp: 0 };
  if (typeof st === 'object' && st.truce) {
    return { key: 'truce', label: `停战条约 (至第${st.truce.until_month}月)`, cls: 'v2-pill-cyan', warScoreBp: 0 };
  }
  if (typeof st === 'object' && st.war) {
    return {
      key: 'war',
      label: `全面交战 (战分 ${fmtBp(st.war.war_score_bp)})`,
      cls: 'v2-wax-seal',
      warScoreBp: num(st.war.war_score_bp, 0),
    };
  }
  return { key: String(st), label: String(st), cls: 'v2-pill', warScoreBp: 0 };
}

function normalizeLordView(view) {
  const galaxy = view?.galaxy || {};
  const systemsMap = toMap(galaxy.systems || view?.systems, 'id');
  const planetsMap = toMap(galaxy.planets || view?.planets, 'id');
  const depositsMap = toMap(galaxy.deposits || view?.deposits, 'id');

  for (const sys of systemsMap.values()) {
    if (Array.isArray(sys.planets)) {
      if (!Array.isArray(sys.planet_ids)) sys.planet_ids = sys.planets.map((p) => p.id);
      for (const p of sys.planets) {
        if (!p?.id) continue;
        const pNorm = { ...p };
        if (Array.isArray(p.deposits) && p.deposits.length > 0 && typeof p.deposits[0] === 'object') {
          pNorm.deposit_ids = p.deposits.map((d) => d.id);
          for (const dep of p.deposits) {
            if (dep?.id) depositsMap.set(String(dep.id), dep);
          }
        } else {
          pNorm.deposit_ids = Array.isArray(p.deposits) ? p.deposits : [];
        }
        planetsMap.set(String(p.id), pNorm);
      }
    }
  }

  const politiesMap = toMap(view?.polities, 'id');
  let myPolityId =
    (view?.seat?.kind === 'lord' ? view.seat.polity_id : null) ||
    view?.player_polity_id ||
    view?.my_polity?.id ||
    view?.polity?.id ||
    null;
  if (!myPolityId) {
    for (const [id, p] of politiesMap.entries()) {
      if (p.is_player_lord) {
        myPolityId = id;
        break;
      }
    }
  }
  const myPolity =
    view?.my_polity ||
    view?.polity ||
    (myPolityId ? politiesMap.get(myPolityId) : null) ||
    toList(politiesMap)[0] ||
    {};

  const gov = view?.governance || {};
  const govPlanetsMap = toMap(gov.planets, 'planet_id');
  const houses = toList(gov.houses).filter((h) => !myPolityId || !h.polity_id || h.polity_id === myPolityId);
  const governors = toList(gov.governors).filter((g) => !myPolityId || !g.polity_id || g.polity_id === myPolityId);
  const candidates = toList(gov.candidates);

  const contracts = view?.contracts || {};
  const tenders = toList(contracts.tenders).filter((t) => !myPolityId || !t.buyer_polity || t.buyer_polity === myPolityId);
  const procurements = toList(contracts.procurements).filter((p) => !myPolityId || !p.buyer_polity || p.buyer_polity === myPolityId);
  const auctions = toList(contracts.auctions).filter((a) => !myPolityId || !a.polity_id || a.polity_id === myPolityId);
  const activeAuctionDepositIds = new Set(auctions.map((a) => a.deposit_id));
  const concessions = toList(contracts.concessions).filter((c) => !myPolityId || !c.polity_id || c.polity_id === myPolityId);

  const military = view?.military || {};
  const shipsMap = toMap(military.ships || view?.ships || view?.assets?.ships, 'id');
  const myFleets = toList(military.fleets || myPolity?.fleets || view?.fleets).filter(
    (f) => !myPolityId || !f.owner_polity || f.owner_polity === myPolityId,
  );
  const popPoolsMap = toMap(military.pop_pools || myPolity?.pop_pools, 'planet_id');

  const fiscal = view?.fiscal || myPolity?.fiscal || {};
  const tariffsByRes = {};
  if (Array.isArray(fiscal.tariffs)) {
    for (const row of fiscal.tariffs) {
      if (row?.resource_id) tariffsByRes[row.resource_id] = row;
    }
  } else if (fiscal.tariffs && typeof fiscal.tariffs === 'object') {
    Object.assign(tariffsByRes, fiscal.tariffs);
  }
  const routingByPlanet = {};
  if (Array.isArray(fiscal.planet_routing)) {
    for (const r of fiscal.planet_routing) {
      if (r?.planet_id) routingByPlanet[r.planet_id] = r;
    }
  } else if (fiscal.planet_routing && typeof fiscal.planet_routing === 'object') {
    Object.assign(routingByPlanet, fiscal.planet_routing);
  }

  // Aggregate Rust-projected Lord strategic depot stocks per commodity (pure grouping, zero physics calc)
  const depotTotals = {};
  for (const line of toList(fiscal.depot_stocks)) {
    depotTotals[line.item_id] = (depotTotals[line.item_id] || 0) + num(line.quantity, 0);
  }

  const markets = view?.markets || {};
  const marketRowsMap = toMap(markets.rows, 'resource_id');
  const charter = view?.charter || {};
  const corpSummary = view?.corp || view?.corp_summary || view?.my_corp || {};
  const treasury = fiscal.treasury ?? myPolity?.treasury ?? view?.treasury ?? 0;

  const day = num(view?.day ?? view?.clock?.day, 0);
  const ownedPlanets = toList(planetsMap).filter((p) => !myPolityId || p.owner_polity === myPolityId);
  const ownedSystems = toList(systemsMap).filter((s) => !myPolityId || s.owner_polity === myPolityId);

  const report = galaxy.report || view?.map_report || (galaxy.map_hash ? {
    map_seed: view?.map_seed,
    intersections: 0,
    gini_bp: 0,
    chokepoint_count: galaxy.chokepoint_count,
  } : null);

  return {
    raw: view || {},
    day,
    myPolityId: myPolityId || myPolity?.id || '',
    myPolity,
    fiscal,
    tariffsByRes,
    routingByPlanet,
    depotTotals,
    treasury: num(treasury, 0),
    surveyCost: num(galaxy.survey_cost, 25),
    claimCost: num(galaxy.claim_cost, 150),
    colonizeCost: num(galaxy.colonize_cost, 350),
    surveyedCount: num(galaxy.surveyed_count, 0),
    totalSystemCount: num(galaxy.system_count, systemsMap.size),
    districtCatalog: Array.isArray(galaxy.district_catalog) ? galaxy.district_catalog : [],
    buildingCatalog: Array.isArray(galaxy.building_catalog) ? galaxy.building_catalog : [],
    directDomainUsed: num(myPolity?.direct_domain_used, 1),
    directDomainLimit: num(myPolity?.direct_domain_limit, 1),
    overDomain: num(myPolity?.over_domain, 0),
    systemsMap,
    planetsMap,
    depositsMap,
    politiesMap,
    ownedPlanets,
    ownedSystems,
    gov,
    govPlanetsMap,
    houses,
    governors,
    candidates,
    charter,
    corpSummary,
    tenders,
    procurements,
    auctions,
    activeAuctionDepositIds,
    concessions,
    shipsMap,
    myFleets,
    popPoolsMap,
    marketRowsMap,
    battles: toList(military.active_battles || view?.battles),
    battleReports: toList(military.recent_reports || view?.battle_reports),
    report,
    rulesCfg: view?.rules_cfg || {},
  };
}

export function createLordUi(rootEl, { sendCmd, getView, onOpenOtherRole } = {}) {
  let activeTab = 'map';
  let selectedSystemId = null;
  let selectedPlanetId = null;
  let tariffCategoryFilter = 'all';
  let mapOverlay = 'polity';
  let showMapResources = true;
  let mapCtrl = null;
  let tutorialOverlay = null;
  let lastView = null;
  let pendingRender = false;
  let destroyed = false;

  // Preserved local UI drafts & collapsible drawer states so live ticks never wipe user edits
  const openGovFormPlanet = new Set();
  const openFoldKeys = new Set();
  const openHelpTabs = new Set();
  const routingDrafts = new Map();
  const crewDrafts = new Map();
  // Human-friendly units in RFQ form (armor/firepower in standard points, converted ×1000 only at submit boundary!)
  const rfqDraft = {
    title: '帝国边疆巡弋护卫舰招标',
    hull_class: 'corvette',
    quantity: 3,
    min_armor: 35,
    min_firepower: 28,
    min_delta_v: 2500,
    max_crew_nominal: 40,
    deadline_days: 120,
    price_cap_per_ship: 2800,
  };
  let charterDraft = null;
  let openAuctionDepositId = null;

  rootEl.innerHTML = `
    <div class="v2-shell">
      <nav class="v2-dock" data-lord-dock aria-label="太空领主主指挥坞"></nav>
      <section class="v2-stage" data-lord-stage></section>
    </div>
  `;

  const dockEl = rootEl.querySelector('[data-lord-dock]');
  const stageEl = rootEl.querySelector('[data-lord-stage]');

  tutorialOverlay = createLordTutorialOverlay(rootEl, {
    sendCmd,
    getActiveTab: () => activeTab,
    setTab(tabId) {
      if (LORD_TABS.some((t) => t.id === tabId)) {
        if (activeTab === 'map' && tabId !== 'map') destroyMap();
        activeTab = tabId;
        renderCurrentTab(true);
      }
    },
    focusSurveyTarget() {
      if (!lastView) return;
      const ctx = normalizeLordView(lastView);
      const target = toList(ctx.systemsMap)
        .filter((s) => s.can_survey)
        .sort((a, b) => num(a.capital_hops, 99) - num(b.capital_hops, 99))[0];
      if (target) {
        selectedSystemId = target.id;
        if (activeTab !== 'map') {
          activeTab = 'map';
          renderCurrentTab(true);
        } else {
          mapCtrl?.focusSystem(target.id);
          renderMapDrawer(ctx);
        }
        tutorialOverlay?.render(lastView);
      }
    },
    focusColonizeTarget() {
      if (!lastView) return;
      const ctx = normalizeLordView(lastView);
      const target = toList(ctx.systemsMap)
        .filter((s) => (s.visibility === 'visible' || s.visibility === 'surveyed') && s.uncolonized_habitable_count > 0 && (!s.owner_polity || s.owner_polity === ctx.myPolityId))
        .sort((a, b) => {
          const ownA = a.owner_polity === ctx.myPolityId ? 0 : 1;
          const ownB = b.owner_polity === ctx.myPolityId ? 0 : 1;
          return ownA - ownB || num(a.capital_hops, 99) - num(b.capital_hops, 99);
        })[0];
      if (target) {
        selectedSystemId = target.id;
        if (activeTab !== 'map') {
          activeTab = 'map';
          renderCurrentTab(true);
        } else {
          mapCtrl?.focusSystem(target.id);
          renderMapDrawer(ctx);
        }
        tutorialOverlay?.render(lastView);
      } else {
        // No habitable world surveyed yet -> automatically focus next unsurveyed frontier star!
        const nextSurvey = toList(ctx.systemsMap)
          .filter((s) => s.can_survey)
          .sort((a, b) => num(a.capital_hops, 99) - num(b.capital_hops, 99))[0];
        if (nextSurvey) {
          selectedSystemId = nextSurvey.id;
          if (activeTab !== 'map') {
            activeTab = 'map';
            renderCurrentTab(true);
          } else {
            mapCtrl?.focusSystem(nextSurvey.id);
            renderMapDrawer(ctx);
          }
          tutorialOverlay?.render(lastView);
        }
      }
    },
  });

  function isUserEditing() {
    const ae = document.activeElement;
    if (!ae || !stageEl.contains(ae)) return false;
    const tag = ae.tagName;
    return tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';
  }

  function renderDock(ctx) {
    const crisisHouses = ctx.houses.filter((h) => {
      const k = parseStance(h).key;
      return k === 'ultimatum' || k === 'revolting' || k === 'defiant';
    }).length;
    const openTenders = ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted').length;
    const receivershipFlag = ctx.corpSummary?.receivership_active || ctx.raw?.corp_receivership_active ? 1 : 0;
    const activeBattles = ctx.battles.length;

    const badges = {
      planets: ctx.overDomain > 0 ? ctx.overDomain : 0,
      court: crisisHouses + (ctx.overDomain > 0 ? ctx.overDomain : 0),
      warroom: activeBattles,
      charter: openTenders + receivershipFlag + (ctx.charter?.pending_proposal?.proposer?.kind === 'corp' ? 1 : 0),
    };

    morphHtml(dockEl, LORD_TABS.map((t) => `
      <button type="button" class="v2-dock-btn ${activeTab === t.id ? 'is-active' : ''}" data-tab="${t.id}" title="${escapeHtml(t.title)}">
        ${lordDockIconSvg(t.icon)}
        <span>${t.label}</span>
        ${badges[t.id] > 0 ? `<span class="v2-dock-badge">${badges[t.id]}</span>` : ''}
      </button>
    `).join(''));
  }

  function destroyMap() {
    if (mapCtrl) {
      mapCtrl.destroy();
      mapCtrl = null;
      resetMorphCache(stageEl);
    }
  }

  // ==================== TAB 1: IMPERIAL STAR MAP & CARTOGRAPHY DOSSIER ====================
  function renderMapTab(ctx, forceRebuild = false) {
    let drawerEl = stageEl.querySelector('[data-lord-map-drawer]');
    if (!mapCtrl || forceRebuild || !drawerEl) {
      destroyMap();
      resetMorphCache(stageEl);
      stageEl.innerHTML = `
        <div class="v2-map-layout">
          <div class="v2-map-stage">
            <div class="v2-map-toolbar">
              <div class="v2-seg" data-map-overlays>
                <button type="button" data-overlay="polity" class="${mapOverlay === 'polity' ? 'is-active' : ''}">👑 势力疆域</button>
                <button type="button" data-overlay="governance" class="${mapOverlay === 'governance' ? 'is-active' : ''}">⚜ 治理体制</button>
                <button type="button" data-overlay="distance" class="${mapOverlay === 'distance' ? 'is-active' : ''}">🧭 跳数税衰</button>
                <button type="button" data-overlay="war" class="${mapOverlay === 'war' ? 'is-active' : ''}">⚔ 战区封锁</button>
              </div>
              <div class="v2-row">
                <span class="v2-pill v2-pill-cyan v2-mono" data-survey-counter>🔭 已探明 ${ctx.surveyedCount}/${ctx.totalSystemCount}</span>
                <button type="button" class="v2-btn v2-btn-sm ${showMapResources ? 'v2-btn-primary' : ''}" data-map-action="toggle-res" title="在星图上显示/隐藏已探明星系的矿脉资源">💎 资源</button>
                <button type="button" class="v2-btn v2-btn-sm" data-map-action="zoom-in">＋</button>
                <button type="button" class="v2-btn v2-btn-sm" data-map-action="zoom-out">－</button>
                <button type="button" class="v2-btn v2-btn-sm" data-map-action="fit">全图适配</button>
              </div>
            </div>
            <canvas class="v2-map-canvas" data-lord-map-canvas></canvas>
            <div class="v2-map-legend" data-lord-map-legend></div>
          </div>
          <aside class="v2-map-drawer" data-lord-map-drawer></aside>
        </div>
      `;
      const canvas = stageEl.querySelector('[data-lord-map-canvas]');
      mapCtrl = createGalaxyV2Map(canvas, {
        role: 'lord',
        onSelectSystem(sys) {
          selectedSystemId = sys?.id || null;
          if (lastView) {
            renderMapDrawer(normalizeLordView(lastView));
            tutorialOverlay?.render(lastView);
          }
        },
      });
      mapCtrl.setOverlay(mapOverlay);
      drawerEl = stageEl.querySelector('[data-lord-map-drawer]');
    }

    if (!selectedSystemId && ctx.myPolity?.capital_system_id) {
      selectedSystemId = ctx.myPolity.capital_system_id;
    } else if (!selectedSystemId && ctx.systemsMap.size > 0) {
      selectedSystemId = ctx.systemsMap.keys().next().value;
    }

    mapCtrl.setOverlay(mapOverlay);
    mapCtrl.setShowResources(showMapResources);
    mapCtrl.setSelected(selectedSystemId);
    mapCtrl.update(ctx.raw);
    const cntEl = stageEl.querySelector('[data-survey-counter]');
    if (cntEl) cntEl.textContent = `🔭 已探明 ${ctx.surveyedCount}/${ctx.totalSystemCount}`;
    renderMapLegend(ctx);
    renderMapDrawer(ctx);
  }

  function renderMapLegend(ctx) {
    const el = stageEl.querySelector('[data-lord-map-legend]');
    if (!el) return;
    const rep = ctx.report;
    const repStr = rep
      ? `<span class="v2-mono">种子:${escapeHtml(rep.map_seed)} · 交叉:${rep.intersections ?? 0}</span>`
      : '';
    const legends = {
      polity: '<span>★ 首都</span><span style="color:#93c5fd">? 待勘探迷雾</span><span style="color:#34d399">● 可殖民宜居</span><span style="color:#fbbf24">矿</span>/<span style="color:#38bdf8">能</span>/<span style="color:#34d399">粮</span> 探明资源',
      governance: '<span style="color:#d4a84f">■ 中央直辖</span><span style="color:#a855f7">■ 世袭贵族</span><span style="color:#38bdf8">■ 流官总督</span><span style="color:#f59e0b">■ 官缺</span><span style="color:#ef4444">■ 叛乱</span>',
      distance: '<span style="color:#f4d382">首都 100%</span><span style="color:#f59e0b">d1 45%</span><span style="color:#fb923c">d2 22%</span><span style="color:#ef4444">d3 10% / d≥4 5%</span><span style="color:#fca5a5">超直辖再−20%/星</span>',
      war: '<span style="color:#fbbf24">◆ 战略咽喉</span><span style="color:#c084fc">◌ 富矿争夺带</span><span style="color:#ef4444">--- 交战前线 / 封锁</span><span>▲ 舰队与航线</span>',
    };
    morphHtml(el, `${legends[mapOverlay] || ''} ${repStr ? `<span style="opacity:.4">|</span> ${repStr}` : ''}`);
  }

  function renderMapDrawer(ctx) {
    const drawerEl = stageEl.querySelector('[data-lord-map-drawer]');
    if (!drawerEl) return;
    const sys = selectedSystemId ? ctx.systemsMap.get(selectedSystemId) : null;
    if (!sys || sys.visibility === 'unexplored') {
      morphHtml(drawerEl, `<div class="v2-card"><div class="v2-card-title">御前星图档案 · 深空迷雾</div><div class="v2-empty">点击左侧星图中已探明的星系，或点击母星旁带「?」的边缘星系发射深空勘探探测器，逐步揭开星海迷雾！</div></div>`);
      return;
    }

    const isSensorUnknown = sys.visibility === 'sensor';
    const owner = sys.owner_polity ? ctx.politiesMap.get(sys.owner_polity) : null;
    const isMine = sys.owner_polity === ctx.myPolityId;
    const isNeutral = !sys.owner_polity;
    const hop = sys.capital_hops;
    const effPct = sys.direct_rule_eff_bp != null ? Math.round(sys.direct_rule_eff_bp / 100) : null;
    const planets = (sys.planet_ids || []).map((pid) => ctx.planetsMap.get(pid)).filter(Boolean);
    const sysFleets = ctx.myFleets.filter((f) => f.system_id === sys.id);
    const foreignPolity = !isMine && sys.owner_polity ? owner : null;
    const dipState = foreignPolity
      ? parseDiplomacy(foreignPolity.diplomacy_with_player ?? ctx.myPolity?.diplomacy?.[foreignPolity.id])
      : null;
    const resSummary = Array.isArray(sys.resource_summary) ? sys.resource_summary : [];

    morphHtml(drawerEl, `
      <div class="v2-card" style="overflow:hidden">
        <div class="v2-dossier-art" style="background-image:url('${LORD_ART.cartography}');background-size:cover;background-position:center">
          <img src="${LORD_ART.cartography}" alt="帝国星图浑天仪" decoding="sync">
          <div class="v2-dossier-art-scrim"></div>
          <div class="v2-dossier-art-content">
            <div>
              <div style="font-size:10px;letter-spacing:.14em;color:#edcb83;font-family:var(--v2-mono)">${isSensorUnknown ? 'FRONTIER SENSOR CONTACT · UNSURVEYED' : 'IMPERIAL ASTROLABE DOSSIER'}</div>
              <strong class="v2-serif" style="font-size:18px;color:#f6e3b4">${isSensorUnknown ? '🔭 ' : '✦ '}${escapeHtml(sys.name || sys.id)}</strong>
            </div>
            <span class="v2-pill ${isSensorUnknown ? 'v2-pill-cyan' : isMine ? 'v2-pill-gold' : isNeutral ? 'v2-pill' : 'v2-pill-danger'}">${isSensorUnknown ? '待深空勘探' : isMine ? '皇家领土' : isNeutral ? '无主星域' : escapeHtml(owner?.name || sys.owner_polity)}</span>
          </div>
        </div>

        <div class="v2-stat-grid" style="margin-bottom:10px">
          <div class="v2-stat-box"><span>恒星光谱</span><strong>${escapeHtml(starClassLabel(sys.star_class))}</strong></div>
          <div class="v2-stat-box"><span>首都航道距</span><strong>${hop != null ? `${hop} 跳` : '未连通'}</strong></div>
          <div class="v2-stat-box"><span>直辖征税效率</span><strong class="v2-gold">${effPct != null ? `${effPct}%` : '--'}</strong></div>
          <div class="v2-stat-box"><span>星堡防御</span><strong>${isSensorUnknown ? '未知' : isNeutral ? '未建前哨' : `${Math.round(num(sys.starbase_hp) / 1000)}/${Math.round(num(sys.starbase_max_hp) / 1000)}`}</strong></div>
        </div>

        ${resSummary.length > 0 ? `
          <div style="margin-bottom:10px;padding:8px 10px;border-radius:8px;background:rgba(212,168,79,0.08);border:1px solid rgba(212,168,79,0.28)">
            <div style="font-size:11px;color:#edcb83;margin-bottom:5px;font-weight:700">💎 已探明恒星系资源总览</div>
            <div class="v2-row" style="gap:5px">
              ${resSummary.map((r) => `<span class="v2-pill v2-pill-gold v2-mono">${escapeHtml(resLabel(r.resource_id))} ${fmt(r.total_capacity, 0)}/月</span>`).join('')}
              ${sys.uncolonized_habitable_count > 0 ? `<span class="v2-pill v2-pill-good">🌍 可殖民宜居星 ×${sys.uncolonized_habitable_count}</span>` : ''}
            </div>
          </div>
        ` : ''}

        <div class="v2-row" style="margin-bottom:10px">
          ${sys.is_chokepoint ? '<span class="v2-pill v2-pill-gold">◆ 战略咽喉</span>' : ''}
          ${sys.is_contested_frontier ? '<span class="v2-pill v2-pill-purple">✦ 富矿争夺带</span>' : ''}
          ${sys.blockaded_days > 0 ? `<span class="v2-wax-seal">⛔ 封锁 ${sys.blockaded_days} 日</span>` : ''}
          ${sys.occupied_by ? `<span class="v2-wax-seal">⚔ 被 ${escapeHtml(ctx.politiesMap.get(sys.occupied_by)?.name || sys.occupied_by)} 占领</span>` : ''}
        </div>

        <div class="v2-col" style="gap:8px;padding-top:8px;border-top:1px solid var(--v2-border)">
          ${sys.can_survey ? `<button type="button" class="v2-btn v2-btn-primary" data-cmd="survey_system" data-sys="${escapeHtml(sys.id)}">🔭 发射深空勘探探测器 (耗资 ${fmt(ctx.surveyCost)} 信用)</button>` : ''}
          ${!isSensorUnknown && isNeutral ? `<button type="button" class="v2-btn v2-btn-primary" data-cmd="claim_system" data-sys="${escapeHtml(sys.id)}">⚜ 宣称星系主权 (耗资 ${fmt(ctx.claimCost)} 信用)</button>` : ''}
          ${ctx.myFleets.length > 0 ? `
            <div class="v2-row">
              <select class="v2-select" style="flex:1" data-dispatch-fleet>
                ${ctx.myFleets.map((f) => `<option value="${escapeHtml(f.id)}">${escapeHtml(f.name)} (${f.ship_ids?.length || 0}舰 · ${escapeHtml(ctx.systemsMap.get(f.system_id)?.name || f.system_id)})</option>`).join('')}
              </select>
              <button type="button" class="v2-btn v2-btn-sm" data-action="dispatch-fleet" data-dest="${escapeHtml(sys.id)}">${isSensorUnknown ? '派舰探索' : '调遣进驻'}</button>
            </div>
          ` : ''}
          ${foreignPolity ? `
            <div class="v2-between" style="padding:8px 10px;border-radius:7px;background:rgba(152,44,50,0.16);border:1px solid rgba(237,203,131,0.34)">
              <div>
                <div style="font-size:12px;font-weight:700">${escapeHtml(foreignPolity.name)}</div>
                <span class="${dipState.cls}" style="margin-top:3px">${dipState.label}</span>
              </div>
              <div class="v2-row">
                ${dipState.key !== 'war' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-diplomacy="declare_war" data-target="${escapeHtml(foreignPolity.id)}">⚔ 宣战</button>` : `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-diplomacy="offer_peace" data-target="${escapeHtml(foreignPolity.id)}">🕊 议和</button>`}
                ${dipState.key === 'peace' ? `<button type="button" class="v2-btn v2-btn-sm" data-diplomacy="trade_pact" data-target="${escapeHtml(foreignPolity.id)}">🤝 通商</button>` : ''}
              </div>
            </div>
          ` : ''}
        </div>
      </div>

      <div class="v2-card">
        <div class="v2-card-title"><span>行星天体与矿脉档案</span><span class="v2-mono v2-muted">${isSensorUnknown ? '迷雾遮蔽' : `${planets.length} 颗`}</span></div>
        ${isSensorUnknown ? '<div class="v2-empty">该星系尚处星际迷雾之中。请点击上方「发射深空勘探探测器」或派遣舰队进驻，即可探明行星宜居度与战略矿脉！</div>' : planets.length === 0 ? '<div class="v2-empty">本星系为深空航标，无行星天体。</div>' : planets.map((p) => {
          const stg = parseStage(p.stage);
          const govRec = ctx.govPlanetsMap.get(p.id);
          const govInfo = govRec ? parseGov(govRec) : (p.governance_mode && p.governance_mode !== 'none' ? parseGov(p.governance_mode) : null);
          const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);
          const canColonize = isMine && p.habitable && stg.kind === 'claimed';
          return `
            <div style="padding:10px;border-radius:8px;background:rgba(11,9,16,0.58);border:1px solid rgba(212,168,79,0.24);margin-bottom:9px">
              <div class="v2-planet-row-head">
                ${planetOrbSvg(p.planet_class, p.id, 38)}
                <div style="flex:1;min-width:0">
                  <div class="v2-between">
                    <strong>${escapeHtml(p.name || p.id)}</strong>
                    <span class="v2-pill ${stg.kind === 'operational' ? 'v2-pill-good' : stg.kind === 'colony' ? 'v2-pill-warn' : 'v2-pill-gold'}">${stg.label}</span>
                  </div>
                  <div class="v2-row v2-muted" style="font-size:11.5px;margin-top:3px">
                    <span>${escapeHtml(planetClassLabel(p.planet_class))}</span>
                    <span>· ${p.habitable ? '宜居' : '非宜居'}</span>
                    <span>· 人口 <b class="v2-mono" style="color:var(--v2-ink)">${fmt(num(p.population) * 10)}</b></span>
                    ${govInfo ? `<span>· ${escapeHtml(govInfo.label)}</span>` : ''}
                  </div>
                </div>
              </div>
              ${stg.kind === 'operational' ? `
                <div class="v2-row" style="font-size:11px;margin-top:7px;flex-wrap:wrap">
                  <span class="v2-pill v2-pill-gold">区划 ${num(p.used_districts)}/${num(p.max_districts, 12)}</span>
                  <span class="v2-pill v2-pill-good">GDP ${fmt(p.economy?.monthly_gdp, 0)}/月</span>
                  <span class="v2-pill">稳定 ${fmtBp(p.stability_bp)}</span>
                  <span class="v2-pill ${num(p.crime_bp) > 2500 ? 'v2-pill-danger' : ''}">犯罪 ${fmtBp(p.crime_bp)}</span>
                </div>
                ${isMine ? `
                  <div class="v2-row" style="margin-top:7px;gap:6px">
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" style="flex:1" data-inspect-planet="${escapeHtml(p.id)}">🏛 星球种田 / 单星税制</button>
                    ${p.id !== ctx.myPolity?.capital_planet_id && (!govInfo || govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy') ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-jump-enfeoff="${escapeHtml(p.id)}">👑 分封 / 派官</button>` : ''}
                  </div>
                ` : ''}
              ` : ''}
              ${canColonize ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" style="margin-top:8px;width:100%" data-cmd="colonize_planet" data-planet="${escapeHtml(p.id)}">🏛 派遣殖民团建城 (耗资 ${fmt(ctx.colonizeCost)} · 12月完工)</button>` : ''}
              ${deps.length ? `
                <div class="v2-col" style="margin-top:8px;gap:5px">
                  ${deps.map((d) => {
                    const isAuctioning = ctx.activeAuctionDepositIds.has(d.id);
                    return `
                      <div class="v2-between" style="font-size:11.5px;padding:5px 8px;border-radius:6px;background:rgba(212,168,79,0.07)">
                        <span>⛏ <b>${escapeHtml(resLabel(d.resource_id))}</b> · 品位 <b class="v2-gold">${(num(d.richness_bp, 10000) / 10000).toFixed(2)}x</b> · 产能 ${fmt(d.base_capacity)}/月</span>
                        ${d.concession_id ? '<span class="v2-pill v2-pill-cyan">公司特许开采中</span>' : isAuctioning ? '<span class="v2-pill v2-pill-warn">特许竞标中</span>' : `<span class="v2-muted">${isMine ? '国家/封地开发' : isNeutral ? '未开发' : '他国领地'}</span>`}
                      </div>
                    `;
                  }).join('')}
                </div>
              ` : ''}
            </div>
          `;
        }).join('')}
      </div>

      ${sysFleets.length ? `
        <div class="v2-card">
          <div class="v2-card-title"><span>驻泊皇家舰队</span><span class="v2-mono">${sysFleets.length} 支</span></div>
          ${sysFleets.map((f) => `<div class="v2-between" style="font-size:12px;padding:5px 0"><strong>⚜ ${escapeHtml(f.name)}</strong><span class="v2-mono">${f.ship_ids?.length || 0} 艘 · ${DOCTRINE_LABELS[f.doctrine] || f.doctrine}</span></div>`).join('')}
        </div>
      ` : ''}
    `);
  }

  // ==================== TAB 1B: HARDCORE PLANETARY FARMING ("种田") & PER-PLANET TAX ====================
  function renderPlanetsTab(ctx) {
    const sorted = [...ctx.ownedPlanets].sort((a, b) => {
      const capA = a.id === ctx.myPolity?.capital_planet_id ? 0 : 1;
      const capB = b.id === ctx.myPolity?.capital_planet_id ? 0 : 1;
      const opA = parseStage(a.stage).kind === 'operational' ? 0 : 1;
      const opB = parseStage(b.stage).kind === 'operational' ? 0 : 1;
      return capA - capB || opA - opB || num(b.population) - num(a.population);
    });
    if (!selectedPlanetId || !sorted.some((p) => p.id === selectedPlanetId)) {
      selectedPlanetId = sorted[0]?.id || null;
    }
    const p = sorted.find((x) => x.id === selectedPlanetId) || sorted[0];
    if (!p) {
      morphHtml(stageEl, '<div class="v2-card"><div class="v2-empty">暂无已掌控的行星。</div></div>');
      return;
    }

    const sys = ctx.systemsMap.get(p.system_id);
    const stg = parseStage(p.stage);
    const isOp = stg.kind === 'operational';
    const isCapital = p.id === ctx.myPolity?.capital_planet_id;
    const govRec = ctx.govPlanetsMap.get(p.id);
    const govInfo = parseGov(govRec || p.governance_mode);
    const isDirect = govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy';
    const isFief = govInfo.mode === 'feudal_fief';
    const isGov = govInfo.mode === 'appointed_gov';
    const houseObj = isFief ? ctx.houses.find((h) => h.planet_id === p.id) : null;
    const govObj = isGov ? ctx.governors.find((g) => g.planet_id === p.id) : null;

    const econ = p.economy || {};
    const districts = p.districts || {};
    const buildings = Array.isArray(p.buildings) ? p.buildings : [];
    const queue = Array.isArray(p.queue) ? p.queue : [];
    const maxBld = num(p.max_building_slots, 2);
    const taxCfg = p.tax || { use_empire_default: true, poll_tax_tier: 'medium', industry_tax_bp: 1500, consumption_tax_goods: [] };
    const planetCons = new Set(Array.isArray(taxCfg.consumption_tax_goods) ? taxCfg.consumption_tax_goods : []);
    const effPollTier = p.effective_poll_tier || taxCfg.poll_tax_tier || 'medium';
    const effIndPct = Math.round(num(p.effective_industry_bp ?? taxCfg.industry_tax_bp, 1500) / 100);
    const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);
    const prodEntries = Object.entries(econ.production || {});
    const consEntries = Object.entries(econ.consumption || {});
    const allFlowGoods = Array.from(new Set([...prodEntries.map(([k]) => k), ...consEntries.map(([k]) => k)]));
    const showOverAlert = isOp && isDirect && !isCapital;
    const expandedDelegate = openGovFormPlanet.has(p.id);

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-planets">
        ${imperialChamberStageHtml({
          tabId: 'planets',
          art: LORD_ART.throne,
          kicker: 'PLANETARY STEWARDSHIP · DISTRICTS, INDUSTRY & LOCAL TAXATION',
          title: `🏛 星球种田 · ${p.name}`,
          note: '扩建四大基础区划与八大专精工厂形成真实投入产出链；非首都直辖税效暴跌且超出直辖上限会触发重罚，应及时分封世袭贵族（长远深耕）或委派流官总督（短期高收防贪腐）。',
          noteOpen: openHelpTabs.has('planets'),
          kpisHtml: `
            <span class="v2-pill ${ctx.overDomain > 0 ? 'v2-wax-seal' : 'v2-pill-gold'}">👑 直辖 ${ctx.directDomainUsed}/${ctx.directDomainLimit}${ctx.overDomain > 0 ? ' · 超限重罚!' : ''}</span>
            <span class="v2-pill v2-pill-good">📈 GDP ${fmt(econ.monthly_gdp, 0)}/月</span>
            <span class="v2-pill v2-pill-cyan">👥 ${fmt(num(p.population) * 10)} / 住 ${fmt(econ.housing_cap, 0)}</span>
            <span class="v2-pill">⚙ 就业 ${fmtBp(econ.employment_bp ?? 10000)}</span>
          `,
          bottomHtml: `
            <div class="v2-planet-strip">
              ${sorted.map((pl) => {
                const plGov = parseGov(ctx.govPlanetsMap.get(pl.id) || pl.governance_mode);
                const plOp = parseStage(pl.stage).kind === 'operational';
                const plCap = pl.id === ctx.myPolity?.capital_planet_id;
                const badgeCls = !plOp ? 'v2-pill-warn' : plCap ? 'v2-pill-gold' : plGov.mode === 'direct_rule' ? 'v2-wax-seal' : plGov.mode === 'feudal_fief' ? 'v2-pill-purple' : 'v2-pill-cyan';
                const badgeTxt = !plOp ? '建城中' : plCap ? '👑 首都' : plGov.mode === 'direct_rule' ? `⚠ 直辖 ${Math.round(num(pl.direct_rule_eff_bp, 4500) / 100)}%` : plGov.label;
                return `
                  <button type="button" class="v2-planet-tab-card ${pl.id === p.id ? 'is-active' : ''}" data-select-planet="${escapeHtml(pl.id)}">
                    ${planetOrbSvg(pl.planet_class, pl.id, 34)}
                    <div style="flex:1;min-width:0">
                      <div class="v2-between" style="gap:4px">
                        <strong style="font-size:12.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(pl.name)}</strong>
                        ${pl.queue?.length ? '<span title="施工中">🏗</span>' : ''}
                      </div>
                      <div class="v2-row" style="gap:5px;margin-top:3px">
                        <span class="${badgeCls}" style="font-size:10px;padding:1px 6px">${badgeTxt}</span>
                        <span class="v2-mono v2-muted" style="font-size:10.5px">${fmt(pl.economy?.monthly_gdp, 0)}</span>
                      </div>
                    </div>
                  </button>
                `;
              }).join('')}
            </div>
          `,
        })}

        ${showOverAlert ? `
          <div class="v2-domain-alert">
            <div>
              <strong style="color:#fecaca;font-size:14px">⚠ 「${escapeHtml(p.name)}」处于低效非首都直辖：征税效率仅 <span class="v2-mono">${Math.round(num(p.direct_rule_eff_bp, 4500) / 100)}%</span>，行政耗费约 <span class="v2-mono">${fmt(p.direct_rule_admin_est, 0)}</span>/月！</strong>
              <div class="v2-muted" style="font-size:12px;margin-top:2px">分封世袭贵族可享 90% 税效并由贵族 AI 长期种田发展；委派流官总督可获当代高忠诚与短期高额解缴。</div>
            </div>
            <button type="button" class="v2-btn v2-btn-primary" data-toggle-gov-form="${escapeHtml(p.id)}">${expandedDelegate ? '收起分封诏书' : '👑 立即分封贵族 / 委派总督'}</button>
          </div>
          ${expandedDelegate ? `
            <div class="v2-grid-2">
              <form class="v2-card v2-col" data-form-enfeoff="${escapeHtml(p.id)}" style="border-color:rgba(168,85,247,0.45)">
                <strong style="color:#d8b4fe">🛡 册封世袭贵族（90% 税效 · 贵族 AI 自主长远种田）</strong>
                <div class="v2-row">
                  <input class="v2-input" name="house_name" value="${escapeHtml(p.name)}氏族" style="flex:1" required>
                  <input class="v2-input v2-mono" name="due_pct" type="number" min="15" max="60" value="35" style="width:66px" title="上贡(%)">
                  <input class="v2-input v2-mono" name="seed_grant" type="number" min="0" max="10000" value="500" style="width:76px" title="启动金">
                  <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">颁布分封诏书</button>
                </div>
              </form>
              <form class="v2-card v2-col" data-form-appoint="${escapeHtml(p.id)}" style="border-color:rgba(56,189,248,0.45)">
                <strong style="color:#7dd3fc">📜 委派流官总督（当代高忠 · 须防贪墨停建）</strong>
                <div class="v2-row">
                  <select class="v2-select" name="candidate_id" style="flex:1" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
                    ${ctx.candidates.length === 0 ? '<option value="">候选池暂空</option>' : ctx.candidates.map((c) => `<option value="${escapeHtml(c.id)}">${escapeHtml(c.name)} · 能力${fmtBp(c.ability_bp)} · 「${escapeHtml(c.trait_hint)}」</option>`).join('')}
                  </select>
                  <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${ctx.candidates.length === 0 ? 'disabled' : ''}>钦点赴任</button>
                </div>
              </form>
            </div>
          ` : ''}
        ` : ''}

        ${(isFief || isGov) ? `
          <div class="v2-card" style="padding:12px 15px;border-color:${isFief ? 'rgba(168,85,247,0.45)' : 'rgba(56,189,248,0.45)'}">
            <div class="v2-between" style="flex-wrap:wrap;gap:10px">
              <div class="v2-row" style="gap:10px">
                ${isFief && houseObj ? portraitMedallionSvg({ id: houseObj.id, kind: 'noble', color: houseObj.crest_color, size: 48 }) : ''}
                ${isGov && govObj ? portraitMedallionSvg({ id: govObj.id, kind: 'governor', size: 48 }) : ''}
                <div>
                  <strong class="v2-serif" style="font-size:15px;color:${isFief ? '#e9d5ff' : '#7dd3fc'}">
                    ${isFief ? `🛡 世袭封地 · ${escapeHtml(houseObj?.name || '贵族领地')}` : `📜 流官辖区 · 总督 ${escapeHtml(govObj?.name || '')}`}
                  </strong>
                  <div style="font-size:12px;color:#f6e3b4;margin-top:3px">${escapeHtml(p.last_ai_note || (isFief ? '🏰 贵族 AI 自主规划封地建设与民税' : '📜 总督 AI 自主执行辖区征税与营建'))}</div>
                </div>
              </div>
              <div class="v2-row" style="gap:7px">
                <select class="v2-select" data-planet-focus="${escapeHtml(p.id)}" title="下达星球发展导向诏令">
                  ${Object.entries(DEV_FOCUS_LABELS).map(([k, lbl]) => `<option value="${k}" ${p.focus === k ? 'selected' : ''}>导向：${lbl}</option>`).join('')}
                </select>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-invest-planet="${escapeHtml(p.id)}" data-amount="300">💰 拨款注资 (300)</button>
              </div>
            </div>
          </div>
        ` : ''}

        ${!isOp ? `
          <div class="v2-card"><div class="v2-empty">🚧 「${escapeHtml(p.name)}」尚在 ${escapeHtml(stg.label)}，完工投产后即可扩建区划、修建工厂与分封治理。</div></div>
        ` : `
          <!-- 4 Core Planetary Districts -->
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title">
              <span>🏗 基础区划地块 (${num(p.used_districts)} / ${num(p.max_districts, 12)})</span>
              <div class="v2-row" style="gap:6px;font-size:11.5px">
                <span class="v2-pill ${num(econ.net_food) < 0 ? 'v2-pill-danger' : 'v2-pill-good'}">🌾 粮 ${num(econ.net_food) >= 0 ? '+' : ''}${fmt(econ.net_food, 0)}</span>
                <span class="v2-pill ${num(econ.net_energy) < 0 ? 'v2-pill-danger' : 'v2-pill-cyan'}">⚡ 能 ${num(econ.net_energy) >= 0 ? '+' : ''}${fmt(econ.net_energy, 0)}</span>
                <span class="v2-pill ${num(econ.net_consumer) < 0 ? 'v2-pill-danger' : ''}">🛍 消 ${num(econ.net_consumer) >= 0 ? '+' : ''}${fmt(econ.net_consumer, 0)}</span>
                ${(econ.shortage_tags || []).map((t) => `<span class="v2-wax-seal">⚠ ${escapeHtml(t)}</span>`).join('')}
              </div>
            </div>
            <div class="v2-district-grid">
              ${ctx.districtCatalog.map((ds) => {
                const cnt = num(districts[ds.kind], 0);
                const pips = Array.from({ length: Math.min(cnt, 10) }, () => '<span class="v2-district-pip"></span>').join('');
                const canBuild = !isFief && num(p.used_districts) < num(p.max_districts, 12) && queue.length < 3;
                return `
                  <div class="v2-district-tile">
                    <div class="v2-between">
                      <strong style="font-size:14px">${DISTRICT_ICONS[ds.kind] || '🏗'} ${escapeHtml(ds.name)}</strong>
                      <span class="v2-mono v2-gold" style="font-size:17px;font-weight:800">×${cnt}</span>
                    </div>
                    <div class="v2-district-pips">${pips || '<span class="v2-muted" style="font-size:11px">未开发</span>'}</div>
                    <div class="v2-muted" style="font-size:11px">
                      ${ds.primary_output_res ? `产出 +${ds.primary_output_units} ${escapeHtml(resLabel(ds.primary_output_res))}` : `住房 +${fmt(ds.housing_persons)} · 增建筑槽`}
                      · 岗 ${ds.jobs_persons}
                    </div>
                    <div class="v2-between" style="margin-top:auto;padding-top:6px;border-top:1px solid rgba(212,168,79,0.16)">
                      <span class="v2-mono v2-muted" style="font-size:11px">💰 ${ds.cost_trade} · ${ds.build_months}月</span>
                      ${isFief ? '<span class="v2-pill" style="font-size:10px">封臣自主</span>' : `
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-build-district="${escapeHtml(ds.kind)}" data-planet="${escapeHtml(p.id)}" ${canBuild ? '' : 'disabled'}>＋ 扩建</button>
                      `}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

          <!-- Specialized Industrial & Civic Buildings -->
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title">
              <span>🏭 专精工业与行政建筑槽 (${num(p.used_building_slots)} / ${maxBld} · 扩建城市穹顶解锁更多)</span>
              ${queue.length > 0 ? `<span class="v2-pill v2-pill-warn">🏗 施工队列 ${queue.length}/3</span>` : ''}
            </div>

            ${queue.length > 0 ? `
              <div class="v2-row" style="gap:8px;flex-wrap:wrap">
                ${queue.map((j) => {
                  const lbl = j.target?.district
                    ? (ctx.districtCatalog.find((d) => d.kind === j.target.district)?.name || j.target.district)
                    : (ctx.buildingCatalog.find((b) => b.kind === j.target?.building)?.name || j.target?.building);
                  return `<span class="v2-pill v2-pill-warn">🏗 建设中：<b>${escapeHtml(lbl)}</b> · 剩 ${j.months_left}/${j.total_months} 月（${escapeHtml(fundedByLabel(j.funded_by))}）</span>`;
                }).join('')}
              </div>
            ` : ''}

            <div class="v2-bldg-grid">
              ${buildings.map((bk) => {
                const bs = ctx.buildingCatalog.find((x) => x.kind === bk) || { name: bk, inputs: [], outputs: [] };
                const inStr = (bs.inputs || []).map(([r, q]) => `${resShort(r)}-${q}`).join(' ');
                const outStr = (bs.outputs || []).map(([r, q]) => `${resShort(r)}+${q}`).join(' ');
                return `
                  <div class="v2-bldg-slot">
                    <div class="v2-between">
                      <strong style="font-size:12.5px;color:#f6e3b4">${BUILDING_ICONS[bk] || '🏭'} ${escapeHtml(bs.name)}</strong>
                      ${!isFief ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:1px 5px" data-demolish-bldg="${escapeHtml(bk)}" data-planet="${escapeHtml(p.id)}" title="拆除">✕</button>` : ''}
                    </div>
                    <div class="v2-mono" style="font-size:10.5px;color:#94a3b8">${inStr || '低耗能'}</div>
                    <div class="v2-mono" style="font-size:11px;color:#6ee7b7">${outStr || (bk === 'admin_spire' ? '+1直辖/+8%税效' : bk === 'research_academy' ? '+1.2%基建/月' : '+40%征兵/-6%犯罪')}</div>
                  </div>
                `;
              }).join('')}
              ${Array.from({ length: Math.max(0, maxBld - buildings.length) }, () => `<div class="v2-bldg-slot is-empty"><span class="v2-muted" style="font-size:11px">＋ 空建筑槽</span></div>`).join('')}
            </div>

            ${!isFief ? `
              <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                ${ctx.buildingCatalog.map((bs) => {
                  const canBld = num(p.used_building_slots) < maxBld && queue.length < 3;
                  const outHint = (bs.outputs || []).map(([r, q]) => `${resShort(r)}+${q}`).join('/');
                  return `
                    <button type="button" class="v2-btn v2-btn-sm" data-build-building="${escapeHtml(bs.kind)}" data-planet="${escapeHtml(p.id)}" ${canBld ? '' : 'disabled'} title="${escapeHtml(bs.name)} · 造价 ${bs.cost_trade} · 工期 ${bs.build_months}月">
                      ${BUILDING_ICONS[bs.kind] || '🏭'} ${escapeHtml(bs.name)} <span class="v2-mono v2-gold">${bs.cost_trade}</span>${outHint ? ` <small class="v2-good">${escapeHtml(outHint)}</small>` : ''}
                    </button>
                  `;
                }).join('')}
              </div>
            ` : ''}
          </div>

          <!-- Per-Planet Independent Tax Control -->
          <div class="v2-card" style="padding:13px 15px">
            <div class="v2-between" style="margin-bottom:10px;flex-wrap:wrap;gap:8px">
              <div class="v2-row" style="gap:8px">
                <strong class="v2-serif" style="color:#f6e3b4">⚖ 单星独立税制 · ${escapeHtml(p.name)}</strong>
                <span class="v2-pill v2-pill-gold">${isFief ? '封臣自主定税' : taxCfg.use_empire_default ? '沿用帝国默认' : '独立定制税率'}</span>
                <span class="v2-pill ${num(econ.pop_growth_delta) >= 0 ? 'v2-pill-good' : 'v2-pill-danger'}">人口月增 ${num(econ.pop_growth_delta) >= 0 ? '+' : ''}${num(econ.pop_growth_delta) * 10}</span>
              </div>
              ${!isFief ? `
                <button type="button" class="v2-btn v2-btn-sm ${taxCfg.use_empire_default ? '' : 'v2-btn-primary'}"
                  data-planet-tax-mode="${escapeHtml(p.id)}"
                  data-use-default="${taxCfg.use_empire_default ? 'false' : 'true'}"
                  data-poll="${escapeHtml(effPollTier)}"
                  data-ind="${num(p.effective_industry_bp ?? taxCfg.industry_tax_bp, 1500)}">
                  ${taxCfg.use_empire_default ? '⚙ 切换为本星独立税制' : '↩ 恢复沿用帝国默认'}
                </button>
              ` : ''}
            </div>

            <div class="v2-row" style="gap:8px;flex-wrap:wrap;align-items:center">
              <div class="v2-seg">
                ${POLL_TIERS.map((t) => `
                  <button type="button" class="${effPollTier === t.id ? 'is-active' : ''}"
                    ${isFief ? 'disabled' : ''}
                    data-planet-tax-poll="${escapeHtml(p.id)}"
                    data-tier="${t.id}"
                    data-ind="${num(p.effective_industry_bp ?? taxCfg.industry_tax_bp, 1500)}">
                    ${t.label} ${t.rate}
                  </button>
                `).join('')}
              </div>

              <div class="v2-row" style="gap:6px;margin-left:6px">
                <span class="v2-muted" style="font-size:12px">工业增值税：</span>
                <button type="button" class="v2-btn v2-btn-sm" ${isFief || effIndPct <= 5 ? 'disabled' : ''} data-planet-tax-ind="${escapeHtml(p.id)}" data-poll="${escapeHtml(effPollTier)}" data-ind="${Math.max(500, (effIndPct - 5) * 100)}">−5%</button>
                <strong class="v2-mono v2-gold" style="min-width:42px;text-align:center">${effIndPct}%</strong>
                <button type="button" class="v2-btn v2-btn-sm" ${isFief || effIndPct >= 35 ? 'disabled' : ''} data-planet-tax-ind="${escapeHtml(p.id)}" data-poll="${escapeHtml(effPollTier)}" data-ind="${Math.min(3500, (effIndPct + 5) * 100)}">＋5%</button>
              </div>

              ${!isFief ? `
                <div class="v2-row" style="gap:5px;margin-left:auto">
                  ${[
                    { id: 'consumer_goods', lbl: '消费品税' },
                    { id: 'food', lbl: '粮税' },
                    { id: 'luxury_goods', lbl: '奢侈税' },
                  ].map((cg) => {
                    const on = planetCons.has(cg.id);
                    return `<button type="button" class="v2-btn v2-btn-sm ${on ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-cons="${escapeHtml(p.id)}" data-good="${cg.id}" data-poll="${escapeHtml(effPollTier)}" data-ind="${num(p.effective_industry_bp ?? taxCfg.industry_tax_bp, 1500)}">${on ? '✓ ' : ''}${cg.lbl}</button>`;
                  }).join('')}
                </div>
              ` : ''}
            </div>
          </div>

          <!-- Collapsible: Local Input/Output Ledger + Optional Secondary Mining Concessions -->
          <details class="v2-fold" data-fold-key="planet_io_detail" ${openFoldKeys.has('planet_io_detail') ? 'open' : ''}>
            <summary>
              <div class="v2-row"><strong>📊 本星月度产销明细 &amp; 矿脉特许租约（可选交垄断公司采矿）</strong><span class="v2-pill">${allFlowGoods.length} 项物资 · ${deps.length} 处矿脉</span></div>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body">
              <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                ${allFlowGoods.map((g) => {
                  const pr = num(econ.production?.[g], 0);
                  const co = num(econ.consumption?.[g], 0);
                  const net = pr - co;
                  return `<span class="v2-pill ${net >= 0 ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">${escapeHtml(resLabel(g))} 产${fmt(pr, 0)} / 耗${fmt(co, 0)} (${net >= 0 ? '+' : ''}${fmt(net, 0)})</span>`;
                }).join('')}
              </div>
              ${deps.length ? `
                <div class="v2-col" style="gap:5px;padding-top:8px;border-top:1px solid var(--v2-border)">
                  <div class="v2-muted" style="font-size:11.5px">可选矿脉特许开采租约（将单个矿脉发包给特许垄断公司开采，领主收取首付与矿税，非星球分封）：</div>
                  ${deps.map((dep) => {
                    const isAuctioning = ctx.activeAuctionDepositIds.has(dep.id);
                    return `
                      <div class="v2-between" style="font-size:12px;padding:5px 8px;border-radius:6px;background:rgba(212,168,79,0.06)">
                        <span>⛏ <b>${escapeHtml(resLabel(dep.resource_id))}</b> · 品位 ${(num(dep.richness_bp, 10000) / 10000).toFixed(2)}x · 储量 ${fmt(dep.remaining_reserve)}</span>
                        ${dep.concession_id ? '<span class="v2-pill v2-pill-cyan">已特许开采</span>' : isAuctioning ? '<span class="v2-pill v2-pill-warn">竞标中</span>' : `<button type="button" class="v2-btn v2-btn-sm" data-quick-auction="${escapeHtml(dep.id)}">发包采矿租约</button>`}
                      </div>
                    `;
                  }).join('')}
                </div>
              ` : ''}
            </div>
          </details>
        `}
      </div>
    `);
  }

  // ==================== TAB 2: CK3 IMPERIAL COURT & VASSAL GALLERY (VISUAL-FIRST) ====================
  function renderCourtTab(ctx) {
    const tenureMonths = (num(ctx.gov.lord_tenure_ema_milli, 24000) / 1000).toFixed(1);
    const olsonRisk = Number(tenureMonths) < 12;
    const tyrannyBp = num(ctx.gov.tyranny_bp, 0);

    const sortedPlanets = [...ctx.ownedPlanets].sort((a, b) => {
      const ha = ctx.govPlanetsMap.get(a.id)?.effective_hops ?? ctx.systemsMap.get(a.system_id)?.capital_hops ?? 99;
      const hb = ctx.govPlanetsMap.get(b.id)?.effective_hops ?? ctx.systemsMap.get(b.system_id)?.capital_hops ?? 99;
      return ha - hb;
    });

    const delegatablePlanets = sortedPlanets.filter((p) => {
      const isCapital = p.id === ctx.myPolity?.capital_planet_id;
      const stg = parseStage(p.stage);
      const govInfo = parseGov(ctx.govPlanetsMap.get(p.id) || p.governance_mode);
      return !isCapital && stg.kind === 'operational' && (govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy');
    });
    const capitalPlanet = sortedPlanets.find((p) => p.id === ctx.myPolity?.capital_planet_id) || sortedPlanets[0];

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-court">
        ${imperialChamberStageHtml({
          tabId: 'court',
          art: LORD_ART.court,
          kicker: 'IMPERIAL COURT · FEUDAL VASSALS & CENSORATE',
          title: '⚜ 帝国宫廷 · 封臣议事厅',
          note: '近畿直辖集权，2–4 跳边疆宜分封世袭贵族长远耕耘（换代忠诚 0.78× 衰减），远疆委派流官总督或发包矿权，谨防频繁罢官引发贪腐。',
          noteOpen: openHelpTabs.has('court'),
          kpisHtml: `
            <span class="v2-pill ${ctx.overDomain > 0 ? 'v2-wax-seal' : 'v2-pill-gold'}">👑 直辖 ${ctx.directDomainUsed}/${ctx.directDomainLimit}${ctx.overDomain > 0 ? ' · 超限!' : ''}</span>
            <span class="v2-pill ${olsonRisk ? 'v2-pill-danger' : 'v2-pill-gold'}">⏳ 任期视界 ${tenureMonths}月</span>
            <span class="${tyrannyBp > 0 ? 'v2-wax-seal' : 'v2-pill v2-pill-good'}">⚖ 暴政 ${fmtBp(tyrannyBp)}</span>
            <span class="v2-pill">👑 封臣 ${ctx.houses.length} · 📜 总督 ${ctx.governors.length}</span>
          `,
          bottomHtml: `
            <div class="v2-stage-strip">
              <div class="v2-stage-glass v2-between">
                <div class="v2-row" style="gap:9px">
                  ${capitalPlanet ? planetOrbSvg(capitalPlanet.planet_class, capitalPlanet.id, 36) : ''}
                  <div>
                    <div class="v2-muted" style="font-size:10.5px">帝国母星直辖</div>
                    <strong class="v2-serif" style="color:#f6e3b4">${escapeHtml(capitalPlanet?.name || '母星')}</strong>
                  </div>
                </div>
                <span class="v2-pill v2-pill-gold">100% 税效</span>
              </div>
              <div class="v2-stage-glass v2-between">
                <div>
                  <div class="v2-muted" style="font-size:10.5px">待分封 / 待派官边疆星</div>
                  <strong class="v2-mono" style="font-size:18px;color:${delegatablePlanets.length ? '#f6e3b4' : '#94a3b8'}">${delegatablePlanets.length} 颗</strong>
                </div>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-jump-tab="map">🗺 拓荒新星</button>
              </div>
              <div class="v2-stage-glass v2-between">
                <div>
                  <div class="v2-muted" style="font-size:10.5px">吏部候选流官</div>
                  <strong class="v2-mono" style="font-size:18px;color:#7dd3fc">${ctx.candidates.length} 名</strong>
                </div>
                <span class="v2-pill v2-pill-cyan">科举举荐</span>
              </div>
            </div>
          `,
        })}

        <!-- Center Visual Choice Deck: Vassal Portraits, Governor Medallions & Delegatable Frontier Planets -->
        <div class="v2-choice-deck">
          ${delegatablePlanets.length > 0 ? `
            <div class="v2-choice-section-title">
              <span>🏛 待赐封 / 派官边疆行省 (${delegatablePlanets.length})</span>
            </div>
            <div class="v2-grid-2">
              ${delegatablePlanets.map((p) => {
                const sys = ctx.systemsMap.get(p.system_id);
                const rec = ctx.govPlanetsMap.get(p.id);
                const d = rec?.effective_hops ?? sys?.capital_hops ?? 1;
                const effPct = sys?.direct_rule_eff_bp != null ? Math.round(sys.direct_rule_eff_bp / 100) : 100;
                const expanded = openGovFormPlanet.has(p.id);
                return `
                  <div class="v2-house-card">
                    <div class="v2-between">
                      <div class="v2-row" style="gap:11px">
                        ${planetOrbSvg(p.planet_class, p.id, 46)}
                        <div>
                          <strong class="v2-serif" style="font-size:15.5px;color:#f6e3b4">${escapeHtml(p.name)}</strong>
                          <div class="v2-row" style="margin-top:4px;gap:5px">
                            <span class="v2-pill ${d <= 1 ? 'v2-pill-good' : d <= 3 ? 'v2-pill-gold' : 'v2-pill-danger'}">d=${d}</span>
                            <span class="v2-pill">直辖税效 ${effPct}%</span>
                          </div>
                        </div>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-toggle-gov-form="${escapeHtml(p.id)}">${expanded ? '收起' : '👑 封爵 / 派官'}</button>
                    </div>
                    ${expanded ? `
                      <div class="v2-col" style="margin-top:10px;padding-top:10px;border-top:1px solid rgba(212,168,79,0.22);gap:9px">
                        <form class="v2-row" data-form-enfeoff="${escapeHtml(p.id)}">
                          <input class="v2-input" name="house_name" value="${escapeHtml(p.name)}氏族" style="flex:1;min-width:110px" required>
                          <input class="v2-input v2-mono" name="due_pct" type="number" min="15" max="60" step="1" value="35" style="width:62px" title="上贡(%)">
                          <input class="v2-input v2-mono" name="seed_grant" type="number" min="0" max="10000" step="any" value="500" style="width:72px" title="启动金">
                          <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">🛡 册封贵族</button>
                        </form>
                        <form class="v2-row" data-form-appoint="${escapeHtml(p.id)}">
                          <select class="v2-select" name="candidate_id" style="flex:1" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
                            ${ctx.candidates.length === 0 ? '<option value="">候选池暂空</option>' : ctx.candidates.map((c) => `<option value="${escapeHtml(c.id)}">${escapeHtml(c.name)} · ${fmtBp(c.ability_bp)} · ${escapeHtml(c.trait_hint)}</option>`).join('')}
                          </select>
                          <button type="submit" class="v2-btn v2-btn-sm" ${ctx.candidates.length === 0 ? 'disabled' : ''}>📜 委派总督</button>
                        </form>
                      </div>
                    ` : ''}
                  </div>
                `;
              }).join('')}
            </div>
          ` : ''}

          ${(ctx.houses.length > 0 || ctx.governors.length > 0) ? `
            <div class="v2-choice-section-title">
              <span>👑 御前封臣与流官总督肖像 (${ctx.houses.length + ctx.governors.length})</span>
            </div>
            <div class="v2-grid-2">
              ${ctx.houses.map((h) => {
                const stance = parseStance(h);
                const loyPct = Math.max(0, Math.min(100, Math.round(num(h.loyalty_bp, 0) / 100)));
                const danger = stance.key === 'defiant' || stance.key === 'ultimatum' || stance.key === 'revolting';
                const planetName = ctx.planetsMap.get(h.planet_id)?.name || h.planet_id;
                const gen = num(h.generation, 0);
                const pips = Array.from({ length: 5 }, (_, idx) => `<span class="v2-dynasty-pip ${idx < gen ? 'is-past' : idx === gen ? 'is-current' : ''}"></span>`).join('');
                return `
                  <div class="v2-house-card ${danger ? 'is-danger' : ''}">
                    <div class="v2-heraldry-header">
                      ${portraitMedallionSvg({ id: h.id, kind: 'noble', danger, color: h.crest_color, size: 70 })}
                      <div style="flex:1;min-width:0">
                        <div class="v2-between">
                          <strong class="v2-serif" style="font-size:16px;color:#f6e3b4">${escapeHtml(h.name)}</strong>
                          <span class="${stance.cls}">${stance.label}</span>
                        </div>
                        <div class="v2-row" style="font-size:12px;margin-top:4px;gap:8px;color:var(--v2-muted)">
                          <span>${escapeHtml(h.head_name)}</span>
                          <span>· <b class="v2-gold">${escapeHtml(planetName)}</b></span>
                          <span class="v2-dynasty-pips" title="第 ${gen + 1} 代">${pips}</span>
                        </div>
                      </div>
                      ${heraldicShieldSvg(h, 38)}
                    </div>
                    <div>
                      <div class="v2-between" style="font-size:11.5px;margin-bottom:3px">
                        <span class="v2-muted">忠诚度 · 封地 GDP <b class="v2-gold">${fmt(h.fief_gdp, 0)}</b>/月</span>
                        <strong class="v2-mono ${loyPct >= 55 ? 'v2-good' : loyPct >= 35 ? 'v2-warn' : 'v2-danger'}">${loyPct}%</strong>
                      </div>
                      <div class="v2-bar v2-bar-lg"><div class="v2-bar-fill ${loyPct >= 55 ? 'is-good' : loyPct >= 35 ? 'is-warn' : 'is-danger'}" style="width:${loyPct}%"></div></div>
                    </div>
                    ${h.ai_note ? `<div style="font-size:11.5px;color:#e9d5ff;padding:5px 8px;border-radius:6px;background:rgba(168,85,247,0.12)">${escapeHtml(h.ai_note)}</div>` : ''}
                    <div class="v2-between" style="padding-top:6px;border-top:1px solid rgba(212,168,79,0.18)">
                      <div class="v2-row">
                        <input type="number" class="v2-input v2-mono" data-appease-gift="${escapeHtml(h.id)}" value="300" min="10" step="any" style="width:74px" title="赐金">
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-action="appease-house" data-house="${escapeHtml(h.id)}">💰 赐金</button>
                        <button type="button" class="v2-btn v2-btn-sm" data-inspect-planet="${escapeHtml(h.planet_id)}">🏛 巡视</button>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-action="revoke-house" data-house="${escapeHtml(h.id)}">⚔ 削藩</button>
                    </div>
                  </div>
                `;
              }).join('')}

              ${ctx.governors.map((g) => {
                const pName = ctx.planetsMap.get(g.planet_id)?.name || g.planet_id;
                const proven = num(g.proven_illicit, 0);
                const evidencePct = Math.min(100, Math.round((proven / 300) * 100));
                const revealedSkim = g.audited_last_month_skim != null || g.audited_estate_balance != null;
                return `
                  <div class="v2-gov-card">
                    <div class="v2-heraldry-header">
                      ${portraitMedallionSvg({ id: g.id, kind: 'governor', danger: proven >= 150, size: 64 })}
                      <div style="flex:1;min-width:0">
                        <div class="v2-between">
                          <strong class="v2-serif" style="font-size:15.5px;color:#7dd3fc">${escapeHtml(g.name)}</strong>
                          <span class="${proven >= 150 ? 'v2-wax-seal' : 'v2-pill v2-pill-cyan'}">${proven >= 150 ? '⚖ 贪墨铁证' : `能力 ${fmtBp(g.ability_bp)}`}</span>
                        </div>
                        <div class="v2-muted" style="font-size:12px;margin-top:3px">镇守 <b style="color:var(--v2-ink)">${escapeHtml(pName)}</b> · 任期 ${g.appointed_month}–${g.term_end_month}月</div>
                      </div>
                    </div>
                    <div class="v2-bar"><div class="v2-bar-fill ${proven >= 150 ? 'is-danger' : 'is-warn'}" style="width:${evidencePct}%"></div></div>
                    ${g.ai_note ? `<div style="font-size:11.5px;color:#bae6fd;padding:5px 8px;border-radius:6px;background:rgba(56,189,248,0.1)">${escapeHtml(g.ai_note)} · 辖区GDP ${fmt(g.planet_gdp, 0)}</div>` : ''}
                    ${revealedSkim ? `<div style="font-size:11px;color:#fde68a">🔍 审计密报：私产 <b class="v2-mono">${fmt(g.audited_estate_balance, 1)}</b> · 累计截留 <b class="v2-mono">${fmt(g.audited_cumulative_skim, 1)}</b></div>` : ''}
                    <div class="v2-between" style="padding-top:6px;border-top:1px solid rgba(56,189,248,0.18)">
                      <div class="v2-row">
                        <button type="button" class="v2-btn v2-btn-sm" data-action="audit-planet" data-planet="${escapeHtml(g.planet_id)}">🔍 审计 (150)</button>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-action="purge-governor" data-planet="${escapeHtml(g.planet_id)}">⚖ 抄家</button>
                        <button type="button" class="v2-btn v2-btn-sm" data-inspect-planet="${escapeHtml(g.planet_id)}">🏛 巡视</button>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-action="dismiss-governor" data-planet="${escapeHtml(g.planet_id)}">罢免</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          ` : ''}
        </div>

        <!-- Collapsible Drawers: Candidate Pool & Full Planet Distance Ledger -->
        <details class="v2-fold" data-fold-key="court_candidates" ${openFoldKeys.has('court_candidates') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>🏛 吏部流官候选池</strong><span class="v2-pill v2-pill-cyan">${ctx.candidates.length} 名</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-grid-2">
              ${ctx.candidates.map((c) => `
                <div class="v2-between" style="padding:8px 10px;border-radius:8px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
                  <div class="v2-row" style="gap:10px">
                    ${portraitMedallionSvg({ id: c.id, kind: 'candidate', size: 42 })}
                    <div>
                      <strong>${escapeHtml(c.name)}</strong>
                      <span class="v2-pill v2-pill-gold" style="margin-left:6px">${escapeHtml(c.trait_hint || '待察')}</span>
                      <div class="v2-muted" style="font-size:11px;margin-top:2px">能力 <b class="v2-mono">${fmtBp(c.ability_bp)}</b> · 月俸 <b class="v2-mono">${fmt(c.expected_salary, 1)}</b></div>
                    </div>
                  </div>
                </div>
              `).join('')}
            </div>
          </div>
        </details>

        <details class="v2-fold" data-fold-key="court_ledger" ${openFoldKeys.has('court_ledger') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>📋 全疆域行星距离与税衰详表</strong><span class="v2-pill">${sortedPlanets.length} 颗行星</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-table-wrap">
              <table class="v2-table">
                <thead><tr><th>行星</th><th>跳数</th><th>税效</th><th>体制</th><th>毛税/实收/行政</th></tr></thead>
                <tbody>
                  ${sortedPlanets.map((p) => {
                    const sys = ctx.systemsMap.get(p.system_id);
                    const rec = ctx.govPlanetsMap.get(p.id);
                    const d = rec?.effective_hops ?? sys?.capital_hops ?? 0;
                    const effPct = sys?.direct_rule_eff_bp != null ? Math.round(sys.direct_rule_eff_bp / 100) : 100;
                    const govInfo = parseGov(rec || p.governance_mode);
                    const stg = parseStage(p.stage);
                    const isCapital = p.id === ctx.myPolity?.capital_planet_id;
                    return `
                      <tr>
                        <td><div class="v2-row" style="gap:7px">${planetOrbSvg(p.planet_class, p.id, 24)}<strong>${escapeHtml(p.name)}</strong></div></td>
                        <td><span class="v2-pill">d=${d}</span></td>
                        <td class="v2-mono">${effPct}%</td>
                        <td><span class="v2-pill">${isCapital ? '👑 首都' : stg.kind !== 'operational' ? stg.label : govInfo.label}</span></td>
                        <td class="v2-mono">${fmt(rec?.last_tax_gross, 1)} / <b class="v2-good">${fmt(rec?.last_tax_remitted, 1)}</b> / <span class="v2-warn">${fmt(rec?.last_admin_cost, 1)}</span></td>
                      </tr>
                    `;
                  }).join('')}
                </tbody>
              </table>
            </div>
          </div>
        </details>
      </div>
    `);
  }

  // ==================== TAB 3: VICTORIA 3 GRAND EXCHEQUER (VISUAL-FIRST) ====================
  function renderTreasuryTab(ctx) {
    const fiscal = ctx.fiscal || {};
    const curPoll = fiscal.poll_tax_tier || 'medium';
    const consGoods = new Set(Array.isArray(fiscal.consumption_tax_goods) ? fiscal.consumption_tax_goods : []);
    const tariffs = ctx.tariffsByRes || {};
    const bondIssued = num(fiscal.war_bonds_issued ?? ctx.myPolity?.war_bonds_issued, 0);
    const bondCap = num(fiscal.war_bond_cap ?? ctx.myPolity?.war_bond_cap, 10000);
    const bondPct = bondCap > 0 ? Math.min(100, Math.round((bondIssued / bondCap) * 100)) : 0;

    const statePlanets = ctx.ownedPlanets.filter((p) => {
      const rec = ctx.govPlanetsMap.get(p.id);
      return parseGov(rec || p.governance_mode).mode !== 'revolt';
    });

    const depotItems = [
      { id: 'energy', icon: '⚡', name: '能源', ref: 200, color: '#38bdf8' },
      { id: 'food', icon: '🌾', name: '粮食', ref: 200, color: '#34d399' },
      { id: 'alloys', icon: '🔩', name: '合金', ref: 100, color: '#edcb83' },
      { id: 'minerals', icon: '⛏', name: '矿物', ref: 300, color: '#c084fc' },
    ];
    const taxIcons = { very_low: '🕊', low: '🌿', medium: '⚖', high: '👑', very_high: '🔥' };

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-treasury">
        ${imperialChamberStageHtml({
          tabId: 'treasury',
          art: LORD_ART.exchequer,
          kicker: 'GRAND EXCHEQUER · TAXATION & CUSTOMS HOUSE',
          title: '⚖ 皇家财政部与海关总署',
          note: '调节分层税率平衡国库与民心；消费税与进/出口关税矩阵直接影响垄断公司原料成本；官营矿脉可一键挂牌拍卖特许开采权。',
          noteOpen: openHelpTabs.has('treasury'),
          kpisHtml: `
            <span class="v2-pill v2-pill-gold">💰 国库 ${fmt(ctx.treasury, 1)}</span>
            <span class="v2-pill v2-pill-good">税入 +${fmt(fiscal.last_monthly_tax_revenue, 1)}/月</span>
            <span class="v2-pill v2-pill-cyan">关税 ${num(fiscal.last_monthly_tariff_revenue) >= 0 ? '+' : ''}${fmt(fiscal.last_monthly_tariff_revenue, 1)}</span>
          `,
          bottomHtml: `
            <div class="v2-stage-strip">
              ${depotItems.map((it) => {
                const qty = num(ctx.depotTotals[it.id], 0);
                const pct = Math.min(100, Math.round((qty / it.ref) * 100));
                return `
                  <div class="v2-stage-glass">
                    <div class="v2-between" style="font-size:11.5px;margin-bottom:4px">
                      <span>${it.icon} ${it.name}储备</span>
                      <strong class="v2-mono" style="color:${it.color}">${fmt(qty, 0)}</strong>
                    </div>
                    <div class="v2-bar"><div class="v2-bar-fill" style="width:${pct}%;background:${it.color}"></div></div>
                  </div>
                `;
              }).join('')}
            </div>
          `,
        })}

        <!-- Center Visual Player-Choice Deck: Empire Default Tax + 10-Commodity Per-Product Fine Tariff Console -->
        <div class="v2-choice-deck">
          <div class="v2-choice-section-title">
            <span>👑 帝国默认税率（可在「星球种田」为每颗星单独定制税率）</span>
            <button type="button" class="v2-btn v2-btn-sm" data-jump-tab="planets">🏛 单星独立税制 →</button>
          </div>
          <div class="v2-tax-grid">
            ${POLL_TIERS.map((t) => `
              <button type="button" class="v2-tax-tile ${curPoll === t.id ? 'is-active' : ''}" data-set-poll-tax="${t.id}">
                <span class="v2-tax-tile-icon">${taxIcons[t.id] || '⚖'}</span>
                <span class="v2-tax-tile-rate">${t.rate}</span>
                <span class="v2-tax-tile-lbl">${t.label}税率</span>
                <span class="v2-pill ${t.happy.startsWith('+') ? 'v2-pill-good' : t.happy.startsWith('-') ? 'v2-pill-danger' : ''}" style="font-size:10px">民心 ${t.happy}</span>
              </button>
            `).join('')}
          </div>

          <div class="v2-choice-section-title"><span>🍷 帝国消费税印玺 (+10%)</span></div>
          <div class="v2-seal-grid">
            ${[
              { id: 'consumer_goods', icon: '🛍', name: '民用消费品' },
              { id: 'food', icon: '🌾', name: '战略粮食' },
              { id: 'luxury_goods', icon: '💎', name: '贵族奢侈品' },
            ].map((g) => {
              const on = consGoods.has(g.id);
              return `
                <button type="button" class="v2-seal-tile ${on ? 'is-active' : ''}" data-toggle-cons="${g.id}" data-enabled="${on ? 'false' : 'true'}">
                  <div class="v2-row" style="gap:9px">
                    <span style="font-size:20px">${g.icon}</span>
                    <strong>${g.name}</strong>
                  </div>
                  <span class="${on ? 'v2-wax-seal' : 'v2-pill'}">${on ? '✓ 已开征' : '未征收'}</span>
                </button>
              `;
            }).join('')}
          </div>

          <!-- Fine-Grained Per-Commodity Tariff & Embargo Console (All 10 Goods!) -->
          <div class="v2-choice-section-title" style="flex-wrap:wrap;margin-top:4px">
            <span>⚓ 单商品精细海关关税与禁运（10 种全产业链商品）</span>
            <div class="v2-seg">
              ${[
                { id: 'all', lbl: '全部 (10)' },
                { id: 'raw', lbl: '原材料 (4)' },
                { id: 'industrial', lbl: '工业品 (4)' },
                { id: 'consumer', lbl: '民生奢侈 (2)' },
              ].map((cat) => `<button type="button" class="${tariffCategoryFilter === cat.id ? 'is-active' : ''}" data-tariff-cat="${cat.id}">${cat.lbl}</button>`).join('')}
            </div>
          </div>

          <div class="v2-tariff-cards">
            ${COMMODITY_META.filter((c) => tariffCategoryFilter === 'all' || c.cat === tariffCategoryFilter).map((c) => {
              const cfg = tariffs[c.id] || { import_bp: 1000, export_bp: 1000, import_embargo: false, export_embargo: false };
              const impBp = num(cfg.import_bp, 1000);
              const expBp = num(cfg.export_bp, 1000);
              const impEmb = Boolean(cfg.import_embargo);
              const expEmb = Boolean(cfg.export_embargo);
              const mRow = ctx.marketRowsMap.get(c.id);
              const pDom = num(mRow?.domestic_price, 2.0);
              const landed = num(mRow?.corp_landed_import_price, pDom);
              const domNet = num(mRow?.domestic_net, 0);
              return `
                <div class="v2-tariff-card ${impEmb || expEmb ? 'is-embargo' : ''}">
                  <div class="v2-between">
                    <div class="v2-row" style="gap:7px">
                      <span style="font-size:17px">${c.icon}</span>
                      <strong>${c.name}</strong>
                      <span class="v2-pill ${domNet >= 0 ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono" style="font-size:10px">${domNet >= 0 ? `盈余 +${fmt(domNet, 0)}` : `紧缺 ${fmt(domNet, 0)}`}</span>
                    </div>
                    <span class="v2-mono" style="font-size:11px">国内 <b class="v2-good">${fmt(pDom, 2)}</b> · 进口到岸 <b class="${landed > pDom ? 'v2-warn' : 'v2-cyan'}">${impEmb ? '禁运' : fmt(landed, 2)}</b></span>
                  </div>
                  <div class="v2-between" style="font-size:11.5px;gap:6px">
                    <div class="v2-row" style="gap:4px">
                      <span class="v2-muted">进口</span>
                      <button type="button" class="v2-btn v2-btn-sm" ${impBp <= -2000 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${Math.max(-2000, impBp - 1000)}" data-exp="${expBp}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">−</button>
                      <strong class="v2-mono ${impBp < 0 ? 'v2-cyan' : impBp >= 2500 ? 'v2-warn' : 'v2-gold'}" style="min-width:42px;text-align:center">${impBp >= 0 ? '+' : ''}${Math.round(impBp / 100)}%</strong>
                      <button type="button" class="v2-btn v2-btn-sm" ${impBp >= 5000 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${Math.min(5000, impBp + 1000)}" data-exp="${expBp}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">＋</button>
                      <button type="button" class="v2-btn v2-btn-sm ${impEmb ? 'v2-btn-danger' : 'v2-btn-ghost'}" data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${expBp}" data-imp-emb="${!impEmb}" data-exp-emb="${expEmb}" title="禁止公司从国际市场进口此商品">${impEmb ? '🚫禁进' : '禁进'}</button>
                    </div>
                    <div class="v2-row" style="gap:4px">
                      <span class="v2-muted">出口</span>
                      <button type="button" class="v2-btn v2-btn-sm" ${expBp <= -1500 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${Math.max(-1500, expBp - 1000)}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">−</button>
                      <strong class="v2-mono ${expBp < 0 ? 'v2-good' : expBp >= 2500 ? 'v2-warn' : 'v2-gold'}" style="min-width:42px;text-align:center">${expBp >= 0 ? '+' : ''}${Math.round(expBp / 100)}%</strong>
                      <button type="button" class="v2-btn v2-btn-sm" ${expBp >= 5000 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${Math.min(5000, expBp + 1000)}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">＋</button>
                      <button type="button" class="v2-btn v2-btn-sm ${expEmb ? 'v2-btn-danger' : 'v2-btn-ghost'}" data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${expBp}" data-imp-emb="${impEmb}" data-exp-emb="${!expEmb}" title="禁止此商品流向国际市场">${expEmb ? '🚫禁出' : '禁出'}</button>
                    </div>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        </div>

        <!-- Collapsible Secondary Drawers: Optional Mining Concessions, 4-Way Routing & War Bonds -->
        <details class="v2-fold" data-fold-key="treasury_concessions" ${openFoldKeys.has('treasury_concessions') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>⛏ 可选矿脉特许租约（发包公司采矿 · 坐收矿税）</strong><span class="v2-pill">${statePlanets.length} 颗星球</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-grid-2">
              ${statePlanets.map((p) => {
                const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);
                return `
                  <div class="v2-conscript-card" style="flex-direction:column;align-items:stretch;gap:8px">
                    <div class="v2-between">
                      <div class="v2-row" style="gap:9px">
                        ${planetOrbSvg(p.planet_class, p.id, 30)}
                        <strong class="v2-serif" style="color:#f6e3b4">${escapeHtml(p.name)}</strong>
                      </div>
                      <span class="v2-pill">${deps.length} 处矿脉</span>
                    </div>
                    <div class="v2-col" style="gap:5px">
                      ${deps.map((dep) => {
                        const isAuctioning = ctx.activeAuctionDepositIds.has(dep.id);
                        return `
                          <div class="v2-between" style="font-size:12px;padding:4px 8px;border-radius:6px;background:rgba(212,168,79,0.06)">
                            <span>⛏ <b>${escapeHtml(resLabel(dep.resource_id))}</b> · <span class="v2-gold">${(num(dep.richness_bp, 10000) / 10000).toFixed(2)}x</span> · ${fmt(dep.base_capacity)}/月</span>
                            ${dep.concession_id ? '<span class="v2-pill v2-pill-cyan">已特许</span>' : isAuctioning ? '<span class="v2-pill v2-pill-warn">拍卖中</span>' : `<button type="button" class="v2-btn v2-btn-sm" data-quick-auction="${escapeHtml(dep.id)}">发包采矿</button>`}
                          </div>
                        `;
                      }).join('')}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>
        </details>

        <details class="v2-fold" data-fold-key="treasury_routing" ${openFoldKeys.has('treasury_routing') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>📦 官营星球资源四路配流微调</strong><span class="v2-pill">储运 / 内销 / 外销</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-grid-2">
              ${statePlanets.map((p) => {
                const saved = ctx.routingByPlanet[p.id] || {
                  depot_system_id: ctx.myPolity?.capital_system_id || p.system_id,
                  store_depot_bp: 2000,
                  sell_domestic_bp: 6000,
                  export_intl_bp: 2000,
                };
                const draft = routingDrafts.get(p.id) || { ...saved };
                routingDrafts.set(p.id, draft);
                const sPct = Math.round(num(draft.store_depot_bp) / 100);
                const dPct = Math.round(num(draft.sell_domestic_bp) / 100);
                const ePct = Math.max(0, 100 - sPct - dPct);
                return `
                  <div style="padding:11px;border-radius:9px;background:rgba(11,9,16,0.52);border:1px solid rgba(212,168,79,0.24)">
                    <div class="v2-between" style="margin-bottom:7px">
                      <strong>${escapeHtml(p.name)}</strong>
                      <select class="v2-select" data-route-depot="${escapeHtml(p.id)}">
                        ${ctx.ownedSystems.map((s) => `<option value="${escapeHtml(s.id)}" ${draft.depot_system_id === s.id ? 'selected' : ''}>库：${escapeHtml(s.name)}</option>`).join('')}
                      </select>
                    </div>
                    <div class="v2-stacked-bar" style="margin-bottom:7px">
                      <div class="v2-stacked-seg" style="width:${sPct}%;background:#d4a84f"></div>
                      <div class="v2-stacked-seg" style="width:${dPct}%;background:#34d399"></div>
                      <div class="v2-stacked-seg" style="width:${ePct}%;background:#38bdf8"></div>
                    </div>
                    <div class="v2-col" style="gap:5px;font-size:11.5px">
                      <label class="v2-between"><span>储运 ${sPct}%</span><input type="range" class="v2-range" style="width:140px" min="0" max="100" step="5" value="${sPct}" data-route-slider="store" data-planet="${escapeHtml(p.id)}"></label>
                      <label class="v2-between"><span>内销 ${dPct}%</span><input type="range" class="v2-range" style="width:140px" min="0" max="100" step="5" value="${dPct}" data-route-slider="domestic" data-planet="${escapeHtml(p.id)}"></label>
                      <div class="v2-between"><span>外销 ${ePct}%</span><button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-apply-routing="${escapeHtml(p.id)}">应用</button></div>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>
        </details>

        <details class="v2-fold" data-fold-key="treasury_bonds" ${openFoldKeys.has('treasury_bonds') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>💰 战争债券与对公司科研补贴</strong><span class="v2-pill">债券 ${bondPct}% · 补贴 ${fmt(fiscal.rd_monthly_subsidy, 0)}/月</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-between" style="flex-wrap:wrap;gap:10px">
              <form class="v2-row" data-form-war-bond>
                <span class="v2-muted" style="font-size:12px">已发 ${fmt(bondIssued)}/${fmt(bondCap)}</span>
                <input class="v2-input v2-mono" name="amount" type="number" value="1500" min="100" step="any" style="width:88px">
                <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">发行战争债券</button>
              </form>
              <form class="v2-row" data-form-rd-subsidy>
                <span class="v2-muted" style="font-size:12px">科研月补贴</span>
                <input class="v2-input v2-mono" name="amount" type="number" min="0" step="any" value="${Math.round(num(fiscal.rd_monthly_subsidy, 0))}" style="width:88px">
                <button type="submit" class="v2-btn v2-btn-sm">调整补贴</button>
              </form>
            </div>
          </div>
        </details>
      </div>
    `);
  }

  // ==================== TAB 4: IMPERIAL ADMIRALTY WAR ROOM (VISUAL-FIRST) ====================
  function renderWarroomTab(ctx) {
    let totCiv = 0, totTrain = 0, totRes = 0, totDemob = 0, totShip = 0;
    for (const pool of ctx.popPoolsMap.values()) {
      totCiv += num(pool.civilian_persons);
      totTrain += num(pool.training_persons);
      totRes += num(pool.naval_reserve_persons);
      totDemob += num(pool.demob_persons);
      totShip += num(pool.assigned_ship_persons);
    }
    const reservedBp = num(ctx.charter?.reserved_labor_bp, 2000);
    const reservedCorp = Math.floor((totCiv * reservedBp) / 10000);
    const freeCiv = Math.max(0, totCiv - reservedCorp);
    const grandPop = Math.max(1, totCiv + totTrain + totRes + totDemob + totShip);

    const sortedDraftPlanets = [...ctx.ownedPlanets].sort((a, b) => {
      const colA = parseStage(a.stage).kind === 'operational' ? 0 : 1;
      const colB = parseStage(b.stage).kind === 'operational' ? 0 : 1;
      return colA - colB || num(b.population, 0) - num(a.population, 0);
    });

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-warroom">
        ${imperialChamberStageHtml({
          tabId: 'warroom',
          art: LORD_ART.admiralty,
          kicker: 'IMPERIAL ADMIRALTY · FLEET COMMAND & CONSCRIPTION',
          title: '⚔ 枢密军务院 · 皇家舰队',
          note: '征召新兵经 60 日结业入预备役，复员 30 日回流民口；主力舰需 ≥40% 小型舰护屏；单舰实战效能由后端 Rust 实时结算。',
          noteOpen: openHelpTabs.has('warroom'),
          kpisHtml: `
            <span class="v2-pill v2-pill-gold">👥 人口 ${fmt(totCiv + totTrain + totRes + totDemob + totShip)}</span>
            <span class="v2-pill v2-pill-cyan">⚓ 预备役 ${fmt(totRes)}</span>
            <span class="${ctx.battles.length ? 'v2-wax-seal' : 'v2-pill v2-pill-good'}">${ctx.battles.length ? `⚔ 激战中 (${ctx.battles.length})` : '🛡 战线平息'}</span>
          `,
          bottomHtml: `
            <div class="v2-conscript-strip" style="width:100%">
              ${sortedDraftPlanets.map((p) => {
                const stg = parseStage(p.stage);
                const isOp = stg.kind === 'operational';
                const pool = ctx.popPoolsMap.get(p.id) || {};
                const res = num(pool.naval_reserve_persons, 0);
                const maxDraft = num(pool.monthly_draft_cap, 30);
                return `
                  <div class="v2-stage-glass v2-between ${isOp ? '' : 'is-building'}">
                    <div class="v2-row" style="gap:9px">
                      ${planetOrbSvg(p.planet_class, p.id, 34)}
                      <div>
                        <strong style="font-size:13px">${escapeHtml(p.name)}</strong>
                        <div class="v2-mono v2-muted" style="font-size:11px">${isOp ? `预备役 <b class="v2-good">${fmt(res)}</b> · 练兵 ${fmt(pool.training_persons)}` : `🚧 ${escapeHtml(stg.label)}`}</div>
                      </div>
                    </div>
                    <form class="v2-row" data-form-draft="${escapeHtml(p.id)}" data-draft-ready="${isOp ? '1' : '0'}">
                      <input class="v2-input v2-mono" name="persons" type="number" value="${Math.min(120, Math.max(1, maxDraft))}" min="1" max="${Math.max(1, maxDraft)}" step="1" style="width:62px" ${isOp ? '' : 'disabled'}>
                      <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${isOp ? '' : 'disabled'}>${isOp ? '⚔ 征兵' : '建城中'}</button>
                    </form>
                  </div>
                `;
              }).join('')}
            </div>
          `,
        })}

        <!-- Center Visual Fleet Hangar Showcase -->
        <div class="v2-choice-deck">
          ${ctx.myFleets.length === 0 ? '<div class="v2-empty">尚未编成皇家舰队。前往「宪章招标」采购战舰。</div>' : ctx.myFleets.map((f) => {
            const ships = (f.ship_ids || []).map((sid) => ctx.shipsMap.get(sid)).filter(Boolean);
            let smallCmd = 0, capCmd = 0, undercrewedCount = 0;
            for (const sh of ships) {
              const hClass = sh.hull_class || sh.specs?.hull_class;
              const hm = HULL_META[hClass] || HULL_META.corvette;
              if (hm.screen) smallCmd += hm.cmd;
              if (hm.cap) capCmd += hm.cmd;
              if (num(sh.crew_assigned) < num(sh.crew_nominal ?? sh.specs?.crew_nominal, 40)) undercrewedCount++;
            }
            const screenOk = capCmd === 0 || smallCmd * 100 >= capCmd * 40;
            const sysName = ctx.systemsMap.get(f.system_id)?.name || f.system_id;
            return `
              <div class="v2-card" style="padding:14px">
                <div class="v2-between" style="margin-bottom:12px;flex-wrap:wrap;gap:8px">
                  <div class="v2-row" style="gap:8px">
                    <strong class="v2-serif" style="font-size:16.5px;color:#f6e3b4">⚜ ${escapeHtml(f.name)}</strong>
                    <span class="v2-pill">📍 ${escapeHtml(sysName)}${f.travel_days_left > 0 ? ` → ${f.travel_days_left}日` : ''}</span>
                    <span class="v2-pill ${screenOk ? 'v2-pill-good' : 'v2-wax-seal'}">${capCmd === 0 ? '轻型分舰队' : screenOk ? `🛡 护屏 ${smallCmd}/${capCmd}` : `⚠ 护屏不足`}</span>
                  </div>
                  <div class="v2-row" style="gap:6px">
                    ${undercrewedCount > 0 ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-crew-all-fleet="${escapeHtml(f.id)}">⚡ 一键满编</button>` : ''}
                    <select class="v2-select" data-fleet-doctrine="${escapeHtml(f.id)}" data-retreat="${num(f.retreat_threshold_bp, 3500)}">
                      ${Object.entries(DOCTRINE_LABELS).map(([k, lbl]) => `<option value="${k}" ${f.doctrine === k ? 'selected' : ''}>${lbl}</option>`).join('')}
                    </select>
                    <select class="v2-select" data-fleet-dest="${escapeHtml(f.id)}">
                      ${toList(ctx.systemsMap)
                        .filter((s) => s.visibility !== 'unexplored')
                        .map((s) => {
                          const own = s.owner_polity;
                          const pol = own ? ctx.politiesMap.get(own) : null;
                          const isMine = own === ctx.myPolityId;
                          const isSensor = s.visibility === 'sensor';
                          const isWarEnemy = !isMine && own && parseDiplomacy(pol?.diplomacy_with_player ?? ctx.myPolity?.diplomacy?.[own]).key === 'war';
                          const tag = isMine ? '本国' : isWarEnemy ? `⚔敌` : isSensor ? '🔭待探' : pol ? pol.name : '中立';
                          const sortKey = s.id === f.system_id ? 0 : isWarEnemy ? 1 : isSensor ? 2 : isMine ? 3 : 4;
                          return { s, sortKey, hopNum: s.capital_hops ?? 99, label: `${s.name} [${tag}]` };
                        })
                        .sort((a, b) => a.sortKey - b.sortKey || a.hopNum - b.hopNum)
                        .map(({ s, label }) => `<option value="${escapeHtml(s.id)}" ${s.id === f.system_id ? 'selected' : ''}>${escapeHtml(label)}</option>`)
                        .join('')}
                    </select>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-action="move-fleet-inline" data-fleet="${escapeHtml(f.id)}">⚔ 出征</button>
                  </div>
                </div>

                <div class="v2-fleet-hangar-grid">
                  ${ships.map((sh) => {
                    const hClass = sh.hull_class || sh.specs?.hull_class;
                    const nom = Math.max(1, num(sh.crew_nominal ?? sh.specs?.crew_nominal, 40));
                    const minC = Math.max(1, num(sh.crew_min ?? sh.specs?.crew_min, Math.ceil(nom * 0.5)));
                    const serverCrew = num(sh.crew_assigned, nom);
                    const curCrew = crewDrafts.has(sh.id) ? crewDrafts.get(sh.id) : serverCrew;
                    const effBp = sh.crew_efficiency_bp != null ? num(sh.crew_efficiency_bp) : 0;
                    const gPct = Math.round(effBp / 100);
                    const hpPct = Math.round((num(sh.hp_milli) / Math.max(1, num(sh.max_hp_milli ?? sh.specs?.max_hp_milli, 1000))) * 100);
                    const fuelPct = Math.round(num(sh.fuel_ratio_bp, 10000) / 100);
                    const supPct = Math.round(num(sh.supply_ratio_bp, 10000) / 100);
                    const grounded = serverCrew < minC || fuelPct <= 0;
                    return `
                      <div class="v2-ship-visual-card ${grounded ? 'is-grounded' : ''}">
                        <div class="v2-between">
                          ${warshipHullSvg(hClass, 74)}
                          <div style="text-align:right">
                            <span class="v2-pill v2-pill-gold" style="font-size:10px">${escapeHtml(HULL_META[hClass]?.label.split(' ')[0] || hClass)}</span>
                            <div class="v2-mono ${serverCrew < minC ? 'v2-danger' : gPct >= 85 ? 'v2-good' : 'v2-warn'}" style="font-size:12px;margin-top:4px" data-crew-eff="${escapeHtml(sh.id)}">${curCrew !== serverCrew ? '待提交' : `效 ${gPct}%`}</div>
                          </div>
                        </div>
                        <strong style="font-size:13px;color:#f6e3b4">${escapeHtml(sh.name || sh.id)}</strong>
                        <div class="v2-mini-gauges">
                          <div><span class="v2-muted">耐久</span><div class="v2-bar" style="margin-top:2px"><div class="v2-bar-fill is-good" style="width:${hpPct}%"></div></div></div>
                          <div><span class="v2-muted">燃料</span><div class="v2-bar" style="margin-top:2px"><div class="v2-bar-fill" style="width:${fuelPct}%;background:#38bdf8"></div></div></div>
                          <div><span class="v2-muted">补给</span><div class="v2-bar" style="margin-top:2px"><div class="v2-bar-fill is-gold" style="width:${supPct}%"></div></div></div>
                        </div>
                        <div class="v2-row" style="gap:6px;margin-top:2px">
                          <span class="v2-mono v2-muted" style="font-size:11px" data-crew-val="${escapeHtml(sh.id)}">${curCrew}/${nom}</span>
                          <input type="range" class="v2-range" style="flex:1" min="0" max="${nom}" value="${curCrew}" data-crew-slider="${escapeHtml(sh.id)}" data-nom="${nom}">
                          <button type="button" class="v2-btn v2-btn-sm" data-apply-crew="${escapeHtml(sh.id)}">配员</button>
                        </div>
                      </div>
                    `;
                  }).join('')}
                </div>
              </div>
            `;
          }).join('')}
        </div>

        <!-- Collapsible Drawers: Population Conservation Ledger & Battle Chronicle -->
        <details class="v2-fold" data-fold-key="warroom_pop" ${openFoldKeys.has('warroom_pop') ? 'open' : ''}>
          <summary>
            <div class="v2-row" style="flex:1;min-width:220px">
              <strong>👥 人口守恒总账 &amp; 复员明细</strong>
              <div class="v2-stacked-bar" style="flex:1;max-width:280px;height:10px">
                <div class="v2-stacked-seg" style="width:${(freeCiv / grandPop) * 100}%;background:#64748b"></div>
                <div class="v2-stacked-seg" style="width:${(reservedCorp / grandPop) * 100}%;background:#38bdf8"></div>
                <div class="v2-stacked-seg" style="width:${(totTrain / grandPop) * 100}%;background:#f59e0b"></div>
                <div class="v2-stacked-seg" style="width:${(totRes / grandPop) * 100}%;background:#34d399"></div>
                <div class="v2-stacked-seg" style="width:${(totShip / grandPop) * 100}%;background:#d4a84f"></div>
              </div>
            </div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-row" style="font-size:12px">
              <span><b style="color:#94a3b8">■</b> 民口 ${fmt(freeCiv)}</span>
              <span><b style="color:#38bdf8">■</b> 船坞豁免 ${fmt(reservedCorp)} (${fmtBp(reservedBp)})</span>
              <span><b style="color:#f59e0b">■</b> 练兵 ${fmt(totTrain)}</span>
              <span><b style="color:#34d399">■</b> 预备役 ${fmt(totRes)}</span>
              <span><b style="color:#d4a84f">■</b> 在舰 ${fmt(totShip)}</span>
              <span><b style="color:#a855f7">■</b> 复员 ${fmt(totDemob)}</span>
            </div>
            <div class="v2-grid-2">
              ${sortedDraftPlanets.map((p) => {
                const pool = ctx.popPoolsMap.get(p.id) || {};
                const res = num(pool.naval_reserve_persons, 0);
                return `
                  <div class="v2-between" style="padding:8px 10px;border-radius:8px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
                    <strong>${escapeHtml(p.name)}</strong>
                    <form class="v2-row" data-form-demob="${escapeHtml(p.id)}">
                      <input class="v2-input v2-mono" name="persons" type="number" value="${Math.min(60, Math.max(1, res))}" min="1" step="1" style="width:68px" ${res <= 0 ? 'disabled' : ''}>
                      <button type="submit" class="v2-btn v2-btn-sm" ${res <= 0 ? 'disabled' : ''}>复员归民 (30日)</button>
                    </form>
                  </div>
                `;
              }).join('')}
            </div>
          </div>
        </details>

        <details class="v2-fold" data-fold-key="warroom_battles" ${openFoldKeys.has('warroom_battles') || ctx.battles.length > 0 ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>📜 皇家海战军史归档</strong><span class="v2-pill">${ctx.battleReports.length} 份战报</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            ${ctx.battles.map((b) => `<div style="padding:9px 12px;border-radius:8px;background:rgba(152,44,50,0.22);border:1px solid rgba(248,113,113,0.6)"><strong>⚔ 激战：${escapeHtml(ctx.systemsMap.get(b.system_id)?.name || b.system_id)}（第 ${b.rounds} 回合）</strong></div>`).join('')}
            ${ctx.battleReports.length === 0 ? '<div class="v2-empty">尚未爆发星际会战。</div>' : [...ctx.battleReports].reverse().slice(0, 12).map((r) => `
              <div style="padding:9px 12px;border-radius:8px;background:rgba(16,11,22,0.72);border-left:4px solid ${r.winner_polity === ctx.myPolityId ? '#34d399' : '#ef4444'}">
                <div class="v2-between"><strong>⚔ ${escapeHtml(r.system_name || r.system_id)} · 第${r.day}日</strong><span class="v2-pill">${r.winner_polity === ctx.myPolityId ? '胜出' : '失利'}</span></div>
                <p style="font-size:12px;color:#dfd3bf;margin:4px 0 0">${escapeHtml(r.summary || '')}</p>
              </div>
            `).join('')}
          </div>
        </details>
      </div>
    `);
  }

  // ==================== TAB 5: IMPERIAL CHARTER & PROCUREMENT (VISUAL-FIRST) ====================
  function renderCharterTab(ctx) {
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
    const isIncomingProposal = proposal && proposal.proposer?.kind === 'corp';
    const receivershipActive = Boolean(ctx.corpSummary?.receivership_active || ctx.raw?.corp_receivership_active);
    const activeTenders = ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted');

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-charter">
        ${imperialChamberStageHtml({
          tabId: 'charter',
          art: LORD_ART.charter,
          kicker: 'IMPERIAL CHARTER · CROWN × MEGACORP PROCUREMENT',
          title: '📜 帝国宪章与皇家军购',
          note: '宪章以皇室封蜡与公司契印共签；发布定制军购招标后，垄断公司享 72h 优先匹配权，同步提供可成交 NPC 船厂报价基准。',
          noteOpen: openHelpTabs.has('charter'),
          kpisHtml: `
            <span class="v2-wax-seal">👑 皇室封蜡</span>
            <span class="v2-corp-seal">🏭 垄断契印</span>
            ${typeof onOpenOtherRole === 'function' ? '<button type="button" class="v2-btn v2-btn-sm" data-open-other>查看公司视角</button>' : ''}
          `,
          bottomHtml: `
            <div class="v2-stage-strip">
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">企业利润税</div><strong class="v2-mono v2-gold" style="font-size:17px">${fmtBp(ch.corp_tax_bp)}</strong></div>
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">国有利润分成</div><strong class="v2-mono v2-gold" style="font-size:17px">${fmtBp(ch.profit_share_bp)}</strong></div>
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">船坞豁免工位</div><strong class="v2-mono" style="font-size:17px">${fmtBp(ch.reserved_labor_bp)}</strong></div>
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">审计权 / 军售</div><strong style="font-size:13.5px">${ch.audit_right ? '✓ 透视' : '✗ 保密'} · ${ch.arms_export ? '允外售' : '禁私售'}</strong></div>
            </div>
          `,
        })}

        ${receivershipActive ? `
          <div class="v2-dilemma-card" style="border-color:#ef4444">
            <div class="v2-between"><strong style="color:#fecaca">🚨 特许公司触发破产托管 · 请御前裁决</strong><span class="v2-wax-seal">紧急</span></div>
            <div class="v2-grid-3">
              <button type="button" class="v2-btn v2-btn-primary" data-receivership="1">① 国库注资 + 分成+8%</button>
              <button type="button" class="v2-btn v2-btn-amber" data-receivership="2">② 变现冗余 + 免欠税</button>
              <button type="button" class="v2-btn v2-btn-danger" data-receivership="3">③ 仅清算缩编</button>
            </div>
          </div>
        ` : ''}

        ${isIncomingProposal ? `
          <div class="v2-dilemma-card">
            <div class="v2-between">
              <strong style="color:#fde68a">✉ 垄断公司提交《宪章修订提案》</strong>
              <div class="v2-row">
                <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-charter-resp="true">✓ 御批批准</button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-charter-resp="false">✕ 驳回</button>
              </div>
            </div>
            <div class="v2-row" style="font-size:12px">
              <span class="v2-pill">税 ${fmtBp(ch.corp_tax_bp)} → <b>${fmtBp(proposal.corp_tax_bp)}</b></span>
              <span class="v2-pill">分成 ${fmtBp(ch.profit_share_bp)} → <b>${fmtBp(proposal.profit_share_bp)}</b></span>
              <span class="v2-pill">豁免 ${fmtBp(proposal.reserved_labor_bp)}</span>
            </div>
          </div>
        ` : ''}

        <!-- Center Visual Warship Procurement Picker -->
        <form class="v2-choice-deck" data-form-rfq>
          <div class="v2-choice-section-title"><span>⚓ 皇家海军定制招标 · 选定舰级</span></div>
          <input type="hidden" name="hull_class" value="${escapeHtml(rfqDraft.hull_class)}">
          <div class="v2-hull-picker">
            ${['corvette', 'destroyer', 'cruiser', 'battleship'].map((k) => `
              <button type="button" class="v2-hull-pick ${rfqDraft.hull_class === k ? 'is-active' : ''}" data-pick-rfq-hull="${k}">
                ${warshipHullSvg(k, 78)}
                <strong style="font-size:13px">${HULL_META[k].label.split(' ')[0]}</strong>
                <span class="v2-muted" style="font-size:10.5px">${HULL_META[k].cap ? '主力战列舰' : '高速护屏翼'}</span>
              </button>
            `).join('')}
          </div>

          <div class="v2-card" style="padding:12px 14px">
            <div class="v2-row" style="gap:10px;flex-wrap:wrap;align-items:flex-end">
              <div class="v2-field" style="flex:2;min-width:180px"><label>标书标题</label><input class="v2-input" name="title" value="${escapeHtml(rfqDraft.title)}" required></div>
              <div class="v2-field" style="width:76px"><label>数量(艘)</label><input class="v2-input v2-mono" name="quantity" type="number" min="1" max="12" value="${rfqDraft.quantity}"></div>
              <div class="v2-field" style="width:104px"><label>单舰限价</label><input class="v2-input v2-mono" name="price_cap_per_ship" type="number" min="100" step="any" value="${rfqDraft.price_cap_per_ship}"></div>
              <div class="v2-field" style="width:82px"><label>交期(日)</label><input class="v2-input v2-mono" name="deadline_days" type="number" min="30" max="360" value="${rfqDraft.deadline_days}"></div>
              <button type="submit" class="v2-btn v2-btn-primary">📣 发布军购招标</button>
            </div>
            <details style="margin-top:9px" data-fold-key="charter_rfq_adv" ${openFoldKeys.has('charter_rfq_adv') ? 'open' : ''}>
              <summary class="v2-muted" style="cursor:pointer;font-size:11.5px">⚙ 展开战术性能指标微调（装甲 / 火力 / Δv / 舰员上限）</summary>
              <div class="v2-form-grid" style="grid-template-columns:repeat(4,minmax(0,1fr));margin-top:8px">
                <div class="v2-field"><label>最低装甲</label><input class="v2-input v2-mono" name="min_armor" type="number" min="0" step="1" value="${rfqDraft.min_armor}"></div>
                <div class="v2-field"><label>最低火力</label><input class="v2-input v2-mono" name="min_firepower" type="number" min="0" step="1" value="${rfqDraft.min_firepower}"></div>
                <div class="v2-field"><label>最低 Δv</label><input class="v2-input v2-mono" name="min_delta_v" type="number" min="500" step="100" value="${rfqDraft.min_delta_v}"></div>
                <div class="v2-field"><label>舰员上限</label><input class="v2-input v2-mono" name="max_crew_nominal" type="number" min="15" max="500" step="1" value="${rfqDraft.max_crew_nominal}"></div>
              </div>
            </details>
          </div>
        </form>

        ${activeTenders.length > 0 ? `
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title"><span>📋 活跃军购竞标 (${activeTenders.length})</span></div>
            <div class="v2-col">
              ${activeTenders.map((t) => {
                const corpPrice = t.corp_quote_unit_price;
                const auditedCost = t.corp_audited_unit_cost;
                const npcName = t.npc_anchor_name || t.npc_anchor?.npc_name || '通用船厂';
                const npcPrice = t.npc_anchor_unit_price ?? t.npc_anchor?.unit_price;
                const hullClass = t.hull_class || t.spec?.hull_class;
                const qty = t.quantity ?? t.spec?.quantity;
                const matchLeft = Math.max(0, num(t.matching_deadline_day) - ctx.day);
                return `
                  <div class="v2-card" style="padding:12px 14px">
                    <div class="v2-between" style="margin-bottom:8px">
                      <div class="v2-row">
                        ${warshipHullSvg(hullClass, 50)}
                        <div>
                          <strong class="v2-gold">${escapeHtml(t.title)}</strong>
                          <span class="v2-pill" style="margin-left:6px">${escapeHtml(HULL_META[hullClass]?.label.split(' ')[0] || hullClass)} × ${qty}</span>
                        </div>
                      </div>
                      <span class="v2-pill ${matchLeft > 0 ? 'v2-pill-warn' : 'v2-pill-good'}">${matchLeft > 0 ? `匹配剩 ${matchLeft}日` : '可授标'}</span>
                    </div>
                    <div class="v2-grid-2" style="margin-bottom:8px">
                      <div class="v2-stage-glass">
                        <div class="v2-muted" style="font-size:11px">🏭 垄断公司报价</div>
                        <strong class="v2-mono" style="font-size:15px">${corpPrice != null ? `${fmt(corpPrice, 1)}/艘` : '待报价'}</strong>
                        ${auditedCost != null ? `<div style="font-size:11px;color:#edcb83">🔍 审计成本 ~${fmt(auditedCost, 1)}</div>` : ''}
                      </div>
                      <div class="v2-stage-glass">
                        <div class="v2-muted" style="font-size:11px">⚓ ${escapeHtml(npcName)}</div>
                        <strong class="v2-mono" style="font-size:15px">${fmt(npcPrice, 1)}/艘</strong>
                      </div>
                    </div>
                    <div class="v2-between">
                      <div class="v2-row">
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-award="${escapeHtml(t.id)}" data-to-corp="true" ${corpPrice == null ? 'disabled' : ''}>授标公司</button>
                        <button type="button" class="v2-btn v2-btn-sm" data-award="${escapeHtml(t.id)}" data-to-corp="false">授标 NPC</button>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-requisition="${escapeHtml(t.id)}">⚔ 战时征用</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>
        ` : ''}

        <!-- Collapsible Drawers: Charter Clauses & Active Contracts -->
        <details class="v2-fold" data-fold-key="charter_amend" ${openFoldKeys.has('charter_amend') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>✍ 宪章条款修订与单方税改</strong><span class="v2-pill v2-pill-gold">税 ${fmtBp(ch.corp_tax_bp)} · 分红 ${fmtBp(ch.profit_share_bp)}</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <form class="v2-row" data-form-single-tax>
              <label style="font-size:12px">单方调企业税 (60日公示, %)：</label>
              <input class="v2-input v2-mono" name="new_tax_pct" type="number" min="5" max="45" step="1" value="${Math.round(num(ch.corp_tax_bp, 2000) / 100)}" style="width:72px">
              <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">颁布税改公示</button>
            </form>
            <form class="v2-form-grid" data-form-propose-charter style="padding-top:10px;border-top:1px solid var(--v2-border)">
              <div class="v2-field"><label>企业税 (%)</label><input class="v2-input v2-mono" name="corp_tax_pct" type="number" min="5" max="45" step="1" value="${Math.round(charterDraft.corp_tax_bp / 100)}"></div>
              <div class="v2-field"><label>利润分成 (%)</label><input class="v2-input v2-mono" name="profit_share_pct" type="number" min="10" max="45" step="1" value="${Math.round(charterDraft.profit_share_bp / 100)}"></div>
              <div class="v2-field"><label>豁免工位 (%)</label><input class="v2-input v2-mono" name="reserved_labor_pct" type="number" min="5" max="40" step="1" value="${Math.round(charterDraft.reserved_labor_bp / 100)}"></div>
              <div class="v2-field" style="justify-content:flex-end">
                <label class="v2-row"><input type="checkbox" name="audit_right" ${charterDraft.audit_right ? 'checked' : ''}> 审计权</label>
                <label class="v2-row"><input type="checkbox" name="arms_export" ${charterDraft.arms_export ? 'checked' : ''}> 允军售贵族</label>
              </div>
              <div style="grid-column:span 2;text-align:right"><button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">发送双边宪章提案</button></div>
            </form>
          </div>
        </details>

        ${ctx.procurements.length > 0 ? `
          <details class="v2-fold" data-fold-key="charter_contracts" ${openFoldKeys.has('charter_contracts') ? 'open' : ''}>
            <summary>
              <div class="v2-row"><strong>🚢 在建军购合同托管进度</strong><span class="v2-pill">${ctx.procurements.length} 份</span></div>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body">
              ${ctx.procurements.map((c) => `
                <div class="v2-between" style="font-size:12px">
                  <span><b>${escapeHtml(HULL_META[c.hull_class]?.label.split(' ')[0] || c.hull_class)} × ${c.lots?.length || 0}</b> · ${c.seller_is_player_corp ? '特许公司' : 'NPC'}</span>
                  <span class="v2-mono">总额 ${fmt(c.total_price)} · 交付 ${(c.lots || []).filter((l) => l.status === 'delivered').length}/${c.lots?.length || 0}</span>
                </div>
              `).join('')}
            </div>
          </details>
        ` : ''}
      </div>
    `);
  }

  // ==================== TAB 6: DIPLOMATIC COUNCIL GALLERY (VISUAL-FIRST) ====================
  function renderDiplomacyTab(ctx) {
    const others = toList(ctx.politiesMap).filter((p) => p.id !== ctx.myPolityId);
    const capOcc = num(ctx.myPolity?.capital_occupied_months, 0);
    const insolv = num(ctx.myPolity?.insolvent_months, 0);
    const contactedCount = others.filter((p) => p.is_contacted !== false).length;

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-diplomacy">
        ${imperialChamberStageHtml({
          tabId: 'diplomacy',
          art: LORD_ART.council,
          kicker: 'INTERSTELLAR COUNCIL · GRAND DIPLOMACY & IMPERIAL FATE',
          title: '🌐 星区列强议事厅',
          note: '所有 AI 帝国运行同构封臣种田与海关经济内核；未接触政权隐于战争迷雾之后，勘探或舰队接触后解锁宣战/通商/议和。首都失陷或主权破产满 6 月双人共输。',
          noteOpen: openHelpTabs.has('diplomacy'),
          kpisHtml: `
            <span class="v2-pill v2-pill-gold">👑 已建交 ${contactedCount}/${others.length}</span>
          `,
          bottomHtml: `
            <div class="v2-stage-strip">
              <div class="v2-stage-glass v2-between">
                <div class="v2-row" style="gap:10px">
                  ${doomDialSvg(capOcc, 6, '#ef4444')}
                  <div><strong style="color:#f6e3b4">首都防线</strong><div class="v2-muted" style="font-size:11px">失陷计时</div></div>
                </div>
                <strong class="v2-mono ${capOcc > 0 ? 'v2-danger' : 'v2-good'}">${capOcc}/6 月</strong>
              </div>
              <div class="v2-stage-glass v2-between">
                <div class="v2-row" style="gap:10px">
                  ${doomDialSvg(insolv, 6, '#f59e0b')}
                  <div><strong style="color:#f6e3b4">主权信用</strong><div class="v2-muted" style="font-size:11px">破产计时</div></div>
                </div>
                <strong class="v2-mono ${insolv > 0 ? 'v2-danger' : 'v2-good'}">${insolv}/6 月</strong>
              </div>
            </div>
          `,
        })}

        <!-- Center Visual Rival Empire Banner Gallery -->
        <div class="v2-choice-deck">
          <div class="v2-choice-section-title"><span>👑 星区列强纹章议席 (${others.length} 国)</span></div>
          ${others.length === 0 ? '<div class="v2-empty">当前星区暂无其他列强势力。</div>' : `
            <div class="v2-council-grid">
              ${others.map((p) => {
                if (p.is_contacted === false) {
                  return `
                    <div class="v2-empire-card" style="opacity:0.78">
                      <div class="v2-between">
                        <div class="v2-row" style="gap:12px">
                          ${empireBannerSvg(p.id, '#475569', 50)}
                          <div>
                            <strong class="v2-serif" style="font-size:16px;color:#94a3b8">??? 未知星际政权</strong>
                            <div class="v2-row" style="margin-top:6px"><span class="v2-pill">🔭 深空迷雾 · 待接触</span></div>
                          </div>
                        </div>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-jump-tab="map">去勘探 →</button>
                      </div>
                    </div>
                  `;
                }
                const sysCount = num(p.owned_system_count, 0);
                const shipCount = num(p.warship_count, 0);
                const dip = parseDiplomacy(p.diplomacy_with_player ?? ctx.myPolity?.diplomacy?.[p.id]);
                const wsPct = Math.max(-100, Math.min(100, Math.round(dip.warScoreBp / 100)));
                const wsWidth = Math.abs(wsPct) / 2;
                const wsLeft = wsPct >= 0 ? 50 : 50 - wsWidth;
                return `
                  <div class="v2-empire-card ${dip.key === 'war' ? 'is-war' : ''}">
                    <div class="v2-row" style="align-items:flex-start;gap:12px">
                      ${empireBannerSvg(p.id, p.color || '#94a3b8', 52)}
                      <div style="flex:1;min-width:0">
                        <div class="v2-between">
                          <strong class="v2-serif" style="font-size:16.5px;color:#f6e3b4">${escapeHtml(p.name)}</strong>
                          ${p.defeated ? '<span class="v2-pill v2-pill-danger">已覆灭</span>' : `<span class="${dip.cls}">${dip.label}</span>`}
                        </div>
                        <div class="v2-row" style="margin-top:7px;font-size:12px">
                          <span class="v2-pill">🌌 ${sysCount} 星系</span>
                          <span class="v2-pill">⚓ ~${shipCount} 舰</span>
                        </div>
                      </div>
                    </div>
                    ${dip.key === 'war' ? `
                      <div>
                        <div class="v2-between" style="font-size:11px;margin-bottom:4px">
                          <span class="v2-muted">敌方</span>
                          <strong class="v2-mono ${wsPct >= 0 ? 'v2-good' : 'v2-danger'}">战分 ${wsPct >= 0 ? '+' : ''}${wsPct}%</strong>
                          <span class="v2-muted">我方</span>
                        </div>
                        <div class="v2-war-score-track">
                          <div class="v2-war-score-mid"></div>
                          <div class="v2-war-score-fill" style="left:${wsLeft}%;width:${wsWidth}%;background:${wsPct >= 0 ? '#34d399' : '#ef4444'}"></div>
                        </div>
                      </div>
                    ` : ''}
                    <div class="v2-row" style="padding-top:8px;border-top:1px solid rgba(212,168,79,0.2)">
                      ${dip.key !== 'war' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-diplomacy="declare_war" data-target="${escapeHtml(p.id)}">⚔ 宣战</button>` : ''}
                      ${dip.key === 'war' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-diplomacy="offer_peace" data-target="${escapeHtml(p.id)}">🕊 议和</button>` : ''}
                      ${dip.key === 'peace' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-diplomacy="trade_pact" data-target="${escapeHtml(p.id)}">🤝 通商</button>` : ''}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          `}
        </div>
      </div>
    `);
  }

  function renderCurrentTab(force = false) {
    if (destroyed) return;
    const view = lastView || getView?.();
    if (!view) {
      stageEl.innerHTML = `<div class="v2-card"><div class="v2-empty">正在等待帝国权威世界快照...</div></div>`;
      return;
    }
    const ctx = normalizeLordView(view);
    renderDock(ctx);

    if (activeTab === 'map') {
      renderMapTab(ctx, force);
      tutorialOverlay?.render(view);
      return;
    }
    destroyMap();
    if (!force && isUserEditing()) {
      pendingRender = true;
      return;
    }
    pendingRender = false;
    if (activeTab === 'planets') renderPlanetsTab(ctx);
    else if (activeTab === 'court') renderCourtTab(ctx);
    else if (activeTab === 'treasury') renderTreasuryTab(ctx);
    else if (activeTab === 'warroom') renderWarroomTab(ctx);
    else if (activeTab === 'charter') renderCharterTab(ctx);
    else if (activeTab === 'diplomacy') renderDiplomacyTab(ctx);
    tutorialOverlay?.render(view);
  }

  // ==================== EVENT DELEGATION ====================
  dockEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-tab]');
    if (!btn) return;
    activeTab = btn.dataset.tab;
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
    if (t.matches('[data-route-slider]')) {
      const pid = t.dataset.planet;
      const which = t.dataset.routeSlider;
      const valBp = Math.round(num(t.value, 0) * 100);
      const draft = routingDrafts.get(pid) || { depot_system_id: '', store_depot_bp: 2000, sell_domestic_bp: 6000, export_intl_bp: 2000 };
      if (which === 'store') {
        draft.store_depot_bp = valBp;
        if (draft.store_depot_bp + draft.sell_domestic_bp > 10000) {
          draft.sell_domestic_bp = 10000 - draft.store_depot_bp;
        }
      } else if (which === 'domestic') {
        draft.sell_domestic_bp = Math.min(valBp, 10000 - draft.store_depot_bp);
      }
      draft.export_intl_bp = Math.max(0, 10000 - draft.store_depot_bp - draft.sell_domestic_bp);
      routingDrafts.set(pid, draft);
      renderCurrentTab(true);
      return;
    }

    if (t.matches('[data-crew-slider]')) {
      const sid = t.dataset.crewSlider;
      const v = Math.round(num(t.value, 0));
      const nom = Math.max(1, num(t.dataset.nom, 40));
      crewDrafts.set(sid, v);
      const valEl = stageEl.querySelector(`[data-crew-val="${CSS.escape(sid)}"]`);
      const effEl = stageEl.querySelector(`[data-crew-eff="${CSS.escape(sid)}"]`);
      if (valEl) valEl.textContent = `${v}/${nom}`;
      if (effEl) {
        effEl.textContent = '待点「配员」由内核重算';
        effEl.className = 'v2-mono v2-muted';
      }
    }
  });

  stageEl.addEventListener('change', (ev) => {
    const t = ev.target;
    if (t.matches('[data-route-depot]')) {
      const pid = t.dataset.routeDepot;
      const draft = routingDrafts.get(pid) || { depot_system_id: '', store_depot_bp: 2000, sell_domestic_bp: 6000, export_intl_bp: 2000 };
      draft.depot_system_id = t.value;
      routingDrafts.set(pid, draft);
    } else if (t.matches('[data-planet-focus]')) {
      sendCmd?.({
        type: 'set_planet_dev_focus',
        planet_id: t.dataset.planetFocus,
        focus: t.value,
      });
    } else if (t.matches('[data-fleet-doctrine]')) {
      sendCmd?.({
        type: 'set_fleet_doctrine',
        fleet_id: t.dataset.fleetDoctrine,
        doctrine: t.value,
        retreat_threshold_bp: num(t.dataset.retreat, 3500),
      });
    }
  });

  stageEl.addEventListener('toggle', (ev) => {
    const det = ev.target;
    if (det && det.tagName === 'DETAILS' && det.dataset.foldKey) {
      if (det.open) openFoldKeys.add(det.dataset.foldKey);
      else openFoldKeys.delete(det.dataset.foldKey);
    }
  }, true);

  stageEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button');
    if (!btn) return;

    if (btn.dataset.toggleHelp) {
      const tid = btn.dataset.toggleHelp;
      if (openHelpTabs.has(tid)) openHelpTabs.delete(tid);
      else openHelpTabs.add(tid);
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.selectPlanet) {
      selectedPlanetId = btn.dataset.selectPlanet;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.inspectPlanet) {
      selectedPlanetId = btn.dataset.inspectPlanet;
      if (activeTab === 'map') destroyMap();
      activeTab = 'planets';
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.jumpEnfeoff) {
      selectedPlanetId = btn.dataset.jumpEnfeoff;
      openGovFormPlanet.add(btn.dataset.jumpEnfeoff);
      if (activeTab === 'map') destroyMap();
      activeTab = 'planets';
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.buildDistrict) {
      sendCmd?.({
        type: 'build_planet_district',
        planet_id: btn.dataset.planet,
        district: btn.dataset.buildDistrict,
      });
      return;
    }
    if (btn.dataset.buildBuilding) {
      sendCmd?.({
        type: 'build_planet_building',
        planet_id: btn.dataset.planet,
        building: btn.dataset.buildBuilding,
      });
      return;
    }
    if (btn.dataset.demolishBldg) {
      sendCmd?.({
        type: 'demolish_planet_structure',
        planet_id: btn.dataset.planet,
        target: { kind: 'building', building: btn.dataset.demolishBldg },
      });
      return;
    }
    if (btn.dataset.investPlanet) {
      sendCmd?.({
        type: 'invest_planet',
        planet_id: btn.dataset.investPlanet,
        amount: Math.max(50, num(btn.dataset.amount, 300)),
      });
      return;
    }
    if (btn.dataset.planetTaxMode) {
      const pid = btn.dataset.planetTaxMode;
      const ctxNow = normalizeLordView(lastView || getView?.());
      const pl = ctxNow.planetsMap.get(pid);
      const curCons = Array.isArray(pl?.tax?.consumption_tax_goods) ? pl.tax.consumption_tax_goods : [];
      sendCmd?.({
        type: 'set_planet_tax',
        planet_id: pid,
        use_empire_default: btn.dataset.useDefault === 'true',
        poll_tax_tier: btn.dataset.poll || 'medium',
        industry_tax_bp: Math.round(num(btn.dataset.ind, 1500)),
        consumption_tax_goods: curCons,
      });
      return;
    }
    if (btn.dataset.planetTaxPoll) {
      const pid = btn.dataset.planetTaxPoll;
      const ctxNow = normalizeLordView(lastView || getView?.());
      const pl = ctxNow.planetsMap.get(pid);
      const curCons = Array.isArray(pl?.tax?.consumption_tax_goods) ? pl.tax.consumption_tax_goods : [];
      sendCmd?.({
        type: 'set_planet_tax',
        planet_id: pid,
        use_empire_default: false,
        poll_tax_tier: btn.dataset.tier || 'medium',
        industry_tax_bp: Math.round(num(btn.dataset.ind, 1500)),
        consumption_tax_goods: curCons,
      });
      return;
    }
    if (btn.dataset.planetTaxInd) {
      const pid = btn.dataset.planetTaxInd;
      const ctxNow = normalizeLordView(lastView || getView?.());
      const pl = ctxNow.planetsMap.get(pid);
      const curCons = Array.isArray(pl?.tax?.consumption_tax_goods) ? pl.tax.consumption_tax_goods : [];
      sendCmd?.({
        type: 'set_planet_tax',
        planet_id: pid,
        use_empire_default: false,
        poll_tax_tier: btn.dataset.poll || 'medium',
        industry_tax_bp: Math.round(num(btn.dataset.ind, 1500)),
        consumption_tax_goods: curCons,
      });
      return;
    }
    if (btn.dataset.planetTaxCons) {
      const pid = btn.dataset.planetTaxCons;
      const g = btn.dataset.good;
      const ctxNow = normalizeLordView(lastView || getView?.());
      const pl = ctxNow.planetsMap.get(pid);
      const set = new Set(Array.isArray(pl?.tax?.consumption_tax_goods) ? pl.tax.consumption_tax_goods : []);
      if (set.has(g)) set.delete(g);
      else set.add(g);
      sendCmd?.({
        type: 'set_planet_tax',
        planet_id: pid,
        use_empire_default: false,
        poll_tax_tier: btn.dataset.poll || 'medium',
        industry_tax_bp: Math.round(num(btn.dataset.ind, 1500)),
        consumption_tax_goods: Array.from(set),
      });
      return;
    }
    if (btn.dataset.tariffCat) {
      tariffCategoryFilter = btn.dataset.tariffCat;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.fineTariff) {
      sendCmd?.({
        type: 'set_commodity_tariff_fine',
        resource_id: btn.dataset.fineTariff,
        import_bp: Math.round(num(btn.dataset.imp, 1000)),
        export_bp: Math.round(num(btn.dataset.exp, 1000)),
        import_embargo: btn.dataset.impEmb === 'true',
        export_embargo: btn.dataset.expEmb === 'true',
      });
      return;
    }
    if (btn.dataset.jumpTab) {
      if (LORD_TABS.some((t) => t.id === btn.dataset.jumpTab)) {
        if (activeTab === 'map' && btn.dataset.jumpTab !== 'map') destroyMap();
        activeTab = btn.dataset.jumpTab;
        renderCurrentTab(true);
      }
      return;
    }
    if (btn.dataset.pickRfqHull) {
      const h = btn.dataset.pickRfqHull;
      const presets = {
        corvette: { title: '帝国边疆巡弋护卫舰招标', cap: 2800, arm: 35, fire: 28, crew: 40 },
        destroyer: { title: '皇家护屏驱逐舰招标', cap: 4600, arm: 60, fire: 52, crew: 80 },
        cruiser: { title: '帝国主力巡洋舰招标', cap: 9200, arm: 110, fire: 95, crew: 200 },
        battleship: { title: '星区旗舰战列舰招标', cap: 18500, arm: 210, fire: 185, crew: 420 },
      };
      const pr = presets[h] || presets.corvette;
      rfqDraft.hull_class = h;
      rfqDraft.title = pr.title;
      rfqDraft.price_cap_per_ship = pr.cap;
      rfqDraft.min_armor = pr.arm;
      rfqDraft.min_firepower = pr.fire;
      rfqDraft.max_crew_nominal = pr.crew;
      renderCurrentTab(true);
      return;
    }

    if (btn.dataset.overlay) {
      mapOverlay = btn.dataset.overlay;
      stageEl.querySelectorAll('[data-overlay]').forEach((b) => b.classList.toggle('is-active', b.dataset.overlay === mapOverlay));
      mapCtrl?.setOverlay(mapOverlay);
      if (lastView) renderMapLegend(normalizeLordView(lastView));
      return;
    }
    if (btn.dataset.mapAction === 'toggle-res') {
      showMapResources = !showMapResources;
      btn.classList.toggle('v2-btn-primary', showMapResources);
      mapCtrl?.setShowResources(showMapResources);
      return;
    }
    if (btn.dataset.mapAction === 'zoom-in') { mapCtrl?.zoomBy(1.25); return; }
    if (btn.dataset.mapAction === 'zoom-out') { mapCtrl?.zoomBy(0.8); return; }
    if (btn.dataset.mapAction === 'fit') { mapCtrl?.fitToScreen(); return; }

    if (btn.dataset.openOther !== undefined) { onOpenOtherRole?.(); return; }

    if (btn.dataset.cmd === 'survey_system') {
      sendCmd?.({ type: 'survey_system', system_id: btn.dataset.sys });
      return;
    }
    if (btn.dataset.cmd === 'claim_system') {
      sendCmd?.({ type: 'claim_system', system_id: btn.dataset.sys });
      return;
    }
    if (btn.dataset.cmd === 'colonize_planet') {
      sendCmd?.({ type: 'colonize_planet', planet_id: btn.dataset.planet });
      return;
    }
    if (btn.dataset.action === 'dispatch-fleet') {
      const sel = stageEl.querySelector('[data-dispatch-fleet]');
      if (sel?.value) sendCmd?.({ type: 'move_fleet', fleet_id: sel.value, destination: btn.dataset.dest });
      return;
    }
    if (btn.dataset.quickAuction) {
      sendCmd?.({
        type: 'list_concession_auction',
        deposit_id: btn.dataset.quickAuction,
        term_months: 60,
        min_upfront: 600,
        royalty_bp: 2200,
      });
      return;
    }
    if (btn.dataset.diplomacy) {
      sendCmd?.({ type: 'set_diplomacy', target_polity: btn.dataset.target, action: btn.dataset.diplomacy });
      return;
    }
    if (btn.dataset.toggleGovForm) {
      const pid = btn.dataset.toggleGovForm;
      if (openGovFormPlanet.has(pid)) openGovFormPlanet.delete(pid);
      else openGovFormPlanet.add(pid);
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.action === 'appease-house') {
      const hid = btn.dataset.house;
      const inp = stageEl.querySelector(`[data-appease-gift="${CSS.escape(hid)}"]`);
      sendCmd?.({ type: 'appease_house', house_id: hid, gift: Math.max(50, num(inp?.value, 300)) });
      return;
    }
    if (btn.dataset.action === 'revoke-house') {
      sendCmd?.({ type: 'revoke_house', house_id: btn.dataset.house });
      return;
    }
    if (btn.dataset.action === 'audit-planet') {
      sendCmd?.({ type: 'audit_planet', planet_id: btn.dataset.planet, budget: 150 });
      return;
    }
    if (btn.dataset.action === 'purge-governor') {
      sendCmd?.({ type: 'purge_governor', planet_id: btn.dataset.planet });
      return;
    }
    if (btn.dataset.action === 'dismiss-governor') {
      sendCmd?.({ type: 'dismiss_governor', planet_id: btn.dataset.planet });
      return;
    }
    if (btn.dataset.setPollTax) {
      sendCmd?.({ type: 'set_poll_tax_tier', tier: btn.dataset.setPollTax });
      return;
    }
    if (btn.dataset.toggleCons) {
      sendCmd?.({
        type: 'toggle_consumption_tax',
        resource_id: btn.dataset.toggleCons,
        enabled: btn.dataset.enabled === 'true',
      });
      return;
    }
    if (btn.dataset.tariffRes) {
      sendCmd?.({
        type: 'set_resource_tariff',
        resource_id: btn.dataset.tariffRes,
        import_policy: btn.dataset.tariffImp,
        export_policy: btn.dataset.tariffExp,
      });
      return;
    }
    if (btn.dataset.applyRouting) {
      const pid = btn.dataset.applyRouting;
      const d = routingDrafts.get(pid);
      if (d) {
        sendCmd?.({
          type: 'set_planet_routing',
          planet_id: pid,
          depot_system_id: d.depot_system_id,
          store_depot_bp: d.store_depot_bp,
          sell_domestic_bp: d.sell_domestic_bp,
          export_intl_bp: d.export_intl_bp,
        });
      }
      return;
    }
    if (btn.dataset.openAuction) {
      const did = btn.dataset.openAuction;
      openAuctionDepositId = openAuctionDepositId === did ? null : did;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.action === 'move-fleet-inline') {
      const fid = btn.dataset.fleet;
      const sel = stageEl.querySelector(`[data-fleet-dest="${CSS.escape(fid)}"]`);
      if (sel?.value) sendCmd?.({ type: 'move_fleet', fleet_id: fid, destination: sel.value });
      return;
    }
    if (btn.dataset.crewAllFleet) {
      const ctx = normalizeLordView(lastView || getView?.());
      const flt = ctx.myFleets.find((f) => f.id === btn.dataset.crewAllFleet);
      if (flt) {
        for (const sid of flt.ship_ids || []) {
          const sh = ctx.shipsMap.get(sid);
          if (!sh) continue;
          const nom = num(sh.crew_nominal ?? sh.specs?.crew_nominal, 40);
          if (num(sh.crew_assigned) < nom) {
            crewDrafts.delete(sid);
            sendCmd?.({ type: 'assign_ship_crew', ship_id: sid, crew_count: nom });
          }
        }
      }
      return;
    }
    if (btn.dataset.applyCrew) {
      const sid = btn.dataset.applyCrew;
      const slider = stageEl.querySelector(`[data-crew-slider="${CSS.escape(sid)}"]`);
      const cnt = Math.max(0, Math.round(num(slider?.value, 0)));
      crewDrafts.delete(sid);
      sendCmd?.({ type: 'assign_ship_crew', ship_id: sid, crew_count: cnt });
      return;
    }
    if (btn.dataset.award) {
      sendCmd?.({ type: 'award_rfq', contract_id: btn.dataset.award, to_corp: btn.dataset.toCorp === 'true' });
      return;
    }
    if (btn.dataset.requisition) {
      sendCmd?.({ type: 'issue_requisition', contract_id: btn.dataset.requisition });
      return;
    }
    if (btn.dataset.receivership) {
      sendCmd?.({ type: 'resolve_receivership', branch: Number(btn.dataset.receivership) });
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

    if (form.dataset.formEnfeoff) {
      const duePct = fd.get('due_pct') != null ? num(fd.get('due_pct'), 35) : num(fd.get('due_bp'), 3500) / 100;
      sendCmd?.({
        type: 'enfeoff_noble',
        planet_id: form.dataset.formEnfeoff,
        house_name: String(fd.get('house_name') || '帝国封爵氏族').trim(),
        due_bp: Math.round(duePct * 100),
        seed_grant: Math.max(0, num(fd.get('seed_grant'), 500)),
      });
      openGovFormPlanet.delete(form.dataset.formEnfeoff);
      return;
    }
    if (form.dataset.formAppoint) {
      const cid = String(fd.get('candidate_id') || '');
      if (cid) {
        sendCmd?.({ type: 'appoint_governor', planet_id: form.dataset.formAppoint, candidate_id: cid });
        openGovFormPlanet.delete(form.dataset.formAppoint);
      }
      return;
    }
    if (form.matches('[data-form-war-bond]')) {
      sendCmd?.({ type: 'issue_war_bond', amount: Math.max(100, num(fd.get('amount'), 1500)) });
      return;
    }
    if (form.matches('[data-form-rd-subsidy]')) {
      sendCmd?.({ type: 'set_rd_subsidy', monthly_amount: Math.max(0, num(fd.get('amount'), 0)) });
      return;
    }
    if (form.dataset.formAuction) {
      const royPct = fd.get('royalty_pct') != null ? num(fd.get('royalty_pct'), 22) : num(fd.get('royalty_bp'), 2200) / 100;
      sendCmd?.({
        type: 'list_concession_auction',
        deposit_id: form.dataset.formAuction,
        term_months: Math.max(12, Math.round(num(fd.get('term_months'), 60))),
        min_upfront: Math.max(50, num(fd.get('min_upfront'), 400)),
        royalty_bp: Math.max(500, Math.round(royPct * 100)),
      });
      openAuctionDepositId = null;
      renderCurrentTab(true);
      return;
    }
    if (form.dataset.formDraft) {
      sendCmd?.({ type: 'draft_and_train_crew', planet_id: form.dataset.formDraft, persons: Math.max(1, Math.round(num(fd.get('persons'), 50))) });
      return;
    }
    if (form.dataset.formDemob) {
      sendCmd?.({ type: 'demobilize_crew', planet_id: form.dataset.formDemob, persons: Math.max(1, Math.round(num(fd.get('persons'), 30))) });
      return;
    }
    if (form.matches('[data-form-single-tax]')) {
      const pct = fd.get('new_tax_pct') != null ? num(fd.get('new_tax_pct'), 20) : num(fd.get('new_tax_bp'), 2000) / 100;
      sendCmd?.({ type: 'set_corp_tax_rate', new_tax_bp: Math.round(pct * 100) });
      return;
    }
    if (form.matches('[data-form-propose-charter]')) {
      const taxPct = fd.get('corp_tax_pct') != null ? num(fd.get('corp_tax_pct'), 20) : num(fd.get('corp_tax_bp'), 2000) / 100;
      const sharePct = fd.get('profit_share_pct') != null ? num(fd.get('profit_share_pct'), 15) : num(fd.get('profit_share_bp'), 1500) / 100;
      const laborPct = fd.get('reserved_labor_pct') != null ? num(fd.get('reserved_labor_pct'), 20) : num(fd.get('reserved_labor_bp'), 2000) / 100;
      charterDraft = {
        corp_tax_bp: Math.round(taxPct * 100),
        profit_share_bp: Math.round(sharePct * 100),
        audit_right: fd.get('audit_right') === 'on',
        reserved_labor_bp: Math.round(laborPct * 100),
        arms_export: fd.get('arms_export') === 'on',
      };
      sendCmd?.({ type: 'propose_charter', ...charterDraft });
      return;
    }
    if (form.matches('[data-form-rfq]')) {
      const ctx = normalizeLordView(lastView || getView?.());
      rfqDraft.title = String(fd.get('title') || '皇家战舰招标').trim();
      rfqDraft.hull_class = String(fd.get('hull_class') || 'corvette');
      rfqDraft.quantity = Math.max(1, Math.round(num(fd.get('quantity'), 2)));
      rfqDraft.min_armor = Math.max(0, num(fd.get('min_armor'), 35));
      rfqDraft.min_firepower = Math.max(0, num(fd.get('min_firepower'), 28));
      rfqDraft.min_delta_v = Math.max(500, num(fd.get('min_delta_v'), 2500));
      rfqDraft.max_crew_nominal = Math.max(10, Math.round(num(fd.get('max_crew_nominal'), 40)));
      rfqDraft.price_cap_per_ship = Math.max(200, num(fd.get('price_cap_per_ship'), 2500));
      rfqDraft.deadline_days = Math.max(30, Math.round(num(fd.get('deadline_days'), 120)));
      sendCmd?.({
        type: 'publish_rfq',
        title: rfqDraft.title,
        spec: {
          hull_class: rfqDraft.hull_class,
          quantity: rfqDraft.quantity,
          min_armor_milli: Math.round(rfqDraft.min_armor * 1000),
          min_firepower_milli: Math.round(rfqDraft.min_firepower * 1000),
          min_delta_v_milli: Math.round(rfqDraft.min_delta_v),
          max_crew_nominal: rfqDraft.max_crew_nominal,
          deadline_day: ctx.day + rfqDraft.deadline_days,
          price_cap_per_ship: rfqDraft.price_cap_per_ship,
        },
      });
    }
  });

  return {
    render(view) {
      lastView = view;
      renderCurrentTab(false);
    },
    setTab(tabId) {
      if (LORD_TABS.some((t) => t.id === tabId)) {
        activeTab = tabId;
        renderCurrentTab(true);
      }
    },
    getActiveTab() {
      return activeTab;
    },
    destroy() {
      destroyed = true;
      tutorialOverlay?.destroy();
      destroyMap();
      rootEl.innerHTML = '';
    },
  };
}
