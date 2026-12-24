// Planet heraldry. Both renderers use the same vector artwork in shield coordinates.
// Keep the seed helpers here so the standalone generator has no import cycle.
/** Deterministic FNV-1a 32-bit unsigned hash. */
export function hashSeed(str) {
  let h = 2166136261 >>> 0;
  const s = String(str ?? '');
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h >>> 0;
}

/** Deterministic Mulberry32 PRNG seeded from a string or integer, returning [0, 1). */
export function seededPrng(seedStr) {
  let a = typeof seedStr === 'number' && Number.isFinite(seedStr)
    ? (seedStr >>> 0)
    : hashSeed(seedStr);
  return function nextRandom() {
    a = (a + 0x6D2B79F5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const catalog = entries => Object.freeze(entries.map(entry => Object.freeze(entry)));

export const SHIELD_SHAPES = catalog([
  {
    id: 'heater',
    path: 'M5 6Q50 12 95 6V47Q95 89 50 112Q5 89 5 47Z',
    innerPath: 'M10 12Q50 17 90 12V47Q90 85 50 106Q10 85 10 47Z',
  }, {
    id: 'gothic',
    path: 'M4 4Q27 20 50 4Q73 20 96 4L93 57C90 89 64 92 50 113C36 92 10 89 7 57Z',
    innerPath: 'M10 14Q30 23 50 10Q70 23 90 14L88 56C85 84 64 86 50 105C36 86 15 84 12 56Z',
  }, {
    id: 'baroque',
    path: 'M50 3C68 18 83 0 96 17Q81 28 96 47L91 52Q99 83 74 91Q57 93 50 112Q43 93 26 91Q1 83 9 52L4 47Q19 28 4 17C17 0 32 18 50 3Z',
    innerPath: 'M50 10C65 20 80 9 88 18Q77 31 89 46L85 50Q94 79 72 86Q58 88 50 101Q42 88 28 86Q6 79 15 50L11 46Q23 31 12 18C20 9 35 20 50 10Z',
  }, {
    id: 'pavise',
    path: 'M4 13L14 5H86L96 13V81L87 94L50 110L13 94L4 81Z',
    innerPath: 'M9 16L16 10H84L91 16V79L84 90L50 104L16 90L9 79Z',
  }, {
    id: 'roundel',
    path: 'M50 11A47 47 0 1 1 50 105A47 47 0 1 1 50 11Z',
    innerPath: 'M50 16A42 42 0 1 1 50 100A42 42 0 1 1 50 16Z',
  }, {
    id: 'lozenge',
    path: 'M50 3L96 49L87 68L50 113L13 68L4 49Z',
    innerPath: 'M50 11L90 50L83 65L50 105L17 65L10 50Z',
  },
]);

const DIVISIONS = Object.freeze({
  solid: '',
  per_pale: 'M50 0H100V116H50Z',
  per_fess: 'M0 54H100V116H0Z',
  quarterly: 'M50 0H100V54H50ZM0 54H50V116H0Z',
  per_bend: 'M0 0L100 108V116H0Z',
  chevron: 'M0 69L50 31L100 69V94L50 56L0 94Z',
  cross: 'M40 0H60V43H100V63H60V116H40V63H0V43H40Z',
  saltire: 'M0 13V0H13L50 39L87 0H100V13L63 53L100 93V116L50 67L0 116V93L37 53Z',
  chief: 'M0 0H100V39H0Z',
});
export const FIELD_DIVISIONS = Object.freeze(Object.keys(DIVISIONS));

// A cut silhouette, optional inlay, raised relief and engraved lines, all SVG paths.
// The even-odd rule cuts open the bows, windows and orbital rings.
export const HERALDIC_CHARGES = catalog([
  {
    id: 'aquila',
    path: 'M46 34L38 24L28 26L31 18L41 15L48 19L50 26L52 19L59 15L69 18L72 26L62 24L54 34L63 37L73 23L97 6L94 24L78 34L96 28L92 42L74 46L91 47L85 59L67 54L78 65L69 68L58 55L57 64L68 77L79 74L75 84L65 84L54 72L64 90L50 97L36 90L46 72L35 84L25 84L21 74L32 77L43 64L42 55L31 68L22 65L33 54L15 59L9 47L26 46L8 42L4 28L22 34L6 24L3 6L27 23L37 37Z',
    accent: 'M38 40H62V51Q61 62 50 67Q39 62 38 51ZM43 4L50 9L57 4L55 13H45Z',
    detail: 'M19 28L34 42L24 41M81 28L66 42L76 41M50 46V58M45 51H55M50 76V87',
  }, {
    id: 'crown',
    path: 'M4 29L24 46L26 18L41 42L50 6L59 42L74 18L76 46L96 29L84 72H16ZM15 77H85L88 90H12Z',
    accent: 'M50 45L60 57L50 69L40 57ZM24 53L32 59L28 66L21 60ZM76 53L68 59L72 66L79 60Z',
    detail: 'M21 83H79M50 53V60',
  }, {
    id: 'lion',
    path: 'M18 15L30 14L37 7L47 10L54 5L53 17L64 25L57 26L64 39L56 36L62 50L55 47L65 64Q73 62 70 51C62 31 86 35 78 23L71 25Q66 10 84 6L81 13L91 11Q86 18 90 24Q95 36 81 42Q74 45 80 56Q85 72 70 76L77 84L74 95H52L55 88L65 85L49 72L42 80L32 79L28 91H7L10 84L19 81L25 68L39 65L36 54L25 61L15 53L7 54L5 42L16 44L23 50L33 39L21 38L13 30L7 32L5 20L16 22L24 29L39 29L34 23L21 25Z',
    accent: 'M42 32L51 26L48 39L54 44L44 55L45 45L38 48Z',
    detail: 'M32 16L37 15M25 72L36 72M59 68L67 73M41 21L46 18',
  }, {
    id: 'sunburst',
    path: 'M50 2L59 27L84 16L73 41L98 50L73 59L84 84L59 73L50 98L41 73L16 84L27 59L2 50L27 41L16 16L41 27Z',
    accent: 'M50 29A21 21 0 1 1 50 71A21 21 0 1 1 50 29Z',
    detail: 'M50 36L53 47L64 50L53 53L50 64L47 53L36 50L47 47Z',
  }, {
    id: 'swords',
    path: 'M4 4L23 10L75 62L62 75L10 23ZM56 77L77 56L84 62L77 70L94 86L86 94L70 77L62 84Z',
    accent: 'M96 4L77 10L25 62L38 75L90 23ZM44 77L23 56L16 62L23 70L6 86L14 94L30 77L38 84Z',
    detail: 'M18 18L40 40M60 60L66 66M82 18L34 66',
  }, {
    id: 'tower',
    path: 'M14 8H30V21H42V8H58V21H70V8H86V34L77 41L82 81H89V94H58V76A8 8 0 0 0 42 76V94H11V81H18L23 41L14 34ZM44 45H56V59H44Z',
    accent: 'M15 31H85L77 40H23ZM11 82H35V93H11ZM65 82H89V93H65Z',
    detail: 'M24 54H36M64 54H76M21 68H35M65 68H79M30 55V68M70 55V68',
  }, {
    id: 'fleur',
    path: 'M50 2C28 27 38 37 44 59H39C34 16 0 28 6 51Q9 62 19 63C13 46 33 43 33 62L35 70L19 80Q34 86 44 73L40 87L50 98L60 87L56 73Q66 86 81 80L65 70L67 62C67 43 87 46 81 63Q91 62 94 51C100 28 66 16 61 59H56C62 37 72 27 50 2Z',
    accent: 'M27 59H73L70 70H30Z',
    detail: 'M50 21V51M50 76V86',
  }, {
    id: 'astrolabe',
    path: 'M50 10A40 40 0 1 1 50 90A40 40 0 1 1 50 10ZM50 19A31 31 0 1 1 50 81A31 31 0 1 1 50 19ZM45 1H55V10H45ZM45 90H55V99H45Z',
    accent: 'M50 20L57 43L81 50L57 57L50 80L43 57L19 50L43 43Z',
    relief: 'M4 76Q0 65 23 45L19 57Q8 69 13 71Q23 77 61 54Q103 26 82 28L76 21Q95 16 97 26Q101 39 65 62Q13 94 4 76Z',
  }, {
    id: 'crescent_star',
    path: 'M68 8C-2 5 22 101 93 64C78 101 22 107 7 63C-6 24 34 -5 68 8Z',
    accent: 'M67 12L75 31L96 32L80 46L85 66L67 55L49 66L54 46L38 32L59 31Z',
    detail: 'M14 54Q18 75 41 83',
  }, {
    id: 'key',
    path: 'M14 82L49 47A22 22 0 0 1 60 11Q70 -2 82 9Q99 10 93 28Q99 42 83 48Q75 60 61 59L47 73L58 84L48 94L41 87L36 92L26 82L20 88L11 96L4 89ZM59 33L72 20L81 29L68 42Z',
    accent: 'M39 48L47 40L68 61L60 69Z',
    detail: 'M16 84L46 54M74 14L79 16',
  }, {
    id: 'anchor',
    path: 'M43 33A16 16 0 1 1 57 33V42H79V53H57V78Q72 75 79 63L71 61L95 51L91 77L86 71Q75 89 50 97Q25 89 14 71L9 77L5 51L29 61L21 63Q28 75 43 78V53H21V42H43ZM50 11A7 7 0 1 0 50 25A7 7 0 1 0 50 11Z',
    accent: 'M18 41H82V53H18Z',
    detail: 'M50 59V84M36 47H64',
  }, {
    id: 'antlers',
    path: 'M45 67L26 55Q3 46 4 18L15 35L20 34Q13 19 22 3Q21 23 33 34L37 20Q45 34 34 44L50 59L66 44Q55 34 63 20L67 34Q79 23 78 3Q87 19 80 34L85 35L96 18Q97 46 74 55L55 67L56 82L70 88V95H30V88L44 82Z',
    accent: 'M36 37L34 13L44 23L50 5L56 23L66 13L64 37ZM25 58Q50 73 75 58Q66 79 50 79Q34 79 25 58Z',
    detail: 'M42 31H58M37 68Q50 76 63 68',
  },
]);

export const HERALDIC_LAYOUTS = Object.freeze([
  'single_grand', 'chief_trio', 'two_over_one', 'quarterly_paired', 'flanked_supporters',
]);

// Deep enamel, its brighter map tint, and complementary counterfields.
// Use the brighter tint for the reflected light at the top of the shield too.
const ENAMELS = [
  ['#8c4b1e', '#df8b37', [1, 5, 7]],
  ['#1e4d8c', '#4d90ea', [6, 0, 7]],
  ['#176673', '#25bbc9', [5, 3, 7]],
  ['#73223f', '#ce5185', [2, 0, 4]],
  ['#19614d', '#30b37d', [3, 0, 7]],
  ['#562b78', '#a06be1', [4, 0, 2]],
  ['#982034', '#e44857', [7, 1, 4]],
  ['#252d3d', '#7186ad', [0, 2, 6]],
];
const [GOLD, SILVER, COPPER, CELESTE] = ['#f2ca6b', '#e8f0f8', '#eba373', '#9ce2f2'];
const METALS = [GOLD, SILVER, COPPER, CELESTE];
const INK = '#0b111a';
const ORNAMENTS = ['bordure', 'rivets', 'laurel', 'none'];

export function generateHouseHeraldry(houseId, options = {}) {
  const id = String(houseId ?? 'house');
  const seed = hashSeed(id);
  const random = seededPrng(seed);
  const pick = list => list[Math.floor(random() * list.length)];
  // Use different windows of the hash for the identifying features. In particular,
  // the low three bits cycle through distinct enamels for adjacent numeric suffixes.
  const [primaryColor, , counters] = ENAMELS[seed % ENAMELS.length];
  const secondaryColor = ENAMELS[pick(counters)][0];
  const shield = SHIELD_SHAPES.find(s => s.id === options.shield)?.id
    ?? SHIELD_SHAPES[((seed >>> 5) + 1) % SHIELD_SHAPES.length].id;
  const division = FIELD_DIVISIONS.includes(options.division) ? options.division
    : FIELD_DIVISIONS[(seed >>> 12) % FIELD_DIVISIONS.length];
  const layout = HERALDIC_LAYOUTS.includes(options.layout) ? options.layout
    : division === 'quarterly' ? 'quarterly_paired'
    : division === 'chief' ? 'chief_trio'
    : pick(['two_over_one', 'flanked_supporters', 'single_grand', 'single_grand']);
  const primaryCharge = HERALDIC_CHARGES.find(c => c.id === options.primaryCharge)?.id
    ?? HERALDIC_CHARGES[(seed >>> 8) % HERALDIC_CHARGES.length].id;
  const secondaryCharge = pick(HERALDIC_CHARGES.filter(c => c.id !== primaryCharge)).id;
  // Copper needs the darker enamels. Keep both metals above 4:1 on both fields.
  const metals = METALS.filter(m => m !== COPPER ||
    [primaryColor, secondaryColor].every(c => ['#1e4d8c', '#562b78', '#73223f', '#252d3d'].includes(c)));
  const chargeColor = pick(metals);
  const chargeAccent = pick(metals.filter(m => m !== chargeColor));
  const trimColor = pick([GOLD, GOLD, SILVER, COPPER]);
  const ornament = ORNAMENTS.includes(options.ornament) ? options.ornament : pick(ORNAMENTS);
  return Object.freeze({
    id, seed, shield, division, layout, primaryColor, secondaryColor, chargeColor, chargeAccent,
    trimColor, primaryCharge, secondaryCharge, ornament,
  });
}

function mapTint(primary) {
  return ENAMELS.find(([color]) => color === primary)[1];
}

export function houseCrestColor(houseId) {
  return mapTint(generateHouseHeraldry(houseId).primaryColor);
}

const STAR = { path: 'M50 2L63 35L98 37L71 60L80 96L50 75L20 96L29 60L2 37L37 35Z' };
const LAUREL = 'M11 51Q13 73 36 88Q18 71 11 51ZM16 66Q8 65 8 56Q15 58 16 66ZM19 72Q14 62 21 57Q24 65 19 72ZM25 80Q13 79 12 71Q20 71 25 80ZM28 82Q22 71 28 67Q33 76 28 82ZM36 89Q25 92 22 84Q31 82 36 89Z';

// Placements are optical centers + full design width. Pull the foot of each
// composition inward to follow the taper, especially on the ceremonial kite.
function placements(spec) {
  const primary = HERALDIC_CHARGES.find(c => c.id === spec.primaryCharge);
  const secondary = HERALDIC_CHARGES.find(c => c.id === spec.secondaryCharge);
  const kite = spec.shield === 'lozenge';
  const round = spec.shield === 'roundel';
  const y = round || kite ? 58 : 52;
  const main = (x, y, size) => [primary, x, y, size, false];
  const minor = (x, y, size) => [secondary, x, y, size, true];
  switch (spec.layout) {
    case 'chief_trio': {
      const dx = kite ? 13 : round ? 17 : 22;
      const top = kite ? 36 : round ? 32 : 27;
      const size = kite ? 12 : round ? 15 : 18;
      return [minor(50-dx, top, size), minor(50, top, size), minor(50+dx, top, size),
        main(50, kite ? 63 : 64, kite ? 35 : 46)];
    }
    case 'two_over_one': {
      const dx = kite ? 13 : 17;
      const top = kite ? 46 : round ? 44 : 37;
      const size = kite ? 23 : 30;
      return [main(50-dx, top, size), main(50+dx, top, size), minor(50, top+31, size)];
    }
    case 'quarterly_paired': {
      const dx = kite ? 11 : 16;
      const top = kite ? 43 : round ? 40 : 36;
      const size = kite ? 20 : 28;
      return [main(50-dx, top, size), minor(50+dx, top, size),
        minor(52-dx, 70, size-2), main(48+dx, 70, size-2)];
    }
    case 'flanked_supporters':
      return kite ? [minor(25, 53, 13), main(50, y, 34), minor(75, 53, 13)]
        : [minor(22, y, 16), main(50, y, 39), minor(78, y, 16)];
    default: {
      if (spec.seed & 1) return [main(50, y, kite ? 49 : 63)];
      const accent = spec.seed & 2 ? STAR : HERALDIC_CHARGES.find(c => c.id === 'crown');
      return [[accent, 50, kite || round ? 29 : 24, 14, true],
        main(50, kite || round ? 62 : 59, kite ? 42 : 54)];
    }
  }
}

// Gradients use the local coordinates of the shield or the individual charge.
function finishes(spec) {
  const trim = spec.trimColor;
  return {
    metal: { line: [24, 0, 67, 100], stops: [
      [0, '#ffffff'], [.24, spec.chargeColor], [.39, '#fff9df'],
      [.56, spec.chargeColor], [.88, spec.chargeColor], [1, '#fff5da'],
    ] },
    frame: { line: [12, 4, 78, 111], stops: [
      [0, '#fff9d8'], [.16, trim], [.32, '#8d6843'], [.46, '#fffbe6'],
      [.59, trim], [.8, '#795334'], [.94, trim], [1, '#fff2c1'],
    ] },
    enamel: { line: [50, 9, 50, 106], stops: [
      [0, mapTint(spec.primaryColor), .46], [.32, '#ffffff', .03],
      [.55, INK, .04], [1, INK, .52],
    ] },
    shade: { radial: [50, 48, 52], stops: [[0, INK, 0], [.6, INK, 0], [1, INK, .39]] },
    gloss: { line: [38, 10, 52, 65], stops: [[0, '#ffffff', .28], [1, '#ffffff', 0]] },
  };
}

// A single drawing order for the two backends. Only the shield rim lies outside
// the clipping path. Each charge gets its own normalized 100-unit coordinate box.
function paintShield(spec, shape, { path, clip, restore, transform }) {
  const { primaryColor, secondaryColor, chargeAccent, trimColor } = spec;
  path(shape.path, 'frame', INK, 2.6);
  path(shape.path, null, '#fff2bf', .85, .85);
  clip(shape.innerPath);
  path(shape.innerPath, primaryColor);
  const division = DIVISIONS[spec.division];
  if (division) path(division, secondaryColor, trimColor, 1.2);
  path(shape.innerPath, 'enamel');
  path(shape.innerPath, 'shade');
  if (spec.ornament === 'bordure') {
    path(shape.innerPath, null, INK, 11, .48);
    path(shape.innerPath, null, trimColor, 8, .82);
    path(shape.innerPath, null, primaryColor, 5);
  } else if (spec.ornament === 'laurel') {
    const kite = shape.id === 'lozenge';
    for (const sign of [1, -1]) {
      const inset = kite ? 11 : 0;
      transform(sign === 1 ? inset : 100 - inset, kite ? 10 : 0,
        sign * (kite ? .85 : 1), kite ? .87 : 1);
      path(LAUREL, trimColor, INK, .6, .85);
      restore();
    }
  }
  for (const [art, x, y, size, minor] of placements(spec)) {
    const metal = minor ? chargeAccent : 'metal';
    const inlay = minor ? 'metal' : chargeAccent;
    transform(x - size / 2, y - size / 2, size / 100, size / 100);
    path(art.path, metal, INK, size < 30 ? 7 : 4.6);
    if (art.accent) path(art.accent, inlay, INK, 3);
    if (art.relief) path(art.relief, metal, INK, 3);
    if (art.detail && size >= 24) path(art.detail, null, INK, 2.7, .78);
    restore();
  }
  path('M0 0H100V32Q52 66 0 46Z', 'gloss');
  restore();
  path(shape.innerPath, null, INK, 2);
  if (spec.ornament === 'rivets') {
    const [top, bottom, left, side] = {
      heater: [11, 109, 8, 49], gothic: [7, 109, 9, 49], baroque: [7, 106, 8, 46],
      pavise: [8, 107, 7, 50], roundel: [14, 102, 6, 58], lozenge: [7, 109, 8, 50],
    }[shape.id];
    for (const [x, y] of [[50, top], [50, bottom], [left, side], [100-left, side]]) {
      transform(x, y, 1, 1);
      path('M0 -3L3 0L0 3L-3 0Z', trimColor, INK, .9);
      restore();
    }
  }
}

function escapeAttr(s) {
  return String(s).replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

export function houseCrestSvg(houseId, { size = null, className = 'pv-crest', instanceId = '' } = {}) {
  const spec = generateHouseHeraldry(houseId);
  const shape = SHIELD_SHAPES.find(s => s.id === spec.shield);
  // Identical calls stay byte-stable. A caller repeating a house in different
  // slots can supply its stable slot id, independent of render order.
  const prefix = 'pv-' + spec.seed.toString(36) + '-' +
    hashSeed(JSON.stringify([className, size, instanceId, spec.id])).toString(36) + '-';
  const ref = name => name.startsWith('#') ? name : 'url(#' + prefix + name + ')';
  const dims = Number(size) > 0 && Number.isFinite(Number(size))
    ? 'width="' + Number(size) + '" height="' + (Number(size) * 1.16).toFixed(2) + '"' : 'width="100%"';
  let svg = '<svg viewBox="0 0 100 116" xmlns="http://www.w3.org/2000/svg" aria-hidden="true" class="' +
    escapeAttr(className) + '" ' + dims + ' fill-rule="evenodd" stroke-linejoin="round" stroke-linecap="round">';
  svg += '<defs><clipPath id="' + prefix + 'field"><path d="' + shape.innerPath + '"/></clipPath>';
  for (const [name, { line, radial, stops }] of Object.entries(finishes(spec))) {
    const tag = radial ? 'radialGradient' : 'linearGradient';
    const coords = radial ? `cx="${radial[0]}" cy="${radial[1]}" r="${radial[2]}"`
      : `x1="${line[0]}" y1="${line[1]}" x2="${line[2]}" y2="${line[3]}"`;
    svg += `<${tag} id="${prefix}${name}" gradientUnits="userSpaceOnUse" ${coords}>`;
    for (const [offset, color, opacity = 1] of stops) {
      svg += `<stop offset="${offset}" stop-color="${color}" stop-opacity="${opacity}"/>`;
    }
    svg += `</${tag}>`;
  }
  svg += '</defs>';
  paintShield(spec, shape, {
    path(d, fill, stroke, width, opacity = 1) {
      svg += `<path d="${d}" fill="${fill ? ref(fill) : 'none'}"`;
      if (stroke) svg += ` stroke="${ref(stroke)}" stroke-width="${width}"`;
      if (opacity !== 1) svg += ` opacity="${opacity}"`;
      svg += '/>';
    },
    clip() { svg += `<g clip-path="${ref('field')}">`; },
    transform(x, y, sx, sy) { svg += `<g transform="translate(${x} ${y}) scale(${sx} ${sy})">`; },
    restore() { svg += '</g>'; },
  });
  return svg + '</svg>';
}

export function drawHeraldryToCanvas(ctx, specOrHouseId, width, height, { selected = false, hovered = false } = {}) {
  const spec = specOrHouseId?.shield ? specOrHouseId : generateHouseHeraldry(specOrHouseId);
  const shape = SHIELD_SHAPES.find(s => s.id === spec.shield);
  const scale = Math.min(width / 116, height / 132);
  ctx.save();
  ctx.clearRect(0, 0, width, height);
  ctx.translate(width / 2, height / 2);
  ctx.scale(scale, scale);
  ctx.translate(-50, -58);
  ctx.lineJoin = ctx.lineCap = 'round';
  const halo = ctx.createRadialGradient(50, 58, 0, 50, 58, 58);
  halo.addColorStop(0, '#020713e0');
  halo.addColorStop(.68, selected ? '#ffbb38cf' : '#02071399');
  halo.addColorStop(1, '#02071300');
  ctx.fillStyle = halo;
  ctx.fillRect(-8, -8, 116, 132);
  const outline = new Path2D(shape.path);
  ctx.save();
  ctx.shadowColor = selected ? '#ffbd42' : hovered ? '#ffdd8a' : '#010611';
  ctx.shadowBlur = scale * (selected ? 8 : 5);
  ctx.shadowOffsetY = selected ? 0 : 3 * scale;
  ctx.fillStyle = INK;
  ctx.fill(outline);
  ctx.lineWidth = selected ? 7 : 4;
  ctx.strokeStyle = selected ? '#fff5cb' : hovered ? '#ffd684' : INK;
  ctx.stroke(outline);
  ctx.restore();

  const gradients = {};
  for (const [name, { line, radial, stops }] of Object.entries(finishes(spec))) {
    const gradient = radial
      ? ctx.createRadialGradient(radial[0], radial[1], 0, ...radial)
      : ctx.createLinearGradient(...line);
    for (const [offset, color, opacity = 1] of stops) {
      gradient.addColorStop(offset, color + Math.round(opacity * 255).toString(16).padStart(2, '0'));
    }
    gradients[name] = gradient;
  }
  paintShield(spec, shape, {
    path(d, fill, stroke, width, opacity = 1) {
      const p = new Path2D(d);
      ctx.globalAlpha = opacity;
      if (fill) {
        ctx.fillStyle = gradients[fill] ?? fill;
        ctx.fill(p, 'evenodd');
      }
      if (stroke) {
        ctx.strokeStyle = gradients[stroke] ?? stroke;
        ctx.lineWidth = width;
        ctx.stroke(p);
      }
    },
    clip(d) { ctx.save(); ctx.clip(new Path2D(d)); },
    transform(x, y, sx, sy) { ctx.save(); ctx.translate(x, y); ctx.scale(sx, sy); },
    restore() { ctx.restore(); },
  });
  if (hovered || selected) {
    ctx.globalAlpha = 1;
    ctx.fillStyle = selected ? '#ffdb6814' : '#ffe38a24';
    ctx.fill(outline);
  }
  ctx.restore();
}
