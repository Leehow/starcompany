import { lordSteps, lordLesson, lordProgress, lordGuideText } from '../../lord_tutorial.js';
import { corpSteps, corpLesson, corpProgress, corpGuideText } from '../../corp_tutorial.js';
import { morphHtml } from '../../dom_morph.js';
import { esc } from '../ui/primitives.js';

// Legacy target_tab names are transport data. Keep the mapping independent of CSS.
const lord = {
  map: ['territory', 'map'],
  planets: ['territory', 'planets'],
  council: ['court', 'inner'],
  court: ['court', 'outer'],
  compact: ['court', 'outer'],
  ideology: ['doctrine', 'ideology'],
  society: ['doctrine', 'ideology'],
  warroom: ['warroom', 'fleet'],
  charter: ['warroom', 'procurement'],
  diplomacy: ['diplomacy', 'diplomacy'],
  treasury: ['finance', 'fiscal'],
  prices: ['finance', 'prices'],
  finance: ['finance', 'fiscal'],
};
const corp = {
  starmap: ['starmap', 'routes'],
  rd_design: ['engineering', 'patents_vendors'],
  science: ['engineering', 'patents_vendors'],
  blueprints: ['ship_studio', 'blueprints'],
  shipyard: ['production', 'assembly_slipways'],
  orders: ['contracts', 'orders'],
  supply: ['finance', 'supply'],
  finance: ['finance', 'filings'],
  prices: ['finance', 'prices'],
  concessions: ['starmap', 'mines'],
};
export function fromTab(role, tab, section) {
  if (role === 'corp' && section === 'fleet_cutaway') return { domain: 'ship_studio', subtab: 'refit' };
  const aliases = role === 'lord' ? lord : corp;
  const target = Object.hasOwn(aliases, tab) ? aliases[tab] : null;
  if (!target) return null;
  const subtab = tab === 'supply' ? 'supply' : section || target[1];
  return { domain: subtab === 'blueprints' ? 'ship_studio' : target[0], subtab };
}

// Navigation and highlighting are local. Progress and rewards always come from SeatView.
export function tutorialBridge(root, { role, signal, go, sendCmd, s, closeDrawer }) {
  const isLord = role === 'lord';
  const [plan, read, progress, guideText] = isLord
    ? [lordSteps, lordLesson, lordProgress, lordGuideText]
    : [corpSteps, corpLesson, corpProgress, corpGuideText];
  const coach = document.createElement('aside');
  coach.className = 'coach';
  coach.setAttribute('aria-label', isLord ? '领主教学' : '巨企教学');
  coach.hidden = true;
  root.append(coach);
  let view,
    lesson,
    cursor,
    authoritative,
    folded = false,
    missing = false,
    target,
    observer,
    timer,
    generation = 0;
  function stopWaiting() {
    observer?.disconnect();
    clearTimeout(timer);
  }
  function clear() {
    generation++;
    stopWaiting();
    target?.classList.remove('guided');
    target = null;
    missing = false;
  }
  signal.addEventListener('abort', clear, { once: true });
  // A player may navigate between a snapshot and the pending microtask.
  root.addEventListener(
    'click',
    (e) => {
      if (!coach.hidden && e.target.closest('[data-subtab],.rail button,[data-path],[data-planet-link]'))
        clear();
    },
    { signal, capture: true },
  );
  function find(key) {
    return [...root.querySelectorAll('[data-tutorial-target]')].find(
      (el) => el.dataset.tutorialTarget === key && !el.closest('[hidden]') && !el.disabled,
    );
  }
  function paint() {
    const step = lesson.steps[cursor];
    const completed = lesson.all_core_done && !lesson.reward_claimed;
    morphHtml(
      coach,
      folded
        ? '<button data-guide="expand">继续教学</button>'
        : `<div class="line"><strong>${isLord ? '御前讲习' : '总师指引'} · ${cursor + 1} / ${lesson.steps.length}</strong>
       <button data-guide="fold">收起</button><button data-guide="skip">跳过教学</button></div>
       <div class="lesson-copy"><h3>${esc(guideText(step.title))}</h3><p>${esc(guideText(step.hint))}</p>
       ${missing ? '<p role="status" class="warn">当前局势下目标暂不可用，可跳过本步或稍后重播。</p>' : ''}</div>
       <div class="line"><button data-guide="locate">定位</button>
       <button data-guide="next">${missing ? '跳过本步' : '下一步'}</button>
       <button data-guide="replay">从头重播</button>
       ${isLord && step.id === 'court_graduation' && !step.done && !completed ? '<button data-guide="read">已阅御前治道</button>' : ''}
       ${completed ? '<button data-guide="claim">领取嘉奖</button>' : ''}</div>
       <details class="v2-fold" data-fold-key="lessons"><summary>课程清单</summary>
       ${lesson.steps.map((x, i) => `<button data-lesson="${i}" aria-pressed="${cursor === i}">${x.done ? '✓' : i + 1} ${esc(guideText(x.title))}</button>`).join('')}</details>`,
    );
  }
  function locate(index) {
    clear();
    cursor = index;
    folded = false;
    paint();
    const revision = generation;
    const step = lesson.steps[index],
      spec = Object.hasOwn(plan, step.id) ? plan[step.id] : {};
    const route = fromTab(role, spec.tab || step.target_tab, spec.section);
    let canFocus = true;
    if (spec.pick && route) {
      s.rightCollapsed = false;
      const system = view.galaxy.systems
        .filter((x) => spec.pick(x, view))
        .sort((a, b) => (a.capital_hops ?? Infinity) - (b.capital_hops ?? Infinity))[0];
      if (system) route.focus = { kind: 'system', id: system.id };
      else canFocus = false;
    }
    // Leave the current draw before navigating. A newer step, rollback or seat change cancels this one.
    queueMicrotask(() => {
      if (signal.aborted || revision !== generation) return;
      if (route) go(route);
      let opened = false;
      const attempt = () => {
        if (signal.aborted || revision !== generation) return;
        if (spec.open && !opened) {
          const entry = find(spec.open);
          if (!entry) return;
          opened = true;
          entry.click();
        }
        const node = canFocus && find(step.id);
        if (!node) return;
        stopWaiting();
        for (let parent = node.parentElement; parent && parent !== root; parent = parent.parentElement)
          if (parent.tagName === 'DETAILS') parent.open = true;
        target = node;
        target.classList.add('guided');
        if (node.tabIndex < 0) node.tabIndex = -1;
        node.scrollIntoView({ block: 'nearest', inline: 'nearest' });
        node.focus({ preventScroll: true });
      };
      observer = new window.MutationObserver(attempt);
      observer.observe(root, {
        subtree: true,
        childList: true,
        attributes: true,
        attributeFilter: ['hidden', 'disabled', 'data-tutorial-target'],
      });
      timer = setTimeout(() => {
        if (revision !== generation) return;
        stopWaiting();
        missing = true;
        paint();
      }, 750);
      attempt();
    });
  }
  coach.addEventListener(
    'click',
    (e) => {
      const b = e.target.closest('button');
      if (!b || !lesson) return;
      if (b.dataset.lesson != null) return locate(Number(b.dataset.lesson));
      switch (b.dataset.guide) {
        case 'fold':
          clear();
          folded = true;
          paint();
          break;
        case 'expand':
          folded = false;
          paint();
          break;
        case 'locate':
          locate(cursor);
          break;
        case 'next':
          locate((cursor + 1) % lesson.steps.length);
          break;
        case 'replay':
          locate(0);
          break;
        case 'skip':
          clear();
          if (s.drawer === 'jit_quote') closeDrawer();
          sendCmd(progress({ active: false, skipped: true }));
          break;
        case 'read':
          sendCmd(progress({ mark_court_visited: true }));
          break;
        case 'claim':
          sendCmd(progress({ claim_reward: true, ...(isLord ? { mark_court_visited: true } : {}) }));
          break;
      }
    },
    { signal },
  );
  return {
    render(v) {
      view = v;
      lesson = read(v);
      if (!lesson?.active || !lesson.steps?.length) {
        if (!coach.hidden) clear();
        coach.hidden = true;
        authoritative = null;
        return;
      }
      coach.hidden = false;
      const i = lesson.steps[lesson.current_step] ? lesson.current_step : 0;
      const key = JSON.stringify([i, lesson.steps.map((x) => x.id)]);
      if (authoritative !== key) {
        authoritative = key;
        // A corp snapshot may update the lesson, but must never navigate or close a drawer.
        if (isLord) locate(i);
        else {
          clear();
          cursor = i;
          paint();
        }
      } else {
        if (target && (!target.isConnected || target.closest('[hidden]'))) {
          clear();
          missing = true;
        }
        target?.classList.add('guided');
        paint();
      }
    },
  };
}
