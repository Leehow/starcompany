/**
 * StarCompany Phase 3 · Four-Tab Giant-Ship Space-City & Marine Corridor Boarding Cutaway UI
 * ------------------------------------------------------------------------------------------
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, physics, combat, or pricing math in JS. Every cohort figure, 5-region
 *     integrity bar, cell visual classification, frontline progress percentage, ransom quote,
 *     reverse-engineering gate, and lifetime ship chronicle comes verbatim from Rust SeatView.
 *   - Pure declarative HTML rendered through the parent chamber's morphHtml (data-morph-key).
 *   - Strictly in-universe StarCompany setting copy only; zero HTML comments inside templates.
 */

import { renderLordSpaceCityInspectorHtml } from './space_city_ui.js';
import {
  fitoutVisual,
  renderDeckElevatorHtml,
  renderMultiDeckBlueprintSvg,
} from './ship_deck_svg.js';

const initialState = () => ({
  lord: { shipId: '', tab: 'damage', cellId: -1, deckZ: 0, refitDraft: new Map(), refitPreview: null, refitPreviewLoading: false },
  corp: { shipId: '', tab: 'city', cellId: -1, deckZ: 0, refitDraft: new Map(), refitPreview: null, refitPreviewLoading: false },
});
const uiState = initialState();
export function resetCutaways() { Object.assign(uiState, initialState()); }

async function fetchCutawayRefitPreview(role, shipId, draftMap, getRoomAuth, onLocalRerender) {
  const st = uiState[role] || uiState.lord;
  const requestId = st.requestId = (st.requestId || 0) + 1;
  st.refitPreview = null;
  const auth = typeof getRoomAuth === 'function' ? getRoomAuth() : null;
  if (!auth?.roomId || !auth?.token || !shipId || !draftMap || draftMap.size === 0) {
    st.refitPreview = null;
    st.refitPreviewLoading = false;
    onLocalRerender?.();
    return;
  }
  st.refitPreviewLoading = true;
  onLocalRerender?.();
  try {
    const cell_fitouts = {};
    for (const [k, v] of draftMap.entries()) {
      cell_fitouts[String(k)] = v;
    }
    const res = await auth.request('/api/v2/ship_refit.preview', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        room_id: auth.roomId,
        token: auth.token,
        ship_id: shipId,
        cell_fitouts,
        preset_id: null,
      }),
    });
    const data = await res.json();
    if (st.shipId === shipId && st.requestId === requestId) {
      st.refitPreview = data;
      st.refitFresh = res.fresh;
    }
  } catch (err) {
    if (st.shipId === shipId && st.requestId === requestId) {
      st.refitPreview = { ok: false, error_zh: String(err?.message || err) };
    }
  } finally {
    if (st.requestId === requestId) {
      st.refitPreviewLoading = false;
      onLocalRerender?.();
    }
  }
}

function escapeHtml(val) {
  return String(val ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function fmtCr(v, digits = 1) {
  const n = num(v, 0);
  if (Math.abs(n) >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (Math.abs(n) >= 10_000) return `${(n / 1_000).toFixed(1)}k`;
  return n.toFixed(digits);
}

function fmtPersons(v) {
  const n = Math.round(num(v, 0));
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)} 百万`;
  if (n >= 10_000) return `${(n / 10_000).toFixed(2)} 万`;
  return `${n.toLocaleString('en-US')} 人`;
}

function fmtMultFromBp(bp) {
  return `${(num(bp, 10000) / 10000).toFixed(2)}×`;
}

function fmtSignedBp(bp) {
  const n = num(bp, 0);
  const sign = n > 0 ? '+' : '';
  return `${sign}${(n / 100).toFixed(1)}%`;
}

const TAB_DEFS = [
  { id: 'city', icon: '🏙', label: '太空城市与百万人口' },
  { id: 'damage', icon: '🛡', label: '五区部位战损与残躯状态' },
  { id: 'boarding', icon: '⚔', label: '积木走廊红蓝跳帮巷战' },
  { id: 'refit', icon: '🔧', label: '内饰改装（不动毛坯）' },
  { id: 'chronicle', icon: '📜', label: '海试校准与百年终身舰历' },
];

const CELL_VISUAL_STYLE = {
  attacker_seized: {
    bg: 'rgba(185, 28, 28, 0.34)',
    border: '#f87171',
    badge: '🔴 敌占区',
    badgeColor: '#fecaca',
  },
  contested_frontline: {
    bg: 'rgba(217, 119, 6, 0.30)',
    border: '#fbbf24',
    badge: '🟠 走廊激战线',
    badgeColor: '#fde68a',
  },
  objective_core: {
    bg: 'rgba(14, 116, 144, 0.30)',
    border: '#38bdf8',
    badge: '🎯 舰桥/核心要害',
    badgeColor: '#bae6fd',
  },
  defender_strongpoint: {
    bg: 'rgba(6, 95, 70, 0.30)',
    border: '#34d399',
    badge: '🟢 蜂窝/兵营强点',
    badgeColor: '#a7f3d0',
  },
  depressurized_open_bay: {
    bg: 'rgba(126, 34, 206, 0.26)',
    border: '#c084fc',
    badge: '🟣 通高破舱失压',
    badgeColor: '#e9d5ff',
  },
  empty_corridor: {
    bg: 'rgba(30, 41, 59, 0.40)',
    border: 'rgba(148, 163, 184, 0.45)',
    badge: '⚪ 空骨架走廊',
    badgeColor: '#cbd5e1',
  },
  normal_deck: {
    bg: 'rgba(15, 23, 42, 0.62)',
    border: 'rgba(100, 116, 139, 0.45)',
    badge: '🔵 守军控制舱',
    badgeColor: '#93c5fd',
  },
  fog_unknown: {
    bg: 'rgba(7, 12, 26, 0.88)',
    border: 'rgba(100, 116, 139, 0.55)',
    badge: '? 未侦明迷雾',
    badgeColor: '#94a3b8',
  },
  stale_intel: {
    bg: 'rgba(120, 53, 15, 0.28)',
    border: '#f59e0b',
    badge: '⚠ 过期旧情报',
    badgeColor: '#fde68a',
  },
};

const MISSION_PLAN_OPTIONS = [
  { key: 'capture_hull', label: '🏴 夺舰强占', payload: { plan: 'capture_hull' } },
  { key: 'sabotage_sample', label: '🧬 活体采样/圣柜', payload: { plan: 'sabotage_special', target: 'visceral_sample' } },
  { key: 'sabotage_engine', label: '🔥 破袭·断动力', payload: { plan: 'sabotage_special', target: 'engine_room' } },
  { key: 'sabotage_energy', label: '⚡ 破袭·断电网', payload: { plan: 'sabotage_special', target: 'energy_pool' } },
  { key: 'sabotage_magazine', label: '💣 破袭·炸弹药', payload: { plan: 'sabotage_special', target: 'ordnance_magazine' } },
  { key: 'sabotage_bridge', label: '🧭 破袭·瘫舰桥', payload: { plan: 'sabotage_special', target: 'citadel_bridge' } },
  { key: 'destroy_ship', label: '💥 装药毁舰', payload: { plan: 'destroy_ship' } },
  { key: 'delay_pinning', label: '⛓ 牵制锁船', payload: { plan: 'delay_pinning' } },
];

function collectCutawayEntries(view, role) {
  const entries = [];
  const seen = new Set();

  const rawOwnShips = role === 'corp'
    ? [
        ...(Array.isArray(view?.corp?.corp_ships) ? view.corp.corp_ships : []),
        ...(Array.isArray(view?.military?.ships) ? view.military.ships : []),
      ]
    : (Array.isArray(view?.military?.ships) ? view.military.ships : []);

  for (const sh of rawOwnShips) {
    if (!sh || !sh.id || seen.has(sh.id)) continue;
    if (!sh.cutaway_summary && !sh.boarding_campaign && !sh.interior_refit) continue;
    seen.add(sh.id);
    entries.push({
      id: sh.id,
      name: sh.name || sh.id,
      isEnemyBoardedTarget: false,
      ship: sh,
      cutaway: sh.cutaway_summary || null,
      boarding: sh.boarding_campaign || null,
      spaceCity: sh.space_city || null,
      regionalDamage: sh.regional_damage || null,
      maintenance: sh.maintenance || null,
      interiorRefit: sh.interior_refit || null,
      deckRuntime: sh.deck_runtime || null,
      chronicles: Array.isArray(sh.ship_chronicle) ? sh.ship_chronicle : [],
    });
  }

  const activeBoardings = Array.isArray(view?.military?.active_boardings)
    ? view.military.active_boardings
    : [];
  for (const bc of activeBoardings) {
    if (!bc || !bc.target_ship_id || seen.has(bc.target_ship_id)) continue;
    seen.add(bc.target_ship_id);
    entries.push({
      id: bc.target_ship_id,
      name: bc.target_ship_name || bc.target_ship_id,
      isEnemyBoardedTarget: true,
      ship: null,
      cutaway: null,
      boarding: bc,
      spaceCity: null,
      regionalDamage: null,
      chronicles: Array.isArray(bc.recent_corridor_events) ? bc.recent_corridor_events : [],
    });
  }

  entries.sort((a, b) => {
    const aBoard = a.boarding ? 1 : 0;
    const bBoard = b.boarding ? 1 : 0;
    if (aBoard !== bBoard) return bBoard - aBoard;
    const aPrize = a.cutaway?.is_captured_foreign_prize ? 1 : 0;
    const bPrize = b.cutaway?.is_captured_foreign_prize ? 1 : 0;
    if (aPrize !== bPrize) return bPrize - aPrize;
    const aPop = num(a.cutaway?.total_persons, num(a.spaceCity?.total_persons, 0));
    const bPop = num(b.cutaway?.total_persons, num(b.spaceCity?.total_persons, 0));
    return bPop - aPop || String(a.id).localeCompare(String(b.id));
  });

  return entries;
}

function renderTab1SpaceCityAndPrisoners(entry, role) {
  const cut = entry.cutaway;
  const sc = entry.spaceCity;
  const bc = entry.boarding;

  if (!cut && bc) {
    return `
      <div class="v2-bay-card" data-morph-key="cut-t1-enemy-${role}-${escapeHtml(entry.id)}" style="background:rgba(15,23,42,0.58)">
        <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
          <strong style="color:#fca5a5;font-size:13px">⚔ 敌方目标舰在舰兵力与平民侦测 (${escapeHtml(entry.name)})</strong>
          <span class="v2-pill v2-pill-danger">${bc.can_capture_hull === false ? '非人异星/活体目标 · 不可夺舰（仅限特种采样/破袭/毁舰）' : '交战敌舰 · 夺占舰桥与核心后可整舰接管'}</span>
        </div>
        <div class="v2-row v2-mono" style="gap:14px;font-size:12px;flex-wrap:wrap">
          <span>登舰我军陆战队：<b style="color:#f87171">${fmtPersons(bc.active_attacker_marines)}</b></span>
          <span>敌舰守备陆战队：<b style="color:#34d399">${fmtPersons(bc.active_defender_marines)}</b></span>
          <span>敌舰武装舰员：<b style="color:#38bdf8">${fmtPersons(bc.active_defender_crew)}</b></span>
          <span>舰内平民与旅客：<b style="color:#fbbf24">${fmtPersons(bc.active_defender_civilians)}</b></span>
        </div>
      </div>
    `;
  }

  const navCnt = num(cut?.naval_crew_persons, num(sc?.role_breakdown?.naval_crew, 0));
  const marCnt = num(cut?.marine_persons, num(sc?.role_breakdown?.marine, 0));
  const civCnt = num(cut?.civilian_persons, num(sc?.role_breakdown?.civilian, 0));
  const paxCnt = num(cut?.passenger_persons, num(sc?.role_breakdown?.passenger, 0));
  const priCnt = num(cut?.prisoner_persons, num(sc?.role_breakdown?.prisoner, 0));
  const totCnt = Math.max(1, navCnt + marCnt + civCnt + paxCnt + priCnt);

  return `
    <div data-morph-key="cut-t1-${role}-${escapeHtml(entry.id)}">
      <div style="padding:10px 12px;border-radius:8px;background:rgba(15,23,42,0.62);border:1px solid rgba(148,163,184,0.24);margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
          <strong style="font-size:13px;color:#fde68a">👥 在舰人员实名编制 · 合计 ${fmtPersons(cut?.total_persons ?? sc?.total_persons ?? 0)}</strong>
          <span class="v2-mono v2-muted" style="font-size:11px">${escapeHtml(cut?.chassis_label_zh || '')} · ${escapeHtml(cut?.dynamic_class_name || '')}</span>
        </div>
        <div class="v2-stacked-bar" style="height:10px;margin-bottom:7px">
          <div class="v2-stacked-seg" style="width:${(navCnt / totCnt) * 100}%;background:#38bdf8"></div>
          <div class="v2-stacked-seg" style="width:${(marCnt / totCnt) * 100}%;background:#ef4444"></div>
          <div class="v2-stacked-seg" style="width:${(civCnt / totCnt) * 100}%;background:#34d399"></div>
          <div class="v2-stacked-seg" style="width:${(paxCnt / totCnt) * 100}%;background:#fbbf24"></div>
          <div class="v2-stacked-seg" style="width:${(priCnt / totCnt) * 100}%;background:#a855f7"></div>
        </div>
        <div class="v2-row v2-mono" style="gap:12px;font-size:11.5px;flex-wrap:wrap">
          <span><b style="color:#38bdf8">■</b> 职业舰员 ${fmtPersons(navCnt)}</span>
          <span><b style="color:#ef4444">■</b> 舰载陆战队 ${fmtPersons(marCnt)}</span>
          <span><b style="color:#34d399">■</b> 随舰平民 ${fmtPersons(civCnt)}</span>
          <span><b style="color:#fbbf24">■</b> 远洋旅客 ${fmtPersons(paxCnt)}</span>
          <span><b style="color:#a855f7">■</b> 在押战俘 ${fmtPersons(priCnt)}</span>
        </div>
      </div>

      ${sc ? `
        <div class="v2-grid-2" style="gap:10px;margin-bottom:10px">
          <div class="v2-bay-card" style="background:rgba(6,78,59,0.18)">
            <div class="v2-between" style="margin-bottom:5px">
              <strong style="color:#6ee7b7;font-size:12.5px">🛍 舰内商业街与深空制造工坊月度产出</strong>
              <span class="v2-pill v2-pill-good">+${fmtCr(sc.promenade_monthly_income, 1)} Cr/月</span>
            </div>
            <div class="v2-col v2-mono" style="gap:4px;font-size:11.5px">
              <div class="v2-between"><span>商业街舱位租税收入：</span><b class="v2-good">${fmtCr(sc.promenade_monthly_income, 2)} Cr/月</b></div>
              <div class="v2-between"><span>随舰平民企业薪资流转：</span><b>${fmtCr(sc.civilian_monthly_wages, 2)} Cr/月</b></div>
              <div class="v2-between"><span>深空工坊自造维修备件：</span><b class="v2-cyan">${fmtCr(sc.factory_spares_output, 1)} 吨/月</b></div>
              <div class="v2-between"><span>深空工坊自造军械弹药：</span><b class="v2-cyan">${fmtCr(sc.factory_ordnance_output, 1)} 吨/月</b></div>
            </div>
          </div>
          <div class="v2-bay-card" style="background:rgba(15,23,42,0.54)">
            <div class="v2-between" style="margin-bottom:5px">
              <strong style="color:#93c5fd;font-size:12.5px">⚓ 补给专仓续航与最近过境星港采购 (PortCall)</strong>
              <span class="v2-pill v2-mono">余粮 ${num(sc.supply_days_left, 0)} 日</span>
            </div>
            <div class="v2-col v2-mono" style="gap:4px;font-size:11.5px">
              <div class="v2-between"><span>舰城士气指数：</span><b>${(num(sc.morale_bp, 9000) / 100).toFixed(1)}%</b></div>
              <div class="v2-between"><span>最近靠港补给星球：</span><b>${escapeHtml(sc.last_port_call_planet_name || '尚未靠港')}</b></div>
              <div class="v2-between"><span>最近单次实付补给+港税：</span><b>${fmtCr(sc.last_port_call_spent, 2)} Cr</b></div>
              <div class="v2-between"><span>商业贸易货仓装载量：</span><b>${fmtCr(sc.trade_cargo_loaded_milli, 1)} 吨</b></div>
            </div>
          </div>
        </div>
      ` : ''}

      ${priCnt > 0 ? `
        <div style="padding:10px 12px;border-radius:8px;background:rgba(88,28,135,0.24);border:1px solid rgba(192,132,252,0.42);margin-bottom:8px">
          <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:6px">
            <div>
              <strong style="color:#e9d5ff;font-size:13px">⛓ 战利舰在押战俘收容舱 (${fmtPersons(priCnt)})</strong>
              <div class="v2-muted" style="font-size:11px;margin-top:2px">
                战俘绝不会替占领方操炮开火（当前操作舰员 ${fmtPersons(navCnt)}）；可向母国索要国库实盘赎金或无偿遣返原籍行星平民池。
              </div>
            </div>
            <span class="v2-pill v2-mono" style="background:rgba(168,85,247,0.24);color:#f3e8ff">
              建议赎金 ${fmtCr(cut?.suggested_ransom_price, 1)} Cr
            </span>
          </div>
          ${cut?.can_manage_prisoners ? `
            <form class="v2-row" data-form-cutaway-prisoners="${escapeHtml(entry.id)}" style="gap:8px;flex-wrap:wrap;align-items:flex-end">
              <div class="v2-field" style="width:165px">
                <label>索要赎金总额 (Cr)</label>
                <input class="v2-input v2-mono" name="ransom_price" type="number" min="1" max="50000" step="1" value="${Math.max(1, Math.round(num(cut?.suggested_ransom_price, 120)))}">
              </div>
              <button type="submit" name="prisoner_action" value="ransom" class="v2-btn v2-btn-sm v2-btn-primary">
                💰 赎金交割并遣返战俘
              </button>
              <button
                type="button"
                class="v2-btn v2-btn-sm v2-btn-ghost"
                data-cutaway-repatriate="${escapeHtml(entry.id)}"
              >
                🕊 无偿人道遣返原籍
              </button>
            </form>
          ` : ''}
        </div>
      ` : ''}
    </div>
  `;
}

const AIM_DOCTRINE_OPTIONS = [
  { id: 'balanced', label: '均衡齐射 (全舱面火力覆盖)' },
  { id: 'thruster_nozzles', label: '瞄准推进喷管 (打断腿防逃逸)' },
  { id: 'point_defense_airlocks', label: '瞄准近防与气闸 (撕开破口准备跳帮)' },
  { id: 'weapon_mounts', label: '瞄准主副武备 (压制敌舰重炮)' },
  { id: 'thermal_power_trunk', label: '瞄准散热配电 (诱发过热断电)' },
  { id: 'command_bridge_sensors', label: '瞄准舰桥传感器 (致盲火控协同)' },
];

function resolveRegionRows(cut, regionalDamage) {
  if (Array.isArray(regionalDamage?.regions) && regionalDamage.regions.length > 0) {
    return regionalDamage.regions.map((rg) => {
      const bp = Math.max(0, Math.min(10000, Math.round(num(rg.integrity_bp, 10000))));
      return {
        region_id: String(rg.region || rg.region_id || 'region'),
        label_zh: String(rg.label_zh || rg.region || ''),
        integrity_bp: bp,
        integrity_pct: Math.max(0, Math.min(100, Math.round(bp / 100))),
        status_badge_zh: String(
          rg.status_zh
            || (bp >= 7500 ? '战备良好' : bp >= 3800 ? '外层受损' : bp > 1200 ? '重创告警' : '部位瘫痪'),
        ),
        effect_zh: rg.effect_zh ? String(rg.effect_zh) : '',
        mapped_cells: Array.isArray(rg.mapped_cells) ? rg.mapped_cells : [],
      };
    });
  }
  const baseRows = Array.isArray(cut?.five_regions) ? cut.five_regions : [];
  if (!regionalDamage || typeof regionalDamage !== 'object') {
    return baseRows;
  }
  const mapObj = regionalDamage.region_integrity_bp || {};
  const pascalAlias = {
    thruster_nozzles: 'ThrusterNozzles',
    weapon_mounts: 'WeaponMounts',
    point_defense_airlocks: 'PointDefenseAirlocks',
    thermal_power_trunk: 'ThermalPowerTrunk',
    command_bridge_sensors: 'CommandBridgeSensors',
  };
  return baseRows.map((r) => {
    const rawBp = mapObj[r.region_id] ?? mapObj[pascalAlias[r.region_id]] ?? regionalDamage[`${r.region_id}_bp`];
    if (rawBp == null) return r;
    const bp = Math.max(0, Math.min(10000, Math.round(num(rawBp, r.integrity_bp))));
    const pct = Math.max(0, Math.min(100, Math.round(bp / 100)));
    const badge = bp >= 7500 ? '战备良好' : bp >= 3800 ? '外层受损' : bp > 1200 ? '重创告警' : '部位瘫痪';
    return { ...r, integrity_bp: bp, integrity_pct: pct, status_badge_zh: badge };
  });
}

function renderTab2RegionalDamageAndKeel(view, entry, role) {
  const cut = entry.cutaway;
  const rd = entry.regionalDamage;
  if (!cut && !rd) {
    return `
      <div class="v2-empty" data-morph-key="cut-t2-empty-${role}-${escapeHtml(entry.id)}">
        敌舰尚在接舷争夺中，夺取中央舰桥后可读取完整五区损管遥测。
      </div>
    `;
  }

  const keelBp = rd?.keel_integrity_bp != null
    ? num(rd.keel_integrity_bp, 10000)
    : num(cut?.keel_integrity_bp, 10000);
  const keelPct = Math.max(0, Math.min(100, Math.round(keelBp / 100)));
  const regions = resolveRegionRows(cut, rd);
  const limp = rd?.limp_home || null;
  const statusLine = limp
    ? `⚓ 残躯返航中 -> ${limp.target_port_name || limp.target_port_system_id || '母港'} (余 ${num(limp.remaining_hops)} 跳 / 当前跳余 ${num(limp.hop_days_left)} 日 · ${limp.reason_zh || '回坞大修'})`
    : (rd?.last_damage_note_zh || cut?.limp_home_status_zh || '');

  const shipFleet = entry.ship?.fleet_id && Array.isArray(view?.military?.fleets)
    ? view.military.fleets.find((f) => f.id === entry.ship.fleet_id)
    : null;
  const canSetAimDoctrine = Boolean(
    role === 'lord' && shipFleet && !shipFleet.owner_house && shipFleet.target_region_doctrine != null,
  );

  const st = uiState[role] || uiState.lord;
  const deckRt = entry.deckRuntime;
  const deckGeo = deckRt?.layout?.chassis ? view?.deck_geometries?.[deckRt.layout.chassis] : null;
  const deckEvents = Array.isArray(deckRt?.recent_hit_events) ? deckRt.recent_hit_events : [];
  if (deckGeo && !deckGeo.decks?.some((d) => num(d.z) === num(st.deckZ))) {
    st.deckZ = deckGeo.decks?.[0]?.z ?? 0;
  }

  return `
    <div data-morph-key="cut-t2-${role}-${escapeHtml(entry.id)}">
      ${deckRt && deckGeo ? `
        <div style="display:grid;grid-template-columns:minmax(260px,1fr) 235px;gap:10px;margin-bottom:10px;padding:10px;border-radius:10px;background:rgba(9,14,26,0.72);border:1px solid rgba(56,189,248,0.34)">
          <div>
            ${renderMultiDeckBlueprintSvg({
              geometry: deckGeo,
              layout: deckRt.layout,
              evaluation: null,
              runtime: deckRt,
              activeDeckZ: st.deckZ,
              activeDomain: 'inspect',
              activeFilter: 'damage',
              selectedCellId: st.cellId >= 0 ? st.cellId : null,
              interactive: false,
              idPrefix: `cut-${role}`,
            })}
          </div>
          <div class="v2-col" style="gap:8px">
            ${renderDeckElevatorHtml({
              geometry: deckGeo,
              activeDeckZ: st.deckZ,
              runtime: deckRt,
              roleTag: `cutaway-${role}`,
            })}
            <div class="v2-card" style="padding:8px;background:rgba(15,23,42,0.7)">
              <div class="v2-mono" style="font-size:11px;display:grid;gap:4px">
                <div>💠 表层护盾：<b>${Math.round(num(deckRt.shield_pool_milli) / 1000)} / ${Math.round(num(deckRt.max_shield_pool_milli) / 1000)}</b></div>
                <div>🚀 有效推力：<b>${Math.round(num(deckRt.mobility?.effective_thrust_bp, 10000) / 100)}%</b>${num(deckRt.mobility?.yaw_penalty_bp) > 0 ? ` <span class="v2-warn">(偏航-${Math.round(num(deckRt.mobility.yaw_penalty_bp) / 100)}%)</span>` : ''}</div>
                <div>⚡ 供能 / 排热：<b>${Math.round(num(deckRt.power_available_bp, 10000) / 100)}% / ${Math.round(num(deckRt.cooling_available_bp, 10000) / 100)}%</b></div>
                <div>🎯 武器档位：<b>${escapeHtml(deckRt.weapon_gear || 'full100')}</b></div>
              </div>
            </div>
            <div class="v2-card" style="padding:8px;background:rgba(15,23,42,0.7);max-height:220px;overflow-y:auto">
              <strong style="font-size:11.5px;color:#fca5a5">💥 逐舱战损定位记录 (${deckEvents.length})</strong>
              ${deckEvents.length === 0 ? '<div class="v2-muted" style="font-size:11px;margin-top:4px">舰体各层甲板与外挂完好，暂无战损命中记录。</div>' : `
                <div class="v2-col" style="gap:4px;margin-top:5px">
                  ${deckEvents.slice(-8).reverse().map((ev) => `
                    <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost"
                      style="text-align:left;justify-content:flex-start;padding:4px 6px;font-size:10.5px;white-space:normal"
                      data-deck-select-z="${ev.deck_z}" data-deck-role="cutaway-${role}" data-cutaway-focus-cell="${ev.cell_id}">
                      <span>D${ev.deck_z >= 0 ? `+${ev.deck_z}` : ev.deck_z} · ${escapeHtml(ev.summary_zh)}</span>
                    </button>
                  `).join('')}
                </div>
              `}
            </div>
          </div>
        </div>
      ` : ''}
      <div style="padding:10px 12px;border-radius:8px;background:rgba(15,23,42,0.62);border:1px solid rgba(56,189,248,0.28);margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:6px">
          <div>
            <strong style="color:#7dd3fc;font-size:13px">🦴 主龙骨结构完整度 (Keel Integrity) · ${keelPct}%</strong>
            <div class="v2-muted" style="font-size:11px;margin-top:2px">${escapeHtml(statusLine)}</div>
          </div>
          <div class="v2-row" style="gap:6px;flex-wrap:wrap">
            ${cut ? `
              <span class="v2-pill ${cut.launch_safe ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">
                引力/推力峰值弯矩 ${(num(cut.structural_max_util_bp, 0) / 100).toFixed(1)}%
              </span>
            ` : ''}
            ${rd?.immobilized_for_boarding ? '<span class="v2-pill v2-pill-danger">⚠ 推进瘫痪 · 断腿待擒</span>' : ''}
            ${rd?.airlock_breached_for_boarding ? '<span class="v2-pill v2-pill-warn">🔓 外舷防空撕裂 · 可破舱登舰</span>' : ''}
            ${rd?.prime_for_modernization ? '<span class="v2-pill v2-pill-cyan">🔧 历战老舰 · 推荐顺便跨代改装</span>' : ''}
            ${num(rd?.limp_home_count, 0) > 0 ? `<span class="v2-pill v2-mono">累计残躯生还 ×${num(rd.limp_home_count)}</span>` : ''}
          </div>
        </div>
        <div class="v2-bar" style="height:8px">
          <div class="v2-bar-fill" style="width:${keelPct}%;background:${keelPct >= 70 ? '#34d399' : keelPct >= 35 ? '#fbbf24' : '#ef4444'}"></div>
        </div>
        ${rd && (rd.effective_firepower_scale_bp != null || Array.isArray(rd.breached_cells)) ? `
          <div class="v2-row v2-mono" style="gap:12px;font-size:11px;margin-top:6px;flex-wrap:wrap">
            ${rd.effective_firepower_scale_bp != null ? `<span>有效火力输出：<b>${(num(rd.effective_firepower_scale_bp, 10000) / 100).toFixed(0)}%</b></span>` : ''}
            ${rd.effective_duty_cycle_scale_bp != null ? `<span>配电散热占空比：<b>${(num(rd.effective_duty_cycle_scale_bp, 10000) / 100).toFixed(0)}%</b></span>` : ''}
            ${rd.effective_accuracy_scale_bp != null ? `<span>远程火控锁定率：<b>${(num(rd.effective_accuracy_scale_bp, 10000) / 100).toFixed(0)}%</b></span>` : ''}
            ${Array.isArray(rd.breached_cells) && rd.breached_cells.length > 0 ? `<span style="color:#fca5a5">破口舱格：${escapeHtml(rd.breached_cells.map((c) => `#${c}`).join(', '))}</span>` : ''}
            ${Array.isArray(rd.depressurized_cells) && rd.depressurized_cells.length > 0 ? `<span style="color:#e9d5ff">失压舱格：${escapeHtml(rd.depressurized_cells.map((c) => `#${c}`).join(', '))}</span>` : ''}
          </div>
        ` : ''}
      </div>

      ${canSetAimDoctrine ? `
        <form class="v2-row" data-form-cutaway-aim="${escapeHtml(shipFleet.id)}" style="gap:8px;flex-wrap:wrap;align-items:flex-end;margin-bottom:10px;padding:8px 10px;border-radius:7px;background:rgba(15,23,42,0.52);border:1px solid rgba(148,163,184,0.2)">
          <div class="v2-field" style="flex:1;min-width:220px">
            <label>🎯 所属编队「${escapeHtml(shipFleet.name)}」集火部位瞄准条令</label>
            <select class="v2-select" name="target_region">
              ${AIM_DOCTRINE_OPTIONS.map((opt) => `<option value="${opt.id}" ${shipFleet.target_region_doctrine === opt.id ? 'selected' : ''}>${escapeHtml(opt.label)}</option>`).join('')}
            </select>
          </div>
          <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">✓ 下达部位集火令</button>
        </form>
      ` : ''}

      <div class="v2-grid-2" style="gap:8px">
        ${regions.map((rg) => {
          const pct = num(rg.integrity_pct, 100);
          const color = pct >= 75 ? '#38bdf8' : pct >= 38 ? '#fbbf24' : '#ef4444';
          const pillCls = pct >= 75 ? 'v2-pill-good' : pct >= 38 ? 'v2-pill-warn' : 'v2-pill-danger';
          const cellsTag = Array.isArray(rg.mapped_cells) && rg.mapped_cells.length > 0
            ? rg.mapped_cells.map((c) => `#${c}`).join(', ')
            : '主干回路';
          return `
            <div class="v2-bay-card" data-morph-key="cut-reg-${escapeHtml(entry.id)}-${escapeHtml(rg.region_id)}" style="background:rgba(15,23,42,0.52)">
              <div class="v2-between" style="margin-bottom:4px;gap:6px">
                <strong style="font-size:12px;color:#f1f5f9">${escapeHtml(rg.label_zh)}</strong>
                <span class="v2-pill ${pillCls}" style="font-size:10.5px">${escapeHtml(rg.status_badge_zh)} · ${pct}%</span>
              </div>
              <div class="v2-bar" style="height:7px;margin-bottom:4px">
                <div class="v2-bar-fill" style="width:${pct}%;background:${color}"></div>
              </div>
              <div class="v2-between v2-muted v2-mono" style="font-size:10.5px;gap:6px;flex-wrap:wrap">
                <span>映射舱格：${escapeHtml(cellsTag)}</span>
                ${rg.effect_zh ? `<span>${escapeHtml(rg.effect_zh)}</span>` : ''}
              </div>
            </div>
          `;
        }).join('')}
      </div>

      ${entry.maintenance ? (() => {
        const mt = entry.maintenance;
        const parts = Array.isArray(mt.parts) ? mt.parts : [];
        return `
          <div style="margin-top:10px;padding:10px 12px;border-radius:8px;background:rgba(15,23,42,0.58);border:1px solid rgba(148,163,184,0.24)" data-morph-key="cut-maint-${role}-${escapeHtml(entry.id)}">
            <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
              <div>
                <strong style="color:#fde68a;font-size:12.5px">🔩 整舰 SLA 维保合约与在役零件可靠性/战损停费清单</strong>
                <div class="v2-muted" style="font-size:11px;margin-top:2px">承建方：${escapeHtml(mt.builder_corp_name || mt.builder_corp_id)} · 综合可靠性 ${((num(mt.hull_reliability_bp, 9000)) / 100).toFixed(1)}% · 维保倍率 ${fmtMultFromBp(mt.upkeep_mult_bp)} · 零件击毁或入坞报废换新后立即停计该零件维保费</div>
              </div>
              <div class="v2-row v2-mono" style="gap:8px;flex-wrap:wrap;font-size:11px">
                <span class="v2-pill v2-pill-cyan">月度 SLA ${fmtCr(mt.last_month_sla_due, 1)} Cr/月 (实付 ${fmtCr(mt.last_month_sla_paid, 1)})</span>
                ${num(mt.deferred_maint_perf_bp, 10000) < 10000 ? `<span class="v2-pill v2-pill-warn">维保效能 ${(num(mt.deferred_maint_perf_bp, 10000) / 100).toFixed(1)}% (预算 ${(num(mt.part_maint_budget_ratio_bp, 10000) / 100).toFixed(0)}%)</span>` : ''}
                ${num(mt.deferred_months, 0) > 0 ? `<span class="v2-pill v2-pill-danger">欠保停保 ${num(mt.deferred_months, 0)} 月</span>` : ''}
                ${num(mt.destroyed_parts_count, 0) > 0 ? `<span class="v2-pill v2-pill-danger">战损击毁停费 ${num(mt.destroyed_parts_count, 0)} 件</span>` : ''}
                ${num(mt.retired_parts_count, 0) > 0 ? `<span class="v2-pill">已换新报废 ${num(mt.retired_parts_count, 0)} 件</span>` : ''}
                ${num(mt.combat_malfunctions_suffered, 0) > 0 ? `<span class="v2-pill v2-pill-warn">实战故障 ×${num(mt.combat_malfunctions_suffered, 0)}</span>` : ''}
              </div>
            </div>
            ${parts.length > 0 ? `
              <div class="v2-table-wrap">
                <table class="v2-table v2-mono" style="font-size:11px">
                  <thead>
                    <tr>
                      <th style="padding:4px 6px">在役部件</th>
                      <th style="padding:4px 6px">来源</th>
                      <th style="padding:4px 6px">数量</th>
                      <th style="padding:4px 6px">可靠 / 磨损</th>
                      <th style="padding:4px 6px">维保拨款 / 效能</th>
                      <th style="padding:4px 6px">状态</th>
                      <th style="padding:4px 6px">维保倍率 / 上月实付</th>
                    </tr>
                  </thead>
                  <tbody>
                    ${parts.map((pt) => {
                      const pillCls = pt.condition === 'active'
                        ? 'v2-pill-good'
                        : (pt.condition === 'damaged' || pt.condition === 'malfunctioning')
                          ? 'v2-pill-warn'
                          : 'v2-pill-danger';
                      const fundBp = num(pt.maint_funding_bp, 10000);
                      const perfBp = num(pt.effective_perf_bp, 10000);
                      const fundTone = fundBp >= 9500 ? 'v2-muted' : (fundBp >= 7000 ? 'color:#fde68a' : 'color:#fda4af');
                      return `
                        <tr data-morph-key="cut-part-${escapeHtml(entry.id)}-${escapeHtml(pt.part_instance_id)}">
                          <td style="padding:4px 6px"><b>${escapeHtml(pt.component_name)}</b> <span class="v2-muted">Rev.${num(pt.revision, 1)}</span></td>
                          <td style="padding:4px 6px">${escapeHtml(pt.source_vendor_id || '自研产线')}</td>
                          <td style="padding:4px 6px">×${num(pt.quantity, 1)}</td>
                          <td style="padding:4px 6px">${(num(pt.reliability_bp, 9000) / 100).toFixed(1)}% / ${(num(pt.wear_bp, 0) / 100).toFixed(1)}%</td>
                          <td style="padding:4px 6px;${fundTone}">${pt.bills_upkeep ? `${(fundBp / 100).toFixed(0)}% → ${(perfBp / 100).toFixed(1)}% (权${num(pt.dynamic_marginal_weight, 100)})` : '—'}</td>
                          <td style="padding:4px 6px"><span class="v2-pill ${pillCls}" style="font-size:10px">${escapeHtml(pt.condition_zh)}</span></td>
                          <td style="padding:4px 6px">${pt.bills_upkeep ? `${fmtMultFromBp(pt.upkeep_mult_bp)} · ${fmtCr(pt.last_month_upkeep_paid, 2)} Cr/月` : '<span class="v2-muted">0 Cr/月 (已停计)</span>'}</td>
                        </tr>
                      `;
                    }).join('')}
                  </tbody>
                </table>
              </div>
            ` : ''}
          </div>
        `;
      })() : ''}
    </div>
  `;
}

function renderCutawayCellTile(cell, role, shipId, selectedCellId) {
  const style = CELL_VISUAL_STYLE[cell.visual_role] || CELL_VISUAL_STYLE.normal_deck;
  const isPicked = cell.cell_id === selectedCellId;
  const isFog = cell.fog_state === 'fog_unknown';
  const pulseStyle = cell.visual_role === 'contested_frontline'
    ? 'box-shadow:0 0 12px rgba(251,191,36,0.38);'
    : isPicked
      ? 'box-shadow:0 0 0 2px #e0f2fe;'
      : '';
  const elites = Array.isArray(cell.elite_badges) ? cell.elite_badges : [];
  const defs = Array.isArray(cell.defenses) ? cell.defenses : [];

  return `
    <button
      type="button"
      data-cutaway-cell="${cell.cell_id}"
      data-cutaway-role="${role}"
      data-morph-key="cut-cell-${role}-${escapeHtml(shipId)}-${cell.cell_id}"
      style="text-align:left;padding:8px 9px;border-radius:8px;background:${style.bg};border:1.5px ${cell.is_empty_corridor || isFog ? 'dashed' : 'solid'} ${style.border};color:#f8fafc;cursor:pointer;${pulseStyle}"
    >
      <div class="v2-between" style="gap:4px;margin-bottom:3px">
        <span class="v2-mono" style="font-size:10.5px;color:#cbd5e1">${escapeHtml(cell.coord_label_zh)}</span>
        <span style="font-size:10px;font-weight:700;color:${style.badgeColor}">${style.badge}</span>
      </div>
      <div style="font-size:12px;font-weight:700;color:#ffffff;margin-bottom:2px">
        ${isFog ? '? 未侦明舱室' : `${cell.is_bridge_objective ? '👑 ' : cell.is_reactor_objective ? '⚛ ' : cell.is_hospital ? '🏥 ' : ''}${escapeHtml(cell.fitout_label_zh)}`}
      </div>
      ${!isFog && (num(cell.att_dots) > 0 || num(cell.def_dots) > 0 || elites.length > 0 || defs.length > 0) ? `
        <div class="v2-row" style="gap:5px;flex-wrap:wrap;margin:3px 0;font-size:10px">
          ${num(cell.att_dots) > 0 ? `<span style="color:${escapeHtml(cell.att_color_hex || '#f87171')}">${'●'.repeat(Math.min(10, num(cell.att_dots)))}</span>` : ''}
          ${num(cell.def_dots) > 0 ? `<span style="color:${escapeHtml(cell.def_color_hex || '#38bdf8')}">${'●'.repeat(Math.min(10, num(cell.def_dots)))}</span>` : ''}
          ${elites.map((e) => `<span class="v2-pill" style="font-size:9.5px;border-color:${escapeHtml(e.color_hex || '#f59e0b')}">★${escapeHtml(e.label_zh)} ${num(e.heads)}</span>`).join('')}
          ${defs.map((d) => `<span class="v2-pill" style="font-size:9.5px">${escapeHtml(d.label_zh)}${d.state === 'unpowered' ? '⚡断电' : ''}</span>`).join('')}
        </div>
      ` : ''}
      <div class="v2-between v2-mono" style="font-size:10px;color:#94a3b8">
        <span>${isFog ? '迷雾遮蔽' : escapeHtml(cell.shell_label_zh)}</span>
        <span>${isFog ? '未知' : `推${fmtMultFromBp(cell.advance_rate_bp)} / 守${fmtMultFromBp(cell.defender_combat_mult_bp)}`}</span>
      </div>
      ${cell.progress_pct > 0 && cell.progress_pct < 100 ? `
        <div class="v2-bar" style="height:5px;margin-top:5px">
          <div class="v2-bar-fill" style="width:${cell.progress_pct}%;background:#f59e0b"></div>
        </div>
      ` : ''}
    </button>
  `;
}

function renderTab3BoardingCorridorCutaway(view, entry, role, st) {
  const bc = entry.boarding;
  const cut = entry.cutaway;
  const cells = Array.isArray(bc?.cells) ? bc.cells : (Array.isArray(cut?.cells) ? cut.cells : []);
  const boardingTargets = role === 'lord' && Array.isArray(view?.military?.boarding_targets)
    ? view.military.boarding_targets
    : [];
  const viewerPolityId = view?.viewer_polity_id || view?.polity?.id || '';
  const viewerIsAttacker = Boolean(bc && viewerPolityId && bc.attacker_polity === viewerPolityId);
  const viewerIsDefender = Boolean(bc && viewerPolityId && bc.defender_polity === viewerPolityId);

  const deckRt = entry.deckRuntime || null;
  const chassisKey = deckRt?.layout?.chassis || bc?.chassis_tier || null;
  const deckGeo = chassisKey ? view?.deck_geometries?.[chassisKey] : null;
  const use3dSvg = Boolean(deckGeo && (deckRt?.layout || (bc && bc.uses_3d_multideck)));
  if (use3dSvg && !deckGeo.decks?.some((d) => num(d.z) === num(st.deckZ))) {
    const hotCell = cells.find((c) => c.status === 'contested_frontline') || cells[0];
    st.deckZ = hotCell ? num(hotCell.z_layer, deckGeo.decks?.[0]?.z ?? 0) : (deckGeo.decks?.[0]?.z ?? 0);
  }

  const mainDeckCells = cells.filter((c) => !c.is_deep_core);
  const deepCoreCell = cells.find((c) => c.is_deep_core) || null;
  const activeCell = cells.find((c) => c.cell_id === st.cellId) || cells[0] || null;
  const reinforceOpts = Array.isArray(bc?.available_reinforcement_fleets) ? bc.available_reinforcement_fleets : [];
  const doc = bc?.doctrine || {};

  return `
    <div data-morph-key="cut-t3-${role}-${escapeHtml(entry.id)}">
      ${boardingTargets.length > 0 ? `
        <div style="padding:9px 11px;border-radius:8px;background:rgba(127,29,29,0.26);border:1px solid rgba(248,113,113,0.45);margin-bottom:10px">
          <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
            <strong style="color:#fecaca;font-size:12.5px">🚀 可发起陆战队破舱跳帮与渗透侦察目标 (${boardingTargets.length})</strong>
            <span class="v2-pill v2-pill-danger">大舰难毁 · 破舱夺舰 / 破袭要害 / 战前渗透</span>
          </div>
          <div class="v2-col" style="gap:6px">
            ${boardingTargets.map((t) => {
              const isAlienTgt = t.architecture_style && t.architecture_style !== 'imperial_modular';
              const launchLabel = t.default_mission_plan === 'sabotage_sample'
                ? '🧬 活体采样跳帮'
                : t.default_mission_plan === 'destroy_ship'
                  ? '💥 破袭装药跳帮'
                  : '⚔ 破舱跳帮';
              return `
              <div class="v2-between" data-morph-key="board-tgt-${escapeHtml(t.attacker_fleet_id)}-${escapeHtml(t.target_ship_id)}" style="padding:6px 9px;border-radius:6px;background:rgba(0,0,0,0.32);flex-wrap:wrap;gap:8px">
                <div style="font-size:11.5px">
                  <strong style="color:#fef2f2">${escapeHtml(t.system_name)} · 敌舰「${escapeHtml(t.target_ship_name)}」</strong>
                  <span class="v2-muted"> (${escapeHtml(t.target_polity_name)} · 残余HP ${num(t.target_hp_pct)}%)</span>
                  ${isAlienTgt ? `<span class="v2-pill v2-pill-amber" style="font-size:9.5px;margin-left:4px">${escapeHtml(t.style_label_zh || t.architecture_style)}</span>` : ''}
                  ${t.can_capture_hull === false ? '<span class="v2-pill v2-pill-danger" style="font-size:9.5px;margin-left:4px">⛔不可夺舰</span>' : ''}
                  <div class="v2-mono v2-muted" style="font-size:10.5px">
                    ${escapeHtml(t.breach_reason_zh)} · 我方「${escapeHtml(t.attacker_fleet_name)}」可投送陆战队 ${fmtPersons(t.attacker_marines_available)} (突击机库 ×${num(t.shuttle_hangar_count)})
                  </div>
                </div>
                <div class="v2-row" style="gap:5px">
                  <button
                    type="button"
                    class="v2-btn v2-btn-sm v2-btn-amber"
                    data-infiltrate-ship="${escapeHtml(t.target_ship_id)}"
                    title="派遣特工渗透敌舰内部舱室结构情报（450 Cr，同族舰180日冷却）"
                  >
                    🕵 间谍渗透 (450 Cr)
                  </button>
                  <button
                    type="button"
                    class="v2-btn v2-btn-sm v2-btn-danger"
                    data-launch-boarding-fleet="${escapeHtml(t.attacker_fleet_id)}"
                    data-launch-boarding-target="${escapeHtml(t.target_ship_id)}"
                  >
                    ${launchLabel}
                  </button>
                </div>
              </div>
            `;
            }).join('')}
          </div>
        </div>
      ` : ''}

      ${bc ? `
        <div style="padding:9px 11px;border-radius:8px;background:rgba(153,27,27,0.24);border:1px solid rgba(248,113,113,0.48);margin-bottom:10px">
          <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:5px">
            <strong style="color:#fecaca;font-size:13px">
              ⚔ 【跳帮第 ${num(bc.days_elapsed)}/${num(bc.max_duration_days, 35)} 日 · ${escapeHtml(bc.phase || 'established')}】${escapeHtml(bc.attacker_polity_name)} ➔ ${escapeHtml(bc.defender_polity_name)}「${escapeHtml(bc.target_ship_name)}」
            </strong>
            <div class="v2-row" style="gap:5px;flex-wrap:wrap">
              ${bc.architecture_style && bc.architecture_style !== 'imperial_modular' ? `<span class="v2-pill v2-pill-amber">${escapeHtml(bc.style_label_zh || bc.architecture_style)}</span>` : ''}
              ${bc.can_capture_hull === false ? '<span class="v2-pill v2-pill-danger">⛔不可夺舰</span>' : ''}
              <span class="v2-pill v2-pill-gold">🎯 ${escapeHtml(bc.mission_plan_label_zh || '夺舰强占')}</span>
              <span class="v2-pill v2-pill-cyan v2-mono">👁 情报 ${num(bc.intel_coverage_pct, 100)}%</span>
              <span class="v2-pill v2-pill-danger v2-mono">已夺 ${num(bc.seized_cell_count)}/${num(bc.total_cells)} 舱</span>
              <span class="v2-pill ${bc.bridge_captured ? 'v2-pill-danger' : 'v2-pill-good'}">主核:${bc.bridge_captured ? '失守' : '固守'}</span>
              <span class="v2-pill ${bc.reactor_captured ? 'v2-pill-danger' : 'v2-pill-good'}">供能:${bc.reactor_captured ? '失守' : '固守'}</span>
              ${bc.architecture_style === 'void_organism' ? `<span class="v2-pill v2-pill-warn v2-mono">🦠 免疫警报 ${num(bc.immune_escalation_pct)}%</span>` : ''}
              ${bc.rift_phase_index != null ? `<span class="v2-pill" style="border-color:#c084fc;color:#f3e8ff">🌀 裂隙相位 P${num(bc.rift_phase_index)} (${num(bc.rift_phase_days_left)}日后换相)</span>` : ''}
              ${bc.sample_carrier_cell != null ? `<span class="v2-pill v2-pill-gold">🧬 样本携行中 (#${num(bc.sample_carrier_cell)}舱)</span>` : bc.sample_extracted ? '<span class="v2-pill v2-pill-good">🧬 样本已提取</span>' : ''}
              ${bc.pending_demo_detonation_day != null ? `<span class="v2-pill v2-wax-seal">💣 神经/毁舰炸药已起爆计时 (第${num(bc.pending_demo_detonation_day)}日)</span>` : ''}
              ${bc.scuttle_fuse_days != null ? `<span class="v2-pill v2-wax-seal">☠ 自毁倒计时 ${num(bc.scuttle_fuse_days)} 日</span>` : ''}
            </div>
          </div>
          <div class="v2-row v2-mono" style="gap:11px;font-size:11px;flex-wrap:wrap">
            <span>攻军：<b style="color:#f87171">${fmtPersons(bc.active_attacker_marines)}</b> (外援波次 ×${num(bc.ext_waves_landed_att)})</span>
            <span>守军：<b style="color:#34d399">${fmtPersons(bc.active_defender_marines)}</b> + 舰员 <b style="color:#38bdf8">${fmtPersons(bc.active_defender_crew)}</b> (外援波次 ×${num(bc.ext_waves_landed_def)})</span>
            <span>阵亡 [攻/守/民]：<b>${fmtPersons(bc.attacker_casualties_total)} / ${fmtPersons(bc.defender_military_casualties_total)} / ${fmtPersons(bc.defender_civilian_casualties_total)}</b></span>
            ${num(bc.pending_waves_count) > 0 ? `<span class="v2-pill v2-pill-warn">🚀 增援波次突入中 ×${num(bc.pending_waves_count)}</span>` : ''}
          </div>
        </div>

        ${role === 'lord' && (viewerIsAttacker || viewerIsDefender) ? `
          <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:8px;margin-bottom:10px">
            ${viewerIsAttacker ? `
              <div class="v2-stage-glass" style="padding:8px 10px;border:1px solid rgba(248,113,113,0.4)">
                <div style="font-size:11.5px;color:#fecaca;font-weight:700;margin-bottom:5px">🎯 跳帮进攻计划（随时切目标）</div>
                <div class="v2-row" style="gap:4px;flex-wrap:wrap">
                  ${MISSION_PLAN_OPTIONS.filter((mp) => !Array.isArray(bc.allowed_plans) || bc.allowed_plans.length === 0 || bc.allowed_plans.includes(mp.key)).map((mp) => `
                    <button type="button"
                      class="v2-btn v2-btn-sm ${bc.mission_plan === mp.key ? 'v2-btn-danger' : 'v2-btn-ghost'}"
                      style="padding:3px 7px;font-size:10.5px"
                      data-board-plan-camp="${escapeHtml(bc.campaign_id)}"
                      data-board-plan-ship="${escapeHtml(bc.target_ship_id)}"
                      data-board-plan-json="${escapeHtml(JSON.stringify(mp.payload))}">
                      ${mp.label}
                    </button>
                  `).join('')}
                </div>
                <div class="v2-row" style="gap:4px;flex-wrap:wrap;margin-top:6px">
                  <button type="button" class="v2-btn v2-btn-sm ${doc.ext_offense === 'force_breach' ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-fleet="${escapeHtml(bc.attacker_fleet_id)}" data-board-doc-ext-off="force_breach" data-board-doc-int-off="${escapeHtml(doc.int_offense || 'spearhead_core')}">⚡ 强行破口</button>
                  <button type="button" class="v2-btn v2-btn-sm ${doc.ext_offense === 'suppress_and_dock' ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-fleet="${escapeHtml(bc.attacker_fleet_id)}" data-board-doc-ext-off="suppress_and_dock" data-board-doc-int-off="${escapeHtml(doc.int_offense || 'spearhead_core')}">🛡 压制靠泊</button>
                  <button type="button" class="v2-btn v2-btn-sm ${doc.int_offense === 'spearhead_core' ? 'v2-btn-amber' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-fleet="${escapeHtml(bc.attacker_fleet_id)}" data-board-doc-ext-off="${escapeHtml(doc.ext_offense || 'force_breach')}" data-board-doc-int-off="spearhead_core">🗡 直插核心</button>
                  <button type="button" class="v2-btn v2-btn-sm ${doc.int_offense === 'methodical_clear' ? 'v2-btn-amber' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-fleet="${escapeHtml(bc.attacker_fleet_id)}" data-board-doc-ext-off="${escapeHtml(doc.ext_offense || 'force_breach')}" data-board-doc-int-off="methodical_clear">🧹 逐舱肃清</button>
                </div>
              </div>
            ` : ''}

            ${viewerIsDefender ? `
              <div class="v2-stage-glass" style="padding:8px 10px;border:1px solid rgba(56,189,248,0.42)">
                <div style="font-size:11.5px;color:#bae6fd;font-weight:700;margin-bottom:5px">🛡 舰内防御方案与应急损管</div>
                <div class="v2-row" style="gap:4px;flex-wrap:wrap;margin-bottom:6px">
                  <button type="button" class="v2-btn v2-btn-sm ${doc.ext_defense === 'point_defense_screen' ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-ship="${escapeHtml(bc.target_ship_id)}" data-board-doc-ext-def="point_defense_screen" data-board-doc-int-def="${escapeHtml(doc.int_defense || 'bulkhead_hold')}">🔫 近防火网</button>
                  <button type="button" class="v2-btn v2-btn-sm ${doc.ext_defense === 'escort_intercept' ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-ship="${escapeHtml(bc.target_ship_id)}" data-board-doc-ext-def="escort_intercept" data-board-doc-int-def="${escapeHtml(doc.int_defense || 'bulkhead_hold')}">✈ 护航截击</button>
                  <button type="button" class="v2-btn v2-btn-sm ${doc.int_defense === 'bulkhead_hold' ? 'v2-btn-good' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-ship="${escapeHtml(bc.target_ship_id)}" data-board-doc-ext-def="${escapeHtml(doc.ext_defense || 'point_defense_screen')}" data-board-doc-int-def="bulkhead_hold">🚪 隔舱死守</button>
                  <button type="button" class="v2-btn v2-btn-sm ${doc.int_defense === 'counter_sortie' ? 'v2-btn-good' : 'v2-btn-ghost'}"
                    style="font-size:10px;padding:2px 6px"
                    data-board-doc-ship="${escapeHtml(bc.target_ship_id)}" data-board-doc-ext-def="${escapeHtml(doc.ext_defense || 'point_defense_screen')}" data-board-doc-int-def="counter_sortie">⚔ 反击清廊</button>
                </div>
                <div class="v2-row" style="gap:5px;flex-wrap:wrap">
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-amber" ${!bc.can_vent ? 'disabled' : ''}
                    data-board-emerg-camp="${escapeHtml(bc.campaign_id)}" data-board-emerg-ship="${escapeHtml(bc.target_ship_id)}" data-board-emerg-act="vent_frontline" data-board-emerg-deck="${st.deckZ}">
                    💨 前线抽真空${num(bc.vent_cooldown_days) > 0 ? ` (${bc.vent_cooldown_days}d)` : ''}
                  </button>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" ${!bc.can_seal_core ? 'disabled' : ''}
                    data-board-emerg-camp="${escapeHtml(bc.campaign_id)}" data-board-emerg-ship="${escapeHtml(bc.target_ship_id)}" data-board-emerg-act="seal_core">
                    🔒 锁死深核${num(bc.seal_cooldown_days) > 0 ? ` (${bc.seal_cooldown_days}d)` : ''}
                  </button>
                  <button type="button" class="v2-btn v2-btn-sm v2-btn-danger" ${!bc.can_scuttle ? 'disabled' : ''}
                    data-board-emerg-camp="${escapeHtml(bc.campaign_id)}" data-board-emerg-ship="${escapeHtml(bc.target_ship_id)}" data-board-emerg-act="scuttle_charge">
                    ☠ 启动自毁引信
                  </button>
                </div>
              </div>
            ` : ''}

            <div class="v2-stage-glass" style="padding:8px 10px;border:1px solid rgba(251,191,36,0.42)">
              <div class="v2-between" style="margin-bottom:5px;gap:6px">
                <strong style="font-size:11.5px;color:#fde68a">🚀 呼叫外部飞船增援 (${reinforceOpts.length} 支在场)</strong>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="font-size:10px;padding:2px 6px"
                  data-board-req-camp="${escapeHtml(bc.campaign_id)}"
                  data-board-req-ship="${escapeHtml(bc.target_ship_id)}"
                  data-board-req-side="${viewerIsAttacker ? 'attacker' : 'defender'}">
                  📡 广播求援(邻星舰队驰援)
                </button>
              </div>
              ${reinforceOpts.length === 0 ? `
                <div class="v2-muted" style="font-size:11px">同星系暂无可投送余兵外舰；可点右上广播召唤 1–2 跳外空闲友军驰援。</div>
              ` : `
                <div class="v2-col" style="gap:4px">
                  ${reinforceOpts.slice(0, 4).map((opt) => `
                    <div class="v2-between" style="font-size:11px;gap:6px;padding:4px 6px;border-radius:5px;background:rgba(0,0,0,0.28)">
                      <div>
                        <b>${escapeHtml(opt.fleet_name)}</b>${opt.is_ally ? ' <span class="v2-pill v2-pill-cyan" style="font-size:9px">盟军</span>' : ''}
                        <span class="v2-mono v2-muted"> · 载兵 ${fmtPersons(opt.available_heads)} · 预估近防战损 ${num(opt.est_pd_loss_pct)}%</span>
                      </div>
                      <button type="button" class="v2-btn v2-btn-sm v2-btn-amber"
                        data-board-wave-camp="${escapeHtml(bc.campaign_id)}"
                        data-board-wave-ship="${escapeHtml(bc.target_ship_id)}"
                        data-board-wave-fleet="${escapeHtml(opt.fleet_id)}"
                        data-board-wave-side="${escapeHtml(opt.side)}"
                        data-board-wave-heads="${Math.min(num(opt.available_heads, 1000), Math.max(500, num(opt.shuttle_cap_per_day, 1500)))}">
                        🚀 投送增援
                      </button>
                    </div>
                  `).join('')}
                </div>
              `}
            </div>
          </div>
        ` : ''}
      ` : `
        <div class="v2-between" style="margin-bottom:8px;flex-wrap:wrap;gap:6px">
          <span class="v2-muted" style="font-size:11.5px">
            三维多甲板舱室防御拓扑图：和平期平民可进入的商业街/居住城结构对外可见，核心舱段需间谍渗透或实战推进逐格揭露。
          </span>
          <div class="v2-row" style="gap:6px;font-size:10.5px;flex-wrap:wrap">
            <span class="v2-pill" style="border-color:#f87171;color:#fecaca">🔴 攻方常规点</span>
            <span class="v2-pill" style="border-color:#38bdf8;color:#bae6fd">🔵 守军常规点</span>
            <span class="v2-pill" style="border-color:#f59e0b;color:#fde68a">👑⚡☣ 精锐战团</span>
            <span class="v2-pill" style="border-color:#34d399;color:#a7f3d0">🚪🔫💣 工事重武器</span>
          </div>
        </div>
        ${role === 'lord' && entry?.id ? `
          <div class="v2-stage-glass" style="padding:7px 10px;margin-bottom:8px;border:1px solid rgba(56,189,248,0.34)">
            <div class="v2-between" style="flex-wrap:wrap;gap:6px">
              <strong style="font-size:11px;color:#bae6fd">🛡 本舰常备跳帮防御方案（战前预置）</strong>
              <div class="v2-row" style="gap:4px;flex-wrap:wrap">
                <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="font-size:10px;padding:2px 6px"
                  data-board-doc-ship="${escapeHtml(entry.id)}" data-board-doc-ext-def="point_defense_screen" data-board-doc-int-def="bulkhead_hold">🔫 近防火网 + 🚪 隔舱死守</button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="font-size:10px;padding:2px 6px"
                  data-board-doc-ship="${escapeHtml(entry.id)}" data-board-doc-ext-def="point_defense_screen" data-board-doc-int-def="counter_sortie">🔫 近防火网 + ⚔ 反击清廊</button>
                <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="font-size:10px;padding:2px 6px"
                  data-board-doc-ship="${escapeHtml(entry.id)}" data-board-doc-ext-def="escort_intercept" data-board-doc-int-def="bulkhead_hold">✈ 护航截击 + 🚪 隔舱死守</button>
              </div>
            </div>
          </div>
        ` : ''}
      `}

      ${use3dSvg ? `
        <div style="display:grid;grid-template-columns:minmax(260px,1fr) 220px;gap:10px;margin-bottom:10px;padding:10px;border-radius:10px;background:rgba(9,14,26,0.72);border:1px solid rgba(248,113,113,0.34)">
          <div>
            ${renderMultiDeckBlueprintSvg({
              geometry: deckGeo,
              layout: deckRt?.layout || null,
              evaluation: null,
              runtime: deckRt,
              boarding: bc,
              activeDeckZ: st.deckZ,
              activeDomain: 'inspect',
              activeFilter: bc ? 'boarding' : 'damage',
              selectedCellId: st.cellId >= 0 ? st.cellId : null,
              interactive: true,
              idPrefix: `brd-${role}`,
            })}
          </div>
          <div class="v2-col" style="gap:8px">
            ${renderDeckElevatorHtml({
              geometry: deckGeo,
              activeDeckZ: st.deckZ,
              runtime: deckRt,
              boarding: bc,
              roleTag: `cutaway-${role}`,
            })}
            <div class="v2-card" style="padding:8px;background:rgba(15,23,42,0.72);font-size:10.5px">
              <strong style="color:#fde68a">图例说明</strong>
              <div class="v2-col" style="gap:3px;margin-top:4px;color:#cbd5e1">
                <div>🔴/🔵 彩色圆点 = 攻/守常规兵力</div>
                <div>👑⚡☣🐗💎⚙☠ = 精锐战团图标</div>
                <div>🚪防爆门 · 🔫机枪塔(⚡断电) · 💣重炮</div>
                <div>? 灰色斜纹 = 战争迷雾未侦明</div>
                <div>⚠ 虚线框 = 改装后过期旧情报</div>
              </div>
            </div>
          </div>
        </div>
      ` : `
        <div style="display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px;margin-bottom:8px">
          <div class="v2-mono v2-muted" style="text-align:center;font-size:11px">◀ 左舷外圈 (Port)</div>
          <div class="v2-mono v2-muted" style="text-align:center;font-size:11px">▲ 中轴主龙骨 (Spine)</div>
          <div class="v2-mono v2-muted" style="text-align:center;font-size:11px">右舷外圈 (Starboard) ▶</div>
          ${mainDeckCells.map((cell) => renderCutawayCellTile(cell, role, entry.id, activeCell?.cell_id ?? -1)).join('')}
        </div>

        ${deepCoreCell ? `
          <div style="max-width:420px;margin:0 auto 10px auto">
            <div class="v2-mono v2-muted" style="text-align:center;font-size:10.5px;margin-bottom:4px">▼ 泰坦深层主龙骨核心装甲井</div>
            ${renderCutawayCellTile(deepCoreCell, role, entry.id, activeCell?.cell_id ?? -1)}
          </div>
        ` : ''}
      `}

      ${activeCell ? `
        <div style="padding:8px 11px;border-radius:7px;background:rgba(15,23,42,0.72);border:1px solid rgba(148,163,184,0.24);margin-bottom:8px">
          <div class="v2-between" style="flex-wrap:wrap;gap:6px">
            <strong style="font-size:12px;color:#e0f2fe">
              🔍 选中舱段战术检视：${escapeHtml(activeCell.coord_label_zh)} · ${escapeHtml(activeCell.fitout_label_zh)}
            </strong>
            <div class="v2-row v2-mono" style="gap:8px;font-size:11px;flex-wrap:wrap">
              <span>毛坯结构：<b>${escapeHtml(activeCell.shell_label_zh)}</b></span>
              <span>敌军推进速度倍率：<b>${fmtMultFromBp(activeCell.advance_rate_bp)}</b></span>
              <span>守军掩体战力倍率：<b class="v2-good">${fmtMultFromBp(activeCell.defender_combat_mult_bp)}</b></span>
              ${activeCell.is_hospital ? '<span class="v2-pill v2-pill-good">战地医院 -40% 死亡率</span>' : ''}
              ${activeCell.is_depressurized ? '<span class="v2-pill v2-pill-danger">整舱破口失压</span>' : ''}
              ${activeCell.hazard_label_zh ? `<span class="v2-pill v2-pill-warn">☣ 环境伤害：${escapeHtml(activeCell.hazard_label_zh)} (${(num(activeCell.hazard_loss_bp) / 100).toFixed(1)}%/日)</span>` : ''}
              ${activeCell.breach_openness_pct != null ? `<span class="v2-pill ${num(activeCell.breach_openness_pct) > 0 ? 'v2-pill-good' : 'v2-pill-danger'}">⚡ 体壁破口开度 ${num(activeCell.breach_openness_pct)}%</span>` : ''}
              ${activeCell.has_sample_carrier ? '<span class="v2-pill v2-pill-gold">🧬 活体/圣柜样本携行中</span>' : ''}
            </div>
          </div>
        </div>
      ` : ''}

      ${bc && Array.isArray(bc.recent_corridor_events) && bc.recent_corridor_events.length > 0 ? `
        <div style="padding:8px 10px;border-radius:7px;background:rgba(0,0,0,0.28);font-size:11px" class="v2-mono">
          <strong style="color:#fde68a">📡 舰内走廊实时战报：</strong>
          <div class="v2-col" style="gap:3px;margin-top:4px">
            ${bc.recent_corridor_events.slice(-5).map((ev) => `<div style="color:#e2e8f0">• ${escapeHtml(ev)}</div>`).join('')}
          </div>
        </div>
      ` : ''}
    </div>
  `;
}

function fmtDeltaPair(before, after, unit = '') {
  const b = num(before, 0);
  const a = num(after, 0);
  const d = a - b;
  const cls = d > 0 ? 'v2-good' : d < 0 ? 'v2-danger' : 'v2-muted';
  const sign = d > 0 ? '+' : '';
  return `<span>${fmtCr(b, 0)}${unit} ➔ <b class="${cls}">${fmtCr(a, 0)}${unit} (${sign}${fmtCr(d, 0)})</b></span>`;
}

function renderTab5InteriorFitOutRefit(entry, role, st) {
  const ir = entry.interiorRefit;
  if (!ir) {
    return `
      <div class="v2-empty" data-morph-key="cut-t5-empty-${role}-${escapeHtml(entry.id)}">
        该舰当前非积木毛坯×内饰架构（或为敌方目标舰），暂不支持在港模块化换装内饰。通过「积木毛坯×装修设计台」下水的新一代中大型/泰坦舰可在百年服役期内随时停港切换内饰用途。
      </div>
    `;
  }

  const presets = Array.isArray(ir.presets) ? ir.presets : [];
  const blocks = Array.isArray(ir.blocks) ? ir.blocks : [];
  const draftMap = st.refitDraft instanceof Map ? st.refitDraft : new Map();
  const pv = st.refitFresh?.() && st.refitPreview && st.refitPreview.ship_id === entry.id ? st.refitPreview : null;

  return `
    <div data-morph-key="cut-t5-${role}-${escapeHtml(entry.id)}">
      <div style="padding:10px 12px;border-radius:8px;background:rgba(14,116,144,0.20);border:1px solid rgba(56,189,248,0.45);margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:4px">
          <strong style="color:#bae6fd;font-size:13.5px">🔧 ${escapeHtml(ir.refit_mode_label_zh)}</strong>
          <div class="v2-row" style="gap:6px;flex-wrap:wrap">
            <span class="v2-pill v2-pill-cyan">当前定位：${escapeHtml(ir.current_class_name)}</span>
            <span class="v2-pill ${ir.can_refit_now ? 'v2-pill-good' : 'v2-pill-danger'}">${ir.can_refit_now ? '✓ 在港可原地秒改' : '⛔ 暂不可改装'}</span>
          </div>
        </div>
        <div class="v2-muted" style="font-size:11.5px">${escapeHtml(ir.refit_mode_note_zh)}</div>
        ${ir.block_reason_zh ? `<div class="v2-danger" style="font-size:11.5px;margin-top:4px">⚠ ${escapeHtml(ir.block_reason_zh)}</div>` : ''}
      </div>

      <!-- One-Click Auto-Calculated Role Conversion Presets -->
      <div style="margin-bottom:10px">
        <div class="v2-between" style="margin-bottom:6px;flex-wrap:wrap;gap:6px">
          <strong style="font-size:13px;color:#fde68a">⚡ 一键整船内饰转职方案（Rust 全自动核价与差值计算 · 零手算）</strong>
          <span class="v2-muted" style="font-size:11px">支付账户：${escapeHtml(ir.payer_label_zh)}</span>
        </div>
        ${presets.length === 0 ? `
          <div class="v2-empty" style="padding:10px">该舰现有锁定毛坯骨架下的舱段已处于最简配置，或暂无可一键切换的差异化内饰预设。</div>
        ` : `
          <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(205px,1fr));gap:8px">
            ${presets.map((pr) => `
              <div class="v2-stage-glass" data-morph-key="cut-refit-pre-${role}-${escapeHtml(entry.id)}-${escapeHtml(pr.preset_id)}" style="padding:9px 11px;display:flex;flex-direction:column;justify-content:space-between;gap:6px;border:1px solid rgba(56,189,248,0.34)">
                <div>
                  <div class="v2-between" style="gap:6px">
                    <strong style="color:#f6e3b4;font-size:13px">${escapeHtml(pr.label_zh)}</strong>
                    <span class="v2-pill ${pr.can_afford ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">${fmtCr(pr.total_price_cr, 0)} Cr</span>
                  </div>
                  <div class="v2-muted" style="font-size:11px;margin-top:3px">${escapeHtml(pr.summary_zh)}</div>
                  <div class="v2-row v2-mono" style="gap:5px;margin-top:5px;flex-wrap:wrap;font-size:10.5px">
                    <span class="v2-pill">改 ${num(pr.changed_blocks)}/${num(pr.total_blocks)} 舱 (${(num(pr.refit_ratio_bp) / 100).toFixed(1)}%)</span>
                    <span class="v2-pill v2-pill-cyan">➔ ${escapeHtml(pr.after_class_name)}</span>
                    ${num(pr.onboard_saved_cr) > 0 ? `<span class="v2-pill v2-pill-good">随舰自产省 ${fmtCr(pr.onboard_saved_cr, 0)} Cr</span>` : ''}
                  </div>
                  <div class="v2-mono" style="font-size:11px;color:#6ee7b7;margin-top:5px">
                    Δ ${escapeHtml(pr.delta_summary_zh)}
                  </div>
                </div>
                <button
                  type="button"
                  class="v2-btn v2-btn-sm ${pr.can_afford && ir.can_refit_now ? 'v2-btn-primary' : ''}"
                  ${!pr.can_afford || !ir.can_refit_now ? 'disabled' : ''}
                  data-cutaway-apply-preset-ship="${escapeHtml(entry.id)}"
                  data-cutaway-apply-preset-json="${escapeHtml(JSON.stringify(pr.cell_fitouts || {}))}"
                >
                  ${!ir.can_refit_now ? '需先停泊安全港' : pr.can_afford ? `⚡ 一键按此内饰换装 (${fmtCr(pr.total_price_cr, 0)} Cr)` : '资金不足'}
                </button>
              </div>
            `).join('')}
          </div>
        `}
      </div>

      <!-- Collapsible Fine-Grained Per-Cell Interior Customization with Live Rust Preview -->
      <details class="v2-fold" data-morph-key="cut-refit-custom-${role}-${escapeHtml(entry.id)}" ${(draftMap.size > 0 || pv || st.refitPreviewLoading) ? 'open' : ''}>
        <summary>
          <strong>🛠 精细自选单舱段内饰微调（锁毛坯骨架 · 实时 Rust 差量核价预演）</strong>
          <span class="v2-fold-chevron"></span>
        </summary>
        <div class="v2-fold-body">
          <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:7px;margin-bottom:9px">
            ${blocks.map((blk) => {
              const cid = num(blk.anchor_cell);
              const curVal = draftMap.has(cid) ? draftMap.get(cid) : (blk.current_fitout || '');
              const compat = Array.isArray(blk.compatible_fitouts) ? blk.compatible_fitouts : [];
              return `
                <div style="padding:7px 9px;border-radius:6px;background:rgba(15,23,42,0.58);border:1px solid ${draftMap.has(cid) ? '#38bdf8' : 'rgba(148,163,184,0.22)'};font-size:11.5px">
                  <div class="v2-between" style="margin-bottom:4px">
                    <strong>舱段 #${cid} (${num(blk.span_rows)}×${num(blk.span_cols)})</strong>
                    <span class="v2-pill" style="font-size:10px">${escapeHtml(blk.shell_label_zh)}</span>
                  </div>
                  ${blk.locked_core ? `
                    <div class="v2-muted" style="font-size:11px">🔒 核心结构舱：${escapeHtml(blk.current_fitout_label_zh)}</div>
                  ` : `
                    <select
                      class="v2-select"
                      style="width:100%;font-size:11.5px"
                      data-cutaway-refit-cell="${cid}"
                      data-cutaway-refit-ship="${escapeHtml(entry.id)}"
                      data-cutaway-refit-role="${role}"
                    >
                      ${compat.map(([k, lbl]) => `
                        <option value="${escapeHtml(k)}" ${curVal === k ? 'selected' : ''}>${escapeHtml(lbl)}</option>
                      `).join('')}
                    </select>
                  `}
                </div>
              `;
            }).join('')}
          </div>

          ${st.refitPreviewLoading ? '<div class="v2-muted" style="font-size:11.5px">⏳ 正在验算舱室改装费用与工期...</div>' : ''}

          ${pv && pv.ok ? `
            <div style="padding:9px 11px;border-radius:7px;background:rgba(15,23,42,0.78);border:1px solid ${pv.valid && pv.can_afford ? 'rgba(52,211,153,0.5)' : 'rgba(248,113,113,0.5)'};margin-bottom:8px">
              <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:5px">
                <strong style="color:#fde68a;font-size:12.5px">
                  📐 实时改装预演：【${escapeHtml(pv.prev_class_name)}】➔【${escapeHtml(pv.next_class_name)}】
                </strong>
                <span class="v2-pill ${pv.can_afford ? 'v2-pill-good' : 'v2-pill-danger'} v2-mono">
                  净报价 ${fmtCr(pv.total_payer_price_cr, 0)} Cr（余额 ${fmtCr(pv.payer_balance_cr, 0)} Cr）
                </span>
              </div>
              <div class="v2-grid-3 v2-mono" style="gap:6px;font-size:11px">
                <div>火力：${fmtDeltaPair(pv.firepower_before, pv.firepower_after)}</div>
                <div>护甲：${fmtDeltaPair(pv.armor_before, pv.armor_after)}</div>
                <div>Δv 航程：${fmtDeltaPair(pv.delta_v_before, pv.delta_v_after)}</div>
                <div>货舱容积：${fmtDeltaPair(pv.cargo_cap_before, pv.cargo_cap_after)}</div>
                <div>陆战载员：${fmtDeltaPair(pv.marine_cap_before, pv.marine_cap_after, '人')}</div>
                <div>靠港商街：${fmtDeltaPair(pv.commercial_income_before_cr, pv.commercial_income_after_cr, 'Cr')}</div>
              </div>
              ${Array.isArray(pv.validation_errors) && pv.validation_errors.length > 0 ? `
                <div class="v2-danger" style="font-size:11px;margin-top:5px">⚠ ${escapeHtml(pv.validation_errors.join('；'))}</div>
              ` : ''}
            </div>
          ` : ''}

          <div class="v2-between" style="flex-wrap:wrap;gap:8px">
            <span class="v2-muted" style="font-size:11px">已修改 ${draftMap.size} 处舱段内饰（仅换兼容内部模块，毛坯骨架不变）</span>
            <button
              type="button"
              class="v2-btn v2-btn-sm v2-btn-good"
              ${draftMap.size === 0 || !ir.can_refit_now || (pv && (!pv.valid || !pv.can_afford)) ? 'disabled' : ''}
              data-cutaway-exec-custom-refit="${escapeHtml(entry.id)}"
              data-cutaway-refit-role="${role}"
            >
              ⚡ 确认执行自定义内饰改装 (${draftMap.size} 舱段${pv?.ok ? ` · ${fmtCr(pv.total_payer_price_cr, 0)} Cr` : ''})
            </button>
          </div>
        </div>
      </details>
    </div>
  `;
}

function renderTab4SeaTrialAndChronicle(entry, role) {
  const cut = entry.cutaway;
  const st = cut?.sea_trial_lineage;
  const chronicles = entry.chronicles || [];

  return `
    <div data-morph-key="cut-t4-${role}-${escapeHtml(entry.id)}">
      ${cut?.is_captured_foreign_prize ? `
        <div style="padding:10px 12px;border-radius:8px;background:rgba(14,116,144,0.22);border:1px solid rgba(56,189,248,0.45);margin-bottom:10px">
          <div class="v2-between" style="flex-wrap:wrap;gap:8px">
            <div>
              <strong style="color:#bae6fd;font-size:13px">🏆 跳帮俘获外国主力战利舰 · 独门技术逆向工程台</strong>
              <div class="v2-muted" style="font-size:11px;margin-top:2px">
                ${cut.already_reverse_engineered
                  ? '该战利舰已完成非破坏性外国备件拆解与架构测绘，完整船壳保留在册继续服役。'
                  : cut.docked_at_friendly_port
                    ? '战利舰已停靠本国安全星港/船坞！工程院可登舰执行非破坏性备件拆解测绘（不销毁船壳），直接斩获科研前沿突破与物理拟合精度。'
                    : '请先将战利舰编队拖回本国安全运营星港或总装船坞星系停靠，即可解锁外国技术逆向测绘。'}
              </div>
            </div>
            ${cut.can_reverse_engineer ? `
              <button
                type="button"
                class="v2-btn v2-btn-sm v2-btn-primary"
                data-cutaway-reverse-eng="${escapeHtml(entry.id)}"
              >
                🔬 逆向解析外国独门部件
              </button>
            ` : `
              <span class="v2-pill">${cut.already_reverse_engineered ? '✓ 已完成逆向解析' : '待回本国星港'}</span>
            `}
          </div>
        </div>
      ` : ''}

      ${st ? `
        <div class="v2-grid-2" style="gap:10px;margin-bottom:10px">
          <div class="v2-bay-card" style="background:rgba(15,23,42,0.56)">
            <strong style="color:#fde68a;font-size:12.5px">⚓ 船体谱系与百年主龙骨档案 (ShipOriginV2)</strong>
            <div class="v2-col v2-mono" style="gap:4px;font-size:11.5px;margin-top:6px">
              <div class="v2-between"><span>船体终身铭牌编号：</span><b>${escapeHtml(st.hull_serial)} (${escapeHtml(st.block_label)})</b></div>
              <div class="v2-between"><span>铺设主龙骨日期：</span><b>第 ${num(st.keel_laid_day)} 日</b></div>
              <div class="v2-between"><span>竣工入列服役日期：</span><b>第 ${num(st.commissioned_day)} 日</b></div>
              <div class="v2-between"><span>累计在役舰龄：</span><b class="v2-cyan">${escapeHtml(st.age_years_label_zh)}</b></div>
            </div>
          </div>
          <div class="v2-bay-card" style="background:rgba(15,23,42,0.56)">
            <strong style="color:#7dd3fc;font-size:12.5px">📐 原型机海试实测校准与现代化大改记录</strong>
            <div class="v2-col v2-mono" style="gap:4px;font-size:11.5px;margin-top:6px">
              <div class="v2-between"><span>技术流派签名：</span><b>${escapeHtml(st.tech_family_key || '标准制式总装族')}</b></div>
              <div class="v2-between"><span>海试定型结论：</span><b>${escapeHtml(st.sea_trial_outcome_label || '批产列装舰')}</b></div>
              ${st.composite_perf_delta_bp != null ? `
                <div class="v2-between"><span>海试实测综合性能偏差：</span><b>${fmtSignedBp(st.composite_perf_delta_bp)}</b></div>
              ` : ''}
              ${st.real_cost_delta_bp != null ? `
                <div class="v2-between"><span>海试真实造价核定偏差：</span><b>${fmtSignedBp(st.real_cost_delta_bp)}</b></div>
              ` : ''}
              ${st.active_refit_label ? `
                <div class="v2-between"><span>当前在坞改装：</span><b class="v2-good">${escapeHtml(st.active_refit_label)}</b></div>
              ` : ''}
            </div>
          </div>
        </div>
      ` : ''}

      <div style="padding:9px 11px;border-radius:8px;background:rgba(15,23,42,0.62);border:1px solid rgba(148,163,184,0.22)">
        <strong style="font-size:12.5px;color:#e2e8f0">📜 终身舰历大事记 (Ship Chronicles · ${chronicles.length} 条)</strong>
        ${chronicles.length === 0 ? `
          <div class="v2-muted" style="font-size:11.5px;margin-top:6px">该舰入列以来航行平稳，尚无重大海战、跳帮夺舰或跨代大改大事记。</div>
        ` : `
          <div class="v2-col v2-mono" style="gap:5px;margin-top:7px;font-size:11.5px">
            ${chronicles.map((line, idx) => `
              <div data-morph-key="cut-chron-${escapeHtml(entry.id)}-${idx}" style="padding:5px 8px;border-radius:5px;background:rgba(0,0,0,0.28);border-left:2px solid #38bdf8">
                ${escapeHtml(line)}
              </div>
            `).join('')}
          </div>
        `}
      </div>
    </div>
  `;
}

function renderShipCutawayCoreHtml(view, role) {
  const entries = collectCutawayEntries(view, role);
  const boardingTargets = role === 'lord' && Array.isArray(view?.military?.boarding_targets)
    ? view.military.boarding_targets
    : [];

  if (entries.length === 0 && boardingTargets.length === 0) {
    return '';
  }

  const st = uiState[role] || uiState.lord;
  if (entries.length > 0 && !entries.some((e) => e.id === st.shipId)) {
    st.shipId = entries[0].id;
  }
  let activeEntry = entries.find((e) => e.id === st.shipId) || entries[0];
  if (st.tab === 'refit' && activeEntry && !activeEntry.interiorRefit) {
    const firstRefittable = entries.find((e) => Boolean(e.interiorRefit));
    if (firstRefittable) {
      st.shipId = firstRefittable.id;
      activeEntry = firstRefittable;
    }
  }
  if (activeEntry?.boarding && st.tab !== 'boarding' && activeEntry.isEnemyBoardedTarget) {
    st.tab = 'boarding';
  }

  return `
    <div class="v2-card" data-morph-key="ship-cutaway-4tab-${role}" style="margin-top:12px;border-color:rgba(248,113,113,0.38)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
        <div>
          <strong style="font-size:15px;color:#fef2f2">⚔ 巨舰内部「太空城市 &amp; 跳帮巷战 &amp; 内饰改装」五页签立体剖面台</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            同一张积木骨架实时驱动：百万在舰人口与战俘收容 · 五大部位损管 · 逐格红蓝走廊巷战 · 非龙骨在港内饰改装 · 海试校准与百年终身舰历
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          ${Array.isArray(view?.military?.active_boardings) && view.military.active_boardings.length > 0
            ? `<span class="v2-pill v2-pill-danger">🔥 活跃跳帮战 ×${view.military.active_boardings.length}</span>`
            : '<span class="v2-pill v2-pill-cyan">立体剖面遥测在线</span>'}
          ${boardingTargets.length > 0
            ? `<span class="v2-pill v2-pill-warn">🎯 可跳帮敌舰 ×${boardingTargets.length}</span>`
            : ''}
        </div>
      </div>

      ${entries.length > 0 ? `
        <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-bottom:9px">
          ${entries.map((e) => {
            const isSel = activeEntry && e.id === activeEntry.id;
            const tag = e.boarding
              ? '⚔ 巷战中'
              : e.cutaway?.is_captured_foreign_prize
                ? '🏆 战利舰'
                : e.interiorRefit
                  ? '🔧 可改内饰'
                  : '';
            return `
              <button
                type="button"
                class="v2-btn v2-btn-sm ${isSel ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                data-cutaway-ship="${escapeHtml(e.id)}"
                data-cutaway-role="${role}"
                data-morph-key="cut-pick-${role}-${escapeHtml(e.id)}"
              >
                ⚓ ${escapeHtml(e.name)} ${tag ? `· ${tag}` : ''}
              </button>
            `;
          }).join('')}
        </div>

        <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-bottom:10px;padding-bottom:8px;border-bottom:1px solid rgba(148,163,184,0.2)">
          ${TAB_DEFS.map((tb) => {
            const active = st.tab === tb.id;
            return `
              <button
                type="button"
                class="v2-btn v2-btn-sm ${active ? 'v2-btn-primary' : 'v2-btn-ghost'}"
                data-cutaway-tab="${tb.id}"
                data-cutaway-role="${role}"
                data-morph-key="cut-tab-${role}-${tb.id}"
              >
                ${tb.icon} ${escapeHtml(tb.label)}
              </button>
            `;
          }).join('')}
        </div>

        ${st.tab === 'city'
          ? renderTab1SpaceCityAndPrisoners(activeEntry, role)
          : st.tab === 'damage'
            ? renderTab2RegionalDamageAndKeel(view, activeEntry, role)
            : st.tab === 'refit'
              ? renderTab5InteriorFitOutRefit(activeEntry, role, st)
              : st.tab === 'chronicle'
                ? renderTab4SeaTrialAndChronicle(activeEntry, role)
                : renderTab3BoardingCorridorCutaway(view, activeEntry, role, st)}
      ` : ''}
    </div>
  `;
}

export function selectedLordShipId() {
  return uiState.lord.shipId;
}

function clearRefit(st) {
  st.requestId = (st.requestId || 0) + 1;
  st.refitDraft = new Map();
  st.refitPreview = null;
  st.refitPreviewLoading = false;
}

function chooseShip(st, shipId) {
  clearRefit(st);
  st.shipId = shipId;
  st.cellId = -1;
  st.deckZ = 0;
  if (st === uiState.lord) st.tab = 'interior';
}

function renderQuote(entry, st) {
  if (!st.refitDraft.size) return '';
  const pv = st.refitFresh?.() ? st.refitPreview : null;
  const ready = pv?.ok && pv.valid && pv.can_afford && entry.interiorRefit.can_refit_now;
  const pair = (label, k) => `<div><span>${label}</span><b>${pv[k + '_before']} → ${pv[k + '_after']}</b></div>`;
  return `<section class="refit-bill" aria-live="polite">
    ${st.refitPreviewLoading ? '船厂核价中…' : pv?.ok ? `
      <strong>改装费用 · ${pv.total_payer_price_cr} Cr</strong>
      <div class="refit-pairs">${pair('火力', 'firepower')}${pair('装甲', 'armor')}${pair('Δv × 1,000', 'delta_v')}
        ${pair('工作人员', 'staff_required')}${pair('陆战床位', 'marine_capacity')}${pair('居住床位', 'civilian_capacity')}</div>
      ${!pv.can_afford ? '<span class="v2-danger">国库余额不足</span>' : ''}
      ${escapeHtml(pv.validation_errors.join(' · '))}` : escapeHtml(pv?.error_zh || '未取得船厂报价')}
    <div class="fleet-pills"><button type="button" class="v2-btn v2-btn-primary" data-cutaway-exec-custom-refit="${escapeHtml(entry.id)}" ${ready ? '' : 'disabled'}>🔧 确认改装内饰</button>
    <button type="button" class="v2-btn" data-reset-refit>↺ 重置草稿</button></div>
  </section>`;
}

function renderCellInspector(entry, cell, block, st) {
  if (!cell) return '';
  const ir = entry.interiorRefit;
  const editable = block && !block.locked_core;
  const draft = st.refitDraft.get(block?.anchor_cell);
  return `<section class="studio-panel" data-morph-key="cell-${cell.cell_id}">
    <div class="v2-between"><span class="studio-label">选中舱室 · 内饰改装</span>
      <span class="v2-pill ${editable ? 'v2-pill-cyan' : ''}">${editable ? '✎ 可自由改装内饰' : '🔒 核心龙骨锁定'}</span></div>
    <h3>${escapeHtml(cell.fitout_label_zh)} <small>＃${cell.cell_id} · ${escapeHtml(cell.coord_label_zh)}</small></h3>
    <div>本舱需工作人员 <b>${cell.staff_required_persons}</b> 人 · 当前配员 <b>${cell.staff_assigned_persons}</b> 人</div>
    ${cell.embark_role_zh ? `<div>${escapeHtml(cell.embark_role_zh)} · ${cell.embark_assigned_persons} / ${cell.embark_capacity_persons} 人</div>` : ''}
    ${!editable ? `<div class="v2-muted">${escapeHtml(block?.lock_reason_zh || '此处没有可更换的内饰')}</div>`
      : !ir.can_refit_now ? escapeHtml(ir.block_reason_zh)
      : `<div class="fitout-picks">${block.compatible_fitouts.map(([kind, label]) => {
        const installed = block.current_fitout === kind;
        const art = fitoutVisual(kind);
        return `<button type="button" data-studio-fitout="${escapeHtml(kind)}" data-anchor="${block.anchor_cell}"
          ${installed ? 'disabled' : ''} aria-pressed="${draft === kind}" title="${escapeHtml(label)}">
          ${art?.img ? `<img decoding="sync" src="${art.img}" alt="">` : ''}
          <span>${installed ? '✓ ' : ''}${escapeHtml(art?.short || label)}</span></button>`;
      }).join('')}</div>${renderQuote(entry, st)}`}
  </section>`;
}

function renderWatch(entry, crewDrafts, peace) {
  const c = entry.cutaway;
  const id = escapeHtml(entry.id);
  const draft = crewDrafts.get(entry.id) ?? c.staff_assigned_total;
  const docked = c.docked_at_friendly_port && !entry.boarding;
  const disabled = docked ? '' : 'disabled';
  return `<section class="studio-panel" data-morph-key="watch-${id}">
    <div class="v2-between"><h3>⚙ 运转工作人员安排</h3><span>总需 ${c.staff_required_total} 人</span></div>
    <div class="fleet-pills"><span data-crew-val="${id}">${draft}/${c.staff_required_total}</span>
      <input class="v2-range" type="range" min="0" max="${c.staff_required_total}" step="1" value="${draft}"
        data-crew-slider="${id}" data-nom="${c.staff_required_total}" aria-label="全舰工作人员编制" ${disabled}></div>
    <div class="fleet-pills">
      <button class="v2-btn v2-btn-sm" data-crew-preset="${c.staff_half_persons}" ${disabled}>50% 值守</button>
      <button class="v2-btn v2-btn-sm" data-crew-preset="${c.staff_required_total}" ${disabled}>100% 满编</button>
      <button class="v2-btn v2-btn-sm v2-btn-primary" data-apply-crew="${id}" ${disabled}>确认调配</button>
    </div>
    <div class="v2-muted">${docked ? '星港预备役调入或归还，按各舱需求自动分配。' : '停靠安全的友方星港后可调配。'}</div>
    <details class="v2-fold" data-fold-key="roster-${id}" data-morph-key="roster-${id}"><summary>各舱值守清单 · ${c.cells.length} 格</summary>
      <div class="v2-fold-body">${c.cells.map(v => `<div class="v2-between"><span>#${v.cell_id} · ${escapeHtml(v.fitout_label_zh)}</span>
        <b>${v.staff_assigned_persons} / ${v.staff_required_persons}</b></div>`).join('')}</div></details>
    ${c.marine_capacity_total || c.marine_persons ? `<h3>🪖 陆军登舰安排 · ${c.marine_persons} / ${c.marine_capacity_total}</h3>
      ${c.embark_options.map(o => `<button class="v2-btn" data-embark-local="${id}" data-planet="${escapeHtml(o.planet_id)}" data-unit="${escapeHtml(o.unit_kind)}" data-heads="${o.heads}">
      ${escapeHtml(o.planet_name)} · ${escapeHtml(o.unit_label_zh)} ${o.available} 人 · 登舰 ${o.heads} 人</button>`).join('') ||
      (c.marine_persons >= c.marine_capacity_total ? '兵营已满' : '<button class="v2-btn" data-lord-subtab="army">本地暂无可用驻军 · 前往整编</button>')}` : ''}
    ${peace || entry.spaceCity ? `<div class="fleet-pills">${entry.spaceCity ? '<button class="v2-btn" data-cutaway-tab="city">🏙 驻舰平民与舰城设置</button>' : ''}
      ${peace ? `<button class="v2-btn" data-peace-ship="${id}">平战运营 · ${escapeHtml(peace.mode_label_zh)}</button>` : ''}</div>` : ''}
  </section>`;
}

function renderStaffingStudio(view, entry, st, crewDrafts) {
  const c = entry.cutaway, layout = entry.deckRuntime?.layout;
  const geo = view.deck_geometries[layout?.chassis || c.chassis_tier];
  const byCell = new Map();
  for (const b of entry.interiorRefit?.blocks || []) {
    for (const cid of b.covered_cells || [b.anchor_cell]) byCell.set(cid, b);
  }
  const visible = new Set(c.cells.map(v => v.cell_id));
  const decks = geo.decks.filter(d => geo.cells.some(v => v.z === d.z && visible.has(v.cell_id)));
  const deck = decks.find(d => d.z === st.deckZ) || decks[0];
  if (!deck) return '<div class="v2-empty">暂无可查阅甲板</div>';
  st.deckZ = deck.z;
  const cells = geo.cells.filter(v => v.z === st.deckZ && visible.has(v.cell_id));
  const pick = cells.find(v => v.cell_id === st.cellId) || cells.find(v => byCell.get(v.cell_id)?.locked_core === false) || cells[0];
  st.cellId = pick.cell_id;
  const cell = c.cells.find(v => v.cell_id === st.cellId);
  const peace = view.military.peacetime_ops?.ships?.find(v => v.ship_id === entry.id);
  return `<div class="studio-columns">
    <div class="studio-dock">
      <div class="fleet-pills"><span class="studio-label">分层甲板</span>${decks.map(d =>
        `<button class="v2-btn v2-btn-sm" aria-pressed="${d.z === st.deckZ}" data-deck-select-z="${d.z}" data-deck-role="cutaway-lord">${escapeHtml(d.code)}</button>`).join('')}
        <span class="v2-muted">✎ 可改装　🔒 固定舱</span></div>
      ${renderMultiDeckBlueprintSvg({ geometry: geo, layout, runtime: entry.deckRuntime, staffing: c.cells, byCell,
        activeDomain: 'refit', activeDeckZ: st.deckZ, selectedCellId: st.cellId, idPrefix: 'watch' })}
    </div>
    <aside>${renderCellInspector(entry, cell, byCell.get(st.cellId), st)}${renderWatch(entry, crewDrafts, peace)}</aside>
  </div>`;
}

export function renderLordShipCutawayTabsHtml(view, crewDrafts) {
  const st = uiState.lord;
  const entries = collectCutawayEntries(view, 'lord');
  if (st.room !== view.room_id || !entries.some(e => e.id === st.shipId)) {
    st.room = view.room_id;
    chooseShip(st, view.military.ships[0]?.id || entries[0]?.id);
  }
  const entry = entries.find(e => e.id === st.shipId);
  if (!entry) return '';
  const c = entry.cutaway;
  const berth = (label, n, cap) => `<span class="${n > cap ? 'v2-warn' : ''}">${label} <b>${n} / ${cap}</b> ${n > cap ? '超额搭载' : ''}</span>
    ${cap ? `<progress aria-label="${label}" max="${cap}" value="${n}"></progress>` : ''}`;
  const modes = [['interior', '🔧 内饰与配员'], ['damage', '🛡 战损与跳帮'], ['city', '🏙 舰城与履历']];
  if (!c) st.tab = 'damage';
  return `<section class="ship-studio" data-studio="${escapeHtml(entry.id)}" data-morph-key="studio-${escapeHtml(entry.id)}">
    <div class="studio-head"><div><div class="studio-label">皇家舰队　/　单舰剖面</div><h2>${escapeHtml(entry.name)}</h2></div>
      ${c ? `<div class="staff-meter"><strong>⚙ 全舰运转工作人员</strong>
        <div class="v2-between"><b>${c.staff_assigned_total} / ${c.staff_required_total}</b>
        <span class="${c.staff_fill_bp < 10000 ? 'v2-warn' : 'v2-good'}">${c.staff_fill_bp < 10000 ? '缺员 · ' : ''}${c.staff_fill_bp / 100}%</span></div>
        <progress max="10000" value="${c.staff_fill_bp}" aria-label="全舰配员率"></progress></div>
      <div class="berth-meter"><strong>🪖 额外搭载人员</strong>
        ${c.marine_capacity_total || c.civilian_capacity_total || c.marine_persons || c.civilian_persons ?
          berth('陆战登舰兵员', c.marine_persons, c.marine_capacity_total) + berth('驻舰平民 / 学者', c.civilian_persons, c.civilian_capacity_total)
          : '<span class="v2-muted">无额外搭载舱</span>'}
        ${c.passenger_persons ? `<span>另有旅客 ${c.passenger_persons} 人</span>` : ''}</div>` : ''}
    </div>
    <div class="fleet-pills studio-modes">${modes.map(([key, label]) =>
      `<button class="v2-btn" data-cutaway-tab="${key}" aria-pressed="${st.tab === key}" ${!c && key !== 'damage' ? 'disabled' : ''}>${label}</button>`).join('')}
      ${entries.filter(e => e.isEnemyBoardedTarget).map(e => `<button class="v2-btn" data-cutaway-ship="${escapeHtml(e.id)}">⚔ ${escapeHtml(e.name)}</button>`).join('')}
    </div>
    ${st.tab === 'damage' ? renderTab2RegionalDamageAndKeel(view, entry, 'lord') + renderTab3BoardingCorridorCutaway(view, entry, 'lord', st)
      : st.tab === 'city' ? renderTab1SpaceCityAndPrisoners(entry, 'lord') + renderTab4SeaTrialAndChronicle(entry, 'lord')
        + (entry.spaceCity ? renderLordSpaceCityInspectorHtml({ ...view, military: { ...view.military, ships: [entry.ship] } }) : '')
      : renderStaffingStudio(view, entry, st, crewDrafts)}
  </section>`;
}

export function renderCorpShipCutawayTabsHtml(view) {
  return renderShipCutawayCoreHtml(view, 'corp');
}

export function handleShipCutawayUiClick(btn, _stageEl, sendCmd, onLocalRerender, getRoomAuth) {
  const studio = btn?.closest('[data-studio]');
  if (studio) {
    const st = uiState.lord;
    if (btn.dataset.studioFitout) {
      st.refitDraft = new Map([[Number(btn.dataset.anchor), btn.dataset.studioFitout]]);
      fetchCutawayRefitPreview('lord', st.shipId, st.refitDraft, getRoomAuth, onLocalRerender);
      return true;
    }
    if (btn.dataset.deckCell != null || btn.hasAttribute('data-reset-refit')) {
      clearRefit(st);
      if (btn.dataset.deckCell != null) st.cellId = Number(btn.dataset.deckCell);
      onLocalRerender?.();
      if (btn.dataset.deckCell != null && window.matchMedia('(max-width: 980px)').matches) {
        studio.querySelector('.studio-panel')?.scrollIntoView({ block: 'nearest' });
      }
      return true;
    }
    if (btn.dataset.embarkLocal) {
      const d = btn.dataset;
      sendCmd({ type: 'embark_ground_forces', planet_id: d.planet, ship_id: d.embarkLocal, unit_kind: d.unit, heads: Number(d.heads) });
      return true;
    }
  }
  if (!btn) return false;

  if (btn.dataset.deckSelectZ !== undefined && btn.dataset.deckRole?.startsWith('cutaway-')) {
    const role = btn.dataset.deckRole.replace('cutaway-', '') || 'lord';
    const st = uiState[role] || uiState.lord;
    if (studio) clearRefit(st);
    st.deckZ = Number(btn.dataset.deckSelectZ);
    if (btn.dataset.cutawayFocusCell !== undefined) {
      st.cellId = Number(btn.dataset.cutawayFocusCell);
    }
    onLocalRerender?.();
    return true;
  }

  if (btn.dataset.cutawayShip) {
    const role = btn.dataset.cutawayRole || 'lord';
    const st = uiState[role] || uiState.lord;
    chooseShip(st, btn.dataset.cutawayShip);
    onLocalRerender?.();
    if (role === 'lord') _stageEl.querySelector('[data-studio]')?.scrollIntoView({ block: 'start' });
    return true;
  }

  if (btn.dataset.cutawayApplyPresetShip && btn.dataset.cutawayApplyPresetJson) {
    try {
      const cell_fitouts = JSON.parse(btn.dataset.cutawayApplyPresetJson);
      if (cell_fitouts && Object.keys(cell_fitouts).length > 0) {
        sendCmd?.({
          type: 'refit_ship_interior_fit_out',
          ship_id: btn.dataset.cutawayApplyPresetShip,
          cell_fitouts,
        });
      }
    } catch {}
    return true;
  }

  if (btn.dataset.cutawayExecCustomRefit) {
    const role = btn.dataset.cutawayRefitRole || 'lord';
    const st = uiState[role] || uiState.lord;
    const shipId = btn.dataset.cutawayExecCustomRefit;
    if (studio && (!st.refitFresh?.() || shipId !== st.shipId || !st.refitPreview?.valid || !st.refitPreview.can_afford)) return true;
    if (st.refitDraft instanceof Map && st.refitDraft.size > 0) {
      const cell_fitouts = {};
      for (const [k, v] of st.refitDraft.entries()) {
        cell_fitouts[String(k)] = v;
      }
      sendCmd?.({
        type: 'refit_ship_interior_fit_out',
        ship_id: shipId,
        cell_fitouts,
      });
      st.refitDraft = new Map();
      st.refitPreview = null;
      onLocalRerender?.();
    }
    return true;
  }

  if (btn.dataset.cutawayTab) {
    const role = btn.dataset.cutawayRole || 'lord';
    const st = uiState[role] || uiState.lord;
    if (studio) clearRefit(st);
    st.tab = btn.dataset.cutawayTab;
    onLocalRerender?.();
    return true;
  }

  if (btn.dataset.cutawayCell != null) {
    const role = btn.dataset.cutawayRole || 'lord';
    const st = uiState[role] || uiState.lord;
    st.cellId = num(btn.dataset.cutawayCell, 0);
    onLocalRerender?.();
    return true;
  }

  if (btn.dataset.launchBoardingFleet && btn.dataset.launchBoardingTarget) {
    sendCmd?.({
      type: 'launch_marine_boarding_assault',
      attacker_fleet_id: btn.dataset.launchBoardingFleet,
      target_ship_id: btn.dataset.launchBoardingTarget,
    });
    return true;
  }

  if (btn.dataset.infiltrateShip) {
    sendCmd?.({
      type: 'infiltrate_ship_intel',
      target_ship_id: btn.dataset.infiltrateShip,
      deep_core_probe: false,
    });
    return true;
  }

  if (btn.dataset.boardPlanCamp && btn.dataset.boardPlanShip && btn.dataset.boardPlanJson) {
    try {
      const mission_plan = JSON.parse(btn.dataset.boardPlanJson);
      sendCmd?.({
        type: 'set_boarding_mission_plan',
        campaign_id: btn.dataset.boardPlanCamp,
        target_ship_id: btn.dataset.boardPlanShip,
        mission_plan,
      });
    } catch {}
    return true;
  }

  if (btn.dataset.boardDocFleet) {
    sendCmd?.({
      type: 'set_ship_boarding_doctrine',
      fleet_id: btn.dataset.boardDocFleet,
      ship_id: null,
      ext_offense: btn.dataset.boardDocExtOff || 'force_breach',
      int_offense: btn.dataset.boardDocIntOff || 'spearhead_core',
      ext_defense: 'point_defense_screen',
      int_defense: 'bulkhead_hold',
    });
    return true;
  }

  if (btn.dataset.boardDocShip) {
    sendCmd?.({
      type: 'set_ship_boarding_doctrine',
      fleet_id: null,
      ship_id: btn.dataset.boardDocShip,
      ext_offense: 'force_breach',
      int_offense: 'spearhead_core',
      ext_defense: btn.dataset.boardDocExtDef || 'point_defense_screen',
      int_defense: btn.dataset.boardDocIntDef || 'bulkhead_hold',
    });
    return true;
  }

  if (btn.dataset.boardEmergCamp && btn.dataset.boardEmergShip && btn.dataset.boardEmergAct) {
    sendCmd?.({
      type: 'trigger_boarding_emergency',
      campaign_id: btn.dataset.boardEmergCamp,
      target_ship_id: btn.dataset.boardEmergShip,
      action: btn.dataset.boardEmergAct,
      deck_z: btn.dataset.boardEmergDeck !== undefined ? Number(btn.dataset.boardEmergDeck) : null,
    });
    return true;
  }

  if (btn.dataset.boardReqCamp && btn.dataset.boardReqShip) {
    sendCmd?.({
      type: 'request_boarding_support',
      campaign_id: btn.dataset.boardReqCamp,
      target_ship_id: btn.dataset.boardReqShip,
      side: btn.dataset.boardReqSide || 'defender',
      desired_heads: 2000,
      expiry_day: 0,
    });
    return true;
  }

  if (btn.dataset.boardWaveCamp && btn.dataset.boardWaveShip && btn.dataset.boardWaveFleet) {
    sendCmd?.({
      type: 'dispatch_boarding_wave',
      campaign_id: btn.dataset.boardWaveCamp,
      target_ship_id: btn.dataset.boardWaveShip,
      source_fleet_id: btn.dataset.boardWaveFleet,
      source_ship_id: null,
      side: btn.dataset.boardWaveSide || 'attacker',
      unit_kind: null,
      heads: Math.max(100, num(btn.dataset.boardWaveHeads, 1000)),
      entry_face_idx: null,
    });
    return true;
  }

  if (btn.dataset.deckCell !== undefined) {
    const st = uiState.lord;
    st.cellId = num(btn.dataset.deckCell, 0);
    onLocalRerender?.();
    return true;
  }

  if (btn.dataset.cutawayRepatriate) {
    sendCmd?.({
      type: 'manage_ship_prisoners',
      ship_id: btn.dataset.cutawayRepatriate,
      action: 'repatriate',
      ransom_price: null,
    });
    return true;
  }

  if (btn.dataset.cutawayReverseEng) {
    sendCmd?.({
      type: 'reverse_engineer_captured_ship',
      ship_id: btn.dataset.cutawayReverseEng,
    });
    return true;
  }

  return false;
}

export function handleShipCutawayUiSubmit(form, sendCmd) {
  if (!form) return false;
  if (form.dataset.formCutawayAim) {
    const fd = new FormData(form);
    sendCmd?.({
      type: 'set_fleet_target_region_doctrine',
      fleet_id: form.dataset.formCutawayAim,
      target_region: String(fd.get('target_region') || 'balanced'),
    });
    return true;
  }
  if (!form.dataset.formCutawayPrisoners) return false;
  const fd = new FormData(form);
  const shipId = form.dataset.formCutawayPrisoners;
  const price = Math.max(1, num(fd.get('ransom_price'), 120));
  sendCmd?.({
    type: 'manage_ship_prisoners',
    ship_id: shipId,
    action: 'ransom',
    ransom_price: price,
  });
  return true;
}

export function handleShipCutawayUiChange(targetEl, getRoomAuth, onLocalRerender) {
  if (!targetEl || targetEl.dataset.cutawayRefitCell === undefined) return false;
  const role = targetEl.dataset.cutawayRefitRole || 'lord';
  const shipId = targetEl.dataset.cutawayRefitShip || '';
  const cid = Number(targetEl.dataset.cutawayRefitCell);
  const st = uiState[role] || uiState.lord;
  if (!(st.refitDraft instanceof Map)) st.refitDraft = new Map();
  st.shipId = shipId;
  st.refitDraft.set(cid, targetEl.value);
  fetchCutawayRefitPreview(role, shipId, st.refitDraft, getRoomAuth, onLocalRerender);
  return true;
}
