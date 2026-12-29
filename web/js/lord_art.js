/**
 * StarCompany V2 · Space Lord Visual Art, Procedural Imperial SVGs & Localization
 * -------------------------------------------------------------------------------
 * Pure presentation layer (ZERO gameplay/physics/geometry calculation).
 * Provides:
 *   - 7 cohesive AAA Space Lord key-art backdrops (`web/assets/lord_*.jpg`)
 *   - CK3-style procedural Portrait Medallions (Noble House Heads, Governors, Candidates)
 *   - Shaded Planet Biome Orbs for the Imperial Star Cartography Dossier
 *   - Top-down Imperial Warship Silhouettes for the Admiralty War Room
 *   - Rival Empire Heraldic Banners & 6-Segment Imperial Doom Dials
 *   - Clean Chinese localization maps so raw internal identifiers never leak to UI
 */

import { renderPortraitMedallionSvg } from './noble_portraits.js';

export const LORD_ART = {
  throne: 'assets/lord_throne.jpg',
  cartography: 'assets/lord_cartography.jpg',
  court: 'assets/lord_court.jpg',
  exchequer: 'assets/lord_exchequer.jpg',
  admiralty: 'assets/lord_admiralty.jpg',
  charter: 'assets/lord_charter.jpg',
  council: 'assets/lord_council.jpg',
  silicon_forge: 'assets/ship_designer/alien/bg_silicant_forge.webp',
  bio_evolution: 'assets/ship_designer/alien/bg_voidswarm_bio.webp',
  noosphere_resonance: 'assets/ship_designer/alien/bg_inversewake_rift.webp',
  cosmopolitan_ark: 'assets/ship_designer/alien/bg_starweave_ark.webp',
};

// Eagerly preload & decode all Imperial Chamber backdrops into browser GPU cache (zero flash on tab switch)
const _preloadedArt = [];
if (typeof window !== 'undefined' && typeof Image !== 'undefined') {
  for (const url of Object.values(LORD_ART)) {
    const img = new Image();
    img.decoding = 'async';
    img.src = url;
    img.decode?.().catch(() => {});
    _preloadedArt.push(img);
  }
}

export const RESOURCE_ZH = {
  minerals: '基础矿物',
  energy: '能源电池',
  food: '战略粮食',
  alloys: '星舰合金',
  consumer_goods: '民用消费品',
  composites: '复合材料',
  superconductors: '超导元件',
  armor_plate: '舰用装甲板',
  rare_gas: '稀有气体',
  luxury_goods: '贵族奢侈品',
  machinery: '重型机械装备',
  armaments: '军工制式武备',
  ai_cores: '智脑算力核',
  cultural_media: '典籍与星媒',
};

export const PLANET_CLASS_ZH = {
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
};

export const STAR_CLASS_ZH = {
  G: 'G型黄矮星',
  K: 'K型橙矮星',
  A: 'A型蓝白星',
  B: 'B型蓝巨星',
  M: 'M型红矮星',
  neutron: '脉冲中子星',
  binary: '双星系统',
};

export const GOV_MODE_ZH = {
  direct_rule: '中央直辖',
  feudal_fief: '世袭贵族',
  appointed_gov: '流官总督',
  vacancy: '官缺看守',
  revolt: '封臣叛乱',
  none: '未设治理',
};

export function resLabel(id) {
  return RESOURCE_ZH[id] || String(id || '');
}

export function planetClassLabel(cls) {
  return PLANET_CLASS_ZH[cls] || String(cls || '类地行星');
}

export function starClassLabel(cls) {
  return STAR_CLASS_ZH[cls] || `${String(cls || 'G')}型恒星`;
}

export function govModeLabel(mode) {
  return GOV_MODE_ZH[mode] || String(mode || '未设治理');
}

function stableHash(str) {
  let h = 2166136261 >>> 0;
  const s = String(str || 'imperial');
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h;
}

function esc(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/** Subtle 20px antique-brass filigree corner ornaments for top-level Imperial halls. */
export function imperialCornerFiligreeSvg() {
  return `<div class="v2-imp-corners" aria-hidden="true">
    <svg class="v2-imp-corner is-tl" viewBox="0 0 24 24"><path d="M2 22V6a4 4 0 0 1 4-4h16M6 16V8a2 2 0 0 1 2-2h8" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="6" cy="6" r="1.4" fill="currentColor"/></svg>
    <svg class="v2-imp-corner is-tr" viewBox="0 0 24 24"><path d="M2 22V6a4 4 0 0 1 4-4h16M6 16V8a2 2 0 0 1 2-2h8" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="6" cy="6" r="1.4" fill="currentColor"/></svg>
    <svg class="v2-imp-corner is-bl" viewBox="0 0 24 24"><path d="M2 22V6a4 4 0 0 1 4-4h16M6 16V8a2 2 0 0 1 2-2h8" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="6" cy="6" r="1.4" fill="currentColor"/></svg>
    <svg class="v2-imp-corner is-br" viewBox="0 0 24 24"><path d="M2 22V6a4 4 0 0 1 4-4h16M6 16V8a2 2 0 0 1 2-2h8" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="6" cy="6" r="1.4" fill="currentColor"/></svg>
  </div>`;
}

/**
 * Modular Composable Imperial Portrait Medallion.
 * Delegates to `noble_portraits.js` (pure presentation, family DNA + per-head face modules).
 */
export function portraitMedallionSvg(opts = {}) {
  return renderPortraitMedallionSvg(opts);
}

/** Crisp Imperial Governor Seal SVG (matches the star-map Canvas governor marker). */
export function governorSealSvg(size = 14, { danger = false } = {}) {
  const rim = danger ? '#ef4444' : '#38bdf8';
  const inner = danger ? '#fca5a5' : '#f0cf85';
  const fill = danger ? '#3a1219' : '#0f2d4a';
  const star = danger ? '#fecaca' : '#e0f2fe';
  return `<svg class="v2-res-ico" viewBox="0 0 24 24" width="${size}" height="${size}" aria-hidden="true">
    <polygon points="8.2,2.2 15.8,2.2 21.8,8.2 21.8,15.8 15.8,21.8 8.2,21.8 2.2,15.8 2.2,8.2" fill="${fill}" stroke="${rim}" stroke-width="2"/>
    <polygon points="9.2,4.4 14.8,4.4 19.6,9.2 19.6,14.8 14.8,19.6 9.2,19.6 4.4,14.8 4.4,9.2" fill="none" stroke="${inner}" stroke-width="1" opacity="0.85"/>
    <polygon points="12,6.2 13.7,10.0 17.8,10.3 14.7,13.0 15.6,17.0 12,14.9 8.4,17.0 9.3,13.0 6.2,10.3 10.3,10.0" fill="${star}"/>
  </svg>`;
}

/** Compact Noble House Heraldry Shield legend glyph (matches the star-map fief crests). */
export function nobleShieldLegendSvg(size = 14) {
  return `<svg class="v2-res-ico" viewBox="0 0 24 26" width="${size}" height="${Math.round(size * 1.08)}" aria-hidden="true">
    <path d="M3.5 3.2 Q12 5.2 20.5 3.2 V13.2 Q20.5 20.8 12 24.4 Q3.5 20.8 3.5 13.2 Z" fill="#5b2166" stroke="#edcb83" stroke-width="2"/>
    <path d="M12 4.4 V22.4 M5 12.6 H19" stroke="#edcb83" stroke-width="1.2" opacity="0.72"/>
    <polygon points="12,7.6 15.4,12.6 12,17.6 8.6,12.6" fill="#f6dc9b"/>
  </svg>`;
}

/** Shaded Planetary Biome Orb SVG for Star Map Dossier & Planetary Cards. */
export function planetOrbSvg(planetClass = 'continental', id = 'pl', size = 38) {
  const h = stableHash(`${planetClass}:${id}`);
  const uid = `orb_${h.toString(36)}_${size}`;
  const palettes = {
    continental: ['#2a7f9e', '#1e5b4e', '#65b891', '#b8e8ff'],
    ocean: ['#1d6fa8', '#0d3f6b', '#56b4e9', '#99e1ff'],
    savanna: ['#b37c3b', '#6d4b24', '#d8a657', '#f6dc9b'],
    arid: ['#b55d35', '#682f1b', '#d98652', '#f7be8b'],
    desert: ['#c98b44', '#7a481e', '#e7b36b', '#fde0a6'],
    tundra: ['#628496', '#334857', '#9cc0cf', '#d7edf5'],
    arctic: ['#89b6cc', '#3d5e73', '#d4eef7', '#ffffff'],
    barren: ['#69626b', '#332d35', '#8c848f', '#b5adb8'],
    molten: ['#b9311d', '#42100d', '#f58220', '#fcd34d'],
    frozen: ['#5f8da8', '#243a4d', '#a4d4ed', '#e0f2fe'],
    gas_giant: ['#a36f4a', '#533528', '#d9a46c', '#f2cf9e'],
  };
  const [c1, c2, band, rim] = palettes[planetClass] || palettes.continental;
  const tilt = ((h % 30) - 15);
  return `<svg class="v2-planet-orb" width="${size}" height="${size}" viewBox="0 0 44 44" aria-hidden="true">
    <defs>
      <radialGradient id="${uid}_base" cx="34%" cy="30%" r="72%">
        <stop offset="0%" stop-color="${band}"/>
        <stop offset="55%" stop-color="${c1}"/>
        <stop offset="100%" stop-color="${c2}"/>
      </radialGradient>
      <radialGradient id="${uid}_shd" cx="76%" cy="72%" r="65%">
        <stop offset="0%" stop-color="#05030a" stop-opacity="0.82"/>
        <stop offset="65%" stop-color="#05030a" stop-opacity="0.22"/>
        <stop offset="100%" stop-color="#05030a" stop-opacity="0"/>
      </radialGradient>
      <clipPath id="${uid}_c"><circle cx="22" cy="22" r="18"/></clipPath>
    </defs>
    <circle cx="22" cy="22" r="19.5" fill="none" stroke="${rim}" stroke-opacity="0.32" stroke-width="1"/>
    <g clip-path="url(#${uid}_c)">
      <circle cx="22" cy="22" r="18" fill="url(#${uid}_base)"/>
      <g transform="rotate(${tilt} 22 22)" opacity="0.45">
        <path d="M2 15 Q16 11 42 16" fill="none" stroke="${band}" stroke-width="4.2" stroke-linecap="round"/>
        <path d="M2 26 Q24 30 42 24" fill="none" stroke="${rim}" stroke-width="2.6" stroke-linecap="round"/>
        <path d="M5 33 Q22 36 39 32" fill="none" stroke="${c2}" stroke-width="3.2"/>
      </g>
      <circle cx="22" cy="22" r="18" fill="url(#${uid}_shd)"/>
    </g>
    <circle cx="22" cy="22" r="18" fill="none" stroke="rgba(237,203,131,0.36)" stroke-width="0.9"/>
  </svg>`;
}

/** Crisp top-down Imperial Warship Silhouette SVG by hull_class for Admiralty Fleet Cards. */
export function warshipHullSvg(hullClass = 'corvette', size = 54) {
  const h = String(hullClass || 'corvette');
  const shapes = {
    corvette: `
      <path d="M54 16 L37 9 L14 11 L7 16 L14 21 L37 23 Z" fill="url(#hullGold)" stroke="#f6dc9b" stroke-width="1.1"/>
      <path d="M20 13 L35 16 L20 19 Z" fill="#181024" opacity="0.65"/>
      <circle cx="10" cy="16" r="1.8" fill="#38bdf8"/>`,
    destroyer: `
      <path d="M57 16 L41 8 L26 7 L11 10 L6 16 L11 22 L26 25 L41 24 Z" fill="url(#hullGold)" stroke="#f6dc9b" stroke-width="1.1"/>
      <path d="M18 11 L43 16 L18 21 L23 16 Z" fill="#1a1127" opacity="0.65"/>
      <rect x="7" y="13" width="3" height="2.2" fill="#38bdf8"/><rect x="7" y="16.8" width="3" height="2.2" fill="#38bdf8"/>`,
    cruiser: `
      <path d="M59 16 L46 7 L31 5 L14 8 L5 12 L8 16 L5 20 L14 24 L31 27 L46 25 Z" fill="url(#hullGold)" stroke="#f6dc9b" stroke-width="1.2"/>
      <path d="M16 11 L47 13 L51 16 L47 19 L16 21 Z" fill="#1c122a" opacity="0.62"/>
      <line x1="25" y1="8" x2="25" y2="24" stroke="#f6dc9b" stroke-width="0.9" opacity="0.7"/>
      <circle cx="38" cy="16" r="2.2" fill="#edcb83"/>
      <rect x="4" y="12.5" width="3" height="7" rx="1" fill="#38bdf8"/>`,
    battleship: `
      <path d="M61 16 L50 6 L34 3 L16 6 L4 10 L7 16 L4 22 L16 26 L34 29 L50 26 Z" fill="url(#hullGold)" stroke="#fae2a8" stroke-width="1.3"/>
      <path d="M14 9 L48 11 L55 16 L48 21 L14 23 Z" fill="#180f24" opacity="0.65"/>
      <rect x="24" y="13" width="16" height="6" rx="1.5" fill="#d4a84f" stroke="#fae2a8" stroke-width="0.8"/>
      <line x1="19" y1="6" x2="19" y2="26" stroke="#fae2a8" stroke-width="1" opacity="0.75"/>
      <line x1="42" y1="7" x2="42" y2="25" stroke="#fae2a8" stroke-width="1" opacity="0.75"/>
      <rect x="3" y="11" width="3.2" height="10" rx="1" fill="#38bdf8"/>`,
  };
  const body = shapes[h] || shapes.corvette;
  return `<svg class="v2-hull-sil" width="${size}" height="${Math.round(size * 0.5)}" viewBox="0 0 64 32" aria-hidden="true">
    <defs>
      <linearGradient id="hullGold" x1="0%" y1="0%" x2="100%" y2="0%">
        <stop offset="0%" stop-color="#6d5024"/>
        <stop offset="55%" stop-color="#c99b44"/>
        <stop offset="100%" stop-color="#f2cf7e"/>
      </linearGradient>
    </defs>
    ${body}
  </svg>`;
}

/** Woven Imperial Swallowtail Banner SVG for Rival Empires in Diplomatic Council. */
export function empireBannerSvg(polityId, color = '#d4a84f', size = 46) {
  const h = stableHash(polityId);
  const uid = `eb_${h.toString(36)}`;
  const motif = h % 4;
  let glyph = '';
  if (motif === 0) {
    glyph = '<polygon points="22,15 25,23 33,23 26.5,28 29,36 22,31 15,36 17.5,28 11,23 19,23" fill="#f6dc9b"/>';
  } else if (motif === 1) {
    glyph = '<path d="M22 14 L31 25 L22 36 L13 25 Z" fill="none" stroke="#f6dc9b" stroke-width="2.2"/><circle cx="22" cy="25" r="3.5" fill="#f6dc9b"/>';
  } else if (motif === 2) {
    glyph = '<path d="M13 18 L22 14 L31 18 L29 31 L22 36 L15 31 Z" fill="none" stroke="#f6dc9b" stroke-width="2"/><path d="M18 22 H26 M22 18 V30" stroke="#f6dc9b" stroke-width="2"/>';
  } else {
    glyph = '<circle cx="22" cy="25" r="8" fill="none" stroke="#f6dc9b" stroke-width="1.8"/><path d="M22 14 V36 M11 25 H33" stroke="#f6dc9b" stroke-width="1.4"/>';
  }
  return `<svg class="v2-empire-banner" width="${size}" height="${Math.round(size * 1.25)}" viewBox="0 0 44 56" aria-hidden="true">
    <defs>
      <linearGradient id="${uid}" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="${esc(color)}" stop-opacity="0.92"/>
        <stop offset="100%" stop-color="#140c1e" stop-opacity="0.98"/>
      </linearGradient>
    </defs>
    <rect x="4" y="3" width="36" height="3.5" rx="1.5" fill="#d4a84f"/>
    <path d="M7 6.5 H37 V49 L22 41 L7 49 Z" fill="url(#${uid})" stroke="#d4a84f" stroke-width="1.6"/>
    <path d="M10.5 9.5 H33.5 V44 L22 37.8 L10.5 44 Z" fill="none" stroke="rgba(246,220,155,0.38)" stroke-width="0.9"/>
    ${glyph}
  </svg>`;
}

/** 6-Segment Imperial Doom Clock Dial (0..6 months). */
export function doomDialSvg(filled = 0, total = 6, activeColor = '#ef4444') {
  const n = Math.max(1, total);
  const f = Math.max(0, Math.min(n, Math.round(filled)));
  const segs = [];
  for (let i = 0; i < n; i++) {
    const a0 = -Math.PI / 2 + (i * Math.PI * 2) / n + 0.08;
    const a1 = -Math.PI / 2 + ((i + 1) * Math.PI * 2) / n - 0.08;
    const r = 21;
    const x0 = 26 + r * Math.cos(a0);
    const y0 = 26 + r * Math.sin(a0);
    const x1 = 26 + r * Math.cos(a1);
    const y1 = 26 + r * Math.sin(a1);
    segs.push(`<path d="M ${x0.toFixed(1)} ${y0.toFixed(1)} A ${r} ${r} 0 0 1 ${x1.toFixed(1)} ${y1.toFixed(1)}" fill="none" stroke="${i < f ? activeColor : 'rgba(237,203,131,0.18)'}" stroke-width="5.2" stroke-linecap="round"/>`);
  }
  return `<svg class="v2-doom-dial" width="52" height="52" viewBox="0 0 52 52" aria-hidden="true">
    <circle cx="26" cy="26" r="15" fill="rgba(11,9,16,0.85)" stroke="rgba(212,168,79,0.3)" stroke-width="1"/>
    ${segs.join('')}
    <text x="26" y="30" text-anchor="middle" fill="${f > 0 ? activeColor : '#6ee7b7'}" font-size="12" font-weight="700" font-family="ui-monospace,monospace">${f}/${n}</text>
  </svg>`;
}
