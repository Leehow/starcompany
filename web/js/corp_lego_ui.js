/**
 * StarCompany Phase 1 & 4D · Macro-Block `HullShell × FitOut` LEGO Ship Designer & Port Refit UI
 * ----------------------------------------------------------------------------------------------
 * Strict Engineering Invariants:
 *   1. ZERO gameplay, physics, stress-edge, thermal, kinematics, or buyer-valuation math in JS.
 *      100% of previews and 1-click structural fixes come verbatim from Rust `POST /api/v2/ship_layout.preview`.
 *   2. Zero-flicker DOM updates via `morphHtml` (called by `corp_v2_ui.js`).
 *   3. 100% in-universe StarCompany setting terminology; zero HTML comments inside template literals.
 */

import { MATERIAL_META, PROCESS_META, resLabel } from './corp_art.js';
import { createMultiDeckDesigner } from './ship_multideck_designer_ui.js';

const CHASSIS_TABS = [
  { id: 'small', short: '小型船壳 (6格)', sub: '2×3 · 1k居/1k兵 · 数月', sections: '1 整段' },
  { id: 'medium', short: '中型船壳 (9格)', sub: '3×3 · 1.2万居/2k兵 · 数年', sections: '2 分段' },
  { id: 'capital', short: '大型船壳 (12格)', sub: '4×3 · 10万居/2万兵 · 十几年', sections: '4 分段' },
  { id: 'titan', short: '泰坦舰城 (16格)', sub: '5×3+深核 · 80万居/15万兵 · 百年', sections: '6 巨型分段' },
];

const LEGO_PRESETS = [
  { id: 'armed_merchantman', label: '🚢 远洋武装商船', hint: '通高巨舱大宗货架 + 星际商业街 + 外舷自卫火炮' },
  { id: 'armed_star_liner', label: '🏙 装甲星际客轮', hint: '高刚度多分隔蜂窝居住社区 + 战地医院 + 防空网' },
  { id: 'assault_carrier', label: '⚔ 跳帮突击母舰', hint: '外舷突击登陆艇机库 + 重装陆战队兵营 + 战地医院' },
  { id: 'dreadnought', label: '🛡 主力决战巨舰', hint: '中轴脊柱重炮 + 双核装甲井 + 超算火控' },
  { id: 'anti_swarm_thermal', label: '🔥 抗虫热能清场舰', hint: '高占空比液滴散热翼 + 密集近防阵 + 烧灼重炮' },
  { id: 'industrial_ark', label: '🏭 深空工业母舰', hint: '中轴随舰兵工厂 + 矿石日冕精炼厂 + 远洋补给仓' },
  { id: 'space_city_titan', label: '🌌 太空移动都会', hint: '跨四格生态居住穹顶 + 繁华商业街 + 长磁喷管火炬阵' },
];

const KEEL_MATERIAL_OPTS = [
  { id: 'standard_steel', label: '标准高强舰用钢龙骨 (1.00× 承力)' },
  { id: 'carbon_nano_keel', label: '碳纳米复合承力龙骨 (1.52× 承力 · 减重12%)' },
  { id: 'inertial_gravity_mesh', label: '惯性引力平衡承力网 (1.98× 承力 · 自引力阻尼)' },
];

const SHELL_VISUAL = {
  open_mega_bay: { icon: '📦', fill: 'rgba(245, 158, 11, 0.20)', stroke: '#f59e0b', badge: '巨舱' },
  honeycomb_cell_deck: { icon: '⬡', fill: 'rgba(52, 211, 153, 0.22)', stroke: '#34d399', badge: '蜂窝承重' },
  armored_citadel_vault: { icon: '🛡', fill: 'rgba(192, 132, 252, 0.25)', stroke: '#c084fc', badge: '核心装甲井' },
  exterior_aperture_bay: { icon: '🎯', fill: 'rgba(56, 189, 248, 0.22)', stroke: '#38bdf8', badge: '外舷开口' },
  stern_nozzle_bay: { icon: '🔥', fill: 'rgba(248, 113, 113, 0.24)', stroke: '#f87171', badge: '尾喷管井' },
};

const FITOUT_ICON = {
  bulk_cargo_racks: '📦',
  shipboard_arms_factory: '⚙',
  shipboard_component_workshop: '🏭',
  star_commercial_promenade: '🏮',
  assault_shuttle_hangar: '🚀',
  heavy_ore_solar_refinery: '⛏',
  civilian_habitat_city: '🏙',
  heavy_marine_barracks: '⚔',
  fire_control_supercomputer: '🧠',
  field_hospital_bio_lab: '✚',
  fusion_reactor_core: '☀',
  armored_command_bridge: '🧭',
  heavy_turret_or_spinal_mount: '💥',
  point_defense_array: '🛡',
  thermal_radiator_wing: '❄',
  magnetic_torch_engine: '🔥',
};

const COL_LABEL_ZH = ['左舷', '中轴脊柱', '右舷'];

function esc(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function num(v, fb = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fb;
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

function chassisRowCount(chassis) {
  return chassis === 'small' ? 2 : chassis === 'medium' ? 3 : chassis === 'capital' ? 4 : 5;
}

function cellPixelCenter(coord, rows) {
  if (coord.is_deep_core) {
    return { x: 430, y: 82 + Math.floor((rows * 78) / 2), w: 108, h: 76 };
  }
  const x = 68 + coord.col * 112;
  const y = 66 + coord.row * 78;
  return { x, y, w: 104, h: 70 };
}

function renderMacroCrossSectionSvg({
  layout,
  evaluation,
  cellCatalog,
  shellCatalogMap,
  fitoutCatalogMap,
  activeLayer,
  selectedCellId,
  activeScenarioId,
}) {
  const chassis = layout?.chassis || 'capital';
  const rows = chassisRowCount(chassis);
  const hasDeep = chassis === 'titan';
  const svgW = hasDeep ? 516 : 412;
  const svgH = 118 + rows * 78;

  const coordMap = new Map((cellCatalog || []).map((c) => [num(c.cell_id), c]));
  const blocks = Array.isArray(layout?.blocks) ? layout.blocks : [];

  const cellToBlock = new Map();
  blocks.forEach((blk, idx) => {
    const sr = Math.max(1, num(blk.span_rows, 1));
    const sc = Math.max(1, num(blk.span_cols, 1));
    if (hasDeep && num(blk.anchor_cell) === 15) {
      cellToBlock.set(15, { blk, idx });
      return;
    }
    const r0 = Math.floor(num(blk.anchor_cell) / 3);
    const c0 = num(blk.anchor_cell) % 3;
    for (let dr = 0; dr < sr; dr += 1) {
      for (let dc = 0; dc < sc; dc += 1) {
        const cid = (r0 + dr) * 3 + (c0 + dc);
        cellToBlock.set(cid, { blk, idx });
      }
    }
  });

  const simMap = {
    frontline_battle: evaluation?.frontline_battle_sim,
    pirate_boarding: evaluation?.pirate_boarding_sim,
    leviathan_escape: evaluation?.leviathan_escape_sim,
  };
  const activeSim = simMap[activeScenarioId] || null;
  const breachedSet = new Set(activeSim?.breached_cells || []);
  const depressSet = new Set(activeSim?.depressurized_cells || []);
  const cookoffSet = new Set(evaluation?.cookoff_splash_cells || []);

  const hullTopY = 20;
  const hullBotY = 42 + rows * 78;
  const hullOutline = `M 180 ${hullTopY} L 342 46 L 354 ${hullBotY} L 68 ${hullBotY} L 80 46 Z`;

  const cellRects = [];
  for (const coord of cellCatalog || []) {
    const cid = num(coord.cell_id);
    const pos = cellPixelCenter(coord, rows);
    const left = pos.x - pos.w / 2;
    const top = pos.y - pos.h / 2;
    const entry = cellToBlock.get(cid);
    if (!entry) {
      const isSel = cid === selectedCellId;
      const isBreach = breachedSet.has(cid);
      const posDesc = coord.is_deep_core
        ? '深层主龙骨核心格'
        : `第 ${num(coord.row) + 1} 排${COL_LABEL_ZH[num(coord.col)] || ''}`;
      const aria = `舱格 #${cid}（${posDesc}）：空置骨架走廊，按回车或空格涂刷当前积木，方向键移动焦点`;
      cellRects.push(`
        <g data-lego-cell="${cid}" role="button" tabindex="0" aria-label="${esc(aria)}" style="cursor:pointer">
          <rect x="${left}" y="${top}" width="${pos.w}" height="${pos.h}" rx="7"
            fill="rgba(15,23,42,0.55)"
            stroke="${isSel ? '#facc15' : isBreach ? '#ef4444' : 'rgba(148,163,184,0.32)'}"
            stroke-width="${isSel ? 2.4 : 1.3}" stroke-dasharray="5,4"/>
          <text x="${pos.x}" y="${pos.y - 6}" text-anchor="middle" fill="#94a3b8" font-size="10.5">#${cid} 骨架走廊</text>
          <text x="${pos.x}" y="${pos.y + 12}" text-anchor="middle" fill="#64748b" font-size="9.5">炮弹直穿 · 跳帮秒过</text>
        </g>
      `);
    }
  }

  blocks.forEach((blk) => {
    const anchor = num(blk.anchor_cell);
    const coord = coordMap.get(anchor);
    if (!coord) return;
    const sr = coord.is_deep_core ? 1 : Math.max(1, num(blk.span_rows, 1));
    const sc = coord.is_deep_core ? 1 : Math.max(1, num(blk.span_cols, 1));
    const pos0 = cellPixelCenter(coord, rows);
    const left = pos0.x - pos0.w / 2;
    const top = pos0.y - pos0.h / 2;
    const width = pos0.w + (sc - 1) * 112;
    const height = pos0.h + (sr - 1) * 78;
    const cx = left + width / 2;
    const cy = top + height / 2;

    const vis = SHELL_VISUAL[blk.shell] || SHELL_VISUAL.open_mega_bay;
    const shMeta = shellCatalogMap.get(blk.shell);
    const foMeta = blk.fitout ? fitoutCatalogMap.get(blk.fitout) : null;
    const foIcon = blk.fitout ? FITOUT_ICON[blk.fitout] || '🔧' : '○';

    let isSel = false;
    let isBreach = false;
    let isDepress = false;
    let isCookoff = false;
    if (coord.is_deep_core) {
      isSel = selectedCellId === 15;
      isCookoff = cookoffSet.has(15);
    } else {
      for (let dr = 0; dr < sr; dr += 1) {
        for (let dc = 0; dc < sc; dc += 1) {
          const cid = (coord.row + dr) * 3 + (coord.col + dc);
          if (cid === selectedCellId) isSel = true;
          if (breachedSet.has(cid)) isBreach = true;
          if (depressSet.has(cid)) isDepress = true;
          if (cookoffSet.has(cid)) isCookoff = true;
        }
      }
    }

    const spanTag = sr * sc > 1 ? ` [${sr}×${sc}]` : '';
    const shLabel = shMeta?.label_zh || vis.badge;
    const foLabel = foMeta?.label_zh || '未装修毛坯';
    const primaryTitle =
      activeLayer === 'shell'
        ? `${vis.icon} ${shLabel}${spanTag}`
        : `${foIcon} ${foLabel}`;
    const subTitle =
      activeLayer === 'shell'
        ? `装修: ${foMeta?.label_zh || '空置'}`
        : `毛坯: ${vis.badge}${spanTag} (#${anchor})`;
    const posDesc = coord.is_deep_core
      ? '深层主龙骨核心格'
      : `第 ${num(coord.row) + 1} 排${COL_LABEL_ZH[num(coord.col)] || ''}`;
    const aria = `舱格 #${anchor}（${posDesc}，${sr}×${sc}）：毛坯 ${shLabel}，内部装修 ${foLabel}，按回车或空格涂刷，方向键移动焦点`;

    cellRects.push(`
      <g data-lego-cell="${anchor}" role="button" tabindex="0" aria-label="${esc(aria)}" style="cursor:pointer">
        <rect x="${left}" y="${top}" width="${width}" height="${height}" rx="8"
          fill="${isDepress ? 'rgba(239,68,68,0.30)' : vis.fill}"
          stroke="${isSel ? '#fde047' : isBreach ? '#ef4444' : vis.stroke}"
          stroke-width="${isSel ? 2.8 : activeLayer === 'fitout' ? 2.0 : 1.7}"/>
        ${isCookoff ? `<rect x="${left + 3}" y="${top + 3}" width="${width - 6}" height="${height - 6}" rx="6" fill="none" stroke="rgba(251,191,36,0.55)" stroke-dasharray="3,3" stroke-width="1.2"/>` : ''}
        <text x="${cx}" y="${cy - 6}" text-anchor="middle" fill="#f8fafc" font-weight="600" font-size="10.5">${esc(primaryTitle.slice(0, num(blk.span_cols, 1) > 1 ? 16 : 9))}</text>
        <text x="${cx}" y="${cy + 12}" text-anchor="middle" fill="#cbd5e1" font-size="8.6">${esc(subTitle.slice(0, num(blk.span_cols, 1) > 1 ? 18 : 10))}</text>
        ${isDepress ? `<text x="${left + 8}" y="${top + 14}" fill="#fca5a5" font-size="9" font-weight="700">⚠ 失压</text>` : isBreach ? `<text x="${left + 8}" y="${top + 14}" fill="#fde047" font-size="9" font-weight="700">⚡ 命中</text>` : ''}
      </g>
    `);
  });

  const edgeLines = [];
  for (const edge of evaluation?.structural?.edges || []) {
    const c1 = coordMap.get(num(edge.from_cell));
    const c2 = coordMap.get(num(edge.to_cell));
    if (!c1 || !c2) continue;
    const p1 = cellPixelCenter(c1, rows);
    const p2 = cellPixelCenter(c2, rows);
    const mx = (p1.x + p2.x) / 2;
    const my = (p1.y + p2.y) / 2;
    const band = edge.band || 'green';
    const color =
      band === 'red_crack'
        ? '#ef4444'
        : band === 'orange'
          ? '#fb923c'
          : band === 'yellow'
            ? '#facc15'
            : 'rgba(52,211,153,0.55)';
    const width = band === 'red_crack' ? 4.2 : band === 'orange' ? 3.1 : band === 'yellow' ? 2.3 : 1.5;
    const isDeepStrut = c1.is_deep_core || c2.is_deep_core;

    edgeLines.push(`
      <g pointer-events="none">
        <line x1="${p1.x}" y1="${p1.y}" x2="${p2.x}" y2="${p2.y}"
          stroke="${color}" stroke-width="${width}"
          stroke-dasharray="${isDeepStrut ? '4,3' : 'none'}" opacity="${band === 'green' ? 0.55 : 0.92}"/>
        ${band === 'red_crack' ? `
          <path d="M ${mx - 10} ${my - 7} L ${mx - 2} ${my + 2} L ${mx + 3} ${my - 4} L ${mx + 10} ${my + 7}"
            fill="none" stroke="#fef08a" stroke-width="2.1"/>
          <rect x="${mx - 22}" y="${my - 18}" width="44" height="14" rx="4" fill="#7f1d1d" stroke="#ef4444" stroke-width="1"/>
          <text x="${mx}" y="${my - 8}" text-anchor="middle" fill="#fecaca" font-size="9" font-weight="700">${Math.round(num(edge.util_bp) / 100)}%裂</text>
        ` : band === 'orange' ? `
          <text x="${mx}" y="${my - 4}" text-anchor="middle" fill="#fed7aa" font-size="8.5" font-weight="600">${Math.round(num(edge.util_bp) / 100)}%</text>
        ` : ''}
      </g>
    `);
  }

  const linkLines = [];
  for (const lnk of evaluation?.adjacency_links || []) {
    const c1 = coordMap.get(num(lnk.from_cell));
    const c2 = coordMap.get(num(lnk.to_cell));
    if (!c1 || !c2) continue;
    const p1 = cellPixelCenter(c1, rows);
    const p2 = cellPixelCenter(c2, rows);
    const stroke =
      lnk.kind === 'golden_direct_feed'
        ? '#fbbf24'
        : lnk.kind === 'habitat_heat_discomfort'
          ? '#f43f5e'
          : lnk.kind === 'waste_heat_district_heating'
            ? '#22d3ee'
            : '#a3e635';
    linkLines.push(`
      <line pointer-events="none" x1="${p1.x}" y1="${p1.y - 10}" x2="${p2.x}" y2="${p2.y - 10}"
        stroke="${stroke}" stroke-width="2.4" stroke-dasharray="6,3" opacity="0.9"/>
    `);
  }

  return `
    <svg data-lego-svg viewBox="0 0 ${svgW} ${svgH}" width="100%"
      style="max-height:386px;display:block;user-select:none;-webkit-user-select:none;touch-action:none;background:radial-gradient(circle at 50% 35%, rgba(30,41,59,0.75), rgba(2,6,23,0.94));border-radius:10px;border:1px solid rgba(56,189,248,0.28)">
      <path pointer-events="none" d="${hullOutline}" fill="rgba(15,23,42,0.72)" stroke="rgba(56,189,248,0.38)" stroke-width="2"/>
      <text pointer-events="none" x="68" y="22" text-anchor="middle" fill="#64748b" font-size="10">左舷 PORT</text>
      <text pointer-events="none" x="180" y="16" text-anchor="middle" fill="#38bdf8" font-size="10.5" font-weight="700">▲ 舰首中轴龙骨 SPINE</text>
      <text pointer-events="none" x="292" y="22" text-anchor="middle" fill="#64748b" font-size="10">右舷 STBD</text>
      ${hasDeep ? `<text pointer-events="none" x="430" y="34" text-anchor="middle" fill="#c084fc" font-size="10.5" font-weight="700">▼ 深层主龙骨核心层</text>` : ''}
      ${edgeLines.join('')}
      ${cellRects.join('')}
      ${linkLines.join('')}
      <text pointer-events="none" x="180" y="${svgH - 10}" text-anchor="middle" fill="#94a3b8" font-size="10">▼ 舰尾尾流区 · 按住拖拽连续涂刷 · 方向键+空格键盘拼装</text>
    </svg>
  `;
}

export function createCorpLegoDesigner({ sendCmd, getRoomAuth, requestRender, onSaveAndPitch }) {
  const multiDeck = createMultiDeckDesigner({ sendCmd, getRoomAuth, requestRender, onSaveAndPitch });
  const state = {
    mode: 'lego',
    viewKind: 'multideck', // 'multideck' | 'lego2d'
    name: '天商级远洋武装巨轮 Mk-I',
    chassis: 'capital',
    activeLayer: 'shell',
    brushSpan: '1x1',
    brushShell: 'open_mega_bay',
    brushFitout: 'bulk_cargo_racks',
    selectedCellId: 4,
    activeScenarioId: 'frontline_battle',
    layout: null,
    previewResp: null,
    previewKey: '',
    previewLoading: false,
    previewError: '',
    previewSeq: 0,
    dragSourceCell: null,
    brushStrokeActive: false,
    strokePaintedCells: new Set(),
    strokeDirty: false,
    suppressNextClick: false,
    previewDebounceTimer: 0,
    refitShipId: '',
    refitDraftMap: new Map(),
    refitPreviewResp: null,
    refitPreviewLoading: false,
  };

  async function fetchLegoRefitPreview(shipId, draftMap) {
    const auth = getRoomAuth?.() || {};
    if (!auth.roomId || !auth.token || !shipId || !draftMap || draftMap.size === 0) {
      state.refitPreviewResp = null;
      state.refitPreviewLoading = false;
      requestRender?.();
      return;
    }
    state.refitPreviewLoading = true;
    requestRender?.();
    try {
      const cell_fitouts = {};
      for (const [k, v] of draftMap.entries()) {
        cell_fitouts[String(k)] = v;
      }
      const res = await auth.request('/api/v2/ship_refit.preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify({
          room_id: auth.roomId,
          token: auth.token,
          ship_id: shipId,
          cell_fitouts,
          preset_id: null,
        }),
      });
      const data = await res.json();
      if (state.refitShipId === shipId) {
        state.refitPreviewResp = data;
        state.refitFresh = res.fresh;
      }
    } catch (err) {
      if (state.refitShipId === shipId) {
        state.refitPreviewResp = { ok: false, error_zh: String(err?.message || err) };
      }
    } finally {
      state.refitPreviewLoading = false;
      requestRender?.();
    }
  }

  function currentPreviewKey(extraTag = '') {
    const auth = getRoomAuth?.() || {};
    return `${auth.roomId || ''}|${state.chassis}|${JSON.stringify(state.layout)}|${extraTag}`;
  }

  async function fetchLayoutPreview({ preset = null, applyFixIndex = null, force = false } = {}) {
    if (state.previewDebounceTimer) {
      clearTimeout(state.previewDebounceTimer);
      state.previewDebounceTimer = 0;
    }
    const key = currentPreviewKey(`${preset || ''}:${applyFixIndex ?? ''}`);
    if (!force && !preset && applyFixIndex === null && key === state.previewKey && state.previewResp) {
      return;
    }
    const seq = ++state.previewSeq;
    const auth = getRoomAuth?.() || {};
    state.previewLoading = true;
    state.previewError = '';
    try {
      const body = {
        room_id: auth.roomId || null,
        token: auth.token || null,
        chassis: state.chassis,
      };
      if (preset) {
        body.preset = preset;
      } else if (state.layout) {
        body.layout = state.layout;
      } else {
        body.preset = 'armed_merchantman';
      }
      if (applyFixIndex !== null) {
        body.apply_fix_index = applyFixIndex;
      }
      const res = await auth.request('/api/v2/ship_layout.preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify(body),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      if (seq !== state.previewSeq) return;
      state.previewLoading = false;
      state.previewResp = data;
      state.previewFresh = res.fresh;
      state.layout = data.layout;
      state.chassis = data.layout?.chassis || state.chassis;
      state.previewKey = currentPreviewKey('');
      requestRender?.();
    } catch (err) {
      if (seq !== state.previewSeq) return;
      state.previewLoading = false;
      state.previewError = err?.message || '积木物理验算服务暂不可用';
      requestRender?.();
    }
  }

  function scheduleDebouncedPreview(delayMs = 55) {
    if (state.previewDebounceTimer) {
      clearTimeout(state.previewDebounceTimer);
    }
    state.previewDebounceTimer = setTimeout(() => {
      state.previewDebounceTimer = 0;
      fetchLayoutPreview({ force: true });
    }, delayMs);
  }

  function findBlockCoveringCell(layout, cellId) {
    if (!layout || !Array.isArray(layout.blocks)) return null;
    const hasDeep = layout.chassis === 'titan';
    for (let i = 0; i < layout.blocks.length; i += 1) {
      const b = layout.blocks[i];
      const anchor = num(b.anchor_cell);
      if (hasDeep && anchor === 15) {
        if (cellId === 15) return { blk: b, idx: i };
        continue;
      }
      const sr = Math.max(1, num(b.span_rows, 1));
      const sc = Math.max(1, num(b.span_cols, 1));
      const r0 = Math.floor(anchor / 3);
      const c0 = anchor % 3;
      for (let dr = 0; dr < sr; dr += 1) {
        for (let dc = 0; dc < sc; dc += 1) {
          if ((r0 + dr) * 3 + (c0 + dc) === cellId) return { blk: b, idx: i };
        }
      }
    }
    return null;
  }

  function paintCellInState(cellId) {
    if (!state.layout) return false;
    const prevJson = JSON.stringify(state.layout);
    const next = JSON.parse(prevJson);
    state.selectedCellId = cellId;

    if (state.activeLayer === 'shell') {
      if (state.brushShell === 'empty_corridor') {
        const hit = findBlockCoveringCell(next, cellId);
        if (hit) next.blocks.splice(hit.idx, 1);
      } else {
        const [srRaw, scRaw] = state.brushSpan.split('x').map((x) => Number(x) || 1);
        const rows = chassisRowCount(next.chassis);
        const isDeep = next.chassis === 'titan' && cellId === 15;
        const sr = isDeep ? 1 : Math.min(srRaw, rows - Math.floor(cellId / 3));
        const sc = isDeep ? 1 : Math.min(scRaw, 3 - (cellId % 3));

        const targetCells = new Set();
        if (isDeep) {
          targetCells.add(15);
        } else {
          const r0 = Math.floor(cellId / 3);
          const c0 = cellId % 3;
          for (let dr = 0; dr < sr; dr += 1) {
            for (let dc = 0; dc < sc; dc += 1) {
              targetCells.add((r0 + dr) * 3 + (c0 + dc));
            }
          }
        }
        next.blocks = next.blocks.filter((b) => {
          if (next.chassis === 'titan' && num(b.anchor_cell) === 15) return !targetCells.has(15);
          const bSr = Math.max(1, num(b.span_rows, 1));
          const bSc = Math.max(1, num(b.span_cols, 1));
          const br0 = Math.floor(num(b.anchor_cell) / 3);
          const bc0 = num(b.anchor_cell) % 3;
          for (let dr = 0; dr < bSr; dr += 1) {
            for (let dc = 0; dc < bSc; dc += 1) {
              if (targetCells.has((br0 + dr) * 3 + (bc0 + dc))) return false;
            }
          }
          return true;
        });

        const shCatalog = state.previewResp?.shell_catalog || [];
        const shMeta = shCatalog.find((s) => s.kind === state.brushShell);
        next.blocks.push({
          anchor_cell: cellId,
          span_rows: sr,
          span_cols: sc,
          shell: state.brushShell,
          fitout: shMeta?.default_fitout || null,
        });
      }
      const changed = JSON.stringify(next) !== prevJson;
      if (changed) state.layout = next;
      return changed;
    }

    const hit = findBlockCoveringCell(next, cellId);
    if (!hit) return false;
    const foCatalog = state.previewResp?.fitout_catalog || [];
    const foMeta = foCatalog.find((f) => f.kind === state.brushFitout);
    if (foMeta && Array.isArray(foMeta.compatible_shells) && foMeta.compatible_shells.includes(hit.blk.shell)) {
      hit.blk.fitout = state.brushFitout;
      const changed = JSON.stringify(next) !== prevJson;
      if (changed) state.layout = next;
      return changed;
    }
    return false;
  }

  function applyBrushToCell(cellId) {
    const changed = paintCellInState(cellId);
    requestRender?.();
    if (changed) {
      scheduleDebouncedPreview(45);
    }
  }

  function finishBrushStroke() {
    if (!state.brushStrokeActive) return false;
    state.brushStrokeActive = false;
    state.strokePaintedCells.clear();
    if (state.strokeDirty) {
      state.strokeDirty = false;
      scheduleDebouncedPreview(35);
    }
    setTimeout(() => {
      state.suppressNextClick = false;
    }, 90);
    return true;
  }

  const onWindowPointerUp = () => {
    finishBrushStroke();
  };
  if (typeof window !== 'undefined') {
    window.addEventListener('pointerup', onWindowPointerUp);
    window.addEventListener('mouseup', onWindowPointerUp);
    window.addEventListener('pointercancel', onWindowPointerUp);
    window.addEventListener('blur', onWindowPointerUp);
  }

  function renderModeToggleBar() {
    const isMd = state.mode === 'lego' && state.viewKind === 'multideck';
    const is2d = state.mode === 'lego' && state.viewKind === 'lego2d';
    return `
      <div class="v2-card" style="padding:5px 10px;margin-bottom:4px;border-color:rgba(56,189,248,0.42)" data-morph-key="lego-mode-bar">
        <div class="v2-between" style="flex-wrap:wrap;gap:6px">
          <div>
            <strong style="color:#7dd3fc;font-size:12.5px">🏛 舰船总师蓝图设计院</strong>
            <span class="v2-muted" style="font-size:11px;margin-left:6px">表面装甲护盾 × 外挂武备小艇 × 内部固定舱与可换内饰</span>
          </div>
          <div class="v2-seg">
            <button type="button" style="padding:3px 9px;font-size:11.5px" class="${isMd ? 'is-active' : ''}" data-lego-set-mode="multideck">🏛 三维多甲板（推荐）</button>
            <button type="button" style="padding:3px 9px;font-size:11.5px" class="${is2d ? 'is-active' : ''}" data-lego-set-mode="lego">🧱 2D 快拼</button>
            <button type="button" style="padding:3px 9px;font-size:11.5px" class="${state.mode === 'classic_slots' ? 'is-active' : ''}" data-lego-set-mode="classic_slots">🔩 传统槽位</button>
          </div>
        </div>
      </div>
    `;
  }

  function renderLegoDesignerHtml(ctx) {
    if (state.viewKind === 'multideck') return renderModeToggleBar() + multiDeck.renderHtml();
    if (state.previewResp && !state.previewFresh()) state.previewResp = null;
    if (!state.previewResp && !state.previewLoading && !state.previewError) {
      fetchLayoutPreview(state.layout ? {} : { preset: 'armed_merchantman' });
    }
    const resp = state.previewResp;
    const layout = state.layout || resp?.layout;
    const ev = resp?.evaluation;
    const shellCatalog = resp?.shell_catalog || [];
    const fitoutCatalog = resp?.fitout_catalog || [];
    const shellMap = new Map(shellCatalog.map((s) => [s.kind, s]));
    const fitoutMap = new Map(fitoutCatalog.map((f) => [f.kind, f]));

    const selectedEntry = findBlockCoveringCell(layout, state.selectedCellId);
    const selectedShell = selectedEntry?.blk?.shell || null;
    const compatibleFitoutsForSelected = selectedShell
      ? fitoutCatalog.filter((f) => (f.compatible_shells || []).includes(selectedShell))
      : fitoutCatalog;

    const legoShips = [
      ...(ctx.corpShips || []),
      ...((ctx.raw?.military?.ships || []).filter((s) => s.block_layout && s.location_system_id)),
    ].filter((sh, idx, arr) => sh?.block_layout && arr.findIndex((x) => x.id === sh.id) === idx);
    if (!state.refitShipId && legoShips.length > 0) {
      state.refitShipId = legoShips[0].id;
    }
    const activeRefitShip = legoShips.find((s) => s.id === state.refitShipId) || null;


    const maxUtil = num(ev?.structural?.max_edge_util_bp, 0);
    const launchSafe = ev ? Boolean(ev.structural?.launch_safe) : true;
    const specsValid = ev ? Boolean(ev.synthesized_specs?.valid) : false;
    const navyWtp = ev?.customer_quotes?.navy_quote?.willingness_to_pay ?? ev?.synthesized_specs?.estimated_cost ?? 0;

    return `
      ${renderModeToggleBar()}

      <div class="v2-split-main" data-morph-key="lego-main-split">
        <form class="v2-card" style="padding:9px 12px" data-form-lego-blueprint>
          <div class="v2-between" style="margin-bottom:4px;flex-wrap:wrap;gap:6px">
            <div class="v2-card-title" style="margin:0;font-size:13.5px"><span>1. 通用立体剖面积木底盘（按住拖拽连续涂刷 · 拼法决定定位）</span></div>
            <span class="v2-pill v2-pill-cyan v2-mono">${esc(ev?.dynamic_class_name || '正在验算自动冠名...')}</span>
          </div>

          <div class="v2-grid-4" style="grid-template-columns:repeat(4,minmax(0,1fr));gap:5px;margin-bottom:7px">
            ${CHASSIS_TABS.map((ch) => `
              <button type="button" class="v2-btn ${state.chassis === ch.id ? 'v2-btn-primary' : ''}"
                style="flex-direction:column;align-items:flex-start;padding:5px 7px;overflow:hidden;white-space:normal;text-align:left;line-height:1.25"
                data-lego-chassis="${ch.id}">
                <strong style="font-size:12px">${esc(ch.short)}</strong>
                <small style="opacity:.82;font-size:9.6px">${esc(ch.sub)}</small>
              </button>
            `).join('')}
          </div>

          <div class="v2-role-pills" style="margin-bottom:7px;gap:5px">
            ${LEGO_PRESETS.map((p) => `
              <button type="button" class="v2-btn v2-btn-sm" style="padding:3px 8px" data-lego-preset="${p.id}" title="${esc(p.hint)}">${esc(p.label)}</button>
            `).join('')}
          </div>

          <div style="display:grid;grid-template-columns:1.1fr 1fr 1fr;gap:7px;margin-bottom:7px">
            <select class="v2-select" style="padding:4px 8px;font-size:11.5px" data-lego-keel-mat aria-label="承力主龙骨材料族">
              ${KEEL_MATERIAL_OPTS.map((m) => `
                <option value="${m.id}" ${layout?.keel_material === m.id ? 'selected' : ''}>${esc(m.label)}</option>
              `).join('')}
            </select>
            <select class="v2-select" style="padding:4px 8px;font-size:11.5px" data-lego-proc aria-label="整舰制造工艺">
              ${PROCESS_META.map((p) => {
                const ok = ctx.unlockedProcesses.has(p.id);
                return `<option value="${p.id}" ${layout?.process_id === p.id ? 'selected' : ''} ${!ok ? 'disabled' : ''}>${ok ? '✓ ' : '🔒 '}${esc(p.label)}</option>`;
              }).join('')}
            </select>
            <button type="button" class="v2-btn v2-btn-sm ${layout?.reinforce_steel_girders ? 'v2-btn-amber' : ''}" data-lego-toggle-girders>
              ${layout?.reinforce_steel_girders ? '✓ 加粗重型钢梁 (+48%承力)' : '○ 标准轻量化梁架 (可加粗)'}
            </button>
          </div>

          <div style="padding:7px 10px;border-radius:8px;background:rgba(15,23,42,0.75);border:1px solid rgba(56,189,248,0.28);margin-bottom:8px">
            <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
              <div class="v2-seg">
                <button type="button" class="${state.activeLayer === 'shell' ? 'is-active' : ''}" style="padding:4px 9px;font-size:11.5px" data-lego-layer="shell">🏗 第一层：物理毛坯结构层</button>
                <button type="button" class="${state.activeLayer === 'fitout' ? 'is-active' : ''}" style="padding:4px 9px;font-size:11.5px" data-lego-layer="fitout">🛋 第二层：内部装修用途层</button>
              </div>
              ${state.activeLayer === 'shell' ? `
                <div class="v2-row" style="gap:4px">
                  <span class="v2-muted" style="font-size:10.5px">积木跨度:</span>
                  ${['1x1', '1x2', '2x1', '2x2'].map((sp) => `
                    <button type="button" class="v2-btn v2-btn-sm ${state.brushSpan === sp ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                      style="padding:2px 7px"
                      ${sp === '2x2' && state.chassis === 'small' ? 'disabled' : ''}
                      data-lego-span="${sp}">${sp.replace('x', '×')}</button>
                  `).join('')}
                </div>
              ` : '<span class="v2-pill v2-pill-good" style="font-size:10.5px">点选或按住扫过舱格即可更换室内用途</span>'}
            </div>

            ${state.activeLayer === 'shell' ? `
              <div class="v2-row" style="flex-wrap:wrap;gap:4px">
                ${shellCatalog.map((sh) => {
                  const vis = SHELL_VISUAL[sh.kind] || SHELL_VISUAL.open_mega_bay;
                  return `
                    <button type="button" class="v2-btn v2-btn-sm ${state.brushShell === sh.kind ? 'v2-btn-primary' : ''}"
                      style="padding:3px 8px;font-size:11px"
                      data-lego-brush-shell="${sh.kind}" title="${esc(sh.summary_zh)}">
                      ${vis.icon} ${esc(sh.label_zh)} <small style="opacity:.75">(刚${sh.stiffness})</small>
                    </button>
                  `;
                }).join('')}
                <button type="button" class="v2-btn v2-btn-sm ${state.brushShell === 'empty_corridor' ? 'v2-btn-amber' : 'v2-btn-ghost'}"
                  style="padding:3px 8px;font-size:11px"
                  data-lego-brush-shell="empty_corridor" title="清空为无防护骨架走廊（减重省钱，但炮弹直穿、跳帮秒过）">
                  ◌ 留空走廊
                </button>
              </div>
            ` : `
              <div class="v2-row" style="flex-wrap:wrap;gap:4px">
                ${compatibleFitoutsForSelected.map((fo) => `
                  <button type="button" class="v2-btn v2-btn-sm ${state.brushFitout === fo.kind ? 'v2-btn-primary' : ''}"
                    style="padding:3px 8px;font-size:11px"
                    data-lego-brush-fitout="${fo.kind}">
                    ${FITOUT_ICON[fo.kind] || '🔧'} ${esc(fo.label_zh)}
                  </button>
                `).join('')}
              </div>
            `}
          </div>

          <div class="v2-lego-canvas-workspace">
            <div>
              ${renderMacroCrossSectionSvg({
                layout,
                evaluation: ev,
                cellCatalog: resp?.cell_catalog || [],
                shellCatalogMap: shellMap,
                fitoutCatalogMap: fitoutMap,
                activeLayer: state.activeLayer,
                selectedCellId: state.selectedCellId,
                activeScenarioId: state.activeScenarioId,
              })}
            </div>

            <div class="v2-lego-sticky-rail" data-lego-sticky-actions>
              <div class="v2-between" style="gap:4px">
                <strong style="font-size:12px;color:#7dd3fc">⚓ 即时定型与推销台</strong>
                <span class="v2-pill ${specsValid ? 'v2-pill-good' : 'v2-pill-danger'}" style="font-size:10px">
                  ${specsValid ? '✓ 物理合格' : '⚠ 待解红线'}
                </span>
              </div>

              <div class="v2-field" style="gap:3px">
                <label style="font-size:10.5px">积木舰船型号名称</label>
                <input class="v2-input v2-mono" style="padding:5px 8px;font-size:12px" name="lego_name" data-lego-name value="${esc(state.name)}" required>
              </div>

              <div class="v2-mono" style="font-size:10.5px;color:#cbd5e1;padding:3px 7px;border-radius:6px;background:rgba(0,0,0,0.34)">
                造价 <b>~${fmt(ev?.synthesized_specs?.estimated_cost, 0)} Cr</b> · 海军估值 <b class="v2-good">${fmt(navyWtp, 0)} Cr</b>
              </div>

              <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" style="width:100%;padding:5px 10px" data-lego-save-btn ${!specsValid ? 'disabled' : ''}>
                💾 定型保存蓝图
              </button>

              <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" style="width:100%;padding:5px 10px" data-lego-save-and-pitch ${!specsValid ? 'disabled' : ''}
                title="一键定型保存蓝图并以海军部建议估值递交原型首舰推销立项">
                📨 定型并一键向领主推销
              </button>

              ${selectedEntry ? `
                <div style="padding:6px 8px;border-radius:6px;background:rgba(0,0,0,0.34);border:1px solid rgba(56,189,248,0.22);font-size:11px">
                  <div style="margin-bottom:4px">
                    选中 <b>#${selectedEntry.blk.anchor_cell}</b> (${selectedEntry.blk.span_rows}×${selectedEntry.blk.span_cols}) · <b class="v2-cyan">${esc(shellMap.get(selectedEntry.blk.shell)?.label_zh || selectedEntry.blk.shell)}</b>
                  </div>
                  <select class="v2-select" style="width:100%;padding:4px 7px;font-size:11px" data-lego-cell-fitout-sel="${selectedEntry.blk.anchor_cell}" aria-label="更换选中舱格内部装修">
                    ${fitoutCatalog
                      .filter((f) => (f.compatible_shells || []).includes(selectedEntry.blk.shell))
                      .map((f) => `<option value="${f.kind}" ${selectedEntry.blk.fitout === f.kind ? 'selected' : ''}>${FITOUT_ICON[f.kind] || ''} ${esc(f.label_zh)}</option>`)
                      .join('')}
                  </select>
                </div>
              ` : `
                <div class="v2-muted" style="font-size:10.5px;line-height:1.4">
                  当前选中空走廊 <b>#${state.selectedCellId}</b>：点击、按住横扫或按空格键即可铺设积木。
                </div>
              `}
            </div>
          </div>
        </form>

        <div class="v2-col">
          ${ev ? (() => {
            const quotes = [
              ev.customer_quotes?.navy_quote,
              ev.customer_quotes?.merchant_quote,
              ev.customer_quotes?.voyager_quote,
            ].filter(Boolean);
            const bestQuote = quotes.reduce(
              (best, q) => (!best || num(q.projected_margin_bp, -99999) > num(best.projected_margin_bp, -99999) ? q : best),
              null,
            );
            const bestFix = !launchSafe && Array.isArray(ev.structural?.fix_suggestions) ? ev.structural.fix_suggestions[0] : null;
            return `
              <div class="v2-card" data-morph-key="lego-decision-summary" style="padding:10px 13px;border:1.5px solid ${specsValid ? 'rgba(52,211,153,0.55)' : 'rgba(248,113,113,0.65)'};background:${specsValid ? 'rgba(6,78,59,0.22)' : 'rgba(127,29,29,0.22)'}">
                <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:5px">
                  <strong style="font-size:13.5px;color:${specsValid ? '#6ee7b7' : '#fecaca'}">
                    ⚡ 总师自动决策摘要 · ${esc(ev.dynamic_class_name)}
                  </strong>
                  <span class="v2-pill ${specsValid ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">
                    ${specsValid ? `性价比 ${(num(ev.cost_efficiency_index_bp, 10000) / 10000).toFixed(2)}× · 可立项` : `龙骨/动力红线待解`}
                  </span>
                </div>
                <div class="v2-between" style="flex-wrap:wrap;gap:8px;align-items:center">
                  <div style="font-size:11.5px;color:#e2e8f0;flex:1;min-width:210px">
                    ${bestQuote ? `最匹配买家：<b>${esc(bestQuote.buyer_name_zh)}</b>（建议估值 <b class="v2-good">${fmt(bestQuote.willingness_to_pay, 0)} Cr</b> · 预计毛利 <b class="${num(bestQuote.projected_margin_bp) >= 1500 ? 'v2-good' : 'v2-warn'}">${num(bestQuote.projected_margin_bp) >= 0 ? '+' : ''}${fmtBp(bestQuote.projected_margin_bp)}</b>）` : '全部物理与估值指标由后端 Rust 实时自动演算。'}
                  </div>
                  ${bestFix ? `
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-lego-apply-fix="0">⚡ 一键应用推荐破局：${esc(bestFix.title_zh)}</button>
                  ` : specsValid ? `
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" data-lego-save-and-pitch>📨 一键定型并递交推销</button>
                  ` : ''}
                </div>
              </div>
            `;
          })() : ''}

          ${ev && !launchSafe && Array.isArray(ev.structural?.fix_suggestions) && ev.structural.fix_suggestions.length > 0 ? `
            <div class="v2-card" style="padding:11px 13px;border:1.5px solid #ef4444;background:rgba(127,29,29,0.28)">
              <div class="v2-card-title" style="color:#fecaca;font-size:13px">
                <span>🚨 龙骨剪切应力超限 (${fmtBp(maxUtil)} &gt; 100% 红线裂纹) · 一键三选一破局</span>
              </div>
              <div class="v2-col" style="gap:6px;margin-top:6px">
                ${ev.structural.fix_suggestions.map((sug, idx) => `
                  <div style="padding:7px 9px;border-radius:7px;background:rgba(0,0,0,0.42);border:1px solid rgba(248,113,113,0.42)">
                    <div class="v2-between" style="gap:6px;flex-wrap:wrap">
                      <strong style="color:#fef08a;font-size:12px">${esc(sug.title_zh)}</strong>
                      <span class="v2-pill ${sug.projected_max_util_bp <= 10000 ? 'v2-pill-good' : 'v2-pill-warn'} v2-mono">修复后 ${fmtBp(sug.projected_max_util_bp)}</span>
                    </div>
                    <div style="font-size:11px;color:#e2e8f0;margin:3px 0 5px">${esc(sug.detail_zh)}</div>
                    <div class="v2-between">
                      <span class="v2-pill">${esc(sug.cost_tag_zh)}</span>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-lego-apply-fix="${idx}">⚡ 一键应用破局方案</button>
                    </div>
                  </div>
                `).join('')}
              </div>
            </div>
          ` : ''}

          <div class="v2-card" style="padding:11px 13px">
            <div class="v2-between" style="margin-bottom:6px;flex-wrap:wrap;gap:6px">
              <div class="v2-card-title" style="margin:0;font-size:13.5px"><span>⚡ 舰船四重物理承力遥测</span></div>
              ${ev ? `<span class="v2-pill ${specsValid ? 'v2-pill-good' : 'v2-pill-danger'}">${specsValid ? '✓ 龙骨承力与动力闭环合格' : '⚠ 存在待解除工程红线'}</span>` : ''}
            </div>

            ${ev ? `
              ${!specsValid && Array.isArray(ev.synthesized_specs?.validation_errors) && ev.synthesized_specs.validation_errors.length > 0 ? `
                <div class="v2-contraband-banner" style="margin-bottom:8px;padding:7px 10px">
                  <ul style="margin:0 0 0 16px;padding:0;font-size:11px">
                    ${ev.synthesized_specs.validation_errors.map((e) => `<li>${esc(e)}</li>`).join('')}
                  </ul>
                </div>
              ` : ''}

              ${ev.trim_note_zh ? `
                <div style="padding:5px 9px;border-radius:6px;background:rgba(245,158,11,0.16);border:1px solid rgba(245,158,11,0.45);font-size:11px;color:#fde68a;margin-bottom:7px">
                  🧭 ${esc(ev.trim_note_zh)}
                </div>
              ` : ''}

              <div class="v2-stat-grid">
                <div class="v2-stat-box">
                  <span>自动定名 / 分段</span>
                  <strong class="v2-cyan">${esc(ev.dynamic_class_name)} · ${num(ev.megadock_sections)}段</strong>
                </div>
                <div class="v2-stat-box">
                  <span>模块衍生职能 (下水锁骨架·内舱可换)</span>
                  <strong class="v2-gold">${Array.isArray(ev.capabilities?.role_tags_zh) && ev.capabilities.role_tags_zh.length > 0 ? esc(ev.capabilities.role_tags_zh.join(' · ')) : '自由拼装'}</strong>
                </div>
                <div class="v2-stat-box">
                  <span>移动舰城承载人口</span>
                  <strong class="v2-good">${fmtPop(ev.population_capacity_persons)} (陆战${fmtPop(ev.marine_capacity_persons)})</strong>
                </div>
                <div class="v2-stat-box">
                  <span>龙骨峰值剪切率</span>
                  <strong class="${maxUtil > 10000 ? 'v2-danger' : maxUtil >= 9000 ? 'v2-warn' : 'v2-good'}">${fmtBp(maxUtil)} (${launchSafe ? '安全' : '裂纹'})</strong>
                </div>
                <div class="v2-stat-box">
                  <span>单跳耗时 / 满仓航程</span>
                  <strong class="v2-cyan">${num(ev.single_hop_days)}日/跳 · ${num(ev.max_full_load_hops)}跳 (Δv ${fmt(num(ev.delta_v_milli) / 1000, 0)})</strong>
                </div>
                <div class="v2-stat-box">
                  <span>巡航指标 / 角敏捷</span>
                  <strong class="v2-purple">巡航 ${fmt(num(ev.cruise_speed_milli) / 1000, 2)} · 敏捷 ${fmtBp(ev.angular_agility_bp)}</strong>
                </div>
                <div class="v2-stat-box">
                  <span>火炮持续充能占空比</span>
                  <strong class="${num(ev.duty_cycle_bp) < 7500 ? 'v2-warn' : 'v2-good'}">${fmtBp(ev.duty_cycle_bp)}</strong>
                </div>
                <div class="v2-stat-box">
                  <span>靠港商业创收 / 自造</span>
                  <strong class="v2-warn">+${fmt(num(ev.commercial_income_per_port_milli) / 1000, 0)} Cr/港 · +${fmtBp(ev.underway_ammo_repair_bp)}</strong>
                </div>
                <div class="v2-stat-box">
                  <span>参考造价 / 船台工时</span>
                  <strong class="v2-warn">~${fmt(ev.synthesized_specs?.estimated_cost, 0)} Cr · ${fmt(ev.synthesized_specs?.labor_hours, 0)}h</strong>
                </div>
                <div class="v2-stat-box">
                  <span>跨尺度综合性价比指数</span>
                  <strong class="v2-good">${(num(ev.cost_efficiency_index_bp, 10000) / 10000).toFixed(2)}× 基线</strong>
                </div>
              </div>

              ${Array.isArray(ev.scale_breakthroughs) && ev.scale_breakthroughs.length > 0 ? `
                <div style="margin-top:7px;padding:6px 9px;border-radius:7px;background:rgba(16,185,129,0.09);border:1px solid rgba(52,211,153,0.30);font-size:11px;color:#d1fae5">
                  <strong style="color:#6ee7b7">⚛ 尺度破除物理约束质变：</strong>
                  ${ev.scale_breakthroughs.map((t) => `<div style="margin-top:2px">• ${esc(t)}</div>`).join('')}
                </div>
              ` : ''}

              ${Array.isArray(ev.adjacency_links) && ev.adjacency_links.length > 0 ? `
                <details class="v2-fold" data-fold-key="lego-adj-links" style="margin-top:7px">
                  <summary style="font-size:11.5px;color:#fbbf24"><span>🔥 相邻冷热与直连供能因果链 (${ev.adjacency_links.length} 条)</span><span class="v2-fold-chevron"></span></summary>
                  <div class="v2-fold-body v2-col" style="gap:3px;font-size:11px">
                    ${ev.adjacency_links.map((l) => `<div>• ${esc(l.note_zh)}</div>`).join('')}
                  </div>
                </details>
              ` : ''}
            ` : `<div class="v2-empty">${state.previewError ? esc(state.previewError) : '⏳ 正在验算舰体承力拓扑与性能...'}</div>`}
          </div>

          ${ev ? `
            <div class="v2-card" style="padding:11px 13px">
              <div class="v2-card-title" style="margin-bottom:6px;font-size:13px"><span>🎬 3 秒微缩场景试演与三方买家估值（点击高亮左图破舱点）</span></div>

              <div class="v2-grid-3" style="margin-bottom:8px;gap:6px">
                ${[ev.frontline_battle_sim, ev.pirate_boarding_sim, ev.leviathan_escape_sim].filter(Boolean).map((sim) => {
                  const isAct = state.activeScenarioId === sim.scenario_id;
                  return `
                    <div class="v2-bay-card" data-lego-sim-card="${esc(sim.scenario_id)}"
                      style="padding:7px 9px;cursor:pointer;border-color:${isAct ? '#38bdf8' : 'var(--v2-border)'};background:${isAct ? 'rgba(56,189,248,0.10)' : ''}">
                      <div class="v2-between">
                        <strong style="font-size:11.5px">${esc(sim.title_zh)}</strong>
                        <span class="v2-pill ${sim.score_bp >= 7000 ? 'v2-pill-good' : sim.score_bp >= 4800 ? 'v2-pill-warn' : 'v2-pill-danger'}">${fmtBp(sim.score_bp)}</span>
                      </div>
                      <div class="v2-mono" style="font-size:10.5px;color:#cbd5e1">
                        保全 <b>${fmtBp(sim.survival_bp)}</b> · ${sim.core_or_bridge_held ? '<span class="v2-good">核心稳</span>' : '<span class="v2-danger">失守</span>'}
                      </div>
                    </div>
                  `;
                }).join('')}
              </div>

              <div class="v2-col" style="gap:5px">
                ${[
                  ev.customer_quotes?.navy_quote,
                  ev.customer_quotes?.merchant_quote,
                  ev.customer_quotes?.voyager_quote,
                ].filter(Boolean).map((q) => {
                  const marginGood = num(q.projected_margin_bp) >= 1500;
                  return `
                    <div style="padding:6px 9px;border-radius:7px;background:rgba(0,0,0,0.32);border:1px solid var(--v2-border)">
                      <div class="v2-between" style="flex-wrap:wrap;gap:6px">
                        <strong style="font-size:12px">🏛 ${esc(q.buyer_name_zh)}</strong>
                        <div class="v2-row" style="gap:5px">
                          <span class="v2-mono v2-good" style="font-size:12px">估值 <b>${fmt(q.willingness_to_pay, 0)} Cr</b></span>
                          <span class="v2-pill ${marginGood ? 'v2-pill-good' : num(q.projected_margin_bp) >= 0 ? 'v2-pill-warn' : 'v2-pill-danger'}">
                            毛利 ${num(q.projected_margin_bp) >= 0 ? '+' : ''}${fmtBp(q.projected_margin_bp)}
                          </span>
                        </div>
                      </div>
                      <div class="v2-muted" style="font-size:10.5px;margin-top:2px">
                        ${(q.reasons || []).slice(0, 2).map((r) => esc(r)).join(' · ')}
                      </div>
                    </div>
                  `;
                }).join('')}
              </div>
            </div>
          ` : ''}
        </div>
      </div>

      <details class="v2-fold" data-fold-key="lego-port-refit-fold" data-morph-key="lego-port-refit" ${legoShips.length > 0 ? 'open' : ''}>
        <summary>
          <div class="v2-row" style="gap:8px;flex-wrap:wrap">
            <strong>🔧 在港巨舰「不动毛坯 · 快速重搞室内装修」工坊（仅耗新建 5%–15% 造价与工期）</strong>
            <span class="v2-pill ${legoShips.length > 0 ? 'v2-pill-good' : 'v2-pill-purple'}">${legoShips.length > 0 ? `在港可快改 ${legoShips.length} 艘` : '战时可将商业街秒改随舰军火厂'}</span>
          </div>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          ${legoShips.length === 0 ? `
            <div class="v2-empty" style="padding:10px">当前尚无已建成的积木架构在港舰船。定型蓝图并在船坞建造下水后，百年服役期内可随时进港更换内部装修用途！</div>
          ` : `
            <div class="v2-col" style="gap:8px">
              <div class="v2-row" style="gap:8px;flex-wrap:wrap">
                <label>选择停泊舰船：</label>
                <select class="v2-select" data-lego-refit-ship-sel style="width:auto;min-width:260px">
                  ${legoShips.map((sh) => `
                    <option value="${esc(sh.id)}" ${sh.id === state.refitShipId ? 'selected' : ''}>
                      ${esc(sh.name)} (${esc(sh.block_eval?.dynamic_class_name || sh.hull_class)} · 承载 ${fmtPop(sh.block_eval?.population_capacity_persons)})
                    </option>
                  `).join('')}
                </select>
              </div>
              ${activeRefitShip ? (() => {
                const draft = state.refitDraftMap.get(activeRefitShip.id) || new Map();
                const blks = activeRefitShip.block_layout?.blocks || [];
                const ir = activeRefitShip.interior_refit || null;
                const presets = Array.isArray(ir?.presets) ? ir.presets : [];
                const pv = state.refitFresh?.() && state.refitPreviewResp && state.refitPreviewResp.ship_id === activeRefitShip.id
                  ? state.refitPreviewResp
                  : null;
                return `
                  ${ir ? `
                    <div style="padding:8px 10px;border-radius:7px;background:rgba(14,116,144,0.18);border:1px solid rgba(56,189,248,0.38);font-size:11.5px">
                      <strong style="color:#bae6fd">🔧 ${esc(ir.refit_mode_label_zh)}</strong>
                      <span class="v2-muted" style="margin-left:6px">${esc(ir.refit_mode_note_zh)}</span>
                    </div>
                  ` : ''}

                  ${presets.length > 0 ? `
                    <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(195px,1fr));gap:7px">
                      ${presets.map((pr) => `
                        <div style="padding:8px 10px;border-radius:7px;background:rgba(15,23,42,0.65);border:1px solid rgba(56,189,248,0.34);display:flex;flex-direction:column;justify-content:space-between;gap:5px">
                          <div>
                            <div class="v2-between" style="gap:4px">
                              <strong style="font-size:12.5px;color:#f6e3b4">${esc(pr.label_zh)}</strong>
                              <span class="v2-pill ${pr.can_afford ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">${fmt(pr.total_price_cr, 0)} Cr</span>
                            </div>
                            <div class="v2-muted" style="font-size:10.5px;margin-top:2px">改 ${num(pr.changed_blocks)}/${num(pr.total_blocks)} 舱 (${fmtBp(pr.refit_ratio_bp)}) ➔ ${esc(pr.after_class_name)}</div>
                            <div class="v2-mono" style="font-size:10.5px;color:#6ee7b7;margin-top:3px">Δ ${esc(pr.delta_summary_zh)}</div>
                          </div>
                          <button
                            type="button"
                            class="v2-btn v2-btn-sm ${pr.can_afford && ir?.can_refit_now ? 'v2-btn-primary' : ''}"
                            ${!pr.can_afford || !ir?.can_refit_now ? 'disabled' : ''}
                            data-lego-refit-preset-ship="${esc(activeRefitShip.id)}"
                            data-lego-refit-preset-json="${esc(JSON.stringify(pr.cell_fitouts || {}))}"
                          >
                            ⚡ 一键按此方案换装 (${fmt(pr.total_price_cr, 0)} Cr)
                          </button>
                        </div>
                      `).join('')}
                    </div>
                  ` : ''}

                  <div class="v2-grid-3">
                    ${blks.map((b) => {
                      const cid = num(b.anchor_cell);
                      const curFo = draft.get(cid) || b.fitout || '';
                      const compat = fitoutCatalog.filter((f) => (f.compatible_shells || []).includes(b.shell));
                      return `
                        <div style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.28);border:1px solid ${draft.has(cid) ? '#38bdf8' : 'var(--v2-border)'};font-size:11.5px">
                          <div class="v2-between" style="margin-bottom:4px">
                            <strong>舱段 #${cid} (${b.span_rows}×${b.span_cols})</strong>
                            <span class="v2-pill">${esc(shellMap.get(b.shell)?.label_zh || b.shell)}</span>
                          </div>
                          <select class="v2-select" data-lego-refit-cell="${cid}" data-lego-refit-ship="${esc(activeRefitShip.id)}">
                            ${compat.map((f) => `<option value="${f.kind}" ${curFo === f.kind ? 'selected' : ''}>${FITOUT_ICON[f.kind] || ''} ${esc(f.label_zh)}</option>`).join('')}
                          </select>
                        </div>
                      `;
                    }).join('')}
                  </div>

                  ${state.refitPreviewLoading ? '<div class="v2-muted" style="font-size:11px">⏳ 正在通过 Rust 实时核价并演算改后属性...</div>' : ''}
                  ${pv && pv.ok ? `
                    <div style="padding:8px 10px;border-radius:7px;background:rgba(15,23,42,0.75);border:1px solid ${pv.valid && pv.can_afford ? 'rgba(52,211,153,0.48)' : 'rgba(248,113,113,0.48)'};font-size:11.5px">
                      <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:4px">
                        <strong style="color:#fde68a">📐 自定义改装预演：【${esc(pv.prev_class_name)}】➔【${esc(pv.next_class_name)}】</strong>
                        <span class="v2-pill ${pv.can_afford ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">总价 ${fmt(pv.total_payer_price_cr, 0)} Cr (料 ${fmt(pv.est_material_cost_cr, 0)} + 工 ${fmt(pv.labor_fee_cr, 0)}${num(pv.onboard_parts_saved_cr) > 0 ? ` · 随舰省 ${fmt(pv.onboard_parts_saved_cr, 0)}` : ''})</span>
                      </div>
                      <div class="v2-row v2-mono" style="gap:10px;flex-wrap:wrap;font-size:11px">
                        <span>火力 ${fmt(pv.firepower_before)}➔<b>${fmt(pv.firepower_after)}</b></span>
                        <span>护甲 ${fmt(pv.armor_before)}➔<b>${fmt(pv.armor_after)}</b></span>
                        <span>货舱 ${fmt(pv.cargo_cap_before)}➔<b>${fmt(pv.cargo_cap_after)}</b></span>
                        <span>陆战 ${fmtPop(pv.marine_cap_before)}➔<b>${fmtPop(pv.marine_cap_after)}</b></span>
                        <span>商街 ${fmt(pv.commercial_income_before_cr)}➔<b>${fmt(pv.commercial_income_after_cr)} Cr/港</b></span>
                      </div>
                      ${Array.isArray(pv.validation_errors) && pv.validation_errors.length > 0 ? `<div class="v2-danger" style="font-size:11px;margin-top:4px">⚠ ${esc(pv.validation_errors.join('；'))}</div>` : ''}
                    </div>
                  ` : ''}

                  <div class="v2-between" style="margin-top:4px;flex-wrap:wrap;gap:6px">
                    <span class="v2-muted" style="font-size:11.5px">已选改 ${draft.size} 处舱段装修（保留原有毛坯承力骨架，按实时物价 JIT 采购内装修物料）</span>
                    <button type="button" class="v2-btn v2-btn-good" ${draft.size === 0 || (pv && (!pv.valid || !pv.can_afford)) ? 'disabled' : ''} data-lego-exec-refit="${esc(activeRefitShip.id)}">
                      ⚡ 立即执行港口快速重装修 (${draft.size} 舱段${pv?.ok ? ` · ${fmt(pv.total_payer_price_cr, 0)} Cr` : ''})
                    </button>
                  </div>
                `;
              })() : ''}
            </div>
          `}
        </div>
      </details>
    `;
  }

  function handleInput(ev) {
    if (state.viewKind === 'multideck' && multiDeck.handleInput(ev)) return true;
    const t = ev.target;
    if (t.dataset.legoName !== undefined) {
      state.name = t.value;
      return true;
    }
    return false;
  }

  function handleChange(ev) {
    if (state.viewKind === 'multideck' && multiDeck.handleChange(ev)) return true;
    const t = ev.target;
    if (t.dataset.legoKeelMat !== undefined) {
      if (state.layout) {
        state.layout.keel_material = t.value;
        fetchLayoutPreview({ force: true });
      }
      return true;
    }
    if (t.dataset.legoProc !== undefined) {
      if (state.layout) {
        state.layout.process_id = t.value;
        fetchLayoutPreview({ force: true });
      }
      return true;
    }
    if (t.dataset.legoCellFitoutSel !== undefined) {
      const cid = Number(t.dataset.legoCellFitoutSel);
      const hit = findBlockCoveringCell(state.layout, cid);
      if (hit) {
        hit.blk.fitout = t.value;
        fetchLayoutPreview({ force: true });
      }
      return true;
    }
    if (t.dataset.legoRefitShipSel !== undefined) {
      state.refitShipId = t.value;
      state.refitPreviewResp = null;
      requestRender?.();
      return true;
    }
    if (t.dataset.legoRefitCell !== undefined) {
      const sid = t.dataset.legoRefitShip;
      const cid = Number(t.dataset.legoRefitCell);
      let m = state.refitDraftMap.get(sid);
      if (!m) {
        m = new Map();
        state.refitDraftMap.set(sid, m);
      }
      m.set(cid, t.value);
      fetchLegoRefitPreview(sid, m);
      return true;
    }
    return false;
  }

  function handlePointerDown(ev) {
    if (ev.button !== undefined && ev.button !== 0) return false;
    const cellNode = ev.target?.closest?.('[data-lego-cell]');
    if (!cellNode || !state.layout) return false;
    if (state.brushStrokeActive) return true;
    const cid = Number(cellNode.dataset.legoCell);
    state.brushStrokeActive = true;
    state.strokePaintedCells = new Set([cid]);
    state.suppressNextClick = true;
    const changed = paintCellInState(cid);
    state.strokeDirty = changed;
    requestRender?.();
    if (changed) {
      scheduleDebouncedPreview(240);
    }
    return true;
  }

  function handlePointerOver(ev) {
    if (!state.brushStrokeActive || !state.layout) return false;
    let cellNode = ev.target?.closest?.('[data-lego-cell]') || null;
    if (!cellNode && typeof ev.clientX === 'number' && typeof ev.clientY === 'number') {
      cellNode = document.elementFromPoint(ev.clientX, ev.clientY)?.closest?.('[data-lego-cell]') || null;
    }
    if (!cellNode) return false;
    const cid = Number(cellNode.dataset.legoCell);
    if (state.strokePaintedCells.has(cid)) return true;
    state.strokePaintedCells.add(cid);
    const changed = paintCellInState(cid);
    if (changed) {
      state.strokeDirty = true;
      scheduleDebouncedPreview(240);
    }
    requestRender?.();
    return true;
  }

  function resolveDomAnchorForCell(cellId) {
    if (!state.layout) return cellId;
    const hit = findBlockCoveringCell(state.layout, cellId);
    return hit ? num(hit.blk.anchor_cell) : cellId;
  }

  function focusCellInContainer(containerEl, targetCellId) {
    if (!containerEl) return;
    const anchor = resolveDomAnchorForCell(targetCellId);
    requestAnimationFrame(() => {
      const node = containerEl.querySelector(`[data-lego-cell="${anchor}"]`);
      node?.focus?.({ preventScroll: true });
    });
  }

  function computeArrowNeighborCell(cid, key) {
    const chassis = state.layout?.chassis || state.chassis || 'capital';
    const rows = chassisRowCount(chassis);
    const hasDeep = chassis === 'titan';
    const midRow = Math.floor(rows / 2);

    if (hasDeep && cid === 15) {
      if (key === 'ArrowLeft') return midRow * 3 + 2;
      if (key === 'ArrowUp') return Math.max(0, midRow - 1) * 3 + 2;
      if (key === 'ArrowDown') return Math.min(rows - 1, midRow + 1) * 3 + 2;
      return 15;
    }

    const hit = findBlockCoveringCell(state.layout, cid);
    const anchor = hit ? num(hit.blk.anchor_cell) : cid;
    const sr = hit ? Math.max(1, num(hit.blk.span_rows, 1)) : 1;
    const sc = hit ? Math.max(1, num(hit.blk.span_cols, 1)) : 1;
    const r = Math.floor(anchor / 3);
    const c = anchor % 3;

    if (key === 'ArrowLeft') {
      return c > 0 ? r * 3 + (c - 1) : anchor;
    }
    if (key === 'ArrowRight') {
      const nextCol = c + sc;
      if (nextCol < 3) return r * 3 + nextCol;
      if (hasDeep) return 15;
      return anchor;
    }
    if (key === 'ArrowUp') {
      return r > 0 ? (r - 1) * 3 + c : anchor;
    }
    if (key === 'ArrowDown') {
      const nextRow = r + sr;
      return nextRow < rows ? nextRow * 3 + c : anchor;
    }
    return anchor;
  }

  function handleKeyDown(ev, containerEl) {
    const cellNode = ev.target?.closest?.('[data-lego-cell]');
    if (!cellNode || !state.layout) return false;
    const cid = Number(cellNode.dataset.legoCell);

    if (ev.key === 'Enter' || ev.key === ' ') {
      ev.preventDefault();
      const changed = paintCellInState(cid);
      requestRender?.();
      focusCellInContainer(containerEl, state.selectedCellId);
      if (changed) scheduleDebouncedPreview(45);
      return true;
    }

    if (ev.key === 'ArrowUp' || ev.key === 'ArrowDown' || ev.key === 'ArrowLeft' || ev.key === 'ArrowRight') {
      ev.preventDefault();
      const rawNext = computeArrowNeighborCell(cid, ev.key);
      const nextAnchor = resolveDomAnchorForCell(rawNext);
      state.selectedCellId = nextAnchor;
      requestRender?.();
      focusCellInContainer(containerEl, nextAnchor);
      return true;
    }
    return false;
  }

  function handleClick(ev) {
    const modeBtn = ev.target.closest('[data-lego-set-mode]');
    if (modeBtn) {
      const target = modeBtn.dataset.legoSetMode;
      if (target === 'multideck') {
        state.mode = 'lego';
        state.viewKind = 'multideck';
      } else if (target === 'lego') {
        state.mode = 'lego';
        state.viewKind = 'lego2d';
      } else {
        state.mode = target;
      }
      requestRender?.();
      return true;
    }
    if (state.mode === 'lego' && state.viewKind === 'multideck' && multiDeck.handleClick(ev)) {
      return true;
    }
    const chBtn = ev.target.closest('[data-lego-chassis]');
    if (chBtn) {
      state.chassis = chBtn.dataset.legoChassis;
      state.selectedCellId = 0;
      if (state.chassis === 'small' && state.brushSpan === '2x2') state.brushSpan = '1x1';
      const defaultPreset = state.chassis === 'titan' ? 'space_city_titan' : 'armed_merchantman';
      fetchLayoutPreview({ preset: defaultPreset, force: true });
      return true;
    }
    const preBtn = ev.target.closest('[data-lego-preset]');
    if (preBtn) {
      fetchLayoutPreview({ preset: preBtn.dataset.legoPreset, force: true });
      return true;
    }
    const girBtn = ev.target.closest('[data-lego-toggle-girders]');
    if (girBtn) {
      if (state.layout) {
        state.layout.reinforce_steel_girders = !state.layout.reinforce_steel_girders;
        fetchLayoutPreview({ force: true });
      }
      return true;
    }
    const layBtn = ev.target.closest('[data-lego-layer]');
    if (layBtn) {
      state.activeLayer = layBtn.dataset.legoLayer;
      requestRender?.();
      return true;
    }
    const spBtn = ev.target.closest('[data-lego-span]');
    if (spBtn) {
      state.brushSpan = spBtn.dataset.legoSpan;
      requestRender?.();
      return true;
    }
    const shBtn = ev.target.closest('[data-lego-brush-shell]');
    if (shBtn) {
      state.brushShell = shBtn.dataset.legoBrushShell;
      requestRender?.();
      return true;
    }
    const foBtn = ev.target.closest('[data-lego-brush-fitout]');
    if (foBtn) {
      state.brushFitout = foBtn.dataset.legoBrushFitout;
      applyBrushToCell(state.selectedCellId);
      return true;
    }
    const fixBtn = ev.target.closest('[data-lego-apply-fix]');
    if (fixBtn) {
      const idx = Number(fixBtn.dataset.legoApplyFix);
      fetchLayoutPreview({ applyFixIndex: idx, force: true });
      return true;
    }
    const simCard = ev.target.closest('[data-lego-sim-card]');
    if (simCard) {
      state.activeScenarioId = simCard.dataset.legoSimCard;
      requestRender?.();
      return true;
    }
    const savePitchBtn = ev.target.closest('[data-lego-save-and-pitch]');
    if (savePitchBtn) {
      if (savePitchBtn.disabled || !state.layout) return true;
      const form = savePitchBtn.closest('[data-form-lego-blueprint]');
      const nameInp = form?.querySelector('[data-lego-name]');
      if (nameInp && nameInp.value.trim()) {
        state.name = nameInp.value.trim();
      }
      const cleanName = String(state.name || '').trim() || '积木定制巨轮';
      if (!state.previewFresh?.() || state.previewLoading || state.previewDebounceTimer) return true;
      const evData = state.previewResp?.evaluation;
      const askPrice = Math.max(
        100,
        Math.round(
          num(
            evData?.customer_quotes?.navy_quote?.willingness_to_pay ??
              evData?.synthesized_specs?.estimated_cost,
            1500,
          ),
        ),
      );
      if (typeof onSaveAndPitch === 'function') {
        onSaveAndPitch({
          name: cleanName,
          layout: state.layout,
          askPrototypePrice: askPrice,
        });
      } else {
        sendCmd?.({
          type: 'design_macro_block_blueprint',
          name: cleanName,
          layout: state.layout,
          blueprint_id: null,
        });
      }
      return true;
    }
    const refitPresetBtn = ev.target.closest('[data-lego-refit-preset-ship]');
    if (refitPresetBtn) {
      const sid = refitPresetBtn.dataset.legoRefitPresetShip;
      try {
        const cell_fitouts = JSON.parse(refitPresetBtn.dataset.legoRefitPresetJson || '{}');
        if (sid && Object.keys(cell_fitouts).length > 0) {
          sendCmd?.({
            type: 'refit_ship_interior_fit_out',
            ship_id: sid,
            cell_fitouts,
          });
          state.refitDraftMap.delete(sid);
          state.refitPreviewResp = null;
          requestRender?.();
        }
      } catch {}
      return true;
    }
    const refitBtn = ev.target.closest('[data-lego-exec-refit]');
    if (refitBtn) {
      const sid = refitBtn.dataset.legoExecRefit;
      const draft = state.refitDraftMap.get(sid);
      if (draft && draft.size > 0) {
        const cell_fitouts = {};
        for (const [cid, fo] of draft.entries()) {
          cell_fitouts[String(cid)] = fo;
        }
        sendCmd?.({
          type: 'refit_ship_interior_fit_out',
          ship_id: sid,
          cell_fitouts,
        });
        state.refitDraftMap.delete(sid);
        state.refitPreviewResp = null;
        requestRender?.();
      }
      return true;
    }
    const cellNode = ev.target.closest('[data-lego-cell]');
    if (cellNode) {
      if (state.suppressNextClick) {
        state.suppressNextClick = false;
        return true;
      }
      const cid = Number(cellNode.dataset.legoCell);
      applyBrushToCell(cid);
      return true;
    }
    return false;
  }

  function handleDragStart(ev) {
    const cellNode = ev.target.closest('[data-lego-cell]');
    if (!cellNode) return false;
    state.dragSourceCell = Number(cellNode.dataset.legoCell);
    return true;
  }

  function handleDrop(ev) {
    const cellNode = ev.target.closest('[data-lego-cell]');
    if (!cellNode || state.dragSourceCell === null || !state.layout) return false;
    ev.preventDefault();
    const targetCell = Number(cellNode.dataset.legoCell);
    const srcCell = state.dragSourceCell;
    state.dragSourceCell = null;
    if (srcCell === targetCell) return true;

    const next = JSON.parse(JSON.stringify(state.layout));
    const srcHit = findBlockCoveringCell(next, srcCell);
    const dstHit = findBlockCoveringCell(next, targetCell);
    if (srcHit && srcHit.blk.span_rows === 1 && srcHit.blk.span_cols === 1) {
      if (dstHit && dstHit.blk.span_rows === 1 && dstHit.blk.span_cols === 1) {
        const tmp = srcHit.blk.anchor_cell;
        srcHit.blk.anchor_cell = dstHit.blk.anchor_cell;
        dstHit.blk.anchor_cell = tmp;
        state.layout = next;
        state.selectedCellId = targetCell;
        fetchLayoutPreview({ force: true });
      } else if (!dstHit) {
        srcHit.blk.anchor_cell = targetCell;
        state.layout = next;
        state.selectedCellId = targetCell;
        fetchLayoutPreview({ force: true });
      }
    }
    return true;
  }

  function handleSubmit(ev) {
    if (state.mode === 'lego' && state.viewKind === 'multideck' && multiDeck.handleSubmit(ev)) {
      return true;
    }
    const form = ev.target;
    if (!form.matches?.('[data-form-lego-blueprint]')) return false;
    ev.preventDefault();
    const fd = new FormData(form);
    state.name = String(fd.get('lego_name') || state.name).trim() || '积木定制巨轮';
    if (state.layout && state.previewFresh?.() && !state.previewLoading && !state.previewDebounceTimer) {
      sendCmd?.({
        type: 'design_macro_block_blueprint',
        name: state.name,
        layout: state.layout,
        blueprint_id: null,
      });
    }
    return true;
  }

  return {
    getMode: () => state.mode,
    renderModeToggleBar,
    renderLegoDesignerHtml,
    ensurePreview: () => {
      if (state.mode === 'lego' && state.viewKind !== 'multideck' && !state.previewResp && !state.previewLoading && !state.previewError) {
        fetchLayoutPreview(state.layout ? {} : { preset: 'armed_merchantman' });
      }
    },
    handleInput,
    handleChange,
    handlePointerDown,
    handlePointerOver,
    handleKeyDown,
    handleClick,
    handleDragStart,
    handleDrop,
    handleSubmit,
    destroy() {
      if (state.previewDebounceTimer) {
        clearTimeout(state.previewDebounceTimer);
        state.previewDebounceTimer = 0;
      }
      if (typeof window !== 'undefined') {
        window.removeEventListener('pointerup', onWindowPointerUp);
        window.removeEventListener('mouseup', onWindowPointerUp);
        window.removeEventListener('pointercancel', onWindowPointerUp);
        window.removeEventListener('blur', onWindowPointerUp);
      }
    },
    resLabel,
    MATERIAL_META,
  };
}
