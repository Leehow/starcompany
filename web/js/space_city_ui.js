/**
 * StarCompany Phase 2 · Million-Person Space-City Ecology & Real-Money Planetary PortCall Inspector UI
 * ----------------------------------------------------------------------------------------------------
 * Strict Architecture Invariants (AGENTS.md):
 *   - ZERO gameplay, physics, subsistence-floor, starport-berth, or pricing math in JS.
 *     Every population cohort count, supply/trade hold capacity, onboard enterprise cash flow,
 *     deep-space fabrication figure, and PortCall receipt comes verbatim from Rust `ViewShipSpaceCity`.
 *   - Pure declarative HTML rendered through the parent chamber's `morphHtml` (`data-morph-key`).
 *   - Strictly in-universe StarCompany setting copy only.
 */

let selectedLordShipId = '';
let selectedCorpShipId = '';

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

function fmt(v, digits = 1) {
  const n = num(v, 0);
  if (Math.abs(n) >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (Math.abs(n) >= 10_000) return `${(n / 1_000).toFixed(1)}k`;
  return n.toFixed(digits);
}

function fmtPersons(v) {
  const n = Math.round(num(v, 0));
  if (n >= 100_000_000) return `${(n / 100_000_000).toFixed(2)} 亿`;
  if (n >= 10_000) return `${Number((n / 10_000).toFixed(1))} 万`;
  if (n >= 1_000) return `${Number((n / 1_000).toFixed(1))}k`;
  return `${n.toLocaleString('en-US')} 人`;
}

function fmtBp(bp) {
  return `${(num(bp, 0) / 100).toFixed(1)}%`;
}

function barPct(cur, cap) {
  const c = Math.max(0, num(cur, 0));
  const m = Math.max(0.001, num(cap, 1));
  return Math.max(0, Math.min(100, Math.round((c / m) * 100)));
}

const RES_NAME_ZH = {
  minerals: '基础原矿',
  energy: '能源电池',
  food: '战略口粮',
  rare_gas: '稀有星云气',
  alloys: '星舰合金',
  armor_plate: '复合装甲板',
  composites: '复合材料',
  consumer_goods: '生活消费品',
  luxury_goods: '精工奢侈品',
  superconductors: '高温超导件',
};

const FIRM_KIND_META = {
  star_commercial_promenade: { icon: '🛍', badge: '靠港访客免税创收 · 缴舱位租金', color: '#fbbf24' },
  shipboard_arms_factory: { icon: '⚒', badge: '深空自造维修备件与弹药 · 远洋修船', color: '#38bdf8' },
  shipboard_component_workshop: { icon: '🔬', badge: '消耗精密工业仓原料 · 随舰自造认证功能部件抵扣进坞改装工料', color: '#c084fc' },
  heavy_ore_solar_refinery: { icon: '☀', badge: '日冕采能与原矿熔炼 · 续航补工质', color: '#f97316' },
  civilian_habitat_city: { icon: '🏙', badge: '蜂窝承重市政社区 · 百万平民安居', color: '#34d399' },
};

const WORKSHOP_COMPONENT_LABELS = {
  auto: '智能轮换紧缺部件',
  propulsion_kit: '磁火炬推进与反应堆组件',
  fire_control_module: '光子火控与战情超算模块',
  turret_assembly: '重炮脊轴与近防炮塔总成',
  specialty_hold_rig: '特种巨舱与生态维生桁架',
};

const WORKSHOP_INDUSTRIAL_INPUTS = ['alloys', 'superconductors', 'composites', 'rare_gas'];

const RESUPPLY_POLICIES = [
  { id: 'standard', label: '标准远航补给 (30日满仓)' },
  { id: 'expedition_max', label: '深空远征满载 (60日+工坊原矿)' },
  { id: 'minimal', label: '近海节流配给 (15日轻载)' },
  { id: 'hold_purchase', label: '暂停星港外购 (仅耗舰内储备)' },
  { id: 'emergency_cargo_draw', label: '战时紧急征调 (断粮可动用商货)' },
];

const FACTORY_MODES = [
  { id: 'auto', label: '智能按需制造' },
  { id: 'overdrive', label: '战时满负荷赶工 (1.6x)' },
  { id: 'conservation', label: '深空节料保底 (0.5x)' },
  { id: 'standby', label: '封炉待命' },
];

function collectRoleShips(view, role) {
  if (role === 'corp') {
    const corpShips = Array.isArray(view?.corp?.corp_ships) ? view.corp.corp_ships : [];
    const ownWithCity = corpShips.filter((s) => s && s.space_city);
    if (ownWithCity.length > 0) return ownWithCity;
    const milShips = Array.isArray(view?.military?.ships) ? view.military.ships : [];
    return milShips.filter((s) => s && s.space_city);
  }
  const myPid = (Array.isArray(view?.polities) ? view.polities : []).find((p) => p.is_player_lord)?.id;
  const milShips = Array.isArray(view?.military?.ships) ? view.military.ships : [];
  return milShips.filter((s) => s && s.space_city && (!myPid || !s.owner_polity || s.owner_polity === myPid));
}

function renderHoldGaugeRow(label, cur, cap, accentColor) {
  const pct = barPct(cur, cap);
  return `
    <div style="margin-bottom:6px">
      <div class="v2-between v2-mono" style="font-size:11px;margin-bottom:2px">
        <span>${escapeHtml(label)}</span>
        <span><b>${fmt(cur, 1)}</b> / ${fmt(cap, 1)} 吨 (${pct}%)</span>
      </div>
      <div class="v2-bar" style="height:6px">
        <div class="v2-bar-fill" style="width:${pct}%;background:${accentColor}"></div>
      </div>
    </div>
  `;
}

function renderSpaceCityInspectorCoreHtml(view, role) {
  const ships = collectRoleShips(view, role);
  if (ships.length === 0) {
    return `
      <div class="v2-card" data-morph-key="space-city-empty-${role}" style="margin-top:10px;border-color:rgba(56,189,248,0.28)">
        <div class="v2-between">
          <strong style="color:#7dd3fc;font-size:14px">🏙 太空移动舰城生态与过境星港实盘补给剖面台</strong>
          <span class="v2-pill">待命</span>
        </div>
        <div class="v2-empty" style="margin-top:6px">
          ${role === 'corp'
            ? '当前尚无已服役自营舰城。在「车间与总装厂」建造中型/大型远洋巨轮或泰坦并编入自营船队后，可在此检视百万人口舰内商业街、深空工坊与星港付费补给账单。'
            : '当前尚无现役皇家舰艇。建造交付战舰或百万人口主力巨舰后，可在此统辖舰内商业租税、深空备件工坊与过境星港实盘补给宪章。'}
        </div>
      </div>
    `;
  }

  const sorted = [...ships].sort((a, b) => {
    const pa = num(a.space_city?.total_persons, 0);
    const pb = num(b.space_city?.total_persons, 0);
    return pb - pa || String(a.id).localeCompare(String(b.id));
  });

  let selectedId = role === 'corp' ? selectedCorpShipId : selectedLordShipId;
  if (!sorted.some((s) => s.id === selectedId)) {
    selectedId = sorted[0].id;
    if (role === 'corp') selectedCorpShipId = selectedId;
    else selectedLordShipId = selectedId;
  }

  const ship = sorted.find((s) => s.id === selectedId) || sorted[0];
  const sc = ship.space_city;
  const rb = sc.role_breakdown || {};
  const totPop = Math.max(1, num(sc.total_persons, 0));
  const navCnt = num(rb.naval_crew, 0);
  const marCnt = num(rb.marine, 0);
  const civCnt = num(rb.civilian, 0);
  const paxCnt = num(rb.passenger, 0);
  const priCnt = num(rb.prisoner, 0);

  const hold = sc.supply_hold || {};
  const cargoHold = sc.trade_cargo_hold || {};
  const cargoEntries = Object.entries(cargoHold.commodities || {}).filter(([, q]) => num(q) > 0.01);
  const firms = Array.isArray(sc.firms) ? sc.firms : [];

  const privateFleets = Array.isArray(view?.military?.fleets) ? view.military.fleets : [];
  const isNoblePrivate = Boolean(
    ship.fleet_id && privateFleets.some((f) => f.id === ship.fleet_id && f.owner_house),
  );
  const canConfigure = role === 'corp'
    ? !ship.owner_polity
    : (!isNoblePrivate && Boolean(ship.owner_polity));

  const supDays = num(sc.supply_days_left, 0);
  const supCls = supDays >= 15 ? 'v2-pill-good' : supDays >= 5 ? 'v2-pill-warn' : 'v2-pill-danger';
  const moralePct = (num(sc.morale_bp, 9000) / 100).toFixed(1);

  return `
    <div class="v2-card" data-morph-key="space-city-inspector-${role}" style="margin-top:12px;border-color:rgba(56,189,248,0.42)">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
        <div>
          <strong style="font-size:15px;color:#e0f2fe">🏙 巨舰太空移动城市生态 · 双仓隔离与过境星港实盘补给剖面台</strong>
          <div class="v2-muted" style="font-size:11.5px;margin-top:2px">
            ${escapeHtml(sc.status_note_zh || '')}
          </div>
        </div>
        <div class="v2-row" style="gap:6px;flex-wrap:wrap">
          <span class="v2-pill v2-pill-cyan">${escapeHtml(sc.city_tier_label_zh)}</span>
          <span class="v2-pill ${supCls} v2-mono">专仓余粮 ${supDays} 日</span>
          <span class="v2-pill v2-mono">舰城士气 ${moralePct}%</span>
        </div>
      </div>

      <div class="v2-row" style="gap:6px;flex-wrap:wrap;margin-bottom:10px">
        ${sorted.map((s) => {
          const active = s.id === ship.id;
          const pCount = num(s.space_city?.total_persons, 0);
          return `
            <button
              type="button"
              class="v2-btn v2-btn-sm ${active ? 'v2-btn-primary' : 'v2-btn-ghost'}"
              data-space-city-pick="${escapeHtml(s.id)}"
              data-space-city-role="${role}"
              data-morph-key="sc-pick-${role}-${escapeHtml(s.id)}"
            >
              ⚓ ${escapeHtml(s.name || s.id)} · ${fmtPersons(pCount)}
            </button>
          `;
        }).join('')}
      </div>

      <div style="padding:9px 11px;border-radius:8px;background:rgba(15,23,42,0.58);border:1px solid rgba(148,163,184,0.22);margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:6px;margin-bottom:6px">
          <strong style="font-size:12.5px;color:#fde68a">👥 自然人守恒聚合队列 (OriginCohort) · 总在舰 ${fmtPersons(sc.total_persons)}</strong>
          <span class="v2-mono v2-muted" style="font-size:11px">与来源行星人口池 100% 实时对平</span>
        </div>
        <div class="v2-stacked-bar" style="height:10px;margin-bottom:6px">
          <div class="v2-stacked-seg" style="width:${(navCnt / totPop) * 100}%;background:#38bdf8" title="舰员"></div>
          <div class="v2-stacked-seg" style="width:${(marCnt / totPop) * 100}%;background:#ef4444" title="陆战队"></div>
          <div class="v2-stacked-seg" style="width:${(civCnt / totPop) * 100}%;background:#34d399" title="随舰平民"></div>
          <div class="v2-stacked-seg" style="width:${(paxCnt / totPop) * 100}%;background:#fbbf24" title="远洋旅客"></div>
          <div class="v2-stacked-seg" style="width:${(priCnt / totPop) * 100}%;background:#a855f7" title="收容战俘"></div>
        </div>
        <div class="v2-row v2-mono" style="gap:12px;font-size:11.5px;flex-wrap:wrap">
          <span><b style="color:#38bdf8">■</b> 职业舰员 ${fmtPersons(navCnt)}</span>
          <span><b style="color:#ef4444">■</b> 舰载陆战队 ${fmtPersons(marCnt)}</span>
          <span><b style="color:#34d399">■</b> 随舰平民技工 ${fmtPersons(civCnt)}</span>
          <span><b style="color:#fbbf24">■</b> 远洋旅客 ${fmtPersons(paxCnt)}</span>
          ${priCnt > 0 ? `<span><b style="color:#a855f7">■</b> 收容战俘 ${fmtPersons(priCnt)}</span>` : ''}
        </div>
      </div>

      <div class="v2-grid-2" style="gap:10px;margin-bottom:10px">
        <div class="v2-bay-card" style="background:rgba(15,23,42,0.52)">
          <div class="v2-between" style="margin-bottom:6px">
            <strong style="color:#7dd3fc;font-size:12.5px">🥫 舰用补给专仓 (SupplyHold)</strong>
            <span class="v2-pill v2-pill-good" style="font-size:10.5px">物理气密隔离</span>
          </div>
          ${renderHoldGaugeRow('口粮维生储备 (Food)', hold.food_days_milli, sc.food_cap_milli, '#34d399')}
          ${renderHoldGaugeRow('舰城日用消费品 (Consumer)', hold.consumer_goods_milli, sc.consumer_goods_cap_milli, '#fbbf24')}
          ${renderHoldGaugeRow('聚变推进工质 (Propellant)', hold.propellant_milli, sc.propellant_cap_milli, '#38bdf8')}
          ${renderHoldGaugeRow('损管维修备件 (Repair Spares)', hold.repair_spares_milli, sc.repair_spares_cap_milli, '#a78bfa')}
          ${renderHoldGaugeRow('舰载军械弹药库 (Ordnance)', hold.ordnance_milli, sc.ordnance_cap_milli, '#f87171')}
          ${renderHoldGaugeRow('随舰工坊原矿料 (Feedstock)', hold.industrial_feedstock_milli, sc.feedstock_cap_milli, '#fb923c')}
        </div>

        <div class="v2-bay-card" style="background:rgba(15,23,42,0.52)">
          <div class="v2-between" style="margin-bottom:6px">
            <strong style="color:#fde68a;font-size:12.5px">📦 商业贸易货仓 (TradeCargoHold)</strong>
            <span class="v2-pill v2-pill-cyan v2-mono" style="font-size:10.5px">
              已载 ${fmt(sc.trade_cargo_loaded_milli, 1)} / ${fmt(cargoHold.capacity_milli, 1)} 吨
            </span>
          </div>
          <div class="v2-muted" style="font-size:11px;margin-bottom:6px">
            严格双仓账目分离：日常航行与随舰工坊绝不偷吃商业贸易货仓（除非显式签发战时紧急征调令）。
          </div>
          ${cargoEntries.length === 0 ? `
            <div class="v2-empty" style="padding:10px;font-size:11.5px">当前商业贸易货仓空载，远洋贸易批次装船后在此独立核算成本。</div>
          ` : `
            <div class="v2-col" style="gap:4px">
              ${cargoEntries.map(([res, qty]) => `
                <div class="v2-between v2-mono" style="font-size:11.5px;padding:4px 7px;border-radius:5px;background:rgba(0,0,0,0.28)">
                  <span>${escapeHtml(RES_NAME_ZH[res] || res)}</span>
                  <b>${fmt(qty, 2)} 吨</b>
                </div>
              `).join('')}
            </div>
          `}

          <div style="margin-top:10px;padding-top:8px;border-top:1px solid rgba(148,163,184,0.2)">
            <div class="v2-between" style="margin-bottom:4px;flex-wrap:wrap;gap:4px">
              <strong style="font-size:12px;color:#93c5fd">⚓ 最近过境星港实盘补给单 (PortCall)</strong>
              ${sc.last_port_call_planet_name
                ? `<span class="v2-pill v2-mono">${escapeHtml(sc.last_port_call_planet_name)} · 第${num(sc.last_port_call_day)}日</span>`
                : '<span class="v2-pill">尚未靠港</span>'}
            </div>
            <div class="v2-row v2-mono" style="gap:10px;font-size:11px;flex-wrap:wrap">
              <span>实付货款+港税：<b class="v2-good">${fmt(sc.last_port_call_spent, 2)} Cr</b></span>
              <span>其中港务税：<b>${fmt(sc.last_port_call_harbour_dues, 2)} Cr</b></span>
              <span>装船/日吞吐上限：<b>${fmt(sc.last_port_call_loaded_milli, 1)} / ${fmt(sc.last_port_call_berth_cap_milli, 1)} 吨</b></span>
            </div>
            <div class="v2-row" style="gap:6px;margin-top:5px;flex-wrap:wrap">
              ${sc.subsistence_floor_hit ? '<span class="v2-pill v2-pill-warn">🛡 触发星球30日民生保底口粮红线 (零饿死保护)</span>' : ''}
              ${sc.starport_bottlenecked ? '<span class="v2-pill v2-pill-danger">⚓ 受限星港泊位日装卸吞吐上限</span>' : ''}
              ${sc.cash_constrained ? '<span class="v2-pill v2-pill-danger">⚠ 船东现金不足限制补给</span>' : ''}
            </div>
          </div>
        </div>
      </div>

      <div style="padding:9px 11px;border-radius:8px;background:rgba(6,78,59,0.16);border:1px solid rgba(52,211,153,0.28);margin-bottom:10px">
        <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:8px">
          <strong style="font-size:12.5px;color:#6ee7b7">🏛 舰内入驻企业生态 (ShipboardFirms) &amp; 深空自给产线</strong>
          <div class="v2-row v2-mono" style="gap:8px;font-size:11px;flex-wrap:wrap">
            <span class="v2-pill">舰企资金池 ${fmt(sc.shipfirm_cash, 1)} Cr</span>
            <span class="v2-pill v2-pill-good">船东商业租税 +${fmt(sc.promenade_monthly_income, 1)} Cr/月</span>
            <span class="v2-pill">平民薪资 ${fmt(sc.civilian_monthly_wages, 1)} Cr/月</span>
            <span class="v2-pill">官兵军饷 ${fmt(sc.military_monthly_stipend, 1)} Cr/月</span>
            <span class="v2-pill v2-pill-cyan">深空产备件 ${fmt(sc.factory_spares_output, 1)}t · 弹药 ${fmt(sc.factory_ordnance_output, 1)}t</span>
          </div>
        </div>
        ${firms.length === 0 ? `
          <div class="v2-muted" style="font-size:11.5px">
            该舰未装修星际商业街、随舰军火备件厂或蜂窝平民社区（可在「蓝图设计院 · 积木设计台」拼装或在港快速重装修）。
          </div>
        ` : `
          <div class="v2-grid-2" style="gap:8px">
            ${firms.map((fm) => {
              const meta = FIRM_KIND_META[fm.kind] || FIRM_KIND_META.civilian_habitat_city;
              return `
                <div class="v2-between" data-morph-key="sc-firm-${escapeHtml(ship.id)}-${escapeHtml(fm.kind)}" style="padding:7px 9px;border-radius:6px;background:rgba(0,0,0,0.3);border-left:3px solid ${meta.color};gap:8px">
                  <div>
                    <strong style="font-size:12px;color:#f8fafc">${meta.icon} ${escapeHtml(fm.name_zh)} (${num(fm.fitted_cells)} 舱格)</strong>
                    <div class="v2-muted" style="font-size:10.5px">${escapeHtml(meta.badge)} · 在岗平民 ${fmtPersons(fm.employed_civilians)}</div>
                  </div>
                  <div class="v2-mono" style="text-align:right;font-size:11px">
                    ${fm.kind === 'star_commercial_promenade'
                      ? `<div>访客流水 <b class="v2-good">${fmt(fm.last_monthly_revenue, 1)} Cr</b></div><div class="v2-muted">缴租税 ${fmt(fm.last_monthly_rent_and_tax_paid, 1)} Cr</div>`
                      : fm.kind === 'shipboard_arms_factory'
                        ? `<div>备件 <b class="v2-cyan">${fmt(fm.last_monthly_spares_output, 1)}t</b></div><div class="v2-muted">弹药 ${fmt(fm.last_monthly_ordnance_output, 1)}t</div>`
                        : fm.kind === 'shipboard_component_workshop'
                          ? `<div>成件 <b style="color:#c084fc">${Math.round(num(fm.last_monthly_spares_output, 0))} 件</b></div><div class="v2-muted">发薪 ${fmt(fm.last_monthly_wages_paid, 1)} Cr</div>`
                          : fm.kind === 'heavy_ore_solar_refinery'
                            ? `<div>精炼工质 <b class="v2-cyan">${fmt(fm.last_monthly_propellant_output, 1)}t</b></div>`
                            : `<div>发薪 <b>${fmt(fm.last_monthly_wages_paid, 1)} Cr</b></div>`}
                  </div>
                </div>
              `;
            }).join('')}
          </div>
        `}
      </div>

      ${renderOnboardComponentWorkshopSectionHtml(view, ship, sc, canConfigure, role)}

      <form class="v2-row" data-form-space-city="${escapeHtml(ship.id)}" style="gap:10px;flex-wrap:wrap;align-items:flex-end;padding-top:6px;border-top:1px solid rgba(148,163,184,0.2)">
        <div class="v2-field" style="flex:1;min-width:185px">
          <label>过境星港付费补给宪章</label>
          <select class="v2-select" name="resupply_policy" ${canConfigure ? '' : 'disabled'}>
            ${RESUPPLY_POLICIES.map((p) => `<option value="${p.id}" ${sc.resupply_policy === p.id ? 'selected' : ''}>${escapeHtml(p.label)}</option>`).join('')}
          </select>
        </div>
        <div class="v2-field" style="width:140px">
          <label>商业街舱位租税 (%)</label>
          <input class="v2-input v2-mono" name="promenade_rent_pct" type="number" min="0" max="50" step="1" value="${Math.round(num(sc.promenade_rent_bp, 1800) / 100)}" ${canConfigure ? '' : 'disabled'}>
        </div>
        <div class="v2-field" style="flex:1;min-width:170px">
          <label>随舰深空工坊模式</label>
          <select class="v2-select" name="onboard_factory_mode" ${canConfigure ? '' : 'disabled'}>
            ${FACTORY_MODES.map((m) => `<option value="${m.id}" ${sc.onboard_factory_mode === m.id ? 'selected' : ''}>${escapeHtml(m.label)}</option>`).join('')}
          </select>
        </div>
        <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${canConfigure ? '' : 'disabled'}>
          ${canConfigure ? '✓ 颁布舰城运行宪章' : '封臣/外舰只读'}
        </button>
      </form>
    </div>
  `;
}

function renderOnboardComponentWorkshopSectionHtml(view, ship, sc, canConfigure, role) {
  const fittedCells = num(sc.component_workshop_cells, 0);
  const intactCells = num(sc.intact_workshop_cells, 0);
  const stockEntries = Object.entries(sc.shipboard_component_stock || {}).filter(([, c]) => num(c, 0) > 0);
  const indHold = sc.industrial_hold || {};
  const hasAnyWorkshopData =
    fittedCells > 0 ||
    stockEntries.length > 0 ||
    num(sc.cumulative_components_fabricated, 0) > 0 ||
    num(sc.cumulative_refit_bom_saved, 0) > 0;

  if (!hasAnyWorkshopData) {
    return '';
  }

  const progPct = barPct(sc.workshop_progress_milli, 1000);
  const dailyRate = (num(sc.workshop_daily_fab_milli, 0) / 1000).toFixed(2);
  const indCap = Math.max(1, num(sc.industrial_hold_cap_per_res_milli, 1));
  const curTarget = String(sc.workshop_target_component || 'auto');
  const certComps = role === 'corp' && Array.isArray(view?.corp?.components)
    ? view.corp.components.filter((c) => c && (c.stage === 'certified' || c.is_baseline_gen0))
    : [];

  return `
    <div data-morph-key="sc-workshop-panel-${escapeHtml(ship.id)}" style="padding:9px 11px;border-radius:8px;background:rgba(88,28,135,0.2);border:1px solid rgba(192,132,252,0.36);margin-bottom:10px">
      <div class="v2-between" style="flex-wrap:wrap;gap:8px;margin-bottom:7px">
        <div>
          <strong style="font-size:12.5px;color:#e9d5ff">🔬 随舰精密部件生产车间 (仅限 12格大型/16格泰坦 · 大跨度通高巨舱)</strong>
          <div class="v2-muted" style="font-size:11px;margin-top:2px">
            深空消耗精密工业原料仓自造认证二级功能部件；返港进坞改装或大修时优先抵扣部件工料费，仅付船坞泊位人工费（严守 3A 物理边界：绝不在太空扩建船壳格数）。
          </div>
        </div>
        <div class="v2-row v2-mono" style="gap:6px;flex-wrap:wrap;font-size:11px">
          <span class="v2-pill ${intactCells > 0 && sc.workshop_enabled ? 'v2-pill-good' : 'v2-pill-warn'}">
            完好车间 ${intactCells}/${fittedCells} 格 · ${sc.workshop_enabled ? '运转中' : '已封存'}
          </span>
          <span class="v2-pill v2-pill-cyan">日产能 ${dailyRate} 件/日</span>
          <span class="v2-pill">累计成件 ${num(sc.cumulative_components_fabricated, 0)} 件</span>
          <span class="v2-pill v2-pill-good">累计进坞抵扣省下 ${fmt(sc.cumulative_refit_bom_saved, 1)} Cr</span>
        </div>
      </div>

      <div style="margin-bottom:8px">
        <div class="v2-between v2-mono" style="font-size:11px;margin-bottom:3px">
          <span>当前排产目标：<b style="color:#e9d5ff">${escapeHtml(sc.workshop_target_component_zh || WORKSHOP_COMPONENT_LABELS[curTarget] || curTarget)}</b></span>
          <span>单件精密加工进度 <b>${progPct}%</b> (${Math.round(num(sc.workshop_progress_milli, 0))}/1000)</span>
        </div>
        <div class="v2-bar" style="height:6px">
          <div class="v2-bar-fill" style="width:${progPct}%;background:#c084fc"></div>
        </div>
      </div>

      <div class="v2-grid-2" style="gap:8px;margin-bottom:8px">
        <div style="padding:7px 9px;border-radius:6px;background:rgba(15,23,42,0.52)">
          <div style="font-size:11.5px;font-weight:600;color:#d8b4fe;margin-bottom:4px">🧪 随舰精密工业原料专仓 (IndustrialHold)</div>
          <div class="v2-row v2-mono" style="gap:6px;flex-wrap:wrap;font-size:11px">
            ${WORKSHOP_INDUSTRIAL_INPUTS.map((rk) => {
              const q = num(indHold[rk], 0);
              return `<span class="v2-pill">${escapeHtml(RES_NAME_ZH[rk] || rk)} <b>${fmt(q, 1)}</b>/${fmt(indCap, 0)}t</span>`;
            }).join('')}
          </div>
        </div>

        <div style="padding:7px 9px;border-radius:6px;background:rgba(15,23,42,0.52)">
          <div style="font-size:11.5px;font-weight:600;color:#86efac;margin-bottom:4px">🔩 随舰已制成认证部件库 (进坞自动抵扣 BOM)</div>
          ${stockEntries.length === 0 ? `
            <div class="v2-muted" style="font-size:11px">当前库存为空，航行期间车间将按排产目标持续制造入库。</div>
          ` : `
            <div class="v2-row v2-mono" style="gap:6px;flex-wrap:wrap;font-size:11px">
              ${stockEntries.map(([ck, cnt]) => `
                <span class="v2-pill v2-pill-good">${escapeHtml(WORKSHOP_COMPONENT_LABELS[ck] || ck)} ×<b>${num(cnt, 0)}</b></span>
              `).join('')}
            </div>
          `}
        </div>
      </div>

      ${fittedCells > 0 ? `
        <form class="v2-row" data-form-shipboard-workshop="${escapeHtml(ship.id)}" style="gap:8px;flex-wrap:wrap;align-items:flex-end">
          <div class="v2-field" style="flex:2;min-width:210px">
            <label>随舰车间目标功能部件</label>
            <select class="v2-select" name="target_component_kind" ${canConfigure ? '' : 'disabled'}>
              ${Object.entries(WORKSHOP_COMPONENT_LABELS).map(([k, lbl]) => `
                <option value="${escapeHtml(k)}" ${curTarget === k ? 'selected' : ''}>${escapeHtml(lbl)}</option>
              `).join('')}
              ${certComps.map((c) => `
                <option value="${escapeHtml(c.id)}" ${curTarget === c.id ? 'selected' : ''}>[定型型号] ${escapeHtml(c.name || c.id)} (${escapeHtml(c.id)})</option>
              `).join('')}
            </select>
          </div>
          <div class="v2-field" style="width:140px">
            <label>车间运行开关</label>
            <select class="v2-select" name="workshop_enabled" ${canConfigure ? '' : 'disabled'}>
              <option value="true" ${sc.workshop_enabled ? 'selected' : ''}>投入深空制造</option>
              <option value="false" ${!sc.workshop_enabled ? 'selected' : ''}>暂停封存保料</option>
            </select>
          </div>
          <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary" ${canConfigure ? '' : 'disabled'}>
            ${canConfigure ? '🔬 下达随舰排产令' : '只读检视'}
          </button>
        </form>
      ` : ''}
    </div>
  `;
}

export function renderLordSpaceCityInspectorHtml(view) {
  return renderSpaceCityInspectorCoreHtml(view, 'lord');
}

export function renderCorpSpaceCityInspectorHtml(view) {
  return renderSpaceCityInspectorCoreHtml(view, 'corp');
}

export function handleSpaceCityUiClick(btn, _stageEl, _sendCmd, onLocalRerender) {
  if (!btn) return false;
  if (btn.dataset.spaceCityPick) {
    const sid = btn.dataset.spaceCityPick;
    const role = btn.dataset.spaceCityRole || 'lord';
    if (role === 'corp') selectedCorpShipId = sid;
    else selectedLordShipId = sid;
    onLocalRerender?.();
    return true;
  }
  return false;
}

export function handleSpaceCityUiSubmit(form, sendCmd) {
  if (!form) return false;
  if (form.dataset.formShipboardWorkshop) {
    const fd = new FormData(form);
    const shipId = form.dataset.formShipboardWorkshop;
    const targetKind = String(fd.get('target_component_kind') || 'auto');
    const enabled = String(fd.get('workshop_enabled') || 'true') === 'true';
    sendCmd?.({
      type: 'configure_shipboard_workshop',
      ship_id: shipId,
      target_component_kind: targetKind,
      enabled,
    });
    return true;
  }
  if (!form.dataset.formSpaceCity) return false;
  const fd = new FormData(form);
  const shipId = form.dataset.formSpaceCity;
  const policy = String(fd.get('resupply_policy') || 'standard');
  const rentPct = Math.max(0, Math.min(50, num(fd.get('promenade_rent_pct'), 18)));
  const factoryMode = String(fd.get('onboard_factory_mode') || 'auto');
  sendCmd?.({
    type: 'configure_ship_space_city',
    ship_id: shipId,
    resupply_policy: policy,
    promenade_rent_bp: Math.round(rentPct * 100),
    onboard_factory_mode: factoryMode,
  });
  return true;
}
