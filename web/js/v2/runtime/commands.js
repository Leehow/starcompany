const dependencies = {
  'order.quote': ['month', 'markets', 'corp'],
  offer: ['day', 'fiscal'],
  'ship_deck.preview': ['patent_ecosystem'],
  'ship_layout.preview': ['corp'],
  'ship_refit.preview': ['day', 'military', 'corp'],
  'component.preview': ['corp'],
  'blueprint.preview': ['corp'],
  'wargear.preview': ['military', 'corp'],
  'society.preview': ['society'],
  explain: [
    'markets',
    'patent_ecosystem',
    'day',
    'hud_pulse',
    'governance',
    'society',
    'regime_and_parliament',
    'polities',
    'galaxy',
    'fiscal',
    'corp',
    'contracts',
    'military',
  ],
};

export function createCommands(store, send, notify) {
  const scope = store.scope;
  const pending = new Map(),
    previews = new Map();
  let next = Date.now() * 100,
    last = 'idle',
    disposed = false;
  function finish(nonce, state, receipt) {
    const entry = pending.get(nonce);
    if (!entry) return;
    clearTimeout(entry.timeout);
    pending.delete(nonce);
    last = state;
    if (state === 'unknown') notify('指令结果未知，请核对最新快照后再决定是否提交。', 'err');
    else entry.done?.(receipt);
  }
  // A daily Corp patch can be just material_gaps.last_checked_day. Compare the
  // projected inputs only while a quote is open, never the PO or flight histories.
  let yardVersion, yardStamp;
  function yardInputs() {
    const version = store.version('corp');
    if (yardVersion !== version) {
      yardVersion = version;
      const c = store.view?.corp;
      yardStamp = !c?.shipyard_jobs ? version : JSON.stringify([
        c.id, c.host_polity_id, c.hq_system_id, c.cash, c.stocks, c.unsold_hulls, c.receivership_active,
        c.workforce_eff_bp, c.overtime_shift, c.assembly_yards, c.workshops, c.workshop_tasks,
        c.blueprints?.map(b => [b.id, b.built_count, b.prototype_tested, b.estimated_cost]),
        c.shipyard_jobs.map(j => [j.id, j.blueprint_id, j.yard_scale, j.milestone_schedule?.in_layup_mooring,
          j.materials_due, j.material_gaps?.map(g => [g.resource_id, g.gap_qty])]),
      ]);
    }
    return yardStamp;
  }
  function stamp(name) {
    return ['lua_revision', 'snapshot', ...dependencies[name]]
      .map((k) => name === 'order.quote' && k === 'corp' ? yardInputs() : store.version(k)).join(':');
  }
  function fresh(ticket) {
    return (
      !!ticket &&
      !disposed &&
      store.scope === scope &&
      previews.get(ticket.key) === ticket &&
      !ticket.controller.signal.aborted &&
      ticket.stamp === stamp(ticket.name)
    );
  }
  function begin(name, key = name) {
    const previous = previews.get(key);
    previous?.controller.abort();
    const ticket = {
      name,
      key,
      stamp: stamp(name),
      draftRev: (previous?.draftRev || 0) + 1,
      controller: new AbortController(),
    };
    previews.set(key, ticket);
    return ticket;
  }
  return {
    get state() {
      return pending.size ? 'pending' : last;
    },
    submit(cmd, done) {
      if (disposed || store.scope !== scope || !store.view) return false;
      const nonce = next++;
      if (!send({ type: 'cmd', nonce, target_day: null, cmd })) return false;
      pending.set(nonce, { done, timeout: setTimeout(() => finish(nonce, 'unknown'), 15000) });
      return true;
    },
    ack(r) {
      finish(r.nonce, r.ok ? 'accepted' : 'rejected', r);
    },
    begin,
    fresh,
    stamp,
    invalidate() {
      for (const t of previews.values()) if (!fresh(t)) t.controller.abort();
    },
    cancel(key) {
      previews.get(key)?.controller.abort();
    },
    async request(url, options, channel) {
      if (disposed || scope !== store.scope) throw new DOMException('会话已结束', 'AbortError');
      const name = url.split('/').pop();
      const ticket = begin(name, channel || name);
      const response = await fetch(url, { ...options, signal: ticket.controller.signal });
      return {
        ok: response.ok,
        status: response.status,
        ticket,
        fresh: () => fresh(ticket),
        async json() {
          const result = await response.json();
          if (!fresh(ticket)) throw new DOMException('依赖已更新，请重新预演', 'AbortError');
          return result;
        },
      };
    },
    dispose() {
      disposed = true;
      for (const n of pending.keys()) finish(n, 'unknown');
      for (const t of previews.values()) t.controller.abort();
      previews.clear();
    },
  };
}
