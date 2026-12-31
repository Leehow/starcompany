// Zero-Build Native Frontend Hot-Reload Runtime (CSS / Assets / Transitive ESM UI Swap)
// Keeps WebSocket, SeatStore, pending commands, and game simulation 100% uninterrupted.

const RESTORE_STORAGE_KEY = 'starcompany.v2.hmr_restore';
const RESTORE_TTL_MS = 20_000;

export function saveKernelRestoreState(roomId, role, state) {
  if (!roomId || !role || !state) return;
  try {
    sessionStorage.setItem(
      RESTORE_STORAGE_KEY,
      JSON.stringify({ roomId, role, ts: Date.now(), state }),
    );
  } catch {}
}

export function consumeKernelRestoreState(roomId, role) {
  if (!roomId || !role) return null;
  try {
    const raw = sessionStorage.getItem(RESTORE_STORAGE_KEY);
    if (!raw) return null;
    sessionStorage.removeItem(RESTORE_STORAGE_KEY);
    const parsed = JSON.parse(raw);
    if (
      parsed &&
      parsed.roomId === roomId &&
      parsed.role === role &&
      typeof parsed.ts === 'number' &&
      Date.now() - parsed.ts <= RESTORE_TTL_MS
    ) {
      return parsed.state || null;
    }
  } catch {}
  return null;
}

export function withHmrQuery(rawUrl, gen) {
  const url = new URL(rawUrl, window.location.href);
  url.searchParams.set('hmr', String(gen));
  return url.pathname + url.search + url.hash;
}

export function summarizeChangedFiles(files = []) {
  const names = files
    .filter(Boolean)
    .map((f) => String(f).split('/').pop())
    .filter(Boolean);
  if (!names.length) return '';
  if (names.length <= 2) return names.join(', ');
  return `${names[0]}, ${names[1]} 等 ${names.length} 项`;
}

export async function swapStylesheets(gen) {
  const links = Array.from(document.querySelectorAll('link[rel="stylesheet"]')).filter((link) => {
    const href = link.getAttribute('href') || '';
    if (!href || /^(https?:|data:|blob:)/i.test(href)) return false;
    return !link.dataset.hmrPending;
  });
  if (!links.length) return 0;

  await Promise.all(
    links.map(
      (oldLink) =>
        new Promise((resolve, reject) => {
          const next = document.createElement('link');
          next.rel = 'stylesheet';
          next.dataset.hmrPending = '1';
          const href = oldLink.getAttribute('href') || oldLink.href;
          next.href = withHmrQuery(href, gen);

          let settled = false;
          const timer = setTimeout(() => {
            if (settled) return;
            settled = true;
            next.remove();
            reject(new Error(`样式加载超时: ${href}`));
          }, 8000);

          next.onload = () => {
            if (settled) return;
            settled = true;
            clearTimeout(timer);
            delete next.dataset.hmrPending;
            oldLink.remove();
            resolve();
          };
          next.onerror = () => {
            if (settled) return;
            settled = true;
            clearTimeout(timer);
            next.remove();
            reject(new Error(`样式加载失败: ${href}`));
          };
          oldLink.after(next);
        }),
    ),
  );
  return links.length;
}

export function refreshAssets(gen, files = []) {
  const changed = new Set(
    files
      .map((f) => String(f || '').replace(/^\/+/, ''))
      .filter((f) => f.startsWith('assets/')),
  );
  if (!changed.size) return 0;

  let refreshed = 0;
  for (const img of document.querySelectorAll('img[src]')) {
    const raw = img.getAttribute('src') || '';
    if (!raw || /^(data:|blob:|https?:)/i.test(raw)) continue;
    let pathname = '';
    try {
      pathname = new URL(raw, window.location.href).pathname.replace(/^\/+/, '');
    } catch {
      continue;
    }
    if (!changed.has(pathname)) continue;
    const nextUrl = withHmrQuery(raw, gen);
    const preload = new Image();
    preload.onload = () => {
      if (img.isConnected) img.src = nextUrl;
    };
    preload.src = nextUrl;
    refreshed++;
  }
  return refreshed;
}

export function startUiHotReload({
  signal,
  onJs,
  onKernel,
  onToast = () => {},
  onStatusChange = () => {},
}) {
  const state = {
    enabled: false,
    connected: false,
    paused: false,
    gen: 0,
    bootId: null,
    lastError: null,
    pending: null,
    busy: false,
  };

  let es = null;
  let pointerDown = false;
  let composing = false;
  let disposed = false;

  const emitStatus = () => {
    const snap = {
      enabled: state.enabled,
      connected: state.connected,
      paused: state.paused,
      gen: state.gen,
      bootId: state.bootId,
      lastError: state.lastError,
      hasPending: Boolean(state.pending),
      busy: state.busy,
    };
    onStatusChange(snap);
    return snap;
  };

  function mergePending(incoming) {
    if (!state.pending) {
      state.pending = {
        ...incoming,
        files: [...(incoming.files || [])],
      };
      return;
    }
    const prev = state.pending;
    const rank = { asset: 0, css: 1, js: 2, kernel: 3 };
    const nextKind =
      (rank[incoming.kind] ?? 0) >= (rank[prev.kind] ?? 0) ? incoming.kind : prev.kind;
    state.pending = {
      gen: Math.max(prev.gen || 0, incoming.gen || 0),
      boot_id: incoming.boot_id || prev.boot_id,
      kind: nextKind,
      has_css: Boolean(prev.has_css || incoming.has_css),
      has_js: Boolean(prev.has_js || incoming.has_js),
      has_asset: Boolean(prev.has_asset || incoming.has_asset),
      files: Array.from(new Set([...(prev.files || []), ...(incoming.files || [])])),
    };
  }

  async function processEvent(ev) {
    if (disposed || !ev) return;
    const gen = ev.gen || Date.now();
    state.gen = Math.max(state.gen, Number(gen) || 0);
    const label = summarizeChangedFiles(ev.files);

    // CSS-only and Asset-only updates NEVER interrupt dragging, typing, or WebSocket state.
    if (ev.kind === 'css' || ev.kind === 'asset') {
      try {
        if (ev.has_asset) refreshAssets(gen, ev.files);
        if (ev.kind === 'css' || ev.has_css) await swapStylesheets(gen);
        state.lastError = null;
        emitStatus();
        const prefix = ev.kind === 'css' ? '✦ 样式已热更新' : '✦ 素材已热更新';
        onToast(label ? `${prefix} · ${label}` : prefix, 'ok', 1600);
      } catch (err) {
        state.lastError = err?.message || String(err);
        emitStatus();
        onToast(`样式热更新失败：${state.lastError}`, 'err', 4500);
      }
      return;
    }

    // JS / Kernel swaps wait gracefully while player is mid-drag, mid-IME, or paused.
    if (state.paused || pointerDown || composing || state.busy) {
      mergePending(ev);
      emitStatus();
      if (state.paused && ev.kind !== 'css') {
        onToast('界面热更新已暂存（当前已暂停热重载）', 'info', 2000);
      }
      return;
    }

    state.busy = true;
    emitStatus();
    try {
      if (ev.kind === 'kernel') {
        state.lastError = null;
        emitStatus();
        onKernel?.(ev);
        return;
      }

      // Apply CSS & assets first so freshly swapped JS paints immediately with matching styles.
      if (ev.has_asset) refreshAssets(gen, ev.files);
      if (ev.has_css) await swapStylesheets(gen);

      const res = await onJs?.(ev);
      if (res?.ok === false) {
        state.lastError = res.error || '未知界面热重载错误';
        onToast(`UI 热重载暂缓（已保留当前可玩界面）：${state.lastError}`, 'err', 5500);
      } else {
        state.lastError = null;
        onToast(label ? `✦ 界面已热更新 · ${label}` : '✦ 界面已热更新', 'ok', 1800);
      }
    } catch (err) {
      state.lastError = err?.message || String(err);
      onToast(`UI 热重载失败（已保留当前可玩界面）：${state.lastError}`, 'err', 5500);
    } finally {
      state.busy = false;
      emitStatus();
      if (state.pending && !state.paused && !pointerDown && !composing) {
        const next = state.pending;
        state.pending = null;
        queueMicrotask(() => processEvent(next));
      }
    }
  }

  function flushIfReady() {
    if (disposed || state.paused || pointerDown || composing || state.busy || !state.pending) return;
    const next = state.pending;
    state.pending = null;
    processEvent(next);
  }

  window.addEventListener(
    'pointerdown',
    () => {
      pointerDown = true;
    },
    { signal, capture: true },
  );
  for (const name of ['pointerup', 'pointercancel']) {
    window.addEventListener(
      name,
      () => {
        pointerDown = false;
        flushIfReady();
      },
      { signal, capture: true },
    );
  }
  window.addEventListener(
    'compositionstart',
    () => {
      composing = true;
    },
    { signal, capture: true },
  );
  window.addEventListener(
    'compositionend',
    () => {
      composing = false;
      flushIfReady();
    },
    { signal, capture: true },
  );

  function connectSse() {
    if (disposed || typeof EventSource === 'undefined') return;
    es?.close();
    es = new EventSource('/api/dev/ui-events');
    es.addEventListener('hello', (e) => {
      try {
        const info = JSON.parse(e.data);
        const prevBoot = state.bootId;
        state.connected = true;
        state.bootId = info.boot_id || state.bootId;
        state.gen = Math.max(state.gen, Number(info.gen) || 0);
        emitStatus();
        // If sc-server restarted under our feet, hot-refresh CSS & JS cleanly without losing session.
        if (prevBoot && state.bootId && prevBoot !== state.bootId) {
          processEvent({
            gen: Math.max(state.gen + 1, Date.now()),
            boot_id: state.bootId,
            kind: 'js',
            has_css: true,
            has_js: true,
            has_asset: false,
            files: ['server-restarted'],
          });
        }
      } catch {}
    });
    es.addEventListener('reload', (e) => {
      try {
        const ev = JSON.parse(e.data);
        processEvent(ev);
      } catch {}
    });
    es.onerror = () => {
      state.connected = false;
      emitStatus();
    };
  }

  const controller = {
    status: () => emitStatus(),
    pause() {
      state.paused = true;
      emitStatus();
    },
    resume() {
      state.paused = false;
      emitStatus();
      flushIfReady();
    },
    togglePause() {
      if (state.paused) this.resume();
      else this.pause();
      return state.paused;
    },
    reloadNow(kind = 'js') {
      const nextGen = Math.max(state.gen + 1, Date.now());
      return processEvent({
        gen: nextGen,
        boot_id: state.bootId || 'manual',
        kind,
        has_css: true,
        has_js: kind === 'js',
        has_asset: false,
        files: [],
      });
    },
    dispose() {
      disposed = true;
      es?.close();
      es = null;
      if (window.__SC_HMR__ === controller) delete window.__SC_HMR__;
    },
  };

  signal?.addEventListener('abort', () => controller.dispose(), { once: true });

  // Probe server capability silently so static/Tauri/production builds emit zero console errors.
  fetch('/api/dev/ui-status', { cache: 'no-store' })
    .then((r) => (r.ok ? r.json() : null))
    .then((info) => {
      if (disposed || !info?.enabled) return;
      state.enabled = true;
      state.bootId = info.boot_id || null;
      state.gen = Number(info.gen) || 0;
      window.__SC_HMR__ = controller;
      emitStatus();
      connectSse();
    })
    .catch(() => {});

  return controller;
}
