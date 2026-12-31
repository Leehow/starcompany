export function createScheduler(store) {
  const consumers = new Set();
  let timer,
    frame,
    disposed = false;
  function flush() {
    if (disposed) return;
    clearTimeout(timer);
    cancelAnimationFrame(frame);
    timer = frame = undefined;
    let wait = Infinity;
    for (const c of consumers) {
      if (!c.visible()) continue;
      const versions = c.deps.map((key) => store.version(key));
      if (versions.every((v, i) => c.lastRenderedVersions.get(c.deps[i]) === v)) continue;
      const now = performance.now();
      const interval = c.tier && store.clock.effective_speed >= 4 && !store.clock.paused ? 100 : 0;
      const left = c.last + interval - now;
      if (left > 0) {
        wait = Math.min(wait, left);
        continue;
      }
      try {
        if (c.draw() === false) continue;
        c.last = now;
        c.deps.forEach((key, i) => c.lastRenderedVersions.set(key, versions[i]));
      } catch (error) {
        console.error(error);
      }
    }
    if (Number.isFinite(wait)) timer = setTimeout(flush, Math.ceil(wait));
  }
  function resume() {
    for (const c of consumers) c.last = -Infinity;
    flush();
  }
  document.addEventListener('visibilitychange', resume);
  return {
    register(deps, draw, tier = 1, visible = () => true) {
      const c = { deps, draw, tier, visible, last: -Infinity, lastRenderedVersions: new Map() };
      consumers.add(c);
      return () => consumers.delete(c);
    },
    notifyChanged() {
      if (frame == null) frame = requestAnimationFrame(flush);
      if (timer == null) timer = setTimeout(flush, 100);
    },
    resume,
    dispose() {
      disposed = true;
      consumers.clear();
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      document.removeEventListener('visibilitychange', resume);
    },
  };
}
