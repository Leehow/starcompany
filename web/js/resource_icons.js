/**
 * StarCompany V2 · Canonical Resource Icon & Single-Primary-Color Registry
 * ------------------------------------------------------------------------
 * Pure presentation layer (ZERO gameplay math).
 * Each resource has one simple geometric silhouette on a 16x16 grid and one
 * unmistakable dominant color so badges on the galaxy map, hover tooltips,
 * legends, and cartography dossiers stay 100% consistent at HiDPI.
 */

export const RESOURCE_DISPLAY_ORDER = [
  'energy',
  'minerals',
  'food',
  'alloys',
  'rare_gas',
  'armor_plate',
  'composites',
  'superconductors',
  'machinery',
  'armaments',
  'consumer_goods',
  'cultural_media',
  'luxury_goods',
];

export const MAP_DEPOSIT_LEGEND_IDS = [
  'energy',
  'minerals',
  'food',
  'alloys',
  'rare_gas',
];

export const MAP_IMPERIAL_METRIC_IDS = [
  'tax',
  'pop',
  'troops',
  'ships',
];

export const IMPERIAL_METRIC_SPECS = {
  // 帝国金 · 税收铸币
  tax: {
    short: '税收',
    color: '#facc15',
    textColor: '#fef08a',
    layers: [
      { d: 'M8 1.2 A6.8 6.8 0 1 0 8 14.8 A6.8 6.8 0 1 0 8 1.2 Z', fill: '#facc15' },
      {
        d: 'M8 2.5 A5.5 5.5 0 1 0 8 13.5 A5.5 5.5 0 1 0 8 2.5 Z M8 3.6 A4.4 4.4 0 1 1 8 12.4 A4.4 4.4 0 1 1 8 3.6 Z',
        fill: '#a16207',
        alpha: 0.58,
        rule: 'evenodd',
      },
      { d: 'M3.4 5.2 C4.7 2.8 7.6 1.8 10.6 2.6 C7.8 3.1 5.1 4.4 3.4 5.2 Z', fill: '#fef9c3', alpha: 0.72 },
      { d: 'M8 4.8 L10.7 8.0 L8 11.2 L5.3 8.0 Z', fill: '#854d0e', alpha: 0.82 },
    ],
  },
  // 翠绿 · 帝国人口剪影
  pop: {
    short: '人口',
    color: '#4ade80',
    textColor: '#bbf7d0',
    layers: [
      { d: 'M8 1.6 A3.3 3.3 0 1 0 8 8.2 A3.3 3.3 0 1 0 8 1.6 Z', fill: '#4ade80' },
      { d: 'M2.0 14.5 C2.2 10.4 4.6 8.8 8 8.8 C11.4 8.8 13.8 10.4 14.0 14.5 Z', fill: '#4ade80' },
      { d: 'M8 1.6 A3.3 3.3 0 0 0 5.4 6.8 C6.4 5.2 7.2 3.2 8 1.6 Z', fill: '#bbf7d0', alpha: 0.45 },
      { d: 'M8 8.8 C5.2 8.8 3.1 10.0 2.3 13.4 C4.2 12.0 6.1 11.4 8 11.4 Z', fill: '#bbf7d0', alpha: 0.28 },
    ],
  },
  // 赤红 · 交叉军剑（军队兵员）
  troops: {
    short: '军队',
    color: '#f87171',
    textColor: '#fecaca',
    layers: [
      { d: 'M14.4 1.6 L12.0 2.2 L4.4 9.8 L3.2 8.6 L2.0 9.8 L3.6 11.4 L1.8 13.2 L2.8 14.2 L4.6 12.4 L6.2 14.0 L7.4 12.8 L6.2 11.6 L13.8 4.0 Z', fill: '#f87171' },
      { d: 'M1.6 1.6 L4.0 2.2 L11.6 9.8 L12.8 8.6 L14.0 9.8 L12.4 11.4 L14.2 13.2 L13.2 14.2 L11.4 12.4 L9.8 14.0 L8.6 12.8 L9.8 11.6 L2.2 4.0 Z', fill: '#ef4444' },
      { d: 'M14.4 1.6 L12.0 2.2 L6.0 8.2 L7.2 9.4 L13.8 4.0 Z', fill: '#fecaca', alpha: 0.5 },
    ],
  },
  // 天青 · 战舰轮廓（驻防舰船）
  ships: {
    short: '舰船',
    color: '#38bdf8',
    textColor: '#bae6fd',
    layers: [
      { d: 'M8.0 1.0 L14.4 13.6 L10.2 11.6 L8.0 14.6 L5.8 11.6 L1.6 13.6 Z', fill: '#38bdf8' },
      { d: 'M8.0 1.0 L8.0 14.6 L5.8 11.6 L1.6 13.6 Z', fill: '#bae6fd', alpha: 0.42 },
      { d: 'M8.0 4.4 L9.6 9.3 L8.0 10.8 L6.4 9.3 Z', fill: '#0c4a6e', alpha: 0.68 },
    ],
  },
};

const FALLBACK_SPEC = {
  short: '资',
  color: '#cbd5e1',
  textColor: '#e2e8f0',
  layers: [
    { d: 'M8 1.6 L14.4 8 L8 14.4 L1.6 8 Z', fill: '#cbd5e1' },
    { d: 'M8 1.6 L1.6 8 L8 8 Z', fill: '#f1f5f9', alpha: 0.45 },
  ],
};

export const RESOURCE_ICON_SPECS = {
  // 明黄 · 闪电（能源电池）
  energy: {
    short: '能源',
    color: '#facc15',
    textColor: '#fef08a',
    layers: [
      { d: 'M9.8 0.8 L2.8 9.0 L7.4 9.0 L5.9 15.2 L13.2 6.6 L8.5 6.6 Z', fill: '#facc15' },
      { d: 'M9.8 0.8 L2.8 9.0 L5.4 9.0 L9.2 3.3 Z', fill: '#fef9c3', alpha: 0.58 },
    ],
  },
  // 赤红 · 切面矿晶（基础矿物）
  minerals: {
    short: '矿物',
    color: '#f85c5c',
    textColor: '#fecaca',
    layers: [
      { d: 'M4.2 2.0 L11.8 2.0 L14.8 6.2 L8.0 14.8 L1.2 6.2 Z', fill: '#f44343' },
      { d: 'M4.2 2.0 L11.8 2.0 L10.2 6.2 L5.8 6.2 Z', fill: '#fca5a5', alpha: 0.78 },
      { d: 'M4.2 2.0 L5.8 6.2 L1.2 6.2 Z', fill: '#fecaca', alpha: 0.86 },
      { d: 'M11.8 2.0 L14.8 6.2 L10.2 6.2 Z', fill: '#f87171', alpha: 0.85 },
      { d: 'M10.2 6.2 L14.8 6.2 L8.0 14.8 Z', fill: '#991b1b', alpha: 0.56 },
      { d: 'M1.2 6.2 L5.8 6.2 L8.0 14.8 Z', fill: '#dc2626', alpha: 0.58 },
    ],
  },
  // 翠绿 · 嫩叶（战略粮食）
  food: {
    short: '粮食',
    color: '#4ade80',
    textColor: '#bbf7d0',
    layers: [
      { d: 'M1.4 13.7 L4.0 11.1 L4.9 12.0 L2.3 14.6 Z', fill: '#4ade80' },
      { d: 'M13.8 2.0 C8.2 1.8 3.6 5.0 3.0 10.6 C2.9 11.7 3.3 12.6 4.0 13.1 C4.7 13.6 5.6 13.7 6.8 13.5 C12.0 12.5 14.4 7.6 13.8 2.0 Z', fill: '#4ade80' },
      { d: 'M13.8 2.0 C8.2 1.8 3.6 5.0 3.0 10.6 C5.8 8.0 9.5 5.0 13.8 2.0 Z', fill: '#bbf7d0', alpha: 0.36 },
      { d: 'M4.2 11.8 L10.6 5.4 L11.2 6.0 L4.8 12.4 Z', fill: '#14532d', alpha: 0.82 },
    ],
  },
  // 紫罗兰 · 六角铸锭块（星舰合金）
  alloys: {
    short: '合金',
    color: '#c084fc',
    textColor: '#e9d5ff',
    layers: [
      { d: 'M8.0 1.4 L14.0 4.8 L14.0 11.2 L8.0 14.6 L2.0 11.2 L2.0 4.8 Z', fill: '#c084fc' },
      { d: 'M8.0 1.4 L14.0 4.8 L8.0 8.2 L2.0 4.8 Z', fill: '#e9d5ff', alpha: 0.92 },
      { d: 'M14.0 4.8 L14.0 11.2 L8.0 14.6 L8.0 8.2 Z', fill: '#7e22ce', alpha: 0.88 },
    ],
  },
  // 电光青 · 星云气团（稀有气体）
  rare_gas: {
    short: '稀有气',
    color: '#22d3ee',
    textColor: '#a5f3fc',
    layers: [
      { d: 'M4.2 13.6 C2.1 13.6 0.9 12.2 0.9 10.4 C0.9 8.8 2.0 7.5 3.6 7.2 C4.1 4.6 6.2 2.8 8.8 2.8 C11.3 2.8 13.3 4.5 13.8 6.9 C14.6 7.5 15.1 8.5 15.1 9.8 C15.1 11.9 13.5 13.6 11.4 13.6 Z', fill: '#22d3ee' },
      { d: 'M4.6 7.4 C5.0 5.3 6.7 3.8 8.8 3.8 C10.4 3.8 11.8 4.7 12.5 6.1 C10.6 5.5 7.4 6.1 4.6 7.4 Z', fill: '#cffafe', alpha: 0.62 },
      { d: 'M3.0 12.0 C5.5 12.6 10.5 12.6 13.4 11.6 C12.8 12.9 11.8 13.6 10.4 13.6 L4.2 13.6 C3.4 13.6 2.8 13.0 3.0 12.0 Z', fill: '#0891b2', alpha: 0.45 },
    ],
  },
  // 炽橙 · 装甲盾牌（舰用装甲板）
  armor_plate: {
    short: '装甲板',
    color: '#fb923c',
    textColor: '#fed7aa',
    layers: [
      { d: 'M8.0 1.3 L13.8 3.6 L13.8 7.9 C13.8 11.3 11.3 13.7 8.0 14.9 C4.7 13.7 2.2 11.3 2.2 7.9 L2.2 3.6 Z', fill: '#fb923c' },
      { d: 'M8.0 1.3 L2.2 3.6 L2.2 7.9 C2.2 11.3 4.7 13.7 8.0 14.9 Z', fill: '#ffedd5', alpha: 0.36 },
      { d: 'M8.0 1.3 L13.8 3.6 L13.8 7.9 C13.8 11.3 11.3 13.7 8.0 14.9 Z', fill: '#c2410c', alpha: 0.28 },
    ],
  },
  // 钢蓝 · 叠层菱片（复合材料）
  composites: {
    short: '复合材',
    color: '#60a5fa',
    textColor: '#bfdbfe',
    layers: [
      { d: 'M8.0 1.6 L14.5 5.2 L8.0 8.8 L1.5 5.2 Z', fill: '#93c5fd' },
      { d: 'M1.5 8.8 L8.0 12.4 L14.5 8.8 L14.5 11.1 L8.0 14.7 L1.5 11.1 Z', fill: '#60a5fa' },
    ],
  },
  // 电靛 · 超导环芯（超导元件）
  superconductors: {
    short: '超导',
    color: '#818cf8',
    textColor: '#c7d2fe',
    layers: [
      {
        d: 'M8 1.5 A6.5 6.5 0 1 0 8 14.5 A6.5 6.5 0 1 0 8 1.5 Z M8 4.2 A3.8 3.8 0 1 1 8 11.8 A3.8 3.8 0 1 1 8 4.2 Z',
        fill: '#818cf8',
        rule: 'evenodd',
      },
      { d: 'M8 5.6 A2.4 2.4 0 1 0 8 10.4 A2.4 2.4 0 1 0 8 5.6 Z', fill: '#e0e7ff' },
    ],
  },
  // 暖杏 · 补给货箱（民用消费品）
  consumer_goods: {
    short: '消费品',
    color: '#fdba74',
    textColor: '#ffedd5',
    layers: [
      { d: 'M2.5 4.4 L13.5 4.4 L13.5 13.8 L2.5 13.8 Z', fill: '#fdba74' },
      { d: 'M1.8 2.2 L14.2 2.2 L14.2 5.2 L1.8 5.2 Z', fill: '#ffedd5' },
      { d: 'M6.5 6.6 L9.5 6.6 L9.5 8.4 L6.5 8.4 Z', fill: '#9a3412', alpha: 0.72 },
    ],
  },
  // 玫粉 · 皇家冠冕（贵族奢侈品）
  luxury_goods: {
    short: '奢侈品',
    color: '#f472b6',
    textColor: '#fbcfe8',
    layers: [
      { d: 'M2.0 12.6 L1.4 4.8 L5.3 8.2 L8.0 3.0 L10.7 8.2 L14.6 4.8 L14.0 12.6 Z', fill: '#f472b6' },
      { d: 'M8.0 3.0 L10.7 8.2 L5.3 8.2 Z', fill: '#fbcfe8', alpha: 0.52 },
      { d: 'M2.0 11.2 L14.0 11.2 L14.0 13.2 L2.0 13.2 Z', fill: '#be185d', alpha: 0.45 },
    ],
  },
  // 琥珀铜 · 工业齿轮（重型机械装备）
  machinery: {
    short: '机械',
    color: '#f59e0b',
    textColor: '#fde68a',
    layers: [
      { d: 'M6.6 1.6 L9.4 1.6 L10.1 3.7 L12.2 2.9 L13.8 4.5 L12.8 6.5 L14.6 7.3 L14.6 9.9 L12.7 10.6 L13.5 12.6 L11.9 14.2 L9.9 13.2 L9.2 14.8 L6.6 14.8 L5.9 13.1 L3.9 14.0 L2.3 12.4 L3.2 10.4 L1.4 9.7 L1.4 7.1 L3.2 6.4 L2.4 4.4 L4.0 2.8 L6.0 3.7 Z', fill: '#f59e0b' },
      { d: 'M8.0 5.4 A2.6 2.6 0 1 0 8.0 10.6 A2.6 2.6 0 1 0 8.0 5.4 Z', fill: '#78350f', alpha: 0.85 },
    ],
  },
  // 绯红 · 军工盾矛（军工制式武备）
  armaments: {
    short: '武备',
    color: '#ef4444',
    textColor: '#fecaca',
    layers: [
      { d: 'M8.0 1.4 L13.6 3.8 L13.0 9.4 C12.4 12.0 10.6 13.8 8.0 14.8 C5.4 13.8 3.6 12.0 3.0 9.4 L2.4 3.8 Z', fill: '#ef4444' },
      { d: 'M8.0 3.4 L11.2 4.8 L10.8 8.8 C10.4 10.6 9.4 11.8 8.0 12.6 Z', fill: '#fecaca', alpha: 0.42 },
    ],
  },
  // 青靛 · 典籍星媒（文化典籍与媒体）
  cultural_media: {
    short: '典籍',
    color: '#818cf8',
    textColor: '#e0e7ff',
    layers: [
      { d: 'M2.2 3.0 C4.5 2.4 6.5 2.8 8.0 4.0 C9.5 2.8 11.5 2.4 13.8 3.0 L13.8 13.2 C11.5 12.6 9.5 13.0 8.0 14.0 C6.5 13.0 4.5 12.6 2.2 13.2 Z', fill: '#818cf8' },
      { d: 'M8.0 4.0 L8.0 14.0', fill: '#312e81', alpha: 0.7 },
    ],
  },
};

const _pathCache = new Map();

function getPath2D(d) {
  let p = _pathCache.get(d);
  if (!p && typeof Path2D !== 'undefined') {
    p = new Path2D(d);
    _pathCache.set(d, p);
  }
  return p;
}

export function getResourceSpec(resourceId) {
  return RESOURCE_ICON_SPECS[resourceId] || FALLBACK_SPEC;
}

export function getImperialMetricSpec(metricId) {
  return IMPERIAL_METRIC_SPECS[metricId] || FALLBACK_SPEC;
}

/** Stable visual display ordering for system resource badges (pure presentation). */
export function sortResourcesForDisplay(list, idKey = 'resource_id') {
  if (!Array.isArray(list)) return [];
  return [...list].sort((a, b) => {
    const ia = RESOURCE_DISPLAY_ORDER.indexOf(a?.[idKey]);
    const ib = RESOURCE_DISPLAY_ORDER.indexOf(b?.[idKey]);
    const ra = ia === -1 ? 999 : ia;
    const rb = ib === -1 ? 999 : ib;
    if (ra !== rb) return ra - rb;
    return String(a?.[idKey] || '').localeCompare(String(b?.[idKey] || ''));
  });
}

function drawLayeredSpec(ctx, spec, x, y, size) {
  const scale = size / 16;
  const baseAlpha = ctx.globalAlpha;
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(scale, scale);
  for (const layer of spec.layers) {
    const path = getPath2D(layer.d);
    if (!path) continue;
    ctx.globalAlpha = baseAlpha * (layer.alpha ?? 1);
    ctx.fillStyle = layer.fill;
    ctx.fill(path, layer.rule || 'nonzero');
  }
  ctx.restore();
}

function renderLayeredSvg(spec, size) {
  const body = spec.layers
    .map((layer) => {
      const op = layer.alpha != null && layer.alpha < 1 ? ` fill-opacity="${layer.alpha}"` : '';
      const rule = layer.rule ? ` fill-rule="${layer.rule}"` : '';
      return `<path d="${layer.d}" fill="${layer.fill}"${op}${rule}/>`;
    })
    .join('');
  return `<svg class="v2-res-ico" viewBox="0 0 16 16" width="${size}" height="${size}" aria-hidden="true">${body}</svg>`;
}

/** Paint a crisp vector resource icon onto an HTML5 Canvas2D context at (x, y) top-left. */
export function drawResourceIcon(ctx, resourceId, x, y, size = 11) {
  drawLayeredSpec(ctx, getResourceSpec(resourceId), x, y, size);
}

/** Paint a crisp imperial statecraft metric icon (`tax` | `pop` | `troops` | `ships`). */
export function drawImperialMetricIcon(ctx, metricId, x, y, size = 11) {
  drawLayeredSpec(ctx, getImperialMetricSpec(metricId), x, y, size);
}

/** Render the exact same vector resource icon as inline HTML `<svg>` for legends & tooltips. */
export function resourceIconSvg(resourceId, size = 12) {
  return renderLayeredSvg(getResourceSpec(resourceId), size);
}

/** Render an imperial statecraft metric icon as inline HTML `<svg>`. */
export function imperialMetricIconSvg(metricId, size = 12) {
  return renderLayeredSvg(getImperialMetricSpec(metricId), size);
}

/** Render a compact inline legend strip for all star-map deposit icons. */
export function renderMapResourceLegendHtml(ids = MAP_DEPOSIT_LEGEND_IDS) {
  return ids
    .map((id) => {
      const spec = getResourceSpec(id);
      return `<span class="v2-res-legend-item" style="color:${spec.textColor}">${resourceIconSvg(id, 12)}<span>${spec.short}</span></span>`;
    })
    .join('');
}

/** Render a compact inline legend strip for Space Lord imperial map icons (tax/pop/troops/ships). */
export function renderMapImperialLegendHtml(ids = MAP_IMPERIAL_METRIC_IDS) {
  return ids
    .map((id) => {
      const spec = getImperialMetricSpec(id);
      return `<span class="v2-res-legend-item" style="color:${spec.textColor}">${imperialMetricIconSvg(id, 12)}<span>${spec.short}</span></span>`;
    })
    .join('');
}
