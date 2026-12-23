import { rpc, runtimeMode } from './transport.js';
import { mountStarMap } from './map.js';
import { createShipCompanyController } from './ship_company.js';

const $ = (id) => document.getElementById(id);

const DOMAIN_NAMES = {
  mining_industry: '采掘与工业工艺',
  energy_propulsion: '能源与推进系统',
  life_governance: '生态与公司治理',
  commerce_logistics: '星际商贸与物流',
};

const DISCIPLINE_NAMES = {
  physics: '物理学算力',
  society: '社科与生态算力',
  engineering: '工程学算力',
};

let sysInfo = null;
let rules = null;
let saves = [];
let state = null;
let ledgers = [];
let aiLogs = [];
let currentTab = 'lobby';
let mapCtrl = null;
let busy = false;
let shipCtrl = null;

function node(tag, text, cls) {
  const el = document.createElement(tag);
  if (text != null) el.textContent = text;
  if (cls) el.className = cls;
  return el;
}

function fmtNum(v) {
  if (v == null || Number.isNaN(Number(v))) return '—';
  const n = Number(v);
  return Number.isInteger(n) ? String(n) : n.toFixed(2).replace(/\.?0+$/, '');
}

function fmtSigned(v) {
  const n = Number(v || 0);
  const s = fmtNum(n);
  return n > 0 ? `+${s}` : s;
}

function resName(id) {
  return rules?.resources?.find((r) => r.id === id)?.name || id;
}

function showBanner(kind, message) {
  const err = $('errorBanner');
  const info = $('infoBanner');
  err.hidden = true;
  info.hidden = true;
  if (!message) return;
  const target = kind === 'error' ? err : info;
  target.textContent = message;
  target.hidden = false;
}

async function runBusy(fn) {
  if (busy) return;
  busy = true;
  showBanner(null, '');
  try {
    await fn();
  } catch (err) {
    showBanner('error', err.message || String(err));
  } finally {
    busy = false;
  }
}

function selectTab(tab) {
  if (currentTab === 'map' && tab !== 'map' && mapCtrl) {
    mapCtrl.destroy();
    mapCtrl = null;
  }
  currentTab = tab;
  const inGame = Boolean(state);
  $('gameHeader').hidden = !inGame || tab === 'lobby';
  $('pendingEventBanner').hidden = !inGame || tab === 'lobby' || !(state?.events?.pending?.length);

  for (const id of ['lobby', 'overview', 'contracts', 'design', 'manufacturing', 'rd', 'economy', 'industry', 'map', 'tasks', 'events']) {
    $(`view-${id}`).hidden = id !== tab;
  }
  document.querySelectorAll('[data-tab]').forEach((b) => {
    b.disabled = !inGame && b.dataset.tab !== 'lobby';
    if (b.dataset.tab === tab) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  });

  if (tab === 'map' && state) {
    mapCtrl = mountStarMap($('starMapHost'), rules, state);
  }
  if (tab === 'economy' && state) {
    loadLedgers();
  }
}

function renderSystemBadges() {
  $('runtimeBadge').textContent = runtimeMode() === 'tauri' ? 'Tauri 2 桌面端' : 'Web 网页端';
  if (!sysInfo) return;
  $('scriptBadge').textContent = `Lua r${sysInfo.scripts.revision} (${sysInfo.scripts.loaded_files.length} 脚本)`;
  $('baselineNote').textContent = `数据基底：${sysInfo.stellaris_baseline} · 四层星际工业 + 可解耦世界包 · 研发体系：项目制 R&D · 传统效用 AI`;
  $('luaFilesInfo').textContent = `已加载：${sysInfo.scripts.loaded_files.join('、')}`;
}

function renderLobby() {
  const select = $('presetSelect');
  const prev = select.value;
  select.replaceChildren(...rules.presets.map((p) => new Option(`${p.company_name}（${p.homeworld_name}）`, p.id)));
  if (rules.presets.some((p) => p.id === prev)) select.value = prev;
  updatePresetDesc();

  const wpSel = $('worldPackSelect');
  const prevWp = wpSel.value;
  wpSel.replaceChildren(...rules.world_packs.map((w) => new Option(w.name, w.id)));
  if (rules.world_packs.some((w) => w.id === prevWp)) wpSel.value = prevWp;
  updateWorldPackDesc();

  const host = $('savesList');
  host.replaceChildren();
  if (!saves.length) {
    host.append(node('small', '当前 SQLite 中暂无存档，请从左侧创立一家星际公司。'));
    return;
  }
  for (const s of saves) {
    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', `${s.save_kind === 'manual' ? '[快照] ' : ''}${s.company_name} · ${s.date}`),
      node('small', `ID ${s.save_id.slice(0, 8)} · 已推进 ${s.months_elapsed} 个月`)
    );
    const acts = node('div', null, 'controls');
    const loadBtn = node('button', '载入', 'primary');
    loadBtn.onclick = () => runBusy(() => loadSave(s.save_id));
    const delBtn = node('button', '删除', 'danger');
    delBtn.onclick = () =>
      runBusy(async () => {
        await rpc('saves.delete', { save_id: s.save_id });
        if (state?.save_id === s.save_id) state = null;
        await refreshSaves();
        showBanner('info', `已删除存档 ${s.save_id.slice(0, 8)}`);
      });
    acts.append(loadBtn, delBtn);
    row.append(info, acts);
    host.append(row);
  }
}

function updatePresetDesc() {
  const p = rules.presets.find((x) => x.id === $('presetSelect').value);
  if (!p) return;
  $('presetDesc').textContent = `${p.tagline} 总部星球：${p.homeworld_name}（${p.planet_class}），初始研发团队 ${p.initial_team_capacity} 支，默认 AI 档案：${p.default_ai_profile}。`;
}

function updateWorldPackDesc() {
  const w = rules.world_packs.find((x) => x.id === $('worldPackSelect').value);
  if (!w) return;
  $('worldPackDesc').textContent = `${w.tagline}（战争驱动 ${(w.war_intensity * 100).toFixed(0)}%）`;
}

function renderAll() {
  const inGame = Boolean(state);
  $('checkpointBtn').disabled = !inGame;
  $('aiControls').hidden = !inGame;
  $('aiIdleHint').hidden = inGame;
  if (!state) return;

  const packName = rules?.world_packs?.find((w) => w.id === state.ship_company?.world_pack_id)?.name || state.ship_company?.world_pack_id || '';
  $('companyTitle').textContent = state.company_name;
  $('companyMeta').textContent = `世界包：${packName} · 总部星球：${state.homeworld.name}（${state.homeworld.planet_class}）· 人口 ${state.homeworld.population} · 存档 ${state.save_id.slice(0, 8)}${
    state.save_kind === 'manual' ? '（只读快照，下次操作将自动分支）' : ''
  }`;
  $('gameDate').textContent = state.date;
  $('aiProfileSelect').value = state.ai_profile;
  $('strategySelect').value = state.strategy;

  renderPendingEvents();
  renderOverview();
  renderRd();
  renderEconomy();
  renderIndustry();
  renderTasks();
  renderEventsTab();
  shipCtrl?.renderAll();
  renderAiHistory();
  if (currentTab === 'map' && mapCtrl) mapCtrl.update(state);
}

function renderPendingEvents() {
  const pending = state.events?.pending || [];
  $('pendingEventBanner').hidden = currentTab === 'lobby' || !pending.length;
  $('advanceBtn').disabled = pending.length > 0;
  const host = $('pendingEventList');
  host.replaceChildren();
  for (const card of pending) {
    const box = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', `${card.title}（${card.date}）`),
      node('p', card.text),
      node('small', `来源：${card.source}${card.target ? ` · 目标 ${card.target}` : ''}`)
    );
    const opts = node('div', null, 'controls');
    for (const opt of card.options) {
      const b = node('button', opt.label, 'primary');
      b.title = opt.tooltip || '';
      b.onclick = () =>
        runBusy(() =>
          act({
            type: 'resolve_event',
            instance_id: card.instance_id,
            option_id: opt.id,
          }, `处置事件：${opt.label}`)
        );
      opts.append(b);
    }
    box.append(info, opts);
    host.append(box);
  }
}

function renderOverview() {
  const fc = state.forecast;
  const soc = fc?.planet_society;
  const kpis = $('overviewKpis');
  kpis.replaceChildren();
  const usedTeams = state.rd.active.reduce((sum, p) => sum + p.assigned_teams, 0);
  const cards = [
    ['总部人口', `${state.homeworld.population}`, `未就业 ${fc?.unemployed ?? 0} · 下月增长 +${fc?.growth ?? 0}`],
    ['研发团队', `${usedTeams} / ${state.rd.team_capacity}`, `在研 ${state.rd.active.length} 项 · 已结项 ${state.rd.completed.length} 项`],
    ['稳定 / 犯罪', `${fmtNum(soc?.stability)} / ${fmtNum(soc?.crime)}`, `幸福度 ${fmtNum(soc?.happiness)}% · 安保在岗 ${soc?.enforcer_staffed ?? 0}`],
    ['贸易信用', `${fmtNum(state.resources.trade)}`, `月净变化 ${fmtSigned(fc?.net?.trade)}`],
  ];
  for (const [label, val, sub] of cards) {
    const box = node('div', null, 'metric-box');
    box.append(node('small', label), node('strong', val), node('small', sub));
    kpis.append(box);
  }

  const socBox = $('societySummary');
  socBox.replaceChildren();
  if (soc) {
    socBox.append(
      node('p', `幸福度 ${fmtNum(soc.happiness)}% · 稳定度 ${fmtNum(soc.stability)}/100 · 犯罪度 ${fmtNum(soc.crime)}/100（人口产生 ${fmtNum(soc.crime_from_pops)}，安保压制 ${fmtNum(soc.crime_from_enforcers)}）`)
    );
  }
  const prog = state.homeworld.society_program;
  if (prog) {
    socBox.append(
      node('small', `福利项目：${prog.status === 'active' ? '进行中' : '已到期'} · 剩余 ${prog.remaining}/${prog.months} 月 · 累计消费品 ${fmtNum(prog.total_paid)}`)
    );
    $('governForm').querySelector('button').disabled = prog.status === 'active';
  } else {
    socBox.append(node('small', '可启动限期消费品福利，按月向工人与未就业人员发放补贴，足额时幸福度 +5%。'));
    $('governForm').querySelector('button').disabled = false;
  }

  // Trade resource options
  const trSelect = $('tradeResource');
  const prevRes = trSelect.value;
  const tradable = Object.keys(state.market || {});
  trSelect.replaceChildren(...tradable.map((id) => new Option(resName(id), id)));
  if (tradable.includes(prevRes)) trSelect.value = prevRes;
  updateTradeQuote();

  // Treasury table
  const tbody = $('treasuryBody');
  tbody.replaceChildren();
  for (const def of rules.resources) {
    const tr = tbody.insertRow();
    const stock = state.resources[def.id] ?? 0;
    const net = fc?.net?.[def.id] ?? 0;
    const cap = state.capacity[def.id] ?? 0;
    tr.insertCell().textContent = def.name;
    tr.insertCell().textContent = def.stellaris_id || '—';
    tr.insertCell().textContent = fmtNum(stock);
    const netCell = tr.insertCell();
    netCell.textContent = fmtSigned(net);
    netCell.className = net > 0 ? 'pos' : net < 0 ? 'neg' : '';
    tr.insertCell().textContent = fmtNum(cap);
  }

  // Recent step reports
  const repHost = $('recentReports');
  repHost.replaceChildren();
  const reports = [...(state.recent_reports || [])].reverse();
  if (!reports.length) {
    repHost.append(node('small', '点击右上角「推进时间」或右侧「AI 托管」后，这里会汇总逐期变化与事件。'));
    return;
  }
  for (const r of reports.slice(0, 6)) {
    const box = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    const deltas = Object.entries(r.resource_delta || {})
      .filter(([, v]) => Number(v) !== 0)
      .map(([k, v]) => `${resName(k)} ${fmtSigned(v)}`)
      .join(' · ');
    info.append(
      node('strong', `${r.start_date} → ${r.end_date}（${r.months} 个月${r.interrupted_by_event ? ' · 因事件中断' : ''}）`),
      node('small', deltas || '资源无净变动')
    );
    for (const n of (r.notes || []).slice(0, 6)) {
      info.append(node('p', `• ${n}`));
    }
    box.append(info);
    repHost.append(box);
  }
}

function updateTradeQuote() {
  const side = $('tradeSide').value;
  const res = $('tradeResource').value;
  const q = state?.market?.[res];
  $('tradeQuote').textContent = q ? `当前报价：${fmtNum(q[side])} 贸易信用 / 单位（卖价 ${fmtNum(q.sell)}，买价 ${fmtNum(q.buy)}）` : '';
}

function renderRd() {
  const used = state.rd.active.reduce((s, p) => s + p.assigned_teams, 0);
  const free = state.rd.team_capacity - used;
  $('rdTeamSummary').textContent = `研发团队：已派 ${used} / 上限 ${state.rd.team_capacity}（空闲 ${free}）`;

  const bars = $('rdDisciplineBars');
  bars.replaceChildren();
  for (const disc of ['physics', 'society', 'engineering']) {
    const rate = state.forecast?.research_points?.[disc] ?? 0;
    const stored = state.rd.stored_points?.[disc] ?? 0;
    const box = node('div', null, 'metric-box');
    box.append(
      node('small', DISCIPLINE_NAMES[disc]),
      node('strong', `${fmtNum(rate)} / 月`),
      node('small', `储存研发点：${fmtNum(stored)}`)
    );
    bars.append(box);
  }

  // Active projects
  const activeHost = $('activeRdList');
  activeHost.replaceChildren();
  if (!state.rd.active.length) {
    activeHost.append(node('small', '当前没有进行中的研发课题，请从下方课题库立项并指派研发团队。'));
  } else {
    for (const p of state.rd.active) {
      const def = rules.rd_projects.find((x) => x.id === p.project_id);
      const fcLine = state.forecast?.rd_progress?.find((x) => x.project_id === p.project_id);
      const pct = Math.min(100, (Number(p.progress) / Math.max(1, Number(p.work_required))) * 100);
      const gain = fcLine?.research_gained ?? 0;
      const eta = gain > 0 ? Math.ceil((Number(p.work_required) - Number(p.progress)) / Number(gain)) : null;

      const row = node('div', null, 'item-row');
      const info = node('div', null, 'item-info');
      info.append(
        node('strong', `${def?.name || p.project_id} · ${DISCIPLINE_NAMES[def?.discipline] || ''}`),
        node('small', `团队：${p.assigned_teams}/${def?.max_teams || 1} 支 · 进度 ${fmtNum(p.progress)}/${fmtNum(p.work_required)} · 下月预计 +${fmtNum(gain)}${eta ? `（约 ${eta} 个月结项）` : ''}${fcLine && !fcLine.budget_funded ? ' · 预算不足降速50%' : ''}`)
      );
      const track = node('div', null, 'progress-track');
      const fill = node('div', null, 'progress-fill');
      fill.style.width = `${pct.toFixed(1)}%`;
      track.append(fill);
      info.append(track);

      const budgetText = Object.entries(def?.monthly_budget || {})
        .map(([k, v]) => `${resName(k)} ${fmtNum(v * p.assigned_teams)}/月`)
        .join('，');
      info.append(node('small', `当前月度预算：${budgetText || '无'}`));

      const acts = node('div', null, 'controls');
      const minus = node('button', '-1 团队');
      minus.disabled = p.assigned_teams <= 1;
      minus.onclick = () => runBusy(() => act({ type: 'assign_rd_teams', project_id: p.project_id, teams: p.assigned_teams - 1 }, '减少研发团队'));
      const plus = node('button', '+1 团队');
      plus.disabled = free <= 0 || p.assigned_teams >= (def?.max_teams || 1);
      plus.onclick = () => runBusy(() => act({ type: 'assign_rd_teams', project_id: p.project_id, teams: p.assigned_teams + 1 }, '增派研发团队'));
      const cancel = node('button', '中止', 'danger');
      cancel.onclick = () => runBusy(() => act({ type: 'cancel_rd_project', project_id: p.project_id }, '中止研发课题'));
      acts.append(minus, plus, cancel);

      row.append(info, acts);
      activeHost.append(row);
    }
  }

  // Project catalog
  const filter = $('rdDomainFilter').value;
  const catHost = $('rdCatalogList');
  catHost.replaceChildren();
  for (const def of rules.rd_projects) {
    if (filter && def.domain !== filter) continue;
    const done = state.rd.completed.includes(def.id);
    const active = state.rd.active.some((x) => x.project_id === def.id);
    const missingPre = def.prerequisites.filter((id) => !state.rd.completed.includes(id));

    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    const unlocks = [
      ...def.unlocks_buildings.map((id) => `建筑「${rules.buildings.find((b) => b.id === id)?.name || id}」`),
      ...def.unlocks_ships.map((id) => `舰船「${rules.ships.find((s) => s.id === id)?.name || id}」`),
      ...Object.entries(def.modifiers).map(([k, v]) => `修正 ${k} ${fmtSigned(v)}`),
    ].join('、');
    const budget = Object.entries(def.monthly_budget)
      .map(([k, v]) => `${resName(k)} ${v}`)
      .join(' + ');

    info.append(
      node('strong', `[T${def.tier}] ${def.name} · ${DOMAIN_NAMES[def.domain] || def.domain}`),
      node('p', def.description),
      node('small', `需求 ${def.work_required} 点（${DISCIPLINE_NAMES[def.discipline]}）· 最多 ${def.max_teams} 队并行 · 单队月预算 ${budget} · 结项效果：${unlocks || '无'}${def.stellaris_ref ? ` · 原版参考 ${def.stellaris_ref}` : ''}`)
    );
    if (missingPre.length) {
      const names = missingPre.map((id) => rules.rd_projects.find((x) => x.id === id)?.name || id).join('、');
      info.append(node('small', `缺少前置课题：${names}`, 'neg'));
    }

    const acts = node('div', null, 'controls');
    if (done) {
      acts.append(node('span', '已结项', 'badge'));
    } else if (active) {
      acts.append(node('span', '攻关中', 'badge'));
    } else {
      const b1 = node('button', '立项 (1队)', 'primary');
      b1.disabled = missingPre.length > 0 || free < 1;
      b1.onclick = () => runBusy(() => act({ type: 'start_rd_project', project_id: def.id, teams: 1 }, `立项 ${def.name}`));
      acts.append(b1);
      if (def.max_teams >= 2) {
        const b2 = node('button', '立项 (2队)');
        b2.disabled = missingPre.length > 0 || free < 2;
        b2.onclick = () => runBusy(() => act({ type: 'start_rd_project', project_id: def.id, teams: 2 }, `双队立项 ${def.name}`));
        acts.append(b2);
      }
    }
    row.append(info, acts);
    catHost.append(row);
  }
}

function renderEconomy() {
  const fc = state.forecast;
  $('employmentSummary').textContent = fc
    ? `总部人口 ${fc.population} · 在岗 ${fc.population - fc.unemployed} · 未就业 ${fc.unemployed} · 当前优先岗位：${
        state.homeworld.priority_job ? fc.jobs[state.homeworld.priority_job]?.name || state.homeworld.priority_job : '按默认顺序'
      }`
    : '';
  const tbody = $('jobsBody');
  tbody.replaceChildren();
  for (const def of rules.jobs) {
    const j = fc?.jobs?.[def.id];
    if (!j) continue;
    const tr = tbody.insertRow();
    tr.insertCell().textContent = j.name;
    tr.insertCell().textContent = String(j.slots);
    tr.insertCell().textContent = String(j.staffed);
    tr.insertCell().textContent = Object.entries(j.inputs || {}).map(([k, v]) => `${resName(k)} ${fmtNum(v)}`).join('、') || '—';
    tr.insertCell().textContent = Object.entries(j.outputs || {}).map(([k, v]) => `${DISCIPLINE_NAMES[k] || resName(k)} ${fmtNum(v)}`).join('、') || '—';
    const cell = tr.insertCell();
    const b = node('button', state.homeworld.priority_job === def.id ? '已优先' : '优先配员');
    b.disabled = state.homeworld.priority_job === def.id;
    b.onclick = () => runBusy(() => act({ type: 'prioritize_job', job_id: def.id }, `优先岗位 ${j.name}`));
    cell.append(b);
  }
  renderLedgerDetail();
}

async function loadLedgers() {
  if (!state) return;
  try {
    const res = await rpc('game.ledgers', { save_id: state.save_id, limit: 60, offset: 0 });
    ledgers = res.ledgers || [];
    const sel = $('ledgerSelect');
    const prev = sel.value;
    sel.replaceChildren(...ledgers.map((l, idx) => new Option(l.date || `月结 #${idx + 1}`, String(idx))));
    if (prev && Number(prev) < ledgers.length) sel.value = prev;
    renderLedgerDetail();
  } catch {}
}

function renderLedgerDetail() {
  const host = $('ledgerDetail');
  host.replaceChildren();
  const idx = Number($('ledgerSelect').value || 0);
  const ledger = ledgers[idx] || state?.last_ledger;
  if (!ledger) {
    host.append(node('small', '尚无历史月结账本，推进至少 1 个月后会自动永久归档进 SQLite。'));
    return;
  }
  host.append(node('p', `结算日期：${ledger.date || '预览'} · 人口 ${ledger.population}（+${ledger.growth}）· 稳定 ${fmtNum(ledger.planet_society.stability)} · 犯罪 ${fmtNum(ledger.planet_society.crime)}`));
  const wrap = node('div', null, 'table-wrap');
  const tbl = document.createElement('table');
  const thead = tbl.createTHead().insertRow();
  for (const h of ['资源', '订单前', '期初', '产出', '消耗', '溢出', '期末', '净变化']) {
    thead.append(node('th', h));
  }
  const tb = tbl.createTBody();
  for (const def of rules.resources) {
    const r = tb.insertRow();
    for (const val of [
      def.name,
      fmtNum(ledger.before_orders?.[def.id]),
      fmtNum(ledger.opening?.[def.id]),
      fmtNum(ledger.produced?.[def.id]),
      fmtNum(ledger.consumed?.[def.id]),
      fmtNum(ledger.overflow?.[def.id]),
      fmtNum(ledger.closing?.[def.id]),
      fmtSigned(ledger.net?.[def.id]),
    ]) {
      r.insertCell().textContent = val;
    }
  }
  wrap.append(tbl);
  host.append(wrap);

  if (ledger.expenses?.length) {
    host.append(node('h3', '当月支出流水'));
    const ul = node('div');
    for (const e of ledger.expenses) {
      ul.append(
        node(
          'small',
          `[${e.kind}] ${e.id} · ${resName(e.resource)} 应付 ${fmtNum(e.due)} / 实付 ${fmtNum(e.paid)}${
            Number(e.short) > 0 ? `（短缺 ${fmtNum(e.short)}）` : ''
          }`
        ),
        document.createElement('br')
      );
    }
    host.append(ul);
  }
}

function renderIndustry() {
  const bHost = $('buildingList');
  bHost.replaceChildren();
  for (const b of rules.buildings) {
    const built = state.homeworld.buildings[b.id] || 0;
    const queued = state.industry.queue.filter((o) => o.item_id === b.id).length;
    const missingPre = b.prerequisites.filter((id) => !state.rd.completed.includes(id));
    const cost = Object.entries(b.cost).map(([k, v]) => `${resName(k)} ${v}`).join(' + ');
    const slots = Object.entries(b.job_slots).map(([k, v]) => `${k} +${v}`).join('，');
    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', `${b.name}（已建 ${built}${queued ? ` · 在建 ${queued}` : ''}）`),
      node('small', `造价 ${cost} · 工期 ${b.build_months} 月 · 维护能量 ${b.upkeep.energy || 0}${slots ? ` · 岗位 ${slots}` : ''}${b.rd_team_slot_bonus ? ` · 研发团队上限 +${b.rd_team_slot_bonus}` : ''}`)
    );
    if (missingPre.length) {
      const names = missingPre.map((id) => rules.rd_projects.find((x) => x.id === id)?.name || id).join('、');
      info.append(node('small', `需先结项：${names}`, 'neg'));
    }
    const buildBtn = node('button', '加入队列');
    buildBtn.disabled = missingPre.length > 0 || (b.planet_limit > 0 && built + queued >= b.planet_limit);
    buildBtn.onclick = () => runBusy(() => act({ type: 'build', item_id: b.id }, `建造 ${b.name}`));
    row.append(info, buildBtn);
    bHost.append(row);
  }

  const qHost = $('buildQueue');
  qHost.replaceChildren();
  if (!state.industry.queue.length) {
    qHost.append(node('small', '当前建造队列为空。'));
  } else {
    for (const o of state.industry.queue) {
      const name =
        rules.buildings.find((b) => b.id === o.item_id)?.name ||
        rules.ships.find((s) => s.id === o.item_id)?.name ||
        o.item_id;
      qHost.append(node('p', `• ${name}（剩余 ${o.remaining_months} 个月）`));
    }
  }

  const sHost = $('shipDesigns');
  sHost.replaceChildren();
  for (const s of rules.ships) {
    const missingPre = s.prerequisites.filter((id) => !state.rd.completed.includes(id));
    const cost = Object.entries(s.cost).map(([k, v]) => `${resName(k)} ${v}`).join(' + ');
    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', s.name),
      node('small', `造价 ${cost} · 工期 ${s.build_months} 月${s.survey_bonus ? ` · 调查发现率 +${(s.survey_bonus * 100).toFixed(1)}%` : ''}`)
    );
    const buildBtn = node('button', '造船');
    buildBtn.disabled = missingPre.length > 0;
    buildBtn.onclick = () => runBusy(() => act({ type: 'build', item_id: s.id }, `建造 ${s.name}`));
    row.append(info, buildBtn);
    sHost.append(row);
  }

  const fHost = $('fleetList');
  fHost.replaceChildren();
  for (const f of state.industry.fleets) {
    const sysName = rules.systems.find((s) => s.id === f.system)?.name || f.system;
    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', `${f.name}（${f.ships} 艘）`),
      node('small', `当前位置：${sysName}${f.route.length ? ` · 航向 ${f.route.join(' → ')}` : ''}`)
    );
    const acts = node('div', null, 'controls');
    if (!f.route.length) {
      const destSel = document.createElement('select');
      for (const sys of rules.systems) {
        if (sys.id !== f.system) destSel.add(new Option(sys.name, sys.id));
      }
      const goBtn = node('button', '派遣');
      goBtn.onclick = () =>
        runBusy(() => act({ type: 'move_fleet', fleet_id: f.id, destination: destSel.value }, `派遣 ${f.name}`));
      acts.append(destSel, goBtn);
    }
    row.append(info, acts);
    fHost.append(row);
  }

  const svHost = $('surveyPanel');
  svHost.replaceChildren();
  const totalAst = rules.systems.reduce((s, x) => s + x.asteroids, 0);
  const doneAst = Object.keys(state.survey.targets || {}).length;
  const chance = 5 + state.survey.failures * 0.25;
  svHost.append(
    node('p', `进度：已调查 ${doneAst} / ${totalAst} 颗小行星 · 基础发现率 ${chance.toFixed(2)}%`),
    (() => {
      const b = node('button', state.survey.enabled ? '暂停调查队' : '启动调查队', state.survey.enabled ? '' : 'primary');
      b.onclick = () => runBusy(() => act({ type: 'set_survey', enabled: !state.survey.enabled }, '切换调查队'));
      return b;
    })()
  );
}

function renderTasks() {
  const host = $('tasksList');
  host.replaceChildren();
  const tasks = [...(state.tasks || [])].reverse();
  if (!tasks.length) {
    host.append(node('small', '暂无排程任务。可以在上方按未来偏移月份排程，推进时按战略倾向权重自动执行。'));
    return;
  }
  for (const t of tasks) {
    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', `${t.date} · ${t.action.type}（权重 ${t.weight} · ${t.status}）`),
      node('small', `参数 ${JSON.stringify(t.action)} · ${t.outcome || t.preview}`)
    );
    row.append(info);
    if (t.status === 'pending') {
      const cancel = node('button', '撤销', 'danger');
      cancel.onclick = () => runBusy(() => act({ type: 'cancel_task', task_id: t.id }, '撤销任务'));
      row.append(cancel);
    }
    host.append(row);
  }
}

function renderEventsTab() {
  const flagsHost = $('flagsList');
  flagsHost.replaceChildren();
  const flags = state.events?.flags || [];
  if (!flags.length) flagsHost.append(node('small', '暂无已激活的公司历史标签。'));
  else flags.forEach((f) => flagsHost.append(node('span', f, 'flag-pill')));

  const histHost = $('eventHistoryList');
  histHost.replaceChildren();
  const hist = [...(state.events?.history || [])].reverse();
  if (!hist.length) {
    histHost.append(node('small', '尚无已处置事件。推进至第 6 个月会触发董事会复盘，开启小行星调查队也会发现异常事件。'));
    return;
  }
  for (const h of hist) {
    const row = node('div', null, 'item-row');
    const info = node('div', null, 'item-info');
    info.append(
      node('strong', `${h.date} · ${h.title}`),
      node('p', `选择：${h.option_label}`),
      node('small', `结果：${h.outcome}`)
    );
    row.append(info);
    histHost.append(row);
  }
}

function renderAiDecision(decision) {
  const box = $('aiPreviewBox');
  box.replaceChildren();
  if (!decision) {
    box.append(node('small', '点击「预览打分」查看 Lua 传统 AI 评分拆解。'));
    return;
  }
  box.append(node('p', decision.reason));
  for (const c of decision.top_candidates || []) {
    const item = node('div', null, 'ai-candidate');
    const head = node('div', null, 'row');
    head.append(node('strong', c.label), node('span', `${fmtNum(c.score)} 分`, 'ai-score'));
    item.append(head, node('small', (c.factors || []).join(' · ')));
    box.append(item);
  }
}

function renderAiHistory() {
  const host = $('aiHistoryBox');
  host.replaceChildren();
  if (!aiLogs.length) {
    host.append(node('small', '尚无 AI 托管记录。'));
    return;
  }
  for (const rec of aiLogs.slice(0, 8)) {
    const item = node('div', null, 'ai-candidate');
    item.append(
      node('strong', `${rec.game_date} · ${rec.decision.label}`),
      node('small', rec.decision.reason)
    );
    host.append(item);
  }
}

async function refreshSaves() {
  const res = await rpc('saves.list');
  saves = res.saves || [];
  renderLobby();
}

async function loadSave(saveId) {
  const res = await rpc('saves.load', { save_id: saveId });
  state = res.state;
  shipCtrl?.resetDraft();
  const logRes = await rpc('ai.decisions', { save_id: state.save_id, limit: 15 });
  aiLogs = logRes.decisions || [];
  renderAiDecision(state.last_ai_decision);
  renderAll();
  selectTab('contracts');
  await loadLedgers();
}

async function act(action, labelText) {
  if (!state) return;
  const prevId = state.save_id;
  const res = await rpc('game.act', { save_id: state.save_id, action });
  state = res.state;
  if (state.save_id !== prevId) {
    await refreshSaves();
  }
  renderAll();
  if (currentTab === 'economy') await loadLedgers();
  if (labelText) showBanner('info', `${state.date} · ${labelText} 已完成`);
}

function bindEvents() {
  document.querySelectorAll('[data-tab]').forEach((b) => {
    b.onclick = () => selectTab(b.dataset.tab);
  });

  $('themeToggle').onclick = () => {
    const root = document.documentElement;
    root.dataset.theme = root.dataset.theme === 'light' ? 'dark' : 'light';
    try { localStorage.setItem('starcompany.theme', root.dataset.theme); } catch {}
  };

  $('presetSelect').onchange = updatePresetDesc;
  $('worldPackSelect').onchange = updateWorldPackDesc;
  $('refreshSavesBtn').onclick = () => runBusy(refreshSaves);

  $('newGameBtn').onclick = () =>
    runBusy(async () => {
      const res = await rpc('saves.new', {
        preset_id: $('presetSelect').value,
        world_pack_id: $('worldPackSelect').value,
      });
      state = res.state;
      shipCtrl?.resetDraft();
      aiLogs = [];
      ledgers = [];
      await refreshSaves();
      renderAiDecision(null);
      renderAll();
      selectTab('contracts');
      showBanner('info', `已创立「${state.company_name}」`);
    });

  $('checkpointBtn').onclick = () =>
    runBusy(async () => {
      const res = await rpc('saves.checkpoint', { save_id: state.save_id });
      await refreshSaves();
      showBanner('info', `已创建不可变快照 ${res.snapshot.save_id.slice(0, 8)}（${res.snapshot.date}）`);
    });

  $('advanceBtn').onclick = () =>
    runBusy(() => act({ type: 'advance', months: Number($('advanceMonths').value) }, '推进时间'));

  $('governForm').onsubmit = (e) => {
    e.preventDefault();
    runBusy(() => act({ type: 'govern_homeworld', months: Number($('governMonths').value) }, '启动福利治理'));
  };

  $('tradeSide').onchange = $('tradeResource').onchange = updateTradeQuote;
  $('tradeForm').onsubmit = (e) => {
    e.preventDefault();
    runBusy(() =>
      act(
        {
          type: 'trade',
          side: $('tradeSide').value,
          resource: $('tradeResource').value,
          amount: Number($('tradeAmount').value),
        },
        '市场交易'
      )
    );
  };

  $('rdDomainFilter').onchange = () => state && renderRd();
  $('ledgerSelect').onchange = renderLedgerDetail;
  $('reloadLedgersBtn').onclick = () => runBusy(loadLedgers);

  $('strategySelect').onchange = () =>
    runBusy(() => act({ type: 'set_strategy', profile: $('strategySelect').value }, '更新战略倾向'));

  $('scheduleTaskForm').onsubmit = (e) => {
    e.preventDefault();
    const offset = Number($('taskOffset').value);
    const kind = $('taskPresetAction').value;
    const map = {
      buy_minerals_25: { type: 'trade', side: 'buy', resource: 'minerals', amount: 25 },
      buy_cg_25: { type: 'trade', side: 'buy', resource: 'consumer_goods', amount: 25 },
      sell_food_50: { type: 'trade', side: 'sell', resource: 'food', amount: 50 },
      build_lab: { type: 'build', item_id: 'building_research_lab_1' },
      build_commercial: { type: 'build', item_id: 'building_commercial_zone' },
      start_survey: { type: 'set_survey', enabled: true },
      stop_survey: { type: 'set_survey', enabled: false },
    };
    runBusy(() => act({ type: 'schedule_task', offset, action: map[kind] }, '新增定时排程'));
  };

  $('reloadLuaBtn').onclick = () =>
    runBusy(async () => {
      const res = await rpc('system.reload_scripts');
      sysInfo.scripts = res.scripts;
      renderSystemBadges();
      if (state) {
        const reloaded = await rpc('saves.load', { save_id: state.save_id });
        state = reloaded.state;
        renderAll();
      }
      showBanner('info', `Lua 脚本热重载成功（r${res.scripts.revision}）`);
    });

  $('aiProfileSelect').onchange = () =>
    runBusy(() => act({ type: 'set_ai_profile', profile: $('aiProfileSelect').value }, '切换传统 AI 策略档案'));

  $('aiPreviewBtn').onclick = () =>
    runBusy(async () => {
      const res = await rpc('ai.preview', {
        save_id: state.save_id,
        profile: $('aiProfileSelect').value,
      });
      renderAiDecision(res.decision);
    });

  const runAiMonths = (months) =>
    runBusy(async () => {
      const prevId = state.save_id;
      const res = await rpc('ai.run', {
        save_id: state.save_id,
        months,
        profile: $('aiProfileSelect').value,
        auto_resolve_events: $('aiAutoEvents').checked,
      });
      state = res.state;
      if (state.save_id !== prevId) await refreshSaves();
      const logRes = await rpc('ai.decisions', { save_id: state.save_id, limit: 15 });
      aiLogs = logRes.decisions || [];
      renderAiDecision(state.last_ai_decision);
      renderAll();
      if (currentTab === 'economy') await loadLedgers();
      showBanner(
        'info',
        `AI 托管完成 ${res.months_simulated} 个月${res.stopped_reason ? ` · ${res.stopped_reason}` : ''}`
      );
    });

  $('aiStep1Btn').onclick = () => runAiMonths(1);
  $('aiStep6Btn').onclick = () => runAiMonths(6);
  $('aiStep12Btn').onclick = () => runAiMonths(12);
}

async function boot() {
  shipCtrl = createShipCompanyController({
    getRules: () => rules,
    getState: () => state,
    doAct: act,
    runBusy,
    showBanner,
  });
  bindEvents();
  shipCtrl.bind();
  await runBusy(async () => {
    const [info, cat, saveRes] = await Promise.all([
      rpc('system.info'),
      rpc('rules.catalog'),
      rpc('saves.list'),
    ]);
    sysInfo = info;
    rules = cat;
    saves = saveRes.saves || [];
    renderSystemBadges();
    renderLobby();
    selectTab('lobby');
  });
}

boot();
