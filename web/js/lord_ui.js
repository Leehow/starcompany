/**
 * StarCompany V2 · Space Lord Imperial Command UI
 * ---------------------------------------------------------------------
 * Genre Aesthetic: CK3 × Victoria 3 × Stellaris Political Grand Strategy
 * Exports:
 *   createLordUi(rootEl, { sendCmd, getView, onOpenOtherRole })
 *     -> { render(view, clock), setTab(tabId), getActiveTab(), destroy() }
 */

import { createGalaxyV2Map } from './galaxy_v2_map.js';

const LORD_TABS = [
  { id: 'map', label: '星图疆域', title: '御前星图与疆域总览', icon: 'map' },
  { id: 'court', label: '宫廷封臣', title: '贵族世袭封臣与流官审计', icon: 'court' },
  { id: 'treasury', label: '财政海关', title: '分层税制、关税矩阵与星球四路配流', icon: 'treasury' },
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
  { id: 'minerals', name: '基础矿物' },
  { id: 'energy', name: '能源电池' },
  { id: 'food', name: '战略粮食' },
  { id: 'alloys', name: '星舰合金' },
  { id: 'consumer_goods', name: '民用消费品' },
  { id: 'composites', name: '复合材料' },
  { id: 'superconductors', name: '超导元件' },
  { id: 'armor_plate', name: '舰用装甲板' },
];

const HULL_META = {
  corvette: { label: '护卫舰 (Corvette)', cmd: 1, screen: true, cap: false, nominal: 40 },
  destroyer: { label: '驱逐舰 (Destroyer)', cmd: 2, screen: true, cap: false, nominal: 90 },
  cruiser: { label: '巡洋舰 (Cruiser)', cmd: 4, screen: false, cap: true, nominal: 200 },
  battleship: { label: '战列舰 (Battleship)', cmd: 8, screen: false, cap: true, nominal: 450 },
  mining: { label: '采矿船 (Mining)', cmd: 1, screen: false, cap: false, nominal: 20 },
  freighter: { label: '货船 (Freighter)', cmd: 1, screen: false, cap: false, nominal: 20 },
  colony: { label: '殖民船 (Colony)', cmd: 1, screen: false, cap: false, nominal: 50 },
};

const DOCTRINE_LABELS = {
  battle_line: '战列线决战',
  raider_screen: '游击护屏翼',
  patrol_escort: '航道护航巡逻',
};

function lordDockIconSvg(kind) {
  const paths = {
    map: '<circle cx="12" cy="12" r="2.2"/><circle cx="5" cy="7" r="1.5"/><circle cx="19" cy="8" r="1.5"/><circle cx="17" cy="18" r="1.6"/><circle cx="6" cy="17" r="1.4"/><path d="M6.4 7.8 10.1 10.6M13.9 10.9 17.6 8.8M13.6 13.7 15.9 16.7M10.2 13.4 7.2 16"/>',
    court: '<path d="M3 18h18l-1.5-9-4.5 3.5L12 5l-3 7.5L4.5 9 3 18Z"/><path d="M5 21h14"/>',
    treasury: '<path d="M12 3v18"/><path d="M5 7h14"/><path d="m7 7-3 6h6l-3-6Zm10 0-3 6h6l-3-6Z"/><path d="M8 21h8"/>',
    warroom: '<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.4 7.5 9.5 4.4-1.1 7.5-4.9 7.5-9.5V6L12 3Z"/><path d="m9 9 6 6M15 9l-6 6"/>',
    charter: '<path d="M6 3h10a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"/><path d="M8 8h8M8 12h8M8 16h4"/><circle cx="15.5" cy="16.5" r="2"/>',
    diplomacy: '<circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18"/>',
  };
  return `<svg viewBox="0 0 24 24" width="21" height="21" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.map}</svg>`;
}

/** Custom inline SVG heraldic crest per Noble House */
function heraldicShieldSvg(house) {
  const color = house?.crest_color || '#7c3aed';
  const seed = String(house?.id || house?.name || 'house');
  let h = 0;
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0;
  const motif = h % 4;
  let charge = '';
  if (motif === 0) {
    // Imperial Twin-Wing Eagle
    charge = '<path d="M24 14 L27 20 L37 18 L31 27 L35 34 L24 30 L13 34 L17 27 L11 18 L21 20 Z" fill="#f6dc9b" stroke="#2c1905" stroke-width="0.9"/>';
  } else if (motif === 1) {
    // Star Bastion Tower
    charge = '<path d="M17 16 h4 v4 h6 v-4 h4 v9 l-2 2 v10 h-10 v-10 l-2-2 Z" fill="#f6dc9b" stroke="#2c1905" stroke-width="0.9"/><circle cx="24" cy="28" r="2.3" fill="#2c1905"/>';
  } else if (motif === 2) {
    // Radiant Crowned Star
    charge = '<polygon points="24,13 27,21 35,21 29,26 31,34 24,29 17,34 19,26 13,21 21,21" fill="#f6dc9b" stroke="#2c1905" stroke-width="0.9"/>';
  } else {
    // Crossed Halberd Diamond
    charge = '<path d="M15 15 L33 35 M33 15 L15 35" stroke="#f6dc9b" stroke-width="3" stroke-linecap="round"/><polygon points="24,15 31,25 24,35 17,25" fill="rgba(246,220,155,0.28)" stroke="#f6dc9b" stroke-width="1.4"/>';
  }
  return `<svg class="v2-heraldry-shield" viewBox="0 0 48 54" aria-hidden="true">
    <defs>
      <linearGradient id="g_${h % 997}" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0%" stop-color="${escapeHtml(color)}" stop-opacity="0.95"/>
        <stop offset="100%" stop-color="#140c1f" stop-opacity="0.98"/>
      </linearGradient>
    </defs>
    <path d="M6 6 H42 V27 C42 39 33 47 24 51 C15 47 6 39 6 27 Z" fill="url(#g_${h % 997})" stroke="#d4a84f" stroke-width="2.4"/>
    <path d="M10 10 H38 V26 C38 36 31 43 24 46.5 C17 43 10 36 10 26 Z" fill="none" stroke="rgba(246,220,155,0.42)" stroke-width="1"/>
    ${charge}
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

function directRuleEffBp(d) {
  return Math.max(2500, 10000 - 900 * d - 100 * d * d);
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
    return { kind: 'colony', label: `殖民建设中 (${ml}月)`, monthsLeft: ml };
  }
  return { kind: 'unknown', label: JSON.stringify(stage), monthsLeft: 0 };
}

function parseGov(recOrGov) {
  if (!recOrGov) return { mode: 'direct_rule', label: '中央直辖' };
  const mode =
    typeof recOrGov === 'string'
      ? recOrGov
      : recOrGov.mode || recOrGov.governance?.mode || (typeof recOrGov.governance === 'string' ? recOrGov.governance : 'direct_rule');
  const labels = {
    direct_rule: '中央直辖',
    feudal_fief: '世袭贵族',
    appointed_gov: '流官总督',
    vacancy: '官缺看守',
    revolt: '封臣叛乱',
  };
  return { mode, label: labels[mode] || mode, raw: recOrGov };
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
  return { key: 'loyal', label: String(stance), cls: 'v2-pill' };
}

function parseDiplomacy(st) {
  if (!st || st === 'peace') return { key: 'peace', label: '和平', cls: 'v2-pill' };
  if (st === 'trade_pact') return { key: 'trade_pact', label: '通商协定', cls: 'v2-pill-good' };
  if (typeof st === 'object' && st.truce) {
    return { key: 'truce', label: `停战 (至第${st.truce.until_month}月)`, cls: 'v2-pill-cyan' };
  }
  if (typeof st === 'object' && st.war) {
    return {
      key: 'war',
      label: `交战中 (战分 ${fmtBp(st.war.war_score_bp)})`,
      cls: 'v2-wax-seal',
    };
  }
  return { key: String(st), label: String(st), cls: 'v2-pill' };
}

function normalizeLordView(view) {
  const galaxy = view?.galaxy || {};
  const systemsMap = toMap(galaxy.systems || view?.systems, 'id');
  const planetsMap = toMap(galaxy.planets || view?.planets, 'id');
  const depositsMap = toMap(galaxy.deposits || view?.deposits, 'id');

  // Unpack SeatView nested `sys.planets` and `planet.deposits`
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
  const concessions = toList(contracts.concessions).filter((c) => !myPolityId || !c.polity_id || c.polity_id === myPolityId);

  const military = view?.military || {};
  const shipsMap = toMap(military.ships || view?.ships || view?.assets?.ships, 'id');
  const myFleets = toList(military.fleets || myPolity?.fleets || view?.fleets).filter(
    (f) => !myPolityId || !f.owner_polity || f.owner_polity === myPolityId,
  );
  const popPoolsMap = toMap(military.pop_pools || myPolity?.pop_pools, 'planet_id');

  // Normalize SeatView `fiscal` & `markets.rows`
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

  const markets = view?.markets || {};
  const marketRowsMap = toMap(markets.rows, 'resource_id');
  const domMarket = markets.domestic?.[myPolityId] || markets.domestic_mine || view?.domestic_market || {};
  const intlMarket = markets.international || view?.international_market || {};

  const charter = view?.charter || {};
  const corpSummary = view?.corp || view?.corp_summary || view?.my_corp || {};
  const treasury =
    fiscal.treasury ??
    myPolity?.treasury ??
    view?.treasury ??
    view?.my_treasury ??
    view?.polity_treasury ??
    0;

  const day = num(view?.day ?? view?.clock?.day, 0);
  const ownedPlanets = toList(planetsMap).filter((p) => !myPolityId || p.owner_polity === myPolityId);
  const ownedSystems = toList(systemsMap).filter((s) => !myPolityId || s.owner_polity === myPolityId);

  // Compute hops fallback via BFS
  const hopsMap = new Map();
  if (myPolity?.capital_system_id && systemsMap.has(myPolity.capital_system_id)) {
    const q = [myPolity.capital_system_id];
    hopsMap.set(myPolity.capital_system_id, 0);
    for (let i = 0; i < q.length; i++) {
      const u = q[i];
      const d = hopsMap.get(u);
      for (const nb of systemsMap.get(u)?.neighbors || []) {
        if (!hopsMap.has(nb) && systemsMap.has(nb)) {
          hopsMap.set(nb, d + 1);
          q.push(nb);
        }
      }
    }
  }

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
    treasury: num(treasury, 0),
    systemsMap,
    planetsMap,
    depositsMap,
    politiesMap,
    ownedPlanets,
    ownedSystems,
    hopsMap,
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
    concessions,
    shipsMap,
    myFleets,
    popPoolsMap,
    marketRowsMap,
    domMarket,
    intlMarket,
    battles: toList(military.active_battles || view?.battles),
    battleReports: toList(military.recent_reports || view?.battle_reports),
    report,
    rulesCfg: view?.rules_cfg || {},
  };
}

export function createLordUi(rootEl, { sendCmd, getView, onOpenOtherRole } = {}) {
  let activeTab = 'map';
  let selectedSystemId = null;
  let mapOverlay = 'polity';
  let mapCtrl = null;
  let lastView = null;
  let pendingRender = false;
  let destroyed = false;

  // Preserved local UI drafts so live ticks never wipe user edits
  const openGovFormPlanet = new Set();
  const routingDrafts = new Map();
  const crewDrafts = new Map();
  const rfqDraft = {
    title: '帝国边疆巡弋护卫舰招标',
    hull_class: 'corvette',
    quantity: 3,
    min_armor_milli: 35000,
    min_firepower_milli: 28000,
    min_delta_v_milli: 2500,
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

  function isUserEditing() {
    const ae = document.activeElement;
    if (!ae || !stageEl.contains(ae)) return false;
    const tag = ae.tagName;
    return tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';
  }

  function renderDock(ctx) {
    const crisisHouses = ctx.houses.filter((h) => {
      const k = parseStance(h.stance).key;
      return k === 'ultimatum' || k === 'revolting' || k === 'defiant';
    }).length;
    const openTenders = ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted').length;
    const receivershipFlag = ctx.corpSummary?.receivership_active || ctx.raw?.corp_receivership_active ? 1 : 0;
    const activeBattles = ctx.battles.length;

    const badges = {
      court: crisisHouses,
      warroom: activeBattles,
      charter: openTenders + receivershipFlag + (ctx.charter?.pending_proposal ? 1 : 0),
    };

    dockEl.innerHTML = LORD_TABS.map((t) => `
      <button type="button" class="v2-dock-btn ${activeTab === t.id ? 'is-active' : ''}" data-tab="${t.id}" title="${escapeHtml(t.title)}">
        ${lordDockIconSvg(t.icon)}
        <span>${t.label}</span>
        ${badges[t.id] > 0 ? `<span class="v2-dock-badge">${badges[t.id]}</span>` : ''}
      </button>
    `).join('');
  }

  function destroyMap() {
    if (mapCtrl) {
      mapCtrl.destroy();
      mapCtrl = null;
    }
  }

  // ==================== TAB 1: IMPERIAL STAR MAP ====================
  function renderMapTab(ctx, forceRebuild = false) {
    let drawerEl = stageEl.querySelector('[data-lord-map-drawer]');
    if (!mapCtrl || forceRebuild || !drawerEl) {
      destroyMap();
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
          if (lastView) renderMapDrawer(normalizeLordView(lastView));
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
    mapCtrl.setSelected(selectedSystemId);
    mapCtrl.update(ctx.raw);
    renderMapLegend(ctx);
    renderMapDrawer(ctx);
  }

  function renderMapLegend(ctx) {
    const el = stageEl.querySelector('[data-lord-map-legend]');
    if (!el) return;
    const rep = ctx.report;
    const repStr = rep
      ? `<span class="v2-mono">种子:${escapeHtml(rep.map_seed)} · 交叉:${rep.intersections ?? 0} · 基尼:${fmtBp(rep.gini_bp)} · 咽喉:${rep.chokepoint_count ?? 0}</span>`
      : '';
    const legends = {
      polity: '<span>★ 首都</span><span>虚线环 敌占星系</span><span>◆ 咽喉</span>',
      governance: '<span style="color:#d4a84f">● 直辖</span><span style="color:#a855f7">● 贵族封地</span><span style="color:#38bdf8">● 流官总督</span><span style="color:#ef4444">● 叛乱</span>',
      distance: '<span style="color:#f4d382">d=0 100%</span><span style="color:#34d399">d=1 90%</span><span style="color:#38bdf8">d=2 78%</span><span style="color:#f59e0b">d=3 64%</span><span style="color:#ef4444">d≥5 ≤30%</span>',
      war: '<span style="color:#fbbf24">◆ 战略咽喉</span><span style="color:#c084fc">◌ 富矿争夺带</span><span style="color:#ef4444">● 封锁/交战</span><span>▲ 舰队与航线</span>',
    };
    el.innerHTML = `${legends[mapOverlay] || ''} ${repStr ? `<span style="opacity:.4">|</span> ${repStr}` : ''}`;
  }

  function renderMapDrawer(ctx) {
    const drawerEl = stageEl.querySelector('[data-lord-map-drawer]');
    if (!drawerEl) return;
    const sys = selectedSystemId ? ctx.systemsMap.get(selectedSystemId) : null;
    if (!sys) {
      drawerEl.innerHTML = `<div class="v2-card"><div class="v2-card-title">御前星系奏报</div><div class="v2-empty">点击左侧星图中的任意星系，检阅行星、矿脉、舰队与颁布领主诏令。</div></div>`;
      return;
    }

    const owner = sys.owner_polity ? ctx.politiesMap.get(sys.owner_polity) : null;
    const isMine = sys.owner_polity === ctx.myPolityId;
    const isNeutral = !sys.owner_polity;
    const hop = ctx.hopsMap.get(sys.id);
    const planets = (sys.planet_ids || []).map((pid) => ctx.planetsMap.get(pid)).filter(Boolean);
    const sysFleets = ctx.myFleets.filter((f) => f.system_id === sys.id);
    const foreignPolity = !isMine && sys.owner_polity ? owner : null;
    const dipState = foreignPolity
      ? parseDiplomacy(foreignPolity.diplomacy_with_player ?? ctx.myPolity?.diplomacy?.[foreignPolity.id])
      : null;

    drawerEl.innerHTML = `
      <div class="v2-card">
        <div class="v2-card-title">
          <span>✦ ${escapeHtml(sys.name || sys.id)}</span>
          <span class="v2-pill ${isMine ? 'v2-pill-gold' : isNeutral ? 'v2-pill' : 'v2-pill-danger'}">${isMine ? '皇家领土' : isNeutral ? '无主星域' : escapeHtml(owner?.name || sys.owner_polity)}</span>
        </div>
        <div class="v2-stat-grid" style="margin-bottom:10px">
          <div class="v2-stat-box"><span>恒星类型</span><strong>${escapeHtml(sys.star_class || 'G')} 型</strong></div>
          <div class="v2-stat-box"><span>首都航道距</span><strong>${hop != null ? `${hop} 跳` : '未连通'}</strong></div>
          <div class="v2-stat-box"><span>直辖征税效率</span><strong class="v2-gold">${hop != null ? `${Math.round(directRuleEffBp(hop) / 100)}%` : '--'}</strong></div>
          <div class="v2-stat-box"><span>星堡耐久</span><strong>${fmt(sys.starbase_hp)}/${fmt(sys.starbase_max_hp)}</strong></div>
        </div>
        <div class="v2-row" style="margin-bottom:10px">
          ${sys.is_chokepoint ? '<span class="v2-pill v2-pill-gold">◆ 战略咽喉</span>' : ''}
          ${sys.is_contested_frontier ? '<span class="v2-pill v2-pill-purple">✦ 富矿争夺带</span>' : ''}
          ${sys.blockaded_days > 0 ? `<span class="v2-wax-seal">⛔ 封锁 ${sys.blockaded_days} 日</span>` : ''}
          ${sys.occupied_by ? `<span class="v2-wax-seal">⚔ 被占领</span>` : ''}
        </div>

        <div class="v2-col" style="gap:8px;padding-top:8px;border-top:1px solid var(--v2-border)">
          ${isNeutral ? `<button type="button" class="v2-btn v2-btn-primary" data-cmd="claim_system" data-sys="${escapeHtml(sys.id)}">⚜ 宣称星系主权 (建前哨星堡)</button>` : ''}
          ${ctx.myFleets.length > 0 ? `
            <div class="v2-row">
              <select class="v2-select" style="flex:1" data-dispatch-fleet>
                ${ctx.myFleets.map((f) => `<option value="${escapeHtml(f.id)}">${escapeHtml(f.name)} (${f.ship_ids?.length || 0}舰 · ${escapeHtml(ctx.systemsMap.get(f.system_id)?.name || f.system_id)})</option>`).join('')}
              </select>
              <button type="button" class="v2-btn v2-btn-sm" data-action="dispatch-fleet" data-dest="${escapeHtml(sys.id)}">调遣进驻</button>
            </div>
          ` : ''}
          ${foreignPolity ? `
            <div class="v2-between" style="padding:8px;border-radius:7px;background:rgba(185,28,28,0.12);border:1px solid rgba(212,168,79,0.28)">
              <div>
                <div style="font-size:12px;font-weight:700">${escapeHtml(foreignPolity.name)}</div>
                <span class="${dipState.cls}" style="margin-top:3px">${dipState.label}</span>
              </div>
              <div class="v2-row">
                ${dipState.key !== 'war' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-diplomacy="declare_war" data-target="${escapeHtml(foreignPolity.id)}">宣战</button>` : `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-diplomacy="offer_peace" data-target="${escapeHtml(foreignPolity.id)}">议和</button>`}
                ${dipState.key === 'peace' ? `<button type="button" class="v2-btn v2-btn-sm" data-diplomacy="trade_pact" data-target="${escapeHtml(foreignPolity.id)}">通商</button>` : ''}
              </div>
            </div>
          ` : ''}
        </div>
      </div>

      <div class="v2-card">
        <div class="v2-card-title"><span>行星与矿脉清单</span><span class="v2-mono v2-muted">${planets.length} 颗</span></div>
        ${planets.length === 0 ? '<div class="v2-empty">本星系为深空航标，无行星天体。</div>' : planets.map((p) => {
          const stg = parseStage(p.stage);
          const govRec = ctx.govPlanetsMap.get(p.id);
          const govInfo = govRec ? parseGov(govRec) : p.governance_mode ? parseGov(p.governance_mode) : null;
          const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);
          const canColonize = isMine && p.habitable && stg.kind === 'claimed';
          return `
            <div style="padding:10px;border-radius:8px;background:rgba(0,0,0,0.26);border:1px solid var(--v2-border);margin-bottom:8px">
              <div class="v2-between">
                <strong>${escapeHtml(p.name || p.id)}</strong>
                <span class="v2-pill ${stg.kind === 'operational' ? 'v2-pill-good' : 'v2-pill-gold'}">${stg.label}</span>
              </div>
              <div class="v2-row v2-muted" style="font-size:11.5px;margin-top:4px">
                <span>${escapeHtml(p.planet_class || '类地')}</span>
                <span>· ${p.habitable ? '宜居' : '非宜居'}</span>
                <span>· 人口 <b class="v2-mono" style="color:var(--v2-ink)">${fmt(num(p.population) * 10)}</b></span>
                ${govInfo ? `<span>· ${govInfo.label}</span>` : ''}
              </div>
              ${stg.kind === 'operational' ? `
                <div class="v2-row" style="font-size:11px;margin-top:5px">
                  <span class="v2-pill">稳定 ${fmtBp(p.stability_bp)}</span>
                  <span class="v2-pill">幸福 ${fmtBp(p.happiness_bp)}</span>
                  <span class="v2-pill ${num(p.crime_bp) > 2500 ? 'v2-pill-danger' : ''}">犯罪 ${fmtBp(p.crime_bp)}</span>
                </div>
              ` : ''}
              ${canColonize ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" style="margin-top:7px;width:100%" data-cmd="colonize_planet" data-planet="${escapeHtml(p.id)}">🏛 派遣殖民团建城 (12月完工)</button>` : ''}
              ${deps.length ? `
                <div class="v2-col" style="margin-top:7px;gap:5px">
                  ${deps.map((d) => `
                    <div class="v2-between" style="font-size:11.5px;padding:5px 7px;border-radius:6px;background:rgba(212,168,79,0.06)">
                      <span>⛏ <b>${escapeHtml(d.resource_id)}</b> · 品位 <b class="v2-gold">${(num(d.richness_bp, 10000) / 10000).toFixed(2)}x</b> · 产能 ${fmt(d.base_capacity)}/月</span>
                      ${d.concession_id ? '<span class="v2-pill v2-pill-cyan">已特许</span>' : (isMine ? `<button type="button" class="v2-btn v2-btn-sm" data-quick-auction="${escapeHtml(d.id)}">挂牌拍卖</button>` : '<span class="v2-muted">官营</span>')}
                    </div>
                  `).join('')}
                </div>
              ` : ''}
            </div>
          `;
        }).join('')}
      </div>

      ${sysFleets.length ? `
        <div class="v2-card">
          <div class="v2-card-title"><span>驻泊皇家舰队</span><span class="v2-mono">${sysFleets.length} 支</span></div>
          ${sysFleets.map((f) => `<div class="v2-between" style="font-size:12px;padding:5px 0"><strong>${escapeHtml(f.name)}</strong><span class="v2-mono">${f.ship_ids?.length || 0} 艘 · ${DOCTRINE_LABELS[f.doctrine] || f.doctrine}</span></div>`).join('')}
        </div>
      ` : ''}
    `;
  }

  // ==================== TAB 2: CK3 IMPERIAL COURT ====================
  function renderCourtTab(ctx) {
    const tenureMonths = (num(ctx.gov.lord_tenure_ema_milli, 24000) / 1000).toFixed(1);
    const olsonRisk = Number(tenureMonths) < 12;
    const tyrannyBp = num(ctx.gov.tyranny_bp, 0);

    const sortedPlanets = [...ctx.ownedPlanets].sort((a, b) => {
      const ha = ctx.govPlanetsMap.get(a.id)?.effective_hops ?? ctx.hopsMap.get(a.system_id) ?? 99;
      const hb = ctx.govPlanetsMap.get(b.id)?.effective_hops ?? ctx.hopsMap.get(b.system_id) ?? 99;
      return ha - hb;
    });

    stageEl.innerHTML = `
      <div class="v2-section-banner">
        <div>
          <h2>⚜ 帝国宫廷 · 封臣议事厅与御史台</h2>
          <p>近畿直辖集权，中环分封世袭贵族长远耕耘，远疆流官镇守或矿权外包。谨防“换代即变天”与频繁罢官引发的流寇式掠夺。</p>
        </div>
        <div class="v2-row">
          <span class="v2-pill ${olsonRisk ? 'v2-pill-danger' : 'v2-pill-gold'}">奥尔森任期视界 H = ${tenureMonths} 月 ${olsonRisk ? '⚠ 换官过频·贪腐暴涨' : '· 稳健'}</span>
          <span class="v2-pill ${tyrannyBp > 0 ? 'v2-wax-seal' : 'v2-pill-good'}">暴政值 ${fmtBp(tyrannyBp)}${ctx.gov.tyranny_months_left ? ` (${ctx.gov.tyranny_months_left}月)` : ''}</span>
        </div>
      </div>

      <!-- Owned Planets Governance Distance Table -->
      <div class="v2-card">
        <div class="v2-card-title">
          <span>领土行星治理与距离衰减总览（按首都航道跳数 d 排序）</span>
          <span class="v2-muted" style="font-size:12px">直辖效率 = max(25%, 100% − 9d − d²)</span>
        </div>
        <div class="v2-table-wrap">
          <table class="v2-table">
            <thead>
              <tr>
                <th>行星 / 星系</th>
                <th>跳数 d</th>
                <th>直辖效率 vs 行政费</th>
                <th>当前体制</th>
                <th>上月毛税 / 实收 / 行政费</th>
                <th>宫廷诏令</th>
              </tr>
            </thead>
            <tbody>
              ${sortedPlanets.length === 0 ? '<tr><td colspan="6" class="v2-muted" style="text-align:center">暂无已掌控行星</td></tr>' : sortedPlanets.map((p) => {
                const rec = ctx.govPlanetsMap.get(p.id);
                const d = rec?.effective_hops ?? rec?.cached_hops ?? ctx.hopsMap.get(p.system_id) ?? 0;
                const effBp = directRuleEffBp(d);
                const govInfo = parseGov(rec || p.governance_mode);
                const isCapital = p.id === ctx.myPolity?.capital_planet_id;
                const canDelegate = !isCapital && (govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy');
                const expanded = openGovFormPlanet.has(p.id);
                return `
                  <tr>
                    <td><strong>${escapeHtml(p.name)}</strong><div class="v2-muted" style="font-size:11px">${escapeHtml(ctx.systemsMap.get(p.system_id)?.name || p.system_id)} · 人口 ${fmt(num(p.population) * 10)}</div></td>
                    <td><span class="v2-pill ${d <= 1 ? 'v2-pill-good' : d <= 3 ? 'v2-pill-gold' : 'v2-pill-danger'}">d = ${d}</span></td>
                    <td>
                      <div class="v2-mono">${Math.round(effBp / 100)}% 效率</div>
                      <div class="v2-bar" style="width:105px;margin-top:3px"><div class="v2-bar-fill ${effBp >= 7500 ? 'is-gold' : effBp >= 5000 ? 'is-warn' : 'is-danger'}" style="width:${Math.round(effBp / 100)}%"></div></div>
                    </td>
                    <td><span class="v2-pill ${govInfo.mode === 'feudal_fief' ? 'v2-pill-purple' : govInfo.mode === 'appointed_gov' ? 'v2-pill-cyan' : govInfo.mode === 'revolt' ? 'v2-wax-seal' : 'v2-pill-gold'}">${isCapital ? '👑 帝国首都直辖' : govInfo.label}</span></td>
                    <td class="v2-mono">${fmt(rec?.last_tax_gross, 1)} / <b class="v2-good">${fmt(rec?.last_tax_remitted, 1)}</b> / <span class="v2-warn">${fmt(rec?.last_admin_cost, 1)}</span></td>
                    <td>
                      ${isCapital ? '<span class="v2-muted" style="font-size:11.5px">皇家直属母星</span>' : canDelegate ? `
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-toggle-gov-form="${escapeHtml(p.id)}">${expanded ? '收起委任' : '分封 / 委派总督'}</button>
                      ` : `<span class="v2-muted" style="font-size:11.5px">见下方封臣/总督卡管理</span>`}
                    </td>
                  </tr>
                  ${expanded && canDelegate ? `
                    <tr>
                      <td colspan="6" style="background:rgba(212,168,79,0.06);padding:12px">
                        <div class="v2-grid-2">
                          <form class="v2-col" data-form-enfeoff="${escapeHtml(p.id)}" style="padding:10px;border-radius:8px;border:1px solid rgba(168,85,247,0.35);background:rgba(16,10,26,0.8)">
                            <strong style="color:#d8b4fe">🛡 册封世袭贵族（长期深耕 · 跨代风险）</strong>
                            <div class="v2-row">
                              <input class="v2-input" name="house_name" value="${escapeHtml(p.name)}氏族" placeholder="家族封号" style="flex:1" required>
                              <input class="v2-input v2-mono" name="due_bp" type="number" min="1500" max="6000" step="1" value="3500" style="width:92px" title="上贡比例 bp">
                              <input class="v2-input v2-mono" name="seed_grant" type="number" min="0" max="10000" step="any" value="500" style="width:92px" title="启动封地金">
                            </div>
                            <div class="v2-between">
                              <small class="v2-muted">上贡 bp (3500=35%) · 启动金由国库实付</small>
                              <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">颁布分封诏书</button>
                            </div>
                          </form>
                          <form class="v2-col" data-form-appoint="${escapeHtml(p.id)}" style="padding:10px;border-radius:8px;border:1px solid rgba(56,189,248,0.35);background:rgba(10,16,28,0.8)">
                            <strong style="color:#7dd3fc">📜 委派流官总督（当代高忠 · 须防贪墨）</strong>
                            <div class="v2-row">
                              <select class="v2-select" name="candidate_id" style="flex:1" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
                                ${ctx.candidates.length === 0 ? '<option value="">吏部候选池暂空</option>' : ctx.candidates.map((c) => `<option value="${escapeHtml(c.id)}">${escapeHtml(c.name)} · 能力${fmtBp(c.ability_bp)} · 「${escapeHtml(c.trait_hint)}」 · 俸禄${fmt(c.expected_salary)}</option>`).join('')}
                              </select>
                              <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${ctx.candidates.length === 0 ? 'disabled' : ''}>钦点赴任</button>
                            </div>
                            <small class="v2-muted">候选池仅显评语，真实贪欲须靠御史审计或公司举报揭示</small>
                          </form>
                        </div>
                      </td>
                    </tr>
                  ` : ''}
                `;
              }).join('')}
            </tbody>
          </table>
        </div>
      </div>

      <!-- Noble Houses Grid -->
      <div class="v2-card">
        <div class="v2-card-title">
          <span>👑 世袭贵族封臣 (${ctx.houses.length} 家)</span>
          <span class="v2-muted" style="font-size:12px">换代即变天：每代家督传承忠诚按 0.78× 阶梯衰减；忠诚 &lt; 45% 将转向扩军购舰</span>
        </div>
        ${ctx.houses.length === 0 ? '<div class="v2-empty">尚未册封世袭贵族。可在上方对 2–4 跳边疆宜居星颁布分封诏书，换取免行政费的长期基建增殖。</div>' : `
          <div class="v2-grid-2">
            ${ctx.houses.map((h) => {
              const stance = parseStance(h);
              const loyPct = Math.max(0, Math.min(100, Math.round(num(h.loyalty_bp, 0) / 100)));
              const danger = stance.key === 'defiant' || stance.key === 'ultimatum' || stance.key === 'revolting';
              const planetName = ctx.planetsMap.get(h.planet_id)?.name || h.planet_id;
              return `
                <div class="v2-house-card ${danger ? 'is-danger' : ''}">
                  <div class="v2-heraldry-header">
                    ${heraldicShieldSvg(h)}
                    <div style="flex:1;min-width:0">
                      <div class="v2-between">
                        <strong class="v2-serif" style="font-size:15px;color:#f6dc9b">${escapeHtml(h.name)}</strong>
                        <span class="${stance.cls}">${stance.label}</span>
                      </div>
                      <div class="v2-muted" style="font-size:12px;margin-top:2px">
                        家督：<b>${escapeHtml(h.head_name)}</b> · 第 <b class="v2-gold">${num(h.generation, 1)}</b> 代 (已传承 ${num(h.handovers_completed, 0)} 次) · 封地 ${escapeHtml(planetName)}
                      </div>
                    </div>
                  </div>
                  <div>
                    <div class="v2-between" style="font-size:11.5px;margin-bottom:4px">
                      <span>家族忠诚度</span>
                      <strong class="v2-mono ${loyPct >= 55 ? 'v2-good' : loyPct >= 35 ? 'v2-warn' : 'v2-danger'}">${loyPct}% (${num(h.loyalty_bp)} bp)</strong>
                    </div>
                    <div class="v2-bar v2-bar-lg"><div class="v2-bar-fill ${loyPct >= 55 ? 'is-good' : loyPct >= 35 ? 'is-warn' : 'is-danger'}" style="width:${loyPct}%"></div></div>
                  </div>
                  <div class="v2-row" style="font-size:11.5px">
                    <span class="v2-pill">上月留存 ${fmt(h.last_monthly_retention, 1)}</span>
                    ${num(h.tax_arrears) > 0 ? `<span class="v2-pill v2-pill-danger">抗税欠缴 ${fmt(h.tax_arrears, 1)}</span>` : ''}
                    ${h.fleet_id ? '<span class="v2-pill v2-pill-warn">⚔ 拥私兵舰队</span>' : ''}
                    <span class="v2-muted">已怀柔 ${num(h.appease_count, 0)} 次</span>
                  </div>
                  <div class="v2-between" style="padding-top:8px;border-top:1px solid rgba(212,168,79,0.18)">
                    <div class="v2-row">
                      <input type="number" class="v2-input v2-mono" data-appease-gift="${escapeHtml(h.id)}" value="300" min="10" step="any" style="width:82px" title="赐金数额">
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-action="appease-house" data-house="${escapeHtml(h.id)}">赐金怀柔</button>
                    </div>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-action="revoke-house" data-house="${escapeHtml(h.id)}" title="无罪削藩将触发全贵族 -15% 暴政 36 月，忠诚<60% 将当场下达最后通牒">削藩收回</button>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>

      <!-- Governors & Candidate Pool -->
      <div class="v2-grid-2">
        <div class="v2-card">
          <div class="v2-card-title"><span>📜 在任流官总督与御史台审计 (${ctx.governors.length} 位)</span></div>
          ${ctx.governors.length === 0 ? '<div class="v2-empty">尚未委派流官总督。适合镇守极远矿星与战略要塞。</div>' : `
            <div class="v2-col">
              ${ctx.governors.map((g) => {
                const pName = ctx.planetsMap.get(g.planet_id)?.name || g.planet_id;
                const proven = num(g.proven_illicit, 0);
                const evidencePct = Math.min(100, Math.round((proven / 300) * 100));
                const revealedSkim = g.audited_last_month_skim != null || g.audited_estate_balance != null;
                return `
                  <div class="v2-gov-card">
                    <div class="v2-between">
                      <div>
                        <strong style="color:#7dd3fc">${escapeHtml(g.name)}</strong>
                        <span class="v2-muted" style="font-size:12px"> · 镇守 ${escapeHtml(pName)}</span>
                      </div>
                      <span class="v2-pill v2-pill-cyan">能力 ${fmtBp(g.ability_bp)} · 任期 第${g.appointed_month}–${g.term_end_month}月</span>
                    </div>
                    <div>
                      <div class="v2-between" style="font-size:11.5px;margin-bottom:3px">
                        <span>御史台已查实贪墨证据 (可抄家追缴 65%)</span>
                        <strong class="v2-mono ${proven > 0 ? 'v2-warn' : 'v2-muted'}">${fmt(proven, 1)} 信用</strong>
                      </div>
                      <div class="v2-bar"><div class="v2-bar-fill ${proven >= 150 ? 'is-danger' : 'is-warn'}" style="width:${evidencePct}%"></div></div>
                    </div>
                    ${revealedSkim ? `
                      <div class="v2-row" style="font-size:11px;color:#fcd34d">
                        <span>🔍 审计密报（滞后1月揭示）：上月截留 <b class="v2-mono">${fmt(g.audited_last_month_skim, 1)}</b> · 累计 <b class="v2-mono">${fmt(g.audited_cumulative_skim, 1)}</b> · 私产余额 <b class="v2-mono">${fmt(g.audited_estate_balance, 1)}</b></span>
                      </div>
                    ` : ''}
                    <div class="v2-between" style="margin-top:4px">
                      <div class="v2-row">
                        <button type="button" class="v2-btn v2-btn-sm" data-action="audit-planet" data-planet="${escapeHtml(g.planet_id)}">🔍 派员审计 (150)</button>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-action="purge-governor" data-planet="${escapeHtml(g.planet_id)}" ${proven <= 0 ? 'title="尚无查实证据，强行抄家收益低或无效"' : ''}>⚖ 反腐抄家</button>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-action="dismiss-governor" data-planet="${escapeHtml(g.planet_id)}">罢免换官</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          `}
        </div>

        <div class="v2-card">
          <div class="v2-card-title"><span>🏛 吏部流官候选池 (${ctx.candidates.length} 名)</span><span class="v2-muted" style="font-size:11.5px">每 6 月刷新</span></div>
          ${ctx.candidates.length === 0 ? '<div class="v2-empty">当前候选池已空，待下轮科举/举荐刷新。</div>' : `
            <div class="v2-col">
              ${ctx.candidates.map((c) => `
                <div class="v2-between" style="padding:9px 11px;border-radius:8px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
                  <div>
                    <strong>${escapeHtml(c.name)}</strong>
                    <span class="v2-pill v2-pill-gold" style="margin-left:6px">${escapeHtml(c.trait_hint || '品行待察')}</span>
                    <div class="v2-muted" style="font-size:11.5px;margin-top:2px">政务能力 <b class="v2-mono">${fmtBp(c.ability_bp)}</b> · 要求月俸 <b class="v2-mono">${fmt(c.expected_salary, 1)}</b></div>
                  </div>
                  <span class="v2-muted" style="font-size:11px">在上表选择行星委派</span>
                </div>
              `).join('')}
            </div>
          `}
        </div>
      </div>
    `;
  }

  // ==================== TAB 3: VICTORIA 3 TREASURY & CUSTOMS ====================
  function renderTreasuryTab(ctx) {
    const fiscal = ctx.fiscal || {};
    const curPoll = fiscal.poll_tax_tier || 'medium';
    const consGoods = new Set(Array.isArray(fiscal.consumption_tax_goods) ? fiscal.consumption_tax_goods : []);
    const tariffs = ctx.tariffsByRes || {};
    const bondIssued = num(fiscal.war_bonds_issued ?? ctx.myPolity?.war_bonds_issued, 0);
    const bondCap = num(fiscal.war_bond_cap ?? ctx.myPolity?.war_bond_cap, 10000);
    const bondPct = bondCap > 0 ? Math.min(100, Math.round((bondIssued / bondCap) * 100)) : 0;

    // State-operated planets (not fully franchised or still managed)
    const statePlanets = ctx.ownedPlanets.filter((p) => {
      const rec = ctx.govPlanetsMap.get(p.id);
      const mode = parseGov(rec || p.governance_mode).mode;
      return mode !== 'revolt';
    });

    stageEl.innerHTML = `
      <div class="v2-section-banner">
        <div>
          <h2>⚖ 皇家财政部与海关总署（维多利亚 3 税关引擎）</h2>
          <p>调节分层税制平衡国库与民心；通过商品进/出口关税矩阵左右垄断公司采购成本；统筹官营星球资源的战略储运、内销、出口与矿权发包。</p>
        </div>
        <div class="v2-row">
          <form class="v2-row" data-form-war-bond>
            <input class="v2-input v2-mono" name="amount" type="number" value="1500" min="100" step="any" style="width:95px" title="发行战争债券金额">
            <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">发行战争债券</button>
          </form>
        </div>
      </div>

      <div class="v2-grid-4">
        <div class="v2-stat-box"><span>皇家国库现金</span><strong class="v2-gold">${fmt(ctx.treasury, 1)}</strong></div>
        <div class="v2-stat-box"><span>上月税收实入</span><strong class="v2-good">+${fmt(fiscal.last_monthly_tax_revenue ?? ctx.myPolity?.last_monthly_tax_revenue, 1)}</strong></div>
        <div class="v2-stat-box"><span>上月海关关税净入</span><strong class="v2-cyan">+${fmt(fiscal.last_monthly_tariff_revenue ?? ctx.myPolity?.last_monthly_tariff_revenue, 1)}</strong></div>
        <div class="v2-stat-box">
          <span>战争债券额度 (${bondPct}%)</span>
          <strong class="${bondPct > 80 ? 'v2-danger' : ''}">${fmt(bondIssued)} / ${fmt(bondCap)}</strong>
        </div>
      </div>

      <!-- Poll Tax & Consumption Tax -->
      <div class="v2-grid-2">
        <div class="v2-card">
          <div class="v2-card-title"><span>👑 人头 / 土地分层税率</span><span class="v2-pill v2-pill-gold">即时生效</span></div>
          <div class="v2-seg" style="width:100%">
            ${POLL_TIERS.map((t) => `
              <button type="button" class="${curPoll === t.id ? 'is-active' : ''}" data-set-poll-tax="${t.id}">
                <div>${t.label} ${t.rate}</div>
                <small style="opacity:.75;font-size:10px">民心 ${t.happy}</small>
              </button>
            `).join('')}
          </div>
          <div class="v2-between" style="margin-top:12px;padding-top:10px;border-top:1px solid var(--v2-border)">
            <span class="v2-muted" style="font-size:12px">对公司月度科研补贴 (由国库实付)：<b class="v2-mono" style="color:var(--v2-ink)">${fmt(fiscal.rd_monthly_subsidy, 0)}/月</b></span>
            <form class="v2-row" data-form-rd-subsidy>
              <input class="v2-input v2-mono" name="amount" type="number" min="0" step="any" value="${Math.round(num(fiscal.rd_monthly_subsidy, 0))}" style="width:90px">
              <button type="submit" class="v2-btn v2-btn-sm">调整补贴</button>
            </form>
          </div>
        </div>

        <div class="v2-card">
          <div class="v2-card-title"><span>🍷 精准商品消费税 (+10% 国内消费抽税)</span></div>
          <div class="v2-row" style="gap:10px">
            ${[
              { id: 'consumer_goods', name: '民用消费品', hint: '税基最广，略压幸福度' },
              { id: 'food', name: '战略粮食', hint: '刚性税收，高税易生民怨' },
              { id: 'luxury_goods', name: '贵族奢侈品', hint: '精准向高收入阶层征税' },
            ].map((g) => {
              const on = consGoods.has(g.id);
              return `
                <button type="button" class="v2-btn ${on ? 'v2-btn-primary' : ''}" style="flex:1;flex-direction:column;align-items:flex-start;padding:10px 12px" data-toggle-cons="${g.id}" data-enabled="${on ? 'false' : 'true'}">
                  <span>${on ? '✓ 已开征' : '○ 未征收'} · ${g.name}</span>
                  <small style="font-weight:400;opacity:.78">${g.hint}</small>
                </button>
              `;
            }).join('')}
          </div>
        </div>
      </div>

      <!-- Import / Export Tariff Matrix -->
      <div class="v2-card">
        <div class="v2-card-title">
          <span>⚓ 商品进/出口关税矩阵（国内市场 vs 国际贸易门传导）</span>
          <span class="v2-muted" style="font-size:12px">提高进口关税迫使公司转购国内原料；提高出口关税锁定军工战略物资留存</span>
        </div>
        <div class="v2-table-wrap">
          <table class="v2-table">
            <thead>
              <tr>
                <th>战略物资</th>
                <th>国内价 (0关税)</th>
                <th>国际基准价</th>
                <th>进口政策 (影响公司进口买价)</th>
                <th>出口政策 (影响公司出口净收)</th>
                <th>公司国际到岸买入价</th>
              </tr>
            </thead>
            <tbody>
              ${COMMODITY_META.map((c) => {
                const cfg = tariffs[c.id] || { import_policy: 'balanced', export_policy: 'balanced', import_bp: 1000, export_bp: 1000 };
                const mRow = ctx.marketRowsMap.get(c.id);
                const pDom = num(mRow?.domestic_price ?? ctx.domMarket?.prices?.[c.id], 2.0);
                const pIntl = num(mRow?.international_price ?? ctx.intlMarket?.prices?.[c.id], 2.2);
                const impBp = num(cfg.import_bp, 1000);
                const landed = mRow?.corp_landed_import_price != null
                  ? num(mRow.corp_landed_import_price)
                  : pIntl * (10000 + impBp) / 10000 + num(fiscal.shipping_cost_per_hop_milli, 120) / 1000;
                return `
                  <tr>
                    <td><strong>${c.name}</strong> <span class="v2-mono v2-muted" style="font-size:11px">${c.id}</span></td>
                    <td class="v2-mono v2-good">${fmt(pDom, 2)}</td>
                    <td class="v2-mono">${fmt(pIntl, 2)}</td>
                    <td>
                      <div class="v2-seg">
                        ${TARIFF_POLICIES.map((pol) => `
                          <button type="button" class="${cfg.import_policy === pol.id ? 'is-active' : ''}"
                            data-tariff-res="${c.id}" data-tariff-imp="${pol.id}" data-tariff-exp="${cfg.export_policy || 'balanced'}">
                            ${pol.label} ${pol.imp}
                          </button>
                        `).join('')}
                      </div>
                    </td>
                    <td>
                      <div class="v2-seg">
                        ${TARIFF_POLICIES.map((pol) => `
                          <button type="button" class="${cfg.export_policy === pol.id ? 'is-active' : ''}"
                            data-tariff-res="${c.id}" data-tariff-imp="${cfg.import_policy || 'balanced'}" data-tariff-exp="${pol.id}">
                            ${pol.label} ${pol.exp}
                          </button>
                        `).join('')}
                      </div>
                    </td>
                    <td class="v2-mono ${landed > pDom ? 'v2-warn' : 'v2-cyan'}">${fmt(landed, 2)}</td>
                  </tr>
                `;
              }).join('')}
            </tbody>
          </table>
        </div>
      </div>

      <!-- 4-Way Planetary Resource Routing -->
      <div class="v2-card">
        <div class="v2-card-title">
          <span>📦 官营星球资源四路流向控制（储运仓库 / 投放内销 / 外销创汇 / 挂牌交公司开采）</span>
        </div>
        ${statePlanets.length === 0 ? '<div class="v2-empty">暂无可调配的官营资源行星。</div>' : `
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
              const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);

              return `
                <div style="padding:13px;border-radius:9px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border)" data-routing-card="${escapeHtml(p.id)}">
                  <div class="v2-between" style="margin-bottom:8px">
                    <strong>${escapeHtml(p.name)}</strong>
                    <select class="v2-select" data-route-depot="${escapeHtml(p.id)}" title="战略储运目标仓库节点">
                      ${ctx.ownedSystems.map((s) => `<option value="${escapeHtml(s.id)}" ${draft.depot_system_id === s.id ? 'selected' : ''}>仓库：${escapeHtml(s.name)}</option>`).join('')}
                    </select>
                  </div>
                  <div class="v2-stacked-bar" style="margin-bottom:8px">
                    <div class="v2-stacked-seg" style="width:${sPct}%;background:#d4a84f" title="战略储运 ${sPct}%"></div>
                    <div class="v2-stacked-seg" style="width:${dPct}%;background:#34d399" title="投放国内市场 ${dPct}%"></div>
                    <div class="v2-stacked-seg" style="width:${ePct}%;background:#38bdf8" title="外销国际市场 ${ePct}%"></div>
                  </div>
                  <div class="v2-col" style="gap:6px;font-size:12px">
                    <label class="v2-between">
                      <span style="color:#f2cf7e">① 战略储运至仓库：<b class="v2-mono">${sPct}%</b></span>
                      <input type="range" class="v2-range" style="width:150px" min="0" max="100" step="5" value="${sPct}" data-route-slider="store" data-planet="${escapeHtml(p.id)}">
                    </label>
                    <label class="v2-between">
                      <span style="color:#6ee7b7">② 投放国内市场 (压原料价)：<b class="v2-mono">${dPct}%</b></span>
                      <input type="range" class="v2-range" style="width:150px" min="0" max="100" step="5" value="${dPct}" data-route-slider="domestic" data-planet="${escapeHtml(p.id)}">
                    </label>
                    <div class="v2-between">
                      <span style="color:#7dd3fc">③ 外销国际市场 (赚外汇)：<b class="v2-mono">${ePct}%</b></span>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-apply-routing="${escapeHtml(p.id)}">颁布配流令</button>
                    </div>
                  </div>

                  ${deps.length ? `
                    <div style="margin-top:10px;padding-top:8px;border-top:1px solid var(--v2-border)">
                      <div class="v2-muted" style="font-size:11px;margin-bottom:5px">④ 发包特许开采权（交公司自采自用，免行政费收矿税）：</div>
                      ${deps.map((dep) => {
                        const isOpenForm = openAuctionDepositId === dep.id;
                        return `
                          <div class="v2-between" style="font-size:11.5px;padding:4px 0">
                            <span>⛏ <b>${escapeHtml(dep.resource_id)}</b> · 品位 ${(num(dep.richness_bp, 10000) / 10000).toFixed(2)}x · 储量 ${fmt(dep.remaining_reserve)}</span>
                            ${dep.concession_id ? '<span class="v2-pill v2-pill-cyan">已发包特许</span>' : `<button type="button" class="v2-btn v2-btn-sm" data-open-auction="${escapeHtml(dep.id)}">${isOpenForm ? '取消' : '挂牌拍卖'}</button>`}
                          </div>
                          ${isOpenForm && !dep.concession_id ? `
                            <form class="v2-row" data-form-auction="${escapeHtml(dep.id)}" style="margin-top:5px;padding:7px;border-radius:6px;background:rgba(212,168,79,0.08)">
                              <input class="v2-input v2-mono" name="term_months" type="number" value="60" min="24" max="120" step="1" style="width:66px" title="租期(月)">
                              <input class="v2-input v2-mono" name="min_upfront" type="number" value="400" min="50" step="any" style="width:76px" title="最低首付">
                              <input class="v2-input v2-mono" name="royalty_bp" type="number" value="2200" min="1500" max="3500" step="1" style="width:76px" title="矿税bp (2200=22%)">
                              <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">确认挂牌</button>
                            </form>
                          ` : ''}
                        `;
                      }).join('')}
                    </div>
                  ` : ''}
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>
    `;
  }

  // ==================== TAB 4: WAR ROOM ====================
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

    stageEl.innerHTML = `
      <div class="v2-section-banner">
        <div>
          <h2>⚔ 枢密军务院 · 兵员守恒与舰队配员</h2>
          <p>人口严格守恒：征召需 60 天训练入预备役，复员 30 天全额回流民口；主力舰需 ≥40% 小型舰护屏；单舰配员效率按 g(x) = x² 结算（x &lt; 50% 禁航）。</p>
        </div>
        <div class="v2-row">
          <span class="v2-pill v2-pill-gold">总在籍人口 ${fmt(totCiv + totTrain + totRes + totDemob + totShip)}</span>
          <span class="v2-pill v2-pill-cyan">海军预备役 ${fmt(totRes)}</span>
          <span class="v2-pill ${ctx.battles.length ? 'v2-wax-seal' : 'v2-pill-good'}">${ctx.battles.length ? `⚔ 激战中 (${ctx.battles.length})` : '战线平息'}</span>
        </div>
      </div>

      <!-- Population Conservation Bar -->
      <div class="v2-card">
        <div class="v2-card-title">
          <span>👥 帝国人口守恒总账（宪章保护公司船坞豁免工位 ${fmtBp(reservedBp)}）</span>
        </div>
        <div class="v2-stacked-bar" style="height:18px;margin-bottom:10px">
          <div class="v2-stacked-seg" style="width:${(freeCiv / grandPop) * 100}%;background:#64748b" title="可用民口 ${freeCiv}"></div>
          <div class="v2-stacked-seg" style="width:${(reservedCorp / grandPop) * 100}%;background:#38bdf8" title="公司豁免工位 ${reservedCorp}"></div>
          <div class="v2-stacked-seg" style="width:${(totTrain / grandPop) * 100}%;background:#f59e0b" title="60日新兵训练 ${totTrain}"></div>
          <div class="v2-stacked-seg" style="width:${(totRes / grandPop) * 100}%;background:#34d399" title="海军预备役 ${totRes}"></div>
          <div class="v2-stacked-seg" style="width:${(totShip / grandPop) * 100}%;background:#d4a84f" title="在舰官兵 ${totShip}"></div>
          <div class="v2-stacked-seg" style="width:${(totDemob / grandPop) * 100}%;background:#a855f7" title="30日复员回流 ${totDemob}"></div>
        </div>
        <div class="v2-row" style="font-size:12px;margin-bottom:12px">
          <span><b style="color:#94a3b8">■</b> 民用劳动力 ${fmt(freeCiv)}</span>
          <span><b style="color:#38bdf8">■</b> 公司豁免工位 ${fmt(reservedCorp)}</span>
          <span><b style="color:#f59e0b">■</b> 新兵训练 ${fmt(totTrain)}</span>
          <span><b style="color:#34d399">■</b> 海军预备役 ${fmt(totRes)}</span>
          <span><b style="color:#d4a84f">■</b> 在舰官兵 ${fmt(totShip)}</span>
          <span><b style="color:#a855f7">■</b> 复员回流 ${fmt(totDemob)}</span>
        </div>

        <div class="v2-grid-2">
          ${ctx.ownedPlanets.map((p) => {
            const pool = ctx.popPoolsMap.get(p.id) || {};
            const civ = num(pool.civilian_persons, num(p.population) * 10);
            const res = num(pool.naval_reserve_persons, 0);
            const maxDraft = num(pool.monthly_draft_cap, Math.max(10, Math.floor((civ * num(ctx.rulesCfg.max_monthly_draft_bp, 150)) / 10000)));
            return `
              <div style="padding:10px 12px;border-radius:8px;background:rgba(0,0,0,0.26);border:1px solid var(--v2-border)">
                <div class="v2-between">
                  <strong>${escapeHtml(p.name)}</strong>
                  <span class="v2-mono v2-muted" style="font-size:11.5px">民口 ${fmt(civ)} · 预备役 <b class="v2-good">${fmt(res)}</b> · 训练 ${fmt(pool.training_persons)}</span>
                </div>
                <div class="v2-between" style="margin-top:8px">
                  <form class="v2-row" data-form-draft="${escapeHtml(p.id)}">
                    <input class="v2-input v2-mono" name="persons" type="number" value="${Math.min(120, Math.max(1, maxDraft))}" min="1" max="${Math.max(1, maxDraft)}" step="1" style="width:78px">
                    <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">征召练兵 (60日)</button>
                  </form>
                  <form class="v2-row" data-form-demob="${escapeHtml(p.id)}">
                    <input class="v2-input v2-mono" name="persons" type="number" value="${Math.min(60, Math.max(1, res))}" min="1" step="1" style="width:74px" ${res <= 0 ? 'disabled' : ''}>
                    <button type="submit" class="v2-btn v2-btn-sm" ${res <= 0 ? 'disabled' : ''}>复员归民 (30日)</button>
                  </form>
                </div>
              </div>
            `;
          }).join('')}
        </div>
      </div>

      <!-- Fleets & Ship Crew Efficiency Cards -->
      <div class="v2-card">
        <div class="v2-card-title"><span>⚓ 皇家主力舰队、护屏校验与单舰配员</span><span class="v2-mono">${ctx.myFleets.length} 支舰队</span></div>
        ${ctx.myFleets.length === 0 ? '<div class="v2-empty">尚未编成皇家舰队。请在「宪章招标」中采购战舰交付入列。</div>' : ctx.myFleets.map((f) => {
          const ships = (f.ship_ids || []).map((sid) => ctx.shipsMap.get(sid)).filter(Boolean);
          let smallCmd = 0, capCmd = 0;
          for (const sh of ships) {
            const hClass = sh.hull_class || sh.specs?.hull_class;
            const hm = HULL_META[hClass] || HULL_META.corvette;
            if (hm.screen) smallCmd += hm.cmd;
            if (hm.cap) capCmd += hm.cmd;
          }
          const screenOk = capCmd === 0 || smallCmd * 100 >= capCmd * 40;
          const sysName = ctx.systemsMap.get(f.system_id)?.name || f.system_id;
          return `
            <div style="padding:13px;border-radius:9px;background:rgba(18,12,28,0.85);border:1px solid rgba(212,168,79,0.34);margin-bottom:12px">
              <div class="v2-between" style="margin-bottom:10px">
                <div>
                  <strong class="v2-serif" style="font-size:15px;color:#f6dc9b">⚜ ${escapeHtml(f.name)}</strong>
                  <span class="v2-pill" style="margin-left:8px">驻地：${escapeHtml(sysName)}${f.travel_days_left > 0 ? ` → 行军中 (${f.travel_days_left}日)` : ''}</span>
                  <span class="v2-pill ${screenOk ? 'v2-pill-good' : 'v2-wax-seal'}" style="margin-left:6px">
                    ${capCmd === 0 ? '轻型分舰队' : screenOk ? `🛡 护屏完备 (${smallCmd}/${capCmd})` : `⚠ 护屏不足 (${smallCmd}/${capCmd} · 主力承穿甲+30%)`}
                  </span>
                </div>
                <div class="v2-row">
                  <select class="v2-select" data-fleet-doctrine="${escapeHtml(f.id)}" data-retreat="${num(f.retreat_threshold_bp, 3500)}">
                    ${Object.entries(DOCTRINE_LABELS).map(([k, lbl]) => `<option value="${k}" ${f.doctrine === k ? 'selected' : ''}>${lbl}</option>`).join('')}
                  </select>
                  <select class="v2-select" data-fleet-dest="${escapeHtml(f.id)}">
                    ${toList(ctx.systemsMap).map((s) => `<option value="${escapeHtml(s.id)}" ${s.id === f.system_id ? 'selected' : ''}>调往：${escapeHtml(s.name)}</option>`).join('')}
                  </select>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-action="move-fleet-inline" data-fleet="${escapeHtml(f.id)}">出征</button>
                </div>
              </div>

              ${ships.length === 0 ? '<div class="v2-muted" style="font-size:12px">该舰队暂无在役战舰。</div>' : `
                <div class="v2-grid-2">
                  ${ships.map((sh) => {
                    const hClass = sh.hull_class || sh.specs?.hull_class;
                    const nom = Math.max(1, num(sh.crew_nominal ?? sh.specs?.crew_nominal, 40));
                    const minC = Math.max(1, num(sh.crew_min ?? sh.specs?.crew_min, Math.ceil(nom * 0.5)));
                    const curCrew = crewDrafts.has(sh.id) ? crewDrafts.get(sh.id) : num(sh.crew_assigned, nom);
                    const x = Math.min(1, curCrew / nom);
                    const gPct = Math.round(x * x * 100);
                    const hpPct = Math.round((num(sh.hp_milli) / Math.max(1, num(sh.max_hp_milli ?? sh.specs?.max_hp_milli, 1000))) * 100);
                    const fuelPct = Math.round(num(sh.fuel_ratio_bp, 10000) / 100);
                    const supPct = Math.round(num(sh.supply_ratio_bp, 10000) / 100);
                    return `
                      <div style="padding:10px;border-radius:8px;background:rgba(0,0,0,0.30);border:1px solid var(--v2-border)">
                        <div class="v2-between">
                          <strong>${escapeHtml(sh.name || sh.id)}</strong>
                          <span class="v2-pill v2-pill-gold">${escapeHtml(HULL_META[hClass]?.label || hClass || '战舰')}</span>
                        </div>
                        <div class="v2-row" style="font-size:11px;margin:5px 0">
                          <span>耐久 <b class="v2-mono">${hpPct}%</b></span>
                          <span>燃料 <b class="v2-mono ${fuelPct < 25 ? 'v2-danger' : 'v2-cyan'}">${fuelPct}%</b></span>
                          <span>补给 <b class="v2-mono ${supPct < 25 ? 'v2-danger' : 'v2-good'}">${supPct}%</b></span>
                          <span>训练 <b class="v2-mono">${fmtBp(sh.training_bp)}</b></span>
                        </div>
                        <div class="v2-between" style="font-size:11.5px;margin-top:6px">
                          <span>配员 <b class="v2-mono" data-crew-val="${escapeHtml(sh.id)}">${curCrew}/${nom}</b> (x=${(x * 100).toFixed(0)}%)</span>
                          <span class="v2-mono ${curCrew < minC ? 'v2-danger' : gPct >= 85 ? 'v2-good' : 'v2-warn'}" data-crew-eff="${escapeHtml(sh.id)}">
                            ${curCrew < minC ? '⛔ 低于50%禁航' : `效能 g(x)=x² = ${gPct}%`}
                          </span>
                        </div>
                        <div class="v2-row" style="margin-top:5px">
                          <input type="range" class="v2-range" style="flex:1" min="0" max="${nom}" value="${curCrew}" data-crew-slider="${escapeHtml(sh.id)}" data-nom="${nom}" data-min="${minC}">
                          <button type="button" class="v2-btn v2-btn-sm" data-apply-crew="${escapeHtml(sh.id)}">配员</button>
                        </div>
                      </div>
                    `;
                  }).join('')}
                </div>
              `}
            </div>
          `;
        }).join('')}
      </div>

      <!-- Live Auto-Battle Reports -->
      <div class="v2-card">
        <div class="v2-card-title"><span>📜 实时星际交战与战报归档</span><span class="v2-mono">${ctx.battleReports.length} 份战报</span></div>
        ${ctx.battles.length > 0 ? `
          <div class="v2-col" style="margin-bottom:10px">
            ${ctx.battles.map((b) => `
              <div style="padding:10px 12px;border-radius:8px;background:rgba(185,28,28,0.20);border:1px solid rgba(248,113,113,0.55)">
                <strong>⚔ 正在激战：${escapeHtml(ctx.systemsMap.get(b.system_id)?.name || b.system_id)}（第 ${b.rounds} 回合）</strong>
                <div class="v2-muted" style="font-size:12px">攻方战损 ${b.attacker_losses} 舰 (${b.attacker_crew_lost}人) · 守方战损 ${b.defender_losses} 舰 (${b.defender_crew_lost}人)</div>
              </div>
            `).join('')}
          </div>
        ` : ''}
        ${ctx.battleReports.length === 0 ? '<div class="v2-empty">尚未爆发星际会战。舰队遭遇敌军后将自动进行纯整数同步交火并归档战报。</div>' : `
          <div class="v2-col">
            ${[...ctx.battleReports].reverse().slice(0, 12).map((r) => `
              <div style="padding:10px 12px;border-radius:8px;background:rgba(255,255,255,0.03);border-left:3px solid ${r.winner_polity === ctx.myPolityId ? '#34d399' : '#ef4444'}">
                <div class="v2-between">
                  <strong>⚔ ${escapeHtml(r.system_name || r.system_id)} 会战 · 第 ${r.day} 日</strong>
                  <span class="v2-pill ${r.winner_polity === ctx.myPolityId ? 'v2-pill-good' : 'v2-pill-danger'}">${r.winner_polity === ctx.myPolityId ? '皇家大捷' : r.winner_polity ? '敌方胜出' : '两败俱伤'} · ${r.rounds}回合</span>
                </div>
                <p style="font-size:12px;color:var(--v2-muted);margin:4px 0 0">${escapeHtml(r.summary || `攻方损失 ${r.attacker_ships_lost} 舰/${r.attacker_crew_lost}人，守方损失 ${r.defender_ships_lost} 舰/${r.defender_crew_lost}人`)}</p>
              </div>
            `).join('')}
          </div>
        `}
      </div>
    `;
  }

  // ==================== TAB 5: IMPERIAL CHARTER & PROCUREMENT ====================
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

    stageEl.innerHTML = `
      <div class="v2-section-banner">
        <div>
          <h2>📜 帝国特许宪章与皇家海军军购招标</h2>
          <p>宪章界定皇权与垄断巨企的税权、分红、审计与豁免工位；军购采用 72h 公司匹配权 + 可成交 NPC 基准，杜绝任何一方卡死。</p>
        </div>
        ${typeof onOpenOtherRole === 'function' ? '<button type="button" class="v2-btn v2-btn-sm" data-open-other>🏭 在新标签页查看公司视角</button>' : ''}
      </div>

      ${receivershipActive ? `
        <div class="v2-dilemma-card" style="border-color:#ef4444">
          <div class="v2-between">
            <strong style="font-size:15px;color:#fecaca">🚨 紧急御前裁决：特许公司触发破产托管 (Receivership)</strong>
            <span class="v2-wax-seal">必须裁决</span>
          </div>
          <p style="font-size:12.5px;margin:0">垄断公司已连续 3 个月无力支付刚性薪资与船坞运维费，请领主选择托管重整方案：</p>
          <div class="v2-grid-3">
            <button type="button" class="v2-btn v2-btn-primary" data-receivership="1">方案① 国库注资救助 + 利润分成+8%</button>
            <button type="button" class="v2-btn v2-btn-amber" data-receivership="2">方案② 开放市场变现冗余 + 免除欠税</button>
            <button type="button" class="v2-btn v2-btn-danger" data-receivership="3">方案③ 仅资产清算与缩编降档</button>
          </div>
        </div>
      ` : ''}

      ${isIncomingProposal ? `
        <div class="v2-dilemma-card">
          <div class="v2-between">
            <strong style="color:#fde68a">✉ 收到垄断公司提交的《帝国宪章修订提案》</strong>
            <div class="v2-row">
              <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-charter-resp="true">御批批准</button>
              <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-charter-resp="false">驳回提案</button>
            </div>
          </div>
          <div class="v2-row" style="font-size:12px">
            <span class="v2-pill">企业税 ${fmtBp(proposal.corp_tax_bp)}</span>
            <span class="v2-pill">利润分成 ${fmtBp(proposal.profit_share_bp)}</span>
            <span class="v2-pill">审计权 ${proposal.audit_right ? '开启' : '关闭'}</span>
            <span class="v2-pill">豁免工位 ${fmtBp(proposal.reserved_labor_bp)}</span>
            <span class="v2-pill">军售贵族 ${proposal.arms_export ? '允许' : '禁止'}</span>
          </div>
        </div>
      ` : ''}

      <!-- Charter 5-Parameter Control -->
      <div class="v2-grid-2">
        <div class="v2-card">
          <div class="v2-card-title"><span>⚜ 现行帝国宪章五参数</span>${ch.pending_tax_bp ? `<span class="v2-pill v2-pill-warn">60日税改公示中 → ${fmtBp(ch.pending_tax_bp[0])} (第${ch.pending_tax_bp[1]}日生效)</span>` : ''}</div>
          <div class="v2-stat-grid" style="margin-bottom:12px">
            <div class="v2-stat-box"><span>企业利润税率</span><strong class="v2-gold">${fmtBp(ch.corp_tax_bp)}</strong></div>
            <div class="v2-stat-box"><span>国有利润分成</span><strong class="v2-gold">${fmtBp(ch.profit_share_bp)}</strong></div>
            <div class="v2-stat-box"><span>成本审计权</span><strong>${ch.audit_right ? '✓ 透视成本' : '✗ 商业保密'}</strong></div>
            <div class="v2-stat-box"><span>船坞豁免工位</span><strong>${fmtBp(ch.reserved_labor_bp)}</strong></div>
            <div class="v2-stat-box"><span>对贵族军售</span><strong class="${ch.arms_export ? 'v2-warn' : 'v2-good'}">${ch.arms_export ? '允许外售' : '严禁私售'}</strong></div>
          </div>
          <form class="v2-row" data-form-single-tax style="padding-top:10px;border-top:1px solid var(--v2-border)">
            <label style="font-size:12px">单方调整企业税 (90日限±5%，提前60日公示)：</label>
            <input class="v2-input v2-mono" name="new_tax_bp" type="number" min="500" max="4500" step="1" value="${num(ch.corp_tax_bp, 2000)}" style="width:88px">
            <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">颁布税改公示</button>
          </form>
        </div>

        <form class="v2-card" data-form-propose-charter>
          <div class="v2-card-title"><span>✍ 发起双边宪章修订提案</span><span class="v2-muted" style="font-size:11.5px">需公司同意生效</span></div>
          <div class="v2-form-grid">
            <div class="v2-field"><label>企业税 (bp, 500–4500)</label><input class="v2-input v2-mono" name="corp_tax_bp" type="number" min="500" max="4500" step="1" value="${charterDraft.corp_tax_bp}"></div>
            <div class="v2-field"><label>利润分成 (bp, 1000–4500)</label><input class="v2-input v2-mono" name="profit_share_bp" type="number" min="1000" max="4500" step="1" value="${charterDraft.profit_share_bp}"></div>
            <div class="v2-field"><label>豁免工位 (bp, 500–4000)</label><input class="v2-input v2-mono" name="reserved_labor_bp" type="number" min="500" max="4000" step="1" value="${charterDraft.reserved_labor_bp}"></div>
            <div class="v2-field" style="justify-content:flex-end">
              <label class="v2-row"><input type="checkbox" name="audit_right" ${charterDraft.audit_right ? 'checked' : ''}> 保留成本审计权</label>
              <label class="v2-row"><input type="checkbox" name="arms_export" ${charterDraft.arms_export ? 'checked' : ''}> 允许对贵族军售</label>
            </div>
          </div>
          <div style="margin-top:10px;text-align:right">
            <button type="submit" class="v2-btn v2-btn-primary">向公司发送宪章提案</button>
          </div>
        </form>
      </div>

      <!-- Publish Custom Warship RFQ -->
      <form class="v2-card" data-form-rfq>
        <div class="v2-card-title"><span>⚓ 发布皇家海军定制战舰招标 (RFQ · 72h 匹配权)</span></div>
        <div class="v2-form-grid" style="grid-template-columns:repeat(4,minmax(0,1fr))">
          <div class="v2-field" style="grid-column:span 2"><label>标书标题</label><input class="v2-input" name="title" value="${escapeHtml(rfqDraft.title)}" required></div>
          <div class="v2-field"><label>舰级</label>
            <select class="v2-select" name="hull_class">
              ${['corvette', 'destroyer', 'cruiser', 'battleship'].map((k) => `<option value="${k}" ${rfqDraft.hull_class === k ? 'selected' : ''}>${HULL_META[k].label}</option>`).join('')}
            </select>
          </div>
          <div class="v2-field"><label>采购数量 (艘)</label><input class="v2-input v2-mono" name="quantity" type="number" min="1" max="12" value="${rfqDraft.quantity}"></div>
          <div class="v2-field"><label>最低装甲 (milli)</label><input class="v2-input v2-mono" name="min_armor_milli" type="number" step="1" value="${rfqDraft.min_armor_milli}"></div>
          <div class="v2-field"><label>最低火力 (milli)</label><input class="v2-input v2-mono" name="min_firepower_milli" type="number" step="1" value="${rfqDraft.min_firepower_milli}"></div>
          <div class="v2-field"><label>最低 Δv (milli)</label><input class="v2-input v2-mono" name="min_delta_v_milli" type="number" step="1" value="${rfqDraft.min_delta_v_milli}"></div>
          <div class="v2-field"><label>最大舰员上限 (自动化要求)</label><input class="v2-input v2-mono" name="max_crew_nominal" type="number" min="15" max="500" step="1" value="${rfqDraft.max_crew_nominal}"></div>
          <div class="v2-field"><label>单舰最高限价</label><input class="v2-input v2-mono" name="price_cap_per_ship" type="number" min="100" step="any" value="${rfqDraft.price_cap_per_ship}"></div>
          <div class="v2-field"><label>交期天限 (自今日起)</label><input class="v2-input v2-mono" name="deadline_days" type="number" min="30" max="360" value="${rfqDraft.deadline_days}"></div>
          <div class="v2-field" style="grid-column:span 2;justify-content:flex-end">
            <button type="submit" class="v2-btn v2-btn-primary">📣 公开发布军购招标 (同步生成 NPC 基准)</button>
          </div>
        </div>
      </form>

      <!-- Active Tenders Comparison -->
      <div class="v2-card">
        <div class="v2-card-title"><span>📋 活跃军购招标与 NPC 基准对比 (${activeTenders.length} 项)</span></div>
        ${activeTenders.length === 0 ? '<div class="v2-empty">暂无进行中的军购招标。上方发布招标后，玩家公司享有 72h 优先报价权，同步提供可成交的 NPC 船厂报价。</div>' : `
          <div class="v2-col">
            ${activeTenders.map((t) => {
              const corpPrice = t.corp_quote_unit_price;
              const npcName = t.npc_anchor_name || t.npc_anchor?.npc_name || '通用船厂';
              const npcPrice = t.npc_anchor_unit_price ?? t.npc_anchor?.unit_price;
              const hullClass = t.hull_class || t.spec?.hull_class;
              const qty = t.quantity ?? t.spec?.quantity;
              const priceCap = t.price_cap_per_ship ?? t.spec?.price_cap_per_ship;
              const matchLeft = Math.max(0, num(t.matching_deadline_day) - ctx.day);
              return `
                <div style="padding:12px 14px;border-radius:9px;background:rgba(0,0,0,0.28);border:1px solid var(--v2-border-strong)">
                  <div class="v2-between">
                    <div>
                      <strong class="v2-gold">${escapeHtml(t.title)}</strong>
                      <span class="v2-pill" style="margin-left:6px">${escapeHtml(HULL_META[hullClass]?.label || hullClass)} × ${qty}</span>
                      <span class="v2-pill v2-pill-cyan" style="margin-left:4px">限价 ${fmt(priceCap)}/艘</span>
                    </div>
                    <span class="v2-pill ${matchLeft > 0 ? 'v2-pill-warn' : 'v2-pill-good'}">${matchLeft > 0 ? `匹配期剩 ${matchLeft} 日` : '匹配期已满·可授标NPC'}</span>
                  </div>
                  <div class="v2-grid-2" style="margin:10px 0">
                    <div style="padding:8px 10px;border-radius:7px;background:rgba(56,189,248,0.08);border:1px solid rgba(56,189,248,0.28)">
                      <div class="v2-muted" style="font-size:11px">特许垄断公司报价</div>
                      <strong class="v2-mono" style="font-size:15px">${corpPrice != null ? `${fmt(corpPrice, 1)} /艘` : '尚未报价 (待公司响应)'}</strong>
                    </div>
                    <div style="padding:8px 10px;border-radius:7px;background:rgba(212,168,79,0.08);border:1px solid rgba(212,168,79,0.28)">
                      <div class="v2-muted" style="font-size:11px">可成交 NPC 基准：${escapeHtml(npcName)}</div>
                      <strong class="v2-mono" style="font-size:15px">${fmt(npcPrice, 1)} /艘</strong>
                    </div>
                  </div>
                  <div class="v2-between">
                    <div class="v2-row">
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-award="${escapeHtml(t.id)}" data-to-corp="true" ${corpPrice == null ? 'disabled' : ''}>授标给垄断公司</button>
                      <button type="button" class="v2-btn v2-btn-sm" data-award="${escapeHtml(t.id)}" data-to-corp="false">授标给 NPC 船厂</button>
                    </div>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-requisition="${escapeHtml(t.id)}" title="仅战时且流标/天价时可发动：国库100%预付BOM+8%加工费">⚔ 发动战时征用令</button>
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>

      <!-- Active Procurement Contracts -->
      ${ctx.procurements.length > 0 ? `
        <div class="v2-card">
          <div class="v2-card-title"><span>🚢 在建军购合同托管进度 (${ctx.procurements.length})</span></div>
          <div class="v2-col">
            ${ctx.procurements.map((c) => `
              <div class="v2-between" style="padding:8px 10px;border-radius:7px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
                <div>
                  <strong>${escapeHtml(c.id)}</strong> · ${escapeHtml(HULL_META[c.hull_class]?.label || c.hull_class)} × ${c.lots?.length || 0}
                  <span class="v2-pill" style="margin-left:6px">${c.seller_is_player_corp ? '特许公司承建' : 'NPC 承建'}</span>
                  <span class="v2-pill v2-pill-gold">锁定税率 ${fmtBp(c.tax_bp_at_award)}</span>
                </div>
                <span class="v2-mono">总额 ${fmt(c.total_price)} · 已交付 ${(c.lots || []).filter((l) => l.status === 'delivered').length}/${c.lots?.length || 0}</span>
              </div>
            `).join('')}
          </div>
        </div>
      ` : ''}
    `;
  }

  // ==================== TAB 6: DIPLOMACY ====================
  function renderDiplomacyTab(ctx) {
    const others = toList(ctx.politiesMap).filter((p) => p.id !== ctx.myPolityId);
    const capOcc = num(ctx.myPolity?.capital_occupied_months, 0);
    const insolv = num(ctx.myPolity?.insolvent_months, 0);

    stageEl.innerHTML = `
      <div class="v2-section-banner">
        <div>
          <h2>🌐 星区列强外交与国运危局监视</h2>
          <p>所有 AI 帝国均运行同构 CK 封臣与经济内核——当敌国遭遇多代大贵族叛乱或财务困顿，正是领主出兵开疆的最佳战机。</p>
        </div>
      </div>

      <div class="v2-card">
        <div class="v2-card-title"><span>🛡 帝国与特许公司共同命运监视器（任一触顶双人共输）</span></div>
        <div class="v2-grid-2">
          <div>
            <div class="v2-between" style="font-size:12px;margin-bottom:4px">
              <span>首都被敌占月数（6 月陷落共输）</span>
              <strong class="v2-mono ${capOcc > 0 ? 'v2-danger' : 'v2-good'}">${capOcc} / 6 月</strong>
            </div>
            <div class="v2-bar v2-bar-lg"><div class="v2-bar-fill is-danger" style="width:${(capOcc / 6) * 100}%"></div></div>
          </div>
          <div>
            <div class="v2-between" style="font-size:12px;margin-bottom:4px">
              <span>主权资不抵债月数（6 月破产共输）</span>
              <strong class="v2-mono ${insolv > 0 ? 'v2-danger' : 'v2-good'}">${insolv} / 6 月</strong>
            </div>
            <div class="v2-bar v2-bar-lg"><div class="v2-bar-fill is-warn" style="width:${(insolv / 6) * 100}%"></div></div>
          </div>
        </div>
      </div>

      <div class="v2-card">
        <div class="v2-card-title"><span>👑 星区同构 AI 列强 (${others.length} 国)</span></div>
        ${others.length === 0 ? '<div class="v2-empty">当前星区暂无其他列强势力。</div>' : `
          <div class="v2-table-wrap">
            <table class="v2-table">
              <thead>
                <tr>
                  <th>政权名称</th>
                  <th>星系疆域</th>
                  <th>估计舰队规模</th>
                  <th>当前外交关系</th>
                  <th>外交诏令</th>
                </tr>
              </thead>
              <tbody>
                ${others.map((p) => {
                  const sysCount = p.owned_system_count ?? toList(ctx.systemsMap).filter((s) => s.owner_polity === p.id).length;
                  const shipCount = p.warship_count ?? toList(p.fleets).reduce((acc, f) => acc + (f.ship_ids?.length || 0), 0);
                  const dip = parseDiplomacy(p.diplomacy_with_player ?? ctx.myPolity?.diplomacy?.[p.id]);
                  return `
                    <tr>
                      <td>
                        <span style="display:inline-block;width:10px;height:10px;border-radius:50%;background:${escapeHtml(p.color || '#94a3b8')};margin-right:7px"></span>
                        <strong>${escapeHtml(p.name)}</strong>
                        ${p.defeated ? '<span class="v2-pill v2-pill-danger" style="margin-left:6px">已覆灭</span>' : ''}
                      </td>
                      <td class="v2-mono">${sysCount} 星系</td>
                      <td class="v2-mono">~${shipCount} 艘主力舰</td>
                      <td><span class="${dip.cls}">${dip.label}</span></td>
                      <td>
                        <div class="v2-row">
                          ${dip.key !== 'war' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-diplomacy="declare_war" data-target="${escapeHtml(p.id)}">⚔ 宣战</button>` : ''}
                          ${dip.key === 'war' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-diplomacy="offer_peace" data-target="${escapeHtml(p.id)}">🕊 议和</button>` : ''}
                          ${dip.key === 'peace' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-diplomacy="trade_pact" data-target="${escapeHtml(p.id)}">🤝 通商协定</button>` : ''}
                        </div>
                      </td>
                    </tr>
                  `;
                }).join('')}
              </tbody>
            </table>
          </div>
        `}
      </div>
    `;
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
      return;
    }
    destroyMap();
    if (!force && isUserEditing()) {
      pendingRender = true;
      return;
    }
    pendingRender = false;
    if (activeTab === 'court') renderCourtTab(ctx);
    else if (activeTab === 'treasury') renderTreasuryTab(ctx);
    else if (activeTab === 'warroom') renderWarroomTab(ctx);
    else if (activeTab === 'charter') renderCharterTab(ctx);
    else if (activeTab === 'diplomacy') renderDiplomacyTab(ctx);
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
      const minC = Math.max(1, num(t.dataset.min, 20));
      crewDrafts.set(sid, v);
      const valEl = stageEl.querySelector(`[data-crew-val="${CSS.escape(sid)}"]`);
      const effEl = stageEl.querySelector(`[data-crew-eff="${CSS.escape(sid)}"]`);
      const x = Math.min(1, v / nom);
      const gPct = Math.round(x * x * 100);
      if (valEl) valEl.textContent = `${v}/${nom}`;
      if (effEl) {
        effEl.textContent = v < minC ? '⛔ 低于50%禁航' : `效能 g(x)=x² = ${gPct}%`;
        effEl.className = `v2-mono ${v < minC ? 'v2-danger' : gPct >= 85 ? 'v2-good' : 'v2-warn'}`;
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
    } else if (t.matches('[data-fleet-doctrine]')) {
      sendCmd?.({
        type: 'set_fleet_doctrine',
        fleet_id: t.dataset.fleetDoctrine,
        doctrine: t.value,
        retreat_threshold_bp: num(t.dataset.retreat, 3500),
      });
    }
  });

  stageEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button');
    if (!btn) return;

    if (btn.dataset.overlay) {
      mapOverlay = btn.dataset.overlay;
      stageEl.querySelectorAll('[data-overlay]').forEach((b) => b.classList.toggle('is-active', b.dataset.overlay === mapOverlay));
      mapCtrl?.setOverlay(mapOverlay);
      if (lastView) renderMapLegend(normalizeLordView(lastView));
      return;
    }
    if (btn.dataset.mapAction === 'zoom-in') { mapCtrl?.zoomBy(1.25); return; }
    if (btn.dataset.mapAction === 'zoom-out') { mapCtrl?.zoomBy(0.8); return; }
    if (btn.dataset.mapAction === 'fit') { mapCtrl?.fitToScreen(); return; }

    if (btn.dataset.openOther !== undefined) { onOpenOtherRole?.(); return; }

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
    if (btn.dataset.applyCrew) {
      const sid = btn.dataset.applyCrew;
      const slider = stageEl.querySelector(`[data-crew-slider="${CSS.escape(sid)}"]`);
      const cnt = Math.max(0, Math.round(num(slider?.value, 0)));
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
      sendCmd?.({
        type: 'enfeoff_noble',
        planet_id: form.dataset.formEnfeoff,
        house_name: String(fd.get('house_name') || '帝国封爵氏族').trim(),
        due_bp: Math.round(num(fd.get('due_bp'), 3500)),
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
      sendCmd?.({
        type: 'list_concession_auction',
        deposit_id: form.dataset.formAuction,
        term_months: Math.max(12, Math.round(num(fd.get('term_months'), 60))),
        min_upfront: Math.max(50, num(fd.get('min_upfront'), 600)),
        royalty_bp: Math.max(500, Math.round(num(fd.get('royalty_bp'), 2200))),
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
      sendCmd?.({ type: 'set_corp_tax_rate', new_tax_bp: Math.round(num(fd.get('new_tax_bp'), 2000)) });
      return;
    }
    if (form.matches('[data-form-propose-charter]')) {
      charterDraft = {
        corp_tax_bp: Math.round(num(fd.get('corp_tax_bp'), 2000)),
        profit_share_bp: Math.round(num(fd.get('profit_share_bp'), 1500)),
        audit_right: fd.get('audit_right') === 'on',
        reserved_labor_bp: Math.round(num(fd.get('reserved_labor_bp'), 2000)),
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
      rfqDraft.min_armor_milli = Math.max(0, Math.round(num(fd.get('min_armor_milli'), 30000)));
      rfqDraft.min_firepower_milli = Math.max(0, Math.round(num(fd.get('min_firepower_milli'), 25000)));
      rfqDraft.min_delta_v_milli = Math.max(0, Math.round(num(fd.get('min_delta_v_milli'), 2000)));
      rfqDraft.max_crew_nominal = Math.max(10, Math.round(num(fd.get('max_crew_nominal'), 40)));
      rfqDraft.price_cap_per_ship = Math.max(200, num(fd.get('price_cap_per_ship'), 2500));
      rfqDraft.deadline_days = Math.max(30, Math.round(num(fd.get('deadline_days'), 120)));
      sendCmd?.({
        type: 'publish_rfq',
        title: rfqDraft.title,
        spec: {
          hull_class: rfqDraft.hull_class,
          quantity: rfqDraft.quantity,
          min_armor_milli: rfqDraft.min_armor_milli,
          min_firepower_milli: rfqDraft.min_firepower_milli,
          min_delta_v_milli: rfqDraft.min_delta_v_milli,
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
      destroyMap();
      rootEl.innerHTML = '';
    },
  };
}
