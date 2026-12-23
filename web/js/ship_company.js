/**
 * StarCompany Ship-Company Gameplay Controller
 * - Live Animated Orbital Shipyard & Factory Floor Scene
 * - 4-Stage Build Stepper + Transparent BOM/Cash Settlement Breakdown
 * - Interactive SVG Blueprint Drafting Workbench
 * - Differentiated Contract Cards, Factions, NPC Rivals & Live-Progress 10-Year Benchmark
 * - Turn-1 Workshop Utility Patents & Two-Way Process Patent Licensing
 * - Ship Launch & Delivery Acceptance Ceremony Modal
 */

import { rpc } from './transport.js';
import { createShipSvg } from './ship_renderer.js';
import { mountFactoryScene } from './factory_scene.js';

const ZONE_LABELS = {
  stern: '尾部推进 [stern]',
  exterior: '船体外壁 [exterior]',
  internal: '封闭内舱 [internal]',
  hardpoint: '武器挂架 [hardpoint]',
};

const ROLE_LABELS = {
  mining: '采矿作业',
  transport: '星际运输',
  warship: '护航战船',
};

const STAGE_NAMES = ['备料排产', '龙骨总装', '动力热控集成', '试航验收'];

function el(tag, text, cls) {
  const n = document.createElement(tag);
  if (text != null) n.textContent = text;
  if (cls) n.className = cls;
  return n;
}

function fmt(v) {
  if (v == null || Number.isNaN(Number(v))) return '—';
  const n = Number(v);
  return Number.isInteger(n) ? String(n) : n.toFixed(2).replace(/\.?0+$/, '');
}

function fmt2(v) {
  if (v == null || Number.isNaN(Number(v))) return '0.00';
  return Number(v).toFixed(2);
}

function fmtSigned2(v) {
  const n = Number(v || 0);
  return `${n > 0 ? '+' : ''}${n.toFixed(2)}`;
}

function renderCostSlip(breakdown, headingText = '透明备料与资金核算单') {
  const wrap = el('div', null, 'cost-slip');
  if (!breakdown) return wrap;

  const head = el('div', null, 'cost-slip-head');
  head.append(
    el('strong', headingText),
    el(
      'span',
      `总料值 ${fmt2(breakdown.total_bom_value)} = 库存抵扣 ${fmt2(breakdown.stock_value_used)} + 现金补采 ${fmt2(breakdown.cash_to_spend)}`,
      breakdown.cash_to_spend > 0 ? 'warn' : 'pos'
    )
  );
  wrap.append(head);

  const cols = el('div', null, 'cost-slip-cols');

  // Col 1: L2 stocked parts used
  const cParts = el('div', null, 'cost-slip-col');
  cParts.append(el('h4', `预制部件领用 (L2)`));
  if (breakdown.parts_used?.length) {
    for (const l of breakdown.parts_used) {
      const r = el('div', null, 'cost-line');
      r.append(el('span', `${l.label} ×${fmt(l.quantity)}`), el('span', `值 ${fmt2(l.total_value)}`));
      cParts.append(r);
    }
  } else {
    cParts.append(el('small', '无预制件库存，由原料现造'));
  }

  // Col 2: L1/L0 inventory consumed
  const cStock = el('div', null, 'cost-slip-col');
  cStock.append(el('h4', `库存材料抵扣 (${fmt2(breakdown.stock_value_used)})`));
  if (breakdown.stock_used?.length) {
    for (const l of breakdown.stock_used) {
      const r = el('div', null, 'cost-line');
      r.append(el('span', `${l.label} -${fmt(l.quantity)}`), el('span', `值 ${fmt2(l.total_value)}`));
      cStock.append(r);
    }
  } else {
    cStock.append(el('small', '未动用现有原料库存'));
  }

  // Col 3: Spot procurement paid in trade credits
  const cBuy = el('div', null, 'cost-slip-col');
  cBuy.append(el('h4', `现货现金补采 (${fmt2(breakdown.cash_to_spend)})`));
  if (breakdown.procured?.length) {
    for (const l of breakdown.procured) {
      const r = el('div', null, 'cost-line');
      r.append(
        el('span', `${l.label} ×${fmt(l.quantity)} @${fmt2(l.unit_price)}`),
        el('span', `-${fmt2(l.total_value)}`, 'neg')
      );
      cBuy.append(r);
    }
  } else {
    cBuy.append(el('small', '库存充足，无需现金补采', 'pos'));
  }

  cols.append(cParts, cStock, cBuy);
  wrap.append(cols);
  return wrap;
}

function renderStageStepper(job) {
  const stepper = el('div', null, 'stage-stepper');
  const exact = job.completed_labor_exact != null ? Number(job.completed_labor_exact) : Number(job.completed_labor || 0);
  const ratio = exact / Math.max(1, Number(job.total_labor || 1));
  STAGE_NAMES.forEach((name, idx) => {
    const pill = el('div', null, 'stage-pill');
    let stateLabel = '待施工';
    if (idx < job.stage_index) {
      pill.classList.add('is-done');
      stateLabel = '✓ 已完工';
    } else if (idx === job.stage_index) {
      pill.classList.add('is-active');
      const localPct = Math.min(100, Math.max(0, Math.round((ratio * 4 - idx) * 100)));
      stateLabel = `施工中 ${localPct}%`;
    }
    pill.append(el('strong', `${idx + 1}. ${name}`), el('small', stateLabel));
    stepper.append(pill);
  });
  return stepper;
}

function renderGauge(label, leftText, ratio, statusClass = '') {
  const row = el('div', null, 'gauge-row');
  const lbl = el('div', null, 'gauge-label');
  lbl.append(el('span', label), el('strong', leftText));
  const bar = el('div', null, 'gauge-bar');
  const fill = el('div', null, `gauge-fill${statusClass ? ` ${statusClass}` : ''}`);
  fill.style.width = `${Math.max(4, Math.min(100, Math.round(ratio * 100)))}%`;
  bar.append(fill);
  row.append(lbl, bar);
  return row;
}

function createBenchmarkChartSvg(history) {
  const SVG_NS = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 680 170');
  svg.setAttribute('class', 'bench-chart-svg');

  const padL = 44;
  const padR = 16;
  const padT = 18;
  const padB = 26;
  const w = 680 - padL - padR;
  const h = 170 - padT - padB;
  const minY = 0.6;
  const maxY = 1.9;
  const yOf = (v) => padT + h - ((Math.max(minY, Math.min(maxY, v)) - minY) / (maxY - minY)) * h;
  const xOf = (i, n) => padL + (i / Math.max(1, n - 1)) * w;

  // Bounded stability band [0.65, 1.85]
  const band = document.createElementNS(SVG_NS, 'rect');
  band.setAttribute('x', String(padL));
  band.setAttribute('y', String(yOf(1.85)));
  band.setAttribute('width', String(w));
  band.setAttribute('height', String(yOf(0.65) - yOf(1.85)));
  band.setAttribute('fill', 'rgba(52, 211, 153, 0.06)');
  svg.append(band);

  // Reference lines at 0.65, 1.00, 1.50, 1.85
  for (const val of [0.65, 1.0, 1.5, 1.85]) {
    const y = yOf(val);
    const line = document.createElementNS(SVG_NS, 'line');
    line.setAttribute('x1', String(padL));
    line.setAttribute('x2', String(padL + w));
    line.setAttribute('y1', String(y));
    line.setAttribute('y2', String(y));
    line.setAttribute('stroke', val === 1.0 ? 'rgba(56,189,248,0.45)' : 'rgba(148,163,184,0.2)');
    line.setAttribute('stroke-dasharray', val === 1.0 ? '5 3' : '2 4');
    svg.append(line);

    const lbl = document.createElementNS(SVG_NS, 'text');
    lbl.setAttribute('x', String(padL - 6));
    lbl.setAttribute('y', String(y + 4));
    lbl.setAttribute('text-anchor', 'end');
    lbl.setAttribute('fill', '#8ea5b8');
    lbl.setAttribute('font-size', '10');
    lbl.textContent = `${val.toFixed(2)}x`;
    svg.append(lbl);
  }

  if (history.length > 1) {
    const pts = history
      .map((s, i) => `${xOf(i, history.length).toFixed(1)},${yOf(s.avg_price_index).toFixed(1)}`)
      .join(' ');
    const poly = document.createElementNS(SVG_NS, 'polyline');
    poly.setAttribute('fill', 'none');
    poly.setAttribute('stroke', '#f59e0b');
    poly.setAttribute('stroke-width', '2.2');
    poly.setAttribute('points', pts);
    svg.append(poly);
  }

  const caption = document.createElementNS(SVG_NS, 'text');
  caption.setAttribute('x', String(padL));
  caption.setAttribute('y', '160');
  caption.setAttribute('fill', '#8ea5b8');
  caption.setAttribute('font-size', '10.5');
  caption.textContent = `120 个月区域综合价格指数走势（稳态红线区间 0.65x ~ 1.85x · 起点 ${history[0]?.date || ''} → 终点 ${history[history.length - 1]?.date || ''}）`;
  svg.append(caption);

  return svg;
}

export function createShipCompanyController({ getRules, getState, getClockInfo, doAct, runBusy, showBanner, selectTab, focusMapSystem }) {
  let draft = null;
  let selectedSlotId = null;
  let lastEval = null;
  let benchmarkResult = null;
  let benchmarkRunning = false;
  let sceneCtrl = null;
  let evalCacheByBp = new Map(); // blueprint_id -> eval response for active contract assignment preview
  const contractRenderToken = new WeakMap();
  let lastFactoryContractSig = '';
  let lastBoardContractSig = '';

  function contractStructuralSignature(sc) {
    if (!sc) return '';
    const active = (sc.contracts_active || []).map((c) => c.id).join(',');
    const builds = (sc.shipyard_builds || []).map((b) => `${b.id}:${b.contract_id || ''}`).join(',');
    const delivs = (sc.deliveries || []).map((d) => `${d.id}:${d.contract_id || ''}`).join(',');
    return `${active}|${builds}|${delivs}`;
  }

  function cloneBlueprint(bp) {
    return JSON.parse(JSON.stringify(bp));
  }

  function ensureScene() {
    const host = document.getElementById('factorySceneHost');
    if (!host) return null;
    if (!sceneCtrl) {
      sceneCtrl = mountFactoryScene(host, {
        onMachineClick: (machineId) => {
          if (machineId === 'parts') {
            selectTab?.('manufacturing');
            return;
          }
          const goodName =
            getRules()?.manufacturing?.industrial_goods?.find((g) => g.id === machineId)?.name || machineId;
          runBusy(async () => {
            await doAct(
              { type: 'produce_industrial_good', good_id: machineId, quantity: 5 },
              `产线投料排产 ${goodName} ×5`
            );
            sceneCtrl?.triggerBurst(machineId, `投料排产 ×5 ${goodName}`);
          });
        },
        onBayClick: (job) => {
          const card = document.querySelector(`[data-build-id="${job.id}"]`);
          if (card) {
            card.scrollIntoView({ behavior: 'smooth', block: 'center' });
            card.style.outline = '2px solid var(--amber)';
            setTimeout(() => { card.style.outline = ''; }, 1400);
          }
        },
        onIdleBayClick: () => {
          const state = getState();
          if (state?.ship_company?.contracts_active?.length) {
            document.getElementById('factoryActiveContracts')?.scrollIntoView({ behavior: 'smooth', block: 'center' });
          } else {
            selectTab?.('contracts');
          }
        },
      });
    }
    return sceneCtrl;
  }

  function ensureDraft() {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return null;
    if (!draft) {
      const first = state.ship_company.blueprints[0];
      if (first) {
        draft = cloneBlueprint(first);
      } else {
        const hull = rules.ship_parts.hulls[0];
        draft = {
          id: '',
          name: '新工程原型舰',
          hull_id: hull.id,
          slots: [],
          maturity: 0,
          built_count: 0,
          prototype_tested: false,
          created_on: state.date,
        };
      }
      const hull = rules.ship_parts.hulls.find((h) => h.id === draft.hull_id) || rules.ship_parts.hulls[0];
      selectedSlotId = hull?.slots?.[0]?.id || null;
    }
    return draft;
  }

  function openDeliveryCeremony(delivery) {
    if (!delivery) return;
    const backdrop = document.getElementById('ceremonyBackdrop');
    if (!backdrop) return;

    document.getElementById('ceremonyStamp').textContent =
      delivery.reward_trade > 0
        ? delivery.is_prototype
          ? '✅ 验收合格 · 首舰定型交付'
          : '✅ 验收合格 · 竣工交付'
        : '🔬 原型机下水试航通过';
    document.getElementById('ceremonyTitle').textContent = `${delivery.blueprint_name} — ${delivery.contract_title}`;
    document.getElementById('ceremonySub').textContent = `下水日期 ${delivery.date} · 接收方：${delivery.faction_name} · 船体 ${ROLE_LABELS[delivery.role] || delivery.role || '工业舰船'}`;

    const shipHost = document.getElementById('ceremonyShipHost');
    shipHost.replaceChildren(
      createShipSvg({
        hullId: delivery.hull_id || 'hull_utility',
        slots: delivery.slots_snapshot || [],
        stage: 4,
        showPlumes: true,
        backdropImage: 'assets/ship_launch_vista.jpg',
        backdropOpacity: 0.68,
        titleText: `${delivery.blueprint_name} · 正式下水出坞`,
        subtitleText: `交付至 ${delivery.faction_name} · ${delivery.date}`,
      })
    );

    const specs = delivery.specs_summary || {};
    const specsHost = document.getElementById('ceremonySpecs');
    specsHost.replaceChildren();
    const specBoxes = [
      ['满载加速度 / Δv', `${fmt(specs.acceleration_ms2)} m/s²`, `满载航程 ${fmt(specs.delta_v_ms)} m/s`],
      ['防护与可靠', `装甲 ${fmt(specs.armor)} · ${fmt(specs.reliability)}%`, `满载湿重 ${fmt(specs.wet_mass)} t`],
      [
        '结算入账',
        delivery.reward_trade > 0 ? `+${fmt2(delivery.reward_trade)} 贸易信用` : '内部原型无回款',
        `研发 ${Object.entries(delivery.rd_gained || {}).map(([k, v]) => `${k}+${fmt(v)}`).join(' / ') || '无'}${delivery.reputation_gained ? ` · 声望 +${delivery.reputation_gained}` : ''}`,
      ],
    ];
    for (const [k, v, sub] of specBoxes) {
      const b = el('div', null, 'metric-box');
      b.append(el('small', k), el('strong', v), el('small', sub));
      specsHost.append(b);
    }

    const settleHost = document.getElementById('ceremonySettlement');
    settleHost.replaceChildren();
    if (delivery.cost_breakdown && (delivery.cost_breakdown.total_bom_value > 0 || delivery.cost_breakdown.stock_used?.length)) {
      const profitStr = delivery.reward_trade > 0
        ? `单船估算毛利（回款 - 总料值）：${fmtSigned2(delivery.net_profit)} 贸易信用`
        : `原型试航总投入料值：${fmt2(delivery.total_bom_value)} 贸易信用`;
      settleHost.append(
        renderCostSlip(delivery.cost_breakdown, `交付成本与备料对账单 · ${profitStr}`)
      );
    }

    backdrop.hidden = false;
    window.dispatchEvent(new CustomEvent('starcompany:ceremony-change', { detail: { open: true } }));
  }

  async function refreshEvaluation() {
    const state = getState();
    if (!state || !draft) return;
    try {
      lastEval = await rpc('ship.evaluate', {
        save_id: state.save_id,
        blueprint: draft,
      });
      renderBlueprintCanvas();
      renderSlotInspector();
      renderEvaluation();
    } catch (err) {
      showBanner('error', err.message || String(err));
    }
  }

  function renderBlueprintCanvas() {
    const host = document.getElementById('designerBlueprintCanvas');
    const rules = getRules();
    if (!host || !rules || !draft) return;
    const hull = rules.ship_parts.hulls.find((h) => h.id === draft.hull_id) || rules.ship_parts.hulls[0];
    host.replaceChildren(
      createShipSvg({
        hullId: hull.id,
        slots: draft.slots,
        stage: 4,
        blueprintStyle: true,
        showPlumes: true,
        interactiveHullDef: hull,
        selectedSlotId,
        slotErrors: lastEval?.report?.slot_errors || {},
        titleText: `工程蓝图 · ${draft.name || '未命名'}（${hull.name}）`,
        subtitleText: `成熟度 Lv.${draft.maturity} · 累计建造 ${draft.built_count} 艘 · 点击任意槽位改装模块`,
        onSelectSlot: (slotId) => {
          selectedSlotId = slotId;
          renderBlueprintCanvas();
          renderSlotInspector();
        },
      })
    );
  }

  function renderSlotInspector() {
    const host = document.getElementById('designerSlotInspector');
    const state = getState();
    const rules = getRules();
    if (!host || !state || !rules || !draft) return;
    host.replaceChildren();

    const hull = rules.ship_parts.hulls.find((h) => h.id === draft.hull_id) || rules.ship_parts.hulls[0];
    const slot = hull.slots.find((s) => s.id === selectedSlotId) || hull.slots[0];
    if (!slot) return;
    selectedSlotId = slot.id;

    const installed = draft.slots.find((s) => s.slot_id === slot.id);
    const unlockedRd = new Set(state.rd.completed || []);
    const licensedProcs = new Set(state.ship_company.licensed_processes || []);
    const errMsg = lastEval?.report?.slot_errors?.[slot.id];

    const head = el('div', null, 'row');
    head.append(
      el('strong', `当前选中槽位：${slot.id} · ${ZONE_LABELS[slot.zone] || slot.zone}`),
      el('small', `邻接结构：${(slot.adjacent || []).join(', ')}`)
    );
    host.append(head);

    if (errMsg) {
      host.append(el('p', `❌ ${errMsg}`, 'neg'));
    }

    const controls = el('div', null, 'controls');
    controls.style.marginTop = '8px';

    const partLbl = el('label', '安装部件');
    const partSel = document.createElement('select');
    partSel.add(new Option('（留空此槽位）', ''));
    const sortedParts = [...rules.ship_parts.parts].sort((a, b) => {
      const aOk = a.allowed_zones.includes(slot.zone) ? 0 : 1;
      const bOk = b.allowed_zones.includes(slot.zone) ? 0 : 1;
      return aOk - bOk || a.name.localeCompare(b.name);
    });
    for (const p of sortedParts) {
      const zoneTag = p.allowed_zones.includes(slot.zone) ? '' : ' [区域不符]';
      const lockTag = p.prerequisite_rd && !unlockedRd.has(p.prerequisite_rd) ? ' [未研发]' : '';
      partSel.add(new Option(`${p.name}（${p.mass}t）${zoneTag}${lockTag}`, p.id));
    }
    partSel.value = installed?.part_id || '';
    partLbl.append(partSel);

    const procLbl = el('label', '制造工艺');
    const procSel = document.createElement('select');
    for (const pr of rules.manufacturing.processes) {
      const rdOk = !pr.prerequisite_rd || unlockedRd.has(pr.prerequisite_rd);
      const licOk = licensedProcs.has(pr.id);
      const tag = rdOk ? '' : licOk ? ' [已购授权]' : ' [需研发/授权]';
      procSel.add(new Option(`${pr.name}${tag}`, pr.id));
    }
    procSel.value = installed?.process_id || 'proc_standard';
    procSel.disabled = !partSel.value;
    procLbl.append(procSel);

    const applySlot = () => {
      draft.slots = draft.slots.filter((s) => s.slot_id !== slot.id);
      if (partSel.value) {
        draft.slots.push({
          slot_id: slot.id,
          part_id: partSel.value,
          process_id: procSel.value || 'proc_standard',
        });
      }
      procSel.disabled = !partSel.value;
      renderSlotsList();
      refreshEvaluation();
    };
    partSel.onchange = applySlot;
    procSel.onchange = applySlot;

    const clearBtn = el('button', '清空槽位');
    clearBtn.disabled = !partSel.value;
    clearBtn.onclick = () => {
      partSel.value = '';
      applySlot();
    };

    controls.append(partLbl, procLbl, clearBtn);
    host.append(controls);

    if (partSel.value) {
      const p = rules.ship_parts.parts.find((x) => x.id === partSel.value);
      if (p) {
        const mats = Object.entries(p.base_materials || {}).map(([k, v]) => `${k}×${v}`).join(' + ');
        host.append(
          el(
            'small',
            `部件参数：质量 ${p.mass}t · 发电 ${p.power_gen} / 耗电 ${p.power_draw} MW · 产热 ${p.heat_gen} / 散热 ${p.heat_dissipation} MW · 装甲 ${p.armor} · 原料 ${mats}`
          )
        );
      }
    }
  }

  function renderSlotsList() {
    const state = getState();
    const rules = getRules();
    const slotHost = document.getElementById('designerSlots');
    if (!slotHost || !state || !rules || !draft) return;
    slotHost.replaceChildren();

    const hull = rules.ship_parts.hulls.find((h) => h.id === draft.hull_id) || rules.ship_parts.hulls[0];
    for (const slot of hull.slots) {
      const installed = draft.slots.find((s) => s.slot_id === slot.id);
      const partName = installed
        ? rules.ship_parts.parts.find((p) => p.id === installed.part_id)?.name || installed.part_id
        : '（空槽位）';
      const procName = installed
        ? rules.manufacturing.processes.find((pr) => pr.id === installed.process_id)?.name || installed.process_id
        : '';
      const row = el('div', null, 'item-row');
      row.style.cursor = 'pointer';
      if (slot.id === selectedSlotId) {
        row.style.background = 'color-mix(in srgb, var(--accent) 10%, transparent)';
        row.style.padding = '8px';
        row.style.borderRadius = '6px';
      }
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `${slot.id} · ${ZONE_LABELS[slot.zone] || slot.zone}`),
        el('small', installed ? `${partName} [${procName}]` : '未安装模块 · 点击在蓝图上选装')
      );
      row.onclick = () => {
        selectedSlotId = slot.id;
        renderBlueprintCanvas();
        renderSlotInspector();
        renderSlotsList();
      };
      row.append(info, el('span', slot.id === selectedSlotId ? '编辑中' : '选择', 'badge'));
      slotHost.append(row);
    }
  }

  function renderDesigner() {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return;
    ensureDraft();

    const bpSelect = document.getElementById('designerBlueprintSelect');
    const bpList = state.ship_company.blueprints || [];
    bpSelect.replaceChildren(
      ...bpList.map((b) => new Option(`${b.name}（成熟度 ${b.maturity} · 已造 ${b.built_count}）`, b.id)),
      new Option('＋ 空白新蓝图', '__new__')
    );
    if (bpList.some((b) => b.id === draft.id)) bpSelect.value = draft.id;
    else bpSelect.value = '__new__';

    const hullSelect = document.getElementById('designerHullSelect');
    hullSelect.replaceChildren(
      ...rules.ship_parts.hulls.map((h) => new Option(`${h.name}（${ROLE_LABELS[h.role] || h.role} · 承重 ${h.max_structural_mass}t）`, h.id))
    );
    hullSelect.value = draft.hull_id;
    document.getElementById('designerNameInput').value = draft.name;

    renderBlueprintCanvas();
    renderSlotInspector();
    renderSlotsList();
    refreshEvaluation();
  }

  function renderEvaluation() {
    const host = document.getElementById('designerEval');
    if (!host) return;
    host.replaceChildren();
    if (!lastEval?.report) {
      host.append(el('small', '正在核算飞船工程参数与实时备料…'));
      return;
    }
    const r = lastEval.report;
    host.append(
      el(
        'div',
        r.valid
          ? '✅ 工程校验通过：位置、承重、能源与外壁散热均满足硬约束'
          : `❌ 工程校验拦截（${r.errors.length} 项硬错误，已在蓝图红框标出）`,
        r.valid ? 'banner info' : 'banner error'
      )
    );
    for (const err of r.errors || []) host.append(el('p', `• ${err}`, 'neg'));
    for (const warn of r.warnings || []) host.append(el('p', `⚠ ${warn}`, 'warn'));

    // Visual engineering gauges
    const gauges = el('div');
    const massRatio = r.wet_mass / Math.max(1, r.max_structural_mass);
    gauges.append(
      renderGauge(
        '结构满载湿重 / 最大承重',
        `${fmt(r.wet_mass)} / ${fmt(r.max_structural_mass)} t（干重 ${fmt(r.dry_mass)}t · 燃料 ${fmt(r.fuel_mass)}t）`,
        massRatio,
        massRatio > 1 ? 'is-bad' : massRatio > 0.9 ? 'is-warn' : ''
      ),
      renderGauge(
        '能源平衡（功耗 / 发电）',
        `发电 ${fmt(r.power_gen)} MW · 功耗 ${fmt(r.power_draw)} MW（余量 ${fmtSigned2(r.power_margin)}）`,
        r.power_draw / Math.max(1, r.power_gen),
        r.power_margin < 0 ? 'is-bad' : r.power_margin < 3 ? 'is-warn' : ''
      ),
      renderGauge(
        '外壁散热平衡（产热 / 散热）',
        `散热 ${fmt(r.heat_dissipation)} MW · 产热 ${fmt(r.heat_gen)} MW（余量 ${fmtSigned2(r.heat_margin)}）`,
        r.heat_gen / Math.max(1, r.heat_dissipation),
        r.heat_margin < 0 ? 'is-bad' : r.heat_margin < 6 ? 'is-warn' : ''
      )
    );
    host.append(gauges);

    const kpis = el('div', null, 'grid-3');
    kpis.style.marginTop = '10px';
    for (const [k, v, sub] of [
      ['满载加速度', `${fmt(r.acceleration_ms2)} m/s²`, `推力 ${fmt(r.total_thrust_kn)} kN · 比冲 ${fmt(r.effective_isp)}s`],
      ['满载航程 Δv', `${fmt(r.delta_v_ms)} m/s`, `加厚装甲将同步降低加速与航程`],
      ['装甲与可靠性', `${fmt(r.armor)} · ${fmt(r.reliability)}%`, `货舱 ${fmt(r.cargo_capacity)}t · 采矿 ${fmt(r.mining_power)} · 火力 ${fmt(r.firepower)}`],
    ]) {
      const box = el('div', null, 'metric-box');
      box.append(el('small', k), el('strong', v), el('small', sub));
      kpis.append(box);
    }
    host.append(kpis);

    const state = getState();
    const estMonths = Math.max(1, Math.ceil(r.total_labor_hours / Math.max(1, state?.ship_company?.shipyard_labor_capacity || 48)));
    host.append(
      el(
        'p',
        `预计船坞总工时：${r.total_labor_hours} 工时（当前船坞产能 ${state?.ship_company?.shipyard_labor_capacity || 48}/月，约需 ${estMonths} 个月走完 4 阶段）`
      )
    );

    if (lastEval.stock_breakdown) {
      const sb = lastEval.stock_breakdown;
      const bomFold = document.createElement('details');
      bomFold.className = 'fold-inline';
      bomFold.style.margin = '8px 0';
      const bomSum = document.createElement('summary');
      bomSum.textContent = `备料与补采估算 · 总料值 ${fmt2(sb.total_bom_value)}（库存抵扣 ${fmt2(sb.stock_value_used)} · 现金补采 ${fmt2(sb.cash_to_spend)}）`;
      bomFold.append(bomSum, renderCostSlip(sb, '按当前库存实时核算造船用料与现金补采'));
      host.append(bomFold);
    }

    // World pack contract acceptance preview
    const checks = lastEval.contract_checks || {};
    const allContracts = [
      ...(state?.ship_company?.contracts_active || []),
      ...(state?.ship_company?.contracts_available || []),
    ];
    if (allContracts.length) {
      host.append(el('h3', `当前世界包（${state.ship_company.world_pack_id}）订单验收实时对照`));
      for (const ctr of allContracts) {
        const res = checks[ctr.id];
        if (!res) continue;
        host.append(
          el(
            'p',
            `${res.passed ? '✅' : '❌'} ${ctr.title}（装甲≥${ctr.requirements.min_armor}, 加速≥${ctr.requirements.min_accel}, Δv≥${ctr.requirements.min_delta_v}）${
              res.passed ? ' · 可直接验收' : ' · ' + (res.reasons || []).join('；')
            }`,
            res.passed ? 'pos' : 'neg'
          )
        );
      }
    }
  }

  async function renderContractAssignmentList(host) {
    const state = getState();
    if (!host || !state) return;
    const sc = state.ship_company;
    const token = (contractRenderToken.get(host) || 0) + 1;
    contractRenderToken.set(host, token);
    host.replaceChildren();

    const deliveredContractIds = new Set(
      (sc.deliveries || []).map((d) => d.contract_id).filter(Boolean)
    );
    const activeContracts = (sc.contracts_active || []).filter(
      (c) => !deliveredContractIds.has(c.id)
    );
    const deliveredOrders = [...(sc.deliveries || [])]
      .filter((d) => Number(d.reward_trade || 0) > 0)
      .reverse();

    if (!activeContracts.length) {
      const empty = el('div');
      empty.append(
        el('p', '当前没有进行中的待排产或建造中订单。'),
        el('small', '可前往左侧「订单」承接新订单，或在「设计院」启动原型机试航。')
      );
      host.append(empty);
    }

    for (const ctr of activeContracts) {
      const activeBuild = (sc.shipyard_builds || []).find((b) => b.contract_id === ctr.id);
      const box = el('div', null, 'item-row');
      box.style.alignItems = 'stretch';
      box.style.flexDirection = 'column';

      const top = el('div', null, 'row');
      const titleBox = el('div');
      const remDays = ctr.days_remaining ?? ctr.months_remaining * 30;
      const metaEl = el(
        'small',
        `报酬 ${fmt2(ctr.reward_trade)} 贸易信用 · 剩余期限 ${remDays} 天（${ctr.months_remaining} 月）· 违约罚金 ${fmt2(ctr.penalty_trade)}`
      );
      metaEl.dataset.remContract = ctr.id;
      titleBox.append(el('strong', `${ctr.title} · ${ctr.faction_name}`), metaEl);
      top.append(titleBox);

      if (activeBuild) {
        const pct = Math.min(
          100,
          Math.round(
            ((activeBuild.completed_labor_exact ?? activeBuild.completed_labor ?? 0) /
              Math.max(1, activeBuild.total_labor || 1)) *
              100
          )
        );
        const stBadge = el(
          'span',
          `船坞建造中 · ${activeBuild.stage_name || '施工中'} (${pct}%)`,
          'badge emerald'
        );
        stBadge.dataset.buildStatusContract = ctr.id;
        top.append(stBadge);
        box.append(top);
        host.append(box);
        continue;
      }

      const controls = el('div', null, 'controls');
      const bpSel = document.createElement('select');
      // Default to first blueprint matching contract role
      for (const bp of sc.blueprints) {
        bpSel.add(new Option(bp.name, bp.id));
      }
      const roleMatch = sc.blueprints.find((b) => {
        const h = getRules()?.ship_parts?.hulls?.find((x) => x.id === b.hull_id);
        return h?.role === ctr.role;
      });
      if (roleMatch) bpSel.value = roleMatch.id;

      const autoCheck = document.createElement('input');
      autoCheck.type = 'checkbox';
      autoCheck.checked = true;
      const autoLbl = el('label');
      autoLbl.style.display = 'inline-flex';
      autoLbl.style.alignItems = 'center';
      autoLbl.style.gap = '4px';
      autoLbl.append(autoCheck, el('span', '缺料自动补采'));

      const startBtn = el('button', '🚀 入坞排产', 'primary');
      const previewSlot = el('div');

      const updateAssignPreview = async () => {
        const bp = sc.blueprints.find((b) => b.id === bpSel.value);
        if (!bp) return;
        const cacheKey = `${state.save_id}:${state.months_elapsed}:${bp.id}:${state.resources.trade}:${JSON.stringify(sc.industrial_goods)}`;
        let ev = evalCacheByBp.get(cacheKey);
        if (!ev) {
          try {
            ev = await rpc('ship.evaluate', { save_id: state.save_id, blueprint: bp });
            evalCacheByBp.set(cacheKey, ev);
          } catch {
            return;
          }
        }
        if (contractRenderToken.get(host) !== token || !host.contains(previewSlot)) {
          return;
        }
        previewSlot.replaceChildren();
        const chk = ev.contract_checks?.[ctr.id];
        if (chk && !chk.passed) {
          const warn = el('div', null, 'row');
          warn.style.marginTop = '4px';
          warn.append(
            el('small', `❌ 验收不通过：${(chk.reasons || []).join('；')}`, 'neg'),
            (() => {
              const fixBtn = el('button', '去设计院改装', 'cyan');
              fixBtn.onclick = () => {
                draft = cloneBlueprint(bp);
                selectTab?.('design');
                renderDesigner();
              };
              return fixBtn;
            })()
          );
          previewSlot.append(warn);
          startBtn.disabled = true;
        } else {
          startBtn.disabled = false;
          if (ev.stock_breakdown) {
            previewSlot.append(
              renderCostSlip(
                ev.stock_breakdown,
                `预计排产核算 · 报酬 ${fmt2(ctr.reward_trade)} · 估算毛利 ${fmtSigned2(ctr.reward_trade - ev.stock_breakdown.total_bom_value)}`
              )
            );
          }
        }
      };

      bpSel.onchange = updateAssignPreview;
      startBtn.onclick = () =>
        runBusy(async () => {
          await doAct(
            {
              type: 'start_shipyard_build',
              blueprint_id: bpSel.value,
              contract_id: ctr.id,
              auto_procure: autoCheck.checked,
            },
            `船坞排产「${ctr.title}」`
          );
          sceneCtrl?.triggerBurst('bay0', `入坞排产：${ctr.title}`);
        });

      controls.append(bpSel, autoLbl, startBtn);
      top.append(controls);
      box.append(top, previewSlot);
      host.append(box);
      updateAssignPreview();
    }

    // Delivered customer contracts archive (unmistakable post-delivery status sync)
    if (deliveredOrders.length) {
      const archWrap = el('div');
      archWrap.style.marginTop = '12px';
      archWrap.style.paddingTop = '10px';
      archWrap.style.borderTop = '1px dashed var(--rule)';
      archWrap.append(
        el('h3', `✅ 已交付订单归档（共 ${deliveredOrders.length} 笔）`)
      );
      for (const d of deliveredOrders.slice(0, 5)) {
        const row = el('div', null, 'item-row');
        const info = el('div', null, 'item-info');
        info.append(
          el('strong', `${d.contract_title} · ${d.faction_name}`),
          el(
            'small',
            `${d.date} 交付「${d.blueprint_name}」· 回款 +${fmt2(d.reward_trade)} 信用 · 估算毛利 ${fmtSigned2(d.net_profit)}`
          )
        );
        const right = el('div', null, 'controls');
        right.append(el('span', '✅ 已交付', 'badge emerald'));
        const viewBtn = el('button', '验收凭证');
        viewBtn.type = 'button';
        viewBtn.onclick = () => openDeliveryCeremony(d);
        right.append(viewBtn);
        row.append(info, right);
        archWrap.append(row);
      }
      host.append(archWrap);
    }
  }

  function renderFactoryQueueStrip(host, sc) {
    if (!host) return;
    const queue = sc.factory_queue || [];
    host.replaceChildren();
    if (!queue.length) return;

    const baseDaily = Math.max(1.0, (sc.factory_labor_capacity || 90) / 30);
    const activeMachines = new Set(queue.map((j) => j.machine_id));
    const perMachineDaily = Math.max(1.2, Math.min(baseDaily, (baseDaily * 1.35) / Math.max(1, activeMachines.size)));
    const seen = new Set();

    for (const job of queue) {
      const isWorking = !seen.has(job.machine_id);
      seen.add(job.machine_id);
      const total = Math.max(1, Number(job.total_labor || 1));
      const done = Number(job.completed_labor || 0);
      const pct = Math.min(100, Math.round((done / total) * 100));
      const remDays = Math.max(1, Math.ceil(Math.max(0, total - done) / perMachineDaily));

      const chip = el('div', null, 'fq-chip');
      const top = el('div', null, 'fq-chip-top');
      top.append(
        el('strong', `${job.label} ×${job.quantity}`),
        el('small', isWorking ? `${pct}% · 剩约 ${remDays} 天` : '排队待加工', isWorking ? 'pos' : '')
      );
      const bar = el('div', null, 'fq-chip-bar');
      const fill = el('div', null, 'fq-chip-fill');
      fill.style.width = `${Math.max(3, pct)}%`;
      bar.append(fill);
      chip.append(top, bar);
      host.append(chip);
    }
  }

  function renderFactoryView({ isDailyTick = false } = {}) {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return;
    const sc = state.ship_company;

    // 1. Update live orbital factory scene in-place (zero animation stutter!)
    const scene = ensureScene();
    scene?.update(state, rules, getClockInfo?.());

    // 1.5 Live factory machine queue progress strip
    renderFactoryQueueStrip(document.getElementById('factoryQueueHost'), sc);

    // 2. Shipyard 4-stage builds & transparent BOM slips
    const dailyCap = (sc.shipyard_labor_capacity || 40) / 30;
    const capBadge = document.getElementById('shipyardCapBadge');
    if (capBadge) {
      capBadge.textContent = `船坞 ${sc.shipyard_labor_capacity}h/月 (${dailyCap.toFixed(2)}h/日) · 在建 ${sc.shipyard_builds.length} 艘`;
    }

    const buildsHost = document.getElementById('factoryBuildsHost');
    if (buildsHost) {
      buildsHost.replaceChildren();
      if (!sc.shipyard_builds.length) {
        buildsHost.append(
          el('p', '轨道船坞当前空闲。'),
          el('small', '承接订单并点击「入坞排产」后，按空格启动时间即可实时观看 4 阶段按日焊接成型（备料 → 龙骨 → 动力热控 → 试航验收）。')
        );
      } else {
        for (const job of sc.shipyard_builds) {
          const exact = job.completed_labor_exact != null ? Number(job.completed_labor_exact) : Number(job.completed_labor || 0);
          const total = Math.max(1, Number(job.total_labor || 1));
          const pct = Math.min(100, (exact / total) * 100);
          const remLabor = Math.max(0, total - exact);
          const estDaysLeft = Math.max(1, Math.ceil(remLabor / Math.max(0.5, dailyCap)));

          const card = el('div', null, 'item-row');
          card.dataset.buildId = job.id;
          card.style.flexDirection = 'column';
          card.style.alignItems = 'stretch';

          const top = el('div', null, 'row');
          top.append(
            el('strong', `${job.blueprint_name}${job.contract_id ? ` · 订单 ${job.contract_id}` : ' · 内部原型试航'}`),
            el('span', `工时 ${exact.toFixed(1)}/${total} · 已建 ${job.days_elapsed || 0} 天 · 剩约 ${estDaysLeft} 天`, 'badge amber')
          );
          card.append(top);
          card.append(renderStageStepper(job));

          const track = el('div', null, 'progress-track');
          const fill = el('div', null, 'progress-fill');
          fill.style.width = `${pct.toFixed(1)}%`;
          track.append(fill);
          card.append(track);

          if (job.cost_breakdown) {
            const bomDet = document.createElement('details');
            bomDet.className = 'fold-inline';
            bomDet.style.marginTop = '6px';
            const bomSum = document.createElement('summary');
            bomSum.textContent = `备料核算 · 总料值 ${fmt2(job.cost_breakdown.total_bom_value)}（现金补采 ${fmt2(job.cost_breakdown.cash_to_spend)}）`;
            bomDet.append(bomSum, renderCostSlip(job.cost_breakdown, '本船入坞实际扣料与补采凭证'));
            card.append(bomDet);
          }

          if (job.stage_history?.length) {
            const det = document.createElement('details');
            det.className = 'fold-inline';
            det.style.marginTop = '4px';
            const sum = document.createElement('summary');
            sum.textContent = `阶段施工履历（${job.stage_history.length} 条）`;
            det.append(sum);
            for (const line of [...job.stage_history].reverse()) {
              det.append(el('small', `• ${line}`), document.createElement('br'));
            }
            card.append(det);
          }

          buildsHost.append(card);
        }
      }
    }

    const ordersTabBtn = document.getElementById('factoryTabOrdersBtn');
    if (ordersTabBtn) {
      const actN = (sc.contracts_active || []).length;
      ordersTabBtn.textContent = actN ? `待排产与归档 (${actN})` : '待排产与归档';
    }
    const galleryTabBtn = document.getElementById('factoryTabGalleryBtn');
    if (galleryTabBtn) {
      const delN = (sc.deliveries || []).length;
      galleryTabBtn.textContent = delN ? `已交付展厅 (${delN})` : '已交付展厅';
    }

    // Always re-render active contracts & gallery if contracts/builds/deliveries changed;
    // on pure mid-build daily ticks, update remaining days & build % in place without disrupting selects.
    const contractSig = contractStructuralSignature(sc);
    const shouldRefreshContracts = !isDailyTick || contractSig !== lastFactoryContractSig;
    if (shouldRefreshContracts) {
      lastFactoryContractSig = contractSig;
      renderContractAssignmentList(document.getElementById('factoryActiveContracts'));
    } else {
      const facHost = document.getElementById('factoryActiveContracts');
      if (facHost) {
        for (const ctr of sc.contracts_active || []) {
          const remEl = facHost.querySelector(`[data-rem-contract="${ctr.id}"]`);
          if (remEl) {
            const remDays = ctr.days_remaining ?? ctr.months_remaining * 30;
            remEl.textContent = `报酬 ${fmt2(ctr.reward_trade)} 贸易信用 · 剩余期限 ${remDays} 天（${ctr.months_remaining} 月）· 违约罚金 ${fmt2(ctr.penalty_trade)}`;
          }
          const stEl = facHost.querySelector(`[data-build-status-contract="${ctr.id}"]`);
          const activeBuild = (sc.shipyard_builds || []).find((b) => b.contract_id === ctr.id);
          if (stEl && activeBuild) {
            const pct = Math.min(
              100,
              Math.round(
                ((activeBuild.completed_labor_exact ?? activeBuild.completed_labor ?? 0) /
                  Math.max(1, activeBuild.total_labor || 1)) *
                  100
              )
            );
            stEl.textContent = `船坞建造中 · ${activeBuild.stage_name || '施工中'} (${pct}%)`;
          }
        }
      }
    }

    // 4. Delivered ships showcase gallery
    const gallery = document.getElementById('deliveredGallery');
    if (gallery && shouldRefreshContracts) {
      gallery.replaceChildren();
      const dels = [...(sc.deliveries || [])].reverse();
      if (!dels.length) {
        gallery.append(el('small', '尚无竣工飞船。完成第一艘建造后，成品飞船将陈列于此并自动暂停弹出下水验收仪式。'));
      } else {
        for (const d of dels.slice(0, 6)) {
          const card = el('div', null, 'gallery-card');
          card.append(
            createShipSvg({
              hullId: d.hull_id || 'hull_utility',
              slots: d.slots_snapshot || [],
              stage: 4,
              showPlumes: false,
            }),
            el('strong', d.blueprint_name),
            el('small', `${d.date} · ${d.contract_title}`),
            el(
              'small',
              d.reward_trade > 0
                ? `回款 +${fmt2(d.reward_trade)} · 估算毛利 ${fmtSigned2(d.net_profit)}`
                : `原型试航 · 工程研发点 +${fmt(d.rd_gained?.engineering || 0)}`,
              d.reward_trade > 0 ? 'pos' : 'warn'
            )
          );
          card.onclick = () => openDeliveryCeremony(d);
          gallery.append(card);
        }
      }
    }

    // 5. Transparent Company Financial & Material Audit Log
    const txHost = document.getElementById('factoryTxLog');
    if (txHost) {
      txHost.replaceChildren();
      const txs = [...(sc.financial_log || [])].reverse();
      if (!txs.length) {
        txHost.append(el('small', '尚无公司加工、排产或交付流水记录。'));
      } else {
        for (const tx of txs.slice(0, 14)) {
          const row = el('div', null, 'item-row');
          const info = el('div', null, 'item-info');
          info.append(
            el('strong', `${tx.date} · ${tx.title}`),
            el('small', tx.detail)
          );
          const cashBadge = el(
            'span',
            tx.cash_delta === 0 ? '库存流转' : `${fmtSigned2(tx.cash_delta)} 信用`,
            tx.cash_delta > 0 ? 'badge emerald' : tx.cash_delta < 0 ? 'badge danger' : 'badge'
          );
          row.append(info, cashBadge);
          txHost.append(row);
        }
      }
    }
  }

  function renderManufacturing({ isDailyTick = false } = {}) {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return;
    const sc = state.ship_company;
    const unlockedRd = new Set(state.rd.completed || []);
    const licensedProcs = new Set(sc.licensed_processes || []);
    const ownedImps = new Set(sc.unlocked_improvements || []);

    const dailyFac = ((sc.factory_labor_capacity || 90) / 30).toFixed(1);
    document.getElementById('factoryLaborBadge').textContent = `产线日产能 ${dailyFac}h/日（${sc.factory_labor_capacity}h/月）· 队列 ${(sc.factory_queue || []).length}/12 · 船坞 ${sc.shipyard_labor_capacity}h/月`;
    renderFactoryQueueStrip(document.getElementById('mfgQueueHost'), sc);
    if (isDailyTick) return;

    // Turn-1 Playable Workshop Improvements / Utility Patents
    const impHost = document.getElementById('workshopImprovementsHost');
    if (impHost) {
      impHost.replaceChildren();
      for (const imp of rules.manufacturing.workshop_improvements || []) {
        const owned = ownedImps.has(imp.id);
        const card = el('div', null, `improvement-card${owned ? ' is-owned' : ''}`);
        let canAfford = Number(state.resources?.trade || 0) + 0.001 >= imp.cost_trade;
        const mats = Object.entries(imp.cost_materials || {})
          .map(([k, v]) => {
            const label =
              rules.manufacturing.industrial_goods.find((g) => g.id === k)?.name ||
              rules.resources.find((r) => r.id === k)?.name ||
              k;
            const have = sc.industrial_goods?.[k] ?? Number(state.resources?.[k] || 0);
            if (have + 0.001 < v) canAfford = false;
            return `${label}×${v}（现有 ${fmt(have)}）`;
          })
          .join(' + ');
        const buffs = [];
        if (imp.shipyard_efficiency_bonus > 0) buffs.push(`船坞效率 +${Math.round(imp.shipyard_efficiency_bonus * 100)}%`);
        if (imp.thermal_bonus > 0) buffs.push(`全舰散热 +${Math.round(imp.thermal_bonus * 100)}%`);
        if (imp.reliability_bonus > 0) buffs.push(`蓝图可靠 +${imp.reliability_bonus}%`);
        if (imp.factory_labor_bonus > 0) buffs.push(`产线工时 +${imp.factory_labor_bonus}/月`);
        buffs.push(`自动注册实用专利（月版税 ${fmt2(imp.royalty_per_month)}/家）`);

        const top = el('div');
        top.append(
          el('strong', imp.name),
          el('small', imp.tagline),
          el('p', buffs.join(' · '), 'pos')
        );
        const foot = el('div', null, 'row');
        foot.append(el('small', `投入：${fmt2(imp.cost_trade)} 信用${mats ? ` + ${mats}` : ''}`));
        if (owned) {
          foot.append(el('span', '✅ 已落地并获专利', 'badge emerald'));
        } else {
          const btn = el('button', canAfford ? '立即投入并申请专利' : '材料/信用不足', canAfford ? 'primary' : '');
          btn.disabled = !canAfford;
          btn.onclick = () =>
            runBusy(() =>
              doAct(
                { type: 'unlock_workshop_improvement', improvement_id: imp.id },
                `落地实用专利「${imp.name}」`
              )
            );
          foot.append(btn);
        }
        card.append(top, foot);
        impHost.append(card);
      }
    }

    // Layer 1 goods
    const l1Host = document.getElementById('layer1GoodsList');
    l1Host.replaceChildren();
    for (const g of rules.manufacturing.industrial_goods) {
      const stock = sc.industrial_goods[g.id] || 0;
      const price = sc.market_prices[g.id] || g.base_price;
      const inputsText = Object.entries(g.inputs).map(([k, v]) => `${k} ${v}`).join(' + ');
      const row = el('div', null, 'item-row');
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `${g.name}（库存 ${fmt(stock)} · 市场价 ${fmt2(price)}）`),
        el('small', `单件配方：${inputsText} · ${g.labor_hours} 工时 · ${g.description}`)
      );
      const acts = el('div', null, 'controls');
      for (const qty of [5, 15]) {
        const b = el('button', `投料排产 ×${qty}`);
        b.onclick = () =>
          runBusy(async () => {
            await doAct({ type: 'produce_industrial_good', good_id: g.id, quantity: qty }, `产线投料排产 ${g.name} ×${qty}`);
            sceneCtrl?.triggerBurst(g.id, `投料排产 ×${qty} ${g.name}`);
          });
        acts.append(b);
      }
      row.append(info, acts);
      l1Host.append(row);
    }

    // Layer 2 parts selector & inventory
    const partSel = document.getElementById('mfgPartSelect');
    const prevPart = partSel.value;
    partSel.replaceChildren(
      ...rules.ship_parts.parts.map((p) => {
        const locked = p.prerequisite_rd && !unlockedRd.has(p.prerequisite_rd);
        return new Option(`${p.name}${locked ? ' [需研发]' : ''}`, p.id);
      })
    );
    if (prevPart) partSel.value = prevPart;

    const procSel = document.getElementById('mfgProcessSelect');
    const prevProc = procSel.value;
    procSel.replaceChildren(
      ...rules.manufacturing.processes.map((pr) => {
        const rdOk = !pr.prerequisite_rd || unlockedRd.has(pr.prerequisite_rd);
        const licOk = licensedProcs.has(pr.id);
        const tag = rdOk ? '' : licOk ? ' [已购授权]' : ' [需研发/授权]';
        return new Option(
          `${pr.name}（重×${pr.mass_mult} 效×${pr.performance_mult} 本×${pr.cost_mult}）${tag}`,
          pr.id
        );
      })
    );
    if (prevProc) procSel.value = prevProc;

    const invHost = document.getElementById('layer2PartsInv');
    invHost.replaceChildren();
    const entries = Object.entries(sc.parts_inventory || {});
    if (!entries.length) {
      invHost.append(el('small', '暂无预制零部件库存（船坞排产时会自动优先用库存原料现造，并在对账单中逐项列出）。'));
    } else {
      for (const [key, qty] of entries) {
        const [pid, procId] = key.split('@');
        const pName = rules.ship_parts.parts.find((x) => x.id === pid)?.name || pid;
        const prName = rules.manufacturing.processes.find((x) => x.id === procId)?.name || procId;
        invHost.append(el('span', `${pName} [${prName}] × ${qty}`, 'flag-pill tag-emerald'));
      }
    }

    // Patents & Two-way Licensing Center
    const patHost = document.getElementById('patentsPanel');
    patHost.replaceChildren();

    // 1) All currently registered patents in the sector (player utility patents + player/NPC process patents)
    if (sc.patents?.length) {
      patHost.append(el('h3', '当前星区已生效专利与授权合约'));
      for (const pat of sc.patents) {
        const isMine = pat.owner_id === 'player';
        const iLicensed = pat.licensees.includes('player');
        const canPromote = isMine && sc.npc_companies.some((n) => !pat.licensees.includes(n.id) && !n.unlocked_processes.includes(pat.process_id));
        const row = el('div', null, 'item-row');
        const info = el('div', null, 'item-info');
        const licNames = pat.licensees
          .map((id) => (id === 'player' ? state.company_name : sc.npc_companies.find((n) => n.id === id)?.name || id))
          .join('、');
        info.append(
          el(
            'strong',
            `${pat.kind === 'workshop' ? '[实用专利] ' : '[核心工艺] '}${pat.process_name}（持有人：${pat.owner_name}）`
          ),
          el(
            'small',
            `月授权费 ${fmt2(pat.royalty_per_month)}/家 · 累计版税 ${fmt2(pat.total_royalties_earned)} · 签约方（${pat.licensees.length}）：${licNames || '暂无'}`,
            isMine ? 'pos' : ''
          )
        );
        const acts = el('div', null, 'controls');
        if (isMine) {
          if (canPromote) {
            const proBtn = el('button', '📣 商业路演推广（30 信用）', 'cyan');
            proBtn.onclick = () =>
              runBusy(() => doAct({ type: 'promote_patent', patent_id: pat.id }, `推广专利「${pat.process_name}」`));
            acts.append(proBtn);
          } else {
            acts.append(el('span', '星区全员已签约', 'badge emerald'));
          }
        } else if (pat.kind === 'process') {
          if (iLicensed) {
            acts.append(el('span', '已引进使用中', 'badge emerald'));
          } else {
            const licBtn = el('button', `签约引进工艺（月费 ${fmt2(pat.royalty_per_month)}）`, 'primary');
            licBtn.onclick = () =>
              runBusy(() => doAct({ type: 'license_patent', patent_id: pat.id }, `引进工艺授权「${pat.process_name}」`));
            acts.append(licBtn);
          }
        }
        row.append(info, acts);
        patHost.append(row);
      }
    }

    // 2) Unregistered Tier-2 R&D Process Patents
    patHost.append(el('h3', '核心 Tier-2 工艺专利（研发结项后可独占注册，或待 NPC 率先研发后付费引进）'));
    for (const pr of rules.manufacturing.processes) {
      if (!pr.patentable) continue;
      if ((sc.patents || []).some((p) => p.process_id === pr.id)) continue;
      const unlocked = !pr.prerequisite_rd || unlockedRd.has(pr.prerequisite_rd);
      const rdName = rules.rd_projects.find((x) => x.id === pr.prerequisite_rd)?.name || pr.prerequisite_rd;
      const row = el('div', null, 'item-row');
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `${pr.name}（月授权费 ${fmt2(pr.royalty_per_month)}/家）`),
        el('small', `${pr.description}${unlocked ? ' · ✅ 已完成前置研发' : ` · 需先结项研发「${rdName}」`}`)
      );
      const b = el('button', unlocked ? '注册专利（80 信用）' : '待研发结项', unlocked ? 'primary' : '');
      b.disabled = !unlocked;
      b.onclick = () =>
        runBusy(() => doAct({ type: 'register_patent', process_id: pr.id }, `登记核心专利 ${pr.name}`));
      row.append(info, b);
      patHost.append(row);
    }
  }

  function renderContractsAndMarket() {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return;
    const sc = state.ship_company;

    // World pack switcher
    const wpSelect = document.getElementById('activeWorldPackSelect');
    wpSelect.replaceChildren(...rules.world_packs.map((w) => new Option(w.name, w.id)));
    wpSelect.value = sc.world_pack_id;
    const activePack = rules.world_packs.find((w) => w.id === sc.world_pack_id);
    document.getElementById('activeWorldPackDesc').textContent = activePack
      ? `${activePack.tagline}（战争烈度 ${(activePack.war_intensity * 100).toFixed(0)}%）`
      : '';

    // Regional price strip
    const priceStrip = document.getElementById('regionalPriceStrip');
    priceStrip.replaceChildren();
    for (const [k, v] of Object.entries(sc.market_prices || {})) {
      const label =
        rules.resources.find((r) => r.id === k)?.name ||
        rules.manufacturing.industrial_goods.find((g) => g.id === k)?.name ||
        k;
      priceStrip.append(el('span', `${label}: ${fmt2(v)}`, 'flag-pill'));
    }

    // Differentiated Open Contract Cards Grid (visual ship silhouette + concise spec chips)
    const ROLE_TO_HULL = {
      mining: 'hull_utility',
      transport: 'hull_freighter',
      warship: 'hull_corvette',
    };
    const openHost = document.getElementById('openContractsList');
    openHost.replaceChildren();
    for (const ctr of sc.contracts_available || []) {
      const r = ctr.requirements;
      const rdStr = Object.entries(ctr.rd_reward || {}).map(([k, v]) => `${k}+${fmt(v)}`).join(' · ');
      const card = el('article', null, `contract-card role-${ctr.role}`);

      const top = el('div');
      const head = el('div', null, 'row');
      head.append(
        el('span', ROLE_LABELS[ctr.role] || ctr.role, ctr.role === 'warship' ? 'badge danger' : ctr.role === 'mining' ? 'badge amber' : 'badge'),
        el('strong', `${fmt2(ctr.reward_trade)} 信用`, 'pos')
      );
      top.append(head);

      const heroRow = el('div', null, 'contract-hero-row');
      const hullPreview = el('div', null, 'contract-hull-thumb');
      hullPreview.append(
        createShipSvg({
          hullId: ROLE_TO_HULL[ctr.role] || 'hull_utility',
          slots: [],
          stage: 4,
          showPlumes: false,
        })
      );
      const titleCol = el('div', null, 'contract-title-col');
      const openDays = ctr.days_remaining ?? ctr.months_remaining * 30;
      titleCol.append(
        el('h3', ctr.title),
        el('small', `${ctr.faction_name} · 交期 ${openDays} 天 · 研发 ${rdStr}`)
      );
      heroRow.append(hullPreview, titleCol);
      top.append(heroRow);

      if (ctr.tags?.length) {
        const tagRow = el('div', null, 'contract-tag-row');
        for (const t of ctr.tags.slice(0, 3)) {
          tagRow.append(el('span', t, 'flag-pill tag-amber'));
        }
        top.append(tagRow);
      }

      // Concise Scheme 3A Provenance Pill + Map Jump
      if (ctr.trace_reason || ctr.source_kind) {
        const isEvent = ctr.source_kind === 'event_special';
        const layerNames = {
          commercial_replacement: '商船换新',
          naval_attrition: '战损补编',
          megaproject: '重大工程',
          pop_logistics: '商路运力',
          event_special: '突发特单',
        };
        const origName = rules.systems?.find((s) => s.id === ctr.origin_system)?.name || ctr.origin_system || '';
        const destName = rules.systems?.find((s) => s.id === ctr.dest_system)?.name || ctr.dest_system || '';
        const traceBox = el('div', null, `contract-trace-box${isEvent ? ' is-event' : ''}`);
        if (ctr.trace_reason) traceBox.title = ctr.trace_reason;
        const tHead = el('div', null, 'row');
        tHead.append(
          el(
            'span',
            isEvent
              ? '突发特单'
              : `溯源 · ${layerNames[ctr.source_layer] || '实体缺口'}`,
            isEvent ? 'badge amber' : 'badge emerald'
          )
        );
        if (ctr.origin_system) {
          const rBtn = el(
            'button',
            `${origName}${destName && destName !== origName ? `→${destName}` : ''}${ctr.route_hops ? ` (${ctr.route_hops}跳)` : ''} ↗`,
            'eco-map-jump'
          );
          rBtn.type = 'button';
          rBtn.title = '在星图定位发单航线';
          rBtn.onclick = () => focusMapSystem?.(ctr.origin_system);
          tHead.append(rBtn);
        }
        traceBox.append(tHead);
        top.append(traceBox);
      }

      const specs = el('div', null, 'contract-specs');
      const items = [
        `甲≥${r.min_armor}`,
        `速≥${r.min_accel}`,
        `Δv≥${r.min_delta_v}`,
        `稳≥${r.min_reliability}%`,
      ];
      if (r.min_cargo > 0) items.push(`舱≥${r.min_cargo}t`);
      if (r.min_mining > 0) items.push(`矿≥${r.min_mining}`);
      if (r.min_firepower > 0) items.push(`火≥${r.min_firepower}`);
      for (const s of items) specs.append(el('span', s, 'flag-pill'));
      top.append(specs);

      const foot = el('div', null, 'row');
      foot.style.marginTop = '8px';
      foot.append(el('small', `罚金 ${fmt2(ctr.penalty_trade)} · 声望 +${ctr.reputation_reward}`));
      const acceptBtn = el('button', '承接订单', 'primary');
      acceptBtn.onclick = () =>
        runBusy(async () => {
          await doAct({ type: 'accept_contract', contract_id: ctr.id }, `承接订单「${ctr.title}」`);
        });
      foot.append(acceptBtn);

      card.append(top, foot);
      openHost.append(card);
    }

    // Active contracts assignment panel in Contracts view too
    lastBoardContractSig = contractStructuralSignature(sc);
    renderContractAssignmentList(document.getElementById('activeContractsList'));

    // Factions
    const facHost = document.getElementById('factionsList');
    facHost.replaceChildren();
    for (const f of Object.values(sc.factions || {})) {
      const box = el('div', null, 'metric-box');
      box.append(
        el('small', `${f.name}（${ROLE_LABELS[f.role] || f.role}）`),
        el('strong', `关系 ${f.reputation >= 0 ? '+' : ''}${f.reputation}`),
        el('small', `累计交付 ${f.completed_contracts} 艘`)
      );
      facHost.append(box);
    }

    // Visual NPC Competitor Strength Bars (surface layer) + Full Table (collapsed layer)
    const npcVisual = document.getElementById('npcCompetitorsVisual');
    if (npcVisual) {
      npcVisual.replaceChildren();
      const npcs = sc.npc_companies || [];
      const maxWorth = Math.max(1, ...npcs.map((n) => Number(n.net_worth || 0)));
      for (const npc of npcs) {
        const pct = Math.max(8, Math.round((Number(npc.net_worth || 0) / maxWorth) * 100));
        const roles = `矿${npc.deliveries_by_role?.mining || 0} · 货${npc.deliveries_by_role?.transport || 0} · 战${npc.deliveries_by_role?.warship || 0}`;
        const card = el('div', null, 'rival-card');
        const head = el('div', null, 'row');
        head.append(
          el('strong', npc.name),
          el('span', npc.strategy, 'badge')
        );
        const stat = el('div', null, 'row');
        stat.style.marginTop = '4px';
        stat.append(
          el('small', `净资产 ${fmt2(npc.net_worth)} · 现金 ${fmt2(npc.cash)}`),
          el('small', `交付 ${npc.total_deliveries} 艘（${roles}）`, 'pos')
        );
        const bar = el('div', null, 'mini-meter-track');
        bar.style.margin = '7px 0 5px';
        const fill = el('div', null, 'mini-meter-fill is-ok');
        fill.style.width = `${pct}%`;
        bar.append(fill);
        card.append(
          head,
          stat,
          bar,
          el('small', `专利 ${npc.patents_owned} · 版税收入 ${fmt2(npc.royalty_income_total)} · ${npc.last_action_note || '待命'}`)
        );
        npcVisual.append(card);
      }
    }

    const npcBody = document.getElementById('npcCompetitorsBody');
    npcBody.replaceChildren();
    for (const npc of sc.npc_companies || []) {
      const tr = npcBody.insertRow();
      const roles = `矿${npc.deliveries_by_role?.mining || 0}/货${npc.deliveries_by_role?.transport || 0}/战${npc.deliveries_by_role?.warship || 0}`;
      for (const cell of [
        `${npc.name} (${npc.strategy})`,
        fmt2(npc.cash),
        fmt2(npc.net_worth),
        `${npc.total_deliveries} (${roles})`,
        `${npc.patents_owned} / 收${fmt2(npc.royalty_income_total)}`,
        npc.last_action_note,
      ]) {
        tr.insertCell().textContent = cell;
      }
    }

    if (!benchmarkRunning) renderBenchmark();
  }

  function renderBenchmark() {
    const host = document.getElementById('benchmarkOutput');
    if (!host) return;
    host.replaceChildren();
    if (!benchmarkResult) {
      host.append(el('small', '点击右上角按钮可纯无头推演 10 年（120 个月），即时展示价格稳态曲线与多策略 NPC 差异化报告。'));
      return;
    }
    const b = benchmarkResult;
    host.append(
      el(
        'div',
        `✅ 10 年无头跑测完成：世界包「${b.world_pack_id}」· 推演 ${b.months_simulated} 个月（至 ${b.final_date}）· 综合价格指数稳态区间 [${fmt2(b.price_index_range.min)}x, ${fmt2(b.price_index_range.max)}x] · 登记专利 ${(b.patents || []).length} 项`,
        'banner info'
      )
    );

    if (b.market_history?.length > 1) {
      host.append(createBenchmarkChartSvg(b.market_history));
    }

    const grid = el('div', null, 'grid-3');
    for (const npc of b.npc_companies || []) {
      const roles = `矿${npc.deliveries_by_role?.mining || 0} / 货${npc.deliveries_by_role?.transport || 0} / 战${npc.deliveries_by_role?.warship || 0}`;
      const box = el('div', null, 'metric-box');
      box.append(
        el('small', `${npc.name} [${npc.strategy}]`),
        el('strong', `净资产 ${fmt2(npc.net_worth)}`),
        el('small', `现金 ${fmt2(npc.cash)} · 船坞 ${npc.shipyard_capacity}`),
        el('small', `交付 ${npc.total_deliveries} 艘（${roles}）`),
        el('small', `专利 ${npc.patents_owned} · 版税收入 ${fmt2(npc.royalty_income_total)} / 支付 ${fmt2(npc.royalty_paid_total)}`)
      );
      grid.append(box);
    }
    host.append(grid);

    if (b.ecosystem_summary) {
      const es = b.ecosystem_summary;
      const typeLabels = {
        mining_corp: '采矿',
        energy_corp: '能源',
        materials_processor: '材料加工',
        parts_manufacturer: '部件制造',
        design_studio: '设计工作室',
        assembly_contractor: '总装代工',
        shipyard: '区域船厂',
        transport_line: '星际航运',
      };
      const distText = Object.entries(es.by_type || {})
        .map(([k, v]) => `${typeLabels[k] || k} ${v} 家`)
        .join(' · ');
      const ecoCard = el('div', null, 'metric-box');
      ecoCard.style.marginTop = '10px';
      ecoCard.append(
        el('small', '10 年全产业链生态自然演化稳态'),
        el('strong', `期末存续 ${es.total_companies} 家（控制带 5~16 家）· 新设 ${es.total_births} · 转型 ${es.total_pivots} · 破产退市 ${es.total_exits}`),
        el('small', distText || '全产业链均衡分布')
      );
      host.append(ecoCard);
    }

    if (b.macro_summary) {
      const ms = b.macro_summary;
      const totDeliv = (b.npc_companies || []).reduce((s, n) => s + Number(n.total_deliveries || 0), 0);
      const macroCard = el('div', null, 'metric-box');
      macroCard.style.marginTop = '10px';
      macroCard.append(
        el('small', '10 年五层消费端、独立国库与 1A/2A/3A 稳态检验'),
        el(
          'strong',
          `10 年 L3 总交付 ${totDeliv} 艘 · 1A 商船拆解换新 ${ms.total_commercial_scrapped} 艘 · 3A 物理溯源订单占比 ${(ms.physical_contract_ratio * 100).toFixed(1)}%`
        ),
        el(
          'small',
          `6 国平均财政储备 ${Number(ms.avg_reserve_months).toFixed(1)} 月 · 战债余额 ${fmt2(ms.total_war_bonds)} · 竣工重大工程 ${ms.total_megaprojects_completed} 项 · 贸易门托底/投放 ${ms.trade_gate_floor_hits}/${ms.trade_gate_ceil_hits} 次 · 货币状态：${ms.monetary_health}`
        )
      );
      host.append(macroCard);
    }
  }

  function bind() {
    const closeCeremony = () => {
      const bd = document.getElementById('ceremonyBackdrop');
      if (bd) bd.hidden = true;
      window.dispatchEvent(new CustomEvent('starcompany:ceremony-change', { detail: { open: false } }));
    };

    document.getElementById('closeCeremonyBtn')?.addEventListener('click', closeCeremony);
    document.getElementById('ceremonyBackdrop')?.addEventListener('click', (e) => {
      if (e.target.id === 'ceremonyBackdrop') closeCeremony();
    });

    document.getElementById('designerBlueprintSelect').onchange = (e) => {
      const state = getState();
      const rules = getRules();
      if (e.target.value === '__new__') {
        const hull = rules.ship_parts.hulls[0];
        draft = {
          id: '',
          name: '新工程原型舰',
          hull_id: hull.id,
          slots: [],
          maturity: 0,
          built_count: 0,
          prototype_tested: false,
          created_on: state.date,
        };
        selectedSlotId = hull.slots[0]?.id || null;
      } else {
        const bp = state.ship_company.blueprints.find((b) => b.id === e.target.value);
        if (bp) {
          draft = cloneBlueprint(bp);
          const hull = rules.ship_parts.hulls.find((h) => h.id === draft.hull_id);
          selectedSlotId = hull?.slots?.[0]?.id || null;
        }
      }
      renderDesigner();
    };

    document.getElementById('designerHullSelect').onchange = (e) => {
      if (!draft) return;
      draft.hull_id = e.target.value;
      draft.slots = [];
      const hull = getRules()?.ship_parts?.hulls?.find((h) => h.id === draft.hull_id);
      selectedSlotId = hull?.slots?.[0]?.id || null;
      renderDesigner();
    };

    document.getElementById('designerNameInput').oninput = (e) => {
      if (draft) {
        draft.name = e.target.value;
        renderBlueprintCanvas();
      }
    };

    document.getElementById('saveBlueprintBtn').onclick = () =>
      runBusy(async () => {
        if (!draft) return;
        await doAct({ type: 'save_blueprint', blueprint: draft }, `保存蓝图「${draft.name}」`);
        const saved = getState().ship_company.blueprints.find((b) => b.name === draft.name);
        if (saved) draft = cloneBlueprint(saved);
        renderDesigner();
      });

    document.getElementById('buildPrototypeBtn').onclick = () =>
      runBusy(async () => {
        if (!draft || !draft.id) {
          throw new Error('请先点击「保存蓝图」，再安排原型机入坞试航。');
        }
        await doAct(
          { type: 'start_shipyard_build', blueprint_id: draft.id, contract_id: null, auto_procure: true },
          `原型机「${draft.name}」入坞试航`
        );
        selectTab?.('factory');
        sceneCtrl?.triggerBurst('bay0', `原型机入坞：${draft.name}`);
      });

    document.getElementById('mfgPartForm').onsubmit = (e) => {
      e.preventDefault();
      runBusy(async () => {
        await doAct(
          {
            type: 'produce_ship_part',
            part_id: document.getElementById('mfgPartSelect').value,
            process_id: document.getElementById('mfgProcessSelect').value,
            quantity: Number(document.getElementById('mfgPartQty').value),
          },
          '预制飞船零部件加入产线队列'
        );
        sceneCtrl?.triggerBurst('parts', '零部件排产中');
      });
    };

    document.getElementById('switchWorldPackBtn').onclick = () =>
      runBusy(() =>
        doAct(
          {
            type: 'switch_world_pack',
            world_pack_id: document.getElementById('activeWorldPackSelect').value,
          },
          '切换世界包规则与市场验收标准'
        )
      );

    // Non-reloading benchmark runner with instant visual progress indicator & live timer
    document.getElementById('runBenchmarkBtn').onclick = async () => {
      if (benchmarkRunning) return;
      benchmarkRunning = true;
      const btn = document.getElementById('runBenchmarkBtn');
      const host = document.getElementById('benchmarkOutput');
      const packId = getState()?.ship_company?.world_pack_id || 'frontier_trade';
      const origText = btn.textContent;
      btn.disabled = true;
      btn.textContent = '⏳ 正在推演 120 个月…';

      const startedAt = performance.now();
      const loadCard = el('div', null, 'bench-loading');
      const spin = el('div', null, 'spinner');
      const msgBox = el('div');
      const timerTxt = el('small', '已用时 0.0s · 页面不会刷新重载，请稍候…');
      msgBox.append(
        el('strong', `正在运行「${packId}」世界包 10 年（120 月）纯 NPC 无头经济仿真`),
        document.createElement('br'),
        timerTxt
      );
      loadCard.append(spin, msgBox);
      host.replaceChildren(loadCard);

      const tickId = setInterval(() => {
        const sec = ((performance.now() - startedAt) / 1000).toFixed(1);
        timerTxt.textContent = `已用时 ${sec}s · Rust+Lua 正在逐月模拟多策略船厂博弈与市场出清…`;
      }, 100);

      // Yield a paint frame so the loading state appears instantaneously before RPC starts.
      await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 20)));

      try {
        benchmarkResult = await rpc('sim.headless_benchmark', {
          world_pack_id: packId,
          months: 120,
        });
        renderBenchmark();
        showBanner('info', `已完成「${packId}」世界包 10 年（120 个月）无头经济稳态检验`);
      } catch (err) {
        host.replaceChildren(el('div', `❌ 跑测失败：${err.message || err}`, 'banner error'));
        showBanner('error', err.message || String(err));
      } finally {
        clearInterval(tickId);
        benchmarkRunning = false;
        btn.disabled = false;
        btn.textContent = origText;
      }
    };
  }

  return {
    bind,
    openDeliveryCeremony,
    syncClock() {
      const state = getState();
      const rules = getRules();
      if (sceneCtrl && state && rules) {
        sceneCtrl.update(state, rules, getClockInfo?.());
      }
    },
    triggerFactoryBurst(machineId, toastText = '', tone = null) {
      sceneCtrl?.triggerBurst(machineId, toastText, tone);
    },
    resetDraft() {
      draft = null;
      selectedSlotId = null;
      lastEval = null;
      evalCacheByBp.clear();
      lastFactoryContractSig = '';
      lastBoardContractSig = '';
    },
    syncTab(tab) {
      if (tab === 'factory') {
        renderFactoryView({ isDailyTick: false });
      } else if (tab === 'contracts') {
        renderContractsAndMarket();
      } else if (tab === 'manufacturing') {
        renderManufacturing({ isDailyTick: false });
      } else if (tab === 'design') {
        renderDesigner();
      }
    },
    renderAll({ isDailyTick = false } = {}) {
      if (isDailyTick) {
        renderFactoryView({ isDailyTick: true });
        renderManufacturing({ isDailyTick: true });
        const sc = getState()?.ship_company;
        const sig = contractStructuralSignature(sc);
        if (sig !== lastBoardContractSig) {
          renderContractsAndMarket();
        } else if (sc) {
          const boardHost = document.getElementById('activeContractsList');
          if (boardHost) {
            for (const ctr of sc.contracts_active || []) {
              const remEl = boardHost.querySelector(`[data-rem-contract="${ctr.id}"]`);
              if (remEl) {
                const remDays = ctr.days_remaining ?? ctr.months_remaining * 30;
                remEl.textContent = `报酬 ${fmt2(ctr.reward_trade)} 贸易信用 · 剩余期限 ${remDays} 天（${ctr.months_remaining} 月）· 违约罚金 ${fmt2(ctr.penalty_trade)}`;
              }
              const stEl = boardHost.querySelector(`[data-build-status-contract="${ctr.id}"]`);
              const activeBuild = (sc.shipyard_builds || []).find((b) => b.contract_id === ctr.id);
              if (stEl && activeBuild) {
                const pct = Math.min(
                  100,
                  Math.round(
                    ((activeBuild.completed_labor_exact ?? activeBuild.completed_labor ?? 0) /
                      Math.max(1, activeBuild.total_labor || 1)) *
                      100
                  )
                );
                stEl.textContent = `船坞建造中 · ${activeBuild.stage_name || '施工中'} (${pct}%)`;
              }
            }
          }
        }
        return;
      }
      evalCacheByBp.clear();
      renderFactoryView({ isDailyTick: false });
      renderDesigner();
      renderManufacturing({ isDailyTick: false });
      renderContractsAndMarket();
    },
  };
}
