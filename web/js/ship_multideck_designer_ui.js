/**
 * StarCompany · Immersive Visual-First Multi-Deck 3D Ship Blueprint Designer UI
 * -----------------------------------------------------------------------------
 * Strict Invariants (`06_final_design.md` & `AGENTS.md`):
 *   - 80% visual blueprint & module illustrations / 20% essential HUD gauges / folded detailed math.
 *   - ZERO gameplay, physics, gravity, armor, or coordinate math in JS — 100% driven by Rust
 *     `POST /api/v2/ship_deck.preview` and committed via `SeatCommand::DesignMultiDeckBlueprint`.
 *   - Mirror symmetry brush ON by default + 1-click "Coat Active Deck Skin" for zero click fatigue.
 *   - Pure original StarCompany terminology; zero HTML comments inside template literals.
 */

import {
  describeCompartmentVisual,
  faceKey,
  indexFaceMap,
  renderDeckElevatorHtml,
  renderMultiDeckBlueprintSvg,
} from './ship_deck_svg.js';

const DECK_CHASSIS_BTNS = [
  { id: 'small', icon: '🚤', label: '小型 1层', sub: '6格 · 22外露面' },
  { id: 'medium', icon: '🚢', label: '中型 2层', sub: '18格 · 42外露面' },
  { id: 'capital', icon: '🛡', label: '大型 3层', sub: '36格 · 2封闭深核' },
  { id: 'titan', icon: '🌌', label: '泰坦 4层', sub: '60格 · 6封闭深核' },
];

const DECK_ROLE_PRESETS = [
  { id: 'dreadnought', icon: '🛡', label: '决战主力' },
  { id: 'anti_swarm_thermal', icon: '🔥', label: '抗虫热能' },
  { id: 'assault_carrier', icon: '⚔', label: '跳帮母舰' },
  { id: 'armed_merchantman', icon: '📦', label: '武装巨商' },
  { id: 'armed_star_liner', icon: '🏙', label: '星际客轮' },
  { id: 'industrial_ark', icon: '🏭', label: '工业母舰' },
  { id: 'space_city_titan', icon: '🌌', label: '移动都会' },
];

const KEEL_OPTS = [
  { id: 'standard_steel', label: '标准高强舰钢 (1.00×)' },
  { id: 'carbon_nano_keel', label: '碳纳米龙骨 (1.52×)' },
  { id: 'inertial_gravity_mesh', label: '惯性引力网 (1.98×)' },
];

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

function fmtCr(milli) {
  const cr = num(milli) / 1000;
  if (Math.abs(cr) >= 1_000_000) return `${(cr / 1_000_000).toFixed(2)}M`;
  if (Math.abs(cr) >= 10_000) return `${(cr / 1_000).toFixed(1)}k`;
  return Math.round(cr).toLocaleString('zh-CN');
}

function fmtPop(p) {
  const n = Math.round(num(p));
  if (n >= 10_000) return `${(n / 10_000).toFixed(1)}万`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function mirrorDir(dir) {
  if (dir === 'port') return 'starboard';
  if (dir === 'starboard') return 'port';
  return dir;
}

function setFaceMapValue(entries, cellId, dir, val) {
  const arr = Array.isArray(entries) ? entries.slice() : [];
  const next = arr.filter(
    (pair) => !(Array.isArray(pair) && num(pair[0]?.cell) === num(cellId) && pair[0]?.dir === dir),
  );
  if (val !== null && val !== undefined && val !== 'bare_reinforced_hull') {
    next.push([{ cell: Number(cellId), dir }, val]);
  }
  return next;
}

function buildCompartmentFromPaletteId(id) {
  switch (id) {
    case 'engine_room':
      return { kind: 'engine_room', is_auxiliary_backup: false };
    case 'aux_engine_room':
      return { kind: 'engine_room', is_auxiliary_backup: true };
    case 'energy_pool':
      return { kind: 'energy_pool' };
    case 'thermal_chamber':
      return { kind: 'thermal_chamber' };
    case 'ordnance_magazine':
      return { kind: 'ordnance_magazine' };
    case 'citadel_bridge':
      return { kind: 'citadel_bridge' };
    case 'service_trunk':
      return { kind: 'service_trunk' };
    case 'civilian_habitat_city':
    case 'heavy_marine_barracks':
    case 'fire_control_supercomputer':
    case 'field_hospital_bio_lab':
      return {
        kind: 'space_bay',
        shell: 'honeycomb_cell_deck',
        fitout: id,
        spin_grav_ring: id === 'civilian_habitat_city' || id === 'field_hospital_bio_lab',
      };
    default:
      return {
        kind: 'space_bay',
        shell: 'open_mega_bay',
        fitout: id,
        spin_grav_ring: false,
      };
  }
}

export function createMultiDeckDesigner({ sendCmd, getRoomAuth, requestRender, onSaveAndPitch }) {
  const st = {
    name: '天枢三甲板主力舰 Mk-I',
    chassis: 'capital',
    activeDeckZ: 0,
    activeDomain: 'internal', // 'surface' | 'external' | 'internal'
    activeFacePlane: 'dorsal', // 'dorsal' | 'ventral' (for 1-deck Small)
    activeFilter: 'assemble', // 'assemble' | 'gravity' | 'power' | 'damage'
    mirrorSymmetry: true,
    brushSurface: 'composite_kinetic_armor',
    brushExternal: 'heavy_rail_turret',
    brushInternal: 'energy_pool',
    selectedCellId: 4,
    selectedFaceKey: null,
    noticeText: '',
    layout: null,
    resp: null,
    loading: false,
    seq: 0,
  };

  async function fetchPreview({ preset = null, applyRepairIndex = null } = {}) {
    const seq = ++st.seq;
    st.loading = true;
    try {
      const auth = getRoomAuth();
      const body = { chassis: st.chassis, room_id: auth.roomId, token: auth.token };
      if (preset) {
        body.preset = preset;
      } else if (st.layout) {
        body.deck_layout = st.layout;
      } else {
        body.preset = 'dreadnought';
      }
      if (applyRepairIndex !== null && applyRepairIndex !== undefined) {
        body.apply_repair_index = Number(applyRepairIndex);
      }
      const res = await auth.request('/api/v2/ship_deck.preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        cache: 'no-store',
        body: JSON.stringify(body),
      });
      const data = await res.json();
      if (seq !== st.seq) return;
      if (!data?.ok) throw Error(data?.error_zh || '当前设计未通过验算');
      if (data.ok) {
        st.resp = data;
        st.isCurrent = res.fresh;
        st.layout = data.layout;
        const decks = data.geometry?.decks || [];
        if (!decks.some((d) => num(d.z) === num(st.activeDeckZ))) {
          st.activeDeckZ = decks.find((d) => d.is_core_deck)?.z ?? decks[0]?.z ?? 0;
        }
      }
    } catch (err) {
      if (seq !== st.seq) return;
      st.noticeText = `蓝图预览失败: ${err?.message || err}`;
    } finally {
      if (seq === st.seq) {
        st.loading = false;
        requestRender?.();
      }
    }
  }

  function applySurfaceOrExternalAt(cellId, dir) {
    if (!st.layout || !st.resp?.geometry) return false;
    const cdef = (st.resp.geometry.cells || []).find((c) => num(c.cell_id) === num(cellId));
    if (!cdef) return false;
    if (cdef.is_enclosed_core || !(cdef.exposed_dirs || []).includes(dir)) {
      st.noticeText = `🔒 ${cdef.label_zh} 的该方向不面向真空（中夹全封闭核心格禁止安装表面/外挂）`;
      requestRender?.();
      return true;
    }
    const next = structuredClone(st.layout);
    const targets = [{ cell: num(cellId), dir }];
    if (st.mirrorSymmetry && cdef.mirror_cell_id !== undefined) {
      const mc = num(cdef.mirror_cell_id);
      const md = mirrorDir(dir);
      const mdef = (st.resp.geometry.cells || []).find((c) => num(c.cell_id) === mc);
      if (
        mdef &&
        !mdef.is_enclosed_core &&
        (mdef.exposed_dirs || []).includes(md) &&
        !(mc === num(cellId) && md === dir)
      ) {
        targets.push({ cell: mc, dir: md });
      }
    }

    if (st.activeDomain === 'surface') {
      for (const tg of targets) {
        next.surface_mounts = setFaceMapValue(next.surface_mounts, tg.cell, tg.dir, st.brushSurface);
      }
    } else if (st.activeDomain === 'external') {
      const val = st.brushExternal === '__erase__' ? null : st.brushExternal;
      for (const tg of targets) {
        next.external_mounts = setFaceMapValue(next.external_mounts, tg.cell, tg.dir, val);
      }
    }

    st.layout = next;
    st.selectedCellId = num(cellId);
    st.selectedFaceKey = faceKey(cellId, dir);
    st.noticeText = '';
    requestRender?.();
    fetchPreview();
    return true;
  }

  function applyInternalAt(cellId) {
    if (!st.layout || !st.resp?.geometry) return false;
    const cdef = (st.resp.geometry.cells || []).find((c) => num(c.cell_id) === num(cellId));
    if (!cdef) return false;
    const next = structuredClone(st.layout);
    const comp = buildCompartmentFromPaletteId(st.brushInternal);

    const targets = [num(cellId)];
    if (st.mirrorSymmetry && num(cdef.mirror_cell_id) !== num(cellId)) {
      targets.push(num(cdef.mirror_cell_id));
    }
    for (const tid of targets) {
      const hit = (next.blocks || []).find((b) => num(b.anchor_cell) === tid);
      if (hit) {
        hit.compartment = structuredClone(comp);
      } else {
        next.blocks.push({
          block_id: next.blocks.length,
          anchor_cell: tid,
          span_rows: 1,
          span_cols: 1,
          compartment: structuredClone(comp),
        });
      }
    }

    st.layout = next;
    st.selectedCellId = num(cellId);
    st.noticeText = '';
    requestRender?.();
    fetchPreview();
    return true;
  }

  function coatActiveDeckSurface() {
    if (!st.layout || !st.resp?.geometry) return;
    const next = structuredClone(st.layout);
    const deckCells = (st.resp.geometry.cells || []).filter(
      (c) => num(c.z) === num(st.activeDeckZ) && !c.is_enclosed_core,
    );
    for (const cdef of deckCells) {
      for (const dir of cdef.exposed_dirs || []) {
        next.surface_mounts = setFaceMapValue(next.surface_mounts, cdef.cell_id, dir, st.brushSurface);
      }
    }
    st.layout = next;
    st.noticeText = `已一键包覆当前甲板全部外露面片（跳过封闭核心格）`;
    requestRender?.();
    fetchPreview();
  }

  function renderHtml() {
    if (st.resp && !st.loading && !st.isCurrent()) {
      st.resp = null;
      st.noticeText = '';
    }
    if (!st.resp && !st.loading && !st.noticeText) {
      fetchPreview(st.layout ? {} : { preset: 'dreadnought' });
    }
    const geo = st.resp?.geometry || null;
    const layout = st.layout || st.resp?.layout || null;
    const ev = st.resp?.evaluation || null;
    const repairs = Array.isArray(st.resp?.repairs) ? st.resp.repairs : [];
    const catalog = Array.isArray(st.resp?.catalog) ? st.resp.catalog : [];
    const deckDef = (geo?.decks || []).find((d) => num(d.z) === num(st.activeDeckZ)) || geo?.decks?.[0];

    const surfaceItems = catalog.filter((c) => c.domain === 'surface');
    const externalItems = catalog.filter((c) => c.domain === 'external');
    const fixedItems = catalog.filter((c) => c.domain === 'fixed_core');
    const fitoutItems = catalog.filter((c) => c.domain === 'space_bay_fitout');

    const selBlk = (layout?.blocks || []).find((b) => num(b.anchor_cell) === num(st.selectedCellId));
    const selIsHoney = selBlk?.compartment?.kind === 'space_bay' && selBlk?.compartment?.shell === 'honeycomb_cell_deck';
    const selPhys = (ev?.cell_physics || []).find((p) => num(p.cell_id) === num(st.selectedCellId));

    const valid = Boolean(ev?.valid);
    const powOk = num(ev?.network_eval?.power_margin_milli) >= 0;
    const coolOk = num(ev?.network_eval?.heat_margin_milli) >= 0;
    const keelOk = num(ev?.max_section_util_bp) <= 10000;

    return `
      <div class="v2-card" style="padding:10px 12px;border-color:rgba(56,189,248,0.42)" data-morph-key="multideck-designer-root">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
          <div class="v2-row" style="gap:5px;flex-wrap:wrap">
            ${DECK_CHASSIS_BTNS.map((ch) => `
              <button type="button" class="v2-btn v2-btn-sm ${st.chassis === ch.id ? 'v2-btn-primary' : ''}"
                style="padding:4px 9px" data-md-chassis="${ch.id}" title="${esc(ch.sub)}">
                ${ch.icon} <b>${esc(ch.label)}</b>
              </button>
            `).join('')}
            <span style="width:1px;height:20px;background:rgba(148,163,184,0.28);margin:0 2px"></span>
            ${DECK_ROLE_PRESETS.map((p) => `
              <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost"
                style="padding:3px 7px;font-size:11px" data-md-preset="${p.id}" title="一键套用「${esc(p.label)}」全层多甲板方案">
                ${p.icon} ${esc(p.label)}
              </button>
            `).join('')}
          </div>

          <div class="v2-row v2-mono" style="gap:5px;flex-wrap:wrap;font-size:11px">
            <span class="v2-pill ${powOk ? 'v2-pill-good' : 'v2-pill-warn'}" title="全舰供能可用率">⚡ 电 ${Math.round(num(ev?.network_eval?.power_available_bp, 10000) / 100)}%</span>
            <span class="v2-pill ${coolOk ? 'v2-pill-good' : 'v2-pill-warn'}" title="散热排热可用率">❄ 热 ${Math.round(num(ev?.network_eval?.cooling_available_bp, 10000) / 100)}%</span>
            <span class="v2-pill ${keelOk ? 'v2-pill-good' : 'v2-pill-danger'}" title="三维截面峰值应力">🧱 龙骨 ${(num(ev?.max_section_util_bp, 0) / 100).toFixed(0)}%</span>
            <span class="v2-pill v2-pill-cyan" title="参考造价与自动定位">💰 ${fmtCr(ev?.estimated_cost_milli)} Cr · ${esc(ev?.dynamic_class_name || '验算中')}</span>
          </div>
        </div>

        <div style="display:grid;grid-template-columns:246px minmax(340px,1fr) 232px;gap:10px;align-items:start">
          <!-- Left Visual Palette (3 Domains, Image Cards, Minimal Text) -->
          <div class="v2-col" style="gap:7px;padding:8px;border-radius:10px;background:rgba(9,14,26,0.78);border:1px solid rgba(56,189,248,0.22)">
            <div class="v2-seg" style="width:100%;display:grid;grid-template-columns:repeat(3,1fr)">
              <button type="button" class="${st.activeDomain === 'surface' ? 'is-active' : ''}" style="padding:5px 4px;font-size:11.5px" data-md-domain="surface">🛡 表面</button>
              <button type="button" class="${st.activeDomain === 'external' ? 'is-active' : ''}" style="padding:5px 4px;font-size:11.5px" data-md-domain="external">🎯 外挂</button>
              <button type="button" class="${st.activeDomain === 'internal' ? 'is-active' : ''}" style="padding:5px 4px;font-size:11.5px" data-md-domain="internal">🏗 内舱</button>
            </div>

            <div class="v2-row" style="gap:5px">
              <button type="button" class="v2-btn v2-btn-sm ${st.mirrorSymmetry ? 'v2-btn-good' : 'v2-btn-ghost'}" style="flex:1;padding:4px 6px;font-size:11px" data-md-toggle-mirror="1">
                ⇄ 镜像:${st.mirrorSymmetry ? '开' : '关'}
              </button>
              ${st.activeDomain === 'surface' ? `
                <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" style="flex:1;padding:4px 6px;font-size:11px" data-md-coat-deck="1" title="一键用当前表面模块包覆本层全部外露面">
                  🖌 包覆本层
                </button>
              ` : st.activeDomain === 'external' ? `
                <button type="button" class="v2-btn v2-btn-sm ${st.brushExternal === '__erase__' ? 'v2-btn-amber' : 'v2-btn-ghost'}" style="flex:1;padding:4px 6px;font-size:11px" data-md-brush-ext="__erase__">
                  🧹 拆外挂
                </button>
              ` : `
                <button type="button" class="v2-btn v2-btn-sm ${selIsHoney && selBlk?.compartment?.spin_grav_ring ? 'v2-btn-good' : 'v2-btn-ghost'}" style="flex:1;padding:4px 6px;font-size:11px" ${!selIsHoney ? 'disabled' : ''} data-md-toggle-spin="1" title="在选中的蜂窝格舱开关离心重力环（稳态 0.9g）">
                  🌀 离心环
                </button>
              `}
            </div>

            ${st.activeDomain === 'surface' ? `
              <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:6px">
                ${surfaceItems.map((it) => {
                  const act = st.brushSurface === it.id;
                  return `
                    <button type="button" class="v2-btn ${act ? 'v2-btn-primary' : ''}"
                      style="flex-direction:column;align-items:center;padding:8px 5px;gap:4px;border-color:${act ? '#38bdf8' : 'rgba(148,163,184,0.24)'}"
                      data-md-brush-surf="${esc(it.id)}" title="${esc(it.summary_zh)}">
                      <span style="width:44px;height:14px;border-radius:4px;background:${esc(it.color_hex)};border:1px solid rgba(255,255,255,0.35);display:block"></span>
                      <strong style="font-size:11.5px">${esc(it.short_zh)}</strong>
                    </button>
                  `;
                }).join('')}
              </div>
              <div class="v2-muted" style="font-size:10.5px;line-height:1.35">
                点外圈 <b>18px 边带</b> 贴侧舷甲；点顶/底层<b>格中央</b>贴背/腹甲；中夹封闭核 🔒 不可贴。
              </div>
            ` : st.activeDomain === 'external' ? `
              <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:6px">
                ${externalItems.map((it) => {
                  const act = st.brushExternal === it.id;
                  return `
                    <button type="button" class="v2-btn ${act ? 'v2-btn-primary' : ''}"
                      style="flex-direction:column;align-items:center;padding:5px;gap:3px;border-color:${act ? '#38bdf8' : 'rgba(148,163,184,0.24)'}"
                      data-md-brush-ext="${esc(it.id)}" title="${esc(it.label_zh)} · ${esc(it.summary_zh)}">
                      <img src="${esc(it.icon_asset)}" alt="${esc(it.short_zh)}" decoding="sync"
                        style="width:52px;height:52px;object-fit:cover;border-radius:7px;border:1px solid rgba(56,189,248,0.35)">
                      <strong style="font-size:11px">${esc(it.short_zh)}</strong>
                    </button>
                  `;
                }).join('')}
              </div>
            ` : `
              <div class="v2-muted" style="font-size:10.5px;margin-top:2px">🔩 固定重工程舱（下水不可移）</div>
              <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:5px">
                ${fixedItems.map((it) => {
                  const act = st.brushInternal === it.id;
                  return `
                    <button type="button" class="v2-btn ${act ? 'v2-btn-primary' : ''}"
                      style="flex-direction:column;align-items:center;padding:4px;gap:2px;border-color:${act ? '#fde047' : 'rgba(148,163,184,0.24)'}"
                      data-md-brush-int="${esc(it.id)}" title="${esc(it.label_zh)} · ${esc(it.summary_zh)}">
                      <img src="${esc(it.icon_asset)}" alt="${esc(it.short_zh)}" decoding="sync"
                        style="width:46px;height:46px;object-fit:cover;border-radius:6px">
                      <strong style="font-size:10.5px">${esc(it.short_zh)}</strong>
                    </button>
                  `;
                }).join('')}
              </div>
              <div class="v2-muted" style="font-size:10.5px;margin-top:3px">🛋 空间舱内饰（停港可秒改）</div>
              <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:5px;max-height:215px;overflow-y:auto">
                ${fitoutItems.map((it) => {
                  const act = st.brushInternal === it.id;
                  return `
                    <button type="button" class="v2-btn ${act ? 'v2-btn-primary' : ''}"
                      style="flex-direction:column;align-items:center;padding:4px;gap:2px;border-color:${act ? '#38bdf8' : 'rgba(148,163,184,0.22)'}"
                      data-md-brush-int="${esc(it.id)}" title="${esc(it.label_zh)} · ${esc(it.summary_zh)}">
                      <img src="${esc(it.icon_asset)}" alt="${esc(it.short_zh)}" decoding="sync"
                        style="width:44px;height:44px;object-fit:cover;border-radius:6px">
                      <strong style="font-size:10.5px">${esc(it.short_zh)}</strong>
                    </button>
                  `;
                }).join('')}
              </div>
            `}
          </div>

          <!-- Center Hero: Immersive Orthographic Multi-Deck Blueprint Canvas -->
          <div class="v2-col" style="gap:6px">
            <div class="v2-between" style="flex-wrap:wrap;gap:6px;padding:5px 9px;border-radius:8px;background:rgba(9,14,26,0.72);border:1px solid rgba(56,189,248,0.22);font-size:11.5px">
              <span style="color:#bae6fd">
                ${deckDef?.is_core_deck
                  ? '🔒 <b>中夹核心层</b>：中轴封闭格禁贴甲/外挂，点外圈边带可挂侧舷炮'
                  : deckDef?.has_dorsal_exposure && deckDef?.has_ventral_exposure
                    ? '🛡 <b>单层全外露</b>：可切顶盖/腹板，点外沿 18px 边带挂侧舷'
                    : deckDef?.has_dorsal_exposure
                      ? '🛡 <b>顶甲板</b>：点格中央贴背甲/背炮，点外沿边带挂侧舷'
                      : '🛡 <b>底甲板</b>：点格中央贴腹甲/腹炮，点外沿边带挂侧舷'}
              </span>
              ${deckDef?.has_dorsal_exposure && deckDef?.has_ventral_exposure ? `
                <div class="v2-seg">
                  <button type="button" class="${st.activeFacePlane === 'dorsal' ? 'is-active' : ''}" style="padding:2px 7px;font-size:10.5px" data-md-plane="dorsal">背甲顶盖</button>
                  <button type="button" class="${st.activeFacePlane === 'ventral' ? 'is-active' : ''}" style="padding:2px 7px;font-size:10.5px" data-md-plane="ventral">腹甲底板</button>
                </div>
              ` : ''}
            </div>

            ${renderMultiDeckBlueprintSvg({
              geometry: geo,
              layout,
              evaluation: ev,
              runtime: null,
              activeDeckZ: st.activeDeckZ,
              activeDomain: st.activeDomain,
              activeFacePlane: st.activeFacePlane,
              activeFilter: st.activeFilter,
              selectedCellId: st.selectedCellId,
              selectedFaceKey: st.selectedFaceKey,
              interactive: true,
              idPrefix: 'des',
            })}

            ${st.noticeText ? `<div class="v2-warn" style="font-size:11.5px;padding:4px 8px;border-radius:6px;background:rgba(245,158,11,0.12)">${esc(st.noticeText)}</div>` : ''}
          </div>

          <!-- Right Rail: Elevator Deck Switcher + 4 Filters + Save/Repair Capsule -->
          <div class="v2-col" style="gap:8px">
            <div class="v2-card" style="padding:8px 9px;background:rgba(9,14,26,0.78)">
              ${renderDeckElevatorHtml({
                geometry: geo,
                activeDeckZ: st.activeDeckZ,
                runtime: null,
                roleTag: 'designer',
              })}
            </div>

            <div class="v2-card" style="padding:8px 9px;background:rgba(9,14,26,0.78)">
              <div style="font-size:11px;color:#94a3b8;margin-bottom:5px">👁 蓝图视觉滤镜</div>
              <div style="display:grid;grid-template-columns:repeat(2,1fr);gap:5px">
                ${[
                  ['assemble', '🔧 装配'],
                  ['gravity', '🧲 引力带'],
                  ['power', '⚡ 能热'],
                  ['damage', '💥 装甲'],
                ].map(([fid, flbl]) => `
                  <button type="button" class="v2-btn v2-btn-sm ${st.activeFilter === fid ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    style="padding:4px 6px;font-size:11px" data-md-filter="${fid}">
                    ${flbl}
                  </button>
                `).join('')}
              </div>
              <div class="v2-col" style="gap:5px;margin-top:7px">
                <select class="v2-select" style="font-size:11px;padding:4px 6px" data-md-keel-mat>
                  ${KEEL_OPTS.map((k) => `<option value="${k.id}" ${layout?.keel_material === k.id ? 'selected' : ''}>${esc(k.label)}</option>`).join('')}
                </select>
                <button type="button" class="v2-btn v2-btn-sm ${layout?.reinforce_steel_girders ? 'v2-btn-amber' : 'v2-btn-ghost'}" style="font-size:11px;padding:4px 6px" data-md-toggle-girders="1">
                  ${layout?.reinforce_steel_girders ? '✓ 重型加粗钢梁 (+48%)' : '○ 加粗钢梁'}
                </button>
              </div>
            </div>

            <!-- Compact Auto-Decision & Save Capsule -->
            <div class="v2-card" style="padding:9px 10px;border:1.5px solid ${valid ? 'rgba(52,211,153,0.55)' : 'rgba(248,113,113,0.65)'};background:${valid ? 'rgba(6,78,59,0.22)' : 'rgba(127,29,29,0.22)'}" data-morph-key="md-save-capsule">
              <div class="v2-between" style="margin-bottom:5px">
                <strong style="font-size:12px;color:${valid ? '#6ee7b7' : '#fecaca'}">${valid ? '✓ 物理与三域合格' : '⚠ 红线待修复'}</strong>
                <span class="v2-mono" style="font-size:10.5px;color:#fde68a">深度 ${(num(ev?.core_penetration_depth_x100, 100) / 100).toFixed(1)}层</span>
              </div>

              <div class="v2-grid-2 v2-mono" style="gap:4px;font-size:10.5px;margin-bottom:6px;color:#e2e8f0">
                <div>🛡 护甲 <b>${Math.round(num(ev?.surface_summary?.total_armor_milli) / 1000)}</b></div>
                <div>💠 护盾 <b>${Math.round(num(ev?.surface_summary?.max_shield_pool_milli) / 1000)}</b></div>
                <div>⚔ 火力 <b>${Math.round(num(ev?.surface_summary?.total_firepower_milli) / 1000)}</b></div>
                <div>👥 人口 <b>${fmtPop(num(ev?.habitat_capacity_persons) + num(ev?.marine_capacity_persons))}</b></div>
              </div>

              ${!valid && Array.isArray(ev?.violations) && ev.violations.length > 0 ? `
                <div class="v2-danger" style="font-size:10.5px;line-height:1.35;margin-bottom:6px">
                  • ${esc(ev.violations[0])}
                </div>
                ${repairs.length > 0 ? `
                  <div class="v2-col" style="gap:4px;margin-bottom:6px">
                    ${repairs.map((rp, idx) => `
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" style="font-size:10.5px;padding:4px 6px" data-md-apply-repair="${idx}" title="${esc(rp.summary_zh)}">
                        ${esc(rp.label_zh)} (${fmtCr(rp.estimated_cost_milli)} Cr)
                      </button>
                    `).join('')}
                  </div>
                ` : ''}
              ` : ''}

              <form data-form-md-blueprint class="v2-col" style="gap:5px">
                <input class="v2-input v2-mono" style="padding:4px 7px;font-size:11.5px" data-md-name value="${esc(st.name)}" required>
                <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" style="width:100%" ${!valid ? 'disabled' : ''}>
                  💾 定型保存多甲板蓝图
                </button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" style="width:100%" data-md-save-and-pitch="1" ${!valid ? 'disabled' : ''}>
                  📨 定型并向领主推销
                </button>
              </form>
            </div>
          </div>
        </div>

        <!-- Collapsible Detailed Engineering & Gravity Telemetry Drawer (Folded by default!) -->
        <details class="v2-fold" style="margin-top:8px" data-morph-key="md-details-drawer">
          <summary>
            <strong>📐 展开详细工程与微重力参数表（装甲覆盖 ${num(ev?.surface_summary?.armored_faces_count)}/${num(ev?.surface_summary?.exposed_faces_total)} 面 · 外挂 ${num(ev?.surface_summary?.external_mounts_count)} 组 · 性价比 ${(num(ev?.cost_efficiency_index_bp, 10000) / 10000).toFixed(2)}×）</strong>
            <span class="v2-fold-chevron"></span>
          </summary>
          <div class="v2-fold-body">
            <div class="v2-grid-3 v2-mono" style="gap:8px;font-size:11px">
              <div style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.28)">
                <strong style="color:#7dd3fc">🛡 表面与外挂汇总</strong>
                <div>动/热/导抗性：${Math.round(num(ev?.surface_summary?.kinetic_resist_bp) / 100)}% / ${Math.round(num(ev?.surface_summary?.thermal_resist_bp) / 100)}% / ${Math.round(num(ev?.surface_summary?.missile_resist_bp) / 100)}%</div>
                <div>外挂小艇坞：${num(ev?.surface_summary?.craft_dock_count)} 组 · 外置散热鳍：${num(ev?.surface_summary?.radiator_fin_count)} 组</div>
                <div>表面+外挂造价占比：${(num(ev?.surface_and_external_cost_share_bp) / 100).toFixed(1)}%</div>
              </div>
              <div style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.28)">
                <strong style="color:#fde68a">🧲 选中格 #${num(st.selectedCellId)} 引力与潮汐</strong>
                ${selPhys ? `
                  <div>自引力 / 潮汐：${num(selPhys.self_grav_nm_s2)} / ${num(selPhys.tidal_grad_nm_s2)} nm/s²</div>
                  <div>滑行 / 巡航 / 满推：${(num(selPhys.coast_app_milli_g) / 1000).toFixed(2)}g / ${(num(selPhys.cruise_app_milli_g) / 1000).toFixed(2)}g / ${(num(selPhys.combat_app_milli_g) / 1000).toFixed(2)}g</div>
                  <div>区划：${esc(selPhys.zone_note_zh)}</div>
                ` : '<div class="v2-muted">点击任意舱格查看精确重力与潮汐</div>'}
              </div>
              <div style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.28)">
                <strong style="color:#6ee7b7">⚓ 机动与战略续航</strong>
                <div>巡航推力：${(num(ev?.cruise_accel_milli_g) / 1000).toFixed(2)}g · 单跳 ${num(ev?.hop_days)} 日 · Δv ${Math.round(num(ev?.delta_v_milli) / 1000)}</div>
                <div>推力偏心率：${(num(ev?.thrust_yaw_offset_bp) / 100).toFixed(1)}% · 货舱 ${Math.round(num(ev?.cargo_capacity_milli) / 1000)} · 弹药库 ${Math.round(num(ev?.ordnance_capacity_milli) / 1000)}</div>
                <div>执勤船员：${fmtPop(ev?.watch_crew_nominal)} · 陆战 ${fmtPop(ev?.marine_capacity_persons)}</div>
              </div>
            </div>
            ${Array.isArray(ev?.advisories) && ev.advisories.length > 0 ? `
              <div class="v2-warn" style="font-size:11px;margin-top:7px">
                ${ev.advisories.map((a) => `<div>• ${esc(a)}</div>`).join('')}
              </div>
            ` : ''}
          </div>
        </details>
      </div>
    `;
  }

  function handleClick(ev) {
    const faceNode = ev.target?.closest?.('[data-deck-face-cell]');
    if (faceNode) {
      const cid = Number(faceNode.dataset.deckFaceCell);
      const dir = faceNode.dataset.deckFaceDir;
      if (st.activeDomain === 'internal') {
        st.activeDomain = 'surface';
      }
      return applySurfaceOrExternalAt(cid, dir);
    }
    const cellNode = ev.target?.closest?.('[data-deck-cell]');
    if (cellNode) {
      const cid = Number(cellNode.dataset.deckCell);
      const centerDir = cellNode.dataset.deckCenterDir || null;
      if (st.activeDomain === 'internal') {
        return applyInternalAt(cid);
      }
      if (centerDir) {
        return applySurfaceOrExternalAt(cid, centerDir);
      }
      st.selectedCellId = cid;
      st.noticeText = '🔒 中夹层顶/底被上下甲板封闭，请点击外圈 18px 侧舷边带贴甲或挂炮！';
      requestRender?.();
      return true;
    }

    const btn = ev.target?.closest?.('button');
    if (!btn) return false;
    if (btn.dataset.mdChassis) {
      st.chassis = btn.dataset.mdChassis;
      st.layout = null;
      st.resp = null;
      st.noticeText = '';
      const nmMap = {
        small: '疾风级多域护卫舰 Mk-I',
        medium: '破浪级双甲板巡洋舰 Mk-I',
        capital: '天枢三甲板主力舰 Mk-I',
        titan: '穹顶四甲板泰坦舰城 Mk-I',
      };
      st.name = nmMap[st.chassis] || st.name;
      fetchPreview({ preset: 'dreadnought' });
      return true;
    }
    if (btn.dataset.mdPreset) {
      st.noticeText = '';
      fetchPreview({ preset: btn.dataset.mdPreset });
      return true;
    }
    if (btn.dataset.mdDomain) {
      st.activeDomain = btn.dataset.mdDomain;
      st.noticeText = '';
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdPlane) {
      st.activeFacePlane = btn.dataset.mdPlane;
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdFilter) {
      st.activeFilter = btn.dataset.mdFilter;
      requestRender?.();
      return true;
    }
    if (btn.dataset.deckSelectZ !== undefined && btn.dataset.deckRole === 'designer') {
      st.activeDeckZ = Number(btn.dataset.deckSelectZ);
      st.noticeText = '';
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdToggleMirror) {
      st.mirrorSymmetry = !st.mirrorSymmetry;
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdCoatDeck) {
      coatActiveDeckSurface();
      return true;
    }
    if (btn.dataset.mdBrushSurf) {
      st.brushSurface = btn.dataset.mdBrushSurf;
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdBrushExt) {
      st.brushExternal = btn.dataset.mdBrushExt;
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdBrushInt) {
      st.brushInternal = btn.dataset.mdBrushInt;
      requestRender?.();
      return true;
    }
    if (btn.dataset.mdToggleSpin && st.layout) {
      const next = structuredClone(st.layout);
      const hit = (next.blocks || []).find((b) => num(b.anchor_cell) === num(st.selectedCellId));
      if (hit?.compartment?.kind === 'space_bay' && hit.compartment.shell === 'honeycomb_cell_deck') {
        hit.compartment.spin_grav_ring = !hit.compartment.spin_grav_ring;
        st.layout = next;
        fetchPreview();
      }
      return true;
    }
    if (btn.dataset.mdToggleGirders && st.layout) {
      const next = structuredClone(st.layout);
      next.reinforce_steel_girders = !next.reinforce_steel_girders;
      st.layout = next;
      fetchPreview();
      return true;
    }
    if (btn.dataset.mdApplyRepair !== undefined) {
      fetchPreview({ applyRepairIndex: Number(btn.dataset.mdApplyRepair) });
      return true;
    }
    if (btn.dataset.mdSaveAndPitch) {
      if (!st.loading && st.isCurrent?.() && st.layout && st.resp?.evaluation?.valid) {
        sendCmd?.({
          type: 'design_multi_deck_blueprint',
          name: st.name.trim() || '天枢多甲板主力舰',
          deck_layout: st.layout,
          blueprint_id: null,
        });
        onSaveAndPitch?.({
          name: st.name.trim() || '天枢多甲板主力舰',
          askPrice: Math.max(100, Math.round((num(st.resp.evaluation.estimated_cost_milli) * 1.45) / 1000)),
          alreadySubmitted: true,
        });
      }
      return true;
    }
    return false;
  }

  function handleChange(ev) {
    const t = ev.target;
    if (!t) return false;
    if (t.dataset.mdKeelMat !== undefined && st.layout) {
      const next = structuredClone(st.layout);
      next.keel_material = t.value;
      st.layout = next;
      fetchPreview();
      return true;
    }
    return false;
  }

  function handleInput(ev) {
    const t = ev.target;
    if (t?.dataset?.mdName !== undefined) {
      st.name = t.value;
      return true;
    }
    return false;
  }

  function handleSubmit(ev) {
    const form = ev.target?.closest?.('[data-form-md-blueprint]');
    if (!form) return false;
    ev.preventDefault();
    if (!st.loading && st.isCurrent?.() && st.layout && st.resp?.evaluation?.valid) {
      sendCmd?.({
        type: 'design_multi_deck_blueprint',
        name: st.name.trim() || '天枢多甲板主力舰',
        deck_layout: st.layout,
        blueprint_id: null,
      });
    }
    return true;
  }

  return {
    renderHtml,
    handleClick,
    handleChange,
    handleInput,
    handleSubmit,
  };
}
