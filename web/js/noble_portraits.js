/**
 * StarCompany V2 · Modular Composable Imperial Portrait Engine
 * ------------------------------------------------------------
 * Pure presentation layer (ZERO gameplay math, ZERO DOM dependencies).
 * Deterministically composes unique noble heads, governors, and candidates from
 * modular anatomical & costume layers on a 120x120 vector medallion:
 *   backdrop -> back hair -> imperial attire -> neck & chin shadow -> ears & jewelry
 *   -> sculpted face shape -> complexion chiaroscuro -> character marks -> eyes & brows
 *   -> nose -> mouth -> facial hair -> front hair & sheen -> eyewear -> headgear -> bezel.
 *
 * Family traits (complexion tendency, house livery color, hair hue tendency) derive from
 * `houseId` so multi-generation dynasties keep subtle visual kinship while every generation
 * (`generation` + `headName`) composes a distinct individual face.
 */

function hash32(str) {
  let h = 2166136261 >>> 0;
  const s = String(str ?? 'imperial');
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h >>> 0;
}

function makePrng(seedStr) {
  let a = hash32(seedStr);
  return function next() {
    a = (a + 0x6D2B79F5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function pick(rng, list) {
  return list[Math.floor(rng() * list.length) % list.length];
}

function pickWeighted(rng, entries) {
  let total = 0;
  for (const e of entries) total += e.w;
  let r = rng() * total;
  for (const e of entries) {
    r -= e.w;
    if (r <= 0) return e.v;
  }
  return entries[entries.length - 1].v;
}

function esc(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function sanitizeUid(raw) {
  return String(raw || '').replace(/[^a-zA-Z0-9_-]/g, '');
}

// ============================= PALETTES =============================

const SKIN_TONES = [
  { id: 'alabaster', base: '#ecc7ae', light: '#fae0cc', shadow: '#bf9176', lip: '#b97468', line: '#63352e' },
  { id: 'ivory',     base: '#e1b593', light: '#f4d1b4', shadow: '#b38260', lip: '#aa685b', line: '#5c312a' },
  { id: 'olive',     base: '#d4a179', light: '#e9bd98', shadow: '#a3714d', lip: '#9b5f51', line: '#542c25' },
  { id: 'bronze',    base: '#c18a62', light: '#d8a47d', shadow: '#8f5e3c', lip: '#8a5245', line: '#4b2620' },
  { id: 'amber',     base: '#ab744f', light: '#c48d67', shadow: '#754629', lip: '#7a4538', line: '#3e1e18' },
  { id: 'chestnut',  base: '#8c5a3c', light: '#a77252', shadow: '#58321d', lip: '#6c3c31', line: '#321611' },
  { id: 'espresso',  base: '#6b422c', light: '#87583e', shadow: '#3e2112', lip: '#583127', line: '#26100b' },
];

const HAIR_COLORS = [
  { id: 'obsidian', base: '#1e1a24', light: '#423b4d', dark: '#0e0b12' },
  { id: 'espresso', base: '#3b261e', light: '#614235', dark: '#21130e' },
  { id: 'chestnut', base: '#663824', light: '#8d553b', dark: '#3f2012' },
  { id: 'copper',   base: '#8c3d22', light: '#b85c39', dark: '#59210f' },
  { id: 'bronze',   base: '#976f40', light: '#bf9460', dark: '#634422' },
  { id: 'blonde',   base: '#c59e54', light: '#e5c47d', dark: '#88672b' },
  { id: 'taupe',    base: '#6c6460', light: '#928984', dark: '#453e3b' },
  { id: 'silver',   base: '#9aa3b2', light: '#cbd5e1', dark: '#647082' },
  { id: 'frost',    base: '#d4dae4', light: '#f1f5f9', dark: '#8d98a8' },
];

const IRIS_COLORS = [
  '#2d201a', // deep umber
  '#6c4a26', // warm amber-hazel
  '#35608a', // steel blue
  '#2c6e58', // imperial emerald
  '#5a6978', // stormy slate
  '#6a478c', // regal amethyst
];

const BACKDROPS = {
  noble: [
    ['#361a3b', '#110918'],
    ['#1b2a47', '#0a101d'],
    ['#183530', '#091514'],
    ['#401b24', '#14090d'],
    ['#2d2445', '#0e0b18'],
    ['#3a2718', '#130d08'],
  ],
  governor: [
    ['#153048', '#08121d'],
    ['#1d2c48', '#09101c'],
    ['#16373a', '#081416'],
    ['#262b42', '#0b0e18'],
  ],
  candidate: [
    ['#23293a', '#0c0f16'],
    ['#2c2438', '#0f0c15'],
    ['#1c3138', '#0a1216'],
    ['#30261f', '#110d0b'],
  ],
};

const CLOAK_PALETTES = {
  noble: ['#661b34', '#411e59', '#752026', '#213a66', '#1c4d44', '#5c3318', '#4d2040'],
  governor: ['#1a3d5c', '#22475e', '#2b3a5c', '#1d4744', '#313954'],
  candidate: ['#2d3448', '#3c3046', '#233d4a', '#423328', '#2e3c48'],
};

const GEM_COLORS = ['#dc2626', '#2563eb', '#10b981', '#a855f7', '#06b6d4'];

// ============================= FACE SHAPES =============================

const FACE_SHAPES = [
  {
    id: 'oval',
    d: 'M60 28 C74 28 81 39 81 55 C81 69 73 84 60 86 C47 84 39 69 39 55 C39 39 46 28 60 28 Z',
    chinY: 86,
  },
  {
    id: 'square',
    d: 'M60 28 C74 28 81 38 81 54 L80 71 C79 79 72 84 60 85 C48 84 41 79 40 71 L39 54 C39 38 46 28 60 28 Z',
    chinY: 85,
  },
  {
    id: 'heart',
    d: 'M60 28 C75 28 82 39 81 53 C80 65 71 78 60 85.5 C49 78 40 65 39 53 C38 39 45 28 60 28 Z',
    chinY: 85.5,
  },
  {
    id: 'long',
    d: 'M60 26 C72 26 79 37 79 54 C79 70 72 85 60 87.5 C48 85 41 70 41 54 C41 37 48 26 60 26 Z',
    chinY: 87.5,
  },
  {
    id: 'broad',
    d: 'M60 29 C75 29 83 40 83 56 C83 72 75 84 60 85.5 C45 84 37 72 37 56 C37 40 45 29 60 29 Z',
    chinY: 85.5,
  },
  {
    id: 'angular',
    d: 'M60 28 C73 28 81 38 82 54 L77 69 L67 82 L60 86 L53 82 L43 69 L38 54 C39 38 47 28 60 28 Z',
    chinY: 86,
  },
];

// ============================= LAYER RENDERERS =============================

function renderAttire(style, cloak, accent, trim, danger) {
  const gem = danger ? '#ef4444' : accent;
  switch (style) {
    case 'high_collar':
      return `
        <path d="M12 118 C15 95 29 87 60 87 C91 87 105 95 108 118 Z" fill="url(#${trim}_cloak)" stroke="${accent}" stroke-width="1.3"/>
        <path d="M36 86 L46 77 L52 93 L60 100 L68 93 L74 77 L84 86 L74 103 L60 109 L46 103 Z" fill="${esc(cloak)}" stroke="${accent}" stroke-width="1.2"/>
        <path d="M46 95 L57 98 M74 95 L63 98 M44 104 L57 107 M76 104 L63 107" stroke="${accent}" stroke-width="1.5" stroke-linecap="round"/>
        <circle cx="60" cy="100" r="2.6" fill="${gem}"/>`;
    case 'fur_mantle':
      return `
        <path d="M10 118 C14 93 28 86 60 86 C92 86 106 93 110 118 Z" fill="url(#${trim}_cloak)" stroke="${accent}" stroke-width="1.2"/>
        <path d="M18 104 C22 88 34 83 47 85 C49 93 54 98 60 98 C66 98 71 93 73 85 C86 83 98 88 102 104 C92 98 81 101 72 106 C65 109 55 109 48 106 C39 101 28 98 18 104 Z" fill="#dfd7cb" stroke="#9b8d7a" stroke-width="0.9"/>
        <path d="M27 95 L30 98 M37 91 L39 95 M83 91 L81 95 M93 95 L90 98" stroke="#473c35" stroke-width="1.4" stroke-linecap="round" opacity="0.65"/>
        <path d="M41 96 Q60 108 79 96" fill="none" stroke="${accent}" stroke-width="2.1"/>
        <circle cx="60" cy="102.5" r="3.2" fill="${gem}" stroke="#1c1118" stroke-width="0.9"/>`;
    case 'epaulette_uniform':
      return `
        <path d="M12 118 C16 94 29 88 60 88 C91 88 104 94 108 118 Z" fill="url(#${trim}_cloak)" stroke="${accent}" stroke-width="1.2"/>
        <path d="M20 96 C26 88 38 86 44 89 L40 97 C33 95 25 97 20 101 Z" fill="${accent}" stroke="#3e2a0c" stroke-width="0.8"/>
        <path d="M100 96 C94 88 82 86 76 89 L80 97 C87 95 95 97 100 101 Z" fill="${accent}" stroke="#3e2a0c" stroke-width="0.8"/>
        <path d="M45 88 L79 118 L66 118 L39 91 Z" fill="${accent}" opacity="0.72"/>
        <path d="M48 86 L60 99 L72 86 L72 95 L60 105 L48 95 Z" fill="#181224" stroke="${accent}" stroke-width="1.1"/>
        <circle cx="71" cy="104" r="2.2" fill="${gem}" stroke="${accent}" stroke-width="0.8"/>`;
    case 'draped_toga':
      return `
        <path d="M12 118 C16 95 30 88 60 88 C90 88 104 95 108 118 Z" fill="#1a1524" stroke="${accent}" stroke-width="1"/>
        <path d="M14 118 C18 93 32 85 49 87 C55 96 71 101 99 95 C104 102 107 110 108 118 Z" fill="url(#${trim}_cloak)" stroke="${accent}" stroke-width="1.3"/>
        <path d="M26 95 Q55 107 95 101" fill="none" stroke="${accent}" stroke-width="1.2" opacity="0.75"/>
        <circle cx="43" cy="95" r="4.2" fill="${accent}" stroke="#3d280b" stroke-width="0.9"/>
        <circle cx="43" cy="95" r="2" fill="${gem}"/>`;
    case 'mandarin_brocade':
      return `
        <path d="M12 118 C15 95 29 88 60 88 C91 88 105 95 108 118 Z" fill="url(#${trim}_cloak)" stroke="${accent}" stroke-width="1.2"/>
        <path d="M48 83 L72 83 L74 96 L60 103 L46 96 Z" fill="${esc(cloak)}" stroke="${accent}" stroke-width="1.3"/>
        <path d="M60 91 L69 102 L60 113 L51 102 Z" fill="none" stroke="${accent}" stroke-width="1.3" opacity="0.85"/>
        <circle cx="60" cy="102" r="2.5" fill="${gem}"/>`;
    case 'scholar_vestments':
    default:
      return `
        <path d="M13 118 C17 95 30 88 60 88 C90 88 103 95 107 118 Z" fill="url(#${trim}_cloak)" stroke="${accent}" stroke-width="1.2"/>
        <path d="M45 87 L60 108 L75 87 L69 86 L60 100 L51 86 Z" fill="#e5decb" opacity="0.88"/>
        <path d="M42 89 L56 112 M78 89 L64 112" stroke="${accent}" stroke-width="1.4"/>
        <circle cx="60" cy="108" r="2.2" fill="${gem}"/>`;
  }
}

function renderEars(skin, jewelry, accent, gem) {
  let jewelSvg = '';
  if (jewelry === 'pearl_drops') {
    jewelSvg = `
      <circle cx="38.2" cy="65.8" r="2.1" fill="#f5efe6" stroke="#b59d78" stroke-width="0.6"/>
      <circle cx="81.8" cy="65.8" r="2.1" fill="#f5efe6" stroke="#b59d78" stroke-width="0.6"/>`;
  } else if (jewelry === 'gold_studs') {
    jewelSvg = `
      <circle cx="38.6" cy="63.6" r="1.5" fill="${accent}"/>
      <circle cx="81.4" cy="63.6" r="1.5" fill="${accent}"/>`;
  } else if (jewelry === 'gem_drops') {
    jewelSvg = `
      <path d="M38.2 63.5 L36.6 67 L38.2 69.2 L39.8 67 Z" fill="${gem}" stroke="${accent}" stroke-width="0.6"/>
      <path d="M81.8 63.5 L80.2 67 L81.8 69.2 L83.4 67 Z" fill="${gem}" stroke="${accent}" stroke-width="0.6"/>`;
  } else if (jewelry === 'ear_cuff') {
    jewelSvg = `
      <path d="M37.4 55.5 C35.8 58 36 61.5 38.2 63.2" fill="none" stroke="${accent}" stroke-width="1.4" stroke-linecap="round"/>`;
  }
  return `
    <g>
      <path d="M40.5 52 C36.2 51.5 35.5 57.5 37 62.5 C38 65 40 65.2 41.2 63.5 Z" fill="${skin.base}" stroke="${skin.shadow}" stroke-width="0.8"/>
      <path d="M38.2 55.5 C37.2 57.5 37.5 60.5 39 61.8" fill="none" stroke="${skin.shadow}" stroke-width="0.8" stroke-linecap="round"/>
      <path d="M79.5 52 C83.8 51.5 84.5 57.5 83 62.5 C82 65 80 65.2 78.8 63.5 Z" fill="${skin.base}" stroke="${skin.shadow}" stroke-width="0.8"/>
      <path d="M81.8 55.5 C82.8 57.5 82.5 60.5 81 61.8" fill="none" stroke="${skin.shadow}" stroke-width="0.8" stroke-linecap="round"/>
      ${jewelSvg}
    </g>`;
}

function renderMarks(mark, skin, accent) {
  switch (mark) {
    case 'cheek_lines':
      return `
        <path d="M48 63 Q46.5 68 48.5 72 M72 63 Q73.5 68 71.5 72" fill="none" stroke="${skin.shadow}" stroke-width="1" stroke-linecap="round" opacity="0.65"/>
        <path d="M49 41 Q60 39.5 71 41" fill="none" stroke="${skin.shadow}" stroke-width="0.8" stroke-linecap="round" opacity="0.48"/>`;
    case 'beauty_mark':
      return `<circle cx="71.5" cy="65.8" r="1.05" fill="#2c1d1a" opacity="0.78"/>`;
    case 'freckles':
      return `
        <g fill="${skin.shadow}" opacity="0.68">
          <circle cx="47.5" cy="61.5" r="0.75"/><circle cx="50.8" cy="62.8" r="0.7"/><circle cx="45.8" cy="63.4" r="0.65"/>
          <circle cx="72.5" cy="61.5" r="0.75"/><circle cx="69.2" cy="62.8" r="0.7"/><circle cx="74.2" cy="63.4" r="0.65"/>
          <circle cx="58.5" cy="61.2" r="0.6"/><circle cx="61.5" cy="61.6" r="0.6"/>
        </g>`;
    case 'duel_scar':
      return `
        <path d="M68 44 L73.5 58 L75 63.5" fill="none" stroke="#8a3838" stroke-width="1.45" stroke-linecap="round" opacity="0.78"/>
        <path d="M68.6 44 L74.1 58 L75.6 63.5" fill="none" stroke="${skin.light}" stroke-width="0.7" stroke-linecap="round" opacity="0.55"/>`;
    case 'temple_implant':
      return `
        <path d="M76.5 46 L79.5 49 L79.5 55 L77 58" fill="none" stroke="${accent}" stroke-width="1.15" stroke-linecap="round" opacity="0.85"/>
        <circle cx="76.5" cy="46" r="1.25" fill="#38bdf8"/>
        <circle cx="79.5" cy="52" r="1.0" fill="${accent}"/>`;
    case 'brow_crease':
      return `
        <path d="M58.4 46.5 L58.8 50.8 M61.6 46.5 L61.2 50.8" fill="none" stroke="${skin.shadow}" stroke-width="0.95" stroke-linecap="round" opacity="0.72"/>`;
    default:
      return '';
  }
}

function renderEyes(eyeStyle, iris, skin, feminine) {
  const lashCol = '#17111a';
  const lashW = feminine ? 1.85 : 1.45;
  const spec = {
    almond:   { ry: 2.9, rx: 4.5, tiltL: -4, tiltR: 4, lidDrop: 0.4, irisR: 2.35 },
    sharp:    { ry: 2.2, rx: 4.9, tiltL: -8, tiltR: 8, lidDrop: 0.7, irisR: 2.05 },
    wide:     { ry: 3.5, rx: 4.6, tiltL: 0,  tiltR: 0, lidDrop: 0.1, irisR: 2.65 },
    hooded:   { ry: 2.5, rx: 4.6, tiltL: 2,  tiltR: -2, lidDrop: 1.0, irisR: 2.2 },
    arched:   { ry: 3.1, rx: 4.6, tiltL: -6, tiltR: 6, lidDrop: 0.3, irisR: 2.4 },
    deep_set: { ry: 2.4, rx: 4.5, tiltL: -2, tiltR: 2, lidDrop: 0.9, irisR: 2.15 },
    weary:    { ry: 2.7, rx: 4.6, tiltL: 6,  tiltR: -6, lidDrop: 0.8, irisR: 2.25 },
  }[eyeStyle] || { ry: 2.9, rx: 4.5, tiltL: 0, tiltR: 0, lidDrop: 0.4, irisR: 2.35 };

  function oneEye(cx, tilt, isLeft) {
    const cy = 54.2;
    const wing = feminine ? (isLeft ? `M${cx - spec.rx - 1.2} ${cy - 0.8} L${cx - spec.rx + 0.5} ${cy - 0.3}` : `M${cx + spec.rx + 1.2} ${cy - 0.8} L${cx + spec.rx - 0.5} ${cy - 0.3}`) : '';
    return `
      <g transform="rotate(${tilt} ${cx} ${cy})">
        <ellipse cx="${cx}" cy="${cy - 0.6}" rx="${spec.rx + 1.5}" ry="${spec.ry + 1.4}" fill="${skin.shadow}" opacity="${eyeStyle === 'deep_set' ? 0.46 : 0.24}"/>
        <path d="M${cx - spec.rx} ${cy} Q${cx} ${cy - spec.ry * 1.45} ${cx + spec.rx} ${cy} Q${cx} ${cy + spec.ry * 1.25} ${cx - spec.rx} ${cy} Z" fill="#f7f3ec"/>
        <circle cx="${cx}" cy="${cy + 0.2}" r="${spec.irisR}" fill="${iris}"/>
        <circle cx="${cx}" cy="${cy + 0.2}" r="${(spec.irisR * 0.52).toFixed(2)}" fill="#110c14"/>
        <circle cx="${cx - 0.9}" cy="${cy - 0.7}" r="0.82" fill="#ffffff" opacity="0.92"/>
        <path d="M${cx - spec.rx - 0.4} ${cy - 0.1} Q${cx} ${cy - spec.ry * 1.45 + spec.lidDrop} ${cx + spec.rx + 0.4} ${cy - 0.1}" fill="none" stroke="${lashCol}" stroke-width="${lashW}" stroke-linecap="round"/>
        <path d="M${cx - spec.rx + 0.6} ${cy - spec.ry - 1.1} Q${cx} ${cy - spec.ry - 2.3} ${cx + spec.rx - 0.6} ${cy - spec.ry - 1.1}" fill="none" stroke="${skin.shadow}" stroke-width="0.85" stroke-linecap="round" opacity="0.65"/>
        ${wing ? `<path d="${wing}" stroke="${lashCol}" stroke-width="1.3" stroke-linecap="round"/>` : ''}
      </g>`;
  }

  return `${oneEye(49.5, spec.tiltL, true)}${oneEye(70.5, spec.tiltR, false)}`;
}

function renderBrows(browStyle, hair, feminine) {
  const col = hair.dark;
  const w = feminine ? 1.55 : 2.15;
  switch (browStyle) {
    case 'arched':
      return `
        <path d="M43.2 48.8 Q49.2 44.2 55.2 47.4" fill="none" stroke="${col}" stroke-width="${w}" stroke-linecap="round"/>
        <path d="M64.8 47.4 Q70.8 44.2 76.8 48.8" fill="none" stroke="${col}" stroke-width="${w}" stroke-linecap="round"/>`;
    case 'thick':
      return `
        <path d="M43 48.0 Q49.5 45.8 55.8 47.6" fill="none" stroke="${col}" stroke-width="${w + 1.0}" stroke-linecap="round"/>
        <path d="M64.2 47.6 Q70.5 45.8 77 48.0" fill="none" stroke="${col}" stroke-width="${w + 1.0}" stroke-linecap="round"/>`;
    case 'stern':
      return `
        <path d="M43.2 46.8 L55.4 49.4" fill="none" stroke="${col}" stroke-width="${w + 0.4}" stroke-linecap="round"/>
        <path d="M76.8 46.8 L64.6 49.4" fill="none" stroke="${col}" stroke-width="${w + 0.4}" stroke-linecap="round"/>`;
    case 'thin_curved':
      return `
        <path d="M43.8 48.6 Q49.5 45.2 55.0 47.8" fill="none" stroke="${col}" stroke-width="1.35" stroke-linecap="round"/>
        <path d="M65.0 47.8 Q70.5 45.2 76.2 48.6" fill="none" stroke="${col}" stroke-width="1.35" stroke-linecap="round"/>`;
    case 'raised_one':
      return `
        <path d="M43.2 48.2 Q49.5 46.8 55.2 48.0" fill="none" stroke="${col}" stroke-width="${w}" stroke-linecap="round"/>
        <path d="M64.8 47.2 Q70.6 42.8 76.8 46.8" fill="none" stroke="${col}" stroke-width="${w}" stroke-linecap="round"/>`;
    case 'soft':
      return `
        <path d="M43.8 48.4 Q49.5 46.2 55.0 47.6" fill="none" stroke="${col}" stroke-width="${w - 0.2}" stroke-linecap="round"/>
        <path d="M65.0 47.6 Q70.5 46.2 76.2 48.4" fill="none" stroke="${col}" stroke-width="${w - 0.2}" stroke-linecap="round"/>`;
    case 'straight':
    default:
      return `
        <path d="M43.2 47.8 L55.2 47.8" fill="none" stroke="${col}" stroke-width="${w + 0.2}" stroke-linecap="round"/>
        <path d="M64.8 47.8 L76.8 47.8" fill="none" stroke="${col}" stroke-width="${w + 0.2}" stroke-linecap="round"/>`;
  }
}

function renderNose(noseStyle, skin) {
  const s = skin.shadow;
  const l = skin.light;
  switch (noseStyle) {
    case 'aquiline':
      return `
        <path d="M60 52 L58.4 63.8 Q60 66.8 63 64.8" fill="none" stroke="${s}" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>
        <path d="M60.4 53 L59.4 62.6" fill="none" stroke="${l}" stroke-width="0.9" stroke-linecap="round" opacity="0.55"/>
        <path d="M56.8 64.6 Q58 66 59.2 65.5" fill="none" stroke="${s}" stroke-width="0.9" stroke-linecap="round"/>`;
    case 'narrow':
      return `
        <path d="M60 53 L59.2 63.4 Q60 65.2 61.5 64.2" fill="none" stroke="${s}" stroke-width="1.05" stroke-linecap="round"/>
        <path d="M60.2 54 L60 62.4" fill="none" stroke="${l}" stroke-width="0.8" stroke-linecap="round" opacity="0.5"/>`;
    case 'broad':
      return `
        <path d="M58.5 53 L57.4 63.4 Q60 66.6 62.8 63.4 L61.8 54" fill="none" stroke="${s}" stroke-width="1.15" stroke-linecap="round" opacity="0.82"/>
        <path d="M55.6 64.2 Q57.2 65.8 58.6 64.8 M64.4 64.2 Q62.8 65.8 61.4 64.8" fill="none" stroke="${s}" stroke-width="1" stroke-linecap="round"/>`;
    case 'button':
      return `
        <path d="M59.6 56 L59.0 62.4 Q60 64.4 62.0 62.8" fill="none" stroke="${s}" stroke-width="1.1" stroke-linecap="round"/>
        <circle cx="60.1" cy="62.2" r="1.2" fill="${l}" opacity="0.42"/>`;
    case 'long_sharp':
      return `
        <path d="M60.2 51.5 L58.6 65.0 L62.6 65.0" fill="none" stroke="${s}" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>
        <path d="M60.6 52.5 L59.6 63.4" fill="none" stroke="${l}" stroke-width="0.85" stroke-linecap="round" opacity="0.55"/>`;
    case 'straight':
    default:
      return `
        <path d="M60 53 L59.0 63.8 Q60 65.6 62.2 64.2" fill="none" stroke="${s}" stroke-width="1.15" stroke-linecap="round"/>
        <path d="M57.2 64.2 Q58.3 65.2 59.3 64.8" fill="none" stroke="${s}" stroke-width="0.85" stroke-linecap="round"/>`;
  }
}

function renderMouth(mouthStyle, skin, feminine) {
  const lip = skin.lip;
  const lineCol = skin.line || '#5c312b';
  const chinShade = `<path d="M57.5 78.2 Q60 79.3 62.5 78.2" fill="none" stroke="${skin.shadow}" stroke-width="0.85" stroke-linecap="round" opacity="0.55"/>`;
  switch (mouthStyle) {
    case 'slight_smile':
      return `
        <path d="M53.5 73.8 Q60 76.6 66.5 73.6 Q63.2 77.6 60 77.6 Q56.8 77.6 53.5 73.8 Z" fill="${lip}" opacity="${feminine ? 0.85 : 0.55}"/>
        <path d="M53.2 73.8 Q60 76.6 66.8 73.5" fill="none" stroke="${lineCol}" stroke-width="1.25" stroke-linecap="round"/>
        ${chinShade}`;
    case 'smirk':
      return `
        <path d="M54.2 74.6 Q60.5 75.5 67.0 72.4" fill="none" stroke="${lineCol}" stroke-width="1.35" stroke-linecap="round"/>
        <path d="M56.2 76.2 Q61 76.8 65.2 74.6" fill="none" stroke="${lip}" stroke-width="1.2" stroke-linecap="round" opacity="0.72"/>
        ${chinShade}`;
    case 'stern':
      return `
        <path d="M53.5 75.2 Q60 73.6 66.5 75.2" fill="none" stroke="${lineCol}" stroke-width="1.4" stroke-linecap="round"/>
        <path d="M55.8 76.8 Q60 76.2 64.2 76.8" fill="none" stroke="${skin.shadow}" stroke-width="0.9" stroke-linecap="round" opacity="0.6"/>`;
    case 'full_calm':
      return `
        <path d="M53.8 74.0 Q57.2 72.0 60 73.2 Q62.8 72.0 66.2 74.0 Q63.0 77.5 60 77.5 Q57.0 77.5 53.8 74.0 Z" fill="${lip}" opacity="${feminine ? 0.9 : 0.65}"/>
        <path d="M53.8 74.2 Q60 75.2 66.2 74.2" fill="none" stroke="${lineCol}" stroke-width="1.1" stroke-linecap="round"/>
        ${chinShade}`;
    case 'serene_smile':
      return `
        <path d="M53.2 73.2 Q57 71.8 60 72.8 Q63 71.8 66.8 73.2 Q63.2 77.4 60 77.4 Q56.8 77.4 53.2 73.2 Z" fill="${lip}" opacity="${feminine ? 0.88 : 0.6}"/>
        <path d="M52.8 73.2 Q60 76.8 67.2 73.2" fill="none" stroke="${lineCol}" stroke-width="1.2" stroke-linecap="round"/>
        ${chinShade}`;
    case 'grim':
      return `
        <path d="M53.2 74.8 L66.8 74.8" fill="none" stroke="${lineCol}" stroke-width="1.45" stroke-linecap="round"/>
        <path d="M52.6 74.4 L53.4 75.8 M67.4 74.4 L66.6 75.8" fill="none" stroke="${skin.shadow}" stroke-width="0.9" stroke-linecap="round"/>
        ${chinShade}`;
    case 'composed':
    default:
      return `
        <path d="M54.2 74.2 Q60 73.0 65.8 74.2 Q62.8 76.8 60 76.8 Q57.2 76.8 54.2 74.2 Z" fill="${lip}" opacity="${feminine ? 0.82 : 0.52}"/>
        <path d="M53.8 74.3 Q60 75.0 66.2 74.3" fill="none" stroke="${lineCol}" stroke-width="1.2" stroke-linecap="round"/>
        ${chinShade}`;
  }
}

function renderFacialHair(style, hair) {
  const b = hair.base;
  const d = hair.dark;
  switch (style) {
    case 'stubble':
      return `<path d="M40.8 64 C41.5 76 49 85 60 86.2 C71 85 78.5 76 79.2 64 C75 73 69 78 60 78.5 C51 78 45 73 40.8 64 Z" fill="${d}" opacity="0.22"/>`;
    case 'imperial_mustache':
      return `
        <path d="M60 70.6 C56.5 69.2 52 70.6 49.5 73.2 C53 72.8 56.8 72.6 60 72.0 C63.2 72.6 67 72.8 70.5 73.2 C68 70.6 63.5 69.2 60 70.6 Z" fill="${b}"/>`;
    case 'handlebar':
      return `
        <path d="M60 70.4 C56 68.8 51.5 70.5 47.6 72.2 C45.8 73 45.2 70.8 46.8 69.8 C45.0 71.4 45.5 74.6 48.8 74.4 C53 74.1 56.5 72.8 60 72.2 C63.5 72.8 67 74.1 71.2 74.4 C74.5 74.6 75.0 71.4 73.2 69.8 C74.8 70.8 74.2 73 72.4 72.2 C68.5 70.5 64 68.8 60 70.4 Z" fill="${b}"/>`;
    case 'goatee':
      return `
        <path d="M60 70.8 C56.2 69.6 52.5 71 50.8 73.4 C54 72.6 57 72.2 60 72.0 C63 72.2 66 72.6 69.2 73.4 C67.5 71 63.8 69.6 60 70.8 Z" fill="${b}"/>
        <path d="M53.2 78.2 C53.8 83.5 56.6 87.2 60 88 C63.4 87.2 66.2 83.5 66.8 78.2 C64.2 79.4 62.2 80 60 80 C57.8 80 55.8 79.4 53.2 78.2 Z" fill="${b}"/>`;
    case 'vandyke':
      return `
        <path d="M60 70.6 C56 69.4 51.8 70.6 49.4 72.8 C53.2 72.4 56.6 72.2 60 71.8 C63.4 72.2 66.8 72.4 70.6 72.8 C68.2 70.6 64 69.4 60 70.6 Z" fill="${b}"/>
        <path d="M55.4 78.6 L60 88.6 L64.6 78.6 Q60 80.5 55.4 78.6 Z" fill="${b}"/>`;
    case 'short_boxed':
      return `
        <path d="M40.2 61.5 C40.5 76.5 48.5 87.2 60 88.5 C71.5 87.2 79.5 76.5 79.8 61.5 L77.0 62.5 C76.2 71.2 72.4 76.8 67.5 77.6 C66.2 73.2 64 70.4 60 70.4 C56 70.4 53.8 73.2 52.5 77.6 C47.6 76.8 43.8 71.2 43.0 62.5 Z M54.6 76.2 C56.2 73.4 58.0 72.4 60 72.4 C62.0 72.4 63.8 73.4 65.4 76.2 C63.6 77.8 61.8 78.4 60 78.4 C58.2 78.4 56.4 77.8 54.6 76.2 Z" fill="${b}" fill-rule="evenodd"/>
        <path d="M45 78 Q60 89 75 78" fill="none" stroke="${d}" stroke-width="1.2" opacity="0.45"/>`;
    case 'full_noble_beard':
      return `
        <path d="M39.5 60 C38.8 76 45.5 91.5 60 94.5 C74.5 91.5 81.2 76 80.5 60 L77.4 61.8 C76.4 70.4 72.2 76.2 67.2 77.4 C65.8 72.2 63.4 69.8 60 69.8 C56.6 69.8 54.2 72.2 52.8 77.4 C47.8 76.2 43.6 70.4 42.6 61.8 Z M54.4 75.8 C56.2 73.2 58 72.2 60 72.2 C62 72.2 63.8 73.2 65.6 75.8 C63.8 77.6 61.8 78.2 60 78.2 C58.2 78.2 56.2 77.6 54.4 75.8 Z" fill="${b}" fill-rule="evenodd"/>
        <path d="M48 82 Q54 89 60 92 Q66 89 72 82" fill="none" stroke="${d}" stroke-width="1.3" opacity="0.5"/>`;
    case 'mutton_chops':
      return `
        <path d="M39.6 57 C38.6 66 40.5 76 47.6 79.6 L50.4 75.6 C46.2 72.2 44.2 66.5 43.2 59.5 Z" fill="${b}"/>
        <path d="M80.4 57 C81.4 66 79.5 76 72.4 79.6 L69.6 75.6 C73.8 72.2 75.8 66.5 76.8 59.5 Z" fill="${b}"/>
        <path d="M60 70.8 C56.4 69.5 52.2 70.8 49.8 73.4 C53.4 72.8 56.8 72.5 60 72.0 C63.2 72.5 66.6 72.8 70.2 73.4 C67.8 70.8 63.6 69.5 60 70.8 Z" fill="${b}"/>`;
    case 'none':
    default:
      return '';
  }
}

function renderHairBack(style, hair) {
  const d = hair.dark;
  const b = hair.base;
  switch (style) {
    case 'wavy_mane':
      return `<path d="M34 45 C30 61 30 78 36 92 L84 92 C90 78 90 61 86 45 C82 31 73 24 60 24 C47 24 38 31 34 45 Z" fill="${d}"/>`;
    case 'imperial_updo':
      return `
        <circle cx="60" cy="19.5" r="11.5" fill="${d}"/>
        <circle cx="60" cy="18.5" r="9.5" fill="${b}"/>
        <path d="M35 46 C33 58 34 69 39 78 L81 78 C86 69 87 58 85 46 Z" fill="${d}"/>`;
    case 'flowing_waves':
      return `<path d="M33 44 C26 62 24 85 28 106 L92 106 C96 85 94 62 87 44 C82 28 73 22 60 22 C47 22 38 28 33 44 Z" fill="${d}"/>`;
    case 'side_cascade':
      return `<path d="M34 44 C28 60 28 84 34 103 L86 101 C91 84 91 61 86 44 C82 29 73 23 60 23 C47 23 38 29 34 44 Z" fill="${d}"/>`;
    case 'sleek_bob':
      return `<path d="M33 45 C29 61 31 77 38 84 L82 84 C89 77 91 61 87 45 C83 29 73 23 60 23 C47 23 37 29 33 45 Z" fill="${d}"/>`;
    case 'twin_braids':
      return `
        <path d="M34 44 C31 58 32 72 36 86 L84 86 C88 72 89 58 86 44 C82 29 73 23 60 23 C47 23 38 29 34 44 Z" fill="${d}"/>
        <path d="M36 74 C33 84 34 94 37 104 C41 97 43 87 43 78 Z M84 74 C87 84 86 94 83 104 C79 97 77 87 77 78 Z" fill="${b}"/>`;
    case 'half_up':
      return `<path d="M34 44 C28 63 28 86 33 104 L87 104 C92 86 92 63 86 44 C82 28 73 22 60 22 C47 22 38 28 34 44 Z" fill="${d}"/>`;
    default:
      return '';
  }
}

function renderHairFront(style, hair) {
  const b = hair.base;
  const l = hair.light;
  const d = hair.dark;
  switch (style) {
    case 'swept_back':
      return `
        <path d="M37 54 C35 38 42 23 60 21 C78 23 85 38 83 54 C81 44 77 37 72 35 C66 33 54 33 48 35 C43 37 39 44 37 54 Z" fill="${b}"/>
        <path d="M44 33 C51 26 67 25 75 32" fill="none" stroke="${l}" stroke-width="2.1" stroke-linecap="round" opacity="0.58"/>
        <path d="M47 29 C55 24 66 24 72 28" fill="none" stroke="${l}" stroke-width="1.3" stroke-linecap="round" opacity="0.45"/>`;
    case 'side_part':
      return `
        <path d="M37 54 C35 37 43 22 61 22 C79 22 86 36 83 54 C81 45 77 38 72 36 C65 37 55 39 47 34 C43 39 40 46 37 54 Z" fill="${b}"/>
        <path d="M47 33 C56 36 69 34 78 39" fill="none" stroke="${d}" stroke-width="1.2" opacity="0.55"/>
        <path d="M48 28 C58 25 70 26 77 33" fill="none" stroke="${l}" stroke-width="1.9" stroke-linecap="round" opacity="0.52"/>`;
    case 'short_cropped':
      return `
        <path d="M38 51 C37 36 44 24 60 23 C76 24 83 36 82 51 C80 42 75 36 60 35 C45 36 40 42 38 51 Z" fill="${b}"/>
        <path d="M46 31 Q60 27 74 31" fill="none" stroke="${l}" stroke-width="1.7" stroke-linecap="round" opacity="0.48"/>`;
    case 'wavy_mane':
      return `
        <path d="M35 56 C33 38 41 21 60 20 C79 21 87 38 85 56 C82 47 79 39 74 35 L68 38 L61 32 L54 37 L46 34 C41 39 38 47 35 56 Z" fill="${b}"/>
        <path d="M43 30 C50 24 58 24 64 27 C70 24 76 26 80 33" fill="none" stroke="${l}" stroke-width="1.9" stroke-linecap="round" opacity="0.54"/>`;
    case 'receding_elder':
      return `
        <path d="M37.5 54 C36.5 41 40 31 46 28 C44 35 45 40 48 41 C43 43 40 48 37.5 54 Z" fill="${b}"/>
        <path d="M82.5 54 C83.5 41 80 31 74 28 C76 35 75 40 72 41 C77 43 80 48 82.5 54 Z" fill="${b}"/>
        <path d="M46 29 C52 24 68 24 74 29 C69 29 51 29 46 29 Z" fill="${b}" opacity="0.72"/>`;
    case 'textured_fringe':
      return `
        <path d="M37 54 C35 37 43 22 60 22 C77 22 85 37 83 54 C81 45 78 39 74 36 L69 41 L64 35 L58 42 L52 36 L45 41 C41 43 39 48 37 54 Z" fill="${b}"/>
        <path d="M46 29 Q60 25 74 30" fill="none" stroke="${l}" stroke-width="1.8" stroke-linecap="round" opacity="0.5"/>`;
    case 'slick_center':
      return `
        <path d="M37 56 C35 38 42 22 60 22 C78 22 85 38 83 56 C81 44 76 36 60 32 C44 36 39 44 37 56 Z" fill="${b}"/>
        <path d="M60 22 L60 33" stroke="${d}" stroke-width="1.1" opacity="0.55"/>
        <path d="M44 33 Q52 27 58 29 M76 33 Q68 27 62 29" fill="none" stroke="${l}" stroke-width="1.7" stroke-linecap="round" opacity="0.5"/>`;
    case 'shaved_clean':
      return `<ellipse cx="55" cy="33" rx="9" ry="3.5" fill="#ffffff" opacity="0.16" transform="rotate(-10 55 33)"/>`;
    case 'imperial_updo':
      return `
        <path d="M37 55 C35 37 43 23 60 23 C77 23 85 37 83 55 C81 44 76 36 68 34 C64 35 61 33 60 31 C59 33 56 35 52 34 C44 36 39 44 37 55 Z" fill="${b}"/>
        <path d="M44 32 Q60 25 76 32" fill="none" stroke="${l}" stroke-width="1.8" stroke-linecap="round" opacity="0.52"/>`;
    case 'flowing_waves':
      return `
        <path d="M36 62 C34 39 42 22 60 21 C78 22 86 39 84 62 C82 48 77 37 68 34 C62 35 58 35 52 34 C43 37 38 48 36 62 Z" fill="${b}"/>
        <path d="M37 54 C35 68 35 84 39 95 C42 86 42 74 41 62 Z M83 54 C85 68 85 84 81 95 C78 86 78 74 79 62 Z" fill="${b}"/>
        <path d="M44 31 Q60 24 76 31" fill="none" stroke="${l}" stroke-width="1.9" stroke-linecap="round" opacity="0.55"/>`;
    case 'side_cascade':
      return `
        <path d="M36 60 C35 39 43 22 60 22 C78 22 86 38 84 60 C82 46 77 38 71 36 C61 41 49 42 42 47 C39 50 37 55 36 60 Z" fill="${b}"/>
        <path d="M44 33 C55 36 67 35 76 31" fill="none" stroke="${l}" stroke-width="1.8" stroke-linecap="round" opacity="0.52"/>`;
    case 'sleek_bob':
      return `
        <path d="M35 68 C33 41 42 22 60 22 C78 22 87 41 85 68 C82 54 79 40 72 36 C65 38 55 38 48 36 C41 40 38 54 35 68 Z" fill="${b}"/>
        <path d="M43 33 Q60 26 77 33" fill="none" stroke="${l}" stroke-width="1.9" stroke-linecap="round" opacity="0.55"/>`;
    case 'twin_braids':
      return `
        <path d="M37 56 C35 37 43 22 60 22 C77 22 85 37 83 56 C81 44 76 36 60 33 C44 36 39 44 37 56 Z" fill="${b}"/>
        <path d="M42 32 Q60 25 78 32" fill="none" stroke="${l}" stroke-width="2.2" stroke-dasharray="4 3" stroke-linecap="round" opacity="0.62"/>`;
    case 'half_up':
      return `
        <path d="M36 58 C34 38 42 22 60 22 C78 22 86 38 84 58 C81 45 76 37 69 35 L60 32 L51 35 C44 37 39 45 36 58 Z" fill="${b}"/>
        <path d="M45 30 Q60 25 75 30" fill="none" stroke="${l}" stroke-width="1.7" stroke-linecap="round" opacity="0.55"/>`;
    case 'pixie_sweep':
    default:
      return `
        <path d="M37 53 C35 37 43 22 60 22 C77 22 85 36 83 53 C80 43 75 36 68 35 C58 38 49 38 43 43 C40 45 38 49 37 53 Z" fill="${b}"/>
        <path d="M46 31 Q60 26 74 31" fill="none" stroke="${l}" stroke-width="1.7" stroke-linecap="round" opacity="0.5"/>`;
  }
}

function renderEyewear(style, accent) {
  switch (style) {
    case 'gold_monocle':
      return `
        <circle cx="70.5" cy="54.2" r="6.4" fill="#d8ecff" fill-opacity="0.14" stroke="${accent}" stroke-width="1.35"/>
        <path d="M76.6 56.5 Q79.5 67 77.5 82" fill="none" stroke="${accent}" stroke-width="0.9" stroke-dasharray="1.8 1.4" opacity="0.85"/>`;
    case 'round_spectacles':
      return `
        <g fill="#d8ecff" fill-opacity="0.12" stroke="${accent}" stroke-width="1.15">
          <circle cx="49.5" cy="54.2" r="6.1"/>
          <circle cx="70.5" cy="54.2" r="6.1"/>
        </g>
        <path d="M55.6 54.0 Q60 52.6 64.4 54.0 M43.4 53.6 L39.5 52.8 M76.6 53.6 L80.5 52.8" fill="none" stroke="${accent}" stroke-width="1.15"/>`;
    case 'half_rim_glasses':
      return `
        <g fill="#d8ecff" fill-opacity="0.10" stroke="${accent}" stroke-width="1.15">
          <rect x="43.2" y="49.6" width="12.6" height="8.4" rx="2.2"/>
          <rect x="64.2" y="49.6" width="12.6" height="8.4" rx="2.2"/>
        </g>
        <path d="M55.8 53.2 L64.2 53.2 M43.2 52.6 L39.5 52.2 M76.8 52.6 L80.5 52.2" fill="none" stroke="${accent}" stroke-width="1.15"/>`;
    case 'ocular_lens':
      return `
        <path d="M43.0 51.6 L49.5 48.6 L56.0 51.6 L56.0 56.8 L49.5 59.8 L43.0 56.8 Z" fill="#22d3ee" fill-opacity="0.11" stroke="${accent}" stroke-width="1.3"/>
        <circle cx="49.5" cy="54.2" r="3.4" fill="none" stroke="#38bdf8" stroke-width="0.75" opacity="0.82"/>
        <path d="M43.0 53.6 L38.6 52.6" stroke="${accent}" stroke-width="1.3"/>`;
    case 'none':
    default:
      return '';
  }
}

function renderHeadgear(style, accent, gem) {
  switch (style) {
    case 'coronet_spikes':
      return `
        <path d="M40 33 L43 21 L51 28 L60 17 L69 28 L77 21 L80 33 Q60 30 40 33 Z" fill="${accent}" stroke="#593a0e" stroke-width="1.05" stroke-linejoin="round"/>
        <circle cx="60" cy="27.2" r="2.1" fill="${gem}" stroke="#593a0e" stroke-width="0.6"/>
        <circle cx="49" cy="29.0" r="1.3" fill="#fff5d6"/>
        <circle cx="71" cy="29.0" r="1.3" fill="#fff5d6"/>`;
    case 'circlet_gem':
      return `
        <path d="M39.5 34.5 Q60 27.5 80.5 34.5 L79.2 37.5 Q60 31.2 40.8 37.5 Z" fill="${accent}" stroke="#54370c" stroke-width="0.85"/>
        <path d="M60 27.2 L63.2 32.0 L60 36.8 L56.8 32.0 Z" fill="${gem}" stroke="${accent}" stroke-width="0.9"/>`;
    case 'diadem_crest':
      return `
        <path d="M41 33.5 Q60 23.5 79 33.5 L76 36.5 Q60 29.5 44 36.5 Z" fill="${accent}" stroke="#54370c" stroke-width="0.9"/>
        <path d="M60 16 L63.5 25.5 L70 23.5 L64.5 30.5 L55.5 30.5 L50 23.5 L56.5 25.5 Z" fill="${accent}" stroke="#54370c" stroke-width="0.85"/>
        <circle cx="60" cy="27.0" r="2.0" fill="${gem}"/>`;
    case 'laurel_wreath':
      return `
        <g fill="${accent}" stroke="#54370c" stroke-width="0.55">
          <path d="M39.5 42.5 Q37.5 34.5 44 28.5 Q51.5 23.5 58 24.5" fill="none" stroke="${accent}" stroke-width="1.25" stroke-linecap="round"/>
          <path d="M80.5 42.5 Q82.5 34.5 76 28.5 Q68.5 23.5 62 24.5" fill="none" stroke="${accent}" stroke-width="1.25" stroke-linecap="round"/>
          <ellipse cx="39.8" cy="39.5" rx="2.0" ry="3.6" transform="rotate(-18 39.8 39.5)"/>
          <ellipse cx="42.4" cy="33.4" rx="2.0" ry="3.8" transform="rotate(14 42.4 33.4)"/>
          <ellipse cx="47.2" cy="28.0" rx="2.0" ry="3.9" transform="rotate(42 47.2 28.0)"/>
          <ellipse cx="53.6" cy="24.8" rx="1.9" ry="3.7" transform="rotate(70 53.6 24.8)"/>
          <ellipse cx="80.2" cy="39.5" rx="2.0" ry="3.6" transform="rotate(18 80.2 39.5)"/>
          <ellipse cx="77.6" cy="33.4" rx="2.0" ry="3.8" transform="rotate(-14 77.6 33.4)"/>
          <ellipse cx="72.8" cy="28.0" rx="2.0" ry="3.9" transform="rotate(-42 72.8 28.0)"/>
          <ellipse cx="66.4" cy="24.8" rx="1.9" ry="3.7" transform="rotate(-70 66.4 24.8)"/>
          <circle cx="60" cy="24.2" r="2.1" fill="${gem}" stroke="${accent}" stroke-width="0.9"/>
        </g>`;
    case 'governor_cap':
      return `
        <path d="M37 33 L42 20 Q60 16 78 20 L83 33 Z" fill="#1b3047" stroke="${accent}" stroke-width="1.15"/>
        <path d="M37 32 Q60 28.5 83 32 L81 36 Q60 32.5 39 36 Z" fill="#0f1b2b" stroke="${accent}" stroke-width="0.95"/>
        <polygon points="60,21 62,25.5 66.5,25.5 63,28 64.2,32 60,29.5 55.8,32 57,28 53.5,25.5 58,25.5" fill="#7dd3fc"/>`;
    case 'scholar_band':
      return `
        <path d="M39.5 34 Q60 29.5 80.5 34 L79.5 37.2 Q60 33 40.5 37.2 Z" fill="#273449" stroke="${accent}" stroke-width="0.95"/>
        <circle cx="60" cy="33.4" r="1.9" fill="${accent}"/>`;
    case 'bare':
    default:
      return '';
  }
}

// ============================= DNA GENERATOR =============================

/**
 * Deterministically compose a character's modular facial & costume DNA.
 * Family traits come from `houseId`; individual variation comes from `id + generation + headName`.
 */
export function generatePortraitDNA({
  id = 'char',
  houseId = '',
  generation = 0,
  headName = '',
  kind = 'noble',
  color = '',
  rank = '',
  danger = false,
} = {}) {
  const familyKey = houseId || id;
  const famRng = makePrng(`family:${kind}:${familyKey}`);
  const personKey = `${kind}:${id}:g${generation}:${headName}`;
  const rng = makePrng(personKey);

  // Inherited family complexion tendency (±1 neighbor step per individual for natural kinship)
  const baseSkinIdx = Math.floor(famRng() * SKIN_TONES.length);
  const skinShift = pickWeighted(rng, [{ v: -1, w: 18 }, { v: 0, w: 64 }, { v: 1, w: 18 }]);
  const skin = SKIN_TONES[Math.max(0, Math.min(SKIN_TONES.length - 1, baseSkinIdx + skinShift))];

  // Inherited house hair tendency with occasional silvering / variation
  const famHairIdx = Math.floor(famRng() * 7); // 0..6 non-silver base pool
  const hair = rng() < 0.22
    ? pick(rng, HAIR_COLORS)
    : HAIR_COLORS[famHairIdx];

  const iris = pick(rng, IRIS_COLORS);

  // Archetype ensures coherent hair/brow/beard/jewelry combinations (zero awkward mismatches)
  const feminine = rng() < 0.45;

  const faceShape = feminine
    ? pickWeighted(rng, [
        { v: FACE_SHAPES[0], w: 28 }, // oval
        { v: FACE_SHAPES[2], w: 28 }, // heart
        { v: FACE_SHAPES[3], w: 16 }, // long
        { v: FACE_SHAPES[5], w: 16 }, // angular
        { v: FACE_SHAPES[4], w: 12 }, // broad
      ])
    : pick(rng, FACE_SHAPES);

  const eyeStyle = pick(rng, ['almond', 'sharp', 'wide', 'hooded', 'arched', 'deep_set', 'weary']);
  const browStyle = feminine
    ? pick(rng, ['arched', 'thin_curved', 'soft', 'raised_one', 'straight'])
    : pick(rng, ['straight', 'thick', 'stern', 'arched', 'raised_one', 'soft']);
  const noseStyle = pick(rng, ['aquiline', 'straight', 'narrow', 'broad', 'button', 'long_sharp']);
  const mouthStyle = danger
    ? pick(rng, ['stern', 'grim', 'smirk'])
    : pick(rng, ['composed', 'slight_smile', 'smirk', 'stern', 'full_calm', 'serene_smile', 'grim']);

  const hairStyle = feminine
    ? pick(rng, ['imperial_updo', 'flowing_waves', 'side_cascade', 'sleek_bob', 'twin_braids', 'half_up', 'pixie_sweep'])
    : pick(rng, ['swept_back', 'side_part', 'short_cropped', 'wavy_mane', 'receding_elder', 'textured_fringe', 'slick_center', 'shaved_clean']);

  const facialHair = feminine
    ? 'none'
    : pickWeighted(rng, [
        { v: 'none', w: 34 },
        { v: 'stubble', w: 11 },
        { v: 'imperial_mustache', w: 12 },
        { v: 'handlebar', w: 7 },
        { v: 'goatee', w: 10 },
        { v: 'vandyke', w: 8 },
        { v: 'short_boxed', w: 9 },
        { v: 'full_noble_beard', w: 5 },
        { v: 'mutton_chops', w: 4 },
      ]);

  const jewelry = feminine
    ? pickWeighted(rng, [
        { v: 'pearl_drops', w: 30 },
        { v: 'gem_drops', w: 28 },
        { v: 'gold_studs', w: 22 },
        { v: 'none', w: 20 },
      ])
    : pickWeighted(rng, [
        { v: 'none', w: 72 },
        { v: 'ear_cuff', w: 16 },
        { v: 'gold_studs', w: 12 },
      ]);

  const mark = pickWeighted(rng, [
    { v: 'none', w: 42 },
    { v: 'cheek_lines', w: 14 },
    { v: 'beauty_mark', w: 10 },
    { v: 'freckles', w: 9 },
    { v: 'duel_scar', w: 8 },
    { v: 'temple_implant', w: 9 },
    { v: 'brow_crease', w: 8 },
  ]);

  const eyewear = pickWeighted(rng, [
    { v: 'none', w: 66 },
    { v: 'gold_monocle', w: 11 },
    { v: 'round_spectacles', w: 9 },
    { v: 'half_rim_glasses', w: 7 },
    { v: 'ocular_lens', w: 7 },
  ]);

  const attirePool = kind === 'governor'
    ? ['scholar_vestments', 'high_collar', 'epaulette_uniform', 'mandarin_brocade']
    : kind === 'candidate'
      ? ['scholar_vestments', 'mandarin_brocade', 'high_collar']
      : ['high_collar', 'fur_mantle', 'epaulette_uniform', 'draped_toga', 'mandarin_brocade'];
  const attire = pick(rng, attirePool);

  let headgear = 'bare';
  if (kind === 'noble') {
    const highRank = /公|侯|王|大公/.test(String(rank || ''));
    headgear = pickWeighted(rng, [
      { v: 'coronet_spikes', w: highRank ? 32 : 20 },
      { v: 'circlet_gem', w: 24 },
      { v: 'diadem_crest', w: highRank ? 22 : 14 },
      { v: 'laurel_wreath', w: 14 },
      { v: 'bare', w: highRank ? 8 : 28 },
    ]);
  } else if (kind === 'governor') {
    headgear = pickWeighted(rng, [
      { v: 'governor_cap', w: 58 },
      { v: 'scholar_band', w: 20 },
      { v: 'bare', w: 22 },
    ]);
  } else {
    headgear = pickWeighted(rng, [
      { v: 'bare', w: 72 },
      { v: 'scholar_band', w: 28 },
    ]);
  }

  const bgList = BACKDROPS[kind] || BACKDROPS.noble;
  const [bgTop, bgBot] = danger ? ['#45121a', '#12060a'] : pick(famRng, bgList);
  const cloakList = CLOAK_PALETTES[kind] || CLOAK_PALETTES.noble;
  const cloak = color || pick(famRng, cloakList);
  const gem = pick(famRng, GEM_COLORS);
  const accent = danger
    ? '#f87171'
    : kind === 'noble'
      ? '#edcb83'
      : kind === 'governor'
        ? '#67c8f5'
        : '#c4a46b';

  return {
    skin,
    hair,
    iris,
    feminine,
    faceShape,
    eyeStyle,
    browStyle,
    noseStyle,
    mouthStyle,
    hairStyle,
    facialHair,
    jewelry,
    mark,
    eyewear,
    attire,
    headgear,
    bgTop,
    bgBot,
    cloak,
    gem,
    accent,
    danger: Boolean(danger),
  };
}

/**
 * Render a composable Imperial Portrait Medallion SVG.
 * Uses `instanceId` + `size` in SVG `<defs>` IDs so identical characters rendered in
 * multiple panels at once never collide on gradient or clipPath IDs.
 */
export function renderPortraitMedallionSvg(opts = {}) {
  const {
    id = 'char',
    houseId = '',
    generation = 0,
    headName = '',
    kind = 'noble',
    danger = false,
    color = '',
    rank = '',
    size = 68,
    instanceId = '',
    className = 'v2-portrait-medallion',
  } = opts;

  const dna = generatePortraitDNA({ id, houseId, generation, headName, kind, color, rank, danger });
  const h = hash32(`${kind}:${id}:g${generation}:${headName}:${instanceId}`);
  const uid = `pm_${h.toString(36)}_${size}${instanceId ? '_' + sanitizeUid(instanceId) : ''}`;
  const ringCol = dna.accent;

  return `<svg class="${esc(className)}" width="${size}" height="${size}" viewBox="0 0 120 120" aria-hidden="true">
    <defs>
      <radialGradient id="${uid}_bg" cx="48%" cy="32%" r="72%">
        <stop offset="0%" stop-color="${dna.bgTop}"/>
        <stop offset="100%" stop-color="${dna.bgBot}"/>
      </radialGradient>
      <linearGradient id="${uid}_cloak" x1="15%" y1="0%" x2="85%" y2="100%">
        <stop offset="0%" stop-color="${esc(dna.cloak)}"/>
        <stop offset="100%" stop-color="#100a17"/>
      </linearGradient>
      <radialGradient id="${uid}_skin" cx="42%" cy="34%" r="70%">
        <stop offset="0%" stop-color="${dna.skin.light}"/>
        <stop offset="56%" stop-color="${dna.skin.base}"/>
        <stop offset="100%" stop-color="${dna.skin.shadow}"/>
      </radialGradient>
      <clipPath id="${uid}_clip"><circle cx="60" cy="60" r="52.5"/></clipPath>
      <clipPath id="${uid}_face"><path d="${dna.faceShape.d}"/></clipPath>
    </defs>
    <!-- Medallion Outer Bezel -->
    <circle cx="60" cy="60" r="57.2" fill="#0d0914" stroke="${ringCol}" stroke-width="3.2"/>
    <circle cx="60" cy="60" r="53.4" fill="url(#${uid}_bg)" stroke="rgba(237,203,131,0.36)" stroke-width="1.2"/>
    <g clip-path="url(#${uid}_clip)">
      <!-- Atmospheric court rim light -->
      <circle cx="80" cy="38" r="34" fill="${ringCol}" opacity="0.14"/>
      <circle cx="34" cy="96" r="26" fill="${esc(dna.cloak)}" opacity="0.22"/>
      <!-- Back Hair -->
      ${renderHairBack(dna.hairStyle, dna.hair)}
      <!-- Shoulders & Imperial Attire -->
      ${renderAttire(dna.attire, dna.cloak, ringCol, uid, dna.danger)}
      <!-- Neck & Jawline Cast Shadow -->
      <path d="M52 78 L68 78 L69.5 94 Q60 98 50.5 94 Z" fill="${dna.skin.base}"/>
      <path d="M52 79.5 Q60 88.5 68 79.5 L68.5 87 Q60 92.5 51.5 87 Z" fill="${dna.skin.shadow}" opacity="0.56"/>
      <!-- Ears & Jewelry -->
      ${renderEars(dna.skin, dna.jewelry, ringCol, dna.gem)}
      <!-- Sculpted Face Silhouette & Chiaroscuro -->
      <path d="${dna.faceShape.d}" fill="url(#${uid}_skin)"/>
      <g clip-path="url(#${uid}_face)">
        <path d="M64 26 L90 26 L90 92 L62 92 C73 82 77 68 77 54 C77 41 72 31 64 26 Z" fill="#1a0d16" opacity="0.16"/>
        <ellipse cx="45" cy="64" rx="6" ry="3.6" fill="${dna.skin.lip}" opacity="${dna.feminine ? 0.16 : 0.08}"/>
        <ellipse cx="75" cy="64" rx="6" ry="3.6" fill="${dna.skin.lip}" opacity="${dna.feminine ? 0.16 : 0.08}"/>
        ${renderMarks(dna.mark, dna.skin, ringCol)}
      </g>
      <path d="${dna.faceShape.d}" fill="none" stroke="${dna.skin.shadow}" stroke-width="0.9" opacity="0.55"/>
      <!-- Facial Features -->
      ${renderEyes(dna.eyeStyle, dna.iris, dna.skin, dna.feminine)}
      ${renderBrows(dna.browStyle, dna.hair, dna.feminine)}
      ${renderNose(dna.noseStyle, dna.skin)}
      ${renderMouth(dna.mouthStyle, dna.skin, dna.feminine)}
      <!-- Facial Hair -->
      ${renderFacialHair(dna.facialHair, dna.hair)}
      <!-- Front Hair -->
      ${renderHairFront(dna.hairStyle, dna.hair)}
      <!-- Eyewear -->
      ${renderEyewear(dna.eyewear, ringCol)}
      <!-- Headgear / Coronet -->
      ${renderHeadgear(dna.headgear, ringCol, dna.gem)}
    </g>
    <!-- Medallion Cardinal Rivets -->
    <circle cx="60" cy="3.8" r="2.5" fill="${ringCol}"/>
    <circle cx="60" cy="116.2" r="2.0" fill="${ringCol}" opacity="0.72"/>
  </svg>`;
}
