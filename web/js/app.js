import { rpc, runtimeMode } from './transport.js';
import { mountStarMap } from './map.js';
import { createShipCompanyController } from './ship_company.js';
import { createEcosystemController } from './ecosystem.js';
import { createMacroEconomyController } from './macro_economy.js';
import { createTutorialController } from './tutorial.js';
import { iconSvg, hydrateStaticIcons } from './icons.js';
import { initV2App } from './v2_client.js';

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

const SPEED_CONFIG = {
  1: { label: '1x', days: 1, intervalMs: 650 },
  2: { label: '2x', days: 1, intervalMs: 260 },
  3: { label: '3x', days: 2, intervalMs: 170 },
  4: { label: '极速', days: 5, intervalMs: 110 },
};

let sysInfo = null;
let rules = null;
let saves = [];
let state = null;
let ledgers = [];
let aiLogs = [];
let currentTab = 'lobby';
let activeDrawer = null; // 'economy' | 'events' | 'ai' | null
let mapCtrl = null;
let busy = false;
let shipCtrl = null;
let ecoCtrl = null;
let macroCtrl = null;
let tutorialCtrl = null;
let v2Ctrl = null;

function enterV2Mode({ startLordTutorial = false } = {}) {
  pauseClock();
  const mount = $('v2AppMount');
  const classicHeader = document.querySelector('header.hud-top');
  const classicShell = $('appShell');
  if (classicHeader) classicHeader.hidden = true;
  if (classicShell) classicShell.hidden = true;
  if (mount) {
    mount.hidden = false;
    if (!v2Ctrl) {
      v2Ctrl = initV2App(mount, {
        onReturnClassic: () => {
          mount.hidden = true;
          delete document.documentElement.dataset.role;
          if (classicHeader) classicHeader.hidden = false;
          if (classicShell) classicShell.hidden = false;
        },
      });
    } else if (!startLordTutorial) {
      v2Ctrl.openLobby();
    }
    if (startLordTutorial) {
      v2Ctrl.startLordTutorial?.();
    }
  }
}

// Stellaris-style continuous daily clock state (persists speed across auto-pauses & reloads)
function readInitialClockSpeed() {
  try {
    const saved = Number(localStorage.getItem('starcompany.clockSpeed'));
    if (SPEED_CONFIG[saved]) return saved;
  } catch {}
  return 1;
}
let clockRunning = false;
let clockSpeed = readInitialClockSpeed();
let resumeClockSpeed = clockSpeed;
let clockTimer = null;
let tickInFlight = false;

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

function clearInfoBanner() {
  const info = $('infoBanner');
  if (info) info.hidden = true;
  const txt = $('infoBannerText');
  if (txt) txt.textContent = '';
}

function showBanner(kind, message) {
  const err = $('errorBanner');
  const info = $('infoBanner');
  const errTxt = $('errorBannerText');
  const infoTxt = $('infoBannerText');
  if (err) err.hidden = true;
  if (info) info.hidden = true;
  if (!message) {
    if (errTxt) errTxt.textContent = '';
    if (infoTxt) infoTxt.textContent = '';
    return;
  }
  const target = kind === 'error' ? err : info;
  const textNode = kind === 'error' ? errTxt : infoTxt;
  if (textNode) textNode.textContent = message;
  else if (target) target.textContent = message;
  if (target) target.hidden = false;
}

async function runBusy(fn) {
  if (busy) return;
  busy = true;
  showBanner(null, '');
  try {
    // Wait for any in-flight daily tick to settle before mutating the save atomically.
    while (tickInFlight) {
      await new Promise((r) => setTimeout(r, 20));
    }
    await fn();
  } catch (err) {
    showBanner('error', err.message || String(err));
  } finally {
    busy = false;
  }
}

const PRIMARY_VIEWS = ['lobby', 'factory', 'map', 'design', 'contracts', 'ecosystem', 'rd'];

const DRAWER_IDS = {
  economy: 'drawerEconomy',
  events: 'drawerEvents',
  ai: 'drawerAi',
};

function closeAllDrawers() {
  activeDrawer = null;
  const backdrop = $('drawerBackdrop');
  if (backdrop) backdrop.hidden = true;
  for (const id of Object.values(DRAWER_IDS)) {
    const el = $(id);
    if (el) el.hidden = true;
  }
  $('ledgerDrawerBtn')?.classList.remove('is-active');
  $('eventsDrawerBtn')?.classList.remove('is-active');
  $('aiDrawerToggleBtn')?.classList.remove('is-active');
}

function openDrawer(kind) {
  if (!kind || activeDrawer === kind) {
    closeAllDrawers();
    return;
  }
  if ((kind === 'economy' || kind === 'events') && !state) return;
  closeAllDrawers();
  activeDrawer = kind;
  const target = $(DRAWER_IDS[kind]);
  const backdrop = $('drawerBackdrop');
  if (backdrop) backdrop.hidden = false;
  if (target) target.hidden = false;
  if (kind === 'economy') {
    $('ledgerDrawerBtn')?.classList.add('is-active');
    loadLedgers();
  } else if (kind === 'events') {
    $('eventsDrawerBtn')?.classList.add('is-active');
  } else if (kind === 'ai') {
    $('aiDrawerToggleBtn')?.classList.add('is-active');
  }
}

function selectSubTab(key) {
  const [group] = String(key).split(':');
  if (!group) return;
  document.querySelectorAll(`[data-subtab^="${group}:"]`).forEach((btn) => {
    btn.classList.toggle('is-active', btn.dataset.subtab === key);
  });
  document.querySelectorAll(`[data-subpanel^="${group}:"]`).forEach((panel) => {
    panel.hidden = panel.dataset.subpanel !== key;
  });
  if (key === 'contracts:fiscal' && state) macroCtrl?.render();
  if (key === 'contracts:board' && state) shipCtrl?.syncTab?.('contracts');
  if (key === 'ecosystem:workshop' && state) shipCtrl?.syncTab?.('manufacturing');
  if ((key === 'ecosystem:network' || key === 'ecosystem:licensing') && state) ecoCtrl?.render();
  tutorialCtrl?.sync();
}

function selectFactoryPanel(panel) {
  document.querySelectorAll('[data-factory-panel]').forEach((btn) => {
    btn.classList.toggle('is-active', btn.dataset.factoryPanel === panel);
  });
  const pOrders = $('factoryPanelOrders');
  const pGallery = $('factoryPanelGallery');
  if (pOrders) pOrders.hidden = panel !== 'orders';
  if (pGallery) pGallery.hidden = panel !== 'gallery';
}

function selectTab(rawTab) {
  // Route legacy or drawer-bound tab targets seamlessly into the streamlined 6-view + drawer architecture
  if (rawTab === 'economy') {
    openDrawer('economy');
    return;
  }
  if (rawTab === 'events') {
    openDrawer('events');
    return;
  }

  let tab = rawTab;
  let subKey = null;
  if (rawTab === 'macro') {
    tab = 'contracts';
    subKey = 'contracts:fiscal';
  } else if (rawTab === 'manufacturing') {
    tab = 'ecosystem';
    subKey = 'ecosystem:workshop';
  } else if (rawTab === 'overview') {
    tab = 'rd';
    subKey = 'rd:homeworld';
  } else if (rawTab === 'industry' || rawTab === 'tasks') {
    tab = 'rd';
    subKey = 'rd:ops';
  }

  if (!PRIMARY_VIEWS.includes(tab)) tab = 'factory';
  closeAllDrawers();

  const tabChanged = tab !== currentTab;
  if (tabChanged) {
    showBanner(null, '');
  }
  if (tab === 'lobby') {
    pauseClock();
    if (rules && tabChanged) {
      refreshSaves();
    }
  }
  if (currentTab === 'map' && tab !== 'map' && mapCtrl) {
    mapCtrl.destroy();
    mapCtrl = null;
  }
  currentTab = tab;

  const inGame = Boolean(state);
  const showHud = inGame && tab !== 'lobby';
  $('appShell')?.classList.toggle('is-lobby', !showHud);
  if ($('primaryDock')) $('primaryDock').hidden = !showHud;
  if ($('hudLobbyBrand')) $('hudLobbyBrand').hidden = showHud;
  if ($('hudCompanyInline')) $('hudCompanyInline').hidden = !showHud;
  if ($('gameHeader')) $('gameHeader').hidden = !showHud;
  if ($('hudClockCluster')) $('hudClockCluster').hidden = !showHud;
  if ($('pendingEventBanner')) $('pendingEventBanner').hidden = !showHud || !(state?.events?.pending?.length);

  for (const id of PRIMARY_VIEWS) {
    const view = $(`view-${id}`);
    if (view) view.hidden = id !== tab;
  }
  document.querySelectorAll('[data-tab]').forEach((b) => {
    b.disabled = !inGame && b.dataset.tab !== 'lobby';
    if (b.dataset.tab === tab) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  });

  if (subKey) {
    selectSubTab(subKey);
  }

  if (tab === 'map' && state) {
    mapCtrl = mountStarMap($('starMapHost'), rules, state, {
      onSelectTab: (nextTab) => selectTab(nextTab),
      onDispatchFleet: (fleetId, destId, destName, mode = 'dispatch') =>
        runBusy(() =>
          act(
            { type: 'move_fleet', fleet_id: fleetId, destination: destId },
            mode === 'cancel'
              ? `取消航线并令编队驻留「${destName}」`
              : mode === 'reroute'
                ? `编队改道前往「${destName}」`
                : `派遣编队前往「${destName}」`
          )
        ),
    });
  }
  if (['factory', 'contracts', 'design'].includes(tab) && state) {
    shipCtrl?.syncTab?.(tab);
  }
  if (tab === 'contracts' && state) {
    macroCtrl?.render();
  }
  if (tab === 'ecosystem' && state) {
    ecoCtrl?.render();
    shipCtrl?.syncTab?.('manufacturing');
  }
  tutorialCtrl?.sync();
}

function focusMapSystem(sysId) {
  if (!state) return;
  if (currentTab !== 'map') {
    selectTab('map');
  }
  mapCtrl?.focusSystem?.(sysId, 1.45);
}

function renderSystemBadges() {
  $('runtimeBadge').textContent = runtimeMode() === 'tauri' ? 'Tauri 2 桌面端' : 'Web 网页端';
  if (!sysInfo) return;
  $('scriptBadge').textContent = `Lua r${sysInfo.scripts.revision} (${sysInfo.scripts.loaded_files.length} 脚本)`;
  $('baselineNote').textContent = '四层星际工业链 · 可解耦星区世界包 · 项目制 R&D · 多核异步内核';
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
  const nameInput = $('companyNameInput');
  if (nameInput) {
    nameInput.placeholder = `自定义公司名（留空默认：${p.company_name}）`;
  }
}

function updateWorldPackDesc() {
  const w = rules.world_packs.find((x) => x.id === $('worldPackSelect').value);
  if (!w) return;
  $('worldPackDesc').textContent = `${w.tagline}（战争驱动 ${(w.war_intensity * 100).toFixed(0)}%）`;
}

function syncSpeedButtons() {
  const activeSpeed = SPEED_CONFIG[clockSpeed] ? clockSpeed : 1;
  document.querySelectorAll('.speed-btn').forEach((btn) => {
    const isMatch = Number(btn.dataset.speed) === activeSpeed;
    btn.classList.toggle('is-active', isMatch);
    btn.setAttribute('aria-pressed', isMatch ? 'true' : 'false');
  });
}

function renderClockBar() {
  syncSpeedButtons();
  const cfg = SPEED_CONFIG[clockSpeed] || SPEED_CONFIG[1];
  const resumeBtn = $('resumeAfterCeremonyBtn');
  if (resumeBtn) {
    resumeBtn.textContent = `▶ 收入并按 ${cfg.label} 继续`;
  }
  if (!state) return;
  const daysElapsed = Number(state.days_elapsed ?? (state.months_elapsed || 0) * 30);
  const dayOfMonth = (daysElapsed % 30) + 1;
  const daysToMonthEnd = 30 - (daysElapsed % 30);
  const hasPending = Boolean(state.events?.pending?.length);

  $('gameDate').textContent = state.date;
  const dayMetaText = `第 ${dayOfMonth}/30 天 · 下次月结 ${daysToMonthEnd} 天（每月 1 日宏观结算）`;
  const meta = $('monthDayMeta');
  if (meta) meta.textContent = dayMetaText;
  const dateWrap = $('hudDateTooltip');
  if (dateWrap) dateWrap.title = dayMetaText;

  const fill = $('monthProgressFill');
  if (fill) {
    fill.style.width = `${Math.round((dayOfMonth / 30) * 100)}%`;
  }
  const pill = $('clockStatusPill');
  if (pill) {
    pill.textContent = hasPending
      ? `事件挂起 · ${cfg.label}`
      : clockRunning
        ? `运行中 · ${cfg.label}`
        : `已暂停 · ${cfg.label}`;
    pill.classList.toggle('is-running', clockRunning && !hasPending);
  }
  const toggleBtn = $('clockToggleBtn');
  if (toggleBtn) {
    toggleBtn.disabled = hasPending;
    toggleBtn.classList.toggle('is-running', clockRunning && !hasPending);
    toggleBtn.textContent = clockRunning && !hasPending ? '⏸ 暂停' : `▶ ${cfg.label}`;
    toggleBtn.title = clockRunning && !hasPending ? '暂停时间 (Space)' : `按 ${cfg.label} 倍速继续 (Space)`;
  }
  const advBtn = $('advanceMonthBtn');
  if (advBtn) {
    advBtn.disabled = hasPending;
  }
  shipCtrl?.syncClock();
}

function pauseClock(bannerMsg = '') {
  if (SPEED_CONFIG[clockSpeed]) {
    resumeClockSpeed = clockSpeed;
  }
  clockRunning = false;
  if (clockTimer) {
    clearTimeout(clockTimer);
    clockTimer = null;
  }
  renderClockBar();
  if (bannerMsg) showBanner('info', bannerMsg);
}

function scheduleNextTick(delayOverride = null) {
  if (!clockRunning) return;
  if (clockTimer) clearTimeout(clockTimer);
  const cfg = SPEED_CONFIG[clockSpeed] || SPEED_CONFIG[1];
  const delay = delayOverride != null ? delayOverride : cfg.intervalMs;
  clockTimer = setTimeout(runDailyTick, delay);
}

function startClock() {
  if (!state || currentTab === 'lobby') return;
  if (state.events?.pending?.length) {
    showBanner('error', '存在待决星际事件，请先处置后再继续推进时间。');
    return;
  }
  const ceremony = $('ceremonyBackdrop');
  if (ceremony && !ceremony.hidden) {
    ceremony.hidden = true;
    window.dispatchEvent(new CustomEvent('starcompany:ceremony-change', { detail: { open: false } }));
  }
  // Always restore the exact speed active prior to pause / auto-pause.
  if (SPEED_CONFIG[resumeClockSpeed]) {
    clockSpeed = resumeClockSpeed;
  }
  clearInfoBanner();
  clockRunning = true;
  renderClockBar();
  tutorialCtrl?.sync();
  scheduleNextTick(40);
}

function toggleClock() {
  if (clockRunning) pauseClock();
  else startClock();
}

function setClockSpeed(speed) {
  if (!SPEED_CONFIG[speed]) return;
  clockSpeed = speed;
  resumeClockSpeed = speed;
  try {
    localStorage.setItem('starcompany.clockSpeed', String(speed));
  } catch {}
  renderClockBar();
  if (clockRunning && !tickInFlight) {
    scheduleNextTick(40);
  }
}

async function runDailyTick() {
  clockTimer = null;
  if (!clockRunning || !state || currentTab === 'lobby') return;
  if (state.events?.pending?.length) {
    pauseClock('⚠ 存在待决星际事件，时间已自动暂停');
    return;
  }
  const ceremony = $('ceremonyBackdrop');
  if (ceremony && !ceremony.hidden) {
    pauseClock();
    return;
  }
  if (busy || tickInFlight) {
    scheduleNextTick(70);
    return;
  }

  tickInFlight = true;
  const cfg = SPEED_CONFIG[clockSpeed] || SPEED_CONFIG[1];
  const autoPause = Boolean($('autoPauseCheck')?.checked);
  const prevId = state.save_id;
  const prevDelivCount = (state.ship_company?.deliveries || []).length;
  const prevBuildsCount = (state.ship_company?.shipyard_builds || []).length;
  const prevActiveContractsCount = (state.ship_company?.contracts_active || []).length;
  const prevQueue = [...(state.ship_company?.factory_queue || [])];
  const prevMonth = state.months_elapsed;

  try {
    const res = await rpc('game.act', {
      save_id: state.save_id,
      action: {
        type: 'advance_days',
        days: cfg.days,
        stop_on_delivery: autoPause,
      },
    });
    state = res.state;

    // Detect completed factory machine batches and fire emerald completion toasts!
    const nextQueueIds = new Set((state.ship_company?.factory_queue || []).map((j) => j.id));
    let anyFactoryDone = false;
    for (const job of prevQueue) {
      if (!nextQueueIds.has(job.id)) {
        anyFactoryDone = true;
        shipCtrl?.triggerFactoryBurst(job.machine_id, `+${job.quantity} ${job.label} 入库`, 'emerald');
      }
    }

    const newDels = state.ship_company?.deliveries || [];
    const deliveredNow = newDels.length > prevDelivCount;
    const buildsChanged = (state.ship_company?.shipyard_builds || []).length !== prevBuildsCount;
    const activeContractsChanged =
      (state.ship_company?.contracts_active || []).length !== prevActiveContractsCount;
    const monthSettled = (res.settled_months || 0) > 0 || state.months_elapsed !== prevMonth;
    const hasPending = Boolean(state.events?.pending?.length);
    const saveForked = state.save_id !== prevId;
    const majorChange =
      monthSettled ||
      deliveredNow ||
      buildsChanged ||
      activeContractsChanged ||
      hasPending ||
      saveForked ||
      anyFactoryDone;

    if (saveForked) {
      await refreshSaves();
    }
    renderAll({ isDailyTick: !majorChange });
    if (monthSettled && activeDrawer === 'economy') {
      loadLedgers();
    }

    if (hasPending || state.auto_pause_reason === 'event') {
      pauseClock(`⚠ ${state.date} 触发星际事件，时间已自动暂停（恢复后将保持 ${cfg.label} 倍速）`);
      return;
    }

    if (deliveredNow) {
      const latest = newDels[newDels.length - 1];
      if (autoPause || state.auto_pause_reason === 'ship_delivered') {
        pauseClock(`🚀 ${state.date} 飞船「${latest.blueprint_name}」竣工交付，时间已自动暂停（恢复后将保持 ${cfg.label} 倍速）`);
        shipCtrl?.openDeliveryCeremony(latest);
        return;
      }
      showBanner('info', `🚀 ${state.date} 飞船「${latest.blueprint_name}」竣工交付！已收录至船坞展厅。`);
    }
  } catch (err) {
    pauseClock();
    showBanner('error', err.message || String(err));
    return;
  } finally {
    tickInFlight = false;
  }

  if (clockRunning) {
    scheduleNextTick();
  }
}

function renderResourceTicker() {
  const host = $('resourceTicker');
  if (!host || !state) return;
  host.replaceChildren();
  const r = state.resources || {};
  const fcNet = state.forecast?.net || {};
  const sc = state.ship_company || {};
  const comp = Math.round(sc.industrial_goods?.composites || 0);
  const scnd = Math.round(sc.industrial_goods?.superconductors || 0);
  const arm = Math.round(sc.industrial_goods?.armor_plate || 0);
  const buildsCnt = (sc.shipyard_builds || []).length;
  const queueLen = (sc.factory_queue || []).length;

  const items = [
    {
      ico: 'credits',
      label: '信用',
      val: Number(r.trade || 0).toFixed(1),
      delta: fmtSigned(fcNet.trade),
      cls: 'is-cash',
      tip: `贸易信用 ${Number(r.trade || 0).toFixed(2)}（月净变化 ${fmtSigned(fcNet.trade)}）`,
    },
    {
      ico: 'energy',
      label: '能量',
      val: fmtNum(r.energy),
      delta: fmtSigned(fcNet.energy),
      cls: 'is-energy',
      tip: `能量库存 ${fmtNum(r.energy)}（独立工业能源资源，月净变化 ${fmtSigned(fcNet.energy)}）`,
    },
    {
      ico: 'alloys',
      label: '合金',
      val: fmtNum(r.alloys),
      delta: fmtSigned(fcNet.alloys),
      cls: 'is-mat',
      tip: `合金 ${fmtNum(r.alloys)}（月净变化 ${fmtSigned(fcNet.alloys)}）`,
    },
    {
      ico: 'minerals',
      label: '矿物',
      val: fmtNum(r.minerals),
      delta: fmtSigned(fcNet.minerals),
      cls: 'is-mat',
      tip: `矿物 ${fmtNum(r.minerals)}（月净变化 ${fmtSigned(fcNet.minerals)}）`,
    },
    {
      ico: 'goods',
      label: 'L1工材',
      val: `${comp}/${scnd}/${arm}`,
      delta: '',
      cls: 'is-mat',
      tip: `L1 中层工业品：复合材料 ${comp} · 超导材料 ${scnd} · 装甲板 ${arm}`,
    },
    {
      ico: 'shipyard',
      label: '船坞',
      val: `${buildsCnt}/2`,
      delta: queueLen ? `Q${queueLen}` : '',
      cls: 'is-cap',
      tip: `船坞产能 ${sc.shipyard_labor_capacity || 0}h/月 · 在建 ${buildsCnt} 艘 · 产线队列 ${queueLen} 项`,
    },
  ];

  for (const it of items) {
    const chip = node('div', null, `hud-res-pill ${it.cls}`);
    chip.title = it.tip;
    chip.append(
      iconSvg(it.ico, 14, 'hud-res-ico'),
      node('span', it.label, 'hud-res-lbl'),
      node('strong', it.val, 'hud-res-val')
    );
    if (it.delta) {
      const dCls = it.delta.startsWith('-') ? 'hud-res-delta neg' : it.delta.startsWith('+') ? 'hud-res-delta pos' : 'hud-res-delta';
      chip.append(node('small', it.delta, dCls));
    }
    host.append(chip);
  }
}

function renderAll({ isDailyTick = false } = {}) {
  const inGame = Boolean(state);
  $('checkpointBtn').disabled = !inGame;
  if ($('ledgerDrawerBtn')) $('ledgerDrawerBtn').disabled = !inGame;
  if ($('eventsDrawerBtn')) $('eventsDrawerBtn').disabled = !inGame;
  $('aiControls').hidden = !inGame;
  $('aiIdleHint').hidden = inGame;
  if (!state) {
    tutorialCtrl?.sync();
    return;
  }

  renderClockBar();
  renderResourceTicker();

  if (isDailyTick) {
    shipCtrl?.renderAll({ isDailyTick: true });
    if (currentTab === 'contracts') macroCtrl?.render();
    tutorialCtrl?.sync();
    return;
  }

  const packName = rules?.world_packs?.find((w) => w.id === state.ship_company?.world_pack_id)?.name || state.ship_company?.world_pack_id || '';
  const metaText = `总部：${state.homeworld.name}（${state.homeworld.planet_class}）· 人口 ${state.homeworld.population} · 存档 ${state.save_id.slice(0, 8)}${
    state.save_kind === 'manual' ? '（只读快照）' : ''
  }`;
  $('companyTitle').textContent = state.company_name;
  $('headerWorldPackBadge').textContent = packName;
  $('companyMeta').textContent = metaText;
  if ($('hudCompanyInline')) $('hudCompanyInline').title = `${state.company_name} · 世界包：${packName} · ${metaText}`;
  $('aiProfileSelect').value = state.ai_profile;
  $('strategySelect').value = state.strategy;

  renderPendingEvents();
  renderOverview();
  renderRd();
  renderEconomy();
  renderIndustry();
  renderTasks();
  renderEventsTab();
  shipCtrl?.renderAll({ isDailyTick: false });
  ecoCtrl?.render();
  macroCtrl?.render();
  renderAiHistory();
  if (currentTab === 'map' && mapCtrl) mapCtrl.update(state);
  tutorialCtrl?.sync();
}

function renderPendingEvents() {
  const pending = state.events?.pending || [];
  $('pendingEventBanner').hidden = currentTab === 'lobby' || !pending.length;
  const badge = $('pendingEventBadge');
  if (badge) {
    badge.hidden = !pending.length;
    badge.textContent = String(pending.length);
  }
  renderClockBar();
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
    repHost.append(node('small', '按空格键（Space）或点击右上角时间控制栏启动运行（或使用右侧「AI 托管」）后，这里会汇总逐期变化与事件。'));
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

  if (ledger.orders?.length) {
    host.append(node('h3', '当月即时操作与备料扣减（订单前 → 期初）'));
    const ordBox = node('div');
    for (const o of ledger.orders) {
      const deltaStr = Object.entries(o.delta || {})
        .map(([k, v]) => `${resName(k)} ${fmtSigned(v)}`)
        .join('、');
      ordBox.append(
        node('small', `[${o.action}] ${o.summary}（${deltaStr}）`),
        document.createElement('br')
      );
    }
    host.append(ordBox);
  }

  if (ledger.cashflows?.length) {
    host.append(node('h3', '当月飞船公司结算流水（已计入上表产出/消耗与期末余额）'));
    const cfBox = node('div');
    for (const cf of ledger.cashflows) {
      const amt = Number(cf.amount || 0);
      cfBox.append(
        node(
          'small',
          `[${cf.kind}] ${cf.label} · ${resName(cf.resource)} ${amt >= 0 ? '+' : ''}${amt.toFixed(2)}`,
          amt >= 0 ? 'pos' : 'neg'
        ),
        document.createElement('br')
      );
    }
    host.append(cfBox);
  }

  if (ledger.expenses?.length) {
    host.append(node('h3', '当月星球维护与研发支出流水'));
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
  pauseClock();
  const res = await rpc('saves.load', { save_id: saveId });
  state = res.state;
  shipCtrl?.resetDraft();
  const logRes = await rpc('ai.decisions', { save_id: state.save_id, limit: 15 });
  aiLogs = logRes.decisions || [];
  renderAiDecision(state.last_ai_decision);
  renderAll();
  selectTab('factory');
  await loadLedgers();
}

async function act(action, labelText) {
  if (!state) return;
  const prevId = state.save_id;
  const prevDelivCount = (state.ship_company?.deliveries || []).length;
  const prevQueue = [...(state.ship_company?.factory_queue || [])];
  const res = await rpc('game.act', { save_id: state.save_id, action });
  state = res.state;
  if (state.save_id !== prevId) {
    await refreshSaves();
  }

  // Detect any factory jobs finished during manual month step
  const nextQueueIds = new Set((state.ship_company?.factory_queue || []).map((j) => j.id));
  for (const job of prevQueue) {
    if (!nextQueueIds.has(job.id)) {
      shipCtrl?.triggerFactoryBurst(job.machine_id, `+${job.quantity} ${job.label} 入库`, 'emerald');
    }
  }

  renderAll();
  if (activeDrawer === 'economy') await loadLedgers();

  if (state.events?.pending?.length) {
    pauseClock(`⚠ ${state.date} 触发星际事件，时间已自动暂停`);
  }

  // Trigger celebratory Ship Launch & Acceptance Ceremony whenever new ships complete!
  const newDels = state.ship_company?.deliveries || [];
  if (newDels.length > prevDelivCount) {
    pauseClock();
    const latest = newDels[newDels.length - 1];
    shipCtrl?.openDeliveryCeremony(latest);
  }

  if (labelText && !state.events?.pending?.length) {
    showBanner('info', `${state.date} · ${labelText} 已完成`);
  }
}

function bindEvents() {
  document.querySelectorAll('[data-tab]').forEach((b) => {
    b.onclick = () => selectTab(b.dataset.tab);
  });
  document.querySelectorAll('[data-subtab]').forEach((b) => {
    b.onclick = () => selectSubTab(b.dataset.subtab);
  });
  document.querySelectorAll('[data-factory-panel]').forEach((b) => {
    b.onclick = () => selectFactoryPanel(b.dataset.factoryPanel);
  });

  $('ledgerDrawerBtn')?.addEventListener('click', () => openDrawer('economy'));
  $('eventsDrawerBtn')?.addEventListener('click', () => openDrawer('events'));
  $('aiDrawerToggleBtn')?.addEventListener('click', () => openDrawer('ai'));
  $('tutorialToggleBtn')?.addEventListener('click', () => tutorialCtrl?.toggleOrReplay());
  $('openLedgerFromFactoryBtn')?.addEventListener('click', () => openDrawer('economy'));
  $('drawerBackdrop')?.addEventListener('click', () => closeAllDrawers());
  document.querySelectorAll('[data-close-drawer]').forEach((b) => {
    b.onclick = () => closeAllDrawers();
  });

  $('errorBannerClose')?.addEventListener('click', () => showBanner(null, ''));
  $('infoBannerClose')?.addEventListener('click', () => clearInfoBanner());

  $('themeToggle').onclick = () => {
    const root = document.documentElement;
    root.dataset.theme = root.dataset.theme === 'light' ? 'dark' : 'light';
    try { localStorage.setItem('starcompany.theme', root.dataset.theme); } catch {}
  };

  $('presetSelect').onchange = updatePresetDesc;
  $('worldPackSelect').onchange = updateWorldPackDesc;
  $('resetCompanyNameBtn')?.addEventListener('click', () => {
    const p = rules?.presets?.find((x) => x.id === $('presetSelect').value);
    if (p && $('companyNameInput')) {
      $('companyNameInput').value = p.company_name;
    }
  });
  $('refreshSavesBtn').onclick = () => runBusy(refreshSaves);

  const launchNewCompany = ({ tutorialMode = false, useTutorialDefaults = false } = {}) =>
    runBusy(async () => {
      pauseClock();
      const customName = $('companyNameInput')?.value?.trim() || '';
      const payload = {
        preset_id: useTutorialDefaults ? 'omni_star_corp' : $('presetSelect').value,
        world_pack_id: useTutorialDefaults ? 'frontier_trade' : $('worldPackSelect').value,
        tutorial_mode: Boolean(tutorialMode),
      };
      if (customName) payload.company_name = customName;
      const res = await rpc('saves.new', payload);
      state = res.state;
      shipCtrl?.resetDraft();
      aiLogs = [];
      ledgers = [];
      await refreshSaves();
      renderAiDecision(null);
      renderAll();
      selectTab('factory');
      showBanner(
        'info',
        tutorialMode
          ? `🚀 欢迎进入「首舰启航」新手教学！跟着高亮引导完成第一艘飞船制造吧。`
          : `已创立「${state.company_name}」，按空格键（Space）即可启动时间流动。`
      );
    });

  $('newTutorialGameBtn')?.addEventListener('click', () =>
    launchNewCompany({ tutorialMode: true, useTutorialDefaults: true })
  );

  $('newGameBtn').onclick = () =>
    launchNewCompany({
      tutorialMode: Boolean($('newGameTutorialCheck')?.checked),
      useTutorialDefaults: false,
    });

  $('checkpointBtn').onclick = () =>
    runBusy(async () => {
      const res = await rpc('saves.checkpoint', { save_id: state.save_id });
      await refreshSaves();
      showBanner('info', `已创建不可变快照 ${res.snapshot.save_id.slice(0, 8)}（${res.snapshot.date}）`);
    });

  // Stellaris-style continuous daily clock controls
  $('clockToggleBtn').onclick = () => toggleClock();
  $('resumeAfterCeremonyBtn')?.addEventListener('click', () => startClock());
  document.querySelectorAll('.speed-btn').forEach((btn) => {
    btn.onclick = () => setClockSpeed(Number(btn.dataset.speed));
  });
  $('advanceMonthBtn').onclick = () => {
    pauseClock();
    runBusy(() => act({ type: 'advance', months: 1 }, '快进 1 个月（30 天）'));
  };

  // Global hotkeys: Space = pause/resume, 1-4 = speed tiers, Escape = close modal/drawer
  window.addEventListener('keydown', (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const tag = e.target?.tagName || '';
    const isTyping =
      tag === 'TEXTAREA' ||
      tag === 'SELECT' ||
      (tag === 'INPUT' && e.target.type !== 'checkbox') ||
      Boolean(e.target?.isContentEditable);

    const ceremony = $('ceremonyBackdrop');
    const modalOpen = Boolean(ceremony && !ceremony.hidden);

    if (e.code === 'Escape') {
      if (modalOpen) {
        e.preventDefault();
        ceremony.hidden = true;
        window.dispatchEvent(new CustomEvent('starcompany:ceremony-change', { detail: { open: false } }));
        return;
      }
      if (activeDrawer) {
        e.preventDefault();
        closeAllDrawers();
        return;
      }
    }

    if (isTyping || !state || currentTab === 'lobby') return;

    if (e.code === 'Space') {
      if (e.repeat) {
        e.preventDefault();
        return;
      }
      e.preventDefault();
      if (modalOpen) {
        ceremony.hidden = true;
        window.dispatchEvent(new CustomEvent('starcompany:ceremony-change', { detail: { open: false } }));
        return;
      }
      toggleClock();
      return;
    }

    if (!modalOpen && ['Digit1', 'Digit2', 'Digit3', 'Digit4'].includes(e.code)) {
      const spd = Number(e.code.slice(-1));
      setClockSpeed(spd);
    }
  });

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
      pauseClock();
      const prevId = state.save_id;
      const prevDelivCount = (state.ship_company?.deliveries || []).length;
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
      if (activeDrawer === 'economy') await loadLedgers();
      const newDels = state.ship_company?.deliveries || [];
      if (newDels.length > prevDelivCount) {
        shipCtrl?.openDeliveryCeremony(newDels[newDels.length - 1]);
      }
      showBanner(
        'info',
        `AI 托管完成 ${res.months_simulated} 个月${res.stopped_reason ? ` · ${res.stopped_reason}` : ''}`
      );
    });

  $('aiStep1Btn').onclick = () => runAiMonths(1);
  $('aiStep6Btn').onclick = () => runAiMonths(6);
  $('aiStep12Btn').onclick = () => runAiMonths(12);
}

async function persistTutorialState(patch, { silent = false } = {}) {
  if (!state) return;
  const doPersist = async () => {
    while (tickInFlight) {
      await new Promise((r) => setTimeout(r, 20));
    }
    const prevId = state.save_id;
    const res = await rpc('game.act', {
      save_id: state.save_id,
      action: { type: 'update_tutorial', ...patch },
    });
    state = res.state;
    if (state.save_id !== prevId) {
      await refreshSaves();
    }
    renderAll();
  };
  if (silent) {
    while (busy || tickInFlight) {
      await new Promise((r) => setTimeout(r, 35));
    }
    if (!state) return;
    busy = true;
    try {
      await doPersist();
    } catch {} finally {
      busy = false;
    }
    return;
  }
  await runBusy(doPersist);
}

async function boot() {
  shipCtrl = createShipCompanyController({
    getRules: () => rules,
    getState: () => state,
    getClockInfo: () => ({ running: clockRunning, speed: clockSpeed }),
    doAct: act,
    runBusy,
    showBanner,
    selectTab,
    focusMapSystem,
  });
  ecoCtrl = createEcosystemController({
    getRules: () => rules,
    getState: () => state,
    doAct: act,
    runBusy,
    selectTab,
    focusMapSystem,
  });
  macroCtrl = createMacroEconomyController({
    getRules: () => rules,
    getState: () => state,
    doAct: act,
    runBusy,
    focusMapSystem,
  });
  tutorialCtrl = createTutorialController({
    getState: () => state,
    getCurrentTab: () => currentTab,
    selectTab,
    selectSubTab,
    persistTutorial: persistTutorialState,
    startClockAtSpeed: (spd) => {
      setClockSpeed(spd);
      startClock();
    },
    isClockRunning: () => clockRunning,
    showBanner,
  });
  hydrateStaticIcons();
  bindEvents();
  $('openV2ModeBtn')?.addEventListener('click', () => enterV2Mode());
  $('lobbyEnterV2Btn')?.addEventListener('click', () => enterV2Mode());
  $('newLordTutorialBtn')?.addEventListener('click', () => enterV2Mode({ startLordTutorial: true }));
  syncSpeedButtons();
  shipCtrl.bind();
  const urlParams = new URLSearchParams(window.location.search);
  if (urlParams.has('v2room') || urlParams.get('mode') === 'v2') {
    enterV2Mode();
    return;
  }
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
