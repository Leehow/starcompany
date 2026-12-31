import { esc as escapeHtml } from '../ui/primitives.js';
import { morphHtml } from '../../dom_morph.js';

const SYSTEM_COUNTS = [
  { n: 30, maxEmpires: 3, label: '30 星 · 迷你' },
  { n: 48, maxEmpires: 4, label: '48 星 · 推荐' },
  { n: 72, maxEmpires: 6, label: '72 星 · 中型' },
  { n: 100, maxEmpires: 7, label: '100 星 · 宏大' },
  { n: 128, maxEmpires: 7, label: '128 星 · 史诗' },
];

function maxEmpiresFor(n) {
  const found = SYSTEM_COUNTS.find((x) => x.n === Number(n));
  return found ? found.maxEmpires : 4;
}

function num(v, fallback = 0) {
  const n = Number(v);
  return Number.isFinite(n) ? n : fallback;
}

function imperialEmblemSvg(size = 24) {
  return `<svg viewBox="0 0 32 32" width="${size}" height="${size}" fill="none" aria-hidden="true">
    <path d="M4 13 L11 11 L13 6 L16 10 L19 6 L21 11 L28 13 L23 18 L25 24 L16 21 L7 24 L9 18 Z" fill="rgba(212,168,79,0.25)" stroke="#f2cf7e" stroke-width="1.6" stroke-linejoin="round"/>
    <circle cx="16" cy="15" r="3" fill="#b91c1c" stroke="#f6dc9b" stroke-width="1.2"/>
    <path d="M9 26 H23" stroke="#d4a84f" stroke-width="1.8" stroke-linecap="round"/>
  </svg>`;
}

function corpEmblemSvg(size = 24) {
  return `<svg viewBox="0 0 32 32" width="${size}" height="${size}" fill="none" aria-hidden="true">
    <polygon points="16,3 27,9.5 27,22.5 16,29 5,22.5 5,9.5" fill="rgba(56,189,248,0.14)" stroke="#38bdf8" stroke-width="1.6"/>
    <circle cx="16" cy="16" r="5.2" stroke="#f59e0b" stroke-width="1.8" stroke-dasharray="3 2"/>
    <circle cx="16" cy="16" r="2.2" fill="#7dd3fc"/>
  </svg>`;
}

export function createLobby(
  bodyEl,
  { signal: parentSignal, isActive, postApi, joinRoom, saveToken, showToast, buildShareUrl, initialState = null },
) {
  const localLifetime = new AbortController();
  const { signal } = localLifetime;
  parentSignal?.addEventListener('abort', () => localLifetime.abort(), { once: true });

  // Lobby state (leave map_seed empty by default so backend generates a fresh random spiral galaxy every time!)
  const lobbyDraft = {
    selectedRole: 'lord',
    name: '星区双雄 · 帝国与巨企',
    map_seed: '',
    system_count: 48,
    empire_count: 4,
    lord_name: '天枢星际帝国',
    corp_name: '圣铸轨道垄断集团',
    lord_is_ai: false,
    corp_is_ai: false,
    clock_mode: 'coop_flexible',
    ...(initialState?.lobbyDraft || {}),
  };
  let roomsList = [];
  let lastRoomsJson = '';

  let lobbyLoading = false;
  let lobbyPollTimer = 0;

  function stopLobbyPoll() {
    if (lobbyPollTimer) {
      clearInterval(lobbyPollTimer);
      lobbyPollTimer = 0;
    }
  }

  function startLobbyPoll() {
    stopLobbyPoll();
    lobbyPollTimer = setInterval(() => {
      if (!isActive()) {
        stopLobbyPoll();
        return;
      }
      refreshRooms(true);
    }, 4000);
  }

  function renderRoomCardsHtml() {
    if (roomsList.length === 0) {
      return '<div class="v2-empty">暂时没有开放的星区。新房间将在这里出现。</div>';
    }
    return roomsList
      .map((r) => {
        const lordOnline = Boolean(r.lord_connected);
        const corpOnline = Boolean(r.corp_connected);
        const lordStatus = lordOnline
          ? '<span class="v2-pill v2-pill-good">太空领主 · 在线</span>'
          : r.lord_is_ai
            ? '<span class="v2-pill v2-pill-warn">太空领主 · AI</span>'
            : '<span class="v2-pill">太空领主 · 空位</span>';
        const corpStatus = corpOnline
          ? '<span class="v2-pill v2-pill-good">特许巨企 · 在线</span>'
          : r.corp_is_ai
            ? '<span class="v2-pill v2-pill-warn">特许巨企 · AI</span>'
            : '<span class="v2-pill">特许巨企 · 空位</span>';
        const inviteRole = lordOnline && !corpOnline ? 'corp' : !lordOnline && corpOnline ? 'lord' : 'corp';
        const lordBtnCls = !lordOnline ? 'v2-btn-primary' : '';
        const corpBtnCls = lordOnline && !corpOnline ? 'v2-btn-primary' : !corpOnline && !lordOnline ? '' : '';
        return `
        <div class="v2-room-item" data-room-card="${escapeHtml(r.room_id)}">
          <div class="v2-room-item-head">
            <strong>${escapeHtml(r.name && r.name !== r.room_id ? r.name : '未命名星区')}</strong>
            <span class="v2-pill v2-mono">${escapeHtml(r.date || `第 ${num(r.day, 0)} 日`)} · ${escapeHtml(r.map_seed || '')}</span>
          </div>
          <div class="v2-row">
            <details class="v2-muted" data-fold-key="room-${escapeHtml(r.room_id)}"><summary>房间号</summary><code>${escapeHtml(r.room_id)}</code></details>
            ${lordStatus}
            ${corpStatus}
          </div>
          <div class="v2-row">
            <button type="button" class="v2-btn v2-btn-sm ${lordBtnCls}" data-join-room="${escapeHtml(r.room_id)}" data-join-role="lord">${lordOnline ? '重连太空领主' : '以太空领主加入'}</button>
            <button type="button" class="v2-btn v2-btn-sm ${corpBtnCls}" data-join-room="${escapeHtml(r.room_id)}" data-join-role="corp">${corpOnline ? '重连特许巨企' : '以特许巨企加入'}</button>
            <button type="button" class="v2-btn v2-btn-sm v2-btn-ghost" data-copy-room="${escapeHtml(r.room_id)}" data-copy-role="${inviteRole}">复制邀请链接</button>
          </div>
        </div>
      `;
      })
      .join('');
  }

  async function refreshRooms(partialOnly = false) {
    try {
      const res = await postApi('room.list', {});
      roomsList = Array.isArray(res?.rooms) ? res.rooms : [];
    } catch {
      roomsList = [];
    }
    if (!isActive()) return;
    const nextJson = JSON.stringify(roomsList);
    if (partialOnly) {
      if (nextJson === lastRoomsJson) return;
      lastRoomsJson = nextJson;
      const listEl = bodyEl.querySelector('[data-v2-room-list]');
      const countEl = bodyEl.querySelector('[data-v2-room-count]');
      if (listEl) morphHtml(listEl, renderRoomCardsHtml());
      if (countEl) countEl.textContent = `(${roomsList.length})`;
      return;
    }
    lastRoomsJson = nextJson;
    renderLobby();
  }

  function renderLobby() {
    if (!isActive()) return;
    const d = lobbyDraft;
    document.documentElement.dataset.role = d.selectedRole;
    const input = (key, label) =>
      `<label>${label}<input name="${key}" value="${escapeHtml(d[key])}" required></label>`;
    const pick = (
      seat,
      name,
      tag,
      art,
      icon,
    ) => `<button class="seat ${seat}" data-pick-role="${seat}" aria-pressed="${d.selectedRole === seat}">
      <img decoding="sync" src="assets/${art}.jpg" alt="">${icon(40)}
      <span><small>${tag}</small><b>${name}</b></span><i>${d.selectedRole === seat ? '◆' : '◇'}</i></button>`;
    morphHtml(
      bodyEl,
      `<main class="port">
      <header><div class="brand">✦　STARCOMPANY</div><a href="/legacy.html">单人旧版 ↗</a></header>
      <div class="mast plate lobby_hero"><img decoding="sync" src="assets/v2/lobby_hero.jpg" alt=""><div><small>星区联机大厅　/　双席位</small><h1>星海双雄</h1></div>
        <div class="line"><button data-start-lord-tutorial>领主教学</button><button data-start-corp-tutorial>巨企教学</button></div></div>
      <div class="port-grid"><section><h2>创建星区</h2>
        <div class="pair">${pick('lord', '太空领主', '治理疆域 · 统御舰队', 'lord_throne', imperialEmblemSvg)}
        ${pick('corp', '特许巨企', '工程研发 · 舰船制造', 'orbital_shipyard_hero', corpEmblemSvg)}</div>
        <form data-form-create-room>
          <div class="pair">${input('lord_name', '帝国国号')}${input('corp_name', '巨企名称')}</div>
          <label>星系规模</label><div class="line scale">${SYSTEM_COUNTS.map((x) => `<button type="button" data-sys-count="${x.n}" aria-pressed="${x.n === d.system_count}">${x.label}</button>`).join('')}</div>
          <div class="line"><label>文明数 <input type="number" name="empire_count" min="2" max="${maxEmpiresFor(d.system_count)}" value="${d.empire_count}"></label>
          <label><input name="lord_is_ai" type="checkbox" ${d.lord_is_ai ? 'checked' : ''}> 领主托管</label>
          <label><input name="corp_is_ai" type="checkbox" ${d.corp_is_ai ? 'checked' : ''}> 巨企托管</label></div>
          <details data-fold-key="setup"><summary>房间名、星图种子与暂停规则</summary>
            <div class="pair">${input('name', '房间名称')}<label>星图种子<input name="map_seed" value="${escapeHtml(d.map_seed)}" placeholder="留空随机"></label></div>
            <div class="line"><button type="button" data-rand-seed>随机种子</button>
              <select name="clock_mode" aria-label="暂停规则"><option value="coop_flexible" ${d.clock_mode === 'coop_flexible' ? 'selected' : ''}>双方自由暂停</option>
              <option value="timed_lease" ${d.clock_mode === 'timed_lease' ? 'selected' : ''}>限时暂停</option></select></div>
          </details>
          <button class="launch" ${lobbyLoading ? 'disabled' : ''}>${lobbyLoading ? '正在生成星区…' : `以${d.selectedRole === 'lord' ? '太空领主' : '特许巨企'}开局　→`}</button>
        </form>
      </section>
      <section><div class="line"><h2>加入星区 <small data-v2-room-count>(${roomsList.length})</small></h2><button data-refresh-rooms>刷新</button></div>
        <form data-form-join-code class="line"><input name="room_id" placeholder="输入房间号" aria-label="房间号" required>
        <select name="role" aria-label="入席"><option value="corp">特许巨企</option><option value="lord">太空领主</option></select><button>加入</button></form>
        <div data-v2-room-list>${renderRoomCardsHtml()}</div>
      </section></div></main>`,
    );
  }
  bodyEl.addEventListener(
    'input',
    (e) => {
      const t = e.target;
      if (t.closest('[data-form-create-room]') && t.name)
        lobbyDraft[t.name] = t.type === 'checkbox' ? t.checked : t.value;
    },
    { signal },
  );

  async function tutorial(role) {
    if (!isActive() || lobbyLoading) return;
    const lord = role === 'lord';
    lobbyLoading = true;
    renderLobby();
    try {
      const res = await postApi('room.create', {
        name: lord ? '领主教学 · 星海拓荒' : '巨企教学 · 星海造船',
        system_count: 30,
        empire_count: 3,
        lord_name: '天枢星际帝国',
        corp_name: '圣铸轨道垄断集团',
        lord_is_ai: !lord,
        corp_is_ai: lord,
        lord_tutorial: lord,
        clock_mode: 'coop_flexible',
      });
      if (!isActive()) return;
      saveToken(res.room_id, 'lord', res.lord_token);
      saveToken(res.room_id, 'corp', res.corp_token);
      await joinRoom(res.room_id, role, res[role + '_token']);
      showToast(lord ? '点击母星附近的未知星系，开启勘探。' : '前往工程研发，选择主攻方向。', 'ok', 4800);
    } catch (err) {
      showToast(`启动教学失败 · ${err.message}`, 'err', 5000);
    } finally {
      lobbyLoading = false;
      if (isActive()) renderLobby();
    }
  }
  const startLordTutorial = () => tutorial('lord');
  const startCorpTutorial = () => tutorial('corp');

  // ==================== LOBBY EVENT DELEGATION ====================
  bodyEl.addEventListener(
    'click',
    async (ev) => {
      if (!isActive()) return;
      const roleCard = ev.target.closest('[data-pick-role]');
      if (lobbyLoading) return;
      if (roleCard) {
        lobbyDraft.selectedRole = roleCard.dataset.pickRole;
        renderLobby();
        return;
      }
      const btn = ev.target.closest('button');
      if (!btn) return;

      if (btn.dataset.startLordTutorial !== undefined) {
        await startLordTutorial();
        return;
      }
      if (btn.dataset.startCorpTutorial !== undefined) {
        await startCorpTutorial();
        return;
      }

      if (btn.dataset.refreshRooms !== undefined) {
        refreshRooms();
        return;
      }
      if (btn.dataset.sysCount) {
        lobbyDraft.system_count = Number(btn.dataset.sysCount);
        lobbyDraft.empire_count = Math.min(lobbyDraft.empire_count, maxEmpiresFor(lobbyDraft.system_count));
        renderLobby();
        return;
      }
      if (btn.dataset.randSeed !== undefined) {
        lobbyDraft.map_seed = `star_v2_${Math.floor(10000 + Math.random() * 89999)}`;
        renderLobby();
        return;
      }
      if (btn.dataset.joinRoom) {
        try {
          await joinRoom(btn.dataset.joinRoom, btn.dataset.joinRole);
        } catch (err) {
          showToast(`加入房间失败: ${err.message}`, 'err');
        }
        return;
      }
      if (btn.dataset.copyRoom) {
        const targetRole = btn.dataset.copyRole || 'corp';
        const link = buildShareUrl(btn.dataset.copyRoom, targetRole);
        try {
          await navigator.clipboard.writeText(link);
        } catch {
          showToast('复制失败，请检查剪贴板权限。', 'err');
          return;
        }
        showToast(
          `已复制「${targetRole === 'lord' ? '太空领主' : '特许巨企'}」邀请链接`,
          'ok',
        );
      }
    },
    { signal },
  );

  bodyEl.addEventListener(
    'submit',
    async (ev) => {
      if (!isActive()) return;
      const form = ev.target;
      ev.preventDefault();
      if (lobbyLoading) return;
      if (form.matches('[data-form-join-code]')) {
        ev.preventDefault();
        const fd = new FormData(form);
        const rid = String(fd.get('room_id') || '').trim();
        const targetRole = String(fd.get('role') || 'corp');
        if (!rid) return;
        try {
          await joinRoom(rid, targetRole);
        } catch (err) {
          showToast(`加入房间失败: ${err.message}`, 'err', 4500);
        }
        return;
      }
      if (!form.matches('[data-form-create-room]')) return;
      ev.preventDefault();
      const fd = new FormData(form);
      lobbyDraft.name = String(fd.get('name') || lobbyDraft.name).trim();
      lobbyDraft.lord_name = String(fd.get('lord_name') || lobbyDraft.lord_name).trim();
      lobbyDraft.corp_name = String(fd.get('corp_name') || lobbyDraft.corp_name).trim();
      const typedSeed = String(fd.get('map_seed') || '').trim();
      lobbyDraft.map_seed = '';
      lobbyDraft.empire_count = Math.max(
        2,
        Math.min(maxEmpiresFor(lobbyDraft.system_count), Math.round(num(fd.get('empire_count'), 4))),
      );
      lobbyDraft.clock_mode = String(fd.get('clock_mode') || 'coop_flexible');
      lobbyDraft.lord_is_ai = fd.get('lord_is_ai') === 'on';
      lobbyDraft.corp_is_ai = fd.get('corp_is_ai') === 'on';

      lobbyLoading = true;
      renderLobby();
      try {
        const res = await postApi('room.create', {
          name: lobbyDraft.name,
          map_seed: typedSeed || undefined,
          system_count: lobbyDraft.system_count,
          empire_count: lobbyDraft.empire_count,
          lord_name: lobbyDraft.lord_name,
          corp_name: lobbyDraft.corp_name,
          lord_is_ai: lobbyDraft.lord_is_ai,
          corp_is_ai: lobbyDraft.corp_is_ai,
          clock_mode: lobbyDraft.clock_mode,
        });

        if (!isActive()) return;
        if (res.room_id && res.lord_token) saveToken(res.room_id, 'lord', res.lord_token);
        if (res.room_id && res.corp_token) saveToken(res.room_id, 'corp', res.corp_token);
        lobbyLoading = false;
        showToast(
          `房间创建成功！即将进入「${lobbyDraft.selectedRole === 'lord' ? '太空领主' : '特许巨企'}」`,
          'ok',
        );
        const tok = lobbyDraft.selectedRole === 'lord' ? res.lord_token : res.corp_token;
        await joinRoom(res.room_id, lobbyDraft.selectedRole, tok);
      } catch (err) {
        lobbyLoading = false;
        showToast(`创建房间失败: ${err.message}`, 'err', 5000);
        renderLobby();
      }
    },
    { signal },
  );

  return {
    startLordTutorial,
    startCorpTutorial,
    stopLobbyPoll,
    captureState() {
      const openFolds = Array.from(bodyEl.querySelectorAll('details[data-fold-key][open]')).map(
        (d) => d.dataset.foldKey,
      );
      return { lobbyDraft: { ...lobbyDraft }, openFolds };
    },
    dispose() {
      stopLobbyPoll();
      localLifetime.abort();
    },
    show() {
      renderLobby();
      const escSel = (v) => (typeof CSS !== 'undefined' && CSS.escape ? CSS.escape(v) : String(v).replace(/["\\]/g, '\\$&'));
      for (const k of initialState?.openFolds || []) {
        const d = bodyEl.querySelector(`details[data-fold-key="${escSel(k)}"]`);
        if (d) d.open = true;
      }
      refreshRooms(true);
      startLobbyPoll();
    },
  };
}
