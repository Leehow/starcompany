/**
 * StarCompany · Visual-First Multi-Deck 3D Starship Blueprint & Live Battle-Damage Renderer
 * -----------------------------------------------------------------------------------------
 * Shared by BOTH:
 *   1. MegaCorp Multi-Deck Blueprint Designer (`corp_lego_ui.js`)
 *   2. Lord & Corp Five-Tab Ship Cutaway Workbench (`ship_cutaway_tabs_ui.js`)
 *
 * Strict Engineering Invariants:
 *   - ZERO gameplay, physics, gravity, armor, or geometry math in JS. Every cell rect,
 *     viewBox, exposure dir, gravity zone, and HP readout comes verbatim from Rust.
 *   - Three-Layer SVG isolation:
 *       Layer 1 (pointer-events="none"): Orthographic hull backdrop + clipped module artwork tiles
 *       Layer 2 (pointer-events="none"): Surface armor bands, shield arcs, protruding external mount art, filters
 *       Layer 3 (interactive): Crisp outer edge strips (18px) + cell center targets (<= 2px accuracy)
 *   - 100% original StarCompany copy; zero HTML comments inside template literals.
 */

const SURFACE_VISUAL = {
  bare_reinforced_hull: { label: '裸壳', color: '#475569', glow: 'none' },
  composite_kinetic_armor: { label: '动能甲', color: '#cbd5e1', glow: 'rgba(203,213,225,0.45)' },
  ablative_thermal_armor: { label: '热能甲', color: '#f59e0b', glow: 'rgba(245,158,11,0.55)' },
  deflector_shield_emitter: { label: '护盾阵', color: '#38bdf8', glow: 'rgba(56,189,248,0.75)' },
  stealth_ecm_skin: { label: '隐身皮', color: '#a855f7', glow: 'rgba(168,85,247,0.55)' },
  reactive_spall_liner: { label: '防壁甲', color: '#34d399', glow: 'rgba(52,211,153,0.50)' },
};

const EXT_ASSET = {
  heavy_rail_turret: { short: '重磁炮', img: '/assets/ship_designer/ext_heavy_rail_turret.webp', icon: '💥' },
  spinal_emitter: { short: '脊柱炮', img: '/assets/ship_designer/ext_spinal_emitter.webp', icon: '⚡' },
  thermal_lance_battery: { short: '热能炮', img: '/assets/ship_designer/ext_thermal_lance.webp', icon: '🔥' },
  missile_salvo_pod: { short: '导弹荚', img: '/assets/ship_designer/ext_missile_pod.webp', icon: '🚀' },
  point_defense_cluster: { short: '近防阵', img: '/assets/ship_designer/ext_point_defense.webp', icon: '🛡' },
  external_craft_dock_rack: { short: '小艇坞', img: '/assets/ship_designer/ext_craft_dock_rack.webp', icon: '✈' },
  deployable_radiator_fin: { short: '散热鳍', img: '/assets/ship_designer/ext_radiator_fin.webp', icon: '❄' },
  light_recon_pd_pod: { short: '侦察荚', img: '/assets/ship_designer/ext_recon_pd_pod.webp', icon: '📡' },
};

const COMP_VISUAL = {
  engine_room: { short: '动力室', img: '/assets/ship_designer/mod_engine_room.webp', glyph: '🔥', fixed: true, accent: '#38bdf8' },
  aux_engine_room: { short: '备动力', img: '/assets/ship_designer/mod_engine_room.webp', glyph: '🛟', fixed: true, accent: '#0ea5e9' },
  energy_pool: { short: '能量池', img: '/assets/ship_designer/mod_energy_pool.webp', glyph: '☀', fixed: true, accent: '#f59e0b' },
  thermal_chamber: { short: '散热室', img: '/assets/ship_designer/mod_thermal_chamber.webp', glyph: '❄', fixed: true, accent: '#fb923c' },
  ordnance_magazine: { short: '弹药库', img: '/assets/ship_designer/mod_ordnance_magazine.webp', glyph: '💣', fixed: true, accent: '#ef4444' },
  citadel_bridge: { short: '主舰桥', img: '/assets/ship_designer/mod_citadel_bridge.webp', glyph: '🧭', fixed: true, accent: '#a855f7' },
  service_trunk: { short: '主竖井', img: '/assets/ship_designer/mod_service_trunk.webp', glyph: '↕', fixed: true, accent: '#22d3ee' },
  sealed_legacy_void: { short: '封存腔', img: '', glyph: '◌', fixed: true, accent: '#334155' },
};

const FITOUT_VISUAL = {
  bulk_cargo_racks: { short: '大货舱', img: '/assets/ship_designer/mod_cargo_racks.webp', glyph: '📦', accent: '#f59e0b' },
  shipboard_arms_factory: { short: '兵工厂', img: '/assets/ship_designer/mod_arms_factory.webp', glyph: '⚙', accent: '#fb923c' },
  shipboard_component_workshop: { short: '精工坊', img: '/assets/ship_designer/mod_comp_workshop.webp', glyph: '🏭', accent: '#38bdf8' },
  star_commercial_promenade: { short: '商业街', img: '/assets/ship_designer/mod_commercial_promenade.webp', glyph: '🏮', accent: '#fbbf24' },
  assault_shuttle_hangar: { short: '登陆坞', img: '/assets/ship_designer/mod_shuttle_hangar.webp', glyph: '🚀', accent: '#f43f5e' },
  heavy_ore_solar_refinery: { short: '精炼厂', img: '/assets/ship_designer/mod_ore_refinery.webp', glyph: '⛏', accent: '#f97316' },
  civilian_habitat_city: { short: '居住城', img: '/assets/ship_designer/mod_habitat_city.webp', glyph: '🏙', accent: '#34d399' },
  heavy_marine_barracks: { short: '陆战营', img: '/assets/ship_designer/mod_marine_barracks.webp', glyph: '⚔', accent: '#ef4444' },
  fire_control_supercomputer: { short: '超算室', img: '/assets/ship_designer/mod_fire_control.webp', glyph: '🧠', accent: '#38bdf8' },
  field_hospital_bio_lab: { short: '战地医', img: '/assets/ship_designer/mod_bio_lab.webp', glyph: '✚', accent: '#10b981' },
};

function esc(v) {
  return String(v ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function num(v, fb = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fb;
}

export function faceKey(cellId, dir) {
  return `${cellId}:${dir}`;
}

/**
 * Normalize Rust `map_as_vec` serialized array `[[{cell, dir}, val], ...]` into a lookup Map keyed by `"cell:dir"`.
 */
export function indexFaceMap(entries) {
  const map = new Map();
  if (!Array.isArray(entries)) return map;
  for (const pair of entries) {
    if (!Array.isArray(pair) || pair.length < 2) continue;
    const k = pair[0];
    const v = pair[1];
    if (k && k.cell !== undefined && k.dir) {
      map.set(faceKey(k.cell, k.dir), v);
    }
  }
  return map;
}

export function fitoutVisual(kind) {
  return FITOUT_VISUAL[kind] || ({
    armored_command_bridge: COMP_VISUAL.citadel_bridge,
    fusion_reactor_core: COMP_VISUAL.energy_pool,
    magnetic_torch_engine: COMP_VISUAL.engine_room,
    thermal_radiator_wing: COMP_VISUAL.thermal_chamber,
    heavy_turret_or_spinal_mount: EXT_ASSET.heavy_rail_turret,
    point_defense_array: EXT_ASSET.point_defense_cluster,
  })[kind];
}

export function describeCompartmentVisual(comp) {
  if (!comp || typeof comp !== 'object') {
    return { short: '空舱', img: '', glyph: '◌', fixed: false, accent: '#475569', isSpaceBay: false };
  }
  if (comp.kind === 'engine_room') {
    return comp.is_auxiliary_backup ? COMP_VISUAL.aux_engine_room : COMP_VISUAL.engine_room;
  }
  if (comp.kind === 'space_bay') {
    const fo = comp.fitout && FITOUT_VISUAL[comp.fitout];
    if (fo) {
      return {
        ...fo,
        fixed: false,
        isSpaceBay: true,
        shell: comp.shell,
        spinGravRing: Boolean(comp.spin_grav_ring),
      };
    }
    const isHoney = comp.shell === 'honeycomb_cell_deck';
    return {
      short: isHoney ? '蜂窝舱' : '大舱',
      img: isHoney ? '/assets/ship_designer/mod_habitat_city.webp' : '/assets/ship_designer/mod_cargo_racks.webp',
      glyph: isHoney ? '⬡' : '📦',
      fixed: false,
      isSpaceBay: true,
      shell: comp.shell,
      accent: isHoney ? '#34d399' : '#f59e0b',
      spinGravRing: Boolean(comp.spin_grav_ring),
    };
  }
  const base = COMP_VISUAL[comp.kind] || { short: comp.kind, img: '', glyph: '■', fixed: true, accent: '#64748b' };
  return { ...base, isSpaceBay: false };
}

/**
 * Render the immersive orthographic multi-deck SVG blueprint canvas.
 *
 * Options:
 *   geometry: Rust DeckGeometryCanvas
 *   layout: Rust DeckLayout
 *   evaluation: Optional Rust DeckEvaluation (for gravity/power filters in Designer)
 *   runtime: Optional Rust ShipDeckRuntimeState (for live battle damage & HP bars in Cutaway)
 *   activeDeckZ: integer z of currently displayed deck
 *   activeDomain: 'surface' | 'external' | 'internal' | 'inspect' | 'refit'
 *   activeFacePlane: 'dorsal' | 'ventral' (used when clicking cell center in surface/external mode)
 *   activeFilter: 'assemble' | 'gravity' | 'power' | 'damage'
 *   selectedCellId: number | null
 *   selectedFaceKey: string | null
 *   interactive: boolean (false for read-only inspection)
 *   idPrefix: unique SVG defs clipPath prefix
 */
const ELITE_WARBAND_ICON = {
  gene_paladin: { glyph: '👑', short: '禁卫' },
  breach_assault: { glyph: '⚡', short: '突击' },
  void_breacher: { glyph: '⚡', short: '破舱' },
  exo_hazmat_ranger: { glyph: '☣', short: '防化' },
  exo_hazmat: { glyph: '☣', short: '防化' },
  ironfang_juggernaut: { glyph: '🐗', short: '铁牙' },
  ironfang_warboss: { glyph: '🐗', short: '铁牙' },
  starweave_crystal: { glyph: '💎', short: '织星' },
  starweave_crystal_guard: { glyph: '💎', short: '织星' },
  starweave_aspect: { glyph: '💎', short: '织星' },
  silicant_guard: { glyph: '⚙', short: '硅枢' },
  silicant_anvil_walker: { glyph: '⚙', short: '硅枢' },
  silicant_adept: { glyph: '⚙', short: '硅枢' },
  inverse_bone: { glyph: '☠', short: '裂隙' },
  inverse_bone_guard: { glyph: '☠', short: '裂隙' },
  inverse_stalker: { glyph: '☠', short: '裂隙' },
  swarm_antibody: { glyph: '🦷', short: '抗体' },
  swarm_phagocyte: { glyph: '🦠', short: '白胞' },
};

const ALIEN_STYLE_FRAME = {
  ironfang_scrap: 'rgba(249,115,22,0.72)',
  starweave_crystal: 'rgba(34,211,238,0.72)',
  silicant_forge: 'rgba(251,146,60,0.72)',
  inversewake_rift: 'rgba(192,132,252,0.78)',
  void_organism: 'rgba(132,204,22,0.78)',
};

const DEFENSE_BADGE_ICON = {
  blast_door: '🚪',
  blast_bulkhead_door: '🚪',
  auto_turret: '🔫',
  auto_sentry_turret: '🔫',
  heavy_cannon: '💣',
  heavy_corridor_cannon: '💣',
  vent_valve: '💨',
  sealed_core: '🔒',
  scrap_junk_barricade: '🧱',
  jury_rigged_flak_nest: '💥',
  hardlight_prism_wall: '🔷',
  harmonic_disruptor_node: '🎵',
  magnetic_forge_seal: '🧲',
  rail_servo_sentry: '⚙',
  wailing_bone_ward: '💀',
  muscular_sphincter_valve: '🫀',
  acid_spore_polyp: '🧪',
};

function renderTroopDotCluster(startX, startY, count, colorHex, alignRight = false) {
  const n = Math.max(0, Math.min(10, Math.round(num(count, 0))));
  if (n <= 0) return '';
  const dots = [];
  const stepX = 9.5;
  const stepY = 9.5;
  for (let i = 0; i < n; i++) {
    const col = i % 5;
    const row = Math.floor(i / 5);
    const cx = alignRight ? startX - col * stepX : startX + col * stepX;
    const cy = startY + row * stepY;
    dots.push(
      `<circle cx="${cx}" cy="${cy}" r="3.6" fill="${esc(colorHex)}" stroke="#020617" stroke-width="1.2"/>`,
    );
  }
  return dots.join('');
}

function renderBoardingCellOverlay({ cdef, bcCell, x, y, w, h, idPrefix }) {
  const parts = [];
  const fog = bcCell.fog_state || 'full_known';
  const isUnknown = fog === 'fog_unknown';
  const isStale = fog === 'stale_intel';
  const status = bcCell.status || 'defender_held';
  const prog = Math.max(0, Math.min(100, Math.round(num(bcCell.progress_pct, 0))));

  if (isUnknown) {
    parts.push(`
      <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7"
        fill="rgba(7,12,26,0.92)" stroke="rgba(100,116,139,0.55)" stroke-width="1.4" stroke-dasharray="5,4"/>
      <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7"
        fill="url(#${idPrefix}-fog-hatch)" opacity="0.55"/>
      <text x="${x + w / 2}" y="${y + h / 2 - 2}" text-anchor="middle" fill="#94a3b8" font-size="20" font-weight="800">?</text>
      <text x="${x + w / 2}" y="${y + h / 2 + 14}" text-anchor="middle" fill="#cbd5e1" font-size="9.5" font-weight="700">未侦明舱段</text>
    `);
    return parts.join('');
  }

  // Tactical control tint & border
  const frameStroke = status === 'attacker_seized'
    ? '#f87171'
    : status === 'contested_frontline'
      ? '#fbbf24'
      : isStale
        ? '#f59e0b'
        : bcCell.is_depressurized
          ? '#c084fc'
          : 'rgba(56,189,248,0.55)';
  const frameFill = status === 'attacker_seized'
    ? 'rgba(185,28,28,0.28)'
    : status === 'contested_frontline'
      ? 'rgba(217,119,6,0.24)'
      : bcCell.is_depressurized
        ? 'rgba(126,34,206,0.24)'
        : 'rgba(2,6,23,0.16)';

  parts.push(`
    <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7"
      fill="${frameFill}" stroke="${frameStroke}" stroke-width="${status === 'contested_frontline' ? 2.4 : 1.7}"
      ${isStale ? 'stroke-dasharray="5,3"' : ''}/>
  `);

  // Corner tactical indicators (breach entry + VoidOrganism openness gauge / stale intel / depressurized / contested)
  if (bcCell.breach_openness_pct != null) {
    const bpPct = Math.max(0, Math.min(100, Math.round(num(bcCell.breach_openness_pct, 0))));
    const closed = bpPct <= 0;
    parts.push(`
      <rect x="${x + 4}" y="${y + 4}" width="48" height="14" rx="4" fill="${closed ? 'rgba(127,29,29,0.94)' : 'rgba(22,101,52,0.92)'}" stroke="${closed ? '#f87171' : '#84cc16'}" stroke-width="1"/>
      <text x="${x + 28}" y="${y + 14}" text-anchor="middle" fill="#f8fafc" font-size="8.2" font-weight="800">${closed ? '⚠已愈合' : `⚡口${bpPct}%`}</text>
    `);
  } else if (bcCell.is_breach_entry) {
    parts.push(`
      <rect x="${x + 5}" y="${y + 4}" width="38" height="14" rx="4" fill="rgba(220,38,38,0.92)"/>
      <text x="${x + 24}" y="${y + 14}" text-anchor="middle" fill="#fff" font-size="8.5" font-weight="800">⚡破口</text>
    `);
  } else if (isStale) {
    parts.push(`
      <rect x="${x + 5}" y="${y + 4}" width="44" height="14" rx="4" fill="rgba(180,83,9,0.92)"/>
      <text x="${x + 27}" y="${y + 14}" text-anchor="middle" fill="#fef3c7" font-size="8.5" font-weight="700">⚠旧情报</text>
    `);
  }
  if (bcCell.has_sample_carrier) {
    parts.push(`
      <rect x="${x + w - 46}" y="${y + 4}" width="42" height="14" rx="4" fill="rgba(180,83,9,0.96)" stroke="#fde047" stroke-width="1.2"/>
      <text x="${x + w - 25}" y="${y + 14}" text-anchor="middle" fill="#fef08a" font-size="8.2" font-weight="900">🧬携样</text>
    `);
  } else if (bcCell.is_depressurized) {
    parts.push(`
      <rect x="${x + w - 41}" y="${y + 4}" width="36" height="14" rx="4" fill="rgba(126,34,206,0.90)"/>
      <text x="${x + w - 23}" y="${y + 14}" text-anchor="middle" fill="#f3e8ff" font-size="8.5" font-weight="700">失压</text>
    `);
  } else if (status === 'contested_frontline') {
    parts.push(`
      <rect x="${x + w - 41}" y="${y + 4}" width="36" height="14" rx="4" fill="rgba(217,119,6,0.94)"/>
      <text x="${x + w - 23}" y="${y + 14}" text-anchor="middle" fill="#fffbeb" font-size="8.5" font-weight="800">⚔交火</text>
    `);
  }

  // Alien Environmental Hazard Strip (placed below troop dots at y+33 so dots never overlap hazard text!)
  const hasHazard = Boolean(bcCell.hazard_label_zh);
  if (hasHazard) {
    parts.push(`
      <rect x="${x + 6}" y="${y + 33}" width="${w - 12}" height="12" rx="3" fill="rgba(88,28,135,0.88)" stroke="rgba(244,114,182,0.78)" stroke-width="0.9"/>
      <text x="${x + w / 2}" y="${y + 41.8}" text-anchor="middle" fill="#fde68a" font-size="7.6" font-weight="700">☣ ${esc(bcCell.hazard_label_zh)}</text>
    `);
  }

  // Colored regular troop dots (attacker upper-left, defender upper-right)
  const attDots = num(bcCell.att_dots, 0);
  const defDots = num(bcCell.def_dots, 0);
  if (attDots > 0 || defDots > 0) {
    const attCol = bcCell.att_color_hex || '#ef4444';
    const defCol = bcCell.def_color_hex || '#38bdf8';
    const dotY = hasHazard ? y + 23 : y + 25;
    parts.push(`
      <g opacity="${bcCell.visible_now ? '1' : '0.45'}">
        ${attDots > 0 ? renderTroopDotCluster(x + 11, dotY, attDots, attCol, false) : ''}
        ${defDots > 0 ? renderTroopDotCluster(x + w - 11, dotY, defDots, defCol, true) : ''}
      </g>
    `);
  } else if (!bcCell.visible_now) {
    parts.push(`
      <rect x="${x + w / 2 - 24}" y="${y + 20}" width="48" height="14" rx="4" fill="rgba(15,23,42,0.82)"/>
      <text x="${x + w / 2}" y="${y + 30}" text-anchor="middle" fill="#94a3b8" font-size="8.5">👁无视野</text>
    `);
  }

  // Elite Warband Icons (up to 3 prominent shielded icons in center band)
  const elites = Array.isArray(bcCell.elite_badges) ? bcCell.elite_badges.slice(0, 3) : [];
  if (elites.length > 0) {
    const badgeW = 36;
    const gap = 3;
    const totalW = elites.length * badgeW + (elites.length - 1) * gap;
    const startBx = x + (w - totalW) / 2;
    const by = hasHazard ? y + 47 : y + Math.max(38, Math.round(h * 0.44));
    elites.forEach((eb, idx) => {
      const bx = startBx + idx * (badgeW + gap);
      const meta = ELITE_WARBAND_ICON[eb.icon_key] || { glyph: '★', short: '精锐' };
      const borderCol = eb.color_hex || (eb.side === 'attacker' ? '#f87171' : '#38bdf8');
      const cntTxt = num(eb.heads, 0) >= 1000
        ? `${(num(eb.heads, 0) / 1000).toFixed(1)}k`
        : String(Math.round(num(eb.heads, 0)));
      parts.push(`
        <g>
          <rect x="${bx}" y="${by}" width="${badgeW}" height="16" rx="5"
            fill="rgba(2,6,23,0.92)" stroke="${esc(borderCol)}" stroke-width="1.5"/>
          <text x="${bx + 10}" y="${by + 11.5}" text-anchor="middle" font-size="10">${meta.glyph}</text>
          <text x="${bx + 25}" y="${by + 11}" text-anchor="middle" fill="#f8fafc" font-size="8.2" font-weight="700">${esc(cntTxt)}</text>
        </g>
      `);
    });
  }

  // Internal Fortifications & Heavy Weapons Rail (lower-mid band above label)
  const defs = Array.isArray(bcCell.defenses) ? bcCell.defenses.slice(0, 4) : [];
  if (defs.length > 0) {
    const dw = 24;
    const dgap = 3;
    const totalDw = defs.length * dw + (defs.length - 1) * dgap;
    const startDx = x + (w - totalDw) / 2;
    const dy = hasHazard && elites.length > 0 ? y + h - 34 : y + h - 38;
    defs.forEach((df, idx) => {
      const dx = startDx + idx * (dw + dgap);
      const glyph = DEFENSE_BADGE_ICON[df.kind] || '🛡';
      const st = df.state || 'intact';
      const isOff = st === 'unpowered' || st === 'offline';
      const isBroken = st === 'destroyed' || st === 'breached' || num(df.hp_pct, 100) <= 0;
      const stroke = isBroken ? '#ef4444' : isOff ? '#94a3b8' : '#34d399';
      const fill = isBroken ? 'rgba(127,29,29,0.85)' : isOff ? 'rgba(30,41,59,0.9)' : 'rgba(6,78,59,0.88)';
      parts.push(`
        <g opacity="${isBroken ? '0.55' : '1'}">
          <rect x="${dx}" y="${dy}" width="${dw}" height="15" rx="4" fill="${fill}" stroke="${stroke}" stroke-width="1.2"/>
          <text x="${dx + dw / 2}" y="${dy + 11}" text-anchor="middle" font-size="9.5">${glyph}${isOff ? '⚡' : isBroken ? '✕' : ''}</text>
        </g>
      `);
    });
  }

  // Capture progress bar pinned above bottom border
  if (prog > 0 && prog < 100) {
    parts.push(`
      <rect x="${x + 6}" y="${y + h - 6}" width="${w - 12}" height="4" rx="2" fill="rgba(0,0,0,0.82)"/>
      <rect x="${x + 6}" y="${y + h - 6}" width="${Math.round(((w - 12) * prog) / 100)}" height="4" rx="2" fill="#f59e0b"/>
    `);
  }

  return parts.join('');
}

export function renderMultiDeckBlueprintSvg({
  geometry,
  layout,
  evaluation = null,
  runtime = null,
  boarding = null,
  staffing = null,
  byCell = null,
  activeDeckZ = 0,
  activeDomain = 'internal',
  activeFacePlane = 'dorsal',
  activeFilter = 'assemble',
  selectedCellId = null,
  selectedFaceKey = null,
  interactive = true,
  idPrefix = 'md',
}) {
  if (!geometry || !Array.isArray(geometry.cells) || (!layout && !boarding && !staffing)) {
    return '<div class="v2-empty" style="padding:20px">正在装载三维多甲板工程蓝图...</div>';
  }

  const vw = num(geometry.viewbox_w, 600);
  const vh = num(geometry.viewbox_h, 800);
  const deckDef = (geometry.decks || []).find((d) => num(d.z) === num(activeDeckZ)) || geometry.decks?.[0];
  const deckZ = deckDef ? num(deckDef.z) : 0;
  const staff = new Map((staffing || []).map(c => [c.cell_id, c]));
  const deckCells = geometry.cells.filter(c => num(c.z) === deckZ && (!staffing || staff.has(c.cell_id)));

  const blockByCell = new Map();
  for (const blk of layout?.blocks || []) {
    blockByCell.set(num(blk.anchor_cell), blk);
  }
  const boardingByCell = new Map();
  for (const bcCell of boarding?.cells || []) {
    boardingByCell.set(num(bcCell.cell_id), bcCell);
  }
  const surfaceMap = indexFaceMap(layout?.surface_mounts);
  const externalMap = indexFaceMap(layout?.external_mounts);
  const faceHpMap = runtime ? indexFaceMap(runtime.face_hp_bp) : new Map();
  const mountHpMap = runtime ? indexFaceMap(runtime.mount_hp_bp) : new Map();
  const cellHpArr = Array.isArray(runtime?.cell_hp_bp) ? runtime.cell_hp_bp : null;
  const breachedSet = new Set(Array.isArray(runtime?.breached_entry_cells) ? runtime.breached_entry_cells : []);
  const cookedSet = new Set(Array.isArray(runtime?.cooked_off_cells) ? runtime.cooked_off_cells : []);

  const physByCell = new Map();
  for (const cp of evaluation?.cell_physics || []) {
    physByCell.set(num(cp.cell_id), cp);
  }
  const disconnSet = new Set(
    (evaluation?.network_eval?.disconnected_weapons || []).map((f) => faceKey(f.cell, f.dir)),
  );
  const heatWarnSet = new Set(evaluation?.network_eval?.magazine_heat_warnings || []);

  // Determine active top/belly plane for cell-center surface/external clicks
  let centerDir = null;
  if (deckDef?.has_dorsal_exposure && deckDef?.has_ventral_exposure) {
    centerDir = activeFacePlane === 'ventral' ? 'ventral' : 'dorsal';
  } else if (deckDef?.has_dorsal_exposure) {
    centerDir = 'dorsal';
  } else if (deckDef?.has_ventral_exposure) {
    centerDir = 'ventral';
  }

  const alienStyle = boarding?.architecture_style && boarding.architecture_style !== 'imperial_modular'
    ? boarding.architecture_style
    : null;
  const deckFrameStroke = (alienStyle && ALIEN_STYLE_FRAME[alienStyle])
    || (deckDef?.is_core_deck
      ? 'rgba(245,158,11,0.52)'
      : deckDef?.has_dorsal_exposure
        ? 'rgba(56,189,248,0.52)'
        : 'rgba(129,140,248,0.52)');

  const clipDefs = [];
  const artLayer = [];
  const overlayLayer = [];
  const hitLayer = [];
  const cellRectById = new Map();

  for (const cdef of deckCells) {
    const cid = num(cdef.cell_id);
    const x = num(cdef.svg_x);
    const y = num(cdef.svg_y);
    const w = num(cdef.svg_w);
    const h = num(cdef.svg_h);
    cellRectById.set(cid, { x, y, w, h, cx: x + w / 2, cy: y + h / 2 });
    const roster = staff.get(cid);
    const block = byCell?.get(cid);
    const editable = block && !block.locked_core;
    const blk = blockByCell.get(block?.anchor_cell ?? cid);
    const bcCell = boardingByCell.get(cid) || null;
    const isFogUnknown = Boolean(bcCell && bcCell.fog_state === 'fog_unknown');
    const comp = isFogUnknown ? null : (blk?.compartment || null);
    let vis = describeCompartmentVisual(comp);
    if (roster) {
      const module = fitoutVisual(roster.fitout_kind) || COMP_VISUAL[roster.fitout_kind];
      if (module && comp?.kind !== 'engine_room') vis = module;
      vis = { ...vis, fixed: !editable, isSpaceBay: editable };
    }
    if (!isFogUnknown && bcCell && bcCell.art_asset) {
      vis = {
        short: bcCell.alien_kind_label_zh || bcCell.fitout_label_zh || vis.short,
        img: bcCell.art_asset,
        glyph: alienStyle === 'void_organism' ? '🧬' : alienStyle === 'ironfang_scrap' ? '⚙' : '✦',
        fixed: true,
        accent: deckFrameStroke,
        isSpaceBay: false,
      };
    } else if (!comp && bcCell && !isFogUnknown) {
      const fo = FITOUT_VISUAL[bcCell.fitout_kind] || COMP_VISUAL[bcCell.fitout_kind];
      vis = fo
        ? { ...fo, isSpaceBay: Boolean(FITOUT_VISUAL[bcCell.fitout_kind]) }
        : { short: bcCell.fitout_label_zh || '舱室', img: '', glyph: '■', fixed: false, accent: '#64748b', isSpaceBay: false };
    }
    if (isFogUnknown) {
      vis = { short: '? 未侦明', img: '', glyph: '?', fixed: false, accent: '#475569', isSpaceBay: false };
    }
    const exposedDirs = Array.isArray(cdef.exposed_dirs) ? cdef.exposed_dirs : [];
    const isCoreLocked = Boolean(cdef.is_enclosed_core);
    const isSelCell = selectedCellId !== null && num(selectedCellId) === cid;

    const clipId = `${idPrefix}-clip-${cid}`;
    clipDefs.push(`<clipPath id="${clipId}"><rect x="${x + 4}" y="${y + 4}" width="${w - 8}" height="${h - 8}" rx="6"/></clipPath>`);

    // Cell base socket + centered high-res module tile artwork
    const borderStroke = isSelCell
      ? '#fde047'
      : activeDomain === 'refit' && vis.isSpaceBay
        ? '#38bdf8'
        : vis.fixed
          ? 'rgba(148,163,184,0.65)'
          : vis.accent || 'rgba(56,189,248,0.55)';
    const borderDash = vis.isSpaceBay ? '5,3' : 'none';
    const tileOpacity = !roster && activeDomain === 'refit' && !vis.isSpaceBay ? '0.36' : '0.94';

    artLayer.push(`
      <g opacity="${tileOpacity}">
        <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="8"
          fill="rgba(10,17,30,0.86)" stroke="${borderStroke}" stroke-width="${isSelCell ? 2.6 : 1.5}"
          stroke-dasharray="${borderDash}"/>
        <text x="${x + w / 2}" y="${y + h / 2 + 6}" text-anchor="middle" font-size="24" fill="rgba(148,163,184,0.45)">${vis.glyph}</text>
        ${vis.img ? `
          <image href="${vis.img}" x="${x + 4}" y="${y + 4}" width="${w - 8}" height="${h - 8}"
            preserveAspectRatio="xMidYMid slice" clip-path="url(#${clipId})"/>
        ` : ''}
        <rect x="${x + 4}" y="${y + h - 22}" width="${w - 8}" height="18" rx="4" fill="rgba(2,6,23,0.78)"/>
        <text x="${x + w / 2}" y="${y + h - 9}" text-anchor="middle" fill="#f8fafc" font-size="10.5" font-weight="600">${esc(vis.short)}</text>
        <text x="${x + 9}" y="${y + 15}" fill="${vis.fixed ? '#cbd5e1' : '#7dd3fc'}" font-size="9.5" font-weight="700">${roster ? (editable ? '✎' : '🔒') : vis.fixed ? '🔩' : vis.spinGravRing ? '🌀' : '🛋'}</text>
        <text x="${x + w - 8}" y="${y + 15}" text-anchor="end" fill="rgba(203,213,225,0.62)" font-size="8.5">#${cid}</text>
      </g>
    `);

    if (roster) {
      const badge = (offset, text, color) => `
        <rect x="${x + 6}" y="${y + h - offset}" width="${w - 12}" height="17" rx="6" fill="#030912ed"/>
        <text x="${x + w / 2}" y="${y + h - offset + 13}" text-anchor="middle" fill="${color}" font-size="12" font-weight="700">${esc(text)}</text>`;
      const compact = n => n >= 1000 && n % 1000 === 0 ? (n / 1000) + 'k' : n;
      const pair = (n, cap) => `${compact(n)}/${compact(cap)}`;
      overlayLayer.push(`<g data-staff-cell="${cid}">
        ${badge(41, '⚙ ' + pair(roster.staff_assigned_persons, roster.staff_required_persons),
          roster.staff_assigned_persons < roster.staff_required_persons ? '#fbbf64' : '#89f3d3')}
        ${roster.embark_capacity_persons ? badge(60, (roster.fitout_kind === 'heavy_marine_barracks' ? '🪖 ' : '👥 ') +
          pair(roster.embark_assigned_persons, roster.embark_capacity_persons), '#a5d9ff') : ''}
      </g>`);
    }
    // Visual Filter Overlays (Boarding Tactical / Gravity / Power / Battle Damage)
    const cp = physByCell.get(cid);
    const cellHp = cellHpArr ? num(cellHpArr[cid], 10000) : 10000;

    if (activeFilter === 'boarding' && bcCell) {
      overlayLayer.push(renderBoardingCellOverlay({ cdef, bcCell, x, y, w, h, idPrefix }));
    } else if (activeFilter === 'gravity' && cp) {
      const gColor = cp.zone_tag === 'micro_gravity_gold'
        ? 'rgba(56,189,248,0.34)'
        : cp.zone_tag === 'comfort_gold'
          ? 'rgba(52,211,153,0.34)'
          : cp.zone_tag === 'high_stress_warn'
            ? 'rgba(249,115,22,0.40)'
            : 'rgba(148,163,184,0.16)';
      const gTxt = `${(num(cp.cruise_app_milli_g) / 1000).toFixed(2)}g`;
      const gSub = cp.zone_tag === 'micro_gravity_gold'
        ? '微重+15%'
        : cp.zone_tag === 'comfort_gold'
          ? '舒适+12%'
          : cp.zone_tag === 'high_stress_warn'
            ? '噪振/过载'
            : '常规带';
      overlayLayer.push(`
        <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7" fill="${gColor}" stroke="rgba(255,255,255,0.35)" stroke-width="1"/>
        <rect x="${x + 12}" y="${y + 24}" width="${w - 24}" height="32" rx="6" fill="rgba(2,6,23,0.84)"/>
        <text x="${x + w / 2}" y="${y + 39}" text-anchor="middle" fill="#fef08a" font-size="11.5" font-weight="700">${gTxt}</text>
        <text x="${x + w / 2}" y="${y + 52}" text-anchor="middle" fill="#e2e8f0" font-size="9">${gSub}</text>
      `);
    } else if (activeFilter === 'power') {
      const isSrc = comp?.kind === 'energy_pool';
      const isCool = comp?.kind === 'thermal_chamber';
      const isTrunk = comp?.kind === 'service_trunk';
      const isWarn = heatWarnSet.has(cid);
      if (isSrc || isCool || isTrunk || isWarn) {
        const pCol = isWarn ? 'rgba(239,68,68,0.42)' : isSrc ? 'rgba(245,158,11,0.35)' : isCool ? 'rgba(56,189,248,0.32)' : 'rgba(34,211,238,0.30)';
        const pLbl = isWarn ? '⚠ 殉爆热险' : isSrc ? '⚡ 能源核' : isCool ? '❄ 散热核' : '↕ 无损竖井';
        overlayLayer.push(`
          <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7" fill="${pCol}"/>
          <rect x="${x + 10}" y="${y + 28}" width="${w - 20}" height="20" rx="5" fill="rgba(2,6,23,0.84)"/>
          <text x="${x + w / 2}" y="${y + 42}" text-anchor="middle" fill="#fff" font-size="10" font-weight="700">${pLbl}</text>
        `);
      }
    } else if (activeFilter === 'damage' || (runtime && cellHp < 10000)) {
      const pct = Math.round(cellHp / 100);
      if (pct < 100 || breachedSet.has(cid) || cookedSet.has(cid)) {
        const dmgFill = cookedSet.has(cid) || pct === 0
          ? 'rgba(127,29,29,0.68)'
          : pct < 45
            ? 'rgba(220,38,38,0.46)'
            : 'rgba(245,158,11,0.30)';
        const barCol = pct >= 70 ? '#34d399' : pct >= 35 ? '#f59e0b' : '#ef4444';
        overlayLayer.push(`
          <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7" fill="${dmgFill}"/>
          <rect x="${x + 8}" y="${y + 24}" width="${w - 16}" height="6" rx="3" fill="rgba(0,0,0,0.75)"/>
          <rect x="${x + 8}" y="${y + 24}" width="${Math.round(((w - 16) * pct) / 100)}" height="6" rx="3" fill="${barCol}"/>
          <text x="${x + w / 2}" y="${y + 44}" text-anchor="middle" fill="#fef2f2" font-size="11" font-weight="700">
            ${cookedSet.has(cid) ? '💥 殉爆毁损' : breachedSet.has(cid) ? `⚠ 破口 ${pct}%` : `完好 ${pct}%`}
          </text>
        `);
      }
    }

    // Enclosed Core Lock Overlay when player selects Surface or External brush!
    if ((activeDomain === 'surface' || activeDomain === 'external') && (isCoreLocked || !centerDir)) {
      if (isCoreLocked) {
        overlayLayer.push(`
          <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7" fill="rgba(2,6,23,0.74)" stroke="rgba(248,113,113,0.45)" stroke-dasharray="4,3"/>
          <text x="${x + w / 2}" y="${y + h / 2 - 2}" text-anchor="middle" fill="#fca5a5" font-size="18">🔒</text>
          <text x="${x + w / 2}" y="${y + h / 2 + 14}" text-anchor="middle" fill="#fecaca" font-size="9.5" font-weight="600">封闭核心</text>
        `);
      } else if (!centerDir) {
        overlayLayer.push(`
          <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7" fill="rgba(2,6,23,0.46)"/>
        `);
      }
    }

    // Top/Bottom (Dorsal/Ventral) Surface & External Mount visual badges on center face
    if (centerDir && exposedDirs.includes(centerDir)) {
      const fKey = faceKey(cid, centerDir);
      const skin = surfaceMap.get(fKey);
      const ext = externalMap.get(fKey);
      if (skin && skin !== 'bare_reinforced_hull') {
        const sv = SURFACE_VISUAL[skin] || SURFACE_VISUAL.composite_kinetic_armor;
        const shp = faceHpMap.has(fKey) ? num(faceHpMap.get(fKey), 10000) : 10000;
        overlayLayer.push(`
          <rect x="${x + 3}" y="${y + 3}" width="${w - 6}" height="${h - 6}" rx="7"
            fill="none" stroke="${sv.color}" stroke-width="${skin === 'deflector_shield_emitter' ? 3 : 2.2}"
            stroke-dasharray="${skin === 'deflector_shield_emitter' ? '8,4' : 'none'}"
            opacity="${shp < 3000 ? 0.35 : 0.88}"/>
        `);
      }
      if (ext && EXT_ASSET[ext]) {
        const ev = EXT_ASSET[ext];
        const mhp = mountHpMap.has(fKey) ? num(mountHpMap.get(fKey), 10000) : 10000;
        const broken = mhp < 2500;
        const bx = x + w - 34;
        const by = y + 20;
        const mClip = `${idPrefix}-mc-${cid}-${centerDir}`;
        clipDefs.push(`<clipPath id="${mClip}"><circle cx="${bx + 15}" cy="${by + 15}" r="14"/></clipPath>`);
        overlayLayer.push(`
          <g opacity="${broken ? 0.42 : 1}">
            <circle cx="${bx + 15}" cy="${by + 15}" r="16" fill="#020617" stroke="${broken ? '#ef4444' : '#38bdf8'}" stroke-width="1.8"/>
            <image href="${ev.img}" x="${bx + 1}" y="${by + 1}" width="28" height="28" clip-path="url(#${mClip})"/>
            ${broken ? `<text x="${bx + 15}" y="${by + 19}" text-anchor="middle" fill="#ef4444" font-size="12" font-weight="800">✕</text>` : ''}
          </g>
        `);
      }
    }

    // Perimeter Exposed Side Faces (Port / Starboard / Fore / Aft): 14px Armor Bands + Protruding External Hardpoints!
    const sideDirs = ['port', 'starboard', 'fore', 'aft'];
    for (const dir of sideDirs) {
      if (!exposedDirs.includes(dir)) continue;
      const fKey = faceKey(cid, dir);
      const skin = surfaceMap.get(fKey) || 'bare_reinforced_hull';
      const sv = SURFACE_VISUAL[skin] || SURFACE_VISUAL.bare_reinforced_hull;
      const ext = externalMap.get(fKey);
      const shp = faceHpMap.has(fKey) ? num(faceHpMap.get(fKey), 10000) : 10000;
      const isSelFace = selectedFaceKey === fKey;
      const eligibleGlow = activeDomain === 'surface' || activeDomain === 'external';

      // Strip rect + external mount protruding badge position
      let sx = x;
      let sy = y;
      let sw = 12;
      let sh = h;
      let mx = x;
      let my = y;
      if (dir === 'port') {
        sx = x - 16; sy = y + 6; sw = 12; sh = h - 12;
        mx = x - 62; my = y + h / 2 - 20;
      } else if (dir === 'starboard') {
        sx = x + w + 4; sy = y + 6; sw = 12; sh = h - 12;
        mx = x + w + 22; my = y + h / 2 - 20;
      } else if (dir === 'fore') {
        sx = x + 6; sy = y - 16; sw = w - 12; sh = 12;
        mx = x + w / 2 - 20; my = y - 62;
      } else {
        sx = x + 6; sy = y + h + 4; sw = w - 12; sh = 12;
        mx = x + w / 2 - 20; my = y + h + 22;
      }

      // Layer 2: Armor Band Visual
      overlayLayer.push(`
        <rect x="${sx}" y="${sy}" width="${sw}" height="${sh}" rx="4"
          fill="${skin === 'bare_reinforced_hull' ? 'rgba(71,85,105,0.42)' : sv.color}"
          stroke="${isSelFace ? '#fde047' : eligibleGlow ? '#7dd3fc' : 'rgba(15,23,42,0.85)'}"
          stroke-width="${isSelFace ? 2.2 : eligibleGlow ? 1.4 : 1}"
          opacity="${shp < 3000 ? 0.35 : 0.92}"/>
      `);

      // Layer 2: Protruding External Hardpoint Illustration Badge!
      if (ext && EXT_ASSET[ext]) {
        const ev = EXT_ASSET[ext];
        const mhp = mountHpMap.has(fKey) ? num(mountHpMap.get(fKey), 10000) : 10000;
        const broken = mhp < 2500;
        const disconn = disconnSet.has(fKey);
        const mClip = `${idPrefix}-ext-${cid}-${dir}`;
        clipDefs.push(`<clipPath id="${mClip}"><rect x="${mx + 2}" y="${my + 2}" width="36" height="36" rx="8"/></clipPath>`);
        // Structural mount strut connecting hull strip to protruding hardpoint
        const lineX1 = dir === 'port' ? x - 14 : dir === 'starboard' ? x + w + 14 : x + w / 2;
        const lineY1 = dir === 'fore' ? y - 14 : dir === 'aft' ? y + h + 14 : y + h / 2;
        const lineX2 = mx + 20;
        const lineY2 = my + 20;
        overlayLayer.push(`
          <g opacity="${broken ? 0.42 : 1}">
            <line x1="${lineX1}" y1="${lineY1}" x2="${lineX2}" y2="${lineY2}" stroke="${broken ? '#ef4444' : '#38bdf8'}" stroke-width="3"/>
            <rect x="${mx}" y="${my}" width="40" height="40" rx="9" fill="#020617"
              stroke="${broken || disconn ? '#ef4444' : isSelFace ? '#fde047' : '#38bdf8'}" stroke-width="2"/>
            <image href="${ev.img}" x="${mx + 2}" y="${my + 2}" width="36" height="36" clip-path="url(#${mClip})"/>
            <rect x="${mx + 1}" y="${my + 29}" width="38" height="11" rx="3" fill="rgba(2,6,23,0.84)"/>
            <text x="${mx + 20}" y="${my + 37.5}" text-anchor="middle" fill="#e0f2fe" font-size="8" font-weight="700">${esc(ev.short)}</text>
            ${broken ? `<text x="${mx + 20}" y="${my + 22}" text-anchor="middle" fill="#ef4444" font-size="14" font-weight="900">✕</text>` : ''}
            ${disconn && !broken ? `<text x="${mx + 34}" y="${my + 11}" text-anchor="middle" fill="#fde047" font-size="10">⚠</text>` : ''}
          </g>
        `);
      }

      // Layer 3: Interactive 18px Side Strip + Protruding Mount Hit Target (zero ambiguity!)
      if (interactive && !roster) {
        const hitTitle = `${cdef.label_zh} · ${dir.toUpperCase()} 外露面 (${sv.label}${ext ? ` + ${EXT_ASSET[ext]?.short || ext}` : ''})`;
        hitLayer.push(`
          <rect x="${sx - 3}" y="${sy - 2}" width="${sw + 6}" height="${sh + 4}" rx="5"
            fill="transparent" style="cursor:pointer"
            data-deck-face-cell="${cid}" data-deck-face-dir="${dir}">
            <title>${esc(hitTitle)}</title>
          </rect>
        `);
        if (ext) {
          hitLayer.push(`
            <rect x="${mx}" y="${my}" width="40" height="40" rx="9"
              fill="transparent" style="cursor:pointer"
              data-deck-face-cell="${cid}" data-deck-face-dir="${dir}">
              <title>${esc(hitTitle)}</title>
            </rect>
          `);
        }
      }
    }

    // Layer 3: Cell Center Hit Target
    if (interactive) {
      const hoverHint = activeDomain === 'surface' || activeDomain === 'external'
        ? (isCoreLocked
            ? `${cdef.label_zh}：中夹全封闭核心格（严禁贴装表面/外挂）`
            : centerDir
              ? `${cdef.label_zh}：点击贴装 ${centerDir === 'dorsal' ? '背甲顶盖' : '腹甲底板'}`
              : `${cdef.label_zh}：中层仅外圈 18px 侧舷边带面向太空`)
        : `${cdef.label_zh}：${vis.short}${cp ? ` · ${cp.zone_note_zh}` : ''}`;

      hitLayer.push(`
        <rect x="${x + 2}" y="${y + 2}" width="${w - 4}" height="${h - 4}" rx="7"
          fill="transparent" style="cursor:${(activeDomain === 'surface' || activeDomain === 'external') && isCoreLocked ? 'not-allowed' : 'pointer'}"
          data-deck-cell="${cid}" ${roster ? `tabindex="0" role="button" aria-label="${esc(hoverHint)}" aria-pressed="${isSelCell}"` : ''}
          ${centerDir ? `data-deck-center-dir="${centerDir}"` : ''}>
          <title>${esc(hoverHint)}</title>
        </rect>
      `);
    }
  }

  // Alien Topological Edge Overlays (Ironfang rust-orange blocked barricades & Inversewake violet Rift phase folds)
  if (activeFilter === 'boarding' && boarding) {
    const blockedEdges = Array.isArray(boarding.visible_blocked_edges) ? boarding.visible_blocked_edges : [];
    for (const pair of blockedEdges) {
      if (!Array.isArray(pair) || pair.length < 2) continue;
      const ra = cellRectById.get(num(pair[0]));
      const rb = cellRectById.get(num(pair[1]));
      if (!ra || !rb) continue;
      const mx = (ra.cx + rb.cx) / 2;
      const my = (ra.cy + rb.cy) / 2;
      const horiz = Math.abs(ra.cx - rb.cx) >= Math.abs(ra.cy - rb.cy);
      overlayLayer.push(`
        <g>
          ${horiz
            ? `<line x1="${mx}" y1="${my - 26}" x2="${mx}" y2="${my + 26}" stroke="#f97316" stroke-width="6" stroke-linecap="round"/>
               <line x1="${mx}" y1="${my - 26}" x2="${mx}" y2="${my + 26}" stroke="#431407" stroke-width="2" stroke-dasharray="4,4"/>`
            : `<line x1="${mx - 26}" y1="${my}" x2="${mx + 26}" y2="${my}" stroke="#f97316" stroke-width="6" stroke-linecap="round"/>
               <line x1="${mx - 26}" y1="${my}" x2="${mx + 26}" y2="${my}" stroke="#431407" stroke-width="2" stroke-dasharray="4,4"/>`}
          <circle cx="${mx}" cy="${my}" r="10" fill="#431407" stroke="#fb923c" stroke-width="1.5"/>
          <text x="${mx}" y="${my + 3.5}" text-anchor="middle" font-size="10">🧱</text>
        </g>
      `);
    }
    const riftEdges = Array.isArray(boarding.visible_rift_fold_edges) ? boarding.visible_rift_fold_edges : [];
    for (const pair of riftEdges) {
      if (!Array.isArray(pair) || pair.length < 2) continue;
      const ra = cellRectById.get(num(pair[0]));
      const rb = cellRectById.get(num(pair[1]));
      if (ra && rb) {
        const mx = (ra.cx + rb.cx) / 2;
        const my = (ra.cy + rb.cy) / 2;
        overlayLayer.push(`
          <g>
            <line x1="${ra.cx}" y1="${ra.cy}" x2="${rb.cx}" y2="${rb.cy}"
              stroke="#c084fc" stroke-width="3" stroke-dasharray="7,4" opacity="0.88"/>
            <circle cx="${mx}" cy="${my}" r="10" fill="rgba(59,7,100,0.92)" stroke="#e9d5ff" stroke-width="1.3"/>
            <text x="${mx}" y="${my + 3.5}" text-anchor="middle" font-size="10">🌀</text>
          </g>
        `);
      } else if (ra || rb) {
        const r = ra || rb;
        overlayLayer.push(`
          <g>
            <rect x="${r.x + r.w - 38}" y="${r.y + r.h - 36}" width="34" height="13" rx="4" fill="rgba(88,28,135,0.92)" stroke="#c084fc" stroke-width="1"/>
            <text x="${r.x + r.w - 21}" y="${r.y + r.h - 26.5}" text-anchor="middle" fill="#f3e8ff" font-size="7.8" font-weight="700">🌀折跃</text>
          </g>
        `);
      }
    }
  }

  // Center-of-Mass Crosshair in Gravity filter
  if (activeFilter === 'gravity' && evaluation && deckCells.length > 0) {
    const first = deckCells[0];
    const last = deckCells[deckCells.length - 1];
    const minX = Math.min(...deckCells.map((c) => num(c.svg_x)));
    const maxX = Math.max(...deckCells.map((c) => num(c.svg_x) + num(c.svg_w)));
    const minY = num(first.svg_y);
    const maxY = num(last.svg_y) + num(last.svg_h);
    const comPxX = Math.round(minX + ((maxX - minX) * num(evaluation.com_y_milli, 1000)) / 2000);
    const rowsDen = Math.max(1, (num(geometry.rows, 3) - 1) * 1000);
    const comPxY = Math.round(minY + ((maxY - minY) * num(evaluation.com_x_milli, 1000)) / rowsDen);
    const yawWarn = num(evaluation.thrust_yaw_offset_bp) > 1500;
    overlayLayer.push(`
      <g>
        <circle cx="${comPxX}" cy="${comPxY}" r="14" fill="rgba(2,6,23,0.72)" stroke="${yawWarn ? '#f97316' : '#34d399'}" stroke-width="2.2"/>
        <line x1="${comPxX - 18}" y1="${comPxY}" x2="${comPxX + 18}" y2="${comPxY}" stroke="${yawWarn ? '#f97316' : '#34d399'}" stroke-width="1.6"/>
        <line x1="${comPxX}" y1="${comPxY - 18}" x2="${comPxX}" y2="${comPxY + 18}" stroke="${yawWarn ? '#f97316' : '#34d399'}" stroke-width="1.6"/>
        <text x="${comPxX + 20}" y="${comPxY + 4}" fill="${yawWarn ? '#fdba74' : '#6ee7b7'}" font-size="10" font-weight="700">⊕ 质心</text>
      </g>
    `);
  }

  const fogPattern = `<pattern id="${idPrefix}-fog-hatch" width="12" height="12" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><line x1="0" y1="0" x2="0" y2="12" stroke="rgba(148,163,184,0.35)" stroke-width="2.5"/></pattern>`;
  const pendingWaves = num(boarding?.pending_waves_count, 0);
  const intelPct = boarding ? num(boarding.intel_coverage_pct, 100) : null;
  const resolvedBackdrop = boarding?.backdrop_asset || deckDef?.backdrop_asset || geometry.backdrop_asset;
  const deckIdx = (geometry.decks || []).findIndex((d) => num(d.z) === deckZ);
  const customDeckLbl = Array.isArray(boarding?.deck_layer_labels_zh) && deckIdx >= 0
    ? boarding.deck_layer_labels_zh[deckIdx]
    : null;
  const deckTitleText = customDeckLbl || deckDef?.label_zh || '';

  return `
    <svg data-multideck-svg viewBox="0 0 ${vw} ${vh}" width="100%"
      style="max-height:560px;display:block;user-select:none;-webkit-user-select:none;border-radius:12px;border:1.5px solid ${deckFrameStroke};background:#060c18;box-shadow:0 10px 30px rgba(0,0,0,0.5)">
      <defs>${fogPattern}${clipDefs.join('')}</defs>
      <g pointer-events="none">
        <image href="${esc(resolvedBackdrop)}" x="0" y="0" width="${vw}" height="${vh}" preserveAspectRatio="xMidYMid slice" opacity="0.88"/>
        <rect x="0" y="0" width="${vw}" height="${vh}" fill="${deckDef?.is_core_deck ? 'rgba(15,23,42,0.44)' : 'rgba(6,12,24,0.28)'}"/>
        <rect x="16" y="14" width="236" height="26" rx="7" fill="rgba(2,6,23,0.84)" stroke="${deckFrameStroke}" stroke-width="1"/>
        <text x="28" y="31" fill="#e2e8f0" font-size="11.2" font-weight="700">▲ ${esc(deckDef?.code || 'D0')} · ${esc(deckTitleText)}</text>
        ${boarding ? `
          <rect x="${vw - 266}" y="14" width="252" height="26" rx="7" fill="rgba(2,6,23,0.88)" stroke="${pendingWaves > 0 ? '#f59e0b' : 'rgba(56,189,248,0.55)'}" stroke-width="1.2"/>
          <text x="${vw - 140}" y="31" text-anchor="middle" fill="${pendingWaves > 0 ? '#fde68a' : '#bae6fd'}" font-size="10.2" font-weight="700">
            ${pendingWaves > 0 ? `🚀 外舰增援波次突入中 ×${pendingWaves}` : `👁 情报 ${intelPct}% · ${esc(boarding.mission_plan_label_zh || '跳帮作战')}`}
          </text>
        ` : ''}
        ${artLayer.join('')}
      </g>
      <g pointer-events="none">
        ${overlayLayer.join('')}
      </g>
      <g>
        ${hitLayer.join('')}
      </g>
    </svg>
  `;
}

/**
 * Render the compact vertical elevator-style Deck Switcher + Mini Side-Profile Indicator.
 */
export function renderDeckElevatorHtml({
  geometry,
  activeDeckZ,
  runtime = null,
  boarding = null,
  roleTag = 'designer',
}) {
  if (!geometry || !Array.isArray(geometry.decks)) return '';
  const hitDecks = new Set((runtime?.recent_hit_events || []).map((e) => num(e.deck_z)));
  const contestedDecks = new Set();
  const seizedDecks = new Set();
  for (const bcCell of boarding?.cells || []) {
    if (bcCell.status === 'contested_frontline') contestedDecks.add(num(bcCell.z_layer));
    if (bcCell.status === 'attacker_seized') seizedDecks.add(num(bcCell.z_layer));
  }
  return `
    <div class="v2-col" style="gap:5px" data-morph-key="deck-elev-${roleTag}-${geometry.chassis}">
      <div class="v2-between" style="font-size:11px;color:#94a3b8">
        <span>🛗 分层甲板</span>
        <span class="v2-mono">${geometry.deck_count}层 · ${geometry.cell_count}格</span>
      </div>
      ${geometry.decks.map((d, idx) => {
        const dz = num(d.z);
        const isAct = dz === num(activeDeckZ);
        const hasHit = hitDecks.has(dz);
        const hasFight = contestedDecks.has(dz);
        const hasSeized = seizedDecks.has(dz);
        const customLbl = Array.isArray(boarding?.deck_layer_labels_zh) && boarding.deck_layer_labels_zh[idx]
          ? boarding.deck_layer_labels_zh[idx].split(' ')[0]
          : null;
        const tag = customLbl || (d.is_core_deck ? '🔒夹心' : d.has_dorsal_exposure && d.has_ventral_exposure ? '全露' : d.has_dorsal_exposure ? '背甲' : '腹甲');
        return `
          <button type="button"
            class="v2-btn v2-btn-sm ${isAct ? 'v2-btn-primary' : 'v2-btn-ghost'}"
            style="justify-content:space-between;padding:6px 8px;width:100%"
            data-deck-select-z="${d.z}"
            data-deck-role="${roleTag}">
            <span class="v2-mono" style="font-weight:700">${esc(d.code)}</span>
            <span style="font-size:10.5px;opacity:0.9">${esc(tag)}${hasFight ? ' ⚔' : hasSeized ? ' 🔴' : hasHit ? ' 🔥' : ''}</span>
          </button>
        `;
      }).join('')}
    </div>
  `;
}
