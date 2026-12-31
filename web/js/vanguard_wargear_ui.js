// StarCompany V2 — 5-Tier Elite Army, 4-Path & 5-Crisis Gradual Evolution,
// National Apex Champion (1) & Individually Kitted Space Warriors 6-Slot SVG Wargear Designer,
// Drag-and-Drop Individual Ship Embarkation, Personal Titles, & High-Stakes Revival UI.
//
// Strict Engineering Rules:
// - ZERO JS gameplay physics or pricing math (live loadout preview calls `POST /api/v2/wargear.preview`!).
// - In-universe StarCompany copy only (zero external IP references).
// - Zero-flicker morphHtml-friendly stable `data-morph-key`s and clean visual-first layout.

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function num(v, d = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : d;
}

const SLOT_META = [
  { key: 'armor_shell', label: '护甲外壳', short: '护甲' },
  { key: 'primary_weapon', label: '主战武器', short: '主武' },
  { key: 'tactical_offhand', label: '战术副手/盾', short: '副手' },
  { key: 'micro_reactor', label: '微型能源核', short: '能源' },
  { key: 'mobility_pack', label: '机动推进包', short: '推进' },
  { key: 'neural_lifesupport', label: '神经维生', short: '神经' },
];

const POSTURE_CARDS = [
  {
    key: 'mass_levy',
    icon: '🏰',
    title: '大众动员与要塞守土',
    desc: '压低常备军征募与维护成本，靠海量驻防兵团与行星要塞拖垮来敌',
  },
  {
    key: 'balanced_arms',
    icon: '⚖',
    title: '合成兵种均衡体系',
    desc: '常规步坦炮协同作战，攻守兼备、后勤稳健',
  },
  {
    key: 'elite_spearhead',
    icon: '⚡',
    title: '精兵简政·超凡突击',
    desc: '抬高单兵护甲穿甲与战神/星际战士战力，少量精锐乘快舰降维斩首',
  },
];

const ROUTE_PILLS = [
  { key: 'silicon_singularity', label: '⚙ 机械飞升 · 铁枢战法' },
  { key: 'gene_splicing', label: '🧬 基因飞升 · 血肉进化' },
  { key: 'noosphere_resonance', label: '✨ 灵能飞升 · 星渊共振' },
  { key: 'mortal_sovereign', label: '🎖 凡人巅峰 · 合成铁军' },
];

let currentRoom;
let selectedRecruitRouteKey = null;
let selectedWarriorId = null;
let selectedSlotKey = 'armor_shell';
// Discard an old draft when a completed refit changes the authoritative mount list.
const baselines = new Map();
const pendingDraftSlotsByWarrior = new Map(); // warrior_id -> { [slotKey]: item_id | null }
const livePreviewCache = new Map(); // key -> preview response from Rust/Lua

export function getSelectedVanguardWarriorId() {
  return selectedWarriorId;
}

export function setSelectedVanguardWarriorId(id) {
  selectedWarriorId = id || null;
}

export function setSelectedWargearSlot(slotKey) {
  if (SLOT_META.some((s) => s.key === slotKey)) selectedSlotKey = slotKey;
}

export function getVanguardDraftSlots(warrior) {
  if (!warrior) return {};
  const mounted = new Map((warrior.slots || []).map((s) => [s.slot, s.item_id]));
  const slots = Object.fromEntries(SLOT_META.map((s) => [s.key, mounted.get(s.key) || null]));
  const baseline = getWargearPreviewKey(warrior.id, slots);
  if (baselines.has(warrior.id) && baselines.get(warrior.id) !== baseline) resetVanguardDraftSlots(warrior.id);
  baselines.set(warrior.id, baseline);
  if (!pendingDraftSlotsByWarrior.has(warrior.id)) {
    pendingDraftSlotsByWarrior.set(warrior.id, slots);
  }
  return pendingDraftSlotsByWarrior.get(warrior.id);
}

export function setVanguardDraftSlot(warriorId, slotKey, itemIdOrNull) {
  if (!warriorId || !slotKey) return;
  const cur = pendingDraftSlotsByWarrior.get(warriorId) || {};
  livePreviewCache.delete(getWargearPreviewKey(warriorId, cur));
  cur[slotKey] = itemIdOrNull || null;
  pendingDraftSlotsByWarrior.set(warriorId, cur);
}

export function resetVanguardDraftSlots(warriorId) {
  if (!warriorId) return;
  livePreviewCache.delete(getWargearPreviewKey(warriorId, pendingDraftSlotsByWarrior.get(warriorId)));
  pendingDraftSlotsByWarrior.delete(warriorId);
}

export function setWargearPreviewResult(cacheKey, resp) {
  livePreviewCache.set(cacheKey, resp);
}

export function getWargearPreviewKey(warriorId, draftSlots) {
  return `${warriorId || ''}|${SLOT_META.map((s) => `${s.key}=${draftSlots?.[s.key] || ''}`).join(',')}`;
}

const SUITS = {
  mortal_sovereign: ['凡人巅峰', '#deebfa', '#657e97', '#233349', '#ffae53'],
  silicon_singularity: ['机械飞升', '#93edff', '#34748b', '#172537', '#68ffff'],
  gene_splicing: ['基因飞升', '#fffad6', '#d29b44', '#652c20', '#9affa7'],
  noosphere_resonance: ['灵能飞升', '#e5dbff', '#8161c4', '#29174e', '#ff91ff'],
};

const stations = ['外甲锻铸台', '主武兵工线', '副手护盾台', '微聚变核坊', '推进包工位', '神经维生室'];
// In SLOT_META order, keeping the preview serialization independent of display order.
const mountRows = [2, 3, 3, 2, 1, 1];
const GEAR_ART_BY_PART_ID = new Map([
  'wg_chain_sabre', 'wg_chain_greatsword', 'wg_chain_glaive', 'wg_resonant_chainblade',
  'wg_heavy_boltgun', 'wg_relic_twin_boltgun', 'wg_bolt_pistol', 'wg_wrist_rotary',
  'wg_storm_aegis_shield', 'wg_relic_bastion_shield', 'wg_breacher_melta_claw', 'wg_chain_bayonet',
  'wg_battle_helm', 'wg_multioptic_helm', 'wg_gene_stim_symbiote', 'wg_noosphere_crown',
  'wg_carapace_mk1', 'wg_micro_fusion_core_mk1', 'wg_assault_jump_rig', 'wg_phase_blink_fold_pack',
  'wg_bio_rending_claws', 'wg_bio_venom_stinger_tail', 'wg_arm_flamethrower', 'wg_psionic_micro_sun',
  'wg_swarm_micro_drones',
].map((id) => [id, `assets/vanguard/gear/${id}.jpg`]));

function gearArt(id, slot, blueprint = false) {
  const src = GEAR_ART_BY_PART_ID.get(id);
  return `<span class="vg-gear${blueprint ? ' vg-blueprint' : ''}" data-morph-key="gear-${h(id || slot)}">
    ${src ? `<img src="${src}" alt="" decoding="sync">` : emblem(slot)}
  </span>`;
}

function orbitalCrest() {
  return `<svg class="vg-crest" viewBox="-32 -32 64 64" aria-hidden="true">
    <g fill="none" stroke="currentColor" stroke-width="2">
      ${[0, 60, 120].map((angle) => `<path transform="rotate(${angle})" d="M-28 -4A30 12 0 0 1 29 3M27 5A30 12 0 0 1 -30 0"/>`).join('')}
    </g><path fill="currentColor" stroke="#39250e" d="M0 -26L5 -5 22 0 5 5 0 26 -5 5 -22 0 -5 -5Z"/>
  </svg>`;
}

const symbols = [
  'M4 9 12 4l5 6h6l5-6 8 5-4 9-4-1-1 17H13l-1-17-4 1ZM12 17l8 5 8-5M20 22v12',
  'M4 26 23 7l3 3 7-7 4 4-7 7 3 3-11 11-5-3-8 8ZM13 17l-3-3 7-7 3 3M22 21l5-5',
  'M20 3 35 9q0 21-15 28Q5 30 5 9ZM20 9l9 4-9 17-9-17Z',
  'M20 3 35 12v16l-15 9-15-9V12ZM13 16l7-4 7 4v8l-7 4-7-4ZM20 3v9M5 28l8-4m14 0 8 4',
  'M4 8l9 4 1 17-9-2ZM36 8l-9 4-1 17 9-2ZM16 7l4-4 4 4-4 17ZM7 31l4 5 1-4m21-1-4 5-1-4',
  'M5 23V12l7-7h16l7 7v11l-8 11H13ZM5 16l15 4 15-4M10 23l6 2 4-5 4 5 6-2M20 5v8',
];
function emblem(slot) {
  return `<svg class="vg-icon" viewBox="0 0 40 40" aria-hidden="true"><path d="${symbols[SLOT_META.findIndex((s) => s.key === slot)] || ''}"/></svg>`;
}
function art(name) {
  return `<img class="vg-art" data-morph-key="${name}" src="assets/vanguard/${name}.jpg" decoding="sync" alt="" onerror="this.hidden=true">`;
}

function sculpture(route, apex) {
  const [name, hi, mid, low, light] = SUITS[route];
  const machine = route === 'silicon_singularity';
  const gene = route === 'gene_splicing';
  const mystic = route === 'noosphere_resonance';
  const trim = apex ? '#ffce68' : hi;
  const mirror = (html) => `<g>${html}</g><g transform="translate(400 0) scale(-1 1)">${html}</g>`;
  const repeat = (n, draw) => Array.from({ length: n }, (_, i) => draw(i)).join('');
  const gradient = (id, colors) =>
    `<linearGradient id="vg-${id}" x2="85%" y2="45%">${colors
      .map((c, i) => `<stop offset="${i / (colors.length - 1)}" stop-color="${c}"/>`)
      .join('')}</linearGradient>`;
  const plate = (d, fill = 'alloy', edge = '#080f1d') =>
    `<path d="${d}" fill="${fill.startsWith('#') ? fill : `url(#vg-${fill})`}" stroke="${edge}" stroke-width="1.6" stroke-linejoin="round"/>`;
  const seam = (d, stroke = trim, width = 1.5) =>
    `<path d="${d}" stroke="${stroke}" stroke-width="${width}" fill="none"/>`;
  const shoulder = machine
    ? 'M54 95H113L135 111L119 144H56L43 130Z'
    : gene
      ? 'M41 152Q61 62 134 111L119 153Q79 130 41 152Z'
      : mystic
        ? 'M38 72L123 111L131 151L77 139Z'
        : 'M46 131L59 99L105 92L133 111L118 151L55 150Z';
  return `<svg class="vg-suit" data-morph-key="sculpture-${route}" viewBox="0 0 400 480" role="img" aria-label="${name}">
    <defs>
      ${gradient('alloy', [hi, mid, low, mid, low])}
      ${gradient('facet', [mid, hi, mid, low])}
      ${gradient('iron', ['#506179', '#172031', '#050910', '#31394b'])}
      ${gradient('gilt', ['#8a4d21', '#fff3ae', '#d28b38', '#673216'])}
      <radialGradient id="vg-core"><stop stop-color="white"/><stop offset=".45" stop-color="${light}"/><stop offset="1" stop-color="${low}"/></radialGradient>
    </defs>
    <ellipse cx="200" cy="452" rx="157" ry="19" stroke="${mid}" fill="#040713"/>
    <ellipse cx="200" cy="450" rx="138" ry="13" stroke="${light}" opacity=".55" stroke-dasharray="23 5"/>
    <g fill="none" stroke="${trim}" opacity=".35">
      <circle cx="200" cy="195" r="167" stroke-dasharray="2 8" stroke-width="6"/>
      <circle cx="200" cy="195" r="158"/>
    </g>
    ${
      apex || mystic
        ? `<g stroke="${trim}" fill="none">
      <circle cx="200" cy="85" r="65"/><circle cx="200" cy="85" r="70" stroke-dasharray="1 4" stroke-width="7"/>
      ${repeat(21, (i) => `<path transform="rotate(${i * 9 - 90} 200 85)" d="M198 26L200 1 202 26" fill="${trim}"/>`)}
    </g>`
        : ''
    }
    ${mirror(`
      ${
        apex || mystic
          ? plate('M200 96L106 106Q163 296 43 437L159 417L200 298Z', mystic ? '#321958' : '#741b30', trim) +
            seam('M110 413Q166 301 146 238L134 395', '#0a0c22', 12)
          : ''
      }
      <!-- Dorsal thrusters and joint harness -->
      ${plate('M104 178L101 73L120 54H145L166 113L152 196Z', 'iron')}
      ${plate('M113 113V73L128 63H141V109Z')}
      ${repeat(4, (i) => seam(`M119 ${78 + i * 7}h17`, light, 2))}
      ${machine ? repeat(3, (i) => plate(`M${65 + 16 * i} 110v-${70 - i * 9}h12V110Z`, 'iron', hi)) : ''}
      ${gene ? repeat(3, (i) => plate(`M129 127Q${70 + i * 14} 110 ${54 + i * 21} ${64 - i * 13}Q114 94 138 102Z`, 'gilt')) : ''}
      ${plate('M200 89L107 111L70 175L59 260L94 271L125 169L154 229L119 424H168L200 277Z', 'iron')}
      <!-- Femoral shells, floating knee and sabatons -->
      ${plate('M143 243L197 251L176 322L128 332L119 306Z')}
      ${plate('M139 251L176 266L157 311L127 302Z', 'facet')}
      ${seam('M141 268L167 278M137 276L163 286M133 284L159 294', low, 4)}
      ${plate('M123 333L169 334L162 414L119 430L100 405Z')}
      ${plate('M117 347L141 358L130 411L111 417Z', 'facet')}
      ${seam('M152 353L144 408', light, 2)}
      ${plate('M116 316L139 304L173 317L164 343L138 356L113 342Z', 'iron', trim)}
      ${plate('M121 321L138 311L163 321L139 342Z', 'facet')}
      ${plate('M105 407L151 414L165 431V451L73 453L77 432Z', 'iron')}
      ${plate('M106 414L149 423L134 441L76 439L89 424Z')}
      ${seam('M81 446H141L157 439', trim, 2)}
      <!-- Rib and abdominal lamellae -->
      ${repeat(5, (i) => plate(`M200 ${144 + i * 16}l-59 -14 10 22 49 14Z`, i % 2 ? 'iron' : 'alloy'))}
      ${plate('M200 227L131 210L117 256L149 251L166 237L200 268Z', 'alloy', trim)}
      ${plate('M200 212L142 207L136 227L200 238Z', 'iron')}
      ${repeat(3, (i) => plate(`M${147 + i * 16} ${210 + i * 2}l12 2-2 14-12 -2Z`, apex ? 'gilt' : 'facet'))}
      <!-- Vambrace, pistons and knuckles -->
      ${plate('M69 127L114 131L110 181L74 193L55 168Z')}
      ${repeat(4, (i) => seam(`M69 ${151 + i * 8}l38 -3`, low, 4))}
      ${plate('M53 186L87 175L108 198L95 249L49 240L42 208Z')}
      ${plate('M48 202L71 188L67 236L51 231Z', 'facet')}
      ${seam('M81 195L76 233', light, 3)}
      ${repeat(4, (i) => plate(`M${51 + i * 11} 249l10 2-2 22-10 -2Z`, 'iron', mid))}
      <!-- Pauldrons and gorget -->
      ${plate(shoulder, 'alloy', trim)}
      ${plate('M61 123L82 105L111 111L98 134L72 137Z', 'iron')}
      ${
        machine
          ? repeat(4, (i) => seam(`M${72 + i * 7} 118v12`, light, 3))
          : seam('M73 117L83 128L102 115M80 115L84 120L94 114', trim, 3)
      }
      ${plate('M200 102L127 80L135 122L159 154L200 174Z', 'iron', trim)}
      ${plate('M200 121L149 99L123 111L139 151L200 169Z', 'facet')}
      ${plate('M200 136L137 114L150 138L200 161Z', apex ? 'gilt' : 'alloy')}
      ${repeat(3, (i) => seam(`M${151 + i * 6} ${124 + i * 7}L195 ${140 + i * 6}`, gene ? hi : low, 2))}
      ${gene ? seam('M134 121Q126 149 182 157Q137 163 131 131', hi, 3) : ''}
    `)}
    ${plate('M184 221L200 213L216 221L200 246Z', 'gilt')}
    <circle cx="200" cy="185" r="25" fill="url(#vg-iron)" stroke="${trim}" stroke-width="3"/>
    <circle cx="200" cy="185" r="19" stroke="${light}" stroke-width="3" stroke-dasharray="7 3"/>
    <circle cx="200" cy="185" r="14" fill="url(#vg-core)"/>
    ${plate('M169 79L174 54L187 42H213L226 54L231 79L218 101L200 113L182 101Z', 'alloy', trim)}
    ${mirror(`
      ${plate('M200 48L184 51L174 69L200 75Z', 'facet')}
      ${plate('M200 75L173 64L181 86L190 83L200 102Z', 'iron')}
      ${seam('M178 71L198 78', light, 4)}
      ${plate('M200 85L190 89L188 100L200 109Z', gene ? 'gilt' : 'iron')}
      ${seam('M194 91v9', hi)}
      ${mystic ? plate('M196 64L155 11L173 62L201 75Z', 'facet', hi) : ''}
      ${machine ? plate('M172 52H182V94H167V65Z', 'iron', light) : ''}
      ${apex ? plate('M200 55L170 32L179 56L200 66Z', 'gilt', trim) : ''}
    `)}
    ${machine ? '<circle cx="200" cy="76" r="9" fill="url(#vg-core)"/>' : ''}
    ${gene || apex || mystic ? plate('M194 53L200 18L206 53L200 70Z', 'gilt', trim) : ''}
    <!-- Rail lance and heraldic buckler -->
    <g transform="rotate(12 67 262)">
      ${plate('M49 212H75V254L90 273V323H70V392H43V282L54 259Z', 'iron')}
      ${plate('M40 269H73L66 359H38Z', 'alloy', trim)}
      ${repeat(6, (i) => seam(`M46 ${281 + i * 11}h16`, low, 5))}
      ${seam('M48 364V389M58 364V389', light, 3)}
    </g>
    ${plate('M288 224L333 204L372 224L362 312L330 351L295 307Z', 'iron', trim)}
    ${plate('M296 231L333 214L364 231L354 302L330 336L303 300Z', 'alloy')}
    ${plate('M310 246L333 225L350 246L330 310Z', apex ? 'gilt' : 'iron')}
    ${seam('M320 247L332 262L343 247M332 262L330 290', light, 3)}
  </svg>`;
}

function statusPillHtml(w) {
  switch (w.status_kind) {
    case 'ship':
      return `<span class="v2-pill v2-pill-cyan">🚀 ${escapeHtml(w.location_label_zh || '在舰待命')}</span>`;
    case 'planet':
      return `<span class="v2-pill v2-pill-good">🛡 ${escapeHtml(w.location_label_zh || '驻防星球')}</span>`;
    case 'recovering':
      return `<span class="v2-pill v2-pill-warn">🏥 ${escapeHtml(w.location_label_zh || '恢复中')}</span>`;
    case 'fallen':
      return `<span class="v2-pill v2-pill-danger">🕯 陨落待复活 · 核心 ${pct(w.core_integrity_bp)}</span>`;
    case 'hall_of_heroes':
      return `<span class="v2-pill v2-pill-purple">🏛 永铭英灵殿</span>`;
    default:
      return `<span class="v2-pill">${escapeHtml(w.location_label_zh || '')}</span>`;
  }
}

const h = escapeHtml;
const pct = (bp) => (bp == null ? '—' : `${num(bp) / 100}%`);
const gen = (n) => (n == null ? '—' : `第${num(n)}代`);
const slotMeta = (key) => SLOT_META.find((s) => s.key === key);
const filters = { lord: 'armor_shell', corp: 'armor_shell' };

const bladeParts = new Set([
  'wg_chain_sabre', 'wg_chain_greatsword', 'wg_chain_glaive', 'wg_resonant_chainblade',
  'wg_chain_bayonet', 'wg_psionic_void_glaive', 'wg_primarch_sunder_blade', 'wg_breacher_melta_claw',
  'wg_bio_rending_claws', 'wg_bio_venom_stinger_tail',
]);
function statOrder(p) {
  if (bladeParts.has(p.id)) return ['破防', '震慑', '穿', '火力'];
  if (p.slot === 'primary_weapon' || ['wg_bolt_pistol', 'wg_wrist_rotary', 'wg_arm_flamethrower', 'wg_swarm_micro_drones'].includes(p.id))
    return ['火力', '穿', '震慑', '破防'];
  if (p.slot === 'micro_reactor') return ['供能', '散热', '产热', '质量'];
  if (['mobility_pack', 'neural_lifesupport'].includes(p.slot)) return ['防御', '耗能', '产热', '质量'];
  return ['甲', '防御', '耗能', '质量'];
}

function chips(p, compact = false, limit = compact ? 2 : Infinity) {
  if (!p) return '';
  const stats = new Map([
    ['甲', p.armor_tier],
    ['穿', p.penetration],
    ['供能', p.power_output],
    ['火力', p.firepower],
    ['防御', p.defense],
    ['耗能', p.power_draw],
    ['散热', p.heat_capacity],
    ['产热', p.heat_gen],
    ['震慑', p.shock_pressure],
    ['破防', p.fort_breach_bp],
    ['质量', p.mass],
  ]);
  const ordered = [...new Set([...statOrder(p), ...stats.keys()])];
  return `<span class="vg-chips">${compact ? '图纸' : ''}${ordered
    .map((label) => [label, stats.get(label)])
    .filter(([, value]) => value)
    .slice(0, limit)
    .map(([k, v]) => `<span>${k} ${k === '破防' ? pct(v) : num(v)}</span>`)
    .join('')}</span>`;
}
function piece(item, part) {
  return `<strong>${h(item.label_zh)}</strong>
    <span class="vg-grade"><b>${gen(item.forged_gen)}</b> 品质 ${pct(item.quality_bp)}</span>${chips(part, true)}`;
}
// Native 864 × 1152 pixels, in SLOT_META order: shell, weapon, offhand, core, pack, temple.
const portraits = {
  mortal_sovereign: {
    warrior: ['mortal_warrior', '铁誓破阵者', [[262, 303], [212, 634], [731, 554], [425, 361], [584, 154], [390, 245]]],
    apex: ['mortal_apex', '万军执旗者', [[286, 377], [186, 593], [738, 591], [517, 406], [625, 258], [419, 324]]],
  },
  gene_splicing: {
    warrior: ['gene_warrior', '原铸异骸卫', [[340, 445], [155, 760], [755, 740], [575, 465], [495, 270], [515, 290]]],
    apex: ['gene_apex', '创世血肉原体', [[305, 480], [145, 545], [755, 560], [495, 555], [695, 165], [395, 315]]],
  },
  silicon_singularity: {
    warrior: ['silicon_warrior', '铁枢融合卫', [[285, 385], [195, 650], [735, 640], [570, 445], [680, 185], [380, 210]]],
    apex: ['silicon_apex', '超智终裁战神', [[265, 425], [185, 675], [725, 645], [515, 505], [655, 195], [385, 290]]],
  },
  noosphere_resonance: {
    warrior: ['psionic_warrior', '星渊虚影卫', [[420, 340], [255, 485], [565, 815], [525, 465], [565, 290], [415, 195]]],
    apex: ['psionic_apex', '星渊虚空巫王', [[260, 385], [320, 445], [565, 780], [525, 435], [650, 290], [385, 190]]],
  },
};

function leaders(points, draft, reverseArms) {
  return `<svg class="vg-links" viewBox="0 0 864 1152" aria-hidden="true">
    ${SLOT_META.map(({ key }, i) => {
      const [x, y] = points[i];
      const left = mountColumn(i, reverseArms) === 1;
      const level = mountRows[i] * 384 - 192;
      const bend = left ? Math.min(x, 155) : Math.max(x, 709);
      return `<g class="${key === selectedSlotKey ? 'chosen' : draft[key] ? 'fitted' : ''}" data-vanguard-select-slot="${key}">
        <path d="M${left ? 0 : 864} ${level}H${left ? 42 : 822}L${bend} ${y}H${x}"/>
        <circle cx="${x}" cy="${y}" r="12"/><circle cx="${x}" cy="${y}" r="5" fill="currentColor"/>
      </g>`;
    }).join('')}
  </svg>`;
}

function mountColumn(i, reverseArms) {
  if (i === 1 || i === 2) return (i === 1) !== reverseArms ? 1 : 3;
  return i === 0 || i === 5 ? 1 : 3;
}

function rig(w, route, draft, items, parts) {
  const [name, , , , light] = SUITS[route];
  const apex = w?.is_apex === true;
  const [file, title, points] = portraits[route][apex ? 'apex' : 'warrior'];
  const reversed = false;
  return `<div class="vg-rig ${apex ? 'vg-apex' : ''}" data-morph-key="vg-rig" style="--light:${light}">
    ${art(apex ? 'armory_apex_vault' : 'armory_bay_bg')}
    ${apex ? `<div class="vg-heraldry" data-morph-key="vg-heraldry">${orbitalCrest()}国家顶点战神 · 唯一</div>` : ''}
    <div class="vg-axis" data-morph-key="vg-axis">
      ${sculpture(route, apex)}
      <div class="vg-portrait" data-morph-key="portrait-${file}">
        ${art('armor_' + file)}
        ${leaders(points, draft, reversed)}
      </div>
    </div>
    ${SLOT_META.map(({ key, label }, i) => {
      const item = items.get(draft[key]);
      const current = w?.slots?.find((s) => s.slot === key)?.item_id;
      return `<button type="button" class="vg-tile vg-slot" style="--row:${mountRows[i]};--col:${mountColumn(i, reversed)}"
        aria-pressed="${key === selectedSlotKey}" data-vanguard-select-slot="${key}" data-morph-key="mount-${key}">
        <span class="vg-line">${gearArt(item?.part_id, key)}${label}${(current || null) !== (draft[key] || null) ? '<b>试装</b>' : ''}</span>
        ${item ? piece(item, parts.get(item.part_id)) : `<strong>${draft[key] ? '库存已变动' : '空置'}</strong><small>${w ? '选取军械' : '待战士入列'}</small>`}
      </button>`;
    }).join('')}
    <span class="vg-caption">${name} · ${title}</span>
  </div>`;
}

function gauges(stats, preview) {
  // Armor and penetration share a 1400-point dial (vanguard_wargear.lua). Never clamp the readout here.
  const gauges = [
    ['供能', stats.power_draw, stats.power_output, '#63e6cf'],
    ['热负荷', stats.heat_gen, stats.heat_capacity, '#ff9c70'],
    ['护甲', stats.armor_tier, null, '#efcc79'],
    ['穿甲', stats.penetration, null, '#7dcfff'],
  ];
  return `<div data-morph-key="vg-meters" class="vg-gauges">
    ${gauges
      .map(
        ([k, v, cap, color]) => `<div style="--ink:${color}" data-morph-key="meter-${k}">
      <div class="vg-between">${k}<b>${num(v)}${cap != null ? ` / ${num(cap)}` : ''}</b></div>
      <progress aria-label="${k}" max="${cap == null ? 1400 : Math.max(1, num(cap))}" value="${num(v)}"></progress></div>`,
      )
      .join('')}
  </div>
  <div class="vg-line" aria-live="polite" data-morph-key="vg-report">
    <b>${preview?.pending ? '校验中 · 现役参数' : preview?.ok ? '试装参数' : '现役参数'}</b>
    火力 ${num(stats.firepower)} · 防御 ${num(stats.defense)} · 震慑 ${num(stats.shock_pressure)} · 质量 ${num(stats.total_mass)}
    <span class="v2-danger">${h(preview?.error_zh || stats.errors?.join('；') || (stats.valid === false ? '装配未通过校验' : ''))}</span>
  </div>
  <details class="v2-fold" data-fold-key="vg_stats" data-morph-key="vg-stats"><summary>作战详报</summary>
    <div class="v2-fold-body">破防 ${pct(stats.fort_breach_bp)} · 跳帮规避 ${pct(stats.pd_evasion_bp)} · 自愈 ${pct(stats.regen_bp)} · 机动 ${pct(stats.mobility_bp)} · 凝聚力 ${num(stats.cohesion)} · 凝聚光环 ${pct(stats.cohesion_aura_bp)}</div>
  </details>`;
}
function showcase(w, draft, item, part, preview, changed) {
  const key = selectedSlotKey;
  const installed = w.slots?.find((s) => s.slot === key)?.item_id || null;
  const staged = installed !== draft[key];
  const stats = changed ? preview?.stats : w.stats;
  const suitStat = key === 'neural_lifesupport' ? stats?.cohesion_aura_bp
    : key === 'mobility_pack' ? stats?.pd_evasion_bp : null;
  const canSubmit = changed && preview?.ok && preview.stats && preview.stats.valid !== false;
  return `<section class="vg-showcase" data-morph-key="vg-showcase">
    ${gearArt(item?.part_id, key)}
    <div class="vg-stack" aria-live="polite">
      <div class="vg-line"><small>实时军械展示台 ／ ${slotMeta(key).label}</small>
        <b class="vg-state ${staged ? 'vg-amber' : 'v2-good'}">${staged ? '试装中 · 待提交' : installed ? '现役' : '空置'}</b></div>
      <strong class="vg-title">${item ? h(item.label_zh) : draft[key] ? '库存已变动' : staged ? '卸空槽位' : '从军械架选取部件'}</strong>
      ${item ? `<div class="vg-grade"><b>${gen(item.forged_gen)}</b> 品质 ${pct(item.quality_bp)}
        ${suitStat != null ? ` · 整套${key === 'mobility_pack' ? '跳帮规避' : '凝聚光环'} ${pct(suitStat)}` : ''}</div>
        ${chips(part, true, 4)}` : ''}
    </div>
    <div class="vg-stack">
      <button type="button" class="v2-btn v2-btn-primary" data-vg-commit-refit="${h(w.id)}" ${canSubmit ? '' : 'disabled'}>提交换装工单</button>
      <button type="button" class="v2-btn" data-vg-revert="${h(w.id)}" ${changed ? '' : 'disabled'}>撤销全部试装</button>
    </div>
  </section>`;
}

function rack(w, draft, options, parts) {
  const key = selectedSlotKey;
  const button = (id, body) => `<button type="button" class="vg-tile" data-morph-key="rack-${h(id) || 'empty'}"
    data-vg-slot-picker="${h(w.id)}" data-slot-key="${key}" value="${h(id)}" aria-pressed="${(draft[key] || '') === id}">${body}</button>`;
  return `<section data-morph-key="vg-rack" class="vg-stack">
    <div class="vg-between"><strong>军械架 · ${slotMeta(key).label}</strong></div>
    <div class="vg-grid">
      ${options.map((it) => button(it.item_id, `<span class="vg-line">${gearArt(it.part_id, key)}${it.equipped_by ? '现役' : '可试装'} ${parts.get(it.part_id)?.apex_only ? '· 战神专属' : ''}</span>${piece(it, parts.get(it.part_id))}`)).join('')}
      ${button('', '<strong>卸空槽位</strong>')}
    </div>
    ${!options.length ? '<small>暂无适用部件，可在下方军械署锻造。</small>' : ''}
  </section>`;
}
export function vanguardPortrait(route, kind) {
  const file = portraits[route]?.[kind]?.[0];
  return file ? `<img class="vg-likeness" src="/assets/vanguard/armor_${file}.jpg" decoding="sync" alt="">` : '';
}

function serviceBadges(w) {
  return `${w.is_monarch_self ? '<span class="v2-pill v2-pill-gold">👑 皇帝御驾</span>' : ''}
    <span class="${w.readiness_bp < 10000 ? 'vg-amber' : 'v2-good'}">战备 ${pct(w.readiness_bp)}</span>`;
}

const starMap = '<button type="button" class="v2-btn v2-btn-sm" data-jump-tab="ideology" data-jump-society-page="horizon">✦ 飞升星图</button>';
const selectable = (g) => !g.superseded && (g.warrior_unlocked || g.apex_unlocked);

function routeCard(g, selected) {
  const hint = g.warrior_unlocked ? g.apex_gate_hint_zh : g.warrior_gate_hint_zh;
  const stage = (open, name) => `<span class="${open ? 'v2-good' : ''}">${open ? '✓' : '锁'} ${name}</span>`;
  return `<article class="vg-route" data-morph-key="vg-route-${h(g.route_key)}">
    <button type="button" data-vg-recruit-route="${h(g.route_key)}" aria-pressed="${selected}" ${selectable(g) ? '' : 'disabled'} title="${h(hint)}">
      ${vanguardPortrait(g.route_key, 'warrior')}
      <span><b>${h(g.label_zh)}</b><small>${g.superseded ? '已取代' : g.is_active_path ? '当前路线' : selected ? '已选征募' : selectable(g) ? '可选' : '未解锁'}</small></span>
      <progress aria-label="${h(g.label_zh)}解锁进度" max="10000" value="${h(g.progress_bp)}"></progress>
      <span class="vg-chips">${stage(g.warrior_unlocked, '一阶·战士')}${stage(g.apex_unlocked, '二阶·冠军')}</span>
      <small class="vg-hint">${h(hint)}</small>
    </button>
    ${g.superseded || (g.warrior_unlocked && g.apex_unlocked) ? '' : g.route_key === 'mortal_sovereign'
      ? '<small>龙骨与重炮 · 一阶 G3 / 二阶 G4</small>' : starMap}
  </article>`;
}

function recruitHall(vg, planets, capital, incumbent, job) {
  const gates = vg.route_gates || [];
  const gate = gates.find(g => g.route_key === selectedRecruitRouteKey && selectable(g))
    || gates.find(g => g.route_key === vg.active_route_key) || gates[0];
  if (!gate) return '';
  if (selectedRecruitRouteKey !== gate.route_key) selectedRecruitRouteKey = null;
  const rk = gate.route_key;
  const fields = `<input type="hidden" name="route_kind" value="${h(rk)}">
    <div class="vg-line">
      <select class="v2-select" aria-label="遴选星球" name="planet_id">
        ${planets.map(p => `<option value="${h(p.id)}">${h(p.name)}</option>`).join('') || '<option value="">暂无可用兵源星</option>'}
      </select>
      <input class="v2-input" name="custom_name" aria-label="自定义名号" placeholder="自定义名号（选填）">
    </div>`;
  const apexOpen = gate.apex_unlocked && !gate.superseded;
  const seat = incumbent || job;
  const apexDetails = seat ? `<div class="vg-stack" data-morph-key="vg-seat-summary">
    <strong>${seat.is_monarch_self ? '👑 皇帝御驾 · ' : ''}${incumbent
      ? h(incumbent.name) : `觉醒锻造中 · 余 ${h(job.days_left)} 日 ${h(job.custom_name)}`}</strong>
    ${incumbent ? `${statusPillHtml(incumbent)}
      <button type="button" class="v2-btn" data-vanguard-pick="${h(incumbent.id)}">检阅国家冠军</button>` : ''}
  </div>` : `<form class="vg-stack" data-form-vg-recruit data-morph-key="vg-recruit-apex">
    ${!apexOpen ? `<div class="vg-amber">${h(gate.apex_gate_hint_zh)} ${rk !== 'mortal_sovereign' ? starMap : ''}</div>` : ''}
    ${fields}
    <input type="hidden" name="capital_planet_id" value="${h(capital)}">
    <div>${h(vg.apex_cost_cr)} Cr · 兵源 ${h(vg.apex_manpower_draft)} 人 · ${h(vg.apex_awaken_days)} 日 · 维保 ${h(vg.apex_monthly_upkeep_cr)} Cr/月</div>
    <button type="submit" class="v2-btn v2-btn-amber" data-vg-recruit-kind="apex" ${apexOpen && planets.length ? '' : 'disabled'}>册封臣下觉醒冠军</button>
    <div class="vg-self">${h(vg.apex_monarch_self_cost_cr)} Cr · 0 征兵（于首都启封）· ${h(vg.apex_awaken_days)} 日 · 维保 ${h(vg.apex_monthly_upkeep_cr)} Cr/月</div>
    <small class="vg-warning">⚠ 代价：皇帝登舰或离京出征期间，全部直辖星行政/建设/征兵操控将被锁定，班师回首都下舰即恢复亲政（封臣与总督星自主运作不受影响）！</small>
    <button type="submit" class="v2-btn v2-btn-amber" data-vg-recruit-kind="monarch_self" ${apexOpen && capital ? '' : 'disabled'}>👑 皇帝亲身自我改造（御驾亲征）</button>
  </form>`;
  return `<section class="vg-stack" data-morph-key="vg-recruit-hall">
    <strong>精英征募与飞升解锁大厅</strong>
    <div class="vg-routes">${gates.map(g => routeCard(g, g === gate)).join('')}</div>
    <div class="vg-recruits" data-morph-key="vg-recruit-row">
      <form class="vg-stack vg-enlist" data-morph-key="vg-recruit" data-form-vg-recruit>
        <header>${vanguardPortrait(rk, 'warrior')}<div><strong>⚔ 遴选星际战士</strong><b>${h(gate.warrior_title_zh)}</b></div></header>
        <div>本次造价 <b>${h(vg.next_warrior_cost_cr)} Cr</b>（战舰级累进造价 · 无硬人数上限）</div>
        <div>月度维保 <b>${h(vg.warrior_monthly_upkeep_cr)} Cr/月</b>（欠饷将自然衰减战备）</div>
        <div>遴选兵源 ${h(vg.warrior_manpower_draft)} 人 · 工期 ${h(vg.warrior_recruit_days)} 日</div>
        ${!gate.warrior_unlocked || gate.superseded ? `<div class="vg-amber">${h(gate.warrior_gate_hint_zh)}</div>` : ''}
        ${fields}
        <button type="submit" class="v2-btn v2-btn-primary" data-vg-recruit-kind="warrior" ${gate.warrior_unlocked && !gate.superseded && planets.length ? '' : 'disabled'}>⚔ 遴选星际战士</button>
      </form>
      <article class="vg-stack vg-enlist vg-crown" data-morph-key="vg-crown">
        <header>${vanguardPortrait(seat?.route_kind || rk, 'apex')}<div>
          <strong>👑 圣殿与桂冠殿堂 · 国家冠军（唯一席位）</strong>
          <b>${h(incumbent?.title_zh || gates.find(g => g.route_key === job?.route_kind)?.apex_title_zh || gate.apex_title_zh)}</b>
          <button type="button" class="v2-btn v2-btn-sm" data-jump-tab="council" data-jump-section="inner" data-jump-society-subtab="wings">🎭 查看圣殿与桂冠殿堂</button>
        </div></header>
        ${apexDetails}
      </article>
    </div>
  </section>`;
}

function warriorCard(w) {
  const mobile = ['planet', 'ship'].includes(w.status_kind);
  return `<button type="button" class="vg-tile" data-morph-key="vg-card-${h(w.id)}" data-vanguard-pick="${h(w.id)}"
    aria-pressed="${w.id === selectedWarriorId}" draggable="${mobile}" data-drag-warrior-id="${h(w.id)}">
    <strong>${w.is_apex ? orbitalCrest() : ''}${h(w.name)} ${h(w.honorific_title)}</strong>
    <span>${h(w.title_zh)} · 生命 ${pct(w.hp_bp)}</span>${statusPillHtml(w)} ${serviceBadges(w)}
    <small>甲 ${num(w.stats?.armor_tier)} · 穿 ${num(w.stats?.penetration)} · 战 ${num(w.xp_battles)} · 斩 ${num(w.kills_total)}</small>
  </button>`;
}

function casket(w, pending) {
  return `<div class="vg-casket" data-morph-key="vg-casket">
    <svg viewBox="0 0 160 200" aria-hidden="true">
      <circle cx="80" cy="97" r="73" fill="none" stroke="#ed9975" stroke-dasharray="1 6" stroke-width="6"/>
      <path d="M45 12H115L134 61L110 185H50L26 61Z" stroke="#ffcc93" stroke-width="3" fill="#361b29"/>
      <path d="M55 22H105L122 61L100 175H60L38 61Z" stroke="#eb765c" fill="#120e19"/>
      <path d="M80 30V166M18 76H142M30 110H130" stroke="#ec8b6d"/>
      <path d="M80 46L100 83L80 124L60 83Z" fill="#ff715a" stroke="#ffe7bb"/>
      <path d="M80 64L91 83L80 106L69 83Z" fill="#fff5dd"/>
    </svg>
    <div class="vg-stack"><strong class="vg-title">英魂休眠棺 · ${h(w.name)}</strong>
      核心完好度 ${pct(w.core_integrity_bp)} · 已抢救 ${num(w.revivals_attempted)} 次
      <small>复生保留战功与装甲。抢救失败将折损核心。</small>
      ${['std', 'deluxe']
        .map(
          (
            k,
            i,
          ) => `<button class="v2-btn" type="button" data-morph-key="revive-${k}" data-vg-revive="${h(w.id)}" data-deluxe="${i}" ${pending ? 'disabled' : ''}>
        ${i ? '圣匣抢救' : '标准复活'} · ${pct(w['revival_' + k + '_chance_bp'])} · ${num(w['revival_' + k + '_cost_cr'])} 信用点</button>`,
        )
        .join('')}
    </div></div>`;
}

export function renderLordVanguardStudioHtml(view, myFleets = [], myShips = [], openFoldKeys = new Set(), ownedPlanets = []) {
  if (currentRoom !== undefined && view?.room_id !== currentRoom) resetWargear();
  currentRoom = view?.room_id;
  const vg = view?.military?.vanguard;
  if (!vg || typeof vg !== 'object') return '';

  const evo = vg.evolution || {};
  const crisisEvos = Array.isArray(vg.crisis_evolutions) ? vg.crisis_evolutions : [];
  const warriors = Array.isArray(vg.warriors) ? vg.warriors : [];
  const allChamps = [];
  if (vg.apex) allChamps.push(vg.apex);
  for (const w of warriors) allChamps.push(w);

  if (!selectedWarriorId || !allChamps.some((x) => x.id === selectedWarriorId)) {
    selectedWarriorId = allChamps[0]?.id || null;
  }
  const activeChamp = allChamps.find((x) => x.id === selectedWarriorId) || null;
  const armory = Array.isArray(vg.armory) ? vg.armory : [];
  const armoryById = new Map(armory.map((it) => [it.item_id, it]));
  const catalog = Array.isArray(vg.catalog) ? vg.catalog : [];
  const recruitQueue = Array.isArray(vg.recruit_queue) ? vg.recruit_queue : [];
  const forgeQueue = Array.isArray(vg.forge_queue) ? vg.forge_queue : [];
  const refitQueue = Array.isArray(vg.refit_queue) ? vg.refit_queue : [];
  const revivalQueue = Array.isArray(vg.revival_queue) ? vg.revival_queue : [];
  const shipsList = (Array.isArray(myShips) ? myShips : []).filter((s) => s && num(s.hp_milli, 0) > 0);
  const opPlanets = (Array.isArray(ownedPlanets) ? ownedPlanets : []).filter(
    (p) => p && (p.stage === 'operational' || p.stage?.kind === 'operational'),
  );
  const capital = view.my_polity?.capital_planet_id || view.polity?.capital_planet_id || opPlanets[0]?.id || '';
  const incumbent = vg.apex?.status_kind === 'hall_of_heroes' ? null : vg.apex;
  const apexJob = recruitQueue.find(j => j.is_apex);
  const activeCount = warriors.filter(w => w.status_kind !== 'fallen' && w.status_kind !== 'hall_of_heroes').length;

  const draftSlots = activeChamp ? getVanguardDraftSlots(activeChamp) : {};
  const pvKey = activeChamp ? getWargearPreviewKey(activeChamp.id, draftSlots) : '';
  const changed = activeChamp && baselines.get(activeChamp.id) !== pvKey;
  const livePv = changed && pvKey ? livePreviewCache.get(pvKey) : null;
  const selectedItem = armoryById.get(draftSlots[selectedSlotKey]);
  const dispStats = livePv?.stats || activeChamp?.stats || {};
  const slotArmoryOptions = armory.filter(
    (it) => it.slot === selectedSlotKey && (!it.equipped_by || it.equipped_by === activeChamp?.id),
  );

  const w = activeChamp;
  const routeKey = w?.route_kind || evo.route_key;
  const route = Object.hasOwn(SUITS, routeKey) ? routeKey : 'mortal_sovereign';
  const parts = new Map(catalog.map((p) => [p.id, p]));
  const mobile = ['ship', 'planet'].includes(w?.status_kind);
  return `<section class="vg vg-stack" data-morph-key="lord-vanguard-studio">
    <div class="vg-between" data-morph-key="vg-heading">
      <strong class="vg-title">国家冠军与星际战士 · 装甲整备殿</strong>
      <span>国家冠军 ${incumbent ? '在任' : apexJob ? '觉醒中' : '虚席'} · 现役战士 ${activeCount} 名 · 月度战舰级维保 ${h(vg.total_vanguard_monthly_upkeep_cr)} Cr/月</span>
    </div>
    <aside class="vg-royal-alert" role="alert" data-morph-key="vg-royal-alert" ${vg.monarch_away_direct_rule_locked ? '' : 'hidden'}>
      ${vg.monarch_away_direct_rule_locked ? `
        <strong>⚠ 御驾离京 · ${h(vg.monarch_away_reason_zh)}</strong>
        ${vg.apex ? `<button type="button" class="v2-btn" data-vanguard-pick="${h(vg.apex.id)}">检阅御驾 · 前往登舰坞</button>` : ''}
      ` : ''}
    </aside>
    ${recruitHall(vg, opPlanets, capital, incumbent, apexJob)}
    <div class="vg-roster" data-morph-key="vg-roster-list">${allChamps.map(warriorCard).join('')}</div>
    <div class="vg-dock" ${w ? '' : 'hidden'} data-morph-key="vg-drag-dock">
      <div class="vg-between"><b>个人登舰坞 · 拖入一名战士</b>
        ${
          mobile
            ? `<div class="vg-line" data-morph-key="dispatch-${h(w.id)}">${h(w.name)}
          <select class="v2-select" aria-label="调遣目的地" data-vg-embark-select="${h(w.id)}">
            <option value="">下舰驻防</option>${shipsList.map((s) => `<option value="${h(s.id)}" ${w.location_id === s.id ? 'selected' : ''}>${h(s.name)}</option>`).join('')}
          </select><button type="button" class="v2-btn" data-vg-embark-apply="${h(w.id)}">确认调遣</button></div>`
            : ''
        }
      </div>
      <div class="vg-berths">
        <div data-morph-key="dock-ground" data-vg-drop-ship="">下舰驻防星球</div>
        ${shipsList
          .map(
            (s) => `<div data-morph-key="dock-${h(s.id)}" data-vg-drop-ship="${h(s.id)}"><strong>${h(s.name)}</strong>
          <small>${
            allChamps
              .filter((x) => x.status_kind === 'ship' && x.location_id === s.id)
              .map((x) => h(x.name))
              .join('、') || '空位'
          }</small></div>`,
          )
          .join('')}
      </div>
    </div>
    <div class="vg-stack" data-morph-key="vg-inspector">
      ${
        w
          ? `<div class="vg-between" data-morph-key="identity-${h(w.id)}">
        <div><strong class="vg-title">${w.is_apex ? orbitalCrest() : ''}${h(w.name)} ${h(w.honorific_title)}</strong>
          ${statusPillHtml(w)} ${serviceBadges(w)} <small>${h(w.title_zh)} · 战 ${num(w.xp_battles)} · 斩 ${num(w.kills_total)} · 复生 ${num(w.revivals_succeeded)}</small></div>
        <form class="vg-line" data-form-vg-customize="${h(w.id)}">
          <input class="v2-input" aria-label="名号" name="custom_name" value="${h(w.name)}" placeholder="战士名号">
          <input class="v2-input" aria-label="称号" name="honorific_title" value="${h(w.honorific_title)}" placeholder="专属称号">
          <button type="submit" class="v2-btn">授勋赐号</button>
        </form></div>`
          : '<small>遴选首位战士后即可试装。</small>'
      }
      ${
        w?.status_kind === 'fallen'
          ? casket(
              w,
              revivalQueue.some((j) => j.warrior_id === w.id),
            )
          : w?.status_kind === 'hall_of_heroes'
            ? `<div class="vg-title">英灵殿永铭 · ${h(w.epitaph_zh)}</div>`
            : `${rig(w, route, draftSlots, armoryById, parts)}
        ${w ? gauges(dispStats, livePv)
          + showcase(w, draftSlots, selectedItem, parts.get(selectedItem?.part_id), livePv, changed)
          + rack(w, draftSlots, slotArmoryOptions, parts) : ''}`
      }
    </div>
    <div class="vg-grid" ${recruitQueue.length || refitQueue.length || revivalQueue.length ? '' : 'hidden'} data-morph-key="vg-active-queues">
      ${recruitQueue.map((j) => jobCard(j, 'recruit', `${j.is_monarch_self ? '👑 皇帝亲身改造' : j.is_apex ? '冠军觉醒' : '战士遴选'} · ${j.custom_name || ''}`)).join('')}
      ${refitQueue.map((j) => jobCard(j, 'refit', '换装调试 · ' + j.warrior_name)).join('')}
      ${revivalQueue.map((j) => jobCard(j, 'revival', `${j.deluxe_protocol ? '圣匣抢救' : '标准复活'} · ${j.warrior_name} · 成功率 ${pct(j.success_chance_bp)}`)).join('')}
    </div>
    <details class="v2-fold" data-fold-key="vg_armory_forge" data-morph-key="vg_armory_forge" ${openFoldKeys.has('vg_armory_forge') ? 'open' : ''}>
      <summary>帝国军械署 · 单兵战甲精密生产线 ／ 在制 ${forgeQueue.length} · 库存 ${armory.length}</summary>
      <div class="v2-fold-body">${foundry(vg, 'lord')}</div>
    </details>
    <details class="v2-fold" data-fold-key="vg_doctrine" data-morph-key="vg_doctrine" ${openFoldKeys.has('vg_doctrine') ? 'open' : ''}>
      <summary>军团战法 · ${h(vg.doctrine_label_zh)} ／ ${h(evo.stage_label_zh)} · 第${num(evo.level)}阶 · 补给 ${pct(evo.supply_scale_bp)}</summary>
      <div class="v2-fold-body">
        <!-- 1. Force Quality Doctrine + 4 Gradual Evolution Paths -->
      <div class="v2-grid-3" data-morph-key="vg-posture-grid">
        ${POSTURE_CARDS.map((pc) => {
          const active = vg.doctrine_posture === pc.key;
          return `
            <button type="button" class="v2-stage-glass" data-morph-key="posture-${pc.key}" data-vg-set-posture="${pc.key}" aria-pressed="${active}">
              <div class="v2-between"><strong>${pc.icon} ${pc.title}</strong>${active ? '<span class="v2-pill v2-pill-gold">现行</span>' : ''}</div>
              <div class="v2-muted">${pc.desc}</div>
            </button>
          `;
        }).join('')}
      </div>

      <div class="v2-stage-glass v2-between">
        <div class="v2-row">
          <span>演化偏向：</span>
          ${ROUTE_PILLS.map((rp) => {
            const on = (vg.preferred_route || evo.route_key) === rp.key;
            return `<button type="button" class="v2-btn v2-btn-sm ${on ? 'v2-btn-primary' : ''}" data-morph-key="route-${rp.key}" data-vg-set-route="${rp.key}">${rp.label}</button>`;
          }).join('')}
        </div>
        <div class="v2-mono v2-muted">
          ${escapeHtml(evo.army_flavor_zh || '')}（甲+${num(evo.armor_add)} / 穿+${num(evo.pen_add)} / 破防+${Math.round(num(evo.fort_breach_add_bp) / 100)}% / 无视甲${Math.round(num(evo.armor_bypass_bp) / 100)}%）
        </div>
      </div>

      
        减伤 ${pct(evo.casualty_mitigation_bp)} · 震慑 ${num(evo.shock_add)} · 凝聚 ${num(evo.cohesion_add)} · 协同 ${pct(evo.combined_arms_bonus_bp)} · 再生 ${pct(evo.regen_recovery_bp)}
      </div>
    </details>
    ${
      crisisEvos.length
        ? `
        <details class="v2-fold" data-fold-key="vg_crisis_evos" data-morph-key="vg_crisis_evos" ${openFoldKeys.has('vg_crisis_evos') ? 'open' : ''}>
          <summary>☣ 五大星海危机势力渐进演化情报（按真实战历与星海进程动态升级）</summary>
          <div class="v2-fold-body v2-grid-2">
            ${crisisEvos
              .map(
                (ce) => `
              <div class="v2-stage-glass" data-morph-key="crisis-${h(ce.faction_tag)}">
                <div class="v2-between"><strong>${escapeHtml(ce.label_zh)}</strong><span class="v2-pill v2-pill-danger">第${num(ce.level, 1)}阶 · ${escapeHtml(ce.stage_label_zh)}</span></div>
                <div class="v2-muted">顶点首领：<b>${escapeHtml(ce.boss_title_zh)}</b> · 累计战历 ${num(ce.battle_xp)} 战</div>
              </div>
            `,
              )
              .join('')}
          </div>
        </details>
      `
        : ''
    }
  </section>`;
}

function hall() {
  // Receding structural ribs and articulated fabrication arms.
  return `<svg class="vg-hall" viewBox="0 0 600 150" aria-hidden="true">
    <g fill="none" stroke="currentColor">
      ${Array.from(
        { length: 9 },
        (_, i) => `<g transform="translate(${(345 * i) / 10} ${(75 * i) / 10}) scale(${1 - i / 10})">
        <path d="M118 150V50L178 0H504L568 50V150" stroke="#304557" stroke-width="13"/>
        <path d="M122 150V50L182 4H500L564 50V150M174 136H518"/>
        <path d="M138 44L173 15M509 15L547 44" stroke-width="5"/></g>`,
      ).join('')}
      <path d="M14 149L345 75L600 149M200 149L345 75L510 149"/>
    </g>
    <path fill="#0b1322" stroke="currentColor" d="M260 149L296 121H407L449 149ZM309 71L337 56L347 70H365L376 56L401 71L388 87L381 83L376 120H333L326 83L319 87Z"/>
    <path fill="none" stroke="currentColor" stroke-width="3" d="M329 78L355 97L383 78M355 97V114M307 136H405"/>
    ${[1, -1]
      .map(
        (k) => `<g transform="translate(355 0) scale(${k} 1)">
      <path d="M-173 153L-204 81L-138 30L-73 70L-48 74" fill="none" stroke="#060f19" stroke-width="25"/>
      <path d="M-173 153L-204 81L-138 30L-73 70L-48 74" fill="none" stroke="#956130" stroke-width="13"/>
      <g fill="#162437" stroke="#efae59" stroke-width="4"><circle cx="-204" cy="81" r="18"/><circle cx="-138" cy="30" r="15"/><circle cx="-73" cy="70" r="9"/></g>
      <path d="M-135 150L-111 106L-41 101" stroke="#42607a" stroke-width="13" fill="none"/>
      <path d="M-57 101H-29M-61 74H-44" stroke="#9dfaff" stroke-width="4"/>
    </g>`,
      )
      .join('')}
  </svg>`;
}
function jobCard(j, kind, title, slot) {
  return `<article class="vg-job ${j.is_rd_prototype ? 'vg-rd' : ''}" data-morph-key="job-${h(j.job_id)}">
    <div class="vg-between"><div class="vg-line">${kind === 'forge' ? gearArt(j.part_id, slot, j.is_rd_prototype) : ''}<strong>${h(title)}</strong></div><span>${num(j.completed_days)} / ${num(j.total_days)} 日 · 余 ${num(j.days_left)} 日</span></div>
    <progress aria-label="${h(title)}" value="${num(j.completed_days)}" max="${Math.max(1, num(j.total_days))}"></progress>
    <div class="vg-between"><small>${kind === 'refit' ? '调试期间保留原装' : `可退 ${num(j.refundable)} 信用点${kind === 'recruit' && !j.is_monarch_self ? '及全部兵源' : ''}`}</small>
      <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" data-vg-cancel-${kind}="${h(j.job_id)}">取消工单</button></div>
  </article>`;
}
function tab(role, key, body, station = false) {
  return `<button type="button" data-morph-key="${station ? 'station' : 'tab'}-${key}" data-vg-filter="${key}" data-vg-role="${h(role)}"
    aria-pressed="${filters[role] === key}" class="vg-tile ${station ? 'vg-station' : ''}">${body}</button>`;
}
const frontierNames = {
  keel_gravity_materials: '引力材料',
  thermal_superconductors: '超导排热',
  magnetic_torch_propulsion: '聚变推进',
  fire_control_supercomputing: '火控超算',
  heavy_naval_ordnance: '电磁重炮',
  closed_loop_biosphere: '闭环生态',
  spacetime_fold_and_comms: '空间折越',
};

export function renderWargearCatalogGridHtml(catalog, role = 'lord') {
  const list = Array.isArray(catalog) ? catalog : [];
  if (!list.length) return '<div class="v2-empty">暂无单兵战甲蓝图</div>';
  const shown = list.filter((p) => filters[role] === 'all' || p.slot === filters[role]);
  return `<div class="vg-stack" data-morph-key="vg-catalog-${h(role)}">
    <div class="vg-line" data-morph-key="vg-tabs">${tab(role, 'all', '全部')}${SLOT_META.map((s) => tab(role, s.key, s.short)).join('')}</div>
    <div class="vg-grid vg-plans" data-morph-key="vg-plans">
      ${
        shown
          .map(
            (p) => `<article class="vg-plan vg-rd" data-morph-key="wgp-${h(role)}-${h(p.id)}">
        <div class="vg-line">${gearArt(p.id, p.slot, true)}<strong>${h(p.label_zh)}</strong></div>
        <div class="vg-line"><b class="${p.unlocked ? 'v2-good' : 'v2-warn'}">${p.unlocked ? '已解锁' : '未解锁'}</b>
          ${h(frontierNames[p.frontier] || '科技')}${gen(p.current_gen)} · 需${gen(p.min_gen)}</div>
        <div class="vg-grade"><b>品质 ${pct(p.quality_bp)}</b>${slotMeta(p.slot)?.label || ''}</div>
        <small>${p.apex_only ? '战神专属 ' : ''}${SUITS[p.route_synergy]?.[0] || ''} ${h(p.summary_zh)}</small>
        ${chips(p)}
        <div class="vg-actions">
          <button type="button" class="v2-btn" data-vg-rd-part="${h(p.id)}" ${p.unlocked ? '' : 'disabled'}>迭代研发<br>${num(p.rd_cost_cr)} 信用点 · ${num(p.rd_days)} 日</button>
          <button type="button" class="v2-btn v2-btn-primary" data-vg-forge-part="${h(p.id)}" ${p.unlocked ? '' : 'disabled'}>锻造入库<br>${num(p.forge_cost_cr)} 信用点 · ${num(p.forge_days)} 日</button>
        </div></article>`,
          )
          .join('') || '<small>暂无此类蓝图</small>'
      }
    </div></div>`;
}

function foundry(vg, role) {
  const catalog = Array.isArray(vg.catalog) ? vg.catalog : [];
  const jobs = Array.isArray(vg.forge_queue) ? vg.forge_queue : [];
  const armory = Array.isArray(vg.armory) ? vg.armory : [];
  const names = new Map([vg.apex, ...(vg.warriors || [])].filter(Boolean).map((w) => [w.id, w.name]));
  const parts = new Map(catalog.map((p) => [p.id, p]));
  return `<section class="vg-stack" data-morph-key="vg-foundry-${role}">
    <header class="vg-header" data-morph-key="vg-hall">
      ${art('wargear_foundry_bg')}${hall()}
      <div><b>${role === 'lord' ? '帝国军械署' : '巨企研造局'} ／ 在制 ${jobs.length} 项</b>
      <div class="vg-title">单兵战甲精密生产线</div>
      试制迭代 ${jobs.filter((j) => j.is_rd_prototype).length} · 实体锻造 ${jobs.filter((j) => !j.is_rd_prototype).length}</div>
    </header>
    <div class="vg-stations" data-morph-key="vg-stations">
      ${SLOT_META.map(({ key }, i) => {
        const work = jobs.filter((j) => parts.get(j.part_id)?.slot === key);
        const plans = catalog.filter((p) => p.slot === key);
        const sample = plans.find((p) => GEAR_ART_BY_PART_ID.has(p.id));
        const gens = new Set(plans.map((p) => gen(p.current_gen)));
        return tab(
          role,
          key,
          `${gearArt(work.length ? work[0].part_id : sample?.id, key, work[0]?.is_rd_prototype)}<strong>${stations[i]}</strong>
          <small>${[...gens].join(' / ') || '—'}</small>
          <span>${work.some((j) => j.is_rd_prototype) ? '<b class="vg-blue">试制迭代中</b>' : ''}
          ${work.some((j) => !j.is_rd_prototype) ? '<b class="vg-amber">锻造中</b>' : ''}${work.length ? '' : '待命'}</span>`,
          true,
        );
      }).join('')}
    </div>
    <div class="vg-grid" data-morph-key="vg-jobs">${jobs
      .map((j) =>
        jobCard(
          j,
          'forge',
          `${j.sponsor_is_corp ? '巨企' : '军械署'} · ${j.is_rd_prototype ? '试制迭代' : '实体锻造'} ／ ${j.label_zh}`,
          parts.get(j.part_id)?.slot,
        ),
      )
      .join('')}</div>
    ${renderWargearCatalogGridHtml(catalog, role)}
    <div class="vg-between" data-morph-key="vg-stock-title"><strong class="vg-title">帝国军械库</strong>
      <span>待装 ${armory.filter((x) => !x.equipped_by).length} · 在役 ${armory.filter((x) => x.equipped_by).length}</span></div>
    <div class="vg-grid vg-shelf" data-morph-key="vg-stock">${
      armory
        .map(
          (it) => `<article data-morph-key="stock-${h(it.item_id)}">
      <div class="vg-line">${gearArt(it.part_id, it.slot)}<b class="${it.equipped_by ? 'vg-amber' : 'v2-good'}">${it.equipped_by ? '在役 · ' + h(names.get(it.equipped_by) || it.equipped_by) : '待装'}</b></div>
      ${piece(it, parts.get(it.part_id))}</article>`,
        )
        .join('') || '<small>库架空置 · 锻造完成后入库</small>'
    }</div>
  </section>`;
}

export function renderCorpWargearWorkshopHtml(view) {
  const vg = view?.corp?.vanguard_workshop;
  return vg
    ? `<div class="vg vg-corp" data-morph-key="corp-wargear-workshop">${foundry(vg, 'corp')}</div>`
    : '<div class="v2-empty">母国军械库尚未接入。</div>';
}

async function fetchWargearPreview(getRoomAuth, warriorId, draftSlots, onDone) {
  const auth = typeof getRoomAuth === 'function' ? getRoomAuth() : null;
  const key = getWargearPreviewKey(warriorId, draftSlots);
  const pending = { pending: true };
  livePreviewCache.set(key, pending);
  let result;
  try {
    if (!auth?.roomId || !auth?.token || !warriorId) throw new Error();
    const res = await auth.request('/api/v2/wargear.preview', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        room_id: auth.roomId,
        token: auth.token,
        warrior_id: warriorId,
        slot_items: draftSlots,
      }),
      cache: 'no-store',
    });
    result = await res.json();
  } catch {
    result = null;
  }
  if (livePreviewCache.get(key) !== pending) return;
  setWargearPreviewResult(
    key,
    result?.ok && result.stats ? result : { ok: false, error_zh: result?.error_zh || '校验中断，请重新选取部件' },
  );
  onDone?.();
}

export function handleVanguardUiClick(targetEl, rootEl, sendCmd, rerender, getRoomAuth) {
  const recruitRoute = targetEl.closest?.('[data-vg-recruit-route]');
  if (recruitRoute && !recruitRoute.disabled) {
    selectedRecruitRouteKey = recruitRoute.dataset.vgRecruitRoute;
    rerender?.();
    return true;
  }
  const filter = targetEl.closest?.('[data-vg-filter]');
  if (filter) {
    const { vgRole, vgFilter } = filter.dataset;
    if (!Object.hasOwn(filters, vgRole) || !(vgFilter === 'all' || slotMeta(vgFilter))) return false;
    filters[vgRole] = vgFilter;
    rerender?.();
    return true;
  }
  if (targetEl.closest?.('button[data-vg-slot-picker]')) {
    return handleVanguardUiChange(targetEl, rerender, getRoomAuth);
  }
  const postureBtn = targetEl.closest?.('[data-vg-set-posture]');
  if (postureBtn) {
    sendCmd?.({ type: 'set_force_doctrine', posture: postureBtn.dataset.vgSetPosture });
    return true;
  }
  const routeBtn = targetEl.closest?.('[data-vg-set-route]');
  if (routeBtn) {
    const curPosture =
      rootEl?.querySelector('[data-vg-set-posture] .v2-pill-gold')?.closest('[data-vg-set-posture]')?.dataset
        .vgSetPosture || 'balanced_arms';
    sendCmd?.({ type: 'set_force_doctrine', posture: curPosture, preferred_route: routeBtn.dataset.vgSetRoute });
    return true;
  }
  const pickCard = targetEl.closest?.('[data-vanguard-pick]');
  if (pickCard) {
    const revealDock = pickCard.closest?.('.vg-royal-alert, .vg-crown');
    setSelectedVanguardWarriorId(pickCard.dataset.vanguardPick);
    rerender?.();
    if (revealDock) rootEl?.querySelector('.vg-dock')?.scrollIntoView({ block: 'center' });
    return true;
  }
  const slotNode = targetEl.closest?.('[data-vanguard-select-slot]');
  if (slotNode) {
    setSelectedWargearSlot(slotNode.dataset.vanguardSelectSlot);
    filters.lord = selectedSlotKey;
    rerender?.();
    return true;
  }
  const embarkBtn = targetEl.closest?.('[data-vg-embark-apply]');
  if (embarkBtn) {
    const wid = embarkBtn.dataset.vgEmbarkApply;
    const sel = rootEl?.querySelector(`[data-vg-embark-select="${CSS.escape(wid)}"]`);
    const sid = sel?.value ? String(sel.value) : null;
    sendCmd?.({ type: 'embark_vanguard_warrior', warrior_id: wid, ship_id: sid });
    return true;
  }
  const revert = targetEl.closest?.('[data-vg-revert]');
  if (revert) {
    resetVanguardDraftSlots(revert.dataset.vgRevert);
    rerender?.();
    return true;
  }
  const commitRefit = targetEl.closest?.('[data-vg-commit-refit]');
  if (commitRefit) {
    const wid = commitRefit.dataset.vgCommitRefit;
    const draft = pendingDraftSlotsByWarrior.get(wid) || {};
    sendCmd?.({ type: 'start_vanguard_equip_refit', warrior_id: wid, slot_items: draft });
    resetVanguardDraftSlots(wid);
    return true;
  }
  const rdBtn = targetEl.closest?.('[data-vg-rd-part]');
  if (rdBtn) {
    sendCmd?.({ type: 'start_wargear_forge_or_rd', part_id: rdBtn.dataset.vgRdPart, is_rd_prototype: true });
    return true;
  }
  const forgeBtn = targetEl.closest?.('[data-vg-forge-part]');
  if (forgeBtn) {
    sendCmd?.({ type: 'start_wargear_forge_or_rd', part_id: forgeBtn.dataset.vgForgePart, is_rd_prototype: false });
    return true;
  }
  const reviveBtn = targetEl.closest?.('[data-vg-revive]');
  if (reviveBtn) {
    sendCmd?.({
      type: 'start_vanguard_revival',
      warrior_id: reviveBtn.dataset.vgRevive,
      deluxe_protocol: reviveBtn.dataset.deluxe === '1',
    });
    return true;
  }
  const cancelRec = targetEl.closest?.('[data-vg-cancel-recruit]');
  if (cancelRec) {
    sendCmd?.({ type: 'cancel_vanguard_recruit', job_id: cancelRec.dataset.vgCancelRecruit });
    return true;
  }
  const cancelFg = targetEl.closest?.('[data-vg-cancel-forge]');
  if (cancelFg) {
    sendCmd?.({ type: 'cancel_wargear_job', job_id: cancelFg.dataset.vgCancelForge });
    return true;
  }
  const cancelRf = targetEl.closest?.('[data-vg-cancel-refit]');
  if (cancelRf) {
    sendCmd?.({ type: 'cancel_vanguard_refit', job_id: cancelRf.dataset.vgCancelRefit });
    return true;
  }
  const cancelRv = targetEl.closest?.('[data-vg-cancel-revival]');
  if (cancelRv) {
    sendCmd?.({ type: 'cancel_vanguard_revival', job_id: cancelRv.dataset.vgCancelRevival });
    return true;
  }
  const consolidateBtn = targetEl.closest?.('[data-consolidate-strike-fleets]');
  if (consolidateBtn) {
    sendCmd?.({ type: 'consolidate_strike_fleets' });
    return true;
  }
  return false;
}

export function handleVanguardUiChange(targetEl, rerender, getRoomAuth) {
  const picker = targetEl.closest?.('[data-vg-slot-picker]');
  if (!picker) return false;
  const wid = picker.dataset.vgSlotPicker;
  const slotKey = picker.dataset.slotKey;
  const itemId = picker.value || null;
  setVanguardDraftSlot(wid, slotKey, itemId);
  const draft = pendingDraftSlotsByWarrior.get(wid) || {};
  fetchWargearPreview(getRoomAuth, wid, draft, rerender);
  rerender?.();
  return true;
}

export function handleVanguardUiSubmit(form, submitter, sendCmd) {
  if (form.matches?.('[data-form-vg-recruit]')) {
    const fd = new FormData(form);
    const recruitKind = submitter?.dataset?.vgRecruitKind;
    const self = recruitKind === 'monarch_self';
    sendCmd?.({
      type: 'start_vanguard_recruit',
      planet_id: String((self && fd.get('capital_planet_id')) || fd.get('planet_id') || ''),
      is_apex: self || recruitKind === 'apex',
      is_monarch_self: self,
      route_kind: fd.get('route_kind') || null,
      custom_name: String(fd.get('custom_name') || '').trim() || null,
    });
    return true;
  }
  if (form.matches?.('[data-form-vg-customize]')) {
    const wid = form.dataset.formVgCustomize;
    const fd = new FormData(form);
    sendCmd?.({
      type: 'customize_vanguard_warrior',
      warrior_id: wid,
      custom_name: String(fd.get('custom_name') || '').trim() || null,
      honorific_title: String(fd.get('honorific_title') || '').trim(),
    });
    return true;
  }
  return false;
}

export function bindVanguardDragAndDrop(rootEl, sendCmd) {
  if (!rootEl || rootEl.__vgDragBound) return;
  rootEl.__vgDragBound = true;
  rootEl.addEventListener('dragstart', (ev) => {
    const card = ev.target?.closest?.('[data-drag-warrior-id]');
    if (!card?.draggable || !ev.dataTransfer) return;
    ev.dataTransfer?.setData('text/sc-vanguard-warrior', card.dataset.dragWarriorId);
    ev.dataTransfer.effectAllowed = 'move';
  });
  rootEl.addEventListener('dragover', (ev) => {
    const zone = ev.target?.closest?.('[data-vg-drop-ship]');
    if (!zone) return;
    ev.preventDefault();
    ev.dataTransfer.dropEffect = 'move';
    zone.classList.add('vg-drop-active');
  });
  rootEl.addEventListener('dragleave', (ev) => {
    const zone = ev.target?.closest?.('[data-vg-drop-ship]');
    if (zone) zone.classList.remove('vg-drop-active');
  });
  rootEl.addEventListener('drop', (ev) => {
    const zone = ev.target?.closest?.('[data-vg-drop-ship]');
    if (!zone) return;
    ev.preventDefault();
    zone.classList.remove('vg-drop-active');
    const wid = ev.dataTransfer?.getData('text/sc-vanguard-warrior');
    if (!wid) return;
    const shipId = zone.dataset.vgDropShip || null;
    sendCmd?.({ type: 'embark_vanguard_warrior', warrior_id: wid, ship_id: shipId });
  });
}

export function captureWargearState() {
  return {
    currentRoom,
    selectedRecruitRouteKey,
    selectedWarriorId,
    selectedSlotKey,
    filters: { ...filters },
    baselines: Array.from(baselines.entries()),
    drafts: Array.from(pendingDraftSlotsByWarrior.entries()).map(([k, v]) => [k, { ...v }]),
  };
}

export function restoreWargearState(saved) {
  if (!saved || typeof saved !== 'object') return;
  currentRoom = saved.currentRoom;
  selectedRecruitRouteKey = saved.selectedRecruitRouteKey ?? null;
  selectedWarriorId = saved.selectedWarriorId ?? null;
  if (saved.selectedSlotKey && SLOT_META.some((s) => s.key === saved.selectedSlotKey)) {
    selectedSlotKey = saved.selectedSlotKey;
  }
  if (saved.filters?.corp) filters.corp = saved.filters.corp;
  if (saved.filters?.lord) filters.lord = saved.filters.lord;
  baselines.clear();
  for (const [k, v] of saved.baselines || []) baselines.set(k, v);
  pendingDraftSlotsByWarrior.clear();
  for (const [k, v] of saved.drafts || []) pendingDraftSlotsByWarrior.set(k, { ...v });
}

export function resetWargear() {
  currentRoom = undefined;
  selectedSlotKey = filters.corp = filters.lord = 'armor_shell';
  selectedRecruitRouteKey = selectedWarriorId = null;
  baselines.clear();
  pendingDraftSlotsByWarrior.clear();
  livePreviewCache.clear();
}
