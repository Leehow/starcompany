/**
 * StarCompany V2 · Space Lord 6-Step Guided Tutorial Overlay
 * ------------------------------------------------------------------------
 * Architecture Invariant:
 *   ZERO tutorial completion calculation in JS!
 *   Every step's `done`, `current_step`, `all_core_done`, and `reward_claimed`
 *   state is authoritatively evaluated & persisted in Rust (`SeatView.lord_tutorial`).
 *   This module is a pure Imperial Spotlight + Coach Card presentation layer.
 */

import { morphHtml } from './dom_morph.js';

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function isVisible(node) {
  if (!node) return false;
  const st = window.getComputedStyle(node);
  if (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) === 0) return false;
  const r = node.getBoundingClientRect();
  return r.width > 4 && r.height > 4;
}

function pickTarget(selectors) {
  for (const sel of selectors) {
    if (!sel) continue;
    for (const el of document.querySelectorAll(sel)) {
      if (isVisible(el)) return el;
    }
  }
  return null;
}

const STEP_SELECTORS = {
  survey_frontier: ['[data-cmd="survey_system"]', '[data-lord-map-canvas]', '[data-lord-dock] [data-tab="map"]'],
  claim_and_colonize: ['[data-settle-submit]', '[data-cmd="colonize_planet"]', '[data-cmd="claim_system"]', '[data-lord-map-canvas]', '[data-lord-dock] [data-tab="map"]'],
  fiscal_and_concession: ['[data-sector-tax]', '[data-city-tax]', '[data-subsidize-firm]', '[data-lord-dock] [data-tab="finance"]'],
  charter_and_rfq: ['[data-form-rfq] button[type="submit"]', '[data-lord-dock] [data-tab="warroom"]'],
  warroom_sortie: ['[data-form-draft][data-draft-ready="1"] button[type="submit"]', '[data-action="move-fleet-inline"]', '[data-lord-dock] [data-tab="warroom"]'],
  court_graduation: ['[data-lord-dock] [data-tab="council"]', '.v2-chamber-stage', '.v2-imp-hero'],
};

const TAB_LABELS = {
  map: '星图疆域', planets: '行星建设', council: '皇家议事厅', ideology: '主体思想',
  warroom: '军务战区', diplomacy: '列强外交', finance: '财政物价',
};

export function createLordTutorialOverlay(mountRoot, { sendCmd, getActiveTab, setTab, focusSurveyTarget, focusColonizeTarget } = {}) {
  const spotEl = document.createElement('div');
  spotEl.className = 'v2-tut-spotlight';
  spotEl.hidden = true;

  const coachEl = document.createElement('aside');
  coachEl.className = 'v2-tut-coach';
  coachEl.setAttribute('aria-label', '太空领主新手教学引导');
  coachEl.hidden = true;

  mountRoot.appendChild(spotEl);
  mountRoot.appendChild(coachEl);

  let destroyed = false;
  let expandedList = false;
  let lastView = null;
  let posRaf = 0;

  function hide() {
    spotEl.hidden = true;
    coachEl.hidden = true;
  }

  function updateSpotlight(stepId, targetTab) {
    if (destroyed || coachEl.hidden) {
      spotEl.hidden = true;
      return;
    }
    const curTab = getActiveTab?.();
    const selectors = curTab !== targetTab
      ? [`[data-lord-dock] [data-tab="${targetTab}"]`]
      : (STEP_SELECTORS[stepId] || []);
    const target = pickTarget(selectors);
    if (!target) {
      spotEl.hidden = true;
      return;
    }
    const r = target.getBoundingClientRect();
    const pad = 5;
    spotEl.hidden = false;
    spotEl.style.left = `${Math.max(4, r.left - pad)}px`;
    spotEl.style.top = `${Math.max(4, r.top - pad)}px`;
    spotEl.style.width = `${Math.min(window.innerWidth - 8, r.width + pad * 2)}px`;
    spotEl.style.height = `${Math.min(window.innerHeight - 8, r.height + pad * 2)}px`;

    // Smart anti-overlap positioning: never block the right-hand Map Dossier or bottom-right submit buttons!
    const coachRect = coachEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const cw = coachRect.width || 410;
    const ch = coachRect.height || 180;
    const brBox = { left: vw - cw - 20, top: vh - ch - 20, right: vw - 20, bottom: vh - 20 };
    const overlapsTarget = !(
      brBox.right < r.left - 8 ||
      brBox.left > r.right + 8 ||
      brBox.bottom < r.top - 8 ||
      brBox.top > r.bottom + 8
    );
    if (curTab === 'map' || overlapsTarget) {
      coachEl.style.left = '94px';
      coachEl.style.right = 'auto';
      coachEl.style.bottom = curTab === 'map' ? '50px' : '20px';
    } else {
      coachEl.style.left = 'auto';
      coachEl.style.right = '20px';
      coachEl.style.bottom = '20px';
    }
  }

  function render(view) {
    if (destroyed) return;
    lastView = view;
    const tut = view?.lord_tutorial;
    if (!tut || !tut.active || !Array.isArray(tut.steps) || tut.steps.length === 0) {
      hide();
      return;
    }

    const total = tut.steps.length;
    const idx = Math.max(0, Math.min(total - 1, Number(tut.current_step || 0)));
    const step = tut.steps[idx];
    const cur = step.target_tab === 'society' ? { ...step, target_tab: 'ideology' } : step;
    const doneCount = tut.steps.filter((s) => s.done).length;
    const curTab = getActiveTab?.();
    const targetSub = { fiscal_and_concession: 'fiscal', charter_and_rfq: 'procurement',
      warroom_sortie: 'army', court_graduation: 'outer' }[cur.id];
    const needJumpTab = cur.target_tab && (curTab !== cur.target_tab ||
      (targetSub && !mountRoot.querySelector(`[data-lord-subtab="${targetSub}"].is-active`)));

    let extraActionHtml = '';
    if (needJumpTab) {
      extraActionHtml = `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-tut-jump="${escapeHtml(cur.target_tab)}" data-tut-step="${escapeHtml(cur.id)}">前往「${escapeHtml(TAB_LABELS[cur.target_tab] || cur.target_tab)}」→</button>`;
    } else if (cur.id === 'survey_frontier') {
      extraActionHtml = `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-tut-focus-survey>🔭 定位最近待勘探星系</button>`;
    } else if (cur.id === 'claim_and_colonize') {
      extraActionHtml = `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-tut-focus-colonize>🌍 定位可殖民宜居星</button>`;
    } else if (cur.id === 'court_graduation') {
      if (tut.all_core_done && !tut.reward_claimed) {
        extraActionHtml = `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-tut-claim>👑 领悟治道 · 领取 +500 国库嘉奖</button>`;
      } else if (!cur.done) {
        extraActionHtml = `<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-tut-mark-court>✓ 已阅御前治道</button>`;
      }
    }

    coachEl.hidden = false;
    morphHtml(coachEl, `
      <div class="v2-tut-head">
        <div>
          <span class="v2-wax-seal" style="font-size:10px;padding:2px 8px">👑 领主教学 · 第 ${idx + 1}/${total} 步</span>
          <strong class="v2-serif" style="display:block;font-size:15px;color:#f6e3b4;margin-top:5px">${escapeHtml(cur.title)}</strong>
        </div>
        <div class="v2-row" style="gap:4px">
          <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-tut-toggle-list title="展开/收起全流程清单">${expandedList ? '收起' : `进度 ${doneCount}/${total}`}</button>
          <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-tut-skip title="隐藏或跳过领主新手教学">跳过</button>
        </div>
      </div>
      <div class="v2-bar" style="height:5px;margin:7px 0 9px"><div class="v2-bar-fill is-gold" style="width:${Math.round((doneCount / total) * 100)}%"></div></div>
      <p style="margin:0 0 10px;font-size:12.5px;line-height:1.5;color:#e8dfc8">${escapeHtml(cur.hint)}</p>
      ${expandedList ? `
        <div class="v2-tut-checklist">
          ${tut.steps.map((s, i) => `
            <button type="button" class="v2-tut-step-row ${s.done ? 'is-done' : i === idx ? 'is-now' : ''}" data-tut-jump="${escapeHtml(s.target_tab)}" data-tut-step="${escapeHtml(s.id)}">
              <span>${s.done ? '✓' : `${i + 1}.`}</span>
              <span style="flex:1;text-align:left">${escapeHtml(s.title)}</span>
              <small class="v2-muted">${escapeHtml(TAB_LABELS[s.target_tab] || s.target_tab)}</small>
            </button>
          `).join('')}
        </div>
      ` : ''}
      <div class="v2-between" style="gap:8px;margin-top:4px">
        <span class="v2-muted" style="font-size:11px">随时可在顶栏「切公司」双开体验，或开启 AI 托管</span>
        <div class="v2-row" style="gap:6px">
          ${extraActionHtml}
          ${tut.all_core_done && cur.id !== 'court_graduation' && !tut.reward_claimed ? '<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-tut-claim>👑 领取 +500 嘉奖</button>' : ''}
        </div>
      </div>
    `);

    if (posRaf) cancelAnimationFrame(posRaf);
    updateSpotlight(cur.id, cur.target_tab);
    posRaf = requestAnimationFrame(() => {
      posRaf = 0;
      updateSpotlight(cur.id, cur.target_tab);
    });
  }

  coachEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button');
    if (!btn) return;
    if (btn.dataset.tutToggleList !== undefined) {
      expandedList = !expandedList;
      if (lastView) render(lastView);
      return;
    }
    if (btn.dataset.tutSkip !== undefined) {
      sendCmd?.({ type: 'update_lord_tutorial', skipped: true, active: false, mark_court_visited: false, claim_reward: false });
      return;
    }
    if (btn.dataset.tutJump) {
      setTab?.(btn.dataset.tutJump, btn.dataset.tutStep);
      return;
    }
    if (btn.dataset.tutFocusSurvey !== undefined) {
      focusSurveyTarget?.();
      return;
    }
    if (btn.dataset.tutFocusColonize !== undefined) {
      focusColonizeTarget?.();
      return;
    }
    if (btn.dataset.tutMarkCourt !== undefined) {
      sendCmd?.({ type: 'update_lord_tutorial', mark_court_visited: true, claim_reward: false });
      return;
    }
    if (btn.dataset.tutClaim !== undefined) {
      sendCmd?.({ type: 'update_lord_tutorial', mark_court_visited: true, claim_reward: true });
    }
  });

  const onResize = () => {
    if (lastView?.lord_tutorial?.active) render(lastView);
  };
  window.addEventListener('resize', onResize);

  return {
    render,
    destroy() {
      destroyed = true;
      if (posRaf) cancelAnimationFrame(posRaf);
      window.removeEventListener('resize', onResize);
      spotEl.remove();
      coachEl.remove();
    },
  };
}
