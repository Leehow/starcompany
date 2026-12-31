import { SeatStore } from './v2/runtime/store.js';
import { createCommands } from './v2/runtime/commands.js';
import {
  startUiHotReload,
  saveKernelRestoreState,
  consumeKernelRestoreState,
} from './v2/runtime/hot_reload.js';

function fallbackEscapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function tokenStorageKey(roomId, role) {
  return `starcompany.v2.token.${roomId}.${role}`;
}

function saveToken(roomId, role, token) {
  if (!roomId || !role || !token) return;
  try {
    localStorage.setItem(tokenStorageKey(roomId, role), token);
  } catch {}
}

function loadToken(roomId, role) {
  if (!roomId || !role) return null;
  try {
    return localStorage.getItem(tokenStorageKey(roomId, role));
  } catch {
    return null;
  }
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

export function initV2App(mountEl) {
  const lifetime = new AbortController(),
    { signal } = lifetime;
  let destroyed = false;
  let mode = 'lobby'; // 'lobby' | 'room'
  let uiMod = null;
  let hotReload = null;
  let booted = false;

  mountEl.innerHTML =
    '<div data-v2-body><div class="connecting">正在加载星区指挥界面…</div></div><div class="v2-toast-stack" role="status" data-v2-toasts></div>';
  const bodyEl = mountEl.querySelector('[data-v2-body]');
  const toastsEl = mountEl.querySelector('[data-v2-toasts]');
  const escHtml = (s) => (uiMod?.escapeHtml ? uiMod.escapeHtml(s) : fallbackEscapeHtml(s));
  const patchHtml = (el, html) => {
    if (uiMod?.morphHtml) uiMod.morphHtml(el, html);
    else if (el) el.innerHTML = html;
  };
  const clearMorph = (el) => uiMod?.resetMorphCache?.(el);

  const recentToasts = new Map();

  // The room includes the machine version in blueprint receipts for CLI consumers.
  const playerMessage = (text) => /QuoteStale/.test(text)?'船坞报价已过期，请重新核价。':String(text).replace(/ · 规范版本 inst_[a-z0-9_]+/g, '');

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
    patchHtml(
      node,
      `<span>${escHtml(message)}</span><button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" >✕</button>`,
    );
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
    showToast(`已在新标签页开启「${other === 'lord' ? '太空领主' : '特许巨企'}」视角`, 'info');
  }

  function clearUrlParams() {
    try {
      const url = new URL(window.location.href);
      url.searchParams.delete('tutorial');
      url.searchParams.delete('v2room');
      url.searchParams.delete('role');
      window.history.replaceState({}, '', url.toString());
    } catch {}
  }

  function setUrlParams(rid, r) {
    try {
      const url = new URL(window.location.href);
      url.searchParams.delete('tutorial');
      url.searchParams.set('v2room', rid);
      url.searchParams.set('role', r);
      window.history.replaceState({}, '', url.toString());
    } catch {}
  }
  const store = new SeatStore();
  const feed = [];
  let roomId,
    role,
    token,
    ws,
    shell,
    commands,
    reconnectTimer,
    joining = 0;
  let reconnectDelay = 1000,
    uncertain = false;
  function send(frame) {
    if (ws?.readyState !== WebSocket.OPEN) return false;
    ws.send(JSON.stringify(frame));
    return true;
  }
  function disposeSession() {
    const wasLobby = mode === 'lobby';
    if (commands?.state === 'pending') uncertain = true;
    commands?.dispose();
    shell?.dispose();
    shell = commands = null;
    store.reset(roomId, role);
    feed.length = 0;
    recentToasts.clear();
    toastsEl.replaceChildren();
    if (wasLobby) return;
    bodyEl.replaceChildren();
    clearMorph(bodyEl);
  }
  function closeWs() {
    clearTimeout(reconnectTimer);
    if (ws) {
      ws.onmessage = ws.onopen = ws.onclose = null;
      ws.close();
      ws = null;
    }
    disposeSession();
  }
  async function dispatch(action, n) {
    const { clock, view } = store;
    const scope = store.scope;
    try {
      switch (action) {
        case 'pause':
        case 'speed':
          if (store.vote(send, action === 'speed' ? n : undefined)) shell.scheduler.notifyChanged();
          else showToast('连接中断，未能提交时钟投票。', 'err');
          return;
        case 'step':
          if (clock.paused) send({ type: 'step_days', days: n });
          return;
        case 'ai':
          return send({ type: 'toggle_ai', enabled: !clock[role + '_is_ai'] });
        case 'other':
          return openOtherRoleTab();
        case 'copy':
          await navigator.clipboard.writeText(buildShareUrl(roomId, role === 'lord' ? 'corp' : 'lord'));
          if (store.scope === scope) showToast('已复制邀请链接', 'ok');
          return;
        case 'reload':
          return send({ type: 'reload_lua' });
        case 'hmr_toggle': {
          const paused = hotReload?.togglePause?.();
          showToast(paused ? '已暂停界面热重载（CSS 仍实时生效）' : '已恢复界面热重载', 'info');
          return;
        }
        case 'hmr_reload':
          return hotReload?.reloadNow?.('js');
        case 'rollback':
          if (window.confirm('回滚至最近验证的月度快照？此后双方的进展将丢失。'))
            await postApi('room.rollback', { room_id: roomId, token });
          return;
        case 'lobby':
          return openLobby();
        case 'tutorial': {
          const active = role === 'lord' ? view.lord_tutorial?.active : view.corp.tutorial?.active;
          return commands.submit({
            type: `update_${role}_tutorial`,
            active: !active,
            skipped: !!active,
            ...(role === 'lord' ? { mark_court_visited: false, claim_reward: false } : {}),
          });
        }
      }
    } catch (e) {
      if (scope === store.scope) showToast(e.message, 'err');
    }
  }
  function consumeEvent(text) {
    feed.unshift(text);
    if (feed.length > 120) feed.pop();
    if (/【CLI同步】|【态势】|【月度事件】|竣工|交付完成|建造完成|下水/.test(text))
      showToast(text, 'info', 5200);
  }
  function handleServerFrame(m) {
    if (m.type === 'cmd_ack') {
      const receipt = m.receipt || m;
      commands?.ack(receipt);
      if (receipt.message) {
        feed.unshift(playerMessage(receipt.message));
        feed.length = Math.min(feed.length, 120);
      }
      if (receipt.message) showToast(receipt.message, receipt.ok ? 'ok' : 'err');
      return;
    }
    if (m.type === 'error') {
      if (m.code === 'FAULT_CONTAINMENT_ROLLBACK') disposeSession();
      showToast(m.message, 'err');
      return;
    }
    if (m.type === 'snapshot' && (m.day < store.view?.day || m.events?.some((e) => e.startsWith('已回滚至'))))
      disposeSession();
    let restoredOnMount = null;
    if (m.type === 'snapshot' && !shell) {
      if (m.view?.seat?.kind !== role || m.view.room_id !== roomId) return;
      if (!uiMod) return;
      commands = createCommands(store, send, showToast);
      const auth = {
        roomId,
        token,
        request: commands.request,
        fresh: commands.fresh,
        stamp: commands.stamp,
        scope: store.scope,
      };
      const scope = store.scope;
      restoredOnMount = consumeKernelRestoreState(roomId, role);
      shell = uiMod.commandShell(
        bodyEl,
        store,
        commands,
        auth,
        (...args) => {
          if (scope === store.scope) return dispatch(...args);
        },
        feed,
        showToast,
        restoredOnMount,
      );
      if (uncertain) showToast('有指令结果未知，请核对当前快照。未自动重发。', 'err', 5500);
      uncertain = false;
      feed.push(...m.view.recent_logs.slice(-25).reverse());
    }
    if (!store.consume(store.scope, m, consumeEvent)) {
      send({ type: 'request_snapshot' });
      return;
    }
    commands?.invalidate();
    if(store.view && (m.type==="snapshot"||m.sections?.corp))shell?.observe(store.view);
    if (m.type === 'lua_reloaded') showToast('规则已重载', 'ok');
    if (m.type === 'snapshot') {
      shell.scheduler.resume();
      if (restoredOnMount) shell.restorePostRender?.(restoredOnMount);
    }
    else shell?.scheduler.notifyChanged();
  }
  function connectWs() {
    if (destroyed || mode !== 'room') return;
    store.reset(roomId, role);
    document.documentElement.dataset.role = role;
    patchHtml(bodyEl, '<div class="connecting">正在同步星区档案… <button data-leave>返回大厅</button></div>');
    function retry() {
      if (destroyed || mode !== 'room') return;
      disposeSession();
      patchHtml(
        bodyEl,
        '<div class="connecting">连接中断，正在重连… <button data-leave>返回大厅</button></div>',
      );
      reconnectTimer = setTimeout(connectWs, reconnectDelay);
      reconnectDelay = Math.min(8000, reconnectDelay * 2);
    }
    try {
      const socket = new WebSocket(
        `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws/rooms/${encodeURIComponent(roomId)}`,
      );
      ws = socket;
      socket.onopen = () => {
        if (ws === socket) {
          reconnectDelay = 1000;
          send({ type: 'hello', token, last_rev: 0 });
        }
      };
      socket.onmessage = (e) => {
        if (ws === socket) handleServerFrame(JSON.parse(e.data));
      };
      socket.onclose = () => {
        if (ws === socket) retry();
      };
    } catch {
      retry();
    }
  }
  async function joinRoom(id, seat, provided) {
    if (destroyed) return;
    const attempt = ++joining;
    closeWs();
    const r = seat === 'corp' ? 'corp' : 'lord';
    const t =
      provided ||
      (await postApi('room.join', { room_id: id, role: r, token: loadToken(id, r) || undefined })).token;
    if (attempt !== joining || destroyed) return;
    saveToken(id, r, t);
    lobby?.stopLobbyPoll();
    roomId = id;
    role = r;
    token = t;
    mode = 'room';
    setUrlParams(id, r);
    connectWs();
  }
  let lobby = null;
  function mountLobby(mod = uiMod, initialState = null) {
    if (!mod) return;
    lobby?.dispose?.();
    lobby = mod.createLobby(bodyEl, {
      signal,
      isActive: () => !destroyed && mode === 'lobby',
      postApi,
      joinRoom,
      saveToken,
      showToast,
      buildShareUrl,
      initialState,
    });
  }

  function renderBootError(err) {
    const msg = escHtml(err?.message || String(err));
    bodyEl.innerHTML = `<div class="connecting boot-error">
      <strong>前端 UI 模块加载失败（热重载监听保持运行，修复保存后将自动恢复）</strong>
      <pre>${msg}</pre>
    </div>`;
  }

  function bootWithUiMod(mod) {
    if (destroyed || booted) return;
    uiMod = mod;
    booted = true;
    mountLobby(uiMod);
    const params = new URLSearchParams(location.search);
    const id = params.get('v2room'),
      seat = params.get('role');
    if (id && ['corp', 'lord'].includes(seat))
      joinRoom(id, seat).catch((e) => {
        openLobby();
        showToast(e.message, 'err');
      });
    else {
      openLobby();
      if (params.get('tutorial') === '1') lobby.startLordTutorial();
    }
  }

  function mountRoomShell(mod, initialState = null) {
    const scope = store.scope;
    const auth = {
      roomId,
      token,
      request: commands.request,
      fresh: commands.fresh,
      stamp: commands.stamp,
      scope,
    };
    const nextShell = mod.commandShell(
      bodyEl,
      store,
      commands,
      auth,
      (...args) => {
        if (scope === store.scope) return dispatch(...args);
      },
      feed,
      showToast,
      initialState,
    );
    if (store.view) nextShell.observe(store.view);
    nextShell.scheduler.resume();
    nextShell.restorePostRender?.(initialState);
    return nextShell;
  }

  let lastHmrMenuKey = '';
  hotReload = startUiHotReload({
    signal,
    onToast: showToast,
    onStatusChange(st) {
      const nextKey = `${st.enabled}:${st.paused}`;
      if (nextKey !== lastHmrMenuKey) {
        lastHmrMenuKey = nextKey;
        if (shell && store.view) {
          store.bump('clock');
          shell.scheduler.notifyChanged();
        }
      }
    },
    async onJs(ev) {
      if (destroyed) return { ok: true };
      let nextMod;
      try {
        const entryUrl = new URL('./v2/shell/ui_hot_entry.js', import.meta.url);
        entryUrl.searchParams.set('hmr', String(ev.gen));
        nextMod = await import(entryUrl.href);
      } catch (err) {
        return { ok: false, error: err?.message || String(err) };
      }
      if (
        typeof nextMod?.commandShell !== 'function' ||
        typeof nextMod?.createLobby !== 'function'
      ) {
        return { ok: false, error: 'ui_hot_entry.js 缺少必要导出' };
      }
      if (!booted) {
        bootWithUiMod(nextMod);
        return { ok: true };
      }
      const prevMod = uiMod;
      if (mode === 'room' && shell && store.view && commands) {
        const captured = shell.captureState?.() || null;
        shell.dispose();
        shell = null;
        bodyEl.replaceChildren();
        nextMod.resetMorphCache?.(bodyEl);
        try {
          shell = mountRoomShell(nextMod, captured);
          uiMod = nextMod;
          mountLobby(nextMod);
          return { ok: true };
        } catch (err) {
          try {
            shell?.dispose?.();
          } catch {}
          shell = null;
          bodyEl.replaceChildren();
          prevMod.resetMorphCache?.(bodyEl);
          try {
            shell = mountRoomShell(prevMod, captured);
          } catch {}
          return { ok: false, error: err?.message || String(err) };
        }
      }
      if (mode === 'lobby') {
        const captured = lobby?.captureState?.() || null;
        lobby?.dispose?.();
        lobby = null;
        bodyEl.replaceChildren();
        nextMod.resetMorphCache?.(bodyEl);
        try {
          uiMod = nextMod;
          mountLobby(nextMod, captured);
          lobby.show();
          return { ok: true };
        } catch (err) {
          try {
            lobby?.dispose?.();
          } catch {}
          uiMod = prevMod;
          bodyEl.replaceChildren();
          prevMod.resetMorphCache?.(bodyEl);
          mountLobby(prevMod, captured);
          lobby.show();
          return { ok: false, error: err?.message || String(err) };
        }
      }
      uiMod = nextMod;
      mountLobby(nextMod);
      return { ok: true };
    },
    onKernel() {
      if (mode === 'room' && shell && roomId && role) {
        saveKernelRestoreState(roomId, role, shell.captureState?.() || null);
      }
      window.location.reload();
    },
  });

  function openLobby() {
    joining++;
    closeWs();
    mode = 'lobby';
    roomId = role = token = null;
    uncertain = false;
    clearUrlParams();
    lobby?.show();
  }
  bodyEl.addEventListener(
    'click',
    (e) => {
      if (e.target.closest('[data-leave]')) openLobby();
    },
    { signal },
  );

  // Load initial UI entry dynamically AFTER hotReload is registered so even a cold-boot
  // UI syntax error keeps HMR SSE connected and auto-recovers on the next valid save.
  (async () => {
    try {
      const initUrl = new URL('./v2/shell/ui_hot_entry.js', import.meta.url);
      const bootHmr = new URL(import.meta.url).searchParams.get('hmr');
      if (bootHmr) initUrl.searchParams.set('hmr', bootHmr);
      const mod = await import(initUrl.href);
      bootWithUiMod(mod);
    } catch (err) {
      if (!destroyed && !booted) {
        renderBootError(err);
        showToast(`UI 模块加载失败：${err?.message || err}`, 'err', 6000);
      }
    }
  })();
  return {
    openLobby,
    joinRoom,
    startLordTutorial: () => lobby?.startLordTutorial(),
    startCorpTutorial: () => lobby?.startCorpTutorial(),
    sendCustomAction(action_id, params = {}) {
      return commands?.submit({ type: 'custom_action', action_id, params }) ?? false;
    },
    destroy() {
      destroyed = true;
      hotReload?.dispose?.();
      lifetime.abort();
      lobby?.dispose?.();
      closeWs();
      mountEl.replaceChildren();
      clearMorph(mountEl);
    },
  };
}
