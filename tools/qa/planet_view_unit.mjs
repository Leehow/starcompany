import test from 'node:test';
import assert from 'node:assert/strict';

import {
  PLANET_CLASS_ZH,
  LANDFORM_ZH, CLIMATE_ZH, TERRAIN_ZH,
  landformLabel, climateLabel, terrainLabel,
  fmtTempDeciC, fmtYieldDeltaBp,
  GOV_MODE_ZH,
  planetClassLabel,
  govModeLabel,
  biomeGroupForClass,
  parseStage,
  hashSeed,
  seededPrng,
  fmtMoney,
  fmtPopPersons,
  fmtPopUnits,
  fmtBp,
  generateHouseHeraldry,
  houseCrestColor,
  houseCrestSvg,
  DEMO_SCENARIOS,
  extractPlanetContext,
  getCapitalDistricts,
  resolveDistrictDetail,
} from '../../web/assets/planet/planet_model.js';

import {
  SHIELD_SHAPES, FIELD_DIVISIONS, HERALDIC_CHARGES, HERALDIC_LAYOUTS,
  drawHeraldryToCanvas,
} from '../../web/assets/planet/planet_heraldry.js';

function makeMockView({
  seat = { kind: 'lord', polity_id: 'empire_0' },
  mapSeed = 'test827aa7',
  day = 15,
  date = '2200-01-16',
  nobles = null,
  capitalDistricts = undefined,
} = {}) {
  const defaultNobles = [
    {
      id: 'estate_empire_0_0',
      name: '苍栎家族',
      rank: '公爵',
      generation: 3,
      planet: '苍狼星港主星',
      net_worth: 5240.5,
      cash: 2100.25,
      // Backend already subtracted tribute (45): 180 + 60 - 45 + 35 + 20 + 50 + 12.5 = 312.5
      monthly_income: 312.5,
      urban: 180,
      farm: 60,
      tribute: 45,
      dividend: 35,
      royalty: 20,
      business: 50,
      parcel_income: 12.5,
      firm_count: 4,
      land_value: 3140.25,
      shares: 240,
      history: [280, 295.5, 312.5],
      detail: '地方治理 · 属地企业 4 家 · 按实收地租缴纳贡赋',
    },
    {
      id: 'estate_empire_0_1',
      name: '长庚家族',
      rank: '侯爵',
      generation: 2,
      planet: null,
      net_worth: 3680,
      cash: 1500,
      monthly_income: 148,
      urban: 90,
      farm: 30,
      tribute: 22,
      dividend: 18,
      royalty: 10,
      business: 22,
      parcel_income: 0,
      firm_count: 2,
      land_value: 2180,
      shares: 110,
      history: [120, 134, 148],
      detail: '未获属地经营权 · 可进行被动投资',
    },
  ];

  const capPlanet = {
    id: 'pl_1',
    system_id: 'sys_0',
    name: '苍狼星港主星',
    planet_class: 'continental',
    habitable: true,
    stage: 'operational',
    owner_polity: 'empire_0',
    population: 2420,
    infra_score_bp: 11200,
    stability_bp: 8450,
    happiness_bp: 7900,
    crime_bp: 420,
    governance_mode: 'direct_rule',
    direct_rule_eff_bp: 10000,
    firms: [{ id: 'firm_1' }, { id: 'firm_2' }],
    economy: {
      monthly_gdp: 12840.5,
      city_consumption_tax: 620.2,
      corporate_tax_total: 890.8,
      employment_bp: 9350,
    },
  };
  if (capitalDistricts !== undefined) {
    capPlanet.capital_districts = capitalDistricts;
  }

  return {
    schema_version: 2,
    room_id: 'room_alpha',
    map_seed: mapSeed,
    seat,
    day,
    date,
    polities: [
      {
        id: 'empire_0',
        name: '苍狼星域帝国',
        is_player_lord: true,
        capital_system_id: 'sys_0',
        capital_planet_id: 'pl_1',
      },
      {
        id: 'rival_1',
        name: '红曜联邦',
        is_player_lord: false,
        capital_system_id: 'sys_9',
        capital_planet_id: 'pl_99',
      },
    ],
    galaxy: {
      systems: [
        {
          id: 'sys_0',
          name: '苍狼主星系',
          planets: [
            {
              id: 'pl_3',
              system_id: 'sys_0',
              name: '寒霜前哨',
              planet_class: 'arid',
              habitable: true,
              stage: { colony: { months_left: 4 } },
              owner_polity: 'empire_0',
              population: 320,
              infra_score_bp: 10000,
              stability_bp: 6800,
              happiness_bp: 6500,
              crime_bp: 700,
              governance_mode: 'appointed_gov',
              direct_rule_eff_bp: 9200,
              firms: [],
              economy: {
                monthly_gdp: 640,
                city_consumption_tax: 30,
                corporate_tax_total: 12,
                employment_bp: 7100,
              },
            },
            capPlanet,
          ],
        },
        {
          id: 'sys_1',
          name: '碧海星系',
          planets: [
            {
              id: 'pl_2',
              system_id: 'sys_1',
              name: '碧澜殖民星',
              planet_class: 'ocean',
              habitable: true,
              stage: 'operational',
              owner_polity: 'empire_0',
              population: 1250,
              infra_score_bp: 10400,
              stability_bp: 7600,
              happiness_bp: 7400,
              crime_bp: 510,
              governance_mode: 'feudal_fief',
              direct_rule_eff_bp: 8400,
              firms: [{ id: 'firm_3' }],
              economy: {
                monthly_gdp: 4210,
                city_consumption_tax: 210,
                corporate_tax_total: 315,
                employment_bp: 8820,
              },
            },
            {
              id: 'pl_unowned',
              system_id: 'sys_1',
              name: '无主矿星',
              planet_class: 'barren',
              habitable: false,
              stage: 'unexplored',
              owner_polity: null,
              population: 0,
            },
            {
              id: 'pl_99',
              system_id: 'sys_1',
              name: '红曜边星',
              planet_class: 'continental',
              habitable: true,
              stage: 'operational',
              owner_polity: 'rival_1',
              population: 5000,
            },
          ],
        },
      ],
    },
    governance: {
      planets: [
        {
          planet_id: 'pl_1',
          mode: 'direct_rule',
          house_id: null,
          gov_id: null,
          due_bp: null,
          cached_hops: 0,
          effective_hops: 0,
          last_tax_gross: 1511,
          last_tax_remitted: 1511,
          last_admin_cost: 95,
        },
        {
          planet_id: 'pl_2',
          mode: 'feudal_fief',
          house_id: 'house_fief_2',
          gov_id: null,
          due_bp: 2500,
          cached_hops: 2,
          effective_hops: 2,
          last_tax_gross: 525,
          last_tax_remitted: 131.25,
          last_admin_cost: 18,
        },
        {
          planet_id: 'pl_3',
          mode: 'appointed_gov',
          house_id: null,
          gov_id: 'gov_7',
          due_bp: null,
          cached_hops: 1,
          effective_hops: 1,
          last_tax_gross: 42,
          last_tax_remitted: 38.6,
          last_admin_cost: 11,
        },
      ],
      houses: [
        {
          id: 'house_fief_2',
          polity_id: 'empire_0',
          name: '澜沧伯爵府',
          crest_color: '#2c948d',
          planet_id: 'pl_2',
          head_name: '林澜沧',
          generation: 2,
          stance_label: 'loyal',
        },
      ],
      governors: [
        {
          id: 'gov_7',
          polity_id: 'empire_0',
          name: '沈清远',
          planet_id: 'pl_3',
          appointed_month: 1,
          term_end_month: 37,
          ability_bp: 8200,
          loyalty_bp: 7900,
        },
      ],
    },
    fiscal: {
      exchange: {
        nobles: nobles ?? defaultNobles,
      },
    },
  };
}

// Regional samples from sc-cli state, seed test827aa7, pl_1. Keep the raw wire names.
function makeSurface() {
  const regions = [
    ['北极圈浅海港湾', 'coastal_shelf', 1160, -3142, 6475, 43, 9055, 10794, 11797, 9612],
    ['北纬高地褶皱山脉', 'alpine_mountains', 848, -742, 9121, 88, 6690, 7146, 7997, 12907],
    ['北溟深海洋盆', 'deep_ocean', 621, 1658, 5807, 117, 9746, 9538, 8844, 9172],
    ['西陆深海洋盆', 'deep_ocean', 430, -2225, 6034, 183, 9441, 9874, 8728, 9144],
    ['中纬深海洋盆', 'deep_ocean', 253, 175, 3710, 218, 9800, 9880, 8451, 9522],
    ['东渊深海洋盆', 'deep_ocean', 83, 2575, 4157, 210, 9800, 9765, 9108, 9487],
    ['赤道西浅海港湾', 'coastal_shelf', -83, -1308, 7393, 261, 9800, 10818, 11667, 9501],
    ['赤道东深海洋盆', 'deep_ocean', -253, 1092, 3506, 180, 9800, 9432, 8578, 9438],
    ['南溟深海洋盆', 'deep_ocean', -430, -2791, 3867, 139, 7957, 9496, 8626, 9509],
    ['南陆浅海港湾', 'coastal_shelf', -621, -392, 7210, 155, 9531, 11122, 12249, 9287],
    ['南纬高地浅海港湾', 'coastal_shelf', -848, 2008, 6203, 53, 9271, 10667, 11810, 9646],
    ['南极圈深海洋盆', 'deep_ocean', -1160, -1875, 1765, 28, 9799, 9281, 9027, 9433],
  ].map(([name, terrain, seed_lat_mrad, seed_lon_mrad, elevation_bp, temp_deci_c,
    moisture_bp, agri_mod_bp, urban_mod_bp, mineral_mod_bp], i) => ({
    id: `reg_${String(i + 1).padStart(2, '0')}`, name, terrain, seed_lat_mrad, seed_lon_mrad,
    elevation_bp, temp_deci_c, moisture_bp, agri_mod_bp, urban_mod_bp, mineral_mod_bp,
  }));
  return {
    terrain_seed: 872913, landform: 'twin_continents', climate: 'oceanic_mild',
    plate_count: 10, sea_level_bp: 7531, mean_temp_deci_c: 135, moisture_bp: 8574,
    cloud_cover_bp: 6215, ice_cap_bp: 1520, axial_tilt_deci_deg: 278, vulcanism_bp: 5910,
    has_ring: false, agri_yield_bp: 9882, mineral_yield_bp: 9819, energy_yield_bp: 10461,
    habitability_bp: 8233, regions,
  };
}

test('surface catalogs and climate formatters use Rust units and signed relative yields', () => {
  for (const [catalog, label, size] of [
    [LANDFORM_ZH, landformLabel, 10], [CLIMATE_ZH, climateLabel, 12], [TERRAIN_ZH, terrainLabel, 14],
  ]) {
    assert.equal(Object.keys(catalog).length, size);
    for (const [id, zh] of Object.entries(catalog)) assert.equal(label(id), zh);
    assert.equal(label('unknown'), 'unknown');
    assert.equal(label(null), '—');
  }
  assert.equal(landformLabel('rift_canyons'), '大裂谷高地');
  assert.equal(climateLabel('boreal_cold'), '亚寒带冷湿');
  assert.equal(terrainLabel('fertile_plains'), '冲积平原');
  assert.equal(terrainLabel('gas_vortex'), '气态涡旋');
  assert.equal(fmtTempDeciC(148), '14.8°C');
  assert.equal(fmtTempDeciC(-125), '-12.5°C');
  assert.equal(fmtTempDeciC(0), '0.0°C');
  assert.equal(fmtYieldDeltaBp(10620), '+6.2%');
  assert.equal(fmtYieldDeltaBp(9400), '−6.0%');
  assert.equal(fmtYieldDeltaBp(10000), '标准');
  assert.equal(fmtYieldDeltaBp(9999), '−0.01%');
  assert.equal(fmtYieldDeltaBp(12200), '+22.0%');
  for (const value of [null, undefined, NaN]) {
    assert.equal(fmtTempDeciC(value), '—');
    assert.equal(fmtYieldDeltaBp(value), '—');
  }
});

test('surface summaries cover both planet indexes without changing ownership or the projection', () => {
  const view = makeMockView();
  const [home, chart] = view.galaxy.systems;
  home.planets[1].surface = makeSurface();
  home.planets[0].surface = { ...makeSurface(), has_ring: true, agri_yield_bp: 10620 };
  home.planets[0].surface.regions[11].terrain = 'rainforest';
  chart.planets[1].surface = { ...makeSurface(), climate: 'barren_vacuum', habitability_bp: 0,
    sea_level_bp: 0, ice_cap_bp: 0, cloud_cover_bp: 0 };
  chart.planets[2].surface = null;
  const before = structuredClone(view);
  const { planets, allPlanetsById: all } = extractPlanetContext(view);
  assert.deepEqual(view, before);
  const [capital, legacy, colony] = planets;
  assert.equal(capital, all.get('pl_1'));
  assert.deepEqual(capital.surface, before.galaxy.systems[0].planets[1].surface);
  assert.deepEqual(capital.surfaceSummary, {
    landform: 'twin_continents', landformLabel: '双洲大陆', climate: 'oceanic_mild',
    climateLabel: '海洋温和', tempFormatted: '13.5°C', seaLevelLabel: '75%',
    cloudCoverLabel: '62%', iceCapLabel: '15%', plateCount: 10, hasRing: false,
    agriYieldBp: 9882, mineralYieldBp: 9819, energyYieldBp: 10461, habitabilityBp: 8233,
    agriDeltaLabel: '−1.2%', mineralDeltaLabel: '−1.8%', energyDeltaLabel: '+4.6%',
    dominantTerrains: [
      { terrain: 'deep_ocean', label: '深海洋盆', count: 7 },
      { terrain: 'coastal_shelf', label: '浅海港湾', count: 4 },
      { terrain: 'alpine_mountains', label: '褶皱山脉', count: 1 },
    ],
  });
  assert.equal(colony.surfaceSummary.hasRing, true);
  assert.equal(colony.surfaceSummary.agriDeltaLabel, '+6.2%');
  // Four types, with a tie for third. The earlier Rust region wins.
  assert.deepEqual(colony.surfaceSummary.dominantTerrains.map(t => [t.terrain, t.count]),
    [['deep_ocean', 6], ['coastal_shelf', 4], ['alpine_mountains', 1]]);
  const barren = all.get('pl_unowned');
  assert.equal(planets.includes(barren), false);
  assert.equal(barren.surfaceSummary.climateLabel, '真空贫瘠');
  assert.equal(barren.surfaceSummary.habitabilityBp, 0);
  assert.equal(barren.surfaceSummary.seaLevelLabel, '0%');
  for (const p of [legacy, all.get('pl_99')]) {
    assert.equal(p.surface, null);
    assert.equal(p.surfaceSummary, null);
  }
});

test('localization labels, biome groups, and colonization stage parser', () => {
  assert.equal(PLANET_CLASS_ZH.continental, '大陆宜居星');
  assert.equal(GOV_MODE_ZH.feudal_fief, '世袭贵族');
  assert.equal(planetClassLabel('ocean'), '海洋宜居星');
  assert.equal(planetClassLabel('custom_world'), 'custom_world');
  assert.equal(planetClassLabel(''), '类地行星');
  assert.equal(govModeLabel('direct_rule'), '中央直辖');
  assert.equal(govModeLabel(null), '未设治理');

  assert.equal(biomeGroupForClass('continental'), 'continental');
  assert.equal(biomeGroupForClass('tropical'), 'continental');
  assert.equal(biomeGroupForClass('gaia'), 'continental');
  assert.equal(biomeGroupForClass('ocean'), 'ocean');
  assert.equal(biomeGroupForClass('arid'), 'arid');
  assert.equal(biomeGroupForClass('desert'), 'arid');
  assert.equal(biomeGroupForClass('savanna'), 'arid');
  assert.equal(biomeGroupForClass('barren'), 'default');
  assert.equal(biomeGroupForClass('unknown_xyz'), 'default');
  assert.equal(biomeGroupForClass(null), 'default');

  assert.deepEqual(parseStage(null), { kind: 'unexplored', label: '未勘探', monthsLeft: 0 });
  assert.deepEqual(parseStage('operational'), { kind: 'operational', label: '已建城运作', monthsLeft: 0 });
  assert.deepEqual(parseStage('claimed'), { kind: 'claimed', label: '已宣称 · 待殖民', monthsLeft: 0 });
  assert.deepEqual(parseStage({ colony: { months_left: 4 } }), {
    kind: 'colony',
    label: '殖民建设中 (剩 4 月)',
    monthsLeft: 4,
  });
});

test('working-age person formatting, POP units, money, and basis-point formatters', () => {
  // Match sc_core::v2::types::PERSONS_PER_POP and the lord HUD.
  assert.equal(fmtPopPersons(0), '0');
  assert.equal(fmtPopPersons(500), '5.00亿');
  assert.equal(fmtPopPersons(999), '9.99亿');
  assert.equal(fmtPopPersons(1000), '10.00亿');
  assert.equal(fmtPopPersons(2420), '24.20亿');
  assert.equal(fmtPopPersons(150000), '1500.00亿');

  assert.equal(fmtPopUnits(0), '0 POP');
  assert.equal(fmtPopUnits(2420), '2,420 POP');
  assert.equal(fmtPopUnits(123456), '123,456 POP');

  assert.equal(fmtMoney(null), '—');
  assert.equal(fmtMoney(undefined), '—');
  assert.equal(fmtMoney(Number.NaN), '—');
  assert.equal(fmtMoney(0), '0');
  assert.equal(fmtMoney(-0), '0');
  assert.equal(fmtMoney(1234.5678), '1,234.568');
  assert.equal(fmtMoney(-45.5), '-45.5');

  assert.equal(fmtBp(0), '0.0%');
  assert.equal(fmtBp(8450), '84.5%');
  assert.equal(fmtBp(-150), '-1.5%');
  assert.equal(fmtBp(null), '—');
  assert.equal(fmtBp(undefined), '—');
});

test('deterministic FNV-1a hashSeed, Mulberry32 seededPrng, and house heraldry', () => {
  // Standard FNV-1a 32-bit vectors
  assert.equal(hashSeed(''), 2166136261);
  assert.equal(hashSeed('foobar'), 0xbf9cf968);
  assert.equal(hashSeed('test827aa7:pl_1:continental'), hashSeed('test827aa7:pl_1:continental'));
  assert.notEqual(hashSeed('test827aa7:pl_1:continental'), hashSeed('test827aa7:pl_2:ocean'));

  const rngA = seededPrng('test827aa7:pl_1:continental');
  const rngB = seededPrng('test827aa7:pl_1:continental');
  const rngC = seededPrng('other_seed:pl_1:continental');

  const seqA = Array.from({ length: 1000 }, () => rngA());
  const seqB = Array.from({ length: 1000 }, () => rngB());
  const seqC = Array.from({ length: 32 }, () => rngC());

  assert.deepEqual(seqA, seqB);
  assert.notDeepEqual(seqA.slice(0, 32), seqC);
  for (const v of seqA) {
    assert.ok(v >= 0 && v < 1, `PRNG sample out of [0,1): ${v}`);
  }

  const c0 = houseCrestColor('estate_empire_0_0');
  const c1 = houseCrestColor('estate_empire_0_1');
  const cRising = houseCrestColor('demo_house_rising');
  assert.match(c0, /^#[0-9a-f]{6}$/i);
  assert.equal(c0, houseCrestColor('estate_empire_0_0'));
  assert.equal(new Set([c0, c1, cRising]).size, 3, 'primary houses must have distinct colors');

  const svg = houseCrestSvg('estate_empire_0_0');
  assert.ok(svg.startsWith('<svg ') && svg.endsWith('</svg>'));
  assert.ok(svg.includes(c0));
  assert.equal(svg, houseCrestSvg('estate_empire_0_0'));
});

test('modular heraldry catalogs are frozen and reachable from deterministic house specs', () => {
  const catalogs = [SHIELD_SHAPES, FIELD_DIVISIONS, HERALDIC_CHARGES, HERALDIC_LAYOUTS];
  for (const list of catalogs) {
    assert.ok(Object.isFrozen(list));
    assert.ok(list.every(Object.isFrozen));
  }
  assert.equal(typeof drawHeraldryToCanvas, 'function');
  assert.deepEqual(SHIELD_SHAPES.map(s => s.id), ['heater', 'gothic', 'baroque', 'pavise', 'roundel', 'lozenge']);
  assert.deepEqual(FIELD_DIVISIONS, ['solid', 'per_pale', 'per_fess', 'quarterly', 'per_bend', 'chevron', 'cross', 'saltire', 'chief']);
  assert.deepEqual(HERALDIC_CHARGES.map(c => c.id), [
    'aquila', 'crown', 'lion', 'sunburst', 'swords', 'tower', 'fleur', 'astrolabe', 'crescent_star', 'key', 'anchor', 'antlers',
  ]);
  assert.deepEqual(HERALDIC_LAYOUTS, ['single_grand', 'chief_trio', 'two_over_one', 'quarterly_paired', 'flanked_supporters']);
  for (const list of [SHIELD_SHAPES, HERALDIC_CHARGES]) {
    assert.equal(new Set(list.map(s => s.path)).size, list.length);
    for (const item of list) assert.match(item.path, /^M[MLHVQCAZ\d ,.\-]+Z$/i);
  }
  for (const s of SHIELD_SHAPES) assert.notEqual(s.path, s.innerPath);

  const ids = ['estate_empire_0_0', 'estate_empire_0_1', 'demo_house_rising', 'house_1', 'house_2', 'house_3'];
  const examples = ids.map(id => generateHouseHeraldry(id));
  for (const key of ['shield', 'division', 'primaryColor', 'primaryCharge']) {
    assert.equal(new Set(examples.map(s => s[key])).size, ids.length, key);
  }
  assert.equal(new Set(ids.map(houseCrestColor)).size, ids.length);
  const specs = Array.from({ length: 512 }, (_, i) => generateHouseHeraldry('estate_' + i));
  for (const [i, key] of ['shield', 'division', 'primaryCharge', 'layout'].entries()) {
    assert.deepEqual(new Set(specs.map(s => s[key])), new Set(catalogs[i].map(item => item.id ?? item)));
  }
  assert.deepEqual(new Set(specs.map(s => s.ornament)), new Set(['bordure', 'rivets', 'laurel', 'none']));
  const luminance = hex => {
    const [r, g, b] = hex.slice(1).match(/../g).map(pair => {
      const c = parseInt(pair, 16) / 255;
      return c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4;
    });
    return .2126 * r + .7152 * g + .0722 * b;
  };
  for (const s of specs) {
    assert.ok(Object.isFrozen(s));
    assert.equal(s.seed, hashSeed(s.id));
    assert.deepEqual(generateHouseHeraldry(s.id), s);
    assert.notEqual(s.primaryCharge, s.secondaryCharge);
    assert.notEqual(s.primaryColor, s.secondaryColor);
    assert.notEqual(s.chargeColor, s.chargeAccent);
    for (const metal of [s.chargeColor, s.chargeAccent]) {
      for (const field of [s.primaryColor, s.secondaryColor]) {
        assert.ok((luminance(metal) + .05) / (luminance(field) + .05) >= 4, s.id);
      }
    }
  }
});

test('crest SVG is self-contained, has stable scoped references and uses the assembled paths', () => {
  const seen = new Set();
  const counts = { single_grand: 1, chief_trio: 4, two_over_one: 3, quarterly_paired: 4, flanked_supporters: 3 };
  for (let i = 0; i < 96; i++) {
    const id = 'house_' + i;
    const spec = generateHouseHeraldry(id);
    const svg = houseCrestSvg(id);
    assert.equal(svg, houseCrestSvg(id));
    assert.match(svg, /^<svg viewBox="0 0 100 116" .*aria-hidden="true" class="pv-crest".*<\/svg>$/);
    assert.doesNotMatch(svg, /undefined|NaN|Infinity|<script|<image/);
    assert.ok(svg.includes(SHIELD_SHAPES.find(s => s.id === spec.shield).innerPath));
    assert.ok(svg.includes(HERALDIC_CHARGES.find(c => c.id === spec.primaryCharge).path));
    if (spec.layout !== 'single_grand') {
      assert.ok(svg.includes(HERALDIC_CHARGES.find(c => c.id === spec.secondaryCharge).path));
    }
    assert.ok(svg.split('<g transform=').length - 1 >= counts[spec.layout]);
    assert.equal(svg.match(/<g /g).length, svg.match(/<\/g>/g).length);
    const ids = [...svg.matchAll(/ id="([^"]+)"/g)].map(m => m[1]);
    assert.ok(ids.length >= 3 && svg.includes('<clipPath') && svg.includes('<linearGradient'));
    for (const name of ids) {
      assert.ok(!seen.has(name), name);
      seen.add(name);
    }
    assert.deepEqual(new Set([...svg.matchAll(/url\(#([^)]+)\)/g)].map(m => m[1])), new Set(ids));
  }
  const sized = houseCrestSvg('house_1', { size: 48, className: 'house "seal"' });
  assert.match(sized, /class="house &quot;seal&quot;" width="48"/);
  const legend = houseCrestSvg('house_1', { instanceId: 'legend' });
  const detail = houseCrestSvg('house_1', { instanceId: 'detail' });
  assert.equal(legend, houseCrestSvg('house_1', { instanceId: 'legend' }));
  for (const [, name] of legend.matchAll(/ id="([^"]+)"/g)) assert.ok(!detail.includes(name));
  assert.doesNotMatch(houseCrestSvg('"><script>'), /<script>/);
});

test('waiting states return ready: false cleanly', () => {
  for (const bad of [null, undefined, {}, { seat: { kind: 'lord' } }, { seat: 'lord', polities: [] }]) {
    const ctx = extractPlanetContext(bad);
    assert.equal(ctx.ready, false);
    assert.deepEqual(ctx.planets, []);
    assert.equal(ctx.allPlanetsById.size, 0);
    assert.deepEqual(ctx.nobles, []);
    assert.equal(ctx.noblesById.size, 0);
  }

  // Polity exists without is_player_lord -> ready: false
  const noPlayerLord = makeMockView();
  noPlayerLord.polities = noPlayerLord.polities.filter((p) => !p.is_player_lord);
  const ctxNoLord = extractPlanetContext(noPlayerLord);
  assert.equal(ctxNoLord.isLordSeat, true);
  assert.equal(ctxNoLord.ready, false);
  assert.equal(ctxNoLord.myPolity, null);
});

test('corp seat guard blocks planet and noble extraction for both object and string seat shapes', () => {
  for (const corpSeat of [{ kind: 'corp', corp_id: 'corp_0' }, 'corp']) {
    const ctx = extractPlanetContext(makeMockView({ seat: corpSeat }));
    assert.equal(ctx.isLordSeat, false);
    assert.equal(ctx.ready, false);
    assert.equal(ctx.myPolity, null);
    assert.equal(ctx.capitalPlanetId, null);
    assert.deepEqual(ctx.planets, []);
    assert.equal(ctx.allPlanetsById.size, 0);
    assert.deepEqual(ctx.nobles, []);
    assert.equal(ctx.noblesById.size, 0);
  }
});

test('extractPlanetContext sorts own planets, supports string lord seat, and resolves whole-planet governance', () => {
  const ctx = extractPlanetContext(makeMockView({ seat: 'lord' }));
  assert.equal(ctx.ready, true);
  assert.equal(ctx.isLordSeat, true);
  assert.equal(ctx.mapSeed, 'test827aa7');
  assert.equal(ctx.capitalPlanetId, 'pl_1');
  assert.equal(ctx.hasRealDistrictData, false);

  // Only own planets (excludes pl_unowned and rival pl_99)
  // Order: capital pl_1 -> operational pl_2 -> colony pl_3
  assert.deepEqual(ctx.planets.map((p) => p.id), ['pl_1', 'pl_2', 'pl_3']);

  const [cap, fief, col] = ctx.planets;
  assert.equal(cap.isCapital, true);
  assert.equal(cap.populationFormatted, '24.20亿');
  assert.equal(cap.populationUnitsFormatted, '2,420 POP');
  assert.equal(cap.governance.mode, 'direct_rule');
  assert.equal(cap.governance.house, null);
  assert.equal(cap.governance.governor, null);
  assert.equal(cap.economy.monthly_gdp, 12840.5);
  assert.equal(cap.firmCount, 2);

  assert.equal(fief.isCapital, false);
  assert.equal(fief.governance.mode, 'feudal_fief');
  assert.equal(fief.governance.house?.id, 'house_fief_2');
  assert.equal(fief.governance.house?.name, '澜沧伯爵府');
  assert.equal(fief.governance.due_bp, 2500);
  assert.equal(fief.governance.last_tax_remitted, 131.25);

  assert.equal(col.isCapital, false);
  assert.equal(col.stage.kind, 'colony');
  assert.equal(col.governance.mode, 'appointed_gov');
  assert.equal(col.governance.governor?.id, 'gov_7');
  assert.equal(col.governance.governor?.name, '沈清远');
});

test('allPlanetsById indexes charted planets, preserves ownership and normalizes deposits without mutating the projection', () => {
  const view = makeMockView();
  const [home, chart] = view.galaxy.systems;
  home.visibility = 'visible';
  chart.visibility = 'surveyed';
  const deposit = { id: 'd1', resource_id: 'ore', richness_bp: 12700, base_capacity: 21.75,
    remaining_reserve: 12500.125, concession_id: 'c7' };
  chart.planets[1].deposits = [{ ...deposit, infra_level: 2 }, { ...deposit, id: 'd2', concession_id: null }];
  const claimed = { owner_polity: 'empire_0', stage: 'claimed', habitable: true };
  home.planets.push({ ...claimed, id: 'target' }, { ...claimed, id: 'dry', habitable: false });
  chart.planets.push({ ...claimed, id: 'foreign', owner_polity: 'unknown' });
  for (const visibility of ['sensor', 'unexplored']) {
    view.galaxy.systems.push({ visibility, planets: [{ id: visibility }] });
  }
  const before = structuredClone(view);
  const { planets, allPlanetsById: all } = extractPlanetContext(view);
  assert.deepEqual(view, before);
  assert.ok(all instanceof Map);
  assert.deepEqual(new Set(all.keys()), new Set(['pl_1', 'pl_2', 'pl_3', 'pl_99', 'pl_unowned', 'target', 'dry', 'foreign']));
  assert.deepEqual(planets.map(p => p.id), ['pl_1', 'pl_2', 'pl_3', 'dry', 'target']);
  for (const p of planets) {
    assert.equal(p, all.get(p.id));
    assert.equal(p.isOwned, true);
    assert.equal(p.ownerPolityName, '苍狼星域帝国');
  }
  assert.deepEqual([...all.values()].filter(p => p.canColonize).map(p => p.id), ['target']);
  assert.equal(all.get('pl_1').systemVisibility, 'visible');
  assert.equal(all.get('pl_99').systemVisibility, 'surveyed');
  assert.equal(all.get('pl_99').isOwned, false);
  assert.equal(all.get('pl_99').ownerPolityId, 'rival_1');
  assert.equal(all.get('pl_99').ownerPolityName, '红曜联邦');
  assert.equal(all.get('foreign').ownerPolityName, null);
  assert.equal(all.get('pl_unowned').ownerPolityId, null);
  assert.equal(all.get('pl_unowned').ownerPolityName, null);
  assert.deepEqual(all.get('pl_unowned').deposits, [deposit, { ...deposit, id: 'd2', concession_id: null }]);
  assert.deepEqual(all.get('pl_99').deposits, []);
});

test('capital vs non-capital district gating and real empty state when demoMode is false', () => {
  const ctx = extractPlanetContext(makeMockView());
  const [cap, nonCap] = ctx.planets;

  // Non-capital is ALWAYS disabled even if demoMode: true
  const nonCapOff = getCapitalDistricts({ planet: nonCap, context: ctx, demoMode: false });
  const nonCapOn = getCapitalDistricts({ planet: nonCap, context: ctx, demoMode: true, demoScenarioId: 'baseline' });
  for (const res of [nonCapOff, nonCapOn]) {
    assert.equal(res.mode, 'disabled');
    assert.deepEqual(res.districts, []);
    assert.deepEqual(res.legend, []);
    assert.equal(res.scenario, null);
    assert.equal(res.note, '非首都星球仅显示整体治理与公开信息，不展示家族分区图层。');
  }

  // Capital with demoMode: false -> real empty state
  const capEmpty = getCapitalDistricts({ planet: cap, context: ctx, demoMode: false });
  assert.equal(capEmpty.mode, 'empty');
  assert.deepEqual(capEmpty.districts, []);
  assert.deepEqual(capEmpty.legend, []);
  assert.equal(capEmpty.note, '暂无地块数据');

  // Capital with future backend capital_districts when demoMode: false -> real mode
  const viewWithReal = makeMockView({
    capitalDistricts: [
      { id: 'real_01', name: '御前核心区', kind: 'noble', house_id: 'estate_empire_0_0' },
      { id: 'real_02', name: '市民坊', kind: 'smallholder' },
    ],
  });
  const ctxReal = extractPlanetContext(viewWithReal);
  assert.equal(ctxReal.hasRealDistrictData, true);
  const capReal = getCapitalDistricts({ planet: ctxReal.planets[0], context: ctxReal, demoMode: false });
  assert.equal(capReal.mode, 'real');
  assert.equal(capReal.districts.length, 2);
  assert.equal(capReal.districts[0].isDemo, false);
  assert.equal(capReal.districts[0].displayOwner, '苍栎家族');
  assert.equal(capReal.districts[0].color, houseCrestColor('estate_empire_0_0'));
  assert.equal(capReal.districts[1].houseId, null);
  const missing = getCapitalDistricts({ planet: { isCapital: true, capital_districts: [{ kind: 'noble' }] } });
  assert.ok(!missing.districts[0].houseId);
});

test('Rust regions align with all 12 slots without assigning owners or changing the family ledger', () => {
  const view = makeMockView();
  const surface = makeSurface();
  view.galaxy.systems[0].planets[1].surface = surface;
  const context = extractPlanetContext(view);
  const planet = context.planets[0];
  const empty = getCapitalDistricts({ planet, context });
  assert.equal(empty.note, '暂无地块数据');
  assert.deepEqual(empty.districts, []);
  for (const { id: demoScenarioId } of DEMO_SCENARIOS) {
    const opts = { context, planet, demoScenarioId, demoMode: true };
    const demo = getCapitalDistricts(opts);
    const legacy = getCapitalDistricts({ ...opts, planet: { ...planet, surface: null } });
    assert.deepEqual(demo.legend, legacy.legend);
    for (const [i, d] of demo.districts.entries()) {
      const r = surface.regions[i];
      assert.deepEqual(d, {
        ...legacy.districts[i], seedLat: r.seed_lat_mrad / 1000, seedLon: r.seed_lon_mrad / 1000,
        region: {
          id: r.id, name: r.name, terrain: r.terrain, terrainLabel: terrainLabel(r.terrain),
          tempDeciC: r.temp_deci_c, tempFormatted: fmtTempDeciC(r.temp_deci_c),
          moistureBp: r.moisture_bp, elevationBp: r.elevation_bp, agriModBp: r.agri_mod_bp,
          urbanModBp: r.urban_mod_bp, mineralModBp: r.mineral_mod_bp,
        },
      });
      const detail = resolveDistrictDetail(d, context);
      const oldDetail = resolveDistrictDetail(legacy.districts[i], context);
      assert.equal(oldDetail.region, null);
      assert.deepEqual(detail, { ...oldDetail, region: d.region });
      if (d.kind === 'noble') {
        assert.equal(detail.incomeItems.length, 7);
        assert.equal(detail.incomeItems.find(it => it.key === 'tribute').isExpense, true);
        if (detail.isLiveNoble) {
          assert.equal(detail.incomeScopeLabel, '全家族月收入');
          assert.equal(detail.house.monthly_income, context.noblesById.get(d.houseId).monthly_income);
        }
      } else {
        assert.equal(detail.house, null);
        assert.equal(detail.incomeItems, undefined);
      }
    }
  }
});

test('real districts keep their identity and use supplied coordinates if the region array is incomplete', () => {
  const view = makeMockView({ capitalDistricts: [
    { id: 'real_01', kind: 'noble', house_id: 'estate_empire_0_0', seed_lat: 0, seed_lon: 1 },
    { id: 'real_02', kind: 'smallholder' },
  ] });
  const surface = makeSurface();
  view.galaxy.systems[0].planets[1].surface = surface;
  const context = extractPlanetContext(view);
  const planet = context.planets[0];
  const real = getCapitalDistricts({ planet, context });
  assert.equal(real.mode, 'real');
  assert.deepEqual(real.districts.map(d => d.id), ['real_01', 'real_02']);
  assert.equal(real.districts[0].seedLon, -3.142);
  assert.equal(resolveDistrictDetail(real.districts[0], context).region.terrainLabel, '浅海港湾');
  assert.equal(resolveDistrictDetail(real.districts[1], context).region.terrainLabel, '褶皱山脉');
  const incomplete = { ...surface, regions: surface.regions.slice(1) };
  const partial = getCapitalDistricts({ planet: { ...planet, surface: incomplete }, context });
  assert.equal(partial.districts[0].seedLat, 0);
  assert.equal(partial.districts[0].seedLon, 1);
  assert.ok(partial.districts.every(d => d.region === null));
});

test('all 3 demo scenarios: fixed spherical geometry, shrinking house, variable smallholder, rising house', () => {
  assert.deepEqual(
    DEMO_SCENARIOS.map((s) => s.id),
    ['baseline', 'shrink_smallholder', 'new_house'],
  );

  const ctx = extractPlanetContext(makeMockView());
  const cap = ctx.planets[0];

  const base = getCapitalDistricts({ planet: cap, context: ctx, demoMode: true, demoScenarioId: 'baseline' });
  const shrink = getCapitalDistricts({ planet: cap, context: ctx, demoMode: true, demoScenarioId: 'shrink_smallholder' });
  const rising = getCapitalDistricts({ planet: cap, context: ctx, demoMode: true, demoScenarioId: 'new_house' });

  for (const res of [base, shrink, rising]) {
    assert.equal(res.mode, 'demo');
    assert.equal(res.districts.length, 12);
    assert.equal(res.note, '本地分区演示（非真实存档地块权属，不会写回存档）');
    assert.deepEqual(
      res.districts.map((d) => d.id),
      Array.from({ length: 12 }, (_, i) => `cap_d${String(i + 1).padStart(2, '0')}`),
    );
    const legendTotal = res.legend.reduce((acc, item) => acc + item.districtCount, 0);
    assert.equal(legendTotal, 12);
    for (const d of res.districts) {
      assert.equal(d.isDemo, true);
      assert.equal(d.demoTag, '分区演示');
      assert.ok(d.seedLat >= -Math.PI / 2 && d.seedLat <= Math.PI / 2);
      assert.ok(d.seedLon >= -Math.PI && d.seedLon <= Math.PI);
    }
  }

  // Coordinates are fixed Fibonacci-sphere seeds (identical across scenarios & wealth changes)
  const coordsBase = base.districts.map((d) => [d.seedLat, d.seedLon]);
  assert.deepEqual(shrink.districts.map((d) => [d.seedLat, d.seedLon]), coordsBase);
  assert.deepEqual(rising.districts.map((d) => [d.seedLat, d.seedLon]), coordsBase);

  const richerView = makeMockView();
  richerView.fiscal.exchange.nobles[0].net_worth = 9999999;
  const ctxRich = extractPlanetContext(richerView);
  const baseRich = getCapitalDistricts({ planet: ctxRich.planets[0], context: ctxRich, demoMode: true, demoScenarioId: 'baseline' });
  assert.deepEqual(baseRich.districts.map((d) => [d.seedLat, d.seedLon]), coordsBase);

  const countBy = (res, pred) => res.districts.filter(pred).length;

  // Baseline: n0=5, n1=4, smallholder=2, unassigned=1
  const n0Id = 'estate_empire_0_0';
  const n1Id = 'estate_empire_0_1';
  assert.equal(countBy(base, (d) => d.houseId === n0Id), 5);
  assert.equal(countBy(base, (d) => d.houseId === n1Id), 4);
  assert.equal(countBy(base, (d) => d.kind === 'smallholder'), 2);
  assert.equal(countBy(base, (d) => d.kind === 'unassigned'), 1);

  // Shrink scenario: n0 shrinks 5 -> 2, smallholder expands 2 -> 5
  assert.equal(countBy(shrink, (d) => d.houseId === n0Id), 2);
  assert.equal(countBy(shrink, (d) => d.kind === 'smallholder'), 5);
  assert.equal(countBy(shrink, (d) => d.kind === 'unassigned'), 1);

  // New house scenario with 2 real nobles: introduces demo_house_rising ('星澜新贵家族') with 3 districts
  const risingDistricts = rising.districts.filter((d) => d.houseId === 'demo_house_rising');
  assert.equal(risingDistricts.length, 3);
  assert.equal(risingDistricts[0].displayOwner, '星澜新贵家族');
  assert.equal(risingDistricts[0].houseIsDemoSample, true);
  assert.equal(countBy(rising, (d) => d.houseId === n0Id), 3);
  assert.equal(countBy(rising, (d) => d.houseId === n1Id), 2);
  assert.equal(countBy(rising, (d) => d.kind === 'smallholder'), 3);

  // New house scenario with >=3 real nobles: binds rising slot to real context.nobles[2]
  const view3 = makeMockView();
  view3.fiscal.exchange.nobles.push({
    id: 'estate_empire_0_2',
    name: '玄衡家族',
    rank: '子爵',
    generation: 1,
    planet: null,
    net_worth: 2900,
    cash: 900,
    monthly_income: 110,
    urban: 60,
    farm: 20,
    tribute: 10,
    dividend: 15,
    royalty: 5,
    business: 20,
    parcel_income: 0,
    firm_count: 1,
    land_value: 2000,
    shares: 50,
    history: [100, 110],
    detail: '新受册封家族',
  });
  const ctx3 = extractPlanetContext(view3);
  const rising3 = getCapitalDistricts({ planet: ctx3.planets[0], context: ctx3, demoMode: true, demoScenarioId: 'new_house' });
  const liveRising = rising3.districts.filter((d) => d.houseId === 'estate_empire_0_2');
  assert.equal(liveRising.length, 3);
  assert.equal(liveRising[0].displayOwner, '玄衡家族');
  assert.equal(liveRising[0].houseIsDemoSample, false);

  // Unknown scenario falls back safely to baseline
  const fallbackRes = getCapitalDistricts({ planet: cap, context: ctx, demoMode: true, demoScenarioId: 'nonexistent' });
  assert.equal(fallbackRes.scenario.id, 'baseline');
});

test('neutral districts NEVER fabricate a noble house and carry hatch/dots styling', () => {
  const ctx = extractPlanetContext(makeMockView());
  const demo = getCapitalDistricts({ planet: ctx.planets[0], context: ctx, demoMode: true, demoScenarioId: 'baseline' });

  const sh = demo.districts.find((d) => d.kind === 'smallholder');
  const un = demo.districts.find((d) => d.kind === 'unassigned');
  assert.ok(sh && un);

  assert.equal(sh.houseId, null);
  assert.equal(sh.displayOwner, '小业主区域');
  assert.equal(sh.color, '#7c8b95');
  assert.equal(sh.pattern, 'hatch');

  assert.equal(un.houseId, null);
  assert.equal(un.displayOwner, '未归属区域');
  assert.equal(un.color, '#4e5c66');
  assert.equal(un.pattern, 'dots');

  const shDetail = resolveDistrictDetail(sh, ctx);
  assert.equal(shDetail.kind, 'smallholder');
  assert.equal(shDetail.house, null);
  assert.equal(shDetail.ownerLabel, '小业主区域');
  assert.ok(shDetail.description.length > 0);

  const unDetail = resolveDistrictDetail(un, ctx);
  assert.equal(unDetail.kind, 'unassigned');
  assert.equal(unDetail.house, null);
  assert.equal(unDetail.ownerLabel, '未归属区域');
  assert.ok(unDetail.description.length > 0);
});

test('noble lookup matches strictly by id (never planet name), preserves backend monthly_income without double-subtracting tribute, and labels 全家族月收入', () => {
  // Two houses sharing the exact same planet display name, plus sentinel monthly_income
  const view = makeMockView({
    nobles: [
      {
        id: 'noble_id_A',
        name: '甲氏公爵府',
        rank: '公爵',
        generation: 4,
        planet: '苍狼星港主星',
        net_worth: 9100,
        cash: 3200,
        // Intentionally distinct sentinel (e.g. backend rounded/adjusted) to prove ZERO recomputation
        monthly_income: 400.75,
        urban: 250,
        farm: 100,
        tribute: 80,
        dividend: 40,
        royalty: 30,
        business: 50,
        parcel_income: 10.75,
        firm_count: 5,
        land_value: 5900,
        shares: 300,
        history: [350, 380, 400.75],
        detail: '甲氏家族详情',
      },
      {
        id: 'noble_id_B',
        name: '乙氏侯爵府',
        rank: '侯爵',
        generation: 2,
        planet: '苍狼星港主星', // Same display planet name as noble_id_A!
        net_worth: 4400,
        cash: 1100,
        monthly_income: 185,
        urban: 120,
        farm: 40,
        tribute: 35,
        dividend: 20,
        royalty: 10,
        business: 25,
        parcel_income: 5,
        firm_count: 2,
        land_value: 3300,
        shares: 90,
        history: [170, 185],
        detail: '乙氏家族详情',
      },
    ],
  });

  const ctx = extractPlanetContext(view);
  const demo = getCapitalDistricts({ planet: ctx.planets[0], context: ctx, demoMode: true, demoScenarioId: 'baseline' });
  const distA = demo.districts.find((d) => d.houseId === 'noble_id_A');
  const distB = demo.districts.find((d) => d.houseId === 'noble_id_B');
  assert.ok(distA && distB);

  const detA = resolveDistrictDetail(distA, ctx);
  const detB = resolveDistrictDetail(distB, ctx);

  assert.equal(detA.kind, 'noble');
  assert.equal(detA.isLiveNoble, true);
  assert.equal(detA.houseIsDemoSample, false);
  assert.equal(detA.incomeScopeLabel, '全家族月收入');
  assert.equal(detA.house.id, 'noble_id_A');
  assert.equal(detA.house.name, '甲氏公爵府');
  // Backend monthly_income preserved verbatim (NOT 400.75 - 80 = 320.75!)
  assert.equal(detA.house.monthly_income, 400.75);

  assert.equal(detB.house.id, 'noble_id_B');
  assert.equal(detB.house.name, '乙氏侯爵府');
  assert.equal(detB.house.monthly_income, 185);

  // All 7 required income breakdown items, with tribute flagged as expense
  assert.deepEqual(
    detA.incomeItems.map((it) => [it.key, it.label, it.value, it.isExpense]),
    [
      ['urban', '城市租金', 250, false],
      ['farm', '农租', 100, false],
      ['tribute', '贡赋 · 支出', 80, true],
      ['dividend', '股息', 40, false],
      ['royalty', '税收权收益', 30, false],
      ['business', '属地企业收益', 50, false],
      ['parcel_income', '地块净分账', 10.75, false],
    ],
  );

  // Verify live 30-day refresh updates detail while keeping district & house color stable
  const viewMonthLater = makeMockView({
    day: 45,
    date: '2200-02-16',
    nobles: [
      {
        ...view.fiscal.exchange.nobles[0],
        net_worth: 9520,
        monthly_income: 432.5,
        history: [350, 380, 400.75, 432.5],
      },
      view.fiscal.exchange.nobles[1],
    ],
  });
  const ctxLater = extractPlanetContext(viewMonthLater);
  const demoLater = getCapitalDistricts({ planet: ctxLater.planets[0], context: ctxLater, demoMode: true, demoScenarioId: 'baseline' });
  const distALater = demoLater.districts.find((d) => d.id === distA.id);
  const detALater = resolveDistrictDetail(distALater, ctxLater);

  assert.equal(distALater.color, distA.color);
  assert.equal(detALater.house.net_worth, 9520);
  assert.equal(detALater.house.monthly_income, 432.5);
  assert.deepEqual(detALater.house.history, [350, 380, 400.75, 432.5]);

  // Verify demo sample house in new_house scenario gets explicit demo incomeScopeLabel
  const demoRising = getCapitalDistricts({ planet: ctx.planets[0], context: ctx, demoMode: true, demoScenarioId: 'new_house' });
  const risingDist = demoRising.districts.find((d) => d.houseId === 'demo_house_rising');
  const risingDet = resolveDistrictDetail(risingDist, ctx);
  assert.equal(risingDet.isLiveNoble, false);
  assert.equal(risingDet.houseIsDemoSample, true);
  assert.equal(risingDet.incomeScopeLabel, '全家族月收入（演示样例）');
  assert.equal(risingDet.house.name, '星澜新贵家族');
  assert.equal(risingDet.incomeItems.length, 7);
});
