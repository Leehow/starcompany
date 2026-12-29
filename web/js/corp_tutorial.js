/**
 * StarCompany V2.3 · Chartered MegaCorp 6-Step Guided Chief-Engineer Tutorial Overlay
 * -----------------------------------------------------------------------------------
 * Architecture Invariant:
 *   ZERO tutorial completion calculation in JS!
 *   Every step's `done`, `current_step`, `all_core_done`, and `reward_claimed`
 *   state is authoritatively evaluated & persisted in Rust (`SeatView.corp.tutorial`).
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
  science_budget: ['[data-form-patent-frontiers] button[type="submit"]', '[data-form-science-budget] button[type="submit"]', '[data-corp-dock] [data-tab="rd_design"]'],
  prototype_bench: ['[data-form-proto-design] button[type="submit"]', '[data-bench-test]', '[data-corp-subtab="laws_bench"]', '[data-corp-dock] [data-tab="rd_design"]'],
  modular_blueprint: ['[data-lego-save-btn]', '[data-form-lego-blueprint] button[type="submit"]', '[data-form-blueprint] button[type="submit"]', '[data-corp-dock] [data-tab="rd_design"]'],
  workshop_supply: ['[data-form-workshop-line] button[type="submit"]', '[data-upgrade-ws]', '[data-corp-subtab="component_workshops"]', '[data-corp-dock] [data-tab="shipyard"]'],
  drydock_launch: ['[data-confirm-jit-build]', '[data-build-ship]:not([disabled])', '[data-open-quote]', '[data-form-quote] button[type="submit"]', '[data-corp-dock] [data-tab="shipyard"]'],
  patent_or_mine: ['[data-file-patent]', '[data-form-bid] button[type="submit"]', '[data-corp-subtab="patents_vendors"]', '[data-corp-dock] [data-tab="starmap"]'],
};

const TAB_LABELS = {
  starmap: '星区商路', rd_design: '研发蓝图', shipyard: '船厂产线', orders: '订单展厅',
  supply: '产业并购', finance: '物价财报',
};

export function createCorpTutorialOverlay(mountRoot, { sendCmd, getActiveTab, setTab } = {}) {
  const layerEl = document.createElement('div');
  layerEl.className = 'v2-corp-tut-layer';
  layerEl.style.cssText = 'position:fixed;inset:0;z-index:40;pointer-events:none;';

  const spotEl = document.createElement('div');
  spotEl.className = 'v2-corp-tut-spot';
  spotEl.style.cssText = 'position:fixed;z-index:39;pointer-events:none;';
  spotEl.hidden = true;

  const coachEl = document.createElement('aside');
  coachEl.className = 'v2-corp-tut-coach';
  coachEl.setAttribute('aria-label', '国家垄断公司总师新手引导');
  coachEl.style.cssText =
    'position:fixed;right:18px;bottom:18px;left:auto;top:auto;max-width:340px;width:max-content;z-index:40;pointer-events:none;padding:0;background:transparent;border:0;box-shadow:none;';
  coachEl.hidden = true;

  layerEl.appendChild(coachEl);
  mountRoot.appendChild(spotEl);
  mountRoot.appendChild(layerEl);

  let destroyed = false;
  let expandedList = false;
  let minimized = false;
  let wasActive = false;
  let lastView = null;
  let posRaf = 0;

  function hide() {
    spotEl.hidden = true;
    coachEl.hidden = true;
    layerEl.hidden = true;
  }

  function updateSpotlight(stepId, targetTab) {
    if (destroyed || coachEl.hidden || minimized) {
      spotEl.hidden = true;
      return;
    }
    const curTab = getActiveTab?.();
    const selectors = curTab !== targetTab
      ? [`[data-corp-dock] [data-tab="${targetTab}"]`]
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

    // Smart anti-overlap docking: move to bottom-left beside the dock if bottom-right would cover forms/save/expand buttons!
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const cw = coachEl.getBoundingClientRect().width || 330;
    const ch = coachEl.getBoundingClientRect().height || 165;
    const brBox = { left: vw - cw - 18, top: vh - ch - 18, right: vw - 18, bottom: vh - 18 };
    const overlapsTarget = !(
      brBox.right < r.left - 8 ||
      brBox.left > r.right + 8 ||
      brBox.bottom < r.top - 8 ||
      brBox.top > r.bottom + 8
    );
    const rightHeavyTab = ['rd_design', 'shipyard', 'finance'].includes(curTab);
    if (overlapsTarget || rightHeavyTab) {
      coachEl.style.left = '96px';
      coachEl.style.right = 'auto';
      coachEl.style.bottom = '16px';
    } else {
      coachEl.style.left = 'auto';
      coachEl.style.right = '18px';
      coachEl.style.bottom = '16px';
    }
  }

  function render(view) {
    if (destroyed) return;
    lastView = view;
    const tut = view?.corp?.tutorial;
    if (!tut || !tut.active || !Array.isArray(tut.steps) || tut.steps.length === 0) {
      wasActive = false;
      hide();
      return;
    }
    if (!wasActive) {
      minimized = false;
    }
    wasActive = true;

    const total = tut.steps.length;
    const idx = Math.max(0, Math.min(total - 1, Number(tut.current_step || 0)));
    const cur = tut.steps[idx];
    const doneCount = tut.steps.filter((s) => s.done).length;
    const curTab = getActiveTab?.();
    const targetSub = { science_budget: 'patents_vendors', prototype_bench: 'laws_bench', modular_blueprint: 'blueprints',
      workshop_supply: 'component_workshops', drydock_launch: 'assembly_slipways', patent_or_mine: 'mines' }[cur.id];
    const needJump = cur.target_tab && (curTab !== cur.target_tab ||
      (targetSub && !mountRoot.querySelector(`[data-corp-subtab="${targetSub}"].is-active`)));

    layerEl.hidden = false;
    coachEl.hidden = false;

    if (minimized) {
      spotEl.hidden = true;
      coachEl.style.left = 'auto';
      coachEl.style.right = '18px';
      coachEl.style.bottom = '16px';
      morphHtml(
        coachEl,
        `<button type="button" class="v2-corp-tut-min-pill" style="pointer-events:auto" data-ctut-expand title="点击展开总师新手引导">
          <span>🎓 引导 (步 ${idx + 1}/${total})</span>
        </button>`,
      );
      return;
    }

    morphHtml(
      coachEl,
      `<div class="v2-corp-tut-card" style="pointer-events:auto;max-width:340px">
        <div class="v2-between" style="align-items:flex-start;gap:6px">
          <div style="min-width:0;flex:1">
            <span class="v2-pill v2-pill-cyan" style="font-size:10px">🎓 总师引导 · 步 ${idx + 1}/${total}</span>
            <strong style="display:block;font-size:13.5px;color:#e0f2fe;margin-top:4px;line-height:1.3">${escapeHtml(cur.title)}</strong>
          </div>
          <div class="v2-row" style="gap:3px;flex-wrap:nowrap;flex-shrink:0">
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:3px 6px;font-size:10.5px" data-ctut-list title="查看全流程步骤清单">${expandedList ? '收起清单' : `${doneCount}/${total}`}</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:3px 6px;font-size:10.5px" data-ctut-minimize title="收起为右下角迷你角标">— 收起为角标</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" style="padding:3px 6px;font-size:10.5px" data-ctut-skip title="跳过并关闭总师新手引导">✕ 跳过引导</button>
          </div>
        </div>
        <div class="v2-bar" style="height:4px;margin:6px 0 8px"><div class="v2-bar-fill" style="width:${Math.round((doneCount / total) * 100)}%"></div></div>
        <p style="margin:0 0 8px;font-size:11.5px;line-height:1.46;color:#cbd5e1">${escapeHtml(cur.hint)}</p>
        ${expandedList ? `
          <div class="v2-col" style="gap:4px;margin-bottom:8px">
            ${tut.steps.map((s, i) => `
              <button type="button" class="v2-between v2-btn v2-btn-sm ${s.done ? 'v2-btn-good' : i === idx ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-ctut-jump="${escapeHtml(s.target_tab)}" data-ctut-step="${escapeHtml(s.id)}">
                <span>${s.done ? '✓' : `${i + 1}.`} ${escapeHtml(s.title)}</span>
                <small style="opacity:.8">${escapeHtml(TAB_LABELS[s.target_tab] || s.target_tab)}</small>
              </button>
            `).join('')}
          </div>
        ` : ''}
        <div class="v2-between" style="gap:6px">
          <span class="v2-muted" style="font-size:10.5px">研发→试车→设计→造船</span>
          <div class="v2-row" style="gap:5px">
            ${needJump
              ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-ctut-jump="${escapeHtml(cur.target_tab)}" data-ctut-step="${escapeHtml(cur.id)}">前往「${escapeHtml(TAB_LABELS[cur.target_tab] || cur.target_tab)}」→</button>`
              : cur.id === 'prototype_bench'
                ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-ctut-jump="rd_design" data-ctut-step="prototype_bench">切到「探针与试车」→</button>`
                : cur.id === 'workshop_supply'
                  ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-ctut-jump="shipyard" data-ctut-step="workshop_supply">切到「七大组件车间」→</button>`
                  : ''}
            ${tut.all_core_done && !tut.reward_claimed ? '<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-ctut-claim>🏭 领取工业基金</button>' : ''}
          </div>
        </div>
      </div>`,
    );

    if (posRaf) cancelAnimationFrame(posRaf);
    posRaf = requestAnimationFrame(() => {
      posRaf = 0;
      updateSpotlight(cur.id, cur.target_tab);
    });
  }

  coachEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button');
    if (!btn) return;
    if (btn.dataset.ctutMinimize !== undefined) {
      minimized = true;
      render(lastView);
      return;
    }
    if (btn.dataset.ctutExpand !== undefined) {
      minimized = false;
      render(lastView);
      return;
    }
    if (btn.dataset.ctutList !== undefined) {
      expandedList = !expandedList;
      render(lastView);
      return;
    }
    if (btn.dataset.ctutSkip !== undefined) {
      sendCmd?.({ type: 'update_corp_tutorial', active: false, skipped: true });
      hide();
      return;
    }
    if (btn.dataset.ctutJump) {
      setTab?.(btn.dataset.ctutJump, btn.dataset.ctutStep || '');
      setTimeout(() => render(lastView), 50);
      return;
    }
    if (btn.dataset.ctutClaim !== undefined) {
      sendCmd?.({ type: 'update_corp_tutorial', claim_reward: true });
    }
  });

  return {
    render,
    expand() {
      minimized = false;
      if (lastView) render(lastView);
    },
    destroy() {
      destroyed = true;
      if (posRaf) cancelAnimationFrame(posRaf);
      spotEl.remove();
      layerEl.remove();
    },
  };
}
