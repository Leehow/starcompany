/**
 * Dual-target transport bridge for StarCompany:
 * - Tauri 2 desktop (`withGlobalTauri: true`): calls Rust `dispatch` IPC directly.
 * - Web browser (`sc-server`): calls HTTP `POST /api/:method`.
 */

export function runtimeMode() {
  if (typeof window !== 'undefined' && (window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__?.invoke)) {
    return 'tauri';
  }
  return 'web';
}

export async function rpc(method, params = {}) {
  if (runtimeMode() === 'tauri') {
    const invoke = window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__?.invoke;
    try {
      return await invoke('dispatch', { method, params });
    } catch (err) {
      const msg = typeof err === 'string' ? err : err?.message || JSON.stringify(err);
      throw new Error(msg);
    }
  }

  const response = await fetch(`/api/${encodeURIComponent(method)}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(params ?? {}),
    cache: 'no-store',
  });
  const payload = await response.json().catch(() => ({}));
  if (!response.ok || payload?.error) {
    throw new Error(payload?.error?.message || payload?.error || `请求失败 (${response.status})`);
  }
  return payload;
}
