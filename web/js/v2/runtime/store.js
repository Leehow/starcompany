export class SeatStore {
  sessionEpoch = 0;
  sectionVersions = new Map();
  reset(roomId, seat) {
    this.scope = Object.freeze({ roomId, seat, sessionEpoch: ++this.sessionEpoch });
    this.clockIntent = null;
    this.view = null;
    this.rev = 0;
    this.clock = { paused: true, effective_speed: 1 };
    this.sectionVersions.clear();
    return this.scope;
  }
  vote(send, speed) {
    const seat = this.scope.seat;
    const desiredSpeed = speed ?? this.clockIntent?.desiredSpeed ?? this.clock[seat + '_want_speed'] ?? 1;
    const paused = this.clockIntent?.desiredPaused ?? this.clock[seat + '_want_paused'] ?? this.clock.paused;
    const desiredPaused = speed == null ? !paused : paused;
    if (!send({ type: 'clock_vote', paused: desiredPaused, speed: desiredSpeed })) return false;
    this.clockIntent = { desiredSpeed, desiredPaused };
    this.bump('clock');
    return true;
  }
  bump(key) {
    this.sectionVersions.set(key, this.version(key) + 1);
  }
  version(key) {
    return this.sectionVersions.get(key) ?? 0;
  }
  // Called synchronously by onmessage. A gap requires a full snapshot.
  consume(scope, m, onEvent = () => {}) {
    if (scope !== this.scope) return false;
    if (m.type === 'snapshot') {
      if (m.view.room_id !== scope.roomId || m.view.seat.kind !== scope.seat) return false;
      this.view = m.view;
      this.rev = m.rev;
      for (const key of new Set([...this.sectionVersions.keys(), ...Object.keys(m.view), 'snapshot']))
        this.bump(key);
    } else if (m.type === 'patch') {
      if (!this.view || m.base_rev !== this.rev || m.to_rev <= this.rev) return false;
      const sections = m.sections ?? {};
      const day = m.day ?? this.view.day;
      const dirty = new Set([...(m.dirty_sections || []), ...Object.keys(sections)]);
      const dayChanged = day !== this.view.day;
      if (dayChanged) dirty.add('day');
      // Clock patches carry the month on every tick.
      if (sections.month === this.view.month) dirty.delete('month');
      this.view = { ...this.view, ...sections, day, date: m.date ?? this.view.date, view_hash: m.view_hash };
      this.rev = m.to_rev;
      for (const key of dirty) if (key !== 'day' || dayChanged) this.bump(key);
    } else if (m.type === 'lua_reloaded') this.bump('lua_revision');
    if (m.clock) {
      this.clock = { ...m.clock, day: m.day ?? this.view?.day, date: m.date ?? this.view?.date };
      const seat = scope.seat;
      const intent = this.clockIntent;
      // Earlier votes and the other seat's broadcasts can arrive before our final echo.
      if (intent) {
        const speedReached = this.clock[seat + '_want_speed'] === intent.desiredSpeed;
        const pauseReached = this.clock[seat + '_want_paused'] === intent.desiredPaused;
        const leaseExpired = intent.desiredPaused && this.clock.mode === 'timed_lease' &&
          this.clock[seat + '_pause_lease_secs'] === 0;
        if (m.type === 'snapshot' || (speedReached && (pauseReached || leaseExpired))) this.clockIntent = null;
      }
      this.bump('clock');
    }
    for (const event of m.events || []) onEvent(event);
    this.bump('frame');
    return true;
  }
}
