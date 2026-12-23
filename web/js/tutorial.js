/**
 * StarCompany Interactive 5-Step Guided Tutorial ("新手教学关卡：首舰启航")
 * - Non-blocking spotlight ring (pointer-events: none) + smart anti-overlap coach card
 * - State-driven anti-stuck step reconciliation (auto-advances if player finishes early)
 * - SQLite-persisted progress & idempotent graduation reward (+120 trade, +30 eng R&D)
 */

function el(tag, text, cls) {
  const n = document.createElement(tag);
  if (text != null) n.textContent = text;
  if (cls) n.className = cls;
  return n;
}

function isVisible(node) {
  if (!node) return false;
  const style = window.getComputedStyle(node);
  if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) return false;
  const r = node.getBoundingClientRect();
  return r.width > 4 && r.height > 4;
}

function pickFirstVisible(selectors) {
  for (const sel of selectors) {
    if (!sel) continue;
    const list = document.querySelectorAll(sel);
    for (const node of list) {
      if (isVisible(node)) return node;
    }
  }
  return null;
}

function intersects(a, b, pad = 10) {
  return !(
    a.left + a.width <= b.left - pad ||
    a.left >= b.left + b.width + pad ||
    a.top + a.height <= b.top - pad ||
    a.top >= b.top + b.height + pad
  );
}

export function createTutorialController({
  getState,
  getCurrentTab,
  selectTab,
  selectSubTab,
  persistTutorial,
  startClockAtSpeed,
  isClockRunning,
  showBanner,
}) {
  const spotlight = document.getElementById('tutorialSpotlight');
  const coach = document.getElementById('tutorialCoach');

  let replayMode = false;
  let starMapTourDone = false;
  let lastSaveId = null;
  let lastRenderSig = '';
  let lastTargetEl = null;
  let posRaf = null;
  let autoStepInFlight = -1;

  function hideOverlay() {
    if (spotlight) spotlight.hidden = true;
    if (coach) coach.hidden = true;
    lastTargetEl = null;
    lastRenderSig = '';
  }

  function updateHudButton(state) {
    const btn = document.getElementById('tutorialToggleBtn');
    if (!btn) return;
    const inGame = Boolean(state) && getCurrentTab() !== 'lobby';
    btn.disabled = !inGame;
    const active = Boolean(state?.tutorial?.active) && inGame;
    btn.classList.toggle('is-active', active);
    btn.title = active
      ? '新手引导进行中（点击暂停/跳过引导）'
      : state?.tutorial?.completed
        ? '重看新手分步引导'
        : '开启新手分步引导';
  }

  function isCeremonyOpen() {
    const bd = document.getElementById('ceremonyBackdrop');
    return Boolean(bd && !bd.hidden);
  }

  function computeReconciledStep(state) {
    const tut = state?.tutorial;
    if (!tut || !tut.active) return -1;
    let step = Math.max(0, Math.min(4, Number(tut.step || 0)));
    if (replayMode) return step;

    const sc = state.ship_company || {};
    const hasDelivered = (sc.deliveries || []).length > 0;
    const hasBuild = (sc.shipyard_builds || []).length > 0;
    const hasActiveContract = (sc.contracts_active || []).length > 0;

    if (hasDelivered && step < 4) {
      step = 4;
    } else if (hasBuild && step < 3) {
      step = 3;
    } else if (hasActiveContract && step < 2) {
      step = 2;
    }
    return step;
  }

  function positionCoachAndSpotlight(targetEl, forceDockBottomLeft = false, preferPlacement = 'auto') {
    if (!coach || coach.hidden) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const pad = 12;

    let spotRect = null;
    if (targetEl && isVisible(targetEl)) {
      const r = targetEl.getBoundingClientRect();
      const sPad = 5;
      spotRect = {
        left: Math.max(4, r.left - sPad),
        top: Math.max(4, r.top - sPad),
        width: Math.min(vw - 8, r.width + sPad * 2),
        height: Math.min(vh - 8, r.height + sPad * 2),
      };
      if (spotlight) {
        spotlight.hidden = false;
        spotlight.style.left = `${spotRect.left}px`;
        spotlight.style.top = `${spotRect.top}px`;
        spotlight.style.width = `${spotRect.width}px`;
        spotlight.style.height = `${spotRect.height}px`;
      }
    } else if (spotlight) {
      spotlight.hidden = true;
    }

    const cw = Math.min(378, vw - pad * 2);
    const ch = coach.offsetHeight || 168;
    const minTop = 64;
    const maxTop = Math.max(minTop, vh - ch - pad);
    const maxLeft = Math.max(pad, vw - cw - pad);

    const clamp = (left, top) => ({
      left: Math.max(pad, Math.min(maxLeft, left)),
      top: Math.max(minTop, Math.min(maxTop, top)),
      width: cw,
      height: ch,
    });

    if (forceDockBottomLeft || !spotRect) {
      const pos = clamp(18, vh - ch - 18);
      coach.style.left = `${pos.left}px`;
      coach.style.top = `${pos.top}px`;
      return;
    }

    const slotRight = clamp(spotRect.left + spotRect.width + 16, spotRect.top);
    const slotLeft = clamp(spotRect.left - cw - 16, spotRect.top);
    const slotBelow = clamp(spotRect.left + spotRect.width / 2 - cw / 2, spotRect.top + spotRect.height + 16);
    const slotBelowRight = clamp(vw - cw - 18, spotRect.top + spotRect.height + 14);
    const slotAbove = clamp(spotRect.left + spotRect.width / 2 - cw / 2, spotRect.top - ch - 16);
    const slotCornerBR = clamp(vw - cw - 18, vh - ch - 18);
    const slotCornerBL = clamp(18, vh - ch - 18);
    const slotTopRight = clamp(vw - cw - 18, minTop + 6);
    const slotTopLeft = clamp(96, minTop + 6);

    const candidates =
      preferPlacement === 'below'
        ? [slotBelow, slotCornerBL, slotRight, slotLeft, slotAbove, slotCornerBR, slotTopRight]
        : preferPlacement === 'left'
          ? [slotLeft, slotBelow, slotAbove, slotCornerBL, slotRight, slotCornerBR]
          : [slotRight, slotLeft, slotBelow, slotBelowRight, slotAbove, slotCornerBR, slotCornerBL, slotTopRight, slotTopLeft];

    let chosen = candidates[candidates.length - 1];
    for (const c of candidates) {
      if (!intersects(c, spotRect, 10)) {
        chosen = c;
        break;
      }
    }
    coach.style.left = `${chosen.left}px`;
    coach.style.top = `${chosen.top}px`;
  }

  let lastPreferPlacement = 'auto';

  function schedulePosition() {
    if (posRaf) cancelAnimationFrame(posRaf);
    posRaf = requestAnimationFrame(() => {
      posRaf = null;
      const state = getState();
      if (!state?.tutorial?.active || getCurrentTab() === 'lobby') return;
      positionCoachAndSpotlight(lastTargetEl, isCeremonyOpen(), lastPreferPlacement);
    });
  }

  function buildStepSpec(state, step) {
    const tab = getCurrentTab();
    const sc = state.ship_company || {};
    const fleets = state.industry?.fleets || [];
    const anyFleetDispatched = fleets.some((f) => (f.route || []).length > 0);
    const hasBuilds = (sc.shipyard_builds || []).length > 0;
    const rewardClaimed = Boolean(state.tutorial?.reward_claimed);

    if (step === 0) {
      return {
        stepIdx: 0,
        badge: '第 1/5 步 · 认识指挥台',
        title: '熟悉资源条与星际时钟',
        body: '顶栏实时展示信用、独立能量与船坞占用；右上角按天连续推进、每月 1 日自动宏观结算，空格键随时暂停/继续。',
        selectors: ['.hud-top'],
        primary: {
          label: '下一步：接首笔订单 →',
          onClick: async () => {
            await persistTutorial({ active: true, step: 1 });
            selectTab('contracts');
            selectSubTab?.('contracts:board');
          },
        },
      };
    }

    if (step === 1) {
      if (tab !== 'contracts') {
        return {
          stepIdx: 1,
          badge: '第 2/5 步 · 接下首笔订单',
          title: '前往「订单」查看招标',
          body: '点击左侧高亮的「订单」标签，查看星区各派系发布的真实需求招标。',
          selectors: ['[data-tab="contracts"]'],
          primary: {
            label: '前往订单 →',
            onClick: () => {
              selectTab('contracts');
              selectSubTab?.('contracts:board');
            },
          },
        };
      }
      const boardVisible = isVisible(document.querySelector('[data-subpanel="contracts:board"]'));
      if (!boardVisible) {
        return {
          stepIdx: 1,
          badge: '第 2/5 步 · 接下首笔订单',
          title: '切回「公开招标与排产」',
          body: '点击上方「公开招标与排产」查看可承接的首艘采矿船招标。',
          selectors: ['[data-subtab="contracts:board"]'],
          primary: {
            label: '切回公开招标',
            onClick: () => selectSubTab?.('contracts:board'),
          },
        };
      }
      return {
        stepIdx: 1,
        badge: '第 2/5 步 · 接下首笔订单',
        title: '承接你的第一艘采矿船订单',
        body: '点亮卡里的「承接订单」按钮即可锁定交付报酬；接单后引导会自动进入下一步。',
        selectors: [
          '#openContractsList .contract-card.role-mining button.primary',
          '#openContractsList .contract-card button.primary',
          '#openContractsList',
        ],
        primary: replayMode
          ? {
              label: '下一步：去设计院 →',
              onClick: async () => {
                await persistTutorial({ active: true, step: 2 });
                selectTab('design');
              },
            }
          : null,
      };
    }

    if (step === 2) {
      if (tab !== 'design') {
        return {
          stepIdx: 2,
          badge: '第 3/5 步 · 检视舰船设计',
          title: '前往「设计院」核验蓝图',
          body: '首笔订单已锁定！点左侧「设计院」，查看默认采矿船的推进、散热与槽位校验。',
          selectors: ['[data-tab="design"]'],
          primary: {
            label: '前往设计院 →',
            onClick: () => selectTab('design'),
          },
        };
      }
      return {
        stepIdx: 2,
        badge: '第 3/5 步 · 检视舰船设计',
        title: '直观检视船体槽位与热电平衡',
        body: '点击图纸任意槽位可微调推进器、散热翼或装甲；右侧绿色校验通过即可直接回船坞开工。',
        selectors: ['#designerBlueprintCanvas', '#designerEval'],
        preferPlacement: 'below',
        primary: {
          label: '确认方案，前往船坞 →',
          onClick: async () => {
            await persistTutorial({ active: true, step: 3 });
            selectTab('factory');
          },
        },
      };
    }

    if (step === 3) {
      if (tab !== 'factory') {
        return {
          stepIdx: 3,
          badge: '第 4/5 步 · 备料与排产造船',
          title: '返回「船坞」送首舰入坞',
          body: '设计方案就绪！点击左侧「船坞」进入轨道厂房，进行备料排产与造船。',
          selectors: ['[data-tab="factory"]'],
          primary: {
            label: '前往船坞 →',
            onClick: () => selectTab('factory'),
          },
        };
      }
      if (!hasBuilds) {
        return {
          stepIdx: 3,
          badge: '第 4/5 步 · 备料与排产造船',
          title: '备料并点击「🚀 入坞排产」',
          body: '点击上方厂房加工机可排产补料，或直接点击高亮的「🚀 入坞排产」自动补齐缺料并让首舰进坞！',
          selectors: [
            '#factoryActiveContracts button.primary:not(:disabled)',
            '#factoryActiveContracts',
            '#factorySceneHost',
          ],
          primary: replayMode
            ? {
                label: '下一步：交付与星图 →',
                onClick: async () => {
                  await persistTutorial({ active: true, step: 4 });
                },
              }
            : null,
        };
      }
      const running = isClockRunning?.();
      return {
        stepIdx: 3,
        badge: '第 4/5 步 · 推进建造直到交付',
        title: running ? '首舰按日焊接中，静候下水！' : '调至 3x / 极速并启动时间',
        body: running
          ? '观察船坞泊位 4 阶段逐步成型，竣工后时间会自动暂停并弹出盛大下水验收仪式。'
          : '首舰已在泊位施工！点右上角「3x」或「极速」并按空格启动，即可畅快观看 4 阶段按日建造。',
        selectors: ['#hudClockCluster'],
        primary: !running
          ? {
              label: '▶ 以 3x 启动建造',
              onClick: () => startClockAtSpeed?.(3),
            }
          : replayMode
            ? {
                label: '下一步：星图与毕业 →',
                onClick: async () => {
                  await persistTutorial({ active: true, step: 4 });
                },
              }
            : null,
      };
    }

    // Step 4: Delivery ceremony -> Star Map fleet dispatch -> Supply Chain & R&D + Graduation Reward
    if (isCeremonyOpen()) {
      return {
        stepIdx: 4,
        badge: '第 5/5 步 · 首舰竣工验收',
        title: '🎉 首舰顺利下水交付！',
        body: '恭喜赚取第一桶金！查收结算毛利单后，点击弹窗右上角「收入名录」继续最后一步视野拓展。',
        selectors: [],
        dockBottomLeft: true,
        primary: null,
      };
    }

    if (anyFleetDispatched && !starMapTourDone) {
      starMapTourDone = true;
    }

    if (!starMapTourDone) {
      if (tab !== 'map') {
        return {
          stepIdx: 4,
          badge: '第 5/5 步 · 拓展星图视野',
          title: '去「星图」体验舰队派遣',
          body: '首舰回款已入账！点左侧「星图」，一览星区势力分布并派遣护航舰队巡航。',
          selectors: ['[data-tab="map"]'],
          primary: {
            label: '前往星图 →',
            onClick: () => selectTab('map'),
          },
        };
      }
      return {
        stepIdx: 4,
        badge: '第 5/5 步 · 星图交互与派遣',
        title: '点击星系并派遣己方舰队',
        body: '直接点击画布任意星系可刷新右侧情报；点击「🚀 从此派遣」即可沿超空间航道派出编队。',
        selectors: ['.sm-fleet-card'],
        preferPlacement: 'left',
        primary: {
          label: '下一步：成长方向与领奖 →',
          onClick: () => {
            starMapTourDone = true;
            sync();
          },
        },
      };
    }

    return {
      stepIdx: 4,
      badge: '第 5/5 步 · 毕业启航',
      title: '🏆 探索「供应链」与「研发」',
      body: '下一步可在「供应链」向星区企业外购部件或自建工坊，在「研发」立项解锁高级船体与工艺。领取奖励即刻自由经营！',
      selectors: ['[data-tab="ecosystem"]'],
      secondary: {
        label: '看看研发',
        onClick: () => selectTab('rd'),
      },
      primary: rewardClaimed
        ? {
            label: '✅ 结束重温，自由游玩',
            onClick: async () => {
              replayMode = false;
              await persistTutorial({ active: false, completed: true });
              showBanner?.('info', '新手引导重温完成，祝你在卡利克西斯星区大展宏图！');
            },
          }
        : {
            label: '🏆 领取毕业奖励 (+120 信用 · +30 研发)',
            onClick: async () => {
              replayMode = false;
              await persistTutorial({
                active: false,
                completed: true,
                step: 5,
                claim_reward: true,
              });
              showBanner?.('info', '🎓 恭喜完成「首舰启航」新手教学！已发放 +120 贸易信用、+30 工程研发点与「首舰启航认证」徽章。');
            },
          },
    };
  }

  function renderCoach(spec) {
    if (!coach) return;
    coach.replaceChildren();

    const head = el('div', null, 'tut-head');
    head.append(el('span', spec.badge, 'tut-step-pill'));
    const dots = el('div', null, 'tut-dots');
    for (let i = 0; i < 5; i++) {
      const cls = i < spec.stepIdx ? 'tut-dot is-done' : i === spec.stepIdx ? 'tut-dot is-now' : 'tut-dot';
      dots.append(el('span', null, cls));
    }
    head.append(dots);

    const actions = el('div', null, 'tut-actions');
    const skipBtn = el('button', '跳过教学', 'tut-skip-btn');
    skipBtn.type = 'button';
    skipBtn.onclick = async () => {
      replayMode = false;
      await persistTutorial({ active: false, skipped: true });
      showBanner?.('info', '已跳过新手教学，可随时点击顶栏「引导」重新开启。');
    };

    const right = el('div', null, 'tut-actions-right');
    if (spec.secondary) {
      const sBtn = el('button', spec.secondary.label, 'cyan');
      sBtn.type = 'button';
      sBtn.onclick = spec.secondary.onClick;
      right.append(sBtn);
    }
    if (spec.primary) {
      const pBtn = el('button', spec.primary.label, 'primary');
      pBtn.type = 'button';
      pBtn.onclick = spec.primary.onClick;
      right.append(pBtn);
    }
    actions.append(skipBtn, right);

    coach.append(
      head,
      el('h3', spec.title, 'tut-title'),
      el('p', spec.body, 'tut-body'),
      actions
    );
    coach.hidden = false;
  }

  function sync() {
    const state = getState();
    updateHudButton(state);

    if (!state || getCurrentTab() === 'lobby') {
      hideOverlay();
      return;
    }

    if (state.save_id !== lastSaveId) {
      lastSaveId = state.save_id;
      replayMode = false;
      starMapTourDone = false;
      autoStepInFlight = -1;
      lastRenderSig = '';
    }

    const tut = state.tutorial;
    if (!tut || !tut.active) {
      hideOverlay();
      return;
    }

    const reconciled = computeReconciledStep(state);
    if (reconciled > Number(tut.step || 0) && autoStepInFlight !== reconciled) {
      autoStepInFlight = reconciled;
      tut.step = reconciled;
      persistTutorial({ active: true, step: reconciled }, { silent: true }).finally(() => {
        if (autoStepInFlight === reconciled) autoStepInFlight = -1;
      });
    }

    const spec = buildStepSpec(state, reconciled);
    const targetEl = pickFirstVisible(spec.selectors || []);
    lastTargetEl = targetEl;
    lastPreferPlacement = spec.preferPlacement || 'auto';

    const sig = `${reconciled}|${getCurrentTab()}|${spec.title}|${spec.primary?.label || ''}|${isCeremonyOpen()}|${starMapTourDone}|${Boolean(targetEl)}`;
    if (sig !== lastRenderSig) {
      lastRenderSig = sig;
      renderCoach(spec);
    }
    schedulePosition();
  }

  async function toggleOrReplay() {
    const state = getState();
    if (!state || getCurrentTab() === 'lobby') return;
    if (state.tutorial?.active) {
      replayMode = false;
      await persistTutorial({ active: false, skipped: true });
      showBanner?.('info', '已隐藏新手引导，可随时再点顶栏「引导」重看。');
      return;
    }
    replayMode = Boolean(state.tutorial?.completed || (state.ship_company?.deliveries || []).length > 0);
    starMapTourDone = false;
    await persistTutorial({ active: true, skipped: false, step: 0 });
    selectTab('factory');
    sync();
  }

  window.addEventListener('resize', schedulePosition);
  window.addEventListener('scroll', schedulePosition, true);
  window.addEventListener('starcompany:ceremony-change', () => {
    lastRenderSig = '';
    sync();
  });

  return {
    sync,
    toggleOrReplay,
    refreshPosition: schedulePosition,
  };
}
