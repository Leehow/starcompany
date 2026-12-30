/**
 * StarCompany V2 · Planet View Pure Data Model & Opt-In Capital District Demo
 * ---------------------------------------------------------------------------
 * 100% pure ESM (ZERO DOM / window dependencies so Node.js unit tests can import directly).
 *
 * Architecture Invariants:
 *  - Read-only projection adapter over Rust `SeatView` (`crates/sc-core/src/v2/projection.rs`
 *    & `nobility.rs`). Never mutates view data or sends commands.
 *  - Whole-planet governance (`view.governance.planets[]`) is kept strictly separate from
 *    capital district ownership.
 *  - Noble rows (`view.fiscal.exchange.nobles[]`) are matched strictly by `id` (NEVER by
 *    nullable `planet` display name).
 *  - `monthly_income` is displayed verbatim from backend; `tribute` is an expenditure and is
 *    NEVER double-subtracted. Family income is strictly labeled `全家族月收入`.
 *  - Capital District Demo is strictly opt-in (`demoMode: true`), local-only, uses fixed
 *    Fibonacci-sphere Voronoi seeds (never guessed from wealth ratios), and NEVER fabricates
 *    a noble house for neutral (`smallholder` / `unassigned`) districts.
 */

import { hashSeed, seededPrng, generateHouseHeraldry, houseCrestColor, houseCrestSvg } from './planet_heraldry.js';

export { hashSeed, seededPrng, generateHouseHeraldry, houseCrestColor, houseCrestSvg };

export const PLANET_CLASS_ZH = Object.freeze({
  continental: '大陆宜居星',
  ocean: '海洋宜居星',
  savanna: '稀树草原星',
  arid: '干旱沙原星',
  desert: '荒漠沙海星',
  tundra: '寒带冻土星',
  arctic: '极地冰原星',
  alpine: '高山岩地星',
  tropical: '热带雨林星',
  gaia: '盖亚圣境星',
  barren: '贫瘠岩矿星',
  molten: '熔岩火山星',
  frozen: '冰封气壳星',
  toxic: '毒雾行星',
  gas_giant: '气态巨行星',
  asteroid: '小行星矿带',
});

export const LANDFORM_ZH = Object.freeze({
  pangaea: '超大陆板块',
  twin_continents: '双洲大陆',
  continents: '多洲大陆',
  archipelago: '岛链群岛',
  inland_sea: '内陆海盆',
  rift_canyons: '大裂谷高地',
  ice_shell: '冰壳冰原',
  magma_crust: '熔岩地壳',
  gas_bands: '气态云带',
  cratered_rock: '陨坑岩壳',
});

export const CLIMATE_ZH = Object.freeze({
  temperate_humid: '温带湿润',
  tropical_lush: '热带雨林',
  oceanic_mild: '海洋温和',
  savanna_warm: '暖干稀树',
  arid_steppe: '干旱戈壁',
  scorching_desert: '酷热沙海',
  boreal_cold: '亚寒带冷湿',
  polar_frigid: '极地冰封',
  volcanic_torrid: '火山灼热',
  toxic_haze: '毒雾窒息',
  barren_vacuum: '真空贫瘠',
  gas_storm: '气态风暴',
});

export const TERRAIN_ZH = Object.freeze({
  deep_ocean: '深海洋盆',
  coastal_shelf: '浅海港湾',
  fertile_plains: '冲积平原',
  temperate_forest: '温带林地',
  rainforest: '热带雨林',
  savanna_grass: '稀树草原',
  arid_desert: '荒漠沙海',
  highland_mesa: '高原台地',
  alpine_mountains: '褶皱山脉',
  frozen_tundra: '极地冻土',
  glacial_ice: '冰盖冰川',
  volcanic_rift: '火山裂谷',
  barren_crater: '陨坑岩地',
  gas_vortex: '气态涡旋',
});

const surfaceLabel = (catalog, id) => Object.hasOwn(catalog, id) ? catalog[id] : String(id || '—');
export const landformLabel = id => surfaceLabel(LANDFORM_ZH, id);
export const climateLabel = id => surfaceLabel(CLIMATE_ZH, id);
export const terrainLabel = id => surfaceLabel(TERRAIN_ZH, id);

export const GOV_MODE_ZH = Object.freeze({
  direct_rule: '中央直辖',
  feudal_fief: '世袭贵族',
  appointed_gov: '流官总督',
  vacancy: '官缺看守',
  revolt: '封臣叛乱',
  none: '未设治理',
});

export function planetClassLabel(cls) {
  return PLANET_CLASS_ZH[cls] || String(cls || '类地行星');
}

export function govModeLabel(mode) {
  return GOV_MODE_ZH[mode] || String(mode || '未设治理');
}

export function biomeGroupForClass(cls) {
  const key = String(cls || '').trim().toLowerCase();
  if (key === 'continental' || key === 'tropical' || key === 'gaia') return 'continental';
  if (key === 'ocean') return 'ocean';
  if (key === 'arid' || key === 'desert' || key === 'savanna') return 'arid';
  return 'default';
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function numOrNull(v) {
  if (v == null || v === '') return null;
  const n = Number(v);
  return Number.isFinite(n) ? (Object.is(n, -0) ? 0 : n) : null;
}

export function parseStage(stage) {
  if (!stage) return { kind: 'unexplored', label: '未勘探', monthsLeft: 0 };
  if (typeof stage === 'string') {
    const labels = {
      unexplored: '未勘探',
      claimed: '已宣称 · 待殖民',
      operational: '已建城运作',
    };
    return { kind: stage, label: labels[stage] || stage, monthsLeft: 0 };
  }
  if (typeof stage === 'object' && stage.colony) {
    const ml = num(stage.colony.months_left, 0);
    return { kind: 'colony', label: `殖民建设中 (剩 ${ml} 月)`, monthsLeft: ml };
  }
  return { kind: 'unknown', label: JSON.stringify(stage), monthsLeft: 0 };
}

const MONEY_FMT = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 3 });
const INT_FMT = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });

/** Match noble_roll.js money formatting (`zh-CN`, up to 3 decimals, `'—'` on null/undefined). */
export function fmtMoney(x) {
  const n = numOrNull(x);
  if (n == null) return '—';
  return MONEY_FMT.format(n);
}

/**
 * Format working-age population in persons (`1 POP = 1,000,000 = 100万` working-age residents):
 * >= 1亿 -> `X.XX亿`, >= 1万 -> `X.X万`, >= 1k -> `Xk`, else integer string.
 */
export function fmtPopPersons(popUnits) {
  const persons = num(popUnits, 0) * 1_000_000;
  const a = Math.abs(persons);
  if (a >= 100_000_000) return `${(persons / 100_000_000).toFixed(2)}亿`;
  if (a >= 10_000) return `${Number((persons / 10_000).toFixed(1))}万`;
  if (a >= 1_000) return `${Number((persons / 1_000).toFixed(1))}k`;
  return persons.toFixed(0);
}

/** Format raw POP units as comma-grouped integer + ` POP`. */
export function fmtPopUnits(popUnits) {
  const units = Math.round(num(popUnits, 0));
  return `${INT_FMT.format(Object.is(units, -0) ? 0 : units)} POP`;
}

/** Format basis points (10000 bp = 100.0%). Returns `'—'` if null/undefined/NaN. */
export function fmtBp(bp) {
  const n = numOrNull(bp);
  if (n == null) return '—';
  return `${(n / 100).toFixed(1)}%`;
}

export function fmtTempDeciC(deciC) {
  const n = numOrNull(deciC);
  return n == null ? '—' : `${(n / 10).toFixed(1)}°C`;
}

export function fmtYieldDeltaBp(bp) {
  const n = numOrNull(bp);
  if (n == null) return '—';
  if (n === 10000) return '标准';
  const diff = Math.abs(n - 10000);
  // Round in whole bp and keep tiny differences visible instead of displaying ±0.0%.
  const percent = diff < 5 ? (diff / 100).toFixed(2) : (Math.round(diff / 10) / 10).toFixed(1);
  return `${n > 10000 ? '+' : '−'}${percent}%`;
}

function coverageLabel(bp) {
  const n = numOrNull(bp);
  return n == null ? '—' : `${Math.round(n / 100)}%`;
}

function summarizeSurface(surface) {
  if (!surface) return null;
  const counts = new Map();
  for (const region of Array.isArray(surface.regions) ? surface.regions : []) {
    const terrain = region?.terrain;
    if (terrain) counts.set(terrain, (counts.get(terrain) ?? 0) + 1);
  }
  // Stable sort keeps Rust region order for ties. Yields come directly from the profile.
  const dominantTerrains = [...counts].sort((a, b) => b[1] - a[1]).slice(0, 3)
    .map(([terrain, count]) => ({ terrain, label: terrainLabel(terrain), count }));
  return {
    landform: surface.landform,
    landformLabel: landformLabel(surface.landform),
    climate: surface.climate,
    climateLabel: climateLabel(surface.climate),
    tempFormatted: fmtTempDeciC(surface.mean_temp_deci_c),
    seaLevelLabel: coverageLabel(surface.sea_level_bp),
    cloudCoverLabel: coverageLabel(surface.cloud_cover_bp),
    iceCapLabel: coverageLabel(surface.ice_cap_bp),
    plateCount: numOrNull(surface.plate_count),
    hasRing: surface.has_ring === true,
    agriYieldBp: numOrNull(surface.agri_yield_bp),
    mineralYieldBp: numOrNull(surface.mineral_yield_bp),
    energyYieldBp: numOrNull(surface.energy_yield_bp),
    habitabilityBp: numOrNull(surface.habitability_bp),
    agriDeltaLabel: fmtYieldDeltaBp(surface.agri_yield_bp),
    mineralDeltaLabel: fmtYieldDeltaBp(surface.mineral_yield_bp),
    energyDeltaLabel: fmtYieldDeltaBp(surface.energy_yield_bp),
    dominantTerrains,
  };
}

export const DEMO_SCENARIOS = Object.freeze([
  Object.freeze({
    id: 'baseline',
    label: '格局一 · 诸阀鼎立',
    summary: '在册世家分据首都核心片区，辅以小业主市镇与未归属林带。',
  }),
  Object.freeze({
    id: 'shrink_smallholder',
    label: '格局二 · 家族缩减与小业主接替',
    summary: '首阀大幅缩减片区，自由小业主接替扩张（小业主占比动态变化）。',
  }),
  Object.freeze({
    id: 'new_house',
    label: '格局三 · 新家族登场',
    summary: '新晋家族入局首都圈，重塑既有家族与小业主片区格局。',
  }),
]);

// Neutral district visual tokens (strictly distinct from noble house colors)
const SMALLHOLDER_STYLE = Object.freeze({
  kind: 'smallholder',
  displayOwner: '小业主区域',
  color: '#7c8b95',
  pattern: 'hatch',
});

const UNASSIGNED_STYLE = Object.freeze({
  kind: 'unassigned',
  displayOwner: '未归属区域',
  color: '#4e5c66',
  pattern: 'dots',
});

// 12 fixed deterministic Fibonacci-sphere capital district slots.
// Coordinates are purely geometric (NEVER derived from house wealth or income ratios).
const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));
const DISTRICT_NAMES = Object.freeze([
  '皇城枢机区',
  '苍穹港湾区',
  '长河工坊区',
  '紫垣贵族区',
  '银帆商贸带',
  '南岭农庄带',
  '青岚矿冶原',
  '自由小业主市镇',
  '星港临空区',
  '东岸民居坊',
  '西麓垦殖带',
  '北纬未归属林带',
]);

const CAPITAL_DISTRICT_SLOTS = Object.freeze(
  DISTRICT_NAMES.map((name, i) => {
    const n = DISTRICT_NAMES.length;
    const y = 1 - ((i + 0.5) / n) * 2;
    const seedLat = Math.asin(Math.max(-1, Math.min(1, y)));
    const seedLon = ((i * GOLDEN_ANGLE + Math.PI) % (2 * Math.PI)) - Math.PI;
    return Object.freeze({
      index: i,
      id: `cap_d${String(i + 1).padStart(2, '0')}`,
      name,
      seedLat,
      seedLon,
    });
  }),
);

// Contiguous spherical slot assignments per demo scenario:
// - baseline:           n0 = 5 [0,2,3,5,8], n1 = 4 [1,4,6,9], smallholder = 2 [7,10], unassigned = 1 [11]
// - shrink_smallholder: n0 = 2 [0,3],       n1 = 4 [1,4,6,9], smallholder = 5 [2,5,7,8,10], unassigned = 1 [11]
// - new_house:          n0 = 3 [0,2,5],     n1 = 2 [1,4],     rising = 3 [3,6,8], smallholder = 3 [7,9,10], unassigned = 1 [11]
const SCENARIO_ASSIGNMENTS = Object.freeze({
  baseline: Object.freeze([
    'n0', 'n1', 'n0', 'n0', 'n1', 'n0',
    'n1', 'smallholder', 'n0', 'n1', 'smallholder', 'unassigned',
  ]),
  shrink_smallholder: Object.freeze([
    'n0', 'n1', 'smallholder', 'n0', 'n1', 'smallholder',
    'n1', 'smallholder', 'smallholder', 'n1', 'smallholder', 'unassigned',
  ]),
  new_house: Object.freeze([
    'n0', 'n1', 'n0', 'rising', 'n1', 'n0',
    'rising', 'smallholder', 'rising', 'smallholder', 'smallholder', 'unassigned',
  ]),
});

// Explicit local demo sample noble records (used ONLY when real `context.nobles` has <3 / <2 / 0 entries).
const DEMO_SAMPLE_HOUSES = Object.freeze({
  demo_house_rising: Object.freeze({
    id: 'demo_house_rising',
    name: '星澜新贵家族',
    rank: '新晋男爵',
    generation: 1,
    planet: null,
    net_worth: 3420,
    cash: 1180,
    monthly_income: 164,
    urban: 82,
    farm: 26,
    tribute: 18,
    dividend: 24,
    royalty: 12,
    business: 28,
    parcel_income: 10,
    firm_count: 2,
    land_value: 2240,
    shares: 120,
    history: [92, 118, 141, 164],
    detail: '本地分区演示样例家族（非真实存档在册贵族，不会写回存档）。',
  }),
  demo_house_alpha: Object.freeze({
    id: 'demo_house_alpha',
    name: '金狮示范家族',
    rank: '帝国伯爵',
    generation: 2,
    planet: null,
    net_worth: 4860,
    cash: 1520,
    monthly_income: 215,
    urban: 110,
    farm: 42,
    tribute: 25,
    dividend: 30,
    royalty: 16,
    business: 34,
    parcel_income: 8,
    firm_count: 3,
    land_value: 3340,
    shares: 180,
    history: [195, 204, 210, 215],
    detail: '本地分区演示样例家族（当前存档暂无在册贵族，仅用于演示展示）。',
  }),
  demo_house_silver: Object.freeze({
    id: 'demo_house_silver',
    name: '白隼示范家族',
    rank: '帝国子爵',
    generation: 2,
    planet: null,
    net_worth: 3910,
    cash: 1260,
    monthly_income: 172,
    urban: 88,
    farm: 36,
    tribute: 20,
    dividend: 22,
    royalty: 14,
    business: 26,
    parcel_income: 6,
    firm_count: 2,
    land_value: 2650,
    shares: 140,
    history: [158, 163, 169, 172],
    detail: '本地分区演示样例家族（当前存档在册贵族不足两家，仅用于演示展示）。',
  }),
});

function isLordSeatValue(seat) {
  if (!seat) return false;
  if (typeof seat === 'string') return seat === 'lord';
  if (typeof seat === 'object') return seat.kind === 'lord';
  return false;
}

function normalizeNobleRow(r) {
  const id = String(r.id);
  return {
    id,
    name: String(r.name || id),
    rank: String(r.rank || '贵族'),
    generation: num(r.generation, 1),
    planet: r.planet != null && r.planet !== '' ? String(r.planet) : null,
    net_worth: numOrNull(r.net_worth),
    cash: numOrNull(r.cash),
    monthly_income: numOrNull(r.monthly_income),
    urban: num(r.urban, 0),
    farm: num(r.farm, 0),
    tribute: num(r.tribute, 0),
    dividend: num(r.dividend, 0),
    royalty: num(r.royalty, 0),
    business: num(r.business, 0),
    parcel_income: num(r.parcel_income, 0),
    firm_count: num(r.firm_count, 0),
    land_value: numOrNull(r.land_value),
    shares: num(r.shares, 0),
    history: Array.isArray(r.history) ? r.history.map((v) => num(v, 0)) : [],
    detail: r.detail ? String(r.detail) : '',
    crestColor: houseCrestColor(id),
  };
}

/**
 * Extract normalized Planet View context from a raw `SeatView`.
 * Strictly enforces Lord-seat guard: non-Lord seats return `ready: false, isLordSeat: false`
 * with empty planets/nobles so zero Lord-only data leaks.
 */
export function extractPlanetContext(view) {
  const empty = {
    ready: false,
    isLordSeat: false,
    mapSeed: '',
    day: 0,
    date: '',
    myPolity: null,
    capitalPlanetId: null,
    planets: [],
    allPlanetsById: new Map(),
    noblesById: new Map(),
    nobles: [],
    hasRealDistrictData: false,
  };

  if (!view || typeof view !== 'object') return empty;

  const isLordSeat = isLordSeatValue(view.seat);
  const mapSeed = String(view.map_seed ?? '');
  const day = num(view.day, 0);
  const date = String(view.date ?? '');

  if (!isLordSeat) {
    return { ...empty, isLordSeat: false, mapSeed, day, date };
  }

  const polities = Array.isArray(view.polities) ? view.polities : [];
  const myPolity = polities.find((p) => p && p.is_player_lord) || null;
  if (!myPolity || !Array.isArray(view.galaxy?.systems)) {
    return { ...empty, isLordSeat: true, mapSeed, day, date, myPolity };
  }

  const capitalPlanetId = myPolity.capital_planet_id ? String(myPolity.capital_planet_id) : null;

  // Build whole-planet governance lookup maps (strictly separate from capital districts)
  const gov = view.governance || {};
  const govPlanetsById = new Map();
  if (Array.isArray(gov.planets)) {
    for (const gp of gov.planets) {
      if (gp && gp.planet_id != null) govPlanetsById.set(String(gp.planet_id), gp);
    }
  }
  const govHousesById = new Map();
  if (Array.isArray(gov.houses)) {
    for (const gh of gov.houses) {
      if (gh && gh.id != null) govHousesById.set(String(gh.id), gh);
    }
  }
  const govGovernorsById = new Map();
  if (Array.isArray(gov.governors)) {
    for (const gg of gov.governors) {
      if (gg && gg.id != null) govGovernorsById.set(String(gg.id), gg);
    }
  }

  // Share each normalized record between the chart index and the owned-planet picker.
  const polityNames = new Map(polities.filter(p => p?.id != null && p.name != null)
    .map(p => [String(p.id), String(p.name)]));
  const allPlanetsById = new Map();
  const planets = [];
  for (const sys of view.galaxy.systems) {
    if (!sys || !Array.isArray(sys.planets)) continue;
    // Older projections omit visibility when the planets themselves are present.
    const systemVisibility = String(sys.visibility ?? 'visible');
    if (systemVisibility !== 'visible' && systemVisibility !== 'surveyed') continue;
    for (const p of sys.planets) {
      if (!p || p.id == null) continue;
      const isOwned = p.owner_polity != null && p.owner_polity === myPolity.id;
      const ownerPolityId = p.owner_polity == null ? null : String(p.owner_polity);

      const pid = String(p.id);
      const isCapital = capitalPlanetId != null && pid === capitalPlanetId;
      const stageInfo = parseStage(p.stage);
      const popUnits = num(p.population, 0);
      const govRec = govPlanetsById.get(pid) || null;
      const govMode = String(govRec?.mode || p.governance_mode || (isOwned ? 'direct_rule' : 'none'));
      const govHouse = govRec?.house_id ? (govHousesById.get(String(govRec.house_id)) || null) : null;
      const govOfficial = govRec?.gov_id ? (govGovernorsById.get(String(govRec.gov_id)) || null) : null;
      const eco = p.economy && typeof p.economy === 'object' ? p.economy : {};
      const firms = Array.isArray(p.firms) ? p.firms : [];
      const surface = p.surface && typeof p.surface === 'object' ? p.surface : null;

      const planet = {
        id: pid,
        name: String(p.name || pid),
        systemId: String(sys.id ?? p.system_id ?? ''),
        systemName: String(sys.name || sys.id || ''),
        systemVisibility,
        isOwned,
        ownerPolityId,
        ownerPolityName: polityNames.get(ownerPolityId) ?? null,
        canColonize: isOwned && Boolean(p.habitable) && stageInfo.kind === 'claimed',
        deposits: Array.isArray(p.deposits) ? p.deposits.filter(d => d?.id != null).map(d => ({
          id: String(d.id),
          resource_id: String(d.resource_id ?? ''),
          richness_bp: num(d.richness_bp),
          base_capacity: num(d.base_capacity),
          remaining_reserve: num(d.remaining_reserve),
          concession_id: d.concession_id == null ? null : String(d.concession_id),
        })) : [],
        isCapital,
        planetClass: String(p.planet_class || ''),
        planet_class: String(p.planet_class || ''),
        planetClassLabel: planetClassLabel(p.planet_class),
        biomeGroup: biomeGroupForClass(p.planet_class),
        surface,
        surfaceSummary: summarizeSurface(surface),
        habitable: Boolean(p.habitable),
        stage: stageInfo,
        rawStage: p.stage,
        population: popUnits,
        populationPersons: popUnits * 1_000_000,
        populationFormatted: fmtPopPersons(popUnits),
        populationUnitsFormatted: fmtPopUnits(popUnits),
        stability_bp: num(p.stability_bp, 0),
        happiness_bp: num(p.happiness_bp, 0),
        crime_bp: num(p.crime_bp, 0),
        infra_score_bp: num(p.infra_score_bp, 0),
        direct_rule_eff_bp: num(p.direct_rule_eff_bp, 0),
        firms,
        firmCount: firms.length,
        economy: {
          monthly_gdp: numOrNull(eco.monthly_gdp),
          city_consumption_tax: numOrNull(eco.city_consumption_tax),
          corporate_tax_total: numOrNull(eco.corporate_tax_total),
          employment_bp: numOrNull(eco.employment_bp),
          jobs_total: numOrNull(eco.jobs_total),
          labor_available: numOrNull(eco.labor_available),
          housing_cap: numOrNull(eco.housing_cap),
          demographics: eco.demographics || null,
        },
        governanceMode: govMode,
        governance_mode: govMode,
        governanceLabel: govModeLabel(govMode),
        governance: {
          mode: govMode,
          modeLabel: govModeLabel(govMode),
          houseId: govRec?.house_id != null ? String(govRec.house_id) : null,
          house: govHouse
            ? {
                id: String(govHouse.id),
                name: String(govHouse.name || govHouse.id),
                headName: govHouse.head_name != null ? String(govHouse.head_name) : null,
                generation: numOrNull(govHouse.generation),
                stanceLabel: govHouse.stance_label != null ? String(govHouse.stance_label) : null,
                crestColor: govHouse.crest_color || houseCrestColor(govHouse.id),
              }
            : null,
          govId: govRec?.gov_id != null ? String(govRec.gov_id) : null,
          governor: govOfficial
            ? {
                id: String(govOfficial.id),
                name: String(govOfficial.name || govOfficial.id),
                ability_bp: numOrNull(govOfficial.ability_bp),
                loyalty_bp: numOrNull(govOfficial.loyalty_bp),
                term_end_month: numOrNull(govOfficial.term_end_month),
              }
            : null,
          due_bp: numOrNull(govRec?.due_bp),
          cached_hops: numOrNull(govRec?.cached_hops ?? p.cached_hops),
          effective_hops: numOrNull(govRec?.effective_hops ?? govRec?.cached_hops ?? p.cached_hops),
          last_tax_gross: numOrNull(govRec?.last_tax_gross),
          last_tax_remitted: numOrNull(govRec?.last_tax_remitted),
          last_admin_cost: numOrNull(govRec?.last_admin_cost),
        },
        hasRealDistrictData: Array.isArray(p.capital_districts) && p.capital_districts.length > 0,
        raw: p,
      };
      allPlanetsById.set(pid, planet);
      if (isOwned) planets.push(planet);
    }
  }

  // Sort: capital first -> operational first -> population desc -> id asc
  planets.sort((a, b) => {
    const capDiff = (a.isCapital ? 0 : 1) - (b.isCapital ? 0 : 1);
    if (capDiff !== 0) return capDiff;
    const opDiff = (a.stage.kind === 'operational' ? 0 : 1) - (b.stage.kind === 'operational' ? 0 : 1);
    if (opDiff !== 0) return opDiff;
    const popDiff = b.population - a.population;
    if (popDiff !== 0) return popDiff;
    return a.id.localeCompare(b.id);
  });

  // Extract nobles strictly keyed by `id` (never by nullable `planet` display name!)
  const rawNobles = Array.isArray(view.fiscal?.exchange?.nobles) ? view.fiscal.exchange.nobles : [];
  const nobles = [];
  const noblesById = new Map();
  for (const r of rawNobles) {
    if (!r || r.id == null) continue;
    const noble = normalizeNobleRow(r);
    nobles.push(noble);
    noblesById.set(noble.id, noble);
  }

  const capitalPlanet = planets.find((p) => p.isCapital) || null;
  const hasRealDistrictData = Boolean(capitalPlanet?.hasRealDistrictData);

  return {
    ready: true,
    isLordSeat: true,
    mapSeed,
    day,
    date,
    myPolity,
    capitalPlanetId,
    planets,
    allPlanetsById,
    noblesById,
    nobles,
    hasRealDistrictData,
  };
}

function buildLegend(districts) {
  const groups = new Map();
  for (const d of districts) {
    const key = d.kind === 'noble' ? `noble:${d.houseId}` : d.kind;
    let entry = groups.get(key);
    if (!entry) {
      entry = {
        key,
        label: d.displayOwner,
        kind: d.kind,
        houseId: d.kind === 'noble' ? d.houseId : null,
        color: d.color,
        pattern: d.pattern,
        districtCount: 0,
        isDemoSample: Boolean(d.houseIsDemoSample),
        districtIds: [],
      };
      groups.set(key, entry);
    }
    entry.districtCount += 1;
    entry.districtIds.push(d.id);
  }
  return Array.from(groups.values());
}

// Region order describes physical terrain only. It never creates ownership records.
function districtGeometry(regions, i, slot, raw) {
  const r = regions?.length === CAPITAL_DISTRICT_SLOTS.length ? regions[i] : null;
  const lat = numOrNull(r?.seed_lat_mrad);
  const lon = numOrNull(r?.seed_lon_mrad);
  return {
    seedLat: lat == null ? numOrNull(raw?.seedLat ?? raw?.seed_lat) ?? slot.seedLat : lat / 1000,
    seedLon: lon == null ? numOrNull(raw?.seedLon ?? raw?.seed_lon) ?? slot.seedLon : lon / 1000,
    region: r ? {
      id: r.id,
      name: r.name,
      terrain: r.terrain,
      terrainLabel: terrainLabel(r.terrain),
      tempDeciC: r.temp_deci_c,
      tempFormatted: fmtTempDeciC(r.temp_deci_c),
      moistureBp: r.moisture_bp,
      elevationBp: r.elevation_bp,
      agriModBp: r.agri_mod_bp,
      urbanModBp: r.urban_mod_bp,
      mineralModBp: r.mineral_mod_bp,
    } : null,
  };
}

function normalizeRealDistricts(rawList, context, regions) {
  const noblesById = context?.noblesById instanceof Map ? context.noblesById : new Map();
  const districts = rawList.map((raw, i) => {
    const slot = CAPITAL_DISTRICT_SLOTS[i % CAPITAL_DISTRICT_SLOTS.length];
    const kind = raw?.kind === 'noble' || raw?.kind === 'smallholder' || raw?.kind === 'unassigned'
      ? raw.kind
      : (raw?.house_id || raw?.houseId ? 'noble' : 'unassigned');
    const id = String(raw?.id || slot.id);
    const name = String(raw?.name || slot.name);
    const geometry = districtGeometry(regions, i, slot, raw);

    if (kind === 'noble') {
      // A missing id must not become a drawable house named "undefined".
      const houseId = String(raw.houseId ?? raw.house_id ?? '');
      const live = noblesById.get(houseId) || null;
      return {
        id,
        name,
        kind: 'noble',
        houseId,
        houseIsDemoSample: false,
        displayOwner: live?.name || String(raw.displayOwner ?? raw.owner_name ?? houseId),
        color: houseCrestColor(houseId),
        pattern: 'solid',
        ...geometry,
        isDemo: false,
        demoTag: '',
      };
    }

    const neutral = kind === 'smallholder' ? SMALLHOLDER_STYLE : UNASSIGNED_STYLE;
    return {
      id,
      name,
      kind: neutral.kind,
      houseId: null,
      houseIsDemoSample: false,
      displayOwner: neutral.displayOwner,
      color: neutral.color,
      pattern: neutral.pattern,
      ...geometry,
      isDemo: false,
      demoTag: '',
    };
  });

  return {
    mode: 'real',
    districts,
    legend: buildLegend(districts),
    scenario: null,
    note: '',
  };
}

function resolveDemoHouseActor(slotRole, nobles) {
  if (slotRole === 'n0') {
    if (nobles[0]) {
      return { houseId: nobles[0].id, name: nobles[0].name, houseIsDemoSample: false };
    }
    const sample = DEMO_SAMPLE_HOUSES.demo_house_alpha;
    return { houseId: sample.id, name: sample.name, houseIsDemoSample: true };
  }
  if (slotRole === 'n1') {
    if (nobles[1]) {
      return { houseId: nobles[1].id, name: nobles[1].name, houseIsDemoSample: false };
    }
    const sample = DEMO_SAMPLE_HOUSES.demo_house_silver;
    return { houseId: sample.id, name: sample.name, houseIsDemoSample: true };
  }
  // slotRole === 'rising'
  if (nobles[2]) {
    return { houseId: nobles[2].id, name: nobles[2].name, houseIsDemoSample: false };
  }
  const sample = DEMO_SAMPLE_HOUSES.demo_house_rising;
  return { houseId: sample.id, name: sample.name, houseIsDemoSample: true };
}

/**
 * Resolve capital district overlay data.
 * - Non-capital planet: always `mode: 'disabled'` with empty districts & legend.
 * - Capital planet with `!demoMode`: uses real `capital_districts` if present, else `mode: 'empty'`.
 * - Capital planet with `demoMode === true`: builds deterministic 12-region Fibonacci-sphere demo.
 */
export function getCapitalDistricts({ planet, context, demoMode = false, demoScenarioId = 'baseline' } = {}) {
  const isCapital = typeof planet?.isCapital === 'boolean'
    ? planet.isCapital
    : Boolean(planet?.id && context?.capitalPlanetId && String(planet.id) === String(context.capitalPlanetId));

  if (!planet || !isCapital) {
    return {
      mode: 'disabled',
      districts: [],
      legend: [],
      scenario: null,
      note: '非首都星球仅显示整体治理与公开信息，不展示家族分区图层。',
    };
  }

  const regions = planet.surface?.regions;
  if (!demoMode) {
    const rawDistricts = planet?.raw?.capital_districts ?? planet?.capital_districts;
    if (Array.isArray(rawDistricts) && rawDistricts.length > 0) {
      return normalizeRealDistricts(rawDistricts, context, regions);
    }
    return {
      mode: 'empty',
      districts: [],
      legend: [],
      scenario: null,
      note: '暂无地块数据',
    };
  }

  const scenario = DEMO_SCENARIOS.find((s) => s.id === demoScenarioId) || DEMO_SCENARIOS[0];
  const assignments = SCENARIO_ASSIGNMENTS[scenario.id] || SCENARIO_ASSIGNMENTS.baseline;
  const nobles = Array.isArray(context?.nobles) ? context.nobles : [];

  const districts = CAPITAL_DISTRICT_SLOTS.map((slot, idx) => {
    const geometry = districtGeometry(regions, idx, slot);
    const role = assignments[idx];
    if (role === 'smallholder' || role === 'unassigned') {
      const neutral = role === 'smallholder' ? SMALLHOLDER_STYLE : UNASSIGNED_STYLE;
      return {
        id: slot.id,
        name: slot.name,
        kind: neutral.kind,
        houseId: null,
        houseIsDemoSample: false,
        displayOwner: neutral.displayOwner,
        color: neutral.color,
        pattern: neutral.pattern,
        ...geometry,
        isDemo: true,
        demoTag: '分区演示',
      };
    }

    const actor = resolveDemoHouseActor(role, nobles);
    return {
      id: slot.id,
      name: slot.name,
      kind: 'noble',
      houseId: actor.houseId,
      houseIsDemoSample: actor.houseIsDemoSample,
      displayOwner: actor.name,
      color: houseCrestColor(actor.houseId),
      pattern: 'solid',
      ...geometry,
      isDemo: true,
      demoTag: '分区演示',
    };
  });

  return {
    mode: 'demo',
    districts,
    legend: buildLegend(districts),
    scenario,
    note: '本地分区演示（非真实存档地块权属，不会写回存档）',
  };
}

function lookupLiveNobleById(houseId, context) {
  if (houseId == null) return null;
  const id = String(houseId);
  if (context?.noblesById instanceof Map) {
    return context.noblesById.get(id) || null;
  }
  if (Array.isArray(context?.nobles)) {
    return context.nobles.find((n) => n && String(n.id) === id) || null;
  }
  return null;
}

/**
 * Resolve detail view-model for a clicked/selected capital district.
 * - Neutral districts strictly return `house: null` (NEVER fabricate a noble house).
 * - Noble districts look up live backend noble strictly by `id`, display `monthly_income`
 *   verbatim (never double-subtracting `tribute`), and label income strictly as `全家族月收入`.
 */
export function resolveDistrictDetail(district, context) {
  if (!district || typeof district !== 'object') return null;

  if (district.kind === 'smallholder' || district.kind === 'unassigned') {
    const isSmallholder = district.kind === 'smallholder';
    const neutral = isSmallholder ? SMALLHOLDER_STYLE : UNASSIGNED_STYLE;
    return {
      kind: district.kind,
      districtId: String(district.id ?? ''),
      districtName: String(district.name ?? ''),
      region: district.region || null,
      ownerLabel: district.displayOwner || neutral.displayOwner,
      color: district.color || neutral.color,
      pattern: district.pattern || neutral.pattern,
      isDemo: Boolean(district.isDemo),
      demoTag: district.isDemo ? (district.demoTag || '分区演示') : '',
      description: isSmallholder
        ? '该片区由自由市民与小业主分散持有，不归属任何贵族家族，不展示或编造家族账册。'
        : '该片区当前未划归任何贵族家族或小业主组织，无归属家族信息。',
      house: null,
    };
  }

  const houseId = district.houseId != null ? String(district.houseId) : '';
  const liveNoble = lookupLiveNobleById(houseId, context);
  const isLiveNoble = Boolean(liveNoble);
  const demoSample = !isLiveNoble ? (DEMO_SAMPLE_HOUSES[houseId] || null) : null;
  const houseIsDemoSample = !isLiveNoble;

  const source = liveNoble || demoSample || {
    id: houseId,
    name: district.displayOwner || houseId,
    rank: '贵族',
    generation: 1,
    planet: null,
    net_worth: null,
    cash: null,
    monthly_income: null,
    urban: 0,
    farm: 0,
    tribute: 0,
    dividend: 0,
    royalty: 0,
    business: 0,
    parcel_income: 0,
    firm_count: 0,
    land_value: null,
    shares: 0,
    history: [],
    detail: '未在当前名册中检索到该家族实时账册。',
  };

  // Preserve backend `monthly_income` verbatim; NEVER recompute or double-subtract `tribute`.
  const house = {
    id: String(source.id),
    name: String(source.name),
    rank: String(source.rank || '贵族'),
    generation: num(source.generation, 1),
    planet: source.planet != null && source.planet !== '' ? String(source.planet) : null,
    net_worth: numOrNull(source.net_worth),
    cash: numOrNull(source.cash),
    monthly_income: numOrNull(source.monthly_income),
    urban: num(source.urban, 0),
    farm: num(source.farm, 0),
    tribute: num(source.tribute, 0),
    dividend: num(source.dividend, 0),
    royalty: num(source.royalty, 0),
    business: num(source.business, 0),
    parcel_income: num(source.parcel_income, 0),
    firm_count: num(source.firm_count, 0),
    land_value: numOrNull(source.land_value),
    shares: num(source.shares, 0),
    history: Array.isArray(source.history) ? source.history.slice() : [],
    detail: source.detail ? String(source.detail) : '',
  };

  const incomeItems = [
    { key: 'urban', label: '城市租金', value: house.urban, isExpense: false },
    { key: 'farm', label: '农租', value: house.farm, isExpense: false },
    { key: 'tribute', label: '贡赋 · 支出', value: house.tribute, isExpense: true },
    { key: 'dividend', label: '股息', value: house.dividend, isExpense: false },
    { key: 'royalty', label: '税收权收益', value: house.royalty, isExpense: false },
    { key: 'business', label: '属地企业收益', value: house.business, isExpense: false },
    { key: 'parcel_income', label: '地块净分账', value: house.parcel_income, isExpense: false },
  ];

  return {
    kind: 'noble',
    districtId: String(district.id ?? ''),
    districtName: String(district.name ?? ''),
    region: district.region || null,
    ownerLabel: house.name || district.displayOwner || house.id,
    color: district.color || houseCrestColor(house.id),
    pattern: district.pattern || 'solid',
    isDemo: Boolean(district.isDemo),
    demoTag: district.isDemo ? (district.demoTag || '分区演示') : '',
    isLiveNoble,
    houseIsDemoSample,
    incomeScopeLabel: isLiveNoble ? '全家族月收入' : '全家族月收入（演示样例）',
    house,
    incomeItems,
  };
}
