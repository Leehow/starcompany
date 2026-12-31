import { planetDemographics } from './v2/shared/finance_hall.js';
import { houseCrestColor } from '../assets/planet/planet_model.js';
import { morphHtml } from './dom_morph.js';
import {
  LORD_ART,
  govModeLabel,
  planetClassLabel,
  planetOrbSvg,
  portraitMedallionSvg,
  resLabel,
  starClassLabel,
} from './lord_art.js';
import {
  handleBlindBoxUiClick,
  renderBlindBoxStarMapAlertsHtml,
} from './blind_box_ui.js';
import {
  handleVoidSwarmUiClick,
  renderVoidSwarmMapAlertHtml,
} from './void_swarm_ui.js';
import {
  getImperialMetricSpec,
  getResourceSpec,
  imperialMetricIconSvg,
  resourceIconSvg,
  sortResourcesForDisplay,
} from './resource_icons.js';

const DOCTRINE_LABELS = {
  battle_line: '战列线决战',
  raider_screen: '游击护屏翼',
  patrol_escort: '航道护航巡逻',
};

const SECTOR_ICONS = {
  mining: '⛏',
  energy_grid: '⚡',
  agri_food: '🌾',
  rare_gas: '💨',
  heavy_alloy: '🔥',
  hi_tech: '🔬',
  light_consumer: '🛍',
  luxury_atelier: '💎',
  machine_works: '⚙',
  ordnance_works: '🛡',
  ai_compute: '🧠',
};

const CIVIC_ICONS = {
  orbital_trade_hub: '🛰',
  planetary_logistics_grid: '🚄',
  admin_spire: '🏛',
  imperial_academy: '🎓',
  planetary_fortress: '🛡',
};

const WONDER_ICONS = {
  imperial_palace: '👑',
  grand_exchange: '🏦',
  astral_beacon: '🔭',
  victory_monument: '⚔',
};

const POLL_TIERS = [
  { id: 'very_low', label: '极低', rate: '6%', happy: '+8%' },
  { id: 'low', label: '低', rate: '10%', happy: '+3%' },
  { id: 'medium', label: '中', rate: '15%', happy: '0%' },
  { id: 'high', label: '高', rate: '22%', happy: '-6%' },
  { id: 'very_high', label: '极高', rate: '30%', happy: '-14%' },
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
  { id: 'machinery', name: '重型机械装备', short: '机械', cat: 'industrial', icon: '⚙' },
  { id: 'armaments', name: '军工制式武备', short: '武备', cat: 'industrial', icon: '🎯' },
  { id: 'ai_cores', name: '智脑算力核', short: '智脑', cat: 'industrial', icon: '🧠' },
  { id: 'cultural_media', name: '典籍与星媒', short: '典籍', cat: 'consumer', icon: '📜' },
];

function resShort(id) {
  return COMMODITY_META.find((c) => c.id === id)?.short || resLabel(id);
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

function surveyTierLabel(tier) {
  if (tier === 'royal_rush') return '皇家重金特快';
  if (tier === 'expedited') return '加急勘探';
  return '标准勘探';
}

function isPlanetFeudalLocked(govRec, govInfo) {
  if (govRec?.feudal_locked != null) return Boolean(govRec.feudal_locked);
  const m = govInfo?.mode || parseGov(govRec).mode;
  return m === 'feudal_fief' || m === 'revolt';
}

function isPlanetManageable(govRec, govInfo) {
  if (govRec?.lord_can_manage != null) return Boolean(govRec.lord_can_manage);
  const m = govInfo?.mode || parseGov(govRec).mode;
  return m === 'direct_rule' || m === 'vacancy';
}

function isPlanetInvestable(govRec, govInfo) {
  if (govRec?.lord_can_invest != null) return Boolean(govRec.lord_can_invest);
  return !isPlanetFeudalLocked(govRec, govInfo);
}

function delegatedLockLabel(govInfo, fallback = '地方自主') {
  const m = govInfo?.mode;
  if (m === 'appointed_gov') return '总督辖区';
  if (m === 'feudal_fief' || m === 'revolt') return '封地自主';
  return fallback;
}

function renderFeudalLockBannerHtml(compact = false) {
  return `<div class="v2-feudal-lock-banner ${compact ? 'is-compact' : ''}" data-stop-planet-open><span>🛡 世袭贵族自治领 · 产业自主（帝国不可干预税政与营建；收回须武装削藩攻克）</span></div>`;
}

function normalizeLordView(view) {
  const galaxy = view?.galaxy || {};
  const systemsMap = toMap(galaxy.systems || view?.systems, 'id');
  const planetsMap = toMap(galaxy.planets || view?.planets, 'id');
  const depositsMap = toMap(galaxy.deposits || view?.deposits, 'id');

  for (const sys of systemsMap.values()) {
    if (Array.isArray(sys.planets)) {
      if (!Array.isArray(sys.planet_ids)) systemsMap.set(String(sys.id), { ...sys, planet_ids: sys.planets.map((p) => p.id) });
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
  const royalFleets = myFleets.filter((f) => !f.owner_house);
  const nobleFleets = myFleets.filter((f) => Boolean(f.owner_house));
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
    treasury: num(treasury, 0),
    surveyCost: num(galaxy.survey_cost, 25),
    claimCost: num(galaxy.claim_cost, 150),
    colonizeCost: num(galaxy.colonize_cost, 350),
    surveyedCount: num(galaxy.surveyed_count, 0),
    totalSystemCount: num(galaxy.system_count, systemsMap.size),
    districtCatalog: Array.isArray(galaxy.district_catalog) ? galaxy.district_catalog : [],
    buildingCatalog: Array.isArray(galaxy.building_catalog) ? galaxy.building_catalog : [],
    sectorCatalog: Array.isArray(galaxy.sector_catalog) ? galaxy.sector_catalog : [],
    civicProjectCatalog: Array.isArray(galaxy.civic_project_catalog) ? galaxy.civic_project_catalog : [],
    wonderCatalog: Array.isArray(galaxy.wonder_catalog) ? galaxy.wonder_catalog : [],
    interstellarMarketOpen: Boolean(markets.interstellar_market_open),
    signedTradePactCount: num(markets.signed_trade_pact_count, 0),
    openMarketPartners: Array.isArray(markets.open_market_partners) ? markets.open_market_partners : [],
    domesticFirmsAll: Array.isArray(markets.domestic_firms) ? markets.domestic_firms : [],
    markets,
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
    nobles: Array.isArray(fiscal.exchange?.nobles) ? fiscal.exchange.nobles : [],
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
    royalFleets,
    nobleFleets,
    popPoolsMap,
    marketRowsMap,
    battles: toList(military.active_battles || view?.battles),
    battleReports: toList(military.recent_reports || view?.battle_reports),
    surveyAgency: view?.survey_agency || null,
    report,
    rulesCfg: view?.rules_cfg || {},
  };
}
// Territory owns only the system dossier and the three editable planet lenses.
export function planetDossier(stageEl, { sendCmd, getView, onRoute, onPlanet, onSystem, signal }) {
  let activeTab, lastRoute;
  let openAuctionDepositId;
  let selectedSystemId = null;
  let selectedPlanetId = null;
  let firmHealthFilter = 'all'; // 'all' | 'distressed' | 'protected' | 'profitable'
  let lastView = null;
  let pendingRender = false;
  // Preserved local UI drafts & collapsible drawer states so live ticks never wipe user edits
  const openGovFormPlanet = new Set();
  const openFoldKeys = new Set();
  const openHelpTabs = new Set();
  const routingDrafts = new Map();
  const surveyDrafts = new Map();
  const settleDrafts = new Map();
  const govRetentionDrafts = new Map();
  function isUserEditing() {
    const ae = document.activeElement;
    if (!ae || !stageEl.contains(ae)) return false;
    const tag = ae.tagName;
    if (tag === 'INPUT' && ae.type === 'range') return false;
    return tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';
  }

  function getSurveyDraft(sysId, quotes) {
    let d = surveyDrafts.get(sysId);
    if (!d) {
      d = { budget_tier: quotes[0]?.tier || 'standard', extra_funding: 0 };
      surveyDrafts.set(sysId, d);
    }
    if (quotes.length > 0 && !quotes.some((q) => q.tier === d.budget_tier)) {
      d.budget_tier = quotes[0].tier;
    }
    return d;
  }

  function getSettleDraft(sys, q, ctx) {
    const enfeoffedIds = new Set(ctx.houses.map((h) => h.id));
    const unlandedNobles = ctx.nobles.filter((n) => !enfeoffedIds.has(n.id));
    const defHouseName = `${q?.target_planet_name || sys?.name || '边疆'}氏族`;
    let d = settleDrafts.get(sys.id);
    if (!d) {
      d = {
        mode: 'direct_rule',
        candidate_id: ctx.candidates[0]?.id || '',
        local_retention_bp: 3500,
        house_choice: '__custom__',
        house_name: defHouseName,
        due_bp: 3000,
      };
      settleDrafts.set(sys.id, d);
    }
    if (ctx.candidates.length > 0 && !ctx.candidates.some((c) => c.id === d.candidate_id)) {
      d.candidate_id = ctx.candidates[0].id;
    }
    if (d.house_choice !== '__custom__' && !unlandedNobles.some((n) => n.id === d.house_choice)) {
      d.house_choice = '__custom__';
    }
    if (!d.house_name) d.house_name = defHouseName;
    return d;
  }

  function renderGovernorRetentionSliderHtml(planetId, rec) {
    const serverRetBp = rec?.local_retention_bp != null ? num(rec.local_retention_bp, 3500) : 3500;
    const curRetBp = govRetentionDrafts.has(planetId) ? govRetentionDrafts.get(planetId) : serverRetBp;
    const retPct = Math.round(curRetBp / 100);
    const effBp = rec?.gov_eff_bp != null ? num(rec.gov_eff_bp) : null;
    const capTakeBp = rec?.gov_capital_take_bp != null ? num(rec.gov_capital_take_bp) : null;
    const effText = effBp != null ? `${(effBp / 100).toFixed(1)}%` : '--';
    const capText = capTakeBp != null ? `${(capTakeBp / 100).toFixed(1)}%` : '--';

    return `
      <div class="v2-gov-slider-box" data-stop-planet-open>
        <div class="v2-between">
          <strong>⚖ 总督税款留存与上缴首都</strong>
          <span class="v2-mono">
            留存 <b class="v2-cyan" data-gov-ret-pct="${escapeHtml(planetId)}">${retPct}%</b>
          </span>
        </div>
        <input type="range" class="v2-range" min="0" max="6500" step="500" value="${curRetBp}" data-gov-retention-slider="${escapeHtml(planetId)}" aria-label="总督地方留存比例">
        <div class="v2-gov-slider-ends">
          <span>全收首都 (0%留存 · 直辖低效)</span>
          <span>最大自治 (65%留存 · 逼近贵族)</span>
        </div>
        <div class="v2-gov-slider-readout v2-mono">
          <span>地方留存 <b class="v2-cyan" data-gov-ret-pct2="${escapeHtml(planetId)}">${retPct}%</b></span>
          <span>· 实征效率 <b class="v2-good">${effText}</b></span>
          <span>· 首都实得 <b class="v2-gold">${capText}</b></span>
        </div>
      </div>
    `;
  }

  function renderSurveyAgencyPanelHtml(ctx, sys) {
    const ag = ctx.surveyAgency;
    const so = sys.survey_order || null;
    if (!so && !sys.can_survey) return '';

    const ships = toList(ag?.ships);
    const busyCount = ships.filter((s) => s.assigned_system_id).length;
    const idleCount = Math.max(0, ships.length - busyCount);
    const skillMul = (num(ag?.crew_skill_bp, 10000) / 10000).toFixed(2);
    const agencyName = ag?.name || '星海勘探公司';
    const pendingOrders = num(ag?.pending_shipyard_orders, 0);
    const shipOffer = ag?.active_ship_offer || null;

    const telemetryHtml = `
      <div class="v2-survey-telemetry">
        <div class="v2-between">
          <strong>🔭 委托${escapeHtml(agencyName)}探索</strong>
          ${ag ? `<span class="v2-pill v2-pill-gold v2-mono">资金 ${fmt(ag.cash, 0)} Cr</span>` : ''}
        </div>
        ${ag ? `
          <div class="v2-row">
            <span class="v2-pill v2-pill-cyan v2-mono">🛸 探测舰 ${ships.length} (闲${idleCount}/勤${busyCount})</span>
            <span class="v2-pill v2-mono">🧭 船员 ${skillMul}x</span>
            ${num(ag.completed_surveys, 0) > 0 ? `<span class="v2-pill v2-mono">已探 ${ag.completed_surveys}</span>` : ''}
          </div>
        ` : ''}
        ${shipOffer ? `
          <div class="v2-survey-expand-note">🚢 勘探司正向船厂采购新探测艇（报价 ${fmt(shipOffer.reward_trade, 0)} Cr · 截第 ${shipOffer.expires_day} 日）</div>
        ` : pendingOrders > 0 ? `
          <div class="v2-survey-expand-note">🏗 船坞在建新探测艇 ×${pendingOrders}，交付后自动扩容勘探能力</div>
        ` : ''}
      </div>
    `;

    if (so) {
      const pct = Math.max(0, Math.min(100, Math.round(num(so.progress_bp, 0) / 100)));
      const queued = Boolean(so.queued);
      const transitLeft = num(so.transit_days_left, 0);
      const stageN = num(so.discovery_stage, 0);
      return `
        <div class="v2-survey-agency-card">
          ${telemetryHtml}
          <div class="v2-survey-active-box">
            <div class="v2-between">
              <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-survey="${escapeHtml(sys.id)}">✕ 取消勘探</button>
              <strong>${queued ? '⏳ 勘探委托排队中' : transitLeft > 0 ? `🚀 测绘艇航渡中（剩 ${transitLeft} 日）` : `📡 阶段 ${stageN}/3 深空测绘中`}</strong>
              <span class="v2-pill ${queued ? 'v2-pill-warn' : 'v2-pill-cyan'} v2-mono">${pct}%</span>
            </div>
            <div class="v2-bar v2-bar-lg">
              <div class="v2-bar-fill" style="width:${pct}%"></div>
            </div>
            <div class="v2-row v2-mono">
              <span>档位 <b class="v2-gold">${escapeHtml(surveyTierLabel(so.tier))}</b></span>
              <span>· 船只 <b class="v2-cyan">${escapeHtml(so.assigned_ship_name || (queued ? '待派空闲船' : '勘探艇'))}</b></span>
              <span>· 情报 <b>阶段 ${stageN}/3</b></span>
              <span>· 总余 <b>${queued ? '排队中' : so.eta_days != null ? `${so.eta_days} 天` : '--'}</b></span>
            </div>
          </div>
        </div>
      `;
    }

    const quotes = Array.isArray(ag?.tier_quotes) && ag.tier_quotes.length > 0
      ? ag.tier_quotes
      : [
          { tier: 'standard', label: '标准勘探', fee: ctx.surveyCost, funding_mult_bp: 10000, est_days: 18 },
          { tier: 'expedited', label: '加急勘探', fee: Math.round(ctx.surveyCost * 2), funding_mult_bp: 14500, est_days: 12 },
          { tier: 'royal_rush', label: '皇家重金特快', fee: Math.round(ctx.surveyCost * 4), funding_mult_bp: 20000, est_days: 8 },
        ];
    const draft = getSurveyDraft(sys.id, quotes);
    const chosenQ = quotes.find((q) => q.tier === draft.budget_tier) || quotes[0];
    const extraAmt = Math.max(0, Math.min(200, Math.round(num(draft.extra_funding, 0))));

    return `
      <div class="v2-survey-agency-card">
        <button type="button" class="v2-btn v2-btn-primary" data-tutorial-target="survey_frontier" data-cmd="survey_system" data-sys="${escapeHtml(sys.id)}" data-survey-submit-btn="${escapeHtml(sys.id)}">
          🔭 下单委托勘探（${escapeHtml(chosenQ?.label || surveyTierLabel(draft.budget_tier))} ${fmt(chosenQ?.fee, 0)}${extraAmt > 0 ? ` + ${extraAmt}` : ''} Cr）
        </button>
        <div class="v2-survey-tier-grid">
          ${quotes.map((q) => {
            const active = q.tier === draft.budget_tier;
            return `
              <button type="button" class="v2-survey-tier-card ${active ? 'is-active' : ''}" data-survey-tier="${escapeHtml(q.tier)}" data-sys="${escapeHtml(sys.id)}">
                <span class="v2-survey-tier-name">${escapeHtml(q.label || surveyTierLabel(q.tier))}</span>
                <strong class="v2-mono v2-gold">${fmt(q.fee, 0)} Cr</strong>
                <small class="v2-mono v2-muted">约 ${num(q.est_days, 12)} 天</small>
              </button>
            `;
          }).join('')}
        </div>
        <div class="v2-survey-extra-row">
          <div class="v2-between">
            <span class="v2-muted">追加预算提速（可选 · 0–200 Cr）</span>
            <strong class="v2-mono v2-gold" data-survey-extra-val="${escapeHtml(sys.id)}">+${extraAmt} Cr</strong>
          </div>
          <input type="range" class="v2-range" min="0" max="200" step="20" value="${extraAmt}" data-survey-extra-slider="${escapeHtml(sys.id)}" aria-label="追加勘探预算">
        </div>
        ${telemetryHtml}
      </div>
    `;
  }

  function renderSettleDeckHtml(ctx, sys) {
    const q = sys?.settle_quote;
    if (!q || !q.can_settle) return '';

    const draft = getSettleDraft(sys, q, ctx);
    const enfeoffedIds = new Set(ctx.houses.map((h) => h.id));
    const unlandedNobles = ctx.nobles.filter((n) => !enfeoffedIds.has(n.id));

    const directEffPct = Math.round(num(q.direct_eff_bp, 4500) / 100);
    const govMinPct = fmtBp(q.gov_min_eff_bp);
    const govMaxPct = fmtBp(q.gov_max_eff_bp);
    const feudalEffPct = Math.round(num(q.feudal_eff_bp, 9000) / 100);

    const rBp = Math.max(0, Math.min(6500, num(draft.local_retention_bp, 3500)));
    const rPct = Math.round(rBp / 100);
    const dueBp = Math.max(2000, Math.min(5000, Math.round(num(draft.due_bp, 3000))));
    const duePct = Math.round(dueBp / 100);
    const charterByDue = q.feudal_charter_fees_by_due_bp || {};
    const curCharterFee = num(charterByDue[String(dueBp)] ?? q.feudal_charter_fee_to_lord, 0);
    const noblePhysCost = num(q.feudal_noble_physical_cost, num(q.reclamation_cost, 0) + num(q.freight_cost, 0));

    const costBreakdown = `${num(q.claim_cost, 0) > 0 ? `宣称 ${fmt(q.claim_cost, 0)} + ` : ''}开垦 ${fmt(q.reclamation_cost, 0)} + 首批运费 ${fmt(q.freight_cost, 0)}`;

    let detailHtml = '', settleAction;
    if (draft.mode === 'direct_rule') {
      settleAction = `<button type="button" class="v2-btn v2-btn-primary" data-tutorial-target="claim_and_colonize" data-settle-submit="${escapeHtml(sys.id)}" data-settle-mode="direct_rule">
            👑 直辖开拓（${fmt(q.direct_total_cost, 0)} Cr）
          </button>`;
      detailHtml = `
        <div class="v2-settle-detail">
          <div class="v2-between">
            <strong>👑 中央直辖开拓</strong>
            <span class="v2-pill v2-pill-danger v2-mono">税效 ${directEffPct}%（极低）</span>
          </div>
          <div class="v2-mono">
            总耗资 <b class="v2-gold">${fmt(q.direct_total_cost, 0)} Cr</b> <span class="v2-muted">(${costBreakdown})</span>
          </div>
          <div class="v2-muted">需自派皇家舰队驻守 · 事后可改派总督或分封</div>
        </div>
      `;
    } else if (draft.mode === 'appointed_gov') {
      settleAction = `<button type="button" class="v2-btn v2-btn-primary" data-tutorial-target="claim_and_colonize" data-settle-submit="${escapeHtml(sys.id)}" data-settle-mode="appointed_gov" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
            📜 派总督开拓（${fmt(q.gov_total_cost, 0)} Cr）
          </button>`;
      detailHtml = `
        <div class="v2-settle-detail">
          <div class="v2-between">
            <strong>📜 委派流官总督开拓</strong>
            <span class="v2-pill v2-pill-cyan v2-mono">税效 ${govMinPct}–${govMaxPct}</span>
          </div>
          <div class="v2-mono">
            总耗资 <b class="v2-gold">${fmt(q.gov_total_cost, 0)} Cr</b> <span class="v2-muted">(${costBreakdown})</span>
          </div>
          <div class="v2-field">
            <label>钦点流官候选人</label>
            <select class="v2-select" data-settle-cand="${escapeHtml(sys.id)}" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
              ${ctx.candidates.length === 0
                ? '<option value="">吏部候选池暂空</option>'
                : ctx.candidates.map((c) => `<option value="${escapeHtml(c.id)}" ${c.id === draft.candidate_id ? 'selected' : ''}>${escapeHtml(c.name)} · 能力${fmtBp(c.ability_bp)} · ${escapeHtml(c.trait_hint || '待察')}</option>`).join('')}
            </select>
          </div>
          <div class="v2-gov-slider-box is-compact">
            <div class="v2-between">
              <span>地方留存 ↔ 回收首都</span>
              <span class="v2-mono" data-settle-ret-preview="${escapeHtml(sys.id)}">留存 <b class="v2-cyan">${rPct}%</b></span>
            </div>
            <input type="range" class="v2-range" min="0" max="6500" step="500" value="${rBp}" data-settle-ret-slider="${escapeHtml(sys.id)}" aria-label="总督地方留存比例">
            <div class="v2-gov-slider-ends">
              <span>0% 留存 (全收首都)</span>
              <span>65% 留存 (高自治)</span>
            </div>
          </div>
          <div class="v2-muted">需自派皇家舰队驻守 · 事后可随时调滑块/换官</div>
        </div>
      `;
    } else {
      settleAction = `<button type="button" class="v2-btn v2-btn-primary" data-tutorial-target="claim_and_colonize" data-settle-submit="${escapeHtml(sys.id)}" data-settle-mode="feudal_fief" data-settle-feudal-btn="${escapeHtml(sys.id)}">
            🛡 颁诏分封开拓（国库立收 +${fmt(curCharterFee, 0)} 信用）
          </button>`;
      detailHtml = `
        <div class="v2-settle-detail">
          <div class="v2-row">
            <span class="v2-pill v2-pill-good v2-mono" data-settle-charter-pill="${escapeHtml(sys.id)}">👑 皇室立收主权册封金 +${fmt(curCharterFee, 0)} 信用</span>
            <span class="v2-pill v2-mono">贵族另自付开垦与移民运费 ${fmt(noblePhysCost, 0)} 信用</span>
          </div>
          <div class="v2-muted">贵族变卖首都家产举家迁封（未来年贡设得越低，当场献给国库的买断册封金越高），首都星同步涌现新候补贵族</div>
          <div class="v2-row">
            <span class="v2-pill v2-pill-gold v2-mono">税效 ${feudalEffPct}%（最高）</span>
            <span class="v2-pill v2-pill-purple v2-mono">🛡 自带 ${num(q.noble_garrison_ships, 0)} 舰私军防线</span>
          </div>
          <div class="v2-settle-caution">⚠ 分封后不可干预贵族产业，收回须动武</div>
          <div class="v2-field">
            <label>册封世家（选择未受封世家或新建氏族）</label>
            <select class="v2-select" data-settle-house-select="${escapeHtml(sys.id)}">
              <option value="__custom__" ${draft.house_choice === '__custom__' ? 'selected' : ''}>✦ 敕封新贵族氏族（自定义家名）</option>
              ${unlandedNobles.map((n) => `<option value="${escapeHtml(n.id)}" ${draft.house_choice === n.id ? 'selected' : ''}>👑 ${escapeHtml(n.name)}（${escapeHtml(n.rank || '世家')} · 资金 ${fmt(n.cash, 0)}）</option>`).join('')}
            </select>
          </div>
          ${draft.house_choice === '__custom__' ? `
            <input type="text" class="v2-input" data-settle-house-name="${escapeHtml(sys.id)}" value="${escapeHtml(draft.house_name)}" placeholder="${escapeHtml(`${q.target_planet_name || sys.name}氏族`)}" maxlength="28">
          ` : ''}
          <div class="brief">
            <div class="v2-between">
              <span>封地年贡比例（20%–50%，新封地默认 30%）</span>
              <strong class="v2-mono v2-gold" data-settle-due-val="${escapeHtml(sys.id)}">${duePct}% · 册封金 +${fmt(curCharterFee, 0)} 信用</strong>
            </div>
            <input type="range" class="v2-range" min="2000" max="5000" step="500" value="${dueBp}" data-settle-due-slider="${escapeHtml(sys.id)}" aria-label="封地年贡比例">
          </div>
        </div>
      `;
    }

    return `
      <div class="v2-settle-deck">
        <div class="v2-between">
          <strong class="v2-serif">🏛 选择新星开拓体制</strong>
          <span class="v2-pill v2-pill-good">🌍 ${escapeHtml(q.target_planet_name || '宜居星')}</span>
        </div>
        ${settleAction}
        <div class="v2-settle-cards">
          <button type="button" class="v2-settle-card is-direct ${draft.mode === 'direct_rule' ? 'is-active' : ''}" data-settle-tab="direct_rule" data-sys="${escapeHtml(sys.id)}">
            <span class="v2-settle-card-title">👑 中央直辖</span>
            <strong class="v2-mono v2-gold">${fmt(q.direct_total_cost, 0)} Cr</strong>
            <small class="v2-mono v2-danger">税效 ${directEffPct}%</small>
          </button>
          <button type="button" class="v2-settle-card is-gov ${draft.mode === 'appointed_gov' ? 'is-active' : ''}" data-settle-tab="appointed_gov" data-sys="${escapeHtml(sys.id)}">
            <span class="v2-settle-card-title">📜 委派总督</span>
            <strong class="v2-mono v2-gold">${fmt(q.gov_total_cost, 0)} Cr</strong>
            <small class="v2-mono v2-cyan">${govMinPct}–${govMaxPct}</small>
          </button>
          <button type="button" class="v2-settle-card is-feudal ${draft.mode === 'feudal_fief' ? 'is-active' : ''}" data-settle-tab="feudal_fief" data-sys="${escapeHtml(sys.id)}">
            <span class="v2-settle-card-title">🛡 分封贵族</span>
            <strong class="v2-mono v2-good" data-settle-feudal-card-fee="${escapeHtml(sys.id)}">+${fmt(curCharterFee, 0)} 信用</strong>
            <small class="v2-mono">${feudalEffPct}% · ${num(q.noble_garrison_ships, 0)}舰</small>
          </button>
        </div>
        ${detailHtml}
      </div>
    `;
  }

  const inspectPlanet = id => onPlanet(id, 'district');
  const openMapPlanet = id => onPlanet(id, 'orbit');

  function mapPlanets(ctx, sys) {
    const rank = p => {
      if (p.id === ctx.myPolity?.capital_planet_id) return 0;
      if (!p.habitable) return 5;
      return { operational: 1, colony: 2, claimed: 3 }[parseStage(p.stage).kind] ?? 4;
    };
    return (sys?.planet_ids || []).map(pid => ctx.planetsMap.get(pid)).filter(Boolean)
      .sort((a, b) => rank(a) - rank(b));
  }

  function renderMapTab(ctx) {
    morphHtml(stageEl, '<div data-lord-map-system-panel></div>');
    renderMapDrawer(ctx);
  }

  function renderMapDrawer(ctx) {
    const drawerEl = stageEl.querySelector('[data-lord-map-system-panel]');
    if (!drawerEl) return;
    const sys = selectedSystemId ? ctx.systemsMap.get(selectedSystemId) : null;
    if (drawerEl.dataset.systemId !== (selectedSystemId ?? '')) {
      drawerEl.dataset.systemId = selectedSystemId ?? '';

      drawerEl.scrollTop = 0;
    }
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
    const planets = mapPlanets(ctx, sys);
    const sysFleets = ctx.myFleets.filter((f) => f.system_id === sys.id);
    const foreignPolity = !isMine && sys.owner_polity ? owner : null;
    const dipState = foreignPolity
      ? parseDiplomacy(foreignPolity.diplomacy_with_player ?? ctx.myPolity?.diplomacy?.[foreignPolity.id])
      : null;
    const resSummary = sortResourcesForDisplay(sys.resource_summary);

    const frontier = isSensorUnknown || isNeutral;
    const expansion = `<div class="v2-col frontier-actions">
          ${(isSensorUnknown || sys.can_survey || sys.survey_order) ? renderSurveyAgencyPanelHtml(ctx, sys) : ''}
          ${!isSensorUnknown && isNeutral ? `<button type="button" class="v2-btn ${sys.settle_quote?.can_settle ? 'v2-btn-sm v2-btn-ghost' : 'v2-btn-primary'}" data-tutorial-target="claim_and_colonize" data-cmd="claim_system" data-sys="${escapeHtml(sys.id)}">⚜ ${sys.settle_quote?.can_settle ? '仅宣称前哨主权（暂不殖民）' : '宣称星系主权'} (耗资 ${fmt(ctx.claimCost)} 信用)</button>` : ''}
          ${!isSensorUnknown && sys.settle_quote?.can_settle ? renderSettleDeckHtml(ctx, sys) : ''}
        </div>`;
    const quickJumpSystems = Array.from(ctx.systemsMap.values())
      .filter((s) => s.visibility === 'surveyed' || s.visibility === 'sensor')
      .map((s) => {
        const sPlanets = mapPlanets(ctx, s);
        const hasColonizable = sPlanets.some((p) => !p.owner_polity && p.habitable !== false && (p.stage === 'uncolonized' || p.stage?.kind === 'uncolonized'));
        const isOwned = s.owner_polity === ctx.myPolityId;
        const prio = hasColonizable ? 0 : s.visibility === 'sensor' ? 1 : isOwned ? 2 : 3;
        return { sys: s, hasColonizable, isOwned, prio };
      })
      .sort((a, b) => a.prio - b.prio || (a.sys.capital_hops ?? 99) - (b.sys.capital_hops ?? 99) || a.sys.id.localeCompare(b.sys.id))
      .slice(0, 12);

    morphHtml(drawerEl, `
      ${quickJumpSystems.length > 1 ? `
        <details class="v2-fold" data-fold-key="lord-map-quick-jump">
          <summary>🧭 快速跳转已探明 / 可拓荒星系 (${quickJumpSystems.length})</summary>
          <div class="v2-row">
            ${quickJumpSystems.map(({ sys: qs, hasColonizable, isOwned }) => `
              <button type="button" class="v2-btn v2-btn-xs ${qs.id === sys.id ? 'v2-btn-primary' : hasColonizable ? 'v2-btn-good' : qs.visibility === 'sensor' ? 'v2-btn-amber' : ''}" data-quick-select-sys="${escapeHtml(qs.id)}" title="${escapeHtml(qs.name || qs.id)}">
                ${hasColonizable ? '🌱 ' : qs.visibility === 'sensor' ? '🔭 ' : isOwned ? '👑 ' : ''}${escapeHtml(qs.name || qs.id)}
              </button>
            `).join('')}
          </div>
        </details>
      ` : ''}
      <div class="v2-card">
        <div class="v2-dossier-art">
          <img src="${LORD_ART.cartography}" alt="帝国星图浑天仪" decoding="sync">
          <div class="v2-dossier-art-scrim"></div>
          <div class="v2-dossier-art-content">
            <div>
              <div>${isSensorUnknown ? 'FRONTIER SENSOR CONTACT · UNSURVEYED' : 'IMPERIAL ASTROLABE DOSSIER'}</div>
              <strong class="v2-serif">${isSensorUnknown ? '🔭 ' : '✦ '}${escapeHtml(sys.name || sys.id)}</strong>
            </div>
            <span class="v2-pill ${isSensorUnknown ? 'v2-pill-cyan' : isMine ? 'v2-pill-gold' : isNeutral ? 'v2-pill' : 'v2-pill-danger'}">${isSensorUnknown ? '待深空勘探' : isMine ? '皇家领土' : isNeutral ? '无主星域' : escapeHtml(owner?.name || sys.owner_polity)}</span>
          </div>
        </div>

        ${frontier ? expansion : ''}
        <div class="v2-stat-grid">
          <div class="v2-stat-box"><span>恒星光谱</span><strong>${escapeHtml(starClassLabel(sys.star_class))}</strong></div>
          <div class="v2-stat-box"><span>首都航道距</span><strong>${hop != null ? `${hop} 跳` : '未连通'}</strong></div>
          <div class="v2-stat-box"><span>直辖征税效率</span><strong class="v2-gold">${effPct != null ? `${effPct}%` : '--'}</strong></div>
          <div class="v2-stat-box"><span>星堡防御</span><strong>${isSensorUnknown ? '未知' : isNeutral ? '未建前哨' : `${Math.round(num(sys.starbase_hp) / 1000)}/${Math.round(num(sys.starbase_max_hp) / 1000)}`}</strong></div>
        </div>

        ${(sys.monthly_tax != null || num(sys.total_population_persons) > 0 || sys.military_persons != null || num(sys.stationed_ship_count) > 0) ? `
          <div class="brief">
            <div>👑 星系国政与军力总览</div>
            <div class="v2-row">
              ${sys.monthly_tax != null ? (() => {
                const st = getImperialMetricSpec('tax');
                return `<span class="v2-pill v2-res-pill v2-mono" style="--resource:${st.color}">${imperialMetricIconSvg('tax', 12)}<span>税收 ${fmt(sys.monthly_tax, 1)}/月</span></span>`;
              })() : ''}
              ${num(sys.total_population_persons) > 0 ? (() => {
                const st = getImperialMetricSpec('pop');
                return `<span class="v2-pill v2-res-pill v2-mono" style="--resource:${st.color}">${imperialMetricIconSvg('pop', 12)}<span>人口 ${fmtPop(sys.total_population_persons)}</span></span>`;
              })() : ''}
              ${sys.military_persons != null ? (() => {
                const st = getImperialMetricSpec('troops');
                return `<span class="v2-pill v2-res-pill v2-mono" style="--resource:${st.color}">${imperialMetricIconSvg('troops', 12)}<span>军队 ${fmtPop(sys.military_persons)}</span></span>`;
              })() : ''}
              ${(() => {
                const sc = num(sys.stationed_ship_count, sysFleets.reduce((s, f) => s + (f.ship_ids?.length || 0), 0));
                if (sc <= 0 && !isMine) return '';
                const st = getImperialMetricSpec('ships');
                return `<span class="v2-pill v2-res-pill v2-mono" style="--resource:${st.color}">${imperialMetricIconSvg('ships', 12)}<span>舰船 ${sc} 艘</span></span>`;
              })()}
            </div>
          </div>
        ` : ''}

        ${resSummary.length > 0 ? `
          <div class="brief">
            <div>💎 星系矿脉与自然储量参考</div>
            <div class="v2-row">
              ${resSummary.map((r) => {
                const st = getResourceSpec(r.resource_id);
                return `<span class="v2-pill v2-res-pill v2-mono" style="--resource:${st.color}">${resourceIconSvg(r.resource_id, 12)}<span>${escapeHtml(resLabel(r.resource_id))} ${fmt(r.total_capacity, 0)}/月</span></span>`;
              }).join('')}
              ${sys.uncolonized_habitable_count > 0 ? `<span class="v2-pill v2-pill-good">🌍 可殖民宜居星 ×${sys.uncolonized_habitable_count}</span>` : ''}
            </div>
          </div>
        ` : ''}

        <div class="v2-row">
          ${sys.is_chokepoint ? '<span class="v2-pill v2-pill-gold">◆ 战略咽喉</span>' : ''}
          ${sys.is_contested_frontier ? '<span class="v2-pill v2-pill-purple">✦ 富矿争夺带</span>' : ''}
          ${sys.blockaded_days > 0 ? `<span class="v2-wax-seal">⛔ 封锁 ${sys.blockaded_days} 日</span>` : ''}
          ${sys.occupied_by ? `<span class="v2-wax-seal">🚩 被 ${escapeHtml(ctx.politiesMap.get(sys.occupied_by)?.name || sys.occupied_by)} 全面占领</span>` : ''}
          ${!sys.occupied_by && sys.orbital_control_by && sys.orbital_control_by !== sys.owner_polity ? `<span class="v2-pill v2-pill-gold">🛰 ${escapeHtml(ctx.politiesMap.get(sys.orbital_control_by)?.name || sys.orbital_control_by)} 夺取制空权 · 待陆军登星</span>` : ''}
        </div>
        ${sys.orbital_control_by === ctx.myPolity?.id && sys.owner_polity !== ctx.myPolity?.id ? `
          <div class="v2-stage-glass">
            <div class="v2-between">
              <strong>🛰 我方轨道行动姿态</strong>
              <span class="v2-muted v2-mono">${escapeHtml(sys.orbital_stance || 'blockade_only')}</span>
            </div>
            <div class="v2-row">
              ${[['blockade_only', '⛔ 严密封锁'], ['selective_bombard', '🎯 精准炸工事'], ['heavy_siege', '🔥 重火力压制']].map(([stVal, stLbl]) => `
                <button type="button" class="v2-btn v2-btn-sm ${(sys.orbital_stance || 'blockade_only') === stVal ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                  data-orbital-sys="${escapeHtml(sys.id)}" data-orbital-stance="${stVal}">${stLbl}</button>
              `).join('')}
            </div>
          </div>
        ` : ''}

        <div class="v2-col">
          ${!frontier ? expansion : ''}
          ${ctx.royalFleets.length > 0 ? `
            <div class="v2-row">
              <select class="v2-select" data-dispatch-fleet>
                ${ctx.royalFleets.map((f) => `<option value="${escapeHtml(f.id)}">${escapeHtml(f.name)} (${f.ship_ids?.length || 0}舰 · ${escapeHtml(ctx.systemsMap.get(f.system_id)?.name || f.system_id)})</option>`).join('')}
              </select>
              <button type="button" class="v2-btn v2-btn-sm" data-action="dispatch-fleet" data-dest="${escapeHtml(sys.id)}">${isSensorUnknown ? '派舰探索' : '调遣进驻'}</button>
            </div>
          ` : ''}
          ${foreignPolity ? `
            <div class="v2-between">
              <div>
                <div>${escapeHtml(foreignPolity.name)}</div>
                <span class="${dipState.cls}">${dipState.label}</span>
              </div>
              <div class="v2-row">
                ${dipState.key !== 'war' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-diplomacy="declare_war" data-target="${escapeHtml(foreignPolity.id)}">⚔ 宣战</button>` : `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-diplomacy="offer_peace" data-target="${escapeHtml(foreignPolity.id)}">🕊 议和</button>`}
                ${dipState.key === 'peace' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-diplomacy="open_market" data-target="${escapeHtml(foreignPolity.id)}">🤝 互开市场</button>` : ''}
                ${dipState.key === 'trade_pact' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-diplomacy="close_market" data-target="${escapeHtml(foreignPolity.id)}">🔒 关市场</button>` : ''}
              </div>
            </div>
          ` : ''}
        </div>
      </div>

      <div class="v2-card">
        <div class="v2-card-title"><span>行星天体与矿脉档案</span><span class="v2-mono v2-muted">${isSensorUnknown ? '迷雾遮蔽' : `${planets.length} 颗`}</span></div>
        ${isSensorUnknown ? '<div class="v2-empty">该星系尚处星际迷雾之中。请在上方委托星海勘探公司探索或派遣舰队进驻，即可探明行星宜居度与战略矿脉！</div>' : planets.length === 0 ? '<div class="v2-empty">本星系为深空航标，无行星天体。</div>' : planets.map((p) => {
          const stg = parseStage(p.stage);
          const govRec = ctx.govPlanetsMap.get(p.id);
          const govInfo = govRec ? parseGov(govRec) : (p.governance_mode && p.governance_mode !== 'none' ? parseGov(p.governance_mode) : null);
          const feudalLocked = isMine && isPlanetFeudalLocked(govRec, govInfo);
          const isGovPlanet = isMine && govInfo?.mode === 'appointed_gov';
          const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);
          const canColonize = isMine && p.habitable && stg.kind === 'claimed';
          const handledBySettleDeck = Boolean(sys.settle_quote?.can_settle && sys.settle_quote.target_planet_id === p.id);
          const capital = p.id === ctx.myPolity?.capital_planet_id;
          return `
            <div class="v2-map-planet-card ${capital ? 'is-capital' : ''}" data-open-map-planet="${escapeHtml(p.id)}">
              <div class="v2-planet-row-head">
                ${planetOrbSvg(p.planet_class, p.id, 38)}
                <div>
                  <strong>${escapeHtml(p.name || p.id)}</strong>
                  <div class="v2-row v2-map-planet-badges">
                    ${capital ? '<span class="v2-pill v2-pill-gold">👑 首都</span>' : ''}
                    ${p.habitable ? '<span class="v2-pill v2-pill-good">🌍 宜居</span>' : '<span class="v2-pill v2-muted">🪨 非宜居</span>'}
                    <span class="v2-pill ${stg.kind === 'colony' ? 'v2-pill-warn' : ''}">${escapeHtml(stg.label)}</span>
                  </div>
                  <div class="v2-row v2-muted">
                    <span>${escapeHtml(planetClassLabel(p.planet_class))}</span>
                    <span>· 可工作人口 <b class="v2-mono">${fmt(p.population)} POP</b></span>
                    ${govInfo ? `<span>· ${escapeHtml(govInfo.label)}</span>` : ''}
                  </div>
                </div>
              </div>
              <button type="button" class="v2-btn v2-btn-sm v2-map-planet-open" data-map-planet-action>
                ${capital ? '👑 展开首都与家族分区' : '🪐 检视星球'}
              </button>
              ${feudalLocked ? `<div>${renderFeudalLockBannerHtml(true)}</div>` : ''}
              ${isGovPlanet && (stg.kind === 'operational' || stg.kind === 'colony') ? `<div>${renderGovernorRetentionSliderHtml(p.id, govRec, { compact: true })}</div>` : ''}
              ${stg.kind === 'operational' ? `
                <div class="v2-row">
                  <span class="v2-pill v2-pill-gold">税基 ${fmt(num(p.economy?.city_consumption_tax) + num(p.economy?.corporate_tax_total), 1)}/月</span>
                  <span class="v2-pill v2-pill-good">GDP ${fmt(p.economy?.monthly_gdp, 0)}/月</span>
                  <span class="v2-pill">稳定 ${fmtBp(p.stability_bp)}</span>
                  <span class="v2-pill ${num(p.crime_bp) > 2500 ? 'v2-pill-danger' : ''}">犯罪 ${fmtBp(p.crime_bp)}</span>
                </div>
                ${isMine ? `
                  <div class="v2-row">
                    <button type="button" class="v2-btn v2-btn-sm ${feudalLocked ? 'v2-btn-ghost' : 'v2-btn-primary'}" data-inspect-planet="${escapeHtml(p.id)}">${feudalLocked ? '👁 查看封地档案（不可干预）' : '🏛 行星建设 / 地方保护'}</button>
                    ${!feudalLocked && p.id !== ctx.myPolity?.capital_planet_id && (!govInfo || govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy') ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-jump-enfeoff="${escapeHtml(p.id)}">👑 分封 / 派官</button>` : ''}
                  </div>
                ` : ''}
              ` : ''}
              ${canColonize ? (handledBySettleDeck
                ? '<div data-stop-planet-open>↑ 请在上方「选择新星开拓体制」中一键决定直辖 / 总督 / 分封开拓</div>'
                : `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-tutorial-target="claim_and_colonize" data-cmd="colonize_planet" data-planet="${escapeHtml(p.id)}">🏛 派遣殖民团建城 (耗资 ${fmt(ctx.colonizeCost)} · 12月完工)</button>`) : ''}
              ${deps.length ? `
                <div class="v2-col">
                  ${deps.map((d) => {
                    const isAuctioning = ctx.activeAuctionDepositIds.has(d.id);
                    return `
                      <div class="v2-between">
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

      ${renderBlindBoxStarMapAlertsHtml(ctx.raw)}
      ${/* --- [p5a-swarm-multicorp] --- */ renderVoidSwarmMapAlertHtml(ctx.raw)}

      ${sysFleets.length ? `
        <div class="v2-card">
          <div class="v2-card-title"><span>驻泊皇家舰队</span><span class="v2-mono">${sysFleets.length} 支</span></div>
          ${sysFleets.map((f) => `<div class="v2-between"><strong>⚜ ${escapeHtml(f.name)}</strong><span class="v2-mono">${f.ship_ids?.length || 0} 艘 · ${DOCTRINE_LABELS[f.doctrine] || f.doctrine}</span></div>`).join('')}
        </div>
      ` : ''}
    `);
  }

  // ==================== TAB 1B: PURE-CREDIT FISCAL, 8-SECTOR INDEPENDENT FIRMS & LOCAL PROTECTION ====================
  function renderPlanetsTab(ctx) {
    const vg = ctx.raw?.military?.vanguard;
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

    const stg = parseStage(p.stage);
    const isOp = stg.kind === 'operational';
    const isCapital = p.id === ctx.myPolity?.capital_planet_id;
    const govRec = ctx.govPlanetsMap.get(p.id);
    const govInfo = parseGov(govRec || p.governance_mode);
    const isDirect = govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy';
    const feudalLocked = isPlanetFeudalLocked(govRec, govInfo);
    const canManage = isPlanetManageable(govRec, govInfo);
    const canInvest = isPlanetInvestable(govRec, govInfo);
    const lockLbl = delegatedLockLabel(govInfo);
    const isFief = feudalLocked;
    const isGov = govInfo.mode === 'appointed_gov';
    const houseObj = isFief ? ctx.houses.find((h) => h.planet_id === p.id) : null;
    const govObj = isGov ? ctx.governors.find((g) => g.planet_id === p.id) : null;

    const econ = p.economy || {};
    const endow = p.endowment || {};
    const dev = p;
    const policy = p.industry_policy || { import_barrier_bp: 0, local_preference_bp: 0, anti_takeover_until_month: 0, protected_sector: null };
    const shieldOn = Boolean(p.anti_takeover_active);
    const firms = Array.isArray(p.firms) ? p.firms : [];
    const civicMap = p.civic_projects || {};
    const civicQueue = Array.isArray(p.civic_queue) ? p.civic_queue : [];
    const wondersList = Array.isArray(ctx.fiscal?.wonders) ? ctx.fiscal.wonders : [];
    const wonderByKind = new Map(wondersList.map((w) => [w.kind, w]));
    const cityTaxBp = num(p.effective_city_consumption_tax_bp, 1000);
    const deps = (p.deposit_ids || []).map((did) => ctx.depositsMap.get(did)).filter(Boolean);
    const showOverAlert = isOp && isDirect && !isCapital;
    const expandedDelegate = openGovFormPlanet.has(p.id);

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-planets">
        <section class="planet-rule">
        ${isDirect && vg?.monarch_away_direct_rule_locked ? `<aside class="vg-royal-alert" role="alert" data-morph-key="planet-royal-alert">
          <strong>⚠ 御驾离京 · ${escapeHtml(vg.monarch_away_reason_zh)}</strong>
          <button type="button" class="v2-btn" data-jump-tab="warroom" data-jump-section="army">⚔ 前往装甲整备殿召回皇帝</button>
        </aside>` : ''}

        </section><section class="planet-district">
        ${p.queue?.length || civicQueue.length ? `
          <section class="v2-card" data-morph-key="construction-${escapeHtml(p.id)}">
            <div class="v2-card-title"><span>🏗 行星施工队列</span></div>
            ${[...toList(p.queue), ...civicQueue].map(j => {
              const kind = j.project || j.target?.district || j.target?.building;
              const catalog = j.project ? ctx.civicProjectCatalog : j.target?.district ? ctx.districtCatalog : ctx.buildingCatalog;
              const refund = p.construction_refunds?.[j.id];
              return `<div class="v2-between" data-morph-key="${escapeHtml(j.id)}">
                <strong>${escapeHtml(catalog.find(x => x.kind === kind)?.name || kind)}${j.target_level ? ` Lv.${j.target_level}` : ''}</strong>
                <span class="v2-mono">剩 ${j.months_left}/${j.total_months} 月</span>
                ${canManage && refund != null ? `<span class="v2-row"><small class="v2-muted">可退 ${fmt(refund, 3)} Cr</small>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-construction="${escapeHtml(j.id)}" data-planet="${escapeHtml(p.id)}">✕ 取消</button></span>` : escapeHtml(j.funded_by)}
              </div>`;
            }).join('')}
          </section>` : ''}

        </section><section class="planet-rule">
        ${showOverAlert ? `
          <div class="v2-domain-alert">
            <div>
              <strong>⚠ 「${escapeHtml(p.name)}」处于低效非首都直辖：征税效率仅 <span class="v2-mono">${Math.round(num(p.direct_rule_eff_bp, 4500) / 100)}%</span>，行政耗费约 <span class="v2-mono">${fmt(p.direct_rule_admin_est, 0)}</span>/月！</strong>
              <div class="v2-muted">分封世袭贵族可享 90% 税效并由贵族 AI 制定地方产业保护与资助本地企业；委派流官总督可获当代高忠诚与短期高额解缴。</div>
            </div>
            <button type="button" class="v2-btn v2-btn-primary" data-toggle-gov-form="${escapeHtml(p.id)}">${expandedDelegate ? '收起分封诏书' : '👑 立即分封贵族 / 委派总督'}</button>
          </div>
          ${expandedDelegate ? `
            <div class="v2-grid-2">
              <form class="v2-card v2-col" data-form-enfeoff="${escapeHtml(p.id)}">
                <div class="v2-between">
                  <strong>🛡 册封世袭贵族（92% 税效 · 自主扩城深耕）</strong>
                  <span class="v2-pill v2-pill-good v2-mono" data-enfeoff-charter-preview="${escapeHtml(p.id)}">👑 国库立收册封金 +${fmt(p.enfeoff_charter_fee_to_lord, 0)} 信用</span>
                </div>
                <div class="v2-row">
                  <input class="v2-input" name="house_name" value="${escapeHtml(p.name)}氏族" required>
                  <input class="v2-input v2-mono" name="due_pct" type="number" min="15" max="60" value="30" data-enfeoff-due-input="${escapeHtml(p.id)}" title="上贡(%) · 越低则当场册封金越高">
                  <input class="v2-input v2-mono" name="seed_grant" type="number" min="0" max="10000" value="0" title="可选皇室启动赐金">
                  <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">颁布分封诏书</button>
                </div>
              </form>
              <form class="v2-card v2-col" data-form-appoint="${escapeHtml(p.id)}">
                <strong>📜 委派流官总督（当代高忠 · 须防贪墨重税）</strong>
                <div class="v2-row">
                  <select class="v2-select" name="candidate_id" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
                    ${ctx.candidates.length === 0 ? '<option value="">候选池暂空</option>' : ctx.candidates.map((c) => `<option value="${escapeHtml(c.id)}">${escapeHtml(c.name)} · 能力${fmtBp(c.ability_bp)} · 「${escapeHtml(c.trait_hint)}」</option>`).join('')}
                  </select>
                  <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${ctx.candidates.length === 0 ? 'disabled' : ''}>钦点赴任</button>
                </div>
              </form>
            </div>
          ` : ''}
        ` : ''}

        ${(isFief || isGov) ? `
          <div class="v2-card">
            <div class="v2-between">
              <div class="v2-row">
                ${isFief && houseObj ? portraitMedallionSvg({ id: houseObj.id, houseId: houseObj.id, generation: num(houseObj.generation, 0) + 1, headName: houseObj.head_name, kind: 'noble', color: houseObj.crest_color || houseCrestColor(houseObj.id), size: 48, instanceId: `pl_${houseObj.id}` }) : ''}
                ${isGov && govObj ? portraitMedallionSvg({ id: govObj.id, kind: 'governor', size: 48, instanceId: `pl_${govObj.id}` }) : ''}
                <div>
                  <strong class="v2-serif">
                    ${isFief ? `🛡 世袭封地 · ${escapeHtml(houseObj?.name || '贵族领地')}` : `📜 流官辖区 · 总督 ${escapeHtml(govObj?.name || '')}`}
                  </strong>
                  <div>${escapeHtml(p.last_ai_note || (isFief ? '🏰 贵族 AI 自主制定封地行业税与地方产业保护' : '📜 总督 AI 自主执行辖区征税与市政营建'))}</div>
                </div>
              </div>
              <div class="v2-row">
                ${isFief ? `
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-jump-tab="court">👑 前往外廷（武装削藩）</button>
                ` : `
                  <span class="v2-pill">辖区公账 ${fmt(govRec?.local_treasury, 2)} Cr</span>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-invest-planet="${escapeHtml(p.id)}" data-amount="300" ${canInvest ? '' : 'disabled'}>💰 拨款注资 (300)</button>
                `}
              </div>
            </div>
            <div class="v2-muted">消费税、企业税、人口税与地租由地方统筹。上月税租解缴 ${fmt(govRec?.last_tax_remitted,2)} Cr。矿权收入按相同比例另计。</div>
            ${isGov ? '<div class="v2-muted">辖区产业、税政与营建由总督管理。可调整留成、拨款或解任总督。</div>' : ''}
            ${isFief ? renderFeudalLockBannerHtml(false) : ''}
            ${isGov ? renderGovernorRetentionSliderHtml(p.id, govRec) : ''}
          </div>
        ` : ''}

        </section>
        ${!isOp ? `
          <div class="v2-card"><div class="v2-empty">🚧 「${escapeHtml(p.name)}」尚在 ${escapeHtml(stg.label)}，建城完工后将自动孕育各行业独立企业并纳入帝国统一市场。</div></div>
        ` : `
          <section class="planet-economy">
          <!-- Continuous Natural Endowment Ceilings & Urban Consumption Tax Bar -->
          <div class="v2-grid-2">
            <div class="v2-card">
              <div class="v2-between">
                <strong class="v2-serif">🌍 自然资源储备上限与品位（边际递减约束）</strong>
                <span class="v2-pill v2-pill-cyan">👥 民工 ${fmt(econ.labor_available, 0)} · 岗 ${fmt(econ.jobs_total, 0)}</span>
              </div>
              <div class="v2-endow-grid">
                <div class="v2-endow-box">
                  <div class="v2-between"><span>矿产品位</span><strong>${endow.mineral_grade_bp} bp</strong></div>
                  <progress max="${endow.mineral_recoverable}" value="${endow.mineral_extracted}"></progress>
                  <small>已采 ${fmt(endow.mineral_extracted, 0)} / ${fmt(endow.mineral_recoverable, 0)} · 峰 ${fmt(endow.mineral_flow_cap, 0)}/月</small>
                </div>
                <div class="v2-endow-box">
                  <div class="v2-between"><span>稀有气品位</span><strong>${endow.rare_gas_grade_bp} bp</strong></div>
                  <progress max="${endow.rare_gas_recoverable}" value="${endow.rare_gas_extracted}"></progress>
                  <small>已采 ${fmt(endow.rare_gas_extracted, 0)} / ${fmt(endow.rare_gas_recoverable, 0)} · 峰 ${fmt(endow.rare_gas_flow_cap, 0)}/月</small>
                </div>
                <div class="v2-endow-box">
                  <div class="v2-between"><span>⚡ 能源承载上限</span><strong class="v2-mono v2-cyan">${fmt(endow.energy_flow_cap, 0)}/月</strong></div>
                  <div class="v2-mono v2-muted">品位 ${(num(endow.energy_grade_bp, 10000) / 10000).toFixed(2)}x · 可再生上限</div>
                </div>
                <div class="v2-endow-box">
                  <div class="v2-between"><span>🌾 生态农业上限</span><strong class="v2-mono v2-good">${fmt(endow.agri_flow_cap, 0)}/月</strong></div>
                  <div class="v2-mono v2-muted">品位 ${(num(endow.agri_grade_bp, 10000) / 10000).toFixed(2)}x · 可再生上限</div>
                </div>
              </div>
            </div>

            <!-- City Consumption Tax & Local Industry Protection Policy -->
            <div class="v2-card">
              <div class="v2-between">
                <strong class="v2-serif">🏙 城市消费税 &amp; 🛡 地方产业保护政策</strong>
                <span class="v2-pill ${shieldOn ? 'v2-wax-seal' : ''}">${shieldOn ? '🛡 反恶意收购保护中' : '市场自由并购'}</span>
              </div>
              <div class="v2-between">
                <div>
                  居民薪资 <b class="v2-mono">${fmt(econ.household_wage_income, 1)}</b> · 消费 <b class="v2-mono">${fmt(econ.city_consumption_spend, 1)}</b> → 税入 <b class="v2-mono v2-good">+${fmt(econ.city_consumption_tax, 1)} Cr/月</b>
                </div>
                <div class="v2-row">
                  <button type="button" class="v2-btn v2-btn-sm" ${!canManage || cityTaxBp <= 0 ? 'disabled' : ''} data-city-tax="${escapeHtml(p.id)}" data-bp="${Math.max(0, cityTaxBp - 200)}">−2%</button>
                  <strong class="v2-mono v2-gold">${(cityTaxBp / 100).toFixed(0)}%</strong>
                  <button type="button" class="v2-btn v2-btn-sm" ${!canManage || cityTaxBp >= 2500 ? 'disabled' : ''} data-city-tax="${escapeHtml(p.id)}" data-bp="${Math.min(2500, cityTaxBp + 200)}">＋2%</button>
                </div>
              </div>
              <div class="v2-row">
                <span class="v2-muted">跨星壁垒 (<b class="v2-mono v2-gold">${Math.round(num(policy.import_barrier_bp, 0) / 100)}%</b>):</span>
                ${[0, 500, 1000, 1500].map((bp) => `
                  <button type="button" class="v2-btn v2-btn-sm ${num(policy.import_barrier_bp) === bp ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    ${!canManage ? 'disabled' : ''}
                    data-local-policy="${escapeHtml(p.id)}"
                    data-barrier="${bp}"
                    data-pref="${num(policy.local_preference_bp, 0)}"
                    data-shield="${shieldOn ? 'true' : 'false'}"
                    data-focus-sec="${escapeHtml(policy.protected_sector || '')}">${bp / 100}%</button>
                `).join('')}
                <span class="v2-muted">本地优先 (<b class="v2-mono v2-gold">${Math.round(num(policy.local_preference_bp, 0) / 100)}%</b>):</span>
                ${[0, 1500, 3000, 4500].map((bp) => `
                  <button type="button" class="v2-btn v2-btn-sm ${num(policy.local_preference_bp) === bp ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    ${!canManage ? 'disabled' : ''}
                    data-local-policy="${escapeHtml(p.id)}"
                    data-barrier="${num(policy.import_barrier_bp, 0)}"
                    data-pref="${bp}"
                    data-shield="${shieldOn ? 'true' : 'false'}"
                    data-focus-sec="${escapeHtml(policy.protected_sector || '')}">${bp / 100}%</button>
                `).join('')}
                <button type="button" class="v2-btn v2-btn-sm ${shieldOn ? 'v2-btn-danger' : ''}"
                  ${!canManage ? 'disabled' : ''}
                  data-local-policy="${escapeHtml(p.id)}"
                  data-barrier="${num(policy.import_barrier_bp, 0)}"
                  data-pref="${num(policy.local_preference_bp, 0)}"
                  data-shield="${shieldOn ? 'false' : 'true'}"
                  data-focus-sec="${escapeHtml(policy.protected_sector || '')}">
                  ${shieldOn ? '🛡 解除反收购令' : '🛡 开启6月反收购令 (35/月)'}
                </button>
              </div>
              <form class="v2-row" data-form-local-policy="${escapeHtml(p.id)}" data-shield="${shieldOn ? 'true' : 'false'}" data-focus-sec="${escapeHtml(policy.protected_sector || '')}">
                <span class="v2-muted">精确自定义:</span>
                <label class="v2-row">壁垒%<input class="v2-input v2-mono" name="barrier_pct" type="number" min="0" max="15" step="1" value="${Math.round(num(policy.import_barrier_bp, 0) / 100)}" ${!canManage ? 'disabled' : ''}></label>
                <label class="v2-row">本地优先%<input class="v2-input v2-mono" name="pref_pct" type="number" min="0" max="45" step="1" value="${Math.round(num(policy.local_preference_bp, 0) / 100)}" ${!canManage ? 'disabled' : ''}></label>
                <button type="submit" class="v2-btn v2-btn-sm v2-btn-ghost" ${!canManage ? 'disabled' : ''}>应用自定义</button>
              </form>
            </div>
          </div>

          ${planetDemographics(p)}

          <!-- Independent Per-Planet Domestic Sector Companies Ledger (with Quick Health Filter) -->
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title">
              <span>🏭 本星 ${firms.length} 大独立行业公司（调税影响利润与扩产 · 可设重点或资助）</span>
              <div class="v2-row">
                <div class="v2-seg">
                  ${(() => {
                    const distCnt = firms.filter((fm) => fm.suspended || num(fm.last_net_profit, 0) < 0).length;
                    const protCnt = firms.filter((fm) => policy.protected_sector === fm.sector).length;
                    const profCnt = firms.filter((fm) => !fm.suspended && num(fm.last_net_profit, 0) >= 0).length;
                    return [
                      { id: 'all', lbl: `全部 (${firms.length})` },
                      { id: 'distressed', lbl: `⚠ 亏损/停工 (${distCnt})` },
                      { id: 'protected', lbl: `★ 重点扶持 (${protCnt})` },
                      { id: 'profitable', lbl: `💰 盈利稳健 (${profCnt})` },
                    ].map((ft) => `<button type="button" class="${firmHealthFilter === ft.id ? 'is-active' : ''}" data-firm-health-filter="${ft.id}">${ft.lbl}</button>`).join('');
                  })()}
                </div>
                <span class="v2-mono v2-muted">企业税总计 <b class="v2-gold">+${fmt(econ.corporate_tax_total, 1)} Cr/月</b></span>
              </div>
            </div>
            <div class="v2-firm-grid">
              ${firms.filter((fm) => {
                if (firmHealthFilter === 'distressed') return fm.suspended || num(fm.last_net_profit, 0) < 0;
                if (firmHealthFilter === 'protected') return policy.protected_sector === fm.sector;
                if (firmHealthFilter === 'profitable') return !fm.suspended && num(fm.last_net_profit, 0) >= 0;
                return true;
              }).map((fm) => {
                const sec = fm.sector;
                const taxBp = num(fm.last_tax_rate_bp, 1500);
                const netP = num(fm.last_net_profit, 0);
                const shareBp = num(fm.last_sales_share_bp, 0);
                const utilBp = num(fm.last_utilization_bp, 0);
                const own = fm.ownership || {};
                const corpBp = num(own.player_corp_bp, 0);
                const parentBp = num(own.parent_firm_bp, 0);
                const isProtected = policy.protected_sector === sec;
                const ownBadge = corpBp > 5000
                  ? `<span class="v2-pill v2-pill-cyan">🏭 特许公司控股 ${Math.round(corpBp / 100)}%</span>`
                  : corpBp > 0
                    ? `<span class="v2-pill v2-pill-cyan">🏭 特许公司参股 ${Math.round(corpBp / 100)}%</span>`
                    : parentBp > 0
                      ? `<span class="v2-pill v2-pill-purple">🏢 跨星集团 ${Math.round(parentBp / 100)}%</span>`
                      : '<span class="v2-pill">独立民企</span>';
                const statusCls = fm.suspended || netP < 0 ? 'v2-pill-danger' : utilBp >= 7500 ? 'v2-pill-good' : 'v2-pill-gold';
                return `
                  <div class="v2-firm-card ${fm.suspended || num(fm.distress_months) >= 2 ? 'is-distressed' : ''}">
                    <div class="v2-between">
                      <div class="v2-row">
                        <span>${SECTOR_ICONS[sec] || '🏭'}</span>
                        <strong>${escapeHtml(fm.name)}</strong>
                        ${isProtected ? '<span class="v2-pill v2-pill-good">★ 减税-5%</span>' : ''}
                      </div>
                      <span class="v2-pill ${statusCls}">${escapeHtml(fm.last_status || '运营中')}</span>
                    </div>

                    <div class="v2-row">
                      ${ownBadge}
                      ${own.supply_contract_player_corp ? '<span class="v2-pill v2-pill-warn">🔗 40%直供特许公司</span>' : ''}
                      <span class="v2-pill v2-mono">规模 ${fmt(fm.installed_scale, 1)}</span>
                      <span class="v2-pill v2-mono">效率 ${Math.round(num(fm.efficiency_bp, 10000) / 100)}%</span>
                      ${num(fm.learning_bonus_bp, 0) > 0 ? `<span class="v2-pill v2-pill-good v2-mono" title="单一产业干中学专精曲线：累产 ${fmt(fm.cumulative_output, 0)} · 运营 ${num(fm.specialization_months, 0)} 月">🎯 专精 +${(num(fm.learning_bonus_bp, 0) / 100).toFixed(1)}%</span>` : ''}
                      <span class="v2-pill v2-mono">市占 ${fmtBp(shareBp)}</span>
                    </div>

                    <div class="v2-firm-metrics v2-mono">
                      <div><span>资本 / 估值</span><strong>${fmt(fm.capital_stock, 0)} / ${fmt(fm.valuation, 0)}</strong></div>
                      <div><span>产销 / 雇工</span><strong>${Math.round(utilBp / 100)}% · ${fmt(fm.labor_employed, 0)}人</strong></div>
                      <div><span>营收 / 成本</span><strong>${fmt(fm.last_revenue, 0)} / ${fmt(fm.last_input_cost, 0)}</strong></div>
                      <div><span>净利 / 现金</span><strong class="${netP >= 0 ? 'v2-good' : 'v2-danger'}">${netP >= 0 ? '+' : ''}${fmt(netP, 1)} · ${fmt(fm.cash, 0)}</strong></div>
                    </div>

                    ${fm.last_ma_note ? `<div>📌 ${escapeHtml(fm.last_ma_note)}</div>` : ''}

                    <div class="v2-between">
                      <div class="v2-row">
                        <span class="v2-muted">行业税</span>
                        <button type="button" class="v2-btn v2-btn-sm" ${!canManage || taxBp <= 0 ? 'disabled' : ''} data-sector-tax="${escapeHtml(sec)}" data-planet="${escapeHtml(p.id)}" data-bp="${Math.max(0, taxBp - 500)}">−5%</button>
                        <strong class="v2-mono v2-gold">${Math.round(taxBp / 100)}%</strong>
                        <button type="button" class="v2-btn v2-btn-sm" ${!canManage || taxBp >= 4500 ? 'disabled' : ''} data-sector-tax="${escapeHtml(sec)}" data-planet="${escapeHtml(p.id)}" data-bp="${Math.min(4500, taxBp + 500)}">＋5%</button>
                        <span class="v2-mono v2-good">+${fmt(fm.last_tax_paid, 1)}</span>
                      </div>
                      <div class="v2-row">
                        ${!canManage ? `<span class="v2-pill ${isFief ? 'v2-pill-purple' : 'v2-pill-cyan'}">🔒 ${escapeHtml(lockLbl)}</span>` : `
                          <button type="button" class="v2-btn v2-btn-sm ${isProtected ? 'v2-btn-good' : 'v2-btn-ghost'}" data-local-policy="${escapeHtml(p.id)}" data-barrier="${num(policy.import_barrier_bp, 0)}" data-pref="${num(policy.local_preference_bp, 0)}" data-shield="${shieldOn ? 'true' : 'false'}" data-focus-sec="${isProtected ? '' : escapeHtml(sec)}" title="将该行业设为本星重点减税(-5%)扶持对象">${isProtected ? '✓重点' : '设重点'}</button>
                          <input type="number" class="v2-input v2-mono" data-firm-sub-amt="${escapeHtml(p.id)}:${escapeHtml(sec)}" value="250" min="50" max="5000" step="50" title="自定义资助金额 (Cr)">
                          <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-subsidize-firm="${escapeHtml(p.id)}" data-sector="${escapeHtml(sec)}" data-amount="250">💰 资助</button>
                        `}
                      </div>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

          </section><section class="planet-district">
          <!-- Lord Pure-Credit Spending Deck: Planetary Civic Infrastructure + Empire Palace & Wonders + Player B Subsidy -->
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title">
              <span>🏗 领主纯信用币基建发包（承建商自动在国内市场采购建材施工，拉动企业需求）</span>
              ${civicQueue.length > 0 ? `<span class="v2-pill v2-pill-warn">🏗 在建 ${civicQueue.length}/2</span>` : ''}
            </div>
            <div class="v2-bldg-grid">
              ${ctx.civicProjectCatalog.map((pr) => {
                const lv = num(civicMap[pr.kind], 0);
                const maxed = lv >= num(pr.max_level, 3);
                return `
                  <div class="v2-bldg-slot">
                    <div class="v2-between">
                      <strong>${CIVIC_ICONS[pr.kind] || '🏛'} ${escapeHtml(pr.name)}</strong>
                      <span class="v2-pill v2-pill-gold v2-mono">Lv.${lv}/${pr.max_level}</span>
                    </div>
                    <div class="v2-muted">${escapeHtml(pr.summary)}</div>
                    <div class="v2-between">
                      <span class="v2-mono v2-gold">💰 ${pr.cost_trade} Cr · ${pr.build_months}月</span>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-build-civic="${escapeHtml(pr.kind)}" data-planet="${escapeHtml(p.id)}" ${!canManage || maxed || civicQueue.length >= 2 ? 'disabled' : ''}>${!canManage ? escapeHtml(lockLbl) : maxed ? '已满级' : '出资兴建'}</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>

            <div class="v2-choice-section-title">
              <span>👑 皇室宫殿、星际奇观与国家垄断公司扶持（纯信用币消费）</span>
              <div class="v2-row">
                <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-subsidize-corp="500">🏭 资助特许公司 500 Cr</button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-subsidize-corp="1000">🏭 扶持特许公司 1000 Cr</button>
                <form class="v2-row" data-form-subsidize-corp>
                  <input class="v2-input v2-mono" name="amount" type="number" min="50" max="10000" step="50" value="300" title="自定义资助帝国特许公司金额">
                  <button type="submit" class="v2-btn v2-btn-sm v2-btn-ghost">自定义注资</button>
                </form>
              </div>
            </div>
            <div class="v2-grid-4">
              ${ctx.wonderCatalog.map((w) => {
                const prog = wonderByKind.get(w.kind);
                const done = Boolean(prog?.completed);
                const building = Boolean(prog && !done);
                return `
                  <div class="v2-bldg-slot" data-built="${!!done}">
                    <div class="v2-between">
                      <strong>${WONDER_ICONS[w.kind] || '👑'} ${escapeHtml(w.name)}</strong>
                      <span class="v2-pill ${done ? 'v2-pill-good' : building ? 'v2-pill-warn' : ''}">${done ? '✓ 已竣工' : building ? `剩 ${prog.months_left} 月` : '未敕建'}</span>
                    </div>
                    <div class="v2-muted">${escapeHtml(w.summary)}</div>
                    <div class="v2-between">
                      <span class="v2-mono v2-gold">💰 ${w.cost_trade} Cr · ${w.build_months}月</span>
                      ${building ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-wonder="${escapeHtml(w.kind)}">✕ 取消奇观施工</button>` : `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-start-wonder="${escapeHtml(w.kind)}" ${done ? 'disabled' : ''}>${done ? '荣耀永存' : '敕建工程'}</button>`}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

          </section><section class="planet-rule">
          ${deps.length ? `
            <details class="v2-fold" data-fold-key="planet_io_detail" ${openFoldKeys.has('planet_io_detail') ? 'open' : ''}>
              <summary>
                <div class="v2-row"><strong>⛏ 可选矿脉特许开采租约（将富矿发包给特许公司直采）</strong><span class="v2-pill">${deps.length} 处矿脉</span></div>
                <span class="v2-fold-chevron"></span>
              </summary>
              <div class="v2-fold-body">
                ${deps.map((dep) => {
                  const isAuctioning = ctx.activeAuctionDepositIds.has(dep.id);
                  return `
                    <div class="v2-between">
                      <span>⛏ <b>${escapeHtml(resLabel(dep.resource_id))}</b> · 品位 ${(num(dep.richness_bp, 10000) / 10000).toFixed(2)}x · 储量 ${fmt(dep.remaining_reserve)}</span>
                      ${dep.concession_id ? '<span class="v2-pill v2-pill-cyan">已特许开采</span>' : isAuctioning ? '<span class="v2-pill v2-pill-warn">竞标中</span>' : `<button type="button" class="v2-btn v2-btn-sm" data-quick-auction="${escapeHtml(dep.id)}" ${!canManage ? 'disabled' : ''}>${!canManage ? escapeHtml(lockLbl) : '发包采矿租约'}</button>`}
                    </div>
                  `;
                }).join('')}
              </div>
            </details>
          ` : ''}

          </section>
          <details class="v2-fold planet-district" data-fold-key="planet_legacy_controls" ${stageEl.dataset.lens === 'district' || openFoldKeys.has('planet_legacy_controls') ? 'open' : ''}>
            <summary>
              <div class="v2-row"><strong>🏛 进阶行星市政区划、特种建筑、单星传统税制与储运配置</strong><span class="v2-pill">区划 ${dev.used_districts}/${num(dev.max_districts, 12)} · 建筑 ${(dev.buildings || []).length}</span></div>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body">
              <!-- Districts -->
              <div>
                <div class="v2-muted">行省市政区划（扩建住房与基础承载）</div>
                <div class="v2-district-grid">
                  ${(ctx.districtCatalog || []).map((d) => {
                    const cnt = num((dev.districts || {})[d.kind], 0);
                    return `
                      <div class="v2-district-tile">
                        <div class="v2-between"><strong>${escapeHtml(d.name || d.kind)}</strong><span class="v2-mono v2-gold">${cnt} 座</span></div>
                        <div class="v2-muted">${escapeHtml(d.summary || '')}</div>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-build-district="${escapeHtml(d.kind)}" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}>＋ 兴建 (${d.cost_trade || 180} Cr)</button>
                      </div>
                    `;
                  }).join('')}
                </div>
              </div>
              <!-- Buildings + Demolish -->
              <div>
                <div class="v2-muted">特种星球建筑（已建 ${(dev.buildings || []).length} 座 · 可新建或拆除）</div>
                <div class="v2-row">
                  ${(dev.buildings || []).length === 0 ? '<span class="v2-muted">暂无特种建筑</span>' : (dev.buildings || []).map((bk) => {
                    const bm = (ctx.buildingCatalog || []).find((x) => x.kind === bk);
                    return `<span class="v2-pill v2-pill-gold">${escapeHtml(bm?.name || bk)} <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-demolish-bldg="${escapeHtml(bk)}" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''} title="拆除该建筑">✕</button></span>`;
                  }).join('')}
                </div>
                <div class="v2-row">
                  ${(ctx.buildingCatalog || []).map((b) => `
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-build-building="${escapeHtml(b.kind)}" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}>＋ ${escapeHtml(b.name || b.kind)} (${b.cost_trade || 220} Cr)</button>
                  `).join('')}
                </div>
              </div>
              <!-- Per-Planet Legacy Tax Override -->
              ${(() => {
                const pTax = p.tax || {};
                const useDef = pTax.use_empire_default !== false;
                const pPoll = pTax.poll_tax_tier || ctx.fiscal?.poll_tax_tier || 'medium';
                const pInd = num(pTax.industry_tax_bp, 1500);
                const pCons = new Set(Array.isArray(pTax.consumption_tax_goods) ? pTax.consumption_tax_goods : []);
                return `
                  <div class="brief">
                    <div class="v2-between">
                      <span class="v2-muted">单星独立税则覆盖 (${useDef ? '跟随帝国默认' : '独立覆盖生效'})</span>
                      <div class="v2-row">
                        <button type="button" class="v2-btn v2-btn-sm ${useDef ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-mode="${escapeHtml(p.id)}" data-use-default="true" data-poll="${escapeHtml(pPoll)}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>跟随帝国默认</button>
                        <button type="button" class="v2-btn v2-btn-sm ${!useDef ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-mode="${escapeHtml(p.id)}" data-use-default="false" data-poll="${escapeHtml(pPoll)}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>单星独立覆盖</button>
                      </div>
                    </div>
                    <div class="v2-row">
                      <span class="v2-muted">人头税档:</span>
                      ${POLL_TIERS.map((t) => `<button type="button" class="v2-btn v2-btn-sm ${pPoll === t.id ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-poll="${escapeHtml(p.id)}" data-tier="${t.id}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>${t.label}(${t.rate})</button>`).join('')}
                      <span class="v2-muted">工业税:</span>
                      ${[500, 1000, 1500, 2000, 2500].map((bp) => `<button type="button" class="v2-btn v2-btn-sm ${pInd === bp ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-ind="${escapeHtml(p.id)}" data-poll="${escapeHtml(pPoll)}" data-ind="${bp}" ${!canManage ? 'disabled' : ''}>${bp / 100}%</button>`).join('')}
                    </div>
                    <div class="v2-row">
                      <span class="v2-muted">单星消费税项:</span>
                      ${['food', 'consumer_goods', 'luxury_goods', 'energy'].map((g) => `<button type="button" class="v2-btn v2-btn-sm ${pCons.has(g) ? 'v2-btn-amber' : 'v2-btn-ghost'}" data-planet-tax-cons="${escapeHtml(p.id)}" data-good="${g}" data-poll="${escapeHtml(pPoll)}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>${pCons.has(g) ? '✓ ' : ''}${escapeHtml(resShort(g))}</button>`).join('')}
                    </div>
                  </div>
                `;
              })()}
              <!-- Legacy Planetary Routing -->
              ${(() => {
                const curR = (ctx.routingByPlanet && typeof ctx.routingByPlanet.get === 'function' ? ctx.routingByPlanet.get(p.id) : ctx.routingByPlanet?.[p.id]) || { depot_system_id: p.system_id, store_depot_bp: 2000, sell_domestic_bp: 6000, export_intl_bp: 2000 };
                const d = routingDrafts.get(p.id) || curR;
                if (!routingDrafts.has(p.id)) routingDrafts.set(p.id, { ...d });
                return `
                  <div class="v2-row">
                    <span class="v2-muted">旧版储运配额:</span>
                    <select class="v2-select" data-route-depot="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}>
                      ${ctx.ownedSystems.map((s) => `<option value="${escapeHtml(s.id)}" ${(d.depot_system_id || p.system_id) === s.id ? 'selected' : ''}>${escapeHtml(s.name)}</option>`).join('')}
                    </select>
                    <label>储备 ${Math.round(num(d.store_depot_bp) / 100)}% <input type="range" min="0" max="100" step="10" value="${Math.round(num(d.store_depot_bp) / 100)}" data-route-slider="store" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}></label>
                    <label>内销 ${Math.round(num(d.sell_domestic_bp) / 100)}% <input type="range" min="0" max="100" step="10" value="${Math.round(num(d.sell_domestic_bp) / 100)}" data-route-slider="domestic" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}></label>
                    <span class="v2-mono v2-muted">外贸 ${Math.round(num(d.export_intl_bp) / 100)}%</span>
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-apply-routing="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}>保存储运配额</button>
                  </div>
                `;
              })()}
            </div>
          </details>
        `}
      </div>
    `);
  }

  function renderCurrentTab(force = false) {
    if (signal.aborted) return;
    pendingRender = !force && isUserEditing();
    if (pendingRender) return;
    const ctx = normalizeLordView(lastView);
    if (activeTab === 'map') renderMapTab(ctx);
    else renderPlanetsTab(ctx);
  }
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

    if (t.matches('[data-survey-extra-slider]')) {
      const sysId = t.dataset.surveyExtraSlider;
      const val = Math.max(0, Math.min(200, Math.round(num(t.value, 0))));
      const d = surveyDrafts.get(sysId) || { budget_tier: 'standard', extra_funding: 0 };
      d.extra_funding = val;
      surveyDrafts.set(sysId, d);
      const valEl = stageEl.querySelector(`[data-survey-extra-val="${CSS.escape(sysId)}"]`);
      if (valEl) valEl.textContent = `+${val} Cr`;
      return;
    }

    if (t.matches('[data-settle-ret-slider]')) {
      const sysId = t.dataset.settleRetSlider;
      const bp = Math.max(0, Math.min(6500, Math.round(num(t.value, 3500))));
      const d = settleDrafts.get(sysId);
      if (d) d.local_retention_bp = bp;
      const rPct = Math.round(bp / 100);
      const prevEl = stageEl.querySelector(`[data-settle-ret-preview="${CSS.escape(sysId)}"]`);
      if (prevEl) {
        prevEl.textContent = `留存 ${rPct}%`;
      }
      return;
    }

    if (t.matches('[data-settle-due-slider]')) {
      const sysId = t.dataset.settleDueSlider;
      const bp = Math.max(2000, Math.min(5000, Math.round(num(t.value, 3000))));
      const d = settleDrafts.get(sysId);
      if (d) d.due_bp = bp;
      const ctxNow = normalizeLordView(lastView || getView?.());
      const q = ctxNow.systemsMap.get(sysId)?.settle_quote;
      const fee = num(q?.feudal_charter_fees_by_due_bp?.[String(bp)] ?? q?.feudal_charter_fee_to_lord, 0);
      const valEl = stageEl.querySelector(`[data-settle-due-val="${CSS.escape(sysId)}"]`);
      if (valEl) valEl.textContent = `${Math.round(bp / 100)}% · 册封金 +${fmt(fee, 0)} 信用`;
      const pillEl = stageEl.querySelector(`[data-settle-charter-pill="${CSS.escape(sysId)}"]`);
      if (pillEl) pillEl.textContent = `👑 皇室立收主权册封金 +${fmt(fee, 0)} 信用`;
      const btnEl = stageEl.querySelector(`[data-settle-feudal-btn="${CSS.escape(sysId)}"]`);
      if (btnEl) btnEl.textContent = `🛡 颁诏分封开拓（国库立收 +${fmt(fee, 0)} 信用）`;
      const cardFeeEl = stageEl.querySelector(`[data-settle-feudal-card-fee="${CSS.escape(sysId)}"]`);
      if (cardFeeEl) cardFeeEl.textContent = `+${fmt(fee, 0)} 信用`;
      return;
    }

    if (t.matches('[data-enfeoff-due-input]')) {
      const pid = t.dataset.enfeoffDueInput;
      const pct = Math.max(15, Math.min(70, Math.round(num(t.value, 30))));
      const ctxNow = normalizeLordView(lastView || getView?.());
      const pl = ctxNow.planetsMap.get(pid);
      const fee = num(pl?.enfeoff_charter_fees_by_due_bp?.[String(pct * 100)] ?? pl?.enfeoff_charter_fee_to_lord, 0);
      stageEl.querySelectorAll(`[data-enfeoff-charter-preview="${CSS.escape(pid)}"]`).forEach((el) => {
        el.textContent = `👑 国库立收 +${fmt(fee, 0)} 信用`;
      });
      return;
    }

    if (t.matches('[data-settle-house-name]')) {
      const sysId = t.dataset.settleHouseName;
      const d = settleDrafts.get(sysId);
      if (d) d.house_name = t.value;
      return;
    }

    if (t.matches('[data-gov-retention-slider]')) {
      const pid = t.dataset.govRetentionSlider;
      const bp = Math.max(0, Math.min(6500, Math.round(num(t.value, 3500))));
      govRetentionDrafts.set(pid, bp);
      const rPct = Math.round(bp / 100);
      stageEl.querySelectorAll(`[data-gov-ret-pct="${CSS.escape(pid)}"], [data-gov-ret-pct2="${CSS.escape(pid)}"]`).forEach((el) => {
        el.textContent = `${rPct}%`;
      });
      return;
    }
  });

  stageEl.addEventListener('change', (ev) => {
    const t = ev.target;
    if (t.matches('[data-gov-retention-slider]')) {
      const pid = t.dataset.govRetentionSlider;
      const bp = Math.max(0, Math.min(6500, Math.round(num(t.value, 3500))));
      govRetentionDrafts.delete(pid);
      sendCmd?.({
        type: 'set_governor_retention',
        planet_id: pid,
        local_retention_bp: bp,
      });
    } else if (t.matches('[data-survey-extra-slider]')) {
      const sysId = t.dataset.surveyExtraSlider;
      const val = Math.max(0, Math.min(200, Math.round(num(t.value, 0))));
      const d = surveyDrafts.get(sysId) || { budget_tier: 'standard', extra_funding: 0 };
      d.extra_funding = val;
      surveyDrafts.set(sysId, d);
      renderCurrentTab(true);
    } else if (t.matches('[data-settle-cand]')) {
      const d = settleDrafts.get(t.dataset.settleCand);
      if (d) d.candidate_id = t.value;
    } else if (t.matches('[data-settle-house-select]')) {
      const d = settleDrafts.get(t.dataset.settleHouseSelect);
      if (d) {
        d.house_choice = t.value;
        renderCurrentTab(true);
      }
    } else if (t.matches('[data-route-depot]')) {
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
    const btn = ev.target.closest('button, [data-studio] [data-deck-cell]');
    const card = ev.target.closest('[data-open-map-planet]');
    const interactive = ev.target.closest('button, input, select, textarea, label, [data-stop-planet-open]');
    if (card && (!interactive || (btn && btn.hasAttribute('data-map-planet-action')))) {
      return openMapPlanet(card.dataset.openMapPlanet);
    }
    if (!btn) return;
    if (btn.dataset.quickSelectSys) return onSystem(btn.dataset.quickSelectSys);
    if (btn.dataset.diplomacy) return sendCmd({type:'set_diplomacy',target_polity:btn.dataset.target,action:btn.dataset.diplomacy});
    if (btn.dataset.surveyTier) {
      const sysId = btn.dataset.sys;
      const d = surveyDrafts.get(sysId) || { budget_tier: 'standard', extra_funding: 0 };
      d.budget_tier = btn.dataset.surveyTier;
      surveyDrafts.set(sysId, d);
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.settleTab) {
      const sysId = btn.dataset.sys;
      const ctxNow = normalizeLordView(lastView || getView?.());
      const sysObj = ctxNow.systemsMap.get(sysId);
      if (sysObj) {
        const d = getSettleDraft(sysObj, sysObj.settle_quote, ctxNow);
        d.mode = btn.dataset.settleTab;
        renderCurrentTab(true);
      }
      return;
    }
    if (btn.dataset.settleSubmit) {
      const sysId = btn.dataset.settleSubmit;
      const mode = btn.dataset.settleMode || 'direct_rule';
      const ctxNow = normalizeLordView(lastView || getView?.());
      const sysObj = ctxNow.systemsMap.get(sysId);
      const q = sysObj?.settle_quote;
      if (!sysObj || !q) return;
      const d = getSettleDraft(sysObj, q, ctxNow);
      const payload = {
        type: 'settle_system',
        system_id: sysId,
        mode,
        planet_id: q.target_planet_id || null,
      };
      if (mode === 'appointed_gov') {
        const candId = d.candidate_id || ctxNow.candidates[0]?.id || null;
        if (!candId) return;
        payload.candidate_id = candId;
        payload.local_retention_bp = Math.max(0, Math.min(6500, Math.round(num(d.local_retention_bp, 3500))));
      } else if (mode === 'feudal_fief') {
        const enfeoffedIds = new Set(ctxNow.houses.map((h) => h.id));
        const unlandedNobles = ctxNow.nobles.filter((n) => !enfeoffedIds.has(n.id));
        if (d.house_choice && d.house_choice !== '__custom__') {
          const chosen = unlandedNobles.find((n) => n.id === d.house_choice);
          if (chosen) {
            payload.house_id = chosen.id;
            payload.house_name = chosen.name;
          }
        }
        if (!payload.house_id) {
          payload.house_id = null;
          payload.house_name = String(d.house_name || `${q.target_planet_name || sysObj.name}氏族`).trim() || `${q.target_planet_name || sysObj.name}氏族`;
        }
        payload.due_bp = Math.max(2000, Math.min(5000, Math.round(num(d.due_bp, 3000))));
      }
      sendCmd?.(payload);
      return;
    }

    if (btn.dataset.toggleHelp) {
      const tid = btn.dataset.toggleHelp;
      if (openHelpTabs.has(tid)) openHelpTabs.delete(tid);
      else openHelpTabs.add(tid);
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.selectPlanet) return inspectPlanet(btn.dataset.selectPlanet);
    if (btn.dataset.inspectPlanet) return inspectPlanet(btn.dataset.inspectPlanet);
    if (btn.dataset.jumpEnfeoff) return onPlanet(btn.dataset.jumpEnfeoff, 'rule');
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
    if (btn.dataset.sectorTax) {
      sendCmd?.({
        type: 'set_sector_tax',
        sector: btn.dataset.sectorTax,
        tax_bp: Math.round(num(btn.dataset.bp, 1500)),
        planet_id: btn.dataset.planet ? btn.dataset.planet : null,
      });
      return;
    }
    if (btn.dataset.cityTax !== undefined) {
      sendCmd?.({
        type: 'set_city_consumption_tax',
        tax_bp: Math.round(num(btn.dataset.bp, 1000)),
        planet_id: btn.dataset.cityTax ? btn.dataset.cityTax : null,
      });
      return;
    }
    if (btn.dataset.subsidizeFirm) {
      const amtInput = stageEl.querySelector(`[data-firm-sub-amt="${CSS.escape(`${btn.dataset.subsidizeFirm}:${btn.dataset.sector}`)}"]`);
      const amt = Math.max(50, num(amtInput?.value, num(btn.dataset.amount, 250)));
      sendCmd?.({
        type: 'subsidize_firm',
        planet_id: btn.dataset.subsidizeFirm,
        sector: btn.dataset.sector,
        amount: amt,
      });
      return;
    }
    if (btn.dataset.subsidizeCorp) {
      sendCmd?.({
        type: 'subsidize_player_corp',
        amount: Math.max(50, num(btn.dataset.subsidizeCorp, 500)),
      });
      return;
    }
    if (btn.dataset.cancelConstruction) return sendCmd?.({ type: 'cancel_planet_construction', planet_id: btn.dataset.planet, job_id: btn.dataset.cancelConstruction });
    if (btn.dataset.cancelWonder) return sendCmd?.({ type: 'cancel_empire_wonder', wonder: btn.dataset.cancelWonder });
    if (btn.dataset.cancelSurvey) return sendCmd?.({ type: 'cancel_survey_expedition', system_id: btn.dataset.cancelSurvey });
    if (btn.dataset.buildCivic) {
      sendCmd?.({
        type: 'build_imperial_project',
        planet_id: btn.dataset.planet,
        project: btn.dataset.buildCivic,
      });
      return;
    }
    if (btn.dataset.startWonder) {
      sendCmd?.({
        type: 'start_empire_wonder',
        wonder: btn.dataset.startWonder,
      });
      return;
    }
    if (btn.dataset.localPolicy) {
      sendCmd?.({
        type: 'set_local_industry_policy',
        planet_id: btn.dataset.localPolicy,
        import_barrier_bp: Math.round(num(btn.dataset.barrier, 0)),
        local_preference_bp: Math.round(num(btn.dataset.pref, 0)),
        enable_anti_takeover: btn.dataset.shield === 'true',
        protected_sector: btn.dataset.focusSec ? btn.dataset.focusSec : null,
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
    if (btn.dataset.firmHealthFilter) {
      firmHealthFilter = btn.dataset.firmHealthFilter;
      renderCurrentTab(true);
      return;
    }

    if (btn.dataset.jumpTab) return onRoute(btn.dataset.jumpTab, btn.dataset.jumpSection);
    if (btn.dataset.cmd === 'survey_system') {
      const sysId = btn.dataset.sys;
      const d = surveyDrafts.get(sysId) || { budget_tier: 'standard', extra_funding: 0 };
      sendCmd?.({
        type: 'survey_system',
        system_id: sysId,
        budget_tier: d.budget_tier || 'standard',
        extra_funding: Math.max(0, Math.round(num(d.extra_funding, 0))),
      });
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
    if (btn.dataset.orbitalSys && btn.dataset.orbitalStance) {
      sendCmd?.({
        type: 'set_orbital_operation',
        system_id: btn.dataset.orbitalSys,
        stance: btn.dataset.orbitalStance,
      });
      return;
    }
    if (btn.dataset.toggleGovForm) {
      const pid = btn.dataset.toggleGovForm;
      if (openGovFormPlanet.has(pid)) openGovFormPlanet.delete(pid);
      else openGovFormPlanet.add(pid);
      renderCurrentTab(true);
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

    if (handleBlindBoxUiClick(btn, stageEl, sendCmd)) return;
    handleVoidSwarmUiClick(btn, stageEl, sendCmd, onSystem);
  });
  stageEl.addEventListener('submit', (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const fd = new FormData(form);

    if (form.dataset.formEnfeoff) {
      const duePct = fd.get('due_pct') != null ? num(fd.get('due_pct'), 30) : num(fd.get('due_bp'), 3000) / 100;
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
    if (form.dataset.formLocalPolicy) {
      const barrierBp = Math.max(0, Math.min(1500, Math.round(num(fd.get('barrier_pct'), 0) * 100)));
      const prefBp = Math.max(0, Math.min(4500, Math.round(num(fd.get('pref_pct'), 0) * 100)));
      sendCmd?.({
        type: 'set_local_industry_policy',
        planet_id: form.dataset.formLocalPolicy,
        import_barrier_bp: barrierBp,
        local_preference_bp: prefBp,
        enable_anti_takeover: form.dataset.shield === 'true',
        protected_sector: form.dataset.focusSec ? form.dataset.focusSec : null,
      });
      return;
    }
    if (form.matches('[data-form-subsidize-corp]')) {
      sendCmd?.({ type: 'subsidize_player_corp', amount: Math.max(50, num(fd.get('amount'), 300)) });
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

  });
  return (v, s, system, tab) => {
    const route = [tab,system?.id,s.focus?.id,s.lens].join('/');
    lastView = v;
    activeTab = tab;
    if (route !== lastRoute) {
      selectedSystemId = system?.id;
      selectedPlanetId = s.focus?.id;
      if (s.lens === 'rule') openGovFormPlanet.add(selectedPlanetId);
      stageEl.dataset.lens = s.lens || '';
    }
    renderCurrentTab(route !== lastRoute);
    lastRoute = route;
  };
}
