/**
 * StarCompany V2 · Live Two-Player WebSocket Client & Asymmetric Lobby Shell
 * --------------------------------------------------------------------------
 * Exports:
 *   initV2App(mountEl, { onReturnClassic })
 *     -> { openLobby(), joinRoom(roomId, role, token), destroy() }
 */

import { createLordUi } from './lord_ui.js';
import { createCorpV2Ui } from './corp_v2_ui.js';
import { createNobleRoll } from './noble_roll.js';
import { createPlanetView } from './planet_view.js';
import { morphHtml } from './dom_morph.js';

const SYSTEM_COUNTS = [
  { n: 30, maxEmpires: 3, label: '30 星 · 迷你' },
  { n: 48, maxEmpires: 4, label: '48 星 · 推荐' },
  { n: 72, maxEmpires: 6, label: '72 星 · 中型' },
  { n: 100, maxEmpires: 7, label: '100 星 · 宏大' },
  { n: 128, maxEmpires: 7, label: '128 星 · 史诗' },
];

function maxEmpiresFor(n) {
  const found = SYSTEM_COUNTS.find((x) => x.n === Number(n));
  return found ? found.maxEmpires : 4;
}

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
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

function formatSimDate(clockOrDay, startYear = 2200) {
  const day = typeof clockOrDay === 'object' ? num(clockOrDay?.day, 0) : num(clockOrDay, 0);
  const yr0 = typeof clockOrDay === 'object' ? num(clockOrDay?.start_year, startYear) : startYear;
  const totalMonths = Math.floor(day / 30);
  const years = Math.floor(totalMonths / 12);
  const month = (totalMonths % 12) + 1;
  const dom = (day % 30) + 1;
  const yStr = String(yr0 + years).padStart(4, '0');
  const mStr = String(month).padStart(2, '0');
  const dStr = String(dom).padStart(2, '0');
  return { text: `${yStr}.${mStr}.${dStr}`, dayOfMonth: dom, monthIndex: totalMonths };
}

function tokenStorageKey(roomId, role) {
  return `starcompany.v2.token.${roomId}.${role}`;
}

function saveToken(roomId, role, token) {
  if (!roomId || !role || !token) return;
  try { localStorage.setItem(tokenStorageKey(roomId, role), token); } catch {}
}

function loadToken(roomId, role) {
  if (!roomId || !role) return null;
  try { return localStorage.getItem(tokenStorageKey(roomId, role)); } catch { return null; }
}

function imperialEmblemSvg(size = 24) {
  return `<svg viewBox="0 0 32 32" width="${size}" height="${size}" fill="none" aria-hidden="true">
    <path d="M4 13 L11 11 L13 6 L16 10 L19 6 L21 11 L28 13 L23 18 L25 24 L16 21 L7 24 L9 18 Z" fill="rgba(212,168,79,0.25)" stroke="#f2cf7e" stroke-width="1.6" stroke-linejoin="round"/>
    <circle cx="16" cy="15" r="3" fill="#b91c1c" stroke="#f6dc9b" stroke-width="1.2"/>
    <path d="M9 26 H23" stroke="#d4a84f" stroke-width="1.8" stroke-linecap="round"/>
  </svg>`;
}

function corpEmblemSvg(size = 24) {
  return `<svg viewBox="0 0 32 32" width="${size}" height="${size}" fill="none" aria-hidden="true">
    <polygon points="16,3 27,9.5 27,22.5 16,29 5,22.5 5,9.5" fill="rgba(56,189,248,0.14)" stroke="#38bdf8" stroke-width="1.6"/>
    <circle cx="16" cy="16" r="5.2" stroke="#f59e0b" stroke-width="1.8" stroke-dasharray="3 2"/>
    <circle cx="16" cy="16" r="2.2" fill="#7dd3fc"/>
  </svg>`;
}

async function postApi(method, body = {}) {
  const res = await fetch(`/api/${encodeURIComponent(method)}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    cache: 'no-store',
  });
  const payload = await res.json().catch(() => ({}));
  if (!res.ok || payload?.error) {
    const msg =
      typeof payload?.error === 'string'
        ? payload.error
        : payload?.error?.message || payload?.message || `HTTP ${res.status}`;
    throw new Error(msg);
  }
  return payload;
}

export function initV2App(mountEl, { onReturnClassic } = {}) {
  let destroyed = false;
  const nobleRoll=createNobleRoll();
  const planetView = createPlanetView();
  let mode = 'lobby'; // 'lobby' | 'room'

  // Lobby state (leave map_seed empty by default so backend generates a fresh random spiral galaxy every time!)
  const lobbyDraft = {
    selectedRole: 'lord',
    name: '星区双雄 · 帝国与巨企',
    map_seed: '',
    system_count: 48,
    empire_count: 4,
    lord_name: '天枢星际帝国',
    corp_name: '圣铸轨道垄断集团',
    lord_is_ai: false,
    corp_is_ai: false,
    clock_mode: 'coop_flexible',
  };
  let roomsList = [];
  let lastRoomsJson = '';
  let createdRoomInfo = null;
  let lobbyLoading = false;
  let lobbyPollTimer = 0;

  // Room & WS state
  let roomId = null;
  let role = null; // 'lord' | 'corp'
  let token = null;
  let ws = null;
  let wsState = 'closed'; // 'connecting' | 'open' | 'reconnecting' | 'closed'
  let reconnectTimer = 0;
  let reconnectDelay = 1000;
  let localRev = 0;
  // Monotonic epoch-based nonce seed so F5/reload never collides with server idempotency cache!
  let nonceSeq = Date.now() * 100 + Math.floor(Math.random() * 100);
  let currentView = null;
  let currentClock = { paused: true, effective_speed: 1, speed: 1, day: 0 };
  let luaRevision = 1;
  let aiEnabled = false;
  let eventFeed = [];
  let chronicleOpen = false;
  let roleUi = null;

  // Root DOM scaffold
  mountEl.innerHTML = `
    <div class="v2-root" data-v2-root>
      <div data-v2-body></div>
      <div class="v2-toast-stack" data-v2-toasts></div>
    </div>
  `;
  const bodyEl = mountEl.querySelector('[data-v2-body]');
  const toastsEl = mountEl.querySelector('[data-v2-toasts]');

  const recentToasts = new Map();

  // The room includes the machine version in blueprint receipts for CLI consumers.
  const playerMessage = text => String(text).replace(/ · 规范版本 inst_[a-z0-9_]+/g, '');

  function showToast(message, kind = 'info', durationMs = 3400) {
    message = playerMessage(message);
    if (destroyed || !toastsEl) return;
    const key = `${kind}:${message}`;
    const now = Date.now();
    if (now - (recentToasts.get(key) || 0) < 2200) return;
    recentToasts.set(key, now);
    if (recentToasts.size > 24) {
      for (const [k, ts] of recentToasts.entries()) {
        if (now - ts > 6000) recentToasts.delete(k);
      }
    }
    const node = document.createElement('div');
    node.className = `v2-toast is-${kind}`;
    node.innerHTML = `<span>${escapeHtml(message)}</span><button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:2px 6px">✕</button>`;
    let tid = 0;
    const dismiss = () => {
      if (tid) clearTimeout(tid);
      node.remove();
    };
    node.querySelector('button').addEventListener('click', dismiss);
    toastsEl.appendChild(node);
    while (toastsEl.children.length > 4) toastsEl.firstChild.remove();
    tid = setTimeout(dismiss, Math.min(6000, Math.max(1800, durationMs)));
  }

  function buildShareUrl(rid, targetRole) {
    const url = new URL(window.location.href);
    url.searchParams.set('v2room', rid);
    url.searchParams.set('role', targetRole);
    return url.toString();
  }

  function openOtherRoleTab(rid = roomId, curRole = role) {
    if (!rid) return;
    const other = curRole === 'lord' ? 'corp' : 'lord';
    const url = buildShareUrl(rid, other);
    window.open(url, '_blank', 'noopener');
    showToast(`已在新标签页开启「${other === 'lord' ? '太空领主' : '国家垄断公司'}」视角`, 'info');
  }

  function clearUrlParams() {
    try {
      const url = new URL(window.location.href);
      url.searchParams.delete('v2room');
      url.searchParams.delete('role');
      window.history.replaceState({}, '', url.toString());
    } catch {}
  }

  function setUrlParams(rid, r) {
    try {
      const url = new URL(window.location.href);
      url.searchParams.set('v2room', rid);
      url.searchParams.set('role', r);
      window.history.replaceState({}, '', url.toString());
    } catch {}
  }

  // ==================== WEBSOCKET ENGINE ====================
  // A dependent command must wait for the authoritative patch and matching receipt.
  const receipts = new Map();
  function cancelReceipts() {
    for (const done of receipts.values()) done({ ok: false });
    receipts.clear();
  }

  function closeWs() {
    cancelReceipts();
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = 0;
    }
    if (ws) {
      ws.onopen = null;
      ws.onmessage = null;
      ws.onerror = null;
      ws.onclose = null;
      try { ws.close(); } catch {}
      ws = null;
    }
    wsState = 'closed';
  }

  function wsSend(frame) {
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      showToast('连接未就绪，正在等待 WebSocket 重连...', 'err');
      return false;
    }
    ws.send(JSON.stringify(frame));
    return true;
  }

  function sendCmd(cmd, onReceipt) {
    const nonce = nonceSeq++;
    const ok = wsSend({ type: 'cmd', nonce, target_day: null, cmd });
    if (ok && typeof onReceipt === 'function') receipts.set(nonce, onReceipt);
    return ok;
  }

  function sendCustomAction(actionId, params = {}) {
    return sendCmd({
      type: 'custom_action',
      action_id: String(actionId || ''),
      params: params && typeof params === 'object' ? params : {},
    });
  }

  function sendClockVote(paused, speed) {
    wsSend({ type: 'clock_vote', paused: Boolean(paused), speed: Number(speed) || 1 });
  }

  function sendStepDays(days) {
    wsSend({ type: 'step_days', days: Number(days) || 1 });
  }

  function sendToggleAi(enabled) {
    wsSend({ type: 'toggle_ai', enabled: Boolean(enabled) });
  }

  function sendReloadLua() {
    wsSend({ type: 'reload_lua' });
  }

  function connectWs() {
    if (destroyed || !roomId || !token) return;
    closeWs();
    wsState = 'connecting';
    updateHud();

    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${proto}//${window.location.host}/ws/rooms/${encodeURIComponent(roomId)}`;
    try {
      ws = new WebSocket(wsUrl);
    } catch (err) {
      wsState = 'reconnecting';
      showToast(`无法建立 WebSocket: ${err.message}`, 'err');
      scheduleReconnect();
      return;
    }

    ws.onopen = () => {
      if (destroyed) return;
      wsState = 'open';
      reconnectDelay = 1000;
      wsSend({ type: 'hello', token, last_rev: localRev });
      updateHud();
    };

    ws.onmessage = (ev) => {
      if (destroyed) return;
      let msg = null;
      try { msg = JSON.parse(ev.data); } catch { return; }
      handleServerFrame(msg);
    };

    ws.onerror = () => {
      // onclose handles reconnect
    };

    ws.onclose = () => {
      cancelReceipts();
      if (destroyed || mode !== 'room') return;
      wsState = 'reconnecting';
      updateHud();
      scheduleReconnect();
    };
  }

  function scheduleReconnect() {
    if (destroyed || mode !== 'room') return;
    if (reconnectTimer) clearTimeout(reconnectTimer);
    reconnectTimer = setTimeout(() => {
      reconnectDelay = Math.min(8000, reconnectDelay * 1.8);
      connectWs();
    }, reconnectDelay);
  }

  function pushEvents(list) {
    if (!Array.isArray(list) || list.length === 0) return;
    for (const item of list) {
      const txt = typeof item === 'string' ? item : item?.message || item?.summary || JSON.stringify(item);
      if (txt) eventFeed.unshift({ day: currentClock?.day ?? currentView?.clock?.day ?? 0, text: txt });
    }
    if (eventFeed.length > 80) eventFeed.length = 80;
  }

  function syncAiStateFromView(view, clock) {
    if (clock && typeof clock === 'object') {
      if (role === 'lord' && typeof clock.lord_is_ai === 'boolean') {
        aiEnabled = clock.lord_is_ai;
        return;
      }
      if (role === 'corp' && typeof clock.corp_is_ai === 'boolean') {
        aiEnabled = clock.corp_is_ai;
        return;
      }
    }
    if (!view) return;
    if (role === 'lord') {
      const myPol = (Array.isArray(view.polities) ? view.polities.find((p) => p.is_player_lord) : null) || view.my_polity || view.polity;
      if (typeof myPol?.controller_kind === 'string') aiEnabled = myPol.controller_kind.startsWith('ai');
      else if (myPol?.controller?.kind) aiEnabled = myPol.controller.kind === 'ai';
    } else {
      const corp = view.corp || view.my_corp;
      if (typeof corp?.controller_kind === 'string') aiEnabled = corp.controller_kind.startsWith('ai');
      else if (corp?.controller?.kind) aiEnabled = corp.controller.kind === 'ai';
    }
  }

  function mergeClock(incoming, dayOpt, dateOpt) {
    if (incoming && typeof incoming === 'object') {
      const spd = num(incoming.effective_speed ?? incoming.speed, currentClock.effective_speed || 1);
      currentClock = {
        ...currentClock,
        ...incoming,
        effective_speed: spd,
        speed: spd,
        day: dayOpt ?? incoming.day ?? currentClock.day,
        date: dateOpt ?? incoming.date ?? currentClock.date,
      };
    } else if (dayOpt != null) {
      currentClock = { ...currentClock, day: dayOpt, date: dateOpt ?? currentClock.date };
    }
  }

  function handleServerFrame(msg) {
    if (!msg || typeof msg !== 'object') return;
    switch (msg.type) {
      case 'snapshot': {
        localRev = num(msg.rev, localRev);
        mergeClock(msg.clock, msg.day, msg.date);
        if (msg.view) {
          currentView = msg.view;
          if (msg.view.rules_cfg?.lua_revision) luaRevision = num(msg.view.rules_cfg.lua_revision, luaRevision);
          syncAiStateFromView(currentView, currentClock);
          const initLogs = currentView.recent_logs || currentView.logs;
          if (Array.isArray(initLogs) && eventFeed.length === 0) {
            pushEvents([...initLogs].slice(-25));
          }
        }
        if (Array.isArray(msg.events) && msg.events.length > 0) {
          pushEvents(msg.events);
          for (const evTxt of msg.events) {
            if (typeof evTxt === 'string' && evTxt.startsWith('【月度事件】')) {
              showToast(`📜 ${evTxt.slice(0, 72)}${evTxt.length > 72 ? '…' : ''}`, 'info', 5200);
            }
          }
        }
        renderRoomUpdates();
        break;
      }
      case 'patch': {
        const baseRev = num(msg.base_rev, localRev);
        if (localRev > 0 && baseRev !== localRev) {
          wsSend({ type: 'request_snapshot' });
          return;
        }
        localRev = num(msg.to_rev, localRev + 1);
        mergeClock(msg.clock, msg.day, msg.date);
        const sectionPatch = msg.sections && typeof msg.sections === 'object' ? msg.sections : null;
        const viewPatch = msg.view && typeof msg.view === 'object' ? msg.view : null;
        if (sectionPatch || viewPatch) {
          currentView = {
            ...(currentView || {}),
            ...(sectionPatch || {}),
            ...(viewPatch || {}),
            day: msg.day ?? currentView?.day,
            date: msg.date ?? currentView?.date,
          };
        } else if (currentView) {
          currentView = { ...currentView, day: msg.day ?? currentView.day, date: msg.date ?? currentView.date };
        }
        syncAiStateFromView(currentView, currentClock);
        pushEvents(msg.events);
        if (Array.isArray(msg.events)) {
          for (const evTxt of msg.events) {
            if (typeof evTxt === 'string' && evTxt.startsWith('【CLI同步】')) {
              showToast(`🤖 ${evTxt}`, 'info', 3400);
            }
          }
        }
        renderRoomUpdates();
        break;
      }
      case 'clock_state': {
        mergeClock(msg.clock, msg.day, msg.date);
        syncAiStateFromView(currentView, currentClock);
        updateHud();
        break;
      }
      case 'lua_reloaded': {
        luaRevision = num(msg.revision, luaRevision + 1);
        showToast(`🔥 Lua 规则与 AI 脚本热重载完成 (r${luaRevision})`, 'ok', 3000);
        updateHud();
        break;
      }
      case 'cmd_ack': {
        const rec = msg.receipt || msg;
        const done = receipts.get(rec.nonce);
        receipts.delete(rec.nonce);
        done?.(rec);
        if (rec.ok) {
          if (rec.message) showToast(`✓ ${rec.message}`, 'ok', 2800);
        } else {
          showToast(`✗ ${rec.message || '指令被规则拒绝'}`, 'err', 4500);
        }
        break;
      }
      case 'error': {
        showToast(`⚠ ${msg.message || '服务端错误'}`, 'err', 4800);
        break;
      }
      default:
        break;
    }
  }

  // ==================== ROOM SHELL & SHARED TOP HUD ====================
  function mountRoomShell() {
    document.documentElement.dataset.role = role;
    window.scrollTo({ top: 0, behavior: 'instant' });
    if (roleUi) {
      roleUi.destroy();
      roleUi = null;
    }

    bodyEl.innerHTML = `
      <header class="v2-hud" data-v2-hud></header>
      <div data-v2-gameover></div>
      <div data-v2-role-mount></div>
      <div data-v2-drawer-root></div>
    `;

    const roleMount = bodyEl.querySelector('[data-v2-role-mount]');
    const commonDeps = {
      sendCmd,
      sendCustomAction,
      getView: () => currentView,
      getRoomAuth: () => ({ roomId, token }),
      onOpenOtherRole: () => openOtherRoleTab(roomId, role),
      onOpenPlanetView: (planetId, opts) => planetView.open(currentView, planetId, opts),
      onOpenNobleRoll: (houseId) => nobleRoll.open(currentView, houseId),
    };
    roleUi = role === 'lord' ? createLordUi(roleMount, commonDeps) : createCorpV2Ui(roleMount, commonDeps);

    const hudEl = bodyEl.querySelector('[data-v2-hud]');
    hudEl.addEventListener('click', (ev) => {
      const btn = ev.target.closest('button');
      if (!btn) return;
      const opsMenu = btn.closest('details.v2-hud-ops-menu');
      if (opsMenu) opsMenu.removeAttribute('open');
      if (btn.dataset.hudAction === 'toggle-play') {
        const myWantPaused = role === 'lord'
          ? Boolean(currentClock?.lord_want_paused ?? currentClock?.paused)
          : Boolean(currentClock?.corp_want_paused ?? currentClock?.paused);
        const myWantSpeed = role === 'lord'
          ? num(currentClock?.lord_want_speed, currentClock?.speed || 1)
          : num(currentClock?.corp_want_speed, currentClock?.speed || 1);
        const nextPaused = currentClock?.paused ? !myWantPaused : true;
        sendClockVote(nextPaused, myWantSpeed || 1);
      } else if (btn.dataset.hudSpeed) {
        sendClockVote(false, Number(btn.dataset.hudSpeed));
      } else if (btn.dataset.hudStep) {
        sendStepDays(Number(btn.dataset.hudStep));
      } else if (btn.dataset.hudAction === 'toggle-ai') {
        aiEnabled = !aiEnabled;
        sendToggleAi(aiEnabled);
        updateHud();
      } else if (btn.dataset.hudAction === 'nobles') {
        nobleRoll.open(currentView);
      } else if (btn.dataset.hudAction === 'planet-view') {
        planetView.open(currentView);
      } else if (btn.dataset.hudAction === 'exchange') {
        openHall();
      } else if (btn.dataset.hudAction === 'demographics') {
        const polList = Array.isArray(currentView?.polities) ? currentView.polities : [];
        const myPol = polList.find((p) => p.is_player_lord) || currentView?.my_polity || currentView?.polity || {};
        const myPolId = myPol.id;
        const planets = (Array.isArray(currentView?.planets) ? currentView.planets : [])
          .filter((p) => p.owner_polity === myPolId && (p.stage === 'operational' || p.stage?.kind === 'operational'))
          .sort((a, b) => (b.id === myPol.capital_planet_id ? 1 : 0) - (a.id === myPol.capital_planet_id ? 1 : 0) || num(b.population) - num(a.population));
        const fmtRate = (ppm) => {
          const pct = (num(ppm, 0) * 12) / 10_000;
          return `${pct >= 0 ? '+' : ''}${pct.toFixed(2)}%/年`;
        };
        const fmtSignedPop = (persons) => {
          const n = num(persons, 0);
          if (n === 0) return '0';
          return `${n > 0 ? '+' : '-'}${fmtPop(Math.abs(n))}`;
        };
        let totPop = 0;
        let weightedAnnBp = 0;
        let totMat = 0;
        let totExits = 0;
        let totNet = 0;
        for (const pl of planets) {
          const pop = Math.max(0, num(pl.population, 0));
          const d = pl.economy?.demographics || {};
          totPop += pop;
          weightedAnnBp += pop * num(d.annualized_natural_bp, 0);
          totMat += num(d.last_maturing_persons, 0);
          totExits += num(d.last_exits_persons, 0);
          totNet += num(d.net_change_persons, 0);
        }
        const empAnnPct = totPop > 0 ? (weightedAnnBp / totPop) / 100 : 0;
        const dialog = document.createElement('dialog');
        dialog.style.cssText = 'width:min(820px,94vw);max-height:86vh;overflow:auto;background:#0c1524;color:#e6edf7;padding:20px 22px;border:1px solid #d4a84f;border-radius:14px;box-shadow:0 22px 72px rgba(0,0,0,0.78);line-height:1.5';
        dialog.innerHTML = `
          <form method="dialog" style="display:flex;flex-direction:column;gap:14px">
            <div style="display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid rgba(212,168,79,0.28);padding-bottom:10px">
              <div>
                <h3 style="margin:0;color:#f6dc9b;font-size:17px">👥 帝国可工作人口 · 参数拆解总览</h3>
                <div style="font-size:11.5px;color:#94a3b8;margin-top:2px">统计口径为可工作人口（剔除老弱病残，1 POP = 100万人）。月度变化 = 滞后届龄入池 − 工作周期退龄 − 饥荒/封锁减员 + 星际净移民。</div>
              </div>
              <button type="submit" value="cancel" class="v2-btn v2-btn-sm v2-btn-ghost">✕ 关闭</button>
            </div>
            <div style="display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:8px">
              <div class="v2-kpi-chip"><span>帝国可工作人口</span><strong style="color:#86efac">${fmtPop(num(myPol.total_population, 0) * 1_000_000)}</strong></div>
              <div class="v2-kpi-chip"><span>当期自然年化增速</span><strong style="color:${empAnnPct >= 0 ? '#86efac' : '#fca5a5'}">${empAnnPct >= 0 ? '+' : ''}${empAnnPct.toFixed(2)}%/年</strong></div>
              <div class="v2-kpi-chip"><span>上月届龄入池 / 退出</span><strong style="color:#fde68a">+${fmtPop(totMat)} / -${fmtPop(totExits)}</strong></div>
              <div class="v2-kpi-chip"><span>上月净变动</span><strong style="color:${totNet >= 0 ? '#86efac' : '#fca5a5'}">${fmtSignedPop(totNet)}</strong></div>
            </div>
            ${planets.length === 0 ? '<div class="v2-empty">暂无已投产运营星球。</div>' : planets.map((pl, idx) => {
              const d = pl.economy?.demographics || {};
              const popP = num(pl.population, 0) * 1_000_000;
              const capP = num(pl.economy?.housing_cap, 0);
              const annPct = num(d.annualized_natural_bp, 0) / 100;
              const careerYrs = (num(d.working_career_months, 480) / 12).toFixed(0);
              const isCap = pl.id === myPol.capital_planet_id;
              return `
                <details class="v2-fold" ${idx === 0 ? 'open' : ''}>
                  <summary style="cursor:pointer;display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap">
                    <span>${isCap ? '👑 ' : '🪐 '}<strong>${escapeHtml(pl.name || pl.id)}</strong> · 可工作人口 <b class="v2-mono">${fmtPop(popP)}</b> / 住房上限 <b class="v2-mono">${fmtPop(capP)}</b> (入住 ${(num(d.housing_occupancy_bp, 0) / 100).toFixed(1)}%)</span>
                    <span class="v2-mono" style="color:${annPct >= 0 ? '#86efac' : '#fca5a5'}">年化 ${annPct >= 0 ? '+' : ''}${annPct.toFixed(2)}%/年 · 上月 ${fmtSignedPop(d.net_change_persons)}</span>
                  </summary>
                  <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin-top:10px;font-size:12px">
                    <div style="padding:10px;border-radius:8px;background:rgba(15,23,42,0.58);border:1px solid rgba(134,239,172,0.22);display:flex;flex-direction:column;gap:5px">
                      <strong style="color:#86efac">📈 出生与适龄入池拆解</strong>
                      <div class="v2-between"><span>基础适龄入池</span><span class="v2-mono">${fmtRate(d.base_entry_ppm)}</span></div>
                      <div class="v2-between"><span>技能教育抚养成本（加权技能 ${(num(d.weighted_skill_bp, 0) / 100).toFixed(1)}%）</span><span class="v2-mono" style="color:#fca5a5">${fmtRate(-num(d.rearing_drag_ppm, 0))}</span></div>
                      <div class="v2-between"><span>住房空间与拥挤度（入住 ${(num(d.housing_occupancy_bp, 0) / 100).toFixed(1)}%）</span><span class="v2-mono" style="color:${num(d.housing_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtRate(d.housing_effect_ppm)}</span></div>
                      <div class="v2-between"><span>粮食供需影响</span><span class="v2-mono" style="color:${num(d.food_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtRate(d.food_effect_ppm)}</span></div>
                      <div class="v2-between"><span>民生幸福度影响</span><span class="v2-mono" style="color:${num(d.happiness_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtRate(d.happiness_effect_ppm)}</span></div>
                      <div class="v2-between"><span>城市消费税影响</span><span class="v2-mono" style="color:${num(d.city_tax_effect_ppm, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtRate(d.city_tax_effect_ppm)}</span></div>
                      <div class="v2-between"><span>战争疲惫压制（疲惫 ${(num(d.war_fatigue_bp, 0) / 100).toFixed(1)}%）</span><span class="v2-mono" style="color:#fca5a5">${fmtRate(-num(d.war_fatigue_drag_ppm, 0))}</span></div>
                      <div class="v2-between" style="border-top:1px dashed rgba(148,163,184,0.25);padding-top:4px;margin-top:2px"><span>当期新出生入池率</span><strong class="v2-mono v2-gold">${fmtRate(d.effective_birth_entry_ppm)}</strong></div>
                      <div class="v2-between"><span>届龄实际入池（滞后 ${num(d.lag_months, 24)} 月）</span><strong class="v2-mono" style="color:#86efac">${fmtRate(d.maturing_inflow_ppm)}（+${fmtPop(d.last_maturing_persons)}）</strong></div>
                    </div>
                    <div style="padding:10px;border-radius:8px;background:rgba(15,23,42,0.58);border:1px solid rgba(252,165,165,0.22);display:flex;flex-direction:column;gap:5px">
                      <strong style="color:#fca5a5">📉 退龄、减员与迁移拆解</strong>
                      <div class="v2-between"><span>工作周期自然退龄（工龄 ${careerYrs} 年 / ${num(d.working_career_months, 480)} 月）</span><span class="v2-mono" style="color:#fca5a5">${fmtRate(-num(d.retirement_outflow_ppm, 0))}</span></div>
                      <div class="v2-between"><span>饥荒 / 封锁超额减员</span><span class="v2-mono" style="color:${num(d.excess_mortality_ppm, 0) > 0 ? '#fca5a5' : '#94a3b8'}">${fmtRate(-num(d.excess_mortality_ppm, 0))}</span></div>
                      <div class="v2-between" style="border-top:1px dashed rgba(148,163,184,0.25);padding-top:4px;margin-top:2px"><span>上月合计退龄与减员</span><strong class="v2-mono" style="color:#fca5a5">-${fmtPop(d.last_exits_persons)}</strong></div>
                      <div class="v2-between"><span>当期自然年化净增速</span><strong class="v2-mono" style="color:${annPct >= 0 ? '#86efac' : '#fca5a5'}">${annPct >= 0 ? '+' : ''}${annPct.toFixed(2)}%/年</strong></div>
                      <div class="v2-between"><span>上月星际净移民</span><strong class="v2-mono" style="color:#7dd3fc">${fmtSignedPop(d.last_migration_persons)}</strong></div>
                      <div class="v2-between" style="border-top:1px solid rgba(212,168,79,0.25);padding-top:5px;margin-top:auto"><span>上月可工作人口净变动</span><strong class="v2-mono" style="color:${num(d.net_change_persons, 0) >= 0 ? '#86efac' : '#fca5a5'}">${fmtSignedPop(d.net_change_persons)}</strong></div>
                    </div>
                  </div>
                </details>
              `;
            }).join('')}
          </form>
        `;
        dialog.onclose = () => dialog.remove();
        document.body.appendChild(dialog);
        dialog.showModal();
      } else if (btn.dataset.hudAction === 'bank') {
        const b = currentView?.fiscal?.bank;
        if (!b) return showToast('当前存档暂未开启国家银行', 'info');
        const accent = role === 'lord' ? '#d4a84f' : '#38bdf8';
        const titleCol = role === 'lord' ? '#f6dc9b' : '#7dd3fc';
        const aprPct = (num(b.annual_bp, 0) / 100).toFixed(2);
        const dialog = document.createElement('dialog');
        dialog.style.cssText = `width:min(540px,92vw);background:#0c1524;color:#e6edf7;padding:20px 22px;border:1px solid ${accent};border-radius:14px;box-shadow:0 22px 72px rgba(0,0,0,0.78);line-height:1.55`;
        dialog.innerHTML = `
          <form method="dialog" style="display:flex;flex-direction:column;gap:14px">
            <div style="display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid rgba(148,163,184,0.2);padding-bottom:10px">
              <div>
                <h3 style="margin:0;color:${titleCol};font-size:17px">🏦 星区国家银行</h3>
                <div style="font-size:11.5px;color:#94a3b8;margin-top:2px">短期融资周转与国库/企业闲置现金存贷窗口</div>
              </div>
              <button type="submit" value="cancel" formnovalidate class="v2-btn v2-btn-sm v2-btn-ghost">✕ 关闭</button>
            </div>
            <div style="display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px">
              <div class="v2-kpi-chip"><span>可借额度</span><strong style="color:#86efac">${escapeHtml(b.available)} Cr</strong></div>
              <div class="v2-kpi-chip"><span>新贷年利率</span><strong style="color:#fde68a">${aprPct}%</strong></div>
              <div class="v2-kpi-chip"><span>当前存款</span><strong style="color:#7dd3fc">${escapeHtml(b.deposit)} Cr</strong></div>
              <div class="v2-kpi-chip"><span>未还本金</span><strong>${escapeHtml(b.principal)} Cr</strong></div>
              <div class="v2-kpi-chip"><span>今日结清</span><strong>${escapeHtml(b.payoff)} Cr</strong></div>
              <div class="v2-kpi-chip"><span>逾期 / 到期日</span><strong style="color:${num(b.overdue, 0) > 0 ? '#fca5a5' : '#cbd5e1'}">${escapeHtml(b.overdue)} · ${escapeHtml(b.due_day ?? '无')}</strong></div>
            </div>
            <div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:10px;align-items:end">
              <label class="v2-field"><span>办理业务</span>
                <select name="actionType" class="v2-select">
                  <option value="borrow">申请借款</option>
                  <option value="repay">全部还清</option>
                  <option value="deposit">存入生息</option>
                  <option value="withdraw">提取存款</option>
                </select>
              </label>
              <label class="v2-field"><span>金额 (Cr)</span>
                <input name="amount" class="v2-input v2-mono" type="number" min="0" step="10" value="500">
              </label>
              <label class="v2-field"><span>借款期限 (天)</span>
                <input name="days" class="v2-input v2-mono" type="number" min="1" max="1080" value="180">
              </label>
            </div>
            <div style="display:flex;justify-content:flex-end;gap:8px;padding-top:6px;border-top:1px solid rgba(148,163,184,0.16)">
              <button type="submit" value="cancel" formnovalidate class="v2-btn v2-btn-ghost">取消</button>
              <button type="submit" value="ok" class="v2-btn v2-btn-primary">确认办理</button>
            </div>
          </form>
        `;
        dialog.onclose = () => {
          const f = dialog.querySelector('form').elements;
          if (dialog.returnValue === 'ok') sendCmd({type:'bank_action',action:f.actionType.value,amount:Number(f.amount.value),days:Number(f.days.value)});
          dialog.remove();
        };
        document.body.appendChild(dialog);
        dialog.showModal();
      } else if (btn.dataset.hudAction === 'reload-lua') {
        sendReloadLua();
        showToast('已请求热重载规则与 AI 脚本...', 'info', 2200);
      } else if (btn.dataset.hudAction === 'rollback') {
        postApi('room.rollback', { room_id: roomId, token })
          .then((res) => showToast(res?.message || '已回滚至最近已验证月度快照', 'ok', 3200))
          .catch((err) => showToast(`回滚失败：${err?.message || err}`, 'err', 4200));
      } else if (btn.dataset.hudAction === 'open-other') {
        openOtherRoleTab(roomId, role);
      } else if (btn.dataset.hudAction === 'copy-invite') {
        const other = role === 'lord' ? 'corp' : 'lord';
        const link = buildShareUrl(roomId, other);
        navigator.clipboard?.writeText(link).catch(() => {});
        showToast(`已复制「${other === 'lord' ? '太空领主' : '国家垄断公司'}」邀请链接（房间号 ${roomId}）`, 'ok', 4200);
      } else if (btn.dataset.hudAction === 'toggle-chronicle') {
        chronicleOpen = !chronicleOpen;
        renderChronicleDrawer();
      } else if (btn.dataset.hudAction === 'toggle-lord-tutorial') {
        const curActive = Boolean(currentView?.lord_tutorial?.active);
        sendCmd({
          type: 'update_lord_tutorial',
          active: !curActive,
          skipped: curActive,
          mark_court_visited: false,
          claim_reward: false,
        });
      } else if (btn.dataset.hudAction === 'toggle-corp-tutorial') {
        const curActive = Boolean(currentView?.corp?.tutorial?.active);
        sendCmd({
          type: 'update_corp_tutorial',
          active: !curActive,
          skipped: curActive,
        });
      } else if (btn.dataset.hudAction === 'back-lobby') {
        openLobby();
      }
    });

    updateHud();
  }

  let hallDialog = null;
  let pendingQuote = null;
  function drawHall() {
    if (!hallDialog) return;
    const h = currentView?.fiscal?.exchange;
    if (!h) { hallDialog.close(); return; }
    const active = h.choices.find(c=>c.quote===pendingQuote);
    const stale = pendingQuote && !active;
    if (stale) pendingQuote = null;
    const esc = escapeHtml;
    const rows = h.firms.map(([name,assets,profit,div,value]) =>
      `<tr><td>${esc(name)}</td><td>${assets}</td><td>${profit}</td><td>${div}</td><td>${value}</td></tr>`).join('');
    const cards = h.choices.map(x=>`<article style="border:1px solid #47607c;border-radius:12px;background:#12253b;padding:16px;flex:1 1 215px">
      <strong style="color:#f4d395">${esc(x.title)}</strong>
      <div style="font-size:20px;margin:12px 0;color:#8bdfd5">${x.action==='assign'?'国库到账 '+x.treasury:x.action==='sell'?'个人到账 '+x.personal:'公司到账 '+x.company}</div>
      <div>${x.action==='assign'?'每月预计让渡 '+x.forgone:'成交后持股 '+esc(x.retained)}</div>
      <p style="min-height:3em;color:#b8cbdf">${esc(x.explanation)}</p>
      ${x.shares ? `<p>${x.shares} 股 · 按上月分红估算，个人少收 ${x.forgone}</p>`:''}
      <button type="button" class="v2-btn" data-offer="${esc(x.action)}" data-quote="${esc(x.quote)}">${active?.quote===x.quote?'已选择':'选择方案'}</button>
      </article>`).join('');
    morphHtml(hallDialog,`<header style="display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid rgba(148,163,184,0.2);padding-bottom:10px;margin-bottom:12px"><div><h2 style="margin:0;font-size:18px;color:${role==='lord'?'#f6dc9b':'#7dd3fc'}">🏛 星区证券大厅</h2><div style="font-size:11.5px;color:#94a3b8;margin-top:2px">股权融资、特许税收权转让、贵族家产与国内企业行情一览</div></div><button class="v2-btn v2-btn-sm v2-btn-ghost" data-close-hall>✕ 关闭</button></header>
    <div style="margin-bottom:14px;padding:10px 12px;border-radius:10px;background:rgba(255,255,255,0.035);border:1px solid rgba(148,163,184,0.18)" data-positions>创始人持股 <b style="color:#fde68a">${esc(h.control)}</b> · 总股本 <b>${h.total} 股</b> ${h.owner_cash==null?'':' · 个人现金 <b style="color:#86efac">'+h.owner_cash+' Cr</b>'}</div>
    ${h.right?`<p>首都税收权 · 剩余 ${h.right.left} 个月 · 已支付 ${h.right.paid}</p>`:''}
    <section style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:14px">${cards||`<div class="v2-muted" style="font-size:12.5px">${esc(h.reason || '当前暂无可交易证券方案，待首月财税结算后自动开放。')}</div>`}</section>
    ${active?`<div style="padding:14px 0;color:#f4d395">确认「${esc(active.title)}」？成交后资金立即划转。 <button class="v2-btn" data-confirm-offer="${esc(active.quote)}">确认成交</button></div>`:stale?'<p>报价已更新，请重新选择。</p>':''}
    ${h.yard?`<p>${esc(h.yard[0])} · 现金及设备 ${h.yard[1]} · 负债 ${h.yard[2]} · 近十二月估算收益 ${h.yard[3]} · 上月股息 ${h.yard[4]}</p>`:''}
    <details class="v2-fold" data-fold-key="owners"><summary>股东名册 (${(h.positions||[]).length})</summary>${h.positions.map(([name,n])=>`<p>${esc(name)}　${n} 股</p>`).join('')}</details>
    <details class="v2-fold" data-fold-key="rents"><summary>地方地租与上缴明细 (${(h.districts||[]).length})</summary><div style="overflow:auto"><table style="width:100%;text-align:right"><thead><tr><th>星球</th><th>贵族</th><th>地价估算</th><th>城市租金</th><th>农租</th><th>地租上缴</th><th>人口税上缴</th></tr></thead><tbody>${(h.districts||[]).map(([planet,owner,value,urban,farm,tax,poll])=>`<tr><td>${esc(planet)}</td><td>${esc(owner)}</td><td>${value}</td><td>${urban}</td><td>${farm}</td><td>${tax}</td><td>${poll}</td></tr>`).join('')}</tbody></table></div></details>
    <details class="v2-fold" data-fold-key="families"><summary>贵族家产与投资 (${(h.families||[]).length})</summary>${(h.families||[]).map(([name,home,cash,n])=>`<p>${esc(name)} · ${esc(home)} · ${cash==null?'':'家产现金 '+cash+' · '}${n} 股</p>`).join('')}</details>
    <details class="v2-fold" data-fold-key="firms"><summary>国内企业行情 (${(h.firms||[]).length})</summary><div style="overflow:auto"><table style="width:100%;text-align:right"><thead><tr><th>企业</th><th>现金及设备</th><th>上月利润</th><th>分红</th><th>估值</th></tr></thead><tbody>${rows}</tbody></table></div></details>`);
  }
  function openHall() {
    if (hallDialog) return;
    const d = document.createElement('dialog');
    hallDialog = d;
    d.dataset.exchangeHall = '';
    d.style.cssText='width:min(810px,91vw);max-height:85vh;overflow:auto;background:#0b182a;color:#e0ecf7;padding:22px;border:1px solid #527092;border-radius:16px;box-shadow:0 20px 90px #000b;line-height:1.6';
    d.onclose=()=>{d.remove();hallDialog=null;pendingQuote=null;};
    d.onclick=e=>{
      const b=e.target.closest('button');
      if(!b)return;
      if(b.hasAttribute('data-close-hall')) return d.close();
      if(b.dataset.confirmOffer && b.dataset.confirmOffer===pendingQuote){
        sendCmd({type:'accept_offer',quote:pendingQuote});
        pendingQuote=null;
      }else pendingQuote=b.dataset.quote||null;
      drawHall();
    };
    document.body.appendChild(d);d.showModal();drawHall();
  }

  function updateHud() {
    nobleRoll.update(currentView);
    planetView.update(currentView);
    drawHall();
    const hudEl = bodyEl.querySelector('[data-v2-hud]');
    if (!hudEl || mode !== 'room') return;

    const v = currentView || {};
    const dayVal = num(currentClock?.day ?? v?.day ?? v?.clock?.day, 0);
    const dateInfo = formatSimDate({ day: dayVal, start_year: v?.clock?.start_year ?? 2200 });
    const dateText = currentClock?.date || v?.date || dateInfo.text;
    const paused = Boolean(currentClock?.paused ?? true);
    const speed = num(currentClock?.effective_speed ?? currentClock?.speed, 1);
    const luaRev = num(v?.rules_cfg?.lua_revision, luaRevision);

    let title = role === 'lord' ? '太空领主 · 皇家御前' : '国家垄断公司 · 工业总部';
    let kpisHtml = '';

    if (role === 'lord') {
      const polList = Array.isArray(v.polities) ? v.polities : [];
      const myPol = polList.find((p) => p.is_player_lord) || v.my_polity || v.polity || {};
      if (myPol.name) title = myPol.name;
      const treasury = v.fiscal?.treasury ?? myPol.treasury ?? v.treasury ?? v.my_treasury ?? 0;
      const mySysCount = myPol.owned_system_count ?? (Array.isArray(v.galaxy?.systems) ? v.galaxy.systems.filter((s) => s.owner_polity === myPol.id).length : 0);
      const myFleetsCount = Array.isArray(v.military?.fleets)
        ? v.military.fleets.filter((f) => !myPol.id || f.owner_polity === myPol.id).length
        : (myPol.fleets ? Object.keys(myPol.fleets).length : 0);
      const myWarshipCount = num(myPol.warship_count, 0);
      const myPopPersons = num(myPol.total_population, 0) * 1_000_000;
      const myOpPlanets = (Array.isArray(v.planets) ? v.planets : []).filter(
        (p) => p.owner_polity === myPol.id && (p.stage === 'operational' || p.stage?.kind === 'operational'),
      );
      let empPopW = 0;
      let empAnnWeighted = 0;
      for (const pl of myOpPlanets) {
        const pw = Math.max(0, num(pl.population, 0));
        empPopW += pw;
        empAnnWeighted += pw * num(pl.economy?.demographics?.annualized_natural_bp, 0);
      }
      const empAnnPct = empPopW > 0 ? (empAnnWeighted / empPopW) / 100 : null;
      const empAnnText = empAnnPct == null ? '' : ` ${empAnnPct >= 0 ? '+' : ''}${empAnnPct.toFixed(2)}%`;
      const myMilitaryPersons = myPol.total_military_persons != null
        ? num(myPol.total_military_persons, 0)
        : (Array.isArray(v.military?.pop_pools)
            ? v.military.pop_pools.reduce((s, p) => s + num(p.naval_reserve_persons) + num(p.assigned_ship_persons) + num(p.training_persons), 0)
            : 0);
      const monthlyRev = num(v.fiscal?.last_monthly_tax_revenue ?? myPol.last_monthly_tax_revenue) + num(v.fiscal?.last_monthly_tariff_revenue ?? myPol.last_monthly_tariff_revenue);
      const domUsed = num(myPol.direct_domain_used, 1);
      const domLimit = num(myPol.direct_domain_limit, 1);
      const overDom = num(myPol.over_domain, 0);
      kpisHtml = `
        <div class="v2-kpi-chip"><span>皇家国库</span><strong class="v2-gold">${fmt(treasury, 1)}</strong></div>
        <div class="v2-kpi-chip" title="帝国每月净税入（含城市消费税、企业税、封臣贡赋与关税）"><span>月税收</span><strong class="v2-good">+${fmt(monthlyRev, 1)}</strong></div>
        <button type="button" class="v2-kpi-chip" data-hud-action="demographics" style="cursor:pointer;text-align:left;background:inherit" title="帝国可工作人口（不含老弱病残，实控 ${mySysCount} 星系，1 POP = 100万人）· 点击展开每项增速参数拆解"><span>可工作人口 ▾</span><strong style="color:#86efac">${fmtPop(myPopPersons)}<small style="font-size:10px;margin-left:3px;color:${(empAnnPct ?? 0) >= 0 ? '#86efac' : '#fca5a5'}">${empAnnText}</small></strong></button>
        <div class="v2-kpi-chip" title="现役舰员 + 预备役 + 在训兵员总计（最小单位 1k）"><span>军队兵员</span><strong style="color:#fca5a5">${fmtPop(myMilitaryPersons)}</strong></div>
        <div class="v2-kpi-chip" title="皇家舰船总数与编队数量"><span>舰船 / 舰队</span><strong class="v2-cyan">${myWarshipCount} 舰 · ${myFleetsCount} 支</strong></div>
        <div class="v2-kpi-chip" title="直辖超出上限将导致非首都星球税效暴跌与行政费飙升，请分封贵族或委派总督"><span>直辖领地</span><strong class="${overDom > 0 ? 'v2-danger' : 'v2-good'}">${overDom > 0 ? '⚠ ' : ''}${domUsed}/${domLimit}</strong></div>
      `;
    } else {
      const corp = v.corp || v.my_corp || {};
      if (corp.name) title = corp.name;
      const cash = corp.cash ?? v.cash ?? v.corp_cash ?? v.my_cash ?? 0;
      const bays = num(corp.shipyard_bays, 2);
      const jobs = Array.isArray(corp.shipyard_jobs) ? corp.shipyard_jobs.length : 0;
      const tendersArr = Array.isArray(v.contracts?.tenders)
        ? v.contracts.tenders
        : (v.contracts?.tenders ? Object.values(v.contracts.tenders) : []);
      const procsArr = Array.isArray(v.contracts?.procurements)
        ? v.contracts.procurements
        : (v.contracts?.procurements ? Object.values(v.contracts.procurements) : []);
      const openRfqs = tendersArr.filter((t) => t.status === 'open' || t.status === 'corp_quoted').length;
      const activeAwards = procsArr.filter((p) => p.seller_is_player_corp && p.status === 'active').length;
      const divPay = num(corp.dividend_payable, 0);
      const patents = num(corp.patent_count, 0);
      kpisHtml = `
        <div class="v2-kpi-chip"><span>公司现金</span><strong class="v2-cyan">${fmt(cash, 1)}</strong></div>
        <div class="v2-kpi-chip"><span>船坞泊位</span><strong>${jobs} / ${bays}</strong></div>
        <div class="v2-kpi-chip"><span>活跃军购单</span><strong class="v2-warn">${openRfqs + activeAwards} 项</strong></div>
        <div class="v2-kpi-chip"><span>授权专利</span><strong class="v2-good">${patents} 项</strong></div>
        <div class="v2-kpi-chip"><span>应付分红</span><strong class="${divPay > 0 ? 'v2-danger' : 'v2-good'}">${fmt(divPay, 1)}</strong></div>
      `;
    }

    const wsDotCls = wsState === 'open' ? 'is-open' : wsState === 'reconnecting' || wsState === 'connecting' ? 'is-warn' : 'is-err';
    const otherLabel = role === 'lord' ? '🏭 切公司' : '👑 切领主';
    const tutActive = role === 'lord' ? Boolean(currentView?.lord_tutorial?.active) : Boolean(currentView?.corp?.tutorial?.active);
    const partnerName = role === 'lord' ? '公司' : '领主';
    const partnerConnected = role === 'lord' ? Boolean(currentClock?.corp_connected) : Boolean(currentClock?.lord_connected);
    const partnerIsAi = role === 'lord' ? Boolean(currentClock?.corp_is_ai) : Boolean(currentClock?.lord_is_ai);
    const lordWantPaused = Boolean(currentClock?.lord_want_paused ?? paused);
    const corpWantPaused = Boolean(currentClock?.corp_want_paused ?? paused);
    const myWantPaused = role === 'lord' ? lordWantPaused : corpWantPaused;
    const partnerWantPaused = role === 'lord' ? corpWantPaused : lordWantPaused;
    const twoHumanMode = partnerConnected && !partnerIsAi && !aiEnabled;

    let playBtnLabel = paused ? '▶ 继续' : '⏸ 暂停';
    let playBtnCls = paused ? 'v2-btn-primary' : '';
    let playBtnTitle = '空格键 暂停/继续';
    if (paused && twoHumanMode) {
      if (!myWantPaused && partnerWantPaused) {
        playBtnLabel = `⏳ 等${partnerName}就绪`;
        playBtnCls = 'v2-btn-amber';
        playBtnTitle = `你已就绪，等待${partnerName}点击继续（再点取消就绪）`;
      } else if (myWantPaused && !partnerWantPaused) {
        playBtnLabel = `⚡ ${partnerName}请求继续`;
        playBtnCls = 'v2-btn-good';
        playBtnTitle = `${partnerName}已点击继续，点击立即恢复时钟`;
      }
    }

    const lordWantSpeed = num(currentClock?.lord_want_speed, speed);
    const corpWantSpeed = num(currentClock?.corp_want_speed, speed);
    const myWantSpeed = role === 'lord' ? lordWantSpeed : corpWantSpeed;
    const partnerWantSpeed = role === 'lord' ? corpWantSpeed : lordWantSpeed;
    const speedLabels = { 1: '1×', 2: '2×', 3: '5×', 4: '20×', 5: '100×' };
    const speedMismatchBanner = twoHumanMode && lordWantSpeed !== corpWantSpeed
      ? (partnerWantSpeed > myWantSpeed
          ? `<span class="v2-pill v2-pill-cyan" style="padding:1px 6px;font-size:10px" title="双方取最低倍速生效，点击对应倍速可同步提速">⚡ ${partnerName}请求 ${speedLabels[partnerWantSpeed] || `${partnerWantSpeed}×`}</span>`
          : `<span class="v2-pill v2-pill-warn" style="padding:1px 6px;font-size:10px" title="你已选 ${speedLabels[myWantSpeed]}，当前按双方最低倍速 ${speedLabels[speed]} 运行">⏳ 等${partnerName}升至 ${speedLabels[myWantSpeed] || `${myWantSpeed}×`}</span>`)
      : '';

    const clockVotesHtml = twoHumanMode ? `
      <div class="v2-clock-votes" title="双人协作时钟就绪态与倍速投票（生效倍速取双方较低值）">
        <span class="v2-vote-pip ${!lordWantPaused ? 'is-ready' : 'is-paused'}">👑${!lordWantPaused ? (speedLabels[lordWantSpeed] || '✓') : '⏸'}</span>
        <span class="v2-vote-pip ${!corpWantPaused ? 'is-ready' : 'is-paused'}">🏭${!corpWantPaused ? (speedLabels[corpWantSpeed] || '✓') : '⏸'}</span>
      </div>
      ${speedMismatchBanner}
    ` : '';

    const partnerBadge = partnerConnected
      ? `<span class="v2-pill v2-pill-good" style="padding:1px 6px;font-size:10px" data-partner-status="online">● ${partnerName}已在线</span>`
      : partnerIsAi
        ? `<span class="v2-pill v2-pill-warn" style="padding:1px 6px;font-size:10px" data-partner-status="ai">🤖 ${partnerName}AI托管</span>`
        : `<span class="v2-pill" style="padding:1px 6px;font-size:10px" data-partner-status="waiting">○ 等待${partnerName}加入</span>`;

    morphHtml(hudEl, `
      <div class="v2-hud-identity" title="当前房间号：${escapeHtml(roomId)}">
        <div class="v2-emblem-badge">${role === 'lord' ? imperialEmblemSvg(24) : corpEmblemSvg(24)}</div>
        <div class="v2-hud-title-col">
          <strong class="v2-hud-name">${escapeHtml(title)}</strong>
          <div class="v2-hud-sub">
            <span class="v2-ws-dot ${wsDotCls}" title="实时连接状态: ${wsState}"></span>
            <span>${role === 'lord' ? '👑 领主' : '🏭 巨企'}</span>
            ${partnerBadge}
          </div>
        </div>
      </div>

      <div class="v2-hud-kpis">${kpisHtml}</div>

      <div class="v2-hud-controls">
        <div class="v2-clock-cluster">
          <div class="v2-clock-date-box">
            <span class="v2-clock-date">${escapeHtml(dateText)}</span>
            <div class="v2-clock-track"><div class="v2-clock-fill" style="width:${(dateInfo.dayOfMonth / 30) * 100}%"></div></div>
          </div>
          <button type="button" class="v2-btn v2-btn-sm ${playBtnCls}" data-hud-action="toggle-play" title="${escapeHtml(playBtnTitle)}">${playBtnLabel}</button>
          ${clockVotesHtml}
          <div class="v2-seg" title="${twoHumanMode ? `生效倍速 ${speedLabels[speed]}（你选 ${speedLabels[myWantSpeed]} / ${partnerName}选 ${speedLabels[partnerWantSpeed]}）` : `当前倍速 ${speedLabels[speed]}`}">
            ${[[1, '1×'], [2, '2×'], [3, '5×'], [4, '20×'], [5, '100×']].map(([sp, lbl]) => {
              const isEff = speed === sp;
              const isMyVote = twoHumanMode && myWantSpeed === sp && myWantSpeed !== speed;
              return `<button type="button" class="${isEff ? 'is-active' : ''}${isMyVote ? ' v2-btn-cyan' : ''}" data-hud-speed="${sp}" title="切换至 ${lbl} 倍速${isMyVote ? '（你已投票，等待对方同步）' : ''}">${lbl}${isMyVote ? '·我' : ''}</button>`;
            }).join('')}
          </div>
          <button type="button" class="v2-btn v2-btn-sm" data-hud-step="1" ${!paused ? 'disabled' : ''} title="${paused ? '单步推进 1 日' : '请先暂停后再使用单步推进'}">+1日</button>
          <button type="button" class="v2-btn v2-btn-sm" data-hud-step="30" ${!paused ? 'disabled' : ''} title="${paused ? '单步推进 1 月 (30日)' : '请先暂停后再使用单步推进'}">+1月</button>
        </div>

        <button type="button" class="v2-btn v2-btn-sm ${tutActive ? 'v2-btn-amber' : ''}" data-hud-action="${role === 'lord' ? 'toggle-lord-tutorial' : 'toggle-corp-tutorial'}" title="开启或隐藏新手引导">📖 教学</button>

        <details class="v2-hud-ops-menu" data-fold-key="hud-affairs-menu">
          <summary class="v2-btn v2-btn-sm" title="打开星球视图、家族名册、证券大厅与国家银行">${role === 'lord' ? '🏛 总署' : '🏦 金融'} ▾</summary>
          <div class="v2-hud-ops-popover">
            ${role === 'lord' ? `
              <button type="button" class="v2-btn v2-btn-sm" data-hud-action="planet-view">🌍 3D 星球视图</button>
              <button type="button" class="v2-btn v2-btn-sm" data-hud-action="nobles">👑 帝国贵族名册</button>
            ` : ''}
            <button type="button" class="v2-btn v2-btn-sm" data-hud-action="exchange">🏛 星区证券大厅</button>
            <button type="button" class="v2-btn v2-btn-sm" data-hud-action="bank">🏦 星区国家银行</button>
          </div>
        </details>

        <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-hud-action="open-other" title="在新标签页同局操控另一阵营">${otherLabel}</button>
        <button type="button" class="v2-btn v2-btn-sm" data-hud-action="toggle-chronicle" title="星区实时编年与事件流">📜 ${eventFeed.length}</button>

        <details class="v2-hud-ops-menu" data-fold-key="hud-ops-menu">
          <summary class="v2-btn v2-btn-sm ${aiEnabled ? 'v2-btn-amber' : ''}" title="AI托管、联机邀请、房间号、热重载与返回大厅">⚙ 菜单${aiEnabled ? '·AI' : ''} ▾</summary>
          <div class="v2-hud-ops-popover">
            <div class="v2-muted v2-mono" style="font-size:10.5px;padding:3px 6px;border-bottom:1px solid rgba(148,163,184,0.18)">房间号：${escapeHtml(roomId)}</div>
            <button type="button" class="v2-btn v2-btn-sm ${aiEnabled ? 'v2-btn-amber' : ''}" data-hud-action="toggle-ai" title="切换当前席位由 AI 自动托管">${aiEnabled ? '🤖 AI托管中 (点击接管)' : '🤖 开启本席 AI 托管'}</button>
            <button type="button" class="v2-btn v2-btn-sm" data-hud-action="copy-invite" title="复制邀请链接发给${partnerName}直接加入">🔗 复制${partnerName}邀请链接</button>
            <button type="button" class="v2-btn v2-btn-sm" data-hud-action="reload-lua" title="热重载规则与 AI 脚本">🔥 规则热重载 (r${luaRev})</button>
            <button type="button" class="v2-btn v2-btn-sm" data-hud-action="rollback" title="回滚当前房间至最近已验证月度快照">⏪ 回滚月度快照</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-hud-action="back-lobby" style="border-top:1px solid rgba(148,163,184,0.18);margin-top:2px;padding-top:6px">🏠 返回联机大厅</button>
          </div>
        </details>
      </div>
    `);
  }

  function renderGameOverBanner() {
    const slot = bodyEl.querySelector('[data-v2-gameover]');
    if (!slot) return;
    const reason = currentView?.game_over_reason || currentClock?.frozen_fault;
    if (!reason) {
      slot.innerHTML = '';
      return;
    }
    const isFault = Boolean(currentClock?.frozen_fault && !currentView?.game_over_reason);
    slot.innerHTML = `
      <div style="padding:12px 20px 0">
        <div class="v2-game-over-banner">
          <div>
            <strong>${isFault ? '⚠ 守恒自保冻结 · 房间已安全回滚上月快照' : '🚨 共同败局触发 · 帝国与特许公司命运终结'}</strong>
            <p style="margin:3px 0 0;font-size:12.5px">${escapeHtml(reason)}</p>
          </div>
          <button type="button" class="v2-btn v2-btn-sm" data-go-lobby>返回双人大厅</button>
        </div>
      </div>
    `;
    slot.querySelector('[data-go-lobby]')?.addEventListener('click', () => openLobby());
  }

  function renderChronicleDrawer() {
    const root = bodyEl.querySelector('[data-v2-drawer-root]');
    if (!root) return;
    if (!chronicleOpen) {
      root.innerHTML = '';
      return;
    }
    const fallbackLogs = currentView?.recent_logs || currentView?.logs || [];
    const logs = (eventFeed.length ? eventFeed : fallbackLogs.slice(-30).reverse().map((t) => ({ day: currentClock?.day ?? 0, text: t })))
      .filter((e) => String(e?.text || '').trim().length > 0);
    root.innerHTML = `
      <div class="v2-drawer-backdrop" data-close-drawer></div>
      <aside class="v2-drawer">
        <div class="v2-drawer-head">
          <strong class="${role === 'lord' ? 'v2-serif v2-gold' : 'v2-mono v2-cyan'}">📜 星区实时编年与事件流</strong>
          <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-close-drawer>✕ 关闭</button>
        </div>
        <div class="v2-drawer-body">
          ${logs.length === 0 ? '<div class="v2-empty">尚未记录星区事件。</div>' : logs.map((e) => {
            const rawTxt = playerMessage(e.text || '');
            const hasStamp = /^\d{4}\.\d{2}\.\d{2}\s*·/.test(rawTxt);
            return `
            <div class="v2-log-item">
              ${hasStamp ? '' : `<div class="v2-mono v2-muted" style="font-size:10.5px">第 ${num(e.day)} 日</div>`}
              <div>${escapeHtml(rawTxt)}</div>
            </div>
          `;
          }).join('')}
        </div>
      </aside>
    `;
    root.querySelectorAll('[data-close-drawer]').forEach((el) =>
      el.addEventListener('click', () => {
        chronicleOpen = false;
        renderChronicleDrawer();
      }),
    );
  }

  function renderRoomUpdates() {
    updateHud();
    renderGameOverBanner();
    roleUi?.render(currentView, currentClock);
    if (chronicleOpen) renderChronicleDrawer();
  }

  // ==================== ROOM JOIN FLOW ====================
  async function joinRoom(targetRoomId, targetRole, providedToken = null) {
    planetView.close();
    const cleanRole = targetRole === 'corp' ? 'corp' : 'lord';
    let tok = providedToken || null;
    if (!tok) {
      const cachedTok = loadToken(targetRoomId, cleanRole);
      const res = await postApi('room.join', {
        room_id: targetRoomId,
        role: cleanRole,
        token: cachedTok || undefined,
      });
      tok = res.token;
    }
    saveToken(targetRoomId, cleanRole, tok);

    stopLobbyPoll();
    mode = 'room';
    roomId = targetRoomId;
    role = cleanRole;
    token = tok;
    localRev = 0;
    currentView = null;
    currentClock = { paused: true, speed: 1, day: 0 };
    eventFeed = [];
    chronicleOpen = false;

    setUrlParams(roomId, role);
    mountRoomShell();
    connectWs();
  }

  // ==================== V2 TWO-PLAYER LOBBY ====================
  function stopLobbyPoll() {
    if (lobbyPollTimer) {
      clearInterval(lobbyPollTimer);
      lobbyPollTimer = 0;
    }
  }

  function startLobbyPoll() {
    stopLobbyPoll();
    lobbyPollTimer = setInterval(() => {
      if (destroyed || mode !== 'lobby') {
        stopLobbyPoll();
        return;
      }
      refreshRooms(true);
    }, 4000);
  }

  function renderRoomCardsHtml() {
    if (roomsList.length === 0) {
      return '<div class="v2-empty">当前尚无活跃 V2 房间。玩家 1 在左侧创建新局后，玩家 2 将自动在此看到房间并一键加入。</div>';
    }
    return roomsList.map((r) => {
      const lordOnline = Boolean(r.lord_connected);
      const corpOnline = Boolean(r.corp_connected);
      const lordStatus = lordOnline
        ? '<span class="v2-pill v2-pill-good">👑 领主: 在线</span>'
        : r.lord_is_ai
          ? '<span class="v2-pill v2-pill-warn">👑 领主: AI</span>'
          : '<span class="v2-pill">👑 领主: 空位</span>';
      const corpStatus = corpOnline
        ? '<span class="v2-pill v2-pill-good">🏭 公司: 在线</span>'
        : r.corp_is_ai
          ? '<span class="v2-pill v2-pill-warn">🏭 公司: AI</span>'
          : '<span class="v2-pill">🏭 公司: 空位</span>';
      const inviteRole = lordOnline && !corpOnline ? 'corp' : (!lordOnline && corpOnline ? 'lord' : 'corp');
      const lordBtnCls = !lordOnline ? 'v2-btn-primary' : '';
      const corpBtnCls = lordOnline && !corpOnline ? 'v2-btn-primary' : (!corpOnline && !lordOnline ? '' : '');
      return `
        <div class="v2-room-item" data-room-card="${escapeHtml(r.room_id)}">
          <div class="v2-room-item-head">
            <strong>${escapeHtml(r.name || r.room_id)}</strong>
            <span class="v2-pill v2-mono">${escapeHtml(r.date || `第 ${num(r.day, 0)} 日`)} · ${escapeHtml(r.map_seed || '')}</span>
          </div>
          <div class="v2-row" style="font-size:11.5px;gap:6px;flex-wrap:wrap">
            <span class="v2-muted">房间号：<b class="v2-mono">${escapeHtml(r.room_id)}</b></span>
            ${lordStatus}
            ${corpStatus}
          </div>
          <div class="v2-row">
            <button type="button" class="v2-btn v2-btn-sm ${lordBtnCls}" data-join-room="${escapeHtml(r.room_id)}" data-join-role="lord">${lordOnline ? '👑 重连领主' : '👑 以太空领主加入'}</button>
            <button type="button" class="v2-btn v2-btn-sm ${corpBtnCls}" data-join-room="${escapeHtml(r.room_id)}" data-join-role="corp">${corpOnline ? '🏭 重连公司' : '🏭 以垄断公司加入'}</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-copy-room="${escapeHtml(r.room_id)}" data-copy-role="${inviteRole}">复制邀请链接</button>
          </div>
        </div>
      `;
    }).join('');
  }

  async function refreshRooms(partialOnly = false) {
    try {
      const res = await postApi('room.list', {});
      roomsList = Array.isArray(res?.rooms) ? res.rooms : [];
    } catch {
      roomsList = [];
    }
    if (mode !== 'lobby') return;
    const nextJson = JSON.stringify(roomsList);
    if (partialOnly) {
      if (nextJson === lastRoomsJson) return;
      lastRoomsJson = nextJson;
      const listEl = bodyEl.querySelector('[data-v2-room-list]');
      const countEl = bodyEl.querySelector('[data-v2-room-count]');
      if (listEl) morphHtml(listEl, renderRoomCardsHtml());
      if (countEl) countEl.textContent = `(${roomsList.length})`;
      return;
    }
    lastRoomsJson = nextJson;
    renderLobby();
  }

  function openLobby() {
    closeWs();
    if (roleUi) {
      roleUi.destroy();
      roleUi = null;
    }
    nobleRoll.close();
    planetView.close();
    hallDialog?.close();
    mode = 'lobby';
    roomId = null;
    role = null;
    token = null;
    delete document.documentElement.dataset.role;
    clearUrlParams();
    renderLobby();
    refreshRooms();
    startLobbyPoll();
  }

  function renderLobby() {
    if (destroyed || mode !== 'lobby') return;
    const maxK = maxEmpiresFor(lobbyDraft.system_count);
    if (lobbyDraft.empire_count > maxK) lobbyDraft.empire_count = maxK;

    bodyEl.innerHTML = `
      <div class="v2-lobby" style="gap:10px;padding-top:10px;padding-bottom:16px">
        <div class="v2-lobby-hero" style="padding:12px 18px">
          <div class="v2-lobby-hero-split" aria-hidden="true">
            <img src="assets/lord_throne.jpg" alt="">
            <img src="assets/orbital_shipyard_hero.jpg" alt="">
          </div>
          <div class="v2-lobby-hero-divider" aria-hidden="true"></div>
          <div class="v2-lobby-hero-scrim"></div>
          <div class="v2-lobby-hero-inner">
            <div>
              <div class="v2-lobby-kicker">STARCOMPANY · 双阵营非对称星海大战略 × 轨道造船巨企</div>
              <h1 style="margin:2px 0 4px;font-size:24px">帝国皇权 × 国家垄断巨企</h1>
              <p style="margin:0;font-size:12.5px">同一片动态演化的星海，两套截然不同的统治体验：一人执掌星图拓荒、社科思潮、议事厅宪章与皇家舰队；一人深耕科技突破、三维拼船设计与全产业链船坞。</p>
            </div>
            <div class="v2-row">
              ${typeof onReturnClassic === 'function' ? '<button type="button" class="v2-btn v2-btn-sm" data-return-classic>← 经典单人版</button>' : ''}
              <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-refresh-rooms>↻ 刷新房间</button>
            </div>
          </div>
        </div>

        <!-- Dual-Role Guided Tutorial Launch Strip (Both Lord & MegaCorp!) -->
        <div class="v2-lobby-tut-strip" style="padding:9px 14px;gap:12px">
          <div style="flex:1;min-width:240px">
            <div class="v2-row" style="gap:6px;margin-bottom:2px">
              <span class="v2-wax-seal">📖 首次游玩推荐</span>
              <span class="v2-pill v2-pill-cyan">自动配 AI 搭档 · 5 分钟上手</span>
            </div>
            <strong class="v2-serif" style="font-size:14.5px;color:#f6e3b4">分步新手教学关：选定阵营，马上学会第一局该怎么玩</strong>
          </div>
          <div class="v2-row" style="gap:8px;flex-wrap:wrap">
            <button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-start-lord-tutorial ${lobbyLoading ? 'disabled' : ''}>👑 领主新手教学</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-cyan" data-start-corp-tutorial ${lobbyLoading ? 'disabled' : ''}>🏭 公司新手教学</button>
          </div>
        </div>

        <!-- Role Comparison Picker (Compact & Updated) -->
        <div class="v2-role-picker-grid" style="gap:10px">
          <div class="v2-role-card v2-role-card--lord ${lobbyDraft.selectedRole === 'lord' ? 'is-selected' : ''}" data-pick-role="lord" style="padding:11px 14px">
            <img class="v2-role-poster-bg" src="assets/lord_throne.jpg" alt="">
            <div class="v2-role-poster-scrim" aria-hidden="true"></div>
            <div class="v2-role-head">
              <div class="v2-role-title-wrap">
                ${imperialEmblemSvg(28)}
                <div>
                  <h2 style="font-size:15px">👑 太空领主 · 治国与征伐</h2>
                  <small class="v2-muted">帝国宫廷 · 思潮演进、财税外交与星海舰队</small>
                </div>
              </div>
              <span class="v2-role-badge">${lobbyDraft.selectedRole === 'lord' ? '✓ 已选阵营' : '点击选择'}</span>
            </div>
            <ul class="v2-role-bullets" style="margin-top:6px;font-size:11.5px;gap:4px">
              <li>✦ 深空勘探、殖民建城与 11 大国内行业财税调控</li>
              <li>✦ 社会科学院调研试点、四层思潮演化与自由组装皇家商议厅</li>
              <li>✦ 世袭贵族分封、首都特许契约、流官审计与星际互开市场</li>
              <li>✦ 征兵配员、军购招标与抵御深空异种与虫潮危机</li>
            </ul>
          </div>

          <div class="v2-role-card v2-role-card--corp ${lobbyDraft.selectedRole === 'corp' ? 'is-selected' : ''}" data-pick-role="corp" style="padding:11px 14px">
            <img class="v2-role-poster-bg" src="assets/orbital_shipyard_hero.jpg" alt="">
            <div class="v2-role-poster-scrim" aria-hidden="true"></div>
            <div class="v2-role-head">
              <div class="v2-role-title-wrap">
                ${corpEmblemSvg(28)}
                <div>
                  <h2 style="font-size:15px">🏭 国家垄断公司 · 研发与造船</h2>
                  <small class="v2-muted">精密工业 · 科技突破、拼船设计与全产业链博弈</small>
                </div>
              </div>
              <span class="v2-role-badge">${lobbyDraft.selectedRole === 'corp' ? '✓ 已选阵营' : '点击选择'}</span>
            </div>
            <ul class="v2-role-bullets" style="margin-top:6px;font-size:11.5px;gap:4px">
              <li>🔬 七大工程领域定向研发（含空间折越与通讯）、迭代实测与技术专利授权</li>
              <li>📐 三维多甲板模块化拼装星舰 · 小船量产与主力舰迭代改装</li>
              <li>🏭 七大专精组件车间 × 三级轨道总装船坞，按单实时订料开工</li>
              <li>📋 承接国家军购招标、并购上游实业、竞拍矿权与远洋商贸</li>
            </ul>
          </div>
        </div>

        ${createdRoomInfo ? `
          <div class="v2-invite-bar">
            <div>
              <strong style="color:#f6dc9b">🎉 房间创建成功：${escapeHtml(createdRoomInfo.room_id)}</strong>
            </div>
            <div class="v2-row">
              <button type="button" class="v2-btn v2-btn-primary" data-enter-created="${lobbyDraft.selectedRole}">立即进入「${lobbyDraft.selectedRole === 'lord' ? '太空领主' : '国家垄断公司'}」</button>
              <button type="button" class="v2-btn v2-btn-amber" data-open-other-created>↗ 在新标签页开启另一阵营</button>
              <button type="button" class="v2-btn v2-btn-sm" data-copy-invite>复制双人邀请链接</button>
            </div>
          </div>
        ` : ''}

        <!-- Create Room & Active Room List (CTA Visible Above the Fold!) -->
        <div class="v2-lobby-grid">
          <form class="v2-lobby-panel" data-form-create-room>
            <h3><span>🌌 开设新战局（支持单人配 AI 或双人实时联机）</span></h3>
            <div class="v2-form-grid">
              <div class="v2-field">
                <label>太空领主国号</label>
                <input class="v2-input" name="lord_name" value="${escapeHtml(lobbyDraft.lord_name)}" required>
              </div>
              <div class="v2-field">
                <label>国家垄断公司名号</label>
                <input class="v2-input" name="corp_name" value="${escapeHtml(lobbyDraft.corp_name)}" required>
              </div>
              <div class="v2-field" style="grid-column:span 2">
                <label>星海规模与竞争帝国数（上限 ${maxK} 国）</label>
                <div class="v2-row" style="gap:8px;flex-wrap:wrap">
                  <div class="v2-seg" style="flex:1;min-width:260px">
                    ${SYSTEM_COUNTS.map((s) => `<button type="button" class="${lobbyDraft.system_count === s.n ? 'is-active' : ''}" data-sys-count="${s.n}">${s.label}</button>`).join('')}
                  </div>
                  <input class="v2-input v2-mono" name="empire_count" type="number" min="2" max="${maxK}" value="${lobbyDraft.empire_count}" style="width:74px" title="星区帝国总数">
                </div>
              </div>
              <div class="v2-field" style="grid-column:span 2">
                <div class="v2-between" style="flex-wrap:wrap;gap:8px">
                  <div class="v2-row" style="font-size:12px;gap:12px">
                    <span class="v2-muted">AI 搭档托管：</span>
                    <label class="v2-row"><input type="checkbox" name="lord_is_ai" ${lobbyDraft.lord_is_ai ? 'checked' : ''}> 领主由 AI 托管</label>
                    <label class="v2-row"><input type="checkbox" name="corp_is_ai" ${lobbyDraft.corp_is_ai ? 'checked' : ''}> 公司由 AI 托管</label>
                  </div>
                </div>
              </div>
            </div>
            <details style="margin-top:8px">
              <summary class="v2-muted" style="cursor:pointer;font-size:11.5px">⚙ 更多房间设置（房间名 / 固定星图种子 / 暂停规则）</summary>
              <div class="v2-form-grid" style="margin-top:8px">
                <div class="v2-field" style="grid-column:span 2">
                  <label>房间名称</label>
                  <input class="v2-input" name="name" value="${escapeHtml(lobbyDraft.name)}" required>
                </div>
                <div class="v2-field">
                  <label>自定义星图种子（留空随机生成）</label>
                  <div class="v2-row" style="flex-wrap:nowrap">
                    <input class="v2-input v2-mono" name="map_seed" value="${escapeHtml(lobbyDraft.map_seed)}" placeholder="留空自动随机" style="flex:1">
                    <button type="button" class="v2-btn v2-btn-sm" data-rand-seed title="随机生成一个固定种子">🎲</button>
                  </div>
                </div>
                <div class="v2-field">
                  <label>双人暂停规则</label>
                  <select class="v2-select" name="clock_mode">
                    <option value="coop_flexible" ${lobbyDraft.clock_mode === 'coop_flexible' ? 'selected' : ''}>熟人协作（双方自由暂停）</option>
                    <option value="timed_lease" ${lobbyDraft.clock_mode === 'timed_lease' ? 'selected' : ''}>竞技节奏（限时暂停）</option>
                  </select>
                </div>
              </div>
            </details>
            <div class="v2-between" style="margin-top:12px;padding-top:10px;border-top:1px solid var(--v2-border)">
              <small class="v2-muted">从单一母星启航 · 随时可切双标签页操控两方</small>
              <button type="submit" class="v2-btn v2-btn-primary v2-btn-lg" ${lobbyLoading ? 'disabled' : ''}>${lobbyLoading ? '正在生成星海...' : `🚀 以「${lobbyDraft.selectedRole === 'lord' ? '太空领主' : '垄断公司'}」开局`}</button>
            </div>
          </form>

          <div class="v2-lobby-panel">
            <h3><span>🛰 在线房间列表 <span data-v2-room-count>(${roomsList.length})</span></span><span class="v2-muted" style="font-size:11.5px">每 4 秒自动刷新 · 玩家 2 任选空位加入</span></h3>
            <form class="v2-row" data-form-join-code style="margin-bottom:12px;padding:9px 10px;border-radius:8px;background:rgba(255,255,255,0.03);border:1px solid var(--v2-border)">
              <input class="v2-input v2-mono" name="room_id" placeholder="输入房间号 (如 room_xxxx)" style="flex:1;min-width:150px" required>
              <select class="v2-select" name="role" style="width:136px">
                <option value="corp">🏭 垄断公司</option>
                <option value="lord">👑 太空领主</option>
              </select>
              <button type="submit" class="v2-btn v2-btn-sm v2-btn-primary">凭房号加入</button>
            </form>
            <div class="v2-room-list" data-v2-room-list>
              ${renderRoomCardsHtml()}
            </div>
          </div>
        </div>
      </div>
    `;
  }

  async function startLordTutorial() {
    if (destroyed || lobbyLoading) return;
    lobbyLoading = true;
    if (mode === 'lobby') renderLobby();
    try {
      const res = await postApi('room.create', {
        name: '👑 领主教学 · 星海拓荒',
        // Omit map_seed so Rust backend rolls a fresh random spiral galaxy & resources every run!
        system_count: 30,
        empire_count: 3,
        lord_name: '天枢星际帝国',
        corp_name: '圣铸轨道垄断集团',
        lord_is_ai: false,
        corp_is_ai: true,
        lord_tutorial: true,
        clock_mode: 'coop_flexible',
      });
      createdRoomInfo = res;
      if (res.room_id && res.lord_token) saveToken(res.room_id, 'lord', res.lord_token);
      if (res.room_id && res.corp_token) saveToken(res.room_id, 'corp', res.corp_token);
      lobbyLoading = false;
      showToast('👑 欢迎进入「太空领主新手教学关」！先点击母星旁带 ? 的未知星系展开勘探吧。', 'ok', 4800);
      await joinRoom(res.room_id, 'lord', res.lord_token);
    } catch (err) {
      lobbyLoading = false;
      showToast(`启动领主教学关失败: ${err.message}`, 'err', 5000);
      if (mode === 'lobby') renderLobby();
    }
  }

  async function startCorpTutorial() {
    if (destroyed || lobbyLoading) return;
    lobbyLoading = true;
    if (mode === 'lobby') renderLobby();
    try {
      const res = await postApi('room.create', {
        name: '🏭 公司教学 · 星海造船',
        system_count: 30,
        empire_count: 3,
        lord_name: '天枢星际帝国',
        corp_name: '圣铸轨道垄断集团',
        lord_is_ai: true,
        corp_is_ai: false,
        lord_tutorial: false,
        clock_mode: 'coop_flexible',
      });
      createdRoomInfo = res;
      if (res.room_id && res.lord_token) saveToken(res.room_id, 'lord', res.lord_token);
      if (res.room_id && res.corp_token) saveToken(res.room_id, 'corp', res.corp_token);
      lobbyLoading = false;
      showToast('🏭 欢迎进入「垄断公司新手教学关」！先前往「研发蓝图 · 研发与专利」设定主力研发方向吧。', 'ok', 4800);
      await joinRoom(res.room_id, 'corp', res.corp_token);
    } catch (err) {
      lobbyLoading = false;
      showToast(`启动公司教学关失败: ${err.message}`, 'err', 5000);
      if (mode === 'lobby') renderLobby();
    }
  }

  // ==================== LOBBY EVENT DELEGATION ====================
  bodyEl.addEventListener('click', async (ev) => {
    if (mode !== 'lobby') return;
    const roleCard = ev.target.closest('[data-pick-role]');
    if (roleCard) {
      lobbyDraft.selectedRole = roleCard.dataset.pickRole;
      renderLobby();
      return;
    }
    const btn = ev.target.closest('button');
    if (!btn) return;

    if (btn.dataset.startLordTutorial !== undefined) {
      await startLordTutorial();
      return;
    }
    if (btn.dataset.startCorpTutorial !== undefined) {
      await startCorpTutorial();
      return;
    }

    if (btn.dataset.returnClassic !== undefined) {
      closeWs();
      delete document.documentElement.dataset.role;
      onReturnClassic?.();
      return;
    }
    if (btn.dataset.refreshRooms !== undefined) {
      refreshRooms();
      return;
    }
    if (btn.dataset.sysCount) {
      lobbyDraft.system_count = Number(btn.dataset.sysCount);
      lobbyDraft.empire_count = Math.min(lobbyDraft.empire_count, maxEmpiresFor(lobbyDraft.system_count));
      renderLobby();
      return;
    }
    if (btn.dataset.randSeed !== undefined) {
      lobbyDraft.map_seed = `star_v2_${Math.floor(10000 + Math.random() * 89999)}`;
      renderLobby();
      return;
    }
    if (btn.dataset.enterCreated && createdRoomInfo) {
      const targetRole = btn.dataset.enterCreated;
      const tok = targetRole === 'lord' ? createdRoomInfo.lord_token : createdRoomInfo.corp_token;
      try {
        await joinRoom(createdRoomInfo.room_id, targetRole, tok);
      } catch (err) {
        showToast(err.message, 'err');
      }
      return;
    }
    if (btn.dataset.openOtherCreated !== undefined && createdRoomInfo) {
      openOtherRoleTab(createdRoomInfo.room_id, lobbyDraft.selectedRole);
      return;
    }
    if (btn.dataset.copyInvite !== undefined && createdRoomInfo) {
      const other = lobbyDraft.selectedRole === 'lord' ? 'corp' : 'lord';
      const link = buildShareUrl(createdRoomInfo.room_id, other);
      navigator.clipboard?.writeText(link).catch(() => {});
      showToast(`已复制对方邀请链接 (${other === 'lord' ? '太空领主' : '垄断公司'})`, 'ok');
      return;
    }
    if (btn.dataset.joinRoom) {
      try {
        await joinRoom(btn.dataset.joinRoom, btn.dataset.joinRole);
      } catch (err) {
        showToast(`加入房间失败: ${err.message}`, 'err');
      }
      return;
    }
    if (btn.dataset.copyRoom) {
      const targetRole = btn.dataset.copyRole || 'corp';
      const link = buildShareUrl(btn.dataset.copyRoom, targetRole);
      navigator.clipboard?.writeText(link).catch(() => {});
      showToast(`已复制「${targetRole === 'lord' ? '太空领主' : '国家垄断公司'}」邀请链接（房间号 ${btn.dataset.copyRoom}）`, 'ok');
    }
  });

  bodyEl.addEventListener('submit', async (ev) => {
    if (mode !== 'lobby') return;
    const form = ev.target;
    if (form.matches('[data-form-join-code]')) {
      ev.preventDefault();
      const fd = new FormData(form);
      const rid = String(fd.get('room_id') || '').trim();
      const targetRole = String(fd.get('role') || 'corp');
      if (!rid) return;
      try {
        await joinRoom(rid, targetRole);
      } catch (err) {
        showToast(`加入房间失败: ${err.message}`, 'err', 4500);
      }
      return;
    }
    if (!form.matches('[data-form-create-room]')) return;
    ev.preventDefault();
    const fd = new FormData(form);
    lobbyDraft.name = String(fd.get('name') || lobbyDraft.name).trim();
    lobbyDraft.lord_name = String(fd.get('lord_name') || lobbyDraft.lord_name).trim();
    lobbyDraft.corp_name = String(fd.get('corp_name') || lobbyDraft.corp_name).trim();
    const typedSeed = String(fd.get('map_seed') || '').trim();
    lobbyDraft.map_seed = '';
    lobbyDraft.empire_count = Math.max(2, Math.min(maxEmpiresFor(lobbyDraft.system_count), Math.round(num(fd.get('empire_count'), 4))));
    lobbyDraft.clock_mode = String(fd.get('clock_mode') || 'coop_flexible');
    lobbyDraft.lord_is_ai = fd.get('lord_is_ai') === 'on';
    lobbyDraft.corp_is_ai = fd.get('corp_is_ai') === 'on';

    lobbyLoading = true;
    renderLobby();
    try {
      const res = await postApi('room.create', {
        name: lobbyDraft.name,
        map_seed: typedSeed || undefined,
        system_count: lobbyDraft.system_count,
        empire_count: lobbyDraft.empire_count,
        lord_name: lobbyDraft.lord_name,
        corp_name: lobbyDraft.corp_name,
        lord_is_ai: lobbyDraft.lord_is_ai,
        corp_is_ai: lobbyDraft.corp_is_ai,
        clock_mode: lobbyDraft.clock_mode,
      });
      createdRoomInfo = res;
      if (res.room_id && res.lord_token) saveToken(res.room_id, 'lord', res.lord_token);
      if (res.room_id && res.corp_token) saveToken(res.room_id, 'corp', res.corp_token);
      lobbyLoading = false;
      showToast(`房间 ${res.room_id} 创建成功！即将进入「${lobbyDraft.selectedRole === 'lord' ? '太空领主' : '国家垄断公司'}」`, 'ok');
      const tok = lobbyDraft.selectedRole === 'lord' ? res.lord_token : res.corp_token;
      await joinRoom(res.room_id, lobbyDraft.selectedRole, tok);
    } catch (err) {
      lobbyLoading = false;
      showToast(`创建房间失败: ${err.message}`, 'err', 5000);
      renderLobby();
    }
  });

  // ==================== KEYBOARD SHORTCUTS ====================
  function onKeyDown(ev) {
    if (destroyed || mode !== 'room') return;
    if (document.querySelector('dialog[open]')) return;
    const tag = document.activeElement?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (ev.code === 'Space') {
      ev.preventDefault();
      const myWantPaused = role === 'lord'
        ? Boolean(currentClock?.lord_want_paused ?? currentClock?.paused)
        : Boolean(currentClock?.corp_want_paused ?? currentClock?.paused);
      const myWantSpeed = role === 'lord'
        ? num(currentClock?.lord_want_speed, currentClock?.speed || 1)
        : num(currentClock?.corp_want_speed, currentClock?.speed || 1);
      const nextPaused = currentClock?.paused ? !myWantPaused : true;
      sendClockVote(nextPaused, myWantSpeed || 1);
    } else if (ev.key >= '1' && ev.key <= '5') {
      sendClockVote(false, Number(ev.key));
    } else if (ev.key === 'Escape') {
      const openMenus = bodyEl.querySelectorAll('details.v2-hud-ops-menu[open]');
      if (openMenus.length > 0) {
        openMenus.forEach((m) => m.removeAttribute('open'));
        return;
      }
      if (chronicleOpen) {
        chronicleOpen = false;
        renderChronicleDrawer();
      }
    }
  }
  function onDocPointerDown(ev) {
    if (destroyed || mode !== 'room') return;
    bodyEl.querySelectorAll('details.v2-hud-ops-menu[open]').forEach((menu) => {
      if (!menu.contains(ev.target)) menu.removeAttribute('open');
    });
  }
  window.addEventListener('keydown', onKeyDown);
  document.addEventListener('pointerdown', onDocPointerDown);

  // ==================== BOOTSTRAP: AUTO-JOIN URL OR LOBBY ====================
  const params = new URLSearchParams(window.location.search);
  const urlRoom = params.get('v2room');
  const urlRole = params.get('role');
  if (urlRoom && (urlRole === 'lord' || urlRole === 'corp')) {
    joinRoom(urlRoom, urlRole).catch((err) => {
      showToast(`自动加入房间失败 (${err.message})，已返回双人大厅`, 'err', 5000);
      openLobby();
    });
  } else {
    renderLobby();
    refreshRooms();
    startLobbyPoll();
  }

  return {
    openLobby,
    joinRoom,
    startLordTutorial,
    sendCustomAction,
    destroy() {
      nobleRoll.close();
      planetView.close();
      hallDialog?.close();
      destroyed = true;
      stopLobbyPoll();
      window.removeEventListener('keydown', onKeyDown);
      document.removeEventListener('pointerdown', onDocPointerDown);
      closeWs();
      if (roleUi) {
        roleUi.destroy();
        roleUi = null;
      }
      delete document.documentElement.dataset.role;
      mountEl.innerHTML = '';
    },
  };
}
