/**
 * StarCompany Spacecraft SVG Renderer
 * Renders distinct industrial sci-fi spacecraft hulls (Miner, Freighter, Corvette)
 * with live part visuals, process finishes, 4-stage progressive construction states,
 * interactive blueprint drafting slots, and thruster/scanner animations.
 */

const SVG_NS = 'http://www.w3.org/2000/svg';

function svgEl(tag, attrs = {}, parent = null) {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v != null) el.setAttribute(k, String(v));
  }
  if (parent) parent.appendChild(el);
  return el;
}

/**
 * Spatial coordinate map for each hull's slots inside the canonical 640x300 ship canvas
 * (Stern on left x~120, Bow on right x~530, Centerline y=150).
 */
export const HULL_SLOT_COORDS = {
  hull_utility: {
    stern_1: { x: 142, y: 150, w: 62, h: 48 },
    ext_1: { x: 245, y: 74, w: 72, h: 34 },
    ext_2: { x: 370, y: 74, w: 72, h: 34 },
    int_1: { x: 245, y: 150, w: 66, h: 46 },
    int_2: { x: 335, y: 150, w: 66, h: 46 },
    int_3: { x: 432, y: 132, w: 68, h: 44 },
    int_4: { x: 432, y: 192, w: 68, h: 44 },
  },
  hull_freighter: {
    stern_1: { x: 122, y: 112, w: 58, h: 42 },
    stern_2: { x: 122, y: 188, w: 58, h: 42 },
    ext_1: { x: 224, y: 70, w: 70, h: 32 },
    ext_2: { x: 224, y: 230, w: 70, h: 32 },
    ext_3: { x: 356, y: 70, w: 70, h: 32 },
    int_1: { x: 224, y: 124, w: 62, h: 40 },
    int_2: { x: 224, y: 176, w: 62, h: 40 },
    int_3: { x: 318, y: 124, w: 66, h: 40 },
    int_4: { x: 318, y: 176, w: 66, h: 40 },
    int_5: { x: 424, y: 138, w: 66, h: 42 },
    hp_1: { x: 432, y: 208, w: 66, h: 36 },
  },
  hull_corvette: {
    stern_1: { x: 126, y: 118, w: 58, h: 40 },
    stern_2: { x: 126, y: 182, w: 58, h: 40 },
    ext_1: { x: 224, y: 74, w: 68, h: 32 },
    ext_2: { x: 224, y: 226, w: 68, h: 32 },
    ext_3: { x: 344, y: 80, w: 68, h: 32 },
    int_1: { x: 224, y: 128, w: 60, h: 36 },
    int_2: { x: 224, y: 172, w: 60, h: 36 },
    int_3: { x: 318, y: 128, w: 62, h: 36 },
    int_4: { x: 318, y: 172, w: 62, h: 36 },
    hp_1: { x: 426, y: 114, w: 64, h: 34 },
    hp_2: { x: 426, y: 186, w: 64, h: 34 },
  },
};

const PROCESS_PALETTE = {
  proc_standard: { trim: '#94a3b8', accent: '#38bdf8', label: '标准' },
  proc_budget_cast: { trim: '#a8a29e', accent: '#f59e0b', label: '模压' },
  proc_precision_light: { trim: '#e2e8f0', accent: '#22d3ee', label: '精锻' },
  proc_mil_spec: { trim: '#cbd5e1', accent: '#fb923c', label: '军规' },
  proc_cryo_thermal: { trim: '#bae6fd', accent: '#34d399', label: '超导' },
};

const PART_SHORT = {
  thruster_chem: '化学推',
  thruster_plasma: '等离子推',
  reactor_fission: '裂变堆',
  reactor_fusion: '聚变堆',
  radiator_fin: '散热翼',
  radiator_cryo: '超导散热',
  armor_light: '轻装甲',
  armor_heavy: '重装甲',
  avionics_std: '航电核',
  cargo_bay: '货舱',
  mining_rig: '采矿仓',
  fuel_tank: '燃料舱',
  structure_brace: '承力架',
  weapon_railgun: '轨道炮',
};

const ZONE_COLOR = {
  stern: '#f59e0b',
  exterior: '#38bdf8',
  internal: '#34d399',
  hardpoint: '#f87171',
};

function hullGeometry(hullId) {
  if (hullId === 'hull_corvette') {
    return {
      outer: 'M 140,104 L 220,86 L 370,96 L 548,142 L 560,150 L 548,158 L 370,204 L 220,214 L 140,196 L 154,150 Z',
      inner: 'M 172,116 L 352,112 L 494,144 L 494,156 L 352,188 L 172,184 Z',
      keel: 'M 148,150 L 546,150',
      ribs: [195, 255, 315, 385, 455],
      livery: 'M 250,94 L 445,120 L 430,128 L 245,103 Z',
      cockpit: 'M 464,140 L 516,146 L 516,154 L 464,160 Z',
      armorTop: 'M 205,86 L 380,96 L 470,118 L 462,126 L 374,106 L 205,96 Z',
      armorBot: 'M 205,214 L 380,204 L 470,182 L 462,174 L 374,194 L 205,204 Z',
    };
  }
  if (hullId === 'hull_freighter') {
    return {
      outer: 'M 134,92 L 195,84 L 456,84 L 518,110 L 542,138 L 542,162 L 518,190 L 456,216 L 195,216 L 134,208 L 146,150 Z',
      inner: 'M 176,102 L 462,102 L 498,128 L 498,172 L 462,198 L 176,198 Z',
      keel: 'M 142,150 L 534,150',
      ribs: [190, 255, 320, 385, 450],
      livery: 'M 196,90 L 446,90 L 456,99 L 196,99 Z',
      cockpit: 'M 484,126 L 524,138 L 524,162 L 484,174 Z',
      armorTop: 'M 192,80 L 458,80 L 502,100 L 496,110 L 454,90 L 192,90 Z',
      armorBot: 'M 192,220 L 458,220 L 502,200 L 496,190 L 454,210 L 192,210 Z',
    };
  }
  // hull_utility (Mining vessel)
  return {
    outer: 'M 152,104 L 210,88 L 418,88 L 480,104 L 532,108 L 532,126 L 492,132 L 492,168 L 532,174 L 532,192 L 480,196 L 418,212 L 210,212 L 152,196 Z',
    inner: 'M 186,112 L 454,112 L 474,130 L 474,170 L 454,188 L 186,188 Z',
    keel: 'M 156,150 L 490,150',
    ribs: [215, 275, 335, 395, 455],
    livery: 'M 216,95 L 414,95 L 414,104 L 216,104 Z',
    cockpit: 'M 442,136 L 478,140 L 478,160 L 442,164 Z',
    armorTop: 'M 206,84 L 424,84 L 478,99 L 474,108 L 420,94 L 206,94 Z',
    armorBot: 'M 206,216 L 424,216 L 478,201 L 474,192 L 420,206 L 206,206 Z',
  };
}

function drawPartVisual(parent, partId, procId, coord, stage, showPlumes) {
  const { x, y } = coord;
  const pal = PROCESS_PALETTE[procId] || PROCESS_PALETTE.proc_standard;
  const g = svgEl('g', { class: `ship-part-vis part-${partId}` }, parent);

  if (partId === 'thruster_chem' || partId === 'thruster_plasma') {
    const isPlasma = partId === 'thruster_plasma';
    // Thruster bell nozzle extending left
    svgEl('path', {
      d: `M ${x - 8},${y - 11} L ${x - 28},${y - 16} L ${x - 28},${y + 16} L ${x - 8},${y + 11} Z`,
      fill: isPlasma ? '#1e3a5f' : '#334155',
      stroke: isPlasma ? '#38bdf8' : '#94a3b8',
      'stroke-width': 1.6,
    }, g);
    svgEl('rect', {
      x: x - 10, y: y - 13, width: 16, height: 26, rx: 3,
      fill: '#1e293b', stroke: pal.trim, 'stroke-width': 1.4,
    }, g);
    if (isPlasma) {
      svgEl('line', { x1: x - 20, y1: y - 14, x2: x - 20, y2: y + 14, stroke: '#22d3ee', 'stroke-width': 2 }, g);
      svgEl('line', { x1: x - 14, y1: y - 12, x2: x - 14, y2: y + 12, stroke: '#38bdf8', 'stroke-width': 1.5 }, g);
    }
    if (showPlumes && stage >= 3) {
      const plumeColor = isPlasma ? '#38bdf8' : '#f59e0b';
      const innerColor = isPlasma ? '#e0f2fe' : '#fef3c7';
      svgEl('path', {
        class: 'thruster-plume',
        d: `M ${x - 28},${y - 11} Q ${x - 74},${y} ${x - 28},${y + 11} Z`,
        fill: plumeColor,
        opacity: 0.75,
      }, g);
      svgEl('path', {
        class: 'thruster-plume-core',
        d: `M ${x - 28},${y - 6} Q ${x - 56},${y} ${x - 28},${y + 6} Z`,
        fill: innerColor,
        opacity: 0.92,
      }, g);
    }
    return;
  }

  if (partId === 'radiator_fin' || partId === 'radiator_cryo') {
    const isCryo = partId === 'radiator_cryo';
    const isTop = y < 150;
    const dir = isTop ? -1 : 1;
    const finColor = isCryo ? '#22d3ee' : '#f97316';
    const finFill = isCryo ? 'rgba(34,211,238,0.22)' : 'rgba(249,115,22,0.22)';
    // Mounting pylons bolted down into hull exterior
    svgEl('line', { x1: x - 12, y1: y - dir * 16, x2: x - 12, y2: y + dir * 2, stroke: '#94a3b8', 'stroke-width': 2.4 }, g);
    svgEl('line', { x1: x + 12, y1: y - dir * 16, x2: x + 12, y2: y + dir * 2, stroke: '#94a3b8', 'stroke-width': 2.4 }, g);
    // Wing fin extending outward
    svgEl('path', {
      d: `M ${x - 24},${y + dir * 1} L ${x - 30},${y + dir * 21} L ${x + 25},${y + dir * 18} L ${x + 22},${y + dir * 1} Z`,
      fill: finFill,
      stroke: finColor,
      'stroke-width': 1.5,
      class: 'radiator-glow',
    }, g);
    for (let dx = -18; dx <= 16; dx += 8) {
      svgEl('line', {
        x1: x + dx, y1: y + dir * 3, x2: x + dx - 3, y2: y + dir * 19,
        stroke: finColor, 'stroke-width': 1, opacity: 0.8,
      }, g);
    }
    return;
  }

  if (partId === 'armor_light' || partId === 'armor_heavy') {
    const isHeavy = partId === 'armor_heavy';
    const h = isHeavy ? 18 : 11;
    svgEl('path', {
      d: `M ${x - 28},${y - h / 2} L ${x - 22},${y - h / 2 - 3} L ${x + 22},${y - h / 2 - 3} L ${x + 28},${y - h / 2} L ${x + 28},${y + h / 2} L ${x - 28},${y + h / 2} Z`,
      fill: isHeavy ? '#475569' : '#334155',
      stroke: isHeavy ? '#fbbf24' : '#94a3b8',
      'stroke-width': isHeavy ? 2 : 1.4,
    }, g);
    if (isHeavy) {
      for (const rx of [-16, 0, 16]) {
        svgEl('rect', { x: x + rx - 5, y: y - 4, width: 10, height: 8, rx: 1, fill: '#1e293b', stroke: '#cbd5e1', 'stroke-width': 0.9 }, g);
      }
    }
    return;
  }

  if (partId === 'weapon_railgun') {
    svgEl('rect', { x: x - 16, y: y - 9, width: 24, height: 18, rx: 3, fill: '#334155', stroke: '#f87171', 'stroke-width': 1.4 }, g);
    svgEl('line', { x1: x + 8, y1: y - 4, x2: x + 36, y2: y - 4, stroke: '#e2e8f0', 'stroke-width': 2.5 }, g);
    svgEl('line', { x1: x + 8, y1: y + 4, x2: x + 36, y2: y + 4, stroke: '#e2e8f0', 'stroke-width': 2.5 }, g);
    svgEl('line', { x1: x + 10, y1: y, x2: x + 32, y2: y, stroke: '#38bdf8', 'stroke-width': 1.4, opacity: 0.9 }, g);
    return;
  }

  if (partId === 'reactor_fission' || partId === 'reactor_fusion') {
    const isFusion = partId === 'reactor_fusion';
    const coreColor = isFusion ? '#22d3ee' : '#34d399';
    svgEl('circle', { cx: x, cy: y, r: 14, fill: '#0f172a', stroke: coreColor, 'stroke-width': 1.6 }, g);
    svgEl('circle', { cx: x, cy: y, r: 7, fill: coreColor, opacity: 0.85, class: 'reactor-pulse' }, g);
    svgEl('circle', { cx: x, cy: y, r: 11, fill: 'none', stroke: coreColor, 'stroke-width': 0.9, 'stroke-dasharray': '3 3' }, g);
    return;
  }

  if (partId === 'cargo_bay') {
    svgEl('rect', { x: x - 20, y: y - 12, width: 40, height: 24, rx: 2, fill: '#1e293b', stroke: '#f59e0b', 'stroke-width': 1.3 }, g);
    svgEl('line', { x1: x - 6, y1: y - 12, x2: x - 6, y2: y + 12, stroke: '#64748b', 'stroke-width': 1 }, g);
    svgEl('line', { x1: x + 6, y1: y - 12, x2: x + 6, y2: y + 12, stroke: '#64748b', 'stroke-width': 1 }, g);
    return;
  }

  if (partId === 'mining_rig') {
    svgEl('rect', { x: x - 18, y: y - 12, width: 32, height: 24, rx: 2, fill: '#292524', stroke: '#fbbf24', 'stroke-width': 1.4 }, g);
    svgEl('polygon', { points: `${x + 14},${y - 8} ${x + 30},${y} ${x + 14},${y + 8}`, fill: '#f59e0b', opacity: 0.85 }, g);
    return;
  }

  if (partId === 'fuel_tank') {
    svgEl('rect', { x: x - 18, y: y - 10, width: 36, height: 20, rx: 9, fill: '#172554', stroke: '#60a5fa', 'stroke-width': 1.5 }, g);
    svgEl('line', { x1: x - 8, y1: y - 10, x2: x - 8, y2: y + 10, stroke: '#93c5fd', 'stroke-width': 1.2 }, g);
    svgEl('line', { x1: x + 8, y1: y - 10, x2: x + 8, y2: y + 10, stroke: '#93c5fd', 'stroke-width': 1.2 }, g);
    return;
  }

  if (partId === 'avionics_std') {
    svgEl('polygon', {
      points: `${x},${y - 12} ${x + 14},${y} ${x},${y + 12} ${x - 14},${y}`,
      fill: '#0f293a', stroke: '#38bdf8', 'stroke-width': 1.4,
    }, g);
    svgEl('circle', { cx: x, cy: y, r: 3.5, fill: '#7dd3fc' }, g);
    return;
  }

  if (partId === 'structure_brace') {
    svgEl('rect', { x: x - 16, y: y - 11, width: 32, height: 22, fill: '#1e293b', stroke: '#cbd5e1', 'stroke-width': 1.4 }, g);
    svgEl('line', { x1: x - 16, y1: y - 11, x2: x + 16, y2: y + 11, stroke: '#94a3b8', 'stroke-width': 1.3 }, g);
    svgEl('line', { x1: x + 16, y1: y - 11, x2: x - 16, y2: y + 11, stroke: '#94a3b8', 'stroke-width': 1.3 }, g);
  }
}

/**
 * Draw the spacecraft group (hull + progressive stage layers + installed modules) into a parent <g>.
 * Coordinate space: 640x300 (center 320, 150).
 */
export function appendShipArt(parent, {
  hullId = 'hull_utility',
  slots = [],
  stage = 4, // 0=blueprint wireframe, 1=keel+ribs, 2=hull+power/thermal, 3=test-fire+scan, 4=finished
  blueprintStyle = false,
  showPlumes = false,
  interactiveHullDef = null,
  selectedSlotId = null,
  slotErrors = {},
  onSelectSlot = null,
}) {
  const geom = hullGeometry(hullId);
  const coords = HULL_SLOT_COORDS[hullId] || HULL_SLOT_COORDS.hull_utility;

  const hasHeavyArmor = slots.some((s) => s.part_id === 'armor_heavy');
  const hasLightArmor = slots.some((s) => s.part_id === 'armor_light');
  const hasPrecision = slots.some((s) => s.process_id === 'proc_precision_light');
  const hasMilSpec = slots.some((s) => s.process_id === 'proc_mil_spec');

  const hullFill = blueprintStyle
    ? 'rgba(14, 42, 66, 0.72)'
    : hasMilSpec
      ? '#263340'
      : hasPrecision
        ? '#2c3d4d'
        : '#22303c';
  const hullStroke = blueprintStyle ? '#38bdf8' : hasPrecision ? '#7dd3fc' : '#94a3b8';

  const shipG = svgEl('g', { class: `ship-art stage-${stage}` }, parent);

  // Stage 0: Blueprint wireframe projection
  if (stage === 0) {
    svgEl('path', {
      d: geom.outer,
      fill: 'rgba(56, 189, 248, 0.08)',
      stroke: '#38bdf8',
      'stroke-width': 1.8,
      'stroke-dasharray': '7 4',
      class: 'holo-wireframe',
    }, shipG);
    svgEl('path', {
      d: geom.keel,
      stroke: '#38bdf8',
      'stroke-width': 1.2,
      'stroke-dasharray': '4 4',
      opacity: 0.7,
    }, shipG);
    for (const rx of geom.ribs) {
      svgEl('line', {
        x1: rx, y1: 100, x2: rx, y2: 200,
        stroke: '#38bdf8', 'stroke-width': 1, 'stroke-dasharray': '3 3', opacity: 0.45,
      }, shipG);
    }
    return shipG;
  }

  // Stage 1: Structural keel & ribs + partial plating
  if (stage === 1) {
    svgEl('path', {
      d: geom.outer,
      fill: 'rgba(30, 41, 59, 0.32)',
      stroke: '#64748b',
      'stroke-width': 1.5,
      'stroke-dasharray': '6 4',
    }, shipG);
    svgEl('path', {
      d: geom.keel,
      stroke: '#cbd5e1',
      'stroke-width': 7,
      'stroke-linecap': 'round',
    }, shipG);
    for (const rx of geom.ribs) {
      svgEl('line', {
        x1: rx, y1: 96, x2: rx, y2: 204,
        stroke: '#94a3b8', 'stroke-width': 4, 'stroke-linecap': 'round',
      }, shipG);
    }
    svgEl('path', {
      d: geom.inner,
      fill: 'rgba(51, 65, 85, 0.65)',
      stroke: '#cbd5e1',
      'stroke-width': 1.6,
    }, shipG);
    return shipG;
  }

  // Stage 2+: Full hull shell + exterior armor + livery
  svgEl('path', {
    d: geom.outer,
    fill: hullFill,
    stroke: hullStroke,
    'stroke-width': blueprintStyle ? 1.8 : 2.2,
  }, shipG);

  // Inner cutaway deck chamber
  svgEl('path', {
    d: geom.inner,
    fill: blueprintStyle ? 'rgba(9, 25, 38, 0.8)' : '#131d27',
    stroke: blueprintStyle ? 'rgba(56,189,248,0.45)' : '#475569',
    'stroke-width': 1.2,
  }, shipG);

  // Keel spine & panel seams
  svgEl('path', {
    d: geom.keel,
    stroke: blueprintStyle ? 'rgba(56,189,248,0.28)' : 'rgba(148,163,184,0.28)',
    'stroke-width': 1.2,
  }, shipG);
  for (const rx of geom.ribs) {
    svgEl('line', {
      x1: rx, y1: 96, x2: rx, y2: 204,
      stroke: blueprintStyle ? 'rgba(56,189,248,0.16)' : 'rgba(148,163,184,0.16)',
      'stroke-width': 1,
    }, shipG);
  }

  // Armor plating belt visible on hull when light/heavy armor is installed
  if (hasHeavyArmor || hasLightArmor) {
    const aFill = hasHeavyArmor ? '#475569' : '#334155';
    const aStroke = hasHeavyArmor ? '#fbbf24' : '#94a3b8';
    svgEl('path', { d: geom.armorTop, fill: aFill, stroke: aStroke, 'stroke-width': hasHeavyArmor ? 1.8 : 1.1, opacity: 0.9 }, shipG);
    svgEl('path', { d: geom.armorBot, fill: aFill, stroke: aStroke, 'stroke-width': hasHeavyArmor ? 1.8 : 1.1, opacity: 0.9 }, shipG);
  }

  // Stage 3 & 4: Livery stripe & cockpit viewport
  if (stage >= 3 || blueprintStyle) {
    const liveryColor = hullId === 'hull_corvette' ? '#f97316' : hullId === 'hull_freighter' ? '#38bdf8' : '#fbbf24';
    svgEl('path', { d: geom.livery, fill: liveryColor, opacity: blueprintStyle ? 0.35 : 0.85 }, shipG);
    svgEl('path', { d: geom.cockpit, fill: '#38bdf8', opacity: blueprintStyle ? 0.45 : 0.72, stroke: '#e0f2fe', 'stroke-width': 1 }, shipG);
  }

  // Draw installed module visuals
  for (const inst of slots) {
    const c = coords[inst.slot_id];
    if (!c) continue;
    drawPartVisual(shipG, inst.part_id, inst.process_id, c, stage, showPlumes);
  }

  // Stage 3: Acceptance laser scan sweep
  if (stage === 3) {
    svgEl('rect', {
      x: 130, y: 50, width: 10, height: 200,
      fill: 'rgba(34, 211, 238, 0.35)',
      class: 'acceptance-scan-beam',
    }, shipG);
  }

  // Interactive Blueprint Drafting Overlay (adjacent topology lines + clickable slot nodes)
  if (interactiveHullDef) {
    const linkG = svgEl('g', { class: 'bp-links' }, shipG);
    const drawn = new Set();
    for (const s of interactiveHullDef.slots) {
      const c1 = coords[s.id];
      if (!c1) continue;
      for (const nb of s.adjacent || []) {
        const key = [s.id, nb].sort().join('|');
        if (drawn.has(key)) continue;
        drawn.add(key);
        const c2 = coords[nb];
        if (!c2) continue;
        svgEl('line', {
          x1: c1.x, y1: c1.y, x2: c2.x, y2: c2.y,
          stroke: 'rgba(56, 189, 248, 0.25)',
          'stroke-width': 1.2,
          'stroke-dasharray': '4 3',
        }, linkG);
      }
    }

    const slotG = svgEl('g', { class: 'bp-slots' }, shipG);
    for (const s of interactiveHullDef.slots) {
      const c = coords[s.id];
      if (!c) continue;
      const inst = slots.find((x) => x.slot_id === s.id);
      const isSelected = selectedSlotId === s.id;
      const errMsg = slotErrors[s.id];
      const zColor = ZONE_COLOR[s.zone] || '#94a3b8';

      const node = svgEl('g', {
        class: `bp-slot-node${isSelected ? ' is-selected' : ''}${errMsg ? ' is-error' : ''}${inst ? ' is-filled' : ''}`,
        'data-slot-id': s.id,
        style: 'cursor:pointer',
      }, slotG);

      svgEl('rect', {
        x: c.x - c.w / 2,
        y: c.y - c.h / 2,
        width: c.w,
        height: c.h,
        rx: 5,
        fill: errMsg
          ? 'rgba(239, 68, 68, 0.25)'
          : isSelected
            ? 'rgba(56, 189, 248, 0.24)'
            : inst
              ? 'rgba(15, 23, 42, 0.58)'
              : 'rgba(15, 23, 42, 0.35)',
        stroke: errMsg ? '#f87171' : isSelected ? '#fbbf24' : zColor,
        'stroke-width': isSelected || errMsg ? 2.2 : 1.2,
        'stroke-dasharray': inst ? null : '4 3',
      }, node);

      const labelTop = svgEl('text', {
        x: c.x,
        y: c.y - 3,
        'text-anchor': 'middle',
        fill: errMsg ? '#fecaca' : '#e2e8f0',
        'font-size': 10.5,
        'font-weight': 600,
      }, node);
      labelTop.textContent = inst ? (PART_SHORT[inst.part_id] || inst.part_id) : `+ ${s.id}`;

      const labelSub = svgEl('text', {
        x: c.x,
        y: c.y + 11,
        'text-anchor': 'middle',
        fill: errMsg ? '#fca5a5' : zColor,
        'font-size': 9,
      }, node);
      const procTag = inst ? (PROCESS_PALETTE[inst.process_id]?.label || '') : s.zone;
      labelSub.textContent = errMsg ? '⚠ 违规' : `${s.id} · ${procTag}`;

      const title = svgEl('title', {}, node);
      title.textContent = errMsg
        ? `${s.id} (${s.zone}) 校验异常：${errMsg}`
        : `${s.id} (${s.zone}) · 点击配置部件与工艺`;

      if (onSelectSlot) {
        node.addEventListener('click', () => onSelectSlot(s.id));
      }
    }
  }

  return shipG;
}

/**
 * Create a standalone Blueprint Drafting SVG or Finished Ship Showcase SVG.
 */
export function createShipSvg(options) {
  const {
    hullId = 'hull_utility',
    blueprintStyle = false,
    titleText = '',
    subtitleText = '',
    backdropImage = null,
    backdropOpacity = null,
  } = options;

  const svg = svgEl('svg', {
    viewBox: '0 0 640 300',
    class: `ship-svg${blueprintStyle ? ' is-blueprint' : ' is-showcase'}`,
    role: 'img',
    'aria-label': titleText || hullId,
  });

  // Atmospheric hangar / orbital launch vista composited cleanly behind spacecraft schematics
  const defs = svgEl('defs', {}, svg);
  const uid = `${hullId}_${blueprintStyle ? 'bp' : 'sc'}_${Math.random().toString(36).slice(2, 7)}`;
  const clip = svgEl('clipPath', { id: `shipClip_${uid}` }, defs);
  svgEl('rect', { x: 0, y: 0, width: 640, height: 300, rx: 10 }, clip);

  const bgGrad = svgEl('linearGradient', { id: `shipBg_${uid}`, x1: '0', y1: '0', x2: '1', y2: '1' }, defs);
  if (blueprintStyle) {
    svgEl('stop', { offset: '0%', 'stop-color': '#071726' }, bgGrad);
    svgEl('stop', { offset: '100%', 'stop-color': '#0b2236' }, bgGrad);
  } else {
    svgEl('stop', { offset: '0%', 'stop-color': '#070f18' }, bgGrad);
    svgEl('stop', { offset: '100%', 'stop-color': '#0e1d2b' }, bgGrad);
  }
  svgEl('rect', { x: 0, y: 0, width: 640, height: 300, rx: 10, fill: `url(#shipBg_${uid})` }, svg);

  const resolvedImg = backdropImage !== undefined && backdropImage !== null
    ? backdropImage
    : blueprintStyle
      ? 'assets/blueprint_hangar_bg.jpg'
      : 'assets/ship_launch_vista.jpg';
  if (resolvedImg) {
    svgEl('image', {
      href: resolvedImg,
      x: 0,
      y: 0,
      width: 640,
      height: 300,
      preserveAspectRatio: 'xMidYMid slice',
      opacity: backdropOpacity != null ? backdropOpacity : blueprintStyle ? 0.34 : 0.52,
      'clip-path': `url(#shipClip_${uid})`,
    }, svg);
    svgEl('rect', {
      x: 0,
      y: 0,
      width: 640,
      height: 300,
      rx: 10,
      fill: blueprintStyle ? 'rgba(6, 18, 30, 0.52)' : 'rgba(6, 12, 20, 0.34)',
    }, svg);
  }

  if (blueprintStyle) {
    // Technical drafting frame & dimension lines (no clutter grid)
    svgEl('rect', { x: 10, y: 10, width: 620, height: 280, rx: 6, fill: 'none', stroke: 'rgba(56,189,248,0.32)', 'stroke-width': 1 }, svg);
    svgEl('line', { x1: 60, y1: 150, x2: 590, y2: 150, stroke: 'rgba(56,189,248,0.2)', 'stroke-dasharray': '10 6' }, svg);
    // Direction callout
    const bowTxt = svgEl('text', { x: 612, y: 26, 'text-anchor': 'end', fill: 'rgba(186,230,253,0.85)', 'font-size': 10, 'letter-spacing': '0.08em' }, svg);
    bowTxt.textContent = '◀ 尾推 STERN  |  船艏 BOW ▶';
  } else {
    // Deep-space starfield streaks for delivery showcase
    const stars = [
      [42, 36, 1.5], [118, 62, 1.2], [210, 28, 1.8], [340, 40, 1.1], [478, 30, 1.6], [585, 58, 1.4],
      [74, 248, 1.4], [180, 266, 1.2], [312, 258, 1.5], [462, 270, 1.2], [568, 240, 1.7], [608, 110, 1.1],
    ];
    for (const [sx, sy, r] of stars) {
      svgEl('circle', { cx: sx, cy: sy, r, fill: '#cbd5e1', opacity: 0.65 }, svg);
    }
  }

  appendShipArt(svg, options);

  if (titleText) {
    const t = svgEl('text', { x: 22, y: 28, fill: '#e2e8f0', 'font-size': 12.5, 'font-weight': 700 }, svg);
    t.textContent = titleText;
  }
  if (subtitleText) {
    const st = svgEl('text', { x: 22, y: 282, fill: '#94a3b8', 'font-size': 10.5 }, svg);
    st.textContent = subtitleText;
  }

  return svg;
}
