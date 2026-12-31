// Hot-swappable V2 UI entry boundary.
// Persistent runtime kernel (`v2_client.js`, `store.js`, `commands.js`, `hot_reload.js`)
// stays alive across hot reloads and dynamically imports this module with `?hmr=<gen>`.
export { createLobby } from './lobby.js';
export { commandShell } from './command_shell.js';
export { esc as escapeHtml } from '../ui/primitives.js';
export { morphHtml, resetMorphCache } from '../../dom_morph.js';
