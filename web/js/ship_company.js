/**
 * StarCompany Ship-Company UI module:
 * 1. Modular Ship Designer (live engineering balance & world-pack contract checks)
 * 2. 4-Tier Industrial Manufacturing & Patent Licensing
 * 3. Contract Board, Multi-Stage Shipyard, Factions, NPC Competitors & 10-Year Headless Benchmark
 */

import { rpc } from './transport.js';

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

export function createShipCompanyController({ getRules, getState, doAct, runBusy, showBanner }) {
  let draft = null;
  let lastEval = null;
  let benchmarkResult = null;

  function cloneBlueprint(bp) {
    return JSON.parse(JSON.stringify(bp));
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
    }
    return draft;
  }

  async function refreshEvaluation() {
    const state = getState();
    if (!state || !draft) return;
    try {
      lastEval = await rpc('ship.evaluate', {
        save_id: state.save_id,
        blueprint: draft,
      });
      renderEvaluation();
    } catch (err) {
      showBanner('error', err.message || String(err));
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

    const hull = rules.ship_parts.hulls.find((h) => h.id === draft.hull_id) || rules.ship_parts.hulls[0];
    const slotHost = document.getElementById('designerSlots');
    slotHost.replaceChildren();

    const unlockedRd = new Set(state.rd.completed || []);
    const allParts = rules.ship_parts.parts;
    const allProcs = rules.manufacturing.processes;

    for (const slot of hull.slots) {
      const installed = draft.slots.find((s) => s.slot_id === slot.id);
      const row = el('div', null, 'item-row');
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `${slot.id} · ${ZONE_LABELS[slot.zone] || slot.zone}`),
        el('small', `坐标 [${slot.pos[0]}, ${slot.pos[1]}] · 邻接 ${slot.adjacent.join(', ')}`)
      );

      const controls = el('div', null, 'controls');
      const partSel = document.createElement('select');
      partSel.add(new Option('（空槽位）', ''));
      // Show zone-compatible parts first, and also allow selecting incompatible parts so player can test hard engineering rejection!
      const sortedParts = [...allParts].sort((a, b) => {
        const aOk = a.allowed_zones.includes(slot.zone) ? 0 : 1;
        const bOk = b.allowed_zones.includes(slot.zone) ? 0 : 1;
        return aOk - bOk || a.name.localeCompare(b.name);
      });
      for (const p of sortedParts) {
        const zoneTag = p.allowed_zones.includes(slot.zone) ? '' : ' [区域不符]';
        const lockTag = p.prerequisite_rd && !unlockedRd.has(p.prerequisite_rd) ? ' [未研发]' : '';
        partSel.add(new Option(`${p.name}${zoneTag}${lockTag}`, p.id));
      }
      partSel.value = installed?.part_id || '';

      const procSel = document.createElement('select');
      for (const pr of allProcs) {
        const lockTag = pr.prerequisite_rd && !unlockedRd.has(pr.prerequisite_rd) ? ' [未研发]' : '';
        procSel.add(new Option(`${pr.name}${lockTag}`, pr.id));
      }
      procSel.value = installed?.process_id || 'proc_standard';
      procSel.disabled = !partSel.value;

      const onChange = () => {
        draft.slots = draft.slots.filter((s) => s.slot_id !== slot.id);
        if (partSel.value) {
          draft.slots.push({
            slot_id: slot.id,
            part_id: partSel.value,
            process_id: procSel.value || 'proc_standard',
          });
        }
        procSel.disabled = !partSel.value;
        refreshEvaluation();
      };
      partSel.onchange = onChange;
      procSel.onchange = onChange;

      controls.append(partSel, procSel);
      row.append(info, controls);
      slotHost.append(row);
    }

    refreshEvaluation();
  }

  function renderEvaluation() {
    const host = document.getElementById('designerEval');
    if (!host) return;
    host.replaceChildren();
    if (!lastEval?.report) {
      host.append(el('small', '正在核算飞船工程参数…'));
      return;
    }
    const r = lastEval.report;
    const status = el(
      'div',
      r.valid ? '✅ 工程校验通过：满足位置、结构承重、能源与热管理硬约束' : `❌ 工程校验拦截（${r.errors.length} 项硬错误）`,
      r.valid ? 'banner info' : 'banner error'
    );
    host.append(status);

    for (const err of r.errors || []) {
      host.append(el('p', `• ${err}`, 'neg'));
    }
    for (const warn of r.warnings || []) {
      host.append(el('p', `⚠ ${warn}`, 'warn'));
    }

    const kpis = el('div', null, 'grid-3');
    const metrics = [
      ['满载湿重 / 承重', `${fmt(r.wet_mass)} / ${fmt(r.max_structural_mass)} t`, `干重 ${fmt(r.dry_mass)}t · 燃料 ${fmt(r.fuel_mass)}t`],
      ['满载加速度', `${fmt(r.acceleration_ms2)} m/s²`, `总推力 ${fmt(r.total_thrust_kn)} kN · 比冲 ${fmt(r.effective_isp)} s`],
      ['满载航程 Δv', `${fmt(r.delta_v_ms)} m/s`, `装甲增重会直接压低加速度与航程`],
      ['能源平衡', `${fmt(r.power_gen)} / ${fmt(r.power_draw)} MW`, `余量 ${r.power_margin >= 0 ? '+' : ''}${fmt(r.power_margin)} MW`],
      ['外壁散热平衡', `${fmt(r.heat_dissipation)} / ${fmt(r.heat_gen)} MW`, `余量 ${r.heat_margin >= 0 ? '+' : ''}${fmt(r.heat_margin)} MW`],
      ['防护与任务指标', `装甲 ${fmt(r.armor)} · 可靠 ${fmt(r.reliability)}%`, `货舱 ${fmt(r.cargo_capacity)}t · 采矿 ${fmt(r.mining_power)} · 火力 ${fmt(r.firepower)}`],
    ];
    for (const [k, v, sub] of metrics) {
      const box = el('div', null, 'metric-box');
      box.append(el('small', k), el('strong', v), el('small', sub));
      kpis.append(box);
    }
    host.append(kpis);

    const bomStr = Object.entries(r.material_bom || {})
      .map(([k, v]) => `${k} ${fmt(v)}`)
      .join(' · ');
    host.append(
      el('p', `建造工时：${r.total_labor_hours} 工时 · 估算材料成本：${fmt(r.estimated_material_cost)} 贸易信用`),
      el('small', `四层材料 BOM：${bomStr || '无'}`)
    );

    // Contract acceptance preview under current world pack
    const state = getState();
    const checks = lastEval.contract_checks || {};
    const allContracts = [
      ...(state?.ship_company?.contracts_active || []),
      ...(state?.ship_company?.contracts_available || []),
    ];
    if (allContracts.length) {
      host.append(el('h3', `当前世界包（${state.ship_company.world_pack_id}）订单验收对照`));
      for (const ctr of allContracts) {
        const res = checks[ctr.id];
        if (!res) continue;
        const p = el(
          'p',
          `${res.passed ? '✅' : '❌'} ${ctr.title}（装甲≥${ctr.requirements.min_armor}, 加速≥${ctr.requirements.min_accel}, Δv≥${ctr.requirements.min_delta_v}）${
            res.passed ? ' · 可验收' : ' · ' + (res.reasons || []).join('；')
          }`,
          res.passed ? 'pos' : 'neg'
        );
        host.append(p);
      }
    }
  }

  function renderManufacturing() {
    const state = getState();
    const rules = getRules();
    if (!state || !rules) return;
    const sc = state.ship_company;
    const unlockedRd = new Set(state.rd.completed || []);

    const remLabor = Math.max(0, sc.factory_labor_capacity - sc.factory_labor_used_this_month);
    document.getElementById('factoryLaborBadge').textContent = `本月产线工时：剩余 ${remLabor} / ${sc.factory_labor_capacity} · 船坞工时 ${sc.shipyard_labor_capacity}/月`;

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
        el('strong', `${g.name}（库存 ${fmt(stock)} · 市场价 ${fmt(price)}）`),
        el('small', `单件配方：${inputsText} · ${g.labor_hours} 工时 · ${g.description}`)
      );
      const acts = el('div', null, 'controls');
      for (const qty of [5, 15]) {
        const b = el('button', `加工 ×${qty}`);
        b.onclick = () =>
          runBusy(() =>
            doAct({ type: 'produce_industrial_good', good_id: g.id, quantity: qty }, `加工 ${g.name} ×${qty}`)
          );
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
        const locked = pr.prerequisite_rd && !unlockedRd.has(pr.prerequisite_rd);
        return new Option(
          `${pr.name}（重×${pr.mass_mult} 效×${pr.performance_mult} 本×${pr.cost_mult}）${locked ? ' [需研发]' : ''}`,
          pr.id
        );
      })
    );
    if (prevProc) procSel.value = prevProc;

    const invHost = document.getElementById('layer2PartsInv');
    invHost.replaceChildren();
    const entries = Object.entries(sc.parts_inventory || {});
    if (!entries.length) {
      invHost.append(el('small', '暂无预制零部件库存（船坞排产时也可自动从 Layer 1/0 原料现做或补购）。'));
    } else {
      for (const [key, qty] of entries) {
        const [pid, procId] = key.split('@');
        const pName = rules.ship_parts.parts.find((x) => x.id === pid)?.name || pid;
        const prName = rules.manufacturing.processes.find((x) => x.id === procId)?.name || procId;
        invHost.append(el('span', `${pName} [${prName}] × ${qty}`, 'flag-pill'));
      }
    }

    // Processes & Patents
    const patHost = document.getElementById('patentsPanel');
    patHost.replaceChildren();
    for (const pr of rules.manufacturing.processes) {
      if (!pr.patentable) continue;
      const unlocked = !pr.prerequisite_rd || unlockedRd.has(pr.prerequisite_rd);
      const existing = (sc.patents || []).find((p) => p.process_id === pr.id);
      const row = el('div', null, 'item-row');
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `${pr.name}（版税 ${pr.royalty_per_month} 贸易信用/月/家）`),
        el('small', pr.description)
      );
      if (existing) {
        info.append(
          el(
            'small',
            `专利持有人：${existing.owner_name} · 授权客户 ${existing.licensees.length} 家 · 累计版税 ${fmt(existing.total_royalties_earned)}`,
            'pos'
          )
        );
        row.append(info, el('span', '已注册专利', 'badge'));
      } else {
        const b = el('button', '申请专利（80 贸易信用）', 'primary');
        b.disabled = !unlocked;
        b.onclick = () =>
          runBusy(() => doAct({ type: 'register_patent', process_id: pr.id }, `登记专利 ${pr.name}`));
        row.append(info, b);
      }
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

    // Regional price index strip
    const priceStrip = document.getElementById('regionalPriceStrip');
    priceStrip.replaceChildren();
    for (const [k, v] of Object.entries(sc.market_prices || {})) {
      priceStrip.append(el('span', `${k}: ${fmt(v)}`, 'flag-pill'));
    }

    // Active shipyard builds (4-stage)
    const buildsHost = document.getElementById('shipyardBuildsList');
    buildsHost.replaceChildren();
    if (!sc.shipyard_builds.length) {
      buildsHost.append(el('small', '船坞当前空闲。请在下方已承接订单中指派蓝图排产，或在设计院启动原型试航。'));
    } else {
      for (const job of sc.shipyard_builds) {
        const pct = Math.min(100, (job.completed_labor / Math.max(1, job.total_labor)) * 100);
        const row = el('div', null, 'item-row');
        const info = el('div', null, 'item-info');
        info.append(
          el('strong', `${job.blueprint_name} · 阶段 ${job.stage_index + 1}/4「${job.stage_name}」`),
          el('small', `工时 ${job.completed_labor}/${job.total_labor}${job.contract_id ? ` · 订单 ${job.contract_id}` : ' · 内部原型试航'}${job.material_cost_paid ? ` · 采购支出 ${fmt(job.material_cost_paid)}` : ''}`)
        );
        const track = el('div', null, 'progress-track');
        const fill = el('div', null, 'progress-fill');
        fill.style.width = `${pct.toFixed(1)}%`;
        track.append(fill);
        info.append(track);
        row.append(info);
        buildsHost.append(row);
      }
    }

    // Active accepted contracts
    const activeHost = document.getElementById('activeContractsList');
    activeHost.replaceChildren();
    if (!sc.contracts_active.length) {
      activeHost.append(el('small', '尚无已承接订单，请从右侧公开市场接单。'));
    } else {
      for (const ctr of sc.contracts_active) {
        const inBuild = sc.shipyard_builds.some((b) => b.contract_id === ctr.id);
        const row = el('div', null, 'item-row');
        const info = el('div', null, 'item-info');
        const r = ctr.requirements;
        info.append(
          el('strong', `${ctr.title} · ${ctr.faction_name}（剩余 ${ctr.months_remaining} 月）`),
          el('small', `报酬 ${fmt(ctr.reward_trade)} · 违约罚金 ${fmt(ctr.penalty_trade)} · 验收：装甲≥${r.min_armor} / 加速≥${r.min_accel} / Δv≥${r.min_delta_v} / 货舱≥${r.min_cargo} / 采矿≥${r.min_mining} / 火力≥${r.min_firepower}`)
        );
        if (inBuild) {
          row.append(info, el('span', '船坞建造中', 'badge'));
        } else {
          const controls = el('div', null, 'controls');
          const bpSel = document.createElement('select');
          for (const bp of sc.blueprints) bpSel.add(new Option(bp.name, bp.id));
          const autoCheck = document.createElement('input');
          autoCheck.type = 'checkbox';
          autoCheck.checked = true;
          const autoLbl = el('label');
          autoLbl.style.display = 'inline-flex';
          autoLbl.style.alignItems = 'center';
          autoLbl.style.gap = '4px';
          autoLbl.append(autoCheck, el('span', '缺料自动采购'));
          const startBtn = el('button', '入坞建造', 'primary');
          startBtn.onclick = () =>
            runBusy(() =>
              doAct(
                {
                  type: 'start_shipyard_build',
                  blueprint_id: bpSel.value,
                  contract_id: ctr.id,
                  auto_procure: autoCheck.checked,
                },
                `船坞排产 ${ctr.title}`
              )
            );
          controls.append(bpSel, autoLbl, startBtn);
          row.append(info, controls);
        }
        activeHost.append(row);
      }
    }

    // Open contract board
    const openHost = document.getElementById('openContractsList');
    openHost.replaceChildren();
    for (const ctr of sc.contracts_available || []) {
      const r = ctr.requirements;
      const rdStr = Object.entries(ctr.rd_reward || {}).map(([k, v]) => `${k} +${v}`).join('，');
      const row = el('div', null, 'item-row');
      const info = el('div', null, 'item-info');
      info.append(
        el('strong', `[${ROLE_LABELS[ctr.role] || ctr.role}] ${ctr.title} · ${ctr.faction_name}`),
        el('small', `报酬 ${fmt(ctr.reward_trade)} 贸易信用 · 期限 ${ctr.months_remaining} 月 · 研发奖励：${rdStr}`),
        el('small', `验收标准：装甲≥${r.min_armor} · 加速≥${r.min_accel} m/s² · Δv≥${r.min_delta_v} m/s · 可靠≥${r.min_reliability}%${r.min_cargo ? ` · 货舱≥${r.min_cargo}t` : ''}${r.min_mining ? ` · 采矿≥${r.min_mining}` : ''}${r.min_firepower ? ` · 火力≥${r.min_firepower}` : ''}`)
      );
      const acceptBtn = el('button', '接单', 'primary');
      acceptBtn.onclick = () =>
        runBusy(() => doAct({ type: 'accept_contract', contract_id: ctr.id }, `承接订单 ${ctr.title}`));
      row.append(info, acceptBtn);
      openHost.append(row);
    }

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

    // NPC Competitors table
    const npcBody = document.getElementById('npcCompetitorsBody');
    npcBody.replaceChildren();
    for (const npc of sc.npc_companies || []) {
      const tr = npcBody.insertRow();
      const roles = `矿${npc.deliveries_by_role?.mining || 0}/货${npc.deliveries_by_role?.transport || 0}/战${npc.deliveries_by_role?.warship || 0}`;
      for (const cell of [
        `${npc.name} (${npc.strategy})`,
        fmt(npc.cash),
        fmt(npc.net_worth),
        `${npc.total_deliveries} (${roles})`,
        `${npc.patents_owned} / 收${fmt(npc.royalty_income_total)}`,
        npc.last_action_note,
      ]) {
        tr.insertCell().textContent = cell;
      }
    }

    renderBenchmark();
  }

  function renderBenchmark() {
    const host = document.getElementById('benchmarkOutput');
    if (!host) return;
    host.replaceChildren();
    if (!benchmarkResult) {
      host.append(el('small', '点击上方按钮可纯无头推演 10 年（120 个月），即时验证多策略 NPC 差异化与星区价格稳态。'));
      return;
    }
    const b = benchmarkResult;
    host.append(
      el(
        'p',
        `✅ 无头跑测完成：世界包 ${b.world_pack_id} · 推演 ${b.months_simulated} 个月（至 ${b.final_date}）· 价格指数稳态区间 [${fmt(b.price_index_range.min)}x, ${fmt(b.price_index_range.max)}x] · 登记专利 ${(b.patents || []).length} 项`,
        'pos'
      )
    );
    for (const npc of b.npc_companies || []) {
      const roles = `矿${npc.deliveries_by_role?.mining || 0}/货${npc.deliveries_by_role?.transport || 0}/战${npc.deliveries_by_role?.warship || 0}`;
      host.append(
        el(
          'small',
          `• ${npc.name} [${npc.strategy}]：净资产 ${fmt(npc.net_worth)} · 现金 ${fmt(npc.cash)} · 船坞 ${npc.shipyard_capacity} · 交付 ${npc.total_deliveries}（${roles}）· 专利 ${npc.patents_owned}（版税收入 ${fmt(npc.royalty_income_total)} / 支付 ${fmt(npc.royalty_paid_total)}）`
        ),
        document.createElement('br')
      );
    }
  }

  function bind() {
    document.getElementById('designerBlueprintSelect').onchange = (e) => {
      const state = getState();
      const rules = getRules();
      if (e.target.value === '__new__') {
        draft = {
          id: '',
          name: '新工程原型舰',
          hull_id: rules.ship_parts.hulls[0].id,
          slots: [],
          maturity: 0,
          built_count: 0,
          prototype_tested: false,
          created_on: state.date,
        };
      } else {
        const bp = state.ship_company.blueprints.find((b) => b.id === e.target.value);
        if (bp) draft = cloneBlueprint(bp);
      }
      renderDesigner();
    };

    document.getElementById('designerHullSelect').onchange = (e) => {
      if (!draft) return;
      draft.hull_id = e.target.value;
      draft.slots = [];
      renderDesigner();
    };

    document.getElementById('designerNameInput').oninput = (e) => {
      if (draft) draft.name = e.target.value;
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
      });

    document.getElementById('mfgPartForm').onsubmit = (e) => {
      e.preventDefault();
      runBusy(() =>
        doAct(
          {
            type: 'produce_ship_part',
            part_id: document.getElementById('mfgPartSelect').value,
            process_id: document.getElementById('mfgProcessSelect').value,
            quantity: Number(document.getElementById('mfgPartQty').value),
          },
          '排产飞船零部件'
        )
      );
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

    document.getElementById('runBenchmarkBtn').onclick = () =>
      runBusy(async () => {
        const packId = getState()?.ship_company?.world_pack_id || 'frontier_trade';
        benchmarkResult = await rpc('sim.headless_benchmark', {
          world_pack_id: packId,
          months: 120,
        });
        renderBenchmark();
        showBanner('info', `已完成 ${packId} 世界包 10 年（120 个月）无头经济稳态检验`);
      });
  }

  return {
    bind,
    resetDraft() {
      draft = null;
      lastEval = null;
    },
    renderAll() {
      renderDesigner();
      renderManufacturing();
      renderContractsAndMarket();
    },
  };
}
