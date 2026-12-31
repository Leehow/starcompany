import { morphHtml } from '../../dom_morph.js';
import {
  createSocietyUiState,
  renderLordCouncilTabHtml,
  syncCouncilPreview,
  handleLordSocietyUiClick,
  handleLordSocietyInput,
} from '../../lord_society_ui.js';
import { court, courtTabs } from './court.js';
import { doctrine, doctrineTabs } from './doctrine.js';
import { diplomacy, diplomacyTabs } from './diplomacy.js';
import { fromTab } from '../shell/tutorial_bridge.js';

export const politicalTabs = { court: courtTabs, doctrine: doctrineTabs, diplomacy: diplomacyTabs };
export function statecraft(host, env) {
  const { signal, go, s, sendCmd, getView, auth, draw } = env;
  const uiState = createSocietyUiState();
  const ctx = {
    uiState,
    sendCmd,
    getView,
    getRoomAuth: () => auth,
    openAcademy() {
      if (s.domain === 'doctrine' && s.subtabByDomain.doctrine === 'academy') return false;
      go({ domain: 'doctrine', subtab: 'academy' });
      return true;
    },
    openCouncil: () => go({ domain: 'court', subtab: 'inner' }),
    rerender: draw,
  };
  signal.addEventListener(
    'abort',
    () => {
      uiState.destroyed = true;
    },
    { once: true },
  );
  morphHtml(host, '<div class="court"></div><div class="doctrine"></div><div class="diplomacy"></div>');
  // Both routes present the same chamber. Move it intact so SVG definitions,
  // charter drafts and keyboard actions have exactly one owner per session.
  const chamber = document.createElement('section');
  const pages = Object.entries({ court, doctrine, diplomacy }).map(([id, create]) => {
    const el = host.querySelector('.' + id);
    return { id, el, render: create(el, env, ctx) };
  });
  host.addEventListener(
    'input',
    (e) => {
      if (e.target.matches('[data-soc-field]')) handleLordSocietyInput(e.target, ctx);
    },
    { signal },
  );
  host.addEventListener(
    'click',
    (e) => {
      const b = e.target.closest('button,[data-soc]');
      if (!b) return;
      if (b.dataset.command) sendCmd(JSON.parse(b.dataset.command));
      else if (b.dataset.jumpTab) go(fromTab('lord', b.dataset.jumpTab, b.dataset.jumpSection));
      else handleLordSocietyUiClick(b, b.closest('.court,.doctrine,.diplomacy'), ctx);
    },
    { signal },
  );
  return (v, sub) => {
    host.hidden = !politicalTabs[s.domain];
    for (const { id, el, render } of pages) {
      el.hidden = id !== s.domain;
      if (!el.hidden) {
        render(v, sub);
        if ((id === 'court' && sub === 'inner') || (id === 'doctrine' && sub === 'horizon')) {
          const mount = el.querySelector('[data-chamber]');
          if (chamber.parentElement !== mount) mount.append(chamber);
          chamber.hidden = false;
          syncCouncilPreview(v, ctx);
          morphHtml(chamber, renderLordCouncilTabHtml(v, uiState));
        } else chamber.hidden = true;
      }
    }
  };
}
