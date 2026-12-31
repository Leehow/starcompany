import { post } from '../ui/desk.js';

// One lane per editor instance. Keep its envelope independent of the visible DOM.
export function previewLane({ commands, auth, signal }, endpoint, entityId, draw) {
  const scope = auth.scope;
  const key = JSON.stringify([endpoint, entityId, scope.sessionEpoch]);
  let draftRev = 0,
    controller,
    reply,
    error = '',
    pending = false;
  const state = {
    get result() {
      return reply?.fresh() ? reply.data : null;
    },
    get pending() {
      return pending;
    },
    get error() {
      return error;
    },
    get draftRev() {
      return draftRev;
    },
    cancel() {
      ++draftRev;
      commands.cancel(key);
      pending = false;
      reply = null;
    },
    async run(payload, accept) {
      const rev = ++draftRev;
      pending = true;
      error = '';
      reply = null;
      draw();
      try {
        const res = await commands.request('/api/v2/' + endpoint, post(auth, payload), key);
        const data = await res.json();
        if (rev !== draftRev || signal.aborted || scope !== auth.scope || !res.fresh()) return;
        if (!res.ok || data.ok === false) throw Error(data.error_zh || data.error?.message || '验算未完成');
        reply = { data, fresh: res.fresh };
        accept?.(data);
        controller = res.ticket.controller;
        controller.signal.addEventListener(
          'abort',
          () => {
            if (!signal.aborted && rev === draftRev) {
              reply = null;
              error = '条件已变，请重新验算。';
              draw();
            }
          },
          { once: true },
        );
      } catch (e) {
        if (rev === draftRev) error = e.name === 'AbortError' ? '条件已变，请重新验算。' : e.message;
      } finally {
        if (rev === draftRev && !signal.aborted) {
          pending = false;
          draw();
        }
      }
    },
  };
  signal.addEventListener('abort', state.cancel, { once: true });
  return state;
}
