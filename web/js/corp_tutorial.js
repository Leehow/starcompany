/**
 * StarCompany V2.3 · Chartered MegaCorp 6-Step Guided Chief-Engineer Tutorial Overlay
 * -----------------------------------------------------------------------------------
 * Architecture Invariant:
 *   ZERO tutorial completion calculation in JS!
 *   Every step's `done`, `current_step`, `all_core_done`, and `reward_claimed`
 *   state is authoritatively evaluated & persisted in Rust (`SeatView.corp.tutorial`).
 */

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
  science_budget: ['[data-form-science-budget] button[type="submit"]', '[data-corp-dock] [data-tab="science"]'],
  prototype_bench: ['[data-form-proto-design] button[type="submit"]', '[data-bench-test]', '[data-corp-dock] [data-tab="science"]'],
  modular_blueprint: ['[data-form-blueprint] button[type="submit"]', '[data-corp-dock] [data-tab="blueprints"]'],
  workshop_supply: ['[data-form-workshop-line] button[type="submit"]', '[data-upgrade-ws]', '[data-corp-dock] [data-tab="shipyard"]'],
  drydock_launch: ['[data-confirm-jit-build]', '[data-open-quote]', '[data-form-quote] button[type="submit"]', '[data-corp-dock] [data-tab="shipyard"]'],
  patent_or_mine: ['[data-file-patent]', '[data-form-bid] button[type="submit"]', '[data-corp-dock] [data-tab="concessions"]'],
};

const TAB_LABELS = {
  starmap: '星区商路图',
  shipyard: '车间与总装厂',
  science: '物理与原型院',
  blueprints: '蓝图设计院',
  orders: '军购与商单',
  supply: '物流与实时行情',
  concessions: '矿权·政商·财报',
};

export function createCorpTutorialOverlay(mountRoot, { sendCmd, getActiveTab, setTab } = {}) {
  const spotEl = document.createElement('div');
  spotEl.className = 'v2-corp-tut-spot';
  spotEl.hidden = true;

  const coachEl = document.createElement('aside');
  coachEl.className = 'v2-corp-tut-coach';
  coachEl.setAttribute('aria-label', '国家垄断公司总师新手引导');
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
  }

  function render(view) {
    if (destroyed) return;
    lastView = view;
    const tut = view?.corp?.tutorial;
    if (!tut || !tut.active || !Array.isArray(tut.steps) || tut.steps.length === 0) {
      hide();
      return;
    }

    const total = tut.steps.length;
    const idx = Math.max(0, Math.min(total - 1, Number(tut.current_step || 0)));
    const cur = tut.steps[idx];
    const doneCount = tut.steps.filter((s) => s.done).length;
    const curTab = getActiveTab?.();
    const needJump = cur.target_tab && curTab !== cur.target_tab;

    coachEl.hidden = false;
    coachEl.innerHTML = `
      <div class="v2-between" style="align-items:flex-start;gap:8px">
        <div>
          <span class="v2-pill v2-pill-cyan" style="font-size:10px">⚙ 总师研修 · 第 ${idx + 1}/${total} 步</span>
          <strong style="display:block;font-size:14.5px;color:#e0f2fe;margin-top:5px">${escapeHtml(cur.title)}</strong>
        </div>
        <div class="v2-row" style="gap:4px">
          <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-ctut-list>${expandedList ? '收起' : `${doneCount}/${total}`}</button>
          <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-ctut-skip>隐藏</button>
        </div>
      </div>
      <div class="v2-bar" style="height:5px;margin:7px 0 9px"><div class="v2-bar-fill" style="width:${Math.round((doneCount / total) * 100)}%"></div></div>
      <p style="margin:0 0 10px;font-size:12px;line-height:1.5;color:#cbd5e1">${escapeHtml(cur.hint)}</p>
      ${expandedList ? `
        <div class="v2-col" style="gap:4px;margin-bottom:8px">
          ${tut.steps.map((s, i) => `
            <button type="button" class="v2-between v2-btn v2-btn-sm ${s.done ? 'v2-btn-good' : i === idx ? 'v2-btn-primary' : 'v2-btn-ghost'}" data-ctut-jump="${escapeHtml(s.target_tab)}">
              <span>${s.done ? '✓' : `${i + 1}.`} ${escapeHtml(s.title)}</span>
              <small style="opacity:.8">${escapeHtml(TAB_LABELS[s.target_tab] || s.target_tab)}</small>
            </button>
          `).join('')}
        </div>
      ` : ''}
      <div class="v2-between" style="gap:8px">
        <span class="v2-muted" style="font-size:11px">定律拟合→原型试车→产线设计→选舰建造，自动订料</span>
        <div class="v2-row" style="gap:6px">
          ${needJump ? `<button type="button" class="v2-btn v2-btn-sm v2-btn-primary" data-ctut-jump="${escapeHtml(cur.target_tab)}">前往「${escapeHtml(TAB_LABELS[cur.target_tab] || cur.target_tab)}」→</button>` : ''}
          ${tut.all_core_done && !tut.reward_claimed ? '<button type="button" class="v2-btn v2-btn-sm v2-btn-good" data-ctut-claim>🏭 领取 +500 工业基金</button>' : ''}
        </div>
      </div>
    `;

    if (posRaf) cancelAnimationFrame(posRaf);
    posRaf = requestAnimationFrame(() => {
      posRaf = 0;
      updateSpotlight(cur.id, cur.target_tab);
    });
  }

  coachEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button');
    if (!btn) return;
    if (btn.dataset.ctutList !== undefined) {
      expandedList = !expandedList;
      render(lastView);
      return;
    }
    if (btn.dataset.ctutSkip !== undefined) {
      sendCmd?.({ type: 'update_corp_tutorial', skipped: true });
      hide();
      return;
    }
    if (btn.dataset.ctutJump) {
      setTab?.(btn.dataset.ctutJump);
      setTimeout(() => render(lastView), 50);
      return;
    }
    if (btn.dataset.ctutClaim !== undefined) {
      sendCmd?.({ type: 'update_corp_tutorial', claim_reward: true });
    }
  });

  return {
    render,
    destroy() {
      destroyed = true;
      if (posRaf) cancelAnimationFrame(posRaf);
      spotEl.remove();
      coachEl.remove();
    },
  };
}
