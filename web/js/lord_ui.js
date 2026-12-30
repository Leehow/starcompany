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
 *   createLordUi(rootEl, { sendCmd, getView, onOpenOtherRole, onOpenPlanetView })
 *     -> { render(view, clock), setTab(tabId), getActiveTab(), destroy() }
 */

import { createInlinePlanetPanel } from './planet_view.js';
import { houseCrestColor, houseCrestSvg } from '../assets/planet/planet_model.js';
import { createGalaxyV2Map } from './galaxy_v2_map.js';
import { createLordTutorialOverlay } from './lord_tutorial.js';
import { morphHtml, resetMorphCache } from './dom_morph.js';
import {
  LORD_ART,
  doomDialSvg,
  empireBannerSvg,
  govModeLabel,
  governorSealSvg,
  imperialCornerFiligreeSvg,
  nobleShieldLegendSvg,
  planetClassLabel,
  planetOrbSvg,
  portraitMedallionSvg,
  resLabel,
  starClassLabel,
  warshipHullSvg,
} from './lord_art.js';
import { renderMarketPricesHtml } from './market_prices_panel.js';
// --- [prototype-pitch-ai] ---
import {
  handlePitchUiClick,
  renderLordPitchNegotiationHtml,
} from './pitch_negotiation_ui.js';
// --- [phase2-space-city] ---
import {
  handleSpaceCityUiClick,
  handleSpaceCityUiSubmit,
} from './space_city_ui.js';
// --- [p3-boarding-cutaway] ---
import {
  handleShipCutawayUiChange,
  handleShipCutawayUiClick,
  handleShipCutawayUiSubmit,
  renderLordShipCutawayTabsHtml,
  selectedLordShipId,
} from './ship_cutaway_tabs_ui.js';
// --- [phase2-voyager-nomads] ---
import {
  handleVoyagerUiClick,
  renderLordVoyagerChartersHtml,
} from './voyager_charter_ui.js';
// --- [p3-blindbox-century] ---
import {
  countBlindBoxAlerts,
  handleBlindBoxUiClick,
  renderBlindBoxStarMapAlertsHtml,
} from './blind_box_ui.js';
// --- [p4b-regional-yards] ---
import {
  handleRegionalShipyardsUiClick,
  renderLordRegionalShipyardsHtml,
} from './regional_shipyards_ui.js';
// --- [p4c-rebellion-parliament] ---
import {
  handleParliamentRebellionUiClick,
  handleParliamentRebellionUiSubmit,
  renderLordParliamentAndPactsHtml,
} from './parliament_rebellion_ui.js';
// --- [p5a-swarm-multicorp] ---
import {
  handleVoidSwarmUiClick,
  renderLordVoidSwarmCrisisHtml,
  renderVoidSwarmMapAlertHtml,
} from './void_swarm_ui.js';
// --- [ground-boarding-wild-factions] ---
import {
  handleGroundWildUiClick,
  renderLordGroundWarfareHtml,
  renderLordSpaceBattlesHtml,
  renderWildFactionsHtml,
} from './ground_wild_ui.js';
// --- [vanguard-elite-wargear] ---
import {
  bindVanguardDragAndDrop,
  handleVanguardUiChange,
  handleVanguardUiClick,
  handleVanguardUiSubmit,
  renderLordVanguardStudioHtml,
} from './vanguard_wargear_ui.js';
// --- [lord-social-science] ---
import {
  createSocietyUiState,
  handleLordSocietyUiClick,
  handleLordSocietyInput,
  renderLordIdeologyTabHtml,
  renderLordCouncilTabHtml,
  renderOuterPolicyHtml,
  syncCouncilPreview,
} from './lord_society_ui.js';
import {
  getImperialMetricSpec,
  getResourceSpec,
  imperialMetricIconSvg,
  renderMapImperialLegendHtml,
  renderMapResourceLegendHtml,
  resourceIconSvg,
  sortResourcesForDisplay,
} from './resource_icons.js';

const LORD_TABS = [
  { id: 'map', label: '星图疆域', title: '御前星图与疆域总览', icon: 'map' },
  { id: 'planets', label: '行星建设', title: '单星区划建设、本地企业竞争与矿脉特许租约', icon: 'planets' },
  { id: 'council', label: '皇家议事厅', title: '内廷（王座·内阁·议会·圣殿桂冠）与外廷（封臣·总督·首都专营政策·监察）', icon: 'council' },
  { id: 'ideology', label: '主体思想', title: '四层主体思想设计器、颁布政令、评估试点与文明飞升', icon: 'ideology' },
  { id: 'warroom', label: '军务战区', title: '皇家舰队与单舰剖面改装、陆军征召与登陆战、军购招标与展厅', icon: 'warroom' },
  { id: 'diplomacy', label: '列强外交', title: '星区列强外交、互市条约与野生深空势力', icon: 'diplomacy' },
  { id: 'finance', label: '财政物价', title: '帝国财政收支财报、行业税率与关税、巨企特许宪章与 14 种全产业链物价行情', icon: 'treasury' },
];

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
  { id: 'machinery', name: '重型机械装备', short: '机械', cat: 'industrial', icon: '⚙' },
  { id: 'armaments', name: '军工制式武备', short: '武备', cat: 'industrial', icon: '🎯' },
  { id: 'ai_cores', name: '智脑算力核', short: '智脑', cat: 'industrial', icon: '🧠' },
  { id: 'cultural_media', name: '典籍与星媒', short: '典籍', cat: 'consumer', icon: '📜' },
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
  corvette: { label: '护卫舰', cmd: 1, screen: true, cap: false },
  destroyer: { label: '驱逐舰', cmd: 2, screen: true, cap: false },
  cruiser: { label: '巡洋舰', cmd: 4, screen: false, cap: true },
  battleship: { label: '战列舰', cmd: 8, screen: false, cap: true },
  mining: { label: '采矿船', cmd: 1, screen: false, cap: false },
  freighter: { label: '货船', cmd: 1, screen: false, cap: false },
  colony: { label: '殖民船', cmd: 1, screen: false, cap: false },
  survey: { label: '探测艇', cmd: 1, screen: false, cap: false },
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
    ideology: '<circle cx="12" cy="12" r="9"/><path d="M12 1v22M2 15l10-11 10 11-10 5Z"/><ellipse cx="12" cy="12" rx="11" ry="4" transform="rotate(-28 12 12)"/>',
    council: '<path d="M2 21h20M4 18h16M5 18v-6m5 6v-6m4 6v-6m5 6v-6M2 11h20M4 10a8 7 0 0 1 16 0M12 1v2M9 10q3-13 6 0"/>',
    treasury: '<path d="M12 3v18"/><path d="M5 7h14"/><path d="m7 7-3 6h6l-3-6Zm10 0-3 6h6l-3-6Z"/><path d="M8 21h8"/>',
    prices: '<path d="M3 19h18"/><path d="m4 15 5-5 4 3 7-7"/><path d="M16 6h4v4"/>',
    warroom: '<path d="M12 3 4.5 6v5.5c0 4.6 3.1 8.4 7.5 9.5 4.4-1.1 7.5-4.9 7.5-9.5V6L12 3Z"/><path d="m9 9 6 6M15 9l-6 6"/>',
    charter: '<path d="M6 3h10a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"/><path d="M8 8h8M8 12h8M8 16h4"/><circle cx="15.5" cy="16.5" r="2"/>',
    diplomacy: '<circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18"/>',
  };
  return `<svg viewBox="0 0 24 24" width="21" height="21" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[kind] || paths.map}</svg>`;
}

/** Custom inline SVG heraldic crest per Noble House */
function heraldicShieldSvg(house, size = 40) {
  return houseCrestSvg(house?.id || house?.name || 'house', { size, className: 'v2-heraldry-shield' });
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

export function createLordUi(rootEl, { sendCmd, getView, getRoomAuth, onOpenOtherRole, onOpenPlanetView, onOpenNobleRoll } = {}) {
  const societyUiState = createSocietyUiState();
  let activeTab = 'map';
  const sections = {
    council: [['inner', '🏛 内廷 · 王座与议会'], ['outer', '⚔ 外廷 · 封臣与总督']],
    warroom: [['fleet', '🚀 皇家舰队'], ['army', '🪖 陆军与登陆'], ['procurement', '📋 军购招标']],
    finance: [['fiscal', '📊 财政财报与税政'], ['prices', '📈 全产业链物价']],
  };
  const subTabs = { council: 'inner', warroom: 'fleet', finance: 'fiscal' };
  function sectionsHtml() {
    return `<nav class="imperial-sections" aria-label="分厅" data-morph-key="sections-${activeTab}">${sections[activeTab].map(([id, label]) =>
      `<button type="button" class="${subTabs[activeTab] === id ? 'is-active' : ''}" aria-pressed="${subTabs[activeTab] === id}" data-lord-subtab="${id}">${label}</button>`).join('')}</nav>`;
  }

  function setTab(tab, step = '', section = '') {
    const alias = {
      court: ['council', 'outer'], compact: ['council', 'outer'], society: ['ideology'],
      charter: ['warroom', 'procurement'], treasury: ['finance', 'fiscal'], prices: ['finance', 'prices'],
    }[tab];
    if (alias) [tab, section] = alias;
    if (!LORD_TABS.some(t => t.id === tab)) return;
    section = { court_graduation: 'outer', fiscal_and_concession: 'fiscal', charter_and_rfq: 'procurement',
      warroom_sortie: 'army' }[step] || section;
    if (sections[tab]?.some(([id]) => section === id)) subTabs[tab] = section;
    activeTab = tab;
    renderCurrentTab(true);
    window.scrollTo(0, 0);
  }

  let selectedSystemId = null;
  let drawerPlanetId = null;
  let inlinePlanetPanel = null;
  let selectedPlanetId = null;
  let firmHealthFilter = 'all'; // 'all' | 'distressed' | 'protected' | 'profitable'
  let hideLordGuide = false;
  let tariffCategoryFilter = 'all';
  let pricesCategoryFilter = 'all';
  let mapOverlay = 'polity';
  let mapChipMode = 'imperial'; // 'imperial' | 'resources' | 'none'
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
  const surveyDrafts = new Map();
  const settleDrafts = new Map();
  const govRetentionDrafts = new Map();
  // Human-friendly units in RFQ form (armor/firepower in standard points, converted ×1000 only at submit boundary!)
  const rfqDraft = {
    title: '帝国边疆巡弋护卫舰招标',
    hull_class: 'corvette',
    quantity: 3,
    min_armor: 35,
    min_firepower: 28,
    min_delta_v: 2500,
    max_crew_nominal: 2000,
    deadline_days: 300,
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
    setTab,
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

  function renderGovernorRetentionSliderHtml(planetId, rec, { compact = false } = {}) {
    const serverRetBp = rec?.local_retention_bp != null ? num(rec.local_retention_bp, 3500) : 3500;
    const curRetBp = govRetentionDrafts.has(planetId) ? govRetentionDrafts.get(planetId) : serverRetBp;
    const retPct = Math.round(curRetBp / 100);
    const remitPct = 100 - retPct;
    const effBp = rec?.gov_eff_bp != null ? num(rec.gov_eff_bp) : null;
    const capTakeBp = rec?.gov_capital_take_bp != null ? num(rec.gov_capital_take_bp) : null;
    const effText = effBp != null ? `${(effBp / 100).toFixed(1)}%` : '--';
    const capText = capTakeBp != null ? `${(capTakeBp / 100).toFixed(1)}%` : '--';

    return `
      <div class="v2-gov-slider-box ${compact ? 'is-compact' : ''}" data-stop-planet-open>
        <div class="v2-between" style="gap:6px;margin-bottom:4px">
          <strong style="font-size:${compact ? '11.5px' : '12.5px'};color:#bae6fd">⚖ 总督税款留存与上缴首都</strong>
          <span class="v2-mono" style="font-size:10.5px;color:#cbd5e1">
            留存 <b class="v2-cyan" data-gov-ret-pct="${escapeHtml(planetId)}">${retPct}%</b> / 上缴 <b class="v2-gold" data-gov-remit-pct="${escapeHtml(planetId)}">${remitPct}%</b>
          </span>
        </div>
        <input type="range" class="v2-range" min="0" max="6500" step="500" value="${curRetBp}" data-gov-retention-slider="${escapeHtml(planetId)}" aria-label="总督地方留存比例">
        <div class="v2-gov-slider-ends">
          <span>全收首都 (0%留存 · 直辖低效)</span>
          <span>最大自治 (65%留存 · 逼近贵族)</span>
        </div>
        <div class="v2-gov-slider-readout v2-mono">
          <span>地方留存 <b class="v2-cyan" data-gov-ret-pct2="${escapeHtml(planetId)}">${retPct}%</b></span>
          <span>· 上缴首都 <b class="v2-gold" data-gov-remit-pct2="${escapeHtml(planetId)}">${remitPct}%</b></span>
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
        <div class="v2-between" style="gap:6px">
          <strong style="font-size:12.5px;color:#7dd3fc">🔭 委托${escapeHtml(agencyName)}探索</strong>
          ${ag ? `<span class="v2-pill v2-pill-gold v2-mono" style="font-size:10px">资金 ${fmt(ag.cash, 0)} Cr</span>` : ''}
        </div>
        ${ag ? `
          <div class="v2-row" style="gap:5px;margin-top:5px;font-size:10.5px">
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
            <div class="v2-between" style="gap:6px;margin-bottom:5px">
              <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-survey="${escapeHtml(sys.id)}">✕ 取消勘探</button>
              <strong style="font-size:12px;color:${queued ? '#fcd34d' : '#e0f2fe'}">${queued ? '⏳ 勘探委托排队中' : transitLeft > 0 ? `🚀 测绘艇航渡中（剩 ${transitLeft} 日）` : `📡 阶段 ${stageN}/3 深空测绘中`}</strong>
              <span class="v2-pill ${queued ? 'v2-pill-warn' : 'v2-pill-cyan'} v2-mono">${pct}%</span>
            </div>
            <div class="v2-bar v2-bar-lg" style="margin-bottom:7px">
              <div class="v2-bar-fill" style="width:${pct}%;background:${queued ? 'linear-gradient(90deg,#d97706,#fbbf24)' : 'linear-gradient(90deg,#38bdf8,#f4d382)'}"></div>
            </div>
            <div class="v2-row v2-mono" style="gap:6px;font-size:11px;color:#cbd5e1">
              <span>档位 <b class="v2-gold">${escapeHtml(surveyTierLabel(so.tier))}</b></span>
              <span>· 船只 <b class="v2-cyan">${escapeHtml(so.assigned_ship_name || (queued ? '待派空闲船' : '勘探艇'))}</b></span>
              <span>· 情报 <b style="color:#86efac">阶段 ${stageN}/3</b></span>
              <span>· 总余 <b style="color:#fde68a">${queued ? '排队中' : so.eta_days != null ? `${so.eta_days} 天` : '--'}</b></span>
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
        ${telemetryHtml}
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
          <div class="v2-between" style="font-size:11px;margin-bottom:3px">
            <span class="v2-muted">追加预算提速（可选 · 0–200 Cr）</span>
            <strong class="v2-mono v2-gold" data-survey-extra-val="${escapeHtml(sys.id)}">+${extraAmt} Cr</strong>
          </div>
          <input type="range" class="v2-range" min="0" max="200" step="20" value="${extraAmt}" data-survey-extra-slider="${escapeHtml(sys.id)}" aria-label="追加勘探预算">
        </div>
        <button type="button" class="v2-btn v2-btn-primary" style="width:100%" data-cmd="survey_system" data-sys="${escapeHtml(sys.id)}" data-survey-submit-btn="${escapeHtml(sys.id)}">
          🔭 下单委托勘探（${escapeHtml(chosenQ?.label || surveyTierLabel(draft.budget_tier))} ${fmt(chosenQ?.fee, 0)}${extraAmt > 0 ? ` + ${extraAmt}` : ''} Cr）
        </button>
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
    const govMinPct = Math.round(num(q.gov_min_eff_bp, 4500) / 100);
    const govMaxPct = Math.round(num(q.gov_max_eff_bp, 8600) / 100);
    const feudalEffPct = Math.round(num(q.feudal_eff_bp, 9000) / 100);

    const rBp = Math.max(0, Math.min(6500, num(draft.local_retention_bp, 3500)));
    const rPct = Math.round(rBp / 100);
    const capPct = 100 - rPct;
    const minE = num(q.gov_min_eff_bp, num(q.direct_eff_bp, 4500));
    const maxE = num(q.gov_max_eff_bp, num(q.feudal_eff_bp, 8600));
    const estGovEffPct = Math.round((minE + ((maxE - minE) * rBp) / 6500) / 100);
    const dueBp = Math.max(2000, Math.min(5000, Math.round(num(draft.due_bp, 3000))));
    const duePct = Math.round(dueBp / 100);
    const charterByDue = q.feudal_charter_fees_by_due_bp || {};
    const curCharterFee = num(charterByDue[String(dueBp)] ?? q.feudal_charter_fee_to_lord, 0);
    const noblePhysCost = num(q.feudal_noble_physical_cost, num(q.reclamation_cost, 0) + num(q.freight_cost, 0));

    const costBreakdown = `${num(q.claim_cost, 0) > 0 ? `宣称 ${fmt(q.claim_cost, 0)} + ` : ''}开垦 ${fmt(q.reclamation_cost, 0)} + 首批运费 ${fmt(q.freight_cost, 0)}`;

    let detailHtml = '';
    if (draft.mode === 'direct_rule') {
      detailHtml = `
        <div class="v2-settle-detail">
          <div class="v2-between" style="gap:6px">
            <strong style="color:#f6dc9b;font-size:12.5px">👑 中央直辖开拓</strong>
            <span class="v2-pill v2-pill-danger v2-mono">税效 ${directEffPct}%（极低）</span>
          </div>
          <div class="v2-mono" style="font-size:11.5px;color:#e8dfc8">
            总耗资 <b class="v2-gold">${fmt(q.direct_total_cost, 0)} Cr</b> <span class="v2-muted">(${costBreakdown})</span>
          </div>
          <div class="v2-muted" style="font-size:11px">需自派皇家舰队驻守 · 事后可改派总督或分封</div>
          <button type="button" class="v2-btn v2-btn-primary" style="width:100%" data-settle-submit="${escapeHtml(sys.id)}" data-settle-mode="direct_rule">
            👑 直辖开拓（${fmt(q.direct_total_cost, 0)} Cr）
          </button>
        </div>
      `;
    } else if (draft.mode === 'appointed_gov') {
      detailHtml = `
        <div class="v2-settle-detail">
          <div class="v2-between" style="gap:6px">
            <strong style="color:#7dd3fc;font-size:12.5px">📜 委派流官总督开拓</strong>
            <span class="v2-pill v2-pill-cyan v2-mono">税效 ${govMinPct}–${govMaxPct}%</span>
          </div>
          <div class="v2-mono" style="font-size:11.5px;color:#e8dfc8">
            总耗资 <b class="v2-gold">${fmt(q.gov_total_cost, 0)} Cr</b> <span class="v2-muted">(${costBreakdown})</span>
          </div>
          <div class="v2-field" style="gap:4px">
            <label style="font-size:11px">钦点流官候选人</label>
            <select class="v2-select" data-settle-cand="${escapeHtml(sys.id)}" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
              ${ctx.candidates.length === 0
                ? '<option value="">吏部候选池暂空</option>'
                : ctx.candidates.map((c) => `<option value="${escapeHtml(c.id)}" ${c.id === draft.candidate_id ? 'selected' : ''}>${escapeHtml(c.name)} · 能力${fmtBp(c.ability_bp)} · ${escapeHtml(c.trait_hint || '待察')}</option>`).join('')}
            </select>
          </div>
          <div class="v2-gov-slider-box is-compact">
            <div class="v2-between" style="font-size:11px;margin-bottom:3px">
              <span style="color:#bae6fd">地方留存 ↔ 回收首都</span>
              <span class="v2-mono" data-settle-ret-preview="${escapeHtml(sys.id)}">留存 <b class="v2-cyan">${rPct}%</b> / 上缴首都 <b class="v2-gold">${capPct}%</b> · 预估税效 <b class="v2-good">${estGovEffPct}%</b></span>
            </div>
            <input type="range" class="v2-range" min="0" max="6500" step="500" value="${rBp}" data-settle-ret-slider="${escapeHtml(sys.id)}" data-min-eff="${minE}" data-max-eff="${maxE}" aria-label="总督地方留存比例">
            <div class="v2-gov-slider-ends">
              <span>0% 留存 (全收首都)</span>
              <span>65% 留存 (高自治)</span>
            </div>
          </div>
          <div class="v2-muted" style="font-size:11px">需自派皇家舰队驻守 · 事后可随时调滑块/换官</div>
          <button type="button" class="v2-btn v2-btn-primary" style="width:100%" data-settle-submit="${escapeHtml(sys.id)}" data-settle-mode="appointed_gov" ${ctx.candidates.length === 0 ? 'disabled' : ''}>
            📜 派总督开拓（${fmt(q.gov_total_cost, 0)} Cr）
          </button>
        </div>
      `;
    } else {
      detailHtml = `
        <div class="v2-settle-detail">
          <div class="v2-row" style="gap:5px;flex-wrap:wrap">
            <span class="v2-pill v2-pill-good v2-mono" data-settle-charter-pill="${escapeHtml(sys.id)}">👑 皇室立收主权册封金 +${fmt(curCharterFee, 0)} 信用</span>
            <span class="v2-pill v2-mono">贵族另自付开垦与移民运费 ${fmt(noblePhysCost, 0)} 信用</span>
          </div>
          <div class="v2-muted" style="font-size:11px">贵族变卖首都家产举家迁封（未来年贡设得越低，当场献给国库的买断册封金越高），首都星同步涌现新候补贵族</div>
          <div class="v2-row" style="gap:5px">
            <span class="v2-pill v2-pill-gold v2-mono">税效 ${feudalEffPct}%（最高）</span>
            <span class="v2-pill v2-pill-purple v2-mono">🛡 自带 ${num(q.noble_garrison_ships, 0)} 舰私军防线</span>
          </div>
          <div class="v2-settle-caution">⚠ 分封后不可干预贵族产业，收回须动武</div>
          <div class="v2-field" style="gap:4px">
            <label style="font-size:11px">册封世家（选择未受封世家或新建氏族）</label>
            <select class="v2-select" data-settle-house-select="${escapeHtml(sys.id)}">
              <option value="__custom__" ${draft.house_choice === '__custom__' ? 'selected' : ''}>✦ 敕封新贵族氏族（自定义家名）</option>
              ${unlandedNobles.map((n) => `<option value="${escapeHtml(n.id)}" ${draft.house_choice === n.id ? 'selected' : ''}>👑 ${escapeHtml(n.name)}（${escapeHtml(n.rank || '世家')} · 资金 ${fmt(n.cash, 0)}）</option>`).join('')}
            </select>
          </div>
          ${draft.house_choice === '__custom__' ? `
            <input type="text" class="v2-input" data-settle-house-name="${escapeHtml(sys.id)}" value="${escapeHtml(draft.house_name)}" placeholder="${escapeHtml(`${q.target_planet_name || sys.name}氏族`)}" maxlength="28">
          ` : ''}
          <div style="padding:6px 8px;border-radius:7px;background:rgba(168,85,247,0.10);border:1px solid rgba(168,85,247,0.30)">
            <div class="v2-between" style="font-size:11px;margin-bottom:3px">
              <span style="color:#e9d5ff">封地年贡比例（20%–50%，新封地默认 30%）</span>
              <strong class="v2-mono v2-gold" data-settle-due-val="${escapeHtml(sys.id)}">${duePct}% · 册封金 +${fmt(curCharterFee, 0)} 信用</strong>
            </div>
            <input type="range" class="v2-range" min="2000" max="5000" step="500" value="${dueBp}" data-settle-due-slider="${escapeHtml(sys.id)}" aria-label="封地年贡比例">
          </div>
          <button type="button" class="v2-btn v2-btn-primary" style="width:100%" data-settle-submit="${escapeHtml(sys.id)}" data-settle-mode="feudal_fief" data-settle-feudal-btn="${escapeHtml(sys.id)}">
            🛡 颁诏分封开拓（国库立收 +${fmt(curCharterFee, 0)} 信用）
          </button>
        </div>
      `;
    }

    return `
      <div class="v2-settle-deck">
        <div class="v2-between" style="gap:6px;margin-bottom:8px">
          <strong class="v2-serif" style="font-size:13.5px;color:#f6dc9b">🏛 选择新星开拓体制</strong>
          <span class="v2-pill v2-pill-good">🌍 ${escapeHtml(q.target_planet_name || '宜居星')}</span>
        </div>
        <div class="v2-settle-cards">
          <button type="button" class="v2-settle-card is-direct ${draft.mode === 'direct_rule' ? 'is-active' : ''}" data-settle-tab="direct_rule" data-sys="${escapeHtml(sys.id)}">
            <span class="v2-settle-card-title">👑 中央直辖</span>
            <strong class="v2-mono v2-gold">${fmt(q.direct_total_cost, 0)} Cr</strong>
            <small class="v2-mono v2-danger">税效 ${directEffPct}%</small>
          </button>
          <button type="button" class="v2-settle-card is-gov ${draft.mode === 'appointed_gov' ? 'is-active' : ''}" data-settle-tab="appointed_gov" data-sys="${escapeHtml(sys.id)}">
            <span class="v2-settle-card-title">📜 委派总督</span>
            <strong class="v2-mono v2-gold">${fmt(q.gov_total_cost, 0)} Cr</strong>
            <small class="v2-mono v2-cyan">${govMinPct}–${govMaxPct}%</small>
          </button>
          <button type="button" class="v2-settle-card is-feudal ${draft.mode === 'feudal_fief' ? 'is-active' : ''}" data-settle-tab="feudal_fief" data-sys="${escapeHtml(sys.id)}">
            <span class="v2-settle-card-title">🛡 分封贵族</span>
            <strong class="v2-mono v2-good" data-settle-feudal-card-fee="${escapeHtml(sys.id)}">+${fmt(curCharterFee, 0)} 信用</strong>
            <small class="v2-mono" style="color:#d8b4fe">${feudalEffPct}% · ${num(q.noble_garrison_ships, 0)}舰</small>
          </button>
        </div>
        ${detailHtml}
      </div>
    `;
  }

  function renderLordGuidanceStripHtml(ctx) {
    if (hideLordGuide || !ctx) return '';
    const items = [];
    const canSurveyCount = toList(ctx.systemsMap).filter((s) => s.can_survey).length;
    const surveysDone = Array.isArray(ctx.raw?.society?.surveys) ? ctx.raw.society.surveys.length : 0;
    const overDom = num(ctx.myPolity?.over_domain, 0);
    const activeTenders = toList(ctx.tenders).filter((t) => t.status === 'open' || t.status === 'corp_quoted').length;

    if (overDom > 0 && !(activeTab === 'council' && subTabs.council === 'outer')) {
      items.push({ tab: 'court', text: `⚠ 直辖领地超出上限 (${overDom}) · 去宫廷分封或派总督 →` });
    }
    if (canSurveyCount > 0 && activeTab !== 'map') {
      items.push({ tab: 'map', text: `🔭 有 ${canSurveyCount} 个相邻未知星系待勘探 →` });
    }
    if (surveysDone === 0 && activeTab !== 'ideology') {
      items.push({ tab: 'ideology', text: '🔬 派调研团 · 去主体思想 →' });
    }
    if (activeTenders === 0 && toList(ctx.procurements).length === 0 && !(activeTab === 'warroom' && subTabs.warroom === 'procurement')) {
      items.push({ tab: 'charter', text: '📣 尚未发布海军军购招标 · 去军购招标 →' });
    }
    if (items.length === 0) return '';
    return `
      <div class="v2-between" data-morph-key="lord-guidance-strip" style="padding:7px 12px;margin-bottom:10px;border-radius:9px;background:rgba(120,53,15,0.22);border:1px solid rgba(212,168,79,0.38);gap:8px;flex-wrap:wrap">
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;align-items:center">
          <span class="v2-pill v2-pill-gold" style="font-size:10.5px">💡 御前建议</span>
          ${items.slice(0, 3).map((it) => `
            <button type="button" class="v2-btn v2-btn-sm" data-jump-tab="${escapeHtml(it.tab)}">${escapeHtml(it.text)}</button>
          `).join('')}
        </div>
        <button type="button" class="v2-btn v2-btn-xs v2-btn-ghost" data-lord-dismiss-guide title="本次会话隐藏御前建议条">✕</button>
      </div>
    `;
  }

  function renderDock(ctx) {
    const crisisHouses = ctx.houses.filter((h) => {
      const k = parseStance(h).key;
      return k === 'ultimatum' || k === 'revolting' || k === 'defiant';
    }).length;
    const openTenders = ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted').length;
    const receivershipFlag = ctx.corpSummary?.receivership_active || ctx.raw?.corp_receivership_active ? 1 : 0;
    const distressFlag = !receivershipFlag && num(ctx.corpSummary?.distress_months, 0) > 0 ? 1 : 0;
    const activeBattles = ctx.battles.length;

    const badges = {
      map: countBlindBoxAlerts(ctx.raw),
      planets: ctx.overDomain > 0 ? ctx.overDomain : 0,
      council: crisisHouses + (ctx.overDomain > 0 ? ctx.overDomain : 0),
      warroom: activeBattles + openTenders,
      finance: receivershipFlag + distressFlag + (ctx.charter?.pending_proposal?.proposer?.kind === 'corp' ? 1 : 0),
    };

    morphHtml(dockEl, LORD_TABS.map((t) => `
      <button type="button" class="v2-dock-btn ${activeTab === t.id ? 'is-active' : ''}" data-tab="${t.id}" title="${escapeHtml(t.title)}">
        ${lordDockIconSvg(t.icon)}
        <span>${t.label}</span>
        ${badges[t.id] > 0 ? `<span class="v2-dock-badge">${badges[t.id]}</span>` : ''}
      </button>
    `).join(''));
  }

  function showPlanetSlot(open) {
    const layout = stageEl.querySelector('.v2-map-layout');
    if (!layout) return;
    layout.classList.toggle('is-planet-open', open);
    layout.querySelector('[data-lord-map-system-panel]').hidden = open;
    layout.querySelector('[data-lord-map-planet-panel]').hidden = !open;
  }

  function closeMapPlanet() {
    inlinePlanetPanel?.close();
    inlinePlanetPanel = null;
    drawerPlanetId = null;
    showPlanetSlot(false);
  }

  function inspectPlanet(pid) {
    selectedPlanetId = pid;
    activeTab = 'planets';
    renderCurrentTab(true);
  }

  function mapPlanets(ctx, sys) {
    const rank = p => {
      if (p.id === ctx.myPolity?.capital_planet_id) return 0;
      if (!p.habitable) return 5;
      return { operational: 1, colony: 2, claimed: 3 }[parseStage(p.stage).kind] ?? 4;
    };
    return (sys?.planet_ids || []).map(pid => ctx.planetsMap.get(pid)).filter(Boolean)
      .sort((a, b) => rank(a) - rank(b));
  }

  function openMapPlanet(pid) {
    const host = stageEl.querySelector('[data-lord-map-planet-panel]');
    if (!host || !lastView || inlinePlanetPanel) return;
    const ctx = normalizeLordView(lastView);
    const planets = mapPlanets(ctx, ctx.systemsMap.get(selectedSystemId));
    if (!planets.some(p => p.id === pid)) return;
    drawerPlanetId = pid;
    showPlanetSlot(true);
    inlinePlanetPanel = createInlinePlanetPanel(host, {
      onClose() {
        closeMapPlanet();
        renderMapDrawer(normalizeLordView(lastView));
      },
      onExpandModal: onOpenPlanetView,
      onInspectTaxes: inspectPlanet,
      onColonize: planetId => sendCmd?.({ type: 'colonize_planet', planet_id: planetId }),
    });
    inlinePlanetPanel.setPlanet(lastView, pid, planets);
    if (!inlinePlanetPanel.isOpen()) return closeMapPlanet();
    if (window.matchMedia('(max-width: 1120px)').matches) {
      const hud = rootEl.parentElement?.querySelector('[data-v2-hud]');
      host.style.scrollMarginTop = `${(hud?.offsetHeight ?? 0) + 8}px`;
      host.scrollIntoView({ block: 'start' });
    }
  }

  function destroyMap() {
    if (inlinePlanetPanel) closeMapPlanet();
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
                <div class="v2-seg" data-map-chip-modes>
                  <button type="button" data-chip-mode="imperial" class="${mapChipMode === 'imperial' ? 'is-active' : ''}" title="在星图上显示税收、人口、军队兵员与舰船（再次点击隐藏）">👑 政军</button>
                  <button type="button" data-chip-mode="resources" class="${mapChipMode === 'resources' ? 'is-active' : ''}" title="在星图上显示已探明矿脉与资源产量（再次点击隐藏）">💎 资源</button>
                </div>
                <button type="button" class="v2-btn v2-btn-sm" data-map-action="zoom-in">＋</button>
                <button type="button" class="v2-btn v2-btn-sm" data-map-action="zoom-out">－</button>
                <button type="button" class="v2-btn v2-btn-sm" data-map-action="fit">全图适配</button>
              </div>
            </div>
            <canvas class="v2-map-canvas" data-lord-map-canvas></canvas>
            <div class="v2-map-legend" data-lord-map-legend></div>
          </div>
          <aside class="v2-map-drawer" data-lord-map-drawer>
            <div data-lord-map-system-panel></div>
            <div data-lord-map-planet-panel hidden></div>
          </aside>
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
    mapCtrl.setChipMode(mapChipMode);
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
      ? `<span class="v2-mono">星区编号 ${escapeHtml(rep.map_seed)}</span>`
      : '';
    const govLegendItems = `<span class="v2-res-legend-item" style="color:#f6dc9b">${nobleShieldLegendSvg(12)}<span>分封世家</span></span><span class="v2-res-legend-item" style="color:#bae6fd">${governorSealSvg(12)}<span>流官总督</span></span>`;
    const chipLegendItems = mapChipMode === 'resources' ? renderMapResourceLegendHtml() : renderMapImperialLegendHtml();
    const legends = {
      polity: `<span>★ 首都</span><span style="color:#93c5fd">? 待勘探</span><span style="color:#34d399">● 可殖民</span><span style="opacity:.35">|</span>${govLegendItems}<span style="opacity:.35">|</span>${chipLegendItems}`,
      governance: `<span style="color:#d4a84f">■ 中央直辖(无标)</span>${govLegendItems}<span style="color:#f59e0b">■ 官缺</span><span style="color:#ef4444">■ 叛乱</span>`,
      distance: '<span style="color:#f4d382">首都 100%</span><span style="color:#f59e0b">d1 45%</span><span style="color:#fb923c">d2 22%</span><span style="color:#ef4444">d3 10% / d≥4 5%</span><span style="color:#fca5a5">超直辖再−20%/星</span>',
      war: '<span style="color:#fbbf24">◆ 战略咽喉</span><span style="color:#c084fc">◌ 富矿争夺带</span><span style="color:#ef4444">--- 交战前线 / 封锁</span><span>▲ 舰队与航线</span>',
    };
    morphHtml(el, `${legends[mapOverlay] || ''} ${repStr ? `<span style="opacity:.4">|</span> ${repStr}` : ''}`);
  }

  function renderMapDrawer(ctx) {
    const drawerEl = stageEl.querySelector('[data-lord-map-system-panel]');
    if (!drawerEl) return;
    const sys = selectedSystemId ? ctx.systemsMap.get(selectedSystemId) : null;
    if (drawerEl.dataset.systemId !== (selectedSystemId ?? '')) {
      drawerEl.dataset.systemId = selectedSystemId ?? '';
      closeMapPlanet();
      drawerEl.scrollTop = 0;
    }
    if (drawerPlanetId != null) {
      drawerPlanetId = inlinePlanetPanel.getPlanetId();
      if (sys?.planet_ids?.includes(drawerPlanetId)) {
        inlinePlanetPanel.update(ctx.raw);
        if (inlinePlanetPanel.isOpen()) return;
      }
      closeMapPlanet();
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
        <details class="v2-fold" data-fold-key="lord-map-quick-jump" style="margin-bottom:8px">
          <summary style="font-size:11.5px;padding:6px 10px">🧭 快速跳转已探明 / 可拓荒星系 (${quickJumpSystems.length})</summary>
          <div style="display:flex;flex-wrap:wrap;gap:5px;padding:6px 8px">
            ${quickJumpSystems.map(({ sys: qs, hasColonizable, isOwned }) => `
              <button type="button" class="v2-btn v2-btn-xs ${qs.id === sys.id ? 'v2-btn-primary' : hasColonizable ? 'v2-btn-good' : qs.visibility === 'sensor' ? 'v2-btn-amber' : ''}" data-quick-select-sys="${escapeHtml(qs.id)}" title="${escapeHtml(qs.name || qs.id)}">
                ${hasColonizable ? '🌱 ' : qs.visibility === 'sensor' ? '🔭 ' : isOwned ? '👑 ' : ''}${escapeHtml(qs.name || qs.id)}
              </button>
            `).join('')}
          </div>
        </details>
      ` : ''}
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

        ${(sys.monthly_tax != null || num(sys.total_population_persons) > 0 || sys.military_persons != null || num(sys.stationed_ship_count) > 0) ? `
          <div style="margin-bottom:10px;padding:8px 10px;border-radius:8px;background:rgba(212,168,79,0.10);border:1px solid rgba(212,168,79,0.34)">
            <div style="font-size:11px;color:#f6dc9b;margin-bottom:6px;font-weight:700">👑 星系国政与军力总览</div>
            <div class="v2-row" style="gap:5px">
              ${sys.monthly_tax != null ? (() => {
                const st = getImperialMetricSpec('tax');
                return `<span class="v2-pill v2-res-pill v2-mono" style="border-color:${st.color}88;color:${st.textColor};background:${st.color}16">${imperialMetricIconSvg('tax', 12)}<span>税收 ${fmt(sys.monthly_tax, 1)}/月</span></span>`;
              })() : ''}
              ${num(sys.total_population_persons) > 0 ? (() => {
                const st = getImperialMetricSpec('pop');
                return `<span class="v2-pill v2-res-pill v2-mono" style="border-color:${st.color}88;color:${st.textColor};background:${st.color}16">${imperialMetricIconSvg('pop', 12)}<span>人口 ${fmtPop(sys.total_population_persons)}</span></span>`;
              })() : ''}
              ${sys.military_persons != null ? (() => {
                const st = getImperialMetricSpec('troops');
                return `<span class="v2-pill v2-res-pill v2-mono" style="border-color:${st.color}88;color:${st.textColor};background:${st.color}16">${imperialMetricIconSvg('troops', 12)}<span>军队 ${fmtPop(sys.military_persons)}</span></span>`;
              })() : ''}
              ${(() => {
                const sc = num(sys.stationed_ship_count, sysFleets.reduce((s, f) => s + (f.ship_ids?.length || 0), 0));
                if (sc <= 0 && !isMine) return '';
                const st = getImperialMetricSpec('ships');
                return `<span class="v2-pill v2-res-pill v2-mono" style="border-color:${st.color}88;color:${st.textColor};background:${st.color}16">${imperialMetricIconSvg('ships', 12)}<span>舰船 ${sc} 艘</span></span>`;
              })()}
            </div>
          </div>
        ` : ''}

        ${resSummary.length > 0 ? `
          <div style="margin-bottom:10px;padding:7px 10px;border-radius:8px;background:rgba(148,163,184,0.06);border:1px solid rgba(148,163,184,0.22)">
            <div style="font-size:11px;color:var(--v2-muted);margin-bottom:5px;font-weight:600">💎 星系矿脉与自然储量参考</div>
            <div class="v2-row" style="gap:5px">
              ${resSummary.map((r) => {
                const st = getResourceSpec(r.resource_id);
                return `<span class="v2-pill v2-res-pill v2-mono" style="border-color:${st.color}66;color:${st.textColor};background:${st.color}12">${resourceIconSvg(r.resource_id, 12)}<span>${escapeHtml(resLabel(r.resource_id))} ${fmt(r.total_capacity, 0)}/月</span></span>`;
              }).join('')}
              ${sys.uncolonized_habitable_count > 0 ? `<span class="v2-pill v2-pill-good">🌍 可殖民宜居星 ×${sys.uncolonized_habitable_count}</span>` : ''}
            </div>
          </div>
        ` : ''}

        <div class="v2-row" style="margin-bottom:10px;flex-wrap:wrap">
          ${sys.is_chokepoint ? '<span class="v2-pill v2-pill-gold">◆ 战略咽喉</span>' : ''}
          ${sys.is_contested_frontier ? '<span class="v2-pill v2-pill-purple">✦ 富矿争夺带</span>' : ''}
          ${sys.blockaded_days > 0 ? `<span class="v2-wax-seal">⛔ 封锁 ${sys.blockaded_days} 日</span>` : ''}
          ${sys.occupied_by ? `<span class="v2-wax-seal">🚩 被 ${escapeHtml(ctx.politiesMap.get(sys.occupied_by)?.name || sys.occupied_by)} 全面占领</span>` : ''}
          ${!sys.occupied_by && sys.orbital_control_by && sys.orbital_control_by !== sys.owner_polity ? `<span class="v2-pill v2-pill-gold">🛰 ${escapeHtml(ctx.politiesMap.get(sys.orbital_control_by)?.name || sys.orbital_control_by)} 夺取制空权 · 待陆军登星</span>` : ''}
        </div>
        ${sys.orbital_control_by === ctx.myPolity?.id && sys.owner_polity !== ctx.myPolity?.id ? `
          <div class="v2-stage-glass" style="padding:7px 9px;margin-bottom:10px;border:1px solid rgba(251,191,36,0.42)">
            <div class="v2-between" style="font-size:11.5px;margin-bottom:5px">
              <strong style="color:#fde68a">🛰 我方轨道行动姿态</strong>
              <span class="v2-muted v2-mono">${escapeHtml(sys.orbital_stance || 'blockade_only')}</span>
            </div>
            <div class="v2-row" style="gap:5px;flex-wrap:wrap">
              ${[['blockade_only', '⛔ 严密封锁'], ['selective_bombard', '🎯 精准炸工事'], ['heavy_siege', '🔥 重火力压制']].map(([stVal, stLbl]) => `
                <button type="button" class="v2-btn v2-btn-sm ${(sys.orbital_stance || 'blockade_only') === stVal ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                  data-orbital-sys="${escapeHtml(sys.id)}" data-orbital-stance="${stVal}">${stLbl}</button>
              `).join('')}
            </div>
          </div>
        ` : ''}

        <div class="v2-col" style="gap:8px;padding-top:8px;border-top:1px solid var(--v2-border)">
          ${(isSensorUnknown || sys.can_survey || sys.survey_order) ? renderSurveyAgencyPanelHtml(ctx, sys) : ''}
          ${!isSensorUnknown && sys.settle_quote?.can_settle ? renderSettleDeckHtml(ctx, sys) : ''}
          ${!isSensorUnknown && isNeutral ? `<button type="button" class="v2-btn ${sys.settle_quote?.can_settle ? 'v2-btn-sm v2-btn-ghost' : 'v2-btn-primary'}" data-cmd="claim_system" data-sys="${escapeHtml(sys.id)}">⚜ ${sys.settle_quote?.can_settle ? '仅宣称前哨主权（暂不殖民）' : '宣称星系主权'} (耗资 ${fmt(ctx.claimCost)} 信用)</button>` : ''}
          ${ctx.royalFleets.length > 0 ? `
            <div class="v2-row">
              <select class="v2-select" style="flex:1" data-dispatch-fleet>
                ${ctx.royalFleets.map((f) => `<option value="${escapeHtml(f.id)}">${escapeHtml(f.name)} (${f.ship_ids?.length || 0}舰 · ${escapeHtml(ctx.systemsMap.get(f.system_id)?.name || f.system_id)})</option>`).join('')}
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
                <div style="flex:1;min-width:0">
                  <strong>${escapeHtml(p.name || p.id)}</strong>
                  <div class="v2-row v2-map-planet-badges">
                    ${capital ? '<span class="v2-pill v2-pill-gold">👑 首都</span>' : ''}
                    ${p.habitable ? '<span class="v2-pill v2-pill-good">🌍 宜居</span>' : '<span class="v2-pill v2-muted">🪨 非宜居</span>'}
                    <span class="v2-pill ${stg.kind === 'colony' ? 'v2-pill-warn' : ''}">${escapeHtml(stg.label)}</span>
                  </div>
                  <div class="v2-row v2-muted" style="font-size:11.5px;margin-top:3px">
                    <span>${escapeHtml(planetClassLabel(p.planet_class))}</span>
                    <span>· 可工作人口 <b class="v2-mono" style="color:var(--v2-ink)">${fmtPop(num(p.population) * 1_000_000)}</b></span>
                    ${govInfo ? `<span>· ${escapeHtml(govInfo.label)}</span>` : ''}
                  </div>
                </div>
              </div>
              <button type="button" class="v2-btn v2-btn-sm v2-map-planet-open" data-map-planet-action>
                ${capital ? '👑 展开首都与家族分区' : '🪐 检视星球'}
              </button>
              ${feudalLocked ? `<div style="margin-top:7px">${renderFeudalLockBannerHtml(true)}</div>` : ''}
              ${isGovPlanet && (stg.kind === 'operational' || stg.kind === 'colony') ? `<div style="margin-top:7px">${renderGovernorRetentionSliderHtml(p.id, govRec, { compact: true })}</div>` : ''}
              ${stg.kind === 'operational' ? `
                <div class="v2-row" style="font-size:11px;margin-top:7px;flex-wrap:wrap">
                  <span class="v2-pill v2-pill-gold">税基 ${fmt(num(p.economy?.city_consumption_tax) + num(p.economy?.corporate_tax_total), 1)}/月</span>
                  <span class="v2-pill v2-pill-good">GDP ${fmt(p.economy?.monthly_gdp, 0)}/月</span>
                  <span class="v2-pill">稳定 ${fmtBp(p.stability_bp)}</span>
                  <span class="v2-pill ${num(p.crime_bp) > 2500 ? 'v2-pill-danger' : ''}">犯罪 ${fmtBp(p.crime_bp)}</span>
                </div>
                ${isMine ? `
                  <div class="v2-row" style="margin-top:7px;gap:6px">
                    <button type="button" class="v2-btn v2-btn-sm ${feudalLocked ? 'v2-btn-ghost' : 'v2-btn-primary'}" style="flex:1" data-inspect-planet="${escapeHtml(p.id)}">${feudalLocked ? '👁 查看封地档案（不可干预）' : '🏛 行星建设 / 地方保护'}</button>
                    ${!feudalLocked && p.id !== ctx.myPolity?.capital_planet_id && (!govInfo || govInfo.mode === 'direct_rule' || govInfo.mode === 'vacancy') ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-jump-enfeoff="${escapeHtml(p.id)}">👑 分封 / 派官</button>` : ''}
                  </div>
                ` : ''}
              ` : ''}
              ${canColonize ? (handledBySettleDeck
                ? '<div style="margin-top:7px;font-size:11px;color:#6ee7b7" data-stop-planet-open>↑ 请在上方「选择新星开拓体制」中一键决定直辖 / 总督 / 分封开拓</div>'
                : `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" style="margin-top:8px;width:100%" data-cmd="colonize_planet" data-planet="${escapeHtml(p.id)}">🏛 派遣殖民团建城 (耗资 ${fmt(ctx.colonizeCost)} · 12月完工)</button>`) : ''}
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

      ${renderBlindBoxStarMapAlertsHtml(ctx.raw)}
      ${/* --- [p5a-swarm-multicorp] --- */ renderVoidSwarmMapAlertHtml(ctx.raw)}

      ${sysFleets.length ? `
        <div class="v2-card">
          <div class="v2-card-title"><span>驻泊皇家舰队</span><span class="v2-mono">${sysFleets.length} 支</span></div>
          ${sysFleets.map((f) => `<div class="v2-between" style="font-size:12px;padding:5px 0"><strong>⚜ ${escapeHtml(f.name)}</strong><span class="v2-mono">${f.ship_ids?.length || 0} 艘 · ${DOCTRINE_LABELS[f.doctrine] || f.doctrine}</span></div>`).join('')}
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

    const minRec = Math.max(1, num(endow.mineral_recoverable, 50000));
    const minRem = Math.max(0, minRec - num(endow.mineral_extracted, 0));
    const minPct = Math.round((minRem / minRec) * 100);
    const gasRec = Math.max(1, num(endow.rare_gas_recoverable, 20000));
    const gasRem = Math.max(0, gasRec - num(endow.rare_gas_extracted, 0));
    const gasPct = Math.round((gasRem / gasRec) * 100);

    morphHtml(stageEl, `
      <div class="v2-chamber-wrap" data-morph-key="tab-planets">
        ${imperialChamberStageHtml({
          tabId: 'planets',
          art: LORD_ART.throne,
          kicker: 'IMPERIAL FISCAL STEWARDSHIP · INDEPENDENT FIRMS, RESERVE CAPS & LOCAL PROTECTION',
          title: `🏛 税政与独立企业 · ${p.name}`,
          note: '领主只管信用币与税政，不直接持有资源：每颗星球的 8 家行业公司按自然储量上限、资本投资、效率与本地劳动力自主生产，并在帝国国内市场自由竞争销量配额甚至相互吞并；领主/贵族/总督可调节行业税、资助企业、制定地方产业保护，并用纯信用币修建市政基建、宫殿奇观或资助国家垄断公司。',
          noteOpen: openHelpTabs.has('planets'),
          kpisHtml: `
            <span class="v2-pill ${ctx.overDomain > 0 ? 'v2-wax-seal' : 'v2-pill-gold'}">👑 直辖 ${ctx.directDomainUsed}/${ctx.directDomainLimit}${ctx.overDomain > 0 ? ' · 超限!' : ''}</span>
            <span class="v2-pill v2-pill-good">🏙 城市税 +${fmt(econ.city_consumption_tax, 1)}/月</span>
            <span class="v2-pill v2-pill-gold">🏭 企业税 +${fmt(econ.corporate_tax_total, 1)}/月</span>
            <span class="v2-pill v2-pill-cyan">👷 本地薪 ${fmt(p.local_wage_milli, 1)} Cr/百人</span>
          `,
          bottomHtml: `
            <div class="v2-planet-strip">
              ${sorted.map((pl) => {
                const plGov = parseGov(ctx.govPlanetsMap.get(pl.id) || pl.governance_mode);
                const plOp = parseStage(pl.stage).kind === 'operational';
                const plCap = pl.id === ctx.myPolity?.capital_planet_id;
                const badgeCls = !plOp ? 'v2-pill-warn' : plCap ? 'v2-pill-gold' : plGov.mode === 'direct_rule' ? 'v2-wax-seal' : plGov.mode === 'feudal_fief' ? 'v2-pill-purple' : 'v2-pill-cyan';
                const badgeTxt = !plOp ? '建城中' : plCap ? '👑 首都' : plGov.mode === 'direct_rule' ? `⚠ 直辖 ${Math.round(num(pl.direct_rule_eff_bp, 4500) / 100)}%` : plGov.label;
                const plTaxTot = num(pl.economy?.city_consumption_tax) + num(pl.economy?.corporate_tax_total);
                return `
                  <button type="button" class="v2-planet-tab-card ${pl.id === p.id ? 'is-active' : ''}" data-select-planet="${escapeHtml(pl.id)}">
                    ${planetOrbSvg(pl.planet_class, pl.id, 34)}
                    <div style="flex:1;min-width:0">
                      <div class="v2-between" style="gap:4px">
                        <strong style="font-size:12.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${escapeHtml(pl.name)}</strong>
                        ${pl.anti_takeover_active ? '<span title="反收购保护令生效中">🛡</span>' : ''}
                      </div>
                      <div class="v2-row" style="gap:5px;margin-top:3px">
                        <span class="${badgeCls}" style="font-size:10px;padding:1px 6px">${badgeTxt}</span>
                        <span class="v2-mono v2-gold" style="font-size:10.5px">税+${fmt(plTaxTot, 0)}</span>
                      </div>
                    </div>
                  </button>
                `;
              }).join('')}
            </div>
          `,
        })}

        ${isDirect && vg?.monarch_away_direct_rule_locked ? `<aside class="vg-royal-alert" role="alert" data-morph-key="planet-royal-alert">
          <strong>⚠ 御驾离京 · ${escapeHtml(vg.monarch_away_reason_zh)}</strong>
          <button type="button" class="v2-btn" data-jump-tab="warroom" data-jump-section="army">⚔ 前往装甲整备殿召回皇帝</button>
        </aside>` : ''}

        ${p.queue?.length || civicQueue.length ? `
          <section class="v2-card" data-morph-key="construction-${escapeHtml(p.id)}">
            <div class="v2-card-title"><span>🏗 行星施工队列</span></div>
            ${[...toList(p.queue), ...civicQueue].map(j => {
              const kind = j.project || j.target?.district || j.target?.building;
              const catalog = j.project ? ctx.civicProjectCatalog : j.target?.district ? ctx.districtCatalog : ctx.buildingCatalog;
              const refund = p.construction_refunds?.[j.id];
              return `<div class="v2-between" data-morph-key="${escapeHtml(j.id)}" style="flex-wrap:wrap;gap:8px">
                <strong>${escapeHtml(catalog.find(x => x.kind === kind)?.name || kind)}${j.target_level ? ` Lv.${j.target_level}` : ''}</strong>
                <span class="v2-mono">剩 ${j.months_left}/${j.total_months} 月</span>
                ${canManage && refund != null ? `<span class="v2-row"><small class="v2-muted">可退 ${fmt(refund, 3)} Cr</small>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-construction="${escapeHtml(j.id)}" data-planet="${escapeHtml(p.id)}">✕ 取消</button></span>` : escapeHtml(j.funded_by)}
              </div>`;
            }).join('')}
          </section>` : ''}

        ${showOverAlert ? `
          <div class="v2-domain-alert">
            <div>
              <strong style="color:#fecaca;font-size:14px">⚠ 「${escapeHtml(p.name)}」处于低效非首都直辖：征税效率仅 <span class="v2-mono">${Math.round(num(p.direct_rule_eff_bp, 4500) / 100)}%</span>，行政耗费约 <span class="v2-mono">${fmt(p.direct_rule_admin_est, 0)}</span>/月！</strong>
              <div class="v2-muted" style="font-size:12px;margin-top:2px">分封世袭贵族可享 90% 税效并由贵族 AI 制定地方产业保护与资助本地企业；委派流官总督可获当代高忠诚与短期高额解缴。</div>
            </div>
            <button type="button" class="v2-btn v2-btn-primary" data-toggle-gov-form="${escapeHtml(p.id)}">${expandedDelegate ? '收起分封诏书' : '👑 立即分封贵族 / 委派总督'}</button>
          </div>
          ${expandedDelegate ? `
            <div class="v2-grid-2">
              <form class="v2-card v2-col" data-form-enfeoff="${escapeHtml(p.id)}" style="border-color:rgba(168,85,247,0.45)">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                  <strong style="color:#d8b4fe">🛡 册封世袭贵族（92% 税效 · 自主扩城深耕）</strong>
                  <span class="v2-pill v2-pill-good v2-mono" data-enfeoff-charter-preview="${escapeHtml(p.id)}">👑 国库立收册封金 +${fmt(p.enfeoff_charter_fee_to_lord, 0)} 信用</span>
                </div>
                <div class="v2-row">
                  <input class="v2-input" name="house_name" value="${escapeHtml(p.name)}氏族" style="flex:1" required>
                  <input class="v2-input v2-mono" name="due_pct" type="number" min="15" max="60" value="30" style="width:66px" data-enfeoff-due-input="${escapeHtml(p.id)}" title="上贡(%) · 越低则当场册封金越高">
                  <input class="v2-input v2-mono" name="seed_grant" type="number" min="0" max="10000" value="0" style="width:76px" title="可选皇室启动赐金">
                  <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">颁布分封诏书</button>
                </div>
              </form>
              <form class="v2-card v2-col" data-form-appoint="${escapeHtml(p.id)}" style="border-color:rgba(56,189,248,0.45)">
                <strong style="color:#7dd3fc">📜 委派流官总督（当代高忠 · 须防贪墨重税）</strong>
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
          <div class="v2-card" style="padding:12px 15px;border-color:${isFief ? 'rgba(168,85,247,0.52)' : 'rgba(56,189,248,0.45)'};display:flex;flex-direction:column;gap:10px">
            <div class="v2-between" style="flex-wrap:wrap;gap:10px">
              <div class="v2-row" style="gap:10px">
                ${isFief && houseObj ? portraitMedallionSvg({ id: houseObj.id, houseId: houseObj.id, generation: num(houseObj.generation, 0) + 1, headName: houseObj.head_name, kind: 'noble', color: houseObj.crest_color || houseCrestColor(houseObj.id), size: 48, instanceId: `pl_${houseObj.id}` }) : ''}
                ${isGov && govObj ? portraitMedallionSvg({ id: govObj.id, kind: 'governor', size: 48, instanceId: `pl_${govObj.id}` }) : ''}
                <div>
                  <strong class="v2-serif" style="font-size:15px;color:${isFief ? '#e9d5ff' : '#7dd3fc'}">
                    ${isFief ? `🛡 世袭封地 · ${escapeHtml(houseObj?.name || '贵族领地')}` : `📜 流官辖区 · 总督 ${escapeHtml(govObj?.name || '')}`}
                  </strong>
                  <div style="font-size:12px;color:#f6e3b4;margin-top:3px">${escapeHtml(p.last_ai_note || (isFief ? '🏰 贵族 AI 自主制定封地行业税与地方产业保护' : '📜 总督 AI 自主执行辖区征税与市政营建'))}</div>
                </div>
              </div>
              <div class="v2-row" style="gap:7px">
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

        ${!isOp ? `
          <div class="v2-card"><div class="v2-empty">🚧 「${escapeHtml(p.name)}」尚在 ${escapeHtml(stg.label)}，建城完工后将自动孕育 8 家独立星球行业公司并纳入帝国统一市场。</div></div>
        ` : `
          <!-- Continuous Natural Endowment Ceilings & Urban Consumption Tax Bar -->
          <div class="v2-grid-2">
            <div class="v2-card" style="padding:12px 14px">
              <div class="v2-between" style="margin-bottom:8px">
                <strong class="v2-serif" style="color:#f6e3b4">🌍 自然资源储备上限与品位（边际递减约束）</strong>
                <span class="v2-pill v2-pill-cyan">👥 民工 ${fmt(econ.labor_available, 0)} · 岗 ${fmt(econ.jobs_total, 0)}</span>
              </div>
              <div class="v2-endow-grid">
                <div class="v2-endow-box">
                  <div class="v2-between" style="font-size:11px"><span>⛏ 矿产储量</span><strong class="v2-mono v2-gold">${minPct}% · ${(num(endow.mineral_grade_bp, 10000) / 10000).toFixed(2)}x</strong></div>
                  <div class="v2-bar" style="margin:4px 0"><div class="v2-bar-fill is-gold" style="width:${minPct}%"></div></div>
                  <div class="v2-mono v2-muted" style="font-size:10px">余 ${fmt(minRem, 0)} / ${fmt(minRec, 0)} · 峰 ${fmt(endow.mineral_flow_cap, 0)}/月</div>
                </div>
                <div class="v2-endow-box">
                  <div class="v2-between" style="font-size:11px"><span>💨 稀有气储量</span><strong class="v2-mono v2-purple">${gasPct}% · ${(num(endow.rare_gas_grade_bp, 10000) / 10000).toFixed(2)}x</strong></div>
                  <div class="v2-bar" style="margin:4px 0"><div class="v2-bar-fill" style="width:${gasPct}%;background:#c084fc"></div></div>
                  <div class="v2-mono v2-muted" style="font-size:10px">余 ${fmt(gasRem, 0)} / ${fmt(gasRec, 0)} · 峰 ${fmt(endow.rare_gas_flow_cap, 0)}/月</div>
                </div>
                <div class="v2-endow-box">
                  <div class="v2-between" style="font-size:11px"><span>⚡ 能源承载上限</span><strong class="v2-mono v2-cyan">${fmt(endow.energy_flow_cap, 0)}/月</strong></div>
                  <div class="v2-mono v2-muted" style="font-size:10.5px;margin-top:4px">品位 ${(num(endow.energy_grade_bp, 10000) / 10000).toFixed(2)}x · 可再生上限</div>
                </div>
                <div class="v2-endow-box">
                  <div class="v2-between" style="font-size:11px"><span>🌾 生态农业上限</span><strong class="v2-mono v2-good">${fmt(endow.agri_flow_cap, 0)}/月</strong></div>
                  <div class="v2-mono v2-muted" style="font-size:10.5px;margin-top:4px">品位 ${(num(endow.agri_grade_bp, 10000) / 10000).toFixed(2)}x · 可再生上限</div>
                </div>
              </div>
            </div>

            <!-- City Consumption Tax & Local Industry Protection Policy -->
            <div class="v2-card" style="padding:12px 14px;display:flex;flex-direction:column;gap:9px">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                <strong class="v2-serif" style="color:#f6e3b4">🏙 城市消费税 &amp; 🛡 地方产业保护政策</strong>
                <span class="v2-pill ${shieldOn ? 'v2-wax-seal' : ''}">${shieldOn ? '🛡 反恶意收购保护中' : '市场自由并购'}</span>
              </div>
              <div class="v2-between" style="padding:7px 9px;border-radius:7px;background:rgba(212,168,79,0.08);border:1px solid rgba(212,168,79,0.24);flex-wrap:wrap;gap:6px">
                <div style="font-size:11.5px">
                  居民薪资 <b class="v2-mono">${fmt(econ.household_wage_income, 1)}</b> · 消费 <b class="v2-mono">${fmt(econ.city_consumption_spend, 1)}</b> → 税入 <b class="v2-mono v2-good">+${fmt(econ.city_consumption_tax, 1)} Cr/月</b>
                </div>
                <div class="v2-row" style="gap:4px">
                  <button type="button" class="v2-btn v2-btn-sm" ${!canManage || cityTaxBp <= 0 ? 'disabled' : ''} data-city-tax="${escapeHtml(p.id)}" data-bp="${Math.max(0, cityTaxBp - 200)}">−2%</button>
                  <strong class="v2-mono v2-gold" style="min-width:44px;text-align:center">${(cityTaxBp / 100).toFixed(0)}%</strong>
                  <button type="button" class="v2-btn v2-btn-sm" ${!canManage || cityTaxBp >= 2500 ? 'disabled' : ''} data-city-tax="${escapeHtml(p.id)}" data-bp="${Math.min(2500, cityTaxBp + 200)}">＋2%</button>
                </div>
              </div>
              <div class="v2-row" style="gap:6px;flex-wrap:wrap;font-size:11.5px">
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
                <span class="v2-muted" style="margin-left:4px">本地优先 (<b class="v2-mono v2-gold">${Math.round(num(policy.local_preference_bp, 0) / 100)}%</b>):</span>
                ${[0, 1500, 3000, 4500].map((bp) => `
                  <button type="button" class="v2-btn v2-btn-sm ${num(policy.local_preference_bp) === bp ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    ${!canManage ? 'disabled' : ''}
                    data-local-policy="${escapeHtml(p.id)}"
                    data-barrier="${num(policy.import_barrier_bp, 0)}"
                    data-pref="${bp}"
                    data-shield="${shieldOn ? 'true' : 'false'}"
                    data-focus-sec="${escapeHtml(policy.protected_sector || '')}">${bp / 100}%</button>
                `).join('')}
                <button type="button" class="v2-btn v2-btn-sm ${shieldOn ? 'v2-btn-danger' : ''}" style="margin-left:auto"
                  ${!canManage ? 'disabled' : ''}
                  data-local-policy="${escapeHtml(p.id)}"
                  data-barrier="${num(policy.import_barrier_bp, 0)}"
                  data-pref="${num(policy.local_preference_bp, 0)}"
                  data-shield="${shieldOn ? 'false' : 'true'}"
                  data-focus-sec="${escapeHtml(policy.protected_sector || '')}">
                  ${shieldOn ? '🛡 解除反收购令' : '🛡 开启6月反收购令 (35/月)'}
                </button>
              </div>
              <form class="v2-row" style="gap:6px;flex-wrap:wrap;font-size:11px;padding-top:4px;border-top:1px dashed rgba(212,168,79,0.18)" data-form-local-policy="${escapeHtml(p.id)}" data-shield="${shieldOn ? 'true' : 'false'}" data-focus-sec="${escapeHtml(policy.protected_sector || '')}">
                <span class="v2-muted">精确自定义:</span>
                <label class="v2-row" style="gap:4px">壁垒%<input class="v2-input v2-mono" name="barrier_pct" type="number" min="0" max="15" step="1" value="${Math.round(num(policy.import_barrier_bp, 0) / 100)}" style="width:52px" ${!canManage ? 'disabled' : ''}></label>
                <label class="v2-row" style="gap:4px">本地优先%<input class="v2-input v2-mono" name="pref_pct" type="number" min="0" max="45" step="1" value="${Math.round(num(policy.local_preference_bp, 0) / 100)}" style="width:54px" ${!canManage ? 'disabled' : ''}></label>
                <button type="submit" class="v2-btn v2-btn-sm v2-btn-ghost" ${!canManage ? 'disabled' : ''}>应用自定义</button>
              </form>
            </div>
          </div>

          ${(() => {
            const d = econ.demographics || {};
            const popP = num(p.population, 0) * 1_000_000;
            const capP = num(econ.housing_cap, 0);
            const occPct = (num(d.housing_occupancy_bp, 0) / 100).toFixed(1);
            const annPct = num(d.annualized_natural_bp, 0) / 100;
            const careerYrs = (num(d.working_career_months, 480) / 12).toFixed(0);
            const fmtDemoRate = (ppm) => {
              const pct = (num(ppm, 0) * 12) / 10_000;
              return `${pct >= 0 ? '+' : ''}${pct.toFixed(2)}%/年`;
            };
            const fmtSignedP = (persons) => {
              const n = num(persons, 0);
              if (n === 0) return '0';
              return `${n > 0 ? '+' : '-'}${fmtPop(Math.abs(n))}`;
            };
            return `
              <details class="v2-fold" data-fold-key="planet-demo-${escapeHtml(p.id)}">
                <summary class="v2-between" style="flex-wrap:wrap;gap:8px;cursor:pointer">
                  <span>👥 <strong>可工作人口流量与参数拆解</strong> · 当前 <b class="v2-mono">${fmtPop(popP)}</b> / 住房上限 <b class="v2-mono">${fmtPop(capP)}</b>（入住 ${occPct}%）</span>
                  <span class="v2-row" style="gap:6px">
                    <span class="v2-pill ${annPct >= 0 ? 'v2-pill-good' : 'v2-pill-danger'}">年化 ${annPct >= 0 ? '+' : ''}${annPct.toFixed(2)}%/年</span>
                    <span class="v2-pill">上月净变 ${fmtSignedP(d.net_change_persons)}</span>
                    <span class="v2-muted" style="font-size:11px">点击查看逐项影响 ▾</span>
                  </span>
                </summary>
                <div class="v2-grid-2" style="margin-top:10px;font-size:12px">
                  <div class="v2-card" style="padding:10px 12px;margin:0;display:flex;flex-direction:column;gap:5px">
                    <strong style="color:#86efac">📈 出生与适龄入池因子（决定滞后届龄供给）</strong>
                    <div class="v2-between"><span>基础适龄入池</span><span class="v2-mono">${fmtDemoRate(d.base_entry_ppm)}</span></div>
                    <div class="v2-between"><span>技能教育抚养成本（加权技能 ${(num(d.weighted_skill_bp, 0) / 100).toFixed(1)}%）</span><span class="v2-mono" style="color:#fca5a5">${fmtDemoRate(-num(d.rearing_drag_ppm, 0))}</span></div>
                    <div class="v2-between"><span>住房空间与拥挤度（入住 ${occPct}%）</span><span class="v2-mono" style="color:${num(d.housing_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtDemoRate(d.housing_effect_ppm)}</span></div>
                    <div class="v2-between"><span>粮食供需影响（净粮 ${fmt(econ.net_food, 1)}）</span><span class="v2-mono" style="color:${num(d.food_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtDemoRate(d.food_effect_ppm)}</span></div>
                    <div class="v2-between"><span>民生幸福度影响（幸福 ${fmtBp(p.happiness_bp)}）</span><span class="v2-mono" style="color:${num(d.happiness_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtDemoRate(d.happiness_effect_ppm)}</span></div>
                    <div class="v2-between"><span>城市消费税影响（税率 ${(cityTaxBp / 100).toFixed(0)}%）</span><span class="v2-mono" style="color:${num(d.city_tax_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtDemoRate(d.city_tax_effect_ppm)}</span></div>
                    <div class="v2-between"><span>战争疲惫压制（疲惫 ${(num(d.war_fatigue_bp, 0) / 100).toFixed(1)}%）</span><span class="v2-mono" style="color:#fca5a5">${fmtDemoRate(-num(d.war_fatigue_drag_ppm, 0))}</span></div>
                    <div class="v2-between" style="border-top:1px dashed rgba(212,168,79,0.25);padding-top:5px;margin-top:2px"><span>当期新出生入池率</span><strong class="v2-mono v2-gold">${fmtDemoRate(d.effective_birth_entry_ppm)}</strong></div>
                    <div class="v2-between"><span>届龄实际入池（滞后 ${num(d.lag_months, 24)} 月）</span><strong class="v2-mono" style="color:#86efac">${fmtDemoRate(d.maturing_inflow_ppm)}（上月 +${fmtPop(d.last_maturing_persons)}）</strong></div>
                  </div>
                  <div class="v2-card" style="padding:10px 12px;margin:0;display:flex;flex-direction:column;gap:5px">
                    <strong style="color:#fca5a5">📉 退龄、减员与星际迁移拆解</strong>
                    <div class="v2-between"><span>工作周期自然退龄（工龄 ${careerYrs} 年 / ${num(d.working_career_months, 480)} 月）</span><span class="v2-mono" style="color:#fca5a5">${fmtDemoRate(-num(d.retirement_outflow_ppm, 0))}</span></div>
                    <div class="v2-between"><span>饥荒 / 封锁超额减员</span><span class="v2-mono" style="color:${num(d.excess_mortality_ppm, 0) > 0 ? '#fca5a5' : '#94a3b8'}">${fmtDemoRate(-num(d.excess_mortality_ppm, 0))}</span></div>
                    <div class="v2-between" style="border-top:1px dashed rgba(212,168,79,0.25);padding-top:5px;margin-top:2px"><span>上月合计退龄与减员</span><strong class="v2-mono" style="color:#fca5a5">-${fmtPop(d.last_exits_persons)}</strong></div>
                    <div class="v2-between"><span>当期自然年化净增速</span><strong class="v2-mono" style="color:${annPct >= 0 ? '#86efac' : '#fca5a5'}">${annPct >= 0 ? '+' : ''}${annPct.toFixed(2)}%/年</strong></div>
                    <div class="v2-between"><span>上月星际净移民</span><strong class="v2-mono v2-cyan">${fmtSignedP(d.last_migration_persons)}</strong></div>
                    <div class="v2-between"><span>上月可工作人口净变动</span><strong class="v2-mono" style="color:${num(d.net_change_persons, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtSignedP(d.net_change_persons)}</strong></div>
                    <div class="v2-muted" style="font-size:11px;margin-top:auto;padding-top:5px;border-top:1px dashed rgba(148,163,184,0.18)">提示：扩建城市居住区、保障粮食、降低城市消费税或维持和平可提升入池；高教育化会自然抬高抚养成本并收窄增速。</div>
                  </div>
                </div>
              </details>
            `;
          })()}

          <!-- Independent Per-Planet Domestic Sector Companies Ledger (with Quick Health Filter) -->
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title" style="flex-wrap:wrap;gap:8px">
              <span>🏭 本星 ${firms.length} 大独立行业公司（调税影响利润与扩产 · 可设重点或资助）</span>
              <div class="v2-row" style="gap:6px;flex-wrap:wrap;align-items:center">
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
                    <div class="v2-between" style="gap:6px">
                      <div class="v2-row" style="gap:6px">
                        <span style="font-size:17px">${SECTOR_ICONS[sec] || '🏭'}</span>
                        <strong style="font-size:13.5px;color:#f6e3b4">${escapeHtml(fm.name)}</strong>
                        ${isProtected ? '<span class="v2-pill v2-pill-good" style="font-size:10px">★ 减税-5%</span>' : ''}
                      </div>
                      <span class="v2-pill ${statusCls}" style="font-size:10.5px">${escapeHtml(fm.last_status || '运营中')}</span>
                    </div>

                    <div class="v2-row" style="gap:5px;flex-wrap:wrap;font-size:10.5px">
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

                    ${fm.last_ma_note ? `<div style="font-size:10.5px;color:#d8b4fe">📌 ${escapeHtml(fm.last_ma_note)}</div>` : ''}

                    <div class="v2-between" style="padding-top:6px;border-top:1px solid rgba(212,168,79,0.18);gap:6px;flex-wrap:wrap">
                      <div class="v2-row" style="gap:4px">
                        <span class="v2-muted" style="font-size:11px">行业税</span>
                        <button type="button" class="v2-btn v2-btn-sm" ${!canManage || taxBp <= 0 ? 'disabled' : ''} data-sector-tax="${escapeHtml(sec)}" data-planet="${escapeHtml(p.id)}" data-bp="${Math.max(0, taxBp - 500)}">−5%</button>
                        <strong class="v2-mono v2-gold" style="min-width:36px;text-align:center">${Math.round(taxBp / 100)}%</strong>
                        <button type="button" class="v2-btn v2-btn-sm" ${!canManage || taxBp >= 4500 ? 'disabled' : ''} data-sector-tax="${escapeHtml(sec)}" data-planet="${escapeHtml(p.id)}" data-bp="${Math.min(4500, taxBp + 500)}">＋5%</button>
                        <span class="v2-mono v2-good" style="font-size:11px">+${fmt(fm.last_tax_paid, 1)}</span>
                      </div>
                      <div class="v2-row" style="gap:4px">
                        ${!canManage ? `<span class="v2-pill ${isFief ? 'v2-pill-purple' : 'v2-pill-cyan'}" style="font-size:10px">🔒 ${escapeHtml(lockLbl)}</span>` : `
                          <button type="button" class="v2-btn v2-btn-sm ${isProtected ? 'v2-btn-good' : 'v2-btn-ghost'}" data-local-policy="${escapeHtml(p.id)}" data-barrier="${num(policy.import_barrier_bp, 0)}" data-pref="${num(policy.local_preference_bp, 0)}" data-shield="${shieldOn ? 'true' : 'false'}" data-focus-sec="${isProtected ? '' : escapeHtml(sec)}" title="将该行业设为本星重点减税(-5%)扶持对象">${isProtected ? '✓重点' : '设重点'}</button>
                          <input type="number" class="v2-input v2-mono" data-firm-sub-amt="${escapeHtml(p.id)}:${escapeHtml(sec)}" value="250" min="50" max="5000" step="50" style="width:58px" title="自定义资助金额 (Cr)">
                          <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-subsidize-firm="${escapeHtml(p.id)}" data-sector="${escapeHtml(sec)}" data-amount="250">💰 资助</button>
                        `}
                      </div>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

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
                      <strong style="font-size:12.5px;color:#f6e3b4">${CIVIC_ICONS[pr.kind] || '🏛'} ${escapeHtml(pr.name)}</strong>
                      <span class="v2-pill v2-pill-gold v2-mono">Lv.${lv}/${pr.max_level}</span>
                    </div>
                    <div class="v2-muted" style="font-size:11px;line-height:1.35">${escapeHtml(pr.summary)}</div>
                    <div class="v2-between" style="margin-top:auto;padding-top:6px">
                      <span class="v2-mono v2-gold" style="font-size:11px">💰 ${pr.cost_trade} Cr · ${pr.build_months}月</span>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-build-civic="${escapeHtml(pr.kind)}" data-planet="${escapeHtml(p.id)}" ${!canManage || maxed || civicQueue.length >= 2 ? 'disabled' : ''}>${!canManage ? escapeHtml(lockLbl) : maxed ? '已满级' : '出资兴建'}</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>

            <div class="v2-choice-section-title" style="margin-top:4px;flex-wrap:wrap;gap:6px">
              <span>👑 皇室宫殿、星际奇观与国家垄断公司扶持（纯信用币消费）</span>
              <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-subsidize-corp="500">🏭 资助特许公司 500 Cr</button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-subsidize-corp="1000">🏭 扶持特许公司 1000 Cr</button>
                <form class="v2-row" style="gap:4px" data-form-subsidize-corp>
                  <input class="v2-input v2-mono" name="amount" type="number" min="50" max="10000" step="50" value="300" style="width:68px" title="自定义资助帝国特许公司金额">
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
                  <div class="v2-bldg-slot" style="${done ? 'border-color:#f6dc9b;background:rgba(56,36,24,0.65)' : ''}">
                    <div class="v2-between">
                      <strong style="font-size:13px;color:#fae4b0">${WONDER_ICONS[w.kind] || '👑'} ${escapeHtml(w.name)}</strong>
                      <span class="v2-pill ${done ? 'v2-pill-good' : building ? 'v2-pill-warn' : ''}">${done ? '✓ 已竣工' : building ? `剩 ${prog.months_left} 月` : '未敕建'}</span>
                    </div>
                    <div class="v2-muted" style="font-size:11px;line-height:1.35">${escapeHtml(w.summary)}</div>
                    <div class="v2-between" style="margin-top:auto;padding-top:6px">
                      <span class="v2-mono v2-gold" style="font-size:11px">💰 ${w.cost_trade} Cr · ${w.build_months}月</span>
                      ${building ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-wonder="${escapeHtml(w.kind)}">✕ 取消奇观施工</button>` : `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-start-wonder="${escapeHtml(w.kind)}" ${done ? 'disabled' : ''}>${done ? '荣耀永存' : '敕建工程'}</button>`}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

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
                    <div class="v2-between" style="font-size:12px;padding:5px 8px;border-radius:6px;background:rgba(212,168,79,0.06)">
                      <span>⛏ <b>${escapeHtml(resLabel(dep.resource_id))}</b> · 品位 ${(num(dep.richness_bp, 10000) / 10000).toFixed(2)}x · 储量 ${fmt(dep.remaining_reserve)}</span>
                      ${dep.concession_id ? '<span class="v2-pill v2-pill-cyan">已特许开采</span>' : isAuctioning ? '<span class="v2-pill v2-pill-warn">竞标中</span>' : `<button type="button" class="v2-btn v2-btn-sm" data-quick-auction="${escapeHtml(dep.id)}" ${!canManage ? 'disabled' : ''}>${!canManage ? escapeHtml(lockLbl) : '发包采矿租约'}</button>`}
                    </div>
                  `;
                }).join('')}
              </div>
            </details>
          ` : ''}

          <details class="v2-fold" data-fold-key="planet_legacy_controls" ${openFoldKeys.has('planet_legacy_controls') ? 'open' : ''}>
            <summary>
              <div class="v2-row"><strong>🏛 进阶行星市政区划、特种建筑、单星传统税制与储运配置</strong><span class="v2-pill">区划 ${Object.values(dev.districts || {}).reduce((a, b) => a + num(b, 0), 0)}/${num(dev.max_districts, 12)} · 建筑 ${(dev.buildings || []).length}</span></div>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body" style="display:flex;flex-direction:column;gap:12px">
              <!-- Districts -->
              <div>
                <div class="v2-muted" style="font-size:11.5px;margin-bottom:6px">行省市政区划（扩建住房与基础承载）</div>
                <div class="v2-district-grid">
                  ${(ctx.districtCatalog || []).map((d) => {
                    const cnt = num((dev.districts || {})[d.kind], 0);
                    return `
                      <div class="v2-district-tile">
                        <div class="v2-between"><strong>${escapeHtml(d.name || d.kind)}</strong><span class="v2-mono v2-gold">${cnt} 座</span></div>
                        <div class="v2-muted" style="font-size:10.5px">${escapeHtml(d.summary || '')}</div>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-build-district="${escapeHtml(d.kind)}" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''}>＋ 兴建 (${d.cost_trade || 180} Cr)</button>
                      </div>
                    `;
                  }).join('')}
                </div>
              </div>
              <!-- Buildings + Demolish -->
              <div>
                <div class="v2-muted" style="font-size:11.5px;margin-bottom:6px">特种星球建筑（已建 ${(dev.buildings || []).length} 座 · 可新建或拆除）</div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-bottom:8px">
                  ${(dev.buildings || []).length === 0 ? '<span class="v2-muted" style="font-size:11px">暂无特种建筑</span>' : (dev.buildings || []).map((bk) => {
                    const bm = (ctx.buildingCatalog || []).find((x) => x.kind === bk);
                    return `<span class="v2-pill v2-pill-gold">${escapeHtml(bm?.name || bk)} <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:0 5px;margin-left:4px" data-demolish-bldg="${escapeHtml(bk)}" data-planet="${escapeHtml(p.id)}" ${!canManage ? 'disabled' : ''} title="拆除该建筑">✕</button></span>`;
                  }).join('')}
                </div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap">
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
                  <div style="padding:8px 10px;border-radius:8px;background:rgba(0,0,0,0.22);border:1px solid rgba(212,168,79,0.18)">
                    <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
                      <span class="v2-muted" style="font-size:11.5px">单星独立税则覆盖 (${useDef ? '跟随帝国默认' : '独立覆盖生效'})</span>
                      <div class="v2-row" style="gap:5px">
                        <button type="button" class="v2-btn v2-btn-sm ${useDef ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-mode="${escapeHtml(p.id)}" data-use-default="true" data-poll="${escapeHtml(pPoll)}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>跟随帝国默认</button>
                        <button type="button" class="v2-btn v2-btn-sm ${!useDef ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-mode="${escapeHtml(p.id)}" data-use-default="false" data-poll="${escapeHtml(pPoll)}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>单星独立覆盖</button>
                      </div>
                    </div>
                    <div class="v2-row" style="gap:5px;flex-wrap:wrap;font-size:11px;margin-bottom:6px">
                      <span class="v2-muted">人头税档:</span>
                      ${POLL_TIERS.map((t) => `<button type="button" class="v2-btn v2-btn-sm ${pPoll === t.id ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-poll="${escapeHtml(p.id)}" data-tier="${t.id}" data-ind="${pInd}" ${!canManage ? 'disabled' : ''}>${t.label}(${t.rate})</button>`).join('')}
                      <span class="v2-muted" style="margin-left:6px">工业税:</span>
                      ${[500, 1000, 1500, 2000, 2500].map((bp) => `<button type="button" class="v2-btn v2-btn-sm ${pInd === bp ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-planet-tax-ind="${escapeHtml(p.id)}" data-poll="${escapeHtml(pPoll)}" data-ind="${bp}" ${!canManage ? 'disabled' : ''}>${bp / 100}%</button>`).join('')}
                    </div>
                    <div class="v2-row" style="gap:5px;flex-wrap:wrap;font-size:11px">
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
                  <div class="v2-row" style="gap:8px;flex-wrap:wrap;font-size:11px;padding:7px 10px;border-radius:8px;background:rgba(0,0,0,0.2)">
                    <span class="v2-muted">旧版储运配额:</span>
                    <select class="v2-select" data-route-depot="${escapeHtml(p.id)}" style="width:auto" ${!canManage ? 'disabled' : ''}>
                      ${ctx.ownedSystems.map((s) => `<option value="${escapeHtml(s.id)}" ${(d.depot_system_id || p.system_id) === s.id ? 'selected' : ''}>${escapeHtml(s.name)}</option>`).join('')}
                    </select>
                    <label>储备 ${Math.round(num(d.store_depot_bp) / 100)}% <input type="range" min="0" max="100" step="10" value="${Math.round(num(d.store_depot_bp) / 100)}" data-route-slider="store" data-planet="${escapeHtml(p.id)}" style="width:70px" ${!canManage ? 'disabled' : ''}></label>
                    <label>内销 ${Math.round(num(d.sell_domestic_bp) / 100)}% <input type="range" min="0" max="100" step="10" value="${Math.round(num(d.sell_domestic_bp) / 100)}" data-route-slider="domestic" data-planet="${escapeHtml(p.id)}" style="width:70px" ${!canManage ? 'disabled' : ''}></label>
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
    const noblesById = toMap(ctx.nobles, 'id');
    const enfeoffedIds = new Set(ctx.houses.map((h) => h.id));
    const unlandedNobles = ctx.nobles.filter((n) => !enfeoffedIds.has(n.id));

    morphHtml(stageEl, sectionsHtml() + `
      <div class="v2-chamber-wrap" data-morph-key="tab-court">
        ${imperialChamberStageHtml({
          tabId: 'court',
          art: LORD_ART.court,
          kicker: 'IMPERIAL COURT · FEUDAL VASSALS & CENSORATE',
          title: '⚜ 皇家议事厅 · 外廷',
          note: '近畿直辖集权，2–4 跳边疆宜分封世袭贵族长远耕耘（换代忠诚 0.78× 衰减），远疆委派流官总督或发包矿权，谨防频繁罢官引发贪腐。',
          noteOpen: openHelpTabs.has('court'),
          kpisHtml: `
            <span class="v2-pill ${ctx.overDomain > 0 ? 'v2-wax-seal' : 'v2-pill-gold'}">👑 直辖 ${ctx.directDomainUsed}/${ctx.directDomainLimit}${ctx.overDomain > 0 ? ' · 超限!' : ''}</span>
            <span class="v2-pill ${olsonRisk ? 'v2-pill-danger' : 'v2-pill-gold'}">⏳ 任期视界 ${tenureMonths}月</span>
            <span class="${tyrannyBp > 0 ? 'v2-wax-seal' : 'v2-pill v2-pill-good'}">⚖ 暴政 ${fmtBp(tyrannyBp)}</span>
            <span class="v2-pill">👑 世家 ${ctx.houses.length + unlandedNobles.length} · 📜 总督 ${ctx.governors.length}</span>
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

        <div class="sc-studio outer-policy">${renderOuterPolicyHtml(ctx.raw, societyUiState)}</div>
        <!-- Center Visual Choice Deck: Vassal Portraits, Governor Medallions & Delegatable Frontier Planets -->
        <div class="v2-choice-deck">
          ${renderLordParliamentAndPactsHtml(ctx.raw)}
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
                        <div class="v2-between" style="font-size:11px">
                          <span class="v2-muted">主权让渡册封特许金（与上贡比例反向挂钩）</span>
                          <span class="v2-pill v2-pill-good v2-mono" data-enfeoff-charter-preview="${escapeHtml(p.id)}">👑 国库立收 +${fmt(p.enfeoff_charter_fee_to_lord, 0)} 信用</span>
                        </div>
                        <form class="v2-row" data-form-enfeoff="${escapeHtml(p.id)}">
                          <input class="v2-input" name="house_name" value="${escapeHtml(p.name)}氏族" style="flex:1;min-width:110px" required>
                          <input class="v2-input v2-mono" name="due_pct" type="number" min="15" max="60" step="1" value="30" style="width:62px" data-enfeoff-due-input="${escapeHtml(p.id)}" title="上贡(%)">
                          <input class="v2-input v2-mono" name="seed_grant" type="number" min="0" max="10000" step="any" value="0" style="width:72px" title="可选启动赐金">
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
                const nobleRow = noblesById.get(h.id);
                const pips = Array.from({ length: 5 }, (_, idx) => `<span class="v2-dynasty-pip ${idx < gen ? 'is-past' : idx === gen ? 'is-current' : ''}"></span>`).join('');
                return `
                  <div class="v2-house-card ${danger ? 'is-danger' : ''}">
                    <div class="v2-heraldry-header">
                      ${portraitMedallionSvg({
                        id: h.id,
                        houseId: h.id,
                        generation: gen + 1,
                        headName: h.head_name,
                        kind: 'noble',
                        danger,
                        color: h.crest_color || houseCrestColor(h.id),
                        rank: nobleRow?.rank || '',
                        size: 70,
                        instanceId: `court_${h.id}`,
                      })}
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
                        <span class="v2-muted">忠诚度 · 政治影响 <b class="v2-cyan">${fmtBp(h.influence_bp ?? nobleRow?.influence_bp ?? 0)}</b> · 封地 GDP <b class="v2-gold">${fmt(h.fief_gdp, 0)}</b>/月</span>
                        <strong class="v2-mono ${loyPct >= 55 ? 'v2-good' : loyPct >= 35 ? 'v2-warn' : 'v2-danger'}">${loyPct}%</strong>
                      </div>
                      <div class="v2-bar v2-bar-lg"><div class="v2-bar-fill ${loyPct >= 55 ? 'is-good' : loyPct >= 35 ? 'is-warn' : 'is-danger'}" style="width:${loyPct}%"></div></div>
                    </div>
                    ${h.ai_note ? `<div style="font-size:11.5px;color:#e9d5ff;padding:5px 8px;border-radius:6px;background:rgba(168,85,247,0.12)">${escapeHtml(h.ai_note)}</div>` : ''}
                    ${renderFeudalLockBannerHtml(true)}
                    <div class="v2-between" style="padding-top:6px;border-top:1px solid rgba(212,168,79,0.18)">
                      <div class="v2-row">
                        <input type="number" class="v2-input v2-mono" data-appease-gift="${escapeHtml(h.id)}" value="300" min="10" step="any" style="width:74px" title="赐金">
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-action="appease-house" data-house="${escapeHtml(h.id)}">💰 赐金</button>
                        <button type="button" class="v2-btn v2-btn-sm" data-inspect-planet="${escapeHtml(h.planet_id)}">🏛 巡视</button>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-action="revoke-house" data-house="${escapeHtml(h.id)}" title="削藩将引发贵族私军抵抗，须派皇家舰队军事攻克该星系方可收回直辖">⚔ 武装削藩</button>
                    </div>
                  </div>
                `;
              }).join('')}

              ${ctx.governors.map((g) => {
                const pName = ctx.planetsMap.get(g.planet_id)?.name || g.planet_id;
                const gRec = ctx.govPlanetsMap.get(g.planet_id);
                const proven = num(g.proven_illicit, 0);
                const evidencePct = Math.min(100, Math.round((proven / 300) * 100));
                const revealedSkim = g.audited_last_month_skim != null || g.audited_estate_balance != null;
                return `
                  <div class="v2-gov-card">
                    <div class="v2-heraldry-header">
                      ${portraitMedallionSvg({ id: g.id, kind: 'governor', danger: proven >= 150, size: 64, instanceId: `gov_${g.id}` })}
                      <div style="flex:1;min-width:0">
                        <div class="v2-between">
                          <strong class="v2-serif" style="font-size:15.5px;color:#7dd3fc">${escapeHtml(g.name)}</strong>
                          <span class="${proven >= 150 ? 'v2-wax-seal' : 'v2-pill v2-pill-cyan'}">${proven >= 150 ? '⚖ 贪墨铁证' : `能力 ${fmtBp(g.ability_bp)}`}</span>
                        </div>
                        <div class="v2-muted" style="font-size:12px;margin-top:3px">镇守 <b style="color:var(--v2-ink)">${escapeHtml(pName)}</b> · 任期 ${g.appointed_month}–${g.term_end_month}月</div>
                      </div>
                    </div>
                    <div class="v2-bar"><div class="v2-bar-fill ${proven >= 150 ? 'is-danger' : 'is-warn'}" style="width:${evidencePct}%"></div></div>
                    ${renderGovernorRetentionSliderHtml(g.planet_id, gRec, { compact: true })}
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

          ${unlandedNobles.length > 0 ? `
            <div class="v2-choice-section-title">
              <span>🏛 帝国在册世家 · 首领肖像 (${unlandedNobles.length})</span>
            </div>
            <div class="v2-grid-2">
              ${unlandedNobles.map((n) => {
                const inc = num(n.monthly_income, 0);
                return `
                  <div class="v2-house-card">
                    <div class="v2-heraldry-header">
                      ${portraitMedallionSvg({
                        id: n.id,
                        houseId: n.id,
                        generation: num(n.generation, 1),
                        kind: 'noble',
                        color: houseCrestColor(n.id),
                        rank: n.rank,
                        size: 66,
                        instanceId: `court_nob_${n.id}`,
                      })}
                      <div style="flex:1;min-width:0">
                        <div class="v2-between">
                          <strong class="v2-serif" style="font-size:15.5px;color:#f6e3b4">${escapeHtml(n.name)}</strong>
                          <span class="v2-pill v2-pill-gold">${escapeHtml(n.rank || '世家')}</span>
                        </div>
                        <div class="v2-row" style="font-size:12px;margin-top:4px;gap:8px;color:var(--v2-muted)">
                          <span>第 ${num(n.generation, 1)} 代家主</span>
                          <span>· 尚未受封</span>
                        </div>
                      </div>
                      ${heraldicShieldSvg(n, 36)}
                    </div>
                    <div class="v2-between" style="font-size:12px">
                      <span class="v2-muted">净资产 <b class="v2-mono v2-gold">${fmt(n.net_worth, 0)}</b> · 现金 <b class="v2-mono">${fmt(n.cash, 0)}</b> · 政治影响 <b class="v2-mono v2-cyan">${fmtBp(n.influence_bp)}</b></span>
                      <span class="v2-mono ${inc > 0 ? 'v2-good' : inc < 0 ? 'v2-danger' : 'v2-muted'}">${inc > 0 ? '+' : ''}${fmt(inc, 1)}/月</span>
                    </div>
                    <div class="v2-between" style="padding-top:6px;border-top:1px solid rgba(212,168,79,0.18)">
                      <span class="v2-muted" style="font-size:11px">持船厂 ${num(n.shares, 0)} 股 · 属地企业 ${num(n.firm_count, 0)} 家</span>
                      <button type="button" class="v2-btn v2-btn-sm" data-open-noble-roll="${escapeHtml(n.id)}">📜 贵族名册</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          ` : ''}
        </div>

        ${renderLordVoyagerChartersHtml(ctx.raw)}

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
                    ${portraitMedallionSvg({ id: c.id, kind: 'candidate', size: 42, instanceId: `cand_${c.id}` })}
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

  // ==================== TAB 3: IMPERIAL GRAND EXCHEQUER (PURE-CREDIT TAX & CUSTOMS) ====================
  function renderTreasuryTab(ctx) {
    const fiscal = ctx.fiscal || {};
    const tariffs = ctx.tariffsByRes || {};
    const mob = fiscal.mobilization || {};
    const bondIssued = num(fiscal.war_bonds_issued ?? ctx.myPolity?.war_bonds_issued, 0);
    const bondCap = num(fiscal.war_bond_cap ?? ctx.myPolity?.war_bond_cap, 10000);
    const bondPct = bondCap > 0 ? Math.min(100, Math.round((bondIssued / bondCap) * 100)) : 0;
    const empCityTaxBp = num(fiscal.city_consumption_tax_bp, 1000);
    const sectorTaxMap = fiscal.sector_tax_bp || {};

    const secCount = ctx.sectorCatalog.length || 11;
    const commCount = COMMODITY_META.length;
    const commRawCount = COMMODITY_META.filter((c) => c.cat === 'raw').length;
    const commIndCount = COMMODITY_META.filter((c) => c.cat === 'industrial').length;
    const commConCount = COMMODITY_META.filter((c) => c.cat === 'consumer').length;

    const revStreams = [
      { icon: '🧾', name: '工资代扣税', val: num(mob.last_tax, 0), color: '#81d8bf' },
      { icon: '🏙', name: '城市消费税月入', val: num(fiscal.last_city_consumption_tax, 0), color: '#34d399' },
      { icon: '🏭', name: `${secCount}类行业公司税月入`, val: num(fiscal.last_domestic_corp_tax, 0), color: '#edcb83' },
      { icon: '🚀', name: '国家垄断公司税分成', val: num(fiscal.last_player_corp_tax, 0), color: '#38bdf8' },
      { icon: '⚓', name: '跨国海关关税月入', val: num(fiscal.last_monthly_tariff_revenue, 0), color: '#c084fc' },
    ];

    morphHtml(stageEl, sectionsHtml() + `
      <div class="v2-chamber-wrap" data-morph-key="tab-treasury">
        ${renderLordGuidanceStripHtml(ctx)}
        ${imperialChamberStageHtml({
          tabId: 'treasury',
          art: LORD_ART.exchequer,
          kicker: 'GRAND EXCHEQUER · TAXATION & CUSTOMS HOUSE',
          title: '⚖ 皇家财政部与海关总署',
          note: `领主统一掌管帝国信用币财政，在此调节城市消费税、${secCount} 大行业默认税率与 ${commCount} 种商品的跨国关税。星际市场默认封闭，须在「列强外交」探明其他文明并签署互开市场条约后开启跨国贸易。`,
          noteOpen: openHelpTabs.has('treasury'),
          kpisHtml: `
            <span class="v2-pill v2-pill-gold">💰 皇家国库 ${fmt(ctx.treasury, 1)} Cr</span>
            <span class="v2-pill v2-pill-good">月税总入 +${fmt(fiscal.last_monthly_tax_revenue, 1)} Cr</span>
            <span class="v2-pill ${ctx.interstellarMarketOpen ? 'v2-pill-cyan' : 'v2-pill-warn'}">${ctx.interstellarMarketOpen ? `🌐 星际通商已通 (${ctx.openMarketPartners.length}国 · 条约 ${ctx.signedTradePactCount})` : ctx.signedTradePactCount > 0 ? `🚧 航道受阻 (已签 ${ctx.signedTradePactCount} 国条约)` : '🔒 尚未接触其他文明'}</span>
          `,
          bottomHtml: `
            <div class="v2-stage-strip">
              ${revStreams.map((it) => `
                <div class="v2-stage-glass">
                  <div class="v2-between" style="font-size:11.5px;margin-bottom:3px">
                    <span>${it.icon} ${it.name}</span>
                  </div>
                  <strong class="v2-mono" style="font-size:16px;color:${it.color}">${it.val >= 0 ? '+' : ''}${fmt(it.val, 1)} Cr</strong>
                </div>
              `).join('')}
            </div>
          `,
        })}

        <section class="v2-card fiscal-ledger">
          <div><strong>月度收支 · Cr</strong><span>税收 ${fmt(fiscal.last_monthly_tax_revenue,1)} · 账列支出 ${fmt(fiscal.last_monthly_expense,1)}（含临时付款）</span></div>
          <div><strong>经常性月支出估算 · ${fmt(fiscal.recurring_estimate,1)} Cr</strong>
            <span>含舰队维保 ${fmt(fiscal.sla_estimate,1)} · 研发补贴 ${fmt(fiscal.rd_monthly_subsidy,1)} · 补给及行政等</span></div>
          <div><strong>一次性支出 · 工业采购</strong><span>累计 ${mob.procurement_batches} 批 · ${fmt(mob.procurement_spent,1)} Cr</span></div>
        </section>
        <div class="v2-choice-deck">
          <div class="v2-choice-section-title">
            <span>🏙 帝国默认城市消费税 &amp; ${secCount} 大行业公司税率（可在「行星建设」按单星单独覆盖）</span>
            <button type="button" class="v2-btn v2-btn-sm" data-jump-tab="planets">🏛 单星独立税政 →</button>
          </div>

          <div class="v2-card" style="padding:12px 14px">
            <div class="v2-between" style="margin-bottom:10px;flex-wrap:wrap;gap:8px">
              <div class="v2-row" style="gap:8px">
                <strong style="color:#f6e3b4">🏙 帝国默认城市消费税</strong>
                <span class="v2-muted" style="font-size:12px">对居民生活与奢侈消费征收信用币税，过高抑制民心与人口增长</span>
              </div>
              <div class="v2-row" style="gap:5px">
                <button type="button" class="v2-btn v2-btn-sm" ${empCityTaxBp <= 0 ? 'disabled' : ''} data-city-tax="" data-bp="${Math.max(0, empCityTaxBp - 200)}">−2%</button>
                <strong class="v2-mono v2-gold" style="min-width:46px;text-align:center;font-size:15px">${(empCityTaxBp / 100).toFixed(0)}%</strong>
                <button type="button" class="v2-btn v2-btn-sm" ${empCityTaxBp >= 2500 ? 'disabled' : ''} data-city-tax="" data-bp="${Math.min(2500, empCityTaxBp + 200)}">＋2%</button>
              </div>
            </div>

            <div class="v2-grid-4">
              ${ctx.sectorCatalog.map((sc) => {
                const bp = num(sectorTaxMap[sc.sector] ?? sc.default_tax_bp, 1500);
                return `
                  <div class="v2-endow-box">
                    <div class="v2-between" style="margin-bottom:6px">
                      <strong style="font-size:12.5px;color:#f6e3b4">${SECTOR_ICONS[sc.sector] || '🏭'} ${escapeHtml(sc.name)}</strong>
                      <span class="v2-mono v2-gold" style="font-size:14px;font-weight:800">${Math.round(bp / 100)}%</span>
                    </div>
                    <div class="v2-between" style="gap:4px">
                      <button type="button" class="v2-btn v2-btn-sm" style="flex:1" ${bp <= 0 ? 'disabled' : ''} data-sector-tax="${escapeHtml(sc.sector)}" data-planet="" data-bp="${Math.max(0, bp - 500)}">−5% 减税</button>
                      <button type="button" class="v2-btn v2-btn-sm" style="flex:1" ${bp >= 4500 ? 'disabled' : ''} data-sector-tax="${escapeHtml(sc.sector)}" data-planet="" data-bp="${Math.min(4500, bp + 500)}">＋5% 加税</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>

          <!-- Interstellar Market Diplomatic Gate Banner -->
          ${ctx.interstellarMarketOpen ? `
            <div class="v2-card" style="padding:11px 14px;border-color:rgba(56,189,248,0.45)">
              <div class="v2-between" style="flex-wrap:wrap;gap:8px">
                <div class="v2-row" style="gap:8px">
                  <strong style="color:#7dd3fc">🌐 星际市场已开放 · 互开市场条约伙伴：</strong>
                  ${ctx.openMarketPartners.map((pt) => `<span class="v2-pill v2-pill-cyan">🤝 ${escapeHtml(pt.polity_name)}</span>`).join('')}
                </div>
                <button type="button" class="v2-btn v2-btn-sm" data-jump-tab="diplomacy">🌐 管理互开市场条约 →</button>
              </div>
            </div>
          ` : `
            <div class="v2-domain-alert" style="border-color:rgba(245,158,11,0.55);background:linear-gradient(135deg,rgba(120,53,15,0.34),rgba(20,14,28,0.92))">
              <div>
                <strong style="color:#fde68a;font-size:13.5px">🔒 星际市场尚未开启（当前为国内产业闭环自循环）</strong>
                <div class="v2-muted" style="font-size:12px;margin-top:2px">请先在星图探明其他星际文明，并在「列强外交」签署「互开市场条约」后，国内与国家垄断公司方可开展跨国进出口贸易。下方可预先设定各商品关税壁垒。</div>
              </div>
              <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-jump-tab="diplomacy">🌐 前往列强外交 →</button>
            </div>
          `}

          <!-- Fine-Grained Per-Commodity Tariff & Embargo Console (All 14 Goods!) -->
          <div class="v2-choice-section-title" style="flex-wrap:wrap;margin-top:4px">
            <span>⚓ 单商品精细海关关税与禁运（${commCount} 种全产业链商品）</span>
            <div class="v2-seg">
              ${[
                { id: 'all', lbl: `全部 (${commCount})` },
                { id: 'raw', lbl: `原材料 (${commRawCount})` },
                { id: 'industrial', lbl: `工业品 (${commIndCount})` },
                { id: 'consumer', lbl: `民生奢侈 (${commConCount})` },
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
                      <span class="v2-pill ${domNet >= 0 ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono" style="font-size:10px">${domNet >= 0 ? `国内盈余 +${fmt(domNet, 0)}` : `国内紧缺 ${fmt(domNet, 0)}`}</span>
                    </div>
                    <span class="v2-mono" style="font-size:11px">国内 <b class="v2-good">${fmt(pDom, 2)}</b> · ${ctx.interstellarMarketOpen ? `进口到岸 <b class="${landed > pDom ? 'v2-warn' : 'v2-cyan'}">${impEmb ? '禁运' : fmt(landed, 2)}</b>` : '<span class="v2-muted">外贸未开</span>'}</span>
                  </div>
                  <div class="v2-between" style="font-size:11.5px;gap:6px">
                    <div class="v2-row" style="gap:4px">
                      <span class="v2-muted">进口</span>
                      <button type="button" class="v2-btn v2-btn-sm" ${impBp <= -2000 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${Math.max(-2000, impBp - 1000)}" data-exp="${expBp}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">−</button>
                      <strong class="v2-mono ${impBp < 0 ? 'v2-cyan' : impBp >= 2500 ? 'v2-warn' : 'v2-gold'}" style="min-width:42px;text-align:center">${impBp >= 0 ? '+' : ''}${Math.round(impBp / 100)}%</strong>
                      <button type="button" class="v2-btn v2-btn-sm" ${impBp >= 5000 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${Math.min(5000, impBp + 1000)}" data-exp="${expBp}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">＋</button>
                      <button type="button" class="v2-btn v2-btn-sm ${impEmb ? 'v2-btn-danger' : 'v2-btn-ghost'}" data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${expBp}" data-imp-emb="${!impEmb}" data-exp-emb="${expEmb}" title="禁止公司从星际市场进口此商品">${impEmb ? '🚫禁进' : '禁进'}</button>
                    </div>
                    <div class="v2-row" style="gap:4px">
                      <span class="v2-muted">出口</span>
                      <button type="button" class="v2-btn v2-btn-sm" ${expBp <= -1500 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${Math.max(-1500, expBp - 1000)}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">−</button>
                      <strong class="v2-mono ${expBp < 0 ? 'v2-good' : expBp >= 2500 ? 'v2-warn' : 'v2-gold'}" style="min-width:42px;text-align:center">${expBp >= 0 ? '+' : ''}${Math.round(expBp / 100)}%</strong>
                      <button type="button" class="v2-btn v2-btn-sm" ${expBp >= 5000 ? 'disabled' : ''} data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${Math.min(5000, expBp + 1000)}" data-imp-emb="${impEmb}" data-exp-emb="${expEmb}">＋</button>
                      <button type="button" class="v2-btn v2-btn-sm ${expEmb ? 'v2-btn-danger' : 'v2-btn-ghost'}" data-fine-tariff="${c.id}" data-imp="${impBp}" data-exp="${expBp}" data-imp-emb="${impEmb}" data-exp-emb="${!expEmb}" title="禁止此商品流向星际市场">${expEmb ? '🚫禁出' : '禁出'}</button>
                    </div>
                  </div>
                  <div class="v2-row" style="gap:4px;font-size:10.5px;justify-content:flex-end;opacity:0.86">
                    <span class="v2-muted">三档快捷:</span>
                    ${TARIFF_POLICIES.map((tp) => `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:1px 6px;font-size:10px" data-tariff-res="${c.id}" data-tariff-imp="${tp.id}" data-tariff-exp="${tp.id}">${tp.label}</button>`).join('')}
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        </div>

        ${charterTerms(ctx)}
        ${(() => {
          const p = fiscal.policy;
          if (!p?.presets?.length) return '';
          const labels = {peace:'和平', mobilization:'动员', war:'战争'};
          const stageLabels = {calm:'平稳', warning:'骚乱预警', strike:'大罢工', sabotage:'蓄意破坏', rebellion:'武装叛乱'};
          const fields = ['行业利润税（特许船厂另计）','工资税','原料关税','合金关税','民用品关税','零件关税','民船关税','军舰关税'];
          const draft = p.pending || p.active;
          const previews = Array.isArray(p.previews) ? p.previews : [];
          return `<details class="v2-fold" data-fold-key="economic_policy" ${openFoldKeys.has('economic_policy')?'open':''}>
            <summary><strong>国家经济政策 · ${p.applied_month ? labels[p.active.mode] + (p.custom?' · 自定义':'') : '沿用原税制'}</strong>
            ${p.pending?'下月生效 · '+labels[p.pending.mode]:''}</summary>
            <div class="v2-fold-body">
            <div class="v2-row" style="flex-wrap:wrap">
              <strong>战争支持度 ${fmtBp(p.support_bp)}</strong>
              ${p.sentiment ? `<span class="v2-pill">今日 ${p.sentiment.change_bp > 0 ? '+' : ''}${num(p.sentiment.change_bp, 0)} 基点</span>
              <span>当前目标 ${fmtBp(p.sentiment.target_bp)}</span>` : ''}
              <span class="v2-pill ${p.homeland_threatened ? 'v2-pill-danger' : ''}">${p.homeland_threatened ? '本土遇袭/被占' : '本土安全'}</span>
              <span>卫国无息额度 ${fmt(p.defense_limit,2)} Cr（累计已用 ${fmt(p.defense_credit_drawn,2)} Cr / ${num(p.defense_credit_draws,0)} 次）</span>
            </div>
            ${p.defense_credit_reason ? `<div class="v2-muted">卫国授信核验：${escapeHtml(p.defense_credit_reason)}</div>` : ''}
            <div class="v2-muted">支持度影响居民认购战债的意愿、民众对战时负担的容忍度和银行的卫国授信额度。100 基点为 1 个百分点。</div>
            ${previews.length ? `<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:8px;margin:8px 0">
              ${previews.map(pv => `<div class="v2-card" style="padding:8px;font-size:12px">
                <strong>${labels[pv.mode] || escapeHtml(pv.mode)}档预测（下月）</strong>
                <div>国库净收支 ${fmt(pv.projected_treasury_net,1)} Cr（${num(pv.treasury_net_delta,0)>=0?'+':''}${fmt(pv.treasury_net_delta,1)}）</div>
                <div>企业税后利 ${fmt(pv.projected_corp_profit,1)} Cr（${num(pv.corp_profit_delta,0)>=0?'+':''}${fmt(pv.corp_profit_delta,1)}）</div>
                <div>造船料价 ${num(pv.ship_cost_delta_bp,0)>=0?'+':''}${num(pv.ship_cost_delta_bp,0)} bp · 民生物价 ${num(pv.living_price_delta_bp,0)>=0?'+':''}${num(pv.living_price_delta_bp,0)} bp</div>
                <div>最大疲劳变化 ${num(pv.projected_max_fatigue_delta_bp,0)>=0?'+':''}${num(pv.projected_max_fatigue_delta_bp,0)} bp · 治安需求 ${fmt(pv.projected_security_need,1)} Cr</div>
              </div>`).join('')}
            </div>` : ''}
            <form data-economic-policy>
              <div class="v2-row">${p.presets.map(x=>`<button type="button" class="v2-btn v2-btn-sm" data-preview-plan="${escapeHtml(x.mode)}" data-bps="${x.rates.join(',')}">预览${labels[x.mode]}</button>`).join('')}</div>
              <input type="hidden" name="mode" value="${escapeHtml(draft.mode)}">
              <p>拟议方案 · <strong data-mode-label>${labels[draft.mode]}</strong>　100 基点为 1%。选择预览可恢复该档税率。</p>
              <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:8px">
              ${fields.map((label,i)=>`<label>${label}<br><input class="v2-input" name="rates" type="number" min="0" max="${[4500,10000][i]??5000}" required value="${draft.rates[i]}"> 基点</label>`).join('')}
              <label>每月治安预算（Cr）<br><input class="v2-input" name="security" type="number" min="0" step="0.001" required value="${draft.security}"></label></div>
              <label><input name="credit" type="checkbox" ${draft.defense_credit?'checked':''}>允许银行在本土遇袭时补足军购差额，360 天后偿还本金</label>
              <button class="v2-btn v2-btn-primary" type="submit">确认下月执行</button>
            </form>
            ${Object.entries(p.planets||{}).map(([id,x])=>{
              const drivers = Array.isArray(x.top_drivers) ? x.top_drivers.map(([k,v])=>`${escapeHtml(k)}+${num(v,0)}bp`).join('、') : '';
              return `<p>${escapeHtml(ctx.ownedPlanets.find(a=>a.id===id)?.name||id)} · 状态 <strong>${stageLabels[x.stage]||escapeHtml(x.stage||'calm')}</strong> · 疲劳 ${num(x.fatigue_bp,0)}bp · 购买力损失 ${fmtBp(x.purchasing_power_loss_bp)} · 伤亡 ${num(x.last_monthly_casualties,0)}/${num(x.cumulative_casualties,0)} · 生育趋势 ${fmtBp(x.birth_trend_bp ?? 10000)} · 风险 ${num(x.risk_bp,0)}bp · 治安 ${fmt(x.paid,2)}/${fmt(x.need,2)} Cr · 预计恢复 ${num(x.recovery_months_est,0)}月 ${drivers?`（主因：${drivers}）`:''} ${x.last_incident?`· <b>${escapeHtml(x.last_incident)}</b>`:''}</p>`;
            }).join('')}
            </div></details>`;
        })()}
        <details class="v2-fold" data-fold-key="treasury_bonds" ${openFoldKeys.has('treasury_bonds') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>💰 战争债券、垄断公司科研补贴与一次性注资</strong><span class="v2-pill">债券 ${bondPct}% · 科研补贴 ${fmt(fiscal.rd_monthly_subsidy, 0)}/月</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-between" style="flex-wrap:wrap;gap:10px">
              <div class="v2-card" style="flex-basis:100%" data-morph-key="household-finance">
                <div class="v2-row"><strong>商业航运</strong> 可用舱位 ${fmt(mob.freight_free,2)} / ${fmt(mob.freight_capacity,2)} · 总包厂原料预订 ${mob.procurement_batches ?? 0} 批（${fmt(mob.procurement_spent,2)}） · 上游贷款累计 ${fmt(mob.upstream_credit?.issued ?? 0,2)} · 未还本金 ${fmt(mob.upstream_credit?.principal ?? 0,2)} · 逾期本息 ${fmt(mob.upstream_credit?.overdue ?? 0,2)} · 运输公司余额 ${fmt(mob.freight_cash,2)} · 上月运费 ${fmt(mob.freight_revenue,2)} · 累计购船 ${mob.freight_purchased ?? 0}（本公司交付 ${mob.freight_player_purchased ?? 0}）${mob.freight_ordered ? ' · 新船在订' : ''} · 最近返航日 ${mob.freight_return_day ?? '—'}</div>
                <div class="v2-muted">跨星系交易占用往返舱位。航道封锁时自动寻找可通行的替代路线，无路可走则停止交易。</div>
                <form class="v2-row" data-form-payroll style="flex-wrap:wrap">
                  <label>工资税（基点） <input class="v2-input" type="number" min="0" max="10000" step="1" required name="tax_bp" value="${mob.tax_bp ?? 0}" style="width:90px"></label>
                  <label>每月发售上限 <input class="v2-input" type="number" min="0" step="0.001" required name="monthly_offer" value="${mob.monthly_offer ?? 0}" style="width:100px"></label>
                  <button class="v2-btn v2-btn-sm" type="submit">更新代扣与发债计划</button>
                </form>
                <div>月息 ${mob.coupon_bp} 基点 · 期限 ${mob.term} 个月 · 当前可认购 ${fmt(mob.available,2)} Cr</div>
                <div>上月代扣 ${fmt(mob.last_tax,2)} · 自动认购 ${fmt(mob.last_subscription,2)} · 还本付息 ${fmt(mob.debt_service,2)} · 逾期 ${fmt(mob.overdue,2)} Cr</div>
                <div>最近到期月份编号 ${mob.next_due_month ?? '—'} · 本金 ${fmt(mob.next_principal,2)} Cr</div>
                <div class="v2-muted">100 基点为 1%。计划设为零可关闭。居民按物价变化与可动用储蓄认购，逾期时暂停发行。</div>
              </div>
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
              <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-subsidize-corp="500">🏭 资助特许公司 500 Cr</button>
            </div>
          </div>
        </details>

        <details class="v2-fold" data-fold-key="treasury_legacy_tax" ${openFoldKeys.has('treasury_legacy_tax') ? 'open' : ''}>
          <summary>
            <div class="v2-row"><strong>📜 帝国人头税档位与传统分商品消费税开关</strong><span class="v2-pill">人头税 ${escapeHtml(fiscal.poll_tax_tier || 'medium')}</span></div>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body" style="display:flex;flex-direction:column;gap:8px">
            <div class="v2-row" style="gap:6px;flex-wrap:wrap;font-size:11.5px">
              <span class="v2-muted">人头税档位:</span>
              ${POLL_TIERS.map((t) => `<button type="button" class="v2-btn v2-btn-sm ${(fiscal.poll_tax_tier || 'medium') === t.id ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-set-poll-tax="${t.id}">${t.label} (${t.rate} · 民心${t.happy})</button>`).join('')}
            </div>
            <div class="v2-row" style="gap:6px;flex-wrap:wrap;font-size:11.5px">
              <span class="v2-muted">指定商品消费税:</span>
              ${['food', 'energy', 'consumer_goods', 'luxury_goods'].map((g) => {
                const on = Array.isArray(fiscal.consumption_tax_goods) && fiscal.consumption_tax_goods.includes(g);
                return `<button type="button" class="v2-btn v2-btn-sm ${on ? 'v2-btn-amber' : 'v2-btn-ghost'}" data-toggle-cons="${g}" data-enabled="${on ? 'false' : 'true'}">${on ? '✓ 已开征 ' : '开启 '}${escapeHtml(resShort(g))}</button>`;
              }).join('')}
            </div>
          </div>
        </details>
      </div>
    `);
  }

  function renderArmy(ctx) {
    const sortedDraftPlanets = [...ctx.ownedPlanets].sort((a, b) => {
      const colA = parseStage(a.stage).kind === 'operational' ? 0 : 1;
      const colB = parseStage(b.stage).kind === 'operational' ? 0 : 1;
      return colA - colB || num(b.population, 0) - num(a.population, 0);
    });

    morphHtml(stageEl, sectionsHtml() + `
      <div class="v2-chamber-wrap" data-morph-key="army">
        ${imperialChamberStageHtml({
          tabId: 'warroom',
          art: LORD_ART.admiralty,
          kicker: 'IMPERIAL ARMY · MUSTER & LANDING',
          title: '陆军与登陆 · 行星征召',
          note: '新兵经训练后编入预备役，可进一步整编为驻防军团。复员后返回民间。',
          noteOpen: openHelpTabs.has('warroom'),
          bottomHtml: `
            <div class="v2-conscript-strip" style="width:100%">
              ${sortedDraftPlanets.map((p) => {
                const stg = parseStage(p.stage);
                const isOp = stg.kind === 'operational';
                const pGovRec = ctx.govPlanetsMap.get(p.id);
                const pGovInfo = parseGov(pGovRec || p.governance_mode);
                const canDraft = isOp && isPlanetManageable(pGovRec, pGovInfo);
                const pool = ctx.popPoolsMap.get(p.id) || {};
                const res = num(pool.naval_reserve_persons, 0);
                const maxDraft = num(pool.monthly_draft_cap, 10_000);
                return `
                  <div class="v2-stage-glass v2-between ${canDraft ? '' : 'is-building'}">
                    <div class="v2-row" style="gap:9px">
                      ${planetOrbSvg(p.planet_class, p.id, 34)}
                      <div>
                        <strong style="font-size:13px">${escapeHtml(p.name)}</strong>
                        <div class="v2-mono v2-muted" style="font-size:11px">${isOp ? `预备役 <b class="v2-good">${fmtPop(res)}</b> · 练兵 ${fmtPop(pool.training_persons)}` : `🚧 ${escapeHtml(stg.label)}`}</div>
                      </div>
                    </div>
                    <form class="v2-row" data-form-draft="${escapeHtml(p.id)}" data-draft-ready="${canDraft ? '1' : '0'}">
                      <input class="v2-input v2-mono" name="persons" type="number" value="${Math.min(10000, Math.max(1000, maxDraft))}" min="1000" max="${Math.max(1000, maxDraft)}" step="1000" style="width:76px" ${canDraft ? '' : 'disabled'}>
                      <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${canDraft ? '' : 'disabled'}>${!isOp ? '建城中' : canDraft ? '⚔ 征兵' : escapeHtml(delegatedLockLabel(pGovInfo))}</button>
                    </form>
                    <form class="v2-row" data-form-demob="${escapeHtml(p.id)}">
                      <input class="v2-input v2-mono" name="persons" type="number" value="${Math.min(10000, Math.max(1000, res))}" min="1000" step="1000" style="width:76px" ${res <= 0 ? 'disabled' : ''}>
                      <button type="submit" class="v2-btn v2-btn-sm" ${res <= 0 ? 'disabled' : ''}>复员归民 (30日)</button>
                    </form>
                  </div>
                  ${toList(pool.training_queue).map(j => `<div class="v2-work-progress" data-morph-key="${escapeHtml(j.id)}">
                    <div class="v2-between"><strong>${escapeHtml(j.label_zh)} · ${j.persons} 人</strong><span>${j.completed_days}/${j.total_days}天</span></div>
                    <progress max="${j.total_days}" value="${j.completed_days}" aria-label="训练进度"></progress>
                    <div class="v2-between"><small>可退 ${fmt(j.refundable, 3)} Cr</small>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-training="${escapeHtml(j.id)}" data-planet="${escapeHtml(p.id)}">✕ 取消训练</button></div>
                  </div>`).join('')}
                `;
              }).join('')}
            </div>
          `,
        })}
        <!-- 5-Tier Elite Army, 4-Path/5-Crisis Evolution & Vanguard 6-Slot Wargear Studio -->
        ${renderLordVanguardStudioHtml({ ...ctx.raw, my_polity: ctx.myPolity }, ctx.royalFleets, [...ctx.shipsMap.values()], openFoldKeys, ctx.ownedPlanets)}

        <!-- Multi-Branch Ground Warfare & Boarding Corps -->
        ${renderLordGroundWarfareHtml(ctx.raw, ctx.royalFleets, [...ctx.shipsMap.values()], openFoldKeys)}

        <details class="v2-fold" data-fold-key="warroom_pop" ${openFoldKeys.has('warroom_pop') ? 'open' : ''}>
          <summary>👥 人口守恒总账 · 按来源星核对</summary>
          <div class="v2-fold-body">${[...ctx.popPoolsMap.values()].map(pool => `
            <div class="v2-stage-glass">
              <strong>${escapeHtml(ctx.ownedPlanets.find(p => p.id === pool.planet_id)?.name || pool.planet_id)} · ${pool.total_persons} 人</strong>
              <div class="v2-row muster">${[['民口','civilian'],['训练','training'],['预备役','naval_reserve'],['陆军整训','ground_training'],
                ['驻防','ground_garrison'],['在舰','assigned_ship'],['复员','demob']].map(([label, field]) =>
                  `<span>${label} <b>${pool[field + '_persons']}</b></span>`).join('')}</div>
            </div>`).join('')}</div>
        </details>
      </div>
    `);
  }

  function shipCard(sh, selected) {
    const c = sh.cutaway_summary;
    const id = escapeHtml(sh.id);
    const gauge = (label, value, max) => `<span>${label}<progress aria-label="${label}" value="${value}" max="${max}"></progress></span>`;
    return `<button type="button" class="fleet-ship" data-morph-key="fleet-${id}" data-cutaway-ship="${id}"
      aria-pressed="${selected === sh.id}">
      <span class="v2-between">${warshipHullSvg(sh.hull_class, 59)}
        <b class="v2-pill v2-pill-gold">${escapeHtml(HULL_META[sh.hull_class]?.label || sh.hull_class)}</b>
        <span class="v2-muted">效能 ${fmtBp(sh.crew_efficiency_bp)}</span>
      </span>
      <strong>${escapeHtml(sh.name)}</strong>
      <span class="fleet-bars">${gauge('耐久', sh.hp_milli, sh.max_hp_milli)}${gauge('燃料', sh.fuel_ratio_bp, 10000)}${gauge('补给', sh.supply_ratio_bp, 10000)}</span>
      <span class="fleet-pills">
        <span class="v2-pill ${sh.crew_assigned < sh.crew_nominal ? 'v2-pill-warn' : 'v2-pill-good'}">⚙ 工作人员 ${fmtPop(sh.crew_assigned)}/${fmtPop(sh.crew_nominal)}</span>
        ${c?.marine_capacity_total || c?.marine_persons ? `<span class="v2-pill">🪖 搭载 ${fmtPop(c.marine_persons)}/${fmtPop(c.marine_capacity_total)}</span>` : ''}
        ${c?.civilian_capacity_total || c?.civilian_persons ? `<span class="v2-pill">👥 ${fmtPop(c.civilian_persons)}/${fmtPop(c.civilian_capacity_total)}</span>` : ''}
        <b>🔍 剖面与改装</b>
      </span>
    </button>`;
  }

  function renderFleet(ctx) {
    const studio = renderLordShipCutawayTabsHtml(ctx.raw, crewDrafts);
    const selected = selectedLordShipId();
    const listed = new Set(ctx.royalFleets.flatMap(f => f.ship_ids));
    const waiting = [...ctx.shipsMap.values()].filter(sh => !listed.has(sh.id));
    const vg = ctx.raw?.military?.vanguard || {};
    const vgAll = [vg.apex, ...(Array.isArray(vg.warriors) ? vg.warriors : [])].filter(Boolean);
    morphHtml(stageEl, sectionsHtml() + `
      <div class="v2-chamber-wrap" data-morph-key="fleet">
        <div class="v2-stage-glass v2-between" data-morph-key="fleet-strike-summary" style="padding:10px 14px;margin-bottom:10px;flex-wrap:wrap;gap:8px;border:1px solid rgba(250,204,21,0.38)">
          <div>
            <strong class="v2-serif" style="font-size:14.5px;color:#fde68a">⚔ 精锐远征主力编队（建议保持 1～3 支核心特遣舰队）</strong>
            <div class="v2-muted" style="font-size:11px;margin-top:2px">
              新下水战舰同星系自动合流，地方封臣与总督守备舰队自主守土；在「陆军与登陆」里可逐个拖拽战神与星际战士登舰随主力出击。
            </div>
          </div>
          <div class="v2-row" style="gap:6px;flex-wrap:wrap">
            <span class="v2-pill v2-pill-gold v2-mono">主力编队 ${ctx.royalFleets.length} 支</span>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-consolidate-strike-fleets="1">⚜ 一键归拢散舰为 1~3 支主力</button>
          </div>
        </div>
        <div class="v2-choice-deck fleet-overview">
          ${ctx.royalFleets.length === 0 && !waiting.length ? '<div class="v2-empty">尚未编成皇家舰队。前往「军购招标」采购战舰。</div>' : ctx.royalFleets.map((f) => {
            const ships = (f.ship_ids || []).map((sid) => ctx.shipsMap.get(sid)).filter(Boolean);
            const shipIdSet = new Set(f.ship_ids || []);
            const aboardHeroes = vgAll.filter((w) => w.status_kind === 'ship' && shipIdSet.has(w.location_id));
            const needsCrew = ships.some(sh => sh.crew_assigned < sh.crew_nominal);
            const sysName = ctx.systemsMap.get(f.system_id)?.name || f.system_id;
            return `
              <div class="v2-card" style="padding:14px">
                <div class="v2-between" style="margin-bottom:12px;flex-wrap:wrap;gap:8px">
                  <div class="v2-row" style="gap:8px;flex-wrap:wrap">
                    <strong class="v2-serif" style="font-size:16.5px;color:#f6e3b4">⚜ ${escapeHtml(f.name)}</strong>
                    <span class="v2-pill">📍 ${escapeHtml(sysName)}${f.travel_days_left > 0 ? ` → ${f.travel_days_left}日` : ''}</span>
                    <span class="v2-pill">🛡 ${escapeHtml(f.screen_status_zh)}</span>
                    ${aboardHeroes.length ? `<span class="v2-pill v2-pill-gold">👑 随舰英雄：${aboardHeroes.map((h) => escapeHtml(h.honorific_title ? `「${h.honorific_title}」${h.name}` : h.name)).join('、')}</span>` : ''}
                  </div>
                  <div class="v2-row" style="gap:6px">
                      ${needsCrew ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-crew-all-fleet="${escapeHtml(f.id)}">⚡ 一键满编</button>` : ''}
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
                  ${ships.map(sh => shipCard(sh, selected)).join('')}
                </div>
              </div>
            `;
          }).join('')}
          ${waiting.length ? `<div class="v2-fleet-hangar-grid">${waiting.map(sh => shipCard(sh, selected)).join('')}</div>` : ''}
        </div>
        ${studio}
        ${ctx.nobleFleets.length ? `<details class="v2-fold" data-fold-key="noble-fleets">
          <summary>🛡 封臣私军 · 自主统辖（${ctx.nobleFleets.length} 支）</summary>
          <div class="v2-fold-body">${ctx.nobleFleets.map(f => `<div class="v2-between">
            <strong>${escapeHtml(f.name)}</strong><span>${escapeHtml(ctx.systemsMap.get(f.system_id)?.name || f.system_id)} · ${f.ship_count} 艘 · ${escapeHtml(f.screen_status_zh)}</span>
          </div>`).join('')}</div></details>` : ''}
          ${/* --- [p5a-swarm-multicorp] --- */ renderLordVoidSwarmCrisisHtml(ctx.raw, ctx.myFleets)}
          ${/* --- [live-space-battles-theater] --- */ renderLordSpaceBattlesHtml(ctx.raw, openFoldKeys)}
        ${(() => {
          const po = ctx.raw?.military?.peacetime_ops;
          if (!po || num(po.eligible_ship_count) <= 0) return '';
          const presets = Array.isArray(po.presets) ? po.presets : [];
          const pships = Array.isArray(po.ships) ? po.ships : [];
          const modeOpts = [
            ['combat_standby', '⚔ 全装战备待命 (0日转战)'],
            ['port_lease_and_drill', '🏛 停港商用租舱+隔壁军训 (18日)'],
            ['armed_merchant_charter', '🚢 武装商运带员外租 (35日)'],
            ['deep_space_science_and_survey', '🔬 深空巡天与浮动科研母舰 (25日)'],
            ['orbital_mobile_factory', '🏭 轨道移动工厂与边疆基建 (30日)'],
            ['royal_circuit_inspection', '👑 皇家巡狩威慑与反腐 (10日)'],
            ['orbital_mothball', '🧊 轨道封存减负 (75日)'],
          ];
          return `
            <details class="v2-fold" data-fold-key="peace" ${openFoldKeys.has('peace') ? 'open' : ''}>
              <summary>⚓ 和平期平战结合预设 · ${po.eligible_ship_count} 艘可用</summary>
              <div class="v2-fold-body">
            <div class="v2-card" data-morph-key="lord-peacetime-ops" style="border-color:rgba(56,189,248,0.4)">
              <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
                <div>
                  <strong class="v2-serif" style="font-size:15.5px;color:#bae6fd">⚓ 中大型舰和平期平战结合运营 · 一键推荐预设</strong>
                  <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
                    和平期可将中大型/泰坦舰的巨型弹药与物资舱外租娱乐/商贸、带员转租贸易公司或执行边疆基建/科研，兼顾租金冲抵维保、练兵与长期服役可靠性提升；非龙骨局部改装可与在港租舱和军训并行运转。
                  </div>
                </div>
                <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                  <span class="v2-pill v2-pill-cyan v2-mono">在营 ${num(po.active_commercial_count)}/${num(po.eligible_ship_count)} 艘</span>
                  <span class="v2-pill v2-pill-good v2-mono">上月维保冲抵 ${fmt(po.total_last_month_upkeep_offset, 1)} + 净租 ${fmt(po.total_last_month_rent, 1)} Cr</span>
                  <span class="v2-pill v2-pill-gold v2-mono">累计收益 ${fmt(po.total_cumulative_benefit, 1)} Cr</span>
                  ${num(po.rolling_refit_coexisting_count) > 0 ? `<span class="v2-pill v2-pill-good v2-mono">🔧 ${num(po.rolling_refit_coexisting_count)} 艘局部轮改不停租</span>` : ''}
                </div>
              </div>

              <div class="v2-grid-2" style="gap:8px;margin-bottom:10px">
                ${presets.map((pr) => `
                  <div class="v2-stage-glass" data-morph-key="peacetime-preset-${escapeHtml(pr.preset_id)}" style="padding:10px;border:${pr.recommended ? '1px solid rgba(250,204,21,0.75)' : '1px solid var(--v2-border)'}">
                    <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                      <strong style="font-size:13px;color:${pr.recommended ? '#fde047' : '#e2e8f0'}">${pr.recommended ? '★ ' : ''}${escapeHtml(pr.title_zh)}</strong>
                      ${pr.recommended ? '<span class="v2-pill v2-pill-gold" style="font-size:10px">AI 局势推荐</span>' : ''}
                    </div>
                    <div class="v2-muted" style="font-size:11px;margin:5px 0;line-height:1.4">${escapeHtml(pr.reason_zh)}</div>
                    <div class="v2-between v2-mono" style="font-size:11px;gap:6px;flex-wrap:wrap">
                      <span>预估月收益 <b class="v2-good">+${fmt(pr.estimated_monthly_benefit, 1)} Cr</b> · 最长动员 ${num(pr.max_mobilization_days)}d</span>
                      <button type="button" class="v2-btn v2-btn-sm ${pr.recommended ? 'v2-btn-primary' : ''}" data-apply-peacetime-preset="${escapeHtml(pr.preset_id)}">一键应用 (${num(pr.affected_ship_count)}艘)</button>
                    </div>
                  </div>
                `).join('')}
              </div>

              <details class="v2-fold" data-fold-key="lord_peacetime_ships" ${openFoldKeys.has('lord_peacetime_ships') ? 'open' : ''}>
                <summary><span>🚢 单舰和平运营明细与非龙骨局部轮流改装共存态 (${pships.length} 艘中/大型/泰坦主力)</span><span class="v2-fold-chevron"></span></summary>
                <div class="v2-fold-body v2-col" style="gap:6px">
                  ${pships.map((sh) => `
                    <div class="v2-between" data-morph-key="peacetime-ship-${escapeHtml(sh.ship_id)}" style="padding:7px 9px;border-radius:7px;background:rgba(15,23,42,0.55);border:1px solid var(--v2-border);flex-wrap:wrap;gap:8px">
                      <div class="v2-col" style="gap:2px">
                        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
                          <strong>${escapeHtml(sh.ship_name)}</strong>
                          <span class="v2-pill v2-mono" style="font-size:10px">${escapeHtml(sh.yard_scale)}</span>
                          ${sh.rolling_refit_active ? '<span class="v2-pill v2-pill-good" style="font-size:10px">🔧 非龙骨局部轮改中（不停租·不停训）</span>' : ''}
                          ${num(sh.conversion_days_left) > 0 ? `<span class="v2-pill v2-pill-warn v2-mono" style="font-size:10px">改舱中 → ${escapeHtml(sh.converting_to_mode || '')} 余${num(sh.conversion_days_left)}d</span>` : ''}
                        </div>
                        <div class="v2-mono v2-muted" style="font-size:11px">
                          可靠性 <b class="v2-good">${fmtBp(sh.reliability_bp)}</b> · 训练 ${fmtBp(sh.training_bp)} · 动员延迟 ${num(sh.mobilization_days)}d · 累计收益 <b class="v2-gold">${fmt(sh.cumulative_benefit, 1)} Cr</b>
                        </div>
                      </div>
                      <select class="v2-select" data-ship-peacetime-mode="${escapeHtml(sh.ship_id)}" style="font-size:11.5px;min-width:210px">
                        ${modeOpts.map(([k, lbl]) => `<option value="${k}" ${sh.mode === k ? 'selected' : ''}>${lbl}</option>`).join('')}
                      </select>
                    </div>
                  `).join('')}
                </div>
              </details>
            </div>
              </div>
            </details>
          `;
        })()}

        ${(() => {
          const intel = Array.isArray(ctx.raw?.military?.combat_intel) ? ctx.raw.military.combat_intel : [];
          if (intel.length === 0) return '';
          return `
            <div class="v2-card" data-morph-key="lord-combat-intel" style="border-color:rgba(167,139,250,0.45)">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:8px">
                <div>
                  <strong class="v2-serif" style="font-size:15px;color:#ddd6fe">🧬 战场残骸取证与敌军矛/盾克制情报局</strong>
                  <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
                    每次海战自动回收敌舰残骸并分析火力/护甲/近防配比，实时为舰队提供弱点打击加成并驱动国内巨企设计针对性反制改装蓝图。
                  </div>
                </div>
                <span class="v2-pill v2-pill-purple v2-mono">${intel.length} 份敌军档案</span>
              </div>
              <div class="v2-col" style="gap:7px">
                ${intel.map((ci) => `
                  <div class="v2-stage-glass" data-morph-key="intel-${escapeHtml(ci.enemy_polity)}" style="padding:8px 10px">
                    <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                      <div class="v2-row" style="gap:6px">
                        <strong>${ci.is_void_swarm ? '☣' : '🎯'} ${escapeHtml(ci.enemy_name)}</strong>
                        <span class="v2-pill ${ci.is_void_swarm ? 'v2-wax-seal' : 'v2-pill-cyan'} v2-mono">破译度 ${fmtBp(ci.intel_depth_bp)}</span>
                        <span class="v2-mono v2-muted" style="font-size:11px">交战 ${num(ci.battles_analyzed)} 次 · 残骸 ${num(ci.wreckage_samples)} 份</span>
                      </div>
                      <span class="v2-mono" style="font-size:11.5px">
                        我方杀伤倍率：动能 <b>${fmtBp(ci.effective_kinetic_mult_bp)}</b> · 热能 <b class="v2-good">${fmtBp(ci.effective_thermal_mult_bp)}</b> · 导弹 <b>${fmtBp(ci.effective_missile_mult_bp)}</b>
                      </span>
                    </div>
                    <div class="v2-between v2-muted" style="font-size:11px;margin-top:4px;flex-wrap:wrap;gap:6px">
                      <span>敌军武器谱：动能 ${fmtBp(ci.observed_kinetic_bp)} / 热能 ${fmtBp(ci.observed_thermal_bp)} / 导弹 ${fmtBp(ci.observed_missile_bp)}（近防比 ${fmtBp(ci.observed_pd_ratio_bp)}）</span>
                      <strong style="color:#fde68a">推荐反制：${escapeHtml(ci.recommended_counter_zh)}</strong>
                    </div>
                  </div>
                `).join('')}
              </div>
            </div>
          `;
        })()}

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

  function charterTerms(ctx) {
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
    const corpCash = ctx.corpSummary?.cash;
    const corpWagesDue = num(ctx.corpSummary?.wages_payable, 0);
    const corpOverdue = num(ctx.corpSummary?.bank_overdue, 0);
    const corpFloor = num(ctx.corpSummary?.recovery_cash_floor, 0);
    const corpDistress = num(ctx.corpSummary?.distress_months, 0);
    const corpStrained = receivershipActive || corpDistress > 0 || corpWagesDue > 0 || corpOverdue > 0 || (corpCash != null && corpFloor > 0 && num(corpCash) < corpFloor);
    const suggestedRescue = Math.max(300, Math.ceil((corpWagesDue + corpOverdue + Math.max(0, corpFloor - num(corpCash, 0))) / 50) * 50);
    return `<section class="v2-card v2-col">
        <div class="v2-between"><strong>📜 巨企特许宪章</strong>
            ${typeof onOpenOtherRole === 'function' ? '<button type="button" class="v2-btn v2-btn-sm" data-open-other>查看公司视角</button>' : ''}
        </div>
            <div class="v2-stage-strip">
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">企业利润税</div><strong class="v2-mono v2-gold" style="font-size:17px">${fmtBp(ch.corp_tax_bp)}</strong></div>
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">国有利润分成</div><strong class="v2-mono v2-gold" style="font-size:17px">${fmtBp(ch.profit_share_bp)}</strong></div>
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">船坞豁免工位</div><strong class="v2-mono" style="font-size:17px">${fmtBp(ch.reserved_labor_bp)}</strong></div>
              <div class="v2-stage-glass"><div class="v2-muted" style="font-size:10.5px">审计权 / 军售</div><strong style="font-size:13.5px">${ch.audit_right ? '✓ 透视' : '✗ 保密'} · ${ch.arms_export ? '允外售' : '禁私售'}</strong></div>
            </div>
        <div class="v2-dilemma-card" style="border-color:${receivershipActive ? '#ef4444' : corpStrained ? '#f59e0b' : 'rgba(212,175,55,0.28)'}">
          <div class="v2-between">
            <strong style="color:${receivershipActive ? '#fecaca' : corpStrained ? '#fde68a' : '#e2e8f0'}">${receivershipActive ? '🚨 特许巨企破产托管 · 请御前裁决或直接注资复工' : corpStrained ? '⚠ 特许巨企现金吃紧 · 建议皇室纾困注资' : '🏦 皇室特许巨企流动性与纾困'}</strong>
            <span class="v2-pill ${receivershipActive ? 'v2-pill-danger' : corpStrained ? 'v2-pill-warn' : 'v2-pill-good'}">${receivershipActive ? '破产托管中' : corpDistress > 0 ? `欠薪困境 ${corpDistress} 月` : '运营正常'}</span>
          </div>
          <div class="v2-row v2-mono" style="font-size:11.5px;flex-wrap:wrap;gap:8px;margin:6px 0">
            <span>现金：<b>${corpCash != null ? fmt(corpCash, 1) : '未开审计'}</b></span>
            <span>欠薪：<b>${fmt(corpWagesDue, 1)}</b></span>
            <span>逾期贷：<b>${fmt(corpOverdue, 1)}</b></span>
            ${corpFloor > 0 ? `<span>复工安全线：<b>${fmt(corpFloor, 1)}</b></span>` : ''}
          </div>
          <div class="v2-row" style="flex-wrap:wrap;gap:6px;align-items:center">
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-subsidize-corp="${suggestedRescue}">💉 建议纾困 ${suggestedRescue} Cr</button>
            <button type="button" class="v2-btn v2-btn-sm" data-subsidize-corp="300">+300 Cr</button>
            <button type="button" class="v2-btn v2-btn-sm" data-subsidize-corp="600">+600 Cr</button>
            <button type="button" class="v2-btn v2-btn-sm" data-subsidize-corp="1200">+1200 Cr</button>
            <form class="v2-row" data-form-subsidize-corp style="gap:4px">
              <input class="v2-input v2-mono" name="amount" type="number" min="50" step="50" value="${suggestedRescue}" style="width:84px">
              <button type="submit" class="v2-btn v2-btn-sm v2-btn-amber">自定义注资</button>
            </form>
          </div>
          ${receivershipActive ? `
            <div class="v2-grid-3" style="margin-top:8px;padding-top:8px;border-top:1px solid rgba(239,68,68,0.28)">
              <button type="button" class="v2-btn v2-btn-primary" data-receivership="1">① 国库注资 · 分成提高 8 个百分点（上限 45%）</button>
              <button type="button" class="v2-btn v2-btn-amber" data-receivership="2">② 变卖库存 · 暂停优先匹配</button>
              <button type="button" class="v2-btn v2-btn-danger" data-receivership="3">③ 清算库存 · 必要时出售泊位</button>
            </div>
          ` : ''}
        </div>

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
    </section>`;
  }

  function renderProcurement(ctx) {
    const activeTenders = ctx.tenders.filter((t) => t.status === 'open' || t.status === 'corp_quoted');

    morphHtml(stageEl, sectionsHtml() + `
      <div class="v2-chamber-wrap" data-morph-key="tab-charter">
        ${imperialChamberStageHtml({
          tabId: 'charter',
          art: LORD_ART.charter,
          kicker: 'IMPERIAL CHARTER · CROWN × MEGACORP PROCUREMENT',
          title: '📜 皇家军购 · 招标与交付',
          note: '发布定制军购招标后，垄断公司享 72h 优先匹配权，同步提供可成交的地方船厂报价基准。',
          noteOpen: openHelpTabs.has('charter'),
          kpisHtml: `<span class="v2-pill">在标 ${activeTenders.length}</span><span class="v2-pill">合同 ${ctx.procurements.length}</span>`,
        })}
        <details class="v2-fold" data-fold-key="charter_showcase" ${openFoldKeys.has('charter_showcase') ? 'open' : ''}>
          <summary><strong>造船公司展示厅 · ${toList(ctx.fiscal?.demos).length} 款</strong><span class="v2-fold-chevron"></span></summary>
          <div class="v2-fold-body">
            <p class="v2-muted">展示资料供发标参考。技术验证舰只做演示，量产交期与价格以正式合同为准。</p>
            <div class="v2-grid-3">
              ${toList(ctx.fiscal?.demos).map(d => `
                <div class="v2-card" data-morph-key="demo-${escapeHtml(d.blueprint_id)}">
                  <strong>${escapeHtml(d.name)}</strong> · ${escapeHtml(HULL_META[d.hull]?.label || d.hull)}
                  <div>${escapeHtml(d.company)} · ${d.tested ? '已试航' : d.demonstrated ? '技术验证完成' : '设计方案'}</div>
                  <div class="v2-pill">参考价 ${fmt(d.price,3)} Cr · 交期 ${num(d.lead_days)} 日</div>
                  <div>可往返 ${num(d.round_trip_hops)} 跳 · 每跳 ${num(d.days_per_hop)} 日</div>
                  <div>火力 ${fmt(num(d.firepower_milli)/1000,1)} · 装甲 ${fmt(num(d.armor_milli)/1000,1)} · 舰员 ${num(d.crew)}</div>
                  <div>可靠性 ${fmtBp(d.reliability_bp)} · 量产成熟度 ${fmtBp(d.maturity_bp)}</div>
                </div>`).join('')}
            </div>
          </div>
        </details>
        ${renderLordPitchNegotiationHtml(ctx.raw)}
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
              <div class="v2-field" style="width:82px"><label>交期(日)</label><input class="v2-input v2-mono" name="deadline_days" type="number" min="30" max="72000" value="${rfqDraft.deadline_days}"></div>
              <button type="submit" class="v2-btn v2-btn-primary">📣 发布军购招标</button>
            </div>
            <details style="margin-top:9px" data-fold-key="charter_rfq_adv" ${openFoldKeys.has('charter_rfq_adv') ? 'open' : ''}>
              <summary class="v2-muted" style="cursor:pointer;font-size:11.5px">⚙ 展开战术性能指标微调（装甲 / 火力 / Δv / 舰员上限）</summary>
              <div class="v2-form-grid" style="grid-template-columns:repeat(4,minmax(0,1fr));margin-top:8px">
                <div class="v2-field"><label>最低装甲</label><input class="v2-input v2-mono" name="min_armor" type="number" min="0" step="1" value="${rfqDraft.min_armor}"></div>
                <div class="v2-field"><label>最低火力</label><input class="v2-input v2-mono" name="min_firepower" type="number" min="0" step="1" value="${rfqDraft.min_firepower}"></div>
                <div class="v2-field"><label>最低 Δv</label><input class="v2-input v2-mono" name="min_delta_v" type="number" min="500" step="100" value="${rfqDraft.min_delta_v}"></div>
                <div class="v2-field"><label>舰员上限(0不限)</label><input class="v2-input v2-mono" name="max_crew_nominal" type="number" min="0" max="500000" step="1000" value="${rfqDraft.max_crew_nominal}"></div>
              </div>
            </details>
          </div>
        </form>

        ${activeTenders.length > 0 ? `
          <div class="v2-choice-deck">
            <div class="v2-choice-section-title"><span>📋 活跃军购竞标 (${activeTenders.length}) · 授标或征用时一次付清全单，交付时不再付款</span></div>
            <div class="v2-col">
              ${activeTenders.map((t) => {
                const corpPrice = t.corp_quote_unit_price;
                const auditedCost = t.corp_audited_unit_cost;
                const npcName = t.npc_anchor_name || t.npc_anchor?.npc_name || '通用船厂';
                const npcPrice = t.npc_anchor_unit_price ?? t.npc_anchor?.unit_price;
                const hullClass = t.hull_class || t.spec?.hull_class;
                const qty = t.quantity ?? t.spec?.quantity;
                const matchLeft = Math.max(0, num(t.matching_deadline_day) - ctx.day);
                const isForeignQuote = Boolean(t.corp_quote_seller_polity_id && t.corp_quote_seller_polity_id !== ctx.myPolityId);
                const sellerDisplay = t.corp_quote_seller_name
                  ? (isForeignQuote
                    ? `🌐 跨国巨企 · ${escapeHtml(t.corp_quote_seller_name)} (${escapeHtml(t.corp_quote_seller_polity_name || t.corp_quote_seller_polity_id)})`
                    : `🏭 本国特许巨企 · ${escapeHtml(t.corp_quote_seller_name)} · 本地就业及税收`)
                  : '🏭 巨企竞标（本国优先 · 亦支持已建交跨国船厂）';
                return `
                  <div class="v2-card" style="padding:12px 14px">
                    <div class="v2-between" style="margin-bottom:8px">
                      <div class="v2-row">
                        ${warshipHullSvg(hullClass, 50)}
                        <div>
                          <strong class="v2-gold">${escapeHtml(t.title)}</strong>
                          <span class="v2-pill" style="margin-left:6px">${escapeHtml(HULL_META[hullClass]?.label.split(' ')[0] || hullClass)} × ${qty}</span>
                          ${isForeignQuote ? '<span class="v2-pill v2-pill-cyan" style="margin-left:4px">跨国竞标</span>' : ''}
                        </div>
                      </div>
                      <span class="v2-pill ${matchLeft > 0 ? 'v2-pill-warn' : 'v2-pill-good'}">${matchLeft > 0 ? `本国优先窗口剩 ${matchLeft}日` : '可授标'}</span>
                    </div>
                    <div class="v2-grid-2" style="margin-bottom:8px">
                      <div class="v2-stage-glass">
                        <div class="v2-muted" style="font-size:11px">${sellerDisplay}</div>
                        <strong class="v2-mono" style="font-size:15px">${corpPrice != null ? `${fmt(corpPrice, 1)}/艘` : '待报价'}</strong>
                        ${auditedCost != null ? `<div style="font-size:11px;color:#edcb83">🔍 审计成本 ~${fmt(auditedCost, 1)}</div>` : ''}
                      </div>
                      <div class="v2-stage-glass">
                        <div class="v2-muted" style="font-size:11px">⚓ ${escapeHtml(npcName)}</div>
                        <strong class="v2-mono" style="font-size:15px">${t.partner_available ? fmt(npcPrice, 1) + '/艘' : '仅供估价'}</strong>
                      </div>
                    </div>
                    <div class="v2-between">
                      <div class="v2-row">
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-rfq="${escapeHtml(t.id)}">✕ 撤回招标</button>
                        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-award="${escapeHtml(t.id)}" data-to-corp="true" ${corpPrice == null ? 'disabled' : ''}>${isForeignQuote ? '授标跨国巨企并付全款' : '授标本国巨企并付全款'}</button>
                        <button type="button" class="v2-btn v2-btn-sm" data-award="${escapeHtml(t.id)}" data-to-corp="false" ${t.partner_available ? '' : 'disabled'}>授标合作船厂并付全款</button>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-requisition="${escapeHtml(t.id)}">⚔ 征用并付全款</button>
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </div>
        ` : ''}

        ${ctx.procurements.length > 0 ? `
          <details class="v2-fold" data-fold-key="charter_contracts" ${openFoldKeys.has('charter_contracts') ? 'open' : ''}>
            <summary>
              <div class="v2-row"><strong>🚢 军购合同与交付进度</strong><span class="v2-pill">${ctx.procurements.length} 份</span></div>
              <span class="v2-fold-chevron"></span>
            </summary>
            <div class="v2-fold-body">
              ${ctx.procurements.map((c) => {
                const deliv = (c.lots || []).filter((l) => l.status === 'delivered').length;
                const tot = c.lots?.length || 0;
                const canCancel = c.status === 'active' && deliv < tot;
                return `
                  <div class="v2-between" style="font-size:12px;margin-bottom:4px">
                    <span><b>${escapeHtml(HULL_META[c.hull_class]?.label.split(' ')[0] || c.hull_class)} × ${tot}</b> · ${c.seller_is_player_corp ? '特许公司' : 'NPC'}</span>
                    <div class="v2-row" style="gap:6px">
                      <span class="v2-mono">${tot && c.lots.every((l) => l.advance_released && l.progress_released && l.retention_released) ? '已付全款' : '总额'} ${num(c.total_price).toFixed(3)} · 交付 ${deliv}/${tot}</span>
                      ${canCancel ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-cancel-timed-op="cancel_procurement_contract" data-job-id="${escapeHtml(c.id)}">✕ 解除合同</button>` : ''}
                    </div>
                  </div>
                `;
              }).join('')}
            </div>
          </details>
        ` : '<div class="v2-card">军购合同与交付进度 · 暂无在履行合同</div>'}

        ${renderLordRegionalShipyardsHtml(ctx.raw)}
      </div>
    `);
  }

  // ==================== TAB 6: DIPLOMATIC COUNCIL GALLERY (VISUAL-FIRST) ====================
  function renderDiplomacyTab(ctx) {
    const others = toList(ctx.politiesMap).filter(
      (p) => p.id !== ctx.myPolityId && !String(p.id || '').startsWith('wild_') && p.id !== 'void_swarm' && !p.is_wild_faction,
    );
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
          ${/* --- [p5a-swarm-multicorp] --- */ renderLordVoidSwarmCrisisHtml(ctx.raw, ctx.myFleets)}
          ${/* --- [ground-boarding-wild-factions] --- */ renderWildFactionsHtml(ctx.raw, 'lord')}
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
                const war = p.active_war || null;
                const goalLabel = (g) => ({ defeat_invader: '击退入侵', annex: '领土兼并', vassalize: '附庸化' }[g] || g || '击退入侵');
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
                          ${p.vassal_of ? `<span class="v2-pill v2-pill-gold">👑 附庸于 ${escapeHtml(p.vassal_of.overlord)}（${fmtBp(p.vassal_of.tribute_bp)}）</span>` : ''}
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
                        ${war ? `
                          <div class="v2-row" style="margin-top:6px;font-size:11.5px;flex-wrap:wrap">
                            <span class="v2-pill">发起方 ${escapeHtml(war.initiator)}</span>
                            <span class="v2-pill v2-pill-gold">我方目标：${goalLabel(war.my_goal)}</span>
                            <span class="v2-pill">敌方目标：${goalLabel(war.enemy_goal)}</span>
                            <span class="v2-pill">${war.defender_counter_offensive ? '反攻阶段' : (war.defender_homeland_safe ? '本土安全' : '本土受袭')}</span>
                          </div>
                          ${war.switch_block_reason ? `<div class="v2-muted" style="font-size:11px;margin-top:3px">${escapeHtml(war.switch_block_reason)}</div>` : ''}
                        ` : ''}
                      </div>
                    ` : ''}
                    <div class="v2-row" style="padding-top:8px;border-top:1px solid rgba(212,168,79,0.2);flex-wrap:wrap">
                      ${dip.key !== 'war' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-diplomacy="declare_war" data-target="${escapeHtml(p.id)}">⚔ 宣战</button>` : ''}
                      ${dip.key === 'war' ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-diplomacy="offer_peace" data-target="${escapeHtml(p.id)}">🕊 议和</button>` : ''}
                      ${dip.key === 'war' && war?.can_switch_goal ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-war-goal="annex" data-target="${escapeHtml(p.id)}">🚩 改设兼并（一次性）</button><button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-war-goal="vassalize" data-target="${escapeHtml(p.id)}">👑 改设附庸（一次性）</button>` : ''}
                      ${dip.key === 'peace' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-diplomacy="open_market" data-target="${escapeHtml(p.id)}">🤝 互开市场条约</button>` : ''}
                      ${dip.key === 'trade_pact' && !p.defeated ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-diplomacy="close_market" data-target="${escapeHtml(p.id)}">🔒 关闭星际市场</button>` : ''}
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

  function societyActions() {
    return {
      sendCmd, getView: () => getView?.() || lastView, getRoomAuth,
      openCouncil: () => setTab('council', '', 'inner'),
      uiState: societyUiState, rerender: () => renderCurrentTab(true),
    };
  }

  function renderLordTimedOpsBarHtml(rawView) {
    const ops = toList(rawView?.timed_ops);
    if (!ops.length) return '';
    return `
      <details class="v2-fold" data-fold-key="lord_timed_ops_bar" open style="margin-bottom:10px;border:1px solid rgba(56,189,248,0.28);background:rgba(15,23,42,0.55);border-radius:8px;padding:6px 10px">
        <summary style="cursor:pointer;font-size:12px;color:#bae6fd;display:flex;justify-content:space-between;align-items:center">
          <span>⏳ 帝国在途星际工单与派遣（${ops.length} 项 · 均支持进度追踪与撤回退款）</span>
        </summary>
        <div class="v2-col" style="gap:6px;margin-top:8px">
          ${ops.map((op) => {
            const pct = Math.max(0, Math.min(100, Math.round((num(op.completed_days, 0) / Math.max(1, num(op.total_days, 1))) * 100)));
            const refCr = num(op.refundable, 0);
            return `
              <div style="display:flex;align-items:center;gap:8px;padding:5px 8px;border-radius:6px;background:rgba(0,0,0,0.28);border:1px solid rgba(148,163,184,0.18);font-size:11.5px">
                <span style="min-width:165px;font-weight:600;color:#e2e8f0">${escapeHtml(op.label_zh)}</span>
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

  function renderCurrentTab(force = false) {
    if (destroyed) return;
    const view = lastView || getView?.();
    if (!view) {
      destroyMap();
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
    else if (activeTab === 'ideology') morphHtml(stageEl, renderLordTimedOpsBarHtml(ctx.raw) + renderLordIdeologyTabHtml(ctx.raw, societyUiState, societyActions()));
    else if (activeTab === 'council') {
      if (subTabs.council === 'outer') renderCourtTab(ctx);
      else {
        syncCouncilPreview(ctx.raw, societyActions());
        morphHtml(stageEl, renderLordTimedOpsBarHtml(ctx.raw) + sectionsHtml() + renderLordCouncilTabHtml(ctx.raw, societyUiState));
      }
    } else if (activeTab === 'finance') {
      if (subTabs.finance === 'prices') morphHtml(stageEl, renderLordTimedOpsBarHtml(ctx.raw) + sectionsHtml() + renderMarketPricesHtml({
        role: 'lord', markets: ctx.markets, catFilter: pricesCategoryFilter,
      }));
      else renderTreasuryTab(ctx);
    } else if (activeTab === 'warroom') {
      if (subTabs.warroom === 'army') renderArmy(ctx);
      else if (subTabs.warroom === 'procurement') renderProcurement(ctx);
      else renderFleet(ctx);
    }
    else if (activeTab === 'diplomacy') renderDiplomacyTab(ctx);
    tutorialOverlay?.render(view);
  }

  // ==================== EVENT DELEGATION ====================
  dockEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-tab]');
    if (!btn) return;
    setTab(btn.dataset.tab);
  });

  stageEl.addEventListener('keydown', ev => {
    if (ev.target.matches('[data-studio] [data-deck-cell]') && ['Enter', ' '].includes(ev.key)) {
      ev.preventDefault();
      ev.target.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    }
  });
  stageEl.addEventListener('focusout', () => {
    if (pendingRender && !isUserEditing()) {
      setTimeout(() => {
        if (pendingRender && !isUserEditing()) renderCurrentTab(true);
      }, 60);
    }
  });

  stageEl.addEventListener('input', (ev) => {
    if (ev.target.matches('[data-soc-field]')) {
      handleLordSocietyInput(ev.target, societyActions());
      return;
    }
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
      const capPct = 100 - rPct;
      const minE = num(t.dataset.minEff, 4500);
      const maxE = num(t.dataset.maxEff, 8600);
      const estPct = Math.round((minE + ((maxE - minE) * bp) / 6500) / 100);
      const prevEl = stageEl.querySelector(`[data-settle-ret-preview="${CSS.escape(sysId)}"]`);
      if (prevEl) {
        prevEl.innerHTML = `留存 <b class="v2-cyan">${rPct}%</b> / 上缴首都 <b class="v2-gold">${capPct}%</b> · 预估税效 <b class="v2-good">${estPct}%</b>`;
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
      const remitPct = 100 - rPct;
      stageEl.querySelectorAll(`[data-gov-ret-pct="${CSS.escape(pid)}"], [data-gov-ret-pct2="${CSS.escape(pid)}"]`).forEach((el) => {
        el.textContent = `${rPct}%`;
      });
      stageEl.querySelectorAll(`[data-gov-remit-pct="${CSS.escape(pid)}"], [data-gov-remit-pct2="${CSS.escape(pid)}"]`).forEach((el) => {
        el.textContent = `${remitPct}%`;
      });
      return;
    }

    if (t.matches('[data-crew-slider]')) {
      const sid = t.dataset.crewSlider;
      const v = Math.round(num(t.value, 0));
      const nom = Math.max(1, num(t.dataset.nom, 40));
      crewDrafts.set(sid, v);
      const valEl = stageEl.querySelector(`[data-crew-val="${CSS.escape(sid)}"]`);
      if (valEl) valEl.textContent = `${v}/${nom}`;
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
    } else if (t.matches('[data-fleet-doctrine]')) {
      sendCmd?.({
        type: 'set_fleet_doctrine',
        fleet_id: t.dataset.fleetDoctrine,
        doctrine: t.value,
        retreat_threshold_bp: num(t.dataset.retreat, 3500),
      });
    } else if (t.matches('[data-ship-peacetime-mode]')) {
      sendCmd?.({
        type: 'set_ship_peacetime_mode',
        ship_id: t.dataset.shipPeacetimeMode,
        mode: t.value,
        target_planet_id: null,
      });
    } else if (handleShipCutawayUiChange(t, getRoomAuth, () => renderCurrentTab(true))) {
      return;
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
    // --- [vanguard-elite-wargear] handles SVG hardpoint <g>, hero card <div>, and buttons ---
    if (handleVanguardUiClick(ev.target, stageEl, sendCmd, () => renderCurrentTab(true), getRoomAuth)) {
      return;
    }
    const btn = ev.target.closest('button, [data-studio] [data-deck-cell]');
    if (btn?.dataset.lordSubtab) return setTab(activeTab, '', btn.dataset.lordSubtab);
    if (btn?.dataset.crewPreset) {
      const slider = stageEl.querySelector('[data-crew-slider]');
      slider.value = btn.dataset.crewPreset;
      slider.dispatchEvent(new Event('input', { bubbles: true }));
      return;
    }
    if (btn?.dataset.peaceShip) {
      const select = stageEl.querySelector(`[data-ship-peacetime-mode="${CSS.escape(btn.dataset.peaceShip)}"]`);
      for (let el = select; el; el = el.parentElement) if (el.tagName === 'DETAILS') el.open = true;
      select?.focus();
      return;
    }
    const card = ev.target.closest('[data-open-map-planet]');
    const interactive = ev.target.closest('button, input, select, textarea, label, [data-stop-planet-open]');
    if (card && (!interactive || (btn && btn.hasAttribute('data-map-planet-action')))) {
      return openMapPlanet(card.dataset.openMapPlanet);
    }
    if (!btn) return;

    if (btn.dataset.applyPeacetimePreset) {
      sendCmd?.({
        type: 'apply_fleet_peacetime_preset',
        preset_id: btn.dataset.applyPeacetimePreset,
      });
      return;
    }
    if (handleGroundWildUiClick(btn, stageEl, sendCmd)) return;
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
    if (btn.dataset.selectPlanet) {
      selectedPlanetId = btn.dataset.selectPlanet;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.inspectPlanet) return inspectPlanet(btn.dataset.inspectPlanet);
    if (btn.dataset.jumpEnfeoff) {
      selectedPlanetId = btn.dataset.jumpEnfeoff;
      openGovFormPlanet.add(btn.dataset.jumpEnfeoff);
      if (activeTab === 'map') destroyMap();
      activeTab = 'planets';
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.pricesCat) {
      pricesCategoryFilter = btn.dataset.pricesCat;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.pricesGoto) {
      if (btn.dataset.pricesCatJump) tariffCategoryFilter = btn.dataset.pricesCatJump;
      setTab(btn.dataset.pricesGoto);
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
    if (btn.dataset.cancelTimedOp) {
      const cmd = btn.dataset.cancelTimedOp;
      const jobId = btn.dataset.jobId || '';
      const targetId = btn.dataset.targetId || '';
      if (cmd === 'cancel_system_claim') return sendCmd?.({ type: cmd, system_id: targetId });
      if (cmd === 'cancel_colonization') return sendCmd?.({ type: cmd, planet_id: targetId });
      if (cmd === 'cancel_imperial_dispatch') return sendCmd?.({ type: cmd, dispatch_id: jobId });
      if (cmd === 'cancel_institution_rollout') return sendCmd?.({ type: cmd, runtime_id: jobId });
      if (cmd === 'cancel_procurement_contract') return sendCmd?.({ type: cmd, contract_id: jobId });
      return sendCmd?.({ type: cmd, job_id: jobId });
    }
    if (btn.dataset.cancelTraining) return sendCmd?.({ type: 'cancel_ground_training', planet_id: btn.dataset.planet, job_id: btn.dataset.cancelTraining });
    if (btn.dataset.cancelRfq) return sendCmd?.({ type: 'cancel_rfq', contract_id: btn.dataset.cancelRfq });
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
    if (btn.dataset.lordDismissGuide !== undefined) {
      hideLordGuide = true;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.firmHealthFilter) {
      firmHealthFilter = btn.dataset.firmHealthFilter;
      renderCurrentTab(true);
      return;
    }
    if (btn.dataset.jumpTab) {
      if (btn.dataset.jumpSocietySubtab) societyUiState.subTab = btn.dataset.jumpSocietySubtab;
      if (btn.dataset.jumpSocietyPage && societyUiState.engineering) {
        societyUiState.engineering.page = btn.dataset.jumpSocietyPage;
      }
      return setTab(btn.dataset.jumpTab, '', btn.dataset.jumpSection || '');
    }
    if (btn.dataset.pickRfqHull) {
      const h = btn.dataset.pickRfqHull;
      const presets = {
        corvette: { title: '帝国边疆巡弋护卫舰招标', cap: 2800, arm: 35, fire: 28, crew: 2000, days: 300 },
        destroyer: { title: '皇家护屏驱逐舰招标', cap: 4600, arm: 60, fire: 52, crew: 10000, days: 1800 },
        cruiser: { title: '帝国主力巡洋舰招标', cap: 9200, arm: 110, fire: 95, crew: 18000, days: 2400 },
        battleship: { title: '星区旗舰战列舰招标', cap: 18500, arm: 210, fire: 185, crew: 50000, days: 7200 },
      };
      const pr = presets[h] || presets.corvette;
      rfqDraft.hull_class = h;
      rfqDraft.title = pr.title;
      rfqDraft.price_cap_per_ship = pr.cap;
      rfqDraft.min_armor = pr.arm;
      rfqDraft.min_firepower = pr.fire;
      rfqDraft.max_crew_nominal = pr.crew;
      rfqDraft.deadline_days = pr.days;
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
    if (btn.dataset.chipMode) {
      const clicked = btn.dataset.chipMode;
      mapChipMode = mapChipMode === clicked ? 'none' : clicked;
      stageEl.querySelectorAll('[data-chip-mode]').forEach((b) =>
        b.classList.toggle('is-active', b.dataset.chipMode === mapChipMode),
      );
      mapCtrl?.setChipMode(mapChipMode);
      if (lastView) renderMapLegend(normalizeLordView(lastView));
      return;
    }
    if (btn.dataset.mapAction === 'zoom-in') { mapCtrl?.zoomBy(1.25); return; }
    if (btn.dataset.mapAction === 'zoom-out') { mapCtrl?.zoomBy(0.8); return; }
    if (btn.dataset.mapAction === 'fit') { mapCtrl?.fitToScreen(); return; }

    if (btn.dataset.openOther !== undefined) { onOpenOtherRole?.(); return; }
    if (btn.dataset.openNobleRoll !== undefined) { onOpenNobleRoll?.(btn.dataset.openNobleRoll || null); return; }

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
    if (btn.dataset.diplomacy) {
      sendCmd?.({ type: 'set_diplomacy', target_polity: btn.dataset.target, action: btn.dataset.diplomacy });
      return;
    }
    if (btn.dataset.warGoal) {
      sendCmd?.({ type: 'set_war_goal', target_polity: btn.dataset.target, goal: btn.dataset.warGoal });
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
    if (handleShipCutawayUiClick(btn, stageEl, sendCmd, () => renderCurrentTab(true), getRoomAuth)) {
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
    // --- [p4b-regional-yards] ---
    if (handleRegionalShipyardsUiClick(btn, stageEl, sendCmd)) {
      return;
    }
    if (btn.dataset.quickSelectSys) {
      selectedSystemId = btn.dataset.quickSelectSys;
      if (lastView) {
        mapCtrl?.setSelected(selectedSystemId);
        renderMapDrawer(normalizeLordView(lastView));
      }
      return;
    }
    // --- [p4c-rebellion-parliament] ---
    if (handleParliamentRebellionUiClick(btn, stageEl, sendCmd)) {
      return;
    }
    // --- [lord-social-science] ---
    if (handleLordSocietyUiClick(btn, stageEl, societyActions())) return;
    // --- [p5a-swarm-multicorp] ---
    if (handleVoidSwarmUiClick(btn, stageEl, sendCmd, (sysId) => {
      selectedSystemId = sysId;
      if (activeTab !== 'map') {
        activeTab = 'map';
        renderCurrentTab(true);
      } else if (lastView) {
        mapCtrl?.setSelected(sysId);
        renderMapDrawer(normalizeLordView(lastView));
      }
    })) {
      return;
    }
  });

  stageEl.addEventListener('click', ev => {
    const btn = ev.target.closest('[data-preview-plan]');
    if (!btn) return;
    const form = btn.form;
    form.elements.namedItem('mode').value = btn.dataset.previewPlan;
    form.querySelector('[data-mode-label]').textContent = btn.textContent.slice(2);
    const values = btn.dataset.bps.split(',');
    form.querySelectorAll('[name="rates"]').forEach((input,i) => {input.value = values[i];});
  });

  stageEl.addEventListener('change', (ev) => {
    if (handleVanguardUiChange(ev.target, () => renderCurrentTab(true), getRoomAuth)) return;
  });
  bindVanguardDragAndDrop(stageEl, sendCmd);

  stageEl.addEventListener('submit', (ev) => {
    ev.preventDefault();
    const form = ev.target;
    // --- [vanguard-elite-wargear] ---
    if (handleVanguardUiSubmit(form, ev.submitter, sendCmd)) {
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
    if (btn.dataset.quickSelectSys) {
      selectedSystemId = btn.dataset.quickSelectSys;
      if (lastView) {
        mapCtrl?.setSelected(selectedSystemId);
        renderMapDrawer(normalizeLordView(lastView));
      }
      return;
    }
    // --- [p4c-rebellion-parliament] ---
    if (handleParliamentRebellionUiSubmit(form, sendCmd)) {
      return;
    }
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
    if (form.matches('[data-economic-policy]')) {
      sendCmd?.({type:'set_economic_policy', mode:fd.get('mode'), rates:fd.getAll('rates').map(Number),
        security:Number(fd.get('security')), defense_credit:fd.has('credit')});
      return;
    }
    if (form.matches('[data-form-payroll]')) {
      sendCmd?.({ type: 'set_payroll_plan', tax_bp: Number(fd.get('tax_bp')), monthly_offer: Number(fd.get('monthly_offer')) });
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
      rfqDraft.max_crew_nominal = Math.max(0, Math.round(num(fd.get('max_crew_nominal'), 2000)));
      rfqDraft.price_cap_per_ship = Math.max(200, num(fd.get('price_cap_per_ship'), 2500));
      rfqDraft.deadline_days = Math.max(30, Math.round(num(fd.get('deadline_days'), 300)));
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
    setTab,
    getActiveTab() {
      return activeTab;
    },
    destroy() {
      destroyed = true;
      societyUiState.destroyed = true;
      tutorialOverlay?.destroy();
      destroyMap();
      rootEl.innerHTML = '';
    },
  };
}
