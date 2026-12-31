export const isEditableTarget = (target) =>
  !!target?.closest?.('input,textarea,select,[contenteditable]:not([contenteditable=false]),[role=textbox]');
export function workspace(role, initialState = null) {
  const s = {
    domain: null,
    subtabByDomain: {},
    focus: null,
    lens: null,
    history: [],
    historyIdx: -1,
    drawer: null,
    rightCollapsed: false,
    viewport: { mapCam: null, deckLayer: 0 },
    workContext: {},
  };
  function navigate({ domain, subtab, focus = null, lens = null }, record = true) {
    subtab ||= s.subtabByDomain[domain] || defaults[domain];
    const route = { domain, subtab, focus, lens };
    if (record && JSON.stringify(s.history[s.historyIdx]) !== JSON.stringify(route)) {
      s.history.splice(++s.historyIdx, Infinity, route);
      if (s.history.length > 100) {
        s.history.shift();
        s.historyIdx--;
      }
    }
    const studio =
      domain === 'ship_studio' || (domain === 'warroom' && subtab === 'refit') || lens === 'surface';
    if (
      studio !==
      (s.domain === 'ship_studio' ||
        (s.domain === 'warroom' && s.subtabByDomain.warroom === 'refit') ||
        s.lens === 'surface')
    )
      s.rightCollapsed = studio;
    s.subtabByDomain[domain] = subtab;
    Object.assign(s, { domain, focus, lens });
  }
  const defaults = {
    territory: 'map',
    court: 'inner',
    doctrine: 'ideology',
    warroom: 'fleet',
    diplomacy: 'diplomacy',
    finance: role === 'lord' ? 'fiscal' : 'filings',
    starmap: 'routes',
    engineering: 'focus',
    ship_studio: 'blueprints',
    production: 'assembly_slipways',
    contracts: 'orders',
  };
  if (initialState && initialState.domain && Object.hasOwn(defaults, initialState.domain)) {
    s.domain = initialState.domain;
    s.subtabByDomain = { ...(initialState.subtabByDomain || {}) };
    if (!s.subtabByDomain[s.domain]) s.subtabByDomain[s.domain] = defaults[s.domain];
    s.focus = initialState.focus ? { ...initialState.focus } : null;
    s.lens = initialState.lens ?? null;
    s.history = Array.isArray(initialState.history)
      ? initialState.history.map((r) => ({ ...r, focus: r.focus ? { ...r.focus } : null }))
      : [{ domain: s.domain, subtab: s.subtabByDomain[s.domain], focus: s.focus, lens: s.lens }];
    s.historyIdx = Number.isInteger(initialState.historyIdx)
      ? Math.max(0, Math.min(s.history.length - 1, initialState.historyIdx))
      : s.history.length - 1;
    s.drawer = initialState.drawer ?? null;
    s.rightCollapsed = Boolean(initialState.rightCollapsed);
    s.viewport = {
      mapCam: initialState.viewport?.mapCam ? { ...initialState.viewport.mapCam } : null,
      deckLayer: Number.isFinite(initialState.viewport?.deckLayer) ? initialState.viewport.deckLayer : 0,
    };
    s.workContext = { ...(initialState.workContext || {}) };
  } else {
    navigate({ domain: role === 'lord' ? 'territory' : 'starmap' });
  }
  function travel(step) {
    const r = s.history[s.historyIdx + step];
    if (r) {
      s.historyIdx += step;
      navigate(r, false);
    }
  }
  function capture() {
    return {
      domain: s.domain,
      subtabByDomain: { ...s.subtabByDomain },
      focus: s.focus ? { ...s.focus } : null,
      lens: s.lens,
      history: s.history.map((r) => ({ ...r, focus: r.focus ? { ...r.focus } : null })),
      historyIdx: s.historyIdx,
      drawer: s.drawer,
      rightCollapsed: s.rightCollapsed,
      viewport: {
        mapCam: s.viewport.mapCam ? { ...s.viewport.mapCam } : null,
        deckLayer: s.viewport.deckLayer,
      },
      workContext: { ...s.workContext },
    };
  }
  return { s, navigate, travel, capture };
}
export function shortcuts(signal, action) {
  window.addEventListener(
    'keydown',
    (e) => {
      if (
        e.isComposing ||
        e.repeat ||
        e.defaultPrevented ||
        e.altKey ||
        e.ctrlKey ||
        e.metaKey ||
        isEditableTarget(e.target)
      )
        return;
      if (e.key === ' ' && e.target.closest?.('button,summary,a')) return;
      const key = { '[': 'prev', ']': 'next', '\\': 'collapse', ' ': 'pause', Escape: 'escape' }[e.key];
      if (key || /^[1-5]$/.test(e.key)) {
        e.preventDefault();
        action(key || 'speed', Number(e.key));
      }
    },
    { signal },
  );
}
